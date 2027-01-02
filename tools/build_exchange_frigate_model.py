#!/usr/bin/env python3
"""
Procedural Cook-Torrance PBR glTF 2.0 (.glb) generator for the Boarded Exchange Supply
Frigate ("IRON LEDGER") Cargo Bay Deck (`pr_exc_cargo_bay.glb`) used during the Telos
Asteroid Belt Ambush Undivided Force-Sight Tribunal!

Matches Project Redemption's KOTOR II interior architecture conventions:
  - Right-handed KOTOR local space (X east, Y north, Z up), centered at (0, 0, 0) on the
    walkable cargo deck floor so `append_exchange_cargo_walkmesh` aligns flush to Z = 0.
  - 22 m (X: -11..+11) x 26 m (Y: -13..+13) x 5.8 m ceiling height.
  - Dark weathered freighter steel grating floor with industrial cargo-lane hazard stripes,
    ribbed charcoal-gunmetal Exchange bulkheads, crimson/amber battle-damage emergency
    klaxon strips, overhead cargo-lift gantry trusses, South Ebon Hawk docking airlock
    frame, and North Cargo Command bay with Exchange holographic manifest screen.

Zero external copyrighted assets; pure clean-room procedural glTF 2.0 + Pillow PNG textures.
"""

from __future__ import annotations

import io
import json
import math
import struct
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw


def _png_bytes(img: Image.Image) -> bytes:
    buf = io.BytesIO()
    img.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def _height_to_normal_png(height: np.ndarray, strength: float = 3.2) -> bytes:
    """Computes a wrap-seamless OpenGL (+Y) tangent-space normal map PNG from [0..1] height."""
    h = height.astype(np.float32)
    dx = (np.roll(h, -1, axis=1) - np.roll(h, 1, axis=1)) * 0.5 * strength
    dy = (np.roll(h, -1, axis=0) - np.roll(h, 1, axis=0)) * 0.5 * strength
    nx = -dx
    ny = dy
    nz = np.ones_like(h, dtype=np.float32)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    nrm = np.stack([
        (nx * inv) * 0.5 + 0.5,
        (ny * inv) * 0.5 + 0.5,
        (nz * inv) * 0.5 + 0.5,
    ], axis=-1)
    return _png_bytes(Image.fromarray(np.clip(nrm * 255.0, 0.0, 255.0).astype(np.uint8), mode="RGB"))


def _orm_png(ao: np.ndarray, rough: np.ndarray, metal: np.ndarray) -> bytes:
    """Packs glTF ORM map PNG: R=AO, G=Roughness, B=Metallic."""
    orm = np.stack([
        np.clip(ao, 0.05, 1.0),
        np.clip(rough, 0.08, 0.98),
        np.clip(metal, 0.0, 0.98),
    ], axis=-1)
    return _png_bytes(Image.fromarray(np.clip(orm * 255.0, 0.0, 255.0).astype(np.uint8), mode="RGB"))


def make_freighter_deck_pbr(size: int = 512) -> tuple[bytes, bytes, bytes]:
    """Weathered dark steel cargo-hold floor grating PBR triplet (BC, NM, ORM)."""
    rng = np.random.default_rng(3951)
    arr = np.zeros((size, size, 3), dtype=np.float32)
    arr[:, :, 0] = 44.0
    arr[:, :, 1] = 49.0
    arr[:, :, 2] = 56.0
    fine = rng.normal(0.0, 4.8, (size, size, 1))
    row_n = rng.normal(0.0, 3.8, (size, 1, 1))
    arr = np.clip(arr + fine + row_n, 0, 200)
    img = Image.fromarray(arr.astype(np.uint8), mode="RGB")
    dr = ImageDraw.Draw(img)

    h_img = Image.new("L", (size, size), 144)
    hdr = ImageDraw.Draw(h_img)

    step = 64
    for k in range(0, size, step):
        dr.rectangle([k, 0, k + 5, size - 1], fill=(28, 32, 38))
        dr.rectangle([0, k, size - 1, k + 5], fill=(28, 32, 38))
        dr.line([(k + 6, 0), (k + 6, size - 1)], fill=(66, 74, 84), width=1)
        dr.line([(0, k + 6), (size - 1, k + 6)], fill=(66, 74, 84), width=1)
        hdr.rectangle([k, 0, k + 5, size - 1], fill=48)
        hdr.rectangle([0, k, size - 1, k + 5], fill=48)
        hdr.line([(k + 6, 0), (k + 6, size - 1)], fill=188, width=2)
        hdr.line([(0, k + 6), (size - 1, k + 6)], fill=188, width=2)
        for m in range(0, size, step):
            for r in range(14, step - 10, 12):
                dr.line([(k + 12, m + r), (k + step - 10, m + r)], fill=(34, 38, 44), width=2)
                hdr.line([(k + 12, m + r), (k + step - 10, m + r)], fill=184, width=3)
            dr.ellipse([k + 10, m + 10, k + 15, m + 15], fill=(22, 24, 28), outline=(74, 82, 92))
            dr.ellipse([k + step - 15, m + step - 15, k + step - 10, m + step - 10], fill=(22, 24, 28), outline=(74, 82, 92))
            hdr.ellipse([k + 10, m + 10, k + 15, m + 15], fill=54, outline=206)
            hdr.ellipse([k + step - 15, m + step - 15, k + step - 10, m + step - 10], fill=54, outline=206)

    br_f = np.clip((fine[:, :, 0] * 0.4 + row_n[:, :, 0]) / 36.0, -0.14, 0.14)
    height = np.clip(np.asarray(h_img, dtype=np.float32) / 255.0 + br_f * 0.35, 0.0, 1.0)
    seam = np.clip((0.46 - height) * 3.0, 0.0, 1.0)
    raised = np.clip((height - 0.62) * 2.8, 0.0, 1.0)
    ao = np.clip(0.95 - 0.45 * seam + 0.05 * raised, 0.36, 1.0)
    rough = np.clip(0.48 + 0.28 * seam - 0.18 * raised - 0.08 * br_f, 0.22, 0.92)
    metal = np.clip(0.64 - 0.36 * seam + 0.20 * raised, 0.14, 0.94)
    return _png_bytes(img), _height_to_normal_png(height, strength=3.6), _orm_png(ao, rough, metal)


def make_bulkhead_pbr(
    base_rgb: tuple[int, int, int],
    seam_rgb: tuple[int, int, int],
    trim_rgb: tuple[int, int, int],
    metallic_base: float = 0.56,
    rough_base: float = 0.46,
    size: int = 512,
) -> tuple[bytes, bytes, bytes]:
    """Ribbed Exchange smuggling freighter bulkhead plating PBR triplet (BC, NM, ORM)."""
    rng = np.random.default_rng(sum(base_rgb) * 97 + 19)
    arr = np.zeros((size, size, 3), dtype=np.float32)
    for c in range(3):
        arr[:, :, c] = base_rgb[c]
    row_n = rng.normal(0.0, 5.2, (size, 1, 1))
    fine = rng.normal(0.0, 4.2, (size, size, 1))
    grad = np.linspace(10.0, -18.0, size, dtype=np.float32).reshape(size, 1, 1)
    arr = np.clip(arr + row_n + fine + grad, 0, 200)
    img = Image.fromarray(arr.astype(np.uint8), mode="RGB")
    dr = ImageDraw.Draw(img)

    h_img = Image.new("L", (size, size), 146)
    hdr = ImageDraw.Draw(h_img)

    for y in (18, 168, 344, 494):
        dr.line([(0, y), (size - 1, y)], fill=seam_rgb, width=4)
        dr.line([(0, y + 4), (size - 1, y + 4)], fill=trim_rgb, width=1)
        hdr.line([(0, y), (size - 1, y)], fill=44, width=5)
        hdr.line([(0, y + 4), (size - 1, y + 4)], fill=186, width=2)
    for x in (20, 256, 492):
        dr.line([(x, 0), (x, size - 1)], fill=seam_rgb, width=4)
        dr.line([(x + 4, 0), (x + 4, size - 1)], fill=trim_rgb, width=1)
        hdr.line([(x, 0), (x, size - 1)], fill=44, width=5)
        hdr.line([(x + 4, 0), (x + 4, size - 1)], fill=186, width=2)
    for ox in (44, 282):
        dr.rectangle([ox, 44, ox + 186, 146], outline=seam_rgb, width=3)
        dr.rectangle([ox + 12, 58, ox + 174, 132], outline=trim_rgb, width=1)
        dr.rectangle([ox + 16, 200, ox + 170, 314], outline=seam_rgb, width=3)
        hdr.rectangle([ox, 44, ox + 186, 146], fill=134, outline=52, width=4)
        hdr.rectangle([ox + 12, 58, ox + 174, 132], fill=164, outline=186, width=2)
        hdr.rectangle([ox + 16, 200, ox + 170, 314], fill=124, outline=50, width=4)
        for ry in range(214, 304, 14):
            dr.line([(ox + 28, ry), (ox + 158, ry)], fill=seam_rgb, width=3)
            hdr.line([(ox + 28, ry), (ox + 158, ry)], fill=58, width=3)
            hdr.line([(ox + 28, ry + 4), (ox + 158, ry + 4)], fill=178, width=2)

    br_f = np.clip((row_n[:, :, 0] + fine[:, :, 0] * 0.45) / 36.0, -0.14, 0.14)
    height = np.clip(np.asarray(h_img, dtype=np.float32) / 255.0 + br_f * 0.35, 0.0, 1.0)
    seam = np.clip((0.46 - height) * 3.0, 0.0, 1.0)
    raised = np.clip((height - 0.64) * 2.8, 0.0, 1.0)
    y_grime = np.linspace(0.0, 0.18, size, dtype=np.float32)[:, None]

    ao = np.clip(0.96 - 0.44 * seam - 0.12 * y_grime + 0.04 * raised, 0.36, 1.0)
    rough = np.clip(rough_base + 0.24 * seam + 0.16 * y_grime - 0.14 * raised - 0.08 * br_f, 0.20, 0.92)
    metal = np.clip(metallic_base - 0.34 * seam - 0.16 * y_grime + 0.18 * raised, 0.10, 0.94)
    return _png_bytes(img), _height_to_normal_png(height, strength=3.4), _orm_png(ao, rough, metal)


def make_hazard_stripe_pbr(size: int = 256) -> tuple[bytes, bytes, bytes]:
    """Weathered industrial yellow-and-charcoal airlock & cargo lane hazard stripes PBR triplet."""
    img = Image.new("RGB", (size, size), (34, 36, 40))
    dr = ImageDraw.Draw(img)
    p_mask = Image.new("L", (size, size), 0)
    pdr = ImageDraw.Draw(p_mask)
    stripe = 32
    for x in range(-size, size * 2, stripe * 2):
        pts = [(x, 0), (x + stripe, 0), (x + stripe - size, size), (x - size, size)]
        dr.polygon(pts, fill=(186, 140, 34))
        pdr.polygon(pts, fill=255)
    rng = np.random.default_rng(771)
    noise = rng.normal(0.0, 10.0, (size, size, 1))
    arr = np.clip(np.array(img, dtype=np.float32) + noise, 0, 200)
    paint = np.asarray(p_mask, dtype=np.float32) / 255.0
    scuff = np.clip((noise[:, :, 0] - 8.0) / 22.0, 0.0, 1.0)
    # Paint sits slightly proud over scuffed industrial steel deck
    height = np.clip(0.46 + 0.18 * paint * (1.0 - scuff * 0.65) + noise[:, :, 0] * 0.004, 0.0, 1.0)
    ao = np.clip(0.92 - 0.14 * scuff + 0.05 * paint, 0.60, 1.0)
    rough = np.clip(0.70 - 0.22 * (1.0 - paint) - 0.14 * scuff + noise[:, :, 0] * 0.005, 0.28, 0.94)
    metal = np.clip(0.10 + 0.56 * (1.0 - paint) + 0.28 * scuff, 0.06, 0.86)
    return _png_bytes(Image.fromarray(arr.astype(np.uint8), mode="RGB")), _height_to_normal_png(height, strength=2.8), _orm_png(ao, rough, metal)


def make_light_strip_pbr(
    glow_rgb: tuple[int, int, int],
    cage_rgb: tuple[int, int, int] = (38, 44, 52),
    size: int = 256,
) -> tuple[bytes, bytes, bytes]:
    """Caged starship light strip / klaxon diffuser PBR triplet (bloom-safe <= 200)."""
    img = Image.new("RGB", (size, size), cage_rgb)
    dr = ImageDraw.Draw(img)
    h_img = Image.new("L", (size, size), 186)
    hdr = ImageDraw.Draw(h_img)

    dr.rectangle([12, 16, size - 13, size - 17], fill=glow_rgb)
    hdr.rectangle([12, 16, size - 13, size - 17], fill=118)
    # Armored diffuser cage ribs & subtle lens flutes
    for x in range(28, size - 20, 32):
        dr.rectangle([x, 12, x + 6, size - 13], fill=cage_rgb)
        hdr.rectangle([x, 12, x + 6, size - 13], fill=208)
    for y in range(22, size - 20, 10):
        hdr.line([(14, y), (size - 15, y)], fill=136, width=2)

    arr = np.clip(np.asarray(img, dtype=np.float32), 0.0, 200.0).astype(np.uint8)
    height = np.asarray(h_img, dtype=np.float32) / 255.0
    is_cage = (height > 0.62).astype(np.float32)
    ao = np.clip(0.86 + 0.14 * height, 0.56, 1.0)
    rough = np.clip(0.18 + 0.34 * is_cage, 0.14, 0.64)
    metal = np.clip(0.06 + 0.68 * is_cage, 0.04, 0.82)
    return _png_bytes(Image.fromarray(arr, mode="RGB")), _height_to_normal_png(height, strength=2.6), _orm_png(ao, rough, metal)


def make_manifest_screen_pbr(size: int = 512) -> tuple[bytes, bytes, bytes]:
    """Bloom-safe Exchange smuggling manifest holographic display PBR triplet."""
    img = Image.new("RGB", (size, size), (12, 16, 28))
    dr = ImageDraw.Draw(img)
    for y in range(0, size, 4):
        shade = (16, 24, 38) if (y % 8 == 0) else (10, 14, 24)
        dr.line([(0, y), (size - 1, y)], fill=shade, width=2)
    dr.rectangle([14, 14, size - 14, size - 14], outline=(196, 62, 52), width=4)
    dr.rectangle([26, 26, size - 26, 78], fill=(56, 18, 22), outline=(198, 136, 40), width=3)
    for bx in range(42, size - 60, 34):
        col = (198, 72, 52) if ((bx // 34) % 2 == 0) else (198, 146, 44)
        dr.rectangle([bx, 40, bx + 20, 64], fill=col)

    cx, cy = size // 2, size // 2 - 12
    hull_pts = [
        (cx, cy - 110),
        (cx + 68, cy - 42),
        (cx + 82, cy + 80),
        (cx - 82, cy + 80),
        (cx - 68, cy - 42),
    ]
    dr.polygon(hull_pts, fill=(22, 38, 54), outline=(58, 186, 200), width=3)
    for hx, hy in [(cx - 54, cy - 18), (cx + 54, cy - 18), (cx - 44, cy + 44), (cx + 44, cy + 44)]:
        dr.ellipse([hx - 14, hy - 14, hx + 14, hy + 14], outline=(200, 62, 52), width=3)
        dr.line([(hx - 9, hy - 9), (hx + 9, hy + 9)], fill=(200, 62, 52), width=3)
        dr.line([(hx + 9, hy - 9), (hx - 9, hy + 9)], fill=(200, 62, 52), width=3)

    for i in range(5):
        y = size - 134 + i * 20
        w = 180 + ((i * 67) % 210)
        col = (198, 144, 44) if i % 2 == 0 else (68, 178, 198)
        dr.rectangle([38, y, 38 + w, y + 10], fill=col)

    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)
    bezel = ((xx < 16) | (xx > size - 17) | (yy < 16) | (yy > size - 17)).astype(np.float32)
    scan_h = 0.03 * np.sin(yy * math.tau / 4.0)
    height = np.clip(0.45 + 0.35 * bezel + scan_h * (1.0 - bezel), 0.0, 1.0)
    ao = np.clip(0.96 - 0.16 * bezel, 0.72, 1.0)
    rough = np.clip(0.16 + 0.34 * bezel + 0.04 * np.abs(np.sin(yy * math.tau / 8.0)), 0.12, 0.56)
    metal = np.clip(0.06 + 0.56 * bezel, 0.04, 0.68)
    return _png_bytes(img), _height_to_normal_png(height, strength=2.4), _orm_png(ao, rough, metal)


class GlbBuilder:
    def __init__(self) -> None:
        self.materials: list[dict] = []
        self.images: list[bytes] = []
        self.textures: list[dict] = []
        self.meshes: list[tuple[int, np.ndarray, np.ndarray, np.ndarray, np.ndarray]] = []

    def add_texture(self, png_bytes: bytes) -> int:
        img_idx = len(self.images)
        self.images.append(png_bytes)
        tex_idx = len(self.textures)
        self.textures.append({"source": img_idx})
        return tex_idx

    def add_pbr_triplet(self, triplet: tuple[bytes, bytes, bytes]) -> tuple[int, int, int]:
        bc, nm, mr = triplet
        return self.add_texture(bc), self.add_texture(nm), self.add_texture(mr)

    def add_material(
        self,
        name: str,
        base_color: tuple[float, float, float, float],
        metallic: float = 0.45,
        roughness: float = 0.52,
        emissive: tuple[float, float, float] | None = None,
        base_tex: int | None = None,
        emissive_tex: int | None = None,
        normal_tex: int | None = None,
        mr_tex: int | None = None,
        occ_tex: int | None = None,
        double_sided: bool = False,
    ) -> int:
        pbr: dict = {
            "baseColorFactor": list(base_color),
            "metallicFactor": 1.0 if mr_tex is not None else metallic,
            "roughnessFactor": 1.0 if mr_tex is not None else roughness,
        }
        if base_tex is not None:
            pbr["baseColorTexture"] = {"index": base_tex}
        if mr_tex is not None:
            pbr["metallicRoughnessTexture"] = {"index": mr_tex}
        m: dict = {
            "name": name,
            "pbrMetallicRoughness": pbr,
            "doubleSided": double_sided,
        }
        if normal_tex is not None:
            m["normalTexture"] = {"index": normal_tex}
        if occ_tex is not None:
            m["occlusionTexture"] = {"index": occ_tex}
        if emissive is not None:
            m["emissiveFactor"] = [min(float(c), 0.72) for c in emissive]
        if emissive_tex is not None:
            m["emissiveTexture"] = {"index": emissive_tex}
        idx = len(self.materials)
        self.materials.append(m)
        return idx

    def _to_gltf(self, pts: np.ndarray) -> np.ndarray:
        out = np.empty_like(pts, dtype=np.float32)
        out[:, 0] = pts[:, 0]
        out[:, 1] = pts[:, 2]
        out[:, 2] = -pts[:, 1]
        return out

    def add_box(
        self,
        mat: int,
        center: tuple[float, float, float],
        size: tuple[float, float, float],
        yaw: float = 0.0,
        pitch: float = 0.0,
        roll: float = 0.0,
        uv_tile: float = 0.45,
        uv_fit: bool = False,
    ) -> None:
        hx, hy, hz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5
        sx, sy, sz = size
        faces = [
            ([(-hx, -hy, hz), (hx, -hy, hz), (hx, hy, hz), (-hx, hy, hz)], (0, 0, 1), sx, sy),
            ([(-hx, hy, -hz), (hx, hy, -hz), (hx, -hy, -hz), (-hx, -hy, -hz)], (0, 0, -1), sx, sy),
            ([(-hx, -hy, -hz), (hx, -hy, -hz), (hx, -hy, hz), (-hx, -hy, hz)], (0, -1, 0), sx, sz),
            ([(hx, hy, -hz), (-hx, hy, -hz), (-hx, hy, hz), (hx, hy, hz)], (0, 1, 0), sx, sz),
            ([(hx, -hy, -hz), (hx, hy, -hz), (hx, hy, hz), (hx, -hy, hz)], (1, 0, 0), sy, sz),
            ([(-hx, hy, -hz), (-hx, -hy, -hz), (-hx, -hy, hz), (-hx, hy, hz)], (-1, 0, 0), sy, sz),
        ]
        cy, sy_r = math.cos(yaw), math.sin(yaw)
        cp, sp = math.cos(pitch), math.sin(pitch)
        cr, sr = math.cos(roll), math.sin(roll)
        r_r = np.array([[cr, 0, sr], [0, 1, 0], [-sr, 0, cr]], dtype=np.float32)
        r_p = np.array([[1, 0, 0], [0, cp, -sp], [0, sp, cp]], dtype=np.float32)
        r_y = np.array([[cy, -sy_r, 0], [sy_r, cy, 0], [0, 0, 1]], dtype=np.float32)
        rot = r_y @ r_p @ r_r
        c = np.array(center, dtype=np.float32)

        pos_list, nrm_list, uv_list, idx_list = [], [], [], []
        base = 0
        for corners, nrm, fu, fv in faces:
            p = (np.array(corners, dtype=np.float32) @ rot.T) + c
            n = np.array(nrm, dtype=np.float32) @ rot.T
            u1 = 1.0 if uv_fit else max(0.25, fu * uv_tile)
            v1 = 1.0 if uv_fit else max(0.25, fv * uv_tile)
            pos_list.append(p)
            nrm_list.append(np.tile(n, (4, 1)))
            uv_list.append(np.array([[0.0, v1], [u1, v1], [u1, 0.0], [0.0, 0.0]], dtype=np.float32))
            idx_list.extend([base, base + 1, base + 2, base, base + 2, base + 3])
            base += 4
        pos = self._to_gltf(np.vstack(pos_list))
        nrm = self._to_gltf(np.vstack(nrm_list))
        uv = np.vstack(uv_list).astype(np.float32)
        self.meshes.append((mat, pos, nrm, uv, np.array(idx_list, dtype=np.uint32)))

    def export_glb(self, out_path: Path) -> None:
        by_mat: dict[int, list[tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]]] = {}
        for mat, pos, nrm, uv, idx in self.meshes:
            by_mat.setdefault(mat, []).append((pos, nrm, uv, idx))

        bin_chunks = bytearray()
        buffer_views = []
        accessors = []
        primitives = []

        def push_buf(raw: bytes, target: int | None) -> int:
            while len(bin_chunks) % 4 != 0:
                bin_chunks.append(0)
            off = len(bin_chunks)
            bin_chunks.extend(raw)
            bv = len(buffer_views)
            entry: dict = {"buffer": 0, "byteOffset": off, "byteLength": len(raw)}
            if target is not None:
                entry["target"] = target
            buffer_views.append(entry)
            return bv

        gltf_images = []
        for png in self.images:
            bv_img = push_buf(png, None)
            gltf_images.append({"bufferView": bv_img, "mimeType": "image/png"})

        for mat, parts in sorted(by_mat.items()):
            all_pos, all_nrm, all_uv, all_idx = [], [], [], []
            v_off = 0
            for pos, nrm, uv, idx in parts:
                all_pos.append(pos)
                all_nrm.append(nrm)
                all_uv.append(uv)
                all_idx.append(idx + v_off)
                v_off += len(pos)
            pos_arr = np.vstack(all_pos).astype(np.float32)
            nrm_arr = np.vstack(all_nrm).astype(np.float32)
            uv_arr = np.vstack(all_uv).astype(np.float32)
            idx_arr = np.concatenate(all_idx).astype(np.uint32)

            bv_p = push_buf(pos_arr.tobytes(), 34962)
            bv_n = push_buf(nrm_arr.tobytes(), 34962)
            bv_u = push_buf(uv_arr.tobytes(), 34962)
            bv_i = push_buf(idx_arr.tobytes(), 34963)

            acc_p = len(accessors)
            accessors.append(
                {
                    "bufferView": bv_p,
                    "componentType": 5126,
                    "count": len(pos_arr),
                    "type": "VEC3",
                    "min": pos_arr.min(axis=0).tolist(),
                    "max": pos_arr.max(axis=0).tolist(),
                }
            )
            acc_n = len(accessors)
            accessors.append({"bufferView": bv_n, "componentType": 5126, "count": len(nrm_arr), "type": "VEC3"})
            acc_u = len(accessors)
            accessors.append({"bufferView": bv_u, "componentType": 5126, "count": len(uv_arr), "type": "VEC2"})
            acc_i = len(accessors)
            accessors.append({"bufferView": bv_i, "componentType": 5125, "count": len(idx_arr), "type": "SCALAR"})
            primitives.append(
                {
                    "attributes": {"POSITION": acc_p, "NORMAL": acc_n, "TEXCOORD_0": acc_u},
                    "indices": acc_i,
                    "material": mat,
                }
            )

        while len(bin_chunks) % 4 != 0:
            bin_chunks.append(0)

        gltf = {
            "asset": {"version": "2.0", "generator": "Project Redemption Exchange Frigate Generator"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"name": "pr_exc_cargo_bay", "mesh": 0}],
            "meshes": [{"name": "pr_exc_cargo_bay", "primitives": primitives}],
            "materials": self.materials,
            "textures": self.textures,
            "images": gltf_images,
            "buffers": [{"byteLength": len(bin_chunks)}],
            "bufferViews": buffer_views,
            "accessors": accessors,
        }
        json_bytes = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
        while len(json_bytes) % 4 != 0:
            json_bytes += b" "

        total_len = 12 + 8 + len(json_bytes) + 8 + len(bin_chunks)
        header = struct.pack("<III", 0x46546C67, 2, total_len)
        json_hdr = struct.pack("<II", len(json_bytes), 0x4E4F534A)
        bin_hdr = struct.pack("<II", len(bin_chunks), 0x004E4942)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_bytes(header + json_hdr + json_bytes + bin_hdr + bin_chunks)
        print(f"Wrote {out_path} ({total_len:,} bytes, {len(primitives)} material batches)")


def build_exchange_cargo_bay(out_path: Path) -> None:
    b = GlbBuilder()
    t_fl_bc, t_fl_nm, t_fl_mr = b.add_pbr_triplet(make_freighter_deck_pbr())
    t_wl_bc, t_wl_nm, t_wl_mr = b.add_pbr_triplet(make_bulkhead_pbr((78, 86, 94), (36, 40, 46), (112, 120, 128), metallic_base=0.52, rough_base=0.48))
    t_gd_bc, t_gd_nm, t_gd_mr = b.add_pbr_triplet(make_bulkhead_pbr((112, 94, 58), (48, 40, 26), (168, 138, 76), metallic_base=0.58, rough_base=0.42))
    t_dk_bc, t_dk_nm, t_dk_mr = b.add_pbr_triplet(make_bulkhead_pbr((46, 50, 58), (22, 24, 28), (74, 80, 92), metallic_base=0.72, rough_base=0.38))
    t_hz_bc, t_hz_nm, t_hz_mr = b.add_pbr_triplet(make_hazard_stripe_pbr())
    t_am_bc, t_am_nm, t_am_mr = b.add_pbr_triplet(make_light_strip_pbr((196, 122, 32)))
    t_rd_bc, t_rd_nm, t_rd_mr = b.add_pbr_triplet(make_light_strip_pbr((196, 42, 34)))
    t_vi_bc, t_vi_nm, t_vi_mr = b.add_pbr_triplet(make_light_strip_pbr((132, 82, 198)))
    t_cy_bc, t_cy_nm, t_cy_mr = b.add_pbr_triplet(make_light_strip_pbr((64, 174, 198)))
    t_sc_bc, t_sc_nm, t_sc_mr = b.add_pbr_triplet(make_manifest_screen_pbr())

    mat_floor = b.add_material("deck_grate", (0.88, 0.90, 0.94, 1.0), base_tex=t_fl_bc, normal_tex=t_fl_nm, mr_tex=t_fl_mr, occ_tex=t_fl_mr)
    mat_wall = b.add_material("hull_bulkhead", (0.86, 0.88, 0.92, 1.0), base_tex=t_wl_bc, normal_tex=t_wl_nm, mr_tex=t_wl_mr, occ_tex=t_wl_mr)
    mat_gold = b.add_material("exchange_trim", (0.94, 0.88, 0.74, 1.0), base_tex=t_gd_bc, normal_tex=t_gd_nm, mr_tex=t_gd_mr, occ_tex=t_gd_mr)
    mat_dark = b.add_material("rib_steel", (0.82, 0.85, 0.90, 1.0), base_tex=t_dk_bc, normal_tex=t_dk_nm, mr_tex=t_dk_mr, occ_tex=t_dk_mr)
    mat_hazard = b.add_material("hazard_lane", (0.94, 0.92, 0.88, 1.0), base_tex=t_hz_bc, normal_tex=t_hz_nm, mr_tex=t_hz_mr, occ_tex=t_hz_mr)
    mat_amber_glow = b.add_material("klaxon_amber", (0.98, 0.92, 0.84, 1.0), emissive=(0.70, 0.36, 0.08), base_tex=t_am_bc, emissive_tex=t_am_bc, normal_tex=t_am_nm, mr_tex=t_am_mr, occ_tex=t_am_mr)
    mat_red_glow = b.add_material("alert_crimson", (0.98, 0.88, 0.88, 1.0), emissive=(0.70, 0.14, 0.10), base_tex=t_rd_bc, emissive_tex=t_rd_bc, normal_tex=t_rd_nm, mr_tex=t_rd_mr, occ_tex=t_rd_mr)
    mat_violet_glow = b.add_material("undivided_strip", (0.94, 0.90, 0.98, 1.0), emissive=(0.48, 0.24, 0.70), base_tex=t_vi_bc, emissive_tex=t_vi_bc, normal_tex=t_vi_nm, mr_tex=t_vi_mr, occ_tex=t_vi_mr)
    mat_cyan_glow = b.add_material("deck_cyan", (0.92, 0.98, 1.0, 1.0), emissive=(0.22, 0.62, 0.70), base_tex=t_cy_bc, emissive_tex=t_cy_bc, normal_tex=t_cy_nm, mr_tex=t_cy_mr, occ_tex=t_cy_mr)
    mat_screen = b.add_material("manifest_screen", (1.0, 1.0, 1.0, 1.0), emissive=(0.68, 0.68, 0.68), base_tex=t_sc_bc, emissive_tex=t_sc_bc, normal_tex=t_sc_nm, mr_tex=t_sc_mr, occ_tex=t_sc_mr)

    # Dimensions: 22 m wide (X: -11..+11), 26 m long (Y: -13..+13), 5.8 m tall (Z: 0..5.8)
    w, l, h = 22.0, 26.0, 5.8
    hw, hl = w * 0.5, l * 0.5

    # 1. Main steel cargo deck slab (top surface strictly at Z = 0.0!) + outer ceiling hull
    b.add_box(mat_floor, (0.0, 0.0, -0.25), (w + 1.0, l + 1.0, 0.50), uv_tile=0.35)
    b.add_box(mat_dark, (0.0, 0.0, h + 0.25), (w + 1.0, l + 1.0, 0.50), uv_tile=0.28)

    # Flush cargo-loading lane hazard borders along center spine (Z = 0.008 so never trips feet!)
    for sx in (-3.6, 3.6):
        b.add_box(mat_hazard, (sx, 0.0, 0.008), (0.45, l - 2.4, 0.016), uv_tile=0.65)
    b.add_box(mat_hazard, (0.0, -hl + 1.8, 0.008), (6.4, 0.48, 0.016), uv_tile=0.65)
    b.add_box(mat_hazard, (0.0, hl - 4.2, 0.008), (12.0, 0.42, 0.016), uv_tile=0.65)

    # 2. Outer armored starship bulkheads (West, East, North, South) + lower Exchange olive-gold armor wainscoting
    b.add_box(mat_wall, (-hw - 0.3, 0.0, h * 0.5), (0.6, l + 0.8, h), uv_tile=0.26)
    b.add_box(mat_wall, (hw + 0.3, 0.0, h * 0.5), (0.6, l + 0.8, h), uv_tile=0.26)
    b.add_box(mat_wall, (0.0, hl + 0.3, h * 0.5), (w + 0.8, 0.6, h), uv_tile=0.26)
    b.add_box(mat_wall, (0.0, -hl - 0.3, h * 0.5), (w + 0.8, 0.6, h), uv_tile=0.26)

    for sx in (-hw + 0.14, hw - 0.14):
        b.add_box(mat_gold, (sx, 0.0, 0.85), (0.24, l - 0.6, 1.70), uv_tile=0.35)
    b.add_box(mat_gold, (0.0, hl - 0.14, 0.85), (w - 0.6, 0.24, 1.70), uv_tile=0.35)
    b.add_box(mat_gold, (0.0, -hl + 0.14, 0.85), (w - 0.6, 0.24, 1.70), uv_tile=0.35)

    # 3. Structural freighter hull ribs + overhead cargo crane gantry arches every 4.8 m
    for y in (-10.0, -5.2, -0.4, 4.4, 9.2):
        for sx in (-hw + 0.52, hw - 0.52):
            b.add_box(mat_dark, (sx, y, h * 0.5), (0.85, 0.62, h), uv_tile=0.4)
            # Angled upper hull haunch knee braces (iconic Star Wars starship hold silhouette!)
            b.add_box(
                mat_dark,
                (sx + (-1.1 if sx > 0 else 1.1), y, h - 0.95),
                (2.4, 0.54, 0.52),
                roll=(0.58 if sx > 0 else -0.58),
                uv_tile=0.45,
            )
            # Emergency crimson boarding klaxon beacons mounted at mid-rib
            b.add_box(mat_red_glow, (sx + (-0.44 if sx > 0 else 0.44), y, 3.25), (0.12, 0.36, 0.48))
        # Overhead cargo-bay cross-beam truss + recessed diffuser light strip
        b.add_box(mat_dark, (0.0, y, h - 0.32), (w - 2.2, 0.58, 0.64), uv_tile=0.35)
        b.add_box(mat_cyan_glow, (0.0, y, h - 0.67), (11.5, 0.26, 0.08))

    # Longitudinal twin overhead crane rails
    for rx in (-4.8, 4.8):
        b.add_box(mat_dark, (rx, 0.0, h - 0.85), (0.34, l - 1.2, 0.38), uv_tile=0.4)
        b.add_box(mat_amber_glow, (rx, 0.0, h - 1.07), (0.14, l - 3.0, 0.06))

    # 4. South Boarding Airlock Collar (where the Ebon Hawk clamped on!)
    b.add_box(mat_dark, (0.0, -hl + 0.45, 2.25), (5.2, 0.90, 4.50), uv_tile=0.4)
    b.add_box(mat_gold, (-2.35, -hl + 0.88, 2.0), (0.48, 0.42, 4.0), uv_tile=0.45)
    b.add_box(mat_gold, (2.35, -hl + 0.88, 2.0), (0.48, 0.42, 4.0), uv_tile=0.45)
    b.add_box(mat_gold, (0.0, -hl + 0.88, 3.92), (5.18, 0.46, 0.48), uv_tile=0.45)
    b.add_box(mat_violet_glow, (0.0, -hl + 1.05, 3.60), (3.4, 0.10, 0.16))
    b.add_box(mat_amber_glow, (-2.35, -hl + 1.12, 2.15), (0.12, 0.10, 1.4))
    b.add_box(mat_amber_glow, (2.35, -hl + 1.12, 2.15), (0.12, 0.10, 1.4))

    # 5. North Cargo Command Bulkhead & Giant Exchange Contraband Manifest Holo-Screen
    b.add_box(mat_dark, (0.0, hl - 0.55, 2.85), (7.6, 0.52, 3.60), uv_tile=0.35)
    b.add_box(mat_gold, (0.0, hl - 0.78, 4.65), (7.9, 0.38, 0.28), uv_tile=0.4)
    b.add_box(mat_gold, (0.0, hl - 0.78, 1.12), (7.9, 0.38, 0.26), uv_tile=0.4)
    b.add_box(mat_screen, (0.0, hl - 0.84, 2.88), (6.6, 0.10, 3.05), uv_fit=True)

    # Side Exchange shipping bay bulkhead dividers (framing crew interrogation alcoves without blocking sightlines!)
    for sx in (-hw + 2.0, hw - 2.0):
        for dy in (-7.2, 2.4):
            b.add_box(mat_dark, (sx, dy, 1.65), (3.4, 0.34, 3.30), uv_tile=0.4)
            b.add_box(mat_gold, (sx, dy, 3.35), (3.5, 0.42, 0.22), uv_tile=0.45)

    # Stacked heavy smuggling freight containers tucked tight against the far outer side walls (outside walk clearance!)
    cargo_stacks = [
        (-9.1, -9.8, 1.0, 2.4, 2.2, 2.0),
        (-9.1, -2.8, 1.0, 2.4, 2.6, 2.0),
        (-9.1, 6.8, 1.0, 2.4, 2.4, 2.0),
        (9.1, -9.8, 1.0, 2.4, 2.2, 2.0),
        (9.1, -2.8, 1.0, 2.4, 2.6, 2.0),
        (9.1, 6.8, 1.0, 2.4, 2.4, 2.0),
    ]
    for cx, cy, cz, sx, sy, sz in cargo_stacks:
        b.add_box(mat_gold, (cx, cy, cz), (sx, sy, sz), uv_tile=0.45)
        b.add_box(mat_dark, (cx, cy, cz + sz * 0.5 + 0.10), (sx + 0.08, sy + 0.08, 0.20), uv_tile=0.5)
        # Subtle glowing contraband seal tag facing inward
        inward = 1.0 if cx < 0 else -1.0
        b.add_box(mat_amber_glow, (cx + inward * (sx * 0.5 + 0.03), cy, cz + 0.32), (0.06, 0.55, 0.18))

    b.export_glb(out_path)


if __name__ == "__main__":
    import argparse

    root = Path(__file__).resolve().parent.parent
    ap = argparse.ArgumentParser(description="Build Exchange Supply Frigate Cargo Bay PBR GLB")
    ap.add_argument("--out-dir", type=Path, default=root / "pack" / "models", help="Output directory for .glb files")
    args = ap.parse_args()
    build_exchange_cargo_bay(args.out_dir / "pr_exc_cargo_bay.glb")
