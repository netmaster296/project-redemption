//! In the game's order:

use crate::dialog_look::{DISTANCE, INVALID, turn};
use crate::ingame_dialog::InGameDialog;
use crate::pick::normalize;

/// The default field of view of a placed camera whose entry isn't in the list.
pub const PLACED_FOV: f32 = 55.0;
/// The camera behaviour asks the module's camera object for.
pub const DIALOG_BEHAVIOUR: u32 = 0x106d;
/// The appearance type whose close-up range is a quarter metre longer (appearance.2da row 0x235).
pub const RANGE_APPEARANCE: u16 = 0x235;
/// The node animation a speaker without one in the current list is taken to play (0x2736).
pub const SPEAKER_PAUSE: u16 = 0x2736;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraSlot {
    pub id: i32,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub pitch: f32,
    pub height: f32,
    pub fov: u32,
    pub f2c: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlacedCamera {
    pub on: u32,
    pub position: [u32; 3],
    pub f10c: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineCamera {
    /// The camera angle (param_2).
    pub angle: i32,
    /// The CameraList id an angle 6 places (param_3).
    pub camera_id: i32,
    /// The camera and target heights (param_4, param_5) receives by address.
    pub camera_height: u32,
    pub target_height: u32,
    /// The wait flags.
    pub wait: u32,
    /// The video effect (param_7; -1 and -2 none).
    pub effect: i32,
}

pub fn fpu(bits: u32) -> u32 {
    let nan = bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0;
    if nan { bits | 0x0040_0000 } else { bits }
}

pub trait LookHost {
    /// A client object (CSWCObject / CSWCCreature).
    type Obj: Copy;
    /// A server object (CSWSObject / CSWSCreature).
    type Server: Copy;

    /// (on CClientExoApp): the game object of a client id.
    fn object(&mut self, id: u32) -> Option<Self::Obj>;
    /// Its virtual method: the CSWCObject.
    fn client_object(&mut self, o: Self::Obj) -> Option<Self::Obj>;
    /// virtual method: the CSWCCreature.
    fn creature(&mut self, o: Self::Obj) -> Option<Self::Obj>;
    fn id(&self, o: Self::Obj) -> u32;
    fn position(&self, o: Self::Obj) -> [f32; 3];
    fn facing(&self, o: Self::Obj) -> [f32; 3];
    /// CSWCCreature : the walking speed.
    fn walk_speed(&self, c: Self::Obj) -> f32;
    /// CSWCCreature::LookAt(id, distance): whether the head took it.
    fn look_at(&mut self, c: Self::Obj, id: u32, distance: f32) -> bool;
    /// CSWCCreature::GetHeadTurnHorizontal.
    fn head_turn_horizontal(&mut self, c: Self::Obj) -> f32;
    /// CSWCCreature::SetLockOrientationToObject(id, flag).
    fn lock_orientation(&mut self, c: Self::Obj, id: u32, flag: u32);
    /// CServerExoApp::ClientToServerObjectId.
    fn client_to_server(&mut self, id: u32) -> u32;
    /// : the server's object of an id.
    fn server_object(&mut self, id: u32) -> Option<Self::Server>;
    /// Its virtual method: the CSWSCreature.
    fn server_creature(&mut self, s: Self::Server) -> Option<Self::Server>;
    /// CSWSCreature::SetLockOrientationToObject(id, flag).
    fn server_lock_orientation(&mut self, s: Self::Server, id: u32, flag: u32);
    /// CSWSObject::SetOrientation(&v).
    fn server_set_orientation(&mut self, s: Self::Server, v: [f32; 3]);
    /// The client creature's : the facing it turns to standing.
    fn set_standing_facing(&mut self, c: Self::Obj, v: [f32; 3]);
    /// The client creature's virtual method (CSWCObject::SetOrientation(&v)).
    fn set_orientation(&mut self, c: Self::Obj, v: [f32; 3]);
    fn animated_cut(&mut self) -> bool;
    fn dialog_camera(&mut self) -> bool;
    /// CClientExoApp::GetInGameGui, then CGuiInGame::IsFireForgetDialogAnimation.
    fn in_game_gui(&mut self);
    fn is_fire_and_forget(&mut self, animation: u16) -> bool;
    /// CGuiInGame::IsLoopingDialogAnimation.
    fn is_looping(&mut self, animation: u16) -> bool;
    fn close_up_range(&mut self, row: i32) -> Option<f32>;
    fn appearance(&mut self, id: u32) -> Option<u16>;
    fn is_dialog_camera_active(&mut self) -> bool;
    /// : the conversation's DLG is "carth" (LoadDialog sets it).
    fn carth(&self) -> bool;
    /// +4, +8: the carth conversation's camera offsets (floats' bits).
    fn set_carth_offsets(&mut self, v: [u32; 3]);
    fn camera_setup(&mut self, speaker: u32, listener: u32, angle: i32, camera_height: u32, target_height: u32, range: u32);
    fn place_camera(&mut self, angle: i32, position: [u32; 3], orientation: [u32; 4], fov: u32);
    /// (on CClientExoApp).
    fn video_effect(&mut self, effect: i32);
    /// CClientExoApp::DisableVideoEffect.
    fn disable_video_effect(&mut self);
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn neg(v: [f32; 3]) -> [f32; 3] {
    v.map(|c| -c)
}

impl InGameDialog {
    /// (module comment): the looks and turns of the line's talkers, then its camera.
    pub fn looks<H: LookHost>(&mut self, host: &mut H, line: LineCamera) {
        for id in [self.talkers.speaker_before, self.talkers.listener_before] {
            if let Some(o) = host.object(id)
                && let Some(c) = host.creature(o)
            {
                host.look_at(c, INVALID, 0.0);
            }
        }
        if line.angle == 5 && self.talkers.speaker_before != INVALID {
            self.talkers.speaker = self.talkers.speaker_before;
            self.talkers.listener = self.talkers.listener_before;
        }
        if !host.animated_cut() && self.panel_3c != self.panel_44 && !self.turn_talkers(host) {
            // Even when an off-screen telepathic speaker (e.g. Kreia across Peragus/Korriban)
            // cannot be turned in-scene, the line's CamVidEffect (row 3 Clairvoyance / row 6
            // ClairvoyanceFull) MUST still be applied!
            if line.effect != -1 {
                self.effect(host, line.effect);
            }
            return;
        }
        if line.angle != 5 {
            self.line_camera(host, line);
        } else if line.effect != -1 {
            // Angle 5 (e.g. Korriban `kreia_kr.dlg` Force telepathy) preserves camera angle
            // without running `line_camera`, so apply its CamVidEffect explicitly.
            self.effect(host, line.effect);
        }
        self.wait_flags = line.wait;
        self.f18c = 0;
    }

    /// The talkers' part (step 3): false where the engine would read through a missing object.
    fn turn_talkers<H: LookHost>(&mut self, host: &mut H) -> bool {
        let Some(os) = host.object(self.talkers.speaker) else { return false };
        let speaker = host.client_object(os);
        let Some(ol) = host.object(self.talkers.listener) else { return false };
        let listener = host.client_object(ol);
        let (Some(s), Some(l)) = (speaker, listener) else { return true };
        let d = normalize(sub(host.position(s), host.position(l)));
        self.turn_one(host, l, s, d);
        self.turn_one(host, s, l, neg(d));
        true
    }

    /// One talker `me` turning to `other` (`facing_other` the body's orientation without a look).
    /// A NaN walking speed turns nobody, as the game's compare (hence the negated comparison).
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    fn turn_one<H: LookHost>(&self, host: &mut H, me: H::Obj, other: H::Obj, facing_other: [f32; 3]) {
        let mut facing = host.facing(me);
        if !self.may_turn(host.id(me)) {
            return;
        }
        let Some(c) = host.creature(me) else { return };
        if !(host.walk_speed(c) > 0.0) {
            return;
        }
        let looks = self.may_look(host.id(me));
        if looks {
            let arc = host.head_turn_horizontal(c);
            facing = turn(facing, host.position(me), host.position(other), arc);
        }
        host.lock_orientation(c, INVALID, 0);
        let server = host.client_to_server(host.id(me));
        let server = host.server_object(server);
        if let Some(s) = server
            && let Some(sc) = host.server_creature(s)
        {
            host.server_lock_orientation(sc, INVALID, 0);
        }
        let facing = if looks && host.look_at(c, host.id(other), DISTANCE) { facing } else { facing_other };
        if let Some(s) = server
            && let Some(sc) = host.server_creature(s)
        {
            host.server_set_orientation(sc, facing);
        }
        host.set_standing_facing(c, normalize(facing));
        host.set_orientation(c, facing);
    }

    /// Step 4: the line's camera, for every angle but 5.
    fn line_camera<H: LookHost>(&mut self, host: &mut H, line: LineCamera) {
        let behaviour = host.dialog_camera();
        if line.angle == 6 {
            if behaviour {
                self.place(host, line);
                self.effect(host, line.effect);
            }
            return;
        }
        if !behaviour {
            return;
        }
        let mut range = 0.0f32;
        if line.angle == 1 {
            let animation = self.anim_now.iter().find(|s| s.0 == self.talkers.speaker).map_or(SPEAKER_PAUSE, |s| s.1);
            host.in_game_gui();
            if host.is_fire_and_forget(animation) || host.is_looping(animation) {
                range = host.close_up_range(i32::from(animation) - 10000).unwrap_or(0.0);
                if f64::from(range) < 0.001 && f64::from(range) > -0.001 {
                    range = 0.0;
                }
                if host.appearance(self.talkers.speaker) == Some(RANGE_APPEARANCE) {
                    range = (f64::from(range) + 0.25) as f32;
                }
                if range == 0.0 {
                    self.close_up_range = 0;
                }
            }
            let held = f32::from_bits(self.close_up_range);
            if held > 0.0 {
                range = held;
            } else {
                self.close_up_range = fpu(range.to_bits());
            }
        } else {
            self.close_up_range = 0;
        }
        if !host.is_dialog_camera_active() && host.carth() {
            let speaker = host.appearance(self.talkers.speaker).unwrap_or(0);
            let listener = host.appearance(self.talkers.listener).unwrap_or(0);
            let offsets = match (speaker, listener, line.angle) {
                (0x121, 0x122, 3) => [0, 0x3f80_0000, 0x428c_0000],
                (0x16b, 0x122, 3) => [0x3e4c_cccd, 0x3f80_0000, 0x428c_0000],
                (0x122, 0x16b, 2) => [0x3e4c_cccd, 0x3f80_0000, 0x428c_0000],
                (0x122, 0x121, 2) => [0x3f4c_cccd, 0x3f19_999a, 0x42f0_0000],
                _ => [0; 3],
            };
            host.set_carth_offsets(offsets);
        }
        host.camera_setup(self.talkers.speaker, self.talkers.listener, line.angle, line.camera_height, line.target_height, fpu(range.to_bits()));
        self.effect(host, line.effect);
    }

    /// Angle 6: the CameraList entry of the line's camera id (the first), else the origin facing
    /// +Y with a 55 degree view.
    fn place<H: LookHost>(&mut self, host: &mut H, line: LineCamera) {
        use crate::aur_math::roll;
        use crate::head_turn::{quaternion_pitch, quaternion_yaw, yaw_pitch_roll};
        let (mut position, mut orientation, fov, f10c) = self.camera_slot_view(line.camera_id);
        if !host.is_dialog_camera_active() && host.carth() {
            position[0] = (f64::from(position[0]) + 2.0) as f32;
            position[1] = (f64::from(position[1]) - 6.0) as f32;
            position[2] = (f64::from(position[2]) + 0.5) as f32;
            let r = roll(orientation);
            let pitch = quaternion_pitch(orientation);
            let yaw = (f64::from(quaternion_yaw(orientation)) + 110.0) as f32;
            orientation = yaw_pitch_roll(yaw, pitch, r);
        }
        let position = position.map(f32::to_bits);
        host.place_camera(line.angle, position, orientation.map(f32::to_bits), fpu(fov));
        self.placed = PlacedCamera { on: 1, position, f10c };
    }

    pub(crate) fn camera_slot_view(&self, camera_id: i32) -> ([f32; 3], [f32; 4], u32, u32) {
        use crate::aur_math::roll;
        use crate::head_turn::{quaternion_pitch, quaternion_yaw, yaw_pitch_roll};
        let mut position = [0.0f32; 3];
        let mut orientation = [1.0f32, 0.0, 0.0, 0.0];
        let mut fov = PLACED_FOV.to_bits();
        let mut f10c = 0u32;
        if let Some(slot) = self.cameras.iter().find(|c| c.id == camera_id) {
            position = slot.position;
            position[2] += slot.height;
            orientation = slot.orientation;
            let r = roll(orientation);
            let pitch = (f64::from(quaternion_pitch(orientation)) + f64::from(slot.pitch)) as f32;
            orientation = yaw_pitch_roll(quaternion_yaw(orientation), pitch, r);
            fov = fpu(slot.fov);
            f10c = fpu(slot.f2c);
        }
        (position, orientation, fov, f10c)
    }

    /// The line's video effect: -1 is -2; -2 turns the effect off unless holds it.
    pub(crate) fn effect<H: LookHost>(&self, host: &mut H, effect: i32) {
        let effect = if effect == -1 { -2 } else { effect };
        if effect != -2 {
            host.video_effect(effect);
        } else if self.effect_held == 0 {
            host.disable_video_effect();
        }
    }
}

#[cfg(test)]
#[path = "dialog_orient_tests.rs"]
mod tests;
