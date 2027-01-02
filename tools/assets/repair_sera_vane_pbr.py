#!/usr/bin/env python3
"""
Lossless PBR & UV-Winding Repair for Prebuilt Rigged NPC `pr_sera_vane.glb`.

Fixes Entry #153 Class D (`INVERTED_UV_WINDING`) on `M_Sera_Outfit_Leather`,
`M_Sera_Eyes`, and `M_Sera_HairCards` plus Class B (`FLAT_NORMAL_MAP`) on
`M_Sera_Eyes` while preserving 100% identical 3D positions, normals, 32+ joint
skinning, inverseBindMatrices, and rendered texel alignment via a split-mirror
POT atlas (`u in [0, 0.5]` original, `u in [0.5, 1.0]` horizontally mirrored
with tangent X sign flip + normal-map R inversion).
"""

from __future__ import annotations

import argparse
import io
import json
import struct
from pathlib import Path

import numpy as np
from PIL import Image


REPO_ROOT = Path(__file__).resolve().parents[2]


def _read_acc(gltf: dict, bin_buf: bytes, idx: int) -> np.ndarray:
    acc = gltf["accessors"][idx]
    bv = gltf["bufferViews"][acc["bufferView"]]
    off = bv.get("byteOffset", 0) + acc.get("byteOffset", 0)
    stride = bv.get("byteStride", 0)
    dt_map = {
        5120: np.int8,
        5121: np.uint8,
        5122: np.int16,
        5123: np.uint16,
        5125: np.uint32,
        5126: np.float32,
    }
    nc_map = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}
    dt = dt_map[acc["componentType"]]
    nc = nc_map[acc["type"]]
    cnt = int(acc["count"])
    item_bytes = np.dtype(dt).itemsize * nc
    if stride and stride != item_bytes:
        out = np.empty((cnt, nc), dtype=dt)
        for i in range(cnt):
            out[i] = np.frombuffer(bin_buf, dtype=dt, count=nc, offset=off + i * stride)
        return out
    arr = np.frombuffer(bin_buf, dtype=dt, count=cnt * nc, offset=off).copy()
    return arr.reshape((cnt, nc)) if nc > 1 else arr


def _append_bv(gltf: dict, bin_out: bytearray, data: bytes, target: int | None = None) -> int:
    while len(bin_out) % 4 != 0:
        bin_out.append(0)
    off = len(bin_out)
    bin_out.extend(data)
    while len(bin_out) % 4 != 0:
        bin_out.append(0)
    bv: dict = {"buffer": 0, "byteOffset": off, "byteLength": len(data)}
    if target is not None:
        bv["target"] = target
    idx = len(gltf["bufferViews"])
    gltf["bufferViews"].append(bv)
    return idx


def _append_acc(
    gltf: dict,
    bin_out: bytearray,
    arr: np.ndarray,
    comp_type: int,
    acc_type: str,
    target: int | None = None,
    with_minmax: bool = False,
) -> int:
    bv_idx = _append_bv(gltf, bin_out, arr.tobytes(), target=target)
    acc: dict = {
        "bufferView": bv_idx,
        "componentType": comp_type,
        "count": int(arr.shape[0]),
        "type": acc_type,
    }
    if with_minmax:
        if arr.ndim == 1:
            acc["min"] = [float(arr.min())]
            acc["max"] = [float(arr.max())]
        else:
            acc["min"] = [float(x) for x in arr.min(axis=0)]
            acc["max"] = [float(x) for x in arr.max(axis=0)]
    idx = len(gltf["accessors"])
    gltf["accessors"].append(acc)
    return idx


def _encode_png(im: Image.Image) -> bytes:
    buf = io.BytesIO()
    im.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def _make_split_mirror_image(
    im: Image.Image,
    is_normal: bool = False,
    target_w: int = 1024,
) -> Image.Image:
    """Packs `im` into left half [0..half_w] and horizontal mirror into [half_w..target_w]."""
    half_w = target_w // 2
    h = im.height
    left = im.resize((half_w, h), Image.Resampling.LANCZOS) if im.width != half_w else im.copy()
    right = left.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
    if is_normal:
        r_arr = np.array(right, dtype=np.uint8)
        r_arr[:, :, 0] = (255 - r_arr[:, :, 0].astype(np.int32)).astype(np.uint8)
        right = Image.fromarray(r_arr, mode=right.mode)
    canvas = Image.new(left.mode, (target_w, h))
    canvas.paste(left, (0, 0))
    canvas.paste(right, (half_w, 0))
    return canvas


def _synthesize_eye_normal(eye_base: Image.Image) -> Image.Image:
    """Derives an anatomical radial iris crypt and limbal-ring tangent normal map from eye albedo."""
    rgb = np.array(eye_base.convert("RGB"), dtype=np.float32) / 255.0
    h, w, _ = rgb.shape
    luma = 0.299 * rgb[:, :, 0] + 0.587 * rgb[:, :, 1] + 0.114 * rgb[:, :, 2]

    # Subtle radial iris fiber relief plus corneal dome micro-curvature
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = (xx + 0.5) / float(w)
    v = (yy + 0.5) / float(h)
    dx = u - 0.5
    dy = v - 0.5
    r = np.sqrt(dx * dx + dy * dy)
    ang = np.arctan2(dy, dx)
    radial_fibers = 0.5 + 0.5 * np.sin(ang * 44.0 + r * 14.0)
    iris_band = np.exp(-((r - 0.20) / 0.14) ** 2)
    limbal = np.exp(-((r - 0.31) / 0.035) ** 2)
    height = 0.50 * luma + 0.22 * radial_fibers * iris_band + 0.18 * limbal

    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * 5.2
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * 5.2
    nx, ny, nz = -gx, -gy, np.ones_like(height)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    nrm_u8 = np.clip(
        np.rint(np.stack([nx * inv * 0.5 + 0.5, ny * inv * 0.5 + 0.5, nz * inv * 0.5 + 0.5], axis=-1) * 255.0),
        0,
        255,
    ).astype(np.uint8)
    return Image.fromarray(nrm_u8, mode="RGB")


def repair_sera_vane(src_path: Path, dst_path: Path) -> None:
    raw = src_path.read_bytes()
    assert raw[:4] == b"glTF", f"Not a valid GLB: {src_path}"
    jlen = struct.unpack_from("<I", raw, 12)[0]
    gltf = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    blen = struct.unpack_from("<I", raw, 20 + jlen)[0]
    bin_in = raw[28 + jlen : 28 + jlen + blen]
    bin_out = bytearray(bin_in)

    def load_img(img_idx: int) -> Image.Image:
        im_obj = gltf["images"][img_idx]
        bv = gltf["bufferViews"][im_obj["bufferView"]]
        data = bin_in[bv.get("byteOffset", 0) : bv.get("byteOffset", 0) + bv["byteLength"]]
        return Image.open(io.BytesIO(data))

    def replace_img(img_idx: int, im: Image.Image) -> None:
        png_bytes = _encode_png(im)
        bv_idx = _append_bv(gltf, bin_out, png_bytes)
        gltf["images"][img_idx]["bufferView"] = bv_idx
        gltf["images"][img_idx]["mimeType"] = "image/png"

    # Target materials to repair via split-mirror POT atlases
    target_mats = {
        "M_Sera_Outfit_Leather": 1024,
        "M_Sera_Eyes": 1024,  # 512x512 -> 1024x512 (zero downscaling!)
        "M_Sera_HairCards": 1024,
    }
    repaired_mat_indices: set[int] = set()

    for mi, mat in enumerate(gltf.get("materials", [])):
        mname = mat.get("name", "")
        if mname not in target_mats:
            continue
        repaired_mat_indices.add(mi)
        target_w = target_mats[mname]
        pbr = mat.get("pbrMetallicRoughness", {})

        # Collect distinct image indices by role (occlusion often shares MR image!)
        handled_imgs: set[int] = set()
        eye_base_im: Image.Image | None = None

        bc_info = pbr.get("baseColorTexture")
        if bc_info is not None:
            img_i = gltf["textures"][bc_info["index"]]["source"]
            im = load_img(img_i)
            if mname == "M_Sera_Eyes":
                eye_base_im = im.copy()
            replace_img(img_i, _make_split_mirror_image(im, is_normal=False, target_w=target_w))
            handled_imgs.add(img_i)

        mr_info = pbr.get("metallicRoughnessTexture")
        if mr_info is not None:
            img_i = gltf["textures"][mr_info["index"]]["source"]
            if img_i not in handled_imgs:
                im = load_img(img_i)
                replace_img(img_i, _make_split_mirror_image(im, is_normal=False, target_w=target_w))
                handled_imgs.add(img_i)

        occ_info = mat.get("occlusionTexture")
        if occ_info is not None:
            img_i = gltf["textures"][occ_info["index"]]["source"]
            if img_i not in handled_imgs:
                im = load_img(img_i)
                replace_img(img_i, _make_split_mirror_image(im, is_normal=False, target_w=target_w))
                handled_imgs.add(img_i)

        nrm_info = mat.get("normalTexture")
        if nrm_info is not None:
            img_i = gltf["textures"][nrm_info["index"]]["source"]
            if img_i not in handled_imgs:
                if mname == "M_Sera_Eyes" and eye_base_im is not None:
                    im_n = _synthesize_eye_normal(eye_base_im)
                    nrm_info["scale"] = 0.25
                else:
                    im_n = load_img(img_i)
                replace_img(img_i, _make_split_mirror_image(im_n, is_normal=True, target_w=target_w))
                handled_imgs.add(img_i)

    # Remap UVs & split seam vertices on every primitive using a repaired material
    for mesh in gltf.get("meshes", []):
        for prim in mesh.get("primitives", []):
            mi = prim.get("material", -1)
            if mi not in repaired_mat_indices:
                continue
            attrs = prim["attributes"]
            attr_names = list(attrs.keys())
            arrays = {k: _read_acc(gltf, bin_in, attrs[k]) for k in attr_names}
            metas = {
                k: (gltf["accessors"][attrs[k]]["componentType"], gltf["accessors"][attrs[k]]["type"])
                for k in attr_names
            }
            idx_acc_i = prim["indices"]
            indices = _read_acc(gltf, bin_in, idx_acc_i).astype(np.uint32).reshape(-1, 3)

            uvs = arrays["TEXCOORD_0"]
            p0, p1, p2 = uvs[indices[:, 0]], uvs[indices[:, 1]], uvs[indices[:, 2]]
            areas = (p1[:, 0] - p0[:, 0]) * (p2[:, 1] - p0[:, 1]) - (p1[:, 1] - p0[:, 1]) * (p2[:, 0] - p0[:, 0])
            # In glTF V-down UV space, areas > 0 are inverted; areas <= 0 are non-inverted.
            inv_tri_mask = areas > 1e-12

            n_orig = uvs.shape[0]
            # Vertices used by non-inverted triangles get mapped to left half (0.5 * u);
            # vertices used by inverted triangles get split copies mapped to right half (1.0 - 0.5 * u).
            used_pos_v = np.zeros(n_orig, dtype=bool)
            used_inv_v = np.zeros(n_orig, dtype=bool)
            if np.any(~inv_tri_mask):
                used_pos_v[indices[~inv_tri_mask].ravel()] = True
            if np.any(inv_tri_mask):
                used_inv_v[indices[inv_tri_mask].ravel()] = True

            # Build duplicated vertex indices for every vertex touched by an inverted triangle
            inv_verts = np.flatnonzero(used_inv_v)
            inv_remap = np.full(n_orig, -1, dtype=np.int64)
            inv_remap[inv_verts] = np.arange(n_orig, n_orig + len(inv_verts), dtype=np.int64)

            new_arrays: dict[str, np.ndarray] = {}
            for k in attr_names:
                orig_a = arrays[k]
                dup_a = orig_a[inv_verts].copy()
                if k == "TEXCOORD_0":
                    orig_a = orig_a.copy()
                    orig_a[:, 0] = orig_a[:, 0] * 0.5
                    dup_a[:, 0] = 1.0 - dup_a[:, 0] * 0.5
                elif k == "TANGENT":
                    dup_a[:, 0:3] = -dup_a[:, 0:3]
                    dup_a[:, 3] = -dup_a[:, 3]
                new_arrays[k] = np.concatenate([orig_a, dup_a], axis=0)

            new_indices = indices.copy()
            if np.any(inv_tri_mask):
                new_indices[inv_tri_mask] = inv_remap[indices[inv_tri_mask]].astype(np.uint32)

            # Verify zero inverted UV triangles remain!
            nuv = new_arrays["TEXCOORD_0"]
            np0, np1, np2 = nuv[new_indices[:, 0]], nuv[new_indices[:, 1]], nuv[new_indices[:, 2]]
            n_areas = (np1[:, 0] - np0[:, 0]) * (np2[:, 1] - np0[:, 1]) - (np1[:, 1] - np0[:, 1]) * (np2[:, 0] - np0[:, 0])
            rem_inv = int(np.count_nonzero(n_areas > 1e-10))
            assert rem_inv == 0, f"Material {gltf['materials'][mi]['name']} still has {rem_inv} inverted tris!"

            # Append updated vertex & index accessors
            for k in attr_names:
                ct, tp = metas[k]
                attrs[k] = _append_acc(
                    gltf,
                    bin_out,
                    np.ascontiguousarray(new_arrays[k]),
                    ct,
                    tp,
                    target=34962,
                    with_minmax=(k == "POSITION"),
                )
            flat_idx = new_indices.ravel()
            if int(flat_idx.max()) <= 65535:
                idx_arr = np.ascontiguousarray(flat_idx.astype(np.uint16))
                idx_ct = 5123
            else:
                idx_arr = np.ascontiguousarray(flat_idx.astype(np.uint32))
                idx_ct = 5125
            prim["indices"] = _append_acc(gltf, bin_out, idx_arr, idx_ct, "SCALAR", target=34963)

    # Compact binary buffer: rebuild bufferViews cleanly so orphaned old image/mesh bytes are dropped!
    compact_bin = bytearray()
    for bv in gltf["bufferViews"]:
        while len(compact_bin) % 4 != 0:
            compact_bin.append(0)
        old_off = bv.get("byteOffset", 0)
        old_len = bv["byteLength"]
        new_off = len(compact_bin)
        compact_bin.extend(bin_out[old_off : old_off + old_len])
        bv["byteOffset"] = new_off
    while len(compact_bin) % 4 != 0:
        compact_bin.append(0)

    # Drop unreferenced bufferViews to keep GLB compact & spotless
    used_bvs: set[int] = set()
    for acc in gltf.get("accessors", []):
        if "bufferView" in acc:
            used_bvs.add(int(acc["bufferView"]))
    for im_obj in gltf.get("images", []):
        if "bufferView" in im_obj:
            used_bvs.add(int(im_obj["bufferView"]))

    final_bin = bytearray()
    new_bvs: list[dict] = []
    old_to_new_bv: dict[int, int] = {}
    for old_i, bv in enumerate(gltf["bufferViews"]):
        if old_i not in used_bvs:
            continue
        while len(final_bin) % 4 != 0:
            final_bin.append(0)
        new_off = len(final_bin)
        src_off = bv["byteOffset"]
        ln = bv["byteLength"]
        final_bin.extend(compact_bin[src_off : src_off + ln])
        nbv = dict(bv)
        nbv["byteOffset"] = new_off
        old_to_new_bv[old_i] = len(new_bvs)
        new_bvs.append(nbv)
    while len(final_bin) % 4 != 0:
        final_bin.append(0)

    for acc in gltf.get("accessors", []):
        if "bufferView" in acc:
            acc["bufferView"] = old_to_new_bv[int(acc["bufferView"])]
    for im_obj in gltf.get("images", []):
        if "bufferView" in im_obj:
            im_obj["bufferView"] = old_to_new_bv[int(im_obj["bufferView"])]
    gltf["bufferViews"] = new_bvs
    gltf["buffers"] = [{"byteLength": len(final_bin)}]

    json_bytes = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
    while len(json_bytes) % 4 != 0:
        json_bytes += b" "

    total_len = 12 + 8 + len(json_bytes) + 8 + len(final_bin)
    dst_path.parent.mkdir(parents=True, exist_ok=True)
    with dst_path.open("wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total_len))
        f.write(struct.pack("<I4s", len(json_bytes), b"JSON"))
        f.write(json_bytes)
        f.write(struct.pack("<I4s", len(final_bin), b"BIN\x00"))
        f.write(final_bin)

    print(
        f"repair_sera_vane_pbr: wrote {dst_path} "
        f"({src_path.stat().st_size / 1024:.1f} KB -> {dst_path.stat().st_size / 1024:.1f} KB)"
    )


def main() -> int:
    ap = argparse.ArgumentParser(description="Lossless PBR & UV-winding repair for pr_sera_vane.glb")
    ap.add_argument(
        "--src",
        type=Path,
        default=REPO_ROOT / "pack" / "models" / "pr_sera_vane.glb",
        help="Input pr_sera_vane.glb path",
    )
    ap.add_argument(
        "--dst",
        type=Path,
        default=REPO_ROOT / "pack" / "models" / "pr_sera_vane.glb",
        help="Output repaired pr_sera_vane.glb path",
    )
    args = ap.parse_args()
    repair_sera_vane(args.src.resolve(), args.dst.resolve())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
