#!/usr/bin/env python3
"""Strict Rule 8/10/12/13 validator for Wave 6 Lane B Stakes-Matched Emotional VO Manifest.

Verifies:
1. Strict JSON schema & required Entry #42 fields on every spoken entry.
2. All `dlg_resref` and `proposed_vo_resref` values are <= 16 lowercase ASCII (`[a-z0-9_]+`)
   and globally unique per `(dlg_resref, node_id)` and `proposed_vo_resref`.
3. Zero collisions between new Wave 6 `proposed_vo_resref` values and:
   - ALL existing `pack/override/*.wav` and `*.lip` (both worktree and main repo checkout),
   - ALL 229 Wave 5 Lane B entries in `tools/assets/wave5_laneb_vo_manifest.json`, and
   - ALL other existing `tools/assets/*_vo_manifest.json` packs.
   Also verifies every `status == "existing_verified_vo"` entry physically exists on disk.
4. Zero non-ASCII bytes (>= 0x80) and zero UTF-8 BOMs across JSON, Markdown doc, and validator.
5. Every entry carries substantive `dramatic_stakes` (`routine|tense|high_stakes|climactic`)
   and specific `acting_direction` (>= 40 chars).
6. Strict anti-cloning guard: canonical KOTOR II NPCs MUST be flagged `canonical_no_clone: true`
   (or `"kreia_telepathy_queue"` strictly for Kreia Force-Bond whispers) -- NEVER `false`.
7. Rule 12 anti-"AI-slop" & Orpheus prompt hygiene:
   - Rejects banned purple-prose LLM aphorism cliches.
   - Rejects bracketed stage directions (`[...]`), raw `PR_*` tokens, and ALL-CAPS shout words
     inside `spoken_text` fed to Orpheus-3B (`text` preserves exact verbatim Rust subtitles).
8. Rule 13 dialogue chunking guard: flags bloated wall-of-text custom spoken beats (> 420 chars
   in `spoken_text` without explicit `chunking_note`).
9. 1:1 parity between JSON `summary`, JSON `entries`, and `docs/VO_MANIFEST_WAVE6_LANEB.md`.
10. Optional `--verify-worktrees <scratch_root>` check proving every `text` (or dynamic
    `text_source_fragments`) matches verbatim against live Wave 6 branch Rust source files.

Usage:
    python tools/qa/validate_wave6_laneb_vo_manifest.py
    python tools/qa/validate_wave6_laneb_vo_manifest.py --verify-worktrees <path/to/scratch>
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

RESREF_RE = re.compile(r"^[a-z0-9_]{1,16}$")

VALID_STAKES = {"routine", "tense", "high_stakes", "climactic"}
VALID_STATUSES = {
    "existing_verified_vo",
    "queued_orpheus_synthesis",
    "queued_kreia_telepathy_dsp",
    "canonical_silent_no_clone",
}
VALID_ORPHEUS_VOICES = {"leo", "dan", "zac", "tara", "leah", "jess"}

# Canonical KOTOR II characters who MUST NEVER be voice-cloned (`canonical_no_clone: false` = FAIL).
CANONICAL_SPEAKER_PATTERNS = [
    re.compile(r"\bmandalore\b", re.IGNORECASE),
    re.compile(r"\bcanderous\b", re.IGNORECASE),
    re.compile(r"\bg0-t0\b", re.IGNORECASE),
    re.compile(r"\bgoto\b", re.IGNORECASE),
    re.compile(r"\batton\b", re.IGNORECASE),
    re.compile(r"\bbao-dur\b", re.IGNORECASE),
    re.compile(r"\bvisas\b", re.IGNORECASE),
    re.compile(r"\bhk-47\b", re.IGNORECASE),
    re.compile(r"\batris\b", re.IGNORECASE),
    re.compile(r"\bkavar\b", re.IGNORECASE),
    re.compile(r"\bvrook\b", re.IGNORECASE),
    re.compile(r"\bzez-kai\s+ell\b", re.IGNORECASE),
    re.compile(r"\bmalak\b", re.IGNORECASE),
    re.compile(r"\bsion\b", re.IGNORECASE),
    re.compile(r"\bnihilus\b", re.IGNORECASE),
    re.compile(r"\bbrianna\b", re.IGNORECASE),
    re.compile(r"\bhandmaiden\b", re.IGNORECASE),
    re.compile(r"\bmikal\b", re.IGNORECASE),
    re.compile(r"\bdisciple\b", re.IGNORECASE),
    re.compile(r"\bt3-m4\b", re.IGNORECASE),
    re.compile(r"\bmira\b", re.IGNORECASE),
    re.compile(r"\bhanharr\b", re.IGNORECASE),
    re.compile(r"\bcarth\b", re.IGNORECASE),
    re.compile(r"\bchodo\s+habat\b", re.IGNORECASE),
    re.compile(r"\bmoza\b", re.IGNORECASE),
    re.compile(r"\bjana\s+lorso\b", re.IGNORECASE),
    re.compile(r"\blieutenant\s+(?:dol\s+)?grenn\b", re.IGNORECASE),
    re.compile(r"\bsamhan\s+dobo\b", re.IGNORECASE),
    re.compile(r"\bluxa\b", re.IGNORECASE),
    re.compile(r"\bqueen\s+talia\b", re.IGNORECASE),
    re.compile(r"\bgeneral\s+vaklu\b", re.IGNORECASE),
    re.compile(r"\bzherron\b", re.IGNORECASE),
    re.compile(r"\bterena\s+adare\b", re.IGNORECASE),
    re.compile(r"\bvogga\b", re.IGNORECASE),
    re.compile(r"\bsaquesh\b", re.IGNORECASE),
    re.compile(r"\bslusk\b", re.IGNORECASE),
]

KREIA_RE = re.compile(r"\b(?:kreia|traya)\b", re.IGNORECASE)

# Rule 12 banned purple-prose LLM aphorisms (COORDINATION.md Entry #85).
BANNED_SLOP_PHRASES = (
    "does not ask permission",
    "do not ask permission",
    "remember how this stillness feels",
    "echoes of eternity",
    "tapestry of fate",
    "dance of shadows",
    "the galaxy whispers",
)

# Legitimate acronyms allowed in ALL-CAPS inside Orpheus spoken_text.
ALLOWED_ALLCAPS = {
    "TSF",
    "UFC",
    "ECM",
    "ID",
    "HP",
    "KO",
    "OK",
    "XP",
    "VO",
    "AI",
    "SITH",
    "JEDI",
    "HUTT",
    "MOD",
    "CORE",
}

ALLCAPS_WORD_RE = re.compile(r"\b[A-Z]{4,}\b")
RAW_PR_GLOBAL_RE = re.compile(r"\bPR_[A-Z0-9_]+\b")

# Lane C Entry #112 (Track 6 wave7-vo-ufc-and-dantooine) reserved ranges -- strictly disjoint!
LANE_C_ENTRY112_RESERVED = (
    {f"pr_ufc_ann_{i:02d}" for i in range(1, 13)}
    | {f"pr_ufc_ftr_{i:02d}" for i in range(1, 9)}
)

REQUIRED_ENTRY_KEYS = {
    "branch",
    "source_file",
    "module",
    "dlg_resref",
    "node_id",
    "proposed_vo_resref",
    "status",
    "speaker_name",
    "canonical_no_clone",
    "dramatic_stakes",
    "text",
    "spoken_text",
    "acting_direction",
    "orpheus_voice",
    "dsp_preset",
    "phonetic_notes",
}

REQUIRED_TOP_KEYS = {
    "schema_version",
    "manifest_id",
    "rule_authority",
    "baseline_commit",
    "pack_override_dir",
    "orpheus_model",
    "audio_spec",
    "branches_covered",
    "summary",
    "entries",
}

WORKTREE_BY_BRANCH = {
    "feat/w6-swoop-leaderboards-sim": "wt-w6-swoop-sim",
    "feat/w6-fight-dojo-relay": "wt-w6-fight-dojo",
    "feat/w6-cut-the-threads": "wt-w6-cut-threads",
    "feat/w6-chiasmic-alignment": "wt-w6-chiasmic-alignment",
}


def check_pure_ascii_file(path: Path, errors: list[str]) -> str:
    raw = path.read_bytes()
    if raw.startswith(b"\xef\xbb\xbf"):
        errors.append(f"{path}: UTF-8 BOM detected (forbidden)")
    bad_positions = [(i, b) for i, b in enumerate(raw) if b >= 0x80]
    if bad_positions:
        sample = ", ".join(f"offset {pos}=0x{val:02x}" for pos, val in bad_positions[:5])
        errors.append(
            f"{path}: found {len(bad_positions)} non-ASCII byte(s) ({sample})"
        )
    return raw.decode("utf-8", errors="replace")


def check_ascii_string(label: str, value: str, errors: list[str]) -> None:
    for idx, ch in enumerate(value):
        code = ord(ch)
        if code >= 0x80 or (code < 0x20 and ch not in ("\n", "\t")):
            errors.append(
                f"{label}: invalid non-ASCII/control char 0x{code:02x} at index {idx}"
            )
            return


def normalize_rust_source_for_match(src: str) -> str:
    """Collapse Rust multi-line string literal continuations (`\\` + newline + indent)."""
    collapsed = re.sub(r"\\\r?\n[ \t]*", "", src)
    collapsed = collapsed.replace(r'\"', '"').replace(r"\n", "\n")
    return collapsed


def is_canonical_non_kreia(speaker: str) -> bool:
    return any(p.search(speaker) for p in CANONICAL_SPEAKER_PATTERNS)


def discover_repo_roots(repo_root: Path) -> list[Path]:
    """Return current tree root plus main repo checkout root when inside a git worktree."""
    roots: list[Path] = [repo_root.resolve()]
    dot_git = repo_root / ".git"
    if dot_git.is_file():
        try:
            content = dot_git.read_text(encoding="utf-8", errors="ignore")
            for line in content.splitlines():
                if line.startswith("gitdir:"):
                    gitdir = Path(line.split(":", 1)[1].strip())
                    if not gitdir.is_absolute():
                        gitdir = (repo_root / gitdir).resolve()
                    commondir_file = gitdir / "commondir"
                    if commondir_file.is_file():
                        common_rel = commondir_file.read_text(encoding="utf-8").strip()
                        common_git = (gitdir / common_rel).resolve()
                        main_root = common_git.parent.resolve()
                        if main_root.is_dir() and main_root not in roots:
                            roots.append(main_root)
        except OSError:
            pass
    return roots


def collect_existing_manifest_resrefs(repo_roots: list[Path], self_manifest_name: str) -> dict[str, str]:
    """Index all resrefs already claimed in Wave 5 and other tools/assets/*_vo_manifest.json files."""
    claimed: dict[str, str] = {}
    seen_files: set[Path] = set()
    for root in repo_roots:
        assets_dir = root / "tools" / "assets"
        if not assets_dir.is_dir():
            continue
        for mf in sorted(assets_dir.glob("*vo_manifest*.json")):
            if mf.name == self_manifest_name:
                continue
            resolved = mf.resolve()
            if resolved in seen_files:
                continue
            seen_files.add(resolved)
            try:
                payload = json.loads(mf.read_text(encoding="utf-8"))
            except (OSError, json.JSONDecodeError):
                continue

            def _record(val: object) -> None:
                if isinstance(val, str) and val.strip():
                    claimed.setdefault(val.strip().lower(), mf.name)

            if isinstance(payload, dict):
                for list_key in ("entries", "lines", "clips"):
                    items = payload.get(list_key)
                    if isinstance(items, list):
                        for item in items:
                            if isinstance(item, dict):
                                for k in ("proposed_vo_resref", "vo_resref", "wav_resref", "resref"):
                                    _record(item.get(k))
                node_map = payload.get("dialogue_node_map")
                if isinstance(node_map, dict):
                    for item in node_map.values():
                        if isinstance(item, dict):
                            for k in ("wav_resref", "lip_resref", "resref"):
                                _record(item.get(k))
    return claimed


def validate(repo_root: Path, verify_worktrees: Path | None = None) -> int:
    errors: list[str] = []

    manifest_path = repo_root / "tools" / "assets" / "wave6_laneb_vo_manifest.json"
    doc_path = repo_root / "docs" / "VO_MANIFEST_WAVE6_LANEB.md"
    self_path = repo_root / "tools" / "qa" / "validate_wave6_laneb_vo_manifest.py"
    repo_roots = discover_repo_roots(repo_root)
    override_dirs = [
        (r / "pack" / "override").resolve()
        for r in repo_roots
        if (r / "pack" / "override").is_dir()
    ]

    for required_path in (manifest_path, doc_path, self_path):
        if not required_path.is_file():
            errors.append(f"Missing required file: {required_path}")

    if not override_dirs:
        errors.append(f"Missing pack/override directory under {repo_root}")

    if errors:
        for e in errors:
            print(f"[FAIL] {e}", file=sys.stderr)
        return 1

    # 1. Pure-ASCII & zero-BOM checks across all 3 deliverables.
    manifest_raw = check_pure_ascii_file(manifest_path, errors)
    doc_raw = check_pure_ascii_file(doc_path, errors)
    _ = check_pure_ascii_file(self_path, errors)

    # 2. Parse JSON.
    try:
        data = json.loads(manifest_raw)
    except json.JSONDecodeError as exc:
        print(f"[FAIL] Invalid JSON in {manifest_path}: {exc}", file=sys.stderr)
        return 1

    if not isinstance(data, dict):
        print("[FAIL] Manifest root must be a JSON object", file=sys.stderr)
        return 1

    missing_top = sorted(REQUIRED_TOP_KEYS - set(data.keys()))
    if missing_top:
        errors.append(f"Missing required top-level key(s): {', '.join(missing_top)}")

    if data.get("schema_version") != 1:
        errors.append(f"Expected schema_version == 1, got {data.get('schema_version')!r}")
    if data.get("manifest_id") != "wave6_laneb_stakes_matched_vo":
        errors.append(
            f"Expected manifest_id == 'wave6_laneb_stakes_matched_vo', got {data.get('manifest_id')!r}"
        )

    entries = data.get("entries")
    if not isinstance(entries, list) or not entries:
        errors.append("Manifest `entries` must be a non-empty list")
        entries = []

    # 3. Index ALL existing pack/override/*.{wav,lip} and ALL prior manifest resrefs (incl. Wave 5 229 entries).
    existing_wavs: set[str] = set()
    existing_lips: set[str] = set()
    for odir in override_dirs:
        existing_wavs.update(p.stem.lower() for p in odir.glob("*.wav"))
        existing_lips.update(p.stem.lower() for p in odir.glob("*.lip"))

    prior_manifest_resrefs = collect_existing_manifest_resrefs(repo_roots, manifest_path.name)

    seen_resrefs: set[str] = set()
    seen_dlg_nodes: set[tuple[str, str]] = set()

    counts_by_status = {s: 0 for s in VALID_STATUSES}
    counts_by_stakes = {s: 0 for s in VALID_STAKES}
    counts_by_clone = {"true": 0, "false": 0, "kreia_telepathy_queue": 0}
    seen_branches: set[str] = set()

    source_cache: dict[Path, str] = {}

    for idx, entry in enumerate(entries):
        tag = f"entries[{idx}]"
        if not isinstance(entry, dict):
            errors.append(f"{tag}: must be a JSON object")
            continue

        missing = sorted(REQUIRED_ENTRY_KEYS - set(entry.keys()))
        if missing:
            errors.append(f"{tag}: missing required key(s): {', '.join(missing)}")
            continue

        branch = entry["branch"]
        source_file = entry["source_file"]
        module = entry["module"]
        dlg_resref = entry["dlg_resref"]
        node_id = entry["node_id"]
        resref = entry["proposed_vo_resref"]
        status = entry["status"]
        speaker = entry["speaker_name"]
        no_clone = entry["canonical_no_clone"]
        stakes = entry["dramatic_stakes"]
        text = entry["text"]
        spoken_text = entry["spoken_text"]
        direction = entry["acting_direction"]
        voice = entry["orpheus_voice"]
        dsp = entry["dsp_preset"]
        phonetics = entry["phonetic_notes"]

        for field_name, field_val in (
            ("branch", branch),
            ("source_file", source_file),
            ("module", module),
            ("dlg_resref", dlg_resref),
            ("node_id", node_id),
            ("proposed_vo_resref", resref),
            ("status", status),
            ("speaker_name", speaker),
            ("dramatic_stakes", stakes),
            ("text", text),
            ("spoken_text", spoken_text),
            ("acting_direction", direction),
            ("orpheus_voice", voice),
            ("dsp_preset", dsp),
        ):
            if not isinstance(field_val, str) or not field_val.strip():
                errors.append(f"{tag}.{field_name}: must be a non-empty string")
            else:
                check_ascii_string(f"{tag}.{field_name}", field_val, errors)

        if not isinstance(phonetics, list) or not all(
            isinstance(x, str) and x.strip() for x in phonetics
        ):
            errors.append(f"{tag}.phonetic_notes: must be a list of non-empty strings")
        else:
            for pi, ph in enumerate(phonetics):
                check_ascii_string(f"{tag}.phonetic_notes[{pi}]", ph, errors)

        # ResRef format & uniqueness
        if isinstance(dlg_resref, str) and not RESREF_RE.match(dlg_resref):
            errors.append(
                f"{tag}.dlg_resref ({dlg_resref!r}): must be <= 16 lowercase ASCII [a-z0-9_]"
            )
        if isinstance(resref, str):
            if not RESREF_RE.match(resref):
                errors.append(
                    f"{tag}.proposed_vo_resref ({resref!r}): must be <= 16 lowercase ASCII [a-z0-9_]"
                )
            elif resref in seen_resrefs:
                errors.append(f"{tag}: duplicate proposed_vo_resref {resref!r}")
            else:
                seen_resrefs.add(resref)

        dlg_node_key = (str(dlg_resref), str(node_id))
        if dlg_node_key in seen_dlg_nodes:
            errors.append(f"{tag}: duplicate (dlg_resref, node_id) {dlg_node_key!r}")
        else:
            seen_dlg_nodes.add(dlg_node_key)

        # Enum checks
        if status not in VALID_STATUSES:
            errors.append(f"{tag}.status ({status!r}): invalid status")
        else:
            counts_by_status[status] += 1

        if stakes not in VALID_STAKES:
            errors.append(f"{tag}.dramatic_stakes ({stakes!r}): invalid stakes level")
        else:
            counts_by_stakes[stakes] += 1

        # Rule 10 acting direction gate
        if isinstance(direction, str) and len(direction.strip()) < 40:
            errors.append(
                f"{tag}.acting_direction: too short ({len(direction.strip())} chars < 40); "
                "must specify pacing, breath, subtext, weight, and emotional temperature"
            )

        # Rule 12 anti-"AI-slop" & Orpheus prompt hygiene checks
        if isinstance(spoken_text, str):
            low_sp = spoken_text.lower()
            for cliche in BANNED_SLOP_PHRASES:
                if cliche in low_sp:
                    errors.append(
                        f"{tag} ({resref}): Rule 12 banned AI-slop phrase detected in spoken_text: {cliche!r}"
                    )
            if "[" in spoken_text or "]" in spoken_text:
                errors.append(
                    f"{tag} ({resref}): stage brackets '[...]' must be stripped from spoken_text"
                )
            if RAW_PR_GLOBAL_RE.search(spoken_text):
                errors.append(
                    f"{tag} ({resref}): raw PR_* global leaked into spoken_text"
                )
            if no_clone is False:
                bad_caps = [
                    w for w in ALLCAPS_WORD_RE.findall(spoken_text) if w not in ALLOWED_ALLCAPS
                ]
                if bad_caps:
                    errors.append(
                        f"{tag} ({resref}): ALL-CAPS shout word(s) {bad_caps} in Orpheus spoken_text "
                        "(convert to Title Case in spoken_text to prevent garbled yells; keep verbatim in text)"
                    )
                # Rule 13 chunking length check on new custom Orpheus lines
                if len(spoken_text.strip()) > 420 and not entry.get("chunking_note"):
                    errors.append(
                        f"{tag} ({resref}): Rule 13 spoken_text exceeds 420 chars ({len(spoken_text.strip())}); "
                        "split into 1-2 sentence chunks or document chunking_note"
                    )

        # Canonical no-clone & status consistency checks
        if no_clone is True:
            counts_by_clone["true"] += 1
            if status != "canonical_silent_no_clone":
                errors.append(
                    f"{tag} ({resref}): canonical_no_clone=true requires status='canonical_silent_no_clone', got {status!r}"
                )
            if voice != "none_canonical_no_clone":
                errors.append(
                    f"{tag} ({resref}): canonical_no_clone=true requires orpheus_voice='none_canonical_no_clone', got {voice!r}"
                )
        elif no_clone is False:
            counts_by_clone["false"] += 1
            if status not in ("queued_orpheus_synthesis", "existing_verified_vo"):
                errors.append(
                    f"{tag} ({resref}): canonical_no_clone=false requires status in "
                    f"('queued_orpheus_synthesis', 'existing_verified_vo'), got {status!r}"
                )
            if voice not in VALID_ORPHEUS_VOICES:
                errors.append(
                    f"{tag} ({resref}): canonical_no_clone=false requires valid Orpheus voice "
                    f"in {sorted(VALID_ORPHEUS_VOICES)}, got {voice!r}"
                )
        elif no_clone == "kreia_telepathy_queue":
            counts_by_clone["kreia_telepathy_queue"] += 1
            if status != "queued_kreia_telepathy_dsp":
                errors.append(
                    f"{tag} ({resref}): kreia_telepathy_queue requires status='queued_kreia_telepathy_dsp', got {status!r}"
                )
            if voice != "kreia_telepathy_queue":
                errors.append(
                    f"{tag} ({resref}): kreia_telepathy_queue requires orpheus_voice='kreia_telepathy_queue', got {voice!r}"
                )
        else:
            errors.append(
                f"{tag}.canonical_no_clone ({no_clone!r}): must be true, false, or 'kreia_telepathy_queue'"
            )

        # Anti-cloning enforcement by speaker identity
        if isinstance(speaker, str):
            if is_canonical_non_kreia(speaker) and no_clone is not True:
                errors.append(
                    f"{tag} ({resref}): canonical NPC speaker {speaker!r} MUST set canonical_no_clone=true (NEVER clone!)"
                )
            if KREIA_RE.search(speaker):
                is_whisper = (
                    "planetary_whispers.rs" in str(source_file)
                    or "kreia_telepathy.rs" in str(source_file)
                )
                if is_whisper and no_clone != "kreia_telepathy_queue":
                    errors.append(
                        f"{tag} ({resref}): Kreia Force-Bond whisper MUST set canonical_no_clone='kreia_telepathy_queue'"
                    )
                if not is_whisper and no_clone is not True:
                    errors.append(
                        f"{tag} ({resref}): in-person canonical Kreia/Traya line MUST set canonical_no_clone=true (NEVER false!)"
                    )

        # pack/override/*.{wav,lip} + prior VO manifest collision verification
        if isinstance(resref, str) and RESREF_RE.match(resref):
            if status == "existing_verified_vo":
                if resref not in existing_wavs:
                    errors.append(
                        f"{tag} ({resref}): marked existing_verified_vo but pack/override/{resref}.wav is missing"
                    )
                if resref not in existing_lips:
                    errors.append(
                        f"{tag} ({resref}): marked existing_verified_vo but pack/override/{resref}.lip is missing"
                    )
            else:
                if resref in existing_wavs:
                    errors.append(
                        f"{tag} ({resref}): COLLISION with existing pack/override/{resref}.wav"
                    )
                if resref in existing_lips:
                    errors.append(
                        f"{tag} ({resref}): COLLISION with existing pack/override/{resref}.lip"
                    )
                if resref in prior_manifest_resrefs:
                    errors.append(
                        f"{tag} ({resref}): COLLISION with existing manifest {prior_manifest_resrefs[resref]}"
                    )
                if resref in LANE_C_ENTRY112_RESERVED:
                    errors.append(
                        f"{tag} ({resref}): COLLISION with Lane C Entry #112 reserved range "
                        "(pr_ufc_ann_01..12 / pr_ufc_ftr_01..08)"
                    )

        if isinstance(branch, str):
            seen_branches.add(branch)

        # Markdown parity check
        if isinstance(resref, str) and f"`{resref}`" not in doc_raw:
            errors.append(
                f"{tag} ({resref}): missing from docs/VO_MANIFEST_WAVE6_LANEB.md"
            )

        # Optional verbatim source verification (against wt-w6-* if present, else merged repo_root)
        if verify_worktrees is not None and isinstance(branch, str) and isinstance(source_file, str):
            wt_name = WORKTREE_BY_BRANCH.get(branch)
            if wt_name is None:
                errors.append(f"{tag}: unknown branch {branch!r} for --verify-worktrees")
            else:
                wt_src_path = verify_worktrees / wt_name / source_file
                src_path = wt_src_path if wt_src_path.is_file() else (repo_root / source_file)
                if not src_path.is_file():
                    errors.append(f"{tag}: source file missing in worktree and repo: {src_path}")
                else:
                    if src_path not in source_cache:
                        source_cache[src_path] = normalize_rust_source_for_match(
                            src_path.read_text(encoding="utf-8")
                        )
                    src_blobs = [source_cache[src_path]]
                    for extra_rel in entry.get("extra_source_files", []):
                        wt_extra = verify_worktrees / wt_name / extra_rel
                        extra_path = wt_extra if wt_extra.is_file() else (repo_root / extra_rel)
                        if extra_path.is_file():
                            if extra_path not in source_cache:
                                source_cache[extra_path] = normalize_rust_source_for_match(
                                    extra_path.read_text(encoding="utf-8")
                                )
                            src_blobs.append(source_cache[extra_path])
                        else:
                            errors.append(f"{tag}: extra_source_file missing: {extra_path}")
                    fragments = entry.get("text_source_fragments")
                    if fragments is not None:
                        if not isinstance(fragments, list) or not fragments:
                            errors.append(f"{tag}: text_source_fragments must be a non-empty list")
                        else:
                            for frag in fragments:
                                if not any(frag in blob for blob in src_blobs):
                                    errors.append(
                                        f"{tag} ({resref}): source fragment not found in {src_path.name}: {frag[:60]!r}"
                                    )
                    else:
                        if text not in src_blobs[0]:
                            errors.append(
                                f"{tag} ({resref}): verbatim text not found in {src_path.name}: {text[:70]!r}"
                            )

    # 4. Verify top-level `branches_covered` and `summary` match live counts exactly.
    branches_covered = data.get("branches_covered", [])
    if isinstance(branches_covered, list):
        declared_branches = {
            b.get("branch") for b in branches_covered if isinstance(b, dict)
        }
        if declared_branches != seen_branches:
            errors.append(
                f"branches_covered mismatch: declared={sorted(declared_branches)} vs entries={sorted(seen_branches)}"
            )

    summary = data.get("summary")
    if isinstance(summary, dict):
        expected_summary = {
            "total_entries": len(entries),
            "existing_verified_vo": counts_by_status["existing_verified_vo"],
            "queued_orpheus_synthesis": counts_by_status["queued_orpheus_synthesis"],
            "queued_kreia_telepathy_dsp": counts_by_status["queued_kreia_telepathy_dsp"],
            "canonical_silent_no_clone": counts_by_status["canonical_silent_no_clone"],
            "stakes_counts": {
                k: counts_by_stakes[k]
                for k in ("routine", "tense", "high_stakes", "climactic")
            },
            "canonical_no_clone_counts": counts_by_clone,
        }
        for k, expected_v in expected_summary.items():
            if summary.get(k) != expected_v:
                errors.append(
                    f"summary.{k} mismatch: declared={summary.get(k)!r} vs computed={expected_v!r}"
                )
    else:
        errors.append("Manifest `summary` must be a JSON object")

    if errors:
        print(
            f"[FAIL] Wave 6 Lane B VO manifest validation FAILED with {len(errors)} error(s):",
            file=sys.stderr,
        )
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    print(
        "[PASS] Wave 6 Lane B VO manifest validated cleanly: "
        f"entries={len(entries)}, "
        f"existing_verified_vo={counts_by_status['existing_verified_vo']}, "
        f"queued_orpheus_synthesis={counts_by_status['queued_orpheus_synthesis']}, "
        f"queued_kreia_telepathy_dsp={counts_by_status['queued_kreia_telepathy_dsp']}, "
        f"canonical_silent_no_clone={counts_by_status['canonical_silent_no_clone']}, "
        f"branches={len(seen_branches)}, "
        f"override_wavs_checked={len(existing_wavs)}, "
        f"prior_manifest_resrefs_checked={len(prior_manifest_resrefs)}, "
        f"errors=0, non_ascii=0, collisions=0"
    )
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Validate tools/assets/wave6_laneb_vo_manifest.json and docs/VO_MANIFEST_WAVE6_LANEB.md"
    )
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=Path(__file__).resolve().parents[2],
        help="Path to the repository or isolated worktree root",
    )
    parser.add_argument(
        "--verify-worktrees",
        type=Path,
        default=None,
        help="Optional scratch directory containing wt-w6-* worktrees to verify verbatim text parity",
    )
    args = parser.parse_args()
    return validate(args.repo_root.resolve(), args.verify_worktrees)


if __name__ == "__main__":
    raise SystemExit(main())
