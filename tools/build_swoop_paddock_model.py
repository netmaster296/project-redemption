"""Generate the clean-room, Telos-style modular Star Wars Side Pit-Stop Bay & Launch Deck
(`pr_swoop_paddock.glb`) with baked 1024x1024 weathered durasteel PBR textures.

Spatial layout (Odyssey world space: +Y = down track, +X = right, +Z = up;
converted to glTF Y-up `(x, z, -y)` at export):
  - X = -9.0 .. -1.0 : Covered Modular Side Pit-Stop Garage Bay (Telos angled bulkhead
                       wall, 6 chamfered steel roof ribs, cantilevered hangar canopy,
                       recessed warm-white industrial overhead light strips, fuel conduits,
                       and 3 open drive-out pit stalls for real KOTOR II swoop bikes & crew).
  - X = -1.0 .. +9.0 : Open Swoop Launch Apron & Starting Grid looking straight down the
                       real planetary swoop tunnel / skyway, framed by a weathered steel
                       overhead start-signal truss and pit-lane caution striping.

Zero retail assets or copyrighted files are referenced; all geometry and weathered
durasteel textures are generated procedurally.
"""
from __future__ import annotations

import io
import json
import math
import os
import struct
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter


def make_floor_texture(size: int = 1024) -> bytes:
    """Weathered Telos durasteel hangar deck plating + grated pit bay + caution stripe."""
    rng = np.random.default_rng(200402)
    base = np.zeros((size, size, 3), dtype=np.float32)
    # Brushed cool slate-steel base matching Telos Citadel Station
    base[:, :, 0] = 74.0
    base[:, :, 1] = 80.0
    base[:, :, 2] = 88.0
    # Fine horizontal/vertical brushed metal noise + subtle oil grime blotches
    grain = rng.normal(0.0, 4.5, (size, size, 1))
    streak = rng.normal(0.0, 2.8, (size, 1, 1))
    base += grain + streak
    img = Image.fromarray(np.clip(base, 0, 255).astype(np.uint8), mode="RGB")

    # Oil grime & wear patches
    grime = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    gd = ImageDraw.Draw(grime)
    for _ in range(36):
        cx = int(rng.integers(40, size - 40))
        cy = int(rng.integers(40, size - 40))
        rx = int(rng.integers(24, 95))
        ry = int(rng.integers(20, 85))
        a = int(rng.integers(14, 38))
        gd.ellipse((cx - rx, cy - ry, cx + rx, cy + ry), fill=(22, 24, 28, a))
    grime = grime.filter(ImageFilter.GaussianBlur(radius=14))
    img = Image.alpha_composite(img.convert("RGBA"), grime).convert("RGB")

    d = ImageDraw.Draw(img)
    # Modular square durasteel floor panels (8x8 grid)
    step = size // 8
    for i in range(9):
        p = i * step
        # Dark panel seam + subtle bright beveled highlight
        d.line([(p, 0), (p, size)], fill=(34, 38, 44), width=3)
        d.line([(min(p + 3, size - 1), 0), (min(p + 3, size - 1), size)], fill=(96, 104, 114), width=1)
        d.line([(0, p), (size, p)], fill=(34, 38, 44), width=3)
        d.line([(0, min(p + 3, size - 1)), (size, min(p + 3, size - 1))], fill=(96, 104, 114), width=1)
    # Corner rivets & inner panel recesses
    for gx in range(8):
        for gy in range(8):
            x0, y0 = gx * step, gy * step
            x1, y1 = x0 + step, y0 + step
            # Subtle inner recessed plate variation
            if (gx + gy) % 2 == 0:
                d.rectangle((x0 + 8, y0 + 8, x1 - 8, y1 - 8), outline=(56, 62, 70), width=2)
            for rx in (x0 + 12, x1 - 14):
                for ry in (y0 + 12, y1 - 14):
                    d.ellipse((rx - 2, ry - 2, rx + 2, ry + 2), fill=(40, 44, 50))
                    d.point((rx - 1, ry - 1), fill=(116, 124, 134))

    # Recessed industrial maintenance grating strips on left side (covered pit bay floor, u = 0.08..0.42)
    for gx0, gx1 in ((int(size * 0.10), int(size * 0.22)), (int(size * 0.28), int(size * 0.39))):
        d.rectangle((gx0, 32, gx1, size - 32), fill=(36, 40, 46), outline=(24, 27, 32), width=3)
        for y in range(40, size - 36, 12):
            d.rectangle((gx0 + 6, y, gx1 - 6, y + 5), fill=(62, 68, 76))
        for x in range(gx0 + 18, gx1 - 10, 26):
            d.line([(x, 34), (x, size - 34)], fill=(48, 53, 60), width=3)

    # Pit-lane yellow/black Star Wars caution stripe right along X = -1.0 (u = 0.445)
    sx0 = int(size * 0.435)
    sx1 = int(size * 0.462)
    d.rectangle((sx0, 0, sx1, size), fill=(192, 146, 36))
    for y in range(-size, size * 2, 34):
        poly = [(sx0, y), (sx1, y + 22), (sx1, y + 38), (sx0, y + 16)]
        d.polygon(poly, fill=(32, 34, 38))
    # Subtle scuffing over the caution stripe so it feels lived-in
    d.line([(sx0, 0), (sx0, size)], fill=(28, 30, 34), width=2)
    d.line([(sx1, 0), (sx1, size)], fill=(28, 30, 34), width=2)

    # Launch lane faded directional centerline on right half (u = 0.72)
    cx = int(size * 0.72)
    for y in range(48, size - 48, 96):
        d.rectangle((cx - 5, y, cx + 5, y + 48), fill=(142, 150, 158))
    # Checkered start line strip near Y = +8.5 (v = 0.14..0.18)
    sy0, sy1 = int(size * 0.13), int(size * 0.175)
    sq = (sy1 - sy0) // 2
    for xi in range(int(size * 0.48), int(size * 0.96), sq):
        for row in range(2):
            col = (182, 188, 194) if ((xi // sq + row) % 2 == 0) else (34, 38, 44)
            d.rectangle((xi, sy0 + row * sq, min(xi + sq, int(size * 0.96)), sy0 + (row + 1) * sq), fill=col)

    buf = io.BytesIO()
    img.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def make_bulkhead_texture(size: int = 1024) -> bytes:
    """Telos Citadel Station modular durasteel wall/roof ribs with conduit niches & wear."""
    rng = np.random.default_rng(200405)
    base = np.zeros((size, size, 3), dtype=np.float32)
    # Warm steel-grey Telos hull plate palette
    base[:, :, 0] = 92.0
    base[:, :, 1] = 98.0
    base[:, :, 2] = 106.0
    base += rng.normal(0.0, 4.0, (size, size, 1))
    img = Image.fromarray(np.clip(base, 0, 255).astype(np.uint8), mode="RGB")
    d = ImageDraw.Draw(img)

    # Horizontal lower kickplate / wainscoting band (bottom 22%)
    kick_y = int(size * 0.78)
    d.rectangle((0, kick_y, size, size), fill=(58, 63, 70))
    d.line([(0, kick_y), (size, kick_y)], fill=(30, 34, 40), width=5)
    d.line([(0, kick_y + 5), (size, kick_y + 5)], fill=(122, 130, 140), width=2)
    # Subtle muted amber Star Wars station stripe along mid-lower rail
    d.rectangle((0, kick_y - 18, size, kick_y - 6), fill=(176, 124, 42))
    d.line([(0, kick_y - 18), (size, kick_y - 18)], fill=(42, 46, 52), width=2)

    # Upper structural header frieze (top 18%)
    top_y = int(size * 0.18)
    d.rectangle((0, 0, size, top_y), fill=(64, 70, 78))
    d.line([(0, top_y), (size, top_y)], fill=(32, 36, 42), width=5)
    # Vertical structural panel bays (4 modular bays across texture width)
    bay_w = size // 4
    for b in range(4):
        x0 = b * bay_w
        x1 = x0 + bay_w
        # Heavy seam & pilaster border
        d.rectangle((x0, 0, x0 + 18, size), fill=(52, 57, 64))
        d.line([(x0 + 18, 0), (x0 + 18, size)], fill=(28, 32, 38), width=3)
        d.line([(x0 + 21, 0), (x0 + 21, size)], fill=(124, 132, 142), width=2)
        # Chamfered Telos service alcove panel inside each bay
        ax0, ay0 = x0 + 36, top_y + 34
        ax1, ay1 = x1 - 24, kick_y - 44
        d.rectangle((ax0, ay0, ax1, ay1), fill=(76, 82, 90), outline=(38, 42, 48), width=4)
        # Recessed horizontal vent louvers & status bars
        for vy in range(ay0 + 26, ay0 + 120, 18):
            d.rectangle((ax0 + 20, vy, ax1 - 20, vy + 8), fill=(36, 40, 46))
        # Subtle recessed telemetry indicator strip (cool pale-cyan + amber pip)
        d.rectangle((ax0 + 22, ay1 - 58, ax0 + 110, ay1 - 44), fill=(92, 174, 198))
        d.rectangle((ax0 + 124, ay1 - 58, ax0 + 154, ay1 - 44), fill=(208, 148, 52))
        # Corner bolts
        for rx in (ax0 + 10, ax1 - 12):
            for ry in (ay0 + 10, ay1 - 12):
                d.ellipse((rx - 3, ry - 3, rx + 3, ry + 3), fill=(42, 46, 52))

    # Subtle vertical weathering streaks
    streak = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    sd = ImageDraw.Draw(streak)
    for _ in range(45):
        x = int(rng.integers(0, size))
        y0 = int(rng.integers(0, size // 2))
        y1 = min(size, y0 + int(rng.integers(80, 340)))
        sd.line([(x, y0), (x, y1)], fill=(26, 28, 32, int(rng.integers(14, 34))), width=int(rng.integers(2, 6)))
    streak = streak.filter(ImageFilter.GaussianBlur(radius=3))
    img = Image.alpha_composite(img.convert("RGBA"), streak).convert("RGB")

    buf = io.BytesIO()
    img.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def make_rib_texture(size: int = 512) -> bytes:
    """Dark weathered gunmetal structural steel for arches, trusses, stanchions & pipes."""
    rng = np.random.default_rng(200409)
    base = np.zeros((size, size, 3), dtype=np.float32)
    base[:, :, 0] = 56.0
    base[:, :, 1] = 61.0
    base[:, :, 2] = 68.0
    base += rng.normal(0.0, 5.0, (size, size, 1))
    img = Image.fromarray(np.clip(base, 0, 255).astype(np.uint8), mode="RGB")
    d = ImageDraw.Draw(img)
    for y in range(0, size, 64):
        d.line([(0, y), (size, y)], fill=(30, 34, 38), width=3)
        d.line([(0, min(y + 3, size - 1)), (size, min(y + 3, size - 1))], fill=(88, 94, 104), width=1)
        for x in range(24, size, 64):
            d.ellipse((x - 3, y + 10, x + 3, y + 16), fill=(36, 40, 46))
    buf = io.BytesIO()
    img.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


def make_light_texture(size: int = 256) -> bytes:
    """Warm-white Star Wars recessed industrial hangar light diffuser with grill bars."""
    img = Image.new("RGB", (size, size), (244, 232, 206))
    d = ImageDraw.Draw(img)
    d.rectangle((0, 0, size - 1, size - 1), outline=(60, 64, 70), width=10)
    for x in range(32, size - 16, 32):
        d.line([(x, 8), (x, size - 8)], fill=(142, 138, 128), width=4)
    buf = io.BytesIO()
    img.save(buf, format="PNG", optimize=True)
    return buf.getvalue()


class MeshBucket:
    def __init__(self, mat_idx: int) -> None:
        self.mat_idx = mat_idx
        self.pos: list[tuple[float, float, float]] = []
        self.nrm: list[tuple[float, float, float]] = []
        self.uv: list[tuple[float, float]] = []
        self.idx: list[int] = []

    def add_quad_odyssey(
        self,
        p0: tuple[float, float, float],
        p1: tuple[float, float, float],
        p2: tuple[float, float, float],
        p3: tuple[float, float, float],
        uv0: tuple[float, float] = (0.0, 0.0),
        uv1: tuple[float, float] = (1.0, 0.0),
        uv2: tuple[float, float] = (1.0, 1.0),
        uv3: tuple[float, float] = (0.0, 1.0),
    ) -> None:
        """Adds a quad in Odyssey coordinates `(x, y, z)`, auto-converting to glTF `(x, z, -y)`."""
        pts = [(x, z, -y) for (x, y, z) in (p0, p1, p2, p3)]
        e1 = (pts[1][0] - pts[0][0], pts[1][1] - pts[0][1], pts[1][2] - pts[0][2])
        e2 = (pts[2][0] - pts[0][0], pts[2][1] - pts[0][1], pts[2][2] - pts[0][2])
        nx = e1[1] * e2[2] - e1[2] * e2[1]
        ny = e1[2] * e2[0] - e1[0] * e2[2]
        nz = e1[0] * e2[1] - e1[1] * e2[0]
        ln = math.sqrt(nx * nx + ny * ny + nz * nz) or 1.0
        n = (nx / ln, ny / ln, nz / ln)
        base = len(self.pos)
        for p, t in zip(pts, (uv0, uv1, uv2, uv3)):
            self.pos.append(p)
            self.nrm.append(n)
            self.uv.append(t)
        self.idx.extend([base, base + 1, base + 2, base, base + 2, base + 3])

    def add_box_odyssey(
        self,
        x0: float,
        x1: float,
        y0: float,
        y1: float,
        z0: float,
        z1: float,
        uv_scale: float = 0.25,
        planar_floor_uv: bool = False,
    ) -> None:
        if planar_floor_uv:
            # Map the full -9..+9 x -12..+12 floor deck onto 0..1 UVs directly
            def fuv(x: float, y: float) -> tuple[float, float]:
                return ((x + 9.0) / 18.0, (12.0 - y) / 24.0)

            self.add_quad_odyssey(
                (x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1),
                fuv(x0, y0), fuv(x1, y0), fuv(x1, y1), fuv(x0, y1),
            )
            # Bottom & sides use tiled metal UVs
            u_x, u_y, u_z = (x1 - x0) * uv_scale, (y1 - y0) * uv_scale, (z1 - z0) * uv_scale
            self.add_quad_odyssey((x0, y1, z0), (x1, y1, z0), (x1, y0, z0), (x0, y0, z0), (0, 0), (u_x, 0), (u_x, u_y), (0, u_y))
            self.add_quad_odyssey((x0, y0, z0), (x1, y0, z0), (x1, y0, z1), (x0, y0, z1), (0, 0), (u_x, 0), (u_x, u_z), (0, u_z))
            self.add_quad_odyssey((x1, y1, z0), (x0, y1, z0), (x0, y1, z1), (x1, y1, z1), (0, 0), (u_x, 0), (u_x, u_z), (0, u_z))
            self.add_quad_odyssey((x0, y1, z0), (x0, y0, z0), (x0, y0, z1), (x0, y1, z1), (0, 0), (u_y, 0), (u_y, u_z), (0, u_z))
            self.add_quad_odyssey((x1, y0, z0), (x1, y1, z0), (x1, y1, z1), (x1, y0, z1), (0, 0), (u_y, 0), (u_y, u_z), (0, u_z))
            return

        u_x = max(0.2, (x1 - x0) * uv_scale)
        u_y = max(0.2, (y1 - y0) * uv_scale)
        u_z = max(0.2, (z1 - z0) * uv_scale)
        # Top (+Z)
        self.add_quad_odyssey((x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1), (0, 0), (u_x, 0), (u_x, u_y), (0, u_y))
        # Bottom (-Z)
        self.add_quad_odyssey((x0, y1, z0), (x1, y1, z0), (x1, y0, z0), (x0, y0, z0), (0, 0), (u_x, 0), (u_x, u_y), (0, u_y))
        # Front (-Y)
        self.add_quad_odyssey((x0, y0, z0), (x1, y0, z0), (x1, y0, z1), (x0, y0, z1), (0, 0), (u_x, 0), (u_x, u_z), (0, u_z))
        # Back (+Y)
        self.add_quad_odyssey((x1, y1, z0), (x0, y1, z0), (x0, y1, z1), (x1, y1, z1), (0, 0), (u_x, 0), (u_x, u_z), (0, u_z))
        # Left (-X)
        self.add_quad_odyssey((x0, y1, z0), (x0, y0, z0), (x0, y0, z1), (x0, y1, z1), (0, 0), (u_y, 0), (u_y, u_z), (0, u_z))
        # Right (+X)
        self.add_quad_odyssey((x1, y0, z0), (x1, y1, z0), (x1, y1, z1), (x1, y0, z1), (0, 0), (u_y, 0), (u_y, u_z), (0, u_z))


def build_paddock_glb(out_path: Path) -> None:
    floor_png = make_floor_texture(1024)
    wall_png = make_bulkhead_texture(1024)
    rib_png = make_rib_texture(512)
    light_png = make_light_texture(256)

    # Material indices:
    # 0 = Weathered Telos Hangar Floor (planar UV on main deck)
    # 1 = Telos Modular Bulkhead Panels (back wall, canopy fascia, end alcoves)
    # 2 = Dark Gunmetal Structural Steel (chamfered ribs, stanchions, fuel conduits, start truss)
    # 3 = Warm Industrial Hangar Overhead Lights (emissive diffuser panels)
    # 4 = Muted Amber Pit-Signal Indicator Lights (emissive start gantry lamps)
    buckets = [MeshBucket(i) for i in range(5)]
    b_floor, b_wall, b_steel, b_light, b_amber = buckets

    # 1. Main Walkable Durasteel Deck (-9.0..+9.0 X, -12.0..+12.0 Y, Z = -0.35..0.0)
    b_floor.add_box_odyssey(-9.0, 9.0, -12.0, 12.0, -0.35, 0.0, planar_floor_uv=True)

    # 2. Left-Side Covered Modular Pit-Stop Bay Back Bulkhead Wall (X = -9.0..-8.55, Y = -11.2..+11.2, Z = 0..4.35)
    b_wall.add_box_odyssey(-9.0, -8.55, -11.2, 11.2, 0.0, 4.35, uv_scale=0.18)
    # Heavy lower service bumper & overhead fuel/power conduit manifold running along back wall
    b_steel.add_box_odyssey(-8.55, -8.20, -11.0, 11.0, 0.0, 0.36, uv_scale=0.35)
    b_steel.add_box_odyssey(-8.55, -8.12, -11.0, 11.0, 3.65, 3.92, uv_scale=0.4)
    b_steel.add_box_odyssey(-8.55, -8.22, -11.0, 11.0, 3.30, 3.48, uv_scale=0.4)

    # 3. Covered Modular Pit-Stop Canopy Roof over the LEFT Pit Bay (X = -9.0..-0.75, Y = -11.2..+11.2)
    # Main roof slab + sloped Telos chamfered front valance fascia
    b_wall.add_box_odyssey(-9.0, -0.85, -11.2, 11.2, 4.32, 4.78, uv_scale=0.22)
    # Angled bevel underside trim along the pit-lane opening (-1.25..-0.75)
    b_steel.add_box_odyssey(-1.30, -0.72, -11.3, 11.3, 4.10, 4.86, uv_scale=0.30)
    # Raised roof mechanical spine / ventilation ducting atop the canopy
    b_steel.add_box_odyssey(-7.6, -4.6, -10.4, 10.4, 4.78, 5.20, uv_scale=0.25)

    # 4. Six Telos-Style Chamfered Steel Bulkhead Ribs & Pit-Lane Stanchion Columns
    rib_ys = [-10.8, -6.5, -2.2, 2.2, 6.5, 10.8]
    for ry in rib_ys:
        # Back-wall vertical rib pilaster
        b_steel.add_box_odyssey(-8.62, -7.85, ry - 0.32, ry + 0.32, 0.0, 4.35, uv_scale=0.35)
        # Upper angled knee-brace gusset (signature Star Wars / Telos octagonal rib profile!)
        b_steel.add_box_odyssey(-8.20, -7.15, ry - 0.26, ry + 0.26, 3.55, 4.35, uv_scale=0.35)
        # Overhead horizontal roof truss rib spanning across the covered pit bay
        b_steel.add_box_odyssey(-8.55, -0.85, ry - 0.24, ry + 0.24, 4.02, 4.36, uv_scale=0.35)

    # Four sturdy trackside stanchion columns along X = -1.25 (leaving wide open drive-out stalls!)
    for cy in (-10.8, -3.6, 3.6, 10.8):
        # Chamfered column base plinth
        b_steel.add_box_odyssey(-1.55, -0.88, cy - 0.42, cy + 0.42, 0.0, 0.52, uv_scale=0.45)
        # Main vertical steel I-column
        b_steel.add_box_odyssey(-1.42, -1.00, cy - 0.28, cy + 0.28, 0.52, 4.18, uv_scale=0.35)
        # Upper capital bracket
        b_steel.add_box_odyssey(-1.58, -0.86, cy - 0.36, cy + 0.36, 3.72, 4.18, uv_scale=0.45)
        # Subtle warm amber pit-bay marker lamp facing the launch lane
        b_amber.add_box_odyssey(-0.98, -0.90, cy - 0.14, cy + 0.14, 2.85, 3.25, uv_scale=1.0)

    # 5. Recessed Warm-White Industrial Hangar Ceiling Light Panels under the Pit-Stop Canopy
    for ly in (-8.65, -4.35, 0.0, 4.35, 8.65):
        # Outer dark light housing frame
        b_steel.add_box_odyssey(-6.4, -3.0, ly - 0.62, ly + 0.62, 4.22, 4.34, uv_scale=0.5)
        # Emissive warm-white recessed diffuser panel
        b_light.add_box_odyssey(-6.2, -3.2, ly - 0.48, ly + 0.48, 4.18, 4.24, uv_scale=1.0)

    # 6. Modular End-Wall Alcove Wing Bulkheads (enclosing rear/front ends of the side pit bay
    #    while keeping wide open walkways from -4.8..-1.3 so the party walks freely around!)
    for ey in (-11.1, 10.65):
        b_wall.add_box_odyssey(-8.9, -4.9, ey, ey + 0.45, 0.0, 4.35, uv_scale=0.22)
        b_steel.add_box_odyssey(-5.15, -4.75, ey - 0.08, ey + 0.52, 0.0, 4.35, uv_scale=0.35)

    # 7. Right-Side Low Trackside Safety Wall & Marshal Pit Barrier (X = +8.25..+8.95)
    #    Open overhead so the real Telos orange rings / Nar Shaddaa stadium / Onderon sky shine!
    b_wall.add_box_odyssey(8.25, 8.95, -11.2, 11.2, 0.0, 1.18, uv_scale=0.25)
    b_steel.add_box_odyssey(8.15, 8.98, -11.2, 11.2, 1.18, 1.34, uv_scale=0.35)
    for py in (-10.5, -3.5, 3.5, 10.5):
        b_steel.add_box_odyssey(8.05, 8.95, py - 0.30, py + 0.30, 0.0, 1.55, uv_scale=0.40)

    # 8. Weathered Steel Launch-Lane Starting Signal Truss at Y = +9.8 (open track side only,
    #    bridging seamlessly from the Pit-Stop Canopy over the launch runway to the right wall!)
    b_steel.add_box_odyssey(7.95, 8.85, 9.45, 10.25, 0.0, 5.25, uv_scale=0.30)
    b_steel.add_box_odyssey(-1.40, 8.85, 9.55, 10.15, 4.55, 5.25, uv_scale=0.25)
    # Three recessed Star Wars amber starting-grid countdown signal housings
    for sx in (1.6, 3.6, 5.6):
        b_steel.add_box_odyssey(sx - 0.48, sx + 0.48, 9.36, 9.58, 4.62, 5.14, uv_scale=0.5)
        b_amber.add_box_odyssey(sx - 0.34, sx + 0.34, 9.32, 9.40, 4.74, 5.02, uv_scale=1.0)

    # --- Assemble GLB 2.0 with embedded PNG images & PBR materials ---
    bin_chunks = bytearray()
    buffer_views: list[dict] = []
    accessors: list[dict] = []
    images_json: list[dict] = []
    textures_json: list[dict] = []

    def append_bytes(raw: bytes, target: int | None = None) -> int:
        while len(bin_chunks) % 4 != 0:
            bin_chunks.append(0)
        offset = len(bin_chunks)
        bin_chunks.extend(raw)
        bv = {"buffer": 0, "byteOffset": offset, "byteLength": len(raw)}
        if target is not None:
            bv["target"] = target
        bv_idx = len(buffer_views)
        buffer_views.append(bv)
        return bv_idx

    for idx_img, png_bytes in enumerate((floor_png, wall_png, rib_png, light_png)):
        bv_img = append_bytes(png_bytes)
        images_json.append({"bufferView": bv_img, "mimeType": "image/png"})
        textures_json.append({"sampler": 0, "source": idx_img})

    materials = [
        {
            "name": "telos_hangar_floor",
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": 0},
                "metallicFactor": 0.42,
                "roughnessFactor": 0.56,
            },
        },
        {
            "name": "telos_modular_bulkhead",
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": 1},
                "metallicFactor": 0.48,
                "roughnessFactor": 0.48,
            },
        },
        {
            "name": "gunmetal_structural_steel",
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": 2},
                "metallicFactor": 0.64,
                "roughnessFactor": 0.42,
            },
        },
        {
            "name": "hangar_overhead_light",
            "pbrMetallicRoughness": {
                "baseColorTexture": {"index": 3},
                "metallicFactor": 0.05,
                "roughnessFactor": 0.25,
            },
            "emissiveFactor": [0.95, 0.88, 0.72],
        },
        {
            "name": "pit_signal_amber",
            "pbrMetallicRoughness": {
                "baseColorFactor": [0.98, 0.66, 0.18, 1.0],
                "metallicFactor": 0.1,
                "roughnessFactor": 0.22,
            },
            "emissiveFactor": [0.92, 0.56, 0.14],
        },
    ]

    primitives: list[dict] = []
    for b in buckets:
        if not b.idx:
            continue
        p_raw = b"".join(struct.pack("<fff", *p) for p in b.pos)
        n_raw = b"".join(struct.pack("<fff", *n) for n in b.nrm)
        t_raw = b"".join(struct.pack("<ff", *t) for t in b.uv)
        i_raw = b"".join(struct.pack("<I", i) for i in b.idx)

        bv_p = append_bytes(p_raw, 34962)
        bv_n = append_bytes(n_raw, 34962)
        bv_t = append_bytes(t_raw, 34962)
        bv_i = append_bytes(i_raw, 34963)

        pmin = [min(p[k] for p in b.pos) for k in range(3)]
        pmax = [max(p[k] for p in b.pos) for k in range(3)]

        acc_p = len(accessors)
        accessors.append({
            "bufferView": bv_p, "componentType": 5126, "count": len(b.pos),
            "type": "VEC3", "min": pmin, "max": pmax,
        })
        acc_n = len(accessors)
        accessors.append({
            "bufferView": bv_n, "componentType": 5126, "count": len(b.nrm), "type": "VEC3",
        })
        acc_t = len(accessors)
        accessors.append({
            "bufferView": bv_t, "componentType": 5126, "count": len(b.uv), "type": "VEC2",
        })
        acc_i = len(accessors)
        accessors.append({
            "bufferView": bv_i, "componentType": 5125, "count": len(b.idx), "type": "SCALAR",
        })
        primitives.append({
            "attributes": {"POSITION": acc_p, "NORMAL": acc_n, "TEXCOORD_0": acc_t},
            "indices": acc_i,
            "material": b.mat_idx,
        })

    while len(bin_chunks) % 4 != 0:
        bin_chunks.append(0)

    gltf = {
        "asset": {"version": "2.0", "generator": "ProjectRedemption SwoopPitBayBuilder v2"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": "pr_swoop_paddock", "mesh": 0}],
        "meshes": [{"name": "pr_swoop_paddock_mesh", "primitives": primitives}],
        "samplers": [{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}],
        "images": images_json,
        "textures": textures_json,
        "materials": materials,
        "buffers": [{"byteLength": len(bin_chunks)}],
        "bufferViews": buffer_views,
        "accessors": accessors,
    }
    json_bytes = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
    while len(json_bytes) % 4 != 0:
        json_bytes += b" "

    total_len = 12 + 8 + len(json_bytes) + 8 + len(bin_chunks)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    with open(out_path, "wb") as f:
        f.write(struct.pack("<III", 0x46546C67, 2, total_len))
        f.write(struct.pack("<II", len(json_bytes), 0x4E4F534A))
        f.write(json_bytes)
        f.write(struct.pack("<II", len(bin_chunks), 0x004E4942))
        f.write(bin_chunks)
    print(f"Wrote {out_path} ({total_len:,} bytes, {len(primitives)} textured PBR prims)")


if __name__ == "__main__":
    import argparse

    repo_root = Path(__file__).resolve().parents[1]
    default_pack = Path(os.environ.get("PR_PACK_DIR", str(repo_root / "pack")))
    ap = argparse.ArgumentParser(description="Build pr_swoop_paddock.glb")
    ap.add_argument("--out-dir", type=Path, default=default_pack / "models", help="Output directory for .glb")
    args = ap.parse_args()
    build_paddock_glb(args.out_dir / "pr_swoop_paddock.glb")
