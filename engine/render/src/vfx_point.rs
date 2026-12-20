//! Its anim base, CSWCAnimBaseVisualEffect: LoadModel makes the Gob
//! (NewCAurObject(model, "visualeffect")), GetAnimationName names the numbers ([`animation_name`])
//! and SetAnimationInternal plays the name.

/// The fire-and-forget visual numbers SetPosition turns toward the player and SetAnimation
/// plays at 0.8.
pub const DUST: [i32; 2] = [0x27, 0x28];

/// The visualeffects.2da cells LoadEffect reads of the row labelled with the visual's number
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// OrientWithGround: found and not 0 (no row of the install sets it).
    pub orient_with_ground: bool,
    pub low_quality: Option<String>,
    pub models: [Option<String>; 6],
    /// ShakeType, ShakeDuration and ShakeDelay
    /// in seconds (0 when missing).
    pub shake_type: i32,
    pub shake_duration: f32,
    pub shake_delay: f32,
    /// SoundImpact, SoundDuration, SoundCessation (by name; empty when missing: the install's
    /// table spells the last "soundcessastion", so it is always empty).
    pub sound_impact: String,
    pub sound_duration: String,
    pub sound_cessation: String,
}

impl Row {
    /// The row of visualeffects.2da labelled `visual` (C2DA's reads by row label), None for no
    /// such row.
    pub fn read(table: &tsl_formats::twoda::TwoDA, visual: i32) -> Option<Row> {
        let label = visual.to_string();
        let r = table.row_labels.iter().position(|l| l.eq_ignore_ascii_case(&label))?;
        let text = |column: &str| -> Option<String> {
            let c = table.column(column)?;
            let v = table.cell(r, c).trim();
            (!v.is_empty() && v != "****").then(|| v.to_string())
        };
        let int = |column: &str| text(column).and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        let float = |column: &str| text(column).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        Some(Row {
            orient_with_ground: int("OrientWithGround") != 0,
            low_quality: text("LowQuality"),
            models: ["Imp_HeadCon_Node", "Imp_Impact_Node", "Imp_Root_M_Node", "Imp_Root_S_Node", "Imp_Root_L_Node", "Imp_Root_H_Node"].map(text),
            shake_type: int("ShakeType"),
            shake_duration: float("ShakeDuration"),
            shake_delay: float("ShakeDelay"),
            sound_impact: text("SoundImpact").unwrap_or_default(),
            sound_duration: text("SoundDuration").unwrap_or_default(),
            sound_cessation: text("SoundCessation").unwrap_or_default(),
        })
    }
}

/// CSWCAnimBaseVisualEffect's GetAnimationName: 0 "default", 1 "impact", 2
/// "duration", 3 "cessation", anything else "".
pub fn animation_name(number: u16) -> &'static str {
    match number {
        0 => "default",
        1 => "impact",
        2 => "duration",
        3 => "cessation",
        _ => "",
    }
}

/// What the effect asks of the rest of the game.
pub trait Host {
    /// visualeffects.2da's row (None: no row with that label).
    fn row(&self, visual: i32) -> Option<Row>;
    /// The client options' low quality (bit 7 clear).
    fn low_quality(&self) -> bool {
        false
    }
    /// LoadModel: false when it fails.
    fn load_model(&mut self, model: &str) -> bool;
    /// The anim base is there.
    fn has_anim_base(&self) -> bool;
    /// CSWCAnimBase::GetAnimationLength: the named animation's length times 1000
    /// (a double; 0 without a Gob or an animation).
    fn length(&mut self, number: u16) -> f64;
    /// The anim base's SetAnimation (dispatch table (n, speed, once, 0)).
    fn play(&mut self, number: u16, speed: f32, once: bool);
    /// The anim base's orientation.
    fn orient(&mut self, _q: [f32; 4]) {}
    /// CExoSound::Play3DOneShotSound at the point raised 1.5 (priority group 13); the
    /// duration's looping source (group 13, 3D) started, moved, stopped.
    fn sound_once(&mut self, _resref: &str, _at: [f32; 3]) {}
    fn loop_start(&mut self, _resref: &str) {}
    fn loop_move(&mut self, _at: [f32; 3]) {}
    fn loop_stop(&mut self) {}
    /// ShakeType 1 or 2 (CSWCModule::ShakeCamera(delay, duration)), ms.
    fn shake(&mut self, _kind: i32, _delay_ms: i32, _duration_ms: i32) {}
    /// The player creature's position (CClientExoApp::GetPlayerCreature).
    fn player(&self) -> Option<[f32; 3]> {
        None
    }
    /// The area scene's ray from 10 m above the point to 10 m below (with the hit check
    /// material mask): the hit's normal.
    fn ground_normal(&mut self, _at: [f32; 3]) -> Option<[f32; 3]> {
        None
    }
    /// virtual method(0): the model taken off the scene.
    fn detach(&mut self) {}
}

/// A CSWCVisualEffect (0x130 bytes): the fields its functions keep, by offset.
#[derive(Clone, Debug, PartialEq)]
pub struct PointEffect {
    /// : CSWCObject's position.
    pub position: [f32; 3],
    /// : the duration's looping sound source is up.
    pub looping: bool,
    pub linger: u32,
    pub lingering: bool,
    /// : what is left of the animation playing (ms; 0: none counts).
    pub timer: u32,
    pub visual: i32,
    pub animation: u16,
    /// : finished (AIUpdate does nothing more).
    pub finished: bool,
    /// : the impact goes straight to the linger (fire and forget) instead of "duration".
    pub once: bool,
    /// : deleted when the linger ends (1 from the constructor), else finished.
    pub delete_at_end: bool,
    /// : the model turned to the ground under it (OrientWithGround).
    pub orient_with_ground: bool,
    /// : taken off the scene when finished.
    pub detach_at_end: bool,
    /// : no linger after a fire-and-forget impact (0 instead of 3000 ms).
    pub no_linger: bool,
    /// : the impact and cessation loop instead of playing once.
    pub looped: bool,
    /// The orientation SetPosition gave the anim base (w, x, y, z).
    pub orientation: [f32; 4],
}

impl Default for PointEffect {
    fn default() -> PointEffect {
        PointEffect::new()
    }
}

/// What a frame of AIUpdate leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Kept,
    /// The deleting destructor ran (the model and the sound source go).
    Gone,
}

fn f(x: f32) -> f64 {
    f64::from(x)
}

/// A double truncated to an int by fistp under a control word set to chop (`or 0xc00`), the
/// low dword of the 64-bit result.
fn chop(x: f64) -> u32 {
    if x.is_nan() || x.abs() >= 9.223_372_036_854_775e18 {
        return 0;
    }
    (x.trunc() as i64) as u32
}

impl PointEffect {
    pub fn new() -> PointEffect {
        PointEffect {
            position: [0.0; 3],
            looping: false,
            linger: 0,
            lingering: false,
            timer: 0,
            visual: -1,
            animation: 0,
            finished: false,
            once: false,
            delete_at_end: true,
            orient_with_ground: false,
            detach_at_end: false,
            no_linger: false,
            looped: false,
            orientation: [1.0, 0.0, 0.0, 0.0],
        }
    }

    pub fn load_effect<H: Host + ?Sized>(&mut self, host: &mut H, visual: i32) -> bool {
        let row = host.row(visual).unwrap_or_default();
        self.orient_with_ground = row.orient_with_ground;
        let model = if host.low_quality() && row.low_quality.is_some() { row.low_quality.clone() } else { row.models.iter().flatten().next().cloned() };
        match row.shake_type {
            1 => host.shake(1, chop(f(row.shake_delay) * 1000.0) as i32, 0),
            2 => host.shake(2, chop(f(row.shake_delay) * 1000.0) as i32, chop(f(row.shake_duration) * 1000.0) as i32),
            _ => {}
        }
        if let Some(m) = model
            && !host.load_model(&m)
        {
            return false;
        }
        self.visual = visual;
        true
    }

    pub fn set_animation<H: Host + ?Sized>(&mut self, host: &mut H, number: u16) {
        self.timer = 0;
        self.animation = number;
        let row = host.row(self.visual).unwrap_or_default();
        let speed = if self.visual == 0x28 { 0.8 } else { 1.0 };
        match number {
            1 | 3 => {
                let sound = if number == 1 { row.sound_impact } else { row.sound_cessation };
                host.sound_once(&sound, self.position);
                if number == 3 && self.looping {
                    host.loop_stop();
                    self.looping = false;
                }
                if host.has_anim_base() {
                    self.timer = chop(host.length(number));
                    host.play(number, speed, !self.looped);
                }
            }
            _ => {
                host.loop_start(&row.sound_duration);
                self.looping = true;
                if host.has_anim_base() {
                    host.play(number, speed, false);
                }
            }
        }
    }

    /// CSWCVisualEffect::SetPosition: the loop's source and CSWCObject's position
    /// the dust (39, 40) turned to the player (RotationArc from +y to the way to it, then its
    /// yaw alone through YawPitchRoll), the anim base's dispatch table (3); OrientWithGround turns
    /// that by RotationArc from +z to the ground's normal 10 m around the point; the anim base's
    /// orientation.
    pub fn set_position<H: Host + ?Sized>(&mut self, host: &mut H, at: [f32; 3]) {
        if self.looping {
            host.loop_move(at);
        }
        self.position = at;
        let mut q = [1.0f32, 0.0, 0.0, 0.0];
        if DUST.contains(&self.visual)
            && let Some(player) = host.player()
        {
            let d = [(f(player[0]) - f(at[0])) as f32, (f(player[1]) - f(at[1])) as f32, (f(player[2]) - f(at[2])) as f32];
            if f(d[0]) * f(d[0]) + f(d[1]) * f(d[1]) + f(d[2]) * f(d[2]) > 1e-5 {
                let n = crate::projectile::normalize(d);
                let arc = crate::head_turn::rotation_arc([0.0, 1.0, 0.0], n);
                let yaw = crate::head_turn::quaternion_yaw(arc);
                q = crate::head_turn::yaw_pitch_roll(yaw, 0.0, 0.0);
            }
        }
        if self.orient_with_ground
            && let Some(normal) = host.ground_normal(at)
        {
            let p = crate::head_turn::rotation_arc([0.0, 0.0, 1.0], normal);
            q = crate::head_turn::fixed_order_mul(q, p);
        }
        self.orientation = q;
        if host.has_anim_base() {
            host.orient(q);
        }
    }

    pub fn ai_update<H: Host + ?Sized>(&mut self, host: &mut H, ms: u32) -> Frame {
        if self.finished {
            return Frame::Kept;
        }
        if self.looping {
            host.loop_move(self.position);
        }
        if self.timer != 0 {
            if ms < self.timer {
                self.timer -= ms;
            } else {
                self.timer = 0;
                if self.animation == 1 {
                    if !self.once {
                        self.set_animation(host, 2);
                    } else {
                        self.linger = if self.no_linger { 0 } else { 3000 };
                        self.lingering = true;
                    }
                } else if self.animation == 3 {
                    self.linger = 3000;
                    self.lingering = true;
                }
            }
        }
        if self.lingering {
            if ms < self.linger {
                self.linger -= ms;
            } else if !self.delete_at_end {
                if self.detach_at_end {
                    host.detach();
                }
                self.finished = true;
                self.lingering = false;
            } else {
                if self.looping {
                    host.loop_stop();
                    self.looping = false;
                }
                return Frame::Gone;
            }
        }
        Frame::Kept
    }

    /// CSWCArea::ApplyFireAndForgetVisualEffect's use: LoadEffect (none: no effect)
    /// the scene, and set, SetPosition, SetAnimation(1) (DoVFXRumble's controller
    /// rumble has nothing to do here).
    pub fn fire_and_forget<H: Host + ?Sized>(host: &mut H, visual: i32, at: [f32; 3]) -> Option<PointEffect> {
        let mut e = PointEffect::new();
        if !e.load_effect(host, visual) {
            return None;
        }
        e.delete_at_end = true;
        e.once = true;
        e.set_position(host, at);
        e.set_animation(host, 1);
        Some(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Test {
        row: Option<Row>,
        lengths: [f64; 4],
        anim_base: bool,
        loads: bool,
        log: Vec<String>,
    }

    impl Host for Test {
        fn row(&self, _visual: i32) -> Option<Row> {
            self.row.clone()
        }
        fn load_model(&mut self, model: &str) -> bool {
            self.log.push(format!("load {model}"));
            self.loads
        }
        fn has_anim_base(&self) -> bool {
            self.anim_base
        }
        fn length(&mut self, number: u16) -> f64 {
            self.lengths[number as usize & 3]
        }
        fn play(&mut self, number: u16, speed: f32, once: bool) {
            self.log.push(format!("play {} {speed} {once}", animation_name(number)));
        }
        fn sound_once(&mut self, resref: &str, _at: [f32; 3]) {
            self.log.push(format!("sound {resref}"));
        }
        fn loop_start(&mut self, resref: &str) {
            self.log.push(format!("loop {resref}"));
        }
        fn loop_stop(&mut self) {
            self.log.push("loop stop".to_string());
        }
        fn shake(&mut self, kind: i32, delay_ms: i32, duration_ms: i32) {
            self.log.push(format!("shake {kind} {delay_ms} {duration_ms}"));
        }
    }

    fn sparks() -> Test {
        // 4003 VFX_COM_SPARKS_LARGE: Imp_Impact_Node v_spkr_imp, no sounds, no shake; its
        // "impact" 0.7 s (the float 0.699999988 times 1000: 699 after the chop).
        let row = Row { models: [None, Some("v_spkr_imp".to_string()), None, None, None, None], ..Default::default() };
        Test { row: Some(row), lengths: [0.0, f64::from(0.7f32) * 1000.0, 0.0, 0.0], anim_base: true, loads: true, ..Default::default() }
    }

    #[test]
    fn fire_and_forget_plays_the_impact_then_lingers_three_seconds() {
        // + : the impact once for its 699 ms, then the 3000 ms linger, then gone.
        let mut h = sparks();
        let mut e = PointEffect::fire_and_forget(&mut h, 4003, [1.0, 2.0, 3.0]).unwrap();
        assert_eq!(h.log, ["load v_spkr_imp", "sound ", "play impact 1 true"]);
        assert_eq!((e.timer, e.animation, e.once, e.delete_at_end, e.position), (699, 1, true, true, [1.0, 2.0, 3.0]));
        assert_eq!(e.ai_update(&mut h, 600), Frame::Kept);
        assert_eq!((e.timer, e.lingering), (99, false));
        // The frame that ends the impact starts the linger and counts it in the same frame.
        assert_eq!(e.ai_update(&mut h, 100), Frame::Kept);
        assert_eq!((e.timer, e.lingering, e.linger), (0, true, 2900));
        assert_eq!(e.ai_update(&mut h, 2899), Frame::Kept);
        assert_eq!(e.linger, 1);
        assert_eq!(e.ai_update(&mut h, 1), Frame::Gone);
    }

    #[test]
    fn no_linger_and_kept_effects() {
        // : no linger, gone at the impact's end (the same frame). Not fire and forget
        // : the impact goes on to "duration", looped with its sound, no timer.
        let mut h = sparks();
        let mut e = PointEffect::fire_and_forget(&mut h, 4003, [0.0; 3]).unwrap();
        e.no_linger = true;
        assert_eq!(e.ai_update(&mut h, 700), Frame::Gone);
        let mut h = sparks();
        h.row.as_mut().unwrap().sound_duration = "v_loop".to_string();
        let mut e = PointEffect::new();
        assert!(e.load_effect(&mut h, 4003));
        e.set_animation(&mut h, 1);
        assert_eq!(e.ai_update(&mut h, 699), Frame::Kept);
        assert_eq!((e.animation, e.timer, e.looping, e.lingering), (2, 0, true, false));
        assert_eq!(h.log.last().unwrap(), "play duration 1 false");
        for _ in 0..100 {
            assert_eq!(e.ai_update(&mut h, 1000), Frame::Kept);
        }
        // The cessation plays once for its length and then lingers 3000 ms; not deleted (
        // 0): finished. Without a cessation animation its timer is 0 and nothing ever ends it.
        e.delete_at_end = false;
        e.set_animation(&mut h, 3);
        assert_eq!((e.timer, e.looping), (0, false));
        assert!(h.log.contains(&"loop stop".to_string()));
        assert_eq!(e.ai_update(&mut h, 5000), Frame::Kept);
        assert!(!e.lingering);
        h.lengths[3] = 500.0;
        e.set_animation(&mut h, 3);
        assert_eq!(e.timer, 500);
        assert_eq!(e.ai_update(&mut h, 516), Frame::Kept);
        assert_eq!((e.lingering, e.linger), (true, 2484));
        assert_eq!(e.ai_update(&mut h, 3000), Frame::Kept);
        assert!(e.finished && !e.lingering);
        assert_eq!(e.ai_update(&mut h, 3000), Frame::Kept);
    }

    #[test]
    fn load_effect_picks_the_model_and_shakes() {
        // : the first model column found in LowQuality, HeadCon, Impact, Root_M, Root_S
        // Root_L, Root_H order; ShakeType 2 hands (delay, duration) chopped to ms.
        let row = Row { models: [None, None, Some("m".to_string()), Some("s".to_string()), None, None], shake_type: 2, shake_delay: 0.3, shake_duration: 1.0, ..Default::default() };
        let mut h = Test { row: Some(row), loads: true, ..Default::default() };
        let mut e = PointEffect::new();
        assert!(e.load_effect(&mut h, 6002));
        assert_eq!(h.log, ["shake 2 300 1000", "load m"]);
        assert_eq!(e.visual, 6002);
        // A model that doesn't load: false, the visual not set.
        let mut h = Test { row: Some(Row { models: [Some("x".to_string()), None, None, None, None, None], ..Default::default() }), ..Default::default() };
        let mut e = PointEffect::new();
        assert!(!e.load_effect(&mut h, 1));
        assert_eq!(e.visual, -1);
        // No row: no model, no shake: true (an empty effect).
        let mut h = Test::default();
        assert!(PointEffect::new().load_effect(&mut h, 99));
        assert!(h.log.is_empty());
        assert_eq!(animation_name(3), "cessation");
        assert_eq!(animation_name(7), "");
    }

    #[test]
    fn the_dust_turns_to_the_player() {
        // : visual 39 with the player 5 m along +x: RotationArc((0, 1, 0)
        // (1, 0, 0)) is (cos 45, 0, 0, -sin 45), its yaw -90, YawPitchRoll(-90, 0, 0) the same
        // quarter turn about z: the dust's +y faces the player. Any other visual stays unturned.
        struct Player(Test);
        impl Host for Player {
            fn row(&self, v: i32) -> Option<Row> {
                self.0.row(v)
            }
            fn load_model(&mut self, m: &str) -> bool {
                self.0.load_model(m)
            }
            fn has_anim_base(&self) -> bool {
                true
            }
            fn length(&mut self, n: u16) -> f64 {
                self.0.length(n)
            }
            fn play(&mut self, n: u16, s: f32, o: bool) {
                self.0.play(n, s, o)
            }
            fn player(&self) -> Option<[f32; 3]> {
                Some([5.0, 0.0, 0.0])
            }
        }
        let mut h = Player(Test::default());
        let mut e = PointEffect::new();
        e.visual = 0x27;
        e.set_position(&mut h, [0.0; 3]);
        let want = [std::f32::consts::FRAC_1_SQRT_2, 0.0, 0.0, -std::f32::consts::FRAC_1_SQRT_2];
        assert!(e.orientation.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6), "{:?}", e.orientation);
        let mut e = PointEffect::new();
        e.visual = 4003;
        e.set_position(&mut h, [0.0; 3]);
        assert_eq!(e.orientation, [1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn orient_with_ground_turns_to_the_normal() {
        // : OrientWithGround with the ray's hit normal (0, 0.6, 0.8): the
        // unturned orientation times RotationArc((0, 0, 1), normal) = (s / 2, cross / s) with
        // cross (-0.6, 0, 0), s = sqrt(2 (0.8 + 1)): (0.9486833, -0.31622776, 0, 0).
        struct Slope(Test);
        impl Host for Slope {
            fn row(&self, v: i32) -> Option<Row> {
                self.0.row(v)
            }
            fn load_model(&mut self, m: &str) -> bool {
                self.0.load_model(m)
            }
            fn has_anim_base(&self) -> bool {
                true
            }
            fn length(&mut self, n: u16) -> f64 {
                self.0.length(n)
            }
            fn play(&mut self, n: u16, s: f32, o: bool) {
                self.0.play(n, s, o)
            }
            fn ground_normal(&mut self, _at: [f32; 3]) -> Option<[f32; 3]> {
                Some([0.0, 0.6, 0.8])
            }
        }
        let mut h = Slope(Test::default());
        let mut e = PointEffect::new();
        e.visual = 1001;
        e.orient_with_ground = true;
        e.set_position(&mut h, [3.0, 4.0, 0.0]);
        let want = [0.948_683_3, -0.316_227_76, 0.0, 0.0];
        assert!(e.orientation.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6), "{:?}", e.orientation);
        assert_eq!(e.position, [3.0, 4.0, 0.0]);
    }

    #[test]
    fn the_dust_plays_slower() {
        // : visual 40 (0x28) plays at the float 0.8.
        let mut h = sparks();
        let mut e = PointEffect::new();
        e.visual = 0x28;
        e.set_animation(&mut h, 1);
        assert_eq!(h.log.last().unwrap(), "play impact 0.8 true");
    }
}
