//! The area's weather as the client runs it: rain or snow from
//! six emitter Gobs that follow the camera, and the lightning Gob with its rand timing.
//!
//! - the six Gobs are placed on a hexagon about the camera (below)
//! - the lightning timers run (outside DisableWeather rooms, with the lightning Gob made)
//! - the wind gust timer draws its rands (power 1: `rand & 3`, 2: `rand & 1`, the result
//! unused, then the next in `rand % 5000 / 1000 + 5` s)
//! - the ramp: while more is left than the frame's milliseconds, power = (6000 − left) / 6000 ×
//! 100 and the setter runs with (type 0: power left / 6000 × 100 and the
//! setter with, which nothing sets: 0); at the end the setter with.

use glam::{Mat4, Quat, Vec3, Vec4Swizzles};
use tsl_formats::gff::{Gff, Struct, Value};

use crate::area::{Area, ObjectKind, Placed};
use crate::particles::{self, Emitter, Placement, Values};
use crate::resources::Resources;
use crate::scene::{PARTICLE_STEP, PARTICLE_WARM_UP, Scene};

#[path = "polar_snow.rs"]
pub mod polar_snow;

pub const RAMP_MS: u32 = 6000;
/// CSWSArea::AIUpdate: the time between rolls.
pub const ROLL_MS: u32 = 300_000;
pub const GOBS: usize = 6;
/// The hexagon's radius.
pub const RADIUS: f32 = 4.5;
/// The Gobs' height over the player's feet and the four side ones' rise (5.0f).
pub const HEIGHT: f64 = 8.0;
pub const SIDE_RISE: f32 = 5.0;
pub const WRAP_HALF: f32 = 5.0;
/// A flash's height over the player's feet and its spread divisor.
pub const FLASH_HEIGHT: f64 = 10.0;
/// The shadow alpha's scale during a flash.
pub const SHADOW_DIM: f64 = 0.4000000059604645;
pub const THUNDER_CLOSE: [&str; 2] = ["as_wt_thundercl1", "as_wt_thundercl2"];
pub const THUNDER_DISTANT: [&str; 2] = ["as_wt_thunderds1", "as_wt_thunderds2"];
pub const THUNDER_GROUP: u8 = 0x15;

/// The .are's weather fields as CSWSArea::LoadAreaHeader keeps them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub chance_rain: u8,
    pub chance_snow: u8,
    pub chance_lightning: u8,
    pub wind_power: u8,
    pub interior: bool,
    /// The .are's Rooms: RoomName (lowercased) and DisableWeather.
    pub rooms: Vec<(String, bool)>,
}

impl Settings {
    pub fn from_are(are: &Struct) -> Settings {
        let int = |label: &str| are.get(label).and_then(Value::as_int).unwrap_or(0);
        let interior = int("Flags") & 1 != 0;
        // ReadFieldINT stored into a byte; an interior has none.
        let chance = |label: &str| if interior { 0 } else { int(label) as u8 };
        let rooms = match are.get("Rooms") {
            Some(Value::List(list)) => list
                .iter()
                .map(|r| {
                    let name = match r.get("RoomName") {
                        Some(Value::String(s)) => s.to_ascii_lowercase(),
                        Some(Value::ResRef(s)) => s.as_str().to_ascii_lowercase(),
                        _ => String::new(),
                    };
                    (name, r.get("DisableWeather").and_then(Value::as_int).unwrap_or(0) != 0)
                })
                .collect(),
            _ => Vec::new(),
        };
        Settings {
            chance_rain: chance("ChanceRain"),
            chance_snow: chance("ChanceSnow"),
            chance_lightning: chance("ChanceLightning"),
            wind_power: chance("WindPower"),
            interior,
            rooms,
        }
    }

    /// for the room found (its index among the layout's rooms):
    /// maps each walkmesh room to the first.are room of the same name
    /// (CompareNoCase); an unmatched room or no room reads memory the game never wrote, taken
    /// here as weather allowed.
    pub fn disabled(&self, room_name: Option<&str>) -> bool {
        let Some(name) = room_name else { return false };
        self.rooms.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).is_some_and(|(_, d)| *d)
    }
}

/// A saved GIT's CurrentWeather and WeatherStarted.
pub fn saved(git: &[u8]) -> Option<(u8, bool)> {
    let gff = Gff::parse(git).ok()?;
    let byte = |label: &str| gff.root.get(label).and_then(Value::as_int).unwrap_or(0);
    Some((byte("CurrentWeather") as u8, byte("WeatherStarted") as u8 != 0))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Server {
    pub current: u8,
    pub started: bool,
    pub timer: u32,
}

impl Server {
    /// CSWSArea::AIUpdate's weather step after `ms` milliseconds; a change to send, if any.
    /// `rand` is drawn only when the timer is 0.
    pub fn step(&mut self, s: &Settings, ms: u32, rand: &mut dyn FnMut() -> i32) -> Option<(u8, bool)> {
        if s.interior {
            return None;
        }
        if self.timer == 0 {
            let r = rand() % 100;
            let mut changed = false;
            let (chance, kind) = if s.chance_rain != 0 {
                (s.chance_rain, 1)
            } else if s.chance_snow != 0 {
                (s.chance_snow, 2)
            } else if s.chance_lightning != 0 {
                (s.chance_lightning, 1)
            } else {
                (0, 0)
            };
            if chance != 0 {
                if r < chance as i32 {
                    if !self.started {
                        self.current = kind;
                        self.started = true;
                        changed = true;
                    }
                } else if self.started {
                    self.current = kind;
                    self.started = false;
                    changed = true;
                }
            }
            self.timer = ROLL_MS;
            return changed.then_some((self.current, self.started));
        }
        if ms < self.timer {
            self.timer -= ms;
        } else {
            self.timer = 0;
        }
        None
    }
}

pub fn hexagon() -> [[f32; 3]; GOBS] {
    let angle = 1.047_197_580_337_524_4_f64;
    let (s, c) = ((angle.sin() as f32) as f64, (angle.cos() as f32) as f64);
    let r = RADIUS as f64;
    let sr = (s * r) as f32;
    let cr = (c * r) as f32;
    [
        [0.0, RADIUS, 0.0],
        [-sr, cr, SIDE_RISE],
        [-sr, -cr, SIDE_RISE],
        [0.0, -RADIUS, 0.0],
        [sr, -cr, SIDE_RISE],
        [sr, cr, SIDE_RISE],
    ]
}

/// Yaw: `atan2(−v.x, v.y)` in degrees (0 for a zero x and y).
pub fn yaw_degrees(v: Vec3) -> f32 {
    if v.y == 0.0 && v.x == 0.0 {
        return 0.0;
    }
    ((-v.x as f64).atan2(v.y as f64) as f32 as f64 * 57.295776f32 as f64) as f32
}

/// Where Gob `i` goes and how it is turned (CSWCArea::Update): `camera` the module camera's
/// position, `zdir` its orientation's z axis (Quaternion::zdir; the camera looks down −z),
/// `feet` the player's position. The flattened, normalised z axis F gives R = F × (0, 0, 1) =
/// (F.y, −F.x, 0); the Gob is at (camera.x, camera.y, feet.z + 8) + a·R + b·F + (0, 0, c),
/// turned by YawPitchRoll(Yaw(F), 0, 0) (about +Z).
pub fn gob_transform(i: usize, camera: Vec3, zdir: Vec3, feet: Vec3) -> (Vec3, Quat) {
    let f = Vec3::new(zdir.x, zdir.y, 0.0).normalize_or_zero();
    let r = Vec3::new(f.y * 1.0 - f.z * 0.0, f.z * 0.0 - f.x * 1.0, 0.0);
    let base = Vec3::new(camera.x, camera.y, (feet.z as f64 + HEIGHT) as f32);
    let [a, b, c] = hexagon()[i];
    let along_f = Vec3::new(b * f.x, b * f.y, 0.0);
    let along_r = Vec3::new(a * r.x, a * r.y, 0.0);
    let p = along_r + base;
    let p = along_f + p;
    let position = Vec3::new(p.x + 0.0, p.y + 0.0, c + p.z);
    let yaw = yaw_degrees(f);
    (position, Quat::from_rotation_z((yaw as f64 * 0.017453292f32 as f64) as f32))
}

/// wrap for an emitter with the weather flag, after a particle's move: x and y
/// are brought within ±5 of the module camera with fmod (C's: the sign of the dividend), z is
/// left alone.
pub fn wrap(p: Vec3, camera: Vec3) -> Vec3 {
    let d = p - camera;
    let one = |v: f32| -> f32 {
        let v = v + WRAP_HALF;
        let m = ((v as f64) % ((WRAP_HALF * 2.0) as f64)) as f32;
        if v < 0.0 { m + WRAP_HALF } else { m - WRAP_HALF }
    };
    Vec3::new(one(d.x), one(d.y), d.z) + camera
}

/// `(float)(rand % 5000) / 1000.0 + 5.0`: the lightning and gust timers.
fn five_to_ten(rand: &mut dyn FnMut() -> i32) -> f32 {
    ((((rand() % 5000) as f32) as f64 / 1000.0) + 5.0) as f32
}

/// The x87 `and 0x80000001` sign fix: `rand & 1` for rand's non-negative values.
fn odd(r: i32) -> bool {
    r % 2 != 0
}

/// : with the ambient sound's BOOL at 0 it returns at once (no
/// rand, no sound); otherwise `rand & 1` picks ds1/ds2 (`distant` 1) or cl1/cl2 (0).
fn thunder_pick(ambient_on: bool, distant: bool, rand: &mut dyn FnMut() -> i32) -> Option<&'static str> {
    if !ambient_on {
        return None;
    }
    let pick = odd(rand()) as usize;
    Some(if distant { THUNDER_DISTANT[pick] } else { THUNDER_CLOSE[pick] })
}

/// One of the six Gob sets (rain or snow): their scene instances and emitters.
#[derive(Clone, Debug)]
struct GobSet {
    instances: [usize; GOBS],
    /// (scene emitter, its node's own values) for each Gob's emitters.
    emitters: Vec<(usize, Values)>,
}

/// The lightning Gob: its instance and light, and whether it is in the scene.
#[derive(Clone, Debug)]
struct LightningGob {
    instance: usize,
    light: Option<usize>,
    /// The light's node values (colour, radius, multiplier).
    base: (Vec3, f32, f32),
}

/// What the main loop gives the weather each frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub camera: Vec3,
    /// The camera's orientation as the game's camera Gob holds it (local −Z forward).
    pub orientation: Quat,
}

/// CSWCArea's weather state, and the scene objects that stand for its Gobs.
#[derive(Clone, Debug)]
pub struct Weather {
    pub settings: Settings,
    pub server: Server,
    pub kind: u8,
    pub kind_out: u8,
    pub ramp: u32,
    pub power: f32,
    /// : the type the Gobs were made for.
    pub shown: u8,
    /// Whether the six exist, and which set.
    pub made: Option<u8>,
    /// made, and in the scene.
    pub lightning_made: bool,
    pub lightning_in_scene: bool,
    /// A flash animation playing on the lightning Gob in the scene.
    pub flash_shown: bool,
    /// (s to the next roll), (s of flash left), (s to the next gust).
    pub delay: f32,
    pub flash: f32,
    pub gust: f32,
    /// (the shadow alpha, 0.5 in the image; LoadArea sets ShadowOpacity / 100) and
    /// (its value before a flash). Nothing outside CSWCArea reads it: the flash's
    /// "× 0.4" changes nothing on screen.
    pub shadow_alpha: f32,
    pub shadow_saved: f32,
    /// Holds the lightning off (its timers don't run and draw no rand): stills (tsl-diff).
    pub hold_lightning: bool,
    pub ambient_on: bool,
    /// The thunder one-shots asked for so far (the sound module plays the new ones).
    pub thunder: Vec<&'static str>,
    pub view: Option<View>,
    /// The milliseconds the frames have added up (the world timer's whole milliseconds).
    clock: f64,
    rain: Option<GobSet>,
    snow: Option<GobSet>,
    /// Extra low-altitude blowing ground spindrift snow emitters active exclusively on `261tel`.
    polar_spindrift: Option<GobSet>,
    lightning: Option<LightningGob>,
    walkmesh: Option<tsl_walkmesh::Area>,
    room_names: Vec<String>,
    /// True for Telos Polar Plateau (`261tel`) when enhanced Arctic snowfall/spindrift &
    /// `polar_snow` accumulation/disturbance are active (`false` under `PR_VANILLA_LIGHTING=1`).
    is_polar_261tel: bool,
    /// Continuous wind-swirl phase (radians) driving organic Arctic blizzard gusts on `261tel`.
    polar_gust_phase: f32,
}

impl Weather {
    /// The area's weather, its Gobs added to the scene out of it (none made yet): the six for
    /// rain when ChanceRain is set, for snow when ChanceSnow is, the lightning Gob when
    /// ChanceLightning is. None when the area has no weather or wind.
    pub fn attach(scene: &mut Scene, res: &mut Resources, area: &Area) -> Option<Weather> {
        let are = res.read(&area.name, "are").ok().flatten().and_then(|d| Gff::parse(&d).ok())?;
        let settings = Settings::from_are(&are.root);
        if settings.chance_rain == 0 && settings.chance_snow == 0 && settings.chance_lightning == 0 && settings.wind_power == 0 {
            return None;
        }
        let gobs = |scene: &mut Scene, res: &mut Resources, model: &str| -> Option<GobSet> {
            let mut instances = [0usize; GOBS];
            for slot in &mut instances {
                *slot = scene.add(res, placed(model), None)?;
            }
            let emitters = (0..scene.emitters.len())
                .filter(|&e| instances.contains(&scene.emitters[e].instance))
                .map(|e| (e, scene.emitters[e].emitter.base.clone()))
                .collect();
            Some(GobSet { instances, emitters })
        };
        let is_polar_261tel = polar_snow::is_polar_plateau_module(&area.name)
            && !crate::planetary_lighting::vanilla_lighting_override_disabled();
        let rain = (settings.chance_rain != 0).then(|| gobs(scene, res, "fx_rain")).flatten();
        let mut snow = (settings.chance_snow != 0).then(|| gobs(scene, res, "fx_snow")).flatten();
        let polar_spindrift = if is_polar_261tel {
            polar_snow::reset_polar_snow_state();
            // Elevate 261tel's primary 6-emitter Arctic snowfall: fine natural snowflakes (0.03-0.05m)
            // using alpha-blended `ParticleBlend::Normal` instead of additive `Lighten` so overlapping
            // flakes NEVER exceed glow.rs's 0.847 threshold or turn into glowing cyan bokeh orbs!
            if let Some(set) = snow.as_mut() {
                for (e, base) in &mut set.emitters {
                    scene.emitters[*e].emitter.def.blend = particles::ParticleBlend::Normal;
                    let cur_birth = base.get(particles::key::BIRTHRATE).max(18.0);
                    base.set(particles::key::BIRTHRATE, &[(cur_birth * 1.45).min(84.0)]);
                    let cur_rand = base.get(particles::key::RANDVEL).max(0.45);
                    base.set(particles::key::RANDVEL, &[(cur_rand * 1.40).min(2.0)]);
                    base.set(particles::key::SIZE_START, &[0.030]);
                    base.set(particles::key::SIZE_MID, &[0.048]);
                    base.set(particles::key::SIZE_END, &[0.024]);
                    base.set(particles::key::ALPHA_START, &[0.0]);
                    base.set(particles::key::ALPHA_MID, &[0.68]);
                    base.set(particles::key::ALPHA_END, &[0.0]);
                    base.set(particles::key::COLOR_START, &[0.75, 0.78, 0.81]);
                    base.set(particles::key::COLOR_MID, &[0.72, 0.76, 0.80]);
                    base.set(particles::key::COLOR_END, &[0.66, 0.71, 0.77]);
                }
            }
            // Add low ground-hugging blowing spindrift emitters sweeping across the snowdrifts.
            let mut drift = gobs(scene, res, "fx_snow");
            if let Some(dset) = drift.as_mut() {
                for (e, base) in &mut dset.emitters {
                    scene.emitters[*e].emitter.def.blend = particles::ParticleBlend::Normal;
                    let cur_birth = base.get(particles::key::BIRTHRATE).max(12.0);
                    base.set(particles::key::BIRTHRATE, &[(cur_birth * 0.72).min(46.0)]);
                    base.set(particles::key::VELOCITY, &[2.65]);
                    base.set(particles::key::RANDVEL, &[1.85]);
                    base.set(particles::key::GRAV, &[0.18]);
                    base.set(particles::key::SIZE_START, &[0.028]);
                    base.set(particles::key::SIZE_MID, &[0.045]);
                    base.set(particles::key::SIZE_END, &[0.020]);
                    base.set(particles::key::ALPHA_START, &[0.0]);
                    base.set(particles::key::ALPHA_MID, &[0.46]);
                    base.set(particles::key::ALPHA_END, &[0.0]);
                    base.set(particles::key::COLOR_START, &[0.72, 0.76, 0.80]);
                    base.set(particles::key::COLOR_MID, &[0.68, 0.73, 0.78]);
                    base.set(particles::key::COLOR_END, &[0.62, 0.68, 0.74]);
                }
            }
            drift
        } else {
            None
        };
        let lightning = if settings.chance_lightning != 0 {
            let first = scene.lights.len();
            scene.add(res, placed("fx_lightning01"), None).map(|instance| {
                let light = (first..scene.lights.len()).find(|&l| scene.lights[l].owner == instance);
                let base = light.map_or((Vec3::ZERO, 0.0, 1.0), |l| scene.lights[l].base);
                LightningGob { instance, light, base }
            })
        } else {
            None
        };
        let walkmesh = crate::walk::load(res, &area.layout).ok();
        let room_names = area.layout.rooms.iter().map(|r| r.model.as_str().to_ascii_lowercase()).collect();
        let mut w = Weather {
            settings,
            server: Server::default(),
            kind: 0,
            kind_out: 0,
            ramp: 0,
            power: 0.0,
            shown: 0,
            made: None,
            lightning_made: false,
            lightning_in_scene: false,
            flash_shown: false,
            delay: 0.0,
            flash: 0.0,
            gust: 0.0,
            shadow_alpha: area.lighting.shadow_opacity as f32 / 100.0,
            shadow_saved: 0.0,
            hold_lightning: false,
            ambient_on: true,
            thunder: Vec::new(),
            view: None,
            clock: 0.0,
            rain,
            snow,
            polar_spindrift,
            lightning,
            walkmesh,
            room_names,
            is_polar_261tel,
            polar_gust_phase: 0.0,
        };
        // Nothing made yet: the emitters quiet, the light out of the scene.
        for set in [w.rain.clone(), w.snow.clone(), w.polar_spindrift.clone()].into_iter().flatten() {
            w.unmake(scene, &set);
        }
        w.lightning_out(scene);
        // LoadArea: the state a fresh server area sends (0, not started):.
        w.message(0, false);
        Some(w)
    }

    /// The server's state from a save's GIT (before any frame has run).
    pub fn restore(&mut self, current: u8, started: bool) {
        if self.settings.interior {
            self.server.current = 0xff;
            self.server.started = false;
        } else {
            self.server.current = current;
            self.server.started = started;
        }
        self.message(self.server.current, self.server.started);
    }

    fn message(&mut self, kind: u8, started: bool) {
        self.kind = if started { kind } else { 0 };
        self.ramp = RAMP_MS;
    }

    fn set(&self, kind: u8) -> Option<&GobSet> {
        match kind {
            1 => self.rain.as_ref(),
            2 => self.snow.as_ref(),
            _ => None,
        }
    }

    /// A Gob set made: fresh emitters (new Gobs at the origin), the weather flag on.
    fn make(&self, scene: &mut Scene, set: &GobSet, camera: Option<Vec3>) {
        for &i in &set.instances {
            scene.instances[i].base = Mat4::IDENTITY;
        }
        for (e, base) in &set.emitters {
            let def = scene.emitters[*e].emitter.def.clone();
            let mut emitter = Emitter::new(def, base.clone());
            emitter.wrap = camera;
            scene.emitters[*e].emitter = emitter;
        }
    }

    /// A Gob set deleted: no particles and no births.
    fn unmake(&self, scene: &mut Scene, set: &GobSet) {
        for (e, base) in &set.emitters {
            let def = scene.emitters[*e].emitter.def.clone();
            let mut quiet = base.clone();
            quiet.set(particles::key::BIRTHRATE, &[0.0]);
            scene.emitters[*e].emitter = Emitter::new(def, quiet);
        }
    }

    fn delete_six(&mut self, scene: &mut Scene) {
        if let Some(set) = self.made.take().and_then(|k| self.set(k).cloned()) {
            self.unmake(scene, &set);
        }
        if let Some(drift) = self.polar_spindrift.clone() {
            self.unmake(scene, &drift);
        }
    }

    fn lightning_out(&mut self, scene: &mut Scene) {
        self.lightning_in_scene = false;
        self.flash_shown = false;
        if let Some(l) = &self.lightning {
            scene.instances[l.instance].animations.clear();
            if let Some(i) = l.light {
                scene.lights[i].base = (l.base.0, 0.0, l.base.2);
            }
        }
    }

    fn lightning_in(&mut self, scene: &mut Scene) {
        self.lightning_in_scene = true;
        if let Some(l) = &self.lightning
            && let Some(i) = l.light
        {
            scene.lights[i].base = l.base;
        }
    }

    fn delete_lightning(&mut self, scene: &mut Scene) {
        self.lightning_made = false;
        self.lightning_out(scene);
    }

    /// NewCAurObject("fx_lightning01") added to the scene: at the origin, no animation.
    fn make_lightning(&mut self, scene: &mut Scene) {
        let Some(l) = &self.lightning else { return };
        scene.instances[l.instance].base = Mat4::IDENTITY;
        scene.instances[l.instance].animations.clear();
        self.flash_shown = false;
        self.lightning_made = true;
        self.lightning_in(scene);
    }

    /// CSWCArea dispatch internal field.
    fn setter(&mut self, scene: &mut Scene, kind: u8, power: f32) {
        if power == 0.0 {
            self.delete_six(scene);
            self.delete_lightning(scene);
            self.shown = 0;
            return;
        }
        if self.shown != kind {
            self.delete_six(scene);
            match kind {
                0 => {}
                1 if self.settings.chance_rain == 0 => {}
                1 | 2 => {
                    if let Some(set) = self.set(kind).cloned() {
                        self.make(scene, &set, self.view.map(|v| v.camera));
                        self.made = Some(kind);
                        if kind == 2
                            && self.is_polar_261tel
                            && let Some(drift) = self.polar_spindrift.clone()
                        {
                            self.make(scene, &drift, self.view.map(|v| v.camera));
                        }
                    }
                }
                _ => return,
            }
            self.shown = kind;
        }
        if self.settings.chance_lightning == 0 {
            self.delete_lightning(scene);
        } else {
            self.delete_lightning(scene);
            if matches!(self.shown, 1 | 2) {
                self.make_lightning(scene);
            }
        }
    }

    /// The player's room, by vertical ray in layout order.
    pub fn room_disabled(&self, feet: Vec3) -> bool {
        let Some(w) = &self.walkmesh else { return false };
        let room = tsl_walkmesh::room_index(w, feet.to_array(), false).ok().filter(|&i| i >= 0);
        self.settings.disabled(room.and_then(|i| self.room_names.get(i as usize)).map(String::as_str))
    }

    /// One frame of CSWSArea::AIUpdate's roll and CSWCArea::Update's weather, `dt` seconds on.
    pub fn frame(&mut self, scene: &mut Scene, dt: f32) {
        let Some(view) = self.view else { return };
        if dt <= 0.0 {
            return;
        }
        let before = self.clock.floor();
        self.clock += dt as f64 * 1000.0;
        let ms = (self.clock.floor() - before) as u32;
        let seconds = (ms as f64 / 1000.0) as f32;
        let mut rand = || scene.rand.rand();
        // The server first.
        if let Some((kind, started)) = self.server.step(&self.settings, ms, &mut rand) {
            self.message(kind, started);
        }
        let feet = scene
            .shadow_focus
            .and_then(|i| scene.instances.get(i))
            .map(|i| i.base.w_axis.xyz())
            .unwrap_or(view.camera);
        // `261tel` vanilla `.are` leaves `DisableWeather=0` on `261telf` (shuttle crash interior
        // at X>500) and has no room entry for Polar Vision (`Z>90`); suppress outdoor snowfall in both!
        let polar_excluded =
            self.is_polar_261tel && polar_snow::is_polar_snow_excluded_position(feet);
        let disabled = self.room_disabled(feet) || polar_excluded;
        if !disabled {
            if self.made.is_none() {
                self.setter(scene, self.kind, self.power);
            }
        } else if self.made.is_some() {
            self.setter(scene, 0, 0.0);
        }
        let zdir = view.orientation * Vec3::Z;
        if let Some(set) = self.made.and_then(|k| self.set(k).cloned()) {
            for (i, &instance) in set.instances.iter().enumerate() {
                let (mut position, mut rotation) = gob_transform(i, view.camera, zdir, feet);
                if self.is_polar_261tel && self.made == Some(2) {
                    // Subtle Arctic crosswind sway on snowfall columns for organic blizzard drift.
                    let sway = (self.polar_gust_phase * 0.7 + i as f32 * 1.05).sin() * 0.45;
                    position.x += sway;
                    position.y += (self.polar_gust_phase * 0.5 + i as f32 * 0.85).cos() * 0.35;
                    rotation = rotation * Quat::from_rotation_x(0.16 * (0.65 + 0.35 * self.polar_gust_phase.sin()));
                }
                scene.instances[instance].base = Mat4::from_rotation_translation(rotation, position);
            }
            for (e, _) in &set.emitters {
                scene.emitters[*e].emitter.wrap = Some(view.camera);
            }
        }
        if self.is_polar_261tel {
            self.polar_gust_phase += dt * 0.55;
            let gust_wave = 0.5 + 0.5 * (self.polar_gust_phase * 0.85).sin()
                * (0.65 + 0.35 * (self.polar_gust_phase * 2.13 + 0.9).cos());
            let gust_01 = gust_wave.clamp(0.0, 1.0);
            if self.made == Some(2)
                && !disabled
                && let Some(drift) = self.polar_spindrift.clone()
            {
                // Low ground-skimming spindrift emitters angled almost horizontally across the snowdrifts.
                let drift_yaw = self.polar_gust_phase * 0.14 + 0.65;
                let drift_rot = Quat::from_rotation_z(drift_yaw) * Quat::from_rotation_x(1.22);
                for (i, &instance) in drift.instances.iter().enumerate() {
                    let (mut pos, _) = gob_transform(i, view.camera, zdir, feet);
                    pos.z = feet.z + 4.35 + (i % 2) as f32 * 0.55;
                    scene.instances[instance].base = Mat4::from_rotation_translation(drift_rot, pos);
                }
                for (e, _) in &drift.emitters {
                    scene.emitters[*e].emitter.wrap = Some(view.camera);
                }
            }
            let snowing_outdoors = !disabled && (self.made == Some(2) || self.kind == 2 || self.settings.chance_snow > 0);
            let resonance_cues = polar_snow::step_polar_plateau(
                scene,
                dt,
                snowing_outdoors,
                gust_01,
                self.ambient_on && !self.hold_lightning,
            );
            for cue in resonance_cues {
                self.thunder.push(cue);
            }
        }
        if self.lightning_made && !disabled && !self.hold_lightning {
            self.lightning_timers(scene, seconds, feet);
        }
        if matches!(self.settings.wind_power, 1 | 2) {
            if seconds < self.gust {
                self.gust = (self.gust as f64 - seconds as f64) as f32;
            } else {
                // The gust's draw (its result is unused).
                let r = scene.rand.rand();
                let _ = if self.settings.wind_power == 1 { r % 4 > 2 } else { odd(r) };
                self.gust = five_to_ten(&mut || scene.rand.rand());
            }
        }
        if self.ramp != 0 {
            if self.ramp > ms {
                self.power = ((RAMP_MS - self.ramp) as f64 / 6000.0 * 100.0) as f32;
                match self.kind {
                    1 | 2 => self.setter(scene, self.kind, self.power),
                    0 => {
                        self.power = (self.ramp as f64 / 6000.0 * 100.0) as f32;
                        self.setter(scene, self.kind_out, self.power);
                    }
                    _ => {}
                }
                self.ramp -= ms;
            } else {
                self.ramp = 0;
                self.setter(scene, self.kind, 100.0);
            }
        }
    }

    /// CSWCArea::SetLightningDone.
    fn lightning_done(&mut self, scene: &mut Scene) {
        self.shadow_alpha = self.shadow_saved;
        self.delay = five_to_ten(&mut || scene.rand.rand());
        if self.lightning_made {
            self.lightning_out(scene);
        }
    }

    fn thunder(&mut self, scene: &mut Scene, distant: bool) {
        if let Some(name) = thunder_pick(self.ambient_on, distant, &mut || scene.rand.rand()) {
            self.thunder.push(name);
        }
    }

    fn lightning_timers(&mut self, scene: &mut Scene, seconds: f32, feet: Vec3) {
        let mut roll = true;
        if self.flash != 0.0 {
            if seconds < self.flash {
                self.flash -= seconds;
                roll = false;
            } else {
                self.flash = 0.0;
                self.lightning_done(scene);
            }
        }
        if self.delay != 0.0 {
            if seconds < self.delay {
                self.delay -= seconds;
                roll = false;
            } else {
                self.delay = 0.0;
            }
        }
        if !roll {
            return;
        }
        self.delay = five_to_ten(&mut || scene.rand.rand());
        if scene.rand.rand() % 100 >= self.settings.chance_lightning as i32 {
            return;
        }
        if !odd(scene.rand.rand()) {
            self.thunder(scene, true);
            return;
        }
        let spread = |r: i32| ((r % 100) as f32) as f64 / FLASH_HEIGHT;
        let mut x = feet.x;
        let mut y = feet.y;
        let z = (feet.z as f64 + FLASH_HEIGHT) as f32;
        if !odd(scene.rand.rand()) {
            x = (x as f64 - spread(scene.rand.rand())) as f32;
        } else {
            x = (spread(scene.rand.rand()) + x as f64) as f32;
        }
        if !odd(scene.rand.rand()) {
            y = (y as f64 - spread(scene.rand.rand())) as f32;
        } else {
            y = (spread(scene.rand.rand()) + y as f64) as f32;
        }
        let name = format!("flash0{}", scene.rand.rand() % 3 + 1);
        self.lightning_in(scene);
        if let Some(l) = &self.lightning {
            let inst = &mut scene.instances[l.instance];
            inst.base = Mat4::from_translation(Vec3::new(x, y, z));
            let length = crate::anim::find_animation(&inst.chain, &name).map_or(0.0, |a| a.length);
            self.flash = length;
            inst.animations = vec![name];
            inst.clock = 0.0;
            inst.rate = 1.0;
            inst.once = true;
            self.flash_shown = true;
        }
        self.shadow_saved = self.shadow_alpha;
        self.shadow_alpha = (self.shadow_alpha as f64 * SHADOW_DIM) as f32;
        self.thunder(scene, false);
    }

    /// Whether a flash is lighting the scene now.
    pub fn flashing(&self) -> bool {
        self.flash_shown
    }
}

/// A weather Gob as NewCAurObject makes it: no object, at the origin.
fn placed(model: &str) -> Placed {
    Placed {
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
    }
}

impl Scene {
    /// The module camera for the weather this frame (CSWCArea::Update reads it, and
    /// wraps the weather particles about it).
    pub fn set_view(&mut self, camera: Vec3, orientation: Quat) {
        self.camera_at = Some(camera);
        if let Some(w) = self.weather.as_mut() {
            w.view = Some(View { camera, orientation });
        }
    }

    /// The weather's frame: before the instances are posed (the game runs CSWCArea::Update
    /// before the scene draws).
    pub(crate) fn weather_frame(&mut self, dt: f32) {
        if let Some(mut w) = self.weather.take() {
            w.frame(self, dt);
            self.weather = Some(w);
        }
    }

    /// Runs the weather alone from the area's load up to now at the camera `set_view` gave, in
    /// PARTICLE_STEP frames, as long as its longest particle life and a second (so its
    /// particles stand as in a game that has been running; the other emitters keep their own
    /// warm-up and their rand draws).
    pub fn warm_weather(&mut self) {
        // The grass's sway settles at the same camera (src/grass.rs).
        self.warm_grass();
        let Some(mut w) = self.weather.take() else { return };
        if w.view.is_none() || w.clock > 0.0 {
            self.weather = Some(w);
            return;
        }
        let sets: Vec<GobSet> = [w.rain.clone(), w.snow.clone(), w.polar_spindrift.clone()]
            .into_iter()
            .flatten()
            .collect();
        let longest = sets
            .iter()
            .flat_map(|s| s.emitters.iter().map(|(_, v)| v.get(particles::key::LIFE_EXP)))
            .fold(0.0f32, f32::max);
        let steps = ((longest + 1.0).min(PARTICLE_WARM_UP) / PARTICLE_STEP).ceil() as u32 + 2;
        for _ in 0..steps {
            w.frame(self, PARTICLE_STEP);
            if let Some(l) = &w.lightning {
                let inst = &mut self.instances[l.instance];
                inst.clock += PARTICLE_STEP;
            }
            for set in &sets {
                for &i in &set.instances {
                    let inst = &mut self.instances[i];
                    let base = inst.base;
                    inst.world = inst.model_space.iter().map(|m| base * *m).collect();
                }
                for (e, _) in &set.emitters {
                    let inst = &self.instances[self.emitters[*e].instance];
                    let node = self.emitters[*e].node;
                    let parent = inst.model.nodes[node].parent.map_or(Mat4::IDENTITY, |p| inst.model_space[p]);
                    let (_, local, _) = (parent.inverse() * inst.model_space[node]).to_scale_rotation_translation();
                    let (_, rotation, translation) = inst.base.to_scale_rotation_translation();
                    let at = Placement {
                        world: inst.world[node],
                        gob: Some((translation, rotation)),
                        scale: 1.0,
                        target: None,
                        local: local.normalize(),
                        wind: Some(&self.wind),
                        fade: None,
                    };
                    let emitter = &mut self.emitters[*e].emitter;
                    emitter.step(&at, PARTICLE_STEP, &mut self.rand);
                }
            }
        }
        if let Some(l) = &w.lightning {
            let inst = &mut self.instances[l.instance];
            let base = inst.base;
            inst.world = inst.model_space.iter().map(|m| base * *m).collect();
        }
        self.weather = Some(w);
        self.refresh_lights();
    }

    /// The thunder one-shots the weather has asked for, from `seen` on.
    pub fn thunder_since(&self, seen: usize) -> &[&'static str] {
        self.weather.as_ref().map_or(&[], |w| w.thunder.get(seen..).unwrap_or(&[]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hexagon_is_expected_table() {
        // .. as CSWCArea::Update fills it: (a, b, c) per Gob.
        let h = hexagon();
        assert_eq!(h[0], [0.0, 4.5, 0.0]);
        assert_eq!(h[3], [0.0, -4.5, 0.0]);
        // The sin and cos are stored as floats (fstp dword) before the fmul by 4.5f: sin =
        // 0.86602545 (0x3f5db3d8), cos = 0.49999997, so a = −3.8971145 and b = 2.2499998.
        assert_eq!(h[1][0].to_bits(), 0xc079_6a53);
        assert_eq!(h[1][1].to_bits(), 0x400f_ffff);
        assert_eq!(h[1][2], 5.0);
        assert_eq!(h[2], [h[1][0], -h[1][1], 5.0]);
        assert_eq!(h[4], [-h[1][0], -h[1][1], 5.0]);
        assert_eq!(h[5], [-h[1][0], h[1][1], 5.0]);
    }

    #[test]
    fn gobs_ring_the_camera() {
        // The camera looking along +X (its z axis −X): F = (−1, 0, 0), R = (0, 1, 0).
        let camera = Vec3::new(10.0, 20.0, 3.0);
        let feet = Vec3::new(12.0, 20.0, 1.0);
        let (p0, q0) = gob_transform(0, camera, Vec3::new(-1.0, 0.0, 0.0), feet);
        assert_eq!(p0, Vec3::new(10.0 - 4.5, 20.0, 9.0));
        let (p1, _) = gob_transform(1, camera, Vec3::new(-1.0, 0.0, 0.0), feet);
        assert!((p1 - Vec3::new(10.0 - 2.25, 20.0 - 3.897_114_5, 14.0)).length() < 1e-5, "{p1}");
        // Yaw(F) = atan2(1, 0) = 90°: the Gob's +Y turned onto F.
        assert!((q0 * Vec3::Y - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-6);
        // The emitter node at (0, 0, −4): front and back at feet + 4, the sides at feet + 9.
        assert_eq!(p0.z - 4.0, feet.z + 4.0);
        assert_eq!(p1.z - 4.0, feet.z + 9.0);
    }

    #[test]
    fn yaw_is_atan2_minus_x_over_y() {
        assert_eq!(yaw_degrees(Vec3::Y), 0.0);
        assert!((yaw_degrees(Vec3::NEG_X) - 90.0).abs() < 1e-4);
        assert!((yaw_degrees(Vec3::X) + 90.0).abs() < 1e-4);
        assert_eq!(yaw_degrees(Vec3::Z), 0.0);
    }

    #[test]
    fn wrap_keeps_particles_within_five_of_the_camera() {
        let cam = Vec3::new(100.0, -50.0, 7.0);
        // d + 5 ≥ 0: fmod(d + 5, 10) − 5, in [−5, 5).
        assert_eq!(wrap(cam + Vec3::new(5.0, 0.0, 3.0), cam), cam + Vec3::new(-5.0, 0.0, 3.0));
        assert_eq!(wrap(cam + Vec3::new(7.0, 12.0, 0.0), cam), cam + Vec3::new(-3.0, 2.0, 0.0));
        // d + 5 < 0: fmod is negative (C's), + 5: in (−5, 5].
        assert_eq!(wrap(cam + Vec3::new(-7.0, -15.0, 0.0), cam), cam + Vec3::new(3.0, 5.0, 0.0));
        assert_eq!(wrap(cam + Vec3::new(-25.0, 0.0, 0.0), cam), cam + Vec3::new(5.0, 0.0, 0.0));
        // z is untouched.
        assert_eq!(wrap(cam + Vec3::new(0.0, 0.0, -40.0), cam).z, cam.z - 40.0);
    }

    fn settings(rain: u8, snow: u8, lightning: u8) -> Settings {
        Settings { chance_rain: rain, chance_snow: snow, chance_lightning: lightning, ..Settings::default() }
    }

    #[test]
    fn the_server_rolls_at_once_then_every_300_s() {
        let s = settings(100, 0, 100);
        let mut server = Server::default();
        let mut draws = 0;
        let mut rand = || {
            draws += 1;
            99
        };
        // The timer starts at 0: the first update rolls; 99 < 100 starts rain.
        assert_eq!(server.step(&s, 16, &mut rand), Some((1, true)));
        assert_eq!(server.timer, ROLL_MS);
        // Started already: no change on the next roll.
        assert_eq!(server.step(&s, 299_999, &mut rand), None);
        assert_eq!(server.timer, 1);
        assert_eq!(server.step(&s, 16, &mut rand), None);
        assert_eq!(server.timer, 0);
        assert_eq!(server.step(&s, 16, &mut rand), None);
        drop(rand);
        assert_eq!(draws, 2);
    }

    #[test]
    fn the_first_non_zero_chance_decides() {
        // Snow only when there is no rain chance; lightning alone is type 1.
        let mut server = Server::default();
        assert_eq!(server.step(&settings(0, 30, 100), 0, &mut || 29), Some((2, true)));
        let mut server = Server::default();
        assert_eq!(server.step(&settings(0, 0, 100), 0, &mut || 5), Some((1, true)));
        // A roll at or over the chance stops a started weather (type kept).
        let mut server = Server { current: 2, started: true, timer: 0 };
        assert_eq!(server.step(&settings(0, 30, 0), 0, &mut || 30), Some((2, false)));
        // No chance at all: a save's state stays, but rand is still drawn.
        let mut server = Server { current: 1, started: true, timer: 0 };
        let mut drawn = false;
        assert_eq!(server.step(&settings(0, 0, 0), 0, &mut || { drawn = true; 0 }), None);
        assert!(drawn && server.started);
        // An interior never rolls.
        let mut server = Server::default();
        let s = Settings { interior: true, ..settings(100, 0, 0) };
        assert_eq!(server.step(&s, 0, &mut || panic!("no draw")), None);
    }

    #[test]
    fn thunder_is_gated_on_the_ambient_sound_being_on() {
        let mut draws = 0;
        assert_eq!(thunder_pick(false, true, &mut || { draws += 1; 1 }), None);
        assert_eq!(thunder_pick(false, false, &mut || { draws += 1; 1 }), None);
        assert_eq!(draws, 0);
        // Push 1: ds1 when rand & 1 is 0, ds2 otherwise.
        assert_eq!(thunder_pick(true, true, &mut || { draws += 1; 4 }), Some("as_wt_thunderds1"));
        assert_eq!(thunder_pick(true, true, &mut || { draws += 1; 7 }), Some("as_wt_thunderds2"));
        // Push 0: cl1 / cl2.
        assert_eq!(thunder_pick(true, false, &mut || { draws += 1; 0 }), Some("as_wt_thundercl1"));
        assert_eq!(thunder_pick(true, false, &mut || { draws += 1; 32767 }), Some("as_wt_thundercl2"));
        assert_eq!(draws, 4);
    }

    #[test]
    fn timers_are_five_to_ten_seconds() {
        assert_eq!(five_to_ten(&mut || 0), 5.0);
        assert_eq!(five_to_ten(&mut || 4999), 9.999);
        assert_eq!(five_to_ten(&mut || 12_345), 7.345);
    }

    #[test]
    fn settings_from_are() {
        use tsl_formats::gff::Struct;
        use tsl_formats::gff::Field;
        let f = |label: &str, value: Value| Field { label: label.into(), value };
        let room = Struct { id: 0, fields: vec![f("RoomName", Value::String("401DXNg".into())), f("DisableWeather", Value::Byte(1))] };
        let mut are = Struct {
            id: 0,
            fields: vec![
                f("ChanceRain", Value::Int(100)),
                f("ChanceLightning", Value::Int(100)),
                f("WindPower", Value::Int(1)),
                f("Rooms", Value::List(vec![room])),
            ],
        };
        let s = Settings::from_are(&are);
        assert_eq!((s.chance_rain, s.chance_snow, s.chance_lightning, s.wind_power), (100, 0, 100, 1));
        assert!(s.disabled(Some("401dxng")));
        assert!(!s.disabled(Some("401dxna")));
        assert!(!s.disabled(None));
        are.fields.push(f("Flags", Value::Dword(1)));
        let s = Settings::from_are(&are);
        assert_eq!((s.chance_rain, s.chance_lightning, s.wind_power), (0, 0, 0));
    }
}
