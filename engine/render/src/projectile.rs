//! CSWCProjectile, the client's projectile, field for field: its behaviour
//! list (CProjectileBehavior legs) made by SetProjectileType's builders for every projectile
//! type, the per-frame AIUpdate, MoveProjectileToPosition and the three movers, the velocity and
//! acceleration each leg starts with (SetProjectileVelAndAccel), UpdateCurrentBehavior and the
//! setters.
//!
//! The arithmetic is the game's x87 code: each value loaded from a float is exact, every step
//! between stores is a double, and each store to a float rounds (`f32` casts below at exactly
//! the game's s).

use std::collections::VecDeque;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;
/// The f32 1e-5 the length tests compare with.
const NEAR: f64 = 9.999_999_747_378_752e-6;
/// The degrees-to-radians double.
const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
/// The spiral's leg time (0x9c4 ms): and the server's travel time (+2500).
pub const SPIRAL_MS: u32 = 2500;

// --- the game's vector helpers ------------------------------------------------------------------

fn f(x: f32) -> f64 {
    f64::from(x)
}

/// Vector::operator-=: `a - b`, each component stored.
pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(f(a[0]) - f(b[0])) as f32, (f(a[1]) - f(b[1])) as f32, (f(a[2]) - f(b[2])) as f32]
}

pub fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [(f(a[0]) + f(b[0])) as f32, (f(a[1]) + f(b[1])) as f32, (f(a[2]) + f(b[2])) as f32]
}

pub fn scale(s: f32, v: [f32; 3]) -> [f32; 3] {
    [(f(s) * f(v[0])) as f32, (f(s) * f(v[1])) as f32, (f(s) * f(v[2])) as f32]
}

/// dotProd: `(a0 b0 + a1 b1) + a2 b2` on the stack, stored as a float.
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    (((f(a[0]) * f(b[0])) + f(a[1]) * f(b[1])) + f(a[2]) * f(b[2])) as f32
}

/// vector_magnitude: `z² + (y² + x²)` stored as a float, its root
/// stored as a float.
pub fn magnitude(v: [f32; 3]) -> f32 {
    let s = (f(v[2]) * f(v[2]) + (f(v[1]) * f(v[1]) + f(v[0]) * f(v[0]))) as f32;
    f(s).sqrt() as f32
}

pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    tsl_world::object::normalize(v)
}

/// `fcomp q:1e-5; test ah, 0x41; jp`: above the f32 1e-5, or unordered.
fn beyond_near(x: f32) -> bool {
    f(x) > NEAR || x.is_nan()
}

/// : the double truncated toward zero to an int by cvttsd2si (the game's start-up
/// sets the CRT's SSE2 switch, on any SSE2 CPU): 0x80000000 for NaN and anything out
/// of an int's range.
fn ftol(x: f64) -> i32 {
    let t = x.trunc();
    if x.is_nan() || !(-2_147_483_648.0..=2_147_483_647.0).contains(&t) {
        return i32::MIN;
    }
    t as i32
}

/// rand % 2 as the engine writes it.
fn odd(r: i32) -> bool {
    r & 1 != 0
}

// --- the behaviour list ------------------------------------------------------------------------

/// CProjectileBehavior: one leg of the
/// flight.
#[derive(Clone, Debug, PartialEq)]
pub struct Behavior {
    /// +0..+8: where the leg goes (an offset from the target's hook when it has a target the
    /// client holds, else a point).
    pub point: [f32; 3],
    pub aim: [f32; 3],
    /// : the target object (INVALID: the point).
    pub target: u32,
    /// : the type UpdateCurrentBehavior's children get (SetProjectileType).
    pub next_type: u32,
    /// : the leg's time (ms).
    pub ms: u32,
    /// : the leg ends when no more than this is left of the timer (ms).
    pub window: u32,
    /// : the leg ends within this distance of its target's hook (-1: no radius).
    pub radius: f32,
    /// : how many child projectiles UpdateCurrentBehavior makes when it takes the leg.
    pub spawn: u8,
    /// : the mover (1, 2, 4, 5, 9, 10, 12 accelerating, 6 the spiral, 13 accelerating with
    /// "throwback", 11 a jump: UpdateCurrentBehavior puts the projectile on the point; 3, 7, 8 none).
    pub kind: u8,
    /// : the surfacemat.2da row of a bounce; None where no
    /// builder writes it (the heap's leftovers: UpdateCurrentBehavior reads it for kind 2).
    pub surface: Option<i32>,
}

impl Behavior {
    /// The builders' common shape: 0, 0, 0, radius -1, the point as the aim.
    fn new(kind: u8, point: [f32; 3], ms: u32, target: u32) -> Behavior {
        Behavior { point, aim: point, target, next_type: 0, ms, window: 0, radius: -1.0, spawn: 0, kind, surface: None }
    }
}

// --- what the projectile asks of the game ------------------------------------------------------

/// A game object as the projectile's functions read it (CGameObjectArray::GetGameObject through
/// the client app's array; asks the same array).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Object {
    /// +8: the object type (SetProjectileVelAndAccel aims only at types above 4).
    pub kind: u8,
    pub position: [f32; 3],
    /// CSWCObject::GetModel(0xff, 1) is not null.
    pub model: bool,
    pub placeable: Option<String>,
    pub door: Option<String>,
}

/// The fields of a spells.2da row the projectile reads (CSWSpellArray::GetSpell).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spell {
    /// ProjModel.
    pub model: String,
    /// ProjSound.
    pub sound: String,
    /// ProjOrientation's number (0 none, 1 target, 2 path).
    pub orientation: u8,
}

/// The attack data AIUpdate hands SpawnHitVisuals (a CSWCCombatAttackData: the damage
/// the result, ranged = 1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hit {
    pub damage: u16,
    pub result: u8,
}

/// The rest of the game, as the projectile's functions call it.
pub trait Host {
    /// The object of an id (None: the array has no such object).
    fn object(&self, id: u32) -> Option<Object>;
    /// The node of an object's model (Gob dispatch table (name, &position, &orientation)): its
    /// position, None when the model lacks it.
    fn node(&self, id: u32, name: &str) -> Option<[f32; 3]>;
    /// rand.
    fn rand(&mut self) -> i32;
    /// the burst's side every projectile shares (it flips after each burst).
    fn burst_side(&mut self) -> &mut u32;
    fn ground(&mut self, x: f32, y: f32) -> Option<(f32, i32)>;
    fn placed(&mut self, _position: [f32; 3]) {}
    fn turned(&mut self, _direction: [f32; 3]) {}
    /// SetAnimation's call (the anim base's dispatch table (n, 1.0, 0, 0)): false when there is no
    /// anim base or it refuses the number.
    fn animation(&mut self, number: u16) -> bool;
    /// The model's CAurObject::AnimateExternal(dt) (UpdateCurrentBehavior's kind 11).
    fn animate_external(&mut self, _dt: f32) {}
    /// surfacemat.2da's "SOUND" of a row (GetCExoStringEntry: found and
    /// not empty).
    fn surface_sound(&self, _row: i32) -> Option<String> {
        None
    }
    /// CExoSound::Play3DOneShotSound at a point in a priority group.
    fn sound(&mut self, _resref: &str, _at: [f32; 3], _group: u32) {}
    /// The flight's looping CExoSoundSource (priority group 14, 3D, looping) at a point raised
    /// 1.5; its moves; its end.
    fn loop_start(&mut self, _resref: &str, _at: [f32; 3]) {}
    fn loop_move(&mut self, _at: [f32; 3]) {}
    fn loop_stop(&mut self) {}
    /// CSWCArea::ApplyFireAndForgetVisualEffect in the projectile's area.
    fn fire_and_forget(&mut self, _visual: u16, _at: [f32; 3]) {}
    /// CSWSpellArray::GetSpell (None: no such row).
    fn spell(&self, _id: u32) -> Option<Spell> {
        None
    }
    /// A projectile UpdateCurrentBehavior made, with the model it loaded (the spell's
    /// ProjModel). Its fields are as the engine set them.
    fn spawn(&mut self, _child: Projectile, _model: &str) {}
    /// SetProjectileVelAndAccel's kind 7: the model's Gob dispatch table to the target object's
    /// model at `node`.
    fn link(&mut self, _target: Option<(u32, &str)>, _point: [f32; 3]) {}
    /// Kind 12's trail (an empty-named NewCAurObject at the model's position 0.01 up, with its
    /// orientation, hung on its "root").
    fn trail(&mut self) {}
    /// The projectile's own model (dispatch table (0xff, 1)) is not null.
    fn has_model(&self) -> bool {
        true
    }
    /// The deflection's target (CClientExoApp::GetCreatureByGameObjectID): a client creature not
    /// showing a fire-and-forget animation whose server creature is alive (not dead, dispatch table
    /// not at 0 hit points or below when its is set).
    fn deflects(&self, _id: u32) -> bool {
        false
    }
    /// The target creature's anim base's SetOverlayAnimation (dispatch table (n, 1)).
    fn overlay(&mut self, _id: u32, _animation: u16) {}
    /// AIUpdate's impact on its target: the target's model (or, for 2, its
    /// left-hand item's when its base item's +8 is 0) when it can take one: None to leave the
    /// projectile unhung, Some(false) when the target's is set (the linger is cut to 0).
    fn stick_model(&self, _id: u32, _mode: u8) -> Option<bool> {
        None
    }
    /// The model hung on the target's model at `node` (Gob dispatch table (model, node, 0)), its
    /// root turned to `orientation` (dispatch table ("root", its position, q)).
    fn stick(&mut self, _id: u32, _node: &str, _orientation: [f32; 4]) {}
    /// The target is a creature.
    fn creature(&self, _id: u32) -> bool {
        false
    }
    /// CSWCCreature::SpawnHitVisuals(sparks, data, direction, hook) on the target creature.
    fn hit_visuals(&mut self, _id: u32, _sparks: u8, _hit: Hit, _direction: [f32; 3], _hook: &str) {}
    fn camera(&self) -> [f32; 4] {
        [1.0, 0.0, 0.0, 0.0]
    }
}

// --- the projectile ----------------------------------------------------------------------------

/// A CSWCProjectile (0x1c8 bytes): the fields its functions keep, by offset.
#[derive(Clone, Debug, PartialEq)]
pub struct Projectile {
    /// : the area (CSWCObject; SetArea): UpdateCurrentBehavior's 4011 needs it.
    pub in_area: bool,
    pub position: [f32; 3],
    pub orientation: [f32; 3],
    /// The vector the last SetOrientation gave the anim base (CSWCAnimBaseProjectile::
    /// SetOrientation turns the model by it); None before any.
    pub turn: Option<[f32; 3]>,
    /// : this frame's milliseconds.
    pub frame: u32,
    /// : the animation number SetAnimation last set (CSWCObject's 10000 to start).
    pub animation: u16,
    pub sparks: u8,
    pub damage: u16,
    pub critical: u32,
    /// : the position before the last step.
    pub previous: [f32; 3],
    /// : where it is headed.
    pub desired: [f32; 3],
    pub timer: u32,
    pub total: u32,
    pub target: u32,
    pub hook: String,
    pub travel_sound: String,
    pub impact_sound: String,
    /// : the looping sound source is up.
    pub looping: bool,
    /// : the impact hangs the model on the target (1 from the constructor).
    pub stick: u32,
    /// : how (0 the target's model at the hook, 1 and 3 not, 2 the left-hand item's
    /// "imp_shield_N", 4 not).
    pub stick_mode: u8,
    /// : AIUpdate runs (1).
    pub active: u32,
    /// : the first active frame has run (the sound started).
    pub started: u32,
    /// : the impact has happened (the linger counts down).
    pub done: u32,
    /// : while lingering, turn to the camera's yaw.
    pub face_camera: u32,
    /// : the type SetProjectileType set.
    pub kind: u32,
    /// : the linger after the impact (ms; 1 from the constructor).
    pub linger: u32,
    /// : SetProjectileSpellId's spell.
    pub spell: u32,
    pub velocity: [f32; 3],
    pub acceleration: [f32; 3],
    pub legs: VecDeque<Behavior>,
    pub leg: Option<Behavior>,
    /// : a Gob of its own was made (kind 7's "dummytarget" for a target the array lacks
    /// kind 12's trail).
    pub dummy: bool,
    /// : the spiral's side; : how the model turns (0 not, 1 toward the leg's aim, 2
    /// along the step, other non-zero toward the mark).
    pub side: u8,
    pub facing: u8,
    /// : the deflection played (or, for type 15, turned back).
    pub turned_away: u32,
    pub landing: [f32; 3],
    pub onward: u32,
    pub shield_radius: f32,
    pub attacker: u32,
}

impl Default for Projectile {
    fn default() -> Projectile {
        Projectile::new()
    }
}

/// What a frame of AIUpdate leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    /// Still there.
    Kept,
    /// Deleted (the linger ran out: AttachToScene(0), the sound source and the object freed).
    Gone,
}

impl Projectile {
    /// CSWCProjectile::CSWCProjectile: the fields it sets (CSWCObject's animation
    /// 10000, its position and orientation 0).
    pub fn new() -> Projectile {
        Projectile {
            in_area: false,
            position: [0.0; 3],
            orientation: [0.0; 3],
            turn: None,
            frame: 0,
            animation: 10000,
            sparks: 0,
            damage: 0,
            critical: 0,
            previous: [0.0; 3],
            desired: [0.0; 3],
            timer: 0,
            total: 0,
            target: INVALID,
            hook: "impact".to_string(),
            travel_sound: String::new(),
            impact_sound: String::new(),
            looping: false,
            stick: 1,
            stick_mode: 0,
            active: 1,
            started: 0,
            done: 0,
            face_camera: 0,
            kind: 0,
            linger: 1,
            spell: 0,
            velocity: [0.0; 3],
            acceleration: [0.0; 3],
            legs: VecDeque::new(),
            leg: None,
            dummy: false,
            side: 0,
            facing: 0,
            turned_away: 0,
            landing: [0.0; 3],
            onward: 0,
            shield_radius: 0.0,
            attacker: INVALID,
        }
    }

    pub fn set_position<H: Host + ?Sized>(&mut self, host: &mut H, position: [f32; 3]) {
        self.position = position;
        host.placed(position);
    }

    pub fn set_orientation<H: Host + ?Sized>(&mut self, host: &mut H, direction: [f32; 3]) {
        self.orientation = normalize(direction);
        self.turn = Some(direction);
        host.turned(direction);
    }

    pub fn set_desired_position_timer(&mut self, ms: u32) {
        self.timer = ms;
        self.total = ms;
    }

    pub fn set_animation<H: Host + ?Sized>(&mut self, host: &mut H, number: u16) -> bool {
        let took = host.animation(number);
        if took {
            self.animation = number;
        }
        took
    }

    pub fn set_sparks(&mut self, sparks: u8, critical: u32, damage: u16) {
        self.sparks = sparks;
        self.critical = critical;
        self.damage = damage;
    }

    pub fn set_desired_target_object<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, hook: &str) {
        let object = host.object(id);
        self.hook = match object {
            Some(Object { placeable: Some(p), .. }) => format!("{p}_impact"),
            Some(Object { door: Some(d), .. }) => format!("{d}impc"),
            _ if hook.is_empty() => "impact".to_string(),
            _ => hook.to_string(),
        };
        self.target = id;
    }

    pub fn set_spell_id<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        let spell = host.spell(id);
        if spell.is_none() && id != 11000 {
            return;
        }
        self.spell = id;
        if id == 11000 {
            self.impact_sound = "c_cow_dead".to_string();
            return;
        }
        let Some(s) = spell else { return };
        self.travel_sound = s.sound.clone();
        self.impact_sound = s.sound;
        self.face_camera = 0;
        self.facing = s.orientation;
    }

    /// ClearBehaviorList: every leg in the list freed (the current one stays).
    pub fn clear_behavior_list(&mut self) {
        self.legs.clear();
    }

    /// The builders' start: the desired position for no
    /// target or one the client lacks; 0 for a target it has (the legs are then offsets from
    /// its hook).
    fn base<H: Host + ?Sized>(&self, host: &H) -> [f32; 3] {
        if self.target == INVALID || host.object(self.target).is_none() { self.desired } else { [0.0; 3] }
    }

    /// SetProjectileType:; the desired position the target's when the
    /// array has it; the list cleared and built for the type; the first leg taken as current
    /// (its time the timer, its point the desired position) and SetProjectileVelAndAccel along
    /// the orientation. Types the switch doesn't know (0, 0x11-0x31, above 0x32) stop after the
    /// clear.
    pub fn set_projectile_type<H: Host + ?Sized>(&mut self, host: &mut H, kind: u32) {
        self.kind = kind;
        if self.target != INVALID
            && let Some(o) = host.object(self.target)
        {
            self.desired = o.position;
        }
        self.clear_behavior_list();
        match kind {
            1 => self.build_single(host, 1),
            2 => self.build_single(host, 2),
            3 => self.build_high_ballistic(host),
            4 => self.build_single(host, 4),
            5 => self.build_single(host, 5),
            6 => self.build_spiral(host),
            7 => self.build_linked(host),
            8 => self.build_bounce(host),
            9 => self.build_single(host, 9),
            10 => self.build_single(host, 12),
            11 | 12 => self.build_grenade(host),
            13 => self.build_rebound(host),
            14 => self.build_deflected(host),
            15 => self.build_turned_back(host),
            16 => self.build_shield(host),
            50 => self.build_cluster(host),
            _ => return,
        }
        // (RemoveHead) of a list the builders filled; the engine has no check (an
        // empty list would crash it: type 6 with a time of 2500 builds one leg, never none).
        self.leg = self.legs.pop_front();
        let Some(leg) = &self.leg else { return };
        let (ms, point) = (leg.ms, leg.point);
        self.set_desired_position_timer(ms);
        self.desired = point;
        let orientation = self.orientation;
        self.set_vel_and_accel(host, orientation);
    }

    fn build_single<H: Host + ?Sized>(&mut self, host: &H, kind: u8) {
        let base = self.base(host);
        self.legs.push_back(Behavior::new(kind, base, self.total, self.target));
    }

    /// (type 3, high ballistic): up 30 m from where it is over half the time, a jump
    /// (kind 11) to 30 m above the base, then down to it over the rest.
    fn build_high_ballistic<H: Host + ?Sized>(&mut self, host: &H) {
        let base = self.base(host);
        let up = |p: [f32; 3]| [p[0], p[1], (f(p[2]) + 30.0) as f32];
        let half = self.total >> 1;
        let mut a = Behavior::new(1, up(self.position), half, INVALID);
        a.aim = base;
        self.legs.push_back(a);
        let mut b = Behavior::new(11, up(base), 0, self.target);
        b.aim = base;
        self.legs.push_back(b);
        self.legs.push_back(Behavior::new(1, base, self.total.wrapping_sub(half), self.target));
    }

    /// (type 6, the spiral): rand picks the side; the point 2 m from the
    /// base across the way to it (z the projectile's for no target), reached by a kind-10 leg
    /// with a 2 m radius over the time less 2500 ms (for a time of exactly 2500 the projectile
    /// is put there instead), then the 2500 ms spiral (kind 6) into the base.
    fn build_spiral<H: Host + ?Sized>(&mut self, host: &mut H) {
        let d = sub(self.desired, self.position);
        self.side = odd(host.rand()) as u8;
        let mut across = if self.side != 0 { [(-f(d[1])) as f32, d[0], 0.0] } else { [d[1], (-f(d[0])) as f32, 0.0] };
        let s = ((f(across[2]) * f(across[2])) + (f(across[1]) * f(across[1]) + f(across[0]) * f(across[0]))) as f32;
        if !beyond_near(s) {
            across = [0.0, 1.0, 0.0];
        }
        let n = normalize(across);
        let mut point = [(2.0 * f(n[0])) as f32, (2.0 * f(n[1])) as f32, (2.0 * f(n[2])) as f32];
        if self.target == INVALID {
            point = [(f(self.desired[0]) + f(point[0])) as f32, (f(self.desired[1]) + f(point[1])) as f32, self.position[2]];
        }
        if self.total == SPIRAL_MS {
            if self.target == INVALID {
                self.set_position(host, point);
            } else if let Some(o) = host.object(self.target) {
                let at = [(f(point[0]) + f(o.position[0])) as f32, (f(point[1]) + f(o.position[1])) as f32, self.position[2]];
                self.set_position(host, at);
            }
        } else {
            let mut a = Behavior::new(10, point, self.total.wrapping_sub(SPIRAL_MS), self.target);
            a.aim = if self.target == INVALID { self.desired } else { [0.0; 3] };
            a.radius = 2.0;
            self.legs.push_back(a);
        }
        let to = if self.target == INVALID { self.desired } else { [0.0; 3] };
        self.legs.push_back(Behavior::new(6, to, SPIRAL_MS, self.target));
    }

    /// (type 7, linked): one kind-7 leg (aim 0) over the whole time: the model is
    /// linked to the target and does not move.
    fn build_linked<H: Host + ?Sized>(&mut self, host: &H) {
        let base = self.base(host);
        let mut a = Behavior::new(7, base, self.total, self.target);
        a.aim = [0.0; 3];
        self.legs.push_back(a);
    }

    /// (type 8, bounce): up to three ballistic (kind 2) legs toward the desired
    /// position over the ground: the last stretch's start found by stepping back from the mark
    /// (0.2 down by 0.05 of the way) while the ground there is at least 1 m below the mark, the
    /// stretch before by stepping (0.5 down) while it is at least 0.5 m below that; the times 50
    /// 30 and 20% of the whole for three legs, 70 and 30% for two, all of it for one.
    fn build_bounce<H: Host + ?Sized>(&mut self, host: &mut H) {
        let d = sub(self.desired, self.position);
        let mut count = 3u8;
        let mut points = [[0.0f32; 3]; 3];
        let mut times = [0u32; 3];
        points[2] = self.desired;
        let total = self.total;
        let chop = |fraction: f32| ((1.0 - f(fraction)) * total as f64).trunc() as i64 as u32;
        let ground = |host: &mut H, at: [f32; 2], me: &Projectile| match host.ground(at[0], at[1]) {
            Some((z, _)) => z,
            None => ((f(me.desired[2]) + f(me.position[2])) / 2.0) as f32,
        };
        let back = |fraction: f32, me: &Projectile| {
            let s = scale(fraction, d);
            [(f(me.desired[0]) - f(s[0])) as f32, (f(me.desired[1]) - f(s[1])) as f32, (f(me.desired[2]) - f(s[2])) as f32]
        };
        let mut a = 0.25f32;
        loop {
            a = (f(a) - 0.050_000_000_745_058_06) as f32;
            points[1] = back(a, self);
            times[1] = chop(a);
            points[1][2] = ground(host, [points[1][0], points[1][1]], self);
            // `test ah, 0x41; jne` out at or under the f32 1e-5 (or unordered); `test ah, 1; je`
            // on while the mark is at least 1 m above.
            if !(f(a) > NEAR && (f(points[2][2]) - f(points[1][2])) >= 1.0) {
                break;
            }
        }
        if f(a) <= NEAR || a.is_nan() {
            times[0] = total;
            times[1] = 0;
            count = 1;
            points[0] = self.desired;
        } else {
            let mut b = 0.55f32;
            loop {
                b = (f(b) - 0.050_000_000_745_058_06) as f32;
                points[0] = back(b, self);
                times[0] = chop(b);
                points[0][2] = ground(host, [points[0][0], points[0][1]], self);
                // `fld b; fld a; fcompp; test ah, 5; jp`: on while a is below b.
                if a >= b || a.is_nan() || b.is_nan() {
                    break;
                }
                let drop = f(points[1][2]) - f(points[0][2]);
                if drop < 0.5 || drop.is_nan() {
                    break;
                }
            }
            let first = sub(points[0], points[1]);
            let second = sub(points[1], points[2]);
            let l1 = ((f(first[0]) * f(first[0]) + f(first[1]) * f(first[1])) + f(first[2]) * f(first[2])) as f32;
            let l2 = (f(second[2]) * f(second[2]) + (f(second[1]) * f(second[1]) + f(second[0]) * f(second[0]))) as f32;
            if l2 > l1 {
                b = a;
            }
            // `fld b; fld a; fcompp; test ah, 1; jne`: below or unordered.
            if a < b || a.is_nan() || b.is_nan() {
                times[1] = times[1].wrapping_sub(times[0]);
                times[2] = total.wrapping_sub(times[0].wrapping_add(times[1]));
            } else {
                times[0] = times[1];
                times[1] = total.wrapping_sub(times[1]);
                count = 2;
                points[0] = points[1];
                points[1] = self.desired;
            }
        }
        if count == 3 {
            times[2] = total.wrapping_mul(2) / 10;
            times[1] = total.wrapping_mul(3) / 10;
            times[0] = total.wrapping_sub(times[1].wrapping_add(times[2]));
        } else if count == 2 {
            times[1] = total.wrapping_mul(3) / 10;
            times[0] = total.wrapping_sub(times[1]);
        }
        for i in 0..count as usize {
            let mut leg = Behavior::new(2, points[i], times[i], INVALID);
            leg.aim = self.desired;
            self.legs.push_back(leg);
        }
    }

    /// (types 11 and 12, the grenade; its argument is never read): the ground under
    /// 80, 90 and 95% of the way and under the base (each z the ray's hit, the surface kept for
    /// the bounce's sound); with all four found, four ballistic legs (60, 20, 10 and 10% of the
    /// time, the first to the target); else one ballistic leg to the base over all of it.
    fn build_grenade<H: Host + ?Sized>(&mut self, host: &mut H) {
        let base = self.base(host);
        let at = |fraction: f32, me: &Projectile| add(scale(fraction, sub(base, me.position)), me.position);
        // The floats 0x3f4ccccd, 0x3f666666 and 0x3f733333.
        let mut points = [at(0.8, self), at(0.9, self), at(0.95, self), base];
        let total = self.total as f64;
        let times = [ftol(total * 0.600_000_023_841_857_9), ftol(total * 0.200_000_002_980_232_24), ftol(total * 0.100_000_001_490_116_12), ftol(total * 0.100_000_001_490_116_12)];
        let mut surfaces = [0i32; 4];
        let mut found = true;
        for k in 0..4 {
            match host.ground(points[k][0], points[k][1]) {
                Some((z, surface)) => {
                    points[k][2] = z;
                    surfaces[k] = surface;
                }
                None => {
                    points[k][2] = 0.0;
                    found = false;
                }
            }
        }
        if found {
            for k in 0..4 {
                let mut leg = Behavior::new(2, points[k], times[k] as u32, if k == 0 { self.target } else { INVALID });
                leg.surface = Some(surfaces[k]);
                self.legs.push_back(leg);
            }
        } else {
            // One miss (or no scene): one leg to the base itself (the fourth ray wrote a copy).
            // the engine also measures the way and its time here and uses neither.
            self.legs.push_back(Behavior::new(2, base, self.total, INVALID));
        }
    }

    /// (type 13): a ballistic leg to the base, then a ballistic rebound 3 m off it
    /// (the angle of the way back, atan(y / x), plus up to pi/2 by rand and pi/4, at most 3pi/4
    /// turned around for a way back along -x), on the ground there, at the first leg's speed /2.5.
    fn build_rebound<H: Host + ?Sized>(&mut self, host: &mut H) {
        let base = self.base(host);
        self.legs.push_back(Behavior::new(2, base, self.total, self.target));
        let o = [(-f(self.orientation[0])) as f32, (-f(self.orientation[1])) as f32, (-f(self.orientation[2])) as f32];
        let q = (f(o[1]) / f(o[0])) as f32;
        let mut angle = f(q).atan() as f32;
        let quarter_turn = std::f32::consts::FRAC_PI_2;
        let range = ftol(f(quarter_turn) * 1000.0);
        let r = host.rand();
        let extra = (f64::from(if range != 0 { r.wrapping_rem(range) } else { 0 }) / 1000.0) as f32;
        angle = (f(extra) + f(angle)) as f32;
        angle = (f(angle) + 0.785_398_185_253_143_3) as f32;
        if f(angle) > 2.356_194_496_154_785 {
            angle = 2.356_194_5;
        }
        let mut c = [f(angle).cos() as f32, f(angle).sin() as f32, 0.0f32];
        if o[0] < 0.0 {
            c = [(-f(c[0])) as f32, (-f(c[1])) as f32, (-f(c[2])) as f32];
        }
        let off = [(3.0 * f(c[0])) as f32, (3.0 * f(c[1])) as f32, (3.0 * f(c[2])) as f32];
        let mut point = add(off, self.desired);
        point[2] = host.ground(point[0], point[1]).map_or(0.0, |(z, _)| z);
        let speed = ((f(magnitude(sub(self.position, self.desired))) / self.total as f64) / 2.5) as f32;
        let ms = ftol(f(magnitude(sub(self.desired, point))) / f(speed)) as u32;
        self.legs.push_back(Behavior::new(2, point, ms, INVALID));
    }

    /// (type 14, a deflected bolt): to the target (radius 0, next type 1), then on
    /// to the landing point over the onward time.
    fn build_deflected<H: Host + ?Sized>(&mut self, host: &H) {
        let base = self.base(host);
        let mut a = Behavior::new(1, base, self.total, self.target);
        a.next_type = 1;
        a.radius = 0.0;
        self.legs.push_back(a);
        let mut b = Behavior::new(1, self.landing, self.onward, INVALID);
        b.next_type = 1;
        b.radius = 0.0;
        self.legs.push_back(b);
    }

    /// (type 15, deflected back): to the target, then to the attacker over
    /// the first leg's time again, both with radius 0 and the base as the point.
    fn build_turned_back<H: Host + ?Sized>(&mut self, host: &H) {
        let base = self.base(host);
        for target in [self.target, self.attacker] {
            let mut a = Behavior::new(1, base, self.total, target);
            a.next_type = 1;
            a.radius = 0.0;
            self.legs.push_back(a);
        }
    }

    /// (type 16, a Force shield): to the target with the shield's radius
    /// then on to the landing point over the onward time.
    fn build_shield<H: Host + ?Sized>(&mut self, host: &H) {
        let base = self.base(host);
        let mut a = Behavior::new(1, base, self.total, self.target);
        a.next_type = 1;
        a.radius = self.shield_radius;
        self.legs.push_back(a);
        let mut b = Behavior::new(1, self.landing, self.onward, INVALID);
        b.next_type = 1;
        b.radius = 0.0;
        self.legs.push_back(b);
    }

    /// (type 50, "test" in spells.2da): a ballistic leg that ends with 60% of the
    /// time left (its window), then a burst (kind 4) over that 60% making three type-9 children.
    fn build_cluster<H: Host + ?Sized>(&mut self, host: &H) {
        let base = self.base(host);
        let late = self.total.wrapping_mul(6) / 10;
        let mut a = Behavior::new(2, base, self.total, self.target);
        a.aim = self.desired;
        a.window = late;
        self.legs.push_back(a);
        let mut b = Behavior::new(4, base, late, self.target);
        b.aim = self.desired;
        b.spawn = 3;
        b.next_type = 9;
        self.legs.push_back(b);
    }

    /// Where the current leg's target is for SetProjectileVelAndAccel: the
    /// leg's point for no target; for an object above type 4, its hook (no hook: its position
    /// 1.25 m up) plus the point, or the desired position when it has no model; 0 for a target the
    /// array lacks or of a lower type.
    fn velocity_goal<H: Host + ?Sized>(&self, host: &H, leg: &Behavior) -> [f32; 3] {
        if self.target == INVALID {
            return leg.point;
        }
        match host.object(self.target) {
            Some(o) if o.kind > 4 => {
                if !o.model {
                    return self.desired;
                }
                let at = host.node(self.target, &self.hook).unwrap_or([o.position[0], o.position[1], (f(o.position[2]) + 1.25) as f32]);
                add(at, leg.point)
            }
            _ => [0.0; 3],
        }
    }

    /// SetProjectileVelAndAccel, with the orientation given (SetProjectileType and
    /// UpdateCurrentBehavior pass ). Nothing without a current leg; velocity and
    /// acceleration 0 when the goal is within the f32 1e-5 squared; else by the leg's kind:
    /// 1 and 13 no acceleration (the velocity as it was), 2 gravity (0, 0, -9.81), 4, 9 and 12
    /// a burst (a random heading off the orientation's, alternating sides, a random height and
    /// speed; the acceleration that still reaches the goal in the time), 5 from rest, 6 none
    /// (the spiral sets its own), 7 linked, 10 the curve across, anything else both 0.
    pub fn set_vel_and_accel<H: Host + ?Sized>(&mut self, host: &mut H, direction: [f32; 3]) {
        let Some(leg) = self.leg.clone() else { return };
        let goal = self.velocity_goal(host, &leg);
        let d = sub(goal, self.position);
        if !beyond_near(dot(d, d)) {
            self.velocity = [0.0; 3];
            self.acceleration = [0.0; 3];
            return;
        }
        let t = (self.timer as f64 / 1000.0) as f32;
        let mut o = direction;
        match leg.kind {
            1 | 13 => self.acceleration = [0.0; 3],
            2 => self.acceleration = [0.0, 0.0, -9.81],
            4 | 9 | 12 => {
                // The heading of the normalized orientation (acos of x, stored; 2pi less it for a
                // negative y), swung by rand % 900 tenths of a degree to the side
                // says, its cosine and sine stored.
                o = normalize(o);
                let mut heading = f(o[0]).acos() as f32;
                if o[1] < 0.0 {
                    heading = (6.283_185_482_025_146_5 - f(heading)) as f32;
                }
                let r = host.rand();
                let swing = ((f64::from(r % 900) / 10.0) * DEG_TO_RAD) as f32;
                let side = host.burst_side();
                heading = if *side != 0 { (f(heading) - f(swing)) as f32 } else { (f(heading) + f(swing)) as f32 };
                let cos = f(heading).cos() as f32;
                let sin = f(heading).sin() as f32;
                let up = if leg.kind == 9 {
                    if odd(host.rand()) { (f64::from(host.rand() % 100) / 100.0) as f32 } else { (-f64::from(host.rand() % 50) / 100.0) as f32 }
                } else {
                    (f64::from(host.rand() % 100) / 100.0) as f32
                };
                let side = host.burst_side();
                *side = (*side == 0) as u32;
                let m = magnitude(d);
                let log = f(m).ln() as f32;
                let r = host.rand();
                let range = ftol(f(log) * 5.0).wrapping_abs().wrapping_add(1);
                let speed = (f64::from(if range != 0 { r.wrapping_rem(range) } else { 0 }) + 3.0) as f32;
                self.velocity = scale(speed, normalize([cos, sin, up]));
                self.acceleration = self.reach(d, t);
                if leg.kind == 12 {
                    self.dummy = true;
                    host.trail();
                }
            }
            5 => {
                self.velocity = [0.0; 3];
                self.acceleration = self.reach(d, t);
            }
            6 => self.acceleration = [0.0; 3],
            7 => {
                self.velocity = [0.0; 3];
                self.acceleration = [0.0; 3];
                if host.has_model() {
                    match host.object(self.target) {
                        Some(target) => {
                            if target.model {
                                let node = if host.node(self.target, &self.hook).is_some() { self.hook.clone() } else { "root".to_string() };
                                host.link(Some((self.target, &node)), leg.point);
                            }
                        }
                        None => {
                            self.dummy = true;
                            host.link(None, leg.point);
                        }
                    }
                }
            }
            10 => {
                o[2] = 0.0;
                self.acceleration = scale(7.5, normalize(o));
                let twice = (2.0 / f(t)) as f32;
                self.velocity = sub(scale(twice, d), self.acceleration);
                let a = self.acceleration;
                let v = self.velocity;
                self.acceleration[0] = ((f(a[0]) * f(a[0]) - f(v[0]) * f(v[0])) / (f(d[0]) * 2.0)) as f32;
                self.acceleration[1] = ((f(a[1]) * f(a[1]) - f(v[1]) * f(v[1])) / (f(d[1]) * 2.0)) as f32;
            }
            _ => {
                self.velocity = [0.0; 3];
                self.acceleration = [0.0; 3];
            }
        }
    }

    /// The burst's acceleration: (2 (d - v t)) / t² with each step stored:
    /// the time times the velocity, the difference, twice it, times 1 / (t t).
    fn reach(&self, d: [f32; 3], t: f32) -> [f32; 3] {
        let travelled = scale(t, self.velocity);
        let left = sub(d, travelled);
        let twice = scale(2.0, left);
        let inv = (1.0 / (f(t) * f(t))) as f32;
        scale(inv, twice)
    }

    /// The facing of a step (MoveProjectileAccelerating and MoveProjectileSpiral's tails): 1
    /// toward the leg's aim, 2 along the step, any other non-zero the way to the mark as it
    /// stood; the direction to turn to when its square is above the f32 1e-5.
    fn step_turn(&self, next: [f32; 3], d: [f32; 3]) -> Option<[f32; 3]> {
        let aim = self.leg.as_ref().map_or([0.0; 3], |l| l.aim);
        let dir = match self.facing {
            0 => return None,
            1 => sub(aim, next),
            2 => sub(next, self.position),
            _ => d,
        };
        (f(dot(dir, dir)) > NEAR).then(|| normalize(dir))
    }

    /// Both movers' step: a frame's step along the velocity, the mark
    /// itself when the step would pass it, the turn, SetOrientation and SetPosition.
    fn step<H: Host + ?Sized>(&mut self, host: &mut H, d: [f32; 3]) {
        let dt = (self.frame as f64 / 1000.0) as f32;
        let mut next = add(self.position, scale(dt, self.velocity));
        let moved = sub(self.position, next);
        if dot(d, d) < dot(moved, moved) {
            next = self.desired;
        }
        if let Some(turn) = self.step_turn(next, d) {
            self.set_orientation(host, turn);
        }
        self.set_position(host, next);
    }

    pub fn move_accelerating<H: Host + ?Sized>(&mut self, host: &mut H) {
        let d = sub(self.desired, self.position);
        let t = (self.timer as f64 / 1000.0) as f32;
        let a = scale((f(t) * f(t)) as f32, self.acceleration);
        let s = sub(scale(2.0, d), a);
        self.velocity = scale((1.0 / (f(t) * 2.0)) as f32, s);
        self.step(host, d);
    }

    /// MoveProjectileSpiral: the velocity the way to the mark over the time left plus
    /// 7.5 m/s across it, then the step.
    pub fn move_spiral<H: Host + ?Sized>(&mut self, host: &mut H) {
        let d = sub(self.desired, self.position);
        let t = (self.timer as f64 / 1000.0) as f32;
        let across = if self.side != 0 { [(-f(d[1])) as f32, d[0], 0.0] } else { [d[1], (-f(d[0])) as f32, 0.0] };
        let inv = (1.0 / f(t)) as f32;
        let along = scale(inv, d);
        let round = scale(7.5, normalize(across));
        self.velocity = add(round, along);
        self.step(host, d);
    }

    fn aim<H: Host + ?Sized>(&mut self, host: &H, last: [f32; 3]) -> [f32; 3] {
        let Some(leg) = self.leg.as_mut() else { return last };
        if leg.target == INVALID {
            self.desired = leg.point;
            return last;
        }
        let Some(o) = host.object(leg.target) else {
            self.desired = leg.point;
            return last;
        };
        let at = if !o.model {
            self.desired
        } else {
            match host.node(leg.target, &self.hook) {
                Some(p) => p,
                None => {
                    let mut p = [o.position[0], o.position[1], (f(o.position[2]) + 1.25) as f32];
                    if matches!(self.stick_mode, 2 | 3) {
                        let back = [(-f(self.orientation[0])) as f32, (-f(self.orientation[1])) as f32, (-f(self.orientation[2])) as f32];
                        let half = scale(0.5, back);
                        p = [(f(p[0]) + f(half[0])) as f32, (f(p[1]) + f(half[1])) as f32, (f(p[2]) + f(half[2])) as f32];
                    }
                    p
                }
            }
        };
        leg.aim = at;
        self.desired = add(at, leg.point);
        at
    }

    /// MoveProjectileToPosition: no leg, else the aim; a frame reaching the
    /// timer puts the projectile on the mark (SetPosition) and, as does a timer within the leg's
    /// window, takes the next leg (UpdateCurrentBehavior; none left: stop there); the timer
    /// counts the frame down; with a leg, the aim again; at the mark (within the f32 1e-5
    /// squared) SetPosition there and a leg with a radius goes on to the next (its time added to
    /// what is left); a leg with a radius and a target ends once the projectile is within it
    /// else = the position and the leg's mover.
    pub fn move_to_position<H: Host + ?Sized>(&mut self, host: &mut H) {
        if self.leg.is_none() {
            self.done = 1;
            return;
        }
        let mut aim = self.aim(host, [0.0; 3]);
        let mut arrived = false;
        if self.timer <= self.frame {
            self.frame = self.frame.wrapping_sub(self.timer);
            self.timer = 0;
            let desired = self.desired;
            self.set_position(host, desired);
            arrived = true;
        }
        let window = self.leg.as_ref().map_or(0, |l| l.window);
        if self.timer.wrapping_sub(self.frame) <= window {
            arrived = true;
        }
        if arrived && !self.update_current_behavior(host) {
            return;
        }
        self.timer = self.timer.wrapping_sub(self.frame);
        if self.leg.is_none() {
            return;
        }
        aim = self.aim(host, aim);
        let leg = self.leg.clone().expect("the current leg");
        let d = sub(self.desired, self.position);
        if !beyond_near(dot(d, d)) {
            let desired = self.desired;
            self.set_position(host, desired);
            if leg.radius >= 0.0 {
                let left = self.timer;
                self.update_current_behavior(host);
                self.timer = self.timer.wrapping_add(left);
            }
            return;
        }
        if leg.radius >= 0.0 && leg.target != INVALID {
            let e = sub(self.position, aim);
            let r2 = (f(leg.radius) * f(leg.radius)) as f32;
            if dot(e, e) <= r2 {
                let left = self.timer;
                self.update_current_behavior(host);
                self.timer = self.timer.wrapping_add(left);
                return;
            }
        }
        self.previous = self.position;
        match leg.kind {
            1 | 2 | 4 | 5 | 9 | 10 | 12 => self.move_accelerating(host),
            6 => self.move_spiral(host),
            13 => {
                self.move_accelerating(host);
                self.set_animation(host, 4);
            }
            _ => {}
        }
    }

    /// UpdateCurrentBehavior: the current leg freed; then for each next leg (none:
    /// 0): a ballistic leg's bounce sound (surfacemat.2da SOUND of its at the projectile
    /// group 15), a jump (kind 11) puts the projectile on its point (plus its target's position)
    /// between two AnimateExternal(1)s; the leg's children (spells.2da's projectile from here
    /// as this one turned, its time, the leg's point, this target, the leg's next type); the
    /// timer, the desired position and SetProjectileVelAndAccel; type 15 then aims at the leg's
    /// target's "impact", type 16 in an area plays 4011 here; it stays (1) unless
    /// a jump or a frame no shorter than its time.
    pub fn update_current_behavior<H: Host + ?Sized>(&mut self, host: &mut H) -> bool {
        self.leg = None;
        loop {
            let Some(leg) = self.legs.pop_front() else { return false };
            self.leg = Some(leg.clone());
            if leg.kind == 2
                && leg.surface != Some(-1)
                && let Some(row) = leg.surface
                && let Some(sound) = host.surface_sound(row)
            {
                host.sound(&sound, self.position, 15);
            }
            if leg.kind == 11 {
                self.set_animation(host, 0);
                host.animate_external(1.0);
                if leg.target == INVALID {
                    self.set_position(host, leg.point);
                } else if let Some(o) = host.object(leg.target) {
                    let at = [(f(leg.point[0]) + f(o.position[0])) as f32, (f(leg.point[1]) + f(o.position[1])) as f32, (f(leg.point[2]) + f(o.position[2])) as f32];
                    self.set_position(host, at);
                }
                host.animate_external(1.0);
                self.set_animation(host, 1);
            }
            for _ in 0..leg.spawn {
                let Some(spell) = host.spell(self.spell) else { break };
                // LoadModel of the spell's ProjModel and AttachToScene of
                // the area's scene are the Host's `spawn`; the child's area stays unset.
                let mut child = Projectile::new();
                child.set_spell_id(host, self.spell);
                child.position = self.position;
                let orientation = self.orientation;
                child.orientation = normalize(orientation);
                child.turn = Some(orientation);
                child.set_desired_position_timer(leg.ms);
                // SetAnimation with this projectile's current animation (the child's anim base
                // answers: the Host for the child is the scene's when it is made).
                child.animation = self.animation;
                child.desired = leg.point;
                child.set_desired_target_object(host, self.target, "");
                child.set_projectile_type(host, leg.next_type);
                host.spawn(child, &spell.model);
            }
            self.set_desired_position_timer(leg.ms);
            self.desired = leg.point;
            let orientation = self.orientation;
            self.set_vel_and_accel(host, orientation);
            if self.kind == 15 {
                self.turned_away = 1;
                self.set_desired_target_object(host, leg.target, "impact");
            } else if self.kind == 16 && self.in_area {
                host.fire_and_forget(0xfab, self.position);
            }
            if leg.kind != 11 && self.frame < self.timer {
                return true;
            }
        }
    }

    pub fn ai_update<H: Host + ?Sized>(&mut self, host: &mut H, ms: u32) -> Frame {
        self.frame = ms;
        if self.done == 1 {
            let held = self.timer;
            self.timer = 0;
            self.move_to_position(host);
            self.timer = held;
        } else {
            self.move_to_position(host);
        }
        if self.active != 1 {
            return Frame::Kept;
        }
        if self.looping {
            host.loop_move(self.position);
        }
        if self.done == 1 {
            if self.face_camera != 0 {
                let yaw = crate::head_turn::quaternion_yaw(host.camera());
                let a = ((f(yaw) - 90.0) * DEG_TO_RAD) as f32;
                let sin = f(a).sin() as f32;
                let cos = f(a).cos() as f32;
                self.set_orientation(host, [cos, sin, 0.0]);
            }
            self.timer = self.timer.saturating_sub(self.frame);
            if self.timer == 0 {
                if self.looping {
                    host.loop_stop();
                    self.looping = false;
                }
                return Frame::Gone;
            }
            return Frame::Kept;
        }
        if !matches!(self.animation, 1 | 3 | 4 | 10000) {
            return Frame::Kept;
        }
        if self.started == 0 {
            if self.looping {
                host.loop_stop();
                self.looping = false;
            }
            if !self.travel_sound.is_empty() {
                host.loop_start(&self.travel_sound, self.position);
                self.looping = true;
            }
        }
        if self.timer < 0x6f && self.kind >= 0xe && self.turned_away == 0 && host.deflects(self.target) && matches!(self.kind, 14 | 15) {
            let animation = if odd(host.rand()) { 0x283c } else { 0x283d };
            host.overlay(self.target, animation);
            self.turned_away = 1;
        }
        self.started = 1;
        if self.timer != 0 {
            return Frame::Kept;
        }
        self.set_animation(host, 2);
        self.done = 1;
        if self.looping {
            host.loop_stop();
            self.looping = false;
        }
        if !self.impact_sound.is_empty() {
            let sound = self.impact_sound.clone();
            host.sound(&sound, self.position, 14);
        }
        if self.stick == 0 {
            self.timer = 0;
            return Frame::Kept;
        }
        if host.object(self.target).is_some() {
            let hung = match self.stick_mode {
                0 | 2 => match host.stick_model(self.target, self.stick_mode) {
                    Some(true) => true,
                    Some(false) => {
                        self.linger = 0;
                        false
                    }
                    None => false,
                },
                _ => false,
            };
            if hung && host.has_model() && matches!(self.stick_mode, 0 | 2) {
                let node = if self.stick_mode == 0 { self.hook.clone() } else { format!("imp_shield_{}", (host.rand() & 1) + 1) };
                let o = self.orientation;
                let q = crate::head_turn::yaw_pitch_roll(crate::combat_fx::vector_yaw(o), crate::combat_fx::vector_pitch(o), 0.0);
                host.stick(self.target, &node, q);
            }
            if host.creature(self.target) && self.sparks != 0 {
                let direction = sub(self.position, self.previous);
                let hit = Hit { damage: self.damage, result: if self.critical == 0 { 1 } else { 2 } };
                let hook = self.hook.clone();
                host.hit_visuals(self.target, self.sparks, hit, direction, &hook);
                self.sparks = 0;
            }
        }
        self.timer = self.linger;
        Frame::Kept
    }
}

/// CSWCAnimBaseProjectile::SetAnimation's names: 0 "default", 1 "travel01", 2
/// "impact01" (once), 3 "throwout", 4 "throwback"; anything else none.
pub fn animation_name(number: u16) -> Option<(&'static str, bool)> {
    match number {
        0 => Some(("default", false)),
        1 => Some(("travel01", false)),
        2 => Some(("impact01", true)),
        3 => Some(("throwout", false)),
        4 => Some(("throwback", false)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Host over a few objects, flat ground at z 0 (surface 3) with a hole for x above 100,
    /// a fixed rand sequence, and a log of the calls.
    #[derive(Default)]
    struct Test {
        objects: Vec<(u32, Object, Vec<(String, [f32; 3])>)>,
        rands: Vec<i32>,
        drawn: usize,
        side: u32,
        log: Vec<String>,
    }

    impl Host for Test {
        fn object(&self, id: u32) -> Option<Object> {
            self.objects.iter().find(|o| o.0 == id).map(|o| o.1.clone())
        }
        fn node(&self, id: u32, name: &str) -> Option<[f32; 3]> {
            self.objects.iter().find(|o| o.0 == id)?.2.iter().find(|n| n.0.eq_ignore_ascii_case(name)).map(|n| n.1)
        }
        fn rand(&mut self) -> i32 {
            let r = self.rands[self.drawn % self.rands.len().max(1)];
            self.drawn += 1;
            r
        }
        fn burst_side(&mut self) -> &mut u32 {
            &mut self.side
        }
        fn ground(&mut self, x: f32, _y: f32) -> Option<(f32, i32)> {
            (x <= 100.0).then_some((0.0, 3))
        }
        fn animation(&mut self, number: u16) -> bool {
            self.log.push(format!("animation {number}"));
            true
        }
        fn sound(&mut self, resref: &str, _at: [f32; 3], group: u32) {
            self.log.push(format!("sound {resref} {group}"));
        }
        fn loop_start(&mut self, resref: &str, _at: [f32; 3]) {
            self.log.push(format!("loop {resref}"));
        }
        fn loop_stop(&mut self) {
            self.log.push("loop stop".to_string());
        }
        fn deflects(&self, id: u32) -> bool {
            id == 7
        }
        fn overlay(&mut self, id: u32, animation: u16) {
            self.log.push(format!("overlay {id} {animation:#x}"));
        }
        fn spell(&self, id: u32) -> Option<Spell> {
            (id == 87).then(|| Spell { model: "w_FragGren_001".to_string(), sound: "gren_fly".to_string(), orientation: 1 })
        }
    }

    #[test]
    fn the_constructor_sets_expected_bytes() {
        let p = Projectile::new();
        assert_eq!((p.stick, p.active, p.linger, p.target, p.attacker, p.hook.as_str(), p.animation), (1, 1, 1, INVALID, INVALID, "impact", 10000));
        assert_eq!(animation_name(2), Some(("impact01", true)));
        assert_eq!(animation_name(4), Some(("throwback", false)));
        assert_eq!(animation_name(5), None);
    }

    #[test]
    fn the_target_hook_follows_placeables_and_doors() {
        let mut h = Test::default();
        h.objects.push((1, Object { kind: 9, placeable: Some("footlker".to_string()), ..Default::default() }, vec![]));
        h.objects.push((2, Object { kind: 10, door: Some("dor_lhr01".to_string()), ..Default::default() }, vec![]));
        h.objects.push((3, Object { kind: 5, ..Default::default() }, vec![]));
        let mut p = Projectile::new();
        p.set_desired_target_object(&mut h, 1, "impact_bolt");
        assert_eq!((p.target, p.hook.as_str()), (1, "footlker_impact"));
        p.set_desired_target_object(&mut h, 2, "impact");
        assert_eq!(p.hook, "dor_lhr01impc");
        p.set_desired_target_object(&mut h, 3, "");
        assert_eq!(p.hook, "impact");
        // A missing object: the name given, and the id anyway (the INVALID it writes
        // first is overwritten).
        p.set_desired_target_object(&mut h, 0x55, "impact_bolt");
        assert_eq!((p.target, p.hook.as_str()), (0x55, "impact_bolt"));
    }

    #[test]
    fn the_spell_id_sets_the_sounds_and_facing() {
        let mut h = Test::default();
        let mut p = Projectile::new();
        p.face_camera = 1;
        p.set_spell_id(&mut h, 87);
        assert_eq!((p.spell, p.travel_sound.as_str(), p.impact_sound.as_str(), p.facing, p.face_camera), (87, "gren_fly", "gren_fly", 1, 0));
        // No such spell: nothing; 11000: only the cow.
        let mut q = Projectile::new();
        q.set_spell_id(&mut h, 5);
        assert_eq!(q, Projectile::new());
        q.set_spell_id(&mut h, 11000);
        assert_eq!((q.spell, q.impact_sound.as_str(), q.travel_sound.as_str()), (11000, "c_cow_dead", ""));
    }

    #[test]
    fn a_grenade_bounces_four_times_or_flies_once() {
        // : 80, 90, 95 and 100% of the way, 60/20/10/10% of 1000 ms (the game's
        // doubles, truncated), each ballistic with the ground's surface.
        let mut h = Test::default();
        let mut p = Projectile::new();
        p.position = [0.0, 0.0, 1.5];
        p.desired = [10.0, 0.0, 0.0];
        p.set_desired_position_timer(1000);
        p.set_projectile_type(&mut h, 11);
        let mut legs: Vec<Behavior> = p.leg.iter().cloned().collect();
        legs.extend(p.legs.iter().cloned());
        let got: Vec<(f32, u32, u8, Option<i32>)> = legs.iter().map(|l| (l.point[0], l.ms, l.kind, l.surface)).collect();
        assert_eq!(got, [(8.0, 600, 2, Some(3)), (9.0, 200, 2, Some(3)), (9.5, 100, 2, Some(3)), (10.0, 100, 2, Some(3))]);
        assert!(legs.iter().all(|l| l.point[2] == 0.0 && l.radius == -1.0));
        assert_eq!(p.acceleration, [0.0, 0.0, -9.810_000_4]);
        // A hole under one point: one leg to the base over the whole time.
        let mut p = Projectile::new();
        p.position = [0.0, 0.0, 1.5];
        p.desired = [104.0, 0.0, 0.0];
        p.set_desired_position_timer(1000);
        p.set_projectile_type(&mut h, 12);
        assert!(p.legs.is_empty());
        let leg = p.leg.as_ref().unwrap();
        assert_eq!((leg.point, leg.ms, leg.target, leg.surface), ([104.0, 0.0, 0.0], 1000, INVALID, None));
    }

    #[test]
    fn update_current_behavior_keeps_the_last_leg_taken() {
        // : a leg longer than the frame stays; with the list run out it
        // answers 0 with the last leg taken still current.
        let mut h = Test::default();
        let leg = |ms: u32| Behavior::new(1, [ms as f32, 0.0, 0.0], ms, INVALID);
        let mut p = Projectile::new();
        p.frame = 16;
        p.legs = [leg(10), leg(500)].into_iter().collect();
        assert!(p.update_current_behavior(&mut h));
        assert_eq!((p.leg.as_ref().map(|l| l.ms), p.timer, p.desired), (Some(500), 500, [500.0, 0.0, 0.0]));
        p.legs = [leg(10)].into_iter().collect();
        assert!(!p.update_current_behavior(&mut h));
        assert_eq!(p.leg.as_ref().map(|l| l.ms), Some(10));
        p.legs.clear();
        assert!(!p.update_current_behavior(&mut h));
        assert_eq!(p.leg, None);
        // Type 15 aims at the leg's target's "impact" and counts as turned away.
        let mut p = Projectile::new();
        p.kind = 15;
        p.legs = [Behavior::new(1, [0.0; 3], 300, 9)].into_iter().collect();
        assert!(p.update_current_behavior(&mut h));
        assert_eq!((p.target, p.hook.as_str(), p.turned_away), (9, "impact", 1));
    }

    /// The children's Host: Test plus what spawn hands over.
    #[derive(Default)]
    struct Spawning {
        test: Test,
        children: Vec<(Projectile, String)>,
    }

    impl Host for Spawning {
        fn object(&self, id: u32) -> Option<Object> {
            self.test.object(id)
        }
        fn node(&self, id: u32, name: &str) -> Option<[f32; 3]> {
            self.test.node(id, name)
        }
        fn rand(&mut self) -> i32 {
            self.test.rand()
        }
        fn burst_side(&mut self) -> &mut u32 {
            self.test.burst_side()
        }
        fn ground(&mut self, x: f32, y: f32) -> Option<(f32, i32)> {
            self.test.ground(x, y)
        }
        fn animation(&mut self, number: u16) -> bool {
            self.test.animation(number)
        }
        fn spell(&self, id: u32) -> Option<Spell> {
            self.test.spell(id)
        }
        fn spawn(&mut self, child: Projectile, model: &str) {
            self.children.push((child, model.to_string()));
        }
    }

    #[test]
    fn a_leg_makes_its_children() {
        // : for each of the leg's while the spell is in the array: a
        // projectile with the spell's id and ProjModel, here and turned as this one, the leg's
        // time and point, this target (SetDesiredTargetObject with ""), the leg's next type
        // (SetProjectileType). The type 50 cluster's burst leg makes three type-9 children.
        let mut h = Spawning { test: Test { rands: vec![7, 300, 12], ..Default::default() }, children: Vec::new() };
        let mut p = Projectile::new();
        p.spell = 87;
        p.position = [1.0, 2.0, 3.0];
        p.orientation = [0.0, 1.0, 0.0];
        p.animation = 1;
        let mut leg = Behavior::new(4, [10.0, 0.0, 0.0], 600, INVALID);
        leg.spawn = 3;
        leg.next_type = 9;
        p.legs = [leg].into_iter().collect();
        assert!(p.update_current_behavior(&mut h));
        assert_eq!(h.children.len(), 3);
        for (c, model) in &h.children {
            assert_eq!(model, "w_FragGren_001");
            assert_eq!((c.spell, c.position, c.orientation, c.total, c.kind, c.target, c.hook.as_str(), c.animation), (87, [1.0, 2.0, 3.0], [0.0, 1.0, 0.0], 600, 9, INVALID, "impact", 1));
            assert_eq!(c.leg.as_ref().map(|l| (l.kind, l.point)), Some((9, [10.0, 0.0, 0.0])));
        }
        // No such spell: none.
        let mut h = Spawning { test: Test { rands: vec![1], ..Default::default() }, children: Vec::new() };
        let mut p = Projectile::new();
        p.spell = 3;
        let mut leg = Behavior::new(4, [10.0, 0.0, 0.0], 600, INVALID);
        leg.spawn = 3;
        p.legs = [leg].into_iter().collect();
        p.update_current_behavior(&mut h);
        assert!(h.children.is_empty());
    }

    #[test]
    fn ai_update_flies_to_the_impact_then_lingers_and_goes() {
        // : the first active frame starts the travel loop; at timer 0 SetAnimation(2)
        // done, the loop stops, the impact sound in group 14; the timer becomes the linger
        // and the projectile goes when it runs out.
        let mut h = Test::default();
        let mut p = Projectile::new();
        p.position = [0.0, 0.0, 1.0];
        p.desired = [3.0, 0.0, 1.0];
        p.travel_sound = "fly".to_string();
        p.impact_sound = "boom".to_string();
        p.linger = 40;
        p.set_desired_position_timer(100);
        p.set_projectile_type(&mut h, 1);
        assert_eq!(p.ai_update(&mut h, 30), Frame::Kept);
        assert_eq!((p.timer, p.done), (70, 0));
        assert_eq!(h.log, ["loop fly".to_string()]);
        assert_eq!(p.ai_update(&mut h, 80), Frame::Kept);
        assert_eq!(p.position, [3.0, 0.0, 1.0]);
        assert_eq!((p.done, p.timer, p.animation), (1, 40, 2));
        assert_eq!(h.log[1..], ["animation 2".to_string(), "loop stop".to_string(), "sound boom 14".to_string()]);
        assert_eq!(p.ai_update(&mut h, 25), Frame::Kept);
        assert_eq!(p.timer, 15);
        assert_eq!(p.ai_update(&mut h, 15), Frame::Gone);
    }

    #[test]
    fn a_turned_bolt_makes_its_target_flinch_once() {
        // : under 111 ms from the mark, types 14 and 15
        // not yet turned away, a target that deflects: rand odd 0x283c, even 0x283d.
        let mut h = Test { rands: vec![5, 2], ..Default::default() };
        h.objects.push((7, Object { kind: 5, position: [5.0, 0.0, 0.0], model: true, ..Default::default() }, vec![]));
        let mut p = Projectile::new();
        p.desired = [5.0, 0.0, 0.0];
        p.target = 7;
        p.landing = [9.0, 0.0, 0.0];
        p.onward = 400;
        p.set_desired_position_timer(500);
        p.set_projectile_type(&mut h, 14);
        // 16 ms frames: nothing while 111 ms or more are left of the leg.
        while p.timer >= 0x6f + 16 {
            p.ai_update(&mut h, 16);
            assert!(h.log.iter().all(|l| !l.starts_with("overlay")), "{} ms left: {:?}", p.timer, h.log);
        }
        p.ai_update(&mut h, 16);
        assert!(p.timer < 0x6f, "{}", p.timer);
        assert_eq!(p.turned_away, 1);
        assert!(h.log.contains(&"overlay 7 0x283c".to_string()));
        p.ai_update(&mut h, 16);
        assert_eq!(h.log.iter().filter(|l| l.starts_with("overlay")).count(), 1);
        assert_eq!(h.drawn, 1);
    }
}
