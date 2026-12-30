"""
Project Redemption — Headless Blender 4.5 + AMD RX 7900 XTX HIP GPU Cycles-Baked
Custom 3D Interior Module: Boarded Pirate Cargo Freighter (`build_pirate_freighter_interior.py`)

Clean-room original 3951 BBY architectural design (LEGAL.md / PR-SCL v1.0):
Takes atmospheric inspiration from KOTOR I/II starship interiors (Harbinger, Endar Spire,
G0-T0's Yacht, Ravager) reimagined as a gritty, discolored, oxidized, rusted, soot-streaked,
unkempt Outer Rim pirate cargo freighter!

Builds and exports into `assets/space_interiors/`:
  1. `pirate_freighter_interior.glb` — Unified 5-zone Cycles-baked PBR interior:
       * ZONE A (`Umbilical_Tube`, 1024px): Flexible Ribbed Tactical Boarding Umbilical clamped
         directly onto the freighter's port cockpit airlock collar (corrugated flexing bellows,
         bolted steel/ochre flex-rings, external hydraulic clamping jaws, breached open hatch,
         grated treadplate walkway, tactical amber guide lights & rear Ebon Hawk seal door).
       * ZONE B (`Cockpit_Bridge`, 2048px): Cramped Soot-Streaked Pirate Cockpit (crew of 4)
         with 4 mismatched patched chairs & consoles, recessed retro CRT glowing amber/green
         viewscreens with jagged 3D glass cracks, scorched Flight Recorder terminal, dangling
         power conduits, watertight open 5-pane reinforced armored space viewports + exterior
         battered bow nose, recessed cable floor trench, and armored aft bulkhead airlock
         vestibule with retracted blast-door leaves.
       * ZONE C (`CargoBay_Hull`, 2048px): Massive Unkempt Discolored/Oxidized Cargo Bay hull
         shell with localized shader-baked billowing soot plumes rising above every exhaust
         vent, dark glossy oil-spill floor puddles, recessed central machinery trench with
         sub-deck pipes, weathered yellow lineup deck border markings, and aft loading ramp.
       * ZONE D (`CargoBay_Metalwork`, 2048px): 7 monumental rusted structural arch ribs,
         exposed wall pipe manifolds, exhaust louvers, elevated port/starboard catwalks with
         ladders & jury-rigged bent pirate railing, overhead industrial floodlight cages, and
         jury-rigged overhead gantry cargo crane with dangling festoon power cables.
       * ZONE E (`CargoBay_Props`, 2048px): Mismatched Exchange/Czerka/smuggler crates with
         diagonal structural braces & open salvage crate, leaky oil/fuel drums (one tipped),
         pirate salvage workbench, slung tilted Exchange cargo pod hanging from the crane,
         and 8 caged blinking red/amber hazard beacons.
  2. `pirate_blast_door.glb` — Optional standalone closed heavy armored blast-door leaf pair
       centered at `(0, 0, 0)` for animated opening/closing at `cockpit_door_pos`.
  3. `layout_manifest.json` — Millimeter-accurate Engine Y-up coordinate manifest matching
       `docs/SPACE_MISSIONS_MASTER_DESIGN.md` Section 4.2 (`umbilical_entry_pos`,
       `player_spawn_pos`, `party_spawn_positions[2]`, `cockpit_bounds`, `cockpit_door_pos`,
       `cargo_bay_bounds`, `leader_pos`, `crew_lineup_positions[5]`, `walkable_aabbs`,
       `camera_presets`, `lights`, `mesh_stats`).

Coordinate convention (100% aligned with `space_models.rs` / `redeemed_glb.rs` via `export_yup=True`):
  Engine +X (Starboard / Right)  = Blender +X -> glTF +X
  Engine +Y (Up, deck floor = 0) = Blender +Z -> glTF +Y
  Engine -Z (Forward / Bow)      = Blender +Y -> glTF -Z
  Engine +Z (Aft / Cargo Bay)    = Blender -Y -> glTF +Z

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" --background --python tools/blender_starships/build_pirate_freighter_interior.py -- --out assets/space_interiors --res 2048 --renders <artifact_dir>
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
    bm_loft_rings,
    make_emissive_material,
    make_obj,
    reset_scene,
    set_sharp_auto_smooth,
    srgb_to_lin,
)


# ================================================================================================
# 1. SINGLE-SOURCE-OF-TRUTH ARCHITECTURAL & GAMEPLAY COORDINATE MANIFEST (ENGINE Y-UP, METERS)
#    Strictly aligned with `docs/SPACE_MISSIONS_MASTER_DESIGN.md` Section 4.2 schema!
# ================================================================================================

UMBILICAL_Z = -3.45
UMBILICAL_X_START = -11.40
UMBILICAL_X_END = -3.60

COCKPIT_MIN = [-3.60, 0.0, -8.60]
COCKPIT_MAX = [3.60, 3.45, -1.40]
COCKPIT_DOOR_POS = [0.0, 0.0, -1.40]

AIRLOCK_Z_START = -1.40
AIRLOCK_Z_END = 1.10

CARGO_MIN = [-8.80, 0.0, 1.10]
CARGO_MAX = [8.80, 7.40, 21.50]

LAYOUT_MANIFEST = {
    "version": 1,
    "coord_system": "right_handed_y_up_gltf",
    "axes": {"right": "+X", "up": "+Y", "forward_bow": "-Z", "aft_cargo": "+Z"},
    "units": "meters",
    "glb_file": "pirate_freighter_interior.glb",
    "glb_blast_door": "pirate_blast_door.glb",
    "glb_files": {
        "primary": "pirate_freighter_interior.glb",
        "blast_door_optional": "pirate_blast_door.glb",
    },
    "umbilical_entry_pos": [-10.20, 0.0, UMBILICAL_Z],
    "umbilical_bounds": {
        "min": [UMBILICAL_X_START, 0.0, -4.95],
        "max": [UMBILICAL_X_END, 2.75, -1.95],
    },
    "party_select_pos": [-5.20, 0.0, UMBILICAL_Z],
    "player_spawn_pos": [-6.60, 0.0, UMBILICAL_Z],
    "party_spawn_positions": [
        [-8.30, 0.0, UMBILICAL_Z - 0.58],
        [-8.30, 0.0, UMBILICAL_Z + 0.58],
    ],
    "cockpit_bounds": {"min": COCKPIT_MIN, "max": COCKPIT_MAX},
    "cockpit_door_pos": COCKPIT_DOOR_POS,
    "flight_recorder_pos": [2.25, 0.0, -2.20],
    "airlock_bounds": {"min": [-2.25, 0.0, AIRLOCK_Z_START], "max": [2.25, 3.05, AIRLOCK_Z_END]},
    "cargo_bay_bounds": {"min": CARGO_MIN, "max": CARGO_MAX},
    "cargo_entry_player_pos": [0.0, 0.0, 4.90],
    "cargo_entry_party_positions": [
        [-1.65, 0.0, 3.85],
        [1.65, 0.0, 3.85],
    ],
    "leader_pos": [0.0, 0.0, 10.60],
    "crew_lineup_positions": [
        [-3.80, 0.0, 12.00],
        [-1.90, 0.0, 12.60],
        [0.00, 0.0, 13.00],
        [1.90, 0.0, 12.60],
        [3.80, 0.0, 12.00],
    ],
    "walkable_aabbs": [
        {"name": "umbilical_tube", "min": [-10.80, 0.0, -4.35], "max": [-3.40, 2.50, -2.55]},
        {"name": "cockpit_deck", "min": [-3.40, 0.0, -5.00], "max": [1.80, 3.20, -1.40]},
        {"name": "cockpit_aisle", "min": [-0.55, 0.0, -6.00], "max": [0.55, 3.20, -4.80]},
        {"name": "aft_corridor", "min": [-1.20, 0.0, -1.40], "max": [1.20, 2.65, 1.30]},
        {"name": "cargo_bay_entry", "min": [-4.20, 0.0, 1.10], "max": [4.20, 7.00, 5.20]},
        {"name": "cargo_bay_deck", "min": [-4.80, 0.0, 5.00], "max": [4.80, 7.00, 15.60]},
    ],
    "camera_presets": {
        "umbilical_breach": {
            "pos": [-9.65, 1.56, UMBILICAL_Z],
            "target": [-1.20, 1.38, -4.25],
            "fov_deg": 60.0,
        },
        "cockpit_overview": {
            "pos": [2.20, 2.02, -2.05],
            "target": [-1.15, 1.28, -6.25],
            "fov_deg": 64.0,
        },
        "cockpit_to_airlock": {
            "pos": [-0.15, 1.78, -5.65],
            "target": [0.00, 1.48, 5.20],
            "fov_deg": 60.0,
        },
        "cargo_bay_wide": {
            "pos": [-4.55, 4.15, 1.95],
            "target": [0.65, 1.80, 14.30],
            "fov_deg": 66.0,
        },
        "leader_closeup": {
            "pos": [-1.30, 1.64, 7.85],
            "target": [0.00, 1.52, 10.75],
            "fov_deg": 45.0,
        },
        "force_sight_lineup": {
            "pos": [0.00, 2.08, 4.65],
            "target": [0.00, 1.50, 12.60],
            "fov_deg": 62.0,
        },
    },
    "lights": [
        # Umbilical emergency amber/red tactical lighting
        {"id": "umb_mid", "pos": [-8.40, 2.25, UMBILICAL_Z - 0.15], "color": [1.0, 0.52, 0.18], "intensity": 105.0, "radius": 6.5, "kind": "static"},
        {"id": "umb_breach", "pos": [-4.35, 2.22, UMBILICAL_Z], "color": [1.0, 0.24, 0.10], "intensity": 135.0, "radius": 6.0, "kind": "blinking_hazard"},
        # Cockpit dim sickly fluorescent + warm amber console bounce
        {"id": "cockpit_overhead", "pos": [0.0, 3.05, -4.40], "color": [0.80, 0.88, 0.76], "intensity": 175.0, "radius": 8.0, "kind": "static"},
        {"id": "cockpit_consoles", "pos": [0.0, 1.48, -7.20], "color": [1.0, 0.62, 0.18], "intensity": 95.0, "radius": 5.5, "kind": "static"},
        {"id": "cockpit_port_glow", "pos": [-2.40, 1.55, -5.50], "color": [0.22, 0.90, 0.45], "intensity": 38.0, "radius": 3.8, "kind": "static"},
        {"id": "airlock_lamp", "pos": [0.0, 2.75, -0.15], "color": [1.0, 0.56, 0.22], "intensity": 120.0, "radius": 5.5, "kind": "static"},
        # Cargo Bay industrial sodium-amber & cool rim floodlights
        {"id": "cargo_fwd_flood", "pos": [0.0, 6.20, 4.20], "color": [0.96, 0.80, 0.56], "intensity": 660.0, "radius": 14.0, "kind": "static"},
        {"id": "cargo_lineup_key", "pos": [0.0, 6.20, 10.60], "color": [1.00, 0.84, 0.58], "intensity": 940.0, "radius": 15.0, "kind": "static"},
        {"id": "cargo_lineup_fill_l", "pos": [-4.60, 4.10, 11.40], "color": [0.64, 0.82, 0.88], "intensity": 340.0, "radius": 11.0, "kind": "static"},
        {"id": "cargo_lineup_fill_r", "pos": [4.60, 4.10, 11.40], "color": [1.00, 0.66, 0.30], "intensity": 340.0, "radius": 11.0, "kind": "static"},
        {"id": "cargo_aft_flood", "pos": [0.0, 6.15, 17.60], "color": [0.84, 0.74, 0.56], "intensity": 540.0, "radius": 14.0, "kind": "static"},
        # Vivid Blinking Industrial Hazard Beacons (strong localized crimson/amber splashes on rusted ribs!)
        {"id": "beacon_airlock_l", "pos": [-2.10, 3.35, 1.50], "color": [1.0, 0.10, 0.06], "intensity": 130.0, "radius": 6.0, "kind": "blinking_hazard"},
        {"id": "beacon_airlock_r", "pos": [2.10, 3.35, 1.50], "color": [1.0, 0.10, 0.06], "intensity": 130.0, "radius": 6.0, "kind": "blinking_hazard"},
        {"id": "beacon_mid_l", "pos": [-7.75, 3.65, 8.00], "color": [1.0, 0.44, 0.06], "intensity": 150.0, "radius": 7.0, "kind": "blinking_hazard"},
        {"id": "beacon_mid_r", "pos": [7.75, 3.65, 8.00], "color": [1.0, 0.44, 0.06], "intensity": 150.0, "radius": 7.0, "kind": "blinking_hazard"},
        {"id": "beacon_aft_l", "pos": [-7.75, 3.65, 14.00], "color": [1.0, 0.10, 0.06], "intensity": 165.0, "radius": 7.0, "kind": "blinking_hazard"},
        {"id": "beacon_aft_r", "pos": [7.75, 3.65, 14.00], "color": [1.0, 0.10, 0.06], "intensity": 165.0, "radius": 7.0, "kind": "blinking_hazard"},
        {"id": "beacon_crane", "pos": [4.80, 6.38, 14.60], "color": [1.0, 0.48, 0.08], "intensity": 165.0, "radius": 7.5, "kind": "blinking_hazard"},
        {"id": "beacon_ramp", "pos": [0.00, 5.72, 20.65], "color": [1.0, 0.10, 0.06], "intensity": 190.0, "radius": 8.0, "kind": "blinking_hazard"},
    ],
}


# ================================================================================================
# 2. ENGINE Y-UP <-> BLENDER Z-UP GEOMETRY PRIMITIVE HELPERS
# ================================================================================================

def e2b(x, y, z):
    """Converts Engine Y-up `(ex, ey, ez)` -> Blender Z-up `(bx, by, bz) = (ex, -ez, ey)`."""
    return Vector((float(x), -float(z), float(y)))


def v_e2b(v):
    return Vector((v.x, -v.z, v.y))


def rot_e_mat3(rot_e):
    """Unambiguous Engine Y-up rotation matrix: roll_z -> local pitch_x -> world yaw_y."""
    pitch, yaw, roll = rot_e
    return (
        Matrix.Rotation(yaw, 3, "Y")
        @ Matrix.Rotation(pitch, 3, "X")
        @ Matrix.Rotation(roll, 3, "Z")
    )


def rot_e_to_blender_mat4(rot_e):
    """Converts Engine `(pitch_x, yaw_y, roll_z)` into exact Blender 4x4 basis matrix."""
    ex_m = rot_e_mat3(rot_e)
    bx_axis = v_e2b(ex_m @ Vector((1, 0, 0)))
    by_axis = v_e2b(ex_m @ Vector((0, 0, -1)))
    bz_axis = v_e2b(ex_m @ Vector((0, 1, 0)))
    return Matrix((
        (bx_axis.x, by_axis.x, bz_axis.x, 0.0),
        (bx_axis.y, by_axis.y, bz_axis.y, 0.0),
        (bx_axis.z, by_axis.z, bz_axis.z, 0.0),
        (0.0, 0.0, 0.0, 1.0),
    ))


def add_box_e(objs, name, center_e, half_size_e, rot_e=(0.0, 0.0, 0.0), mat=None, bevel_w=0.014, bevel_seg=1):
    """Solid beveled box specified in Engine Y-up `(ex, ey, ez)` with half-extents `(hx, hy, hz)`."""
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=2.0)
    rot_b = rot_e_to_blender_mat4(rot_e)
    scale_m = Matrix.Diagonal((half_size_e[0], half_size_e[2], half_size_e[1], 1.0))
    xf = Matrix.Translation(e2b(*center_e)) @ rot_b @ scale_m
    bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
    obj = make_obj(name, bm, mat, smooth=True, bevel_w=bevel_w, bevel_seg=bevel_seg)
    objs.append(obj)
    return obj


def add_slab_e(objs, name, x0, x1, y0, y1, z0, z1, mat, bevel_w=0.012, bevel_seg=1):
    cx, cy, cz = (x0 + x1) * 0.5, (y0 + y1) * 0.5, (z0 + z1) * 0.5
    hx, hy, hz = abs(x1 - x0) * 0.5, abs(y1 - y0) * 0.5, abs(z1 - z0) * 0.5
    if hx < 1e-4 or hy < 1e-4 or hz < 1e-4:
        return None
    return add_box_e(objs, name, (cx, cy, cz), (hx, hy, hz), (0.0, 0.0, 0.0), mat, bevel_w=bevel_w, bevel_seg=bevel_seg)


def add_cyl_e(objs, name, p0_e, p1_e, r0, r1=None, segs=14, mat=None, bevel_w=0.0):
    if r1 is None:
        r1 = r0
    bm = bm_cylinder_between(e2b(*p0_e), e2b(*p1_e), r0, r1, segs=segs, cap=True)
    obj = make_obj(name, bm, mat, smooth=True, bevel_w=bevel_w, bevel_seg=1)
    objs.append(obj)
    return obj


def add_tube_e(objs, name, pts_e, radius, segs=10, mat=None, cap=True):
    pts = [e2b(*p) for p in pts_e]
    t0 = (pts[1] - pts[0]).normalized()
    ref = Vector((0, 0, 1)) if abs(t0.z) < 0.88 else Vector((1, 0, 0))
    u = t0.cross(ref).normalized()
    v = t0.cross(u).normalized()
    rings = []
    for i, p in enumerate(pts):
        if i == 0:
            t = t0
        elif i == len(pts) - 1:
            t = (p - pts[-2]).normalized()
        else:
            t = (pts[i + 1] - pts[i - 1]).normalized()
        u = u - t * u.dot(t)
        if u.length_squared < 1e-6:
            ref2 = Vector((0, 0, 1)) if abs(t.z) < 0.88 else Vector((1, 0, 0))
            u = t.cross(ref2).normalized()
        else:
            u.normalize()
        v = t.cross(u).normalized()
        ring = []
        for k in range(segs):
            a = 2.0 * math.pi * k / segs
            ring.append(p + (u * math.cos(a) + v * math.sin(a)) * radius)
        rings.append(ring)
    obj = make_obj(name, bm_loft_rings(rings, cap_start=cap, cap_end=cap), mat, smooth=True)
    objs.append(obj)
    return obj


def add_catenary_cable_e(objs, name, p0_e, p1_e, sag, radius, mat, steps=12, segs=8):
    p0, p1 = Vector(p0_e), Vector(p1_e)
    pts = []
    for i in range(steps + 1):
        t = i / float(steps)
        p = p0.lerp(p1, t)
        p.y -= sag * 4.0 * t * (1.0 - t)
        pts.append((p.x, p.y, p.z))
    return add_tube_e(objs, name, pts, radius, segs=segs, mat=mat, cap=True)


def add_solid_annular_tube_e(objs, name, stations, mat, smooth=False):
    bm = bmesh.new()
    n = len(stations[0][0])
    in_rings, out_rings = [], []
    for inner_pts, outer_pts in stations:
        in_rings.append([bm.verts.new(e2b(*p)) for p in inner_pts])
        out_rings.append([bm.verts.new(e2b(*p)) for p in outer_pts])
    bm.verts.ensure_lookup_table()
    for s in range(len(stations) - 1):
        o0, o1 = out_rings[s], out_rings[s + 1]
        i0, i1 = in_rings[s], in_rings[s + 1]
        for k in range(n):
            kn = (k + 1) % n
            bm.faces.new((o0[k], o0[kn], o1[kn], o1[k]))
            bm.faces.new((i0[kn], i0[k], i1[k], i1[kn]))
    for k in range(n):
        kn = (k + 1) % n
        bm.faces.new((out_rings[0][kn], out_rings[0][k], in_rings[0][k], in_rings[0][kn]))
        bm.faces.new((out_rings[-1][k], out_rings[-1][kn], in_rings[-1][kn], in_rings[-1][k]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=smooth)
    objs.append(obj)
    return obj


def add_quad_wall_e(objs, name, p00_e, p10_e, p11_e, p01_e, thick, mat, bevel_w=0.012):
    """Builds a watertight solid wall panel from 4 Engine Y-up corners extruded along its normal by `thick`."""
    c00, c10, c11, c01 = e2b(*p00_e), e2b(*p10_e), e2b(*p11_e), e2b(*p01_e)
    n = (c10 - c00).cross(c01 - c00).normalized()
    bm = bmesh.new()
    f0 = [bm.verts.new(p) for p in (c00, c10, c11, c01)]
    f1 = [bm.verts.new(p + n * thick) for p in (c00, c10, c11, c01)]
    bm.faces.new(f0)
    bm.faces.new(list(reversed(f1)))
    for i in range(4):
        j = (i + 1) % 4
        bm.faces.new((f0[i], f1[i], f1[j], f0[j]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True, bevel_w=bevel_w, bevel_seg=1)
    objs.append(obj)
    return obj


# ================================================================================================
# 3. GRITTY PIRATE FREIGHTER CYCLES PBR SHADER (HEAVY RUST, BILLOWING SOOT PLUMES, OIL SLICKS!)
# ================================================================================================

def make_freighter_pbr_mat(
    name,
    base_rgb,
    alt_rgb,
    rough=0.58,
    metal=0.35,
    rust_amt=0.58,
    rust_rgb=(0.36, 0.135, 0.042),
    rust_hi_rgb=(0.48, 0.20, 0.06),
    soot_amt=0.54,
    drip_amt=0.55,
    oil_slick_amt=0.0,
    wear_amt=0.32,
    panel_scale=0.55,
    has_panels=True,
    bevel_rad=0.014,
    ao_dist=0.95,
    crevice_dark=0.78,
    bump_str=0.34,
    height_soot_z=None,
    soot_plumes_e=None,
):
    """
    Gritty 3951 BBY Outer Rim Pirate Freighter Cycles shader:
      * Triplanar riveted KOTOR bulkhead armor plates with uneven oxidized discoloration
      * Heavy vertical gravity-driven oil & rust drip streaks (along Blender Z = Engine Y!)
      * Two-tone ferric orange/burnt-umber rust & oxidation patches (high rough, low metal)
      * Localized organic billowing soot plumes rising above exhaust vents & scorched panels!
      * Heavy ray-traced Ambient Occlusion crevice carbon/oil pooling
      * Optional glossy dark oil-slick floor puddles (roughness dips to 0.12!)
      * Chipped bare-steel edge wear & Cycles ShaderNodeBevel + corroded pitting normal map!
    """
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    tex_coord = nt.nodes.new("ShaderNodeTexCoord")
    geom = nt.nodes.new("ShaderNodeNewGeometry")

    # 1. Ray-traced Ambient Occlusion (16 samples)
    ao = nt.nodes.new("ShaderNodeAmbientOcclusion")
    ao.name = "ILM_AO"
    ao.samples = 16
    ao.inputs["Distance"].default_value = ao_dist

    # 2. Multi-scale weathered grime & corrosion noise
    n_macro = nt.nodes.new("ShaderNodeTexNoise")
    n_macro.inputs["Scale"].default_value = panel_scale * 1.45
    n_macro.inputs["Detail"].default_value = 11.0
    n_macro.inputs["Roughness"].default_value = 0.68
    n_macro.inputs["Distortion"].default_value = 0.35
    nt.links.new(tex_coord.outputs["Object"], n_macro.inputs["Vector"])

    n_micro = nt.nodes.new("ShaderNodeTexNoise")
    n_micro.inputs["Scale"].default_value = panel_scale * 13.0
    n_micro.inputs["Detail"].default_value = 9.0
    n_micro.inputs["Roughness"].default_value = 0.68
    nt.links.new(tex_coord.outputs["Object"], n_micro.inputs["Vector"])

    # Heavy vertical gravity-driven rust & oil drip streaks (Blender Z = Engine Up)
    map_drip = nt.nodes.new("ShaderNodeMapping")
    map_drip.inputs["Scale"].default_value = (panel_scale * 4.2, panel_scale * 4.2, panel_scale * 0.36)
    nt.links.new(tex_coord.outputs["Object"], map_drip.inputs["Vector"])

    n_drip = nt.nodes.new("ShaderNodeTexNoise")
    n_drip.inputs["Scale"].default_value = 2.6
    n_drip.inputs["Detail"].default_value = 12.0
    n_drip.inputs["Roughness"].default_value = 0.72
    n_drip.inputs["Distortion"].default_value = 0.25
    nt.links.new(map_drip.outputs["Vector"], n_drip.inputs["Vector"])

    # 3. Triplanar Industrial Bulkhead Panels (crisp discolored riveted plates!)
    seam_height_sock = None
    if has_panels:
        norm_obj = nt.nodes.new("ShaderNodeVectorTransform")
        norm_obj.vector_type = "NORMAL"
        norm_obj.convert_from = "WORLD"
        norm_obj.convert_to = "OBJECT"
        nt.links.new(geom.outputs["Normal"], norm_obj.inputs["Vector"])
        sep_n = nt.nodes.new("ShaderNodeSeparateXYZ")
        nt.links.new(norm_obj.outputs["Vector"], sep_n.inputs["Vector"])

        def _tw(sock):
            ab = nt.nodes.new("ShaderNodeMath")
            ab.operation = "ABSOLUTE"
            nt.links.new(sock, ab.inputs[0])
            pw = nt.nodes.new("ShaderNodeMath")
            pw.operation = "POWER"
            pw.inputs[1].default_value = 8.0
            nt.links.new(ab.outputs[0], pw.inputs[0])
            return pw.outputs[0]

        wx_r, wy_r, wz_r = _tw(sep_n.outputs["X"]), _tw(sep_n.outputs["Y"]), _tw(sep_n.outputs["Z"])
        wxy = nt.nodes.new("ShaderNodeMath")
        wxy.operation = "ADD"
        nt.links.new(wx_r, wxy.inputs[0])
        nt.links.new(wy_r, wxy.inputs[1])
        wsum = nt.nodes.new("ShaderNodeMath")
        wsum.operation = "ADD"
        nt.links.new(wxy.outputs[0], wsum.inputs[0])
        nt.links.new(wz_r, wsum.inputs[1])
        wsafe = nt.nodes.new("ShaderNodeMath")
        wsafe.operation = "MAXIMUM"
        wsafe.inputs[1].default_value = 1e-5
        nt.links.new(wsum.outputs[0], wsafe.inputs[0])

        def _nw(ws):
            d = nt.nodes.new("ShaderNodeMath")
            d.operation = "DIVIDE"
            nt.links.new(ws, d.inputs[0])
            nt.links.new(wsafe.outputs[0], d.inputs[1])
            return d.outputs[0]

        wx, wy, wz = _nw(wx_r), _nw(wy_r), _nw(wz_r)
        sep_p = nt.nodes.new("ShaderNodeSeparateXYZ")
        nt.links.new(tex_coord.outputs["Object"], sep_p.inputs["Vector"])

        uv_x = nt.nodes.new("ShaderNodeCombineXYZ")
        nt.links.new(sep_p.outputs["Y"], uv_x.inputs["X"])
        nt.links.new(sep_p.outputs["Z"], uv_x.inputs["Y"])
        uv_y = nt.nodes.new("ShaderNodeCombineXYZ")
        nt.links.new(sep_p.outputs["X"], uv_y.inputs["X"])
        nt.links.new(sep_p.outputs["Z"], uv_y.inputs["Y"])
        uv_z = nt.nodes.new("ShaderNodeCombineXYZ")
        nt.links.new(sep_p.outputs["X"], uv_z.inputs["X"])
        nt.links.new(sep_p.outputs["Y"], uv_z.inputs["Y"])

        b_cols, b_facs = [], []
        for uv_n in (uv_x, uv_y, uv_z):
            bn = nt.nodes.new("ShaderNodeTexBrick")
            bn.offset = 0.5
            bn.offset_frequency = 2
            bn.squash = 1.28
            bn.squash_frequency = 2
            bn.inputs["Color1"].default_value = (0.18, 0.18, 0.18, 1.0)
            bn.inputs["Color2"].default_value = (1.00, 1.00, 1.00, 1.0)
            bn.inputs["Mortar"].default_value = (0.0, 0.0, 0.0, 1.0)
            bn.inputs["Scale"].default_value = panel_scale * 1.15
            bn.inputs["Mortar Size"].default_value = 0.022
            bn.inputs["Mortar Smooth"].default_value = 0.24
            bn.inputs["Brick Width"].default_value = 0.90
            bn.inputs["Row Height"].default_value = 0.62
            nt.links.new(uv_n.outputs["Vector"], bn.inputs["Vector"])
            bw = nt.nodes.new("ShaderNodeRGBToBW")
            nt.links.new(bn.outputs["Color"], bw.inputs["Color"])
            b_cols.append(bw.outputs["Val"])
            b_facs.append(bn.outputs["Fac"])

        def _tb(sx, sy, sz):
            mx = nt.nodes.new("ShaderNodeMath")
            mx.operation = "MULTIPLY"
            nt.links.new(sx, mx.inputs[0])
            nt.links.new(wx, mx.inputs[1])
            my = nt.nodes.new("ShaderNodeMath")
            my.operation = "MULTIPLY"
            nt.links.new(sy, my.inputs[0])
            nt.links.new(wy, my.inputs[1])
            mz = nt.nodes.new("ShaderNodeMath")
            mz.operation = "MULTIPLY"
            nt.links.new(sz, mz.inputs[0])
            nt.links.new(wz, mz.inputs[1])
            a1 = nt.nodes.new("ShaderNodeMath")
            a1.operation = "ADD"
            nt.links.new(mx.outputs[0], a1.inputs[0])
            nt.links.new(my.outputs[0], a1.inputs[1])
            a2 = nt.nodes.new("ShaderNodeMath")
            a2.operation = "ADD"
            a2.use_clamp = True
            nt.links.new(a1.outputs[0], a2.inputs[0])
            nt.links.new(mz.outputs[0], a2.inputs[1])
            return a2.outputs[0]

        plate_id = _tb(b_cols[0], b_cols[1], b_cols[2])
        mortar_mask = _tb(b_facs[0], b_facs[1], b_facs[2])

        id_mix = nt.nodes.new("ShaderNodeMix")
        id_mix.data_type = "FLOAT"
        id_mix.inputs["Factor"].default_value = 0.38
        nt.links.new(plate_id, id_mix.inputs["A"])
        nt.links.new(n_macro.outputs["Fac"], id_mix.inputs["B"])

        base_mix = nt.nodes.new("ShaderNodeMix")
        base_mix.data_type = "RGBA"
        base_mix.inputs["A"].default_value = (*srgb_to_lin(base_rgb), 1.0)
        base_mix.inputs["B"].default_value = (*srgb_to_lin(alt_rgb), 1.0)
        nt.links.new(id_mix.outputs["Result"], base_mix.inputs["Factor"])

        seam_h = nt.nodes.new("ShaderNodeMapRange")
        seam_h.clamp = True
        seam_h.inputs["From Min"].default_value = 0.0
        seam_h.inputs["From Max"].default_value = 0.85
        seam_h.inputs["To Min"].default_value = 1.0
        seam_h.inputs["To Max"].default_value = 0.0
        nt.links.new(mortar_mask, seam_h.inputs["Value"])
        seam_height_sock = seam_h.outputs["Result"]

        inv_sm = nt.nodes.new("ShaderNodeMath")
        inv_sm.operation = "SUBTRACT"
        inv_sm.use_clamp = True
        inv_sm.inputs[0].default_value = 1.0
        nt.links.new(seam_height_sock, inv_sm.inputs[1])
        sm_fac = nt.nodes.new("ShaderNodeMath")
        sm_fac.operation = "MULTIPLY"
        sm_fac.inputs[1].default_value = 0.80
        nt.links.new(inv_sm.outputs[0], sm_fac.inputs[0])

        seam_dark_mix = nt.nodes.new("ShaderNodeMix")
        seam_dark_mix.data_type = "RGBA"
        seam_dark_mix.inputs["B"].default_value = (*srgb_to_lin((0.032, 0.025, 0.020)), 1.0)
        nt.links.new(sm_fac.outputs[0], seam_dark_mix.inputs["Factor"])
        nt.links.new(base_mix.outputs["Result"], seam_dark_mix.inputs["A"])
        col_cur = seam_dark_mix.outputs["Result"]
    else:
        base_mix = nt.nodes.new("ShaderNodeMix")
        base_mix.data_type = "RGBA"
        base_mix.inputs["A"].default_value = (*srgb_to_lin(base_rgb), 1.0)
        base_mix.inputs["B"].default_value = (*srgb_to_lin(alt_rgb), 1.0)
        nt.links.new(n_macro.outputs["Fac"], base_mix.inputs["Factor"])
        col_cur = base_mix.outputs["Result"]

    # 4. Heavy Vertical Oil & Grime Drip Streaks
    drip_ramp = nt.nodes.new("ShaderNodeValToRGB")
    drip_ramp.color_ramp.elements[0].position = 0.30
    drip_ramp.color_ramp.elements[0].color = (0.12, 0.095, 0.070, 1.0)
    drip_ramp.color_ramp.elements[1].position = 0.68
    drip_ramp.color_ramp.elements[1].color = (1.04, 1.02, 1.00, 1.0)
    nt.links.new(n_drip.outputs["Fac"], drip_ramp.inputs["Fac"])

    drip_mix = nt.nodes.new("ShaderNodeMix")
    drip_mix.data_type = "RGBA"
    drip_mix.blend_type = "MULTIPLY"
    drip_mix.inputs["Factor"].default_value = drip_amt
    nt.links.new(col_cur, drip_mix.inputs["A"])
    nt.links.new(drip_ramp.outputs["Color"], drip_mix.inputs["B"])
    col_cur = drip_mix.outputs["Result"]

    # 5. Bold Two-Tone Ferric Rust / Oxidation Patches (drives real corroded pirate freighter look!)
    n_rust = nt.nodes.new("ShaderNodeTexNoise")
    n_rust.inputs["Scale"].default_value = panel_scale * 2.3
    n_rust.inputs["Detail"].default_value = 11.0
    n_rust.inputs["Roughness"].default_value = 0.72
    n_rust.inputs["Distortion"].default_value = 0.45
    nt.links.new(tex_coord.outputs["Object"], n_rust.inputs["Vector"])

    # Combine drip streaks + macro noise so rust bleeds down from joints!
    rust_drive = nt.nodes.new("ShaderNodeMix")
    rust_drive.data_type = "FLOAT"
    rust_drive.inputs["Factor"].default_value = 0.32
    nt.links.new(n_rust.outputs["Fac"], rust_drive.inputs["A"])
    nt.links.new(n_drip.outputs["Fac"], rust_drive.inputs["B"])

    rust_rng = nt.nodes.new("ShaderNodeMapRange")
    rust_rng.clamp = True
    rust_rng.inputs["From Min"].default_value = 0.46
    rust_rng.inputs["From Max"].default_value = 0.66
    rust_rng.inputs["To Min"].default_value = 0.0
    rust_rng.inputs["To Max"].default_value = rust_amt
    nt.links.new(rust_drive.outputs["Result"], rust_rng.inputs["Value"])

    # Blend deep burnt-umber rust & bright flaky ferric orange-rust
    rust_col_mix = nt.nodes.new("ShaderNodeMix")
    rust_col_mix.data_type = "RGBA"
    rust_col_mix.inputs["A"].default_value = (*srgb_to_lin(rust_rgb), 1.0)
    rust_col_mix.inputs["B"].default_value = (*srgb_to_lin(rust_hi_rgb), 1.0)
    nt.links.new(n_micro.outputs["Fac"], rust_col_mix.inputs["Factor"])

    rust_mix = nt.nodes.new("ShaderNodeMix")
    rust_mix.data_type = "RGBA"
    nt.links.new(rust_rng.outputs["Result"], rust_mix.inputs["Factor"])
    nt.links.new(col_cur, rust_mix.inputs["A"])
    nt.links.new(rust_col_mix.outputs["Result"], rust_mix.inputs["B"])
    col_cur = rust_mix.outputs["Result"]

    # 6. Heavy Soot, Crevice AO Sludge & Localized Billowing Vent Soot Plumes!
    inv_ao = nt.nodes.new("ShaderNodeMath")
    inv_ao.operation = "SUBTRACT"
    inv_ao.use_clamp = True
    inv_ao.inputs[0].default_value = 1.0
    nt.links.new(ao.outputs["AO"], inv_ao.inputs[1])

    crev_pow = nt.nodes.new("ShaderNodeMath")
    crev_pow.operation = "MULTIPLY"
    crev_pow.use_clamp = True
    crev_pow.inputs[1].default_value = crevice_dark
    nt.links.new(inv_ao.outputs[0], crev_pow.inputs[0])

    soot_rng = nt.nodes.new("ShaderNodeMapRange")
    soot_rng.clamp = True
    soot_rng.inputs["From Min"].default_value = 0.54
    soot_rng.inputs["From Max"].default_value = 0.76
    soot_rng.inputs["To Min"].default_value = 0.0
    soot_rng.inputs["To Max"].default_value = soot_amt
    nt.links.new(n_macro.outputs["Fac"], soot_rng.inputs["Value"])

    soot_cur = nt.nodes.new("ShaderNodeMath")
    soot_cur.operation = "MAXIMUM"
    soot_cur.use_clamp = True
    nt.links.new(crev_pow.outputs[0], soot_cur.inputs[0])
    nt.links.new(soot_rng.outputs["Result"], soot_cur.inputs[1])
    soot_mask_sock = soot_cur.outputs[0]

    if height_soot_z is not None:
        sep_wp = nt.nodes.new("ShaderNodeSeparateXYZ")
        nt.links.new(tex_coord.outputs["Object"], sep_wp.inputs["Vector"])
        hz_rng = nt.nodes.new("ShaderNodeMapRange")
        hz_rng.clamp = True
        hz_rng.inputs["From Min"].default_value = height_soot_z[0]
        hz_rng.inputs["From Max"].default_value = height_soot_z[1]
        hz_rng.inputs["To Min"].default_value = 0.0
        hz_rng.inputs["To Max"].default_value = 0.62
        nt.links.new(sep_wp.outputs["Z"], hz_rng.inputs["Value"])
        soot_h = nt.nodes.new("ShaderNodeMath")
        soot_h.operation = "MAXIMUM"
        soot_h.use_clamp = True
        nt.links.new(soot_mask_sock, soot_h.inputs[0])
        nt.links.new(hz_rng.outputs["Result"], soot_h.inputs[1])
        soot_mask_sock = soot_h.outputs[0]

    # Localized organic billowing soot plumes rising above exhaust vents & scorched fuse boxes!
    if soot_plumes_e:
        for (px, py, pz, rx, ry_up, rz, strength) in soot_plumes_e:
            # Convert Engine plume center -> Blender Object coords `(px, -pz, py)`
            b_center = e2b(px, py, pz)
            vsub = nt.nodes.new("ShaderNodeVectorMath")
            vsub.operation = "SUBTRACT"
            nt.links.new(tex_coord.outputs["Object"], vsub.inputs[0])
            vsub.inputs[1].default_value = (b_center.x, b_center.y, b_center.z)
            # Anisotropic ellipsoid scaling (stretches plume tall along Blender Z = Engine Y!)
            vdiv = nt.nodes.new("ShaderNodeVectorMath")
            vdiv.operation = "MULTIPLY"
            nt.links.new(vsub.outputs["Vector"], vdiv.inputs[0])
            vdiv.inputs[1].default_value = (1.0 / rx, 1.0 / rz, 1.0 / ry_up)
            vlen = nt.nodes.new("ShaderNodeVectorMath")
            vlen.operation = "LENGTH"
            nt.links.new(vdiv.outputs["Vector"], vlen.inputs[0])
            # Perturb plume edge organically with drip noise!
            p_edge = nt.nodes.new("ShaderNodeMath")
            p_edge.operation = "MULTIPLY_ADD"
            p_edge.inputs[1].default_value = 0.42
            nt.links.new(n_drip.outputs["Fac"], p_edge.inputs[0])
            nt.links.new(vlen.outputs["Value"], p_edge.inputs[2])
            p_rng = nt.nodes.new("ShaderNodeMapRange")
            p_rng.clamp = True
            p_rng.inputs["From Min"].default_value = 0.35
            p_rng.inputs["From Max"].default_value = 1.25
            p_rng.inputs["To Min"].default_value = strength
            p_rng.inputs["To Max"].default_value = 0.0
            nt.links.new(p_edge.outputs[0], p_rng.inputs["Value"])
            p_max = nt.nodes.new("ShaderNodeMath")
            p_max.operation = "MAXIMUM"
            p_max.use_clamp = True
            nt.links.new(soot_mask_sock, p_max.inputs[0])
            nt.links.new(p_rng.outputs["Result"], p_max.inputs[1])
            soot_mask_sock = p_max.outputs[0]

    soot_mix = nt.nodes.new("ShaderNodeMix")
    soot_mix.data_type = "RGBA"
    soot_mix.inputs["B"].default_value = (*srgb_to_lin((0.026, 0.023, 0.021)), 1.0)
    nt.links.new(soot_mask_sock, soot_mix.inputs["Factor"])
    nt.links.new(col_cur, soot_mix.inputs["A"])
    col_cur = soot_mix.outputs["Result"]

    # 7. Organic Glossy Dark Oil-Slick Floor Stains (ZERO rectangular boxes — pure irregular shader spills!)
    oil_mask_sock = None
    if oil_slick_amt > 0.01:
        n_oil = nt.nodes.new("ShaderNodeTexNoise")
        n_oil.inputs["Scale"].default_value = 0.36
        n_oil.inputs["Detail"].default_value = 9.0
        n_oil.inputs["Roughness"].default_value = 0.62
        n_oil.inputs["Distortion"].default_value = 0.85
        nt.links.new(tex_coord.outputs["Object"], n_oil.inputs["Vector"])
        oil_rng = nt.nodes.new("ShaderNodeMapRange")
        oil_rng.clamp = True
        oil_rng.inputs["From Min"].default_value = 0.56
        oil_rng.inputs["From Max"].default_value = 0.66
        oil_rng.inputs["To Min"].default_value = 0.0
        oil_rng.inputs["To Max"].default_value = oil_slick_amt
        nt.links.new(n_oil.outputs["Fac"], oil_rng.inputs["Value"])
        oil_mask_sock = oil_rng.outputs["Result"]

        oil_mix = nt.nodes.new("ShaderNodeMix")
        oil_mix.data_type = "RGBA"
        oil_mix.inputs["B"].default_value = (*srgb_to_lin((0.022, 0.020, 0.018)), 1.0)
        nt.links.new(oil_mask_sock, oil_mix.inputs["Factor"])
        nt.links.new(col_cur, oil_mix.inputs["A"])
        col_cur = oil_mix.outputs["Result"]

    # 8. Chipped Bare-Steel Edge Wear
    pt_rng = nt.nodes.new("ShaderNodeMapRange")
    pt_rng.clamp = True
    pt_rng.inputs["From Min"].default_value = 0.512
    pt_rng.inputs["From Max"].default_value = 0.565
    pt_rng.inputs["To Min"].default_value = 0.0
    pt_rng.inputs["To Max"].default_value = wear_amt
    nt.links.new(geom.outputs["Pointiness"], pt_rng.inputs["Value"])

    wear_fac = nt.nodes.new("ShaderNodeMath")
    wear_fac.operation = "MULTIPLY"
    wear_fac.use_clamp = True
    nt.links.new(pt_rng.outputs["Result"], wear_fac.inputs[0])
    nt.links.new(n_micro.outputs["Fac"], wear_fac.inputs[1])

    albedo = nt.nodes.new("ShaderNodeMix")
    albedo.name = "ILM_ALBEDO"
    albedo.data_type = "RGBA"
    albedo.inputs["B"].default_value = (*srgb_to_lin((0.64, 0.67, 0.71)), 1.0)
    nt.links.new(wear_fac.outputs[0], albedo.inputs["Factor"])
    nt.links.new(col_cur, albedo.inputs["A"])
    nt.links.new(albedo.outputs["Result"], bsdf.inputs["Base Color"])

    # 9. Physical Roughness Map (chalky rust/soot = 0.90-0.94, bare chips = 0.24, oil slicks = 0.12!)
    r_rng = nt.nodes.new("ShaderNodeMapRange")
    r_rng.clamp = True
    r_rng.inputs["From Min"].default_value = 0.25
    r_rng.inputs["From Max"].default_value = 0.76
    r_rng.inputs["To Min"].default_value = max(0.16, rough - 0.16)
    r_rng.inputs["To Max"].default_value = min(0.94, rough + 0.18)
    nt.links.new(n_macro.outputs["Fac"], r_rng.inputs["Value"])

    r_rust = nt.nodes.new("ShaderNodeMix")
    r_rust.data_type = "FLOAT"
    r_rust.inputs["B"].default_value = 0.92
    nt.links.new(rust_rng.outputs["Result"], r_rust.inputs["Factor"])
    nt.links.new(r_rng.outputs["Result"], r_rust.inputs["A"])

    r_soot = nt.nodes.new("ShaderNodeMix")
    r_soot.data_type = "FLOAT"
    r_soot.inputs["B"].default_value = 0.94
    nt.links.new(soot_mask_sock, r_soot.inputs["Factor"])
    nt.links.new(r_rust.outputs["Result"], r_soot.inputs["A"])
    r_cur = r_soot.outputs["Result"]

    if oil_mask_sock is not None:
        r_oil = nt.nodes.new("ShaderNodeMix")
        r_oil.data_type = "FLOAT"
        r_oil.inputs["B"].default_value = 0.12
        nt.links.new(oil_mask_sock, r_oil.inputs["Factor"])
        nt.links.new(r_cur, r_oil.inputs["A"])
        r_cur = r_oil.outputs["Result"]

    r_out = nt.nodes.new("ShaderNodeMix")
    r_out.name = "ILM_ROUGH"
    r_out.data_type = "FLOAT"
    r_out.inputs["B"].default_value = 0.22
    nt.links.new(wear_fac.outputs[0], r_out.inputs["Factor"])
    nt.links.new(r_cur, r_out.inputs["A"])
    nt.links.new(r_out.outputs["Result"], bsdf.inputs["Roughness"])

    # 10. Physical Metallic Map
    m_rust = nt.nodes.new("ShaderNodeMix")
    m_rust.data_type = "FLOAT"
    m_rust.inputs["A"].default_value = metal
    m_rust.inputs["B"].default_value = 0.05
    nt.links.new(rust_rng.outputs["Result"], m_rust.inputs["Factor"])

    m_soot = nt.nodes.new("ShaderNodeMix")
    m_soot.data_type = "FLOAT"
    m_soot.inputs["B"].default_value = 0.04
    nt.links.new(soot_mask_sock, m_soot.inputs["Factor"])
    nt.links.new(m_rust.outputs["Result"], m_soot.inputs["A"])

    m_out = nt.nodes.new("ShaderNodeMix")
    m_out.name = "ILM_METAL"
    m_out.data_type = "FLOAT"
    m_out.inputs["B"].default_value = 0.88
    nt.links.new(wear_fac.outputs[0], m_out.inputs["Factor"])
    nt.links.new(m_soot.outputs["Result"], m_out.inputs["A"])
    nt.links.new(m_out.outputs["Result"], bsdf.inputs["Metallic"])

    # 11. Cycles ShaderNodeBevel + Panel Seams + Corrosion Pitting Bump -> Tangent Normal
    bev = nt.nodes.new("ShaderNodeBevel")
    bev.samples = 4
    bev.inputs["Radius"].default_value = bevel_rad

    bmp_micro = nt.nodes.new("ShaderNodeBump")
    bmp_micro.inputs["Strength"].default_value = bump_str
    bmp_micro.inputs["Distance"].default_value = 0.010
    nt.links.new(n_micro.outputs["Fac"], bmp_micro.inputs["Height"])
    nt.links.new(bev.outputs["Normal"], bmp_micro.inputs["Normal"])

    if seam_height_sock is not None:
        bmp_seam = nt.nodes.new("ShaderNodeBump")
        bmp_seam.inputs["Strength"].default_value = 0.56
        bmp_seam.inputs["Distance"].default_value = 0.022
        nt.links.new(seam_height_sock, bmp_seam.inputs["Height"])
        nt.links.new(bmp_micro.outputs["Normal"], bmp_seam.inputs["Normal"])
        nt.links.new(bmp_seam.outputs["Normal"], bsdf.inputs["Normal"])
    else:
        nt.links.new(bmp_micro.outputs["Normal"], bsdf.inputs["Normal"])

    return mat


def make_pirate_palette():
    # Localized billowing soot plumes above all 6 cargo bay exhaust louvers + cockpit breaker/breach!
    bay_plumes = [
        (-8.75, 4.15,  3.50, 1.35, 2.50, 1.55, 0.90),
        ( 8.75, 4.15,  3.50, 1.35, 2.50, 1.55, 0.90),
        (-8.75, 4.15,  9.50, 1.35, 2.50, 1.55, 0.92),
        ( 8.75, 4.15,  9.50, 1.35, 2.50, 1.55, 0.92),
        (-8.75, 4.15, 15.50, 1.35, 2.50, 1.55, 0.90),
        ( 8.75, 4.15, 15.50, 1.35, 2.50, 1.55, 0.90),
    ]
    ckp_plumes = [
        ( 3.55, 2.15, -2.35, 0.95, 1.45, 0.95, 0.92),  # Sparking starboard breaker box soot plume!
        (-3.55, 1.55, UMBILICAL_Z, 0.90, 1.45, 1.35, 0.78),  # Plasma-breached umbilical hatch scorch!
        ( 0.00, 3.35, -5.20, 1.60, 0.85, 1.60, 0.72),  # Soot-stained ceiling vent above bridge!
    ]
    return {
        # Discolored oxidized beige-olive KOTOR Harbinger cargo hull plating WITH vent soot plumes!
        "cargo_wall": make_freighter_pbr_mat(
            "PF_CargoWall", (0.44, 0.41, 0.33), (0.31, 0.29, 0.22),
            rough=0.64, metal=0.34, rust_amt=0.62, soot_amt=0.46, drip_amt=0.62,
            wear_amt=0.28, panel_scale=0.50, has_panels=True, bevel_rad=0.016, ao_dist=1.15,
            height_soot_z=(4.6, 7.3), soot_plumes_e=bay_plumes,
        ),
        # Soot-streaked cockpit interior bulkheads WITH sparking breaker & hatch scorch plumes!
        "hull_wall": make_freighter_pbr_mat(
            "PF_CockpitWall", (0.40, 0.38, 0.32), (0.29, 0.27, 0.22),
            rough=0.62, metal=0.34, rust_amt=0.52, soot_amt=0.50, drip_amt=0.56,
            wear_amt=0.28, panel_scale=0.62, has_panels=True, bevel_rad=0.014, ao_dist=0.95,
            height_soot_z=(2.4, 3.5), soot_plumes_e=ckp_plumes,
        ),
        # Heavily rusted & oxidized structural arch ribs / I-beams (bold ferric rust contrast!)
        "rib_rust": make_freighter_pbr_mat(
            "PF_RibRust", (0.29, 0.28, 0.27), (0.20, 0.17, 0.14),
            rough=0.58, metal=0.56, rust_amt=0.76, rust_rgb=(0.38, 0.14, 0.045),
            rust_hi_rgb=(0.52, 0.22, 0.06), soot_amt=0.48, drip_amt=0.58, wear_amt=0.36,
            panel_scale=0.80, has_panels=False, bevel_rad=0.016, ao_dist=1.05,
        ),
        # Dark oil-stained industrial steel deck floor with glossy organic oil-spill puddles!
        "deck_floor": make_freighter_pbr_mat(
            "PF_DeckFloor", (0.23, 0.22, 0.21), (0.15, 0.15, 0.145),
            rough=0.64, metal=0.54, rust_amt=0.44, soot_amt=0.42, drip_amt=0.22,
            oil_slick_amt=0.78, wear_amt=0.32, panel_scale=0.58, has_panels=True,
            bevel_rad=0.010, ao_dist=0.95,
        ),
        # Heavy soot-blackened ventilation grilles, CRT wells & sub-deck machinery trenches
        "soot_dark": make_freighter_pbr_mat(
            "PF_SootDark", (0.095, 0.092, 0.090), (0.052, 0.050, 0.048),
            rough=0.78, metal=0.42, rust_amt=0.28, soot_amt=0.70, drip_amt=0.52,
            wear_amt=0.14, panel_scale=1.2, has_panels=False, bevel_rad=0.008, ao_dist=0.75,
        ),
        # Dark recessed reflective CRT glass well backing behind retro vector graphics
        "crt_well": make_freighter_pbr_mat(
            "PF_CrtWell", (0.016, 0.026, 0.022), (0.010, 0.016, 0.014),
            rough=0.14, metal=0.08, rust_amt=0.0, soot_amt=0.10, drip_amt=0.0,
            wear_amt=0.0, panel_scale=2.0, has_panels=False, bevel_rad=0.002, ao_dist=0.20,
        ),
        # Faded peeling industrial hazard ochre-yellow (crane beams, floor borders, airlock teeth, bellows)
        "hazard_ochre": make_freighter_pbr_mat(
            "PF_HazardOchre", (0.64, 0.42, 0.09), (0.44, 0.27, 0.06),
            rough=0.58, metal=0.24, rust_amt=0.56, soot_amt=0.46, drip_amt=0.52,
            wear_amt=0.40, panel_scale=0.95, has_panels=False, bevel_rad=0.012, ao_dist=0.80,
        ),
        # Flexible dark corrugated polymer/rubberized boarding umbilical bellows & heavy cables
        "flex_rubber": make_freighter_pbr_mat(
            "PF_FlexRubber", (0.14, 0.145, 0.155), (0.085, 0.090, 0.098),
            rough=0.74, metal=0.08, rust_amt=0.14, soot_amt=0.42, drip_amt=0.30,
            wear_amt=0.12, panel_scale=1.8, has_panels=False, bevel_rad=0.008, ao_dist=0.65,
        ),
        # Scuffed tactical gunmetal steel (umbilical clamps, blast doors, viewport mullions, catwalks)
        "steel_heavy": make_freighter_pbr_mat(
            "PF_SteelHeavy", (0.33, 0.34, 0.36), (0.22, 0.23, 0.25),
            rough=0.46, metal=0.72, rust_amt=0.46, soot_amt=0.40, drip_amt=0.40,
            wear_amt=0.42, panel_scale=0.95, has_panels=False, bevel_rad=0.010, ao_dist=0.75,
        ),
        # Exchange crimson-oxide / tarnished bronze smuggler cargo pods
        "exchange_crimson": make_freighter_pbr_mat(
            "PF_ExchangeCrimson", (0.45, 0.15, 0.10), (0.30, 0.10, 0.07),
            rough=0.56, metal=0.28, rust_amt=0.48, soot_amt=0.38, drip_amt=0.46,
            wear_amt=0.38, panel_scale=1.1, has_panels=True, bevel_rad=0.012, ao_dist=0.65,
        ),
        # Stolen Republic / Czerka faded slate-teal shipping crates & oil drums
        "czerka_teal": make_freighter_pbr_mat(
            "PF_CzerkaTeal", (0.21, 0.33, 0.34), (0.14, 0.22, 0.23),
            rough=0.58, metal=0.28, rust_amt=0.52, soot_amt=0.38, drip_amt=0.48,
            wear_amt=0.36, panel_scale=1.1, has_panels=True, bevel_rad=0.012, ao_dist=0.65,
        ),
        # Scuffed dirty cream / khaki smuggler cargo crates
        "smuggler_khaki": make_freighter_pbr_mat(
            "PF_SmugglerKhaki", (0.48, 0.42, 0.31), (0.34, 0.29, 0.21),
            rough=0.64, metal=0.22, rust_amt=0.52, soot_amt=0.42, drip_amt=0.48,
            wear_amt=0.32, panel_scale=1.1, has_panels=True, bevel_rad=0.012, ao_dist=0.65,
        ),
        # Patched cracked espresso leather (pilot seat)
        "leather_dark": make_freighter_pbr_mat(
            "PF_LeatherDark", (0.18, 0.105, 0.070), (0.10, 0.060, 0.042),
            rough=0.58, metal=0.02, rust_amt=0.08, soot_amt=0.30, drip_amt=0.16,
            wear_amt=0.12, panel_scale=2.8, has_panels=False, bevel_rad=0.006, ao_dist=0.40,
        ),
        # Mismatched scuffed ochre-vinyl / duct-tape seat upholstery
        "vinyl_patch": make_freighter_pbr_mat(
            "PF_VinylPatch", (0.46, 0.26, 0.11), (0.30, 0.16, 0.07),
            rough=0.54, metal=0.04, rust_amt=0.18, soot_amt=0.32, drip_amt=0.18,
            wear_amt=0.14, panel_scale=3.0, has_panels=False, bevel_rad=0.006, ao_dist=0.40,
        ),
        # Tarnished industrial copper / brass hydraulic pipes & valves
        "pipe_brass": make_freighter_pbr_mat(
            "PF_PipeBrass", (0.50, 0.31, 0.13), (0.33, 0.20, 0.08),
            rough=0.44, metal=0.78, rust_amt=0.34, rust_rgb=(0.16, 0.28, 0.20),
            rust_hi_rgb=(0.24, 0.34, 0.24), soot_amt=0.38, drip_amt=0.32, wear_amt=0.26,
            panel_scale=1.8, has_panels=False, bevel_rad=0.006, ao_dist=0.50,
        ),
        # Ultra-glossy dark engine-oil puddle slick (low roughness 0.055 for realistic specular puddles!)
        "oil_puddle": make_freighter_pbr_mat(
            "PF_OilPuddle", (0.018, 0.017, 0.020), (0.010, 0.011, 0.014),
            rough=0.055, metal=0.14, rust_amt=0.0, soot_amt=0.08, drip_amt=0.0,
            wear_amt=0.0, panel_scale=2.0, has_panels=False, bevel_rad=0.002, ao_dist=0.15,
            crevice_dark=0.15, bump_str=0.02,
        ),
        # Docked Ebon Hawk cream-grey exterior hull visible right outside the cockpit viewports!
        "ehawk_cream": make_freighter_pbr_mat(
            "PF_EHawkCream", (0.62, 0.59, 0.52), (0.48, 0.46, 0.40),
            rough=0.46, metal=0.28, rust_amt=0.16, soot_amt=0.22, drip_amt=0.22,
            wear_amt=0.24, panel_scale=0.65, has_panels=True, bevel_rad=0.016, ao_dist=0.90,
        ),
        # Welded mismatched scrap armor patch steel with scorched weld-bead edges
        "weld_patch": make_freighter_pbr_mat(
            "PF_WeldPatch", (0.38, 0.34, 0.30), (0.24, 0.20, 0.17),
            rough=0.48, metal=0.68, rust_amt=0.68, rust_rgb=(0.42, 0.16, 0.05),
            rust_hi_rgb=(0.56, 0.24, 0.07), soot_amt=0.46, drip_amt=0.44, wear_amt=0.45,
            panel_scale=1.4, has_panels=False, bevel_rad=0.012, ao_dist=0.65,
        ),
    }


def make_emissive_palette():
    # Rich saturated CRT phosphor amber & green (moderate strength so AgX preserves rich color instead of clipping white!)
    return {
        "console_amber": make_emissive_material("Emissive_ConsoleAmber", (1.00, 0.44, 0.04), 1.65),
        "console_amber_dim": make_emissive_material("Emissive_DimConsoleAmber", (0.42, 0.17, 0.015), 0.72),
        "console_green": make_emissive_material("Emissive_ConsoleGreen", (0.08, 0.86, 0.28), 1.55),
        "console_green_dim": make_emissive_material("Emissive_DimConsoleGreen", (0.03, 0.30, 0.10), 0.68),
        "hazard_red": make_emissive_material("Emissive_HazardRed", (1.00, 0.08, 0.04), 4.2),
        "hazard_amber": make_emissive_material("Emissive_HazardAmber", (1.00, 0.44, 0.04), 3.6),
        "ceiling_warm": make_emissive_material("Emissive_CeilingWarm", (1.00, 0.78, 0.46), 3.0),
        "ceiling_cool": make_emissive_material("Emissive_CeilingCool", (0.64, 0.90, 0.82), 2.5),
        "spice_cyan": make_emissive_material("Emissive_SpiceCyan", (0.14, 0.88, 1.00), 2.8),
        "fuel_amber": make_emissive_material("Emissive_FuelAmber", (1.00, 0.56, 0.10), 2.9),
        "spice_violet": make_emissive_material("Emissive_SpiceViolet", (0.76, 0.24, 1.00), 2.8),
    }


def add_organic_oil_puddle_e(objs, name, cx, cz, rx, rz, seed, mat):
    """Organic multi-lobed ultra-thin glossy oil-slick puddle flush at Y = 0.002 (ZERO rectangular boxes!)."""
    n_pts = 20
    bm = bmesh.new()
    top_v, bot_v = [], []
    for k in range(n_pts):
        a = 2.0 * math.pi * k / float(n_pts)
        lobe = (
            1.0
            + 0.24 * math.sin(2.0 * a + seed)
            + 0.16 * math.cos(3.0 * a - seed * 1.7)
            + 0.09 * math.sin(5.0 * a + seed * 0.6)
        )
        px = cx + math.cos(a) * rx * lobe
        pz = cz + math.sin(a) * rz * lobe
        top_v.append(bm.verts.new(e2b(px, 0.0032, pz)))
        bot_v.append(bm.verts.new(e2b(px, 0.0002, pz)))
    bm.faces.new(top_v)
    bm.faces.new(list(reversed(bot_v)))
    for k in range(n_pts):
        kn = (k + 1) % n_pts
        bm.faces.new((bot_v[k], bot_v[kn], top_v[kn], top_v[k]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=True)
    objs.append(obj)
    return obj


def add_linked_chain_e(objs, tag, p0_e, p1_e, link_len, link_w, wire_r, mat):
    """Builds real alternating 90-degree sculpted steel chain links between p0_e and p1_e!"""
    p0, p1 = Vector(p0_e), Vector(p1_e)
    d = p1 - p0
    dist = d.length
    if dist < 0.05:
        return
    n_links = max(3, int(dist / (link_len * 0.72)))
    axis = d / dist
    ref = Vector((1.0, 0.0, 0.0)) if abs(axis.x) < 0.85 else Vector((0.0, 0.0, 1.0))
    u0 = axis.cross(ref).normalized()
    v0 = axis.cross(u0).normalized()
    for i in range(n_links):
        t0 = i / float(n_links)
        t1 = min(1.0, (i + 1.18) / float(n_links))
        c = p0.lerp(p1, (t0 + t1) * 0.5)
        u = u0 if (i % 2 == 0) else v0
        hl = (t1 - t0) * dist * 0.5
        hw = link_w * 0.5
        # Rectangular solid link built from 2 side bars + 2 end bars (crisp silhouette, low poly!)
        a0 = c - axis * hl - u * hw
        a1 = c + axis * hl - u * hw
        b0 = c - axis * hl + u * hw
        b1 = c + axis * hl + u * hw
        add_cyl_e(objs, f"{tag}_L{i}a", a0, a1, wire_r, wire_r, 6, mat)
        add_cyl_e(objs, f"{tag}_L{i}b", b0, b1, wire_r, wire_r, 6, mat)
        add_cyl_e(objs, f"{tag}_L{i}c", a0, b0, wire_r, wire_r, 6, mat)
        add_cyl_e(objs, f"{tag}_L{i}d", a1, b1, wire_r, wire_r, 6, mat)


def add_open_smuggler_crate_e(objs, extra_objs, tag, center_e, size_e, yaw_rad, body_mat, trim_mat, glow_mat, pal):
    """Pried-open Exchange/smuggler crate with tossed lid leaning beside it + glowing fuel/spice canisters inside!"""
    hx, hy, hz = size_e[0] * 0.5, size_e[1] * 0.5, size_e[2] * 0.5
    cx, cy, cz = center_e
    rm = Matrix.Rotation(yaw_rad, 3, "Y")
    def l2e(lx, ly, lz):
        v = rm @ Vector((lx, ly, lz))
        return (cx + v.x, cy + v.y, cz + v.z)
    wall_t = 0.08
    # Open-top 5-slab hollow crate box (bottom + 4 solid walls!)
    add_box_e(objs, f"{tag}_Bot", l2e(0, -hy + 0.07, 0), (hx, 0.07, hz), (0, yaw_rad, 0), pal["soot_dark"], bevel_w=0.010)
    for sx in (-1.0, 1.0):
        add_box_e(objs, f"{tag}_WallX_{int(sx)}", l2e(sx * (hx - wall_t * 0.5), 0.0, 0.0), (wall_t * 0.5, hy, hz), (0, yaw_rad, 0), body_mat, bevel_w=0.012)
    for sz in (-1.0, 1.0):
        add_box_e(objs, f"{tag}_WallZ_{int(sz)}", l2e(0.0, 0.0, sz * (hz - wall_t * 0.5)), (hx, hy, wall_t * 0.5), (0, yaw_rad, 0), body_mat, bevel_w=0.012)
    # Corner bumpers
    for sx in (-1.0, 1.0):
        for sz in (-1.0, 1.0):
            add_box_e(objs, f"{tag}_Cor_{int(sx)}_{int(sz)}", l2e(sx * (hx - 0.03), 0.0, sz * (hz - 0.03)), (0.09, hy * 1.02, 0.09), (0, yaw_rad, 0), pal["steel_heavy"], bevel_w=0.010)
    # Pried-off lid leaning casually against the side of the crate!
    add_box_e(objs, f"{tag}_TossedLid", l2e(hx + 0.34, -hy * 0.25, 0.12), (hx * 0.85, 0.055, hz * 0.85), (0.0, yaw_rad + 0.18, 1.12), trim_mat, bevel_w=0.014)
    # 6 Glowing Pressurized Fuel / Spice Canisters nestled inside the open crate!
    for ix in (-0.36, 0.0, 0.36):
        for iz in (-0.30, 0.30):
            p_bot = l2e(ix * hx * 1.4, -hy + 0.14, iz * hz * 1.3)
            p_mid1 = l2e(ix * hx * 1.4, -hy + 0.24, iz * hz * 1.3)
            p_mid2 = l2e(ix * hx * 1.4,  hy * 0.92, iz * hz * 1.3)
            p_top = l2e(ix * hx * 1.4,  hy * 1.06, iz * hz * 1.3)
            add_cyl_e(objs, f"{tag}_CanB_{int(ix*10)}_{int(iz*10)}", p_bot, p_mid1, 0.11, 0.11, 10, pal["pipe_brass"])
            add_cyl_e(extra_objs, f"{tag}_CanG_{int(ix*10)}_{int(iz*10)}", p_mid1, p_mid2, 0.092, 0.092, 10, glow_mat)
            add_cyl_e(objs, f"{tag}_CanT_{int(ix*10)}_{int(iz*10)}", p_mid2, p_top, 0.11, 0.09, 10, pal["steel_heavy"])


# ================================================================================================
# 4. ZONE A: FLEXIBLE RIBBED TACTICAL BOARDING UMBILICAL (CLAMPED TO PORT COCKPIT HATCH)
# ================================================================================================

def umbilical_center_z(x):
    t = max(0.0, min(1.0, (x - UMBILICAL_X_START) / (UMBILICAL_X_END - UMBILICAL_X_START)))
    return UMBILICAL_Z - 0.22 * math.sin(math.pi * t)


def umbilical_profile_yz(scale_r=1.0):
    pts = [
        (-1.12, -0.10),
        (-1.46,  0.34),
        (-1.52,  1.52),
        (-1.08,  2.36),
        (-0.48,  2.64),
        ( 0.48,  2.64),
        ( 1.08,  2.36),
        ( 1.52,  1.52),
        ( 1.46,  0.34),
        ( 1.12, -0.10),
    ]
    cy = 1.24
    return [(dz * scale_r, cy + (y - cy) * scale_r) for (dz, y) in pts]


def build_zone_umbilical(objs, extra_objs, pal, em):
    # 1. Corrugated Flexible Ribbed Accordion Bellows (`X = -11.35 .. -3.82`)
    n_ribs = 14
    stations = []
    for i in range(n_ribs * 2 + 1):
        u = i / float(n_ribs * 2)
        x = UMBILICAL_X_START + 0.08 + u * (UMBILICAL_X_END - UMBILICAL_X_START - 0.30)
        zc = umbilical_center_z(x)
        is_crest = (i % 2 == 1)
        r_in = 0.93 if is_crest else 1.04
        r_out = 1.10 if is_crest else 1.18
        in_ring = [(x, y, zc + dz) for (dz, y) in umbilical_profile_yz(r_in)]
        out_ring = [(x, y, zc + dz) for (dz, y) in umbilical_profile_yz(r_out)]
        stations.append((in_ring, out_ring))
    add_solid_annular_tube_e(objs, "Umbilical_FlexBellows", stations, pal["flex_rubber"], smooth=False)

    # 2. Heavy Bolted Steel & Hazard-Ochre Structural Flex-Rings + Interior Grab Handles
    for k in range(1, n_ribs, 2):
        u = (k * 2) / float(n_ribs * 2)
        x = UMBILICAL_X_START + 0.08 + u * (UMBILICAL_X_END - UMBILICAL_X_START - 0.30)
        zc = umbilical_center_z(x)
        ring_mat = pal["hazard_ochre"] if (k % 4 == 1) else pal["steel_heavy"]
        ring_stations = []
        for dx in (-0.065, 0.065):
            ir = [(x + dx, y, zc + dz) for (dz, y) in umbilical_profile_yz(0.91)]
            orr = [(x + dx, y, zc + dz) for (dz, y) in umbilical_profile_yz(1.22)]
            ring_stations.append((ir, orr))
        add_solid_annular_tube_e(objs, f"Umbilical_SteelRing_{k}", ring_stations, ring_mat, smooth=False)

    # 3. Articulated Telescoping Hydraulic Stabilizer Pistons flanking the flexing tube (safely external!)
    for sgn in (-1.0, 1.0):
        for y_p in (0.68, 2.02):
            p0 = (UMBILICAL_X_START + 0.3, y_p, umbilical_center_z(UMBILICAL_X_START + 0.3) + sgn * 1.66)
            pm = (-7.50, y_p, umbilical_center_z(-7.50) + sgn * 1.68)
            p1 = (UMBILICAL_X_END - 0.30, y_p, umbilical_center_z(UMBILICAL_X_END - 0.30) + sgn * 1.66)
            add_cyl_e(objs, f"UmbPistonA_{int(sgn)}_{int(y_p*10)}", p0, pm, 0.075, 0.075, 10, pal["steel_heavy"])
            add_cyl_e(objs, f"UmbPistonB_{int(sgn)}_{int(y_p*10)}", pm, p1, 0.052, 0.052, 10, pal["pipe_brass"])
        # Interior steel handrail / pressure pipe neatly mounted along inner waist!
        rail_pts = [(UMBILICAL_X_START + 0.3 + (i / 8.0) * 7.1, 1.05, umbilical_center_z(UMBILICAL_X_START + 0.3 + (i / 8.0) * 7.1) + sgn * 1.24) for i in range(9)]
        add_tube_e(objs, f"UmbHandrail_{int(sgn)}", rail_pts, 0.032, 8, pal["steel_heavy"])

    # 4. Flat Leveling Steel Treadplate Catwalk Walkway (`Y = 0.0`, zero floor clipping!)
    n_deck = 10
    for i in range(n_deck):
        x0 = UMBILICAL_X_START + 0.10 + (i / n_deck) * (UMBILICAL_X_END - UMBILICAL_X_START - 0.06)
        x1 = UMBILICAL_X_START + 0.10 + ((i + 1) / n_deck) * (UMBILICAL_X_END - UMBILICAL_X_START - 0.06)
        xm = (x0 + x1) * 0.5
        zc = umbilical_center_z(xm)
        add_box_e(objs, f"UmbDeck_{i}", (xm, -0.055, zc), ((x1 - x0) * 0.505, 0.055, 0.98), (0, 0, 0), pal["deck_floor"], bevel_w=0.008)
        for sgn in (-1.0, 1.0):
            add_box_e(objs, f"UmbCurb_{i}_{int(sgn)}", (xm, 0.042, zc + sgn * 1.04), ((x1 - x0) * 0.50, 0.052, 0.07), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.006)
            if i % 2 == 0:
                add_box_e(extra_objs, f"UmbStrip_{i}_{int(sgn)}", (xm, 0.070, zc + sgn * 0.96), ((x1 - x0) * 0.34, 0.014, 0.020), (0, 0, 0), em["hazard_amber"], bevel_w=0.0)
        add_box_e(objs, f"UmbTread_{i}", (xm, 0.004, zc), (0.045, 0.005, 0.86), (0, 0, 0), pal["steel_heavy"], bevel_w=0.002)

    # 5. Overhead Pressure-Equalization Pipes & Tactical Strip Lamps inside Umbilical
    for sgn in (-1.0, 1.0):
        pts = [(UMBILICAL_X_START + 0.25 + (i / 8.0) * 7.2, 2.34, umbilical_center_z(UMBILICAL_X_START + 0.25 + (i / 8.0) * 7.2) + sgn * 0.62) for i in range(9)]
        add_tube_e(objs, f"UmbPipe_{int(sgn)}", pts, 0.048, 8, pal["pipe_brass"])
    for x_lamp in (-9.6, -7.2, -5.0):
        zc = umbilical_center_z(x_lamp)
        add_box_e(objs, f"UmbLampFrame_{int(-x_lamp)}", (x_lamp, 2.48, zc), (0.48, 0.05, 0.14), (0, 0, 0), pal["steel_heavy"], bevel_w=0.008)
        add_box_e(extra_objs, f"UmbLampGlow_{int(-x_lamp)}", (x_lamp, 2.42, zc), (0.42, 0.018, 0.09), (0, 0, 0), em["ceiling_warm"], bevel_w=0.0)

    # 6. Rear Ebon Hawk Airlock Bulkhead Seal (`X = -11.40`)
    zc0 = umbilical_center_z(UMBILICAL_X_START)
    add_slab_e(objs, "UmbRearBulkhead", -11.68, -11.30, -0.18, 2.78, zc0 - 1.65, zc0 + 1.65, pal["steel_heavy"], bevel_w=0.016)
    add_box_e(objs, "UmbRearDoorLeaf", (-11.26, 1.24, zc0), (0.06, 1.12, 0.88), (0, 0, 0), pal["hull_wall"], bevel_w=0.014)
    add_cyl_e(objs, "UmbRearWheel", (-11.18, 1.24, zc0), (-11.12, 1.24, zc0), 0.28, 0.28, 14, pal["hazard_ochre"])
    add_box_e(extra_objs, "UmbRearLockGlow", (-11.24, 1.48, zc0 + 0.98), (0.02, 0.10, 0.06), (0, 0, 0), em["console_green"], bevel_w=0.0)

    # 7. Heavy Tactical Docking Clamp Collar biting onto Pirate Cockpit Port Hull (`X = -3.95 .. -3.55`)
    zc_end = UMBILICAL_Z
    clamp_stations = []
    for dx, s_in, s_out in ((-0.36, 0.88, 1.28), (-0.02, 0.86, 1.34)):
        ir = [(UMBILICAL_X_END + dx, y, zc_end + dz) for (dz, y) in umbilical_profile_yz(s_in)]
        orr = [(UMBILICAL_X_END + dx, y, zc_end + dz) for (dz, y) in umbilical_profile_yz(s_out)]
        clamp_stations.append((ir, orr))
    add_solid_annular_tube_e(objs, "Umbilical_ClampCollar", clamp_stations, pal["hazard_ochre"], smooth=False)

    # 6 External Hydraulic Grappling Claws strictly OUTSIDE outer tube shell (ZERO floor clipping!)
    for ang_deg in (15, 58, 122, 165, 200, 340):
        a = math.radians(ang_deg)
        cy, cz = 1.28 + math.sin(a) * 1.72, zc_end + math.cos(a) * 1.76
        add_box_e(objs, f"DockClaw_{ang_deg}", (-3.76, cy, cz), (0.28, 0.11, 0.14), (a, 0, 0), pal["steel_heavy"], bevel_w=0.010)
    # Glowing red breach beacons mounted cleanly inside upper collar flanks
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"BreachBeaconBase_{int(sgn)}", (-3.96, 2.08, zc_end + sgn * 1.12), (0.09, 0.12, 0.09), (0, 0, 0), pal["soot_dark"], bevel_w=0.008)
        add_box_e(extra_objs, f"BreachBeaconGlow_{int(sgn)}", (-3.92, 2.08, zc_end + sgn * 1.06), (0.06, 0.08, 0.06), (0, 0, 0), em["hazard_red"], bevel_w=0.0)


# ================================================================================================
# 5. ZONE B: CRAMPED SOOT-STREAKED PIRATE COCKPIT (CREW OF 4) + AFT BULKHEAD AIRLOCK
# ================================================================================================

def add_pirate_chair_e(objs, tag, pos_e, yaw_rad, mat_main, mat_patch, pal, variant=0):
    """Distinct mismatched patched pirate bridge chair (fixed local-axis recline, grounded at Y=0)."""
    cx, cy, cz = pos_e
    rot_y = Matrix.Rotation(yaw_rad, 3, "Y")

    def l2e(lx, ly, lz):
        v = rot_y @ Vector((lx, ly, lz))
        return (cx + v.x, cy + v.y, cz + v.z)

    # Bolted octagonal steel base + rusted hydraulic pedestal
    add_cyl_e(objs, f"{tag}_Base", (cx, 0.0, cz), (cx, 0.07, cz), 0.34, 0.27, 12, pal["rib_rust"])
    add_cyl_e(objs, f"{tag}_Col", (cx, 0.07, cz), (cx, 0.44, cz), 0.082, 0.068, 12, pal["steel_heavy"])
    # Seat pan + contoured side bolsters + cushion + duct-tape/vinyl repair patch!
    add_box_e(objs, f"{tag}_Pan", l2e(0.0, 0.46, 0.0), (0.29, 0.042, 0.28), (0.0, yaw_rad, 0.0), pal["steel_heavy"], bevel_w=0.010)
    add_box_e(objs, f"{tag}_Seat", l2e(0.0, 0.525, -0.01), (0.26, 0.052, 0.26), (0.0, yaw_rad, 0.0), mat_main, bevel_w=0.018)
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"{tag}_Bolster_{int(sgn)}", l2e(sgn * 0.24, 0.57, -0.02), (0.055, 0.048, 0.24), (0.0, yaw_rad, 0.0), mat_main, bevel_w=0.016)
    add_box_e(objs, f"{tag}_SeatPatch", l2e(0.08 if variant % 2 == 0 else -0.08, 0.580, -0.04), (0.11, 0.008, 0.12), (0.0, yaw_rad + 0.18, 0.0), mat_patch, bevel_w=0.003)

    # Properly reclined backrest (pitch around LOCAL chair X, then yaw around world Y!)
    back_h = 0.34 if variant < 2 else 0.25
    recline = 0.16
    add_box_e(objs, f"{tag}_BackFrame", l2e(0.0, 0.55 + back_h, 0.28), (0.28, back_h, 0.040), (recline, yaw_rad, 0.0), pal["rib_rust"], bevel_w=0.012)
    add_box_e(objs, f"{tag}_BackPad", l2e(0.0, 0.56 + back_h, 0.24), (0.24, back_h * 0.88, 0.048), (recline, yaw_rad, 0.0), mat_main, bevel_w=0.018)
    if variant < 2:
        add_box_e(objs, f"{tag}_Headrest", l2e(0.0, 1.32, 0.34), (0.17, 0.105, 0.055), (0.08, yaw_rad, 0.04 if variant == 1 else 0.0), mat_patch if variant == 1 else mat_main, bevel_w=0.018)
        add_box_e(objs, f"{tag}_BackPatch", l2e(-0.10, 0.96, 0.205), (0.10, 0.11, 0.014), (recline, yaw_rad, 0.0), mat_patch, bevel_w=0.004)
    # Armrests (one taped with mismatched patch!)
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"{tag}_ArmPost_{int(sgn)}", l2e(sgn * 0.30, 0.59, 0.06), (0.025, 0.12, 0.03), (0.0, yaw_rad, 0.0), pal["steel_heavy"], bevel_w=0.005)
        arm_m = mat_patch if (sgn > 0 and variant == 1) else mat_main
        add_box_e(objs, f"{tag}_ArmPad_{int(sgn)}", l2e(sgn * 0.30, 0.72, 0.02), (0.045, 0.032, 0.21), (0.0, yaw_rad, 0.0), arm_m, bevel_w=0.012)


def add_cracked_crt_screen_e(objs, extra_objs, tag, center_e, half_wh, rot_e, em_bright, em_dim, pal, cracked=True, hud_style=0):
    """
    Detailed retro 3951 BBY CRT viewscreen:
      * Heavy recessed dark steel CRT hood bezel
      * Deep dark reflective CRT glass well (never blown-out white!)
      * Crisp glowing phosphor amber/green tactical HUD bars, radar scope & scanline grid!
      * Multi-branch organic jagged spiderweb crack lines + chipped shard corner!
    """
    w, h = half_wh
    rm = rot_e_mat3(rot_e)
    fwd = rm @ Vector((0, 0, 1))
    up = rm @ Vector((0, 1, 0))
    right = rm @ Vector((1, 0, 0))
    c0 = Vector(center_e)

    def l2e(lx, ly, lz):
        p = c0 + right * lx + up * ly + fwd * lz
        return (p.x, p.y, p.z)

    # Outer bezel box + top glare hood lip + recessed dark CRT glass backing
    add_box_e(objs, f"{tag}_Bezel", center_e, (w + 0.048, h + 0.048, 0.036), rot_e, pal["soot_dark"], bevel_w=0.009)
    add_box_e(objs, f"{tag}_Hood", l2e(0.0, h + 0.036, 0.052), (w + 0.048, 0.014, 0.048), rot_e, pal["steel_heavy"], bevel_w=0.005)
    add_box_e(objs, f"{tag}_Glass", l2e(0.0, 0.0, 0.036), (w, h, 0.005), rot_e, pal["crt_well"], bevel_w=0.0)

    # Subtle glowing phosphor backlight glow frame + retro tactical vector HUD graphics!
    add_box_e(extra_objs, f"{tag}_GlowBg", l2e(0.0, 0.0, 0.041), (w * 0.94, h * 0.90, 0.003), rot_e, em_dim, bevel_w=0.0)
    # Border frame lines
    add_box_e(extra_objs, f"{tag}_HudTop", l2e(0.0, h * 0.78, 0.044), (w * 0.88, 0.007, 0.003), rot_e, em_bright, bevel_w=0.0)
    add_box_e(extra_objs, f"{tag}_HudBot", l2e(0.0, -h * 0.78, 0.044), (w * 0.88, 0.007, 0.003), rot_e, em_bright, bevel_w=0.0)
    if hud_style % 2 == 0:
        # Tactical bar-graph telemetry + target crosshair lines
        for bi in range(5):
            bx = -w * 0.68 + bi * (w * 0.16)
            bh = h * (0.22 + 0.13 * ((bi * 3 + hud_style) % 4))
            add_box_e(extra_objs, f"{tag}_Bar_{bi}", l2e(bx, -h * 0.60 + bh, 0.045), (w * 0.045, bh, 0.003), rot_e, em_bright, bevel_w=0.0)
        # Right-side radar scope diamond/crosshair
        add_box_e(extra_objs, f"{tag}_ScopeH", l2e(w * 0.36, 0.0, 0.045), (w * 0.34, 0.006, 0.003), rot_e, em_bright, bevel_w=0.0)
        add_box_e(extra_objs, f"{tag}_ScopeV", l2e(w * 0.36, 0.0, 0.045), (0.006, h * 0.56, 0.003), rot_e, em_bright, bevel_w=0.0)
        add_box_e(extra_objs, f"{tag}_Blip", l2e(w * 0.44, h * 0.22, 0.046), (0.018, 0.018, 0.003), rot_e, em_bright, bevel_w=0.0)
    else:
        # Horizontal telemetry text readout stripes + ship hull box
        for li in range(5):
            ly = h * 0.52 - li * (h * 0.26)
            lw = w * (0.38 if li % 2 == 0 else 0.26)
            add_box_e(extra_objs, f"{tag}_Line_{li}", l2e(-w * 0.36, ly, 0.045), (lw, 0.008, 0.003), rot_e, em_bright, bevel_w=0.0)
        add_box_e(extra_objs, f"{tag}_HullBox", l2e(w * 0.40, 0.0, 0.045), (w * 0.26, h * 0.44, 0.003), rot_e, em_bright, bevel_w=0.0)
        add_box_e(objs, f"{tag}_HullInner", l2e(w * 0.40, 0.0, 0.047), (w * 0.21, h * 0.35, 0.003), rot_e, pal["crt_well"], bevel_w=0.0)

    if cracked:
        # Organic multi-segment spiderweb impact fracture radiating from an off-center chip point!
        imp = l2e(-w * 0.22, h * 0.16, 0.050)
        branches = [
            [imp, l2e(-w * 0.52, h * 0.44, 0.050), l2e(-w * 0.88, h * 0.78, 0.050)],
            [imp, l2e( w * 0.14, h * 0.06, 0.050), l2e( w * 0.46, -h * 0.28, 0.050), l2e( w * 0.86, -h * 0.62, 0.050)],
            [imp, l2e(-w * 0.34, -h * 0.26, 0.050), l2e(-w * 0.62, -h * 0.78, 0.050)],
            [imp, l2e( w * 0.10, h * 0.48, 0.050), l2e( w * 0.32, h * 0.84, 0.050)],
            [l2e( w * 0.14, h * 0.06, 0.050), l2e( w * 0.24, -h * 0.58, 0.050)],
        ]
        for bi, bpts in enumerate(branches):
            for si in range(len(bpts) - 1):
                rad = 0.0055 if si == 0 else 0.0038
                add_cyl_e(objs, f"{tag}_Crk_{bi}_{si}", bpts[si], bpts[si + 1], rad, rad * 0.85, 6, pal["soot_dark"])


def build_zone_cockpit(objs, extra_objs, pal, em):
    # --------------------------------------------------------------------------------------------
    # A. SOLID FLOOR DECK WITH REAL RECESSED CENTER CABLE TRENCH (`Y = -0.12`) & FLUSH GRATES
    # --------------------------------------------------------------------------------------------
    # Port & Starboard main deck slabs flanking the recessed center trench (`X = -0.44 .. +0.44, Z = -5.7 .. -1.8`)
    add_slab_e(objs, "CkFloorPort", -3.75, -0.44, -0.26, 0.00, -8.75, -1.32, pal["deck_floor"], bevel_w=0.010)
    add_slab_e(objs, "CkFloorStbd",  0.44,  3.75, -0.26, 0.00, -8.75, -1.32, pal["deck_floor"], bevel_w=0.010)
    add_slab_e(objs, "CkFloorFwd",  -0.46,  0.46, -0.26, 0.00, -8.75, -5.70, pal["deck_floor"], bevel_w=0.010)
    add_slab_e(objs, "CkFloorAft",  -0.46,  0.46, -0.26, 0.00, -1.80, -1.32, pal["deck_floor"], bevel_w=0.010)
    # Recessed sub-deck trench bottom + brass/rubber power pipes running underneath!
    add_slab_e(objs, "CkTrenchBot", -0.48,  0.48, -0.26, -0.12, -5.75, -1.75, pal["soot_dark"], bevel_w=0.006)
    add_cyl_e(objs, "CkSubPipe1", (-0.22, -0.075, -5.68), (-0.22, -0.075, -1.82), 0.036, 0.036, 8, pal["pipe_brass"])
    add_cyl_e(objs, "CkSubPipe2", ( 0.18, -0.080, -5.68), ( 0.18, -0.080, -1.82), 0.030, 0.030, 8, pal["rib_rust"])
    # Flush steel floor-grating crossbars spanning the trench at `Y = -0.014 .. 0.000`
    for iz in range(15):
        z = -5.58 + iz * 0.265
        add_box_e(objs, f"CkGrateBar_{iz}", (0.0, -0.008, z), (0.43, 0.008, 0.032), (0, 0, 0), pal["steel_heavy"], bevel_w=0.002)
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"CkGrateRail_{int(sgn)}", (sgn * 0.44, -0.004, -3.75), (0.038, 0.008, 1.98), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.003)

    # --------------------------------------------------------------------------------------------
    # B. WATERTIGHT PORT WALL (WITH REAL AIRLOCK CUTOUT), STARBOARD WALL, CEILING & BOW ENCLOSURE
    # --------------------------------------------------------------------------------------------
    # Port wall with real open doorway cutout (`Z = -4.55 .. -2.35, Y = 0.0 .. 2.48`)
    add_slab_e(objs, "CkWallPortAft", -3.90, -3.60, 0.0, 2.50, -2.35, -1.32, pal["hull_wall"], bevel_w=0.014)
    add_slab_e(objs, "CkWallPortFwd", -3.90, -3.60, 0.0, 2.50, -6.25, -4.55, pal["hull_wall"], bevel_w=0.014)
    add_slab_e(objs, "CkWallPortLintel", -3.90, -3.60, 2.48, 3.55, -6.25, -1.32, pal["hull_wall"], bevel_w=0.014)
    # Heavy rusted coaming frame + breached swung airlock door
    add_box_e(objs, "PortHatchFrameTop", (-3.56, 2.50, UMBILICAL_Z), (0.14, 0.10, 1.24), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.012)
    add_box_e(objs, "PortHatchFrameFore", (-3.56, 1.24, -4.58), (0.14, 1.26, 0.10), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.012)
    add_box_e(objs, "PortHatchFrameAft", (-3.56, 1.24, -2.32), (0.14, 1.26, 0.10), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.012)
    add_box_e(objs, "PortHatchSwungDoor", (-3.06, 1.18, -1.96), (0.06, 1.12, 0.68), (0, 0.92, 0), pal["steel_heavy"], bevel_w=0.014)
    add_cyl_e(objs, "PortHatchWheel", (-2.94, 1.18, -1.86), (-2.88, 1.18, -1.80), 0.20, 0.20, 12, pal["rib_rust"])

    # Starboard solid wall (`Z = -6.25 .. -1.32`) + Sparking Open Fuse Box (shader handles soot plume!)
    add_slab_e(objs, "CkWallStbd", 3.60, 3.90, 0.0, 2.55, -6.25, -1.32, pal["hull_wall"], bevel_w=0.014)
    add_box_e(objs, "StbdFuseBox", (3.52, 1.48, -2.35), (0.12, 0.42, 0.36), (0, 0, 0), pal["soot_dark"], bevel_w=0.010)
    add_box_e(objs, "StbdFuseDoor", (3.40, 1.48, -1.98), (0.03, 0.38, 0.22), (0, 0.68, 0), pal["rib_rust"], bevel_w=0.006)
    add_box_e(extra_objs, "StbdFuseSpark", (3.44, 1.54, -2.32), (0.015, 0.05, 0.08), (0, 0, 0), em["hazard_amber"], bevel_w=0.0)

    # Watertight Upper 45-degree Chamfered Ceiling Haunches (exact corner-to-corner solid quads!)
    # Main cabin haunches (`Z = -6.20 .. -1.32`): `(±3.60, 2.40) -> (±2.42, 3.45)`
    add_quad_wall_e(objs, "CkHaunchL", (-3.60, 2.40, -1.32), (-3.60, 2.40, -6.22), (-2.42, 3.46, -6.22), (-2.42, 3.46, -1.32), 0.26, pal["hull_wall"])
    add_quad_wall_e(objs, "CkHaunchR", ( 3.60, 2.40, -6.22), ( 3.60, 2.40, -1.32), ( 2.42, 3.46, -1.32), ( 2.42, 3.46, -6.22), 0.26, pal["hull_wall"])
    # Tapered bow upper haunches (`Z = -6.22 .. -8.62`): seamlessly connects `(±3.60, 2.40, -6.22)` -> `(±2.65, 2.58, -8.62)` -> `(±2.00, 3.46, -8.62)` -> `(±2.42, 3.46, -6.22)`!
    add_quad_wall_e(objs, "CkBowHaunchL", (-3.60, 2.40, -6.22), (-2.65, 2.58, -8.62), (-2.00, 3.46, -8.62), (-2.42, 3.46, -6.22), 0.26, pal["hull_wall"])
    add_quad_wall_e(objs, "CkBowHaunchR", ( 2.65, 2.58, -8.62), ( 3.60, 2.40, -6.22), ( 2.42, 3.46, -6.22), ( 2.00, 3.46, -8.62), 0.26, pal["hull_wall"])
    # Flat vaulted ceiling crown sealing cleanly over the entire cockpit
    add_slab_e(objs, "CkCeiling", -2.55, 2.55, 3.44, 3.74, -8.72, -1.32, pal["soot_dark"], bevel_w=0.014)

    # Heavy Structural Cockpit Ceiling & Wall Arch Ribs (KOTOR Harbinger silhouette!)
    for rz in (-1.65, -3.95, -6.18):
        for sgn in (-1.0, 1.0):
            if not (sgn < 0 and abs(rz + 3.95) < 0.8):
                add_box_e(objs, f"CkRibWall_{int(-rz*10)}_{int(sgn)}", (sgn * 3.44, 1.22, rz), (0.16, 1.24, 0.16), (0, 0, 0), pal["rib_rust"], bevel_w=0.014)
            add_box_e(objs, f"CkRibHaunch_{int(-rz*10)}_{int(sgn)}", (sgn * 2.94, 2.88, rz), (0.14, 0.78, 0.17), (0, 0, sgn * 0.82), pal["rib_rust"], bevel_w=0.014)
        add_box_e(objs, f"CkRibTop_{int(-rz*10)}", (0.0, 3.30, rz), (2.42, 0.15, 0.17), (0, 0, 0), pal["rib_rust"], bevel_w=0.014)

    # Overhead Cockpit Light Bars (1 sickly green-cyan fluorescent, 1 crooked warm work lamp!)
    add_box_e(objs, "CkLightFrame1", (0.0, 3.38, -2.80), (0.95, 0.06, 0.18), (0, 0, 0), pal["steel_heavy"], bevel_w=0.008)
    add_box_e(extra_objs, "CkLightGlow1", (0.0, 3.31, -2.80), (0.86, 0.018, 0.11), (0, 0, 0), em["ceiling_cool"], bevel_w=0.0)
    add_box_e(objs, "CkLightFrame2", (0.08, 3.34, -5.15), (0.92, 0.06, 0.18), (0.04, 0.04, -0.05), pal["steel_heavy"], bevel_w=0.008)
    add_box_e(extra_objs, "CkLightGlow2", (0.08, 3.27, -5.15), (0.82, 0.018, 0.11), (0.04, 0.04, -0.05), em["ceiling_warm"], bevel_w=0.0)

    # --------------------------------------------------------------------------------------------
    # C. WATERTIGHT 5-PANE REINFORCED ARMORED SPACE VIEWPORT GALLERY + EXTERIOR BOW NOSE
    # --------------------------------------------------------------------------------------------
    # Forward bow apron (`Y = 0..1.20`), upper brow (`Y = 2.58..3.48`), sealed cleanly to bow haunches!
    add_slab_e(objs, "CkBowApron", -2.75, 2.75, 0.0, 1.20, -8.84, -8.48, pal["hull_wall"], bevel_w=0.016)
    add_quad_wall_e(objs, "CkBowBrow", (-2.65, 2.58, -8.62), (2.65, 2.58, -8.62), (2.05, 3.48, -8.62), (-2.05, 3.48, -8.62), -0.26, pal["hull_wall"])
    # Side-cheek lower aprons & armored mullion frames (`(±3.60, -6.22) -> (±2.65, -8.62)` — 100% seamless!)
    add_quad_wall_e(objs, "CkCheekLowL", (-3.60, 0.0, -6.22), (-2.65, 0.0, -8.62), (-2.65, 1.22, -8.62), (-3.60, 1.22, -6.22), 0.24, pal["hull_wall"])
    add_quad_wall_e(objs, "CkCheekLowR", ( 2.65, 0.0, -8.62), ( 3.60, 0.0, -6.22), ( 3.60, 1.22, -6.22), ( 2.65, 1.22, -8.62), 0.24, pal["hull_wall"])
    # Heavy bolted armored mullions & sills framing all 5 open space viewports!
    for sgn in (-1.0, 1.0):
        # Sill & top window beam running directly from `(-3.58, -6.22)` to `(-2.65, -8.60)`!
        add_cyl_e(objs, f"CkCheekSill_{int(sgn)}", (sgn * 3.56, 1.22, -6.22), (sgn * 2.66, 1.22, -8.58), 0.095, 0.095, 8, pal["rib_rust"])
        add_cyl_e(objs, f"CkCheekHead_{int(sgn)}", (sgn * 3.56, 2.40, -6.22), (sgn * 2.66, 2.56, -8.58), 0.095, 0.095, 8, pal["rib_rust"])
        # Vertical armored corner pillars at `Z = -6.24` and `Z = -8.56` + center cheek divider strut
        add_cyl_e(objs, f"CkCheekPostA_{int(sgn)}", (sgn * 3.54, 1.18, -6.24), (sgn * 3.54, 2.44, -6.24), 0.11, 0.11, 8, pal["steel_heavy"])
        add_cyl_e(objs, f"CkCheekPostB_{int(sgn)}", (sgn * 2.66, 1.18, -8.56), (sgn * 2.66, 2.60, -8.56), 0.12, 0.12, 8, pal["steel_heavy"])
        add_cyl_e(objs, f"CkCheekMid_{int(sgn)}",   (sgn * 3.10, 1.20, -7.40), (sgn * 3.10, 2.50, -7.40), 0.068, 0.068, 8, pal["steel_heavy"])
    add_box_e(objs, "CkFwdSill", (0.0, 1.21, -8.56), (2.72, 0.08, 0.18), (0, 0, 0), pal["rib_rust"], bevel_w=0.012)
    add_box_e(objs, "CkFwdHeader", (0.0, 2.58, -8.54), (2.72, 0.09, 0.18), (0, 0, 0), pal["rib_rust"], bevel_w=0.012)
    for mx in (-1.10, 1.10):
        add_box_e(objs, f"CkFwdMull_{int(mx*10)}", (mx, 1.90, -8.55), (0.10, 0.72, 0.14), (-0.06, 0, 0), pal["steel_heavy"], bevel_w=0.012)
    # Overhead bridge switch-bank bar right above the viewport
    add_box_e(objs, "CkOverheadSwitches", (0.0, 2.72, -8.14), (1.92, 0.10, 0.24), (0.45, 0, 0), pal["soot_dark"], bevel_w=0.010)
    for i in range(7):
        sx = -1.35 + i * 0.45
        add_box_e(extra_objs, f"CkOvLed_{i}", (sx, 2.66, -7.98), (0.045, 0.016, 0.016), (0.45, 0, 0), em["console_amber"] if i % 2 == 0 else em["hazard_red"], bevel_w=0.0)

    # Exterior Battered Freighter Bow Nose & Sensor Mandible Prongs visible outside viewports!
    add_box_e(objs, "ExtBowDeck", (0.0, 0.68, -10.35), (2.35, 0.28, 1.65), (0.04, 0, 0), pal["hull_wall"], bevel_w=0.04)
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"ExtMandible_{int(sgn)}", (sgn * 1.68, 0.78, -11.40), (0.58, 0.22, 1.85), (0.02, -sgn * 0.08, 0), pal["rib_rust"], bevel_w=0.03)
        add_cyl_e(objs, f"ExtAntenna_{int(sgn)}", (sgn * 1.95, 0.96, -10.60), (sgn * 2.08, 1.08, -12.85), 0.055, 0.022, 10, pal["steel_heavy"])
        add_box_e(extra_objs, f"ExtNavLight_{int(sgn)}", (sgn * 2.08, 1.08, -12.88), (0.04, 0.04, 0.04), (0, 0, 0), em["hazard_red"] if sgn < 0 else em["console_green"], bevel_w=0.0)

    # DOCKED *EBON HAWK* FORWARD BOW MANDIBLE & LASER CANNON VISIBLE RIGHT OUTSIDE PORT-FORWARD VIEWPORTS!
    # Anchored cleanly on the port flank (`X = -7.8..-3.8, Z = -14.2..-8.4, Y = 1.2..2.2`) showing where your ship docked!
    eh_yaw = -0.34
    add_box_e(objs, "DockedEH_MandibleStbd", (-5.45, 1.52, -11.80), (0.92, 0.36, 2.75), (0.03, eh_yaw, -0.05), pal["ehawk_cream"], bevel_w=0.04)
    add_box_e(objs, "DockedEH_MandiblePort", (-8.15, 1.48, -12.70), (0.88, 0.34, 2.65), (0.03, eh_yaw, -0.05), pal["ehawk_cream"], bevel_w=0.04)
    add_box_e(objs, "DockedEH_CrimsonStripe", (-5.35, 1.90, -11.65), (0.42, 0.03, 1.85), (0.03, eh_yaw, -0.05), pal["exchange_crimson"], bevel_w=0.010)
    add_box_e(objs, "DockedEH_SaucerFlank", (-7.60, 1.62, -9.20), (2.30, 0.56, 1.85), (0.02, eh_yaw, -0.05), pal["ehawk_cream"], bevel_w=0.05)
    add_cyl_e(objs, "DockedEH_LaserCannon", (-4.85, 1.64, -10.80), (-3.95, 1.66, -13.90), 0.11, 0.065, 10, pal["steel_heavy"])
    add_box_e(extra_objs, "DockedEH_CockpitGlow", (-6.25, 1.96, -9.55), (0.55, 0.14, 0.12), (0.0, eh_yaw, 0.0), em["fuel_amber"], bevel_w=0.0)
    add_box_e(extra_objs, "DockedEH_NavBeacon", (-4.42, 1.88, -14.25), (0.08, 0.08, 0.08), (0, 0, 0), em["console_green"], bevel_w=0.0)

    # Welded scrap repair hull patch + organic glossy oil puddle inside cockpit deck!
    add_box_e(objs, "CkWeldedPatch1", (-1.85, 0.008, -3.20), (0.62, 0.008, 0.48), (0, 0.16, 0), pal["weld_patch"], bevel_w=0.004)
    add_box_e(objs, "CkWeldedWallPatch", (3.57, 1.82, -5.65), (0.03, 0.44, 0.52), (0.10, 0, 0), pal["weld_patch"], bevel_w=0.006)
    add_organic_oil_puddle_e(objs, "CkOilPuddle", -1.45, -4.15, 0.72, 0.54, 1.3, pal["oil_puddle"])

    # --------------------------------------------------------------------------------------------
    # D. 4 MISMATCHED PATCHED CREW SEATS, CONSOLES, CRACKED CRT SCREENS & FLIGHT RECORDER
    # --------------------------------------------------------------------------------------------
    add_box_e(objs, "CkFwdDeskBase", (0.0, 0.38, -7.96), (2.35, 0.38, 0.48), (0, 0, 0), pal["soot_dark"], bevel_w=0.014)
    add_box_e(objs, "CkFwdDeskTop", (0.0, 0.84, -7.82), (2.42, 0.09, 0.56), (0.14, 0, 0), pal["steel_heavy"], bevel_w=0.014)
    add_box_e(objs, "CkCenterPedestal", (0.0, 0.52, -7.05), (0.34, 0.42, 0.38), (0, 0, 0), pal["rib_rust"], bevel_w=0.012)
    for tx in (-0.10, 0.0, 0.10):
        add_cyl_e(objs, f"CkThrottle_{int(tx*100)}", (tx, 0.92, -7.08), (tx, 1.12, -7.14), 0.014, 0.012, 8, pal["steel_heavy"])
        add_box_e(objs, f"CkThrottleKnob_{int(tx*100)}", (tx, 1.13, -7.15), (0.032, 0.020, 0.022), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.005)
    # Indicator key-clusters along desk edge
    for kx in (-1.55, -0.58, 0.58, 1.55):
        add_box_e(objs, f"CkKeyPad_{int(kx*10)}", (kx, 0.92, -7.36), (0.18, 0.022, 0.09), (0.16, 0, 0), pal["soot_dark"], bevel_w=0.004)
        add_box_e(extra_objs, f"CkKeyLed_{int(kx*10)}", (kx, 0.945, -7.35), (0.12, 0.008, 0.022), (0.16, 0, 0), em["console_amber"] if kx > 0 else em["console_green"], bevel_w=0.0)
    # Dual Pilot Yokes at X = ±1.05
    for sgn, tag in ((-1.0, "Port"), (1.0, "Stbd")):
        add_cyl_e(objs, f"YokeCol_{tag}", (sgn * 1.05, 0.78, -7.36), (sgn * 1.05, 0.94, -7.12), 0.028, 0.024, 10, pal["steel_heavy"])
        add_box_e(objs, f"YokeBar_{tag}", (sgn * 1.05, 0.95, -7.10), (0.18, 0.025, 0.025), (0, 0, 0), pal["flex_rubber"], bevel_w=0.006)
        for h_sgn in (-1.0, 1.0):
            add_cyl_e(objs, f"YokeGrip_{tag}_{int(h_sgn)}", (sgn * 1.05 + h_sgn * 0.16, 0.92, -7.10), (sgn * 1.05 + h_sgn * 0.18, 1.09, -7.08), 0.022, 0.020, 8, pal["flex_rubber"])

    # Cracked Retro CRT Amber & Green Viewscreens across forward console!
    add_cracked_crt_screen_e(objs, extra_objs, "ScrFwdStbdMain", (1.12, 1.08, -7.65), (0.36, 0.18), (-0.36, -0.08, 0.0), em["console_amber"], em["console_amber_dim"], pal, cracked=True, hud_style=0)
    add_cracked_crt_screen_e(objs, extra_objs, "ScrFwdCenter",   (0.00, 1.08, -7.70), (0.32, 0.17), (-0.36,  0.00, 0.0), em["console_green"], em["console_green_dim"], pal, cracked=True, hud_style=1)
    add_cracked_crt_screen_e(objs, extra_objs, "ScrFwdPortMain", (-1.12, 1.08, -7.65), (0.36, 0.18), (-0.36, 0.08, 0.0), em["console_green"], em["console_green_dim"], pal, cracked=True, hud_style=2)
    add_cracked_crt_screen_e(objs, extra_objs, "ScrFwdPortAux",  (-1.86, 1.04, -7.42), (0.20, 0.14), (-0.32, 0.34, 0.0), em["console_amber"], em["console_amber_dim"], pal, cracked=False, hud_style=3)
    add_cracked_crt_screen_e(objs, extra_objs, "ScrFwdStbdAux",  ( 1.86, 1.04, -7.42), (0.20, 0.14), (-0.32,-0.34, 0.0), em["console_amber"], em["console_amber_dim"], pal, cracked=True, hud_style=1)

    # Seat 1 (Forward Starboard Pilot) & Seat 2 (Forward Port Co-Pilot — mismatched & swiveled!)
    add_pirate_chair_e(objs, "ChairPilotStbd", (1.05, 0.0, -6.52), -0.06, pal["leather_dark"], pal["vinyl_patch"], pal, variant=0)
    add_pirate_chair_e(objs, "ChairCoPilotPort", (-1.05, 0.0, -6.52), 0.24, pal["vinyl_patch"], pal["flex_rubber"], pal, variant=1)

    # Station 3: Aft Starboard Comms / Slicing Rack (`X = +3.15, Z = -4.25`) + Chair (`X = +2.25, Z = -4.25`)
    add_box_e(objs, "StbdConsoleCab", (3.24, 0.56, -4.25), (0.34, 0.56, 0.92), (0, 0, 0), pal["soot_dark"], bevel_w=0.014)
    add_box_e(objs, "StbdConsoleHood", (3.32, 1.56, -4.25), (0.26, 0.44, 0.88), (0, 0, 0), pal["rib_rust"], bevel_w=0.014)
    add_cracked_crt_screen_e(objs, extra_objs, "ScrStbdTop", (3.02, 1.58, -4.58), (0.27, 0.18), (-0.08, -math.pi * 0.5, 0.0), em["console_amber"], em["console_amber_dim"], pal, cracked=True, hud_style=0)
    add_cracked_crt_screen_e(objs, extra_objs, "ScrStbdBot", (3.02, 1.58, -3.90), (0.25, 0.17), (-0.08, -math.pi * 0.5, 0.0), em["console_green"], em["console_green_dim"], pal, cracked=False, hud_style=1)
    add_box_e(objs, "ScrStbdKey", (2.94, 1.12, -4.25), (0.14, 0.04, 0.68), (0, 0, 0.18), pal["steel_heavy"], bevel_w=0.008)
    add_pirate_chair_e(objs, "ChairCommsStbd", (2.25, 0.0, -4.25), -math.pi * 0.5 + 0.22, pal["leather_dark"], pal["smuggler_khaki"], pal, variant=2)

    # Station 4: Mid-Port Astrogation / Damage-Control Terminal (`X = -3.20, Z = -5.55`) + Chair
    add_box_e(objs, "PortConsoleCab", (-3.22, 0.56, -5.55), (0.34, 0.56, 0.68), (0, 0, 0), pal["soot_dark"], bevel_w=0.014)
    add_box_e(objs, "PortConsoleTop", (-3.26, 1.48, -5.55), (0.28, 0.38, 0.64), (0, 0, 0), pal["steel_heavy"], bevel_w=0.014)
    add_cracked_crt_screen_e(objs, extra_objs, "ScrPortNav", (-2.96, 1.50, -5.55), (0.32, 0.20), (-0.10, math.pi * 0.5, 0.0), em["console_green"], em["console_green_dim"], pal, cracked=True, hud_style=2)
    add_box_e(extra_objs, "ScrPortBreachWarn", (-2.95, 1.16, -5.18), (0.02, 0.06, 0.12), (0, 0, 0), em["hazard_red"], bevel_w=0.0)
    add_pirate_chair_e(objs, "ChairNavPort", (-2.25, 0.0, -5.55), math.pi * 0.5 - 0.35, pal["vinyl_patch"], pal["leather_dark"], pal, variant=3)

    # Interactive Scorched Flight Recorder Terminal & Salvage Tool Crate in Starboard-Aft Cockpit (`X = +2.75, Z = -2.10`)
    add_box_e(objs, "FlightRecorderPed", (2.78, 0.52, -2.10), (0.46, 0.52, 0.42), (0, 0.22, 0), pal["exchange_crimson"], bevel_w=0.014)
    add_box_e(objs, "FlightRecorderUnit", (2.78, 1.16, -2.08), (0.32, 0.16, 0.26), (0.18, 0.22, 0), pal["soot_dark"], bevel_w=0.010)
    add_box_e(extra_objs, "FlightRecorderGlow", (2.68, 1.24, -2.30), (0.18, 0.06, 0.014), (0.18, 0.22, 0), em["console_amber"], bevel_w=0.0)

    # --------------------------------------------------------------------------------------------
    # E. DANGLING POWER CONDUITS, HANGING BROKEN CEILING GRATE & CABLE LOOPS
    # --------------------------------------------------------------------------------------------
    add_catenary_cable_e(objs, "CkCable1", (-2.45, 3.22, -6.10), (2.40, 3.18, -5.65), sag=0.40, radius=0.036, mat=pal["flex_rubber"])
    add_catenary_cable_e(objs, "CkCable2", (-2.30, 3.24, -5.85), (2.35, 3.20, -6.05), sag=0.50, radius=0.024, mat=pal["pipe_brass"])
    add_catenary_cable_e(objs, "CkCable2b", (-2.40, 3.16, -6.30), (1.95, 3.20, -5.25), sag=0.56, radius=0.018, mat=pal["hazard_ochre"])
    add_catenary_cable_e(objs, "CkCable3", (-2.35, 3.20, -2.60), (2.35, 3.22, -3.10), sag=0.36, radius=0.032, mat=pal["flex_rubber"])
    add_catenary_cable_e(objs, "CkCable3b", (-2.25, 3.18, -2.90), (2.15, 3.16, -2.40), sag=0.46, radius=0.020, mat=pal["pipe_brass"])
    add_catenary_cable_e(objs, "CkCable4", (3.35, 2.75, -5.20), (3.30, 1.98, -3.55), sag=0.42, radius=0.026, mat=pal["flex_rubber"])
    add_catenary_cable_e(objs, "CkCable5", (-3.35, 2.85, -4.90), (-3.28, 1.88, -6.05), sag=0.35, radius=0.024, mat=pal["pipe_brass"])
    add_catenary_cable_e(objs, "CkCable6", (2.95, 2.40, -2.45), (3.42, 1.65, -2.35), sag=0.28, radius=0.020, mat=pal["hazard_ochre"])
    # Hanging crooked broken ceiling ventilation louver dangling safely high at Y = 3.15!
    add_box_e(objs, "CkBrokenVent", (1.35, 3.18, -4.65), (0.42, 0.022, 0.28), (0.28, 0.14, -0.34), pal["rib_rust"], bevel_w=0.006)

    # --------------------------------------------------------------------------------------------
    # F. AFT BULKHEAD BLAST DOOR (`Z = -1.40`) & ARMORED AIRLOCK CORRIDOR (`Z = -1.40 .. +1.10`)
    # --------------------------------------------------------------------------------------------
    add_slab_e(objs, "CkAftWallL", -3.75, -1.35, 0.0, 3.50, -1.56, -1.24, pal["hull_wall"], bevel_w=0.016)
    add_slab_e(objs, "CkAftWallR",  1.35,  3.75, 0.0, 3.50, -1.56, -1.24, pal["hull_wall"], bevel_w=0.016)
    add_slab_e(objs, "CkAftWallTop", -1.40, 1.40, 2.70, 3.55, -1.56, -1.24, pal["hull_wall"], bevel_w=0.016)

    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"AftDoorJamb_{int(sgn)}", (sgn * 1.44, 1.35, -1.40), (0.14, 1.38, 0.24), (0, 0, 0), pal["steel_heavy"], bevel_w=0.016)
        add_box_e(objs, f"AftDoorChamfer_{int(sgn)}", (sgn * 1.18, 2.52, -1.40), (0.12, 0.36, 0.24), (0, 0, sgn * 0.78), pal["hazard_ochre"], bevel_w=0.012)
        add_box_e(objs, f"AftDoorLeaf_{int(sgn)}", (sgn * 1.31, 1.32, -1.40), (0.10, 1.30, 0.08), (0, 0, 0), pal["rib_rust"], bevel_w=0.012)
        add_box_e(objs, f"AftDoorTooth_{int(sgn)}", (sgn * 1.24, 1.32, -1.40), (0.04, 0.52, 0.09), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.008)
    add_box_e(objs, "AftDoorLintel", (0.0, 2.76, -1.40), (1.58, 0.14, 0.25), (0, 0, 0), pal["steel_heavy"], bevel_w=0.016)
    add_box_e(objs, "AftDoorKeypad", (1.68, 1.35, -1.59), (0.14, 0.20, 0.05), (0, 0, 0), pal["soot_dark"], bevel_w=0.008)
    add_box_e(extra_objs, "AftDoorKeyGlow", (1.68, 1.40, -1.64), (0.09, 0.07, 0.012), (0, 0, 0), em["console_green"], bevel_w=0.0)

    # Armored Airlock Corridor Vestibule (`X = -2.25 .. +2.25, Y = 0.0 .. 3.05, Z = -1.40 .. +1.10`)
    add_slab_e(objs, "AirlockFloor", -2.35, 2.35, -0.26, 0.00, -1.42, 1.15, pal["deck_floor"], bevel_w=0.010)
    add_slab_e(objs, "AirlockCeil", -2.35, 2.35, 3.02, 3.30, -1.42, 1.15, pal["soot_dark"], bevel_w=0.012)
    for sgn in (-1.0, 1.0):
        add_slab_e(objs, f"AirlockWall_{int(sgn)}", sgn * 2.25 - (0.22 if sgn < 0 else 0.0), sgn * 2.25 + (0.22 if sgn > 0 else 0.0), 0.0, 3.05, -1.42, 1.15, pal["hull_wall"], bevel_w=0.014)
        for az in (-0.55, 0.30):
            add_box_e(objs, f"AirlockRib_{int(sgn)}_{int((az+1)*10)}", (sgn * 2.08, 1.52, az), (0.16, 1.52, 0.14), (0, 0, 0), pal["rib_rust"], bevel_w=0.012)
        add_cyl_e(objs, f"AirlockTank_{int(sgn)}", (sgn * 1.92, 0.55, -0.12), (sgn * 1.92, 1.65, -0.12), 0.14, 0.14, 12, pal["czerka_teal"])
    for az in (-0.55, 0.30):
        add_box_e(objs, f"AirlockCeilRib_{int((az+1)*10)}", (0.0, 2.90, az), (2.10, 0.12, 0.14), (0, 0, 0), pal["rib_rust"], bevel_w=0.012)
    add_box_e(objs, "AirlockLampHousing", (0.0, 2.96, -0.12), (0.65, 0.05, 0.16), (0, 0, 0), pal["steel_heavy"], bevel_w=0.006)
    add_box_e(extra_objs, "AirlockLampGlow", (0.0, 2.90, -0.12), (0.56, 0.016, 0.10), (0, 0, 0), em["ceiling_warm"], bevel_w=0.0)


# ================================================================================================
# 6. ZONE C: CARGO BAY HULL SHELL (WALLS WITH SHADER SOOT PLUMES, OIL-SLICK FLOOR, AFT RAMP)
# ================================================================================================

def build_zone_cargo_hull(objs, pal):
    # 1. Oil-Stained Cargo Bay Floor with REAL Recessed Central Machinery Trench (`X = -0.58 .. +0.58`)!
    add_slab_e(objs, "CargoFloorPort", -9.05, -0.58, -0.32, 0.00, 1.05, 21.75, pal["deck_floor"], bevel_w=0.014)
    add_slab_e(objs, "CargoFloorStbd",  0.58,  9.05, -0.32, 0.00, 1.05, 21.75, pal["deck_floor"], bevel_w=0.014)
    add_slab_e(objs, "CargoFloorFwdCap", -0.60, 0.60, -0.32, 0.00, 1.05, 2.05, pal["deck_floor"], bevel_w=0.010)
    add_slab_e(objs, "CargoFloorAftCap", -0.60, 0.60, -0.32, 0.00, 19.85, 21.75, pal["deck_floor"], bevel_w=0.010)
    add_slab_e(objs, "CargoTrenchBot",   -0.62, 0.62, -0.32, -0.15, 2.00, 19.90, pal["soot_dark"], bevel_w=0.008)

    # Clear Central Lineup Deck Border Markings (flushed neatly at Y = 0.004)
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"CargoTrack_{int(sgn)}", (sgn * 4.95, 0.005, 11.2), (0.14, 0.005, 9.2), (0, 0, 0), pal["steel_heavy"], bevel_w=0.003)
        for iz in range(11):
            z = 2.6 + iz * 1.65
            add_box_e(objs, f"LineupHaz_{int(sgn)}_{iz}", (sgn * 4.62, 0.004, z), (0.11, 0.004, 0.56), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.002)
    add_box_e(objs, "LineupFrameFore", (0.0, 0.004, 9.45), (4.25, 0.004, 0.08), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.002)
    add_box_e(objs, "LineupFrameAft", (0.0, 0.004, 14.25), (4.25, 0.004, 0.08), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.002)

    # Organic Ultra-Glossy Oil-Slick Deck Puddles (mirror-like dark oil pools catching amber/red hazard beacons!)
    add_organic_oil_puddle_e(objs, "BayOilPuddle_Airlock", -1.95,  3.45, 1.15, 0.85, 0.8, pal["oil_puddle"])
    add_organic_oil_puddle_e(objs, "BayOilPuddle_Drums",   -5.35, 13.55, 1.35, 1.05, 2.1, pal["oil_puddle"])
    add_organic_oil_puddle_e(objs, "BayOilPuddle_Lineup",   2.25,  8.65, 1.05, 0.78, 3.7, pal["oil_puddle"])
    add_organic_oil_puddle_e(objs, "BayOilPuddle_Bench",    5.55, 10.65, 0.95, 1.15, 5.2, pal["oil_puddle"])
    add_organic_oil_puddle_e(objs, "BayOilPuddle_Aft",     -1.40, 16.40, 1.25, 0.85, 6.4, pal["oil_puddle"])

    # Crooked Riveted Welded Scrap Hull Patches bolted across bulkheads, deck & aft cargo ramp!
    add_box_e(objs, "WeldPatch_Deck1", (-2.65, 0.007, 6.85), (0.85, 0.007, 0.62), (0, 0.14, 0), pal["weld_patch"], bevel_w=0.004)
    add_box_e(objs, "WeldPatch_Deck2", ( 2.95, 0.007, 15.10), (0.72, 0.007, 0.58), (0,-0.22, 0), pal["weld_patch"], bevel_w=0.004)
    add_box_e(objs, "WeldPatch_Ramp1", (-2.45, 2.40, 20.88), (0.95, 0.68, 0.045), (-0.06, 0.0, 0.09), pal["weld_patch"], bevel_w=0.010)
    add_box_e(objs, "WeldPatch_Ramp2", ( 3.10, 3.45, 20.86), (0.82, 0.54, 0.045), (-0.06, 0.0,-0.12), pal["weld_patch"], bevel_w=0.010)
    add_box_e(objs, "WeldPatch_WallL", (-8.72, 2.10, 6.50), (0.045, 0.74, 0.95), (0.11, 0, 0), pal["weld_patch"], bevel_w=0.010)
    add_box_e(objs, "WeldPatch_WallR", ( 8.72, 2.25, 12.60), (0.045, 0.68, 0.88), (-0.08, 0, 0), pal["weld_patch"], bevel_w=0.010)

    # 2. Outer Bulkhead Shell: Forward Wall (with Airlock Cutout), Side Walls (w/ baked Vent Soot Plumes!), Haunches, Vaulted Ceiling, Aft Wall
    add_slab_e(objs, "CargoFwdWallL", -9.05, -1.65, 0.0, 7.50, 0.95, 1.28, pal["cargo_wall"], bevel_w=0.018)
    add_slab_e(objs, "CargoFwdWallR",  1.65,  9.05, 0.0, 7.50, 0.95, 1.28, pal["cargo_wall"], bevel_w=0.018)
    add_slab_e(objs, "CargoFwdWallTop", -1.70, 1.70, 3.10, 7.50, 0.95, 1.28, pal["cargo_wall"], bevel_w=0.018)

    for sgn in (-1.0, 1.0):
        wx0 = sgn * 8.80 - (0.34 if sgn < 0 else 0.0)
        wx1 = sgn * 8.80 + (0.34 if sgn > 0 else 0.0)
        add_slab_e(objs, f"CargoSideWall_{int(sgn)}", wx0, wx1, 0.0, 4.95, 1.05, 21.65, pal["cargo_wall"], bevel_w=0.020)
        add_box_e(objs, f"CargoWainscot_{int(sgn)}", (sgn * 8.72, 0.55, 11.30), (0.08, 0.55, 10.15), (0, 0, 0), pal["rib_rust"], bevel_w=0.014)
        add_box_e(objs, f"CargoWainStripe_{int(sgn)}", (sgn * 8.66, 1.12, 11.30), (0.06, 0.11, 10.15), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.008)
        # Upper 45-deg vaulted hull haunch
        add_box_e(objs, f"CargoHaunch_{int(sgn)}", (sgn * 7.52, 6.22, 11.35), (0.26, 1.98, 10.35), (0.0, 0.0, sgn * 0.80), pal["cargo_wall"], bevel_w=0.020)
    add_slab_e(objs, "CargoCeiling", -6.40, 6.40, 7.36, 7.72, 1.05, 21.65, pal["soot_dark"], bevel_w=0.020)

    # 3. Aft Wall & Massive Slanted Cargo Loading Bay Ramp Door (`Z = +21.30`)
    add_slab_e(objs, "CargoAftWall", -9.05, 9.05, 0.0, 7.50, 21.35, 21.75, pal["cargo_wall"], bevel_w=0.020)
    add_box_e(objs, "AftRampDoor", (0.0, 2.55, 21.12), (5.35, 2.58, 0.24), (-0.06, 0, 0), pal["steel_heavy"], bevel_w=0.026)
    for ry in (0.75, 1.85, 2.95, 4.05):
        add_box_e(objs, f"AftRampRib_{int(ry*10)}", (0.0, ry, 20.90), (5.20, 0.16, 0.12), (-0.06, 0, 0), pal["rib_rust"], bevel_w=0.014)
    add_box_e(objs, "AftRampBumper", (0.0, 0.24, 20.82), (5.45, 0.24, 0.16), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.016)
    add_box_e(objs, "AftRampHeader", (0.0, 5.50, 20.96), (5.95, 0.34, 0.36), (0, 0, 0), pal["rib_rust"], bevel_w=0.020)


# ================================================================================================
# 7. ZONE D: CARGO BAY STRUCTURAL METALWORK (7 RUSTED RIBS, CATWALKS, CRANE, VENTS, TRENCH GRATES)
# ================================================================================================

def build_zone_cargo_metalwork(objs, extra_objs, pal, em):
    # 1. Sub-deck Trench Pipes + Flush Steel Trench Grating across `X = -0.58 .. +0.58`
    for px, pr, pm in ((-0.32, 0.052, pal["pipe_brass"]), (0.0, 0.044, pal["rib_rust"]), (0.32, 0.052, pal["steel_heavy"])):
        add_cyl_e(objs, f"BaySubPipe_{int(px*10)}", (px, -0.092, 2.10), (px, -0.092, 19.80), pr, pr, 8, pm)
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"TrenchRail_{int(sgn)}", (sgn * 0.58, -0.008, 10.95), (0.042, 0.012, 8.95), (0, 0, 0), pal["rib_rust"], bevel_w=0.003)
    for iz in range(44):
        z = 2.20 + iz * 0.405
        add_box_e(objs, f"BayGrateBar_{iz}", (0.0, -0.010, z), (0.56, 0.010, 0.042), (0, 0, 0), pal["steel_heavy"], bevel_w=0.002)

    # 2. Armored Airlock Archway Surround on Cargo-Bay Side (`Z = +1.36`)
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"BayArchPillar_{int(sgn)}", (sgn * 1.82, 1.65, 1.36), (0.24, 1.68, 0.24), (0, 0, 0), pal["rib_rust"], bevel_w=0.020)
        add_box_e(objs, f"BayArchGusset_{int(sgn)}", (sgn * 1.48, 2.94, 1.38), (0.18, 0.46, 0.22), (0, 0, sgn * 0.78), pal["hazard_ochre"], bevel_w=0.014)
    add_box_e(objs, "BayArchHeader", (0.0, 3.24, 1.38), (2.15, 0.22, 0.26), (0, 0, 0), pal["steel_heavy"], bevel_w=0.020)

    # 3. Longitudinal Overhead Spine Girders + 7 Monumental Rusted Structural Arch Ribs!
    for gx in (-3.85, 0.0, 3.85):
        add_box_e(objs, f"CeilSpine_{int(gx*10)}", (gx, 7.12, 11.35), (0.24, 0.24, 10.20), (0, 0, 0), pal["rib_rust"], bevel_w=0.018)

    rib_zs = [2.0, 5.0, 8.0, 11.0, 14.0, 17.0, 20.0]
    for ri, rz in enumerate(rib_zs):
        for sgn in (-1.0, 1.0):
            add_box_e(objs, f"RibPlinth_{ri}_{int(sgn)}", (sgn * 8.32, 0.72, rz), (0.48, 0.72, 0.42), (0, 0, 0), pal["steel_heavy"], bevel_w=0.022)
            add_box_e(objs, f"RibVert_{ri}_{int(sgn)}", (sgn * 8.44, 2.90, rz), (0.36, 2.22, 0.28), (0, 0, 0), pal["rib_rust"], bevel_w=0.020)
            add_box_e(objs, f"RibDiag_{ri}_{int(sgn)}", (sgn * 7.22, 5.96, rz), (0.34, 1.92, 0.30), (0, 0, sgn * 0.80), pal["rib_rust"], bevel_w=0.020)
            add_box_e(objs, f"RibFlange_{ri}_{int(sgn)}", (sgn * 8.05, 2.85, rz), (0.06, 2.05, 0.34), (0, 0, 0), pal["hazard_ochre"] if ri % 2 == 1 else pal["steel_heavy"], bevel_w=0.012)
        add_box_e(objs, f"RibCeil_{ri}", (0.0, 6.96, rz), (6.05, 0.38, 0.30), (0, 0, 0), pal["rib_rust"], bevel_w=0.020)

    # 4. Wall Hydraulic Pipe Manifolds & Recessed Soot-Exhaust Louver Vents (shader handles billowing soot above!)
    for sgn in (-1.0, 1.0):
        for py, pr, pm in ((1.65, 0.11, pal["pipe_brass"]), (2.02, 0.085, pal["rib_rust"]), (3.85, 0.10, pal["steel_heavy"])):
            add_cyl_e(objs, f"WallPipe_{int(sgn)}_{int(py*10)}", (sgn * 8.62, py, 1.45), (sgn * 8.62, py, 20.85), pr, pr, 10, pm)
    for vz in (3.5, 9.5, 15.5):
        for sgn in (-1.0, 1.0):
            add_box_e(objs, f"SootVentBox_{int(vz)}_{int(sgn)}", (sgn * 8.66, 2.85, vz), (0.16, 0.68, 0.92), (0, 0, 0), pal["soot_dark"], bevel_w=0.014)
            for sl in range(6):
                add_box_e(objs, f"SootLouver_{int(vz)}_{int(sgn)}_{sl}", (sgn * 8.54, 2.34 + sl * 0.20, vz), (0.07, 0.04, 0.84), (0, 0, sgn * 0.35), pal["rib_rust"], bevel_w=0.005)

    # 5. Aft Ramp Twin Hydraulic Lowering Rams & Winch Drums
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"RampPillar_{int(sgn)}", (sgn * 5.75, 2.85, 21.05), (0.42, 2.88, 0.42), (0, 0, 0), pal["rib_rust"], bevel_w=0.022)
        add_cyl_e(objs, f"RampRamOuter_{int(sgn)}", (sgn * 5.15, 5.45, 20.85), (sgn * 5.15, 3.10, 20.72), 0.22, 0.22, 12, pal["hazard_ochre"])
        add_cyl_e(objs, f"RampRamRod_{int(sgn)}", (sgn * 5.15, 3.10, 20.72), (sgn * 5.15, 0.65, 20.62), 0.13, 0.13, 12, pal["steel_heavy"])
        add_cyl_e(objs, f"RampWinch_{int(sgn)}", (sgn * 5.55, 5.55, 20.75), (sgn * 4.75, 5.55, 20.75), 0.34, 0.34, 14, pal["soot_dark"])

    # 6. Elevated Port & Starboard Industrial Catwalks (`Y = 4.35`), Bent Pirate Railings & Access Ladders
    cat_y = 4.35
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"CatwalkDeck_{int(sgn)}", (sgn * 7.20, cat_y, 11.00), (1.25, 0.11, 9.40), (0, 0, 0), pal["steel_heavy"], bevel_w=0.014)
        add_box_e(objs, f"CatwalkEdge_{int(sgn)}", (sgn * 5.95, cat_y + 0.08, 11.00), (0.06, 0.14, 9.40), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.008)
        for ri, rz in enumerate(rib_zs):
            add_cyl_e(objs, f"CatBracket_{int(sgn)}_{ri}", (sgn * 8.35, cat_y - 1.35, rz), (sgn * 6.08, cat_y - 0.08, rz), 0.10, 0.09, 8, pal["rib_rust"])
        post_zs = [1.8, 3.8, 5.8, 7.8, 9.8, 11.8, 13.8, 15.8, 17.8, 19.8]
        for pi, pz in enumerate(post_zs):
            bend = -0.24 if (sgn < 0 and pi == 5) else 0.0
            add_cyl_e(objs, f"RailPost_{int(sgn)}_{pi}", (sgn * 5.98, cat_y + 0.08, pz), (sgn * (5.98 + bend), cat_y + 1.05, pz), 0.032, 0.030, 8, pal["rib_rust"])
        for h_off in (0.52, 1.02):
            pts = [(sgn * (5.98 + (-0.24 * (h_off / 1.02) if (sgn < 0 and pi == 5) else 0.0)), cat_y + h_off, pz) for pi, pz in enumerate(post_zs)]
            add_tube_e(objs, f"RailBar_{int(sgn)}_{int(h_off*10)}", pts, 0.028, 8, pal["rib_rust"])
        # Forward bulkhead caged ladders
        lx = sgn * 6.75
        for ls in (-0.28, 0.28):
            add_cyl_e(objs, f"LadderSide_{int(sgn)}_{int(ls*10)}", (lx + ls, 0.0, 1.48), (lx + ls, cat_y + 0.95, 1.48), 0.030, 0.030, 8, pal["steel_heavy"])
        for rung in range(14):
            ry = 0.32 + rung * 0.32
            add_cyl_e(objs, f"LadderRung_{int(sgn)}_{rung}", (lx - 0.28, ry, 1.48), (lx + 0.28, ry, 1.48), 0.018, 0.018, 8, pal["hazard_ochre"])

    # 7. Jury-Rigged Overhead Gantry Cargo Crane (`Z = +14.6, Y = 5.92`)
    crane_z, crane_y = 14.60, 5.92
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"CraneRail_{int(sgn)}", (sgn * 7.25, 5.66, 11.30), (0.16, 0.16, 9.60), (0, 0, 0), pal["steel_heavy"], bevel_w=0.012)
        add_box_e(objs, f"CraneEndTruck_{int(sgn)}", (sgn * 7.25, crane_y, crane_z), (0.28, 0.34, 1.15), (0, 0, 0), pal["rib_rust"], bevel_w=0.016)
    for dz in (-0.42, 0.42):
        add_box_e(objs, f"CraneGirder_{int(dz*10)}", (0.0, crane_y, crane_z + dz), (7.35, 0.32, 0.14), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.016)
    for cx in (-5.4, -3.2, -1.0, 1.2, 3.4, 5.4):
        add_box_e(objs, f"CraneCross_{int(cx*10)}", (cx, crane_y + 0.26, crane_z), (0.14, 0.08, 0.46), (0, 0, 0), pal["rib_rust"], bevel_w=0.008)
    for i in range(4):
        x0 = -6.8 + i * 2.8
        add_catenary_cable_e(objs, f"CraneFestoon_{i}", (x0, crane_y - 0.32, crane_z - 0.44), (x0 + 2.8, crane_y - 0.32, crane_z - 0.44), sag=0.55, radius=0.032, mat=pal["flex_rubber"])
    add_box_e(objs, "CraneTrolley", (4.80, crane_y - 0.06, crane_z), (0.88, 0.36, 0.68), (0, 0, 0), pal["steel_heavy"], bevel_w=0.018)
    add_cyl_e(objs, "CraneWinchDrum", (4.35, crane_y - 0.22, crane_z), (5.25, crane_y - 0.22, crane_z), 0.28, 0.28, 14, pal["soot_dark"])
    # Richer Overhead Multi-Strand Hanging Conduits & Dangling Spare Cargo Crane Chains (safely Y >= 3.65m!)
    for cz0, cz1, cx_off, sag_v in (
        (5.0, 8.0, -5.2, 0.62), (8.0, 11.0, -5.4, 0.72), (11.0, 14.0, 5.3, 0.68),
        (5.0, 8.0,  5.2, 0.58), (8.0, 14.0, -3.8, 0.78), (8.0, 14.0, 3.8, 0.74),
    ):
        add_catenary_cable_e(objs, f"BayOverheadCable_{int(cz0)}_{int(cx_off*10)}", (cx_off, 6.72, cz0), (cx_off, 6.72, cz1), sag=sag_v, radius=0.036, mat=pal["flex_rubber"])
        add_catenary_cable_e(objs, f"BayOverheadPipe_{int(cz0)}_{int(cx_off*10)}", (cx_off + 0.14, 6.72, cz0), (cx_off + 0.14, 6.72, cz1), sag=sag_v * 1.18, radius=0.022, mat=pal["pipe_brass"])
    # Two loose dangling heavy steel cargo crane chains + iron hooks hanging from the crane girder (`Y = 5.60 -> 3.85`)
    add_linked_chain_e(objs, "LooseChainPort", (-2.65, crane_y - 0.30, crane_z + 0.35), (-2.65, 3.85, crane_z + 0.35), 0.18, 0.085, 0.018, pal["rib_rust"])
    add_box_e(objs, "LooseHookPort", (-2.65, 3.74, crane_z + 0.35), (0.09, 0.11, 0.045), (0, 0.35, 0.22), pal["hazard_ochre"], bevel_w=0.008)
    add_linked_chain_e(objs, "LooseChainMid",  ( 0.85, crane_y - 0.30, crane_z - 0.35), ( 0.85, 4.25, crane_z - 0.35), 0.18, 0.085, 0.018, pal["steel_heavy"])
    add_box_e(objs, "LooseHookMid",  ( 0.85, 4.14, crane_z - 0.35), (0.08, 0.10, 0.042), (0,-0.45,-0.18), pal["rib_rust"], bevel_w=0.008)

    # 8. Overhead Industrial Cage Floodlights (one hanging askew for unkempt pirate flavor!)
    for idx, lz in enumerate((4.0, 9.8, 13.4, 18.0)):
        tilt = 0.09 if idx == 2 else 0.0
        for sgn in (-1.0, 1.0):
            add_cyl_e(objs, f"LampRod_{idx}_{int(sgn)}", (sgn * 1.15, 7.35, lz), (sgn * 1.15, 6.62 + sgn * tilt, lz), 0.025, 0.025, 8, pal["rib_rust"])
        add_box_e(objs, f"BayLampHood_{idx}", (0.0, 6.64, lz), (1.45, 0.14, 0.34), (0, 0, tilt), pal["steel_heavy"], bevel_w=0.014)
        l_mat = em["ceiling_warm"] if idx != 3 else em["ceiling_cool"]
        add_box_e(extra_objs, f"BayLampGlow_{idx}", (0.0, 6.49, lz), (1.32, 0.024, 0.22), (0, 0, tilt), l_mat, bevel_w=0.0)


# ================================================================================================
# 8. ZONE E: MISMATCHED EXCHANGE / SMUGGLER CRATES, OIL DRUMS, WORKBENCH, SLUNG CARGO & BEACONS
# ================================================================================================

def add_exchange_pod_e(objs, extra_objs, tag, center_e, size_e, yaw_rad, body_mat, trim_mat, led_mat, pal):
    """Beveled Exchange / KOTOR armored plasteel cargo pod with diagonal bracing ribs & lock LED."""
    hx, hy, hz = size_e[0] * 0.5, size_e[1] * 0.5, size_e[2] * 0.5
    cx, cy, cz = center_e
    rm = Matrix.Rotation(yaw_rad, 3, "Y")

    def l2e(lx, ly, lz):
        v = rm @ Vector((lx, ly, lz))
        return (cx + v.x, cy + v.y, cz + v.z)

    add_box_e(objs, f"{tag}_Body", center_e, (hx, hy, hz), (0, yaw_rad, 0), body_mat, bevel_w=0.045)
    add_box_e(objs, f"{tag}_Lid", l2e(0, hy - 0.04, 0), (hx * 0.90, 0.09, hz * 0.90), (0, yaw_rad, 0), trim_mat, bevel_w=0.022)
    # Recessed industrial belt strap + corner armor bumpers
    add_box_e(objs, f"{tag}_Belt", l2e(0, 0.0, 0), (hx * 1.015, hy * 0.14, hz * 1.015), (0, yaw_rad, 0), pal["rib_rust"], bevel_w=0.010)
    for sx in (-1.0, 1.0):
        add_box_e(objs, f"{tag}_Bumper_{int(sx)}", l2e(sx * (hx + 0.02), 0.0, 0.0), (0.05, hy * 0.72, hz * 0.88), (0, yaw_rad, 0), trim_mat, bevel_w=0.012)
        for sz in (-1.0, 1.0):
            add_box_e(objs, f"{tag}_Corner_{int(sx)}_{int(sz)}", l2e(sx * (hx - 0.04), 0.0, sz * (hz - 0.04)), (0.11, hy * 1.02, 0.11), (0, yaw_rad, 0), pal["steel_heavy"], bevel_w=0.014)
    add_box_e(objs, f"{tag}_Latch", l2e(0, 0.08, -hz - 0.03), (hx * 0.42, 0.14, 0.05), (0, yaw_rad, 0), pal["soot_dark"], bevel_w=0.008)
    if led_mat is not None:
        add_box_e(extra_objs, f"{tag}_Led", l2e(hx * 0.24, 0.12, -hz - 0.065), (0.045, 0.028, 0.014), (0, yaw_rad, 0), led_mat, bevel_w=0.0)


def add_oil_drum_e(objs, tag, pos_e, radius, height, mat, pal, tipped=False, yaw=0.0):
    cx, cy, cz = pos_e
    if not tipped:
        add_cyl_e(objs, f"{tag}_Cyl", (cx, cy, cz), (cx, cy + height, cz), radius, radius, 14, mat)
        for frac in (0.28, 0.72, 0.98):
            add_cyl_e(objs, f"{tag}_Rim_{int(frac*100)}", (cx, cy + height * frac - 0.025, cz), (cx, cy + height * frac + 0.025, cz), radius * 1.055, radius * 1.055, 14, pal["rib_rust"])
    else:
        dx, dz = math.cos(yaw) * height * 0.5, math.sin(yaw) * height * 0.5
        p0 = (cx - dx, cy + radius, cz - dz)
        p1 = (cx + dx, cy + radius, cz + dz)
        add_cyl_e(objs, f"{tag}_Cyl", p0, p1, radius, radius, 14, mat)
        for frac in (-0.22, 0.22):
            q0 = (cx + dx * (frac - 0.04), cy + radius, cz + dz * (frac - 0.04))
            q1 = (cx + dx * (frac + 0.04), cy + radius, cz + dz * (frac + 0.04))
            add_cyl_e(objs, f"{tag}_Rim_{int((frac+1)*10)}", q0, q1, radius * 1.055, radius * 1.055, 14, pal["rib_rust"])


def add_hazard_beacon_e(objs, extra_objs, tag, pos_e, em_mat, pal):
    cx, cy, cz = pos_e
    add_cyl_e(objs, f"{tag}_Base", (cx, cy - 0.10, cz), (cx, cy, cz), 0.15, 0.13, 10, pal["soot_dark"])
    add_cyl_e(extra_objs, f"{tag}_Lens", (cx, cy, cz), (cx, cy + 0.24, cz), 0.105, 0.095, 12, em_mat)
    add_cyl_e(objs, f"{tag}_Cap", (cx, cy + 0.24, cz), (cx, cy + 0.29, cz), 0.115, 0.085, 10, pal["steel_heavy"])
    for a_deg in (0, 90, 180, 270):
        a = math.radians(a_deg)
        ox, oz = math.cos(a) * 0.125, math.sin(a) * 0.125
        add_cyl_e(objs, f"{tag}_Bar_{a_deg}", (cx + ox, cy - 0.02, cz + oz), (cx + ox, cy + 0.26, cz + oz), 0.013, 0.013, 6, pal["rib_rust"])


def build_zone_cargo_props(objs, extra_objs, pal, em):
    # A. PORT PERIMETER CRATE STACKS (`X <= -5.5`)
    add_exchange_pod_e(objs, extra_objs, "CrateP1_Base", (-6.85, 0.85, 4.10), (2.20, 1.70, 2.55), 0.08, pal["exchange_crimson"], pal["rib_rust"], em["console_amber"], pal)
    add_exchange_pod_e(objs, extra_objs, "CrateP1_Top", (-6.75, 2.22, 4.25), (1.35, 1.04, 1.48), -0.22, pal["czerka_teal"], pal["hazard_ochre"], em["console_green"], pal)
    add_exchange_pod_e(objs, extra_objs, "CrateP2_A", (-7.05, 0.72, 8.15), (1.85, 1.44, 2.15), -0.10, pal["smuggler_khaki"], pal["steel_heavy"], em["console_amber"], pal)
    add_exchange_pod_e(objs, extra_objs, "CrateP2_B", (-6.65, 0.56, 10.35), (1.45, 1.12, 1.38), 0.18, pal["czerka_teal"], pal["rib_rust"], None, pal)
    add_exchange_pod_e(objs, extra_objs, "CrateP2_Top", (-7.10, 1.94, 8.35), (1.28, 1.00, 1.32), 0.14, pal["exchange_crimson"], pal["hazard_ochre"], em["console_amber"], pal)
    add_box_e(objs, "PortScrapPlate", (-7.68, 1.05, 11.25), (0.06, 1.12, 0.78), (0.0, 0.15, -0.24), pal["rib_rust"], bevel_w=0.012)

    # Port Leaky Oil & Fuel Drums (1 tipped!)
    add_oil_drum_e(objs, "DrumP1", (-6.35, 0.0, 12.65), 0.34, 1.08, pal["hazard_ochre"], pal)
    add_oil_drum_e(objs, "DrumP2", (-7.18, 0.0, 12.95), 0.34, 1.08, pal["czerka_teal"], pal)
    add_oil_drum_e(objs, "DrumP3", (-6.82, 0.0, 13.78), 0.34, 1.08, pal["rib_rust"], pal)
    add_oil_drum_e(objs, "DrumP4", (-7.58, 0.0, 13.85), 0.34, 1.08, pal["exchange_crimson"], pal)
    add_oil_drum_e(objs, "DrumP5_Tip", (-5.95, 0.0, 13.65), 0.32, 1.02, pal["soot_dark"], pal, tipped=True, yaw=0.62)

    add_exchange_pod_e(objs, extra_objs, "CrateP4_Base", (-6.85, 0.90, 17.30), (2.25, 1.80, 2.70), 0.05, pal["smuggler_khaki"], pal["rib_rust"], em["console_green"], pal)
    add_exchange_pod_e(objs, extra_objs, "CrateP4_Top", (-6.90, 2.32, 17.15), (1.55, 1.04, 1.65), -0.15, pal["exchange_crimson"], pal["steel_heavy"], None, pal)

    # B. STARBOARD PERIMETER CRATES, SALVAGE WORKBENCH & DRUM RACK (`X >= +5.5`)
    add_exchange_pod_e(objs, extra_objs, "CrateS1_Base", (6.80, 0.80, 4.35), (2.10, 1.60, 2.40), -0.09, pal["czerka_teal"], pal["steel_heavy"], em["console_green"], pal)
    add_exchange_pod_e(objs, extra_objs, "CrateS1_Top", (6.95, 2.12, 4.15), (1.35, 1.04, 1.40), 0.24, pal["smuggler_khaki"], pal["hazard_ochre"], em["console_amber"], pal)
    add_exchange_pod_e(objs, extra_objs, "CrateS2_Base", (6.95, 0.68, 7.65), (1.95, 1.36, 2.10), 0.12, pal["exchange_crimson"], pal["rib_rust"], em["console_amber"], pal)

    add_box_e(objs, "WorkBenchTop", (6.95, 0.94, 11.20), (0.68, 0.06, 1.35), (0, 0, 0), pal["steel_heavy"], bevel_w=0.014)
    for lx in (-0.58, 0.58):
        for lz in (-1.22, 1.22):
            add_box_e(objs, f"BenchLeg_{int(lx*10)}_{int(lz*10)}", (6.95 + lx, 0.45, 11.20 + lz), (0.06, 0.45, 0.06), (0, 0, 0), pal["rib_rust"], bevel_w=0.008)
    add_box_e(objs, "BenchShelf", (6.95, 0.28, 11.20), (0.62, 0.04, 1.24), (0, 0, 0), pal["soot_dark"], bevel_w=0.008)
    add_box_e(objs, "BenchTerm", (7.12, 1.24, 10.65), (0.22, 0.24, 0.30), (0, -0.25, 0), pal["soot_dark"], bevel_w=0.010)
    add_box_e(extra_objs, "BenchTermGlow", (6.88, 1.26, 10.62), (0.015, 0.16, 0.22), (0, -0.25, 0), em["console_amber"], bevel_w=0.0)
    add_box_e(objs, "BenchLootBox", (6.88, 1.15, 11.75), (0.34, 0.15, 0.42), (0, 0.18, 0), pal["hazard_ochre"], bevel_w=0.010)
    add_oil_drum_e(objs, "WeldTank", (6.55, 0.0, 9.55), 0.22, 1.28, pal["pipe_brass"], pal)

    add_oil_drum_e(objs, "DrumS1", (7.45, 0.0, 14.30), 0.34, 1.08, pal["hazard_ochre"], pal)
    add_oil_drum_e(objs, "DrumS2", (7.38, 0.0, 15.15), 0.34, 1.08, pal["rib_rust"], pal)
    add_exchange_pod_e(objs, extra_objs, "CrateS4_Base", (6.75, 0.78, 17.95), (2.15, 1.56, 2.35), -0.14, pal["smuggler_khaki"], pal["steel_heavy"], em["console_amber"], pal)

    # C. SUSPENDED SLUNG EXCHANGE SMUGGLER POD ON REAL LINKED HOIST CHAINS!
    add_box_e(objs, "CraneHookBlock", (4.80, 4.58, 14.60), (0.34, 0.24, 0.26), (0, 0, 0.08), pal["hazard_ochre"], bevel_w=0.016)
    for dx in (-0.20, 0.20):
        add_linked_chain_e(objs, f"CraneHoistChain_{int(dx*10)}", (4.80 + dx, 5.72, 14.60), (4.80 + dx, 4.74, 14.60), 0.16, 0.075, 0.017, pal["steel_heavy"])
    pod_c = Vector((4.80, 3.42, 14.60))
    for sx in (-0.82, 0.82):
        for sz in (-0.98, 0.98):
            add_linked_chain_e(objs, f"CraneSlingChain_{int(sx*10)}_{int(sz*10)}", (4.80 + sx * 0.28, 4.46, 14.60 + sz * 0.20), (pod_c.x + sx, pod_c.y + 0.56, pod_c.z + sz), 0.18, 0.070, 0.015, pal["rib_rust"])
    add_exchange_pod_e(objs, extra_objs, "CraneSlungPod", (pod_c.x, pod_c.y, pod_c.z), (1.80, 1.24, 2.15), 0.16, pal["exchange_crimson"], pal["hazard_ochre"], em["console_amber"], pal)

    # C2. TWO HERO PRIED-OPEN SMUGGLER CRATES WITH GLOWING FUEL & SPICE CANISTERS FLANKING THE LINEUP DECK!
    add_open_smuggler_crate_e(objs, extra_objs, "OpenCrateSpicePort", (-5.55, 0.48, 10.60), (1.30, 0.96, 1.48),  0.34, pal["exchange_crimson"], pal["hazard_ochre"], em["spice_cyan"], pal)
    add_open_smuggler_crate_e(objs, extra_objs, "OpenCrateFuelStbd",  ( 5.45, 0.48,  8.95), (1.30, 0.96, 1.48), -0.42, pal["czerka_teal"], pal["rib_rust"], em["fuel_amber"], pal)
    add_open_smuggler_crate_e(objs, extra_objs, "OpenCrateVioletAft", (-3.85, 0.44, 16.55), (1.18, 0.88, 1.32),  0.52, pal["smuggler_khaki"], pal["steel_heavy"], em["spice_violet"], pal)

    # D. AFT RAMP STAGING CARGO PALLETS (`Z = 17.6 .. 19.4`) & LOW TACTICAL COVER CRATES (`Z = 5.8..6.4`)
    add_exchange_pod_e(objs, extra_objs, "CrateAftL", (-2.65, 0.68, 18.25), (2.25, 1.36, 1.75), 0.14, pal["czerka_teal"], pal["rib_rust"], em["console_green"], pal)
    add_exchange_pod_e(objs, extra_objs, "CrateAftLTop", (-2.95, 1.78, 18.35), (1.20, 0.84, 1.15), -0.26, pal["smuggler_khaki"], pal["steel_heavy"], None, pal)
    add_exchange_pod_e(objs, extra_objs, "CrateAftR", (1.95, 0.62, 18.55), (1.90, 1.24, 1.65), -0.18, pal["exchange_crimson"], pal["hazard_ochre"], em["console_amber"], pal)
    add_oil_drum_e(objs, "DrumAft1", (0.15, 0.0, 18.95), 0.34, 1.08, pal["hazard_ochre"], pal)
    add_oil_drum_e(objs, "DrumAft2", (-0.65, 0.0, 19.25), 0.34, 1.08, pal["rib_rust"], pal)
    # Scattered small stolen ammo footlockers beside aft ramp crates
    add_box_e(objs, "AmmoCase1", (0.72, 0.22, 17.85), (0.44, 0.22, 0.28), (0, 0.42, 0), pal["smuggler_khaki"], bevel_w=0.012)
    add_box_e(objs, "AmmoCase2", (-1.15, 0.22, 17.65), (0.40, 0.22, 0.26), (0, -0.35, 0), pal["exchange_crimson"], bevel_w=0.012)

    add_exchange_pod_e(objs, extra_objs, "CoverCratePort", (-4.85, 0.50, 5.95), (1.25, 1.00, 1.45), 0.24, pal["smuggler_khaki"], pal["hazard_ochre"], None, pal)
    add_exchange_pod_e(objs, extra_objs, "CoverCrateStbd", (4.85, 0.50, 6.25), (1.25, 1.00, 1.45), -0.28, pal["czerka_teal"], pal["steel_heavy"], None, pal)

    # E. 8 BLINKING INDUSTRIAL HAZARD BEACON CAGES (EXACTLY MATCHING MANIFEST `lights`!)
    beacon_specs = [
        ("BeaconAirL", (-2.10, 3.25, 1.42), em["hazard_red"]),
        ("BeaconAirR", ( 2.10, 3.25, 1.42), em["hazard_red"]),
        ("BeaconMidL", (-7.90, 3.55, 8.00), em["hazard_amber"]),
        ("BeaconMidR", ( 7.90, 3.55, 8.00), em["hazard_amber"]),
        ("BeaconAftL", (-7.90, 3.55, 14.00), em["hazard_red"]),
        ("BeaconAftR", ( 7.90, 3.55, 14.00), em["hazard_red"]),
        ("BeaconCrane", (4.80, 6.28, 14.60), em["hazard_amber"]),
        ("BeaconRamp", ( 0.00, 5.65, 20.80), em["hazard_red"]),
    ]
    for btag, bpos, bmat in beacon_specs:
        add_hazard_beacon_e(objs, extra_objs, btag, bpos, bmat, pal)


# ================================================================================================
# 9. MULTI-ZONE CYCLES HIP GPU PBR BAKER + COMBINED GLB EXPORT
# ================================================================================================

def bake_zone_mesh(zone_name, zone_objs, all_emissive_objs, res=2048):
    t0 = time.time()
    for o in zone_objs:
        apply_all_modifiers(o)
        set_sharp_auto_smooth(o, 36.0)

    bpy.ops.object.select_all(action="DESELECT")
    for o in zone_objs:
        o.select_set(True)
    hero = zone_objs[0]
    hero.name = zone_name
    bpy.context.view_layer.objects.active = hero
    if len(zone_objs) > 1:
        bpy.ops.object.join()

    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(66.0), island_margin=0.003, area_weight=0.0)
    bpy.ops.object.mode_set(mode="OBJECT")

    for eo in all_emissive_objs:
        eo.hide_render = True

    def create_img(name, non_color=False):
        im = bpy.data.images.new(name, width=res, height=res, alpha=False, float_buffer=False)
        im.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
        return im

    img_albedo = create_img(f"{zone_name}_albedo", False)
    img_orm = create_img(f"{zone_name}_orm", True)
    img_normal = create_img(f"{zone_name}_normal", True)

    def set_bake_target(img, mode=None):
        for mat in hero.data.materials:
            if mat is None or not mat.use_nodes:
                continue
            nt = mat.node_tree
            out = next((n for n in nt.nodes if n.type == "OUTPUT_MATERIAL"), None)
            bsdf = next((n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
            if out is None or bsdf is None:
                continue
            for old_name in ("BAKE_TARGET", "BAKE_EMIT", "BAKE_ORM_COMB"):
                old = nt.nodes.get(old_name)
                if old:
                    nt.nodes.remove(old)
            tn = nt.nodes.new("ShaderNodeTexImage")
            tn.name = "BAKE_TARGET"
            tn.image = img
            nt.nodes.active = tn
            if mode == "ALBEDO":
                em_n = nt.nodes.new("ShaderNodeEmission")
                em_n.name = "BAKE_EMIT"
                al_n = nt.nodes.get("ILM_ALBEDO")
                if al_n:
                    nt.links.new(al_n.outputs["Result"], em_n.inputs["Color"])
                else:
                    em_n.inputs["Color"].default_value = bsdf.inputs["Base Color"].default_value
                nt.links.new(em_n.outputs["Emission"], out.inputs["Surface"])
            elif mode == "ORM":
                em_n = nt.nodes.new("ShaderNodeEmission")
                em_n.name = "BAKE_EMIT"
                comb = nt.nodes.new("ShaderNodeCombineColor")
                comb.name = "BAKE_ORM_COMB"
                ao_n, r_n, m_n = nt.nodes.get("ILM_AO"), nt.nodes.get("ILM_ROUGH"), nt.nodes.get("ILM_METAL")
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
                nt.links.new(comb.outputs["Color"], em_n.inputs["Color"])
                nt.links.new(em_n.outputs["Emission"], out.inputs["Surface"])
            else:
                nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    bpy.ops.object.select_all(action="DESELECT")
    hero.select_set(True)
    bpy.context.view_layer.objects.active = hero

    bpy.context.scene.cycles.samples = 4
    set_bake_target(img_albedo, "ALBEDO")
    bpy.ops.object.bake(type="EMIT")

    bpy.context.scene.cycles.samples = 16
    set_bake_target(img_orm, "ORM")
    bpy.ops.object.bake(type="EMIT")

    bpy.context.scene.cycles.samples = 4
    set_bake_target(img_normal, None)
    bpy.ops.object.bake(type="NORMAL", normal_space="TANGENT")

    for im in (img_albedo, img_orm, img_normal):
        im.pack()

    bmat = bpy.data.materials.new(f"{zone_name}_BakedPBR")
    bmat.use_nodes = True
    nt = bmat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    n_alb = nt.nodes.new("ShaderNodeTexImage")
    n_alb.image = img_albedo
    n_orm = nt.nodes.new("ShaderNodeTexImage")
    n_orm.image = img_orm
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(n_orm.outputs["Color"], sep.inputs["Color"])

    nt.links.new(n_alb.outputs["Color"], bsdf.inputs["Base Color"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])

    ng_name = "glTF Material Output"
    ng = bpy.data.node_groups.get(ng_name)
    if ng is None:
        ng = bpy.data.node_groups.new(ng_name, "ShaderNodeTree")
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
    hero.data.materials.append(bmat)

    for eo in all_emissive_objs:
        eo.hide_render = False

    print(f"  [ZONE BAKED] {zone_name}: {len(hero.data.polygons)} polys @ {res}px in {time.time() - t0:.1f}s")
    return hero


def build_standalone_blast_door(out_path, res=512):
    reset_scene()
    pal = make_pirate_palette()
    em = make_emissive_palette()
    objs, extra = [], []
    for sgn in (-1.0, 1.0):
        add_box_e(objs, f"DoorLeaf_{int(sgn)}", (sgn * 0.68, 1.34, 0.0), (0.67, 1.34, 0.085), (0, 0, 0), pal["rib_rust"], bevel_w=0.016)
        add_box_e(objs, f"DoorRibTop_{int(sgn)}", (sgn * 0.66, 2.02, 0.0), (0.58, 0.14, 0.11), (0, 0, 0), pal["steel_heavy"], bevel_w=0.012)
        add_box_e(objs, f"DoorRibBot_{int(sgn)}", (sgn * 0.66, 0.56, 0.0), (0.58, 0.14, 0.11), (0, 0, 0), pal["steel_heavy"], bevel_w=0.012)
        add_box_e(objs, f"DoorHazard_{int(sgn)}", (sgn * 0.12, 1.34, 0.0), (0.11, 1.24, 0.095), (0, 0, 0), pal["hazard_ochre"], bevel_w=0.010)
    add_box_e(extra, "DoorLockLightF", (0.0, 1.34, -0.10), (0.08, 0.18, 0.012), (0, 0, 0), em["hazard_red"], bevel_w=0.0)
    add_box_e(extra, "DoorLockLightB", (0.0, 1.34,  0.10), (0.08, 0.18, 0.012), (0, 0, 0), em["hazard_red"], bevel_w=0.0)

    hero = bake_zone_mesh("PirateBlastDoor", objs, extra, res=res)
    for eo in extra:
        apply_all_modifiers(eo)
    bpy.ops.object.select_all(action="DESELECT")
    for o in [hero] + extra:
        o.select_set(True)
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
    print(f"[EXPORTED] {out_path} ({os.path.getsize(out_path) // 1024} KB)")


# ================================================================================================
# 10. HIGH-RES CYCLES BEAUTY VERIFICATION RENDERS (WYSIWYG USING FINAL BAKED GLB MATERIALS!)
# ================================================================================================

def setup_space_world_and_lights():
    scene = bpy.context.scene
    world = bpy.data.worlds.new("PirateSpaceWorld")
    scene.world = world
    world.use_nodes = True
    nt = world.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputWorld")
    bg = nt.nodes.new("ShaderNodeBackground")
    bg.inputs["Strength"].default_value = 1.0
    nt.links.new(bg.outputs["Background"], out.inputs["Surface"])

    tc = nt.nodes.new("ShaderNodeTexCoord")
    vor = nt.nodes.new("ShaderNodeTexVoronoi")
    vor.inputs["Scale"].default_value = 260.0
    nt.links.new(tc.outputs["Generated"], vor.inputs["Vector"])
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].position = 0.0
    ramp.color_ramp.elements[0].color = (2.8, 3.0, 3.6, 1.0)
    ramp.color_ramp.elements[1].position = 0.065
    ramp.color_ramp.elements[1].color = (0.004, 0.007, 0.015, 1.0)
    nt.links.new(vor.outputs["Distance"], ramp.inputs["Fac"])
    nt.links.new(ramp.outputs["Color"], bg.inputs["Color"])

    for ldef in LAYOUT_MANIFEST["lights"]:
        ld = bpy.data.lights.new(ldef["id"], type="POINT")
        ld.color = tuple(ldef["color"])
        ld.energy = float(ldef["intensity"]) * 1.40
        ld.shadow_soft_size = 0.45 if ldef["kind"] == "static" else 0.16
        lo = bpy.data.objects.new(ldef["id"], ld)
        lo.location = e2b(*ldef["pos"])
        scene.collection.objects.link(lo)

    sun_d = bpy.data.lights.new("SpaceRimSun", type="SUN")
    sun_d.color = (0.68, 0.80, 1.0)
    sun_d.energy = 1.2
    sun_o = bpy.data.objects.new("SpaceRimSun", sun_d)
    sun_o.rotation_euler = Euler((math.radians(68.0), 0.0, math.radians(-18.0)), "XYZ")
    scene.collection.objects.link(sun_o)


def render_verification_views(render_dir, width=1600, height=900, samples=48):
    os.makedirs(render_dir, exist_ok=True)
    setup_space_world_and_lights()
    scene = bpy.context.scene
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
    scene.view_settings.exposure = 0.40

    cam_data = bpy.data.cameras.new("VerifyCam")
    cam_data.clip_start = 0.08
    cam_data.clip_end = 150.0
    cam_obj = bpy.data.objects.new("VerifyCam", cam_data)
    scene.collection.objects.link(cam_obj)
    scene.camera = cam_obj

    views = [
        ("verify_01_umbilical_cockpit.png", "umbilical_breach"),
        ("verify_02_cockpit_bridge.png", "cockpit_overview"),
        ("verify_03_cargo_bay_overview.png", "cargo_bay_wide"),
        ("verify_04_lineup_deck.png", "force_sight_lineup"),
    ]
    for fname, preset_key in views:
        p = LAYOUT_MANIFEST["camera_presets"][preset_key]
        eye_b = e2b(*p["pos"])
        tgt_b = e2b(*p["target"])
        cam_obj.location = eye_b
        direction = (tgt_b - eye_b).normalized()
        cam_obj.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
        cam_data.lens_unit = "FOV"
        cam_data.angle = math.radians(p["fov_deg"])
        out_png = os.path.join(render_dir, fname)
        scene.render.filepath = out_png
        t0 = time.time()
        bpy.ops.render.render(write_still=True)
        print(f"[RENDERED] {out_png} ({width}x{height} @ {samples}spp) in {time.time() - t0:.1f}s")


# ================================================================================================
# 11. MAIN BUILD PIPELINE & CLI ENTRYPOINT
# ================================================================================================

def build_pirate_freighter_interior(out_dir, res=2048, render_dir=None, samples=48):
    t_all = time.time()
    os.makedirs(out_dir, exist_ok=True)
    reset_scene()

    pal = make_pirate_palette()
    em = make_emissive_palette()

    umb_objs, ckp_objs, bay_hull_objs, bay_metal_objs, bay_prop_objs = [], [], [], [], []
    extra_objs = []

    print("[BUILD] Zone A: Flexible Ribbed Boarding Umbilical...")
    build_zone_umbilical(umb_objs, extra_objs, pal, em)
    print("[BUILD] Zone B: Cramped 4-Crew Pirate Cockpit + Aft Airlock...")
    build_zone_cockpit(ckp_objs, extra_objs, pal, em)
    print("[BUILD] Zone C: Discolored/Oxidized Cargo Bay Hull Shell & Oil-Slick Deck...")
    build_zone_cargo_hull(bay_hull_objs, pal)
    print("[BUILD] Zone D: Rusted Arch Ribs, Catwalks, Ladders & Overhead Crane...")
    build_zone_cargo_metalwork(bay_metal_objs, extra_objs, pal, em)
    print("[BUILD] Zone E: Mismatched Crates, Oil Drums, Workbench, Slung Pod & Beacons...")
    build_zone_cargo_props(bay_prop_objs, extra_objs, pal, em)

    for eo in extra_objs:
        apply_all_modifiers(eo)
    em_by_mat = {}
    for eo in extra_objs:
        mname = eo.data.materials[0].name if eo.data.materials else "Emissive_Default"
        em_by_mat.setdefault(mname, []).append(eo)
    grouped_em = []
    for mname, group in em_by_mat.items():
        bpy.ops.object.select_all(action="DESELECT")
        for g in group:
            g.select_set(True)
        head = group[0]
        head.name = mname
        bpy.context.view_layer.objects.active = head
        if len(group) > 1:
            bpy.ops.object.join()
        grouped_em.append(head)

    print("[BAKE] Running RX 7900 XTX HIP GPU Cycles PBR Bakes across 5 architectural zones...")
    hero_umb = bake_zone_mesh("Umbilical_Tube", umb_objs, grouped_em, res=min(1024, res))
    hero_ckp = bake_zone_mesh("Cockpit_Bridge", ckp_objs, grouped_em, res=res)
    hero_hull = bake_zone_mesh("CargoBay_Hull", bay_hull_objs, grouped_em, res=res)
    hero_met = bake_zone_mesh("CargoBay_Metalwork", bay_metal_objs, grouped_em, res=res)
    hero_prp = bake_zone_mesh("CargoBay_Props", bay_prop_objs, grouped_em, res=res)

    export_objs = [hero_umb, hero_ckp, hero_hull, hero_met, hero_prp] + grouped_em
    vert_total, tri_total = 0, 0
    zone_stats = {}
    for o in export_objs:
        o.data.calc_loop_triangles()
        nv, nt = len(o.data.vertices), len(o.data.loop_triangles)
        vert_total += nv
        tri_total += nt
        zone_stats[o.name] = {"vertices": nv, "triangles": nt}

    glb_path = os.path.join(out_dir, "pirate_freighter_interior.glb")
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
    glb_kb = os.path.getsize(glb_path) // 1024
    print(f"[EXPORTED] {glb_path} ({vert_total} verts, {tri_total} tris, {glb_kb} KB)")

    if render_dir:
        render_verification_views(render_dir, width=1600, height=900, samples=samples)

    door_glb_path = os.path.join(out_dir, "pirate_blast_door.glb")
    build_standalone_blast_door(door_glb_path, res=min(512, res))

    # Remove stale legacy manifest name if present and write canonical `layout_manifest.json`!
    old_manifest = os.path.join(out_dir, "pirate_freighter_manifest.json")
    if os.path.isfile(old_manifest):
        os.remove(old_manifest)

    manifest = dict(LAYOUT_MANIFEST)
    manifest["mesh_stats"] = {
        "total_vertices": vert_total,
        "total_triangles": tri_total,
        "glb_size_kb": glb_kb,
        "zones": zone_stats,
    }
    manifest_path = os.path.join(out_dir, "layout_manifest.json")
    with open(manifest_path, "w", encoding="utf-8") as f:
        json.dump(manifest, f, indent=2)
    print(f"[MANIFEST] Wrote {manifest_path}")
    print(f"[DONE] Pirate Cargo Freighter interior suite completed in {time.time() - t_all:.1f}s")


def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build & Cycles-bake Pirate Cargo Freighter 3D interior GLBs + layout_manifest.json")
    ap.add_argument("--out", default=os.path.abspath(os.path.join(SCRIPT_DIR, "..", "..", "assets", "space_interiors")))
    ap.add_argument("--res", type=int, default=2048, help="Zone bake texture resolution (default 2048)")
    ap.add_argument("--renders", default="", help="Optional directory to output 1600x900 Cycles verification renders")
    ap.add_argument("--samples", type=int, default=48, help="Cycles samples for verification beauty renders")
    args = ap.parse_args(argv)

    build_pirate_freighter_interior(
        out_dir=args.out,
        res=args.res,
        render_dir=args.renders if args.renders else None,
        samples=args.samples,
    )


if __name__ == "__main__":
    main()
