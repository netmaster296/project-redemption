#!/usr/bin/env python3
"""
Project Redemption — Hero Alien Character Sculpt & KOTOR II Rigged GLB Builder (V2 Cinema PBR):
Movie-Authentic 3951 BBY Sullustan (`pack/models/pr_sullustan.glb`)
(Blender 4.5 + CC0 MPFB2 + AMD RX 7900 XTX HIP GPU Cycles PBR Bake)

100% Clean-Room Star Wars 3951 BBY Sullustan overhaul for `appearance.2da` Row 601 (`N_Sullustan`,
mounted on BOTH `sullustan` in `202tel` AND Swoop Parts Merchant `Nien-Ra` in `211tel`):
  - Single-surface high-subdivision organic Star Wars Sullustan head sculpt (~10k smooth facial
    polygons — ZERO stick-on primitive seams, ZERO peach peanut!):
      * Broad hairless domed cranium with twin gentle cranial lobes & 4 sculpted horizontal
        forehead/brow furrows.
      * Deeply sculpted upper & lower fleshy orbital eyelid folds cradling LARGE curved glossy
        obsidian-black almond eyes (`rough = 0.04` wet cornea catchlights — NEVER tiny dark slots!).
      * Sweeping, gravity-draped multi-fold pendulous twin cheek jowls / dewlaps cascading down
        both sides of a deep narrow vertical central lip cleft, framing a flat dual-nostril nasal
        pad & small expressive pursed fleshy mouth.
      * Anatomically cupped 3D concave fluted acoustic Sullustan ears (deep concha dish, 3 internal
        antihelix/concha cartilage ridges, rolled fleshy outer helix rim, seamlessly bridged into
        the temples — NOT flat pancake discs!).
      * Multi-tone matte mottled wrinkled peach-tan / rose-taupe Sullustan dermis (`rough = 0.72`).
  - Real cloth-draped CC0 MPFB2 `1.60 m` stocky spacer wardrobe (`male_casualsuit01`, preserving its
    `2048x2048` `male_casualsuit01_normal.png` real sleeve/trouser folds) + form-fitting sleeveless
    quilted matte burnt-ochre flight vest carved directly from the fitted MPFB2 torso garment (ZERO
    boxy floating cylinder!), weathered leather utility belt/pouches, bracers & scuffed spacer boots.
  - Native KOTOR II Odyssey coordinate space (`export_yup=False`, `+Y` forward, `+Z` up),
    `extras.odyssey_z_up = true`, `extras.includes_head = true`, 38-bone `N_Sullustan` A-pose skeleton,
    `0.0%` inverted UVs, `0` red backfaces, bloom-safe max RGB <= 0.78.

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_sullustan_glb.py -- --out pack/models/pr_sullustan.glb
"""

from __future__ import annotations

import argparse
import math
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

from build_hero_ships import apply_all_modifiers, make_obj, reset_scene  # noqa: E402
from build_onderon_diplomat_glb import (  # noqa: E402
    assign_uniform_weights,
    bake_zone_uv_positive_bloom_safe,
    build_k2_humanoid_armature,
    decimate_preserving_uvs_and_weights,
    flatten_mpfb_preserving_weights,
    make_v2_common_mats,
    make_v2_pbr_mat,
    mpfb_asset_dir,
    patch_character_glb_extras,
    pose_mpfb_kotor_apose,
    record_mpfb_joints_b,
    remap_vertex_groups_to_k2,
    solidify_and_recalc,
    transform_to_odyssey_k2_and_ground,
)
from build_space_characters import (  # noqa: E402
    add_box_e,
    add_cyl_e,
    add_ellipsoid_e,
    add_sculpt_loft_y,
    add_thick_draped_shell_e,
    add_tube_path_e,
    b2e,
    bone_pos_e,
    create_mpfb_actor,
    e2b,
    equip_mpfb_garment,
    gauss,
    gauss3,
    sculpt_head_mesh,
)


# ---------------------------------------------------------------------------
# Custom High-Craft Organic Sullustan Sculpting Primitives (V2 Cinema Grade)
# ---------------------------------------------------------------------------

def build_sculpted_sullustan_ear_v2(
    name: str,
    sgn: float,
    root_e: tuple[float, float, float],
    outer_mat: bpy.types.Material,
    inner_mat: bpy.types.Material,
) -> bpy.types.Object:
    """Builds a watertight, high-resolution, anatomically cupped & fluted 3D Sullustan ear pinna
    (NOT a flat pancake disc!):
      - Smooth cartilage ear-root bridge curving organically out of the temple (`r = 0..1`).
      - Deep 3D concave forward-facing acoustic concha bowl (`depth = 2.6 cm`).
      - 3 sculpted internal acoustic cartilage flutes/antihelix ridges radiating inside the bowl.
      - Thick rolled fleshy outer helix rim wrapping continuously around the entire ear contour.
      - Two-tone shading: warm peach-tan outer pinna & rolled rim (`slot 0`), rose-taupe concave
        inner acoustic concha (`slot 1`)."""
    bm = bmesh.new()
    # Parametric grid: `ui` sweeps from ear root (0) to outer helix tip (1),
    # `vi` sweeps around the vertical ear arc from top crest (-1) to lower lobe (+1)!
    # Closed back+front loft built as a smooth closed 3D tube-loop around the ear cross-section!
    n_u = 14  # lean radial rings preserving smooth cup + rolled outer helix
    n_v = 22  # angular stations around the ear perimeter

    rx_e, ry_e, rz_e = root_e
    rings_front = []
    rings_back = []

    def ear_point(u: float, ang: float, is_front: bool) -> Vector:
        # u in [0..1] radial from center of ear cup out to outer rolled helix rim
        # ang in [0..2*pi]: 0 = outer lateral tip, pi/2 = top crest, pi = temple attachment, -pi/2 = lower lobe
        ca, sa = math.cos(ang), math.sin(ang)
        # Organic broad mouse-like Sullustan ear silhouette (wider laterally, gently rounded top/bottom)
        rad_x = 0.068 * (1.0 + 0.14 * ca - 0.08 * sa * sa)
        rad_y = 0.074 * (1.0 + 0.06 * sa - 0.06 * ca)
        # Shift center outward so temple attachment (`ang ~ pi`) embeds seamlessly inside skull!
        lx = 0.036 + u * rad_x * ca
        ly = 0.004 + u * rad_y * sa

        # Deep 3D concave acoustic cup curving forward around the perimeter (`z > 0` = front of ear!)
        cup = -0.025 * (1.0 - u * u) * (0.65 + 0.35 * ca)
        # Rolled fleshy outer helix rim swelling cleanly near u in [0.78..1.0]
        helix = 0.011 * gauss(u, 0.88, 0.11)
        # 3 sculpted internal radial acoustic cartilage flutes inside the concave bowl!
        flute = 0.0055 * (
            gauss(ang, 0.45, 0.24) + gauss(ang, -0.05, 0.22) + gauss(ang, -0.58, 0.26)
        ) * gauss(u, 0.52, 0.22)
        # Thickening near temple cartilage root (`ca < -0.3`)
        root_pad = 0.012 * max(0.0, -ca) * (1.0 - 0.4 * u)

        # Wall thickness tapers softly inside bowl, swells at rolled helix rim & temple root
        half_t = 0.0055 + 0.0055 * gauss(u, 0.90, 0.12) + 0.006 * max(0.0, -ca)
        if is_front:
            lz = cup + helix + flute + half_t + root_pad * 0.4
        else:
            lz = cup - half_t - 0.005 * (1.0 - u * u) - root_pad * 0.6

        # Sweep ear naturally back 28° around vertical Y axis + subtle 10° outward/upward flare!
        yaw = -0.46  # sweeps outer tip (`lx > 0`) backward (`-Z`)
        cy, sy = math.cos(yaw), math.sin(yaw)
        rx_rot = lx * cy - lz * sy
        rz_rot = lx * sy + lz * cy

        # Mirror cleanly for Right (`sgn = -1`) vs Left (`sgn = +1`)
        wx = rx_e + sgn * rx_rot
        wy = ry_e + ly + 0.006 * lx
        wz = rz_e + rz_rot
        return e2b(wx, wy, wz)

    # Create concentric rings for front inner dish & rear outer shell, sharing the outer helix edge (`u=1.0`)
    center_f = bm.verts.new(ear_point(0.0, 0.0, True))
    center_b = bm.verts.new(ear_point(0.0, 0.0, False))

    for iu in range(1, n_u):
        u = iu / float(n_u)
        rf, rb = [], []
        for iv in range(n_v):
            ang = (iv / float(n_v)) * math.tau
            rf.append(bm.verts.new(ear_point(u, ang, True)))
            rb.append(bm.verts.new(ear_point(u, ang, False)))
        rings_front.append(rf)
        rings_back.append(rb)

    # Shared rolled outer rim loop (`u = 1.0`, halfway between front and back)
    rim_ring = []
    for iv in range(n_v):
        ang = (iv / float(n_v)) * math.tau
        pf = ear_point(1.0, ang, True)
        pb = ear_point(1.0, ang, False)
        rim_ring.append(bm.verts.new((pf + pb) * 0.5))

    def add_oriented_face(verts, mat_idx: int):
        try:
            f = bm.faces.new(verts)
            f.material_index = mat_idx
        except ValueError:
            pass

    # Front dish faces (inner concha -> mat slot 1 inside `u < 0.76`, rolled rim -> mat slot 0!)
    for iv in range(n_v):
        iv1 = (iv + 1) % n_v
        add_oriented_face((center_f, rings_front[0][iv], rings_front[0][iv1]), 1)
        add_oriented_face((center_b, rings_back[0][iv1], rings_back[0][iv]), 0)
    for iu in range(len(rings_front) - 1):
        u_mid = (iu + 1.5) / float(n_u)
        m_f = 1 if u_mid < 0.76 else 0
        for iv in range(n_v):
            iv1 = (iv + 1) % n_v
            add_oriented_face((rings_front[iu][iv], rings_front[iu + 1][iv], rings_front[iu + 1][iv1], rings_front[iu][iv1]), m_f)
            add_oriented_face((rings_back[iu][iv], rings_back[iu][iv1], rings_back[iu + 1][iv1], rings_back[iu + 1][iv]), 0)
    # Connect outer front & back rings smoothly onto the rolled outer helix rim
    for iv in range(n_v):
        iv1 = (iv + 1) % n_v
        add_oriented_face((rings_front[-1][iv], rim_ring[iv], rim_ring[iv1], rings_front[-1][iv1]), 0)
        add_oriented_face((rings_back[-1][iv], rings_back[-1][iv1], rim_ring[iv1], rim_ring[iv]), 0)

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, outer_mat, smooth=True, subsurf=0)
    obj.data.materials.append(inner_mat)
    apply_all_modifiers(obj)
    assign_uniform_weights(obj, {"head": 1.0})
    return obj


def build_fitted_quilted_vest_from_tunic(
    name: str,
    src_obj: bpy.types.Object,
    y_bot: float,
    y_top: float,
    sh_l_e: Vector,
    sh_r_e: Vector,
    vest_mat: bpy.types.Material,
    piping_mat: bpy.types.Material,
) -> bpy.types.Object:
    """Carves a form-fitting, real-cloth-draped sleeveless quilted Sullustan spacer flight vest
    directly out of the posed MPFB2 torso garment (`male_casualsuit01`), preserving its real
    `UVMap` cloth fold normal map AND vertex skin weights — ZERO boxy floating cylinder, ZERO
    green shoulder poke-through, ZERO red backfaces!"""
    src_bm = bmesh.new()
    src_bm.from_mesh(src_obj.data)
    src_bm.verts.ensure_lookup_table()
    src_bm.faces.ensure_lookup_table()
    src_bm.normal_update()
    src_uv = src_bm.loops.layers.uv.active
    mw = src_obj.matrix_world

    # Keep torso faces cleanly between belt (`y_bot`) and collar (`y_top`), cutting natural
    # sleeveless armholes inside the deltoids AND a sleek open vertical center-front flight split!
    sh_x_cut = min(abs(sh_l_e.x), abs(sh_r_e.x)) - 0.012
    keep_faces = []
    for f in src_bm.faces:
        c = b2e(mw @ f.calc_center_median())
        if c.y < y_bot or c.y > y_top:
            continue
        # Sleek open center-front zipper placket showing dark-olive ribbed under-tunic!
        front_split = 0.032 + 0.016 * max(0.0, (c.y - (y_top - 0.12)) / 0.12)
        if c.z > 0.04 and abs(c.x) < front_split:
            continue
        # Tailored sleeveless armhole curve strictly inside shoulder deltoids!
        arm_limit = sh_x_cut + 0.032 * max(0.0, (y_top - 0.14 - c.y) / 0.14)
        if abs(c.x) > min(arm_limit, sh_x_cut + 0.025):
            continue
        keep_faces.append(f)

    # Extract vertex weights from source object before copying!
    vg_names = [vg.name for vg in src_obj.vertex_groups]
    src_weights: dict[int, list[tuple[str, float]]] = {}
    for v in src_obj.data.vertices:
        ws = [(vg_names[g.group], float(g.weight)) for g in v.groups if g.weight > 1e-4]
        if ws:
            src_weights[v.index] = ws

    # Smooth all cut boundary vertices (armholes, shoulder top, front placket) so edges curve
    # smoothly like tailored leather-bound pilot seams with ZERO jagged zigzag triangles!
    # First build single-layer outer sheet, smooth its boundary loops, THEN extrude clean double wall!
    shell_bm = bmesh.new()
    s_uv_layer = shell_bm.loops.layers.uv.new("UVMap")
    s_vmap: dict[int, bmesh.types.BMVert] = {}
    s_src_idx: dict[bmesh.types.BMVert, int] = {}
    for f in keep_faces:
        vs = list(f.verts)
        nvs = []
        f_uvs = [lp[src_uv].uv.copy() if src_uv is not None else Vector((0.5, 0.5)) for lp in f.loops]
        for v in vs:
            nv = s_vmap.get(v.index)
            if nv is None:
                p_b = mw @ v.co
                p_e = b2e(p_b)
                n_b = v.normal.normalized()
                quilt = 0.0036 * abs(math.sin((p_e.y - y_bot) * 48.0))
                nv = shell_bm.verts.new(p_b + n_b * (0.012 + quilt))
                s_vmap[v.index] = nv
                s_src_idx[nv] = v.index
            nvs.append(nv)
        try:
            nf = shell_bm.faces.new(nvs)
            for lp, uv_co in zip(nf.loops, f_uvs):
                lp[s_uv_layer].uv = uv_co
        except ValueError:
            pass
    src_bm.free()

    # 8 passes of pure boundary-loop Laplacian smoothing -> butter-smooth tailored armholes & lapels!
    for _ in range(8):
        b_moves = {}
        for v in shell_bm.verts:
            if not v.is_boundary:
                continue
            nbrs = [e.other_vert(v) for e in v.link_edges if e.is_boundary]
            if len(nbrs) == 2:
                b_moves[v] = v.co.lerp((nbrs[0].co + nbrs[1].co) * 0.5, 0.55)
        for v, new_co in b_moves.items():
            v.co = new_co
    shell_bm.normal_update()

    # Build clean double-walled closed mesh from the smoothed outer sheet!
    dst_bm = bmesh.new()
    dst_uv = dst_bm.loops.layers.uv.new("UVMap")
    out_map: dict[bmesh.types.BMVert, bmesh.types.BMVert] = {}
    in_map: dict[bmesh.types.BMVert, bmesh.types.BMVert] = {}
    vert_src_idx: dict[bmesh.types.BMVert, int] = {}
    thickness = 0.0085

    for v in shell_bm.verts:
        ov = dst_bm.verts.new(v.co)
        iv = dst_bm.verts.new(v.co - v.normal.normalized() * thickness)
        out_map[v] = ov
        in_map[v] = iv
        vert_src_idx[ov] = s_src_idx[v]
        vert_src_idx[iv] = s_src_idx[v]

    for f in shell_bm.faces:
        f_uvs = [lp[s_uv_layer].uv.copy() for lp in f.loops]
        o_vs = [out_map[v] for v in f.verts]
        i_vs = [in_map[v] for v in reversed(f.verts)]
        try:
            nf_o = dst_bm.faces.new(o_vs)
            nf_o.material_index = 0
            for lp, uv_co in zip(nf_o.loops, f_uvs):
                lp[dst_uv].uv = uv_co
        except ValueError:
            pass
        try:
            nf_i = dst_bm.faces.new(i_vs)
            nf_i.material_index = 1
            for lp, uv_co in zip(nf_i.loops, reversed(f_uvs)):
                lp[dst_uv].uv = uv_co
        except ValueError:
            pass

    # Stitch smoothed boundary edges cleanly with matte leather welt trim!
    for e in shell_bm.edges:
        if e.is_boundary and len(e.link_faces) == 1:
            lf = e.link_faces[0]
            vs_f = list(lf.verts)
            ia = vs_f.index(e.verts[0])
            ib = vs_f.index(e.verts[1])
            a, b = (e.verts[0], e.verts[1]) if (ia + 1) % len(vs_f) == ib else (e.verts[1], e.verts[0])
            try:
                rf = dst_bm.faces.new((out_map[a], out_map[b], in_map[b], in_map[a]))
                rf.material_index = 1
                for lp in rf.loops:
                    lp[dst_uv].uv = (0.5, 0.5)
            except ValueError:
                pass
    shell_bm.free()

    dst_bm.verts.ensure_lookup_table()
    dst_bm.verts.index_update()
    idx_to_src = {v.index: vert_src_idx[v] for v in dst_bm.verts}

    obj = make_obj(name, dst_bm, vest_mat, smooth=True)
    obj.data.materials.append(piping_mat)

    # Transfer exact MPFB2 vertex weights so vest bends 100% seamlessly with torso & collarbones!
    dst_vgs: dict[str, bpy.types.VertexGroup] = {}
    for vi, s_idx in idx_to_src.items():
        for bnm, w in src_weights.get(s_idx, [("spine_02", 1.0)]):
            vg = dst_vgs.get(bnm)
            if vg is None:
                vg = obj.vertex_groups.new(name=bnm)
                dst_vgs[bnm] = vg
            vg.add([vi], w, "REPLACE")
    return obj


# ---------------------------------------------------------------------------
# Main Sullustan V2 Sculptor (Movie-Authentic 3951 BBY Sullustan — 1.60 m)
# ---------------------------------------------------------------------------

def build_sullustan(out_glb: Path, res: int = 1024) -> None:
    t_start = time.time()
    print(f"[build_sullustan V2] Sculpting Movie-Authentic Organic Sullustan -> {out_glb}")
    reset_scene()
    common = make_v2_common_mats()

    suit_nrm = mpfb_asset_dir("clothes", "male_casualsuit01") / "male_casualsuit01_normal.png"

    # === STRICTLY PHYSICAL MATTE SULLUSTAN DERMIS & WEATHERED SPACER CLOTH/SUEDE PALETTE ===
    sull_skin = make_v2_pbr_mat(
        "Sullustan_MottledDermisV2", (0.74, 0.56, 0.45), (0.56, 0.39, 0.33),
        rough=0.72, rough_var=0.05, metal=0.0, grain_scale=30.0, bump_str=0.28, bump_dist=0.0024,
        ao_dist=0.06, crevice_dark=0.38, crev_rgb=(0.28, 0.16, 0.13), pattern="alien_skin",
    )
    sull_ear_concha = make_v2_pbr_mat(
        "Sullustan_EarConchaV2", (0.58, 0.38, 0.32), (0.43, 0.27, 0.22),
        rough=0.74, rough_var=0.05, metal=0.0, grain_scale=34.0, bump_str=0.24, bump_dist=0.0020,
        ao_dist=0.05, crevice_dark=0.40, crev_rgb=(0.20, 0.11, 0.09), pattern="alien_skin",
    )
    sull_lips = make_v2_pbr_mat(
        "Sullustan_LipDermisV2", (0.52, 0.33, 0.28), (0.38, 0.22, 0.19),
        rough=0.62, rough_var=0.05, metal=0.0, grain_scale=38.0, bump_str=0.20,
        ao_dist=0.04, crevice_dark=0.36, crev_rgb=(0.16, 0.08, 0.07), pattern="alien_skin",
    )
    sull_eye = make_v2_pbr_mat(
        "Sullustan_ObsidianEyeV2", (0.022, 0.024, 0.032), (0.010, 0.012, 0.018),
        rough=0.04, rough_var=0.01, metal=0.14, grain_scale=40.0, bump_str=0.0,
    )
    sull_vest = make_v2_pbr_mat(
        "Sullustan_QuiltedVestSuede", (0.52, 0.27, 0.15), (0.36, 0.18, 0.10),
        rough=0.85, rough_var=0.05, metal=0.0, grain_scale=36.0, bump_str=0.34,
        ao_dist=0.06, crevice_dark=0.34, crev_rgb=(0.14, 0.065, 0.035), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.90,
    )
    sull_tunic = make_v2_pbr_mat(
        "Sullustan_DarkOliveTwill", (0.21, 0.25, 0.18), (0.14, 0.17, 0.12),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=38.0, bump_str=0.30,
        ao_dist=0.06, crevice_dark=0.32, crev_rgb=(0.06, 0.075, 0.05), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.68,
    )
    sull_pants = make_v2_pbr_mat(
        "Sullustan_CargoCanvas", (0.19, 0.20, 0.22), (0.13, 0.14, 0.16),
        rough=0.92, rough_var=0.04, metal=0.0, grain_scale=36.0, bump_str=0.30,
        ao_dist=0.06, crevice_dark=0.32, crev_rgb=(0.05, 0.055, 0.065), pattern="cloth",
        src_normal_path=suit_nrm, src_normal_str=0.72,
    )
    sull_boots = make_v2_pbr_mat(
        "Sullustan_SpacerBootsV2", (0.22, 0.16, 0.12), (0.14, 0.10, 0.075),
        rough=0.72, rough_var=0.06, metal=0.02, grain_scale=30.0, bump_str=0.28,
        crev_rgb=(0.06, 0.04, 0.03), pattern="leather",
    )

    # === 1. STOCKY SHORTER `1.60 m` MPFB2 ANATOMICAL BODY + REAL CLOTH-DRAPED SPACER WARDROBE ===
    human, rig, _ = create_mpfb_actor(
        gender=1.0, age=0.52, muscle=0.56, weight=0.60, height=0.22,
        skin_stem=None, add_eyes=False,
    )
    human.data.materials.clear()
    human.data.materials.append(sull_skin)

    # Real cloth-draped MPFB2 shirt/tunic & cargo trousers (`male_casualsuit01` w/ 2048px fold normal map!)
    # No hidden inner solidify lining on covered suit/boots -> slashes 25K invisible tris for low-spec GPUs!
    suit = equip_mpfb_garment(human, "clothes", "male_casualsuit01", override_mat=sull_tunic, solidify_t=0.0)
    boots = equip_mpfb_garment(human, "clothes", "rehmanpolanski_viking_boots", override_mat=sull_boots, solidify_t=0.0)

    pose_mpfb_kotor_apose(rig)
    joints_b = record_mpfb_joints_b(rig)

    neck_e = bone_pos_e(rig, "neck_01")
    head_e = bone_pos_e(rig, "head")
    pelv_e = bone_pos_e(rig, "pelvis")
    s1_e = bone_pos_e(rig, "spine_01")
    s2_e = bone_pos_e(rig, "spine_02")
    s3_e = bone_pos_e(rig, "spine_03")
    sh_l_e = bone_pos_e(rig, "upperarm_l")
    sh_r_e = bone_pos_e(rig, "upperarm_r")
    el_l_e = bone_pos_e(rig, "lowerarm_l")
    el_r_e = bone_pos_e(rig, "lowerarm_r")
    wr_l_e = bone_pos_e(rig, "hand_l")
    wr_r_e = bone_pos_e(rig, "hand_r")

    bpy.context.view_layer.update()
    depsgraph = bpy.context.evaluated_depsgraph_get()

    for g in (suit, boots):
        flatten_mpfb_preserving_weights(g, depsgraph)
    flatten_mpfb_preserving_weights(human, depsgraph)
    bpy.data.objects.remove(rig, do_unlink=True)

    # Split `male_casualsuit01` cleanly into Dark-Olive Spacer Tunic (upper) & Charcoal Cargo Trousers (lower)
    suit.data.materials.clear()
    suit.data.materials.append(sull_tunic)  # slot 0: Dark-olive spacer shirt/tunic
    suit.data.materials.append(sull_pants)  # slot 1: Charcoal cargo trousers
    boot_top_y = max(b2e(v.co).y for v in boots.data.vertices)
    bm_s = bmesh.new()
    bm_s.from_mesh(suit.data)
    del_leg = [v for v in bm_s.verts if b2e(v.co).y < boot_top_y - 0.06]
    if del_leg:
        bmesh.ops.delete(bm_s, geom=del_leg, context="VERTS")
    for f in bm_s.faces:
        f.material_index = 1 if b2e(f.calc_center_median()).y < pelv_e.y + 0.02 else 0
    bm_s.to_mesh(suit.data)
    bm_s.free()
    suit.data.update()

    # Build the FORM-FITTING SLEEVELESS QUILTED SPACER FLIGHT VEST from the clean decimated `suit`!
    # Preserves 100% of V2.1 silhouette & 2048px cloth normal folds at ~4x lower low-spec poly budget!
    decimate_preserving_uvs_and_weights(suit, 0.25)
    decimate_preserving_uvs_and_weights(boots, 0.24)
    vest = build_fitted_quilted_vest_from_tunic(
        "SullQuiltedFlightVest",
        suit,
        y_bot=pelv_e.y + 0.065,
        y_top=neck_e.y - 0.012,
        sh_l_e=sh_l_e,
        sh_r_e=sh_r_e,
        vest_mat=sull_vest,
        piping_mat=common["leather_dark"],
    )

    # Keep ONLY Sullustan bare hands from MPFB2 human (ZERO recalc_face_normals!)
    bm_h = bmesh.new()
    bm_h.from_mesh(human.data)
    del_v = [v for v in bm_h.verts if not ((b2e(v.co) - wr_l_e).length < 0.185 or (b2e(v.co) - wr_r_e).length < 0.185)]
    if del_v:
        bmesh.ops.delete(bm_h, geom=del_v, context="VERTS")
    bm_h.to_mesh(human.data)
    bm_h.free()
    human.data.update()
    decimate_preserving_uvs_and_weights(human, 0.42)

    head_objs: list[bpy.types.Object] = [human]
    body_objs: list[bpy.types.Object] = [suit, vest, boots]

    # === 2. SINGLE-SURFACE HIGH-RES ORGANIC SULLUSTAN HEAD, SWEEPING JOWLS & CUPPED FLUTED EARS! ===
    # Seamless organic wrinkled Sullustan neck (3 subtle fleshy horizontal skin creases!)
    o_nk = add_sculpt_loft_y(
        head_objs, "SullOrganicNeck",
        [
            (0.0, neck_e.y - 0.055, neck_e.z - 0.004, 0.092, 0.088, 0.090),
            (0.0, neck_e.y - 0.020, neck_e.z - 0.001, 0.084, 0.082, 0.082),
            (0.0, neck_e.y + 0.004, neck_e.z + 0.002, 0.086, 0.084, 0.083),  # gentle skin fold
            (0.0, neck_e.y + 0.028, neck_e.z + 0.005, 0.078, 0.076, 0.077),
            (0.0, head_e.y + 0.044, head_e.z + 0.010, 0.074, 0.072, 0.074),
        ],
        segs=24, mat=sull_skin,
    )
    assign_uniform_weights(o_nk, {"neck_01": 0.65, "head": 0.35})

    hc = (0.0, head_e.y + 0.098, head_e.z + 0.012)

    def sullustan_cinema_head_deform(nx: float, ny: float, nz: float, px: float, py: float, pz: float):
        dx, dy, dz = 0.0, 0.0, 0.0
        front = max(0.0, nz)
        # 1. Broad hairless domed Sullustan cranium with twin subtle cranial lobes & sagittal valley
        dome = gauss(ny, 0.64, 0.38)
        dy += 0.020 * dome
        twin_lobes = (gauss(nx, 0.36, 0.22) + gauss(nx, -0.36, 0.22)) * gauss(ny, 0.54, 0.34)
        dy += 0.011 * twin_lobes
        dx += 0.008 * (gauss(nx, 0.42, 0.20) - gauss(nx, -0.42, 0.20)) * gauss(ny, 0.48, 0.36)
        sagittal_dip = gauss(nx, 0.0, 0.14) * gauss(ny, 0.62, 0.36)
        dy -= 0.0055 * sagittal_dip

        # 2. Gentle, realistic horizontal forehead brow creases
        forehead_mask = gauss(ny, 0.50, 0.18) * gauss(nx, 0.0, 0.48) * max(0.0, nz - 0.24)
        dz += 0.0018 * math.sin(ny * 26.0) * forehead_mask

        # 3. Soft rounded supraorbital brow arches (lifted cleanly above open eyes — ZERO heavy squint!)
        brow_l = gauss3(nx, ny, nz,  0.38, 0.37, 0.78, 0.24, 0.08, 0.26)
        brow_r = gauss3(nx, ny, nz, -0.38, 0.37, 0.78, 0.24, 0.08, 0.26)
        dz += 0.010 * (brow_l + brow_r)
        dy += 0.003 * (brow_l + brow_r)

        # Wide rounded orbital sockets cradling LARGE expressive glossy obsidian Sullustan eyes!
        orb_l = gauss3(nx, ny, nz,  0.38, 0.15, 0.80, 0.24, 0.20, 0.28)
        orb_r = gauss3(nx, ny, nz, -0.38, 0.15, 0.80, 0.24, 0.20, 0.28)
        dz -= 0.022 * (orb_l + orb_r)

        # Soft curved orbital rim folds framing the tall open eye aperture
        lid_u = (gauss3(nx, ny, nz,  0.38, 0.31, 0.82, 0.22, 0.045, 0.22) +
                 gauss3(nx, ny, nz, -0.38, 0.31, 0.82, 0.22, 0.045, 0.22))
        lid_l = (gauss3(nx, ny, nz,  0.38, -0.05, 0.82, 0.22, 0.045, 0.22) +
                 gauss3(nx, ny, nz, -0.38, -0.05, 0.82, 0.22, 0.045, 0.22))
        dz += 0.007 * lid_u + 0.007 * lid_l

        # 4. COMPACT PLUMP ROUNDED NIEN-NUNB CHEEK JOWLS / POUCHES (NATURAL SIDE PROFILE, ZERO WALRUS JUT!)
        # Pulled back ~60% in +Z and nestled snugly beside the chin & throat with smooth continuous jaw curve!
        jowl_up_l = gauss3(nx, ny, nz,  0.56, -0.16, 0.60, 0.30, 0.24, 0.38)
        jowl_up_r = gauss3(nx, ny, nz, -0.56, -0.16, 0.60, 0.30, 0.24, 0.38)
        jowl_lo_l = gauss3(nx, ny, nz,  0.46, -0.44, 0.64, 0.30, 0.30, 0.42)
        jowl_lo_r = gauss3(nx, ny, nz, -0.46, -0.44, 0.64, 0.30, 0.30, 0.42)
        dx += 0.022 * (jowl_up_l - jowl_up_r) + 0.026 * (jowl_lo_l - jowl_lo_r)
        dz += 0.008 * (jowl_up_l + jowl_up_r) + 0.018 * (jowl_lo_l + jowl_lo_r)
        dy -= 0.006 * (jowl_up_l + jowl_up_r) + 0.026 * (jowl_lo_l + jowl_lo_r)

        # Gentle fleshy cheek pouch creases
        jowl_fold_mask = (jowl_up_l + jowl_up_r + jowl_lo_l + jowl_lo_r)
        fold_wave = math.sin((abs(nx) * 8.5 - ny * 6.0)) * 0.0020
        dz += fold_wave * jowl_fold_mask

        # 5. Clean fleshy vertical central cleft + soft rounded lower chin indent (ZERO razor-thin flaps!)
        cleft = gauss3(nx, ny, nz, 0.0, -0.46, 0.86, 0.16, 0.38, 0.36)
        dz -= 0.022 * cleft
        chin_notch = gauss(nx, 0.0, 0.18) * gauss(ny, -0.72, 0.24) * max(0.0, nz + 0.15)
        dy += 0.012 * chin_notch
        dz -= 0.008 * chin_notch

        # Smooth natural under-chin taper flowing cleanly into the Sullustan neck (zero sharp overhang!)
        if ny < -0.58 and nz > -0.1:
            t_chin = min(1.0, (-ny - 0.58) / 0.42)
            dz -= 0.014 * t_chin * max(0.0, nz)

        # Delicate broad flat Sullustan nasal pad between upper cheek pouches + recessed dual nostrils!
        nose = gauss3(nx, ny, nz, 0.0, -0.04, 0.90, 0.15, 0.09, 0.18)
        dz += 0.009 * nose
        nostril_l = gauss3(nx, ny, nz,  0.075, -0.09, 0.94, 0.04, 0.04, 0.12)
        nostril_r = gauss3(nx, ny, nz, -0.075, -0.09, 0.94, 0.04, 0.04, 0.12)
        dz -= 0.006 * (nostril_l + nostril_r)

        # Small expressive pursed fleshy Sullustan mouth tucked organically inside the central cleft!
        lip_u = gauss3(nx, ny, nz, 0.0, -0.25, 0.90, 0.12, 0.042, 0.16)
        lip_l = gauss3(nx, ny, nz, 0.0, -0.34, 0.89, 0.11, 0.044, 0.16)
        mouth_slit = gauss3(nx, ny, nz, 0.0, -0.295, 0.92, 0.12, 0.016, 0.15)
        dz += 0.012 * (lip_u + lip_l) - 0.010 * mouth_slit

        # Subtle occipital fullness at rear of skull
        occip = gauss3(nx, ny, nz, 0.0, 0.16, -0.88, 0.52, 0.36, 0.30)
        dz -= 0.012 * occip * (1.0 - front)
        return (dx, dy, dz)

    # Lean anatomical single continuous head mesh (`u_segs=54, v_segs=42` = ~4,400 smooth sculpted tris!)
    o_hd = sculpt_head_mesh(
        "SullCinemaHead", hc, 0.104, 0.116, 0.104,
        sullustan_cinema_head_deform, sull_skin, u_segs=54, v_segs=42,
    )
    assign_uniform_weights(o_hd, {"head": 1.0})
    head_objs.append(o_hd)

    # Measure EXACT orbital socket floor Z directly from `SullCinemaHead` so the TALLER, ROUNDER
    # EXPRESSIVE GLOSSY OBSIDIAN ALMOND EYES shine warmly wide-open inside soft curved lids!
    hd_pts = [b2e(v.co) for v in o_hd.data.vertices]
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        ex = sgn * 0.042
        ey = hc[1] + 0.016
        orb_pts = [p for p in hd_pts if abs(p.x - ex) < 0.016 and abs(p.y - ey) < 0.016 and p.z > hc[2]]
        sock_z = max((p.z for p in orb_pts), default=hc[2] + 0.086)
        ez = sock_z - 0.007
        # 30% taller & rounder warm expressive Nien-Nunb obsidian eye domes!
        o_eye = add_ellipsoid_e(
            head_objs, f"SullObsidianEye_{tag}", (ex, ey, ez), (0.026, 0.0285, 0.023),
            rot_e=(0.03, sgn * 0.24, sgn * 0.06), mat=sull_eye, u_segs=18, v_segs=14,
        )
        # Soft curved upper & lower fleshy lid arcs opened cleanly so eyes NEVER look squinting!
        o_lid_u = add_ellipsoid_e(
            head_objs, f"SullLidRimUp_{tag}", (ex, ey + 0.0235, ez - 0.004), (0.028, 0.0085, 0.022),
            rot_e=(0.22, sgn * 0.24, sgn * 0.06), mat=sull_skin, u_segs=14, v_segs=10,
        )
        o_lid_l = add_ellipsoid_e(
            head_objs, f"SullLidRimLo_{tag}", (ex, ey - 0.023, ez - 0.005), (0.026, 0.0080, 0.020),
            rot_e=(-0.20, sgn * 0.24, sgn * 0.06), mat=sull_skin, u_segs=14, v_segs=10,
        )
        for oe in (o_eye, o_lid_u, o_lid_l):
            assign_uniform_weights(oe, {"head": 1.0})

        # Anatomically cupped 3D concave fluted acoustic ear seamlessly bridged into the temple!
        ear_root = (sgn * 0.086, hc[1] + 0.008, hc[2] - 0.014)
        o_ear = build_sculpted_sullustan_ear_v2(f"SullCuppedEar_{tag}", sgn, ear_root, sull_skin, sull_ear_concha)
        head_objs.append(o_ear)

    # Organic sculpted pursed Sullustan lips nested cleanly inside the central cleft!
    cleft_pts = [p for p in hd_pts if abs(p.x) < 0.010 and abs(p.y - (hc[1] - 0.034)) < 0.012 and p.z > hc[2]]
    mouth_z = max((p.z for p in cleft_pts), default=hc[2] + 0.086)
    o_lu = add_ellipsoid_e(head_objs, "SullLipUpper", (0.0, hc[1] - 0.030, mouth_z + 0.003), (0.016, 0.006, 0.008), mat=sull_lips, u_segs=12, v_segs=8)
    o_ll = add_ellipsoid_e(head_objs, "SullLipLower", (0.0, hc[1] - 0.039, mouth_z + 0.002), (0.014, 0.006, 0.008), mat=sull_lips, u_segs=12, v_segs=8)
    for olp in (o_lu, o_ll):
        assign_uniform_weights(olp, {"head": 1.0})

    # === 3. TACTILE MATTE SPACER COLLAR, CHEST NAV-INSTRUMENTATION, BELT, POUCHES & BRACERS ===
    s_verts = [b2e(suit.matrix_world @ v.co) for v in suit.data.vertices]
    chest_vs = [p for p in s_verts if abs(p.y - (s3_e.y + 0.01)) < 0.07 and abs(p.x) < 0.23]
    waist_vs = [p for p in s_verts if abs(p.y - (pelv_e.y + 0.05)) < 0.06 and abs(p.x) < 0.23]
    chest_z_front = max((p.z for p in chest_vs), default=0.145)
    waist_rx = max((abs(p.x) for p in waist_vs), default=0.185)
    waist_z_front = max((p.z for p in waist_vs), default=0.135)
    waist_z_back = min((p.z for p in waist_vs), default=-0.125)
    waist_cz = (waist_z_front + waist_z_back) * 0.5
    waist_rz = (waist_z_front - waist_z_back) * 0.5

    # Padded matte flight collar encircling back & sides of neck cleanly (open front V-notch!)
    o_col = add_thick_draped_shell_e(
        body_objs, "SullFlightCollar",
        [
            (0.0, neck_e.y - 0.026, neck_e.z - 0.004, 0.108, 0.104),
            (0.0, neck_e.y + 0.010, neck_e.z - 0.004, 0.100, 0.098),
            (0.0, neck_e.y + 0.036, neck_e.z - 0.004, 0.104, 0.101),
        ],
        a_start=-math.pi * 1.38, a_end=math.pi * 0.38, segs_u=20, thickness=0.014, mat=sull_vest,
    )
    assign_uniform_weights(o_col, {"spine_03": 0.78, "neck_01": 0.22})

    # Subtle weathered brass flight buckles & diagnostic instrumentation resting flush on vest chest
    ch_front = chest_z_front + 0.022
    for sgn, tag in ((1.0, "L"), (-1.0, "R")):
        o_cl = add_box_e(body_objs, f"SullVestBuckle_{tag}", (sgn * 0.088, s3_e.y + 0.024, ch_front), (0.018, 0.013, 0.006), mat=common["brass"], bevel_w=0.002)
        assign_uniform_weights(o_cl, {"spine_03": 1.0})

    o_cp = add_box_e(body_objs, "SullChestNavPad", (0.078, s3_e.y - 0.018, ch_front + 0.002), (0.034, 0.028, 0.009), mat=common["gunmetal"], bevel_w=0.003)
    o_p1 = add_cyl_e(body_objs, "SullCalibPin1", (-0.070, s3_e.y - 0.036, ch_front + 0.004), (-0.070, s3_e.y + 0.012, ch_front + 0.004), 0.0065, 0.0065, segs=8, mat=common["chrome"])
    o_p2 = add_cyl_e(body_objs, "SullCalibPin2", (-0.088, s3_e.y - 0.036, ch_front + 0.000), (-0.088, s3_e.y + 0.008, ch_front + 0.000), 0.0065, 0.0065, segs=8, mat=common["brass"])
    for oc in (o_cp, o_p1, o_p2):
        assign_uniform_weights(oc, {"spine_03": 0.85, "spine_02": 0.15})

    # Matte weathered leather forearm mechanic bracers protecting both wrists
    for sgn, tag, el, wr, lo_k in ((1.0, "L", el_l_e, wr_l_e, "lowerarm_l"), (-1.0, "R", el_r_e, wr_r_e, "lowerarm_r")):
        c0 = wr.lerp(el, 0.06)
        c1 = wr.lerp(el, 0.34)
        o_br = add_cyl_e(body_objs, f"SullBracer_{tag}", tuple(c0), tuple(c1), 0.047, 0.051, segs=12, mat=common["leather_dark"])
        o_bt = add_cyl_e(body_objs, f"SullBracerBand_{tag}", tuple(c0.lerp(c1, 0.65)), tuple(c0.lerp(c1, 0.82)), 0.052, 0.052, segs=12, mat=common["brass"])
        assign_uniform_weights(o_br, {lo_k: 1.0})
        assign_uniform_weights(o_bt, {lo_k: 1.0})

    # Heavy Matte Spacer Utility Belt + Weathered Brass Buckle + Asymmetric Mechanic Tool Pouches!
    y_belt = pelv_e.y + 0.056
    o_belt = add_sculpt_loft_y(
        body_objs, "SullSpacerBelt",
        [
            (0.0, y_belt - 0.032, waist_cz, waist_rx + 0.015, waist_rz + 0.017, waist_rz + 0.017),
            (0.0, y_belt,         waist_cz, waist_rx + 0.021, waist_rz + 0.023, waist_rz + 0.023),
            (0.0, y_belt + 0.032, waist_cz, waist_rx + 0.015, waist_rz + 0.017, waist_rz + 0.017),
        ],
        segs=20, mat=common["leather_dark"],
    )
    assign_uniform_weights(o_belt, {"pelvis": 0.65, "spine_01": 0.35})
    o_bk = add_box_e(body_objs, "SullBeltBuckle", (0.0, y_belt, waist_cz + waist_rz + 0.024), (0.038, 0.030, 0.011), mat=common["brass"], bevel_w=0.004)
    assign_uniform_weights(o_bk, {"pelvis": 0.65, "spine_01": 0.35})
    for idx, deg in enumerate((-142, -78, 66, 128, 175)):
        a = math.radians(deg)
        px = math.cos(a) * (waist_rx + 0.028)
        pz = waist_cz + math.sin(a) * (waist_rz + 0.028)
        o_p = add_box_e(
            body_objs, f"SullBeltPouch_{idx}", (px, y_belt - 0.008, pz),
            (0.024, 0.038, 0.018), (0.0, -a + math.pi * 0.5, 0.0),
            common["leather_brown"] if idx % 2 == 0 else common["gunmetal"], bevel_w=0.004,
        )
        assign_uniform_weights(o_p, {"pelvis": 0.72, "spine_01": 0.28})

    # === 4. GPU CYCLES 2-ZONE PBR BAKE (0% INVERTED UVS, MATTE DERMIS & CLOTH, BLOOM-SAFE!) ===
    hero_head = bake_zone_uv_positive_bloom_safe("sullustan_HeadAndHands", head_objs, body_objs, res=res, smooth_all=True, max_albedo_srgb=0.78, ao_floor=0.46)
    hero_body = bake_zone_uv_positive_bloom_safe("sullustan_BodyAndGear", body_objs, [hero_head] if hero_head else [], res=res, smooth_all=True, max_albedo_srgb=0.78, ao_floor=0.50)
    export_meshes = [m for m in (hero_head, hero_body) if m is not None]

    # === 5. TRANSFORM TO EXACT KOTOR II ODYSSEY SPACE (+Y FWD, +Z UP, Z=0..1.60m) & RIG! ===
    joints_k2 = transform_to_odyssey_k2_and_ground(export_meshes, joints_b, target_height=1.60)
    for m_obj in export_meshes:
        remap_vertex_groups_to_k2(m_obj, fallback_bone="head_g" if "Head" in m_obj.name else "torsoUpr_g")

    arm_obj = build_k2_humanoid_armature("N_Sullustan", joints_k2)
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
    patch_character_glb_extras(out_glb)

    tris = sum(len(m.data.polygons) for m in export_meshes)
    kb = out_glb.stat().st_size / 1024.0
    print(f"[build_sullustan V2] DONE: {out_glb.name} ({kb:.1f} KB, {tris} tris, {len(arm_obj.data.bones)} bones) in {time.time() - t_start:.1f}s")


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build & rig Project Redemption Sullustan V2 GLB.")
    ap.add_argument("--out", type=Path, default=_REPO_ROOT / "pack" / "models" / "pr_sullustan.glb")
    ap.add_argument("--res", type=int, default=1024)
    args = ap.parse_args(argv)
    build_sullustan(args.out, res=args.res)


if __name__ == "__main__":
    main()
