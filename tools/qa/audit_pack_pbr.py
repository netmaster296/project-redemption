#!/usr/bin/env python3
"""
Project Redemption -- Permanent Binary-GLB & Texture PBR Gate (Rules 7 & 8)
Wave 7C Track 12 (Entry #153 & #154)

Pure Python 3 stdlib binary glTF 2.0 (.glb) & custom texture PBR auditor with
optional Pillow/numpy acceleration for embedded pixel-level flat-map checks.

Checks enforced on every audited .glb:
  - Class A (Critical / BLOCKER): Missing baseColorTexture on non-exempt primary material.
  - Class B (High / BLOCKER + WARN): Missing metallicRoughnessTexture or normalTexture on
    non-exempt primary material (BLOCKER); flat single-color MR map or flat [128,128,255]
    dummy normal map (WARN).
  - Class C (Bloom / BLOCKER): max(emissiveFactor) > 0.74 OR
    KHR_materials_emissive_strength > 1.0 on ANY material.
  - Class D (UV & Texture Hygiene / BLOCKER + WARN): Non-POT embedded image or image
    > 2048px (BLOCKER; > 1024px WARN on props), corrupt embedded image (BLOCKER),
    inverted TEXCOORD_0 triangle winding > 0.0% on opaque UV-mapped meshes (BLOCKER),
    NaN/Inf vertices (BLOCKER), or missing NORMAL attribute (WARN).

Also audits custom texture trees (pack/textures/ and assets/) for dimensions, POT,
channel mode, and PBR map pairing (albedo / normal / mr-orm), cleanly classifying
skyboxes, UI icons/atlases/LUTs, and QA preview sheets separately from PBR surfaces.

Usage:
  python tools/qa/audit_pack_pbr.py --repo . --strict
  python tools/qa/audit_pack_pbr.py --repo . --base 335b43b --delta --strict
  python tools/qa/audit_pack_pbr.py --repo . --paths pack/models/foo.glb --strict
  python tools/qa/audit_pack_pbr.py --repo . --report-md docs/PACK_PBR_AUDIT_REPORT.md
"""

from __future__ import annotations

import argparse
import io
import json
import math
import os
import re
import struct
import subprocess
import sys
import zlib
from collections import defaultdict
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any, Dict, Iterable, List, Optional, Sequence, Set, Tuple

try:
    from PIL import Image as PILImage  # type: ignore
except Exception:
    PILImage = None

try:
    import numpy as np  # type: ignore
except Exception:
    np = None

GLB_MAGIC = 0x46546C67  # b"glTF"
CHUNK_JSON = 0x4E4F534A  # b"JSON"
CHUNK_BIN = 0x004E4942  # b"BIN\0"

EMISSIVE_FACTOR_LIMIT = 0.74
EMISSIVE_STRENGTH_LIMIT = 1.00
MAX_TEX_BLOCKER = 2048
MAX_PROP_TEX_WARN = 1024

TEXTURE_EXTS = {".png", ".tga", ".dds", ".jpg", ".jpeg"}

# Explicitly documented exempt material name tokens (small indicator LEDs, screens/holos/signs,
# lights/lamps/sconces/beacons, glass/canopies/forcefields/water/mist/beams/vials, collisions).
COLLISION_TOKENS = (
    "collision",
    "collider",
    "pwk",
    "wok",
    "trigger",
    "invisible",
    "shadow_proxy",
    "occluder",
    "walkmesh",
)

TRANSLUCENT_FX_TOKENS = (
    "glass",
    "window",
    "canopy",
    "windscreen",
    "windshield",
    "lens",
    "visor",
    "shield",
    "forcefield",
    "barrier",
    "curtain",
    "holo",
    "water",
    "river",
    "creek",
    "ocean",
    "mist",
    "fog",
    "haze",
    "beam",
    "glow",
    "plume",
    "smoke",
    "flame",
    "fire",
    "spark",
    "vial",
    "liquid",
    "wine",
    "drink",
    "bottle",
    "steam",
    "vapor",
    "energy",
    "aura",
    "saber",
    "blade",
    "exhaust",
    "decal",
    "fx",
    "particle",
    "cloud",
    "dust",
    "acid",
    "lightning",
    "bacta",
    "kolto",
    "tube",
    "fluid",
    "crystal",
    "glint",
    "flare",
    "shadow",
    "trans",
    "alpha",
    "skydome",
    "skybox",
    "veil",
    "ember",
    "embers",
)

EMISSIVE_INDICATOR_TOKENS = (
    "led",
    "indicator",
    "emissive",
    "lamp",
    "light",
    "sconce",
    "beacon",
    "lantern",
    "klaxon",
    "marker",
    "bulb",
    "neon",
    "glow",
    "ember",
    "embers",
    "screen",
    "display",
    "monitor",
    "crt",
    "holo",
    "sign",
    "aurebesh",
    "dial",
    "gauge",
    "plasma",
    "blade",
    "saber",
    "crystal",
    "core",
    "exhaust",
    "nozzle",
    "thruster",
    "flame",
    "spark",
    "laser",
    "bolt",
    "beam",
    "eye",
    "visor",
    "optic",
    "lens",
    "strip",
    "console_lit",
    "panel_lit",
    "button",
    "keypad",
    "status",
    "headlamp",
    "taillight",
    "marquee",
    "banner",
    "logo",
    "hologram",
    "emitter",
    "ignition",
    "flare",
    "halo",
    "ring_lit",
    "tube",
    "neon",
    "backlight",
    "readout",
    "scope",
    "reticle",
    "sensor",
    "scanner",
    "console_display",
)

# Tokens identifying large architectural/room/environment GLBs (allowed up to 2048px without prop warn).
ENV_OR_CHAR_TOKENS = (
    "sky",
    "room",
    "hall",
    "bay",
    "atrium",
    "cliff",
    "terrain",
    "surface",
    "plateau",
    "hangar",
    "office",
    "suite",
    "dorm",
    "dojo",
    "octagon",
    "corridor",
    "bridge",
    "asteroid",
    "canyon",
    "courtyard",
    "station",
    "dock",
    "enclave",
    "academy",
    "throne",
    "ebon",
    "hawk",
    "harbinger",
    "peragus",
    "telos",
    "citadel",
    "nar",
    "onderon",
    "dxun",
    "malachor",
    "korriban",
    "dantooine",
    "brianna",
    "mikal",
    "atton",
    "visas",
    "mira",
    "kreia",
    "baodur",
    "bao_dur",
    "mandalore",
    "hk47",
    "hk50",
    "hk51",
    "t3m4",
    "nihilus",
    "sion",
    "traya",
    "emperor",
    "diplomat",
    "golem",
    "swoop",
    "speeder",
    "starfighter",
    "fighter",
    "freighter",
    "shuttle",
)

SKYBOX_TOKENS = (
    "sky",
    "skydome",
    "skybox",
    "backdrop",
    "dome",
    "horizon",
    "starfield",
    "nebula",
    "cubemap",
    "envmap",
    "pano",
    "panorama",
    "bridge_pano",
)
UI_OR_NON_PBR_TOKENS = (
    "icon",
    "atlas",
    "sign",
    "hud",
    "ui",
    "feat",
    "font",
    "logo",
    "map",
    "portrait",
    "card",
    "screen",
    "aurebesh",
    "lut",
    "preview",
    "turntable",
    "contact",
    "sheet",
    "qa_",
    "_qa",
    "render_",
    "mockup",
    "banner",
    "title",
    "loading",
    "cursor",
    "reticle",
    "badge",
    "decal",
    "splash",
    "frames_pt",
    "frame_",
    "sprite",
    "cinematic",
)

MAP_SUFFIX_PATTERNS = [
    (re.compile(r"(_albedo|_basecolor|_base_color|_color|_diffuse|_diff|_bc|_d)$", re.I), "albedo"),
    (re.compile(r"(_normal|_nrm|_norm|_n|_bump)$", re.I), "normal"),
    (re.compile(r"(_orm|_mr|_metallicroughness|_metallic_roughness|_metalrough|_roughness|_rough|_metallic|_metal|_rma|_arm)$", re.I), "mr"),
    (re.compile(r"(_ao|_occlusion|_ambient)$", re.I), "ao"),
    (re.compile(r"(_emissive|_emission|_emit|_em|_glow)$", re.I), "emissive"),
    (re.compile(r"(_height|_disp|_displacement|_alpha|_mask|_opacity)$", re.I), "aux"),
]


def is_pot(n: int) -> bool:
    return n > 0 and (n & (n - 1)) == 0


def tokenize_name(name: str) -> str:
    s = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", name or "")
    return re.sub(r"[^a-z0-9]+", "_", s.lower()).strip("_")


def has_any_token(norm_name: str, tokens: Sequence[str]) -> bool:
    if not norm_name:
        return False
    parts = set(norm_name.split("_"))
    for tok in tokens:
        if "_" in tok:
            if tok in norm_name:
                return True
        elif tok in parts or (len(tok) >= 4 and tok in norm_name):
            return True
    return False


# ---------------------------------------------------------------------------
# Pure-Python Image Header & Pixel Flatness Inspection (Optional PIL/numpy)
# ---------------------------------------------------------------------------

@dataclass
class ImageMeta:
    index: int
    mime: str
    width: int
    height: int
    channels: str
    byte_len: int
    valid: bool
    error: str = ""
    raw_bytes: bytes = field(default=b"", repr=False)


def parse_png_header(data: bytes) -> Optional[Tuple[int, int, str]]:
    if len(data) < 29 or data[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    if data[12:16] != b"IHDR":
        return None
    w, h, bit_depth, color_type = struct.unpack_from(">IIBB", data, 16)
    mode_map = {0: "L", 2: "RGB", 3: "P", 4: "LA", 6: "RGBA"}
    mode = f"{mode_map.get(color_type, f'CT{color_type}')}{bit_depth}"
    return w, h, mode


def parse_jpeg_header(data: bytes) -> Optional[Tuple[int, int, str]]:
    if len(data) < 4 or data[:2] != b"\xff\xd8":
        return None
    i = 2
    n = len(data)
    while i + 4 < n:
        if data[i] != 0xFF:
            i += 1
            continue
        while i < n and data[i] == 0xFF:
            i += 1
        if i >= n:
            break
        marker = data[i]
        i += 1
        if marker in (0xD8, 0xD9, 0x01) or (0xD0 <= marker <= 0xD7):
            continue
        if i + 2 > n:
            break
        seg_len = struct.unpack_from(">H", data, i)[0]
        if seg_len < 2 or i + seg_len > n:
            break
        if marker in (0xC0, 0xC1, 0xC2, 0xC3, 0xC5, 0xC6, 0xC7, 0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF):
            if i + 8 <= n:
                prec, h, w, comps = struct.unpack_from(">BHHB", data, i + 2)
                mode = {1: "L", 3: "RGB", 4: "CMYK"}.get(comps, f"C{comps}")
                return w, h, f"{mode}{prec}"
            return None
        i += seg_len
    return None


def parse_webp_header(data: bytes) -> Optional[Tuple[int, int, str]]:
    if len(data) < 30 or data[:4] != b"RIFF" or data[8:12] != b"WEBP":
        return None
    fourcc = data[12:16]
    if fourcc == b"VP8X" and len(data) >= 30:
        flags = data[20]
        w = 1 + (data[24] | (data[25] << 8) | (data[26] << 16))
        h = 1 + (data[27] | (data[28] << 8) | (data[29] << 16))
        return w, h, "RGBA" if (flags & 0x10) else "RGB"
    if fourcc == b"VP8L" and len(data) >= 25 and data[20] == 0x2F:
        bits = struct.unpack_from("<I", data, 21)[0]
        w = (bits & 0x3FFF) + 1
        h = ((bits >> 14) & 0x3FFF) + 1
        has_alpha = bool((bits >> 28) & 1)
        return w, h, "RGBA" if has_alpha else "RGB"
    if fourcc == b"VP8 " and len(data) >= 30 and data[23:26] == b"\x9d\x01\x2a":
        w, h = struct.unpack_from("<HH", data, 26)
        return w & 0x3FFF, h & 0x3FFF, "RGB"
    return None


def parse_tga_header(data: bytes) -> Optional[Tuple[int, int, str]]:
    if len(data) < 18:
        return None
    img_type = data[2]
    if img_type not in (1, 2, 3, 9, 10, 11):
        return None
    w, h, bpp, _desc = struct.unpack_from("<HHBB", data, 12)
    if w == 0 or h == 0 or bpp not in (8, 16, 24, 32):
        return None
    mode = {8: "L8", 16: "RGB16", 24: "BGR24", 32: "BGRA32"}[bpp]
    return w, h, mode


def parse_dds_header(data: bytes) -> Optional[Tuple[int, int, str]]:
    if len(data) < 128 or data[:4] != b"DDS ":
        return None
    h, w = struct.unpack_from("<II", data, 12)
    pf_flags = struct.unpack_from("<I", data, 80)[0]
    fourcc = data[84:88]
    bpp = struct.unpack_from("<I", data, 88)[0]
    if pf_flags & 0x4:
        fmt = fourcc.decode("ascii", errors="replace").strip("\x00")
    else:
        fmt = f"RAW{bpp}"
    return w, h, fmt


def inspect_image_bytes(data: bytes, ext_hint: str = "") -> Tuple[int, int, str, bool, str]:
    if not data:
        return 0, 0, "", False, "empty image bytes"
    res = (
        parse_png_header(data)
        or parse_jpeg_header(data)
        or parse_webp_header(data)
        or parse_dds_header(data)
    )
    if res is None and ext_hint.lower() == ".tga":
        res = parse_tga_header(data)
    if res is None and PILImage is not None:
        try:
            with PILImage.open(io.BytesIO(data)) as im:
                return im.width, im.height, im.mode, True, ""
        except Exception as exc:
            return 0, 0, "", False, f"decode error: {exc}"
    if res is None:
        return 0, 0, "", False, "unrecognized image header"
    w, h, mode = res
    if w <= 0 or h <= 0:
        return w, h, mode, False, "zero image dimension"
    return w, h, mode, True, ""


def _decode_png_rgb_pure_python(data: bytes) -> Optional[Tuple[int, int, int, bytes]]:
    """Pure-Python fallback PNG decoder (8-bit RGB/RGBA/L/LA non-interlaced) when PIL is unavailable."""
    if len(data) < 33 or data[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    w, h, bit_depth, color_type, comp, filt, interlace = struct.unpack_from(">IIBBBBB", data, 16)
    if bit_depth != 8 or comp != 0 or filt != 0 or interlace != 0:
        return None
    bpp_map = {0: 1, 2: 3, 4: 2, 6: 4}
    bpp = bpp_map.get(color_type)
    if bpp is None:
        return None
    # Skip gigantic images in pure-Python fallback to keep runtime snappy.
    if w * h > 1024 * 1024:
        return None
    idat = bytearray()
    pos = 8
    n = len(data)
    while pos + 12 <= n:
        clen = struct.unpack_from(">I", data, pos)[0]
        ctype = data[pos + 4 : pos + 8]
        cdata = data[pos + 8 : pos + 8 + clen]
        pos += 12 + clen
        if ctype == b"IDAT":
            idat.extend(cdata)
        elif ctype == b"IEND":
            break
    try:
        raw = zlib.decompress(bytes(idat))
    except Exception:
        return None
    stride = w * bpp
    if len(raw) < h * (stride + 1):
        return None
    out = bytearray(h * stride)
    prev = bytearray(stride)
    rpos = 0
    for y in range(h):
        ftype = raw[rpos]
        rpos += 1
        row = bytearray(raw[rpos : rpos + stride])
        rpos += stride
        if ftype == 1:
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif ftype == 2:
            for i in range(stride):
                row[i] = (row[i] + prev[i]) & 0xFF
        elif ftype == 3:
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif ftype == 4:
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pr = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                row[i] = (row[i] + pr) & 0xFF
        elif ftype != 0:
            return None
        out[y * stride : (y + 1) * stride] = row
        prev = row
    return w, h, bpp, bytes(out)


def check_map_flatness(data: bytes, kind: str) -> Tuple[bool, str]:
    """
    Returns (is_flat_dummy, detail_str) for embedded 'mr' or 'normal' textures.
    Uses PIL+numpy fast path when available, with pure-Python PNG fallback.
    """
    if not data:
        return False, ""
    if PILImage is not None:
        try:
            with PILImage.open(io.BytesIO(data)) as im:
                rgb = im.convert("RGB")
                if rgb.width > 128 or rgb.height > 128:
                    rgb = rgb.resize((64, 64), PILImage.Resampling.NEAREST)
                if np is not None:
                    arr = np.asarray(rgb, dtype=np.uint8)
                    r_min, g_min, b_min = int(arr[:, :, 0].min()), int(arr[:, :, 1].min()), int(arr[:, :, 2].min())
                    r_max, g_max, b_max = int(arr[:, :, 0].max()), int(arr[:, :, 1].max()), int(arr[:, :, 2].max())
                else:
                    ext = rgb.getextrema()
                    (r_min, r_max), (g_min, g_max), (b_min, b_max) = ext
        except Exception:
            return False, ""
    else:
        dec = _decode_png_rgb_pure_python(data)
        if dec is None:
            return False, ""
        w, h, bpp, buf = dec
        if bpp < 3:
            return False, ""
        step = max(1, (w * h) // 4096) * bpp
        r_min = g_min = b_min = 255
        r_max = g_max = b_max = 0
        for i in range(0, len(buf) - 2, step):
            r, g, b = buf[i], buf[i + 1], buf[i + 2]
            if r < r_min:
                r_min = r
            if r > r_max:
                r_max = r
            if g < g_min:
                g_min = g
            if g > g_max:
                g_max = g
            if b < b_min:
                b_min = b
            if b > b_max:
                b_max = b

    if kind == "mr":
        # glTF metallicRoughnessTexture stores Roughness in G, Metallic in B.
        if (g_max - g_min) <= 2 and (b_max - b_min) <= 2:
            return True, f"uniform G={g_min}..{g_max} (rough={g_min / 255.0:.2f}), B={b_min}..{b_max} (metal={b_min / 255.0:.2f})"
        return False, ""
    if kind == "normal":
        if (r_max - r_min) <= 2 and (g_max - g_min) <= 2 and (b_max - b_min) <= 2:
            if abs(r_min - 128) <= 4 and abs(g_min - 128) <= 4 and b_min >= 250:
                return True, f"flat tangent normal [{r_min},{g_min},{b_min}]"
            return True, f"uniform constant normal [{r_min},{g_min},{b_min}]"
        return False, ""
    return False, ""


# ---------------------------------------------------------------------------
# Binary GLB Parsing & Auditing
# ---------------------------------------------------------------------------

@dataclass
class Issue:
    code: str
    severity: str  # "BLOCKER" | "WARN"
    failure_class: str  # "A" | "B" | "C" | "D"
    asset: str
    subject: str
    detail: str


@dataclass
class GlbAuditResult:
    rel_path: str
    name: str
    size_bytes: int
    git_tracked: bool
    builders: List[str] = field(default_factory=list)
    total_materials: int = 0
    checked_materials: int = 0
    exempt_materials: int = 0
    exempt_reasons: Dict[str, int] = field(default_factory=dict)
    total_images: int = 0
    max_image_dim: int = 0
    total_triangles: int = 0
    opaque_uv_triangles: int = 0
    inverted_uv_triangles: int = 0
    inverted_uv_pct: float = 0.0
    max_emissive_factor: float = 0.0
    max_emissive_strength: float = 1.0
    issues: List[Issue] = field(default_factory=list)

    @property
    def blockers(self) -> List[Issue]:
        return [i for i in self.issues if i.severity == "BLOCKER"]

    @property
    def warnings(self) -> List[Issue]:
        return [i for i in self.issues if i.severity == "WARN"]

    @property
    def classes_hit(self) -> Set[str]:
        return {i.failure_class for i in self.issues}

    @property
    def blocker_classes_hit(self) -> Set[str]:
        return {i.failure_class for i in self.issues if i.severity == "BLOCKER"}


def classify_material_exemption(mat: Dict[str, Any]) -> Optional[str]:
    """
    Returns an explicit exemption reason string when a material is a documented
    non-structural surface (collision volume, BLEND glass/fx, or named small
    indicator/light/screen/holo/sign), or None if it MUST pass full PBR map checks.
    """
    name = str(mat.get("name", ""))
    norm = tokenize_name(name)
    pbr = mat.get("pbrMetallicRoughness") or {}
    bc_factor = pbr.get("baseColorFactor") or [1.0, 1.0, 1.0, 1.0]
    alpha_val = float(bc_factor[3]) if len(bc_factor) >= 4 else 1.0
    alpha_mode = str(mat.get("alphaMode", "OPAQUE")).upper()

    if has_any_token(norm, COLLISION_TOKENS) or alpha_val <= 0.02:
        return "collision_or_invisible"

    if alpha_mode == "BLEND":
        if has_any_token(norm, TRANSLUCENT_FX_TOKENS) or alpha_val < 0.85:
            return "blend_glass_or_fx"
        # Even opaque-alpha BLEND glass/holo/vial/screen materials often omit NM/MR legitimately.
        if has_any_token(norm, EMISSIVE_INDICATOR_TOKENS):
            return "blend_emissive_fx"

    if has_any_token(norm, EMISSIVE_INDICATOR_TOKENS):
        return "indicator_light_or_screen"

    # Non-BLEND glass/crystal/lens/water/vial/beam/skydome/veil named explicitly
    if has_any_token(
        norm,
        ("glass", "window", "canopy", "windscreen", "windshield", "vial", "wine", "holo", "water", "forcefield", "laser", "beam", "skydome", "skybox", "veil"),
    ):
        return "glass_sky_or_fx"

    # Actively glowing emissive indicator/exhaust/conduit/signage strips
    em_factor = mat.get("emissiveFactor") or [0.0, 0.0, 0.0]
    max_em = max((float(x) for x in em_factor[:3]), default=0.0)
    if max_em > 0.05 and has_any_token(norm, ("em", "ion", "conduit", "alert", "datapad", "header", "placard")):
        return "indicator_light_or_screen"

    return None


def _read_accessor_raw(
    gltf: Dict[str, Any],
    bin_data: bytes,
    acc_idx: int,
) -> Optional[Tuple[int, int, int, int, int]]:
    """Returns (byte_offset, count, stride, component_type, num_components) for accessor."""
    accs = gltf.get("accessors") or []
    bvs = gltf.get("bufferViews") or []
    if acc_idx < 0 or acc_idx >= len(accs):
        return None
    acc = accs[acc_idx]
    if "bufferView" not in acc:
        return None
    bv_idx = acc["bufferView"]
    if bv_idx < 0 or bv_idx >= len(bvs):
        return None
    bv = bvs[bv_idx]
    comp_type = int(acc["componentType"])
    comp_sizes = {5120: 1, 5121: 1, 5122: 2, 5123: 2, 5125: 4, 5126: 4}
    type_counts = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}
    csz = comp_sizes.get(comp_type)
    ncomp = type_counts.get(str(acc.get("type", "")))
    if csz is None or ncomp is None:
        return None
    count = int(acc["count"])
    offset = int(bv.get("byteOffset", 0)) + int(acc.get("byteOffset", 0))
    stride = int(bv.get("byteStride", 0)) or (csz * ncomp)
    if count > 0 and offset + (count - 1) * stride + csz * ncomp > len(bin_data):
        return None
    return offset, count, stride, comp_type, ncomp


def _check_positions_nan(
    gltf: Dict[str, Any],
    bin_data: bytes,
    pos_idx: int,
) -> int:
    meta = _read_accessor_raw(gltf, bin_data, pos_idx)
    if meta is None:
        return 0
    offset, count, stride, comp_type, ncomp = meta
    if comp_type != 5126 or ncomp != 3 or count == 0:
        return 0
    if np is not None and stride == 12:
        arr = np.frombuffer(bin_data, dtype="<f4", count=count * 3, offset=offset)
        return int(np.count_nonzero(~np.isfinite(arr)))
    bad = 0
    for i in range(count):
        x, y, z = struct.unpack_from("<3f", bin_data, offset + i * stride)
        if not (math.isfinite(x) and math.isfinite(y) and math.isfinite(z)):
            bad += 1
    return bad


def _check_uv_winding(
    gltf: Dict[str, Any],
    bin_data: bytes,
    uv_idx: int,
    indices_idx: Optional[int],
) -> Tuple[int, int]:
    """
    Returns (evaluated_uv_tris, inverted_uv_tris).
    In glTF 2.0 TEXCOORD_0 (V-down), non-inverted CCW triangles have signed area < 0;
    inverted UV triangles have signed area > 0 (verified across clean Wave 5/6/7 GLBs).
    """
    uv_meta = _read_accessor_raw(gltf, bin_data, uv_idx)
    if uv_meta is None:
        return 0, 0
    u_off, u_cnt, u_stride, u_ct, u_nc = uv_meta
    if u_ct != 5126 or u_nc != 2 or u_cnt == 0:
        return 0, 0

    if np is not None and u_stride == 8:
        uvs = np.frombuffer(bin_data, dtype="<f4", count=u_cnt * 2, offset=u_off).reshape((u_cnt, 2))
        if indices_idx is not None:
            idx_meta = _read_accessor_raw(gltf, bin_data, indices_idx)
            if idx_meta is None:
                return 0, 0
            i_off, i_cnt, i_stride, i_ct, i_nc = idx_meta
            if i_nc != 1 or i_cnt < 3:
                return 0, 0
            dt_map = {5121: "<u1", 5123: "<u2", 5125: "<u4"}
            dt = dt_map.get(i_ct)
            if dt is None or i_stride != np.dtype(dt).itemsize:
                return _check_uv_winding_pure(bin_data, uv_meta, idx_meta)
            ntris = i_cnt // 3
            idxs = np.frombuffer(bin_data, dtype=dt, count=ntris * 3, offset=i_off).reshape((ntris, 3))
            if int(idxs.max()) >= u_cnt:
                return 0, 0
            p0 = uvs[idxs[:, 0]]
            p1 = uvs[idxs[:, 1]]
            p2 = uvs[idxs[:, 2]]
        else:
            ntris = u_cnt // 3
            if ntris == 0:
                return 0, 0
            tri_uvs = uvs[: ntris * 3].reshape((ntris, 3, 2))
            p0, p1, p2 = tri_uvs[:, 0], tri_uvs[:, 1], tri_uvs[:, 2]
        areas = (p1[:, 0] - p0[:, 0]) * (p2[:, 1] - p0[:, 1]) - (p1[:, 1] - p0[:, 1]) * (p2[:, 0] - p0[:, 0])
        non_degen = np.abs(areas) >= 1e-10
        evaluated = int(np.count_nonzero(non_degen))
        inverted = int(np.count_nonzero(areas > 1e-10))
        return evaluated, inverted

    idx_meta = _read_accessor_raw(gltf, bin_data, indices_idx) if indices_idx is not None else None
    return _check_uv_winding_pure(bin_data, uv_meta, idx_meta)


def _check_uv_winding_pure(
    bin_data: bytes,
    uv_meta: Tuple[int, int, int, int, int],
    idx_meta: Optional[Tuple[int, int, int, int, int]],
) -> Tuple[int, int]:
    u_off, u_cnt, u_stride, _u_ct, _u_nc = uv_meta
    uvs = [struct.unpack_from("<2f", bin_data, u_off + i * u_stride) for i in range(u_cnt)]
    if idx_meta is not None:
        i_off, i_cnt, i_stride, i_ct, i_nc = idx_meta
        if i_nc != 1 or i_cnt < 3:
            return 0, 0
        fmt_ch = {5121: "B", 5123: "H", 5125: "I"}.get(i_ct)
        if fmt_ch is None:
            return 0, 0
        idxs = [struct.unpack_from(f"<{fmt_ch}", bin_data, i_off + i * i_stride)[0] for i in range(i_cnt)]
    else:
        idxs = list(range(u_cnt))

    evaluated = 0
    inverted = 0
    for k in range(0, len(idxs) - 2, 3):
        i0, i1, i2 = idxs[k], idxs[k + 1], idxs[k + 2]
        if i0 >= u_cnt or i1 >= u_cnt or i2 >= u_cnt:
            continue
        u0, v0 = uvs[i0]
        u1, v1 = uvs[i1]
        u2, v2 = uvs[i2]
        area = (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0)
        if abs(area) < 1e-10:
            continue
        evaluated += 1
        if area > 1e-10:
            inverted += 1
    return evaluated, inverted


def audit_glb_file(
    glb_path: Path,
    rel_path: str,
    git_tracked: bool,
    builders: List[str],
    skip_flat_check: bool = False,
) -> GlbAuditResult:
    res = GlbAuditResult(
        rel_path=rel_path,
        name=glb_path.name,
        size_bytes=glb_path.stat().st_size if glb_path.is_file() else 0,
        git_tracked=git_tracked,
        builders=list(builders),
    )

    try:
        raw = glb_path.read_bytes()
    except OSError as exc:
        res.issues.append(Issue("CORRUPT_GLB", "BLOCKER", "D", rel_path, "file", f"read failed: {exc}"))
        return res

    if len(raw) < 20:
        res.issues.append(Issue("CORRUPT_GLB", "BLOCKER", "D", rel_path, "header", "file shorter than 20-byte GLB header"))
        return res

    magic, version, total_len = struct.unpack_from("<III", raw, 0)
    if magic != GLB_MAGIC or version != 2:
        res.issues.append(Issue("CORRUPT_GLB", "BLOCKER", "D", rel_path, "header", f"invalid GLB magic/version ({magic:#x}, v{version})"))
        return res

    jlen, jtype = struct.unpack_from("<II", raw, 12)
    if jtype != CHUNK_JSON or 20 + jlen > len(raw):
        res.issues.append(Issue("CORRUPT_GLB", "BLOCKER", "D", rel_path, "json_chunk", "missing or truncated JSON chunk"))
        return res

    try:
        gltf = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    except Exception as exc:
        res.issues.append(Issue("CORRUPT_GLB", "BLOCKER", "D", rel_path, "json_chunk", f"invalid glTF JSON: {exc}"))
        return res

    bin_data = b""
    boff = 20 + jlen
    if boff + 8 <= len(raw):
        blen, btype = struct.unpack_from("<II", raw, boff)
        if btype == CHUNK_BIN:
            bin_data = raw[boff + 8 : boff + 8 + blen]

    # 1. Inspect embedded images
    bvs = gltf.get("bufferViews") or []
    images_json = gltf.get("images") or []
    textures_json = gltf.get("textures") or []
    res.total_images = len(images_json)
    norm_asset = tokenize_name(glb_path.stem)
    is_prop_asset = not has_any_token(norm_asset, ENV_OR_CHAR_TOKENS)

    image_metas: List[ImageMeta] = []
    for idx, img_obj in enumerate(images_json):
        mime = str(img_obj.get("mimeType", ""))
        img_bytes = b""
        if "bufferView" in img_obj:
            bv_i = int(img_obj["bufferView"])
            if 0 <= bv_i < len(bvs):
                bv = bvs[bv_i]
                off = int(bv.get("byteOffset", 0))
                ln = int(bv.get("byteLength", 0))
                img_bytes = bin_data[off : off + ln]
        elif "uri" in img_obj:
            uri = str(img_obj["uri"])
            if not uri.startswith("data:"):
                ext_path = glb_path.parent / uri
                if ext_path.is_file():
                    img_bytes = ext_path.read_bytes()
        w, h, mode, valid, err = inspect_image_bytes(img_bytes)
        meta = ImageMeta(idx, mime, w, h, mode, len(img_bytes), valid, err, img_bytes)
        image_metas.append(meta)

        if not valid:
            res.issues.append(Issue("CORRUPT_IMAGE", "BLOCKER", "D", rel_path, f"image[{idx}]", err or "corrupt embedded image"))
            continue
        res.max_image_dim = max(res.max_image_dim, w, h)
        if not is_pot(w) or not is_pot(h):
            res.issues.append(Issue("NON_POT_TEXTURE", "BLOCKER", "D", rel_path, f"image[{idx}]", f"{w}x{h} is not power-of-two"))
        if w > MAX_TEX_BLOCKER or h > MAX_TEX_BLOCKER:
            res.issues.append(Issue("OVERSIZED_TEXTURE", "BLOCKER", "D", rel_path, f"image[{idx}]", f"{w}x{h} exceeds {MAX_TEX_BLOCKER}px cap"))
        elif is_prop_asset and (w > MAX_PROP_TEX_WARN or h > MAX_PROP_TEX_WARN):
            res.issues.append(Issue("OVERSIZED_PROP_TEXTURE", "WARN", "D", rel_path, f"image[{idx}]", f"{w}x{h} exceeds {MAX_PROP_TEX_WARN}px prop target"))

    def tex_to_image(tex_info: Optional[Dict[str, Any]]) -> Optional[ImageMeta]:
        if not isinstance(tex_info, dict) or "index" not in tex_info:
            return None
        ti = int(tex_info["index"])
        if ti < 0 or ti >= len(textures_json):
            return None
        src = textures_json[ti].get("source")
        if src is None:
            # Handle KHR_texture_basisu / EXT_texture_webp extensions if present
            exts = textures_json[ti].get("extensions") or {}
            for ext_val in exts.values():
                if isinstance(ext_val, dict) and "source" in ext_val:
                    src = ext_val["source"]
                    break
        if src is None:
            return None
        si = int(src)
        return image_metas[si] if 0 <= si < len(image_metas) else None

    # Cache flatness results by (image_index, kind) so shared maps are sampled once.
    flat_cache: Dict[Tuple[int, str], Tuple[bool, str]] = {}

    def check_flat_cached(im: Optional[ImageMeta], kind: str) -> Tuple[bool, str]:
        if skip_flat_check or im is None or not im.valid:
            return False, ""
        key = (im.index, kind)
        if key not in flat_cache:
            flat_cache[key] = check_map_flatness(im.raw_bytes, kind)
        return flat_cache[key]

    # 2. Per-Material PBR & Emissive Checks
    materials = gltf.get("materials") or []
    res.total_materials = len(materials)
    if not materials:
        res.issues.append(Issue("MISSING_BC_TEXTURE", "BLOCKER", "A", rel_path, "materials", "GLB defines 0 materials (untextured default material)"))

    for midx, mat in enumerate(materials):
        mname = str(mat.get("name") or f"material[{midx}]")
        pbr = mat.get("pbrMetallicRoughness") or {}
        em_factor = mat.get("emissiveFactor") or [0.0, 0.0, 0.0]
        max_em = max((float(x) for x in em_factor[:3]), default=0.0)
        ext_em = (mat.get("extensions") or {}).get("KHR_materials_emissive_strength") or {}
        em_strength = float(ext_em.get("emissiveStrength", 1.0)) if isinstance(ext_em, dict) else 1.0
        res.max_emissive_factor = max(res.max_emissive_factor, max_em)
        res.max_emissive_strength = max(res.max_emissive_strength, em_strength)

        # Bloom-safe emissive check applies to ALL materials (including lights/screens/sabers!).
        if max_em > EMISSIVE_FACTOR_LIMIT + 1e-4 or em_strength > EMISSIVE_STRENGTH_LIMIT + 1e-4:
            detail_parts = []
            if max_em > EMISSIVE_FACTOR_LIMIT + 1e-4:
                detail_parts.append(f"max(emissiveFactor)={max_em:.3f}>{EMISSIVE_FACTOR_LIMIT:.2f}")
            if em_strength > EMISSIVE_STRENGTH_LIMIT + 1e-4:
                detail_parts.append(f"emissiveStrength={em_strength:.3f}>{EMISSIVE_STRENGTH_LIMIT:.2f}")
            res.issues.append(Issue("EMISSIVE_BLOOM_VIOLATION", "BLOCKER", "C", rel_path, mname, ", ".join(detail_parts)))

        exempt_reason = classify_material_exemption(mat)
        if exempt_reason is not None:
            res.exempt_materials += 1
            res.exempt_reasons[exempt_reason] = res.exempt_reasons.get(exempt_reason, 0) + 1
            continue

        res.checked_materials += 1
        bc_tex = pbr.get("baseColorTexture")
        mr_tex = pbr.get("metallicRoughnessTexture")
        nm_tex = mat.get("normalTexture")

        if not bc_tex:
            res.issues.append(Issue("MISSING_BC_TEXTURE", "BLOCKER", "A", rel_path, mname, "primary material lacks baseColorTexture (flat scalar albedo)"))
        if not mr_tex:
            res.issues.append(Issue("MISSING_MR_TEXTURE", "BLOCKER", "B", rel_path, mname, "primary material lacks metallicRoughnessTexture"))
        else:
            im_mr = tex_to_image(mr_tex)
            is_flat, detail = check_flat_cached(im_mr, "mr")
            if is_flat:
                res.issues.append(Issue("FLAT_MR_MAP", "WARN", "B", rel_path, mname, f"flat single-color MR map ({detail})"))

        if not nm_tex:
            res.issues.append(Issue("MISSING_NM_TEXTURE", "BLOCKER", "B", rel_path, mname, "primary material lacks normalTexture"))
        else:
            im_nm = tex_to_image(nm_tex)
            is_flat, detail = check_flat_cached(im_nm, "normal")
            if is_flat:
                res.issues.append(Issue("FLAT_NORMAL_MAP", "WARN", "B", rel_path, mname, f"flat dummy normal map ({detail})"))

    # 3. Binary Mesh Geometry, Normals & UV Winding Check
    missing_norm_prims = 0
    nan_vertex_components = 0
    for mesh_i, mesh in enumerate(gltf.get("meshes") or []):
        mesh_name = str(mesh.get("name") or f"mesh[{mesh_i}]")
        for prim_i, prim in enumerate(mesh.get("primitives") or []):
            mode = int(prim.get("mode", 4))
            if mode != 4:
                continue  # Non-triangle primitive (points/lines)
            attrs = prim.get("attributes") or {}
            if "POSITION" not in attrs:
                continue
            pos_meta = _read_accessor_raw(gltf, bin_data, int(attrs["POSITION"]))
            if pos_meta is not None:
                nan_vertex_components += _check_positions_nan(gltf, bin_data, int(attrs["POSITION"]))
                if "indices" in prim:
                    im = _read_accessor_raw(gltf, bin_data, int(prim["indices"]))
                    if im is not None:
                        res.total_triangles += im[1] // 3
                else:
                    res.total_triangles += pos_meta[1] // 3

            if "NORMAL" not in attrs:
                missing_norm_prims += 1

            # Check UV winding on opaque UV-mapped meshes (skip BLEND and collision materials).
            mat_i = prim.get("material")
            mat_obj = materials[mat_i] if (mat_i is not None and 0 <= mat_i < len(materials)) else {}
            alpha_mode = str(mat_obj.get("alphaMode", "OPAQUE")).upper()
            mat_norm = tokenize_name(str(mat_obj.get("name", "")))
            is_opaque_real = alpha_mode != "BLEND" and not has_any_token(mat_norm, COLLISION_TOKENS)

            if is_opaque_real and "TEXCOORD_0" in attrs:
                ev, inv = _check_uv_winding(
                    gltf,
                    bin_data,
                    int(attrs["TEXCOORD_0"]),
                    int(prim["indices"]) if "indices" in prim else None,
                )
                res.opaque_uv_triangles += ev
                res.inverted_uv_triangles += inv
                _ = mesh_name, prim_i

    if nan_vertex_components > 0:
        res.issues.append(Issue("DEGENERATE_NAN_VERTEX", "BLOCKER", "D", rel_path, "geometry", f"{nan_vertex_components} non-finite (NaN/Inf) vertex coords"))
    if missing_norm_prims > 0:
        res.issues.append(Issue("MISSING_NORMALS", "WARN", "D", rel_path, "geometry", f"{missing_norm_prims} triangle primitive(s) lack NORMAL attribute"))
    if res.opaque_uv_triangles > 0 and res.inverted_uv_triangles > 0:
        res.inverted_uv_pct = 100.0 * res.inverted_uv_triangles / res.opaque_uv_triangles
        res.issues.append(
            Issue(
                "INVERTED_UV_WINDING",
                "BLOCKER",
                "D",
                rel_path,
                "TEXCOORD_0",
                f"{res.inverted_uv_triangles}/{res.opaque_uv_triangles} ({res.inverted_uv_pct:.2f}%) inverted opaque UV triangles",
            )
        )

    return res


# ---------------------------------------------------------------------------
# Custom Texture Directory Audit (pack/textures/ and assets/)
# ---------------------------------------------------------------------------

@dataclass
class TextureFileResult:
    rel_path: str
    tree: str  # "pack/textures" | "assets" | "targeted"
    category: str  # "SKYBOX" | "UI_OR_NON_PBR" | "PBR_SURFACE"
    role: str  # "albedo" | "normal" | "mr" | "ao" | "emissive" | "aux" | "standalone"
    stem_key: str
    width: int
    height: int
    channels: str
    pot_ok: bool
    valid: bool
    error: str = ""


def classify_texture_file(rel_path: str) -> Tuple[str, str, str]:
    p = Path(rel_path)
    norm_full = tokenize_name(rel_path.replace("\\", "/"))
    norm_stem = tokenize_name(p.stem)
    if has_any_token(norm_full, SKYBOX_TOKENS) or "sky" in p.stem.lower():
        return "SKYBOX", "standalone", norm_stem
    if has_any_token(norm_full, UI_OR_NON_PBR_TOKENS) or "voices" in p.parts:
        return "UI_OR_NON_PBR", "standalone", norm_stem

    # Detect PBR role suffix
    for rx, role in MAP_SUFFIX_PATTERNS:
        m = rx.search(p.stem)
        if m:
            base_stem = p.stem[: m.start()].lower()
            parent_key = str(p.parent).replace("\\", "/").lower()
            return "PBR_SURFACE", role, f"{parent_key}/{base_stem}"

    # Un-suffixed texture in a surface folder: treat as standalone albedo candidate.
    parent_key = str(p.parent).replace("\\", "/").lower()
    return "PBR_SURFACE", "albedo", f"{parent_key}/{p.stem.lower()}"


def audit_texture_file(path: Path, rel_path: str, tree: str) -> TextureFileResult:
    cat, role, stem_key = classify_texture_file(rel_path)
    try:
        data = path.read_bytes()
    except OSError as exc:
        return TextureFileResult(rel_path, tree, cat, role, stem_key, 0, 0, "", False, False, str(exc))
    w, h, mode, valid, err = inspect_image_bytes(data, path.suffix)
    return TextureFileResult(
        rel_path=rel_path,
        tree=tree,
        category=cat,
        role=role,
        stem_key=stem_key,
        width=w,
        height=h,
        channels=mode,
        pot_ok=valid and is_pot(w) and is_pot(h),
        valid=valid,
        error=err,
    )


@dataclass
class TextureDirSummary:
    tree: str
    total_files: int = 0
    valid_files: int = 0
    corrupt_files: int = 0
    skybox_count: int = 0
    ui_non_pbr_count: int = 0
    pbr_surface_files: int = 0
    pbr_stems_total: int = 0
    pbr_stems_full_pair: int = 0  # albedo + normal + mr
    pbr_stems_albedo_normal: int = 0  # albedo + normal (no mr)
    pbr_stems_albedo_only: int = 0
    non_pot_pbr: List[str] = field(default_factory=list)
    non_pot_other: int = 0
    corrupt_paths: List[str] = field(default_factory=list)
    unpaired_pbr_stems: List[str] = field(default_factory=list)


def summarize_textures(files: Sequence[TextureFileResult], tree: str) -> TextureDirSummary:
    s = TextureDirSummary(tree=tree, total_files=len(files))
    stems: Dict[str, Set[str]] = defaultdict(set)
    for f in files:
        if f.valid:
            s.valid_files += 1
        else:
            s.corrupt_files += 1
            s.corrupt_paths.append(f"{f.rel_path} ({f.error})")
        if f.category == "SKYBOX":
            s.skybox_count += 1
            if f.valid and not f.pot_ok:
                s.non_pot_other += 1
        elif f.category == "UI_OR_NON_PBR":
            s.ui_non_pbr_count += 1
            if f.valid and not f.pot_ok:
                s.non_pot_other += 1
        else:
            s.pbr_surface_files += 1
            stems[f.stem_key].add(f.role)
            if f.valid and not f.pot_ok:
                s.non_pot_pbr.append(f"{f.rel_path} ({f.width}x{f.height})")

    s.pbr_stems_total = len(stems)
    for stem_key, roles in sorted(stems.items()):
        has_a = "albedo" in roles
        has_n = "normal" in roles
        has_m = "mr" in roles
        if has_a and has_n and has_m:
            s.pbr_stems_full_pair += 1
        elif has_a and has_n:
            s.pbr_stems_albedo_normal += 1
            s.unpaired_pbr_stems.append(f"{stem_key} (has albedo+normal, missing mr/orm)")
        elif has_a:
            s.pbr_stems_albedo_only += 1
            s.unpaired_pbr_stems.append(f"{stem_key} (albedo only, missing normal+mr)")
        else:
            s.unpaired_pbr_stems.append(f"{stem_key} (roles={','.join(sorted(roles))})")
    return s


# ---------------------------------------------------------------------------
# Git & Builder Script Discovery
# ---------------------------------------------------------------------------

def git_ls_tracked(repo: Path) -> Set[str]:
    try:
        out = subprocess.check_output(
            ["git", "-C", str(repo), "ls-files"],
            stderr=subprocess.DEVNULL,
            text=True,
        )
        return {line.strip().replace("\\", "/") for line in out.splitlines() if line.strip()}
    except Exception:
        return set()


def git_rev_short(repo: Path) -> str:
    try:
        return subprocess.check_output(
            ["git", "-C", str(repo), "rev-parse", "--short", "HEAD"],
            stderr=subprocess.DEVNULL,
            text=True,
        ).strip()
    except Exception:
        return "unknown"


def git_delta_asset_paths(repo: Path, base_ref: str) -> List[Path]:
    changed: Set[str] = set()
    try:
        out = subprocess.check_output(
            ["git", "-C", str(repo), "diff", "--name-only", "--diff-filter=ACMR", base_ref],
            stderr=subprocess.DEVNULL,
            text=True,
        )
        for ln in out.splitlines():
            if ln.strip():
                changed.add(ln.strip().replace("\\", "/"))
    except Exception:
        pass
    try:
        out_u = subprocess.check_output(
            ["git", "-C", str(repo), "status", "--porcelain", "-uall"],
            stderr=subprocess.DEVNULL,
            text=True,
        )
        for ln in out_u.splitlines():
            if len(ln) >= 4:
                code = ln[:2]
                if "D" in code:
                    continue
                p = ln[3:].strip().strip('"').replace("\\", "/")
                if " -> " in p:
                    p = p.split(" -> ", 1)[1]
                changed.add(p)
    except Exception:
        pass

    paths: List[Path] = []
    for rel in sorted(changed):
        full = repo / rel
        if not full.is_file():
            continue
        suf = full.suffix.lower()
        if suf == ".glb" or (suf in TEXTURE_EXTS and (rel.startswith("pack/textures/") or rel.startswith("assets/"))):
            paths.append(full)
    return paths


def map_glbs_to_builders(repo: Path, glb_names: Sequence[str]) -> Dict[str, List[str]]:
    """Scans tools/assets/*.py and tools/build_*.py once to map each GLB filename/stem to exact builder scripts."""
    mapping: Dict[str, List[str]] = {n: [] for n in glb_names}
    scripts: List[Tuple[str, Path]] = []
    tools_assets = repo / "tools" / "assets"
    if tools_assets.is_dir():
        for sc in sorted(tools_assets.glob("*.py")):
            scripts.append((f"tools/assets/{sc.name}", sc))
    tools_root = repo / "tools"
    if tools_root.is_dir():
        for sc in sorted(tools_root.glob("build_*.py")):
            scripts.append((f"tools/{sc.name}", sc))
    if not scripts:
        return mapping
    script_texts: List[Tuple[str, str]] = []
    for sc_rel, sc in scripts:
        try:
            script_texts.append((sc_rel, sc.read_text(encoding="utf-8", errors="ignore")))
        except OSError:
            continue

    # Direct filename match first, then stem match, then prefix heuristic for patterned weapon/prop batches.
    for glb_name in glb_names:
        stem = Path(glb_name).stem
        hits: List[str] = []
        for sc_rel, txt in script_texts:
            if glb_name in txt or f'"{stem}"' in txt or f"'{stem}'" in txt:
                hits.append(sc_rel)
        if not hits:
            # Patterned builders (e.g., pr_w_* weapons, pr_ebon_*, pr_czerka_*, pr_tel_*, pr_cit_*)
            for sc_rel, txt in script_texts:
                if stem in txt:
                    hits.append(sc_rel)
        if not hits:
            if stem.startswith(("pr_w_", "w_")):
                cand = "tools/assets/build_weapon_overhaul_glb.py"
                if (repo / cand).is_file():
                    hits.append(cand)
            elif stem.startswith("pr_ebon_"):
                cand = "tools/assets/build_ebon_hawk_overhaul.py"
                if (repo / cand).is_file():
                    hits.append(cand)
            elif stem.startswith("pr_env_"):
                cand = "tools/assets/build_env_overhaul_glb.py"
                if (repo / cand).is_file():
                    hits.append(cand)
            elif stem.startswith(("pr_tel_atrium", "pr_tel_tree")):
                cand = "tools/assets/build_telos_atrium_trees.py"
                if (repo / cand).is_file():
                    hits.append(cand)
            elif stem.startswith("pr_tel_"):
                cand = "tools/assets/build_telos_props.py"
                if (repo / cand).is_file():
                    hits.append(cand)
        mapping[glb_name] = sorted(set(hits))
    return mapping


# ---------------------------------------------------------------------------
# Remediation Batch Grouping & Markdown Report Generation
# ---------------------------------------------------------------------------

def classify_remediation_batch(r: GlbAuditResult) -> str:
    n = r.name.lower()
    b_join = " ".join(r.builders).lower()
    if "ebon" in n or "ebon_hawk" in b_join:
        return "Batch 1: Ebon Hawk Interior & Props"
    if "czerka" in n or "czerka" in b_join or "cubicle" in n or "stall" in n:
        return "Batch 2: Czerka Office, Cubicles & Market Stalls"
    if n.startswith(("pr_w_", "w_")) or "weapon" in b_join or "saber" in n or "blaster" in n:
        return "Batch 3: Weapons & Lightsabers (Emissive / PBR Pass)"
    if n.startswith(("pr_cit_", "pr_tsf_", "pr_offgrid")) or "citadel" in b_join or "tsf" in b_join:
        return "Batch 4: Citadel Station, Off-Grid & TSF Props"
    if n.startswith(("pr_tel_", "pr_polar")) or "telos" in b_join or "polar" in b_join:
        return "Batch 5: Telos Surface, Atrium Flora & Polar Plateau"
    if n.startswith(("pr_per_", "pr_har_")) or "peragus" in b_join or "harbinger" in b_join:
        return "Batch 6: Peragus & Harbinger Remasters"
    if n.startswith(("pr_nar_", "pr_ond_", "pr_dxn_", "pr_mal_", "pr_kor_", "pr_dan_")):
        return "Batch 7: Planet Remasters (Nar Shaddaa / Onderon / Dxun / Malachor / Korriban / Dantooine)"
    if n.startswith("pr_env_") or "env_overhaul" in b_join:
        return "Batch 8: Shared Environment Overhaul Props"
    if any(k in n for k in ("brianna", "mikal", "atton", "visas", "mira", "kreia", "baodur", "mandalore", "diplomat", "hk", "t3", "nihilus", "sion", "emperor", "golem", "droid")):
        return "Batch 9: Characters, Companions & Droids"
    return "Batch 10: General Pack Models & Legacy Props"


def render_markdown_report(
    repo: Path,
    head_rev: str,
    glb_results: Sequence[GlbAuditResult],
    tex_summaries: Sequence[TextureDirSummary],
    wave_notes: bool = True,
) -> str:
    total = len(glb_results)
    tracked_cnt = sum(1 for r in glb_results if r.git_tracked)
    untracked_cnt = total - tracked_cnt
    clean = [r for r in glb_results if not r.blockers]
    clean_strict = [r for r in glb_results if not r.issues]
    flagged = [r for r in glb_results if r.blockers]
    warn_only = [r for r in glb_results if not r.blockers and r.warnings]

    class_a = [r for r in glb_results if "A" in r.blocker_classes_hit]
    class_b_blk = [r for r in glb_results if "B" in r.blocker_classes_hit]
    class_b_warn = [r for r in glb_results if "B" in r.classes_hit and "B" not in r.blocker_classes_hit]
    class_c = [r for r in glb_results if "C" in r.blocker_classes_hit]
    class_d_blk = [r for r in glb_results if "D" in r.blocker_classes_hit]
    class_d_uv = [r for r in glb_results if any(i.code == "INVERTED_UV_WINDING" for i in r.issues)]
    class_d_pot = [r for r in glb_results if any(i.code == "NON_POT_TEXTURE" for i in r.issues)]

    lines: List[str] = []
    lines.append("# Project Redemption -- Binary GLB & Custom Texture PBR Audit Report")
    lines.append("")
    lines.append(f"- **Audited Repo Revision:** `{head_rev}` (`tools/qa/audit_pack_pbr.py`)")
    lines.append(f"- **Total `pack/models/*.glb` Audited:** `{total}` (`{tracked_cnt}` git-tracked + `{untracked_cnt}` gitignored local pack models)")
    if wave_notes:
        lines.append("- **In-Flight Wave 7A / 7B Baseline:** Wave 7A (`wave7a-lanec-integrated` @ `38635e7`, 17 GLBs) and Wave 7B (`wave7b-lanec-integrated` @ `8c86cf0`, 20 GLBs) were independently pre-verified with **0 non-exempt PBR failures**, **0 emissive bloom violations**, and **100% POT embedded maps**.")
    lines.append("- **Exemption Policy:** Collision/invisible volumes, translucent `BLEND` glass/canopies/forcefields/water/mist/beams/vials, and explicitly named small indicator LEDs/lights/screens/holos/signs are exempt from mandatory `BC + MR + NM` structural map checks (reported per asset in `Exempt`), while **ALL** materials (exempt and non-exempt) remain subject to Class C bloom-safe emissive limits (`emissiveFactor <= 0.74`, `KHR_materials_emissive_strength <= 1.0`).")
    lines.append("")

    # 1. Executive Summary Table
    lines.append("## 1. Executive Summary")
    lines.append("")
    lines.append("| Metric / Failure Class | Count | Share | Severity / Rule |")
    lines.append("|---|---:|---:|---|")
    pct = lambda n: f"{(100.0 * n / total):.1f}%" if total else "0.0%"
    lines.append(f"| Total GLBs Audited | {total} | 100.0% | `{tracked_cnt}` tracked / `{untracked_cnt}` local pack |")
    lines.append(f"| Zero-Blocker Clean GLBs | {len(clean)} | {pct(len(clean))} | `{len(clean_strict)}` zero-issue + `{len(warn_only)}` warn-only |")
    lines.append(f"| Flagged GLBs (Any BLOCKER) | {len(flagged)} | {pct(len(flagged))} | Fails `--strict` gate |")
    lines.append(f"| **Class A** (Missing `BC` / Flat Untextured Primary Material) | {len(class_a)} | {pct(len(class_a))} | CRITICAL BLOCKER |")
    lines.append(f"| **Class B** (Missing `MR` and/or `NM` on Primary Material) | {len(class_b_blk)} | {pct(len(class_b_blk))} | HIGH BLOCKER (`+{len(class_b_warn)}` flat dummy map WARN) |")
    lines.append(f"| **Class C** (Emissive Bloom: `emissiveFactor > 0.74` or `emissiveStrength > 1.0`) | {len(class_c)} | {pct(len(class_c))} | BLOOM BLOCKER |")
    lines.append(f"| **Class D** (UV Winding / Non-POT / Oversized / Corrupt) | {len(class_d_blk)} | {pct(len(class_d_blk))} | HYGIENE BLOCKER (`{len(class_d_uv)}` inverted UV, `{len(class_d_pot)}` non-POT) |")
    lines.append("")

    # 2. Grouped Remediation Batches
    lines.append("## 2. Grouped Remediation Batches (Mapped to `tools/assets/build_*.py`)")
    lines.append("")
    batches: Dict[str, List[GlbAuditResult]] = defaultdict(list)
    for r in flagged:
        batches[classify_remediation_batch(r)].append(r)

    if not batches:
        lines.append("All audited GLBs passed with zero blockers.")
        lines.append("")
    else:
        def _batch_sort_key(btitle: str) -> Tuple[int, str]:
            m = re.match(r"Batch\s+(\d+):", btitle)
            return (int(m.group(1)) if m else 999, btitle)

        for bname in sorted(batches.keys(), key=_batch_sort_key):
            items = batches[bname]
            b_classes = sorted({c for it in items for c in it.blocker_classes_hit})
            builders = sorted({b for it in items for b in it.builders})
            builder_str = ", ".join(f"`{b}`" for b in builders[:8]) if builders else "_unmapped (check legacy export script)_"
            if len(builders) > 8:
                builder_str += f" (+{len(builders) - 8} more)"
            lines.append(f"### {bname} ({len(items)} flagged GLBs | Classes: `{','.join(b_classes)}`)")
            lines.append("")
            lines.append(f"- **Builder Scripts:** {builder_str}")
            lines.append("- **Failure Breakdown:** " + ", ".join(
                f"Class {cls}={sum(1 for it in items if cls in it.blocker_classes_hit)}"
                for cls in ("A", "B", "C", "D")
                if any(cls in it.blocker_classes_hit for it in items)
            ))
            lines.append("")
            lines.append("| GLB | Tracked | Classes | Key Blockers | Builder |")
            lines.append("|---|---|---|---|---|")
            for it in items:
                cls_str = ",".join(sorted(it.blocker_classes_hit))
                code_counts: Dict[str, int] = defaultdict(int)
                for iss in it.blockers:
                    code_counts[iss.code] += 1
                summary = "; ".join(f"{k}({v})" for k, v in sorted(code_counts.items()))
                b_cell = f"`{it.builders[0]}`" if it.builders else "-"
                if len(it.builders) > 1:
                    b_cell += f" (+{len(it.builders) - 1})"
                tr = "yes" if it.git_tracked else "local"
                lines.append(f"| `{it.name}` | {tr} | `{cls_str}` | {summary} | {b_cell} |")
            lines.append("")

    # 3. Custom Texture Directory Audit
    lines.append("## 3. Custom Texture Directory Audit (`pack/textures/` & `assets/`)")
    lines.append("")
    lines.append("| Tree | Total Files | Valid | Corrupt | Skyboxes | UI / Atlas / QA | PBR Surface Files | PBR Stems (Full BC+N+MR / BC+N / BC-only) | Non-POT PBR |")
    lines.append("|---|---:|---:|---:|---:|---:|---:|---|---:|")
    for ts in tex_summaries:
        lines.append(
            f"| `{ts.tree}` | {ts.total_files} | {ts.valid_files} | {ts.corrupt_files} | "
            f"{ts.skybox_count} | {ts.ui_non_pbr_count} | {ts.pbr_surface_files} | "
            f"{ts.pbr_stems_full_pair} / {ts.pbr_stems_albedo_normal} / {ts.pbr_stems_albedo_only} (of {ts.pbr_stems_total}) | "
            f"{len(ts.non_pot_pbr)} |"
        )
    lines.append("")
    for ts in tex_summaries:
        if ts.corrupt_paths:
            lines.append(f"- **`{ts.tree}` Corrupt Textures ({len(ts.corrupt_paths)}):** " + ", ".join(f"`{p}`" for p in ts.corrupt_paths[:12]))
        if ts.non_pot_pbr:
            lines.append(f"- **`{ts.tree}` Non-POT PBR Textures ({len(ts.non_pot_pbr)}):** " + ", ".join(f"`{p}`" for p in ts.non_pot_pbr[:12]) + (f" (+{len(ts.non_pot_pbr) - 12} more)" if len(ts.non_pot_pbr) > 12 else ""))
        if ts.tree == "pack/textures" and ts.unpaired_pbr_stems:
            lines.append(f"- **`pack/textures` Incomplete PBR Map Stems ({len(ts.unpaired_pbr_stems)}):** " + ", ".join(f"`{u}`" for u in ts.unpaired_pbr_stems[:15]) + (f" (+{len(ts.unpaired_pbr_stems) - 15} more)" if len(ts.unpaired_pbr_stems) > 15 else ""))
    lines.append("")

    # 4. Complete Per-Asset Pass/Fail Table (All GLBs)
    lines.append(f"## 4. Complete Per-Asset Pass/Fail Table ({total} GLBs)")
    lines.append("")
    lines.append("| # | GLB | Tracked | Status | Mats (Chk/Exm) | Imgs (MaxPx) | Max Emissive (F / S) | Inv UV % | Findings |")
    lines.append("|---:|---|---|---|---:|---:|---:|---:|---|")
    for idx, r in enumerate(glb_results, 1):
        tr = "git" if r.git_tracked else "local"
        if r.blockers:
            status = f"FAIL ({','.join(sorted(r.blocker_classes_hit))})"
        elif r.warnings:
            status = "WARN"
        else:
            status = "PASS"
        code_counts: Dict[str, int] = defaultdict(int)
        for iss in r.issues:
            tag = iss.code if iss.severity == "BLOCKER" else f"{iss.code}[W]"
            code_counts[tag] += 1
        findings = "; ".join(f"{k}x{v}" for k, v in sorted(code_counts.items())) if code_counts else "clean"
        lines.append(
            f"| {idx} | `{r.name}` | {tr} | {status} | "
            f"{r.checked_materials}/{r.exempt_materials} | {r.total_images} ({r.max_image_dim}) | "
            f"{r.max_emissive_factor:.2f} / {r.max_emissive_strength:.2f} | "
            f"{r.inverted_uv_pct:.1f}% | {findings} |"
        )
    lines.append("")
    return "\n".join(lines)


# ---------------------------------------------------------------------------
# CLI Entry Point
# ---------------------------------------------------------------------------

def collect_targets(
    repo: Path,
    explicit_paths: Optional[Sequence[str]],
    base_ref: Optional[str],
    delta_mode: bool,
) -> Tuple[List[Path], List[Tuple[Path, str]]]:
    """Returns (glb_paths, [(tex_path, tree_label), ...])."""
    glbs: List[Path] = []
    texs: List[Tuple[Path, str]] = []

    if delta_mode:
        if not base_ref:
            raise SystemExit("error: --delta requires --base <git-ref>")
        for p in git_delta_asset_paths(repo, base_ref):
            if p.suffix.lower() == ".glb":
                glbs.append(p)
            elif p.suffix.lower() in TEXTURE_EXTS:
                rel = p.relative_to(repo).as_posix()
                tree = "pack/textures" if rel.startswith("pack/textures/") else ("assets" if rel.startswith("assets/") else "targeted")
                texs.append((p, tree))
        return sorted(set(glbs)), sorted(set(texs))

    if explicit_paths:
        for raw_p in explicit_paths:
            cand = Path(raw_p)
            if not cand.is_absolute():
                cand = repo / cand
            if cand.is_file():
                if cand.suffix.lower() == ".glb":
                    glbs.append(cand)
                elif cand.suffix.lower() in TEXTURE_EXTS:
                    texs.append((cand, "targeted"))
            elif cand.is_dir():
                for f in sorted(cand.rglob("*")):
                    if not f.is_file():
                        continue
                    suf = f.suffix.lower()
                    if suf == ".glb":
                        glbs.append(f)
                    elif suf in TEXTURE_EXTS:
                        texs.append((f, "targeted"))
            else:
                raise SystemExit(f"error: path not found: {raw_p}")
        return sorted(set(glbs)), sorted(set(texs))

    models_dir = repo / "pack" / "models"
    if models_dir.is_dir():
        glbs.extend(sorted(models_dir.rglob("*.glb")))

    for tree_name in ("pack/textures", "assets"):
        tdir = repo / tree_name
        if tdir.is_dir():
            for f in sorted(tdir.rglob("*")):
                if f.is_file() and f.suffix.lower() in TEXTURE_EXTS:
                    texs.append((f, tree_name))

    return glbs, texs


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(
        description="Binary-GLB & Custom Texture PBR Audit Gate (Rules 7 & 8)."
    )
    parser.add_argument("--repo", default=".", help="Repository root directory (default: .)")
    parser.add_argument("--paths", nargs="+", default=None, help="Specific GLB/texture files or directories to audit")
    parser.add_argument("--base", default=None, help="Git ref for --delta mode")
    parser.add_argument("--delta", action="store_true", help="Audit only added/modified/untracked assets since --base")
    parser.add_argument("--strict", action="store_true", help="Exit 1 on any BLOCKER violation")
    parser.add_argument("--skip-flat-check", action="store_true", help="Skip embedded MR/normal pixel flatness sampling")
    parser.add_argument("--json", dest="json_out", default=None, help="Write full structured JSON audit to path")
    parser.add_argument("--report-md", dest="report_md", default=None, help="Write Markdown audit report to path")
    args = parser.parse_args(argv)

    repo = Path(args.repo).resolve()
    if not repo.is_dir():
        print(f"error: repo directory does not exist: {repo}", file=sys.stderr)
        return 2

    tracked = git_ls_tracked(repo)
    head_rev = git_rev_short(repo)
    glb_paths, tex_paths = collect_targets(repo, args.paths, args.base, args.delta)

    builders_map = map_glbs_to_builders(repo, [p.name for p in glb_paths])

    glb_results: List[GlbAuditResult] = []
    for gp in glb_paths:
        try:
            rel = gp.resolve().relative_to(repo).as_posix()
        except ValueError:
            rel = gp.name
        res = audit_glb_file(
            gp,
            rel_path=rel,
            git_tracked=(rel in tracked),
            builders=builders_map.get(gp.name, []),
            skip_flat_check=args.skip_flat_check,
        )
        glb_results.append(res)

    tex_by_tree: Dict[str, List[TextureFileResult]] = defaultdict(list)
    for tp, tree in tex_paths:
        try:
            rel = tp.resolve().relative_to(repo).as_posix()
        except ValueError:
            rel = tp.name
        tex_by_tree[tree].append(audit_texture_file(tp, rel, tree))

    tex_summaries: List[TextureDirSummary] = []
    for tree in ("pack/textures", "assets", "targeted"):
        if tree in tex_by_tree or (not args.delta and not args.paths and tree in ("pack/textures", "assets")):
            tex_summaries.append(summarize_textures(tex_by_tree.get(tree, []), tree))

    total_blockers = sum(len(r.blockers) for r in glb_results)
    total_warnings = sum(len(r.warnings) for r in glb_results)
    flagged_glbs = sum(1 for r in glb_results if r.blockers)
    corrupt_texs = sum(ts.corrupt_files for ts in tex_summaries)
    non_pot_pbr_texs = sum(len(ts.non_pot_pbr) for ts in tex_summaries)
    tex_blockers = corrupt_texs + non_pot_pbr_texs

    if args.json_out:
        out_payload = {
            "repo": str(repo),
            "head": head_rev,
            "pil_available": PILImage is not None,
            "numpy_available": np is not None,
            "summary": {
                "glbs_audited": len(glb_results),
                "glbs_clean": len(glb_results) - flagged_glbs,
                "glbs_flagged": flagged_glbs,
                "glb_blockers": total_blockers,
                "glb_warnings": total_warnings,
                "texture_blockers": tex_blockers,
            },
            "glbs": [asdict(r) for r in glb_results],
            "texture_trees": [asdict(ts) for ts in tex_summaries],
        }
        jpath = Path(args.json_out)
        jpath.parent.mkdir(parents=True, exist_ok=True)
        jpath.write_text(json.dumps(out_payload, indent=2, ensure_ascii=True) + "\n", encoding="utf-8")

    if args.report_md:
        md = render_markdown_report(repo, head_rev, glb_results, tex_summaries, wave_notes=not args.delta and not args.paths)
        mpath = Path(args.report_md)
        mpath.parent.mkdir(parents=True, exist_ok=True)
        mpath.write_text(md, encoding="utf-8")

    # Concise pure-ASCII stdout summary
    print(
        f"PBR_AUDIT head={head_rev} glbs={len(glb_results)} clean={len(glb_results) - flagged_glbs} "
        f"flagged={flagged_glbs} glb_blockers={total_blockers} glb_warns={total_warnings} "
        f"tex_files={sum(ts.total_files for ts in tex_summaries)} tex_blockers={tex_blockers}"
    )
    for r in glb_results:
        for iss in r.blockers:
            print(f"  [BLOCKER/{iss.failure_class}] {iss.asset} :: {iss.subject} :: {iss.code} -- {iss.detail}")
    for ts in tex_summaries:
        for p in ts.corrupt_paths[:20]:
            print(f"  [BLOCKER/D] {ts.tree} :: CORRUPT_TEXTURE -- {p}")
        for p in ts.non_pot_pbr[:20]:
            print(f"  [BLOCKER/D] {ts.tree} :: NON_POT_PBR_TEXTURE -- {p}")

    if args.strict and (total_blockers > 0 or tex_blockers > 0):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
