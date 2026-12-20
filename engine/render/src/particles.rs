//! Particle emitters as the client runs and draws them.
//!
//! Randomness comes from the C runtime's rand, whose one stream the whole process shares
//! (only grass and CClientExoApp::StartServices call srand), so the particles of a game frame
//! can't be reproduced from outside; the draws are made in the engine's order and with its
//! arithmetic, from a stream of our own, so the distribution and the look are the game's.

use glam::{Mat4, Quat, Vec3};
use tsl_formats::mdl::{Emitter as MdlEmitter, Node, Part};

use crate::grass::MsvcRand;

mod birth;
mod lightning;
mod moves;
pub mod x87;
pub use birth::{ChunkGob, chunk_gob_start};
pub use lightning::{BRANCH_DISPATCH, BRANCH_GOB_NODE, Lightning, TARGET_HOOK};
pub use moves::{MoveScene, Surroundings, segment_project};

/// Controller numbers (= PartEmitter offsets) the update and draw read.
pub mod key {
    pub const ALPHA_END: u32 = 80;
    pub const ALPHA_START: u32 = 84;
    pub const BIRTHRATE: u32 = 88;
    pub const BOUNCE_CO: u32 = 92;
    pub const COMBINE_TIME: u32 = 96;
    pub const DRAG: u32 = 100;
    pub const FPS: u32 = 104;
    pub const FRAME_END: u32 = 108;
    pub const FRAME_START: u32 = 112;
    pub const GRAV: u32 = 116;
    pub const LIFE_EXP: u32 = 120;
    pub const MASS: u32 = 124;
    pub const P2P_BEZIER2: u32 = 128;
    pub const P2P_BEZIER3: u32 = 132;
    pub const PARTICLE_ROT: u32 = 136;
    pub const RANDVEL: u32 = 140;
    pub const SIZE_START: u32 = 144;
    pub const SIZE_END: u32 = 148;
    pub const SIZE_START_Y: u32 = 152;
    pub const SIZE_END_Y: u32 = 156;
    pub const SPREAD: u32 = 160;
    pub const THRESHOLD: u32 = 164;
    pub const VELOCITY: u32 = 168;
    pub const XSIZE: u32 = 172;
    pub const YSIZE: u32 = 176;
    pub const BLURLENGTH: u32 = 180;
    pub const LIGHTNING_DELAY: u32 = 184;
    pub const LIGHTNING_RADIUS: u32 = 188;
    pub const LIGHTNING_SCALE: u32 = 192;
    pub const LIGHTNING_SUBDIV: u32 = 196;
    pub const LIGHTNING_ZIGZAG: u32 = 200;
    pub const ALPHA_MID: u32 = 216;
    pub const PERCENT_START: u32 = 220;
    pub const PERCENT_MID: u32 = 224;
    pub const PERCENT_END: u32 = 228;
    pub const SIZE_MID: u32 = 232;
    pub const SIZE_MID_Y: u32 = 236;
    pub const RANDOM_BIRTH_RATE: u32 = 240;
    pub const TARGETSIZE: u32 = 252;
    pub const NUM_CONTROL_PTS: u32 = 256;
    pub const CONTROLPT_RADIUS: u32 = 260;
    pub const CONTROLPT_DELAY: u32 = 264;
    pub const TANGENT_SPREAD: u32 = 268;
    pub const TANGENT_LENGTH: u32 = 272;
    pub const COLOR_MID: u32 = 284;
    pub const COLOR_END: u32 = 380;
    pub const COLOR_START: u32 = 392;
    pub const DETONATE: u32 = 502;
}

pub mod flag {
    pub const P2P: u32 = 0x1;
    pub const P2P_SEL: u32 = 0x2;
    pub const AFFECTED_BY_WIND: u32 = 0x4;
    pub const BOUNCE: u32 = 0x10;
    pub const RANDOM: u32 = 0x20;
    pub const INHERIT: u32 = 0x40;
    pub const INHERIT_VEL: u32 = 0x80;
    pub const INHERIT_LOCAL: u32 = 0x100;
    pub const SPLAT: u32 = 0x200;
    pub const INHERIT_PART: u32 = 0x400;
    pub const RANDOM_FRAMES: u32 = 0x1000;
}

const TWO_PI: f32 = 6.283_185_5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NodeFields {
    pub dead_space: f32,
    pub blast_radius: f32,
    pub blast_length: f32,
}

/// The emitter's controller values, at their PartEmitter offsets (index = controller / 4),
/// and its node's fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Values(pub [f32; 128], pub NodeFields);

impl Default for Values {
    /// PartEmitter::PartEmitter's defaults: zero, except blurlength 1 and percentStart, Mid
    /// and End 255 (which the draw reads as "no percent keys": start to end over the life).
    fn default() -> Values {
        let mut v = [0.0; 128];
        v[key::BLURLENGTH as usize / 4] = 1.0;
        for k in [key::PERCENT_START, key::PERCENT_MID, key::PERCENT_END] {
            v[k as usize / 4] = 255.0;
        }
        Values(v, NodeFields::default())
    }
}

impl Values {
    pub fn get(&self, kind: u32) -> f32 {
        self.0[kind as usize / 4]
    }

    pub fn colour(&self, kind: u32) -> Vec3 {
        let i = kind as usize / 4;
        Vec3::new(self.0[i], self.0[i + 1], self.0[i + 2])
    }

    /// Sets the controller `kind` from a key's values (colours take three).
    pub fn set(&mut self, kind: u32, values: &[f32]) {
        let i = kind as usize / 4;
        if !kind.is_multiple_of(4) || i >= self.0.len() {
            return;
        }
        let width = if matches!(kind, key::COLOR_START | key::COLOR_MID | key::COLOR_END) { 3 } else { 1 };
        for (k, v) in values.iter().take(width).enumerate() {
            if let Some(slot) = self.0.get_mut(i + k) {
                *slot = *v;
            }
        }
    }

    /// The node's own controller values over the defaults, and its fields.
    pub fn from_node(node: &Node) -> Values {
        let mut values = Values::default();
        for c in &node.controllers {
            if c.keys() > 0 && !matches!(c.kind, 8 | 20 | 36) {
                values.set(c.kind, c.key(0));
            }
        }
        if let Part::Emitter(e) = &node.part {
            values.1 = NodeFields { dead_space: e.dead_space, blast_radius: e.blast_radius, blast_length: e.blast_length };
        }
        values
    }
}

/// The emitter's update class (MdlNodeEmitter::InternalCreateInstance picks it by
/// the "update" string).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    Fountain,
    Single,
    Explosion,
    Lightning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Render {
    Normal = 1,
    BillboardToLocalZ = 2,
    BillboardToWorldZ = 3,
    Linked = 4,
    AlignedToWorldZ = 5,
    AlignedToParticleDir = 8,
    MotionBlur = 9,
}

/// The blend mode: Normal, Punch-Through, else Lighten.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ParticleBlend {
    /// SRC_ALPHA, ONE_MINUS_SRC_ALPHA.
    Normal,
    /// No blending; the alpha test.
    PunchThrough,
    /// SRC_ALPHA, ONE with GL_FOG off.
    Lighten,
}

/// What a model's emitter node is, read once.
#[derive(Clone, Debug)]
pub struct EmitterDef {
    pub update: Update,
    pub render: Render,
    pub blend: ParticleBlend,
    pub spawn_type: u32,
    pub flags: u32,
    pub grid: (u32, u32),
    pub texture: String,
    /// A chunk model's name: ChunkyParticle draws it at each particle (not drawn here).
    pub chunk: Option<String>,
    pub two_sided: bool,
    pub looping: bool,
    pub render_order: i16,
    pub branch_count: u32,
    pub smoothing: bool,
    pub frame_blending: bool,
}

impl EmitterDef {
    /// The emitter's classes from its node strings, as InternalCreateInstance and
    /// PartEmitter::Initialize compare them (render with strcmp, blend with stricmp);
    /// None for an update class the engine doesn't make.
    pub fn new(e: &MdlEmitter) -> Option<EmitterDef> {
        let update = match e.update.as_str() {
            "Fountain" => Update::Fountain,
            "Single" => Update::Single,
            "Explosion" => Update::Explosion,
            "Lightning" => Update::Lightning,
            _ => return None,
        };
        // An unknown render string leaves at 0, which every draw treats like the
        // last case of chain (camera facing, aligned up): Normal is close.
        let render = match e.render.as_str() {
            "Normal" => Render::Normal,
            "Billboard_to_World_Z" => Render::BillboardToWorldZ,
            "Billboard_to_Local_Z" => Render::BillboardToLocalZ,
            "Linked" => Render::Linked,
            "Aligned_to_World_Z" => Render::AlignedToWorldZ,
            "Aligned_to_Particle_Dir" => Render::AlignedToParticleDir,
            "Motion_Blur" => Render::MotionBlur,
            _ => Render::Normal,
        };
        let blend = if e.blend.eq_ignore_ascii_case("Normal") {
            ParticleBlend::Normal
        } else if e.blend.eq_ignore_ascii_case("PunchThrough") || e.blend.eq_ignore_ascii_case("Punch-Through") {
            ParticleBlend::PunchThrough
        } else {
            ParticleBlend::Lighten
        };
        let chunk = Some(e.chunk_name.trim().to_string()).filter(|c| !c.is_empty() && !c.eq_ignore_ascii_case("null"));
        Some(EmitterDef {
            update,
            render,
            blend,
            spawn_type: e.spawn_type,
            flags: e.flags,
            grid: (e.x_grid.max(1), e.y_grid.max(1)),
            texture: e.texture.clone(),
            chunk,
            two_sided: e.two_sided_texture != 0,
            looping: e.looping != 0,
            render_order: e.render_order as i16,
            branch_count: e.branch_count,
            smoothing: e.control_point_smoothing != 0,
            frame_blending: e.frame_blending,
        })
    }

    fn has(&self, f: u32) -> bool {
        self.flags & f != 0
    }
}

/// One particle (the engine's Particle, 0x74 bytes; offsets in the field docs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Particle {
    pub pos: Vec3,
    /// : the turn about the billboard axis (particleRot per second).
    pub rot: f32,
    pub inherit_speed: f32,
    pub inherit_dir: Vec3,
    /// : the orientation the spread gave it.
    pub q: Quat,
    /// : the texture-grid frame.
    pub frame: i32,
    pub frame_clock: f32,
    pub frame_mark: f32,
    /// : the direction it was emitted in.
    pub dir: Vec3,
    pub vel: Vec3,
    /// : where it was (the motion blur tail; set at birth).
    pub prev: Vec3,
    /// : stopped by a bounce.
    pub stuck: bool,
    /// : seconds alive.
    pub age: f32,
}

/// The emitter's world transform for a frame and its object's.
#[derive(Clone, Copy)]
pub struct Placement<'a> {
    /// The emitter node in world space.
    pub world: Mat4,
    /// The object (Gob) it belongs to, if any: its position and rotation.
    pub gob: Option<(Vec3, Quat)>,
    /// The Gob's scale, 1 for every object here.
    pub scale: f32,
    /// A p2p emitter's target (the Gob of its child reference node): position and turn.
    pub target: Option<(Vec3, Quat)>,
    /// The emitter part's local orientation.
    pub local: Quat,
    /// The scene's answers to the moves (its wind for emitters with
    /// affectedByWind, its segment test for bouncing ones) and its camera (the spread's dead
    /// space); the scene's [`crate::wind::Wind`] alone answers the wind and no hits.
    pub wind: Option<&'a dyn MoveScene>,
    /// The Gob's object's, when the Gob has that object (a fade: holds
    /// the emitter still while it is under 1, [`frozen`]). redemption objects have none.
    pub fade: Option<f32>,
}

pub fn frozen(on_gob: bool, fade: Option<f32>) -> bool {
    on_gob && fade.is_some_and(|f| f < 1.0)
}

impl std::fmt::Debug for Placement<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Placement")
            .field("world", &self.world)
            .field("gob", &self.gob)
            .field("scale", &self.scale)
            .field("target", &self.target)
            .field("local", &self.local)
            .field("wind", &self.wind.is_some())
            .field("fade", &self.fade)
            .finish()
    }
}

/// A running emitter (PartEmitter).
#[derive(Clone, Debug)]
pub struct Emitter {
    pub def: EmitterDef,
    /// The node's own values (the animations' keys go over these each frame).
    pub base: Values,
    pub values: Values,
    pub pos: Vec3,
    pub quat: Quat,
    pub prev_pos: Vec3,
    pub prev_quat: Quat,
    pub last_pos: Vec3,
    pub last_quat: Quat,
    pub axes: [Vec3; 3],
    /// : time since the last births.
    pub acc: f32,
    /// : spawn type 1's distance left over.
    pub trail: Vec3,
    pub detonate: bool,
    pub detonated: f32,
    /// : placed once.
    pub placed: bool,
    pub particles: Vec<Particle>,
    /// Dead particles kept for reuse: a reused one is initialized once
    /// a new one twice (its constructor runs Particle::initialize too), which matters for the
    /// rand calls.
    pub pool: usize,
    /// A LightningEmitter's state and branches.
    pub lightning: Option<Box<Lightning>>,
    /// The weather flag with the
    /// module camera's position: wraps each moved particle's x and y within ±5 of
    /// it (src/weather.rs).
    pub wrap: Option<Vec3>,
    /// The scene camera's position the spread's dead-space turn looks
    /// from, as the last step's [`MoveScene::camera`] gave it.
    pub camera: Vec3,
    pub radius: f32,
    pub fall_speed: f32,
    /// Point-source winds the last step's detonation asked for, for the scene's WindManager.
    pub blasts: Vec<crate::wind::PointSource>,
}

impl Emitter {
    pub fn new(def: EmitterDef, base: Values) -> Emitter {
        let mut e = Emitter::new_plain(def, base);
        if e.def.update == Update::Lightning {
            e.base.set(key::LIFE_EXP, &[1.0]);
            e.values.set(key::LIFE_EXP, &[1.0]);
            e.lightning = Some(Box::new(Lightning::new(&e)));
        }
        e
    }

    fn new_plain(def: EmitterDef, base: Values) -> Emitter {
        Emitter {
            def,
            values: base.clone(),
            base,
            pos: Vec3::ZERO,
            quat: Quat::IDENTITY,
            prev_pos: Vec3::ZERO,
            prev_quat: Quat::IDENTITY,
            last_pos: Vec3::ZERO,
            last_quat: Quat::IDENTITY,
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            acc: 0.0,
            trail: Vec3::ZERO,
            detonate: false,
            detonated: 0.0,
            placed: false,
            particles: Vec::new(),
            pool: 0,
            lightning: None,
            wrap: None,
            camera: Vec3::ZERO,
            radius: 0.0,
            fall_speed: 0.0,
            blasts: Vec::new(),
        }
    }

    fn v(&self, kind: u32) -> f32 {
        self.values.get(kind)
    }

    /// : move to this frame's transform, then run the update class and the
    /// texture-grid frame stepper the draw runs.
    pub fn step(&mut self, at: &Placement<'_>, dt: f32, rand: &mut MsvcRand) {
        if frozen(at.gob.is_some(), at.fade) {
            return;
        }
        let (_, quat, pos) = at.world.to_scale_rotation_translation();
        let quat = quat.normalize();
        if let Some(scene) = at.wind {
            self.camera = Vec3::from(scene.camera());
        }
        let first = !self.placed;
        self.track(pos, quat, at.gob);
        if let Some(l) = self.lightning.as_mut() {
            l.target = at.target;
            l.local = at.local;
        }
        let needs_lightning_init = self.lightning.as_ref().is_some_and(|l| l.a.len() < 2 && at.target.is_some());
        if first || needs_lightning_init {
            // The target branch (lightning.rs): for any emitter with a target, the
            // control points of a lightning emitter. Re-try if an earlier tick ran with target=None.
            self.place_at_target(at.target);
        }
        self.update(at, dt, rand);
    }

    pub fn track(&mut self, pos: Vec3, quat: Quat, gob: Option<(Vec3, Quat)>) {
        let inherit_local = self.def.has(flag::INHERIT_LOCAL);
        let inherit_part = self.def.has(flag::INHERIT_PART);
        let mut gob_moved = [0.0f32; 3];
        if inherit_local
            && self.placed
            && let Some((gob_pos, _)) = gob
        {
            gob_moved = x87::sub(gob_pos.to_array(), self.last_pos.to_array());
        }
        if !self.placed {
            self.pos = pos;
            self.quat = quat;
            if let Some((gob_pos, gob_quat)) = gob
                && (inherit_part || inherit_local)
            {
                self.last_pos = gob_pos;
                self.last_quat = gob_quat;
            }
            if inherit_part {
                self.last_pos = self.pos;
                self.last_quat = self.quat;
            }
            self.placed = true;
        }
        self.prev_pos = if inherit_local { Vec3::from(x87::add(self.pos.to_array(), gob_moved)) } else { self.pos };
        self.prev_quat = self.quat;
        self.pos = pos;
        self.quat = quat;
        let q = x87::from_quat(quat);
        self.axes = [Vec3::from(x87::xdir(q)), Vec3::from(x87::ydir(q)), Vec3::from(x87::zdir(q))];
    }

    pub fn calculate_radius(&mut self, huge: bool, world: [f32; 3], target: Option<[f32; 3]>, wind: Option<[f32; 3]>, chunks: &[Option<([f32; 3], f32)>]) {
        use x87::{magnitude, sub, w};
        if huge {
            self.radius = 10000.0;
            return;
        }
        if let Some(t) = target {
            self.radius = magnitude(sub(t, world));
            return;
        }
        let fall = (w(self.v(key::MASS)) * -9.810_000_419_616_7) as f32;
        self.fall_speed = if fall < 0.0 { -fall } else { fall };
        let gust = wind.map_or(0.0, magnitude);
        let life = w(self.v(key::LIFE_EXP));
        let mut r = ((((w(self.v(key::VELOCITY)) + w(self.v(key::RANDVEL))) + w(gust)) * life) + (((w(self.fall_speed) * 0.5) * life) * life)) as f32;
        // `jp` / `jne` on the status word: a NaN takes the later operand.
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        let widest = |start: f32, end: f32, mid: f32| -> f32 {
            let a = if !(end < start) { end } else { start };
            let a = if !(a > mid) { mid } else { a };
            (w(a) * 0.5) as f32
        };
        let half = widest(self.v(key::SIZE_START), self.v(key::SIZE_END), self.v(key::SIZE_MID));
        let mut half_y = widest(self.v(key::SIZE_START_Y), self.v(key::SIZE_END_Y), self.v(key::SIZE_MID_Y));
        if half_y <= 0.0 {
            half_y = half;
        }
        let diagonal = ((w(half_y) * w(half_y)) + (w(half) * w(half))) as f32;
        r = (w(r) + w(w(diagonal).sqrt() as f32)) as f32;
        let (ys, xs) = (w(self.v(key::YSIZE)) / 100.0, w(self.v(key::XSIZE)) / 100.0);
        let rectangle = ((ys * ys) + (xs * xs)) as f32;
        r = (w(r) + w(w(rectangle).sqrt() as f32)) as f32;
        r = (w(r) * w(1.15f32)) as f32;
        for chunk in chunks {
            let Some((at, radius)) = chunk else { continue };
            let reach = magnitude(sub(*at, world));
            let far = w(reach) + w(*radius);
            r = if far >= w(r) || far.is_nan() || r.is_nan() { far as f32 } else { r };
        }
        self.radius = r;
    }

    /// The class's Update and the draw's frame stepper.
    pub fn update(&mut self, at: &Placement<'_>, dt: f32, rand: &mut MsvcRand) {
        match self.def.update {
            Update::Fountain => self.fountain(at, dt, rand),
            Update::Single => self.single(at, dt, rand),
            Update::Explosion => self.explosion(at, dt, rand),
            Update::Lightning => self.lightning_update(dt, at.scale, rand),
        }
        // ChunkyParticle draws don't step frames; the other draws do (a
        // lightning emitter's branches too, drawn before it).
        if self.def.chunk.is_none() {
            self.step_frames(rand);
            if let Some(l) = self.lightning.as_mut() {
                for b in l.branches.iter_mut().take(l.active) {
                    b.step_frames(rand);
                }
            }
        }
    }

    /// FountainEmitter::Update.
    fn fountain(&mut self, at: &Placement<'_>, dt: f32, rand: &mut MsvcRand) {
        let mut birthrate = self.v(key::BIRTHRATE);
        self.check_life(dt);
        self.age_and_turn(dt);
        self.move_func(at, dt, rand);
        // ftol(birthrate) > 0.
        if (birthrate as i32) <= 0 {
            return;
        }
        let interval = 1.0 / birthrate;
        if self.def.spawn_type == 0 {
            self.acc += dt;
            if self.acc < interval {
                return;
            }
            // m_fRandomBirthRate, rounded (frndint): the rate goes up or down by up to it.
            let spread = self.v(key::RANDOM_BIRTH_RATE).round_ties_even() as i32;
            if spread > 0 {
                if rand.rand() % 2 != 0 {
                    birthrate += (rand.rand() % spread) as f32;
                } else {
                    birthrate -= (rand.rand() % spread) as f32;
                }
                if birthrate < 0.0 {
                    birthrate = 0.0;
                }
            }
            // ftol(acc * rate) % (ftol(rate) + 1) particles.
            let count = (self.acc as f64 * birthrate as f64) as i32 % ((birthrate as i32) + 1);
            for _ in 0..count.max(0) {
                self.spawn(at, dt, rand, true, at.scale);
            }
            self.acc = 0.0;
        } else {
            // Spawn type 1: particles every 1/birthrate along the path moved since last frame.
            let moved = (self.pos - self.prev_pos) + self.trail;
            let length = moved.length();
            let unit = if length > 0.0 { moved * (1.0 / length) } else { Vec3::ZERO };
            let count = (length as f64 * birthrate as f64) as i32;
            for i in 0..count.max(0) {
                self.spawn(at, dt, rand, true, at.scale);
                if self.v(key::XSIZE) == 0.0 && self.v(key::YSIZE) == 0.0 {
                    let n = self.particles.len();
                    if n < 2 {
                        self.particles[0].pos = self.pos - unit * length;
                    } else {
                        let along = interval * (i + 1) as f32;
                        self.particles[n - 1].pos = unit * along + (self.prev_pos - self.trail);
                    }
                }
            }
            let used = interval * count.max(0) as f32;
            self.trail = moved - unit * used;
        }
    }

    /// SingleEmitter::Update: one particle, made once and kept. The birthrate goes
    /// through _ftol, and a lifeExp not over 0 (NaN
    /// too) lets a particle whose age went under 0 take dt.
    pub fn single(&mut self, at: &Placement<'_>, dt: f32, rand: &mut MsvcRand) {
        if x87::ftol(x87::w(self.v(key::BIRTHRATE))) == 0 {
            self.particles.clear();
            return;
        }
        if self.particles.is_empty() {
            // The constructor's Particle::initialize(dt, 1) only.
            let mut p = Particle::default();
            self.initialize(&mut p, dt, 1.0, rand);
            self.particles.push(p);
            self.check_random(rand);
            return;
        }
        let life = self.v(key::LIFE_EXP);
        let p = &mut self.particles[0];
        p.age += dt;
        if life > 0.0 {
            if life < p.age && self.def.looping {
                p.age = 0.0;
            }
        } else if p.age < 0.0 {
            p.age = dt;
        }
        self.age_and_turn_from(0, dt);
        // Single moves its particle like the others (inherit carries it along).
        self.move_func(at, dt, rand);
    }

    pub fn detonate_event(&mut self) {
        self.detonate = true;
    }

    /// ExplosionEmitter::Update: ftol(birthrate) particles at once when a
    /// detonate key has fired, at most once per two frames.
    pub fn explosion(&mut self, at: &Placement<'_>, dt: f32, rand: &mut MsvcRand) {
        let count = x87::ftol(x87::w(self.v(key::BIRTHRATE)));
        self.check_life(dt);
        self.age_and_turn(dt);
        self.move_func(at, dt, rand);
        if count != 0 && self.detonate && self.detonated < 1.0 {
            // blast_radius: AddPointSourceWind(the emitter's position, blast_radius,
            // blast_length, 1) on the scene's WindManager (the scene adds it after the step).
            let node = self.values.1;
            if node.blast_radius != 0.0 {
                self.blasts.push(crate::wind::PointSource { pos: self.pos.to_array(), radius: node.blast_radius, life: node.blast_length, strength: 1.0 });
            }
            // A particle from the pool is initialized with 1 here, a new one
            // with the Gob's scale.
            for _ in 0..count.max(0) {
                self.spawn(at, dt, rand, true, 1.0);
            }
        }
        self.detonated = if self.detonate { 1.0 } else { 0.0 };
        self.detonate = false;
    }

    /// One birth: a pooled particle is initialized with `pooled_scale` (the Fountain's is the
    /// object's scale, the Explosion's 1); a new one also runs its constructor's
    /// initialize(dt, 1) first, then takes the object's scale. Then PartEmitter::chkRandom.
    fn spawn(&mut self, at: &Placement<'_>, dt: f32, rand: &mut MsvcRand, twice: bool, pooled_scale: f32) {
        let mut p = Particle::default();
        let mut scale = at.scale;
        if self.pool > 0 {
            self.pool -= 1;
            scale = pooled_scale;
        } else if twice {
            self.initialize(&mut p, dt, 1.0, rand);
        }
        self.initialize_virtual(&mut p, dt, scale, rand);
        self.particles.push(p);
        self.check_random(rand);
    }

    /// PartEmitter::chkParticleLife: particles at or past lifeExp go to the pool
    /// (when lifeExp >= 0); the rest age by dt. (A chunk emitter's particle also hides its chunk
    /// Gob, dispatch table with 0, which redemption does not draw.)
    pub fn check_life(&mut self, dt: f32) {
        let life = self.v(key::LIFE_EXP);
        let mut i = self.particles.len();
        while i > 0 {
            i -= 1;
            if life >= 0.0 && self.particles[i].age >= life {
                self.particles.remove(i);
                self.pool += 1;
                continue;
            }
            let p = &mut self.particles[i];
            p.age += dt;
            if p.age < 0.0 {
                p.age = 0.0;
                p.frame_clock = 0.0;
            }
        }
    }

    /// The update's per-particle pass, last to first: the motion blur tail follows the
    /// particle by min(dt, blurlength) / blurlength, and the particle turns by particleRot.
    fn age_and_turn(&mut self, dt: f32) {
        for i in (0..self.particles.len()).rev() {
            self.age_and_turn_from(i, dt);
        }
    }

    /// The turn is the x87's `particleRot × dt + rot` with one store (fld, fmul, fadd, fstp in
    /// FountainEmitter's, SingleEmitter's and ExplosionEmitter's Update alike).
    fn age_and_turn_from(&mut self, i: usize, dt: f32) {
        let blur = self.v(key::BLURLENGTH);
        let rot = self.v(key::PARTICLE_ROT);
        let motion_blur = self.def.render == Render::MotionBlur;
        let p = &mut self.particles[i];
        if motion_blur {
            let f = dt.min(blur) / blur;
            p.prev = p.prev * (1.0 - f) + p.pos * f;
        }
        p.rot = (x87::w(rot) * x87::w(dt) + x87::w(p.rot)) as f32;
        if p.rot > TWO_PI {
            p.rot -= TWO_PI;
        } else if p.rot < -TWO_PI {
            p.rot += TWO_PI;
        }
    }

    /// PartEmitter::chkRandom: with "random" set, the newest particle starts at a
    /// random frame of frameStart..frameEnd.
    fn check_random(&mut self, rand: &mut MsvcRand) {
        if !self.def.has(flag::RANDOM) {
            return;
        }
        let (start, end) = (self.v(key::FRAME_START), self.v(key::FRAME_END));
        let mut span = (end - start) as i32 + 1;
        if span < 0 {
            span = -span;
        }
        if span != 0
            && let Some(p) = self.particles.last_mut()
        {
            p.frame = ((rand.rand() % span) as f64 + start as f64) as i32;
        }
    }

    /// : the texture-grid frames step every 1/fps seconds, frameStart to
    /// frameEnd (or a random frame each step with the second "random" bit); particles with
    /// lifeExp < 0 restart their age at each step.
    fn step_frames(&mut self, rand: &mut MsvcRand) {
        let fps = self.v(key::FPS);
        let interval = if fps > 0.0 { 1.0 / fps } else { 0.0 };
        if interval == 0.0 {
            return;
        }
        let (start, end) = (self.v(key::FRAME_START), self.v(key::FRAME_END));
        let mut span = (end - start).round_ties_even() as i32;
        if span < 0 {
            span = -span;
        }
        span += 1;
        let random_frames = self.def.has(flag::RANDOM_FRAMES);
        let random = self.def.has(flag::RANDOM);
        let life = self.v(key::LIFE_EXP);
        let looping = self.def.looping;
        let fs = start.round_ties_even() as i32;
        let fe = end.round_ties_even() as i32;
        for p in &mut self.particles {
            let elapsed = p.age - if random { p.frame_clock } else { p.frame_mark };
            if elapsed < interval || start == end {
                continue;
            }
            if random_frames {
                p.frame = rand.rand() % span;
            } else if start <= end {
                let n = ((elapsed / interval) as f64).floor() as f32;
                let n = n.round_ties_even() as i32;
                p.frame += n;
                if random {
                    p.frame_mark += (n as f64 * interval as f64) as f32;
                    while p.frame > fe {
                        p.frame -= fe - fs + 1;
                    }
                } else {
                    if looping && p.frame > fe {
                        p.frame = fs;
                    }
                    p.frame = p.frame.min(fe);
                }
            } else {
                let n = -((elapsed / interval) as f64).floor() as f32;
                let n = n.round_ties_even() as i32;
                p.frame += n;
                if random {
                    p.frame_mark += (n as f64 * interval as f64) as f32;
                    while end > p.frame as f32 {
                        p.frame += fs - fe + 1;
                    }
                } else {
                    if looping && p.frame < fs {
                        p.frame = fe;
                    }
                    p.frame = p.frame.max(fs);
                }
            }
            if !random {
                p.frame_mark = (p.frame as f64 * interval as f64) as f32;
            }
            if life < 0.0 {
                p.frame_clock = 0.0;
                p.age = 0.0;
            } else {
                p.frame_clock = p.age;
            }
        }
    }
}

/// Quaternion::Quaternion(axis, angle):
/// the identity for a zero angle, a zero axis normalized to (1, 0, 0) as the game's normalize does.
pub fn axis_angle(axis: Vec3, angle: f32) -> Quat {
    let [w, x, y, z] = crate::aur_math::quaternion(axis.to_array(), angle);
    Quat::from_xyzw(x, y, z, w)
}

/// A particle vertex as the engine fills its arrays (24 bytes: position, RGBA8, uv).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ParticleVertex {
    pub position: [f32; 3],
    pub colour: [u8; 4],
    pub uv: [f32; 2],
}

/// One particle draw pass: its quads and whether the pass uses the engine's additive blend
/// (SRC_ALPHA, ONE). The billboard draw uses five such passes when frame blending is on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParticlePass {
    pub vertices: Vec<ParticleVertex>,
    pub additive: bool,
}

/// The camera as the particle draw reads it: its position and its Gob orientation (
/// local -Z forward, +Y up).
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub position: Vec3,
    pub quat: Quat,
}

impl View {
    pub fn new(position: Vec3, forward: Vec3) -> View {
        let forward = forward.normalize_or(Vec3::Y);
        let right = forward.cross(Vec3::Z).normalize_or(Vec3::X);
        let up = right.cross(forward);
        let quat = Quat::from_mat3(&glam::Mat3::from_cols(right, up, -forward)).normalize();
        View { position, quat }
    }
}

/// The particle's colour, alpha and half sizes for the billboard draw.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    colour: Vec3,
    alpha: f32,
    half: f32,
    half_y: f32,
}

/// The colour, alpha and sizes at life fraction `t` (start-mid-end by percentStart/Mid/End,
/// or start-end when percentStart is 255). `halve` is the billboard draw's halving; the
/// Motion_Blur and Linked draws leave the sizes whole in the before-start and after-end
/// cases (their quirk).
fn look_at(v: &Values, t: f32, halve_all: bool) -> Look {
    let lerp = |a: f32, b: f32, f: f32| (1.0 - f) * a + f * b;
    let lerp3 = |a: Vec3, b: Vec3, f: f32| a * (1.0 - f) + b * f;
    let (ss, sm, se) = (v.get(key::SIZE_START), v.get(key::SIZE_MID), v.get(key::SIZE_END));
    let (ys, ym, ye) = (v.get(key::SIZE_START_Y), v.get(key::SIZE_MID_Y), v.get(key::SIZE_END_Y));
    let (ps, pm, pe) = (v.get(key::PERCENT_START), v.get(key::PERCENT_MID), v.get(key::PERCENT_END));
    let whole = if halve_all { 0.5 } else { 1.0 };
    let (colour, alpha, half, half_y);
    if ps == 255.0 {
        colour = lerp3(v.colour(key::COLOR_START), v.colour(key::COLOR_END), t);
        alpha = lerp(v.get(key::ALPHA_START), v.get(key::ALPHA_END), t);
        half = lerp(ss, se, t) * 0.5;
        half_y = if ys != 0.0 || ye != 0.0 { lerp(ys, ye, t) * 0.5 } else { half };
    } else if t < pe {
        if t < pm {
            if t < ps {
                colour = v.colour(key::COLOR_START);
                alpha = v.get(key::ALPHA_START);
                half = ss * whole;
                half_y = if ys != 0.0 { ys * whole } else { half };
            } else {
                let f = (t - ps) / (pm - ps);
                colour = lerp3(v.colour(key::COLOR_START), v.colour(key::COLOR_MID), f);
                alpha = lerp(v.get(key::ALPHA_START), v.get(key::ALPHA_MID), f);
                half = lerp(ss, sm, f) * 0.5;
                half_y = if ys != 0.0 || ym != 0.0 { lerp(ys, ym, f) * 0.5 } else { half };
            }
        } else {
            let f = (t - pm) / (pe - pm);
            colour = lerp3(v.colour(key::COLOR_MID), v.colour(key::COLOR_END), f);
            alpha = lerp(v.get(key::ALPHA_MID), v.get(key::ALPHA_END), f);
            half = lerp(sm, se, f) * 0.5;
            half_y = if ym != 0.0 || ye != 0.0 { lerp(ym, ye, f) * 0.5 } else { half };
        }
    } else {
        colour = v.colour(key::COLOR_END);
        alpha = v.get(key::ALPHA_END);
        half = se * whole;
        half_y = if ye != 0.0 { ye * whole } else { half };
    }
    Look { colour: colour.clamp(Vec3::ZERO, Vec3::ONE), alpha: alpha.clamp(0.0, 1.0), half, half_y }
}

/// The start values, for particles that live forever (lifeExp < 0).
fn look_forever(v: &Values) -> Look {
    let half = v.get(key::SIZE_START) * 0.5;
    let any_y = v.get(key::SIZE_START_Y) != 0.0 || v.get(key::SIZE_MID_Y) != 0.0 || v.get(key::SIZE_END_Y) != 0.0;
    Look {
        colour: v.colour(key::COLOR_START).clamp(Vec3::ZERO, Vec3::ONE),
        alpha: v.get(key::ALPHA_START).clamp(0.0, 1.0),
        half,
        half_y: if any_y { v.get(key::SIZE_START_Y) * 0.5 } else { half },
    }
}

/// Packs a colour as the draws do: each channel rounded (frndint) times 255.
fn pack(colour: Vec3, alpha: f32) -> [u8; 4] {
    let c = |v: f32| (v as f64 * 255.0).round_ties_even().clamp(0.0, 255.0) as u8;
    [c(colour.x), c(colour.y), c(colour.z), c(alpha)]
}

/// The texture-grid cell of a frame: column, and row from the top (row = ftol(frame * (1 /
/// xgrid)), column = frame - row * xgrid).
fn cell(frame: i32, grid: (u32, u32)) -> (i32, i32) {
    let inv = 1.0f32 / grid.0 as f32;
    let row = (frame as f64 * inv as f64) as i32;
    (frame - row * grid.0 as i32, row)
}

/// : the next frame of a frame-blended particle's sequence, or -1 outside it.
fn frame_next(frame: i32, start: f32, end: f32) -> i32 {
    if start == end {
        return -1;
    }
    if start <= end {
        if (frame + 1) as f32 <= end {
            frame + 1
        } else {
            -1
        }
    } else if end < (frame - 1) as f32 {
        frame - 1
    } else {
        -1
    }
}

/// : the previous frame of a frame-blended particle's sequence, or -1 outside it.
fn frame_prev(frame: i32, start: f32, end: f32) -> i32 {
    if start == end {
        return -1;
    }
    if start <= end {
        if start < (frame - 1) as f32 {
            frame - 1
        } else {
            -1
        }
    } else if (frame + 1) as f32 <= start {
        frame + 1
    } else {
        -1
    }
}

impl Emitter {
    /// The engine's passes for this frame: one for Linked and Motion_Blur, and one or five for
    /// the billboard draw depending on the node's frame-blending flag.
    pub fn particle_passes(&self, view: &View, scale: f32) -> Vec<ParticlePass> {
        let mut passes = Vec::new();
        if let Some(l) = &self.lightning {
            for b in l.branches.iter().take(l.active) {
                let mut vertices = Vec::new();
                b.vertices(view, scale, &mut vertices);
                passes.push(ParticlePass { vertices, additive: false });
            }
        }
        if self.def.chunk.is_some() || self.particles.is_empty() {
            return passes;
        }
        match self.def.render {
            Render::MotionBlur => {
                let mut vertices = Vec::new();
                self.motion_blur_vertices(view, scale, &mut vertices);
                passes.push(ParticlePass { vertices, additive: false });
            }
            Render::Linked => {
                let mut vertices = Vec::new();
                self.linked_vertices(view, scale, &mut vertices);
                passes.push(ParticlePass { vertices, additive: false });
            }
            _ => passes.extend(self.billboard_passes(view, scale)),
        }
        passes
    }

    /// pass sequence. The default pass fills the engine's array; with
    /// m_bFrameBlending it is drawn at half alpha, then four additive passes blend the next
    /// previous and second next/previous texture frames.
    pub fn billboard_passes(&self, view: &View, scale: f32) -> Vec<ParticlePass> {
        let v = &self.values;
        let life = v.get(key::LIFE_EXP);
        let inv_life = if life <= 0.0 { 0.01 } else { 1.0 / life };
        let splat = self.def.has(flag::SPLAT);
        let (axis, basis) = match self.def.render {
            Render::BillboardToWorldZ => (Vec3::Z, Quat::IDENTITY),
            Render::BillboardToLocalZ => (self.quat * Vec3::Z, self.quat),
            _ => (view.quat * Vec3::Z, view.quat),
        };
        let world_up = if (view.quat * Vec3::Y).z < 0.0 { Vec3::NEG_Z } else { Vec3::Z };
        let (gx, gy) = (self.def.grid.0 as f32, self.def.grid.1 as f32);
        let (du, dv) = (1.0 / gx, 1.0 / gy);
        let interval = {
            let fps = v.get(key::FPS);
            if fps <= 0.0 { 0.0 } else { 1.0 / fps }
        };
        let blending = self.def.frame_blending;
        let count = if blending { 5 } else { 1 };
        let (fs, fe) = (v.get(key::FRAME_START), v.get(key::FRAME_END));
        let n = self.particles.len();
        let mut passes: Vec<ParticlePass> = (0..count)
            .map(|i| ParticlePass { vertices: vec![ParticleVertex::default(); n * 4], additive: blending && i > 0 })
            .collect();

        for (i, p) in self.particles.iter().enumerate() {
            let mut look = if life < 0.0 { look_forever(v) } else { look_at(v, p.age * inv_life, true) };
            if splat {
                (look.half, look.half_y) = if !p.stuck {
                    let s = v.get(key::SIZE_START);
                    (s, if v.get(key::SIZE_START_Y) != 0.0 { v.get(key::SIZE_START_Y) } else { s })
                } else {
                    let s = v.get(key::SIZE_END);
                    (s, if v.get(key::SIZE_END_Y) != 0.0 { v.get(key::SIZE_END_Y) } else { s })
                };
            }
            let quad = if !p.stuck { axis_angle(axis, p.rot) * basis } else { axis_angle(p.dir, p.rot) * p.q };
            if scale != 1.0 {
                look.half *= scale;
                look.half_y *= scale;
            }
            let (right, up) = if self.def.render == Render::AlignedToParticleDir {
                (p.q * Vec3::X, p.q * Vec3::Z)
            } else {
                let right = quad * Vec3::X;
                let up = match self.def.render {
                    Render::AlignedToWorldZ => world_up,
                    _ if splat => p.dir.cross(right),
                    _ => axis.cross(right),
                };
                (right, up)
            };
            let (r, u) = (right * look.half, up * look.half_y);
            let corners = [
                (p.pos - r) - u,
                (r + p.pos) - u,
                u + r + p.pos,
                u + (p.pos - r),
            ];
            let elapsed = if interval <= 0.0 { 0.0 } else { (p.age - p.frame_clock) / interval };
            let mut next_frame = 0;
            let mut prev_frame = 0;
            let slot = (n - 1 - i) * 4;

            for pass in 0..count {
                let (frame, alpha) = match pass {
                    0 => (p.frame, if blending { 0.5 } else { 1.0 }),
                    1 => {
                        next_frame = frame_next(p.frame, fs, fe);
                        (next_frame, if next_frame < 0 { 0.0 } else { elapsed * 0.5 })
                    }
                    2 => {
                        prev_frame = frame_prev(p.frame, fs, fe);
                        (prev_frame, if prev_frame < 0 { 0.0 } else { 1.0 - elapsed * 0.5 })
                    }
                    3 => {
                        next_frame = frame_next(next_frame, fs, fe);
                        (next_frame, if next_frame < 0 { 0.0 } else { elapsed * 0.25 })
                    }
                    _ => {
                        prev_frame = frame_prev(prev_frame, fs, fe);
                        (prev_frame, if prev_frame < 0 { 0.0 } else { (1.0 - elapsed) * 0.25 })
                    }
                };
                let (col, row) = if frame < 0 { (0, 0) } else { cell(frame, self.def.grid) };
                let (u0, u1) = (col as f32 * du, (col + 1) as f32 * du);
                let (v_bottom, v_top) = (1.0 - (row + 1) as f32 * dv, 1.0 - row as f32 * dv);
                let uvs = [[u0, v_bottom], [u1, v_bottom], [u1, v_top], [u0, v_top]];
                let colour = pack(look.colour, look.alpha * alpha);
                for (k, (position, uv)) in corners.into_iter().zip(uvs).enumerate() {
                    passes[pass].vertices[slot + k] = ParticleVertex {
                        position: position.to_array(),
                        colour,
                        uv,
                    };
                }
            }
        }
        passes
    }

    /// The emitter's quads for this frame, four vertices per particle, in the order the
    /// engine fills its array ( writes particle i to slot n - 1 - i, so the
    /// newest is drawn first).
    pub fn vertices(&self, view: &View, scale: f32, out: &mut Vec<ParticleVertex>) {
        if let Some(l) = &self.lightning {
            for b in l.branches.iter().take(l.active) {
                b.vertices(view, scale, out);
            }
        }
        if self.def.chunk.is_some() || self.particles.is_empty() {
            return;
        }
        match self.def.render {
            Render::MotionBlur => self.motion_blur_vertices(view, scale, out),
            Render::Linked => self.linked_vertices(view, scale, out),
            _ => self.billboard_vertices(view, scale, out),
        }
    }

    /// : the quads the draw sends to the GPU. With frame blending off this is the
    /// one default pass; with it on, [`Self::billboard_passes`] holds all five passes and their
    /// blend modes.
    fn billboard_vertices(&self, view: &View, scale: f32, out: &mut Vec<ParticleVertex>) {
        out.extend(self.billboard_passes(view, scale).into_iter().flat_map(|p| p.vertices));
    }

    /// : a quad stretched from the particle back to its trailing position
    /// across the screen, the tail faded by twice the size over the length.
    fn motion_blur_vertices(&self, view: &View, scale: f32, out: &mut Vec<ParticleVertex>) {
        let v = &self.values;
        let life = v.get(key::LIFE_EXP);
        let inv_life = if life <= 0.0 { 0.01 } else { 1.0 / life };
        let (cam_right, cam_up) = (view.quat * Vec3::X, view.quat * Vec3::Y);
        let (gx, gy) = (self.def.grid.0 as f32, self.def.grid.1 as f32);
        let (du, dv) = (1.0 / gx, 1.0 / gy);
        let base = out.len();
        out.resize(base + self.particles.len() * 4, ParticleVertex::default());
        for (i, p) in self.particles.iter().enumerate() {
            let mut look = if life < 0.0 { look_forever(v) } else { look_at(v, p.age * inv_life, false) };
            let d = p.pos - p.prev;
            let (mut a, mut b) = (d.dot(cam_right), d.dot(cam_up));
            let mut length = (a * a + b * b).sqrt();
            let (across, along) = if length == 1.0 || length <= 1e-5 {
                if length == 0.0 {
                    length = 1.0;
                }
                (cam_right, cam_up)
            } else {
                a /= length;
                b /= length;
                (cam_right * b - cam_up * a, cam_up * b + cam_right * a)
            };
            let fade = (look.half / length + look.half / length).min(1.0);
            if scale != 1.0 {
                look.half *= scale;
                look.half_y *= scale;
            }
            let across = across * (look.half + look.half);
            let along = along * (look.half_y * 0.5);
            let head = pack(look.colour, look.alpha);
            let tail = pack(look.colour, look.alpha * fade);
            let (col, row) = cell(p.frame, self.def.grid);
            let (u0, u1) = (col as f32 * du, (col + 1) as f32 * du);
            let (v_top, v_bottom) = (1.0 - row as f32 * dv, 1.0 - (row + 1) as f32 * dv);
            let slot = base + i * 4;
            let corners = [
                ((p.pos + across) + along, head, [u1, v_top]),
                (along + (p.pos - across), head, [u0, v_top]),
                ((p.prev - across) - along, tail, [u0, v_bottom]),
                ((across + p.prev) - along, tail, [u1, v_bottom]),
            ];
            for (k, (position, colour, uv)) in corners.into_iter().enumerate() {
                out[slot + k] = ParticleVertex { position: position.to_array(), colour, uv };
            }
        }
    }

    /// : a ribbon through the particles in order, one quad per pair, each quad
    /// starting where the last ended.
    fn linked_vertices(&self, view: &View, scale: f32, out: &mut Vec<ParticleVertex>) {
        let v = &self.values;
        let n = self.particles.len();
        if n < 2 {
            return;
        }
        let points: Vec<Vec3> = self.particles.iter().map(|p| p.pos).collect();
        let life = v.get(key::LIFE_EXP);
        let by_index = self.def.update == Update::Lightning;
        let inv = if by_index {
            1.0 / n as f32
        } else if life <= 0.0 {
            0.01
        } else {
            1.0 / life
        };
        let (cam_right, cam_up) = (view.quat * Vec3::X, view.quat * Vec3::Y);
        let (gx, gy) = (self.def.grid.0 as f32, self.def.grid.1 as f32);
        let (du, dv) = (1.0 / gx, 1.0 / gy);
        let base = out.len();
        out.resize(base + (n - 1) * 4, ParticleVertex::default());
        for i in 0..n - 1 {
            let p = &self.particles[i];
            let t = if by_index { i as f32 } else { p.age } * inv;
            let mut look = if life < 0.0 { look_forever(v) } else { look_at(v, t, false) };
            if scale != 1.0 {
                look.half *= scale;
                look.half_y *= scale;
            }
            let d = points[i + 1] - points[i];
            let (mut a, mut b) = (d.dot(cam_right), d.dot(cam_up));
            let length = (a * a + b * b).sqrt();
            let (across, along) = if length <= 1e-5 {
                (cam_right, cam_up)
            } else {
                a /= length;
                b /= length;
                (cam_right * b - cam_up * a, cam_up * b + cam_right * a)
            };
            let across = across * (look.half + look.half);
            let along = along * (look.half_y * 0.5);
            let colour = pack(look.colour, look.alpha);
            let (col, row) = cell(p.frame, self.def.grid);
            let (u0, u1) = (col as f32 * du, (col + 1) as f32 * du);
            let (v_top, v_bottom) = (1.0 - row as f32 * dv, 1.0 - (row + 1) as f32 * dv);
            let slot = base + i * 4;
            let start_left = if i == 0 { (across + points[i]) - along } else { Vec3::from(out[slot - 3].position) };
            let start_right = if i == 0 { (points[i] - across) - along } else { Vec3::from(out[slot - 2].position) };
            let corners = [
                (start_left, [u1, v_bottom]),
                (along + across + points[i + 1], [u1, v_top]),
                (along + (points[i + 1] - across), [u0, v_top]),
                (start_right, [u0, v_bottom]),
            ];
            for (k, (position, uv)) in corners.into_iter().enumerate() {
                out[slot + k] = ParticleVertex { position: position.to_array(), colour, uv };
            }
        }
    }
}

/// What reads of an emitter (the qsort elements are emitter pointers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SortKey {
    /// : the object (equal ids are the same Gob).
    pub gob: Option<usize>,
    /// The object's position, or the emitter's own (+8) without one.
    pub at: [f32; 3],
    /// is 2 (Lighten).
    pub lighten: bool,
    /// The node's render order.
    pub render_order: i16,
    /// The emitter's address, the last tie-break (redemption gives its creation index).
    pub address: usize,
}

impl SortKey {
    pub fn of(e: &Emitter, gob: Option<(usize, Vec3)>, address: usize) -> SortKey {
        SortKey {
            gob: gob.map(|g| g.0),
            at: gob.map_or(e.pos, |g| g.1).to_array(),
            lighten: e.def.blend == ParticleBlend::Lighten,
            render_order: e.def.render_order,
            address,
        }
    }
}

/// the emitter sort's comparison: the emitters of
/// one object by render order (`a − b`); otherwise a Lighten one after the rest; then the
/// farther from the camera (`*(Camera **)` ) first, by vector_magnitude, unless the
/// two distances are within 0.01 (their difference stored as a float): then the higher address
/// first.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn sort_compare(a: &SortKey, b: &SortKey, camera: [f32; 3]) -> i32 {
    use x87::{magnitude, sub, w};
    if let (Some(ga), Some(gb)) = (a.gob, b.gob)
        && ga == gb
    {
        return a.render_order as i32 - b.render_order as i32;
    }
    if a.lighten && !b.lighten {
        return 1;
    }
    if b.lighten && !a.lighten {
        return -1;
    }
    let da = magnitude(sub(camera, a.at));
    let db = magnitude(sub(camera, b.at));
    let apart = if (w(db) - w(da)) < (w(da) - w(db)) { w(da) - w(db) } else { w(db) - w(da) } as f32;
    if !(apart < 0.01) {
        if !(db < da) { 1 } else { -1 }
    } else if b.address < a.address {
        -1
    } else {
        1
    }
}

/// The C runtime's qsort as the engine links it: median of
/// three, partitions to the CUTOFF of 8, then _shortsort; the
/// emitter sort's comparison is not a total order, so the order is the algorithm's.
pub fn msvc_qsort<T>(v: &mut [T], mut cmp: impl FnMut(&T, &T) -> i32) {
    let num = v.len();
    if num < 2 {
        return;
    }
    let shortsort = |v: &mut [T], lo: usize, mut hi: usize, cmp: &mut dyn FnMut(&T, &T) -> i32| {
        while hi > lo {
            let mut max = lo;
            let mut p = lo + 1;
            while p <= hi {
                if cmp(&v[p], &v[max]) > 0 {
                    max = p;
                }
                p += 1;
            }
            v.swap(max, hi);
            hi -= 1;
        }
    };
    let (mut lostk, mut histk): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    let (mut lo, mut hi) = (0usize, num - 1);
    loop {
        let size = hi - lo + 1;
        if size <= 8 {
            shortsort(v, lo, hi, &mut cmp);
        } else {
            let mut mid = lo + size / 2;
            if cmp(&v[lo], &v[mid]) > 0 {
                v.swap(lo, mid);
            }
            if cmp(&v[lo], &v[hi]) > 0 {
                v.swap(lo, hi);
            }
            if cmp(&v[mid], &v[hi]) > 0 {
                v.swap(mid, hi);
            }
            // Indices one past `hi` stand for the pointer arithmetic's ends.
            let (mut loguy, mut higuy) = (lo as isize, hi as isize);
            let (lo_i, hi_i) = (lo as isize, hi as isize);
            loop {
                if (mid as isize) > loguy {
                    loop {
                        loguy += 1;
                        if !(loguy < mid as isize && cmp(&v[loguy as usize], &v[mid]) <= 0) {
                            break;
                        }
                    }
                }
                if (mid as isize) <= loguy {
                    loop {
                        loguy += 1;
                        if !(loguy <= hi_i && cmp(&v[loguy as usize], &v[mid]) <= 0) {
                            break;
                        }
                    }
                }
                loop {
                    higuy -= 1;
                    if !(higuy > mid as isize && cmp(&v[higuy as usize], &v[mid]) > 0) {
                        break;
                    }
                }
                if higuy < loguy {
                    break;
                }
                v.swap(loguy as usize, higuy as usize);
                if mid as isize == higuy {
                    mid = loguy as usize;
                }
            }
            higuy += 1;
            if (mid as isize) < higuy {
                loop {
                    higuy -= 1;
                    if !(higuy > mid as isize && cmp(&v[higuy as usize], &v[mid]) == 0) {
                        break;
                    }
                }
            }
            if (mid as isize) >= higuy {
                loop {
                    higuy -= 1;
                    if !(higuy > lo_i && cmp(&v[higuy as usize], &v[mid]) == 0) {
                        break;
                    }
                }
            }
            if higuy - lo_i >= hi_i - loguy {
                if lo_i < higuy {
                    lostk.push(lo);
                    histk.push(higuy as usize);
                }
                if loguy < hi_i {
                    lo = loguy as usize;
                    continue;
                }
            } else {
                if loguy < hi_i {
                    lostk.push(loguy as usize);
                    histk.push(hi);
                }
                if lo_i < higuy {
                    hi = higuy as usize;
                    continue;
                }
            }
        }
        match (lostk.pop(), histk.pop()) {
            (Some(l), Some(h)) => {
                lo = l;
                hi = h;
            }
            _ => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(update: Update, render: Render) -> EmitterDef {
        EmitterDef {
            update,
            render,
            blend: ParticleBlend::Normal,
            spawn_type: 0,
            flags: 0,
            grid: (2, 2),
            texture: String::new(),
            chunk: None,
            two_sided: false,
            looping: false,
            render_order: 0,
            branch_count: 0,
            smoothing: false,
            frame_blending: false,
        }
    }

    fn fountain(values: &[(u32, f32)]) -> Emitter {
        let mut v = Values::default();
        for &(k, x) in values {
            v.set(k, &[x]);
        }
        Emitter::new(def(Update::Fountain, Render::Normal), v)
    }

    fn still() -> Placement<'static> {
        Placement { world: Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)), gob: None, scale: 1.0, target: None, local: Quat::IDENTITY, wind: None, fade: None }
    }

    #[test]
    fn a_fading_object_holds_its_emitters_still() {
        assert!(frozen(true, Some(0.999_999_94)));
        assert!(frozen(true, Some(-0.0)));
        assert!(!frozen(true, Some(1.0)));
        assert!(!frozen(true, Some(f32::NAN)));
        assert!(!frozen(true, None));
        assert!(!frozen(false, Some(0.5)));
    }

    #[test]
    fn births_follow_the_rate() {
        // 10 per second with no randomness: one particle every 0.1 s (the first one waits
        // for the accumulated time to reach the interval).
        let mut e = fountain(&[(key::BIRTHRATE, 10.0), (key::LIFE_EXP, 1.0)]);
        let mut rand = MsvcRand::seed(1);
        for _ in 0..30 {
            e.step(&still(), 1.0 / 30.0, &mut rand);
        }
        // 1 s at 30 fps: births at each third frame.
        assert!((9..=11).contains(&e.particles.len()), "{}", e.particles.len());
        assert!(e.particles.iter().all(|p| p.pos == Vec3::new(1.0, 2.0, 3.0)));
    }

    #[test]
    fn particles_die_at_their_life() {
        let mut e = fountain(&[(key::BIRTHRATE, 30.0), (key::LIFE_EXP, 0.5)]);
        let mut rand = MsvcRand::seed(1);
        for _ in 0..120 {
            e.step(&still(), 1.0 / 30.0, &mut rand);
        }
        assert!(e.particles.iter().all(|p| p.age <= 0.5 + 1e-4));
        // 30 a second living half a second.
        assert!((13..=17).contains(&e.particles.len()), "{}", e.particles.len());
    }

    #[test]
    fn velocity_and_gravity() {
        let mut e = fountain(&[(key::BIRTHRATE, 1.0), (key::LIFE_EXP, 5.0), (key::VELOCITY, 2.0), (key::MASS, 1.0)]);
        let mut rand = MsvcRand::seed(1);
        e.step(&still(), 1.0, &mut rand);
        assert_eq!(e.particles.len(), 1);
        let p0 = e.particles[0].pos;
        e.step(&still(), 0.1, &mut rand);
        let p = &e.particles[0];
        // Up the emitter's z by 2 * 0.1, then falling.
        assert!((p.pos.z - p0.z - 0.2).abs() < 1e-5, "{:?}", p.pos);
        assert!((p.vel.z - (2.0 - 0.981)).abs() < 1e-4, "{:?}", p.vel);
    }

    #[test]
    fn random_position_spans_the_rectangle() {
        // xsize 100 cm: offsets within +-0.5 m along x.
        let mut e = fountain(&[(key::BIRTHRATE, 200.0), (key::LIFE_EXP, 5.0), (key::XSIZE, 100.0)]);
        let mut rand = MsvcRand::seed(7);
        for _ in 0..10 {
            e.step(&still(), 0.1, &mut rand);
        }
        let xs: Vec<f32> = e.particles.iter().map(|p| p.pos.x - 1.0).collect();
        assert!(xs.len() > 100);
        assert!(xs.iter().all(|x| x.abs() < 0.5));
        assert!(xs.iter().any(|x| *x > 0.2) && xs.iter().any(|x| *x < -0.2));
        assert!(e.particles.iter().all(|p| p.pos.y == 2.0));
    }

    #[test]
    fn spread_tilts_within_half_the_angle() {
        let mut e = fountain(&[(key::BIRTHRATE, 200.0), (key::LIFE_EXP, 5.0), (key::SPREAD, 1.0), (key::VELOCITY, 1.0)]);
        let mut rand = MsvcRand::seed(3);
        for _ in 0..5 {
            e.step(&still(), 0.1, &mut rand);
        }
        for p in &e.particles {
            let tilt = p.dir.angle_between(Vec3::Z);
            assert!(tilt <= 0.5 + 1e-3, "{tilt}");
        }
        assert!(e.particles.iter().any(|p| p.dir.angle_between(Vec3::Z) > 0.3));
    }

    #[test]
    fn looks_go_start_mid_end() {
        let mut v = Values::default();
        v.set(key::PERCENT_START, &[0.0]);
        v.set(key::PERCENT_MID, &[0.5]);
        v.set(key::PERCENT_END, &[1.0]);
        v.set(key::ALPHA_START, &[0.0]);
        v.set(key::ALPHA_MID, &[1.0]);
        v.set(key::ALPHA_END, &[0.0]);
        v.set(key::SIZE_START, &[2.0]);
        v.set(key::SIZE_MID, &[4.0]);
        v.set(key::SIZE_END, &[6.0]);
        v.set(key::COLOR_MID, &[1.0, 0.5, 0.25]);
        let l = look_at(&v, 0.25, true);
        assert_eq!(l.alpha, 0.5);
        assert_eq!(l.half, 1.5);
        assert_eq!(l.colour, Vec3::new(0.5, 0.25, 0.125));
        let l = look_at(&v, 1.0, true);
        assert_eq!((l.alpha, l.half), (0.0, 3.0));
        // Without percent keys: start to end.
        let mut v = Values::default();
        v.set(key::SIZE_START, &[2.0]);
        v.set(key::SIZE_END, &[4.0]);
        assert_eq!(look_at(&v, 0.5, true).half, 1.5);
    }

    #[test]
    fn grid_cells() {
        assert_eq!(cell(0, (2, 2)), (0, 0));
        assert_eq!(cell(3, (2, 2)), (1, 1));
        assert_eq!(cell(6, (3, 3)), (0, 2));
        assert_eq!(cell(0, (1, 1)), (0, 0));
    }

    #[test]
    fn billboards_face_the_camera() {
        let mut e = fountain(&[(key::BIRTHRATE, 1.0), (key::LIFE_EXP, 5.0), (key::SIZE_START, 2.0), (key::SIZE_END, 2.0), (key::ALPHA_START, 1.0), (key::ALPHA_END, 1.0)]);
        let mut rand = MsvcRand::seed(1);
        e.step(&still(), 1.0, &mut rand);
        let view = View::new(Vec3::new(1.0, -8.0, 3.0), Vec3::Y);
        let mut out = Vec::new();
        e.vertices(&view, 1.0, &mut out);
        assert_eq!(out.len(), 4);
        // Counterclockwise as seen from the camera (looking along +Y: right is +X, up +Z).
        let p: Vec<Vec3> = out.iter().map(|v| Vec3::from(v.position)).collect();
        assert!((p[0] - Vec3::new(0.0, 2.0, 2.0)).length() < 1e-5, "{p:?}");
        assert!((p[2] - Vec3::new(2.0, 2.0, 4.0)).length() < 1e-5, "{p:?}");
        let normal = (p[1] - p[0]).cross(p[2] - p[0]);
        assert!(normal.dot(view.position - p[0]) > 0.0);
        assert_eq!(out[0].colour[3], 255);
    }

    #[test]
    fn explosion_fires_on_detonate() {
        let mut v = Values::default();
        v.set(key::BIRTHRATE, &[12.0]);
        v.set(key::LIFE_EXP, &[1.0]);
        let mut e = Emitter::new(def(Update::Explosion, Render::Normal), v);
        let mut rand = MsvcRand::seed(1);
        e.step(&still(), 0.05, &mut rand);
        assert!(e.particles.is_empty());
        e.detonate = true;
        e.step(&still(), 0.05, &mut rand);
        assert_eq!(e.particles.len(), 12);
        e.step(&still(), 0.05, &mut rand);
        assert_eq!(e.particles.len(), 12);
    }

    #[test]
    fn single_turns_and_keeps_as_expected() {
        let mut v = Values::default();
        v.set(key::BIRTHRATE, &[f32::NAN]);
        v.set(key::LIFE_EXP, &[f32::NAN]);
        v.set(key::PARTICLE_ROT, &[6.244_579_3]);
        let mut e = Emitter::new(def(Update::Single, Render::Normal), v);
        e.particles.push(Particle { rot: 0.553_835_87, age: -0.5, ..Particle::default() });
        let mut rand = MsvcRand::seed(1);
        e.single(&still(), 0.114_528_26, &mut rand);
        assert_eq!(e.particles.len(), 1);
        assert_eq!(e.particles[0].age, 0.114_528_26);
        // f32 arithmetic gives 0x3fa2_6f24.
        assert_eq!(e.particles[0].rot.to_bits(), 0x3fa2_6f23);
    }

    #[test]
    fn an_explosion_reinitializes_a_pooled_particle_with_scale_1() {
        let mut v = Values::default();
        v.set(key::BIRTHRATE, &[1.0]);
        v.set(key::LIFE_EXP, &[1.0]);
        v.set(key::XSIZE, &[2.5]);
        v.set(key::YSIZE, &[1.5]);
        let mut e = Emitter::new(def(Update::Explosion, Render::Normal), v);
        e.pool = 1;
        e.detonate = true;
        let reference = e.clone();
        let at = Placement { scale: 2.0, ..still() };
        e.explosion(&at, 0.05, &mut MsvcRand::seed(7));
        let mut one = Particle::default();
        reference.initialize_virtual(&mut one, 0.05, 1.0, &mut MsvcRand::seed(7));
        let mut two = Particle::default();
        reference.initialize_virtual(&mut two, 0.05, 2.0, &mut MsvcRand::seed(7));
        assert_ne!(one, two);
        assert_eq!((e.pool, e.particles), (0, vec![one]));
    }

    #[test]
    fn single_keeps_one_particle() {
        let mut v = Values::default();
        v.set(key::BIRTHRATE, &[1.0]);
        v.set(key::LIFE_EXP, &[-1.0]);
        let mut e = Emitter::new(def(Update::Single, Render::Normal), v);
        let mut rand = MsvcRand::seed(1);
        for _ in 0..10 {
            e.step(&still(), 0.1, &mut rand);
        }
        assert_eq!(e.particles.len(), 1);
    }

    /// A floor at z = 0, facing up, and no wind.
    struct Floor;

    impl MoveScene for Floor {
        fn wind(&self, _at: [f32; 3], _dt: f32) -> [f32; 3] {
            [0.0; 3]
        }

        fn trace(&self, from: [f32; 3], to: [f32; 3], _chunk: Option<usize>) -> Option<([f32; 3], [f32; 3])> {
            (from[2] >= 0.0 && to[2] < 0.0).then(|| {
                let t = from[2] / (from[2] - to[2]);
                ([from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t, 0.0], [0.0, 0.0, 1.0])
            })
        }

        fn camera(&self) -> [f32; 3] {
            [0.0, -10.0, 1.6]
        }
    }

    fn bouncing(bounce_co: f32) -> Emitter {
        let mut v = Values::default();
        v.set(key::BOUNCE_CO, &[bounce_co]);
        let mut d = def(Update::Fountain, Render::Normal);
        d.flags = flag::BOUNCE;
        let mut e = Emitter::new(d, v);
        e.particles.push(Particle { pos: Vec3::new(0.0, 0.0, 0.1), vel: Vec3::new(1.0, 0.0, -4.0), q: Quat::IDENTITY, ..Particle::default() });
        e
    }

    /// bounce: the hit point, the velocity
    /// `0.75 (v − 2 (n · v) n)` with its z part times bounce_co times `0.033 / dt` held to
    /// 0.5.. 1; a bounce_co of 0 stops the particle: stuck, standalone 0.02 off the surface.
    #[test]
    fn particles_bounce_off_the_floor() {
        let floor = Floor;
        let at = Placement { wind: Some(&floor), ..still() };
        let mut e = bouncing(0.5);
        e.move_free(&at, 0.05);
        let p = &e.particles[0];
        assert_eq!(p.pos, Vec3::new(0.025, 0.0, 0.0));
        let k = (0.033f32 as f64 / 0.05f32 as f64) as f32;
        assert_eq!(p.vel, Vec3::new(0.75, 0.0, ((3.0f64 * 0.5) * k as f64) as f32));
        assert!(!p.stuck);
        let mut e = bouncing(0.0);
        e.move_free(&at, 0.05);
        let p = &e.particles[0];
        assert!(p.stuck);
        assert_eq!(p.vel, Vec3::ZERO);
        assert_eq!(p.pos, Vec3::new(0.025, 0.0, 0.02));
        assert_eq!(p.dir, Vec3::Z);
        // A stuck particle no longer moves.
        e.move_free(&at, 0.05);
        assert_eq!(e.particles[0].pos, Vec3::new(0.025, 0.0, 0.02));
    }

    /// : a particle already within threshold of the target
    /// ends the frame's move (its age set to lifeExp); the particles after it stay put.
    #[test]
    fn the_p2p_move_ends_at_the_target() {
        let mut v = Values::default();
        v.set(key::THRESHOLD, &[0.5]);
        v.set(key::LIFE_EXP, &[2.0]);
        v.set(key::GRAV, &[4.0]);
        v.set(key::DRAG, &[1.0]);
        let mut d = def(Update::Fountain, Render::Normal);
        d.flags = flag::P2P;
        let mut e = Emitter::new(d, v);
        let target = (Vec3::new(5.0, 0.0, 0.0), Quat::IDENTITY);
        e.particles.push(Particle { pos: Vec3::new(1.0, 0.0, 0.0), ..Particle::default() });
        e.particles.push(Particle { pos: Vec3::new(4.8, 0.0, 0.0), ..Particle::default() });
        e.particles.push(Particle { pos: Vec3::new(2.0, 0.0, 0.0), ..Particle::default() });
        let at = Placement { target: Some(target), ..still() };
        let mut rand = MsvcRand::seed(1);
        e.move_p2p(&at, target, 0.1, &mut rand);
        // The first is pulled along +x by grav × dt (velocity) and dt² (position).
        assert!(e.particles[0].pos.x > 1.0 && e.particles[0].vel.x > 0.0);
        assert!((e.particles[0].dir - Vec3::X).length() < 1e-6);
        assert_eq!(e.particles[1].age, 2.0);
        assert_eq!(e.particles[1].pos, Vec3::new(4.8, 0.0, 0.0));
        assert_eq!(e.particles[2].pos, Vec3::new(2.0, 0.0, 0.0));
    }

    /// at the end of a life (t = 1, pow(1, combinetime) = 1): the particle is on
    /// the Bézier's end, the target.
    #[test]
    fn a_bezier_particle_ends_on_its_target() {
        let mut v = Values::default();
        v.set(key::LIFE_EXP, &[1.0]);
        v.set(key::COMBINE_TIME, &[1.0]);
        v.set(key::P2P_BEZIER2, &[2.0]);
        v.set(key::P2P_BEZIER3, &[2.0]);
        let mut d = def(Update::Fountain, Render::Normal);
        d.flags = flag::P2P | flag::P2P_SEL;
        let mut e = Emitter::new(d, v);
        e.particles.push(Particle { pos: Vec3::new(1.0, 1.0, 1.0), vel: Vec3::new(3.0, 0.0, 0.0), age: 1.0, ..Particle::default() });
        let target = (Vec3::new(4.0, -2.0, 1.5), Quat::IDENTITY);
        let at = Placement { target: Some(target), ..still() };
        let mut rand = MsvcRand::seed(1);
        e.move_bezier(&at, target, 0.05, &mut rand);
        assert_eq!(e.particles[0].pos, target.0);
    }

    /// last rule: within 0.01 of each other, the higher address first; and the
    /// CRT's qsort orders a total order as any sort does.
    #[test]
    fn the_sort_breaks_ties_by_address() {
        let key = |address: usize| SortKey { gob: None, at: [1.0, 2.0, 3.0], lighten: false, render_order: 0, address };
        assert_eq!(sort_compare(&key(1), &key(2), [0.0; 3]), 1);
        assert_eq!(sort_compare(&key(2), &key(1), [0.0; 3]), -1);
        let far = SortKey { at: [9.0, 2.0, 3.0], ..key(1) };
        assert_eq!(sort_compare(&far, &key(2), [0.0; 3]), -1, "farther first");
        let lighten = SortKey { lighten: true, ..far };
        assert_eq!(sort_compare(&lighten, &key(2), [0.0; 3]), 1, "Lighten after the rest");
        let mut v: Vec<i32> = (0..100).map(|i| (i * 37) % 101).collect();
        msvc_qsort(&mut v, |a, b| a - b);
        assert!(v.windows(2).all(|w| w[0] <= w[1]));
    }

    /// PartEmitter::CalculateRadius: `(velocity + randvel + |wind|) × life + |mass × -9.81| / 2 ×
    /// life²`, plus the sizes' half-diagonal and the rectangle's, times 1.15.
    #[test]
    fn the_radius_covers_a_particle_s_reach() {
        let mut v = Values::default();
        v.set(key::VELOCITY, &[2.0]);
        v.set(key::LIFE_EXP, &[1.0]);
        let mut e = Emitter::new(def(Update::Fountain, Render::Normal), v);
        e.calculate_radius(false, [0.0; 3], None, None, &[]);
        assert_eq!(e.radius, (2.0f64 * 1.15f32 as f64) as f32);
        e.calculate_radius(true, [0.0; 3], None, None, &[]);
        assert_eq!(e.radius, 10000.0);
        e.calculate_radius(false, [0.0; 3], Some([3.0, 4.0, 0.0]), None, &[]);
        assert_eq!(e.radius, 5.0);
    }

    /// dead-space turn with the game's 12 degrees (0.20944): afterwards the
    /// orientation's y axis is no nearer perpendicular to the camera's line than
    /// cos(1.57079632 − 0.20944); with the doors' 12 radians it never turns.
    #[test]
    fn the_dead_space_turn_keeps_off_the_line_of_sight() {
        for (ds, turns) in [(0.209_44f32, true), (12.0, false)] {
            let mut v = Values::default();
            v.set(key::SPREAD, &[std::f32::consts::TAU]);
            v.1.dead_space = ds;
            let mut e = Emitter::new(def(Update::Fountain, Render::Normal), v);
            e.camera = Vec3::new(0.0, -10.0, 1.0);
            let mut rand = MsvcRand::seed(11);
            for _ in 0..200 {
                let mut p = Particle { pos: Vec3::new(0.3, 0.0, 1.0), ..Particle::default() };
                assert!(!e.spread(&mut p, &mut rand));
                let v = x87::normalize(x87::sub(p.pos.to_array(), e.camera.to_array()));
                let d = x87::dot(v, x87::ydir(x87::from_quat(p.q))).abs() as f64;
                if turns {
                    assert!(d >= (birth::QUARTER_D - ds as f64).cos(), "{d}");
                }
            }
        }
    }
}

#[cfg(test)]
mod probe {
    /// The install's emitters with dead space, p2p or bounce (`cargo test -p tsl-render --lib
    /// particles::probe -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn emitters_with_the_rarer_settings() {
        let game = crate::steam_install().unwrap();
        let key = tsl_formats::key::parse(&std::fs::read(game.join("chitin.key")).unwrap()).unwrap();
        let mut res = crate::resources::Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let mdl = tsl_formats::ResType::from_extension("mdl").unwrap();
        let mut names: Vec<String> = key.entries.iter().filter(|e| e.restype == mdl).map(|e| e.resref.as_str().to_string()).collect();
        if let Ok(dir) = std::fs::read_dir(game.join("override")) {
            names.extend(dir.flatten().filter_map(|f| f.file_name().to_str().and_then(|n| n.strip_suffix(".mdl").map(str::to_string))));
        }
        names.sort();
        names.dedup();
        for name in names {
            let Some(m) = res.model(&name) else { continue };
            for n in &m.nodes {
                if let tsl_formats::mdl::Part::Emitter(e) = &n.part
                    && (e.dead_space != 0.0 || e.flags & 0x11 != 0 || e.flags & 0x80 != 0)
                {
                    let v = super::Values::from_node(n);
                    println!(
                        "{name} {} {} {} flags {:#x} dead {} spread {} bounce {} life {} threshold {} grav {} drag {} combine {} b2 {} b3 {}",
                        n.name, e.update, e.render, e.flags, e.dead_space, v.get(160), v.get(92), v.get(120), v.get(164), v.get(116), v.get(100), v.get(96), v.get(128), v.get(132)
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod dead_space_probe {
    use super::*;

    /// How often the dead-space turn gives up, by dead space (`--ignored --nocapture`).
    #[test]
    #[ignore]
    fn dead_space_give_ups() {
        for ds in [0.209_44f32, 0.5, 1.0, 1.5, 10.0, 12.0] {
            let mut v = Values::default();
            v.set(key::SPREAD, &[std::f32::consts::TAU]);
            v.1.dead_space = ds;
            let mut e = Emitter::new(
                EmitterDef { update: Update::Fountain, render: Render::Normal, blend: ParticleBlend::Normal, spawn_type: 0, flags: 0, grid: (1, 1), texture: String::new(), chunk: None, two_sided: false, looping: false, render_order: 0, branch_count: 0, smoothing: false, frame_blending: false },
                v,
            );
            let mut rand = MsvcRand::seed(5);
            let (mut gave, mut turned) = (0, 0);
            for k in 0..20_000 {
                e.camera = Vec3::new((k % 7) as f32 - 3.0, (k % 11) as f32 - 5.0, 1.6);
                let mut p = Particle { pos: Vec3::new(0.5, 2.0, 1.0), q: e.quat, ..Particle::default() };
                if e.spread(&mut p, &mut rand) {
                    gave += 1;
                }
                if p.q != e.quat {
                    turned += 1;
                }
            }
            println!("dead space {ds}: {gave} of 20000 gave up, {turned} turned");
        }
    }
}
