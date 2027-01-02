"""
Project Redemption — High-Craft 3951 BBY Ebon Hawk Interior & Cockpit Hero Props
(`tools/assets/build_ebon_hawk_props.py`, Blender 4.5, `odyssey_z_up = true`)

Clean-room museum-grade replacements for room-baked Ebon Hawk meshes (mounted via
declarative `[[room_replacements]]` in `pack/env_models.toml`):
  1. `pr_ebon_cockpit_hull.glb`  — replaces low-poly 229-tri `003ebop::Ship` outside cockpit windows
  2. `pr_ebon_cockpit_seats.glb` — replaces `003ebop::cockpit_chair01` (4 flight seats, envelopes `ck_scush[6..9]`)
  3. `pr_ebon_nav_seats.glb`     — replaces `003ebob::cockpit_chair08/09` + `navi_chair03/04` (2 swivel chairs)
  4. `pr_ebon_lounge_seats.glb`  — replaces `003ebof::mroom_Chair24..29` (5 boxy 32-59 tri chairs)
  5. `pr_ebon_sec_comp.glb`      — replaces `003ebob::Object134` right behind `sec_system` with bespoke 2x2 CCTV terminal

Usage:
  blender --background -t 4 --python tools/assets/build_ebon_hawk_props.py -- [--cctv-png PATH] [--only NAME]
"""
from __future__ import annotations

import argparse
import math
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from build_env_pbr_lib import (
    StarWarsMaterialCache,
    _merge_sub,
    add_beveled_box,
    add_cushion_box,
    add_cylinder,
    add_louver_vent,
    add_octa_prism,
    add_quad_panel,
    add_tapered_box,
    add_torus_ring,
    add_tube_between,
    auto_box_uv,
    brushed_noise,
    clear_scene,
    ensure_positive_uvs,
    export_odyssey_glb,
    fbm,
    height_to_normal,
    make_mesh_obj,
    make_pbr_mat,
    render_aurebesh_text,
)


# ==============================================================================
# 1. CUSTOM CORELLIAN / EBON HAWK PBR MATERIAL CACHE (ZERO SMOOTH PLASTIC!)
# ==============================================================================

def _load_external_png_rgba(path: Path, target_size: int = 1024) -> np.ndarray | None:
    """Loads an external PNG via bpy.data.images (no PIL needed inside Blender!) into HxWx4 uint8 top-row-first."""
    if not path.is_file():
        return None
    img = bpy.data.images.load(str(path), check_existing=False)
    try:
        w, h = img.size[0], img.size[1]
        if w < 16 or h < 16:
            return None
        if w != target_size or h != target_size:
            img.scale(target_size, target_size)
            w, h = target_size, target_size
        px = np.array(img.pixels[:], dtype=np.float32).reshape((h, w, 4))
        # Blender image pixels are bottom-row-first; flip vertically to top-row-first for save_png
        px = px[::-1, :, :]
        return np.clip(px * 255.0 + 0.5, 0, 255).astype(np.uint8)
    finally:
        bpy.data.images.remove(img)


def _generate_procedural_cctv_rgba(size: int = 1024) -> np.ndarray:
    """Clean-room 4-quadrant Ebon Hawk phosphor CCTV surveillance feed (fallback until live 4-room PNG lands)."""
    S = size
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
    arr = np.zeros((S, S, 4), dtype=np.float32)
    arr[:, :, 3] = 1.0

    n_static = fbm(S, S, 409, 4)
    scan = 0.86 + 0.14 * np.sin(yy * S * math.pi * 1.0)

    # Dark phosphor CRT backing
    arr[:, :, 0] = 0.025
    arr[:, :, 1] = 0.055
    arr[:, :, 2] = 0.048

    # 4 surveillance camera quadrants with distinct Ebon Hawk architectural silhouettes & room lighting cues
    quads = [
        # (qx, qy, tint_rgb, label, cam_code, seed)
        (0, 0, (0.28, 0.88, 0.72), "MAIN HOLD",  "CAM 01", 101),
        (1, 0, (0.34, 0.86, 0.94), "COCKPIT",    "CAM 02", 202),
        (0, 1, (0.82, 0.68, 0.30), "CARGO BAY",  "CAM 03", 303),
        (1, 1, (0.42, 0.92, 0.56), "HYPERDRIVE", "CAM 04", 404),
    ]
    pad = 0.024
    half = 0.5
    for qx, qy, tint, label, cam, seed in quads:
        x0 = qx * half + pad
        x1 = (qx + 1) * half - pad
        y0 = qy * half + pad
        y1 = (qy + 1) * half - pad
        # Local normalized coords [0, 1] inside quadrant
        m = (xx >= x0) & (xx <= x1) & (yy >= y0) & (yy <= y1)
        u = np.clip((xx - x0) / (x1 - x0), 0.0, 1.0)
        v = np.clip((yy - y0) / (y1 - y0), 0.0, 1.0)

        # Perspective corridor walls, ceiling lights, deck floor & architectural arches
        cx, cy = u - 0.5, v - 0.46
        dist = np.sqrt(cx * cx + cy * cy)
        vig = np.clip(1.08 - 1.05 * dist * dist, 0.18, 1.0)

        # Perspective wall ribs radiating from vanishing point
        ang = np.arctan2(cy, cx)
        rib = (np.abs(np.sin(ang * 6.0)) < 0.07).astype(np.float32) * 0.22
        floor_mask = (v > 0.56).astype(np.float32)
        ceil_mask = (v < 0.24).astype(np.float32)
        # Floor grating perspective lines
        floor_grid = (
            floor_mask
            * (
                (np.abs(((u - 0.5) / np.maximum(v - 0.42, 0.06)) % 0.45) < 0.04).astype(np.float32)
                + (np.abs((1.0 / np.maximum(v - 0.42, 0.06)) % 1.2) < 0.09).astype(np.float32)
            )
            * 0.16
        )
        # Overhead light strip glow
        ceil_light = ceil_mask * np.exp(-((u - 0.5) * 6.5) ** 2) * (0.45 + 0.35 * (np.sin(v * 28.0) > 0.2))
        # Central room silhouette (holotable / cockpit viewport / crates / hyperdrive core)
        if qx == 0 and qy == 0:
            # Main Hold circular holotable & bulkhead arches
            prop = ((np.abs(u - 0.5) < 0.18) & (v > 0.58) & (v < 0.78)).astype(np.float32) * 0.30
            prop += np.exp(-((u - 0.5) ** 2 / 0.015 + (v - 0.50) ** 2 / 0.02)) * 0.45
        elif qx == 1 and qy == 0:
            # Cockpit forward viewport starfield & twin pilot consoles
            vp = ((np.abs(u - 0.5) < 0.34) & (v > 0.18) & (v < 0.52)).astype(np.float32)
            prop = vp * (0.28 + 0.55 * (n_static > 0.78))
            prop += ((np.abs(u - 0.24) < 0.12) | (np.abs(u - 0.76) < 0.12)).astype(np.float32) * (v > 0.55) * 0.26
        elif qx == 0 and qy == 1:
            # Cargo Bay stacked crates & corridor ribs
            prop = ((u > 0.14) & (u < 0.38) & (v > 0.48) & (v < 0.84)).astype(np.float32) * 0.28
            prop += ((u > 0.62) & (u < 0.86) & (v > 0.54) & (v < 0.84)).astype(np.float32) * 0.24
        else:
            # Engine Room vertical hyperdrive glowing core column
            prop = np.exp(-((u - 0.5) * 8.5) ** 2) * ((v > 0.16) & (v < 0.84)).astype(np.float32) * 0.62

        luma = (0.16 + 0.18 * n_static + rib + floor_grid + ceil_light + prop) * vig * scan

        # Reticle brackets + corner frame + REC indicator dot
        border = (
            ((u < 0.018) | (u > 0.982) | (v < 0.018) | (v > 0.982)).astype(np.float32) * 0.55
        )
        cross = (
            ((np.abs(u - 0.5) < 0.004) & (np.abs(v - 0.5) < 0.06))
            | ((np.abs(v - 0.5) < 0.004) & (np.abs(u - 0.5) < 0.06))
        ).astype(np.float32) * 0.55
        rec_dot = (((u - 0.90) ** 2 + (v - 0.10) ** 2) < 0.018 ** 2).astype(np.float32)

        for c in range(3):
            chan = np.clip(luma * tint[c] + border * tint[c] * 0.85 + cross * tint[c], 0.0, 0.82)
            if c == 0:
                chan = np.maximum(chan, rec_dot * 0.80)
            arr[:, :, c] = np.where(m, chan, arr[:, :, c])

        # Crisp Aurebesh camera telemetry header bar inside each quadrant
        # render_aurebesh_text uses y0..y1 in bottom-up [0..1] image space!
        ay1 = 1.0 - (y0 + 0.025)
        ay0 = 1.0 - (y0 + 0.085)
        txt_mask = render_aurebesh_text(S, S, f"{cam} {label}", x0 + 0.025, x1 - 0.14, ay0, ay1, stroke=0.0045)
        for c in range(3):
            arr[:, :, c] = np.clip(arr[:, :, c] + txt_mask * tint[c] * 0.72, 0.0, 0.82)

    # Central crisp metallic bezel divider lines
    div = (np.abs(xx - 0.5) < 0.012) | (np.abs(yy - 0.5) < 0.012) | (xx < 0.014) | (xx > 0.986) | (yy < 0.014) | (yy > 0.986)
    arr[div, 0] = 0.06
    arr[div, 1] = 0.08
    arr[div, 2] = 0.10
    return np.clip(arr * 255.0 + 0.5, 0, 255).astype(np.uint8)


class EbonHawkMaterialCache(StarWarsMaterialCache):
    """Extends StarWarsMaterialCache with bespoke worn Corellian leather, brushed durasteel, hull plating, and CCTV feeds."""

    def __init__(self, tmp_dir: Path, cctv_png_path: Path | None = None):
        self.cctv_png_path = cctv_png_path
        super().__init__(tmp_dir)
        self._build_ebon_specs()

    def _build_ebon_specs(self) -> None:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S

        # 1. Worn Corellian Saddle Leather (pebble grain + horizontal cushion pleats + stitched seam channels!)
        pebble = fbm(S, S, 701, 5)
        wear = fbm(S, S, 709, 4)
        pleat = 0.5 + 0.5 * np.cos(yy * math.pi * 8.0)  # 4 tufted bolsters per tile
        seam_v = np.exp(-((np.abs((xx * 2.0) % 1.0 - 0.5) * 42.0) ** 2))
        seam_h = np.exp(-((np.abs((yy * 4.0) % 1.0 - 0.5) * 46.0) ** 2))
        stitch = ((np.sin(yy * S * 0.42) > 0.25).astype(np.float32) * np.exp(-((np.abs((xx * 2.0) % 1.0 - 0.475) * 75.0) ** 2)))
        stitch += ((np.sin(yy * S * 0.42) > 0.25).astype(np.float32) * np.exp(-((np.abs((xx * 2.0) % 1.0 - 0.525) * 75.0) ** 2)))
        stitch = np.clip(stitch, 0.0, 1.0)

        h_leath = 0.50 + 0.18 * pleat + 0.09 * pebble - 0.24 * seam_v - 0.20 * seam_h + 0.06 * stitch
        alb_l = np.zeros((S, S, 4), dtype=np.float32)
        # Rich worn cognac-saddle brown (#5E3622) with lighter rubbed high-spots & darkened creases
        rub = np.clip(0.76 + 0.34 * wear + 0.14 * pleat - 0.38 * seam_v - 0.30 * seam_h, 0.35, 1.25)
        alb_l[:, :, 0] = np.clip(0.37 * rub + 0.18 * stitch, 0.06, 0.72)
        alb_l[:, :, 1] = np.clip(0.21 * rub + 0.14 * stitch, 0.04, 0.58)
        alb_l[:, :, 2] = np.clip(0.13 * rub + 0.09 * stitch, 0.03, 0.45)
        alb_l[:, :, 3] = 1.0
        orm_l = np.zeros((S, S, 4), dtype=np.float32)
        orm_l[:, :, 0] = np.clip(0.94 - 0.36 * seam_v - 0.28 * seam_h, 0.45, 1.0)
        orm_l[:, :, 1] = np.clip(0.68 - 0.14 * wear + 0.16 * seam_v + 0.08 * pebble, 0.48, 0.88)  # Real matte-satin leather!
        orm_l[:, :, 2] = 0.0  # ZERO metallic plastic sheen!
        orm_l[:, :, 3] = 1.0
        self._specs["eh_leather_saddle"] = dict(
            albedo=np.clip(alb_l * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(h_leath, strength=3.4),
            orm=np.clip(orm_l * 255, 0, 255).astype(np.uint8),
        )

        # 2. Quilted Charcoal Flight-Deck Leather / Technical Upholstery (seat centers & bolsters)
        q1 = np.abs(((xx * 6.0 + yy * 6.0) % 1.0) - 0.5)
        q2 = np.abs(((xx * 6.0 - yy * 6.0) % 1.0) - 0.5)
        q_groove = np.exp(-((np.minimum(q1, q2) * 26.0) ** 2))
        q_puff = np.clip(1.0 - q_groove, 0.0, 1.0) ** 0.5
        h_char = 0.50 + 0.16 * q_puff + 0.08 * pebble - 0.22 * q_groove
        alb_c = np.zeros((S, S, 4), dtype=np.float32)
        crub = np.clip(0.80 + 0.28 * wear + 0.10 * q_puff - 0.34 * q_groove, 0.40, 1.18)
        alb_c[:, :, 0] = np.clip(0.175 * crub, 0.04, 0.42)
        alb_c[:, :, 1] = np.clip(0.185 * crub, 0.04, 0.44)
        alb_c[:, :, 2] = np.clip(0.210 * crub, 0.05, 0.48)
        alb_c[:, :, 3] = 1.0
        orm_c = np.zeros((S, S, 4), dtype=np.float32)
        orm_c[:, :, 0] = np.clip(0.95 - 0.38 * q_groove, 0.45, 1.0)
        orm_c[:, :, 1] = np.clip(0.72 - 0.12 * wear + 0.14 * q_groove, 0.54, 0.90)
        orm_c[:, :, 2] = 0.0
        orm_c[:, :, 3] = 1.0
        self._specs["eh_leather_charcoal"] = dict(
            albedo=np.clip(alb_c * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(h_char, strength=3.0),
            orm=np.clip(orm_c * 255, 0, 255).astype(np.uint8),
        )

        # 3. Brushed Machined Corellian Durasteel (seat pedestals, console trim, actuators)
        br = brushed_noise(S, S, 733, horiz=True)
        gr = fbm(S, S, 739, 4)
        p_seam = ((np.abs((xx * 4.0) % 1.0 - 0.5) > 0.488) | (np.abs((yy * 4.0) % 1.0 - 0.5) > 0.488)).astype(np.float32)
        h_st = 0.5 + 0.07 * br + 0.05 * gr - 0.24 * p_seam
        alb_st = np.zeros((S, S, 4), dtype=np.float32)
        sv = np.clip(0.46 + 0.11 * br - 0.09 * gr - 0.24 * p_seam, 0.14, 0.68)
        alb_st[:, :, 0] = sv * 0.96
        alb_st[:, :, 1] = sv * 1.00
        alb_st[:, :, 2] = sv * 1.06
        alb_st[:, :, 3] = 1.0
        orm_st = np.zeros((S, S, 4), dtype=np.float32)
        orm_st[:, :, 0] = np.clip(0.95 - 0.35 * p_seam - 0.10 * gr, 0.45, 1.0)
        orm_st[:, :, 1] = np.clip(0.30 + 0.14 * gr + 0.06 * br + 0.20 * p_seam, 0.22, 0.68)
        orm_st[:, :, 2] = np.clip(0.88 - 0.25 * p_seam - 0.08 * gr, 0.45, 0.95)
        orm_st[:, :, 3] = 1.0
        self._specs["eh_brushed_steel"] = dict(
            albedo=np.clip(alb_st * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(h_st, strength=2.6),
            orm=np.clip(orm_st * 255, 0, 255).astype(np.uint8),
        )

        # 4. Dark Forged Corellian Gunmetal (bucket shells, monitor chassis, engine trenches)
        alb_gm = np.zeros((S, S, 4), dtype=np.float32)
        gv = np.clip(0.18 + 0.06 * br - 0.04 * gr - 0.10 * p_seam, 0.06, 0.34)
        alb_gm[:, :, 0] = gv * 0.96
        alb_gm[:, :, 1] = gv * 1.00
        alb_gm[:, :, 2] = gv * 1.08
        alb_gm[:, :, 3] = 1.0
        orm_gm = np.zeros((S, S, 4), dtype=np.float32)
        orm_gm[:, :, 0] = np.clip(0.92 - 0.30 * p_seam, 0.45, 1.0)
        orm_gm[:, :, 1] = np.clip(0.40 + 0.16 * gr + 0.16 * p_seam, 0.28, 0.72)
        orm_gm[:, :, 2] = np.clip(0.76 - 0.18 * p_seam, 0.40, 0.88)
        orm_gm[:, :, 3] = 1.0
        self._specs["eh_gunmetal_frame"] = dict(
            albedo=np.clip(alb_gm * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(h_st, strength=2.8),
            orm=np.clip(orm_gm * 255, 0, 255).astype(np.uint8),
        )

        # 5. Antique Brushed Corellian Bronze / Brass Trim (pivots, toggle rings, bolts)
        br_flute = 0.5 + 0.5 * np.sin(yy * math.tau * 8.0)
        br_seam = (np.abs((xx * 4.0) % 1.0 - 0.5) > 0.475).astype(np.float32)
        h_br = np.clip(0.50 + 0.14 * (br_flute - 0.5) + 0.08 * br + 0.06 * gr - 0.24 * br_seam, 0.0, 1.0)
        alb_br = np.zeros((S, S, 4), dtype=np.float32)
        bv = np.clip(0.84 + 0.18 * br - 0.16 * gr - 0.18 * br_seam, 0.42, 1.08)
        alb_br[:, :, 0] = np.clip(0.62 * bv, 0.20, 0.78)
        alb_br[:, :, 1] = np.clip(0.46 * bv, 0.15, 0.62)
        alb_br[:, :, 2] = np.clip(0.27 * bv, 0.09, 0.42)
        alb_br[:, :, 3] = 1.0
        orm_br = np.zeros((S, S, 4), dtype=np.float32)
        orm_br[:, :, 0] = np.clip(0.94 - 0.14 * gr - 0.22 * br_seam, 0.55, 1.0)
        orm_br[:, :, 1] = np.clip(0.32 + 0.14 * gr + 0.06 * (1.0 - br_flute) + 0.14 * br_seam, 0.22, 0.64)
        orm_br[:, :, 2] = np.clip(0.86 - 0.18 * br_seam, 0.52, 0.92)
        orm_br[:, :, 3] = 1.0
        self._specs["eh_bronze_trim"] = dict(
            albedo=np.clip(alb_br * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(h_br, strength=2.8),
            orm=np.clip(orm_br * 255, 0, 255).astype(np.uint8),
        )

        # 6. Weathered Corellian Bone-Tan Aztec Hull Plating (1024px for exterior hull!)
        H = 1024
        hyy, hxx = np.mgrid[0:H, 0:H].astype(np.float32) / H
        hn1 = fbm(H, H, 811, 5)
        hn2 = fbm(H, H, 823, 4)
        hbr = brushed_noise(H, H, 829, horiz=False)  # slipstream streaking!
        # Two-scale rectilinear Star Wars Aztec armor grid
        gx1 = np.floor(hxx * 6.0)
        gy1 = np.floor(hyy * 6.0)
        tile_id1 = ((gx1 * 37.0 + gy1 * 17.0) % 7.0) / 7.0
        gx2 = np.floor(hxx * 12.0)
        gy2 = np.floor(hyy * 12.0)
        tile_id2 = ((gx2 * 13.0 + gy2 * 29.0) % 5.0) / 5.0
        seam1 = ((np.abs((hxx * 6.0) % 1.0 - 0.5) > 0.486) | (np.abs((hyy * 6.0) % 1.0 - 0.5) > 0.486)).astype(np.float32)
        seam2 = ((np.abs((hxx * 12.0) % 1.0 - 0.5) > 0.488) | (np.abs((hyy * 12.0) % 1.0 - 0.5) > 0.488)).astype(np.float32)
        seams = np.maximum(seam1, seam2 * 0.65)
        # Rivet dots near corners of large plates
        rx = np.abs((hxx * 6.0) % 1.0 - 0.5)
        ry = np.abs((hyy * 6.0) % 1.0 - 0.5)
        rivets = ((np.abs(rx - 0.44) < 0.012) & (np.abs(ry - 0.44) < 0.012)).astype(np.float32)
        # Oil/soot slipstream streaks trailing from seams
        soot = np.clip((hn2 - 0.48) * 2.1, 0.0, 1.0) * (0.55 + 0.45 * hbr)
        plate_var = 0.86 + 0.16 * tile_id1 + 0.09 * tile_id2 - 0.14 * hn1

        alb_hb = np.zeros((H, H, 4), dtype=np.float32)
        # Authentic Ebon Hawk weathered warm bone-tan (#9E9078) + grime & chipped edges
        alb_hb[:, :, 0] = np.clip(0.64 * plate_var * (1.0 - 0.45 * soot) - 0.28 * seams + 0.06 * rivets, 0.08, 0.78)
        alb_hb[:, :, 1] = np.clip(0.58 * plate_var * (1.0 - 0.48 * soot) - 0.26 * seams + 0.06 * rivets, 0.08, 0.74)
        alb_hb[:, :, 2] = np.clip(0.49 * plate_var * (1.0 - 0.50 * soot) - 0.22 * seams + 0.05 * rivets, 0.07, 0.66)
        alb_hb[:, :, 3] = 1.0
        orm_hb = np.zeros((H, H, 4), dtype=np.float32)
        orm_hb[:, :, 0] = np.clip(0.95 - 0.45 * seams - 0.22 * soot, 0.35, 1.0)
        orm_hb[:, :, 1] = np.clip(0.46 + 0.18 * soot + 0.14 * hn1 + 0.20 * seams, 0.32, 0.86)
        orm_hb[:, :, 2] = np.clip(0.28 + 0.12 * tile_id2 - 0.18 * soot + 0.28 * rivets, 0.08, 0.65)
        orm_hb[:, :, 3] = 1.0
        h_hb = 0.5 + 0.06 * tile_id1 + 0.04 * hn1 - 0.28 * seams + 0.14 * rivets
        self._specs["eh_hull_bone"] = dict(
            albedo=np.clip(alb_hb * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(h_hb, strength=3.2),
            orm=np.clip(orm_hb * 255, 0, 255).astype(np.uint8),
        )

        # 7. Battle-Scorched Burnt Crimson Corellian Hull Livery (512px)
        cgx = np.floor(xx * 5.0)
        cgy = np.floor(yy * 5.0)
        ctile = ((cgx * 23.0 + cgy * 41.0) % 5.0) / 5.0
        cseam = ((np.abs((xx * 5.0) % 1.0 - 0.5) > 0.485) | (np.abs((yy * 5.0) % 1.0 - 0.5) > 0.485)).astype(np.float32)
        cchip = np.clip((wear - 0.66) * 4.5, 0.0, 1.0)
        alb_cr = np.zeros((S, S, 4), dtype=np.float32)
        cv = 0.84 + 0.20 * ctile - 0.22 * gr
        alb_cr[:, :, 0] = np.clip(0.44 * cv * (1.0 - cchip) + 0.54 * cchip - 0.18 * cseam, 0.06, 0.68)
        alb_cr[:, :, 1] = np.clip(0.11 * cv * (1.0 - cchip) + 0.52 * cchip - 0.08 * cseam, 0.03, 0.62)
        alb_cr[:, :, 2] = np.clip(0.085 * cv * (1.0 - cchip) + 0.50 * cchip - 0.06 * cseam, 0.03, 0.60)
        alb_cr[:, :, 3] = 1.0
        orm_cr = np.zeros((S, S, 4), dtype=np.float32)
        orm_cr[:, :, 0] = np.clip(0.94 - 0.42 * cseam - 0.16 * gr, 0.40, 1.0)
        orm_cr[:, :, 1] = np.clip(0.48 + 0.18 * gr - 0.16 * cchip + 0.20 * cseam, 0.26, 0.84)
        orm_cr[:, :, 2] = np.clip(0.16 + 0.64 * cchip, 0.10, 0.82)
        orm_cr[:, :, 3] = 1.0
        self._specs["eh_hull_crimson"] = dict(
            albedo=np.clip(alb_cr * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(0.5 + 0.05 * ctile + 0.05 * pebble - 0.26 * cseam - 0.06 * cchip, strength=2.8),
            orm=np.clip(orm_cr * 255, 0, 255).astype(np.uint8),
        )

        # 8. Security System 2x2 CCTV Phosphor Screen (auto-loads @nar-shaddaa live PNG if available!)
        cctv_rgba = None
        candidates = []
        if self.cctv_png_path is not None:
            candidates.append(self.cctv_png_path)
        candidates.extend([
            REPO_ROOT / "pack" / "textures" / "pr_ebon_sec_cctv.png",
            REPO_ROOT / "pack" / "textures" / "overrides" / "ebob__leh_scre01.png",
            REPO_ROOT / "pack" / "textures" / "overrides" / "003ebob__leh_scre01.png",
        ])
        for cand in candidates:
            if cand.is_file():
                loaded = _load_external_png_rgba(cand, target_size=1024)
                if loaded is not None:
                    print(f"[ebon_props] Embedded live CCTV screen texture: {cand}")
                    cctv_rgba = loaded
                    break
        if cctv_rgba is None:
            print("[ebon_props] Using clean-room procedural 4-quadrant Ebon Hawk CCTV surveillance texture.")
            cctv_rgba = _generate_procedural_cctv_rgba(1024)
        # Keep bloom-safe (< 204/255) emissive screen with glossy CRT glass PBR normal + ORM!
        cctv_safe = np.minimum(cctv_rgba, np.array([204, 204, 204, 255], dtype=np.uint8))
        Sc = 512
        cy, cx = np.mgrid[0:Sc, 0:Sc].astype(np.float32) / Sc
        c_bezel = ((cx < 0.024) | (cx > 0.976) | (cy < 0.024) | (cy > 0.976) | (np.abs(cx - 0.5) < 0.012) | (np.abs(cy - 0.5) < 0.012)).astype(np.float32)
        c_scan = 0.03 * np.sin(cy * Sc * math.pi)
        c_h = np.clip(0.45 + 0.34 * c_bezel + c_scan * (1.0 - c_bezel), 0.0, 1.0)
        c_orm = np.zeros((Sc, Sc, 4), dtype=np.float32)
        c_orm[:, :, 0] = np.clip(0.96 - 0.16 * c_bezel, 0.72, 1.0)
        c_orm[:, :, 1] = np.clip(0.15 + 0.34 * c_bezel + 0.04 * np.abs(np.sin(cy * 128.0)), 0.12, 0.58)
        c_orm[:, :, 2] = np.clip(0.05 + 0.56 * c_bezel, 0.04, 0.68)
        c_orm[:, :, 3] = 1.0
        self._specs["eh_sec_cctv"] = dict(
            albedo=cctv_safe,
            normal=height_to_normal(c_h, strength=2.4),
            orm=np.clip(c_orm * 255, 0, 255).astype(np.uint8),
            emissive_same_as_albedo=True,
            emissive_strength=0.70,
        )

        # 9. Bloom-Safe Corellian Emissives (cockpit floodlights, nav beacons, console indicator LEDs)
        Se = 64
        ey, ex = np.mgrid[0:Se, 0:Se].astype(np.float32) / Se
        e_rim = ((ex < 0.09) | (ex > 0.91) | (ey < 0.09) | (ey > 0.91)).astype(np.float32)
        e_flute = 0.5 + 0.5 * np.sin(ex * math.tau * 8.0)
        e_h = np.clip(0.42 + 0.14 * e_flute * (1.0 - e_rim) + 0.36 * e_rim, 0.0, 1.0)
        e_nrm = height_to_normal(e_h, strength=2.4)
        e_orm_f = np.zeros((Se, Se, 4), dtype=np.float32)
        e_orm_f[:, :, 0] = np.clip(0.95 - 0.18 * e_rim, 0.68, 1.0)
        e_orm_f[:, :, 1] = np.clip(0.18 + 0.34 * e_rim + 0.08 * (1.0 - e_flute), 0.14, 0.62)
        e_orm_f[:, :, 2] = np.clip(0.05 + 0.62 * e_rim, 0.04, 0.74)
        e_orm_f[:, :, 3] = 1.0
        e_orm = np.clip(e_orm_f * 255, 0, 255).astype(np.uint8)
        for ename, rgb, estr in [
            ("eh_em_amber", (200, 144, 66), 0.70),
            ("eh_em_cyan",  (74, 176, 200), 0.70),
            ("eh_em_green", (64, 192, 106), 0.70),
            ("eh_em_red",   (200, 62, 50),  0.70),
        ]:
            mod = (0.86 + 0.14 * e_flute) * (1.0 - 0.65 * e_rim)
            tex = np.zeros((Se, Se, 4), dtype=np.uint8)
            tex[:, :, 0] = np.clip(rgb[0] * mod + 42.0 * e_rim, 0, 202).astype(np.uint8)
            tex[:, :, 1] = np.clip(rgb[1] * mod + 46.0 * e_rim, 0, 202).astype(np.uint8)
            tex[:, :, 2] = np.clip(rgb[2] * mod + 52.0 * e_rim, 0, 202).astype(np.uint8)
            tex[:, :, 3] = 255
            self._specs[ename] = dict(
                albedo=tex,
                normal=e_nrm,
                orm=e_orm,
                emissive_same_as_albedo=True,
                emissive_strength=estr,
            )


# ==============================================================================
# 2. SCULPTURAL CORELLIAN SEAT BUILDERS (LOCAL +X = FRONT, -X = BACKREST, Z = FLOOR)
# ==============================================================================

def _cyl_between(bm: bmesh.types.BMesh, p0: tuple[float, float, float], p1: tuple[float, float, float], r0: float, r1: float, segs: int = 16) -> None:
    add_tube_between(bm, p0, p1, r0, segs=segs, r1=r1)


def _xform_bm(bm: bmesh.types.BMesh, pos: tuple[float, float, float], yaw_deg: float, scale: tuple[float, float, float] = (1.0, 1.0, 1.0)) -> None:
    m = (
        Matrix.Translation(pos)
        @ Matrix.Rotation(math.radians(yaw_deg), 4, "Z")
        @ Matrix.Diagonal((scale[0], scale[1], scale[2], 1.0))
    )
    bmesh.ops.transform(bm, matrix=m, verts=bm.verts)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)


def _add_flight_seat_parts(
    bms: dict[str, bmesh.types.BMesh],
    pos: tuple[float, float, float],
    yaw_deg: float,
    scale: tuple[float, float, float] = (1.0, 1.0, 1.0),
    pedestal_h: float = 0.24,
    high_back: bool = False,
) -> None:
    """
    Sculpts one high-craft Corellian flight-deck / navigation swivel chair in canonical space
    (local +X = front, -X = backrest, Z=0 = floor) then transforms into room coordinates.
    Total height: ~1.16m (standard cockpit) or ~1.48m (high-back nav/security chair).
    """
    local = {k: bmesh.new() for k in ("steel", "gunmetal", "bronze", "saddle", "charcoal", "amber", "cyan")}

    # 1. Bolted Octagonal Floor Flange & Ribbed Hydraulic Swivel Column
    add_octa_prism(local["gunmetal"], (0.0, 0.0, 0.025), (0.50, 0.50), 0.05, chamfer=0.28)
    _cyl_between(local["steel"], (0.0, 0.0, 0.05), (0.0, 0.0, pedestal_h + 0.06), 0.13, 0.105, segs=20)
    add_torus_ring(local["bronze"], (0.0, 0.0, pedestal_h * 0.55 + 0.05), 0.125, 0.018, major_segs=24, minor_segs=10)
    # 4 radial hydraulic stabilizer struts gripping deck flange
    for ang_deg in (45, 135, 225, 315):
        ar = math.radians(ang_deg)
        p0 = (math.cos(ar) * 0.24, math.sin(ar) * 0.24, 0.03)
        p1 = (math.cos(ar) * 0.10, math.sin(ar) * 0.10, pedestal_h * 0.68 + 0.04)
        add_tube_between(local["gunmetal"], p0, p1, 0.022, segs=10)
    # Under-seat swivel yoke plate & shock spring cylinders
    sy = pedestal_h + 0.06
    add_beveled_box(local["gunmetal"], (0.02, 0.0, sy + 0.035), (0.48, 0.48, 0.07), bevel=0.018)
    for y_s in (-0.17, 0.17):
        add_tube_between(local["steel"], (-0.12, y_s, sy - 0.02), (-0.18, y_s, sy + 0.16), 0.024, segs=12)

    # 2. Sculpted Armored Outer Bucket Shell (chamfered dark gunmetal + steel spine ribs)
    seat_z = sy + 0.08
    add_beveled_box(local["gunmetal"], (0.04, 0.0, seat_z + 0.03), (0.58, 0.60, 0.08), bevel=0.024)
    # Angled ergonomic rear armor shell (tilted 14 deg aft)
    back_h = 0.88 if high_back else 0.72
    back_c = (-0.25, 0.0, seat_z + back_h * 0.50 + 0.04)
    add_beveled_box(local["gunmetal"], back_c, (0.09, 0.58, back_h), rot_xyz=(0.0, -0.22, 0.0), bevel=0.026)
    # External brushed-steel dorsal spine & twin lateral structural ribs on rear of seat!
    add_beveled_box(local["steel"], (-0.31, 0.0, seat_z + back_h * 0.48 + 0.04), (0.05, 0.12, back_h * 0.86), rot_xyz=(0.0, -0.22, 0.0), bevel=0.014)
    for y_s in (-0.23, 0.23):
        add_beveled_box(local["steel"], (-0.26, y_s, seat_z + back_h * 0.46 + 0.04), (0.08, 0.05, back_h * 0.82), rot_xyz=(0.0, -0.22, 0.0), bevel=0.012)
        # Side shoulder armor flares curving forward
        add_beveled_box(local["gunmetal"], (-0.16, y_s * 1.18, seat_z + back_h * 0.66), (0.19, 0.065, 0.28), rot_xyz=(0.0, -0.22, y_s * 0.55), bevel=0.018)

    # 3. Plush Stitched Bantha-Leather & Charcoal Quilted Flight Bolsters (ZERO boxy slabs!)
    # Central quilted seat pan + curved front thigh bolster
    add_cushion_box(local["charcoal"], (0.05, 0.0, seat_z + 0.10), (0.44, 0.36, 0.11), bevel=0.038, segs=3)
    add_cushion_box(local["saddle"], (0.27, 0.0, seat_z + 0.095), (0.14, 0.54, 0.12), bevel=0.044, segs=3)
    # Left & Right raised leather thigh side-bolsters
    for y_s in (-0.225, 0.225):
        add_cushion_box(local["saddle"], (0.04, y_s, seat_z + 0.135), (0.50, 0.13, 0.13), bevel=0.042, segs=3)

    # Multi-tier segmented lumbar & mid-back quilted cushions (3 horizontal stitched ribs!)
    n_tiers = 4 if high_back else 3
    tier_h = (back_h * 0.68) / n_tiers
    for ti in range(n_tiers):
        frac = (ti + 0.5) / n_tiers
        tz = seat_z + 0.14 + frac * (back_h * 0.68)
        tx = -0.14 - frac * (back_h * 0.68) * math.sin(0.22)
        w_tier = 0.36 - 0.04 * frac
        add_cushion_box(local["charcoal"], (tx + 0.02, 0.0, tz), (0.10, w_tier, tier_h * 0.90), rot_xyz=(0.0, -0.22, 0.0), bevel=0.032, segs=3)
    # Left & Right vertical curved leather rib bolsters hugging torso
    for y_s in (-0.215, 0.215):
        add_cushion_box(
            local["saddle"],
            (-0.15, y_s, seat_z + back_h * 0.44 + 0.06),
            (0.14, 0.13, back_h * 0.64),
            rot_xyz=(0.0, -0.22, y_s * 0.45),
            bevel=0.042,
            segs=3,
        )

    # Contoured Headrest Frame + Plush Leather Head Cushion (reaches full height to envelop vanilla cushions!)
    hr_z = seat_z + back_h + 0.06
    hr_x = -0.28 - (back_h * 0.12)
    for y_s in (-0.10, 0.10):
        add_tube_between(local["steel"], (hr_x + 0.03, y_s, hr_z - 0.16), (hr_x - 0.01, y_s, hr_z + 0.04), 0.018, segs=10)
    add_beveled_box(local["gunmetal"], (hr_x - 0.02, 0.0, hr_z + 0.05), (0.075, 0.34, 0.21), rot_xyz=(0.0, -0.14, 0.0), bevel=0.022)
    add_cushion_box(local["saddle"], (hr_x + 0.035, 0.0, hr_z + 0.05), (0.105, 0.32, 0.19), rot_xyz=(0.0, -0.12, 0.0), bevel=0.038, segs=3)

    # 4. Machined Durasteel Armrests + Leather Pads + Inlaid Flight Toggle Controls
    for y_s in (-0.315, 0.315):
        # Curved rear support strut + front vertical bracket
        add_beveled_box(local["steel"], (-0.12, y_s, seat_z + 0.19), (0.06, 0.055, 0.24), bevel=0.012)
        add_beveled_box(local["gunmetal"], (0.06, y_s, seat_z + 0.29), (0.44, 0.085, 0.048), bevel=0.014)
        add_cushion_box(local["saddle"], (0.02, y_s, seat_z + 0.325), (0.30, 0.082, 0.045), bevel=0.016, segs=2)
        # Brass pivot cap
        _cyl_between(local["bronze"], (-0.12, y_s - math.copysign(0.035, y_s), seat_z + 0.29), (-0.12, y_s + math.copysign(0.035, y_s), seat_z + 0.29), 0.024, 0.024, segs=12)
        # Forward backlit armrest comm/trim switches
        add_beveled_box(local["amber" if y_s > 0 else "cyan"], (0.22, y_s, seat_z + 0.318), (0.055, 0.036, 0.012), bevel=0.003)

    for k, sub in local.items():
        if len(sub.verts) > 0:
            _xform_bm(sub, pos, yaw_deg, scale=scale)
            _merge_sub(bms[k], sub, recalc=False)


def _add_lounge_armchair_parts(
    bms: dict[str, bmesh.types.BMesh],
    pos: tuple[float, float, float],
    yaw_deg: float,
    scale: tuple[float, float, float] = (1.0, 1.0, 1.0),
) -> None:
    """
    Deluxe wide Corellian Main-Hold Lounge Armchair (`mroom_Chair24`/`25`, height ~1.36m, width ~1.08m).
    Zero plastic: wide stitched saddle-leather club bolsters + charcoal tufted seat + heavy brushed-steel rail frame.
    """
    local = {k: bmesh.new() for k in ("steel", "gunmetal", "bronze", "saddle", "charcoal")}

    # Heavy recessed gunmetal plinth base + brushed steel floor trim rail
    add_beveled_box(local["gunmetal"], (0.0, 0.0, 0.11), (0.76, 0.88, 0.22), bevel=0.028)
    add_beveled_box(local["steel"], (0.0, 0.0, 0.03), (0.82, 0.94, 0.06), bevel=0.016)
    for y_s in (-0.43, 0.43):
        add_tube_between(local["bronze"], (-0.36, y_s, 0.14), (0.36, y_s, 0.14), 0.016, segs=10)

    # Thick deep quilted seat cushion + front rolled bolster
    add_cushion_box(local["charcoal"], (0.04, 0.0, 0.32), (0.64, 0.62, 0.22), bevel=0.055, segs=3)
    add_cushion_box(local["saddle"], (0.34, 0.0, 0.30), (0.18, 0.72, 0.20), bevel=0.055, segs=3)

    # Sculpted curved armored backrest shell + external brushed-steel rib spine
    add_beveled_box(local["gunmetal"], (-0.34, 0.0, 0.78), (0.14, 0.94, 0.96), rot_xyz=(0.0, -0.20, 0.0), bevel=0.035)
    for y_r in (-0.32, 0.0, 0.32):
        add_beveled_box(local["steel"], (-0.41, y_r, 0.76), (0.05, 0.07, 0.86), rot_xyz=(0.0, -0.20, 0.0), bevel=0.014)

    # Multi-tier tufted club-chair leather backrest + thick wing bolsters + plush headrest pillow
    for ti in range(3):
        tz = 0.50 + ti * 0.23
        tx = -0.20 - ti * 0.048
        add_cushion_box(local["charcoal"], (tx, 0.0, tz), (0.16, 0.58, 0.21), rot_xyz=(0.0, -0.20, 0.0), bevel=0.048, segs=3)
    for y_s in (-0.35, 0.35):
        add_cushion_box(local["saddle"], (-0.18, y_s, 0.74), (0.24, 0.20, 0.74), rot_xyz=(0.0, -0.20, y_s * 0.30), bevel=0.055, segs=3)
    add_cushion_box(local["saddle"], (-0.34, 0.0, 1.24), (0.18, 0.54, 0.22), rot_xyz=(0.0, -0.14, 0.0), bevel=0.055, segs=3)

    # Wide club-style wrapped leather armrests over brushed-steel side frames
    for y_s in (-0.44, 0.44):
        add_beveled_box(local["gunmetal"], (0.02, y_s, 0.38), (0.76, 0.14, 0.42), bevel=0.026)
        add_beveled_box(local["steel"], (0.04, y_s + math.copysign(0.075, y_s), 0.36), (0.64, 0.03, 0.26), bevel=0.008)
        add_cushion_box(local["saddle"], (0.04, y_s, 0.62), (0.78, 0.18, 0.13), bevel=0.048, segs=3)

    for k, sub in local.items():
        if len(sub.verts) > 0:
            _xform_bm(sub, pos, yaw_deg, scale=scale)
            _merge_sub(bms[k], sub, recalc=False)


def _add_booth_seat_parts(
    bms: dict[str, bmesh.types.BMesh],
    pos: tuple[float, float, float],
    yaw_deg: float,
    scale: tuple[float, float, float] = (1.0, 1.0, 1.0),
) -> None:
    """
    Curved Main-Hold Center-Bench Lounge Booth Module (`mroom_Chair26`/`28`/`29`, height ~1.04m).
    Replaces 32-triangle vanilla wedges with rich stitched bantha-leather booth seating & brushed-steel trim!
    """
    local = {k: bmesh.new() for k in ("steel", "gunmetal", "bronze", "saddle", "charcoal")}

    # Low sculpted metal saddle cradle resting flush on the circular centrebendchair pedestal (Z=0 local)
    add_beveled_box(local["gunmetal"], (0.0, 0.0, 0.08), (0.68, 0.84, 0.16), bevel=0.026)
    add_beveled_box(local["steel"], (0.33, 0.0, 0.08), (0.05, 0.82, 0.10), bevel=0.012)
    for y_s in (-0.36, 0.36):
        _cyl_between(local["bronze"], (0.35, y_s, 0.08), (0.38, y_s, 0.08), 0.018, 0.018, segs=10)

    # Thick stitched charcoal + saddle seat cushion
    add_cushion_box(local["charcoal"], (0.05, 0.0, 0.22), (0.60, 0.64, 0.16), bevel=0.048, segs=3)
    add_cushion_box(local["saddle"], (0.31, 0.0, 0.21), (0.14, 0.78, 0.16), bevel=0.048, segs=3)

    # Curved metal booth shell & plush ribbed saddle-leather backrest (3 horizontal stitched bolsters)
    add_beveled_box(local["gunmetal"], (-0.28, 0.0, 0.56), (0.12, 0.86, 0.82), rot_xyz=(0.0, -0.18, 0.0), bevel=0.032)
    add_beveled_box(local["steel"], (-0.34, 0.0, 0.56), (0.04, 0.68, 0.72), rot_xyz=(0.0, -0.18, 0.0), bevel=0.012)
    for ti in range(3):
        tz = 0.38 + ti * 0.21
        tx = -0.15 - ti * 0.038
        add_cushion_box(local["saddle"], (tx, 0.0, tz), (0.15, 0.74, 0.19), rot_xyz=(0.0, -0.18, 0.0), bevel=0.048, segs=3)
    # Brushed-steel side bolster rails
    for y_s in (-0.40, 0.40):
        add_beveled_box(local["steel"], (-0.06, y_s, 0.38), (0.52, 0.06, 0.26), rot_xyz=(0.0, -0.12, 0.0), bevel=0.018)
        add_cushion_box(local["charcoal"], (-0.02, y_s, 0.51), (0.44, 0.09, 0.08), bevel=0.028, segs=2)

    for k, sub in local.items():
        if len(sub.verts) > 0:
            _xform_bm(sub, pos, yaw_deg, scale=scale)
            _merge_sub(bms[k], sub, recalc=False)


# ==============================================================================
# 3. THE 5 HERO INTERIOR / COCKPIT BUILDERS
# ==============================================================================

def _finalize_material_bms(
    bms: dict[str, bmesh.types.BMesh],
    mat_map: dict[str, str],
    cache: EbonHawkMaterialCache,
    prefix: str,
    uv_scale: float = 0.85,
) -> list[bpy.types.Object]:
    objs = []
    for k, bm in bms.items():
        if len(bm.verts) == 0:
            bm.free()
            continue
        auto_box_uv(bm, scale=uv_scale)
        is_smooth = k in ("saddle", "charcoal")
        obj = make_mesh_obj(f"{prefix}_{k}", bm, cache.get(mat_map[k]), smooth=is_smooth)
        if obj is not None:
            objs.append(obj)
    return objs


def build_pr_ebon_cockpit_seats(cache: EbonHawkMaterialCache) -> list[bpy.types.Object]:
    """Replaces `003ebop::cockpit_chair01` (4 flight-deck seats, cleanly enveloping `ck_scush[6..9]`)."""
    bms = {k: bmesh.new() for k in ("steel", "gunmetal", "bronze", "saddle", "charcoal", "amber", "cyan")}
    # Audited 003ebop coordinates & exact backrest-away facing yaws (+Y = nose):
    #   Front left/right: Z=[2.08, 3.07] (ck_scush Z_max=3.09) -> seat height ~1.12m reaches Z=3.20!
    #   Rear left/right : Z=[1.97, 3.14] (ck_scush Z_max=3.16) -> seat height ~1.26m reaches Z=3.24!
    seats = [
        ((3.78,  1.60, 2.08), +118.8, (0.94, 0.94, 0.96), 0.22, False),
        ((7.02,  1.60, 2.08),  +61.2, (0.94, 0.94, 0.96), 0.22, False),
        ((3.05, -1.43, 1.97), +118.8, (1.06, 1.06, 1.07), 0.26, False),
        ((7.74, -1.43, 1.98),  +61.2, (1.06, 1.06, 1.07), 0.26, False),
    ]
    for pos, yaw, sc, ped_h, hb in seats:
        _add_flight_seat_parts(bms, pos, yaw, scale=sc, pedestal_h=ped_h, high_back=hb)

    # Low-profile brushed-steel & gunmetal rear-console deck conduit covers replacing `ck_scush[0..5]`
    add_beveled_box(bms["gunmetal"], (3.36, -3.34, 1.88), (0.56, 0.56, 0.16), bevel=0.025)
    add_beveled_box(bms["steel"],    (3.36, -3.34, 1.97), (0.46, 0.46, 0.03), bevel=0.008)
    add_beveled_box(bms["gunmetal"], (8.12, -3.14, 1.88), (1.56, 1.02, 0.16), bevel=0.025)
    add_beveled_box(bms["steel"],    (8.12, -3.14, 1.97), (1.42, 0.88, 0.03), bevel=0.008)

    mat_map = {
        "steel": "eh_brushed_steel",
        "gunmetal": "eh_gunmetal_frame",
        "bronze": "eh_bronze_trim",
        "saddle": "eh_leather_saddle",
        "charcoal": "eh_leather_charcoal",
        "amber": "eh_em_amber",
        "cyan": "eh_em_cyan",
    }
    return _finalize_material_bms(bms, mat_map, cache, "ebon_ck_seat", uv_scale=1.15)


def build_pr_ebon_nav_seats(cache: EbonHawkMaterialCache) -> list[bpy.types.Object]:
    """Replaces `003ebob::cockpit_chair08/09` + `navi_chair03/04` (2 security/nav floor-pedestal swivel chairs)."""
    bms = {k: bmesh.new() for k in ("steel", "gunmetal", "bronze", "saddle", "charcoal", "amber", "cyan")}
    # Audited 003ebob floor Z=1.79, top Z=3.44 (height 1.65m -> pedestal_h=0.42 + high_back=True -> 1.62m!)
    seats = [
        ((-2.72, +0.71, 1.79), +113.5, (1.05, 1.05, 1.04), 0.42, True),
        ((-2.88, -6.95, 1.79),  +23.5, (1.05, 1.05, 1.04), 0.42, True),
    ]
    for pos, yaw, sc, ped_h, hb in seats:
        _add_flight_seat_parts(bms, pos, yaw, scale=sc, pedestal_h=ped_h, high_back=hb)

    # Low-profile brushed-steel & gunmetal rear-console deck conduit covers replacing `ck_scush[0..5]`
    add_beveled_box(bms["gunmetal"], (3.36, -3.34, 1.88), (0.56, 0.56, 0.16), bevel=0.025)
    add_beveled_box(bms["steel"],    (3.36, -3.34, 1.97), (0.46, 0.46, 0.03), bevel=0.008)
    add_beveled_box(bms["gunmetal"], (8.12, -3.14, 1.88), (1.56, 1.02, 0.16), bevel=0.025)
    add_beveled_box(bms["steel"],    (8.12, -3.14, 1.97), (1.42, 0.88, 0.03), bevel=0.008)

    mat_map = {
        "steel": "eh_brushed_steel",
        "gunmetal": "eh_gunmetal_frame",
        "bronze": "eh_bronze_trim",
        "saddle": "eh_leather_saddle",
        "charcoal": "eh_leather_charcoal",
        "amber": "eh_em_amber",
        "cyan": "eh_em_cyan",
    }
    return _finalize_material_bms(bms, mat_map, cache, "ebon_nav_seat", uv_scale=1.10)


def build_pr_ebon_lounge_seats(cache: EbonHawkMaterialCache) -> list[bpy.types.Object]:
    """Replaces `003ebof::mroom_Chair24..29` (2 deluxe Main-Hold armchairs + 3 curved center-bench booth seats)."""
    bms = {k: bmesh.new() for k in ("steel", "gunmetal", "bronze", "saddle", "charcoal")}
    # 2 Deluxe Armchairs (floor Z=1.84..3.26)
    _add_lounge_armchair_parts(bms, (17.15, -2.41, 1.84), -139.8, scale=(1.04, 1.04, 1.03))
    _add_lounge_armchair_parts(bms, (16.37, -1.46, 1.84), -121.4, scale=(1.04, 1.04, 1.03))
    # 3 Curved Booth Seats atop centrebendchair (Z=2.10..3.14)
    _add_booth_seat_parts(bms, (13.72, -5.66, 2.10), +135.0, scale=(1.02, 1.02, 1.02))
    _add_booth_seat_parts(bms, (14.14, -4.85, 2.10), +172.5, scale=(1.02, 1.02, 1.02))
    _add_booth_seat_parts(bms, (12.88, -6.10, 2.10),  +98.8, scale=(1.02, 1.02, 1.02))

    mat_map = {
        "steel": "eh_brushed_steel",
        "gunmetal": "eh_gunmetal_frame",
        "bronze": "eh_bronze_trim",
        "saddle": "eh_leather_saddle",
        "charcoal": "eh_leather_charcoal",
    }
    return _finalize_material_bms(bms, mat_map, cache, "ebon_lounge_seat", uv_scale=1.05)


def build_pr_ebon_sec_comp(cache: EbonHawkMaterialCache) -> list[bpy.types.Object]:
    """
    Bespoke Corellian Shipboard Security Surveillance Computer replacing `003ebob::Object134`
    (local X=[-1.25,-1.04], Y=[-1.60,-0.05], Z=[+2.60,+4.42], facing -X right behind `sec_system`!).
    Protrudes cleanly in front of `X=-1.13` room screen quads (zero Z-fighting, zero player collision!).
    """
    bms = {k: bmesh.new() for k in ("gunmetal", "steel", "bronze", "amber", "cyan", "green", "red")}

    yc = -0.825
    # 1. Main Armored Wall Chassis (sits flush on Object135 desk Z=2.60 up to Z=4.42, recessed into wall at X=-1.04)
    add_beveled_box(bms["gunmetal"], (-1.11, yc, 3.51), (0.16, 1.54, 1.80), bevel=0.024)
    # Brushed-durasteel vertical armor cheek rails & corner clamp gussets
    for ys in (-1.56, -0.09):
        add_beveled_box(bms["steel"], (-1.19, ys, 3.51), (0.12, 0.085, 1.76), bevel=0.018)
        for zs in (2.82, 3.52, 4.22):
            add_beveled_box(bms["bronze"], (-1.245, ys, zs), (0.032, 0.048, 0.065), bevel=0.006)
    # Heavy angled overhead glare hood / brow visor with subtle recessed camera-status header
    add_tapered_box(bms["gunmetal"], (-1.21, yc, 4.34), (0.28, 1.56), (0.22, 1.48), 0.14)
    add_beveled_box(bms["steel"], (-1.25, yc, 4.26), (0.18, 1.42, 0.045), bevel=0.010)
    # Dual vertical armored conduit pipes feeding cleanly into ceiling Loft03
    for yp in (-1.28, -0.37):
        add_tube_between(bms["steel"], (-1.08, yp, 4.38), (-1.08, yp, 4.58), 0.036, segs=12)
        add_torus_ring(bms["bronze"], (-1.08, yp, 4.42), 0.046, 0.012, major_segs=16, minor_segs=8)

    # 2. Recessed 2x2 Quad-Monitor Security CRT Bezel & Mullion Crossbars (front at X=-1.205, screen at X=-1.195!)
    # Outer bezel frame bars around Y=[-1.45, -0.20], Z=[+2.98, +4.20]
    add_beveled_box(bms["gunmetal"], (-1.215, yc, 4.21), (0.08, 1.32, 0.06), bevel=0.012)
    add_beveled_box(bms["gunmetal"], (-1.215, yc, 2.97), (0.08, 1.32, 0.06), bevel=0.012)
    add_beveled_box(bms["gunmetal"], (-1.215, -1.465, 3.59), (0.08, 0.06, 1.28), bevel=0.012)
    add_beveled_box(bms["gunmetal"], (-1.215, -0.185, 3.59), (0.08, 0.06, 1.28), bevel=0.012)
    # Crisp 2x2 inner mullion divider cross aligned pixel-perfect to pr_ebon_sec_cctv.png's gutters!
    # Top 4.8% is the full-width Aurebesh title bar (Z=4.125..4.18), so vertical bar runs Z=3.00..4.125,
    # and horizontal gutter sits at Z=3.562 (2.4% below screen center Z=3.59)!
    add_beveled_box(bms["steel"], (-1.206, yc, 3.562), (0.026, 0.016, 1.125), bevel=0.004)
    add_beveled_box(bms["steel"], (-1.206, yc, 3.562), (0.026, 1.24, 0.016), bevel=0.004)
    # Center junction brass security badge
    add_beveled_box(bms["bronze"], (-1.220, yc, 3.562), (0.012, 0.036, 0.036), bevel=0.003)

    # Camera live indicator LEDs along top bezel brow
    for idx, (yp, mat_k) in enumerate([
        (-1.30, "green"), (-1.18, "green"), (-1.06, "amber"),
        (-0.59, "green"), (-0.47, "green"), (-0.35, "red"),
    ]):
        add_beveled_box(bms[mat_k], (-1.26, yp, 4.26), (0.025, 0.048, 0.020), bevel=0.004)

    # 3. Lower Sloped Operator Surveillance Control Deck (Z=2.60..2.94, protruding forward to X=-1.31)
    add_beveled_box(bms["gunmetal"], (-1.21, yc, 2.77), (0.24, 1.44, 0.28), bevel=0.022)
    add_beveled_box(bms["steel"], (-1.26, yc, 2.86), (0.16, 1.32, 0.05), rot_xyz=(0.0, 0.34, 0.0), bevel=0.010)
    # 4 Backlit Camera Channel Selector Keys (CAM 01..04) + Encryption Lock Key
    for ci, yp in enumerate((-1.26, -1.10, -0.94, -0.78)):
        add_beveled_box(bms["cyan" if ci != 2 else "amber"], (-1.315, yp, 2.89), (0.028, 0.095, 0.024), rot_xyz=(0.0, 0.34, 0.0), bevel=0.005)
    # Tactile keypad cluster on right half
    for r in range(3):
        for c in range(4):
            ky = -0.58 + c * 0.085
            kz = 2.84 + r * 0.032
            kx = -1.325 + r * 0.026
            add_beveled_box(bms["bronze" if (r == 2 and c == 3) else "steel"], (kx, ky, kz), (0.022, 0.056, 0.022), rot_xyz=(0.0, 0.34, 0.0), bevel=0.004)
    # Encrypted security datacard reader slot + amber status LED on far left
    add_beveled_box(bms["gunmetal"], (-1.28, -1.42, 2.82), (0.09, 0.14, 0.14), bevel=0.012)
    add_beveled_box(bms["amber"], (-1.328, -1.42, 2.86), (0.014, 0.08, 0.016), bevel=0.003)
    # Cooling louver vents beneath control deck (rot_xyz=(0,0,-pi/2) faces -X!)
    add_louver_vent(bms["gunmetal"], bms["steel"], (-1.33, -1.14, 2.68), 0.38, 0.10, 0.022, n_slats=4, rot_xyz=(0.0, 0.0, -math.pi * 0.5))
    add_louver_vent(bms["gunmetal"], bms["steel"], (-1.33, -0.50, 2.68), 0.38, 0.10, 0.022, n_slats=4, rot_xyz=(0.0, 0.0, -math.pi * 0.5))

    mat_map = {
        "gunmetal": "eh_gunmetal_frame",
        "steel": "eh_brushed_steel",
        "bronze": "eh_bronze_trim",
        "amber": "eh_em_amber",
        "cyan": "eh_em_cyan",
        "green": "eh_em_green",
        "red": "eh_em_red",
    }
    objs = _finalize_material_bms(bms, mat_map, cache, "ebon_sec", uv_scale=1.15)

    # 4. Dedicated Planar 1:1 UV-Mapped 2x2 CCTV Surveillance Screen Quad (facing -X, right-side-up, 0 inverted UVs!)
    # add_quad_panel faces -Y at rot_xyz=(0,0,0); Rz(-pi/2) maps -Y -> -X and local -X (u=0,left) -> +Y (left of viewer looking +X)!
    bm_scr = bmesh.new()
    add_quad_panel(
        bm_scr,
        center=(-1.196, yc, 3.59),
        width=1.22,
        height=1.18,
        rot_xyz=(0.0, 0.0, -math.pi * 0.5),
    )
    ensure_positive_uvs(bm_scr)
    scr_obj = make_mesh_obj("ebon_sec_cctv_screen", bm_scr, cache.get("eh_sec_cctv"), smooth=False, recalc=False)
    if scr_obj is not None:
        objs.append(scr_obj)
    return objs


def _add_lofted_rings(bm: bmesh.types.BMesh, rings: list[list[tuple[float, float, float]]], cap_start: bool = True, cap_end: bool = True) -> None:
    sub = bmesh.new()
    n = len(rings[0])
    v_rings = [[sub.verts.new(Vector(p)) for p in ring] for ring in rings]
    for s in range(len(v_rings) - 1):
        r0, r1 = v_rings[s], v_rings[s + 1]
        for i in range(n):
            j = (i + 1) % n
            sub.faces.new((r0[i], r0[j], r1[j], r1[i]))
    if cap_start:
        sub.faces.new(list(reversed(v_rings[0])))
    if cap_end:
        sub.faces.new(v_rings[-1])
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    _merge_sub(bm, sub, recalc=False)


def _hull_ring_xz(cx: float, cz: float, y: float, hw: float, top_h: float, bot_h: float, top_f: float = 0.64, bot_f: float = 0.68) -> list[tuple[float, float, float]]:
    tw = hw * top_f
    bw = hw * bot_f
    mt = top_h * 0.24
    mb = -bot_h * 0.24
    return [
        (cx + tw, y, cz + top_h),
        (cx - tw, y, cz + top_h),
        (cx - hw, y, cz + mt),
        (cx - hw, y, cz + mb),
        (cx - bw, y, cz - bot_h),
        (cx + bw, y, cz - bot_h),
        (cx + hw, y, cz + mb),
        (cx + hw, y, cz + mt),
    ]


def build_pr_ebon_cockpit_hull(cache: EbonHawkMaterialCache) -> list[bpy.types.Object]:
    """
    High-craft weathered Corellian Dynamic-Class exterior forward hull visible through `003ebop` cockpit windows.
    Replaces vanilla 229-face `003ebop::Ship` inside exact audited bounds:
      X=[-21.97, +32.73], Y=[-34.40, -2.42], Z=[-3.42, +11.06]
    Strictly maintains Y <= -2.42 and clears cockpit walls X=[+1.53,+9.27] with zero interior clipping!
    Sculpted with sleek chamfered Dynamic-Class hull chines (zero rectangular slabs!).
    """
    bms = {k: bmesh.new() for k in ("bone", "crimson", "steel", "gunmetal", "bronze", "amber", "red", "green")}

    # 1. Sleek Tapered Cockpit Cheek Fairings (directly outside port & starboard side windows, strictly Y <= -2.55!)
    # Port cheek fairing (X=[-2.4, +1.35], Y=[-6.8, -2.58])
    port_cheek = [
        _hull_ring_xz(-0.65, 3.15, -2.60, 1.85, 2.35, 2.15, 0.58, 0.62),
        _hull_ring_xz(-0.85, 3.15, -4.60, 2.25, 2.85, 2.60, 0.62, 0.66),
        _hull_ring_xz(-1.45, 3.15, -7.20, 2.85, 3.15, 2.85, 0.66, 0.70),
    ]
    _add_lofted_rings(bms["bone"], port_cheek, cap_start=True, cap_end=True)
    add_beveled_box(bms["crimson"], (-0.75, -4.60, 5.55), (2.40, 3.40, 0.24), rot_xyz=(0.0, 0.14, 0.0), bevel=0.05)
    add_beveled_box(bms["gunmetal"], (1.18, -4.45, 3.15), (0.30, 2.80, 1.95), bevel=0.05)
    add_louver_vent(bms["gunmetal"], bms["steel"], (1.34, -4.45, 3.18), 2.10, 1.25, 0.14, n_slats=6, rot_xyz=(0.0, 0.0, math.pi * 0.5))
    add_tube_between(bms["steel"], (1.05, -2.85, 4.35), (1.05, -6.40, 4.35), 0.13, segs=12)
    add_tube_between(bms["steel"], (1.05, -2.85, 1.95), (1.05, -6.40, 1.95), 0.13, segs=12)
    add_beveled_box(bms["amber"], (0.35, -2.56, 3.25), (0.58, 0.12, 0.26), bevel=0.02)

    # Starboard cheek fairing (X=[+9.45, +16.8], Y=[-7.2, -2.58])
    stbd_cheek = [
        _hull_ring_xz(11.65, 3.20, -2.60, 2.05, 2.35, 2.15, 0.58, 0.62),
        _hull_ring_xz(12.40, 3.20, -4.70, 2.95, 2.85, 2.60, 0.62, 0.66),
        _hull_ring_xz(13.60, 3.20, -7.40, 4.20, 3.20, 2.90, 0.66, 0.70),
    ]
    _add_lofted_rings(bms["bone"], stbd_cheek, cap_start=True, cap_end=True)
    add_beveled_box(bms["crimson"], (12.60, -4.70, 5.60), (3.40, 3.50, 0.24), rot_xyz=(0.0, -0.14, 0.0), bevel=0.05)
    add_beveled_box(bms["gunmetal"], (9.60, -4.50, 3.20), (0.30, 2.85, 2.00), bevel=0.05)
    add_louver_vent(bms["gunmetal"], bms["steel"], (9.44, -4.50, 3.22), 2.10, 1.25, 0.14, n_slats=6, rot_xyz=(0.0, 0.0, -math.pi * 0.5))
    add_tube_between(bms["steel"], (9.74, -2.85, 4.40), (9.74, -6.50, 4.40), 0.13, segs=12)
    add_tube_between(bms["steel"], (9.74, -2.85, 2.00), (9.74, -6.50, 2.00), 0.13, segs=12)
    add_beveled_box(bms["amber"], (10.55, -2.56, 3.25), (0.58, 0.12, 0.26), bevel=0.02)

    # Starboard Sleek Chamfered Boarding-Bay Bridge Wing connecting cheek to starboard mandible!
    bridge_rings = [
        _hull_ring_xz(19.60, 3.30, -6.20, 7.60, 2.35, 2.25, 0.72, 0.74),
        _hull_ring_xz(19.60, 3.30, -8.50, 8.20, 2.95, 2.75, 0.74, 0.76),
        _hull_ring_xz(19.60, 3.30, -11.20, 7.80, 2.45, 2.35, 0.72, 0.74),
    ]
    _add_lofted_rings(bms["bone"], bridge_rings, cap_start=True, cap_end=True)
    add_beveled_box(bms["crimson"], (19.60, -8.50, 6.26), (11.40, 2.90, 0.22), bevel=0.05)
    add_beveled_box(bms["gunmetal"], (19.60, -6.15, 3.30), (12.20, 0.36, 1.55), bevel=0.06)
    for ri in range(6):
        rx = 14.2 + ri * 2.15
        add_beveled_box(bms["steel"], (rx, -6.08, 3.30), (0.28, 0.45, 1.75), bevel=0.04)
    add_tube_between(bms["steel"], (13.4, -6.02, 4.35), (25.8, -6.02, 4.35), 0.20, segs=14)
    add_tube_between(bms["steel"], (13.4, -6.02, 2.25), (25.8, -6.02, 2.25), 0.20, segs=14)

    # 2. Sleek Chamfered Corellian Dynamic-Class Port & Starboard Mandibles (lofted armor chines, ZERO boxy walls!)
    for side, cx, inner_s in (("port", -18.30, +1.0), ("stbd", +27.40, -1.0)):
        mand_rings = [
            _hull_ring_xz(cx + inner_s * 0.65, 3.60,  -2.55, 2.45, 2.65, 2.45, 0.62, 0.66),
            _hull_ring_xz(cx + inner_s * 0.25, 3.65,  -6.50, 3.40, 4.20, 3.85, 0.64, 0.68),
            _hull_ring_xz(cx - inner_s * 0.05, 3.70, -12.50, 3.65, 5.15, 4.65, 0.66, 0.70),
            _hull_ring_xz(cx - inner_s * 0.30, 3.70, -21.50, 3.15, 4.60, 4.20, 0.66, 0.70),
            _hull_ring_xz(cx - inner_s * 0.55, 3.65, -29.50, 2.25, 3.35, 3.05, 0.64, 0.68),
            _hull_ring_xz(cx - inner_s * 0.75, 3.60, -33.60, 1.25, 1.95, 1.80, 0.64, 0.68),
        ]
        _add_lofted_rings(bms["bone"], mand_rings, cap_start=True, cap_end=True)

        # Recessed Inner-Flank Waist Mechanical Trench + Structural Bulkhead Ribs + Braided Pipes!
        trench_rings = [
            _hull_ring_xz(cx + inner_s * 0.65, 3.65,  -4.00, 3.05, 0.85, 0.85, 0.96, 0.96),
            _hull_ring_xz(cx - inner_s * 0.05, 3.70, -12.50, 3.78, 1.05, 1.05, 0.96, 0.96),
            _hull_ring_xz(cx - inner_s * 0.30, 3.70, -21.50, 3.28, 0.95, 0.95, 0.96, 0.96),
            _hull_ring_xz(cx - inner_s * 0.55, 3.65, -29.00, 2.38, 0.75, 0.75, 0.96, 0.96),
        ]
        _add_lofted_rings(bms["gunmetal"], trench_rings, cap_start=False, cap_end=False)

        # Bold Weathered Burnt-Crimson Dynamic-Class Warpaint Armor Panels hugging the beveled upper & lower chines!
        add_beveled_box(bms["crimson"], (cx + inner_s * 2.55, -10.50, 6.95), (0.48, 11.50, 1.65), rot_xyz=(0.0, inner_s * -0.32, 0.0), bevel=0.08)
        add_beveled_box(bms["crimson"], (cx + inner_s * 2.55, -10.50, 0.55), (0.48, 11.50, 1.55), rot_xyz=(0.0, inner_s * 0.32, 0.0), bevel=0.08)
        add_beveled_box(bms["crimson"], (cx + inner_s * 2.15, -23.00, 6.45), (0.45, 11.00, 1.45), rot_xyz=(0.0, inner_s * -0.30, 0.0), bevel=0.08)

        # Structural bulkhead ribs & horizontal coolant pipes along the visible inner mandible waist trench!
        for yi in range(10):
            ry = -4.8 - yi * 2.65
            # interpolate inner X edge cleanly along mandible taper
            t = max(0.0, min(1.0, (-ry - 4.8) / 25.0))
            rx_edge = cx + inner_s * (3.55 - 1.35 * t)
            add_beveled_box(bms["steel"], (rx_edge, ry, 3.68), (0.36, 0.34, 2.20), bevel=0.04)
        for zp in (2.95, 3.68, 4.40):
            add_tube_between(bms["steel"], (cx + inner_s * 3.55, -4.5, zp), (cx + inner_s * 2.20, -29.5, zp), 0.16, segs=12)

        # Circular Corellian Exhaust Vent Louvers mounted on the sloped inner-dorsal hull chine!
        for vy in (-8.5, -14.5, -20.5):
            vx = cx + inner_s * 2.65
            _cyl_between(bms["steel"], (vx - inner_s * 0.18, vy, 5.85), (vx + inner_s * 0.25, vy, 6.25), 0.95, 0.86, segs=20)
            _cyl_between(bms["gunmetal"], (vx + inner_s * 0.08, vy, 6.08), (vx + inner_s * 0.28, vy, 6.28), 0.68, 0.65, segs=18)

        # Forward Mandible Docking Clamp Jaw + Warm Halogen Bow Floodlights (at Y=-2.50)
        add_beveled_box(bms["gunmetal"], (cx + inner_s * 0.65, -2.62, 3.60), (3.40, 0.45, 2.80), bevel=0.08)
        add_beveled_box(bms["amber"], (cx + inner_s * 1.55, -2.44, 4.10), (0.95, 0.14, 0.45), bevel=0.03)
        add_beveled_box(bms["amber"], (cx + inner_s * 1.55, -2.44, 3.10), (0.95, 0.14, 0.45), bevel=0.03)

        # Dual Heavy Forward Wingtip Laser Cannons visible out the port & starboard cockpit viewports!
        gx = cx + inner_s * 3.75
        add_beveled_box(bms["gunmetal"], (gx, -9.20, 3.75), (1.10, 4.80, 1.55), bevel=0.10)
        for gz in (3.22, 4.28):
            _cyl_between(bms["steel"], (gx, -6.80, gz), (gx, -2.55, gz), 0.24, 0.17, segs=16)
            add_torus_ring(bms["bronze"], (gx, -4.60, gz), 0.25, 0.065, major_segs=16, minor_segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            add_beveled_box(bms["amber"], (gx, -2.50, gz), (0.20, 0.12, 0.20), bevel=0.02)

        # Subtle Port-Red / Starboard-Green Wingtip Navigation Beacons
        nav_k = "red" if side == "port" else "green"
        add_beveled_box(bms[nav_k], (cx + inner_s * 2.75, -3.40, 6.20), (0.36, 0.48, 0.30), bevel=0.04)

    mat_map = {
        "bone": "eh_hull_bone",
        "crimson": "eh_hull_crimson",
        "steel": "eh_brushed_steel",
        "gunmetal": "eh_gunmetal_frame",
        "bronze": "eh_bronze_trim",
        "amber": "eh_em_amber",
        "red": "eh_em_red",
        "green": "eh_em_green",
    }
    return _finalize_material_bms(bms, mat_map, cache, "ebon_ck_hull", uv_scale=0.14)


# ==============================================================================
# 4. MAIN CLI ENTRYPOINT
# ==============================================================================

def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser()
    ap.add_argument("--cctv-png", type=str, default=None, help="Optional path to live 4-room CCTV PNG for pr_ebon_sec_comp.glb")
    ap.add_argument("--only", type=str, default=None, help="Comma-separated list of asset stems to build")
    ap.add_argument("--out-dir", type=Path, default=None, help="Optional output directory for .glb files")
    args = ap.parse_args(argv)

    models_dir = args.out_dir.resolve() if args.out_dir else (REPO_ROOT / "pack" / "models")
    cctv_path = Path(args.cctv_png) if args.cctv_png else None
    only_set = {s.strip().lower() for s in args.only.split(",")} if args.only else None

    builders = [
        ("pr_ebon_cockpit_hull.glb",  build_pr_ebon_cockpit_hull,  None),
        ("pr_ebon_cockpit_seats.glb", build_pr_ebon_cockpit_seats, None),
        ("pr_ebon_nav_seats.glb",     build_pr_ebon_nav_seats,     None),
        ("pr_ebon_lounge_seats.glb",  build_pr_ebon_lounge_seats,  None),
        ("pr_ebon_sec_comp.glb",      build_pr_ebon_sec_comp,      None),
    ]

    with tempfile.TemporaryDirectory(prefix="pr_ebon_props_") as tmp:
        cache = EbonHawkMaterialCache(Path(tmp), cctv_png_path=cctv_path)
        for fname, fn, min_z in builders:
            stem = Path(fname).stem.lower()
            if only_set and stem not in only_set:
                continue
            clear_scene()
            cache.reset_for_scene()
            objs = fn(cache)
            out_path = models_dir / fname
            bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=min_z)
            sz = tuple(bmax[i] - bmin[i] for i in range(3))
            kb = out_path.stat().st_size / 1024.0
            print(
                f"  [OK] {fname:28s} | {kb:6.1f} KB | "
                f"size=({sz[0]:.2f},{sz[1]:.2f},{sz[2]:.2f}) "
                f"X=[{bmin[0]:+.2f},{bmax[0]:+.2f}] Y=[{bmin[1]:+.2f},{bmax[1]:+.2f}] Z=[{bmin[2]:+.2f},{bmax[2]:+.2f}]"
            )


if __name__ == "__main__":
    main()
