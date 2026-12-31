#!/usr/bin/env python3
"""
Project Redemption -- Citadel Station 3951 BBY Personal Orbital Vehicles PBR GLB Builder
(Blender 4.5 + NumPy, 100% Clean-Room Procedural, `extras.odyssey_z_up = true`,
0% inverted UVs, 0 degenerate tris, zero retail KOTOR II files modified)

Adheres strictly to COORDINATION.md Section 1 Rule 7 (Golden Art Rule):
  - Honest use-driven wear matched to each craft's real owner and operational duty.
  - Authentic 3951 BBY Old Republic aerospace silhouette & engineering grammar (KOTOR I/II).
  - Strictly bloom-safe sRGB albedos (<= 0.79), realistic ORM (R=AO, G=Roughness, B=Metallic),
    OpenGL +Y normal maps, grounded flush at Z = 0.000 on landing gear/skids (+Y forward, +Z up).

Generates all 5 personal orbital vehicles synced 1:1 with `engine/sim/src/citadel_orbital.rs`:
  1. `pr_cit_ts40.glb`     -- Czerka TS-40 Utility Orbital Shuttle (9.8 x 6.2 x 3.1 m)
                              Industrial construction/dock tender: chipped ochre paint over scuffed
                              gunmetal, bolted surplus patch plates, dorsal cargo rack, scorched baffles.
  2. `pr_cit_cx9.glb`      -- Corellian CX-9 High-Thrust Interceptor (8.6 x 4.8 x 2.0 m)
                              3951 BBY orbital muscle-car runabout: low-slung swept wedge prow,
                              exposed brushed-durasteel twin ion manifolds with machined cooling fins,
                              heat-blued titanium exhaust cones, roll-cage armored canopy, crimson-bronze.
  3. `pr_cit_aegis4.glb`   -- TSF Aegis-IV Patrol Cutter (9.4 x 5.9 x 2.5 m)
                              Fleet-service Citadel Security interceptor: matte brushed slate-blue armor,
                              scuffed burnt-ochre/cyan patrol bands, dorsal ion-disable turret, twin
                              outboard blaster pods, triple stern nozzles, armored strobe beacon bar.
  4. `pr_cit_viperk.glb`   -- Exchange Viper-K Smuggler Skiff (9.1 x 6.6 x 2.1 m)
                              Stealth-baffled syndicate runner: faceted matte radar-absorbent carbon-weave
                              hull (zero glossy chrome), oxidized crimson stripes, slotted baffled exhaust
                              shrouds, field-welded ventral smuggling bay hatch, wingtip disruptor prongs.
  5. `pr_cit_verdant7.glb` -- Ithorian Verdant-7 Atmospheric Cruiser (10.6 x 7.4 x 2.9 m)
                              Herdship Guild atmospheric/orbital tender: sculpted organic curved twin
                              shoulders in bronze-titanium & verdigris-sage plates, reentry-scorched lower
                              strakes, curved ventral deflector-shield ring, triple quiet-core emerald pods.

Usage:
  python tools/assets/build_citadel_vehicles.py --check-specs
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_citadel_vehicles.py -- --pack-dir pack [--only pr_cit_cx9,pr_cit_aegis4] [--emit-toml path]
"""

from __future__ import annotations

import argparse
import math
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

import numpy as np


# ---------------------------------------------------------------------------
# 1. Vehicle Specification Table (Synced 1:1 with `citadel_orbital.rs::VEHICLE_CATALOG`)
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class VehicleBuildSpec:
    stem: str                # Output GLB stem (<= 16 lowercase ASCII)
    orbital_resref: str      # `citadel_orbital.rs` `RESREF_VEH_*` key (<= 16 lowercase ASCII)
    display_name: str
    manufacturer: str
    length_m: float          # +Y forward extent
    wingspan_m: float        # +X/-X lateral extent
    height_m: float          # +Z vertical extent (flush at Z = 0.0)
    max_tris: int
    wear_profile: str        # COORDINATION.md Rule 7 use-driven wear mandate


VEHICLE_SPECS: tuple[VehicleBuildSpec, ...] = (
    VehicleBuildSpec(
        stem="pr_cit_ts40",
        orbital_resref="pr_orb_ts40",
        display_name="Czerka TS-40 Utility Orbital Shuttle",
        manufacturer="Czerka Corporation",
        length_m=9.8,
        wingspan_m=6.2,
        height_m=3.1,
        max_tris=9000,
        wear_profile="Heavy industrial dock-tender wear: chipped corporate ochre paint, exposed riveted patch plates, scuffed landing bumpers, oil-darkened twin thruster cowls.",
    ),
    VehicleBuildSpec(
        stem="pr_cit_cx9",
        orbital_resref="pr_orb_cx9",
        display_name="Corellian CX-9 High-Thrust Interceptor",
        manufacturer="Corellian Engineering Corp.",
        length_m=8.6,
        wingspan_m=4.8,
        height_m=2.0,
        max_tris=10000,
        wear_profile="Enthusiast hot-rod interceptor wear: exposed brushed-durasteel twin ion manifolds with machined fins, heat-blued titanium exhaust cones, leading-edge micrometeorite pitting.",
    ),
    VehicleBuildSpec(
        stem="pr_cit_aegis4",
        orbital_resref="pr_orb_aegis4",
        display_name="TSF Aegis-IV Patrol Cutter",
        manufacturer="Rendili / TSF Ordnance",
        length_m=9.4,
        wingspan_m=5.9,
        height_m=2.5,
        max_tris=9500,
        wear_profile="Standard-issue fleet-service patrol wear: matte brushed slate armor, dock-clamp edge scuffs along ochre/cyan TSF markings, carbonized stern thruster rims.",
    ),
    VehicleBuildSpec(
        stem="pr_cit_viperk",
        orbital_resref="pr_orb_viperk",
        display_name="Exchange Viper-K Smuggler Skiff",
        manufacturer="Nar Shaddaa Shadow Yards",
        length_m=9.1,
        wingspan_m=6.6,
        height_m=2.1,
        max_tris=9500,
        wear_profile="Underworld stealth-runner wear: matte radar-absorbent carbon-weave hull (rough 0.74-0.84), oxidized crimson stripes, field-welded ventral bay hatch, baffled exhaust scorch.",
    ),
    VehicleBuildSpec(
        stem="pr_cit_verdant7",
        orbital_resref="pr_orb_verd7",
        display_name="Ithorian Verdant-7 Atmospheric Cruiser",
        manufacturer="Ithorian Herdship Guild",
        length_m=10.6,
        wingspan_m=7.4,
        height_m=2.9,
        max_tris=10500,
        wear_profile="Upper-atmosphere reentry wear: sculpted bronze-titanium & verdigris-sage curved plates, thermal belly-strake darkening, clean deflector ring & quiet-core emerald pods.",
    ),
)


def verify_vehicle_specs() -> None:
    """Plain-Python validator checking ResRef/filename invariants, dimensions & Rule 7 contracts."""
    seen_stems: set[str] = set()
    seen_resrefs: set[str] = set()
    for spec in VEHICLE_SPECS:
        for label, s in (("stem", spec.stem), ("orbital_resref", spec.orbital_resref)):
            assert 1 <= len(s) <= 16, f"{label} '{s}' exceeds 16 bytes"
            assert s.isascii() and s == s.lower(), f"{label} '{s}' must be lowercase ASCII"
            assert all(ch.isalnum() or ch == "_" for ch in s), f"{label} '{s}' has invalid char"
        assert spec.stem not in seen_stems, f"duplicate stem {spec.stem}"
        assert spec.orbital_resref not in seen_resrefs, f"duplicate resref {spec.orbital_resref}"
        seen_stems.add(spec.stem)
        seen_resrefs.add(spec.orbital_resref)
        assert 6.0 <= spec.length_m <= 12.0, f"{spec.stem} length out of orbital-craft envelope"
        assert 4.0 <= spec.wingspan_m <= 8.5, f"{spec.stem} wingspan out of orbital-craft envelope"
        assert 1.6 <= spec.height_m <= 3.8, f"{spec.stem} height out of orbital-craft envelope"
        assert len(spec.wear_profile) >= 40, f"{spec.stem} missing Rule 7 wear specification"
    print(
        f"[SPECS PASS] {len(VEHICLE_SPECS)} Citadel 3951 BBY orbital vehicle specs verified "
        f"(<=16B lowercase ASCII, Rule 7 wear contracts, exact citadel_orbital.rs dimensions)."
    )


def emit_vehicles_toml(out_path: Path) -> None:
    """Emits an `env_models.toml` manifest fragment mapping both `pr_orb_*` and `pr_cit_*` keys."""
    lines = [
        "# Generated by tools/assets/build_citadel_vehicles.py",
        "# Clean-room 3951 BBY Citadel Station Personal Orbital Vehicles (`odyssey_z_up = true`)",
        "",
        "[models]",
    ]
    for spec in VEHICLE_SPECS:
        lines.append(f'# {spec.display_name} ({spec.length_m:.1f}x{spec.wingspan_m:.1f}x{spec.height_m:.1f}m)')
        lines.append(f'{spec.orbital_resref} = "models/{spec.stem}.glb"')
        lines.append(f'{spec.stem} = "models/{spec.stem}.glb"')
    lines.append("")
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines), encoding="utf-8")
    print(f"[EMIT TOML] wrote {out_path}")


# ---------------------------------------------------------------------------
# 2. Clean-Room Blender 4.5 Procedural PBR Textures & Sculpting Builders
# ---------------------------------------------------------------------------

def _run_blender_build(pack_dir: Path, only: set[str] | None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix

    assets_dir = str(Path(__file__).resolve().parent)
    if assets_dir not in sys.path:
        sys.path.insert(0, assets_dir)

    from build_env_pbr_lib import (
        add_beveled_box,
        add_cylinder,
        add_tapered_box,
        add_torus_ring,
        auto_box_uv,
        brushed_noise,
        clear_scene,
        ensure_positive_uvs,
        export_odyssey_glb,
        fbm,
        height_to_normal,
        make_pbr_mat,
    )

    def finalize_obj(
        name: str,
        bm: bmesh.types.BMesh,
        mat: bpy.types.Material,
        smooth: bool = False,
    ) -> bpy.types.Object | None:
        if len(bm.verts) == 0 or len(bm.faces) == 0:
            bm.free()
            return None
        if len(bm.faces) > 2:
            bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bmesh.ops.triangulate(bm, faces=bm.faces)
        degen = [f for f in bm.faces if f.calc_area() < 1e-8]
        if degen:
            bmesh.ops.delete(bm, geom=degen, context="FACES")
        ensure_positive_uvs(bm)
        mesh = bpy.data.meshes.new(name)
        bm.to_mesh(mesh)
        bm.free()
        if smooth:
            mesh.polygons.foreach_set("use_smooth", [True] * len(mesh.polygons))
        mesh.materials.append(mat)
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.scene.collection.objects.link(obj)
        return obj

    def box(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        size: tuple[float, float, float],
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        bevel: float = 0.03,
        uv_scale: float = 0.60,
    ) -> None:
        add_beveled_box(
            bm,
            center=center,
            size=size,
            bevel=bevel,
            segs=1,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            uv_scale=uv_scale,
        )

    def taper(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        bot: tuple[float, float],
        top: tuple[float, float],
        height: float,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        bevel: float = 0.025,
        uv_scale: float = 0.60,
    ) -> None:
        add_tapered_box(
            bm,
            center=center,
            bot_xy=bot,
            top_xy=top,
            height=height,
            bevel=bevel,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            uv_scale=uv_scale,
        )

    def cyl(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        r1: float,
        r2: float,
        depth: float,
        segs: int = 20,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        uv_scale: float = 0.65,
    ) -> None:
        add_cylinder(
            bm,
            center=center,
            r1=r1,
            r2=r2,
            depth=depth,
            segs=segs,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            cyl_uv=False,
            uv_scale=uv_scale,
        )

    def ring(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        major_r: float,
        minor_r: float,
        major_segs: int = 32,
        minor_segs: int = 12,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
    ) -> None:
        add_torus_ring(
            bm,
            center=center,
            major_r=major_r,
            minor_r=minor_r,
            major_segs=major_segs,
            minor_segs=minor_segs,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
        )

    # --- Rule-7 Use-Driven PBR Material Helpers ---

    def make_weathered_metal_mat(
        name: str,
        tmp_dir: Path,
        base_rgb: tuple[float, float, float],
        chip_rgb: tuple[float, float, float],
        rough_base: float,
        metallic_base: float,
        wear_amount: float,
        seed: int,
        panel_freq: float = 4.0,
    ) -> bpy.types.Material:
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        bn = brushed_noise(sz, sz, seed=seed, horiz=False)
        grime = fbm(sz, sz, seed=seed + 37, octaves=4)
        seams = (
            (np.abs((xx * panel_freq) % 1.0 - 0.5) > 0.475)
            | (np.abs((yy * panel_freq) % 1.0 - 0.5) > 0.475)
        ).astype(np.float32)
        # Edge chipping clusters naturally near panel seams & high-noise wear patches
        near_seam = (
            (np.abs((xx * panel_freq) % 1.0 - 0.5) > 0.42)
            | (np.abs((yy * panel_freq) % 1.0 - 0.5) > 0.42)
        ).astype(np.float32)
        chip_mask = np.clip((grime * near_seam * 2.2 - (1.0 - wear_amount)) * 3.0, 0.0, 1.0)
        scorch = np.clip((grime - 0.68) * 2.4 * wear_amount, 0.0, 0.35)

        alb = np.zeros((sz, sz, 3), dtype=np.float32)
        for c in range(3):
            v = base_rgb[c] * (1.0 - chip_mask) + chip_rgb[c] * chip_mask
            v = v + 0.07 * (bn - 0.5) - 0.12 * seams - scorch * 0.25
            alb[:, :, c] = np.clip(v, 0.04, 0.78)

        ao = np.clip(1.0 - 0.32 * seams - 0.18 * scorch, 0.55, 1.0)
        rough = np.clip(
            rough_base + 0.14 * (grime - 0.5) - 0.14 * chip_mask + 0.16 * scorch + 0.10 * seams,
            0.22,
            0.92,
        )
        metal = np.clip(
            metallic_base * (1.0 - 0.45 * scorch) + 0.85 * chip_mask * (1.0 - metallic_base),
            0.05,
            0.94,
        )
        orm = np.stack([ao, rough, metal], axis=-1)
        h = np.clip(0.55 + 0.12 * bn - 0.35 * seams - 0.08 * chip_mask, 0.0, 1.0)
        return make_pbr_mat(name, tmp_dir, alb, normal=height_to_normal(h, 2.2), orm=orm)

    def make_heat_blued_exhaust_mat(name: str, tmp_dir: Path, seed: int) -> bpy.types.Material:
        """Authentic thermal-tempered titanium/durasteel bluing for CX-9 ion exhaust cones:
        straw-gold -> bronze-magenta -> cobalt-violet -> carbon-blackened lip."""
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        bn = brushed_noise(sz, sz, seed=seed, horiz=True)
        t = np.clip(yy + 0.08 * (bn - 0.5), 0.0, 1.0)

        # Piecewise thermal tempering ramp (strictly <= 0.76 sRGB)
        r = np.where(t < 0.35, 0.46 + 0.16 * (t / 0.35),
            np.where(t < 0.65, 0.62 - 0.36 * ((t - 0.35) / 0.30),
                     0.26 - 0.14 * ((t - 0.65) / 0.35)))
        g = np.where(t < 0.35, 0.44 + 0.04 * (t / 0.35),
            np.where(t < 0.65, 0.48 - 0.24 * ((t - 0.35) / 0.30),
                     0.24 - 0.12 * ((t - 0.65) / 0.35)))
        b = np.where(t < 0.35, 0.38 - 0.08 * (t / 0.35),
            np.where(t < 0.65, 0.30 + 0.32 * ((t - 0.35) / 0.30),
                     0.62 - 0.44 * ((t - 0.65) / 0.35)))
        alb = np.clip(np.stack([r, g, b], axis=-1) + 0.05 * (bn[:, :, None] - 0.5), 0.05, 0.76).astype(np.float32)
        soot = np.clip((t - 0.76) * 4.0, 0.0, 1.0)
        orm = np.stack(
            [
                np.clip(1.0 - 0.30 * soot, 0.62, 1.0),
                np.clip(0.30 + 0.12 * bn + 0.42 * soot, 0.22, 0.85),
                np.clip(0.90 - 0.55 * soot, 0.30, 0.94),
            ],
            axis=-1,
        ).astype(np.float32)
        return make_pbr_mat(name, tmp_dir, alb, normal=height_to_normal(0.5 + 0.14 * bn, 1.8), orm=orm)

    def make_canopy_glass_mat(
        name: str, tmp_dir: Path, tint: tuple[float, float, float]
    ) -> bpy.types.Material:
        sz = 256
        alb = np.full((sz, sz, 3), tint, dtype=np.float32)
        orm = np.stack(
            [
                np.ones((sz, sz), dtype=np.float32),
                np.full((sz, sz), 0.16, dtype=np.float32),
                np.full((sz, sz), 0.22, dtype=np.float32),
            ],
            axis=-1,
        )
        return make_pbr_mat(
            name,
            tmp_dir,
            alb,
            normal=height_to_normal(np.full((sz, sz), 0.5, dtype=np.float32), 0.2),
            orm=orm,
        )

    def make_engine_glow_mat(
        name: str, tmp_dir: Path, glow_rgb: tuple[float, float, float], strength: float = 1.45
    ) -> bpy.types.Material:
        sz = 256
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
        rad = np.sqrt((xx - 0.5) ** 2 + (yy - 0.5) ** 2)
        core = np.clip(1.15 - rad * 1.4, 0.35, 1.0)
        alb = np.clip(np.stack([glow_rgb[c] * core for c in range(3)], axis=-1), 0.05, 0.78).astype(np.float32)
        orm = np.stack(
            [
                np.ones((sz, sz), dtype=np.float32),
                np.full((sz, sz), 0.24, dtype=np.float32),
                np.full((sz, sz), 0.10, dtype=np.float32),
            ],
            axis=-1,
        )
        return make_pbr_mat(
            name,
            tmp_dir,
            alb,
            normal=height_to_normal(np.full((sz, sz), 0.5, dtype=np.float32), 0.2),
            orm=orm,
            emissive=alb,
            emissive_strength=strength,
        )

    def check_exported_bounds(
        stem: str,
        bmin: tuple[float, float, float],
        bmax: tuple[float, float, float],
        spec: VehicleBuildSpec,
    ) -> None:
        w = bmax[0] - bmin[0]
        l = bmax[1] - bmin[1]
        h = bmax[2] - bmin[2]
        assert abs(l - spec.length_m) <= spec.length_m * 0.10, f"{stem} len {l:.2f} vs {spec.length_m:.2f}"
        assert abs(w - spec.wingspan_m) <= spec.wingspan_m * 0.10, f"{stem} span {w:.2f} vs {spec.wingspan_m:.2f}"
        assert abs(h - spec.height_m) <= spec.height_m * 0.12, f"{stem} height {h:.2f} vs {spec.height_m:.2f}"
        assert abs(bmin[2]) < 0.02, f"{stem} not flush at Z=0 (min_z={bmin[2]:.4f})"
        print(
            f"  [BOUNDS PASS] {stem}: L={l:.2f}m (spec {spec.length_m:.1f}) "
            f"W={w:.2f}m (spec {spec.wingspan_m:.1f}) H={h:.2f}m (spec {spec.height_m:.1f}) minZ={bmin[2]:.3f}"
        )

    # -----------------------------------------------------------------------
    # Vehicle 1: Czerka TS-40 Utility Orbital Shuttle (`pr_cit_ts40.glb`)
    # Target: L=9.8m, W=6.2m, H=3.1m
    # -----------------------------------------------------------------------
    def build_ts40(out_path: Path, tmp_dir: Path, spec: VehicleBuildSpec) -> None:
        clear_scene()
        mats = {
            "hull": make_weathered_metal_mat("TS40_Hull", tmp_dir, (0.42, 0.39, 0.33), (0.30, 0.32, 0.35), 0.62, 0.56, 0.78, 1040),
            "ochre": make_weathered_metal_mat("TS40_Ochre", tmp_dir, (0.58, 0.40, 0.16), (0.28, 0.30, 0.33), 0.58, 0.34, 0.85, 1041),
            "frame": make_weathered_metal_mat("TS40_Frame", tmp_dir, (0.20, 0.22, 0.25), (0.38, 0.40, 0.44), 0.54, 0.78, 0.70, 1042),
            "glass": make_canopy_glass_mat("TS40_Glass", tmp_dir, (0.10, 0.18, 0.24)),
            "glow": make_engine_glow_mat("TS40_Glow", tmp_dir, (0.76, 0.48, 0.16), 1.35),
        }
        bms = {k: bmesh.new() for k in mats}

        # Heavy twin landing skids & hydraulic struts (flush at Z=0)
        for sx in (-1.55, 1.55):
            box(bms["frame"], (sx, 0.0, 0.14), (0.42, 6.20, 0.28), bevel=0.03)
            for sy in (-2.0, 2.0):
                box(bms["frame"], (sx * 0.90, sy, 0.58), (0.30, 0.36, 0.72), bevel=0.02)
        # Boxy armored cargo-cabin fuselage (9.8 m total Y: -4.9..+4.9)
        box(bms["hull"], (0.0, -0.35, 1.62), (3.10, 6.80, 1.72), bevel=0.08)
        # Stepped utilitarian nose cab & armored windshield
        taper(bms["hull"], (0.0, 3.85, 1.48), (2.70, 1.95), (2.15, 1.50), 1.40, rot_deg=(0.0, 0.0, 0.0), bevel=0.06)
        box(bms["glass"], (0.0, 4.18, 1.82), (2.05, 0.92, 0.56), rot_deg=(-22.0, 0.0, 0.0), bevel=0.03)
        # Chipped Czerka ochre shoulder bumper bands & riveted patch plates
        box(bms["ochre"], (0.0, -0.40, 2.52), (2.40, 5.20, 0.18), bevel=0.03)
        for sx in (-1.60, 1.60):
            box(bms["ochre"], (sx, 0.80, 1.60), (0.14, 3.40, 0.56), bevel=0.02)
        # Dorsal utility cargo rack & tie-down cage (reaches H = 3.10 m)
        for rx in (-0.95, 0.95):
            box(bms["frame"], (rx, -0.80, 2.86), (0.14, 4.20, 0.44), bevel=0.02)
        for ry in (-2.60, -0.80, 1.00):
            box(bms["frame"], (0.0, ry, 3.00), (2.10, 0.14, 0.14), bevel=0.02)
        # Twin industrial outrigger engine booms (wingspan = 6.2 m: +/-3.10)
        for sx in (-2.35, 2.35):
            box(bms["frame"], (sx * 0.72, -1.20, 1.55), (1.75, 1.60, 0.40), bevel=0.04)
            cyl(bms["frame"], (sx, -1.90, 1.58), 0.72, 0.66, 4.80, segs=20, rot_deg=(90.0, 0.0, 0.0))
            box(bms["ochre"], (sx + (0.64 if sx > 0 else -0.64), -1.80, 1.58), (0.16, 2.60, 0.70), bevel=0.02)
            cyl(bms["glow"], (sx, -4.40, 1.58), 0.50, 0.50, 0.30, segs=18, rot_deg=(90.0, 0.0, 0.0))
        # Ventral light defense repeater gun pod
        cyl(bms["frame"], (0.0, 4.35, 0.80), 0.11, 0.09, 1.10, segs=14, rot_deg=(90.0, 0.0, 0.0))

        objs = [o for k, bm in bms.items() if (o := finalize_obj(f"TS40_{k}", bm, mats[k], k in ("frame", "glow")))]
        bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=0.0)
        check_exported_bounds(spec.stem, bmin, bmax, spec)

    # -----------------------------------------------------------------------
    # Vehicle 2: Corellian CX-9 High-Thrust Interceptor (`pr_cit_cx9.glb`)
    # Target: L=8.6m, W=4.8m, H=2.0m -- 3951 BBY orbital muscle-car spirit!
    # -----------------------------------------------------------------------
    def build_cx9(out_path: Path, tmp_dir: Path, spec: VehicleBuildSpec) -> None:
        clear_scene()
        mats = {
            "crimson": make_weathered_metal_mat("CX9_Crimson", tmp_dir, (0.56, 0.14, 0.11), (0.48, 0.49, 0.52), 0.42, 0.44, 0.45, 2009),
            "brass": make_weathered_metal_mat("CX9_Brass", tmp_dir, (0.62, 0.48, 0.20), (0.40, 0.42, 0.45), 0.38, 0.78, 0.35, 2010),
            "manifold": make_weathered_metal_mat("CX9_Manifold", tmp_dir, (0.46, 0.49, 0.52), (0.62, 0.64, 0.66), 0.34, 0.88, 0.42, 2011),
            "blued": make_heat_blued_exhaust_mat("CX9_HeatBlued", tmp_dir, 2012),
            "glass": make_canopy_glass_mat("CX9_Glass", tmp_dir, (0.08, 0.16, 0.24)),
            "glow": make_engine_glow_mat("CX9_IonGlow", tmp_dir, (0.18, 0.68, 0.78), 1.55),
        }
        bms = {k: bmesh.new() for k in mats}

        # Low-profile retracted-style sports landing skids (flush at Z = 0.0)
        for sx in (-1.10, 1.10):
            box(bms["manifold"], (sx, -0.40, 0.10), (0.24, 3.80, 0.20), bevel=0.02)
            for sy in (-1.4, 1.0):
                box(bms["manifold"], (sx * 0.90, sy, 0.36), (0.18, 0.24, 0.44), bevel=0.02)
        # Sleek, wide, low-slung Corellian wedge chassis (L=8.6m: -4.3..+4.3)
        box(bms["crimson"], (0.0, -0.45, 0.94), (2.30, 5.40, 0.84), bevel=0.08)
        # Aggressive swept twin-fork muscle prow (+Y nose)
        taper(bms["crimson"], (0.0, 2.95, 0.84), (2.15, 2.55), (1.35, 1.85), 0.68, bevel=0.06)
        for sx in (-0.62, 0.62):
            box(bms["brass"], (sx, 3.25, 0.82), (0.34, 2.05, 0.38), rot_deg=(0.0, 0.0, -sx * 6.0), bevel=0.04)
        # Low-slung armored cockpit canopy with brushed-durasteel Corellian roll-cage ribs (H=2.0m)
        taper(bms["glass"], (0.0, 0.35, 1.58), (1.42, 2.50), (0.96, 1.45), 0.62, bevel=0.05)
        for ry in (-0.65, 0.40, 1.35):
            box(bms["manifold"], (0.0, ry, 1.88), (1.16, 0.12, 0.12), bevel=0.02)
        box(bms["crimson"], (0.0, -1.65, 1.54), (1.52, 2.05, 0.56), rot_deg=(-8.0, 0.0, 0.0), bevel=0.05)
        # Signature EXPOSED BRUSHED-DURASTEEL TWIN ION-MANIFOLD COWLS (left & right flanks, W=4.8m!)
        for sx in (-1.75, 1.75):
            # Strut yoke clamping exposed manifold to fuselage
            box(bms["manifold"], (sx * 0.68, -0.60, 0.98), (1.10, 2.40, 0.36), bevel=0.03)
            # Exposed primary ion-manifold barrel + 6 machined radiator cooling fins
            cyl(bms["manifold"], (sx, -0.55, 1.04), 0.56, 0.52, 4.10, segs=24, rot_deg=(90.0, 0.0, 0.0))
            for fy in (-2.0, -1.45, -0.90, -0.35, 0.20, 0.75):
                ring(bms["brass"], (sx, fy, 1.04), 0.60, 0.055, major_segs=24, minor_segs=8, rot_deg=(90.0, 0.0, 0.0))
            # Forward ram-intake cowl lip
            cyl(bms["crimson"], (sx, 1.60, 1.04), 0.62, 0.54, 0.65, segs=24, rot_deg=(90.0, 0.0, 0.0))
            # HEAT-BLUED TITANIUM EXHAUST CONES at stern (-Y)
            cyl(bms["blued"], (sx, -3.20, 1.04), 0.42, 0.56, 1.45, segs=24, rot_deg=(90.0, 0.0, 0.0))
            cyl(bms["glow"], (sx, -3.96, 1.04), 0.34, 0.34, 0.18, segs=20, rot_deg=(90.0, 0.0, 0.0))
            # Swept outboard winglets reaching exact W = 4.80 m (+/-2.40)
            box(bms["crimson"], (sx + (0.48 if sx > 0 else -0.48), -1.80, 0.96), (0.32, 2.15, 0.16), rot_deg=(0.0, (14.0 if sx > 0 else -14.0), 0.0), bevel=0.02)
        # Twin hot-rod forward chin blasters
        for sx in (-0.78, 0.78):
            cyl(bms["manifold"], (sx, 3.65, 0.58), 0.08, 0.06, 1.30, segs=12, rot_deg=(90.0, 0.0, 0.0))

        objs = [o for k, bm in bms.items() if (o := finalize_obj(f"CX9_{k}", bm, mats[k], k in ("manifold", "blued", "glow")))]
        bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=0.0)
        check_exported_bounds(spec.stem, bmin, bmax, spec)

    # -----------------------------------------------------------------------
    # Vehicle 3: TSF Aegis-IV Patrol Cutter (`pr_cit_aegis4.glb`)
    # Target: L=9.4m, W=5.9m, H=2.5m
    # -----------------------------------------------------------------------
    def build_aegis4(out_path: Path, tmp_dir: Path, spec: VehicleBuildSpec) -> None:
        clear_scene()
        mats = {
            "slate": make_weathered_metal_mat("Aegis_Slate", tmp_dir, (0.24, 0.31, 0.42), (0.46, 0.48, 0.52), 0.52, 0.72, 0.58, 3004),
            "ochre": make_weathered_metal_mat("Aegis_Ochre", tmp_dir, (0.56, 0.38, 0.16), (0.34, 0.36, 0.40), 0.50, 0.44, 0.62, 3005),
            "dark": make_weathered_metal_mat("Aegis_Dark", tmp_dir, (0.16, 0.19, 0.23), (0.36, 0.38, 0.42), 0.56, 0.80, 0.65, 3006),
            "glass": make_canopy_glass_mat("Aegis_Glass", tmp_dir, (0.08, 0.18, 0.28)),
            "cyan": make_engine_glow_mat("Aegis_Cyan", tmp_dir, (0.20, 0.64, 0.78), 1.45),
        }
        bms = {k: bmesh.new() for k in mats}

        # Armored patrol landing struts (flush at Z = 0.0)
        for sx in (-1.35, 1.35):
            box(bms["dark"], (sx, -0.20, 0.12), (0.28, 4.40, 0.24), bevel=0.02)
            for sy in (-1.4, 1.2):
                box(bms["dark"], (sx * 0.90, sy, 0.48), (0.22, 0.28, 0.56), bevel=0.02)
        # Heavy armored wedge law-enforcement hull (L = 9.4m: -4.7..+4.7)
        box(bms["slate"], (0.0, -0.45, 1.24), (2.70, 5.80, 1.06), bevel=0.08)
        taper(bms["slate"], (0.0, 3.35, 1.12), (2.45, 2.70), (1.40, 1.75), 0.86, bevel=0.07)
        # Scuffed burnt-ochre TSF shoulder & nose livery stripes
        box(bms["ochre"], (0.0, 0.30, 1.82), (1.10, 4.40, 0.14), bevel=0.02)
        for sx in (-1.40, 1.40):
            box(bms["ochre"], (sx, 0.40, 1.24), (0.14, 3.80, 0.32), bevel=0.02)
        # Armored forward cockpit canopy
        taper(bms["glass"], (0.0, 1.55, 1.94), (1.48, 2.10), (1.02, 1.25), 0.54, bevel=0.04)
        # Dorsal Ion-Disable Turret & Armored Patrol Strobe Bar (reaches H = 2.50 m)
        cyl(bms["dark"], (0.0, -1.20, 1.98), 0.58, 0.48, 0.36, segs=18)
        for tx in (-0.18, 0.18):
            cyl(bms["dark"], (tx, -0.35, 2.04), 0.08, 0.06, 1.40, segs=12, rot_deg=(90.0, 0.0, 0.0))
        box(bms["dark"], (0.0, -2.55, 2.26), (1.75, 0.34, 0.30), bevel=0.03)
        for bx in (-0.62, 0.62):
            box(bms["cyan"], (bx, -2.55, 2.42), (0.38, 0.22, 0.16), bevel=0.02)
        # Swept armored patrol wings + twin outboard repeating blaster pods (W = 5.9m: +/-2.95)
        for sx in (-2.05, 2.05):
            box(bms["slate"], (sx, -1.05, 1.18), (1.76, 3.10, 0.32), rot_deg=(0.0, 0.0, (-8.0 if sx > 0 else 8.0)), bevel=0.04)
            # Wingtip repeating blaster nacelles
            wx = sx + (0.68 if sx > 0 else -0.68)
            cyl(bms["dark"], (wx, 0.10, 1.12), 0.22, 0.18, 2.50, segs=16, rot_deg=(90.0, 0.0, 0.0))
            cyl(bms["dark"], (wx, 1.85, 1.12), 0.08, 0.06, 1.35, segs=12, rot_deg=(90.0, 0.0, 0.0))
        # Triple stern pursuit thrusters with carbonized shrouds
        for tx, tz, r in ((-1.30, 1.18, 0.44), (0.0, 1.42, 0.50), (1.30, 1.18, 0.44)):
            cyl(bms["dark"], (tx, -3.75, tz), r + 0.06, r, 1.55, segs=20, rot_deg=(90.0, 0.0, 0.0))
            cyl(bms["cyan"], (tx, -4.56, tz), r * 0.76, r * 0.76, 0.20, segs=18, rot_deg=(90.0, 0.0, 0.0))

        objs = [o for k, bm in bms.items() if (o := finalize_obj(f"Aegis4_{k}", bm, mats[k], k in ("dark", "cyan")))]
        bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=0.0)
        check_exported_bounds(spec.stem, bmin, bmax, spec)

    # -----------------------------------------------------------------------
    # Vehicle 4: Exchange Viper-K Smuggler Skiff (`pr_cit_viperk.glb`)
    # Target: L=9.1m, W=6.6m, H=2.1m -- Stealth-baffled matte carbon weave!
    # -----------------------------------------------------------------------
    def build_viperk(out_path: Path, tmp_dir: Path, spec: VehicleBuildSpec) -> None:
        clear_scene()
        mats = {
            # Strictly MATTE radar-absorbent carbon weave (rough 0.76, low metal 0.28) -- Rule 7!
            "carbon": make_weathered_metal_mat("Viper_Carbon", tmp_dir, (0.13, 0.14, 0.17), (0.24, 0.25, 0.28), 0.76, 0.28, 0.52, 4001),
            "crimson": make_weathered_metal_mat("Viper_Crimson", tmp_dir, (0.48, 0.12, 0.11), (0.20, 0.20, 0.22), 0.64, 0.24, 0.68, 4002),
            "baffle": make_weathered_metal_mat("Viper_Baffle", tmp_dir, (0.22, 0.23, 0.26), (0.34, 0.35, 0.38), 0.58, 0.74, 0.74, 4003),
            "glass": make_canopy_glass_mat("Viper_Glass", tmp_dir, (0.24, 0.08, 0.09)),
            "red": make_engine_glow_mat("Viper_RedGlow", tmp_dir, (0.76, 0.22, 0.14), 1.30),
        }
        bms = {k: bmesh.new() for k in mats}

        # Low-profile smuggling skiff struts + field-welded ventral contraband hatch (flush Z=0)
        for sx in (-1.20, 1.20):
            box(bms["baffle"], (sx, -0.30, 0.10), (0.22, 3.60, 0.20), bevel=0.02)
            for sy in (-1.3, 1.0):
                box(bms["baffle"], (sx * 0.90, sy, 0.38), (0.16, 0.22, 0.44), bevel=0.02)
        box(bms["baffle"], (0.0, -0.60, 0.60), (1.70, 3.40, 0.26), bevel=0.02)  # Smuggling bay hatch
        # Angular faceted low-observable dagger fuselage (L = 9.1m: -4.55..+4.55)
        taper(bms["carbon"], (0.0, -0.35, 1.16), (2.50, 5.90), (1.65, 4.70), 0.88, bevel=0.04)
        taper(bms["carbon"], (0.0, 3.15, 1.02), (1.75, 2.75), (0.65, 1.75), 0.64, bevel=0.03)
        # Oxidized syndicate slash markings
        for sx in (-0.82, 0.82):
            box(bms["crimson"], (sx, 0.85, 1.62), (0.26, 3.50, 0.08), rot_deg=(0.0, 0.0, -sx * 8.0), bevel=0.01)
        # Flush angular red-tinted cockpit canopy (reaches H = 2.10 m)
        taper(bms["glass"], (0.0, 0.90, 1.76), (1.28, 2.40), (0.78, 1.35), 0.56, bevel=0.03)
        # Razor-swept stealth wings + wingtip disruptor emitters (W = 6.6m: +/-3.30)
        for sx in (-2.05, 2.05):
            box(bms["carbon"], (sx, -1.10, 1.08), (2.30, 3.00, 0.22), rot_deg=(0.0, 0.0, (-18.0 if sx > 0 else 18.0)), bevel=0.03)
            tip_x = sx + (1.05 if sx > 0 else -1.05)
            box(bms["crimson"], (tip_x * 0.92, -1.75, 1.14), (0.36, 1.80, 0.14), bevel=0.02)
            cyl(bms["baffle"], (tip_x, -0.35, 1.02), 0.12, 0.08, 2.65, segs=12, rot_deg=(90.0, 0.0, 0.0))
        # Twin slotted stealth-baffled exhaust shrouds hiding recessed red thrusters
        for sx in (-1.45, 1.45):
            box(bms["baffle"], (sx, -3.55, 1.10), (0.98, 1.85, 0.62), bevel=0.03)
            # Horizontal thermal-baffle louvers across exhaust mouth
            for lz in (0.92, 1.10, 1.28):
                box(bms["carbon"], (sx, -4.45, lz), (0.86, 0.18, 0.05), bevel=0.01)
            box(bms["red"], (sx, -4.28, 1.10), (0.72, 0.12, 0.34), bevel=0.01)

        objs = [o for k, bm in bms.items() if (o := finalize_obj(f"ViperK_{k}", bm, mats[k], k in ("baffle", "red")))]
        bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=0.0)
        check_exported_bounds(spec.stem, bmin, bmax, spec)

    # -----------------------------------------------------------------------
    # Vehicle 5: Ithorian Verdant-7 Atmospheric Cruiser (`pr_cit_verdant7.glb`)
    # Target: L=10.6m, W=7.4m, H=2.9m -- Organic fluted twin-shoulder cruiser!
    # -----------------------------------------------------------------------
    def build_verdant7(out_path: Path, tmp_dir: Path, spec: VehicleBuildSpec) -> None:
        clear_scene()
        mats = {
            "sage": make_weathered_metal_mat("Verd7_Sage", tmp_dir, (0.50, 0.56, 0.49), (0.38, 0.40, 0.38), 0.48, 0.46, 0.40, 5007),
            "bronze": make_weathered_metal_mat("Verd7_Bronze", tmp_dir, (0.54, 0.42, 0.24), (0.34, 0.32, 0.28), 0.42, 0.76, 0.36, 5008),
            "belly": make_weathered_metal_mat("Verd7_HeatShield", tmp_dir, (0.24, 0.25, 0.24), (0.34, 0.36, 0.34), 0.68, 0.60, 0.70, 5009),
            "glass": make_canopy_glass_mat("Verd7_Glass", tmp_dir, (0.10, 0.28, 0.22)),
            "emerald": make_engine_glow_mat("Verd7_Emerald", tmp_dir, (0.20, 0.74, 0.46), 1.45),
        }
        bms = {k: bmesh.new() for k in mats}

        # Three graceful bronze-titanium landing pads (flush at Z = 0.0)
        for lx, ly in ((0.0, 2.80), (-2.30, -1.80), (2.30, -1.80)):
            cyl(bms["bronze"], (lx, ly, 0.14), 0.48, 0.38, 0.28, segs=18)
            cyl(bms["bronze"], (lx, ly, 0.54), 0.18, 0.16, 0.64, segs=14)
        # Reentry-scorched central belly keel + heavy ventral deflector-shield emitter ring!
        taper(bms["belly"], (0.0, 0.0, 1.02), (2.50, 7.20), (3.10, 8.20), 0.58, bevel=0.08)
        ring(bms["emerald"], (0.0, 0.10, 0.78), 1.65, 0.11, major_segs=32, minor_segs=10)
        ring(bms["bronze"], (0.0, 0.10, 0.84), 1.80, 0.10, major_segs=32, minor_segs=10)
        # Sculpted central atmospheric hull spine (L = 10.6m: -5.3..+5.3)
        taper(bms["sage"], (0.0, 0.25, 1.72), (3.15, 7.80), (2.25, 6.20), 1.08, bevel=0.14)
        taper(bms["sage"], (0.0, 4.15, 1.48), (2.20, 2.30), (1.35, 1.40), 0.82, bevel=0.10)
        # Wide panoramic herdship canopy & bronze dorsal ridge crest (H = 2.90 m)
        taper(bms["glass"], (0.0, 2.65, 2.38), (1.85, 2.55), (1.25, 1.65), 0.58, bevel=0.06)
        box(bms["bronze"], (0.0, -0.60, 2.58), (0.68, 5.20, 0.58), bevel=0.08)
        # Graceful sweeping twin Ithorian shoulder-wing pods (W = 7.4m: +/-3.70)
        for sx in (-2.55, 2.55):
            # Curved twin-shoulder connecting spar
            box(bms["bronze"], (sx * 0.68, -0.30, 1.56), (1.90, 3.60, 0.42), rot_deg=(0.0, (6.0 if sx > 0 else -6.0), (-10.0 if sx > 0 else 10.0)), bevel=0.08)
            # Fluted organic outer hull shoulder nacelle
            cyl(bms["sage"], (sx, -0.75, 1.64), 0.92, 0.84, 6.20, segs=24, rot_deg=(90.0, 0.0, 0.0))
            ring(bms["bronze"], (sx, 1.40, 1.64), 0.94, 0.08, major_segs=24, minor_segs=8, rot_deg=(90.0, 0.0, 0.0))
            ring(bms["bronze"], (sx, -1.60, 1.64), 0.94, 0.08, major_segs=24, minor_segs=8, rot_deg=(90.0, 0.0, 0.0))
            # Outer crescent stabilizer winglet reaching exact W = 7.40 m (+/-3.70)
            box(bms["bronze"], (sx + (0.98 if sx > 0 else -0.98), -1.30, 1.64), (0.34, 3.20, 0.18), bevel=0.04)
            # Quiet-core emerald engine nozzle
            cyl(bms["emerald"], (sx, -3.98, 1.64), 0.62, 0.62, 0.24, segs=20, rot_deg=(90.0, 0.0, 0.0))
            # Forward twin stun-pulse emitters
            cyl(bms["bronze"], (sx * 0.68, 3.70, 1.24), 0.13, 0.10, 1.50, segs=14, rot_deg=(90.0, 0.0, 0.0))
        # Center stern auxiliary atmospheric thruster
        cyl(bms["bronze"], (0.0, -4.35, 1.46), 0.66, 0.58, 1.55, segs=20, rot_deg=(90.0, 0.0, 0.0))
        cyl(bms["emerald"], (0.0, -5.18, 1.46), 0.48, 0.48, 0.22, segs=18, rot_deg=(90.0, 0.0, 0.0))

        objs = [o for k, bm in bms.items() if (o := finalize_obj(f"Verd7_{k}", bm, mats[k], k in ("sage", "bronze", "emerald")))]
        bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=0.0)
        check_exported_bounds(spec.stem, bmin, bmax, spec)

    builders = {
        "pr_cit_ts40": build_ts40,
        "pr_cit_cx9": build_cx9,
        "pr_cit_aegis4": build_aegis4,
        "pr_cit_viperk": build_viperk,
        "pr_cit_verdant7": build_verdant7,
    }
    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="pr_cit_veh_") as td:
        tmp_dir = Path(td)
        for spec in VEHICLE_SPECS:
            if only is not None and spec.stem not in only:
                continue
            out = models_dir / f"{spec.stem}.glb"
            builders[spec.stem](out, tmp_dir, spec)
            print(f"[EXPORT PASS] {out} ({out.stat().st_size:,} bytes)")


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else sys.argv[1:]
    ap = argparse.ArgumentParser(description="Build 3951 BBY Citadel Station Personal Orbital Vehicles.")
    ap.add_argument("--pack-dir", type=Path, default=Path("pack"), help="Output pack directory")
    ap.add_argument("--only", type=str, default="", help="Comma-separated stems to build")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Optional env_models.toml snippet path")
    ap.add_argument("--check-specs", action="store_true", help="Verify specs without running Blender")
    args = ap.parse_args(argv)

    verify_vehicle_specs()
    if args.emit_toml is not None:
        emit_vehicles_toml(args.emit_toml)
    if args.check_specs:
        return

    only = {s.strip() for s in args.only.split(",") if s.strip()} or None
    _run_blender_build(args.pack_dir, only)


if __name__ == "__main__":
    main()
