#!/usr/bin/env python3
"""
Project Redemption — Clean-Room 3951 BBY Star Wars PBR Material & BMesh Library
(Blender 4.5 + NumPy, 100% Clean-Room Procedural)

Shared across:
  - tools/assets/build_env_overhaul_glb.py     (Core 6 Reworked + Containers)
  - tools/assets/build_env_furniture_tech.py   (Station/Ship Furniture, Consoles & Storage)
  - tools/assets/build_env_tombs_props.py      (Medical, Living, Cantina & Ancient Sith Tombs)

Every exported `.glb`:
  - Uses native KOTOR II +Z-up (`export_yup=False`, `extras.odyssey_z_up = true`).
  - Uses embedded PNG PBR textures only (matching `redeemed_glb.rs` PNG decoder).
  - Wires true ORM (`R=Occlusion` via `glTF Material Output`, `G=Roughness`, `B=Metallic`) + Normal + Emissive.
  - Lazily builds ONLY the materials used by the current prop for crisp detail & lean `<2s` load times.
"""

from __future__ import annotations

import json
import math
import struct
import zlib
from pathlib import Path
from typing import Callable

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector


# ---------------------------------------------------------------------------
# Deterministic PNG Writer (No PIL Needed Inside Blender Python)
# ---------------------------------------------------------------------------

def _png_chunk(tag: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(tag + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)


def save_png(path: Path, arr: np.ndarray) -> None:
    """Writes float32 [0..1] or uint8 (H, W, 3|4) as compact PNG."""
    path.parent.mkdir(parents=True, exist_ok=True)
    if arr.dtype != np.uint8:
        u8 = np.clip(np.rint(arr * 255.0), 0, 255).astype(np.uint8)
    else:
        u8 = arr
    h, w, c = u8.shape
    assert c in (3, 4), f"expected 3 or 4 channels, got {c}"
    color_type = 6 if c == 4 else 2
    raw = np.concatenate(
        [np.zeros((h, 1), dtype=np.uint8), u8.reshape(h, w * c)],
        axis=1,
    ).tobytes()
    ihdr = struct.pack(">IIBBBBB", w, h, 8, color_type, 0, 0, 0)
    idat = zlib.compress(raw, level=9)
    with path.open("wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(_png_chunk(b"IHDR", ihdr))
        f.write(_png_chunk(b"IDAT", idat))
        f.write(_png_chunk(b"IEND", b""))


# ---------------------------------------------------------------------------
# Procedural Noise, Surface Micro-Detail & Canon Aurebesh Rasterizer
# ---------------------------------------------------------------------------

def fbm(h: int, w: int, seed: int, octaves: int = 4) -> np.ndarray:
    out = np.zeros((h, w), dtype=np.float32)
    amp = 0.5
    norm = 0.0
    rng = np.random.default_rng(seed)
    for oct_i in range(octaves):
        step = max(2, 1 << (octaves - oct_i + 1))
        gh, gw = max(2, h // step), max(2, w // step)
        grid = rng.random((gh, gw), dtype=np.float32)
        ys = np.linspace(0, gh, h, endpoint=False, dtype=np.float32)
        xs = np.linspace(0, gw, w, endpoint=False, dtype=np.float32)
        y0 = np.floor(ys).astype(np.int32) % gh
        x0 = np.floor(xs).astype(np.int32) % gw
        y1 = (y0 + 1) % gh
        x1 = (x0 + 1) % gw
        fy = (ys - np.floor(ys))[:, None]
        fx = (xs - np.floor(xs))[None, :]
        fy = fy * fy * (3.0 - 2.0 * fy)
        fx = fx * fx * (3.0 - 2.0 * fx)
        v00 = grid[y0[:, None], x0[None, :]]
        v10 = grid[y0[:, None], x1[None, :]]
        v01 = grid[y1[:, None], x0[None, :]]
        v11 = grid[y1[:, None], x1[None, :]]
        out += ((v00 * (1.0 - fx) + v10 * fx) * (1.0 - fy) + (v01 * (1.0 - fx) + v11 * fx) * fy) * amp
        norm += amp
        amp *= 0.5
    return out / max(norm, 1e-6)


def brushed_noise(h: int, w: int, seed: int, horiz: bool = True) -> np.ndarray:
    base = fbm(h, w, seed, octaves=4)
    axis = 1 if horiz else 0
    shifts = (-12, -8, -4, -2, 0, 2, 4, 8, 12)
    return np.mean(np.stack([np.roll(base, k, axis=axis) for k in shifts]), axis=0)


def height_to_normal(height: np.ndarray, strength: float = 2.4) -> np.ndarray:
    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * strength
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * strength
    nx, ny, nz = -gx, -gy, np.ones_like(height)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    return np.clip(
        np.stack([nx * inv * 0.5 + 0.5, ny * inv * 0.5 + 0.5, nz * inv * 0.5 + 0.5], axis=-1),
        0.0,
        1.0,
    ).astype(np.float32)


def dilate_cutout_rgb(rgb: np.ndarray, alpha: np.ndarray, passes: int = 12) -> np.ndarray:
    """Alpha-bleed RGB dilation into transparent pixels so mipmaps & bilinear filtering have zero dark halos."""
    cur = rgb.astype(np.float32, copy=True)
    thresh = 16 if alpha.dtype == np.uint8 else 0.06
    valid = alpha > thresh
    for _ in range(passes):
        if np.all(valid):
            break
        acc = np.zeros_like(cur)
        cnt = np.zeros(alpha.shape, dtype=np.float32)
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dx == 0 and dy == 0:
                    continue
                nv = np.roll(np.roll(valid, dy, axis=0), dx, axis=1)
                nr = np.roll(np.roll(cur, dy, axis=0), dx, axis=1)
                m = nv & (~valid)
                acc += nr * m[:, :, None]
                cnt += m
        fill = cnt > 0
        if not np.any(fill):
            break
        cur[fill] = acc[fill] / cnt[fill, None]
        valid = valid | fill
    return cur


def _draw_seg(
    canvas: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    p0: tuple[float, float],
    p1: tuple[float, float],
    half_w: float,
    softness: float = 0.35,
) -> None:
    vx, vy = p1[0] - p0[0], p1[1] - p0[1]
    l2 = vx * vx + vy * vy + 1e-8
    t = np.clip(((xx - p0[0]) * vx + (yy - p0[1]) * vy) / l2, 0.0, 1.0)
    dx = xx - (p0[0] + t * vx)
    dy = yy - (p0[1] + t * vy)
    d = np.sqrt(dx * dx + dy * dy)
    val = np.clip((half_w - d) / (half_w * softness + 1e-4), 0.0, 1.0)
    np.maximum(canvas, val, out=canvas)


# Authentic 3951 BBY Canon Aurebesh vector glyphs (Aurek..Trill)
AUREBESH: dict[str, list[tuple[tuple[float, float], tuple[float, float]]]] = {
    "A": [((0.12, 0.88), (0.86, 0.62)), ((0.86, 0.62), (0.12, 0.14)), ((0.12, 0.66), (0.56, 0.52)), ((0.12, 0.36), (0.56, 0.48))],
    "B": [((0.18, 0.86), (0.82, 0.86)), ((0.18, 0.14), (0.82, 0.14)), ((0.18, 0.86), (0.28, 0.50)), ((0.28, 0.50), (0.18, 0.14)), ((0.82, 0.86), (0.72, 0.50)), ((0.72, 0.50), (0.82, 0.14))],
    "C": [((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.14), (0.84, 0.14)), ((0.16, 0.86), (0.50, 0.50)), ((0.50, 0.50), (0.16, 0.14))],
    "D": [((0.14, 0.16), (0.86, 0.16)), ((0.86, 0.16), (0.50, 0.86)), ((0.14, 0.84), (0.50, 0.84))],
    "E": [((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.52), (0.64, 0.52)), ((0.64, 0.52), (0.84, 0.14))],
    "F": [((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.84, 0.14)), ((0.16, 0.50), (0.62, 0.50)), ((0.16, 0.14), (0.58, 0.14))],
    "G": [((0.14, 0.86), (0.86, 0.86)), ((0.86, 0.86), (0.86, 0.14)), ((0.86, 0.14), (0.14, 0.14)), ((0.14, 0.14), (0.52, 0.54))],
    "H": [((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.14), (0.84, 0.14)), ((0.16, 0.50), (0.84, 0.50)), ((0.50, 0.86), (0.50, 0.50))],
    "I": [((0.42, 0.86), (0.42, 0.14)), ((0.42, 0.86), (0.72, 0.62))],
    "K": [((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.14), (0.84, 0.14)), ((0.84, 0.54), (0.42, 0.54))],
    "L": [((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.14), (0.84, 0.14)), ((0.60, 0.86), (0.84, 0.54))],
    "M": [((0.14, 0.86), (0.14, 0.14)), ((0.14, 0.14), (0.86, 0.86)), ((0.86, 0.86), (0.86, 0.14))],
    "N": [((0.16, 0.14), (0.50, 0.86)), ((0.50, 0.86), (0.84, 0.14)), ((0.50, 0.52), (0.84, 0.52))],
    "O": [((0.16, 0.14), (0.16, 0.64)), ((0.16, 0.64), (0.50, 0.86)), ((0.50, 0.86), (0.84, 0.64)), ((0.84, 0.64), (0.84, 0.14)), ((0.16, 0.14), (0.84, 0.14))],
    "P": [((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.84, 0.44)), ((0.54, 0.44), (0.84, 0.44))],
    "R": [((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.86), (0.16, 0.14)), ((0.84, 0.86), (0.52, 0.46))],
    "S": [((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.16, 0.14)), ((0.52, 0.14), (0.84, 0.14))],
    "T": [((0.16, 0.86), (0.84, 0.86)), ((0.50, 0.86), (0.20, 0.14)), ((0.50, 0.86), (0.80, 0.14))],
    "U": [((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.14), (0.84, 0.14)), ((0.84, 0.14), (0.84, 0.86)), ((0.50, 0.86), (0.50, 0.46))],
    "V": [((0.16, 0.86), (0.50, 0.14)), ((0.50, 0.14), (0.84, 0.86)), ((0.16, 0.86), (0.42, 0.86))],
}


def render_aurebesh_text(
    h: int,
    w: int,
    text: str,
    x0: float,
    x1: float,
    y0: float,
    y1: float,
    stroke: float = 0.006,
) -> np.ndarray:
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    yy = 1.0 - (yy / h)
    xx /= w
    canvas = np.zeros((h, w), dtype=np.float32)
    chars = [ch.upper() for ch in text]
    n = max(len(chars), 1)
    cw = (x1 - x0) / n
    for i, ch in enumerate(chars):
        if ch == " " or ch not in AUREBESH:
            continue
        bx0 = x0 + i * cw + cw * 0.12
        bx1 = x0 + (i + 1) * cw - cw * 0.12
        for (ax, ay), (bx, by) in AUREBESH[ch]:
            p0 = (bx0 + ax * (bx1 - bx0), y0 + ay * (y1 - y0))
            p1 = (bx0 + bx * (bx1 - bx0), y0 + by * (y1 - y0))
            _draw_seg(canvas, xx, yy, p0, p1, stroke)
    return canvas


# ---------------------------------------------------------------------------
# Blender 4.5 PBR Material Factory (Lazy Per-Prop Creation + True AO Socket)
# ---------------------------------------------------------------------------

def _get_gltf_occlusion_group() -> bpy.types.NodeTree:
    """Creates the standard Blender glTF 2.0 `glTF Material Output` node group so AO exports cleanly."""
    name = "glTF Material Output"
    if name in bpy.data.node_groups:
        return bpy.data.node_groups[name]
    ng = bpy.data.node_groups.new(name, "ShaderNodeTree")
    ng.interface.new_socket(name="Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
    return ng


def _load_packed_png(name: str, arr: np.ndarray, tmp_dir: Path, non_color: bool = False) -> bpy.types.Image:
    png_path = tmp_dir / f"{name}.png"
    if not png_path.is_file():
        save_png(png_path, arr)
    img = bpy.data.images.load(str(png_path), check_existing=False)
    img.name = name
    img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    img.pack()
    return img


def make_pbr_mat(
    name: str,
    tmp_dir: Path,
    albedo: np.ndarray,
    normal: np.ndarray | None = None,
    orm: np.ndarray | None = None,
    emissive: np.ndarray | None = None,
    emissive_strength: float = 1.0,
    metallic: float = 0.0,
    roughness: float = 0.5,
    alpha_mode: str = "OPAQUE",
    double_sided: bool = False,
    extras: dict | None = None,
    emissive_same_as_albedo: bool = False,
    alpha_cutoff: float = 0.45,
) -> bpy.types.Material:
    if name in bpy.data.materials:
        bpy.data.materials.remove(bpy.data.materials[name])
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    mat.use_backface_culling = not double_sided
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    tex_base = nt.nodes.new("ShaderNodeTexImage")
    tex_base.image = _load_packed_png(f"{name}_base", albedo, tmp_dir, non_color=False)
    nt.links.new(tex_base.outputs["Color"], bsdf.inputs["Base Color"])

    mode_norm = "MASK" if str(alpha_mode).upper() in ("MASK", "CLIP") else str(alpha_mode).upper()
    if mode_norm == "BLEND":
        nt.links.new(tex_base.outputs["Alpha"], bsdf.inputs["Alpha"])
        try:
            if hasattr(mat, "blend_method"):
                mat.blend_method = "BLEND"
        except Exception:
            pass
    elif mode_norm == "MASK":
        # Linking Alpha ensures Blender 4.5 glTF export preserves the full 8-bit RGBA alpha channel;
        # `_patch_odyssey_z_up_and_extras` then guarantees exact `alphaMode="MASK"` + `alphaCutoff`!
        nt.links.new(tex_base.outputs["Alpha"], bsdf.inputs["Alpha"])
        try:
            if hasattr(mat, "blend_method"):
                mat.blend_method = "CLIP"
            if hasattr(mat, "alpha_threshold"):
                mat.alpha_threshold = float(alpha_cutoff)
        except Exception:
            pass

    # Record deterministic glTF material flags for post-export JSON patching (stripped from extras).
    mat["_pr_alpha_mode"] = mode_norm
    mat["_pr_alpha_cutoff"] = float(alpha_cutoff)
    mat["_pr_double_sided"] = bool(double_sided)

    if orm is not None:
        tex_orm = nt.nodes.new("ShaderNodeTexImage")
        tex_orm.image = _load_packed_png(f"{name}_orm", orm, tmp_dir, non_color=True)
        sep = nt.nodes.new("ShaderNodeSeparateColor")
        nt.links.new(tex_orm.outputs["Color"], sep.inputs["Color"])
        nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
        nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])
        # Wire Red channel to glTF Material Output -> Occlusion (shared image, 0 extra bytes!)
        gltf_out = nt.nodes.new("ShaderNodeGroup")
        gltf_out.node_tree = _get_gltf_occlusion_group()
        nt.links.new(sep.outputs["Red"], gltf_out.inputs["Occlusion"])
    else:
        bsdf.inputs["Metallic"].default_value = metallic
        bsdf.inputs["Roughness"].default_value = roughness

    if normal is not None:
        tex_n = nt.nodes.new("ShaderNodeTexImage")
        tex_n.image = _load_packed_png(f"{name}_nrm", normal, tmp_dir, non_color=True)
        nmap = nt.nodes.new("ShaderNodeNormalMap")
        nmap.inputs["Strength"].default_value = 1.0
        nt.links.new(tex_n.outputs["Color"], nmap.inputs["Color"])
        nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])

    eff_em_strength = min(float(emissive_strength), 0.72)
    if emissive_same_as_albedo:
        nt.links.new(tex_base.outputs["Color"], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = eff_em_strength
    elif emissive is not None:
        tex_em = nt.nodes.new("ShaderNodeTexImage")
        tex_em.image = _load_packed_png(f"{name}_em", emissive, tmp_dir, non_color=False)
        nt.links.new(tex_em.outputs["Color"], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = eff_em_strength

    if extras:
        for k, v in extras.items():
            mat[k] = v

    return mat


class StarWarsMaterialCache:
    """Pre-computes clean-room Star Wars 3951 BBY texture arrays once per run and lazily binds per-scene materials."""

    def __init__(self, tmp_dir: Path):
        self.tmp_dir = tmp_dir
        self._specs: dict[str, dict] = {}
        self._scene_mats: dict[str, bpy.types.Material] = {}
        self._build_specs()

    def reset_for_scene(self) -> None:
        self._scene_mats.clear()

    def get(self, key: str) -> bpy.types.Material:
        if key not in self._scene_mats:
            spec = self._specs[key]
            self._scene_mats[key] = make_pbr_mat(f"pr_sw_{key}", self.tmp_dir, **spec)
        return self._scene_mats[key]

    def _build_specs(self) -> None:
        # 512px hero panel grid
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n_fine = fbm(S, S, 17, 5)
        n_grime = fbm(S, S, 53, 4)
        br_h = brushed_noise(S, S, 23, horiz=True)
        br_v = brushed_noise(S, S, 31, horiz=False)

        # Crisp Star Wars hull panel seams + recessed corner rivets + edge wear along seams
        seam_x = ((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.490) | (np.abs(xx - 0.5) < 0.005)).astype(np.float32)
        seam_y = ((np.abs((yy * 2.0) % 1.0 - 0.5) > 0.490) | (np.abs(yy - 0.25) < 0.004) | (np.abs(yy - 0.75) < 0.004)).astype(np.float32)
        seams = np.maximum(seam_x, seam_y)
        # Edge highlight near seams (subtle chipped metal)
        edge_near = np.clip(
            (np.abs((xx * 2.0) % 1.0 - 0.5) > 0.472).astype(np.float32)
            + (np.abs((yy * 2.0) % 1.0 - 0.5) > 0.472).astype(np.float32),
            0.0, 1.0
        ) * (1.0 - seams) * np.clip((n_fine - 0.42) * 3.0, 0.0, 1.0)

        lx, ly = (xx * 2.0) % 1.0, (yy * 2.0) % 1.0
        rivets = np.zeros((S, S), dtype=np.float32)
        for rx in (0.045, 0.50, 0.955):
            for ry in (0.045, 0.955):
                d = np.sqrt((lx - rx) ** 2 + (ly - ry) ** 2)
                rivets = np.maximum(rivets, np.clip(1.0 - d / 0.015, 0.0, 1.0))

        # Subtle vertical oil/grime streaks under seams
        oil_drip = np.clip((n_grime - 0.48) * 2.4, 0.0, 1.0) * (0.35 + 0.65 * br_v)

        # 1. Brushed Old Republic Durasteel (gunmetal-silver architectural paneling)
        h_ds = np.clip(0.56 + 0.11 * br_h + 0.06 * n_fine - 0.44 * seams + 0.22 * rivets, 0.0, 1.0)
        ds_rgb = np.stack([
            0.40 + 0.14 * br_h + 0.14 * edge_near - 0.15 * seams - 0.09 * oil_drip,
            0.42 + 0.14 * br_h + 0.14 * edge_near - 0.15 * seams - 0.09 * oil_drip,
            0.45 + 0.15 * br_h + 0.15 * edge_near - 0.14 * seams - 0.08 * oil_drip,
        ], axis=-1)
        ds_orm = np.stack([
            np.clip(0.96 - 0.48 * seams - 0.14 * oil_drip, 0.35, 1.0),
            np.clip(0.30 + 0.20 * (1.0 - br_h) + 0.22 * seams + 0.16 * oil_drip - 0.10 * edge_near, 0.16, 0.85),
            np.clip(0.84 - 0.28 * seams - 0.18 * oil_drip + 0.10 * edge_near, 0.32, 0.96),
        ], axis=-1)
        self._specs["durasteel"] = dict(albedo=np.clip(ds_rgb, 0, 1), normal=height_to_normal(h_ds, 2.8), orm=ds_orm)

        # 2. Dark Forged Gunmetal / Structural Chassis
        S2 = 256
        y2, x2 = np.mgrid[0:S2, 0:S2].astype(np.float32) / S2
        nd = fbm(S2, S2, 37, 4)
        bd_br = brushed_noise(S2, S2, 41, horiz=True)
        hd = np.clip(0.52 + 0.12 * bd_br + 0.14 * nd, 0.0, 1.0)
        dark_rgb = np.stack([
            0.16 + 0.07 * bd_br + 0.05 * nd,
            0.175 + 0.07 * bd_br + 0.05 * nd,
            0.20 + 0.08 * bd_br + 0.05 * nd,
        ], axis=-1)
        dark_orm = np.stack([
            np.clip(0.88 + 0.12 * nd, 0.50, 1.0),
            np.clip(0.38 + 0.22 * (1.0 - bd_br), 0.22, 0.78),
            np.clip(0.76 + 0.10 * bd_br, 0.50, 0.92),
        ], axis=-1)
        self._specs["dark_chassis"] = dict(albedo=np.clip(dark_rgb, 0, 1), normal=height_to_normal(hd, 2.0), orm=dark_orm)

        # 3. Corellian / Republic Olive-Drab Painted Durasteel (512px POT crisp + lean)
        S3 = 512
        y3, x3 = np.mgrid[0:S3, 0:S3].astype(np.float32) / S3
        n3 = fbm(S3, S3, 17, 4)
        g3 = fbm(S3, S3, 53, 4)
        br3 = brushed_noise(S3, S3, 23, horiz=True)
        br3v = brushed_noise(S3, S3, 31, horiz=False)
        s3x = ((np.abs((x3 * 2.0) % 1.0 - 0.5) > 0.488) | (np.abs(x3 - 0.5) < 0.006)).astype(np.float32)
        s3y = ((np.abs((y3 * 2.0) % 1.0 - 0.5) > 0.488) | (np.abs(y3 - 0.25) < 0.005) | (np.abs(y3 - 0.75) < 0.005)).astype(np.float32)
        seams3 = np.maximum(s3x, s3y)
        edge3 = np.clip(
            (np.abs((x3 * 2.0) % 1.0 - 0.5) > 0.470).astype(np.float32)
            + (np.abs((y3 * 2.0) % 1.0 - 0.5) > 0.470).astype(np.float32),
            0.0, 1.0
        ) * (1.0 - seams3) * np.clip((n3 - 0.42) * 3.0, 0.0, 1.0)
        oil3 = np.clip((g3 - 0.48) * 2.4, 0.0, 1.0) * (0.35 + 0.65 * br3v)
        h3 = np.clip(0.56 + 0.11 * br3 + 0.06 * n3 - 0.42 * seams3, 0.0, 1.0)

        stencil = render_aurebesh_text(S3, S3, "REP C4", 0.14, 0.86, 0.42, 0.56, stroke=0.008) * 0.52
        paint_chip = np.clip((edge3 * 1.4 + np.clip((n3 - 0.68) * 4.5, 0.0, 1.0)) * (1.0 - seams3), 0.0, 1.0)
        ol_r = (0.24 + 0.07 * br3 - 0.08 * seams3 - 0.05 * oil3) * (1.0 - paint_chip) + 0.50 * paint_chip + 0.36 * stencil
        ol_g = (0.28 + 0.08 * br3 - 0.08 * seams3 - 0.05 * oil3) * (1.0 - paint_chip) + 0.52 * paint_chip + 0.33 * stencil
        ol_b = (0.23 + 0.06 * br3 - 0.07 * seams3 - 0.04 * oil3) * (1.0 - paint_chip) + 0.54 * paint_chip + 0.24 * stencil
        ol_orm = np.stack([
            np.clip(0.95 - 0.45 * seams3 - 0.12 * oil3, 0.38, 1.0),
            np.clip(0.54 + 0.16 * (1.0 - br3) + 0.18 * oil3 - 0.26 * paint_chip, 0.22, 0.88),
            np.clip(0.28 + 0.58 * paint_chip - 0.10 * oil3, 0.08, 0.92),
        ], axis=-1)
        self._specs["republic_olive"] = dict(
            albedo=np.clip(np.stack([ol_r, ol_g, ol_b], axis=-1), 0, 1),
            normal=height_to_normal(h3, 2.6),
            orm=ol_orm,
        )

        # 4. Old Republic Industrial Slate-Blue Plasteel (384px crisp + lean)
        band = ((y3 > 0.72) & (y3 < 0.78)).astype(np.float32) * (1.0 - seams3)
        sb_r = (0.24 + 0.08 * br3 - 0.08 * seams3 - 0.06 * oil3) * (1.0 - paint_chip) + 0.52 * paint_chip + 0.28 * band
        sb_g = (0.29 + 0.09 * br3 - 0.08 * seams3 - 0.06 * oil3) * (1.0 - paint_chip) + 0.54 * paint_chip + 0.21 * band
        sb_b = (0.34 + 0.10 * br3 - 0.08 * seams3 - 0.05 * oil3) * (1.0 - paint_chip) + 0.58 * paint_chip + 0.07 * band
        sb_orm = np.stack([
            np.clip(0.94 - 0.44 * seams3 - 0.12 * oil3, 0.38, 1.0),
            np.clip(0.46 + 0.18 * (1.0 - br3) + 0.16 * oil3 - 0.22 * paint_chip, 0.20, 0.86),
            np.clip(0.42 + 0.46 * paint_chip - 0.12 * oil3, 0.14, 0.92),
        ], axis=-1)
        self._specs["republic_slate"] = dict(
            albedo=np.clip(np.stack([sb_r, sb_g, sb_b], axis=-1), 0, 1),
            normal=height_to_normal(h3, 2.5),
            orm=sb_orm,
        )

        # 5. Weathered Industrial Rust-Ochre Cargo Alloy (384px crisp + lean)
        rust_p = np.clip((g3 - 0.44) * 2.4, 0.0, 1.0)
        ro_r = (0.38 + 0.10 * br3 + 0.14 * rust_p - 0.10 * seams3) * (1.0 - paint_chip) + 0.52 * paint_chip
        ro_g = (0.31 + 0.08 * br3 + 0.03 * rust_p - 0.09 * seams3) * (1.0 - paint_chip) + 0.53 * paint_chip
        ro_b = (0.24 + 0.06 * br3 - 0.04 * rust_p - 0.08 * seams3) * (1.0 - paint_chip) + 0.55 * paint_chip
        ro_orm = np.stack([
            np.clip(0.94 - 0.44 * seams3 - 0.14 * rust_p, 0.36, 1.0),
            np.clip(0.50 + 0.28 * rust_p - 0.22 * paint_chip, 0.22, 0.92),
            np.clip(0.56 - 0.34 * rust_p + 0.30 * paint_chip, 0.12, 0.92),
        ], axis=-1)
        self._specs["cargo_ochre"] = dict(
            albedo=np.clip(np.stack([ro_r, ro_g, ro_b], axis=-1), 0, 1),
            normal=height_to_normal(np.clip(h3 + 0.08 * rust_p, 0, 1), 2.8),
            orm=ro_orm,
        )

        # 6. Tarnished Old Republic Brass / Bronze (Valves, Clasps, Kolto Collars, Sith Gold Trim)
        nb = fbm(S2, S2, 71, 4)
        bb_br = brushed_noise(S2, S2, 73, horiz=True)
        brs_rgb = np.stack([
            0.70 + 0.14 * bb_br - 0.10 * (1.0 - nb),
            0.53 + 0.11 * bb_br - 0.09 * (1.0 - nb),
            0.25 + 0.07 * bb_br - 0.06 * (1.0 - nb),
        ], axis=-1)
        brs_orm = np.stack([
            np.clip(0.86 + 0.14 * nb, 0.52, 1.0),
            np.clip(0.24 + 0.24 * (1.0 - bb_br), 0.14, 0.56),
            np.full((S2, S2), 0.90, dtype=np.float32),
        ], axis=-1)
        self._specs["aged_brass"] = dict(
            albedo=np.clip(brs_rgb, 0, 1),
            normal=height_to_normal(np.clip(0.5 + 0.16 * bb_br + 0.10 * nb, 0, 1), 1.8),
            orm=brs_orm,
        )

        # 7. Dark Bantha-Hide / Synth-Leather Upholstery (Chairs, Benches, Cot Mattresses)
        nl = fbm(S2, S2, 83, 5)
        rib_l = np.sin(y2 * math.tau * 8.0) * 0.5 + 0.5
        stitch = (np.abs((x2 * 4.0) % 1.0 - 0.5) > 0.475).astype(np.float32) * (np.sin(y2 * math.tau * 36.0) > 0.0).astype(np.float32)
        hl = np.clip(0.45 + 0.16 * rib_l + 0.14 * nl - 0.25 * stitch, 0.0, 1.0)
        lth_rgb = np.stack([
            0.16 + 0.06 * nl + 0.03 * rib_l + 0.06 * stitch,
            0.13 + 0.05 * nl + 0.025 * rib_l + 0.05 * stitch,
            0.115 + 0.045 * nl + 0.02 * rib_l + 0.04 * stitch,
        ], axis=-1)
        lth_orm = np.stack([
            np.clip(0.84 + 0.16 * rib_l - 0.20 * stitch, 0.45, 1.0),
            np.clip(0.62 + 0.20 * (1.0 - nl) - 0.08 * rib_l, 0.42, 0.88),
            np.full((S2, S2), 0.02, dtype=np.float32),
        ], axis=-1)
        self._specs["dark_leather"] = dict(albedo=np.clip(lth_rgb, 0, 1), normal=height_to_normal(hl, 2.2), orm=lth_orm)

        # 8. Matte Vulcanized Rubber / Anti-Static Mat / Bumpers / Gaskets
        nr = fbm(S2, S2, 97, 4)
        tread = (np.sin(x2 * math.tau * 18.0) * np.sin(y2 * math.tau * 18.0) * 0.5 + 0.5) * 0.22
        rub_rgb = np.stack([0.085 + 0.03 * nr, 0.090 + 0.03 * nr, 0.098 + 0.03 * nr], axis=-1)
        rub_orm = np.stack([
            np.clip(0.82 + 0.18 * nr, 0.50, 1.0),
            np.clip(0.80 + 0.14 * (1.0 - nr), 0.65, 0.96),
            np.full((S2, S2), 0.02, dtype=np.float32),
        ], axis=-1)
        self._specs["rubber_trim"] = dict(
            albedo=np.clip(rub_rgb, 0, 1),
            normal=height_to_normal(np.clip(0.5 + tread + 0.14 * nr, 0, 1), 2.0),
            orm=rub_orm,
        )

        # 9. Ancient Carved Sith Basalt-Obsidian Stone (Malachor V Trayus Obelisks / Dxun Sith Casket)
        ns = fbm(S, S, 131, 5)
        ns2 = fbm(S, S, 139, 4)
        # Carved angular Sith geometric fretwork channels
        ch_y = (np.abs((yy * 4.0) % 1.0 - 0.5) > 0.465).astype(np.float32)
        chev = (np.abs(((xx * 3.0 + np.abs(yy * 4.0 - 2.0)) % 1.0) - 0.5) < 0.045).astype(np.float32) * ((yy > 0.25) & (yy < 0.75)).astype(np.float32)
        carve = np.maximum(ch_y, chev)
        dust = np.clip((ns2 - 0.46) * 2.2, 0.0, 1.0) * 0.45 + carve * 0.40
        h_sith = np.clip(0.55 + 0.18 * ns + 0.08 * ns2 - 0.42 * carve, 0.0, 1.0)
        sith_rgb = np.stack([
            0.12 + 0.08 * ns + 0.14 * dust - 0.05 * carve,
            0.125 + 0.08 * ns + 0.12 * dust - 0.05 * carve,
            0.135 + 0.085 * ns + 0.10 * dust - 0.04 * carve,
        ], axis=-1)
        sith_orm = np.stack([
            np.clip(0.92 - 0.52 * carve - 0.16 * (1.0 - ns), 0.28, 1.0),
            np.clip(0.64 + 0.24 * dust + 0.12 * (1.0 - ns), 0.40, 0.94),
            np.clip(0.10 * (1.0 - dust), 0.0, 0.18),
        ], axis=-1)
        self._specs["sith_obsidian"] = dict(albedo=np.clip(sith_rgb, 0, 1), normal=height_to_normal(h_sith, 3.2), orm=sith_orm)

        # 10. Ancient Korriban / Dxun Terracotta & Red-Sandstone Pottery (Tomb Urns & Amphoras)
        npot = fbm(S, S, 151, 5)
        lathe_g = np.sin(yy * math.tau * 26.0) * 0.08 + np.sin(yy * math.tau * 5.0) * 0.12
        band_p = ((np.abs(yy - 0.30) < 0.03) | (np.abs(yy - 0.68) < 0.035)).astype(np.float32)
        h_pot = np.clip(0.52 + lathe_g + 0.14 * npot + 0.22 * band_p, 0.0, 1.0)
        patina = np.clip((1.0 - npot) * 0.7, 0.0, 1.0)
        pot_rgb = np.stack([
            0.46 + 0.12 * npot - 0.14 * patina + 0.08 * band_p,
            0.26 + 0.08 * npot - 0.09 * patina + 0.06 * band_p,
            0.17 + 0.06 * npot - 0.06 * patina + 0.02 * band_p,
        ], axis=-1)
        pot_orm = np.stack([
            np.clip(0.90 - 0.22 * patina, 0.45, 1.0),
            np.clip(0.72 + 0.18 * patina - 0.08 * band_p, 0.50, 0.95),
            np.full((S, S), 0.04, dtype=np.float32),
        ], axis=-1)
        self._specs["tomb_stoneware"] = dict(albedo=np.clip(pot_rgb, 0, 1), normal=height_to_normal(h_pot, 2.8), orm=pot_orm)

        # 11. Restrained Deep Sith Inscription Glow (Warm Molten-Amber / Dark-Crimson, bloom-safe <= 0.72!)
        s_em = np.broadcast_to(np.array([0.85, 0.22, 0.07], dtype=np.float32), (32, 32, 3)).copy()
        self._specs["sith_rune_glow"] = dict(
            albedo=s_em, emissive=s_em, emissive_strength=0.70, metallic=0.10, roughness=0.35,
            extras={"pulse_hz": 0.45, "emissive_boost": 1.0},
        )

        # 12. Authentic 3951 BBY Old Republic Tactical Console Screen (Canon Aurebesh + Schematic + CRT Scanlines)
        # Note: row 0 (top of PNG) has v_up = 1.0, row S-1 (bottom of PNG) has v_up = 0.0 — matching render_aurebesh_text!
        v_up = 1.0 - yy
        scan = 0.88 + 0.12 * np.sin(v_up * math.tau * 128.0)
        vig = np.clip(1.0 - 0.45 * ((xx - 0.5) ** 2 + (v_up - 0.5) ** 2) * 3.2, 0.45, 1.0)
        bdr = ((xx < 0.035) | (xx > 0.965) | (v_up < 0.05) | (v_up > 0.95)).astype(np.float32)
        hdr = ((v_up > 0.80) & (v_up < 0.92) & (xx > 0.05) & (xx < 0.95)).astype(np.float32)
        hdr_txt = render_aurebesh_text(S, S, "REP SYS 3951", 0.08, 0.72, 0.82, 0.90, stroke=0.0065)
        sub_txt = render_aurebesh_text(S, S, "CORE OK", 0.08, 0.50, 0.64, 0.72, stroke=0.006)
        sub_txt2 = render_aurebesh_text(S, S, "NAV LINK", 0.08, 0.52, 0.48, 0.56, stroke=0.006)
        sub_txt3 = render_aurebesh_text(S, S, "SEC LOCK", 0.08, 0.52, 0.32, 0.40, stroke=0.006)
        bars = (
            ((v_up > 0.14) & (v_up < 0.24) & (xx > 0.08) & (xx < 0.54))
            & (((xx * 24.0) % 1.0) < 0.68)
        ).astype(np.float32)
        # Tactical circular Star Wars target/sector radar on right side
        rc = np.sqrt((xx - 0.76) ** 2 + (v_up - 0.46) ** 2)
        radar = (
            (np.abs(rc - 0.175) < 0.010)
            | (np.abs(rc - 0.115) < 0.007)
            | (np.abs(rc - 0.055) < 0.006)
            | ((rc < 0.185) & ((np.abs(xx - 0.76) < 0.005) | (np.abs(v_up - 0.46) < 0.005)))
        ).astype(np.float32)
        blip = np.clip(1.0 - np.sqrt((xx - 0.82) ** 2 + (v_up - 0.53) ** 2) / 0.022, 0.0, 1.0)
        glyphs = np.clip(sub_txt + sub_txt2 + sub_txt3, 0.0, 1.0)
        scr_c = np.stack([
            0.03 + 0.10 * bdr + 0.78 * hdr * (1.0 - 0.78 * hdr_txt) + 0.16 * glyphs + 0.22 * radar + 0.92 * blip + 0.68 * bars,
            0.09 + 0.46 * bdr + 0.56 * hdr * (1.0 - 0.78 * hdr_txt) + 0.82 * glyphs + 0.84 * radar + 0.55 * blip + 0.58 * bars,
            0.14 + 0.56 * bdr + 0.16 * hdr * (1.0 - 0.78 * hdr_txt) + 0.90 * glyphs + 0.92 * radar + 0.14 * blip + 0.22 * bars,
        ], axis=-1) * (scan * vig)[:, :, None]
        scr_c = np.clip(scr_c, 0.0, 1.0)
        self._specs["comp_screen"] = dict(
            albedo=scr_c, emissive=scr_c, emissive_strength=0.72, metallic=0.05, roughness=0.14, double_sided=True,
        )

        # 13. Subspace Comm / Info Terminal Screen (Warm Amber-Gold & Cyan Aurebesh Directory)
        c_hdr = ((v_up > 0.78) & (v_up < 0.92) & (xx > 0.05) & (xx < 0.95)).astype(np.float32)
        c_t0 = render_aurebesh_text(S, S, "HOLONET COM", 0.08, 0.88, 0.80, 0.90, stroke=0.0065)
        c_t1 = render_aurebesh_text(S, S, "SECTOR MAP", 0.08, 0.78, 0.58, 0.68, stroke=0.006)
        c_t2 = render_aurebesh_text(S, S, "TRANS LOG", 0.08, 0.74, 0.40, 0.50, stroke=0.006)
        wave_y = 0.22 + 0.08 * np.sin(xx * math.tau * 5.0) * np.sin(xx * math.pi)
        wave = np.clip(1.0 - np.abs(v_up - wave_y) / 0.014, 0.0, 1.0) * ((xx > 0.08) & (xx < 0.92)).astype(np.float32)
        c_gl = np.clip(c_t1 + c_t2, 0.0, 1.0)
        comm_rgb = np.stack([
            0.04 + 0.18 * bdr + 0.22 * c_hdr * (1.0 - 0.75 * c_t0) + 0.88 * c_gl + 0.30 * wave,
            0.08 + 0.54 * bdr + 0.68 * c_hdr * (1.0 - 0.75 * c_t0) + 0.66 * c_gl + 0.88 * wave,
            0.12 + 0.62 * bdr + 0.78 * c_hdr * (1.0 - 0.75 * c_t0) + 0.24 * c_gl + 0.92 * wave,
        ], axis=-1) * (scan * vig)[:, :, None]
        comm_rgb = np.clip(comm_rgb, 0.0, 1.0)
        self._specs["comm_screen"] = dict(
            albedo=comm_rgb, emissive=comm_rgb, emissive_strength=0.72, metallic=0.05, roughness=0.14, double_sided=True,
        )

        # 14. Clinical Translucent Manaan Kolto Fluid Core (`BLEND`, submerged hardware visible!) & Glass
        bub_a = fbm(S2, S2, 173, 4)
        bub_b = fbm(S2, S2, 181, 5)
        bubbles = np.clip((bub_a * 0.6 + bub_b * 0.4 - 0.56) * 5.4, 0.0, 1.0)
        depth_g = 0.58 + 0.42 * np.sin(y2 * math.pi)
        k_rgb = np.stack([
            0.05 + 0.42 * bubbles,
            (0.64 + 0.30 * bubbles) * depth_g,
            (0.80 + 0.18 * bubbles) * depth_g,
        ], axis=-1)
        k_alpha = np.clip(0.50 + 0.38 * bubbles, 0.46, 0.90)[:, :, None].astype(np.float32)
        self._specs["kolto_core"] = dict(
            albedo=np.concatenate([np.clip(k_rgb, 0, 1), k_alpha], axis=-1),
            emissive_same_as_albedo=True, emissive_strength=0.70,
            metallic=0.0, roughness=0.14, alpha_mode="BLEND", double_sided=True,
            extras={"uv_scroll": [0.0, 0.04], "pulse_hz": 0.35, "emissive_boost": 1.0},
        )
        g_rgb = np.broadcast_to(np.array([0.52, 0.88, 0.94], dtype=np.float32), (64, 64, 3)).copy()
        g_alpha = np.full((64, 64, 1), 0.18, dtype=np.float32)
        self._specs["kolto_glass"] = dict(
            albedo=np.concatenate([g_rgb, g_alpha], axis=-1),
            emissive_same_as_albedo=True, emissive_strength=0.22, metallic=0.05, roughness=0.06,
            alpha_mode="BLEND", double_sided=True,
        )

        # 15. Compact 32x32 Indicator LEDs & Procedural Frothy Ale Liquid (Bloom-Safe <= 0.72)
        for k, rgb, st in [
            ("led_cyan", (0.24, 0.84, 0.90), 0.72),
            ("led_amber", (0.94, 0.66, 0.18), 0.72),
            ("led_crimson", (0.86, 0.20, 0.14), 0.72),
            ("led_emerald", (0.22, 0.82, 0.46), 0.72),
        ]:
            arr = np.broadcast_to(np.array(rgb, dtype=np.float32), (32, 32, 3)).copy()
            self._specs[k] = dict(albedo=arr, emissive=arr, emissive_strength=st, metallic=0.05, roughness=0.20)

        Sa = 128
        ya, xa = np.mgrid[0:Sa, 0:Sa].astype(np.float32) / Sa
        na = fbm(Sa, Sa, 193, 4)
        rad_a = np.sqrt((xa - 0.5) ** 2 + (ya - 0.5) ** 2)
        foam = np.clip((rad_a - 0.26) * 2.8 + (na - 0.48) * 1.6, 0.0, 1.0)
        ale_rgb = np.stack([
            np.clip(0.68 + 0.10 * na + 0.18 * foam, 0.0, 0.92),
            np.clip(0.40 + 0.08 * na + 0.34 * foam, 0.0, 0.86),
            np.clip(0.10 + 0.04 * na + 0.48 * foam, 0.0, 0.74),
        ], axis=-1).astype(np.float32)
        ale_orm = np.stack([
            np.clip(0.88 + 0.10 * na, 0.70, 1.0),
            np.clip(0.12 + 0.38 * foam + 0.08 * na, 0.10, 0.62),
            np.full((Sa, Sa), 0.02, dtype=np.float32),
        ], axis=-1).astype(np.float32)
        self._specs["cantina_ale"] = dict(
            albedo=ale_rgb,
            normal=height_to_normal(np.clip(0.45 + 0.35 * foam + 0.20 * na, 0.0, 1.0), 2.2),
            orm=ale_orm,
        )

        # 16. Clean Republic Med-Bay Ceramic-Alloy Casing (384px — matches sleek pr_env_comp_pnl polish!)
        mc_stripe = ((y3 > 0.74) & (y3 < 0.79)).astype(np.float32) * (1.0 - seams3)
        mc_chip = np.clip(edge3 * 0.75 * (1.0 - seams3), 0.0, 1.0)
        mc_r = (0.72 + 0.06 * br3 - 0.12 * seams3 - 0.05 * oil3) * (1.0 - mc_chip) + 0.56 * mc_chip - 0.42 * mc_stripe
        mc_g = (0.76 + 0.06 * br3 - 0.11 * seams3 - 0.04 * oil3) * (1.0 - mc_chip) + 0.60 * mc_chip - 0.06 * mc_stripe
        mc_b = (0.80 + 0.06 * br3 - 0.10 * seams3 - 0.04 * oil3) * (1.0 - mc_chip) + 0.64 * mc_chip + 0.02 * mc_stripe
        mc_orm = np.stack([
            np.clip(0.96 - 0.40 * seams3 - 0.08 * oil3, 0.42, 1.0),
            np.clip(0.32 + 0.14 * (1.0 - br3) + 0.16 * seams3, 0.18, 0.78),
            np.clip(0.18 + 0.55 * mc_chip, 0.08, 0.85),
        ], axis=-1)
        self._specs["med_ceramic"] = dict(
            albedo=np.clip(np.stack([mc_r, mc_g, mc_b], axis=-1), 0, 1),
            normal=height_to_normal(h3, 2.2),
            orm=mc_orm,
        )

        # 17. Cool Clinical Cyan/Emerald Republic Medical & Bio-Lab Screen (512px POT, shared albedo+emissive!)
        S4 = 512
        y4, x4 = np.mgrid[0:S4, 0:S4].astype(np.float32) / S4
        v4 = 1.0 - y4
        sc4 = 0.88 + 0.12 * np.sin(v4 * math.tau * 96.0)
        vg4 = np.clip(1.0 - 0.42 * ((x4 - 0.5) ** 2 + (v4 - 0.5) ** 2) * 3.0, 0.48, 1.0)
        bd4 = ((x4 < 0.035) | (x4 > 0.965) | (v4 < 0.05) | (v4 > 0.95)).astype(np.float32)
        lhdr = ((v4 > 0.80) & (v4 < 0.92) & (x4 > 0.05) & (x4 < 0.95)).astype(np.float32)
        lt0 = render_aurebesh_text(S4, S4, "MED LAB 3951", 0.08, 0.86, 0.82, 0.90, stroke=0.0075)
        lt1 = render_aurebesh_text(S4, S4, "KOLTO SYN", 0.08, 0.56, 0.64, 0.72, stroke=0.0068)
        lt2 = render_aurebesh_text(S4, S4, "BIO PURE", 0.08, 0.52, 0.48, 0.56, stroke=0.0068)
        # Dual braided bio-helix waveform + molecular ring readout on right
        hw1 = 0.24 + 0.07 * np.sin(x4 * math.tau * 3.5)
        hw2 = 0.24 - 0.07 * np.sin(x4 * math.tau * 3.5)
        helix = np.clip(
            np.clip(1.0 - np.abs(v4 - hw1) / 0.015, 0.0, 1.0)
            + np.clip(1.0 - np.abs(v4 - hw2) / 0.015, 0.0, 1.0),
            0.0, 1.0,
        ) * ((x4 > 0.07) & (x4 < 0.56)).astype(np.float32)
        mr = np.sqrt((x4 - 0.77) ** 2 + (v4 - 0.44) ** 2)
        mring = ((np.abs(mr - 0.16) < 0.012) | (np.abs(mr - 0.09) < 0.009) | (mr < 0.032)).astype(np.float32)
        lgl = np.clip(lt1 + lt2, 0.0, 1.0)
        lab_rgb = np.stack([
            0.02 + 0.06 * bd4 + 0.10 * lhdr * (1.0 - 0.78 * lt0) + 0.14 * lgl + 0.18 * helix + 0.12 * mring,
            0.11 + 0.64 * bd4 + 0.78 * lhdr * (1.0 - 0.78 * lt0) + 0.88 * lgl + 0.92 * helix + 0.86 * mring,
            0.14 + 0.70 * bd4 + 0.82 * lhdr * (1.0 - 0.78 * lt0) + 0.72 * lgl + 0.56 * helix + 0.90 * mring,
        ], axis=-1) * (sc4 * vg4)[:, :, None]
        lab_rgb = np.clip(lab_rgb, 0.0, 1.0)
        self._specs["lab_screen"] = dict(
            albedo=lab_rgb, emissive_same_as_albedo=True, emissive_strength=0.72,
            metallic=0.04, roughness=0.14, double_sided=True,
        )

        # 18. Warm Armorer Amber Weapon Calibration Schematic Screen (384px, shared albedo+emissive!)
        wt0 = render_aurebesh_text(S4, S4, "ARMORY 3951", 0.08, 0.86, 0.82, 0.90, stroke=0.0075)
        wt1 = render_aurebesh_text(S4, S4, "MOD CALIB", 0.08, 0.56, 0.64, 0.72, stroke=0.0068)
        wt2 = render_aurebesh_text(S4, S4, "CELL LOAD", 0.08, 0.56, 0.48, 0.56, stroke=0.0068)
        wbars = (
            ((v4 > 0.14) & (v4 < 0.28) & (x4 > 0.08) & (x4 < 0.56))
            & (((x4 * 20.0) % 1.0) < 0.66)
        ).astype(np.float32)
        wr = np.sqrt((x4 - 0.76) ** 2 + (v4 - 0.44) ** 2)
        wdiag = (
            (np.abs(wr - 0.165) < 0.011)
            | ((x4 > 0.62) & (x4 < 0.90) & (np.abs(v4 - 0.44) < 0.022))
            | ((x4 > 0.71) & (x4 < 0.81) & (np.abs(v4 - 0.44) < 0.055))
            | ((wr < 0.18) & (np.abs(x4 - 0.76) < 0.006))
        ).astype(np.float32)
        wgl = np.clip(wt1 + wt2, 0.0, 1.0)
        wb_rgb = np.stack([
            0.12 + 0.76 * bd4 + 0.90 * lhdr * (1.0 - 0.78 * wt0) + 0.95 * wgl + 0.94 * wdiag + 0.88 * wbars,
            0.07 + 0.46 * bd4 + 0.58 * lhdr * (1.0 - 0.78 * wt0) + 0.68 * wgl + 0.62 * wdiag + 0.54 * wbars,
            0.02 + 0.10 * bd4 + 0.12 * lhdr * (1.0 - 0.78 * wt0) + 0.18 * wgl + 0.14 * wdiag + 0.12 * wbars,
        ], axis=-1) * (sc4 * vg4)[:, :, None]
        wb_rgb = np.clip(wb_rgb, 0.0, 1.0)
        self._specs["wb_screen"] = dict(
            albedo=wb_rgb, emissive_same_as_albedo=True, emissive_strength=0.72,
            metallic=0.05, roughness=0.14, double_sided=True,
        )


# ---------------------------------------------------------------------------
# Manifold Precision BMesh Primitives (Guaranteed Outward Normals)
# ---------------------------------------------------------------------------

def clear_scene() -> None:
    bpy.ops.wm.read_factory_settings(use_empty=True)


def ensure_positive_uvs(bm: bmesh.types.BMesh) -> None:
    """Flips U on any face whose 2D UV winding area is negative so `meshscope --uv-check` sees 0 inverted UVs."""
    uv_layer = bm.loops.layers.uv.active
    if uv_layer is None:
        return
    for face in bm.faces:
        loops = list(face.loops)
        if len(loops) < 3:
            continue
        u0, v0 = loops[0][uv_layer].uv
        area2 = 0.0
        for i in range(1, len(loops) - 1):
            u1, v1 = loops[i][uv_layer].uv
            u2, v2 = loops[i + 1][uv_layer].uv
            area2 += (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0)
        if area2 < -1e-13:
            for loop in loops:
                u, v = loop[uv_layer].uv
                loop[uv_layer].uv = (-u, v)


def auto_box_uv(bm: bmesh.types.BMesh, scale: float = 0.65) -> None:
    uv_layer = bm.loops.layers.uv.verify()
    for face in bm.faces:
        n = face.normal
        ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
        for loop in face.loops:
            co = loop.vert.co
            if az >= ax and az >= ay:
                u, v = co.x * scale, co.y * scale
            elif ax >= ay:
                u, v = co.y * scale, co.z * scale
            else:
                u, v = co.x * scale, co.z * scale
            loop[uv_layer].uv = (u, v)
    ensure_positive_uvs(bm)


def add_curved_shell_arc(
    bm: bmesh.types.BMesh,
    r_in: float,
    r_out: float,
    z_bot: float,
    z_top: float,
    ang_start: float,
    ang_end: float,
    segs: int = 24,
    uv_scale: float = 0.85,
) -> None:
    """100% closed watertight 2-manifold curved cylindrical shell sector spanning [r_in, r_out],
    [z_bot, z_top], and [ang_start, ang_end] (radians, ang_end > ang_start) around local Z centerline.
    Guaranteed outward normals and positive-area UVs (0 red backfaces, 0 inverted UV triangles).
    """
    assert r_out > r_in > 0.0 and z_top > z_bot and ang_end > ang_start and segs >= 2
    sub = bmesh.new()
    ob, ot, it, ib = [], [], [], []
    for i in range(segs + 1):
        t = i / segs
        a = ang_start + t * (ang_end - ang_start)
        ca, sa = math.cos(a), math.sin(a)
        ob.append(sub.verts.new(Vector((r_out * ca, r_out * sa, z_bot))))
        ot.append(sub.verts.new(Vector((r_out * ca, r_out * sa, z_top))))
        it.append(sub.verts.new(Vector((r_in * ca, r_in * sa, z_top))))
        ib.append(sub.verts.new(Vector((r_in * ca, r_in * sa, z_bot))))

    for i in range(segs):
        sub.faces.new([ob[i], ob[i + 1], ot[i + 1], ot[i]])  # outer wall (+radial)
        sub.faces.new([ot[i], ot[i + 1], it[i + 1], it[i]])  # top annular rim (+Z)
        sub.faces.new([it[i], it[i + 1], ib[i + 1], ib[i]])  # inner wall (-radial)
        sub.faces.new([ib[i], ib[i + 1], ob[i + 1], ob[i]])  # bottom annular rim (-Z)
    # Radial vertical end-caps closing the sector cleanly
    sub.faces.new([ob[0], ot[0], it[0], ib[0]])
    sub.faces.new([ib[segs], it[segs], ot[segs], ob[segs]])

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    uv_layer = sub.loops.layers.uv.verify()
    arc_len = (ang_end - ang_start) * r_out
    for face in sub.faces:
        n = face.normal
        # Cylindrical mapping for curved vertical walls, planar for caps
        if abs(n.z) < 0.5:
            # Check whether radial wall or flat radial end-cap
            c = face.calc_center_median()
            rad_dir = Vector((c.x, c.y, 0.0))
            if rad_dir.length > 1e-5 and abs(n.dot(rad_dir.normalized())) > 0.5:
                for loop in face.loops:
                    co = loop.vert.co
                    ang = math.atan2(co.y, co.x)
                    # Unwrap smoothly near ang_start..ang_end
                    while ang < ang_start - 0.5:
                        ang += math.tau
                    while ang > ang_end + 0.5:
                        ang -= math.tau
                    u = ((ang - ang_start) / max(ang_end - ang_start, 1e-4)) * arc_len * uv_scale
                    v = (co.z - z_bot) * uv_scale
                    loop[uv_layer].uv = (u, v)
            else:
                for loop in face.loops:
                    co = loop.vert.co
                    r = math.hypot(co.x, co.y)
                    loop[uv_layer].uv = (r * uv_scale, (co.z - z_bot) * uv_scale)
        else:
            for loop in face.loops:
                co = loop.vert.co
                loop[uv_layer].uv = (co.x * uv_scale, co.y * uv_scale)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub)


def _merge_sub(parent: bmesh.types.BMesh, sub: bmesh.types.BMesh, recalc: bool = True) -> None:
    if len(sub.faces) == 0:
        sub.free()
        return
    if recalc and len(sub.faces) > 2:
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    tmp = bpy.data.meshes.new("_tmp_sub")
    sub.to_mesh(tmp)
    sub.free()
    parent.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def make_mesh_obj(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    smooth: bool = False,
    recalc: bool = True,
) -> bpy.types.Object | None:
    if len(bm.verts) == 0 or len(bm.faces) == 0:
        bm.free()
        return None
    if recalc and len(bm.faces) > 2:
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    ensure_positive_uvs(bm)
    for f in bm.faces:
        f.smooth = smooth
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    obj.data.materials.append(mat)
    return obj


def add_beveled_box(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    size: tuple[float, float, float],
    bevel: float = 0.015,
    segs: int = 2,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 0.65,
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_cube(sub, size=1.0)
    bmesh.ops.scale(sub, vec=Vector(size), verts=sub.verts)
    eff_bevel = min(bevel, min(size) * 0.30)
    if eff_bevel > 0.0006:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=eff_bevel, segments=segs, affect="EDGES")
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_cushion_box(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    size: tuple[float, float, float],
    bevel: float = 0.018,
    segs: int = 3,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 0.85,
) -> None:
    """Upholstered leather pad with coplanar holding-edge inset loops so smooth shading
    rolls cleanly around rounded cushion edges with ZERO diagonal ballooning across flat faces."""
    sub = bmesh.new()
    bmesh.ops.create_cube(sub, size=1.0)
    bmesh.ops.scale(sub, vec=Vector(size), verts=sub.verts)
    eff_bevel = min(bevel, min(size) * 0.28)
    if eff_bevel > 0.0006:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=eff_bevel, segments=segs, affect="EDGES")
    # Inset the 6 flat axis-aligned faces (before outer rotation) to lock flat face normals cleanly
    sub.faces.ensure_lookup_table()
    flat_faces = [
        f for f in sub.faces
        if max(abs(f.normal.x), abs(f.normal.y), abs(f.normal.z)) > 0.995
        and f.calc_area() > 0.0015
    ]
    if flat_faces:
        inset_t = min(eff_bevel * 0.65, min(size) * 0.14, 0.014)
        if inset_t > 0.001:
            bmesh.ops.inset_individual(sub, faces=flat_faces, thickness=inset_t, depth=0.0)
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_tapered_box(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    bot_xy: tuple[float, float],
    top_xy: tuple[float, float],
    height: float,
    bevel: float = 0.012,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 0.65,
    top_offset_xy: tuple[float, float] = (0.0, 0.0),
) -> None:
    """Trapezoidal / chamfered prism along local Z in [-height/2, +height/2]."""
    sub = bmesh.new()
    bx, by = bot_xy[0] * 0.5, bot_xy[1] * 0.5
    tx, ty = top_xy[0] * 0.5, top_xy[1] * 0.5
    ox, oy = top_offset_xy
    hz = height * 0.5
    v0 = sub.verts.new(Vector((-bx, -by, -hz)))
    v1 = sub.verts.new(Vector((+bx, -by, -hz)))
    v2 = sub.verts.new(Vector((+bx, +by, -hz)))
    v3 = sub.verts.new(Vector((-bx, +by, -hz)))
    v4 = sub.verts.new(Vector((-tx + ox, -ty + oy, +hz)))
    v5 = sub.verts.new(Vector((+tx + ox, -ty + oy, +hz)))
    v6 = sub.verts.new(Vector((+tx + ox, +ty + oy, +hz)))
    v7 = sub.verts.new(Vector((-tx + ox, +ty + oy, +hz)))
    sub.faces.new([v3, v2, v1, v0])
    sub.faces.new([v4, v5, v6, v7])
    sub.faces.new([v0, v1, v5, v4])
    sub.faces.new([v1, v2, v6, v5])
    sub.faces.new([v2, v3, v7, v6])
    sub.faces.new([v3, v0, v4, v7])
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    min_dim = min(bot_xy[0], bot_xy[1], top_xy[0], top_xy[1], height)
    eff_b = min(bevel, min_dim * 0.25)
    if eff_b > 0.0006:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=eff_b, segments=2, affect="EDGES")
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_octa_prism(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    size_xy: tuple[float, float],
    height: float,
    chamfer: float = 0.22,
    bevel: float = 0.012,
    top_scale: float = 1.0,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 0.65,
) -> None:
    """Star Wars chamfered-corner octagonal hull (for metalbox, lockers, pedestals, cabins)."""
    sub = bmesh.new()
    hx, hy = size_xy[0] * 0.5, size_xy[1] * 0.5
    c = min(hx, hy) * chamfer
    hz = height * 0.5
    pts2d = [
        (-hx + c, -hy), (hx - c, -hy),
        (hx, -hy + c), (hx, hy - c),
        (hx - c, hy), (-hx + c, hy),
        (-hx, hy - c), (-hx, -hy + c),
    ]
    bot = [sub.verts.new(Vector((x, y, -hz))) for x, y in pts2d]
    top = [sub.verts.new(Vector((x * top_scale, y * top_scale, +hz))) for x, y in pts2d]
    sub.faces.new(list(reversed(bot)))
    sub.faces.new(top)
    n = len(pts2d)
    for i in range(n):
        ni = (i + 1) % n
        sub.faces.new([bot[i], bot[ni], top[ni], top[i]])
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    eff_b = min(bevel, min(c, height) * 0.25)
    if eff_b > 0.0006:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=eff_b, segments=2, affect="EDGES")
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_hollow_prism(
    bm_outer: bmesh.types.BMesh,
    bm_inner: bmesh.types.BMesh | None,
    center: tuple[float, float, float],
    outer_pts_bot: list[tuple[float, float]],
    outer_pts_top: list[tuple[float, float]],
    inner_pts: list[tuple[float, float]],
    height: float,
    floor_thick: float = 0.05,
    bevel: float = 0.010,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 0.75,
    open_bottom: bool = False,
) -> None:
    """100% closed watertight 2-manifold hollow open-top container shell along local Z in [-h/2, +h/2].
    Opening faces local +Z; rotate via `rot_xyz` (e.g. (0, -pi/2, 0)) for front-opening (-X) cabinets!
    When `open_bottom=True`, creates an open-center hollow frame/collar/gasket ring with ZERO floor cap!
    Optionally lines the recessed interior floor + walls with a thin separate manifold liner in `bm_inner`.
    """
    n = len(outer_pts_bot)
    assert len(outer_pts_top) == n and len(inner_pts) == n and n >= 3
    sub = bmesh.new()
    hz = height * 0.5
    z_bot = -hz
    z_top = +hz
    z_flr = z_bot if open_bottom else min(z_bot + floor_thick, z_top - 0.015)

    r_ob = [sub.verts.new(Vector((x, y, z_bot))) for x, y in outer_pts_bot]
    r_ot = [sub.verts.new(Vector((x, y, z_top))) for x, y in outer_pts_top]
    r_it = [sub.verts.new(Vector((x, y, z_top))) for x, y in inner_pts]
    r_ib = [sub.verts.new(Vector((x, y, z_flr))) for x, y in inner_pts]

    if not open_bottom:
        # Bottom exterior cap (-Z) and interior cavity floor (+Z)
        sub.faces.new(list(reversed(r_ob)))
        sub.faces.new(r_ib)
    for i in range(n):
        ni = (i + 1) % n
        # Outer wall
        sub.faces.new([r_ob[i], r_ob[ni], r_ot[ni], r_ot[i]])
        # Top rim lip
        sub.faces.new([r_ot[i], r_ot[ni], r_it[ni], r_it[i]])
        # Inner cavity wall (facing inward into the hollow cavity)
        sub.faces.new([r_it[i], r_it[ni], r_ib[ni], r_ib[i]])
        if open_bottom:
            # Bottom rim lip (closing the ring cleanly with an open center hole!)
            sub.faces.new([r_ib[i], r_ib[ni], r_ob[ni], r_ob[i]])

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    if bevel > 0.0006:
        # Bevel ONLY outer vertical/bottom/top edges so inner cavity stays crisp and never self-intersects
        outer_set = set(r_ob) | set(r_ot)
        outer_edges = [e for e in sub.edges if e.verts[0] in outer_set and e.verts[1] in outer_set]
        if outer_edges:
            bmesh.ops.bevel(sub, geom=outer_edges, offset=bevel, segments=2, affect="EDGES")

    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm_outer, sub)

    # Optional separate dark recessed interior tray liner (sits cleanly 2mm inside the cavity floor & walls)
    if bm_inner is not None and not open_bottom:
        in_sub = bmesh.new()
        cx = sum(p[0] for p in inner_pts) / n
        cy = sum(p[1] for p in inner_pts) / n
        def _shrink(pts: list[tuple[float, float]], scale: float) -> list[tuple[float, float]]:
            return [(cx + (x - cx) * scale, cy + (y - cy) * scale) for x, y in pts]
        p_out = _shrink(inner_pts, 0.992)
        p_in = _shrink(inner_pts, 0.960)
        z0 = z_flr + 0.002
        z1 = z_top - 0.006
        if z1 > z0 + 0.01:
            l_ob = [in_sub.verts.new(Vector((x, y, z0))) for x, y in p_out]
            l_ot = [in_sub.verts.new(Vector((x, y, z1))) for x, y in p_out]
            l_it = [in_sub.verts.new(Vector((x, y, z1))) for x, y in p_in]
            l_ib = [in_sub.verts.new(Vector((x, y, z0 + 0.010))) for x, y in p_in]
            in_sub.faces.new(list(reversed(l_ob)))
            in_sub.faces.new(l_ib)
            for i in range(n):
                ni = (i + 1) % n
                in_sub.faces.new([l_ob[i], l_ob[ni], l_ot[ni], l_ot[i]])
                in_sub.faces.new([l_ot[i], l_ot[ni], l_it[ni], l_it[i]])
                in_sub.faces.new([l_it[i], l_it[ni], l_ib[ni], l_ib[i]])
            bmesh.ops.recalc_face_normals(in_sub, faces=in_sub.faces)
            bmesh.ops.transform(in_sub, matrix=m, verts=in_sub.verts)
            auto_box_uv(in_sub, scale=uv_scale)
            _merge_sub(bm_inner, in_sub)
        else:
            in_sub.free()


def rect_pts_2d(w: float, d: float) -> list[tuple[float, float]]:
    hx, hy = w * 0.5, d * 0.5
    return [(-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)]


def octa_pts_2d(w: float, d: float, chamfer: float = 0.58) -> list[tuple[float, float]]:
    hx, hy = w * 0.5, d * 0.5
    c = min(hx, hy) * chamfer
    return [
        (-hx + c, -hy), (hx - c, -hy),
        (hx, -hy + c), (hx, hy - c),
        (hx - c, hy), (-hx + c, hy),
        (-hx, hy - c), (-hx, -hy + c),
    ]


def add_hollow_box(
    bm_outer: bmesh.types.BMesh,
    bm_inner: bmesh.types.BMesh | None,
    center: tuple[float, float, float],
    size: tuple[float, float, float],
    wall: float = 0.036,
    floor_thick: float = 0.045,
    bevel: float = 0.012,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 0.75,
    open_bottom: bool = False,
) -> None:
    """Manifold hollow open-top rectangular container shell (or open-center frame when open_bottom=True)."""
    sx, sy, sz = size
    out_p = rect_pts_2d(sx, sy)
    in_p = rect_pts_2d(max(sx - 2.0 * wall, 0.04), max(sy - 2.0 * wall, 0.04))
    add_hollow_prism(
        bm_outer, bm_inner, center, out_p, out_p, in_p, sz,
        floor_thick=floor_thick, bevel=min(bevel, wall * 0.35),
        rot_xyz=rot_xyz, uv_scale=uv_scale, open_bottom=open_bottom,
    )


def add_hollow_octa(
    bm_outer: bmesh.types.BMesh,
    bm_inner: bmesh.types.BMesh | None,
    center: tuple[float, float, float],
    size_xy: tuple[float, float],
    height: float,
    chamfer: float = 0.58,
    wall: float = 0.075,
    floor_thick: float = 0.08,
    bevel: float = 0.014,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 0.85,
    open_bottom: bool = False,
) -> None:
    """Manifold hollow open-top chamfered octagonal vault shell (or open-center ring when open_bottom=True)."""
    sx, sy = size_xy
    out_p = octa_pts_2d(sx, sy, chamfer=chamfer)
    in_p = octa_pts_2d(max(sx - 2.0 * wall, 0.08), max(sy - 2.0 * wall, 0.08), chamfer=chamfer)
    add_hollow_prism(
        bm_outer, bm_inner, center, out_p, out_p, in_p, height,
        floor_thick=floor_thick, bevel=min(bevel, wall * 0.30),
        rot_xyz=rot_xyz, uv_scale=uv_scale, open_bottom=open_bottom,
    )


def make_hinged_lid_obj(
    name: str,
    parts: list[tuple[bmesh.types.BMesh, bpy.types.Material, bool]],
    pivot: tuple[float, float, float],
    hinge_axis: tuple[float, float, float] = (1.0, 0.0, 0.0),
    open_deg: float = 95.0,
    open_offset: tuple[float, float, float] | None = None,
) -> bpy.types.Object | None:
    """Combines multi-material lid/door BMesh parts (authored in world/prop coordinates) into a SINGLE
    glTF node named `name` (e.g. `pr_lid`) whose Blender origin sits at `pivot`, with identity rotation/scale,
    local vertices shifted by `-pivot`, and glTF node `extras` (`pr_lid`, `hinge_axis`, `open_deg`, `open_offset`).
    """
    combined = bmesh.new()
    mats: list[bpy.types.Material] = []
    piv = Vector(pivot)

    for sub, mat, smooth in parts:
        if len(sub.verts) == 0 or len(sub.faces) == 0:
            sub.free()
            continue
        if len(sub.faces) > 2:
            bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        bmesh.ops.triangulate(sub, faces=sub.faces)
        ensure_positive_uvs(sub)
        mat_idx = len(mats)
        mats.append(mat)
        for v in sub.verts:
            v.co -= piv
        tmp = bpy.data.meshes.new("_tmp_lid_part")
        sub.to_mesh(tmp)
        sub.free()
        prev_n = len(combined.faces)
        combined.from_mesh(tmp)
        bpy.data.meshes.remove(tmp)
        combined.faces.ensure_lookup_table()
        for fi in range(prev_n, len(combined.faces)):
            f = combined.faces[fi]
            f.smooth = smooth
            f.material_index = mat_idx

    if len(combined.verts) == 0 or len(combined.faces) == 0:
        combined.free()
        return None

    mesh = bpy.data.meshes.new(name)
    combined.to_mesh(mesh)
    combined.free()
    for mat in mats:
        mesh.materials.append(mat)

    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    obj.location = piv
    obj.rotation_euler = (0.0, 0.0, 0.0)
    obj.scale = (1.0, 1.0, 1.0)

    # Store contract node extras on Blender object AND propagate deterministically in glTF JSON patcher
    ax = Vector(hinge_axis)
    if ax.length > 1e-6:
        ax.normalize()
    else:
        ax = Vector((1.0, 0.0, 0.0))
    obj["pr_lid"] = True
    obj["hinge_axis"] = [round(float(ax.x), 6), round(float(ax.y), 6), round(float(ax.z), 6)]
    obj["open_deg"] = float(open_deg)
    if open_offset is not None and (abs(open_offset[0]) + abs(open_offset[1]) + abs(open_offset[2]) > 1e-5):
        obj["open_offset"] = [float(open_offset[0]), float(open_offset[1]), float(open_offset[2])]
    return obj


def add_cylinder(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    r1: float,
    r2: float,
    depth: float,
    segs: int = 24,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    cyl_uv: bool = False,
    uv_scale: float = 0.65,
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_cone(sub, cap_ends=True, cap_tris=True, segments=segs, radius1=r1, radius2=r2, depth=depth)
    if cyl_uv:
        uv_layer = sub.loops.layers.uv.verify()
        half_d = max(depth * 0.5, 1e-4)
        for face in sub.faces:
            if abs(face.normal.z) > 0.75:
                for loop in face.loops:
                    co = loop.vert.co
                    loop[uv_layer].uv = (co.x * uv_scale + 0.5, co.y * uv_scale + 0.5)
            else:
                us = [0.5 + math.atan2(lp.vert.co.y, lp.vert.co.x) / math.tau for lp in face.loops]
                if max(us) - min(us) > 0.5:
                    us = [u + 1.0 if u < 0.5 else u for u in us]
                for lp, u in zip(face.loops, us):
                    v = 0.5 + lp.vert.co.z / (2.0 * half_d)
                    lp[uv_layer].uv = (u, v)
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    if not cyl_uv:
        auto_box_uv(sub, scale=uv_scale)
    else:
        ensure_positive_uvs(sub)
    _merge_sub(bm, sub)


def add_lathe(
    bm: bmesh.types.BMesh,
    profile_rz: list[tuple[float, float]],
    segs: int = 28,
    center: tuple[float, float, float] = (0.0, 0.0, 0.0),
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    cap_bottom: bool = True,
    cap_top: bool = True,
    cyl_uv: bool = True,
    uv_scale: float = 0.8,
) -> None:
    """Revolves a clean (radius, z) profile into a closed manifold smooth lathe mesh."""
    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    z_min = min(z for _, z in profile_rz)
    z_max = max(z for _, z in profile_rz)
    z_span = max(z_max - z_min, 1e-4)

    rings: list[list[bmesh.types.BMVert]] = []
    for r, z in profile_rz:
        rr = max(r, 1e-4)
        ring = []
        for i in range(segs):
            a = (i / segs) * math.tau
            ring.append(sub.verts.new(Vector((rr * math.cos(a), rr * math.sin(a), z))))
        rings.append(ring)

    for k in range(len(rings) - 1):
        v0 = (profile_rz[k][1] - z_min) / z_span
        v1 = (profile_rz[k + 1][1] - z_min) / z_span
        for i in range(segs):
            ni = (i + 1) % segs
            f = sub.faces.new([rings[k][i], rings[k][ni], rings[k + 1][ni], rings[k + 1][i]])
            if cyl_uv:
                u0, u1 = i / segs, (i + 1) / segs
                for loop, uv in zip(f.loops, [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]):
                    loop[uv_layer].uv = uv

    if cap_bottom and profile_rz[0][0] > 1e-3:
        vc = sub.verts.new(Vector((0.0, 0.0, profile_rz[0][1])))
        for i in range(segs):
            ni = (i + 1) % segs
            f = sub.faces.new([rings[0][ni], rings[0][i], vc])
            if cyl_uv:
                for loop in f.loops:
                    co = loop.vert.co
                    loop[uv_layer].uv = (co.x * uv_scale + 0.5, co.y * uv_scale + 0.5)
    if cap_top and profile_rz[-1][0] > 1e-3:
        vc = sub.verts.new(Vector((0.0, 0.0, profile_rz[-1][1])))
        for i in range(segs):
            ni = (i + 1) % segs
            f = sub.faces.new([rings[-1][i], rings[-1][ni], vc])
            if cyl_uv:
                for loop in f.loops:
                    co = loop.vert.co
                    loop[uv_layer].uv = (co.x * uv_scale + 0.5, co.y * uv_scale + 0.5)

    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    if not cyl_uv:
        auto_box_uv(sub, scale=uv_scale)
    else:
        ensure_positive_uvs(sub)
    _merge_sub(bm, sub)


def add_torus_ring(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    major_r: float,
    minor_r: float,
    major_segs: int = 28,
    minor_segs: int = 10,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
) -> None:
    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    rings = []
    for i in range(major_segs):
        a = (i / major_segs) * math.tau
        ca, sa = math.cos(a), math.sin(a)
        ring = []
        for j in range(minor_segs):
            b = (j / minor_segs) * math.tau
            r = major_r + minor_r * math.cos(b)
            z = minor_r * math.sin(b)
            ring.append(sub.verts.new(Vector((r * ca, r * sa, z))))
        rings.append(ring)
    for i in range(major_segs):
        ni = (i + 1) % major_segs
        for j in range(minor_segs):
            nj = (j + 1) % minor_segs
            f = sub.faces.new([rings[i][j], rings[ni][j], rings[ni][nj], rings[i][nj]])
            for loop, uv in zip(
                f.loops,
                [
                    (i / major_segs, j / minor_segs),
                    ((i + 1) / major_segs, j / minor_segs),
                    ((i + 1) / major_segs, (j + 1) / minor_segs),
                    (i / major_segs, (j + 1) / minor_segs),
                ],
            ):
                loop[uv_layer].uv = uv
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub)


def add_tube_between(
    bm: bmesh.types.BMesh,
    p0: tuple[float, float, float],
    p1: tuple[float, float, float],
    radius: float,
    segs: int = 12,
    r1: float | None = None,
) -> None:
    v0, v1 = Vector(p0), Vector(p1)
    d = v1 - v0
    length = d.length
    if length < 1e-5:
        return
    mid = (v0 + v1) * 0.5
    q = Vector((0, 0, 1)).rotation_difference(d.normalized())
    sub = bmesh.new()
    bmesh.ops.create_cone(
        sub, cap_ends=True, cap_tris=True, segments=segs,
        radius1=radius, radius2=r1 if r1 is not None else radius, depth=length,
    )
    m = Matrix.Translation(mid) @ q.to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    auto_box_uv(sub)
    _merge_sub(bm, sub)


def add_swept_polyline(
    bm: bmesh.types.BMesh,
    points: list[tuple[float, float, float]],
    wx: float,
    wy: float,
    up_hint: tuple[float, float, float] = (0.0, 0.0, 1.0),
    uv_scale: float = 0.75,
) -> None:
    """Sweeps a rectangular beveled cross-section cleanly along a 3D polyline (for chair frames, kiosks, arches)."""
    if len(points) < 2:
        return
    sub = bmesh.new()
    pts = [Vector(p) for p in points]
    up = Vector(up_hint).normalized()
    hx, hy = wx * 0.5, wy * 0.5
    c = min(hx, hy) * 0.25
    prof = [
        (-hx + c, -hy), (hx - c, -hy),
        (hx, -hy + c), (hx, hy - c),
        (hx - c, hy), (-hx + c, hy),
        (-hx, hy - c), (-hx, -hy + c),
    ]
    rings = []
    for i, p in enumerate(pts):
        if i == 0:
            tan = (pts[1] - pts[0]).normalized()
        elif i == len(pts) - 1:
            tan = (pts[-1] - pts[-2]).normalized()
        else:
            t0 = (pts[i] - pts[i - 1]).normalized()
            t1 = (pts[i + 1] - pts[i]).normalized()
            tan = (t0 + t1)
            tan = tan.normalized() if tan.length > 1e-4 else t1
        side = tan.cross(up)
        if side.length < 1e-4:
            side = tan.cross(Vector((0.0, 1.0, 0.0)))
        side.normalize()
        binorm = side.cross(tan).normalized()
        ring = [sub.verts.new(p + side * px + binorm * py) for px, py in prof]
        rings.append(ring)

    n = len(prof)
    sub.faces.new(list(reversed(rings[0])))
    sub.faces.new(rings[-1])
    for k in range(len(rings) - 1):
        for i in range(n):
            ni = (i + 1) % n
            sub.faces.new([rings[k][i], rings[k][ni], rings[k + 1][ni], rings[k + 1][i]])
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_quad_panel(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    width: float,
    height: float,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
) -> None:
    """Quad facing -Y when rot_xyz=(0,0,0), with upright UV [0..1]."""
    uv_layer = bm.loops.layers.uv.verify()
    hw, hh = width * 0.5, height * 0.5
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    pts = [Vector((-hw, 0.0, -hh)), Vector((hw, 0.0, -hh)), Vector((hw, 0.0, hh)), Vector((-hw, 0.0, hh))]
    verts = [bm.verts.new(m @ p) for p in pts]
    face = bm.faces.new(verts)
    for loop, uv in zip(face.loops, [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]):
        loop[uv_layer].uv = uv


def add_curved_foliage_card(
    bm: bmesh.types.BMesh,
    origin: Vector,
    direction: Vector,
    up_hint: Vector,
    length: float,
    width: float,
    arch_up: float = 0.24,
    droop_tip: float = 0.30,
    camber: float = 0.14,
    roll_deg: float = 0.0,
    segs_v: int = 3,
    segs_u: int = 2,
    uv_rect: tuple[float, float, float, float] = (0.0, 0.0, 1.0, 1.0),
) -> None:
    """
    Appends a curved, subtly cupped/arched double-sided alpha-cutout botanical card (`segs_v * segs_u * 2` tris).
    Guarantees dorsal `+up` face normals and strictly positive 2D UV winding area (`0%` inverted UVs!).
    Use `make_mesh_obj(..., smooth=True, recalc=False)` on the parent BMesh so card orientations stay intact.
    """
    fwd = direction.normalized()
    right = fwd.cross(up_hint)
    if right.length < 1e-4:
        right = fwd.cross(Vector((1.0, 0.0, 0.0)))
    right.normalize()
    up = right.cross(fwd).normalized()

    if abs(roll_deg) > 1e-4:
        rr = math.radians(roll_deg)
        cr, sr = math.cos(rr), math.sin(rr)
        r2 = right * cr + up * sr
        u2 = -right * sr + up * cr
        right, up = r2, u2

    u0, v0, u1, v1 = uv_rect
    uv_layer = bm.loops.layers.uv.verify()
    grid: list[list[bmesh.types.BMVert]] = []
    uv_grid: list[list[tuple[float, float]]] = []

    for iv in range(segs_v + 1):
        tv = iv / segs_v
        along = length * tv
        arch_z = length * (arch_up * math.sin(tv * math.pi * 0.92) - droop_tip * (tv ** 1.85))
        cup_env = math.sin(tv * math.pi * 0.85 + 0.15)
        row_v: list[bmesh.types.BMVert] = []
        row_uv: list[tuple[float, float]] = []
        for iu in range(segs_u + 1):
            tu = iu / segs_u
            s = (tu - 0.5) * 2.0
            lat = s * (width * 0.5)
            cup_z = -camber * width * (s * s) * cup_env
            p = origin + fwd * along + right * lat + up * (arch_z + cup_z)
            row_v.append(bm.verts.new(p))
            row_uv.append((u0 + tu * (u1 - u0), v0 + tv * (v1 - v0)))
        grid.append(row_v)
        uv_grid.append(row_uv)

    for iv in range(segs_v):
        for iu in range(segs_u):
            f = bm.faces.new((
                grid[iv][iu],
                grid[iv][iu + 1],
                grid[iv + 1][iu + 1],
                grid[iv + 1][iu],
            ))
            uvs = (
                uv_grid[iv][iu],
                uv_grid[iv][iu + 1],
                uv_grid[iv + 1][iu + 1],
                uv_grid[iv + 1][iu],
            )
            for lp, uv in zip(f.loops, uvs):
                lp[uv_layer].uv = uv


def add_louver_vent(
    bm_frame: bmesh.types.BMesh,
    bm_slats: bmesh.types.BMesh,
    center: tuple[float, float, float],
    width: float,
    height: float,
    depth: float = 0.025,
    n_slats: int = 5,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
) -> None:
    """Adds a Star Wars recessed cooling louver panel facing -Y in local space."""
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    # Backing frame
    add_beveled_box(bm_frame, center, (width, depth, height), bevel=0.004, segs=1, rot_xyz=rot_xyz)
    slat_h = (height * 0.80) / max(n_slats, 1)
    for i in range(n_slats):
        lz = -height * 0.36 + (i + 0.5) * (height * 0.72 / n_slats)
        p_w = m @ Vector((0.0, -depth * 0.35, lz))
        # Combine tilt with outer rotation
        r_mat = Euler(rot_xyz, "XYZ").to_matrix() @ Euler((0.45, 0.0, 0.0), "XYZ").to_matrix()
        add_beveled_box(
            bm_slats,
            (p_w.x, p_w.y, p_w.z),
            (width * 0.86, depth * 0.85, slat_h * 0.42),
            bevel=0.002,
            segs=1,
            rot_xyz=tuple(r_mat.to_euler("XYZ")),
        )


def add_clasp_latch(
    bm_dark: bmesh.types.BMesh,
    bm_brass: bmesh.types.BMesh,
    center: tuple[float, float, float],
    w: float = 0.08,
    h: float = 0.12,
    depth: float = 0.028,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
) -> None:
    """Adds a forged mechanical cargo/locker clasp facing -Y in local space."""
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    add_beveled_box(bm_dark, center, (w, depth, h), bevel=0.004, segs=1, rot_xyz=rot_xyz)
    p_bar = m @ Vector((0.0, -depth * 0.48, 0.0))
    add_beveled_box(bm_brass, (p_bar.x, p_bar.y, p_bar.z), (w * 0.52, depth * 0.55, h * 0.72), bevel=0.003, segs=1, rot_xyz=rot_xyz)
    for sz in (-h * 0.36, h * 0.36):
        p_kn = m @ Vector((0.0, -depth * 0.35, sz))
        add_beveled_box(bm_dark, (p_kn.x, p_kn.y, p_kn.z), (w * 0.74, depth * 0.50, h * 0.16), bevel=0.002, segs=1, rot_xyz=rot_xyz)


# ---------------------------------------------------------------------------
# Odyssey +Z-Up Export + Exact Bounding-Box Grounding & Verification
# ---------------------------------------------------------------------------

def _measure_bounds(objs: list[bpy.types.Object]) -> tuple[tuple[float, float, float], tuple[float, float, float]]:
    bpy.context.view_layer.update()
    min_x = min_y = min_z = 1e9
    max_x = max_y = max_z = -1e9
    for obj in objs:
        if obj.type != "MESH" or obj.data is None:
            continue
        mw = obj.matrix_world
        for v in obj.data.vertices:
            co = mw @ v.co
            min_x, max_x = min(min_x, co.x), max(max_x, co.x)
            min_y, max_y = min(min_y, co.y), max(max_y, co.y)
            min_z, max_z = min(min_z, co.z), max(max_z, co.z)
    return (min_x, min_y, min_z), (max_x, max_y, max_z)


def _align_min_z(objs: list[bpy.types.Object], target_min_z: float | None = 0.0) -> tuple[tuple[float, float, float], tuple[float, float, float]]:
    bmin, bmax = _measure_bounds(objs)
    if target_min_z is not None:
        dz = target_min_z - bmin[2]
        if abs(dz) > 1e-5:
            for obj in objs:
                if "pr_lid" in obj or obj.name.lower().startswith("pr_lid"):
                    # Preserve local hinge-pivot vertex coords by shifting the node pivot itself!
                    obj.location.z += dz
                elif obj.type == "MESH" and obj.data is not None:
                    for v in obj.data.vertices:
                        v.co.z += dz
            bpy.context.view_layer.update()
            bmin = (bmin[0], bmin[1], bmin[2] + dz)
            bmax = (bmax[0], bmax[1], bmax[2] + dz)
    return bmin, bmax


def _patch_odyssey_z_up_and_extras(
    glb_path: Path,
    mat_extras: dict[str, dict],
    node_extras: dict[str, dict] | None = None,
    mat_gltf_props: dict[str, dict] | None = None,
) -> None:
    raw = glb_path.read_bytes()
    assert raw[:4] == b"glTF"
    jlen = struct.unpack("<I", raw[12:16])[0]
    g = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    blen = struct.unpack("<I", raw[20 + jlen : 24 + jlen])[0]
    bin_buf = raw[28 + jlen : 28 + jlen + blen]

    g.setdefault("asset", {}).setdefault("extras", {})["odyssey_z_up"] = True
    g.setdefault("extras", {})["odyssey_z_up"] = True
    if g.get("scenes"):
        g["scenes"][0].setdefault("extras", {})["odyssey_z_up"] = True

    # Propagate optional `uv_scroll` / `pulse_hz` / `emissive_boost` extras AND deterministic
    # glTF 2.0 `alphaMode` / `alphaCutoff` / `doubleSided` material properties (Blender 4.5 fix!).
    for m in g.get("materials", []):
        mname = m.get("name", "")
        if "extras" in m and isinstance(m["extras"], dict):
            for internal_k in ("_pr_alpha_mode", "_pr_alpha_cutoff", "_pr_double_sided"):
                m["extras"].pop(internal_k, None)
            if not m["extras"]:
                del m["extras"]
        if mname in mat_extras:
            ex = m.setdefault("extras", {})
            ex.update(mat_extras[mname])
        if mat_gltf_props and mname in mat_gltf_props:
            props = mat_gltf_props[mname]
            am = props.get("alphaMode")
            if am == "MASK":
                m["alphaMode"] = "MASK"
                m["alphaCutoff"] = round(float(props.get("alphaCutoff", 0.45)), 4)
            elif am == "BLEND":
                m["alphaMode"] = "BLEND"
                m.pop("alphaCutoff", None)
            elif am == "OPAQUE":
                m.pop("alphaMode", None)
                m.pop("alphaCutoff", None)
            if props.get("doubleSided") is True:
                m["doubleSided"] = True
            elif props.get("doubleSided") is False:
                m.pop("doubleSided", None)

        # Entry #153 Class C bloom clamp safety net: emissiveFactor <= 0.72 & emissiveStrength <= 1.0
        if "emissiveFactor" in m and isinstance(m["emissiveFactor"], list):
            m["emissiveFactor"] = [round(min(float(c), 0.72), 4) for c in m["emissiveFactor"]]
        exts = m.get("extensions")
        if isinstance(exts, dict) and "KHR_materials_emissive_strength" in exts:
            es = exts["KHR_materials_emissive_strength"]
            if isinstance(es, dict) and float(es.get("emissiveStrength", 1.0)) > 1.0:
                exts.pop("KHR_materials_emissive_strength", None)
                if not exts:
                    m.pop("extensions", None)

    if "extensionsUsed" in g and isinstance(g["extensionsUsed"], list):
        still_used = any(
            isinstance(m.get("extensions"), dict) and "KHR_materials_emissive_strength" in m["extensions"]
            for m in g.get("materials", [])
        )
        if not still_used and "KHR_materials_emissive_strength" in g["extensionsUsed"]:
            g["extensionsUsed"] = [e for e in g["extensionsUsed"] if e != "KHR_materials_emissive_strength"]
            if not g["extensionsUsed"]:
                g.pop("extensionsUsed", None)

    # Propagate deterministic `pr_lid` extras (`pr_lid`, `hinge_axis`, `open_deg`, `open_offset`) onto glTF nodes
    if node_extras:
        for nd in g.get("nodes", []):
            nname = nd.get("name", "")
            if nname in node_extras:
                ex = nd.setdefault("extras", {})
                ex.update(node_extras[nname])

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


def export_odyssey_glb(
    objs: list[bpy.types.Object],
    out_path: Path,
    target_min_z: float | None = 0.0,
) -> tuple[tuple[float, float, float], tuple[float, float, float]]:
    bmin, bmax = _align_min_z(objs, target_min_z=target_min_z)
    mat_extras: dict[str, dict] = {}
    mat_gltf_props: dict[str, dict] = {}
    node_extras: dict[str, dict] = {}
    for obj in objs:
        # Collect pr_lid / hinge node extras deterministically
        nex: dict = {}
        for k in ("pr_lid", "hinge_axis", "open_deg", "open_offset"):
            if k in obj:
                val = obj[k]
                if k == "pr_lid":
                    nex[k] = bool(val)
                elif hasattr(val, "to_list"):
                    nex[k] = [float(x) for x in val.to_list()]
                elif isinstance(val, (list, tuple)):
                    nex[k] = [float(x) for x in val]
                else:
                    nex[k] = float(val)
        if nex:
            node_extras[obj.name] = nex
        if obj.type != "MESH" or obj.data is None:
            continue
        for mat in obj.data.materials:
            if mat is None:
                continue
            ex = {}
            for k in ("uv_scroll", "pulse_hz", "emissive_boost"):
                if k in mat:
                    val = mat[k]
                    if hasattr(val, "to_list"):
                        ex[k] = [float(x) for x in val.to_list()]
                    elif isinstance(val, (list, tuple)):
                        ex[k] = [float(x) for x in val]
                    else:
                        ex[k] = float(val)
            if ex:
                mat_extras[mat.name] = ex
            # Collect deterministic alphaMode / alphaCutoff / doubleSided properties
            gp: dict = {}
            if "_pr_alpha_mode" in mat:
                gp["alphaMode"] = str(mat["_pr_alpha_mode"])
            if "_pr_alpha_cutoff" in mat:
                gp["alphaCutoff"] = float(mat["_pr_alpha_cutoff"])
            if "_pr_double_sided" in mat:
                gp["doubleSided"] = bool(mat["_pr_double_sided"])
            elif not mat.use_backface_culling:
                gp["doubleSided"] = True
            if gp:
                mat_gltf_props[mat.name] = gp

    out_path.parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.object.select_all(action="DESELECT")
    for obj in objs:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = objs[0]
    bpy.ops.export_scene.gltf(
        filepath=str(out_path),
        export_format="GLB",
        use_selection=True,
        export_yup=False,
        export_apply=True,
        export_extras=True,
        export_texcoords=True,
        export_normals=True,
        export_tangents=True,
        export_materials="EXPORT",
        export_image_format="AUTO",
    )
    _patch_odyssey_z_up_and_extras(
        out_path,
        mat_extras,
        node_extras=node_extras,
        mat_gltf_props=mat_gltf_props,
    )
    return bmin, bmax


def run_prop_batch(
    builders: list[tuple[str, Callable[[StarWarsMaterialCache], list[bpy.types.Object]], float | None]],
    models_dir: Path,
    cache: StarWarsMaterialCache,
    filter_stems: set[str] | None = None,
) -> None:
    for stem, fn, target_min_z in builders:
        if filter_stems and stem not in filter_stems:
            continue
        clear_scene()
        cache.reset_for_scene()
        objs = [o for o in fn(cache) if o is not None]
        out_glb = models_dir / f"{stem}.glb"
        bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=target_min_z)
        sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
        kb = out_glb.stat().st_size / 1024.0
        print(
            f"  wrote {out_glb.name:28s} ({kb:6.1f} KB) | "
            f"size=({sx:5.2f}, {sy:5.2f}, {sz:5.2f}) | "
            f"min=({bmin[0]:+6.2f},{bmin[1]:+6.2f},{bmin[2]:+6.2f}) "
            f"max=({bmax[0]:+6.2f},{bmax[1]:+6.2f},{bmax[2]:+6.2f})"
        )
