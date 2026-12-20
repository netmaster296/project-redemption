//! The client creature's footstep, offset for offset with the engine (over
//! creature_combat.rs's [`CombatHost`]):
//!
//! - `CSWCCreature::DoFootstepVisual`: a CSWCVisualEffect (0x130 bytes, ctor(1)) loading fx_step_splash
//! fx_step_dust or fx_step_leaf (dispatch table (resref, 0xff, 8)); for the walk and run animations (0x2712..0x2714
//! 0x275e, 0x275f, 0x2764..0x2767) on a creature with a model, half a step (a splash; a tenth for the others) ahead
//! of the creature (behind for 0x2713) along its orientation, the ground's height found again by the area
//! scene's ray (rooms only, the creature's model ignored) from 1 m above when asked or more than 1 m off; a splash
//! moved sideways by `rand % 20` cm (side by `rand % 2`) and set on the ground. The effect is hung in the area's
//! scene at the point, turned as the creature, and played. A failed load or no area leaks the effect, as the engine
//! does.

use crate::creature_combat::{
    Bits3, CombatHost, FOOTSTEP_PITCH, FOOTSTEP_TYPE, ROLLING, SIZE_CATEGORY, SURFACE_NAME, appearance_row, peek_u8, peek_u16, table,
};

/// The animations whose steps leave a visual (DoFootstepVisual's list).
pub const STEP_ANIMATIONS: [u16; 9] = [0x2712, 0x2713, 0x2714, 0x275e, 0x275f, 0x2764, 0x2765, 0x2766, 0x2767];
/// The effects by kind (0 splash, 1 dust, 2 leaf).
pub const STEP_EFFECTS: [&str; 3] = ["fx_step_splash", "fx_step_dust", "fx_step_leaf"];

fn f(x: f32) -> f64 {
    f64::from(x)
}

fn fl(bits: u32) -> f32 {
    f32::from_bits(bits)
}

/// The footstep's priority group: 0x13 for the player's creature, 0x14 for SIZECATEGORY 1..3, else 0x12.
pub fn footstep_group(player: bool, size: i32) -> u8 {
    if player {
        0x13
    } else if (1..=3).contains(&size) {
        0x14
    } else {
        0x12
    }
}

/// What the surface leaves after the sound: the dust (1), a splash, the creak
/// (5), or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepVisual {
    Dust,
    Splash,
    Creak,
    None,
}

pub fn step_visual(surface: i32) -> StepVisual {
    match surface {
        1 => StepVisual::Dust,
        6 | 11 | 12 | 13 => StepVisual::Splash,
        5 => StepVisual::Creak,
        _ => StepVisual::None,
    }
}

pub fn footstep<H: CombatHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let area = h.dword(0x20);
    if area == 0 {
        return;
    }
    let row = appearance_row(h, this);
    let mut step_row = h.int_at(table::APPEARANCE, i32::from(row), FOOTSTEP_TYPE);
    let (rolling, _) = h.string_at(table::FOOTSTEPSOUNDS, step_row, ROLLING);
    if rolling != 0 {
        return;
    }
    let mut silent = false;
    if h.dword(0x19c) == 1 {
        step_row = 0;
        let server = h.server_creature(this);
        if server != 0 && peek_u8(h, server, 0x518) != 0 {
            silent = true;
        }
    }
    let at = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
    let surface = h.surface_at(area, at);
    let (_, mut column) = h.string_at(table::SURFACEMAT, surface, SURFACE_NAME);
    if !column.is_empty() {
        let digit = h.rand() % 3;
        column.push_str(&digit.to_string());
    }
    let sound = h.string_named(table::FOOTSTEPSOUNDS, step_row, &column);
    let pitch = h.float_at(table::FOOTSTEPSOUNDS, step_row, FOOTSTEP_PITCH);
    let me = h.dword(4);
    let group = if me == h.player_creature_id() {
        footstep_group(true, 0)
    } else {
        let row = appearance_row(h, this);
        footstep_group(false, h.int_at(table::APPEARANCE, i32::from(row), SIZE_CATEGORY))
    };
    let (_, range) = h.group_range(group);
    let listener = h.listener();
    let at = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
    let d: [f32; 3] = std::array::from_fn(|i| (f(fl(at[i])) - f(fl(listener[i]))) as f32);
    let distance = crate::control::magnitude(d);
    if f(distance) > f(range) + 2.0 {
        return;
    }
    if !silent {
        h.play_one_shot(&sound, at, 0.0, group, 0, 0, 0.0, pitch);
    }
    if step_row != 6 && step_row != 7 {
        match step_visual(surface) {
            StepVisual::Dust => {
                h.footstep_visual(this, 1, 0);
                h.set_dword(0x318, 0);
            }
            StepVisual::Splash => {
                let first = u32::from(h.dword(0x318) == 0);
                h.footstep_visual(this, 0, first);
                h.set_dword(0x318, 1);
            }
            StepVisual::Creak => h.footstep_audio(this, 0),
            StepVisual::None => h.set_dword(0x318, 0),
        }
    }
    h.rumble(this, step_row as u32);
}

/// The f32 constants the step's offset uses: 0.5 for a splash, 0.1 for the others.
const HALF: f32 = 0.5;
const TENTH: f32 = 0.1;
/// The doubles: the ground above a hit and without one, the
/// sideways step's test.
const ABOVE_HIT: f64 = 0.009_999_999_776_482_582;
const ABOVE_MISS: f64 = 0.349_999_994_039_535_5;
const SIDEWAYS: f64 = 9.999_999_747_378_752e-6;

/// The point of a step visual before the ground: the position plus (minus for 0x2713) the
/// orientation times 0.5 for a splash or 0.1, each product and sum a float.
pub fn step_point(position: [f32; 3], orientation: [f32; 3], splash: bool, animation: u16) -> [f32; 3] {
    let scale = if splash { HALF } else { TENTH };
    let s: [f32; 3] = std::array::from_fn(|i| (f(scale) * f(orientation[i])) as f32);
    if animation == 0x2713 {
        std::array::from_fn(|i| (f(position[i]) - f(s[i])) as f32)
    } else {
        std::array::from_fn(|i| (f(s[i]) + f(position[i])) as f32)
    }
}

/// The sideways direction of a splash: the orientation crossed with (0, 0, 1) as the engine writes
/// it, each component a float: `(o.z 0 - o.y 1, o.x 1 - o.z 0, o.y 0 - o.x 0)`.
pub fn sideways(o: [f32; 3]) -> [f32; 3] {
    let (zero, one) = (0.0f64, 1.0f64);
    [(f(o[2]) * zero - f(o[1]) * one) as f32, (f(o[0]) * one - f(o[2]) * zero) as f32, (f(o[1]) * zero - f(o[0]) * zero) as f32]
}

pub fn do_footstep_visual<H: CombatHost + ?Sized>(h: &mut H, kind: u8, flag: u32) {
    let this = h.this();
    let block = h.operator_new(0x130);
    let effect = if block != 0 { h.visual_effect(block, 1) } else { 0 };
    if effect == 0 {
        return;
    }
    let Some(name) = STEP_EFFECTS.get(usize::from(kind)) else { return };
    if h.effect_load(effect, name, 0xff, 8) == 0 || h.dword(0x20) == 0 {
        return;
    }
    let animation = peek_u16(h, this, 0x48);
    let mut at: Bits3 = [0; 3];
    if STEP_ANIMATIONS.contains(&animation) {
        if h.object_gob(this, 0xff, 1) != 0 {
            let p = [0x24, 0x28, 0x2c].map(|o| fl(h.dword(o)));
            let o = [0x30, 0x34, 0x38].map(|o| fl(h.dword(o)));
            let mut point = step_point(p, o, kind == 0, animation);
            let from = [p[0].to_bits(), p[1].to_bits(), ((f(p[2]) + 1.0) as f32).to_bits()];
            let ground = fl(h.dword(0x31c));
            let off = (f(p[2]) - f(ground)) as f32;
            let ray = flag != 0 || f(f(off).abs() as f32) > 1.0;
            let area = h.dword(0x20);
            if ray && h.peek(area, 0x188) != 0 {
                let id = h.dword(4);
                h.ignore_object(id);
                let scene = h.peek(h.dword(0x20), 0x188);
                let to = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
                let (hit, out) = h.scene_ray(scene, from, to);
                let ground = if hit != 0 { (f(fl(out[2])) + ABOVE_HIT) as f32 } else { (f(fl(h.dword(0x2c))) + ABOVE_MISS) as f32 };
                h.set_dword(0x31c, ground.to_bits());
            }
            if kind == 0 {
                let c = sideways(o);
                let square = ((f(c[0]) * f(c[0]) + f(c[1]) * f(c[1])) + f(c[2]) * f(c[2])) as f32;
                if f(square) > SIDEWAYS {
                    let n = tsl_world::object::normalize(c);
                    if h.rand() % 2 != 0 {
                        let k = (f64::from(h.rand() % 20) / 100.0) as f32;
                        point = std::array::from_fn(|i| (f((f(k) * f(n[i])) as f32) + f(point[i])) as f32);
                    } else {
                        let k = (f64::from(h.rand() % 20) / 100.0) as f32;
                        point = std::array::from_fn(|i| (f(point[i]) - f((f(k) * f(n[i])) as f32)) as f32);
                    }
                }
                point[2] = fl(h.dword(0x31c));
            }
            at = point.map(f32::to_bits);
        }
    } else {
        at = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
    }
    let scene = h.peek(h.dword(0x20), 0x188);
    h.effect_scene(effect, scene);
    h.poke(effect, 0x11c, 1);
    h.poke(effect, 0x118, 1);
    h.effect_position(effect, at);
    let o = [h.dword(0x30), h.dword(0x34), h.dword(0x38)];
    h.effect_orientation(effect, o);
    h.effect_set_animation(effect, 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_groups_and_visuals_by_surface() {
        assert_eq!(footstep_group(true, 2), 0x13);
        assert_eq!(footstep_group(false, 1), 0x14);
        assert_eq!(footstep_group(false, 3), 0x14);
        assert_eq!(footstep_group(false, 4), 0x12);
        assert_eq!(footstep_group(false, 0), 0x12);
        assert_eq!(step_visual(1), StepVisual::Dust);
        for s in [6, 11, 12, 13] {
            assert_eq!(step_visual(s), StepVisual::Splash);
        }
        assert_eq!(step_visual(5), StepVisual::Creak);
        for s in [0, 2, 3, 4, 7, 8, 9, 10, 14, 15] {
            assert_eq!(step_visual(s), StepVisual::None);
        }
    }

    #[test]
    fn a_step_lands_ahead_except_on_0x2713() {
        let p = [10.0, 20.0, 1.0];
        let o = [0.0, 1.0, 0.0];
        assert_eq!(step_point(p, o, true, 0x2712), [10.0, 20.5, 1.0]);
        assert_eq!(step_point(p, o, true, 0x2713), [10.0, 19.5, 1.0]);
        assert_eq!(step_point(p, o, false, 0x2714)[1], (20.0f64 + f64::from(0.1f32)) as f32);
    }

    #[test]
    fn the_splash_steps_sideways_across_the_facing() {
        // (o.z*0 - o.y, o.x - o.z*0, o.y*0 - o.x*0): facing +y gives -x.
        assert_eq!(sideways([0.0, 1.0, 0.0]), [-1.0, 0.0, 0.0]);
        assert_eq!(sideways([1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
    }
}
