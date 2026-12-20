//! Triggers: whether a point is in one (CSWSTrigger::InTrigger).

use tsl_walkmesh::{Bad, Checked, Vec3};
use tsl_world::Trigger;
use tsl_world::rules::{Rules, Table};

/// ranges.2da's row for a trap's reach (TrapRadius).
const TRAP_RADIUS_ROW: i32 = 17;

/// The radius a trap trigger reaches:
/// ranges.2da's PrimaryRange for TrapRadius, 1 when that isn't found.
pub fn trap_radius(rules: &dyn Rules) -> f32 {
    match rules.float(Table::Ranges, TRAP_RADIUS_ROW, "PrimaryRange") {
        Some((value, true)) => value,
        _ => 1.0,
    }
}

/// CSWSTrigger::InTrigger: whether `point` is in the trigger, seen from above.
///
/// A trap (its Type 2) is a circle: within `trap_radius` of the trigger's position (the squared
/// distance in three dimensions, a float, at most the radius squared). Any other trigger is its
/// geometry's polygon, its points taken in the order of its index list (`subarea::in_polygon`
/// an index the game left unset declines).
pub fn in_trigger(t: &Trigger, point: Vec3, trap_radius: f32) -> Checked<bool> {
    let corner = |k: usize| -> Checked<[f32; 3]> {
        let index = t.indices.get(k).copied().flatten().ok_or(Bad)? as usize;
        Ok(t.points.get(index).ok_or(Bad)?.map(f32::from_bits))
    };
    in_shape(t.is_trap != 0, t.object.position(), t.indices.len(), corner, point, trap_radius)
}

/// InTrigger over a trigger's shape: a trap's position, or the polygon's `count` corners in
/// order (`corner`, which declines for an index the game left unset).
pub fn in_shape(trap: bool, position: Vec3, count: usize, corner: impl Fn(usize) -> Checked<[f32; 3]>, point: Vec3, trap_radius: f32) -> Checked<bool> {
    let w = |v: f32| v as f64;
    if trap {
        let p = position;
        let d = [0, 1, 2].map(|i| (w(point[i]) - w(p[i])) as f32);
        let distance = (w(d[0]) * w(d[0]) + w(d[1]) * w(d[1]) + w(d[2]) * w(d[2])) as f32;
        let reach = (w(trap_radius) * w(trap_radius)) as f32;
        return Ok(reach >= distance);
    }
    crate::subarea::in_polygon(count, corner, point[0], point[1])
}
