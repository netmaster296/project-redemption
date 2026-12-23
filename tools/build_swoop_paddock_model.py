#!/usr/bin/env python3
"""
Procedural Cook-Torrance PBR glTF 2.0 (.glb) generator for the Walkable Alien Swoop Pit Paddock
(`pr_swoop_paddock.glb`) placed at the launch bay of `211tel`, `371nar`, and `510ond`.

Clean-room procedural geometry (18 m x 26 m durasteel pit deck, checkered start-line strip,
glowing cyan/amber guide rails, mechanic workbenches, diagnostic light stanchions, and overhead
launch gantry), zero copyrighted assets.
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
        self.meshes: list[tuple[int, np.ndarray, np.ndarray, np.ndarray]] = []

    def add_material(
        self,
        name: str,
        base_color: tuple[float, float, float, float],
        metallic: float = 0.45,
        roughness: float = 0.48,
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
    ) -> None:
        hx, hy, hz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5
        faces = [
            ([(-hx, -hy, hz), (hx, -hy, hz), (hx, hy, hz), (-hx, hy, hz)], (0, 0, 1)),
            ([(-hx, hy, -hz), (hx, hy, -hz), (hx, -hy, -hz), (-hx, -hy, -hz)], (0, 0, -1)),
            ([(-hx, -hy, -hz), (hx, -hy, -hz), (hx, -hy, hz), (-hx, -hy, hz)], (0, -1, 0)),
            ([(hx, hy, -hz), (-hx, hy, -hz), (-hx, hy, hz), (hx, hy, hz)], (0, 1, 0)),
            ([(hx, -hy, -hz), (hx, hy, -hz), (hx, hy, hz), (hx, -hy, hz)], (1, 0, 0)),
            ([(-hx, hy, -hz), (-hx, -hy, -hz), (-hx, -hy, hz), (-hx, hy, hz)], (-1, 0, 0)),
        ]
        cy, sy = math.cos(yaw), math.sin(yaw)
        R = np.array([[cy, -sy, 0], [sy, cy, 0], [0, 0, 1]], dtype=np.float32)
        c = np.array(center, dtype=np.float32)
        pos_list, nrm_list, idx_list = [], [], []
        base = 0
        for corners, nrm in faces:
            p = (np.array(corners, dtype=np.float32) @ R.T) + c
            n = np.array(nrm, dtype=np.float32) @ R.T
            pos_list.append(p)
            nrm_list.append(np.tile(n, (4, 1)))
            idx_list.extend([base, base + 1, base + 2, base, base + 2, base + 3])
            base += 4
        self.meshes.append(
            (mat, self._to_gltf(np.vstack(pos_list)), self._to_gltf(np.vstack(nrm_list)), np.array(idx_list, dtype=np.uint32))
        )

    def export_glb(self, out_path: Path) -> None:
        by_mat: dict[int, list[tuple[np.ndarray, np.ndarray, np.ndarray]]] = {}
        for mat, pos, nrm, idx in self.meshes:
            by_mat.setdefault(mat, []).append((pos, nrm, idx))

        bin_chunks = bytearray()
        buffer_views, accessors, primitives = [], [], []

        def push_buf(raw: bytes, target: int) -> int:
            while len(bin_chunks) % 4 != 0:
                bin_chunks.append(0)
            off = len(bin_chunks)
            bin_chunks.extend(raw)
            bv = len(buffer_views)
            buffer_views.append({"buffer": 0, "byteOffset": off, "byteLength": len(raw), "target": target})
            return bv

        for mat, parts in sorted(by_mat.items()):
            all_pos, all_nrm, all_idx = [], [], []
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
            accessors.append({
                "bufferView": bv_pos, "componentType": 5126, "count": len(pos_arr), "type": "VEC3",
                "min": pos_arr.min(axis=0).tolist(), "max": pos_arr.max(axis=0).tolist(),
            })
            acc_nrm = len(accessors)
            accessors.append({"bufferView": bv_nrm, "componentType": 5126, "count": len(nrm_arr), "type": "VEC3"})
            acc_idx = len(accessors)
            accessors.append({"bufferView": bv_idx, "componentType": 5125, "count": len(idx_arr), "type": "SCALAR"})

            primitives.append({"attributes": {"POSITION": acc_pos, "NORMAL": acc_nrm}, "indices": acc_idx, "material": mat})

        while len(bin_chunks) % 4 != 0:
            bin_chunks.append(0)

        gltf = {
            "asset": {"version": "2.0", "generator": "Project Redemption Swoop Paddock Builder"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"name": "pr_swoop_paddock", "mesh": 0}],
            "meshes": [{"name": "pr_swoop_paddock", "primitives": primitives}],
            "materials": self.materials,
            "bufferViews": buffer_views,
            "accessors": accessors,
            "buffers": [{"byteLength": len(bin_chunks)}],
        }
        json_bytes = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
        while len(json_bytes) % 4 != 0:
            json_bytes += b" "

        total_len = 12 + 8 + len(json_bytes) + 8 + len(bin_chunks)
        header = struct.pack("<III", 0x46546C67, 2, total_len)
        j_hdr = struct.pack("<II", len(json_bytes), 0x4E4F534A)
        b_hdr = struct.pack("<II", len(bin_chunks), 0x004E4942)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_bytes(header + j_hdr + json_bytes + b_hdr + bin_chunks)
        print(f"Wrote {out_path} ({total_len:,} bytes, {len(primitives)} prims)")


def build_paddock(out_path: Path) -> None:
    b = GlbBuilder()
    deck_dark = b.add_material("deck_durasteel", (0.14, 0.16, 0.20, 1.0), metallic=0.65, roughness=0.45)
    deck_plate = b.add_material("deck_grate", (0.20, 0.23, 0.28, 1.0), metallic=0.72, roughness=0.38)
    trim_steel = b.add_material("pit_steel", (0.34, 0.38, 0.44, 1.0), metallic=0.78, roughness=0.34)
    bay_amber = b.add_material("bay_amber", (0.95, 0.56, 0.14, 1.0), metallic=0.25, roughness=0.45)
    glow_cyan = b.add_material("glow_cyan", (0.14, 0.88, 1.0, 1.0), metallic=0.0, roughness=0.2, emissive=(0.14, 0.88, 1.0))
    glow_gold = b.add_material("glow_gold", (1.0, 0.72, 0.18, 1.0), metallic=0.0, roughness=0.2, emissive=(1.0, 0.72, 0.18))
    check_white = b.add_material("check_white", (0.92, 0.94, 0.96, 1.0), metallic=0.1, roughness=0.35, emissive=(0.25, 0.27, 0.30))

    # Main 18 m x 26 m walkable durasteel launch deck (top at z = -0.02 so feet sit cleanly on floor!)
    b.add_box(deck_dark, (0.0, 0.0, -0.32), (18.4, 26.4, 0.60))
    # Center raised launch runway strip leading toward the start line (+Y)
    b.add_box(deck_plate, (0.0, 1.0, -0.01), (6.2, 23.0, 0.04))

    # Glowing side lane strips along runway
    for sx in (-3.25, 3.25):
        b.add_box(glow_cyan, (sx, 1.0, 0.01), (0.16, 22.8, 0.03))
    # Checkered Start/Launch Line at y = +9.5 (right in front of parked Ebon Hawk swoop!)
    for i in range(10):
        x = -2.7 + i * 0.60
        mat = check_white if i % 2 == 0 else deck_dark
        b.add_box(mat, (x, 9.5, 0.02), (0.58, 0.60, 0.03))
        mat2 = deck_dark if i % 2 == 0 else check_white
        b.add_box(mat2, (x, 10.1, 0.02), (0.58, 0.60, 0.03))

    # Side perimeter safety rails (left x = -8.9, right x = +8.9) + rear rail (y = -12.9)
    for sx in (-8.9, 8.9):
        b.add_box(trim_steel, (sx, 0.0, 0.55), (0.28, 25.8, 1.10))
        b.add_box(glow_gold, (sx, 0.0, 1.14), (0.34, 25.6, 0.10))
        # Vertical stanchions + overhead pit light fixtures
        for py in (-10.0, -3.5, 3.5, 10.0):
            b.add_box(trim_steel, (sx, py, 2.3), (0.45, 0.45, 4.6))
            b.add_box(glow_cyan, (sx * 0.94, py, 4.3), (0.6, 1.4, 0.18))
    # Rear barrier wall with exit archway framing
    for rx in (-5.8, 5.8):
        b.add_box(trim_steel, (rx, -12.9, 0.70), (6.4, 0.35, 1.40))
        b.add_box(glow_gold, (rx, -12.9, 1.44), (6.2, 0.40, 0.10))

    # Pit-Bay Mechanic Tool Crates & Repulsor Jack Stands (tucked neatly at outer edges x = +/-7.2)
    for px, py in [(-7.4, 2.5), (-7.4, -4.5), (7.4, 2.5), (7.4, -4.5)]:
        b.add_box(bay_amber, (px, py, 0.48), (1.3, 2.2, 0.96))
        b.add_box(trim_steel, (px, py, 1.00), (1.36, 2.26, 0.10))

    # Overhead Start-Line Launch Gantry Arch at y = +11.2!
    for gx in (-5.6, 5.6):
        b.add_box(trim_steel, (gx, 11.2, 2.9), (0.75, 0.85, 5.8))
        b.add_box(glow_gold, (gx, 10.75, 2.9), (0.20, 0.12, 5.2))
    b.add_box(trim_steel, (0.0, 11.2, 5.65), (12.2, 1.10, 0.95))
    b.add_box(glow_cyan, (0.0, 10.62, 5.65), (10.6, 0.14, 0.38))
    # 3 glowing starting lights hanging under gantry!
    for lx in (-2.0, 0.0, 2.0):
        b.add_box(glow_gold, (lx, 10.62, 5.05), (0.75, 0.24, 0.32))

    b.export_glb(out_path)


if __name__ == "__main__":
    out = Path(r"C:\Users\Jack\project-redemption\engine\target\release\pack\models\pr_swoop_paddock.glb")
    build_paddock(out)
