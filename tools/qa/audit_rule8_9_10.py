#!/usr/bin/env python3
"""
Project Redemption -- Automated Chief QA Gate (Rules 5, 8, 9 & 10)
Swarm 60e76963 (Wave 5 Lane A -- Chief Adversarial QA Gate)

Deterministic, 100% read-only screening harness for Wave 5 branches across all swarms
(80bf724f, 03cec081, 7b4daae5, 60e76963). Enforces:

  1. Rule 5 (ASCII & Global-Name Hygiene):
     - Zero UTF-8 BOMs in Rust/TOML/Python files.
     - Zero non-ASCII bytes in added diff lines (`--base`), ALL untracked files
       (`git status --porcelain -uall`), AND multiline player-visible dialogue/bark
       strings (`show_bark`, `voiced_entry`, `dlg_node*`, `entry_node*`, `reply_node`,
       `make_voiced_entry*`, `dlg_entry`, `dlg_reply`, `bark_line`).
     - All persistent `PR_*` GLOBALVARS.res keys <= 21 ASCII bytes (excluding env vars
       and FNV hash salts).

  2. Rule 8 (Zero Dead Code / Dead Speakers / Git-Tracked Pack Asset Parity):
     - Zero newly introduced `#[allow(dead_code)]` attributes in `--base` diffs OR
       untracked files.
     - Flags known non-existent dialogue speaker tags (`pr_231_array`, `pr_232_logs`)
       AND any custom `pr_*` dialogue speaker tag passed to `dlg_node_full` that is
       never registered as a creature/placeable tag anywhere in `engine/`.
     - Verifies referenced custom `pack/{models,ui,override}/pr_*` assets are BOTH
       present on disk AND git-tracked (`git ls-files`) in the audited worktree.

  3. Rule 9 (System Briefing Brevity):
     - HARD BLOCKER: Auto-triggered system/reputation briefing dialogues
       (`pr_rep_intro` or any bracketed `[CITADEL INTELLIGENCE BRIEFING|SYSTEM BRIEFING|
       SYSTEM NOTICE|TUTORIAL|REPUTATION BRIEFING...]` string, including combined
       header+body literals and Rust `\\` line continuations) exceeding 1 entry / 180 chars.
     - ADVISORY MAJOR: Player-clicked `[...]` console/log boxes exceeding 280 chars.

  4. Rule 10 (Bespoke Orpheus-3B AI VO + LIP V1.0 Mandate):
     - Rule 10a (`MISMATCHED_RETAIL_SPEECH`): Scans ALL production code (stripping ONLY
       individual `#[cfg(test)]` items, never truncating the rest of the file; ignoring
       `//` & nested `/* ... */` comments, char literals like `'"'`, and raw strings)
       for dialogue VO helper calls & struct fields against retail KOTOR II
       `StreamVoice/` (outside `AVO/` alien gibberish). Whitelists ONLY the 6 verbatim
       vanilla `204ond_dip.dlg` copies (`E0..E5` in `onderon_diplomat.rs`).
     - Rule 10b (`MISSING_OR_UNTRACKED_PR_VO`): Every `pr_*` dialogue VO binding must
       be <= 16 lowercase ASCII bytes with BOTH `.wav` and `.lip` git-tracked in
       `pack/override/` (or `assets/malachor/voices/`).
     - Rule 10c (`DUPLICATE_PR_VO_SUBTITLE`): Flags when the same `pr_*` spoken ResRef
       is bound to > 1 distinct English subtitle string inside a module.
     - Rule 10d (`BANNED_AI_VO`): Flags any reference to banned canonical AI voices
       (`assets/voices/hk47/` or `hk47_*` voice clips).

Usage:
  python tools/qa/audit_rule8_9_10.py --repo <worktree_path> [--base e051557] [--strict]
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

DEFAULT_KOTOR_DIR = Path(
    r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II"
)

# Non-speech UI, Force, ambient, stealth, and droid-beep SFX prefixes allowed on custom DLG lines.
NON_SPEECH_SFX_PREFIXES = (
    "gui_",
    "s_imp_",
    "v_imp_",
    "cb_",
    "al_",
    "as_",
    "dr_",
    "sdr_",
    "n_droid",
    "n_t3m4",
    "n_t3m3",
    "p_t3m4",
    "p_t3m3",
    "n_hk47_beep",
    "c_drd",
    "c_probe",
    "c_turret",
    "plc_",
    "mus_",
    "v_force",
    "s_force",
    "fs_",
)

NON_SPEECH_EXACT = {
    "gui_actuse",
    "gui_select",
    "gui_err",
    "gui_scroll",
    "v_imp_force01",
    "v_imp_force02",
    "v_force_sight",
    "s_force_sight",
    "sdr_invisible",
}

# Verbatim vanilla 204ond_dip.dlg E0..E5 lines in engine/sim/src/onderon_diplomat.rs (strref 109267..109272).
VERBATIM_VANILLA_OND_DIP_SNIPPETS = {
    ("204ond_dip004", "Hello there and greetings from Iziz and Onderon."),
    ("204ond_dip006", "The Ithorians negotiated the export of flora and fauna from Onderon"),
    ("204ond_dip005", "I am a diplomat from Queen Talia on Onderon."),
    ("204ond_dip001", "General Vaklu has ordered the immediate return of all members of the diplomatic corps."),
    ("204ond_dip002", "General Vaklu did not agree with the policies of Queen Talia"),
    ("204ond_dip003", "He favors a more isolationist approach, and thus I, along with others like me"),
}

# Positional dialogue helper calls: fn_name -> (text_arg_idx, vo_arg_idx, speaker_arg_idx_or_None)
POSITIONAL_VO_HELPERS: dict[str, tuple[int | None, int, int | None]] = {
    "voiced_entry": (0, 1, None),
    "make_voiced_entry": (0, 2, None),
    "make_voiced_entry_links": (0, 2, None),
    "entry_node_vo": (0, 2, None),
    "dlg_node_full": (1, 2, 0),
    "build_announcer_intro_dlg": (1, 0, None),
    "build_spectator_dlg": (1, 0, None),
}

# Dialogue/bark call names whose string arguments are player-visible text (must be pure ASCII).
VISIBLE_TEXT_CALL_NAMES = (
    "show_bark",
    "voiced_entry",
    "make_voiced_entry",
    "make_voiced_entry_links",
    "entry_node_vo",
    "entry_node",
    "reply_node",
    "dlg_node",
    "dlg_node_full",
    "dlg_entry",
    "dlg_reply",
    "bark_line",
)

STRUCT_SOUND_PATTERNS = [
    re.compile(r'\bsound\s*:\s*"([^"]+)"'),
    re.compile(r'\bsound\s*:\s*(?:res|resref16)\(\s*"([^"]+)"\s*\)'),
    re.compile(r'\bvo_resref\s*:\s*(?:Some\()?"([^"]+)"'),
    re.compile(r'\.sound\s*=\s*(?:resref16|res)\(\s*"([^"]+)"\s*\)'),
    re.compile(r'\.sound\s*=\s*"([^"]+)"\.to_string\(\)'),
]

PR_GLOBAL_RE = re.compile(r'(?<!b)"(PR_[A-Z0-9_]+)"')
ENV_OR_HASH_CTX_RE = re.compile(r'\b(?:env::var|var_os|option_env!|env!|fnv1a64_bytes)\b')
KNOWN_DEAD_SPEAKERS = {"pr_231_array", "pr_232_logs"}
KNOWN_DEAD_SPEAKER_RE = re.compile(r'"(pr_231_array|pr_232_logs)"')
PR_VO_CONST_RE = re.compile(
    r'\b(?:const|Some\()\s*[A-Z0-9_]*[^"\n]*"(pr_[a-z0-9_]+_vo_[a-z0-9_]+)"'
)
CUSTOM_PACK_REF_RE = re.compile(
    r'"((?:models/pr_[a-z0-9_]+\.glb|ui/pr_[a-z0-9_]+\.(?:tga|png)|override/pr_[a-z0-9_]+\.(?:wav|lip)))"'
)
BANNED_HK47_RE = re.compile(
    r'(?:assets/voices/hk47|\b(?:resref|sound|vo_resref|vo|voice|clip)\s*[:=]\s*(?:Some\(|res\(|resref16\()?"hk47_[a-z0-9_]+")',
    re.IGNORECASE,
)
SYSTEM_BRIEFING_PREFIX_RE = re.compile(
    r'^\[(?:CITADEL INTELLIGENCE BRIEFING|SYSTEM BRIEFING|SYSTEM NOTICE|TUTORIAL|REPUTATION BRIEFING)\b',
    re.IGNORECASE,
)


def _blank_preserving_newlines(chunk: str) -> str:
    return "".join("\n" if ch == "\n" else " " for ch in chunk)


def _skip_rust_string_or_char(src: str, i: int) -> int:
    """If src[i:] begins a Rust string, raw string, byte string, or char literal, returns index after it; else i."""
    n = len(src)
    ch = src[i]

    # Raw string r#"..."# or br#"..."#
    if (ch == "r" or (ch == "b" and i + 1 < n and src[i + 1] == "r")):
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

    # Normal double-quoted string "..."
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

    # Char literal 'x' / '\x' / '\u{...}' / b'x' (distinguished from lifetimes `'a` / `'static`)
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
    """Replaces Rust `//` and nested `/* ... */` comments with spaces (preserving `\n` line numbers)."""
    out: list[str] = []
    i = 0
    n = len(src)
    while i < n:
        # Preserve string & char literals untouched (so `/*` or `//` inside strings stays intact).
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


def strip_cfg_test_items_preserve_lines(code_no_comments: str) -> str:
    """
    Strips ONLY each individual `#[cfg(test)]`-annotated Rust item (whether a 1-line
    `#[cfg(test)] use foo;` / `#[cfg(test)] pub const X = ...;` OR a `#[cfg(test)] mod tests { ... }`
    block) while preserving exact line numbers AND never blinding subsequent production code!
    """
    src = code_no_comments
    n = len(src)
    out: list[str] = []
    i = 0
    cfg_re = re.compile(r'#\[\s*cfg\s*\(\s*test\s*\)\s*\]')

    while i < n:
        m = cfg_re.search(src, i)
        if not m:
            out.append(src[i:])
            break
        start = m.start()
        out.append(src[i:start])
        j = m.end()
        # Skip any stacked outer attributes (`#[allow(...)]`, `#[derive(...)]`, etc.)
        while j < n:
            while j < n and src[j] in " \t\r\n":
                j += 1
            if j + 1 < n and src[j] == "#" and src[j + 1] == "[":
                adepth = 0
                while j < n:
                    nxt = _skip_rust_string_or_char(src, j)
                    if nxt > j:
                        j = nxt
                        continue
                    if src[j] == "[":
                        adepth += 1
                    elif src[j] == "]":
                        adepth -= 1
                        if adepth == 0:
                            j += 1
                            break
                    j += 1
            else:
                break

        # Advance across the single annotated item until top-level `;` or balanced `{ ... }`.
        paren = 0
        bracket = 0
        brace = 0
        seen_brace = False
        while j < n:
            nxt = _skip_rust_string_or_char(src, j)
            if nxt > j:
                j = nxt
                continue
            ch = src[j]
            if ch == "(":
                paren += 1
            elif ch == ")":
                paren = max(0, paren - 1)
            elif ch == "[":
                bracket += 1
            elif ch == "]":
                bracket = max(0, bracket - 1)
            elif ch == "{":
                brace += 1
                seen_brace = True
            elif ch == "}":
                brace = max(0, brace - 1)
                if seen_brace and brace == 0 and paren == 0 and bracket == 0:
                    j += 1
                    break
            elif ch == "}" and brace == 0 and paren == 0 and bracket == 0 and not seen_brace:
                # Reached end of enclosing struct/enum while stripping a #[cfg(test)] field/variant:
                # leave the closing `}` intact!
                break
            elif ch in ";," and brace == 0 and paren == 0 and bracket == 0 and not seen_brace:
                j += 1
                break
            j += 1

        out.append(_blank_preserving_newlines(src[start:j]))
        i = j

    return "".join(out)


def extract_all_rust_string_literals(src: str) -> list[tuple[int, str]]:
    """Extracts every (line_no, decoded_string) double-quoted or raw string literal in `src`."""
    results: list[tuple[int, str]] = []
    i = 0
    n = len(src)
    line_no = 1
    while i < n:
        ch = src[i]
        if ch == "\n":
            line_no += 1
            i += 1
            continue
        # Skip char literals (`'"'` etc.) so they never start a string!
        if ch == "'" or (ch == "b" and i + 1 < n and src[i + 1] == "'"):
            nxt = _skip_rust_string_or_char(src, i)
            if nxt > i:
                line_no += src.count("\n", i, nxt)
                i = nxt
                continue
        # Raw string r#"..."# (skip byte raw strings br#"..."#)
        if ch == "r" and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")):
            j = i + 1
            hashes = 0
            while j < n and src[j] == "#":
                hashes += 1
                j += 1
            if j < n and src[j] == '"':
                start_line = line_no
                j += 1
                closer = '"' + ("#" * hashes)
                end = src.find(closer, j)
                if end == -1:
                    break
                val = src[j:end]
                results.append((start_line, val))
                line_no += src.count("\n", i, end + len(closer))
                i = end + len(closer)
                continue
        # Byte string b"..." -> skip
        if ch == "b" and i + 1 < n and src[i + 1] == '"':
            nxt = _skip_rust_string_or_char(src, i)
            line_no += src.count("\n", i, nxt)
            i = nxt
            continue
        if ch == '"':
            start_line = line_no
            out: list[str] = []
            j = i + 1
            while j < n:
                c = src[j]
                if c == "\\":
                    if j + 1 < n and src[j + 1] in ("\n", "\r"):
                        j += 1
                        while j < n and src[j] in (" ", "\t", "\r", "\n"):
                            if src[j] == "\n":
                                line_no += 1
                            j += 1
                        continue
                    if j + 1 < n:
                        esc_c = src[j + 1]
                        out.append({"n": "\n", "t": "\t", "r": "\r", '"': '"', "\\": "\\"}.get(esc_c, esc_c))
                        if esc_c == "\n":
                            line_no += 1
                        j += 2
                        continue
                if c == '"':
                    j += 1
                    break
                if c == "\n":
                    line_no += 1
                out.append(c)
                j += 1
            results.append((start_line, "".join(out)))
            i = j
            continue
        i += 1
    return results


def load_retail_audio_index(kotor_dir: Path | None) -> tuple[set[str], set[str], set[str]]:
    """Returns (english_speech_wavs, avo_alien_wavs, stream_sounds_wavs)."""
    english: set[str] = set()
    avo: set[str] = set()
    sounds: set[str] = set()
    if not kotor_dir or not kotor_dir.is_dir():
        return english, avo, sounds

    sv = kotor_dir / "StreamVoice"
    if sv.is_dir():
        for root, _, files in os.walk(sv):
            rel_parts = Path(root).relative_to(sv).parts
            is_avo = bool(rel_parts) and rel_parts[0].lower() == "avo"
            for fn in files:
                if fn.lower().endswith(".wav"):
                    stem = fn[:-4].lower()
                    if is_avo or stem.startswith("avo_"):
                        avo.add(stem)
                    else:
                        english.add(stem)

    ss = kotor_dir / "StreamSounds"
    if ss.is_dir():
        for _, _, files in os.walk(ss):
            for fn in files:
                if fn.lower().endswith(".wav"):
                    sounds.add(fn[:-4].lower())

    return english, avo, sounds


def load_git_tracked_files(repo: Path) -> set[str]:
    proc = subprocess.run(
        ["git", "-C", str(repo), "ls-files", "pack/", "assets/"],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        return set()
    return {line.strip().replace("\\", "/").lower() for line in proc.stdout.splitlines() if line.strip()}


def is_non_speech_sfx(resref: str, stream_sounds: set[str]) -> bool:
    low = resref.strip().lower()
    if not low:
        return True
    if low in NON_SPEECH_EXACT or low in stream_sounds:
        return True
    return any(low.startswith(p) for p in NON_SPEECH_SFX_PREFIXES)


def is_verbatim_vanilla_ond_dip(rel: str, resref: str, subtitle: str) -> bool:
    if not rel.endswith("onderon_diplomat.rs"):
        return False
    low = resref.lower()
    for vo, snippet in VERBATIM_VANILLA_OND_DIP_SNIPPETS:
        if low == vo and snippet in subtitle:
            return True
    return False


def split_top_level_args(call_body: str) -> list[str]:
    """Splits a comment-free Rust argument list on top-level commas, respecting strings/chars/nesting."""
    args: list[str] = []
    cur: list[str] = []
    depth = 0
    i = 0
    n = len(call_body)
    while i < n:
        nxt = _skip_rust_string_or_char(call_body, i)
        if nxt > i:
            cur.append(call_body[i:nxt])
            i = nxt
            continue
        ch = call_body[i]
        if ch in "([{":
            depth += 1
            cur.append(ch)
        elif ch in ")]}":
            if depth == 0:
                break
            depth -= 1
            cur.append(ch)
        elif ch == "," and depth == 0:
            args.append("".join(cur).strip())
            cur = []
        else:
            cur.append(ch)
        i += 1
    tail = "".join(cur).strip()
    if tail:
        args.append(tail)
    return args


def extract_rust_string_literal(expr: str) -> str | None:
    """Extracts a simple Rust double-quoted or raw string literal (including `\\\n` continuations)."""
    s = expr.strip()
    if not (s.startswith('"') or s.startswith('r"') or s.startswith('r#')):
        return None
    lits = extract_all_rust_string_literals(s)
    if len(lits) == 1:
        return lits[0][1]
    return None


def find_calls_by_names(prod_code: str, fn_names: tuple[str, ...]) -> list[dict]:
    """Finds all balanced calls to `fn_names` in comment-stripped, cfg-test-stripped Rust code."""
    helper_re = re.compile(
        r'\b(' + "|".join(re.escape(k) for k in fn_names) + r')\s*\('
    )
    results: list[dict] = []
    n = len(prod_code)
    # Build literal spans so we never match `voiced_entry(` inside a string literal!
    lit_spans: list[tuple[int, int]] = []
    idx = 0
    while idx < n:
        nxt = _skip_rust_string_or_char(prod_code, idx)
        if nxt > idx:
            lit_spans.append((idx, nxt))
            idx = nxt
        else:
            idx += 1

    span_ptr = 0
    for m in helper_re.finditer(prod_code):
        pos = m.start()
        while span_ptr < len(lit_spans) and lit_spans[span_ptr][1] <= pos:
            span_ptr += 1
        if span_ptr < len(lit_spans) and lit_spans[span_ptr][0] <= pos < lit_spans[span_ptr][1]:
            continue
        fn_name = m.group(1)
        prefix = prod_code[max(0, pos - 12) : pos]
        if re.search(r'\bfn\s+$', prefix):
            continue
        start_paren = m.end()
        depth = 1
        i = start_paren
        while i < n and depth > 0:
            nxt = _skip_rust_string_or_char(prod_code, i)
            if nxt > i:
                i = nxt
                continue
            ch = prod_code[i]
            if ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
            i += 1
        call_inner = prod_code[start_paren : max(start_paren, i - 1)]
        args = split_top_level_args(call_inner)
        line_no = prod_code.count("\n", 0, pos) + 1
        results.append({"fn": fn_name, "line": line_no, "args": args, "inner": call_inner})
    return results


def _unquote_git_path(raw_path: str) -> str:
    p = raw_path.strip()
    if len(p) >= 2 and p[0] == '"' and p[-1] == '"':
        p = p[1:-1].encode("utf-8").decode("unicode_escape")
    return p


def git_changed_and_untracked_files(repo: Path, base: str) -> tuple[list[Path], set[str]]:
    """Returns (all_changed_and_untracked_files, untracked_rel_paths) using `-uall`."""
    paths: set[str] = set()
    untracked: set[str] = set()

    cmd = ["git", "-C", str(repo), "diff", "--name-only", f"{base}..HEAD"]
    res = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if res.returncode == 0:
        for line in res.stdout.splitlines():
            p = _unquote_git_path(line)
            if p:
                paths.add(p)

    # `-uall` guarantees files inside brand-new untracked subdirectories are NEVER collapsed!
    st = subprocess.run(
        ["git", "-C", str(repo), "status", "--porcelain", "-uall"],
        capture_output=True,
        text=True,
        check=False,
    )
    if st.returncode == 0:
        for line in st.stdout.splitlines():
            if len(line) > 3:
                code = line[:2]
                p = line[3:].strip()
                if " -> " in p:
                    p = p.split(" -> ", 1)[1].strip()
                p = _unquote_git_path(p).replace("\\", "/")
                if p:
                    paths.add(p)
                    if code == "??":
                        untracked.add(p)

    resolved = [repo / p for p in sorted(paths) if (repo / p).is_file()]
    return resolved, untracked


def collect_registered_pr_tags(repo: Path) -> set[str]:
    """Collects lowercase `pr_*` object tags registered via `.tag =` / `tags.add` / `TAG_*` in `engine/`."""
    tags: set[str] = set()
    tag_re = re.compile(r'"(pr_[a-z0-9_]+)"', re.IGNORECASE)
    for sub in ("engine/sim/src", "engine/render/src"):
        root = repo / sub
        if not root.is_dir():
            continue
        for f in root.rglob("*.rs"):
            txt = f.read_text(encoding="utf-8", errors="replace")
            for line in txt.splitlines():
                if (
                    "tag" in line.lower()
                    or "TAG_" in line
                    or "spawn" in line.lower()
                    or "b\"pr_" in line.lower()
                ):
                    for m in tag_re.finditer(line):
                        tags.add(m.group(1).lower())
    return tags


def git_added_lines_by_file(repo: Path, base: str) -> dict[str, set[int]]:
    """Returns `{rel_path: {1-based added/modified line numbers}}` from `git diff -U0 <base>`."""
    added: dict[str, set[int]] = defaultdict(set)
    proc = subprocess.run(
        ["git", "-C", str(repo), "diff", "-U0", base, "--", "engine/", "tools/"],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    hunk_re = re.compile(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@")
    cur_file = ""
    for line in proc.stdout.splitlines():
        if line.startswith("+++ b/"):
            cur_file = _unquote_git_path(line[6:]).replace("\\", "/")
            continue
        m = hunk_re.match(line)
        if m and cur_file:
            start = int(m.group(1))
            count = int(m.group(2)) if m.group(2) is not None else 1
            for ln in range(start, start + count):
                added[cur_file].add(ln)
    return added


def git_newly_added_files(repo: Path, base: str) -> set[str]:
    """Returns relative paths of files newly created since `base` (committed or staged)."""
    proc = subprocess.run(
        ["git", "-C", str(repo), "diff", "--name-status", "--diff-filter=A", base],
        capture_output=True,
        text=True,
        check=False,
    )
    out: set[str] = set()
    if proc.returncode == 0:
        for line in proc.stdout.splitlines():
            parts = line.split("\t", 1)
            if len(parts) == 2:
                out.add(_unquote_git_path(parts[1]).replace("\\", "/"))
    return out


def scan_repo(repo: Path, base: str | None, kotor_dir: Path | None, delta: bool = False) -> dict:
    untracked_rels: set[str] = set()
    added_lines_map: dict[str, set[int]] = {}
    new_files: set[str] = set()
    if base:
        changed, untracked_rels = git_changed_and_untracked_files(repo, base)
        targets = [p for p in changed if p.suffix in {".rs", ".toml", ".py"}]
        if delta:
            added_lines_map = git_added_lines_by_file(repo, base)
            new_files = git_newly_added_files(repo, base) | untracked_rels
    else:
        targets = sorted(
            list((repo / "engine" / "sim" / "src").rglob("*.rs"))
            + list((repo / "engine" / "render" / "src").rglob("*.rs"))
            + list((repo / "engine" / "rules" / "src").rglob("*.rs"))
            + list((repo / "engine" / "anim" / "src").rglob("*.rs"))
        )

    retail_english, retail_avo, retail_sounds = load_retail_audio_index(kotor_dir)
    tracked_files = load_git_tracked_files(repo)
    registered_pr_tags = collect_registered_pr_tags(repo)

    findings: dict[str, list[dict]] = {
        "rule10_mismatched_retail_speech": [],
        "rule10_duplicate_pr_vo_subtitle": [],
        "rule10_untracked_or_missing_pr_vo": [],
        "rule10_banned_ai_vo": [],
        "rule10_bespoke_vo_tracked_ok": [],
        "rule10_retail_alien_avo_ok": [],
        "rule9_briefing_blockers": [],
        "rule9_verbose_console_advisories": [],
        "rule8_dead_speakers": [],
        "rule8_allow_dead_code": [],
        "rule8_missing_pack_assets": [],
        "rule5_overlong_pr_globals": [],
        "rule5_utf8_boms": [],
        "rule5_non_ascii_visible": [],
        "rule5_non_ascii_added": [],
    }

    # Check added diff lines for non-ASCII & #[allow(dead_code)] when --base is set.
    if base:
        diff_proc = subprocess.run(
            ["git", "-C", str(repo), "diff", "-U0", base, "--", "engine/", "tools/"],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )
        cur_file = ""
        for line in diff_proc.stdout.splitlines():
            if line.startswith("+++ b/"):
                cur_file = line[6:]
                continue
            if line.startswith("+") and not line.startswith("+++"):
                added = line[1:]
                if any(ord(ch) >= 128 for ch in added):
                    findings["rule5_non_ascii_added"].append(
                        {"file": cur_file, "text": added[:120]}
                    )
                if "#[allow(dead_code)]" in added and cur_file.endswith(".rs"):
                    findings["rule8_allow_dead_code"].append(
                        {"file": cur_file, "text": added.strip()[:120]}
                    )

    for path in targets:
        rel = str(path.relative_to(repo)).replace("\\", "/")
        raw = path.read_bytes()
        if raw.startswith(b"\xef\xbb\xbf"):
            findings["rule5_utf8_boms"].append({"file": rel})

        text = raw.decode("utf-8", errors="replace")

        # In `--base` mode, also enforce Rule 5 non-ASCII & Rule 8 #[allow(dead_code)] on brand-new
        # untracked files (which do not appear in `git diff`).
        if base and rel in untracked_rels:
            for idx, ln in enumerate(text.splitlines(), start=1):
                if any(ord(ch) >= 128 for ch in ln):
                    findings["rule5_non_ascii_added"].append(
                        {"file": rel, "line": idx, "text": ln[:120]}
                    )
                if path.suffix == ".rs" and "#[allow(dead_code)]" in ln:
                    findings["rule8_allow_dead_code"].append(
                        {"file": rel, "line": idx, "text": ln.strip()[:120]}
                    )

        if path.suffix != ".rs":
            continue

        # Strip comments and ONLY individual `#[cfg(test)]` items (preserving exact line numbers).
        no_comments = strip_rust_comments_preserve_lines(text)
        prod_text = strip_cfg_test_items_preserve_lines(no_comments)
        prod_lines = prod_text.splitlines()

        # 1. Per-line scans on production code
        for idx, line in enumerate(prod_lines, start=1):
            if not line.strip():
                continue

            # Rule 5: PR_* GLOBALVARS.res key length <= 21 ASCII bytes (ignore env vars & hash salts)
            win_ctx = "\n".join(prod_lines[max(0, idx - 3) : min(len(prod_lines), idx + 2)])
            if not ENV_OR_HASH_CTX_RE.search(win_ctx):
                for m in PR_GLOBAL_RE.finditer(line):
                    key = m.group(1)
                    if len(key) > 21:
                        findings["rule5_overlong_pr_globals"].append(
                            {"file": rel, "line": idx, "key": key, "len": len(key)}
                        )

            # Rule 8: Known dead custom speaker tags anywhere in production code
            for m in KNOWN_DEAD_SPEAKER_RE.finditer(line):
                findings["rule8_dead_speakers"].append(
                    {"file": rel, "line": idx, "speaker": m.group(1)}
                )

            # Rule 8: Referenced custom pack assets must exist on disk AND be git-tracked
            for m in CUSTOM_PACK_REF_RE.finditer(line):
                rel_asset = m.group(1)
                pack_rel = f"pack/{rel_asset}".lower()
                if pack_rel not in tracked_files or not (repo / pack_rel).is_file():
                    findings["rule8_missing_pack_assets"].append(
                        {
                            "file": rel,
                            "line": idx,
                            "asset": f"pack/{rel_asset}",
                            "tracked": pack_rel in tracked_files,
                            "on_disk": (repo / pack_rel).is_file(),
                        }
                    )

            # Rule 10d: Banned AI HK-47 voice clips
            if BANNED_HK47_RE.search(line):
                findings["rule10_banned_ai_vo"].append(
                    {"file": rel, "line": idx, "text": line.strip()[:140]}
                )

        # 2. String-literal-level Rule 9 checks (handles combined header+body AND `\\\n` continuations!)
        for lit_line, lit_val in extract_all_rust_string_literals(prod_text):
            stripped_val = lit_val.strip()
            if SYSTEM_BRIEFING_PREFIX_RE.match(stripped_val):
                if len(stripped_val) > 180 or stripped_val.count(".") >= 2 or "\n\n" in stripped_val:
                    findings["rule9_briefing_blockers"].append(
                        {
                            "file": rel,
                            "line": lit_line,
                            "len": len(stripped_val),
                            "preview": stripped_val.replace("\n", " ")[:140],
                        }
                    )
            elif stripped_val.startswith("[") and len(stripped_val) >= 280:
                findings["rule9_verbose_console_advisories"].append(
                    {
                        "file": rel,
                        "line": lit_line,
                        "len": len(stripped_val),
                        "preview": stripped_val.replace("\n", " ")[:140],
                    }
                )

        # 3. Multiline player-visible call non-ASCII check (catches rustfmt-wrapped calls!)
        for call in find_calls_by_names(prod_text, VISIBLE_TEXT_CALL_NAMES):
            for lit_off_line, lit_val in extract_all_rust_string_literals(call["inner"]):
                if any(ord(c) >= 128 for c in lit_val):
                    findings["rule5_non_ascii_visible"].append(
                        {
                            "file": rel,
                            "line": call["line"] + lit_off_line - 1,
                            "fn": call["fn"],
                            "text": lit_val[:120],
                        }
                    )

        # 4. Dialogue VO & Speaker Extraction (Positional Helpers + Struct Fields)
        file_pr_vo_uses: dict[str, list[tuple[int, str]]] = defaultdict(list)

        def classify_vo_binding(line_no: int, resref: str, subtitle: str) -> None:
            resref = resref.strip()
            if not resref:
                return
            low = resref.lower()
            if is_non_speech_sfx(low, retail_sounds):
                return
            if low.startswith("avo_") or low in retail_avo:
                findings["rule10_retail_alien_avo_ok"].append(
                    {"file": rel, "line": line_no, "sound": resref}
                )
                return
            if low.startswith("pr_"):
                file_pr_vo_uses[low].append((line_no, subtitle))
                bad_name = len(low) > 16 or not all(
                    ("a" <= c <= "z") or ("0" <= c <= "9") or c == "_" for c in low
                )
                wav_rel = f"pack/override/{low}.wav"
                lip_rel = f"pack/override/{low}.lip"
                mal_wav_rel = f"assets/malachor/voices/{low}.wav"
                mal_lip_rel = f"assets/malachor/voices/{low}.lip"
                tracked_ok = (
                    (wav_rel in tracked_files and lip_rel in tracked_files)
                    or (mal_wav_rel in tracked_files and mal_lip_rel in tracked_files)
                )
                disk_ok = (
                    ((repo / wav_rel).is_file() and (repo / lip_rel).is_file())
                    or ((repo / mal_wav_rel).is_file() and (repo / mal_lip_rel).is_file())
                )
                rec = {
                    "file": rel,
                    "line": line_no,
                    "sound": resref,
                    "tracked": tracked_ok,
                    "on_disk": disk_ok,
                    "bad_resref": bad_name,
                }
                if tracked_ok and disk_ok and not bad_name:
                    findings["rule10_bespoke_vo_tracked_ok"].append(rec)
                else:
                    findings["rule10_untracked_or_missing_pr_vo"].append(rec)
                return

            if is_verbatim_vanilla_ond_dip(rel, resref, subtitle):
                return

            findings["rule10_mismatched_retail_speech"].append(
                {
                    "file": rel,
                    "line": line_no,
                    "sound": resref,
                    "in_retail_streamvoice": low in retail_english,
                    "subtitle": subtitle[:100],
                }
            )

        seen_lines_vo: set[tuple[int, str]] = set()
        for call in find_calls_by_names(prod_text, tuple(POSITIONAL_VO_HELPERS.keys())):
            text_idx, vo_idx, spk_idx = POSITIONAL_VO_HELPERS[call["fn"]]
            args = call["args"]
            line_no = call["line"]

            # Rule 8: Dead custom `pr_*` speaker tag check
            if spk_idx is not None and spk_idx < len(args):
                spk = extract_rust_string_literal(args[spk_idx])
                if spk:
                    spk_low = spk.lower()
                    is_dead = spk_low in KNOWN_DEAD_SPEAKERS or (
                        spk_low.startswith("pr_") and spk_low not in registered_pr_tags
                    )
                    if is_dead and not any(
                        d["file"] == rel and d["line"] == line_no and d["speaker"] == spk
                        for d in findings["rule8_dead_speakers"]
                    ):
                        findings["rule8_dead_speakers"].append(
                            {"file": rel, "line": line_no, "speaker": spk}
                        )

            subtitle = ""
            if text_idx is not None and text_idx < len(args):
                lit = extract_rust_string_literal(args[text_idx])
                subtitle = lit if lit is not None else args[text_idx][:80]

            if vo_idx < len(args):
                vo = extract_rust_string_literal(args[vo_idx])
                if vo:
                    seen_lines_vo.add((line_no, vo.lower()))
                    classify_vo_binding(line_no, vo, subtitle)

        # 4b. Struct/field sound bindings + named `pr_*_vo_*` constants
        for idx, line in enumerate(prod_lines, start=1):
            if not line.strip():
                continue
            ctx = " ".join(
                l.strip() for l in prod_lines[max(0, idx - 3) : min(len(prod_lines), idx + 2)]
            )
            for pat in STRUCT_SOUND_PATTERNS:
                for m in pat.finditer(line):
                    vo = m.group(1).strip()
                    if not vo or (idx, vo.lower()) in seen_lines_vo:
                        continue
                    if "Call::OneShot" in ctx or "sound_calls::push" in ctx:
                        continue
                    seen_lines_vo.add((idx, vo.lower()))
                    classify_vo_binding(idx, vo, ctx[:120])
            for m in PR_VO_CONST_RE.finditer(line):
                vo = m.group(1).strip()
                if vo and (idx, vo.lower()) not in seen_lines_vo:
                    seen_lines_vo.add((idx, vo.lower()))
                    classify_vo_binding(idx, vo, ctx[:120])

        # 4c. Rule 10c: Duplicate `pr_*` spoken ResRef bound to > 1 distinct subtitle in same module
        for vo_low, uses in sorted(file_pr_vo_uses.items()):
            distinct_subs: dict[str, list[int]] = {}
            for ln, sub in uses:
                norm = " ".join(sub.split())
                distinct_subs.setdefault(norm, []).append(ln)
            if len(distinct_subs) > 1:
                findings["rule10_duplicate_pr_vo_subtitle"].append(
                    {
                        "file": rel,
                        "sound": vo_low,
                        "bindings": len(uses),
                        "distinct_subtitles": len(distinct_subs),
                        "lines": [ln for ln, _ in uses],
                    }
                )

    baseline_debt: dict[str, list[dict]] = {k: [] for k in findings}
    if delta and base:
        # Partition findings on touched legacy files into NEW regressions vs PRE-EXISTING BASELINE DEBT.
        def is_new_finding(key: str, item: dict) -> bool:
            if key in ("rule5_non_ascii_added", "rule8_allow_dead_code"):
                return True
            rel_f = item.get("file", "")
            if rel_f in new_files:
                return True
            ln_set = added_lines_map.get(rel_f, set())
            if key == "rule5_utf8_boms":
                return 1 in ln_set
            if key == "rule10_duplicate_pr_vo_subtitle":
                return any(ln in ln_set for ln in item.get("lines", []))
            ln = item.get("line")
            if isinstance(ln, int):
                # Allow +/-1 line tolerance for multi-line helper calls whose opening line moved.
                return (ln in ln_set) or ((ln + 1) in ln_set)
            return True

        filtered: dict[str, list[dict]] = {}
        for k, items in findings.items():
            if k in ("rule10_bespoke_vo_tracked_ok", "rule10_retail_alien_avo_ok"):
                filtered[k] = items
                continue
            kept: list[dict] = []
            for item in items:
                if is_new_finding(k, item):
                    kept.append(item)
                else:
                    baseline_debt[k].append(item)
            filtered[k] = kept
        findings = filtered

    return {
        "repo": str(repo),
        "base": base or "FULL_SCAN",
        "delta": bool(delta and base),
        "kotor_index_loaded": bool(retail_english or retail_avo),
        "files_scanned": len(targets),
        "counts": {k: len(v) for k, v in findings.items()},
        "baseline_debt_counts": {k: len(v) for k, v in baseline_debt.items()},
        "findings": findings,
        "baseline_debt": baseline_debt,
    }


def main() -> int:
    ap = argparse.ArgumentParser(description="Project Redemption Chief QA Gate (Rules 5, 8, 9 & 10)")
    ap.add_argument("--repo", default=".", help="Worktree root to audit (read-only)")
    ap.add_argument("--base", default=None, help="Git base ref to audit changed files only")
    ap.add_argument(
        "--delta",
        action="store_true",
        help="With --base, separate NEW regressions on touched lines from pre-existing baseline debt",
    )
    ap.add_argument(
        "--kotor-dir",
        default=str(DEFAULT_KOTOR_DIR),
        help="Retail KOTOR II directory for ground-truth StreamVoice/StreamSounds index",
    )
    ap.add_argument("--json", dest="json_out", default=None, help="Optional JSON report path")
    ap.add_argument(
        "--strict",
        action="store_true",
        help="Exit 1 on any Rule 5 / 8 / 9 / 10 hard blocker",
    )
    args = ap.parse_args()

    repo = Path(args.repo).resolve()
    kotor_dir = Path(args.kotor_dir) if args.kotor_dir else None
    report = scan_repo(repo, args.base, kotor_dir, delta=args.delta)
    c = report["counts"]
    debt_total = sum(
        report["baseline_debt_counts"][k]
        for k in (
            "rule10_mismatched_retail_speech",
            "rule10_untracked_or_missing_pr_vo",
            "rule10_duplicate_pr_vo_subtitle",
            "rule10_banned_ai_vo",
            "rule9_briefing_blockers",
            "rule8_dead_speakers",
            "rule8_allow_dead_code",
            "rule8_missing_pack_assets",
            "rule5_overlong_pr_globals",
            "rule5_utf8_boms",
            "rule5_non_ascii_visible",
            "rule5_non_ascii_added",
        )
    )
    mode_tag = f"{report['base']} DELTA" if report["delta"] else report["base"]

    print(
        f"=== Project Redemption Chief QA Audit ({mode_tag}, "
        f"{report['files_scanned']} files, retail_index={report['kotor_index_loaded']}) ==="
    )
    if report["delta"] and debt_total > 0:
        print(f"  (Filtered {debt_total} pre-existing baseline-debt items on untouched legacy lines)")
    print(f"  Rule 10a Mismatched Retail Speech : {c['rule10_mismatched_retail_speech']}  [BLOCKER]")
    print(f"  Rule 10b Untracked/Missing PR VO  : {c['rule10_untracked_or_missing_pr_vo']}  [BLOCKER]")
    print(f"  Rule 10c Duplicate PR VO Subtitle : {c['rule10_duplicate_pr_vo_subtitle']}  [BLOCKER]")
    print(f"  Rule 10d Banned AI VO (hk47)      : {c['rule10_banned_ai_vo']}  [BLOCKER]")
    print(f"  Rule 10  Tracked Bespoke VO OK    : {c['rule10_bespoke_vo_tracked_ok']}")
    print(f"  Rule 10  Retail Alien AVO OK      : {c['rule10_retail_alien_avo_ok']}")
    print(f"  Rule 9   System Briefing Blockers : {c['rule9_briefing_blockers']}  [BLOCKER]")
    print(f"  Rule 9   Verbose Console Advisory : {c['rule9_verbose_console_advisories']}")
    print(f"  Rule 8   Dead Speaker Tags        : {c['rule8_dead_speakers']}  [BLOCKER]")
    print(f"  Rule 8   #[allow(dead_code)]      : {c['rule8_allow_dead_code']}  [BLOCKER]")
    print(f"  Rule 8   Missing Pack Assets      : {c['rule8_missing_pack_assets']}  [BLOCKER]")
    print(f"  Rule 5   Overlong PR_* Globals    : {c['rule5_overlong_pr_globals']}  [BLOCKER]")
    print(f"  Rule 5   UTF-8 BOMs               : {c['rule5_utf8_boms']}  [BLOCKER]")
    print(f"  Rule 5   Non-ASCII Visible Text   : {c['rule5_non_ascii_visible']}  [BLOCKER]")
    print(f"  Rule 5   Non-ASCII Added Lines    : {c['rule5_non_ascii_added']}  [BLOCKER]")

    for key in (
        "rule10_mismatched_retail_speech",
        "rule10_duplicate_pr_vo_subtitle",
        "rule10_untracked_or_missing_pr_vo",
        "rule10_banned_ai_vo",
        "rule9_briefing_blockers",
        "rule8_dead_speakers",
        "rule8_allow_dead_code",
        "rule8_missing_pack_assets",
        "rule5_overlong_pr_globals",
        "rule5_utf8_boms",
        "rule5_non_ascii_visible",
        "rule5_non_ascii_added",
    ):
        items = report["findings"][key]
        if items:
            print(f"\n--- {key} ({len(items)}) ---")
            for item in items[:30]:
                print(" ", item)
            if len(items) > 30:
                print(f"  ... ({len(items) - 30} more)")

    if args.json_out:
        out_p = Path(args.json_out)
        out_p.parent.mkdir(parents=True, exist_ok=True)
        out_p.write_text(json.dumps(report, indent=2), encoding="ascii")

    blockers = (
        c["rule10_mismatched_retail_speech"]
        + c["rule10_untracked_or_missing_pr_vo"]
        + c["rule10_duplicate_pr_vo_subtitle"]
        + c["rule10_banned_ai_vo"]
        + c["rule9_briefing_blockers"]
        + c["rule8_dead_speakers"]
        + c["rule8_allow_dead_code"]
        + c["rule8_missing_pack_assets"]
        + c["rule5_overlong_pr_globals"]
        + c["rule5_utf8_boms"]
        + c["rule5_non_ascii_visible"]
        + c["rule5_non_ascii_added"]
    )
    if args.strict and blockers > 0:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
