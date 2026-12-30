"""
Project Redemption — Headless Blender 4.5 + AMD RX 7900 XTX HIP GPU Cycles-Baked
Custom High-Detail 3D Questgiver Debrief Environments (`build_quest_debrief_areas.py`)

Clean-room original 3951 BBY architectural environments (LEGAL.md / PR-SCL v1.0) for real
multi-beat KOTOR II shot-reverse-shot post-mission questgiver conversations!

Builds and exports into `assets/space_interiors/`:
  1. `debrief_citadel_tsf.glb`     — Telos Citadel Station TSF Docking Bay Overlook
       (clean teal/cyan & brushed gold Republic architecture, curved panoramic viewport onto
       luminous Telos planetary horizon & orbital restoration ring, octagonal TSF holo-desk).
  2. `debrief_ebon_hawk_hold.glb`  — *Ebon Hawk* (`003ebo`) Main Crew Lounge & Circular Holo-Table
       (warm weathered Corellian cream-beige padded bulkheads, crimson trim, circular central
       galaxy/tactical holo-projector table, curved lounge banquette, octagonal corridor arches).
  3. `debrief_dxun_camp.glb`       — Dxun Mandalorian Fortified Jungle Ridge
       (weathered dark beskar/durasteel walls, rain-slick glossy deck plates & puddles,
       camp floodlights & braziers, mossy cliff/jungle canopy rim, docked *Basilisk* War Droid!).
  4. `debrief_nar_shaddaa_dock.glb`— Nar Shaddaa Neon-Lit Grimy Smuggler Landing Pad
       (oil-stained wet durasteel pad, glowing amber/magenta/cyan vertical neon signage towers,
       smuggler cargo stacks, safety railing overlooking luminous neon lower-sector skyline!).
  5. `debrief_areas_manifest.json` — Exact Engine Y-up staging coordinates (`questgiver_pos`,
       `exile_pos`, `companion_positions[2]`, `cam_establishing`, `cam_questgiver_closeup`,
       `cam_exile_closeup`, `cam_companion_closeup`, `lights`, `bounds`, `mesh_stats`).

Coordinate convention (100% aligned with `space_boarding.rs` / `space_quests.rs` via `export_yup=True`):
  Engine +X (Right) | Engine +Y (Up, floor = 0.0) | Engine +Z (Toward Questgiver & Scenic Backdrop)

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" --background --python tools/blender_starships/build_quest_debrief_areas.py -- --out assets/space_interiors --res 2048 --renders <artifact_dir>
"""

import argparse
import json
import math
import os
import sys
import time

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

import bmesh
import bpy
from mathutils import Euler, Matrix, Vector

from build_hero_ships import (
    apply_all_modifiers,
    bm_cylinder_between,
    bm_ellipsoid,
    bm_loft_rings,
    make_emissive_material,
    make_obj,
    reset_scene,
    set_sharp_auto_smooth,
    srgb_to_lin,
)
from build_pirate_freighter_interior import (
    add_box_e,
    add_catenary_cable_e,
    add_cyl_e,
    add_exchange_pod_e,
    add_oil_drum_e,
    add_open_smuggler_crate_e,
    add_organic_oil_puddle_e,
    add_quad_wall_e,
    add_slab_e,
    add_tube_e,
    bake_zone_mesh,
    e2b,
    make_freighter_pbr_mat,
    rot_e_mat3,
)


# ================================================================================================
# 1. SINGLE-SOURCE-OF-TRUTH DEBRIEF ENVIRONMENT COORDINATE MANIFEST (ENGINE Y-UP, METERS)
# ================================================================================================

DEBRIEF_MANIFEST = {
    "version": 1,
    "coord_system": "right_handed_y_up_gltf",
    "units": "meters",
    "areas": {
        "citadel_tsf": {
            "glb_file": "debrief_citadel_tsf.glb",
            "title": "TELOS CITADEL STATION -- TSF DOCKING OVERLOOK",
            "missions": ["TelosExchangeAmbush", "PeragusDebris", "RepublicConvoyEscort"],
            "bounds": {"min": [-6.2, 0.0, -5.8], "max": [6.2, 4.8, 6.2]},
            "questgiver_pos": [0.0, 0.0, 2.20],
            "questgiver_yaw": 3.14159,
            "exile_pos": [0.0, 0.0, -2.20],
            "exile_yaw": 0.0,
            "companion_positions": [[-1.45, 0.0, -3.35], [1.45, 0.0, -3.35]],
            "cam_establishing": {"pos": [-3.95, 2.20, -4.25], "target": [0.35, 1.40, 2.40], "fov_deg": 56.0},
            "cam_questgiver_closeup": {"pos": [1.12, 1.64, -0.45], "target": [0.00, 1.48, 2.20], "fov_deg": 40.0},
            "cam_exile_closeup": {"pos": [-1.12, 1.64, 0.45], "target": [0.00, 1.48, -2.20], "fov_deg": 42.0},
            "cam_companion_closeup": {"pos": [0.85, 1.58, -0.85], "target": [-1.45, 1.45, -3.35], "fov_deg": 42.0},
            "lights": [
                {"id": "cit_overhead_key", "pos": [0.0, 4.25, 0.5], "color": [0.84, 0.96, 1.00], "intensity": 520.0, "radius": 14.0},
                {"id": "cit_holo_glow", "pos": [0.0, 1.35, 0.0], "color": [0.22, 0.88, 1.00], "intensity": 95.0, "radius": 5.0},
                {"id": "cit_window_rim", "pos": [0.0, 2.60, 5.20], "color": [0.44, 0.92, 0.86], "intensity": 340.0, "radius": 12.0},
                {"id": "cit_gold_fill", "pos": [-3.6, 2.80, -2.2], "color": [1.00, 0.86, 0.62], "intensity": 220.0, "radius": 10.0},
            ],
        },
        "ebon_hawk_hold": {
            "glb_file": "debrief_ebon_hawk_hold.glb",
            "title": "EBON HAWK -- MAIN CREW LOUNGE & GALAXY HOLO-TABLE",
            "missions": ["UnknownRegionsVanguard", "ExchangeShadowFleet", "RepublicConvoyEscort"],
            "bounds": {"min": [-5.8, 0.0, -5.8], "max": [5.8, 3.8, 5.8]},
            "questgiver_pos": [0.0, 0.0, 1.95],
            "questgiver_yaw": 3.14159,
            "exile_pos": [0.0, 0.0, -1.95],
            "exile_yaw": 0.0,
            "companion_positions": [[-1.40, 0.0, -3.15], [1.40, 0.0, -3.15]],
            "cam_establishing": {"pos": [-2.85, 1.98, -3.15], "target": [0.45, 1.15, 0.95], "fov_deg": 64.0},
            "cam_questgiver_closeup": {"pos": [1.08, 1.62, -0.55], "target": [0.00, 1.46, 1.95], "fov_deg": 40.0},
            "cam_exile_closeup": {"pos": [-1.08, 1.62, 0.55], "target": [0.00, 1.46, -1.95], "fov_deg": 42.0},
            "cam_companion_closeup": {"pos": [0.85, 1.56, -0.85], "target": [-1.40, 1.44, -3.15], "fov_deg": 42.0},
            "lights": [
                {"id": "eh_ceil_ring", "pos": [0.0, 3.25, 0.0], "color": [1.00, 0.88, 0.72], "intensity": 420.0, "radius": 12.0},
                {"id": "eh_holo_table", "pos": [0.0, 1.28, 0.0], "color": [0.18, 0.86, 1.00], "intensity": 120.0, "radius": 5.5},
                {"id": "eh_lounge_warm", "pos": [3.5, 2.35, 0.8], "color": [1.00, 0.72, 0.42], "intensity": 180.0, "radius": 8.0},
                {"id": "eh_port_fill", "pos": [-3.4, 2.35, -0.8], "color": [0.86, 0.90, 0.96], "intensity": 160.0, "radius": 8.0},
            ],
        },
        "dxun_camp": {
            "glb_file": "debrief_dxun_camp.glb",
            "title": "DXUN -- MANDALORIAN FORTIFIED JUNGLE RIDGE",
            "missions": ["DxunMandalorianRaid", "OnderonBlockade"],
            "bounds": {"min": [-7.5, 0.0, -5.8], "max": [7.5, 6.2, 11.5]},
            "questgiver_pos": [0.0, 0.0, 2.20],
            "questgiver_yaw": 3.14159,
            "exile_pos": [0.0, 0.0, -2.20],
            "exile_yaw": 0.0,
            "companion_positions": [[-1.45, 0.0, -3.35], [1.45, 0.0, -3.35]],
            "cam_establishing": {"pos": [-4.45, 2.35, -4.45], "target": [0.55, 1.55, 3.80], "fov_deg": 58.0},
            "cam_questgiver_closeup": {"pos": [1.15, 1.64, -0.45], "target": [0.00, 1.50, 2.20], "fov_deg": 42.0},
            "cam_exile_closeup": {"pos": [-1.15, 1.64, 0.45], "target": [0.00, 1.50, -2.20], "fov_deg": 42.0},
            "cam_companion_closeup": {"pos": [0.85, 1.58, -0.85], "target": [-1.45, 1.45, -3.35], "fov_deg": 42.0},
            "lights": [
                {"id": "dxun_moon_rim", "pos": [-2.5, 6.20, 6.5], "color": [0.46, 0.86, 0.78], "intensity": 680.0, "radius": 18.0},
                {"id": "dxun_brazier_l", "pos": [-4.1, 1.75, 3.2], "color": [1.00, 0.48, 0.14], "intensity": 280.0, "radius": 9.5},
                {"id": "dxun_brazier_r", "pos": [ 4.1, 1.75, 3.2], "color": [1.00, 0.48, 0.14], "intensity": 280.0, "radius": 9.5},
                {"id": "dxun_pad_flood", "pos": [0.0, 4.80, -3.5], "color": [0.82, 0.90, 0.96], "intensity": 360.0, "radius": 14.0},
            ],
        },
        "nar_shaddaa_dock": {
            "glb_file": "debrief_nar_shaddaa_dock.glb",
            "title": "NAR SHADDAA -- SMUGGLER'S MOON NEON LANDING PAD",
            "missions": ["NarShaddaaConvoy", "NalHuttaYachtHeist"],
            "bounds": {"min": [-6.2, 0.0, -5.8], "max": [6.2, 6.4, 6.5]},
            "questgiver_pos": [0.0, 0.0, 2.20],
            "questgiver_yaw": 3.14159,
            "exile_pos": [0.0, 0.0, -2.20],
            "exile_yaw": 0.0,
            "companion_positions": [[-1.45, 0.0, -3.35], [1.45, 0.0, -3.35]],
            "cam_establishing": {"pos": [-4.20, 2.30, -4.35], "target": [0.40, 1.65, 3.80], "fov_deg": 60.0},
            "cam_questgiver_closeup": {"pos": [1.15, 1.64, -0.45], "target": [0.00, 1.50, 2.20], "fov_deg": 42.0},
            "cam_exile_closeup": {"pos": [-1.15, 1.64, 0.45], "target": [0.00, 1.50, -2.20], "fov_deg": 42.0},
            "cam_companion_closeup": {"pos": [0.85, 1.58, -0.85], "target": [-1.45, 1.45, -3.35], "fov_deg": 42.0},
            "lights": [
                {"id": "ns_neon_magenta", "pos": [-4.0, 3.40, 5.1], "color": [1.00, 0.18, 0.78], "intensity": 420.0, "radius": 14.0},
                {"id": "ns_neon_amber", "pos": [ 4.0, 3.40, 5.1], "color": [1.00, 0.56, 0.12], "intensity": 420.0, "radius": 14.0},
                {"id": "ns_neon_cyan", "pos": [ 0.0, 2.90, 5.5], "color": [0.16, 0.88, 1.00], "intensity": 290.0, "radius": 12.0},
                {"id": "ns_gantry_key", "pos": [ 0.0, 5.05, -0.6], "color": [1.00, 0.80, 0.50], "intensity": 380.0, "radius": 13.0},
            ],
        },
    },
}


# ================================================================================================
# 2. SHARED HELPER: CLEAN EXPORT + GROUPED EMISSIVES + CYCLES BEAUTY RENDER
# ================================================================================================

def group_emissives(extra_objs):
    for eo in extra_objs:
        apply_all_modifiers(eo)
    by_mat = {}
    for eo in extra_objs:
        mname = eo.data.materials[0].name if eo.data.materials else "Emissive_Default"
        by_mat.setdefault(mname, []).append(eo)
    grouped = []
    for mname, group in by_mat.items():
        bpy.ops.object.select_all(action="DESELECT")
        for g in group:
            g.select_set(True)
        head = group[0]
        head.name = mname
        bpy.context.view_layer.objects.active = head
        if len(group) > 1:
            bpy.ops.object.join()
        grouped.append(head)
    return grouped


def finish_and_export_debrief(area_key, arch_objs, prop_objs, extra_objs, out_dir, res=2048, render_dir=None, world_rgb=(0.008, 0.012, 0.022), samples=40):
    t0 = time.time()
    grouped_em = group_emissives(extra_objs)
    hero_arch = bake_zone_mesh(f"{area_key}_Arch", arch_objs, grouped_em, res=res)
    hero_prop = bake_zone_mesh(f"{area_key}_Props", prop_objs, grouped_em, res=min(2048, res))

    export_objs = [hero_arch, hero_prop] + grouped_em
    vert_total, tri_total = 0, 0
    for o in export_objs:
        o.data.calc_loop_triangles()
        vert_total += len(o.data.vertices)
        tri_total += len(o.data.loop_triangles)

    glb_name = DEBRIEF_MANIFEST["areas"][area_key]["glb_file"]
    glb_path = os.path.join(out_dir, glb_name)
    bpy.ops.object.select_all(action="DESELECT")
    for o in export_objs:
        o.select_set(True)
    bpy.ops.export_scene.gltf(
        filepath=glb_path,
        export_format="GLB",
        export_yup=True,
        export_apply=True,
        export_normals=True,
        export_tangents=False,
        export_materials="EXPORT",
        export_image_format="AUTO",
        use_selection=True,
    )
    kb = os.path.getsize(glb_path) // 1024
    print(f"[EXPORTED] {glb_path} ({vert_total} verts, {tri_total} tris, {kb} KB) in {time.time() - t0:.1f}s", flush=True)

    if render_dir:
        render_debrief_preview(area_key, render_dir, world_rgb=world_rgb, samples=samples)

    return {"vertices": vert_total, "triangles": tri_total, "glb_size_kb": kb}


def render_debrief_preview(area_key, render_dir, world_rgb=(0.008, 0.012, 0.022), width=1600, height=900, samples=40):
    os.makedirs(render_dir, exist_ok=True)
    scene = bpy.context.scene
    world = bpy.data.worlds.new(f"World_{area_key}")
    scene.world = world
    world.use_nodes = True
    nt = world.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputWorld")
    bg = nt.nodes.new("ShaderNodeBackground")
    bg.inputs["Color"].default_value = (*world_rgb, 1.0)
    bg.inputs["Strength"].default_value = 1.0
    nt.links.new(bg.outputs["Background"], out.inputs["Surface"])

    adef = DEBRIEF_MANIFEST["areas"][area_key]
    for ldef in adef["lights"]:
        ld = bpy.data.lights.new(ldef["id"], type="POINT")
        ld.color = tuple(ldef["color"])
        ld.energy = float(ldef["intensity"]) * 1.25
        ld.shadow_soft_size = 0.45
        lo = bpy.data.objects.new(ldef["id"], ld)
        lo.location = e2b(*ldef["pos"])
        scene.collection.objects.link(lo)

    scene.render.resolution_x = width
    scene.render.resolution_y = height
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 6
    scene.cycles.diffuse_bounces = 3
    scene.cycles.glossy_bounces = 2
    scene.view_settings.view_transform = "AgX"
    try:
        scene.view_settings.look = "AgX - Medium High Contrast"
    except Exception:
        pass
    scene.view_settings.exposure = 0.30

    cam_d = bpy.data.cameras.new(f"Cam_{area_key}")
    cam_d.clip_start = 0.06
    cam_d.clip_end = 150.0
    cam_o = bpy.data.objects.new(f"Cam_{area_key}", cam_d)
    scene.collection.objects.link(cam_o)
    scene.camera = cam_o

    p = adef["cam_establishing"]
    eye_b, tgt_b = e2b(*p["pos"]), e2b(*p["target"])
    cam_o.location = eye_b
    cam_o.rotation_euler = (tgt_b - eye_b).normalized().to_track_quat("-Z", "Y").to_euler()
    cam_d.lens_unit = "FOV"
    cam_d.angle = math.radians(p["fov_deg"])
    out_png = os.path.join(render_dir, f"verify_debrief_{area_key}.png")
    scene.render.filepath = out_png
    t0 = time.time()
    bpy.ops.render.render(write_still=True)
    print(f"[RENDERED] {out_png} ({width}x{height} @ {samples}spp) in {time.time() - t0:.1f}s", flush=True)


# ================================================================================================
# 3. AREA 1: TELOS CITADEL STATION — TSF DOCKING BAY OVERLOOK (`debrief_citadel_tsf.glb`)
# ================================================================================================

def build_citadel_tsf(out_dir, res=2048, render_dir=None, samples=40):
    reset_scene()
    arch, props, extra = [], [], []

    # Clean Republic Citadel Station 202TEL palette: brushed ivory-titanium, Telos teal, warm Republic gold!
    mat_ivory = make_freighter_pbr_mat("Cit_Ivory", (0.70, 0.72, 0.72), (0.58, 0.61, 0.62), rough=0.38, metal=0.22, rust_amt=0.0, soot_amt=0.06, drip_amt=0.05, wear_amt=0.08, panel_scale=0.65, bevel_rad=0.014, ao_dist=0.75, crevice_dark=0.34, bump_str=0.08)
    mat_teal = make_freighter_pbr_mat("Cit_Teal", (0.14, 0.42, 0.48), (0.10, 0.32, 0.38), rough=0.34, metal=0.45, rust_amt=0.0, soot_amt=0.06, drip_amt=0.05, wear_amt=0.14, panel_scale=0.80, bevel_rad=0.012, ao_dist=0.65, crevice_dark=0.38, bump_str=0.10)
    mat_gold = make_freighter_pbr_mat("Cit_Gold", (0.78, 0.60, 0.25), (0.62, 0.46, 0.18), rough=0.26, metal=0.86, rust_amt=0.0, soot_amt=0.05, drip_amt=0.04, wear_amt=0.10, has_panels=False, bevel_rad=0.010, ao_dist=0.55, crevice_dark=0.35, bump_str=0.06)
    mat_floor = make_freighter_pbr_mat("Cit_Floor", (0.34, 0.39, 0.43), (0.25, 0.30, 0.34), rough=0.26, metal=0.38, rust_amt=0.0, soot_amt=0.08, drip_amt=0.04, wear_amt=0.12, panel_scale=0.75, bevel_rad=0.010, ao_dist=0.65, crevice_dark=0.32, bump_str=0.08)
    mat_dark = make_freighter_pbr_mat("Cit_Dark", (0.12, 0.15, 0.18), (0.08, 0.10, 0.13), rough=0.42, metal=0.62, rust_amt=0.0, soot_amt=0.10, drip_amt=0.05, wear_amt=0.16, has_panels=False, bevel_rad=0.010, ao_dist=0.55, crevice_dark=0.42, bump_str=0.08)
    mat_foliage = make_freighter_pbr_mat("Cit_Foliage", (0.12, 0.44, 0.24), (0.07, 0.28, 0.15), rough=0.58, metal=0.0, rust_amt=0.0, soot_amt=0.04, drip_amt=0.0, wear_amt=0.0, has_panels=False, bevel_rad=0.003, ao_dist=0.35, crevice_dark=0.32, bump_str=0.14)
    mat_bark = make_freighter_pbr_mat("Cit_Bark", (0.28, 0.20, 0.14), (0.18, 0.12, 0.08), rough=0.76, metal=0.0, rust_amt=0.0, soot_amt=0.10, drip_amt=0.05, wear_amt=0.0, has_panels=False, bevel_rad=0.004, ao_dist=0.35, crevice_dark=0.45, bump_str=0.25)
    # Dedicated swirling organic Telos IV planetary surface (deep oceans + verdant restoration continents + cloud wisps, zero metal panel grid!)
    mat_telos_planet = make_freighter_pbr_mat("Telos_PlanetSurface", (0.06, 0.26, 0.38), (0.12, 0.44, 0.36), rough=0.72, metal=0.0, rust_amt=0.42, rust_rgb=(0.68, 0.84, 0.90), rust_hi_rgb=(0.82, 0.94, 0.98), soot_amt=0.10, drip_amt=0.0, wear_amt=0.0, has_panels=False, bevel_rad=0.0, ao_dist=0.1, crevice_dark=0.10, bump_str=0.04)

    em_cyan = make_emissive_material("Emissive_CitHoloCyan", (0.16, 0.88, 1.00), 1.75)
    em_scr = make_emissive_material("Emissive_DimConsoleCyan", (0.14, 0.82, 0.96), 1.45)
    em_gold = make_emissive_material("Emissive_CitGoldStrip", (1.00, 0.78, 0.32), 1.9)
    em_ceil = make_emissive_material("Emissive_CitCeilLight", (0.86, 0.96, 1.00), 2.2)
    em_planet = make_emissive_material("Emissive_TelosAtmo", (0.22, 0.82, 0.96), 1.65)

    # 1. Polished Republic Deck Floor with Circular Gold/Teal Inlay Ring around Holo-Desk
    add_slab_e(arch, "CitFloor", -6.2, 6.2, -0.26, 0.0, -5.8, 5.9, mat_floor, bevel_w=0.014)
    for k in range(32):
        a0, a1 = 2.0 * math.pi * k / 32.0, 2.0 * math.pi * (k + 1) / 32.0
        p0 = (math.cos(a0) * 3.15, 0.005, math.sin(a0) * 3.15)
        p1 = (math.cos(a1) * 3.15, 0.005, math.sin(a1) * 3.15)
        add_cyl_e(arch, f"FloorGoldRing_{k}", p0, p1, 0.042, 0.042, 8, mat_gold)

    # 2. Vaulted Ceiling, Fluted Teal/Ivory Side Walls & Rear Entry Wall (`Z = -5.6`)
    add_slab_e(arch, "CitCeiling", -6.2, 6.2, 4.65, 4.95, -5.8, 5.9, mat_ivory, bevel_w=0.016)
    add_slab_e(arch, "CitRearWall", -6.2, 6.2, 0.0, 4.70, -5.85, -5.50, mat_ivory, bevel_w=0.016)
    # Rear TSF security bulkhead door frame behind Exile & companions!
    add_box_e(arch, "CitRearDoorFrame", (0.0, 1.55, -5.42), (1.75, 1.55, 0.18), (0, 0, 0), mat_teal, bevel_w=0.016)
    add_box_e(arch, "CitRearDoorLeaf", (0.0, 1.48, -5.36), (1.38, 1.45, 0.08), (0, 0, 0), mat_dark, bevel_w=0.014)
    add_box_e(arch, "CitRearDoorGold", (0.0, 1.48, -5.29), (0.08, 1.38, 0.03), (0, 0, 0), mat_gold, bevel_w=0.006)
    for sgn in (-1.0, 1.0):
        add_slab_e(arch, f"CitWall_{int(sgn)}", sgn * 5.95 - (0.28 if sgn < 0 else 0.0), sgn * 5.95 + (0.28 if sgn > 0 else 0.0), 0.0, 4.70, -5.8, 5.9, mat_ivory, bevel_w=0.016)
        add_box_e(arch, f"CitWainscot_{int(sgn)}", (sgn * 5.82, 0.55, 0.0), (0.14, 0.55, 5.65), (0, 0, 0), mat_teal, bevel_w=0.014)
        add_box_e(arch, f"CitGoldRail_{int(sgn)}", (sgn * 5.74, 1.14, 0.0), (0.08, 0.06, 5.65), (0, 0, 0), mat_gold, bevel_w=0.008)
        # Sculpted Republic Pilaster Columns & Recessed Vertical Light Sconces!
        for pz in (-3.6, -0.6, 2.4, 5.2):
            add_box_e(arch, f"CitCol_{int(sgn)}_{int(pz+5)}", (sgn * 5.62, 2.32, pz), (0.32, 2.35, 0.34), (0, 0, 0), mat_teal, bevel_w=0.018)
            add_box_e(arch, f"CitColGold_{int(sgn)}_{int(pz+5)}", (sgn * 5.28, 2.32, pz), (0.05, 2.25, 0.12), (0, 0, 0), mat_gold, bevel_w=0.008)
        # Overhead transverse ceiling arches + luminous ceiling coffer strips!
        for cz in (-3.6, -0.6, 2.4):
            add_box_e(arch, f"CitCeilRib_{int(sgn)}_{int(cz+5)}", (sgn * 3.8, 4.42, cz), (2.2, 0.24, 0.28), (0, 0, 0), mat_teal, bevel_w=0.016)
        add_box_e(extra, f"CitCeilStrip_{int(sgn)}", (sgn * 2.8, 4.60, 0.0), (0.24, 0.03, 4.6), (0, 0, 0), em_ceil, bevel_w=0.0)
    for cz in (-3.6, -0.6, 2.4):
        add_box_e(arch, f"CitCeilSpan_{int(cz+5)}", (0.0, 4.46, cz), (2.0, 0.20, 0.26), (0, 0, 0), mat_ivory, bevel_w=0.016)

    # 3. Panoramic Floor-to-Ceiling Citadel Viewport Wall (`Z = +5.75`) Overlooking Telos Restoration Ring!
    add_slab_e(arch, "CitWinApron", -6.0, 6.0, 0.0, 0.85, 5.55, 5.95, mat_teal, bevel_w=0.016)
    add_slab_e(arch, "CitWinHeader", -6.0, 6.0, 4.10, 4.75, 5.55, 5.95, mat_teal, bevel_w=0.016)
    add_box_e(arch, "CitWinGoldSill", (0.0, 0.88, 5.65), (5.85, 0.07, 0.24), (0, 0, 0), mat_gold, bevel_w=0.010)
    for mx in (-3.8, -1.85, 1.85, 3.8):
        add_box_e(arch, f"CitWinMull_{int(mx*10)}", (mx, 2.48, 5.72), (0.14, 1.66, 0.18), (0, 0, 0), mat_teal, bevel_w=0.012)
        add_box_e(arch, f"CitWinMullGold_{int(mx*10)}", (mx, 2.48, 5.54), (0.04, 1.62, 0.04), (0, 0, 0), mat_gold, bevel_w=0.004)
    # Sculpted Exterior Telos Orbital Restoration Ring & Curved Luminous Planetary Limb Outside Viewport (`Z = +11..+24`)!
    # Curved orbital truss arch + twin glowing restoration ring strips
    for k in range(14):
        t0_r = -1.0 + 2.0 * k / 14.0
        t1_r = -1.0 + 2.0 * (k + 1) / 14.0
        p0 = (t0_r * 10.5, 2.75 - 0.45 * t0_r * t0_r, 12.2 + 1.1 * t0_r * t0_r)
        p1 = (t1_r * 10.5, 2.75 - 0.45 * t1_r * t1_r, 12.2 + 1.1 * t1_r * t1_r)
        add_cyl_e(props, f"TelosOrbitalTruss_{k}", p0, p1, 0.22, 0.22, 8, mat_dark)
        add_cyl_e(extra, f"TelosRingGlow_{k}", (p0[0], p0[1], p0[2] - 0.24), (p1[0], p1[1], p1[2] - 0.24), 0.055, 0.055, 6, em_gold)
    add_box_e(props, "TelosDockSpireL", (-5.2, 1.85, 11.5), (0.65, 2.80, 0.65), (0, 0.2, 0), mat_teal, bevel_w=0.025)
    add_box_e(props, "TelosDockSpireR", ( 5.4, 2.10, 12.6), (0.72, 3.20, 0.72), (0,-0.2, 0), mat_teal, bevel_w=0.025)
    # Curved Telos IV planet body (organic ocean/cloud surface, NO metal tiles!) + glowing cyan atmospheric horizon limb arc!
    bm_pl = bm_ellipsoid(e2b(0.0, -14.8, 22.0), (19.5, 11.5, 16.2), 36, 22)
    props.append(make_obj("TelosPlanetBody", bm_pl, mat_telos_planet, smooth=True))
    for k in range(24):
        t0_p = -1.0 + 2.0 * k / 24.0
        t1_p = -1.0 + 2.0 * (k + 1) / 24.0
        a0 = t0_p * 0.62
        a1 = t1_p * 0.62
        p0 = (math.sin(a0) * 18.5, -14.5 + math.cos(a0) * 16.35, 18.5 + (1.0 - math.cos(a0)) * 3.5)
        p1 = (math.sin(a1) * 18.5, -14.5 + math.cos(a1) * 16.35, 18.5 + (1.0 - math.cos(a1)) * 3.5)
        add_cyl_e(extra, f"TelosAtmoLimb_{k}", p0, p1, 0.16, 0.16, 8, em_planet)

    # 4. Central Octagonal TSF Tactical Holo-Desk (`(0, 0, 0)`, height 0.90m — NEVER blocks speaker faces!)
    add_cyl_e(props, "TsfDeskBase", (0.0, 0.0, 0.0), (0.0, 0.14, 0.0), 0.72, 0.62, 8, mat_dark)
    add_cyl_e(props, "TsfDeskPed",  (0.0, 0.14, 0.0), (0.0, 0.74, 0.0), 0.44, 0.48, 8, mat_teal)
    add_cyl_e(props, "TsfDeskTop",  (0.0, 0.74, 0.0), (0.0, 0.90, 0.0), 0.88, 0.84, 8, mat_ivory)
    add_cyl_e(props, "TsfDeskRim",  (0.0, 0.86, 0.0), (0.0, 0.92, 0.0), 0.90, 0.88, 8, mat_gold)
    add_cyl_e(props, "TsfDeskLens", (0.0, 0.90, 0.0), (0.0, 0.93, 0.0), 0.62, 0.60, 16, mat_dark)
    # Crisp glowing cyan Citadel tactical hologram rings + miniature restoration station core hovering cleanly above table (`Y = 1.02..1.28`)!
    for r_ring, y_ring in ((0.52, 1.04), (0.34, 1.14), (0.16, 1.24)):
        for k in range(24):
            a0, a1 = 2.0 * math.pi * k / 24.0, 2.0 * math.pi * (k + 1) / 24.0
            add_cyl_e(extra, f"TsfHolo_{int(r_ring*100)}_{k}", (math.cos(a0)*r_ring, y_ring, math.sin(a0)*r_ring), (math.cos(a1)*r_ring, y_ring, math.sin(a1)*r_ring), 0.008, 0.008, 6, em_cyan)
    add_cyl_e(extra, "TsfHoloCore", (0.0, 0.98, 0.0), (0.0, 1.30, 0.0), 0.022, 0.008, 8, em_gold)

    # 5. Flanking TSF Security Consoles & Sculpted Citadel Botanical Palm Planters (`X = ±4.6`)
    for sgn in (-1.0, 1.0):
        # Sleek Republic TSF side console with dark recessed monitor well + crisp non-blown-out HUD bars!
        add_box_e(props, f"TsfConsole_{int(sgn)}", (sgn * 4.75, 0.56, 0.85), (0.55, 0.56, 1.25), (0, 0, 0), mat_dark, bevel_w=0.014)
        add_box_e(props, f"TsfConsoleTop_{int(sgn)}", (sgn * 4.65, 1.18, 0.85), (0.48, 0.10, 1.20), (0, 0, sgn * 0.25), mat_teal, bevel_w=0.012)
        add_box_e(props, f"TsfConsoleFrame_{int(sgn)}", (sgn * 4.52, 1.32, 0.85), (0.08, 0.26, 1.04), (0, 0, sgn * 0.25), mat_dark, bevel_w=0.010)
        for bi, bz in enumerate((-0.62, -0.22, 0.22, 0.62)):
            add_box_e(extra, f"TsfHudBar_{int(sgn)}_{bi}", (sgn * 4.43, 1.32, 0.85 + bz), (0.012, 0.14 if bi % 2 == 0 else 0.09, 0.14), (0, 0, sgn * 0.25), em_scr if bi % 2 == 0 else em_gold, bevel_w=0.0)
        # Sleek octagonal Citadel hydroponic planter with sculpted architectural palm/fern fronds (zero blobby spheres!)
        px, pz = sgn * 4.45, 4.15
        add_cyl_e(props, f"CitPlanter_{int(sgn)}", (px, 0.0, pz), (px, 0.68, pz), 0.56, 0.64, 12, mat_ivory)
        add_cyl_e(props, f"CitPlanterRim_{int(sgn)}", (px, 0.64, pz), (px, 0.72, pz), 0.66, 0.66, 12, mat_gold)
        add_cyl_e(props, f"CitSoil_{int(sgn)}", (px, 0.68, pz), (px, 0.71, pz), 0.58, 0.58, 12, mat_bark)
        add_cyl_e(props, f"CitTrunk_{int(sgn)}", (px, 0.68, pz), (px - sgn * 0.06, 1.52, pz - 0.04), 0.09, 0.055, 8, mat_bark)
        for tier, (ty, n_fronds, flen, droop) in enumerate(((1.18, 6, 0.62, 0.38), (1.52, 7, 0.78, 0.22))):
            for fi in range(n_fronds):
                fa = fi * (2.0 * math.pi / n_fronds) + tier * 0.45
                dx, dz = math.cos(fa), math.sin(fa)
                mid = (px - sgn * 0.04 + dx * flen * 0.52, ty + 0.14 - droop * 0.25, pz - 0.02 + dz * flen * 0.52)
                add_box_e(props, f"CitFrond_{int(sgn)}_{tier}_{fi}", mid, (flen * 0.50, 0.018, 0.105), (0.0, -fa, -droop), mat_foliage, bevel_w=0.004)

    return finish_and_export_debrief("citadel_tsf", arch, props, extra, out_dir, res=res, render_dir=render_dir, world_rgb=(0.006, 0.014, 0.024), samples=samples)


# ================================================================================================
# 4. AREA 2: EBON HAWK MAIN CREW LOUNGE & GALAXY HOLO-TABLE (`debrief_ebon_hawk_hold.glb`)
# ================================================================================================

def build_ebon_hawk_hold(out_dir, res=2048, render_dir=None, samples=40):
    reset_scene()
    arch, props, extra = [], [], []

    # Canonical 003EBO Ebon Hawk Main Hold palette: warm Corellian cream-beige, weathered crimson, gunmetal, saddle leather, brass!
    mat_cream = make_freighter_pbr_mat("Ebh_Cream", (0.60, 0.56, 0.48), (0.48, 0.44, 0.37), rough=0.54, metal=0.14, rust_amt=0.14, soot_amt=0.18, drip_amt=0.18, wear_amt=0.14, panel_scale=0.60, bevel_rad=0.014, ao_dist=0.85, crevice_dark=0.48, bump_str=0.16)
    mat_crimson = make_freighter_pbr_mat("Ebh_Crimson", (0.52, 0.15, 0.11), (0.38, 0.10, 0.08), rough=0.48, metal=0.22, rust_amt=0.18, soot_amt=0.20, drip_amt=0.18, wear_amt=0.24, has_panels=False, bevel_rad=0.012, ao_dist=0.65, crevice_dark=0.45, bump_str=0.14)
    mat_metal = make_freighter_pbr_mat("Ebh_Metal", (0.32, 0.34, 0.37), (0.23, 0.25, 0.28), rough=0.42, metal=0.72, rust_amt=0.16, soot_amt=0.22, drip_amt=0.18, wear_amt=0.30, has_panels=False, bevel_rad=0.012, ao_dist=0.70, crevice_dark=0.52, bump_str=0.14)
    mat_floor = make_freighter_pbr_mat("Ebh_Floor", (0.28, 0.28, 0.29), (0.20, 0.20, 0.21), rough=0.50, metal=0.58, rust_amt=0.18, soot_amt=0.24, drip_amt=0.12, wear_amt=0.28, panel_scale=0.70, bevel_rad=0.010, ao_dist=0.75, crevice_dark=0.50, bump_str=0.16)
    mat_leather = make_freighter_pbr_mat("Ebh_Leather", (0.24, 0.14, 0.09), (0.15, 0.085, 0.055), rough=0.52, metal=0.02, rust_amt=0.04, soot_amt=0.16, drip_amt=0.08, wear_amt=0.08, has_panels=False, bevel_rad=0.012, ao_dist=0.45, crevice_dark=0.42, bump_str=0.22)
    mat_brass = make_freighter_pbr_mat("Ebh_Brass", (0.76, 0.56, 0.26), (0.58, 0.40, 0.17), rough=0.28, metal=0.86, rust_amt=0.08, soot_amt=0.12, drip_amt=0.08, wear_amt=0.14, has_panels=False, bevel_rad=0.008, ao_dist=0.45, crevice_dark=0.40, bump_str=0.08)
    mat_dark = make_freighter_pbr_mat("Ebh_Dark", (0.12, 0.13, 0.15), (0.08, 0.09, 0.10), rough=0.58, metal=0.44, rust_amt=0.10, soot_amt=0.26, drip_amt=0.14, wear_amt=0.14, has_panels=False, bevel_rad=0.008, ao_dist=0.50, crevice_dark=0.52, bump_str=0.12)

    em_cyan = make_emissive_material("Emissive_EbhHoloCyan", (0.18, 0.88, 1.00), 2.3)
    em_amber = make_emissive_material("Emissive_EbhAmber", (1.00, 0.62, 0.18), 2.2)
    em_warm = make_emissive_material("Emissive_EbhWarmCeil", (1.00, 0.88, 0.68), 2.4)

    # 1. Octagonal Corellian Main Hold Floor & Vaulted Ribbed Ceiling (`R = 5.5m`, `H = 3.65m`)
    add_cyl_e(arch, "EbhFloor", (0.0, -0.26, 0.0), (0.0, 0.0, 0.0), 6.0, 6.0, 8, mat_floor)
    add_cyl_e(arch, "EbhCeiling", (0.0, 3.62, 0.0), (0.0, 3.92, 0.0), 6.0, 6.0, 8, mat_dark)
    # Central circular Corellian ceiling light halo ring (`Y = 3.50`) + 8 radial ceiling steel girders!
    for k in range(16):
        a0, a1 = 2.0 * math.pi * k / 16.0, 2.0 * math.pi * (k + 1) / 16.0
        add_cyl_e(arch, f"EbhCeilRing_{k}", (math.cos(a0)*2.0, 3.48, math.sin(a0)*2.0), (math.cos(a1)*2.0, 3.48, math.sin(a1)*2.0), 0.12, 0.12, 8, mat_metal)
        add_cyl_e(extra, f"EbhCeilGlow_{k}", (math.cos(a0)*1.86, 3.42, math.sin(a0)*1.86), (math.cos(a1)*1.86, 3.42, math.sin(a1)*1.86), 0.045, 0.045, 8, em_warm)
    for k in range(8):
        ang = (k + 0.5) * math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        # Octagonal bulkhead perimeter walls (`R = 5.35m`) with iconic Corellian quilted wall cushions + crimson trim!
        wall_c = (ca * 5.35, 1.82, sa * 5.35)
        wyaw = -ang + math.pi * 0.5
        add_box_e(arch, f"EbhWall_{k}", wall_c, (2.30, 1.85, 0.18), (0.0, wyaw, 0.0), mat_cream, bevel_w=0.016)
        add_box_e(arch, f"EbhCrimsonBand_{k}", (ca * 5.18, 1.05, sa * 5.18), (2.15, 0.12, 0.05), (0.0, wyaw, 0.0), mat_crimson, bevel_w=0.008)
        # Iconic 003EBO horizontal quilted leather/cream bulkhead padding bolsters on non-door walls!
        if k not in (1, 2, 5, 6):
            for qi, qy in enumerate((1.55, 2.25, 2.90)):
                add_box_e(arch, f"EbhPad_{k}_{qi}", (ca * 5.14, qy, sa * 5.14), (1.72, 0.24, 0.08), (0.0, wyaw, 0.0), mat_cream, bevel_w=0.028)
        # Chamfered structural bulkhead pillar & radial ceiling girder at each octagonal vertex!
        va = k * math.pi * 0.25
        vx, vz = math.cos(va) * 5.25, math.sin(va) * 5.25
        add_box_e(arch, f"EbhPillar_{k}", (vx, 1.80, vz), (0.28, 1.82, 0.28), (0.0, -va, 0.0), mat_metal, bevel_w=0.016)
        add_cyl_e(arch, f"EbhCeilGirder_{k}", (math.cos(va)*2.0, 3.46, math.sin(va)*2.0), (vx, 3.46, vz), 0.14, 0.14, 8, mat_metal)
        # Radial floor tread strip
        add_cyl_e(arch, f"EbhFloorSpoke_{k}", (math.cos(va)*1.2, 0.004, math.sin(va)*1.2), (math.cos(va)*4.9, 0.004, math.sin(va)*4.9), 0.035, 0.035, 6, mat_metal)

    # 2. Iconic *Ebon Hawk* Octagonal Corridor Doorways (`Z = +5.15`, `Z = -5.15`, `X = -5.15`) + Quilted Wall Pads!
    for dtag, dpos, dyaw in (("DoorAft", (0.0, 0.0, 5.02), 0.0), ("DoorFwd", (0.0, 0.0, -5.02), math.pi), ("DoorPort", (-5.02, 0.0, 0.0), math.pi * 0.5)):
        rm = Matrix.Rotation(dyaw, 3, "Y")
        def dl(lx, ly, lz):
            v = rm @ Vector((lx, ly, lz))
            return (dpos[0] + v.x, dpos[1] + v.y, dpos[2] + v.z)
        add_box_e(arch, f"{dtag}_FrameL", dl(-1.15, 1.32, 0.0), (0.18, 1.32, 0.22), (0, dyaw, 0), mat_metal, bevel_w=0.014)
        add_box_e(arch, f"{dtag}_FrameR", dl( 1.15, 1.32, 0.0), (0.18, 1.32, 0.22), (0, dyaw, 0), mat_metal, bevel_w=0.014)
        add_box_e(arch, f"{dtag}_FrameT", dl( 0.00, 2.58, 0.0), (1.32, 0.18, 0.22), (0, dyaw, 0), mat_metal, bevel_w=0.014)
        add_box_e(arch, f"{dtag}_Leaf",   dl( 0.00, 1.24, 0.10), (0.98, 1.24, 0.06), (0, dyaw, 0), mat_dark, bevel_w=0.012)
        add_box_e(arch, f"{dtag}_Stripe", dl( 0.00, 1.24, 0.04), (0.10, 1.18, 0.03), (0, dyaw, 0), mat_crimson, bevel_w=0.006)
        add_box_e(extra, f"{dtag}_Pad",   dl( 1.36, 1.32, -0.10), (0.08, 0.12, 0.02), (0, dyaw, 0), em_cyan, bevel_w=0.0)

    # 3. HERO CENTERPIECE: Iconic Circular *Ebon Hawk* Galaxy Map & Tactical Holo-Table (`(0, 0, 0)`)!
    add_cyl_e(props, "HoloTblBase", (0.0, 0.0, 0.0), (0.0, 0.16, 0.0), 0.78, 0.66, 16, mat_dark)
    add_cyl_e(props, "HoloTblPed",  (0.0, 0.16, 0.0), (0.0, 0.72, 0.0), 0.48, 0.56, 16, mat_metal)
    add_cyl_e(props, "HoloTblDeck", (0.0, 0.72, 0.0), (0.0, 0.90, 0.0), 0.96, 0.92, 24, mat_cream)
    add_cyl_e(props, "HoloTblRim",  (0.0, 0.85, 0.0), (0.0, 0.93, 0.0), 0.98, 0.95, 24, mat_brass)
    add_cyl_e(props, "HoloTblWell", (0.0, 0.90, 0.0), (0.0, 0.93, 0.0), 0.68, 0.66, 24, mat_dark)
    # 6 Corellian brass emitter claws + glowing cyan galaxy map rings & star nodes (`Y = 1.04..1.22`)!
    for k in range(6):
        a = k * math.pi / 3.0
        add_cyl_e(props, f"HoloClaw_{k}", (math.cos(a)*0.68, 0.91, math.sin(a)*0.68), (math.cos(a)*0.60, 1.03, math.sin(a)*0.60), 0.032, 0.018, 8, mat_brass)
    for r_ring, y_ring in ((0.56, 1.04), (0.38, 1.11), (0.20, 1.18)):
        for k in range(24):
            a0, a1 = 2.0 * math.pi * k / 24.0, 2.0 * math.pi * (k + 1) / 24.0
            add_cyl_e(extra, f"GalRing_{int(r_ring*100)}_{k}", (math.cos(a0)*r_ring, y_ring, math.sin(a0)*r_ring), (math.cos(a1)*r_ring, y_ring, math.sin(a1)*r_ring), 0.008, 0.008, 6, em_cyan)
    for ni, (nx, ny, nz) in enumerate(((-0.34, 1.16, 0.22), (0.28, 1.22, 0.14), (0.08, 1.14, -0.32), (-0.18, 1.24, -0.18), (0.42, 1.09, -0.20))):
        props_b = bm_ellipsoid(e2b(nx, ny, nz), (0.026, 0.026, 0.026), 10, 8)
        extra.append(make_obj(f"GalStarNode_{ni}", props_b, em_amber if ni % 2 == 0 else em_cyan, smooth=True))

    # 4. Iconic Curved Corellian Leather Crew Lounge Banquette & Table (`X = +3.5, Z = +0.5`) + Gear Crates (`X = -3.7, Z = +2.8`)!
    for si in range(5):
        a = -0.68 + si * 0.34
        sx, sz = math.cos(a) * 3.85, math.sin(a) * 3.85
        syaw = -a + math.pi * 0.5
        add_box_e(props, f"LoungeBase_{si}", (sx, 0.24, sz), (0.64, 0.24, 0.38), (0, syaw, 0), mat_metal, bevel_w=0.012)
        add_box_e(props, f"LoungeSeat_{si}", (sx, 0.52, sz), (0.62, 0.10, 0.36), (0, syaw, 0), mat_leather, bevel_w=0.022)
        bx, bz = math.cos(a) * 4.22, math.sin(a) * 4.22
        add_box_e(props, f"LoungeBack_{si}", (bx, 0.92, bz), (0.62, 0.34, 0.12), (0, syaw, 0), mat_leather, bevel_w=0.022)
    # Circular Corellian lounge side table
    add_cyl_e(props, "LoungeTblLeg", (2.85, 0.0, 0.0), (2.85, 0.68, 0.0), 0.12, 0.10, 12, mat_metal)
    add_cyl_e(props, "LoungeTblTop", (2.85, 0.68, 0.0), (2.85, 0.76, 0.0), 0.68, 0.68, 20, mat_cream)
    add_box_e(extra, "LoungeGameGlow", (2.85, 0.77, 0.0), (0.30, 0.008, 0.30), (0, 0.4, 0), em_amber, bevel_w=0.0)
    # Port crew supply locker & comms terminal (`X = -3.85, Z = +2.45`)
    add_box_e(props, "EbhSupplyCrate", (-3.75, 0.48, 2.75), (0.72, 0.48, 0.58), (0, 0.32, 0), mat_crimson, bevel_w=0.016)
    add_box_e(props, "EbhWallTerminal", (-4.45, 1.35, -2.25), (0.28, 0.44, 0.64), (0, 0.42, 0), mat_dark, bevel_w=0.012)
    add_box_e(extra, "EbhWallTermScr", (-4.20, 1.44, -2.14), (0.02, 0.22, 0.44), (0, 0.42, 0), em_cyan, bevel_w=0.0)

    return finish_and_export_debrief("ebon_hawk_hold", arch, props, extra, out_dir, res=res, render_dir=render_dir, world_rgb=(0.008, 0.009, 0.014), samples=samples)


# ================================================================================================
# 5. AREA 3: DXUN MANDALORIAN FORTIFIED JUNGLE RIDGE (`debrief_dxun_camp.glb`)
# ================================================================================================

def build_dxun_camp(out_dir, res=2048, render_dir=None, samples=40):
    reset_scene()
    arch, props, extra = [], [], []

    mat_beskar = make_freighter_pbr_mat("Dxn_Beskar", (0.24, 0.27, 0.26), (0.15, 0.17, 0.16), rough=0.44, metal=0.72, rust_amt=0.38, soot_amt=0.40, drip_amt=0.46, wear_amt=0.38, panel_scale=0.65, bevel_rad=0.014, ao_dist=0.95, crevice_dark=0.66, bump_str=0.22)
    mat_deck = make_freighter_pbr_mat("Dxn_RainDeck", (0.18, 0.20, 0.20), (0.11, 0.13, 0.13), rough=0.28, metal=0.58, rust_amt=0.34, soot_amt=0.34, drip_amt=0.20, oil_slick_amt=0.72, wear_amt=0.32, panel_scale=0.55, bevel_rad=0.012, ao_dist=0.85, crevice_dark=0.60, bump_str=0.18)
    mat_puddle = make_freighter_pbr_mat("Dxn_Puddle", (0.022, 0.032, 0.034), (0.012, 0.018, 0.020), rough=0.045, metal=0.16, rust_amt=0.0, soot_amt=0.05, drip_amt=0.0, wear_amt=0.0, has_panels=False, bevel_rad=0.002, ao_dist=0.15, crevice_dark=0.10, bump_str=0.01)
    mat_crimson = make_freighter_pbr_mat("Dxn_MandoRed", (0.46, 0.14, 0.09), (0.30, 0.09, 0.06), rough=0.50, metal=0.34, rust_amt=0.36, soot_amt=0.32, drip_amt=0.42, wear_amt=0.36, has_panels=False, bevel_rad=0.012, ao_dist=0.65, crevice_dark=0.56, bump_str=0.18)
    mat_rock = make_freighter_pbr_mat("Dxn_MossRock", (0.18, 0.24, 0.16), (0.10, 0.14, 0.09), rough=0.84, metal=0.02, rust_amt=0.18, rust_rgb=(0.14, 0.26, 0.12), rust_hi_rgb=(0.20, 0.34, 0.15), soot_amt=0.30, drip_amt=0.40, wear_amt=0.04, has_panels=False, bevel_rad=0.035, ao_dist=1.1, crevice_dark=0.68, bump_str=0.42)
    mat_jungle = make_freighter_pbr_mat("Dxn_Jungle", (0.09, 0.24, 0.14), (0.05, 0.15, 0.09), rough=0.72, metal=0.0, rust_amt=0.0, soot_amt=0.16, drip_amt=0.10, wear_amt=0.0, has_panels=False, bevel_rad=0.012, ao_dist=0.80, crevice_dark=0.50, bump_str=0.28)
    mat_gold = make_freighter_pbr_mat("Dxn_Ochre", (0.58, 0.38, 0.10), (0.40, 0.24, 0.07), rough=0.54, metal=0.30, rust_amt=0.42, soot_amt=0.36, drip_amt=0.38, wear_amt=0.34, has_panels=False, bevel_rad=0.010, ao_dist=0.65, crevice_dark=0.52, bump_str=0.16)

    em_fire = make_emissive_material("Emissive_DxnFire", (1.00, 0.44, 0.08), 3.4)
    em_visor = make_emissive_material("Emissive_BasVisor", (1.00, 0.56, 0.10), 3.0)
    em_flood = make_emissive_material("Emissive_DxnFlood", (0.76, 0.94, 0.90), 2.8)
    em_cyan = make_emissive_material("Emissive_DxnHolo", (0.20, 0.88, 0.96), 2.2)

    # 1. Rain-Slick Mandalorian Fortified Steel Landing Deck + Glossy Rain Puddles + Painted Markings!
    add_slab_e(arch, "DxnPadDeck", -6.4, 6.4, -0.32, 0.0, -5.6, 10.2, mat_deck, bevel_w=0.018)
    for sgn in (-1.0, 1.0):
        add_box_e(arch, f"DxnPadStripe_{int(sgn)}", (sgn * 4.45, 0.005, 2.2), (0.16, 0.005, 6.8), (0, 0, 0), mat_crimson, bevel_w=0.003)
    add_box_e(arch, "DxnPadCross", (0.0, 0.005, 4.4), (4.4, 0.005, 0.16), (0, 0, 0), mat_gold, bevel_w=0.003)
    # Mirror-glossy rainwater puddles catching fire-braziers & Basilisk glow!
    add_organic_oil_puddle_e(arch, "DxnPuddle1", -1.85,  0.65, 1.45, 1.05, 0.9, mat_puddle)
    add_organic_oil_puddle_e(arch, "DxnPuddle2",  2.35,  3.15, 1.55, 1.15, 2.6, mat_puddle)
    add_organic_oil_puddle_e(arch, "DxnPuddle3", -0.65, -2.95, 1.25, 0.85, 4.2, mat_puddle)
    add_organic_oil_puddle_e(arch, "DxnPuddle4",  0.80,  5.60, 1.70, 1.20, 5.8, mat_puddle)

    # 2. Slanted Beskar Fortified Perimeter Walls, Camp Floodlight Towers & Glowing Fire Braziers!
    for sgn in (-1.0, 1.0):
        # Heavy angled Mandalorian armored camp barricade segments
        for wz in (-3.2, 0.2, 3.6, 7.0):
            add_box_e(arch, f"DxnWall_{int(sgn)}_{int(wz+4)}", (sgn * 6.05, 1.35, wz), (0.34, 1.38, 1.55), (0, 0, -sgn * 0.18), mat_beskar, bevel_w=0.024)
            add_box_e(arch, f"DxnWallRib_{int(sgn)}_{int(wz+4)}", (sgn * 5.72, 1.40, wz), (0.14, 1.32, 0.20), (0, 0, -sgn * 0.18), mat_crimson if wz > 1.0 else mat_gold, bevel_w=0.014)
        # Tall floodlight stanchion pole & angled industrial worklight housing
        add_cyl_e(arch, f"DxnLightPole_{int(sgn)}", (sgn * 5.35, 0.0, -0.5), (sgn * 5.35, 4.95, -0.5), 0.11, 0.08, 10, mat_beskar)
        add_box_e(arch, f"DxnFloodHood_{int(sgn)}", (sgn * 5.05, 4.85, -0.5), (0.36, 0.20, 0.42), (0, 0, sgn * 0.48), mat_beskar, bevel_w=0.012)
        add_box_e(extra, f"DxnFloodGlow_{int(sgn)}", (sgn * 4.86, 4.72, -0.5), (0.04, 0.16, 0.34), (0, 0, sgn * 0.48), em_flood, bevel_w=0.0)
        # Mandalorian camp wrought-iron fire-brazier heater (`X = ±4.15, Z = +3.20`) with multi-tongue stylized flame cluster!
        add_cyl_e(props, f"DxnBrazBase_{int(sgn)}", (sgn * 4.15, 0.0, 3.20), (sgn * 4.15, 1.25, 3.20), 0.26, 0.18, 8, mat_beskar)
        add_cyl_e(props, f"DxnBrazBowl_{int(sgn)}", (sgn * 4.15, 1.22, 3.20), (sgn * 4.15, 1.56, 3.20), 0.24, 0.46, 8, mat_crimson)
        for bi in range(6):
            ba = bi * math.pi / 3.0
            add_cyl_e(props, f"DxnBrazCage_{int(sgn)}_{bi}", (sgn * 4.15 + math.cos(ba)*0.40, 1.50, 3.20 + math.sin(ba)*0.40), (sgn * 4.15 + math.cos(ba)*0.44, 1.82, 3.20 + math.sin(ba)*0.44), 0.022, 0.016, 6, mat_beskar)
        # Multi-tongue tapered roaring ember flames!
        for fl_i, (fx, fz, fh, fr) in enumerate(((0.0, 0.0, 0.56, 0.16), (-0.15, 0.10, 0.38, 0.11), (0.14, -0.08, 0.42, 0.12), (0.04, 0.16, 0.34, 0.10), (-0.10, -0.14, 0.36, 0.10))):
            add_cyl_e(extra, f"DxnFlame_{int(sgn)}_{fl_i}", (sgn * 4.15 + fx, 1.50, 3.20 + fz), (sgn * 4.15 + fx * 0.45, 1.50 + fh, 3.20 + fz * 0.45), fr, 0.015, 6, em_visor if fl_i == 0 else em_fire)

    # Rear fortified Mandalorian bunker perimeter wall (`Z = -5.55`) so cam_exile_closeup has an epic backdrop!
    add_box_e(arch, "DxnRearWallL", (-3.55, 1.48, -5.55), (2.25, 1.50, 0.34), (0.16, 0, 0), mat_beskar, bevel_w=0.024)
    add_box_e(arch, "DxnRearWallR", ( 3.55, 1.48, -5.55), (2.25, 1.50, 0.34), (0.16, 0, 0), mat_beskar, bevel_w=0.024)
    add_box_e(arch, "DxnRearArchTop", (0.0, 3.10, -5.55), (2.10, 0.34, 0.42), (0, 0, 0), mat_crimson, bevel_w=0.020)
    for sgn in (-1.0, 1.0):
        add_box_e(arch, f"DxnRearPillar_{int(sgn)}", (sgn * 1.65, 1.65, -5.55), (0.34, 1.65, 0.40), (0, 0, 0), mat_beskar, bevel_w=0.020)
        add_box_e(arch, f"DxnRearBanner_{int(sgn)}", (sgn * 3.10, 1.55, -5.18), (0.52, 0.92, 0.04), (0.16, 0, 0), mat_crimson, bevel_w=0.008)

    # 3. Craggy Displaced Organic Basalt Jungle Cliffs & Layered Tropical Fern Canopy Framing the Ridge!
    def add_craggy_rock_e(target_list, name, center_e, radii_e, seed, mat):
        bm = bmesh.new()
        bmesh.ops.create_icosphere(bm, subdivisions=2, radius=1.0)
        cx, cy, cz = center_e
        rx, ry, rz = radii_e
        for v in bm.verts:
            p = v.co
            # Stratified basalt rock displacement (layered horizontal ledges + rugged crags!)
            n1 = math.sin(p.x * 3.7 + seed) * math.cos(p.y * 4.3 - seed * 0.7)
            n2 = math.sin(p.z * 6.5 + seed * 1.3) * 0.16
            disp = 0.84 + 0.24 * n1 + n2
            ex = cx + p.x * rx * disp
            ey = max(-0.2, cy + p.z * ry * disp)
            ez = cz - p.y * rz * disp
            v.co = e2b(ex, ey, ez)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        target_list.append(make_obj(name, bm, mat, smooth=False))

    rock_specs = [
        (-7.8, 2.0,  5.6, 2.4, 3.2, 3.2, 1.1),
        (-6.9, 1.1,  8.8, 2.2, 2.3, 2.8, 2.4),
        ( 7.8, 2.2,  5.2, 2.6, 3.4, 3.4, 3.7),
        ( 7.2, 1.4,  8.6, 2.4, 2.6, 3.0, 4.9),
        (-4.8, 2.4, 11.6, 3.6, 3.8, 2.6, 5.5),
        ( 5.0, 2.6, 11.8, 3.8, 4.0, 2.8, 6.2),
        ( 0.2, 1.5, 12.8, 5.4, 2.5, 2.2, 7.8),
        ( 0.0, 2.2, -9.2, 7.2, 3.4, 2.6, 8.6),
    ]
    for ri, (rx, ry, rz, sx, sy, sz, rseed) in enumerate(rock_specs):
        add_craggy_rock_e(arch, f"DxnCrag_{ri}", (rx, ry, rz), (sx, sy, sz), rseed, mat_rock)
    # Towering gnarled Dxun jungle trees with arched multi-layered canopy fronds + hanging vines!
    for ti, (tx, tz, th, lean) in enumerate(((-6.6, 8.2, 6.2, 0.28), (6.7, 8.4, 6.5, -0.28), (-3.2, 10.6, 7.0, 0.16), (3.6, 10.8, 6.8, -0.18))):
        top = (tx + lean * 2.4, th, tz - 1.1)
        add_cyl_e(arch, f"DxnTree_{ti}", (tx, 0.0, tz), top, 0.36, 0.15, 8, mat_rock)
        for fi in range(7):
            fa = fi * (2.0 * math.pi / 7.0) + ti * 0.5
            fx, fz = top[0] + math.cos(fa) * 1.45, top[2] + math.sin(fa) * 1.45
            add_box_e(arch, f"DxnFrond_{ti}_{fi}", (fx, top[1] - 0.15 - (fi % 2) * 0.25, fz), (1.75, 0.06, 0.42), (0.0, -fa, -0.26), mat_jungle, bevel_w=0.015)

    # 4. HERO BACKDROP: SCULPTED DOCKED MANDALORIAN *BASILISK* WAR DROID (`X = +1.15, Z = +7.10`, angled `-28 deg`!)
    bx, bz, byaw = 1.15, 7.10, -0.48
    brm = Matrix.Rotation(byaw, 3, "Y")
    def bl(lx, ly, lz):
        v = brm @ Vector((lx, ly, lz))
        return (bx + v.x, ly, bz + v.z)
    # Sculpted tapered lofted armored raptor fuselage (nose-to-tail octagonal armored carapace!)
    bas_sections = [
        (-3.15, 0.32, 0.18, 1.88),
        (-2.35, 0.72, 0.46, 2.02),
        (-1.20, 1.16, 0.68, 2.22),
        ( 0.45, 1.24, 0.72, 2.26),
        ( 1.75, 0.96, 0.58, 2.15),
        ( 2.65, 0.54, 0.36, 2.05),
    ]
    bas_rings = []
    for sz_l, rx_l, ry_l, cy_l in bas_sections:
        ring = []
        for k in range(8):
            a = (k + 0.5) * math.pi * 0.25
            px_l = math.cos(a) * rx_l * (1.08 if math.sin(a) < 0 else 0.92)
            py_l = cy_l + math.sin(a) * ry_l
            ring.append(e2b(*bl(px_l, py_l, sz_l)))
        bas_rings.append(ring)
    props.append(make_obj("BasCarapace", bm_loft_rings(bas_rings, cap_start=True, cap_end=True), mat_beskar, smooth=False))
    # Armored Mandalorian crimson brow cowl, dorsal shark-fin crest & glowing amber optical T-visor sensor!
    add_box_e(props, "BasBrowCowl", bl(0.0, 2.38, -1.95), (0.76, 0.22, 0.88), (0.28, byaw, 0.0), mat_crimson, bevel_w=0.04)
    add_box_e(props, "BasDorsalFin", bl(0.0, 2.98, 0.35), (0.10, 0.42, 1.45), (-0.18, byaw, 0.0), mat_crimson, bevel_w=0.02)
    add_box_e(extra, "BasVisorEye", bl(0.0, 2.14, -2.92), (0.48, 0.075, 0.06), (0.20, byaw, 0.0), em_visor, bevel_w=0.0)
    add_box_e(extra, "BasVisorV",   bl(0.0, 1.98, -3.02), (0.065, 0.16, 0.06), (0.26, byaw, 0.0), em_visor, bevel_w=0.0)
    # Tapered swept Mandalorian raptor wings + side turbine pods + twin heavy rotary cannons + 3-toed mechanical talons!
    for sgn in (-1.0, 1.0):
        # Swept armored wing blade + crimson war-stripe + wingtip stabilizer
        add_box_e(props, f"BasWingIn_{int(sgn)}",  bl(sgn * 1.65, 2.48, 0.25), (0.85, 0.14, 0.96), (0.06, byaw + sgn * 0.24, sgn * 0.34), mat_beskar, bevel_w=0.03)
        add_box_e(props, f"BasWingOut_{int(sgn)}", bl(sgn * 2.75, 2.86, 0.72), (0.88, 0.09, 0.62), (0.10, byaw + sgn * 0.38, sgn * 0.48), mat_crimson, bevel_w=0.02)
        add_cyl_e(props, f"BasTurbine_{int(sgn)}", bl(sgn * 1.42, 2.15, -0.45), bl(sgn * 1.42, 2.15, 1.45), 0.34, 0.28, 12, mat_gold)
        # Heavy shoulder rotary pulse cannon barrel + muzzle brake collar!
        add_cyl_e(props, f"BasGun_{int(sgn)}", bl(sgn * 1.08, 2.34, -0.55), bl(sgn * 1.08, 2.12, -3.55), 0.125, 0.078, 10, mat_beskar)
        add_cyl_e(props, f"BasMuzzle_{int(sgn)}", bl(sgn * 1.08, 2.14, -3.35), bl(sgn * 1.08, 2.11, -3.62), 0.105, 0.105, 10, mat_crimson)
        # Articulated mechanical raptor legs & splayed 3-toed landing talons planted firmly on Y = 0.0!
        add_cyl_e(props, f"BasLegHip_{int(sgn)}", bl(sgn * 1.02, 1.88, 0.10), bl(sgn * 1.56, 1.12, 0.72), 0.24, 0.17, 10, mat_beskar)
        add_cyl_e(props, f"BasLegShin_{int(sgn)}", bl(sgn * 1.56, 1.12, 0.72), bl(sgn * 1.38, 0.22, -0.10), 0.17, 0.12, 10, mat_gold)
        for ti_c, ta in enumerate((-0.45, 0.0, 0.45)):
            t_tip = bl(sgn * 1.38 + math.sin(ta) * 0.48, 0.06, -0.10 - math.cos(ta) * 0.54)
            add_cyl_e(props, f"BasTalon_{int(sgn)}_{ti_c}", bl(sgn * 1.38, 0.18, -0.10), t_tip, 0.075, 0.032, 6, mat_beskar)
        # Smoldering rear thruster bell glow
        add_cyl_e(props, f"BasEng_{int(sgn)}", bl(sgn * 0.62, 2.12, 1.85), bl(sgn * 0.62, 2.12, 2.58), 0.36, 0.28, 12, mat_beskar)
        add_cyl_e(extra, f"BasEngGlow_{int(sgn)}", bl(sgn * 0.62, 2.12, 2.52), bl(sgn * 0.62, 2.12, 2.60), 0.24, 0.24, 12, em_fire)

    # 5. Flanking Mandalorian Tactical Field Crate (crisp holo rings, not blown-out slab!) & Munition Rack
    add_box_e(props, "DxnFieldTable", (3.25, 0.48, 0.65), (0.65, 0.48, 0.95), (0, -0.35, 0), mat_beskar, bevel_w=0.016)
    add_box_e(props, "DxnFieldTop",   (3.25, 0.98, 0.65), (0.58, 0.03, 0.86), (0, -0.35, 0), mat_crimson, bevel_w=0.008)
    for k in range(16):
        a0, a1 = 2.0 * math.pi * k / 16.0, 2.0 * math.pi * (k + 1) / 16.0
        add_cyl_e(extra, f"DxnHoloRing_{k}", (3.25 + math.cos(a0)*0.36, 1.12, 0.65 + math.sin(a0)*0.36), (3.25 + math.cos(a1)*0.36, 1.12, 0.65 + math.sin(a1)*0.36), 0.010, 0.010, 6, em_cyan)
    add_box_e(props, "DxnMunition1", (-4.45, 0.52, -0.45), (0.95, 0.52, 0.72), (0, 0.22, 0), mat_crimson, bevel_w=0.016)
    add_box_e(props, "DxnMunition2", (-4.35, 1.34, -0.52), (0.58, 0.30, 0.48), (0,-0.18, 0), mat_gold, bevel_w=0.012)

    return finish_and_export_debrief("dxun_camp", arch, props, extra, out_dir, res=res, render_dir=render_dir, world_rgb=(0.010, 0.024, 0.024), samples=samples)


# ================================================================================================
# 6. AREA 4: NAR SHADDAA NEON-LIT GRIMY SMUGGLER LANDING PAD (`debrief_nar_shaddaa_dock.glb`)
# ================================================================================================

def build_nar_shaddaa_dock(out_dir, res=2048, render_dir=None, samples=40):
    reset_scene()
    arch, props, extra = [], [], []

    mat_deck = make_freighter_pbr_mat("Ns_WetDeck", (0.20, 0.19, 0.20), (0.12, 0.12, 0.13), rough=0.30, metal=0.56, rust_amt=0.46, soot_amt=0.46, drip_amt=0.25, oil_slick_amt=0.78, wear_amt=0.34, panel_scale=0.58, bevel_rad=0.012, ao_dist=0.90, crevice_dark=0.68, bump_str=0.22)
    mat_puddle = make_freighter_pbr_mat("Ns_Puddle", (0.016, 0.014, 0.020), (0.010, 0.009, 0.014), rough=0.045, metal=0.18, rust_amt=0.0, soot_amt=0.06, drip_amt=0.0, wear_amt=0.0, has_panels=False, bevel_rad=0.002, ao_dist=0.15, crevice_dark=0.12, bump_str=0.01)
    mat_rust = make_freighter_pbr_mat("Ns_RustSteel", (0.28, 0.25, 0.24), (0.18, 0.15, 0.14), rough=0.56, metal=0.60, rust_amt=0.68, soot_amt=0.48, drip_amt=0.55, wear_amt=0.36, panel_scale=0.72, bevel_rad=0.016, ao_dist=0.95, crevice_dark=0.70, bump_str=0.28)
    mat_ochre = make_freighter_pbr_mat("Ns_HazardOchre", (0.64, 0.42, 0.09), (0.44, 0.26, 0.06), rough=0.56, metal=0.24, rust_amt=0.52, soot_amt=0.44, drip_amt=0.48, wear_amt=0.38, has_panels=False, bevel_rad=0.012, ao_dist=0.75, crevice_dark=0.62, bump_str=0.20)
    mat_crimson = make_freighter_pbr_mat("Ns_Exchange", (0.46, 0.14, 0.12), (0.30, 0.09, 0.08), rough=0.52, metal=0.30, rust_amt=0.42, soot_amt=0.38, drip_amt=0.42, wear_amt=0.36, panel_scale=1.0, bevel_rad=0.012, ao_dist=0.65, crevice_dark=0.58, bump_str=0.20)
    mat_teal = make_freighter_pbr_mat("Ns_Teal", (0.20, 0.33, 0.35), (0.13, 0.22, 0.24), rough=0.54, metal=0.28, rust_amt=0.46, soot_amt=0.38, drip_amt=0.44, wear_amt=0.34, panel_scale=1.0, bevel_rad=0.012, ao_dist=0.65, crevice_dark=0.58, bump_str=0.20)
    mat_city = make_freighter_pbr_mat("Ns_Megacity", (0.11, 0.10, 0.13), (0.06, 0.06, 0.08), rough=0.64, metal=0.45, rust_amt=0.24, soot_amt=0.52, drip_amt=0.42, wear_amt=0.14, panel_scale=0.35, bevel_rad=0.030, ao_dist=1.4, crevice_dark=0.72, bump_str=0.22)
    mat_dark = make_freighter_pbr_mat("Ns_Dark", (0.09, 0.09, 0.10), (0.05, 0.05, 0.06), rough=0.74, metal=0.40, rust_amt=0.24, soot_amt=0.62, drip_amt=0.40, wear_amt=0.16, has_panels=False, bevel_rad=0.008, ao_dist=0.65, crevice_dark=0.65, bump_str=0.16)
    mat_brass = make_freighter_pbr_mat("Ns_Brass", (0.50, 0.32, 0.14), (0.34, 0.20, 0.08), rough=0.44, metal=0.76, rust_amt=0.30, soot_amt=0.36, drip_amt=0.28, wear_amt=0.26, has_panels=False, bevel_rad=0.006, ao_dist=0.45, crevice_dark=0.50, bump_str=0.14)

    em_mag = make_emissive_material("Emissive_NsNeonMagenta", (1.00, 0.12, 0.72), 3.4)
    em_amb = make_emissive_material("Emissive_NsNeonAmber", (1.00, 0.52, 0.06), 3.2)
    em_cyn = make_emissive_material("Emissive_NsNeonCyan", (0.12, 0.90, 1.00), 3.0)
    em_wrm = make_emissive_material("Emissive_NsLampWarm", (1.00, 0.78, 0.44), 2.8)

    # 1. Wet Oil-Stained Smuggler Landing Pad + Glossy Neon-Reflecting Puddles + Hazard Edge!
    add_slab_e(arch, "NsPadDeck", -6.0, 6.0, -0.34, 0.0, -5.6, 4.65, mat_deck, bevel_w=0.018)
    add_box_e(arch, "NsPadEdgeHazard", (0.0, 0.006, 4.32), (5.85, 0.006, 0.28), (0, 0, 0), mat_ochre, bevel_w=0.004)
    add_organic_oil_puddle_e(arch, "NsPuddle1", -1.65,  1.25, 1.40, 1.05, 1.2, mat_puddle)
    add_organic_oil_puddle_e(arch, "NsPuddle2",  2.05,  2.15, 1.50, 1.10, 2.9, mat_puddle)
    add_organic_oil_puddle_e(arch, "NsPuddle3", -0.25, -2.45, 1.35, 0.90, 4.7, mat_puddle)

    # 2. Industrial Safety Railing overlooking Nar Shaddaa Lower-Sector Abyss (`Z = +4.48`)!
    for px in (-5.4, -3.6, -1.8, 0.0, 1.8, 3.6, 5.4):
        add_cyl_e(arch, f"NsRailPost_{int(px*10)}", (px, 0.0, 4.48), (px, 1.12, 4.48), 0.042, 0.038, 8, mat_rust)
    for hy in (0.56, 1.08):
        add_cyl_e(arch, f"NsRailBar_{int(hy*10)}", (-5.5, hy, 4.48), (5.5, hy, 4.48), 0.032, 0.032, 8, mat_ochre if hy > 0.8 else mat_rust)

    # 3. Flanking Rusted Blast Wing-Walls, Rear Hangar Entry Bulkhead (`Z = -5.45`), & Overhead Docking Gantry Arch with Dripping Conduits!
    add_slab_e(arch, "NsRearWall", -6.0, 6.0, 0.0, 5.20, -5.85, -5.45, mat_rust, bevel_w=0.020)
    add_box_e(arch, "NsRearDoorFrame", (0.0, 1.55, -5.32), (1.72, 1.55, 0.24), (0, 0, 0), mat_ochre, bevel_w=0.016)
    add_box_e(arch, "NsRearDoorLeaf",  (0.0, 1.48, -5.24), (1.36, 1.46, 0.10), (0, 0, 0), mat_dark, bevel_w=0.014)
    add_box_e(extra, "NsRearDoorNeon", (0.0, 3.28, -5.22), (1.62, 0.10, 0.04), (0, 0, 0), em_cyn, bevel_w=0.0)
    add_box_e(extra, "NsRearNeonStripL", (-3.85, 2.25, -5.38), (0.12, 1.65, 0.04), (0, 0, 0), em_mag, bevel_w=0.0)
    add_box_e(extra, "NsRearNeonStripR", ( 3.85, 2.25, -5.38), (0.12, 1.65, 0.04), (0, 0, 0), em_amb, bevel_w=0.0)
    for sgn in (-1.0, 1.0):
        add_slab_e(arch, f"NsWingWall_{int(sgn)}", sgn * 5.75 - (0.30 if sgn < 0 else 0.0), sgn * 5.75 + (0.30 if sgn > 0 else 0.0), 0.0, 5.20, -5.6, 3.6, mat_rust, bevel_w=0.020)
        add_box_e(arch, f"NsGantryCol_{int(sgn)}", (sgn * 5.35, 2.75, -0.6), (0.38, 2.80, 0.42), (0, 0, 0), mat_rust, bevel_w=0.020)
    add_box_e(arch, "NsGantryBeam", (0.0, 5.38, -0.6), (5.65, 0.34, 0.44), (0, 0, 0), mat_ochre, bevel_w=0.018)
    add_box_e(arch, "NsLampHood", (0.0, 4.98, -0.6), (1.85, 0.12, 0.34), (0, 0, 0), mat_dark, bevel_w=0.012)
    add_box_e(extra, "NsLampGlow", (0.0, 4.86, -0.6), (1.68, 0.022, 0.22), (0, 0, 0), em_wrm, bevel_w=0.0)
    add_catenary_cable_e(arch, "NsCable1", (-5.1, 4.95, -0.6), (5.1, 4.95, -0.6), sag=0.72, radius=0.036, mat=mat_dark)
    add_catenary_cable_e(arch, "NsCable2", (-5.1, 4.85, -0.3), (5.1, 4.85, -0.9), sag=0.88, radius=0.024, mat=mat_brass)

    # 4. HERO BACKDROP: TOWERING NEON VERTICAL SIGNAGE TOWERS & LUMINOUS NAR SHADDAA SKYLINE (`Z = +5.4..+22`)!
    # Two iconic towering vertical glowing neon billboard pylons flanking the landing pad view!
    for sgn, col_a, col_b, x_s, z_s in ((-1.0, em_mag, em_cyn, -4.35, 5.85), (1.0, em_amb, em_mag, 4.45, 6.20)):
        pyaw = -sgn * 0.24
        prm = Matrix.Rotation(pyaw, 3, "Y")
        def pl(lx, ly, lz):
            v = prm @ Vector((lx, ly, lz))
            return (x_s + v.x, ly, z_s + v.z)
        add_box_e(arch, f"NeonPylon_{int(sgn)}", (x_s, 1.80, z_s), (0.68, 4.40, 0.32), (0, pyaw, 0), mat_dark, bevel_w=0.020)
        # Vertical glowing neon side borders + stacked Aurebesh-style geometric glyph bars flush on pylon face!
        for bsgn in (-1.0, 1.0):
            add_box_e(extra, f"NeonBorder_{int(sgn)}_{int(bsgn)}", pl(bsgn * 0.56, 2.35, -0.35), (0.045, 3.10, 0.035), (0, pyaw, 0), col_a, bevel_w=0.0)
        for gi in range(7):
            gy = 0.35 + gi * 0.72
            gw = 0.34 if gi % 2 == 0 else 0.22
            add_box_e(extra, f"NeonGlyphA_{int(sgn)}_{gi}", pl(0.0, gy, -0.36), (gw, 0.10, 0.03), (0, pyaw, 0), col_b if gi % 3 == 0 else col_a, bevel_w=0.0)
            add_box_e(extra, f"NeonGlyphB_{int(sgn)}_{gi}", pl(-0.14, gy + 0.22, -0.36), (0.16, 0.055, 0.03), (0, pyaw, 0), col_a, bevel_w=0.0)

    # Multi-tiered Vertical Megacity Skyscraper Spires rising from below the pad abyss (`Z = +10..+22`)!
    spire_specs = [
        (-9.5,  1.5, 13.5, 2.2, 8.5, 2.2, em_mag),
        (-3.2, -0.5, 16.5, 2.4, 9.2, 2.4, em_cyn),
        ( 2.8,  0.8, 15.2, 2.1, 8.8, 2.1, em_amb),
        ( 9.2,  2.2, 14.0, 2.5, 9.6, 2.5, em_cyn),
        (-0.4, -2.0, 20.5, 3.2, 10.5, 2.8, em_mag),
    ]
    for si, (sx, sy, sz, hx, hy, hz, ncol) in enumerate(spire_specs):
        syaw = 0.12 * (si - 2)
        srm = Matrix.Rotation(syaw, 3, "Y")
        add_box_e(arch, f"CitySpire_{si}", (sx, sy, sz), (hx, hy, hz), (0, syaw, 0), mat_city, bevel_w=0.04)
        # Luminous vertical window ribbons & rooftop neon crown bands flush on each megacity tower!
        for wy in (-2.5, 0.2, 2.4, 4.4):
            wv = srm @ Vector((0.0, wy, -hz - 0.05))
            add_box_e(extra, f"CityWin_{si}_{int(wy+5)}", (sx + wv.x, sy + wv.y, sz + wv.z), (hx * 0.78, 0.14, 0.04), (0, syaw, 0), ncol if wy > 1.5 else em_amb, bevel_w=0.0)
    # Distant staggered moving hover-speeder sky-lane traffic streaks (short glowing dashes at varied depths/heights!)
    traffic_streaks = [
        (-3.4, 1.85, 10.6, 0.85, em_amb),
        ( 0.8, 1.92, 11.4, 1.15, em_amb),
        ( 4.6, 1.78, 10.9, 0.72, em_mag),
        (-2.2, 3.25, 12.2, 1.25, em_cyn),
        ( 2.4, 3.35, 11.8, 0.95, em_cyn),
        (-5.2, 3.12, 12.8, 0.80, em_amb),
        (-0.8, 0.55, 11.2, 0.90, em_mag),
        ( 3.2, 0.45, 12.4, 1.10, em_cyn),
    ]
    for ti, (tx, ty, tz, tlen, tcol) in enumerate(traffic_streaks):
        add_box_e(extra, f"SkyTraffic_{ti}", (tx, ty, tz), (tlen, 0.032, 0.032), (0, 0.04 if ti % 2 == 0 else -0.04, 0), tcol, bevel_w=0.0)
    # Suspended overhead glowing neon docking-bay arch sign hanging over the pad edge (`Z = +4.45, Y = 4.15`)!
    add_box_e(arch, "NsEdgeSignFrame", (0.4, 4.15, 4.45), (1.85, 0.34, 0.10), (0, 0, 0), mat_dark, bevel_w=0.012)
    add_box_e(extra, "NsEdgeSignTop",  (0.4, 4.44, 4.34), (1.72, 0.035, 0.025), (0, 0, 0), em_cyn, bevel_w=0.0)
    add_box_e(extra, "NsEdgeSignBot",  (0.4, 3.86, 4.34), (1.72, 0.035, 0.025), (0, 0, 0), em_mag, bevel_w=0.0)
    for si in range(6):
        add_box_e(extra, f"NsEdgeSignGlyph_{si}", (-0.85 + si * 0.48, 4.15, 4.34), (0.14 if si % 2 == 0 else 0.09, 0.16, 0.025), (0, 0, 0), em_amb if si % 3 == 0 else em_cyn, bevel_w=0.0)

    # 5. Smuggler Cargo Stacks, Pried-Open Glowing Contraband Crate, Oil Drums & Slicing Kiosk (Flanks!)
    pal_proxy = {"rib_rust": mat_rust, "steel_heavy": mat_rust, "soot_dark": mat_dark, "pipe_brass": mat_brass}
    add_exchange_pod_e(props, extra, "NsCrateL1", (-4.45, 0.72, -1.35), (1.75, 1.44, 1.95), 0.16, mat_crimson, mat_ochre, em_amb, pal_proxy)
    add_exchange_pod_e(props, extra, "NsCrateL2", (-4.55, 1.92, -1.20), (1.15, 0.96, 1.25), -0.22, mat_teal, mat_rust, em_cyn, pal_proxy)
    add_open_smuggler_crate_e(props, extra, "NsOpenCrate", (-4.15, 0.44, 1.85), (1.20, 0.88, 1.35), 0.36, mat_teal, mat_ochre, em_amb, pal_proxy)
    add_exchange_pod_e(props, extra, "NsCrateR1", (4.45, 0.68, 0.95), (1.65, 1.36, 1.85), -0.18, mat_teal, mat_rust, em_cyn, pal_proxy)
    add_oil_drum_e(props, "NsDrum1", (4.25, 0.0, 2.85), 0.34, 1.08, mat_ochre, pal_proxy)
    add_oil_drum_e(props, "NsDrum2", (4.85, 0.0, 2.35), 0.34, 1.08, mat_crimson, pal_proxy)
    add_oil_drum_e(props, "NsDrum3Tip", (3.65, 0.0, 3.25), 0.30, 0.98, mat_dark, pal_proxy, tipped=True, yaw=0.72)

    return finish_and_export_debrief("nar_shaddaa_dock", arch, props, extra, out_dir, res=res, render_dir=render_dir, world_rgb=(0.014, 0.008, 0.024), samples=samples)


# ================================================================================================
# 7. CLI ENTRYPOINT
# ================================================================================================

BUILDERS = {
    "citadel_tsf": build_citadel_tsf,
    "ebon_hawk_hold": build_ebon_hawk_hold,
    "dxun_camp": build_dxun_camp,
    "nar_shaddaa_dock": build_nar_shaddaa_dock,
}


def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Bake 4 custom 3D Questgiver Debrief Environments + debrief_areas_manifest.json")
    ap.add_argument("--out", default=os.path.abspath(os.path.join(SCRIPT_DIR, "..", "..", "assets", "space_interiors")))
    ap.add_argument("--res", type=int, default=2048, help="Zone PBR bake resolution (default 2048)")
    ap.add_argument("--only", default="", help="Comma-separated subset: citadel_tsf,ebon_hawk_hold,dxun_camp,nar_shaddaa_dock")
    ap.add_argument("--renders", default="", help="Optional directory to output 1600x900 Cycles verification renders")
    ap.add_argument("--samples", type=int, default=40, help="Cycles samples for verification renders")
    args = ap.parse_args(argv)

    os.makedirs(args.out, exist_ok=True)
    only = {x.strip() for x in args.only.split(",") if x.strip()}
    t_all = time.time()

    manifest = json.loads(json.dumps(DEBRIEF_MANIFEST))
    manifest_path = os.path.join(args.out, "debrief_areas_manifest.json")
    if only and os.path.isfile(manifest_path):
        try:
            with open(manifest_path, "r", encoding="utf-8") as f:
                existing = json.load(f)
            for k in manifest["areas"]:
                if k in existing.get("areas", {}) and "mesh_stats" in existing["areas"][k]:
                    manifest["areas"][k]["mesh_stats"] = existing["areas"][k]["mesh_stats"]
        except Exception:
            pass

    for key, fn in BUILDERS.items():
        if only and key not in only:
            continue
        print(f"=== BUILDING DEBRIEF ENVIRONMENT: {key} ===", flush=True)
        stats = fn(args.out, res=args.res, render_dir=args.renders if args.renders else None, samples=args.samples)
        manifest["areas"][key]["mesh_stats"] = stats

    with open(manifest_path, "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)
    print(f"[MANIFEST] Wrote {manifest_path}", flush=True)
    print(f"[DONE] All requested debrief environments baked in {time.time() - t_all:.1f}s", flush=True)


if __name__ == "__main__":
    main()
