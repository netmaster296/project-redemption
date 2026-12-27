//! The cutscene runtime: the script routines that fade the screen, lock the input and move the
//! camera, and the client state they write.
//!
//! These routines' handlers only reach the client (CClientExoApp, the in-game GUI, the client
//! module), so the simulation keeps that client state the way it keeps the movie player's
//! (`movies.rs`): the script's call is answered at once and the viewer reads what it set.
//!
//! There is no SetCutsceneMode routine in this exe (the routine table has none): a cutscene is the
//! conversation's type 2, the fade, `InputActive` and the input class.

use tsl_nwscript::vm::Value;

use crate::clock::WorldTimer;

/// AIActionOrientCamera's action type (RunActions' 0x16).
pub const ORIENT_CAMERA: u32 = 0x16;

/// 57.2957763671875: the double SetCameraFacing multiplies by.
pub const RAD_TO_DEG: f64 = 57.295_776_367_187_5;

/// How long a fade stays fresh before one frame's time is not added to the timer.
const FRAME_LIMIT: f32 = 5.0;

/// A fade panel's state (CSWGuiFade's, or the conversation letterbox's mode 3).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fade {
    /// Panel : the alpha the screen is covered with.
    pub alpha: f32,
    /// : the colour.
    pub color: [f32; 3],
    /// : the wait before the fade starts, seconds.
    pub wait: f32,
    /// : its length.
    pub length: f32,
    /// : the timer; 0 means no fade runs (0.1 at the start).
    pub elapsed: f32,
    /// : 0 fades to the colour, anything else back from it.
    pub fade_in: i32,
    /// : the snapshot clock's milliseconds at the last frame (the global fade only).
    pub last_ms: u32,
    /// SetMsg's strref (the fade panel's label; 0: empty).
    pub message: u32,
}

impl Fade {
    /// CSWGuiFade::ResetFade: everything cleared, the clock read.
    pub fn reset(&mut self, now_ms: u32) {
        *self = Fade { last_ms: now_ms, ..Fade::default() };
    }

    /// CSWGuiFade::SetFade and (the conversation's, which has no clock):
    /// `fade_in` 0 starts clear and ends covered, anything else the other way round.
    pub fn set(&mut self, fade_in: i32, wait: f32, length: f32, color: [f32; 3], now_ms: u32) {
        self.color = color;
        self.alpha = if fade_in == 0 { 0.0 } else { 1.0 };
        self.wait = wait;
        self.length = length;
        self.fade_in = fade_in;
        self.elapsed = f32::from_bits(0x3dcc_cccd);
        self.last_ms = now_ms;
    }

    /// The timer's step and the alpha it gives (the middle of virtual method and of
    /// mode 3), for a frame of `dt` seconds. The quotient and the difference after it
    /// are computed in the x87's extended precision and stored as floats once; f64 holds them
    /// without a difference a float could show.
    pub fn advance(&mut self, dt: f32) {
        if 0.0 < self.elapsed {
            if dt < FRAME_LIMIT {
                self.elapsed += dt;
            }
            if self.wait < self.elapsed {
                let t = self.elapsed - self.wait;
                let p = if self.fade_in == 0 {
                    let q = f64::from(t) / f64::from(self.length);
                    if q <= 1.0 { q as f32 } else { 1.0 }
                } else {
                    let v = 1.0 - f64::from(t) / f64::from(self.length);
                    if 0.0 <= v { v as f32 } else { 0.0 }
                };
                self.alpha = p.clamp(0.0, 1.0);
            }
        }
    }

    /// CSWGuiFade::virtual method's update half: the frame's time from the snapshot clock, whole
    /// milliseconds over 1000 as a float. `blocked` is (one of the in-game GUI's panels
    /// is up): the clock is read, nothing else happens.
    pub fn update(&mut self, now_ms: u32, blocked: bool) {
        let dt = (f64::from(now_ms.wrapping_sub(self.last_ms)) / 1000.0) as f32;
        self.last_ms = now_ms;
        if blocked {
            return;
        }
        self.advance(dt);
    }

    pub fn is_done(&self) -> bool {
        if self.elapsed == 0.0 {
            true
        } else {
            self.elapsed > self.wait + self.length
        }
    }

    /// CGuiInGame::IsGlobalFadeObscuring: the alpha is over 0.001 (a double).
    pub fn obscuring(&self) -> bool {
        0.001 < f64::from(self.alpha)
    }
}

/// What the viewer is to do to the camera (the messages 16/1 and 16/2, the placeable camera call).
#[derive(Clone, Debug, PartialEq)]
pub enum CameraCommand {
    /// The client's console command "yaw %f": the follow camera turned to this many degrees.
    Yaw(f32),
    /// CClientOptions::SetCameraMode.
    Mode(u8),
    /// : the placeable camera with this id (and the video effect it was given).
    Placeable { id: i32, effect: i32 },
}

/// A CameraList entry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaceableCamera {
    pub id: i32,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub pitch: f32,
    pub height: f32,
    pub fov: f32,
    pub mic_range: f32,
}

/// A PlayRoomAnimation call for the viewer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomAnimation {
    pub room: String,
    pub number: u16,
}

/// The client state the cutscene routines write.
#[derive(Clone, Debug)]
pub struct Cutscene {
    /// The global fade panel (`fade_p`).
    pub fade: Fade,
    /// The panel is in the GUI manager.
    pub fade_panel: bool,
    pub fade_until_script: bool,
    /// True only when an NWScript routine called `SetGlobalFadeOut` (distinguishes script-driven
    /// blackout holds like `104per` Harbinger arrival from the loading screen's own `SHOW_FADE`/`HIDE_FADE`).
    pub script_fade_out: bool,
    /// HoldWorldFadeInForDialog.
    pub hold_world_fade: bool,
    /// The conversation's fade (the letterbox panel's mode 3) and whether the window has that panel.
    pub dialog_fade: Fade,
    pub dialog_fade_panel: bool,
    /// StartGlobalFade's other guard,: a panel the sim has no model of (false).
    pub fade_refused_by_panel: bool,
    /// : the world time NoClicksFor was called at and the length in milliseconds.
    pub no_clicks: Option<((u32, u32), u32)>,
    /// CExoInput::SetActive: false while a party member's conversation (AIActionDialogObject) holds the input.
    pub input_active: bool,
    /// CClientExoAppInternal.
    pub input_class: i32,
    /// How many times a class change cleared the input queue (CExoInput::ClearEvents).
    pub input_clears: u32,
    pub camera_mode: u8,
    pub chase_mode: u8,
    /// The camera calls, until the viewer takes them.
    pub camera: Vec<CameraCommand>,
    /// The area's placeable cameras.
    pub cameras: Vec<PlaceableCamera>,
    /// PlayRoomAnimation calls, until the viewer takes them.
    pub rooms: Vec<RoomAnimation>,
    /// Optional per-room particle emitter tint override `(room_model_lower, [r, g, b])`
    /// (used for Visas Marr's Undivided purple-smoke meditation in `851nih` room `851nih46`).
    pub room_emitter_tint: Option<(String, [f32; 3])>,
    /// The client module's IsCameraAnimated, kept by the viewer (the wait flag 1).
    pub camera_animated: bool,
    /// Every global fade started, for tests and logs: (fade in, wait, length, colour).
    pub started: Vec<(bool, f32, f32, [f32; 3])>,
}

impl Default for Cutscene {
    fn default() -> Cutscene {
        Cutscene {
            fade: Fade::default(),
            fade_panel: true,
            fade_until_script: false,
            script_fade_out: false,
            hold_world_fade: false,
            dialog_fade: Fade::default(),
            // Off until a viewer, which steps the fade each frame, turns it on: a headless run has no
            // frames, and a fade nobody steps would hold the wait flag 8 for ever.
            dialog_fade_panel: false,
            fade_refused_by_panel: false,
            no_clicks: None,
            input_active: true,
            input_class: 0,
            input_clears: 0,
            camera_mode: 0,
            chase_mode: 0,
            camera: Vec::new(),
            cameras: Vec::new(),
            rooms: Vec::new(),
            room_emitter_tint: None,
            camera_animated: false,
            started: Vec::new(),
        }
    }
}

/// The snapshot clock's milliseconds as the fade reads them (CWorldTimer::GetSnapshotTime / 1000, an int).
pub fn snapshot_ms(clock: &WorldTimer) -> u32 {
    (clock.snapshot / 1000) as u32
}

fn float(a: &[Value], i: usize) -> Option<f32> {
    match a.get(i)? {
        Value::Float(v) => Some(*v),
        _ => None,
    }
}

fn int(a: &[Value], i: usize) -> Option<i32> {
    match a.get(i)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

impl Cutscene {
    /// CGuiInGame::StartGlobalFade.
    pub fn start_global_fade(&mut self, clock: &WorldTimer, fade_in: i32, wait: f32, length: f32, color: [f32; 3]) {
        if !self.fade_refused_by_panel && self.fade_panel && !self.fade_until_script {
            self.fade.set(fade_in, wait, length, color, snapshot_ms(clock));
            self.started.push((fade_in != 0, wait, length, color));
        }
    }

    /// : the transition's fade panel taken down (ResetFade), unless the script holds it.
    pub fn end_fade(&mut self, clock: &WorldTimer) {
        if self.fade_panel && !self.fade_until_script {
            self.script_fade_out = false;
            self.fade.reset(snapshot_ms(clock));
        }
    }

    /// The pending fade a conversation entry, a bark or a failed start takes: cleared, and
    /// StartGlobalFade(1, 0.0, 1.0, black). True when there was one.
    pub fn take_world_fade(&mut self, clock: &WorldTimer) -> bool {
        if !self.hold_world_fade {
            return false;
        }
        self.hold_world_fade = false;
        self.script_fade_out = false;
        self.start_global_fade(clock, 1, 0.0, 1.0, [0.0; 3]);
        true
    }

    /// The conversation node's fade : a type of 0 is none; 1 and 4
    /// fade to the colour, the others back from it. `bits` are the node's floats as the dialogue holds them.
    pub fn dialog_fade_for(&mut self, kind: u8, color: [u32; 3], delay: u32, length: u32) {
        if kind == 0 || !self.dialog_fade_panel {
            return;
        }
        let fade_in = if kind == 4 || kind == 1 { 0 } else { 1 };
        let color = [f32::from_bits(color[0]), f32::from_bits(color[1]), f32::from_bits(color[2])];
        self.dialog_fade.set(fade_in, f32::from_bits(delay), f32::from_bits(length), color, 0);
        if std::env::var_os("TSL_FADE_TRACE").is_some() {
            println!("cutscene: the conversation's fade: type {kind} (in {fade_in}), colour {color:?}, delay {}, length {}", f32::from_bits(delay), f32::from_bits(length));
        }
    }

    pub fn dialog_panel_alpha_reset(&mut self) {
        let f = &mut self.dialog_fade;
        if std::env::var_os("TSL_FADE_TRACE").is_some() {
            println!("cutscene: the conversation's fade panel is cleared: alpha {} wait {} length {} elapsed {} fade-in {}", f.alpha, f.wait, f.length, f.elapsed, f.fade_in);
        }
        f.alpha = 0.0;
        f.wait = 0.0;
        f.length = 0.0;
        f.elapsed = 0.0;
        f.fade_in = 0;
    }

    /// (IsFadingInDialog): the window has the fade panel and the fade is not done.
    pub fn is_fading_in_dialog(&self) -> bool {
        self.dialog_fade_panel && !self.dialog_fade.is_done()
    }

    /// One frame of the fades: the global one by the snapshot clock, the conversation's by `dt`.
    /// `blocked` is for the global fade.
    pub fn frame(&mut self, clock: &WorldTimer, dt: f32, blocked: bool) {
        if self.fade_panel {
            self.fade.update(snapshot_ms(clock), blocked);
        }
        if self.dialog_fade_panel {
            self.dialog_fade.advance(dt);
        }
    }

    /// The alpha the screen is covered with and its colour: the two fades one over the other (the
    /// global panel is added after the conversation's, so it is drawn on top).
    pub fn covers(&self) -> [(f32, [f32; 3]); 2] {
        [(self.dialog_fade.alpha, self.dialog_fade.color), (self.fade.alpha, self.fade.color)]
    }

    pub fn no_clicks_for(&mut self, clock: &WorldTimer, seconds: f32) {
        if 0.0 < seconds {
            // `ROUND` with the control word's round-toward-zero bits: a truncation of the f32 times 1000.
            let ms = (f64::from(seconds) * 1000.0) as i32 as u32;
            if let Some(now) = clock.world_time() {
                self.no_clicks = Some((now, ms));
            }
        }
    }

    /// : whether clicks are taken. The time since NoClicksFor, when it is under its length, holds them.
    pub fn clicks_allowed(&self, clock: &WorldTimer) -> bool {
        let Some((start, ms)) = self.no_clicks else { return true };
        let Some(now) = clock.world_time() else { return true };
        match clock.subtract(now, start) {
            // SubtractWorldTimes failed (the time is before the start): allowed.
            None => true,
            Some((_, since)) => since >= ms,
        }
    }

    /// CClientExoAppInternal::SetInputClass as SetInputClass the routine calls it.
    pub fn set_input_class(&mut self, class: i32) {
        if (0..6).contains(&class) && self.input_class != class {
            self.input_class = class;
            self.input_clears += 1;
        }
    }

    /// CClientOptions::SetCameraMode.
    pub fn set_camera_mode(&mut self, mode: u8) {
        self.camera_mode = mode;
        if mode == 1 || mode == 0 {
            self.chase_mode = mode;
        }
        self.camera.push(CameraCommand::Mode(mode));
    }

    /// AIActionOrientCamera, after the client has the message: the follow camera's yaw.
    /// The server writes the angle as the node holds it; the client's "yaw %f" is (angle - 1.5707964) * 57.295776.
    pub fn orient_camera(&mut self, angle: f32) {
        let yaw = ((f64::from(angle) - f64::from(1.570_796_4_f32)) * f64::from(57.295_776_f32)) as f32;
        self.camera.push(CameraCommand::Yaw(yaw));
    }

    /// (SetDialogPlaceableCamera): with the global dialog state set, the camera goes to the
    /// placeable camera with this id. The state is the caller's.
    pub fn placeable_camera(&mut self, id: i32, dialog_state: bool) {
        if dialog_state {
            self.camera.push(CameraCommand::Placeable { id, effect: -1 });
        }
    }

    /// PlayRoomAnimation: the viewer plays "scriptloopNN" on the room.
    pub fn play_room_animation(&mut self, room: &str, number: i32) {
        self.rooms.push(RoomAnimation { room: room.to_string(), number: number as u16 });
    }

    pub fn camera_with_id(&self, id: i32) -> Option<&PlaceableCamera> {
        self.cameras.iter().find(|c| c.id == id)
    }

    /// The routines whose handlers are the client's alone. `Some(None)` is a routine answered with no value
    /// `None` one this does not handle. `me` is OBJECT_SELF and `dialog_state` CGuiInGame's.
    pub fn routine(&mut self, clock: &WorldTimer, name: &str, a: &[Value], dialog_state: bool) -> Option<()> {
        match name {
            "SetGlobalFadeIn" | "SetGlobalFadeOut" => {
                let (wait, length) = (float(a, 0)?, float(a, 1)?);
                let color = [float(a, 2)?, float(a, 3)?, float(a, 4)?];
                if name == "SetGlobalFadeIn" {
                    self.fade_until_script = false;
                    self.script_fade_out = false;
                    self.hold_world_fade = false;
                    self.start_global_fade(clock, 1, wait, length, color);
                } else {
                    self.script_fade_out = true;
                    self.start_global_fade(clock, 0, wait, length, color);
                }
            }
            "SetFadeUntilScript" => self.fade_until_script = true,
            "HoldWorldFadeInForDialog" => self.hold_world_fade = true,
            "NoClicksFor" => self.no_clicks_for(clock, float(a, 0)?),
            "SetInputClass" => self.set_input_class(int(a, 0)?),
            "SetCameraMode" => {
                // The object is a player's creature; the mode is a byte.
                self.set_camera_mode(int(a, 0)? as u8);
            }
            "SetDialogPlaceableCamera" => self.placeable_camera(int(a, 0)?, dialog_state),
            "PlayRoomAnimation" => {
                let room = match a.first()? {
                    Value::String(s) => s.clone(),
                    _ => return None,
                };
                self.play_room_animation(&room, int(a, 1)?);
            }
            _ => return None,
        }
        Some(())
    }
}

/// SetCameraFacing's action: the float parameter the routine adds (`angle` times 57.2957763671875 as a float)
/// and the node's integers.
pub fn camera_facing_params(angle: f32) -> f32 {
    (f64::from(angle) * RAD_TO_DEG) as f32
}

pub fn letterbox_step(remaining: i32, dt: f32) -> i32 {
    let dt = if dt > 0.5 { 0.5 } else { dt };
    ((f64::from(remaining) / 0.5) as f32 as f64 * f64::from(dt)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock_at(ms: u64) -> WorldTimer {
        let mut t = WorldTimer::default();
        t.day_ms = 86_400_000;
        t.snapshot = ms * 1000;
        t
    }

    fn f(v: f32) -> Value {
        Value::Float(v)
    }

    /// SetFade's constants: 0x3dcccccd is 0.1f.
    #[test]
    fn set_fade_starts_as_expected() {
        let mut fade = Fade::default();
        fade.set(0, 0.5, 2.0, [1.0, 0.0, 0.0], 7);
        assert_eq!((fade.alpha, fade.wait, fade.length, fade.elapsed), (0.0, 0.5, 2.0, 0.1));
        assert_eq!(fade.last_ms, 7);
        fade.set(1, 0.0, 1.0, [0.0; 3], 9);
        assert_eq!(fade.alpha, 1.0);
        assert_eq!(fade.elapsed.to_bits(), 0x3dcc_cccd);
    }

    /// A fade out: nothing until the wait is past, then (timer - wait) / length up to 1.
    #[test]
    fn a_fade_out_covers_the_screen_after_its_wait() {
        let mut c = Cutscene::default();
        let clock = clock_at(1000);
        c.start_global_fade(&clock, 0, 1.0, 2.0, [0.0; 3]);
        // 0.5 s: the timer is 0.6, still waiting.
        c.fade.update(1500, false);
        assert_eq!(c.fade.alpha, 0.0);
        assert!(!c.fade.is_done());
        // 1.5 s more: the timer is 2.1, (2.1 - 1.0) / 2.0 of the way.
        c.fade.update(3000, false);
        let want = ((f64::from(0.1f32 + 0.5 + 1.5) - 1.0) / 2.0) as f32;
        assert!((c.fade.alpha - want).abs() < 1e-6, "{} vs {want}", c.fade.alpha);
        assert!(c.fade.obscuring());
        // Past the length it holds at 1 and IsFadeDone says so (timer past wait + length).
        c.fade.update(6000, false);
        assert_eq!(c.fade.alpha, 1.0);
        assert!(c.fade.is_done());
    }

    /// A fade in starts covered and clears, never below 0.
    #[test]
    fn a_fade_in_clears_the_screen() {
        let mut c = Cutscene::default();
        let clock = clock_at(0);
        c.routine(&clock, "SetGlobalFadeIn", &[f(0.0), f(1.0), f(0.0), f(0.0), f(0.0)], false).unwrap();
        assert_eq!(c.fade.alpha, 1.0);
        assert!(c.fade.obscuring());
        c.fade.update(500, false);
        let want = (1.0 - f64::from(0.1f32 + 0.5) / 1.0) as f32;
        assert!((c.fade.alpha - want).abs() < 1e-6);
        c.fade.update(1000, false);
        assert_eq!(c.fade.alpha, 0.0);
        assert!(!c.fade.obscuring());
        assert!(c.fade.is_done());
    }

    /// A frame of 5 s or more does not move the timer (the frame limit), and a blocked update only reads the clock.
    #[test]
    fn long_frames_and_blocked_updates_do_not_move_the_fade() {
        let mut fade = Fade::default();
        fade.set(0, 0.0, 10.0, [0.0; 3], 0);
        fade.update(5000, false);
        assert_eq!(fade.elapsed, 0.1);
        // The timer 0.1 is past the wait 0: (0.1 - 0) / 10 as a float, from the step before the limit.
        assert_eq!(fade.alpha, (0.1f64 / 10.0) as f32);
        fade.update(6000, true);
        assert_eq!(fade.elapsed, 0.1);
        assert_eq!(fade.last_ms, 6000);
        fade.update(7000, false);
        assert_eq!(fade.elapsed, 1.1);
    }

    /// A zero length: the fade out is at once complete, the fade in at once clear (the division by zero is infinite).
    #[test]
    fn a_zero_length_fade_is_instant() {
        let mut out = Fade::default();
        out.set(0, 0.0, 0.0, [0.0; 3], 0);
        out.update(100, false);
        assert_eq!(out.alpha, 1.0);
        let mut back = Fade::default();
        back.set(1, 0.0, 0.0, [0.0; 3], 0);
        back.update(100, false);
        assert_eq!(back.alpha, 0.0);
    }

    /// SetFadeUntilScript holds StartGlobalFade off until SetGlobalFadeIn clears it (which then fades).
    #[test]
    fn fade_until_script_blocks_later_fades() {
        let mut c = Cutscene::default();
        let clock = clock_at(0);
        c.routine(&clock, "SetGlobalFadeOut", &[f(0.0), f(1.0), f(0.0), f(0.0), f(0.0)], false).unwrap();
        c.routine(&clock, "SetFadeUntilScript", &[], false).unwrap();
        assert!(c.fade_until_script);
        c.start_global_fade(&clock, 1, 0.0, 1.0, [0.0; 3]);
        assert_eq!(c.started.len(), 1, "the second fade was refused");
        c.end_fade(&clock);
        assert_eq!(c.fade.elapsed, 0.1, "does nothing while the script holds the fade");
        c.routine(&clock, "SetGlobalFadeIn", &[f(0.0), f(1.0), f(0.0), f(0.0), f(0.0)], false).unwrap();
        assert!(!c.fade_until_script);
        assert!(!c.script_fade_out);
        assert_eq!(c.started.len(), 2);
    }

    #[test]
    fn script_fade_out_flag_distinguishes_script_blackout_from_loading_screen_fade() {
        let mut c = Cutscene::default();
        let clock = clock_at(0);
        // Loading screen's own SHOW_FADE / HIDE_FADE calls start_global_fade directly (not a script).
        c.start_global_fade(&clock, 0, 0.0, 0.0, [0.0; 3]);
        assert!(!c.script_fade_out, "loading screen fade-to-black must not arm script_fade_out");
        // An OnEnter script calling SetGlobalFadeOut DOES arm script_fade_out until SetGlobalFadeIn.
        c.routine(&clock, "SetGlobalFadeOut", &[f(0.0), f(0.0), f(0.0), f(0.0), f(0.0)], false).unwrap();
        assert!(c.script_fade_out);
        c.routine(&clock, "SetGlobalFadeIn", &[f(0.0), f(1.0), f(0.0), f(0.0), f(0.0)], false).unwrap();
        assert!(!c.script_fade_out);
    }

    /// The colour is the routine's R, G, B in the order the handler pops them.
    #[test]
    fn the_fade_takes_the_routines_colour() {
        let mut c = Cutscene::default();
        let clock = clock_at(0);
        c.routine(&clock, "SetGlobalFadeOut", &[f(0.25), f(3.0), f(0.1), f(0.2), f(0.3)], false).unwrap();
        assert_eq!(c.started, vec![(false, 0.25, 3.0, [0.1, 0.2, 0.3])]);
        assert_eq!(c.fade.color, [0.1, 0.2, 0.3]);
    }

    /// HoldWorldFadeInForDialog: the next entry fades in from black over a second, once.
    #[test]
    fn the_held_world_fade_comes_once() {
        let mut c = Cutscene::default();
        let clock = clock_at(0);
        assert!(!c.take_world_fade(&clock));
        c.routine(&clock, "HoldWorldFadeInForDialog", &[], false).unwrap();
        assert!(c.take_world_fade(&clock));
        assert_eq!(c.started, vec![(true, 0.0, 1.0, [0.0; 3])]);
        assert!(!c.take_world_fade(&clock));
    }

    /// : the node's fade types 1 and 4 fade out, the others in; the wait flag 8 holds until it is done.
    #[test]
    fn a_nodes_fade_runs_and_is_waited_for() {
        let mut c = Cutscene { dialog_fade_panel: true, ..Cutscene::default() };
        assert!(!c.is_fading_in_dialog());
        c.dialog_fade_for(3, [0; 3], 0.0f32.to_bits(), 2.0f32.to_bits());
        assert_eq!(c.dialog_fade.fade_in, 1);
        assert_eq!(c.dialog_fade.alpha, 1.0);
        assert!(c.is_fading_in_dialog());
        let clock = clock_at(0);
        for _ in 0..30 {
            c.frame(&clock, 0.1, false);
        }
        assert_eq!(c.dialog_fade.alpha, 0.0);
        assert!(!c.is_fading_in_dialog());
        c.dialog_fade_for(1, [0; 3], 0.0f32.to_bits(), 1.0f32.to_bits());
        assert_eq!(c.dialog_fade.fade_in, 0);
        c.dialog_fade_for(4, [0; 3], 0.0f32.to_bits(), 1.0f32.to_bits());
        assert_eq!(c.dialog_fade.fade_in, 0);
        c.dialog_fade_for(0, [0; 3], 0, 0);
        assert_eq!(c.dialog_fade.fade_in, 0, "type 0 starts nothing");
        // SetPanelAlpha: a fade to black that has run is cleared whole, its colour kept.
        c.dialog_fade_for(4, [0; 3], 0.0f32.to_bits(), 1.0f32.to_bits());
        c.dialog_fade.advance(2.0);
        assert_eq!(c.dialog_fade.alpha, 1.0, "the fade to black ran its length");
        c.dialog_panel_alpha_reset();
        assert_eq!((c.dialog_fade.alpha, c.dialog_fade.wait, c.dialog_fade.length, c.dialog_fade.elapsed, c.dialog_fade.fade_in), (0.0, 0.0, 0.0, 0.0, 0));
        assert!(c.dialog_fade.is_done(), "no fade runs");
    }

    /// NoClicksFor: seconds become truncated milliseconds; clicks are refused until they pass; 0 or less does nothing.
    #[test]
    fn no_clicks_holds_the_clicks_for_its_length() {
        let mut c = Cutscene::default();
        let mut clock = clock_at(0);
        clock.start_time = 1000;
        c.routine(&clock, "NoClicksFor", &[f(0.0)], false).unwrap();
        assert!(c.no_clicks.is_none());
        c.routine(&clock, "NoClicksFor", &[f(1.2345)], false).unwrap();
        assert_eq!(c.no_clicks.map(|n| n.1), Some(1234));
        assert!(!c.clicks_allowed(&clock));
        clock.snapshot = 1233 * 1000;
        assert!(!c.clicks_allowed(&clock));
        clock.snapshot = 1234 * 1000;
        assert!(c.clicks_allowed(&clock));
    }

    /// SetInputClass takes 0 to 5, clears the queue only on a change.
    #[test]
    fn input_class_changes_clear_the_input() {
        let mut c = Cutscene::default();
        let clock = clock_at(0);
        c.routine(&clock, "SetInputClass", &[Value::Int(0)], false).unwrap();
        assert_eq!(c.input_clears, 0);
        c.routine(&clock, "SetInputClass", &[Value::Int(2)], false).unwrap();
        c.routine(&clock, "SetInputClass", &[Value::Int(2)], false).unwrap();
        c.routine(&clock, "SetInputClass", &[Value::Int(6)], false).unwrap();
        c.routine(&clock, "SetInputClass", &[Value::Int(-1)], false).unwrap();
        assert_eq!((c.input_class, c.input_clears), (2, 1));
    }

    /// CClientOptions::SetCameraMode keeps for modes 0 and 1 only.
    #[test]
    fn camera_mode_keeps_the_chase_mode_for_0_and_1() {
        let mut c = Cutscene::default();
        c.set_camera_mode(1);
        c.set_camera_mode(4);
        assert_eq!((c.camera_mode, c.chase_mode), (4, 1));
        c.set_camera_mode(0);
        assert_eq!((c.camera_mode, c.chase_mode), (0, 0));
    }

    /// The facing: the routine's float times 57.2957763671875 as an f32, the client's yaw (angle - pi/2) * 57.295776.
    #[test]
    fn the_camera_facing_is_converted_as_the_handler_and_the_client_do() {
        let p = camera_facing_params(1.5);
        assert_eq!(p.to_bits(), ((1.5f64 * 57.295_776_367_187_5) as f32).to_bits());
        let mut c = Cutscene::default();
        c.orient_camera(std::f32::consts::FRAC_PI_2);
        assert_eq!(c.camera, vec![CameraCommand::Yaw(0.0)]);
        c.orient_camera(std::f32::consts::PI);
        let CameraCommand::Yaw(y) = c.camera[1] else { panic!() };
        assert!((y - 90.0).abs() < 1e-3, "{y}");
    }

    /// SetDialogPlaceableCamera only works with a conversation up; PlayRoomAnimation queues the room's animation.
    #[test]
    fn placeable_cameras_and_rooms_are_requests() {
        let mut c = Cutscene::default();
        let clock = clock_at(0);
        c.cameras.push(PlaceableCamera { id: 3, fov: 45.0, ..Default::default() });
        c.routine(&clock, "SetDialogPlaceableCamera", &[Value::Int(3)], false).unwrap();
        assert!(c.camera.is_empty());
        c.routine(&clock, "SetDialogPlaceableCamera", &[Value::Int(3)], true).unwrap();
        assert_eq!(c.camera, vec![CameraCommand::Placeable { id: 3, effect: -1 }]);
        assert_eq!(c.camera_with_id(3).map(|p| p.fov), Some(45.0));
        assert!(c.camera_with_id(9).is_none());
        c.routine(&clock, "PlayRoomAnimation", &[Value::String("Room1".into()), Value::Int(2)], false).unwrap();
        assert_eq!(c.rooms, vec![RoomAnimation { room: "Room1".into(), number: 2 }]);
    }

    #[test]
    fn the_letterbox_bar_eases_out() {
        // 100 px to go at 30 frames a second: 2 * 100 / 30 = 6.67, cut to 6; a long frame counts as half a second.
        assert_eq!(letterbox_step(100, 1.0 / 30.0), 6);
        assert_eq!(letterbox_step(100, 3.0), 100);
        assert_eq!(letterbox_step(0, 0.1), 0);
    }

    /// A malformed call (a missing argument) is left to the caller.
    #[test]
    fn a_short_argument_list_is_declined() {
        let mut c = Cutscene::default();
        let clock = clock_at(0);
        assert!(c.routine(&clock, "SetGlobalFadeIn", &[f(0.0)], false).is_none());
        assert!(c.routine(&clock, "GetGlobalNumber", &[], false).is_none());
    }

    #[test]
    fn dialog_panel_alpha_reset_clears_active_fade() {
        let mut c = Cutscene::default();
        c.dialog_fade_panel = true;
        c.dialog_fade_for(3, [0.0f32.to_bits(); 3], 0.0f32.to_bits(), 2.0f32.to_bits());
        assert!(!c.dialog_fade.is_done());
        c.dialog_panel_alpha_reset();
        assert!(c.dialog_fade.is_done());
        assert_eq!(c.dialog_fade.alpha, 0.0);
        assert!(!c.is_fading_in_dialog());
    }

    #[test]
    fn set_global_fade_in_clears_hold_world_fade_and_fade_until_script() {
        let mut c = Cutscene::default();
        let clock = clock_at(0);
        c.routine(&clock, "SetFadeUntilScript", &[], false).unwrap();
        c.hold_world_fade = true;
        c.script_fade_out = true;
        assert!(c.fade_until_script && c.hold_world_fade && c.script_fade_out);
        c.routine(&clock, "SetGlobalFadeIn", &[f(0.0), f(2.0), f(0.0), f(0.0), f(0.0)], false).unwrap();
        assert!(!c.hold_world_fade, "SetGlobalFadeIn must clear hold_world_fade (106per T3-M4 intro)");
        assert!(!c.fade_until_script, "SetGlobalFadeIn must clear fade_until_script");
        assert!(!c.script_fade_out, "SetGlobalFadeIn must clear script_fade_out");
    }
}
