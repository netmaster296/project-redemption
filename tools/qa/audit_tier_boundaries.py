#!/usr/bin/env python3
"""
Project Redemption -- Wave 7.5 3-Tier Boundary Gate & Third-Party Notice Generator
Blueprint Reference: docs/WAVE75_REFACTOR_AND_3TIER_LICENSE_BLUEPRINT.md (Sec. 3 & Sec. 5)
Refined 3-Tier Segregation Mandate (COORDINATION.md Entry #181):
  - Tier 1 (Public Repo `project-redemption`, PR-SCL v1.0):
      Classic KOTOR II replication core (`tsl-*` crates) + 5 neutral public Rust
      extension traits (`CombatExtension`, `UiOverlayExtension`, `EnvAssetExtension`,
      `HotReloadHook`, `SimExtension`).
  - Tier 2 (PRIVATE Repo `pr-engine-foundation`, All Rights Reserved):
      STRICTLY reusable, game-agnostic engine systems usable on Jack's other projects
      (`pr-action-combat-core`, `pr-anim-ik-cloth`, `pr-radial-ui`, `pr-damage-numbers`,
      `pr-hot-reload`, `pr-flight-racing-sim`, `pr-coop-net` + `redemption-lobby`, and
      `pr-thought-cabinet` -- 8 canonical Tier 2 reusable crates).
      Hard invariants: ZERO `tsl-*` deps/imports, ZERO KOTOR/Star Wars/Odyssey/PR_*
      literals, ZERO Tier 3 content coupling.
  - Tier 3 (Openly Releasable KOTOR II Modded Experience + clean-room `pack/`):
      KOTOR II-specific modded content/quests/factions/campaign (`pr-redemption-*`
      crates + KOTOR II glue adapters + clean-room `pack/`). May depend on Tier 1 +
      neutral public interfaces; MUST NOT vendor or leak private Tier 2 proprietary
      source (`pr-*` foundation code, `LICENSE-PROPRIETARY`, or `LicenseRef-Proprietary`)
      into public Tier 1 or open Tier 3 trees.
  - Private Release Composition Root (`redemption-official`, private build workspace only):
      Optional private binary glue crate linking Tier 1 + private Tier 2 + Tier 3 into
      official prebuilt community `redemption.exe` releases without exposing or
      copyleft-tainting private Tier 2 source.

Pure Python 3 stdlib, pure 7-bit ASCII, zero UTF-8 BOM.

Usage:
  python tools/qa/audit_tier_boundaries.py --self-test
  python tools/qa/audit_tier_boundaries.py --repo . --mode pre-split --strict
  python tools/qa/audit_tier_boundaries.py --repo . --mode post-split --strict --json
  python tools/qa/audit_tier_boundaries.py --repo . --gen-notices docs/legal_drafts/THIRD_PARTY_NOTICES_DRAFT.md
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
from collections import defaultdict
from pathlib import Path
from typing import Any

# Canonical Wave 7.5 SPDX identifiers (Blueprint Sec. 5.2 + Entry #181)
SPDX_TIER1_OPEN = "SPDX-License-Identifier: LicenseRef-PR-SCL-1.0-or-later"
SPDX_PROPRIETARY = "SPDX-License-Identifier: LicenseRef-Proprietary"

# Sole-author identity markers (Blueprint Sec. 5.1)
SOLE_AUTHOR_EMAILS = {"netmaster296@gmail.com"}
SOLE_AUTHOR_NAMES = {"NET_MASTER", "Jack Thomas Mann, Jr."}

# Canonical 8 private Tier 2 reusable foundation crates (Blueprint Sec. 3.3 + Entries #181/#184)
CANONICAL_TIER2_CRATES: frozenset[str] = frozenset(
    {
        "pr-action-combat-core",
        "pr-anim-ik-cloth",
        "pr-radial-ui",
        "pr-damage-numbers",
        "pr-hot-reload",
        "pr-flight-racing-sim",
        "pr-coop-net",
        "pr-thought-cabinet",
    }
)

# Pre-split Tier 2 extraction candidates (Blueprint Sec. 3.3)
PRE_SPLIT_TIER2_CANDIDATES: dict[str, list[str]] = {
    "pr-action-combat-core": [
        "engine/render/src/redeemed_playtest.rs",
        "engine/render/src/redeemed_classes.rs",
        "engine/render/src/redeemed_gunfu.rs",
        "engine/render/src/hivemind_ai.rs",
        "engine/render/src/combo_hitbox_preview.rs",
        "engine/render/src/perf_telemetry.rs",
    ],
    "pr-anim-ik-cloth": [
        "engine/anim/src",
        "engine/render/src/anim_runtime.rs",
    ],
    "pr-radial-ui": [
        "engine/render/src/gamepad.rs",
        "engine/render/src/force_wheel.rs",
        "engine/render/src/gui_combo_builder.rs",
        "engine/render/src/faction_reputation.rs",
        "engine/render/src/gui_combat_ledger.rs",
    ],
    "pr-damage-numbers": [
        "engine/render/src/damage_numbers.rs",
    ],
    "pr-hot-reload": [
        "engine/render/src/hot_reload.rs",
    ],
    "pr-flight-racing-sim": [
        "engine/render/src/space_combat.rs",
        "engine/render/src/phase_d_arcade.rs",
        "engine/render/src/swoop_driveby.rs",
        "engine/render/src/player_speeder.rs",
    ],
    "pr-coop-net": [
        "engine/lobby/src",
        "engine/render/src/coop_net.rs",
        "engine/session/src/coop.rs",
        "engine/render/src/coop.rs",
    ],
    "pr-thought-cabinet": [
        "engine/pr-thought-cabinet/src",
    ],
}

# Pre-split files/dirs already certified 0-leak (Blueprint Sec. 3.3 + Entry #184)
PRE_SPLIT_ZERO_LEAK_GUARD_FILES: tuple[str, ...] = (
    "engine/render/src/gamepad.rs",
    "engine/pr-thought-cabinet/src",
)

# Forbidden KOTOR / Odyssey file & rig literals inside Tier 2 (substring match, case-insensitive)
FORBIDDEN_TIER2_SUBSTRING_LITERALS: tuple[str, ...] = (
    "s_female02",
    "s_male02",
    "savegame.sav",
    "savenfo.res",
    "chitin.key",
    "swkotor2",
    "dialog.tlk",
    "globalvars.res",
)

# Forbidden KOTOR / Star Wars / Odyssey universe proper nouns inside Tier 2 (word-boundary match)
FORBIDDEN_TIER2_WORD_LITERALS: tuple[str, ...] = (
    "kotor",
    "star wars",
    "star_wars",
    "odyssey",
    "lucasarts",
    "lightsaber",
    "sith",
    "jedi",
    "darth",
    "nihilus",
    "sion",
    "traya",
    "ebon hawk",
    "ebon_hawk",
    "peragus",
    "telos",
    "malachor",
    "korriban",
    "onderon",
    "dantooine",
    "nar shaddaa",
    "nar_shaddaa",
    "kreia",
    "atton",
    "visas",
    "hk-47",
    "hk47",
    "t3-m4",
    "t3m4",
    "bao-dur",
    "mandalore",
)

FORBIDDEN_TIER2_WORD_RE = re.compile(
    r"(?<![a-z0-9])(?:"
    + "|".join(re.escape(kw) for kw in sorted(FORBIDDEN_TIER2_WORD_LITERALS, key=len, reverse=True))
    + r")(?![a-z0-9])",
    re.IGNORECASE,
)

TIER2_NAMED_CRATES: frozenset[str] = frozenset({"redemption-lobby"})
TSL_IDENT_RE = re.compile(r"\btsl_[a-z0-9_]+\b")
TIER3_IDENT_RE = re.compile(r"\b(?:pr_redemption_[a-z0-9_]+|redemption_official)\b")
TIER2_IDENT_RE = re.compile(
    r"\b(?:"
    + "|".join(re.escape(c.replace("-", "_")) for c in sorted(CANONICAL_TIER2_CRATES | TIER2_NAMED_CRATES))
    + r")\b"
)
TIER3_FORBIDDEN_PR_IMPORT_RE = re.compile(
    r"(?:\b(?:use|extern\s+crate)\s+(?:::\s*)?(pr_[a-z0-9_]+)\b|(?<![A-Za-z0-9_])(pr_[a-z0-9_]+)::)"
)
PR_GLOBAL_KEY_RE = re.compile(r"(?<![A-Za-z0-9_])PR_[A-Z0-9_]+(?![A-Za-z0-9_])")
PROPRIETARY_LICENSE_TOKEN_RE = re.compile(r"LICENSE[-_]PROPRIETARY", re.IGNORECASE)
PR_CRATE_NAME_RE = re.compile(r"^pr-[a-z0-9_-]+$")
TIER3_CRATE_NAME_RE = re.compile(r"^pr-redemption-[a-z0-9_-]+$")
COMPOSITION_ROOT_CRATE_NAME = "redemption-official"

# Fallback metadata for direct & notable crates when CARGO_HOME registry cache is unavailable.
KNOWN_CRATE_META: dict[str, tuple[str, str]] = {
    "bytemuck": ("Zlib OR Apache-2.0 OR MIT", "https://github.com/Lokathor/bytemuck"),
    "cpal": ("Apache-2.0", "https://github.com/rustaudio/cpal"),
    "flate2": ("MIT OR Apache-2.0", "https://github.com/rust-lang/flate2-rs"),
    "gilrs": ("Apache-2.0/MIT", "https://gitlab.com/gilrs-project/gilrs"),
    "glam": ("MIT OR Apache-2.0", "https://github.com/bitshifter/glam-rs"),
    "png": ("MIT OR Apache-2.0", "https://github.com/image-rs/image-png"),
    "pollster": ("Apache-2.0/MIT", "https://github.com/zesterer/pollster"),
    "r-efi": ("MIT OR Apache-2.0 OR LGPL-2.1-or-later", "https://github.com/r-efi/r-efi"),
    "symphonia": ("MPL-2.0", "https://github.com/pdeljanov/Symphonia"),
    "symphonia-bundle-mp3": ("MPL-2.0", "https://github.com/pdeljanov/Symphonia"),
    "symphonia-codec-adpcm": ("MPL-2.0", "https://github.com/pdeljanov/Symphonia"),
    "symphonia-codec-pcm": ("MPL-2.0", "https://github.com/pdeljanov/Symphonia"),
    "symphonia-core": ("MPL-2.0", "https://github.com/pdeljanov/Symphonia"),
    "symphonia-format-riff": ("MPL-2.0", "https://github.com/pdeljanov/Symphonia"),
    "symphonia-metadata": ("MPL-2.0", "https://github.com/pdeljanov/Symphonia"),
    "toml_edit": ("MIT OR Apache-2.0", "https://github.com/toml-rs/toml"),
    "wgpu": ("MIT OR Apache-2.0", "https://github.com/gfx-rs/wgpu"),
    "winit": ("Apache-2.0", "https://github.com/rust-windowing/winit"),
}

# Highlighted transitive crates grouped by subsystem for THIRD_PARTY_NOTICES_DRAFT.md
KEY_TRANSITIVE_ROLES: dict[str, str] = {
    "ab_glyph": "TrueType/OpenType glyph rasterizer (UI font rendering)",
    "alsa": "Linux ALSA audio backend (via cpal)",
    "ash": "Vulkan FFI bindings (via wgpu-hal)",
    "bytemuck_derive": "Zero-copy Pod/Zeroable derive macros (via bytemuck)",
    "coreaudio-rs": "macOS CoreAudio backend (via cpal)",
    "encoding_rs": "Character encoding support (transitively required; multi-licensed)",
    "fdeflate": "Fast PNG DEFLATE decoder/encoder (via png)",
    "gilrs-core": "Low-level gamepad HID backend (via gilrs)",
    "glow": "OpenGL/GLES backend bindings (via wgpu-hal)",
    "gpu-alloc": "Vulkan/DX12 GPU memory suballocator (via wgpu-hal)",
    "gpu-allocator": "Vulkan/DX12 GPU memory allocator (via wgpu-hal)",
    "libloading": "Dynamic library loader for GPU/audio drivers (ISC)",
    "metal": "macOS Metal GPU bindings (via wgpu-hal)",
    "miniz_oxide": "Pure-Rust DEFLATE/zlib implementation (via flate2/png)",
    "naga": "WGSL shader compiler and IR backend (via wgpu)",
    "r-efi": "UEFI bindings (elected under permissive MIT / Apache-2.0 option)",
    "raw-window-handle": "Cross-platform native window handle traits (via winit/wgpu)",
    "rustix": "Safe POSIX/Linux syscall bindings (via winit/calloop)",
    "symphonia-bundle-mp3": "MPL-2.0 MP3 audio decoder (via symphonia in tsl-audio)",
    "symphonia-codec-adpcm": "MPL-2.0 ADPCM audio decoder (via symphonia dev-dep in tsl-audio)",
    "symphonia-codec-pcm": "MPL-2.0 PCM audio decoder (via symphonia dev-dep in tsl-audio)",
    "symphonia-core": "MPL-2.0 audio codec/container primitives (via symphonia in tsl-audio)",
    "symphonia-format-riff": "MPL-2.0 WAV/RIFF container parser (via symphonia dev-dep in tsl-audio)",
    "symphonia-metadata": "MPL-2.0 audio tag/metadata parser (via symphonia in tsl-audio)",
    "tiny-skia": "CPU 2D path rasterizer (BSD-3-Clause, via winit/wayland)",
    "unicode-ident": "Unicode identifier tables (MIT/Apache-2.0 AND Unicode-3.0)",
    "wasapi": "Windows WASAPI audio backend (via cpal)",
    "wgpu-core": "WebGPU validation, tracking, and command recording (via wgpu)",
    "wgpu-hal": "WebGPU hardware abstraction layer for DX12/Vulkan/Metal/GL (via wgpu)",
    "wgpu-types": "Shared WebGPU descriptor and limit types (via wgpu)",
    "windows": "Microsoft Win32/DX12 Rust bindings (via wgpu-hal/winit/cpal)",
    "windows-sys": "Microsoft Win32 FFI bindings (via winit/cpal/gilrs)",
    "winnow": "Parser combinator library (via toml_edit)",
    "zlib-rs": "Pure-Rust zlib/DEFLATE engine (Zlib, via flate2)",
}


def sanitize_ascii(text: str) -> str:
    """Normalizes text to strictly 7-bit printable ASCII."""
    replacements = {
        "\u2014": "--",
        "\u2013": "-",
        "\u2018": "'",
        "\u2019": "'",
        "\u201c": '"',
        "\u201d": '"',
        "\u00a7": "Sec. ",
        "\u00a9": "(c)",
        "\u00a0": " ",
    }
    for src, dst in replacements.items():
        text = text.replace(src, dst)
    return "".join(ch if ord(ch) < 128 else "?" for ch in text)


def _blank_preserving_newlines(chunk: str) -> str:
    return "".join("\n" if ch == "\n" else " " for ch in chunk)


def _skip_rust_string_or_char(src: str, i: int) -> int:
    """Returns end index if src[i:] starts a Rust string, raw string, byte string, or char literal."""
    n = len(src)
    ch = src[i]

    # Raw string r#"..."# or br#"..."#
    if ch == "r" or (ch == "b" and i + 1 < n and src[i + 1] == "r"):
        j = i + (2 if ch == "b" else 1)
        hashes = 0
        while j < n and src[j] == "#":
            hashes += 1
            j += 1
        if j < n and src[j] == '"':
            j += 1
            closer = '"' + ("#" * hashes)
            end = src.find(closer, j)
            return n if end == -1 else end + len(closer)

    # Byte string b"..."
    if ch == "b" and i + 1 < n and src[i + 1] == '"':
        i += 1
        ch = '"'

    # Normal string "..."
    if ch == '"':
        j = i + 1
        while j < n:
            c = src[j]
            if c == "\\":
                j += 2
                continue
            if c == '"':
                return j + 1
            j += 1
        return n

    # Char literal 'x' / '\x' / b'x' (ignoring Rust lifetimes like `'a` or `'static`)
    if ch == "'" or (ch == "b" and i + 1 < n and src[i + 1] == "'"):
        j = i + (2 if ch == "b" else 1)
        if j < n and src[j] == "\\":
            j += 2
            while j < n and src[j] != "'" and src[j] != "\n":
                j += 1
            if j < n and src[j] == "'":
                return j + 1
        elif j + 1 < n and src[j] != "\n" and src[j + 1] == "'":
            return j + 2

    return i


def strip_rust_comments_preserve_lines(src: str) -> str:
    """Replaces Rust // and nested /* ... */ comments with spaces, preserving line numbers."""
    out: list[str] = []
    i = 0
    n = len(src)
    while i < n:
        nxt = _skip_rust_string_or_char(src, i)
        if nxt > i:
            out.append(src[i:nxt])
            i = nxt
            continue
        if src[i] == "/" and i + 1 < n and src[i + 1] == "/":
            j = i + 2
            while j < n and src[j] != "\n":
                j += 1
            out.append(" " * (j - i))
            i = j
            continue
        if src[i] == "/" and i + 1 < n and src[i + 1] == "*":
            depth = 1
            j = i + 2
            while j < n and depth > 0:
                if src[j] == "/" and j + 1 < n and src[j + 1] == "*":
                    depth += 1
                    j += 2
                elif src[j] == "*" and j + 1 < n and src[j + 1] == "/":
                    depth -= 1
                    j += 2
                else:
                    j += 1
            out.append(_blank_preserving_newlines(src[i:j]))
            i = j
            continue
        out.append(src[i])
        i += 1
    return "".join(out)


def split_rust_code_and_strings(comment_free_src: str) -> tuple[str, list[tuple[int, str]]]:
    """
    Separates comment-free Rust source into:
      1. code_without_strings (string literals blanked out, preserving line numbers)
      2. list of (1-based line_no, decoded_string_value) for all string/raw-string literals.
    """
    code_out: list[str] = []
    strings: list[tuple[int, str]] = []
    i = 0
    n = len(comment_free_src)
    line_no = 1

    while i < n:
        ch = comment_free_src[i]
        if ch == "\n":
            code_out.append("\n")
            line_no += 1
            i += 1
            continue

        # Skip char literals cleanly
        if ch == "'" or (ch == "b" and i + 1 < n and comment_free_src[i + 1] == "'"):
            nxt = _skip_rust_string_or_char(comment_free_src, i)
            if nxt > i:
                chunk = comment_free_src[i:nxt]
                code_out.append(chunk)
                line_no += chunk.count("\n")
                i = nxt
                continue

        # Raw string r#"..."# or br#"..."#
        is_raw = False
        raw_prefix_len = 0
        if ch == "r" and (i == 0 or not (comment_free_src[i - 1].isalnum() or comment_free_src[i - 1] == "_")):
            is_raw = True
            raw_prefix_len = 1
        elif (
            ch == "b"
            and i + 1 < n
            and comment_free_src[i + 1] == "r"
            and (i == 0 or not (comment_free_src[i - 1].isalnum() or comment_free_src[i - 1] == "_"))
        ):
            is_raw = True
            raw_prefix_len = 2

        if is_raw:
            j = i + raw_prefix_len
            hashes = 0
            while j < n and comment_free_src[j] == "#":
                hashes += 1
                j += 1
            if j < n and comment_free_src[j] == '"':
                start_line = line_no
                j += 1
                closer = '"' + ("#" * hashes)
                end = comment_free_src.find(closer, j)
                end_idx = n if end == -1 else end + len(closer)
                val = comment_free_src[j : (n if end == -1 else end)]
                strings.append((start_line, val))
                chunk = comment_free_src[i:end_idx]
                code_out.append(_blank_preserving_newlines(chunk))
                line_no += chunk.count("\n")
                i = end_idx
                continue

        # Normal string "..." or byte string b"..."
        if ch == '"' or (ch == "b" and i + 1 < n and comment_free_src[i + 1] == '"'):
            start_line = line_no
            j = i + (2 if ch == "b" else 1)
            chars: list[str] = []
            while j < n:
                c = comment_free_src[j]
                if c == "\\":
                    if j + 1 < n and comment_free_src[j + 1] in ("\n", "\r"):
                        j += 1
                        while j < n and comment_free_src[j] in (" ", "\t", "\r", "\n"):
                            j += 1
                        continue
                    if j + 1 < n:
                        esc = comment_free_src[j + 1]
                        chars.append({"n": "\n", "t": "\t", "r": "\r", '"': '"', "\\": "\\"}.get(esc, esc))
                        j += 2
                        continue
                if c == '"':
                    j += 1
                    break
                chars.append(c)
                j += 1
            chunk = comment_free_src[i:j]
            strings.append((start_line, "".join(chars)))
            code_out.append(_blank_preserving_newlines(chunk))
            line_no += chunk.count("\n")
            i = j
            continue

        code_out.append(ch)
        i += 1

    return "".join(code_out), strings


def read_toml_file(path: Path) -> tuple[dict[str, Any] | None, str | None, bool]:
    """Reads a TOML file. Returns (parsed_dict, error_msg, has_utf8_bom)."""
    try:
        raw = path.read_bytes()
    except OSError as exc:
        return None, f"read error: {exc}", False
    has_bom = raw.startswith(b"\xef\xbb\xbf")
    text = raw[3:].decode("utf-8", errors="replace") if has_bom else raw.decode("utf-8", errors="replace")
    try:
        return tomllib.loads(text), None, has_bom
    except tomllib.TOMLDecodeError as exc:
        return None, f"TOML parse error: {exc}", has_bom


def rel_posix(path: Path, base: Path) -> str:
    try:
        return str(path.resolve().relative_to(base.resolve())).replace("\\", "/")
    except ValueError:
        return str(path).replace("\\", "/")


def extract_manifest_dep_names(toml_data: dict[str, Any]) -> list[tuple[str, str]]:
    """Extracts (section_label, dep_package_name) from all dependency tables in a Cargo.toml."""
    deps: list[tuple[str, str]] = []

    def collect_table(sec_label: str, table: Any) -> None:
        if not isinstance(table, dict):
            return
        for key, spec in table.items():
            pkg_name = key
            if isinstance(spec, dict) and isinstance(spec.get("package"), str):
                pkg_name = spec["package"]
            deps.append((sec_label, pkg_name))

    for sec in ("dependencies", "dev-dependencies", "build-dependencies"):
        collect_table(sec, toml_data.get(sec))

    ws = toml_data.get("workspace")
    if isinstance(ws, dict):
        collect_table("workspace.dependencies", ws.get("dependencies"))

    target_tbl = toml_data.get("target")
    if isinstance(target_tbl, dict):
        for target_cfg, sub in target_tbl.items():
            if isinstance(sub, dict):
                for sec in ("dependencies", "dev-dependencies", "build-dependencies"):
                    collect_table(f"target.{target_cfg}.{sec}", sub.get(sec))

    patch_tbl = toml_data.get("patch")
    if isinstance(patch_tbl, dict):
        for reg_name, sub in patch_tbl.items():
            collect_table(f"patch.{reg_name}", sub)

    return deps


def scan_rust_file_for_tier2_leaks(
    rs_path: Path,
    base_dir: Path,
    ignore_tsl_idents: set[str] | None = None,
) -> dict[str, list[dict[str, Any]]]:
    """
    Scans a single .rs file for Tier 2 game-agnostic violations:
      - tsl_* imports/paths (Tier 1 coupling)
      - pr_redemption_* / redemption_official imports/paths (Tier 3 content coupling)
      - PR_* persistent global keys
      - KOTOR / Star Wars / Odyssey literals (s_female02, SAVEGAME.sav, chitin.key, etc.)
    """
    ignore_set = ignore_tsl_idents or set()
    rel = rel_posix(rs_path, base_dir)
    raw = rs_path.read_bytes()
    text = raw.decode("utf-8", errors="replace")
    no_comments = strip_rust_comments_preserve_lines(text)
    code_only, string_lits = split_rust_code_and_strings(no_comments)

    tsl_imports: list[dict[str, Any]] = []
    tier3_imports: list[dict[str, Any]] = []
    pr_keys: list[dict[str, Any]] = []
    kotor_lits: list[dict[str, Any]] = []

    for line_no, line in enumerate(code_only.splitlines(), start=1):
        for m in TSL_IDENT_RE.finditer(line):
            ident = m.group(0)
            if ident in ignore_set:
                continue
            tsl_imports.append({"file": rel, "line": line_no, "ident": ident})
        for m in TIER3_IDENT_RE.finditer(line):
            tier3_imports.append({"file": rel, "line": line_no, "ident": m.group(0)})

    for line_no, val in string_lits:
        for m in PR_GLOBAL_KEY_RE.finditer(val):
            pr_keys.append({"file": rel, "line": line_no, "key": m.group(0)})
        low_val = val.lower()
        seen_lit_on_string: set[str] = set()
        for forbidden in FORBIDDEN_TIER2_SUBSTRING_LITERALS:
            if forbidden in low_val:
                seen_lit_on_string.add(forbidden)
                kotor_lits.append(
                    {
                        "file": rel,
                        "line": line_no,
                        "literal": forbidden,
                        "category": "kotor_odyssey_file_or_rig",
                        "preview": sanitize_ascii(val[:80]),
                    }
                )
        for m in FORBIDDEN_TIER2_WORD_RE.finditer(val):
            kw = m.group(0).lower()
            if kw in seen_lit_on_string:
                continue
            seen_lit_on_string.add(kw)
            kotor_lits.append(
                {
                    "file": rel,
                    "line": line_no,
                    "literal": kw,
                    "category": "kotor_star_wars_universe",
                    "preview": sanitize_ascii(val[:80]),
                }
            )

    return {
        "tsl_imports": tsl_imports,
        "tier3_imports": tier3_imports,
        "pr_keys": pr_keys,
        "kotor_literals": kotor_lits,
    }


def is_tier2_crate_name(name: str) -> bool:
    """Returns True if name is a private Tier 2 reusable foundation crate (pr-* non-redemption, or redemption-lobby)."""
    return (bool(PR_CRATE_NAME_RE.match(name)) and not bool(TIER3_CRATE_NAME_RE.match(name))) or (
        name in TIER2_NAMED_CRATES
    )


def is_public_forbidden_crate_ref(name: str) -> bool:
    """Returns True if name is forbidden inside public Tier 1 engine/ manifests."""
    return (
        bool(PR_CRATE_NAME_RE.match(name))
        or (name in TIER2_NAMED_CRATES)
        or (name == COMPOSITION_ROOT_CRATE_NAME)
    )


def classify_crate_tier(
    pkg_name: str,
    cargo_toml_path: Path,
    public_engine_dir: Path | None,
    origin_hint: str | None = None,
) -> str:
    """Classifies a crate as tier1, tier2, tier3, composition_root, or unknown."""
    if pkg_name == COMPOSITION_ROOT_CRATE_NAME:
        return "composition_root"
    if TIER3_CRATE_NAME_RE.match(pkg_name):
        return "tier3"
    if is_tier2_crate_name(pkg_name):
        return "tier2"
    if origin_hint in ("tier2", "tier3"):
        return origin_hint
    if public_engine_dir is not None:
        try:
            cargo_toml_path.resolve().relative_to(public_engine_dir.resolve())
            return "tier1"
        except ValueError:
            pass
    if pkg_name.startswith("tsl-"):
        return "tier1"
    return "unknown"


def discover_extra_crates(
    search_roots: list[tuple[Path, str | None]],
    already_seen: set[Path],
) -> list[tuple[Path, str | None]]:
    """Finds (Cargo.toml, origin_hint) under Tier 2/3/composition roots (skipping target/ and .git/)."""
    found: list[tuple[Path, str | None]] = []
    skip_dirs = {"target", ".git", "node_modules", "__pycache__", ".venv", "venv"}
    for root, hint in search_roots:
        if not root.is_dir():
            continue
        for cur, dirs, files in os.walk(root):
            dirs[:] = sorted(d for d in dirs if d not in skip_dirs)
            if "Cargo.toml" in files:
                ct = (Path(cur) / "Cargo.toml").resolve()
                if ct not in already_seen:
                    already_seen.add(ct)
                    found.append((ct, hint))
    return found


def check_git_sole_author(repo: Path) -> dict[str, Any]:
    """Captures git shortlog -sne HEAD (and --all) to verify sole-author provenance."""
    info: dict[str, Any] = {
        "git_available": False,
        "head_sha": None,
        "head_authors": [],
        "all_authors": [],
        "unique_head_emails": [],
        "sole_author_verified": False,
        "non_sole_authors": [],
    }
    sha_proc = subprocess.run(
        ["git", "-C", str(repo), "rev-parse", "--short", "HEAD"],
        capture_output=True,
        text=True,
        check=False,
    )
    if sha_proc.returncode != 0:
        return info
    info["git_available"] = True
    info["head_sha"] = sha_proc.stdout.strip()

    line_re = re.compile(r"^\s*(\d+)\s+(.+?)\s+<([^>]+)>\s*$")

    def parse_shortlog(ref_arg: str) -> list[dict[str, Any]]:
        proc = subprocess.run(
            ["git", "-C", str(repo), "shortlog", "-sne", ref_arg],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )
        rows: list[dict[str, Any]] = []
        if proc.returncode != 0:
            return rows
        for ln in proc.stdout.splitlines():
            m = line_re.match(ln)
            if m:
                rows.append(
                    {
                        "commits": int(m.group(1)),
                        "name": sanitize_ascii(m.group(2).strip()),
                        "email": sanitize_ascii(m.group(3).strip().lower()),
                    }
                )
        return rows

    head_rows = parse_shortlog("HEAD")
    all_rows = parse_shortlog("--all")
    info["head_authors"] = head_rows
    info["all_authors"] = all_rows

    unique_emails = sorted({r["email"] for r in head_rows})
    info["unique_head_emails"] = unique_emails

    non_sole = [
        r
        for r in head_rows
        if r["email"] not in SOLE_AUTHOR_EMAILS and r["name"] not in SOLE_AUTHOR_NAMES
    ]
    info["non_sole_authors"] = non_sole
    info["sole_author_verified"] = bool(head_rows) and len(non_sole) == 0
    return info


def parse_cargo_lock(lock_path: Path) -> tuple[list[dict[str, Any]], list[dict[str, Any]], str]:
    """
    Parses engine/Cargo.lock using canonical LF bytes (stripping any UTF-8 BOM and
    normalizing CRLF -> LF) so lockfile SHA-256 is 100% deterministic across OS checkouts.
    Returns (workspace_packages, external_packages, sha256_hex).
    """
    raw = lock_path.read_bytes()
    if raw.startswith(b"\xef\xbb\xbf"):
        raw = raw[3:]
    canonical = raw.replace(b"\r\n", b"\n").replace(b"\r", b"\n")
    sha256_hex = hashlib.sha256(canonical).hexdigest()
    text = canonical.decode("utf-8", errors="replace")
    data = tomllib.loads(text)
    pkgs = data.get("package", [])
    ws: list[dict[str, Any]] = []
    ext: list[dict[str, Any]] = []
    for p in pkgs:
        if not isinstance(p, dict):
            continue
        if "source" in p:
            ext.append(p)
        else:
            ws.append(p)
    ws.sort(key=lambda x: (str(x.get("name", "")), str(x.get("version", ""))))
    ext.sort(key=lambda x: (str(x.get("name", "")), str(x.get("version", ""))))
    return ws, ext, sha256_hex


def resolve_cargo_registry_dirs(cargo_home: Path | None) -> list[Path]:
    """Returns existing Cargo registry src directories for upstream Cargo.toml lookup."""
    base = cargo_home
    if base is None:
        env_home = os.environ.get("CARGO_HOME")
        base = Path(env_home) if env_home else (Path.home() / ".cargo")
    src_root = base / "registry" / "src"
    if not src_root.is_dir():
        return []
    return sorted(p for p in src_root.iterdir() if p.is_dir())


def lookup_crate_meta(
    name: str,
    version: str,
    registry_dirs: list[Path],
) -> tuple[str, str, str]:
    """Returns (license_expr, upstream_url, source_origin)."""
    for reg_dir in registry_dirs:
        ct = reg_dir / f"{name}-{version}" / "Cargo.toml"
        if ct.is_file():
            data, err, _ = read_toml_file(ct)
            if data and not err:
                pkg = data.get("package", {})
                if isinstance(pkg, dict):
                    lic = pkg.get("license") or pkg.get("license-file") or "UNKNOWN"
                    repo = pkg.get("repository") or pkg.get("homepage") or ""
                    return (
                        sanitize_ascii(str(lic).strip()),
                        sanitize_ascii(str(repo).strip()),
                        "cargo-registry",
                    )
    if name in KNOWN_CRATE_META:
        lic, repo = KNOWN_CRATE_META[name]
        return lic, repo, "builtin-fallback"
    return "UNKNOWN (populate CARGO_HOME registry cache to resolve)", "", "unresolved"


def collect_direct_external_deps(public_engine_dir: Path) -> dict[str, list[tuple[str, str]]]:
    """Maps direct external crate name -> sorted list of (workspace_crate, dep_section)."""
    ws_toml_path = public_engine_dir / "Cargo.toml"
    ws_data, err, _ = read_toml_file(ws_toml_path)
    direct: dict[str, list[tuple[str, str]]] = defaultdict(list)
    if not ws_data or err:
        return direct
    members = ws_data.get("workspace", {}).get("members", [])
    for member in members:
        ct = public_engine_dir / member / "Cargo.toml"
        cdata, cerr, _ = read_toml_file(ct)
        if not cdata or cerr:
            continue
        pkg_name = str(cdata.get("package", {}).get("name", member))
        for sec in ("dependencies", "dev-dependencies", "build-dependencies"):
            tbl = cdata.get(sec, {})
            if not isinstance(tbl, dict):
                continue
            for dep_key, spec in tbl.items():
                if isinstance(spec, dict) and "path" in spec:
                    continue
                dep_name = spec["package"] if isinstance(spec, dict) and isinstance(spec.get("package"), str) else dep_key
                direct[dep_name].append((pkg_name, sec))
    for k in direct:
        direct[k] = sorted(set(direct[k]))
    return direct


def generate_third_party_notices(repo: Path, cargo_home: Path | None = None) -> str:
    """
    Deterministically builds pure 7-bit ASCII THIRD_PARTY_NOTICES_DRAFT.md from
    engine/Cargo.lock, workspace Cargo.toml files, and optional CARGO_HOME cache.
    """
    engine_dir = repo / "engine"
    if not (engine_dir / "Cargo.lock").is_file() and (repo / "core" / "engine" / "Cargo.lock").is_file():
        engine_dir = repo / "core" / "engine"
    lock_path = engine_dir / "Cargo.lock"
    if not lock_path.is_file():
        raise FileNotFoundError(f"Cargo.lock not found at {lock_path}")

    ws_pkgs, ext_pkgs, lock_sha256 = parse_cargo_lock(lock_path)
    direct_map = collect_direct_external_deps(engine_dir)
    registry_dirs = resolve_cargo_registry_dirs(cargo_home)

    enriched: list[dict[str, str]] = []
    lic_counts: dict[str, int] = defaultdict(int)
    symphonia_rows: list[dict[str, str]] = []
    multi_copyleft_rows: list[dict[str, str]] = []

    for pkg in ext_pkgs:
        name = sanitize_ascii(str(pkg.get("name", "")))
        version = sanitize_ascii(str(pkg.get("version", "")))
        checksum = sanitize_ascii(str(pkg.get("checksum", "")))
        lic, url, origin = lookup_crate_meta(name, version, registry_dirs)
        crates_io_url = f"https://crates.io/crates/{name}/{version}"
        rec = {
            "name": name,
            "version": version,
            "checksum": checksum,
            "license": lic,
            "url": url or crates_io_url,
            "crates_io": crates_io_url,
            "origin": origin,
        }
        enriched.append(rec)
        lic_counts[lic] += 1
        if name.startswith("symphonia"):
            symphonia_rows.append(rec)
        elif "LGPL" in lic or "GPL" in lic or "MPL" in lic:
            multi_copyleft_rows.append(rec)

    symphonia_primary_ver = next(
        (r["version"] for r in symphonia_rows if r["name"] == "symphonia"),
        symphonia_rows[0]["version"] if symphonia_rows else "unknown",
    )

    direct_rows: list[tuple[dict[str, str], list[tuple[str, str]]]] = []
    for rec in enriched:
        if rec["name"] in direct_map:
            direct_rows.append((rec, direct_map[rec["name"]]))

    key_trans_rows: list[tuple[dict[str, str], str]] = []
    for rec in enriched:
        if rec["name"] in KEY_TRANSITIVE_ROLES:
            key_trans_rows.append((rec, KEY_TRANSITIVE_ROLES[rec["name"]]))

    lines: list[str] = [
        "# Third-Party Software Notices & Dependency Attribution -- `Project Redemption`",
        "",
        "> ============================================================================",
        "> DRAFT FOR IP ATTORNEY REVIEW -- NOT YET ACTIVE",
        "> ============================================================================",
        "> This draft notice file was deterministically generated from live",
        "> `engine/Cargo.lock` ahead of the Wave 7.5 3-tier repository split.",
        "> Before shipping official prebuilt binary releases (`redemption.exe`,",
        "> `redemption-cli.exe`, `redemption-lobby.exe`) or activating",
        "> `THIRD_PARTY_NOTICES.txt` at repository root, have qualified IP counsel",
        "> review full upstream license text bundling and MPL-2.0 Sec. 3.3 notice",
        "> placement.",
        "",
        "## Deterministic Generation Provenance",
        "",
        "- **Source Lockfile:** `engine/Cargo.lock`",
        f"- **Lockfile SHA-256:** `{lock_sha256}`",
        f"- **Workspace Crates Parsed:** `{len(ws_pkgs)}`",
        f"- **Direct External Crates:** `{len(direct_map)}`",
        f"- **Total Resolved External Packages:** `{len(enriched)}`",
        f"- **MPL-2.0 Weak-Copyleft Crates (`symphonia*`):** `{len(symphonia_rows)}`",
        "- **Regeneration Command:**",
        "  `python tools/qa/audit_tier_boundaries.py --repo . --gen-notices docs/legal_drafts/THIRD_PARTY_NOTICES_DRAFT.md`",
        "",
        "---",
        "",
        "## 1. License Compatibility Overview Across All 3 Wave 7.5 Tiers",
        "",
        "All third-party Rust dependencies linked into `Project Redemption` remain",
        "governed strictly by their respective upstream open-source licenses. Under",
        "Section 8 of the Project Redemption Strong-Copyleft License (`PR-SCL v1.0`,",
        "root `LICENSE`), unmodified standalone third-party dependencies are expressly",
        "carved out from re-licensing and retain their upstream open-source rights",
        "across every Wave 7.5 distribution layer:",
        "",
        "1. **Tier 1 (Public Copyleft Classic Core -- `PR-SCL v1.0`):** Standalone",
        "   Classic KOTOR II engine (`tsl-*` crates) + 5 neutral public Rust extension",
        "   traits in the public `project-redemption` repository.",
        "2. **Tier 2 (Private Reusable Cross-Project Engine Foundation -- `All Rights Reserved`):**",
        "   Game-agnostic engine crates in private `pr-engine-foundation` (`0` `tsl-*`",
        "   deps, `0` KOTOR/Star Wars literals, `0` Tier 3 coupling; links only",
        "   permissive upstream crates such as `glam`, `bytemuck`, `toml_edit`, `gilrs`).",
        "3. **Tier 3 (Openly Releasable KOTOR II Modded Experience & `pack/`):**",
        "   KOTOR II-specific modded campaigns, quests, factions, adapters, and",
        "   clean-room `pack/` assets, cleanly decoupled from private Tier 2 source so",
        "   official prebuilt modded community releases (`redemption.exe`) and the",
        "   open Tier 3 KOTOR II content layer preserve full upstream third-party",
        "   attributions without exposing or copyleft-tainting Tier 2 foundation code.",
        "",
        "- **Permissive Crates:** All non-MPL third-party crates are available under",
        "  permissive open-source licenses (MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause,",
        "  ISC, Zlib, Unlicense, 0BSD, CC0-1.0, and Unicode-3.0).",
    ]

    if multi_copyleft_rows:
        mc_desc = ", ".join(f"`{r['name']} {r['version']}` (`{r['license']}`)" for r in multi_copyleft_rows)
        lines.extend(
            [
                f"- **Multi-Licensed Permissive Election:** {mc_desc} are multi-licensed",
                "  upstream and are expressly elected and used by Project Redemption solely",
                "  under their permissive `MIT` / `Apache-2.0` license options (NOT LGPL).",
            ]
        )

    lines.extend(
        [
            "- **File-Level Weak Copyleft (`MPL-2.0`):** The unmodified `symphonia*` audio",
            "  decoder crates used in Tier 1 `tsl-audio` are licensed under the Mozilla",
            "  Public License 2.0 (`MPL-2.0`) and combined into a Larger Work pursuant to",
            "  `MPL-2.0` Section 3.3 and `PR-SCL v1.0` Section 8.2 (see Section 2 below).",
            "",
            "### License Expression Distribution (`engine/Cargo.lock`)",
            "",
            "| Package Count | SPDX / Upstream License Expression |",
            "| -: | :--- |",
        ]
    )

    for lic_expr, count in sorted(lic_counts.items(), key=lambda kv: (-kv[1], kv[0])):
        lines.append(f"| {count} | `{lic_expr}` |")

    lines.extend(
        [
            "",
            "---",
            "",
            "## 2. Mandatory `MPL-2.0` Section 3.3 Larger Work & Source-Availability Notice (`symphonia*`)",
            "",
            "The `tsl-audio` crate (Tier 1 KOTOR II Replication Core) statically links",
            "unmodified upstream `symphonia*` crates for pure-Rust audio decoding",
            "(runtime `mp3` playback decoding; plus `wav`, `adpcm`, and `pcm` in",
            "`tsl-audio` `[dev-dependencies]` verification tests).",
            "",
            "### Locked `symphonia*` Packages (`engine/Cargo.lock`)",
            "",
            "| Crate | Version | License | Upstream Repository | Cargo.lock SHA-256 (Prefix) |",
            "| :--- | :--- | :--- | :--- | :--- |",
        ]
    )

    for rec in symphonia_rows:
        chk = rec["checksum"][:16] if rec["checksum"] else "n/a"
        lines.append(
            f"| `{rec['name']}` | `{rec['version']}` | `{rec['license']}` | {rec['url']} | `{chk}` |"
        )

    lines.extend(
        [
            "",
            "### `MPL-2.0` Section 3.3 Compliance & Source-Availability Statement",
            "",
            "Pursuant to **Mozilla Public License, Version 2.0 (`MPL-2.0`) Section 3.3**",
            "(\"Distribution of a Larger Work\") and **`PR-SCL v1.0` Section 8.2**:",
            "",
            "1. **Standalone Upstream Files Remain Under `MPL-2.0`:** The unmodified",
            "   `symphonia*` source files linked into Project Redemption executables",
            "   (public Tier 1 Classic builds, open Tier 3 KOTOR II modded builds, and",
            "   official prebuilt `redemption.exe` community releases) are governed solely",
            "   by the Mozilla Public License, v. 2.0 (`https://mozilla.org/MPL/2.0/`).",
            "   Neither `PR-SCL v1.0` nor `LICENSE-PROPRIETARY` restricts or alters any",
            "   recipient's rights under `MPL-2.0` with respect to those standalone",
            "   upstream `symphonia*` files.",
            "2. **Source Code Availability (Unmodified Upstream):** Complete, exact",
            "   source code for every `symphonia*` crate version listed above is publicly",
            "   available free of charge from:",
            "   - Upstream GitHub Repository: `https://github.com/pdeljanov/Symphonia`",
            f"   - Crates.io Immutable Package Archives: `https://crates.io/crates/symphonia/{symphonia_primary_ver}`",
            "     (and each matching `symphonia-*` package URL, verifiable against the",
            "     exact SHA-256 checksums pinned in `engine/Cargo.lock`).",
            "   - Maintainer Written-Request Fallback: For at least three (3) years",
            "     following distribution of any official binary release, any recipient",
            "     may also obtain the exact unmodified `symphonia*` source archive free",
            "     of charge via network link by emailing `netmaster296@gmail.com`.",
            "3. **No Local Modifications to `MPL-2.0` Files:** Project Redemption does",
            "   not vendor or modify any `symphonia*` source file. If any future release",
            "   ever modifies an `MPL-2.0` file, all modifications to that file must be",
            "   distributed in Source Code Form under `MPL-2.0` in full compliance with",
            "   `MPL-2.0` Sections 3.1-3.2.",
            "",
            "---",
            "",
            "## 3. Direct Third-Party Rust Dependencies",
            "",
            "| Crate | Version | License | Workspace Consumers | Upstream Repository | Lock SHA-256 |",
            "| :--- | :--- | :--- | :--- | :--- | :--- |",
        ]
    )

    for rec, consumers in direct_rows:
        cons_str = ", ".join(f"`{c}` ({s})" for c, s in consumers)
        chk = rec["checksum"][:16] if rec["checksum"] else "n/a"
        lines.append(
            f"| `{rec['name']}` | `{rec['version']}` | `{rec['license']}` | {cons_str} | {rec['url']} | `{chk}` |"
        )

    lines.extend(
        [
            "",
            "---",
            "",
            "## 4. Key Transitive Third-Party Crates & Multi-License Elections",
            "",
            "| Crate | Version | License | Architectural Role / Election Note | Upstream URL |",
            "| :--- | :--- | :--- | :--- | :--- |",
        ]
    )

    for rec, role in key_trans_rows:
        lines.append(
            f"| `{rec['name']}` | `{rec['version']}` | `{rec['license']}` | {role} | {rec['url']} |"
        )

    lines.extend(
        [
            "",
            "---",
            "",
            f"## 5. Complete Deterministic `engine/Cargo.lock` Third-Party Inventory ({len(enriched)} Packages)",
            "",
            "| # | Crate | Version | License | Upstream / Crates.io URL | Lock SHA-256 |",
            "| -: | :--- | :--- | :--- | :--- | :--- |",
        ]
    )

    for idx, rec in enumerate(enriched, start=1):
        chk = rec["checksum"][:16] if rec["checksum"] else "n/a"
        lines.append(
            f"| {idx} | `{rec['name']}` | `{rec['version']}` | `{rec['license']}` | {rec['url']} | `{chk}` |"
        )

    lines.extend(
        [
            "",
            "---",
            "",
            "## 6. Community Attribution Reference & Attorney Review Checklist",
            "",
            "- **Original Creators & Community Credits:** See repository root `CREDITS.md`",
            "  and `LEGAL.md` for non-affiliation disclaimers (Obsidian Entertainment, Inc.,",
            "  BioWare / Electronic Arts Inc., Lucasfilm Ltd. / The Walt Disney Company,",
            "  Aspyr Media, Inc.) and KOTOR community attribution (`Lane` / `LaneDibello`).",
            "- **`[ATTORNEY REVIEW NOTE 1 -- FULL LICENSE TEXT BUNDLING]`:** Confirm that",
            "  official binary release archives bundle the full verbatim license texts for",
            "  `MPL-2.0`, `Apache-2.0`, `MIT`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`,",
            "  `Zlib`, `CC0-1.0`, `0BSD`, and `Unicode-3.0`, plus any upstream `NOTICE`",
            "  files shipped inside Apache-2.0 crates (such as `cpal` and `winit`).",
            "- **`[ATTORNEY REVIEW NOTE 2 -- INTERACTIVE NOTICE PLACEMENT]`:** Confirm",
            "  that official prebuilt `redemption.exe` releases surface this notice file",
            "  in the distribution root (`THIRD_PARTY_NOTICES.txt`) and reference it in",
            "  the application About/Legal screen and `--version`/`--license` CLI output.",
            "",
        ]
    )

    return sanitize_ascii("\n".join(lines))


def check_encoding_hygiene(
    repo: Path,
    public_engine_dir: Path | None,
    extra_manifest_paths: list[Path],
    extra_notice_paths: list[Path],
) -> list[dict[str, Any]]:
    """Checks manifests, legal files, notices, and QA scripts for UTF-8 BOMs and non-ASCII leaks."""
    issues: list[dict[str, Any]] = []
    bom_targets: list[Path] = list(extra_manifest_paths) + list(extra_notice_paths)
    ascii_strict_targets: list[Path] = []

    if public_engine_dir is not None:
        ws_ct = public_engine_dir / "Cargo.toml"
        if ws_ct.is_file():
            bom_targets.append(ws_ct)
        for sub_ct in sorted(public_engine_dir.glob("*/Cargo.toml")):
            bom_targets.append(sub_ct)

    for rel in (
        "LICENSE",
        "LICENSE-PR-SCL",
        "LICENSE-PROPRIETARY",
        "LEGAL.md",
        "CONTRIBUTING.md",
        "CREDITS.md",
        "CLA.md",
        "THIRD_PARTY_NOTICES.txt",
        "THIRD_PARTY_NOTICES.md",
    ):
        p = repo / rel
        if p.is_file():
            bom_targets.append(p)

    gate_script = repo / "tools" / "qa" / "audit_tier_boundaries.py"
    if gate_script.is_file():
        bom_targets.append(gate_script)
        ascii_strict_targets.append(gate_script)

    drafts_dir = repo / "docs" / "legal_drafts"
    if drafts_dir.is_dir():
        for p in sorted(drafts_dir.iterdir()):
            if p.is_file():
                bom_targets.append(p)
                ascii_strict_targets.append(p)

    seen_bom: set[Path] = set()
    for p in bom_targets:
        if not p.is_file():
            continue
        rp = p.resolve()
        if rp in seen_bom:
            continue
        seen_bom.add(rp)
        raw = p.read_bytes()
        if raw.startswith(b"\xef\xbb\xbf"):
            issues.append({"file": rel_posix(p, repo), "issue": "UTF8_BOM_PRESENT"})

    for p in ascii_strict_targets:
        raw = p.read_bytes()
        non_ascii_offsets = [i for i, b in enumerate(raw) if b >= 128]
        if non_ascii_offsets:
            issues.append(
                {
                    "file": rel_posix(p, repo),
                    "issue": "NON_ASCII_BYTES",
                    "count": len(non_ascii_offsets),
                    "first_offset": non_ascii_offsets[0],
                }
            )

    return issues


def audit_repo(
    repo: Path,
    mode: str = "pre-split",
    tier2_root: Path | None = None,
    tier3_root: Path | None = None,
) -> dict[str, Any]:
    """Runs the full Wave 7.5 3-Tier boundary audit and returns a JSON-serializable report."""
    repo = repo.resolve()

    # Locate public Tier 1 engine workspace (either <repo>/engine or umbrella <repo>/core/engine)
    public_engine_dir: Path | None = None
    public_repo_root: Path | None = None
    if (repo / "engine" / "Cargo.toml").is_file():
        public_engine_dir = (repo / "engine").resolve()
        public_repo_root = repo
    elif (repo / "core" / "engine" / "Cargo.toml").is_file():
        public_engine_dir = (repo / "core" / "engine").resolve()
        public_repo_root = (repo / "core").resolve()

    blockers: dict[str, list[dict[str, Any]]] = {
        "structural_errors": [],
        "public_pr_crate_refs": [],
        "public_proprietary_license_refs": [],
        "tier2_tsl_deps": [],
        "tier2_tsl_imports": [],
        "tier2_tier3_coupling": [],
        "tier2_pr_global_keys": [],
        "tier2_kotor_literals": [],
        "tier3_tier2_source_leaks": [],
        "license_file_violations": [],
        "spdx_header_violations": [],
        "third_party_attribution_violations": [],
        "tier1_dev_dep_cycles": [],
        "encoding_violations": [],
    }
    advisories: dict[str, list[dict[str, Any]]] = {
        "tier2_pre_split_leaks": [],
        "spdx_pre_split_missing": [],
        "tier1_dev_dep_cycles_pre_split": [],
        "sole_author_notes": [],
    }

    # ------------------------------------------------------------------
    # 1. Discover crates across Tier 1, Tier 2, Tier 3, and Composition Root
    # ------------------------------------------------------------------
    tier1_manifests: list[tuple[str, Path, dict[str, Any]]] = []
    tier2_manifests: list[tuple[str, Path, dict[str, Any]]] = []
    tier3_manifests: list[tuple[str, Path, dict[str, Any]]] = []
    comp_root_manifests: list[tuple[str, Path, dict[str, Any]]] = []
    seen_manifests: set[Path] = set()
    ws_license_file_rel: str | None = None

    if public_engine_dir is not None:
        ws_ct = (public_engine_dir / "Cargo.toml").resolve()
        seen_manifests.add(ws_ct)
        ws_raw_text = ws_ct.read_text(encoding="utf-8", errors="replace")
        ws_data, ws_err, _ = read_toml_file(ws_ct)

        if ws_err or ws_data is None:
            blockers["structural_errors"].append({"file": rel_posix(ws_ct, repo), "error": ws_err or "empty"})
        else:
            ws_pkg = ws_data.get("workspace", {}).get("package", {})
            if isinstance(ws_pkg, dict) and isinstance(ws_pkg.get("license-file"), str):
                ws_license_file_rel = ws_pkg["license-file"]

            # Public engine/Cargo.toml must NEVER reference LICENSE-PROPRIETARY
            if PROPRIETARY_LICENSE_TOKEN_RE.search(ws_raw_text):
                blockers["public_proprietary_license_refs"].append(
                    {
                        "file": rel_posix(ws_ct, repo),
                        "detail": "Public engine/Cargo.toml references LICENSE-PROPRIETARY",
                    }
                )

            # Public repo root & engine/ must NEVER contain active LICENSE-PROPRIETARY files
            if public_repo_root is not None:
                for bad_name in ("LICENSE-PROPRIETARY", "LICENSE-PROPRIETARY.txt"):
                    bad_p = public_repo_root / bad_name
                    if bad_p.is_file():
                        blockers["public_proprietary_license_refs"].append(
                            {
                                "file": rel_posix(bad_p, repo),
                                "detail": "Active LICENSE-PROPRIETARY file present at public Tier 1 repository root",
                            }
                        )
                for p in public_engine_dir.rglob("*"):
                    if p.is_file() and PROPRIETARY_LICENSE_TOKEN_RE.search(p.name):
                        blockers["public_proprietary_license_refs"].append(
                            {
                                "file": rel_posix(p, repo),
                                "detail": "Proprietary license file present inside public engine/",
                            }
                        )

            # Public workspace must NEVER reference any pr-* crate, redemption-lobby, or redemption-official
            for sec_label, dep_name in extract_manifest_dep_names(ws_data):
                if is_public_forbidden_crate_ref(dep_name):
                    blockers["public_pr_crate_refs"].append(
                        {
                            "file": rel_posix(ws_ct, repo),
                            "section": sec_label,
                            "crate": dep_name,
                        }
                    )

            members = ws_data.get("workspace", {}).get("members", [])
            if not isinstance(members, list) or not members:
                blockers["structural_errors"].append(
                    {"file": rel_posix(ws_ct, repo), "error": "workspace.members is empty or missing"}
                )
            else:
                for member in members:
                    member_str = str(member)
                    m_base = Path(member_str).name
                    if is_public_forbidden_crate_ref(m_base) or is_public_forbidden_crate_ref(member_str):
                        blockers["public_pr_crate_refs"].append(
                            {
                                "file": rel_posix(ws_ct, repo),
                                "section": "workspace.members",
                                "crate": member_str,
                            }
                        )
                    m_ct = (public_engine_dir / member_str / "Cargo.toml").resolve()
                    if not m_ct.is_file():
                        blockers["structural_errors"].append(
                            {
                                "file": rel_posix(ws_ct, repo),
                                "error": f"workspace member manifest missing: {member_str}/Cargo.toml",
                            }
                        )
                        continue
                    seen_manifests.add(m_ct)
                    m_raw_text = m_ct.read_text(encoding="utf-8", errors="replace")
                    m_data, m_err, _ = read_toml_file(m_ct)
                    if m_err or m_data is None:
                        blockers["structural_errors"].append(
                            {"file": rel_posix(m_ct, repo), "error": m_err or "empty"}
                        )
                        continue
                    pkg_name = str(m_data.get("package", {}).get("name", m_base))
                    if is_public_forbidden_crate_ref(pkg_name):
                        blockers["public_pr_crate_refs"].append(
                            {
                                "file": rel_posix(m_ct, repo),
                                "section": "package.name",
                                "crate": pkg_name,
                            }
                        )
                    if mode == "post-split" and pkg_name == "tsl-lobby":
                        blockers["public_pr_crate_refs"].append(
                            {
                                "file": rel_posix(m_ct, repo),
                                "section": "workspace.members",
                                "crate": pkg_name,
                                "detail": "tsl-lobby moves to private Tier 2 pr-coop-net in Wave 7.5 Stage 3",
                            }
                        )
                    if PROPRIETARY_LICENSE_TOKEN_RE.search(m_raw_text):
                        blockers["public_proprietary_license_refs"].append(
                            {
                                "file": rel_posix(m_ct, repo),
                                "detail": f"Public Tier 1 crate {pkg_name} references LICENSE-PROPRIETARY",
                            }
                        )
                    for sec_label, dep_name in extract_manifest_dep_names(m_data):
                        if is_public_forbidden_crate_ref(dep_name):
                            blockers["public_pr_crate_refs"].append(
                                {
                                    "file": rel_posix(m_ct, repo),
                                    "section": sec_label,
                                    "crate": dep_name,
                                }
                            )
                        if pkg_name == "tsl-minigame" and dep_name == "tsl-render":
                            rec = {
                                "file": rel_posix(m_ct, repo),
                                "crate": pkg_name,
                                "section": sec_label,
                                "dependency": dep_name,
                            }
                            if mode == "post-split":
                                blockers["tier1_dev_dep_cycles"].append(rec)
                            else:
                                advisories["tier1_dev_dep_cycles_pre_split"].append(rec)
                    tier1_manifests.append((pkg_name, m_ct, m_data))

    # Discover Tier 2 (private foundation), Tier 3 (open modded experience), & composition root
    extra_roots: list[tuple[Path, str | None]] = []
    if tier2_root is not None:
        extra_roots.append((tier2_root.resolve(), "tier2"))
    if tier3_root is not None:
        extra_roots.append((tier3_root.resolve(), "tier3"))
    for default_sub, hint in (
        ("foundation", "tier2"),
        ("enhancements", "tier3"),
        ("modded", "tier3"),
        ("crates", None),
        ("app", None),
    ):
        cand = repo / default_sub
        if cand.is_dir():
            extra_roots.append((cand.resolve(), hint))
    for child in sorted(repo.iterdir()):
        if child.is_dir() and is_public_forbidden_crate_ref(child.name):
            extra_roots.append((child.resolve(), None))

    for ct, origin_hint in discover_extra_crates(extra_roots, seen_manifests):
        cdata, cerr, _ = read_toml_file(ct)
        if cerr or cdata is None:
            blockers["structural_errors"].append({"file": rel_posix(ct, repo), "error": cerr or "empty"})
            continue
        pkg = cdata.get("package")
        if not isinstance(pkg, dict) or not isinstance(pkg.get("name"), str):
            continue  # virtual workspace Cargo.toml
        pkg_name = pkg["name"]
        tier = classify_crate_tier(pkg_name, ct, public_engine_dir, origin_hint=origin_hint)
        if origin_hint == "tier2" and tier == "tier3":
            blockers["tier2_tier3_coupling"].append(
                {
                    "crate": pkg_name,
                    "file": rel_posix(ct, repo),
                    "detail": "Tier 3 crate placed inside private Tier 2 foundation root",
                }
            )
        if origin_hint == "tier3" and tier == "tier2":
            blockers["tier3_tier2_source_leaks"].append(
                {
                    "crate": pkg_name,
                    "file": rel_posix(ct, repo),
                    "issue": "Private Tier 2 crate placed inside open Tier 3 root",
                }
            )
        if tier == "tier2":
            tier2_manifests.append((pkg_name, ct, cdata))
        elif tier == "tier3":
            tier3_manifests.append((pkg_name, ct, cdata))
        elif tier == "composition_root":
            comp_root_manifests.append((pkg_name, ct, cdata))
        elif tier == "tier1":
            blockers["structural_errors"].append(
                {
                    "crate": pkg_name,
                    "file": rel_posix(ct, repo),
                    "error": f"Tier 1 crate '{pkg_name}' discovered outside public engine/ workspace",
                }
            )
        else:
            blockers["structural_errors"].append(
                {
                    "crate": pkg_name,
                    "file": rel_posix(ct, repo),
                    "error": f"Unclassified crate '{pkg_name}' outside public engine/ cannot be silently skipped",
                }
            )

    if not tier1_manifests and not tier2_manifests and not tier3_manifests and not comp_root_manifests:
        blockers["structural_errors"].append(
            {
                "file": str(repo),
                "error": "No Tier 1 (engine/Cargo.toml), Tier 2 (pr-*), or Tier 3 (pr-redemption-*) crates found",
            }
        )

    # ------------------------------------------------------------------
    # 2. Tier 2 (Private Reusable Cross-Project Foundation) Purity Audit
    # ------------------------------------------------------------------
    tier2_pre_split_summary: dict[str, dict[str, int]] = {}

    if mode == "pre-split" and public_engine_dir is not None:
        for target_crate, rel_paths in PRE_SPLIT_TIER2_CANDIDATES.items():
            tsl_cnt = 0
            pr_cnt = 0
            lit_cnt = 0
            files_cnt = 0
            for rp in rel_paths:
                p = repo / rp
                rs_files = sorted(p.rglob("*.rs")) if p.is_dir() else ([p] if p.is_file() else [])
                for f in rs_files:
                    files_cnt += 1
                    ignore_self = {"tsl_lobby"} if target_crate == "pr-coop-net" and "lobby" in str(f) else set()
                    res = scan_rust_file_for_tier2_leaks(f, repo, ignore_tsl_idents=ignore_self)
                    tsl_cnt += len(res["tsl_imports"])
                    pr_cnt += len(res["pr_keys"])
                    lit_cnt += len(res["kotor_literals"])
            tier2_pre_split_summary[target_crate] = {
                "files": files_cnt,
                "tsl_imports": tsl_cnt,
                "pr_global_keys": pr_cnt,
                "kotor_literals": lit_cnt,
            }
            if tsl_cnt or pr_cnt or lit_cnt:
                advisories["tier2_pre_split_leaks"].append(
                    {
                        "target_tier2_crate": target_crate,
                        "files": files_cnt,
                        "tsl_imports": tsl_cnt,
                        "pr_global_keys": pr_cnt,
                        "kotor_literals": lit_cnt,
                    }
                )

        # Regression guard on pre-split files/dirs already certified 0-leak
        for guard_rel in PRE_SPLIT_ZERO_LEAK_GUARD_FILES:
            gp = repo / guard_rel
            guard_files = sorted(gp.rglob("*.rs")) if gp.is_dir() else ([gp] if gp.is_file() else [])
            for gf in guard_files:
                gres = scan_rust_file_for_tier2_leaks(gf, repo)
                for item in gres["tsl_imports"]:
                    blockers["tier2_tsl_imports"].append(item)
                for item in gres["tier3_imports"]:
                    blockers["tier2_tier3_coupling"].append(item)
                for item in gres["pr_keys"]:
                    blockers["tier2_pr_global_keys"].append(item)
                for item in gres["kotor_literals"]:
                    blockers["tier2_kotor_literals"].append(item)

    # Strictly audit every extracted Tier 2 private reusable foundation crate
    for pkg_name, ct, cdata in tier2_manifests:
        crate_dir = ct.parent
        for sec_label, dep_name in extract_manifest_dep_names(cdata):
            if dep_name.startswith("tsl-"):
                blockers["tier2_tsl_deps"].append(
                    {
                        "crate": pkg_name,
                        "file": rel_posix(ct, repo),
                        "section": sec_label,
                        "dependency": dep_name,
                    }
                )
            elif TIER3_CRATE_NAME_RE.match(dep_name) or dep_name == COMPOSITION_ROOT_CRATE_NAME:
                blockers["tier2_tier3_coupling"].append(
                    {
                        "crate": pkg_name,
                        "file": rel_posix(ct, repo),
                        "section": sec_label,
                        "dependency": dep_name,
                        "detail": "Private Tier 2 foundation crate MUST NOT depend on Tier 3 KOTOR II content",
                    }
                )
        for rs_file in sorted(crate_dir.rglob("*.rs")):
            if "target" in rs_file.parts:
                continue
            res = scan_rust_file_for_tier2_leaks(rs_file, repo)
            for item in res["tsl_imports"]:
                item["crate"] = pkg_name
                blockers["tier2_tsl_imports"].append(item)
            for item in res["tier3_imports"]:
                item["crate"] = pkg_name
                blockers["tier2_tier3_coupling"].append(item)
            for item in res["pr_keys"]:
                item["crate"] = pkg_name
                blockers["tier2_pr_global_keys"].append(item)
            for item in res["kotor_literals"]:
                item["crate"] = pkg_name
                blockers["tier2_kotor_literals"].append(item)

    # ------------------------------------------------------------------
    # 3. Tier 3 (Openly Releasable KOTOR II Modded Experience) Purity Audit
    #    May depend on Tier 1 + neutral interfaces; MUST NOT vendor/leak
    #    private Tier 2 proprietary source into open Tier 3 trees!
    # ------------------------------------------------------------------
    for pkg_name, ct, cdata in tier3_manifests:
        crate_dir = ct.parent
        raw_toml = ct.read_text(encoding="utf-8", errors="replace")
        if PROPRIETARY_LICENSE_TOKEN_RE.search(raw_toml):
            blockers["tier3_tier2_source_leaks"].append(
                {
                    "crate": pkg_name,
                    "file": rel_posix(ct, repo),
                    "issue": "Open Tier 3 crate references LICENSE-PROPRIETARY (belongs strictly to private Tier 2)",
                }
            )
        for sec_label, dep_name in extract_manifest_dep_names(cdata):
            if is_tier2_crate_name(dep_name):
                blockers["tier3_tier2_source_leaks"].append(
                    {
                        "crate": pkg_name,
                        "file": rel_posix(ct, repo),
                        "section": sec_label,
                        "dependency": dep_name,
                        "issue": "Open Tier 3 crate must depend on Tier 1 / neutral interfaces, not direct private Tier 2 crate",
                    }
                )
        # Check for vendored Tier 2 directories or LICENSE-PROPRIETARY files inside Tier 3 tree
        for p in sorted(crate_dir.rglob("*")):
            if "target" in p.parts:
                continue
            if p.is_file() and PROPRIETARY_LICENSE_TOKEN_RE.search(p.name):
                blockers["tier3_tier2_source_leaks"].append(
                    {
                        "crate": pkg_name,
                        "file": rel_posix(p, repo),
                        "issue": "Proprietary Tier 2 license file leaked inside open Tier 3 tree",
                    }
                )
            if p.is_dir() and is_tier2_crate_name(p.name):
                blockers["tier3_tier2_source_leaks"].append(
                    {
                        "crate": pkg_name,
                        "file": rel_posix(p, repo),
                        "issue": f"Vendored private Tier 2 directory '{p.name}' found inside open Tier 3 tree",
                    }
                )
            if p.is_file() and p.suffix == ".rs":
                rs_txt = p.read_text(encoding="utf-8", errors="replace")
                if SPDX_PROPRIETARY in "\n".join(rs_txt.splitlines()[:10]):
                    blockers["tier3_tier2_source_leaks"].append(
                        {
                            "crate": pkg_name,
                            "file": rel_posix(p, repo),
                            "issue": "Private Tier 2 proprietary SPDX source leaked into open Tier 3 tree",
                        }
                    )
                no_c = strip_rust_comments_preserve_lines(rs_txt)
                code_only, _ = split_rust_code_and_strings(no_c)
                for line_no, line in enumerate(code_only.splitlines(), start=1):
                    reported_on_line: set[str] = set()
                    for m in TIER2_IDENT_RE.finditer(line):
                        ident = m.group(0)
                        if ident not in reported_on_line:
                            reported_on_line.add(ident)
                            blockers["tier3_tier2_source_leaks"].append(
                                {
                                    "crate": pkg_name,
                                    "file": rel_posix(p, repo),
                                    "line": line_no,
                                    "ident": ident,
                                    "issue": "Direct private Tier 2 crate import inside open Tier 3 crate",
                                }
                            )
                    for m in TIER3_FORBIDDEN_PR_IMPORT_RE.finditer(line):
                        ident = m.group(1) or m.group(2)
                        if ident and not ident.startswith("pr_redemption_") and ident not in reported_on_line:
                            reported_on_line.add(ident)
                            blockers["tier3_tier2_source_leaks"].append(
                                {
                                    "crate": pkg_name,
                                    "file": rel_posix(p, repo),
                                    "line": line_no,
                                    "ident": ident,
                                    "issue": "Direct private pr_* crate import/path inside open Tier 3 crate",
                                }
                            )

    # ------------------------------------------------------------------
    # 4. Per-Crate Tier-Matching license-file & SPDX Header Hygiene
    # ------------------------------------------------------------------
    spdx_stats = {"total_rs": 0, "open_ok": 0, "prop_ok": 0, "missing_or_wrong": 0}

    def verify_license_text(lic_path: Path, is_proprietary_tier: bool, tier_label: str, crate_name: str, manifest_rel: str) -> None:
        if not lic_path.is_file():
            blockers["license_file_violations"].append(
                {
                    "crate": crate_name,
                    "tier": tier_label,
                    "file": manifest_rel,
                    "issue": f"Resolved license-file does not exist: {lic_path}",
                }
            )
            return
        lic_txt = lic_path.read_text(encoding="utf-8", errors="replace")
        if not is_proprietary_tier:
            if PROPRIETARY_LICENSE_TOKEN_RE.search(lic_path.name):
                blockers["license_file_violations"].append(
                    {
                        "crate": crate_name,
                        "tier": tier_label,
                        "file": manifest_rel,
                        "issue": f"Open {tier_label} crate points to proprietary license: {lic_path.name}",
                    }
                )
            if "PR-SCL v1.0" not in lic_txt or "Excluded Entity" not in lic_txt or "Regulatory Capture" not in lic_txt:
                blockers["license_file_violations"].append(
                    {
                        "crate": crate_name,
                        "tier": tier_label,
                        "file": manifest_rel,
                        "issue": f"Open {tier_label} license file missing PR-SCL v1.0 Section 1 anti-regulatory-capture text",
                    }
                )
        else:
            low_lic = lic_txt.lower()
            if not PROPRIETARY_LICENSE_TOKEN_RE.search(lic_path.name):
                blockers["license_file_violations"].append(
                    {
                        "crate": crate_name,
                        "tier": tier_label,
                        "file": manifest_rel,
                        "issue": f"Private {tier_label} crate must point to LICENSE-PROPRIETARY, got {lic_path.name}",
                    }
                )
            if "all rights reserved" not in low_lic:
                blockers["license_file_violations"].append(
                    {
                        "crate": crate_name,
                        "tier": tier_label,
                        "file": manifest_rel,
                        "issue": f"Private {tier_label} license file missing 'All Rights Reserved'",
                    }
                )
            if "excluded entity" not in low_lic or "regulatory capture" not in low_lic:
                blockers["license_file_violations"].append(
                    {
                        "crate": crate_name,
                        "tier": tier_label,
                        "file": manifest_rel,
                        "issue": (
                            f"Private {tier_label} license file missing mandatory Section 3 "
                            "Anti-Regulatory-Capture / Excluded Entity reservation"
                        ),
                    }
                )
            if "PR-SCL v1.0" in lic_txt and "PROJECT REDEMPTION STRONG-COPYLEFT LICENSE" in lic_txt:
                blockers["license_file_violations"].append(
                    {
                        "crate": crate_name,
                        "tier": tier_label,
                        "file": manifest_rel,
                        "issue": f"Private {tier_label} license file contains copyleft PR-SCL text instead of proprietary terms",
                    }
                )

    def check_spdx_for_crate(crate_name: str, crate_dir: Path, tier_label: str, is_proprietary_tier: bool) -> None:
        expected_spdx = SPDX_PROPRIETARY if is_proprietary_tier else SPDX_TIER1_OPEN
        forbidden_spdx = SPDX_TIER1_OPEN if is_proprietary_tier else SPDX_PROPRIETARY
        for rs_file in sorted(crate_dir.rglob("*.rs")):
            if "target" in rs_file.parts:
                continue
            spdx_stats["total_rs"] += 1
            head_lines = rs_file.read_text(encoding="utf-8", errors="replace").splitlines()[:10]
            head_text = "\n".join(head_lines)
            rel_f = rel_posix(rs_file, repo)
            has_expected = expected_spdx in head_text
            has_forbidden = forbidden_spdx in head_text
            if has_expected and not has_forbidden:
                if is_proprietary_tier:
                    spdx_stats["prop_ok"] += 1
                else:
                    spdx_stats["open_ok"] += 1
            else:
                spdx_stats["missing_or_wrong"] += 1
                rec = {
                    "crate": crate_name,
                    "tier": tier_label,
                    "file": rel_f,
                    "issue": "WRONG_TIER_SPDX" if has_forbidden else "MISSING_SPDX_HEADER",
                    "expected": expected_spdx,
                }
                if mode == "post-split" or tier_label in ("tier2", "tier3", "composition_root"):
                    blockers["spdx_header_violations"].append(rec)
                else:
                    advisories["spdx_pre_split_missing"].append(rec)

    # Tier 1 (open PR-SCL v1.0)
    for pkg_name, ct, cdata in tier1_manifests:
        manifest_rel = rel_posix(ct, repo)
        pkg = cdata.get("package", {})
        lf = pkg.get("license-file")
        resolved_lic: Path | None = None
        if isinstance(lf, str) and lf.strip():
            resolved_lic = (ct.parent / lf).resolve()
        elif isinstance(lf, dict) and lf.get("workspace") is True:
            if ws_license_file_rel and public_engine_dir is not None:
                resolved_lic = (public_engine_dir / ws_license_file_rel).resolve()
            else:
                blockers["license_file_violations"].append(
                    {
                        "crate": pkg_name,
                        "tier": "tier1",
                        "file": manifest_rel,
                        "issue": "license-file.workspace = true but [workspace.package].license-file is missing",
                    }
                )
        else:
            blockers["license_file_violations"].append(
                {
                    "crate": pkg_name,
                    "tier": "tier1",
                    "file": manifest_rel,
                    "issue": "Missing package.license-file declaration",
                }
            )
        if resolved_lic is not None:
            verify_license_text(resolved_lic, False, "tier1", pkg_name, manifest_rel)
        check_spdx_for_crate(pkg_name, ct.parent, "tier1", False)

    # Tier 3 (openly releasable KOTOR II modded experience -- open license, never LICENSE-PROPRIETARY)
    for pkg_name, ct, cdata in tier3_manifests:
        manifest_rel = rel_posix(ct, repo)
        pkg = cdata.get("package", {})
        lf = pkg.get("license-file")
        if isinstance(lf, str) and lf.strip():
            resolved_lic = (ct.parent / lf).resolve()
            verify_license_text(resolved_lic, False, "tier3", pkg_name, manifest_rel)
        else:
            blockers["license_file_violations"].append(
                {
                    "crate": pkg_name,
                    "tier": "tier3",
                    "file": manifest_rel,
                    "issue": "Open Tier 3 crate must declare explicit open license-file (e.g., '../LICENSE')",
                }
            )
        check_spdx_for_crate(pkg_name, ct.parent, "tier3", False)

    # Tier 2 (private reusable foundation) & Private Composition Root (redemption-official)
    for tier_label, manifest_list in (("tier2", tier2_manifests), ("composition_root", comp_root_manifests)):
        for pkg_name, ct, cdata in manifest_list:
            manifest_rel = rel_posix(ct, repo)
            pkg = cdata.get("package", {})
            lf = pkg.get("license-file")
            if isinstance(lf, dict) and lf.get("workspace") is True:
                blockers["license_file_violations"].append(
                    {
                        "crate": pkg_name,
                        "tier": tier_label,
                        "file": manifest_rel,
                        "issue": f"{tier_label} crate must declare explicit license-file = '.../LICENSE-PROPRIETARY', never license-file.workspace = true",
                    }
                )
            elif isinstance(lf, str) and lf.strip():
                resolved_lic = (ct.parent / lf).resolve()
                verify_license_text(resolved_lic, True, tier_label, pkg_name, manifest_rel)
            else:
                blockers["license_file_violations"].append(
                    {
                        "crate": pkg_name,
                        "tier": tier_label,
                        "file": manifest_rel,
                        "issue": f"Missing explicit package.license-file in private {tier_label} crate",
                    }
                )
            if mode == "post-split" and pkg.get("publish") is not False:
                blockers["license_file_violations"].append(
                    {
                        "crate": pkg_name,
                        "tier": tier_label,
                        "file": manifest_rel,
                        "issue": f"Private {tier_label} crate must set publish = false",
                    }
                )
            check_spdx_for_crate(pkg_name, ct.parent, tier_label, True)

    # ------------------------------------------------------------------
    # 5. MPL-2.0 symphonia & Third-Party Attribution Check
    # ------------------------------------------------------------------
    symphonia_crates: list[tuple[str, str]] = []
    if public_engine_dir is not None:
        lock_p = public_engine_dir / "Cargo.lock"
        if lock_p.is_file():
            _, ext_pkgs, _ = parse_cargo_lock(lock_p)
            for p in ext_pkgs:
                nm = str(p.get("name", ""))
                if nm.startswith("symphonia"):
                    symphonia_crates.append((nm, str(p.get("version", ""))))
        else:
            for _, _, cdata in tier1_manifests:
                for _, dep_name in extract_manifest_dep_names(cdata):
                    if dep_name.startswith("symphonia"):
                        symphonia_crates.append((dep_name, "declared"))

    symphonia_crates = sorted(set(symphonia_crates))
    attribution_summary: dict[str, Any] = {
        "symphonia_crates_detected": [f"{n} {v}" for n, v in symphonia_crates],
        "active_notices_file": None,
        "draft_notices_file": None,
    }
    discovered_notice_paths: list[Path] = []

    if symphonia_crates and public_repo_root is not None:
        active_candidates = [
            public_repo_root / "THIRD_PARTY_NOTICES.txt",
            public_repo_root / "THIRD_PARTY_NOTICES.md",
            repo / "THIRD_PARTY_NOTICES.txt",
            repo / "THIRD_PARTY_NOTICES.md",
        ]
        draft_candidates = [
            public_repo_root / "docs" / "legal_drafts" / "THIRD_PARTY_NOTICES_DRAFT.md",
            repo / "docs" / "legal_drafts" / "THIRD_PARTY_NOTICES_DRAFT.md",
        ]
        active_notice = next((p for p in active_candidates if p.is_file()), None)
        draft_notice = next((p for p in draft_candidates if p.is_file()), None)
        attribution_summary["active_notices_file"] = rel_posix(active_notice, repo) if active_notice else None
        attribution_summary["draft_notices_file"] = rel_posix(draft_notice, repo) if draft_notice else None
        if active_notice is not None:
            discovered_notice_paths.append(active_notice)
        if draft_notice is not None:
            discovered_notice_paths.append(draft_notice)

        def validate_notice_content(notice_path: Path) -> None:
            txt = notice_path.read_text(encoding="utf-8", errors="replace")
            low = txt.lower()
            rel_n = rel_posix(notice_path, repo)
            if "mpl-2.0" not in low:
                blockers["third_party_attribution_violations"].append(
                    {"file": rel_n, "issue": "Missing MPL-2.0 license notice"}
                )
            if "3.3" not in txt or "larger work" not in low:
                blockers["third_party_attribution_violations"].append(
                    {"file": rel_n, "issue": "Missing MPL-2.0 Section 3.3 Larger Work notice"}
                )
            has_source_avail = (
                "github.com/pdeljanov/symphonia" in low
                or ("source" in low and ("available" in low or "availability" in low or "crates.io" in low))
            )
            if not has_source_avail:
                blockers["third_party_attribution_violations"].append(
                    {"file": rel_n, "issue": "Missing MPL-2.0 symphonia source-availability notice"}
                )
            for sym_name, _ in symphonia_crates:
                if sym_name.lower() not in low:
                    blockers["third_party_attribution_violations"].append(
                        {"file": rel_n, "issue": f"Locked MPL-2.0 crate '{sym_name}' missing from notices"}
                    )

        root_lic = next(
            (p for p in (public_repo_root / "LICENSE", public_repo_root / "LICENSE-PR-SCL") if p.is_file()),
            None,
        )
        if root_lic is not None:
            rtxt = root_lic.read_text(encoding="utf-8", errors="replace").lower()
            if "mpl-2.0" not in rtxt or "symphonia" not in rtxt:
                blockers["third_party_attribution_violations"].append(
                    {
                        "file": rel_posix(root_lic, repo),
                        "issue": "Root PR-SCL license missing Section 8 MPL-2.0 symphonia carve-out",
                    }
                )

        if mode == "post-split":
            if active_notice is None:
                blockers["third_party_attribution_violations"].append(
                    {
                        "file": "THIRD_PARTY_NOTICES.txt",
                        "issue": "Missing active THIRD_PARTY_NOTICES.{txt,md} for MPL-2.0 symphonia crates",
                    }
                )
            else:
                validate_notice_content(active_notice)
        else:
            credits_p = public_repo_root / "CREDITS.md"
            if credits_p.is_file():
                ctxt = credits_p.read_text(encoding="utf-8", errors="replace").lower()
                if "mpl-2.0" not in ctxt or "symphonia" not in ctxt:
                    blockers["third_party_attribution_violations"].append(
                        {
                            "file": rel_posix(credits_p, repo),
                            "issue": "CREDITS.md missing MPL-2.0 symphonia attribution",
                        }
                    )
            if active_notice is not None:
                validate_notice_content(active_notice)
            elif draft_notice is not None:
                validate_notice_content(draft_notice)

    # ------------------------------------------------------------------
    # 6. Sole-Author Git Snapshot & Encoding Hygiene
    # ------------------------------------------------------------------
    sole_author = check_git_sole_author(repo)
    if sole_author["git_available"] and not sole_author["sole_author_verified"]:
        advisories["sole_author_notes"].append(
            {
                "note": "Non-sole-author commits detected on HEAD; verify signed CLA coverage before split",
                "non_sole_authors": sole_author["non_sole_authors"],
            }
        )

    extra_manifest_paths = [
        ct for _, ct, _ in (tier2_manifests + tier3_manifests + comp_root_manifests)
    ]
    blockers["encoding_violations"].extend(
        check_encoding_hygiene(repo, public_engine_dir, extra_manifest_paths, discovered_notice_paths)
    )

    blocker_counts = {k: len(v) for k, v in blockers.items()}
    total_blockers = sum(blocker_counts.values())

    return {
        "repo": str(repo),
        "mode": mode,
        "tier1_crates_audited": len(tier1_manifests),
        "tier2_crates_audited": len(tier2_manifests),
        "tier3_crates_audited": len(tier3_manifests),
        "composition_root_crates_audited": len(comp_root_manifests),
        "total_blockers": total_blockers,
        "blocker_counts": blocker_counts,
        "blockers": blockers,
        "advisories": advisories,
        "tier2_pre_split_summary": tier2_pre_split_summary,
        "spdx_stats": spdx_stats,
        "third_party_attribution": attribution_summary,
        "sole_author_snapshot": sole_author,
    }


def _write_text(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(text.encode("utf-8"))


def _build_synthetic_post_split_repo(root: Path) -> None:
    """Creates a clean, passing synthetic post-split 3-tier + composition-root repo."""
    pr_scl_text = (
        "PROJECT REDEMPTION STRONG-COPYLEFT LICENSE (PR-SCL v1.0)\n"
        "1. CORE EXCLUSION -- PROHIBITION ON REGULATORY CAPTURE\n"
        "No Excluded Entity or Excluded System receives any license for Regulatory Capture.\n"
        "8.2 Larger Work Compatibility (MPL-2.0 Sec. 3.3): symphonia crates remain under MPL-2.0.\n"
    )
    prop_text = (
        "PROJECT REDEMPTION PROPRIETARY FOUNDATION LICENSE\n"
        "Copyright (c) 2026-2027 Jack Thomas Mann, Jr. All Rights Reserved.\n"
        "3. ABSOLUTE ANTI-REGULATORY-CAPTURE EXCLUSION:\n"
        "No Excluded Entity or Excluded System engaging in Regulatory Capture receives any right or access.\n"
    )
    _write_text(root / "LICENSE", pr_scl_text)
    _write_text(root / "foundation" / "LICENSE-PROPRIETARY", prop_text)
    _write_text(root / "enhancements" / "LICENSE", pr_scl_text)
    _write_text(root / "app" / "LICENSE-PROPRIETARY", prop_text)

    _write_text(
        root / "engine" / "Cargo.toml",
        (
            "[workspace]\n"
            'resolver = "3"\n'
            'members = ["formats", "audio", "minigame", "render"]\n\n'
            "[workspace.package]\n"
            'license-file = "../LICENSE"\n'
        ),
    )

    tier1_crates = {
        "formats": ("tsl-formats", "", "pub fn parse_header() -> u32 { 1 }\n"),
        "audio": (
            "tsl-audio",
            'symphonia = "0.5.5"\n',
            "pub fn decode_frame() -> usize { 0 }\n",
        ),
        "minigame": ("tsl-minigame", "", "pub fn swoop_tick() -> f32 { 0.0 }\n"),
        "render": (
            "tsl-render",
            'tsl-formats = { path = "../formats" }\ntsl-audio = { path = "../audio" }\n',
            "pub fn present_frame() {}\n",
        ),
    }
    for sub, (pkg, deps, code) in tier1_crates.items():
        _write_text(
            root / "engine" / sub / "Cargo.toml",
            (
                "[package]\n"
                f'name = "{pkg}"\n'
                'version = "0.1.0"\n'
                'edition = "2024"\n'
                "license-file.workspace = true\n\n"
                "[dependencies]\n"
                f"{deps}"
            ),
        )
        _write_text(
            root / "engine" / sub / "src" / "lib.rs",
            (
                "// Copyright (c) 2026-2027 Project Redemption Contributors\n"
                f"// {SPDX_TIER1_OPEN}\n\n"
                f"{code}"
            ),
        )

    _write_text(
        root / "engine" / "Cargo.lock",
        (
            "version = 4\n\n"
            "[[package]]\n"
            'name = "tsl-audio"\n'
            'version = "0.1.0"\n'
            'dependencies = ["symphonia"]\n\n'
            "[[package]]\n"
            'name = "symphonia"\n'
            'version = "0.5.5"\n'
            'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
            'checksum = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"\n\n'
            "[[package]]\n"
            'name = "symphonia-bundle-mp3"\n'
            'version = "0.5.5"\n'
            'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
            'checksum = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"\n'
        ),
    )

    _write_text(
        root / "THIRD_PARTY_NOTICES.txt",
        (
            "THIRD-PARTY NOTICES\n"
            "MPL-2.0 Section 3.3 Larger Work Notice:\n"
            "Unmodified symphonia and symphonia-bundle-mp3 (0.5.5) remain under MPL-2.0.\n"
            "Source code is publicly available at https://github.com/pdeljanov/Symphonia.\n"
        ),
    )

    # Clean Tier 2 private reusable foundation crates
    for t2_name in ("pr-damage-numbers", "pr-hot-reload", "pr-thought-cabinet"):
        _write_text(
            root / "foundation" / t2_name / "Cargo.toml",
            (
                "[package]\n"
                f'name = "{t2_name}"\n'
                'version = "0.1.0"\n'
                'edition = "2024"\n'
                'license-file = "../LICENSE-PROPRIETARY"\n'
                "publish = false\n\n"
                "[dependencies]\n"
            ),
        )
        _write_text(
            root / "foundation" / t2_name / "src" / "lib.rs",
            (
                "// Copyright (c) 2026-2027 Jack Thomas Mann, Jr. All Rights Reserved.\n"
                f"// {SPDX_PROPRIETARY}\n"
                "// Comment: game-agnostic crate never imports tsl_sim, pr_redemption_campaign, or SAVEGAME.sav.\n\n"
                "pub fn tick(dt: f32) -> f32 { dt }\n"
            ),
        )

    # Clean Tier 3 openly releasable KOTOR II modded experience crate (depends on Tier 1 only!)
    _write_text(
        root / "enhancements" / "pr-redemption-campaign" / "Cargo.toml",
        (
            "[package]\n"
            'name = "pr-redemption-campaign"\n'
            'version = "0.1.0"\n'
            'edition = "2024"\n'
            'license-file = "../LICENSE"\n\n'
            "[dependencies]\n"
            'tsl-formats = { path = "../../engine/formats" }\n'
        ),
    )
    _write_text(
        root / "enhancements" / "pr-redemption-campaign" / "src" / "lib.rs",
        (
            "// Copyright (c) 2026-2027 Project Redemption Contributors\n"
            f"// {SPDX_TIER1_OPEN}\n\n"
            'pub const CAMPAIGN_ARC: &str = "undivided";\n'
        ),
    )

    # Optional private official release composition root (bridges Tier 1 + Tier 2 + Tier 3)
    _write_text(
        root / "app" / "redemption-official" / "Cargo.toml",
        (
            "[package]\n"
            'name = "redemption-official"\n'
            'version = "0.1.0"\n'
            'edition = "2024"\n'
            'license-file = "../LICENSE-PROPRIETARY"\n'
            "publish = false\n\n"
            "[dependencies]\n"
            'tsl-render = { path = "../../engine/render" }\n'
            'pr-hot-reload = { path = "../../foundation/pr-hot-reload" }\n'
            'pr-redemption-campaign = { path = "../../enhancements/pr-redemption-campaign" }\n'
        ),
    )
    _write_text(
        root / "app" / "redemption-official" / "src" / "main.rs",
        (
            "// Copyright (c) 2026-2027 Jack Thomas Mann, Jr. All Rights Reserved.\n"
            f"// {SPDX_PROPRIETARY}\n\n"
            "fn main() {}\n"
        ),
    )


def _build_synthetic_pre_split_repo(root: Path) -> None:
    """Creates a realistic synthetic pre-split monorepo mirroring main @ 10bce7a."""
    _build_synthetic_post_split_repo(root)
    for d in (root / "foundation", root / "enhancements", root / "app"):
        for p in sorted(d.rglob("*"), reverse=True):
            if p.is_file():
                p.unlink()
            else:
                p.rmdir()
        d.rmdir()
    (root / "THIRD_PARTY_NOTICES.txt").unlink()

    for rs in (root / "engine").rglob("*.rs"):
        lines = [ln for ln in rs.read_text(encoding="utf-8").splitlines() if "SPDX-License-Identifier" not in ln]
        _write_text(rs, "\n".join(lines) + "\n")

    _write_text(
        root / "engine" / "Cargo.toml",
        (
            "[workspace]\n"
            'resolver = "3"\n'
            'members = ["formats", "audio", "lobby", "minigame", "render"]\n\n'
            "[workspace.package]\n"
            'license-file = "../LICENSE"\n'
        ),
    )
    _write_text(
        root / "engine" / "lobby" / "Cargo.toml",
        (
            "[package]\n"
            'name = "tsl-lobby"\n'
            'version = "0.1.0"\n'
            'edition = "2024"\n'
            "license-file.workspace = true\n"
        ),
    )
    _write_text(root / "engine" / "lobby" / "src" / "lib.rs", 'pub const SAMPLE: &str = "Ebon Hawk Co-op";\n')
    _write_text(root / "engine" / "render" / "src" / "gamepad.rs", "pub fn pad_ok() -> bool { true }\n")
    _write_text(
        root / "engine" / "render" / "src" / "hot_reload.rs",
        'pub const KEY: &str = "PR_HOTRELOAD";\npub const FILE: &str = "SAVEGAME.sav";\n',
    )
    _write_text(
        root / "engine" / "minigame" / "Cargo.toml",
        (
            "[package]\n"
            'name = "tsl-minigame"\n'
            'version = "0.1.0"\n'
            'edition = "2024"\n'
            "license-file.workspace = true\n\n"
            "[dev-dependencies]\n"
            'tsl-render = { path = "../render" }\n'
        ),
    )
    _write_text(
        root / "CREDITS.md",
        "# Credits\nUnmodified MPL-2.0 symphonia crates are combined under MPL-2.0 Sec. 3.3.\n",
    )
    _write_text(
        root / "docs" / "legal_drafts" / "THIRD_PARTY_NOTICES_DRAFT.md",
        generate_third_party_notices(root, cargo_home=root / "empty_cargo_home"),
    )


def run_self_test() -> int:
    """Runs deterministic positive PASS and negative FAIL unit tests for every gate check."""
    results: list[tuple[str, bool, str]] = []

    def check(name: str, condition: bool, detail: str = "") -> None:
        results.append((name, condition, detail))

    with tempfile.TemporaryDirectory(prefix="wave75_gate_selftest_") as tmp_str:
        tmp = Path(tmp_str)

        # 01. Positive PASS: clean post-split 3-tier + private composition root
        r1 = tmp / "t01_post_pass"
        _build_synthetic_post_split_repo(r1)
        rep1 = audit_repo(r1, mode="post-split")
        check(
            "01_post_split_clean_pass",
            rep1["total_blockers"] == 0
            and rep1["tier1_crates_audited"] == 4
            and rep1["tier2_crates_audited"] == 3
            and rep1["tier3_crates_audited"] == 1
            and rep1["composition_root_crates_audited"] == 1,
            f"blockers={rep1['total_blockers']} counts={rep1['blocker_counts']}",
        )

        # 02. Negative FAIL: public engine/ references pr-* private crate
        r2 = tmp / "t02_public_pr_crate"
        _build_synthetic_post_split_repo(r2)
        _write_text(
            r2 / "engine" / "render" / "Cargo.toml",
            (r2 / "engine" / "render" / "Cargo.toml").read_text(encoding="utf-8")
            + 'pr-damage-numbers = { path = "../../foundation/pr-damage-numbers" }\n',
        )
        rep2 = audit_repo(r2, mode="post-split")
        check(
            "02_post_split_fail_public_pr_crate",
            rep2["blocker_counts"]["public_pr_crate_refs"] >= 1,
            f"public_pr_crate_refs={rep2['blocker_counts']['public_pr_crate_refs']}",
        )

        # 03. Negative FAIL: public repo references or contains LICENSE-PROPRIETARY
        r3 = tmp / "t03_public_prop_lic"
        _build_synthetic_post_split_repo(r3)
        _write_text(r3 / "LICENSE-PROPRIETARY", "All Rights Reserved.\n")
        _write_text(
            r3 / "engine" / "Cargo.toml",
            (r3 / "engine" / "Cargo.toml").read_text(encoding="utf-8")
            + "# leak: LICENSE-PROPRIETARY\n",
        )
        rep3 = audit_repo(r3, mode="post-split")
        check(
            "03_post_split_fail_public_proprietary_license",
            rep3["blocker_counts"]["public_proprietary_license_refs"] >= 2,
            f"public_proprietary_license_refs={rep3['blocker_counts']['public_proprietary_license_refs']}",
        )

        # 04. Negative FAIL: Tier 2 crate has tsl-* Cargo dep and tsl_* Rust import
        r4 = tmp / "t04_tier2_tsl_leak"
        _build_synthetic_post_split_repo(r4)
        _write_text(
            r4 / "foundation" / "pr-damage-numbers" / "Cargo.toml",
            (r4 / "foundation" / "pr-damage-numbers" / "Cargo.toml").read_text(encoding="utf-8")
            + 'tsl-formats = { path = "../../engine/formats" }\n',
        )
        _write_text(
            r4 / "foundation" / "pr-damage-numbers" / "src" / "lib.rs",
            (r4 / "foundation" / "pr-damage-numbers" / "src" / "lib.rs").read_text(encoding="utf-8")
            + "use tsl_sim::server::Server;\n",
        )
        rep4 = audit_repo(r4, mode="post-split")
        check(
            "04_post_split_fail_tier2_tsl_dep_and_import",
            rep4["blocker_counts"]["tier2_tsl_deps"] == 1
            and rep4["blocker_counts"]["tier2_tsl_imports"] == 1,
            f"tsl_deps={rep4['blocker_counts']['tier2_tsl_deps']} tsl_imports={rep4['blocker_counts']['tier2_tsl_imports']}",
        )

        # 05. Negative FAIL: Tier 2 has PR_* global keys + KOTOR/Star Wars/Odyssey literals
        r5 = tmp / "t05_tier2_kotor_sw_literals"
        _build_synthetic_post_split_repo(r5)
        _write_text(
            r5 / "foundation" / "pr-hot-reload" / "src" / "lib.rs",
            (r5 / "foundation" / "pr-hot-reload" / "src" / "lib.rs").read_text(encoding="utf-8")
            + 'pub const A: &str = "PR_HOTRELOAD";\n'
            + 'pub const B: &str = "s_female02";\n'
            + 'pub const C: &str = "SAVEGAME.sav";\n'
            + 'pub const D: &str = "chitin.key";\n'
            + 'pub const E: &str = "Ebon Hawk";\n'
            + 'pub const F: &str = "lightsaber";\n'
            + 'pub const G: &str = "Peragus";\n'
            + 'pub const H: &str = "Darth Nihilus";\n'
            + 'pub const I: &str = "swkotor2.exe";\n',
        )
        rep5 = audit_repo(r5, mode="post-split")
        check(
            "05_post_split_fail_tier2_pr_keys_kotor_and_star_wars_literals",
            rep5["blocker_counts"]["tier2_pr_global_keys"] == 1
            and rep5["blocker_counts"]["tier2_kotor_literals"] == 9,
            f"pr_keys={rep5['blocker_counts']['tier2_pr_global_keys']} kotor_sw_lits={rep5['blocker_counts']['tier2_kotor_literals']}",
        )

        # 06. Negative FAIL: Tier 2 crate couples to Tier 3 content
        r6 = tmp / "t06_tier2_tier3_coupling"
        _build_synthetic_post_split_repo(r6)
        _write_text(
            r6 / "foundation" / "pr-hot-reload" / "Cargo.toml",
            (r6 / "foundation" / "pr-hot-reload" / "Cargo.toml").read_text(encoding="utf-8")
            + 'pr-redemption-campaign = { path = "../../enhancements/pr-redemption-campaign" }\n',
        )
        _write_text(
            r6 / "foundation" / "pr-hot-reload" / "src" / "lib.rs",
            (r6 / "foundation" / "pr-hot-reload" / "src" / "lib.rs").read_text(encoding="utf-8")
            + "use pr_redemption_campaign::CAMPAIGN_ARC;\n",
        )
        rep6 = audit_repo(r6, mode="post-split")
        check(
            "06_post_split_fail_tier2_tier3_content_coupling",
            rep6["blocker_counts"]["tier2_tier3_coupling"] == 2,
            f"tier2_tier3_coupling={rep6['blocker_counts']['tier2_tier3_coupling']}",
        )

        # 07. Negative FAIL: Open Tier 3 vendors/leaks private Tier 2 proprietary source/deps
        r7 = tmp / "t07_tier3_tier2_leak"
        _build_synthetic_post_split_repo(r7)
        _write_text(
            r7 / "enhancements" / "pr-redemption-campaign" / "Cargo.toml",
            (r7 / "enhancements" / "pr-redemption-campaign" / "Cargo.toml").read_text(encoding="utf-8")
            + 'pr-hot-reload = { path = "../../foundation/pr-hot-reload" }\n',
        )
        _write_text(
            r7 / "enhancements" / "pr-redemption-campaign" / "src" / "leaked.rs",
            (
                f"// {SPDX_PROPRIETARY}\n"
                "use pr_hot_reload::tick;\n"
                "use redemption_lobby::Lobby;\n"
                "use pr_future_engine::Widget;\n"
            ),
        )
        (r7 / "enhancements" / "pr-redemption-campaign" / "pr-damage-numbers").mkdir(parents=True)
        rep7 = audit_repo(r7, mode="post-split")
        check(
            "07_post_split_fail_tier3_tier2_source_leak",
            rep7["blocker_counts"]["tier3_tier2_source_leaks"] >= 6
            and rep7["blocker_counts"]["spdx_header_violations"] >= 1,
            f"tier3_leaks={rep7['blocker_counts']['tier3_tier2_source_leaks']} spdx={rep7['blocker_counts']['spdx_header_violations']}",
        )

        # 08. Negative FAIL: missing license-file (Tier 1) and workspace-inherited license-file (Tier 2)
        r8 = tmp / "t08_license_file_fail"
        _build_synthetic_post_split_repo(r8)
        _write_text(
            r8 / "engine" / "formats" / "Cargo.toml",
            '[package]\nname = "tsl-formats"\nversion = "0.1.0"\nedition = "2024"\n',
        )
        _write_text(
            r8 / "foundation" / "pr-hot-reload" / "Cargo.toml",
            (
                '[package]\nname = "pr-hot-reload"\nversion = "0.1.0"\nedition = "2024"\n'
                "license-file.workspace = true\npublish = false\n"
            ),
        )
        rep8 = audit_repo(r8, mode="post-split")
        check(
            "08_post_split_fail_missing_or_inherited_license_file",
            rep8["blocker_counts"]["license_file_violations"] >= 2,
            f"license_file_violations={rep8['blocker_counts']['license_file_violations']}",
        )

        # 09. Negative FAIL: missing Tier 1 SPDX, mismatched Tier 2 SPDX, mismatched Tier 3 SPDX
        r9 = tmp / "t09_spdx_fail"
        _build_synthetic_post_split_repo(r9)
        _write_text(r9 / "engine" / "formats" / "src" / "lib.rs", "pub fn no_header() {}\n")
        _write_text(
            r9 / "foundation" / "pr-damage-numbers" / "src" / "lib.rs",
            f"// {SPDX_TIER1_OPEN}\npub fn wrong_spdx() {{}}\n",
        )
        _write_text(
            r9 / "enhancements" / "pr-redemption-campaign" / "src" / "lib.rs",
            f"// {SPDX_PROPRIETARY}\npub fn wrong_t3_spdx() {{}}\n",
        )
        rep9 = audit_repo(r9, mode="post-split")
        check(
            "09_post_split_fail_missing_and_mismatched_spdx",
            rep9["blocker_counts"]["spdx_header_violations"] == 3,
            f"spdx_header_violations={rep9['blocker_counts']['spdx_header_violations']}",
        )

        # 10. Negative FAIL: missing active THIRD_PARTY_NOTICES and incomplete MPL-2.0 notice
        r10a = tmp / "t10a_missing_notices"
        _build_synthetic_post_split_repo(r10a)
        (r10a / "THIRD_PARTY_NOTICES.txt").unlink()
        rep10a = audit_repo(r10a, mode="post-split")

        r10b = tmp / "t10b_incomplete_notices"
        _build_synthetic_post_split_repo(r10b)
        _write_text(r10b / "THIRD_PARTY_NOTICES.txt", "symphonia only, no license or sec ref\n")
        rep10b = audit_repo(r10b, mode="post-split")

        check(
            "10_post_split_fail_missing_and_incomplete_mpl_symphonia_notices",
            rep10a["blocker_counts"]["third_party_attribution_violations"] >= 1
            and rep10b["blocker_counts"]["third_party_attribution_violations"] >= 3,
            f"missing={rep10a['blocker_counts']['third_party_attribution_violations']} incomplete={rep10b['blocker_counts']['third_party_attribution_violations']}",
        )

        # 11. Negative FAIL: tsl-minigame -> tsl-render dev-dependency cycle in post-split
        r11 = tmp / "t11_minigame_cycle"
        _build_synthetic_post_split_repo(r11)
        _write_text(
            r11 / "engine" / "minigame" / "Cargo.toml",
            (r11 / "engine" / "minigame" / "Cargo.toml").read_text(encoding="utf-8")
            + '\n[dev-dependencies]\ntsl-render = { path = "../render" }\n',
        )
        rep11 = audit_repo(r11, mode="post-split")
        check(
            "11_post_split_fail_minigame_render_dev_dep_cycle",
            rep11["blocker_counts"]["tier1_dev_dep_cycles"] == 1,
            f"tier1_dev_dep_cycles={rep11['blocker_counts']['tier1_dev_dep_cycles']}",
        )

        # 12. Positive PASS & Negative FAIL: standalone private Tier 2 repo (`pr-engine-foundation`)
        r12 = tmp / "t12_standalone_tier2"
        _write_text(
            r12 / "LICENSE-PROPRIETARY",
            (
                "Copyright (c) 2026-2027 Jack Thomas Mann, Jr. All Rights Reserved.\n"
                "No Excluded Entity engaging in Regulatory Capture receives any right or access.\n"
            ),
        )
        _write_text(
            r12 / "crates" / "pr-hot-reload" / "Cargo.toml",
            (
                '[package]\nname = "pr-hot-reload"\nversion = "0.1.0"\nedition = "2024"\n'
                'license-file = "../../LICENSE-PROPRIETARY"\npublish = false\n'
            ),
        )
        _write_text(
            r12 / "crates" / "pr-hot-reload" / "src" / "lib.rs",
            f"// {SPDX_PROPRIETARY}\npub fn poll() -> bool {{ false }}\n",
        )
        rep12_pass = audit_repo(r12, mode="post-split")
        _write_text(
            r12 / "crates" / "pr-hot-reload" / "src" / "lib.rs",
            f'// {SPDX_PROPRIETARY}\npub const LEAK: &str = "chitin.key";\n',
        )
        rep12_fail = audit_repo(r12, mode="post-split")
        check(
            "12_post_split_standalone_tier2_repo_pass_and_fail",
            rep12_pass["total_blockers"] == 0
            and rep12_pass["tier2_crates_audited"] == 1
            and rep12_fail["blocker_counts"]["tier2_kotor_literals"] == 1,
            f"pass_blockers={rep12_pass['total_blockers']} fail_lits={rep12_fail['blocker_counts']['tier2_kotor_literals']}",
        )

        # 13. Positive PASS: pre-split monorepo with expected Tier 2 candidate leaks & 0 blockers
        r13 = tmp / "t13_pre_split_pass"
        _build_synthetic_pre_split_repo(r13)
        rep13 = audit_repo(r13, mode="pre-split")
        hr_sum = rep13["tier2_pre_split_summary"].get("pr-hot-reload", {})
        coop_sum = rep13["tier2_pre_split_summary"].get("pr-coop-net", {})
        check(
            "13_pre_split_clean_pass_reports_known_leaks",
            rep13["total_blockers"] == 0
            and hr_sum.get("pr_global_keys") == 1
            and hr_sum.get("kotor_literals") == 1
            and coop_sum.get("kotor_literals") == 1
            and len(rep13["advisories"]["tier1_dev_dep_cycles_pre_split"]) == 1,
            f"blockers={rep13['total_blockers']} hot_reload={hr_sum} coop={coop_sum}",
        )

        # 14. Negative FAIL: pre-split structural regressions (BOM + pr-* ref + damaged LICENSE)
        r14 = tmp / "t14_pre_split_fail"
        _build_synthetic_pre_split_repo(r14)
        (r14 / "engine" / "Cargo.toml").write_bytes(
            b"\xef\xbb\xbf"
            + (r14 / "engine" / "Cargo.toml").read_bytes()
            + b'\n[workspace.dependencies]\npr-hot-reload = { path = "../pr-hot-reload" }\n'
        )
        _write_text(r14 / "LICENSE", "MIT License only\n")
        rep14 = audit_repo(r14, mode="pre-split")
        check(
            "14_pre_split_fail_structural_regressions",
            rep14["blocker_counts"]["encoding_violations"] >= 1
            and rep14["blocker_counts"]["public_pr_crate_refs"] >= 1
            and rep14["blocker_counts"]["license_file_violations"] >= 1,
            f"counts={rep14['blocker_counts']}",
        )

        # 15. Positive PASS: --gen-notices LF == CRLF determinism, pure ASCII, 0 BOM, passes post-split
        r15 = tmp / "t15_gen_notices"
        _build_synthetic_post_split_repo(r15)
        gen_lf = generate_third_party_notices(r15, cargo_home=r15 / "no_cache")
        lock_p = r15 / "engine" / "Cargo.lock"
        lock_p.write_bytes(lock_p.read_bytes().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n"))
        gen_crlf = generate_third_party_notices(r15, cargo_home=r15 / "no_cache")
        gen_bytes = gen_lf.encode("utf-8")
        (r15 / "THIRD_PARTY_NOTICES.txt").unlink()
        _write_text(r15 / "THIRD_PARTY_NOTICES.md", gen_lf)
        rep15 = audit_repo(r15, mode="post-split")
        check(
            "15_gen_notices_lf_crlf_deterministic_ascii_and_passes_post_split",
            gen_lf == gen_crlf
            and not gen_bytes.startswith(b"\xef\xbb\xbf")
            and all(b < 128 for b in gen_bytes)
            and "DRAFT FOR IP ATTORNEY REVIEW -- NOT YET ACTIVE" in gen_lf
            and "MPL-2.0" in gen_lf
            and "symphonia-bundle-mp3" in gen_lf
            and "Openly Releasable KOTOR II Modded Experience" in gen_lf
            and rep15["total_blockers"] == 0,
            f"lf_eq_crlf={gen_lf == gen_crlf} post_split_blockers={rep15['total_blockers']}",
        )

        # 16. Negative FAIL: redemption-lobby Tier 2 leaks (foundation/, --tier2-root, public ref) + unclassified crate
        r16 = tmp / "t16_redemption_lobby_and_unclassified"
        _build_synthetic_post_split_repo(r16)
        _write_text(
            r16 / "foundation" / "redemption-lobby" / "Cargo.toml",
            (
                '[package]\nname = "redemption-lobby"\nversion = "0.1.0"\nedition = "2024"\n'
                'license-file = "../LICENSE-PROPRIETARY"\npublish = false\n\n'
                "[dependencies]\n"
                'tsl-formats = { path = "../../engine/formats" }\n'
            ),
        )
        _write_text(
            r16 / "foundation" / "redemption-lobby" / "src" / "lib.rs",
            (
                f"// {SPDX_PROPRIETARY}\n"
                "use tsl_formats::gff;\n"
                'pub const BAD: &str = "SAVEGAME.sav";\n'
            ),
        )
        _write_text(
            r16 / "engine" / "render" / "Cargo.toml",
            (r16 / "engine" / "render" / "Cargo.toml").read_text(encoding="utf-8")
            + 'redemption-lobby = { path = "../../foundation/redemption-lobby" }\n',
        )
        _write_text(
            r16 / "crates" / "unclassified-mystery" / "Cargo.toml",
            '[package]\nname = "unclassified-mystery"\nversion = "0.1.0"\nedition = "2024"\n',
        )
        rep16 = audit_repo(r16, mode="post-split")

        r16_ext = tmp / "t16_tier2_root_only"
        _write_text(
            r16_ext / "LICENSE-PROPRIETARY",
            "All Rights Reserved. No Excluded Entity engaging in Regulatory Capture.\n",
        )
        _write_text(
            r16_ext / "custom-engine-lib" / "Cargo.toml",
            (
                '[package]\nname = "custom-engine-lib"\nversion = "0.1.0"\nedition = "2024"\n'
                'license-file = "../LICENSE-PROPRIETARY"\npublish = false\n'
            ),
        )
        _write_text(
            r16_ext / "custom-engine-lib" / "src" / "lib.rs",
            f'// {SPDX_PROPRIETARY}\npub const X: &str = "SAVEGAME.sav";\n',
        )
        rep16_ext = audit_repo(r16_ext, mode="post-split", tier2_root=r16_ext)
        check(
            "16_post_split_fail_redemption_lobby_tier2_root_and_unclassified",
            rep16["tier2_crates_audited"] == 4
            and rep16["blocker_counts"]["tier2_tsl_deps"] == 1
            and rep16["blocker_counts"]["tier2_tsl_imports"] == 1
            and rep16["blocker_counts"]["tier2_kotor_literals"] == 1
            and rep16["blocker_counts"]["public_pr_crate_refs"] == 1
            and rep16["blocker_counts"]["structural_errors"] == 1
            and rep16_ext["tier2_crates_audited"] == 1
            and rep16_ext["blocker_counts"]["tier2_kotor_literals"] == 1,
            f"t2={rep16['tier2_crates_audited']} tsl_deps={rep16['blocker_counts']['tier2_tsl_deps']} "
            f"pub_refs={rep16['blocker_counts']['public_pr_crate_refs']} struct={rep16['blocker_counts']['structural_errors']} "
            f"ext_lits={rep16_ext['blocker_counts']['tier2_kotor_literals']}",
        )

        # 17. Negative FAIL: stripped LICENSE-PROPRIETARY missing Section 3 Anti-Regulatory-Capture
        r17 = tmp / "t17_stripped_prop_license"
        _build_synthetic_post_split_repo(r17)
        _write_text(
            r17 / "foundation" / "LICENSE-PROPRIETARY",
            "Copyright (c) 2026-2027 Jack Thomas Mann, Jr. All Rights Reserved.\n",
        )
        rep17 = audit_repo(r17, mode="post-split")
        check(
            "17_post_split_fail_stripped_proprietary_license",
            rep17["blocker_counts"]["license_file_violations"] >= 3,
            f"license_file_violations={rep17['blocker_counts']['license_file_violations']}",
        )

    passed = sum(1 for _, ok, _ in results if ok)
    print(f"=== audit_tier_boundaries.py --self-test ({passed}/{len(results)} PASS) ===")
    for name, ok, detail in results:
        status = "PASS" if ok else "FAIL"
        print(f"  [{status}] {name}: {detail}")
    return 0 if passed == len(results) else 1


def print_human_report(report: dict[str, Any]) -> None:
    """Prints a concise pure-ASCII terminal summary of the audit report."""
    c = report["blocker_counts"]
    print(
        f"=== Wave 7.5 Tier Boundary Audit (mode={report['mode']}, "
        f"tier1={report['tier1_crates_audited']}, "
        f"tier2={report['tier2_crates_audited']}, "
        f"tier3={report['tier3_crates_audited']}, "
        f"comp_root={report['composition_root_crates_audited']}) ==="
    )
    print(f"  Structural Errors                : {c['structural_errors']}  [BLOCKER]")
    print(f"  Public pr-* Crate Refs           : {c['public_pr_crate_refs']}  [BLOCKER]")
    print(f"  Public LICENSE-PROPRIETARY Refs  : {c['public_proprietary_license_refs']}  [BLOCKER]")
    print(f"  Tier 2 tsl-* Cargo Deps          : {c['tier2_tsl_deps']}  [BLOCKER]")
    print(f"  Tier 2 tsl_* Rust Imports        : {c['tier2_tsl_imports']}  [BLOCKER]")
    print(f"  Tier 2 -> Tier 3 Coupling        : {c['tier2_tier3_coupling']}  [BLOCKER]")
    print(f"  Tier 2 PR_* Global Keys          : {c['tier2_pr_global_keys']}  [BLOCKER]")
    print(f"  Tier 2 KOTOR/Star Wars Literals  : {c['tier2_kotor_literals']}  [BLOCKER]")
    print(f"  Tier 3 <- Tier 2 Source Leaks    : {c['tier3_tier2_source_leaks']}  [BLOCKER]")
    print(f"  License-File Violations          : {c['license_file_violations']}  [BLOCKER]")
    print(f"  SPDX Header Violations           : {c['spdx_header_violations']}  [BLOCKER]")
    print(f"  Third-Party MPL-2.0 Violations   : {c['third_party_attribution_violations']}  [BLOCKER]")
    print(f"  Tier 1 Dev-Dep Cycles            : {c['tier1_dev_dep_cycles']}  [BLOCKER]")
    print(f"  Encoding/BOM Violations          : {c['encoding_violations']}  [BLOCKER]")
    print(f"  TOTAL BLOCKERS                   : {report['total_blockers']}")

    sa = report["sole_author_snapshot"]
    if sa["git_available"]:
        authors_str = ", ".join(f"{r['commits']} {r['name']} <{r['email']}>" for r in sa["head_authors"])
        print(
            f"\n  Sole-Author Git Snapshot (HEAD={sa['head_sha']}): "
            f"verified={sa['sole_author_verified']} ({authors_str})"
        )

    spdx = report["spdx_stats"]
    print(
        f"  SPDX Header Readiness            : "
        f"open_ok={spdx['open_ok']}, prop_ok={spdx['prop_ok']}, "
        f"missing_or_wrong={spdx['missing_or_wrong']} / {spdx['total_rs']} .rs files"
    )

    attr = report["third_party_attribution"]
    print(
        f"  MPL-2.0 symphonia Crates         : {len(attr['symphonia_crates_detected'])} "
        f"(active={attr['active_notices_file']}, draft={attr['draft_notices_file']})"
    )

    if report["tier2_pre_split_summary"]:
        print("\n--- Pre-Split Tier 2 Candidate Leak Baseline (Informational) ---")
        for crate_name, stats in report["tier2_pre_split_summary"].items():
            print(
                f"  {crate_name:24s} files={stats['files']:2d}  "
                f"tsl_imports={stats['tsl_imports']:4d}  "
                f"pr_keys={stats['pr_global_keys']:3d}  "
                f"kotor_sw_lits={stats['kotor_literals']:4d}"
            )

    if report["advisories"]["tier1_dev_dep_cycles_pre_split"]:
        print(
            f"  Pre-Split Stage-3 Debt           : "
            f"{len(report['advisories']['tier1_dev_dep_cycles_pre_split'])} Tier 1 dev-dep cycle(s) "
            f"(tsl-minigame -> tsl-render)"
        )

    for key, items in report["blockers"].items():
        if items:
            print(f"\n--- BLOCKER: {key} ({len(items)}) ---")
            for item in items[:25]:
                print(" ", item)
            if len(items) > 25:
                print(f"  ... ({len(items) - 25} more)")


def main() -> int:
    ap = argparse.ArgumentParser(
        description="Project Redemption Wave 7.5 3-Tier Boundary Gate & Notice Generator"
    )
    ap.add_argument("--repo", default=".", help="Repository root to audit (default: .)")
    ap.add_argument(
        "--mode",
        choices=("pre-split", "post-split"),
        default="pre-split",
        help="Audit mode: pre-split (baseline + regression guard) or post-split (strict Stage 3/4 gate)",
    )
    ap.add_argument("--tier2-root", default=None, help="Optional path to private Tier 2 pr-* crates root")
    ap.add_argument("--tier3-root", default=None, help="Optional path to open Tier 3 pr-redemption-* crates root")
    ap.add_argument(
        "--strict",
        action="store_true",
        help="Exit 1 if any hard blocker fires for the selected mode",
    )
    ap.add_argument(
        "--json",
        dest="json_out",
        nargs="?",
        const="-",
        default=None,
        help="Emit JSON report to stdout (flag alone) or to a specified file path",
    )
    ap.add_argument(
        "--gen-notices",
        dest="gen_notices",
        nargs="?",
        const="docs/legal_drafts/THIRD_PARTY_NOTICES_DRAFT.md",
        default=None,
        help="Deterministically generate THIRD_PARTY_NOTICES_DRAFT.md from engine/Cargo.lock (or '-' for stdout)",
    )
    ap.add_argument(
        "--cargo-home",
        default=None,
        help="Optional CARGO_HOME override for upstream crate license lookup",
    )
    ap.add_argument(
        "--self-test",
        action="store_true",
        help="Run deterministic synthetic temp-dir unit tests for all PASS and FAIL cases",
    )
    args = ap.parse_args()

    if args.self_test:
        return run_self_test()

    repo = Path(args.repo).resolve()
    cargo_home = Path(args.cargo_home).resolve() if args.cargo_home else None

    if args.gen_notices is not None:
        notices_text = generate_third_party_notices(repo, cargo_home=cargo_home)
        if args.gen_notices == "-":
            sys.stdout.write(notices_text)
        else:
            out_p = Path(args.gen_notices)
            if not out_p.is_absolute():
                out_p = repo / out_p
            out_p.parent.mkdir(parents=True, exist_ok=True)
            out_p.write_bytes(notices_text.encode("ascii"))
            print(f"Generated deterministic pure-ASCII notices: {out_p} ({len(notices_text)} bytes)")
        return 0

    tier2_root = Path(args.tier2_root).resolve() if args.tier2_root else None
    tier3_root = Path(args.tier3_root).resolve() if args.tier3_root else None
    report = audit_repo(repo, mode=args.mode, tier2_root=tier2_root, tier3_root=tier3_root)

    if args.json_out == "-":
        print(json.dumps(report, indent=2, ensure_ascii=True))
    else:
        print_human_report(report)
        if args.json_out:
            out_p = Path(args.json_out)
            out_p.parent.mkdir(parents=True, exist_ok=True)
            out_p.write_bytes(json.dumps(report, indent=2, ensure_ascii=True).encode("ascii"))

    if args.strict and report["total_blockers"] > 0:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
