"""Idempotently register all Wave 7C Lane C declarative room replacements into a pack directory:
  - <pack>/env_models.toml [[room_replacements]]:
      66 actual-.mdl-verified [[room_replacements]] entries across 12 new PBR GLBs:
        * 42 from tools/assets/harbinger_ghost_ship_fragment.toml
          (Entry #147: 153har Engine Bays & ship-wide Harbinger Ghost Ship;
           154har and VIP suites 152har17/23/24/25 strictly excluded)
        * 24 from tools/assets/peragus_fuel_umbilical_fragment.toml
          (Entry #148: 103per Fuel Line & 106per Umbilical Receiving Bays;
           104per and 151har..154har strictly excluded)
      Preserves all existing Wave 5 / Wave 7A / Wave 7B entries and Entry #118
      Ebon Hawk retirement verbatim, and asserts every referenced GLB exists in <pack>/.

Strictly pure 7-bit ASCII, zero UTF-8 BOM, tomllib-validated before write,
and byte-idempotent across repeated runs (zero duplicates, identical SHA-256).
"""
from __future__ import annotations

import argparse
import tomllib
from pathlib import Path
from typing import Any


ENV_FRAGMENTS = (
    (
        "Wave 7C Track 13: 153har Engine Bays & Harbinger Ghost Ship (42 .mdl-verified entries)",
        "harbinger_ghost_ship_fragment.toml",
        42,
    ),
    (
        "Wave 7C Track 14: 103per/106per Peragus Fuel Line & Umbilical Tunnel (24 .mdl-verified entries)",
        "peragus_fuel_umbilical_fragment.toml",
        24,
    ),
)

FORBIDDEN_HARBINGER_MODULES = frozenset({"154har"})
FORBIDDEN_HARBINGER_VIP_ROOMS = frozenset({"152har17", "152har23", "152har24", "152har25"})
FORBIDDEN_FUEL_MODULES = frozenset({"104per", "151har", "152har", "153har", "154har"})
RETIRED_EBON_HAWK_RESREFS = frozenset({"pr_ebon_cockpit_hull"})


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
        raise ValueError(f"Non-ASCII string in Wave 7C fragment: {s!r}")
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


def _load_ascii_toml(path: Path) -> dict[str, Any]:
    raw = path.read_bytes()
    if raw.startswith(b"\xef\xbb\xbf"):
        raise ValueError(f"UTF-8 BOM forbidden in fragment: {path}")
    if any(b >= 0x80 for b in raw):
        raise ValueError(f"Non-ASCII byte forbidden in fragment: {path}")
    return tomllib.loads(raw.decode("ascii"))


def _validate_fragment_invariants(fname: str, entries: list[dict[str, Any]], expected_count: int) -> None:
    if len(entries) != expected_count:
        raise ValueError(f"Expected {expected_count} [[room_replacements]] in {fname}, got {len(entries)}")
    for entry in entries:
        resref = str(entry.get("resref", "")).strip().lower()
        if resref in RETIRED_EBON_HAWK_RESREFS:
            raise ValueError(f"Retired Entry #118 resref {resref!r} forbidden in {fname}")
        mods = {str(m).strip().lower() for m in entry.get("modules", [])}
        room = str(entry.get("room", "") or "").strip().lower()
        if fname == "harbinger_ghost_ship_fragment.toml":
            if mods & FORBIDDEN_HARBINGER_MODULES:
                raise ValueError(f"Forbidden module in {fname}: {sorted(mods & FORBIDDEN_HARBINGER_MODULES)}")
            if room in FORBIDDEN_HARBINGER_VIP_ROOMS:
                raise ValueError(f"Forbidden VIP suite room in {fname}: {room}")
        elif fname == "peragus_fuel_umbilical_fragment.toml":
            if mods & FORBIDDEN_FUEL_MODULES:
                raise ValueError(f"Forbidden module in {fname}: {sorted(mods & FORBIDDEN_FUEL_MODULES)}")


def apply_env_models_toml(
    pack_dir: Path,
    fragments_dir: Path,
    check_only: bool = False,
) -> tuple[bool, int, list[str]]:
    target = pack_dir / "env_models.toml"
    if not target.is_file():
        raise FileNotFoundError(f"Target manifest not found: {target}")

    raw_bytes = target.read_bytes()
    if raw_bytes.startswith(b"\xef\xbb\xbf"):
        raise ValueError(f"UTF-8 BOM found in target manifest: {target}")
    raw_text = raw_bytes.decode("utf-8")
    existing_doc = tomllib.loads(raw_text)
    existing_models: dict[str, Any] = existing_doc.get("models", {})
    existing_rr: list[dict[str, Any]] = existing_doc.get("room_replacements", [])
    existing_identities = [_rr_identity(e) for e in existing_rr]
    seen_rr = set(existing_identities)

    pending_sections: list[tuple[str, list[dict[str, Any]]]] = []
    referenced_files: set[str] = set()
    total_frag_rr = 0

    for banner, fname, expected_count in ENV_FRAGMENTS:
        frag_doc = _load_ascii_toml(fragments_dir / fname)
        if frag_doc.get("models"):
            raise ValueError(f"Unexpected [models] overrides in Wave 7C room fragment: {fname}")
        entries = frag_doc.get("room_replacements", [])
        _validate_fragment_invariants(fname, entries, expected_count)
        total_frag_rr += len(entries)

        to_add: list[dict[str, Any]] = []
        for entry in entries:
            rel_file = str(entry.get("file", "")).strip().replace("\\", "/")
            if not rel_file:
                raise ValueError(f"Empty file path in {fname}: {entry!r}")
            referenced_files.add(rel_file)
            ident = _rr_identity(entry)
            if ident not in seen_rr:
                seen_rr.add(ident)
                to_add.append(entry)
        if to_add:
            pending_sections.append((banner, to_add))

    if total_frag_rr != 66:
        raise ValueError(f"Expected 66 Wave 7C [[room_replacements]] entries across 2 fragments, got {total_frag_rr}")

    missing_targets = sorted(rel for rel in referenced_files if not (pack_dir / rel).is_file())
    if missing_targets:
        raise FileNotFoundError(
            f"Wave 7C referenced GLB targets missing under {pack_dir}: {missing_targets}"
        )

    added_rr_count = sum(len(entries) for _, entries in pending_sections)
    if added_rr_count == 0:
        return (False, 0, missing_targets)

    nl = "\r\n" if "\r\n" in raw_text else "\n"
    norm = raw_text.replace("\r\n", "\n").rstrip("\n")
    chunks = [norm]
    for banner, entries in pending_sections:
        chunks.append(
            f"\n# ==============================================================================\n"
            f"# {banner}\n"
            f"# =============================================================================="
        )
        for entry in entries:
            chunks.append(_format_room_replacement(entry))
    updated = ("\n\n".join(chunks) + "\n").replace("\n", nl)

    # Verify newly appended chunk is strictly pure 7-bit ASCII
    appended_tail = updated[len(raw_text) :]
    if not appended_tail.isascii():
        raise RuntimeError("Generated Wave 7C TOML tail contains non-ASCII characters")

    # Strict pre-write tomllib validation and verbatim preservation checks
    parsed_after = tomllib.loads(updated)
    if parsed_after.get("models", {}) != existing_models:
        raise RuntimeError("Post-patch validation failed: existing [models] table mutated unexpectedly")
    rr_after = parsed_after.get("room_replacements", [])
    expected_rr_total = len(existing_rr) + added_rr_count
    if len(rr_after) != expected_rr_total:
        raise RuntimeError(
            f"Post-patch [[room_replacements]] count mismatch: {len(rr_after)} != {expected_rr_total}"
        )
    # Confirm every pre-existing room_replacement entry (Wave 5/7A/7B) remained intact in exact order
    after_prefix_identities = [_rr_identity(e) for e in rr_after[: len(existing_rr)]]
    if after_prefix_identities != existing_identities:
        raise RuntimeError("Post-patch validation failed: pre-existing [[room_replacements]] altered")
    # Confirm Entry #118 Ebon Hawk retirement remains preserved (never newly introduced)
    before_retired = sum(
        1 for e in existing_rr if str(e.get("resref", "")).strip().lower() in RETIRED_EBON_HAWK_RESREFS
    )
    after_retired = sum(
        1 for e in rr_after if str(e.get("resref", "")).strip().lower() in RETIRED_EBON_HAWK_RESREFS
    )
    if after_retired != before_retired:
        raise RuntimeError("Post-patch validation failed: Entry #118 retired Ebon Hawk entry count changed")

    if not check_only:
        target.write_bytes(updated.encode("utf-8"))
    return (True, added_rr_count, missing_targets)


def main() -> None:
    ap = argparse.ArgumentParser(
        description="Idempotently apply Wave 7C Lane C declarative TOML fragments to a pack directory."
    )
    ap.add_argument(
        "--pack-dir",
        required=True,
        help="Target pack/ directory containing env_models.toml and models/*.glb",
    )
    ap.add_argument(
        "--fragments-dir",
        default=str(Path(__file__).resolve().parent),
        help="Directory holding Wave 7C fragment TOMLs (default: tools/assets)",
    )
    ap.add_argument(
        "--check",
        action="store_true",
        help="Dry-run check; exit 0 if all 66 Wave 7C entries and GLB targets are present and tomllib-valid, else 1",
    )
    args = ap.parse_args()

    pack_dir = Path(args.pack_dir)
    fragments_dir = Path(args.fragments_dir)
    if not pack_dir.is_dir():
        raise SystemExit(f"pack dir not found: {pack_dir}")
    if not fragments_dir.is_dir():
        raise SystemExit(f"fragments dir not found: {fragments_dir}")

    env_changed, rr_added, missing_targets = apply_env_models_toml(
        pack_dir,
        fragments_dir,
        check_only=args.check,
    )

    mode = "CHECK" if args.check else "APPLY"
    print(
        f"[WAVE7C {mode}] env_models_changed={env_changed} room_replacements_added={rr_added} "
        f"missing_targets={missing_targets} in {pack_dir}"
    )
    if args.check and env_changed:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
