"""Idempotently register the 7 Teras Kasi unarmed strikes (plus rk_echo_stagger if
absent) into a pack directory's TOML manifests:
  - <pack>/movesets/redeemed_combat.toml
  - <pack>/patches/animations.patch.toml
  - <pack>/redeemed_anim.toml

Pure ASCII, zero UTF-8 BOM, zero mutation of existing [models] or prior clip rows.
"""
from __future__ import annotations

import argparse
from pathlib import Path


ECHO_STAGGER_MOVESET = """
# --- Wave 5 Custom Echo Stagger Reaction (KNOCKBACK priority) ---

[clip."rk_echo_stagger"]
tempo = 1.0
buffer_crossfade_s = 0.040
recovery_crossfade_s = 0.140
time_buffer_s = 0.150
cancel_dodge = [0.74, 1.00]
cancel_move = [0.87, 1.00]
root_motion = { mode = "rootdummy" }
priority = { priority = 10, overridden_by = 1000, type_id = 0x8000, blocked_by = 0x6000 }
"""


TERAS_KASI_MOVESET = """
# --- Wave 7 Teras Kasi Unarmed Expansion (7 Damage-Timed Martial Strikes, tempo = 1.0) ---

[clip."rk_tk_shinkick"]
tempo = 1.0
hitstop_ms = 38
buffer_crossfade_s = 0.040
recovery_crossfade_s = 0.095
time_buffer_s = 0.190
cancel_dodge = [0.62, 1.00]
cancel_combo = [0.62, 1.00]
cancel_parry = [0.62, 1.00]
cancel_guard = [0.62, 1.00]
cancel_move = [0.78, 1.00]
root_motion = { mode = "rootdummy" }
priority = { priority = 30, overridden_by = 1000, type_id = 0x0800, blocked_by = 0x2000 }

[clip."rk_tk_lowknee"]
tempo = 1.0
hitstop_ms = 50
buffer_crossfade_s = 0.040
recovery_crossfade_s = 0.100
time_buffer_s = 0.200
cancel_dodge = [0.66, 1.00]
cancel_combo = [0.66, 1.00]
cancel_parry = [0.66, 1.00]
cancel_guard = [0.66, 1.00]
cancel_move = [0.80, 1.00]
root_motion = { mode = "rootdummy" }
priority = { priority = 30, overridden_by = 1000, type_id = 0x0800, blocked_by = 0x2000 }

[clip."rk_tk_legkick"]
tempo = 1.0
hitstop_ms = 58
buffer_crossfade_s = 0.040
recovery_crossfade_s = 0.100
time_buffer_s = 0.208
cancel_dodge = [0.69, 1.00]
cancel_combo = [0.69, 1.00]
cancel_parry = [0.69, 1.00]
cancel_move = [0.82, 1.00]
root_motion = { mode = "rootdummy" }
priority = { priority = 30, overridden_by = 1000, type_id = 0x0800, blocked_by = 0x2000 }

[clip."rk_tk_highknee"]
tempo = 1.0
hitstop_ms = 68
buffer_crossfade_s = 0.040
recovery_crossfade_s = 0.105
time_buffer_s = 0.208
cancel_dodge = [0.68, 1.00]
cancel_combo = [0.68, 1.00]
cancel_parry = [0.68, 1.00]
cancel_move = [0.82, 1.00]
root_motion = { mode = "rootdummy" }
priority = { priority = 30, overridden_by = 1000, type_id = 0x0800, blocked_by = 0x2000 }

[clip."rk_tk_highkick"]
tempo = 1.0
hitstop_ms = 78
buffer_crossfade_s = 0.045
recovery_crossfade_s = 0.110
time_buffer_s = 0.215
cancel_dodge = [0.70, 1.00]
cancel_combo = [0.70, 1.00]
cancel_parry = [0.70, 1.00]
cancel_move = [0.84, 1.00]
root_motion = { mode = "rootdummy" }
priority = { priority = 30, overridden_by = 1000, type_id = 0x0800, blocked_by = 0x2000 }

[clip."rk_tk_jumpknee"]
tempo = 1.0
hitstop_ms = 92
buffer_crossfade_s = 0.045
recovery_crossfade_s = 0.115
time_buffer_s = 0.220
cancel_dodge = [0.73, 1.00]
cancel_combo = [0.73, 1.00]
cancel_move = [0.86, 1.00]
root_motion = { mode = "rootdummy" }
priority = { priority = 30, overridden_by = 1000, type_id = 0x0800, blocked_by = 0x2000 }

[clip."rk_tk_superman"]
tempo = 1.0
hitstop_ms = 105
buffer_crossfade_s = 0.045
recovery_crossfade_s = 0.120
time_buffer_s = 0.225
cancel_dodge = [0.75, 1.00]
cancel_combo = [0.75, 1.00]
cancel_move = [0.88, 1.00]
root_motion = { mode = "rootdummy" }
priority = { priority = 30, overridden_by = 1000, type_id = 0x0800, blocked_by = 0x2000 }
"""


ANIM_PATCH_ROWS = [
    (
        "rk_echo_stagger",
        1934,
        '[[upsert_row]]\n'
        'row = 1934\n'
        'label = "1934"\n'
        'cells = { name = "rk_echo_stagger", description = "RK_Echo_Stagger", stationary = "1", pause = "0", '
        'walking = "0", running = "0", looping = "0", fireforget = "1", overlay = "0", playoutofplace = "0", '
        'dialog = "0", damage = "1", parry = "0", dodge = "0", attack = "0", hideequippeditems = "0" }\n',
    ),
    (
        "rk_tk_shinkick",
        1935,
        '[[upsert_row]]\n'
        'row = 1935\n'
        'label = "1935"\n'
        'cells = { name = "rk_tk_shinkick", description = "RK_TK_ShinKick", stationary = "1", pause = "0", '
        'walking = "0", running = "0", looping = "0", fireforget = "1", overlay = "0", playoutofplace = "0", '
        'dialog = "0", damage = "0", parry = "0", dodge = "0", attack = "1", hideequippeditems = "0" }\n',
    ),
    (
        "rk_tk_lowknee",
        1936,
        '[[upsert_row]]\n'
        'row = 1936\n'
        'label = "1936"\n'
        'cells = { name = "rk_tk_lowknee", description = "RK_TK_LowKnee", stationary = "1", pause = "0", '
        'walking = "0", running = "0", looping = "0", fireforget = "1", overlay = "0", playoutofplace = "0", '
        'dialog = "0", damage = "0", parry = "0", dodge = "0", attack = "1", hideequippeditems = "0" }\n',
    ),
    (
        "rk_tk_legkick",
        1937,
        '[[upsert_row]]\n'
        'row = 1937\n'
        'label = "1937"\n'
        'cells = { name = "rk_tk_legkick", description = "RK_TK_LegKick", stationary = "1", pause = "0", '
        'walking = "0", running = "0", looping = "0", fireforget = "1", overlay = "0", playoutofplace = "0", '
        'dialog = "0", damage = "0", parry = "0", dodge = "0", attack = "1", hideequippeditems = "0" }\n',
    ),
    (
        "rk_tk_highknee",
        1938,
        '[[upsert_row]]\n'
        'row = 1938\n'
        'label = "1938"\n'
        'cells = { name = "rk_tk_highknee", description = "RK_TK_HighKnee", stationary = "1", pause = "0", '
        'walking = "0", running = "0", looping = "0", fireforget = "1", overlay = "0", playoutofplace = "0", '
        'dialog = "0", damage = "0", parry = "0", dodge = "0", attack = "1", hideequippeditems = "0" }\n',
    ),
    (
        "rk_tk_highkick",
        1939,
        '[[upsert_row]]\n'
        'row = 1939\n'
        'label = "1939"\n'
        'cells = { name = "rk_tk_highkick", description = "RK_TK_HighKick", stationary = "1", pause = "0", '
        'walking = "0", running = "0", looping = "0", fireforget = "1", overlay = "0", playoutofplace = "0", '
        'dialog = "0", damage = "0", parry = "0", dodge = "0", attack = "1", hideequippeditems = "0" }\n',
    ),
    (
        "rk_tk_jumpknee",
        1940,
        '[[upsert_row]]\n'
        'row = 1940\n'
        'label = "1940"\n'
        'cells = { name = "rk_tk_jumpknee", description = "RK_TK_JumpKnee", stationary = "1", pause = "0", '
        'walking = "0", running = "0", looping = "0", fireforget = "1", overlay = "0", playoutofplace = "0", '
        'dialog = "0", damage = "0", parry = "0", dodge = "0", attack = "1", hideequippeditems = "0" }\n',
    ),
    (
        "rk_tk_superman",
        1941,
        '[[upsert_row]]\n'
        'row = 1941\n'
        'label = "1941"\n'
        'cells = { name = "rk_tk_superman", description = "RK_TK_Superman", stationary = "1", pause = "0", '
        'walking = "0", running = "0", looping = "0", fireforget = "1", overlay = "0", playoutofplace = "0", '
        'dialog = "0", damage = "0", parry = "0", dodge = "0", attack = "1", hideequippeditems = "0" }\n',
    ),
]


def patch_moveset_toml(path: Path) -> bool:
    text = path.read_text(encoding="utf-8")
    changed = False
    anchor = "# ============================================================================\n# 6. Lightsaber Form Moveset Bindings"
    insert = ""
    if '[clip."rk_echo_stagger"]' not in text:
        insert += ECHO_STAGGER_MOVESET
    if '[clip."rk_tk_shinkick"]' not in text:
        insert += TERAS_KASI_MOVESET
    if insert:
        if anchor in text:
            text = text.replace(anchor, insert.lstrip("\n") + "\n" + anchor, 1)
        else:
            text = text.rstrip("\n") + "\n" + insert
        path.write_text(text.replace("\r\n", "\n"), encoding="utf-8")
        changed = True
    return changed


def patch_animations_patch_toml(path: Path) -> bool:
    text = path.read_text(encoding="utf-8")
    additions = []
    for name, _row, block in ANIM_PATCH_ROWS:
        if f'name = "{name}"' not in text:
            additions.append(block)
    if not additions:
        return False
    out = text.rstrip("\n") + "\n\n" + "\n".join(additions)
    path.write_text(out.replace("\r\n", "\n"), encoding="utf-8")
    return True


def patch_redeemed_anim_toml(path: Path) -> bool:
    text = path.read_text(encoding="utf-8")
    if "rk_tk_superman" in text:
        return False
    marker = "#   - 6 Distinct Form III Soresu & Form VII Juyo Moves:"
    tk_comment = (
        "#   - 1 Custom Echo Stagger Hit Reaction: rk_echo_stagger\n"
        "#   - 7 Teras Kasi Unarmed Expansion Strikes (damage-timed 16f..28f):\n"
        "#       rk_tk_shinkick, rk_tk_lowknee, rk_tk_legkick, rk_tk_highknee,\n"
        "#       rk_tk_highkick, rk_tk_jumpknee, rk_tk_superman\n"
    )
    updated = text.replace("141-Clip AAA Combat Animation Pack", "149-Clip AAA Combat Animation Pack")
    updated = updated.replace("(`141 clips`)", "(`149 clips`)")
    if marker in updated:
        idx = updated.find(marker)
        end_line = updated.find("\n", idx)
        next_line_end = updated.find("\n", end_line + 1)
        updated = updated[: next_line_end + 1] + tk_comment + updated[next_line_end + 1 :]
    else:
        updated = tk_comment + updated
    # Preserve pure ASCII (replace any em-dash in copied header if present)
    updated = updated.replace("\u2014", "-")
    path.write_text(updated.replace("\r\n", "\n"), encoding="utf-8")
    return True


def main() -> None:
    ap = argparse.ArgumentParser(description="Idempotently patch pack TOMLs for Teras Kasi 7-strike expansion.")
    ap.add_argument("--pack-dir", required=True, help="Target pack/ directory containing redeemed_anim.toml")
    args = ap.parse_args()
    pack = Path(args.pack_dir)
    if not pack.is_dir():
        raise SystemExit(f"pack dir not found: {pack}")
    c1 = patch_moveset_toml(pack / "movesets" / "redeemed_combat.toml")
    c2 = patch_animations_patch_toml(pack / "patches" / "animations.patch.toml")
    c3 = patch_redeemed_anim_toml(pack / "redeemed_anim.toml")
    print(f"[TOML] movesets={c1} animations_patch={c2} manifest={c3} in {pack}")


if __name__ == "__main__":
    main()
