#!/usr/bin/env python3
"""Offline validator for Project Redemption module assessment, planetary lighting & R4 compliance."""
from __future__ import annotations

import json
import re
import struct
import sys
import tomllib
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
ASSESSMENT_DOC = REPO_ROOT / "docs" / "MODULE_ASSET_ASSESSMENT.md"
LIGHTING_TOML = REPO_ROOT / "pack" / "lighting" / "planetary_lighting.toml"
ENV_MODELS_TOML = REPO_ROOT / "pack" / "env_models.toml"
PACK_DIR = REPO_ROOT / "pack"

EXCLUDED_MODULES = (
    "211tel",
    "371nar",
    "510ond",
    "107per",
    "421dxn",
    "505ond",
)

IN_SCOPE_MODULES = (
    # Ebon Hawk (8)
    "001ebo", "002ebo", "003ebo", "004ebo", "005ebo", "006ebo", "007ebo", "012ebo",
    # Peragus (6)
    "101per", "102per", "103per", "104per", "105per", "106per",
    # Harbinger (4)
    "151har", "152har", "153har", "154har",
    # Telos (20)
    "201tel", "202tel", "203tel", "204tel", "205tel", "207tel", "208tel", "209tel",
    "220tel", "221tel", "222tel", "225tel", "231tel", "232tel", "233tel", "235tel",
    "261tel", "262tel", "298tel", "299tel",
    # Nar Shaddaa (10)
    "301nar", "302nar", "303nar", "304nar", "305nar", "306nar", "307nar", "350nar", "351nar", "352nar",
    # Dxun (6)
    "401dxn", "402dxn", "403dxn", "404dxn", "410dxn", "411dxn",
    # Onderon (7)
    "501ond", "502ond", "503ond", "504ond", "506ond", "511ond", "512ond",
    # Dantooine (7)
    "601dan", "602dan", "603dan", "604dan", "605dan", "610dan", "650dan",
    # Korriban (4)
    "701kor", "702kor", "710kor", "711kor",
    # Ravager (3)
    "851nih", "852nih", "853nih",
    # Malachor V (10)
    "901mal", "902mal", "903mal", "904mal", "905mal", "906mal", "907mal", "908mal", "909mal", "925mal",
    # Coruscant & Dev (2)
    "950cor", "devroom",
)

EXTERIOR_MODULES = {
    "002ebo", "104per",
    "231tel", "233tel", "261tel",
    "301nar", "302nar", "303nar", "350nar",
    "401dxn", "402dxn", "403dxn", "410dxn",
    "501ond", "502ond", "504ond", "511ond", "512ond",
    "601dan", "603dan", "605dan",
    "701kor",
    "901mal", "902mal",
}

SKYLIT_MODULES = {"106per", "201tel", "306nar", "307nar", "650dan", "950cor"}

NAR_OPEN_SMOG_MODULES = {"301nar", "302nar", "303nar", "306nar", "307nar", "350nar"}
NAR_TOXIC_MODULES = {"304nar", "305nar"}

SKY_DOME_TEXTURE_MAP = {
    "dantooine_golden": "pr_sky_dantooine.png",
    "telos_orbital": "pr_sky_telos.png",
    "telos_polar": "pr_sky_telos_polar.png",
    "telos_citadel": "pr_sky_telos_citadel.png",
    "dxun_storm": "pr_sky_dxun.png",
    "onderon_dusk": "pr_sky_onderon.png",
    "korriban_crimson": "pr_sky_korriban.png",
    "malachor_tempest": "pr_sky_malachor.png",
    "peragus_void": "pr_sky_void_peragus.png",
    "ebon_void": "pr_sky_ebon_void.png",
    "coruscant_golden": "pr_sky_coruscant.png",
    "nar_ecumenopolis": "pr_nar_skyline.png",
}

VALID_CATEGORIES = {
    "planetary_exterior",
    "station_interior",
    "ship_interior",
    "subterranean",
    "void_exterior",
}

VALID_SKY_DOMES = {
    "dantooine_golden",
    "dxun_storm",
    "onderon_dusk",
    "korriban_crimson",
    "malachor_tempest",
    "telos_orbital",
    "telos_polar",
    "telos_citadel",
    "coruscant_golden",
    "nar_ecumenopolis",
    "peragus_void",
    "ebon_void",
}

FORBIDDEN_ENV_PREFIXES = (
    # Characters, companions, creatures, heads, bodies, supermodels, weapons
    "p_", "n_", "c_", "l_", "pmh", "pfh", "pmb", "pfb", "s_", "w_",
    # Doors, items, swoop tracks/bikes, space minigame
    "dor_", "g_i_", "i_", "swp_", "pr_swp", "sc_",
    "plc_swp", "plc_jnkswp",
    # Custom bosses / characters
    "pr_sera", "pr_furnace",
    # Corpse, skeleton, broken/sub droid, and invisible/blocker placeables
    "plc_gencrps", "plc_chewd", "plc_chwd", "plc_robo", "plc_subdroid",
    "plc_invis", "plc_inveb", "plc_invcalo",
)
FORBIDDEN_ENV_EXACT = {
    "pr_sera_vane",
    "pr_furnace_boss",
    "pr_ond_diplomat",
    "pr_sullustan",
    # Round-8 hero uniforms & faction armors (must live strictly in pack/redeemed_anim.toml)
    "pr_dol_grenn",
    "pr_tsf_officer_m",
    "pr_tsf_officer_f",
    "pr_tsf_cmdr_m",
    "pr_rep_soldier_m",
    "pr_czerka_sec",
    "pr_sith_trooper",
    "pr_mandalorian_armor",
    "pr_onderon_soldier",
    "pr_swoop_paddock",
    "pr_flight_deck",
    "pr_261_snowscape",
    # Placeables.2da corpses, body-containing tanks, skeletons, broken droids, invisible blockers
    "plc_hmnskel",
    "plc_rsldcrps",
    "plc_ssldcrps",
    "plc_bnthcrps",
    "plc_twlkcrps",
    "plc_wookcrps",
    "plc_rakatcrp",
    "plc_sevrdarm",
    "plc_knrthcps",
    "plc_katrncps",
    "plc_endcorps",
    "plc_bodyranc",
    "plc_bodykray",
    "plc_maintoff",
    "plc_bones",
    "plc_koltank2",
    "plc_bdroid",
    "plc_brokndrd",
    "plc_dblk",
    "plc_blockage",
    "plc_noready",
    # Mis-mapped baseline card stack (PazaakCards, row 183 of placeables.2da — NOT a table)
    "plc_pazaak",
}

FORBIDDEN_PACK_EXTS = {
    ".key", ".bif", ".rim", ".erf", ".mod", ".tlk", ".bik", ".tpc",
    ".tga", ".dds", ".txi", ".2da", ".ssf",
    ".utc", ".utp", ".utd", ".uti", ".utm", ".uts", ".utt", ".utw",
    ".are", ".git", ".ifo", ".pth", ".vis", ".lyt", ".wok", ".pwk", ".dwk",
    ".dlg", ".ncs", ".exe", ".dll",
}


def validate_assessment_doc(errors: list[str]) -> None:
    if not ASSESSMENT_DOC.is_file():
        errors.append(f"Missing assessment document: {ASSESSMENT_DOC}")
        return
    text = ASSESSMENT_DOC.read_text(encoding="utf-8")

    sec2_match = re.search(r"^##\s+2\..*?(?=^##\s+3\.)", text, re.MULTILINE | re.DOTALL)
    sec3_match = re.search(r"^##\s+3\..*", text, re.MULTILINE | re.DOTALL)
    if not sec2_match:
        errors.append("MODULE_ASSET_ASSESSMENT.md missing Section 2 (Excluded Modules)")
    if not sec3_match:
        errors.append("MODULE_ASSET_ASSESSMENT.md missing Section 3 (In-Scope Modules)")
        return

    sec2 = sec2_match.group(0) if sec2_match else ""
    sec3 = sec3_match.group(0)

    for ex in EXCLUDED_MODULES:
        if not re.search(rf"\|\s*`{re.escape(ex)}`\s*\|", sec2):
            errors.append(f"Excluded module `{ex}` missing from Section 2 Excluded table")
        if re.search(rf"^#+\s*`{re.escape(ex)}`", sec3, re.MULTILINE):
            errors.append(f"Excluded module `{ex}` must NOT have an in-scope entry in Section 3")
        if re.search(rf"^\|\s*`{re.escape(ex)}`\s*\|", sec3, re.MULTILINE):
            errors.append(f"Excluded module `{ex}` must NOT appear in Section 3 summary table")

    for mod in IN_SCOPE_MODULES:
        if not re.search(rf"^\|\s*`{re.escape(mod)}`\s*\|", sec3, re.MULTILINE):
            errors.append(f"In-scope module `{mod}` missing from Section 3 summary table")
        if not re.search(rf"^#+\s*`{re.escape(mod)}`(?:\s|$)", sec3, re.MULTILINE):
            errors.append(f"In-scope module `{mod}` missing dedicated detailed assessment heading in Section 3")


def _is_vec3(v: object) -> bool:
    return isinstance(v, list) and len(v) == 3 and all(isinstance(x, (int, float)) for x in v)


def validate_lighting_toml(errors: list[str]) -> dict[str, dict] | None:
    if not LIGHTING_TOML.is_file():
        errors.append(f"Missing planetary lighting manifest: {LIGHTING_TOML}")
        return None
    try:
        data = tomllib.loads(LIGHTING_TOML.read_text(encoding="utf-8"))
    except Exception as exc:
        errors.append(f"Failed to parse {LIGHTING_TOML}: {exc}")
        return None

    if data.get("version") != 1:
        errors.append(f"planetary_lighting.toml version must be 1, got {data.get('version')!r}")

    modules = data.get("modules")
    if not isinstance(modules, dict):
        errors.append("planetary_lighting.toml missing [modules] table")
        return None

    in_scope_set = set(IN_SCOPE_MODULES)
    excluded_set = set(EXCLUDED_MODULES)
    present_set = set(modules.keys())

    missing = sorted(in_scope_set - present_set)
    if missing:
        errors.append(f"planetary_lighting.toml missing {len(missing)} in-scope module(s): {', '.join(missing)}")

    forbidden_present = sorted(excluded_set & present_set)
    if forbidden_present:
        errors.append(f"planetary_lighting.toml includes R4-excluded module(s): {', '.join(forbidden_present)}")

    extra = sorted(present_set - in_scope_set - excluded_set)
    if extra:
        errors.append(f"planetary_lighting.toml has unexpected unknown module key(s): {', '.join(extra)}")

    for mod, entry in sorted(modules.items()):
        if not isinstance(entry, dict):
            errors.append(f"[modules.{mod}] must be a table")
            continue

        cat = entry.get("category")
        if cat not in VALID_CATEGORIES:
            errors.append(f"[modules.{mod}] invalid category {cat!r}")

        for vec_field in ("sun_direction", "sun_diffuse", "sun_ambient", "dyn_ambient", "hemi_sky", "hemi_ground", "fog_colour"):
            if not _is_vec3(entry.get(vec_field)):
                errors.append(f"[modules.{mod}] `{vec_field}` must be a 3-float array")

        sd = entry.get("sun_direction")
        if _is_vec3(sd):
            mag = (sd[0] ** 2 + sd[1] ** 2 + sd[2] ** 2) ** 0.5
            if abs(mag - 1.0) > 0.02:
                errors.append(f"[modules.{mod}] `sun_direction` is not normalized (|v|={mag:.4f})")

        sun_shadows = entry.get("sun_shadows")
        sun_intensity = entry.get("sun_intensity")
        shadow_strength = entry.get("shadow_strength")
        if not isinstance(sun_shadows, bool):
            errors.append(f"[modules.{mod}] `sun_shadows` must be a boolean")
        if not isinstance(sun_intensity, (int, float)):
            errors.append(f"[modules.{mod}] `sun_intensity` must be numeric")
        if not isinstance(shadow_strength, (int, float)) or not (0.0 <= shadow_strength <= 1.0):
            errors.append(f"[modules.{mod}] `shadow_strength` must be in [0.0, 1.0]")

        fog_on = entry.get("fog_on")
        fog_near = entry.get("fog_near")
        fog_far = entry.get("fog_far")
        if not isinstance(fog_on, bool):
            errors.append(f"[modules.{mod}] `fog_on` must be boolean")
        if not isinstance(fog_near, (int, float)) or not isinstance(fog_far, (int, float)) or fog_near >= fog_far:
            errors.append(f"[modules.{mod}] `fog_near` ({fog_near!r}) must be < `fog_far` ({fog_far!r})")

        env_detail = entry.get("env_detail_strength")
        if not isinstance(env_detail, (int, float)) or not (0.0 <= env_detail <= 0.5):
            errors.append(f"[modules.{mod}] `env_detail_strength` must be in [0.0, 0.5]")

        if "sky_dome" in entry and entry["sky_dome"] not in VALID_SKY_DOMES:
            errors.append(f"[modules.{mod}] invalid `sky_dome` preset {entry['sky_dome']!r}")

        # Lore-accurate Nar Shaddaa lighting palette guards (prevent grape-purple / neon skybox wash)
        if mod in NAR_OPEN_SMOG_MODULES:
            fc = entry.get("fog_colour")
            sdiff = entry.get("sun_diffuse")
            hsky = entry.get("hemi_sky")
            if _is_vec3(fc) and fc[2] >= fc[0]:
                errors.append(
                    f"[modules.{mod}] Nar Shaddaa smog `fog_colour` {fc} has blue >= red (purple/neon wash regression)"
                )
            if _is_vec3(sdiff) and sdiff[2] >= sdiff[0]:
                errors.append(
                    f"[modules.{mod}] Nar Shaddaa rim `sun_diffuse` {sdiff} has blue >= red (purple/neon wash regression)"
                )
            if _is_vec3(hsky) and hsky[2] > hsky[0]:
                errors.append(
                    f"[modules.{mod}] Nar Shaddaa `hemi_sky` {hsky} has blue > red (purple/neon wash regression)"
                )
        elif mod in NAR_TOXIC_MODULES:
            fc = entry.get("fog_colour")
            if _is_vec3(fc) and not (fc[1] > fc[0] and fc[1] > fc[2]):
                errors.append(
                    f"[modules.{mod}] Jekk'Jekk Tarr `fog_colour` {fc} must remain cyanogen-emerald (G > R and G > B)"
                )

        if mod in EXTERIOR_MODULES:
            if sun_shadows is not True:
                errors.append(f"Exterior module [modules.{mod}] must have `sun_shadows = true`")
            if not isinstance(sun_intensity, (int, float)) or sun_intensity < 0.65:
                errors.append(f"Exterior module [modules.{mod}] must have `sun_intensity >= 0.65` (got {sun_intensity!r})")
            if not _is_vec3(sd) or sd[2] < 0.25:
                errors.append(f"Exterior module [modules.{mod}] must have `sun_direction.z >= 0.25` (got {sd!r})")
            if entry.get("sky_dome") not in VALID_SKY_DOMES:
                errors.append(f"Exterior module [modules.{mod}] must specify a valid `sky_dome`")
        elif mod in SKYLIT_MODULES:
            if sun_shadows is not True:
                errors.append(f"Skylit module [modules.{mod}] must have `sun_shadows = true`")
            if not isinstance(shadow_strength, (int, float)) or not (0.40 <= shadow_strength <= 0.60):
                errors.append(f"Skylit module [modules.{mod}] `shadow_strength` must be in [0.40, 0.60] (got {shadow_strength!r})")
        else:
            if sun_shadows is not False or sun_intensity != 0.0:
                errors.append(f"Sealed interior [modules.{mod}] must have `sun_shadows = false` and `sun_intensity = 0.0`")
    return modules


def _check_forbidden_model_name(name: str) -> str | None:
    stem = Path(name).stem.lower()
    if stem in FORBIDDEN_ENV_EXACT:
        return f"explicitly excluded R4/corpse/droid/invisible asset `{stem}`"
    for pfx in FORBIDDEN_ENV_PREFIXES:
        if stem.startswith(pfx):
            return f"forbidden R4/character/door/item/corpse/droid prefix `{pfx}` in `{stem}`"
    return None


def _validate_glb_binary(path: Path, errors: list[str]) -> None:
    data = path.read_bytes()
    rel = path.relative_to(REPO_ROOT)
    if len(data) < 20:
        errors.append(f"Truncated GLB file ({len(data)} bytes): {rel}")
        return
    magic, version, total_len = struct.unpack_from("<4sII", data, 0)
    if magic != b"glTF":
        errors.append(f"Invalid GLB magic in {rel}: {magic!r}")
        return
    if version != 2:
        errors.append(f"Unsupported GLB version {version} in {rel} (expected 2)")
        return
    if total_len != len(data):
        errors.append(f"GLB length mismatch in {rel}: header={total_len}, file={len(data)}")
        return
    chunk_len, chunk_type = struct.unpack_from("<I4s", data, 12)
    if chunk_type != b"JSON" or 20 + chunk_len > len(data):
        errors.append(f"Invalid GLB JSON chunk in {rel}")
        return
    try:
        gltf = json.loads(data[20 : 20 + chunk_len].decode("utf-8"))
    except Exception as exc:
        errors.append(f"Malformed GLB JSON in {rel}: {exc}")
        return
    meshes = gltf.get("meshes")
    if not isinstance(meshes, list) or not meshes:
        errors.append(f"GLB {rel} contains zero meshes")
        return
    if not any(isinstance(m, dict) and m.get("primitives") for m in meshes):
        errors.append(f"GLB {rel} meshes contain zero primitives")


def _validate_png_binary(path: Path, errors: list[str]) -> tuple[int, int] | None:
    data = path.read_bytes()
    rel = path.relative_to(REPO_ROOT)
    if len(data) < 24 or data[:8] != b"\x89PNG\r\n\x1a\n" or data[12:16] != b"IHDR":
        errors.append(f"Invalid PNG header in {rel}")
        return None
    w, h = struct.unpack_from(">II", data, 16)
    if w < 8 or h < 8:
        errors.append(f"Degenerate PNG dimensions {w}x{h} in {rel}")
        return None
    return (w, h)


def validate_env_models_toml(errors: list[str]) -> dict[str, dict[str, str]] | None:
    if not ENV_MODELS_TOML.is_file():
        return None
    try:
        data = tomllib.loads(ENV_MODELS_TOML.read_text(encoding="utf-8"))
    except Exception as exc:
        errors.append(f"Failed to parse {ENV_MODELS_TOML}: {exc}")
        return {}

    checked_glbs: set[Path] = set()

    def inspect_entry(key: str, val: object) -> None:
        bad = _check_forbidden_model_name(key)
        if bad:
            errors.append(f"env_models.toml forbidden key `{key}`: {bad}")
        glb_rel = None
        if isinstance(val, str):
            glb_rel = val
        elif isinstance(val, dict):
            for k_sub in ("resref", "model", "target", "template"):
                if isinstance(val.get(k_sub), str):
                    bad_sub = _check_forbidden_model_name(val[k_sub])
                    if bad_sub:
                        errors.append(f"env_models.toml forbidden {k_sub} `{val[k_sub]}`: {bad_sub}")
            for p_sub in ("file", "glb", "path"):
                if isinstance(val.get(p_sub), str):
                    glb_rel = val[p_sub]
                    break
        if glb_rel:
            bad_glb = _check_forbidden_model_name(glb_rel)
            if bad_glb:
                errors.append(f"env_models.toml references forbidden model `{glb_rel}`: {bad_glb}")
            cand_pack = PACK_DIR / glb_rel
            cand_repo = REPO_ROOT / glb_rel
            resolved = cand_pack if cand_pack.is_file() else (cand_repo if cand_repo.is_file() else None)
            if resolved is None:
                errors.append(f"env_models.toml referenced GLB missing on disk: `{glb_rel}`")
            elif resolved not in checked_glbs:
                checked_glbs.add(resolved)
                _validate_glb_binary(resolved, errors)

    parsed: dict[str, dict[str, str]] = {"models": {}, "nar_models": {}}
    for section_key, section_val in data.items():
        if isinstance(section_val, dict):
            for k, v in section_val.items():
                inspect_entry(k, v)
                if section_key in parsed and isinstance(v, str):
                    parsed[section_key][k.lower()] = Path(v).name.lower()
        elif isinstance(section_val, list):
            for item in section_val:
                if isinstance(item, dict):
                    key_name = str(item.get("resref") or item.get("model") or item.get("id") or "")
                    inspect_entry(key_name, item)
    return parsed


def validate_assessment_env_parity(
    errors: list[str],
    env_manifest: dict[str, dict[str, str]] | None,
    lighting_modules: dict[str, dict] | None = None,
) -> None:
    if not env_manifest or not ASSESSMENT_DOC.is_file():
        return
    models_map = env_manifest.get("models", {})
    nar_map = env_manifest.get("nar_models", {})
    valid_env_glbs = set(models_map.values())
    valid_nar_glbs = set(nar_map.values())

    text = ASSESSMENT_DOC.read_text(encoding="utf-8")
    sec3_match = re.search(r"^##\s+3\..*", text, re.MULTILINE | re.DOTALL)
    if not sec3_match:
        return
    sec3 = sec3_match.group(0)

    # Extract summary table GLB counts, category, shadows/intensity, and sky dome per module
    summary_glb_counts: dict[str, int] = {}
    for line in sec3.splitlines():
        m = re.match(
            r"^\|\s*`([a-z0-9_]+)`\s*\|\s*[^|]+\|\s*`([^`]+)`\s*\|\s*[^|]+\|\s*(Yes|No)\s*\(`([0-9.]+)`\)\s*\|\s*([^|]+?)\s*\|\s*(.+?)\s*\|$",
            line,
        )
        if m:
            mod, cat_col, sh_col, si_col, sky_col, upgrades_col = m.groups()
            cnt_m = re.search(r"(\d+)\s+`pr_env_\*`\s+GLB\(s\)", upgrades_col)
            summary_glb_counts[mod] = int(cnt_m.group(1)) if cnt_m else 0
            if lighting_modules and mod in lighting_modules:
                cfg = lighting_modules[mod]
                if cfg.get("category") != cat_col:
                    errors.append(
                        f"MODULE_ASSET_ASSESSMENT.md [{mod}] summary category `{cat_col}` != planetary_lighting.toml `{cfg.get('category')}`"
                    )
                if bool(cfg.get("sun_shadows")) != (sh_col == "Yes"):
                    errors.append(
                        f"MODULE_ASSET_ASSESSMENT.md [{mod}] summary sun_shadows `{sh_col}` != planetary_lighting.toml `{cfg.get('sun_shadows')}`"
                    )
                if abs(float(cfg.get("sun_intensity", 0.0)) - float(si_col)) > 0.015:
                    errors.append(
                        f"MODULE_ASSET_ASSESSMENT.md [{mod}] summary sun_intensity `{si_col}` != planetary_lighting.toml `{cfg.get('sun_intensity')}`"
                    )
                doc_sky = sky_col.strip("` ")
                toml_sky = str(cfg.get("sky_dome") or "—")
                if doc_sky != toml_sky:
                    errors.append(
                        f"MODULE_ASSET_ASSESSMENT.md [{mod}] summary sky_dome `{doc_sky}` != planetary_lighting.toml `{toml_sky}`"
                    )

    # Parse every per-module Implemented Changes block
    mod_blocks = list(re.finditer(r"^#####\s+`([a-z0-9_]+)`\b", sec3, re.MULTILINE))
    for i, hdr in enumerate(mod_blocks):
        mod = hdr.group(1)
        start = hdr.end()
        end = mod_blocks[i + 1].start() if i + 1 < len(mod_blocks) else len(sec3)
        block = sec3[start:end]

        impl_m = re.search(
            r"-\s+\*\*Implemented Changes.*?\*\*:?(.*?)(?=-\s+\*\*R4\b|\Z)",
            block,
            re.DOTALL,
        )
        if not impl_m:
            errors.append(f"Module `{mod}` missing Implemented Changes block for env_models.toml parity check")
            continue
        impl_text = impl_m.group(1)

        # 1. Validate every claimed `pr_env_*.glb` replacing `plc_*` pair
        claimed_glbs: set[str] = set()
        for pair_m in re.finditer(r"`(pr_env_[a-z0-9_]+\.glb)`\s+replacing\s+`([a-z0-9_]+)`", impl_text):
            glb_name = pair_m.group(1).lower()
            resref = pair_m.group(2).lower()
            claimed_glbs.add(glb_name)
            if resref not in models_map:
                errors.append(
                    f"MODULE_ASSET_ASSESSMENT.md [{mod}] claims implemented GLB `{glb_name}` for "
                    f"unmapped resref `{resref}` (not in pack/env_models.toml [models])"
                )
            elif models_map[resref] != glb_name:
                errors.append(
                    f"MODULE_ASSET_ASSESSMENT.md [{mod}] maps `{resref}` -> `{glb_name}`, "
                    f"but pack/env_models.toml maps `{resref}` -> `{models_map[resref]}`"
                )

        # 2. Validate every `Clean-Room PBR Placeables` line has zero unmapped `plc_*` resrefs
        for line in impl_text.splitlines():
            if "Clean-Room PBR Placeables" in line:
                for token in re.findall(r"`(plc_[a-z0-9_]+)`", line):
                    if token.lower() not in models_map:
                        errors.append(
                            f"MODULE_ASSET_ASSESSMENT.md [{mod}] Clean-Room PBR Placeables line "
                            f"references unmapped `{token}` (not in pack/env_models.toml [models])"
                        )

        # 3. Validate all `pr_env_*.glb` and `pr_nar_*.glb` files cited in Implemented Changes exist in env_models.toml
        for g_m in re.finditer(r"`(pr_env_[a-z0-9_]+\.glb)`", impl_text):
            g_name = g_m.group(1).lower()
            if g_name not in valid_env_glbs:
                errors.append(f"MODULE_ASSET_ASSESSMENT.md [{mod}] cites unknown `{g_name}` not in env_models.toml")
            claimed_glbs.add(g_name)
        for g_m in re.finditer(r"`(pr_nar_[a-z0-9_]+\.glb)`", impl_text):
            g_name = g_m.group(1).lower()
            if g_name not in valid_nar_glbs:
                errors.append(f"MODULE_ASSET_ASSESSMENT.md [{mod}] cites unknown `{g_name}` not in env_models.toml [nar_models]")

        # 4. Cross-check Summary Table `N pr_env_* GLB(s)` count against detail section
        if mod in summary_glb_counts and summary_glb_counts[mod] != len(claimed_glbs):
            errors.append(
                f"MODULE_ASSET_ASSESSMENT.md [{mod}] summary table claims {summary_glb_counts[mod]} `pr_env_*` GLB(s), "
                f"but detail Implemented Changes claims {len(claimed_glbs)} ({sorted(claimed_glbs)})"
            )


def validate_textures_and_nar_palette(errors: list[str]) -> None:
    tex_dir = PACK_DIR / "textures"
    if not tex_dir.is_dir():
        errors.append(f"Missing pack textures directory: {tex_dir}")
        return

    pr_pngs = sorted(tex_dir.glob("pr_*.png"))
    if not pr_pngs:
        errors.append("pack/textures/ contains no pr_*.png clean-room textures")
        return

    for png_path in pr_pngs:
        _validate_png_binary(png_path, errors)

    # Verify every sky_dome preset maps to a valid high-res panoramic PNG on disk
    # and enforce bloom-safe RGB ceiling (<= 212/255) on all 11 pr_sky_*.png panoramas
    # so sky sun discs never bleed neon bloom halos over foreground geometry.
    try:
        from PIL import Image
        import numpy as np
        have_pil = True
    except ImportError:
        have_pil = False

    for preset, fname in sorted(SKY_DOME_TEXTURE_MAP.items()):
        p = tex_dir / fname
        if not p.is_file():
            errors.append(f"Missing sky dome panorama for preset `{preset}`: pack/textures/{fname}")
        else:
            dims = _validate_png_binary(p, errors)
            if dims and (dims[0] < 2048 or dims[1] < 1024):
                errors.append(
                    f"Sky dome panorama pack/textures/{fname} ({dims[0]}x{dims[1]}) is below minimum 2048x1024"
                )
            if have_pil and fname.startswith("pr_sky_"):
                arr = np.asarray(Image.open(p).convert("RGB"))
                peak = int(arr.max())
                if peak > 212:
                    errors.append(
                        f"Sky dome bloom-bleed regression in pack/textures/{fname}: max RGB={peak} > 212"
                    )

    # Mandatory Nar Shaddaa clean-room textures + anti-neon-bleed palette check on pr_nar_skyline.png
    for req_name in (
        "pr_nar_skyline.png",
        "pr_nar_signs_atlas.png",
        "pr_nar_vert_signs.png",
        "pr_nar_traffic_lanes.png",
    ):
        req_path = tex_dir / req_name
        if not req_path.is_file():
            errors.append(f"Missing required Nar Shaddaa texture: pack/textures/{req_name}")

    skyline_path = tex_dir / "pr_nar_skyline.png"
    if skyline_path.is_file():
        dims = _validate_png_binary(skyline_path, errors)
        if dims and (dims[0] < 2048 or dims[1] < 1024):
            errors.append(
                f"pack/textures/pr_nar_skyline.png resolution {dims[0]}x{dims[1]} is below panoramic minimum 2048x1024"
            )
        try:
            from PIL import Image
            import numpy as np

            im = Image.open(skyline_path).convert("RGB")
            hsv = np.asarray(im.convert("HSV"), dtype=np.float32)
            h_deg = hsv[:, :, 0] * (360.0 / 255.0)
            s = hsv[:, :, 1] / 255.0
            v = hsv[:, :, 2] / 255.0
            # Detect oversaturated cyberpunk neon magenta/purple or electric-cyan wash
            neon_magenta = (s > 0.55) & (v > 0.35) & (h_deg >= 265.0) & (h_deg <= 335.0)
            neon_cyan = (s > 0.60) & (v > 0.40) & (h_deg >= 170.0) & (h_deg <= 225.0)
            neon_mask = neon_magenta | neon_cyan
            neon_all_pct = float(neon_mask.mean() * 100.0)
            upper_cut = max(1, int(hsv.shape[0] * 0.45))
            neon_upper_pct = float(neon_mask[:upper_cut, :].mean() * 100.0)
            upper_sat_mean = float(s[:upper_cut, :].mean())
            if neon_all_pct > 5.0:
                errors.append(
                    f"Nar Shaddaa skybox neon-bleed regression: pr_nar_skyline.png has "
                    f"{neon_all_pct:.2f}% oversaturated magenta/cyan pixels (limit <= 5.0%)"
                )
            if neon_upper_pct > 2.5:
                errors.append(
                    f"Nar Shaddaa upper-sky neon-bleed regression: top 45% of pr_nar_skyline.png has "
                    f"{neon_upper_pct:.2f}% oversaturated magenta/cyan pixels (limit <= 2.5%)"
                )
            if upper_sat_mean > 0.65:
                errors.append(
                    f"Nar Shaddaa upper-sky oversaturation regression: top 45% mean saturation "
                    f"{upper_sat_mean:.3f} exceeds lore-accurate smog limit (<= 0.65)"
                )
        except ImportError:
            pass
        except Exception as exc:
            errors.append(f"Failed to inspect pack/textures/pr_nar_skyline.png palette: {exc}")


FORBIDDEN_OVERRIDE_TEXTURES = {
    # Animated Telos flipbooks (`proceduretype cycle`) & skyboxes must never be statically overridden
    "tel_bbrds2.png",
    "tel_cp02.png",
    "tel_ff1.png",
    "tel_xpld.png",
}


def validate_pack_clean_room(errors: list[str]) -> None:
    if not PACK_DIR.is_dir():
        errors.append(f"Missing pack directory: {PACK_DIR}")
        return
    ovr_dir = PACK_DIR / "textures" / "overrides"
    armor_ovr_dir = PACK_DIR / "textures" / "armor_overrides"
    for p in PACK_DIR.rglob("*"):
        if p.is_file():
            ext = p.suffix.lower()
            if ext in FORBIDDEN_PACK_EXTS:
                errors.append(f"Forbidden retail file extension in pack/: {p.relative_to(REPO_ROOT)}")
            if p.parent == PACK_DIR / "models" and p.name.lower().startswith(("pr_env_", "pr_nar_", "pr_tel_", "pr_ebon_")):
                if ext != ".glb":
                    errors.append(f"Non-GLB asset in pack/models/: {p.name}")
                else:
                    _validate_glb_binary(p, errors)
            if p.parent == ovr_dir:
                name_low = p.name.lower()
                if ext != ".png":
                    errors.append(f"Non-PNG override asset in pack/textures/overrides/: {p.name}")
                elif name_low in FORBIDDEN_OVERRIDE_TEXTURES or name_low.startswith("tel_sky"):
                    errors.append(f"Forbidden animated flipbook / skybox override in pack/textures/overrides/: {p.name}")
                else:
                    _validate_png_binary(p, errors)
            if p.parent == armor_ovr_dir:
                if ext != ".png":
                    errors.append(f"Non-PNG override asset in pack/textures/armor_overrides/: {p.name}")
                else:
                    _validate_png_binary(p, errors)


def main() -> int:
    errors: list[str] = []
    validate_assessment_doc(errors)
    lighting_modules = validate_lighting_toml(errors)
    env_manifest = validate_env_models_toml(errors)
    validate_assessment_env_parity(errors, env_manifest, lighting_modules)
    validate_textures_and_nar_palette(errors)
    validate_pack_clean_room(errors)

    if errors:
        print(f"VALIDATION FAILED ({len(errors)} error(s)):", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(
        "OK: All 87 in-scope modules validated, all 6 R4 modules excluded, "
        f"planetary_lighting.toml schema valid, clean-room pack/ verified"
        + (" (env_models.toml & assessment parity validated)." if env_manifest is not None else " (env_models.toml not yet present; skipped)."),
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
