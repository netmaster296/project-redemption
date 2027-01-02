"""
Project Redemption -- Landed Exterior Ebon Hawk (`pack/models/pr_ebon_exterior.glb`)
(`tools/assets/build_ebon_exterior.py`, Blender 4.5, `odyssey_z_up = true`)

v3 (Entry #86 #1 + Entry #111 Chief QA fixes):
The hull hero mesh is the sculpted 29K-tri space-combat Ebon Hawk
(`assets/space_ships/ebon_hawk.glb`: twin circular orange turbines, tapered mandibles,
dorsal dish/turret, cockpit canopy, baked 2048^2 PBR textures):
  1. Imports the space GLB and bakes every node transform into single-user mesh data.
  2. Uniformly fits the canonical landed footprint (Y=[-16.87,+15.75], dorsal peak
     Z=+7.88, belly ~Z=+2.12, circular engines stay circular).
  3. Surgically carves a weathered Corellian boarding-bay recess into only the 9
     hull components overlapping X=[3.50,7.15], Y=[3.70,6.85], Z=[0.50,4.75] (keeping
     all untouched hull polygons and custom normals 100% intact, with >= 2.23 m clear
     vertical doorway headroom at Y=4.54, Z=2.27..4.50 and an unburied lintel beacon).
  4. Attaches weathered gunmetal landing gear (per-column belly ray-cast, welded
     hinged V-scissor torque links, inward thick-belly drag braces) + walkmesh-exact
     45-deg boarding ramp with strictly collinear exterior hydraulic rams and positive-
     volume outward-wound entry lip (0 red backfaces).
  5. Clamps all emissive materials to bloom-safe `emissiveFactor <= 0.74` (below
     `glow.wgsl` 0.847 threshold) and exports with `extras.odyssey_z_up = true`.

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

import json
import math
import os
import struct
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector
from mathutils.bvhtree import BVHTree

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from build_env_pbr_lib import (
    _merge_sub,
    add_beveled_box,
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

# Carved boarding-bay recess bounds (stays >= 1.37 m below dorsal hull Z >= 6.12 m)
BAY_X0, BAY_X1 = 3.50, 7.15
BAY_Y0, BAY_Y1 = 3.70, 6.85
BAY_Z0, BAY_Z1 = 0.50, 4.75

# Landing gear (name, cx, cy, skid_w, skid_l)
GEAR = (
    ("port_fwd", -9.38, 4.78, 1.06, 4.16),
    ("stbd_fwd", 9.36, 4.78, 1.06, 4.16),
    ("aft_ctr", -0.05, -7.96, 2.16, 2.56),
)

# Bloom-safe ceiling (strictly below `glow.wgsl` 0.847 LUT threshold)
MAX_EMISSIVE_FACTOR = 0.74
BLOOM_SAFE_EMISSIVE = {
    "Emissive_EngineAmber": (0.74, 0.34, 0.074),
    "Emissive_CockpitDim": (0.68, 0.38, 0.12),
    "Emissive_SensorCyan": (0.13, 0.56, 0.72),
    "Emissive_NavRed": (0.72, 0.06, 0.04),
    "Emissive_NavGreen": (0.04, 0.72, 0.13),
}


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


def _ray_z_range(tree: BVHTree, x: float, y: float) -> tuple[float | None, float | None]:
    """Returns (underside_z, dorsal_top_z) at (x, y) by vertical ray-casts against the hull."""
    hb = tree.ray_cast(Vector((x, y, -5.0)), Vector((0.0, 0.0, 1.0)), 25.0)
    ht = tree.ray_cast(Vector((x, y, 20.0)), Vector((0.0, 0.0, -1.0)), 25.0)
    zb = hb[0].z if hb[0] is not None else None
    zt = ht[0].z if ht[0] is not None else None
    return zb, zt


def _column_belly_limits(
    tree: BVHTree,
    x: float,
    y: float,
    radius: float,
    default_bot: float = 2.80,
) -> tuple[float, float, float]:
    """
    Samples the hull directly above a strut/collar footprint (center + 8 perimeter points
    on the full outer collar radius). Returns (z_bot_min, z_bot_max, z_embed) where z_embed
    buries every degree of the collar cleanly inside the curved hull skin without poking
    out below a sloped chine or breaching dorsal armor.
    """
    bots: list[float] = []
    tops: list[float] = []
    pts = [(0.0, 0.0)] + [
        (radius * math.cos(k * math.pi * 0.25), radius * math.sin(k * math.pi * 0.25))
        for k in range(8)
    ]
    for dx, dy in pts:
        zb, zt = _ray_z_range(tree, x + dx, y + dy)
        if zb is not None and zt is not None and (zt - zb) > 0.35:
            bots.append(zb)
            tops.append(zt)
    if not bots:
        return default_bot, default_bot, default_bot + 0.16
    z_bot_min = min(bots)
    z_bot_max = max(bots)
    z_top_min = min(tops)
    # Bury 18 cm above the highest local perimeter hit, capped safely below dorsal skin
    z_embed = min(z_bot_max + 0.18, z_top_min - 0.35)
    z_embed = max(z_embed, z_bot_max + 0.08)
    return z_bot_min, z_bot_max, z_embed


def _carve_boarding_bay(
    hull_objs: list[bpy.types.Object],
    bay_mat: bpy.types.Material,
) -> bpy.types.Object:
    """
    Surgically carves the boarding-bay recess X=[BAY_X0,BAY_X1], Y=[BAY_Y0,BAY_Y1],
    Z=[BAY_Z0,BAY_Z1] out of ONLY the closed manifold components of `ebon_hawk_hull`
    that overlap the cutout box. All untouched polygons stay on `ebon_hawk_hull` with
    their original custom split normals and 2048^2 UVs completely preserved.
    """
    hull_obj = next(o for o in hull_objs if o.name == "ebon_hawk_hull")
    orig_mat = hull_obj.data.materials[0]

    # Build a welded working copy strictly to identify closed connected components
    bm_w = bmesh.new()
    bm_w.from_mesh(hull_obj.data)
    face_id_layer = bm_w.faces.layers.int.new("orig_idx")
    for idx, f in enumerate(bm_w.faces):
        f[face_id_layer] = idx
    bmesh.ops.remove_doubles(bm_w, verts=bm_w.verts, dist=1e-4)
    bm_w.faces.ensure_lookup_table()
    uv_src = bm_w.loops.layers.uv.active

    visited: set[bmesh.types.BMFace] = set()
    hit_comps: list[tuple[list[bmesh.types.BMFace], int]] = []
    hit_orig_indices: set[int] = set()

    for f in bm_w.faces:
        if f in visited:
            continue
        stack = [f]
        comp: list[bmesh.types.BMFace] = []
        visited.add(f)
        while stack:
            cur = stack.pop()
            comp.append(cur)
            for e in cur.edges:
                for nf in e.link_faces:
                    if nf not in visited:
                        visited.add(nf)
                        stack.append(nf)
        xs = [v.co.x for cf in comp for v in cf.verts]
        ys = [v.co.y for cf in comp for v in cf.verts]
        zs = [v.co.z for cf in comp for v in cf.verts]
        if (
            max(xs) >= BAY_X0
            and min(xs) <= BAY_X1
            and max(ys) >= BAY_Y0
            and min(ys) <= BAY_Y1
            and max(zs) >= BAY_Z0
            and min(zs) <= BAY_Z1
        ):
            bd = sum(1 for cf in comp for e in cf.edges if e.is_boundary)
            hit_comps.append((comp, bd))
            for cf in comp:
                hit_orig_indices.add(cf[face_id_layer])

    print(f"  [carve] overlapping components={len(hit_comps)}, faces_to_carve={len(hit_orig_indices)}")

    # Create cutter prism once
    bpy.ops.mesh.primitive_cube_add(size=1.0)
    cut = bpy.context.active_object
    cut.name = "_RampBayCutter"
    cut.scale = (BAY_X1 - BAY_X0, BAY_Y1 - BAY_Y0, BAY_Z1 - BAY_Z0)
    cut.location = (0.5 * (BAY_X0 + BAY_X1), 0.5 * (BAY_Y0 + BAY_Y1), 0.5 * (BAY_Z0 + BAY_Z1))
    bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    cut.data.materials.append(bay_mat)

    carved_bm = bmesh.new()
    uv_dst = carved_bm.loops.layers.uv.new("UVMap")

    for i, (comp, bd) in enumerate(hit_comps):
        cbm = bmesh.new()
        cuv = cbm.loops.layers.uv.new("UVMap")
        cmap: dict[int, bmesh.types.BMVert] = {}
        for f in comp:
            fvs = []
            for v in f.verts:
                if v.index not in cmap:
                    cmap[v.index] = cbm.verts.new(v.co)
                fvs.append(cmap[v.index])
            try:
                nf = cbm.faces.new(fvs)
                nf.material_index = 0
                nf.smooth = f.smooth
                for ls, ld in zip(f.loops, nf.loops):
                    ld[cuv].uv = ls[uv_src].uv.copy()
            except ValueError:
                pass
        cme = bpy.data.meshes.new(f"_carve_comp_{i}")
        cbm.to_mesh(cme)
        cbm.free()
        cme.materials.append(orig_mat)
        cme.materials.append(bay_mat)
        cobj = bpy.data.objects.new(f"_carve_comp_{i}", cme)
        bpy.context.collection.objects.link(cobj)

        modb = cobj.modifiers.new("CutBay", "BOOLEAN")
        modb.operation = "DIFFERENCE"
        modb.solver = "EXACT"
        modb.use_hole_tolerant = bd > 0
        modb.object = cut
        bpy.context.view_layer.objects.active = cobj
        bpy.ops.object.modifier_apply(modifier=modb.name)

        rbm = bmesh.new()
        rbm.from_mesh(cobj.data)
        bmesh.ops.triangulate(rbm, faces=rbm.faces)
        rbm.normal_update()
        ruv = rbm.loops.layers.uv.active
        # Re-project clean world-scale box UVs onto cut cavity faces (material_index == 1)
        for f in rbm.faces:
            if f.material_index == 1:
                f.smooth = False
                n = f.normal
                ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
                for lp in f.loops:
                    p = lp.vert.co
                    if az >= ax and az >= ay:
                        lp[ruv].uv = (p.x * 0.32, p.y * 0.32)
                    elif ax >= ay:
                        lp[ruv].uv = (p.y * 0.32, p.z * 0.32)
                    else:
                        lp[ruv].uv = (p.x * 0.32, p.z * 0.32)
        ensure_positive_uvs(rbm)

        rmap: dict[int, bmesh.types.BMVert] = {}
        for f in rbm.faces:
            fvs = []
            for v in f.verts:
                if v.index not in rmap:
                    rmap[v.index] = carved_bm.verts.new(v.co)
                fvs.append(rmap[v.index])
            try:
                nf = carved_bm.faces.new(fvs)
                nf.material_index = f.material_index
                nf.smooth = f.smooth
                for ls, ld in zip(f.loops, nf.loops):
                    ld[uv_dst].uv = ls[ruv].uv.copy()
            except ValueError:
                pass
        rbm.free()
        bpy.data.objects.remove(cobj, do_unlink=True)
        bpy.data.meshes.remove(cme, do_unlink=True)

    bpy.data.objects.remove(cut, do_unlink=True)
    bm_w.free()

    # Delete ONLY the carved polygons from original `ebon_hawk_hull` (preserving untouched
    # custom normals and 2048^2 UVs on all remaining 26,358 polygons via Edit Mode delete).
    bpy.ops.object.select_all(action="DESELECT")
    hull_obj.select_set(True)
    bpy.context.view_layer.objects.active = hull_obj
    bpy.ops.object.mode_set(mode="EDIT")
    ebm = bmesh.from_edit_mesh(hull_obj.data)
    ebm.faces.ensure_lookup_table()
    to_del = [ebm.faces[idx] for idx in hit_orig_indices if idx < len(ebm.faces)]
    bmesh.ops.delete(ebm, geom=to_del, context="FACES")
    bmesh.update_edit_mesh(hull_obj.data)
    bpy.ops.object.mode_set(mode="OBJECT")

    # Build sibling object `ebon_hawk_hull_bay` with crisp 35-deg edge split shading
    bay_mesh = bpy.data.meshes.new("ebon_hawk_hull_bay")
    carved_bm.normal_update()
    carved_bm.to_mesh(bay_mesh)
    carved_bm.free()
    bay_mesh.materials.append(orig_mat)
    bay_mesh.materials.append(bay_mat)
    bay_obj = bpy.data.objects.new("ebon_hawk_hull_bay", bay_mesh)
    bpy.context.collection.objects.link(bay_obj)
    es = bay_obj.modifiers.new("EdgeSplit", "EDGE_SPLIT")
    es.split_angle = math.radians(35.0)
    es.use_edge_angle = True
    bpy.context.view_layer.objects.active = bay_obj
    bpy.ops.object.modifier_apply(modifier=es.name)
    bpy.context.view_layer.update()
    return bay_obj


def _make_hatch_amber_material() -> bpy.types.Material:
    """Bloom-safe solid amber hatch beacon material (no dummy texture, max channel 0.72 <= 0.74)."""
    mat = bpy.data.materials.new("pr_sw_eh_em_amber")
    mat.use_nodes = True
    bsdf = next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    col = (0.72, 0.44, 0.14, 1.0)
    bsdf.inputs["Base Color"].default_value = col
    bsdf.inputs["Metallic"].default_value = 0.15
    bsdf.inputs["Roughness"].default_value = 0.30
    bsdf.inputs["Emission Color"].default_value = col
    bsdf.inputs["Emission Strength"].default_value = 1.0
    return mat


def _clamp_scene_emissives() -> None:
    """Clamps all space-combat emissive materials below `glow.wgsl`'s 0.847 bloom threshold."""
    for mat in bpy.data.materials:
        if not mat.use_nodes or mat.node_tree is None:
            continue
        bsdf = next((n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED"), None)
        if bsdf is None:
            continue
        if mat.name in BLOOM_SAFE_EMISSIVE:
            r, g, b = BLOOM_SAFE_EMISSIVE[mat.name]
            bsdf.inputs["Base Color"].default_value = (r, g, b, 1.0)
            bsdf.inputs["Emission Color"].default_value = (r, g, b, 1.0)
            bsdf.inputs["Emission Strength"].default_value = 1.0
        elif bsdf.inputs["Emission Strength"].default_value > 0.0:
            ec = bsdf.inputs["Emission Color"].default_value
            mx = max(ec[0], ec[1], ec[2], 1e-6)
            if mx > MAX_EMISSIVE_FACTOR:
                scale = MAX_EMISSIVE_FACTOR / mx
                bsdf.inputs["Emission Color"].default_value = (
                    ec[0] * scale,
                    ec[1] * scale,
                    ec[2] * scale,
                    1.0,
                )
            bsdf.inputs["Emission Strength"].default_value = min(
                bsdf.inputs["Emission Strength"].default_value,
                1.0,
            )


def _clamp_and_verify_glb_emissives(glb_path: Path) -> None:
    """Post-export glTF JSON check guaranteeing every emissiveFactor <= 0.74 and strength <= 1.0."""
    raw = glb_path.read_bytes()
    assert raw[:4] == b"glTF"
    jlen = struct.unpack("<I", raw[12:16])[0]
    g = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    blen = struct.unpack("<I", raw[20 + jlen : 24 + jlen])[0]
    bin_buf = raw[28 + jlen : 28 + jlen + blen]

    changed = False
    for m in g.get("materials", []):
        ef = m.get("emissiveFactor")
        if ef:
            mx = max(float(c) for c in ef)
            if mx > MAX_EMISSIVE_FACTOR:
                sc = MAX_EMISSIVE_FACTOR / mx
                m["emissiveFactor"] = [round(float(c) * sc, 4) for c in ef]
                changed = True
        ext = m.get("extensions")
        if isinstance(ext, dict) and "KHR_materials_emissive_strength" in ext:
            if float(ext["KHR_materials_emissive_strength"].get("emissiveStrength", 1.0)) > 1.0:
                del ext["KHR_materials_emissive_strength"]
                changed = True
            if not ext:
                del m["extensions"]
        # Verify final values
        ef_final = m.get("emissiveFactor", [0.0, 0.0, 0.0])
        assert max(float(c) for c in ef_final) <= MAX_EMISSIVE_FACTOR + 1e-4, (
            f"bloom-unsafe emissiveFactor on {m.get('name')}: {ef_final}"
        )

    if changed:
        if "extensionsUsed" in g and "KHR_materials_emissive_strength" in g["extensionsUsed"]:
            still = any(
                "KHR_materials_emissive_strength" in m.get("extensions", {})
                for m in g.get("materials", [])
            )
            if not still:
                g["extensionsUsed"] = [
                    x for x in g["extensionsUsed"] if x != "KHR_materials_emissive_strength"
                ]
                if not g["extensionsUsed"]:
                    del g["extensionsUsed"]
        json_bytes = json.dumps(g, separators=(",", ":")).encode("utf-8")
        while len(json_bytes) % 4 != 0:
            json_bytes += b" "
        total_len = 12 + 8 + len(json_bytes) + 8 + len(bin_buf)
        with glb_path.open("wb") as f:
            f.write(struct.pack("<4sII", b"glTF", 2, total_len))
            f.write(struct.pack("<I4s", len(json_bytes), b"JSON"))
            f.write(json_bytes)
            f.write(struct.pack("<I4s", len(bin_buf), b"BIN\x00"))
            f.write(bin_buf)


def _add_ramp_deck_material(cache: EbonHawkMaterialCache) -> None:
    """Weathered 3951 BBY grated steel boarding-ramp treadplate (full BC + MR/ORM + NM) plus
    non-flat brushed Corellian antique-bronze micro-relief normal override for pr_ebon_exterior."""
    s2 = 512
    ry, rx = np.mgrid[0:s2, 0:s2].astype(np.float32) / s2
    grime = fbm(s2, s2, seed=911, octaves=5)
    wear = brushed_noise(s2, s2, seed=917, horiz=False)

    # Raised non-slip corrugated boarding-ramp tread bars + lateral deck seams + rivets
    tread = 0.5 + 0.5 * np.sin(ry * math.pi * 44.0)
    tread_sharp = np.clip((tread - 0.35) * 2.2, 0.0, 1.0)
    seam_x = ((np.abs(rx - 0.10) < 0.008) | (np.abs(rx - 0.90) < 0.008) | (np.abs(rx - 0.50) < 0.005)).astype(np.float32)
    seam_y = (np.abs((ry * 6.0) % 1.0 - 0.5) > 0.486).astype(np.float32)
    seams = np.maximum(seam_x, seam_y)
    # Foot-traffic center scuff polish & oil grime along ramp edges
    center_wear = np.exp(-(((rx - 0.5) / 0.24) ** 2)) * (0.45 + 0.55 * wear)
    edge_stripe = ((rx < 0.09) | (rx > 0.91)).astype(np.float32)
    chev = ((np.sin((ry * 22.0 + np.abs(rx - 0.5) * 10.0) * math.pi) > 0.0).astype(np.float32)) * edge_stripe
    chip = np.clip((grime - 0.60) * 3.8, 0.0, 1.0) * chev

    ralb = np.zeros((s2, s2, 4), dtype=np.uint8)
    base_g = 0.18 + 0.09 * tread_sharp + 0.07 * center_wear - 0.08 * seams - 0.05 * grime
    chev_eff = chev * (1.0 - 0.65 * chip)
    ralb[:, :, 0] = np.clip((base_g * (1.0 - chev_eff) + 0.60 * chev_eff) * 255, 14, 192).astype(np.uint8)
    ralb[:, :, 1] = np.clip((base_g * (1.0 - chev_eff) + 0.43 * chev_eff) * 255, 14, 174).astype(np.uint8)
    ralb[:, :, 2] = np.clip((base_g * 1.06 * (1.0 - chev_eff) + 0.13 * chev_eff) * 255, 16, 174).astype(np.uint8)
    ralb[:, :, 3] = 255

    # Full ORM: R=AO (recessed seams & tread grooves), G=Roughness (polished treads vs matte painted chevrons/grime), B=Metallic
    r_ao = np.clip(0.95 - 0.42 * seams - 0.22 * (1.0 - tread_sharp) - 0.12 * grime, 0.36, 1.0)
    r_rough = np.clip(0.62 - 0.20 * center_wear - 0.14 * tread_sharp + 0.18 * chev_eff + 0.16 * grime, 0.24, 0.88)
    r_metal = np.clip(0.76 * (1.0 - 0.68 * chev_eff) + 0.12 * center_wear - 0.20 * grime, 0.14, 0.92)
    rorm = np.stack([r_ao, r_rough, r_metal], axis=-1).astype(np.float32)

    rh = np.clip(0.48 + 0.30 * tread_sharp + 0.08 * wear - 0.42 * seams - 0.06 * grime, 0.02, 0.98)
    rnrm = height_to_normal(rh, strength=6.5)

    cache._specs["eh_ramp_deck"] = dict(albedo=ralb, normal=rnrm, orm=rorm)

    # Upgrade `eh_bronze_trim` normal map locally (without touching Track 16A's build_ebon_hawk_props.py!)
    # so brushed antique Corellian bronze trim has crisp non-flat hammered/brushed micro-relief!
    if "eh_bronze_trim" in cache._specs:
        b_br = brushed_noise(s2, s2, seed=941, horiz=True)
        b_gr = fbm(s2, s2, seed=947, octaves=5)
        b_seam = (np.abs((ry * 4.0) % 1.0 - 0.5) > 0.485).astype(np.float32)
        b_h = np.clip(0.52 + 0.22 * b_br + 0.14 * b_gr - 0.36 * b_seam, 0.02, 0.98)
        spec_br = dict(cache._specs["eh_bronze_trim"])
        spec_br["normal"] = height_to_normal(b_h, strength=8.5)
        cache._specs["eh_bronze_trim"] = spec_br


def _add_positive_wedge_lip(
    bm: bmesh.types.BMesh,
    cx: float,
    y_back: float,
    y_front: float,
    width: float,
    h_back: float,
    h_front: float = 0.025,
) -> None:
    """
    Outward-wound beveled ramp entry toe wedge bridging the flat threshold (y_back, z=h_back)
    down to the landing pad (y_front, z=0..h_front). Strictly asserts positive signed volume
    so ZERO inside-out / red NORMALS faces can ever be emitted.
    """
    sub = bmesh.new()
    hw = width * 0.5
    v0 = sub.verts.new(Vector((cx - hw, y_back, 0.0)))
    v1 = sub.verts.new(Vector((cx + hw, y_back, 0.0)))
    v2 = sub.verts.new(Vector((cx + hw, y_front, 0.0)))
    v3 = sub.verts.new(Vector((cx - hw, y_front, 0.0)))
    v4 = sub.verts.new(Vector((cx - hw, y_back, h_back)))
    v5 = sub.verts.new(Vector((cx + hw, y_back, h_back)))
    v6 = sub.verts.new(Vector((cx + hw, y_front, h_front)))
    v7 = sub.verts.new(Vector((cx - hw, y_front, h_front)))
    # Explicit outward CCW winding
    sub.faces.new((v0, v3, v2, v1))  # bottom (-Z)
    sub.faces.new((v4, v5, v6, v7))  # sloped top (+Z/+Y)
    sub.faces.new((v0, v1, v5, v4))  # back (-Y, tucked into threshold)
    sub.faces.new((v2, v3, v7, v6))  # front toe (+Y)
    sub.faces.new((v1, v2, v6, v5))  # stbd (+X)
    sub.faces.new((v3, v0, v4, v7))  # port (-X)
    sub.normal_update()
    if sub.calc_volume(signed=True) < 0.0:
        bmesh.ops.reverse_faces(sub, faces=sub.faces)
        sub.normal_update()
    bmesh.ops.bevel(sub, geom=list(sub.edges), offset=0.008, segments=1, affect="EDGES")
    sub.normal_update()
    if sub.calc_volume(signed=True) < 0.0:
        bmesh.ops.reverse_faces(sub, faces=sub.faces)
        sub.normal_update()
    vol = sub.calc_volume(signed=True)
    assert vol > 0.0, f"ramp entry lip signed volume must be positive, got {vol}"
    # Verify top sloped face points strictly upward (+Z)
    top_fs = [f for f in sub.faces if f.calc_center_median().z > 0.5 * (h_back + h_front)]
    assert top_fs and all(f.normal.z > 0.3 for f in top_fs), "ramp entry lip top normal inverted!"
    auto_box_uv(sub, scale=0.45)
    _merge_sub(bm, sub, recalc=False)


def _add_oleo_column_with_scissor(
    bms: dict[str, bmesh.types.BMesh],
    tree: BVHTree,
    col_x: float,
    col_y: float,
    scissor_dir_y: float,
    default_bot: float,
) -> tuple[float, float]:
    """
    Single hydraulic oleo column ray-cast directly at (col_x, col_y) across the full collar
    radius into the real local hull underside, complete with sleek flush hull socket collar
    and welded V-scissor torque link. Returns (z_joint, z_bot_min).
    """
    collar_r = 0.27
    z_bot_min, z_bot_max, z_embed = _column_belly_limits(tree, col_x, col_y, collar_r + 0.02, default_bot)
    z_base = 0.24
    z_joint = z_base + (z_bot_min - z_base) * 0.56

    # Lower outer hydraulic housing (gunmetal) + upper chrome piston (steel)
    add_tube_between(bms["gunmetal"], (col_x, col_y, z_base), (col_x, col_y, z_joint), 0.24, segs=18, r1=0.22)
    add_tube_between(bms["steel"], (col_x, col_y, z_joint - 0.12), (col_x, col_y, z_embed), 0.17, segs=18, r1=0.17)
    add_torus_ring(bms["bronze"], (col_x, col_y, z_joint), 0.25, 0.042, major_segs=18, minor_segs=8)

    # Sleek circular gear-well socket collar burying completely above z_bot_max into solid hull
    add_tube_between(
        bms["gunmetal"],
        (col_x, col_y, z_bot_min - 0.08),
        (col_x, col_y, z_embed),
        collar_r - 0.01,
        segs=18,
        r1=collar_r,
    )

    # Welded hinged V-scissor torque link attached directly onto THIS column's walls!
    z_lo = max(z_base + 0.24, z_joint - 0.44)
    z_hi = min(z_bot_min - 0.16, z_joint + 0.44)
    knee_y = col_y + scissor_dir_y * 0.44
    # Lower arm: anchored inside outer housing wall (r=0.16 < 0.23) -> knee
    add_tube_between(bms["steel"], (col_x, col_y + scissor_dir_y * 0.16, z_lo), (col_x, knee_y, z_joint), 0.040, segs=10)
    # Upper arm: knee -> anchored inside inner chrome piston wall (r=0.11 < 0.17)
    add_tube_between(bms["steel"], (col_x, knee_y, z_joint), (col_x, col_y + scissor_dir_y * 0.11, z_hi), 0.040, segs=10)
    # Horizontal knee pivot pin joining both arms
    add_tube_between(bms["bronze"], (col_x - 0.085, knee_y, z_joint), (col_x + 0.085, knee_y, z_joint), 0.050, segs=10)
    return z_joint, z_bot_max


def _add_landing_gear(
    bms: dict[str, bmesh.types.BMesh],
    tree: BVHTree,
    name: str,
    cx: float,
    cy: float,
    skid_w: float,
    skid_l: float,
) -> None:
    """Weathered gunmetal landing gear with exact per-strut belly ray-casts and zero floating parts."""
    # Armored ground skid pad resting strictly at Z=0.00..0.22
    add_beveled_box(bms["gunmetal"], (cx, cy, 0.11), (skid_w, skid_l, 0.22), bevel=0.045)
    add_beveled_box(bms["steel"], (cx, cy, 0.24), (skid_w * 0.86, skid_l * 0.88, 0.08), bevel=0.025)
    for dy in (-skid_l * 0.44, skid_l * 0.44):
        add_beveled_box(bms["steel"], (cx, cy + dy, 0.13), (skid_w * 0.92, 0.26, 0.20), bevel=0.04)

    is_fwd = skid_l > skid_w * 1.3
    if is_fwd:
        sx = 1.0 if cx > 0.0 else -1.0
        # Shift columns 26 cm inboard on the 1.06 m skid so the full collar ring sits cleanly
        # under the flat solid mandible belly (well clear of the tapered outer chine/gap).
        col_x = cx - sx * 0.26
        col_off = skid_l * 0.24
        joints: list[tuple[float, float]] = []
        for s in (-1.0, 1.0):
            py = cy + s * col_off
            zj, zb = _add_oleo_column_with_scissor(bms, tree, col_x, py, -s, default_bot=3.20)
            joints.append((py, zj))
            print(f"  [gear] {name:9s} col({col_x:+.2f},{py:+.2f}) belly_z={zb:+.2f}")
            # Welded longitudinal A-frame brace from skid deck center -> column mid-housing
            add_tube_between(bms["gunmetal"], (col_x, cy, 0.26), (col_x, py, zj - 0.14), 0.075, segs=10)
            # Inward hydraulic drag brace into thick 3.0 m inner belly (never outward into air!)
            inw_x = col_x - sx * 0.72
            inw_bot, _inw_max, inw_emb = _column_belly_limits(tree, inw_x, py, 0.10, default_bot=3.15)
            add_tube_between(bms["gunmetal"], (col_x, py, 0.44), (inw_x, py, inw_emb), 0.075, segs=10)
            add_tube_between(bms["steel"], (inw_x, py, inw_bot - 0.06), (inw_x, py, inw_emb + 0.02), 0.14, segs=12)
        # Longitudinal tie beam welded between both columns just below their seal rings
        z_tie = min(joints[0][1], joints[1][1]) - 0.24
        add_tube_between(bms["gunmetal"], (col_x, joints[0][0], z_tie), (col_x, joints[1][0], z_tie), 0.075, segs=10)
    else:
        # Aft center landing gear: twin side-by-side heavy oleo columns under the flat 2.72 m belly
        col_dx = 0.50
        joints_x: list[tuple[float, float]] = []
        for s in (-1.0, 1.0):
            px = cx + s * col_dx
            zj, zb = _add_oleo_column_with_scissor(bms, tree, px, cy, 1.0, default_bot=2.72)
            joints_x.append((px, zj))
            print(f"  [gear] {name:9s} col({px:+.2f},{cy:+.2f}) belly_z={zb:+.2f}")
            # Symmetrical lateral drag braces into the flat 4.7 m thick aft belly
            bx = px + s * 0.62
            b_bot, _b_max, b_emb = _column_belly_limits(tree, bx, cy, 0.10, default_bot=2.72)
            add_tube_between(bms["gunmetal"], (px, cy, 0.44), (bx, cy, b_emb), 0.075, segs=10)
            add_tube_between(bms["steel"], (bx, cy, b_bot - 0.06), (bx, cy, b_emb + 0.02), 0.14, segs=12)
        # Cross tie beam welded between the twin aft columns
        z_tie = min(joints_x[0][1], joints_x[1][1]) - 0.24
        add_tube_between(bms["gunmetal"], (joints_x[0][0], cy, z_tie), (joints_x[1][0], cy, z_tie), 0.08, segs=10)


def _add_collinear_ramp_ram(
    bms: dict[str, bmesh.types.BMesh],
    p0: Vector,
    p1: Vector,
    wall_x: float,
    curb_x: float,
) -> None:
    """
    Strictly collinear telescoping hydraulic ramp actuator along single unit vector
    `u = (p1 - p0).normalized()`, anchored via welded clevis brackets at both ends.
    """
    vec = p1 - p0
    length = vec.length
    u = vec / length
    p_barrel_end = p0 + u * (0.56 * length)
    p_rod_start = p0 + u * (0.46 * length)

    # Outer barrel (gunmetal) + collinear chrome piston rod (steel)
    add_tube_between(bms["gunmetal"], tuple(p0), tuple(p_barrel_end), 0.068, segs=12, r1=0.064)
    add_tube_between(bms["steel"], tuple(p_rod_start), tuple(p1), 0.042, segs=12, r1=0.042)

    # Gland seal collar oriented strictly perpendicular to `u`
    rot_eul = u.to_track_quat("Z", "Y").to_euler("XYZ")
    add_torus_ring(
        bms["bronze"],
        tuple(p_barrel_end),
        0.072,
        0.018,
        major_segs=14,
        minor_segs=8,
        rot_xyz=(rot_eul.x, rot_eul.y, rot_eul.z),
    )

    # Upper hull bulkhead mounting clevis (p0 <-> recessed bay side wall)
    add_tube_between(bms["steel"], (wall_x, p0.y, p0.z), (p0.x, p0.y, p0.z), 0.065, segs=10)
    add_beveled_box(bms["gunmetal"], (wall_x, p0.y, p0.z), (0.12, 0.28, 0.28), bevel=0.02)
    # Lower ramp curb exterior clevis lug (p1 <-> ramp curb outer face)
    add_tube_between(bms["steel"], (curb_x, p1.y, p1.z), (p1.x, p1.y, p1.z), 0.055, segs=10)
    add_beveled_box(bms["gunmetal"], (curb_x, p1.y, p1.z), (0.10, 0.24, 0.20), bevel=0.02)


def build_landing_kit(
    cache: EbonHawkMaterialCache,
    tree: BVHTree,
    hatch_amber_mat: bpy.types.Material,
) -> list[bpy.types.Object]:
    """Landing gear + walkmesh-exact boarding ramp + carved boarding bay vestibule & doorway."""
    _add_ramp_deck_material(cache)
    bms = {k: bmesh.new() for k in ("steel", "gunmetal", "bronze", "ramp", "amber")}

    # --- 1. Landing gear (per-strut ray-cast against carved hull) ---
    for name, cx, cy, w, l in GEAR:
        _add_landing_gear(bms, tree, name, cx, cy, w, l)

    # --- 2. Boarding ramp (exact walkmesh) ---
    rx_c = 0.5 * (RAMP_X0 + RAMP_X1)
    rw = RAMP_X1 - RAMP_X0 - 0.01  # 2.84 m
    thresh_c = 0.5 * (RAMP_THRESH_Y0 + RAMP_THRESH_Y1)
    thresh_l = RAMP_THRESH_Y1 - RAMP_THRESH_Y0
    add_beveled_box(bms["ramp"], (rx_c, thresh_c, 0.085), (rw, thresh_l, 0.17), bevel=0.03)
    # Outward-wound beveled ramp entry toe lip (replaces inverted add_tapered_box!)
    _add_positive_wedge_lip(bms["steel"], rx_c, RAMP_THRESH_Y1 - 0.02, RAMP_THRESH_Y1 + 0.18, rw, 0.165, 0.025)

    dy = RAMP_FOOT_Y - RAMP_TOP_Y
    dz = RAMP_TOP_Z - RAMP_FOOT_Z
    slope_len = math.hypot(dy, dz) + 0.10
    ang = math.atan2(dz, dy)
    nrm_y, nrm_z = math.sin(ang), math.cos(ang)
    mid_y = 0.5 * (RAMP_FOOT_Y + RAMP_TOP_Y) - 0.10 * nrm_y
    mid_z = 0.5 * (RAMP_FOOT_Z + RAMP_TOP_Z) - 0.10 * nrm_z
    add_beveled_box(bms["ramp"], (rx_c, mid_y, mid_z), (rw, slope_len, 0.20), rot_xyz=(-ang, 0.0, 0.0), bevel=0.025)

    # Low-profile armored curbs (0.14 m wide) leaving exterior channel for collinear rams
    curb_w = 0.14
    for s_edge in (-1.0, 1.0):
        ex = rx_c + s_edge * (rw * 0.5 + curb_w * 0.5)
        add_beveled_box(bms["gunmetal"], (ex, mid_y, mid_z + 0.08), (curb_w, slope_len + 0.06, 0.34), rot_xyz=(-ang, 0.0, 0.0), bevel=0.025)
        add_beveled_box(bms["gunmetal"], (ex, thresh_c, 0.14), (curb_w, thresh_l, 0.26), bevel=0.025)
        add_beveled_box(bms["amber"], (ex, RAMP_FOOT_Y + 0.02, 0.32), (0.10, 0.16, 0.08), bevel=0.015)

    # --- 3. Weathered Carved Boarding Bay Liner, Airlock Vestibule & Doorway (Z_clear = 2.23 m!) ---
    bay_len = BAY_Y1 - BAY_Y0
    bay_yc = 0.5 * (BAY_Y0 + BAY_Y1)
    # Recessed bay ceiling panel tucked cleanly at top of Boolean cavity (Z=4.68..4.78)
    add_beveled_box(bms["gunmetal"], (rx_c, bay_yc, BAY_Z1 - 0.03), (BAY_X1 - BAY_X0 + 0.06, bay_len + 0.04, 0.14), bevel=0.02)
    for rib_y in (4.54, 5.45, 6.35):
        add_beveled_box(bms["steel"], (rx_c, rib_y, BAY_Z1 - 0.11), (BAY_X1 - BAY_X0 - 0.16, 0.16, 0.08), bevel=0.015)

    # Recessed bay side bulkhead liner walls + vertical structural ribs
    # Kept strictly INSIDE the carved hull cavity (Z=3.14..4.76) so nothing dangles below belly!
    wall_t = 0.12
    wall_bot = 3.14
    wall_top = BAY_Z1 + 0.01
    for s_edge in (-1.0, 1.0):
        wx = (BAY_X1 - wall_t * 0.5) if s_edge > 0 else (BAY_X0 + wall_t * 0.5)
        add_beveled_box(
            bms["gunmetal"],
            (wx, bay_yc, 0.5 * (wall_bot + wall_top)),
            (wall_t, bay_len + 0.04, wall_top - wall_bot),
            bevel=0.02,
        )
        for rib_y in (4.54, 5.45, 6.35):
            rx_in = wx - s_edge * 0.07
            add_beveled_box(
                bms["steel"],
                (rx_in, rib_y, 0.5 * (wall_bot + 0.06 + wall_top - 0.08)),
                (0.07, 0.15, (wall_top - 0.08) - (wall_bot + 0.06)),
                bevel=0.015,
            )

    # Boarding airlock doorway frame at Y=4.44 (clear opening X=[3.88,6.77], Z=[2.27,4.50] -> 2.23 m headroom!)
    lintel_bot = 4.50
    lintel_top = BAY_Z1 - 0.01
    door_y = RAMP_TOP_Y - 0.10  # 4.44
    for s_edge in (-1.0, 1.0):
        jx = rx_c + s_edge * (rw * 0.5 + 0.14)
        add_beveled_box(bms["gunmetal"], (jx, door_y, 0.5 * (RAMP_TOP_Z + lintel_top)), (0.26, 0.34, lintel_top - RAMP_TOP_Z + 0.24), bevel=0.03)
        # Eye-level amber doorway jamb guide beacons (clearly visible from hangar walk-up!)
        add_beveled_box(bms["amber"], (jx - s_edge * 0.04, door_y + 0.19, RAMP_TOP_Z + 1.05), (0.07, 0.05, 0.56), bevel=0.012)
        # Vestibule inner side enclosure strictly behind the doorway (Y=3.74..4.44, Z=2.20..3.25)
        wx_v = (BAY_X1 - wall_t * 0.5) if s_edge > 0 else (BAY_X0 + wall_t * 0.5)
        add_beveled_box(bms["gunmetal"], (wx_v, 0.5 * (BAY_Y0 + 0.04 + door_y), 2.74), (wall_t, door_y - BAY_Y0, 1.08), bevel=0.02)
    # Doorway lintel header spanning jamb-to-jamb
    add_beveled_box(bms["gunmetal"], (rx_c, door_y, 0.5 * (lintel_bot + lintel_top)), (rw + 0.56, 0.36, lintel_top - lintel_bot), bevel=0.03)
    add_beveled_box(bms["steel"], (rx_c, door_y + 0.15, lintel_bot + 0.05), (rw + 0.24, 0.08, 0.08), bevel=0.015)
    # Visible, UNBURIED overhead amber hatch beacon proud on the front face of the doorway lintel!
    add_beveled_box(bms["amber"], (rx_c, door_y + 0.20, lintel_bot + 0.12), (rw * 0.68, 0.07, 0.09), bevel=0.015)

    # Recessed boarding vestibule deck (Y=3.74..4.54, flush with ramp top Z=2.27) + paneled hatch door at Y=3.80
    vest_y0 = BAY_Y0 + 0.06
    add_beveled_box(bms["ramp"], (rx_c, 0.5 * (vest_y0 + RAMP_TOP_Y), RAMP_TOP_Z - 0.10), (rw + 0.12, RAMP_TOP_Y - vest_y0 + 0.06, 0.20), bevel=0.02)
    hatch_h = lintel_top - RAMP_TOP_Z
    hatch_cz = RAMP_TOP_Z + 0.5 * hatch_h
    add_beveled_box(bms["gunmetal"], (rx_c, vest_y0 + 0.04, hatch_cz), (BAY_X1 - BAY_X0 - 0.16, 0.16, hatch_h), bevel=0.02)
    # Paneled double-leaf Corellian pressure hatch relief + vertical center seam + locking bars
    for s_leaf in (-1.0, 1.0):
        lx = rx_c + s_leaf * 0.68
        add_beveled_box(bms["steel"], (lx, vest_y0 + 0.14, hatch_cz), (1.22, 0.06, hatch_h - 0.34), bevel=0.02)
        add_beveled_box(bms["gunmetal"], (lx, vest_y0 + 0.18, hatch_cz + 0.28), (0.86, 0.05, 0.66), bevel=0.015)
        add_beveled_box(bms["gunmetal"], (lx, vest_y0 + 0.18, hatch_cz - 0.44), (0.86, 0.05, 0.56), bevel=0.015)
    add_beveled_box(bms["bronze"], (rx_c + 1.24, vest_y0 + 0.19, RAMP_TOP_Z + 1.20), (0.18, 0.06, 0.30), bevel=0.015)

    # --- 4. Strictly Collinear Exterior Hydraulic Ramp Actuators (outside curbs, inside bay!) ---
    ram_y1 = 5.95
    t_ram = (RAMP_FOOT_Y - ram_y1) / (RAMP_FOOT_Y - RAMP_TOP_Y)
    ram_z1 = RAMP_FOOT_Z + t_ram * (RAMP_TOP_Z - RAMP_FOOT_Z) + 0.04
    for s_edge in (-1.0, 1.0):
        curb_outer_x = rx_c + s_edge * (rw * 0.5 + curb_w)
        wall_inner_x = (BAY_X1 - wall_t) if s_edge > 0 else (BAY_X0 + wall_t)
        ex_ram = 0.5 * (curb_outer_x + wall_inner_x)  # dead-center in exterior hydraulic channel
        p0 = Vector((ex_ram, RAMP_TOP_Y + 0.02, 4.18))
        p1 = Vector((ex_ram, ram_y1, ram_z1))
        _add_collinear_ramp_ram(
            bms,
            p0,
            p1,
            wall_x=wall_inner_x + s_edge * 0.04,
            curb_x=curb_outer_x - s_edge * 0.04,
        )

    mat_map = {
        "steel": cache.get("eh_brushed_steel"),
        "gunmetal": cache.get("eh_gunmetal_frame"),
        "bronze": cache.get("eh_bronze_trim"),
        "ramp": cache.get("eh_ramp_deck"),
        "amber": hatch_amber_mat,
    }
    objs = []
    for k, bm in bms.items():
        if len(bm.verts) == 0:
            bm.free()
            continue
        bm.normal_update()
        vol = bm.calc_volume(signed=True)
        assert vol > 0.0, f"gear mesh ebon_ext_gear_{k} has non-positive signed volume {vol}"
        auto_box_uv(bm, scale=0.45 if k == "ramp" else 0.32)
        obj = make_mesh_obj(f"ebon_ext_gear_{k}", bm, mat_map[k], smooth=False)
        if obj is not None:
            objs.append(obj)
    return objs


def _verify_boarding_headroom(all_objs: list[bpy.types.Object]) -> None:
    """Asserts >= 2.15 m vertical headroom along the boarding ramp walk-up up to Y=4.54."""
    hull_and_bay = [
        o for o in all_objs if o.name in ("ebon_hawk_hull", "ebon_hawk_hull_bay", "ebon_ext_gear_gunmetal", "ebon_ext_gear_steel")
    ]
    tree = _hull_bvh(hull_and_bay)
    for y in (4.54, 5.00, 5.50, 6.00, 6.61):
        t = (RAMP_FOOT_Y - y) / (RAMP_FOOT_Y - RAMP_TOP_Y)
        z_deck = RAMP_FOOT_Z + t * (RAMP_TOP_Z - RAMP_FOOT_Z)
        for x in (4.20, 5.325, 6.45):
            hit, _n, _i, _d = tree.ray_cast(Vector((x, y, z_deck + 0.15)), Vector((0.0, 0.0, 1.0)), 10.0)
            ceil_z = hit.z if hit is not None else 9.99
            headroom = ceil_z - z_deck
            assert headroom >= 2.15, (
                f"crushed boarding headroom at ({x:.2f},{y:.2f}): deck={z_deck:.2f}, ceil={ceil_z:.2f}, gap={headroom:.2f}m"
            )
    print("  [qa] boarding ramp headroom verified >= 2.15 m across X=[4.20..6.45], Y=[4.54..6.61]")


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
        bay_obj = _carve_boarding_bay(hull, cache.get("eh_gunmetal_frame"))
        hull.append(bay_obj)
        tree = _hull_bvh(hull)
        hatch_amber_mat = _make_hatch_amber_material()
        kit = build_landing_kit(cache, tree, hatch_amber_mat)
        _clamp_scene_emissives()
        objs = hull + kit
        _verify_boarding_headroom(objs)
        bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=0.0)
        _clamp_and_verify_glb_emissives(out_path)
        sz = tuple(bmax[i] - bmin[i] for i in range(3))
        kb = out_path.stat().st_size / 1024.0
        print(
            f"  [OK] {out_path.name:28s} | {kb:6.1f} KB | "
            f"size=({sz[0]:.2f},{sz[1]:.2f},{sz[2]:.2f}) "
            f"X=[{bmin[0]:+.2f},{bmax[0]:+.2f}] Y=[{bmin[1]:+.2f},{bmax[1]:+.2f}] Z=[{bmin[2]:+.2f},{bmax[2]:+.2f}]"
        )


if __name__ == "__main__":
    main()
