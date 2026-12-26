"""
Project Redemption — Headless Blender 4.5 + AMD RX 7900 XTX HIP GPU Cycles-Baked
High-Poly ILM 3951 BBY Starship Studio (`build_hero_ships.py`)

Builds clean-room, high-poly (20k-80k tri), beveled, boolean-carved, kitbashed Star Wars
(3951 BBY) hero starships with unique Smart-UV unwraps and 2048x2048 ray-traced Cycles PBR
bakes (BaseColor + Chipped Edge-Wear + Soot, Ray-Traced Ambient Occlusion, Roughness/Metallic,
and Cycles `ShaderNodeBevel` + Panel-Seam Tangent-Space Normal Maps), exporting ready-to-render
binary `.glb` files straight into `assets/space_ships/`.

Coordinate convention (100% aligned with `space_combat.rs` via glTF `export_yup=True`):
  Blender +X = Starboard (Right)  -> glTF +X -> Engine +X
  Blender +Y = Forward (Nose)     -> glTF -Z -> Engine -Z
  Blender +Z = Dorsal (Up)        -> glTF +Y -> Engine +Y

Usage:
  blender --background --python build_hero_ships.py -- --out <dir> [--ships ebon_hawk,s100_stinger,...] [--res 2048]
"""

import argparse
import math
import os
import random
import sys
import time

import bmesh
import bpy
from mathutils import Euler, Matrix, Vector


# ================================================================================================
# 1. SCENE, CYCLES HIP GPU & MESH HELPER PRIMITIVES
# ================================================================================================

def reset_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    prefs = bpy.context.preferences.addons["cycles"].preferences
    device_ok = False
    for backend in ("HIP", "OPTIX", "CUDA", "METAL"):
        try:
            prefs.compute_device_type = backend
            prefs.get_devices()
            gpu_devs = [d for d in prefs.devices if d.type == backend]
            if gpu_devs:
                for d in prefs.devices:
                    # Prefer discrete RX 7900 XTX over integrated GPU when present
                    if d.type == backend and ("7900" in d.name or len(gpu_devs) == 1):
                        d.use = True
                    elif d.type == backend:
                        d.use = False
                    else:
                        d.use = False
                if not any(d.use for d in prefs.devices):
                    gpu_devs[0].use = True
                scene.cycles.device = "GPU"
                device_ok = True
                break
        except Exception:
            pass
    if not device_ok:
        scene.cycles.device = "CPU"
    scene.cycles.samples = 16
    scene.cycles.use_adaptive_sampling = False
    scene.cycles.use_denoising = False
    scene.cycles.max_bounces = 2
    scene.cycles.diffuse_bounces = 1
    scene.cycles.glossy_bounces = 0
    scene.render.bake.margin = 6
    scene.render.bake.margin_type = "EXTEND"
    scene.render.bake.use_clear = True
    scene.render.bake.use_selected_to_active = False


def make_obj(name, bm, mat=None, smooth=True, bevel_w=0.0, bevel_seg=2, subsurf=0):
    mesh = bpy.data.meshes.new(name)
    bm.normal_update()
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    if mat is not None:
        obj.data.materials.append(mat)
    if smooth:
        for p in mesh.polygons:
            p.use_smooth = True
    if bevel_w > 0.0:
        mod = obj.modifiers.new("Bevel", "BEVEL")
        mod.width = bevel_w
        mod.segments = bevel_seg
        mod.limit_method = "ANGLE"
        mod.angle_limit = math.radians(32.0)
        mod.harden_normals = False
    if subsurf > 0:
        mod = obj.modifiers.new("Subsurf", "SUBSURF")
        mod.levels = subsurf
        mod.render_levels = subsurf
    return obj


def apply_all_modifiers(obj):
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    for m in list(obj.modifiers):
        try:
            bpy.ops.object.modifier_apply(modifier=m.name)
        except Exception:
            pass
    # Clean degenerate geometry after booleans/bevels
    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=0.0005)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(obj.data)
    bm.free()
    obj.data.update()


def boolean_cut(target_obj, cutter_obj):
    apply_all_modifiers(cutter_obj)
    mod = target_obj.modifiers.new("BoolCut", "BOOLEAN")
    mod.operation = "DIFFERENCE"
    mod.solver = "FAST"
    mod.object = cutter_obj
    bpy.context.view_layer.objects.active = target_obj
    bpy.ops.object.select_all(action="DESELECT")
    target_obj.select_set(True)
    try:
        bpy.ops.object.modifier_apply(modifier=mod.name)
    except Exception:
        # Fallback to EXACT solver if FAST encounters coplanar faces
        target_obj.modifiers.remove(mod)
        mod2 = target_obj.modifiers.new("BoolCutExact", "BOOLEAN")
        mod2.operation = "DIFFERENCE"
        mod2.solver = "EXACT"
        mod2.object = cutter_obj
        try:
            bpy.ops.object.modifier_apply(modifier=mod2.name)
        except Exception:
            target_obj.modifiers.remove(mod2)
    bpy.data.objects.remove(cutter_obj, do_unlink=True)


def set_sharp_auto_smooth(obj, angle_deg=38.0):
    """Apply clean per-face smoothing with sharp edge splits above angle_deg (Blender 4.5 compatible)."""
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    mod = obj.modifiers.new("EdgeSplit", "EDGE_SPLIT")
    mod.split_angle = math.radians(angle_deg)
    mod.use_edge_angle = True
    mod.use_edge_sharp = True
    try:
        bpy.ops.object.modifier_apply(modifier=mod.name)
    except Exception:
        pass


def bm_box(center, half_size, rot=(0.0, 0.0, 0.0)):
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=2.0)
    m = Matrix.Translation(center) @ Euler(rot, "XYZ").to_matrix().to_4x4() @ Matrix.Diagonal((*half_size, 1.0))
    bmesh.ops.transform(bm, matrix=m, verts=bm.verts)
    return bm


def bm_cylinder_between(p0, p1, r0, r1, segs=16, cap=True):
    p0 = Vector(p0)
    p1 = Vector(p1)
    v = p1 - p0
    length = v.length
    if length < 1e-5:
        return bmesh.new()
    bm = bmesh.new()
    bmesh.ops.create_cone(
        bm,
        cap_ends=cap,
        cap_tris=False,
        segments=segs,
        radius1=r0,
        radius2=r1,
        depth=length,
    )
    z_axis = Vector((0.0, 0.0, 1.0))
    quat = z_axis.rotation_difference(v.normalized())
    mid = (p0 + p1) * 0.5
    m = Matrix.Translation(mid) @ quat.to_matrix().to_4x4()
    bmesh.ops.transform(bm, matrix=m, verts=bm.verts)
    return bm


def bm_ellipsoid(center, radii, u_segs=28, v_segs=14, half_top=False):
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=u_segs, v_segments=v_segs, radius=1.0)
    if half_top:
        del_verts = [v for v in bm.verts if v.co.z < -0.08]
        bmesh.ops.delete(bm, geom=del_verts, context="VERTS")
    m = Matrix.Translation(center) @ Matrix.Diagonal((*radii, 1.0))
    bmesh.ops.transform(bm, matrix=m, verts=bm.verts)
    return bm


def bm_loft_rings(rings, cap_start=True, cap_end=True):
    """Lofts a sequence of 3D vertex loops [(x,y,z), ...] with identical ring length."""
    bm = bmesh.new()
    n = len(rings[0])
    v_rings = []
    for ring in rings:
        v_rings.append([bm.verts.new(Vector(p)) for p in ring])
    bm.verts.ensure_lookup_table()
    for s in range(len(v_rings) - 1):
        r0 = v_rings[s]
        r1 = v_rings[s + 1]
        for i in range(n):
            j = (i + 1) % n
            bm.faces.new((r0[i], r0[j], r1[j], r1[i]))
    if cap_start:
        bm.faces.new(list(reversed(v_rings[0])))
    if cap_end:
        bm.faces.new(v_rings[-1])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return bm


def ring_xz_at_y(cx, cz, y, hw, top_h, bot_h, top_frac=0.68, bot_frac=0.72):
    """Sharp chamfered Star Wars armor cross-section in Blender (+X right, +Y forward, +Z up)."""
    tw = hw * top_frac
    bw = hw * bot_frac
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


def ring_ellipse_at_y(cx, cz, y, rx, rz, segs=32, power=2.0):
    p = 2.0 / max(power, 1.2)
    pts = []
    for i in range(segs):
        a = 2.0 * math.pi * i / segs
        ca, sa = math.cos(a), math.sin(a)
        x = cx + math.copysign(abs(ca) ** p, ca) * rx
        z = cz + math.copysign(abs(sa) ** p, sa) * rz
        pts.append((x, y, z))
    return pts


def bm_airfoil_wing(root_c, root_chord, root_thick, tip_c, tip_chord, tip_thick, up_dir=(0, 0, 1)):
    """Cambered beveled aerospace airfoil wing (+Y forward, +Z up)."""
    up = Vector(up_dir).normalized()
    rc = Vector(root_c)
    tc = Vector(tip_c)

    def prof(center, chord, thick):
        hc = chord * 0.5
        ht = thick * 0.5
        return [
            center + Vector((0, hc, 0)),                     # Leading edge (+Y)
            center + Vector((0, hc * 0.52, 0)) + up * (ht * 0.86),
            center + Vector((0, hc * 0.05, 0)) + up * ht,
            center + Vector((0, -hc * 0.56, 0)) + up * (ht * 0.72),
            center + Vector((0, -hc, 0)),                    # Trailing edge (-Y)
            center + Vector((0, -hc * 0.56, 0)) - up * (ht * 0.62),
            center + Vector((0, hc * 0.05, 0)) - up * (ht * 0.86),
            center + Vector((0, hc * 0.52, 0)) - up * (ht * 0.74),
        ]

    return bm_loft_rings([prof(rc, root_chord, root_thick), prof(tc, tip_chord, tip_thick)], True, True)


# ================================================================================================
# 2. PROCEDURAL ILM CYCLES SHADER GRAPH + 2048x2048 RX 7900 XTX HIP GPU PBR BAKER
# ================================================================================================

def srgb_to_lin(rgb):
    """Converts artist sRGB (0..1) tuples into Cycles linear RGB so baked sRGB textures match exact cinema tones!"""
    return tuple(pow(max(0.0, min(1.0, float(c))), 2.2) for c in rgb)


def classify_wear_profile(mat_name):
    """Classifies each 3951 BBY starship material into its canon Star Wars 'Used Universe' look-dev tier:
      - 'luxury_yacht'   : Polished luxury hulls (Hutt Minstrel Yacht, G0-T0's Vision, Ministry Shuttle)
      - 'proud_flagship' : Maintained Republic Navy flagships & strikefighters (Swiftsure, Hammerhead, Inexpugnable, Foray, Aurek)
      - 'battle_scarred' : Combat-worn Sith, Mandalorian, Ace & Cartel warships (carbon burns, chipped warpaint, beskar wear)
      - 'grimy_used'     : Filthy Outer Rim trade freighters, haulers, tankers & workhorse fighters (oil streaks, rust, heavy soot!)
    """
    n = mat_name or ""
    if n.startswith(("HY_", "Vis_", "Min_")):
        return "luxury_yacht"
    if n.startswith(("RepBB_", "Inex_", "HH_", "Foray_", "Aurek_")):
        return "proud_flagship"
    if n.startswith(("Sith_", "Int_", "Cent_", "Herald_", "Mando_", "Bas_", "Jeh_", "Kand_", "Chela_", "HC_")):
        return "battle_scarred"
    return "grimy_used"


def make_ilm_bake_material(
    name,
    base_rgb,
    alt_rgb,
    chip_metal_rgb=(0.56, 0.59, 0.64),
    base_rough=0.38,
    base_metal=0.22,
    bevel_rad=0.025,
    ao_dist=1.4,
    soot_strength=0.35,
    panel_scale=1.8,
    is_greeble=False,
    paint_chip_amt=0.32,
    wear_profile=None,
):
    """
    Feature-film ILM Star Wars 'Used Universe' Cycles procedural material (Pass 9) that bakes:
      - Exact sRGB -> Linear calibrated cinema armor tones
      - Orthogonal 2-scale Star Wars aerospace armor hull plates (`ShaderNodeTexBrick`)
      - Class-authentic weathering profiles ('grimy_used', 'battle_scarred', 'proud_flagship', 'luxury_yacht'):
          * Deep dark-oil/charcoal crevice grime wash driven by ray-traced `ShaderNodeAmbientOcclusion` (16 samples!)
          * Heavy fore-to-aft directional oil & exhaust carbon streaking along the slipstream (-Y axis)
          * Warm hydraulic-fluid / oxide rust patches pooling in worn trade-vessel hull joints
          * Blaster-scorch & micro-pitted bare-steel paint chipping on edges and exposed armor
          * High-contrast matte-soot vs glinting bare-metal roughness breakup
          * Cycles `ShaderNodeBevel` + panel seams + micro-pitted steel surface bump -> Tangent Normal!
    """
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    profile = wear_profile or classify_wear_profile(name)
    if profile == "luxury_yacht":
        eff_soot = 0.10 if not is_greeble else 0.24
        crevice_wash = 0.18 if not is_greeble else 0.42
        rust_amt = 0.0
        scorch_amt = 0.0
        eff_chip = 0.0 if is_greeble else 0.06
        rough_bias = -0.16 if not is_greeble else -0.04
        micro_bump_str = 0.06
        seam_bump_str = 0.22 if not is_greeble else 0.36
    elif profile == "proud_flagship":
        eff_soot = max(soot_strength, 0.36)
        crevice_wash = 0.46 if not is_greeble else 0.64
        rust_amt = 0.05 if not is_greeble else 0.10
        scorch_amt = 0.14 if not is_greeble else 0.22
        eff_chip = 0.0 if is_greeble else min(0.24, paint_chip_amt * 0.72)
        rough_bias = 0.02
        micro_bump_str = 0.12
        seam_bump_str = 0.34 if not is_greeble else 0.46
    elif profile == "battle_scarred":
        eff_soot = max(soot_strength, 0.68)
        crevice_wash = 0.74 if not is_greeble else 0.82
        rust_amt = 0.20 if not is_greeble else 0.26
        scorch_amt = 0.42 if not is_greeble else 0.46
        eff_chip = 0.0 if is_greeble else max(0.46, paint_chip_amt * 1.45)
        rough_bias = 0.09
        micro_bump_str = 0.22
        seam_bump_str = 0.42 if not is_greeble else 0.52
    else:  # 'grimy_used' — filthy Outer Rim trade freighters, haulers, tankers & workhorses!
        eff_soot = max(soot_strength, 0.84)
        crevice_wash = 0.88 if not is_greeble else 0.90
        rust_amt = 0.44 if not is_greeble else 0.38
        scorch_amt = 0.48 if not is_greeble else 0.48
        eff_chip = 0.0 if is_greeble else max(0.56, paint_chip_amt * 1.75)
        rough_bias = 0.16
        micro_bump_str = 0.28
        seam_bump_str = 0.48 if not is_greeble else 0.56

    base_lin = srgb_to_lin(base_rgb)
    alt_lin = srgb_to_lin(alt_rgb)
    chip_lin = srgb_to_lin(chip_metal_rgb)

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    tex_coord = nt.nodes.new("ShaderNodeTexCoord")
    geom = nt.nodes.new("ShaderNodeNewGeometry")

    # 1. Ray-Traced Cycles Ambient Occlusion (16 samples — drives both ORM occlusion AND dark oil crevice grime!)
    ao = nt.nodes.new("ShaderNodeAmbientOcclusion")
    ao.name = "ILM_AO"
    ao.samples = 16
    ao.inputs["Distance"].default_value = ao_dist * (1.35 if profile in ("grimy_used", "battle_scarred") else 1.0)

    # 2. Convex Edge Paint Chipping + Scattered Plate Scratch/Pitting Wear -> Exposes Bare Glinting Steel!
    noise_wear = nt.nodes.new("ShaderNodeTexNoise")
    noise_wear.inputs["Scale"].default_value = panel_scale * 5.8
    noise_wear.inputs["Detail"].default_value = 8.0
    noise_wear.inputs["Roughness"].default_value = 0.64
    nt.links.new(tex_coord.outputs["Object"], noise_wear.inputs["Vector"])

    pt_range = nt.nodes.new("ShaderNodeMapRange")
    pt_range.clamp = True
    pt_range.inputs["From Min"].default_value = 0.514
    pt_range.inputs["From Max"].default_value = 0.562
    pt_range.inputs["To Min"].default_value = 0.0
    pt_range.inputs["To Max"].default_value = min(0.68, eff_chip * 0.82)
    nt.links.new(geom.outputs["Pointiness"], pt_range.inputs["Value"])

    wear_edge = nt.nodes.new("ShaderNodeMath")
    wear_edge.operation = "MULTIPLY"
    wear_edge.use_clamp = True
    nt.links.new(pt_range.outputs["Result"], wear_edge.inputs[0])
    nt.links.new(noise_wear.outputs["Fac"], wear_edge.inputs[1])

    # Scattered plate-face paint flakes & micrometeorite chips on heavily used vessels
    noise_flake = nt.nodes.new("ShaderNodeTexNoise")
    noise_flake.inputs["Scale"].default_value = panel_scale * 9.5
    noise_flake.inputs["Detail"].default_value = 9.0
    noise_flake.inputs["Roughness"].default_value = 0.68
    nt.links.new(tex_coord.outputs["Object"], noise_flake.inputs["Vector"])

    flake_range = nt.nodes.new("ShaderNodeMapRange")
    flake_range.clamp = True
    flake_range.inputs["From Min"].default_value = 0.68
    flake_range.inputs["From Max"].default_value = 0.78
    flake_range.inputs["To Min"].default_value = 0.0
    flake_range.inputs["To Max"].default_value = eff_chip * 0.36
    nt.links.new(noise_flake.outputs["Fac"], flake_range.inputs["Value"])

    wear_mod = nt.nodes.new("ShaderNodeMath")
    wear_mod.operation = "MAXIMUM"
    wear_mod.use_clamp = True
    nt.links.new(wear_edge.outputs[0], wear_mod.inputs[0])
    nt.links.new(flake_range.outputs["Result"], wear_mod.inputs[1])

    # 3. PASS 11 — TRUE TRIPLANAR 3-AXIS ORTHOGONAL ILM STAR WARS "AZTEC" ARMOR PLATING!
    #    100% crisp 90-degree rectilinear Star Wars hull plates projected onto ALL SIX FACES
    #    (Top/Bottom XY, Port/Starboard YZ, Bow/Stern XZ) blended cleanly by Object-Space |Normal|^8!
    #    Zero cracked-mud/cobblestone Voronoi diagonals — matches the canonical Ebon Hawk (`v_ehawk`)!
    aztec_map = nt.nodes.new("ShaderNodeMapping")
    aztec_map.name = "ILM_AZTEC_MAP"
    aztec_map.inputs["Scale"].default_value = (1.0, 1.0, 1.0)
    nt.links.new(tex_coord.outputs["Object"], aztec_map.inputs["Vector"])

    # Compute sharp object-space triplanar blend weights (wx, wy, wz) from surface normal
    norm_obj = nt.nodes.new("ShaderNodeVectorTransform")
    norm_obj.vector_type = "NORMAL"
    norm_obj.convert_from = "WORLD"
    norm_obj.convert_to = "OBJECT"
    nt.links.new(geom.outputs["Normal"], norm_obj.inputs["Vector"])

    sep_n = nt.nodes.new("ShaderNodeSeparateXYZ")
    nt.links.new(norm_obj.outputs["Vector"], sep_n.inputs["Vector"])

    def _tri_weight(sock):
        ab = nt.nodes.new("ShaderNodeMath")
        ab.operation = "ABSOLUTE"
        nt.links.new(sock, ab.inputs[0])
        pw = nt.nodes.new("ShaderNodeMath")
        pw.operation = "POWER"
        pw.inputs[1].default_value = 8.0
        nt.links.new(ab.outputs[0], pw.inputs[0])
        return pw.outputs[0]

    wx_raw = _tri_weight(sep_n.outputs["X"])
    wy_raw = _tri_weight(sep_n.outputs["Y"])
    wz_raw = _tri_weight(sep_n.outputs["Z"])

    w_xy = nt.nodes.new("ShaderNodeMath")
    w_xy.operation = "ADD"
    nt.links.new(wx_raw, w_xy.inputs[0])
    nt.links.new(wy_raw, w_xy.inputs[1])

    w_sum = nt.nodes.new("ShaderNodeMath")
    w_sum.operation = "ADD"
    nt.links.new(w_xy.outputs[0], w_sum.inputs[0])
    nt.links.new(wz_raw, w_sum.inputs[1])

    w_safe = nt.nodes.new("ShaderNodeMath")
    w_safe.operation = "MAXIMUM"
    w_safe.inputs[1].default_value = 1e-5
    nt.links.new(w_sum.outputs[0], w_safe.inputs[0])

    def _norm_w(w_sock):
        dv = nt.nodes.new("ShaderNodeMath")
        dv.operation = "DIVIDE"
        nt.links.new(w_sock, dv.inputs[0])
        nt.links.new(w_safe.outputs[0], dv.inputs[1])
        return dv.outputs[0]

    wx = _norm_w(wx_raw)
    wy = _norm_w(wy_raw)
    wz = _norm_w(wz_raw)

    sep_p = nt.nodes.new("ShaderNodeSeparateXYZ")
    nt.links.new(aztec_map.outputs["Vector"], sep_p.inputs["Vector"])

    # 3 orthogonal 2D projection coordinate vectors (Blender: +X right, +Y forward, +Z up)
    #   Top/Bottom (Z-normal): (X, Y) — long fore-aft armor strakes along Y!
    #   Port/Stbd  (X-normal): (Z, Y) — long fore-aft hull strakes along Y!
    #   Bow/Stern  (Y-normal): (X, Z) — crisp horizontal bulkhead plates!
    uv_top = nt.nodes.new("ShaderNodeCombineXYZ")
    nt.links.new(sep_p.outputs["X"], uv_top.inputs["X"])
    nt.links.new(sep_p.outputs["Y"], uv_top.inputs["Y"])

    uv_side = nt.nodes.new("ShaderNodeCombineXYZ")
    nt.links.new(sep_p.outputs["Z"], uv_side.inputs["X"])
    nt.links.new(sep_p.outputs["Y"], uv_side.inputs["Y"])

    uv_front = nt.nodes.new("ShaderNodeCombineXYZ")
    nt.links.new(sep_p.outputs["X"], uv_front.inputs["X"])
    nt.links.new(sep_p.outputs["Z"], uv_front.inputs["Y"])

    if profile == "luxury_yacht":
        az_lo, az_hi = 0.92, 1.06
        m_sz_maj, m_sz_sub = 0.011, 0.008
        seam_dark = 0.72
        sub_seam_floor = 0.80
        hatch_darken = 0.96
    elif profile == "proud_flagship":
        az_lo, az_hi = 0.72, 1.16
        m_sz_maj, m_sz_sub = 0.018, 0.013
        seam_dark = 0.44
        sub_seam_floor = 0.60
        hatch_darken = 0.74
    elif profile == "battle_scarred":
        az_lo, az_hi = 0.64, 1.18
        m_sz_maj, m_sz_sub = 0.022, 0.015
        seam_dark = 0.34
        sub_seam_floor = 0.54
        hatch_darken = 0.62
    else:  # 'grimy_used'
        az_lo, az_hi = 0.60, 1.20
        m_sz_maj, m_sz_sub = 0.024, 0.016
        seam_dark = 0.30
        sub_seam_floor = 0.50
        hatch_darken = 0.56

    def _triplanar_brick_layer(prefix, base_scale, bw, rh, offset, squash, sq_freq, mortar_sz, mortar_sm):
        """Projects crisp 90-degree rectangular Star Wars armor plates onto X, Y, Z planes."""
        nodes_col = []
        nodes_fac = []
        for axis_tag, uv_node in (("X", uv_side), ("Y", uv_front), ("Z", uv_top)):
            bn = nt.nodes.new("ShaderNodeTexBrick")
            bn.name = f"{prefix}_{axis_tag}"
            bn.offset = offset
            bn.offset_frequency = 2
            bn.squash = squash
            bn.squash_frequency = sq_freq
            bn.inputs["Color1"].default_value = (0.18, 0.18, 0.18, 1.0)
            bn.inputs["Color2"].default_value = (1.00, 1.00, 1.00, 1.0)
            bn.inputs["Mortar"].default_value = (0.0, 0.0, 0.0, 1.0)
            bn.inputs["Scale"].default_value = base_scale
            bn.inputs["Mortar Size"].default_value = mortar_sz
            bn.inputs["Mortar Smooth"].default_value = mortar_sm
            bn.inputs["Bias"].default_value = 0.0
            bn.inputs["Brick Width"].default_value = bw
            bn.inputs["Row Height"].default_value = rh
            nt.links.new(uv_node.outputs["Vector"], bn.inputs["Vector"])
            bw_node = nt.nodes.new("ShaderNodeRGBToBW")
            nt.links.new(bn.outputs["Color"], bw_node.inputs["Color"])
            nodes_col.append(bw_node.outputs["Val"])
            nodes_fac.append(bn.outputs["Fac"])

        def _tri_blend(s_x, s_y, s_z):
            mx = nt.nodes.new("ShaderNodeMath")
            mx.operation = "MULTIPLY"
            nt.links.new(s_x, mx.inputs[0])
            nt.links.new(wx, mx.inputs[1])
            my = nt.nodes.new("ShaderNodeMath")
            my.operation = "MULTIPLY"
            nt.links.new(s_y, my.inputs[0])
            nt.links.new(wy, my.inputs[1])
            mz = nt.nodes.new("ShaderNodeMath")
            mz.operation = "MULTIPLY"
            nt.links.new(s_z, mz.inputs[0])
            nt.links.new(wz, mz.inputs[1])
            axy = nt.nodes.new("ShaderNodeMath")
            axy.operation = "ADD"
            nt.links.new(mx.outputs[0], axy.inputs[0])
            nt.links.new(my.outputs[0], axy.inputs[1])
            asum = nt.nodes.new("ShaderNodeMath")
            asum.operation = "ADD"
            asum.use_clamp = True
            nt.links.new(axy.outputs[0], asum.inputs[0])
            nt.links.new(mz.outputs[0], asum.inputs[1])
            return asum.outputs[0]

        plate_id = _tri_blend(nodes_col[0], nodes_col[1], nodes_col[2])
        mortar_mask = _tri_blend(nodes_fac[0], nodes_fac[1], nodes_fac[2])
        return plate_id, mortar_mask

    # Layer A: Major longitudinal ILM Star Wars armor hull plates (crisp 90° staggered rectangles!)
    maj_id, maj_mortar = _triplanar_brick_layer(
        "ILM_BRICK_MAJ",
        max(0.25, panel_scale * (1.8 if not is_greeble else 3.2)),
        bw=0.68,
        rh=1.42,
        offset=0.50,
        squash=1.45,
        sq_freq=2,
        mortar_sz=m_sz_maj,
        mortar_sm=0.22,
    )

    # Layer B: Secondary access hatches, maintenance bays & transverse deck ribbing!
    sub_id, sub_mortar = _triplanar_brick_layer(
        "ILM_BRICK_SUB",
        max(0.60, panel_scale * (4.2 if not is_greeble else 6.8)),
        bw=0.82,
        rh=0.56,
        offset=0.38,
        squash=0.72,
        sq_freq=3,
        mortar_sz=m_sz_sub,
        mortar_sm=0.28,
    )

    # Base vs Alt plate blend driven by Layer A rectangular Aztec ID
    az_base_mix = nt.nodes.new("ShaderNodeMix")
    az_base_mix.data_type = "RGBA"
    az_base_mix.inputs["A"].default_value = (*base_lin, 1.0)
    az_base_mix.inputs["B"].default_value = (*alt_lin, 1.0)
    nt.links.new(maj_id, az_base_mix.inputs["Factor"])

    # Per-plate Aztec value variation (makes adjacent bolted hull plates read distinctly like v_ehawk01!)
    az_val_a = nt.nodes.new("ShaderNodeMapRange")
    az_val_a.clamp = True
    az_val_a.inputs["From Min"].default_value = 0.0
    az_val_a.inputs["From Max"].default_value = 1.0
    az_val_a.inputs["To Min"].default_value = az_lo
    az_val_a.inputs["To Max"].default_value = az_hi
    nt.links.new(maj_id, az_val_a.inputs["Value"])

    az_val_b = nt.nodes.new("ShaderNodeMapRange")
    az_val_b.clamp = True
    az_val_b.inputs["From Min"].default_value = 0.0
    az_val_b.inputs["From Max"].default_value = 1.0
    az_val_b.inputs["To Min"].default_value = 0.88 if profile != "luxury_yacht" else 0.96
    az_val_b.inputs["To Max"].default_value = 1.08 if profile != "luxury_yacht" else 1.03
    nt.links.new(sub_id, az_val_b.inputs["Value"])

    # Selective darker gunmetal access hatches & maintenance bay doors (~16% of sub-panels!)
    hatch_map = nt.nodes.new("ShaderNodeMapRange")
    hatch_map.clamp = True
    hatch_map.inputs["From Min"].default_value = 0.24
    hatch_map.inputs["From Max"].default_value = 0.30
    hatch_map.inputs["To Min"].default_value = hatch_darken
    hatch_map.inputs["To Max"].default_value = 1.0
    nt.links.new(sub_id, hatch_map.inputs["Value"])

    az_val_ab = nt.nodes.new("ShaderNodeMath")
    az_val_ab.operation = "MULTIPLY"
    nt.links.new(az_val_a.outputs["Result"], az_val_ab.inputs[0])
    nt.links.new(az_val_b.outputs["Result"], az_val_ab.inputs[1])

    az_val_comb = nt.nodes.new("ShaderNodeMath")
    az_val_comb.operation = "MULTIPLY"
    nt.links.new(az_val_ab.outputs[0], az_val_comb.inputs[0])
    nt.links.new(hatch_map.outputs["Result"], az_val_comb.inputs[1])

    # Convert Brick mortar masks (`1 = recessed seam`, `0 = proud plate`) into clean height (`0 = seam`, `1 = plate`)
    seam_maj = nt.nodes.new("ShaderNodeMapRange")
    seam_maj.clamp = True
    seam_maj.inputs["From Min"].default_value = 0.0
    seam_maj.inputs["From Max"].default_value = 0.85
    seam_maj.inputs["To Min"].default_value = 1.0
    seam_maj.inputs["To Max"].default_value = 0.0
    nt.links.new(maj_mortar, seam_maj.inputs["Value"])

    seam_sub = nt.nodes.new("ShaderNodeMapRange")
    seam_sub.clamp = True
    seam_sub.inputs["From Min"].default_value = 0.0
    seam_sub.inputs["From Max"].default_value = 0.85
    seam_sub.inputs["To Min"].default_value = 1.0
    seam_sub.inputs["To Max"].default_value = sub_seam_floor
    nt.links.new(sub_mortar, seam_sub.inputs["Value"])

    # Combine major + sub seams into clean height map (0 = recessed seam, 1 = proud plate face)
    seam_height = nt.nodes.new("ShaderNodeMath")
    seam_height.operation = "MULTIPLY"
    nt.links.new(seam_maj.outputs["Result"], seam_height.inputs[0])
    nt.links.new(seam_sub.outputs["Result"], seam_height.inputs[1])

    # Crisp studio-miniature ink-washed panel lines (never harsh black cracked mud!)
    seam_albedo_mul = nt.nodes.new("ShaderNodeMapRange")
    seam_albedo_mul.clamp = True
    seam_albedo_mul.inputs["From Min"].default_value = 0.0
    seam_albedo_mul.inputs["From Max"].default_value = 1.0
    seam_albedo_mul.inputs["To Min"].default_value = seam_dark
    seam_albedo_mul.inputs["To Max"].default_value = 1.0
    nt.links.new(seam_height.outputs[0], seam_albedo_mul.inputs["Value"])

    plate_shade = nt.nodes.new("ShaderNodeMath")
    plate_shade.operation = "MULTIPLY"
    nt.links.new(az_val_comb.outputs[0], plate_shade.inputs[0])
    nt.links.new(seam_albedo_mul.outputs["Result"], plate_shade.inputs[1])

    plate_shade_col = nt.nodes.new("ShaderNodeCombineColor")
    nt.links.new(plate_shade.outputs[0], plate_shade_col.inputs["Red"])
    nt.links.new(plate_shade.outputs[0], plate_shade_col.inputs["Green"])
    nt.links.new(plate_shade.outputs[0], plate_shade_col.inputs["Blue"])

    plate_comb = nt.nodes.new("ShaderNodeMix")
    plate_comb.data_type = "RGBA"
    plate_comb.blend_type = "MULTIPLY"
    plate_comb.inputs["Factor"].default_value = 1.0
    nt.links.new(az_base_mix.outputs["Result"], plate_comb.inputs["A"])
    nt.links.new(plate_shade_col.outputs["Color"], plate_comb.inputs["B"])

    # Keep alias for downstream Aztec per-plate roughness & micro-step height variation
    maj_bw_out = maj_id

    # 4. Heavy Fore-to-Aft Anisotropic Oil / Carbon Exhaust Streaks (+Y to -Y slipstream!)
    mapping_streak = nt.nodes.new("ShaderNodeMapping")
    mapping_streak.inputs["Scale"].default_value = (panel_scale * 3.4, panel_scale * 0.24, panel_scale * 3.4)
    nt.links.new(tex_coord.outputs["Object"], mapping_streak.inputs["Vector"])

    noise_streak = nt.nodes.new("ShaderNodeTexNoise")
    noise_streak.inputs["Scale"].default_value = 2.6
    noise_streak.inputs["Detail"].default_value = 10.0
    noise_streak.inputs["Roughness"].default_value = 0.66
    nt.links.new(mapping_streak.outputs["Vector"], noise_streak.inputs["Vector"])

    grime_ramp = nt.nodes.new("ShaderNodeValToRGB")
    grime_ramp.color_ramp.elements[0].position = 0.26
    grime_ramp.color_ramp.elements[0].color = (0.14, 0.125, 0.115, 1.0) if profile in ("grimy_used", "battle_scarred") else (0.38, 0.37, 0.36, 1.0)
    grime_ramp.color_ramp.elements[1].position = 0.72
    grime_ramp.color_ramp.elements[1].color = (1.02, 1.01, 1.00, 1.0)
    nt.links.new(noise_streak.outputs["Fac"], grime_ramp.inputs["Fac"])

    grime_mix = nt.nodes.new("ShaderNodeMix")
    grime_mix.data_type = "RGBA"
    grime_mix.blend_type = "MULTIPLY"
    grime_mix.inputs["Factor"].default_value = eff_soot
    nt.links.new(plate_comb.outputs["Result"], grime_mix.inputs["A"])
    nt.links.new(grime_ramp.outputs["Color"], grime_mix.inputs["B"])

    # 4B. Deep Ray-Traced Crevice Oil & Rust Wash (dark oil + burnt umber pooling in every hull recess!)
    inv_ao = nt.nodes.new("ShaderNodeMath")
    inv_ao.operation = "SUBTRACT"
    inv_ao.use_clamp = True
    inv_ao.inputs[0].default_value = 1.0
    nt.links.new(ao.outputs["AO"], inv_ao.inputs[1])

    crev_pow = nt.nodes.new("ShaderNodeMath")
    crev_pow.operation = "POWER"
    crev_pow.use_clamp = True
    crev_pow.inputs[1].default_value = 1.45
    nt.links.new(inv_ao.outputs[0], crev_pow.inputs[0])

    crev_noise = nt.nodes.new("ShaderNodeMath")
    crev_noise.operation = "MULTIPLY"
    crev_noise.use_clamp = True
    nt.links.new(crev_pow.outputs[0], crev_noise.inputs[0])
    nt.links.new(noise_wear.outputs["Fac"], crev_noise.inputs[1])

    crev_fac = nt.nodes.new("ShaderNodeMath")
    crev_fac.operation = "MULTIPLY"
    crev_fac.use_clamp = True
    crev_fac.inputs[1].default_value = crevice_wash * 1.45
    nt.links.new(crev_noise.outputs[0], crev_fac.inputs[0])

    crev_mix = nt.nodes.new("ShaderNodeMix")
    crev_mix.data_type = "RGBA"
    crev_mix.inputs["B"].default_value = (*srgb_to_lin((0.08, 0.065, 0.055)), 1.0)
    nt.links.new(crev_fac.outputs[0], crev_mix.inputs["Factor"])
    nt.links.new(grime_mix.outputs["Result"], crev_mix.inputs["A"])

    # 4C. Warm Hydraulic-Fluid / Oxide Rust Stains & Blaster Carbon Scorch Blotches on Used/Battle Ships!
    noise_rust = nt.nodes.new("ShaderNodeTexNoise")
    noise_rust.inputs["Scale"].default_value = panel_scale * 2.1
    noise_rust.inputs["Detail"].default_value = 8.0
    noise_rust.inputs["Roughness"].default_value = 0.65
    nt.links.new(tex_coord.outputs["Object"], noise_rust.inputs["Vector"])

    rust_mask = nt.nodes.new("ShaderNodeMapRange")
    rust_mask.clamp = True
    rust_mask.inputs["From Min"].default_value = 0.56
    rust_mask.inputs["From Max"].default_value = 0.74
    rust_mask.inputs["To Min"].default_value = 0.0
    rust_mask.inputs["To Max"].default_value = rust_amt
    nt.links.new(noise_rust.outputs["Fac"], rust_mask.inputs["Value"])

    rust_mix = nt.nodes.new("ShaderNodeMix")
    rust_mix.data_type = "RGBA"
    rust_mix.inputs["B"].default_value = (*srgb_to_lin((0.26, 0.13, 0.065)), 1.0)
    nt.links.new(rust_mask.outputs["Result"], rust_mix.inputs["Factor"])
    nt.links.new(crev_mix.outputs["Result"], rust_mix.inputs["A"])

    # Scattered dark blaster-carbon scorch blotches
    scorch_mask = nt.nodes.new("ShaderNodeMapRange")
    scorch_mask.clamp = True
    scorch_mask.inputs["From Min"].default_value = 0.64
    scorch_mask.inputs["From Max"].default_value = 0.80
    scorch_mask.inputs["To Min"].default_value = 0.0
    scorch_mask.inputs["To Max"].default_value = scorch_amt
    nt.links.new(noise_wear.outputs["Fac"], scorch_mask.inputs["Value"])

    scorch_mix = nt.nodes.new("ShaderNodeMix")
    scorch_mix.data_type = "RGBA"
    scorch_mix.inputs["B"].default_value = (*srgb_to_lin((0.06, 0.055, 0.055)), 1.0)
    nt.links.new(scorch_mask.outputs["Result"], scorch_mix.inputs["Factor"])
    nt.links.new(rust_mix.outputs["Result"], scorch_mix.inputs["A"])

    # Mix chipped bare-titanium edge & flake wear onto weathered armor!
    final_col = nt.nodes.new("ShaderNodeMix")
    final_col.name = "ILM_ALBEDO"
    final_col.data_type = "RGBA"
    final_col.inputs["B"].default_value = (*chip_lin, 1.0)
    nt.links.new(wear_mod.outputs[0], final_col.inputs["Factor"])
    nt.links.new(scorch_mix.outputs["Result"], final_col.inputs["A"])
    nt.links.new(final_col.outputs["Result"], bsdf.inputs["Base Color"])

    # 5. High-Contrast Physical Roughness Map (per-plate Aztec gloss variation + chalky matte grime vs bare steel!)
    r_lo = max(0.08, min(0.86, base_rough + rough_bias - 0.14))
    r_hi = max(0.18, min(0.94, base_rough + rough_bias + 0.24))
    rough_plate_mix = nt.nodes.new("ShaderNodeMath")
    rough_plate_mix.operation = "ADD"
    rough_plate_mix.use_clamp = True
    nt.links.new(noise_streak.outputs["Fac"], rough_plate_mix.inputs[0])

    plate_r_off = nt.nodes.new("ShaderNodeMapRange")
    plate_r_off.clamp = True
    plate_r_off.inputs["From Min"].default_value = 0.0
    plate_r_off.inputs["From Max"].default_value = 1.0
    plate_r_off.inputs["To Min"].default_value = -0.22
    plate_r_off.inputs["To Max"].default_value = 0.22
    nt.links.new(maj_bw_out, plate_r_off.inputs["Value"])
    nt.links.new(plate_r_off.outputs["Result"], rough_plate_mix.inputs[1])

    rough_base = nt.nodes.new("ShaderNodeMapRange")
    rough_base.clamp = True
    rough_base.inputs["From Min"].default_value = 0.0
    rough_base.inputs["From Max"].default_value = 1.0
    rough_base.inputs["To Min"].default_value = r_hi
    rough_base.inputs["To Max"].default_value = r_lo
    nt.links.new(rough_plate_mix.outputs[0], rough_base.inputs["Value"])

    # Recessed panel seams & crevices stay matte oiled charcoal (0.92 rough!)
    inv_seam = nt.nodes.new("ShaderNodeMath")
    inv_seam.operation = "SUBTRACT"
    inv_seam.use_clamp = True
    inv_seam.inputs[0].default_value = 1.0
    nt.links.new(seam_height.outputs[0], inv_seam.inputs[1])

    seam_or_crev = nt.nodes.new("ShaderNodeMath")
    seam_or_crev.operation = "MAXIMUM"
    seam_or_crev.use_clamp = True
    nt.links.new(crev_fac.outputs[0], seam_or_crev.inputs[0])
    nt.links.new(inv_seam.outputs[0], seam_or_crev.inputs[1])

    rough_grime = nt.nodes.new("ShaderNodeMix")
    rough_grime.data_type = "FLOAT"
    rough_grime.inputs["B"].default_value = 0.92
    nt.links.new(seam_or_crev.outputs[0], rough_grime.inputs["Factor"])
    nt.links.new(rough_base.outputs["Result"], rough_grime.inputs["A"])

    rough_wear = nt.nodes.new("ShaderNodeMix")
    rough_wear.name = "ILM_ROUGH"
    rough_wear.data_type = "FLOAT"
    rough_wear.inputs["B"].default_value = 0.20
    nt.links.new(wear_mod.outputs[0], rough_wear.inputs["Factor"])
    nt.links.new(rough_grime.outputs["Result"], rough_wear.inputs["A"])
    nt.links.new(rough_wear.outputs["Result"], bsdf.inputs["Roughness"])

    # 6. Physical Metallic Map (grime/seams dampen metal; chipped steel edges jump to bare 0.88 metal!)
    metal_base = nt.nodes.new("ShaderNodeMix")
    metal_base.data_type = "FLOAT"
    metal_base.inputs["A"].default_value = min(0.94, base_metal + (0.14 if profile == "luxury_yacht" else 0.0))
    metal_base.inputs["B"].default_value = 0.06
    nt.links.new(seam_or_crev.outputs[0], metal_base.inputs["Factor"])

    metal_wear = nt.nodes.new("ShaderNodeMix")
    metal_wear.name = "ILM_METAL"
    metal_wear.data_type = "FLOAT"
    metal_wear.inputs["B"].default_value = 0.88
    nt.links.new(wear_mod.outputs[0], metal_wear.inputs["Factor"])
    nt.links.new(metal_base.outputs["Result"], metal_wear.inputs["A"])
    nt.links.new(metal_wear.outputs["Result"], bsdf.inputs["Metallic"])

    # 7. Cycles Ray-Traced `ShaderNodeBevel` + Deep Recessed Aztec Panel Seams + Micro-Pitted Metal Relief!
    bevel_node = nt.nodes.new("ShaderNodeBevel")
    bevel_node.samples = 8
    bevel_node.inputs["Radius"].default_value = bevel_rad

    micro_bump = nt.nodes.new("ShaderNodeBump")
    micro_bump.inputs["Strength"].default_value = micro_bump_str
    micro_bump.inputs["Distance"].default_value = 0.008
    nt.links.new(noise_flake.outputs["Fac"], micro_bump.inputs["Height"])
    nt.links.new(bevel_node.outputs["Normal"], micro_bump.inputs["Normal"])

    # Slight per-plate micro-step elevation (adjacent bolted armor sheets aren't 100% flush!)
    plate_step = nt.nodes.new("ShaderNodeMath")
    plate_step.operation = "MULTIPLY_ADD"
    plate_step.inputs[1].default_value = 0.16
    nt.links.new(maj_bw_out, plate_step.inputs[0])
    nt.links.new(seam_height.outputs[0], plate_step.inputs[2])

    bump_node = nt.nodes.new("ShaderNodeBump")
    bump_node.inputs["Strength"].default_value = min(0.72, seam_bump_str * 1.35)
    bump_node.inputs["Distance"].default_value = 0.024 if not is_greeble else 0.038
    nt.links.new(plate_step.outputs[0], bump_node.inputs["Height"])
    nt.links.new(micro_bump.outputs["Normal"], bump_node.inputs["Normal"])
    nt.links.new(bump_node.outputs["Normal"], bsdf.inputs["Normal"])

    return mat


def make_glass_material(name="CanopyGlass"):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (0.012, 0.022, 0.036, 1.0)
    bsdf.inputs["Metallic"].default_value = 0.05
    bsdf.inputs["Roughness"].default_value = 0.04
    return mat


def make_emissive_material(name, rgb, strength=2.6):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (*rgb, 1.0)
    bsdf.inputs["Emission Color"].default_value = (*rgb, 1.0)
    bsdf.inputs["Emission Strength"].default_value = strength
    bsdf.inputs["Roughness"].default_value = 0.3
    return mat


def bake_and_export_glb(ship_id, hull_objs, extra_objs, out_path, res=2048):
    """
    Joins all baked hull/hardware objects into one clean Smart-UV-unwrapped hero mesh,
    runs 3 fast RX 7900 XTX HIP GPU Cycles bakes (BaseColor, ORM [AO+Rough+Metal], Tangent Normal),
    rebuilds a clean single-material glTF 2.0 PBR shader with the baked 2K maps, keeps canopy
    glass & HDR emissive meshes separate, and exports a self-contained binary `.glb`!
    """
    t0 = time.time()
    for o in hull_objs + extra_objs:
        apply_all_modifiers(o)
        set_sharp_auto_smooth(o, 36.0)

    # Join all hull/mechanical meshes into one baked PBR mesh
    bpy.ops.object.select_all(action="DESELECT")
    for o in hull_objs:
        o.select_set(True)
    hero = hull_objs[0]
    hero.name = f"{ship_id}_hull"
    bpy.context.view_layer.objects.active = hero
    if len(hull_objs) > 1:
        bpy.ops.object.join()

    # Pass 11: Auto-calibrate Triplanar 3-Axis Orthogonal ILM "Aztec" armor plating scale to THIS
    # ship's real 3D bounding box so EVERY ship (10m fighter, 38m freighter, 315m warship) gets
    # razor-sharp 90-degree rectilinear Star Wars studio-miniature armor plates across ALL 6 faces!
    max_dim = max(float(hero.dimensions.x), float(hero.dimensions.y), float(hero.dimensions.z), 1.0)
    is_capital_scale = max_dim >= 40.0
    maj_tiles = 14.0 if is_capital_scale else 9.0
    sub_tiles = 30.0 if is_capital_scale else 20.0
    for mat in hero.data.materials:
        if mat is None or not mat.use_nodes:
            continue
        nt = mat.node_tree
        az_map = nt.nodes.get("ILM_AZTEC_MAP")
        if az_map:
            inv_d = 1.0 / max_dim
            az_map.inputs["Scale"].default_value = (inv_d, inv_d, inv_d)
        for prefix, sc in (("ILM_BRICK_MAJ", maj_tiles), ("ILM_BRICK_SUB", sub_tiles)):
            for ax in ("X", "Y", "Z"):
                bn = nt.nodes.get(f"{prefix}_{ax}")
                if bn:
                    bn.inputs["Scale"].default_value = sc

    # Smart-UV Project with tight non-overlapping islands
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(66.0), island_margin=0.0035, area_weight=0.0)
    bpy.ops.object.mode_set(mode="OBJECT")

    # Hide extra glass/emissive objects during baking so they don't block cockpit interior AO!
    for eo in extra_objs:
        eo.hide_render = True
        eo.hide_viewport = True

    def create_bake_image(img_name, non_color=False):
        img = bpy.data.images.new(img_name, width=res, height=res, alpha=False, float_buffer=False)
        img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
        return img

    img_albedo = create_bake_image(f"{ship_id}_albedo", non_color=False)
    img_orm = create_bake_image(f"{ship_id}_orm", non_color=True)
    img_normal = create_bake_image(f"{ship_id}_normal", non_color=True)

    # Helper: attach active image target node to EVERY material on `hero`
    def set_bake_target_all(img, emit_mode=None):
        for mat in hero.data.materials:
            if mat is None or not mat.use_nodes:
                continue
            nt = mat.node_tree
            out = next((n for n in nt.nodes if n.type == "OUTPUT_MATERIAL"), None)
            bsdf = next((n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
            if out is None or bsdf is None:
                continue
            # Remove previous bake target node
            old_t = nt.nodes.get("BAKE_TARGET")
            if old_t:
                nt.nodes.remove(old_t)
            t_node = nt.nodes.new("ShaderNodeTexImage")
            t_node.name = "BAKE_TARGET"
            t_node.image = img
            nt.nodes.active = t_node

            old_em = nt.nodes.get("BAKE_EMIT")
            if old_em:
                nt.nodes.remove(old_em)
            old_comb = nt.nodes.get("BAKE_ORM_COMB")
            if old_comb:
                nt.nodes.remove(old_comb)

            if emit_mode == "ALBEDO":
                em = nt.nodes.new("ShaderNodeEmission")
                em.name = "BAKE_EMIT"
                al_node = nt.nodes.get("ILM_ALBEDO")
                if al_node:
                    nt.links.new(al_node.outputs["Result"], em.inputs["Color"])
                else:
                    em.inputs["Color"].default_value = bsdf.inputs["Base Color"].default_value
                nt.links.new(em.outputs["Emission"], out.inputs["Surface"])
            elif emit_mode == "ORM":
                em = nt.nodes.new("ShaderNodeEmission")
                em.name = "BAKE_EMIT"
                comb = nt.nodes.new("ShaderNodeCombineColor")
                comb.name = "BAKE_ORM_COMB"
                ao_n = nt.nodes.get("ILM_AO")
                r_n = nt.nodes.get("ILM_ROUGH")
                m_n = nt.nodes.get("ILM_METAL")
                if ao_n:
                    nt.links.new(ao_n.outputs["AO"], comb.inputs["Red"])
                else:
                    comb.inputs["Red"].default_value = 1.0
                if r_n:
                    nt.links.new(r_n.outputs["Result"], comb.inputs["Green"])
                else:
                    comb.inputs["Green"].default_value = bsdf.inputs["Roughness"].default_value
                if m_n:
                    nt.links.new(m_n.outputs["Result"], comb.inputs["Blue"])
                else:
                    comb.inputs["Blue"].default_value = bsdf.inputs["Metallic"].default_value
                nt.links.new(comb.outputs["Color"], em.inputs["Color"])
                nt.links.new(em.outputs["Emission"], out.inputs["Surface"])
            else:
                # Normal bake: restore Principled BSDF with ShaderNodeBevel + Bump!
                nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    bpy.ops.object.select_all(action="DESELECT")
    hero.select_set(True)
    bpy.context.view_layer.objects.active = hero

    # Bake 1: Pure Albedo + Chipped Edge-Wear + Exhaust Soot (1 sample EMIT = instant!)
    bpy.context.scene.cycles.samples = 4
    set_bake_target_all(img_albedo, emit_mode="ALBEDO")
    bpy.ops.object.bake(type="EMIT")

    # Bake 2: Ray-Traced Cycles AO (R) + Roughness (G) + Metallic (B) packed glTF ORM!
    bpy.context.scene.cycles.samples = 16
    set_bake_target_all(img_orm, emit_mode="ORM")
    bpy.ops.object.bake(type="EMIT")

    # Bake 3: Ray-Traced Cycles `ShaderNodeBevel` + Panel-Seam Tangent-Space Normal Map!
    bpy.context.scene.cycles.samples = 8
    set_bake_target_all(img_normal, emit_mode=None)
    bpy.ops.object.bake(type="NORMAL", normal_space="TANGENT")

    # Pack baked images into .blend memory so glTF exporter embeds them cleanly into .glb
    for im in (img_albedo, img_orm, img_normal):
        im.pack()

    # Replace multi-slot procedural materials on `hero` with ONE razor-clean baked glTF 2.0 PBR material!
    baked_mat = bpy.data.materials.new(f"{ship_id}_BakedPBR")
    baked_mat.use_nodes = True
    nt = baked_mat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    n_alb = nt.nodes.new("ShaderNodeTexImage")
    n_alb.image = img_albedo
    nt.links.new(n_alb.outputs["Color"], bsdf.inputs["Base Color"])

    n_orm = nt.nodes.new("ShaderNodeTexImage")
    n_orm.image = img_orm
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(n_orm.outputs["Color"], sep.inputs["Color"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])

    # Standard Blender glTF 2.0 Occlusion node group so `occlusionTexture` exports into glTF!
    ng = bpy.data.node_groups.new("glTF Material Output", "ShaderNodeTree")
    ng.interface.new_socket(name="Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
    gltf_out = nt.nodes.new("ShaderNodeGroup")
    gltf_out.node_tree = ng
    nt.links.new(sep.outputs["Red"], gltf_out.inputs["Occlusion"])

    n_nrm = nt.nodes.new("ShaderNodeTexImage")
    n_nrm.image = img_normal
    nrm_map = nt.nodes.new("ShaderNodeNormalMap")
    nrm_map.inputs["Strength"].default_value = 1.0
    nt.links.new(n_nrm.outputs["Color"], nrm_map.inputs["Color"])
    nt.links.new(nrm_map.outputs["Normal"], bsdf.inputs["Normal"])

    hero.data.materials.clear()
    hero.data.materials.append(baked_mat)

    # Re-show glass canopies & HDR emissive elements for final GLB export!
    for eo in extra_objs:
        eo.hide_render = False
        eo.hide_viewport = False

    bpy.ops.object.select_all(action="SELECT")
    os.makedirs(os.path.dirname(out_path), exist_ok=True)
    bpy.ops.export_scene.gltf(
        filepath=out_path,
        export_format="GLB",
        export_yup=True,
        export_apply=True,
        export_normals=True,
        export_tangents=False,
        export_materials="EXPORT",
        export_image_format="AUTO",
        use_selection=True,
    )
    tri_total = sum(len(o.data.polygons) for o in [hero] + extra_objs if o.type == "MESH")
    print(f"[BAKED] {ship_id}.glb -> {tri_total} faces @ {res}px in {time.time() - t0:.1f}s ({os.path.getsize(out_path) // 1024} KB)")


# ================================================================================================
# 3. SHARED HIGH-POLY KITBASH HARDWARE GENERATORS (ENGINES, CANNONS, CANOPIES, DISHES, GREEBLES)
# ================================================================================================

def add_ilm_engine_nacelle(hull_objs, extra_objs, mat_armor, mat_ti, mat_dark, mat_em, center, r_outer, length, petals=18):
    """Articulated 18-petal high-poly sublight ion turbine with deep flame chamber & stator fan blades!"""
    cx, cy, cz = center
    y_front = cy + length * 0.50
    y_mid = cy - length * 0.10
    y_lip = cy - length * 0.42
    y_petal = cy - length * 0.68
    y_deep = cy - length * 0.16

    # Smooth 40-seg tapered engine housing cowl
    r_f = ring_ellipse_at_y(cx, cz, y_front, r_outer * 1.08, r_outer * 1.08, 40)
    r_m = ring_ellipse_at_y(cx, cz, y_mid, r_outer, r_outer, 40)
    r_l = ring_ellipse_at_y(cx, cz, y_lip, r_outer * 0.89, r_outer * 0.89, 40)
    hull_objs.append(make_obj("EngCowl", bm_loft_rings([r_f, r_m, r_l], True, False), mat_armor, bevel_w=r_outer * 0.03))

    # Recessed dark inner nozzle barrel
    r_in_lip = ring_ellipse_at_y(cx, cz, y_petal, r_outer * 0.72, r_outer * 0.72, 32)
    r_in_deep = ring_ellipse_at_y(cx, cz, y_deep, r_outer * 0.60, r_outer * 0.60, 32)
    hull_objs.append(make_obj("EngBarrel", bm_loft_rings([r_in_deep, r_in_lip], True, False), mat_dark))

    # 18 overlapping machined titanium vectoring nozzle petals + actuator rods!
    for i in range(petals):
        a = 2.0 * math.pi * i / petals
        ca, sa = math.cos(a), math.sin(a)
        p_pos = Vector((cx + ca * r_outer * 0.81, (y_lip + y_petal) * 0.5, cz + sa * r_outer * 0.81))
        petal_w = (2.0 * math.pi * r_outer * 0.84 / petals) * 0.44
        petal_l = abs(y_lip - y_petal) * 0.58
        petal_t = r_outer * 0.045
        bm = bm_box((0, 0, 0), (petal_w, petal_l, petal_t))
        rot = Matrix.Rotation(a + math.pi * 0.5, 4, "Y") @ Matrix.Rotation(math.radians(-12.0), 4, "X")
        bmesh.ops.transform(bm, matrix=Matrix.Translation(p_pos) @ rot, verts=bm.verts)
        hull_objs.append(make_obj(f"Petal_{i}", bm, mat_ti))

    # Central machined turbine spinner hub + 10 radial turbine stator vanes inside nozzle!
    hull_objs.append(
        make_obj(
            "TurbHub",
            bm_cylinder_between((cx, y_deep, cz), (cx, y_lip - length * 0.04, cz), r_outer * 0.22, r_outer * 0.07, 16),
            mat_ti,
        )
    )
    for k in range(10):
        a = 2.0 * math.pi * k / 10
        p0 = (cx + math.cos(a) * r_outer * 0.18, y_deep - length * 0.08, cz + math.sin(a) * r_outer * 0.18)
        p1 = (cx + math.cos(a) * r_outer * 0.62, y_deep - length * 0.08, cz + math.sin(a) * r_outer * 0.62)
        hull_objs.append(make_obj(f"Stator_{k}", bm_cylinder_between(p0, p1, r_outer * 0.025, r_outer * 0.02, 6), mat_ti))

    # Deep recessed glowing plasma core disc
    extra_objs.append(
        make_obj(
            "EngCoreGlow",
            bm_cylinder_between((cx, y_deep + length * 0.02, cz), (cx, y_deep - length * 0.02, cz), r_outer * 0.58, r_outer * 0.58, 28),
            mat_em,
        )
    )


def add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_em, mount_pos, length, radius):
    mx, my, mz = mount_pos
    hull_objs.append(
        make_obj("CannonBreech", bm_box((mx, my - length * 0.14, mz), (radius * 2.1, length * 0.28, radius * 1.9)), mat_dark, bevel_w=radius * 0.35)
    )
    hull_objs.append(
        make_obj("CannonBarrel", bm_cylinder_between((mx, my, mz), (mx, my + length, mz), radius * 1.15, radius * 0.68, 14), mat_ti)
    )
    for frac in (0.24, 0.48, 0.72, 0.88):
        p0 = (mx, my + length * frac, mz)
        p1 = (mx, my + length * (frac + 0.07), mz)
        hull_objs.append(make_obj("CoolRing", bm_cylinder_between(p0, p1, radius * 1.42, radius * 1.38, 14), mat_dark))
    extra_objs.append(
        make_obj("EmitterTip", bm_cylinder_between((mx, my + length * 0.98, mz), (mx, my + length * 1.04, mz), radius * 0.48, radius * 0.36, 10), mat_em)
    )


def add_canopy_with_interior(hull_objs, extra_objs, mat_ti, mat_dark, mat_glass, mat_hud_em, center, radii):
    """High-poly curved smoked canopy with precision mullions + sculpted 3D cockpit seat & glowing HUD dash!"""
    cx, cy, cz = center
    rx, ry, rz = radii
    # Smooth curved optical canopy dome (exported with separate `CanopyGlass` material -> Mode 7 clearcoat glass!)
    extra_objs.append(make_obj("CanopyGlass", bm_ellipsoid(center, radii, 36, 14, half_top=True), mat_glass))

    # Recessed dark armored bezel ring
    r0 = ring_ellipse_at_y(cx, cz - rz * 0.05, cy + ry * 1.06, rx * 1.12, rz * 0.24, 28, 3.0)
    r1 = ring_ellipse_at_y(cx, cz + rz * 0.06, cy + ry * 0.72, rx * 1.04, rz * 0.18, 28, 3.0)
    r2 = ring_ellipse_at_y(cx, cz + rz * 0.06, cy - ry * 0.72, rx * 1.04, rz * 0.18, 28, 3.0)
    r3 = ring_ellipse_at_y(cx, cz - rz * 0.05, cy - ry * 1.06, rx * 1.12, rz * 0.24, 28, 3.0)
    hull_objs.append(make_obj("CanopyBezel", bm_loft_rings([r0, r1, r2, r3], True, True), mat_dark))

    # Crisp 3D transverse arch mullions + longitudinal forward windscreen spars
    sr = max(0.026, min(rx, rz) * 0.062)
    for y_frac in (-0.34, 0.28):
        y = cy + y_frac * ry
        k = math.sqrt(max(0.1, 1.0 - y_frac * y_frac))
        segs = 14
        for i in range(segs):
            a0 = -math.pi * 0.48 + math.pi * 0.96 * (i / segs)
            a1 = -math.pi * 0.48 + math.pi * 0.96 * ((i + 1) / segs)
            p0 = (cx + math.sin(a0) * rx * k * 1.018, y, cz + math.cos(a0) * rz * k * 1.018)
            p1 = (cx + math.sin(a1) * rx * k * 1.018, y, cz + math.cos(a1) * rz * k * 1.018)
            hull_objs.append(make_obj("ArchStrut", bm_cylinder_between(p0, p1, sr, sr, 8), mat_ti))
    for sx in (-1.0, 1.0):
        p_nose = (cx + sx * rx * 0.34, cy + ry * 0.96, cz + rz * 0.16)
        p_mid = (cx + sx * rx * 0.48, cy + ry * 0.30, cz + rz * 0.88)
        p_aft = (cx + sx * rx * 0.44, cy - ry * 0.46, cz + rz * 0.92)
        hull_objs.append(make_obj("WindSpar1", bm_cylinder_between(p_nose, p_mid, sr, sr, 8), mat_ti))
        hull_objs.append(make_obj("WindSpar2", bm_cylinder_between(p_mid, p_aft, sr, sr, 8), mat_ti))

    # Subtle glowing cockpit instrument dash strip tucked right beneath the forward canopy mullions
    extra_objs.append(
        make_obj("CockpitDashGlow", bm_box((cx, cy + ry * 0.44, cz + rz * 0.24), (rx * 0.42, ry * 0.06, rz * 0.06)), mat_hud_em)
    )


def add_parabolic_dish(hull_objs, extra_objs, mat_ti, mat_dark, mat_em, center, aim_dir, radius, depth):
    c = Vector(center)
    d = Vector(aim_dir).normalized()
    up = Vector((1, 0, 0)) if abs(d.z) > 0.9 else Vector((0, 0, 1))
    t1 = d.cross(up).normalized()
    t2 = d.cross(t1).normalized()
    segs = 28
    rings = []
    for ri in range(6):
        f = 0.08 + 0.92 * (ri / 5.0)
        r = f * radius
        z_off = (f * f) * depth
        rings.append([c + (t1 * math.cos(2 * math.pi * s / segs) + t2 * math.sin(2 * math.pi * s / segs)) * r + d * z_off for s in range(segs)])
    dish_obj = make_obj("SensorDish", bm_loft_rings(rings, True, False), mat_ti)
    mod = dish_obj.modifiers.new("Solidify", "SOLIDIFY")
    mod.thickness = radius * 0.07
    hull_objs.append(dish_obj)
    focus = c + d * (depth * 1.45 + radius * 0.42)
    for i in range(3):
        a = 2.0 * math.pi * i / 3.0
        rim = c + (t1 * math.cos(a) + t2 * math.sin(a)) * (radius * 0.90) + d * (depth * 0.82)
        hull_objs.append(make_obj("DishStrut", bm_cylinder_between(rim, focus, radius * 0.032, radius * 0.02, 6), mat_dark))
    hull_objs.append(make_obj("DishMast", bm_cylinder_between(c - d * (radius * 0.44), c, radius * 0.14, radius * 0.10, 12), mat_dark))
    extra_objs.append(make_obj("DishFeed", bm_ellipsoid(focus, (radius * 0.085,) * 3, 12, 6), mat_em))


def populate_trench_greebles(hull_objs, mat_ti, mat_dark, center, half_size, density=24, seed=42):
    """Scatters authentic ILM studio-miniature kitbash pipes, manifolds, valves & ribs inside recessed bays!"""
    rng = random.Random(seed)
    cx, cy, cz = center
    hx, hy, hz = half_size
    for i in range(density):
        kind = i % 4
        px = cx + rng.uniform(-hx * 0.85, hx * 0.85)
        py = cy + rng.uniform(-hy * 0.85, hy * 0.85)
        pz = cz + rng.uniform(-hz * 0.35, hz * 0.45)
        if kind == 0:
            # Longitudinal coolant conduit pipe
            plen = rng.uniform(hy * 0.45, hy * 0.90)
            prad = rng.uniform(0.035, 0.085) * min(1.0, hx * 1.2)
            hull_objs.append(make_obj("GreebPipe", bm_cylinder_between((px, py - plen * 0.5, pz), (px, py + plen * 0.5, pz), prad, prad, 8), mat_ti))
        elif kind == 1:
            # Transverse hydraulic manifold cylinder
            plen = rng.uniform(hx * 0.35, hx * 0.80)
            prad = rng.uniform(0.03, 0.075) * min(1.0, hy * 1.2)
            hull_objs.append(make_obj("GreebManifold", bm_cylinder_between((px - plen * 0.5, py, pz), (px + plen * 0.5, py, pz), prad, prad, 8), mat_dark))
        elif kind == 2:
            # Beveled junction box / capacitor module
            bx = rng.uniform(0.08, 0.24) * min(1.0, hx * 1.2)
            by = rng.uniform(0.10, 0.32) * min(1.0, hy * 1.2)
            bz = rng.uniform(0.04, 0.12)
            hull_objs.append(make_obj("GreebBox", bm_box((px, py, pz), (bx, by, bz)), mat_dark if i % 2 else mat_ti, bevel_w=0.015))
        else:
            # Pressurized tank / valve cap
            tr = rng.uniform(0.06, 0.14) * min(1.0, hx * 1.2)
            hull_objs.append(make_obj("GreebTank", bm_cylinder_between((px, py, pz - 0.05), (px, py, pz + 0.09), tr, tr * 0.9, 10), mat_ti))


def add_fighter_ilm_detail(
    hull_objs,
    extra_objs,
    mat_ti,
    mat_dark,
    mat_accent,
    fuse_w=1.1,
    dorsal_z=0.68,
    ventral_z=-0.52,
    y_louver=-2.2,
    pylon_x=2.3,
    pylon_y=-1.2,
    pylon_z=-0.22,
    wingtip_x=4.6,
    wingtip_y=-2.2,
    wingtip_z=0.12,
    scale=1.0,
    seed=11,
):
    """Pass 14 ILM Miniature Starfighter Architectural Detail Suite:
    - Stepped dorsal cooling radiator louvers + recessed avionics conduit spine
    - Braided lateral fuselage hydraulic/coolant pipes & vernier RCS thruster housings
    - Ventral belly cooling trench + armored landing-skid housing
    - Twin underwing ordnance pylons carrying visible physical finned warheads
    - Forward sensor pitot probes + subtle port-red / starboard-green nav beacons
    """
    mat_nav_r = make_emissive_material(f"Emissive_FNavR_{seed}", (1.0, 0.12, 0.08), 2.8)
    mat_nav_g = make_emissive_material(f"Emissive_FNavG_{seed}", (0.10, 1.0, 0.24), 2.8)

    # 1. Dorsal heat-sink radiator louvers & braided coolant manifolds behind cockpit
    for i in range(5):
        ly = y_louver + (2 - i) * (0.34 * scale)
        hull_objs.append(make_obj("FtrLouver", bm_box((0.0, ly, dorsal_z + 0.05 * scale), (0.38 * fuse_w, 0.09 * scale, 0.045 * scale)), mat_ti, bevel_w=0.01 * scale))
    for sx in (-1.0, 1.0):
        # Lateral fuselage fuel/coolant conduits + recessed RCS vernier thruster vents
        hull_objs.append(make_obj("FtrPipe", bm_cylinder_between((sx * fuse_w * 0.86, y_louver + 1.4 * scale, dorsal_z * 0.35), (sx * fuse_w * 0.78, y_louver - 1.5 * scale, dorsal_z * 0.28), 0.065 * scale, 0.065 * scale, 10), mat_ti))
        hull_objs.append(make_obj("FtrRcsPod", bm_box((sx * fuse_w * 0.94, y_louver + 2.6 * scale, 0.0), (0.14 * scale, 0.42 * scale, 0.16 * scale)), mat_dark, bevel_w=0.015 * scale))
        # Wing-root aerodynamic armor strake fairing
        hull_objs.append(make_obj("FtrWingFairing", bm_box((sx * fuse_w * 1.04, pylon_y + 0.2 * scale, 0.10 * scale), (0.28 * scale, 1.45 * scale, 0.16 * scale)), mat_ti, bevel_w=0.025 * scale))
        # Underwing weapon pylon + visible physical finned concussion missile!
        if pylon_x > 0.1:
            hull_objs.append(make_obj("FtrPylon", bm_box((sx * pylon_x, pylon_y, pylon_z + 0.12 * scale), (0.06 * scale, 0.72 * scale, 0.15 * scale)), mat_dark, bevel_w=0.01 * scale))
            hull_objs.append(make_obj("FtrOrdBody", bm_cylinder_between((sx * pylon_x, pylon_y - 0.95 * scale, pylon_z - 0.08 * scale), (sx * pylon_x, pylon_y + 0.95 * scale, pylon_z - 0.08 * scale), 0.11 * scale, 0.10 * scale, 12), mat_ti))
            hull_objs.append(make_obj("FtrOrdTip", bm_cylinder_between((sx * pylon_x, pylon_y + 0.94 * scale, pylon_z - 0.08 * scale), (sx * pylon_x, pylon_y + 1.24 * scale, pylon_z - 0.08 * scale), 0.10 * scale, 0.02 * scale, 10), mat_accent))
            hull_objs.append(make_obj("FtrOrdFinH", bm_box((sx * pylon_x, pylon_y - 0.75 * scale, pylon_z - 0.08 * scale), (0.24 * scale, 0.18 * scale, 0.02 * scale)), mat_dark))
            hull_objs.append(make_obj("FtrOrdFinV", bm_box((sx * pylon_x, pylon_y - 0.75 * scale, pylon_z - 0.08 * scale), (0.02 * scale, 0.18 * scale, 0.24 * scale)), mat_dark))
        # Leading-edge sensor pitot probe + navigation beacon
        extra_objs.append(make_obj("FtrNav", bm_ellipsoid((sx * wingtip_x, wingtip_y, wingtip_z), (0.075 * scale,) * 3, 10, 6), mat_nav_r if sx < 0 else mat_nav_g))

    # 2. Ventral armored landing-skid housing & recessed belly cooling louvers!
    hull_objs.append(make_obj("FtrBellyTrench", bm_box((0.0, y_louver + 0.6 * scale, ventral_z), (0.42 * fuse_w, 1.85 * scale, 0.12 * scale)), mat_dark, bevel_w=0.02 * scale))
    for i in range(4):
        hull_objs.append(make_obj("FtrBellyRib", bm_box((0.0, y_louver + 1.6 * scale - i * 0.65 * scale, ventral_z - 0.08 * scale), (0.36 * fuse_w, 0.09 * scale, 0.05 * scale)), mat_ti))


def add_capital_ilm_greebles(
    hull_objs,
    extra_objs,
    mat_ti,
    mat_dark,
    mat_accent,
    deck_z=12.0,
    ventral_z=-11.0,
    y_front=48.0,
    y_back=-48.0,
    half_w=20.0,
    bridge_pos=(0.0, -24.0, 28.0),
    bridge_span=10.0,
    scale=1.0,
    seed=77,
):
    """Pass 14 Star-Destroyer / ILM Filming-Miniature Capital Warship Architectural Density:
    - Layered dorsal deck mechanical greeble fields (conduit runs, capacitor housings, armored hatches)
    - Twin bridge sensor/communications mast towers with crossbars & warning beacons
    - Row of circular armored escape-pod launch hatches along upper flanks
    - Armored dorsal transverse bulkhead strakes & ventral reactor dome + underside keel ribs
    """
    rng = random.Random(seed)
    mat_bcn = make_emissive_material(f"Emissive_CapBcn_{seed}", (1.0, 0.14, 0.08), 3.0)
    mat_sc = make_emissive_material(f"Emissive_CapSens_{seed}", (0.24, 0.84, 1.0), 2.8)

    # 1. Twin bridge comms / targeting spires with horizontal cross-arrays & beacons
    bx, by, bz = bridge_pos
    for sx in (-1.0, 1.0):
        mx = bx + sx * bridge_span * 0.55
        mh = 9.5 * scale
        hull_objs.append(make_obj("CapMast", bm_cylinder_between((mx, by, bz), (mx, by - 1.2 * scale, bz + mh), 0.72 * scale, 0.24 * scale, 12), mat_ti))
        hull_objs.append(make_obj("CapMastBar", bm_box((mx, by - 0.6 * scale, bz + mh * 0.58), (2.6 * scale, 0.42 * scale, 0.42 * scale)), mat_ti, bevel_w=0.06 * scale))
        hull_objs.append(make_obj("CapMastBar2", bm_box((mx, by - 0.8 * scale, bz + mh * 0.80), (1.7 * scale, 0.32 * scale, 0.32 * scale)), mat_dark))
        extra_objs.append(make_obj("CapMastBcn", bm_ellipsoid((mx, by - 1.25 * scale, bz + mh + 0.35 * scale), (0.52 * scale,) * 3, 10, 6), mat_bcn))
    # Central forward targeting rangefinder dish on bridge crown
    hull_objs.append(make_obj("CapRangePed", bm_box((bx, by + 2.4 * scale, bz + 1.6 * scale), (2.2 * scale, 1.8 * scale, 1.6 * scale)), mat_dark, bevel_w=0.16 * scale))
    extra_objs.append(make_obj("CapRangeEye", bm_box((bx, by + 4.3 * scale, bz + 2.0 * scale), (1.4 * scale, 0.25 * scale, 0.45 * scale)), mat_sc))

    # 2. Dense Star-Destroyer-grade dorsal mechanical deck bays (pipes, heat exchangers, armor hatches!)
    span_y = max(10.0, y_front - y_back)
    for i in range(28):
        py = y_back + rng.uniform(0.08, 0.90) * span_y
        # Keep clear of central bridge base slightly by spreading to flanks & fore/aft decks
        px = rng.choice((-1.0, 1.0)) * rng.uniform(0.18, 0.76) * half_w
        kind = i % 4
        if kind == 0:
            # Armored equipment bulkhead housing
            hull_objs.append(make_obj("CapBox", bm_box((px, py, deck_z + 0.65 * scale), (rng.uniform(1.4, 3.2) * scale, rng.uniform(2.2, 5.4) * scale, rng.uniform(0.6, 1.35) * scale)), mat_ti if i % 8 == 0 else mat_dark, bevel_w=0.14 * scale))
        elif kind == 1:
            # Long armored dorsal coolant / power conduit trunk
            clen = rng.uniform(6.0, 14.0) * scale
            cr = rng.uniform(0.32, 0.68) * scale
            hull_objs.append(make_obj("CapConduit", bm_cylinder_between((px, py - clen * 0.5, deck_z + cr), (px, py + clen * 0.5, deck_z + cr), cr, cr, 10), mat_ti))
        elif kind == 2:
            # Circular escape-pod / dorsal radiator silo
            sr = rng.uniform(1.1, 2.2) * scale
            hull_objs.append(make_obj("CapSilo", bm_cylinder_between((px, py, deck_z - 0.2 * scale), (px, py, deck_z + 1.1 * scale), sr, sr * 0.88, 16), mat_ti))
            hull_objs.append(make_obj("CapSiloCap", bm_cylinder_between((px, py, deck_z + 1.0 * scale), (px, py, deck_z + 1.35 * scale), sr * 0.62, sr * 0.56, 14), mat_dark))
        else:
            # Stepped accent armor rib strake
            hull_objs.append(make_obj("CapStrake", bm_box((px, py, deck_z + 0.45 * scale), (rng.uniform(2.0, 4.4) * scale, rng.uniform(0.6, 1.2) * scale, 0.55 * scale)), mat_accent, bevel_w=0.10 * scale))

    # 3. Ventral armored reactor bulb dome + underside structural keel ribs (heroic underside silhouette!)
    mid_y = (y_front + y_back) * 0.5
    hull_objs.append(make_obj("CapVentralReactor", bm_ellipsoid((0.0, mid_y - 4.0 * scale, ventral_z - 1.2 * scale), (half_w * 0.34, half_w * 0.38, 4.2 * scale), 24, 10), mat_ti))
    for ri in range(6):
        ry = y_back + (ri + 0.8) * (span_y / 6.6)
        hull_objs.append(make_obj("CapVentralRib", bm_box((0.0, ry, ventral_z - 0.5 * scale), (half_w * 0.48, 1.1 * scale, 1.2 * scale)), mat_dark, bevel_w=0.14 * scale))


# ================================================================================================
# 4. HERO SHIP #1 — *DYNAMIC*-CLASS *EBON HAWK* (60K+ TRIS, BOOLEAN BAYS, 2K CYCLES PBR!)
# ================================================================================================

def build_ebon_hawk(out_path, res=2048):
    reset_scene()
    hull_objs = []
    extra_objs = []

    mat_bone = make_ilm_bake_material(
        "EHawk_BoneArmor",
        base_rgb=(0.68, 0.62, 0.52),
        alt_rgb=(0.58, 0.53, 0.45),
        base_rough=0.40,
        base_metal=0.20,
        bevel_rad=0.032,
        ao_dist=1.8,
        soot_strength=0.42,
        panel_scale=0.65,
        paint_chip_amt=0.42,
    )
    mat_crimson = make_ilm_bake_material(
        "EHawk_BurntCrimson",
        base_rgb=(0.44, 0.075, 0.052),
        alt_rgb=(0.34, 0.055, 0.040),
        base_rough=0.44,
        base_metal=0.14,
        bevel_rad=0.025,
        ao_dist=1.5,
        soot_strength=0.38,
        panel_scale=0.75,
        paint_chip_amt=0.52,
    )
    mat_ti = make_ilm_bake_material(
        "EHawk_MachinedTi",
        base_rgb=(0.34, 0.37, 0.42),
        alt_rgb=(0.26, 0.29, 0.34),
        base_rough=0.26,
        base_metal=0.84,
        bevel_rad=0.018,
        ao_dist=1.2,
        soot_strength=0.28,
        panel_scale=1.4,
        is_greeble=True,
    )
    mat_dark = make_ilm_bake_material(
        "EHawk_DarkBay",
        base_rgb=(0.11, 0.12, 0.15),
        alt_rgb=(0.08, 0.09, 0.11),
        base_rough=0.58,
        base_metal=0.52,
        bevel_rad=0.016,
        ao_dist=1.0,
        soot_strength=0.48,
        panel_scale=2.2,
        is_greeble=True,
    )
    mat_glass = make_glass_material("CanopyGlass")
    mat_eng_em = make_emissive_material("Emissive_EngineAmber", (1.0, 0.46, 0.10), 3.6)
    mat_cyan_em = make_emissive_material("Emissive_SensorCyan", (0.18, 0.78, 1.0), 2.8)
    mat_hud_em = make_emissive_material("Emissive_CockpitDim", (1.0, 0.56, 0.18), 1.9)
    mat_red_nav = make_emissive_material("Emissive_NavRed", (1.0, 0.08, 0.05), 3.0)
    mat_grn_nav = make_emissive_material("Emissive_NavGreen", (0.06, 1.0, 0.18), 3.0)

    # 1. Silky-Round 36-Station Beveled Corellian Wedge-Saucer Primary Hull (+Y forward, -Y stern, +Z dorsal!)
    # True organic Corellian curved saucer with crisp horizontal waist chine!
    saucer_stations = [
        (3.85,  3.30, 0.74, 0.58),
        (3.20,  4.12, 0.84, 0.65),
        (2.40,  4.90, 0.94, 0.73),
        (1.50,  5.54, 1.02, 0.79),
        (0.50,  5.96, 1.09, 0.84),
        (-0.55, 6.14, 1.14, 0.87),
        (-1.55, 5.96, 1.12, 0.86),
        (-2.50, 5.60, 1.08, 0.84),
        (-3.40, 5.14, 1.03, 0.80),
        (-4.25, 4.62, 0.97, 0.75),
        (-5.05, 4.06, 0.90, 0.70),
        (-5.65, 3.64, 0.82, 0.64),
        (-6.18, 3.30, 0.75, 0.59),
    ]
    rings = [ring_xz_at_y(0.0, 0.04, y, hw, th, bh, 0.67, 0.69) for (y, hw, th, bh) in saucer_stations]
    saucer = make_obj("SaucerHull", bm_loft_rings(rings, True, True), mat_bone, bevel_w=0.065, bevel_seg=3)
    apply_all_modifiers(saucer)

    # BOOLEAN-CARVE deep recessed dorsal aft hyperdrive mechanical pits + ventral landing gear wells!
    for sx in (-1.0, 1.0):
        # Dorsal aft hyperdrive pit cutout
        cut_aft = make_obj("CutAftPit", bm_box((sx * 1.92, -3.55, 1.06), (0.98, 1.68, 0.34)), mat_dark)
        boolean_cut(saucer, cut_aft)
        # Forward dorsal service bay cutout
        cut_fwd = make_obj("CutFwdPit", bm_box((sx * 3.32, 1.25, 0.96), (0.44, 0.72, 0.24)), mat_dark)
        boolean_cut(saucer, cut_fwd)
        # Ventral landing-gear bay cutouts (true deep recessed mechanical bays, zero flat black stickers!)
        cut_lg1 = make_obj("CutLG1", bm_box((sx * 2.45, 1.85, -0.78), (0.76, 1.12, 0.28)), mat_dark)
        boolean_cut(saucer, cut_lg1)
        cut_lg2 = make_obj("CutLG2", bm_box((sx * 2.65, -3.15, -0.74), (0.82, 1.22, 0.28)), mat_dark)
        boolean_cut(saucer, cut_lg2)
    # Ventral boarding ramp recess
    cut_ramp = make_obj("CutRamp", bm_box((0.0, 3.15, -0.66), (1.10, 1.56, 0.28)), mat_dark)
    boolean_cut(saucer, cut_ramp)
    hull_objs.append(saucer)

    # 2. Recessed Perimeter Waist Mechanical Trench + 32 Structural Bulkhead Ribs & Braided Pipes!
    trench_rings = [
        ring_xz_at_y(0.0, 0.02, 2.0, 5.18, 0.25, 0.25, 0.96, 0.96),
        ring_xz_at_y(0.0, 0.02, 0.4, 6.04, 0.27, 0.27, 0.96, 0.96),
        ring_xz_at_y(0.0, 0.02, -0.6, 6.20, 0.28, 0.28, 0.96, 0.96),
        ring_xz_at_y(0.0, 0.02, -2.2, 5.76, 0.26, 0.26, 0.96, 0.96),
        ring_xz_at_y(0.0, 0.02, -3.8, 4.94, 0.24, 0.24, 0.96, 0.96),
        ring_xz_at_y(0.0, 0.02, -5.0, 4.12, 0.22, 0.22, 0.96, 0.96),
    ]
    hull_objs.append(make_obj("WaistTrench", bm_loft_rings(trench_rings, False, False), mat_dark))

    # 3. Silky-Round 36-Seg Stepped Core Deck + Machined Turret Barbette Rings + Radial Structural Ribs!
    hull_objs.append(
        make_obj(
            "DorsalCoreDeck",
            bm_cylinder_between((0.0, -0.18, 1.02), (0.0, -0.18, 1.38), 2.95, 2.38, 36),
            mat_bone,
            bevel_w=0.055,
            bevel_seg=3,
        )
    )
    # Radial armor plates & deck hatch ribs around the raised saucer core!
    for ri in range(8):
        ra = math.pi * 0.125 + ri * math.pi * 0.25
        px = math.cos(ra) * 1.92
        py = -0.18 + math.sin(ra) * 1.92
        hull_objs.append(
            make_obj(
                f"CoreRib_{ri}",
                bm_box((px, py, 1.36), (0.14, 0.52, 0.035), rot=(0.0, 0.0, ra + math.pi * 0.5)),
                mat_ti,
                bevel_w=0.012,
            )
        )
    # Dorsal & Ventral machined gunwell barbette collars with recessed dark inner turret track!
    for zc, sg in ((1.37, 1.0), (-0.89, -1.0)):
        bm_r = bmesh.new()
        bmesh.ops.create_cone(bm_r, cap_ends=True, segments=40, radius1=1.28, radius2=1.04, depth=0.14)
        bmesh.ops.transform(bm_r, matrix=Matrix.Translation((0.0, 0.08, zc + sg * 0.06)), verts=bm_r.verts)
        hull_objs.append(make_obj("TurretCollar", bm_r, mat_ti, bevel_w=0.018))
        # Inner dark armored gunwell cup + 8 radial bolt lugs (ZERO flat static grey disc!)
        bm_in = bmesh.new()
        bmesh.ops.create_cone(bm_in, cap_ends=True, segments=36, radius1=0.92, radius2=0.86, depth=0.11)
        bmesh.ops.transform(bm_in, matrix=Matrix.Translation((0.0, 0.08, zc + sg * 0.10)), verts=bm_in.verts)
        hull_objs.append(make_obj("TurretWell", bm_in, mat_dark))
        for bi in range(8):
            ba = bi * math.pi * 0.25
            hull_objs.append(
                make_obj(
                    "TurretLug",
                    bm_box((math.cos(ba) * 1.08, 0.08 + math.sin(ba) * 1.08, zc + sg * 0.11), (0.09, 0.09, 0.04)),
                    mat_dark,
                    bevel_w=0.01,
                )
            )

    # 4. Iconic Sharp Twin Forward Mandibles + Flush Weathered Burnt-Crimson Armor Panels!
    for sx in (-1.0, 1.0):
        mand_rings = [
            ring_xz_at_y(sx * 1.98, -0.04, 7.38, 0.56, 0.28, 0.22, 0.78, 0.80),
            ring_xz_at_y(sx * 2.34, -0.02, 5.80, 1.06, 0.46, 0.36, 0.76, 0.78),
            ring_xz_at_y(sx * 2.68,  0.00, 3.55, 1.58, 0.69, 0.53, 0.74, 0.76),
            ring_xz_at_y(sx * 2.95,  0.02, 1.55, 1.84, 0.83, 0.64, 0.74, 0.76),
        ]
        hull_objs.append(make_obj("Mandible", bm_loft_rings(mand_rings, True, True), mat_bone, bevel_w=0.055, bevel_seg=3))
        # Recessed forward mandible docking clamp pockets + subtle halogen floodlight lenses!
        hull_objs.append(make_obj("MandJaw", bm_box((sx * 1.98, 7.40, -0.04), (0.36, 0.14, 0.18)), mat_dark, bevel_w=0.02))
        extra_objs.append(make_obj("MandLight", bm_box((sx * 2.18, 7.48, -0.04), (0.10, 0.04, 0.06)), mat_hud_em))

        # Beveled crimson mandible war-paint plates + midship saucer crimson wedges + aft crimson plates
        red_mand = [
            ring_xz_at_y(sx * 2.06, 0.33, 6.85, 0.44, 0.048, 0.02, 0.84, 0.94),
            ring_xz_at_y(sx * 2.48, 0.57, 4.65, 0.92, 0.052, 0.02, 0.84, 0.94),
            ring_xz_at_y(sx * 2.82, 0.75, 2.45, 1.15, 0.052, 0.02, 0.84, 0.94),
        ]
        hull_objs.append(make_obj("CrimsonMand", bm_loft_rings(red_mand, True, True), mat_crimson, bevel_w=0.016))
        hull_objs.append(make_obj("CrimsonSide", bm_box((sx * 4.18, -0.55, 0.96), (0.92, 2.05, 0.055)), mat_crimson, bevel_w=0.018))
        hull_objs.append(make_obj("CrimsonAft", bm_box((sx * 3.16, -3.65, 1.00), (0.68, 1.35, 0.055)), mat_crimson, bevel_w=0.018))
        hull_objs.append(make_obj("CrimsonBelly", bm_box((sx * 2.28, 4.65, -0.45), (0.68, 1.65, 0.045)), mat_crimson, bevel_w=0.015))

        # Lateral Circular Airlock Docking Rings (stepped pressure collars + radial latches!)
        p_dock0 = (sx * 5.65, -0.60, 0.04)
        p_dock1 = (sx * 6.42, -0.60, 0.04)
        hull_objs.append(make_obj("DockCollar", bm_cylinder_between(p_dock0, p_dock1, 0.85, 0.76, 32), mat_bone, bevel_w=0.03))
        hull_objs.append(make_obj("DockInner", bm_cylinder_between((sx * 6.34, -0.60, 0.04), (sx * 6.50, -0.60, 0.04), 0.58, 0.54, 28), mat_dark, bevel_w=0.018))
        for di in range(6):
            da = 2.0 * math.pi * di / 6.0
            hull_objs.append(
                make_obj(
                    "DockLatch",
                    bm_box((sx * 6.38, -0.60 + math.cos(da) * 0.64, 0.04 + math.sin(da) * 0.64), (0.10, 0.09, 0.09)),
                    mat_ti,
                    bevel_w=0.012,
                )
            )

        # Wingtip Dual Heavy Laser Cannons (`x = ±4.92, y = +2.55 -> glTF z = -2.55`!)
        hull_objs.append(make_obj("WingGunMount", bm_box((sx * 4.92, 2.55, -0.05), (0.44, 1.02, 0.26)), mat_dark, bevel_w=0.03))
        for bz in (-0.13, 0.13):
            add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_hud_em, (sx * 5.12, 3.05, bz - 0.05), 1.95, 0.082)

        # Deep Boolean-Carved Dorsal Aft Hyperdrive Pit Hardware (3D radiator slats + dense kitbash pipes!)
        hull_objs.append(make_obj("AftPitFloor", bm_box((sx * 1.92, -3.55, 0.82), (0.94, 1.62, 0.06)), mat_dark))
        for rib in range(8):
            ry = -2.18 - rib * 0.40
            hull_objs.append(make_obj("RadRib", bm_box((sx * 1.92, ry, 1.04), (0.86, 0.075, 0.042)), mat_ti, bevel_w=0.012))
        populate_trench_greebles(hull_objs, mat_ti, mat_dark, (sx * 1.92, -3.55, 0.90), (0.88, 1.48, 0.14), density=26, seed=100 + int(sx * 10))
        # Braided coolant cylinders alongside spine
        hull_objs.append(make_obj("CoolBottle", bm_cylinder_between((sx * 0.90, -2.05, 1.14), (sx * 0.90, -4.95, 1.14), 0.16, 0.16, 16), mat_ti))
        hull_objs.append(make_obj("FuelLine", bm_cylinder_between((sx * 2.75, -2.35, 0.98), (sx * 2.45, -5.45, 0.68), 0.10, 0.11, 12), mat_dark))

        # Forward Dorsal Service Pit Greebles
        populate_trench_greebles(hull_objs, mat_ti, mat_dark, (sx * 3.32, 1.25, 0.86), (0.38, 0.62, 0.10), density=12, seed=200 + int(sx * 10))

        # 3 Iconic Corellian Circular Dorsal Exhaust Vent Ports per Side (bolted ring + 5 louver bars!)
        for vi, (vx, vy) in enumerate(((2.95, -2.35), (3.45, -3.35), (2.75, -4.45))):
            vz = 1.00 - vi * 0.03
            hull_objs.append(make_obj("VentRim", bm_cylinder_between((sx * vx, vy, vz - 0.04), (sx * vx, vy, vz + 0.08), 0.36, 0.33, 20), mat_ti))
            hull_objs.append(make_obj("VentHole", bm_cylinder_between((sx * vx, vy, vz + 0.02), (sx * vx, vy, vz + 0.09), 0.25, 0.25, 18), mat_dark))
            for li in (-0.14, -0.05, 0.05, 0.14):
                hull_objs.append(make_obj("VentBar", bm_box((sx * vx, vy + li, vz + 0.085), (0.22, 0.018, 0.014)), mat_ti))

        # Perimeter Waist Trench Structural Bulkhead Ribs (10 ribs per side!)
        for ry, rx_m in ((1.6, 5.48), (0.8, 5.92), (0.0, 6.12), (-1.4, 6.02), (-2.3, 5.72), (-3.2, 5.26), (-4.1, 4.74), (-4.9, 4.22)):
            hull_objs.append(make_obj("WaistRib", bm_box((sx * rx_m, ry, 0.02), (0.15, 0.13, 0.28)), mat_ti, bevel_w=0.018))

        # Ventral Recessed Landing-Gear Bays + Hydraulic Scissor Struts!
        for bx, by, bz, bw, bl in ((2.45, 1.85, -0.68, 0.72, 1.08), (2.65, -3.15, -0.64, 0.78, 1.18)):
            hull_objs.append(make_obj("GearBayFloor", bm_box((sx * bx, by, bz + 0.06), (bw, bl, 0.05)), mat_dark))
            hull_objs.append(make_obj("GearStrut", bm_cylinder_between((sx * bx, by - bl * 0.65, bz - 0.04), (sx * bx, by + bl * 0.65, bz - 0.04), 0.085, 0.085, 10), mat_ti))
            populate_trench_greebles(hull_objs, mat_ti, mat_dark, (sx * bx, by, bz - 0.02), (bw * 0.85, bl * 0.85, 0.08), density=10, seed=300 + int(by * 10))

    # Ventral Boarding Ramp Hatch + Ribbed Hydraulic Pistons
    hull_objs.append(make_obj("BoardingRamp", bm_box((0.0, 3.15, -0.68), (0.88, 1.38, 0.06)), mat_bone, bevel_w=0.025))
    for rx in (-0.96, 0.96):
        hull_objs.append(make_obj("RampPiston", bm_cylinder_between((rx, 2.0, -0.62), (rx, 4.3, -0.58), 0.075, 0.075, 10), mat_ti))

    # 5. Forward Tubular Bridge Corridor + High-Poly Smoked Multi-Pane Cockpit Greenhouse!
    bridge_rings = [
        ring_xz_at_y(0.0, 0.22, 6.28, 0.74, 0.45, 0.35, 0.70, 0.80),
        ring_xz_at_y(0.0, 0.32, 4.75, 1.04, 0.59, 0.45, 0.72, 0.80),
        ring_xz_at_y(0.0, 0.38, 2.60, 1.26, 0.69, 0.52, 0.74, 0.82),
        ring_xz_at_y(0.0, 0.40, 1.10, 1.40, 0.75, 0.58, 0.76, 0.84),
    ]
    hull_objs.append(make_obj("BridgeNeck", bm_loft_rings(bridge_rings, True, True), mat_bone, bevel_w=0.05, bevel_seg=3))
    add_canopy_with_interior(hull_objs, extra_objs, mat_ti, mat_dark, mat_glass, mat_hud_em, (0.0, 5.44, 0.52), (0.88, 1.24, 0.44))
    hull_objs.append(make_obj("BridgeCrimson", bm_box((0.0, 3.75, 0.94), (0.78, 1.28, 0.06)), mat_crimson, bevel_w=0.018))

    # Starboard Mandible Parabolic Comm/Sensor Dish!
    add_parabolic_dish(hull_objs, extra_objs, mat_ti, mat_dark, mat_cyan_em, (3.25, 3.55, 0.76), (0.18, 0.88, 0.42), 0.52, 0.16)

    # 6. Twin Articulated 18-Petal Circular Stern Ion Turbines (`x = ±1.84, y = -6.22, z = +0.24` -> glTF z=+6.22!)
    for ex in (-1.84, 1.84):
        cowl_r = [
            ring_ellipse_at_y(ex, 0.24, -4.45, 1.22, 0.98, 36, 2.8),
            ring_ellipse_at_y(ex, 0.24, -5.78, 1.13, 1.02, 36, 2.1),
        ]
        hull_objs.append(make_obj("SternNacelle", bm_loft_rings(cowl_r, True, False), mat_bone, bevel_w=0.03))
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng_em, (ex, -6.22, 0.24), 0.98, 1.12, petals=18)

    # Central Stern Hyperdrive Engineering Core (visible right in front of the Chase Camera!)
    hull_objs.append(make_obj("SternCore", bm_box((0.0, -6.18, 0.20), (0.76, 0.44, 0.56)), mat_dark, bevel_w=0.03))
    for iz in (-0.26, -0.06, 0.14, 0.34, 0.54):
        hull_objs.append(make_obj("SternLouver", bm_box((0.0, -6.56, iz), (0.68, 0.14, 0.045)), mat_ti, bevel_w=0.012))
    hull_objs.append(make_obj("SternPipe1", bm_cylinder_between((-1.15, -5.75, 0.68), (1.15, -5.75, 0.68), 0.095, 0.095, 12), mat_ti))
    hull_objs.append(make_obj("SternPipe2", bm_cylinder_between((-1.05, -5.88, -0.22), (1.05, -5.88, -0.22), 0.085, 0.085, 12), mat_ti))
    hull_objs.append(make_obj("AftSpineRed", bm_box((0.0, -3.25, 1.20), (0.40, 2.15, 0.12)), mat_crimson, bevel_w=0.025))
    for sx in (-0.36, 0.36):
        extra_objs.append(make_obj("SternVentGlow", bm_box((sx, -6.62, 0.44), (0.16, 0.04, 0.035)), mat_cyan_em))

    # Navigation Beacons
    extra_objs.append(make_obj("NavPort", bm_ellipsoid((-6.14, 0.75, 0.18), (0.085,) * 3, 10, 6), mat_red_nav))
    extra_objs.append(make_obj("NavStbd", bm_ellipsoid((6.14, 0.75, 0.18), (0.085,) * 3, 10, 6), mat_grn_nav))

    bake_and_export_glb("ebon_hawk", hull_objs, extra_objs, os.path.join(out_path, "ebon_hawk.glb"), res=res)


# ================================================================================================
# 5. HERO FIGHTER #2 — ONDERON *S-100 STINGER* (`s100_stinger.glb`)
# ================================================================================================

def build_s100_stinger(out_path, res=2048):
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_slate = make_ilm_bake_material("Stinger_Slate", (0.36, 0.40, 0.46), (0.28, 0.31, 0.37), base_rough=0.32, base_metal=0.58, bevel_rad=0.022, ao_dist=1.2, panel_scale=0.95)
    mat_ochre = make_ilm_bake_material("Stinger_Ochre", (0.68, 0.42, 0.10), (0.56, 0.34, 0.08), base_rough=0.40, base_metal=0.22, bevel_rad=0.018, ao_dist=1.0, panel_scale=1.1, paint_chip_amt=0.55)
    mat_red = make_ilm_bake_material("Stinger_Crimson", (0.52, 0.10, 0.07), (0.42, 0.08, 0.06), base_rough=0.42, base_metal=0.18, bevel_rad=0.018, ao_dist=1.0, panel_scale=1.1, paint_chip_amt=0.55)
    mat_ti = make_ilm_bake_material("Stinger_Ti", (0.38, 0.41, 0.47), (0.30, 0.33, 0.38), base_rough=0.24, base_metal=0.86, bevel_rad=0.014, ao_dist=0.9, is_greeble=True)
    mat_dark = make_ilm_bake_material("Stinger_Dark", (0.12, 0.14, 0.17), (0.09, 0.10, 0.13), base_rough=0.56, base_metal=0.54, bevel_rad=0.014, ao_dist=0.8, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_eng_em = make_emissive_material("Emissive_StingerEng", (1.0, 0.42, 0.10), 3.6)
    mat_gun_em = make_emissive_material("Emissive_StingerGun", (1.0, 0.16, 0.08), 3.2)
    mat_hud_em = make_emissive_material("Emissive_CockpitDim", (1.0, 0.52, 0.16), 1.8)

    # Smooth needle fuselage (`y = +6.25` nose -> `-5.15` tail)
    fuse_rings = [
        ring_ellipse_at_y(0.0, -0.06,  6.25, 0.13, 0.11, 28, 2.3),
        ring_ellipse_at_y(0.0, -0.04,  4.20, 0.55, 0.34, 28, 2.6),
        ring_ellipse_at_y(0.0,  0.02,  1.50, 0.96, 0.56, 28, 2.8),
        ring_ellipse_at_y(0.0,  0.04, -1.70, 1.10, 0.62, 28, 2.8),
        ring_ellipse_at_y(0.0,  0.02, -3.95, 0.88, 0.50, 28, 2.6),
        ring_ellipse_at_y(0.0,  0.00, -5.15, 0.48, 0.34, 28, 2.4),
    ]
    hull_objs.append(make_obj("Fuselage", bm_loft_rings(fuse_rings, True, True), mat_slate, bevel_w=0.025))
    hull_objs.append(make_obj("NosePitot", bm_cylinder_between((0.0, 6.20, -0.06), (0.0, 6.95, -0.06), 0.07, 0.02, 10), mat_ti))
    hull_objs.append(make_obj("NoseStripe", bm_box((0.0, 2.95, 0.38), (0.26, 1.25, 0.055)), mat_red, bevel_w=0.015))
    add_canopy_with_interior(hull_objs, extra_objs, mat_ti, mat_dark, mat_glass, mat_hud_em, (0.0, 0.55, 0.54), (0.64, 1.78, 0.44))
    hull_objs.append(make_obj("DorsalSpine", bm_box((0.0, -2.45, 0.68), (0.36, 1.55, 0.16)), mat_ti, bevel_w=0.025))

    for sx in (-1.0, 1.0):
        # Main airfoil wing + ochre Iziz wing stripe
        hull_objs.append(make_obj("MainWing", bm_airfoil_wing((sx * 0.96, -1.15, 0.0), 2.95, 0.36, (sx * 3.75, -1.95, 0.04), 2.15, 0.30), mat_slate, bevel_w=0.02))
        hull_objs.append(make_obj("WingStripe", bm_box((sx * 2.25, -1.52, 0.20), (0.54, 0.92, 0.04)), mat_ochre, bevel_w=0.012))

        # Twin Outrigger Cylindrical Turbine Nacelles with Recessed 14-Blade Compressor Intake Fans!
        nac_rings = [
            ring_ellipse_at_y(sx * 3.75, 0.04,  1.10, 0.52, 0.52, 32, 2.0),
            ring_ellipse_at_y(sx * 3.75, 0.04,  0.20, 0.74, 0.74, 32, 2.0),
            ring_ellipse_at_y(sx * 3.75, 0.04, -3.25, 0.75, 0.75, 32, 2.0),
            ring_ellipse_at_y(sx * 3.75, 0.04, -4.15, 0.65, 0.65, 32, 2.0),
        ]
        hull_objs.append(make_obj("Nacelle", bm_loft_rings(nac_rings, False, False), mat_slate, bevel_w=0.02))
        hull_objs.append(make_obj("IntakeCavity", bm_cylinder_between((sx * 3.75, 1.08, 0.04), (sx * 3.75, 0.42, 0.04), 0.44, 0.48, 24), mat_dark))
        hull_objs.append(make_obj("IntakeSpinner", bm_cylinder_between((sx * 3.75, 0.52, 0.04), (sx * 3.75, 0.98, 0.04), 0.16, 0.04, 14), mat_ti))
        for fi in range(12):
            fa = 2.0 * math.pi * fi / 12
            p0 = (sx * 3.75 + math.cos(fa) * 0.12, 0.62, 0.04 + math.sin(fa) * 0.12)
            p1 = (sx * 3.75 + math.cos(fa) * 0.45, 0.62, 0.04 + math.sin(fa) * 0.45)
            hull_objs.append(make_obj("CompBlade", bm_cylinder_between(p0, p1, 0.022, 0.018, 6), mat_ti))
        for li in range(5):
            hull_objs.append(make_obj("NacLouver", bm_box((sx * 3.75, -0.45 - li * 0.62, 0.74), (0.32, 0.16, 0.05)), mat_ti, bevel_w=0.01))
        # Underwing missile pylon + visible CM-3 warhead!
        hull_objs.append(make_obj("Pylon", bm_box((sx * 2.25, -1.10, -0.18), (0.06, 0.72, 0.14)), mat_dark))
        hull_objs.append(make_obj("PylonMissile", bm_cylinder_between((sx * 2.25, -0.15, -0.32), (sx * 2.25, -2.05, -0.32), 0.11, 0.11, 12), mat_ochre))
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng_em, (sx * 3.75, -4.38, 0.04), 0.68, 1.15, petals=14)

        # Tall Swept Vertical Stabilizer Fins + Ochre Band + Quad Cannons!
        hull_objs.append(make_obj("TopFin", bm_airfoil_wing((sx * 4.42, -1.85, 0.12), 2.95, 0.22, (sx * 4.78, -3.05, 1.98), 1.28, 0.10, (1, 0, 0)), mat_slate, bevel_w=0.018))
        hull_objs.append(make_obj("TopFinBand", bm_airfoil_wing((sx * 4.56, -2.38, 0.95), 2.22, 0.24, (sx * 4.66, -2.68, 1.42), 1.80, 0.20, (1, 0, 0)), mat_ochre, bevel_w=0.01))
        hull_objs.append(make_obj("BotFin", bm_airfoil_wing((sx * 4.42, -1.95, -0.10), 2.45, 0.20, (sx * 4.68, -2.95, -1.35), 1.05, 0.10, (1, 0, 0)), mat_slate, bevel_w=0.016))
        add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun_em, (sx * 4.78, -2.45, 1.98), 2.38, 0.095)
        add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun_em, (sx * 4.55, -0.35, -0.02), 1.98, 0.085)

    add_fighter_ilm_detail(hull_objs, extra_objs, mat_ti, mat_dark, mat_ochre, fuse_w=1.05, dorsal_z=0.64, ventral_z=-0.52, y_louver=-2.45, pylon_x=0.0, wingtip_x=4.82, wingtip_y=-3.05, wingtip_z=1.98, scale=0.96, seed=101)
    bake_and_export_glb("s100_stinger", hull_objs, extra_objs, os.path.join(out_path, "s100_stinger.glb"), res=res)


# ================================================================================================
# 6. NAMED ACE FIGHTER #3 — *S-250 CHELA* (`CAPT. TARKAN VEX [ACE]`, `s250_chela_ace.glb`)
# ================================================================================================

def build_s250_chela_ace(out_path, res=2048):
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_ace = make_ilm_bake_material("Chela_Obsidian", (0.20, 0.22, 0.27), (0.14, 0.16, 0.21), base_rough=0.24, base_metal=0.76, bevel_rad=0.024, ao_dist=1.3, panel_scale=0.85)
    mat_red = make_ilm_bake_material("Chela_BloodRed", (0.56, 0.07, 0.06), (0.44, 0.05, 0.045), base_rough=0.34, base_metal=0.24, bevel_rad=0.02, ao_dist=1.1, panel_scale=1.0, paint_chip_amt=0.45)
    mat_gold = make_ilm_bake_material("Chela_BrushedGold", (0.76, 0.56, 0.16), (0.64, 0.45, 0.12), base_rough=0.22, base_metal=0.88, bevel_rad=0.016, ao_dist=1.0, panel_scale=1.2)
    mat_ti = make_ilm_bake_material("Chela_Ti", (0.38, 0.42, 0.48), (0.28, 0.31, 0.37), base_rough=0.22, base_metal=0.86, bevel_rad=0.015, ao_dist=1.0, is_greeble=True)
    mat_dark = make_ilm_bake_material("Chela_Dark", (0.10, 0.11, 0.14), (0.07, 0.08, 0.10), base_rough=0.56, base_metal=0.54, bevel_rad=0.014, ao_dist=0.9, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_eng_em = make_emissive_material("Emissive_AceEng", (1.0, 0.18, 0.14), 3.8)
    mat_gun_em = make_emissive_material("Emissive_AceGun", (1.0, 0.12, 0.10), 3.4)
    mat_hud_em = make_emissive_material("Emissive_CockpitDim", (1.0, 0.32, 0.14), 1.9)

    core_rings = [
        ring_xz_at_y(0.0, -0.30,  7.15, 0.22, 0.24, 0.20, 0.48, 0.58),
        ring_xz_at_y(0.0, -0.06,  4.80, 0.94, 0.90, 0.68, 0.54, 0.64),
        ring_xz_at_y(0.0,  0.14,  1.20, 1.58, 1.48, 1.12, 0.58, 0.68),
        ring_xz_at_y(0.0,  0.10, -2.80, 1.70, 1.46, 1.10, 0.60, 0.70),
        ring_xz_at_y(0.0,  0.00, -5.20, 1.32, 1.14, 0.88, 0.64, 0.72),
    ]
    hull_objs.append(make_obj("AceCore", bm_loft_rings(core_rings, True, True), mat_ace, bevel_w=0.055, bevel_seg=3))
    add_canopy_with_interior(hull_objs, extra_objs, mat_ti, mat_dark, mat_glass, mat_hud_em, (0.0, 1.55, 1.48), (0.86, 2.18, 0.58))
    hull_objs.append(make_obj("AceNoseRed", bm_box((0.0, 4.65, 0.86), (0.36, 1.65, 0.08)), mat_red, bevel_w=0.02))
    hull_objs.append(make_obj("TopAceFin", bm_airfoil_wing((0.0, -2.15, 1.38), 4.35, 0.30, (0.0, -4.15, 3.88), 1.70, 0.12, (1, 0, 0)), mat_red, bevel_w=0.02))
    hull_objs.append(make_obj("BotAceFin", bm_airfoil_wing((0.0, -1.45, -1.08), 4.10, 0.28, (0.0, -3.45, -2.85), 1.55, 0.12, (1, 0, 0)), mat_gold, bevel_w=0.02))

    for sx in (-1.0, 1.0):
        hull_objs.append(make_obj("AceWing", bm_airfoil_wing((sx * 1.45, -0.85, 0.36), 4.95, 0.44, (sx * 6.28, -2.35, 0.92), 2.15, 0.18, (-sx * 0.09, 0, 0.99)), mat_ace, bevel_w=0.025))
        hull_objs.append(make_obj("AceWingRed", bm_airfoil_wing((sx * 2.45, -1.18, 0.50), 4.28, 0.42, (sx * 4.05, -1.66, 0.68), 3.38, 0.33, (-sx * 0.09, 0, 0.99)), mat_red, bevel_w=0.014))
        hull_objs.append(make_obj("AceWingGold", bm_airfoil_wing((sx * 4.25, -1.72, 0.72), 3.18, 0.31, (sx * 4.85, -1.92, 0.80), 2.82, 0.27, (-sx * 0.09, 0, 0.99)), mat_gold, bevel_w=0.012))
        hull_objs.append(make_obj("AceLowerFoil", bm_airfoil_wing((sx * 1.38, -1.45, -0.48), 3.75, 0.30, (sx * 4.75, -2.75, -1.42), 1.55, 0.14, (sx * 0.24, 0, 0.97)), mat_ace, bevel_w=0.02))
        # Cheek intake cowls with dark louver vents + underwing missile pylons
        hull_objs.append(make_obj("CheekIntake", bm_box((sx * 1.54, 2.15, 0.16), (0.44, 1.98, 0.48)), mat_ti, bevel_w=0.04))
        hull_objs.append(make_obj("IntakeHole", bm_box((sx * 1.54, 4.12, 0.16), (0.34, 0.12, 0.36)), mat_dark))
        hull_objs.append(make_obj("GoldChine", bm_box((sx * 0.84, 3.55, 0.42), (0.14, 1.85, 0.06)), mat_gold, bevel_w=0.015))
        hull_objs.append(make_obj("ChinPod", bm_box((sx * 1.18, 2.75, -0.84), (0.42, 1.65, 0.36)), mat_red, bevel_w=0.03))
        hull_objs.append(make_obj("AceMissile", bm_cylinder_between((sx * 3.45, 0.25, 0.20), (sx * 3.45, -2.15, 0.20), 0.14, 0.14, 12), mat_gold))
        add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun_em, (sx * 6.28, -1.55, 0.92), 2.75, 0.105)
        add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun_em, (sx * 1.68, 2.35, -0.40), 2.45, 0.092)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng_em, (sx * 1.02, -5.45, 0.44), 0.74, 1.45, petals=16)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng_em, (sx * 0.92, -5.35, -0.58), 0.62, 1.32, petals=14)

    add_fighter_ilm_detail(hull_objs, extra_objs, mat_ti, mat_dark, mat_gold, fuse_w=1.58, dorsal_z=1.42, ventral_z=-1.05, y_louver=-1.85, pylon_x=2.65, pylon_y=-1.25, pylon_z=0.18, wingtip_x=6.32, wingtip_y=-2.35, wingtip_z=0.92, scale=1.18, seed=102)
    bake_and_export_glb("s250_chela_ace", hull_objs, extra_objs, os.path.join(out_path, "s250_chela_ace.glb"), res=res)


# ================================================================================================
# 7. REPUBLIC HERO FIGHTER #4 — *AUREK*-CLASS TACTICAL STRIKEFIGHTER (`aurek_strikefighter.glb`)
# ================================================================================================

def build_aurek_strikefighter(out_path, res=2048):
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_rep = make_ilm_bake_material("Aurek_White", (0.74, 0.75, 0.78), (0.64, 0.66, 0.70), base_rough=0.34, base_metal=0.28, bevel_rad=0.022, ao_dist=1.2, panel_scale=0.90)
    mat_red = make_ilm_bake_material("Aurek_Crimson", (0.56, 0.10, 0.08), (0.44, 0.08, 0.06), base_rough=0.40, base_metal=0.18, bevel_rad=0.018, ao_dist=1.0, panel_scale=1.0, paint_chip_amt=0.50)
    mat_blue = make_ilm_bake_material("Aurek_AstroBlue", (0.14, 0.34, 0.64), (0.10, 0.26, 0.52), base_rough=0.26, base_metal=0.72, bevel_rad=0.014, ao_dist=0.8)
    mat_ti = make_ilm_bake_material("Aurek_Ti", (0.42, 0.45, 0.52), (0.32, 0.35, 0.40), base_rough=0.24, base_metal=0.84, bevel_rad=0.014, ao_dist=0.9, is_greeble=True)
    mat_dark = make_ilm_bake_material("Aurek_Dark", (0.12, 0.14, 0.18), (0.09, 0.10, 0.13), base_rough=0.56, base_metal=0.54, bevel_rad=0.014, ao_dist=0.8, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_eng_em = make_emissive_material("Emissive_AurekEng", (0.28, 0.78, 1.0), 3.6)
    mat_gun_em = make_emissive_material("Emissive_AurekGun", (0.18, 1.0, 0.45), 3.2)
    mat_hud_em = make_emissive_material("Emissive_CockpitDim", (0.28, 0.85, 1.0), 1.8)

    core_rings = [
        ring_xz_at_y(0.0, -0.06,  3.45, 0.68, 0.34, 0.24, 0.62, 0.72),
        ring_xz_at_y(0.0,  0.02,  1.20, 1.34, 0.61, 0.43, 0.66, 0.74),
        ring_xz_at_y(0.0,  0.04, -1.60, 1.70, 0.69, 0.49, 0.68, 0.76),
        ring_xz_at_y(0.0,  0.02, -3.80, 1.48, 0.59, 0.42, 0.70, 0.78),
        ring_xz_at_y(0.0,  0.00, -4.62, 1.18, 0.48, 0.36, 0.74, 0.80),
    ]
    hull_objs.append(make_obj("AurekCore", bm_loft_rings(core_rings, True, True), mat_rep, bevel_w=0.04, bevel_seg=3))
    add_canopy_with_interior(hull_objs, extra_objs, mat_ti, mat_dark, mat_glass, mat_hud_em, (0.0, 0.75, 0.56), (0.68, 1.70, 0.42))
    # Astromech socket dome behind canopy!
    hull_objs.append(make_obj("AstroCollar", bm_cylinder_between((0.0, -1.38, 0.58), (0.0, -1.38, 0.72), 0.38, 0.35, 20), mat_ti))
    hull_objs.append(make_obj("AstroDome", bm_ellipsoid((0.0, -1.38, 0.68), (0.31, 0.31, 0.28), 20, 8, half_top=True), mat_blue))
    hull_objs.append(make_obj("NoseIntake", bm_box((0.0, 3.45, -0.06), (0.42, 0.24, 0.18)), mat_dark))
    hull_objs.append(make_obj("AurekFin", bm_airfoil_wing((0.0, -2.45, 0.62), 2.75, 0.16, (0.0, -3.75, 1.65), 1.05, 0.08, (1, 0, 0)), mat_red, bevel_w=0.015))

    for sx in (-1.0, 1.0):
        prong_r = [
            ring_xz_at_y(sx * 0.46, -0.08, 5.65, 0.16, 0.13, 0.10, 0.65, 0.75),
            ring_xz_at_y(sx * 0.78, -0.05, 3.60, 0.42, 0.26, 0.18, 0.68, 0.76),
            ring_xz_at_y(sx * 1.18, -0.02, 1.00, 0.64, 0.36, 0.26, 0.70, 0.78),
        ]
        hull_objs.append(make_obj("NoseProng", bm_loft_rings(prong_r, True, True), mat_rep, bevel_w=0.028))
        hull_objs.append(make_obj("ProngRed", bm_box((sx * 0.80, 3.20, 0.25), (0.22, 1.38, 0.045)), mat_red, bevel_w=0.012))
        hull_objs.append(make_obj("AurekWing", bm_airfoil_wing((sx * 1.45, -0.85, 0.10), 4.85, 0.36, (sx * 5.78, -3.05, 0.42), 1.75, 0.14, (-sx * 0.08, 0, 0.99)), mat_rep, bevel_w=0.022))
        hull_objs.append(make_obj("AurekWingRed", bm_airfoil_wing((sx * 3.15, -1.72, 0.24), 3.55, 0.31, (sx * 4.25, -2.28, 0.32), 2.75, 0.25, (-sx * 0.08, 0, 0.99)), mat_red, bevel_w=0.012))
        hull_objs.append(make_obj("AurekLowFoil", bm_airfoil_wing((sx * 1.40, -1.35, -0.16), 3.65, 0.24, (sx * 4.45, -3.15, -0.88), 1.35, 0.12, (sx * 0.22, 0, 0.97)), mat_rep, bevel_w=0.018))
        add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun_em, (sx * 5.78, -2.35, 0.42), 2.38, 0.088)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng_em, (sx * 0.72, -4.78, 0.02), 0.56, 1.22, petals=14)

    add_fighter_ilm_detail(hull_objs, extra_objs, mat_ti, mat_dark, mat_red, fuse_w=1.55, dorsal_z=0.68, ventral_z=-0.46, y_louver=-2.85, pylon_x=2.55, pylon_y=-1.45, pylon_z=-0.06, wingtip_x=5.82, wingtip_y=-3.05, wingtip_z=0.42, scale=1.0, seed=103)
    bake_and_export_glb("aurek_strikefighter", hull_objs, extra_objs, os.path.join(out_path, "aurek_strikefighter.glb"), res=res)


# ================================================================================================
# 8. HERO CAPITAL SHIP #5 — REPUBLIC *HAMMERHEAD*-CLASS CRUISER (`hammerhead_cruiser.glb`)
# ================================================================================================

def build_hammerhead_cruiser(out_path, res=2048):
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_rep = make_ilm_bake_material("HH_White", (0.74, 0.75, 0.78), (0.64, 0.66, 0.70), base_rough=0.38, base_metal=0.34, bevel_rad=0.28, ao_dist=14.0, soot_strength=0.38, panel_scale=0.055)
    mat_red = make_ilm_bake_material("HH_Crimson", (0.56, 0.10, 0.08), (0.45, 0.08, 0.065), base_rough=0.42, base_metal=0.20, bevel_rad=0.22, ao_dist=10.0, soot_strength=0.35, panel_scale=0.065, paint_chip_amt=0.48)
    mat_ti = make_ilm_bake_material("HH_Ti", (0.40, 0.43, 0.49), (0.30, 0.33, 0.38), base_rough=0.28, base_metal=0.82, bevel_rad=0.16, ao_dist=8.0, panel_scale=0.14, is_greeble=True)
    mat_dark = make_ilm_bake_material("HH_Trench", (0.14, 0.16, 0.20), (0.10, 0.11, 0.15), base_rough=0.58, base_metal=0.56, bevel_rad=0.14, ao_dist=7.0, panel_scale=0.22, is_greeble=True)
    mat_win = make_emissive_material("Emissive_WarmDeck", (1.0, 0.64, 0.26), 2.8)
    mat_eng_em = make_emissive_material("Emissive_HHEng", (1.0, 0.44, 0.12), 3.6)
    mat_red_nav = make_emissive_material("Emissive_HHBeacon", (1.0, 0.14, 0.08), 3.2)

    # 1. Monumental Faceted & Beveled Vertical Hammerhead Prow Blade -> Armored Battlecruiser Hull (`+Y = prow`, `-Y = stern`)
    hh_rings = [
        ring_xz_at_y(0.0, 2.5, 104.0,  4.5, 24.8, 22.8, 0.52, 0.56),
        ring_xz_at_y(0.0, 2.2,  90.0,  9.0, 25.8, 23.2, 0.58, 0.60),
        ring_xz_at_y(0.0, 1.2,  70.0, 14.0, 20.6, 18.6, 0.62, 0.64),
        ring_xz_at_y(0.0, 0.4,  44.0, 20.0, 13.2, 11.6, 0.68, 0.70),
        ring_xz_at_y(0.0, 0.2,  10.0, 27.0, 12.8, 11.2, 0.70, 0.72),
        ring_xz_at_y(0.0, 0.0, -34.0, 31.2, 14.2, 12.4, 0.70, 0.72),
        ring_xz_at_y(0.0, 0.0, -64.0, 25.6, 12.2, 10.6, 0.72, 0.74),
        ring_xz_at_y(0.0, 0.0, -76.0, 19.6,  9.6,  8.6, 0.76, 0.78),
    ]
    hull_objs.append(make_obj("HammerheadHull", bm_loft_rings(hh_rings, True, True), mat_rep, bevel_w=0.65, bevel_seg=2))

    # Crimson Hammerhead Brow Crests + Recessed Forward Observation Deck Mullions!
    hull_objs.append(make_obj("ProwTopRed", bm_box((0.0, 88.0, 22.4), (6.3, 16.6, 3.9)), mat_red, bevel_w=0.5))
    hull_objs.append(make_obj("ProwBotRed", bm_box((0.0, 88.0, -19.4), (5.5, 14.6, 3.3)), mat_red, bevel_w=0.5))
    for wz, ww, panes in ((11.5, 7.6, 6), (-7.8, 6.0, 5)):
        hull_objs.append(make_obj("ProwWinFrame", bm_box((0.0, 104.2, wz), (ww * 0.56, 1.2, 1.5)), mat_dark, bevel_w=0.18))
        for pi in range(panes):
            px = (-0.5 + (pi + 0.5) / panes) * ww * 0.90
            extra_objs.append(make_obj("ProwWinGlow", bm_box((px, 105.0, wz), (ww / panes * 0.34, 0.4, 0.65)), mat_win))

    # Port & Starboard Crimson Sponsons, Recessed Mechanical Trenches, Ribbed Hangars, Escape Pods & Turbolasers!
    for sx in (-1.0, 1.0):
        sp_rings = [
            ring_xz_at_y(sx * 14.8, 0.4,  54.0, 3.8, 4.4, 4.0, 0.68, 0.68),
            ring_xz_at_y(sx * 24.8, 0.4,  16.0, 7.2, 6.0, 5.4, 0.72, 0.72),
            ring_xz_at_y(sx * 28.6, 0.2, -30.0, 8.0, 6.4, 5.8, 0.72, 0.72),
            ring_xz_at_y(sx * 21.5, 0.0, -64.0, 5.4, 4.8, 4.4, 0.74, 0.74),
        ]
        hull_objs.append(make_obj("RedSponson", bm_loft_rings(sp_rings, True, True), mat_red, bevel_w=0.45))
        # Prow vertical armor buttress ribs + deep mechanical side trenches with 3D kitbash ribs!
        hull_objs.append(make_obj("ProwButtress", bm_box((sx * 10.0, 86.0, 2.0), (1.1, 3.4, 22.4)), mat_ti, bevel_w=0.22))
        hull_objs.append(make_obj("FlankTrench", bm_box((sx * 27.6, -6.0, -5.2), (2.2, 48.0, 2.4)), mat_dark, bevel_w=0.2))
        for ti in range(10):
            ty = 34.0 - ti * 9.0
            hull_objs.append(make_obj("TrenchRib", bm_box((sx * 29.2, ty, -5.2), (0.8, 0.9, 2.5)), mat_ti, bevel_w=0.1))
        # Escape pod collars
        for ey in (42.0, 32.0, -38.0, -48.0):
            hull_objs.append(make_obj("EscapePod", bm_cylinder_between((sx * 23.0, ey, 5.8), (sx * 27.0, ey, 6.2), 2.2, 1.85, 16), mat_ti))
        # Recessed Ribbed Starfighter Hangar Bay!
        hull_objs.append(make_obj("HangarWell", bm_box((sx * 33.4, -4.0, 0.2), (2.4, 22.0, 3.2)), mat_dark, bevel_w=0.25))
        for ri in range(6):
            ry = 14.0 - ri * 7.2
            hull_objs.append(make_obj("HangarRib", bm_box((sx * 35.4, ry, 0.2), (0.65, 1.1, 3.4)), mat_ti, bevel_w=0.1))
        extra_objs.append(make_obj("HangarStrip", bm_box((sx * 35.1, -4.0, -1.8), (0.25, 19.0, 0.45)), mat_win))
        # Dorsal armor spine shelves + Heavy Twin-Barrel Turbolaser Barbettes!
        hull_objs.append(make_obj("DorsalShelf", bm_box((sx * 14.5, -14.0, 11.2), (5.6, 36.0, 3.2)), mat_ti, bevel_w=0.45))
        for ty, sc in ((32.0, 1.5), (-26.0, 1.35)):
            hull_objs.append(make_obj("TurboDome", bm_ellipsoid((sx * 27.5, ty, 6.8), (3.2 * sc, 3.6 * sc, 2.2 * sc), 18, 8, half_top=True), mat_ti))
            for bx in (-1.05 * sc, 1.05 * sc):
                hull_objs.append(make_obj("TurboBarrel", bm_cylinder_between((sx * 27.5 + bx, ty + 1.8 * sc, 7.8 * sc * 0.9), (sx * 27.5 + bx, ty + 9.2 * sc, 8.2 * sc * 0.9), 0.48 * sc, 0.28 * sc, 10), mat_dark))

    # Stepped Dorsal Command Superstructure, Multi-Deck ILM Kitbash Greebles, Bridge Tower & Shield Dome!
    hull_objs.append(make_obj("DeckSuper", bm_box((0.0, -8.0, 14.2), (13.4, 42.0, 4.4)), mat_rep, bevel_w=0.55))
    hull_objs.append(make_obj("DeckTier2", bm_box((0.0, -14.0, 18.0), (10.2, 26.0, 2.2)), mat_rep, bevel_w=0.38))
    # Rich Star-Destroyer-grade dorsal mechanical spine greeble bays & armored deck rib plates!
    for gy in (-44.0, -34.0, -24.0, -14.0, -4.0, 6.0, 16.0, 26.0, 36.0):
        hull_objs.append(make_obj("DeckRib", bm_box((0.0, gy, 15.8 if gy < 20 else 12.6), (14.2 if gy < 20 else 11.4, 1.1, 1.2)), mat_ti, bevel_w=0.16))
    for sx in (-1.0, 1.0):
        # Illuminated flanking crew deck window rows recessed into dark structural strips!
        hull_objs.append(make_obj("FlankWinStrip", bm_box((sx * 13.7, -8.0, 14.6), (0.4, 34.0, 0.9)), mat_dark))
        for wi in range(12):
            wy = 22.0 - wi * 5.2
            extra_objs.append(make_obj("DeckPortWin", bm_box((sx * 14.1, wy, 14.6), (0.2, 1.1, 0.36)), mat_win))
        # Forward prow armored chevron plates & recessed sensor array pods
        hull_objs.append(make_obj("ProwSidePlate", bm_box((sx * 8.6, 76.0, 9.5), (1.4, 10.5, 4.2)), mat_ti, bevel_w=0.28))
        hull_objs.append(make_obj("ProwSidePlateLow", bm_box((sx * 8.6, 76.0, -8.0), (1.4, 10.5, 3.8)), mat_ti, bevel_w=0.28))
        hull_objs.append(make_obj("BroadsidePod", bm_box((sx * 28.0, -14.0, 6.2), (3.4, 14.0, 2.4)), mat_dark, bevel_w=0.24))
    hull_objs.append(make_obj("BridgeNeck", bm_box((0.0, -22.0, 21.8), (7.6, 16.0, 5.2)), mat_dark, bevel_w=0.40))
    hull_objs.append(make_obj("BridgeHead", bm_box((0.0, -22.0, 28.2), (12.8, 9.4, 3.2)), mat_rep, bevel_w=0.42))
    hull_objs.append(make_obj("BridgeWinBox", bm_box((0.0, -12.6, 28.4), (8.6, 0.9, 1.1)), mat_dark))
    for pi in range(9):
        px = (-0.5 + (pi + 0.5) / 9) * 15.2
        extra_objs.append(make_obj("BridgePane", bm_box((px, -11.9, 28.4), (0.62, 0.35, 0.52)), mat_win))
    for mx in (-5.8, 5.8):
        hull_objs.append(make_obj("CommMast", bm_cylinder_between((mx, -23.0, 31.0), (mx, -24.5, 40.5), 0.78, 0.28, 12), mat_ti))
        hull_objs.append(make_obj("MastCross", bm_box((mx, -23.8, 36.5), (2.4, 0.45, 0.45)), mat_ti))
        extra_objs.append(make_obj("MastBeacon", bm_ellipsoid((mx, -24.6, 40.8), (0.55,) * 3, 10, 6), mat_red_nav))
    hull_objs.append(make_obj("VentralKeel", bm_box((0.0, -6.0, -13.8), (6.8, 34.0, 4.2)), mat_dark, bevel_w=0.45))
    hull_objs.append(make_obj("ShieldDome", bm_ellipsoid((0.0, 16.0, 16.4), (8.2, 8.2, 8.2), 32, 14, half_top=True), mat_ti))

    # Three Colossal 18-Petal Circular Hammerhead Stern Ion Drive Pods (`y = -78 -> glTF z = +78`!)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng_em, (0.0, -78.0, 6.8), 7.8, 18.0, petals=18)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng_em, (-14.8, -76.0, -2.4), 7.2, 17.0, petals=18)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng_em, (14.8, -76.0, -2.4), 7.2, 17.0, petals=18)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_ti, mat_dark, mat_red, deck_z=12.8, ventral_z=-12.2, y_front=52.0, y_back=-58.0, half_w=24.0, bridge_pos=(0.0, -22.0, 31.2), bridge_span=9.5, scale=0.95, seed=201)
    bake_and_export_glb("hammerhead_cruiser", hull_objs, extra_objs, os.path.join(out_path, "hammerhead_cruiser.glb"), res=res)


# ================================================================================================
# 9. CLI ENTRYPOINT
# ================================================================================================

BUILDERS = {
    "ebon_hawk": build_ebon_hawk,
    "s100_stinger": build_s100_stinger,
    "s250_chela_ace": build_s250_chela_ace,
    "aurek_strikefighter": build_aurek_strikefighter,
    "hammerhead_cruiser": build_hammerhead_cruiser,
}


def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--ships", default=",".join(BUILDERS.keys()))
    ap.add_argument("--res", type=int, default=2048)
    args = ap.parse_args(argv)

    os.makedirs(args.out, exist_ok=True)
    for name in [s.strip() for s in args.ships.split(",") if s.strip()]:
        if name not in BUILDERS:
            print(f"[WARN] Unknown ship '{name}'")
            continue
        print(f"=== Building & Cycles-Baking {name} ({args.res}x{args.res} PBR on RX 7900 XTX HIP) ===")
        BUILDERS[name](args.out, res=args.res)


if __name__ == "__main__":
    main()
