#!/usr/bin/env python3
"""
Procedural Cook-Torrance PBR glTF 2.0 (.glb) generator for Telos Cantina Dueling Ring:
  1. `pr_tel_ring_room.glb`: Enclosed Citadel Station Octagonal Dueling Arena chamber
     (14 m x 14 m, 5.6 m ceiling, ribbed durasteel bulkheads, raised octagonal dueling mat
     with glowing cyan-gold boundary ring, overhead truss floodlight beams, announcer booth
     parapet, and 4 large KOTOR I Taris-style tilted Patron Holo-Viewscreens).
  2. `pr_ring_screen.glb`: Freestanding Cantina Patron Dueling Ring Holo-Viewscreen Monitor
     (metallic Republic Citadel pedestal + glowing cyan/amber holographic fight display)
     for Cantina patrons to watch live matches.

Zero external copyrighted assets; pure clean-room procedural glTF 2.0 geometry (Z-up -> Y-up
glTF convention matching Project Redemption's `tsl-render` glTF loader).
"""

from __future__ import annotations

import json
import math
import struct
from pathlib import Path

import numpy as np


class GlbBuilder:
    def __init__(self) -> None:
        self.materials: list[dict] = []
        self.meshes: list[tuple[int, np.ndarray, np.ndarray, np.ndarray]] = []  # (mat_idx, pos, nrm, idx)

    def add_material(
        self,
        name: str,
        base_color: tuple[float, float, float, float],
        metallic: float = 0.4,
        roughness: float = 0.5,
        emissive: tuple[float, float, float] | None = None,
    ) -> int:
        m: dict = {
            "name": name,
            "pbrMetallicRoughness": {
                "baseColorFactor": list(base_color),
                "metallicFactor": metallic,
                "roughnessFactor": roughness,
            },
            "doubleSided": True,
        }
        if emissive is not None:
            m["emissiveFactor"] = list(emissive)
        idx = len(self.materials)
        self.materials.append(m)
        return idx

    def _to_gltf(self, pts: np.ndarray) -> np.ndarray:
        # Project Redemption world is Z-up; glTF loader converts Y-up -> Z-up (`(x, y, z)_gltf -> (x, -z, y)_world`
        # or direct `(x, z, -y)` inverse). Check: let's match existing `pr_pit_pylon.glb` coordinate convention!
        # Existing pack GLBs use standard glTF Y-up: world (X, Y, Z) <-> glTF (X, Z, -Y).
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
    ) -> None:
        hx, hy, hz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5
        # 6 faces, 4 verts each (world Z-up coordinates)
        faces = [
            ([(-hx, -hy, hz), (hx, -hy, hz), (hx, hy, hz), (-hx, hy, hz)], (0, 0, 1)),
            ([(-hx, hy, -hz), (hx, hy, -hz), (hx, -hy, -hz), (-hx, -hy, -hz)], (0, 0, -1)),
            ([(-hx, -hy, -hz), (hx, -hy, -hz), (hx, -hy, hz), (-hx, -hy, hz)], (0, -1, 0)),
            ([(hx, hy, -hz), (-hx, hy, -hz), (-hx, hy, hz), (hx, hy, hz)], (0, 1, 0)),
            ([(hx, -hy, -hz), (hx, hy, -hz), (hx, hy, hz), (hx, -hy, hz)], (1, 0, 0)),
            ([(-hx, hy, -hz), (-hx, -hy, -hz), (-hx, -hy, hz), (-hx, hy, hz)], (-1, 0, 0)),
        ]
        cy, sy = math.cos(yaw), math.sin(yaw)
        cp, sp = math.cos(pitch), math.sin(pitch)
        # Local rotation: pitch around X, then yaw around Z
        R_p = np.array([[1, 0, 0], [0, cp, -sp], [0, sp, cp]], dtype=np.float32)
        R_y = np.array([[cy, -sy, 0], [sy, cy, 0], [0, 0, 1]], dtype=np.float32)
        R = R_y @ R_p
        c = np.array(center, dtype=np.float32)

        pos_list = []
        nrm_list = []
        idx_list = []
        base = 0
        for corners, nrm in faces:
            p = (np.array(corners, dtype=np.float32) @ R.T) + c
            n = np.array(nrm, dtype=np.float32) @ R.T
            pos_list.append(p)
            nrm_list.append(np.tile(n, (4, 1)))
            idx_list.extend([base, base + 1, base + 2, base, base + 2, base + 3])
            base += 4
        pos = self._to_gltf(np.vstack(pos_list))
        nrm = self._to_gltf(np.vstack(nrm_list))
        self.meshes.append((mat, pos, nrm, np.array(idx_list, dtype=np.uint32)))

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
        # Group by material
        by_mat: dict[int, list[tuple[np.ndarray, np.ndarray, np.ndarray]]] = {}
        for mat, pos, nrm, idx in self.meshes:
            by_mat.setdefault(mat, []).append((pos, nrm, idx))

        bin_chunks = bytearray()
        buffer_views = []
        accessors = []
        primitives = []

        def push_buf(raw: bytes, target: int) -> int:
            while len(bin_chunks) % 4 != 0:
                bin_chunks.append(0)
            off = len(bin_chunks)
            bin_chunks.extend(raw)
            bv = len(buffer_views)
            buffer_views.append(
                {"buffer": 0, "byteOffset": off, "byteLength": len(raw), "target": target}
            )
            return bv

        for mat, parts in sorted(by_mat.items()):
            all_pos = []
            all_nrm = []
            all_idx = []
            v_off = 0
            for pos, nrm, idx in parts:
                all_pos.append(pos)
                all_nrm.append(nrm)
                all_idx.append(idx + v_off)
                v_off += len(pos)
            pos_arr = np.vstack(all_pos).astype(np.float32)
            nrm_arr = np.vstack(all_nrm).astype(np.float32)
            idx_arr = np.concatenate(all_idx).astype(np.uint32)

            bv_pos = push_buf(pos_arr.tobytes(), 34962)
            bv_nrm = push_buf(nrm_arr.tobytes(), 34962)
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
                {
                    "bufferView": bv_nrm,
                    "componentType": 5126,
                    "count": len(nrm_arr),
                    "type": "VEC3",
                }
            )
            acc_idx = len(accessors)
            accessors.append(
                {
                    "bufferView": bv_idx,
                    "componentType": 5125,
                    "count": len(idx_arr),
                    "type": "SCALAR",
                }
            )
            primitives.append(
                {
                    "attributes": {"POSITION": acc_pos, "NORMAL": acc_nrm},
                    "indices": acc_idx,
                    "material": mat,
                }
            )

        while len(bin_chunks) % 4 != 0:
            bin_chunks.append(0)

        gltf = {
            "asset": {"version": "2.0", "generator": "Project Redemption Citadel Ring Builder"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"name": out_path.stem, "mesh": 0}],
            "meshes": [{"name": out_path.stem, "primitives": primitives}],
            "materials": self.materials,
            "buffers": [{"byteLength": len(bin_chunks)}],
            "bufferViews": buffer_views,
            "accessors": accessors,
        }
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
        print(f"Wrote {out_path} ({total_len} bytes, {len(primitives)} materials)")


def build_telos_ring_room(out_path: Path) -> None:
    b = GlbBuilder()
    m_floor = b.add_material("citadel_deck_floor", (0.14, 0.17, 0.22, 1.0), metallic=0.68, roughness=0.42)
    m_mat = b.add_material("dueling_mat", (0.20, 0.23, 0.28, 1.0), metallic=0.35, roughness=0.58)
    m_wall = b.add_material("citadel_bulkhead", (0.18, 0.22, 0.29, 1.0), metallic=0.72, roughness=0.38)
    m_rib = b.add_material("citadel_rib_dark", (0.09, 0.11, 0.15, 1.0), metallic=0.82, roughness=0.30)
    m_cyan = b.add_material("holo_cyan_glow", (0.20, 0.85, 1.0, 1.0), metallic=0.1, roughness=0.2, emissive=(0.18, 0.78, 0.96))
    m_gold = b.add_material("arena_gold_trim", (0.98, 0.66, 0.18, 1.0), metallic=0.6, roughness=0.28, emissive=(0.86, 0.52, 0.12))
    m_screen = b.add_material("patron_viewscreen", (0.14, 0.72, 0.95, 1.0), metallic=0.05, roughness=0.15, emissive=(0.16, 0.68, 0.92))
    m_ceil = b.add_material("citadel_ceiling", (0.08, 0.10, 0.14, 1.0), metallic=0.65, roughness=0.45)

    # Outer deck floor slab (15m x 15m, top flush at z = -0.02 so walkmesh z = 0.0 is clean)
    b.add_box(m_floor, (0.0, 0.0, -0.18), (15.6, 15.6, 0.32))
    # Central fighting circle mat (slightly recessed/beveled at z = -0.005)
    b.add_box(m_mat, (0.0, 0.0, -0.06), (8.6, 8.6, 0.11), yaw=0.0)
    b.add_box(m_mat, (0.0, 0.0, -0.06), (8.6, 8.6, 0.11), yaw=math.pi * 0.25)

    # Glowing KOTOR I Taris-style cyan/gold dueling circle border strip & corner beacons
    b.add_oct_ring(m_cyan, 4.35, 4.55, 0.0, 0.05, sides=8)
    b.add_oct_ring(m_gold, 4.56, 4.72, 0.0, 0.08, sides=8)
    # Center crosshairs / fighting-ring emblem lines
    b.add_box(m_gold, (0.0, 0.0, 0.015), (7.6, 0.10, 0.02))
    b.add_box(m_gold, (0.0, 0.0, 0.015), (0.10, 7.6, 0.02))
    b.add_oct_ring(m_cyan, 0.95, 1.10, 0.0, 0.025, sides=8)

    # Low safety railing posts around outer arena perimeter (r = 5.65m)
    b.add_oct_ring(m_rib, 5.75, 5.95, 0.0, 0.85, sides=8)
    b.add_oct_ring(m_gold, 5.72, 5.98, 0.85, 0.96, sides=8)

    # Enclosed Citadel Station octagonal arena walls (r = 7.2..7.6, height 5.6m)
    b.add_oct_ring(m_wall, 7.15, 7.65, 0.0, 5.6, sides=8)
    # Structural dark durasteel ribs at every octagon corner + horizontal dado bands
    for i in range(8):
        ang = (i + 0.5) * (2.0 * math.pi / 8.0)
        rx = 7.05 * math.cos(ang)
        ry = 7.05 * math.sin(ang)
        b.add_box(m_rib, (rx, ry, 2.8), (0.55, 0.55, 5.6), yaw=ang)
        # Vertical accent light strip on each pillar
        lx = 6.76 * math.cos(ang)
        ly = 6.76 * math.sin(ang)
        b.add_box(m_cyan if i % 2 == 0 else m_gold, (lx, ly, 2.6), (0.08, 0.14, 3.6), yaw=ang)

    # 4 huge tilted KOTOR I Taris-style Patron Holo-Viewscreens high on N/S/E/W arena walls!
    for i in range(4):
        ang = i * (math.pi * 0.5)
        sx = 6.55 * math.cos(ang)
        sy = 6.55 * math.sin(ang)
        # Heavy metallic monitor bezel
        b.add_box(m_rib, (sx, sy, 3.55), (0.34, 4.4, 2.15), yaw=ang)
        # Glowing cyan holo-screen surface facing inward
        ix = 6.36 * math.cos(ang)
        iy = 6.36 * math.sin(ang)
        b.add_box(m_screen, (ix, iy, 3.55), (0.06, 4.05, 1.80), yaw=ang)
        # Gold top header bar ("LIVE DUEL FEED")
        b.add_box(m_gold, (ix, iy, 4.52), (0.14, 4.25, 0.14), yaw=ang)

    # Overhead Citadel floodlight truss canopy & ceiling cap (z = 5.5..5.9)
    b.add_box(m_ceil, (0.0, 0.0, 5.75), (15.8, 15.8, 0.35))
    b.add_box(m_rib, (0.0, 0.0, 5.35), (13.6, 0.45, 0.35))
    b.add_box(m_rib, (0.0, 0.0, 5.35), (0.45, 13.6, 0.35))
    # Central overhead ring floodlight halo
    b.add_oct_ring(m_cyan, 2.4, 2.8, 5.20, 5.38, sides=8)
    b.add_oct_ring(m_gold, 2.8, 3.0, 5.24, 5.42, sides=8)

    b.export_glb(out_path)


def build_cantina_viewscreen(out_path: Path) -> None:
    b = GlbBuilder()
    m_base = b.add_material("screen_pedestal", (0.12, 0.15, 0.20, 1.0), metallic=0.80, roughness=0.32)
    m_frame = b.add_material("screen_bezel", (0.08, 0.10, 0.14, 1.0), metallic=0.85, roughness=0.28)
    m_holo = b.add_material("screen_holo", (0.14, 0.76, 0.98, 1.0), metallic=0.05, roughness=0.15, emissive=(0.16, 0.72, 0.96))
    m_gold = b.add_material("screen_accent", (0.98, 0.64, 0.16, 1.0), metallic=0.5, roughness=0.25, emissive=(0.88, 0.54, 0.12))

    # Grounded pedestal base & twin stanchions
    b.add_box(m_base, (0.0, 0.0, 0.10), (0.85, 2.10, 0.20))
    b.add_box(m_base, (0.0, -0.78, 0.95), (0.24, 0.24, 1.55))
    b.add_box(m_base, (0.0, 0.78, 0.95), (0.24, 0.24, 1.55))
    # Main wide KOTOR I Taris-style widescreen bezel
    b.add_box(m_frame, (0.0, 0.0, 2.05), (0.22, 2.55, 1.48))
    # Dual-sided holographic broadcast display (visible from Cantina seating & bar)
    b.add_box(m_holo, (0.12, 0.0, 2.05), (0.04, 2.30, 1.22))
    b.add_box(m_holo, (-0.12, 0.0, 2.05), (0.04, 2.30, 1.22))
    # Amber odds-ticker header bar & ring status indicator
    b.add_box(m_gold, (0.0, 0.0, 2.82), (0.26, 2.58, 0.12))
    b.add_box(m_gold, (0.14, 0.0, 1.52), (0.05, 1.90, 0.08))
    b.add_box(m_gold, (-0.14, 0.0, 1.52), (0.05, 1.90, 0.08))

    b.export_glb(out_path)


if __name__ == "__main__":
    pack_models = Path(r"C:\Users\Jack\project-redemption\engine\target\release\pack\models")
    build_telos_ring_room(pack_models / "pr_tel_ring_room.glb")
    build_cantina_viewscreen(pack_models / "pr_ring_screen.glb")
