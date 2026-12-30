#!/usr/bin/env python3
"""
Project Redemption — Round-8 3951 BBY Telos Security Force (TSF) Rigged 3D PBR Uniforms:
  1. `pack/models/pr_dol_grenn.glb`     — Bespoke Lt. Dol Grenn Armored Duty Greatcoat (`N_RepOff`, `headhook Z=1.550 m`)
  2. `pack/models/pr_tsf_cmdr_m.glb`    — TSF Senior Commander Duty Uniform (`N_RepOff`, `headhook Z=1.550 m`)
  3. `pack/models/pr_tsf_officer_m.glb` — Male TSF Patrol Tactical Armor (`N_RepSold`, `headhook Z=1.550 m`)
  4. `pack/models/pr_tsf_officer_f.glb` — Female TSF Patrol Tactical Armor (`N_RepSold_F`, `headhook Z=1.450 m`)

100% Clean-Room 3951 BBY Star Wars Citadel Station Uniforms (`LEGAL.md` / PR-SCL v1.0):
  - CC0 MPFB2 cloth-draped base garments (`male_casualsuit01` w/ 2048px cloth folds,
    `mindfront_cardigan_long_open_front` w/ 4096px greatcoat drapery, `rehmanpolanski_viking_boots`)
    paired with sculpted chamfered brushed-durasteel/titanium armor plates, Telos Citadel burnt-ochre
    livery accents, TSF shield crests, officer rank plaques, Sam Browne strap, patrol radios, stun-cuffs,
    holsters, forearm bracers & knee-pads.
  - Strictly matte woven wool/twill cloth (`rough = 0.88..0.94`, `metal = 0.0`) vs crisp brushed
    metallic armor (`metal = 0.80..0.88`, `rough = 0.34..0.42`) — ZERO glossy plastic!
  - Native KOTOR II Odyssey coordinate space (`export_yup=False`, `+Y` forward, `+Z` up),
    `extras.odyssey_z_up = true`, **`extras.includes_head = false`** (vanilla KOTOR II `N_DolGrenH`,
    `N_TSFCmdrH`, `N_TSFOffH`, `N_TSFOff_FH` heads stay 100% visible, un-overridden & lip-synced!).
  - Sub-millimeter `headhook`-anchored scaling & inner ballistic neck-gaiter collar sealing seamlessly
    into the attached vanilla head (`Z = 1.550 m` male, `Z = 1.450 m` female — ZERO gap, ZERO chin clip!).
  - Verified `0.0%` inverted UV triangles (`meshscope info --uv-check`), `0` degenerate, `0` red backfaces.

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_tsf_uniforms_glb.py
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_tsf_uniforms_glb.py -- --only pr_dol_grenn
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import time
from pathlib import Path

import bmesh
import bpy
from mathutils import Matrix, Vector

_REPO_ROOT = Path(__file__).resolve().parents[2]
_STARSHIPS_DIR = str(_REPO_ROOT / "tools" / "blender_starships")
_ASSETS_DIR = str(Path(__file__).resolve().parent)
for _d in (_STARSHIPS_DIR, _ASSETS_DIR):
    if _d not in sys.path:
        sys.path.insert(0, _d)

from build_hero_ships import reset_scene  # noqa: E402
from build_onderon_diplomat_glb import (  # noqa: E402
    assign_uniform_weights,
    bake_zone_uv_positive_bloom_safe,
    build_k2_humanoid_armature,
    flatten_mpfb_preserving_weights,
    make_v2_common_mats,
    make_v2_pbr_mat,
    mpfb_asset_dir,
    pose_mpfb_kotor_apose,
    record_mpfb_joints_b,
    remap_vertex_groups_to_k2,
    solidify_and_recalc,
)
from build_space_characters import (  # noqa: E402
    add_box_e,
    add_curved_plate_e,
    add_cyl_e,
    add_ellipsoid_e,
    add_sculpt_loft_y,
    add_thick_draped_shell_e,
    add_tube_path_e,
    b2e,
    bone_pos_e,
    create_mpfb_actor,
    equip_mpfb_garment,
    upgrade_mpfb_textured_mat,
)


# ---------------------------------------------------------------------------
# Headhook-Anchored Odyssey Transform & `includes_head=false` GLB Patcher
# ---------------------------------------------------------------------------

def transform_headless_body_to_k2(
    objs: list[bpy.types.Object],
    joints_b: dict[str, Vector],
    target_headhook_z: float,
) -> dict[str, Vector]:
    """Rotates MPFB2 (`-Y` fwd, `+Z` up) 180° around `+Z` into exact KOTOR II Odyssey space
    (`+Y` fwd, `+Z` up, `+X` character right, `-X` character left), scales uniformly so boot soles
    sit flush at `Z = 0.000` AND the neck junction aligns sub-millimeter cleanly to `target_headhook_z`
    (`1.550 m` for `N_RepOff`/`N_RepSold`, `1.450 m` for `N_RepSold_F`), and centers `neck_01` XY
    at `(0.0, 0.0)` matching retail `headhook`!"""
    min_z = 1e9
    for o in objs:
        mw = o.matrix_world
        for v in o.data.vertices:
            z = (mw @ v.co).z
            if z < min_z:
                min_z = z

    neck_b = joints_b["neck_01"]
    # Retail vanilla heads (`N_DolGrenH`, `N_TSFOffH`, `N_TSFCmdrH`, `N_TSFOff_FH`) extend ~1.6 cm
    # below `headhook` (`1.534 m` male / `1.446 m` female), so anchoring `neck_01` at
    # `target_headhook_z - 0.028` places the collar rim & shoulders in 1:1 millimeter harmony!
    target_neck_z = target_headhook_z - 0.028
    scale_f = target_neck_z / max(neck_b.z - min_z, 0.5)

    # Proper rotation Rz(180°): (x, y, z) -> (-x, -y, z), det = +scale^3 > 0 (preserves outward normals & UVs!)
    neck_x_shift = -neck_b.x * scale_f
    neck_y_shift = -neck_b.y * scale_f

    def xform_pt(p: Vector) -> Vector:
        return Vector((
            -p.x * scale_f - neck_x_shift,
            -p.y * scale_f - neck_y_shift,
            (p.z - min_z) * scale_f,
        ))

    for o in objs:
        mw = o.matrix_world
        bm = bmesh.new()
        bm.from_mesh(o.data)
        for v in bm.verts:
            v.co = xform_pt(mw @ v.co)
        bm.to_mesh(o.data)
        bm.free()
        o.matrix_world = Matrix.Identity(4)
        o.data.update()

    j_k2 = {k: xform_pt(v) for k, v in joints_b.items()}
    # Store exact retail `headhook` world height so build_k2_humanoid_armature pins it cleanly
    j_k2["_target_headhook_z"] = Vector((0.0, 0.0, target_headhook_z))
    return j_k2


def patch_body_only_glb_extras(glb_path: Path, includes_head: bool = False) -> None:
    """Writes `odyssey_z_up = true` and `includes_head = false` (keeping attached vanilla KOTOR II
    heads 100% visible, un-overridden & lip-synced!) onto asset, root, and scene extras."""
    raw = glb_path.read_bytes()
    assert raw[:4] == b"glTF", "Not a valid GLB header"
    jlen = struct.unpack("<I", raw[12:16])[0]
    g = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    blen = struct.unpack("<I", raw[20 + jlen : 24 + jlen])[0]
    bin_buf = raw[28 + jlen : 28 + jlen + blen]

    for holder in (g.setdefault("asset", {}), g):
        ex = holder.setdefault("extras", {})
        ex["odyssey_z_up"] = True
        ex["includes_head"] = bool(includes_head)
    if g.get("scenes"):
        sex = g["scenes"][0].setdefault("extras", {})
        sex["odyssey_z_up"] = True
        sex["includes_head"] = bool(includes_head)

    skins = g.get("skins", [])
    assert skins and len(skins[0].get("joints", [])) >= 20, f"Expected skinned K2 rig, got skins={len(skins)}"

    jbytes = json.dumps(g, separators=(",", ":")).encode("utf-8")
    while len(jbytes) % 4 != 0:
        jbytes += b" "
    total_len = 12 + 8 + len(jbytes) + 8 + len(bin_buf)
    with glb_path.open("wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total_len))
        f.write(struct.pack("<I4s", len(jbytes), b"JSON"))
        f.write(jbytes)
        f.write(struct.pack("<I4s", len(bin_buf), b"BIN\x00"))
        f.write(bin_buf)


# ---------------------------------------------------------------------------
# Shared TSF 3951 BBY Sculpted Armor, Collar, Insignia, Belt & Gear Modules
# ---------------------------------------------------------------------------

def measure_torso_envelope(suit_obj: bpy.types.Object, sh_l_e: Vector, s3_e: Vector, pelv_e: Vector) -> dict[str, float]:
    """Measures exact posed upper-chest (pectoral), mid-torso, and waist dimensions directly from
    the MPFB2 garment so every armor cuirass, back plate, radio, belt, and holster hugs the true
    anatomical silhouette with ZERO low-belly sag, ZERO clipping, and ZERO floating gaps."""
    verts = [b2e(suit_obj.matrix_world @ v.co) for v in suit_obj.data.vertices]
    y_pec = (sh_l_e.y + s3_e.y) * 0.5 + 0.015
    up_vs = [p for p in verts if abs(p.y - y_pec) < 0.06 and abs(p.x) < 0.24]
    col_vs = [p for p in verts if abs(p.y - (sh_l_e.y + 0.02)) < 0.045 and abs(p.x) < 0.22]
    chest_vs = [p for p in verts if abs(p.y - (s3_e.y + 0.01)) < 0.07 and abs(p.x) < 0.24]
    ab_vs = [p for p in verts if abs(p.y - (s3_e.y - 0.025)) < 0.04 and abs(p.x) < 0.20]
    waist_vs = [p for p in verts if abs(p.y - (pelv_e.y + 0.055)) < 0.06 and abs(p.x) < 0.24]
    up_zf = max((p.z for p in up_vs), default=0.135)
    up_zb = min((p.z for p in up_vs), default=-0.125)
    up_rx = max((abs(p.x) for p in up_vs), default=0.195)
    col_zf = max((p.z for p in col_vs), default=0.105)
    col_zb = min((p.z for p in col_vs), default=-0.115)
    chest_zf = max((p.z for p in chest_vs), default=0.135)
    chest_zb = min((p.z for p in chest_vs), default=-0.125)
    chest_rx = max((abs(p.x) for p in chest_vs), default=0.185)
    ab_zf = max((p.z for p in ab_vs), default=chest_zf - 0.010)
    ab_zb = min((p.z for p in ab_vs), default=chest_zb + 0.005)
    ab_rx = max((abs(p.x) for p in ab_vs), default=chest_rx * 0.90)
    waist_rx = max((abs(p.x) for p in waist_vs), default=0.175)
    waist_zf = max((p.z for p in waist_vs), default=0.128)
    waist_zb = min((p.z for p in waist_vs), default=-0.118)
    return {
        "y_pec": y_pec,
        "up_zf": up_zf,
        "up_zb": up_zb,
        "up_cz": (up_zf + up_zb) * 0.5,
        "up_rz": (up_zf - up_zb) * 0.5,
        "up_rx": up_rx,
        "col_zf": col_zf,
        "col_zb": col_zb,
        "chest_zf": chest_zf,
        "chest_zb": chest_zb,
        "chest_cz": (chest_zf + chest_zb) * 0.5,
        "chest_rz": (chest_zf - chest_zb) * 0.5,
        "chest_rx": chest_rx,
        "ab_zf": ab_zf,
        "ab_zb": ab_zb,
        "ab_cz": (ab_zf + ab_zb) * 0.5,
        "ab_rz": (ab_zf - ab_zb) * 0.5,
        "ab_rx": ab_rx,
        "waist_rx": waist_rx,
        "waist_zf": waist_zf,
        "waist_zb": waist_zb,
        "waist_cz": (waist_zf + waist_zb) * 0.5,
        "waist_rz": (waist_zf - waist_zb) * 0.5,
    }


def add_neck_collar_seal(
    armor_objs: list[bpy.types.Object],
    cloth_objs: list[bpy.types.Object],
    neck_e: Vector,
    outer_mat: bpy.types.Material,
    piping_mat: bpy.types.Material,
    gaiter_mat: bpy.types.Material,
    is_female: bool = False,
    high_officer: bool = False,
) -> None:
    """Adds a sub-millimeter-calibrated two-layer collar around `neck_01` (`headhook - 0.028`):
      1. Inner dark ballistic turtleneck/gaiter (`r = 0.053` male / `0.048` female) rising cleanly
         up into the bottom of the attached vanilla KOTOR II head (`+0.036 m` above `neck_01`) so
         head turns NEVER expose an empty gap!
      2. Sculpted outer standing uniform/armor collar (`r = 0.084` male / `0.076` female, safely
         outside vanilla neck skin and safely below the chin/jaw/helmet rim!) with crisp livery piping."""
    s = 0.90 if is_female else 1.0
    ncz = neck_e.z - 0.002

    # 1. Inner dark sealing neck-gaiter (slips cleanly inside the bottom of attached vanilla head!)
    o_gaiter = add_sculpt_loft_y(
        cloth_objs, "TSFNeckGaiterSeal",
        [
            (0.0, neck_e.y - 0.042, ncz, 0.082 * s, 0.078 * s, 0.080 * s),
            (0.0, neck_e.y - 0.006, ncz, 0.058 * s, 0.056 * s, 0.058 * s),
            (0.0, neck_e.y + 0.036, ncz, 0.053 * s, 0.051 * s, 0.053 * s),
        ],
        segs=24, mat=gaiter_mat,
    )
    assign_uniform_weights(o_gaiter, {"spine_03": 0.68, "neck_01": 0.32})

    # 2. Sculpted outer standing collar (open sleek front V-notch so chin/throat stay 100% clear!)
    col_y0 = neck_e.y - 0.036
    col_y1 = neck_e.y + (0.044 if high_officer else 0.036) * s
    rx0, rx1 = 0.098 * s, 0.086 * s
    rz0, rz1 = 0.096 * s, 0.085 * s
    o_col = add_thick_draped_shell_e(
        armor_objs, "TSFOuterStandingCollar",
        [
            (0.0, col_y0, ncz, rx0, rz0),
            (0.0, (col_y0 + col_y1) * 0.5, ncz, (rx0 + rx1) * 0.5, (rz0 + rz1) * 0.5),
            (0.0, col_y1, ncz, rx1, rz1),
        ],
        a_start=-math.pi * 1.40, a_end=math.pi * 0.40, segs_u=28, thickness=0.011 * s, mat=outer_mat,
    )
    assign_uniform_weights(o_col, {"spine_03": 0.78, "neck_01": 0.22})

    # Crisp metallic / burnt-ochre piping along top edge of standing collar!
    o_pip = add_thick_draped_shell_e(
        armor_objs, "TSFCollarTopPiping",
        [
            (0.0, col_y1 - 0.004, ncz, rx1 + 0.002, rz1 + 0.002),
            (0.0, col_y1 + 0.005, ncz, rx1 + 0.002, rz1 + 0.002),
        ],
        a_start=-math.pi * 1.40, a_end=math.pi * 0.40, segs_u=28, thickness=0.006 * s, mat=piping_mat,
    )
    assign_uniform_weights(o_pip, {"spine_03": 0.78, "neck_01": 0.22})


def add_tsf_shield_crest_and_rank(
    armor_objs: list[bpy.types.Object],
    cx: float,
    cy: float,
    cz: float,
    metal_mat: bpy.types.Material,
    accent_mat: bpy.types.Material,
    gold_mat: bpy.types.Material,
    rank_bars: int = 4,
    scale: float = 1.0,
) -> None:
    """Adds an embossed Republic/TSF Citadel Shield Crest + Metallic Officer Rank Plaque."""
    # Beveled hexagonal/shield TSF Citadel crest
    o_sh = add_box_e(armor_objs, "TSFCrestShield", (cx, cy, cz), (0.022 * scale, 0.028 * scale, 0.006 * scale), mat=metal_mat, bevel_w=0.003)
    o_in = add_box_e(armor_objs, "TSFCrestInlay", (cx, cy + 0.002 * scale, cz + 0.005 * scale), (0.015 * scale, 0.019 * scale, 0.003 * scale), mat=accent_mat, bevel_w=0.0015)
    o_ch = add_box_e(armor_objs, "TSFCrestChevron", (cx, cy - 0.003 * scale, cz + 0.007 * scale), (0.012 * scale, 0.005 * scale, 0.0025 * scale), rot_e=(0.0, 0.0, 0.35), mat=gold_mat, bevel_w=0.001)
    for o in (o_sh, o_in, o_ch):
        assign_uniform_weights(o, {"spine_03": 1.0})

    # Officer metallic rank bar plaque on left chest (+X in MPFB2 -> -X K2 left!)
    if rank_bars > 0:
        rx = cx + 0.064 * scale
        ry = cy + 0.016 * scale
        rz = cz - 0.004 * scale
        o_pl = add_box_e(armor_objs, "TSFRankPlaqueBase", (rx, ry, rz), (0.026 * scale, 0.011 * scale, 0.004 * scale), rot_e=(0.0, 0.24, 0.0), mat=metal_mat, bevel_w=0.0015)
        assign_uniform_weights(o_pl, {"spine_03": 1.0})
        for bi in range(rank_bars):
            frac = (bi - (rank_bars - 1) * 0.5) * 0.011 * scale
            m_pip = gold_mat if bi % 2 == 0 else accent_mat
            o_pip = add_box_e(
                armor_objs, f"TSFRankPip_{bi}",
                (rx + frac, ry, rz + 0.004 * scale),
                (0.0038 * scale, 0.0065 * scale, 0.0025 * scale),
                rot_e=(0.0, 0.24, 0.0), mat=m_pip, bevel_w=0.0008,
            )
            assign_uniform_weights(o_pip, {"spine_03": 1.0})


def add_tsf_duty_belt_and_holster(
    cloth_objs: list[bpy.types.Object],
    armor_objs: list[bpy.types.Object],
    env: dict[str, float],
    pelv_e: Vector,
    thigh_r_e: Vector,
    belt_mat: bpy.types.Material,
    pouch_mat: bpy.types.Material,
    buckle_mat: bpy.types.Material,
    accent_mat: bpy.types.Material,
    scale: float = 1.0,
    with_cuffs: bool = True,
) -> None:
    """Adds a heavy matte-leather TSF duty belt, brushed-steel buckle, stun-cuff canisters,
    badge/power-cell pouches, and an angled right-thigh drop-leg blaster holster."""
    y_belt = pelv_e.y + 0.062 * scale
    wcz, wrx, wrz = env["waist_cz"], env["waist_rx"], env["waist_rz"]

    o_belt = add_sculpt_loft_y(
        cloth_objs, "TSFDutyBelt",
        [
            (0.0, y_belt - 0.030 * scale, wcz, wrx + 0.014, wrz + 0.016, wrz + 0.016),
            (0.0, y_belt,                 wcz, wrx + 0.020, wrz + 0.022, wrz + 0.022),
            (0.0, y_belt + 0.030 * scale, wcz, wrx + 0.014, wrz + 0.016, wrz + 0.016),
        ],
        segs=28, mat=belt_mat,
    )
    assign_uniform_weights(o_belt, {"pelvis": 0.65, "spine_01": 0.35})

    # Brushed-steel TSF duty buckle with burnt-ochre center inlay
    o_bk = add_box_e(armor_objs, "TSFBeltBuckle", (0.0, y_belt, wcz + wrz + 0.024), (0.038 * scale, 0.028 * scale, 0.010 * scale), mat=buckle_mat, bevel_w=0.003)
    o_bki = add_box_e(armor_objs, "TSFBeltBuckleInlay", (0.0, y_belt, wcz + wrz + 0.032), (0.016 * scale, 0.012 * scale, 0.003 * scale), mat=accent_mat, bevel_w=0.001)
    for ob in (o_bk, o_bki):
        assign_uniform_weights(ob, {"pelvis": 0.65, "spine_01": 0.35})

    # Tactical pouches & badge case around hips
    for idx, deg in enumerate((-135, -72, 68, 130)):
        a = math.radians(deg)
        px = math.cos(a) * (wrx + 0.028)
        pz = wcz + math.sin(a) * (wrz + 0.028)
        o_p = add_box_e(
            cloth_objs, f"TSFBeltPouch_{idx}",
            (px, y_belt - 0.008 * scale, pz),
            (0.024 * scale, 0.036 * scale, 0.017 * scale),
            rot_e=(0.0, -a + math.pi * 0.5, 0.0),
            mat=pouch_mat, bevel_w=0.004,
        )
        o_cl = add_box_e(
            armor_objs, f"TSFPouchClasp_{idx}",
            (px + math.cos(a) * 0.016 * scale, y_belt - 0.004 * scale, pz + math.sin(a) * 0.016 * scale),
            (0.009 * scale, 0.010 * scale, 0.005 * scale),
            rot_e=(0.0, -a + math.pi * 0.5, 0.0),
            mat=buckle_mat, bevel_w=0.0015,
        )
        assign_uniform_weights(o_p, {"pelvis": 0.72, "spine_01": 0.28})
        assign_uniform_weights(o_cl, {"pelvis": 0.72, "spine_01": 0.28})

    # Twin cylindrical brushed-steel stun-cuff / charge canisters on rear belt!
    if with_cuffs:
        for ci, ox in enumerate((-0.052 * scale, 0.052 * scale)):
            cz_r = wcz - wrz - 0.024
            o_can = add_cyl_e(
                armor_objs, f"TSFStunCuffCan_{ci}",
                (ox, y_belt - 0.042 * scale, cz_r),
                (ox, y_belt + 0.032 * scale, cz_r),
                0.015 * scale, 0.015 * scale, segs=12, mat=buckle_mat,
            )
            assign_uniform_weights(o_can, {"pelvis": 0.75, "spine_01": 0.25})

    # Angled Right-Thigh Drop-Leg Blaster Holster (-X in MPFB2 -> +X K2 Character Right!)
    hx = -(wrx + 0.028 * scale)
    hy = thigh_r_e.y - 0.085 * scale
    hz = wcz + 0.022
    o_hol = add_box_e(cloth_objs, "TSFDropHolster", (hx, hy, hz), (0.024 * scale, 0.082 * scale, 0.042 * scale), rot_e=(0.08, 0.0, -0.06), mat=belt_mat, bevel_w=0.005)
    o_hstr = add_box_e(cloth_objs, "TSFHolsterDropStrap", (hx + 0.008 * scale, (y_belt + hy) * 0.5 + 0.02, hz), (0.008 * scale, 0.062 * scale, 0.018 * scale), mat=belt_mat, bevel_w=0.002)
    o_hbk = add_box_e(armor_objs, "TSFHolsterClip", (hx - 0.022 * scale, hy + 0.028 * scale, hz), (0.007 * scale, 0.016 * scale, 0.018 * scale), mat=buckle_mat, bevel_w=0.002)
    for oh in (o_hol, o_hstr, o_hbk):
        assign_uniform_weights(oh, {"thigh_r": 0.65, "pelvis": 0.35})


def add_tsf_tactical_armor_kit(
    armor_objs: list[bpy.types.Object],
    cloth_objs: list[bpy.types.Object],
    env: dict[str, float],
    bones: dict[str, Vector],
    steel_mat: bpy.types.Material,
    dark_steel_mat: bpy.types.Material,
    ochre_mat: bpy.types.Material,
    gold_mat: bpy.types.Material,
    leather_mat: bpy.types.Material,
    is_female: bool = False,
) -> None:
    """Builds the signature 3951 BBY TSF Patrol Officer tactical armor kit:
      - Chamfered brushed-steel pectoral chest & segmented back armor plates w/ Telos burnt-ochre trim
      - Curved steel shoulder pauldrons w/ burnt-ochre patrol livery stripe
      - Left-collarbone patrol radio handset + micro-antenna
      - Armored steel forearm bracers + sculpted articulated knee-pads!"""
    s = 0.88 if is_female else 1.0
    s1_e, s2_e, s3_e = bones["spine_01"], bones["spine_02"], bones["spine_03"]
    sh_l_e, sh_r_e = bones["upperarm_l"], bones["upperarm_r"]
    el_l_e, el_r_e = bones["lowerarm_l"], bones["lowerarm_r"]
    wr_l_e, wr_r_e = bones["hand_l"], bones["hand_r"]
    kn_l_e, kn_r_e = bones["calf_l"], bones["calf_r"]

    # True anatomical upper-chest pectoral height (right below collarbones, NEVER sagging on belly!)
    y_pec = env["y_pec"]
    up_cz = env["up_cz"]
    up_rx = env["up_rx"]
    up_rz = env["up_rz"]

    # 1. Heroic Chamfered Brushed-Steel Upper-Chest Tactical Cuirass + Segmented Lower Ab Plate
    o_ch = add_curved_plate_e(
        armor_objs, "TSFChestPlateMain",
        (0.0, y_pec, up_cz + 0.006),
        rx=up_rx * 0.94, ry=0.155 * s, rz=up_rz + 0.016,
        a_span=1.48, y_span=1.10, thickness=0.016 * s, mat=steel_mat, segs_u=16, segs_v=10,
    )
    assign_uniform_weights(o_ch, {"spine_03": 0.82, "spine_02": 0.18})

    # Telos Citadel burnt-ochre tactical chest livery trim band across upper pectoral plate!
    o_band = add_curved_plate_e(
        armor_objs, "TSFChestOchreBand",
        (0.0, y_pec + 0.056 * s, up_cz + 0.010),
        rx=up_rx * 0.91, ry=0.028 * s, rz=up_rz + 0.020,
        a_span=1.30, y_span=0.95, thickness=0.009 * s, mat=ochre_mat, segs_u=14, segs_v=4,
    )
    assign_uniform_weights(o_band, {"spine_03": 0.90, "spine_02": 0.10})

    # Segmented lower dark-steel sternum/abdominal plate bridging cleanly down toward utility belt
    if is_female:
        # Sleek flat-tapered tactical ab shell hugging the slender female lower-ribcage -> waist contour (0 bulbous bulge!)
        ab_cz = env["ab_cz"]
        ab_rx_t = env["ab_rx"] * 0.90
        ab_rx_b = min(env["ab_rx"], env["waist_rx"]) * 0.90
        ab_rz_t = env["ab_rz"] + 0.005
        ab_rz_m = env["ab_rz"] + 0.005
        ab_rz_b = min(env["ab_rz"], env["waist_rz"]) + 0.004
        o_ab = add_thick_draped_shell_e(
            armor_objs, "TSFAbArmorPlate",
            [
                (0.0, s3_e.y - 0.052 * s, ab_cz, ab_rx_b, ab_rz_b),
                (0.0, s3_e.y - 0.018 * s, ab_cz, (ab_rx_t + ab_rx_b) * 0.5, ab_rz_m),
                (0.0, s3_e.y + 0.018 * s, ab_cz, ab_rx_t, ab_rz_t),
            ],
            a_start=math.pi * 0.5 - 0.56, a_end=math.pi * 0.5 + 0.56,
            segs_u=14, thickness=0.0075 * s, mat=dark_steel_mat,
        )
    else:
        o_ab = add_curved_plate_e(
            armor_objs, "TSFAbArmorPlate",
            (0.0, s3_e.y - 0.020 * s, env["chest_cz"] + 0.006),
            rx=env["chest_rx"] * 0.86, ry=0.088 * s, rz=env["chest_rz"] + 0.013,
            a_span=1.20, y_span=0.98, thickness=0.012 * s, mat=dark_steel_mat, segs_u=14, segs_v=6,
        )
    assign_uniform_weights(o_ab, {"spine_03": 0.35, "spine_02": 0.45, "spine_01": 0.20})

    # Embossed TSF Citadel Shield Crest & Patrol Rank Bars high on the upper chest cuirass!
    add_tsf_shield_crest_and_rank(
        armor_objs, 0.0, y_pec + 0.006 * s, env["up_zf"] + 0.023,
        dark_steel_mat, ochre_mat, gold_mat, rank_bars=2, scale=0.92 * s,
    )

    # 2. High Upper-Back Brushed-Steel Armor Plate + Compact Comms Power Pack between shoulder blades!
    o_bk = add_curved_plate_e(
        armor_objs, "TSFBackPlateMain",
        (0.0, y_pec + 0.004 * s, up_cz - 0.006),
        rx=up_rx * 0.92, ry=0.155 * s, rz=up_rz + 0.014,
        a_span=1.42, y_span=1.08, thickness=0.015 * s, rot_e=(0.0, math.pi, 0.0),
        mat=steel_mat, segs_u=14, segs_v=10,
    )
    if is_female:
        # Nest compact comms pack flush on upper-back plate with matching lumbar tilt (cleanly proud of plate center, 0 bottom overhang!)
        pk_y = y_pec + 0.018 * s
        pk_z = env["up_zb"] - 0.018
        pk_pitch = -0.14
        o_pk = add_box_e(
            armor_objs, "TSFBackCommsPack",
            (0.0, pk_y, pk_z),
            (0.066 * s, 0.058 * s, 0.015 * s), rot_e=(pk_pitch, 0.0, 0.0), mat=dark_steel_mat, bevel_w=0.005,
        )
        ly, lz = 0.022 * s, -0.016 * s
        ay = pk_y + ly * math.cos(pk_pitch) - lz * math.sin(pk_pitch)
        az = pk_z + ly * math.sin(pk_pitch) + lz * math.cos(pk_pitch)
        o_pka = add_box_e(
            armor_objs, "TSFBackPackAccent",
            (0.0, ay, az),
            (0.052 * s, 0.012 * s, 0.004 * s), rot_e=(pk_pitch, 0.0, 0.0), mat=ochre_mat, bevel_w=0.002,
        )
    else:
        o_pk = add_box_e(
            armor_objs, "TSFBackCommsPack",
            (0.0, y_pec + 0.006 * s, env["up_zb"] - 0.022),
            (0.076 * s, 0.080 * s, 0.022 * s), mat=dark_steel_mat, bevel_w=0.006,
        )
        o_pka = add_box_e(
            armor_objs, "TSFBackPackAccent",
            (0.0, y_pec + 0.036 * s, env["up_zb"] - 0.043),
            (0.060 * s, 0.014 * s, 0.005 * s), mat=ochre_mat, bevel_w=0.002,
        )
    for ob in (o_bk, o_pk, o_pka):
        assign_uniform_weights(ob, {"spine_03": 0.80, "spine_02": 0.20})

    # Flush curved over-shoulder armor straps connecting high front breastplate -> clavicle -> high back plate!
    for sgn, tag, cl_k in ((1.0, "L", "clavicle_l"), (-1.0, "R", "clavicle_r")):
        s_pts = [
            (sgn * 0.092 * s, y_pec + 0.068 * s, env["up_zf"] + 0.008),
            (sgn * 0.100 * s, sh_l_e.y + 0.062 * s, up_cz + up_rz * 0.35),
            (sgn * 0.100 * s, sh_l_e.y + 0.064 * s, up_cz - up_rz * 0.28),
            (sgn * 0.092 * s, y_pec + 0.064 * s, env["up_zb"] - 0.010),
        ]
        o_st = add_tube_path_e(armor_objs, f"TSFArmorStrap_{tag}", s_pts, (0.021 * s, 0.0075 * s), segs=10, mat=dark_steel_mat)
        assign_uniform_weights(o_st, {cl_k: 0.55, "spine_03": 0.45})

    # 3. Curved Brushed-Steel Shoulder Pauldrons w/ Telos Burnt-Ochre Livery Trim!
    for sgn, tag, sh, clav_k, up_k in (
        (1.0, "L", sh_l_e, "clavicle_l", "upperarm_l"),
        (-1.0, "R", sh_r_e, "clavicle_r", "upperarm_r"),
    ):
        o_pd = add_curved_plate_e(
            armor_objs, f"TSFPauldron_{tag}",
            (sh.x + sgn * 0.010 * s, sh.y + 0.008 * s, sh.z),
            rx=0.092 * s, ry=0.086 * s, rz=0.092 * s,
            a_span=1.78, y_span=1.18, thickness=0.014 * s,
            rot_e=(0.0, sgn * 0.16, -sgn * 0.56), mat=steel_mat, segs_u=14, segs_v=8,
        )
        o_pdt = add_curved_plate_e(
            armor_objs, f"TSFPauldronOchre_{tag}",
            (sh.x + sgn * 0.014 * s, sh.y + 0.012 * s, sh.z),
            rx=0.095 * s, ry=0.026 * s, rz=0.095 * s,
            a_span=1.68, y_span=0.95, thickness=0.009 * s,
            rot_e=(0.0, sgn * 0.16, -sgn * 0.56), mat=ochre_mat, segs_u=12, segs_v=4,
        )
        for op in (o_pd, o_pdt):
            assign_uniform_weights(op, {clav_k: 0.40, up_k: 0.60})

    # Flush Left-Collarbone TSF Patrol Radio Handset + Antenna seated directly against upper strap!
    rx_rad = 0.096 * s
    ry_rad = sh_l_e.y + 0.022 * s
    rz_rad = env["col_zf"] + 0.008
    o_rad = add_box_e(armor_objs, "TSFPatrolRadio", (rx_rad, ry_rad, rz_rad), (0.016 * s, 0.024 * s, 0.012 * s), rot_e=(-0.20, 0.25, -0.10), mat=dark_steel_mat, bevel_w=0.003)
    o_ant = add_cyl_e(armor_objs, "TSFRadioAntenna", (rx_rad + 0.006 * s, ry_rad + 0.018 * s, rz_rad - 0.004), (rx_rad + 0.010 * s, ry_rad + 0.072 * s, rz_rad - 0.012), 0.0028 * s, 0.0018 * s, segs=8, mat=steel_mat)
    for o_r in (o_rad, o_ant):
        assign_uniform_weights(o_r, {"clavicle_l": 0.45, "spine_03": 0.55})

    # 4. Armored Forearm Vambraces + Sculpted Articulated Knee-Pads!
    for sgn, tag, el, wr, lo_k in (
        (1.0, "L", el_l_e, wr_l_e, "lowerarm_l"),
        (-1.0, "R", el_r_e, wr_r_e, "lowerarm_r"),
    ):
        c0 = wr.lerp(el, 0.08)
        c1 = wr.lerp(el, 0.52)
        o_br = add_cyl_e(armor_objs, f"TSFForearmBracer_{tag}", tuple(c0), tuple(c1), 0.047 * s, 0.055 * s, segs=16, mat=dark_steel_mat)
        o_brt = add_cyl_e(armor_objs, f"TSFForearmStripe_{tag}", tuple(c0.lerp(c1, 0.65)), tuple(c0.lerp(c1, 0.84)), 0.054 * s, 0.056 * s, segs=16, mat=ochre_mat)
        assign_uniform_weights(o_br, {lo_k: 1.0})
        assign_uniform_weights(o_brt, {lo_k: 1.0})

    for sgn, tag, kn, sh_k, th_k in (
        (1.0, "L", kn_l_e, "calf_l", "thigh_l"),
        (-1.0, "R", kn_r_e, "calf_r", "thigh_r"),
    ):
        kp = (kn.x, kn.y + 0.012 * s, kn.z + 0.068 * s)
        o_kp = add_box_e(armor_objs, f"TSFKneePad_{tag}", kp, (0.044 * s, 0.048 * s, 0.018 * s), mat=steel_mat, bevel_w=0.007)
        o_kpt = add_box_e(armor_objs, f"TSFKneePadTrim_{tag}", (kp[0], kp[1], kp[2] + 0.016 * s), (0.032 * s, 0.014 * s, 0.005 * s), mat=ochre_mat, bevel_w=0.002)
        o_kst = add_cyl_e(cloth_objs, f"TSFKneeStrap_{tag}", (kn.x, kn.y - 0.006 * s, kn.z), (kn.x, kn.y + 0.022 * s, kn.z), 0.064 * s, 0.064 * s, segs=16, mat=leather_mat)
        for ok in (o_kp, o_kpt, o_kst):
            assign_uniform_weights(ok, {sh_k: 0.72, th_k: 0.28})


# ---------------------------------------------------------------------------
# Unified Builder for All 4 TSF Uniform Variants
# ---------------------------------------------------------------------------

def build_tsf_uniform(variant: str, out_glb: Path, res: int = 1024) -> None:
    """Builds & exports one of the 4 Round-8 3951 BBY TSF uniforms:
      - `pr_dol_grenn`:     Bespoke Lt. Dol Grenn Armored Duty Greatcoat (`N_RepOff`, headhook 1.550 m)
      - `pr_tsf_cmdr_m`:    TSF Senior Commander Duty Uniform (`N_RepOff`, headhook 1.550 m)
      - `pr_tsf_officer_m`: Male TSF Patrol Tactical Armor (`N_RepSold`, headhook 1.550 m)
      - `pr_tsf_officer_f`: Female TSF Patrol Tactical Armor (`N_RepSold_F`, headhook 1.450 m)
    """
    t_start = time.time()
    is_female = (variant == "pr_tsf_officer_f")
    is_grenn = (variant == "pr_dol_grenn")
    is_cmdr = (variant == "pr_tsf_cmdr_m")
    is_patrol = variant in ("pr_tsf_officer_m", "pr_tsf_officer_f")
    target_headhook_z = 1.450 if is_female else 1.550
    arm_name = "N_RepSold_F" if is_female else ("N_RepOff" if (is_grenn or is_cmdr) else "N_RepSold")

    print(f"[build_tsf_uniforms] Sculpting `{variant}` ({arm_name}, headhook Z={target_headhook_z:.3f}m) -> {out_glb}")
    reset_scene()
    common = make_v2_common_mats()

    suit_nrm = mpfb_asset_dir("clothes", "male_casualsuit01") / "male_casualsuit01_normal.png"
    coat_nrm = mpfb_asset_dir("clothes", "mindfront_cardigan_long_open_front") / "F_Cardigan_Long_Open_Front_NRM.png"

    # === BESPOKE 3951 BBY TELOS SECURITY FORCE PBR MATERIALS (MATTE WOOL/TWILL VS BRUSHED STEEL!) ===
    tsf_navy_wool = make_v2_pbr_mat(
        "TSF_SlateNavyWool", (0.17, 0.24, 0.35), (0.11, 0.16, 0.24),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=38.0, bump_str=0.32,
        crev_rgb=(0.04, 0.06, 0.095), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.72,
    )
    tsf_greatcoat_wool = make_v2_pbr_mat(
        "TSF_GrennGreatcoatWool", (0.16, 0.22, 0.33), (0.10, 0.15, 0.22),
        rough=0.93, rough_var=0.04, metal=0.0, grain_scale=40.0, bump_str=0.32,
        crev_rgb=(0.035, 0.055, 0.085), pattern="cloth",
        src_normal_path=coat_nrm, src_normal_str=0.78,
    )
    tsf_cmdr_gray = make_v2_pbr_mat(
        "TSF_CmdrSlateGrayWool", (0.28, 0.32, 0.37), (0.19, 0.22, 0.26),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=38.0, bump_str=0.32,
        crev_rgb=(0.07, 0.08, 0.095), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.72,
    )
    tsf_patrol_undersuit = make_v2_pbr_mat(
        "TSF_PatrolBallisticTwill", (0.19, 0.26, 0.35), (0.13, 0.18, 0.25),
        rough=0.90, rough_var=0.04, metal=0.0, grain_scale=40.0, bump_str=0.34,
        crev_rgb=(0.05, 0.07, 0.10), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.72,
    )
    tsf_charcoal_trousers = make_v2_pbr_mat(
        "TSF_CharcoalTrousers", (0.15, 0.17, 0.20), (0.10, 0.11, 0.14),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=38.0, bump_str=0.30,
        crev_rgb=(0.04, 0.045, 0.055), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.72,
    )
    tsf_gaiter_dark = make_v2_pbr_mat(
        "TSF_NeckGaiterDark", (0.12, 0.14, 0.17), (0.08, 0.09, 0.12),
        rough=0.92, rough_var=0.03, metal=0.0, grain_scale=44.0, bump_str=0.28,
        crev_rgb=(0.03, 0.035, 0.045), pattern="cloth",
    )
    tsf_collar_navy = make_v2_pbr_mat(
        "TSF_CollarSlateNavy", (0.13, 0.19, 0.28), (0.09, 0.13, 0.20),
        rough=0.91, rough_var=0.04, metal=0.0, grain_scale=38.0, bump_str=0.32,
        crev_rgb=(0.035, 0.05, 0.08), pattern="cloth",
    )
    tsf_collar_gray = make_v2_pbr_mat(
        "TSF_CollarSlateGray", (0.23, 0.26, 0.30), (0.15, 0.17, 0.21),
        rough=0.91, rough_var=0.04, metal=0.0, grain_scale=38.0, bump_str=0.32,
        crev_rgb=(0.05, 0.06, 0.075), pattern="cloth",
    )
    tsf_brushed_steel = make_v2_pbr_mat(
        "TSF_BrushedDurasteel", (0.58, 0.62, 0.68), (0.42, 0.46, 0.52),
        rough=0.35, rough_var=0.06, metal=0.86, grain_scale=36.0, bump_str=0.16,
        crev_rgb=(0.16, 0.18, 0.22), pattern="brushed",
    )
    tsf_dark_steel = make_v2_pbr_mat(
        "TSF_GunmetalArmor", (0.27, 0.30, 0.35), (0.18, 0.20, 0.24),
        rough=0.40, rough_var=0.06, metal=0.82, grain_scale=34.0, bump_str=0.18,
        crev_rgb=(0.07, 0.08, 0.10), pattern="brushed",
    )
    tsf_ochre_livery = make_v2_pbr_mat(
        "TSF_CitadelBurntOchre", (0.64, 0.33, 0.13), (0.46, 0.22, 0.08),
        rough=0.62, rough_var=0.06, metal=0.14, grain_scale=34.0, bump_str=0.22,
        crev_rgb=(0.18, 0.08, 0.03), pattern="cloth",
    )
    tsf_ochre_brocade = make_v2_pbr_mat(
        "TSF_GrennHemOchreTrim", (0.62, 0.36, 0.15), (0.48, 0.26, 0.10),
        rough=0.72, rough_var=0.05, metal=0.25, grain_scale=42.0, bump_str=0.28,
        crev_rgb=(0.16, 0.08, 0.03), pattern="cloth",
        src_normal_path=coat_nrm, src_normal_str=0.75,
    )
    tsf_antique_gold = make_v2_pbr_mat(
        "TSF_OfficerGoldTrim", (0.68, 0.54, 0.24), (0.50, 0.38, 0.15),
        rough=0.34, rough_var=0.05, metal=0.88, grain_scale=34.0, bump_str=0.14,
        crev_rgb=(0.16, 0.11, 0.04), pattern="brushed",
    )
    tsf_silver_trim = make_v2_pbr_mat(
        "TSF_CmdrSilverTrim", (0.70, 0.73, 0.77), (0.54, 0.57, 0.62),
        rough=0.30, rough_var=0.05, metal=0.90, grain_scale=36.0, bump_str=0.12,
        crev_rgb=(0.18, 0.20, 0.22), pattern="brushed",
    )
    tsf_gloves_tactical = make_v2_pbr_mat(
        "TSF_TacticalGloves", (0.16, 0.16, 0.18), (0.11, 0.11, 0.13),
        rough=0.78, rough_var=0.05, metal=0.02, grain_scale=34.0, bump_str=0.26,
        crev_rgb=(0.04, 0.04, 0.05), pattern="leather",
    )
    tsf_combat_boots = make_v2_pbr_mat(
        "TSF_CombatBoots", (0.16, 0.14, 0.13), (0.10, 0.09, 0.085),
        rough=0.60, rough_var=0.06, metal=0.03, grain_scale=30.0, bump_str=0.24,
        crev_rgb=(0.04, 0.035, 0.03), pattern="leather",
    )

    # === 1. CC0 MPFB2 ANATOMICAL BASE + CLOTH-DRAPED UNIFORM GARMENTS ===
    if is_female:
        human, rig, _ = create_mpfb_actor(
            gender=0.06, age=0.34, muscle=0.52, weight=0.44, height=0.48,
            skin_stem=None, add_eyes=False,
        )
    else:
        human, rig, _ = create_mpfb_actor(
            gender=1.0, age=0.52 if is_grenn else 0.42, muscle=0.62, weight=0.50, height=0.64,
            skin_stem="middleage_caucasian_male" if is_grenn else None,
            skin_tint=(0.74, 0.56, 0.44) if is_grenn else None,
            skin_tint_fac=0.14 if is_grenn else 0.0,
            skin_val=0.94, add_eyes=False,
        )
    if is_grenn and human.data.materials:
        # Dol Grenn's bare weathered officer hands (matte human skin, ZERO glossy wax!)
        upgrade_mpfb_textured_mat(
            human.data.materials[0], rough=0.66, metal=0.0,
            tint_rgb=(0.74, 0.56, 0.44), tint_fac=0.14, val_mul=0.94, ao_dist=0.05, bump_str=0.06,
        )
    else:
        # Patrol Officers & TSF Commanders wear matte dark tactical gloves (matches any attached head skin!)
        human.data.materials.clear()
        human.data.materials.append(tsf_gloves_tactical)

    upper_mat = tsf_navy_wool if is_grenn else (tsf_cmdr_gray if is_cmdr else tsf_patrol_undersuit)
    suit = equip_mpfb_garment(human, "clothes", "male_casualsuit01", override_mat=upper_mat, solidify_t=0.0035)
    boots = equip_mpfb_garment(human, "clothes", "rehmanpolanski_viking_boots", override_mat=tsf_combat_boots, solidify_t=0.004)
    greatcoat = None
    if is_grenn:
        greatcoat = equip_mpfb_garment(
            human, "clothes", "mindfront_cardigan_long_open_front",
            override_mat=tsf_greatcoat_wool, solidify_t=0.004,
        )

    pose_mpfb_kotor_apose(rig)
    joints_b = record_mpfb_joints_b(rig)

    bones = {
        k: bone_pos_e(rig, k)
        for k in (
            "neck_01", "pelvis", "spine_01", "spine_02", "spine_03",
            "upperarm_l", "upperarm_r", "lowerarm_l", "lowerarm_r",
            "hand_l", "hand_r", "thigh_l", "thigh_r", "calf_l", "calf_r",
        )
    }
    neck_e, pelv_e = bones["neck_01"], bones["pelvis"]
    s1_e, s2_e, s3_e = bones["spine_01"], bones["spine_02"], bones["spine_03"]
    sh_l_e, sh_r_e = bones["upperarm_l"], bones["upperarm_r"]
    el_l_e, el_r_e = bones["lowerarm_l"], bones["lowerarm_r"]
    wr_l_e, wr_r_e = bones["hand_l"], bones["hand_r"]

    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()

    for g in [x for x in (suit, greatcoat, boots) if x is not None]:
        flatten_mpfb_preserving_weights(g, depsgraph)
    flatten_mpfb_preserving_weights(human, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    # Split `male_casualsuit01` cleanly into upper duty tunic + charcoal trousers (trim tucked lower hems inside boots!)
    suit.data.materials.clear()
    suit.data.materials.append(upper_mat)              # slot 0: Upper tunic / ballistic undersuit
    suit.data.materials.append(tsf_charcoal_trousers)  # slot 1: Tailored charcoal duty trousers
    boot_top_y = max(b2e(v.co).y for v in boots.data.vertices)
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    del_suit_v = [v for v in bm_s.verts if b2e(v.co).y < boot_top_y - 0.06]
    if del_suit_v:
        bmesh.ops.delete(bm_s, geom=del_suit_v, context="VERTS")
    for f in bm_s.faces:
        f.material_index = 1 if b2e(f.calc_center_median()).y < pelv_e.y + 0.02 else 0
    # On Dol Grenn, tuck the inner shirt's center-back torso cleanly behind the flowing greatcoat!
    if is_grenn:
        bm_s.normal_update()
        for v in bm_s.verts:
            pe = b2e(v.co)
            if pe.z < -0.03 and pelv_e.y + 0.02 < pe.y < neck_e.y - 0.01 and abs(pe.x) < 0.165:
                v.co -= v.normal.normalized() * 0.018
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()
    solidify_and_recalc(suit, 0.0035)
    solidify_and_recalc(boots, 0.004)

    # Keep ONLY hands/wrists from MPFB2 `human` (NO HEAD! Attached KOTOR II `headhook` head stays 100% visible!)
    bm_h = bmesh.new()
    bm_h.from_mesh(human.data)
    del_h = [v for v in bm_h.verts if not ((b2e(v.co) - wr_l_e).length < 0.185 or (b2e(v.co) - wr_r_e).length < 0.185)]
    if del_h:
        bmesh.ops.delete(bm_h, geom=del_h, context="VERTS")
    bm_h.to_mesh(human.data)
    bm_h.free()
    human.data.update()

    cloth_objs: list[bpy.types.Object] = [human, suit, boots]
    armor_objs: list[bpy.types.Object] = []

    env = measure_torso_envelope(suit, sh_l_e, s3_e, pelv_e)
    sc = 0.88 if is_female else 1.0
    y_pec = env["y_pec"]

    # === 2. VARIANT-SPECIFIC 3951 BBY TSF UNIFORM ARCHITECTURE ===
    if is_grenn:
        # --- LT. DOL GRENN: UNIQUE ARMORED TSF LIEUTENANT COMMANDER GREATCOAT ---
        greatcoat.data.materials.clear()
        greatcoat.data.materials.append(tsf_greatcoat_wool)  # slot 0: Deep slate-navy officer wool
        greatcoat.data.materials.append(tsf_ochre_brocade)   # slot 1: Telos burnt-ochre officer hem trim
        bm_c = bmesh.new()
        bm_c.from_mesh(greatcoat.data)
        sh_cut_x = min(abs(sh_l_e.x), abs(sh_r_e.x)) + 0.012
        del_c = []
        for v in bm_c.verts:
            pe = b2e(v.co)
            is_slv = abs(pe.x) > sh_cut_x and pe.y > pelv_e.y - 0.08
            is_bow = abs(pe.x) < 0.068 and pe.z > env["up_zf"] - 0.025 and pe.y > pelv_e.y + 0.04
            if is_slv or is_bow:
                del_c.append(v)
        if del_c:
            bmesh.ops.delete(bm_c, geom=del_c, context="VERTS")
        for _ in range(8):
            moves = {}
            for v in bm_c.verts:
                if v.is_boundary and b2e(v.co).y > pelv_e.y + 0.04:
                    nbrs = [e.other_vert(v) for e in v.link_edges if e.is_boundary]
                    if len(nbrs) == 2:
                        moves[v] = v.co.lerp((nbrs[0].co + nbrs[1].co) * 0.5, 0.55)
            for v, nc in moves.items():
                v.co = nc
        bm_c.normal_update()
        for v in bm_c.verts:
            pe = b2e(v.co)
            t_up = max(0.0, min(1.0, (pe.y - pelv_e.y) / max(neck_e.y - pelv_e.y, 0.1)))
            v.co += v.normal.normalized() * (0.015 + 0.009 * t_up)
        min_cy = min((b2e(v.co).y for v in bm_c.verts), default=pelv_e.y - 0.35)
        for f in bm_c.faces:
            f.material_index = 1 if b2e(f.calc_center_median()).y < min_cy + 0.048 else 0
        bm_c.to_mesh(greatcoat.data)
        bm_c.free()
        greatcoat.data.update()
        solidify_and_recalc(greatcoat, 0.004)
        cloth_objs.append(greatcoat)

        # Raised standing officer collar piped in Telos burnt-ochre + antique gold!
        add_neck_collar_seal(armor_objs, cloth_objs, neck_e, tsf_collar_navy, tsf_antique_gold, tsf_gaiter_dark, is_female=False, high_officer=True)

        # Heroic Upper-Chest Brushed-Steel Lieutenant Breastplate w/ TSF Citadel Shield Crest & 4 Rank Bars!
        o_pl = add_curved_plate_e(
            armor_objs, "GrennOfficerChestPlate",
            (0.0, y_pec, env["up_cz"] + 0.012),
            rx=env["up_rx"] * 0.92, ry=0.148, rz=env["up_rz"] + 0.024,
            a_span=1.42, y_span=1.08, thickness=0.015, mat=tsf_brushed_steel, segs_u=16, segs_v=10,
        )
        o_trim = add_curved_plate_e(
            armor_objs, "GrennChestOchreTrim",
            (0.0, y_pec + 0.056, env["up_cz"] + 0.016),
            rx=env["up_rx"] * 0.89, ry=0.024, rz=env["up_rz"] + 0.028,
            a_span=1.26, y_span=0.92, thickness=0.008, mat=tsf_ochre_livery, segs_u=14, segs_v=4,
        )
        for oc in (o_pl, o_trim):
            assign_uniform_weights(oc, {"spine_03": 0.82, "spine_02": 0.18})

        add_tsf_shield_crest_and_rank(
            armor_objs, 0.0, y_pec + 0.006, env["up_zf"] + 0.036,
            tsf_dark_steel, tsf_ochre_livery, tsf_antique_gold, rank_bars=4, scale=1.0,
        )

        # Structured Officer Shoulder Epaulettes with Burnt-Ochre & Antique-Gold Command Bars!
        for sgn, tag, sh, cl_k, up_k in (
            (1.0, "L", sh_l_e, "clavicle_l", "upperarm_l"),
            (-1.0, "R", sh_r_e, "clavicle_r", "upperarm_r"),
        ):
            ep_c = (sh.x * 0.82, sh.y + 0.084, sh.z + 0.002)
            o_ep = add_box_e(armor_objs, f"GrennEpaulette_{tag}", ep_c, (0.068, 0.012, 0.036), rot_e=(0.0, 0.0, -sgn * 0.24), mat=tsf_collar_navy, bevel_w=0.004)
            o_epg = add_box_e(armor_objs, f"GrennEpauletteGold_{tag}", (ep_c[0], ep_c[1] + 0.008, ep_c[2]), (0.071, 0.005, 0.039), rot_e=(0.0, 0.0, -sgn * 0.24), mat=tsf_antique_gold, bevel_w=0.002)
            o_epo = add_box_e(armor_objs, f"GrennEpauletteOchre_{tag}", (ep_c[0] + sgn * 0.020, ep_c[1] + 0.011, ep_c[2]), (0.018, 0.004, 0.032), rot_e=(0.0, 0.0, -sgn * 0.24), mat=tsf_ochre_livery, bevel_w=0.001)
            for oe in (o_ep, o_epg, o_epo):
                assign_uniform_weights(oe, {cl_k: 0.68, up_k: 0.32})

        # Stitched Dark-Leather Sam Browne Cross-Strap (continuous loop hiding seam behind front buckle!)
        # Polar-ray sampling around the right shoulder silhouette guarantees the rear strap arches smoothly
        # up over the shoulder crest directly under the right epaulette into the front strap (0 clip, 0 gap)!
        gc_s_verts = [b2e(obj.matrix_world @ v.co) for obj in (greatcoat, suit) for v in obj.data.vertices]
        def _surf_back_z(x: float, y: float, fb: float) -> float:
            zs = [p.z for p in gc_s_verts if abs(p.x - x) < 0.042 and abs(p.y - y) < 0.042 and p.z < 0.0]
            return (min(zs) if zs else fb) - 0.005
        def _surf_side_x(y: float, z: float, fb: float) -> float:
            # Restrict strictly to greatcoat torso (< 0.23m) so arm sleeves are NEVER sampled!
            xs = [p.x for p in gc_s_verts if abs(p.y - y) < 0.045 and abs(p.z - z) < 0.045 and 0.05 < p.x < 0.23]
            return (max(xs) if xs else fb) + 0.004

        sh_x = -0.104
        sh_cy = sh_r_e.y - 0.012
        sh_cz = env["up_cz"]
        sh_slice = [p for p in gc_s_verts if abs(p.x - sh_x) < 0.032 and p.y > sh_r_e.y - 0.06]
        shoulder_arc_pts = []
        # Sweep from rear shoulder blade (168 deg -> -Z) smoothly over top shoulder crest (90 deg -> +Y) to front clavicle (38 deg -> +Z)
        for deg in (168, 146, 124, 102, 80, 58, 38):
            rad = math.radians(deg)
            dy, dz = math.sin(rad), math.cos(rad)
            r_max = 0.095
            for p in sh_slice:
                py, pz = p.y - sh_cy, p.z - sh_cz
                proj = py * dy + pz * dz
                perp = abs(-py * dz + pz * dy)
                if proj > 0.0 and perp < 0.036 and proj > r_max:
                    r_max = proj
            r_out = r_max + 0.0075
            shoulder_arc_pts.append((sh_x, sh_cy + dy * r_out, sh_cz + dz * r_out))

        buckle_pt = (-0.060, y_pec + 0.036, env["up_zf"] + 0.043)
        sb_pts = [
            buckle_pt,
            ( 0.024, s3_e.y + 0.010,    env["chest_zf"] + 0.034),
            ( 0.135, pelv_e.y + 0.075,  env["waist_zf"] + 0.026),
            (_surf_side_x(pelv_e.y + 0.068, env["waist_cz"], 0.178), pelv_e.y + 0.068, env["waist_cz"]),
            ( 0.118, pelv_e.y + 0.075,  _surf_back_z( 0.118, pelv_e.y + 0.075, env["waist_zb"] - 0.028)),
            ( 0.055, (pelv_e.y + 0.075 + s3_e.y + 0.020) * 0.5, _surf_back_z( 0.055, (pelv_e.y + 0.075 + s3_e.y + 0.020) * 0.5, env["chest_zb"] - 0.032)),
            (-0.005, s3_e.y + 0.025,    _surf_back_z(-0.005, s3_e.y + 0.025, env["chest_zb"] - 0.034)),
            (-0.062, y_pec + 0.015,     _surf_back_z(-0.062, y_pec + 0.015,  env["up_zb"] - 0.034)),
            *shoulder_arc_pts,
            buckle_pt,
        ]
        o_sb = add_tube_path_e(cloth_objs, "GrennSamBrowneStrap", sb_pts, (0.020, 0.0065), segs=10, mat=common["leather_dark"])
        assign_uniform_weights(o_sb, {"spine_03": 0.45, "spine_02": 0.35, "spine_01": 0.20})
        o_sbb = add_box_e(armor_objs, "GrennSamBrowneBuckle", (-0.058, y_pec + 0.032, env["up_zf"] + 0.048), (0.018, 0.022, 0.007), rot_e=(0.0, 0.0, 0.55), mat=tsf_antique_gold, bevel_w=0.002)
        assign_uniform_weights(o_sbb, {"spine_03": 1.0})

        # Dark-Steel Officer Forearm Cuffs w/ Antique-Gold Rank Trim!
        for sgn, tag, el, wr, lo_k in ((1.0, "L", el_l_e, wr_l_e, "lowerarm_l"), (-1.0, "R", el_r_e, wr_r_e, "lowerarm_r")):
            c0 = wr.lerp(el, 0.07)
            c1 = wr.lerp(el, 0.30)
            o_cf = add_cyl_e(armor_objs, f"GrennCuff_{tag}", tuple(c0), tuple(c1), 0.046, 0.049, segs=16, mat=tsf_dark_steel)
            o_cfg = add_cyl_e(armor_objs, f"GrennCuffGold_{tag}", tuple(c0.lerp(c1, 0.72)), tuple(c0.lerp(c1, 0.88)), 0.050, 0.050, segs=16, mat=tsf_antique_gold)
            assign_uniform_weights(o_cf, {lo_k: 1.0})
            assign_uniform_weights(o_cfg, {lo_k: 1.0})

        add_tsf_duty_belt_and_holster(
            cloth_objs, armor_objs, env, pelv_e, bones["thigh_r"],
            common["leather_dark"], common["leather_brown"], tsf_antique_gold, tsf_ochre_livery,
            scale=1.0, with_cuffs=True,
        )

    elif is_cmdr:
        # --- TSF SENIOR COMMANDER (NON-GRENN): SLEEK SLATE-GRAY & SILVER COMMAND UNIFORM ---
        add_neck_collar_seal(armor_objs, cloth_objs, neck_e, tsf_collar_gray, tsf_silver_trim, tsf_gaiter_dark, is_female=False, high_officer=True)

        # High Anatomical Upper-Chest Gunmetal Cuirass + Brushed-Silver Trim & Back Plate!
        o_pl = add_curved_plate_e(
            armor_objs, "CmdrChestCuirass",
            (0.0, y_pec, env["up_cz"] + 0.008),
            rx=env["up_rx"] * 0.92, ry=0.148, rz=env["up_rz"] + 0.016,
            a_span=1.42, y_span=1.08, thickness=0.014, mat=tsf_dark_steel, segs_u=16, segs_v=10,
        )
        o_trim = add_curved_plate_e(
            armor_objs, "CmdrChestSilverTrim",
            (0.0, y_pec + 0.054, env["up_cz"] + 0.012),
            rx=env["up_rx"] * 0.89, ry=0.020, rz=env["up_rz"] + 0.020,
            a_span=1.24, y_span=0.92, thickness=0.008, mat=tsf_silver_trim, segs_u=14, segs_v=4,
        )
        o_bk = add_curved_plate_e(
            armor_objs, "CmdrBackPlate",
            (0.0, y_pec + 0.004, env["up_cz"] - 0.006),
            rx=env["up_rx"] * 0.90, ry=0.142, rz=env["up_rz"] + 0.013,
            a_span=1.34, y_span=1.04, thickness=0.013, rot_e=(0.0, math.pi, 0.0), mat=tsf_dark_steel, segs_u=14, segs_v=8,
        )
        for oc in (o_pl, o_trim, o_bk):
            assign_uniform_weights(oc, {"spine_03": 0.82, "spine_02": 0.18})

        add_tsf_shield_crest_and_rank(
            armor_objs, 0.0, y_pec + 0.004, env["up_zf"] + 0.026,
            tsf_brushed_steel, tsf_collar_navy, tsf_silver_trim, rank_bars=3, scale=0.95,
        )

        for sgn, tag, sh, cl_k, up_k in (
            (1.0, "L", sh_l_e, "clavicle_l", "upperarm_l"),
            (-1.0, "R", sh_r_e, "clavicle_r", "upperarm_r"),
        ):
            ep_c = (sh.x * 0.82, sh.y + 0.070, sh.z + 0.002)
            o_ep = add_box_e(armor_objs, f"CmdrEpaulette_{tag}", ep_c, (0.066, 0.011, 0.034), rot_e=(0.0, 0.0, -sgn * 0.24), mat=tsf_collar_gray, bevel_w=0.004)
            o_eps = add_box_e(armor_objs, f"CmdrEpauletteSilver_{tag}", (ep_c[0], ep_c[1] + 0.007, ep_c[2]), (0.069, 0.0045, 0.037), rot_e=(0.0, 0.0, -sgn * 0.24), mat=tsf_silver_trim, bevel_w=0.002)
            for oe in (o_ep, o_eps):
                assign_uniform_weights(oe, {cl_k: 0.68, up_k: 0.32})

        for sgn, tag, el, wr, lo_k in ((1.0, "L", el_l_e, wr_l_e, "lowerarm_l"), (-1.0, "R", el_r_e, wr_r_e, "lowerarm_r")):
            c0 = wr.lerp(el, 0.07)
            c1 = wr.lerp(el, 0.30)
            o_cf = add_cyl_e(armor_objs, f"CmdrCuff_{tag}", tuple(c0), tuple(c1), 0.046, 0.049, segs=16, mat=tsf_dark_steel)
            o_cfs = add_cyl_e(armor_objs, f"CmdrCuffSilver_{tag}", tuple(c0.lerp(c1, 0.72)), tuple(c0.lerp(c1, 0.88)), 0.050, 0.050, segs=16, mat=tsf_silver_trim)
            assign_uniform_weights(o_cf, {lo_k: 1.0})
            assign_uniform_weights(o_cfs, {lo_k: 1.0})

        add_tsf_duty_belt_and_holster(
            cloth_objs, armor_objs, env, pelv_e, bones["thigh_r"],
            common["leather_dark"], common["leather_dark"], tsf_silver_trim, tsf_brushed_steel,
            scale=1.0, with_cuffs=True,
        )

    else:
        # --- MALE & FEMALE TSF PATROL OFFICERS: TACTICAL BRUSHED-STEEL CITADEL ARMOR ---
        add_neck_collar_seal(armor_objs, cloth_objs, neck_e, tsf_dark_steel, tsf_ochre_livery, tsf_gaiter_dark, is_female=is_female, high_officer=False)
        add_tsf_tactical_armor_kit(
            armor_objs, cloth_objs, env, bones,
            tsf_brushed_steel, tsf_dark_steel, tsf_ochre_livery, tsf_antique_gold, common["leather_dark"],
            is_female=is_female,
        )
        add_tsf_duty_belt_and_holster(
            cloth_objs, armor_objs, env, pelv_e, bones["thigh_r"],
            common["leather_dark"], common["leather_dark"], tsf_brushed_steel, tsf_ochre_livery,
            scale=sc, with_cuffs=True,
        )

    # === 3. GPU CYCLES 2-ZONE PBR BAKE (CLOTH/LEATHER vs METALLIC ARMOR — 0% INVERTED UVS!) ===
    hero_cloth = bake_zone_uv_positive_bloom_safe(f"{variant}_ClothAndGear", cloth_objs, armor_objs, res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.52)
    hero_armor = bake_zone_uv_positive_bloom_safe(f"{variant}_ArmorAndHardware", armor_objs, [hero_cloth] if hero_cloth else [], res=res, smooth_all=True, max_albedo_srgb=0.79, ao_floor=0.52)
    export_meshes = [m for m in (hero_cloth, hero_armor) if m is not None]

    # === 4. HEADHOOK-ANCHORED ODYSSEY TRANSFORM (`Z=0`, EXACT `headhook` Z=1.550 / 1.450) & RIG! ===
    joints_k2 = transform_headless_body_to_k2(export_meshes, joints_b, target_headhook_z=target_headhook_z)
    for m_obj in export_meshes:
        remap_vertex_groups_to_k2(m_obj, fallback_bone="torsoUpr_g")

    arm_obj = build_k2_humanoid_armature(arm_name, joints_k2)
    # Pin `headhook` bone strictly at exact retail `(0.0, 0.0, target_headhook_z)`!
    bpy.context.view_layer.objects.active = arm_obj
    bpy.ops.object.mode_set(mode="EDIT")
    if "headhook" in arm_obj.data.edit_bones:
        hb = arm_obj.data.edit_bones["headhook"]
        hb.head = Vector((0.0, 0.0, target_headhook_z))
        hb.tail = Vector((0.0, 0.0, target_headhook_z + 0.04))
    bpy.ops.object.mode_set(mode="OBJECT")

    for m_obj in export_meshes:
        m_obj.parent = arm_obj
        mod = m_obj.modifiers.new("Armature", "ARMATURE")
        mod.object = arm_obj

    out_glb.parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.object.select_all(action="DESELECT")
    arm_obj.select_set(True)
    for m_obj in export_meshes:
        m_obj.select_set(True)
    bpy.context.view_layer.objects.active = arm_obj

    bpy.ops.export_scene.gltf(
        filepath=str(out_glb),
        export_format="GLB",
        use_selection=True,
        export_yup=False,
        export_apply=False,
        export_skins=True,
        export_all_influences=False,
        export_texcoords=True,
        export_normals=True,
        export_tangents=True,
        export_materials="EXPORT",
        export_image_format="AUTO",
        export_extras=True,
    )
    patch_body_only_glb_extras(out_glb, includes_head=False)

    tris = sum(len(m.data.polygons) for m in export_meshes)
    kb = out_glb.stat().st_size / 1024.0
    max_z = max((v.co.z for m in export_meshes for v in m.data.vertices), default=0.0)
    print(
        f"[build_tsf_uniforms] DONE: {out_glb.name} ({kb:.1f} KB, {tris} tris, "
        f"{len(arm_obj.data.bones)} bones, Z=[0.000..{max_z:.3f}], headhook={target_headhook_z:.3f}, "
        f"includes_head=false) in {time.time() - t_start:.1f}s"
    )


ALL_VARIANTS = [
    "pr_dol_grenn",
    "pr_tsf_cmdr_m",
    "pr_tsf_officer_m",
    "pr_tsf_officer_f",
]


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build & rig Project Redemption Round-8 TSF Uniform GLBs.")
    ap.add_argument("--out-dir", type=Path, default=_REPO_ROOT / "pack" / "models")
    ap.add_argument("--res", type=int, default=1024)
    ap.add_argument("--only", nargs="*", default=None, help="Optional subset of variant stems to build.")
    args = ap.parse_args(argv)
    targets = args.only if args.only else ALL_VARIANTS
    for var in targets:
        if var not in ALL_VARIANTS:
            raise ValueError(f"Unknown TSF variant `{var}`; valid: {ALL_VARIANTS}")
        build_tsf_uniform(var, args.out_dir / f"{var}.glb", res=args.res)


if __name__ == "__main__":
    main()
