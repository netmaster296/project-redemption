#!/usr/bin/env python3
"""
Project Redemption — Mandalorian Wars Tactical War-Table & Holocron Projector (`pr_tact_holo.glb`)

Clean-room Cook-Torrance PBR `.glb` hero prop for the "Echoes of the Mandalorian Wars:
Tactical Savant (INT-to-Combat)" plot beat on Peragus Hangar (`106per`) and Ebon Hawk (`003ebo`).
"""

from __future__ import annotations

import argparse
import math
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector


def _fbm(h: int, w: int, seed: int, octaves: int = 4) -> np.ndarray:
    rng = np.random.default_rng(seed)
    out = np.zeros((h, w), dtype=np.float32)
    amp, norm = 0.5, 0.0
    for i in range(octaves):
        step = max(2, 1 << (octaves - i + 2))
        gh, gw = max(2, h // step), max(2, w // step)
        grid = rng.random((gh, gw), dtype=np.float32)
        ys = np.linspace(0, gh, h, endpoint=False, dtype=np.float32)
        xs = np.linspace(0, gw, w, endpoint=False, dtype=np.float32)
        y0, x0 = np.floor(ys).astype(np.int32) % gh, np.floor(xs).astype(np.int32) % gw
        y1, x1 = (y0 + 1) % gh, (x0 + 1) % gw
        fy = (ys - np.floor(ys))[:, None]
        fx = (xs - np.floor(xs))[None, :]
        fy = fy * fy * (3.0 - 2.0 * fy)
        fx = fx * fx * (3.0 - 2.0 * fx)
        v00, v10 = grid[y0[:, None], x0[None, :]], grid[y0[:, None], x1[None, :]]
        v01, v11 = grid[y1[:, None], x0[None, :]], grid[y1[:, None], x1[None, :]]
        out += ((v00 * (1 - fx) + v10 * fx) * (1 - fy) + (v01 * (1 - fx) + v11 * fx) * fy) * amp
        norm += amp
        amp *= 0.5
    return out / max(norm, 1e-6)


def height_to_normal(height: np.ndarray, strength: float = 2.6) -> np.ndarray:
    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * strength
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * strength
    nx, ny, nz = -gx, -gy, np.ones_like(height)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    return np.clip(np.stack([nx * inv * 0.5 + 0.5, ny * inv * 0.5 + 0.5, nz * inv * 0.5 + 0.5], axis=-1), 0.0, 1.0).astype(np.float32)


def write_png_and_load(name: str, arr: np.ndarray, tmp_dir: Path, non_color: bool = False) -> bpy.types.Image:
    h, w, c = arr.shape
    rgba = np.concatenate([arr, np.ones((h, w, 1), dtype=np.float32)], axis=-1) if c == 3 else arr
    rgba = np.clip(rgba, 0.0, 1.0).astype(np.float32)
    png_path = tmp_dir / f"{name}.png"
    tmp_img = bpy.data.images.new(name=f"_tmp_{name}", width=w, height=h, alpha=True, float_buffer=False)
    tmp_img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    tmp_img.pixels.foreach_set(np.flipud(rgba).reshape(-1).tolist())
    tmp_img.update()
    tmp_img.filepath_raw = str(png_path)
    tmp_img.file_format = "PNG"
    tmp_img.save()
    bpy.data.images.remove(tmp_img)
    loaded = bpy.data.images.load(str(png_path), check_existing=False)
    loaded.name = name
    loaded.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    loaded.pack()
    return loaded


def build_pbr_material(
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
    tex_base.image = write_png_and_load(f"{name}_base", albedo, tmp_dir, non_color=False)
    nt.links.new(tex_base.outputs["Color"], bsdf.inputs["Base Color"])
    if alpha_mode == "BLEND":
        mat.blend_method = "BLEND"
        nt.links.new(tex_base.outputs["Alpha"], bsdf.inputs["Alpha"])

    if orm is not None:
        tex_orm = nt.nodes.new("ShaderNodeTexImage")
        tex_orm.image = write_png_and_load(f"{name}_orm", orm, tmp_dir, non_color=True)
        sep = nt.nodes.new("ShaderNodeSeparateColor")
        nt.links.new(tex_orm.outputs["Color"], sep.inputs["Color"])
        nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
        nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])
    else:
        bsdf.inputs["Metallic"].default_value = metallic
        bsdf.inputs["Roughness"].default_value = roughness

    if normal is not None:
        tex_n = nt.nodes.new("ShaderNodeTexImage")
        tex_n.image = write_png_and_load(f"{name}_nrm", normal, tmp_dir, non_color=True)
        nmap = nt.nodes.new("ShaderNodeNormalMap")
        nmap.inputs["Strength"].default_value = 1.0
        nt.links.new(tex_n.outputs["Color"], nmap.inputs["Color"])
        nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])

    if emissive is not None:
        tex_em = nt.nodes.new("ShaderNodeTexImage")
        tex_em.image = write_png_and_load(f"{name}_em", emissive, tmp_dir, non_color=False)
        nt.links.new(tex_em.outputs["Color"], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = min(float(emissive_strength), 0.72)
    return mat


def ensure_positive_uvs(bm: bmesh.types.BMesh) -> None:
    uv_layer = bm.loops.layers.uv.active
    if uv_layer is None:
        return
    for face in bm.faces:
        loops = list(face.loops)
        if len(loops) < 3:
            continue
        area2 = 0.0
        for i in range(len(loops)):
            u0, v0 = loops[i][uv_layer].uv
            u1, v1 = loops[(i + 1) % len(loops)][uv_layer].uv
            area2 += u0 * v1 - u1 * v0
        if area2 < -1e-9:
            for loop in loops:
                u, v = loop[uv_layer].uv
                loop[uv_layer].uv = (-u, v)


def auto_box_uv(bm: bmesh.types.BMesh, scale: float = 0.6) -> None:
    uv_layer = bm.loops.layers.uv.verify()
    for face in bm.faces:
        n = face.normal
        ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
        for lp in face.loops:
            co = lp.vert.co
            lp[uv_layer].uv = (co.x * scale, co.y * scale) if (az >= ax and az >= ay) else (
                (co.y * scale, co.z * scale) if ax >= ay else (co.x * scale, co.z * scale)
            )
    ensure_positive_uvs(bm)


def make_mesh_obj(name: str, bm: bmesh.types.BMesh, mat: bpy.types.Material, smooth: bool = False) -> bpy.types.Object:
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


def _merge(parent: bmesh.types.BMesh, sub: bmesh.types.BMesh) -> None:
    tmp = bpy.data.meshes.new("_tmp")
    sub.to_mesh(tmp)
    sub.free()
    parent.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def add_box(bm: bmesh.types.BMesh, c: tuple[float, float, float], s: tuple[float, float, float], bev: float = 0.02, rot: tuple[float, float, float] = (0, 0, 0)) -> None:
    sub = bmesh.new()
    bmesh.ops.create_cube(sub, size=1.0)
    bmesh.ops.scale(sub, vec=Vector(s), verts=sub.verts)
    if bev > 0.001:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=min(bev, min(s) * 0.25), segments=2, affect="EDGES")
    bmesh.ops.transform(sub, matrix=Matrix.Translation(Vector(c)) @ Euler(rot, "XYZ").to_matrix().to_4x4(), verts=sub.verts)
    auto_box_uv(sub)
    _merge(bm, sub)


def add_cyl(bm: bmesh.types.BMesh, c: tuple[float, float, float], r1: float, r2: float, d: float, segs: int = 16, rot: tuple[float, float, float] = (0, 0, 0)) -> None:
    sub = bmesh.new()
    bmesh.ops.create_cone(sub, cap_ends=True, cap_tris=True, segments=segs, radius1=r1, radius2=r2, depth=d)
    bmesh.ops.transform(sub, matrix=Matrix.Translation(Vector(c)) @ Euler(rot, "XYZ").to_matrix().to_4x4(), verts=sub.verts)
    auto_box_uv(sub)
    _merge(bm, sub)


def add_torus(bm: bmesh.types.BMesh, c: tuple[float, float, float], r_maj: float, r_min: float, rot: tuple[float, float, float] = (0, 0, 0), maj_s: int = 32, min_s: int = 8) -> None:
    sub = bmesh.new()
    uv = sub.loops.layers.uv.verify()
    rings = []
    for i in range(maj_s):
        a = (i / maj_s) * math.tau
        ca, sa = math.cos(a), math.sin(a)
        rings.append([sub.verts.new(Vector(((r_maj + r_min * math.cos(j / min_s * math.tau)) * ca, (r_maj + r_min * math.cos(j / min_s * math.tau)) * sa, r_min * math.sin(j / min_s * math.tau)))) for j in range(min_s)])
    for i in range(maj_s):
        ni = (i + 1) % maj_s
        for j in range(min_s):
            nj = (j + 1) % min_s
            f = sub.faces.new([rings[i][j], rings[ni][j], rings[ni][nj], rings[i][nj]])
            for lp, u in zip(f.loops, [(i / maj_s, j / min_s), ((i + 1) / maj_s, j / min_s), ((i + 1) / maj_s, (j + 1) / min_s), (i / maj_s, (j + 1) / min_s)]):
                lp[uv].uv = u
    bmesh.ops.transform(sub, matrix=Matrix.Translation(Vector(c)) @ Euler(rot, "XYZ").to_matrix().to_4x4(), verts=sub.verts)
    _merge(bm, sub)


def add_quad(bm: bmesh.types.BMesh, c: tuple[float, float, float], w: float, h: float, rot: tuple[float, float, float] = (0, 0, 0)) -> None:
    uv = bm.loops.layers.uv.verify()
    hw, hh = w * 0.5, h * 0.5
    m = Matrix.Translation(Vector(c)) @ Euler(rot, "XYZ").to_matrix().to_4x4()
    vs = [bm.verts.new(m @ p) for p in [Vector((-hw, 0, -hh)), Vector((hw, 0, -hh)), Vector((hw, 0, hh)), Vector((-hw, 0, hh))]]
    f = bm.faces.new(vs)
    for lp, u in zip(f.loops, [(0, 0), (1, 0), (1, 1), (0, 1)]):
        lp[uv].uv = u


def add_holocron_octahedron(bm: bmesh.types.BMesh, c: tuple[float, float, float], r: float) -> None:
    sub = bmesh.new()
    bmesh.ops.create_icosphere(sub, subdivisions=1, radius=r)
    bmesh.ops.transform(sub, matrix=Matrix.Translation(Vector(c)) @ Euler((0.45, 0.35, 0.25), "XYZ").to_matrix().to_4x4(), verts=sub.verts)
    auto_box_uv(sub, scale=1.5)
    _merge(bm, sub)


def build_tactical_holo(tmp_dir: Path) -> list[bpy.types.Object]:
    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
    yy_up = 1.0 - yy
    n1 = _fbm(S, S, 311, 5)
    seams = np.maximum((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.486).astype(np.float32), (np.abs((yy * 2.0) % 1.0 - 0.5) > 0.486).astype(np.float32))

    # 1. Forged Navy-Obsidian Republic Command Hull
    b_obs = np.stack([0.11 + 0.08 * n1 - 0.06 * seams, 0.14 + 0.09 * n1 - 0.06 * seams, 0.20 + 0.11 * n1 - 0.07 * seams], axis=-1)
    orm_obs = np.stack([np.clip(0.92 - 0.4 * seams, 0.35, 1.0), np.clip(0.26 + 0.22 * (1 - n1) + 0.24 * seams, 0.15, 0.82), np.clip(0.86 - 0.3 * seams, 0.4, 0.96)], axis=-1)
    m_obs = build_pbr_material("pr_th_obs", tmp_dir, b_obs, height_to_normal(0.5 + 0.15 * n1 - 0.4 * seams, 2.8), orm_obs)

    # 2. Jedi General Burnished Gold Trim (crisp Republic filigree grooves + beveled inlays)
    nb = _fbm(S, S, 331, 5)
    filigree = np.maximum(
        (np.abs((xx * 4.0) % 1.0 - 0.5) > 0.455).astype(np.float32),
        (np.abs((yy * 4.0) % 1.0 - 0.5) > 0.455).astype(np.float32),
    )
    h_gold = np.clip(0.50 + 0.24 * nb - 0.34 * filigree + 0.14 * np.sin(xx * math.tau * 8.0), 0.0, 1.0)
    b_gold = np.stack([
        0.84 + 0.12 * nb - 0.16 * filigree,
        0.64 + 0.12 * nb - 0.14 * filigree,
        0.22 + 0.08 * nb - 0.06 * filigree,
    ], axis=-1)
    orm_g = np.stack([
        np.clip(0.90 - 0.32 * filigree + 0.10 * nb, 0.45, 1.0),
        np.clip(0.16 + 0.20 * (1 - nb) + 0.22 * filigree, 0.10, 0.58),
        np.clip(0.94 - 0.20 * filigree, 0.65, 0.96),
    ], axis=-1)
    m_gold = build_pbr_material("pr_th_gold", tmp_dir, np.clip(b_gold, 0, 1), height_to_normal(h_gold, 3.4), orm_g)

    # 3. Glowing Sapphire-Cyan & Gold Tactical Emissives (faceted emitter lenses + varied ORM)
    Se = 256
    ye, xe = np.mgrid[0:Se, 0:Se].astype(np.float32) / float(Se)
    ne = _fbm(Se, Se, 347, 4)
    lens_r = 0.5 + 0.5 * np.sin(np.sqrt((xe - 0.5) ** 2 + (ye - 0.5) ** 2) * math.tau * 10.0)
    h_em = np.clip(0.32 + 0.40 * lens_r + 0.28 * ne, 0.0, 1.0)
    nrm_em = height_to_normal(h_em, 3.0)
    orm_em = np.stack([
        np.clip(0.84 + 0.16 * h_em, 0.55, 1.0),
        np.clip(0.12 + 0.22 * (1.0 - lens_r) + 0.10 * ne, 0.08, 0.48),
        np.clip(0.08 + 0.14 * lens_r, 0.05, 0.28),
    ], axis=-1)
    c_sap = np.clip(np.array([0.18, 0.88, 1.00], dtype=np.float32)[None, None, :] * (0.76 + 0.28 * h_em[:, :, None]), 0.0, 1.0)
    m_cyan = build_pbr_material("pr_th_cyan", tmp_dir, c_sap, normal=nrm_em, orm=orm_em, emissive=c_sap, emissive_strength=0.72)
    c_gld = np.clip(np.array([1.00, 0.78, 0.22], dtype=np.float32)[None, None, :] * (0.76 + 0.28 * h_em[:, :, None]), 0.0, 1.0)
    m_g_em = build_pbr_material("pr_th_g_em", tmp_dir, c_gld, normal=nrm_em, orm=orm_em, emissive=c_gld, emissive_strength=0.72)

    # 4. Translucent Tactical Battle-Grid Hologram (Concentric Fleet Rings + Crosshair + Tactical Vectors!)
    r = np.sqrt((xx - 0.5) ** 2 + (yy_up - 0.5) ** 2)
    scan = 0.86 + 0.14 * np.sin(yy * math.tau * 110.0)
    rings = ((np.abs(r - 0.44) < 0.015) | (np.abs(r - 0.30) < 0.012) | (np.abs(r - 0.16) < 0.010)).astype(np.float32)
    axes = (((np.abs(xx - 0.5) < 0.008) | (np.abs(yy_up - 0.5) < 0.008) | (np.abs(np.abs(xx - 0.5) - np.abs(yy_up - 0.5)) < 0.007)) & (r < 0.44)).astype(np.float32)
    blips = np.zeros((S, S), dtype=np.float32)
    for bx, by in [(0.34, 0.64), (0.68, 0.60), (0.62, 0.34), (0.36, 0.38), (0.50, 0.76)]:
        blips = np.maximum(blips, (np.sqrt((xx - bx) ** 2 + (yy_up - by) ** 2) < 0.028).astype(np.float32))
    al = np.clip(0.14 * (r < 0.45).astype(np.float32) + 0.85 * rings + 0.65 * axes + blips, 0.0, 0.96) * scan
    h_rgb = np.stack([
        0.16 * (rings + axes) + 1.00 * blips,
        0.86 * rings + 0.76 * axes + 0.78 * blips,
        1.00 * (rings + axes) + 0.22 * blips,
    ], axis=-1)
    m_holo = build_pbr_material(
        "pr_th_holo", tmp_dir, np.concatenate([np.clip(h_rgb, 0, 1), al[:, :, None]], axis=-1),
        emissive=np.clip(h_rgb * al[:, :, None], 0, 1), emissive_strength=0.72,
        metallic=0.0, roughness=0.14, alpha_mode="BLEND", double_sided=True
    )

    bm_obs, bm_gold, bm_cyan, bm_gem, bm_holo = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Stepped octagonal war-table pedestal (`Z_min = 0.0`)
    add_cyl(bm_obs, (0, 0, 0.07), 0.72, 0.64, 0.14, segs=8)
    add_torus(bm_cyan, (0, 0, 0.145), 0.63, 0.015)
    add_cyl(bm_obs, (0, 0, 0.56), 0.38, 0.46, 0.84, segs=8)
    for k in range(4):
        a = k * math.pi * 0.5 + math.pi * 0.25
        add_box(bm_gold, (math.cos(a) * 0.44, math.sin(a) * 0.44, 0.54), (0.18, 0.08, 0.72), bev=0.012, rot=(0, 0, a))
    # Table rim & illuminated projector bowl
    add_cyl(bm_obs, (0, 0, 1.04), 0.74, 0.68, 0.14, segs=8)
    add_torus(bm_gold, (0, 0, 1.11), 0.68, 0.026)
    add_cyl(bm_cyan, (0, 0, 1.11), 0.44, 0.42, 0.03, segs=20)
    # Angled tactical console lip on front
    add_box(bm_obs, (0, 0.68, 0.96), (0.58, 0.26, 0.09), bev=0.014, rot=(-0.48, 0, 0))
    for kx in (-0.18, -0.06, 0.06, 0.18):
        add_box(bm_gem if kx < 0 else bm_cyan, (kx, 0.75, 0.97), (0.08, 0.05, 0.025), bev=0.004, rot=(-0.48, 0, 0))

    # Floating Mandalorian Wars Tactical Battle-Grid & Golden Jedi Holocron Core!
    add_quad(bm_holo, (0, 0, 1.48), 1.16, 1.16, rot=(-math.pi * 0.5, 0, 0))
    add_quad(bm_holo, (0, 0, 1.62), 0.92, 0.64, rot=(0, 0, 0))
    add_quad(bm_holo, (0, 0, 1.62), 0.92, 0.64, rot=(0, 0, math.pi * 0.5))
    add_torus(bm_cyan, (0, 0, 1.62), 0.46, 0.014, rot=(0.35, 0.22, 0))
    add_torus(bm_gem, (0, 0, 1.62), 0.36, 0.012, rot=(-0.42, 0.36, 0))
    add_holocron_octahedron(bm_gem, (0, 0, 1.62), 0.16)
    add_torus(bm_gold, (0, 0, 1.62), 0.21, 0.010, rot=(math.pi * 0.5, 0, 0))

    return [
        make_mesh_obj("tact_obs", bm_obs, m_obs),
        make_mesh_obj("tact_gold", bm_gold, m_gold, smooth=True),
        make_mesh_obj("tact_cyan", bm_cyan, m_cyan, smooth=True),
        make_mesh_obj("tact_gem", bm_gem, m_g_em, smooth=True),
        make_mesh_obj("tact_holo", bm_holo, m_holo),
    ]


def main() -> int:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser()
    ap.add_argument("--out-dir", type=Path, required=True)
    ap.add_argument("--studio-shot", type=Path, default=None)
    args = ap.parse_args(argv)

    with tempfile.TemporaryDirectory(prefix="pr_tact_tex_") as td:
        tmp_dir = Path(td)
        bpy.ops.wm.read_factory_settings(use_empty=True)
        objs = build_tactical_holo(tmp_dir)
        out_path = args.out_dir / "pr_tact_holo.glb"
        out_path.parent.mkdir(parents=True, exist_ok=True)
        bpy.ops.object.select_all(action="DESELECT")
        for o in objs:
            o.select_set(True)
        bpy.context.view_layer.objects.active = objs[0]
        bpy.ops.export_scene.gltf(
            filepath=str(out_path), export_format="GLB", use_selection=True,
            export_yup=True, export_apply=True, export_texcoords=True,
            export_normals=True, export_tangents=True, export_materials="EXPORT",
        )
        print(f"build_tactical_holo_glb: wrote {out_path} ({out_path.stat().st_size / 1024:.1f} KB)")

        if args.studio_shot:
            scene = bpy.context.scene
            scene.render.engine = "BLENDER_EEVEE_NEXT"
            scene.render.resolution_x, scene.render.resolution_y = 960, 720
            scene.view_settings.view_transform = "AgX"
            w = bpy.data.worlds.new("W")
            scene.world = w
            w.use_nodes = True
            w.node_tree.nodes["Background"].inputs[0].default_value = (0.03, 0.04, 0.07, 1.0)
            ld = bpy.data.lights.new("Key", type="AREA")
            ld.energy, ld.size = 450.0, 3.0
            lo = bpy.data.objects.new("Key", ld)
            lo.visible_camera = False
            lo.location = Vector((-2.5, 3.8, 3.4))
            lo.rotation_euler = (Vector((0, 0, 1.1)) - lo.location).to_track_quat("-Z", "Y").to_euler()
            scene.collection.objects.link(lo)
            cd = bpy.data.cameras.new("Cam")
            cd.lens = 42.0
            co = bpy.data.objects.new("Cam", cd)
            co.location = Vector((1.6, 3.2, 2.0))
            co.rotation_euler = (Vector((0, 0, 1.12)) - co.location).to_track_quat("-Z", "Y").to_euler()
            scene.collection.objects.link(co)
            scene.camera = co
            args.studio_shot.parent.mkdir(parents=True, exist_ok=True)
            scene.render.filepath = str(args.studio_shot)
            bpy.ops.render.render(write_still=True)
            print(f"build_tactical_holo_glb: studio shot -> {args.studio_shot}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
