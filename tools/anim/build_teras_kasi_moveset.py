"""Author and export the 7 Teras Kasi unarmed strike animations into `s_redeemed_combat.{mdl,mdx}`.

Uses the existing V20 Project Redemption IK + 15-bone world-space PMBIM cloth
pipeline read-only from `C:\\Users\\Jack\\reports\\combat-engine\\work\\anim-v2\\`
plus `tools/anim/build_echo_stagger.py` so `--full` preserves all 141 V20 clips
and `rk_echo_stagger` (#142) untouched while adding the 7 new Teras Kasi clips
(#143..#149, 149 clips total).

All 7 clips scale monotonically in windup, duration, active window, and hitstop
proportionally with their damage/heft tier:
  1. `rk_tk_shinkick`  (16f / 0.533s) - Fast low oblique shin strike / stop-kick
  2. `rk_tk_lowknee`   (18f / 0.600s) - Sharp close-range clinch knee to abdomen/ribs
  3. `rk_tk_legkick`   (20f / 0.667s) - Explosive low Thai/Echani roundhouse leg kick
  4. `rk_tk_highknee`  (22f / 0.733s) - Rising explosive knee to solar plexus/chin
  5. `rk_tk_highkick`  (24f / 0.800s) - Athletic head-height roundhouse whip kick
  6. `rk_tk_jumpknee`  (26f / 0.867s) - Airborne step-up flying knee
  7. `rk_tk_superman`  (28f / 0.933s) - Jumping Superman punch (lead-leg knee feint ->
                                        whip lead leg straight back mid-air + right cross)

Modes (pass after `--` to Blender 4.5 CPU-only `-t 4`):
  --solo --out-mdl <solo.mdl> [--clips name1,name2] [--out-glb-dir <dir>]
      Fast iteration mode: solves only the requested Teras Kasi clip(s), prints
      biomechanical diagnostics, exports a solo `.mdl`/`.mdx` for `anim_interpret --strict`,
      and optionally exports unarmed rigged PMBIM `.glb` files for `meshscope`.

  --full --out-mdl <pack/s_redeemed_combat.mdl> [--out-glb-dir <dir>]
      Full 149-clip export preserving all 141 V20 clips + `rk_echo_stagger` (#142)
      and appending all 7 Teras Kasi unarmed strikes (#143..#149).
"""
import argparse
import math
import os
import sys
import time

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
V2_DIR = r'C:\Users\Jack\reports\combat-engine\work\anim-v2'
TOOLS_DIR = r'C:\Users\Jack\reports\combat-engine\tools'
REF_DIR = os.path.join(V2_DIR, 'ref_models')

for p in (SCRIPT_DIR, V2_DIR, TOOLS_DIR):
    if p not in sys.path:
        sys.path.insert(0, p)

import bpy
from mathutils import Vector

import author_v2
import bl_common as C
import build_echo_stagger
import ik_solver_v2
from spline_tracks import sample_clip_poses

S = 1.060  # Male PMBIM authoring scale relative to canonical s_female02


def w2l(wx, wy, wz, root_yaw_deg):
    """Convert desired world offset/direction `(wx, wy, wz)` into root-yaw-local coords."""
    r = math.radians(root_yaw_deg)
    c, s = math.cos(r), math.sin(r)
    return (wx * c + wy * s, -wx * s + wy * c, wz)


def _merge(base, over):
    out = {}
    for k, v in base.items():
        out[k] = dict(v) if isinstance(v, dict) else v
    for k, v in over.items():
        if isinstance(v, dict) and isinstance(out.get(k), dict):
            d = dict(out[k])
            d.update(v)
            out[k] = d
        else:
            out[k] = v
    return out


def _shifted(guard, dx_pm=0.0, dy_pm=0.0):
    g = _merge(guard, {})
    rx, ry, rz = g['root_pos']
    g['root_pos'] = (rx + dx_pm, ry + dy_pm, rz)
    if not g.get('local_feet', False):
        lx, ly = g['lfoot']['xy']
        rx_f, ry_f = g['rfoot']['xy']
        g['lfoot'] = _merge(g['lfoot'], {'xy': (lx + dx_pm, ly + dy_pm)})
        g['rfoot'] = _merge(g['rfoot'], {'xy': (rx_f + dx_pm, ry_f + dy_pm)})
    return g


# Shared athletic orthodox unarmed martial guard anchor (matches `rk_stance_unarmed` 1:1!)
UA_GUARD = {
    'local_feet': False,
    'local_arms': True,
    'root_pos': (0.00, 0.00, -0.105),
    'root_yaw': -24.0,
    'root_pitch': -5.5,
    'root_roll': 0.0,
    'pelvis': (2.0, 0.0, -4.0),
    'torso': (-5.0, 0.0, 6.0),
    'chest': (-4.0, 1.0, 8.0),
    'rcollar': (3.0, 8.0),
    'lcollar': (4.0, 10.0),
    'head_world_yaw': 0.0,
    'head_world_pitch': -7.0,
    'head_world_roll': 1.5,
    'lfoot': {'xy': (-0.26, +0.32), 'yaw': 8.0, 'heel_lift': 4.0, 'lift_z': 0.0},
    'rfoot': {'xy': (+0.28, -0.30), 'yaw': -36.0, 'heel_lift': 12.0, 'lift_z': 0.0},
    'larm': {
        'two_hand': False,
        'pos': w2l(-0.16, +0.44, 1.38, -24.0),
        'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0),
        'fist_align': True,
        'pronate': 24.0,
    },
    'rarm': {
        'pos': w2l(+0.18, +0.26, 1.34, -24.0),
        'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0),
        'fist_align': True,
        'pronate': 10.0,
    },
    'rfingers': 'fist',
    'lfingers': 'fist',
}


def build_rk_tk_shinkick():
    """1. Teras Kasi Shin Strike (`rk_tk_shinkick`, 16f / 0.533s, Light tier).

    Fast, crisp Savate/JKD/Teras Kasi oblique low lead-leg snap kick/scrape to the
    opponent's shin/lower knee:
      - f0->f2: Weight shifts briskly onto planted rear foot, hips open early,
                lead left knee chambers sharply while hands hold tight guard.
      - f4->f5->f7 (`hit_on@4`, `hit@5`, `hit_off@7`): Unmistakable sharp low oblique
                snap kick (`z = 0.34..0.38m`, extended `+0.80m` forward!) scraping across
                opponent's shin with smooth C2 deceleration into grounded plant at f9.
      - f9 (`cc:combo`, `cc:dodge`): Crisp grounded forward plant -> balanced `UA_GUARD`.
    """
    N = 16
    dy = 0.18 * S
    g0 = UA_GUARD
    gN = _shifted(UA_GUARD, dy_pm=dy)
    r_piv = (+0.26, -0.24)
    beats = [
        (0, g0),
        (2, _merge(g0, {
            'ease': 'catmull',
            'root_pos': (+0.05, dy * 0.16, -0.118),
            'root_yaw': -48.0,
            'root_pitch': +3.5,
            'root_roll': +5.0,
            'pelvis': (4.5, +4.0, -16.0),
            'torso': (-2.0, +2.0, +6.0),
            'chest': (-1.5, +2.0, +8.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.0,
            'head_world_roll': -2.0,
            'rfoot': {'airborne': False, 'xy': r_piv, 'yaw': -56.0, 'heel_lift': 8.0, 'lift_z': 0.0},
            'lfoot': {
                'airborne': True,
                'pos': (-0.26, +0.24, 0.40),
                'knee_pole': (-0.24, +0.96, +0.16),
                'ankle_pitch': -16.0,
                'ankle_roll': -14.0,
                'toe_pitch': -6.0,
                'max_stretch': 0.96,
            },
            'larm': {'pos': w2l(-0.22, +0.34, 1.36, -48.0), 'elbow_pole': w2l(-0.56, -0.26, -0.78, -48.0), 'pronate': 20.0},
            'rarm': {'pos': w2l(+0.18, +0.24, 1.38, -48.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -48.0), 'pronate': 10.0},
        })),
        (4, _merge(g0, {
            # Whip launch (`hit_on@4`): lead foot fires low-oblique into inner-left edge of opponent's shin!
            'ease': 'catmull',
            'root_pos': (+0.04, dy * 0.46, -0.106),
            'root_yaw': -62.0,
            'root_pitch': +6.5,
            'root_roll': +7.5,
            'pelvis': (6.5, +6.0, -22.0),
            'torso': (-1.0, +3.0, +8.0),
            'chest': (-1.0, +3.0, +10.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.0,
            'head_world_roll': -4.0,
            'rfoot': {'airborne': False, 'xy': r_piv, 'yaw': -66.0, 'heel_lift': 12.0, 'lift_z': 0.0},
            'lfoot': {
                'airborne': True,
                'pos': (-0.20, dy * 0.46 + 0.56, 0.37),
                'knee_pole': (-0.16, +0.97, +0.16),
                'ankle_pitch': -14.0,
                'ankle_roll': -18.0,
                'toe_pitch': -6.0,
                'max_stretch': 0.972,
            },
            'larm': {'pos': w2l(-0.28, +0.22, 1.26, -62.0), 'elbow_pole': w2l(-0.62, -0.38, -0.68, -62.0), 'pronate': 18.0},
            'rarm': {'pos': w2l(+0.18, +0.24, 1.40, -62.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -62.0), 'pronate': 10.0},
        })),
        (5, _merge(g0, {
            # Peak crisp oblique shin kick impact (`hit@5`, `hs:38`): curved lateral oblique arc keeps
            # continuous tangential speed across the shin (ZERO 1D turnaround velocity cliff!)
            'ease': 'catmull',
            'root_pos': (+0.03, dy * 0.62, -0.100),
            'root_yaw': -70.0,
            'root_pitch': +8.5,
            'root_roll': +9.0,
            'pelvis': (7.0, +7.0, -24.0),
            'torso': (-1.0, +3.0, +10.0),
            'chest': (-0.5, +3.0, +12.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.5,
            'head_world_roll': -5.0,
            'rfoot': {'airborne': False, 'xy': r_piv, 'yaw': -72.0, 'heel_lift': 14.0, 'lift_z': 0.0},
            'lfoot': {
                'airborne': True,
                'pos': (+0.06, dy * 0.62 + 0.78, 0.35),
                'knee_pole': (+0.10, +0.98, +0.16),
                'ankle_pitch': -12.0,
                'ankle_roll': -20.0,
                'toe_pitch': -4.0,
                'max_stretch': 0.978,
            },
            'larm': {'pos': w2l(-0.30, +0.16, 1.22, -70.0), 'elbow_pole': w2l(-0.62, -0.44, -0.65, -70.0), 'pronate': 16.0},
            'rarm': {'pos': w2l(+0.18, +0.24, 1.41, -70.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -70.0), 'pronate': 10.0},
        })),
        (6, _merge(g0, {
            # Curved lateral scrape follow-through (`x=+0.20`) maintaining silky speed through apex!
            'ease': 'catmull',
            'root_pos': (+0.025, dy * 0.72, -0.106),
            'root_yaw': -60.0,
            'root_pitch': +5.5,
            'root_roll': +6.5,
            'pelvis': (5.5, +5.0, -18.0),
            'torso': (-1.8, +2.2, +9.0),
            'chest': (-1.2, +2.2, +11.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.8,
            'head_world_roll': -3.0,
            'rfoot': {'airborne': False, 'xy': r_piv, 'yaw': -64.0, 'heel_lift': 12.0, 'lift_z': 0.0},
            'lfoot': {
                'airborne': True,
                'pos': (+0.20, dy * 0.72 + 0.68, 0.32),
                'knee_pole': (+0.20, +0.96, +0.16),
                'ankle_pitch': -16.0,
                'ankle_roll': -12.0,
                'toe_pitch': -6.0,
                'max_stretch': 0.968,
            },
            'larm': {'pos': w2l(-0.26, +0.24, 1.27, -60.0), 'elbow_pole': w2l(-0.59, -0.36, -0.72, -60.0), 'pronate': 18.0},
            'rarm': {'pos': w2l(+0.18, +0.25, 1.40, -60.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -60.0), 'pronate': 10.0},
        })),
        (7, _merge(g0, {
            # Smooth arcing retraction (`hit_off@7`): moderate step keeps velocity smooth!
            'ease': 'catmull',
            'root_pos': (+0.02, dy * 0.80, -0.114),
            'root_yaw': -46.0,
            'root_pitch': +2.0,
            'root_roll': +3.5,
            'pelvis': (4.0, +2.5, -12.0),
            'torso': (-2.8, +1.5, +8.0),
            'chest': (-2.2, +1.5, +10.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.0,
            'head_world_roll': -1.0,
            'rfoot': {'airborne': False, 'xy': r_piv, 'yaw': -54.0, 'heel_lift': 10.0, 'lift_z': 0.0},
            'lfoot': {
                'airborne': True,
                'pos': (+0.05, dy * 0.80 + 0.56, 0.28),
                'knee_pole': (+0.00, +0.98, +0.20),
                'ankle_pitch': -10.0,
                'ankle_roll': -4.0,
                'toe_pitch': -4.0,
                'max_stretch': 0.95,
            },
            'larm': {'pos': w2l(-0.22, +0.34, 1.32, -46.0), 'elbow_pole': w2l(-0.56, -0.28, -0.78, -46.0), 'pronate': 20.0},
            'rarm': {'pos': w2l(+0.18, +0.25, 1.38, -46.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -46.0), 'pronate': 10.0},
        })),
        (8, _merge(gN, {
            # Keep `airborne: True` on f8 & f9 with smooth geometric speed taper (`7.5 -> 4.5 -> 2.7 -> 1.0 m/s`)!
            'ease': 'catmull',
            'root_pos': (+0.015, dy * 0.88, -0.120),
            'root_yaw': -34.0,
            'root_pitch': -2.5,
            'root_roll': +1.0,
            'lfoot': {
                'airborne': True,
                'pos': (-0.06, dy * 0.88 + 0.48, 0.24),
                'knee_pole': (-0.12, +0.97, +0.20),
                'ankle_pitch': -5.0,
                'ankle_roll': -1.0,
                'toe_pitch': -1.0,
                'max_stretch': 0.95,
            },
            'rfoot': {'airborne': False, 'xy': r_piv, 'yaw': -48.0, 'heel_lift': 11.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.18, +0.40, 1.36, -34.0), 'elbow_pole': w2l(-0.56, -0.24, -0.79, -34.0), 'pronate': 22.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.36, -34.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -34.0), 'pronate': 10.0},
        })),
        (9, _merge(gN, {
            # Smooth midpoint (`airborne: True`, ~4.8 m/s) gliding steadily toward plant!
            'ease': 'catmull',
            'root_pos': (+0.01, dy * 0.94, -0.125),
            'root_yaw': -26.0,
            'root_pitch': -5.0,
            'root_roll': 0.0,
            'lfoot': {
                'airborne': True,
                'pos': (-0.14, dy * 0.94 + 0.42, 0.205),
                'knee_pole': (-0.20, +0.96, +0.20),
                'ankle_pitch': -3.0,
                'ankle_roll': 0.0,
                'toe_pitch': 0.0,
                'max_stretch': 0.95,
            },
            'rfoot': {'airborne': False, 'xy': r_piv, 'yaw': -44.0, 'heel_lift': 12.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -26.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -26.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.35, -26.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -26.0), 'pronate': 10.0},
        })),
        (10, _merge(gN, {
            # Crisp balanced guard handoff @ cc:combo (`f10`, `airborne: True`, ~3.2 m/s -> ZERO 1f drop!)
            'ease': 'catmull',
            'root_pos': (+0.005, dy * 0.97, -0.122),
            'root_yaw': -24.0,
            'root_pitch': -5.5,
            'root_roll': 0.0,
            'lfoot': {
                'airborne': True,
                'pos': (-0.22, dy * 0.98 + 0.36, 0.178),
                'knee_pole': (-0.24, +0.96, +0.20),
                'ankle_pitch': -1.0,
                'ankle_roll': 0.0,
                'toe_pitch': 0.0,
                'max_stretch': 0.95,
            },
            'rfoot': {'airborne': False, 'xy': r_piv, 'yaw': -42.0, 'heel_lift': 12.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (11, _merge(gN, {
            # Soft touchdown just after cc:combo (`lift_z=0.008m`, ~1.6 m/s -> silky deceleration!)
            'ease': 'catmull',
            'root_pos': (+0.002, dy * 0.99, -0.118),
            'root_yaw': -24.0,
            'root_pitch': -5.5,
            'root_roll': 0.0,
            'lfoot': {'airborne': False, 'xy': (-0.255, +0.328 + dy * 0.995), 'yaw': 8.0, 'heel_lift': 2.0, 'lift_z': 0.008},
            'rfoot': {'airborne': False, 'xy': r_piv, 'yaw': -40.0, 'heel_lift': 12.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (12, _merge(gN, {
            # Full flat foot lock before rear reset step
            'ease': 'catmull',
            'root_pos': (0.00, dy * 0.99, -0.115),
            'root_yaw': -24.0,
            'root_pitch': -5.5,
            'root_roll': 0.0,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 2.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': r_piv, 'yaw': -39.0, 'heel_lift': 12.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (13, _merge(gN, {
            # Crisp lifted rear-foot reset to match `UA_GUARD` cleanly
            'ease': 'catmull',
            'root_pos': (0.00, dy * 0.99, -0.112),
            'root_yaw': -24.0,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 3.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.28 + dy * 0.78), 'yaw': -38.0, 'heel_lift': 14.0, 'lift_z': 0.10},
        })),
        (N, _merge(gN, {'lfoot': {'airborne': False}, 'rfoot': {'airborne': False}})),
    ]
    return {
        'name': 'rk_tk_shinkick',
        'description': 'Teras Kasi fast low oblique shin strike / stop-kick (16f / 0.533s)',
        'wield': None,
        'loop': False,
        'num_frames': N,
        'transtime': 0.06,
        'events': [
            (2, 'swingshort'),
            (4, 'hit_on'),
            (5, 'hit'),
            (5, 'hs:38'),
            (7, 'hit_off'),
            (9, 'snd_footstep'),
            (10, 'cc:dodge'),
            (10, 'cc:combo'),
        ],
        'poses': sample_clip_poses(beats, N, loop=False, stagger={
            'root_yaw': -1.0, 'pelvis': -1.3, 'torso': -0.6, 'chest': -0.3,
            'rarm': +0.3, 'larm': +0.3, 'lfoot': +0.5,
        }),
    }


def build_rk_tk_lowknee():
    """2. Teras Kasi Low Knee (`rk_tk_lowknee`, 18f / 0.600s, Light-Medium tier).

    Sharp close-range Muay Thai / Teras Kasi horizontal driving knee to the
    abdomen/floating ribs with tight double-hand clinch pull:
      - f0->f3: Aggressive short step-in + open-hand clinch reach seizing collar/shoulders.
      - f5->f7->f9 (`hit_on@5`, `hit@7`, `hit_off@9`): Pelvis thrusts straight forward
                horizontally while BOTH arms yank collar down to hips; right knee spears
                low-horizontal into gut/ribs (`z ~ 0.78m`) on grounded ball-of-foot with
                smooth C2 follow-through (zero deceleration cliff!).
      - f12 (`cc:combo`, `cc:dodge`): Crisp rear-foot plant and immediate guard recovery.
    """
    N = 18
    dy = 0.28 * S
    g0 = UA_GUARD
    gN = _shifted(UA_GUARD, dy_pm=dy)
    l_plant = (-0.24, +0.30 + dy * 0.86)
    beats = [
        (0, g0),
        (3, _merge(g0, {
            'ease': 'catmull',
            'root_pos': (-0.02, dy * 0.42, -0.172),
            'root_yaw': -16.0,
            'root_pitch': -8.5,
            'pelvis': (2.5, +1.0, -4.0),
            'torso': (-9.5, +1.0, -2.0),
            'chest': (-6.5, +1.0, -2.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.0,
            'lfoot': {'airborne': False, 'xy': l_plant, 'yaw': 16.0, 'heel_lift': 0.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.26, -0.26 + dy * 0.16), 'yaw': -26.0, 'heel_lift': 24.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.17, +0.54, 1.44, -16.0), 'elbow_pole': w2l(-0.58, -0.22, -0.78, -16.0), 'pronate': 34.0},
            'rarm': {'pos': w2l(+0.17, +0.54, 1.44, -16.0), 'elbow_pole': w2l(+0.58, -0.22, -0.78, -16.0), 'pronate': 34.0},
            'rfingers': 'open',
            'lfingers': 'open',
        })),
        (5, _merge(g0, {
            # Clinch pull engages + hips punch forward, right knee chambers tight low-horizontal (`hit_on@5`)
            'ease': 'catmull',
            'root_pos': (-0.02, dy * 0.72, -0.105),
            'root_yaw': -30.0,
            'root_pitch': +2.5,
            'pelvis': (7.5, +2.5, -8.0),
            'torso': (+2.5, +2.5, +4.0),
            'chest': (+2.0, +2.0, +6.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.5,
            'lfoot': {'airborne': False, 'xy': l_plant, 'yaw': 20.0, 'heel_lift': 16.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.24, dy * 0.72 + 0.02, 0.34),
                'knee_pole': (+0.36, +0.91, +0.20),
                'ankle_pitch': -56.0,
                'toe_pitch': -16.0,
                'max_stretch': 0.96,
            },
            'larm': {'pos': w2l(-0.26, +0.26, 1.24, -30.0), 'elbow_pole': w2l(-0.68, -0.38, -0.62, -30.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.26, +0.24, 1.22, -30.0), 'elbow_pole': w2l(+0.68, -0.40, -0.61, -30.0), 'pronate': 24.0},
            'rfingers': 'grip',
            'lfingers': 'grip',
        })),
        (6, _merge(g0, {
            # Explosive clinch drive rising tall onto ball of left foot (`-0.025m`), right knee spearing forward!
            'ease': 'catmull',
            'root_pos': (-0.015, dy * 0.88, -0.025),
            'root_yaw': -34.0,
            'root_pitch': +10.0,
            'pelvis': (12.0, +3.5, -10.0),
            'torso': (+8.0, +2.8, +5.0),
            'chest': (+5.5, +2.2, +7.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -10.0,
            'lfoot': {'airborne': False, 'xy': l_plant, 'yaw': 22.0, 'heel_lift': 26.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.18, dy * 0.88 - 0.04, 0.50),
                'knee_pole': (+0.16, +0.97, +0.20),
                'ankle_pitch': -66.0,
                'toe_pitch': -20.0,
                'max_stretch': 0.96,
            },
            'larm': {'pos': w2l(-0.22, +0.24, 1.18, -34.0), 'elbow_pole': w2l(-0.62, -0.52, -0.59, -34.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.22, +0.22, 1.16, -34.0), 'elbow_pole': w2l(+0.62, -0.52, -0.59, -34.0), 'pronate': 24.0},
            'rfingers': 'fist',
            'lfingers': 'fist',
        })),
        (7, _merge(g0, {
            # PEAK VICIOUS MUAY THAI ABDOMEN SPEAR KNEE (`hit@7`, `hs:50`)!
            # Standing leg extends TALL onto ball-of-foot (`-0.014m`, `heel_lift=32 deg`), hips thrust forward
            # with genuine counter-lean (`+15 deg`), ankle tucks tightly toward glute (`z=0.59m, y=+0.02`)
            # driving right thigh HORIZONTAL & knee cleanly forward to abdomen/floating-rib height (`rkneeZ~0.92m`)!
            'ease': 'catmull',
            'root_pos': (-0.015, dy * 0.96, -0.014),
            'root_yaw': -38.0,
            'root_pitch': +15.0,
            'pelvis': (16.0, +4.0, -12.0),
            'torso': (+13.0, +3.0, +6.0),
            'chest': (+9.0, +2.5, +8.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -13.0,
            'lfoot': {'airborne': False, 'xy': l_plant, 'yaw': 22.0, 'heel_lift': 32.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.16, dy * 0.96 + 0.02, 0.59),
                'knee_pole': (+0.12, +0.98, +0.18),
                'ankle_pitch': -72.0,
                'toe_pitch': -22.0,
                'max_stretch': 0.96,
            },
            'larm': {'pos': w2l(-0.22, +0.20, 1.12, -38.0), 'elbow_pole': w2l(-0.62, -0.58, -0.53, -38.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.22, +0.18, 1.10, -38.0), 'elbow_pole': w2l(+0.62, -0.58, -0.53, -38.0), 'pronate': 24.0},
            'rfingers': 'fist',
            'lfingers': 'fist',
        })),
        (8, _merge(g0, {
            # Hold tall standing base & forward knee drive-through (`-0.022m`) so hip thrust & knee stay in phase!
            'ease': 'catmull',
            'root_pos': (-0.015, dy * 0.99, -0.022),
            'root_yaw': -36.0,
            'root_pitch': +12.5,
            'pelvis': (14.0, +3.5, -10.0),
            'torso': (+10.5, +2.8, +6.0),
            'chest': (+7.0, +2.2, +8.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -11.5,
            'lfoot': {'airborne': False, 'xy': l_plant, 'yaw': 22.0, 'heel_lift': 28.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.22, dy * 0.99 + 0.06, 0.56),
                'knee_pole': (+0.22, +0.96, +0.18),
                'ankle_pitch': -64.0,
                'toe_pitch': -20.0,
                'max_stretch': 0.96,
            },
            'larm': {'pos': w2l(-0.22, +0.24, 1.18, -36.0), 'elbow_pole': w2l(-0.60, -0.48, -0.64, -36.0), 'pronate': 22.0},
            'rarm': {'pos': w2l(+0.22, +0.20, 1.16, -36.0), 'elbow_pole': w2l(+0.60, -0.50, -0.62, -36.0), 'pronate': 18.0},
        })),
        (9, _merge(g0, {
            # Live recoil & controlled descent (`hit_off@9`) -> smooth velocity carry into f11->f12 plant
            'ease': 'catmull',
            'root_pos': (-0.01, dy * 0.98, -0.072),
            'root_yaw': -30.0,
            'root_pitch': +3.0,
            'pelvis': (6.5, +2.0, -6.0),
            'torso': (+2.0, +2.0, +6.0),
            'chest': (+1.0, +1.5, +8.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -7.0,
            'lfoot': {'airborne': False, 'xy': l_plant, 'yaw': 18.0, 'heel_lift': 14.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.26, dy * 0.98 - 0.04, 0.38),
                'knee_pole': (+0.36, +0.91, +0.20),
                'ankle_pitch': -40.0,
                'toe_pitch': -12.0,
                'max_stretch': 0.95,
            },
            'larm': {'pos': w2l(-0.22, +0.30, 1.26, -30.0), 'elbow_pole': w2l(-0.60, -0.36, -0.71, -30.0), 'pronate': 21.0},
            'rarm': {'pos': w2l(+0.22, +0.24, 1.24, -30.0), 'elbow_pole': w2l(+0.58, -0.38, -0.72, -30.0), 'pronate': 14.0},
        })),
        (11, _merge(gN, {
            # Progressive smooth touchdown approach (`lift_z=0.065m`) before f12 plant -> 0 JERK_SPIKE!
            'ease': 'catmull',
            'root_pos': (-0.005, dy * 0.99, -0.122),
            'root_yaw': -26.0,
            'root_pitch': -4.0,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 12.0, 'heel_lift': 4.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.22 + dy * 0.99), 'yaw': -34.0, 'heel_lift': 14.0, 'lift_z': 0.065},
            'larm': {'pos': w2l(-0.18, +0.40, 1.35, -26.0), 'elbow_pole': w2l(-0.57, -0.24, -0.78, -26.0), 'pronate': 23.0},
            'rarm': {'pos': w2l(+0.20, +0.25, 1.31, -26.0), 'elbow_pole': w2l(+0.50, -0.35, -0.79, -26.0), 'pronate': 11.0},
        })),
        (12, _merge(gN, {
            # Grounded athletic plant @ cc:combo (`f12`, soft `lift_z=0.015m` glide -> 0 JERK_SPIKE!)
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.132),
            'root_yaw': -24.0,
            'root_pitch': -5.5,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 10.0, 'heel_lift': 2.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.28 + dy), 'yaw': -34.0, 'heel_lift': 12.0, 'lift_z': 0.015},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (13, _merge(gN, {
            # Complete rear-foot plant lock right after cc:combo
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.124),
            'root_yaw': -24.0,
            'root_pitch': -5.5,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 2.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 12.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (N, _merge(gN, {'lfoot': {'airborne': False}, 'rfoot': {'airborne': False}})),
    ]
    return {
        'name': 'rk_tk_lowknee',
        'description': 'Teras Kasi sharp close-range clinch low knee to abdomen/ribs (18f / 0.600s)',
        'wield': None,
        'loop': False,
        'num_frames': N,
        'transtime': 0.07,
        'events': [
            (3, 'snd_footstep'),
            (5, 'swingshort'),
            (5, 'hit_on'),
            (7, 'hit'),
            (7, 'hs:50'),
            (9, 'hit_off'),
            (12, 'snd_footstep'),
            (12, 'cc:dodge'),
            (12, 'cc:combo'),
        ],
        'poses': sample_clip_poses(beats, N, loop=False, stagger={
            'root_yaw': -0.6, 'pelvis': -0.8, 'torso': -0.4, 'chest': -0.2,
            'rarm': +0.3, 'larm': +0.3, 'rfoot': +0.3,
        }),
    }


def build_rk_tk_legkick():
    """3. Teras Kasi Leg Kick (`rk_tk_legkick`, 20f / 0.667s, Medium tier).

    Explosive rear-leg Muay Thai / Echani low roundhouse chop to outer thigh/calf:
      - Lead-foot (LEFT) steps cleanly out to `l_piv` (`gN` exact lead anchor, `f2` lift ->
        `f3` plant) and pivots tall onto the ball of the foot (`+162 deg`, `heel_lift=34 deg`,
        `root_pos.z = +0.028m`) -- staying 100% anchored from `f3..f20` with ZERO exit skate!
      - Rear-leg (RIGHT) whips through full hip turnover (`root_yaw = +118 deg`,
        `pelvis yaw = +24 deg`) chopping diagonally downward across opponent mid-thigh height
        (`rfootZ: 0.72m -> 0.62m -> 0.52m`, rolled-over horizontal shin plane) with tight
        left jaw guard and bold right-arm downward-back counter-torque slash in open silhouette!
    """
    N = 20
    dy = 0.22 * S
    g0 = UA_GUARD
    gN = _shifted(UA_GUARD, dy_pm=dy)
    # Exact `gN` lead-foot anchor: steps forward on `f2` lift, plants SOLID at `f3`,
    # pivots tall on ball-of-foot through impact, and NEVER moves on exit (0.0mm exit skate!)
    l_piv = (-0.26, +0.32 + dy)
    beats = [
        (0, g0),
        (2, _merge(g0, {
            # Crisp lifted lead step-out (`lift_z=0.085m`) angling foot open to load hip torque!
            'ease': 'catmull',
            'root_pos': (-0.06, dy * 0.30, -0.108),
            'root_yaw': -4.0,
            'root_pitch': -4.0,
            'root_roll': -4.0,
            'pelvis': (2.5, -3.5, +4.0),
            'torso': (-4.0, -3.0, +4.0),
            'chest': (-3.0, -2.5, +4.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.5,
            'head_world_roll': +3.0,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy * 0.52), 'yaw': +42.0, 'heel_lift': 18.0, 'lift_z': 0.085},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30), 'yaw': -26.0, 'heel_lift': 20.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.18, +0.38, 1.40, -4.0), 'elbow_pole': w2l(-0.54, -0.22, -0.81, -4.0), 'pronate': 20.0},
            'rarm': {'pos': w2l(+0.22, +0.28, 1.36, -4.0), 'elbow_pole': w2l(+0.50, -0.32, -0.80, -4.0), 'pronate': 12.0},
        })),
        (3, _merge(g0, {
            # Lead foot plants SOLID at `l_piv` (`snd_footstep@3`, `+84 deg`), hips begin rising smoothly
            # over `l_piv` (NO overshoot before impact -> monotonic rise into tall F6..F8 post!)
            'ease': 'catmull',
            'root_pos': (-0.16, dy * 0.72 + 0.14, -0.058),
            'root_yaw': +24.0,
            'root_pitch': -2.5,
            'root_roll': -6.0,
            'pelvis': (2.5, -5.5, +8.0),
            'torso': (-2.5, -3.5, +2.0),
            'chest': (-1.8, -2.5, +2.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -4.0,
            'head_world_roll': +4.5,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +84.0, 'heel_lift': 14.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.28), 'yaw': -10.0, 'heel_lift': 36.0, 'lift_z': 0.050},
            'larm': {'pos': w2l(-0.18, +0.32, 1.44, +24.0), 'elbow_pole': w2l(-0.52, -0.18, -0.83, +24.0), 'pronate': 16.0},
            'rarm': {'pos': w2l(+0.28, +0.18, 1.30, +24.0), 'elbow_pole': w2l(+0.56, -0.38, -0.73, +24.0), 'pronate': 16.0},
        })),
        (6, _merge(g0, {
            # EXPLOSIVE HIP TORQUE & TURNED-OVER CHAMBER (`hit_on@6`, `swingshort`):
            # Pelvis stacks DIRECTLY over `l_piv` (`(-0.22, +0.48)`) and rises TALL onto high ball-of-foot
            # (`+0.068m`, `heel_lift=42 deg`, `+150 deg` -> ~12 deg athletic micro-bend, ZERO height drop!).
            # Co-directional spine twist (`pelvis +16, torso +4, chest +2` -> ZERO waist-pinch mesh clip!).
            # Left fist guards left cheek; right arm slashes boldly down-and-back!
            'ease': 'catmull',
            'root_pos': (-0.22, dy * 0.90 + 0.27, +0.068),
            'root_yaw': +102.0,
            'root_pitch': -1.0,
            'root_roll': -10.5,
            'pelvis': (2.5, -9.5, +16.0),
            'torso': (-1.5, -4.5, +4.0),
            'chest': (-1.0, -3.5, +2.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -2.0,
            'head_world_roll': +9.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +150.0, 'heel_lift': 42.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.42, dy * 0.90 + 0.72, 0.74),
                'knee_pole': (+0.34, +0.92, -0.18),
                'ankle_pitch': -66.0,
                'ankle_roll': +22.0,
                'toe_pitch': -18.0,
                'max_stretch': 0.992,
            },
            'larm': {'pos': w2l(-0.14, +0.16, 1.54, +102.0), 'elbow_pole': w2l(-0.46, +0.04, -0.88, +102.0), 'pronate': 12.0},
            'rarm': {'pos': w2l(+0.50, -0.34, 1.02, +102.0), 'elbow_pole': w2l(+0.62, -0.64, -0.45, +102.0), 'pronate': 20.0},
        })),
        (8, _merge(g0, {
            # EXPLOSIVE DOWNWARD-CHOPPING MUAY THAI LOW ROUNDHOUSE (`hit@8`, `hs:58`)!
            # Standing leg TALL & STRAIGHT on high ball of pivoted left foot (`+0.078m`, `heel_lift=44 deg`,
            # stacked right above `l_piv`!), hips rolled COMPLETELY OVER (`+122 deg`, inward-downward
            # `knee_pole=(-0.44,+0.84,-0.28)`), straightening the kicking leg into a heavy ~170-deg shin
            # "bat" chopping diagonally DOWNWARD across opponent mid-thigh (`0.74m -> 0.58m -> 0.52m`)!
            'ease': 'catmull',
            'root_pos': (-0.23, dy * 0.96 + 0.30, +0.078),
            'root_yaw': +122.0,
            'root_pitch': -1.0,
            'root_roll': -12.0,
            'pelvis': (2.5, -10.5, +18.0),
            'torso': (-1.5, -5.0, +4.0),
            'chest': (-1.0, -3.5, +2.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -1.5,
            'head_world_roll': +10.5,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +162.0, 'heel_lift': 44.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (-0.12, dy * 0.96 + 1.12, 0.58),
                'knee_pole': (-0.44, +0.84, -0.28),
                'ankle_pitch': -68.0,
                'ankle_roll': +28.0,
                'toe_pitch': -18.0,
                'max_stretch': 0.996,
            },
            'larm': {'pos': w2l(-0.14, +0.14, 1.56, +122.0), 'elbow_pole': w2l(-0.46, +0.08, -0.88, +122.0), 'pronate': 12.0},
            'rarm': {'pos': w2l(+0.54, -0.40, 0.96, +122.0), 'elbow_pole': w2l(+0.58, -0.70, -0.42, +122.0), 'pronate': 20.0},
        })),
        (10, _merge(g0, {
            # Strong follow-through across centerline (`hit_off@10`, `x=-0.34, z=0.52m`) while keeping
            # support leg TALL & POSTED (`+0.056m`) before sweeping cleanly back behind the hip!
            'ease': 'catmull',
            'root_pos': (-0.20, dy * 0.98 + 0.24, +0.056),
            'root_yaw': +98.0,
            'root_pitch': -1.5,
            'root_roll': -9.0,
            'pelvis': (2.5, -8.5, +12.0),
            'torso': (-1.8, -4.0, +2.0),
            'chest': (-1.2, -3.0, +2.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -2.5,
            'head_world_roll': +7.5,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +144.0, 'heel_lift': 34.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (-0.34, dy * 0.98 + 0.92, 0.52),
                'knee_pole': (-0.48, +0.82, -0.22),
                'ankle_pitch': -58.0,
                'ankle_roll': +18.0,
                'toe_pitch': -14.0,
                'max_stretch': 0.990,
            },
            'larm': {'pos': w2l(-0.16, +0.20, 1.52, +98.0), 'elbow_pole': w2l(-0.48, +0.02, -0.88, +98.0), 'pronate': 14.0},
            'rarm': {'pos': w2l(+0.48, -0.30, 1.06, +98.0), 'elbow_pole': w2l(+0.60, -0.62, -0.50, +98.0), 'pronate': 18.0},
        })),
        (12, _merge(gN, {
            # TALL athletic recoil (`-0.015m`, ZERO frog-squat!): rear leg sweeps cleanly BACK behind hip
            # (`y=+0.16`) while hips unwind gently (`+56 deg`, -21 deg/f -> pelvis always peaks on launch!)
            'ease': 'catmull',
            'root_pos': (-0.12, dy * 0.98 + 0.12, -0.015),
            'root_yaw': +56.0,
            'root_pitch': -2.8,
            'root_roll': -4.5,
            'pelvis': (2.0, -4.5, +6.0),
            'torso': (-2.8, -2.5, +2.0),
            'chest': (-2.0, -1.8, +2.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -4.2,
            'head_world_roll': +3.5,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +96.0, 'heel_lift': 18.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.22, dy * 0.98 + 0.30, 0.43),
                'knee_pole': (+0.44, +0.88, +0.10),
                'ankle_pitch': -30.0,
                'max_stretch': 0.955,
            },
            'larm': {'pos': w2l(-0.18, +0.34, 1.42, +56.0), 'elbow_pole': w2l(-0.54, -0.18, -0.82, +56.0), 'pronate': 18.0},
            'rarm': {'pos': w2l(+0.30, +0.04, 1.26, +56.0), 'elbow_pole': w2l(+0.58, -0.44, -0.68, +56.0), 'pronate': 14.0},
        })),
        (13, _merge(gN, {
            # Smooth tall descent behind hip (ZERO frog-squat, ZERO backward snap, 0 JERK_SPIKE!)
            'ease': 'catmull',
            'root_pos': (-0.06, dy * 0.99 + 0.04, -0.072),
            'root_yaw': +32.0,
            'root_pitch': -4.0,
            'root_roll': -2.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +62.0, 'heel_lift': 10.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.31, dy * 0.99 - 0.04, 0.285),
                'knee_pole': (+0.42, +0.89, +0.16),
                'ankle_pitch': -12.0,
                'max_stretch': 0.955,
            },
            'larm': {'pos': w2l(-0.17, +0.40, 1.38, +32.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, +32.0), 'pronate': 22.0},
            'rarm': {'pos': w2l(+0.22, +0.18, 1.32, +32.0), 'elbow_pole': w2l(+0.50, -0.36, -0.78, +32.0), 'pronate': 12.0},
        })),
        (14, _merge(gN, {
            # Balanced `UA_GUARD` handoff @ cc:combo (`f14`, rear foot smoothly approaching exact rear plant!)
            'ease': 'catmull',
            'root_pos': (-0.02, dy * 0.995, -0.104),
            'root_yaw': +8.0,
            'root_pitch': -5.2,
            'root_roll': -0.5,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +30.0, 'heel_lift': 6.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.29, dy * 0.995 - 0.22, 0.198),
                'knee_pole': (+0.36, +0.92, +0.18),
                'ankle_pitch': -4.0,
                'max_stretch': 0.955,
            },
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, +8.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, +8.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, +8.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, +8.0), 'pronate': 10.0},
        })),
        (15, _merge(gN, {
            # Soft progressive rear-foot lock right after cc:combo (`lift_z=0.008m`, `root_yaw=-10`)
            'ease': 'catmull',
            'root_pos': (-0.006, dy * 0.996, -0.116),
            'root_yaw': -10.0,
            'root_pitch': -5.5,
            'root_roll': 0.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +14.0, 'heel_lift': 4.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.295 + dy), 'yaw': -30.0, 'heel_lift': 12.0, 'lift_z': 0.008},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -10.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -10.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, -10.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -10.0), 'pronate': 10.0},
        })),
        (17, _merge(gN, {
            # Cushioned athletic stance settle (subtle knee rebound -> eliminates frozen tail!)
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.118),
            'root_yaw': -24.0,
            'root_pitch': -5.5,
            'root_roll': 0.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +8.0, 'heel_lift': 4.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 12.0, 'lift_z': 0.0},
        })),
        (N, _merge(gN, {'lfoot': {'airborne': False}, 'rfoot': {'airborne': False}})),
    ]
    return {
        'name': 'rk_tk_legkick',
        'description': 'Teras Kasi explosive rear-leg low Thai/Echani roundhouse leg kick (20f / 0.667s)',
        'wield': None,
        'loop': False,
        'num_frames': N,
        'transtime': 0.08,
        'events': [
            (3, 'snd_footstep'),
            (6, 'swingshort'),
            (6, 'hit_on'),
            (8, 'hit'),
            (8, 'hs:58'),
            (10, 'hit_off'),
            (14, 'snd_footstep'),
            (14, 'cc:dodge'),
            (14, 'cc:combo'),
        ],
        'poses': sample_clip_poses(beats, N, loop=False, stagger={
            'root_yaw': -1.0, 'pelvis': -1.3, 'torso': -0.6, 'chest': -0.3,
            'rarm': +0.4, 'larm': +0.4, 'rfoot': +0.5,
        }),
    }


def build_rk_tk_highknee():
    """4. Teras Kasi High Knee (`rk_tk_highknee`, 22f / 0.733s, Medium-High tier).

    Rising explosive knee to the solar plexus / chin:
      - Deep grounded step-in load (`f4`, `-0.195m`) -> explosive rise onto planted
        left ball-of-foot (`heel_lift = 36 deg`, `root_pos.z = -0.012m`)!
      - Hips drive aggressively forward-upward (`root_pitch = +15 deg`), right knee
        rockets high to solar-plexus/chin height (`z ~ 1.05m`) while right arm whips
        forcefully downward-back and left guard fist locks tightly at cheekbone!
    """
    N = 22
    dy = 0.36 * S
    g0 = UA_GUARD
    gN = _shifted(UA_GUARD, dy_pm=dy)
    l_plant = (-0.22, +0.32 + dy * 0.86)
    beats = [
        (0, g0),
        (4, _merge(g0, {
            # Deep coiled load on stepping front foot
            'ease': 'catmull',
            'root_pos': (-0.02, dy * 0.44, -0.196),
            'root_yaw': -14.0,
            'root_pitch': -9.5,
            'pelvis': (2.5, +1.0, -4.0),
            'torso': (-10.0, +1.0, -2.0),
            'chest': (-7.0, +1.0, -2.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -4.5,
            'lfoot': {'airborne': False, 'xy': l_plant, 'yaw': 16.0, 'heel_lift': 0.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.26, -0.28 + dy * 0.14), 'yaw': -26.0, 'heel_lift': 30.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.18, +0.46, 1.38, -14.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -14.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.22, +0.42, 1.40, -14.0), 'elbow_pole': w2l(+0.56, -0.24, -0.79, -14.0), 'pronate': 20.0},
        })),
        (7, _merge(g0, {
            # Explosive upward surge onto support ball (`hit_on@7`): hips driving skyward & forward!
            'ease': 'catmull',
            'root_pos': (-0.02, dy * 0.78, -0.048),
            'root_yaw': -26.0,
            'root_pitch': +6.5,
            'pelvis': (10.0, +3.0, -6.0),
            'torso': (+6.0, +2.5, +4.0),
            'chest': (+4.5, +2.0, +6.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -7.0,
            'lfoot': {'airborne': False, 'xy': l_plant, 'yaw': 20.0, 'heel_lift': 28.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.24, dy * 0.78 + 0.12, 0.54),
                'knee_pole': (+0.34, +0.90, +0.26),
                'ankle_pitch': -60.0,
                'toe_pitch': -18.0,
                'max_stretch': 0.96,
            },
            'larm': {'pos': w2l(-0.18, +0.34, 1.50, -26.0), 'elbow_pole': w2l(-0.54, -0.24, -0.81, -26.0), 'pronate': 18.0},
            'rarm': {'pos': w2l(+0.34, +0.02, 1.14, -26.0), 'elbow_pole': w2l(+0.68, -0.46, -0.57, -26.0), 'pronate': 20.0},
        })),
        (9, _merge(g0, {
            # HIGH RISING KNEE APEX TO SOLAR PLEXUS / CHIN (`hit@9`, `hs:68`)!
            # Support foot high on ball (`heel_lift=36 deg`), bold +15 deg torso counter-lean,
            # right arm whips forcefully down-back while left guard fist shields chin!
            'ease': 'whip_out',
            'root_pos': (-0.02, dy * 0.94, -0.012),
            'root_yaw': -34.0,
            'root_pitch': +15.0,
            'pelvis': (14.0, +4.5, -8.0),
            'torso': (+13.0, +3.5, +6.0),
            'chest': (+9.0, +3.0, +8.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -11.0,
            'lfoot': {'airborne': False, 'xy': l_plant, 'yaw': 22.0, 'heel_lift': 36.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.18, dy * 0.94 + 0.24, 0.68),
                'knee_pole': (+0.26, +0.92, +0.28),
                'ankle_pitch': -66.0,
                'toe_pitch': -20.0,
                'max_stretch': 0.96,
            },
            'larm': {'pos': w2l(-0.18, +0.30, 1.54, -34.0), 'elbow_pole': w2l(-0.52, -0.24, -0.82, -34.0), 'pronate': 16.0},
            'rarm': {'pos': w2l(+0.42, -0.32, 0.92, -34.0), 'elbow_pole': w2l(+0.66, -0.64, -0.39, -34.0), 'pronate': 18.0},
        })),
        (11, _merge(g0, {
            # Continuous rising follow-through -> controlled knee drop (`hit_off@11`)
            'ease': 'catmull',
            'root_pos': (-0.02, dy * 0.98, -0.052),
            'root_yaw': -30.0,
            'root_pitch': +6.0,
            'pelvis': (8.0, +2.5, -6.0),
            'torso': (+4.0, +2.0, +6.0),
            'chest': (+2.5, +1.5, +8.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -7.0,
            'lfoot': {'airborne': False, 'xy': l_plant, 'yaw': 20.0, 'heel_lift': 22.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.24, dy * 0.98 + 0.16, 0.48),
                'knee_pole': (+0.36, +0.90, +0.24),
                'ankle_pitch': -48.0,
                'toe_pitch': -14.0,
                'max_stretch': 0.95,
            },
            'larm': {'pos': w2l(-0.18, +0.38, 1.46, -30.0), 'elbow_pole': w2l(-0.54, -0.24, -0.81, -30.0), 'pronate': 20.0},
            'rarm': {'pos': w2l(+0.30, +0.02, 1.14, -30.0), 'elbow_pole': w2l(+0.62, -0.46, -0.63, -30.0), 'pronate': 14.0},
        })),
        (15, _merge(gN, {
            # Cushioned grounded plant @ cc:combo (`f15`)
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.142),
            'root_yaw': -24.0,
            'root_pitch': -6.0,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 10.0, 'heel_lift': 0.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -34.0, 'heel_lift': 10.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (18, _merge(gN, {
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.118),
            'root_yaw': -24.0,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 4.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 12.0, 'lift_z': 0.0},
        })),
        (N, _merge(gN, {'lfoot': {'airborne': False}, 'rfoot': {'airborne': False}})),
    ]
    return {
        'name': 'rk_tk_highknee',
        'description': 'Teras Kasi rising explosive high knee to solar plexus/chin (22f / 0.733s)',
        'wield': None,
        'loop': False,
        'num_frames': N,
        'transtime': 0.08,
        'events': [
            (4, 'snd_footstep'),
            (7, 'swingshort'),
            (7, 'hit_on'),
            (9, 'hit'),
            (9, 'hs:68'),
            (11, 'hit_off'),
            (15, 'snd_footstep'),
            (15, 'cc:dodge'),
            (15, 'cc:combo'),
        ],
        'poses': sample_clip_poses(beats, N, loop=False, stagger={
            'root_yaw': -1.4, 'pelvis': -1.8, 'torso': -0.9, 'chest': -0.45,
            'rarm': +0.8, 'larm': +0.8, 'rfoot': +1.1,
        }),
    }


def build_rk_tk_highkick():
    """5. Teras Kasi High Kick (`rk_tk_highkick`, 24f / 0.800s, High tier).

    Athletic rear-leg head-height roundhouse / crescent whip kick:
      - Full lead-foot pivot (`+158 deg`), smooth lateral counterbalance torso lean
        (`~34 deg` athletic tilt -- ZERO awkward horizontal collapse or knee hyperextension!).
      - High diagonal chamber (`f6`) -> blazing head-height whip across target
        (`f8..f13`, `hit@10`, `z = 1.48..1.52m`) with pointed instep, tight left jaw guard,
        and dynamic right-arm whip -> crisp folded rechamber (`f14`) -> grounded plant (`f16`).
    """
    N = 24
    dy = 0.26 * S
    g0 = UA_GUARD
    gN = _shifted(UA_GUARD, dy_pm=dy)
    # Plant support foot directly beneath single-leg balance COM (`-0.20, +0.22 + dy*0.62`)
    # so `lthigh` stands upright instead of spearing through the front apron during hip unwind!
    l_piv = (-0.20, +0.22 + dy * 0.62)
    beats = [
        (0, g0),
        (4, _merge(g0, {
            # Lead step-out & opening pivot (+76 deg) setting up high hip turn
            'ease': 'catmull',
            'root_pos': (-0.08, dy * 0.34, -0.118),
            'root_yaw': +16.0,
            'root_pitch': -3.5,
            'root_roll': -7.0,
            'pelvis': (2.5, -6.0, +8.0),
            'torso': (-3.5, -5.0, +2.0),
            'chest': (-2.5, -4.0, +2.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.0,
            'head_world_roll': +5.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +76.0, 'heel_lift': 8.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.24 + dy * 0.14), 'yaw': -16.0, 'heel_lift': 28.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.18, +0.34, 1.42, +16.0), 'elbow_pole': w2l(-0.54, -0.22, -0.81, +16.0), 'pronate': 18.0},
            'rarm': {'pos': w2l(+0.22, +0.26, 1.36, +16.0), 'elbow_pole': w2l(+0.52, -0.32, -0.79, +16.0), 'pronate': 14.0},
        })),
        (6, _merge(g0, {
            # High diagonal forward chamber (`x=+0.34, y=+0.52` clears BOTH `rRobe1` and `fRobe2` -> 0 cloth clip!)
            'ease': 'catmull',
            'root_pos': (-0.14, dy * 0.58, -0.072),
            'root_yaw': +72.0,
            'root_pitch': -1.5,
            'root_roll': -14.0,
            'pelvis': (3.5, -11.0, +16.0),
            'torso': (-2.0, -7.5, -4.0),
            'chest': (-1.5, -5.5, -6.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -3.0,
            'head_world_roll': +10.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +128.0, 'heel_lift': 16.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.34, dy * 0.58 + 0.52, 0.88),
                'knee_pole': (+0.56, +0.82, +0.14),
                'ankle_pitch': -58.0,
                'ankle_roll': +4.0,
                'toe_pitch': -16.0,
                'max_stretch': 0.965,
            },
            'larm': {'pos': w2l(-0.18, +0.22, 1.44, +72.0), 'elbow_pole': w2l(-0.48, -0.08, -0.87, +72.0), 'pronate': 14.0},
            'rarm': {'pos': w2l(+0.38, -0.14, 1.12, +72.0), 'elbow_pole': w2l(+0.64, -0.54, -0.54, +72.0), 'pronate': 18.0},
        })),
        (8, _merge(g0, {
            # High whip launch (`hit_on@8`, `swingshort`): continuous forward-rising arc clearing `rRobe1`!
            'ease': 'catmull',
            'root_pos': (-0.16, dy * 0.72, -0.056),
            'root_yaw': +98.0,
            'root_pitch': -1.0,
            'root_roll': -17.0,
            'pelvis': (4.0, -12.5, +20.0),
            'torso': (-1.5, -9.0, -8.0),
            'chest': (-1.0, -6.5, -10.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -2.0,
            'head_world_roll': +13.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +152.0, 'heel_lift': 20.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.34, dy * 0.72 + 0.72, 1.28),
                'knee_pole': (+0.62, +0.78, +0.02),
                'ankle_pitch': -64.0,
                'ankle_roll': +4.0,
                'toe_pitch': -18.0,
                'max_stretch': 0.976,
            },
            'larm': {'pos': w2l(-0.18, +0.18, 1.44, +98.0), 'elbow_pole': w2l(-0.46, +0.04, -0.89, +98.0), 'pronate': 12.0},
            'rarm': {'pos': w2l(+0.42, -0.28, 1.00, +98.0), 'elbow_pole': w2l(+0.60, -0.66, -0.45, +98.0), 'pronate': 20.0},
        })),
        (10, _merge(g0, {
            # EXTENDED HEAD-HEIGHT HIGH ROUNDHOUSE APEX (`hit@10`, `hs:78`, `z = 1.48m`)!
            # Continuous oval crescent sweep continues past target into f11 -> ZERO 1D reversal drop!
            'ease': 'catmull',
            'root_pos': (-0.16, dy * 0.80, -0.052),
            'root_yaw': +114.0,
            'root_pitch': -1.0,
            'root_roll': -18.0,
            'pelvis': (3.5, -13.0, +22.0),
            'torso': (-1.5, -9.0, -8.0),
            'chest': (-1.0, -6.5, -10.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -2.0,
            'head_world_roll': +14.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +162.0, 'heel_lift': 22.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (-0.04, dy * 0.80 + 0.80, 1.48),
                'knee_pole': (+0.30, +0.95, -0.04),
                'ankle_pitch': -64.0,
                'ankle_roll': +4.0,
                'toe_pitch': -18.0,
                'max_stretch': 0.980,
            },
            'larm': {'pos': w2l(-0.18, +0.16, 1.44, +114.0), 'elbow_pole': w2l(-0.44, +0.14, -0.89, +114.0), 'pronate': 12.0},
            'rarm': {'pos': w2l(+0.46, -0.36, 0.92, +114.0), 'elbow_pole': w2l(+0.56, -0.72, -0.41, +114.0), 'pronate': 20.0},
        })),
        (11, _merge(g0, {
            # Crescent carry-through past head (`x=-0.16, z=1.40`): keeps orbital speed >= 5 m/s through apex!
            'ease': 'catmull',
            'root_pos': (-0.155, dy * 0.83, -0.056),
            'root_yaw': +110.0,
            'root_pitch': -1.2,
            'root_roll': -16.0,
            'pelvis': (3.0, -11.5, +19.0),
            'torso': (-1.8, -8.0, -7.0),
            'chest': (-1.2, -5.8, -9.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -2.2,
            'head_world_roll': +12.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +156.0, 'heel_lift': 20.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (-0.16, dy * 0.83 + 0.72, 1.40),
                'knee_pole': (+0.28, +0.96, -0.02),
                'ankle_pitch': -60.0,
                'ankle_roll': +3.0,
                'toe_pitch': -17.0,
                'max_stretch': 0.975,
            },
            'larm': {'pos': w2l(-0.18, +0.17, 1.44, +110.0), 'elbow_pole': w2l(-0.45, +0.11, -0.89, +110.0), 'pronate': 12.0},
            'rarm': {'pos': w2l(+0.44, -0.31, 0.96, +110.0), 'elbow_pole': w2l(+0.57, -0.69, -0.44, +110.0), 'pronate': 20.0},
        })),
        (12, _merge(g0, {
            # Smooth lower-oval loop arcing back toward outside right hip (zero 1D dead-stop!)
            'ease': 'catmull',
            'root_pos': (-0.15, dy * 0.85, -0.064),
            'root_yaw': +102.0,
            'root_pitch': -1.5,
            'root_roll': -13.5,
            'pelvis': (2.5, -9.5, +15.5),
            'torso': (-2.0, -6.8, -5.5),
            'chest': (-1.5, -4.8, -7.5),
            'head_world_yaw': 0.0,
            'head_world_pitch': -2.6,
            'head_world_roll': +9.5,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +148.0, 'heel_lift': 17.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.08, dy * 0.85 + 0.58, 1.22),
                'knee_pole': (+0.52, +0.85, +0.02),
                'ankle_pitch': -54.0,
                'ankle_roll': +3.0,
                'toe_pitch': -15.0,
                'max_stretch': 0.965,
            },
            'larm': {'pos': w2l(-0.18, +0.18, 1.44, +102.0), 'elbow_pole': w2l(-0.46, +0.08, -0.88, +102.0), 'pronate': 13.0},
            'rarm': {'pos': w2l(+0.42, -0.26, 1.00, +102.0), 'elbow_pole': w2l(+0.58, -0.66, -0.47, +102.0), 'pronate': 19.0},
        })),
        (13, _merge(g0, {
            # Authentic lateral outward rechamber (`hit_off@13`): smooth gradual unwind keeps pelvis peak on strike!
            'ease': 'catmull',
            'root_pos': (-0.13, dy * 0.88, -0.078),
            'root_yaw': +86.0,
            'root_pitch': -2.0,
            'root_roll': -10.0,
            'pelvis': (2.0, -7.5, +12.0),
            'torso': (-2.5, -5.0, -3.0),
            'chest': (-1.8, -3.5, -5.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -3.5,
            'head_world_roll': +6.5,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +132.0, 'heel_lift': 14.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.32, dy * 0.88 + 0.36, 0.98),
                'knee_pole': (+0.80, +0.58, +0.06),
                'ankle_pitch': -44.0,
                'ankle_roll': +2.0,
                'toe_pitch': -12.0,
                'max_stretch': 0.955,
            },
            'larm': {'pos': w2l(-0.18, +0.24, 1.44, +86.0), 'elbow_pole': w2l(-0.48, +0.00, -0.88, +86.0), 'pronate': 15.0},
            'rarm': {'pos': w2l(+0.34, -0.10, 1.10, +86.0), 'elbow_pole': w2l(+0.60, -0.54, -0.59, +86.0), 'pronate': 17.0},
        })),
        (14, _merge(gN, {
            # Smooth progressive hip unwind (`+56 deg`) while right leg drops wide right -> ZERO `fRobe2` clip!
            'ease': 'catmull',
            'root_pos': (-0.10, dy * 0.91, -0.098),
            'root_yaw': +56.0,
            'root_pitch': -3.0,
            'root_roll': -6.0,
            'pelvis': (2.2, -5.0, +7.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -4.5,
            'head_world_roll': +3.5,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +100.0, 'heel_lift': 10.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.38, dy * 0.91 + 0.14, 0.68),
                'knee_pole': (+0.78, +0.62, +0.12),
                'ankle_pitch': -30.0,
                'max_stretch': 0.945,
            },
            'larm': {'pos': w2l(-0.17, +0.32, 1.42, +56.0), 'elbow_pole': w2l(-0.52, -0.14, -0.84, +56.0), 'pronate': 18.0},
            'rarm': {'pos': w2l(+0.26, +0.08, 1.22, +56.0), 'elbow_pole': w2l(+0.56, -0.44, -0.70, +56.0), 'pronate': 15.0},
        })),
        (15, _merge(gN, {
            # Controlled smooth unwind (`+24 deg`) & gradual descent outside right hip
            'ease': 'catmull',
            'root_pos': (-0.06, dy * 0.94, -0.116),
            'root_yaw': +24.0,
            'root_pitch': -4.5,
            'root_roll': -3.0,
            'pelvis': (2.5, -2.5, +3.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.5,
            'head_world_roll': +1.5,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +68.0, 'heel_lift': 7.0, 'lift_z': 0.0},
            'rfoot': {
                'airborne': True,
                'pos': (+0.34, -0.08 + dy * 0.95, 0.36),
                'knee_pole': (+0.64, +0.75, +0.18),
                'ankle_pitch': -18.0,
                'max_stretch': 0.94,
            },
            'larm': {'pos': w2l(-0.17, +0.38, 1.40, +24.0), 'elbow_pole': w2l(-0.54, -0.20, -0.82, +24.0), 'pronate': 20.0},
            'rarm': {'pos': w2l(+0.22, +0.18, 1.28, +24.0), 'elbow_pole': w2l(+0.52, -0.36, -0.77, +24.0), 'pronate': 14.0},
        })),
        (16, _merge(gN, {
            # Soft low-speed touchdown approach (`lift_z=0.080m`, progressive taper into f17!)
            'ease': 'catmull',
            'root_pos': (-0.03, dy * 0.96, -0.128),
            'root_yaw': -4.0,
            'root_pitch': -5.5,
            'root_roll': 0.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +44.0, 'heel_lift': 4.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.30, -0.18 + dy * 0.97), 'yaw': -34.0, 'heel_lift': 14.0, 'lift_z': 0.080},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -4.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -4.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, -4.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -4.0), 'pronate': 10.0},
        })),
        (17, _merge(gN, {
            # Balanced `UA_GUARD` handoff @ cc:combo (`f17`, `lift_z=0.022m` silky glide -> ZERO 1f drop!)
            'ease': 'catmull',
            'root_pos': (-0.015, dy * 0.98, -0.122),
            'root_yaw': -23.0,
            'root_pitch': -5.5,
            'root_roll': 0.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +30.0, 'heel_lift': 4.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.27 + dy * 0.995), 'yaw': -36.0, 'heel_lift': 12.0, 'lift_z': 0.022},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -23.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -23.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, -23.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -23.0), 'pronate': 10.0},
        })),
        (18, _merge(gN, {
            # Complete rear-foot plant lock right after cc:combo (`lift_z=0.0`)
            'ease': 'catmull',
            'root_pos': (-0.01, dy * 0.99, -0.118),
            'root_yaw': -24.0,
            'root_pitch': -5.5,
            'root_roll': 0.0,
            'lfoot': {'airborne': False, 'xy': l_piv, 'yaw': +24.0, 'heel_lift': 4.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 12.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.38, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.34, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (20, _merge(gN, {
            # Crisp lifted lead-foot unpivot into `UA_GUARD`
            'ease': 'catmull',
            'root_pos': (-0.005, dy * 0.99, -0.114),
            'root_yaw': -24.0,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': +12.0, 'heel_lift': 5.0, 'lift_z': 0.09},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 12.0, 'lift_z': 0.0},
        })),
        (N, _merge(gN, {'lfoot': {'airborne': False}, 'rfoot': {'airborne': False}})),
    ]
    return {
        'name': 'rk_tk_highkick',
        'description': 'Teras Kasi athletic head-height roundhouse kick with counterbalanced lean (24f / 0.800s)',
        'wield': None,
        'loop': False,
        'num_frames': N,
        'transtime': 0.09,
        'events': [
            (4, 'snd_footstep'),
            (8, 'swingshort'),
            (8, 'hit_on'),
            (10, 'hit'),
            (10, 'hs:78'),
            (13, 'hit_off'),
            (16, 'snd_footstep'),
            (17, 'cc:dodge'),
            (17, 'cc:combo'),
        ],
        'poses': sample_clip_poses(beats, N, loop=False, stagger={
            'root_yaw': -0.8, 'pelvis': -1.0, 'torso': -0.5, 'chest': -0.25,
            'rarm': +0.2, 'larm': +0.2, 'rfoot': +0.2,
        }),
    }


def build_rk_tk_jumpknee():
    """6. Teras Kasi Jumping Knee (`rk_tk_jumpknee`, 26f / 0.867s, Heavy tier).

    Athletic airborne step-up flying knee (*Khao Loi*):
      - f0->f4: Forward gathering step + deep athletic crouch load (`root_pos.z = -0.225m`).
      - f7: Explosive take-off off left ball-of-foot; BOTH feet visibly lift off floor!
      - f9->f12->f15 (`hit_on@9`, `hit@12`, `hit_off@15`): Parabolic airborne flight
        (`peak root_pos.z = +0.28m`) driving right knee high & forward into target while
        left trail leg tucks athletically underneath, right arm whips down-back, and left
        guard arm stays high protecting chin!
      - f18->f19 (`snd_footstep`, `cc:combo`, `cc:dodge`): Cushioned two-foot landing
        absorption (`root_pos.z = -0.21m`) -> smooth C2 rise back to `UA_GUARD`.
    """
    N = 26
    dy = 0.62 * S
    g0 = UA_GUARD
    gN = _shifted(UA_GUARD, dy_pm=dy)
    l_takeoff = (-0.22, +0.34 + dy * 0.28)
    beats = [
        (0, g0),
        (4, _merge(g0, {
            # Deep unmistakable gathering crouch (`-0.275m`) loading coiled spring power for launch!
            'ease': 'catmull',
            'root_pos': (-0.02, dy * 0.26, -0.275),
            'root_yaw': -16.0,
            'root_pitch': -14.5,
            'pelvis': (4.5, +1.0, -4.0),
            'torso': (-14.0, +1.0, -2.0),
            'chest': (-10.0, +1.0, -2.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -2.0,
            'lfoot': {'airborne': False, 'xy': l_takeoff, 'yaw': +12.0, 'heel_lift': 0.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.26, -0.24 + dy * 0.08), 'yaw': -26.0, 'heel_lift': 30.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.24, +0.24, 1.08, -16.0), 'elbow_pole': w2l(-0.62, -0.48, -0.62, -16.0), 'pronate': 20.0},
            'rarm': {'pos': w2l(+0.26, +0.18, 1.06, -16.0), 'elbow_pole': w2l(+0.62, -0.50, -0.60, -16.0), 'pronate': 16.0},
        })),
        (7, _merge(g0, {
            # Explosive take-off: left ball pushes off floor as right knee pumps skyward!
            'ease': 'catmull',
            'root_pos': (-0.02, dy * 0.46, +0.06),
            'root_yaw': -22.0,
            'root_pitch': -2.0,
            'pelvis': (6.0, +2.0, -6.0),
            'torso': (-2.0, +1.5, +2.0),
            'chest': (-1.0, +1.5, +4.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -4.0,
            'lfoot': {
                'airborne': True,
                'pos': (-0.22, dy * 0.46 + 0.08, 0.24),
                'knee_pole': (-0.22, +0.96, +0.16),
                'ankle_pitch': -44.0,
                'toe_pitch': -12.0,
                'max_stretch': 0.96,
            },
            'rfoot': {
                'airborne': True,
                'pos': (+0.22, dy * 0.46 + 0.06, 0.56),
                'knee_pole': (+0.30, +0.92, +0.24),
                'ankle_pitch': -56.0,
                'toe_pitch': -16.0,
                'max_stretch': 0.95,
            },
            'larm': {'pos': w2l(-0.20, +0.34, 1.54, -22.0), 'elbow_pole': w2l(-0.56, -0.26, -0.79, -22.0), 'pronate': 18.0},
            'rarm': {'pos': w2l(+0.26, +0.28, 1.50, -22.0), 'elbow_pole': w2l(+0.58, -0.32, -0.75, -22.0), 'pronate': 16.0},
        })),
        (9, _merge(g0, {
            # Airborne ascent (`hit_on@9`, `swingshort`): hips thrust forward, left trail leg tucks cleanly!
            'ease': 'catmull',
            'root_pos': (-0.01, dy * 0.62, +0.22),
            'root_yaw': -28.0,
            'root_pitch': +5.5,
            'pelvis': (10.0, +3.0, -8.0),
            'torso': (+5.0, +2.5, +4.0),
            'chest': (+4.0, +2.0, +6.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -7.0,
            'lfoot': {
                'airborne': True,
                'pos': (-0.22, dy * 0.62 - 0.16, 0.48),
                'knee_pole': (-0.24, +0.90, -0.36),
                'ankle_pitch': -52.0,
                'toe_pitch': -14.0,
                'max_stretch': 0.95,
            },
            'rfoot': {
                'airborne': True,
                'pos': (+0.20, dy * 0.62 + 0.18, 0.78),
                'knee_pole': (+0.28, +0.93, +0.22),
                'ankle_pitch': -62.0,
                'toe_pitch': -18.0,
                'max_stretch': 0.95,
            },
            'larm': {'pos': w2l(-0.18, +0.28, 1.70, -28.0), 'elbow_pole': w2l(-0.54, -0.24, -0.81, -28.0), 'pronate': 16.0},
            'rarm': {'pos': w2l(+0.34, -0.04, 1.40, -28.0), 'elbow_pole': w2l(+0.66, -0.48, -0.58, -28.0), 'pronate': 18.0},
        })),
        (12, _merge(g0, {
            # FLYING KNEE APEX (`hit@12`, `hs:92`, peak `root_pos.z = +0.28m`)!
            # Bold unmistakable airborne knee spear, clean tucked trail leg, dynamic right-arm whip!
            'ease': 'whip_out',
            'root_pos': (-0.01, dy * 0.80, +0.28),
            'root_yaw': -34.0,
            'root_pitch': +11.0,
            'pelvis': (13.0, +4.0, -10.0),
            'torso': (+10.0, +3.0, +6.0),
            'chest': (+7.0, +2.5, +8.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -10.0,
            'lfoot': {
                'airborne': True,
                'pos': (-0.22, dy * 0.80 - 0.24, 0.58),
                'knee_pole': (-0.26, +0.86, -0.44),
                'ankle_pitch': -56.0,
                'toe_pitch': -16.0,
                'max_stretch': 0.95,
            },
            'rfoot': {
                'airborne': True,
                'pos': (+0.16, dy * 0.80 + 0.34, 0.96),
                'knee_pole': (+0.24, +0.94, +0.22),
                'ankle_pitch': -64.0,
                'toe_pitch': -18.0,
                'max_stretch': 0.95,
            },
            'larm': {'pos': w2l(-0.18, +0.26, 1.76, -34.0), 'elbow_pole': w2l(-0.52, -0.24, -0.82, -34.0), 'pronate': 16.0},
            'rarm': {'pos': w2l(+0.42, -0.34, 1.24, -34.0), 'elbow_pole': w2l(+0.64, -0.66, -0.40, -34.0), 'pronate': 18.0},
        })),
        (15, _merge(g0, {
            # Parabolic descent follow-through (`hit_off@15`): legs uncoil smoothly toward ground!
            'ease': 'catmull',
            'root_pos': (0.00, dy * 0.92, +0.10),
            'root_yaw': -28.0,
            'root_pitch': +1.0,
            'pelvis': (6.0, +2.0, -6.0),
            'torso': (-1.0, +1.0, +6.0),
            'chest': (-1.0, +1.0, +8.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.5,
            'lfoot': {
                'airborne': True,
                'pos': (-0.24, dy * 0.92 + 0.14, 0.32),
                'knee_pole': (-0.24, +0.94, +0.22),
                'ankle_pitch': -30.0,
                'toe_pitch': -10.0,
                'max_stretch': 0.95,
            },
            'rfoot': {
                'airborne': True,
                'pos': (+0.24, dy * 0.92 - 0.06, 0.42),
                'knee_pole': (+0.32, +0.92, +0.22),
                'ankle_pitch': -36.0,
                'toe_pitch': -10.0,
                'max_stretch': 0.95,
            },
            'larm': {'pos': w2l(-0.18, +0.36, 1.56, -28.0), 'elbow_pole': w2l(-0.56, -0.24, -0.79, -28.0), 'pronate': 20.0},
            'rarm': {'pos': w2l(+0.28, +0.06, 1.38, -28.0), 'elbow_pole': w2l(+0.58, -0.44, -0.68, -28.0), 'pronate': 14.0},
        })),
        (18, _merge(gN, {
            # Deep grounded two-foot landing absorption (`-0.230m` visible knee-bend squash, soft `lift_z=0.055m`!)
            'ease': 'catmull',
            'root_pos': (0.00, dy * 0.98, -0.230),
            'root_yaw': -24.0,
            'root_pitch': -11.0,
            'pelvis': (4.0, 0.0, -4.0),
            'torso': (-11.5, 0.0, +6.0),
            'chest': (-8.5, +1.0, +8.0),
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 0.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.27 + dy * 0.99), 'yaw': -36.0, 'heel_lift': 12.0, 'lift_z': 0.055},
            'larm': {'pos': w2l(-0.18, +0.42, 1.23, -24.0), 'elbow_pole': w2l(-0.56, -0.26, -0.79, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.20, +0.24, 1.19, -24.0), 'elbow_pole': w2l(+0.50, -0.38, -0.78, -24.0), 'pronate': 12.0},
        })),
        (19, _merge(gN, {
            # Athletic spring rise out of landing cushion @ cc:combo (`f19`, soft `lift_z=0.012m` -> 0 JERK_SPIKE!)
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.156),
            'root_yaw': -24.0,
            'root_pitch': -7.8,
            'pelvis': (3.2, 0.0, -4.0),
            'torso': (-8.0, 0.0, +6.0),
            'chest': (-6.0, +1.0, +8.0),
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 2.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.295 + dy), 'yaw': -36.0, 'heel_lift': 10.0, 'lift_z': 0.012},
            'larm': {'pos': w2l(-0.16, +0.44, 1.32, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.28, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (20, _merge(gN, {
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.148),
            'root_yaw': -24.0,
            'root_pitch': -7.2,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 2.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 10.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.33, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.29, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (22, _merge(gN, {
            # Live damped athletic settle back toward `UA_GUARD` (zero frozen idle tail!)
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.138),
            'root_yaw': -24.0,
            'root_pitch': -6.6,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 3.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 11.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.34, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.31, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (24, _merge(gN, {
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.120),
            'root_yaw': -24.0,
            'root_pitch': -5.8,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 4.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 12.0, 'lift_z': 0.0},
        })),
        (N, _merge(gN, {'lfoot': {'airborne': False}, 'rfoot': {'airborne': False}})),
    ]
    return {
        'name': 'rk_tk_jumpknee',
        'description': 'Teras Kasi athletic airborne step-up flying knee (26f / 0.867s)',
        'wield': None,
        'loop': False,
        'num_frames': N,
        'transtime': 0.10,
        'events': [
            (4, 'snd_footstep'),
            (9, 'swingshort'),
            (9, 'hit_on'),
            (12, 'hit'),
            (12, 'hs:92'),
            (15, 'hit_off'),
            (18, 'snd_footstep'),
            (19, 'snd_footstep'),
            (19, 'cc:dodge'),
            (19, 'cc:combo'),
        ],
        'poses': sample_clip_poses(beats, N, loop=False, stagger={
            'root_yaw': -1.2, 'pelvis': -1.6, 'torso': -0.8, 'chest': -0.4,
            'rarm': +0.6, 'larm': +0.6, 'rfoot': +1.0,
        }),
    }


def build_rk_tk_superman():
    """7. Teras Kasi Jumping Superman Punch (`rk_tk_superman`, 28f / 0.933s, Super-Heavy tier).

    Classic martial-arts Superman punch:
      - f0->f6: Lead-leg (LEFT) knee-feint chamber while coiling deeply on rear right
                support leg and cocking right fist behind jaw!
      - f8->f10: Explosive airborne spring off rear foot (`root_pos.z` climbs to `+0.22m`);
                 lead LEFT leg begins whipping violently straight BACK in mid-air!
      - f11->f14->f17 (`hit_on@11`, `hit@14`, `hit_off@17`, `hs:105`): Iconic mid-air
                 Superman flight silhouette -- lead left leg whipped straight back high,
                 right trail leg bent underneath, torso torquing forward-left while firing
                 a devastating horizontal straight overhand right cross with locked left cheek guard!
      - f19->f21 (`snd_footstep`, `cc:combo`, `cc:dodge`): Clean athletic two-foot landing
                 compression -> smooth C2 rise back into `UA_GUARD`.
    """
    N = 28
    dy = 0.74 * S
    g0 = UA_GUARD
    gN = _shifted(UA_GUARD, dy_pm=dy)
    r_launch = (+0.20, +0.02 + dy * 0.14)
    beats = [
        (0, g0),
        (3, _merge(g0, {
            # Rear-foot gathering hop-plant + lead-leg knee-feint begins rising!
            'ease': 'catmull',
            'root_pos': (+0.03, dy * 0.14, -0.175),
            'root_yaw': -36.0,
            'root_pitch': -4.5,
            'pelvis': (2.5, +2.0, -8.0),
            'torso': (-5.0, +2.0, -4.0),
            'chest': (-4.0, +2.0, -6.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.0,
            'rfoot': {'airborne': False, 'xy': r_launch, 'yaw': -24.0, 'heel_lift': 4.0, 'lift_z': 0.0},
            'lfoot': {
                'airborne': True,
                'pos': (-0.22, dy * 0.14 + 0.30, 0.42),
                'knee_pole': (-0.18, +0.96, +0.20),
                'ankle_pitch': -48.0,
                'toe_pitch': -14.0,
                'max_stretch': 0.95,
            },
            'larm': {'pos': w2l(-0.18, +0.42, 1.32, -36.0), 'elbow_pole': w2l(-0.56, -0.24, -0.79, -36.0), 'pronate': 22.0},
            'rarm': {'pos': w2l(+0.22, +0.22, 1.30, -36.0), 'elbow_pole': w2l(+0.52, -0.36, -0.77, -36.0), 'pronate': 10.0},
        })),
        (6, _merge(g0, {
            # CONVINCING LEAD-LEG KNEE-FEINT CHAMBER!
            # Rear support foot deeply loaded (`-0.195m`), lead left knee raised high-forward faking a front kick,
            # right fist cocked tightly behind right cheekbone ready to explode!
            'ease': 'catmull',
            'root_pos': (+0.03, dy * 0.24, -0.192),
            'root_yaw': -46.0,
            'root_pitch': -2.0,
            'pelvis': (5.0, +3.0, -14.0),
            'torso': (-4.0, +3.0, -12.0),
            'chest': (-3.0, +3.0, -14.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.5,
            'rfoot': {'airborne': False, 'xy': r_launch, 'yaw': -18.0, 'heel_lift': 12.0, 'lift_z': 0.0},
            'lfoot': {
                'airborne': True,
                'pos': (-0.18, dy * 0.24 + 0.36, 0.56),
                'knee_pole': (-0.14, +0.96, +0.24),
                'ankle_pitch': -56.0,
                'toe_pitch': -16.0,
                'max_stretch': 0.95,
            },
            'larm': {'pos': w2l(-0.18, +0.44, 1.34, -46.0), 'elbow_pole': w2l(-0.54, -0.22, -0.81, -46.0), 'pronate': 20.0},
            'rarm': {'pos': w2l(+0.26, +0.16, 1.32, -46.0), 'elbow_pole': w2l(+0.60, -0.44, -0.66, -46.0), 'pronate': 10.0},
        })),
        (9, _merge(g0, {
            # EXPLOSIVE AIRBORNE SPRING-LAUNCH! Rear foot blasts off ground; lead left leg whips smoothly BACK!
            'ease': 'catmull',
            'root_pos': (+0.01, dy * 0.44, +0.12),
            'root_yaw': -14.0,
            'root_pitch': -8.0,
            'pelvis': (4.0, +1.0, -2.0),
            'torso': (-7.0, 0.0, +4.0),
            'chest': (-5.5, 0.0, +6.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -7.0,
            'rfoot': {
                'airborne': True,
                'pos': (+0.22, dy * 0.44 - 0.14, 0.34),
                'knee_pole': (+0.24, +0.94, +0.24),
                'ankle_pitch': -48.0,
                'toe_pitch': -14.0,
                'max_stretch': 0.96,
            },
            'lfoot': {
                'airborne': True,
                'pos': (-0.16, dy * 0.44 - 0.08, 0.46),
                'knee_pole': (-0.16, +0.90, -0.40),
                'ankle_pitch': -54.0,
                'toe_pitch': -16.0,
                'max_stretch': 0.96,
            },
            'larm': {'pos': w2l(-0.18, +0.34, 1.60, -14.0), 'elbow_pole': w2l(-0.50, -0.28, -0.82, -14.0), 'pronate': 16.0},
            'rarm': {'pos': w2l(+0.22, +0.32, 1.60, -14.0), 'elbow_pole': w2l(+0.64, -0.34, -0.69, -14.0), 'pronate': 34.0},
        })),
        (11, _merge(g0, {
            # SUPERMAN COUNTER-SCISSOR LAUNCH (`hit_on@11`, `swingshort`):
            # Lead left leg whips smoothly backward-high on a slight natural arc as right cross launches!
            'ease': 'catmull',
            'root_pos': (-0.01, dy * 0.62, +0.22),
            'root_yaw': +26.0,
            'root_pitch': -14.0,
            'root_roll': -4.0,
            'pelvis': (4.0, -3.0, +16.0),
            'torso': (-10.0, -3.0, +18.0),
            'chest': (-8.0, -3.0, +22.0),
            'rcollar': (5.0, 16.0),
            'lcollar': (1.0, -10.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -8.5,
            'head_world_roll': -3.0,
            'rfoot': {
                'airborne': True,
                'pos': (+0.20, dy * 0.62 - 0.16, 0.54),
                'knee_pole': (+0.24, +0.92, -0.30),
                'ankle_pitch': -56.0,
                'toe_pitch': -16.0,
                'max_stretch': 0.95,
            },
            'lfoot': {
                'airborne': True,
                'pos': (-0.12, dy * 0.62 - 0.46, 0.72),
                'knee_pole': (-0.12, +0.66, -0.74),
                'ankle_pitch': -60.0,
                'toe_pitch': -18.0,
                'max_stretch': 0.972,
            },
            'larm': {'pos': w2l(-0.18, +0.26, 1.66, +26.0), 'elbow_pole': w2l(-0.46, -0.34, -0.82, +26.0), 'pronate': 14.0},
            'rarm': {
                'pos': w2l(+0.10, +0.66, 1.64, +26.0),
                'elbow_pole': w2l(+0.72, -0.18, -0.67, +26.0),
                'pronate': 72.0,
                'max_stretch': 0.96,
            },
        })),
        (13, _merge(g0, {
            # Peak backward whip velocity transitioning smoothly into apex horizontal extension
            'ease': 'catmull',
            'root_pos': (-0.02, dy * 0.76, +0.22),
            'root_yaw': +44.0,
            'root_pitch': -16.0,
            'root_roll': -5.0,
            'pelvis': (4.0, -3.8, +20.0),
            'torso': (-10.8, -3.8, +22.0),
            'chest': (-8.2, -3.8, +26.0),
            'rcollar': (5.8, 19.0),
            'lcollar': (1.0, -11.5),
            'head_world_yaw': 0.0,
            'head_world_pitch': -9.2,
            'head_world_roll': -3.8,
            'rfoot': {
                'airborne': True,
                'pos': (+0.20, dy * 0.76 - 0.15, 0.56),
                'knee_pole': (+0.25, +0.92, -0.29),
                'ankle_pitch': -56.0,
                'toe_pitch': -16.0,
                'max_stretch': 0.95,
            },
            'lfoot': {
                'airborne': True,
                'pos': (-0.12, dy * 0.76 - 0.76, 0.94),
                'knee_pole': (-0.12, +0.46, -0.88),
                'ankle_pitch': -62.0,
                'toe_pitch': -18.0,
                'max_stretch': 0.978,
            },
            'larm': {'pos': w2l(-0.18, +0.24, 1.64, +44.0), 'elbow_pole': w2l(-0.44, -0.35, -0.82, +44.0), 'pronate': 12.0},
            'rarm': {
                'pos': w2l(+0.04, +0.82, 1.59, +44.0),
                'elbow_pole': w2l(+0.75, -0.15, -0.64, +44.0),
                'pronate': 86.0,
                'max_stretch': 0.980,
                'allow_punch_ext': True,
            },
        })),
        (14, _merge(g0, {
            # DEVASTATING MID-AIR SUPERMAN RIGHT CROSS APEX (`hit@14`, `hs:105`)!
            # Lead LEFT leg sweeps smoothly out-down on a subtle oval arc (`x=-0.26, z=0.84`)
            # so 3D speed stays liquid with ZERO 1D wall-bounce drop while right cross rockets through!
            'ease': 'catmull',
            'root_pos': (-0.02, dy * 0.82, +0.19),
            'root_yaw': +50.0,
            'root_pitch': -16.5,
            'root_roll': -5.0,
            'pelvis': (4.0, -4.0, +22.0),
            'torso': (-11.0, -4.0, +24.0),
            'chest': (-8.5, -4.0, +28.0),
            'rcollar': (6.0, 20.0),
            'lcollar': (1.0, -12.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -9.5,
            'head_world_roll': -4.0,
            'rfoot': {
                'airborne': True,
                'pos': (+0.20, dy * 0.82 - 0.14, 0.54),
                'knee_pole': (+0.26, +0.92, -0.28),
                'ankle_pitch': -56.0,
                'toe_pitch': -16.0,
                'max_stretch': 0.95,
            },
            'lfoot': {
                'airborne': True,
                'pos': (-0.28, dy * 0.82 - 0.78, 0.84),
                'knee_pole': (-0.28, +0.46, -0.84),
                'ankle_pitch': -60.0,
                'toe_pitch': -18.0,
                'max_stretch': 0.978,
            },
            'larm': {'pos': w2l(-0.18, +0.24, 1.61, +50.0), 'elbow_pole': w2l(-0.44, -0.36, -0.82, +50.0), 'pronate': 12.0},
            'rarm': {
                'pos': w2l(+0.02, +0.86, 1.55, +50.0),
                'elbow_pole': w2l(+0.76, -0.14, -0.63, +50.0),
                'pronate': 90.0,
                'max_stretch': 0.985,
                'allow_punch_ext': True,
            },
        })),
        (16, _merge(g0, {
            # Gradual mid-air leg-scissor recovery (4-frame smooth swing instead of 2f snap!)
            'ease': 'catmull',
            'root_pos': (-0.015, dy * 0.89, +0.11),
            'root_yaw': +32.0,
            'root_pitch': -13.0,
            'root_roll': -3.0,
            'pelvis': (3.8, -2.5, +12.0),
            'torso': (-9.5, -2.5, +14.0),
            'chest': (-7.5, -2.0, +16.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -8.5,
            'rfoot': {
                'airborne': True,
                'pos': (+0.23, dy * 0.89 - 0.16, 0.42),
                'knee_pole': (+0.27, +0.94, +0.02),
                'ankle_pitch': -40.0,
                'toe_pitch': -12.0,
                'max_stretch': 0.95,
            },
            'lfoot': {
                'airborne': True,
                'pos': (-0.30, dy * 0.89 - 0.44, 0.58),
                'knee_pole': (-0.28, +0.76, -0.58),
                'ankle_pitch': -46.0,
                'toe_pitch': -14.0,
                'max_stretch': 0.96,
            },
            'larm': {'pos': w2l(-0.17, +0.30, 1.54, +32.0), 'elbow_pole': w2l(-0.49, -0.30, -0.82, +32.0), 'pronate': 16.0},
            'rarm': {'pos': w2l(+0.16, +0.62, 1.50, +32.0), 'elbow_pole': w2l(+0.68, -0.24, -0.69, +32.0), 'pronate': 60.0},
        })),
        (17, _merge(g0, {
            # Mid-swing descent (`hit_off@17`): lead left leg passes smoothly directly underneath pelvis!
            'ease': 'catmull',
            'root_pos': (-0.01, dy * 0.93, +0.03),
            'root_yaw': +16.0,
            'root_pitch': -10.5,
            'root_roll': -1.5,
            'pelvis': (3.5, -1.5, +6.0),
            'torso': (-8.8, -1.5, +9.0),
            'chest': (-6.8, -1.2, +11.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -7.8,
            'rfoot': {
                'airborne': True,
                'pos': (+0.26, dy * 0.93 - 0.22, 0.30),
                'knee_pole': (+0.28, +0.94, +0.16),
                'ankle_pitch': -28.0,
                'toe_pitch': -8.0,
                'max_stretch': 0.95,
            },
            'lfoot': {
                'airborne': True,
                'pos': (-0.28, dy * 0.93 - 0.12, 0.38),
                'knee_pole': (-0.26, +0.94, +0.12),
                'ankle_pitch': -30.0,
                'toe_pitch': -8.0,
                'max_stretch': 0.95,
            },
            'larm': {'pos': w2l(-0.17, +0.36, 1.45, +16.0), 'elbow_pole': w2l(-0.52, -0.28, -0.81, +16.0), 'pronate': 18.0},
            'rarm': {'pos': w2l(+0.22, +0.42, 1.41, +16.0), 'elbow_pole': w2l(+0.62, -0.32, -0.72, +16.0), 'pronate': 38.0},
        })),
        (18, _merge(gN, {
            # Unhurried lead-leg reach-forward (`airborne: False, lift_z=0.145` -> ZERO airborne switch snap!)
            'ease': 'catmull',
            'root_pos': (-0.008, dy * 0.96, -0.055),
            'root_yaw': +2.0,
            'root_pitch': -9.5,
            'root_roll': -0.5,
            'pelvis': (3.5, -0.6, +1.0),
            'torso': (-8.8, -0.6, +7.0),
            'chest': (-6.8, +0.2, +9.0),
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.16 + dy * 0.96), 'yaw': 8.0, 'heel_lift': 10.0, 'lift_z': 0.145},
            'rfoot': {'airborne': False, 'xy': (+0.27, -0.27 + dy * 0.96), 'yaw': -36.0, 'heel_lift': 14.0, 'lift_z': 0.085},
            'larm': {'pos': w2l(-0.165, +0.40, 1.40, +2.0), 'elbow_pole': w2l(-0.54, -0.26, -0.80, +2.0), 'pronate': 20.0},
            'rarm': {'pos': w2l(+0.20, +0.34, 1.36, +2.0), 'elbow_pole': w2l(+0.56, -0.34, -0.76, +2.0), 'pronate': 26.0},
        })),
        (19, _merge(gN, {
            # Smooth progressive touchdown approach (`lift_z=0.068m`, silky deceleration!)
            'ease': 'catmull',
            'root_pos': (-0.004, dy * 0.98, -0.140),
            'root_yaw': -10.0,
            'root_pitch': -9.2,
            'root_roll': 0.0,
            'pelvis': (3.5, 0.0, -3.0),
            'torso': (-9.2, 0.0, +6.0),
            'chest': (-7.0, +0.8, +8.0),
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.26 + dy * 0.98), 'yaw': 8.0, 'heel_lift': 5.0, 'lift_z': 0.068},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.29 + dy * 0.99), 'yaw': -36.0, 'heel_lift': 10.0, 'lift_z': 0.024},
            'larm': {'pos': w2l(-0.16, +0.43, 1.33, -10.0), 'elbow_pole': w2l(-0.56, -0.24, -0.79, -10.0), 'pronate': 23.0},
            'rarm': {'pos': w2l(+0.185, +0.28, 1.29, -10.0), 'elbow_pole': w2l(+0.51, -0.35, -0.78, -10.0), 'pronate': 15.0},
        })),
        (20, _merge(gN, {
            # CLEAN ATHLETIC TWO-FOOT LANDING CATCH (`snd_footstep@20`, `-0.205m` real weight squash!)
            'ease': 'catmull',
            'root_pos': (0.00, dy * 0.995, -0.205),
            'root_yaw': -18.0,
            'root_pitch': -9.5,
            'root_roll': 0.0,
            'pelvis': (3.8, 0.0, -4.0),
            'torso': (-10.0, 0.0, +6.0),
            'chest': (-7.5, +1.0, +8.0),
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.305 + dy * 0.995), 'yaw': 8.0, 'heel_lift': 2.0, 'lift_z': 0.020},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 8.0, 'lift_z': 0.004},
            'larm': {'pos': w2l(-0.16, +0.44, 1.27, -18.0), 'elbow_pole': w2l(-0.56, -0.24, -0.79, -18.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.23, -18.0), 'elbow_pole': w2l(+0.50, -0.36, -0.79, -18.0), 'pronate': 12.0},
        })),
        (21, _merge(gN, {
            # Rising cleanly out of landing cushion @ cc:combo (`f21`, `lift_z=0.004m` -> 0 JERK_SPIKE!)
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.158),
            'root_yaw': -22.0,
            'root_pitch': -7.5,
            'pelvis': (3.0, 0.0, -4.0),
            'torso': (-7.5, 0.0, +6.0),
            'chest': (-5.8, +1.0, +8.0),
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.318 + dy), 'yaw': 8.0, 'heel_lift': 2.0, 'lift_z': 0.004},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 10.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.33, -22.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -22.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.29, -22.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -22.0), 'pronate': 10.0},
        })),
        (22, _merge(gN, {
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.148),
            'root_yaw': -24.0,
            'root_pitch': -6.9,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 2.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 10.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.35, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.31, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (24, _merge(gN, {
            # Smooth continuous athletic rise (no dead tail freeze!)
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.136),
            'root_yaw': -24.0,
            'root_pitch': -6.4,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 3.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 11.0, 'lift_z': 0.0},
            'larm': {'pos': w2l(-0.16, +0.44, 1.36, -24.0), 'elbow_pole': w2l(-0.56, -0.22, -0.80, -24.0), 'pronate': 24.0},
            'rarm': {'pos': w2l(+0.18, +0.26, 1.32, -24.0), 'elbow_pole': w2l(+0.48, -0.34, -0.81, -24.0), 'pronate': 10.0},
        })),
        (26, _merge(gN, {
            'ease': 'catmull',
            'root_pos': (0.00, dy, -0.118),
            'root_yaw': -24.0,
            'root_pitch': -5.8,
            'lfoot': {'airborne': False, 'xy': (-0.26, +0.32 + dy), 'yaw': 8.0, 'heel_lift': 4.0, 'lift_z': 0.0},
            'rfoot': {'airborne': False, 'xy': (+0.28, -0.30 + dy), 'yaw': -36.0, 'heel_lift': 12.0, 'lift_z': 0.0},
        })),
        (N, _merge(gN, {'lfoot': {'airborne': False}, 'rfoot': {'airborne': False}})),
    ]
    return {
        'name': 'rk_tk_superman',
        'description': 'Teras Kasi jumping Superman punch (lead-leg feint -> rear leg whip + right cross, 28f / 0.933s)',
        'wield': None,
        'loop': False,
        'num_frames': N,
        'transtime': 0.10,
        'events': [
            (3, 'snd_footstep'),
            (11, 'swingshort'),
            (11, 'hit_on'),
            (14, 'hit'),
            (14, 'hs:105'),
            (17, 'hit_off'),
            (20, 'snd_footstep'),
            (21, 'cc:dodge'),
            (21, 'cc:combo'),
        ],
        'poses': sample_clip_poses(beats, N, loop=False, stagger={
            'root_yaw': -1.0, 'pelvis': -1.4, 'torso': -0.7, 'chest': -0.35,
            'rarm': +0.6, 'larm': +0.4, 'lfoot': +0.4,
        }),
    }


TERAS_KASI_BUILDERS = [
    build_rk_tk_shinkick,
    build_rk_tk_lowknee,
    build_rk_tk_legkick,
    build_rk_tk_highknee,
    build_rk_tk_highkick,
    build_rk_tk_jumpknee,
    build_rk_tk_superman,
]


def _load_solver():
    """Load s_female02 + pmbim rest rigs and construct K2RigSolverV2."""
    author_v2.clear_scene()
    C.enable_addon()
    from io_scene_kotor.constants import ImportOptions
    from io_scene_kotor.format.mdl.reader import MdlReader

    opts = ImportOptions()
    opts.import_geometry = True
    opts.import_animations = False
    opts.build_materials = False
    opts.build_armature = False
    opts.import_walkmeshes = False

    m_sf02 = MdlReader(os.path.join(REF_DIR, 's_female02.mdl')).load()
    root_sf02 = m_sf02.add_to_collection(bpy.context.collection, opts)
    bpy.context.view_layer.update()
    sf02_rest = author_v2.collect_rest_map(root_sf02)

    author_v2.clear_scene()
    C.enable_addon()
    m_pmbim = MdlReader(os.path.join(REF_DIR, 'pmbim.mdl')).load()
    root_pmbim = m_pmbim.add_to_collection(bpy.context.collection, opts)
    bpy.context.view_layer.update()

    return ik_solver_v2.K2RigSolverV2(root_pmbim, sf02_rest)


def _solve_single_clip(solver, clip):
    """Solve one clip through K2RigSolverV2 + C2 post-smoothing + FK diagnostics."""
    name = clip['name']
    assert len(name) <= 16 and name.isascii() and name == name.lower(), f'Invalid ResRef: {name!r}'
    author_v2.assert_valid_mdl_name(name, 'clip')
    for _ev_f, ev_nm in clip['events']:
        author_v2.assert_valid_mdl_name(ev_nm, f'event({name})')

    frame_solutions, cloth_stats = solver.solve_clip(clip['poses'], loop=clip['loop'])

    tracks_pos = {}
    tracks_rot = {}
    prev_q = {}
    min_toe_z = 999.0
    impossible_frames = []

    for frame, rd_pm, lrots, diag in frame_solutions:
        if diag.get('impossible_r_elbow') or diag.get('impossible_l_elbow'):
            impossible_frames.append((frame, diag.get('impossible_r_elbow'), diag.get('impossible_l_elbow')))
        rd_sf02 = rd_pm / ik_solver_v2.PMBAM_TO_SF02_SCALE
        tracks_pos.setdefault('rootdummy', []).append((frame, rd_sf02))
        for bname, q in lrots.items():
            if bname == 'cutscenedummy':
                continue
            qn = q.normalized()
            if bname in prev_q and prev_q[bname].dot(qn) < 0.0:
                qn = -qn
            prev_q[bname] = qn
            tracks_rot.setdefault(bname, []).append((frame, qn))
        for side in ('lfoot', 'rfoot'):
            min_toe_z = min(min_toe_z, diag['feet'][side]['min_toe_z'])

    author_v2.smooth_solved_tracks(
        name, tracks_pos, tracks_rot, frame_solutions, solver,
        loop=clip['loop'], poses_list=clip.get('poses')
    )

    if min_toe_z < -0.005:
        raise RuntimeError(f'{name}: floor clipping violation min_toe_z={min_toe_z:+.4f}m')
    if impossible_frames:
        raise RuntimeError(f'{name}: impossible elbow pole detected on frames {impossible_frames}')

    # Rich biomechanical diagnostics per clip
    n_f = len(tracks_pos['rootdummy'])
    p_pel0 = None
    max_dy = 0.0
    max_dz = 0.0
    max_rf_z = 0.0
    max_lf_z = 0.0
    max_rk_z = 0.0
    max_rh_y = -99.0
    for fi in range(n_f):
        rd_pm = tracks_pos['rootdummy'][fi][1] * ik_solver_v2.PMBAM_TO_SF02_SCALE
        lrots_i = {bn: lst[fi][1] for bn, lst in tracks_rot.items() if len(lst) == n_f}
        cp, cr = {}, {}
        p_pel, _ = solver._fk(lrots_i, rd_pm, 'pelvis_g', cp, cr)
        p_rf, _ = solver._fk(lrots_i, rd_pm, 'rfoot_g', cp, cr)
        p_lf, _ = solver._fk(lrots_i, rd_pm, 'lfoot_g', cp, cr)
        p_rk, _ = solver._fk(lrots_i, rd_pm, 'rshin_g', cp, cr)
        p_rh, _ = solver._fk(lrots_i, rd_pm, 'rhand_g', cp, cr)
        if p_pel0 is None:
            p_pel0 = p_pel.copy()
        max_dy = max(max_dy, p_pel.y - p_pel0.y)
        max_dz = max(max_dz, p_pel.z - p_pel0.z)
        max_rf_z = max(max_rf_z, p_rf.z)
        max_lf_z = max(max_lf_z, p_lf.z)
        max_rk_z = max(max_rk_z, p_rk.z)
        max_rh_y = max(max_rh_y, p_rh.y - p_pel.y)

    print(
        f"[TK_QA] {name:16s} {clip['num_frames']:2d}f ({clip['num_frames']/30.0:.3f}s) "
        f"dy={max_dy:+.3f}m dz={max_dz:+.3f}m rfootZ={max_rf_z:.2f} lfootZ={max_lf_z:.2f} "
        f"rkneeZ={max_rk_z:.2f} rhandFwd={max_rh_y:+.2f} toeZ={min_toe_z:+.4f} "
        f"clothZ={cloth_stats['min_cloth_particle_z_m']:.3f}m"
    )
    return {
        'meta': clip,
        'tracks_pos': tracks_pos,
        'tracks_rot': tracks_rot,
    }


def _make_pbr_mat(name, base_rgba, roughness=0.65, metallic=0.0):
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get('Principled BSDF')
    if bsdf:
        bsdf.inputs['Base Color'].default_value = base_rgba
        bsdf.inputs['Roughness'].default_value = roughness
        bsdf.inputs['Metallic'].default_value = metallic
    return mat


def _set_mat(obj, mat):
    if obj.type != 'MESH':
        return
    obj.data.materials.clear()
    obj.data.materials.append(mat)


def export_unarmed_pmbim_glb(mdl_path, clip_name, out_glb):
    """Export rigged UNARMED PMBIM + directional head proxy animated by `clip_name` to `.glb`."""
    author_v2.clear_scene()
    C.enable_addon()
    from io_scene_kotor.constants import ImportOptions
    from io_scene_kotor.format.mdl.reader import MdlReader
    from io_scene_kotor.scene import armature as kb_arm

    opts = ImportOptions()
    opts.import_geometry = True
    opts.import_animations = False
    opts.build_materials = False
    opts.build_armature = False
    opts.import_walkmeshes = False

    m_pmbim = MdlReader(os.path.join(REF_DIR, 'pmbim.mdl')).load()
    root = m_pmbim.add_to_collection(bpy.context.collection, opts)

    a0 = root.kb.anim_list.add()
    a0.name = '_placeholder'
    a0.frame_start = 0
    a0.frame_end = 0

    m_anim = MdlReader(mdl_path).load()
    m_anim.create_animations(root, root.kb.animscale)

    f0 = None
    f1 = None
    for a in root.kb.anim_list:
        if a.name.lower() == clip_name.lower():
            f0 = int(a.frame_start)
            f1 = int(a.frame_end)
            break
    if f0 is None:
        raise RuntimeError(f'Clip {clip_name!r} not found in {mdl_path}')

    arm_obj = kb_arm.rebuild_armature(root)
    if not arm_obj:
        raise RuntimeError('Failed to build PMBIM armature for GLB export')
    kb_arm.apply_object_keyframes(root, arm_obj)

    num_frames = f1 - f0
    if arm_obj.animation_data and arm_obj.animation_data.action:
        act = arm_obj.animation_data.action
        for fc in act.fcurves:
            kept = []
            for kp in fc.keyframe_points:
                fr = kp.co.x
                if f0 - 0.1 <= fr <= f1 + 0.1:
                    kept.append((fr - f0, kp.co.y))
            fc.keyframe_points.clear()
            for fr_new, val in kept:
                kp = fc.keyframe_points.insert(fr_new, val, options={'FAST'})
                kp.interpolation = 'LINEAR'
            fc.update()
        act.name = clip_name

    keep_objs = [arm_obj]
    mat_robe = _make_pbr_mat('Mat_Robe', (0.28, 0.18, 0.13, 1.0), roughness=0.82)
    mat_apron = _make_pbr_mat('Mat_Apron', (0.56, 0.44, 0.30, 1.0), roughness=0.78)
    mat_sleeve = _make_pbr_mat('Mat_Sleeve', (0.36, 0.25, 0.18, 1.0), roughness=0.80)
    mat_tunic = _make_pbr_mat('Mat_Tunic', (0.76, 0.78, 0.82, 1.0), roughness=0.62)
    mat_boots = _make_pbr_mat('Mat_Boots', (0.16, 0.18, 0.22, 1.0), roughness=0.50)
    mat_skin = _make_pbr_mat('Mat_Skin', (0.84, 0.68, 0.56, 1.0), roughness=0.55)
    mat_visor = _make_pbr_mat('Mat_Visor', (0.10, 0.14, 0.20, 1.0), roughness=0.25, metallic=0.6)

    for o in list(bpy.data.objects):
        if o.type == 'MESH':
            if not o.kb.render:
                bpy.data.objects.remove(o, do_unlink=True)
                continue
            nm = o.name.lower()
            if nm == 'robe_geo':
                _set_mat(o, mat_robe)
            elif nm == 'apron_geo':
                _set_mat(o, mat_apron)
            elif nm in ('larm_geo', 'rarm_geo'):
                _set_mat(o, mat_sleeve)
            elif nm == 'torso_geo':
                _set_mat(o, mat_tunic)
            elif nm in ('lhand_n', 'rhand_n'):
                _set_mat(o, mat_skin)
            elif 'foot' in nm or 'leg' in nm or 'boot' in nm or 'shin' in nm:
                _set_mat(o, mat_boots)
            else:
                _set_mat(o, mat_tunic)
            keep_objs.append(o)

    def _find_bone_name(target_lower):
        for b in arm_obj.data.bones:
            if b.name.lower() == target_lower:
                return b.name
        return None

    headhook_bn = _find_bone_name('headhook')
    if headhook_bn:
        anim_src = next((a for a in m_anim.animations if a.name.lower() == clip_name.lower()), None)

        def _find_anim_node(node, t_lo):
            if node.name.lower() == t_lo:
                return node
            for c in node.children:
                r = _find_anim_node(c, t_lo)
                if r:
                    return r
            return None

        def _build_bone_child_empty(enm, parent_obj, parent_bone_name, loc, anim_node_name):
            emp = bpy.data.objects.new(enm, None)
            bpy.context.collection.objects.link(emp)
            emp.parent = parent_obj
            if parent_bone_name:
                emp.parent_type = 'BONE'
                emp.parent_bone = parent_bone_name
            emp.location = loc
            emp.rotation_mode = 'QUATERNION'
            emp.rotation_quaternion = (1.0, 0.0, 0.0, 0.0)
            if anim_src:
                nd = _find_anim_node(anim_src.root_node, anim_node_name)
                if nd and 'orientation' in nd.keyframes:
                    ad = emp.animation_data_create()
                    act = bpy.data.actions.new(f'act_{enm}')
                    ad.action = act
                    if bpy.app.version >= (4, 4):
                        slot = act.slots.new(id_type='OBJECT', name=emp.name)
                        ad.action_slot = slot
                    fcs = [act.fcurves.new(data_path='rotation_quaternion', index=i) for i in range(4)]
                    for row in nd.keyframes['orientation']:
                        fr = round(row[0] * 30.0)
                        qw, qx, qy, qz = row[4], row[1], row[2], row[3]
                        for i, v in enumerate((qw, qx, qy, qz)):
                            kp = fcs[i].keyframe_points.insert(fr, v, options={'FAST'})
                            kp.interpolation = 'LINEAR'
                    for fc in fcs:
                        fc.update()
            keep_objs.append(emp)
            return emp

        hb = arm_obj.data.bones[headhook_bn]
        tail_offset = -(hb.tail_local - hb.head_local)
        neck_emp = _build_bone_child_empty(
            'viz_neck', arm_obj, headhook_bn,
            (tail_offset.x, tail_offset.y - 0.025, tail_offset.z + 0.005), 'neck_g'
        )
        head_emp = _build_bone_child_empty('viz_head', neck_emp, None, (0.0, 0.015, 0.085), 'head_g')

        bpy.ops.mesh.primitive_uv_sphere_add(segments=16, ring_count=10, radius=1.0, location=(0, 0, 0))
        skull = bpy.context.active_object
        skull.name = 'viz_skull'
        skull.parent = head_emp
        skull.scale = (0.088, 0.105, 0.118)
        skull.location = (0.0, 0.012, 0.055)
        _set_mat(skull, mat_skin)
        keep_objs.append(skull)

        bpy.ops.mesh.primitive_cylinder_add(vertices=12, radius=0.055, depth=0.10, location=(0, 0, 0))
        neck_m = bpy.context.active_object
        neck_m.name = 'viz_neck_mesh'
        neck_m.parent = neck_emp
        neck_m.location = (0.0, 0.01, 0.04)
        _set_mat(neck_m, mat_skin)
        keep_objs.append(neck_m)

        bpy.ops.mesh.primitive_cube_add(size=1.0, location=(0, 0, 0))
        visor = bpy.context.active_object
        visor.name = 'viz_visor'
        visor.parent = head_emp
        visor.scale = (0.145, 0.045, 0.032)
        visor.location = (0.0, 0.095, 0.068)
        _set_mat(visor, mat_visor)
        keep_objs.append(visor)

    sc = bpy.context.scene
    sc.render.fps = 30
    sc.frame_start = 0
    sc.frame_end = num_frames

    bpy.ops.object.select_all(action='DESELECT')
    for o in keep_objs:
        if o.name in bpy.data.objects:
            o.select_set(True)

    os.makedirs(os.path.dirname(os.path.abspath(out_glb)), exist_ok=True)
    bpy.ops.export_scene.gltf(
        filepath=out_glb,
        export_format='GLB',
        use_selection=True,
        export_animations=True,
        export_frame_range=True,
        export_frame_step=1,
        export_force_sampling=True,
        export_def_bones=False,
        export_bake_animation=True,
    )
    print(f'[GLB] Exported {out_glb} ({os.path.getsize(out_glb):,} bytes, frames 0..{num_frames})')


def main():
    argv = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []
    ap = argparse.ArgumentParser()
    ap.add_argument('--solo', action='store_true', help='Solve & export only the 7 Teras Kasi clips (fast iteration)')
    ap.add_argument('--full', action='store_true', help='Solve & export all 141 V20 + rk_echo_stagger + 7 Teras Kasi clips (149 total)')
    ap.add_argument('--clips', default='', help='Optional comma-separated subset of Teras Kasi clip names for --solo')
    ap.add_argument('--out-mdl', required=True, help='Destination .mdl path (strictly inside isolated worktree or scratch)')
    ap.add_argument('--out-glb-dir', default='', help='Optional output directory for unarmed PMBIM .glb files (one per TK clip)')
    args = ap.parse_args(argv)

    if not args.solo and not args.full:
        raise ValueError('Specify either --solo or --full')

    t0 = time.time()
    out_mdl = os.path.abspath(args.out_mdl)

    # Safety guard: NEVER allow writing into root main or reports/combat-engine/pack!
    norm = out_mdl.lower().replace('/', '\\')
    if '\\project-redemption\\pack\\' in norm or '\\reports\\combat-engine\\pack\\' in norm:
        raise RuntimeError(f'SAFETY BLOCK: refusing to write outside isolated worktree/scratch: {out_mdl}')

    want_clips = [c.strip().lower() for c in args.clips.split(',') if c.strip()]
    builders = TERAS_KASI_BUILDERS
    if want_clips:
        builders = [fn for fn in TERAS_KASI_BUILDERS if fn()['name'].lower() in want_clips]
        if not builders:
            raise ValueError(f'No Teras Kasi clips matched --clips={args.clips!r}')

    if args.solo:
        solver = _load_solver()
        solved_tk = [_solve_single_clip(solver, fn()) for fn in builders]
        author_v2.export_v2_supermodel(out_mdl, solved_tk)
        exported_names = [s['meta']['name'] for s in solved_tk]
    else:
        # Full 149-clip build: preserve all 141 V20 clips + rk_echo_stagger (#142) + 7 Teras Kasi (#143..#149)!
        solved_v20, _qa = author_v2.solve_all_v2_clips()
        solver = _load_solver()
        echo_solved = build_echo_stagger._solve_single_clip(solver, build_echo_stagger.build_rk_echo_stagger())
        solved_tk = [_solve_single_clip(solver, fn()) for fn in TERAS_KASI_BUILDERS]
        solved_all = solved_v20 + [echo_solved] + solved_tk
        assert len(solved_all) == 149, f'Expected 149 clips (141 V20 + 1 Echo + 7 Teras Kasi), got {len(solved_all)}'
        author_v2.export_v2_supermodel(out_mdl, solved_all)
        exported_names = [s['meta']['name'] for s in solved_tk]

    if args.out_glb_dir:
        glb_dir = os.path.abspath(args.out_glb_dir)
        os.makedirs(glb_dir, exist_ok=True)
        for cname in exported_names:
            export_unarmed_pmbim_glb(out_mdl, cname, os.path.join(glb_dir, f'{cname}.glb'))

    print(f'[DONE] build_teras_kasi_moveset completed in {time.time() - t0:.2f}s -> {out_mdl}')


if __name__ == '__main__':
    try:
        main()
    except Exception:
        import traceback
        traceback.print_exc()
        sys.exit(1)
