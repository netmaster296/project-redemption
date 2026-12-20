//! The programmatic ranges of CSWCVisualEffectOnObject (visualeffects.2da ProgFX_* columns), the
//! ones vfx.rs does not draw: the apply, the per-frame update and the removal of each range
//! . vfx.rs keeps the slots, the timers
//! and the models; the code in a range is what these functions are given.

/// The calls a range makes on its target object.
pub trait Target {
    fn hilite(&mut self, colour: [f32; 3], slot: u8, flag: u32);
    /// dispatch table (CSWCObject::UnHilite): the slot.
    fn unhilite(&mut self, slot: u8);
    fn set_alpha(&mut self, alpha: f32);
    fn set_env_map(&mut self, name: &str) {
        let _ = name;
    }
    fn restore_env_map(&mut self) {}
    fn restore_texture(&mut self) {}
    fn unload_model(&mut self) {}
    fn set_distortion(&mut self, on: bool) {
        let _ = on;
    }
}

/// The slot every range highlights with.
pub const HILITE_SLOT: u8 = 3;

/// A CSWCVisualEffectOnObject's fields the ranges use (offsets from the object).
#[derive(Clone, Debug, PartialEq)]
pub struct Fx {
    pub colours: [[f32; 3]; 2],
    /// : the colour it shows now.
    pub colour: [f32; 3],
    /// : the programmatic phase's timer, ms.
    pub timer: u32,
    /// : the pulse's phase (a byte).
    pub phase: u8,
    pub alpha: f32,
    pub base_alpha: f32,
    pub priority: u8,
    pub vision: u32,
    pub dynamic: bool,
    /// and : the camera's value and its mode's held float, as the 1500 range found
    /// them (floats).
    pub camera_value: f32,
    pub camera_held: f32,
}

impl Default for Fx {
    fn default() -> Fx {
        Fx { colours: [[0.0; 3]; 2], colour: [0.0; 3], timer: 0, phase: 0, alpha: 0.0, base_alpha: 0.0, priority: 0, vision: 0, dynamic: false, camera_value: 0.0, camera_held: 0.0 }
    }
}

/// The 200-299 colours: solid colours 200-205 (red, green, blue, magenta, yellow
/// white) shown on slot 3; the priority is set to 0x14 for any code in the range, even one
/// without a colour (the function sets it before its switch).
pub fn colour_200(code: u16) -> Option<[f32; 3]> {
    Some(match code {
        200 => [1.0, 0.0, 0.0],
        201 => [0.0, 1.0, 0.0],
        202 => [0.0, 0.0, 1.0],
        203 => [1.0, 0.0, 1.0],
        204 => [1.0, 1.0, 0.0],
        205 => [1.0, 1.0, 1.0],
        _ => return None,
    })
}

/// The 500-599 colour pairs: 500 red and white, 501 blue and white; the others
/// leave the fields as they are.
pub fn colours_500(code: u16) -> Option<[[f32; 3]; 2]> {
    match code {
        500 => Some([[1.0, 0.0, 0.0], [1.0, 1.0, 1.0]]),
        501 => Some([[0.0, 0.0, 1.0], [1.0, 1.0, 1.0]]),
        _ => None,
    }
}

/// (the 400-range load): 400, 402 and 403 start at alpha 0.5. It answers 1.
pub fn starts_dimmed_400(code: u16) -> bool {
    code == 400 || (code.wrapping_sub(400) > 1 && code.wrapping_sub(400) < 4)
}

fn vscale(f: f32, v: [f32; 3]) -> [f32; 3] {
    // operator*: the float times each component, stored as a float.
    v.map(|c| (f64::from(f) * f64::from(c)) as f32)
}

fn vsum(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    // operator*: the sum of two vectors, each component a float.
    [0, 1, 2].map(|i| (f64::from(a[i]) + f64::from(b[i])) as f32)
}

impl Fx {
    /// : the priority 0x14 and a solid colour on slot 3 (no colour, nothing). Nothing
    /// at all when the target is gone.
    pub fn apply_200(&mut self, code: u16, target: Option<&mut dyn Target>) {
        let Some(t) = target else { return };
        self.priority = 0x14;
        if let Some(c) = colour_200(code) {
            t.hilite(c, HILITE_SLOT, 1);
        }
    }

    /// : the two colours of 500 and 501.
    pub fn apply_500(&mut self, code: u16) {
        if let Some(c) = colours_500(code) {
            self.colours = c;
        }
    }

    pub fn update_500(&mut self, target: Option<&mut dyn Target>, ms: u32) {
        let Some(t) = target else { return };
        if self.timer > 1000 {
            self.timer -= 1000;
            self.phase = (self.phase == 0) as u8;
        }
        let timer = f64::from(self.timer);
        let towards = (timer / 1000.0) as f32;
        let away = (1.0 - timer / 1000.0) as f32;
        let [a, b] = self.colours;
        self.colour = if self.phase == 0 { vsum(vscale(away, a), vscale(towards, b)) } else { vsum(vscale(towards, a), vscale(away, b)) };
        t.hilite(self.colour, HILITE_SLOT, 1);
        self.timer = self.timer.wrapping_add(ms);
    }

    /// : the priority 1 and, by code, the start: 400 shows the starting alpha
    /// and keeps it; 401 and 404 restart the phase; 402 and 403 as 400 with a highlight, bluish
    /// white-blue (0.25, 0.25, 1) and violet (0.5, 0, 1).
    pub fn apply_400(&mut self, code: u16, target: Option<&mut dyn Target>) {
        let Some(t) = target else { return };
        self.priority = 1;
        match code {
            400 => {
                t.set_alpha(self.base_alpha);
                self.alpha = self.base_alpha;
            }
            401 | 404 => self.phase = 0,
            402 => {
                t.set_alpha(self.base_alpha);
                self.alpha = self.base_alpha;
                t.hilite([0.25, 0.25, 1.0], HILITE_SLOT, 1);
            }
            403 => {
                t.set_alpha(self.base_alpha);
                self.alpha = self.base_alpha;
                t.hilite([0.5, 0.0, 1.0], HILITE_SLOT, 1);
            }
            _ => {}
        }
    }

    pub fn update_400(&mut self, code: u16, target: Option<&mut dyn Target>, ms: u32) {
        let Some(t) = target else { return };
        if code != 401 && code != 404 {
            return;
        }
        let long = code == 401;
        let period = if long { 6000 } else { 1000 };
        if self.timer >= period {
            self.phase = self.phase.wrapping_add((self.timer / period) as u8) & 3;
            self.timer %= period;
            if !long {
                if self.phase == 1 {
                    self.phase = 2;
                } else if self.phase == 3 {
                    self.phase = 0;
                }
            }
        }
        let timer = f64::from(self.timer);
        self.alpha = match (self.phase.min(4), long) {
            (0, true) => {
                let a = (1.0 - timer / 6000.0) as f32;
                if a < 0.0 { 0.0 } else { a }
            }
            (0, false) => {
                let a = (1.0 - ((timer / 1000.0) * 0.5 + 0.200_000_002_980_232_24)) as f32;
                if f64::from(a) < f64::from(0.3_f32) { f32::from_bits(0x3e99_999a) } else { a }
            }
            (1, true) => 0.0,
            (1, false) => f32::from_bits(0x3e99_999a),
            (2, true) => {
                let a = (timer / 6000.0) as f32;
                if a > 1.0 { 1.0 } else { a }
            }
            (2, false) => {
                let a = ((timer / 1000.0) * 0.5 + f64::from(0.3_f32)) as f32;
                if f64::from(a) > 0.800_000_011_920_929 { f32::from_bits(0x3f4c_cccd) } else { a }
            }
            (3, true) => 1.0,
            (3, false) => f32::from_bits(0x3f4c_cccd),
            // A phase above 3 (the byte is never masked unless the timer wrapped): the jump table
            // is skipped and the alpha stays.
            _ => self.alpha,
        };
        t.set_alpha(self.alpha);
        self.timer = self.timer.wrapping_add(ms);
    }
}

/// : the highlight
/// of slot 3 off.
pub fn remove_unhilite(target: Option<&mut dyn Target>) {
    if let Some(t) = target {
        t.unhilite(HILITE_SLOT);
    }
}

/// (400-range removal; `code - 400` below 5): 402 and 403 take the highlight off
/// then every one of 400-404 puts the alpha back to 1.
pub fn remove_400(code: u16, target: Option<&mut dyn Target>) {
    let Some(t) = target else { return };
    match code.wrapping_sub(400) {
        2 | 3 => {
            t.unhilite(HILITE_SLOT);
            t.set_alpha(1.0);
        }
        0 | 1 | 4 => t.set_alpha(1.0),
        _ => {}
    }
}

/// ApplyEnvironmentMap: the texture `vdu_envmap%03u` of the code minus 100, set as
/// the object's environment map (CSWCObject::SetEnvMap on, not remembered).
pub fn env_map_name(code: u16) -> String {
    format!("vdu_envmap{:03}", code.wrapping_sub(100))
}

pub trait Camera {
    fn get(&mut self) -> f32;
    fn move_to(&mut self, value: f32, seconds: f32, flag: i32);
    fn stop(&mut self, flag: i32);
    fn set(&mut self, value: f32);
    /// The current mode (-1) when it is of type 0x106a: its float and its int.
    fn mode(&mut self) -> Option<&mut dyn Mode>;
}

/// The 0x106a camera mode's two fields the 1500 range uses.
pub trait Mode {
    fn held(&self) -> f32;
    fn set_held(&mut self, v: f32);
    fn set_lock(&mut self, v: i32);
}

/// The 1500 range's constants: the zoom it moves to (135.0), over 0.75 s, then the 4750 ms
/// (0x128e) the effect keeps running; the update lets the move go at 4000 ms.
pub const CAMERA_TARGET: f32 = 135.0;
pub const CAMERA_SECONDS: f32 = 0.75;
pub const CAMERA_TIMER_MS: u32 = 0x128e;

/// Who the effect is on, as the 1500 range compares it: the player's creature and the effect's
/// object, each by id (+4); `None` when not found (CClientExoApp::GetPlayerCreature
#[derive(Clone, Copy, Debug)]
pub struct Who {
    pub player: Option<u32>,
    pub object: Option<u32>,
}

impl Who {
    fn both(&self) -> Option<(u32, u32)> {
        Some((self.player?, self.object?))
    }
}

impl Fx {
    pub fn apply_1500(&mut self, code: u16, who: Who, camera: Option<&mut dyn Camera>) {
        let Some((p, o)) = who.both() else { return };
        let Some(c) = camera else { return };
        if p != o || code != 1500 {
            return;
        }
        self.camera_value = c.get();
        if let Some(m) = c.mode() {
            self.camera_held = m.held();
            m.set_lock(1);
        }
        c.move_to(CAMERA_TARGET, CAMERA_SECONDS, 0);
        self.phase = 0;
        self.timer = CAMERA_TIMER_MS;
    }

    /// (1500-1599 removal, `force` its second argument: 1 from the update when the
    /// player is gone or the effect is on someone else): stops the move, puts the value back
    /// gives the mode its held float and unlocks it.
    pub fn remove_1500(&mut self, code: u16, who: Who, force: bool, camera: Option<&mut dyn Camera>) {
        let Some((p, o)) = who.both() else { return };
        if !force && p != o {
            return;
        }
        let Some(c) = camera else { return };
        if code != 1500 {
            return;
        }
        c.stop(0);
        c.set(self.camera_value);
        if let Some(m) = c.mode() {
            m.set_held(self.camera_held);
            m.set_lock(0);
        }
    }

    pub fn update_1500(&mut self, code: u16, who: Who, paused_by_combat: bool, mut camera: Option<&mut dyn Camera>) {
        match who.both() {
            Some((p, o)) if p == o && !paused_by_combat => {}
            _ => return self.remove_1500(code, who, true, camera),
        }
        if self.phase == 0
            && let Some(c) = camera.as_mut()
            && f64::from(self.timer) <= 4000.0
        {
            if code == 1500 {
                c.stop(0);
                c.move_to(self.camera_value, (f64::from(self.timer) / 1000.0) as f32, 0);
            }
            self.phase = 1;
        }
    }
}

pub fn apply_env_map(code: u16, target: Option<&mut dyn Target>) {
    if let Some(t) = target {
        t.set_env_map(&env_map_name(code));
    }
}

pub fn remove_env_map(target: Option<&mut dyn Target>) {
    if let Some(t) = target {
        t.restore_env_map();
        t.restore_texture();
    }
}

pub fn apply_700(violence: u8, target: Option<&mut dyn Target>) {
    if violence > 1
        && let Some(t) = target
    {
        t.unload_model();
    }
}

/// (1800 only; the other codes of 1800-1899 do nothing): distortion on the target.
pub fn apply_1800(code: u16, target: Option<&mut dyn Target>) {
    if code == 1800
        && let Some(t) = target
    {
        t.set_distortion(true);
    }
}

/// : distortion off.
pub fn remove_1800(code: u16, target: Option<&mut dyn Target>) {
    if code == 1800
        && let Some(t) = target
    {
        t.set_distortion(false);
    }
}

pub fn texture_replace(code: u16) -> Option<(&'static str, usize)> {
    Some(match code {
        1010 => ("vdu_tex_stone", 3),
        1020 => ("vdu_tex_grstone", 3),
        1030 => ("vdu_tex_bark", 4),
        1040 => ("vdu_tex_shade", 5),
        _ => return None,
    })
}

pub fn clear_texture_flags(flags: &mut [u32; 3]) {
    for f in flags.iter_mut() {
        if *f == 1 {
            *f = 0;
        }
    }
}

/// What ApplyLightSource sets for a code in 300-399.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightSource {
    /// The light model's animation name ("White_5m", ..., "Dark_Vision").
    pub name: &'static str,
    /// argument: a dynamic light (not the 5 m ones and the visions).
    pub dynamic: bool,
    pub priority: u8,
    pub vision: u32,
    /// The Gob dispatch table (PlayAnimation) argument: the animation's speed, 1.0 or -0.31
    /// (0xbe9eb852, the codes 350 and up).
    pub speed: f32,
    /// The Gob's (light priority group) is set to 2 for the player's own light, else 4.
    pub own_group: u8,
}

const COLOURS: [&str; 8] = ["White", "Blue", "Yello", "Red", "Orng", "Purp", "Gren", ""];

/// ApplyLightSource's table: `index = code - 300`; 0..0x20 and 0x32..0x52 give the same lights,
/// the second set played backwards; 0x21 (333) is the player's own darkness vision and handled
/// by [`light_source_333`]. `None` for anything else (the function returns having set only the
/// priority 0x14, which [`light_priority`] gives).
pub fn light_source(code: u16) -> Option<LightSource> {
    let index = code.wrapping_sub(300);
    let (base, speed) = match index {
        0..=0x20 => (index, 1.0),
        0x32..=0x52 => (index - 0x32, f32::from_bits(0xbe9e_b852)),
        _ => return None,
    };
    let mut l = LightSource { name: "", dynamic: true, priority: 0x14, vision: 0, speed, own_group: 4 };
    match base {
        0..=0x1b => {
            let size = ["5m", "10m", "15m", "20m"][(base % 4) as usize];
            l.name = leak(format!("{}_{}", COLOURS[(base / 4) as usize], size));
            l.dynamic = base % 4 != 0;
        }
        0x1c => (l.name, l.dynamic, l.priority, l.vision) = ("Dark_Vision", false, 0x33, 1),
        0x1d => (l.name, l.dynamic, l.priority, l.vision) = ("Blind_Vision", false, 0x35, 1),
        0x1e => (l.name, l.dynamic, l.priority, l.vision) = ("Low_Light_Vision", false, 0x34, 1),
        0x1f => (l.name, l.dynamic, l.priority, l.vision) = ("Ultra_Vision", false, 0x31, 0),
        0x20 => (l.name, l.dynamic, l.priority, l.vision) = ("darkness", false, 0x32, 1),
        _ => return None,
    }
    Some(l)
}

/// The names of the 5/10/15/20 m lights are built once.
fn leak(name: String) -> &'static str {
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<Vec<&'static str>>> = OnceLock::new();
    let mut names = NAMES.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
    if let Some(n) = names.iter().find(|n| **n == name) {
        return n;
    }
    let n: &'static str = Box::leak(name.into_boxed_str());
    names.push(n);
    n
}

/// Code 333 (index 0x21): only when the effect is on the player's creature and that creature is
/// in the client: "Blind_Vision" with priority 0xd and the vision flag 0, dynamic only when the
/// creature is not found (`bVar1 = creature == 0`), played at speed 1.0 (the code is below
/// 350). Otherwise nothing is set but the priority 0x14.
pub fn light_source_333(on_player: bool, creature_found: bool) -> Option<LightSource> {
    if !on_player {
        return None;
    }
    Some(LightSource {
        name: if creature_found { "Blind_Vision" } else { "" },
        dynamic: !creature_found,
        priority: if creature_found { 0xd } else { 0x14 },
        vision: 0,
        speed: 1.0,
        own_group: 2,
    })
}

/// The priority a 300-range effect has when its code names no light (the function sets 0x14
/// first, and returns at the switch's default).
pub const fn light_priority() -> u8 {
    0x14
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectilePlan {
    /// The projectile's model, empty for the throw (the thrown item's model).
    pub model: &'static str,
    /// SetProjectileSpellId: 0x154 (340) for ApplyMirv's, 0x2af8 for ApplyCheat's (its local of 0x154 is never
    /// read), the throw 0x31.
    pub spell: u32,
    /// The throw's SetProjectileType (1); for ApplyMirv's and ApplyCheat's bolts the byte they set (2 for
    /// 901, 902 and 1100, 900 leaves it: 0 here). Their SetProjectileType is 4 for 900, 901 and 1100, 1 for 902.
    pub kind: u8,
    /// The flight time handed to SetDesiredPositionTimer, ms, when the engine computes one.
    pub flight_ms: Option<i32>,
}

pub fn ln(x: f64) -> f64 {
    x.ln()
}

/// `fistp qword` under a truncating control word, the low dword kept: the integer indefinite
/// for a NaN or anything out of the 64-bit range.
pub fn fistp_chop(x: f64) -> i32 {
    if x.is_nan() || x >= 9_223_372_036_854_775_808.0 || x < -9_223_372_036_854_775_808.0 {
        return 0;
    }
    x.trunc() as i64 as i32
}

pub fn flight_ms(distance: f32) -> i32 {
    let log = ln(f64::from(distance)) as f32;
    fistp_chop(f64::from(distance) / (f64::from(log) * 3.0 + 2.0) * 1000.0)
}

pub fn acid_ms(distance: f32, fast: bool) -> u32 {
    let speed: f32 = if fast { 37.0 } else { 42.0 };
    let ms = (f64::from(distance) / f64::from(speed) * 1000.0) as f32;
    crate::creature_combat::fistp_trunc(f64::from(ms))
}

/// ApplyCheat 1100 (`code == 0x44c`): the plan, with `distance` the length between the effect's
/// object and the other (the origin when it has none).
pub fn cheat_plan(code: u16, distance: f32) -> Option<ProjectilePlan> {
    (code == 0x44c).then(|| ProjectilePlan { model: "vpr_kngpow", spell: 0x2af8, kind: 2, flight_ms: Some(flight_ms(distance)) })
}

/// throw speed: 37.0 unless the other object is a creature with a server
/// creature, then that creature's.
pub fn throw_speed(server_speed: Option<f32>) -> f32 {
    server_speed.unwrap_or(37.0)
}

pub fn throw_plan(distance: f32, speed: f32) -> ProjectilePlan {
    let ms = crate::vfx_projectiles::throw_ms(distance, speed) as i32;
    ProjectilePlan { model: "", spell: 0x31, kind: 1, flight_ms: Some(ms) }
}

pub fn mirv_plan(code: u16, distance: f32, acid_ms: i32) -> Option<ProjectilePlan> {
    match code {
        900 => Some(ProjectilePlan { model: "vpr_magmisl", spell: 0x154, kind: 0, flight_ms: Some(flight_ms(distance)) }),
        901 => Some(ProjectilePlan { model: "vpr_arofire", spell: 0x154, kind: 2, flight_ms: Some(flight_ms(distance)) }),
        902 => Some(ProjectilePlan { model: "vpr_aroacid", spell: 0x154, kind: 2, flight_ms: Some(acid_ms.wrapping_shl(1)) }),
        _ => None,
    }
}

/// ApplyChunk has no effect: with the client option above 1 and a
/// target in the area it adds the "impact" node's offset to the target's position, reads
/// appearance.2da's bloodcolr cell and compares it with 5, and both branches only destroy the
/// strings. Answers whether it ran that far.
pub fn chunk_runs(violence: u8) -> bool {
    violence > 1
}

/// strength: the player's value
/// over its maximum, held at 1, times 0.75.
pub fn fade_strength(current: f32, maximum: f32) -> f32 {
    let mut ratio = (f64::from(current) / f64::from(maximum)) as f32;
    if 1.0 < ratio {
        ratio = 1.0;
    }
    (f64::from(ratio) * 0.75) as f32
}

/// The counter of effects holding the screen fade: counts 1601 and
/// 1602 in, counts one out (never below 0). Answers whether the fade is to be set
/// up (the first one in, `on_player`: no player creature or the target is it, outside a mini game) / taken down
/// (the last one out, outside a mini game).
pub fn fade_in(counter: &mut i32, code: u16, on_player: bool, mini_game: bool) -> bool {
    let k = code.wrapping_sub(0x640);
    if k != 1 && k != 2 {
        return false;
    }
    *counter += 1;
    on_player && *counter == 1 && !mini_game
}

pub fn fade_out(counter: &mut i32, mini_game: bool) -> bool {
    *counter -= 1;
    if *counter < 0 {
        *counter = 0;
    }
    *counter == 0 && !mini_game
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Spy(Vec<String>);

    impl Target for Spy {
        fn hilite(&mut self, c: [f32; 3], slot: u8, flag: u32) {
            self.0.push(format!("hilite {c:?} {slot} {flag}"));
        }
        fn unhilite(&mut self, slot: u8) {
            self.0.push(format!("unhilite {slot}"));
        }
        fn set_alpha(&mut self, a: f32) {
            self.0.push(format!("alpha {a}"));
        }
        fn set_env_map(&mut self, name: &str) {
            self.0.push(format!("env {name}"));
        }
        fn restore_env_map(&mut self) {
            self.0.push("restore env".into());
        }
        fn restore_texture(&mut self) {
            self.0.push("restore texture".into());
        }
    }

    #[test]
    fn the_200_colours_and_their_priority() {
        let mut fx = Fx::default();
        let mut spy = Spy::default();
        fx.apply_200(203, Some(&mut spy));
        assert_eq!(spy.0, ["hilite [1.0, 0.0, 1.0] 3 1"]);
        assert_eq!(fx.priority, 0x14);
        // A code with no colour still sets the priority; no target sets nothing.
        let mut fx = Fx::default();
        fx.apply_200(250, Some(&mut spy));
        assert_eq!((fx.priority, spy.0.len()), (0x14, 1));
        let mut fx = Fx::default();
        fx.apply_200(200, None);
        assert_eq!(fx, Fx::default());
        assert_eq!(colour_200(206), None);
    }

    #[test]
    fn the_500_pair_runs_between_its_colours() {
        let mut fx = Fx::default();
        fx.apply_500(500);
        assert_eq!(fx.colours, [[1.0, 0.0, 0.0], [1.0; 3]]);
        fx.apply_500(502);
        assert_eq!(fx.colours, [[1.0, 0.0, 0.0], [1.0; 3]]);
        let mut spy = Spy::default();
        fx.update_500(Some(&mut spy), 250);
        // Timer 0: all of the first colour; the timer grows to 250.
        assert_eq!(spy.0, ["hilite [1.0, 0.0, 0.0] 3 1"]);
        assert_eq!(fx.timer, 250);
        fx.update_500(Some(&mut spy), 250);
        // t = 0.25: 0.75 * red + 0.25 * white.
        assert_eq!(fx.colour, [1.0, 0.25, 0.25]);
        // Past a second the direction flips: the timer loses 1000.
        fx.timer = 1200;
        fx.update_500(Some(&mut spy), 10);
        assert_eq!((fx.phase, fx.timer), (1, 210));
        let t = (200.0f64 / 1000.0) as f32;
        let away = (1.0 - 200.0f64 / 1000.0) as f32;
        // Phase 1: (1 - t) of white's green plus t of red's: 'away' of the second, 't' of the first.
        assert_eq!(fx.colour[1].to_bits(), (f64::from(away) as f32).to_bits());
        let _ = t;
        // A timer of exactly 1000 does not flip (`ja`).
        let mut fx = Fx { timer: 1000, ..Fx::default() };
        fx.colours = [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        fx.update_500(Some(&mut spy), 0);
        assert_eq!((fx.phase, fx.colour), (0, [0.0, 0.0, 1.0]));
        // No target: nothing moves.
        let mut fx = Fx { timer: 5, ..Fx::default() };
        fx.update_500(None, 10);
        assert_eq!(fx.timer, 5);
    }

    #[test]
    fn the_401_fade() {
        let mut fx = Fx::default();
        let mut spy = Spy::default();
        fx.apply_400(401, Some(&mut spy));
        assert_eq!((fx.priority, fx.phase), (1, 0));
        assert!(spy.0.is_empty());
        // Phase 0: 1 - timer / 6000, held at 0.
        fx.timer = 3000;
        fx.update_400(401, Some(&mut spy), 100);
        assert_eq!(fx.alpha, 0.5);
        assert_eq!(fx.timer, 3100);
        // 6000 and over: one phase on, the remainder kept; phase 1 is alpha 0.
        fx.timer = 6500;
        fx.update_400(401, Some(&mut spy), 0);
        assert_eq!((fx.phase, fx.timer, fx.alpha), (1, 500, 0.0));
        // Phase 2 rises: 600 / 6000 as a float.
        fx.phase = 2;
        fx.timer = 600;
        fx.update_400(401, Some(&mut spy), 0);
        assert_eq!(fx.alpha.to_bits(), ((600.0f64 / 6000.0) as f32).to_bits());
        // 13000 ms: two periods on from phase 2 is phase 0 (mask 3).
        fx.phase = 2;
        fx.timer = 13_000;
        fx.update_400(401, Some(&mut spy), 0);
        assert_eq!((fx.phase, fx.timer), (0, 1000));
        // Phase 3: whole.
        fx.phase = 3;
        fx.timer = 0;
        fx.update_400(401, Some(&mut spy), 0);
        assert_eq!(fx.alpha, 1.0);
        // Another code does nothing, the timer included.
        let before = fx.clone();
        fx.update_400(402, Some(&mut spy), 50);
        assert_eq!(fx, before);
    }

    #[test]
    fn the_404_pulse_merges_odd_phases() {
        let mut fx = Fx::default();
        let mut spy = Spy::default();
        // Phase 0 at 0 ms: 1 - 0.2 = 0.8, under 0.3? no; kept 0.8 (as the double expression's float).
        fx.update_400(404, Some(&mut spy), 0);
        assert_eq!(fx.alpha.to_bits(), ((1.0 - 0.200_000_002_980_232_24f64) as f32).to_bits());
        // 1000 ms: the phase 1 becomes 2 (rising 0.3 .. 0.8).
        fx.timer = 1000;
        fx.update_400(404, Some(&mut spy), 0);
        assert_eq!((fx.phase, fx.timer), (2, 0));
        assert_eq!(fx.alpha.to_bits(), (f64::from(0.3_f32) as f32).to_bits());
        // 3000 ms from phase 0: phase 3 becomes 0.
        fx.phase = 0;
        fx.timer = 3000;
        fx.update_400(404, Some(&mut spy), 0);
        assert_eq!(fx.phase, 0);
        // The ceilings: phase 2 at 999 ms is 0.7995 < 0.8; the held values are the floats 0.3 and 0.8.
        fx.phase = 2;
        fx.timer = 999;
        fx.update_400(404, Some(&mut spy), 0);
        assert_eq!(fx.alpha.to_bits(), (((999.0f64 / 1000.0) * 0.5 + f64::from(0.3_f32)) as f32).to_bits());
        fx.phase = 3;
        fx.timer = 0;
        // (the phase 3 is reached only by the mask; set by hand it holds 0.8.)
        fx.update_400(404, Some(&mut spy), 0);
        assert_eq!(fx.alpha.to_bits(), 0x3f4c_cccd);
    }

    #[test]
    fn the_400_starts_and_ends() {
        assert!(starts_dimmed_400(400) && starts_dimmed_400(402) && starts_dimmed_400(403));
        assert!(!starts_dimmed_400(401) && !starts_dimmed_400(404) && !starts_dimmed_400(405));
        let mut fx = Fx { base_alpha: 0.5, ..Fx::default() };
        let mut spy = Spy::default();
        fx.apply_400(402, Some(&mut spy));
        assert_eq!(spy.0, ["alpha 0.5", "hilite [0.25, 0.25, 1.0] 3 1"]);
        assert_eq!(fx.alpha, 0.5);
        spy.0.clear();
        fx.apply_400(403, Some(&mut spy));
        assert_eq!(spy.0, ["alpha 0.5", "hilite [0.5, 0.0, 1.0] 3 1"]);
        spy.0.clear();
        remove_400(402, Some(&mut spy));
        remove_400(400, Some(&mut spy));
        remove_400(405, Some(&mut spy));
        assert_eq!(spy.0, ["unhilite 3", "alpha 1", "alpha 1"]);
        spy.0.clear();
        remove_unhilite(Some(&mut spy));
        assert_eq!(spy.0, ["unhilite 3"]);
    }

    #[test]
    fn env_map_and_textures() {
        assert_eq!(env_map_name(100), "vdu_envmap000");
        assert_eq!(env_map_name(142), "vdu_envmap042");
        assert_eq!(texture_replace(1010), Some(("vdu_tex_stone", 3)));
        assert_eq!(texture_replace(1020), Some(("vdu_tex_grstone", 3)));
        assert_eq!(texture_replace(1030), Some(("vdu_tex_bark", 4)));
        assert_eq!(texture_replace(1040), Some(("vdu_tex_shade", 5)));
        assert_eq!(texture_replace(1011), None);
        let mut spy = Spy::default();
        apply_env_map(107, Some(&mut spy));
        remove_env_map(Some(&mut spy));
        apply_env_map(107, None);
        remove_env_map(None);
        assert_eq!(spy.0, ["env vdu_envmap007", "restore env", "restore texture"]);
        let mut flags = [1, 2, 1];
        clear_texture_flags(&mut flags);
        assert_eq!(flags, [0, 2, 0]);
    }

    #[derive(Default)]
    struct Cam {
        log: Vec<String>,
        value: f32,
        mode: Option<M>,
    }

    #[derive(Default)]
    struct M {
        held: f32,
        lock: i32,
    }

    impl Mode for M {
        fn held(&self) -> f32 {
            self.held
        }
        fn set_held(&mut self, v: f32) {
            self.held = v;
        }
        fn set_lock(&mut self, v: i32) {
            self.lock = v;
        }
    }

    impl Camera for Cam {
        fn get(&mut self) -> f32 {
            self.value
        }
        fn move_to(&mut self, v: f32, s: f32, f: i32) {
            self.log.push(format!("move {v} {s} {f}"));
        }
        fn stop(&mut self, f: i32) {
            self.log.push(format!("stop {f}"));
        }
        fn set(&mut self, v: f32) {
            self.log.push(format!("set {v}"));
            self.value = v;
        }
        fn mode(&mut self) -> Option<&mut dyn Mode> {
            self.mode.as_mut().map(|m| m as &mut dyn Mode)
        }
    }

    #[test]
    fn the_1500_camera() {
        let me = Who { player: Some(7), object: Some(7) };
        let other = Who { player: Some(7), object: Some(9) };
        let mut cam = Cam { value: 42.5, mode: Some(M { held: 3.5, lock: 0 }), ..Cam::default() };
        let mut fx = Fx { phase: 1, ..Fx::default() };
        // Not the player's creature, no camera, not 1500: nothing.
        fx.apply_1500(1500, other, Some(&mut cam));
        fx.apply_1500(1501, me, Some(&mut cam));
        fx.apply_1500(1500, me, None);
        assert!(cam.log.is_empty() && fx.timer == 0 && fx.phase == 1);
        fx.apply_1500(1500, me, Some(&mut cam));
        assert_eq!(cam.log, ["move 135 0.75 0"]);
        assert_eq!((fx.camera_value, fx.camera_held, fx.phase, fx.timer), (42.5, 3.5, 0, 4750));
        assert_eq!(cam.mode.as_ref().unwrap().lock, 1);
        // The frame: at 4750 ms nothing is let go; at 3999 ms the move goes back over 3.999 s, once.
        cam.log.clear();
        fx.update_1500(1500, me, false, Some(&mut cam));
        assert!(cam.log.is_empty() && fx.phase == 0);
        fx.timer = 4001;
        fx.update_1500(1500, me, false, Some(&mut cam));
        assert!(cam.log.is_empty() && fx.phase == 0);
        // lets it go at 4000 itself (`fcomp` 4000.0, `test ah, 0x41`, `jp`: below or equal).
        fx.timer = 4000;
        fx.update_1500(1500, me, false, Some(&mut cam));
        assert_eq!(cam.log, ["stop 0", "move 42.5 4 0"]);
        assert_eq!(fx.phase, 1);
        cam.log.clear();
        fx.phase = 0;
        fx.timer = 3999;
        fx.update_1500(1500, me, false, Some(&mut cam));
        assert_eq!(cam.log, ["stop 0", "move 42.5 3.999 0"]);
        assert_eq!(fx.phase, 1);
        cam.log.clear();
        fx.update_1500(1500, me, false, Some(&mut cam));
        assert!(cam.log.is_empty());
        // Combat pauses the game: the forced removal, and so for an effect on someone else.
        fx.update_1500(1500, me, true, Some(&mut cam));
        assert_eq!(cam.log, ["stop 0", "set 42.5"]);
        assert_eq!((cam.mode.as_ref().unwrap().held, cam.mode.as_ref().unwrap().lock), (3.5, 0));
        cam.log.clear();
        fx.update_1500(1500, other, false, Some(&mut cam));
        assert_eq!(cam.log, ["stop 0", "set 42.5"]);
        // The ordinary removal needs the same creature; without a player the forced one does nothing.
        cam.log.clear();
        fx.remove_1500(1500, other, false, Some(&mut cam));
        fx.update_1500(1500, Who { player: None, object: Some(9) }, false, Some(&mut cam));
        assert!(cam.log.is_empty());
    }

    #[test]
    fn unload_distortion_and_the_throw() {
        #[derive(Default)]
        struct T(Vec<String>);
        impl Target for T {
            fn hilite(&mut self, _: [f32; 3], _: u8, _: u32) {}
            fn unhilite(&mut self, _: u8) {}
            fn set_alpha(&mut self, _: f32) {}
            fn unload_model(&mut self) {
                self.0.push("unload".into());
            }
            fn set_distortion(&mut self, on: bool) {
                self.0.push(format!("distortion {on}"));
            }
        }
        let mut t = T::default();
        apply_700(1, Some(&mut t));
        apply_700(2, None);
        assert!(t.0.is_empty());
        apply_700(2, Some(&mut t));
        apply_1800(1801, Some(&mut t));
        apply_1800(1800, Some(&mut t));
        remove_1800(1800, Some(&mut t));
        remove_1800(1899, Some(&mut t));
        assert_eq!(t.0, ["unload", "distortion true", "distortion false"]);
        // 40 m at the default 37.0 m/s: 40 / 37 * 2000 = 2162.16..., truncated.
        let p = throw_plan(40.0, throw_speed(None));
        assert_eq!((p.model, p.spell, p.kind, p.flight_ms), ("", 0x31, 1, Some(2162)));
        assert_eq!(throw_plan(0.0, 37.0).flight_ms, Some(0));
        assert_eq!(throw_plan(10.0, throw_speed(Some(20.0))).flight_ms, Some(1000));
        // cvttsd2si: the integer indefinite for a speed of 0.
        assert_eq!(throw_plan(10.0, 0.0).flight_ms, Some(i32::MIN));
    }

    #[test]
    fn the_light_table() {
        let l = light_source(300).unwrap();
        assert_eq!((l.name, l.dynamic, l.priority, l.vision, l.speed), ("White_5m", false, 0x14, 0, 1.0));
        assert_eq!(light_source(301).unwrap().name, "White_10m");
        assert!(light_source(301).unwrap().dynamic);
        assert_eq!(light_source(303).unwrap().name, "White_20m");
        assert_eq!(light_source(304).unwrap().name, "Blue_5m");
        assert_eq!(light_source(308).unwrap().name, "Yello_5m");
        assert_eq!(light_source(311).unwrap().name, "Yello_20m");
        assert_eq!(light_source(312).unwrap().name, "Red_5m");
        assert_eq!(light_source(316).unwrap().name, "Orng_5m");
        assert_eq!(light_source(320).unwrap().name, "Purp_5m");
        assert_eq!(light_source(324).unwrap().name, "Gren_5m");
        assert_eq!(light_source(327).unwrap().name, "Gren_20m");
        let d = light_source(328).unwrap();
        assert_eq!((d.name, d.priority, d.vision, d.dynamic), ("Dark_Vision", 0x33, 1, false));
        assert_eq!(light_source(329).unwrap().priority, 0x35);
        assert_eq!(light_source(330).unwrap().name, "Low_Light_Vision");
        assert_eq!(light_source(330).unwrap().priority, 0x34);
        let u = light_source(331).unwrap();
        assert_eq!((u.name, u.priority, u.vision), ("Ultra_Vision", 0x31, 0));
        assert_eq!(light_source(332).unwrap().name, "darkness");
        assert_eq!(light_source(332).unwrap().priority, 0x32);
        // 333 is the player's own; 334..349 name nothing.
        assert_eq!(light_source(333), None);
        assert_eq!(light_source(340), None);
        // 350 and up: the same lights played backwards (the speed -0.31, 0xbe9eb852).
        let back = light_source(350).unwrap();
        assert_eq!((back.name, back.speed.to_bits()), ("White_5m", 0xbe9e_b852));
        assert_eq!(light_source(381).unwrap().name, "Ultra_Vision");
        assert_eq!(light_source(381).unwrap().priority, 0x31);
        assert_eq!(light_source(382).unwrap().name, "darkness");
        assert_eq!(light_source(382).unwrap().speed.to_bits(), 0xbe9e_b852);
        assert_eq!(light_source(383), None);
    }

    #[test]
    fn the_player_own_vision() {
        assert_eq!(light_source_333(false, true), None);
        let l = light_source_333(true, true).unwrap();
        assert_eq!((l.name, l.priority, l.vision, l.dynamic, l.own_group), ("Blind_Vision", 0xd, 0, false, 2));
        let l = light_source_333(true, false).unwrap();
        assert_eq!((l.dynamic, l.priority), (true, 0x14));
        assert_eq!(light_priority(), 0x14);
    }

    #[test]
    fn flights() {
        assert_eq!(flight_ms(100.0), 6322);
        assert_eq!(flight_ms(4.0), 649);
        // ln 1 = 0: half a second.
        assert_eq!(flight_ms(1.0), 500);
        assert_eq!(flight_ms(10.0), 1122);
        // ln 0 is -inf: 0 / -inf is -0, truncated to 0.
        assert_eq!(flight_ms(0.0), 0);
        assert_eq!(flight_ms(59.375_98), 4166);
        assert_eq!(flight_ms(47.178_84), 3478);
        assert_eq!(flight_ms(57.620_914), 4068);
        assert_eq!(flight_ms(26.870_726), 2263);
        // Under e^(-2/3) the divisor is negative, and near it the time is huge; a NaN is the integer indefinite's
        // low dword.
        assert_eq!(flight_ms(0.5), -6293);
        assert_eq!(flight_ms(0.25), -115);
        assert_eq!(flight_ms(0.513_417_1), 11_887_704);
        assert_eq!(flight_ms(f32::NAN), 0);
        assert_eq!(fistp_chop(f64::INFINITY), 0);
        assert_eq!(fistp_chop(-2.5), -2);
        assert_eq!(fistp_chop(4_294_967_296.0 + 7.0), 7);
        let p = cheat_plan(0x44c, 100.0).unwrap();
        assert_eq!((p.model, p.spell, p.kind, p.flight_ms), ("vpr_kngpow", 0x2af8, 2, Some(6322)));
        assert_eq!(cheat_plan(1101, 100.0), None);
        assert_eq!(mirv_plan(900, 4.0, 0).unwrap().flight_ms, Some(649));
        assert_eq!(mirv_plan(901, 4.0, 0).unwrap().model, "vpr_arofire");
        assert_eq!(mirv_plan(902, 4.0, 300).unwrap().flight_ms, Some(600));
        assert_eq!(mirv_plan(903, 4.0, 0), None);
        assert!(!chunk_runs(1) && chunk_runs(2));
    }

    #[test]
    fn the_fade() {
        assert_eq!(fade_strength(30.0, 60.0), 0.375);
        assert_eq!(fade_strength(90.0, 60.0), 0.75);
        let mut n = 0;
        assert!(fade_in(&mut n, 1601, true, false));
        assert!(!fade_in(&mut n, 1602, true, false));
        assert_eq!(n, 2);
        assert!(!fade_in(&mut n, 1600, true, false));
        assert_eq!(n, 2);
        assert!(!fade_out(&mut n, false));
        assert!(fade_out(&mut n, false));
        assert!(fade_out(&mut n, false));
        assert_eq!(n, 0);
        assert!(!fade_out(&mut n, true));
    }
}
