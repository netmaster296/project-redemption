pub fn x87(f: f32) -> f32 {
    if f.is_nan() { f32::from_bits(f.to_bits() | 0x0040_0000) } else { f }
}

/// `(float)byte / 100.0` as and the others compute the shadow alpha: `fild`
/// `fdiv qword [100.0]`,.
pub fn shadow_alpha(opacity: u8) -> f32 {
    (opacity as f64 / 100.0) as f32
}

/// : the blend the area holds by day (0.05); at night it is 0.
pub const DAY_BLEND: f32 = 0.05;

pub trait AreaHost {
    /// The global at (the day/night blend: 0.05 by day, 0 at night, ramping in the
    /// transitions).
    fn set_blend(&mut self, v: f32);
    /// The global at (the shadow alpha).
    fn set_shadow_alpha(&mut self, v: f32);
    /// The global at, read by SetLightningDone.
    fn lightning_shadow_alpha(&mut self) -> f32;
    fn set_fog(&mut self, near: f32, far: f32, colour: [f32; 3]);
    fn set_sun_diffuse(&mut self, on: i32, colour: [f32; 3]);
    fn set_sun_ambient(&mut self, on: i32, colour: [f32; 3]);
    /// CClientExoApp::GetPlayerCreature.
    fn player_creature(&mut self) -> u32;
    fn creature_light(&mut self, creature: u32, which: i32);
    /// _rand.
    fn rand(&mut self) -> i32;
    /// An Aurora object's dispatch table, one argument (the weather and sky objects, the
    /// lightning object).
    fn object_flag(&mut self, object: u32, value: u32);
    /// The Aurora object's dispatch table (two floats): the fog range.
    fn fog_object_range(&mut self, object: u32, near: f32, far: f32);
    /// The Aurora object's dispatch table (the colour's address).
    fn fog_object_colour(&mut self, object: u32, colour: [f32; 3]);
    /// SetClearColor with the text "%f %f %f" of the colour.
    fn set_clear_colour(&mut self, text: &str);
    /// AurControlPart with a command string.
    fn control_part(&mut self, text: &str);
    /// CClientExoApp::GetSoundObjectByGameObjectID.
    fn sound_object(&mut self, id: u32) -> u32;
    /// CSWCSoundObject::UpdateTimeOfDay.
    fn sound_object_update_time_of_day(&mut self, sound: u32);
    /// CClientExoApp::GetCreatureByGameObjectID.
    fn creature(&mut self, id: u32) -> u32;
    /// A creature's (the body bag's placeable id).
    fn creature_body_id(&mut self, creature: u32) -> u32;
    /// CClientExoApp::GetPlaceableByGameObjectID.
    fn placeable(&mut self, id: u32) -> u32;
    /// CSWCPlaceable::GetServerPlaceable.
    fn server_placeable(&mut self, placeable: u32) -> u32;
    /// The server placeable's.
    fn set_server_placeable_flag(&mut self, server: u32, value: u32);
    fn set_desired_fade_state(&mut self, object: u32, a: i32, b: i32, c: i32, d: i32);
    fn set_fade_state(&mut self, object: u32, state: i32);
    /// A creature's.
    fn set_creature_flag(&mut self, creature: u32, value: u32);
    /// CClientExoApp::GetModule: the module's (time into the ramp, seconds) and
    /// (the ramp's length), or none.
    fn module_ramp_times(&mut self) -> Option<[f32; 2]>;
    fn refresh_ambience(&mut self, object: u32);
    /// A placeable light's scalar deleting destructor.
    fn delete_light(&mut self, light: u32);
}

/// What SetWind asks of the scene's wind manager.
pub trait WindHost {
    fn set_global_wind(&mut self, wind: [f32; 3]);
    /// : the gust swings, in radians
    /// ([`wind_swing_radians`]) to the wind manager.
    fn set_wind_swings(&mut self, yaw_degrees: f32, pitch_degrees: f32);
}

/// `delta = to - from` (f32), `t * delta` (f32), `+ from` (f32): Vector::operator-=
/// operator* and operator* on the three components.
fn blend3(from: [f32; 3], to: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| {
        let delta = (to[i] as f64 - from[i] as f64) as f32;
        let scaled = (t as f64 * delta as f64) as f32;
        (scaled as f64 + from[i] as f64) as f32
    })
}

/// A fog distance: `(a - b) * t + b` in one x87 expression (no rounding between), stored as f32.
fn blend_range(a: f32, b: f32, t: f32) -> f32 {
    ((a as f64 - b as f64) * t as f64 + b as f64) as f32
}

fn shadow_opacity_f64(opacity: u8) -> f64 {
    opacity as f64 / 100.0
}

/// conversion of a swing: degrees times the double 0.01745329238474369
/// rounded once to f32.
pub fn wind_swing_radians(degrees: f32) -> f32 {
    (x87(degrees) as f64 * 0.017_453_292_384_743_69) as f32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub x: i32,
    pub y: i32,
}

/// An entry of the placeable lights: the placeable's id and its light.
/// The list can hold nulls; those are `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceableLight {
    pub id: i32,
    pub light: u32,
}

/// The value of a corpse slot nothing has used (0x7f000000, an invalid object id).
pub const NO_CORPSE: u32 = 0x7f00_0000;

#[derive(Clone, Debug, PartialEq)]
pub struct ClientArea {
    pub fog_range: [f32; 2],
    pub fog_colour: [f32; 3],
    pub night_fog: [f32; 2],
    pub day_fog: [f32; 2],
    pub wind_power: u8,
    pub flag_98: u8,
    /// : the area's day and night cycle is on.
    pub cycle: u32,
    /// : it is night (the lights in use are the night's).
    pub night: u32,
    /// : the shadow opacity, 0..100.
    pub shadow_opacity: u8,
    pub night_ambient: [f32; 3],
    pub night_diffuse: [f32; 3],
    pub night_fog_colour: [f32; 3],
    pub day_ambient: [f32; 3],
    pub day_diffuse: [f32; 3],
    pub day_fog_colour: [f32; 3],
    pub music_object: u32,
    pub sky_object: u32,
    pub shadowing_object: u32,
    /// : the lightning object.
    pub lightning_object: u32,
    pub ramp_to_day: u32,
    pub ramp_to_night: u32,
    pub transition_started: u32,
    pub settling: u32,
    pub rooms: Vec<Option<Room>>,
    pub sound_objects: Vec<u32>,
    /// : the seconds to the next lightning.
    pub lightning_wait: f32,
    pub weather_ramp: u32,
    pub weather_type: u8,
    pub placeable_lights: Vec<Option<PlaceableLight>>,
    /// : GetIsDark's last answer.
    pub dark: i32,
    /// : the room environment table (0x48 bytes an entry).
    pub environment_table: u32,
    pub corpses: [u32; 4],
    pub corpse_retire: u8,
    pub corpse_write: u8,
}

impl Default for ClientArea {
    fn default() -> Self {
        ClientArea {
            fog_range: [0.0; 2],
            fog_colour: [0.0; 3],
            night_fog: [0.0; 2],
            day_fog: [0.0; 2],
            wind_power: 0,
            flag_98: 0,
            cycle: 0,
            night: 0,
            shadow_opacity: 0,
            night_ambient: [0.0; 3],
            night_diffuse: [0.0; 3],
            night_fog_colour: [0.0; 3],
            day_ambient: [0.0; 3],
            day_diffuse: [0.0; 3],
            day_fog_colour: [0.0; 3],
            music_object: 0,
            sky_object: 0,
            shadowing_object: 0,
            lightning_object: 0,
            ramp_to_day: 0,
            ramp_to_night: 0,
            transition_started: 0,
            settling: 0,
            rooms: Vec::new(),
            sound_objects: Vec::new(),
            lightning_wait: 0.0,
            weather_ramp: 0,
            weather_type: 0,
            placeable_lights: Vec::new(),
            dark: 0,
            environment_table: 0,
            corpses: [NO_CORPSE; 4],
            corpse_retire: 0,
            corpse_write: 0,
        }
    }
}

/// GetIsDark's two thresholds and the
/// double 1.732 it scales them by.
pub const DARK_THRESHOLDS: [f32; 2] = [0.35, 0.5];
const SQRT3: f64 = 1.732;

impl ClientArea {
    pub fn is_object_corpse(&self, id: u32) -> bool {
        self.corpses.contains(&id)
    }

    pub fn room_at(&self, x: i32, y: i32) -> Option<usize> {
        self.rooms.iter().position(|r| matches!(r, Some(r) if r.x == x && r.y == y))
    }

    pub fn set_weather_type(&mut self, kind: u8) {
        self.weather_type = kind;
        self.weather_ramp = 6000;
    }

    pub fn clear_weather_type(&mut self) {
        self.weather_type = 0;
        self.weather_ramp = 6000;
    }

    pub fn sky_weather<H: AreaHost>(&self, host: &mut H, kind: u8) -> Option<Option<u32>> {
        if self.sky_object == 0 {
            return None;
        }
        let value = match kind {
            0 => Some(1),
            1 => Some(2),
            2 => Some(4),
            _ => None,
        };
        host.object_flag(self.sky_object, value.unwrap_or(0));
        Some(value)
    }

    /// CSWCArea::SetLightningDone: the shadow alpha back to the area's, the wait to the
    /// next flash 5 + (rand % 5000) / 1000 seconds, the lightning object told 0.
    pub fn set_lightning_done<H: AreaHost>(&mut self, host: &mut H) {
        let alpha = x87(host.lightning_shadow_alpha());
        host.set_shadow_alpha(alpha);
        let r = host.rand();
        // idiv: a C remainder (the sign of the dividend).
        let rem = r.wrapping_rem(5000);
        self.lightning_wait = (rem as f64 / 1000.0 + 5.0) as f32;
        if self.lightning_object != 0 {
            host.object_flag(self.lightning_object, 0);
        }
    }

    /// CSWCArea::UpdateShadowingLights.
    pub fn update_shadowing_lights<H: AreaHost>(&self, host: &mut H) {
        if self.shadowing_object == 0 {
            return;
        }
        let player = host.player_creature();
        if player != 0 {
            host.creature_light(player, 1);
        }
    }

    /// : with the cycle off the lights of the hour (the flag); with it on, the start of
    /// a dusk: the day's blend and the flag cleared, the ramp to the night's lights begun
    /// ([`ClientArea::ramp_lights`] carries it out).
    pub fn begin_dusk<H: AreaHost>(&mut self, host: &mut H) {
        if self.cycle == 0 {
            if self.night == 0 { self.set_day_lights(host) } else { self.set_night_lights(host) }
        } else {
            host.set_blend(DAY_BLEND);
            host.set_shadow_alpha(shadow_alpha(self.shadow_opacity));
            self.settling = 1;
            self.ramp_to_night = 1;
            self.ramp_to_day = 0;
            self.night = 0;
            self.update_shadowing_lights(host);
        }
    }

    /// : the same for a dawn: the night's blend and the flag set, the ramp to the day's
    /// lights begun.
    pub fn begin_dawn<H: AreaHost>(&mut self, host: &mut H) {
        if self.cycle == 0 {
            if self.night == 0 { self.set_day_lights(host) } else { self.set_night_lights(host) }
        } else {
            host.set_blend(0.0);
            host.set_shadow_alpha(shadow_alpha(self.shadow_opacity));
            self.settling = 1;
            self.ramp_to_day = 1;
            self.ramp_to_night = 0;
            self.night = 1;
            self.update_shadowing_lights(host);
        }
    }

    /// : the day's lights (or the night's, when the cycle is off and the flag says
    /// night): the blend 0.05, the shadow alpha, no ramp, the fog, ambient and diffuse.
    pub fn set_day_lights<H: AreaHost>(&mut self, host: &mut H) {
        if self.cycle == 0 && self.night != 0 {
            return self.set_night_lights(host);
        }
        host.set_blend(DAY_BLEND);
        host.set_shadow_alpha(shadow_alpha(self.shadow_opacity));
        self.settling = 1;
        self.ramp_to_day = 0;
        self.ramp_to_night = 0;
        self.night = 0;
        host.set_fog(x87(self.day_fog[0]), x87(self.day_fog[1]), self.day_fog_colour);
        host.set_sun_ambient(1, self.day_ambient);
        host.set_sun_diffuse(1, self.day_diffuse);
        self.update_shadowing_lights(host);
    }

    /// : the night's lights (or the day's, when the cycle is off and the flag says day).
    pub fn set_night_lights<H: AreaHost>(&mut self, host: &mut H) {
        if self.cycle == 0 && self.night == 0 {
            return self.set_day_lights(host);
        }
        host.set_blend(0.0);
        host.set_shadow_alpha(shadow_alpha(self.shadow_opacity));
        self.settling = 1;
        self.ramp_to_day = 0;
        self.ramp_to_night = 0;
        self.night = 1;
        host.set_fog(x87(self.night_fog[0]), x87(self.night_fog[1]), self.night_fog_colour);
        host.set_sun_ambient(1, self.night_ambient);
        host.set_sun_diffuse(1, self.night_diffuse);
        self.update_shadowing_lights(host);
    }

    /// : the lights reset to black ambient and white diffuse in both sets, the
    /// byte cleared, then the lights of the current hour.
    pub fn reset_lights<H: AreaHost>(&mut self, host: &mut H) {
        self.flag_98 = 0;
        self.night_ambient = [0.0; 3];
        self.day_ambient = self.night_ambient;
        self.night_diffuse = [1.0; 3];
        self.day_diffuse = self.night_diffuse;
        if self.night != 0 { self.set_night_lights(host) } else { self.set_day_lights(host) }
    }

    pub fn set_fog_distance<H: AreaHost>(&mut self, host: &mut H, near: f32, far: f32, colour: [f32; 3]) -> bool {
        if self.sky_object == 0 {
            return false;
        }
        host.fog_object_range(self.sky_object, x87(near), x87(far));
        self.fog_range = [x87(near), x87(far)];
        self.set_fog_colour(host, colour);
        true
    }

    pub fn set_fog_colour<H: AreaHost>(&mut self, host: &mut H, colour: [f32; 3]) -> bool {
        if self.sky_object == 0 {
            return false;
        }
        host.fog_object_colour(self.sky_object, colour);
        host.set_clear_colour(&format_f3(colour));
        self.fog_colour = colour;
        true
    }

    pub fn set_sun_diffuse<H: AreaHost>(&self, host: &mut H, on: i32, colour: [f32; 3]) -> bool {
        if self.shadowing_object == 0 {
            return false;
        }
        if on == 0 {
            host.object_flag(self.shadowing_object, 0);
            return true;
        }
        host.control_part(&format!("sun gidy_sun_diff color {}", format_f3(colour)));
        true
    }

    pub fn set_sun_ambient<H: AreaHost>(&self, host: &mut H, _on: i32, colour: [f32; 3]) -> bool {
        if self.sky_object == 0 {
            return false;
        }
        host.control_part(&format!("sun gidy_sun_amb color {}", format_f3(colour)));
        true
    }

    pub fn set_wind<H: WindHost>(&mut self, host: &mut H, power: u8) -> bool {
        let (scale, yaw, pitch) = match power {
            0 => (0.0f32, 0.0f32, 0.0f32),
            1 => (1.0, 100.0, 3.0),
            2 => (2.0, 150.0, 5.0),
            _ => return false,
        };
        let direction = crate::combat_fx::normalize([1.0, 1.0, 0.0]);
        // vectorComponentMult: each component times the scale, rounded once.
        let wind = direction.map(|d| (scale as f64 * d as f64) as f32);
        host.set_global_wind(wind.map(x87));
        host.set_wind_swings(yaw, pitch);
        self.wind_power = power;
        true
    }

    /// - while `d > t` (or either is NaN) the lights are the blend of the two sets at `t / d`
    /// (a float) in f32 steps (`delta = to - from`, `t * delta`, `+ from`); the fog range in
    /// x87 (`(a - b) * t + b`, no rounding between); the global blend moves 0 to 0.05 or 0.05
    /// to 0
    /// - at `d <= t` the target set is taken whole (the ramp to the day's from the day's fog
    /// range, the ramp to the night's from the fog range now /, as the engine
    /// does), the blend and shadow alpha are set, the ramp flag and the started flag clear
    /// the shadowing lights are updated and the night flag set for the target
    /// - from half way (`t >= d / 2`) the night flag flips once to the target's value
    /// and while the ramp runs the shadow alpha dips to nothing and comes back
    /// - then the ambient and diffuse commands, the fog range and colour to the sky object, the
    /// clear colour, the sound objects' time of day and the ambience refresh.
    pub fn ramp_lights<H: AreaHost>(&mut self, host: &mut H) {
        if self.ramp_to_day == 0 && self.ramp_to_night == 0 {
            return;
        }
        let Some([elapsed, length]) = host.module_ramp_times() else { return };
        let (t, d) = (x87(elapsed), x87(length));
        // The empty loops over width x height tiles the engine runs once, when the ramp
        // starts, do nothing; the started flag is what they leave.
        if self.transition_started == 0 {
            self.transition_started = 1;
        }
        let opacity = shadow_alpha(self.shadow_opacity);
        let (amb, diff, fog_colour, near, far);
        // `d > t`, or unordered (fcompp's parity test).
        let running = d > t || d.is_nan() || t.is_nan();
        if self.ramp_to_day != 0 {
            if running {
                let f = (t as f64 / d as f64) as f32;
                host.set_blend(((f as f64 * 0.050_000_000_745_058_06) + 0.0) as f32);
                amb = blend3(self.night_ambient, self.day_ambient, f);
                diff = blend3(self.night_diffuse, self.day_diffuse, f);
                fog_colour = blend3(self.night_fog_colour, self.day_fog_colour, f);
                near = blend_range(self.day_fog[0], self.night_fog[0], f);
                far = blend_range(self.day_fog[1], self.night_fog[1], f);
            } else {
                host.set_blend(DAY_BLEND);
                host.set_shadow_alpha(opacity);
                self.transition_started = 0;
                self.ramp_to_day = 0;
                amb = self.day_ambient;
                diff = self.day_diffuse;
                fog_colour = self.day_fog_colour;
                near = x87(self.day_fog[0]);
                far = x87(self.day_fog[1]);
                self.update_shadowing_lights(host);
                self.night = 0;
            }
        } else if running {
            let f = (t as f64 / d as f64) as f32;
            host.set_blend(((f as f64 * -0.050_000_000_745_058_06) + 0.050_000_000_745_058_06) as f32);
            amb = blend3(self.day_ambient, self.night_ambient, f);
            diff = blend3(self.day_diffuse, self.night_diffuse, f);
            fog_colour = blend3(self.day_fog_colour, self.night_fog_colour, f);
            near = blend_range(self.night_fog[0], self.day_fog[0], f);
            far = blend_range(self.night_fog[1], self.day_fog[1], f);
        } else {
            host.set_blend(0.0);
            host.set_shadow_alpha(opacity);
            self.transition_started = 0;
            self.ramp_to_night = 0;
            amb = self.night_ambient;
            diff = self.night_diffuse;
            fog_colour = self.night_fog_colour;
            near = x87(self.fog_range[0]);
            far = x87(self.fog_range[1]);
            self.update_shadowing_lights(host);
            self.night = 1;
        }
        // From half way, once: the night flag takes the ramp's target. (`t >= d / 2`, false for NaN.)
        let half = d as f64 / 2.0;
        if t as f64 >= half && self.settling != 0 {
            if self.ramp_to_night != 0 {
                self.night = 1;
            } else if self.ramp_to_day != 0 {
                self.night = 0;
            }
            self.update_shadowing_lights(host);
            self.settling = 0;
        }
        // While the ramp runs (`d > t`, ordered) the shadow alpha dips: down before the flip
        // (the settling flag still set), back up after it.
        if d > t {
            let a = shadow_opacity_f64(self.shadow_opacity);
            let ratio = t as f64 / half;
            if self.settling != 0 {
                host.set_shadow_alpha((a + ratio * -a) as f32);
            } else {
                host.set_shadow_alpha(((ratio - 1.0) * a + 0.0) as f32);
            }
        }
        host.control_part(&format!("sun gidy_sun_amb color {}", format_f3(amb)));
        host.control_part(&format!("sun gidy_sun_diff color {}", format_f3(diff)));
        self.fog_range = [x87(near), x87(far)];
        host.fog_object_range(self.sky_object, near, far);
        host.fog_object_colour(self.sky_object, fog_colour);
        host.set_clear_colour(&format_f3(fog_colour));
        self.update_sounds_time_of_day(host);
        host.refresh_ambience(self.music_object);
    }

    /// : every sound object of the area has its time of day updated.
    pub fn update_sounds_time_of_day<H: AreaHost>(&self, host: &mut H) {
        for &id in &self.sound_objects {
            let sound = host.sound_object(id);
            if sound != 0 {
                host.sound_object_update_time_of_day(sound);
            }
        }
    }

    /// CSWCArea::GetIsDark: the player's creature light is asked for (and not used)
    /// the vector the engine tests is (1, 1, 1) whatever the light was, so the answer is
    /// decided by the sum of squares 3.0 against the two thresholds (each times 1.732, squared
    /// every step rounded to f32): below the first, dark; above the second, not; between, as
    /// before.
    pub fn get_is_dark<H: AreaHost>(&mut self, host: &mut H, thresholds: [f32; 2]) -> i32 {
        if self.sky_object == 0 {
            return 0;
        }
        let player = host.player_creature();
        if player != 0 {
            host.creature_light(player, 0);
        }
        let sum = 3.0f32;
        let square = |t: f32| {
            let scaled = (x87(t) as f64 * SQRT3) as f32;
            (scaled as f64 * scaled as f64) as f32
        };
        // fcompp + test ah,1 (C0: below, or unordered): the first square under the sum (or NaN)
        // goes on to the second test; otherwise it is dark.
        let first = square(thresholds[0]);
        let answer = if !(first.is_nan() || first < sum) {
            1
        } else {
            let second = square(thresholds[1]);
            // test ah,0x41 / jp: exactly one of (less, equal) set -> the second square is <= the
            // sum -> 0; none set, or both (unordered) -> keep.
            let (less, equal) = (second < sum, second == sum);
            if less != equal { 0 } else { self.dark }
        };
        self.dark = answer;
        answer
    }

    pub fn environment_entry(&self, index: i32) -> u32 {
        if index == -1 { 0 } else { (index as u32).wrapping_mul(0x48).wrapping_add(self.environment_table) }
    }

    pub fn is_corpse_body<H: AreaHost>(&self, host: &mut H, id: i32) -> bool {
        for i in 0..4 {
            let creature = host.creature(self.corpses[i]);
            if creature != 0 && host.creature_body_id(creature) as i32 == id {
                return true;
            }
        }
        false
    }

    pub fn record_corpse<H: AreaHost>(&mut self, host: &mut H, id: u32) {
        self.corpses[self.corpse_write as usize & 3] = id;
        self.corpse_write = self.corpse_write.wrapping_add(1);
        if self.corpse_write >= 4 {
            self.corpse_write = 0;
        }
        if self.corpse_retire != self.corpse_write {
            return;
        }
        let creature = host.creature(self.corpses[self.corpse_retire as usize & 3]);
        if creature != 0 {
            let body = host.creature_body_id(creature);
            let placeable = host.placeable(body);
            if placeable != 0 {
                let server = host.server_placeable(placeable);
                if server != 0 {
                    host.set_server_placeable_flag(server, 1);
                }
                host.set_desired_fade_state(placeable, 1, 0, 0, 0);
            }
            host.set_fade_state(creature, 1);
            host.set_desired_fade_state(creature, 0, 1, 45000, 1000);
            host.set_creature_flag(creature, 1);
        }
        self.corpses[self.corpse_retire as usize & 3] = NO_CORPSE;
        self.corpse_retire = self.corpse_retire.wrapping_add(1);
        if self.corpse_retire >= 4 {
            self.corpse_retire = 0;
        }
    }

    pub fn placeable_object_light(&self, id: i32) -> u32 {
        match self.placeable_lights.iter().flatten().find(|l| l.id == id) {
            Some(l) => l.light,
            None => 0,
        }
    }

    pub fn remove_placeable_object_light<H: AreaHost>(&mut self, host: &mut H, id: i32, delete: bool) {
        let Some(at) = self.placeable_lights.iter().position(|l| matches!(l, Some(l) if l.id == id)) else {
            return;
        };
        let entry = self.placeable_lights[at].expect("found");
        if delete && entry.light != 0 {
            host.delete_light(entry.light);
        }
        self.placeable_lights.remove(at);
    }
}

/// "%f %f %f" of three f32 as the doubles the engine pushes: six decimals each.
pub fn format_f3(v: [f32; 3]) -> String {
    format!("{} {} {}", format_f(v[0]), format_f(v[1]), format_f(v[2]))
}

/// The CRT's `%f` of a double that was an f32: six decimals; NaN and the infinities as the CRT
/// prints them.
pub fn format_f(v: f32) -> String {
    format_double(v as f64)
}

/// `%f` of a double: six decimals; the infinities and NaNs as the Visual C runtime prints
/// them (`1.#INF00`, `-1.#IND00` for the default NaN, `1.#QNAN0`).
pub fn format_double(d: f64) -> String {
    if d.is_nan() {
        let bits = d.to_bits();
        let negative = bits >> 63 != 0;
        return match (negative, bits & 0x000f_ffff_ffff_ffff) {
            (true, 0x0008_0000_0000_0000) => "-1.#IND00".to_string(),
            (true, _) => "-1.#QNAN0".to_string(),
            _ => "1.#QNAN0".to_string(),
        };
    }
    if d.is_infinite() {
        return if d < 0.0 { "-1.#INF00".to_string() } else { "1.#INF00".to_string() };
    }
    format!("{d:.6}")
}

impl ClientArea {
    /// The area as LoadArea leaves its two sets of lights: the day's from the.are's
    /// Sun* fields, the night's from its Moon* fields (what [`crate::area::Lighting::active`]
    /// picks between), the cycle off and the flag IsNight. The tests pin that the lights the
    /// game's / hand out are `active`'s.
    pub fn with_lighting(l: &crate::area::Lighting) -> ClientArea {
        ClientArea {
            day_fog: [l.sun_fog_near, l.sun_fog_far],
            day_fog_colour: l.sun_fog_colour,
            day_ambient: l.sun_ambient,
            day_diffuse: l.sun_diffuse,
            night_fog: [l.moon_fog_near, l.moon_fog_far],
            night_fog_colour: l.moon_fog_colour,
            night_ambient: l.moon_ambient,
            night_diffuse: l.moon_diffuse,
            night: l.is_night as u32,
            shadow_opacity: l.shadow_opacity,
            ..ClientArea::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[derive(Default)]
    struct Calls(Vec<String>, u32, u32);

    impl AreaHost for Calls {
        fn set_blend(&mut self, v: f32) {
            self.1 = v.to_bits();
        }
        fn set_shadow_alpha(&mut self, v: f32) {
            self.2 = v.to_bits();
        }
        fn lightning_shadow_alpha(&mut self) -> f32 {
            0.0
        }
        fn set_fog(&mut self, near: f32, far: f32, c: [f32; 3]) {
            self.0.push(format!("fog {near} {far} {c:?}"));
        }
        fn set_sun_diffuse(&mut self, on: i32, c: [f32; 3]) {
            self.0.push(format!("diffuse {on} {c:?}"));
        }
        fn set_sun_ambient(&mut self, on: i32, c: [f32; 3]) {
            self.0.push(format!("ambient {on} {c:?}"));
        }
        fn player_creature(&mut self) -> u32 {
            self.0.push("player".into());
            7
        }
        fn creature_light(&mut self, c: u32, w: i32) {
            self.0.push(format!("light {c} {w}"));
        }
        fn rand(&mut self) -> i32 {
            0
        }
        fn object_flag(&mut self, o: u32, v: u32) {
            self.0.push(format!("flag {o} {v}"));
        }
        fn fog_object_range(&mut self, _: u32, _: f32, _: f32) {}
        fn fog_object_colour(&mut self, _: u32, _: [f32; 3]) {}
        fn set_clear_colour(&mut self, t: &str) {
            self.0.push(format!("clear {t}"));
        }
        fn control_part(&mut self, t: &str) {
            self.0.push(format!("part {t}"));
        }
        fn sound_object(&mut self, _: u32) -> u32 {
            0
        }
        fn sound_object_update_time_of_day(&mut self, _: u32) {}
        fn creature(&mut self, _: u32) -> u32 {
            0
        }
        fn creature_body_id(&mut self, _: u32) -> u32 {
            0
        }
        fn placeable(&mut self, _: u32) -> u32 {
            0
        }
        fn server_placeable(&mut self, _: u32) -> u32 {
            0
        }
        fn set_server_placeable_flag(&mut self, _: u32, _: u32) {}
        fn set_desired_fade_state(&mut self, _: u32, _: i32, _: i32, _: i32, _: i32) {}
        fn set_fade_state(&mut self, _: u32, _: i32) {}
        fn set_creature_flag(&mut self, _: u32, _: u32) {}
        fn delete_light(&mut self, _: u32) {}
        fn module_ramp_times(&mut self) -> Option<[f32; 2]> {
            None
        }
        fn refresh_ambience(&mut self, _: u32) {}
    }

    impl WindHost for Calls {
        fn set_global_wind(&mut self, w: [f32; 3]) {
            self.0.push(format!("wind {w:?}"));
        }
        fn set_wind_swings(&mut self, y: f32, p: f32) {
            self.0.push(format!("swings {y} {p}"));
        }
    }

    #[test]
    fn the_day_lights_go_out_in_order() {
        let mut a = ClientArea {
            day_fog: [10.0, 90.0],
            day_fog_colour: [0.1, 0.2, 0.3],
            day_ambient: [0.4, 0.5, 0.6],
            day_diffuse: [0.7, 0.8, 0.9],
            shadow_opacity: 50,
            shadowing_object: 1,
            night: 1,
            cycle: 1,
            ..ClientArea::default()
        };
        let mut h = Calls::default();
        // With the cycle on, the flag does not turn the day lights into the night's.
        a.set_day_lights(&mut h);
        assert_eq!(h.0, ["fog 10 90 [0.1, 0.2, 0.3]", "ambient 1 [0.4, 0.5, 0.6]", "diffuse 1 [0.7, 0.8, 0.9]", "player", "light 7 1"]);
        assert_eq!((f32::from_bits(h.1), f32::from_bits(h.2)), (0.05, 0.5));
        assert_eq!((a.night, a.settling, a.ramp_to_night, a.ramp_to_day), (0, 1, 0, 0));
    }

    #[test]
    fn with_the_cycle_off_the_flag_picks_the_lights() {
        let l = crate::area::Lighting {
            sun_ambient: [0.1, 0.1, 0.1],
            moon_ambient: [0.2, 0.2, 0.2],
            sun_fog_near: 5.0,
            moon_fog_near: 6.0,
            is_night: true,
            ..Default::default()
        };
        for entry in 0..4 {
            let mut a = ClientArea::with_lighting(&l);
            let mut h = Calls::default();
            match entry {
                0 => a.set_day_lights(&mut h),
                1 => a.set_night_lights(&mut h),
                2 => a.begin_dusk(&mut h),
                _ => a.begin_dawn(&mut h),
            }
            assert!(h.0[0].starts_with("fog 6 "), "entry {entry}: {:?}", h.0);
            assert_eq!(h.1, 0, "the night's blend");
            assert_eq!(a.night, 1);
        }
    }

    /// The lights the engine hands out are the ones Lighting::active describes.
    #[test]
    fn the_lights_are_what_lighting_active_says() {
        for night in [false, true] {
            let l = crate::area::Lighting {
                sun_ambient: [0.1, 0.2, 0.3],
                sun_diffuse: [0.3, 0.2, 0.1],
                sun_fog_near: 4.0,
                sun_fog_far: 40.0,
                sun_fog_colour: [0.5, 0.5, 0.6],
                moon_ambient: [0.01, 0.02, 0.03],
                moon_diffuse: [0.03, 0.02, 0.01],
                moon_fog_near: 8.0,
                moon_fog_far: 80.0,
                moon_fog_colour: [0.0, 0.0, 0.1],
                is_night: night,
                ..Default::default()
            };
            let active = l.active();
            let mut a = ClientArea::with_lighting(&l);
            let mut h = Calls::default();
            a.set_day_lights(&mut h);
            assert_eq!(
                h.0,
                [
                    format!("fog {} {} {:?}", active.fog_near, active.fog_far, active.fog_colour),
                    format!("ambient 1 {:?}", active.ambient),
                    format!("diffuse 1 {:?}", active.diffuse),
                ]
            );
            // The reset leaves black ambient and white diffuse in both sets.
            let mut a = ClientArea::with_lighting(&l);
            let mut h = Calls::default();
            a.reset_lights(&mut h);
            assert!(h.0.contains(&"ambient 1 [0.0, 0.0, 0.0]".to_string()) && h.0.contains(&"diffuse 1 [1.0, 1.0, 1.0]".to_string()));
        }
    }

    /// GetIsDark with the game's thresholds: the tested vector is (1, 1, 1) whatever the
    /// player's light, so the sum of squares is 3 and both thresholds' scaled squares (0.3675
    /// 0.75) are under it: the answer is 0 and the stored value is overwritten.
    #[test]
    fn get_is_dark_is_zero_with_expected_thresholds() {
        let mut a = ClientArea { sky_object: 1, dark: 5, ..ClientArea::default() };
        let mut h = Calls::default();
        assert_eq!(a.get_is_dark(&mut h, DARK_THRESHOLDS), 0);
        assert_eq!(a.dark, 0);
        assert_eq!(h.0, ["player", "light 7 0"]);
        // A second threshold whose square passes 3 keeps the last answer; a first one that does is dark.
        a.dark = 5;
        assert_eq!(a.get_is_dark(&mut Calls::default(), [0.35, 1.9]), 5);
        assert_eq!(a.get_is_dark(&mut Calls::default(), [1.8, 1.9]), 1);
        // Without the sky object nothing is asked and nothing is stored.
        let mut a = ClientArea { dark: 5, ..ClientArea::default() };
        let mut h = Calls::default();
        assert_eq!(a.get_is_dark(&mut h, DARK_THRESHOLDS), 0);
        assert_eq!((a.dark, h.0.len()), (5, 0));
    }

    /// : the fourth death catches the retire slot: the first corpse is let go.
    #[test]
    fn the_corpse_ring_retires_the_oldest_when_it_wraps() {
        let mut a = ClientArea::default();
        let mut h = Calls::default();
        for id in 1..=3 {
            a.record_corpse(&mut h, id);
            assert_eq!(a.corpse_retire, 0);
        }
        assert_eq!(a.corpses, [1, 2, 3, NO_CORPSE]);
        a.record_corpse(&mut h, 4);
        // The write index wrapped to 0 = the retire index: slot 0 is emptied and retire moves on.
        assert_eq!((a.corpse_write, a.corpse_retire, a.corpses[0]), (0, 1, NO_CORPSE));
        assert!(a.is_object_corpse(4) && !a.is_object_corpse(1));
    }

    #[test]
    fn the_wind_goes_out_by_power() {
        let d = 0.707_106_77f32;
        let mut a = ClientArea::default();
        let mut h = Calls::default();
        assert!(a.set_wind(&mut h, 1));
        assert!(a.set_wind(&mut h, 2));
        assert!(a.set_wind(&mut h, 0));
        assert!(!a.set_wind(&mut h, 3));
        assert_eq!(h.0, [format!("wind {:?}", [d, d, 0.0]), "swings 100 3".into(), format!("wind {:?}", [2.0 * d, 2.0 * d, 0.0]), "swings 150 5".into(), "wind [0.0, 0.0, 0.0]".into(), "swings 0 0".into()]);
        assert_eq!(a.wind_power, 0);
        assert_eq!(wind_swing_radians(100.0).to_bits(), ((100.0f64 * 0.01745329238474369) as f32).to_bits());
    }

    #[test]
    fn the_sun_commands_are_expected_strings() {
        let a = ClientArea { sky_object: 1, shadowing_object: 1, ..ClientArea::default() };
        let mut h = Calls::default();
        assert!(a.set_sun_diffuse(&mut h, 1, [0.25, 1.0, 0.0]));
        assert!(a.set_sun_ambient(&mut h, 0, [0.5, 0.0, 2.0]));
        assert_eq!(h.0, ["part sun gidy_sun_diff color 0.250000 1.000000 0.000000", "part sun gidy_sun_amb color 0.500000 0.000000 2.000000"]);
        // A zero flag tells the shadowing object 0 instead.
        let mut h = Calls::default();
        assert!(a.set_sun_diffuse(&mut h, 0, [1.0; 3]));
        assert_eq!(h.0, ["flag 1 0"]);
    }

    #[test]
    fn the_placeable_lights_are_found_and_removed_by_id() {
        let mut a = ClientArea {
            placeable_lights: vec![Some(PlaceableLight { id: 3, light: 0x30 }), None, Some(PlaceableLight { id: 5, light: 0 })],
            ..ClientArea::default()
        };
        assert_eq!(a.placeable_object_light(3), 0x30);
        assert_eq!(a.placeable_object_light(4), 0);
        a.remove_placeable_object_light(&mut Calls::default(), 3, true);
        assert_eq!(a.placeable_lights.len(), 2);
        assert_eq!(a.placeable_object_light(5), 0);
    }
}
