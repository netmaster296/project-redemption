//! the follow camera's collision: the camera kept out
//! of the creatures between it and the eye (the server's keep-out), then four rays from the eye
//! past the camera's sides, top and bottom; the deepest hit pulls it in along the stick and
//! lifts it along the followed part's up. The world answers through [`StickHost::keep_out`] and
//! [`StickHost::ray`]; redemption answers are follow.rs's `AreaRays` and `keep_out_of_creatures`.

use crate::follow_state::{RAY_SPREAD, StickCamera, StickHost, V3, add, d, magnitude, scale, sub, z_cross, zdir};
use tsl_world::object::normalize;

/// the standalone flow's addend to RAY_SPREAD.
const LIFT_ADDEND: f64 = 0.150_000_005_960_464_48;

impl StickCamera {
    /// The eye is the followed part raised by the eye height; the server's keep-out may move the
    /// camera (it is then the answer). The side is (Z × (eye − camera)) normalized, × RAY_SPREAD
    /// the rays go from the eye to camera + side, camera − side, camera + (0, 0, RAY_SPREAD) and
    /// camera − (0, 0, RAY_SPREAD), in that order. When any hits: the deepest hit's distance past
    /// its ray's end (each through vector_magnitude; a later one that isn't shorter replaces it)
    /// pulls the camera that far toward the eye along the stick, then it is standalone by
    /// `(pulled / |stick|) × (RAY_SPREAD + 0.15)` along zdir of the followed part's orientation.
    pub fn collide(&mut self, position: V3, host: &mut impl StickHost) -> V3 {
        let mut out = position;
        let mut position = position;
        let feet = host.followed_position();
        let eye = [feet[0], feet[1], (d(feet[2]) + d(self.eye_height)) as f32];
        if let Some(kept) = host.keep_out(eye, position) {
            position = kept;
            out = kept;
        }
        let stick = sub(position, eye);
        let side = scale(normalize(z_cross(sub(eye, position))), RAY_SPREAD);
        let lift = scale([0.0, 0.0, 1.0], RAY_SPREAD);
        let ends = [add(position, side), sub(position, side), add(position, lift), sub(position, lift)];
        let hits = ends.map(|end| host.ray(eye, end));
        if hits.iter().all(Option::is_none) {
            return out;
        }
        let length = magnitude(stick);
        let mut pulled = 0.0f32;
        for (hit, end) in hits.iter().zip(ends) {
            if let Some(hit) = hit {
                let past = magnitude(sub(*hit, end));
                pulled = if d(pulled) > d(past) { pulled } else { past };
            }
        }
        let back = scale(normalize(stick), pulled);
        for i in 0..3 {
            out[i] = (d(out[i]) - d(back[i])) as f32;
        }
        let amount = ((d(pulled) / d(length)) * (d(RAY_SPREAD) + LIFT_ADDEND)) as f32;
        let up = scale(normalize(zdir(host.followed_orientation())), amount);
        for i in 0..3 {
            out[i] = (d(out[i]) + d(up[i])) as f32;
        }
        out
    }
}
