"""
Project Redemption -- Landed Exterior Ebon Hawk (`pack/models/pr_ebon_exterior.glb`)
(`tools/assets/build_ebon_exterior.py`, Blender 4.5, `odyssey_z_up = true`)

v2 (Entry #86 #1, Jack P0: "use the space combat model for the ebon hawk"):
The hull hero mesh is now the sculpted 29K-tri space-combat Ebon Hawk
(`assets/space_ships/ebon_hawk.glb`: twin circular orange turbines, tapered mandibles,
dorsal dish/turret, cockpit canopy, baked PBR textures). The procedural box-kit hull
("Lego" oatmeal blocks) is gone. This script only:
  1. imports the space GLB, bakes every node transform into mesh data,
  2. scales it uniformly (circular engines stay circular) so its nose-to-stern length
     fills the canonical landed footprint Y=[-16.87,+15.75] and its dorsal peak sits
     at Z=+7.88 (belly ~Z=+2.1),
  3. adds weathered gunmetal landing gear + the walkmesh-exact 45-degree boarding ramp,
     each strut/collar sized by ray-casting the real hull underside,
  4. exports with `extras.odyssey_z_up = true`.

Frame (Odyssey Z-up, identical to v1 so all 6 `[[room_replacements]]` Procrustes
offsets/yaws stay valid): +X = Starboard, +Y = Forward Nose, -Y = Stern twin engines,
+Z = Up, Z=0 = landing pad. Landing pads: `106per01`, `201tel01`, `301nara`,
`401dxna`, `601dani`, `701kore`.

Walkmesh-matched fixtures (unchanged from v1):
  - Boarding Ramp Threshold : X=[+3.90,+6.75], Y=[+6.61,+8.00], Z=[0.00,+0.18]
  - Boarding Ramp 45-deg Deck: X=[+3.90,+6.75], (Y=+6.61, Z=+0.20) -> (Y=+4.54, Z=+2.27)
  - Port Forward Gear Skid  : X=[-9.90,-8.86], Y=[+2.70,+6.85], Z=[0.00,+2.35]
  - Stbd Forward Gear Skid  : X=[+8.84,+9.89], Y=[+2.70,+6.85], Z=[0.00,+2.35]
  - Aft Center Gear Skid    : X=[-1.13,+1.04], Y=[-9.24,-6.68], Z=[0.00,+2.25]

Usage:
  blender --background -t 4 --python tools/assets/build_ebon_exterior.py
"""
from __future__ import annotations

import math
import os
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from build_env_pbr_lib import (
    add_beveled_box,
    add_tapered_box,
    add_torus_ring,
    add_tube_between,
    auto_box_uv,
    clear_scene,
    export_odyssey_glb,
    make_mesh_obj,
)
from build_ebon_hawk_props import EbonHawkMaterialCache

# Canonical landed footprint (v1 Procrustes fit against vanilla `101PER01_EH1` etc.)
TARGET_Y_MIN = -16.87
TARGET_Y_MAX = 15.75
TARGET_Z_MAX = 7.88

# Walkmesh ramp (Odyssey Z-up, GLB-local)
RAMP_X0, RAMP_X1 = 3.90, 6.75
RAMP_THRESH_Y0, RAMP_THRESH_Y1 = 6.61, 8.00
RAMP_TOP_Y, RAMP_TOP_Z = 4.54, 2.27
RAMP_FOOT_Y, RAMP_FOOT_Z = 6.61, 0.20

# Landing gear (cx, cy, skid_w, skid_l)
GEAR = (
    ("port_fwd", -9.38, 4.78, 1.06, 4.16),
    ("stbd_fwd", 9.36, 4.78, 1.06, 4.16),
    ("aft_ctr", -0.05, -7.96, 2.16, 2.56),
)


def _find_space_hawk() -> Path:
    """Locates `assets/space_ships/ebon_hawk.glb` (gitignored; lives in the main checkout)."""
    env = os.environ.get("PR_EBON_SPACE_GLB")
    cands: list[Path] = []
    if env:
        cands.append(Path(env))
    cands.append(REPO_ROOT / "assets" / "space_ships" / "ebon_hawk.glb")
    git_marker = REPO_ROOT / ".git"
    if git_marker.is_file():
        # Linked worktree: `gitdir: <main>/.git/worktrees/<name>` -> main checkout root.
        txt = git_marker.read_text(encoding="utf-8").strip()
        if txt.startswith("gitdir:"):
            gd = Path(txt.split(":", 1)[1].strip())
            for parent in gd.parents:
                if parent.name == ".git":
                    cands.append(parent.parent / "assets" / "space_ships" / "ebon_hawk.glb")
                    break
    for c in cands:
        if c.is_file():
            return c
    raise FileNotFoundError(f"space-combat ebon_hawk.glb not found in {cands}")


def _import_space_hull(src: Path) -> list[bpy.types.Object]:
    """Imports the space GLB and bakes every node transform into single-user world-space mesh data."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=str(src))
    bpy.context.view_layer.update()
    new_objs = [o for o in bpy.data.objects if o not in before]
    meshes = []
    for o in new_objs:
        if o.type != "MESH" or o.data is None:
            continue
        if o.data.users > 1:
            o.data = o.data.copy()
        mw = o.matrix_world.copy()
        o.parent = None
        o.data.transform(mw)
        o.matrix_world = Matrix.Identity(4)
        meshes.append(o)
    for o in new_objs:
        if o.type != "MESH":
            bpy.data.objects.remove(o, do_unlink=True)
    bpy.context.view_layer.update()
    return meshes


def _bounds(objs: list[bpy.types.Object]) -> tuple[Vector, Vector]:
    mn = Vector((1e9, 1e9, 1e9))
    mx = Vector((-1e9, -1e9, -1e9))
    for o in objs:
        for v in o.data.vertices:
            for i in range(3):
                mn[i] = min(mn[i], v.co[i])
                mx[i] = max(mx[i], v.co[i])
    return mn, mx


def _centroid_y(o: bpy.types.Object) -> float:
    n = len(o.data.vertices)
    return sum(v.co.y for v in o.data.vertices) / max(n, 1)


def _fit_to_landed_frame(meshes: list[bpy.types.Object]) -> float:
    """Orients nose to +Y / engines to -Y and uniformly fits the canonical landed footprint."""
    eng = [o for o in meshes if o.name.lower().startswith("engcoreglow")]
    if eng and sum(_centroid_y(o) for o in eng) / len(eng) > 0.0:
        rot = Matrix.Rotation(math.pi, 4, "Z")
        for o in meshes:
            o.data.transform(rot)
    mn, mx = _bounds(meshes)
    s = (TARGET_Y_MAX - TARGET_Y_MIN) / (mx.y - mn.y)
    cx = 0.5 * (mn.x + mx.x)
    t = Matrix.Translation(Vector((-cx * s, TARGET_Y_MIN - mn.y * s, TARGET_Z_MAX - mx.z * s)))
    m = t @ Matrix.Scale(s, 4)
    for o in meshes:
        o.data.transform(m)
        o.data.update()
    bpy.context.view_layer.update()
    return s


def _hull_bvh(meshes: list[bpy.types.Object]) -> BVHTree:
    bm = bmesh.new()
    for o in meshes:
        bm.from_mesh(o.data)
    bm.verts.ensure_lookup_table()
    tree = BVHTree.FromBMesh(bm)
    bm.free()
    return tree


def _underside_z(tree: BVHTree, x: float, y: float, default: float) -> float:
    """Z of the first hull surface hit shooting straight up from the landing pad at (x, y)."""
    hit, _n, _i, _d = tree.ray_cast(Vector((x, y, -1.0)), Vector((0.0, 0.0, 1.0)), 20.0)
    return hit.z if hit is not None else default


def _patch_underside(tree: BVHTree, x0: float, x1: float, y0: float, y1: float, default: float) -> float:
    """Highest underside Z over a small 3x3 sample patch (so collars fully bury into the hull)."""
    zs = []
    for fx in (0.0, 0.5, 1.0):
        for fy in (0.0, 0.5, 1.0):
            zs.append(_underside_z(tree, x0 + (x1 - x0) * fx, y0 + (y1 - y0) * fy, default))
    return max(zs)


def _add_ramp_deck_material(cache: EbonHawkMaterialCache) -> None:
    """Non-slip ribbed dark boarding ramp deck with subtle amber edge safety chevrons."""
    s2 = 512
    ry, rx = np.mgrid[0:s2, 0:s2].astype(np.float32) / s2
    tread = 0.5 + 0.5 * np.sin(ry * math.pi * 44.0)
    edge_stripe = ((rx < 0.08) | (rx > 0.92)).astype(np.float32)
    chev = ((np.sin((ry * 22.0 + np.abs(rx - 0.5) * 10.0) * math.pi) > 0.0).astype(np.float32)) * edge_stripe
    ralb = np.zeros((s2, s2, 4), dtype=np.uint8)
    base_g = 0.20 + 0.07 * tread
    ralb[:, :, 0] = np.clip((base_g * (1.0 - chev) + 0.62 * chev) * 255, 0, 195).astype(np.uint8)
    ralb[:, :, 1] = np.clip((base_g * (1.0 - chev) + 0.44 * chev) * 255, 0, 175).astype(np.uint8)
    ralb[:, :, 2] = np.clip((base_g * 1.06 * (1.0 - chev) + 0.14 * chev) * 255, 0, 175).astype(np.uint8)
    ralb[:, :, 3] = 255
    cache._specs["eh_ramp_deck"] = dict(albedo=ralb, metallic=0.58, roughness=0.55)


def _add_landing_gear(bms: dict[str, bmesh.types.BMesh], cx: float, cy: float, skid_w: float, skid_l: float, top_z: float) -> None:
    """Weathered gunmetal oleo struts + armored skid (Z=0.00) rising into the real hull underside."""
    add_beveled_box(bms["gunmetal"], (cx, cy, 0.11), (skid_w, skid_l, 0.22), bevel=0.05)
    add_beveled_box(bms["steel"], (cx, cy, 0.25), (skid_w * 0.86, skid_l * 0.88, 0.08), bevel=0.025)
    for dy in (-skid_l * 0.44, skid_l * 0.44):
        add_beveled_box(bms["steel"], (cx, cy + dy, 0.14), (skid_w * 0.92, 0.28, 0.22), bevel=0.04)
    col_off = skid_l * 0.24 if skid_l > skid_w * 1.3 else 0.0
    for s in ((-1.0, 1.0) if col_off > 0.1 else (0.0,)):
        py = cy + s * col_off
        add_tube_between(bms["gunmetal"], (cx, py, 0.26), (cx, py, 0.26 + (top_z - 0.26) * 0.60), 0.27, segs=18, r1=0.25)
        add_tube_between(bms["steel"], (cx, py, 0.20 + (top_z - 0.26) * 0.55), (cx, py, top_z + 0.35), 0.18, segs=18, r1=0.20)
        add_torus_ring(bms["bronze"], (cx, py, 0.26 + (top_z - 0.26) * 0.60), 0.28, 0.05, major_segs=18, minor_segs=8)
    # Diagonal hydraulic brace struts + scissor torque link
    for sx in (-1.0, 1.0):
        add_tube_between(bms["gunmetal"], (cx + sx * skid_w * 0.30, cy, 0.30), (cx + sx * skid_w * 0.70, cy, top_z + 0.25), 0.09, segs=10)
    add_tube_between(bms["steel"], (cx, cy - 0.32, 0.55), (cx, cy + 0.30, top_z * 0.45), 0.06, segs=8)
    # Gear-well mounting collar buried into the hull skin
    add_beveled_box(bms["gunmetal"], (cx, cy, top_z + 0.10), (skid_w * 1.35, skid_l * 0.70 if col_off else skid_l * 0.9, 0.50), bevel=0.08)


def build_landing_kit(cache: EbonHawkMaterialCache, tree: BVHTree) -> list[bpy.types.Object]:
    """Landing gear + walkmesh-exact starboard boarding ramp + airlock collar."""
    _add_ramp_deck_material(cache)
    bms = {k: bmesh.new() for k in ("steel", "gunmetal", "bronze", "ramp", "amber")}

    # --- Landing gear: struts reach the actual ray-cast hull underside ---
    for name, cx, cy, w, l in GEAR:
        top = _patch_underside(tree, cx - w * 0.5, cx + w * 0.5, cy - l * 0.3, cy + l * 0.3, 2.30)
        print(f"  [gear] {name:9s} underside Z={top:+.2f}")
        _add_landing_gear(bms, cx, cy, w, l, top)

    # --- Boarding ramp (exact walkmesh) ---
    rx_c = 0.5 * (RAMP_X0 + RAMP_X1)
    rw = RAMP_X1 - RAMP_X0 - 0.01
    thresh_c = 0.5 * (RAMP_THRESH_Y0 + RAMP_THRESH_Y1)
    thresh_l = RAMP_THRESH_Y1 - RAMP_THRESH_Y0
    add_beveled_box(bms["ramp"], (rx_c, thresh_c, 0.085), (rw, thresh_l, 0.17), bevel=0.04)
    add_tapered_box(bms["steel"], (rx_c, RAMP_THRESH_Y1, 0.06), (rw, 0.24), (rw * 0.96, 0.08), 0.12)
    dy = RAMP_FOOT_Y - RAMP_TOP_Y
    dz = RAMP_TOP_Z - RAMP_FOOT_Z
    slope_len = math.hypot(dy, dz) + 0.10
    ang = math.atan2(dz, dy)
    # Deck slab centre sits half its 0.20 m thickness below the walkmesh plane (along the slope normal)
    nrm_y, nrm_z = math.sin(ang), math.cos(ang)
    mid_y = 0.5 * (RAMP_FOOT_Y + RAMP_TOP_Y) - 0.10 * nrm_y
    mid_z = 0.5 * (RAMP_FOOT_Z + RAMP_TOP_Z) - 0.10 * nrm_z
    add_beveled_box(bms["ramp"], (rx_c, mid_y, mid_z), (rw, slope_len, 0.20), rot_xyz=(-ang, 0.0, 0.0), bevel=0.03)
    for s_edge in (-1.0, 1.0):
        ex = rx_c + s_edge * (rw * 0.5 + 0.09)
        add_beveled_box(bms["gunmetal"], (ex, mid_y, mid_z + 0.08), (0.18, slope_len + 0.06, 0.36), rot_xyz=(-ang, 0.0, 0.0), bevel=0.03)
        add_beveled_box(bms["gunmetal"], (ex, thresh_c, 0.14), (0.18, thresh_l, 0.28), bevel=0.03)
        add_beveled_box(bms["amber"], (ex, RAMP_FOOT_Y + 0.02, 0.36), (0.12, 0.18, 0.10), bevel=0.02)

    # --- Airlock collar: from ramp head up into the real hull underside ---
    hull_z = _patch_underside(tree, RAMP_X0, RAMP_X1, RAMP_TOP_Y - 1.2, RAMP_TOP_Y, RAMP_TOP_Z + 0.4)
    print(f"  [ramp] airlock hull underside Z={hull_z:+.2f}")
    col_top = max(hull_z + 0.35, RAMP_TOP_Z + 0.5)
    col_bot = RAMP_TOP_Z - 0.25
    col_h = col_top - col_bot
    col_cz = 0.5 * (col_top + col_bot)
    col_y = RAMP_TOP_Y - 0.55
    # Door-frame side jambs + rear bulkhead (open toward the ramp, dark recess reads as the hatch)
    for s_edge in (-1.0, 1.0):
        add_beveled_box(bms["gunmetal"], (rx_c + s_edge * (rw * 0.5 + 0.16), col_y, col_cz), (0.34, 1.30, col_h), bevel=0.05)
        # Hydraulic lowering rams (frame -> mid-ramp)
        ex = rx_c + s_edge * (rw * 0.5 + 0.09)
        add_tube_between(bms["gunmetal"], (ex, RAMP_TOP_Y - 0.20, RAMP_TOP_Z + 0.90), (ex, RAMP_TOP_Y + 0.80, RAMP_TOP_Z - 0.45), 0.10, segs=12)
        add_tube_between(bms["steel"], (ex, RAMP_TOP_Y + 0.70, RAMP_TOP_Z - 0.32), (ex, RAMP_TOP_Y + 1.55, RAMP_TOP_Z - 1.20), 0.07, segs=12)
    add_beveled_box(bms["steel"], (rx_c, col_y - 0.55, col_cz), (rw + 0.10, 0.20, col_h), bevel=0.04)
    add_beveled_box(bms["gunmetal"], (rx_c, col_y, col_top - 0.15), (rw + 0.66, 1.30, 0.30), bevel=0.05)
    add_beveled_box(bms["amber"], (rx_c, col_y + 0.62, RAMP_TOP_Z + 0.02 + min(2.0, col_h - 0.6)), (rw * 0.75, 0.08, 0.10), bevel=0.02)

    mat_map = {
        "steel": "eh_brushed_steel",
        "gunmetal": "eh_gunmetal_frame",
        "bronze": "eh_bronze_trim",
        "ramp": "eh_ramp_deck",
        "amber": "eh_em_amber",
    }
    objs = []
    for k, bm in bms.items():
        if len(bm.verts) == 0:
            bm.free()
            continue
        auto_box_uv(bm, scale=0.45 if k == "ramp" else 0.32)
        obj = make_mesh_obj(f"ebon_ext_gear_{k}", bm, cache.get(mat_map[k]), smooth=False)
        if obj is not None:
            objs.append(obj)
    return objs


def main() -> None:
    out_path = REPO_ROOT / "pack" / "models" / "pr_ebon_exterior.glb"
    src = _find_space_hawk()
    print(f"  [src] {src}")
    with tempfile.TemporaryDirectory(prefix="pr_ebon_ext_") as tmp:
        cache = EbonHawkMaterialCache(Path(tmp))
        clear_scene()
        cache.reset_for_scene()
        hull = _import_space_hull(src)
        s = _fit_to_landed_frame(hull)
        hmn, hmx = _bounds(hull)
        print(
            f"  [hull] {len(hull)} meshes, uniform scale {s:.4f} | "
            f"X=[{hmn.x:+.2f},{hmx.x:+.2f}] Y=[{hmn.y:+.2f},{hmx.y:+.2f}] Z=[{hmn.z:+.2f},{hmx.z:+.2f}]"
        )
        for o in hull:
            omn, omx = _bounds([o])
            print(f"    - {o.name:20s} Y=[{omn.y:+.2f},{omx.y:+.2f}] Z=[{omn.z:+.2f},{omx.z:+.2f}] X=[{omn.x:+.2f},{omx.x:+.2f}]")
        tree = _hull_bvh(hull)
        kit = build_landing_kit(cache, tree)
        objs = hull + kit
        bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=0.0)
        sz = tuple(bmax[i] - bmin[i] for i in range(3))
        kb = out_path.stat().st_size / 1024.0
        print(
            f"  [OK] {out_path.name:28s} | {kb:6.1f} KB | "
            f"size=({sz[0]:.2f},{sz[1]:.2f},{sz[2]:.2f}) "
            f"X=[{bmin[0]:+.2f},{bmax[0]:+.2f}] Y=[{bmin[1]:+.2f},{bmax[1]:+.2f}] Z=[{bmin[2]:+.2f},{bmax[2]:+.2f}]"
        )


if __name__ == "__main__":
    main()
