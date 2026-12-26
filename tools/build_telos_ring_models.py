#!/usr/bin/env python3
"""
Procedural Cook-Torrance PBR glTF 2.0 (.glb) generator for Telos Cantina (`207tel`) Dueling Ring
with embedded 512x512 brushed-metal, diamond-grate, weathered Citadel bulkhead, and live
holographic duel-feed viewscreen PNG textures!

Generates:
  1. `pr_tel_ring_room.glb`: Brand-new adjoining North Citadel Station Dueling Ring Hall styled
     1:1 after `207tel` Cantina / Swoop Lounge architecture (textured dark steel diamond-grate
     floor, weathered pale teal-slate paneled bulkheads, riveted warm ochre-gold wainscoting,
     overhead suspended teal-slate light-canopy trusses with cyan diffusers, central octagonal
     fighting mat with glowing boundary ring, and 4 tilted gold-bezel Patron Holo-Viewscreens
     displaying live arena schematics & scanlines).
  2. `pr_ring_door.glb`: True 45-degree chamfered octagonal Citadel Station ochre-gold archway &
     weathered teal-slate / olive-gold blast door with glowing cyan keypad & twin vent grilles
     (crafted to sit seamlessly next to vanilla `207tel` Citadel Station doors).
  3. `pr_ring_screen.glb`: Sleek ochre-gold Patron Holo-Viewscreen Monitor with live arena radar
     and odds-ticker holographic display.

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


def make_citadel_panel_tex(
    base_rgb: tuple[int, int, int],
    seam_rgb: tuple[int, int, int],
    accent_rgb: tuple[int, int, int],
    size: int = 512,
    grate: bool = False,
) -> bytes:
    """Generates a 2005 KOTOR II Citadel Station brushed weathered steel panel texture."""
    rng = np.random.default_rng(sum(base_rgb) * 131 + (77 if grate else 13))
    arr = np.zeros((size, size, 3), dtype=np.float32)
    arr[:, :, 0] = base_rgb[0]
    arr[:, :, 1] = base_rgb[1]
    arr[:, :, 2] = base_rgb[2]

    # Subtle anisotropic horizontal brushed-metal streaks + organic grime gradient
    row_noise = rng.normal(0.0, 5.5, (size, 1, 1))
    fine_noise = rng.normal(0.0, 4.5, (size, size, 1))
    y_grad = np.linspace(-10.0, 8.0, size, dtype=np.float32).reshape(size, 1, 1)
    arr = np.clip(arr + row_noise + fine_noise + y_grad, 0, 255)
    img = Image.fromarray(arr.astype(np.uint8), mode="RGB")
    dr = ImageDraw.Draw(img)

    if grate:
        # 207tel dark industrial square-grid steel floor grating
        step = 64
        for k in range(0, size, step):
            dr.rectangle([k, 0, k + 7, size - 1], fill=accent_rgb)
            dr.rectangle([0, k, size - 1, k + 7], fill=accent_rgb)
            dr.line([(k + 8, 0), (k + 8, size - 1)], fill=seam_rgb, width=2)
            dr.line([(0, k + 8), (size - 1, k + 8)], fill=seam_rgb, width=2)
            # Subtle interior cross-tread diamonds
            for m in range(0, size, step):
                cx, cy = k + step // 2, m + step // 2
                dr.rectangle([k + 14, m + 14, k + step - 10, m + step - 10], outline=seam_rgb, width=1)
                dr.line([(cx - 10, cy), (cx + 10, cy)], fill=seam_rgb, width=1)
                dr.line([(cx, cy - 10), (cx, cy + 10)], fill=seam_rgb, width=1)
    else:
        # Authentic KOTOR II stepped Citadel bulkhead seam lines + corner bolts + wear edge highlight
        for y in (16, 172, 340, 496):
            dr.line([(0, y), (size - 1, y)], fill=seam_rgb, width=4)
            dr.line([(0, y + 4), (size - 1, y + 4)], fill=accent_rgb, width=1)
        for x in (16, 256, 496):
            dr.line([(x, 0), (x, size - 1)], fill=seam_rgb, width=4)
            dr.line([(x + 4, 0), (x + 4, size - 1)], fill=accent_rgb, width=1)
        # Signature Citadel Station stepped tech-line cutout motifs
        for ox in (48, 288):
            dr.line([(ox, 44), (ox + 140, 44), (ox + 168, 72), (ox + 168, 148)], fill=seam_rgb, width=3)
            dr.line([(ox, 204), (ox + 176, 204), (ox + 176, 308), (ox + 28, 308)], fill=seam_rgb, width=3)
            dr.rectangle([ox + 18, 224, ox + 78, 256], outline=accent_rgb, width=2)
            # Corner rivets
            for rx in (ox - 12, ox + 176):
                for ry in (30, 158, 190, 324, 360, 480):
                    dr.ellipse([rx - 3, ry - 3, rx + 3, ry + 3], fill=seam_rgb, outline=accent_rgb)

    return _png_bytes(img)


def make_viewscreen_tex(size: int = 512) -> bytes:
    """Generates a KOTOR I Taris / KOTOR II Citadel Live Dueling Ring Holo-Viewscreen texture."""
    img = Image.new("RGB", (size, size), (6, 28, 44))
    dr = ImageDraw.Draw(img)

    # Subtle dark holographic scanlines
    for y in range(0, size, 4):
        shade = (8, 42, 66) if (y % 8 == 0) else (5, 24, 38)
        dr.line([(0, y), (size - 1, y)], fill=shade, width=2)

    # Outer cyan HUD frame + warm amber header strip
    dr.rectangle([14, 14, size - 14, size - 14], outline=(48, 228, 255), width=4)
    dr.rectangle([22, 22, size - 22, 74], fill=(24, 72, 98), outline=(245, 172, 46), width=3)
    # Amber segmented odds-ticker blocks across top header
    for bx in range(36, size - 56, 36):
        col = (250, 182, 48) if ((bx // 36) % 3 != 0) else (64, 240, 255)
        dr.rectangle([bx, 36, bx + 22, 58], fill=col)

    # Center octagonal dueling arena radar schematic!
    cx, cy = size // 2, size // 2 + 24
    for r, col, w in [(138, (32, 186, 224), 4), (104, (245, 172, 46), 3), (44, (72, 242, 255), 3)]:
        pts = [
            (cx + r * math.cos(a), cy + r * math.sin(a))
            for a in [(i + 0.5) * math.tau / 8.0 for i in range(8)]
        ]
        dr.polygon(pts, outline=col, width=w)
    dr.line([(cx - 135, cy), (cx + 135, cy)], fill=(28, 128, 162), width=2)
    dr.line([(cx, cy - 135), (cx, cy + 135)], fill=(28, 128, 162), width=2)

    # Two fighter corner telemetry blips (Cyan Challenger vs Amber Defender!)
    dr.ellipse([cx - 72, cy - 18, cx - 36, cy + 18], fill=(60, 242, 255), outline=(220, 252, 255), width=3)
    dr.ellipse([cx + 36, cy - 18, cx + 72, cy + 18], fill=(252, 162, 38), outline=(255, 232, 180), width=3)

    # Side telemetry vitality bars & waveform lines
    for i in range(6):
        y = 104 + i * 24
        w_l = 42 + ((i * 19) % 44)
        w_r = 42 + (((i + 2) * 23) % 44)
        dr.rectangle([30, y, 30 + w_l, y + 12], fill=(42, 222, 255))
        dr.rectangle([size - 30 - w_r, y, size - 30, y + 12], fill=(248, 168, 44))

    # Bottom status bar
    dr.rectangle([24, size - 68, size - 24, size - 26], fill=(12, 54, 78), outline=(56, 230, 255), width=2)
    for bx in range(38, size - 48, 22):
        h = 10 + ((bx * 7) % 22)
        dr.rectangle([bx, size - 32 - h, bx + 12, size - 32], fill=(62, 238, 255))

    return _png_bytes(img)


class GlbBuilder:
    def __init__(self) -> None:
        self.materials: list[dict] = []
        self.images: list[bytes] = []
        self.textures: list[dict] = []
        # (mat_idx, pos, nrm, uv, idx)
        self.meshes: list[tuple[int, np.ndarray, np.ndarray, np.ndarray, np.ndarray]] = []

    def add_texture(self, png_bytes: bytes) -> int:
        img_idx = len(self.images)
        self.images.append(png_bytes)
        tex_idx = len(self.textures)
        self.textures.append({"source": img_idx})
        return tex_idx

    def add_material(
        self,
        name: str,
        base_color: tuple[float, float, float, float],
        metallic: float = 0.4,
        roughness: float = 0.5,
        emissive: tuple[float, float, float] | None = None,
        base_tex: int | None = None,
        emissive_tex: int | None = None,
    ) -> int:
        pbr: dict = {
            "baseColorFactor": list(base_color),
            "metallicFactor": metallic,
            "roughnessFactor": roughness,
        }
        if base_tex is not None:
            pbr["baseColorTexture"] = {"index": base_tex}
        m: dict = {
            "name": name,
            "pbrMetallicRoughness": pbr,
            "doubleSided": True,
        }
        if emissive is not None:
            m["emissiveFactor"] = list(emissive)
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
        uv_tile: float = 0.5,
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
        R_r = np.array([[cr, 0, sr], [0, 1, 0], [-sr, 0, cr]], dtype=np.float32)  # roll around Y
        R_p = np.array([[1, 0, 0], [0, cp, -sp], [0, sp, cp]], dtype=np.float32)  # pitch around X
        R_y = np.array([[cy, -sy_r, 0], [sy_r, cy, 0], [0, 0, 1]], dtype=np.float32)  # yaw around Z
        R = R_y @ R_p @ R_r
        c = np.array(center, dtype=np.float32)

        pos_list = []
        nrm_list = []
        uv_list = []
        idx_list = []
        base = 0
        for corners, nrm, fu, fv in faces:
            p = (np.array(corners, dtype=np.float32) @ R.T) + c
            n = np.array(nrm, dtype=np.float32) @ R.T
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

    def add_oct_ring(
        self,
        mat: int,
        r_inner: float,
        r_outer: float,
        z0: float,
        z1: float,
        sides: int = 8,
    ) -> None:
        for i in range(sides):
            a0 = (i + 0.5) * (2.0 * math.pi / sides)
            a1 = (i + 1.5) * (2.0 * math.pi / sides)
            am = 0.5 * (a0 + a1)
            rm = 0.5 * (r_inner + r_outer)
            thick = max(r_outer - r_inner, 0.05)
            seg_len = 2.0 * r_outer * math.tan(math.pi / sides) + 0.08
            cx = rm * math.cos(am)
            cy = rm * math.sin(am)
            cz = 0.5 * (z0 + z1)
            self.add_box(mat, (cx, cy, cz), (thick, seg_len, z1 - z0), yaw=am)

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

            bv_pos = push_buf(pos_arr.tobytes(), 34962)
            bv_nrm = push_buf(nrm_arr.tobytes(), 34962)
            bv_uv = push_buf(uv_arr.tobytes(), 34962)
            bv_idx = push_buf(idx_arr.tobytes(), 34963)

            acc_pos = len(accessors)
            accessors.append(
                {
                    "bufferView": bv_pos,
                    "componentType": 5126,
                    "count": len(pos_arr),
                    "type": "VEC3",
                    "min": pos_arr.min(axis=0).tolist(),
                    "max": pos_arr.max(axis=0).tolist(),
                }
            )
            acc_nrm = len(accessors)
            accessors.append(
                {"bufferView": bv_nrm, "componentType": 5126, "count": len(nrm_arr), "type": "VEC3"}
            )
            acc_uv = len(accessors)
            accessors.append(
                {"bufferView": bv_uv, "componentType": 5126, "count": len(uv_arr), "type": "VEC2"}
            )
            acc_idx = len(accessors)
            accessors.append(
                {"bufferView": bv_idx, "componentType": 5125, "count": len(idx_arr), "type": "SCALAR"}
            )
            primitives.append(
                {
                    "attributes": {"POSITION": acc_pos, "NORMAL": acc_nrm, "TEXCOORD_0": acc_uv},
                    "indices": acc_idx,
                    "material": mat,
                }
            )

        while len(bin_chunks) % 4 != 0:
            bin_chunks.append(0)

        gltf: dict = {
            "asset": {"version": "2.0", "generator": "Project Redemption Citadel Ring Builder v2"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"name": out_path.stem, "mesh": 0}],
            "meshes": [{"name": out_path.stem, "primitives": primitives}],
            "materials": self.materials,
            "buffers": [{"byteLength": len(bin_chunks)}],
            "bufferViews": buffer_views,
            "accessors": accessors,
        }
        if gltf_images:
            gltf["images"] = gltf_images
            gltf["textures"] = self.textures
        json_bytes = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
        while len(json_bytes) % 4 != 0:
            json_bytes += b" "

        total_len = 12 + 8 + len(json_bytes) + 8 + len(bin_chunks)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        with out_path.open("wb") as f:
            f.write(struct.pack("<III", 0x46546C67, 2, total_len))
            f.write(struct.pack("<II", len(json_bytes), 0x4E4F534A))
            f.write(json_bytes)
            f.write(struct.pack("<II", len(bin_chunks), 0x004E4942))
            f.write(bin_chunks)
        print(f"Wrote {out_path} ({total_len} bytes, {len(primitives)} materials, {len(gltf_images)} PNGs)")


def build_telos_ring_room(out_path: Path) -> None:
    """Builds the textured adjoining North Citadel Station Dueling Ring Chamber (207tel style)."""
    b = GlbBuilder()
    t_grate = b.add_texture(make_citadel_panel_tex((42, 48, 56), (20, 24, 28), (74, 84, 94), grate=True))
    t_teal = b.add_texture(make_citadel_panel_tex((78, 106, 112), (38, 52, 56), (112, 144, 150)))
    t_ochre = b.add_texture(make_citadel_panel_tex((128, 98, 46), (62, 46, 20), (168, 132, 66)))
    t_mat = b.add_texture(make_citadel_panel_tex((54, 68, 78), (28, 36, 44), (86, 108, 120)))
    t_screen = b.add_texture(make_viewscreen_tex())

    m_floor = b.add_material("tel_grate_dark", (0.85, 0.88, 0.92, 1.0), metallic=0.68, roughness=0.42, base_tex=t_grate)
    m_mat = b.add_material("tel_dueling_mat", (0.90, 0.94, 0.96, 1.0), metallic=0.38, roughness=0.52, base_tex=t_mat)
    m_teal = b.add_material("tel_teal_slate", (0.88, 0.92, 0.92, 1.0), metallic=0.40, roughness=0.48, base_tex=t_teal)
    m_teal_hi = b.add_material("tel_teal_canopy", (0.96, 1.0, 1.0, 1.0), metallic=0.36, roughness=0.42, base_tex=t_teal)
    m_ochre = b.add_material("tel_ochre_trim", (0.94, 0.90, 0.82, 1.0), metallic=0.48, roughness=0.44, base_tex=t_ochre)
    m_rib = b.add_material("tel_gunmetal", (0.12, 0.15, 0.18, 1.0), metallic=0.80, roughness=0.34)
    m_cyan = b.add_material("tel_cyan_glow", (0.20, 0.90, 1.0, 1.0), metallic=0.10, roughness=0.18, emissive=(0.24, 0.88, 1.0))
    m_amber = b.add_material("tel_amber_glow", (0.96, 0.68, 0.22, 1.0), metallic=0.45, roughness=0.28, emissive=(0.76, 0.48, 0.12))
    m_screen = b.add_material(
        "tel_viewscreen",
        (1.0, 1.0, 1.0, 1.0),
        metallic=0.05,
        roughness=0.14,
        emissive=(0.82, 0.94, 1.0),
        base_tex=t_screen,
        emissive_tex=t_screen,
    )
    m_ceil = b.add_material("tel_ceiling", (0.10, 0.13, 0.16, 1.0), metallic=0.62, roughness=0.50)

    # 1. Textured square-grate dark steel floor deck
    b.add_box(m_floor, (0.0, 0.0, -0.18), (14.4, 14.4, 0.32), uv_tile=0.45)

    # 2. Central octagonal fighting mat + cyan/ochre boundary ring
    b.add_box(m_mat, (0.0, 0.0, -0.048), (7.4, 7.4, 0.092), yaw=0.0, uv_tile=0.35)
    b.add_box(m_mat, (0.0, 0.0, -0.048), (7.4, 7.4, 0.092), yaw=math.pi * 0.25, uv_tile=0.35)
    b.add_oct_ring(m_cyan, 3.68, 3.84, 0.0, 0.032, sides=8)
    b.add_oct_ring(m_ochre, 3.85, 4.04, 0.0, 0.055, sides=8)
    b.add_box(m_amber, (0.0, 0.0, 0.008), (6.8, 0.08, 0.014))
    b.add_box(m_amber, (0.0, 0.0, 0.008), (0.08, 6.8, 0.014))
    b.add_oct_ring(m_cyan, 0.85, 0.98, 0.0, 0.018, sides=8)

    # 3. Layered Citadel Station perimeter walls
    wall_r = 6.55
    for side_idx, (wx, wy, sx, sy, inward_dir) in enumerate([
        (0.0, wall_r, 13.6, 0.42, -1.0),
        (0.0, -wall_r, 13.6, 0.42, 1.0),
        (wall_r, 0.0, 0.42, 13.6, -1.0),
        (-wall_r, 0.0, 0.42, 13.6, 1.0),
    ]):
        b.add_box(m_teal, (wx, wy, 2.65), (sx, sy, 5.30), uv_tile=0.32)
        for hz in (1.75, 2.45, 3.15):
            if abs(wy) > 1.0:
                b.add_box(m_rib, (0.0, wy + inward_dir * 0.22, hz), (12.6, 0.06, 0.08))
            else:
                b.add_box(m_rib, (wx + inward_dir * 0.22, 0.0, hz), (0.06, 12.6, 0.08))
        if side_idx == 1:
            for bx in (-4.4, 4.4):
                b.add_box(m_ochre, (bx, -wall_r + 0.45, 0.42), (3.8, 0.72, 0.84), uv_tile=0.40)
                b.add_box(m_rib, (bx, -wall_r + 0.45, 0.86), (3.85, 0.76, 0.06))
        elif abs(wy) > 1.0:
            b.add_box(m_ochre, (0.0, wy + inward_dir * 0.45, 0.42), (12.2, 0.72, 0.84), uv_tile=0.40)
            b.add_box(m_rib, (0.0, wy + inward_dir * 0.45, 0.86), (12.25, 0.76, 0.06))
        else:
            b.add_box(m_ochre, (wx + inward_dir * 0.45, 0.0, 0.42), (0.72, 12.2, 0.84), uv_tile=0.40)
            b.add_box(m_rib, (wx + inward_dir * 0.45, 0.0, 0.86), (0.76, 12.25, 0.06))
        if abs(wy) > 1.0:
            b.add_box(m_teal_hi, (0.0, wy + inward_dir * 0.52, 4.55), (12.8, 0.75, 1.35), pitch=inward_dir * 0.32, uv_tile=0.35)
        else:
            b.add_box(m_teal_hi, (wx + inward_dir * 0.52, 0.0, 4.55), (0.75, 12.8, 1.35), uv_tile=0.35)

    # 4. Chamfered corner pilasters
    for sx in (-1.0, 1.0):
        for sy in (-1.0, 1.0):
            px, py = sx * 6.08, sy * 6.08
            ang = math.atan2(sy, sx)
            b.add_box(m_rib, (px, py, 2.6), (0.75, 0.75, 5.2), yaw=ang)
            b.add_box(m_ochre, (sx * 5.75, sy * 5.75, 2.2), (0.20, 0.48, 4.2), yaw=ang, uv_tile=0.4)
            b.add_box(m_cyan, (sx * 5.62, sy * 5.62, 2.4), (0.06, 0.14, 2.6), yaw=ang)

    # 5. Signature 207tel Suspended Overhead Teal-Slate Light-Canopy Trusses
    b.add_box(m_ceil, (0.0, 0.0, 5.32), (14.4, 14.4, 0.34))
    for cy in (-3.25, 3.25):
        b.add_box(m_teal_hi, (0.0, cy, 4.55), (8.6, 1.15, 0.65), uv_tile=0.35)
        for ex in (-4.05, 4.05):
            b.add_box(m_teal_hi, (ex, cy, 4.35), (0.78, 1.32, 1.05), uv_tile=0.35)
        for rx in (-2.8, -1.4, 0.0, 1.4, 2.8):
            b.add_box(m_rib, (rx, cy, 4.26), (0.18, 1.24, 0.48))
        b.add_box(m_cyan, (0.0, cy, 4.19), (7.2, 0.68, 0.08))
        b.add_box(m_cyan, (0.0, cy + 0.56, 4.46), (7.0, 0.06, 0.24))
        b.add_box(m_cyan, (0.0, cy - 0.56, 4.46), (7.0, 0.06, 0.24))

    b.add_oct_ring(m_rib, 2.10, 2.40, 4.88, 5.14, sides=8)
    b.add_oct_ring(m_cyan, 1.92, 2.12, 4.84, 4.98, sides=8)

    # 6. Four Tilted Gold-Bezel Patron Holo-Viewscreens with LIVE ARENA RADAR graphics!
    for vx, vy, vz, vyaw, vpitch in [
        (0.0, 5.95, 3.05, 0.0, 0.20),
        (5.95, 0.0, 3.05, -math.pi * 0.5, 0.20),
        (-5.95, 0.0, 3.05, math.pi * 0.5, 0.20),
        (0.0, -5.85, 3.70, math.pi, 0.24),
    ]:
        b.add_box(m_ochre, (vx, vy, vz), (3.45, 0.34, 1.65), yaw=vyaw, pitch=vpitch, uv_tile=0.5)
        b.add_box(m_rib, (vx, vy, vz), (3.22, 0.36, 1.42), yaw=vyaw, pitch=vpitch)
        in_x = vx + math.sin(vyaw) * 0.19
        in_y = vy - math.cos(vyaw) * 0.19
        b.add_box(m_screen, (in_x, in_y, vz), (3.02, 0.06, 1.24), yaw=vyaw, pitch=vpitch, uv_fit=True)
        b.add_box(m_amber, (in_x, in_y, vz + 0.68), (3.18, 0.08, 0.10), yaw=vyaw, pitch=vpitch)

    b.export_glb(out_path)


def build_citadel_ring_door(out_path: Path) -> None:
    """True 45-degree chamfered octagonal Citadel Station doorway matching vanilla 207tel doors!"""
    b = GlbBuilder()
    t_ochre = b.add_texture(make_citadel_panel_tex((132, 100, 44), (62, 46, 18), (174, 136, 66)))
    t_teal = b.add_texture(make_citadel_panel_tex((72, 108, 114), (34, 52, 58), (108, 146, 152)))
    t_olive = b.add_texture(make_citadel_panel_tex((96, 106, 56), (48, 54, 26), (132, 144, 78)))
    t_vent = b.add_texture(make_citadel_panel_tex((66, 76, 82), (26, 30, 34), (112, 124, 132), grate=True))

    m_ochre = b.add_material("door_ochre_arch", (0.94, 0.90, 0.82, 1.0), metallic=0.50, roughness=0.42, base_tex=t_ochre)
    m_teal = b.add_material("door_teal_leaf", (0.92, 0.96, 0.96, 1.0), metallic=0.48, roughness=0.42, base_tex=t_teal)
    m_olive = b.add_material("door_olive_inset", (0.92, 0.94, 0.88, 1.0), metallic=0.44, roughness=0.46, base_tex=t_olive)
    m_rib = b.add_material("door_gunmetal", (0.11, 0.14, 0.17, 1.0), metallic=0.82, roughness=0.30)
    m_vent = b.add_material("door_vent_grille", (0.90, 0.94, 0.96, 1.0), metallic=0.72, roughness=0.36, base_tex=t_vent)
    m_cyan = b.add_material("door_cyan_console", (0.18, 0.88, 1.0, 1.0), metallic=0.10, roughness=0.18, emissive=(0.24, 0.88, 1.0))
    m_amber = b.add_material("door_amber_sign", (0.98, 0.68, 0.18, 1.0), metallic=0.45, roughness=0.25, emissive=(0.82, 0.52, 0.12))

    # Compact 2.55 m wide x 2.65 m tall chamfered octagonal archway (fits cleanly beside Swoop Lounge chairs!)
    # Vertical side jambs (0..1.65 m)
    b.add_box(m_ochre, (-1.16, 0.0, 0.85), (0.34, 0.34, 1.70), uv_tile=0.5)
    b.add_box(m_ochre, (1.16, 0.0, 0.85), (0.34, 0.34, 1.70), uv_tile=0.5)
    # True 45-degree chamfered upper octagonal arch shoulders!
    b.add_box(m_ochre, (-0.82, 0.0, 2.02), (0.34, 0.34, 1.02), roll=math.pi * 0.25, uv_tile=0.5)
    b.add_box(m_ochre, (0.82, 0.0, 2.02), (0.34, 0.34, 1.02), roll=-math.pi * 0.25, uv_tile=0.5)
    # Top horizontal lintel
    b.add_box(m_ochre, (0.0, 0.0, 2.38), (1.18, 0.34, 0.34), uv_tile=0.5)

    # Dark recessed inner octagonal trim border
    b.add_box(m_rib, (-0.98, 0.06, 0.84), (0.07, 0.26, 1.66))
    b.add_box(m_rib, (0.98, 0.06, 0.84), (0.07, 0.26, 1.66))
    b.add_box(m_rib, (-0.68, 0.06, 1.92), (0.07, 0.26, 0.90), roll=math.pi * 0.25)
    b.add_box(m_rib, (0.68, 0.06, 1.92), (0.07, 0.26, 0.90), roll=-math.pi * 0.25)
    b.add_box(m_rib, (0.0, 0.06, 2.22), (0.96, 0.26, 0.07))

    # Recessed weathered teal-slate blast door surface & olive-gold angled armor leaves
    b.add_box(m_teal, (0.0, -0.04, 1.12), (2.02, 0.18, 2.22), uv_tile=0.55)
    b.add_box(m_rib, (0.0, 0.07, 1.12), (0.06, 0.05, 2.18))
    b.add_box(m_olive, (-0.54, 0.06, 1.06), (0.68, 0.06, 1.54), uv_tile=0.6)
    b.add_box(m_olive, (0.54, 0.06, 1.06), (0.68, 0.06, 1.54), uv_tile=0.6)
    b.add_box(m_rib, (-0.54, 0.10, 1.06), (0.28, 0.04, 0.15))
    b.add_box(m_rib, (0.54, 0.10, 1.06), (0.28, 0.04, 0.15))

    # Center glowing cyan access console & textured vent grille (twin of ref_207tel_ne.png!)
    b.add_box(m_rib, (0.0, 0.10, 0.92), (0.56, 0.10, 0.84))
    b.add_box(m_cyan, (0.0, 0.16, 1.18), (0.36, 0.04, 0.18))
    b.add_box(m_vent, (0.0, 0.15, 0.74), (0.42, 0.04, 0.30), uv_tile=1.4)

    # Overhead amber dueling-ring header bar + twin vent grilles
    b.add_box(m_amber, (0.0, 0.18, 2.38), (0.96, 0.05, 0.10))
    b.add_box(m_rib, (-0.52, 0.08, 2.74), (0.86, 0.18, 0.34))
    b.add_box(m_vent, (-0.52, 0.18, 2.74), (0.74, 0.04, 0.22), uv_tile=1.2)
    b.add_box(m_rib, (0.52, 0.08, 2.74), (0.86, 0.18, 0.34))
    b.add_box(m_vent, (0.52, 0.18, 2.74), (0.74, 0.04, 0.22), uv_tile=1.2)

    b.export_glb(out_path)


def build_cantina_viewscreen(out_path: Path) -> None:
    """Sleek ochre-gold Patron Holo-Viewscreen Monitor with live arena radar & scanlines."""
    b = GlbBuilder()
    t_ochre = b.add_texture(make_citadel_panel_tex((132, 100, 44), (62, 46, 18), (174, 136, 66)))
    t_screen = b.add_texture(make_viewscreen_tex())

    m_base = b.add_material("screen_pedestal", (0.14, 0.18, 0.21, 1.0), metallic=0.78, roughness=0.34)
    m_ochre = b.add_material("screen_ochre_bezel", (0.94, 0.90, 0.82, 1.0), metallic=0.52, roughness=0.40, base_tex=t_ochre)
    m_holo = b.add_material(
        "screen_holo",
        (1.0, 1.0, 1.0, 1.0),
        metallic=0.05,
        roughness=0.14,
        emissive=(0.82, 0.94, 1.0),
        base_tex=t_screen,
        emissive_tex=t_screen,
    )
    m_gold = b.add_material("screen_accent", (0.98, 0.66, 0.18, 1.0), metallic=0.50, roughness=0.25, emissive=(0.86, 0.54, 0.12))

    b.add_box(m_base, (0.0, 0.0, 0.08), (0.56, 1.48, 0.16))
    b.add_box(m_base, (0.0, -0.52, 0.92), (0.16, 0.16, 1.56))
    b.add_box(m_base, (0.0, 0.52, 0.92), (0.16, 0.16, 1.56))
    b.add_box(m_ochre, (0.0, 0.0, 2.02), (0.20, 1.88, 1.12), uv_tile=0.5)
    b.add_box(m_holo, (0.11, 0.0, 2.02), (0.04, 1.66, 0.90), uv_fit=True)
    b.add_box(m_holo, (-0.11, 0.0, 2.02), (0.04, 1.66, 0.90), uv_fit=True)
    b.add_box(m_gold, (0.0, 0.0, 2.60), (0.24, 1.92, 0.10))

    b.export_glb(out_path)


if __name__ == "__main__":
    import argparse

    repo_root = Path(__file__).resolve().parents[1]
    ap = argparse.ArgumentParser(description="Build Telos Cantina Fighting Ring PBR GLBs")
    ap.add_argument("--out-dir", type=Path, default=repo_root / "pack" / "models", help="Output directory for .glb files")
    args = ap.parse_args()
    build_telos_ring_room(args.out_dir / "pr_tel_ring_room.glb")
    build_citadel_ring_door(args.out_dir / "pr_ring_door.glb")
    build_cantina_viewscreen(args.out_dir / "pr_ring_screen.glb")
