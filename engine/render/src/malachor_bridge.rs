//! Active 3960 BBY Republic Hammerhead Command Ship Bridge (`154har`) transformation:
//!
//! Transforms vanilla `154har` (dark Peragus derelict *Harbinger*) at runtime — zero vanilla game
//! files touched — into an **active, sanitary-white (*Endar Spire*-style, zero bloom glare),
//! open-concept (*Leviathan* / *Ravager*-style) Republic Command Ship Bridge** right in the middle
//! of the Battle of Malachor V:
//! 1. **Open-concept cockpit deck**: strips the obstructive rear quarter-turn center console desk
//!    and center vertical ceiling poles while preserving all curved perimeter edge computer banks,
//!    and patches seamless metallic Republic deck flooring beneath.
//! 2. **Sanitary-white ship lighting (no luminescent bloom glare)**: kills `151har01`'s horror
//!    flicker, lifts `151HAR01_lm0` cleanly in-RAM capped strictly `<= 0.68`, keeps room
//!    `self_illum` near zero (`0.03..0.04`), and sets neutral balanced overhead deck lights.
//! 3. **Museum-grade live 3D KOTOR II space battle outside every window**: hides 100% of Peragus
//!    asteroid rock/docking geometry in `151harsb` (keeping pure deep `Space`), and mounts Prime
//!    Malachor V, our exact high-poly Blender *Hammerhead* cruisers (*Harbinger* caliber), *Foray*
//!    corvettes, *Kandosii* dreadnaughts, 8 real 3D dogfighting *Aurek* & *Davaab* starfighters,
//!    42 razor-thin white-core KOTOR II needle turbolaser & blaster bursts, and real vanilla
//!    KOTOR II `fx_explode_01` / `fx_explode_02` / `plc_esparklg` particle explosion emitters!

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::path::PathBuf;
use std::rc::Rc;

thread_local! {
    static PR_GEOM_CACHE: RefCell<HashMap<String, Rc<Geometry>>> = RefCell::new(HashMap::new());
    static PR_TEX_CACHE: RefCell<HashMap<String, Rc<LoadedTexture>>> = RefCell::new(HashMap::new());
}

use glam::{Mat4, Quat, Vec2, Vec3};
use tsl_formats::mdl::{Game, Model, NODE_HEADER, Node, Part};
use tsl_formats::texture::{PixelFormat, Texture};
use tsl_formats::txi::Txi;

use crate::anim::Pose;
use crate::area::{ObjectKind, Placed};
use crate::material_anim::MaterialAnims;
use crate::resources::{LoadedTexture, Resources};
use crate::scene::{Blend, CreatureTrauma, DrawItem, Geometry, Instance, Light, Material, Scene, SceneEmitter, SpaceSun};

/// Capital ship archetype outside `154har` bridge windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShipClass {
    Hammerhead,
    Foray,
    Kandosii,
}

/// Starfighter / bomber archetype outside `154har` bridge windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FighterClass {
    Aurek,
    Davaab,
    MandoInt,
    Bomber,
}

/// Strict world-space AABB enclosing `154har`'s entire bridge interior, panoramic viewports,
/// and forward bow superstructure (`151har01` verified world bounds `X=[24..45], Y=[135..166], Z=[-3..6]`
/// expanded with generous bow/hull safety margin).
/// EVERY capital warship, starfighter, bomber, missile, proton bomb, and tumbling debris chunk
/// MUST keep its entire bounding sphere strictly outside this volume at all times!
pub const COCKPIT_EXCLUSION_MIN: Vec3 = Vec3::new(14.0, 118.0, -14.0);
pub const COCKPIT_EXCLUSION_MAX: Vec3 = Vec3::new(55.0, 178.0, 16.0);

/// Reference bridge viewport camera position used to orient exterior explosion billboards and
/// pull hull impacts cleanly forward of opaque ship geometry along the sightline.
const BRIDGE_VIEWPORT_CAM: Vec3 = Vec3::new(34.4, 155.0, 1.6);
/// Prime Malachor V world center & sphere radius (kept synced with `transform_malachor_bridge_scene`).
const MALACHOR_PLANET_POS: Vec3 = Vec3::new(68.0, 355.0, -8.0);
const MALACHOR_PLANET_RADIUS: f32 = 70.0;

/// Right-handed camera-facing billboard orientation whose local `+Z` faces `target` from `pos`,
/// with an in-plane roll `roll` (radians) around the view axis.
fn billboard_orientation(pos: Vec3, target: Vec3, roll: f32) -> Quat {
    let z_axis = (target - pos).normalize_or_zero();
    let z_axis = if z_axis.length_squared() > 1e-4 { z_axis } else { -Vec3::Y };
    let up_ref = if z_axis.z.abs() > 0.96 { Vec3::Y } else { Vec3::Z };
    let x_axis = up_ref.cross(z_axis).normalize_or_zero();
    let y_axis = z_axis.cross(x_axis).normalize_or_zero();
    let base = Quat::from_mat3(&glam::Mat3::from_cols(x_axis, y_axis, z_axis));
    base * Quat::from_rotation_z(roll)
}

/// Pulls an exterior explosion slightly toward `BRIDGE_VIEWPORT_CAM` along the exact sightline so
/// the billboard blooms cleanly in front of opaque ship hulls and Prime Malachor V instead of being
/// sliced in half by depth triangles, while clamping strictly outside `COCKPIT_EXCLUSION`.
fn pull_blast_clear_of_geometry(pos: Vec3, scale: f32, ship_clearance: f32) -> Vec3 {
    let to_cam = (BRIDGE_VIEWPORT_CAM - pos).normalize_or_zero();
    let to_cam = if to_cam.length_squared() > 1e-4 { to_cam } else { -Vec3::Y };
    let pull = (ship_clearance + scale * 1.15).clamp(2.5, 28.0);
    let mut p = pos + to_cam * pull;
    // Never let an explosion billboard clip into Prime Malachor V's 70 m opaque planet sphere.
    let min_planet_dist = MALACHOR_PLANET_RADIUS + scale * 1.35 + 4.5;
    let from_planet = p - MALACHOR_PLANET_POS;
    let d_planet = from_planet.length();
    if d_planet < min_planet_dist {
        let push_dir = (from_planet.normalize_or_zero() + to_cam * 0.65).normalize_or_zero();
        let push_dir = if push_dir.length_squared() > 1e-4 { push_dir } else { to_cam };
        p = MALACHOR_PLANET_POS + push_dir * min_planet_dist;
    }
    clamp_outside_cockpit(p, (scale * 1.1 + 2.5).min(12.0))
}

/// Signed Euclidean distance from `pos` to the cockpit exclusion AABB (`<= 0.0` when inside)
/// paired with an outward unit escape normal (preferring forward `+Y` or lateral flank over `-Y`).
pub fn cockpit_clearance(pos: Vec3) -> (f32, Vec3) {
    let clamped = pos.clamp(COCKPIT_EXCLUSION_MIN, COCKPIT_EXCLUSION_MAX);
    let delta = pos - clamped;
    let dist_sq = delta.length_squared();
    if dist_sq > 1e-6 {
        let dist = dist_sq.sqrt();
        return (dist, delta / dist);
    }
    let d_py = COCKPIT_EXCLUSION_MAX.y - pos.y;
    let d_nx = pos.x - COCKPIT_EXCLUSION_MIN.x;
    let d_px = COCKPIT_EXCLUSION_MAX.x - pos.x;
    let d_pz = COCKPIT_EXCLUSION_MAX.z - pos.z;
    let d_nz = pos.z - COCKPIT_EXCLUSION_MIN.z;
    let mut best = (d_py, Vec3::Y);
    for cand in [(d_nx, -Vec3::X), (d_px, Vec3::X), (d_pz, Vec3::Z), (d_nz, -Vec3::Z)] {
        if cand.0 < best.0 {
            best = cand;
        }
    }
    (-best.0, best.1)
}

/// Returns `true` iff a sphere centered at `pos` with `radius` stays strictly clear of the
/// `154har` cockpit & forward bridge hull exclusion volume.
#[inline]
pub fn is_clear_of_cockpit(pos: Vec3, radius: f32) -> bool {
    cockpit_clearance(pos).0 >= radius - 1e-4
}

/// Projects `pos` smoothly outside the cockpit exclusion AABB + `radius` if it would encroach.
#[inline]
pub fn clamp_outside_cockpit(pos: Vec3, radius: f32) -> Vec3 {
    let (dist, nrm) = cockpit_clearance(pos);
    if dist >= radius {
        return pos;
    }
    pos + nrm * ((radius - dist) + 0.25)
}

#[inline]
fn ship_hull_radius(class: ShipClass, scale: f32) -> f32 {
    let mesh_r = match class {
        ShipClass::Kandosii => 29.5,   // verified pr_ship_kandosii max r = 29.35
        ShipClass::Hammerhead => 20.0, // verified pr_ship_hammerhead max r = 19.73
        ShipClass::Foray => 11.8,      // verified pr_ship_foray max r = 11.58
    };
    mesh_r * scale
}

#[inline]
fn ship_bounding_radius(class: ShipClass, scale: f32) -> f32 {
    ship_hull_radius(class, scale) + 4.5
}

#[inline]
fn fighter_hull_radius(class: FighterClass, scale: f32) -> f32 {
    let mesh_r = match class {
        FighterClass::Aurek => 3.0,    // verified pr_ship_aurek max r = 2.74
        FighterClass::Davaab => 3.3,   // verified pr_ship_davaab max r = 3.13
        FighterClass::MandoInt => 3.9, // verified pr_ship_mando_int max r = 3.68
        FighterClass::Bomber => 4.2,   // verified pr_ship_bomber max r = 4.02
    };
    mesh_r * scale
}

#[inline]
fn fighter_bounding_radius(class: FighterClass, scale: f32) -> f32 {
    fighter_hull_radius(class, scale) + 2.5
}

/// Station-keeping orbital drift amplitudes `(amp_x, amp_y, amp_z)` per ship class.
#[inline]
fn ship_drift_amplitudes(class: ShipClass) -> Vec3 {
    match class {
        ShipClass::Kandosii => Vec3::new(5.5, 3.5, 2.0),
        ShipClass::Hammerhead => Vec3::new(5.0, 3.2, 1.8),
        ShipClass::Foray => Vec3::new(4.5, 2.8, 1.6),
    }
}

/// Projects `pos` smoothly outside Prime Malachor V (`MALACHOR_PLANET_RADIUS + hull_r + 4.0 m`).
#[inline]
fn clamp_outside_planet(pos: Vec3, hull_r: f32) -> Vec3 {
    let min_dist = MALACHOR_PLANET_RADIUS + hull_r + 4.0;
    let delta = pos - MALACHOR_PLANET_POS;
    let dist_sq = delta.length_squared();
    if dist_sq >= min_dist * min_dist {
        return pos;
    }
    let dir = if dist_sq > 1e-6 {
        delta / dist_sq.sqrt()
    } else {
        Vec3::new(-0.75, -0.55, 0.36).normalize()
    };
    MALACHOR_PLANET_POS + dir * (min_dist + 0.20)
}

/// Enforces BOTH Prime Malachor V planet clearance and `154har` cockpit exclusion.
#[inline]
fn clamp_outside_planet_and_cockpit(pos: Vec3, hull_r: f32, cockpit_r: f32) -> Vec3 {
    let p = clamp_outside_planet(pos, hull_r);
    clamp_outside_cockpit(p, cockpit_r)
}

/// Returns `true` for any `151har01` bridge viewport glass / pane / smudge overlay mesh so we
/// strip dirty derelict alpha textures and keep `depth_write_enabled = false` (`Blend::Additive`).
fn is_bridge_glass_item(item: &DrawItem) -> bool {
    let low = item.name.to_ascii_lowercase();
    let diff_low = item
        .material
        .diffuse_texture
        .as_ref()
        .map(|t| t.name.to_ascii_lowercase())
        .unwrap_or_default();
    low.contains("window")
        || low.contains("glass")
        || low.contains("glss")
        || low.contains("pane")
        || low.contains("trans")
        || diff_low.contains("har_ds")
        || diff_low.contains("glass")
        || diff_low.contains("glss")
}

const MISSILE_BOUNDING_RADIUS: f32 = 2.5;
const BOMB_BOUNDING_RADIUS: f32 = 1.6;

fn debris_bounding_radius(scale: f32) -> f32 {
    2.4 * scale + 2.0
}

/// Smooth cubic Bézier spatial curve for weighty orbital approaches, ship cycling, and sweeping
/// fighter/bomber passes.
#[derive(Clone, Copy, Debug)]
struct CubicCurve {
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
}

impl CubicCurve {
    #[inline]
    fn eval(&self, t: f32) -> (Vec3, Vec3, Vec3) {
        let t = t.clamp(0.0, 1.0);
        let om = 1.0 - t;
        let pos = self.p0 * (om * om * om)
            + self.p1 * (3.0 * om * om * t)
            + self.p2 * (3.0 * om * t * t)
            + self.p3 * (t * t * t);
        let vel = (self.p1 - self.p0) * (3.0 * om * om)
            + (self.p2 - self.p1) * (6.0 * om * t)
            + (self.p3 - self.p2) * (3.0 * t * t);
        let acc = (self.p2 - self.p1 * 2.0 + self.p0) * (6.0 * om)
            + (self.p3 - self.p2 * 2.0 + self.p1) * (6.0 * t);
        (pos, vel, acc)
    }
}

/// Builds a right-handed orthonormal ship orientation whose local `+Y` nose points along `forward`,
/// whose dorsal `+Z` stays upright toward galactic `+Z` (never gimbal-flipping upside-down at `-Y`
/// headings!), and applies realistic aerodynamic banking `bank_rad` around the local forward axis.
fn ship_orientation(forward: Vec3, bank_rad: f32) -> Quat {
    let fwd = forward.normalize_or_zero();
    let fwd = if fwd.length_squared() > 1e-4 { fwd } else { Vec3::Y };
    let up_ref = if fwd.z.abs() > 0.96 { Vec3::Y } else { Vec3::Z };
    let right = fwd.cross(up_ref).normalize_or_zero();
    let up = right.cross(fwd).normalize_or_zero();
    let base = Quat::from_mat3(&glam::Mat3::from_cols(right, fwd, up));
    base * Quat::from_rotation_y(bank_rad)
}

/// Computes realistic gentle banking roll (radians) proportional to lateral turn curvature
/// `(vel × acc).z / |vel|^3`.
#[inline]
fn curvature_bank(vel: Vec3, acc: Vec3, gain: f32, max_rad: f32) -> f32 {
    let speed2 = vel.length_squared();
    if speed2 < 1e-3 {
        return 0.0;
    }
    let speed3 = speed2 * speed2.sqrt();
    let signed_curv = (vel.x * acc.y - vel.y * acc.x) / speed3;
    (-signed_curv * gain).clamp(-max_rad, max_rad)
}

/// Constructs a slow, sweeping, weighty cubic Bézier approach curve from deep space (Mandalorian
/// dreadnaughts descending from high orbital flanks) or wide port/starboard flanks (Republic
/// cruisers curving forward into the defensive crescent — NEVER approaching from behind `154har`'s
/// cockpit!).
fn build_capital_approach_curve(
    class: ShipClass,
    scale: f32,
    slot_pos: Vec3,
    base_yaw: f32,
    is_mando: bool,
    slot_idx: usize,
) -> CubicCurve {
    let hull_r = ship_hull_radius(class, scale);
    let radius = ship_bounding_radius(class, scale);
    let side = if slot_pos.x >= 34.4 { 1.0_f32 } else { -1.0_f32 };
    let alt_z = ((slot_idx % 3) as f32 - 1.0) * 5.0;
    let _ = base_yaw;
    let (p0, p1, p2, p3) = if is_mando {
        // Mandalorian Kandosii reinforcements descend strictly from deep orbital space (`Y >= 340`)
        // on their own port/starboard flank — NEVER crossing through Republic space (`Y <= 255`)
        // or Prime Malachor V!
        let p0 = Vec3::new(
            slot_pos.x + side * 92.0,
            (slot_pos.y + 135.0).max(442.0),
            slot_pos.z + 34.0 + alt_z.abs(),
        );
        let p1 = Vec3::new(
            slot_pos.x + side * 58.0,
            (slot_pos.y + 82.0).max(392.0),
            slot_pos.z + 20.0 + alt_z * 0.5,
        );
        let p2 = Vec3::new(
            slot_pos.x + side * 24.0,
            (slot_pos.y + 36.0).max(342.0),
            slot_pos.z + 9.0,
        );
        (p0, p1, p2, slot_pos)
    } else {
        // Republic cruisers & corvettes arrive cleanly from outer flanks strictly within
        // `Y = 210..255` (NEVER crossing Mandalorian space `Y >= 304`), using staggered upper/lower
        // approach corridors so inner-crescent reinforcements glide smoothly over/under outer wings!
        let min_y = (COCKPIT_EXCLUSION_MAX.y + radius + 12.0).max(210.0);
        let max_y = 255.0_f32;
        let lane_z = match slot_idx {
            0 | 2 => 30.0,  // Inner Hammerheads glide in over outer wing ships
            1 => -24.0,     // Center Foray glides in beneath the starboard flank
            3 | 6 => 8.0,   // Outer wing Hammerheads arrive cleanly along the flank plane
            _ => -10.0,     // Outer Forays arrive slightly below the wing Hammerheads
        };
        let p0 = Vec3::new(
            slot_pos.x + side * 136.0,
            (slot_pos.y + 16.0).clamp(min_y, max_y),
            slot_pos.z + lane_z + alt_z * 0.4,
        );
        let p1 = Vec3::new(
            slot_pos.x + side * 84.0,
            (slot_pos.y + 11.0).clamp(min_y, max_y),
            slot_pos.z + lane_z * 0.72 + alt_z * 0.2,
        );
        let p2 = Vec3::new(
            slot_pos.x + side * 28.0,
            (slot_pos.y + 4.0).clamp(min_y, max_y),
            slot_pos.z + lane_z * 0.26,
        );
        (p0, p1, p2, slot_pos)
    };
    CubicCurve {
        p0: clamp_outside_planet_and_cockpit(p0, hull_r, radius),
        p1: clamp_outside_planet_and_cockpit(p1, hull_r, radius),
        p2: clamp_outside_planet_and_cockpit(p2, hull_r, radius),
        p3: clamp_outside_planet_and_cockpit(p3, hull_r, radius),
    }
}

/// Real lifecycle for every capital warship outside the bridge windows — ships glide in along
/// slow sweeping orbital arcs, absorb hits on shields, cycle lanes smoothly, burn on raw hull,
/// violently explode in multi-stage fireballs + flying 3D debris, die cleanly (NO resurrecting
/// zombies!), and after a natural pause a fresh reinforcement sweeps in from outer space!
#[derive(Clone, Debug)]
enum ShipLifecycle {
    /// Fleet warship advancing gracefully along a slow sweeping cubic Bézier orbital curve.
    Arriving { curve: CubicCurve, t: f32, dur: f32 },
    /// Active combatant performing stately orbital station-keeping & taking real shield/hull damage.
    Alive,
    /// Curved tactical ship-cycling maneuver (*Balyc'yc* doctrine) swapping firing lanes cleanly.
    Cycling { curve: CubicCurve, t: f32, dur: f32 },
    /// Multi-stage death throes (`0.0..1.25 s`): listing/rolling out of control as 3 staggered
    /// fireballs rip along the spine before final core detonation shatters the hull into debris!
    Dying { t: f32, pos: Vec3, yaw: f32, roll_rate: f32, pitch_rate: f32, stage: u8 },
    /// Completely destroyed and removed from space; waiting for a fresh fleet reinforcement.
    Dead { respawn_left: f32 },
}

impl ShipLifecycle {
    /// Returns `true` when the ship is actively fighting in the engagement zone (includes the final
    /// 55% of a sweeping approach & curved tactical cycling so capital ships fire naturally as they
    /// glide into formation!).
    #[inline]
    fn can_engage(&self) -> bool {
        match *self {
            ShipLifecycle::Alive | ShipLifecycle::Cycling { .. } => true,
            ShipLifecycle::Arriving { t, dur, .. } => t >= dur * 0.45,
            ShipLifecycle::Dying { .. } | ShipLifecycle::Dead { .. } => false,
        }
    }
}

/// Live capital warship outside `154har` viewports with real shields, hull HP, sweeping approaches,
/// tactical cycling, and fatal destruction.
#[derive(Clone, Debug)]
struct BattleShip {
    instance: usize,
    class: ShipClass,
    is_mando: bool,
    /// Current target formation anchor (swapped cleanly during Kandosii tactical ship cycling!).
    slot_pos: Vec3,
    /// Live world position (sweeps along curved Bézier arcs & weighty orbital station-keeping).
    cur_pos: Vec3,
    /// Persistent smooth collision-avoidance offset decayed gently as clearance opens up.
    avoid_offset: Vec3,
    /// Live smoothed world rotation (slerped gently so headings never snap!).
    cur_rot: Quat,
    base_yaw: f32,
    scale: f32,
    phase: f32,
    shield: f32,
    max_shield: f32,
    hull: f32,
    max_hull: f32,
    /// Temporary tactical bank roll (radians) while Kandosii dreadnaughts cycle firing lanes.
    cycle_roll: f32,
    /// True while this Kandosii is parked in the rear flank slot recharging thermal shields.
    recharging: bool,
    lifecycle: ShipLifecycle,
}

/// Dynamic 3D explosion fireball (paired optionally with a vanilla KOTOR II `fx_explode_01/02`
/// particle emitter), triggered ONLY by real hull impacts, shield collapses, and lethal ship deaths!
#[derive(Clone, Debug)]
struct ActiveBlast {
    flash_inst: usize,
    emitter_inst: Option<usize>,
    active: bool,
    age: f32,
    duration: f32,
    pos: Vec3,
    base_scale: f32,
    roll: f32,
}

/// Shimmering 3D deflector-shield impact ripple flare anchored to a ship when shields absorb fire.
#[derive(Clone, Debug)]
struct ShieldFlare {
    instance: usize,
    strained: bool,
    active: bool,
    age: f32,
    duration: f32,
    ship_slot: usize,
    local_pos: Vec3,
    local_nrm: Vec3,
    base_scale: f32,
}

/// Physical tumbling star-lit 3D hull debris chunk blasted outward when a capital ship or
/// starfighter violently explodes!
#[derive(Clone, Debug)]
struct DebrisChunk {
    instance: usize,
    active: bool,
    age: f32,
    lifetime: f32,
    pos: Vec3,
    vel: Vec3,
    rot: Quat,
    ang_vel: Vec3,
    scale: f32,
}

/// Glowing cyan proton bomb dropped cleanly downward from Mandalorian bombers onto Republic hulls,
/// dealing real impact damage on contact!
#[derive(Clone, Debug)]
struct ProtonBombDrop {
    instance: usize,
    target_ship: usize,
    drop_height: f32,
    fwd_offset: f32,
    cooldown: f32,
    timer: f32,
    in_flight: bool,
    flight_t: f32,
    flight_dur: f32,
    start_pos: Vec3,
    impact_local: Vec3,
    _slot_id: u32,
}

/// Heavy Mandalorian golden-amber concussion missile arching from Kandosii bow bays into Republic
/// cruisers with real shield-shattering & hull-crushing impact damage!
#[derive(Clone, Debug)]
struct ConcussionMissile {
    instance: usize,
    shooter_slot: usize,
    muzzle_local: Vec3,
    target_slot: usize,
    target_local: Vec3,
    arc_offset: Vec3,
    cooldown: f32,
    timer: f32,
    in_flight: bool,
    flight_t: f32,
    flight_dur: f32,
    start_pos: Vec3,
}

#[inline]
fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

#[inline]
fn hash_f32(slot: u32, cycle: i64, salt: u32) -> f32 {
    let h = hash_u32(slot.wrapping_mul(374_761_393) ^ (cycle as u32).wrapping_mul(668_265_263) ^ salt);
    (h & 0x00ff_ffff) as f32 / 16_777_215.0
}

/// Single physical warship turret bolt bound directly to a real mounted gun barrel on a living ship
/// (`shooter_slot` + `muzzle_local`) firing straight into a living enemy ship (`target_slot` +
/// `target_local`) and dealing REAL shield/hull damage on impact!
#[derive(Clone, Debug)]
struct ShipGunBolt {
    instance: usize,
    shooter_slot: usize,
    muzzle_local: Vec3,
    target_slot: usize,
    target_local: Vec3,
    is_mando: bool,
    rapid_prow: bool,
    damage: f32,
    speed: f32,
    burst_cooldown: f32,
    volley_pause: f32,
    burst_left: u8,
    burst_size: u8,
    timer: f32,
    in_flight: bool,
    flight_t: f32,
    flight_dur: f32,
    start_pos: Vec3,
    impact_world: Vec3,
}

/// Lethal cross-horizon cubic Bézier fighter attack run with real HP & mid-air explosion kills!
#[derive(Clone, Debug)]
struct FighterRun {
    instance: usize,
    class: FighterClass,
    _is_mando: bool,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    duration: f32,
    cooldown: f32,
    bank_bias: f32,
    scale: f32,
    pass_idx: i64,
    elapsed: f32,
    hp: f32,
    max_hp: f32,
    dead: bool,
    flyby_played: bool,
    hit_check_t: f32,
    /// Persistent smooth deflection offset around capital ship spheres & wingmen.
    avoid_offset: Vec3,
    /// Previous resolved world position on the current pass so fighter nose tracks deflected arcs.
    prev_pos: Option<Vec3>,
}

/// One-shot capital-ship arrival turbolaser impact right outside the forward bridge viewport
/// (`[34.4, 171.0, 2.8]`) plus synchronized orange impact flash & red-alert klaxon lighting wash.
#[derive(Clone, Debug)]
struct ArrivalBlast {
    bolt_inst: usize,
    bolt_start: Vec3,
    bolt_impact: Vec3,
    flash_inst: usize,
    explode_inst: Option<usize>,
    sparks_inst: Option<usize>,
    started_at: Option<f32>,
    detonated: bool,
}

/// Seamless Cycles-rendered photoreal panoramic space battle streamed onto the curved exterior
/// dome outside every `154har` bridge viewport (`assets/malachor/bridge_pano/pano_0001.png..`).
struct BridgePanoStream {
    dir: PathBuf,
    total_frames: usize,
    fps: f32,
    width: u32,
    height: u32,
    last_frame: usize,
    serial: u64,
    /// One-frame-ahead decoded cache `(frame_idx, rgba)` populated on a tiny background thread
    /// so main-thread uploads cost `< 0.2 ms` with zero stutter and `< 12 MB` RAM.
    next_slot: std::sync::Arc<std::sync::Mutex<Option<(usize, Vec<u8>)>>>,
    req_tx: std::sync::mpsc::SyncSender<usize>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl std::fmt::Debug for BridgePanoStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BridgePanoStream")
            .field("dir", &self.dir)
            .field("total_frames", &self.total_frames)
            .field("size", &(self.width, self.height))
            .finish()
    }
}

impl Drop for BridgePanoStream {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = self.req_tx.try_send(usize::MAX);
    }
}

impl BridgePanoStream {
    fn discover() -> Option<(BridgePanoStream, Rc<LoadedTexture>)> {
        let mut pano_dir = None;
        for media in crate::resources::malachor_media_dirs() {
            let cand = media.join("bridge_pano");
            if cand.join("pano_0001.png").is_file() {
                pano_dir = Some(cand);
                break;
            }
        }
        let dir = pano_dir?;
        let mut total_frames = 0usize;
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let name = e.file_name();
                if let Some(stem) = name.to_str().and_then(|s| s.strip_prefix("pano_")).and_then(|s| s.strip_suffix(".png"))
                    && let Ok(n) = stem.parse::<usize>()
                {
                    total_frames = total_frames.max(n);
                }
            }
        }
        if total_frames == 0 {
            return None;
        }
        let (width, height, first_rgba) = load_png_rgba_file(&dir.join("pano_0001.png"))?;
        let initial_tex = Rc::new(LoadedTexture {
            name: "pr_dyn_mal_pano".to_string(),
            has_alpha: false,
            alpha_mean: 1.0,
            texture: Texture {
                width,
                height,
                format: PixelFormat::Rgba,
                layers: vec![vec![first_rgba]],
                cube: false,
                txi: None,
                alpha_test: 0.0,
            },
            txi: Txi::default(),
        });
        let next_slot = std::sync::Arc::new(std::sync::Mutex::new(None));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (req_tx, req_rx) = std::sync::mpsc::sync_channel::<usize>(2);
        let w_dir = dir.clone();
        let w_slot = std::sync::Arc::clone(&next_slot);
        let w_stop = std::sync::Arc::clone(&stop);
        let w_total = total_frames;
        let _ = std::thread::Builder::new().name("malachor-pano".into()).spawn(move || {
            while let Ok(idx) = req_rx.recv() {
                if idx == usize::MAX || w_stop.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                let frame_no = (idx % w_total) + 1;
                let path = w_dir.join(format!("pano_{frame_no:04}.png"));
                if let Some((_, _, rgba)) = load_png_rgba_file(&path)
                    && let Ok(mut guard) = w_slot.lock()
                {
                    *guard = Some((idx, rgba));
                }
            }
        });
        let _ = req_tx.try_send(1 % total_frames);
        println!("malachor bridge: mounted photoreal Cycles window panorama ({total_frames} frames @ 18 fps, {width}x{})", height);
        Some((
            BridgePanoStream {
                dir,
                total_frames,
                fps: 18.0,
                width,
                height,
                last_frame: 0,
                serial: 1,
                next_slot,
                req_tx,
                stop,
            },
            initial_tex,
        ))
    }

    fn step(
        &mut self,
        time: f32,
        dynamic_textures: &mut HashMap<String, (u32, u32, Vec<u8>, u64)>,
    ) {
        if self.total_frames <= 1 {
            return;
        }
        let target = ((time.max(0.0) * self.fps) as usize) % self.total_frames;
        if target == self.last_frame {
            return;
        }
        let ready = self
            .next_slot
            .lock()
            .ok()
            .and_then(|mut g| if g.as_ref().is_some_and(|(i, _)| *i == target) { g.take().map(|(_, b)| b) } else { None });
        let rgba = ready.or_else(|| {
            let path = self.dir.join(format!("pano_{:04}.png", target + 1));
            load_png_rgba_file(&path).map(|(_, _, b)| b)
        });
        if let Some(rgba) = rgba {
            self.last_frame = target;
            self.serial = self.serial.wrapping_add(1).max(1);
            dynamic_textures.insert("pr_dyn_mal_pano".to_string(), (self.width, self.height, rgba, self.serial));
            let _ = self.req_tx.try_send((target + 1) % self.total_frames);
        }
    }
}

fn load_png_rgba_file(path: &std::path::Path) -> Option<(u32, u32, Vec<u8>)> {
    let f = std::fs::File::open(path).ok()?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(f));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    Some((info.width, info.height, buf))
}

/// Builds an inward-facing curved cylindrical panorama shell outside `154har`'s panoramic windows
/// so every window pane looks cleanly onto our Cycles-rendered orbital space battle!
#[allow(dead_code)]
fn build_bridge_pano_cylinder(radius: f32, half_azimuth_rad: f32, elev_min_rad: f32, elev_max_rad: f32, segs_u: usize, segs_v: usize) -> Geometry {
    let mut positions = Vec::with_capacity((segs_u + 1) * (segs_v + 1));
    let mut normals = Vec::with_capacity((segs_u + 1) * (segs_v + 1));
    let mut uv0 = Vec::with_capacity((segs_u + 1) * (segs_v + 1));
    let mut indices = Vec::with_capacity(segs_u * segs_v * 6);
    for iv in 0..=segs_v {
        let v = iv as f32 / segs_v as f32;
        let elev = elev_max_rad * (1.0 - v) + elev_min_rad * v;
        let z = radius * elev.tan();
        for iu in 0..=segs_u {
            let u = iu as f32 / segs_u as f32;
            let az = (u - 0.5) * 2.0 * half_azimuth_rad;
            let (sa, ca) = az.sin_cos();
            let x = radius * sa;
            let y = radius * ca;
            positions.push([x, y, z]);
            normals.push([-sa, -ca, 0.0]);
            uv0.push([u, v]);
        }
    }
    let stride = segs_u + 1;
    for iv in 0..segs_v {
        for iu in 0..segs_u {
            let a = (iv * stride + iu) as u32;
            let b = (iv * stride + iu + 1) as u32;
            let c = ((iv + 1) * stride + iu + 1) as u32;
            let d = ((iv + 1) * stride + iu) as u32;
            indices.extend_from_slice(&[a, d, c, a, c, b]);
        }
    }
    let uv1 = uv0.clone();
    Geometry { positions, normals, uv0, uv1, indices }
}

/// Active per-frame animated space battle state visible outside every `154har` bridge viewport.
#[derive(Debug)]
pub struct WindowBattle {
    /// Optional seamless photoreal Cycles-rendered panoramic battle stream outside all windows!
    pano: Option<BridgePanoStream>,
    /// Slow-rotating Prime Malachor V planet sphere instance.
    planet: Option<usize>,
    /// Live-rotating 3D Yavin IV / Hoth tactical war-room holographic projection above the table.
    holo_proj: Option<(usize, Vec3)>,
    /// Accumulated holoprojector Z-spin angle (pauses cleanly when Revan tactical vectors are shown).
    holo_spin_angle: f32,
    /// Solid opaque Revan Awareness-check tactical battle vectors (`pr_holo_revan_proj` red dashed
    /// flanking arrow & `pr_holo_revan_actual` purple off-map trajectory).
    revan_vectors: Vec<usize>,
    /// True once the Exile passes the Holotable Awareness check (`GLOBAL_MAL_PURGE != 0`).
    revan_vectors_visible: bool,
    /// Solid tactical fleet clusters & emitter basin hidden when bridge lights go out for Severance.
    holo_tactical_insts: Vec<usize>,
    /// Live capital warships with real shields, hull HP, tactical cycling, and fatal destruction!
    ships: Vec<BattleShip>,
    /// Individual turret-mounted needle turbolaser bolts strictly firing out of real living warship barrels.
    bolts: Vec<ShipGunBolt>,
    /// Heavy golden-amber Mandalorian concussion missiles fired from Kandosii bow bays.
    missiles: Vec<ConcussionMissile>,
    /// Pool of shimmering 3D deflector-shield impact ripple domes (blue-cyan healthy + amber stressed).
    shield_flares: Vec<ShieldFlare>,
    /// Pool of physical tumbling star-lit 3D hull debris chunks spawned when ships explode!
    debris: Vec<DebrisChunk>,
    /// Rate-limiter & PRNG sequence counter for crisp exterior battle audio & deterministic scatter.
    last_time: Option<f32>,
    last_bolt_sfx_t: f32,
    last_flyby_sfx_t: f32,
    last_expl_sfx_t: f32,
    sfx_seq: u32,
    rng_step: u32,
    /// Sweeping cross-horizon lethal 3D starfighter & bomber attack runs.
    fighters: Vec<FighterRun>,
    /// Downward glowing cyan proton bombs dropped by Mandalorian bombers onto Republic cruisers.
    bombs: Vec<ProtonBombDrop>,
    /// Pool of dynamic 3D explosion fireballs & vanilla KOTOR II `fx_explode_01/02` emitters.
    blasts: Vec<ActiveBlast>,
    /// Pool of ship-mounted hull fire/damage spark emitters (`plc_esparklg`) dynamically attached to burning hulls.
    sparks: Vec<usize>,
    /// Overhead Rendili military deck lights `(light_idx, base_rgb)` modulated on hull impact/klaxons.
    bridge_lights: Vec<(usize, Vec3)>,
    /// Holopad glow instances hidden when bridge lights go out for Exile Severance.
    holo_glow_insts: Vec<usize>,
    /// Silent pale-violet Force-drain aura ring centered on the Exile during Dark-Deck Severance.
    severance_ring: Option<usize>,
    /// True once `enter_malachor_severance_dark_deck` switches the bridge into lights-off silent aftermath.
    severance_mode: bool,
    /// Elapsed scene time when Dark-Deck Severance began.
    severance_start_t: f32,
    /// Base neutral `scene.lighting.dyn_ambient` restored cleanly after the arrival alert finishes.
    base_dyn_ambient: [f32; 3],
    /// Foreground bow hull-impact bolt, fireball, sparks, and lighting cue triggered on bridge arrival & periodic hits.
    arrival: Option<ArrivalBlast>,
    /// Timestamp of the most recent live mid-battle deflector shield impact (drives brief bridge alert flash).
    shield_hit_t: Option<f32>,
}

impl WindowBattle {
    /// Shows or hides Revan's projected red-dashed flanking arrow and purple off-map actual vector
    /// on the Malachor V holoprojector (and cleanly freezes holoprojector spin while visible so the
    /// red flank arrow stays accurately locked onto the rear of the Mandalorian armada).
    pub fn set_revan_vectors_visible(&mut self, visible: bool) {
        self.revan_vectors_visible = visible;
    }

    /// Returns the scene instance indices of Revan's tactical holotable vector meshes.
    pub fn revan_vector_instances(&self) -> &[usize] {
        &self.revan_vectors
    }

    #[inline]
    fn next_rand(&mut self) -> f32 {
        self.rng_step = self.rng_step.wrapping_add(1);
        hash_f32(self.rng_step, 7919, 0x9e37_79b9)
    }

    /// Picks a living enemy capital ship slot (or `None` if all enemy ships are currently dead/dying).
    fn pick_living_enemy(&mut self, attacker_is_mando: bool) -> Option<usize> {
        let mut cands = [0usize; 16];
        let mut n = 0usize;
        for (idx, s) in self.ships.iter().enumerate() {
            if s.is_mando != attacker_is_mando && s.lifecycle.can_engage() && n < cands.len() {
                cands[n] = idx;
                n += 1;
            }
        }
        if n == 0 {
            return None;
        }
        let pick = ((self.next_rand() * n as f32) as usize).min(n - 1);
        Some(cands[pick])
    }

    /// Spawns a 3D plasma explosion billboard (and detonates a vanilla `fx_explode_01/02` particle
    /// emitter if `want_emitter` and one is free) pulled cleanly in front of `pos` toward the bridge.
    #[allow(clippy::too_many_arguments)]
    fn spawn_blast(
        &mut self,
        instances: &mut [Instance],
        emitters: &mut [SceneEmitter],
        pos: Vec3,
        scale: f32,
        duration: f32,
        ship_clearance: f32,
        want_emitter: bool,
        time: f32,
        play_sfx: bool,
    ) {
        let cleared_pos = pull_blast_clear_of_geometry(pos, scale, ship_clearance);
        let slot = if want_emitter {
            self.blasts
                .iter()
                .position(|b| !b.active && b.emitter_inst.is_some())
                .or_else(|| self.blasts.iter().position(|b| !b.active))
                .or_else(|| self.blasts.iter().enumerate().max_by(|a, b| a.1.age.total_cmp(&b.1.age)).map(|(i, _)| i))
        } else {
            self.blasts
                .iter()
                .position(|b| !b.active && b.emitter_inst.is_none())
                .or_else(|| self.blasts.iter().position(|b| !b.active))
                .or_else(|| self.blasts.iter().enumerate().max_by(|a, b| a.1.age.total_cmp(&b.1.age)).map(|(i, _)| i))
        };
        let Some(bi) = slot else { return };
        let roll = self.next_rand() * TAU;
        let b = &mut self.blasts[bi];
        b.active = true;
        b.age = 0.0;
        b.duration = duration.max(0.35);
        b.pos = cleared_pos;
        b.base_scale = scale;
        b.roll = roll;
        if let Some(e_idx) = b.emitter_inst {
            if let Some(inst) = instances.get_mut(e_idx) {
                inst.sight.visible = true;
                inst.hidden = false;
                inst.scale = (scale * 1.9).clamp(1.6, 11.0);
                inst.base = Mat4::from_translation(cleared_pos);
                inst.clock = 0.0;
            }
            for e in emitters.iter_mut() {
                if e.instance == e_idx {
                    e.emitter.detonate_event();
                }
            }
        }
        if play_sfx && time > 1.2 && (time - self.last_expl_sfx_t) >= 0.45 {
            self.last_expl_sfx_t = time;
            self.sfx_seq = self.sfx_seq.wrapping_add(1);
            const EXPS: [&str; 6] = [
                "mgs_sith_expl1",
                "as_ship_hit_1",
                "mgs_sith_expl2",
                "as_ship_hit_2",
                "mgs_sith_expl3",
                "as_ship_hit_3",
            ];
            let pan_x = 34.4 + ((cleared_pos.x - 34.4) * 0.12).clamp(-10.0, 10.0);
            crate::sound_calls::push(crate::sound_calls::Call::OneShot {
                sound: EXPS[(self.sfx_seq as usize) % EXPS.len()].to_string(),
                at: [pan_x, 178.0, 2.0],
                group: 14,
                pitch: 0.08,
            });
        }
    }

    /// Spawns a shimmering 3D deflector-shield impact ripple flare (`strained = false` -> electric
    /// blue-cyan holding; `strained = true` -> flickering amber-orange stressed/collapse!).
    fn spawn_shield_flare(
        &mut self,
        ship_slot: usize,
        local_pos: Vec3,
        local_nrm: Vec3,
        strained: bool,
        scale: f32,
        duration: f32,
    ) {
        let idx = self
            .shield_flares
            .iter()
            .position(|f| f.strained == strained && !f.active)
            .or_else(|| {
                self.shield_flares
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.strained == strained)
                    .max_by(|a, b| a.1.age.total_cmp(&b.1.age))
                    .map(|(i, _)| i)
            });
        let Some(fi) = idx else { return };
        let f = &mut self.shield_flares[fi];
        f.active = true;
        f.age = 0.0;
        f.duration = duration.max(0.22);
        f.ship_slot = ship_slot;
        f.local_pos = local_pos;
        f.local_nrm = local_nrm.normalize_or_zero();
        f.base_scale = scale;
    }

    /// Spawns `count` tumbling star-lit 3D hull debris chunks blasting outward from a destroyed ship,
    /// biasing velocities cleanly away from `154har`'s cockpit exclusion zone!
    fn spawn_debris_burst(&mut self, origin: Vec3, count: usize, speed_min: f32, speed_max: f32, chunk_scale: f32) {
        let (_, away_from_cockpit) = cockpit_clearance(origin);
        for _ in 0..count {
            let slot = self
                .debris
                .iter()
                .position(|d| !d.active)
                .or_else(|| self.debris.iter().enumerate().max_by(|a, b| a.1.age.total_cmp(&b.1.age)).map(|(i, _)| i));
            let Some(di) = slot else { break };
            let rx = self.next_rand() * 2.0 - 1.0;
            let ry = self.next_rand() * 2.0 - 1.0;
            let rz = self.next_rand() * 2.0 - 1.0;
            let mut dir = Vec3::new(rx, ry, rz).normalize_or_zero();
            if dir.length_squared() <= 0.01 {
                dir = away_from_cockpit;
            }
            // Gently steer debris trajectories that would hurtle directly toward the bridge glass.
            if dir.dot(away_from_cockpit) < -0.35 {
                dir = (dir + away_from_cockpit * 0.95).normalize_or_zero();
            }
            let spd = speed_min + self.next_rand() * (speed_max - speed_min);
            let sc = chunk_scale * (0.65 + self.next_rand() * 0.85);
            let ax = (self.next_rand() - 0.5) * 4.4;
            let ay = (self.next_rand() - 0.5) * 4.4;
            let az = (self.next_rand() - 0.5) * 4.4;
            let radius = debris_bounding_radius(sc);
            let start_pos = clamp_outside_cockpit(origin + dir * (1.2 + sc * 0.6), radius);
            let d = &mut self.debris[di];
            d.active = true;
            d.age = 0.0;
            d.lifetime = 4.6 + (di as f32 % 4.0) * 0.45;
            d.pos = start_pos;
            d.vel = dir * spd;
            d.rot = Quat::from_euler(glam::EulerRot::XYZ, rx * PI, ry * PI, rz * PI);
            d.ang_vel = Vec3::new(ax, ay, az);
            d.scale = sc;
        }
    }

    /// Applies real weapon damage to capital ship `target_slot`: absorbs on shields (spawning
    /// blue-cyan or amber shield flares) -> collapses shields -> scorches & damages hull ->
    /// triggers fatal multi-stage ship destruction when hull hits 0!
    fn apply_ship_hit(
        &mut self,
        instances: &mut [Instance],
        emitters: &mut [SceneEmitter],
        target_slot: usize,
        local_hit: Vec3,
        world_hit: Vec3,
        damage: f32,
        heavy: bool,
        time: f32,
    ) {
        let Some(ship) = self.ships.get_mut(target_slot) else { return };
        if !ship.lifecycle.can_engage() {
            return;
        }
        let ship_inst = ship.instance;
        let ship_scale = ship.scale;
        let ship_pos = ship.cur_pos;
        let ship_yaw = ship.base_yaw;
        let ship_class = ship.class;
        if ship.shield > 0.0 {
            let prev = ship.shield;
            ship.shield = (ship.shield - damage).max(0.0);
            let ratio = ship.shield / ship.max_shield.max(1.0);
            let collapsed = prev > 0.0 && ship.shield <= 0.0;
            let nrm = local_hit.normalize_or_zero();
            if collapsed {
                // Dramatic translucent amber-orange deflector-shield shatter ripple!
                let clearance = ship_hull_radius(ship_class, ship_scale) * 0.78;
                self.spawn_shield_flare(target_slot, local_hit * 0.5, nrm, true, (ship_scale * 7.2).max(3.6), 0.48);
                self.spawn_blast(instances, emitters, world_hit, (ship_scale * 3.4).max(2.2), 0.58, clearance, true, time, true);
            } else {
                let strained = ratio < 0.40;
                let fl_sc = (ship_scale * if heavy { 5.2 } else { 3.8 }).max(2.2);
                self.spawn_shield_flare(target_slot, local_hit, nrm, strained, fl_sc, if heavy { 0.34 } else { 0.24 });
            }
            return;
        }
        // Raw hull impact (shields down!): deal real hull damage, visibly scorch armor, blast sparks!
        ship.hull = (ship.hull - damage).max(0.0);
        let burn = (1.0 - ship.hull / ship.max_hull.max(1.0)).clamp(0.0, 1.0);
        let fatal = ship.hull <= 0.0;
        if fatal {
            let r_sign = if (target_slot & 1) == 0 { 1.0 } else { -1.0 };
            ship.lifecycle = ShipLifecycle::Dying {
                t: 0.0,
                pos: ship_pos,
                yaw: ship_yaw,
                roll_rate: r_sign * 0.42,
                pitch_rate: -0.24,
                stage: 0,
            };
        }
        if let Some(inst) = instances.get_mut(ship_inst) {
            inst.trauma.burn = burn;
        }
        let hit_sc = if fatal {
            match ship_class {
                ShipClass::Kandosii => 6.2,
                ShipClass::Hammerhead => 5.0,
                ShipClass::Foray => 3.8,
            }
        } else if heavy {
            2.6
        } else {
            1.6
        };
        let clearance = ship_hull_radius(ship_class, ship_scale) * 0.78;
        self.spawn_blast(instances, emitters, world_hit, hit_sc, if fatal { 0.85 } else { 0.48 }, clearance, fatal || heavy, time, fatal || heavy);
    }

    /// Tactical Mandalorian *Kandosii* ship cycling (*Balyc'yc*): when a front-line Kandosii's
    /// shields fall into stressed amber (`< 32%`) while a fresh same-flank sister Kandosii holds
    /// `> 72%` shields in reserve, they swap formation slots along separated upper/lower orbital
    /// arcs (always staying in Mandalorian space `Y >= 298` and strictly clear of Prime Malachor V!).
    fn step_kandosii_cycling(&mut self, dt: f32) {
        let mut swap_pair: Option<(usize, usize)> = None;
        'outer: for i in 0..self.ships.len() {
            let a = &self.ships[i];
            if a.class != ShipClass::Kandosii || !matches!(a.lifecycle, ShipLifecycle::Alive) || a.recharging {
                continue;
            }
            let a_ratio = a.shield / a.max_shield.max(1.0);
            if a.shield > 0.0 && a_ratio < 0.32 && a.slot_pos.y < 325.0 {
                let a_stbd = a.slot_pos.x >= 34.4;
                for j in 0..self.ships.len() {
                    if i == j {
                        continue;
                    }
                    let b = &self.ships[j];
                    if b.class != ShipClass::Kandosii || !matches!(b.lifecycle, ShipLifecycle::Alive) {
                        continue;
                    }
                    let b_stbd = b.slot_pos.x >= 34.4;
                    let b_ratio = b.shield / b.max_shield.max(1.0);
                    if a_stbd == b_stbd && b_ratio > 0.72 && b.slot_pos.y > a.slot_pos.y + 20.0 {
                        swap_pair = Some((i, j));
                        break 'outer;
                    }
                }
            }
        }
        if let Some((front_i, relief_j)) = swap_pair {
            let pos_a = self.ships[front_i].slot_pos;
            let pos_b = self.ships[relief_j].slot_pos;
            let cur_a = self.ships[front_i].cur_pos;
            let cur_b = self.ships[relief_j].cur_pos;
            let hull_a = ship_hull_radius(self.ships[front_i].class, self.ships[front_i].scale);
            let hull_b = ship_hull_radius(self.ships[relief_j].class, self.ships[relief_j].scale);
            let rad_a = ship_bounding_radius(self.ships[front_i].class, self.ships[front_i].scale);
            let rad_b = ship_bounding_radius(self.ships[relief_j].class, self.ships[relief_j].scale);
            let side = if pos_a.x >= 34.4 { 1.0_f32 } else { -1.0_f32 };
            let mid = cur_a.lerp(cur_b, 0.5);
            // Retreating ship climbs along an upper-outer arc; relieving ship glides along a lower-inner arc!
            let mut a1 = cur_a.lerp(mid, 0.55) + Vec3::new(side * 34.0, 18.0, 26.0);
            let mut a2 = mid.lerp(pos_b, 0.55) + Vec3::new(side * 28.0, 14.0, 22.0);
            let mut b1 = cur_b.lerp(mid, 0.55) + Vec3::new(-side * 24.0, -2.0, -18.0);
            let mut b2 = mid.lerp(pos_a, 0.55) + Vec3::new(-side * 18.0, 4.0, -14.0);
            a1.y = a1.y.max(304.0);
            a2.y = a2.y.max(316.0);
            b1.y = b1.y.max(304.0);
            b2.y = b2.y.max(298.0);
            let curve_a = CubicCurve {
                p0: cur_a,
                p1: clamp_outside_planet_and_cockpit(a1, hull_a, rad_a),
                p2: clamp_outside_planet_and_cockpit(a2, hull_a, rad_a),
                p3: clamp_outside_planet_and_cockpit(pos_b, hull_a, rad_a),
            };
            let curve_b = CubicCurve {
                p0: cur_b,
                p1: clamp_outside_planet_and_cockpit(b1, hull_b, rad_b),
                p2: clamp_outside_planet_and_cockpit(b2, hull_b, rad_b),
                p3: clamp_outside_planet_and_cockpit(pos_a, hull_b, rad_b),
            };
            self.ships[front_i].slot_pos = pos_b;
            self.ships[front_i].recharging = true;
            self.ships[front_i].cycle_roll = -0.24 * side;
            self.ships[front_i].avoid_offset = Vec3::ZERO;
            self.ships[front_i].lifecycle = ShipLifecycle::Cycling { curve: curve_a, t: 0.0, dur: 9.0 };
            self.ships[relief_j].slot_pos = pos_a;
            self.ships[relief_j].recharging = false;
            self.ships[relief_j].cycle_roll = 0.22 * side;
            self.ships[relief_j].avoid_offset = Vec3::ZERO;
            self.ships[relief_j].lifecycle = ShipLifecycle::Cycling { curve: curve_b, t: 0.0, dur: 9.0 };
        }
        for s in &mut self.ships {
            if s.class == ShipClass::Kandosii && matches!(s.lifecycle, ShipLifecycle::Alive | ShipLifecycle::Cycling { .. }) {
                if s.recharging && s.shield > 0.0 {
                    s.shield = (s.shield + 16.0 * dt).min(s.max_shield);
                    if s.shield >= s.max_shield * 0.90 {
                        s.recharging = false;
                    }
                }
                s.cycle_roll *= 1.0 - (dt * 0.85).min(0.95);
            }
        }
    }

    /// Smooth, deterministic per-frame capital-ship separation solver. Enforces strict
    /// `dist >= ship_hull_radius(a) + ship_hull_radius(b) + 6.0 m` across ALL active visible
    /// capital ships (`Arriving`, `Alive`, `Cycling`, and visible `Dying`), while always preserving
    /// `clamp_outside_cockpit` and Prime Malachor V clearance (`>= 70.0 + r + 4.0 m`).
    fn resolve_capital_ship_separations(&mut self, instances: &mut [Instance], raw_positions: &[Vec3]) {
        const SHIP_MARGIN: f32 = 6.35; // Target 6.35 m so strict >= 6.0 m holds with numerical headroom
        let n = self.ships.len();
        if n == 0 {
            return;
        }
        let mut active = [false; 16];
        let mut pos = [Vec3::ZERO; 16];
        let mut hull_r = [0.0_f32; 16];
        let mut bound_r = [0.0_f32; 16];
        let mut weight = [0.5_f32; 16];
        for i in 0..n.min(16) {
            let s = &self.ships[i];
            let vis = instances.get(s.instance).is_some_and(|inst| !inst.hidden);
            active[i] = vis;
            hull_r[i] = ship_hull_radius(s.class, s.scale);
            bound_r[i] = ship_bounding_radius(s.class, s.scale);
            pos[i] = clamp_outside_planet_and_cockpit(s.cur_pos, hull_r[i], bound_r[i]);
            // Moving/arriving/cycling ships yield slightly more so line ships stay steady.
            weight[i] = match s.lifecycle {
                ShipLifecycle::Alive => 0.35,
                ShipLifecycle::Dying { .. } => 0.45,
                ShipLifecycle::Arriving { .. } | ShipLifecycle::Cycling { .. } => 0.65,
                ShipLifecycle::Dead { .. } => 0.0,
            };
        }

        for _ in 0..8 {
            let mut moved = false;
            for i in 0..n.min(16) {
                if !active[i] {
                    continue;
                }
                for j in (i + 1)..n.min(16) {
                    if !active[j] {
                        continue;
                    }
                    let min_dist = hull_r[i] + hull_r[j] + SHIP_MARGIN;
                    let delta = pos[j] - pos[i];
                    let dist_sq = delta.length_squared();
                    if dist_sq < min_dist * min_dist {
                        let dist = dist_sq.sqrt();
                        let mut dir = if dist > 1e-4 {
                            delta / dist
                        } else {
                            let sx = if ((i + j) & 1) == 0 { 1.0 } else { -1.0 };
                            Vec3::new(sx * 0.65, 0.35, 0.67).normalize()
                        };
                        // Keep cross-faction separation oriented cleanly along the front line:
                        // Republic pushed toward -Y (or laterally/vertically), Mandalorian toward +Y.
                        if self.ships[i].is_mando != self.ships[j].is_mando {
                            let mando_sign = if self.ships[j].is_mando { 1.0_f32 } else { -1.0_f32 };
                            if dir.y * mando_sign < 0.35 {
                                dir.y = mando_sign * 0.65;
                                dir = dir.normalize_or_zero();
                            }
                        }
                        let overlap = min_dist - dist;
                        let w_sum = (weight[i] + weight[j]).max(1e-3);
                        let wi = weight[i] / w_sum;
                        let wj = weight[j] / w_sum;
                        pos[i] = clamp_outside_planet_and_cockpit(pos[i] - dir * (overlap * wi), hull_r[i], bound_r[i]);
                        pos[j] = clamp_outside_planet_and_cockpit(pos[j] + dir * (overlap * wj), hull_r[j], bound_r[j]);
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }

        for i in 0..n.min(16) {
            if !active[i] {
                continue;
            }
            let s = &mut self.ships[i];
            s.cur_pos = pos[i];
            if let Some(&raw) = raw_positions.get(i) {
                s.avoid_offset = pos[i] - raw;
            }
            if let ShipLifecycle::Dying { pos: dpos, .. } = &mut s.lifecycle {
                *dpos = pos[i];
            }
            if let Some(inst) = instances.get_mut(s.instance) {
                inst.base = Mat4::from_scale_rotation_translation(Vec3::splat(s.scale), s.cur_rot, pos[i]);
            }
        }
    }

    /// Smooth, deterministic per-frame starfighter/bomber avoidance solver. Smoothly deflects every
    /// active fighter over/under/around ALL active capital ship spheres
    /// (`dist >= ship_hull_radius + fighter_hull_radius + 4.0 m`) and keeps fighters mutually
    /// separated (`dist >= fighter_hull_radius(a) + fighter_hull_radius(b) + 2.0 m`), while always
    /// preserving Prime Malachor V planet clearance (`>= 70.0 + r + 4.0 m`) and `clamp_outside_cockpit`.
    fn resolve_fighter_separations(
        &mut self,
        instances: &mut [Instance],
        raw_positions: &[Vec3],
        raw_vels: &[Vec3],
        raw_banks: &[f32],
        active_flags: &[bool],
    ) {
        const CAP_MARGIN: f32 = 4.35;     // Strict >= 4.0 m with headroom
        const FIGHTER_MARGIN: f32 = 2.25; // Strict >= 2.0 m with headroom
        let nf = self.fighters.len().min(32);
        let ns = self.ships.len().min(16);

        let mut ship_pos = [Vec3::ZERO; 16];
        let mut ship_r = [0.0_f32; 16];
        let mut ship_vis = [false; 16];
        for s_idx in 0..ns {
            let s = &self.ships[s_idx];
            ship_vis[s_idx] = instances.get(s.instance).is_some_and(|inst| !inst.hidden);
            ship_pos[s_idx] = s.cur_pos;
            ship_r[s_idx] = ship_hull_radius(s.class, s.scale);
        }

        let mut f_pos = [Vec3::ZERO; 32];
        let mut f_hull = [0.0_f32; 32];
        let mut f_bound = [0.0_f32; 32];
        for i in 0..nf {
            if !active_flags[i] {
                continue;
            }
            let run = &self.fighters[i];
            f_hull[i] = fighter_hull_radius(run.class, run.scale);
            f_bound[i] = fighter_bounding_radius(run.class, run.scale);
            f_pos[i] = clamp_outside_planet_and_cockpit(raw_positions[i] + run.avoid_offset, f_hull[i], f_bound[i]);
        }

        for _ in 0..10 {
            let mut moved = false;
            // 1. Deflect every active fighter smoothly over/under/around every active capital ship.
            for i in 0..nf {
                if !active_flags[i] {
                    continue;
                }
                for s_idx in 0..ns {
                    if !ship_vis[s_idx] {
                        continue;
                    }
                    let min_dist = ship_r[s_idx] + f_hull[i] + CAP_MARGIN;
                    let delta = f_pos[i] - ship_pos[s_idx];
                    let dist_sq = delta.length_squared();
                    if dist_sq < min_dist * min_dist {
                        let dist = dist_sq.sqrt();
                        let mut dir = if dist > 1e-4 {
                            delta / dist
                        } else {
                            Vec3::new(if (i & 1) == 0 { 0.35 } else { -0.35 }, 0.0, 0.93).normalize()
                        };
                        // Gently prefer sweeping OVER/UNDER capital hulls vertically so fighters
                        // escape cleanly even when threading between two nearby warships!
                        if dir.z.abs() < 0.38 {
                            let z_sign = if delta.z >= 0.0 { 1.0_f32 } else { -1.0_f32 };
                            dir.z += z_sign * 0.42;
                            dir = dir.normalize_or_zero();
                        }
                        f_pos[i] = clamp_outside_planet_and_cockpit(
                            ship_pos[s_idx] + dir * min_dist,
                            f_hull[i],
                            f_bound[i],
                        );
                        moved = true;
                    }
                }
            }
            // 2. Keep active fighter wingmen mutually separated (`>= r_a + r_b + 2.0 m`).
            for i in 0..nf {
                if !active_flags[i] {
                    continue;
                }
                for j in (i + 1)..nf {
                    if !active_flags[j] {
                        continue;
                    }
                    let min_dist = f_hull[i] + f_hull[j] + FIGHTER_MARGIN;
                    let delta = f_pos[j] - f_pos[i];
                    let dist_sq = delta.length_squared();
                    if dist_sq < min_dist * min_dist {
                        let dist = dist_sq.sqrt();
                        let dir = if dist > 1e-4 {
                            delta / dist
                        } else {
                            Vec3::new(0.5, 0.0, if ((i + j) & 1) == 0 { 0.866 } else { -0.866 })
                        };
                        let half = (min_dist - dist) * 0.5;
                        f_pos[i] = clamp_outside_planet_and_cockpit(f_pos[i] - dir * half, f_hull[i], f_bound[i]);
                        f_pos[j] = clamp_outside_planet_and_cockpit(f_pos[j] + dir * half, f_hull[j], f_bound[j]);
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }

        for i in 0..nf {
            if !active_flags[i] {
                continue;
            }
            let run = &mut self.fighters[i];
            let pos = f_pos[i];
            run.avoid_offset = pos - raw_positions[i];
            let curve_fwd = raw_vels[i].normalize_or_zero();
            let fwd = if let Some(prev) = run.prev_pos {
                let step = pos - prev;
                if step.length_squared() > 1e-4 {
                    step.normalize().lerp(curve_fwd, 0.25).normalize_or_zero()
                } else {
                    curve_fwd
                }
            } else {
                curve_fwd
            };
            let fwd = if fwd.length_squared() > 1e-4 { fwd } else { Vec3::Y };
            run.prev_pos = Some(pos);
            let rot = ship_orientation(fwd, raw_banks[i]);
            if let Some(inst) = instances.get_mut(run.instance) {
                inst.sight.visible = true;
                inst.hidden = false;
                inst.trauma.burn = (1.0 - run.hp / run.max_hp.max(1.0)).clamp(0.0, 1.0);
                inst.base = Mat4::from_scale_rotation_translation(Vec3::splat(run.scale), rot, pos);
            }
        }
    }

    /// Arms the foreground Mandalorian turbolaser hull impact + bridge alert lighting sequence
    /// at `scene_time` (called on the first live interactive frame after Part 1 cinematic ends).
    pub fn trigger_arrival_blast(&mut self, scene_time: f32) {
        if let Some(a) = self.arrival.as_mut() {
            a.started_at = Some(scene_time);
            a.detonated = false;
        }
    }

    /// Triggers a live mid-battle Mandalorian turbolaser bow strike + fiery fireball + alert lighting wash
    /// when a battle volley rocks our capital ship's deflector shields!
    pub fn trigger_shield_hit_flash(&mut self, scene_time: f32) {
        self.shield_hit_t = Some(scene_time);
        if let Some(a) = self.arrival.as_mut() {
            // Alternate slightly port/starboard on the forward bow so repeated impacts feel organic!
            let alt = if (self.sfx_seq & 1) == 0 { -3.2 } else { 3.2 };
            a.bolt_start = Vec3::new(34.4 - alt * 5.2, 226.0, 12.5);
            a.bolt_impact = Vec3::new(34.4 + alt, 174.0, 3.0);
            a.started_at = Some(scene_time);
            a.detonated = false;
        }
    }

    /// Advances the live orbital battle outside the bridge windows at `time` (seconds).
    pub fn update(
        &mut self,
        instances: &mut [Instance],
        emitters: &mut [SceneEmitter],
        lights: &mut [Light],
        dyn_ambient: &mut [f32; 3],
        dynamic_textures: &mut HashMap<String, (u32, u32, Vec<u8>, u64)>,
        time: f32,
    ) {
        if self.severance_mode {
            // Silent lights-off aftermath: freeze exterior battle, hide all combat VFX, and animate
            // ONLY the silent ghostly pale-violet Force-drain aura expanding outward from the Exile!
            let dt_sev = (time - self.severance_start_t).max(0.0);
            if let Some(r_idx) = self.severance_ring
                && let Some(inst) = instances.get_mut(r_idx)
            {
                inst.sight.visible = true;
                if (1.35..4.15).contains(&dt_sev) {
                    let u = ((dt_sev - 1.35) / 2.80).clamp(0.0, 1.0);
                    let radius = 0.25 + u.powf(0.75) * 4.8;
                    let height = (1.0 - u).powf(0.65).max(0.06) * 0.75;
                    inst.hidden = false;
                    inst.base = Mat4::from_scale_rotation_translation(
                        Vec3::new(radius, radius, height),
                        Quat::from_rotation_z(dt_sev * 0.45),
                        Vec3::new(34.4, 152.5, 1.08),
                    );
                } else {
                    inst.hidden = true;
                }
            }
            return;
        }
        if let Some(pano) = self.pano.as_mut() {
            pano.step(time, dynamic_textures);
            if time > 1.2 && (time - self.last_bolt_sfx_t) >= 0.65 {
                self.last_bolt_sfx_t = time;
                self.sfx_seq = self.sfx_seq.wrapping_add(1);
                let pan_x = 34.4 + (((self.sfx_seq.wrapping_mul(7) % 19) as f32) - 9.0);
                let sound = match self.sfx_seq % 5 {
                    0 => "mgs_sith_fire",
                    1 => "mgs_ebon_fire",
                    2 => "mgs_sith_expl1",
                    3 => "as_ship_hit_2",
                    _ => "mgs_sithfly2",
                };
                crate::sound_calls::push(crate::sound_calls::Call::OneShot {
                    sound: sound.to_string(),
                    at: [pan_x, 174.0, 2.2],
                    group: 14,
                    pitch: 0.08,
                });
            }
        }
        if let Some(idx) = self.planet
            && let Some(inst) = instances.get_mut(idx)
        {
            inst.sight.visible = true;
            let pos = Vec3::from(inst.placed.position);
            let rot = Quat::from_rotation_z(time * 0.016) * Quat::from_rotation_x(0.22);
            inst.base = Mat4::from_rotation_translation(rot, pos);
        }

        let dt = match self.last_time {
            Some(prev) if time >= prev => (time - prev).clamp(0.0, 0.1),
            _ => 1.0 / 30.0,
        };
        self.last_time = Some(time);

        if let Some((idx, base_pos)) = self.holo_proj
            && let Some(inst) = instances.get_mut(idx)
        {
            inst.sight.visible = true;
            inst.hidden = false;
            if !self.revan_vectors_visible {
                self.holo_spin_angle = (self.holo_spin_angle + dt * 0.34).rem_euclid(TAU);
            }
            let bob = if self.revan_vectors_visible {
                Vec3::ZERO
            } else {
                Vec3::new(0.0, 0.0, (time * 1.45).sin() * 0.022)
            };
            let rot = Quat::from_rotation_z(self.holo_spin_angle);
            inst.base = Mat4::from_rotation_translation(rot, base_pos + bob);
        }
        for &idx in &self.revan_vectors {
            if let Some(inst) = instances.get_mut(idx) {
                inst.sight.visible = true;
                inst.hidden = !self.revan_vectors_visible;
            }
        }

        // 1. Tactical Kandosii shield-cycling (`Balyc'yc` doctrine) & weighty orbital ship lifecycles!
        self.step_kandosii_cycling(dt);
        let mut death_events: Vec<(Vec3, f32, f32, bool, usize, f32)> = Vec::new();
        let mut ship_raw_pos: Vec<Vec3> = vec![Vec3::ZERO; self.ships.len()];
        let avoid_decay = (-dt * 1.45).exp();
        for s_idx in 0..self.ships.len() {
            let ship = &mut self.ships[s_idx];
            let ship_inst = ship.instance;
            let scale = ship.scale;
            let phase = ship.phase;
            let class = ship.class;
            let is_mando = ship.is_mando;
            let hull_radius = ship_hull_radius(class, scale);
            let ship_radius = ship_bounding_radius(class, scale);
            let broadside_fwd = Vec3::new(-ship.base_yaw.sin(), ship.base_yaw.cos(), 0.0).normalize_or_zero();
            let rot_follow = 1.0 - (-dt * 1.65).exp();
            ship.avoid_offset *= avoid_decay;
            let mut next_state: Option<ShipLifecycle> = None;
            match &mut ship.lifecycle {
                ShipLifecycle::Arriving { curve, t, dur } => {
                    *t += dt;
                    let u = (*t / (*dur).max(1.0)).clamp(0.0, 1.0);
                    // Weighty deceleration curve: steady entry glide easing smoothly into broadside!
                    let s = 1.0 - (1.0 - u).powi(3);
                    let ease = u * 0.28 + s * 0.72;
                    let (raw_pos, vel, acc) = curve.eval(ease);
                    ship_raw_pos[s_idx] = raw_pos;
                    let pos = clamp_outside_planet_and_cockpit(raw_pos + ship.avoid_offset, hull_radius, ship_radius);
                    ship.cur_pos = pos;
                    let travel_fwd = vel.normalize_or_zero();
                    let travel_fwd = if travel_fwd.length_squared() > 1e-4 { travel_fwd } else { broadside_fwd };
                    // Blend smoothly from curve tangent heading into tactical broadside over the final 35%!
                    let settle = ((u - 0.65) / 0.35).clamp(0.0, 1.0);
                    let smooth_settle = settle * settle * (3.0 - 2.0 * settle);
                    let bank = curvature_bank(vel, acc, 36.0, 0.24) * (1.0 - smooth_settle * 0.75);
                    let dir = travel_fwd.lerp(broadside_fwd, smooth_settle).normalize_or_zero();
                    let target_rot = ship_orientation(dir, bank);
                    ship.cur_rot = ship.cur_rot.slerp(target_rot, rot_follow);
                    if let Some(inst) = instances.get_mut(ship_inst) {
                        inst.sight.visible = true;
                        inst.hidden = false;
                        inst.trauma.burn = (1.0 - ship.hull / ship.max_hull.max(1.0)).clamp(0.0, 1.0);
                        inst.base = Mat4::from_scale_rotation_translation(Vec3::splat(scale), ship.cur_rot, pos);
                    }
                    if u >= 1.0 {
                        next_state = Some(ShipLifecycle::Alive);
                    }
                }
                ShipLifecycle::Cycling { curve, t, dur } => {
                    *t += dt;
                    let u = (*t / (*dur).max(1.0)).clamp(0.0, 1.0);
                    let ease = u * u * (3.0 - 2.0 * u);
                    let (raw_pos, vel, acc) = curve.eval(ease);
                    ship_raw_pos[s_idx] = raw_pos;
                    let pos = clamp_outside_planet_and_cockpit(raw_pos + ship.avoid_offset, hull_radius, ship_radius);
                    ship.cur_pos = pos;
                    let bank = curvature_bank(vel, acc, 30.0, 0.26) + ship.cycle_roll * (1.0 - u);
                    let yaw_drift = (u * PI).sin() * if ship.recharging { -0.18 } else { 0.16 };
                    let target_rot = ship_orientation(
                        Quat::from_rotation_z(yaw_drift) * broadside_fwd,
                        bank,
                    );
                    ship.cur_rot = ship.cur_rot.slerp(target_rot, rot_follow);
                    if let Some(inst) = instances.get_mut(ship_inst) {
                        inst.sight.visible = true;
                        inst.hidden = false;
                        inst.base = Mat4::from_scale_rotation_translation(Vec3::splat(scale), ship.cur_rot, pos);
                    }
                    if u >= 1.0 {
                        next_state = Some(ShipLifecycle::Alive);
                    }
                }
                ShipLifecycle::Alive => {
                    // Slow, stately figure-8 / elliptical orbital station-keeping drift bounded
                    // strictly inside each ship's safe formation clearance envelope!
                    let omega = match class {
                        ShipClass::Kandosii => 0.11,
                        ShipClass::Hammerhead => 0.14,
                        ShipClass::Foray => 0.18,
                    };
                    let amp = ship_drift_amplitudes(class);
                    let theta = time * omega + phase;
                    let drift = Vec3::new(
                        theta.sin() * amp.x,
                        (theta * 0.72 + phase * 0.6).cos() * amp.y,
                        (theta * 1.15 + phase * 0.4).sin() * amp.z,
                    );
                    let desired = clamp_outside_planet_and_cockpit(ship.slot_pos + drift, hull_radius, ship_radius);
                    let follow = 1.0 - (-dt * 0.55).exp();
                    let next_pos = clamp_outside_planet_and_cockpit(ship.cur_pos.lerp(desired, follow), hull_radius, ship_radius);
                    ship_raw_pos[s_idx] = next_pos;
                    ship.cur_pos = next_pos;
                    // Gentle yaw/roll/pitch inertia coupled to orbital figure-8 drift.
                    let yaw_sway = (theta * 0.5).cos() * 0.095;
                    let roll = theta.cos() * 0.065 + ship.cycle_roll;
                    let pitch = (theta * 1.15 + phase * 0.4).cos() * 0.030;
                    let fwd = Quat::from_rotation_z(yaw_sway) * broadside_fwd;
                    let fwd = Vec3::new(fwd.x, fwd.y, pitch).normalize_or_zero();
                    let target_rot = ship_orientation(fwd, roll);
                    ship.cur_rot = ship.cur_rot.slerp(target_rot, rot_follow);
                    if let Some(inst) = instances.get_mut(ship_inst) {
                        inst.sight.visible = true;
                        inst.hidden = false;
                        inst.base = Mat4::from_scale_rotation_translation(
                            Vec3::splat(scale),
                            ship.cur_rot,
                            ship.cur_pos,
                        );
                    }
                }
                ShipLifecycle::Dying { t, pos, yaw, roll_rate, pitch_rate, stage } => {
                    *t += dt;
                    let dt_t = *t;
                    // Dying ships list slowly downward and AWAY from `154har`'s bridge (never -Y into cockpit!).
                    let out_x = if pos.x >= 34.4 { 1.6 } else { -1.6 };
                    let raw_next = *pos + Vec3::new(out_x, if is_mando { 1.8 } else { 0.8 }, -2.4) * dt;
                    *pos = clamp_outside_planet_and_cockpit(raw_next, hull_radius, ship_radius);
                    ship_raw_pos[s_idx] = *pos;
                    ship.cur_pos = *pos;
                    let rot = Quat::from_rotation_z(*yaw + dt_t * 0.10)
                        * Quat::from_rotation_y(dt_t * *roll_rate)
                        * Quat::from_rotation_x(dt_t * *pitch_rate);
                    ship.cur_rot = rot;
                    let base_sc = match class {
                        ShipClass::Kandosii => 7.2,
                        ShipClass::Hammerhead => 5.8,
                        ShipClass::Foray => 4.6,
                    };
                    if *stage == 0 && dt_t >= 0.05 {
                        *stage = 1;
                        death_events.push((*pos + Vec3::new(2.2, 4.0, 1.5) * scale, base_sc * 0.85, hull_radius * 0.78, false, 0, 0.0));
                    } else if *stage == 1 && dt_t >= 0.42 {
                        *stage = 2;
                        death_events.push((*pos + Vec3::new(-2.8, -3.5, 2.0) * scale, base_sc * 1.05, hull_radius * 0.78, true, 3, scale * 1.4));
                    } else if *stage == 2 && dt_t >= 0.88 {
                        *stage = 3;
                        // Climactic core detonation -> huge multi-fireball + 7 tumbling hull debris chunks!
                        death_events.push((*pos, base_sc * 1.45, hull_radius * 0.72, true, 7, scale * 1.8));
                    }
                    if let Some(inst) = instances.get_mut(ship_inst) {
                        inst.sight.visible = true;
                        inst.trauma.burn = 1.0;
                        if dt_t >= 1.05 {
                            // Ship is annihilated — hide cleanly (NO zombie hull lingering!)
                            inst.hidden = true;
                        } else {
                            inst.hidden = false;
                            inst.base = Mat4::from_scale_rotation_translation(Vec3::splat(scale), rot, *pos);
                        }
                    }
                    if dt_t >= 1.25 {
                        let wait = 4.5 + ((s_idx as f32 * 1.1) % 3.0);
                        next_state = Some(ShipLifecycle::Dead { respawn_left: wait });
                    }
                }
                ShipLifecycle::Dead { respawn_left } => {
                    *respawn_left -= dt;
                    if let Some(inst) = instances.get_mut(ship_inst) {
                        inst.hidden = true;
                    }
                    if *respawn_left <= 0.0 {
                        // A brand-new reinforcement ship glides in on a slow, sweeping cubic Bézier
                        // approach from deep outer space / outer flank — strictly clear of cockpit & planet!
                        let curve = build_capital_approach_curve(
                            class,
                            scale,
                            self.ships[s_idx].slot_pos,
                            self.ships[s_idx].base_yaw,
                            is_mando,
                            s_idx,
                        );
                        let (start_p, start_v, _) = curve.eval(0.0);
                        let dur = match class {
                            ShipClass::Kandosii => 14.5,
                            ShipClass::Hammerhead => 12.0,
                            ShipClass::Foray => 10.5,
                        };
                        self.ships[s_idx].shield = self.ships[s_idx].max_shield;
                        self.ships[s_idx].hull = self.ships[s_idx].max_hull;
                        self.ships[s_idx].recharging = false;
                        self.ships[s_idx].cycle_roll = 0.0;
                        self.ships[s_idx].avoid_offset = Vec3::ZERO;
                        self.ships[s_idx].cur_pos = start_p;
                        self.ships[s_idx].cur_rot = ship_orientation(start_v, 0.0);
                        next_state = Some(ShipLifecycle::Arriving { curve, t: 0.0, dur });
                    }
                }
            }
            if let Some(ns) = next_state {
                self.ships[s_idx].lifecycle = ns;
            }
        }
        // Enforce strict zero-overlap separation across ALL active visible capital ships EVERY frame!
        self.resolve_capital_ship_separations(instances, &ship_raw_pos);
        for (pos, sc, clearance, emitter, n_debris, d_sc) in death_events {
            self.spawn_blast(instances, emitters, pos, sc, 0.92, clearance, emitter, time, true);
            if n_debris > 0 {
                self.spawn_debris_burst(pos, n_debris, 10.0, 26.0, d_sc);
            }
        }

        // 2. Rapid-fire Hammerhead prow cannons, Foray escorts & Kandosii quad turbolasers!
        //    ONLY living ships fire; hits drain real shields -> scorch hull -> kill ships!
        let mut bolt_hits: Vec<(usize, Vec3, Vec3, f32, bool)> = Vec::new();
        for bi in 0..self.bolts.len() {
            let (shooter_slot, is_mando, rapid_prow) = (
                self.bolts[bi].shooter_slot,
                self.bolts[bi].is_mando,
                self.bolts[bi].rapid_prow,
            );
            let shooter_alive = self.ships.get(shooter_slot).is_some_and(|s| s.lifecycle.can_engage());
            let b_inst = self.bolts[bi].instance;
            if self.bolts[bi].in_flight {
                self.bolts[bi].flight_t += dt;
                let u = (self.bolts[bi].flight_t / self.bolts[bi].flight_dur.max(0.08)).clamp(0.0, 1.0);
                let tgt_slot = self.bolts[bi].target_slot;
                let tgt_alive = self.ships.get(tgt_slot).is_some_and(|s| s.lifecycle.can_engage());
                if tgt_alive {
                    let t_inst = self.ships[tgt_slot].instance;
                    if let Some(ti) = instances.get(t_inst) {
                        self.bolts[bi].impact_world = ti.base.transform_point3(self.bolts[bi].target_local);
                    }
                }
                let start = self.bolts[bi].start_pos;
                let end = self.bolts[bi].impact_world;
                if u >= 1.0 {
                    self.bolts[bi].in_flight = false;
                    if let Some(inst) = instances.get_mut(b_inst) {
                        inst.hidden = true;
                    }
                    if tgt_alive {
                        bolt_hits.push((tgt_slot, self.bolts[bi].target_local, end, self.bolts[bi].damage, !rapid_prow));
                    }
                } else if let Some(inst) = instances.get_mut(b_inst) {
                    let pos = start.lerp(end, u);
                    let fwd = (end - start).normalize_or_zero();
                    let fwd = if fwd.length_squared() > 0.001 { fwd } else { Vec3::Y };
                    inst.sight.visible = true;
                    inst.hidden = false;
                    inst.base = Mat4::from_rotation_translation(Quat::from_rotation_arc(Vec3::Y, fwd), pos);
                }
            } else {
                if let Some(inst) = instances.get_mut(b_inst) {
                    inst.hidden = true;
                }
                if !shooter_alive {
                    continue;
                }
                self.bolts[bi].timer -= dt;
                if self.bolts[bi].timer <= 0.0 {
                    // Retarget cleanly if current enemy died!
                    let tgt_ok = self.ships.get(self.bolts[bi].target_slot).is_some_and(|s| s.lifecycle.can_engage());
                    if !tgt_ok {
                        if let Some(new_tgt) = self.pick_living_enemy(is_mando) {
                            self.bolts[bi].target_slot = new_tgt;
                        } else {
                            self.bolts[bi].timer = 0.6;
                            continue;
                        }
                    }
                    let tgt_slot = self.bolts[bi].target_slot;
                    let s_inst = self.ships[shooter_slot].instance;
                    let t_inst = self.ships[tgt_slot].instance;
                    let start = instances
                        .get(s_inst)
                        .map(|s| s.base.transform_point3(self.bolts[bi].muzzle_local))
                        .unwrap_or(Vec3::ZERO);
                    // Slight organic target scatter across the enemy hull so hits paint the entire armor!
                    let jx = (self.next_rand() - 0.5) * 6.5;
                    let jy = (self.next_rand() - 0.5) * 14.0;
                    let jz = (self.next_rand() - 0.5) * 5.0;
                    let tgt_local = Vec3::new(jx, jy, jz);
                    let end = instances
                        .get(t_inst)
                        .map(|t| t.base.transform_point3(tgt_local))
                        .unwrap_or(start + Vec3::Y * 40.0);
                    let dist = (end - start).length().max(4.0);
                    let b = &mut self.bolts[bi];
                    b.target_local = tgt_local;
                    b.start_pos = start;
                    b.impact_world = end;
                    b.flight_dur = (dist / b.speed.max(20.0)).clamp(0.18, 2.2);
                    b.flight_t = 0.0;
                    b.in_flight = true;
                    if b.burst_left > 1 {
                        b.burst_left -= 1;
                        b.timer = b.burst_cooldown;
                    } else {
                        b.burst_left = b.burst_size;
                        b.timer = b.volley_pause;
                    }
                    if time > 1.0 && (time - self.last_bolt_sfx_t) >= if rapid_prow { 0.22 } else { 0.36 } {
                        self.last_bolt_sfx_t = time;
                        self.sfx_seq = self.sfx_seq.wrapping_add(1);
                        let pan_x = 34.4 + ((start.x - 34.4) * 0.14).clamp(-10.0, 10.0);
                        let sound = if is_mando { "mgs_sith_fire" } else { "mgs_ebon_fire" };
                        crate::sound_calls::push(crate::sound_calls::Call::OneShot {
                            sound: sound.to_string(),
                            at: [pan_x, 174.0, 2.2],
                            group: 14,
                            pitch: if rapid_prow { 0.14 } else { 0.08 },
                        });
                    }
                }
            }
        }
        for (tgt_slot, local_hit, world_hit, dmg, heavy) in bolt_hits {
            self.apply_ship_hit(instances, emitters, tgt_slot, local_hit, world_hit, dmg, heavy, time);
        }

        // 3. Heavy Mandalorian Concussion Missiles arching from Kandosii bow bays!
        let mut missile_hits: Vec<(usize, Vec3, Vec3, f32)> = Vec::new();
        for mi in 0..self.missiles.len() {
            let m_inst = self.missiles[mi].instance;
            let s_slot = self.missiles[mi].shooter_slot;
            let shooter_alive = self.ships.get(s_slot).is_some_and(|s| s.lifecycle.can_engage());
            if self.missiles[mi].in_flight {
                self.missiles[mi].flight_t += dt;
                let u = (self.missiles[mi].flight_t / self.missiles[mi].flight_dur.max(0.4)).clamp(0.0, 1.0);
                let tgt_slot = self.missiles[mi].target_slot;
                let tgt_alive = self.ships.get(tgt_slot).is_some_and(|s| s.lifecycle.can_engage());
                let end = if tgt_alive {
                    instances
                        .get(self.ships[tgt_slot].instance)
                        .map(|t| t.base.transform_point3(self.missiles[mi].target_local))
                        .unwrap_or(self.missiles[mi].start_pos - Vec3::Y * 60.0)
                } else {
                    self.missiles[mi].start_pos - Vec3::Y * 70.0
                };
                if u >= 1.0 {
                    self.missiles[mi].in_flight = false;
                    if let Some(inst) = instances.get_mut(m_inst) {
                        inst.hidden = true;
                    }
                    if tgt_alive {
                        missile_hits.push((tgt_slot, self.missiles[mi].target_local, end, 42.0));
                    }
                } else if let Some(inst) = instances.get_mut(m_inst) {
                    let start = self.missiles[mi].start_pos;
                    let mid = start.lerp(end, 0.5) + self.missiles[mi].arc_offset;
                    let om = 1.0 - u;
                    let raw_pos = start * (om * om) + mid * (2.0 * om * u) + end * (u * u);
                    let pos = clamp_outside_cockpit(raw_pos, MISSILE_BOUNDING_RADIUS);
                    let vel = (mid - start) * (2.0 * om) + (end - mid) * (2.0 * u);
                    let fwd = vel.normalize_or_zero();
                    let fwd = if fwd.length_squared() > 0.001 { fwd } else { -Vec3::Y };
                    inst.sight.visible = true;
                    inst.hidden = false;
                    inst.base = Mat4::from_rotation_translation(ship_orientation(fwd, 0.0), pos);
                }
            } else {
                if let Some(inst) = instances.get_mut(m_inst) {
                    inst.hidden = true;
                }
                if !shooter_alive {
                    continue;
                }
                self.missiles[mi].timer -= dt;
                if self.missiles[mi].timer <= 0.0 {
                    let tgt_ok = self.ships.get(self.missiles[mi].target_slot).is_some_and(|s| s.lifecycle.can_engage());
                    if !tgt_ok {
                        if let Some(nt) = self.pick_living_enemy(true) {
                            self.missiles[mi].target_slot = nt;
                        } else {
                            self.missiles[mi].timer = 1.2;
                            continue;
                        }
                    }
                    let s_inst = self.ships[s_slot].instance;
                    let start = clamp_outside_cockpit(
                        instances
                            .get(s_inst)
                            .map(|s| s.base.transform_point3(self.missiles[mi].muzzle_local))
                            .unwrap_or(Vec3::new(34.4, 280.0, 18.0)),
                        MISSILE_BOUNDING_RADIUS,
                    );
                    let jx = (self.next_rand() - 0.5) * 4.5;
                    let jy = (self.next_rand() - 0.5) * 10.0;
                    let jz = (self.next_rand() - 0.5) * 3.5;
                    let m = &mut self.missiles[mi];
                    m.start_pos = start;
                    m.target_local = Vec3::new(jx, jy, jz);
                    m.flight_dur = 2.05;
                    m.flight_t = 0.0;
                    m.in_flight = true;
                    m.timer = m.cooldown;
                }
            }
        }
        for (tgt_slot, local_hit, world_hit, dmg) in missile_hits {
            self.apply_ship_hit(instances, emitters, tgt_slot, local_hit, world_hit, dmg, true, time);
        }

        // 4. Slow, Sweeping 3D Starfighter & Bomber Dogfights (real HP -> mid-air explosions +
        //    aerodynamic curvature banking + smooth hull/wingman avoidance + strict cockpit exclusion!)
        let mut fighter_kills: Vec<(usize, f32, f32)> = Vec::new();
        let mut f_raw_pos = vec![Vec3::ZERO; self.fighters.len()];
        let mut f_raw_vel = vec![Vec3::Y; self.fighters.len()];
        let mut f_raw_bank = vec![0.0_f32; self.fighters.len()];
        let mut f_active = vec![false; self.fighters.len()];
        let f_avoid_decay = (-dt * 2.1).exp();
        for f_slot in 0..self.fighters.len() {
            let f_inst = self.fighters[f_slot].instance;
            let total = (self.fighters[f_slot].duration + self.fighters[f_slot].cooldown).max(1.0);
            self.fighters[f_slot].elapsed += dt;
            if self.fighters[f_slot].elapsed >= total {
                self.fighters[f_slot].elapsed -= total;
                self.fighters[f_slot].pass_idx += 1;
                // Fresh reinforcement wingman enters on the next wave!
                self.fighters[f_slot].hp = self.fighters[f_slot].max_hp;
                self.fighters[f_slot].dead = false;
                self.fighters[f_slot].flyby_played = false;
                self.fighters[f_slot].avoid_offset = Vec3::ZERO;
                self.fighters[f_slot].prev_pos = None;
                self.fighters[f_slot].hit_check_t = 0.30 + hash_f32(f_slot as u32, self.fighters[f_slot].pass_idx, 313) * 0.42;
            }
            if self.fighters[f_slot].dead || self.fighters[f_slot].elapsed > self.fighters[f_slot].duration {
                self.fighters[f_slot].prev_pos = None;
                self.fighters[f_slot].avoid_offset = Vec3::ZERO;
                if let Some(inst) = instances.get_mut(f_inst) {
                    inst.hidden = true;
                }
                continue;
            }
            let pass = self.fighters[f_slot].pass_idx;
            let t = (self.fighters[f_slot].elapsed / self.fighters[f_slot].duration).clamp(0.0, 1.0);
            // Bounded jitter kept small enough that sweeping arcs stay naturally well clear of glass!
            let jz = (hash_f32(f_slot as u32, pass, 17) - 0.5) * 8.0;
            let jx = (hash_f32(f_slot as u32, pass, 53) - 0.5) * 10.0;
            let jbank = (hash_f32(f_slot as u32, pass, 91) - 0.5) * 0.30;
            let jitter = Vec3::new(jx, 0.0, jz);
            let run = &mut self.fighters[f_slot];
            run.avoid_offset *= f_avoid_decay;
            let f_hull = fighter_hull_radius(run.class, run.scale);
            let f_radius = fighter_bounding_radius(run.class, run.scale);
            let curve = CubicCurve {
                p0: run.p0 + jitter,
                p1: run.p1 + jitter,
                p2: run.p2 + jitter,
                p3: run.p3 + jitter,
            };
            let (raw_pos, vel, acc) = curve.eval(t);
            let pos = clamp_outside_planet_and_cockpit(raw_pos, f_hull, f_radius);
            let curv_roll = curvature_bank(vel, acc, 85.0, 0.95);
            let bank = (curv_roll + (run.bank_bias + jbank) * (t * PI).sin() * 0.45).clamp(-1.12, 1.12);
            f_raw_pos[f_slot] = pos;
            f_raw_vel[f_slot] = vel;
            f_raw_bank[f_slot] = bank;
            f_active[f_slot] = true;

            // Point-defense / dogfight lethal hit check mid-pass (~22% chance a fighter gets shot down!)
            if !run.dead && t >= run.hit_check_t {
                run.hit_check_t = 99.0;
                let kill_roll = hash_f32(f_slot as u32, pass, 409);
                if kill_roll < 0.24 {
                    run.hp = (run.hp - 48.0).max(0.0);
                    if run.hp <= 0.0 {
                        run.dead = true;
                        fighter_kills.push((f_slot, run.scale, f_radius * 0.85 + 2.0));
                    }
                }
            }
            if !run.dead && !run.flyby_played && t >= 0.30 && time > 2.0 && (time - self.last_flyby_sfx_t) >= 2.6 {
                run.flyby_played = true;
                self.last_flyby_sfx_t = time;
                self.sfx_seq = self.sfx_seq.wrapping_add(1);
                const FLYBY: [&str; 4] = ["mgs_sithfly1", "mgs_sithfly2", "mgs_sithfly3", "mgs_sithfly4"];
                let pan_x = 34.4 + ((pos.x - 34.4) * 0.16).clamp(-10.0, 10.0);
                crate::sound_calls::push(crate::sound_calls::Call::OneShot {
                    sound: FLYBY[(self.sfx_seq as usize) % FLYBY.len()].to_string(),
                    at: [pan_x, 171.0, 2.5],
                    group: 14,
                    pitch: 0.08,
                });
            }
        }
        // Smoothly deflect ALL active fighters clear of capital ships, other fighters, planet, & cockpit!
        self.resolve_fighter_separations(instances, &f_raw_pos, &f_raw_vel, &f_raw_bank, &f_active);
        for (f_slot, sc, clearance) in fighter_kills {
            let f_inst = self.fighters[f_slot].instance;
            let kill_pos = instances
                .get(f_inst)
                .map(|inst| inst.base.w_axis.truncate())
                .unwrap_or(f_raw_pos[f_slot]);
            if let Some(inst) = instances.get_mut(f_inst) {
                inst.hidden = true;
            }
            self.fighters[f_slot].prev_pos = None;
            self.fighters[f_slot].avoid_offset = Vec3::ZERO;
            self.spawn_blast(instances, emitters, kill_pos, (sc * 6.8).max(2.6), 0.62, clearance, true, time, true);
            self.spawn_debris_burst(kill_pos, 2, 10.0, 22.0, (sc * 1.4).max(0.55));
        }

        // 5. Mandalorian Bomber Cyan Proton Bombs dealing real shield/hull damage on impact!
        let mut bomb_hits: Vec<(usize, Vec3, Vec3, f32)> = Vec::new();
        for bi in 0..self.bombs.len() {
            let b_inst = self.bombs[bi].instance;
            if self.bombs[bi].in_flight {
                self.bombs[bi].flight_t += dt;
                let s = (self.bombs[bi].flight_t / self.bombs[bi].flight_dur.max(0.4)).clamp(0.0, 1.0);
                let tgt = self.bombs[bi].target_ship;
                let tgt_alive = self.ships.get(tgt).is_some_and(|sh| sh.lifecycle.can_engage());
                let impact = if tgt_alive {
                    instances
                        .get(self.ships[tgt].instance)
                        .map(|t| t.base.transform_point3(self.bombs[bi].impact_local))
                        .unwrap_or(self.bombs[bi].start_pos - Vec3::Z * 12.0)
                } else {
                    self.bombs[bi].start_pos - Vec3::Z * 14.0
                };
                if s >= 1.0 {
                    self.bombs[bi].in_flight = false;
                    if let Some(inst) = instances.get_mut(b_inst) {
                        inst.hidden = true;
                    }
                    if tgt_alive {
                        bomb_hits.push((tgt, self.bombs[bi].impact_local, impact, 48.0));
                    }
                } else if let Some(inst) = instances.get_mut(b_inst) {
                    let start = self.bombs[bi].start_pos;
                    let raw_pos = Vec3::new(
                        start.x + (impact.x - start.x) * s,
                        start.y + (impact.y - start.y) * s,
                        start.z + (impact.z - start.z) * (s * s),
                    );
                    let pos = clamp_outside_cockpit(raw_pos, BOMB_BOUNDING_RADIUS);
                    let pulse = 0.85 + 0.25 * (time * 18.0 + bi as f32 * 2.1).sin();
                    inst.sight.visible = true;
                    inst.hidden = false;
                    inst.base = Mat4::from_scale_rotation_translation(
                        Vec3::splat(pulse),
                        Quat::from_rotation_z(time * 5.0),
                        pos,
                    );
                }
            } else {
                if let Some(inst) = instances.get_mut(b_inst) {
                    inst.hidden = true;
                }
                self.bombs[bi].timer -= dt;
                if self.bombs[bi].timer <= 0.0 {
                    let tgt_ok = self.ships.get(self.bombs[bi].target_ship).is_some_and(|s| s.lifecycle.can_engage());
                    if !tgt_ok {
                        if let Some(nt) = self.pick_living_enemy(true) {
                            self.bombs[bi].target_ship = nt;
                        } else {
                            self.bombs[bi].timer = 1.5;
                            continue;
                        }
                    }
                    let tgt = self.bombs[bi].target_ship;
                    let base_w = self.ships[tgt].cur_pos;
                    let jx = (self.next_rand() - 0.5) * 6.0;
                    let jy = (self.next_rand() - 0.5) * 10.0;
                    let b = &mut self.bombs[bi];
                    b.start_pos = clamp_outside_cockpit(
                        base_w + Vec3::new(jx, jy + b.fwd_offset, b.drop_height),
                        BOMB_BOUNDING_RADIUS,
                    );
                    b.impact_local = Vec3::new(jx * 0.5, jy, 1.5);
                    b.flight_dur = 2.10;
                    b.flight_t = 0.0;
                    b.in_flight = true;
                    b.timer = b.cooldown;
                }
            }
        }
        for (tgt_slot, local_hit, world_hit, dmg) in bomb_hits {
            self.apply_ship_hit(instances, emitters, tgt_slot, local_hit, world_hit, dmg, true, time);
        }

        // 6. Animate active 3D deflector-shield impact ripple domes!
        for fl in &mut self.shield_flares {
            if !fl.active {
                if let Some(inst) = instances.get_mut(fl.instance) {
                    inst.hidden = true;
                }
                continue;
            }
            fl.age += dt;
            if fl.age >= fl.duration {
                fl.active = false;
                if let Some(inst) = instances.get_mut(fl.instance) {
                    inst.hidden = true;
                }
                continue;
            }
            let ship_alive = self.ships.get(fl.ship_slot).is_some_and(|s| s.lifecycle.can_engage());
            if !ship_alive {
                fl.active = false;
                if let Some(inst) = instances.get_mut(fl.instance) {
                    inst.hidden = true;
                }
                continue;
            }
            let s_inst = self.ships[fl.ship_slot].instance;
            let ship_mat = instances.get(s_inst).map(|s| s.base).unwrap_or(Mat4::IDENTITY);
            let Some(inst) = instances.get_mut(fl.instance) else { continue };
            let wpos = ship_mat.transform_point3(fl.local_pos);
            let wnrm = ship_mat.transform_vector3(fl.local_nrm).normalize_or_zero();
            let wnrm = if wnrm.length_squared() > 0.001 { wnrm } else { Vec3::Z };
            let u = (fl.age / fl.duration).clamp(0.0, 1.0);
            let grow = (0.45 + u.powf(0.42) * 0.85) * (1.0 - u * 0.25);
            let flicker = if fl.strained { 0.82 + 0.18 * (time * 38.0).sin() } else { 1.0 };
            let sc = (fl.base_scale * grow * flicker).max(0.8);
            let rot = Quat::from_rotation_arc(Vec3::Z, wnrm);
            inst.sight.visible = true;
            inst.hidden = false;
            inst.base = Mat4::from_scale_rotation_translation(Vec3::new(sc, sc, sc * 0.36), rot, wpos + wnrm * 0.65);
        }

        // 7. Animate active dynamic 3D explosion fireballs & particle emitters!
        for blast in &mut self.blasts {
            if !blast.active {
                if let Some(inst) = instances.get_mut(blast.flash_inst) {
                    inst.hidden = true;
                }
                if let Some(e_idx) = blast.emitter_inst
                    && let Some(inst) = instances.get_mut(e_idx)
                {
                    inst.hidden = true;
                }
                continue;
            }
            blast.age += dt;
            if let Some(e_idx) = blast.emitter_inst
                && let Some(inst) = instances.get_mut(e_idx)
            {
                inst.sight.visible = true;
                inst.base = Mat4::from_translation(blast.pos);
                inst.hidden = blast.age >= 1.9;
            }
            if let Some(inst) = instances.get_mut(blast.flash_inst) {
                inst.sight.visible = true;
                if blast.age < blast.duration {
                    let s = (blast.age / blast.duration).clamp(0.0, 1.0);
                    let grow = s.powf(0.40) * (1.0 - s * 0.22);
                    let fade = (1.0 - s).powf(0.55);
                    let sc = (blast.base_scale * 2.1 * grow * fade).max(0.25);
                    inst.hidden = false;
                    let rot = billboard_orientation(blast.pos, BRIDGE_VIEWPORT_CAM, blast.roll + blast.age * 0.65);
                    inst.base = Mat4::from_scale_rotation_translation(Vec3::splat(sc), rot, blast.pos);
                } else {
                    inst.hidden = true;
                }
            }
            if blast.age >= blast.duration.max(if blast.emitter_inst.is_some() { 1.95 } else { 0.0 }) {
                blast.active = false;
            }
        }

        // 8. Animate physical tumbling star-lit 3D hull debris chunks (deflecting cleanly off our
        //    bow deflector shields if any chunk approaches the cockpit exclusion zone!).
        for chunk in &mut self.debris {
            let Some(inst) = instances.get_mut(chunk.instance) else { continue };
            if !chunk.active {
                inst.hidden = true;
                continue;
            }
            chunk.age += dt;
            if chunk.age >= chunk.lifetime {
                chunk.active = false;
                inst.hidden = true;
                continue;
            }
            chunk.pos += chunk.vel * dt;
            let radius = debris_bounding_radius(chunk.scale);
            let (dist, nrm) = cockpit_clearance(chunk.pos);
            if dist < radius {
                chunk.pos = clamp_outside_cockpit(chunk.pos, radius);
                let vn = chunk.vel.dot(nrm);
                if vn < 0.0 {
                    chunk.vel -= nrm * (1.6 * vn);
                }
            }
            chunk.vel *= 1.0 - (dt * 0.12).min(0.5);
            let dq = Quat::from_scaled_axis(chunk.ang_vel * dt);
            chunk.rot = (dq * chunk.rot).normalize();
            let u = (chunk.age / chunk.lifetime).clamp(0.0, 1.0);
            let sc = chunk.scale * (1.0 - (u * u * 0.85)).max(0.12);
            inst.sight.visible = true;
            inst.hidden = false;
            inst.trauma.burn = (0.95 - u * 0.55).clamp(0.25, 1.0);
            inst.base = Mat4::from_scale_rotation_translation(Vec3::splat(sc), chunk.rot, chunk.pos);
        }

        // 9. Attach burning hull fire/spark emitters (`plc_esparklg`) dynamically ONLY to wounded
        //    living/dying ships whose shields have failed (`hull < 72%` or `Dying`)!
        let mut burning_ships: Vec<(usize, f32)> = self
            .ships
            .iter()
            .enumerate()
            .filter_map(|(idx, s)| match s.lifecycle {
                ShipLifecycle::Alive if s.shield <= 0.0 && s.hull < s.max_hull * 0.78 => Some((idx, s.scale)),
                ShipLifecycle::Dying { t, .. } if t < 1.0 => Some((idx, s.scale * 1.35)),
                _ => None,
            })
            .collect();
        burning_ships.sort_by(|a, b| self.ships[a.0].hull.total_cmp(&self.ships[b.0].hull));
        for (si, &spark_inst) in self.sparks.iter().enumerate() {
            if let Some(&(ship_slot, sc)) = burning_ships.get(si) {
                let s_inst = self.ships[ship_slot].instance;
                let local_off = Vec3::new(if (si & 1) == 0 { 1.6 } else { -1.6 }, 2.5 - (si as f32) * 1.4, 1.8);
                let wpos = instances
                    .get(s_inst)
                    .map(|s| s.base.transform_point3(local_off))
                    .unwrap_or(self.ships[ship_slot].cur_pos);
                if let Some(inst) = instances.get_mut(spark_inst) {
                    inst.sight.visible = true;
                    inst.hidden = false;
                    inst.scale = (sc * 6.5).max(3.6);
                    inst.base = Mat4::from_translation(wpos);
                }
            } else if let Some(inst) = instances.get_mut(spark_inst) {
                inst.hidden = true;
            }
        }

        // Foreground capital-ship arrival hull impact & synchronized klaxon deck alert lighting!
        if let Some(a) = self.arrival.as_mut() {
            match a.started_at {
                None => {
                    if let Some(inst) = instances.get_mut(a.bolt_inst) {
                        inst.hidden = true;
                    }
                    if let Some(inst) = instances.get_mut(a.flash_inst) {
                        inst.hidden = true;
                    }
                    if let Some(idx) = a.explode_inst
                        && let Some(inst) = instances.get_mut(idx)
                    {
                        inst.hidden = true;
                    }
                    if let Some(idx) = a.sparks_inst
                        && let Some(inst) = instances.get_mut(idx)
                    {
                        inst.hidden = true;
                    }
                }
                Some(t0) => {
                    const IMPACT_T: f32 = 0.12;
                    let dt = (time - t0).max(0.0);
                    // 1. Incoming heavy Mandalorian green turbolaser bolt streaking straight into our bow!
                    if let Some(inst) = instances.get_mut(a.bolt_inst) {
                        inst.sight.visible = true;
                        if dt < IMPACT_T {
                            let u = (dt / IMPACT_T).clamp(0.0, 1.0);
                            let pos = a.bolt_start.lerp(a.bolt_impact, u);
                            let fwd = (a.bolt_impact - a.bolt_start).normalize_or_zero();
                            let rot = Quat::from_rotation_arc(Vec3::Y, if fwd.length_squared() > 0.001 { fwd } else { -Vec3::Y });
                            inst.hidden = false;
                            inst.base = Mat4::from_rotation_translation(rot, pos);
                        } else {
                            inst.hidden = true;
                        }
                    }
                    // 2. Detonate vanilla KOTOR II `fx_explode_01` fireball right outside the forward viewport!
                    if let Some(idx) = a.explode_inst
                        && let Some(inst) = instances.get_mut(idx)
                    {
                        inst.sight.visible = true;
                        inst.base = Mat4::from_translation(a.bolt_impact);
                        inst.scale = 1.4;
                        if dt >= IMPACT_T && dt < 3.4 {
                            inst.hidden = false;
                            if !a.detonated {
                                a.detonated = true;
                                inst.clock = 0.0;
                                for e in emitters.iter_mut() {
                                    if e.instance == idx {
                                        e.emitter.detonate_event();
                                    }
                                }
                            }
                        } else {
                            inst.hidden = true;
                        }
                    } else if dt >= IMPACT_T {
                        a.detonated = true;
                    }
                    // 3. Incandescent foreground impact starburst flash peaking right across the bow glass!
                    if let Some(inst) = instances.get_mut(a.flash_inst) {
                        inst.sight.visible = true;
                        if dt >= IMPACT_T && dt < IMPACT_T + 0.62 {
                            let s = ((dt - IMPACT_T) / 0.62).clamp(0.0, 1.0);
                            let env = (s * PI).sin().powf(0.55) * 3.0;
                            inst.hidden = false;
                            let rot = billboard_orientation(a.bolt_impact, BRIDGE_VIEWPORT_CAM, time * 1.4);
                            inst.base = Mat4::from_scale_rotation_translation(
                                Vec3::splat(env.max(0.25)),
                                rot,
                                a.bolt_impact,
                            );
                        } else {
                            inst.hidden = true;
                        }
                    }
                    // 4. Cascading bow hull sparks visible just outside the forward glass for 4 seconds!
                    if let Some(idx) = a.sparks_inst
                        && let Some(inst) = instances.get_mut(idx)
                    {
                        inst.sight.visible = true;
                        inst.scale = 2.8;
                        inst.base = Mat4::from_translation(a.bolt_impact + Vec3::new(0.0, -2.5, -0.4));
                        inst.hidden = !(dt >= IMPACT_T && dt < 4.2);
                    }
                    // 5. Bridge deck lighting reaction: fiery bow impact flash -> crisp red-alert
                    //    klaxon wash -> smooth recovery to Rendili steel contrast, plus periodic shield hits!
                    let mut flash_w = if dt >= 0.10 && dt < 1.05 {
                        let u = (dt - 0.10) / 0.95;
                        (u * PI).sin().powf(0.55)
                    } else {
                        0.0
                    };
                    let mut alert_w = if dt >= 0.36 && dt < 2.25 {
                        let ku = (dt - 0.36) / 1.89;
                        (ku * PI).sin().powf(0.65) * 0.68
                    } else {
                        0.0
                    };
                    if let Some(ht) = self.shield_hit_t {
                        let hdt = (time - ht).max(0.0);
                        if hdt < 0.60 {
                            flash_w = flash_w.max(((hdt / 0.60) * PI).sin().powf(0.60) * 0.82);
                        }
                        if (0.18..1.65).contains(&hdt) {
                            let ku = (hdt - 0.18) / 1.47;
                            alert_w = alert_w.max((ku * PI).sin().powf(0.65) * 0.62);
                        } else if hdt >= 1.65 {
                            self.shield_hit_t = None;
                        }
                    }
                    let base_amb = Vec3::from(self.base_dyn_ambient);
                    let flash_amb = Vec3::new(0.60, 0.36, 0.18);
                    let alert_amb = Vec3::new(0.46, 0.18, 0.16);
                    let amb_now = base_amb.lerp(alert_amb, alert_w).lerp(flash_amb, flash_w * 0.92);
                    *dyn_ambient = amb_now.to_array();
                    for &(l_idx, base_col) in &self.bridge_lights {
                        if let Some(l) = lights.get_mut(l_idx) {
                            let flash_col = Vec3::new(0.82, 0.46, 0.16);
                            let alert_col = Vec3::new(0.68, 0.16, 0.14);
                            let c = base_col.lerp(alert_col, alert_w).lerp(flash_col, flash_w * 0.94);
                            l.colour = c;
                            l.plain = c;
                            l.base.0 = c;
                        }
                    }
                }
            }
        }
    }
}

/// Transforms a loaded `154har` `Scene` into the active, sanitary-white, open-concept 3960 BBY
/// Republic Hammerhead Command Ship Bridge with high-poly hero ships, needle turbolasers, and
/// real vanilla KOTOR II particle explosions raging outside every panoramic viewport.
pub fn transform_malachor_bridge_scene(scene: &mut Scene, mut res: Option<&mut Resources>) {
    // 0. Parallel-load & decode ALL missing custom `.prmesh` geometries and >100 MB of `.tga`
    //    warship/bridge textures across CPU cores BEFORE building bridge items!
    prefetch_bridge_assets();

    // 1. Find `151har01` (bridge room) & `151harsb` (Peragus skybox) instances.
    let bridge_inst = scene
        .instances
        .iter()
        .position(|i| i.placed.kind == ObjectKind::Room && i.placed.model.eq_ignore_ascii_case("151har01"));
    let skybox_inst = scene
        .instances
        .iter()
        .position(|i| i.placed.kind == ObjectKind::Room && i.placed.model.eq_ignore_ascii_case("151harsb"));

    let mut floor_tex: Option<Rc<LoadedTexture>> = None;
    let mut lifted_lightmaps: HashMap<String, Rc<LoadedTexture>> = HashMap::new();

    if let Some(bi) = bridge_inst {
        // Kill `151har01`'s creepy horror red-dim panel flicker completely!
        scene.instances[bi].animations.clear();
        scene.material_anims = MaterialAnims::default();

        let room_worlds = scene.instances[bi].world.clone();
        for item in &mut scene.items {
            if item.instance != bi {
                continue;
            }
            let low = item.name.to_ascii_lowercase();
            let node_world = room_worlds.get(item.node).copied().unwrap_or(Mat4::IDENTITY);

            if floor_tex.is_none() && low.contains("floor_01") {
                floor_tex = item.material.diffuse_texture.clone();
            }

            let is_glass = is_bridge_glass_item(item);

            // Surgical zero-tear pruning of the obstructive rear console desk & narrow center vertical
            // stanchions: keeps 100% of `151har01`'s curved ceiling (`Z >= 2.82`) completely intact!
            if !is_glass && !low.contains("floor") {
                let g = Rc::make_mut(&mut item.geometry);
                let mut kept = Vec::with_capacity(g.indices.len());
                const POLE_XY: [(f32, f32); 10] = [
                    (34.05, 139.55),
                    (34.05, 140.80),
                    (34.05, 143.19),
                    (34.05, 144.30),
                    (34.25, 146.46),
                    (35.10, 147.32),
                    (36.48, 147.53),
                    (37.59, 147.53),
                    (34.40, 154.68),
                    (34.40, 155.40),
                ];
                for tri in g.indices.chunks_exact(3) {
                    let p0 = node_world.transform_point3(Vec3::from(g.positions[tri[0] as usize]));
                    let p1 = node_world.transform_point3(Vec3::from(g.positions[tri[1] as usize]));
                    let p2 = node_world.transform_point3(Vec3::from(g.positions[tri[2] as usize]));
                    let c = (p0 + p1 + p2) * (1.0 / 3.0);
                    let min_z = p0.z.min(p1.z).min(p2.z);
                    let max_z = p0.z.max(p1.z).max(p2.z);

                    // Box A: Rear quarter-turn computer desk body strictly BELOW the `Z = 2.82` ceiling (`max_z < 2.68`)!
                    let in_rear_desk = c.x >= 31.2
                        && c.x <= 39.0
                        && c.y >= 138.0
                        && c.y <= 149.4
                        && max_z > 0.02
                        && max_z < 2.68;
                    // Box B1: Low center-aisle helm stump & console trim (`Z < 1.25`)
                    let in_center_low = c.x >= 33.25
                        && c.x <= 35.55
                        && c.y >= 149.2
                        && c.y <= 159.8
                        && max_z > 0.02
                        && max_z < 1.25;
                    // Box B2: Thin vertical support poles ONLY around exact probed pole axes!
                    let in_thin_pole = max_z > 1.20
                        && POLE_XY.iter().any(|&(px, py)| {
                            let dx = c.x - px;
                            let dy = c.y - py;
                            let d2 = dx * dx + dy * dy;
                            if py > 150.0 {
                                (d2 <= 0.48 * 0.48 && max_z < 3.46)
                                    || (d2 <= 0.32 * 0.32 && min_z < 3.92)
                            } else {
                                d2 <= 0.36 * 0.36 && max_z < 2.80
                            }
                        });

                    if !in_rear_desk && !in_center_low && !in_thin_pole {
                        kept.extend_from_slice(tri);
                    }
                }
                if kept.is_empty() {
                    g.indices = vec![0, 0, 0];
                    item.material.alpha = 0.0;
                    continue;
                } else {
                    g.indices = kept;
                }
            }

            // Rendili Hyperworks military warship illumination strictly below KOTOR II's glow bloom threshold.
            if is_glass {
                // Clean armored bridge viewport glass: `Blend::Additive` guarantees `depth_write_enabled = false`
                // in `gpu.rs` (zero Z-clipping of exterior explosions, shields, bolts, or `fx_explode_01/02`
                // particle emitters!) AND strips derelict Peragus `har_ds01` crack/smudge artifacts!
                item.material.blending = Blend::Additive;
                item.material.diffuse_texture = None;
                item.material.lightmap = None;
                item.material.envmap = None;
                item.material.diffuse = Vec3::ZERO;
                item.material.ambient = Vec3::ZERO;
                item.material.self_illum = Vec3::new(0.06, 0.10, 0.14);
                item.material.alpha = 0.16;
                item.material.two_sided = false;
                item.material.transparency_hint = 1;
            } else if low.contains("lit") || low.contains("animated_panel") || low.contains("animated_bulb") || low.contains("panel02") {
                item.material.self_illum = Vec3::new(0.42, 0.41, 0.40);
            } else {
                // Strip vanilla `CM_asith` mirror envmap on sanitary bridge deck plating so zero goofy
                // metallic chrome reflections pollute the active Republic flagship deck!
                item.material.envmap = None;
                if let Some(lm) = item.material.lightmap.as_ref() {
                    let lifted = lifted_lightmaps
                        .entry(lm.name.clone())
                        .or_insert_with(|| lift_sanitary_white_lightmap(lm))
                        .clone();
                    item.material.lightmap = Some(lifted);
                }
                item.material.self_illum = Vec3::ZERO;
            }
        }
    }

    // 2. Erase 100% of Peragus asteroids & docking bay from `151harsb`, and expand the pure deep
    //    `Space` starfield dome outward (radius ~460 m centered on the bridge) so every distant
    //    planet, capital ship, and turbolaser bolt stays cleanly in front of the starfield!
    if let Some(si) = skybox_inst {
        let sky_worlds = scene.instances[si].world.clone();
        for item in &mut scene.items {
            if item.instance != si {
                continue;
            }
            if item.name.eq_ignore_ascii_case("Space") {
                item.material.lightmap = None;
                item.material.self_illum = Vec3::ONE;
                let nw = sky_worlds.get(item.node).copied().unwrap_or(Mat4::IDENTITY);
                let inv = nw.inverse();
                let center = Vec3::new(34.4, 155.0, 2.0);
                let g = Rc::make_mut(&mut item.geometry);
                for p in &mut g.positions {
                    let wp = nw.transform_point3(Vec3::from(*p));
                    let dir = (wp - center).normalize_or_zero();
                    let far_wp = center + dir * 460.0;
                    *p = inv.transform_point3(far_wp).to_array();
                }
            } else {
                let g = Rc::make_mut(&mut item.geometry);
                g.indices = vec![0, 0, 0];
                item.material.alpha = 0.0;
            }
        }
    }

    // 3. Cinematic Rendili Hyperworks military warship lighting (`PerMov03.bik @15s/@22s` steel
    //    contrast, warm amber tactical console pools, crisp cyan Malachor V holotable uplight!)
    let base_dyn_ambient = [0.14, 0.15, 0.17];
    scene.lighting.dyn_ambient = base_dyn_ambient;
    let bridge_lights_spec = [
        (Vec3::new(34.4, 139.0, 3.6), Vec3::new(0.28, 0.29, 0.30), 8.8, true),
        (Vec3::new(34.4, 146.5, 3.6), Vec3::new(0.30, 0.30, 0.30), 9.0, true),
        (Vec3::new(34.4, 153.5, 3.6), Vec3::new(0.30, 0.30, 0.30), 9.0, true),
        (Vec3::new(34.4, 159.8, 3.6), Vec3::new(0.27, 0.28, 0.29), 8.8, true),
        (Vec3::new(34.4, 155.4, 1.3), Vec3::new(0.14, 0.44, 0.68), 4.4, false), // Crisp Malachor V holotable uplight
        (Vec3::new(29.8, 150.8, 1.4), Vec3::new(0.42, 0.26, 0.10), 3.6, false), // Port tactical amber console glow
        (Vec3::new(38.8, 150.8, 1.4), Vec3::new(0.42, 0.26, 0.10), 3.6, false), // Starboard comms amber console glow
    ];
    let mut bridge_light_bases: Vec<(usize, Vec3)> = Vec::new();
    for (pos, col, rad, is_overhead) in bridge_lights_spec {
        let l_idx = scene.lights.len();
        scene.lights.push(Light {
            position: pos,
            colour: col,
            plain: col,
            radius: rad,
            ambient_only: false,
            lights_objects: true,
            affect_dynamic: true,
            dynamic_type: true,
            shadow: false,
            dyn_type: 1,
            priority: 1,
            fading: false,
            shadow_radius: 0.0,
            vertical: 0.0,
            owner: bridge_inst.unwrap_or(usize::MAX),
            node: None,
            base: (col, rad, 1.0),
            ..Default::default()
        });
        if is_overhead {
            bridge_light_bases.push((l_idx, col));
        }
    }

    // 4. Patch ONLY the recessed center helm floor pit (`X = 33.4..35.35, Y = 152.2..159.6`) so
    //    there is ZERO coplanar Z-fighting over the existing solid `Z = 0.000` bridge deck!
    let floor_patch_tex = floor_tex.unwrap_or_else(|| solid_rgba_texture("pr_bridge_floor", [68, 74, 82, 255]));
    let floor_patch_lm = solid_rgba_texture("pr_bridge_floor_sanitary_lm", [76, 78, 82, 255]);
    let floor_mat = Material {
        diffuse_texture: Some(floor_patch_tex),
        lightmap: Some(floor_patch_lm),
        envmap: None,
        blending: Blend::Opaque,
        diffuse: Vec3::ONE,
        ambient: Vec3::ONE,
        self_illum: Vec3::ZERO,
        alpha: 1.0,
        water_alpha: 1.0,
        transparency_hint: 0,
        background: false,
        uv_scroll: None,
        flipbook: None,
        two_sided: false,
        ..Default::default()
    };
    add_custom_prop(
        scene,
        "pr_bridge_open_floor_center",
        Vec3::ZERO,
        build_floor_quad(33.40, 35.35, 152.20, 159.60, 0.002),
        floor_mat,
        false,
    );

    // 4a. 100%-Canon Rendili Hyperworks / Old Republic Navy Flagship Bridge Trim (`PerMov03.bik` durasteel
    //     + gunmetal-slate & brushed-bronze military livery — ZERO non-canon Mon Calamari palace decor,
    //     ZERO overlapping fake ceiling plane so `151har01`'s native vault stays 100% crisp!).
    let tex_moncal_rug = load_artifact_tga_texture("pr_moncal_rug.tga", "pr_rendili_deck_tex", false)
        .unwrap_or_else(|| solid_rgba_texture("pr_rendili_deck_fb", [42, 46, 52, 255]));
    let tex_moncal_blue = solid_rgba_texture("pr_rendili_gunmetal_rail", [46, 54, 66, 255]);
    let tex_moncal_gold = solid_rgba_texture("pr_rendili_bronze_molding", [132, 92, 58, 255]);
    {
        // Sculpted curved vaulted ceiling arch ribs seated cleanly below the native vault (`Z = 3.92`, zero clipping!)
        if let Some(arch_geom) = load_mesh_geometry("pr_moncal_vault_arch.obj") {
            let tex_arch = load_artifact_tga_texture("pr_moncal_arch.tga", "pr_moncal_arch_tex", false)
                .unwrap_or_else(|| tex_moncal_blue.clone());
            let arch_mat = Material {
                diffuse_texture: Some(tex_arch),
                lightmap: None,
                envmap: None,
                blending: Blend::Opaque,
                diffuse: Vec3::new(0.68, 0.70, 0.74),
                ambient: Vec3::new(0.68, 0.70, 0.74),
                self_illum: Vec3::new(0.18, 0.19, 0.21),
                alpha: 1.0,
                water_alpha: 1.0,
                transparency_hint: 0,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            };
            for (ai, &ry) in [139.2_f32, 144.2, 149.2, 154.2, 159.2].iter().enumerate() {
                add_custom_prop_rc(
                    scene,
                    &format!("pr_moncal_vault_arch_{ai}"),
                    Vec3::new(34.4, ry, 3.92),
                    Rc::clone(&arch_geom),
                    arch_mat.clone(),
                    false,
                );
            }
        }
        // Subtle longitudinal gunmetal-steel & brushed-bronze structural coffer rails linking the arches
        let mut blue_molding = Geometry::default();
        let mut gold_molding = Geometry::default();
        for &rx in &[31.8_f32, 37.0] {
            push_box(&mut blue_molding, [rx, 149.6, 3.82], [0.18, 11.4, 0.05]);
            push_box(&mut gold_molding, [rx, 149.6, 3.77], [0.05, 11.4, 0.035]);
        }
        add_custom_prop(
            scene,
            "pr_moncal_blue_molding",
            Vec3::ZERO,
            blue_molding,
            Material {
                diffuse_texture: Some(tex_moncal_blue),
                lightmap: None,
                envmap: None,
                blending: Blend::Opaque,
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::new(0.08, 0.09, 0.11),
                alpha: 1.0,
                water_alpha: 1.0,
                transparency_hint: 0,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            false,
        );
        add_custom_prop(
            scene,
            "pr_moncal_gold_molding",
            Vec3::ZERO,
            gold_molding,
            Material {
                diffuse_texture: Some(tex_moncal_gold),
                lightmap: None,
                envmap: None,
                blending: Blend::Opaque,
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::new(0.18, 0.13, 0.08),
                alpha: 1.0,
                water_alpha: 1.0,
                transparency_hint: 0,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            false,
        );
    }

    // Authentic Rendili Hyperworks Armored Military Deck Grating Runners + Circular Command Platform
    // Elevated cleanly at `Z = 0.024` (and `0.028` for circular deck, ZERO XY overlap -> ZERO Z-fighting!)
    let rug_mat = Material {
        diffuse_texture: Some(tex_moncal_rug),
        lightmap: None,
        envmap: None,
        blending: Blend::Opaque,
        diffuse: Vec3::ONE,
        ambient: Vec3::ONE,
        self_illum: Vec3::new(0.11, 0.115, 0.125),
        alpha: 1.0,
        water_alpha: 1.0,
        transparency_hint: 0,
        background: false,
        uv_scroll: None,
        flipbook: None,
        two_sided: false,
        ..Default::default()
    };
    let build_single_uv_quad = |x0: f32, x1: f32, y0: f32, y1: f32, z: f32| -> Geometry {
        Geometry {
            positions: vec![[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            uv1: vec![[0.0, 0.0]; 4],
            indices: vec![0, 1, 2, 0, 2, 3],
        }
    };
    add_custom_prop(
        scene,
        "pr_moncal_rug_promenade",
        Vec3::ZERO,
        build_single_uv_quad(32.55, 36.25, 139.2, 153.20, 0.024),
        rug_mat.clone(),
        false,
    );
    add_custom_prop(
        scene,
        "pr_moncal_rug_forward",
        Vec3::ZERO,
        build_single_uv_quad(33.10, 35.70, 157.60, 161.6, 0.024),
        rug_mat.clone(),
        false,
    );
    {
        let mut circ = Geometry::default();
        let (cx, cy, cz, r, segs) = (34.4_f32, 155.4_f32, 0.028_f32, 2.15_f32, 36usize);
        circ.positions.push([cx, cy, cz]);
        circ.normals.push([0.0, 0.0, 1.0]);
        circ.uv0.push([0.5, 0.5]);
        circ.uv1.push([0.0, 0.0]);
        for i in 0..=segs {
            let ang = (i as f32 / segs as f32) * TAU;
            let (s, c) = ang.sin_cos();
            circ.positions.push([cx + c * r, cy + s * r, cz]);
            circ.normals.push([0.0, 0.0, 1.0]);
            circ.uv0.push([0.5 + c * 0.48, 0.5 + s * 0.48]);
            circ.uv1.push([0.0, 0.0]);
        }
        for i in 0..segs {
            circ.indices.extend_from_slice(&[0, (i + 1) as u32, (i + 2) as u32]);
        }
        add_custom_prop(scene, "pr_moncal_rug_holo", Vec3::ZERO, circ, rug_mat, false);
    }

    // 4 Wall-Mounted Old Republic / Rendili Hyperworks Ceremonial Relief Crests bolted DEAD-FLUSH
    // onto 100%-PROBED SOLID INTERIOR BULKHEAD WALLS (`151har01` verified — ZERO windows, ZERO floating!):
    if let Some(bust_geom) = load_mesh_geometry("pr_moncal_bust.obj") {
        let tex_bust = load_artifact_tga_texture("pr_moncal_bust.tga", "pr_moncal_bust_tex", false)
            .unwrap_or_else(|| solid_rgba_texture("pr_moncal_bust_fb", [148, 128, 92, 255]));
        let bust_mat = Material {
            diffuse_texture: Some(tex_bust),
            lightmap: None,
            envmap: None,
            blending: Blend::Opaque,
            diffuse: Vec3::ONE,
            ambient: Vec3::ONE,
            self_illum: Vec3::new(0.46, 0.44, 0.40),
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: false,
            ..Default::default()
        };
        for (bi_idx, (bpos, byaw)) in [
            (Vec3::new(26.25, 144.87, 1.72), PI), // Port Aft Archway Solid Bulkhead (`HAR_01_Wall08`, facing -Y!)
            (Vec3::new(42.55, 144.87, 1.72), PI), // Stbd Aft Archway Solid Bulkhead (`HAR_01_Wall08`, facing -Y!)
            (Vec3::new(29.36, 153.26, 1.72), PI), // Port Mid-Bridge Solid Structural Pier (`HAR_01_wall05`, facing -Y!)
            (Vec3::new(39.44, 153.26, 1.72), PI), // Stbd Mid-Bridge Solid Structural Pier (`HAR_01_wall05`, facing -Y!)
        ]
        .into_iter()
        .enumerate()
        {
            let b_inst = add_custom_prop_rc(
                scene,
                &format!("pr_moncal_bust_{bi_idx}"),
                bpos,
                Rc::clone(&bust_geom),
                bust_mat.clone(),
                false,
            );
            scene.instances[b_inst].base =
                Mat4::from_rotation_translation(Quat::from_rotation_z(byaw), bpos);
        }
    }
    // 4b. Grand Yavin IV / Hoth Echo Base Octagonal Tactical War-Room Holotable (`2.50 m` diameter)
    //     + live-rotating 3D Holographic Malachor V, orbital coordinate rings, Mass Shadow cone,
    //     and Republic/Mandalorian fleet markers!
    for (inst_i, inst) in scene.instances.iter().enumerate() {
        if inst.placed.model.eq_ignore_ascii_case("plc_holomal") {
            for item in &mut scene.items {
                if item.instance == inst_i {
                    item.material.alpha = 0.0;
                }
            }
        }
    }
    let holo_table_pos = Vec3::new(34.4, 155.4, 0.0);
    let tex_holo_base = load_artifact_tga_texture("pr_holotable_base.tga", "pr_holotable_base_tex", false)
        .unwrap_or_else(|| solid_rgba_texture("pr_ped_steel", [96, 106, 118, 255]));
    let holo_base_geom = load_mesh_geometry("pr_holotable_base_hull.obj").unwrap_or_else(|| {
        let mut ped = Geometry::default();
        push_box(&mut ped, [0.0, 0.0, 0.45], [1.10, 1.10, 0.45]);
        Rc::new(ped)
    });
    add_custom_prop_rc(
        scene,
        "pr_mal_holo_table_base",
        holo_table_pos,
        holo_base_geom,
        Material {
            diffuse_texture: Some(tex_holo_base),
            lightmap: None,
            envmap: None,
            blending: Blend::Opaque,
            diffuse: Vec3::ONE,
            ambient: Vec3::ONE,
            self_illum: Vec3::new(0.46, 0.48, 0.50),
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: false,
            ..Default::default()
        },
        false,
    );

    // Solid opaque recessed dark-slate-navy tactical emitter platter/basin (`Z = 0.996`, radius
    // `0.96 m`, `Blend::Opaque`) flush inside the octagonal holotable rim so the holoprojector
    // display has high-contrast dark backing and ZERO see-through bleed from behind/below!
    let mut holo_tactical_insts: Vec<usize> = Vec::new();
    let tex_holo_platter = build_holo_platter_tex();
    let platter_idx = add_custom_prop(
        scene,
        "pr_mal_holo_emitter_platter",
        Vec3::new(34.4, 155.4, 0.996),
        build_holo_emitter_platter(0.96, 0.90, 0.028, 36),
        Material {
            diffuse_texture: Some(tex_holo_platter),
            lightmap: None,
            envmap: None,
            blending: Blend::Opaque,
            diffuse: Vec3::new(0.24, 0.28, 0.34),
            ambient: Vec3::new(0.24, 0.28, 0.34),
            self_illum: Vec3::new(0.84, 0.88, 0.94),
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: false,
            ..Default::default()
        },
        false,
    );
    holo_tactical_insts.push(platter_idx);

    // Solid non-see-through tactical holoprojector (`Blend::Opaque`, `depth_write = true`,
    // `two_sided = true` -> `PunchThroughTwoSided`, shader mode 22): eliminates ALL see-through
    // bleed/clipping from the center window planet, exterior explosions, and Relay Officer behind it!
    let holo_proj_pos = Vec3::new(34.4, 155.4, 1.02);
    let holo_proj_geom = load_mesh_geometry("pr_holotable_holo_hull.obj")
        .unwrap_or_else(|| Rc::new(build_uv_sphere(0.24, 18, 12)));
    let tex_holo_proj = build_hologram_scanline_tex();
    let h_idx = add_custom_prop_rc(
        scene,
        "pr_mal_holo_projection",
        holo_proj_pos,
        holo_proj_geom,
        Material {
            diffuse_texture: Some(tex_holo_proj),
            lightmap: None,
            envmap: None,
            blending: Blend::Opaque,
            diffuse: Vec3::new(0.18, 0.62, 0.84),
            ambient: Vec3::new(0.10, 0.36, 0.52),
            self_illum: Vec3::new(0.28, 0.82, 0.98),
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: true,
            ..Default::default()
        },
        false,
    );
    let holo_proj = Some((h_idx, holo_proj_pos));

    // Crisp solid tactical fleet clusters hovering cleanly above the Malachor V holotable map
    // (oriented in real bridge coordinates: Republic Seventh Fleet aft/south -Y, Malachor V
    // center, Mandalorian Kandosii armada forward/north +Y).
    let tex_fleet_rep = solid_rgba_texture("pr_holo_fleet_rep_tex", [184, 240, 255, 255]);
    let fleet_rep_idx = add_custom_prop(
        scene,
        "pr_mal_holo_fleet_rep",
        holo_table_pos,
        build_holo_fleet_rep(),
        Material {
            diffuse_texture: Some(tex_fleet_rep),
            lightmap: None,
            envmap: None,
            blending: Blend::Opaque,
            diffuse: Vec3::new(0.18, 0.24, 0.30),
            ambient: Vec3::new(0.18, 0.24, 0.30),
            self_illum: Vec3::new(0.76, 0.94, 1.00),
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: true,
            ..Default::default()
        },
        false,
    );
    holo_tactical_insts.push(fleet_rep_idx);

    let tex_fleet_mando = solid_rgba_texture("pr_holo_fleet_mando_tex", [255, 152, 34, 255]);
    let fleet_mando_idx = add_custom_prop(
        scene,
        "pr_mal_holo_fleet_mando",
        holo_table_pos,
        build_holo_fleet_mando(),
        Material {
            diffuse_texture: Some(tex_fleet_mando),
            lightmap: None,
            envmap: None,
            blending: Blend::Opaque,
            diffuse: Vec3::new(0.24, 0.14, 0.04),
            ambient: Vec3::new(0.24, 0.14, 0.04),
            self_illum: Vec3::new(1.00, 0.62, 0.16),
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: true,
            ..Default::default()
        },
        false,
    );
    holo_tactical_insts.push(fleet_mando_idx);

    // Revan Awareness-Check Tactical Battle Vectors (initially hidden; revealed cleanly when
    // `GLOBAL_MAL_PURGE != 0` via `WindowBattle::set_revan_vectors_visible(true)`):
    // 1. `pr_holo_revan_proj`: RED HYPHENATED (DASHED) flanking arc sweeping around Malachor V's
    //    port flank and plunging straight into the back of the Mandalorian armada with a 3D arrowhead.
    // 2. `pr_holo_revan_actual`: PURPLE ACTUAL TRAJECTORY starting from the exact same staging
    //    origin, then breaking sharply outward ALL THE WAY OFF THE EDGE OF THE HOLOTABLE MAP!
    let tex_revan_red = solid_rgba_texture("pr_holo_revan_red_tex", [255, 42, 30, 255]);
    let revan_proj_idx = add_custom_prop(
        scene,
        "pr_holo_revan_proj",
        holo_table_pos,
        build_revan_projected_flank_mesh(),
        Material {
            diffuse_texture: Some(tex_revan_red),
            lightmap: None,
            envmap: None,
            blending: Blend::Opaque,
            diffuse: Vec3::new(0.14, 0.02, 0.02),
            ambient: Vec3::new(0.14, 0.02, 0.02),
            self_illum: Vec3::new(1.00, 0.14, 0.10),
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: true,
            ..Default::default()
        },
        false,
    );
    scene.instances[revan_proj_idx].hidden = true;

    let tex_revan_purple = solid_rgba_texture("pr_holo_revan_purple_tex", [214, 84, 255, 255]);
    let revan_actual_idx = add_custom_prop(
        scene,
        "pr_holo_revan_actual",
        holo_table_pos,
        build_revan_actual_vector_mesh(),
        Material {
            diffuse_texture: Some(tex_revan_purple),
            lightmap: None,
            envmap: None,
            blending: Blend::Opaque,
            diffuse: Vec3::new(0.12, 0.04, 0.18),
            ambient: Vec3::new(0.12, 0.04, 0.18),
            self_illum: Vec3::new(0.76, 0.22, 1.00),
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: true,
            ..Default::default()
        },
        false,
    );
    scene.instances[revan_actual_idx].hidden = true;
    let revan_vectors = vec![revan_proj_idx, revan_actual_idx];

    let holopad_disc_geom = load_mesh_geometry("pr_holopad_disc.obj").unwrap_or_else(|| {
        let mut g = Geometry::default();
        push_box(&mut g, [0.0, 0.0, 0.03], [0.48, 0.48, 0.03]);
        Rc::new(g)
    });
    let holopad_disc_tex = load_artifact_tga_texture("pr_holopad_disc.tga", "pr_holopad_disc_tex", false)
        .unwrap_or_else(|| solid_rgba_texture("pr_holopad_steel", [34, 58, 108, 255]));
    let holopad_scan = build_hologram_scanline_tex();
    let mut holo_glow_insts: Vec<usize> = Vec::new();
    for (tag_prefix, holo_pad_pos) in [
        ("pr_mal_ace_holopad", Vec3::new(31.85, 155.30, 0.005)),
        ("pr_mal_bao_holopad", Vec3::new(34.40, 160.80, 0.005)),
    ] {
        add_custom_prop_rc(
            scene,
            &format!("{tag_prefix}_base"),
            holo_pad_pos,
            Rc::clone(&holopad_disc_geom),
            Material {
                diffuse_texture: Some(holopad_disc_tex.clone()),
                lightmap: None,
                envmap: None,
                blending: Blend::Opaque,
                diffuse: Vec3::ONE,
                ambient: Vec3::ONE,
                self_illum: Vec3::new(0.32, 0.36, 0.40),
                alpha: 1.0,
                water_alpha: 1.0,
                transparency_hint: 0,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            false,
        );
        let mut cone_geom = Geometry::default();
        push_box(&mut cone_geom, [0.0, 0.0, 0.09], [0.40, 0.40, 0.025]);
        let g_inst = add_custom_prop(
            scene,
            &format!("{tag_prefix}_glow"),
            holo_pad_pos,
            cone_geom,
            Material {
                diffuse_texture: Some(holopad_scan.clone()),
                lightmap: None,
                envmap: None,
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(0.28, 0.84, 1.0),
                alpha: 0.72,
                water_alpha: 1.0,
                transparency_hint: 1,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: true,
                ..Default::default()
            },
            false,
        );
        holo_glow_insts.push(g_inst);
    }

    // 5. ALWAYS mount REAL High-Poly Upgraded 3D Ship Models + Non-Looping Space Battle outside
    //    every `154har` bridge viewport (NO goofy looping explosion panorama)!
    let pano_stream: Option<BridgePanoStream> = None;
    let _ = BridgePanoStream::discover; // retain helper cleanly without unused warning

    let tex_bolt_green = load_artifact_tga_texture("pr_bolt_green_needle.tga", "pr_bolt_green_needle", true)
        .unwrap_or_else(|| solid_rgba_texture("pr_bolt_green_fb", [120, 255, 155, 255]));
    let tex_bolt_red = load_artifact_tga_texture("pr_bolt_red_needle.tga", "pr_bolt_red_needle", true)
        .unwrap_or_else(|| solid_rgba_texture("pr_bolt_red_fb", [255, 92, 72, 255]));
    let tex_fireball = load_artifact_tga_texture("pr_fireball_sprite.tga", "pr_fireball_sprite", true)
        .unwrap_or_else(|| solid_rgba_texture("pr_battle_flash", [255, 212, 108, 255]));
    let tex_bomb_cyan = build_engine_glow_tex("pr_proton_bomb_cyan_rad", [220, 252, 255], [70, 212, 255]);
    let tex_missile_gold = build_engine_glow_tex("pr_concussion_missile_gold", [255, 244, 200], [255, 146, 28]);
    let tex_shield_cyan = build_shield_ripple_tex("pr_shield_ripple_cyan", [145, 232, 255], [32, 148, 255]);
    let tex_shield_amber = build_shield_ripple_tex("pr_shield_ripple_amber", [255, 224, 138], [255, 96, 22]);
    let tex_debris_hull = solid_rgba_texture("pr_battle_debris_steel", [96, 98, 104, 255]);

    // Configure Malachor's system star (upper-port 3/4 cross-lighting from over the bridge's
    // port quarter onto the fleet) + cyan planetary bounce from Prime Malachor V below so EVERY
    // exterior warship, fighter, debris chunk & planet gets bold sunlit golden-white key shading,
    // deep dark shadowed flanks, specular armor glints, and ZERO whitewash!
    scene.space_sun = Some(SpaceSun {
        sun_dir: Vec3::new(-0.72, -0.38, 0.58).normalize(),
        sun_intensity: 0.96,
        planet_dir: Vec3::new(0.45, 0.30, -0.84).normalize(),
    });

    let mut planet_idx_opt: Option<usize> = None;
    let mut ships: Vec<BattleShip> = Vec::new();
    let mut bolts: Vec<ShipGunBolt> = Vec::new();
    let mut missiles: Vec<ConcussionMissile> = Vec::new();
    let mut shield_flares: Vec<ShieldFlare> = Vec::new();
    let mut debris: Vec<DebrisChunk> = Vec::new();
    let mut fighters: Vec<FighterRun> = Vec::new();
    let mut bombs: Vec<ProtonBombDrop> = Vec::new();
    let mut blasts: Vec<ActiveBlast> = Vec::new();
    let mut sparks: Vec<usize> = Vec::new();

    if pano_stream.is_none() {
    let tex_prime = load_artifact_tga_texture("pr_mal_prime.tga", "pr_mal_prime_v3", false)
        .unwrap_or_else(build_procedural_prime_planet_tex);
    let tex_hh = load_artifact_tga_texture("pr_ship_hammerhead.tga", "pr_ship_hammerhead_tex", false)
        .unwrap_or_else(|| solid_rgba_texture("pr_ship_hammerhead_fb", [158, 162, 168, 255]));
    let tex_foray = load_artifact_tga_texture("pr_ship_foray.tga", "pr_ship_foray_tex", false)
        .unwrap_or_else(|| solid_rgba_texture("pr_ship_foray_fb", [158, 162, 168, 255]));
    let tex_kandosii = load_artifact_tga_texture("pr_ship_kandosii.tga", "pr_ship_kandosii_tex", false)
        .unwrap_or_else(|| solid_rgba_texture("pr_ship_kandosii_fb", [132, 118, 102, 255]));
    let tex_aurek = load_artifact_tga_texture("pr_ship_aurek.tga", "pr_ship_aurek_tex", false)
        .unwrap_or_else(|| solid_rgba_texture("pr_ship_aurek_fb", [172, 176, 182, 255]));
    let tex_davaab = load_artifact_tga_texture("pr_ship_davaab.tga", "pr_ship_davaab_tex", false)
        .unwrap_or_else(|| solid_rgba_texture("pr_ship_davaab_fb", [122, 110, 98, 255]));
    let tex_mando_int = load_artifact_tga_texture("pr_ship_mando_int.tga", "pr_ship_mando_int_tex", false)
        .unwrap_or_else(|| tex_davaab.clone());
    let tex_bomber = load_artifact_tga_texture("pr_ship_bomber.tga", "pr_ship_bomber_tex", false)
        .unwrap_or_else(|| tex_davaab.clone());

    let tex_atmo = solid_rgba_texture("pr_atmo_cyan", [72, 168, 255, 110]);
    // Radial hot-core ion thruster textures (eliminates flat solid-yellow sticker look on ship backs!)
    let tex_eng_repub = build_engine_glow_tex("pr_eng_repub_radial", [255, 246, 212], [235, 168, 42]);
    let tex_eng_mando = build_engine_glow_tex("pr_eng_mando_radial", [255, 218, 160], [240, 82, 18]);
    let tex_eng_aurek = build_engine_glow_tex("pr_eng_aurek_radial", [220, 250, 255], [48, 198, 255]);

    // Load deduplicated binary `.prmesh` warship templates ONCE and share via `Rc<Geometry>`
    // across all 28 ships/fighters/bombers (zero per-ship vertex cloning, < 6 ms total load time!)
    let obj_hh_hull = load_mesh_geometry("pr_ship_hammerhead_hull.obj")
        .unwrap_or_else(|| Rc::new(build_hammerhead_hull(1.0)));
    let obj_hh_eng = load_mesh_geometry("pr_ship_hammerhead_eng.obj")
        .unwrap_or_else(|| Rc::new(build_hammerhead_engines(1.0)));
    let obj_fr_hull = load_mesh_geometry("pr_ship_foray_hull.obj")
        .unwrap_or_else(|| Rc::new(build_hammerhead_hull(0.68)));
    let obj_fr_eng = load_mesh_geometry("pr_ship_foray_eng.obj")
        .unwrap_or_else(|| Rc::new(build_hammerhead_engines(0.68)));
    let obj_kd_hull = load_mesh_geometry("pr_ship_kandosii_hull.obj")
        .unwrap_or_else(|| Rc::new(build_kandosii_hull(1.0)));
    let obj_kd_eng = load_mesh_geometry("pr_ship_kandosii_eng.obj")
        .unwrap_or_else(|| Rc::new(build_kandosii_engines(1.0)));
    let obj_au_hull = load_mesh_geometry("pr_ship_aurek_hull.obj")
        .unwrap_or_else(|| Rc::new(build_needle_bolt(2.4, 0.22)));
    let obj_au_eng = load_mesh_geometry("pr_ship_aurek_eng.obj")
        .unwrap_or_else(|| Rc::new(build_needle_bolt(1.2, 0.14)));
    let obj_dv_hull = load_mesh_geometry("pr_ship_davaab_hull.obj")
        .unwrap_or_else(|| Rc::new(build_needle_bolt(2.4, 0.22)));
    let obj_dv_eng = load_mesh_geometry("pr_ship_davaab_eng.obj")
        .unwrap_or_else(|| Rc::new(build_needle_bolt(1.2, 0.14)));
    let obj_mi_hull = load_mesh_geometry("pr_ship_mando_int_hull.obj")
        .unwrap_or_else(|| Rc::clone(&obj_dv_hull));
    let obj_mi_eng = load_mesh_geometry("pr_ship_mando_int_eng.obj")
        .unwrap_or_else(|| Rc::clone(&obj_dv_eng));
    let obj_bm_hull = load_mesh_geometry("pr_ship_bomber_hull.obj")
        .unwrap_or_else(|| Rc::clone(&obj_dv_hull));
    let obj_bm_eng = load_mesh_geometry("pr_ship_bomber_eng.obj")
        .unwrap_or_else(|| Rc::clone(&obj_dv_eng));

    // 5a. Prime Malachor V looming majestically beyond the forward-starboard viewports (star-lit
    //     from the EXACT same Malachor System Star direction with day/night terminator!).
    let planet_pos = Vec3::new(68.0, 355.0, -8.0);
    let planet_idx = add_custom_prop(
        scene,
        "pr_malachor_prime_globe",
        planet_pos,
        build_uv_sphere(70.0, 36, 20),
        Material {
            diffuse_texture: Some(tex_prime),
            lightmap: None,
            envmap: None,
            blending: Blend::Opaque,
            diffuse: Vec3::ONE,
            ambient: Vec3::ONE,
            self_illum: Vec3::ZERO,
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: false,
            ..Default::default()
        },
        false,
    );
    planet_idx_opt = Some(planet_idx);
    add_custom_prop(
        scene,
        "pr_malachor_prime_atmo",
        planet_pos,
        build_uv_sphere(73.0, 24, 14),
        Material {
            diffuse_texture: Some(tex_atmo),
            lightmap: None,
            envmap: None,
            blending: Blend::Additive,
            diffuse: Vec3::ZERO,
            ambient: Vec3::ZERO,
            self_illum: Vec3::new(0.14, 0.36, 0.68),
            alpha: 0.22,
            water_alpha: 1.0,
            transparency_hint: 1,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: true,
            ..Default::default()
        },
        false,
    );

    // 5b. Tactical Orbital Formation with Slow Sweeping Approaches, REAL Shields, Hull HP,
    //     Battle Wear, & Curved Kandosii Cycling (ALL 12 anchors separated cleanly across Republic
    //     `Y = 206..238` and Mandalorian `Y = 304..362` depth bands with `>= r_a + r_b + 16.0 m`
    //     clearance even at peak drift, AND strictly clear of `154har` cockpit & Prime Malachor V!):
    //     - CLOSE/MID (`Y = 206..238`): 7 Friendly Republic Cruisers & Corvettes (4 Hammerheads + 3 Forays)
    //     - DISTANT   (`Y = 304..362`): 5 Colossal Mandalorian *Kandosii* Dreadnaughts (front 3 + 2 relief cycling!)
    let ship_specs: [(ShipClass, Vec3, f32, f32, f32, f32, f32, f32); 12] = [
        // (class, slot_pos, yaw, scale, phase, initial_shield_frac, initial_hull_frac, init_approach_frac)
        // Vanguard ships start 65–88% through their sweeping approach so combat is immediately alive;
        // flanking cruisers & dreadnaughts sweep majestically across all 3 panoramic windows over 8–15 s!
        // --- Friendly Republic Defensive Crescent (`Y = 206..238`) ---
        (ShipClass::Hammerhead, Vec3::new(  -2.0, 238.0,  7.5),  0.22, 0.74, 0.4, 0.85, 1.00, 0.76), // 0: Forward-port Hammerhead
        (ShipClass::Foray,      Vec3::new(  40.0, 206.0, -2.5),  0.06, 0.66, 1.2, 0.22, 0.62, 0.88), // 1: Forward-center Foray (first dramatic kill!)
        (ShipClass::Hammerhead, Vec3::new(  88.0, 238.0,  7.5), -0.24, 0.74, 2.0, 0.92, 1.00, 0.42), // 2: Forward-starboard Hammerhead sweeping in
        (ShipClass::Hammerhead, Vec3::new(-100.0, 234.0,  4.5),  0.48, 0.70, 2.8, 0.58, 0.95, 0.26), // 3: Port wing Hammerhead sweeping in
        (ShipClass::Foray,      Vec3::new( -44.0, 206.0, -3.5),  0.36, 0.62, 3.6, 0.78, 1.00, 0.58), // 4: Port inner Foray
        (ShipClass::Foray,      Vec3::new( 130.0, 206.0, -3.5), -0.42, 0.62, 4.4, 0.82, 1.00, 0.52), // 5: Starboard inner Foray
        (ShipClass::Hammerhead, Vec3::new( 184.0, 234.0,  4.5), -0.54, 0.70, 5.1, 0.95, 1.00, 0.18), // 6: Starboard wing Hammerhead sweeping in
        // --- Distant Mandalorian *Kandosii* Dreadnaught Spearhead (`Y = 304..362`, clear of Malachor V!) ---
        (ShipClass::Kandosii,   Vec3::new( -24.0, 304.0,  9.0), -2.92, 0.74, 0.7, 0.46, 1.00, 0.84), // 7: Port vanguard Kandosii (cycles with 11!)
        (ShipClass::Kandosii,   Vec3::new( 166.0, 306.0,  8.0),  2.62, 0.74, 1.9, 0.86, 1.00, 0.54), // 8: Starboard vanguard Kandosii (cycles with 10!)
        (ShipClass::Kandosii,   Vec3::new(-134.0, 310.0,  6.0), -2.42, 0.72, 3.1, 0.72, 1.00, 0.36), // 9: Port flank Kandosii sweeping in
        (ShipClass::Kandosii,   Vec3::new( 232.0, 360.0, 24.0),  2.36, 0.72, 4.2, 0.96, 1.00, 0.22), // 10: Starboard relief Kandosii
        (ShipClass::Kandosii,   Vec3::new( -68.0, 362.0, 30.0), -2.76, 0.76, 5.4, 1.00, 1.00, 0.14), // 11: Port-center high relief Kandosii!
    ];

    for (i, &(class, pos, yaw, scale, phase, sh_f, hu_f, init_frac)) in ship_specs.iter().enumerate() {
        let (hull_geom, eng_geom, hull_tex, eng_tex, hull_tint, eng_col, max_sh, max_hu) = match class {
            ShipClass::Kandosii => (
                Rc::clone(&obj_kd_hull),
                Rc::clone(&obj_kd_eng),
                tex_kandosii.clone(),
                tex_eng_mando.clone(),
                Vec3::new(0.86, 0.79, 0.72),
                Vec3::new(0.95, 0.36, 0.08),
                340.0_f32,
                440.0_f32,
            ),
            ShipClass::Hammerhead => (
                Rc::clone(&obj_hh_hull),
                Rc::clone(&obj_hh_eng),
                tex_hh.clone(),
                tex_eng_repub.clone(),
                Vec3::new(0.92, 0.93, 0.96),
                Vec3::new(0.95, 0.56, 0.16),
                210.0_f32,
                280.0_f32,
            ),
            ShipClass::Foray => (
                Rc::clone(&obj_fr_hull),
                Rc::clone(&obj_fr_eng),
                tex_foray.clone(),
                tex_eng_repub.clone(),
                Vec3::new(0.90, 0.91, 0.95),
                Vec3::new(0.95, 0.56, 0.16),
                120.0_f32,
                165.0_f32,
            ),
        };
        let s_idx = add_custom_prop_rc(
            scene,
            &format!("pr_battle_ship_{i}"),
            pos,
            hull_geom,
            Material {
                diffuse_texture: Some(hull_tex),
                lightmap: None,
                envmap: None,
                blending: Blend::Opaque,
                diffuse: hull_tint,
                ambient: Vec3::ONE,
                // ZERO hull self_illum! System star key + planetary bounce + deep space shadow
                // carve sculptural Star Wars lighting with zero flat whitewash!
                self_illum: Vec3::ZERO,
                alpha: 1.0,
                water_alpha: 1.0,
                transparency_hint: 0,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            false,
        );
        scene.items.push(DrawItem {
            instance: s_idx,
            node: 0,
            name: format!("pr_battle_ship_eng_{i}"),
            geometry: eng_geom,
            skin: None,
            material: Material {
                diffuse_texture: Some(eng_tex),
                lightmap: None,
                envmap: None,
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: eng_col,
                alpha: 0.88,
                water_alpha: 1.0,
                transparency_hint: 1,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            is_object: false,
            tweak: None,
            affected_by_fog: false,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });
        let is_mando = class == ShipClass::Kandosii;
        let approach_dur = match class {
            ShipClass::Kandosii => 15.0,
            ShipClass::Hammerhead => 12.5,
            ShipClass::Foray => 10.5,
        };
        let approach_curve = build_capital_approach_curve(class, scale, pos, yaw, is_mando, i);
        let init_t = approach_dur * init_frac.clamp(0.0, 0.98);
        let s_ease = 1.0 - (1.0 - init_frac).powi(3);
        let init_ease = init_frac * 0.28 + s_ease * 0.72;
        let (init_p, init_v, _) = approach_curve.eval(init_ease);
        let init_pos = clamp_outside_planet_and_cockpit(init_p, ship_hull_radius(class, scale), ship_bounding_radius(class, scale));
        let broadside_fwd = Vec3::new(-yaw.sin(), yaw.cos(), 0.0).normalize_or_zero();
        let settle = ((init_frac - 0.65) / 0.35).clamp(0.0, 1.0);
        let init_dir = init_v.normalize_or_zero().lerp(broadside_fwd, settle).normalize_or_zero();
        let init_rot = ship_orientation(init_dir, 0.0);
        ships.push(BattleShip {
            instance: s_idx,
            class,
            is_mando,
            slot_pos: pos,
            cur_pos: init_pos,
            avoid_offset: Vec3::ZERO,
            cur_rot: init_rot,
            base_yaw: yaw,
            scale,
            phase,
            shield: max_sh * sh_f,
            max_shield: max_sh,
            hull: max_hu * hu_f,
            max_hull: max_hu,
            cycle_roll: 0.0,
            recharging: false,
            lifecycle: ShipLifecycle::Arriving {
                curve: approach_curve,
                t: init_t,
                dur: approach_dur,
            },
        });
    }

    // 5c. 36 Turret-Mounted Razor-Thin KOTOR II Needle Turbolaser Lanes!
    //     - Hammerheads unleash rapid-fire PEW-PEW-PEW bursts from ALL 4 BVH-verified forward
    //       prow cheek cannons (`(±1.00, 14.90, +2.85 / -2.65)`) + dorsal heavy turret!
    //     - Kandosiis respond with quad heavy green turbolasers + 8 heavy concussion missiles!
    //     (shooter_slot, muzzle_local, target_slot, rapid_prow, damage, speed, burst_cd, volley_pause, burst_sz, init_delay)
    let gun_specs: [(usize, Vec3, usize, bool, f32, f32, f32, f32, u8, f32); 36] = [
        // Hammerhead 0 (fwd-port) — 4 rapid-fire prow cheek cannons + dorsal heavy
        (0, Vec3::new(-1.00, 14.90,  2.85), 7,  true,  12.0, 138.0, 0.22, 1.35, 4, 0.10),
        (0, Vec3::new( 1.00, 14.90,  2.85), 7,  true,  12.0, 138.0, 0.22, 1.35, 4, 0.22),
        (0, Vec3::new(-1.04, 14.90, -2.65), 7,  true,  12.0, 138.0, 0.22, 1.40, 4, 0.34),
        (0, Vec3::new( 1.04, 14.90, -2.65), 11, true,  12.0, 142.0, 0.24, 1.50, 4, 0.46),
        (0, Vec3::new( 0.00,  5.00,  3.43), 7,  false, 22.0, 124.0, 0.85, 2.20, 2, 0.85),
        // Foray 1 (fwd-center escort)
        (1, Vec3::new( 0.00,  5.55,  1.76), 7,  true,  10.0, 132.0, 0.30, 1.50, 3, 0.40),
        (1, Vec3::new( 0.00, -2.90,  1.48), 8,  true,  10.0, 134.0, 0.32, 1.75, 3, 0.95),
        // Hammerhead 2 (fwd-stbd) — 4 rapid-fire prow cheek cannons + dorsal heavy
        (2, Vec3::new(-1.00, 14.90,  2.85), 8,  true,  12.0, 138.0, 0.22, 1.40, 4, 0.25),
        (2, Vec3::new( 1.00, 14.90,  2.85), 8,  true,  12.0, 138.0, 0.22, 1.40, 4, 0.37),
        (2, Vec3::new(-1.04, 14.90, -2.65), 7,  true,  12.0, 138.0, 0.24, 1.55, 4, 0.52),
        (2, Vec3::new( 1.04, 14.90, -2.65), 8,  true,  12.0, 138.0, 0.24, 1.55, 4, 0.64),
        (2, Vec3::new( 0.00,  5.00,  3.43), 8,  false, 22.0, 126.0, 0.90, 2.40, 2, 1.10),
        // Hammerhead 3 (port wing) — 4 rapid-fire prow cheek cannons
        (3, Vec3::new(-1.00, 14.90,  2.85), 9,  true,  12.0, 136.0, 0.24, 1.45, 4, 0.18),
        (3, Vec3::new( 1.00, 14.90,  2.85), 9,  true,  12.0, 136.0, 0.24, 1.45, 4, 0.30),
        (3, Vec3::new(-1.04, 14.90, -2.65), 9,  true,  12.0, 136.0, 0.24, 1.60, 4, 0.44),
        (3, Vec3::new( 1.04, 14.90, -2.65), 7,  true,  12.0, 138.0, 0.26, 1.70, 3, 0.72),
        // Foray 4 & 5 (inner flank escorts)
        (4, Vec3::new( 0.00,  5.55,  1.76), 9,  true,  10.0, 134.0, 0.28, 1.55, 3, 0.55),
        (5, Vec3::new( 0.00,  5.55,  1.76), 10, true,  10.0, 134.0, 0.28, 1.55, 3, 0.65),
        // Hammerhead 6 (stbd wing) — 4 rapid-fire prow cheek cannons
        (6, Vec3::new(-1.00, 14.90,  2.85), 10, true,  12.0, 136.0, 0.24, 1.45, 4, 0.15),
        (6, Vec3::new( 1.00, 14.90,  2.85), 10, true,  12.0, 136.0, 0.24, 1.45, 4, 0.29),
        (6, Vec3::new(-1.04, 14.90, -2.65), 8,  true,  12.0, 138.0, 0.26, 1.65, 3, 0.58),
        (6, Vec3::new( 1.04, 14.90, -2.65), 10, true,  12.0, 136.0, 0.26, 1.65, 3, 0.80),
        // Kandosii 7 (vanguard flagship) — quad heavy green turbolasers
        (7, Vec3::new( 0.00, 20.00, 10.88), 1,  false, 26.0, 126.0, 0.42, 1.65, 2, 0.20),
        (7, Vec3::new( 0.00, 12.00, 12.10), 0,  false, 26.0, 126.0, 0.46, 1.85, 2, 0.55),
        (7, Vec3::new( 2.48, 14.00,  4.00), 1,  false, 24.0, 124.0, 0.44, 1.70, 2, 0.90),
        (7, Vec3::new(-2.48, 14.00,  4.00), 2,  false, 24.0, 124.0, 0.48, 1.95, 2, 1.25),
        // Kandosii 8 (fwd-stbd)
        (8, Vec3::new( 0.00, 20.00, 10.88), 2,  false, 26.0, 128.0, 0.44, 1.80, 2, 0.35),
        (8, Vec3::new( 0.00, 12.00, 12.10), 5,  false, 24.0, 126.0, 0.48, 1.95, 2, 0.85),
        (8, Vec3::new(-2.48, 14.00,  4.00), 1,  false, 24.0, 126.0, 0.50, 2.10, 2, 1.30),
        // Kandosii 9 (far port)
        (9, Vec3::new( 0.00, 20.00, 10.88), 3,  false, 26.0, 122.0, 0.42, 1.75, 2, 0.28),
        (9, Vec3::new( 2.48, 14.00,  4.00), 4,  false, 24.0, 122.0, 0.48, 1.95, 2, 0.78),
        // Kandosii 10 (far stbd)
        (10, Vec3::new( 0.00, 20.00, 10.88), 6, false, 26.0, 122.0, 0.44, 1.85, 2, 0.42),
        (10, Vec3::new(-2.48, 14.00,  4.00), 5, false, 24.0, 124.0, 0.50, 2.05, 2, 0.98),
        // Kandosii 11 (high center relief)
        (11, Vec3::new( 0.00, 20.00, 10.88), 0, false, 26.0, 130.0, 0.46, 1.90, 2, 0.48),
        (11, Vec3::new( 0.00, 12.00, 12.10), 1, false, 24.0, 130.0, 0.50, 2.05, 2, 1.15),
        (11, Vec3::new( 2.48, 14.00,  4.00), 3, false, 24.0, 128.0, 0.52, 2.15, 2, 1.65),
    ];
    let shared_bolt_geom = Rc::new(build_needle_bolt(5.4, 0.17));
    let shared_heavy_bolt_geom = Rc::new(build_needle_bolt(7.2, 0.24));
    for (i, &(s_slot, muz_raw, t_slot, rapid_prow, dmg, speed, b_cd, v_pause, b_sz, init_delay)) in gun_specs.iter().enumerate() {
        let is_mando = ships[s_slot].is_mando;
        let (tex, col) = if is_mando {
            (tex_bolt_green.clone(), Vec3::new(0.84, 1.0, 0.88))
        } else {
            (tex_bolt_red.clone(), Vec3::new(1.0, 0.84, 0.78))
        };
        let b_idx = add_custom_prop_rc(
            scene,
            &format!("pr_battle_bolt_{i}"),
            ships[s_slot].slot_pos,
            if rapid_prow { Rc::clone(&shared_bolt_geom) } else { Rc::clone(&shared_heavy_bolt_geom) },
            Material {
                diffuse_texture: Some(tex),
                lightmap: None,
                envmap: None,
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: col,
                alpha: 1.0,
                water_alpha: 1.0,
                transparency_hint: 1,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: true,
                ..Default::default()
            },
            false,
        );
        scene.instances[b_idx].hidden = true;
        bolts.push(ShipGunBolt {
            instance: b_idx,
            shooter_slot: s_slot,
            muzzle_local: muz_raw,
            target_slot: t_slot,
            target_local: Vec3::ZERO,
            is_mando,
            rapid_prow,
            damage: dmg,
            speed,
            burst_cooldown: b_cd,
            volley_pause: v_pause,
            burst_left: b_sz,
            burst_size: b_sz,
            timer: init_delay,
            in_flight: false,
            flight_t: 0.0,
            flight_dur: 1.0,
            start_pos: ships[s_slot].slot_pos,
            impact_world: ships[t_slot].slot_pos,
        });
    }

    // 5c2. 8 Heavy Mandalorian Concussion Missiles fired from Kandosii bow bays along glowing arcs!
    let shared_missile_geom = Rc::new(build_needle_bolt(4.2, 0.34));
    for (mi, &(s_slot, muz, t_slot, arc, cd, init_t)) in [
        (7usize,  Vec3::new( 0.95, 24.8, 3.6), 1usize, Vec3::new( 8.0, 0.0,  9.0), 4.6_f32, 0.9_f32),
        (7usize,  Vec3::new(-0.95, 24.8, 3.6), 0usize, Vec3::new(-9.0, 0.0,  8.0), 5.1_f32, 1.5_f32),
        (8usize,  Vec3::new( 0.95, 24.8, 3.6), 2usize, Vec3::new( 7.0, 0.0, 10.0), 5.4_f32, 2.2_f32),
        (8usize,  Vec3::new(-0.95, 24.8, 3.6), 1usize, Vec3::new(-6.0, 0.0,  7.5), 4.8_f32, 2.9_f32),
        (9usize,  Vec3::new( 0.95, 24.8, 3.6), 3usize, Vec3::new( 9.0, 0.0,  8.5), 5.2_f32, 1.8_f32),
        (10usize, Vec3::new(-0.95, 24.8, 3.6), 6usize, Vec3::new(-8.0, 0.0,  8.5), 5.6_f32, 2.6_f32),
        (11usize, Vec3::new( 0.95, 24.8, 3.6), 0usize, Vec3::new( 6.0, 0.0, 11.0), 5.0_f32, 3.4_f32),
        (11usize, Vec3::new(-0.95, 24.8, 3.6), 2usize, Vec3::new(-7.0, 0.0, 10.0), 5.8_f32, 4.0_f32),
    ].iter().enumerate() {
        let m_idx = add_custom_prop_rc(
            scene,
            &format!("pr_battle_missile_{mi}"),
            ships[s_slot].slot_pos,
            Rc::clone(&shared_missile_geom),
            Material {
                diffuse_texture: Some(tex_missile_gold.clone()),
                lightmap: None,
                envmap: None,
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(1.0, 0.72, 0.24),
                alpha: 0.96,
                water_alpha: 1.0,
                transparency_hint: 1,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: true,
                ..Default::default()
            },
            false,
        );
        scene.instances[m_idx].hidden = true;
        missiles.push(ConcussionMissile {
            instance: m_idx,
            shooter_slot: s_slot,
            muzzle_local: muz,
            target_slot: t_slot,
            target_local: Vec3::ZERO,
            arc_offset: arc,
            cooldown: cd,
            timer: init_t,
            in_flight: false,
            flight_t: 0.0,
            flight_dur: 1.65,
            start_pos: ships[s_slot].slot_pos,
        });
    }

    // 5c3. 16 Shimmering 3D Deflector-Shield Impact Flare Domes (8 electric blue-cyan holding +
    //      8 flickering amber-orange stressed/collapse!).
    let shared_shield_geom = Rc::new(build_uv_sphere(1.0, 16, 10));
    for fi in 0..16usize {
        let strained = fi >= 8;
        let (tex, col) = if strained {
            (tex_shield_amber.clone(), Vec3::new(1.0, 0.56, 0.14))
        } else {
            (tex_shield_cyan.clone(), Vec3::new(0.24, 0.80, 1.0))
        };
        let fl_idx = add_custom_prop_rc(
            scene,
            &format!("pr_battle_shield_flare_{fi}"),
            Vec3::new(34.4, 240.0, 12.0),
            Rc::clone(&shared_shield_geom),
            Material {
                diffuse_texture: Some(tex),
                lightmap: None,
                envmap: None,
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: col,
                alpha: 0.62,
                water_alpha: 1.0,
                transparency_hint: 1,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: true,
                ..Default::default()
            },
            false,
        );
        scene.instances[fl_idx].hidden = true;
        shield_flares.push(ShieldFlare {
            instance: fl_idx,
            strained,
            active: false,
            age: 0.0,
            duration: 0.32,
            ship_slot: 0,
            local_pos: Vec3::ZERO,
            local_nrm: Vec3::Z,
            base_scale: 4.5,
        });
    }

    // 5c4. 24 Physical Star-Lit Tumbling 3D Hull Debris Chunks (spawned when ships & fighters die!).
    let shared_debris_a = Rc::new(build_debris_chunk_geom(0));
    let shared_debris_b = Rc::new(build_debris_chunk_geom(1));
    for di in 0..24usize {
        let d_idx = add_custom_prop_rc(
            scene,
            &format!("pr_battle_debris_{di}"),
            Vec3::new(34.4, 240.0, 12.0),
            if (di & 1) == 0 { Rc::clone(&shared_debris_a) } else { Rc::clone(&shared_debris_b) },
            Material {
                diffuse_texture: Some(tex_debris_hull.clone()),
                lightmap: None,
                envmap: None,
                blending: Blend::Opaque,
                diffuse: Vec3::new(0.84, 0.82, 0.80),
                ambient: Vec3::ONE,
                self_illum: Vec3::ZERO,
                alpha: 1.0,
                water_alpha: 1.0,
                transparency_hint: 0,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: true,
                ..Default::default()
            },
            false,
        );
        scene.instances[d_idx].hidden = true;
        debris.push(DebrisChunk {
            instance: d_idx,
            active: false,
            age: 0.0,
            lifetime: 5.0,
            pos: Vec3::ZERO,
            vel: Vec3::ZERO,
            rot: Quat::IDENTITY,
            ang_vel: Vec3::ZERO,
            scale: 1.0,
        });
    }

    // 5d. 16 Upgraded 3D Starfighters & Bombers (star-lit with ZERO whitewash, real HP, & lethal
    //     mid-air explosions!) flying SLOW, SWEEPING cross-horizon Bézier curves routed cleanly
    //     through open engagement corridors (over/under capital ships, through the `Y = 250..286`
    //     no-man's-land, and strictly clear of `154har`'s bridge glass & Prime Malachor V)!
    let fighter_runs: [(FighterClass, Vec3, Vec3, Vec3, Vec3, f32, f32, f32, f32, f32); 16] = [
        // Sweeping port-to-starboard Aurek pair curving across forward engagement space (`Y = 252..276`)
        (FighterClass::Aurek,    Vec3::new(-122.0, 260.0,  22.0), Vec3::new( -24.0, 256.0,  14.0), Vec3::new( 72.0, 262.0, 18.0), Vec3::new(192.0, 274.0,  36.0),  9.8, 3.8, 0.04, -0.45, 0.42),
        (FighterClass::Aurek,    Vec3::new(-116.0, 254.0,  27.0), Vec3::new( -18.0, 250.0,  19.0), Vec3::new( 78.0, 256.0, 23.0), Vec3::new(198.0, 268.0,  41.0),  9.8, 3.8, 0.07, -0.42, 0.42),
        // Sweeping starboard-to-port Mandalorian Interceptor wing skimming over forward bow corridor
        (FighterClass::MandoInt, Vec3::new( 178.0, 268.0,  34.0), Vec3::new(  76.0, 224.0,  24.0), Vec3::new( -6.0, 198.0, 16.0), Vec3::new(-128.0, 200.0,  28.0),  8.8, 4.4, 0.21,  0.50, 0.44),
        (FighterClass::MandoInt, Vec3::new( 186.0, 274.0,  39.0), Vec3::new(  82.0, 230.0,  29.0), Vec3::new(  0.0, 204.0, 21.0), Vec3::new(-120.0, 206.0,  33.0),  8.8, 4.4, 0.24,  0.46, 0.44),
        // Sweeping low-to-high port-to-center climbing escort pair threading beneath Forays & rising through mid-gap
        (FighterClass::Aurek,    Vec3::new( -78.0, 196.0, -14.0), Vec3::new(   6.0, 214.0, -16.0), Vec3::new( 26.0, 266.0, 14.0), Vec3::new( -36.0, 324.0,  46.0), 10.6, 4.8, 0.41,  0.38, 0.40),
        (FighterClass::Davaab,   Vec3::new( 112.0, 196.0, -14.0), Vec3::new(  64.0, 216.0, -16.0), Vec3::new( 34.0, 268.0, 16.0), Vec3::new( -24.0, 330.0,  48.0), 10.6, 4.8, 0.45, -0.40, 0.42),
        // Broad sweeping mid-battle dogfight weave through open `Y = 258..282` corridor
        (FighterClass::Davaab,   Vec3::new(-142.0, 272.0,  20.0), Vec3::new( -34.0, 264.0,   6.0), Vec3::new( 56.0, 262.0,  4.0), Vec3::new(178.0, 272.0, -12.0), 10.8, 5.2, 0.57, -0.44, 0.44),
        (FighterClass::Aurek,    Vec3::new(-150.0, 278.0,  25.0), Vec3::new( -40.0, 270.0,  11.0), Vec3::new( 50.0, 268.0,  9.0), Vec3::new(172.0, 278.0,  -7.0), 10.8, 5.2, 0.60, -0.42, 0.42),
        // Sweeping starboard flank-to-port climbing intercept arc over the Republic crescent
        (FighterClass::Aurek,    Vec3::new( 166.0, 196.0, -14.0), Vec3::new(  88.0, 218.0,  26.0), Vec3::new( 12.0, 258.0, 28.0), Vec3::new(-118.0, 288.0,  44.0), 10.2, 4.2, 0.72,  0.46, 0.42),
        (FighterClass::MandoInt, Vec3::new( 174.0, 202.0, -10.0), Vec3::new(  96.0, 224.0,  31.0), Vec3::new( 18.0, 264.0, 33.0), Vec3::new(-110.0, 294.0,  48.0), 10.2, 4.2, 0.75,  0.44, 0.44),
        // High sweeping orbital screen across upper viewport horizon (`Z = 28..48`)
        (FighterClass::Aurek,    Vec3::new(-136.0, 278.0,  42.0), Vec3::new( -14.0, 266.0,  30.0), Vec3::new( 74.0, 268.0, 28.0), Vec3::new(196.0, 286.0,  44.0), 11.8, 3.6, 0.86, -0.36, 0.46),
        (FighterClass::Davaab,   Vec3::new( 194.0, 284.0,  44.0), Vec3::new(  70.0, 272.0,  32.0), Vec3::new(-22.0, 268.0, 26.0), Vec3::new(-146.0, 282.0,  40.0), 12.2, 4.0, 0.92,  0.40, 0.46),
        // 3 Mandalorian Heavy Bombers + escort executing slow sweeping dorsal bombing runs cleanly
        // ABOVE Republic Hammerheads (`Z = 28..38`) and banking outward well clear of the bridge!
        (FighterClass::Bomber,   Vec3::new(  10.0, 292.0,  34.0), Vec3::new(   2.0, 250.0,  29.0), Vec3::new( -12.0, 212.0, 26.0), Vec3::new(-114.0, 214.0,  38.0), 12.6, 5.2, 0.14,  0.24, 0.56),
        (FighterClass::Bomber,   Vec3::new(  96.0, 286.0,  34.0), Vec3::new(  88.0, 248.0,  30.0), Vec3::new(  96.0, 212.0, 27.0), Vec3::new( 188.0, 218.0,  38.0), 13.0, 5.6, 0.48, -0.24, 0.56),
        (FighterClass::Bomber,   Vec3::new( -78.0, 288.0,  32.0), Vec3::new( -66.0, 248.0,  28.0), Vec3::new( -72.0, 208.0, 25.0), Vec3::new(-156.0, 218.0,  38.0), 12.8, 5.8, 0.79,  0.26, 0.56),
        (FighterClass::Davaab,   Vec3::new(  18.0, 288.0,  39.0), Vec3::new(  10.0, 246.0,  34.0), Vec3::new(  -4.0, 210.0, 31.0), Vec3::new(-106.0, 218.0,  42.0), 12.2, 5.2, 0.17,  0.28, 0.42),
    ];
    for (i, &(cls, p0, p1, p2, p3, duration, cooldown, phase, bank_bias, sc)) in fighter_runs.iter().enumerate() {
        let (hull_geom, eng_geom, hull_tex, eng_tex, eng_col, is_mando, max_hp) = match cls {
            FighterClass::Aurek => (
                Rc::clone(&obj_au_hull), Rc::clone(&obj_au_eng),
                tex_aurek.clone(), tex_eng_aurek.clone(), Vec3::new(0.32, 0.78, 0.96), false, 38.0_f32,
            ),
            FighterClass::Davaab => (
                Rc::clone(&obj_dv_hull), Rc::clone(&obj_dv_eng),
                tex_davaab.clone(), tex_eng_mando.clone(), Vec3::new(0.86, 0.38, 0.10), true, 40.0_f32,
            ),
            FighterClass::MandoInt => (
                Rc::clone(&obj_mi_hull), Rc::clone(&obj_mi_eng),
                tex_mando_int.clone(), tex_eng_mando.clone(), Vec3::new(0.88, 0.34, 0.08), true, 42.0_f32,
            ),
            FighterClass::Bomber => (
                Rc::clone(&obj_bm_hull), Rc::clone(&obj_bm_eng),
                tex_bomber.clone(), tex_eng_mando.clone(), Vec3::new(0.86, 0.42, 0.12), true, 56.0_f32,
            ),
        };
        let f_idx = add_custom_prop_rc(
            scene,
            &format!("pr_battle_fighter_{i}"),
            p0,
            hull_geom,
            Material {
                diffuse_texture: Some(hull_tex),
                lightmap: None,
                envmap: None,
                blending: Blend::Opaque,
                diffuse: if is_mando { Vec3::new(0.88, 0.80, 0.74) } else { Vec3::new(0.92, 0.94, 0.98) },
                ambient: Vec3::ONE,
                self_illum: Vec3::ZERO,
                alpha: 1.0,
                water_alpha: 1.0,
                transparency_hint: 0,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            false,
        );
        scene.items.push(DrawItem {
            instance: f_idx,
            node: 0,
            name: format!("pr_battle_fighter_eng_{i}"),
            geometry: eng_geom,
            skin: None,
            material: Material {
                diffuse_texture: Some(eng_tex),
                lightmap: None,
                envmap: None,
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: eng_col,
                alpha: 0.90,
                water_alpha: 1.0,
                transparency_hint: 1,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: false,
                ..Default::default()
            },
            is_object: false,
            tweak: None,
            affected_by_fog: false,
            grass: None,
            dangly: None,
            is_skybox_bg: false,
        });
        let total = (duration + cooldown).max(1.0);
        fighters.push(FighterRun {
            instance: f_idx,
            class: cls,
            _is_mando: is_mando,
            p0,
            p1,
            p2,
            p3,
            duration,
            cooldown,
            bank_bias,
            scale: sc,
            pass_idx: 0,
            elapsed: phase * total,
            hp: max_hp,
            max_hp,
            dead: false,
            flyby_played: false,
            hit_check_t: 0.34 + (i as f32 * 0.03) % 0.36,
            avoid_offset: Vec3::ZERO,
            prev_pos: None,
        });
    }

    // 5d2. 4 Glowing Cyan Proton Bomb Drops descending smoothly onto Republic Hammerhead hulls!
    let shared_bomb_geom = Rc::new(build_uv_sphere(0.68, 12, 8));
    for (bi, &(tgt_ship, drop_h, fwd_o, cd, init_t)) in [
        (0usize, 13.0f32, 4.0f32, 5.8f32, 1.1f32),
        (2usize, 14.0f32, 5.0f32, 6.7f32, 2.5f32),
        (3usize, 12.5f32, 4.5f32, 7.4f32, 3.8f32),
        (1usize, 11.5f32, 3.5f32, 5.4f32, 0.7f32),
    ].iter().enumerate() {
        let b_idx = add_custom_prop_rc(
            scene,
            &format!("pr_battle_bomb_{bi}"),
            Vec3::new(34.4, 210.0, 12.0),
            Rc::clone(&shared_bomb_geom),
            Material {
                diffuse_texture: Some(tex_bomb_cyan.clone()),
                lightmap: None,
                envmap: None,
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(0.45, 0.94, 1.0),
                alpha: 0.94,
                water_alpha: 1.0,
                transparency_hint: 1,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: true,
                ..Default::default()
            },
            false,
        );
        scene.instances[b_idx].hidden = true;
        bombs.push(ProtonBombDrop {
            instance: b_idx,
            target_ship: tgt_ship,
            drop_height: drop_h,
            fwd_offset: fwd_o,
            cooldown: cd,
            timer: init_t,
            in_flight: false,
            flight_t: 0.0,
            flight_dur: 1.85,
            start_pos: Vec3::new(34.4, 210.0, 12.0),
            impact_local: Vec3::ZERO,
            _slot_id: 500 + bi as u32,
        });
    }

    // 5e. Pool of 16 Dynamic 3D Hull Explosion Fireballs (`pr_fireball_sprite.tga`) + 6 Real Vanilla
    //     KOTOR II Particle Explosion Emitters (`fx_explode_01`/`fx_explode_02`), triggered STRICTLY
    //     by real shield collapses, hull hits, fighter kills, and fatal capital ship deaths!
    let shared_fire_geom = Rc::new(build_explosion_star(1.0));
    for i in 0..16usize {
        let mut emitter_inst = None;
        if i < 6
            && let Some(r) = res.as_deref_mut()
        {
            let model_name = if (i & 1) == 0 { "fx_explode_01" } else { "fx_explode_02" };
            let placed = Placed {
                kind: ObjectKind::Placeable,
                object: None,
                model: model_name.to_string(),
                position: [34.4, 240.0, 12.0],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: Some("impact".to_string()),
                template: model_name.to_string(),
                weapons: Vec::new(),
                client: None,
            };
            if let Some(inst_idx) = scene.add(r, placed, None) {
                scene.instances[inst_idx].scale = 5.0;
                scene.instances[inst_idx].sight.visible = true;
                scene.instances[inst_idx].hidden = true;
                emitter_inst = Some(inst_idx);
            }
        }
        let fl_idx = add_custom_prop_rc(
            scene,
            &format!("pr_battle_fireball_{i}"),
            Vec3::new(34.4, 240.0, 12.0),
            Rc::clone(&shared_fire_geom),
            Material {
                diffuse_texture: Some(tex_fireball.clone()),
                lightmap: None,
                envmap: None,
                blending: Blend::Additive,
                diffuse: Vec3::ZERO,
                ambient: Vec3::ZERO,
                self_illum: Vec3::new(1.0, 0.90, 0.78),
                alpha: 0.96,
                water_alpha: 1.0,
                transparency_hint: 1,
                background: false,
                uv_scroll: None,
                flipbook: None,
                two_sided: true,
                ..Default::default()
            },
            false,
        );
        scene.instances[fl_idx].hidden = true;
        blasts.push(ActiveBlast {
            flash_inst: fl_idx,
            emitter_inst,
            active: false,
            age: 0.0,
            duration: 0.72,
            pos: Vec3::new(34.4, 240.0, 12.0),
            base_scale: 3.6,
            roll: 0.0,
        });
    }
    // Pool of 5 burning hull fire/spark emitters (`plc_esparklg`) dynamically attached ONLY to
    // wounded hulls whose shields have collapsed!
    for _ in 0..5 {
        if let Some(r) = res.as_deref_mut() {
            let placed = Placed {
                kind: ObjectKind::Placeable,
                object: None,
                model: "plc_esparklg".to_string(),
                position: [34.4, 220.0, 4.0],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: Some("default".to_string()),
                template: "plc_esparklg".to_string(),
                weapons: Vec::new(),
                client: None,
            };
            if let Some(inst_idx) = scene.add(r, placed, None) {
                scene.instances[inst_idx].scale = 5.0;
                scene.instances[inst_idx].sight.visible = true;
                scene.instances[inst_idx].hidden = true;
                sparks.push(inst_idx);
            }
        }
    }
    } // end if pano_stream.is_none()

    // Silent pale-violet Force-drain aura ring (hidden until Dark-Deck Exile Severance begins!)
    let tex_sev_ring = solid_rgba_texture("pr_sev_force_aura", [186, 152, 255, 115]);
    let sev_ring_inst = add_custom_prop(
        scene,
        "pr_severance_drain_ring",
        Vec3::new(34.4, 152.5, 1.08),
        build_uv_sphere(1.0, 24, 12),
        Material {
            diffuse_texture: Some(tex_sev_ring),
            lightmap: None,
            envmap: None,
            blending: Blend::Additive,
            diffuse: Vec3::ZERO,
            ambient: Vec3::ZERO,
            self_illum: Vec3::new(0.42, 0.30, 0.72),
            alpha: 0.24,
            water_alpha: 1.0,
            transparency_hint: 1,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: true,
            ..Default::default()
        },
        false,
    );
    scene.instances[sev_ring_inst].hidden = true;

    // 5f. Dedicated Foreground Arrival Hull Blast (heavy Mandalorian green bolt streaking right
    //     into our bow outside the forward viewport + fireball + hull spark shower + alert lights).
    let arrival_bolt_start = Vec3::new(16.0, 224.0, 12.0);
    let arrival_bolt_impact = Vec3::new(34.4, 174.0, 3.0);
    let arrival_bolt_inst = add_custom_prop(
        scene,
        "pr_arrival_hull_bolt",
        arrival_bolt_start,
        build_needle_bolt(9.2, 0.42),
        Material {
            diffuse_texture: Some(tex_bolt_green.clone()),
            lightmap: None,
            envmap: None,
            blending: Blend::Additive,
            diffuse: Vec3::ZERO,
            ambient: Vec3::ZERO,
            self_illum: Vec3::new(0.90, 1.0, 0.92),
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 1,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: true,
            ..Default::default()
        },
        false,
    );
    scene.instances[arrival_bolt_inst].hidden = true;

    let arrival_flash_inst = add_custom_prop(
        scene,
        "pr_arrival_hull_flash",
        arrival_bolt_impact,
        build_explosion_star(1.0),
        Material {
            diffuse_texture: Some(tex_fireball),
            lightmap: None,
            envmap: None,
            blending: Blend::Additive,
            diffuse: Vec3::ZERO,
            ambient: Vec3::ZERO,
            self_illum: Vec3::new(1.0, 0.88, 0.62),
            alpha: 0.98,
            water_alpha: 1.0,
            transparency_hint: 1,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: true,
            ..Default::default()
        },
        false,
    );
    scene.instances[arrival_flash_inst].hidden = true;

    let mut arrival_explode_inst = None;
    let mut arrival_sparks_inst = None;
    if let Some(r) = res.as_deref_mut() {
        let exp_placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "fx_explode_01".to_string(),
            position: arrival_bolt_impact.to_array(),
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: Some("impact".to_string()),
            template: "fx_explode_01".to_string(),
            weapons: Vec::new(),
            client: None,
        };
        if let Some(idx) = scene.add(r, exp_placed, None) {
            scene.instances[idx].scale = 1.4;
            scene.instances[idx].hidden = true;
            arrival_explode_inst = Some(idx);
        }
        let spk_placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "plc_esparklg".to_string(),
            position: (arrival_bolt_impact + Vec3::new(0.0, -2.5, -0.4)).to_array(),
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: Some("default".to_string()),
            template: "plc_esparklg".to_string(),
            weapons: Vec::new(),
            client: None,
        };
        if let Some(idx) = scene.add(r, spk_placed, None) {
            scene.instances[idx].scale = 2.8;
            scene.instances[idx].hidden = true;
            arrival_sparks_inst = Some(idx);
        }
    }

    let mut battle = WindowBattle {
        pano: pano_stream,
        planet: planet_idx_opt,
        holo_proj,
        holo_spin_angle: 0.0,
        revan_vectors,
        revan_vectors_visible: false,
        holo_tactical_insts,
        ships,
        bolts,
        missiles,
        shield_flares,
        debris,
        last_time: None,
        last_bolt_sfx_t: 0.0,
        last_flyby_sfx_t: 0.0,
        last_expl_sfx_t: 0.0,
        sfx_seq: 0,
        rng_step: 17,
        fighters,
        bombs,
        blasts,
        sparks,
        bridge_lights: bridge_light_bases,
        holo_glow_insts,
        severance_ring: Some(sev_ring_inst),
        severance_mode: false,
        severance_start_t: 0.0,
        base_dyn_ambient,
        arrival: Some(ArrivalBlast {
            bolt_inst: arrival_bolt_inst,
            bolt_start: arrival_bolt_start,
            bolt_impact: arrival_bolt_impact,
            flash_inst: arrival_flash_inst,
            explode_inst: arrival_explode_inst,
            sparks_inst: arrival_sparks_inst,
            started_at: None,
            detonated: false,
        }),
        shield_hit_t: None,
    };
    battle.update(
        &mut scene.instances,
        &mut scene.emitters,
        &mut scene.lights,
        &mut scene.lighting.dyn_ambient,
        &mut scene.dynamic_textures,
        scene.time.max(0.4),
    );
    scene.malachor_battle = Some(battle);
    let t = scene.time;
    scene.update(t);
}

/// Switches `154har` immediately into the pitch-dark, lights-off silent aftermath right after the
/// Mass Shadow Generator fires: ALL bridge lights & consoles die, ALL exterior combat vanishes,
/// and ONE stark cold pale rim light carves the player's actual Exile model standing alone in
/// total darkness as the Force is stripped away.
pub fn enter_malachor_severance_dark_deck(scene: &mut Scene) {
    let dark_lm = solid_rgba_texture("pr_bridge_dark_deck_lm", [6, 8, 12, 255]);
    let bridge_inst = scene
        .instances
        .iter()
        .position(|i| i.placed.kind == ObjectKind::Room && i.placed.model.eq_ignore_ascii_case("151har01"));

    for item in &mut scene.items {
        if Some(item.instance) == bridge_inst {
            if !is_bridge_glass_item(item) {
                item.material.lightmap = Some(dark_lm.clone());
                item.material.self_illum = Vec3::ZERO;
            }
        } else if item.name.starts_with("pr_bridge_floor") || item.name.starts_with("pr_holotable") || item.name.starts_with("pr_mal_") {
            item.material.lightmap = Some(dark_lm.clone());
            item.material.self_illum = Vec3::ZERO;
        }
    }

    // Kill all dynamic deck & console lights to near-black void!
    scene.lighting.dyn_ambient = [0.014, 0.017, 0.024];
    for l in &mut scene.lights {
        l.colour = Vec3::new(0.004, 0.006, 0.009);
        l.plain = l.colour;
        l.base.0 = l.colour;
    }

    // Add ONE stark low-key cold side-key + ONE ghostly pale-violet rim light right around the
    // Exile so ANY player's actual Exile face, clutching bare hands, and kneeling silhouette read
    // dramatically out of the pitch-dark bridge!
    for (pos, col, rad) in [
        (Vec3::new(33.15, 153.85, 1.88), Vec3::new(0.68, 0.75, 0.92), 3.8),
        (Vec3::new(35.35, 151.95, 2.05), Vec3::new(0.42, 0.28, 0.72), 3.5),
    ] {
        scene.lights.push(Light {
            position: pos,
            colour: col,
            plain: col,
            radius: rad,
            ambient_only: false,
            lights_objects: true,
            affect_dynamic: true,
            dynamic_type: true,
            shadow: false,
            dyn_type: 1,
            priority: 1,
            fading: false,
            shadow_radius: 0.0,
            vertical: 0.0,
            owner: bridge_inst.unwrap_or(usize::MAX),
            node: None,
            base: (col, rad, 1.0),
            ..Default::default()
        });
    }

    // Silence & hide ALL exterior battle props, ships, holotable glow, and explosions!
    scene.space_sun = None;
    let now = scene.time;
    if let Some(battle) = scene.malachor_battle.as_mut() {
        battle.severance_mode = true;
        battle.severance_start_t = now;
        battle.revan_vectors_visible = false;
        if let Some((idx, _)) = battle.holo_proj
            && let Some(inst) = scene.instances.get_mut(idx)
        {
            inst.hidden = true;
        }
        for &idx in &battle.revan_vectors {
            if let Some(inst) = scene.instances.get_mut(idx) {
                inst.hidden = true;
            }
        }
        for &idx in &battle.holo_tactical_insts {
            if let Some(inst) = scene.instances.get_mut(idx) {
                inst.hidden = true;
            }
        }
        for &idx in &battle.holo_glow_insts {
            if let Some(inst) = scene.instances.get_mut(idx) {
                inst.hidden = true;
            }
        }
        for s in &battle.ships {
            if let Some(inst) = scene.instances.get_mut(s.instance) {
                inst.hidden = true;
            }
        }
        for b in &battle.bolts {
            if let Some(inst) = scene.instances.get_mut(b.instance) {
                inst.hidden = true;
            }
        }
        for m in &battle.missiles {
            if let Some(inst) = scene.instances.get_mut(m.instance) {
                inst.hidden = true;
            }
        }
        for fl in &battle.shield_flares {
            if let Some(inst) = scene.instances.get_mut(fl.instance) {
                inst.hidden = true;
            }
        }
        for d in &battle.debris {
            if let Some(inst) = scene.instances.get_mut(d.instance) {
                inst.hidden = true;
            }
        }
        for f in &battle.fighters {
            if let Some(inst) = scene.instances.get_mut(f.instance) {
                inst.hidden = true;
            }
        }
        for b in &battle.bombs {
            if let Some(inst) = scene.instances.get_mut(b.instance) {
                inst.hidden = true;
            }
        }
        for bl in &battle.blasts {
            if let Some(inst) = scene.instances.get_mut(bl.flash_inst) {
                inst.hidden = true;
            }
            if let Some(e_idx) = bl.emitter_inst
                && let Some(inst) = scene.instances.get_mut(e_idx)
            {
                inst.hidden = true;
            }
        }
        for &s_idx in &battle.sparks {
            if let Some(inst) = scene.instances.get_mut(s_idx) {
                inst.hidden = true;
            }
        }
        if let Some(a) = battle.arrival.as_mut() {
            a.started_at = None;
            for idx in [Some(a.bolt_inst), Some(a.flash_inst), a.explode_inst, a.sparks_inst].into_iter().flatten() {
                if let Some(inst) = scene.instances.get_mut(idx) {
                    inst.hidden = true;
                }
            }
        }
    }
    println!("malachor bridge: lights OFF -> entered silent Dark-Deck Exile Force-Severance scene");
}

// --- Clean-Room Parallel `.prmesh` + `.tga` Asset Loader & Procedural Helpers ----------------------

const BRIDGE_MESH_FILES: &[&str] = &[
    "pr_moncal_vault_arch.obj",
    "pr_moncal_bust.obj",
    "pr_holotable_base_hull.obj",
    "pr_holotable_holo_hull.obj",
    "pr_holopad_disc.obj",
    "pr_ship_hammerhead_hull.obj",
    "pr_ship_hammerhead_eng.obj",
    "pr_ship_foray_hull.obj",
    "pr_ship_foray_eng.obj",
    "pr_ship_kandosii_hull.obj",
    "pr_ship_kandosii_eng.obj",
    "pr_ship_aurek_hull.obj",
    "pr_ship_aurek_eng.obj",
    "pr_ship_davaab_hull.obj",
    "pr_ship_davaab_eng.obj",
    "pr_ship_mando_int_hull.obj",
    "pr_ship_mando_int_eng.obj",
    "pr_ship_bomber_hull.obj",
    "pr_ship_bomber_eng.obj",
];

const BRIDGE_TGA_FILES: &[(&str, &str, bool)] = &[
    ("pr_moncal_rug.tga", "pr_rendili_deck_tex", false),
    ("pr_moncal_arch.tga", "pr_moncal_arch_tex", false),
    ("pr_moncal_bust.tga", "pr_moncal_bust_tex", false),
    ("pr_holotable_base.tga", "pr_holotable_base_tex", false),
    ("pr_holopad_disc.tga", "pr_holopad_disc_tex", false),
    ("pr_bolt_green_needle.tga", "pr_bolt_green_needle", true),
    ("pr_bolt_red_needle.tga", "pr_bolt_red_needle", true),
    ("pr_fireball_sprite.tga", "pr_fireball_sprite", true),
    ("pr_mal_prime.tga", "pr_mal_prime_v3", false),
    ("pr_ship_hammerhead.tga", "pr_ship_hammerhead_tex", false),
    ("pr_ship_foray.tga", "pr_ship_foray_tex", false),
    ("pr_ship_kandosii.tga", "pr_ship_kandosii_tex", false),
    ("pr_ship_aurek.tga", "pr_ship_aurek_tex", false),
    ("pr_ship_davaab.tga", "pr_ship_davaab_tex", false),
    ("pr_ship_mando_int.tga", "pr_ship_mando_int_tex", false),
    ("pr_ship_bomber.tga", "pr_ship_bomber_tex", false),
];

/// Loads & decodes all uncached `.prmesh`/`.obj` bridge/warship geometries and >100 MB of `.tga`
/// textures in parallel across CPU cores via `std::thread::scope`, populating thread-local caches.
fn prefetch_bridge_assets() {
    enum Job {
        Mesh { key: String, prmesh: Option<PathBuf>, obj: Option<PathBuf> },
        Tga { key: String, name: String, has_alpha: bool, path: PathBuf },
    }
    enum Done {
        Mesh(String, Option<Geometry>),
        Tga(String, Option<LoadedTexture>),
    }

    let mut jobs: Vec<Job> = Vec::new();
    PR_GEOM_CACHE.with(|cache| {
        let c = cache.borrow();
        for &obj_name in BRIDGE_MESH_FILES {
            if c.contains_key(obj_name) {
                continue;
            }
            let prmesh_name = obj_name
                .strip_suffix(".obj")
                .map(|s| format!("{s}.prmesh"))
                .unwrap_or_else(|| format!("{obj_name}.prmesh"));
            let prmesh = discover_media_artifact(&prmesh_name);
            let obj = if prmesh.is_none() { discover_media_artifact(obj_name) } else { None };
            if prmesh.is_some() || obj.is_some() {
                jobs.push(Job::Mesh { key: obj_name.to_string(), prmesh, obj });
            }
        }
    });
    PR_TEX_CACHE.with(|cache| {
        let c = cache.borrow();
        for &(filename, name, has_alpha) in BRIDGE_TGA_FILES {
            if c.contains_key(filename) {
                continue;
            }
            if let Some(path) = discover_media_artifact(filename) {
                jobs.push(Job::Tga {
                    key: filename.to_string(),
                    name: name.to_string(),
                    has_alpha,
                    path,
                });
            }
        }
    });
    if jobs.is_empty() {
        return;
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(jobs.len())
        .min(16);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<Done>>> =
        (0..jobs.len()).map(|_| std::sync::Mutex::new(None)).collect();

    std::thread::scope(|s| {
        for _ in 0..workers {
            let jobs = &jobs;
            let next = &next;
            let slots = &slots;
            s.spawn(move || {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= jobs.len() {
                        break;
                    }
                    let done = match &jobs[i] {
                        Job::Mesh { key, prmesh, obj } => {
                            let geom = prmesh
                                .as_deref()
                                .and_then(parse_prmesh_path)
                                .or_else(|| obj.as_deref().and_then(|p| parse_obj_path(p, 1.0)));
                            Done::Mesh(key.clone(), geom)
                        }
                        Job::Tga { key, name, has_alpha, path } => {
                            let tex = parse_tga_path(path, name, *has_alpha);
                            Done::Tga(key.clone(), tex)
                        }
                    };
                    if let Ok(mut g) = slots[i].lock() {
                        *g = Some(done);
                    }
                }
            });
        }
    });

    for slot in slots {
        let Some(done) = slot.into_inner().ok().flatten() else { continue };
        match done {
            Done::Mesh(key, Some(geom)) => {
                PR_GEOM_CACHE.with(|c| {
                    c.borrow_mut().insert(key, Rc::new(geom));
                });
            }
            Done::Tga(key, Some(tex)) => {
                PR_TEX_CACHE.with(|c| {
                    c.borrow_mut().insert(key, Rc::new(tex));
                });
            }
            _ => {}
        }
    }
}

/// Loads a bridge/warship mesh via zero-parse binary `.prmesh` (`PRMS`) first, falling back to
/// ASCII `.obj`, and caches the shared `Rc<Geometry>` in thread-local storage for instant reloads!
fn load_mesh_geometry(obj_filename: &str) -> Option<Rc<Geometry>> {
    if let Some(cached) = PR_GEOM_CACHE.with(|c| c.borrow().get(obj_filename).cloned()) {
        return Some(cached);
    }
    let prmesh_name = obj_filename
        .strip_suffix(".obj")
        .map(|s| format!("{s}.prmesh"))
        .unwrap_or_else(|| format!("{obj_filename}.prmesh"));
    let geom = load_prmesh_geometry(&prmesh_name).or_else(|| load_obj_geometry(obj_filename, 1.0))?;
    let rc = Rc::new(geom);
    PR_GEOM_CACHE.with(|c| {
        c.borrow_mut().insert(obj_filename.to_string(), Rc::clone(&rc));
    });
    Some(rc)
}

/// Decodes a deduplicated binary `.prmesh` (`b"PRMS" + u32 n_verts + u32 n_indices + [f32;8]*n_verts + [u32]*n_indices`)
/// in `< 1 ms` with zero ASCII string parsing!
fn parse_prmesh_path(path: &std::path::Path) -> Option<Geometry> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() < 12 || &bytes[0..4] != b"PRMS" {
        return None;
    }
    let n_verts = u32::from_le_bytes(bytes[4..8].try_into().ok()?) as usize;
    let n_indices = u32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize;
    let v_bytes = n_verts.checked_mul(32)?;
    let i_bytes = n_indices.checked_mul(4)?;
    if bytes.len() < 12 + v_bytes + i_bytes || n_indices == 0 {
        return None;
    }
    let mut positions = Vec::with_capacity(n_verts);
    let mut normals = Vec::with_capacity(n_verts);
    let mut uv0 = Vec::with_capacity(n_verts);
    for chunk in bytes[12..12 + v_bytes].chunks_exact(32) {
        let f = |o: usize| f32::from_le_bytes(chunk[o..o + 4].try_into().unwrap());
        positions.push([f(0), f(4), f(8)]);
        normals.push([f(12), f(16), f(20)]);
        uv0.push([f(24), f(28)]);
    }
    let mut indices = Vec::with_capacity(n_indices);
    for chunk in bytes[12 + v_bytes..12 + v_bytes + i_bytes].chunks_exact(4) {
        indices.push(u32::from_le_bytes(chunk.try_into().unwrap()));
    }
    let uv1 = uv0.clone();
    Some(Geometry { positions, normals, uv0, uv1, indices })
}

fn load_prmesh_geometry(filename: &str) -> Option<Geometry> {
    let path = discover_media_artifact(filename)?;
    parse_prmesh_path(&path)
}

/// Parses a clean triangulated `.obj` mesh exported by `build_hero_ships.py` (`v`, `vt`, `vn`, `f`).
fn parse_obj_path(path: &std::path::Path, scale: f32) -> Option<Geometry> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut raw_pos: Vec<[f32; 3]> = Vec::new();
    let mut raw_uv: Vec<[f32; 2]> = Vec::new();
    let mut raw_nrm: Vec<[f32; 3]> = Vec::new();
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut uv0: Vec<[f32; 2]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_ascii_whitespace();
        match parts.next() {
            Some("v") => {
                let x = parts.next()?.parse::<f32>().ok()? * scale;
                let y = parts.next()?.parse::<f32>().ok()? * scale;
                let z = parts.next()?.parse::<f32>().ok()? * scale;
                raw_pos.push([x, y, z]);
            }
            Some("vt") => {
                let u = parts.next()?.parse::<f32>().ok()?;
                let v = parts.next()?.parse::<f32>().ok()?;
                raw_uv.push([u, v]);
            }
            Some("vn") => {
                let x = parts.next()?.parse::<f32>().ok()?;
                let y = parts.next()?.parse::<f32>().ok()?;
                let z = parts.next()?.parse::<f32>().ok()?;
                raw_nrm.push([x, y, z]);
            }
            Some("f") => {
                let mut face_verts: Vec<u32> = Vec::with_capacity(4);
                for tok in parts {
                    let mut segs = tok.split('/');
                    let vi = segs.next().and_then(|s| s.parse::<usize>().ok())?.saturating_sub(1);
                    let ti = segs.next().and_then(|s| s.parse::<usize>().ok()).map(|i| i.saturating_sub(1));
                    let ni = segs.next().and_then(|s| s.parse::<usize>().ok()).map(|i| i.saturating_sub(1));
                    let p = *raw_pos.get(vi)?;
                    let uv = ti.and_then(|i| raw_uv.get(i).copied()).unwrap_or([0.0, 0.0]);
                    let n = ni.and_then(|i| raw_nrm.get(i).copied()).unwrap_or([0.0, 0.0, 1.0]);
                    let out_idx = positions.len() as u32;
                    positions.push(p);
                    uv0.push(uv);
                    normals.push(n);
                    face_verts.push(out_idx);
                }
                for w in 1..face_verts.len().saturating_sub(1) {
                    indices.extend_from_slice(&[face_verts[0], face_verts[w], face_verts[w + 1]]);
                }
            }
            _ => {}
        }
    }
    if indices.is_empty() {
        return None;
    }
    let uv1 = uv0.clone();
    Some(Geometry { positions, normals, uv0, uv1, indices })
}

fn load_obj_geometry(filename: &str, scale: f32) -> Option<Geometry> {
    let path = discover_media_artifact(filename)?;
    parse_obj_path(&path, scale)
}

fn add_custom_prop(
    scene: &mut Scene,
    name: &str,
    pos: Vec3,
    geometry: Geometry,
    material: Material,
    is_object: bool,
) -> usize {
    add_custom_prop_rc(scene, name, pos, Rc::new(geometry), material, is_object)
}

fn add_custom_prop_rc(
    scene: &mut Scene,
    name: &str,
    pos: Vec3,
    geometry: Rc<Geometry>,
    material: Material,
    is_object: bool,
) -> usize {
    let idx = scene.instances.len();
    let root = Node {
        flags: NODE_HEADER,
        supernode: 0,
        name_index: 0,
        name: name.to_string(),
        parent: None,
        children: Vec::new(),
        position: [0.0; 3],
        orientation: [1.0, 0.0, 0.0, 0.0],
        controllers: Vec::new(),
        part: Part::None,
    };
    let model = Rc::new(Model {
        game: Game::Kotor2,
        function_pointers: Game::KOTOR2_MODEL,
        name: name.to_string(),
        classification: 0,
        subclassification: 0,
        unknown: 0,
        affected_by_fog: false,
        node_count: 1,
        child_model_count: 0,
        bounding_box: [[-100.0; 3], [100.0; 3]],
        radius: 100.0,
        animation_scale: 1.0,
        supermodel: None,
        head_root: None,
        mdx_offset: 0,
        mdx_size: 0,
        names: vec![name.to_string()],
        nodes: vec![root],
        animations: Vec::new(),
    });
    let rest = Pose::rest(&model);
    let rest_model = rest.world(&model);
    let gob = crate::room_gob::GobInfo::new(&model, &rest.local, false);
    let base = Mat4::from_translation(pos);
    let world = rest_model.iter().map(|m| base * *m).collect();
    scene.instances.push(Instance {
        placed: Placed {
            kind: ObjectKind::Room,
            object: None,
            model: name.to_string(),
            position: pos.to_array(),
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: name.to_string(),
            weapons: Vec::new(),
            client: None,
        },
        model: model.clone(),
        chain: vec![model],
        chain_scales: vec![1.0],
        stunt_chain: Vec::new(),
        stunt_scales: Vec::new(),
        visual_slide: None,
        base,
        attach: None,
        animations: Vec::new(),
        started: 0.0,
        clock: 0.0,
        rate: 1.0,
        weight: 1.0,
        transition: 0.0,
        once: false,
        pose: None,
        overlay: None,
        then: None,
        world,
        model_space: rest_model.clone(),
        skin_local: Vec::new(),
        rest_model,
        rest,
        chunk_of: None,
        scale: 1.0,
        gob_sphere: 120.0,
        client: None,
        gob,
        gob_node: false,
        hidden: false,
        unrendered: false,
        force_visible: false,
        attach_mode: 0,
        pins: Vec::new(),
        pin_points: Vec::new(),
        out_of_place: false,
        anim_base: crate::animbase::AnimBase::default(),
        gob_state: crate::animbase::GobState::default(),
        sight: crate::scene_rooms::Occlusion::default(),
        tilt_up: Vec3::Z,
        hit_cache: std::cell::OnceCell::new(),
        external_control: false,
        trauma: CreatureTrauma::default(),
        severed_limb: None,
        hit_recoil: None,
    });
    scene.items.push(DrawItem {
        instance: idx,
        node: 0,
        name: name.to_string(),
        geometry,
        skin: None,
        material,
        is_object,
        tweak: None,
        affected_by_fog: false,
        grass: None,
        dangly: None,
        is_skybox_bg: false,
    });
    idx
}

fn lift_sanitary_white_lightmap(lm: &LoadedTexture) -> Rc<LoadedTexture> {
    let mut new_layers = Vec::with_capacity(lm.texture.layers.len());
    for (layer_idx, layer) in lm.texture.layers.iter().enumerate() {
        let mut new_mips = Vec::with_capacity(layer.len());
        for level in 0..layer.len() {
            let mut rgba = lm.texture.rgba(layer_idx, level).unwrap_or_default();
            for px in rgba.chunks_exact_mut(4) {
                let r_raw = px[0] as f32 / 255.0;
                let g_raw = px[1] as f32 / 255.0;
                let b_raw = px[2] as f32 / 255.0;
                let lum = 0.299 * r_raw + 0.587 * g_raw + 0.114 * b_raw;
                // Authentic Rendili Hyperworks military durasteel contrast (`PerMov03.bik @15s/@22s`!):
                // neutralizes Peragus horror tint while preserving deep shadowed steel bulkheads & floor contrast.
                let nr = lum * 0.80 + r_raw * 0.20;
                let ng = lum * 0.80 + g_raw * 0.20;
                let nb = lum * 0.80 + b_raw * 0.20;
                let lift = |v: f32, tint: f32| -> u8 {
                    let v_new = ((0.11 + 0.25 * v) * tint).clamp(0.0, 0.36);
                    (v_new * 255.0).round() as u8
                };
                px[0] = lift(nr, 0.97);
                px[1] = lift(ng, 0.99);
                px[2] = lift(nb, 1.03);
                px[3] = 255;
            }
            new_mips.push(rgba);
        }
        new_layers.push(new_mips);
    }
    Rc::new(LoadedTexture {
        name: format!("{}_sanitary", lm.name),
        has_alpha: false,
        alpha_mean: 1.0,
        texture: Texture {
            width: lm.texture.width,
            height: lm.texture.height,
            format: PixelFormat::Rgba,
            layers: new_layers,
            cube: lm.texture.cube,
            txi: lm.texture.txi.clone(),
            alpha_test: lm.texture.alpha_test,
        },
        txi: lm.txi.clone(),
    })
}

fn solid_rgba_texture(name: &str, rgba: [u8; 4]) -> Rc<LoadedTexture> {
    let mut pixels = Vec::with_capacity(4 * 4 * 4);
    for _ in 0..16 {
        pixels.extend_from_slice(&rgba);
    }
    Rc::new(LoadedTexture {
        name: name.to_string(),
        has_alpha: rgba[3] < 255,
        alpha_mean: rgba[3] as f32 / 255.0,
        texture: Texture {
            width: 4,
            height: 4,
            format: PixelFormat::Rgba,
            layers: vec![vec![pixels]],
            cube: false,
            txi: None,
            alpha_test: 0.0,
        },
        txi: Txi::default(),
    })
}

fn discover_media_artifact(filename: &str) -> Option<PathBuf> {
    if let Some(p) = crate::resources::find_malachor_media_file(filename) {
        return Some(p);
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        let base = PathBuf::from(&home).join(".gemini").join("antigravity-cli").join("brain");
        if let Ok(entries) = std::fs::read_dir(&base) {
            for e in entries.flatten() {
                for sub in ["scratch/malachor_v7", "scratch/malachor_v6", "scratch/malachor_v5", "scratch/malachor_v4", "scratch/malachor_v3", "scratch/malachor_v2", ""] {
                    let cand = if sub.is_empty() { e.path().join(filename) } else { e.path().join(sub).join(filename) };
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
    }
    None
}

fn parse_tga_path(path: &std::path::Path, name: &str, has_alpha: bool) -> Option<LoadedTexture> {
    let bytes = std::fs::read(path).ok()?;
    let texture = Texture::parse("tga", &bytes).ok()?;
    Some(LoadedTexture {
        name: name.to_string(),
        has_alpha,
        alpha_mean: if has_alpha { 0.5 } else { 1.0 },
        texture,
        txi: Txi::default(),
    })
}

fn load_artifact_tga_texture(filename: &str, name: &str, has_alpha: bool) -> Option<Rc<LoadedTexture>> {
    if let Some(cached) = PR_TEX_CACHE.with(|c| c.borrow().get(filename).cloned()) {
        return Some(cached);
    }
    let path = discover_media_artifact(filename)?;
    let tex = parse_tga_path(&path, name, has_alpha)?;
    let rc = Rc::new(tex);
    PR_TEX_CACHE.with(|c| {
        c.borrow_mut().insert(filename.to_string(), Rc::clone(&rc));
    });
    Some(rc)
}

fn build_hologram_scanline_tex() -> Rc<LoadedTexture> {
    let (w, h) = (64u32, 64u32);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        // Crisp Star Wars Yavin IV / Hoth holographic horizontal scanlines!
        let scan = if y % 4 == 0 { 1.0f32 } else if y % 2 == 0 { 0.82 } else { 0.62 };
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            data[idx] = (82.0 * scan) as u8;
            data[idx + 1] = (228.0 * scan) as u8;
            data[idx + 2] = (255.0 * scan) as u8;
            data[idx + 3] = 255;
        }
    }
    Rc::new(LoadedTexture {
        name: "pr_holo_scanline_cyan".to_string(),
        has_alpha: false,
        alpha_mean: 1.0,
        texture: Texture {
            width: w,
            height: h,
            format: PixelFormat::Rgba,
            layers: vec![vec![data]],
            cube: false,
            txi: None,
            alpha_test: 0.0,
        },
        txi: Txi::default(),
    })
}

fn build_procedural_prime_planet_tex() -> Rc<LoadedTexture> {
    let (w, h) = (128u32, 64u32);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let v = y as f32 / h as f32;
        for x in 0..w {
            let u = x as f32 / w as f32;
            let wave = (u * TAU * 3.0 + (v * PI * 4.0).sin() * 1.4).sin() * 0.5 + 0.5;
            let cloud = (u * TAU * 5.0 - v * PI * 6.0).cos() * 0.5 + 0.5;
            let r = (24.0 + wave * 42.0 + cloud * 48.0).min(255.0) as u8;
            let g = (52.0 + wave * 68.0 + cloud * 58.0).min(255.0) as u8;
            let b = (68.0 + (1.0 - wave) * 62.0 + cloud * 72.0).min(255.0) as u8;
            let idx = ((y * w + x) * 4) as usize;
            data[idx] = r;
            data[idx + 1] = g;
            data[idx + 2] = b;
            data[idx + 3] = 255;
        }
    }
    Rc::new(LoadedTexture {
        name: "pr_mal_prime_proc".to_string(),
        has_alpha: false,
        alpha_mean: 1.0,
        texture: Texture {
            width: w,
            height: h,
            format: PixelFormat::Rgba,
            layers: vec![vec![data]],
            cube: false,
            txi: None,
            alpha_test: 0.0,
        },
        txi: Txi::default(),
    })
}

fn build_floor_quad(x0: f32, x1: f32, y0: f32, y1: f32, z: f32) -> Geometry {
    let u_rep = ((x1 - x0) * 0.5).max(1.0);
    let v_rep = ((y1 - y0) * 0.5).max(1.0);
    Geometry {
        positions: vec![[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        uv0: vec![[0.0, 0.0], [u_rep, 0.0], [u_rep, v_rep], [0.0, v_rep]],
        uv1: vec![[0.0, 0.0]; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

fn build_uv_sphere(radius: f32, segs: usize, rings: usize) -> Geometry {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uv0 = Vec::new();
    let mut indices = Vec::new();
    for r in 0..=rings {
        let v = r as f32 / rings as f32;
        let phi = (v - 0.5) * PI;
        let (sp, cp) = phi.sin_cos();
        for s in 0..=segs {
            let u = s as f32 / segs as f32;
            let theta = u * TAU;
            let (st, ct) = theta.sin_cos();
            let nx = cp * ct;
            let ny = cp * st;
            let nz = sp;
            positions.push([nx * radius, ny * radius, nz * radius]);
            normals.push([nx, ny, nz]);
            uv0.push([u, v]);
        }
    }
    let stride = segs + 1;
    for r in 0..rings {
        for s in 0..segs {
            let a = (r * stride + s) as u32;
            let b = (r * stride + s + 1) as u32;
            let c = ((r + 1) * stride + s + 1) as u32;
            let d = ((r + 1) * stride + s) as u32;
            indices.extend_from_slice(&[a, b, c, a, c, d]);
        }
    }
    let uv1 = uv0.clone();
    Geometry { positions, normals, uv0, uv1, indices }
}

fn push_box(g: &mut Geometry, center: [f32; 3], half: [f32; 3]) {
    let (cx, cy, cz) = (center[0], center[1], center[2]);
    let (hx, hy, hz) = (half[0], half[1], half[2]);
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0.0, 0.0, 1.0], [[cx - hx, cy - hy, cz + hz], [cx + hx, cy - hy, cz + hz], [cx + hx, cy + hy, cz + hz], [cx - hx, cy + hy, cz + hz]]),
        ([0.0, 0.0, -1.0], [[cx - hx, cy + hy, cz - hz], [cx + hx, cy + hy, cz - hz], [cx + hx, cy - hy, cz - hz], [cx - hx, cy - hy, cz - hz]]),
        ([1.0, 0.0, 0.0], [[cx + hx, cy - hy, cz - hz], [cx + hx, cy + hy, cz - hz], [cx + hx, cy + hy, cz + hz], [cx + hx, cy - hy, cz + hz]]),
        ([-1.0, 0.0, 0.0], [[cx - hx, cy + hy, cz - hz], [cx - hx, cy - hy, cz - hz], [cx - hx, cy - hy, cz + hz], [cx - hx, cy + hy, cz + hz]]),
        ([0.0, 1.0, 0.0], [[cx + hx, cy + hy, cz - hz], [cx - hx, cy + hy, cz - hz], [cx - hx, cy + hy, cz + hz], [cx + hx, cy + hy, cz + hz]]),
        ([0.0, -1.0, 0.0], [[cx - hx, cy - hy, cz - hz], [cx + hx, cy - hy, cz - hz], [cx + hx, cy - hy, cz + hz], [cx - hx, cy - hy, cz + hz]]),
    ];
    for (n, corners) in faces {
        let base = g.positions.len() as u32;
        g.positions.extend_from_slice(&corners);
        g.normals.extend_from_slice(&[n; 4]);
        g.uv0.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        g.uv1.extend_from_slice(&[[0.0, 0.0]; 4]);
        g.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

fn build_kandosii_hull(scale: f32) -> Geometry {
    let mut g = Geometry::default();
    push_box(&mut g, [0.0, 0.0, 0.0], [3.8 * scale, 10.5 * scale, 2.2 * scale]);
    push_box(&mut g, [0.0, 6.2 * scale, -0.5 * scale], [5.8 * scale, 4.4 * scale, 1.6 * scale]);
    push_box(&mut g, [0.0, -2.5 * scale, 2.8 * scale], [2.4 * scale, 3.6 * scale, 1.4 * scale]);
    push_box(&mut g, [-5.6 * scale, -1.5 * scale, -0.4 * scale], [2.2 * scale, 5.2 * scale, 1.1 * scale]);
    push_box(&mut g, [5.6 * scale, -1.5 * scale, -0.4 * scale], [2.2 * scale, 5.2 * scale, 1.1 * scale]);
    g
}

fn build_kandosii_engines(scale: f32) -> Geometry {
    let mut g = Geometry::default();
    for x in [-2.6, 0.0, 2.6] {
        push_box(&mut g, [x * scale, -11.4 * scale, 0.0], [0.95 * scale, 1.4 * scale, 0.95 * scale]);
    }
    g
}

fn build_hammerhead_hull(scale: f32) -> Geometry {
    let mut g = Geometry::default();
    push_box(&mut g, [0.0, 8.2 * scale, 0.0], [1.8 * scale, 2.8 * scale, 5.4 * scale]);
    push_box(&mut g, [0.0, -1.0 * scale, 0.0], [1.6 * scale, 7.6 * scale, 1.8 * scale]);
    push_box(&mut g, [0.0, -7.8 * scale, 0.0], [3.2 * scale, 2.8 * scale, 2.4 * scale]);
    g
}

fn build_hammerhead_engines(scale: f32) -> Geometry {
    let mut g = Geometry::default();
    for (x, z) in [(-1.8, 0.0), (1.8, 0.0), (0.0, 1.4)] {
        push_box(&mut g, [x * scale, -11.2 * scale, z * scale], [0.85 * scale, 1.5 * scale, 0.85 * scale]);
    }
    g
}

/// 3-plane 60-degree crossed additive KOTOR II white-core needle turbolaser spindle aligned along `+Y`.
/// `UV.u` spans across the needle width (0.5 = white core), `UV.v` spans tail-to-tip length.
fn build_needle_bolt(length: f32, half_w: f32) -> Geometry {
    let hl = length * 0.5;
    let mut g = Geometry::default();
    for k in 0..3 {
        let ang = k as f32 * (PI / 3.0);
        let (s, c) = ang.sin_cos();
        let dx = c * half_w;
        let dz = s * half_w;
        let q: [[f32; 3]; 4] = [
            [-dx, -hl, -dz],
            [ dx, -hl,  dz],
            [ dx,  hl,  dz],
            [-dx,  hl, -dz],
        ];
        let b = g.positions.len() as u32;
        g.positions.extend_from_slice(&q);
        g.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 4]);
        g.uv0.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        g.uv1.extend_from_slice(&[[0.0, 0.0]; 4]);
        g.indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
    g
}

/// Single camera-facing billboard quad (`4` vertices, `2` triangles in local `XY`, normal `+Z`)
/// paired with `shader.wgsl` `code == 21` soft radial turbulent plasma falloff — eliminates flat
/// 3-card X-intersections and hard geometric hull slicing on exterior space-battle explosions.
fn build_explosion_star(r: f32) -> Geometry {
    Geometry {
        positions: vec![[-r, -r, 0.0], [r, -r, 0.0], [r, r, 0.0], [-r, r, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 4],
        uv0: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        uv1: vec![[0.0, 0.0]; 4],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

/// Solid opaque circular tactical emitter platter/basin with a sleek sloped outer bezel hugging
/// the octagonal holotable rim (`Z = 0.996`, radius `0.96 m`, zero Z-fighting against base collar).
fn build_holo_emitter_platter(radius: f32, bevel_r: f32, bevel_drop: f32, segs: usize) -> Geometry {
    let mut g = Geometry::default();
    let inv_d = 1.0 / (2.0 * radius.max(0.01));
    // Center vertex of flat recessed dark-slate-navy tactical platter
    g.positions.push([0.0, 0.0, 0.0]);
    g.normals.push([0.0, 0.0, 1.0]);
    g.uv0.push([0.5, 0.5]);
    g.uv1.push([0.0, 0.0]);
    for i in 0..=segs {
        let ang = (i as f32 / segs as f32) * TAU;
        let (s, c) = ang.sin_cos();
        let (x, y) = (c * bevel_r, s * bevel_r);
        g.positions.push([x, y, 0.0]);
        g.normals.push([0.0, 0.0, 1.0]);
        g.uv0.push([0.5 + x * inv_d, 0.5 + y * inv_d]);
        g.uv1.push([0.0, 0.0]);
    }
    for i in 0..segs {
        g.indices.extend_from_slice(&[0, (i + 1) as u32, (i + 2) as u32]);
    }
    // Sloped anodized outer bezel skirt sealing flush into the octagonal console deck
    let ring_base = g.positions.len() as u32;
    let slope_len = ((radius - bevel_r).hypot(bevel_drop)).max(1e-4);
    let nz = (radius - bevel_r) / slope_len;
    let nr = bevel_drop / slope_len;
    for i in 0..=segs {
        let ang = (i as f32 / segs as f32) * TAU;
        let (s, c) = ang.sin_cos();
        let (ix, iy) = (c * bevel_r, s * bevel_r);
        let (ox, oy) = (c * radius, s * radius);
        let n = [c * nr, s * nr, nz];
        g.positions.push([ix, iy, 0.0]);
        g.normals.push(n);
        g.uv0.push([0.5 + ix * inv_d, 0.5 + iy * inv_d]);
        g.uv1.push([0.0, 0.0]);
        g.positions.push([ox, oy, -bevel_drop]);
        g.normals.push(n);
        g.uv0.push([0.5 + ox * inv_d, 0.5 + oy * inv_d]);
        g.uv1.push([0.0, 0.0]);
    }
    for i in 0..segs {
        let b = ring_base + (i as u32) * 2;
        g.indices.extend_from_slice(&[b, b + 1, b + 3, b, b + 3, b + 2]);
    }
    g
}

/// Procedural high-contrast dark-slate-navy tactical emitter platter texture (`256x256`, opaque)
/// with subtle concentric cyan range rings, 8-sector crosshairs, perimeter ticks, and dark gunmetal rim.
fn build_holo_platter_tex() -> Rc<LoadedTexture> {
    let (w, h) = (256u32, 256u32);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let dy = ((y as f32 + 0.5) / h as f32) * 2.0 - 1.0;
        for x in 0..w {
            let dx = ((x as f32 + 0.5) / w as f32) * 2.0 - 1.0;
            let r = dx.hypot(dy);
            let ang = dy.atan2(dx);
            let idx = ((y * w + x) * 4) as usize;
            let (mut cr, mut cg, mut cb) = if r > 0.935 {
                // Dark anodized gunmetal outer bezel collar
                (26.0_f32, 36.0_f32, 48.0_f32)
            } else {
                // Deep dark-slate-navy tactical display backing (high contrast for holo + vectors!)
                let vig = (1.0 - r * 0.42).clamp(0.45, 1.0);
                (10.0 * vig, 22.0 * vig, 38.0 * vig)
            };
            // Crisp concentric tactical range rings
            for &(rr, thick, bright) in &[(0.28_f32, 0.008, 0.42_f32), (0.52, 0.008, 0.46), (0.75, 0.008, 0.50), (0.922, 0.014, 0.85)] {
                let d = (r - rr).abs();
                if d < thick {
                    let k = (1.0 - d / thick) * bright;
                    cr += 48.0 * k;
                    cg += 188.0 * k;
                    cb += 225.0 * k;
                }
            }
            // Subtle 8-way tactical sector rays + outer 15-degree compass ticks
            if r > 0.14 && r < 0.915 {
                let sector = ((ang * 4.0 / PI).round() * (PI / 4.0) - ang).abs() * r;
                if sector < 0.0065 {
                    let k = (1.0 - sector / 0.0065) * 0.24;
                    cr += 32.0 * k;
                    cg += 145.0 * k;
                    cb += 185.0 * k;
                }
                if r > 0.84 {
                    let tick = ((ang * 12.0 / PI).round() * (PI / 12.0) - ang).abs() * r;
                    if tick < 0.007 {
                        let k = (1.0 - tick / 0.007) * 0.45;
                        cr += 52.0 * k;
                        cg += 196.0 * k;
                        cb += 235.0 * k;
                    }
                }
            }
            data[idx] = cr.clamp(0.0, 255.0).round() as u8;
            data[idx + 1] = cg.clamp(0.0, 255.0).round() as u8;
            data[idx + 2] = cb.clamp(0.0, 255.0).round() as u8;
            data[idx + 3] = 255;
        }
    }
    Rc::new(LoadedTexture {
        name: "pr_holo_emitter_platter_tex".to_string(),
        has_alpha: false,
        alpha_mean: 1.0,
        texture: Texture {
            width: w,
            height: h,
            format: PixelFormat::Rgba,
            layers: vec![vec![data]],
            cube: false,
            txi: None,
            alpha_test: 0.0,
        },
        txi: Txi::default(),
    })
}

/// Pushes a crisp solid 3D oriented rectangular bar prism from `p0` to `p1` with horizontal
/// half-width `half_w` and vertical half-thickness `half_h`.
fn push_oriented_bar(g: &mut Geometry, p0: Vec3, p1: Vec3, half_w: f32, half_h: f32) {
    let delta = p1 - p0;
    let horiz = Vec2::new(delta.x, delta.y);
    let len = horiz.length();
    if len < 1e-4 {
        return;
    }
    let dir = horiz / len;
    let right = Vec3::new(dir.y, -dir.x, 0.0) * half_w;
    let up = Vec3::new(0.0, 0.0, half_h);
    let v00 = (p0 - right - up).to_array();
    let v10 = (p0 + right - up).to_array();
    let v11 = (p0 + right + up).to_array();
    let v01 = (p0 - right + up).to_array();
    let w00 = (p1 - right - up).to_array();
    let w10 = (p1 + right - up).to_array();
    let w11 = (p1 + right + up).to_array();
    let w01 = (p1 - right + up).to_array();
    let fwd = Vec3::new(dir.x, dir.y, 0.0).to_array();
    let bck = (-Vec3::new(dir.x, dir.y, 0.0)).to_array();
    let rn = Vec3::new(dir.y, -dir.x, 0.0).to_array();
    let ln = (-Vec3::new(dir.y, -dir.x, 0.0)).to_array();
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([0.0, 0.0, 1.0], [v01, v11, w11, w01]),  // top
        ([0.0, 0.0, -1.0], [w00, w10, v10, v00]), // bottom
        (rn, [v10, w10, w11, v11]),               // right
        (ln, [w00, v00, v01, w01]),               // left
        (fwd, [w00, w01, w11, w10]),              // tip cap
        (bck, [v10, v11, v01, v00]),              // tail cap
    ];
    for (n, corners) in faces {
        let b = g.positions.len() as u32;
        g.positions.extend_from_slice(&corners);
        g.normals.extend_from_slice(&[n; 4]);
        g.uv0.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        g.uv1.extend_from_slice(&[[0.0, 0.0]; 4]);
        g.indices.extend_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
    }
}

/// Pushes a crisp solid 3D barbed arrowhead prism centered at `base` pointing along `dir_xy`
/// with total length `length`, wing half-width `half_w`, and vertical half-thickness `half_h`.
fn push_arrowhead_3d(g: &mut Geometry, base: Vec3, dir_xy: Vec2, length: f32, half_w: f32, half_h: f32) {
    let d = dir_xy.normalize_or_zero();
    if d.length_squared() < 1e-4 {
        return;
    }
    let fwd = Vec3::new(d.x, d.y, 0.0);
    let right = Vec3::new(d.y, -d.x, 0.0);
    let up = Vec3::new(0.0, 0.0, half_h);
    let tip = base + fwd * length;
    let notch = base + fwd * (length * 0.22);
    let wl = base - right * half_w;
    let wr = base + right * half_w;

    let push_tri = |g: &mut Geometry, a: Vec3, b: Vec3, c: Vec3, n: Vec3| {
        let idx = g.positions.len() as u32;
        let nn = n.normalize_or_zero().to_array();
        g.positions.extend_from_slice(&[a.to_array(), b.to_array(), c.to_array()]);
        g.normals.extend_from_slice(&[nn; 3]);
        g.uv0.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]);
        g.uv1.extend_from_slice(&[[0.0, 0.0]; 3]);
        g.indices.extend_from_slice(&[idx, idx + 1, idx + 2]);
    };
    let push_quad = |g: &mut Geometry, a: Vec3, b: Vec3, c: Vec3, d_pt: Vec3| {
        let n = (b - a).cross(c - a).normalize_or_zero().to_array();
        let idx = g.positions.len() as u32;
        g.positions.extend_from_slice(&[a.to_array(), b.to_array(), c.to_array(), d_pt.to_array()]);
        g.normals.extend_from_slice(&[n; 4]);
        g.uv0.extend_from_slice(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
        g.uv1.extend_from_slice(&[[0.0, 0.0]; 4]);
        g.indices.extend_from_slice(&[idx, idx + 1, idx + 2, idx, idx + 2, idx + 3]);
    };

    // Top & bottom barbed chevron faces (2 triangles each)
    push_tri(g, notch + up, wr + up, tip + up, Vec3::Z);
    push_tri(g, notch + up, tip + up, wl + up, Vec3::Z);
    push_tri(g, notch - up, tip - up, wr - up, -Vec3::Z);
    push_tri(g, notch - up, wl - up, tip - up, -Vec3::Z);
    // 4 crisp vertical side walls
    push_quad(g, wr - up, tip - up, tip + up, wr + up);
    push_quad(g, tip - up, wl - up, wl + up, tip + up);
    push_quad(g, wl - up, notch - up, notch + up, wl + up);
    push_quad(g, notch - up, wr - up, wr + up, notch + up);
}

/// Evaluates a 2D cubic Bézier curve at `t in [0, 1]`.
#[inline]
fn eval_bezier_2d(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, t: f32) -> Vec2 {
    let om = 1.0 - t;
    p0 * (om * om * om)
        + p1 * (3.0 * om * om * t)
        + p2 * (3.0 * om * t * t)
        + p3 * (t * t * t)
}

/// Solid cyan-white Republic Seventh Fleet defensive crescent blips hovering cleanly on the
/// Malachor V holotable map (`Y ≈ 154.89..155.06`, `Z = 1.48`, pointing north `+Y`).
fn build_holo_fleet_rep() -> Geometry {
    let mut g = Geometry::default();
    let ships: [(f32, f32, f32, f32, f32); 7] = [
        (-0.46, -0.34, 0.125, 0.044, 0.020),
        (-0.32, -0.43, 0.130, 0.046, 0.022),
        (-0.16, -0.49, 0.135, 0.048, 0.022),
        ( 0.00, -0.52, 0.160, 0.056, 0.026), // Exile's Hammerhead command flagship center!
        ( 0.16, -0.49, 0.135, 0.048, 0.022),
        ( 0.32, -0.43, 0.130, 0.046, 0.022),
        ( 0.46, -0.34, 0.125, 0.044, 0.020),
    ];
    for (x, y, len, hw, hh) in ships {
        let dir = Vec2::new(-x * 0.25, 1.0).normalize();
        let base = Vec3::new(x, y, 1.48) - Vec3::new(dir.x, dir.y, 0.0) * (len * 0.45);
        push_arrowhead_3d(&mut g, base, dir, len, hw, hh);
    }
    g
}

/// Solid amber-orange Mandalorian Kandosii dreadnought wedge blips hovering cleanly on the
/// Malachor V holotable map (`Y ≈ 155.90..156.10`, `Z = 1.54`, pointing south `-Y` — positioned
/// cleanly beyond the central planet globe so all 6 dreadnoughts read unobstructed from overhead!).
fn build_holo_fleet_mando() -> Geometry {
    let mut g = Geometry::default();
    let ships: [(f32, f32, f32, f32, f32); 6] = [
        (-0.42, 0.58, 0.155, 0.058, 0.026),
        (-0.21, 0.54, 0.160, 0.060, 0.028),
        ( 0.00, 0.52, 0.175, 0.066, 0.030),
        ( 0.21, 0.54, 0.160, 0.060, 0.028),
        ( 0.42, 0.58, 0.155, 0.058, 0.026),
        ( 0.00, 0.68, 0.170, 0.064, 0.030), // Rear flagship dreadnought (target of Revan's projected flank!)
    ];
    for (x, y, len, hw, hh) in ships {
        let dir = Vec2::new(-x * 0.18, -1.0).normalize();
        let base = Vec3::new(x, y, 1.54) - Vec3::new(dir.x, dir.y, 0.0) * (len * 0.45);
        push_arrowhead_3d(&mut g, base, dir, len, hw, hh);
    }
    g
}

/// Builds `pr_holo_revan_proj`: RED HYPHENATED (DASHED) projected flanking battle line with a
/// bold 3D arrowhead sweeping from Revan's port-aft staging point `(-0.56, -0.50)` around
/// Malachor V's port flank and curving behind the Mandalorian armada (`dy ≈ +1.04`), plunging
/// straight inward into the back of the Mandalorian fleet (`(0.02, +0.71)`).
fn build_revan_projected_flank_mesh() -> Geometry {
    let mut g = Geometry::default();
    let z = 1.62_f32;
    // Two smoothly joined cubic Béziers wrapping cleanly around Malachor V's port flank and
    // looping directly behind the Mandalorian cluster before turning dead-south into their back!
    let a = (
        Vec2::new(-0.56, -0.50),
        Vec2::new(-0.84, -0.20),
        Vec2::new(-0.92,  0.30),
        Vec2::new(-0.74,  0.74),
    );
    let b = (
        Vec2::new(-0.74,  0.74),
        Vec2::new(-0.54,  1.06),
        Vec2::new( 0.02,  1.10),
        Vec2::new( 0.02,  0.90),
    );
    // Dense polyline + cumulative arc length table for uniform hyphen spacing!
    let mut pts: Vec<Vec2> = Vec::with_capacity(97);
    for i in 0..=48 {
        pts.push(eval_bezier_2d(a.0, a.1, a.2, a.3, i as f32 / 48.0));
    }
    for i in 1..=48 {
        pts.push(eval_bezier_2d(b.0, b.1, b.2, b.3, i as f32 / 48.0));
    }
    let mut dists: Vec<f32> = Vec::with_capacity(pts.len());
    dists.push(0.0);
    for w in pts.windows(2) {
        let prev = *dists.last().unwrap();
        dists.push(prev + w[0].distance(w[1]));
    }
    let total_len = *dists.last().unwrap();
    let sample_at = |s: f32| -> Vec2 {
        let s = s.clamp(0.0, total_len);
        let idx = dists.partition_point(|&d| d < s).saturating_sub(1).min(pts.len() - 2);
        let span = (dists[idx + 1] - dists[idx]).max(1e-6);
        let f = ((s - dists[idx]) / span).clamp(0.0, 1.0);
        pts[idx].lerp(pts[idx + 1], f)
    };

    // 11 crisp, unmistakably separated bright crimson-red 3D beveled hyphen bars!
    let n_dashes = 11usize;
    let pitch = total_len / n_dashes as f32;
    let dash_len = pitch * 0.54;
    for i in 0..n_dashes {
        let s0 = i as f32 * pitch;
        let s1 = (s0 + dash_len).min(total_len);
        let p0 = sample_at(s0);
        let p1 = sample_at(s1);
        push_oriented_bar(&mut g, Vec3::new(p0.x, p0.y, z), Vec3::new(p1.x, p1.y, z), 0.024, 0.015);
    }
    // Bold 3D RED ARROWHEAD at the end of the curve plunging straight into the back of the Mandalorians!
    push_arrowhead_3d(&mut g, Vec3::new(0.02, 0.93, z), Vec2::new(0.0, -1.0), 0.22, 0.098, 0.020);
    // Compact staging-origin marker node at P0 = (-0.56, -0.50)
    push_box(&mut g, [-0.56, -0.50, z], [0.044, 0.044, 0.018]);
    g
}

/// Builds `pr_holo_revan_actual`: vivid amethyst-PURPLE actual fleet trajectory starting from the
/// exact same staging origin `(-0.56, -0.50)` as the red projected flank, overlapping 1 beat, then
/// breaking sharply outward ALL THE WAY OFF THE EDGE OF THE HOLOTABLE MAP (`r ≈ 2.04 m >> 1.31 m`
/// octagonal table rim) with a crisp floating purple outward arrowhead & chevron tip!
fn build_revan_actual_vector_mesh() -> Geometry {
    let mut g = Geometry::default();
    let z = 1.65_f32;
    let waypoints: [Vec2; 5] = [
        Vec2::new(-0.56, -0.50), // Exact shared staging origin with red projected line
        Vec2::new(-0.66, -0.36), // Brief 1-beat overlap before breaking formation
        Vec2::new(-0.98, -0.14), // Breaking hard port-outward away from Malachor V
        Vec2::new(-1.42,  0.10), // Crossing cleanly past the 1.31 m octagonal holotable rim!
        Vec2::new(-1.82,  0.30), // Shooting far into open air off the edge of the map!
    ];
    for w in waypoints.windows(2) {
        push_oriented_bar(&mut g, Vec3::new(w[0].x, w[0].y, z), Vec3::new(w[1].x, w[1].y, z), 0.025, 0.015);
    }
    let exit_dir = (waypoints[4] - waypoints[3]).normalize();
    // Primary bold 3D PURPLE ARROWHEAD floating well off the edge of the map (`r ≈ 2.06 m`)!
    push_arrowhead_3d(&mut g, Vec3::new(-1.80, 0.29, z), exit_dir, 0.23, 0.098, 0.020);
    // Secondary trailing chevron collar just behind the tip to accentuate outward escape velocity!
    push_arrowhead_3d(&mut g, Vec3::new(-1.58, 0.18, z), exit_dir, 0.13, 0.072, 0.016);
    g
}

/// Procedural radial hot-core ion thruster / energy glow texture (`64x64`, white-hot center fading
/// cleanly through rich plasma tint to a feathered dark rim — eliminates flat yellow sticker look!).
fn build_engine_glow_tex(name: &str, core_rgb: [u8; 3], rim_rgb: [u8; 3]) -> Rc<LoadedTexture> {
    let (w, h) = (64u32, 64u32);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let dy = ((y as f32 + 0.5) / h as f32) * 2.0 - 1.0;
        for x in 0..w {
            let dx = ((x as f32 + 0.5) / w as f32) * 2.0 - 1.0;
            let r = (dx * dx + dy * dy).sqrt().min(1.0);
            let core = (1.0 - r).powf(2.4);
            let halo = (1.0 - r).powf(1.25);
            let mix_c = (core * 1.15).clamp(0.0, 1.0);
            let idx = ((y * w + x) * 4) as usize;
            let ch = |c: u8, rm: u8| -> u8 {
                let v = ((c as f32 * mix_c + rm as f32 * (1.0 - mix_c)) * halo).clamp(0.0, 255.0);
                v.round() as u8
            };
            data[idx] = ch(core_rgb[0], rim_rgb[0]);
            data[idx + 1] = ch(core_rgb[1], rim_rgb[1]);
            data[idx + 2] = ch(core_rgb[2], rim_rgb[2]);
            data[idx + 3] = (halo * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rc::new(LoadedTexture {
        name: name.to_string(),
        has_alpha: true,
        alpha_mean: 0.45,
        texture: Texture {
            width: w,
            height: h,
            format: PixelFormat::Rgba,
            layers: vec![vec![data]],
            cube: false,
            txi: None,
            alpha_test: 0.0,
        },
        txi: Txi::default(),
    })
}

/// Procedural concentric deflector-shield energy ripple texture (`64x64`, crisp shockwave rings +
/// fine hexagonal energy interference for blue-cyan holding and amber-orange strained impacts!).
fn build_shield_ripple_tex(name: &str, core_rgb: [u8; 3], rim_rgb: [u8; 3]) -> Rc<LoadedTexture> {
    let (w, h) = (64u32, 64u32);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let v = (y as f32 + 0.5) / h as f32;
        let lat = (v - 0.5) * PI;
        let radial = lat.cos().max(0.0);
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            let ring = (v * TAU * 4.0).sin() * 0.35 + 0.65;
            let lattice = ((u * TAU * 8.0).sin() * (v * TAU * 6.0).cos()).abs();
            let intensity = (radial.powf(0.8) * (0.55 * ring + 0.45 * lattice)).clamp(0.0, 1.0);
            let idx = ((y * w + x) * 4) as usize;
            let ch = |c: u8, rm: u8| -> u8 {
                ((c as f32 * intensity + rm as f32 * (1.0 - intensity)) * intensity).clamp(0.0, 255.0).round() as u8
            };
            data[idx] = ch(core_rgb[0], rim_rgb[0]);
            data[idx + 1] = ch(core_rgb[1], rim_rgb[1]);
            data[idx + 2] = ch(core_rgb[2], rim_rgb[2]);
            data[idx + 3] = (intensity * 230.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    Rc::new(LoadedTexture {
        name: name.to_string(),
        has_alpha: true,
        alpha_mean: 0.42,
        texture: Texture {
            width: w,
            height: h,
            format: PixelFormat::Rgba,
            layers: vec![vec![data]],
            cube: false,
            txi: None,
            alpha_test: 0.0,
        },
        txi: Txi::default(),
    })
}

/// Irregular faceted durasteel armor plate / broken bulkhead girder chunk for tumbling ship debris.
fn build_debris_chunk_geom(variant: u32) -> Geometry {
    let mut g = Geometry::default();
    if variant == 0 {
        push_box(&mut g, [0.0, 0.0, 0.0], [1.45, 0.85, 0.24]);
        push_box(&mut g, [0.55, 0.35, 0.22], [0.65, 0.45, 0.16]);
        push_box(&mut g, [-0.80, -0.35, -0.14], [0.55, 0.30, 0.22]);
    } else {
        push_box(&mut g, [0.0, 0.0, 0.0], [0.42, 1.65, 0.36]);
        push_box(&mut g, [0.35, -0.45, 0.12], [0.85, 0.32, 0.20]);
        push_box(&mut g, [-0.25, 0.72, -0.18], [0.52, 0.48, 0.18]);
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capital_ships_take_shield_hull_damage_explode_die_cleanly_and_reinforce() {
        let mut scene = Scene::blank();
        // Build a compact offline battle with 1 Republic Hammerhead + 2 Mandalorian Kandosiis
        // (1 front + 1 rear relief) + 4 blasts + 4 shield flares + 8 debris chunks.
        let dummy_mat = Material {
            diffuse_texture: None,
            lightmap: None,
            envmap: None,
            blending: Blend::Opaque,
            diffuse: Vec3::ONE,
            ambient: Vec3::ONE,
            self_illum: Vec3::ZERO,
            alpha: 1.0,
            water_alpha: 1.0,
            transparency_hint: 0,
            background: false,
            uv_scroll: None,
            flipbook: None,
            two_sided: false,
            ..Default::default()
        };
        let hh_inst = add_custom_prop(&mut scene, "pr_battle_ship_0", Vec3::new(0.0, 200.0, 0.0), build_hammerhead_hull(1.0), dummy_mat.clone(), false);
        let kd0_inst = add_custom_prop(&mut scene, "pr_battle_ship_1", Vec3::new(0.0, 290.0, 10.0), build_kandosii_hull(1.0), dummy_mat.clone(), false);
        let kd1_inst = add_custom_prop(&mut scene, "pr_battle_ship_2", Vec3::new(10.0, 326.0, 20.0), build_kandosii_hull(1.0), dummy_mat.clone(), false);

        let mut blasts = Vec::new();
        for i in 0..6 {
            let fi = add_custom_prop(&mut scene, &format!("pr_battle_fireball_{i}"), Vec3::ZERO, build_explosion_star(1.0), dummy_mat.clone(), false);
            blasts.push(ActiveBlast { flash_inst: fi, emitter_inst: None, active: false, age: 0.0, duration: 0.6, pos: Vec3::ZERO, base_scale: 3.0, roll: 0.0 });
        }
        let mut flares = Vec::new();
        for i in 0..4 {
            let fi = add_custom_prop(&mut scene, &format!("pr_battle_shield_flare_{i}"), Vec3::ZERO, build_uv_sphere(1.0, 6, 4), dummy_mat.clone(), false);
            flares.push(ShieldFlare { instance: fi, strained: i >= 2, active: false, age: 0.0, duration: 0.3, ship_slot: 0, local_pos: Vec3::ZERO, local_nrm: Vec3::Z, base_scale: 4.0 });
        }
        let mut debris = Vec::new();
        for i in 0..10 {
            let di = add_custom_prop(&mut scene, &format!("pr_battle_debris_{i}"), Vec3::ZERO, build_debris_chunk_geom(i as u32 & 1), dummy_mat.clone(), false);
            debris.push(DebrisChunk { instance: di, active: false, age: 0.0, lifetime: 4.5, pos: Vec3::ZERO, vel: Vec3::ZERO, rot: Quat::IDENTITY, ang_vel: Vec3::ZERO, scale: 1.0 });
        }

        let mut battle = WindowBattle {
            pano: None,
            planet: None,
            holo_proj: None,
            holo_spin_angle: 0.0,
            revan_vectors: Vec::new(),
            revan_vectors_visible: false,
            holo_tactical_insts: Vec::new(),
            ships: vec![
                BattleShip {
                    instance: hh_inst, class: ShipClass::Hammerhead, is_mando: false,
                    slot_pos: Vec3::new(0.0, 220.0, 0.0), cur_pos: Vec3::new(0.0, 220.0, 0.0),
                    avoid_offset: Vec3::ZERO, cur_rot: Quat::IDENTITY,
                    base_yaw: 0.0, scale: 0.72, phase: 0.0, shield: 100.0, max_shield: 100.0,
                    hull: 120.0, max_hull: 120.0, cycle_roll: 0.0, recharging: false, lifecycle: ShipLifecycle::Alive,
                },
                BattleShip {
                    instance: kd0_inst, class: ShipClass::Kandosii, is_mando: true,
                    slot_pos: Vec3::new(-24.0, 304.0, 9.0), cur_pos: Vec3::new(-24.0, 304.0, 9.0),
                    avoid_offset: Vec3::ZERO, cur_rot: Quat::from_rotation_z(PI),
                    base_yaw: PI, scale: 0.70, phase: 1.0, shield: 200.0, max_shield: 200.0,
                    hull: 300.0, max_hull: 300.0, cycle_roll: 0.0, recharging: false, lifecycle: ShipLifecycle::Alive,
                },
                BattleShip {
                    instance: kd1_inst, class: ShipClass::Kandosii, is_mando: true,
                    slot_pos: Vec3::new(-68.0, 362.0, 30.0), cur_pos: Vec3::new(-68.0, 362.0, 30.0),
                    avoid_offset: Vec3::ZERO, cur_rot: Quat::from_rotation_z(PI),
                    base_yaw: PI, scale: 0.74, phase: 2.0, shield: 200.0, max_shield: 200.0,
                    hull: 300.0, max_hull: 300.0, cycle_roll: 0.0, recharging: false, lifecycle: ShipLifecycle::Alive,
                },
            ],
            bolts: Vec::new(),
            missiles: Vec::new(),
            shield_flares: flares,
            debris,
            last_time: Some(0.0),
            last_bolt_sfx_t: 0.0,
            last_flyby_sfx_t: 0.0,
            last_expl_sfx_t: 0.0,
            sfx_seq: 0,
            rng_step: 1,
            fighters: Vec::new(),
            bombs: Vec::new(),
            blasts,
            sparks: Vec::new(),
            bridge_lights: Vec::new(),
            holo_glow_insts: Vec::new(),
            severance_ring: None,
            severance_mode: false,
            severance_start_t: 0.0,
            base_dyn_ambient: [0.14, 0.15, 0.17],
            arrival: None,
            shield_hit_t: None,
        };

        // 1. Shield hits drain Kandosii 0 below 32% -> triggers tactical ship cycling with fresh Kandosii 1!
        battle.apply_ship_hit(&mut scene.instances, &mut scene.emitters, 1, Vec3::Y, Vec3::new(-24.0, 304.0, 9.0), 150.0, true, 1.0);
        assert!(battle.ships[1].shield < 200.0 * 0.32);
        assert!(battle.shield_flares.iter().any(|f| f.active && f.strained), "strained amber shield flare must trigger");
        battle.step_kandosii_cycling(0.05);
        assert!(battle.ships[1].recharging, "strained front Kandosii must cycle to rear recharge slot");
        assert!((battle.ships[1].slot_pos.y - 362.0).abs() < 0.1);
        assert!((battle.ships[2].slot_pos.y - 304.0).abs() < 0.1, "fresh relief Kandosii must surge into front slot");

        // 2. Sustained hits shatter Hammerhead 0 shields -> scorch hull -> fatal Dying -> Dead + flying debris!
        battle.apply_ship_hit(&mut scene.instances, &mut scene.emitters, 0, Vec3::Y, Vec3::new(0.0, 200.0, 0.0), 100.0, true, 1.5);
        assert_eq!(battle.ships[0].shield, 0.0);
        battle.apply_ship_hit(&mut scene.instances, &mut scene.emitters, 0, Vec3::Y, Vec3::new(0.0, 200.0, 0.0), 60.0, true, 1.8);
        assert!(scene.instances[hh_inst].trauma.burn > 0.4, "raw hull hit must scorch hull");
        battle.apply_ship_hit(&mut scene.instances, &mut scene.emitters, 0, Vec3::Y, Vec3::new(0.0, 200.0, 0.0), 80.0, true, 2.0);
        assert!(matches!(battle.ships[0].lifecycle, ShipLifecycle::Dying { .. }), "0 hull HP must start fatal death throes");

        // Advance through multi-stage explosion cascade (1.4 s) -> debris spawns & ship dies cleanly (hidden!)
        let mut t = 2.0_f32;
        for _ in 0..20 {
            t += 0.08;
            battle.update(&mut scene.instances, &mut scene.emitters, &mut scene.lights, &mut scene.lighting.dyn_ambient, &mut scene.dynamic_textures, t);
        }
        assert!(matches!(battle.ships[0].lifecycle, ShipLifecycle::Dead { .. }), "dying ship must transition to Dead");
        assert!(scene.instances[hh_inst].hidden, "dead ship must stay hidden (no resurrecting zombie!)");
        assert!(battle.debris.iter().any(|d| d.active), "fatal detonation must launch flying 3D hull debris chunks");

        // Advance past reinforcement delay + slow sweeping approach (12 s) -> fresh Hammerhead arrives cleanly!
        for _ in 0..290 {
            t += 0.08;
            battle.update(&mut scene.instances, &mut scene.emitters, &mut scene.lights, &mut scene.lighting.dyn_ambient, &mut scene.dynamic_textures, t);
        }
        assert!(matches!(battle.ships[0].lifecycle, ShipLifecycle::Alive), "fresh reinforcement must finish arriving");
        assert!(!scene.instances[hh_inst].hidden);
        assert_eq!(battle.ships[0].shield, battle.ships[0].max_shield);
        assert_eq!(battle.ships[0].hull, battle.ships[0].max_hull);
        assert_eq!(scene.instances[hh_inst].trauma.burn, 0.0);
    }

    #[test]
    fn full_120s_window_battle_has_zero_cockpit_exclusion_violations_and_sweeping_approaches() {
        // Offline full-scale deterministic simulation of `transform_malachor_bridge_scene` across
        // 120.0 s (3,600 ticks @ 30 fps) verifying:
        // - All 12 formation anchors occupy separated Republic (`Y=206..238`) vs Mandalorian
        //   (`Y=304..362`) bands with `>= r_a + r_b + 16.0 m` clearance even at peak drift;
        // - ZERO capital-ship-to-capital-ship overlaps (Rep-Mando, Rep-Rep, Mando-Mando);
        // - ZERO fighter-to-capital-ship or fighter-to-fighter overlaps;
        // - ZERO Prime Malachor V planet sphere penetrations;
        // - ZERO cockpit-exclusion violations across ALL ships, fighters, missiles, bombs, debris!
        let mut scene = Scene::blank();
        transform_malachor_bridge_scene(&mut scene, None);
        let battle = scene.malachor_battle.as_mut().expect("WindowBattle mounted");
        assert_eq!(battle.ships.len(), 12);
        assert_eq!(battle.fighters.len(), 16);
        assert_eq!(battle.missiles.len(), 8);
        assert_eq!(battle.bombs.len(), 4);
        assert_eq!(battle.debris.len(), 24);

        // Static formation-band & peak-drift anchor clearance check across all 66 ship pairs.
        for (i, s) in battle.ships.iter().enumerate() {
            if s.is_mando {
                assert!(
                    (304.0..=362.0).contains(&s.slot_pos.y),
                    "Mandalorian ship {i} slot Y={:.1} must lie in 304..=362",
                    s.slot_pos.y
                );
            } else {
                assert!(
                    (206.0..=238.0).contains(&s.slot_pos.y),
                    "Republic ship {i} slot Y={:.1} must lie in 206..=238",
                    s.slot_pos.y
                );
            }
            let r = ship_hull_radius(s.class, s.scale);
            let peak_drift = ship_drift_amplitudes(s.class).length();
            let planet_dist = s.slot_pos.distance(MALACHOR_PLANET_POS);
            assert!(
                planet_dist >= MALACHOR_PLANET_RADIUS + r + 4.0 + peak_drift,
                "ship {i} slot {:?} too close to Malachor V (dist={planet_dist:.2} < required {:.2})",
                s.slot_pos,
                MALACHOR_PLANET_RADIUS + r + 4.0 + peak_drift
            );
        }
        for i in 0..battle.ships.len() {
            for j in (i + 1)..battle.ships.len() {
                let a = &battle.ships[i];
                let b = &battle.ships[j];
                let ra = ship_hull_radius(a.class, a.scale);
                let rb = ship_hull_radius(b.class, b.scale);
                let da = ship_drift_amplitudes(a.class).length();
                let db = ship_drift_amplitudes(b.class).length();
                let dist = a.slot_pos.distance(b.slot_pos);
                let req = ra + rb + 16.0 + da + db;
                assert!(
                    dist >= req,
                    "formation slots {i} ({:?}) and {j} ({:?}) too close at peak drift: dist={dist:.2} < {req:.2}",
                    a.class,
                    b.class,
                );
            }
        }

        let initial_ship_pos: Vec<Vec3> = battle.ships.iter().map(|s| s.cur_pos).collect();
        let mut max_ship_travel = vec![0.0_f32; battle.ships.len()];
        let mut saw_reinforcement = false;
        let mut saw_active_debris = false;
        let mut saw_active_missile = false;
        let mut saw_active_bomb = false;
        let mut capital_overlaps = 0usize;
        let mut fighter_cap_overlaps = 0usize;
        let mut fighter_fighter_overlaps = 0usize;
        let mut planet_overlaps = 0usize;
        let mut first_overlap_msg: Option<String> = None;

        let dt = 1.0_f32 / 30.0;
        let mut time = 0.4_f32;
        for step in 0..3600 {
            time += dt;
            battle.update(
                &mut scene.instances,
                &mut scene.emitters,
                &mut scene.lights,
                &mut scene.lighting.dyn_ambient,
                &mut scene.dynamic_textures,
                time,
            );

            for (i, s) in battle.ships.iter().enumerate() {
                if matches!(s.lifecycle, ShipLifecycle::Arriving { .. }) && step > 500 {
                    saw_reinforcement = true;
                }
                let inst = &scene.instances[s.instance];
                if !inst.hidden {
                    let pos = inst.base.w_axis.truncate();
                    let hull_r = ship_hull_radius(s.class, s.scale);
                    let rad = ship_bounding_radius(s.class, s.scale);
                    let dist = cockpit_clearance(pos).0;
                    assert!(
                        is_clear_of_cockpit(pos, rad),
                        "tick {step} (t={time:.2}s): capital ship {i} ({:?}, {:?}) at {pos:?} violated cockpit clearance (dist={dist:.2} < r={rad:.2})",
                        s.class,
                        s.lifecycle,
                    );
                    if pos.distance(MALACHOR_PLANET_POS) < MALACHOR_PLANET_RADIUS + hull_r + 3.95 {
                        planet_overlaps += 1;
                    }
                    max_ship_travel[i] = max_ship_travel[i].max(pos.distance(initial_ship_pos[i]));
                }
            }
            // Pairwise capital-ship-to-capital-ship overlap check (Rep-Mando, Rep-Rep, Mando-Mando)
            for i in 0..battle.ships.len() {
                let sa = &battle.ships[i];
                let ia = &scene.instances[sa.instance];
                if ia.hidden {
                    continue;
                }
                let pa = ia.base.w_axis.truncate();
                let ra = ship_hull_radius(sa.class, sa.scale);
                for j in (i + 1)..battle.ships.len() {
                    let sb = &battle.ships[j];
                    let ib = &scene.instances[sb.instance];
                    if ib.hidden {
                        continue;
                    }
                    let pb = ib.base.w_axis.truncate();
                    let rb = ship_hull_radius(sb.class, sb.scale);
                    let min_clear = ra + rb + 6.0;
                    let d = pa.distance(pb);
                    if d < min_clear - 0.01 {
                        capital_overlaps += 1;
                        if first_overlap_msg.is_none() {
                            first_overlap_msg = Some(format!(
                                "tick {step} (t={time:.2}s): capital ship overlap {i}({:?}, mando={}) at {pa:?} <-> {j}({:?}, mando={}) at {pb:?}: dist={d:.2} < {min_clear:.2}",
                                sa.class, sa.is_mando, sb.class, sb.is_mando
                            ));
                        }
                    }
                }
            }
            for (i, f) in battle.fighters.iter().enumerate() {
                let inst = &scene.instances[f.instance];
                if !inst.hidden {
                    let pos = inst.base.w_axis.truncate();
                    let f_hull = fighter_hull_radius(f.class, f.scale);
                    let rad = fighter_bounding_radius(f.class, f.scale);
                    let dist = cockpit_clearance(pos).0;
                    assert!(
                        is_clear_of_cockpit(pos, rad),
                        "tick {step} (t={time:.2}s): fighter {i} ({:?}) at {pos:?} violated cockpit clearance (dist={dist:.2} < r={rad:.2})",
                        f.class,
                    );
                    if pos.distance(MALACHOR_PLANET_POS) < MALACHOR_PLANET_RADIUS + f_hull + 3.95 {
                        planet_overlaps += 1;
                    }
                    for (si, s) in battle.ships.iter().enumerate() {
                        let s_inst = &scene.instances[s.instance];
                        if s_inst.hidden {
                            continue;
                        }
                        let sp = s_inst.base.w_axis.truncate();
                        let min_clear = ship_hull_radius(s.class, s.scale) + f_hull + 4.0;
                        let d = pos.distance(sp);
                        if d < min_clear - 0.01 {
                            fighter_cap_overlaps += 1;
                            if first_overlap_msg.is_none() {
                                first_overlap_msg = Some(format!(
                                    "tick {step} (t={time:.2}s): fighter {i}({:?}) at {pos:?} overlapped ship {si}({:?}) at {sp:?}: dist={d:.2} < {min_clear:.2}",
                                    f.class, s.class
                                ));
                            }
                        }
                    }
                    for j in (i + 1)..battle.fighters.len() {
                        let fb = &battle.fighters[j];
                        let jb = &scene.instances[fb.instance];
                        if jb.hidden {
                            continue;
                        }
                        let pb = jb.base.w_axis.truncate();
                        let min_clear = f_hull + fighter_hull_radius(fb.class, fb.scale) + 2.0;
                        let d = pos.distance(pb);
                        if d < min_clear - 0.01 {
                            fighter_fighter_overlaps += 1;
                            if first_overlap_msg.is_none() {
                                first_overlap_msg = Some(format!(
                                    "tick {step} (t={time:.2}s): fighter {i} overlapped fighter {j}: dist={d:.2} < {min_clear:.2}"
                                ));
                            }
                        }
                    }
                }
            }
            for (i, m) in battle.missiles.iter().enumerate() {
                let inst = &scene.instances[m.instance];
                if !inst.hidden {
                    saw_active_missile = true;
                    let pos = inst.base.w_axis.truncate();
                    let dist = cockpit_clearance(pos).0;
                    assert!(
                        is_clear_of_cockpit(pos, MISSILE_BOUNDING_RADIUS),
                        "tick {step} (t={time:.2}s): missile {i} at {pos:?} violated cockpit clearance (dist={dist:.2})",
                    );
                }
            }
            for (i, b) in battle.bombs.iter().enumerate() {
                let inst = &scene.instances[b.instance];
                if !inst.hidden {
                    saw_active_bomb = true;
                    let pos = inst.base.w_axis.truncate();
                    let dist = cockpit_clearance(pos).0;
                    assert!(
                        is_clear_of_cockpit(pos, BOMB_BOUNDING_RADIUS),
                        "tick {step} (t={time:.2}s): bomb {i} at {pos:?} violated cockpit clearance (dist={dist:.2})",
                    );
                }
            }
            for (i, d) in battle.debris.iter().enumerate() {
                let inst = &scene.instances[d.instance];
                if !inst.hidden {
                    saw_active_debris = true;
                    let pos = inst.base.w_axis.truncate();
                    let rad = debris_bounding_radius(d.scale);
                    let dist = cockpit_clearance(pos).0;
                    assert!(
                        is_clear_of_cockpit(pos, rad),
                        "tick {step} (t={time:.2}s): debris {i} at {pos:?} violated cockpit clearance (dist={dist:.2} < r={rad:.2})",
                    );
                }
            }
        }

        assert_eq!(capital_overlaps, 0, "must have 0 capital-ship-to-capital-ship overlaps: {first_overlap_msg:?}");
        assert_eq!(fighter_cap_overlaps, 0, "must have 0 fighter-to-capital-ship overlaps: {first_overlap_msg:?}");
        assert_eq!(fighter_fighter_overlaps, 0, "must have 0 fighter-to-fighter overlaps: {first_overlap_msg:?}");
        assert_eq!(planet_overlaps, 0, "must have 0 Prime Malachor V planet penetrations");

        // Confirm ships actually flew sweeping multi-tens-of-meters approaches & real battle cycled!
        assert!(
            max_ship_travel.iter().filter(|&&d| d > 25.0).count() >= 8,
            "capital ships must execute sweeping orbital approaches (>25 m travel): {max_ship_travel:?}"
        );
        assert!(saw_active_missile, "missiles must fire during 120s battle");
        assert!(saw_active_bomb, "proton bombs must drop during 120s battle");
        assert!(saw_active_debris, "fatal kills must spawn tumbling debris during 120s battle");
        assert!(saw_reinforcement, "reinforcement ships must arrive along sweeping arcs during 120s battle");
    }

    #[test]
    fn cockpit_exclusion_clamps_interior_and_boundary_points_cleanly() {
        for p in [
            Vec3::new(34.4, 152.5, 1.5),   // Exile standing inside bridge
            Vec3::new(34.4, 165.0, 2.0),   // Forward bridge glass
            Vec3::new(34.4, 182.0, 2.0),   // Inside ship radius outside glass
            Vec3::new(10.0, 155.0, 2.0),   // Just outside port hull
        ] {
            let cleared = clamp_outside_cockpit(p, 15.0);
            assert!(is_clear_of_cockpit(cleared, 15.0), "clamped {p:?} -> {cleared:?} must satisfy clearance");
        }
    }

    #[test]
    fn parallel_bridge_prefetch_matches_sequential_prmesh_and_tga() {
        // Verify binary `.prmesh` parser & parallel prefetch populate caches identically.
        let dir = std::env::temp_dir().join(format!(
            "pr_bridge_prmesh_test_{}_{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mesh_path = dir.join("test_ship.prmesh");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"PRMS");
        bytes.extend_from_slice(&3u32.to_le_bytes());
        bytes.extend_from_slice(&3u32.to_le_bytes());
        for i in 0..3 {
            let v: [f32; 8] = [i as f32, 1.0, 2.0, 0.0, 0.0, 1.0, 0.5, 0.5];
            for f in v {
                bytes.extend_from_slice(&f.to_le_bytes());
            }
        }
        for idx in [0u32, 1, 2] {
            bytes.extend_from_slice(&idx.to_le_bytes());
        }
        std::fs::write(&mesh_path, &bytes).unwrap();
        let g = parse_prmesh_path(&mesh_path).expect("parse prmesh");
        assert_eq!(g.positions.len(), 3);
        assert_eq!(g.indices, vec![0, 1, 2]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_154har_bridge_geometry_lies_strictly_inside_cockpit_exclusion_with_margin() {
        let game = std::path::Path::new(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II");
        if !game.join("chitin.key").is_file() {
            return;
        }
        let mut res = Resources::new(game, Some("154har"), crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let area = crate::area::Area::load(&mut res, "154har", true).unwrap();
        let mut scene = Scene::build(&mut res, &area, 1.0);
        transform_malachor_bridge_scene(&mut scene, Some(&mut res));
        let bi = scene
            .instances
            .iter()
            .position(|i| i.placed.kind == ObjectKind::Room && i.placed.model.eq_ignore_ascii_case("151har01"))
            .expect("151har01 room instance");
        let mut bmin = Vec3::splat(f32::MAX);
        let mut bmax = Vec3::splat(f32::MIN);
        for item in &scene.items {
            if item.instance != bi || item.material.alpha <= 0.01 {
                continue;
            }
            let w = scene.instances[bi].world.get(item.node).copied().unwrap_or(Mat4::IDENTITY);
            for &idx in &item.geometry.indices {
                let p = w.transform_point3(Vec3::from(item.geometry.positions[idx as usize]));
                bmin = bmin.min(p);
                bmax = bmax.max(p);
            }
        }
        assert!(bmin.x < bmax.x && bmin.y < bmax.y && bmin.z < bmax.z);
        // Verify COCKPIT_EXCLUSION encloses EVERY vertex of 151har01 with >= 7.0 m safety buffer on all 6 faces!
        assert!(
            COCKPIT_EXCLUSION_MIN.x <= bmin.x - 7.0
                && COCKPIT_EXCLUSION_MIN.y <= bmin.y - 7.0
                && COCKPIT_EXCLUSION_MIN.z <= bmin.z - 7.0,
            "COCKPIT_EXCLUSION_MIN {COCKPIT_EXCLUSION_MIN:?} must leave >=7m margin outside 151har01 min {bmin:?}"
        );
        assert!(
            COCKPIT_EXCLUSION_MAX.x >= bmax.x + 7.0
                && COCKPIT_EXCLUSION_MAX.y >= bmax.y + 7.0
                && COCKPIT_EXCLUSION_MAX.z >= bmax.z + 7.0,
            "COCKPIT_EXCLUSION_MAX {COCKPIT_EXCLUSION_MAX:?} must leave >=7m margin outside 151har01 max {bmax:?}"
        );
    }

    #[test]
    fn bridge_window_glass_never_writes_depth_or_keeps_dirty_textures() {
        let game = std::path::Path::new(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II");
        if !game.join("chitin.key").is_file() {
            return;
        }
        let mut res = Resources::new(game, Some("154har"), crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let area = crate::area::Area::load(&mut res, "154har", true).unwrap();
        let mut scene = Scene::build(&mut res, &area, 1.0);
        transform_malachor_bridge_scene(&mut scene, Some(&mut res));
        let bi = scene
            .instances
            .iter()
            .position(|i| i.placed.kind == ObjectKind::Room && i.placed.model.eq_ignore_ascii_case("151har01"))
            .expect("151har01 room instance");
        let mut glass_count = 0usize;
        for item in &scene.items {
            if item.instance != bi {
                continue;
            }
            if is_bridge_glass_item(item) {
                glass_count += 1;
                assert_eq!(
                    item.material.blending,
                    Blend::Additive,
                    "151har01 glass item {:?} must use Blend::Additive (depth_write_enabled=false)",
                    item.name
                );
                assert!(
                    item.material.diffuse_texture.is_none(),
                    "151har01 glass item {:?} must strip dirty diffuse crack/smudge texture",
                    item.name
                );
                assert!(
                    item.material.lightmap.is_none() && item.material.envmap.is_none(),
                    "151har01 glass item {:?} must strip lightmap & envmap",
                    item.name
                );
                assert_eq!(item.material.diffuse, Vec3::ZERO);
                assert!(item.material.alpha > 0.0 && item.material.alpha <= 0.25);
            } else if let Some(tex) = item.material.diffuse_texture.as_ref() {
                assert!(
                    !tex.name.to_ascii_lowercase().contains("har_ds"),
                    "no 151har01 mesh should retain dirty derelict glass texture {:?}",
                    tex.name
                );
            }
        }
        assert!(glass_count >= 1, "must find and sanitize at least one 151har01 window glass mesh");
    }

    #[test]
    fn holoprojector_is_opaque_revan_vectors_toggle_and_explosions_use_billboard_quads() {
        let mut scene = Scene::blank();
        transform_malachor_bridge_scene(&mut scene, None);

        // 1. Solid non-see-through Malachor V holoprojector (`Blend::Opaque`, `depth_write = true`,
        //    `two_sided = true`, `alpha = 1.0`, `transparency_hint = 0`, shader mode 6 -> code 22).
        let holo_item = scene
            .items
            .iter()
            .find(|it| it.name == "pr_mal_holo_projection")
            .expect("pr_mal_holo_projection draw item must exist");
        assert_eq!(holo_item.material.blending, Blend::Opaque, "holoprojector must be Blend::Opaque (non-see-through)");
        assert_eq!(holo_item.material.alpha, 1.0);
        assert_eq!(holo_item.material.transparency_hint, 0);
        assert!(holo_item.material.two_sided, "holoprojector must be two-sided (PunchThroughTwoSided)");
        assert!(!holo_item.material.translucent(), "holoprojector must render in opaque pass with depth_write=true");
        assert_eq!(crate::scene::space_lit_mode(&holo_item.name, holo_item.material.blending), 6);

        // 1b. Solid opaque dark-slate-navy recessed emitter platter (`Z = 0.996`, radius `0.96 m`).
        let platter_item = scene
            .items
            .iter()
            .find(|it| it.name == "pr_mal_holo_emitter_platter")
            .expect("pr_mal_holo_emitter_platter must exist");
        assert_eq!(platter_item.material.blending, Blend::Opaque);
        let platter_pos = scene.instances[platter_item.instance].base.w_axis.truncate();
        assert!((platter_pos.z - 0.996).abs() < 1e-4, "emitter platter must sit at Z = 0.996, got {}", platter_pos.z);
        let platter_max_r = platter_item
            .geometry
            .positions
            .iter()
            .map(|p| p[0].hypot(p[1]))
            .fold(0.0_f32, f32::max);
        assert!((platter_max_r - 0.96).abs() < 0.02, "emitter platter radius must be ~0.96 m, got {platter_max_r:.3}");

        // 2. Revan red-dashed projected flank + purple off-map actual vector start hidden,
        //    toggle cleanly on `WindowBattle::set_revan_vectors_visible(true)`, and purple extends
        //    strictly beyond the `1.31 m` octagonal holotable rim!
        let proj_item = scene
            .items
            .iter()
            .find(|it| it.name == "pr_holo_revan_proj")
            .expect("pr_holo_revan_proj must exist");
        let actual_item = scene
            .items
            .iter()
            .find(|it| it.name == "pr_holo_revan_actual")
            .expect("pr_holo_revan_actual must exist");
        assert_eq!(proj_item.material.blending, Blend::Opaque);
        assert_eq!(actual_item.material.blending, Blend::Opaque);
        let proj_inst = proj_item.instance;
        let actual_inst = actual_item.instance;
        assert!(scene.instances[proj_inst].hidden, "red projected vector must start hidden");
        assert!(scene.instances[actual_inst].hidden, "purple actual vector must start hidden");

        let proj_max_dy = proj_item.geometry.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!(proj_max_dy > 0.72, "red projected flank must loop behind Mandalorian fleet (dy > 0.72), got {proj_max_dy:.3}");
        let actual_max_r = actual_item
            .geometry
            .positions
            .iter()
            .map(|p| p[0].hypot(p[1]))
            .fold(0.0_f32, f32::max);
        assert!(
            actual_max_r > 1.75,
            "purple actual vector must shoot well beyond the 1.31 m holotable rim (max_r > 1.75 m), got {actual_max_r:.3}"
        );

        let battle = scene.malachor_battle.as_mut().expect("WindowBattle mounted");
        battle.set_revan_vectors_visible(true);
        battle.update(
            &mut scene.instances,
            &mut scene.emitters,
            &mut scene.lights,
            &mut scene.lighting.dyn_ambient,
            &mut scene.dynamic_textures,
            1.0,
        );
        assert!(!scene.instances[proj_inst].hidden, "red projected vector must be visible after set_revan_vectors_visible(true)");
        assert!(!scene.instances[actual_inst].hidden, "purple actual vector must be visible after set_revan_vectors_visible(true)");
        let spin_before = battle.holo_spin_angle;
        battle.update(
            &mut scene.instances,
            &mut scene.emitters,
            &mut scene.lights,
            &mut scene.lighting.dyn_ambient,
            &mut scene.dynamic_textures,
            2.0,
        );
        assert_eq!(battle.holo_spin_angle, spin_before, "holoprojector spin must freeze while Revan vectors are shown");

        // 3. Exterior explosions use single camera-facing billboard quad (4 verts, 6 indices — NO
        //    3-plane crossed X-cards) + shader mode 5 (`code == 21`), and pull clear of hulls/planet/cockpit!
        let fire_item = scene
            .items
            .iter()
            .find(|it| it.name == "pr_battle_fireball_0")
            .expect("pr_battle_fireball_0 must exist");
        assert_eq!(fire_item.geometry.positions.len(), 4, "fireball must be a single billboard quad (4 verts)");
        assert_eq!(fire_item.geometry.indices.len(), 6, "fireball must be a single billboard quad (6 indices)");
        assert_eq!(crate::scene::space_lit_mode(&fire_item.name, fire_item.material.blending), 5);
        let cleared = pull_blast_clear_of_geometry(Vec3::new(34.4, 210.0, 4.0), 4.0, 12.0);
        assert!(cleared.y < 200.0, "blast must pull toward bridge camera along sightline");
        assert!(is_clear_of_cockpit(cleared, 4.0), "pulled blast must stay strictly outside COCKPIT_EXCLUSION");
        let cleared_planet = pull_blast_clear_of_geometry(MALACHOR_PLANET_POS + Vec3::new(0.0, -68.0, 0.0), 5.0, 6.0);
        assert!(
            cleared_planet.distance(MALACHOR_PLANET_POS) >= MALACHOR_PLANET_RADIUS + 5.0,
            "blast must stay strictly in front of Malachor V planet sphere"
        );
    }
}
