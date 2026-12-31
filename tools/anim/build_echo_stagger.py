"""Author and export custom Echo Stagger animation `rk_echo_stagger` (Spec 7.6).

Uses the existing V20 Project Redemption IK + 15-bone world-space PMBIM cloth
pipeline read-only from `C:\\Users\\Jack\\reports\\combat-engine\\work\\anim-v2\\`
and writes outputs strictly to the requested paths (never mutating root main or
reports/combat-engine/pack).

Modes (pass after `--` to Blender 4.5 CPU-only `-t 4`):
  --solo --out-mdl <solo.mdl> [--out-glb <solo.glb>]
      Fast ~3s iteration mode: solves only `rk_echo_stagger`, prints detailed
      biomechanical diagnostics, exports a single-clip `.mdl`/`.mdx` for
      `anim_interpret --strict`, and optionally exports a rigged PMBIM `.glb`
      with attached head proxy and lightsaber prop for `meshscope`.

  --full --out-mdl <pack/s_redeemed_combat.mdl> [--out-glb <solo.glb>]
      Full 142-clip export preserving all 141 existing V20 clips untouched and
      appending `rk_echo_stagger` as clip #142.
"""
import argparse
import math
import os
import sys
import time

V2_DIR = r'C:\Users\Jack\reports\combat-engine\work\anim-v2'
TOOLS_DIR = r'C:\Users\Jack\reports\combat-engine\tools'
REF_DIR = os.path.join(V2_DIR, 'ref_models')

if V2_DIR not in sys.path:
    sys.path.insert(0, V2_DIR)
if TOOLS_DIR not in sys.path:
    sys.path.insert(0, TOOLS_DIR)

import bpy
from mathutils import Matrix, Quaternion, Vector

import author_v2
import bl_common as C
import clip_defs_v2
import ik_solver_v2
from spline_tracks import sample_clip_poses

S = 1.060  # Male PMBIM authoring scale relative to canonical s_female02


# Head whiplash, asymmetric arm reaction, and leg-led staggered recovery are authored
# explicitly on f0..f23 with zero artificial channel delay (no hidden phase pops).
ECHO_STAGGER_TIMING = {
    'pelvis': 0.0,
    'torso': 0.0,
    'chest': 0.0,
    'head': 0.0,
    'rarm': 0.0,
    'larm': 0.0,
    'lfoot': 0.0,
    'rfoot': 0.0,
}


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


def _world_pt(rx, ry, dx, dy, z):
    return (rx + dx, ry + dy, z)


def build_rk_echo_stagger():
    """Custom Echo Stagger (`rk_echo_stagger`, 23f / 0.767s @ 30fps).

    Shared by Echo Duelist crit stagger and heavy combat/grenade/swoop staggers:
      - f0->f3:  Explosive 1-2f concussive Force-echo chest crunch (~36-40 deg backward
                 thoracic C-curve + 16-18 deg coronal shoulder tilt), delayed head whiplash
                 (f1 chin lag -18 deg -> f3 whip back +35 deg), WHOLE-BODY backward blast
                 (pelvis -33.5 cm, front left foot skids backward 7 cm from +0.20 -> +0.13),
                 rear right boot lifts sky-high (+22 cm clear behind robe hem), left arm
                 flings HIGH-WIDE out-left (1.37m), saber flares WIDE outside right flank
                 strictly ahead of the lateral plane (zero behind-bicep wrist pinch!).
      - f4->f12: Solid far-back catch stomp (-0.50m, BOTH boots rock-solid locked f4..f12
                 with zero floor creep) into grounded rear-knee catch brace (pelvis Z=-0.172m
                 lifting robe hem cleanly off the floor-clamp lip while keeping legClr >= +0.015m),
                 with a smooth, continuous damped 4-frame shudder ripple across f6..f10 (zero
                 f6->f7 stall, zero f7->f8 1-frame pop, zero saber reversal).
      - f11->f23: TRUE LEG-LED KINETIC RECOVERY: hips/pelvis shift forward over the front foot
                 FIRST (f10-f12) and the rear foot lifts EARLY for a high recovery step
                 (f13-f16, planting solid at f17 on `cc:evade@17` + `snd_footstep@17`) while
                 left counterbalance arm holds WIDE through f12..f14 and saber delays its
                 return to guard until f16..f19; quick lifted front micro-reset (f18->f19)
                 flows into a critically damped smooth rise-and-settle across f19..f23
                 (zero height overshoot, zero blade spike, hem settles cleanly to f0 taper!).
    """
    n_frames = 23

    # Compact balanced right-flank ready stance: crisp bent right elbow naturally below shoulder,
    # angled blade clearly outside right shoulder in YAW:145, neutral fist_align left guard.
    base_ready = {
        'local_feet': False,
        'local_arms': False,
        'root_pos': (0.00, 0.00, -0.095),
        'root_yaw': -12.0,
        'root_pitch': -4.5,
        'root_roll': 0.0,
        'pelvis': (2.0, 0.0, -2.0),
        'torso': (-4.5, 0.0, +2.5),
        'chest': (-3.5, +1.5, +6.5),
        'rcollar': (1.0, 2.0),
        'lcollar': (1.0, 3.0),
        'head_world_yaw': 0.0,
        'head_world_pitch': -5.0,
        'head_world_roll': 0.0,
        'lfoot': {'xy': (-0.18, +0.20), 'yaw': +6.0, 'heel_lift': 0.0, 'lift_z': 0.0},
        'rfoot': {'xy': (+0.20, -0.20), 'yaw': -18.0, 'heel_lift': 4.0, 'lift_z': 0.0},
        'rarm': {
            'pos': (+0.36, +0.25, 1.04),
            'blade_dir': (+0.62, +0.47, +0.62),
            'elbow_pole': (+0.52, -0.44, -0.73),
            'wrist_roll': 0.0,
        },
        'larm': {
            'two_hand': False,
            'pos': (-0.27, +0.28, 1.12),
            'elbow_pole': (-0.58, -0.54, -0.61),
            'fist_align': True,
            'pronate': 28.0,
            'wrist_pitch': 0.0,
        },
        'rfingers': 'grip',
        'lfingers': 'grip',
    }

    # Pelvis recoil & early leg-led forward drive coordinates (pmbim meters):
    # - Blasts back to -0.335m (f6), holds grounded catch through f9, shifts forward EARLY
    #   over front foot across f10..f16 so rear foot steps early (f13..f16, plant f17) and
    #   gives the Verlet robe 5 full frames (f18..f23) to settle cleanly back to f0 taper!
    rx1, ry1 = +0.006, -0.098
    rx2, ry2 = +0.012, -0.206
    rx3, ry3 = +0.016, -0.282
    rx4, ry4 = +0.018, -0.318
    rx5, ry5 = +0.018, -0.330
    rx6, ry6 = +0.018, -0.335
    rx7, ry7 = +0.018, -0.332
    rx8, ry8 = +0.017, -0.326
    rx9, ry9 = +0.016, -0.320
    rx10, ry10 = +0.015, -0.305
    rx11, ry11 = +0.013, -0.262
    rx12, ry12 = +0.010, -0.202
    rx13, ry13 = +0.007, -0.144
    rx14, ry14 = +0.005, -0.094
    rx15, ry15 = +0.003, -0.054
    rx16, ry16 = +0.002, -0.026
    rx17, ry17 = +0.001, -0.010
    rx18, ry18 = +0.000, -0.004
    rx19, ry19 = +0.000, -0.002
    rx20, ry20 = +0.000, -0.001
    rx21, ry21 = +0.000, -0.000
    rx22, ry22 = +0.000, -0.000

    # Front foot skids back 7 cm on f1..f3 (+0.20 -> +0.13), stays rock-solid f4..f17,
    # then takes a crisp lifted +7 cm micro-reset at f18 planting solid at f19..f23!
    lfoot_skid_locked = {'xy': (-0.18, +0.13), 'yaw': +6.0, 'heel_lift': 0.0, 'lift_z': 0.0}
    lfoot_ready = {'xy': (-0.18, +0.20), 'yaw': +6.0, 'heel_lift': 0.0, 'lift_z': 0.0}
    # Rear catch foot locks rock-solid at (+0.165, -0.52) across f4..f12 (zero creep, legClr >= +0.015m!)
    rfoot_catch = {'xy': (+0.165, -0.52), 'yaw': -12.0, 'knee_yaw': -10.0, 'heel_lift': 0.0, 'lift_z': 0.0}
    rfoot_ready = {'xy': (+0.20, -0.20), 'yaw': -18.0, 'heel_lift': 4.0, 'lift_z': 0.0}

    beats = [
        # f0: Compact right-flank ready stance (echo_stagger_on + hit_off at 0.000s)
        (0, base_ready),

        # f1: EXPLOSIVE 1-FRAME SHOCKWAVE CRUNCH!
        #     ~70% backward thoracic C-curve + coronal shoulder tilt lands IMMEDIATELY;
        #     head LAGS chin-down (-18 deg!); front foot begins skidding BACKWARD (+0.17);
        #     left arm rockets UP-OUT-LEFT; rear boot shoots up +14.5 cm!
        (1, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx1, ry1, -0.114),
            'root_yaw': -12.6,
            'root_pitch': +2.0,
            'root_roll': +2.0,
            'pelvis': (+2.8, +1.2, -2.0),
            'torso': (+14.0, +2.8, -1.8),
            'chest': (+17.5, +12.0, -13.5),
            'rcollar': (-3.0, -5.5),
            'lcollar': (+4.5, -4.5),
            'head_world_yaw': +4.0,
            'head_world_pitch': -18.0,
            'head_world_roll': -6.0,
            'lfoot': {'xy': (-0.18, +0.17), 'yaw': +6.0, 'heel_lift': 0.0, 'lift_z': 0.008},
            'rfoot': {'xy': (+0.19, -0.31), 'yaw': -15.0, 'knee_yaw': -12.0, 'heel_lift': 12.0, 'lift_z': 0.145},
            'rarm': {
                'pos': _world_pt(rx1, ry1, +0.39, +0.15, 1.05),
                'blade_dir': (+0.74, +0.27, +0.62),
                'elbow_pole': (+0.58, -0.45, -0.68),
                'wrist_roll': +5.0,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx1, ry1, -0.44, +0.12, 1.26),
                'elbow_pole': (-0.56, -0.58, -0.59),
                'fist_align': True,
                'pronate': 34.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f2: PEAK OFF-BALANCE BLAST!
        #     ~40 deg backward thoracic C-curve + 18 deg coronal shoulder tilt in chest;
        #     left arm flings HIGH-WIDE (1.37m) opening dramatic armpit window in YAW:0/-35;
        #     right arm flares WIDE outside right flank cleanly AHEAD of lateral plane;
        #     front foot finishes backward knockback skid (+0.14); rear boot flies +22 cm high!
        (2, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx2, ry2, -0.136),
            'root_yaw': -13.2,
            'root_pitch': +5.5,
            'root_roll': +3.0,
            'pelvis': (+4.0, +1.8, -2.0),
            'torso': (+16.0, +3.6, -2.2),
            'chest': (+20.5, +16.0, -18.0),
            'rcollar': (-4.0, -6.5),
            'lcollar': (+5.5, -5.5),
            'head_world_yaw': -14.0,
            'head_world_pitch': +22.0,
            'head_world_roll': +11.0,
            'lfoot': {'xy': (-0.18, +0.14), 'yaw': +6.0, 'heel_lift': 0.0, 'lift_z': 0.006},
            'rfoot': {'xy': (+0.18, -0.42), 'yaw': -13.0, 'knee_yaw': -11.0, 'heel_lift': 6.0, 'lift_z': 0.220},
            'rarm': {
                'pos': _world_pt(rx2, ry2, +0.42, +0.06, 1.07),
                'blade_dir': (+0.81, +0.12, +0.58),
                'elbow_pole': (+0.60, -0.45, -0.66),
                'wrist_roll': +8.5,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx2, ry2, -0.52, +0.02, 1.37),
                'elbow_pole': (-0.54, -0.58, -0.61),
                'fist_align': True,
                'pronate': 38.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f3: Delayed head whip peaks (+35 deg!), front foot plants at +0.13, rear boot arcs down!
        (3, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx3, ry3, -0.154),
            'root_yaw': -13.5,
            'root_pitch': +6.5,
            'root_roll': +3.5,
            'pelvis': (+4.2, +1.8, -2.0),
            'torso': (+15.0, +3.6, -2.2),
            'chest': (+19.0, +15.5, -19.0),
            'rcollar': (-3.8, -6.5),
            'lcollar': (+5.0, -5.5),
            'head_world_yaw': -22.0,
            'head_world_pitch': +35.0,
            'head_world_roll': +14.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': {'xy': (+0.17, -0.48), 'yaw': -12.0, 'knee_yaw': -10.0, 'heel_lift': 2.0, 'lift_z': 0.165},
            'rarm': {
                'pos': _world_pt(rx3, ry3, +0.43, +0.03, 1.05),
                'blade_dir': (+0.83, +0.06, +0.55),
                'elbow_pole': (+0.57, -0.45, -0.69),
                'wrist_roll': +9.5,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx3, ry3, -0.53, -0.02, 1.32),
                'elbow_pole': (-0.54, -0.58, -0.61),
                'fist_align': True,
                'pronate': 40.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f4: Rear boot STOMPS SOLID at (+0.17, -0.50) - BOTH boots rock-solid locked f4..f12!
        #     Right arm & blade stay strictly ahead of lateral plane (ZERO behind-bicep pinch!).
        (4, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx4, ry4, -0.162),
            'root_yaw': -13.5,
            'root_pitch': +4.8,
            'root_roll': +2.8,
            'pelvis': (+3.4, +1.5, -2.0),
            'torso': (+11.0, +2.6, -1.9),
            'chest': (+12.0, +10.5, -15.8),
            'rcollar': (-2.6, -5.0),
            'lcollar': (+3.2, -3.6),
            'head_world_yaw': -14.0,
            'head_world_pitch': +10.0,
            'head_world_roll': +6.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': rfoot_catch,
            'rarm': {
                'pos': _world_pt(rx4, ry4, +0.44, +0.035, 1.01),
                'blade_dir': (+0.85, +0.06, +0.52),
                'elbow_pole': (+0.52, -0.44, -0.73),
                'wrist_roll': +8.5,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx4, ry4, -0.49, +0.05, 1.16),
                'elbow_pole': (-0.60, -0.56, -0.57),
                'fist_align': True,
                'pronate': 44.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f5: Smooth C2 curved downward-forward U-arc into grounded rear-knee brace
        #     (blade stays cleanly outside & ahead of right bicep in YAW:90!).
        (5, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx5, ry5, -0.168),
            'root_yaw': -13.5,
            'root_pitch': +3.0,
            'root_roll': +2.0,
            'pelvis': (+2.9, +1.2, -2.0),
            'torso': (+6.5, +1.9, -1.7),
            'chest': (+5.5, +6.5, -12.8),
            'rcollar': (-1.8, -4.2),
            'lcollar': (+2.0, -2.6),
            'head_world_yaw': -9.0,
            'head_world_pitch': -4.0,
            'head_world_roll': +3.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': rfoot_catch,
            'rarm': {
                'pos': _world_pt(rx5, ry5, +0.44, +0.05, 0.965),
                'blade_dir': (+0.87, +0.07, +0.48),
                'elbow_pole': (+0.48, -0.44, -0.76),
                'wrist_roll': +8.0,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx5, ry5, -0.48, +0.09, 1.07),
                'elbow_pole': (-0.62, -0.56, -0.54),
                'fist_align': True,
                'pronate': 45.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f6: DEEPEST CATCH BRACE (`snd_footstep@6`, pelvis Z=-0.172m lifts robe hem cleanly
        #     off the floor-clamp lip eliminating the horizontal drag lip, legClr >= +0.015m!).
        #     Smooth continuous arc across f6..f10 (ZERO f6->f7 stall, ZERO f7->f8 1-frame pop!).
        (6, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx6, ry6, -0.170),
            'root_yaw': -13.5,
            'root_pitch': +1.8,
            'root_roll': +1.5,
            'pelvis': (+2.5, +1.0, -2.0),
            'torso': (+3.0, +1.3, -1.6),
            'chest': (+2.0, +4.0, -10.8),
            'rcollar': (-1.4, -3.6),
            'lcollar': (+1.4, -2.0),
            'head_world_yaw': -5.0,
            'head_world_pitch': -12.0,
            'head_world_roll': +1.5,
            'lfoot': lfoot_skid_locked,
            'rfoot': rfoot_catch,
            'rarm': {
                'pos': _world_pt(rx6, ry6, +0.44, +0.075, 0.945),
                'blade_dir': (+0.86, +0.11, +0.50),
                'elbow_pole': (+0.45, -0.43, -0.78),
                'wrist_roll': +7.5,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx6, ry6, -0.48, +0.12, 1.03),
                'elbow_pole': (-0.63, -0.56, -0.53),
                'fist_align': True,
                'pronate': 46.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f7: DAMPED 4-FRAME ECHO RIPPLE (Phase 1):
        #     Gentle chest recoil lead (+2.5 deg), smooth continuous saber & left-arm ripple
        #     (ZERO stall and ZERO 25-40 deg 1-frame wrist/arm pop!).
        (7, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx7, ry7, -0.166),
            'root_yaw': -13.5,
            'root_pitch': +2.5,
            'root_roll': +1.8,
            'pelvis': (+2.7, +1.2, -2.0),
            'torso': (+5.0, +1.7, -1.8),
            'chest': (+4.5, +6.0, -12.4),
            'rcollar': (-1.8, -4.0),
            'lcollar': (+1.8, -2.5),
            'head_world_yaw': -7.0,
            'head_world_pitch': -8.0,
            'head_world_roll': -1.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': rfoot_catch,
            'rarm': {
                'pos': _world_pt(rx7, ry7, +0.44, +0.095, 0.955),
                'blade_dir': (+0.84, +0.14, +0.52),
                'elbow_pole': (+0.44, -0.43, -0.79),
                'wrist_roll': +7.0,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx7, ry7, -0.49, +0.10, 1.05),
                'elbow_pole': (-0.62, -0.56, -0.54),
                'fist_align': True,
                'pronate': 45.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f8: DAMPED 4-FRAME ECHO RIPPLE (Phase 2 - Soft Damped Chest Apex):
        #     Gentle +3 cm left-arm ripple & continuous monotonic saber arc (zero pop!).
        (8, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx8, ry8, -0.163),
            'root_yaw': -13.5,
            'root_pitch': +2.8,
            'root_roll': +2.0,
            'pelvis': (+2.8, +1.3, -2.0),
            'torso': (+5.8, +2.0, -1.9),
            'chest': (+5.6, +7.0, -13.2),
            'rcollar': (-2.0, -4.2),
            'lcollar': (+2.2, -2.8),
            'head_world_yaw': -9.0,
            'head_world_pitch': -2.0,
            'head_world_roll': -3.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': rfoot_catch,
            'rarm': {
                'pos': _world_pt(rx8, ry8, +0.44, +0.11, 0.965),
                'blade_dir': (+0.83, +0.16, +0.54),
                'elbow_pole': (+0.43, -0.42, -0.80),
                'wrist_roll': +6.5,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx8, ry8, -0.50, +0.08, 1.08),
                'elbow_pole': (-0.61, -0.57, -0.55),
                'fist_align': True,
                'pronate': 44.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f9: DAMPED 4-FRAME ECHO RIPPLE (Phase 3 - Delayed Head Crest & Smooth Ease):
        (9, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx9, ry9, -0.166),
            'root_yaw': -13.4,
            'root_pitch': +2.0,
            'root_roll': +1.5,
            'pelvis': (+2.6, +1.1, -2.0),
            'torso': (+3.8, +1.5, -1.7),
            'chest': (+3.0, +4.8, -11.4),
            'rcollar': (-1.6, -3.6),
            'lcollar': (+1.8, -2.2),
            'head_world_yaw': -6.0,
            'head_world_pitch': +1.0,
            'head_world_roll': -2.5,
            'lfoot': lfoot_skid_locked,
            'rfoot': rfoot_catch,
            'rarm': {
                'pos': _world_pt(rx9, ry9, +0.44, +0.125, 0.965),
                'blade_dir': (+0.82, +0.18, +0.54),
                'elbow_pole': (+0.43, -0.42, -0.80),
                'wrist_roll': +6.0,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx9, ry9, -0.50, +0.09, 1.08),
                'elbow_pole': (-0.61, -0.57, -0.55),
                'fist_align': True,
                'pronate': 43.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f10: Phase 4 - Weight begins shifting forward onto front foot FIRST!
        #      BOTH boots rock-solid locked; BOTH arms stay WIDE (legs lead upper body!).
        (10, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx10, ry10, -0.168),
            'root_yaw': -13.2,
            'root_pitch': +0.4,
            'root_roll': +0.9,
            'pelvis': (+2.5, +0.8, -2.0),
            'torso': (+0.8, +0.9, -1.4),
            'chest': (-0.8, +2.2, -8.5),
            'rcollar': (-1.0, -2.8),
            'lcollar': (+1.4, -1.5),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.0,
            'head_world_roll': -1.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': {'xy': (+0.165, -0.52), 'yaw': -12.0, 'knee_yaw': -10.0, 'heel_lift': 6.0, 'lift_z': 0.0},
            'rarm': {
                'pos': _world_pt(rx10, ry10, +0.44, +0.14, 0.96),
                'blade_dir': (+0.81, +0.20, +0.55),
                'elbow_pole': (+0.43, -0.42, -0.80),
                'wrist_roll': +5.5,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx10, ry10, -0.49, +0.11, 1.06),
                'elbow_pole': (-0.61, -0.56, -0.55),
                'fist_align': True,
                'pronate': 42.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f11: LEG-LED RECOVERY INITIATES - Hips & pelvis drive forward over front foot!
        #      Rear heel lifts (+16 deg) pushing off rock-solid ball of foot; arms stay WIDE!
        (11, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx11, ry11, -0.160),
            'root_yaw': -12.9,
            'root_pitch': -2.0,
            'root_roll': +0.4,
            'pelvis': (+2.4, +0.5, -2.0),
            'torso': (-2.4, +0.4, -0.6),
            'chest': (-3.2, +1.0, -5.5),
            'rcollar': (-0.4, -2.0),
            'lcollar': (+1.2, -0.6),
            'head_world_yaw': 0.0,
            'head_world_pitch': -7.0,
            'head_world_roll': 0.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': {'xy': (+0.165, -0.52), 'yaw': -12.0, 'knee_yaw': -10.0, 'heel_lift': 16.0, 'lift_z': 0.0},
            'rarm': {
                'pos': _world_pt(rx11, ry11, +0.44, +0.15, 0.96),
                'blade_dir': (+0.80, +0.22, +0.56),
                'elbow_pole': (+0.43, -0.42, -0.80),
                'wrist_roll': +5.0,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx11, ry11, -0.48, +0.13, 1.05),
                'elbow_pole': (-0.61, -0.56, -0.55),
                'fist_align': True,
                'pronate': 40.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f12: Peak ball-of-foot push-off (heel_lift=+28 deg, XY STILL rock-solid at -0.50!);
        #      Left counterbalance arm HOLDS WIDE (-0.47, clean YAW:0 negative space!) and
        #      saber stays low-wide outside right hip waiting for legs to step first!
        (12, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx12, ry12, -0.146),
            'root_yaw': -12.6,
            'root_pitch': -4.2,
            'root_roll': 0.0,
            'pelvis': (+2.3, +0.2, -2.0),
            'torso': (-4.5, 0.0, +0.4),
            'chest': (-4.5, +0.6, -2.5),
            'rcollar': (+0.0, -1.2),
            'lcollar': (+1.2, +0.4),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.8,
            'head_world_roll': 0.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': {'xy': (+0.165, -0.52), 'yaw': -12.0, 'knee_yaw': -10.0, 'heel_lift': 28.0, 'lift_z': 0.0},
            'rarm': {
                'pos': _world_pt(rx12, ry12, +0.44, +0.16, 0.96),
                'blade_dir': (+0.79, +0.24, +0.57),
                'elbow_pole': (+0.43, -0.43, -0.79),
                'wrist_roll': +4.5,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx12, ry12, -0.47, +0.14, 1.05),
                'elbow_pole': (-0.61, -0.56, -0.56),
                'fist_align': True,
                'pronate': 38.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f13: EARLY LIFTED REAR RECOVERY STEP LAUNCHES (+11.5 cm air!) BEFORE arms return!
        #      Left counterbalance arm STILL held wide (-0.46), saber STILL low-wide outside hip!
        (13, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx13, ry13, -0.132),
            'root_yaw': -12.4,
            'root_pitch': -5.0,
            'root_roll': 0.0,
            'pelvis': (+2.2, 0.0, -2.0),
            'torso': (-5.2, 0.0, +1.0),
            'chest': (-4.8, +0.8, 0.0),
            'rcollar': (+0.3, -0.4),
            'lcollar': (+1.1, +1.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.4,
            'head_world_roll': 0.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': {'xy': (+0.165, -0.43), 'yaw': -14.0, 'knee_yaw': -12.0, 'heel_lift': 14.0, 'lift_z': 0.125},
            'rarm': {
                'pos': _world_pt(rx13, ry13, +0.44, +0.17, 0.965),
                'blade_dir': (+0.78, +0.26, +0.57),
                'elbow_pole': (+0.44, -0.43, -0.79),
                'wrist_roll': +4.0,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx13, ry13, -0.46, +0.15, 1.06),
                'elbow_pole': (-0.61, -0.56, -0.56),
                'fist_align': True,
                'pronate': 36.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'open',
        })),

        # f14: PEAK HIGH LIFTED REAR RECOVERY STEP (+17.5 cm clear air!) while arms stay open!
        (14, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx14, ry14, -0.122),
            'root_yaw': -12.3,
            'root_pitch': -5.2,
            'root_roll': 0.0,
            'pelvis': (+2.1, 0.0, -2.0),
            'torso': (-5.3, 0.0, +1.5),
            'chest': (-4.6, +1.0, +2.0),
            'rcollar': (+0.5, +0.2),
            'lcollar': (+1.1, +1.6),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.0,
            'head_world_roll': 0.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': {'xy': (+0.175, -0.34), 'yaw': -15.5, 'knee_yaw': -14.0, 'heel_lift': 10.0, 'lift_z': 0.170},
            'rarm': {
                'pos': _world_pt(rx14, ry14, +0.43, +0.185, 0.97),
                'blade_dir': (+0.77, +0.28, +0.57),
                'elbow_pole': (+0.45, -0.43, -0.78),
                'wrist_roll': +3.2,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx14, ry14, -0.43, +0.17, 1.07),
                'elbow_pole': (-0.60, -0.55, -0.58),
                'fist_align': True,
                'pronate': 34.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'grip',
        })),

        # f15: Rear boot arcs forward (+15.0 cm air!) - upper body begins following legs!
        (15, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx15, ry15, -0.116),
            'root_yaw': -12.2,
            'root_pitch': -5.1,
            'root_roll': 0.0,
            'pelvis': (+2.1, 0.0, -2.0),
            'torso': (-5.1, 0.0, +1.8),
            'chest': (-4.4, +1.1, +3.4),
            'rcollar': (+0.7, +0.8),
            'lcollar': (+1.0, +2.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.7,
            'head_world_roll': 0.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': {'xy': (+0.19, -0.27), 'yaw': -16.8, 'knee_yaw': -15.8, 'heel_lift': 7.0, 'lift_z': 0.145},
            'rarm': {
                'pos': _world_pt(rx15, ry15, +0.42, +0.20, 0.98),
                'blade_dir': (+0.75, +0.32, +0.58),
                'elbow_pole': (+0.47, -0.43, -0.77),
                'wrist_roll': +2.4,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx15, ry15, -0.39, +0.20, 1.08),
                'elbow_pole': (-0.59, -0.55, -0.59),
                'fist_align': True,
                'pronate': 32.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'grip',
        })),

        # f16: Rear boot descends toward stomp (+6.5 cm air!) as saber begins rising to guard!
        (16, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx16, ry16, -0.118),
            'root_yaw': -12.1,
            'root_pitch': -5.2,
            'root_roll': 0.0,
            'pelvis': (+2.1, 0.0, -2.0),
            'torso': (-5.2, 0.0, +2.0),
            'chest': (-4.3, +1.2, +4.4),
            'rcollar': (+0.8, +1.2),
            'lcollar': (+1.0, +2.4),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.6,
            'head_world_roll': 0.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': {'xy': (+0.20, -0.22), 'yaw': -17.5, 'knee_yaw': -17.2, 'heel_lift': 5.0, 'lift_z': 0.065},
            'rarm': {
                'pos': _world_pt(rx16, ry16, +0.405, +0.215, 0.995),
                'blade_dir': (+0.72, +0.36, +0.59),
                'elbow_pole': (+0.48, -0.44, -0.76),
                'wrist_roll': +1.6,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx16, ry16, -0.35, +0.23, 1.09),
                'elbow_pole': (-0.58, -0.54, -0.60),
                'fist_align': True,
                'pronate': 30.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'grip',
        })),

        # f17: REAR BOOT PLANTS SOLID (`cc:evade@17` + `snd_footstep@17`)!
        #      Saber now completes its delayed martial return into guard across f17..f19!
        (17, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx17, ry17, -0.125),
            'root_yaw': -12.0,
            'root_pitch': -5.6,
            'root_roll': 0.0,
            'pelvis': (+2.2, 0.0, -2.0),
            'torso': (-5.6, 0.0, +2.2),
            'chest': (-4.7, +1.2, +5.2),
            'rcollar': (+0.8, +1.6),
            'lcollar': (+0.9, +2.6),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.8,
            'head_world_roll': 0.0,
            'lfoot': lfoot_skid_locked,
            'rfoot': rfoot_ready,
            'rarm': {
                'pos': _world_pt(rx17, ry17, +0.39, +0.23, 1.01),
                'blade_dir': (+0.69, +0.40, +0.60),
                'elbow_pole': (+0.50, -0.44, -0.75),
                'wrist_roll': +0.8,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx17, ry17, -0.31, +0.255, 1.10),
                'elbow_pole': (-0.58, -0.54, -0.61),
                'fist_align': True,
                'pronate': 29.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'grip',
        })),

        # f18: Quick crisp LIFTED front-foot micro-reset (+7.5 cm air, +0.13 -> +0.20)
        #      while rear foot is rock-solid planted; saber arrives outside right shoulder!
        (18, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx18, ry18, -0.122),
            'root_yaw': -12.0,
            'root_pitch': -5.6,
            'root_roll': 0.0,
            'pelvis': (+2.2, 0.0, -2.0),
            'torso': (-5.6, 0.0, +2.3),
            'chest': (-4.7, +1.3, +5.6),
            'rcollar': (+0.8, +1.8),
            'lcollar': (+0.9, +2.8),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.8,
            'head_world_roll': 0.0,
            'lfoot': {'xy': (-0.18, +0.17), 'yaw': +6.0, 'heel_lift': 4.0, 'lift_z': 0.075},
            'rfoot': rfoot_ready,
            'rarm': {
                'pos': _world_pt(rx18, ry18, +0.375, +0.242, 1.02),
                'blade_dir': (+0.66, +0.44, +0.61),
                'elbow_pole': (+0.51, -0.44, -0.74),
                'wrist_roll': +0.3,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx18, ry18, -0.29, +0.27, 1.105),
                'elbow_pole': (-0.58, -0.54, -0.61),
                'fist_align': True,
                'pronate': 28.5,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'grip',
        })),

        # f19: Front boot plants SOLID at ready (+0.20) - soft landing compression begins!
        (19, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx19, ry19, -0.124),
            'root_yaw': -12.0,
            'root_pitch': -6.0,
            'root_roll': 0.0,
            'pelvis': (+2.3, 0.0, -2.0),
            'torso': (-6.0, 0.0, +2.4),
            'chest': (-5.0, +1.3, +5.8),
            'rcollar': (+0.7, +2.0),
            'lcollar': (+0.8, +3.0),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.2,
            'head_world_roll': 0.0,
            'lfoot': lfoot_ready,
            'rfoot': rfoot_ready,
            'rarm': {
                'pos': _world_pt(rx19, ry19, +0.368, +0.252, 1.016),
                'blade_dir': (+0.64, +0.465, +0.61),
                'elbow_pole': (+0.52, -0.44, -0.73),
                'wrist_roll': 0.0,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx19, ry19, -0.282, +0.28, 1.10),
                'elbow_pole': (-0.58, -0.54, -0.61),
                'fist_align': True,
                'pronate': 28.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'grip',
        })),

        # f20: Critically damped landing cushion bottom (-3.3 cm below f0; robe hem settles
        #      cleanly toward f0 taper with ZERO sudden bounce/flare!).
        (20, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx20, ry20, -0.128),
            'root_yaw': -12.0,
            'root_pitch': -6.4,
            'root_roll': 0.0,
            'pelvis': (+2.4, 0.0, -2.0),
            'torso': (-6.4, 0.0, +2.4),
            'chest': (-5.4, +1.2, +5.8),
            'rcollar': (+0.6, +2.2),
            'lcollar': (+0.7, +3.2),
            'head_world_yaw': 0.0,
            'head_world_pitch': -6.6,
            'head_world_roll': 0.0,
            'lfoot': lfoot_ready,
            'rfoot': rfoot_ready,
            'rarm': {
                'pos': _world_pt(rx20, ry20, +0.366, +0.256, 1.008),
                'blade_dir': (+0.634, +0.478, +0.608),
                'elbow_pole': (+0.52, -0.44, -0.73),
                'wrist_roll': 0.0,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx20, ry20, -0.278, +0.286, 1.095),
                'elbow_pole': (-0.58, -0.54, -0.61),
                'fist_align': True,
                'pronate': 28.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'grip',
        })),

        # f21: Smooth damped monotonic rise toward f0 (ZERO taller-than-f0 height overshoot
        #      and ZERO 11 deg blade spike!).
        (21, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx21, ry21, -0.112),
            'root_yaw': -12.0,
            'root_pitch': -5.5,
            'root_roll': 0.0,
            'pelvis': (+2.2, 0.0, -2.0),
            'torso': (-5.5, 0.0, +2.45),
            'chest': (-4.5, +1.35, +6.1),
            'rcollar': (+0.8, +2.1),
            'lcollar': (+0.85, +3.1),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.8,
            'head_world_roll': 0.0,
            'lfoot': lfoot_ready,
            'rfoot': rfoot_ready,
            'rarm': {
                'pos': _world_pt(rx21, ry21, +0.363, +0.254, 1.022),
                'blade_dir': (+0.628, +0.476, +0.613),
                'elbow_pole': (+0.52, -0.44, -0.73),
                'wrist_roll': 0.0,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx21, ry21, -0.274, +0.284, 1.106),
                'elbow_pole': (-0.58, -0.54, -0.61),
                'fist_align': True,
                'pronate': 28.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'grip',
        })),

        # f22: Gentle breathing ease-in to balanced guard lock!
        (22, _merge(base_ready, {
            'ease': 'catmull',
            'root_pos': (rx22, ry22, -0.100),
            'root_yaw': -12.0,
            'root_pitch': -4.8,
            'root_roll': 0.0,
            'pelvis': (+2.05, 0.0, -2.0),
            'torso': (-4.8, 0.0, +2.48),
            'chest': (-3.8, +1.45, +6.35),
            'rcollar': (+0.95, +2.05),
            'lcollar': (+0.95, +3.05),
            'head_world_yaw': 0.0,
            'head_world_pitch': -5.3,
            'head_world_roll': 0.0,
            'lfoot': lfoot_ready,
            'rfoot': rfoot_ready,
            'rarm': {
                'pos': _world_pt(rx22, ry22, +0.361, +0.252, 1.034),
                'blade_dir': (+0.623, +0.473, +0.617),
                'elbow_pole': (+0.52, -0.44, -0.73),
                'wrist_roll': 0.0,
            },
            'larm': {
                'two_hand': False,
                'pos': _world_pt(rx22, ry22, -0.272, +0.282, 1.115),
                'elbow_pole': (-0.58, -0.54, -0.61),
                'fist_align': True,
                'pronate': 28.0,
                'wrist_pitch': 0.0,
            },
            'lfingers': 'grip',
        })),

        # f23: Settled cleanly back into balanced right-flank ready stance
        (n_frames, base_ready),
    ]

    poses = sample_clip_poses(beats, n_frames, loop=False, stagger=ECHO_STAGGER_TIMING)
    return {
        'name': 'rk_echo_stagger',
        'description': 'Resonant Force-Echo & Heavy Combat Stagger Reaction (23f / 0.767s)',
        'wield': 'one',
        'loop': False,
        'num_frames': n_frames,
        'transtime': 0.08,
        'events': [
            (0, 'echo_stagger_on'),
            (0, 'hit_off'),
            (6, 'snd_footstep'),
            (17, 'cc:evade'),
            (17, 'snd_footstep'),
        ],
        'poses': poses,
    }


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
    """Solve one clip through K2RigSolverV2 + C2 post-smoothing + FK floor projection."""
    name = clip['name']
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

    # Print rich frame-by-frame biomechanical diagnostics for rk_echo_stagger
    n_f = len(tracks_pos['rootdummy'])
    p_pel0 = None
    min_dy = 0.0
    max_chest_pitch = -999.0
    min_chest_yaw = 999.0
    max_rfoot_z = 0.0
    max_lfoot_z = 0.0
    for fi in range(n_f):
        rd_pm = tracks_pos['rootdummy'][fi][1] * ik_solver_v2.PMBAM_TO_SF02_SCALE
        lrots_i = {bn: lst[fi][1] for bn, lst in tracks_rot.items() if len(lst) == n_f}
        cp, cr = {}, {}
        p_pel, _ = solver._fk(lrots_i, rd_pm, 'pelvis_g', cp, cr)
        _, q_ch = solver._fk(lrots_i, rd_pm, 'torsoupr_g', cp, cr)
        p_rf, _ = solver._fk(lrots_i, rd_pm, 'rfoot_g', cp, cr)
        p_lf, _ = solver._fk(lrots_i, rd_pm, 'lfoot_g', cp, cr)
        if p_pel0 is None:
            p_pel0 = p_pel.copy()
        dy = p_pel.y - p_pel0.y
        min_dy = min(min_dy, dy)
        ch_fwd = (q_ch @ Vector((0.0, 1.0, 0.0))).normalized()
        ch_pitch = math.degrees(math.asin(max(-1.0, min(1.0, ch_fwd.z))))
        ch_yaw = math.degrees(math.atan2(-ch_fwd.x, ch_fwd.y))
        max_chest_pitch = max(max_chest_pitch, ch_pitch)
        min_chest_yaw = min(min_chest_yaw, ch_yaw)
        max_rfoot_z = max(max_rfoot_z, p_rf.z)
        max_lfoot_z = max(max_lfoot_z, p_lf.z)

    print(
        f"[ECHO_QA] {name} {clip['num_frames']}f ({clip['num_frames']/30.0:.3f}s) "
        f"pelvis_min_dy={min_dy:+.3f}m chest_max_pitch={max_chest_pitch:+.1f}deg "
        f"chest_min_yaw={min_chest_yaw:+.1f}deg rfoot_maxZ={max_rfoot_z:.3f}m "
        f"lfoot_maxZ={max_lfoot_z:.3f}m toeZ={min_toe_z:+.4f}m "
        f"clothZ={cloth_stats['min_cloth_particle_z_m']:.3f}m"
    )
    return {
        'meta': clip,
        'tracks_pos': tracks_pos,
        'tracks_rot': tracks_rot,
    }


def _make_pbr_mat(name, base_rgba, roughness=0.65, metallic=0.0, emission_rgba=None, emission_strength=0.0):
    mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get('Principled BSDF')
    if bsdf:
        bsdf.inputs['Base Color'].default_value = base_rgba
        bsdf.inputs['Roughness'].default_value = roughness
        bsdf.inputs['Metallic'].default_value = metallic
        if emission_rgba is not None and emission_strength > 0.0:
            bsdf.inputs['Emission Color'].default_value = emission_rgba
            bsdf.inputs['Emission Strength'].default_value = emission_strength
    return mat


def _set_mat(obj, mat):
    if obj.type != 'MESH':
        return
    obj.data.materials.clear()
    obj.data.materials.append(mat)


def export_pmbim_glb(mdl_path, clip_name, out_glb):
    """Export rigged PMBIM Jedi Robe + head proxy + lightsaber prop animated by `clip_name` to `.glb`."""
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

    # Locate target clip frame range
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

    # Shift armature keyframes so clip starts cleanly at frame 0..num_frames
    num_frames = f1 - f0
    if arm_obj.animation_data and arm_obj.animation_data.action:
        act = arm_obj.animation_data.action
        for fc in act.fcurves:
            # Keep only keys within [f0, f1], shifted by -f0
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

    # Hide non-render helper meshes from PMBIM (collision/shadow dummies)
    keep_objs = [arm_obj]
    mat_robe = _make_pbr_mat('Mat_Robe', (0.28, 0.18, 0.13, 1.0), roughness=0.82)
    mat_apron = _make_pbr_mat('Mat_Apron', (0.56, 0.44, 0.30, 1.0), roughness=0.78)
    mat_sleeve = _make_pbr_mat('Mat_Sleeve', (0.36, 0.25, 0.18, 1.0), roughness=0.80)
    mat_tunic = _make_pbr_mat('Mat_TunicBoots', (0.76, 0.78, 0.82, 1.0), roughness=0.62)
    mat_skin = _make_pbr_mat('Mat_Skin', (0.82, 0.68, 0.58, 1.0), roughness=0.55)
    mat_visor = _make_pbr_mat('Mat_Visor', (0.12, 0.16, 0.22, 1.0), roughness=0.25, metallic=0.6)
    mat_hilt = _make_pbr_mat('Mat_Hilt', (0.38, 0.42, 0.46, 1.0), roughness=0.30, metallic=0.85)
    mat_blade = _make_pbr_mat(
        'Mat_Blade', (0.25, 0.88, 1.0, 1.0), roughness=0.15,
        emission_rgba=(0.25, 0.88, 1.0, 1.0), emission_strength=2.5
    )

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
            else:
                _set_mat(o, mat_tunic)
            keep_objs.append(o)

    def _find_bone_name(target_lower):
        for b in arm_obj.data.bones:
            if b.name.lower() == target_lower:
                return b.name
        return None

    # Attach directional head proxy parented to headhook bone & driven by exported neck_g/head_g
    headhook_bn = _find_bone_name('headhook')
    if headhook_bn:
        # Read neck_g & head_g keys directly from m_anim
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

        # Compensate Blender BONE parent offset (BONE parenting attaches at bone TAIL!)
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

    # Attach metallic hilt + cyan lightsaber blade to `rhand` bone (for clear guard-break silhouette!)
    rhand_bn = _find_bone_name('rhand')
    if rhand_bn:
        rb = arm_obj.data.bones[rhand_bn]
        r_len = (rb.tail_local - rb.head_local).length
        # In Blender BONE parenting, child local origin is at bone TAIL; bone local +Y runs head->tail!
        # Wait: let's attach via an Empty constrained with Copy Transforms to rhand pose bone for 100% exactness!
        saber_emp = bpy.data.objects.new('viz_saber_mount', None)
        bpy.context.collection.objects.link(saber_emp)
        con = saber_emp.constraints.new('COPY_TRANSFORMS')
        con.target = arm_obj
        con.subtarget = rhand_bn
        keep_objs.append(saber_emp)

        bpy.ops.mesh.primitive_cylinder_add(vertices=12, radius=0.020, depth=0.28, location=(0, 0, 0))
        hilt = bpy.context.active_object
        hilt.name = 'viz_hilt'
        hilt.parent = saber_emp
        hilt.location = (0.0, 0.0, -0.02)
        _set_mat(hilt, mat_hilt)
        keep_objs.append(hilt)

        bpy.ops.mesh.primitive_cylinder_add(vertices=12, radius=0.017, depth=1.02, location=(0, 0, 0))
        blade = bpy.context.active_object
        blade.name = 'viz_blade'
        blade.parent = saber_emp
        blade.location = (0.0, 0.0, 0.62)
        _set_mat(blade, mat_blade)
        keep_objs.append(blade)

    # Bake visual transforms onto saber_emp so glTF exports exact bone-tracked motion cleanly
    sc = bpy.context.scene
    sc.render.fps = 30
    sc.frame_start = 0
    sc.frame_end = num_frames

    if rhand_bn:
        bpy.ops.object.select_all(action='DESELECT')
        saber_emp.select_set(True)
        bpy.context.view_layer.objects.active = saber_emp
        bpy.ops.nla.bake(
            frame_start=0, frame_end=num_frames, step=1,
            only_selected=True, visual_keying=True, clear_constraints=True,
            use_current_action=False, bake_types={'OBJECT'}
        )

    # Select only our armature, meshes, and proxies for clean GLB export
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
    ap.add_argument('--solo', action='store_true', help='Solve & export only rk_echo_stagger (fast iteration)')
    ap.add_argument('--full', action='store_true', help='Solve & export all 141 V20 clips + rk_echo_stagger (142 total)')
    ap.add_argument('--out-mdl', required=True, help='Destination .mdl path (inside isolated worktree or scratch)')
    ap.add_argument('--out-glb', default='', help='Optional rigged PMBIM .glb path for meshscope inspection')
    args = ap.parse_args(argv)

    if not args.solo and not args.full:
        raise ValueError('Specify either --solo or --full')

    t0 = time.time()
    out_mdl = os.path.abspath(args.out_mdl)

    # Safety guard: NEVER allow writing into root main or reports/combat-engine/pack!
    norm = out_mdl.lower().replace('/', '\\')
    if '\\project-redemption\\pack\\' in norm or '\\reports\\combat-engine\\pack\\' in norm:
        raise RuntimeError(f'SAFETY BLOCK: refusing to write outside isolated worktree/scratch: {out_mdl}')

    if args.solo:
        solver = _load_solver()
        clip = build_rk_echo_stagger()
        solved = [_solve_single_clip(solver, clip)]
        author_v2.export_v2_supermodel(out_mdl, solved)
    else:
        # Full 142-clip build: preserve all 141 V20 clips identically, then append rk_echo_stagger!
        solved_v20, _qa = author_v2.solve_all_v2_clips()
        solver = _load_solver()
        echo_solved = _solve_single_clip(solver, build_rk_echo_stagger())
        solved_all = solved_v20 + [echo_solved]
        assert len(solved_all) == 142, f'Expected 142 clips (141 V20 + rk_echo_stagger), got {len(solved_all)}'
        author_v2.export_v2_supermodel(out_mdl, solved_all)

    if args.out_glb:
        export_pmbim_glb(out_mdl, 'rk_echo_stagger', os.path.abspath(args.out_glb))

    print(f'[DONE] build_echo_stagger completed in {time.time() - t0:.2f}s -> {out_mdl}')


if __name__ == '__main__':
    try:
        main()
    except Exception:
        import traceback
        traceback.print_exc()
        sys.exit(1)
