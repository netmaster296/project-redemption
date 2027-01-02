"""Idempotently register all Wave 7B Lane C declarative assets into a pack directory:
  - <pack>/redeemed_anim.toml [models]:
      6 HK-series TOR PBR droid keys (pr_npc_hk47, p_hk47_01, pr_npc_hk50, c_hk50,
      pr_npc_hk51, c_hk51) sourced from tools/assets/wave7_hk_series_pbr.toml
      (preserving all 149 Teras Kasi anims, [[clip_pack]], [[twoda_patch]],
      [[moveset]], and prior [models] verbatim; NEVER registers bare `p_hk47`).
  - <pack>/env_models.toml [models] + [[room_replacements]]:
      3 non-VFX 105per placeable [models] overrides (plc_lbench, plc_wreck02,
      plc_wreck03) + 87 actual-.mdl-verified [[room_replacements]] entries
      (40 from peragus_105_dormitories_fragment.toml,
       24 from peragus_101_asteroid_fragment.toml,
       23 from harbinger_diplomat_suites_fragment.toml),
      preserving Wave 7A and Entry #118 Ebon Hawk entries verbatim.

Strictly pure 7-bit ASCII, zero UTF-8 BOM, tomllib-validated before write,
and byte-idempotent across repeated runs (zero duplicates, identical SHA-256).
"""
from __future__ import annotations

import argparse
import re
import tomllib
from pathlib import Path
from typing import Any


HK_FRAGMENT = "wave7_hk_series_pbr.toml"
ENV_FRAGMENTS = (
    ("Wave 7B Track 8: 105per Peragus Dormitories (40 .mdl-verified entries)", "peragus_105_dormitories_fragment.toml"),
    ("Wave 7B Track 10: 101per Hollowed-Out Asteroid (24 .mdl-verified entries)", "peragus_101_asteroid_fragment.toml"),
    ("Wave 7B Track 11: 152har Harbinger Diplomat Suites (23 .mdl-verified entries)", "harbinger_diplomat_suites_fragment.toml"),
)

FORBIDDEN_HK_KEYS = frozenset({"p_hk47"})
FORBIDDEN_VFX_ENV_KEYS = frozenset({
    "plc_stmvntgrn",
    "plc_stmventc",
    "plc_stmventi",
    "plc_esparklg",
    "plc_inveb",
    "plc_invis",
    "plc_dblk",
})

SECTION_HEADER_RE = re.compile(r"^\s*\[[^\]]+\]\s*(?:#.*)?$")
MODELS_HEADER_RE = re.compile(r"^\s*\[models\]\s*(?:#.*)?$")


def _fmt_float(val: Any) -> str:
    f = float(val)
    if abs(f) < 1e-9:
        return "0.0"
    s = f"{f:.6f}".rstrip("0").rstrip(".")
    if "." not in s:
        s += ".0"
    return s


def _quote_ascii(s: str) -> str:
    if not s.isascii():
        raise ValueError(f"Non-ASCII string in Wave 7B fragment: {s!r}")
    escaped = s.replace("\\", "\\\\").replace('"', '\\"')
    return f'"{escaped}"'


def _rr_identity(entry: dict[str, Any]) -> tuple[Any, ...]:
    offset = entry.get("offset", [0.0, 0.0, 0.0])
    modules = tuple(sorted(str(m).strip().lower() for m in entry.get("modules", [])))
    return (
        str(entry.get("resref", "")).strip().lower(),
        str(entry.get("file", "")).strip().replace("\\", "/").lower(),
        str(entry.get("room", "") or "").strip().lower(),
        str(entry.get("room_suffix", "") or "").strip().lower(),
        modules,
        tuple(round(float(x), 3) for x in offset),
        round(float(entry.get("yaw_deg", 0.0)), 2),
    )


def _format_room_replacement(entry: dict[str, Any]) -> str:
    lines = ["[[room_replacements]]"]
    lines.append(f'resref = {_quote_ascii(str(entry["resref"]))}')
    lines.append(f'file = {_quote_ascii(str(entry["file"]).replace(chr(92), "/"))}')
    mods = ", ".join(_quote_ascii(str(m)) for m in entry.get("modules", []))
    lines.append(f"modules = [{mods}]")
    if "room" in entry and entry["room"] is not None:
        lines.append(f'room = {_quote_ascii(str(entry["room"]))}')
    if "room_suffix" in entry and entry["room_suffix"] is not None:
        lines.append(f'room_suffix = {_quote_ascii(str(entry["room_suffix"]))}')
    hides = ", ".join(_quote_ascii(str(h)) for h in entry.get("hide_nodes", []))
    lines.append(f"hide_nodes = [{hides}]")
    off = ", ".join(_fmt_float(x) for x in entry.get("offset", [0.0, 0.0, 0.0]))
    lines.append(f"offset = [{off}]")
    lines.append(f'yaw_deg = {_fmt_float(entry.get("yaw_deg", 0.0))}')
    colliders = entry.get("colliders", [])
    if not colliders:
        lines.append("colliders = []")
    else:
        lines.append("colliders = [")
        for box in colliders:
            vals = ", ".join(_fmt_float(x) for x in box)
            lines.append(f"  [{vals}],")
        lines.append("]")
    return "\n".join(lines)


def _insert_into_models_section(
    raw_text: str,
    missing_items: list[tuple[str, str]],
    comment_banner: str,
) -> str:
    """Insert `key = "val"` entries at the end of the `[models]` table without touching other tables."""
    if not missing_items:
        return raw_text
    nl = "\r\n" if "\r\n" in raw_text else "\n"
    norm = raw_text.replace("\r\n", "\n")
    lines = norm.split("\n")

    models_start = None
    for idx, line in enumerate(lines):
        if MODELS_HEADER_RE.match(line):
            models_start = idx
            break

    block_lines = [comment_banner] + [f"{k} = {_quote_ascii(v)}" for k, v in missing_items]

    if models_start is None:
        trimmed = norm.rstrip("\n")
        addition = "\n\n[models]\n" + "\n".join(block_lines) + "\n"
        out_norm = trimmed + addition
    else:
        models_end = len(lines)
        for idx in range(models_start + 1, len(lines)):
            if SECTION_HEADER_RE.match(lines[idx]):
                models_end = idx
                break
        # Step back over trailing blank lines inside [models] so we append cleanly right after last entry
        insert_at = models_end
        while insert_at > models_start + 1 and lines[insert_at - 1].strip() == "":
            insert_at -= 1
        new_lines = lines[:insert_at] + block_lines + lines[insert_at:]
        out_norm = "\n".join(new_lines)
        if not out_norm.endswith("\n"):
            out_norm += "\n"

    return out_norm.replace("\n", nl)


def _load_ascii_toml(path: Path) -> dict[str, Any]:
    raw = path.read_bytes()
    if raw.startswith(b"\xef\xbb\xbf"):
        raise ValueError(f"UTF-8 BOM forbidden in fragment: {path}")
    if any(b >= 0x80 for b in raw):
        raise ValueError(f"Non-ASCII byte forbidden in fragment: {path}")
    return tomllib.loads(raw.decode("ascii"))


def apply_redeemed_anim_toml(
    pack_dir: Path,
    fragments_dir: Path,
    check_only: bool = False,
) -> tuple[bool, int]:
    target = pack_dir / "redeemed_anim.toml"
    if not target.is_file():
        raise FileNotFoundError(f"Target manifest not found: {target}")

    hk_doc = _load_ascii_toml(fragments_dir / HK_FRAGMENT)
    hk_models: dict[str, str] = hk_doc.get("models", {})
    if len(hk_models) != 6:
        raise ValueError(f"Expected 6 HK [models] keys in {HK_FRAGMENT}, got {len(hk_models)}")
    for k in hk_models:
        if k.lower() in FORBIDDEN_HK_KEYS:
            raise ValueError(f"Forbidden bare key {k!r} in {HK_FRAGMENT}")

    raw_text = target.read_bytes().decode("utf-8")
    existing_doc = tomllib.loads(raw_text)
    existing_models: dict[str, Any] = existing_doc.get("models", {})

    missing: list[tuple[str, str]] = []
    for k, v in hk_models.items():
        if k in existing_models:
            if existing_models[k] != v:
                raise ValueError(
                    f"Conflicting [models].{k} in {target}: existing={existing_models[k]!r} vs wave7b={v!r}"
                )
        else:
            missing.append((k, v))

    if not missing:
        return (False, 0)

    updated = _insert_into_models_section(
        raw_text,
        missing,
        "# --- Wave 7B Track 9: SWTOR/TOR HK-Series Assassin Droid PBR Overrides ---",
    )
    # Strict pre-write tomllib validation
    parsed_after = tomllib.loads(updated)
    models_after = parsed_after.get("models", {})
    for k, v in hk_models.items():
        if models_after.get(k) != v:
            raise RuntimeError(f"Post-patch validation failed for redeemed_anim.toml [models].{k}")

    if not check_only:
        target.write_bytes(updated.encode("utf-8"))
    return (True, len(missing))


def apply_env_models_toml(
    pack_dir: Path,
    fragments_dir: Path,
    check_only: bool = False,
) -> tuple[bool, int, int]:
    target = pack_dir / "env_models.toml"
    if not target.is_file():
        raise FileNotFoundError(f"Target manifest not found: {target}")

    raw_text = target.read_bytes().decode("utf-8")
    existing_doc = tomllib.loads(raw_text)
    existing_models: dict[str, Any] = existing_doc.get("models", {})
    existing_rr = existing_doc.get("room_replacements", [])
    seen_rr = {_rr_identity(e) for e in existing_rr}

    missing_models: list[tuple[str, str]] = []
    pending_sections: list[tuple[str, list[dict[str, Any]]]] = []
    total_frag_rr = 0

    for banner, fname in ENV_FRAGMENTS:
        frag_doc = _load_ascii_toml(fragments_dir / fname)
        for k, v in frag_doc.get("models", {}).items():
            if k.lower() in FORBIDDEN_VFX_ENV_KEYS:
                raise ValueError(f"Forbidden VFX placeable override {k!r} in {fname}")
            if k in existing_models:
                if existing_models[k] != v:
                    raise ValueError(
                        f"Conflicting [models].{k} in {target}: existing={existing_models[k]!r} vs wave7b={v!r}"
                    )
            else:
                missing_models.append((k, str(v)))

        entries = frag_doc.get("room_replacements", [])
        total_frag_rr += len(entries)
        to_add: list[dict[str, Any]] = []
        for entry in entries:
            ident = _rr_identity(entry)
            if ident not in seen_rr:
                seen_rr.add(ident)
                to_add.append(entry)
        if to_add:
            pending_sections.append((banner, to_add))

    if total_frag_rr != 87:
        raise ValueError(f"Expected 87 Wave 7B [[room_replacements]] entries across 3 fragments, got {total_frag_rr}")

    added_rr_count = sum(len(entries) for _, entries in pending_sections)
    if not missing_models and added_rr_count == 0:
        return (False, 0, 0)

    updated = raw_text
    if missing_models:
        updated = _insert_into_models_section(
            updated,
            missing_models,
            "# --- Wave 7B Track 8: 105per Peragus Dormitories Placeable Overrides ---",
        )

    if pending_sections:
        nl = "\r\n" if "\r\n" in updated else "\n"
        norm = updated.replace("\r\n", "\n").rstrip("\n")
        chunks = [norm]
        for banner, entries in pending_sections:
            chunks.append(f"\n# ==============================================================================\n# {banner}\n# ==============================================================================")
            for entry in entries:
                chunks.append(_format_room_replacement(entry))
        updated = ("\n\n".join(chunks) + "\n").replace("\n", nl)

    # Strict pre-write tomllib validation
    parsed_after = tomllib.loads(updated)
    models_after = parsed_after.get("models", {})
    for k, v in missing_models:
        if models_after.get(k) != v:
            raise RuntimeError(f"Post-patch validation failed for env_models.toml [models].{k}")
    rr_after = parsed_after.get("room_replacements", [])
    expected_rr_total = len(existing_rr) + added_rr_count
    if len(rr_after) != expected_rr_total:
        raise RuntimeError(
            f"Post-patch [[room_replacements]] count mismatch: {len(rr_after)} != {expected_rr_total}"
        )

    if not check_only:
        target.write_bytes(updated.encode("utf-8"))
    return (True, len(missing_models), added_rr_count)


def main() -> None:
    ap = argparse.ArgumentParser(
        description="Idempotently apply Wave 7B Lane C declarative TOML fragments to a pack directory."
    )
    ap.add_argument("--pack-dir", required=True, help="Target pack/ directory containing env_models.toml & redeemed_anim.toml")
    ap.add_argument(
        "--fragments-dir",
        default=str(Path(__file__).resolve().parent),
        help="Directory holding Wave 7B fragment TOMLs (default: tools/assets)",
    )
    ap.add_argument(
        "--check",
        action="store_true",
        help="Dry-run check; exit 0 if all Wave 7B entries are already present and tomllib-valid, else 1",
    )
    args = ap.parse_args()

    pack_dir = Path(args.pack_dir)
    fragments_dir = Path(args.fragments_dir)
    if not pack_dir.is_dir():
        raise SystemExit(f"pack dir not found: {pack_dir}")
    if not fragments_dir.is_dir():
        raise SystemExit(f"fragments dir not found: {fragments_dir}")

    anim_changed, hk_added = apply_redeemed_anim_toml(pack_dir, fragments_dir, check_only=args.check)
    env_changed, env_models_added, rr_added = apply_env_models_toml(pack_dir, fragments_dir, check_only=args.check)

    mode = "CHECK" if args.check else "APPLY"
    print(
        f"[WAVE7B {mode}] redeemed_anim_changed={anim_changed} hk_models_added={hk_added} "
        f"env_models_changed={env_changed} env_models_added={env_models_added} room_replacements_added={rr_added} "
        f"in {pack_dir}"
    )
    if args.check and (anim_changed or env_changed):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
