//! Combat as the client draws it: the attack
//! rounds the creature update brings (the swing, the target's reaction to it, the "hit" event's
//! flinch and sparks) and the bolts (message 0x22/2: CSWCProjectile from the weapon's hook to the
//! target, its muzzle flash and its impact).
//!
//! Read from the engine:
//! - HandleServerToPlayerCreatureUpdate_Update: an attack animation (0x2719, 0x277d)
//! comes with the round's attacks; each becomes a CSWCCombatAttackData (0x48 bytes) and the
//! chain goes to AddFireForgetAnimation.
//! - AddFireForgetAnimation's kind 1: takes the row the server's resolver had the
//! client pick and the target's reaction from combatanimations.2da (
//! "Parry"/"Dodge"/"Damage" and the target's weapon class); the swing is queued on the
//! attacker for the attack's +8 ms, the reaction on the *target* for the same time at the
//! swing's speed, when
//! the target shows a looping animation (a choreographed melee attack 0x277d aborts the
//! target's queue and always inserts it). Then the swing sound and, 1 in 5 (always for the
//! player), a battle cry from the sound set (10..12, by rand % 3).
//! - The swing's "hit" event (RegisterCallbacks : with the swing's attack
//! data): a ranged attack does nothing (its bolt does it); a hit (1, 2, 3, 5) plays the hit
//! sound, the target's flinch on its overlay layer (0x283e, CSWCAnimBase::SetOverlayAnimation)
//! unless debilitated, and its pain sound; a parried or missed attack whose target shows a
//! parry animation plays the clash and, when appearance.2da ABORTONPARRY is set for the
//! attacker, stops its swing; and the hit's sparks.
//! - SpawnHitVisuals: visualeffects.2da's Imp_Impact_Node of row 4024 (a ranged attack's
//! blaster impact), 4003 (attack kind 7) or 4004 (lightsaber sparks) at the target's "impact"
//! node, turned about Z by the angle between the hit's direction and the target's facing
//! playing "impact" once.

use std::rc::Rc;

use glam::{Mat4, Quat, Vec3};
use tsl_formats::twoda::TwoDA;

use crate::area::{ObjectKind, Placed};
use crate::head_turn::yaw_pitch_roll;
use crate::resources::Resources;
use crate::scene::Scene;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
/// The ready stance: a reaction of "none".
const READY: u16 = 0x2711;
/// The flinch the "hit" event plays on the target's overlay layer.
pub const FLINCH: u16 = 0x283e;
/// The deflection animations a bolt's target plays 111 ms before a deflected bolt arrives.
pub const DEFLECT_A: u16 = 0x283c;
pub const DEFLECT_B: u16 = 0x283d;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AttackData {
    pub attacker: u32,
    pub swing_ms: u16,
    pub damage: u16,
    pub result: u8,
    pub target: u32,
    pub reaction: u16,
    pub field_1c: u16,
    pub special: u16,
    pub ranged: u32,
    pub killing_blow: u32,
    pub kind: u8,
}

impl AttackData {
    /// The update's copy of one attack record (tsl-net `update::Attack`'s fields in its order:
    /// target, w12, w14, w08, b5c, w64, damage, b40, b48, b3a).
    #[allow(clippy::too_many_arguments)]
    pub fn from_update(attacker: u32, target: u32, w12: u16, w14: u16, w08: u16, b5c: u8, w64: u16, damage: u16, b40: u32, b48: u32, b3a: u8) -> AttackData {
        AttackData { attacker, swing_ms: w08, damage, result: b5c, target, reaction: w12, field_1c: w14, special: w64, ranged: b40, killing_blow: b48, kind: b3a }
    }

    /// A hit: 1 hit, 2 critical, 3 automatic, 5.
    pub fn hit(&self) -> bool {
        matches!(self.result, 1 | 2 | 3 | 5)
    }
}

/// column of combatanimations.2da: the reaction's word ("Dodge" 0x271b
/// "Parry" 0x271c, "Damage" 0x271e, nothing for anything else) and the target's weapon class
/// None for the ready stance (0x2711), which stays itself.
pub fn reaction_column(reaction: u16, class: u8, attacker_unarmed_style: bool) -> Option<String> {
    let class = if class == 8 && attacker_unarmed_style { 10 } else { class };
    let word = match reaction {
        READY => return None,
        0x271b => "Dodge",
        0x271c => "Parry",
        0x271e => "Damage",
        _ => "",
    };
    Some(format!("{word}{class}"))
}

/// The row of a 2DA whose label is `label`.
fn row_labelled(t: &TwoDA, label: &str) -> Option<usize> {
    t.row_labels.iter().position(|l| l.eq_ignore_ascii_case(label))
}

pub fn special_attack_row(special: u16, stance: u8) -> u16 {
    let by_stance = |two: u16, three: u16, four: u16| match stance {
        2 => two,
        3 => three,
        4 => four,
        _ => 0,
    };
    match special {
        0x11 => by_stance(0xfbb, 0xfac, 0xfbb),
        0x12 => 0xfad,
        0x13 => by_stance(0xfb9, 0xfae, 0xfb9),
        0x14 => 0xfaf,
        0x1a => 0xfb0,
        0x1f => 0xfc6,
        0x35 => by_stance(0xfbf, 0xfb1, 0xfbf),
        0x4d => 0xfb4,
        0x51 => by_stance(0xfba, 0xfb2, 0xfba),
        0x52 => 0xfbd,
        0x53 => by_stance(0xfbc, 0xfb3, 0xfbc),
        0x5b => by_stance(0xfbe, 0xfb5, 0xfbe),
        0x5c => 0xfb6,
        _ => 0,
    }
}

/// An integer cell (0 when the row, the column or the value is missing: GetINTEntry leaves the
/// caller's 0).
fn int_cell(t: &TwoDA, row: Option<usize>, column: &str) -> u32 {
    let (Some(row), Some(col)) = (row, t.column(column)) else { return 0 };
    let text = t.cell(row, col).trim();
    let end = text.char_indices().find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && c == '-'))).map_or(text.len(), |(i, _)| i);
    text[..end].parse::<i64>().map_or(0, |v| v as u32)
}

/// : the target's reaction row (animations.2da) from
/// combatanimations.2da's row labelled with the attack's row, or 0x2711.
pub fn reaction_row(combat_animations: &TwoDA, attack_row: u16, reaction: u16, class: u8, attacker_unarmed_style: bool) -> u16 {
    match reaction_column(reaction, class, attacker_unarmed_style) {
        None => READY,
        Some(column) => int_cell(combat_animations, row_labelled(combat_animations, &attack_row.to_string()), &column) as u16,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreatureState {
    pub hit_points: i16,
    pub debilitated: bool,
}

impl Default for CreatureState {
    fn default() -> CreatureState {
        CreatureState { hit_points: 1, debilitated: false }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HitTarget {
    pub creature: bool,
    pub sized: bool,
    pub humanoid: bool,
    pub state: CreatureState,
    pub player: bool,
}

/// What a hit does to its target in : the flinch 0x283e on its
/// overlay, and the pain sound's sound set entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitReaction {
    pub flinch: bool,
    pub pain: Option<u8>,
}

pub fn hit_reaction(d: &AttackData, t: &HitTarget, rand: &mut impl crate::client_anim::Rand) -> HitReaction {
    let flinch = t.creature && t.sized && !t.state.debilitated && (d.special != 0 || !t.humanoid);
    let pain = (t.creature && t.state.hit_points > 0 && d.killing_blow == 0 && (t.player || rand.rand() % 5 == 0)).then(|| if rand.rand() % 2 != 0 { 13 } else { 14 });
    HitReaction { flinch, pain }
}

/// CSWCCreature::GetForceShield: the server creature's effects (sorted by
/// type) up to the first of type 0x6b (EffectForceShield), its integer 0 (forceshields.2da's row)
/// 0 when none comes before a greater type, or for no list.
pub fn force_shield(effects: &[tsl_world::effects::Effect]) -> u32 {
    for e in effects {
        if e.kind == 0x6b {
            return e.ints.as_ref().and_then(|v| v.first()).map_or(0, |&v| v as u32);
        }
        if e.kind > 0x6b {
            return 0;
        }
    }
    0
}

/// A float cell as C2DA::GetFLOATEntry reads a binary 2DA: `sscanf("%f")` of the
/// cell, 0 for an empty one or a missing row or column (the table's default, none here).
fn float_cell(t: &TwoDA, row: usize, column: &str) -> f32 {
    let Some(col) = t.column(column) else { return 0.0 };
    let text = t.cell(row, col).trim();
    let end = text
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || ((c == '-' || c == '+') && i == 0)))
        .map_or(text.len(), |(i, _)| i);
    text[..end].parse::<f32>().unwrap_or(0.0)
}

pub fn shield_radius(forceshields: &TwoDA, shield: u32, appearance: u32) -> f32 {
    let row = Some(shield as usize).filter(|&r| r < forceshields.rows());
    let mut read = 0u32;
    let mut n = 0u32;
    while read != appearance {
        n += 1;
        if n > 4 {
            break;
        }
        read = int_cell(forceshields, row, &format!("Appearance_0{n}"));
    }
    match row {
        Some(r) => float_cell(forceshields, r, &format!("Radius_0{n}")),
        None => 0.0,
    }
}

/// SpawnHitVisuals' visualeffects.2da row: 4024 for a ranged attack, else 4003 for attack kind
/// 7 and 4004 otherwise.
pub fn hit_visual_row(data: &AttackData) -> u32 {
    if data.ranged != 0 {
        4024
    } else if data.kind == 7 {
        4003
    } else {
        4004
    }
}

// --- the bolt's flight ----------------------------------------------------------------------

fn f(x: f32) -> f64 {
    f64::from(x)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(f(a[0]) - f(b[0])) as f32, (f(a[1]) - f(b[1])) as f32, (f(a[2]) - f(b[2])) as f32]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(f(a[0]) + f(b[0])) as f32, (f(a[1]) + f(b[1])) as f32, (f(a[2]) + f(b[2])) as f32]
}

/// operator*: the scale times each component, stored.
fn scale(s: f32, v: [f32; 3]) -> [f32; 3] {
    [(f(s) * f(v[0])) as f32, (f(s) * f(v[1])) as f32, (f(s) * f(v[2])) as f32]
}

/// dotProd: summed in order, stored as a float.
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    (((f(a[0]) * f(b[0])) + f(a[1]) * f(b[1])) + f(a[2]) * f(b[2])) as f32
}

pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    tsl_world::object::normalize(v)
}

/// The f32 1e-5 the flight's length tests compare with (as a double).
const NEAR: f64 = 9.999_999_747_378_752e-6;
const RAD_TO_DEG: f64 = 57.295_776_367_187_5;

/// Yaw of a vector: 0 for x = y = 0, else atan2(-x, y) as a float times
/// 57.2957763671875, as a float.
pub fn vector_yaw(v: [f32; 3]) -> f32 {
    if v[1] == 0.0 && v[0] == 0.0 {
        return 0.0;
    }
    let r = (-f(v[0])).atan2(f(v[1])) as f32;
    (f(r) * RAD_TO_DEG) as f32
}

/// Pitch of a vector: y² and x² as floats, their sum and root as floats, atan2(z
/// root) as a float times 57.2957763671875.
pub fn vector_pitch(v: [f32; 3]) -> f32 {
    let yy = (f(v[1]) * f(v[1])) as f32;
    let xx = (f(v[0]) * f(v[0])) as f32;
    let sum = (f(yy) + f(xx)) as f32;
    let root = f(sum).sqrt() as f32;
    let a = f(v[2]).atan2(f(root)) as f32;
    (f(a) * RAD_TO_DEG) as f32
}

/// The bolt model's orientation for a direction: CSWCObject::SetOrientation
/// normalizes it, CSWCAnimBaseProjectile::SetOrientation normalizes it again (nothing
/// for a direction whose square is below 1e-5) and turns the model by YawPitchRoll(Yaw, Pitch, 0).
/// (w, x, y, z).
pub fn bolt_orientation(direction: [f32; 3]) -> Option<[f32; 4]> {
    let n = normalize(direction);
    if !(f(dot(n, n)) >= NEAR) {
        return None;
    }
    let n = normalize(n);
    Some(yaw_pitch_roll(vector_yaw(n), vector_pitch(n), 0.0))
}

pub fn hit_turn(orientation: [f32; 3], direction: [f32; 3]) -> [f32; 4] {
    crate::creature_combat::hit_orientation(direction, orientation)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub position: [f32; 3],
    pub desired: [f32; 3],
    pub timer: u32,
    pub frame: u32,
    pub velocity: [f32; 3],
    pub acceleration: [f32; 3],
    pub facing: u8,
}

impl Flight {
    pub fn move_accelerating(&mut self, aim: [f32; 3]) -> ([f32; 3], Option<[f32; 3]>) {
        let d = sub(self.desired, self.position);
        let t = (f64::from(self.timer) / 1000.0) as f32;
        let tt = (f(t) * f(t)) as f32;
        let a = scale(tt, self.acceleration);
        let twice = scale(2.0, d);
        let s = sub(twice, a);
        let inv = (1.0 / (f(t) * 2.0)) as f32;
        self.velocity = scale(inv, s);
        let dt = (f64::from(self.frame) / 1000.0) as f32;
        let step = scale(dt, self.velocity);
        let mut next = add(step, self.position);
        let moved = sub(self.position, next);
        let m2 = dot(moved, moved);
        if dot(d, d) < m2 {
            next = self.desired;
        }
        // 1: toward the aim; 2: along the step; any other non-zero: the way to the mark as it
        // stood (the vector the velocity started from); 0: no turn.
        let dir = match self.facing {
            0 => None,
            1 => Some(sub(aim, next)),
            2 => Some(sub(next, self.position)),
            _ => Some(d),
        };
        let turn = dir.filter(|d| f(dot(*d, *d)) > NEAR).map(normalize);
        self.position = next;
        (next, turn)
    }
}

// --- the bolt message ------------------------------------------------------------------------

/// Where a bolt starts (HandleServerToPlayerSafeProjectileProjectile): hand 1 the attacker's
/// "lbullet" node, else its left-hand item's (slot 0x20) "bullethook"; hand 0 "rbullet", else the
/// right-hand item's (slot 0x10) "bullethook"; hand 2 its "impact"; anything else nowhere (the
/// message's attacker position).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hook {
    Creature(&'static str),
    Item { right: bool },
    None,
}

pub fn origin_hook(hand: u32, has_lbullet: bool, has_rbullet: bool) -> Hook {
    match hand {
        1 if has_lbullet => Hook::Creature("lbullet"),
        1 => Hook::Item { right: false },
        0 if has_rbullet => Hook::Creature("rbullet"),
        0 => Hook::Item { right: true },
        2 => Hook::Creature("impact"),
        _ => Hook::None,
    }
}

/// What the bolt's ammunitiontypes.2da row gives (`Model%d`, `ShotSound%d`, `ImpactSound%d` by
/// the sniper byte, and `MuzzleFlash`), blank cells as None.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ammunition {
    pub model: Option<String>,
    pub shot_sound: Option<String>,
    pub impact_sound: Option<String>,
    pub muzzle_flash: Option<String>,
}

pub fn ammunition(table: &TwoDA, row: u8, sniper: bool) -> Ammunition {
    let n = sniper as u8;
    let cell = |column: &str| -> Option<String> {
        let c = table.column(column)?;
        let v = table.cell(row as usize, c).trim();
        (!v.is_empty() && v != "****").then(|| v.to_string())
    };
    if (row as usize) >= table.rows() {
        return Ammunition::default();
    }
    Ammunition {
        model: cell(&format!("Model{n}")),
        shot_sound: cell(&format!("ShotSound{n}")),
        impact_sound: cell(&format!("ImpactSound{n}")),
        muzzle_flash: cell("MuzzleFlash"),
    }
}

/// The projectile's type by the result (the message handler's switch): a hit (1, 2, 3, 5) flies
/// at the target's "impact" node (type 1) and spawns the hit's sparks there (the critical
/// flag for 2); a deflection (8) flies at "impact_bolt" and on to the landing point over the
/// onward time (type 0xe); deflected back (9) on to the attacker (0xf); a Force shield (10) stops
/// at the shield's radius and goes on to the point (0x10); anything else (a miss) flies to the
/// landing point (type 1, no target).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Course {
    Hit { critical: bool },
    Miss,
    Deflected,
    Back,
    Shield,
}

pub fn course(result: u8) -> Course {
    match result {
        1 | 2 | 3 | 5 => Course::Hit { critical: result == 2 },
        8 => Course::Deflected,
        9 => Course::Back,
        10 => Course::Shield,
        _ => Course::Miss,
    }
}

/// One leg of the flight: CProjectileBehavior (projectile.rs, every kind).
pub use crate::projectile::Behavior as Leg;

/// A projectile in the scene: the game's CSWCProjectile (projectile.rs: every type, AIUpdate and
/// its movers) and the models it shows. The bolts come from `launch_bolt` (message 0x22/2), the
/// spells' projectiles (grenades, rockets, darts) from `launch_spell_projectile`, and the
/// children UpdateCurrentBehavior makes from the frame.
pub struct Projectile {
    /// The projectile's model (LoadModel: ammunitiontypes.2da Model%d or spells.2da ProjModel).
    pub instance: Option<usize>,
    /// : the muzzle flash Gob.
    pub flash: Option<usize>,
    /// The CSWCProjectile itself.
    pub object: crate::projectile::Projectile,
    /// The bolt's result as the message gave it (None for a spell's projectile), for the trace.
    pub course: Option<Course>,
}

/// A special-attack weapon visual (e.g. `v_cr_p_sbr`, `v_pa_p_sbr`, `v_fl_p_sbr`) bound to the
/// swing that triggered it so its particles end cleanly with the attack animation instead of
/// lingering along the idle blade after the swing finishes.
#[derive(Clone, Debug)]
pub struct SpecialAttackFx {
    pub instance: usize,
    pub end: f32,
    pub item: usize,
    pub attacker: usize,
    pub swing_anim: Option<String>,
    pub seen_swing: bool,
}

/// The scene's combat visuals: the bolts, the swings waiting for their "hit" event, the hit
/// sparks, and the resources their models load through.
#[derive(Default)]
pub struct CombatFx {
    pub projectiles: Vec<Projectile>,
    pub swings: Vec<Swing>,
    /// The hit models (SpawnHitVisuals): the instance, when its "impact" has played out, the
    /// creature it hangs on.
    pub sparks: Vec<(usize, f32, usize)>,
    pub special_fx: Vec<SpecialAttackFx>,
    res: Option<Resources>,
    pool: Vec<(String, usize)>,
    carry: f32,
    /// What isn't drawn (sounds), as text; TSL_COMBAT_FX_TRACE=1 prints it.
    pub log: Vec<String>,
    pub combat_animations: Option<Rc<TwoDA>>,
    pub ammunition: Option<Rc<TwoDA>>,
    pub visual_effects: Option<Rc<TwoDA>>,
    pub appearance: Option<Rc<TwoDA>>,
    pub forceshields: Option<Rc<TwoDA>>,
    /// : the side every projectile's burst turns to (it flips after each burst).
    pub burst_side: u32,
    /// spells.2da as CSWSpellArray::Load reads it (the projectiles' ProjModel, ProjType,
    /// ProjSpwnPoint, ProjSound, ProjOrientation and ItemTargeting), made at the first use.
    pub spells: Option<Rc<Vec<tsl_world::rules_load::Spell>>>,
    /// surfacemat.2da (a bounce's sound) and the rooms' walkmesh faces with their surface, the
    /// ground the projectiles' ray hits.
    pub surfacemat: Option<Rc<TwoDA>>,
    ground: Option<GroundFaces>,
    /// The effects at a point (CSWCVisualEffect, vfx_point.rs) and their models.
    pub points: Vec<(Option<usize>, crate::vfx_point::PointEffect)>,
    /// Each caster's CSWCSpellCastVisual (cast_visual.rs), by its instance.
    pub casts: std::collections::HashMap<usize, crate::cast_visual::CastVisual<usize>>,
    /// The hit event's view of the creatures it hits, by object id (the simulation fills it each
    /// frame for the swings' targets; a creature not in it is `CreatureState::default`).
    pub states: std::collections::HashMap<u32, CreatureState>,
    /// Each effect model's animation and its channel time when its events were last looked at
    /// (the "detonate" events, below).
    event_time: std::collections::HashMap<usize, (String, f32)>,
    /// The player character's object id (CSWParty::GetPlayerCharacter: its cries always play).
    pub player: u32,
    /// The targets under a Force shield (GetForceShield nonzero), filled with `states`.
    pub shielded: std::collections::HashSet<u32>,
    /// Each creature's swing animation and its channel time when its sound events were last
    /// looked at (`swing_sounds`).
    swing_time: std::collections::HashMap<usize, (String, f32)>,
    /// Same as `swing_time`, for overlay animations (e.g. moving weapon flourish `0x27ad`).
    overlay_swing_time: std::collections::HashMap<usize, (String, f32)>,
    /// footstepsounds.2da (the footstep, combat_scene.rs).
    pub footstepsounds: Option<Rc<TwoDA>>,
    /// Each creature's step state as the engine keeps it on CSWCCreature: (a splash run going) and (the
    /// ground's height, its bits), by instance.
    pub steps: std::collections::HashMap<usize, (u32, u32)>,
    /// Each creature's animation and its channel time when its "snd_Footstep" events were last looked at.
    pub(crate) step_time: std::collections::HashMap<usize, (String, f32)>,
    /// The trap triggers' models the client holds (trap_fx.rs: their 'A', the blast of their 'D', their AIUpdate).
    pub trap_models: Vec<crate::trap_fx::TrapModel>,
    /// Opt-in Redeemed multi-hit swings (empty and unused in `CombatAnimMode::Vanilla`).
    pub redeemed_swings: Vec<RedeemedMultiHitSwing>,
    /// Real-time sand/water/surface footstep VFX, party-wide stride trackers, and live GPU water ripple feed.
    pub surface_footsteps: crate::footstep_fx::FootstepSurfaceState,
}

/// Opt-in Phase 3B multi-hit swing tracker using [`tsl_anim::HitCursor`] so clips with multiple
/// `"hit"` / `"hit:<n>"` markers (such as `rk_juyo_spin` or Flurry `f2a2a`/`f3a2a`) fire sparks,
/// sounds, flinches, and hitstop on EVERY strike without ever touching vanilla single-hit paths.
#[derive(Clone, Debug)]
pub struct RedeemedMultiHitSwing {
    pub attacker: usize,
    pub target: Option<usize>,
    pub animation: String,
    pub cursor: tsl_anim::HitCursor,
    pub events: Vec<tsl_anim::TimedEvent>,
    /// Per-hit attack payloads (1st hit uses `attacks[0]`, 2nd uses `attacks[1]`, clamping to last).
    pub attacks: Vec<AttackData>,
    pub seen: bool,
    pub abort_on_parry: bool,
    pub target_sized: bool,
}

impl RedeemedMultiHitSwing {
    /// Builds a monotonic multi-hit tracker directly from a parsed MDL [`tsl_formats::mdl::Animation`].
    pub fn from_animation(
        attacker: usize,
        target: Option<usize>,
        animation: &tsl_formats::mdl::Animation,
        attacks: Vec<AttackData>,
        abort_on_parry: bool,
        target_sized: bool,
    ) -> Self {
        let events = tsl_anim::sorted_timed_events(&animation.events);
        Self {
            attacker,
            target,
            animation: animation.name.clone(),
            cursor: tsl_anim::HitCursor::new(&animation.name, animation.length, false),
            events,
            attacks,
            seen: false,
            abort_on_parry,
            target_sized,
        }
    }

    /// Advances the swing's monotonic cursor to `clip_clock_s` and returns every newly crossed event.
    pub fn advance_to(&mut self, clip_clock_s: f32) -> Vec<tsl_anim::FiredAnimEvent> {
        self.cursor.advance_to(&self.events, clip_clock_s)
    }

    /// Resolves the [`AttackData`] corresponding to 1-based `hit_ordinal` (clamped to the last
    /// entry when the clip has more hit events than attack records).
    pub fn attack_for_ordinal(&self, hit_ordinal: u16) -> Option<AttackData> {
        if self.attacks.is_empty() {
            return None;
        }
        let idx = usize::from(hit_ordinal.saturating_sub(1)).min(self.attacks.len() - 1);
        Some(self.attacks[idx])
    }
}

/// Pure opt-in helper advancing a multi-hit swing tracker when `mode == CombatAnimMode::Redeemed`.
/// Returns an empty `Vec` immediately in `CombatAnimMode::Vanilla` (100% bit-identical no-op).
pub fn advance_redeemed_multi_hit(
    mode: tsl_anim::CombatAnimMode,
    swing: &mut RedeemedMultiHitSwing,
    clip_clock_s: f32,
) -> Vec<tsl_anim::FiredAnimEvent> {
    if mode.is_vanilla() {
        return Vec::new();
    }
    swing.advance_to(clip_clock_s)
}

/// The rooms' walkmesh faces in world space with their surfacemat.2da rows (the projectiles'
/// ground).
type GroundFaces = Rc<Vec<([Vec3; 3], u32)>>;

/// A swing waiting for its animation's "hit" event (the attack data it carries).
#[derive(Clone, Debug)]
pub struct Swing {
    pub attacker: usize,
    pub target: Option<usize>,
    pub animation: String,
    pub event: f32,
    pub data: AttackData,
    pub next: bool,
    pub seen: bool,
    /// appearance.2da ABORTONPARRY of the attacker.
    pub abort_on_parry: bool,
    /// of the target: its MODELTYPE starts with S or L.
    pub target_sized: bool,
}

fn trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TSL_COMBAT_FX_TRACE").is_some_and(|v| v != "0"))
}

impl CombatFx {
    pub(crate) fn note(&mut self, line: String) {
        if trace() {
            println!("combat_fx: {line}");
        }
        self.log.push(line);
        if self.log.len() > 512 {
            self.log.drain(..256);
        }
    }
}

/// The creature's MDL node, by name (case blind), as (instance, node).
/// Mirrors vanilla `Gob::virtual method`: `"root"` always resolves to the model's root node
/// regardless of the root node's authored MDL name (e.g., weapon resref names).
fn node_of(scene: &Scene, instance: usize, name: &str) -> Option<(usize, usize)> {
    let model = &scene.instances.get(instance)?.model;
    let node = if name.eq_ignore_ascii_case("root") {
        model.nodes.iter().position(|n| n.parent.is_none())
    } else {
        model.find(name)
    };
    node.map(|n| (instance, n))
}

fn node_world(scene: &Scene, at: (usize, usize)) -> Option<[f32; 3]> {
    scene.instances.get(at.0)?.world.get(at.1).map(|m| m.w_axis.truncate().to_array())
}

/// Droid and humanoid fallback weapon/hand/blaster-tip node names when a creature lacks a
/// direct `rbullet`/`lbullet` node or attached weapon `bullethook` (for example single-gun
/// Peragus mining droids `c_drdminesm`/`c_drdminelg`/`c_mk2_drd`/`c_drdmkone`/`c_drdwar`
/// firing off-hand or hookless droids `c_drdmktwo`/`c_drdprot`).
const RIGHT_MUZZLE_FALLBACKS: &[&str] = &[
    "rhand",
    "rhand_g",
    "rgun",
    "blaster_r",
    "blaster1",
    "blastr03",
    "rhanddrd",
    "r_fcylndr_02",
    "forearmr",
    "r_lowerarm",
    "rhnd",
    "r_arm",
    "lhand",
    "lhand_g",
    "lgun",
    "blaster_l",
    "blaster02",
    "l_fcylndr_03",
    "l_arm",
    "handconjure",
    "handconjur",
];

const LEFT_MUZZLE_FALLBACKS: &[&str] = &[
    "lhand",
    "lhand_g",
    "lgun",
    "blaster_l",
    "blaster02",
    "l_fcylndr_03",
    "l_arm",
    "rhand",
    "rhand_g",
    "rgun",
    "blaster_r",
    "blaster1",
    "blastr03",
    "rhanddrd",
    "r_fcylndr_02",
    "forearmr",
    "r_lowerarm",
    "rhnd",
    "r_arm",
    "handconjure",
    "handconjur",
];

/// Resolves the best projectile muzzle node `(instance, node)` for `attacker` and `hand`:
/// 1. Vanilla `origin_hook` (`lbullet`/`rbullet`/`impact` or attached weapon `bullethook`).
/// 2. Cross-fallback to the other bullet hook or held weapon `bullethook` so single-blaster
///    mining droids (`c_drdminesm`, `c_drdminelg`, `c_mk2_drd`, `c_drdmkone`, `c_drdwar`)
///    still fire from their gun muzzle on off-hand shots instead of bounding-box center.
/// 3. Retail droid/humanoid blaster/hand/arm tip nodes (`c_drdmktwo` `R_FCylndr_02`/`L_FCylndr_03`,
///    `c_drdprot` `RHnd`/`LHand`, `rhand`/`lhand`, `handconjure`).
fn resolve_muzzle_node(scene: &Scene, attacker: usize, hand: u32) -> (Hook, Option<(usize, usize)>) {
    let has = |n: &str| node_of(scene, attacker, n).is_some();
    let hook = origin_hook(hand, has("lbullet"), has("rbullet"));
    let primary = match hook {
        Hook::Creature(n) => node_of(scene, attacker, n),
        Hook::Item { right } => held_item(scene, attacker, right).and_then(|i| node_of(scene, i, "bullethook")),
        Hook::None => None,
    };
    if primary.is_some() {
        return (hook, primary);
    }
    if matches!(hand, 0 | 1) {
        let other_bullet = if hand == 1 { "rbullet" } else { "lbullet" };
        if let Some(at) = node_of(scene, attacker, other_bullet) {
            return (Hook::Creature(other_bullet), Some(at));
        }
        let other_right = hand == 1;
        if let Some(at) = held_item(scene, attacker, other_right).and_then(|i| node_of(scene, i, "bullethook")) {
            return (Hook::Item { right: other_right }, Some(at));
        }
        let fallbacks = if hand == 1 { LEFT_MUZZLE_FALLBACKS } else { RIGHT_MUZZLE_FALLBACKS };
        for &name in fallbacks {
            if let Some(at) = node_of(scene, attacker, name) {
                return (Hook::Creature(name), Some(at));
            }
        }
    }
    (hook, None)
}

/// The item in a creature's hand: the visible item instance attached at its "rhand" / "lhand".
fn held_item(scene: &Scene, creature: usize, right: bool) -> Option<usize> {
    let hand = if right { "rhand" } else { "lhand" };
    let node = scene.instances.get(creature)?.model.find(hand)?;
    (0..scene.instances.len()).find(|&i| {
        scene.instances[i].placed.kind == ObjectKind::Item
            && !scene.instances[i].hidden
            && scene.instances[i].attach == Some((creature, node))
    })
}

impl Scene {
    pub(crate) fn fx_res(&mut self) -> Option<&mut Resources> {
        if self.combat_fx.res.is_none() {
            let s = self.vfx.source.as_ref()?;
            self.combat_fx.res = Resources::new(&s.game, s.module.as_deref(), &s.pack).ok();
            if let Some(res) = self.combat_fx.res.as_mut() {
                self.combat_fx.combat_animations = res.table("combatanimations");
                self.combat_fx.ammunition = res.table("ammunitiontypes");
                self.combat_fx.visual_effects = res.table("visualeffects");
                self.combat_fx.appearance = res.table("appearance");
                self.combat_fx.forceshields = res.table("forceshields");
                self.combat_fx.surfacemat = res.table("surfacemat");
                self.combat_fx.footstepsounds = res.table("footstepsounds");
            }
        }
        self.combat_fx.res.as_mut()
    }

    /// Where an instance's node stands (its model's node of that name, in the world).
    pub(crate) fn node_position(&self, instance: usize, name: &str) -> Option<[f32; 3]> {
        node_of(self, instance, name).and_then(|a| node_world(self, a))
    }

    /// World-space projectile muzzle origin for a creature's weapon/blaster/hand (`hand`:
    /// `0` = right, `1` = left, `2` = impact), resolving weapon `bullethook`, creature
    /// `rbullet`/`lbullet` (with single-blaster droid cross-fallback), and droid/humanoid
    /// hand/blaster tip nodes so mining droids never fire from model bounding-box center.
    pub fn creature_muzzle_world(&self, instance: usize, hand: u32) -> Option<[f32; 3]> {
        let (_, at) = resolve_muzzle_node(self, instance, hand);
        at.and_then(|a| node_world(self, a))
    }

    /// A model for a bolt, a flash or sparks: a pooled one, else a new instance, hidden.
    pub(crate) fn fx_spawn(&mut self, model: &str) -> Option<usize> {
        if let Some(k) = self.combat_fx.pool.iter().position(|(m, _)| m.eq_ignore_ascii_case(model)) {
            let (_, i) = self.combat_fx.pool.remove(k);
            self.fx_reset(i);
            return Some(i);
        }
        let placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: model.to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: model.to_string(),
            weapons: Vec::new(),
            client: None,
        };
        self.fx_res()?;
        let mut res = self.combat_fx.res.take()?;
        let i = self.add(&mut res, placed, None);
        self.combat_fx.res = Some(res);
        let i = i?;
        self.fx_reset(i);
        Some(i)
    }

    fn fx_reset(&mut self, i: usize) {
        let time = self.time;
        let inst = &mut self.instances[i];
        inst.animations.clear();
        inst.then = None;
        inst.overlay = None;
        inst.once = false;
        inst.clock = 0.0;
        inst.rate = 1.0;
        inst.weight = 1.0;
        inst.transition = 0.0;
        inst.started = time;
        inst.pose = None;
        inst.attach = None;
        inst.attach_mode = 0;
        inst.hidden = true;
        for e in self.emitters.iter_mut().filter(|e| e.instance == i) {
            e.emitter = crate::particles::Emitter::new(e.emitter.def.clone(), e.emitter.base.clone());
            e.anim_time = None;
        }
    }

    pub(crate) fn fx_release(&mut self, i: usize) {
        self.instances[i].hidden = true;
        self.instances[i].attach = None;
        self.clear_instance_emitters(i);
        let name = self.instances[i].placed.model.clone();
        self.combat_fx.pool.push((name, i));
    }

    /// Plays `name` on a model once (Gob::PlayAnimation flag 1) or looping.
    pub(crate) fn fx_play(&mut self, i: usize, name: &str, once: bool) {
        let time = self.time;
        let inst = &mut self.instances[i];
        self.combat_fx.event_time.remove(&i);
        if let Some(a) = crate::anim::find_animation(&inst.chain, name) {
            inst.animations = vec![a.name.clone()];
            inst.once = once;
            inst.started = time;
            inst.clock = 0.0;
            inst.rate = 1.0;
        }
    }

    /// AddFireForgetAnimation's kind 1 for an attack animation the update brought with its
    /// round: the attacker's swing (the row its resolver picked, over the first attack's +8 ms),
    /// the target's reaction, the "hit" event to wait for. `instance_of` finds an object's
    /// client creature.
    /// `appearance_of` gives an object's appearance.2da row (ABORTONPARRY, MODELTYPE).
    pub fn client_attack_round(&mut self, attacker: usize, animation: u16, row: u16, attacks: &[AttackData], appearance_of: &dyn Fn(u32) -> Option<usize>, instance_of: &dyn Fn(u32) -> Option<usize>) {
        let Some(first) = attacks.first().copied() else { return };
        self.fx_res();
        // finds the target's client object first; without one it
        // returns 0 and AddFireForgetAnimation frees the data: no swing, no sound, no rand.
        let Some(target) = instance_of(first.target) else {
            self.combat_fx.note(format!("swing row {row} ({animation:#x}) of {:#x}: no client object for the target {:#x}, nothing played", first.attacker, first.target));
            return;
        };
        let target = Some(target);
        let target_sized = appearance_of(first.target).is_some_and(|r| self.sized(r));
        let abort_on_parry = appearance_of(first.attacker).is_some_and(|r| self.appearance_int(r, "abortonparry") != 0);
        let class = target.and_then(|t| self.instances[t].client.as_ref()).map(|c| if target_sized { 0 } else { c.anim.set.stance }).unwrap_or(0);
        let unarmed_style = self.instances[attacker].client.as_ref().is_some_and(|c| c.anim.set.unarmed_style);
        let reaction = match self.combat_fx.combat_animations.as_deref() {
            Some(t) => reaction_row(t, row, first.reaction, class, unarmed_style),
            None => READY,
        };
        let swing_ms = first.swing_ms;
        let swing_anim = self.client_anim_name(attacker, row);
        self.spawn_special_attack_timed(attacker, first.special, first.ranged != 0, Some(swing_ms), swing_anim);
        // The swing on the attacker (its speed: the animation's length over the time).
        self.client_attack(attacker, row, swing_ms as u32);
        let speed = self.client_length_ms(attacker, row).map(|l| if swing_ms == 0 { 0.0 } else { l / swing_ms as f32 }).unwrap_or(1.0);
        // The reaction on the target: a choreographed melee attack aborts the target's queue
        // and inserts it; otherwise only over a looping animation.
        if let Some(t) = target
            && reaction != READY
        {
            let choreographed = animation == 0x277d && first.ranged == 0;
            self.client_insert_reaction(t, reaction, swing_ms as u32, speed, choreographed);
        }
        self.combat_fx.note(format!("swing row {row} ({animation:#x}) {swing_ms} ms, result {}, reaction {:#x} -> row {reaction}", first.result, first.reaction));
        // The swing sound (PlayHitSound(data, 1)); for a melee attack the attacker's battle cry
        // the player's always, anyone else's when rand % 5 is 0: sound set entry 10, 11 or 12
        // by rand % 3 (logged; the rand calls are the game's, in its order).
        // PlayHitSound(data, 1) returns at once (its second flag skips the sound): the swing's
        // sounds are the animation's SwingShort / SwingLong / SwingTwirl events (`swing_sounds`).
        if first.ranged == 0 && (first.attacker == self.combat_fx.player || self.rand.rand() % 5 == 0) {
            let entry = 10 + self.rand.rand() % 3;
            self.combat_fx.note(format!("sound: battle cry {entry} of {:#x}", first.attacker));
            let server = self.combat_fx.states.get(&first.attacker).map(|s| (false, s.hit_points));
            crate::sound_calls::push(crate::sound_calls::Call::SoundSet { object: first.attacker, entry: entry as u16, server });
        }
        // The "hit" event of the swing's animation.
        if let Some((name, event)) = self.client_event(attacker, row, "hit") {
            self.combat_fx.swings.push(Swing { attacker, target, animation: name, event, data: first, next: attacks.len() > 1, seen: false, abort_on_parry, target_sized });
        }
    }

    /// PlayHitSound(data, 0) for the swing's hit (`parry`: a parried or deflected result against a
    /// parrying target): the single rand % 2 it draws, and the call for the sound.
    fn hit_sound(&mut self, s: &Swing, parry: bool) {
        let d = s.data;
        let Some(target) = s.target else { return };
        let digit = self.rand.rand() as u32 % 2;
        let weapon_class = self.instances[s.attacker].client.as_ref().map_or(0, |c| c.anim.set.stance);
        crate::sound_calls::push(crate::sound_calls::Call::Hit(crate::sound_calls::Hit {
            attacker: d.attacker,
            target: d.target,
            target_kind: self.instances[target].placed.kind,
            attack_kind: d.kind,
            weapon_class,
            parry,
            digit,
            force_shield: self.combat_fx.shielded.contains(&d.target),
        }));
    }

    /// RegisterCallbacks' sound events (SwingShort, SwingLong, SwingTwirl, Clash, HitParry
    /// to into ): a creature's animation passing one draws rand % count
    /// whichever animation it is. Looked at each frame like the effects' "detonate" events.
    fn swing_sounds(&mut self) {
        let creatures: Vec<usize> = (0..self.instances.len()).filter(|&i| self.instances[i].client.is_some() && self.instances[i].placed.object.is_some()).collect();
        for i in creatures {
            let inst = &self.instances[i];
            let object = inst.placed.object.map_or(0, |o| o.0);
            // Check base animation channel.
            let mut fired: Vec<&'static str> = Vec::new();
            if let Some(name) = inst.animations.first().cloned()
                && let Some(a) = crate::anim::find_animation(&inst.chain, &name)
                && a.events.iter().any(|e| tsl_audio::combat::swing_count(&e.name).is_some())
            {
                let t = crate::scene::channel_time(inst.clock, a.length, inst.once);
                let last = self.combat_fx.swing_time.get(&i).filter(|(n, _)| n.eq_ignore_ascii_case(&name)).map(|&(_, l)| l);
                let passed = |e: f32| match last {
                    None => e <= t,
                    Some(l) if l <= t => e > l && e <= t,
                    Some(l) => e > l || e <= t,
                };
                fired.extend(
                    a.events
                        .iter()
                        .filter(|e| passed(e.time))
                        .filter_map(|e| tsl_audio::combat::SWING_EVENTS.iter().find(|(n, _)| n.eq_ignore_ascii_case(&e.name)).map(|(n, _)| *n)),
                );
                self.combat_fx.swing_time.insert(i, (name, t));
            } else {
                self.combat_fx.swing_time.remove(&i);
            }
            // Also check overlay channel (e.g. moving flourish `0x27ad`).
            if let Some(ov) = inst.overlay.as_ref()
                && let Some(a) = crate::anim::find_animation(&inst.chain, &ov.name)
                && a.events.iter().any(|e| tsl_audio::combat::swing_count(&e.name).is_some())
            {
                let t = crate::scene::channel_time(ov.clock, a.length, ov.flags & 1 != 0);
                let last = self.combat_fx.overlay_swing_time.get(&i).filter(|(n, _)| n.eq_ignore_ascii_case(&ov.name)).map(|&(_, l)| l);
                let passed = |e: f32| match last {
                    None => e <= t,
                    Some(l) if l <= t => e > l && e <= t,
                    Some(l) => e > l || e <= t,
                };
                fired.extend(
                    a.events
                        .iter()
                        .filter(|e| passed(e.time))
                        .filter_map(|e| tsl_audio::combat::SWING_EVENTS.iter().find(|(n, _)| n.eq_ignore_ascii_case(&e.name)).map(|(n, _)| *n)),
                );
                self.combat_fx.overlay_swing_time.insert(i, (ov.name.clone(), t));
            } else {
                self.combat_fx.overlay_swing_time.remove(&i);
            }
            for event in fired {
                let count = tsl_audio::combat::swing_count(event).unwrap_or(1);
                let digit = self.rand.rand() as u32 % count;
                crate::sound_calls::push(crate::sound_calls::Call::Swing { object, event, digit });
            }
        }
    }

    /// : the swing's "hit" event.
    fn hit_event(&mut self, s: &Swing) {
        let d = s.data;
        if d.ranged != 0 {
            return;
        }
        let Some(target) = s.target else { return };
        let humanoid = self.instances[target].client.as_ref().map(|c| c.anim.set.humanoid);
        let creature = humanoid.is_some();
        if d.hit() {
            self.combat_fx.note(format!("sound: hit on {:#x}", d.target));
            self.hit_sound(s, false);
            // The flinch and the pain (`hit_reaction`).
            let t = HitTarget {
                creature,
                sized: s.target_sized,
                humanoid: humanoid.unwrap_or(false),
                state: self.combat_fx.states.get(&d.target).copied().unwrap_or_default(),
                player: d.target == self.combat_fx.player,
            };
            let r = hit_reaction(&d, &t, &mut self.rand);
            if r.flinch {
                self.client_flinch(target);
            }
            if let Some(entry) = r.pain {
                self.combat_fx.note(format!("sound: pain {entry} of {:#x}", d.target));
                crate::sound_calls::push(crate::sound_calls::Call::SoundSet { object: d.target, entry: entry as u16, server: Some((false, t.state.hit_points)) });
            }
        } else if matches!(d.result, 8 | 4) && self.animation_parry(target) {
            self.combat_fx.note(format!("sound: clash on {:#x}", d.target));
            self.hit_sound(s, true);
            if s.abort_on_parry {
                self.client_abort(s.attacker);
            }
            if s.next {
                self.client_abort(target);
            }
        }
        if d.hit() && creature {
            // The direction: the attacker's position less the target's.
            let from = self.instances[s.attacker].base.w_axis.truncate();
            let me = self.instances[target].base.w_axis.truncate();
            self.spawn_hit_visual(target, &d, sub(from.to_array(), me.to_array()), "impact");
        } else if d.hit() && matches!(self.instances[target].placed.kind, ObjectKind::Door | ObjectKind::Placeable) {
            let kind = self.instances[target].placed.kind;
            let at = node_of(self, target, "lookathook")
                .or_else(|| node_of(self, target, "impact"))
                .and_then(|a| node_world(self, a))
                .unwrap_or_else(|| {
                    let base = self.instances[target].base.w_axis.truncate();
                    let z_off = if kind == ObjectKind::Door { 1.1 } else { 0.55 };
                    (base + Vec3::new(0.0, 0.0, z_off)).to_array()
                });
            for visual in [0xfa3u16, 0xfab] {
                self.fire_and_forget(visual, at);
            }
            // Bash impact audio is now resolved once cleanly by `creature_sound.rs` (`Call::Hit`)
            // so we keep only the spark VFX here without emitting a duplicate impact clang.
        }
    }

    /// CSWCArea::ApplyFireAndForgetVisualEffect: a CSWCVisualEffect of the visual at
    /// the point (vfx_point.rs: LoadEffect, SetPosition, SetAnimation(1)); its frames run in
    /// `combat_fx_frame` until it is deleted.
    pub(crate) fn fire_and_forget(&mut self, visual: u16, at: [f32; 3]) {
        self.fx_res();
        let mut host = PointHost { scene: self, me: None };
        let made = crate::vfx_point::PointEffect::fire_and_forget(&mut host, i32::from(visual), at);
        let me = host.me;
        let line = match &made {
            Some(e) => format!("fire and forget {visual} at {at:?}: model instance {me:?}, impact {} ms", e.timer),
            None => format!("fire and forget {visual} at {at:?}: its model didn't load"),
        };
        match made {
            Some(e) => {
                // An effect with no model has no anim base: no timer ends it (the engine keeps it
                // for good); redemption keeps the last 64 of those.
                if me.is_none() && self.combat_fx.points.iter().filter(|p| p.0.is_none()).count() >= 64 {
                    let k = self.combat_fx.points.iter().position(|p| p.0.is_none()).unwrap_or(0);
                    self.combat_fx.points.remove(k);
                }
                self.combat_fx.points.push((me, e));
            }
            None => {
                if let Some(i) = me {
                    self.fx_release(i);
                }
            }
        }
        self.combat_fx.note(line);
    }

    /// CSWCVisualEffect::AIUpdate (vfx_point.rs) for each effect at a point, with the frame's
    /// milliseconds; a deleted one gives its model back.
    fn point_effects_frame(&mut self, ms: u32) {
        let mut points = std::mem::take(&mut self.combat_fx.points);
        points.retain_mut(|(me, e)| {
            let mut host = PointHost { scene: self, me: *me };
            if e.ai_update(&mut host, ms) == crate::vfx_point::Frame::Gone {
                if let Some(i) = me.take() {
                    self.fx_release(i);
                }
                return false;
            }
            true
        });
        points.append(&mut self.combat_fx.points);
        self.combat_fx.points = points;
    }

    /// An integer of appearance.2da's row `row` (0 when missing).
    fn appearance_int(&self, row: usize, column: &str) -> u32 {
        match self.combat_fx.appearance.as_deref() {
            Some(t) if row < t.rows() => int_cell(t, Some(row), column),
            _ => 0,
        }
    }

    /// : appearance.2da MODELTYPE's first letter is S or L (either case).
    fn sized(&self, row: usize) -> bool {
        let Some(t) = self.combat_fx.appearance.as_deref() else { return false };
        if row >= t.rows() {
            return false;
        }
        t.get(row, "modeltype").and_then(|v| v.trim().chars().next()).is_some_and(|c| matches!(c, 'S' | 'L' | 's' | 'l'))
    }

    /// CSWCObject::AnimationParry of what the creature shows: animations.2da's
    /// "Parry" of its row (ServerToClientAnimation).
    fn animation_parry(&self, instance: usize) -> bool {
        let Some(c) = self.instances.get(instance).and_then(|i| i.client.as_ref()) else { return false };
        let Some(t) = self.animations.as_deref() else { return false };
        let row = crate::client_anim::server_to_client(c.anim.current, &c.anim.set) as usize;
        row < t.rows() && int_cell(t, Some(row), "parry") != 0
    }

    /// GetAnimationLength of a creature's animation number (ms).
    fn client_length_ms(&mut self, instance: usize, id: u16) -> Option<f32> {
        use crate::client_anim::AnimBase;
        let set = self.instances.get(instance)?.client.as_ref()?.anim.set;
        Some(crate::scene::SceneBase { scene: self, instance, set }.length_ms(id))
    }

    /// The model animation name a creature's animation row plays, if present in its chain.
    fn client_anim_name(&self, instance: usize, id: u16) -> Option<String> {
        let inst = self.instances.get(instance)?;
        let set = inst.client.as_ref()?.anim.set;
        let anim_name = crate::client_anim::animation_name(self.animations.as_deref()?, id, &set)?;
        crate::anim::find_animation(&inst.chain, &anim_name).map(|a| a.name.clone())
    }

    /// The first event named `name` of the animation a creature's number plays: (the
    /// animation's name, the event's time in s).
    fn client_event(&self, instance: usize, id: u16, name: &str) -> Option<(String, f32)> {
        let inst = self.instances.get(instance)?;
        let set = inst.client.as_ref()?.anim.set;
        let anim_name = crate::client_anim::animation_name(self.animations.as_deref()?, id, &set)?;
        let a = crate::anim::find_animation(&inst.chain, &anim_name)?;
        let e = a.events.iter().find(|e| e.name.eq_ignore_ascii_case(name))?;
        Some((a.name.clone(), e.time))
    }

    /// The target's reaction: InsertFireForgetAnimation
    /// for the swing's time at its speed; a choreographed attack aborts the target's queue
    /// first, any other only goes over a looping animation.
    fn client_insert_reaction(&mut self, instance: usize, id: u16, ms: u32, speed: f32, choreographed: bool) {
        self.with_client(instance, |c, base, t| {
            if choreographed {
                c.anim.abort_fire_forget(false, base, t);
            } else if !t.looping(c.anim.current, &c.anim.set) {
                return;
            }
            let now = c.anim.now;
            c.anim.queue.push(crate::client_anim::Queued { id, due: now, time: ms, speed });
        });
    }

    /// CSWCAnimBase::SetOverlayAnimation(id, 1).
    fn client_overlay(&mut self, instance: usize, id: u16) {
        self.with_client(instance, |_, base, _| crate::client_anim::Animator::base_overlay(base, id, true));
    }

    /// The "hit" event's flinch: 0x283e on the overlay layer.
    fn client_flinch(&mut self, instance: usize) {
        self.client_overlay(instance, FLINCH);
    }

    /// AbortFireForgetAnimation(0).
    fn client_abort(&mut self, instance: usize) {
        self.with_client(instance, |c, base, t| c.anim.abort_fire_forget(false, base, t));
    }

    /// SpawnHitVisuals with its first argument 1: visualeffects.2da's
    /// Imp_Impact_Node of the hit's row, hung by position only (mode 3) on the target's node
    /// (`node`, "impact" when empty) in the first of its 12 slots free (none free: nothing)
    /// turned by `hit_turn` of the target's orientation and `direction`, "impact" once.
    pub fn spawn_hit_visual(&mut self, target: usize, d: &AttackData, direction: [f32; 3], node: &str) {
        let row = hit_visual_row(d);
        let Some(table) = self.combat_fx.visual_effects.clone() else { return };
        let Some(r) = row_labelled(&table, &row.to_string()) else { return };
        let Some(col) = table.column("Imp_Impact_Node") else { return };
        let model = table.cell(r, col).trim().to_string();
        if model.is_empty() || model == "****" {
            return;
        }
        if self.combat_fx.sparks.iter().filter(|s| s.2 == target).count() >= 12 {
            return;
        }
        let node = if node.is_empty() { "impact" } else { node };
        let Some(at) = node_of(self, target, node) else { return };
        let Some(i) = self.fx_spawn(&model) else { return };
        let orientation = self.instances[target].base.y_axis.truncate().to_array();
        let [w, x, y, z] = hit_turn(orientation, direction);
        let position = node_world(self, at).unwrap_or([0.0; 3]);
        self.instances[i].attach = Some(at);
        self.instances[i].attach_mode = 3;
        self.instances[i].hidden = false;
        self.instances[i].base = Mat4::from_rotation_translation(Quat::from_xyzw(x, y, z, w), Vec3::from(position));
        self.fx_play(i, "impact", true);
        let length = crate::anim::find_animation(&self.instances[i].chain, "impact").map_or(1.0, |a| a.length);
        self.combat_fx.sparks.push((i, self.time + length, target));
        self.combat_fx.note(format!("sparks {row} ({model}) at {node} of instance {target}"));
    }

    /// with : the special attack's effect on the weapons in hand. The
    /// model named by visualeffects.2da's Imp_Impact_Node of the row `special_attack_row`
    /// gives (nothing for an empty cell) hangs on the item's node "root" (a melee attack) or
    /// "bullethook" (`ranged`) and plays "impact" once; an item keeps one such effect (the old
    /// one is freed), and the left-hand item gets one too in the dual stances 4 and 6.
    pub fn spawn_special_attack(&mut self, attacker: usize, special: u16, ranged: bool) {
        self.spawn_special_attack_timed(attacker, special, ranged, None, None);
    }

    /// `spawn_special_attack` with optional swing duration (ms) and animation name so the weapon
    /// effect ends cleanly with the attack swing instead of lingering on the idle blade.
    pub fn spawn_special_attack_timed(&mut self, attacker: usize, special: u16, ranged: bool, swing_ms: Option<u16>, swing_anim: Option<String>) {
        let Some(stance) = self.instances.get(attacker).and_then(|i| i.client.as_ref()).map(|c| c.anim.set.stance) else { return };
        let row = special_attack_row(special, stance);
        if row == 0 {
            return;
        }
        self.fx_res();
        let Some(table) = self.combat_fx.visual_effects.clone() else { return };
        let Some(r) = row_labelled(&table, &row.to_string()) else { return };
        let Some(col) = table.column("Imp_Impact_Node") else { return };
        let model = table.cell(r, col).trim().to_string();
        if model.is_empty() || model == "****" {
            return;
        }
        let node = if ranged { "bullethook" } else { "root" };
        let hands: &[bool] = if matches!(stance, 4 | 6) { &[true, false] } else { &[true] };
        for &right in hands {
            let Some(item) = held_item(self, attacker, right) else { continue };
            let old: Vec<usize> = self.combat_fx.special_fx.iter().filter(|s| s.item == item).map(|s| s.instance).collect();
            self.combat_fx.special_fx.retain(|s| s.item != item);
            for i in old {
                self.fx_release(i);
            }
            let Some(at) = node_of(self, item, node) else {
                self.combat_fx.note(format!("special attack {special:#x} row {row} ({model}): no {node} node on the item, nothing drawn"));
                continue;
            };
            let Some(i) = self.fx_spawn(&model) else { continue };
            let initial_base = self.instances.get(at.0).and_then(|p| p.world.get(at.1)).copied().unwrap_or(Mat4::IDENTITY);
            self.instances[i].attach = Some(at);
            self.instances[i].attach_mode = 0;
            self.instances[i].hidden = false;
            self.instances[i].base = initial_base;
            self.fx_play(i, "impact", true);
            let length = crate::anim::find_animation(&self.instances[i].chain, "impact").map_or(1.0, |a| a.length);
            let dur = swing_ms
                .filter(|&ms| ms > 0)
                .map_or(length, |ms| length.min(ms as f32 / 1000.0 + 0.05));
            self.combat_fx.special_fx.push(SpecialAttackFx {
                instance: i,
                end: self.time + dur,
                item,
                attacker,
                swing_anim: swing_anim.clone(),
                seen_swing: false,
            });
            self.combat_fx.note(format!("special attack {special:#x}: row {row} ({model}) on the {node} of item instance {item} (dur {dur:.2}s)"));
        }
    }

    /// HandleServerToPlayerSafeProjectileProjectile: a bolt from the attacker's hook
    /// toward the target (or the landing point). `shield` is the target's client creature's
    /// (GetForceShield, its appearance.2da row), None when the client has no creature for it:
    /// a Force shield's bolt (result 10) stops at `shield_radius` of them, else at 0. The
    /// CSWCProjectile is projectile.rs's: the handler's writes, then SetProjectileType.
    #[allow(clippy::too_many_arguments)]
    pub fn launch_bolt(&mut self, attacker: usize, target: Option<usize>, target_id: u32, origin: [f32; 3], point: [f32; 3], travel: u32, result: u8, hand: u32, ammo: u8, sniper: bool, onward: u32, shield: Option<(u32, u32)>) {
        if ammo == 0xff {
            return;
        }
        self.fx_res();
        let (hook, at) = resolve_muzzle_node(self, attacker, hand);
        let start = at.and_then(|a| node_world(self, a)).unwrap_or(origin);
        let Some(table) = self.combat_fx.ammunition.clone() else { return };
        let ammo_row = ammunition(&table, ammo, sniper);
        let Some(model) = ammo_row.model.clone() else { return };
        let Some(i) = self.fx_spawn(&model) else { return };
        self.instances[i].hidden = false;
        let c = course(result);
        let attacker_id = self.instances[attacker].placed.object.map_or(INVALID, |o| o.0);
        // The target's id as the message gives it: the scene's lookups (SceneHost) find its
        // object or, for one the client lacks, none (`target` is that lookup's instance).
        let _ = target;
        let mut object = crate::projectile::Projectile::new();
        let mut host = SceneHost::new(self, Some(i));
        // SetPosition at the hook, SetOrientation along the message's two points, facing 2
        // SetDesiredPositionTimer, the linger 0, SetAnimation(1), the impact
        // sound.
        object.set_position(&mut host, start);
        object.set_orientation(&mut host, normalize(sub(point, origin)));
        object.facing = 2;
        object.set_desired_position_timer(travel);
        object.linger = 0;
        object.set_animation(&mut host, 1);
        object.impact_sound = ammo_row.impact_sound.clone().unwrap_or_default();
        let kind = match c {
            Course::Hit { critical } => {
                object.set_desired_target_object(&mut host, target_id, "impact");
                object.stick_mode = 1;
                object.set_sparks(1, critical as u32, 0);
                1
            }
            Course::Deflected | Course::Back | Course::Shield => {
                object.attacker = attacker_id;
                object.stick_mode = 1;
                object.onward = onward;
                object.set_desired_target_object(&mut host, target_id, "impact_bolt");
                match c {
                    Course::Deflected => {
                        object.landing = point;
                        0xe
                    }
                    Course::Shield => {
                        // SetArea of the target creature's area; the forceshields.2da radius (0
                        // without a client creature for the target).
                        object.in_area = shield.is_some();
                        object.shield_radius = match (shield, host.scene.combat_fx.forceshields.as_deref()) {
                            (Some((row, appearance)), Some(t)) => shield_radius(t, row, appearance),
                            _ => 0.0,
                        };
                        object.landing = point;
                        object.set_sparks(1, 0, 0);
                        0x10
                    }
                    _ => {
                        object.landing = host.scene.instances[attacker].base.w_axis.truncate().to_array();
                        object.set_sparks(1, 0, 0);
                        0xf
                    }
                }
            }
            Course::Miss => {
                object.set_desired_target_object(&mut host, INVALID, "");
                object.desired = point;
                1
            }
        };
        object.set_projectile_type(&mut host, kind);
        // The muzzle flash: ammunitiontypes.2da MuzzleFlash hung by
        // position only (mode 3) on the hook, "impact" once.
        let mut flash = None;
        if let (Some(fm), Some(at)) = (ammo_row.muzzle_flash.clone(), at)
            && let Some(m) = self.fx_spawn(&fm)
        {
            let position = node_world(self, at).unwrap_or(start);
            self.instances[m].attach = Some(at);
            self.instances[m].attach_mode = 3;
            self.instances[m].hidden = false;
            self.instances[m].base = Mat4::from_translation(Vec3::from(position));
            self.fx_play(m, "impact", true);
            flash = Some(m);
        }
        if let Some(s) = &ammo_row.shot_sound {
            self.combat_fx.note(format!("sound: shot {s}"));
            // The shot sound: Play3DOneShotSound at the muzzle, group 15, no height.
            crate::sound_calls::push(crate::sound_calls::Call::Bolt { sound: s.clone(), at: start, group: 15 });
        }
        let now = self.time;
        let landing = object.landing;
        self.combat_fx.note(format!("bolt {model} {c:?} (type {kind:#x}) from {start:?} ({hook:?}) to {:?}, {travel} ms then {onward} ms (on to {landing:?}), at {now:.3} s", object.desired));
        self.combat_fx.projectiles.push(Projectile { instance: Some(i), flash, object, course: Some(c) });
    }

    pub fn launch_spell_projectile(&mut self, caster: usize, spell: u32, target: Option<usize>, end: [f32; 3], ms: Option<u32>) -> usize {
        self.fx_res();
        let Some(spells) = self.combat_fx_spells() else { return 0 };
        let Some(s) = spells.get(spell as usize).cloned() else { return 0 };
        if s.proj == 0 {
            return 0;
        }
        let start = self.instances[caster].base.w_axis.truncate().to_array();
        let kind = s.proj_type;
        let ms = ms.unwrap_or_else(|| {
            let info = tsl_combat::cast::SpellInfo { proj: s.proj, proj_type: s.proj_type, ..Default::default() };
            tsl_combat::cast::travel_ms(&info, sub(end, start), 0)
        });
        let node = match s.proj_spawn {
            1 => "handconjure",
            2 => "headconjure",
            3 => "rhand",
            _ => "root",
        };
        let from = self.node_position(caster, node).unwrap_or([start[0], start[1], (f(start[2]) + 1.0) as f32]);
        let target_id = target.and_then(|t| self.instances[t].placed.object).map_or(INVALID, |o| o.0);
        let model = String::from_utf8_lossy(&s.proj_model[..s.proj_model.iter().position(|&b| b == 0).unwrap_or(16)]).into_owned();
        let way = sub(end, start);
        let along = if f(dot(way, way)) > 1e-5 { normalize(way) } else { [1.0, 0.0, 0.0] };
        let count = if kind == 4 { 5 } else { 1 };
        let mut made = 0;
        for k in 0..count {
            let Some(i) = self.fx_spawn(&model) else { continue };
            self.instances[i].hidden = false;
            let mut object = crate::projectile::Projectile::new();
            let mut host = SceneHost::new(self, Some(i));
            object.set_spell_id(&mut host, spell);
            object.set_position(&mut host, from);
            if k > 0 {
                object.set_orientation(&mut host, along);
            } else if kind != 7 {
                object.set_orientation(&mut host, [0.0, 1.0, 1.0]);
            }
            object.set_desired_position_timer(ms);
            object.set_animation(&mut host, 1);
            object.desired = end;
            if k > 0 || s.item_targeting == 3 {
                object.set_desired_target_object(&mut host, target_id, "");
            }
            object.set_projectile_type(&mut host, kind);
            self.combat_fx.note(format!("spell {spell} projectile {model} (type {kind}) from {from:?} ({node}) to {end:?} over {ms} ms"));
            self.combat_fx.projectiles.push(Projectile { instance: Some(i), flash: None, object, course: None });
            made += 1;
        }
        made
    }

    /// spells.2da as CSWSpellArray::Load reads it (tsl-world's rules_load), at the first use.
    fn combat_fx_spells(&mut self) -> Option<Rc<Vec<tsl_world::rules_load::Spell>>> {
        if self.combat_fx.spells.is_none() {
            let res = self.fx_res()?;
            let mut files = tsl_world::rules_load::Files(|name: &str| res.read(name, "2da").ok().flatten());
            self.combat_fx.spells = tsl_world::rules_load::load_spells(&mut files).ok().map(Rc::new);
        }
        self.combat_fx.spells.clone()
    }

    /// The rooms' walkmesh (AABB) faces in world space with their surfacemat.2da rows: what the
    /// projectiles' ray hits here.
    pub(crate) fn ground_faces(&mut self) -> GroundFaces {
        if let Some(g) = &self.combat_fx.ground {
            return g.clone();
        }
        let mut faces = Vec::new();
        for inst in self.instances.iter().filter(|i| i.placed.kind == ObjectKind::Room) {
            for (i, node) in inst.model.nodes.iter().enumerate() {
                let Some(mesh) = node.mesh().filter(|m| matches!(m.kind, tsl_formats::mdl::MeshKind::Aabb(_))) else { continue };
                let to_world = inst.base * inst.rest_model[i];
                for face in &mesh.faces {
                    let Some(corners) = face.vertices.iter().map(|&v| mesh.vertices.get(v as usize)).collect::<Option<Vec<_>>>() else { continue };
                    faces.push(([0, 1, 2].map(|k| to_world.transform_point3(Vec3::from(*corners[k]))), face.material));
                }
            }
        }
        let g = Rc::new(faces);
        self.combat_fx.ground = Some(g.clone());
        g
    }

    /// The animation events named "detonate" an effect model's channel passed since the last
    /// frame fire its Explosion emitters: MdlNodeEmitter::InternalCreateInstance registers
    /// as the object's handler of the event
    /// "Detonate", the way the bolt's "travel01" (w_laserfire_*:
    /// "detonate" at 0 s) and the impacts' "impact" start their particles. An event at the
    /// channel's start fires on its first frame (as the swings' "hit" event is taken here: at
    /// or after its time); unverified against the Gob's own event dispatch.
    fn fx_events(&mut self) {
        let mut live: Vec<usize> = self.combat_fx.projectiles.iter().flat_map(|p| [p.instance, p.flash]).flatten().collect();
        live.extend(self.combat_fx.sparks.iter().map(|&(i, _, _)| i));
        live.extend(self.combat_fx.points.iter().filter_map(|p| p.0));
        live.extend(self.trap_model_instances());
        for i in live {
            let Some(inst) = self.instances.get(i) else { continue };
            if inst.hidden {
                continue;
            }
            let Some(name) = inst.animations.first().cloned() else { continue };
            let Some(a) = crate::anim::find_animation(&inst.chain, &name) else { continue };
            let t = crate::scene::channel_time(inst.clock, a.length, inst.once);
            let last = self.combat_fx.event_time.get(&i).filter(|(n, _)| n.eq_ignore_ascii_case(&name)).map(|&(_, l)| l);
            let passed = |e: f32| match last {
                None => e <= t,
                Some(l) if l <= t => e > l && e <= t,
                Some(l) => e > l || e <= t,
            };
            let fire = a.events.iter().any(|e| e.name.eq_ignore_ascii_case("detonate") && passed(e.time));
            self.combat_fx.event_time.insert(i, (name, t));
            if fire {
                for e in self.emitters.iter_mut().filter(|e| e.instance == i && e.emitter.def.update == crate::particles::Update::Explosion) {
                    e.emitter.detonate_event();
                }
            }
        }
    }

    /// One frame of the combat visuals, whole milliseconds as the client counts them: the
    /// swings' "hit" events, the bolts (CSWCProjectile::AIUpdate), the sparks running out.
    pub(crate) fn combat_fx_frame(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        self.combat_fx.carry += dt * 1000.0;
        let ms = self.combat_fx.carry.floor();
        self.combat_fx.carry -= ms;
        let ms = ms as u32;
        self.swing_sounds();
        // Every creature's footsteps, through the standalone (combat_scene.rs) + real-time surface VFX & party stride cadence.
        self.fx_res();
        let event_steps = self.peek_pending_footstep_events();
        self.footstep_events();
        self.step_surface_footsteps(dt, &event_steps);
        // Swings: fire when their animation has passed the event.
        let swings = std::mem::take(&mut self.combat_fx.swings);
        let mut kept = Vec::new();
        for mut s in swings {
            let inst = &self.instances[s.attacker];
            let playing = inst.animations.first().is_some_and(|a| a.eq_ignore_ascii_case(&s.animation));
            if playing {
                s.seen = true;
                if inst.clock >= s.event {
                    self.hit_event(&s);
                    continue;
                }
                kept.push(s);
            } else if !s.seen {
                kept.push(s);
            }
        }
        self.combat_fx.swings = kept;
        // Sparks whose "impact" has played out.
        let time = self.time;
        let (done, left): (Vec<_>, Vec<_>) = std::mem::take(&mut self.combat_fx.sparks).into_iter().partition(|&(_, end, _)| time >= end);
        self.combat_fx.sparks = left;
        for (i, _, _) in done {
            self.fx_release(i);
        }
        // Special-attack weapon effects: expire cleanly at `end`, when the weapon is unequipped or
        // hidden, or as soon as the attacker's swing animation finishes and returns to idle/ready.
        let special_fx = std::mem::take(&mut self.combat_fx.special_fx);
        let mut kept_special = Vec::with_capacity(special_fx.len());
        let mut done_special = Vec::new();
        for mut fx in special_fx {
            let item_gone = self.instances.get(fx.item).is_none_or(|it| it.hidden || it.attach.is_none());
            let mut swing_ended = false;
            if let Some(ref anim) = fx.swing_anim {
                let playing = self
                    .instances
                    .get(fx.attacker)
                    .and_then(|a| a.animations.first())
                    .is_some_and(|cur| cur.eq_ignore_ascii_case(anim));
                if playing {
                    fx.seen_swing = true;
                } else if fx.seen_swing {
                    swing_ended = true;
                }
            }
            if time >= fx.end || item_gone || swing_ended {
                done_special.push(fx.instance);
            } else {
                kept_special.push(fx);
            }
        }
        self.combat_fx.special_fx = kept_special;
        for i in done_special {
            self.fx_release(i);
        }
        // Attached sparks/flashes follow their parent node: attach mode 3 preserves the spark's
        // own orientation (position only), while attach mode 0 (e.g. weapon special-attack glow)
        // inherits the full parent transform so weapon-attached emitters follow the swing.
        let hung: Vec<usize> = self
            .combat_fx
            .sparks
            .iter()
            .map(|s| s.0)
            .chain(self.combat_fx.special_fx.iter().map(|s| s.instance))
            .chain(self.combat_fx.projectiles.iter().filter_map(|p| p.flash))
            .collect();
        for i in hung {
            if let Some((parent, node)) = self.instances[i].attach
                && let Some(w) = self.instances.get(parent).and_then(|p| p.world.get(node)).copied()
            {
                if self.instances[i].attach_mode == 3 {
                    let (_, r, _) = self.instances[i].base.to_scale_rotation_translation();
                    let r = if r.is_finite() { r } else { Quat::IDENTITY };
                    self.instances[i].base = Mat4::from_rotation_translation(r, w.w_axis.truncate());
                } else {
                    self.instances[i].base = w;
                }
            }
        }
        if ms == 0 {
            self.fx_events();
            return;
        }
        self.point_effects_frame(ms);
        self.trap_models_frame(ms);
        self.cast_visuals_frame(ms);
        let mut projectiles = std::mem::take(&mut self.combat_fx.projectiles);
        projectiles.retain_mut(|p| self.projectile_frame(p, ms));
        projectiles.append(&mut self.combat_fx.projectiles);
        self.combat_fx.projectiles = projectiles;
        self.fx_events();
    }

    /// CSWCProjectile::AIUpdate for one projectile with the frame's
    /// whole milliseconds; false once it is gone (its model and flash go with it). The
    /// children UpdateCurrentBehavior made join the list with their models (LoadModel of the
    /// spell's ProjModel, AttachToScene, their position, turn and animation).
    fn projectile_frame(&mut self, p: &mut Projectile, ms: u32) -> bool {
        let mut host = SceneHost::new(self, p.instance);
        let frame = p.object.ai_update(&mut host, ms);
        let spawned = std::mem::take(&mut host.spawned);
        for (child, model) in spawned {
            let Some(i) = self.fx_spawn(&model) else { continue };
            self.instances[i].hidden = false;
            let mut host = SceneHost::new(self, Some(i));
            crate::projectile::Host::placed(&mut host, child.position);
            if let Some(turn) = child.turn {
                crate::projectile::Host::turned(&mut host, turn);
            }
            crate::projectile::Host::animation(&mut host, child.animation);
            self.combat_fx.note(format!("child projectile {model} (type {}) from {:?}", child.kind, child.position));
            self.combat_fx.projectiles.push(Projectile { instance: Some(i), flash: None, object: child, course: None });
        }
        if trace()
            && let Some(i) = p.instance
        {
            let particles: usize = self.emitters.iter().filter(|e| e.instance == i).map(|e| e.emitter.particles.len()).sum();
            let line = format!("projectile instance {i} at {:?}, {} ms left, {particles} particles", p.object.position, p.object.timer);
            self.combat_fx.note(line);
        }
        if frame == crate::projectile::Frame::Gone {
            for i in [p.instance.take(), p.flash.take()].into_iter().flatten() {
                self.fx_release(i);
            }
            return false;
        }
        true
    }

    /// Whether a creature shows a fire-and-forget animation (CSWCObject::AnimationFireAndForget
    /// of GetCurrentAnimation).
    fn showing_fire_forget(&self, instance: usize) -> bool {
        let Some(c) = self.instances.get(instance).and_then(|i| i.client.as_ref()) else { return true };
        self.anim_table.fire_and_forget(c.anim.current, &c.anim.set)
    }
}

/// Where a vertical ray at (x, y) meets a triangle (its xy projection holding the point): the
/// plane's z there.
pub(crate) fn vertical_hit(t: [Vec3; 3], x: f32, y: f32) -> Option<f32> {
    let [a, b, c] = t;
    let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
    if d.abs() < 1e-9 {
        return None;
    }
    let l1 = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / d;
    let l2 = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / d;
    let l3 = 1.0 - l1 - l2;
    let e = -1e-5;
    (l1 >= e && l2 >= e && l3 >= e).then_some(l1 * a.z + l2 * b.z + l3 * c.z)
}

/// The scene as CSWCProjectile's functions ask it (projectile.rs `Host`), for one projectile:
/// objects by their ids among the scene's instances, their models' nodes, the client's rand,
/// the rooms' walkmesh as the ground, the projectile's own model (`me`) moved, turned and
/// animated, its sounds as sound calls, its children collected.
pub(crate) struct SceneHost<'a> {
    pub(crate) scene: &'a mut Scene,
    /// The projectile's model.
    me: Option<usize>,
    /// UpdateCurrentBehavior's children and their models.
    spawned: Vec<(crate::projectile::Projectile, String)>,
}

impl<'a> SceneHost<'a> {
    pub(crate) fn new(scene: &'a mut Scene, me: Option<usize>) -> SceneHost<'a> {
        SceneHost { scene, me, spawned: Vec::new() }
    }

    /// The scene instance of an object id (no items in hands: they are the creatures').
    fn instance(&self, id: u32) -> Option<usize> {
        if id == INVALID {
            return None;
        }
        self.scene.instances.iter().position(|i| i.placed.object.is_some_and(|o| o.0 == id) && i.placed.kind != ObjectKind::Item)
    }

    /// The model's Reference nodes (a linked projectile's ends, as a beam's).
    fn references(&self, i: usize) -> Vec<usize> {
        self.scene.instances[i].model.nodes.iter().enumerate().filter(|(_, n)| matches!(n.part, tsl_formats::mdl::Part::Reference(_))).map(|(k, _)| k).collect()
    }
}

impl crate::projectile::Host for SceneHost<'_> {
    fn object(&self, id: u32) -> Option<crate::projectile::Object> {
        let i = self.instance(id)?;
        let inst = &self.scene.instances[i];
        // CGameObject +8: 5 creature, 9 placeable, 10 door (rooms are no game objects).
        let kind = match inst.placed.kind {
            ObjectKind::Creature => 5,
            ObjectKind::Item => 6,
            ObjectKind::Placeable => 9,
            ObjectKind::Door => 10,
            ObjectKind::Room => return None,
        };
        let name = &inst.placed.model;
        Some(crate::projectile::Object {
            kind,
            position: inst.base.w_axis.truncate().to_array(),
            model: true,
            // CSWCPlaceable::LoadModel keeps the model's name from its fifth character
            // CSWCDoor's the whole name.
            placeable: (inst.placed.kind == ObjectKind::Placeable).then(|| name.get(4..).unwrap_or("").to_string()),
            door: (inst.placed.kind == ObjectKind::Door).then(|| name.clone()),
        })
    }

    fn node(&self, id: u32, name: &str) -> Option<[f32; 3]> {
        let i = self.instance(id)?;
        self.scene.node_position(i, name)
    }

    fn rand(&mut self) -> i32 {
        crate::client_anim::Rand::rand(&mut self.scene.rand)
    }

    fn burst_side(&mut self) -> &mut u32 {
        &mut self.scene.combat_fx.burst_side
    }

    /// The ray from 1000 m down to -1000 m meets the highest face over the point first.
    fn ground(&mut self, x: f32, y: f32) -> Option<(f32, i32)> {
        let faces = self.scene.ground_faces();
        let mut best: Option<(f32, u32)> = None;
        for &(t, material) in faces.iter() {
            if let Some(z) = vertical_hit(t, x, y)
                && (-1000.0..=1000.0).contains(&z)
                && best.is_none_or(|(b, _)| z > b)
            {
                best = Some((z, material));
            }
        }
        best.map(|(z, m)| (z, m as i32))
    }

    fn placed(&mut self, position: [f32; 3]) {
        if let Some(i) = self.me {
            let (_, r, _) = self.scene.instances[i].base.to_scale_rotation_translation();
            let r = if r.is_finite() { r } else { Quat::IDENTITY };
            self.scene.instances[i].base = Mat4::from_rotation_translation(r, Vec3::from(position));
        }
    }

    /// CSWCAnimBaseProjectile::SetOrientation: the model turned by YawPitchRoll of the
    /// vector's yaw and pitch (nothing for a vector whose square is below 1e-5).
    fn turned(&mut self, direction: [f32; 3]) {
        if let Some(i) = self.me
            && let Some([w, x, y, z]) = bolt_orientation(direction)
        {
            let t = self.scene.instances[i].base.w_axis.truncate();
            self.scene.instances[i].base = Mat4::from_rotation_translation(Quat::from_xyzw(x, y, z, w), t);
        }
    }

    /// CSWCAnimBaseProjectile::SetAnimation: 0 "default", 1 "travel01", 2 "impact01"
    /// once, 3 "throwout", 4 "throwback", any other number "" (nothing); it answers 1 whether or
    /// not the model has the animation.
    fn animation(&mut self, number: u16) -> bool {
        let Some(i) = self.me else { return false };
        if let Some((name, once)) = crate::projectile::animation_name(number) {
            self.scene.fx_play(i, name, once);
        }
        true
    }

    fn surface_sound(&self, row: i32) -> Option<String> {
        let t = self.scene.combat_fx.surfacemat.as_deref()?;
        if row < 0 || row as usize >= t.rows() {
            return None;
        }
        let v = t.get(row as usize, "sound")?.trim();
        (!v.is_empty() && v != "****").then(|| v.to_string())
    }

    fn sound(&mut self, resref: &str, at: [f32; 3], group: u32) {
        self.scene.combat_fx.note(format!("sound: {resref} at {at:?} (group {group})"));
        crate::sound_calls::push(crate::sound_calls::Call::Bolt { sound: resref.to_string(), at, group: group as u8 });
    }

    fn loop_start(&mut self, resref: &str, at: [f32; 3]) {
        self.scene.combat_fx.note(format!("sound: {resref} looping from {at:?}"));
    }

    fn loop_stop(&mut self) {
        self.scene.combat_fx.note("sound: the loop stops".to_string());
    }

    fn fire_and_forget(&mut self, visual: u16, at: [f32; 3]) {
        self.scene.fire_and_forget(visual, at);
    }

    fn spell(&self, id: u32) -> Option<crate::projectile::Spell> {
        let s = self.scene.combat_fx.spells.as_ref()?.get(id as usize)?;
        let text = |b: &[u8; 16]| String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(16)]).into_owned();
        Some(crate::projectile::Spell { model: text(&s.proj_model), sound: text(&s.proj_sound), orientation: s.proj_orientation })
    }

    fn spawn(&mut self, child: crate::projectile::Projectile, model: &str) {
        self.spawned.push((child, model.to_string()));
    }

    /// A linked projectile's model: its Reference nodes pinned to the
    /// target's node, or to the "dummytarget" point (as vfx.rs pins a beam's).
    fn link(&mut self, target: Option<(u32, &str)>, point: [f32; 3]) {
        let Some(me) = self.me else { return };
        let refs = self.references(me);
        match target {
            Some((id, node)) => {
                if let Some(t) = self.instance(id)
                    && let Some(n) = self.scene.instances[t].model.find(node)
                {
                    self.scene.instances[me].pins = refs.into_iter().map(|k| (k, t, n)).collect();
                }
            }
            None => self.scene.instances[me].pin_points = refs.into_iter().map(|k| (k, Vec3::from(point))).collect(),
        }
    }

    fn has_model(&self) -> bool {
        self.me.is_some()
    }

    /// The deflection's target: a client creature not showing a fire-and-forget animation (the
    /// server creature's dead and 0-hit-point tests are not read here).
    fn deflects(&self, id: u32) -> bool {
        self.instance(id).is_some_and(|t| self.scene.instances[t].client.is_some() && !self.scene.showing_fire_forget(t))
    }

    fn overlay(&mut self, id: u32, animation: u16) {
        if let Some(t) = self.instance(id) {
            self.scene.client_overlay(t, animation);
        }
    }

    /// The impact's target model: a creature's (mode 0), its left-hand item's (mode 2).
    fn stick_model(&self, id: u32, mode: u8) -> Option<bool> {
        let t = self.instance(id)?;
        self.scene.instances[t].client.as_ref()?;
        match mode {
            0 => Some(true),
            2 => held_item(self.scene, t, false).map(|_| true),
            _ => None,
        }
    }

    /// The model hung on the target's node with the
    /// orientation given to its root.
    fn stick(&mut self, id: u32, node: &str, orientation: [f32; 4]) {
        let (Some(me), Some(t)) = (self.me, self.instance(id)) else { return };
        let Some(n) = self.scene.instances[t].model.find(node) else { return };
        let [w, x, y, z] = orientation;
        let at = self.scene.instances[t].world.get(n).map_or(Vec3::ZERO, |m| m.w_axis.truncate());
        self.scene.instances[me].attach = Some((t, n));
        self.scene.instances[me].attach_mode = 3;
        self.scene.instances[me].base = Mat4::from_rotation_translation(Quat::from_xyzw(x, y, z, w), at);
    }

    fn creature(&self, id: u32) -> bool {
        self.instance(id).is_some_and(|t| self.scene.instances[t].placed.kind == ObjectKind::Creature)
    }

    fn hit_visuals(&mut self, id: u32, sparks: u8, hit: crate::projectile::Hit, direction: [f32; 3], hook: &str) {
        let Some(t) = self.instance(id) else { return };
        if sparks != 1 || self.scene.instances[t].client.is_none() {
            return;
        }
        let d = AttackData { result: hit.result, ranged: 1, target: id, damage: hit.damage, ..Default::default() };
        self.scene.spawn_hit_visual(t, &d, direction, hook);
    }
}

/// The scene as CSWCVisualEffect's functions ask it (vfx_point.rs `Host`), for one effect at a
/// point: visualeffects.2da's rows, its model (`me`, an effects' model instance), its
/// animations by CSWCAnimBaseVisualEffect's names, its sounds, the module's camera shake, the
/// player's position and the ground's normal.
pub(crate) struct PointHost<'a> {
    pub(crate) scene: &'a mut Scene,
    pub(crate) me: Option<usize>,
}

impl crate::vfx_point::Host for PointHost<'_> {
    fn row(&self, visual: i32) -> Option<crate::vfx_point::Row> {
        crate::vfx_point::Row::read(self.scene.combat_fx.visual_effects.as_deref()?, visual)
    }

    /// CSWCVisualEffect::LoadModel and CSWCAnimBaseVisualEffect::LoadModel: the model as an
    /// effects' instance, shown.
    fn load_model(&mut self, model: &str) -> bool {
        let Some(i) = self.scene.fx_spawn(model) else { return false };
        self.scene.instances[i].hidden = false;
        self.me = Some(i);
        true
    }

    fn has_anim_base(&self) -> bool {
        self.me.is_some()
    }

    /// CSWCAnimBase::GetAnimationLength: the named animation's length times 1000.
    fn length(&mut self, number: u16) -> f64 {
        let Some(i) = self.me else { return 0.0 };
        crate::anim::find_animation(&self.scene.instances[i].chain, crate::vfx_point::animation_name(number)).map_or(0.0, |a| f64::from(a.length) * 1000.0)
    }

    fn play(&mut self, number: u16, speed: f32, once: bool) {
        let Some(i) = self.me else { return };
        self.scene.fx_play(i, crate::vfx_point::animation_name(number), once);
        self.scene.instances[i].rate = speed;
    }

    fn orient(&mut self, q: [f32; 4]) {
        let Some(i) = self.me else { return };
        let [w, x, y, z] = q;
        let t = self.scene.instances[i].base.w_axis.truncate();
        self.scene.instances[i].base = Mat4::from_rotation_translation(Quat::from_xyzw(x, y, z, w), t);
    }

    fn sound_once(&mut self, resref: &str, at: [f32; 3]) {
        if resref.is_empty() {
            return;
        }
        let at = [at[0], at[1], (f(at[2]) + 1.5) as f32];
        self.scene.combat_fx.note(format!("sound: {resref} at {at:?} (group 13)"));
        crate::sound_calls::push(crate::sound_calls::Call::Bolt { sound: resref.to_string(), at, group: 13 });
    }

    fn loop_start(&mut self, resref: &str) {
        if !resref.is_empty() {
            self.scene.combat_fx.note(format!("sound: {resref} looping"));
        }
    }

    fn shake(&mut self, kind: i32, delay_ms: i32, duration_ms: i32) {
        match kind {
            1 => self.scene.vfx.shake.shake_type1(delay_ms),
            _ => self.scene.vfx.shake.shake_camera(delay_ms, duration_ms),
        }
    }

    fn player(&self) -> Option<[f32; 3]> {
        let id = self.scene.combat_fx.player;
        self.scene.instances.iter().find(|i| i.placed.object.is_some_and(|o| o.0 == id) && i.placed.kind == ObjectKind::Creature).map(|i| i.base.w_axis.truncate().to_array())
    }

    /// The ray from 10 m above to 10 m below meets the highest face there: its normal.
    fn ground_normal(&mut self, at: [f32; 3]) -> Option<[f32; 3]> {
        let faces = self.scene.ground_faces();
        let mut best: Option<(f32, Vec3)> = None;
        for &(t, _) in faces.iter() {
            if let Some(z) = vertical_hit(t, at[0], at[1])
                && (at[2] - 10.0..=at[2] + 10.0).contains(&z)
                && best.is_none_or(|(b, _)| z > b)
            {
                best = Some((z, (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero()));
            }
        }
        best.map(|(_, n)| n.to_array())
    }

    fn detach(&mut self) {
        if let Some(i) = self.me {
            self.scene.instances[i].hidden = true;
        }
    }
}

/// The scene as CSWCSpellCastVisual asks it (cast_visual.rs `Host`) for one creature: the
/// visuals' Gobs as effects' model instances attached to the creature's nodes.
struct CastHost<'a> {
    scene: &'a mut Scene,
    creature: usize,
}

impl crate::cast_visual::Host for CastHost<'_> {
    type Gob = usize;

    fn new_gob(&mut self, model: &str, _kind: &str) -> Option<usize> {
        let i = self.scene.fx_spawn(model)?;
        self.scene.instances[i].hidden = false;
        Some(i)
    }

    fn attach(&mut self, gob: usize, node: &str) {
        let creature = self.creature;
        let at = node_of(self.scene, creature, node).or_else(|| node_of(self.scene, creature, "root"));
        self.scene.instances[gob].attach = at;
        self.scene.instances[gob].attach_mode = 0;
    }

    fn play(&mut self, gob: usize, name: &str, once: bool) {
        self.scene.fx_play(gob, name, once);
    }

    fn remove(&mut self, gob: usize) {
        self.scene.fx_release(gob);
    }

    fn hand(&self) -> [f32; 3] {
        self.scene.node_position(self.creature, "handconjure").unwrap_or_else(|| self.scene.instances[self.creature].base.w_axis.truncate().to_array())
    }

    fn sound(&mut self, resref: &str, at: [f32; 3]) {
        let at = [at[0], at[1], (f(at[2]) + 1.5) as f32];
        crate::sound_calls::push(crate::sound_calls::Call::Bolt { sound: resref.to_string(), at, group: 13 });
    }
}

impl Scene {
    /// The cast message's cast visuals: the
    /// spell's castheadvisual, casthandvisual and castgrndvisual on the caster, its timers
    /// started., the creature's frame that sets both timers to 5000 ms when
    /// a cast animation starts, isn't run by redemption: a caster whose timers are idle gets them
    /// here. Returns the visuals made.
    pub fn load_cast_visual(&mut self, caster: usize, spell: u32) -> usize {
        self.fx_res();
        let Some(spells) = self.combat_fx_spells() else { return 0 };
        let Some(s) = spells.get(spell as usize) else { return 0 };
        let text = |b: &[u8; 16]| String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(16)]).into_owned();
        let visuals = crate::cast_visual::Visuals { head: text(&s.cast_head), hand: text(&s.cast_hand), ground: text(&s.cast_ground) };
        let mut c = self.combat_fx.casts.remove(&caster).unwrap_or_default();
        if !c.running && c.conjure_ms == 0 && c.cast_ms == 0 {
            c.conjure_ms = 5000;
            c.cast_ms = 5000;
        }
        let mut host = CastHost { scene: self, creature: caster };
        c.load_cast_visual(&mut host, &visuals);
        let cast_sound = text(&s.cast_sound);
        if !cast_sound.is_empty() {
            let at = crate::cast_visual::Host::hand(&host);
            crate::cast_visual::Host::sound(&mut host, &cast_sound, at);
        }
        c.running = true;
        let made = c.cast.iter().flatten().count();
        self.combat_fx.note(format!("spell {spell}: cast visuals {visuals:?} on instance {caster}: {made} model(s)"));
        self.combat_fx.casts.insert(caster, c);
        made
    }

    /// for each caster's CSWCSpellCastVisual, with the frame's milliseconds (a conjure
    /// Gob whose "fade" has played out counts as its "donefade" event).
    fn cast_visuals_frame(&mut self, ms: u32) {
        let casters: Vec<usize> = self.combat_fx.casts.keys().copied().collect();
        for caster in casters {
            let Some(mut c) = self.combat_fx.casts.remove(&caster) else { continue };
            for g in c.conjure.iter().flatten().copied().collect::<Vec<_>>() {
                let inst = &self.instances[g];
                let faded = inst.once
                    && inst.animations.first().is_some_and(|a| a.eq_ignore_ascii_case("fade"))
                    && crate::anim::find_animation(&inst.chain, "fade").is_none_or(|a| inst.clock >= a.length);
                if faded {
                    c.done_fade(g);
                }
            }
            let mut host = CastHost { scene: self, creature: caster };
            c.frame(&mut host, ms);
            if c.running || c.conjure.iter().chain(c.cast.iter()).any(Option::is_some) {
                self.combat_fx.casts.insert(caster, c);
            }
        }
    }

    /// Opt-in Phase 3B helper: registers a multi-`"hit"` swing on `attacker` for clip `clip_name`
    /// when `mode == CombatAnimMode::Redeemed`.
    ///
    /// Returns `false` with zero side effects when `mode == CombatAnimMode::Vanilla`, keeping
    /// vanilla single-hit combat 100% untouched & bit-identical.
    pub fn redeemed_register_multi_hit_swing(
        &mut self,
        mode: tsl_anim::CombatAnimMode,
        attacker: usize,
        target: Option<usize>,
        clip_name: &str,
        attacks: Vec<AttackData>,
        abort_on_parry: bool,
        target_sized: bool,
    ) -> bool {
        if mode.is_vanilla() || attacks.is_empty() {
            return false;
        }
        let Some(inst) = self.instances.get(attacker) else { return false };
        let Some(anim) = crate::anim::find_animation(&inst.chain, clip_name) else { return false };
        let swing = RedeemedMultiHitSwing::from_animation(attacker, target, anim, attacks, abort_on_parry, target_sized);
        self.combat_fx.redeemed_swings.push(swing);
        true
    }

    /// Opt-in Phase 3B helper: advances all registered [`RedeemedMultiHitSwing`] trackers using
    /// monotonic [`tsl_anim::HitCursor`] tracking, dispatching `hit_event` for EVERY discrete
    /// `"hit"` / `"hit:<n>"` marker crossed on the frame.
    ///
    /// Complete no-op returning an empty `Vec` when `mode == CombatAnimMode::Vanilla`.
    pub fn redeemed_step_multi_hit_swings(
        &mut self,
        mode: tsl_anim::CombatAnimMode,
    ) -> Vec<tsl_anim::FiredAnimEvent> {
        if mode.is_vanilla() || self.combat_fx.redeemed_swings.is_empty() {
            return Vec::new();
        }
        let mut all_fired = Vec::new();
        let swings = std::mem::take(&mut self.combat_fx.redeemed_swings);
        let mut kept = Vec::new();
        for mut s in swings {
            let Some(inst) = self.instances.get(s.attacker) else {
                continue;
            };
            let playing = inst.animations.first().is_some_and(|a| a.eq_ignore_ascii_case(&s.animation));
            if playing {
                s.seen = true;
                let clock = inst.clock;
                let fired = s.advance_to(clock);
                let total_hits = s.attacks.len();
                for ev in fired {
                    if let Some(ordinal) = ev.hit_ordinal
                        && let Some(data) = s.attack_for_ordinal(ordinal)
                    {
                        let single = Swing {
                            attacker: s.attacker,
                            target: s.target,
                            animation: s.animation.clone(),
                            event: ev.time_s,
                            data,
                            next: usize::from(ordinal) < total_hits,
                            seen: true,
                            abort_on_parry: s.abort_on_parry,
                            target_sized: s.target_sized,
                        };
                        self.hit_event(&single);
                    }
                    all_fired.push(ev);
                }
                if !s.cursor.is_finished() {
                    kept.push(s);
                }
            } else if !s.seen {
                kept.push(s);
            }
        }
        self.combat_fx.redeemed_swings = kept;
        all_fired
    }

    // --- Real-time Sand, Shallow-Water & Per-Surface Footstep VFX + GPU Water Ripple Feed --------

    /// Explicitly configures the active area's coastal water surface elevation (`94.12` on `231tel`)
    /// so concentric water ripple rings and GPU water ripple impacts align with `telos_surface.rs`.
    pub fn set_water_level_z(&mut self, z: f32) {
        self.combat_fx.surface_footsteps.water_level_z = Some(z);
    }

    /// Returns the active coastal water surface elevation (auto-detected on `231tel` or set via [`Self::set_water_level_z`]).
    pub fn water_level_z(&self) -> Option<f32> {
        if let Some(z) = self.combat_fx.surface_footsteps.water_level_z {
            return Some(z);
        }
        let is_231 = self.instances.iter().any(|i| {
            i.placed.kind == ObjectKind::Room && i.placed.model.to_ascii_lowercase().starts_with("231tel")
        });
        is_231.then_some(crate::footstep_fx::TELOS_SURFACE_WATER_Z)
    }

    /// Returns currently active footstep water ripple impacts (ring-buffered, max `16`).
    pub fn active_water_ripples(&self) -> &[crate::footstep_fx::WaterRippleImpact] {
        &self.combat_fx.surface_footsteps.water_ripples
    }

    /// Drains newly emitted water ripple impacts for `telos_surface.rs::push_water_ripple_aged`.
    pub fn drain_water_ripples(&mut self) -> Vec<crate::footstep_fx::WaterRippleImpact> {
        self.combat_fx.surface_footsteps.drain_water_ripples()
    }

    /// Clean 1-line hook for external combat/locomotion systems (e.g. `redeemed_playtest.rs`
    /// `ev.is_footstep()`): evaluates the exact walkmesh surface under `instance`, emits verified
    /// per-surface footstep audio + real-time sand/water VFX, and syncs the creature's stride tracker.
    pub fn trigger_surface_footstep_at_instance(&mut self, instance: usize) -> bool {
        if self
            .instances
            .get(instance)
            .is_none_or(|inst| inst.hidden || inst.attach.is_some())
        {
            return false;
        }
        self.fx_res();
        let inst = &self.instances[instance];
        let pos = inst.base.w_axis.truncate();
        let facing = inst
            .client
            .as_ref()
            .and_then(|c| c.facing.map(Vec3::from))
            .unwrap_or_else(|| inst.base.y_axis.truncate().normalize_or(Vec3::Y));
        let now = self.time;
        let (side, speed) = self
            .combat_fx
            .surface_footsteps
            .trackers
            .entry(instance)
            .or_default()
            .record_event_step(pos, now);
        self.dispatch_surface_footstep(instance, pos, facing, side, speed, true);
        true
    }

    /// Lazily detects the loaded scene's footstep biome (`231tel`/`233tel` surface vs `261tel` polar)
    /// and sets `231tel`'s canonical coastal bay wading elevation (`94.12`) if not explicitly overridden.
    fn detect_footstep_biome(&mut self) -> crate::footstep_fx::AreaFootstepBiome {
        if let Some(biome) = self.combat_fx.surface_footsteps.detected_biome {
            return biome;
        }
        let mut is_231 = false;
        let mut is_233 = false;
        let mut is_261 = false;
        for inst in &self.instances {
            if inst.placed.kind != ObjectKind::Room {
                continue;
            }
            let lower = inst.placed.model.to_ascii_lowercase();
            if lower.starts_with("231tel") {
                is_231 = true;
            } else if lower.starts_with("233tel") {
                is_233 = true;
            } else if lower.starts_with("261tel") {
                is_261 = true;
            }
        }
        let biome = if is_231 || is_233 {
            if is_231 && self.combat_fx.surface_footsteps.water_level_z.is_none() {
                self.combat_fx.surface_footsteps.water_level_z = Some(crate::footstep_fx::TELOS_SURFACE_WATER_Z);
            }
            crate::footstep_fx::AreaFootstepBiome::TelosSurface
        } else if is_261 {
            crate::footstep_fx::AreaFootstepBiome::TelosPolar
        } else {
            crate::footstep_fx::AreaFootstepBiome::Generic
        };
        self.combat_fx.surface_footsteps.detected_biome = Some(biome);
        biome
    }

    /// Read-only peek of which creatures are about to cross `"snd_footstep"` animation events
    /// on this frame (matching `combat_scene.rs::footstep_events` exact predicate without mutating `step_time`).
    fn peek_pending_footstep_events(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (i, inst) in self.instances.iter().enumerate() {
            if inst.hidden || inst.client.is_none() || inst.placed.object.is_none() {
                continue;
            }
            let Some(name) = inst.animations.first() else { continue };
            let Some(a) = crate::anim::find_animation(&inst.chain, name) else { continue };
            if !a.events.iter().any(|e| e.name.eq_ignore_ascii_case("snd_footstep")) {
                continue;
            }
            let t = crate::scene::channel_time(inst.clock, a.length, inst.once);
            let last = self
                .combat_fx
                .step_time
                .get(&i)
                .filter(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|&(_, l)| l);
            let passed = |e: f32| match last {
                None => false,
                Some(l) if l <= t => e > l && e <= t,
                Some(l) => e > l || e <= t,
            };
            let steps = a
                .events
                .iter()
                .filter(|e| e.name.eq_ignore_ascii_case("snd_footstep") && passed(e.time))
                .count();
            if steps > 0 {
                out.push((i, steps));
            }
        }
        out
    }

    /// Queries the highest room walkmesh face at or below `pos.z + 1.0`, returning
    /// `(ground_z, unit_normal, surfacemat_row)`.
    fn ground_surface_and_normal(&mut self, pos: Vec3) -> (f32, Vec3, i32) {
        let faces = self.ground_faces();
        let mut best: Option<(f32, [Vec3; 3], u32)> = None;
        for &(t, material) in faces.iter() {
            if let Some(h) = vertical_hit(t, pos.x, pos.y)
                && h <= pos.z + 1.0
                && best.is_none_or(|(b, _, _)| h > b)
            {
                best = Some((h, t, material));
            }
        }
        match best {
            Some((z, t, m)) => {
                let mut n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
                if n.length_squared() < 0.25 {
                    n = Vec3::Z;
                } else if n.z < 0.0 {
                    n = -n;
                }
                (z, n, m as i32)
            }
            None => (pos.z, Vec3::Z, 4),
        }
    }

    /// Looks up `(footstep_type_row, size_category, is_rolling)` from `appearance.2da` & `footstepsounds.2da`.
    fn creature_footstep_profile(&self, instance: usize) -> (i32, i32, bool) {
        let inst = &self.instances[instance];
        let app_row = inst
            .client
            .as_ref()
            .and_then(|c| c.anim.appearance)
            .or_else(|| {
                inst.placed
                    .object
                    .and_then(|o| self.creature_audio.get(&o.0))
                    .map(|ca| usize::from(ca.appearance))
            });
        let (step_row, size) = match (app_row, self.combat_fx.appearance.as_deref()) {
            (Some(r), Some(app)) if r < app.rows() => {
                let st = app
                    .get(r, "footsteptype")
                    .and_then(|v| v.trim().parse::<i32>().ok())
                    .unwrap_or(0);
                let sz = app
                    .get(r, "sizecategory")
                    .and_then(|v| v.trim().parse::<i32>().ok())
                    .unwrap_or(3);
                (st, sz)
            }
            _ => (0, 3),
        };
        let is_rolling = self
            .combat_fx
            .footstepsounds
            .as_deref()
            .and_then(|fs| (step_row >= 0 && (step_row as usize) < fs.rows()).then(|| fs.get(step_row as usize, "rolling")))
            .flatten()
            .is_some_and(|v| {
                let s = v.trim();
                !s.is_empty() && s != "****"
            });
        (step_row, size, is_rolling)
    }

    /// Lazily mounts the `CLASS_FLYER` synthetic anchor instance and 7 ring-buffered procedural
    /// footstep `SceneEmitter`s (sand/dirt footprints, sunlit sand dust, concentric water ripple
    /// rings + specular glint, sparkling arcing water droplets + spray crown).
    fn ensure_footstep_emitters(&mut self) -> crate::footstep_fx::FootstepEmitterRig {
        if let Some(rig) = self.combat_fx.surface_footsteps.rig {
            return rig;
        }
        let placed = Placed {
            kind: ObjectKind::Placeable,
            object: None,
            model: "__pr_footstep_fx_anchor".to_string(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "__pr_footstep_fx_anchor".to_string(),
            weapons: Vec::new(),
            client: None,
        };
        let anchor = self.add_synthetic_item(
            "__pr_footstep_fx_anchor",
            placed,
            crate::scene::Geometry::default(),
            crate::scene::Material::default(),
            false,
            true,
            true,
        );
        // Set CLASS_FLYER (`0x40`) so `.vis` room culling NEVER hides active beach footprints or water ripples.
        let mut flyer_model = (*self.instances[anchor].model).clone();
        flyer_model.classification |= 0x40;
        let flyer_model = Rc::new(flyer_model);
        self.instances[anchor].model = flyer_model.clone();
        self.instances[anchor].chain = vec![flyer_model];
        if self.gob_flags.sight.len() < self.instances.len() {
            self.gob_flags.sight.resize(self.instances.len(), None);
        }
        if self.gob_flags.hologram.len() < self.instances.len() {
            self.gob_flags.hologram.resize(self.instances.len(), false);
        }

        let built = crate::footstep_fx::build_footstep_emitters();
        let base_idx = self.emitters.len();
        for (_, emitter, texture, fogged) in built {
            self.emitters.push(crate::scene::SceneEmitter {
                instance: anchor,
                node: 0,
                emitter,
                texture: Some(texture),
                fogged,
                anim_time: None,
                target: None,
            });
        }
        let rig = crate::footstep_fx::FootstepEmitterRig {
            anchor_instance: anchor,
            sand_footprints: base_idx,
            dirt_footprints: base_idx + 1,
            snow_footprints: base_idx + 2,
            sand_dust: base_idx + 3,
            snow_puffs: base_idx + 4,
            water_ripples: base_idx + 5,
            water_ripple_glints: base_idx + 6,
            water_droplets: base_idx + 7,
            water_mist: base_idx + 8,
        };
        self.combat_fx.surface_footsteps.rig = Some(rig);
        rig
    }

    /// Emits surface-matched footstep visuals (and optional audio when `emit_audio == true`)
    /// for one foot-plant of creature `instance`.
    fn dispatch_surface_footstep(
        &mut self,
        instance: usize,
        pos: Vec3,
        facing: Vec3,
        side: crate::footstep_fx::FootSide,
        speed: f32,
        emit_audio: bool,
    ) {
        let biome = self.detect_footstep_biome();
        let water_z_opt = self.combat_fx.surface_footsteps.water_level_z;
        let (ground_z, ground_normal, raw_surface) = self.ground_surface_and_normal(pos);
        let surface_kind = crate::footstep_fx::classify_surface_material(
            raw_surface,
            self.combat_fx.surfacemat.as_deref(),
            [pos.x, pos.y, ground_z],
            water_z_opt,
            biome,
        );
        if surface_kind == crate::footstep_fx::SurfaceKind::None {
            return;
        }
        let (step_row, size, is_rolling) = self.creature_footstep_profile(instance);

        // 1. Authentic per-surface footstep audio (for stride-cadence & external triggers;
        //    `footstep_events()` already emitted audio when `emit_audio == false`).
        if emit_audio {
            let rand_val = self.combat_fx.surface_footsteps.next_rand();
            let last_clip = self
                .combat_fx
                .surface_footsteps
                .trackers
                .get(&instance)
                .map(|t| t.last_clip.clone());
            let choice = crate::footstep_fx::resolve_surface_footstep_sound(
                surface_kind,
                raw_surface,
                step_row,
                self.combat_fx.footstepsounds.as_deref(),
                self.combat_fx.surfacemat.as_deref(),
                last_clip.as_deref().filter(|s| !s.is_empty()),
                rand_val,
                speed,
            );
            if let Some(choice) = choice {
                let obj_id = self.instances[instance].placed.object.map(|o| o.0);
                let is_player = obj_id.is_some() && obj_id == Some(self.combat_fx.player);
                let group = crate::footstep_fx::footstep_group(is_player, size);
                crate::sound_calls::push(crate::sound_calls::Call::OneShot {
                    sound: choice.sound.clone(),
                    at: [pos.x, pos.y, ground_z],
                    group,
                    pitch: choice.pitch_variance,
                });
                if let Some(tr) = self.combat_fx.surface_footsteps.trackers.get_mut(&instance) {
                    tr.last_clip = choice.sound;
                }
            }
        }

        // Winged flying creatures don't leave ground bootprints or wading ripples.
        if step_row == 6 || step_row == 7 {
            return;
        }

        // 2. Real-time surface VFX (sand/dirt footprints + dust, shallow-water ripples + splash droplets, grass sprint motes).
        let needs_vfx = surface_kind.is_water()
            || (surface_kind.leaves_footprints() && !is_rolling)
            || (surface_kind == crate::footstep_fx::SurfaceKind::Grass && speed >= 3.0);
        if !needs_vfx {
            return;
        }

        let rig = self.ensure_footstep_emitters();
        let plant = crate::footstep_fx::compute_boot_plant(pos, facing, ground_z, ground_normal, side, speed);
        let time_s = self.time;
        match surface_kind {
            crate::footstep_fx::SurfaceKind::Sand => {
                if ground_normal.z >= 0.84 {
                    let (e_fp, e_dust) = two_emitters_mut(&mut self.emitters, rig.sand_footprints, rig.sand_dust);
                    crate::footstep_fx::emit_sand_or_dirt_step(
                        &mut self.combat_fx.surface_footsteps,
                        &mut e_fp.emitter,
                        &mut e_dust.emitter,
                        &plant,
                        speed,
                        true,
                    );
                }
            }
            crate::footstep_fx::SurfaceKind::Dirt => {
                if ground_normal.z >= 0.84 {
                    let (e_fp, e_dust) = two_emitters_mut(&mut self.emitters, rig.dirt_footprints, rig.sand_dust);
                    crate::footstep_fx::emit_sand_or_dirt_step(
                        &mut self.combat_fx.surface_footsteps,
                        &mut e_fp.emitter,
                        &mut e_dust.emitter,
                        &plant,
                        speed,
                        false,
                    );
                }
            }
            crate::footstep_fx::SurfaceKind::Snow => {
                let (e_fp, e_puff) = two_emitters_mut(&mut self.emitters, rig.snow_footprints, rig.snow_puffs);
                crate::footstep_fx::emit_sand_or_dirt_step(
                    &mut self.combat_fx.surface_footsteps,
                    &mut e_fp.emitter,
                    &mut e_puff.emitter,
                    &plant,
                    speed,
                    true,
                );
            }
            crate::footstep_fx::SurfaceKind::ShallowWater => {
                let water_surface_z = water_z_opt.map_or(ground_z, |wz| wz.max(ground_z));
                let (e_rip, e_glint, e_drop, e_mist) = four_emitters_mut(
                    &mut self.emitters,
                    rig.water_ripples,
                    rig.water_ripple_glints,
                    rig.water_droplets,
                    rig.water_mist,
                );
                crate::footstep_fx::emit_water_step(
                    &mut self.combat_fx.surface_footsteps,
                    &mut e_rip.emitter,
                    &mut e_glint.emitter,
                    &mut e_drop.emitter,
                    &mut e_mist.emitter,
                    &plant,
                    water_surface_z,
                    speed,
                    time_s,
                );
            }
            crate::footstep_fx::SurfaceKind::Grass => {
                let e_dust = &mut self.emitters[rig.sand_dust];
                crate::footstep_fx::emit_grass_sprint_motes(
                    &mut self.combat_fx.surface_footsteps,
                    &mut e_dust.emitter,
                    &plant,
                    speed,
                );
            }
            _ => {}
        }
    }

    /// Per-frame update for real-time sand/water footstep VFX, staggered water ripple rings,
    /// and party-wide stride-cadence coverage (player + following party members + moving NPCs).
    fn step_surface_footsteps(&mut self, dt: f32, event_steps: &[(usize, usize)]) {
        // 1. Advance live GPU water ripple ages and emit ready staggered concentric echo rings.
        let ready_rings = self.combat_fx.surface_footsteps.tick(dt);
        if !ready_rings.is_empty()
            && let Some(rig) = self.combat_fx.surface_footsteps.rig
        {
            let (e_rip, e_glint) = two_emitters_mut(&mut self.emitters, rig.water_ripples, rig.water_ripple_glints);
            for ring in ready_rings {
                crate::footstep_fx::emit_water_ripple_ring(
                    &mut e_rip.emitter,
                    &mut e_glint.emitter,
                    ring.pos,
                    ring.rot_offset,
                    ring.with_glint,
                );
            }
        }

        // 2. Keep the synthetic emitter anchor near the camera/player so `step_particles` always runs at full framerate.
        if let Some(rig) = self.combat_fx.surface_footsteps.rig {
            let focus = self.camera_at.or_else(|| {
                let pid = self.combat_fx.player;
                self.instances
                    .iter()
                    .find(|i| i.placed.kind == ObjectKind::Creature && i.placed.object.is_some_and(|o| o.0 == pid))
                    .map(|i| i.base.w_axis.truncate())
            });
            if let Some(focus) = focus
                && let Some(anchor) = self.instances.get_mut(rig.anchor_instance)
            {
                anchor.base = Mat4::from_translation(focus);
            }
        }

        // 3. Process creatures that fired authentic `"snd_footstep"` animation events this frame.
        let now = self.time;
        for &(i, steps) in event_steps {
            let Some(inst) = self.instances.get(i) else { continue };
            let pos = inst.base.w_axis.truncate();
            let facing = inst
                .client
                .as_ref()
                .and_then(|c| c.facing.map(Vec3::from))
                .unwrap_or_else(|| inst.base.y_axis.truncate().normalize_or(Vec3::Y));
            for _ in 0..steps.min(2) {
                let (side, speed) = self
                    .combat_fx
                    .surface_footsteps
                    .trackers
                    .entry(i)
                    .or_default()
                    .record_event_step(pos, now);
                // Audio was already emitted by `self.footstep_events()` -> `footstep_fx::footstep`.
                self.dispatch_surface_footstep(i, pos, facing, side, speed, false);
            }
        }

        // 4. Party-wide & moving-creature stride cadence pass (covers player, following companions,
        //    `RedeemedPlaytest` combat/exploration, and any locomotion clips without `snd_footstep`).
        let mut stride_fires: Vec<(usize, Vec3, Vec3, crate::footstep_fx::FootSide, f32)> = Vec::new();
        for (i, inst) in self.instances.iter().enumerate() {
            if inst.placed.kind != ObjectKind::Creature || inst.hidden || inst.attach.is_some() {
                continue;
            }
            if inst.client.as_ref().is_some_and(|c| c.ai.dead == Some(true)) {
                continue;
            }
            let anim_lower = inst.animations.first().map(|s| s.to_ascii_lowercase());
            if let Some(ref a) = anim_lower
                && (a.contains("dead")
                    || a.contains("die")
                    || a.contains("prone")
                    || a.contains("knock")
                    || a.contains("sleep")
                    || a.contains("choke")
                    || a.contains("meditate")
                    || a.contains("sit"))
            {
                continue;
            }
            let pos = inst.base.w_axis.truncate();
            let has_event_clip = !inst.external_control
                && inst.client.is_some()
                && inst.placed.object.is_some()
                && inst
                    .animations
                    .first()
                    .and_then(|name| crate::anim::find_animation(&inst.chain, name))
                    .is_some_and(|a| a.events.iter().any(|e| e.name.eq_ignore_ascii_case("snd_footstep")));

            let tracker = self.combat_fx.surface_footsteps.trackers.entry(i).or_default();
            if let Some((side, speed)) = tracker.observe_motion(pos, dt, now, has_event_clip) {
                let facing = inst
                    .client
                    .as_ref()
                    .and_then(|c| c.facing.map(Vec3::from))
                    .unwrap_or_else(|| inst.base.y_axis.truncate().normalize_or(Vec3::Y));
                stride_fires.push((i, pos, facing, side, speed));
            }
        }
        for (i, pos, facing, side, speed) in stride_fires {
            self.dispatch_surface_footstep(i, pos, facing, side, speed, true);
        }
    }
}

fn two_emitters_mut(
    emitters: &mut [crate::scene::SceneEmitter],
    a: usize,
    b: usize,
) -> (&mut crate::scene::SceneEmitter, &mut crate::scene::SceneEmitter) {
    assert_ne!(a, b);
    if a < b {
        let (left, right) = emitters.split_at_mut(b);
        (&mut left[a], &mut right[0])
    } else {
        let (left, right) = emitters.split_at_mut(a);
        (&mut right[0], &mut left[b])
    }
}

fn four_emitters_mut(
    emitters: &mut [crate::scene::SceneEmitter],
    a: usize,
    b: usize,
    c: usize,
    d: usize,
) -> (
    &mut crate::scene::SceneEmitter,
    &mut crate::scene::SceneEmitter,
    &mut crate::scene::SceneEmitter,
    &mut crate::scene::SceneEmitter,
) {
    // Footstep water emitters are pushed contiguously at `base_idx + 3..=6` (`a < b < c < d`).
    assert!(a < b && b < c && c < d && d < emitters.len());
    let (_, tail) = emitters.split_at_mut(a);
    let (s0, tail) = tail.split_at_mut(b - a);
    let (s1, tail) = tail.split_at_mut(c - b);
    let (s2, s3) = tail.split_at_mut(d - c);
    (&mut s0[0], &mut s1[0], &mut s2[0], &mut s3[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combat_animations() -> TwoDA {
        // combatanimations.2da's row 87 as the install has it (hits 1, hit1 500; parry/dodge/
        // damage by class), enough to read the reaction.
        let mut t = TwoDA::new(
            ["hits", "hit1", "parry0", "dodge0", "damage0", "parry1", "dodge1", "damage1", "parry2", "dodge2", "damage2", "parry8", "dodge8", "damage8", "parry10", "dodge10", "damage10"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
        );
        t.push_row("87", ["1", "500", "278", "278", "278", "90", "90", "93", "134", "131", "133", "252", "252", "249", "535", "533", "535"].iter().map(|s| s.to_string()).collect());
        t
    }

    #[test]
    fn the_target_reacts_by_its_class() {
        let t = combat_animations();
        assert_eq!(reaction_row(&t, 87, 0x271c, 2, false), 134);
        assert_eq!(reaction_row(&t, 87, 0x271b, 2, false), 131);
        assert_eq!(reaction_row(&t, 87, 0x271e, 1, false), 93);
        // Unarmed (8) with the attacker's feat 0xcf reads class 10.
        assert_eq!(reaction_row(&t, 87, 0x271e, 8, true), 535);
        assert_eq!(reaction_row(&t, 87, 0x271e, 8, false), 249);
        // The ready stance stays itself; a row without a label reads 0.
        assert_eq!(reaction_row(&t, 87, 0x2711, 2, false), 0x2711);
        assert_eq!(reaction_row(&t, 88, 0x271c, 2, false), 0);
        assert_eq!(reaction_column(0x1234, 3, false).as_deref(), Some("3"));
    }

    #[test]
    fn special_attacks_pick_their_visual_row() {
        for (special, row) in [(0x12, 0xfad), (0x14, 0xfaf), (0x1a, 0xfb0), (0x1f, 0xfc6), (0x4d, 0xfb4), (0x52, 0xfbd), (0x5c, 0xfb6)] {
            for stance in [0, 2, 3, 4, 7, 8] {
                assert_eq!(special_attack_row(special, stance), row, "{special:#x} stance {stance}");
            }
        }
        let split = [(0x11, [0xfbb, 0xfac, 0xfbb]), (0x13, [0xfb9, 0xfae, 0xfb9]), (0x35, [0xfbf, 0xfb1, 0xfbf]), (0x51, [0xfba, 0xfb2, 0xfba]), (0x53, [0xfbc, 0xfb3, 0xfbc]), (0x5b, [0xfbe, 0xfb5, 0xfbe])];
        for (special, rows) in split {
            for (k, stance) in [2u8, 3, 4].into_iter().enumerate() {
                assert_eq!(special_attack_row(special, stance), rows[k], "{special:#x} stance {stance}");
            }
            for stance in [0, 1, 5, 6, 7, 8, 9] {
                assert_eq!(special_attack_row(special, stance), 0, "{special:#x} stance {stance}");
            }
        }
        // No special attack, or one with no effect: none.
        for special in [0, 1, 0x10, 0x15, 0x5d, 0xffff] {
            assert_eq!(special_attack_row(special, 2), 0);
        }
    }

    #[test]
    fn sparks_by_the_attack() {
        let mut d = AttackData::default();
        assert_eq!(hit_visual_row(&d), 4004);
        d.kind = 7;
        assert_eq!(hit_visual_row(&d), 4003);
        d.ranged = 1;
        assert_eq!(hit_visual_row(&d), 4024);
    }

    #[test]
    fn bolts_start_at_the_hooks() {
        assert_eq!(origin_hook(0, true, true), Hook::Creature("rbullet"));
        assert_eq!(origin_hook(0, true, false), Hook::Item { right: true });
        assert_eq!(origin_hook(1, true, false), Hook::Creature("lbullet"));
        assert_eq!(origin_hook(1, false, true), Hook::Item { right: false });
        assert_eq!(origin_hook(2, false, false), Hook::Creature("impact"));
        assert_eq!(origin_hook(3, true, true), Hook::None);
        assert_eq!(course(2), Course::Hit { critical: true });
        assert_eq!(course(4), Course::Miss);
        assert_eq!(course(9), Course::Back);
    }

    #[test]
    fn the_sparks_turn_as_spawn_hit_visuals_turns_them() {
        // A target facing +Y hit from +X: theta = 90 deg; o.y*d.x - o.x*d.y = 1 is not below 0
        // so the turn about Z is -theta, after one radian about X. By hand: q1 = (cos 0.5
        // sin 0.5, 0, 0), q2 = (cos -pi/4, 0, 0, sin -pi/4), the game's product q2 (x) q1.
        let q = hit_turn([0.0, 1.0, 0.0], [5.0, 0.0, 0.0]);
        let want = [0.620_544_6, 0.339_005_5, -0.339_005_5, -0.620_544_6];
        for k in 0..4 {
            assert!((q[k] - want[k]).abs() < 1e-5, "{q:?} vs {want:?}");
        }
        // From -X the sign flips (+theta).
        let q = hit_turn([0.0, 1.0, 0.0], [-5.0, 0.0, 0.0]);
        let want = [0.620_544_6, 0.339_005_5, 0.339_005_5, 0.620_544_6];
        for k in 0..4 {
            assert!((q[k] - want[k]).abs() < 1e-5, "{q:?} vs {want:?}");
        }
        // Straight ahead: theta = 0, Quaternion's identity, only the radian about X.
        let q = hit_turn([0.0, 1.0, 0.0], [0.0, 3.0, 0.0]);
        assert_eq!(q, tsl_world::object::quaternion([1.0, 0.0, 0.0], 1.0));
    }

    /// rand returning a fixed sequence, counting the calls.
    struct Seq(Vec<i32>, usize);
    impl crate::client_anim::Rand for Seq {
        fn rand(&mut self) -> i32 {
            let v = self.0[self.1 % self.0.len()];
            self.1 += 1;
            v
        }
    }

    #[test]
    fn the_hit_event_gates_the_flinch_and_the_pain() {
        let hit = AttackData { result: 1, target: 0x10, ..Default::default() };
        let small = HitTarget { creature: true, sized: true, humanoid: false, state: CreatureState { hit_points: 5, debilitated: false }, player: false };
        let mut r = Seq(vec![5, 3], 0);
        // rand % 5 == 0, then 3 is odd: entry 13.
        assert_eq!(hit_reaction(&hit, &small, &mut r), HitReaction { flinch: true, pain: Some(13) });
        assert_eq!(r.1, 2);
        // Debilitated: no flinch.
        let t = HitTarget { state: CreatureState { hit_points: 5, debilitated: true }, ..small };
        assert!(!hit_reaction(&hit, &t, &mut Seq(vec![1], 0)).flinch);
        // = 1 (humanoid) flinches only on a special attack.
        let t = HitTarget { humanoid: true, ..small };
        assert!(!hit_reaction(&hit, &t, &mut Seq(vec![1], 0)).flinch);
        assert!(hit_reaction(&AttackData { special: 3, ..hit }, &t, &mut Seq(vec![1], 0)).flinch);
        // Not S or L: no flinch.
        assert!(!hit_reaction(&hit, &HitTarget { sized: false, ..small }, &mut Seq(vec![1], 0)).flinch);
        // At 0 hit points (the short, signed) or on the killing blow: no pain, and no rand.
        for (d, t) in [
            (hit, HitTarget { state: CreatureState { hit_points: 0, debilitated: false }, ..small }),
            (hit, HitTarget { state: CreatureState { hit_points: -3, debilitated: false }, ..small }),
            (AttackData { killing_blow: 1, ..hit }, small),
        ] {
            let mut r = Seq(vec![0], 0);
            assert_eq!(hit_reaction(&d, &t, &mut r).pain, None);
            assert_eq!(r.1, 0);
        }
        // Not a client creature (a door): nothing at all.
        let mut r = Seq(vec![0], 0);
        assert_eq!(hit_reaction(&hit, &HitTarget { creature: false, ..small }, &mut r), HitReaction { flinch: false, pain: None });
        assert_eq!(r.1, 0);
        // Anyone else: one draw when rand % 5 isn't 0; the player: no % 5 draw, even 14.
        let mut r = Seq(vec![7], 0);
        assert_eq!(hit_reaction(&hit, &small, &mut r).pain, None);
        assert_eq!(r.1, 1);
        let mut r = Seq(vec![4], 0);
        assert_eq!(hit_reaction(&hit, &HitTarget { player: true, ..small }, &mut r).pain, Some(14));
        assert_eq!(r.1, 1);
    }

    fn forceshields() -> TwoDA {
        // forceshields.2da rows 0 and 6 as the install has them (the columns the radius reads).
        let columns = ["appearance_01", "radius_01", "appearance_02", "radius_02", "appearance_03", "radius_03", "appearance_04", "radius_04"];
        let mut t = TwoDA::new(columns.iter().map(|s| s.to_string()).collect());
        t.push_row("0", ["60", "1.5", "61", "1", "59", "2.5", "65", "1.5"].iter().map(|s| s.to_string()).collect());
        for k in 1..6 {
            t.push_row(&k.to_string(), ["60", "1.5", "61", "1", "59", "2.5", "65", "1.5"].iter().map(|s| s.to_string()).collect());
        }
        t.push_row("6", ["", "", "", "", "", "", "", ""].iter().map(|s| s.to_string()).collect());
        t
    }

    #[test]
    fn the_force_shield_stops_the_bolt_at_its_radius() {
        let t = forceshields();
        assert_eq!(shield_radius(&t, 0, 60), 1.5);
        assert_eq!(shield_radius(&t, 0, 61), 1.0);
        assert_eq!(shield_radius(&t, 0, 59), 2.5);
        assert_eq!(shield_radius(&t, 0, 65), 1.5);
        // No match: N runs to 5, and Radius_05 isn't a column.
        assert_eq!(shield_radius(&t, 0, 6), 0.0);
        // Appearance 0 matches the 0 read before the first read: Radius_00, no column.
        assert_eq!(shield_radius(&t, 0, 0), 0.0);
        // A row without appearances (SHIELD_ENERGY), a row past the table.
        assert_eq!(shield_radius(&t, 6, 60), 0.0);
        assert_eq!(shield_radius(&t, 40, 60), 0.0);
        // GetForceShield: the first type 0x6b, by type order.
        let effect = |kind: u16, ints: Option<Vec<i32>>| {
            let mut g = tsl_rules::game_effect::GameEffect::new(1, 1);
            g.kind = kind;
            g.ints = ints;
            tsl_world::effects::Effect::of(g)
        };
        assert_eq!(force_shield(&[effect(0x10, Some(vec![9])), effect(0x6b, Some(vec![4])), effect(0x6b, Some(vec![2]))]), 4);
        assert_eq!(force_shield(&[effect(0x10, Some(vec![9])), effect(0x70, Some(vec![4]))]), 0);
        assert_eq!(force_shield(&[]), 0);
    }

    #[test]
    fn a_bolt_flies_straight_and_stops_on_its_mark() {
        // Kind 1 (no acceleration): the velocity is the distance over the time left.
        let mut fl = Flight { position: [0.0; 3], desired: [3.0, 4.0, 0.0], timer: 500, frame: 100, velocity: [0.0; 3], acceleration: [0.0; 3], facing: 2 };
        let (p, turn) = fl.move_accelerating([0.0; 3]);
        assert_eq!(fl.velocity, [6.0, 8.0, 0.0]);
        assert_eq!(p, [0.6, 0.8, 0.0].map(|v: f64| v as f32));
        assert_eq!(turn, Some(normalize([0.6, 0.8, 0.0])));
        // A frame longer than the time left would pass the mark: it stops on it.
        let mut fl = Flight { position: [0.0; 3], desired: [1.0, 0.0, 0.0], timer: 10, frame: 50, velocity: [0.0; 3], acceleration: [0.0; 3], facing: 0 };
        let (p, turn) = fl.move_accelerating([0.0; 3]);
        assert_eq!((p, turn), ([1.0, 0.0, 0.0], None));
    }

    #[test]
    fn redeemed_multi_hit_fires_all_hits_without_drops_and_vanilla_is_noop() {
        use tsl_formats::mdl::{Animation, Event, Game};

        let anim = Animation {
            function_pointers: Game::KOTOR2_ANIMATION,
            name: "rk_juyo_spin".into(),
            length: 1.4667,
            transition: 0.25,
            root: "s_redeemed_combat".into(),
            node_count: 1,
            events: vec![
                Event { time: 0.2667, name: "swinglong".into() },
                Event { time: 0.5500, name: "hit".into() },
                Event { time: 0.7667, name: "snd_footstep".into() },
                Event { time: 0.9500, name: "hit:2".into() },
            ],
            nodes: Vec::new(),
        };
        let a1 = AttackData { attacker: 1, target: 2, result: 1, damage: 12, ..Default::default() };
        let a2 = AttackData { attacker: 1, target: 2, result: 2, damage: 24, ..Default::default() };
        let mut swing = RedeemedMultiHitSwing::from_animation(0, Some(1), &anim, vec![a1, a2], false, true);

        // Vanilla mode MUST remain a complete no-op (zero events consumed, cursor stays at 0).
        assert!(advance_redeemed_multi_hit(tsl_anim::CombatAnimMode::Vanilla, &mut swing, 1.5).is_empty());
        assert_eq!(swing.cursor.hits_fired(), 0);

        // Redeemed mode fires both hits across variable frames (including a spike + 0-dt pause) with zero dupes!
        let f1 = advance_redeemed_multi_hit(tsl_anim::CombatAnimMode::Redeemed, &mut swing, 0.60);
        assert_eq!(f1.len(), 2);
        assert_eq!(f1[1].hit_ordinal, Some(1));
        assert_eq!(swing.attack_for_ordinal(1), Some(a1));

        // Hitstop pause at identical clock emits nothing.
        assert!(advance_redeemed_multi_hit(tsl_anim::CombatAnimMode::Redeemed, &mut swing, 0.60).is_empty());

        // Frame spike straight past clip end fires snd_footstep + hit:2 in order!
        let f2 = advance_redeemed_multi_hit(tsl_anim::CombatAnimMode::Redeemed, &mut swing, 2.0);
        assert_eq!(f2.len(), 2);
        assert!(f2[0].is_footstep());
        assert_eq!(f2[1].hit_ordinal, Some(2));
        assert_eq!(swing.attack_for_ordinal(2), Some(a2));
        assert_eq!(swing.cursor.hits_fired(), 2);
    }

    #[test]
    fn node_of_resolves_root_alias_and_held_item_skips_hidden_weapons() {
        use std::rc::Rc;

        let make_model = |root_name: &str, child_name: &str| {
            let src = format!(
                "newmodel {root_name}\nbeginmodelgeom {root_name}\nnode dummy {root_name}\n  parent NULL\nendnode\nnode dummy {child_name}\n  parent {root_name}\nendnode\nendmodelgeom {root_name}\ndonemodel {root_name}\n"
            );
            Rc::new(tsl_formats::mdl::parse_ascii(src.as_bytes(), tsl_formats::mdl::AsciiOptions::default()).expect("valid test ascii mdl"))
        };

        let mut scene = Scene::blank();
        let body_m = make_model("s_male02", "rhand");
        let wpn_old_m = make_model("w_plasmatrch_001", "fx_tip");
        let wpn_new_m = make_model("w_vibrosword_001", "fx_tip");
        let placed = |kind| crate::area::Placed {
            kind,
            object: None,
            model: String::new(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: String::new(),
            weapons: Vec::new(),
            client: None,
        };
        let body = scene.add_instance_for_test(body_m, placed(ObjectKind::Creature), None, false);
        let old_wpn = scene.add_instance_for_test(wpn_old_m, placed(ObjectKind::Item), Some((body, 1)), true);
        let new_wpn = scene.add_instance_for_test(wpn_new_m, placed(ObjectKind::Item), Some((body, 1)), false);

        // `"root"` alias resolves the actual root node of arbitrary weapon models (Improved/Master Crit Strike VFX).
        assert_eq!(node_of(&scene, new_wpn, "root"), Some((new_wpn, 0)));
        assert_eq!(node_of(&scene, new_wpn, "ROOT"), Some((new_wpn, 0)));
        // `held_item` skips hidden/unequipped old weapons and finds the active equipped weapon.
        assert_ne!(old_wpn, new_wpn);
        assert_eq!(held_item(&scene, body, true), Some(new_wpn));
    }

    #[test]
    fn scene_party_wide_telos_sand_and_shallow_water_footsteps_emit_vfx_and_gpu_ripples() {
        use std::rc::Rc;

        let make_creature_model = |name: &str| {
            let src = format!(
                "newmodel {name}\nbeginmodelgeom {name}\nnode dummy {name}\n  parent NULL\nendnode\nendmodelgeom {name}\ndonemodel {name}\n"
            );
            Rc::new(tsl_formats::mdl::parse_ascii(src.as_bytes(), tsl_formats::mdl::AsciiOptions::default()).expect("valid creature mdl"))
        };

        let mut scene = Scene::blank();
        // Inject a synthetic `231telD` room anchor so auto-detection recognizes `231tel` coastal water Z = 94.12.
        let room_m = make_creature_model("231telD");
        let room_placed = crate::area::Placed {
            kind: ObjectKind::Room,
            object: None,
            model: "231telD".into(),
            position: [0.0; 3],
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "231telD".into(),
            weapons: Vec::new(),
            client: None,
        };
        scene.add_instance_for_test(room_m, room_placed, None, false);

        // Build two adjacent walkmesh quads in `combat_fx.ground`:
        // - South quad (`Y = 285..300`, `Z = 94.10`): `mat 1` (231telD beach sand)
        // - North quad (`Y = 300..320`, `Z = 94.06`): `mat 13` (231telD shallow coastal water)
        let sand_a = [Vec3::new(340.0, 285.0, 94.10), Vec3::new(370.0, 285.0, 94.10), Vec3::new(370.0, 300.0, 94.10)];
        let sand_b = [Vec3::new(340.0, 285.0, 94.10), Vec3::new(370.0, 300.0, 94.10), Vec3::new(340.0, 300.0, 94.10)];
        let water_a = [Vec3::new(340.0, 300.0, 94.06), Vec3::new(370.0, 300.0, 94.06), Vec3::new(370.0, 320.0, 94.06)];
        let water_b = [Vec3::new(340.0, 300.0, 94.06), Vec3::new(370.0, 320.0, 94.06), Vec3::new(340.0, 320.0, 94.06)];
        scene.combat_fx.ground = Some(Rc::new(vec![(sand_a, 1), (sand_b, 1), (water_a, 13), (water_b, 13)]));

        let make_actor = |obj_id: u32, pos: [f32; 3]| crate::area::Placed {
            kind: ObjectKind::Creature,
            object: Some(tsl_world::ObjectId(obj_id)),
            model: "pmbim".into(),
            position: pos,
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: "actor".into(),
            weapons: Vec::new(),
            client: None,
        };
        let player = scene.add_instance_for_test(make_creature_model("pmbim"), make_actor(10, [350.0, 288.0, 94.10]), None, false);
        let companion = scene.add_instance_for_test(make_creature_model("p_atton"), make_actor(11, [353.0, 287.0, 94.10]), None, false);
        scene.combat_fx.player = 10;
        assert_eq!(scene.water_level_z(), Some(crate::footstep_fx::TELOS_SURFACE_WATER_Z));

        // 1. Walk BOTH player and following companion north across the sandy beach (`Y = 288 -> 296`) at 3.5 m/s.
        let mut t = 0.0f32;
        let dt = 1.0 / 30.0;
        for step in 0..70 {
            t += dt;
            let dy = 3.5 * dt * step as f32;
            scene.instances[player].base = Mat4::from_translation(Vec3::new(350.0, 288.0 + dy, 94.10));
            scene.instances[companion].base = Mat4::from_translation(Vec3::new(353.0, 287.0 + dy, 94.10));
            scene.update(t);
        }
        let rig = scene.combat_fx.surface_footsteps.rig.expect("footstep emitter rig mounted on beach");
        let sand_prints = scene.emitters[rig.sand_footprints].emitter.particles.len();
        let sand_dust = scene.emitters[rig.sand_dust].emitter.particles.len();
        assert!(sand_prints >= 8, "both player + companion walking 8m on sand must plant >=8 footprints, got {sand_prints}");
        assert!(sand_dust > 0, "sand footsteps must kick up sunlit dust puffs");
        // Verify BOTH left (frame 0) and right (frame 1) alternating bootprints were planted!
        let has_left = scene.emitters[rig.sand_footprints].emitter.particles.iter().any(|p| p.frame == 0);
        let has_right = scene.emitters[rig.sand_footprints].emitter.particles.iter().any(|p| p.frame == 1);
        assert!(has_left && has_right, "sand footprints must alternate left and right boots");
        // Verify footprints exist along BOTH player X (~350) AND companion X (~353)!
        let player_fp = scene.emitters[rig.sand_footprints].emitter.particles.iter().any(|p| (p.pos.x - 350.0).abs() < 0.5);
        let comp_fp = scene.emitters[rig.sand_footprints].emitter.particles.iter().any(|p| (p.pos.x - 353.0).abs() < 0.5);
        assert!(player_fp && comp_fp, "both player AND following party companion must leave sand footprints");

        // 2. Wade BOTH player and companion north into `231telD` shallow coastal bay (`Y = 301 -> 310`, `mat 13`).
        for step in 0..75 {
            t += dt;
            let dy = 3.5 * dt * step as f32;
            scene.instances[player].base = Mat4::from_translation(Vec3::new(350.0, 301.0 + dy, 94.06));
            scene.instances[companion].base = Mat4::from_translation(Vec3::new(353.0, 300.5 + dy, 94.06));
            scene.update(t);
        }
        let ripples = scene.emitters[rig.water_ripples].emitter.particles.len();
        let drops = scene.emitters[rig.water_droplets].emitter.particles.len();
        assert!(ripples >= 6, "wading player + companion must generate concentric water ripple rings, got {ripples}");
        assert!(drops > 0, "wading player + companion must spray sunlit water droplets");
        assert!(!scene.active_water_ripples().is_empty(), "GPU water ripple feed must populate on shallow water steps");
        let drained = scene.drain_water_ripples();
        assert!(!drained.is_empty(), "drain_water_ripples must hand impacts cleanly to telos_surface.rs");
        assert!(drained.iter().any(|r| (r.world_xy[0] - 350.0).abs() < 0.5));
        assert!(drained.iter().any(|r| (r.world_xy[0] - 353.0).abs() < 0.5));

        // 3. Verify 1-line external trigger hook (`trigger_surface_footstep_at_instance`).
        assert!(scene.trigger_surface_footstep_at_instance(player));
        assert!(!scene.drain_water_ripples().is_empty());
    }

    #[test]
    fn mining_droids_resolve_blaster_and_hand_muzzles_instead_of_center() {
        use std::rc::Rc;

        let make_droid = |name: &str, nodes: &[(&str, [f32; 3])]| {
            let mut src = format!(
                "newmodel {name}\nbeginmodelgeom {name}\nnode dummy {name}\n  parent NULL\nendnode\n"
            );
            for &(n, pos) in nodes {
                src.push_str(&format!(
                    "node dummy {n}\n  parent {name}\n  position {} {} {}\nendnode\n",
                    pos[0], pos[1], pos[2]
                ));
            }
            src.push_str(&format!("endmodelgeom {name}\ndonemodel {name}\n"));
            Rc::new(
                tsl_formats::mdl::parse_ascii(src.as_bytes(), tsl_formats::mdl::AsciiOptions::default())
                    .expect("valid droid ascii mdl"),
            )
        };
        let make_placed = |oid: u32, model: &str, pos: [f32; 3]| crate::area::Placed {
            kind: ObjectKind::Creature,
            object: Some(tsl_world::ObjectId(oid)),
            model: model.into(),
            position: pos,
            facing: 0.0,
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            template: model.into(),
            weapons: Vec::new(),
            client: None,
        };

        let mut scene = Scene::blank();
        // 1. Dual-gun mining droid (c_mk1_drd): distinct rbullet and lbullet muzzle tips.
        let mk1 = scene.add_instance_for_test(
            make_droid("c_mk1_drd", &[("rbullet", [0.45, 0.85, 1.15]), ("lbullet", [-0.45, 0.85, 1.15])]),
            make_placed(101, "c_mk1_drd", [10.0, 20.0, 0.0]),
            None,
            false,
        );
        // 2. Single-blaster Peragus mining droid (c_drdminesm): only rbullet; off-hand (hand=1)
        // must cross-fallback to rbullet instead of returning None / bounding-box center!
        let small = scene.add_instance_for_test(
            make_droid("c_drdminesm", &[("forearmR", [0.35, 0.40, 0.95]), ("rbullet", [0.40, 0.92, 1.02])]),
            make_placed(102, "c_drdminesm", [30.0, 40.0, 0.0]),
            None,
            false,
        );
        // 3. Hookless droid (c_drdmktwo): no rbullet/lbullet, fires from R_FCylndr_02 / L_FCylndr_03.
        let mktwo = scene.add_instance_for_test(
            make_droid("c_drdmktwo", &[("R_FCylndr_02", [0.52, 0.78, 1.25]), ("L_FCylndr_03", [-0.52, 0.78, 1.25])]),
            make_placed(103, "c_drdmktwo", [50.0, 60.0, 0.0]),
            None,
            false,
        );
        scene.instances[mk1].base = glam::Mat4::from_translation(Vec3::new(10.0, 20.0, 0.0));
        scene.instances[small].base = glam::Mat4::from_translation(Vec3::new(30.0, 40.0, 0.0));
        scene.instances[mktwo].base = glam::Mat4::from_translation(Vec3::new(50.0, 60.0, 0.0));
        scene.update(0.016);

        let near = |a: Option<[f32; 3]>, b: [f32; 3]| {
            let a = a.expect("muzzle node must resolve");
            (Vec3::from(a) - Vec3::from(b)).length() < 1e-3
        };
        assert!(near(scene.creature_muzzle_world(mk1, 0), [10.45, 20.85, 1.15]));
        assert!(near(scene.creature_muzzle_world(mk1, 1), [9.55, 20.85, 1.15]));
        assert!(near(scene.creature_muzzle_world(small, 0), [30.40, 40.92, 1.02]));
        assert!(
            near(scene.creature_muzzle_world(small, 1), [30.40, 40.92, 1.02]),
            "single-blaster mining droid off-hand shot must fall back to rbullet, not center"
        );
        assert!(near(scene.creature_muzzle_world(mktwo, 0), [50.52, 60.78, 1.25]));
        assert!(near(scene.creature_muzzle_world(mktwo, 1), [49.48, 60.78, 1.25]));
    }

    #[test]
    fn door_and_placeable_bash_hits_always_emit_sparks_and_metal_sfx() {
        use std::rc::Rc;

        let make_box = |name: &str| {
            let src = format!(
                "newmodel {name}\nbeginmodelgeom {name}\nnode dummy {name}\n  parent NULL\nendnode\nendmodelgeom {name}\ndonemodel {name}\n"
            );
            Rc::new(
                tsl_formats::mdl::parse_ascii(src.as_bytes(), tsl_formats::mdl::AsciiOptions::default())
                    .expect("valid ascii mdl"),
            )
        };
        let mut scene = Scene::blank();
        let attacker = scene.add_instance_for_test(
            make_box("p_exile"),
            crate::area::Placed {
                kind: ObjectKind::Creature,
                object: Some(tsl_world::ObjectId(10)),
                model: "p_exile".into(),
                position: [0.0, 0.0, 0.0],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: "p_exile".into(),
                weapons: Vec::new(),
                client: None,
            },
            None,
            false,
        );
        let door = scene.add_instance_for_test(
            make_box("dor_har01"),
            crate::area::Placed {
                kind: ObjectKind::Door,
                object: Some(tsl_world::ObjectId(20)),
                model: "dor_har01".into(),
                position: [4.0, 5.0, 0.0],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: "dor_har01".into(),
                weapons: Vec::new(),
                client: None,
            },
            None,
            false,
        );
        scene.instances[door].base = glam::Mat4::from_translation(Vec3::new(4.0, 5.0, 0.0));
        scene.update(0.016);

        crate::sound_calls::enable();
        let _ = crate::sound_calls::take();
        let swing = Swing {
            attacker,
            target: Some(door),
            animation: "g2a1".into(),
            event: 0.3,
            data: AttackData {
                attacker: 10,
                target: 20,
                result: 1, // hit
                damage: 8,
                ranged: 0,
                ..Default::default()
            },
            next: false,
            seen: false,
            abort_on_parry: false,
            target_sized: false,
        };
        scene.hit_event(&swing);
        let calls = crate::sound_calls::take();
        // Sparks (0xfa3 / 0xfab) fire cleanly while audio routes ONCE through Call::Hit -> creature_sound.rs
        // (zero duplicate group-13 Call::OneShot clang!).
        let hit_calls: Vec<_> = calls
            .iter()
            .filter(|c| matches!(
                c,
                crate::sound_calls::Call::Hit(h)
                    if h.attacker == 10 && h.target == 20 && h.target_kind == ObjectKind::Door
            ))
            .collect();
        assert_eq!(hit_calls.len(), 1, "door bash must emit exactly one Call::Hit, got {calls:?}");
        assert!(
            !calls.iter().any(|c| matches!(c, crate::sound_calls::Call::OneShot { .. })),
            "door bash must not emit a duplicate Call::OneShot alongside Call::Hit: {calls:?}"
        );
        // Resolving that Call::Hit via creature_sound::Tables yields verified retail bash impact audio.
        let mut audio = std::collections::HashMap::new();
        audio.insert(10u32, crate::sound_calls::CreatureAudio::default());
        let pos = |id: u32| if id == 20 { Some([4.0, 5.0, 0.0]) } else { Some([0.0, 0.0, 0.0]) };
        let world = crate::creature_sound::World { audio: &audio, position: &pos, player: 10 };
        let resolved = crate::creature_sound::Tables::default().resolve(hit_calls[0], &world);
        assert!(
            matches!(resolved, Some(crate::creature_sound::Action::OneShot { ref sound, .. }) if sound.starts_with("cb_")),
            "creature_sound.rs must resolve Door Call::Hit to bash SFX, got {resolved:?}"
        );
    }
}
