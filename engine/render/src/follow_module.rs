//! CSWCModule's camera functions around the stick camera, over
//! [`ModuleHost`]:

use tsl_world::crt::through_x87;

use crate::follow_state::{Q, SavedCamera, StickCamera, V3, d, zdir};
use crate::head_turn::{quaternion_pitch, quaternion_yaw, yaw_pitch_roll};

/// The camera behaviours' types.
pub const STICK: u32 = 0x106a;
pub const DIALOG: u32 = 0x106d;
pub const FREE_LOOK: u32 = 0x106e;
pub const DEATH: u32 = 0x106f;
pub const COMBAT: u32 = 0x1070;
pub const NAVIGATE: u32 = 0x1071;
/// CAurBehaviorCameraFollow.
pub const AURORA_FOLLOW: u32 = 0x3ed;

pub const MODE_STICK: u32 = 3;
pub const MODE_DIALOG: u32 = 4;
pub const MODE_FREE_LOOK: u32 = 5;
pub const MODE_COMBAT: u32 = 6;
pub const MODE_NAVIGATE: u32 = 7;

/// The free look camera's fields the input functions touch (CSWCameraFreeLook, 0x106e):
/// (AcclTiltCamera's), (its turn speed, read) and (the mouse's tilt).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FreeLook {
    pub f24: f32,
    pub speed: f32,
    pub f38: f32,
}

/// CSWCModule's camera fields.
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleCamera {
    /// : the camera mode.
    pub mode: u32,
    /// : where the followed part was when CAurBehaviorCameraFollow took it.
    pub follow_spot: V3,
    pub f64: V3,
    pub f74: V3,
    pub followed: u32,
    pub f8c: u32,
    /// : bit 0 set by a turn or tilt of CAurBehaviorCameraFollow.
    pub flags: u32,
    pub f94: f32,
    pub f98: f32,
    /// : a turn reached CAurBehaviorCameraFollow.
    pub f100: u32,
    /// : the stick camera's saved settings (SaveCameraSettings; `kind` 0: none saved).
    pub saved: SavedCamera,
    pub hook: bool,
    pub animation: String,
}

impl Default for ModuleCamera {
    fn default() -> ModuleCamera {
        ModuleCamera {
            mode: MODE_STICK,
            follow_spot: [0.0; 3],
            f64: [0.0; 3],
            f74: [0.0; 3],
            followed: 0x7f00_0000,
            f8c: 0,
            flags: 0,
            f94: 0.0,
            f98: 0.0,
            f100: 0,
            saved: SavedCamera { kind: 0, f4: 0, followed: false, style_row: -1, f14: 0, eye_height: 0.0, f1c: -1, tilt: 0.0 },
            hook: false,
            animation: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraCreatureParts {
    pub f68: u32,
    pub head: f32,
    pub offset: f32,
}

impl CameraCreatureParts {
    /// The eye height as SetCameraFollow and RestoreCamera add it: `head + (double)offset`, a float.
    pub fn eye_height(&self) -> f32 {
        (d(self.head) + d(self.offset)) as f32
    }
}

/// What CSWCModule's camera functions ask of the world, in the game's order.
pub trait ModuleHost {
    /// CClientExoApp::GetCombatMode.
    fn combat_mode(&mut self) -> bool;
    /// CClientOptions, the camera mode SetCameraMode last set.
    fn options_camera_mode(&mut self) -> u8;
    /// CClientOptions::SetCameraMode.
    fn set_camera_mode(&mut self, mode: u8);
    fn has_behaviour(&mut self, kind: u32) -> bool;
    fn current_behaviour(&mut self) -> Option<u32>;
    fn current_placement(&mut self) -> (V3, Q);
    /// The stick camera (0x106a) when there is one.
    fn stick(&mut self) -> Option<&mut StickCamera>;
    /// The free look camera (0x106e), the navigate camera's and (0x1071), the combat
    /// camera's (0x1070) when there is one.
    fn free_look(&mut self) -> Option<&mut FreeLook>;
    fn navigate(&mut self) -> Option<&mut [f32; 2]>;
    fn combat_camera(&mut self) -> Option<&mut f32>;
    /// on the combat camera with a turn.
    fn combat_swing(&mut self, turn: f32);
    /// CSWBehaviorCameraCombat::PutAtDesiredLocation.
    fn combat_put_at_desired_location(&mut self);
    fn follow_data(&mut self) -> Option<&mut [f32; 3]>;
    fn has_player_creature(&mut self) -> bool;
    fn set_player_f460(&mut self, value: f32);
    fn player_orientation(&mut self) -> Q;
    fn roll(&mut self, q: Q) -> f32;
    fn set_player_direction(&mut self, direction: V3);
    fn set_server_direction(&mut self, direction: V3) -> bool;
    /// A new stick camera on the party leader (CSWParty::GetCharacter(0)) built by the follow
    /// constructor with the module's style, or None without a leader; the leader's parts.
    fn new_stick_on_leader(&mut self) -> Option<(StickCamera, CameraCreatureParts)>;
    /// The party leader's parts (and its camera part into the saved settings' SafePointer).
    fn leader_parts(&mut self) -> Option<CameraCreatureParts>;
    /// A stick camera built by the restoring constructor from `saved`.
    fn new_stick_restored(&mut self, saved: &SavedCamera) -> StickCamera;
    /// A stick camera on the creature `id` built by the follow constructor, or None without the
    /// creature (CClientExoApp::GetCreatureByGameObjectID); its parts.
    fn new_stick_on(&mut self, id: u32) -> Option<(StickCamera, CameraCreatureParts)>;
    /// The creature `id`'s parts, None without it.
    fn creature_parts(&mut self, id: u32) -> Option<CameraCreatureParts>;
    /// (cli-gui-camera-modes'): the spot the stick camera puts the camera at.
    fn stick_spot(&mut self) -> V3;
    /// (cli-gui-camera-modes'): the stick camera's followed part swapped to the
    /// creature's camera part.
    fn swap_followed(&mut self, keep: u32);
    /// The camera holder's SetPosition.
    fn set_holder_position(&mut self, p: V3);
    /// The free look camera built on the party leader / from the saved settings.
    fn new_free_look_on_leader(&mut self) -> bool;
    fn new_free_look_restored(&mut self);
    /// The camera object's SetBehaviour with the camera just built (the stick
    /// camera given back).
    fn set_current_stick(&mut self, stick: StickCamera);
    fn set_current_free_look(&mut self);
    /// CSWBehaviorCameraCombat built on the camera object, CSWBehaviorCameraDialog
    /// with `param`; then, after SetCameraMode, the camera object's SetBehaviour
    /// with the camera just built.
    fn new_combat_camera(&mut self);
    fn new_dialog_camera(&mut self, param: u32);
    fn set_current_new(&mut self);
    fn place_camera_object(&mut self, position: V3, orientation: Q);
    /// (cli-gui-camera-modes').
    fn after_restore(&mut self);
    /// SetCameraFollow outside the stick mode: the client object `id`, its part
    /// and that part's node all there.
    fn follow_node(&mut self, id: u32) -> bool;
    /// The camera object there: it follows the node and the node's position
    /// comes back.
    fn follow_node_attach(&mut self) -> Option<V3>;
    fn aurora_follow(&mut self) -> Option<&mut AuroraFollow>;
    /// lockcamera(0): the cheat console's camera lock is on.
    fn camera_locked(&mut self) -> bool;
    fn follow_globals(&mut self) -> [f32; 4];
    /// CSWCCreature::UpdateShadowBlob on the creature `id` (the one followed before) and on the
    /// node's part's creature.
    fn update_shadows(&mut self, old: u32);
    fn set_clip(&mut self, near: f32, far: f32);
    fn hook_to_area(&mut self);
    fn object_part_exists(&mut self, id: u32) -> bool;
    fn hook_place(&mut self, position: V3, orientation: Q);
    fn camera_on_hook(&mut self);
    fn hook_reset(&mut self);
    fn hook_animation_length(&mut self, name: &str) -> f32;
    fn hook_play(&mut self, name: &str, speed: f32, mode: u32, start: f32);
    fn dialog_wait(&mut self, delay: f32);
}

/// CAurBehaviorCameraFollow's data as SetCameraFollow sets it (its own offsets).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AuroraFollow {
    pub f24: V3,
    pub f30: f32,
    pub f38: f32,
    pub f3c: f32,
    pub f44: f32,
    pub f58: f32,
    pub f5c: f32,
    pub f60: f32,
    pub f64: f32,
    pub f68: f32,
    pub f6c: f32,
}

impl ModuleCamera {
    pub fn mouse_yaw(&mut self, turn: f32, dt: f32, host: &mut impl ModuleHost) {
        if host.combat_mode() {
            if let Some(c) = host.combat_camera() {
                *c = 0.0;
                host.combat_swing(through_x87(-turn));
            }
            return;
        }
        match self.mode {
            MODE_STICK => {
                if let Some(s) = host.stick() {
                    s.turn = through_x87(turn);
                    s.axis = 0.0;
                }
            }
            MODE_FREE_LOOK => {
                let Some(speed) = host.free_look().map(|f| f.speed) else { return };
                let step = free_look_step(turn, speed, dt);
                if host.has_player_creature() {
                    host.set_player_f460(0.0);
                    let q = host.player_orientation();
                    let roll = host.roll(q);
                    let pitch = quaternion_pitch(q);
                    let heading = (d(quaternion_yaw(q)) + d(step)) as f32;
                    let turned = yaw_pitch_roll(heading, pitch, roll);
                    host.set_player_direction(zdir(turned));
                    host.set_server_direction(zdir(turned));
                }
            }
            MODE_NAVIGATE => {
                if let Some(n) = host.navigate() {
                    n[0] = negated_times_60(turn);
                }
            }
            _ => {
                if let Some(data) = host.follow_data() {
                    data[0] = (d(data[0]) + d(turn)) as f32;
                    self.f98 = through_x87(data[0]);
                }
                if turn != 0.0 {
                    self.f100 = 1;
                    self.flags |= 1;
                }
            }
        }
    }

    pub fn rotate_keys(&mut self, axis: f32, dt: f32, host: &mut impl ModuleHost) {
        if host.combat_mode() {
            if host.combat_camera().is_some() {
                host.combat_swing(0.0);
                if let Some(c) = host.combat_camera() {
                    *c = through_x87(-axis);
                }
            }
            return;
        }
        match self.mode {
            MODE_STICK => {
                if let Some(s) = host.stick() {
                    s.turn = 0.0;
                    s.axis = through_x87(axis);
                }
            }
            MODE_FREE_LOOK => {
                let Some(speed) = host.free_look().map(|f| f.speed) else { return };
                let _unused = free_look_step(axis, speed, dt);
                if host.has_player_creature() {
                    host.set_player_f460(through_x87(-axis));
                }
            }
            MODE_NAVIGATE => {
                if let Some(n) = host.navigate() {
                    n[0] = negated_times_60(axis);
                }
            }
            _ => {
                if let Some(data) = host.follow_data() {
                    data[0] = (d(data[0]) + d(axis)) as f32;
                    self.f98 = through_x87(data[0]);
                }
                if axis != 0.0 {
                    self.f100 = 1;
                    self.flags |= 1;
                }
            }
        }
    }

    pub fn mouse_tilt(&mut self, tilt: f32, host: &mut impl ModuleHost) {
        match self.mode {
            MODE_STICK => {
                if let Some(s) = host.stick() {
                    s.tilt_input = through_x87(tilt);
                }
            }
            MODE_FREE_LOOK => {
                if let Some(f) = host.free_look() {
                    f.f38 = through_x87(tilt);
                }
            }
            MODE_NAVIGATE => {
                if let Some(n) = host.navigate() {
                    n[1] = negated_times_60(tilt);
                }
            }
            _ => {
                if let Some(data) = host.follow_data() {
                    data[2] = (d(data[2]) + d(tilt)) as f32;
                    self.f94 = through_x87(data[2]);
                }
                self.flags |= (tilt != 0.0) as u32;
            }
        }
    }

    pub fn accl_tilt(&mut self, tilt: f32, host: &mut impl ModuleHost) {
        match self.mode {
            MODE_STICK => {
                if let Some(s) = host.stick() {
                    s.tilt_input = through_x87(-tilt);
                }
            }
            MODE_FREE_LOOK => {
                if let Some(f) = host.free_look() {
                    f.f24 = through_x87(-tilt);
                }
            }
            MODE_NAVIGATE => {
                host.navigate();
            }
            _ => {}
        }
    }

    /// The stick camera's settings saved into when the options' camera mode is the stick
    /// one and there is a stick camera.
    fn save_stick(&mut self, host: &mut impl ModuleHost) {
        if host.options_camera_mode() == MODE_STICK as u8
            && let Some(s) = host.stick()
        {
            self.saved = s.save_settings();
        }
    }

    /// CSWCModule::SetCombatCamera (0x7f6fb0): the stick camera's settings saved, the combat
    /// camera built, the options' camera mode 6, the combat camera current. Returns 1.
    pub fn set_combat_camera(&mut self, host: &mut impl ModuleHost) -> u32 {
        self.save_stick(host);
        host.new_combat_camera();
        host.set_camera_mode(MODE_COMBAT as u8);
        host.set_current_new();
        1
    }

    pub fn start_dialog_camera(&mut self, param: u32, host: &mut impl ModuleHost) {
        self.save_stick(host);
        host.new_dialog_camera(param);
        host.set_camera_mode(MODE_DIALOG as u8);
        host.set_current_new();
    }

    pub fn make_dialog_hook(&mut self, resref: &[u8]) -> bool {
        if self.hook || resref.first().is_none_or(|&b| b == 0) {
            return false;
        }
        self.hook = true;
        true
    }

    /// CSWCModule::RestoreCamera: after another camera, the follow camera again.
    ///
    /// In combat: the combat camera (SetCombatCamera) put at its desired location; 1. With no
    /// saved settings: the options' camera mode 3; 0. Otherwise the current camera's placement
    /// is taken (the origin and no turn without one), the stick camera starts on its first
    /// frame after the dialogue or free look cameras, and is placed where the combat camera was
    /// after it. In the stick, free look or navigate modes: without a saved followed part, a
    /// stick (saved kind 0) or free look (1) camera on the party leader; with one, the saved part
    /// becomes the leader's and the restoring constructor builds the stick camera (mode 3) or the
    /// free look's (mode 5). Then and the options' camera mode; 1. Otherwise 0.
    pub fn restore_camera(&mut self, host: &mut impl ModuleHost) -> u32 {
        if host.combat_mode() {
            self.set_combat_camera(host);
            if host.has_behaviour(COMBAT) {
                host.combat_put_at_desired_location();
            }
            return 1;
        }
        if self.saved.kind == 0 {
            host.set_camera_mode(MODE_STICK as u8);
            return 0;
        }
        let (mut position, mut orientation): (V3, Q) = ([0.0; 3], [1.0, 0.0, 0.0, 0.0]);
        if host.current_behaviour().is_some() {
            (position, orientation) = host.current_placement();
        }
        let current = host.current_behaviour();
        let first = matches!(current, Some(DIALOG) | Some(FREE_LOOK)) as u32;
        let from_combat = current == Some(COMBAT);
        if !matches!(self.mode, MODE_STICK | MODE_FREE_LOOK | MODE_NAVIGATE) || self.saved.kind == 0 {
            return 0;
        }
        if !self.saved.followed {
            match self.saved.f4 {
                0 => {
                    if let Some((mut stick, parts)) = host.new_stick_on_leader() {
                        stick.f68 = parts.f68;
                        stick.eye_height = parts.eye_height();
                        if from_combat {
                            place(&mut stick, position, orientation, host);
                        }
                        stick.first_frame = first;
                        host.set_current_stick(stick);
                    }
                }
                1 if host.new_free_look_on_leader() => host.set_current_free_look(),
                _ => {}
            }
        } else {
            match self.saved.f4 {
                0 => {
                    if let Some(parts) = host.leader_parts() {
                        self.saved.f14 = parts.f68;
                        self.saved.eye_height = parts.eye_height();
                    }
                    let mut stick = host.new_stick_restored(&self.saved);
                    if from_combat {
                        place(&mut stick, position, orientation, host);
                    }
                    stick.first_frame = first;
                    host.set_current_stick(stick);
                    self.mode = MODE_STICK;
                }
                1 => {
                    host.new_free_look_restored();
                    host.set_current_free_look();
                    self.mode = MODE_FREE_LOOK;
                }
                _ => {}
            }
        }
        host.after_restore();
        host.set_camera_mode(self.mode as u8);
        1
    }

    pub fn set_camera_follow(&mut self, id: u32, keep: u32, host: &mut impl ModuleHost) -> bool {
        if host.combat_mode() {
            return false;
        }
        if self.mode != MODE_STICK {
            return self.set_aurora_follow(id, keep, host);
        }
        let Some(parts) = host.creature_parts(id) else { return false };
        if !host.has_behaviour(STICK)
            && let Some((stick, _)) = host.new_stick_on(id)
        {
            host.set_current_stick(stick);
        }
        let spot = host.stick_spot();
        if let Some(s) = host.stick() {
            s.f68 = parts.f68;
            s.eye_height = parts.eye_height();
        }
        host.swap_followed(keep);
        self.followed = id;
        if keep == 0 {
            host.set_holder_position(spot);
            if let Some(s) = host.stick() {
                s.p50 = spot;
            }
        }
        true
    }
}

impl ModuleCamera {
    fn set_aurora_follow(&mut self, id: u32, keep: u32, host: &mut impl ModuleHost) -> bool {
        if !host.follow_node(id) {
            return false;
        }
        let old = self.followed;
        self.followed = id;
        self.f8c = keep;
        if let Some(spot) = host.follow_node_attach() {
            self.follow_spot = spot;
            let [g1c, g20, g24, g28] = host.follow_globals();
            let (f64_, f74) = (self.f64, self.f74);
            if let Some(data) = host.aurora_follow() {
                data.f44 = through_x87(g28);
                data.f38 = 750.0;
            }
            // lockcamera(0) comes after those two stores.
            let locked = host.aurora_follow().is_some() && host.camera_locked();
            if let Some(data) = host.aurora_follow() {
                if locked {
                    data.f58 = 1.0;
                    data.f64 = 1.0;
                }
                data.f5c = through_x87(g24);
                data.f60 = through_x87(g28);
                data.f68 = through_x87(g1c);
                data.f6c = through_x87(g20);
                if f74[0] != 0.0 {
                    data.f30 = through_x87(f74[0]);
                    data.f3c = through_x87(f74[1]);
                    data.f44 = through_x87(f74[2]);
                }
                data.f24 = f64_;
            }
            host.update_shadows(old);
        }
        true
    }

    pub fn place_dialog_hook(&mut self, animation: u16, delay: f32, id: u32, host: &mut impl ModuleHost) -> f32 {
        if id == 0x7f00_0000 || !self.hook {
            return 0.0;
        }
        self.save_stick(host);
        host.set_clip(0.1, 10000.0);
        host.hook_to_area();
        if !host.object_part_exists(id) {
            return 0.0;
        }
        host.hook_place([0.0; 3], [1.0, 0.0, 0.0, 0.0]);
        host.camera_on_hook();
        self.animation = crate::dialog_camera::camera_animation_name(animation);
        host.hook_reset();
        let mut length = host.hook_animation_length(&self.animation);
        if length <= 0.0 {
            length = 0.0;
        }
        let mode = if crate::dialog_camera::camera_animation_loops(animation) { 2 } else { 3 };
        host.hook_play(&self.animation, 1.0, mode, 0.0);
        if delay > 0.0 {
            host.dialog_wait(delay);
        }
        length
    }
}

/// on a camera being restored (StickCamera::place over the module's host).
fn place(stick: &mut StickCamera, position: V3, orientation: Q, host: &mut impl ModuleHost) {
    stick.p38 = position;
    stick.p50 = position;
    stick.commanded = orientation;
    host.place_camera_object(position, orientation);
}

/// as the navigate camera's inputs store it. The
/// x87 keeps a NaN's flipped sign through the multiply; Rust's `-x * 60.0` may be folded into
/// `x * -60.0`, which doesn't, so a NaN is answered here.
pub fn negated_times_60(x: f32) -> f32 {
    if x.is_nan() {
        return f32::from_bits(through_x87(x).to_bits() ^ 0x8000_0000);
    }
    (-d(x) * 60.0) as f32
}

/// The free look's turn step as the mouse's yaw and the rotate keys compute it: x = turn / 2
/// held to ±30 (doubles), then × −x, a float.
pub fn free_look_step(turn: f32, speed: f32, dt: f32) -> f32 {
    let half = d(turn) * 0.5;
    let first = if half > 30.0 { 30.0 } else { half };
    let x = if first < -30.0 { -30.0 } else if half > 30.0 { 30.0 } else { half };
    ((d(through_x87(speed)) * d(dt)) * -x) as f32
}

/// in the stick mode: the mouse's turn into, the axis cleared.
pub fn mouse_yaw_stick(stick: &mut StickCamera, turn: f32) {
    stick.turn = through_x87(turn);
    stick.axis = 0.0;
}

pub fn rotate_keys_stick(stick: &mut StickCamera, axis: f32) {
    stick.turn = 0.0;
    stick.axis = through_x87(axis);
}

pub fn mouse_tilt_stick(stick: &mut StickCamera, tilt: f32) {
    stick.tilt_input = through_x87(tilt);
}

/// CSWCModule::AcclTiltCamera in the stick mode: the joystick's tilt, negated, into.
pub fn accl_tilt_stick(stick: &mut StickCamera, tilt: f32) {
    stick.tilt_input = through_x87(-tilt);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::follow_state::WORDS;

    fn stick() -> StickCamera {
        StickCamera::from_words(&[0; WORDS])
    }

    const PARTS: CameraCreatureParts = CameraCreatureParts { f68: 0x55, head: 1.25, offset: 0.1 };

    #[derive(Default)]
    struct Host {
        combat: bool,
        options_mode: u8,
        stick: Option<StickCamera>,
        current: Option<u32>,
        placement: (V3, Q),
        combat_there: bool,
        leader: bool,
        creature: bool,
        node: bool,
        camera_object: bool,
        data: Option<AuroraFollow>,
        locked: bool,
        part: bool,
        length: f32,
        calls: Vec<String>,
    }

    impl Host {
        fn log(&mut self, s: impl Into<String>) {
            self.calls.push(s.into());
        }
    }

    impl ModuleHost for Host {
        fn combat_mode(&mut self) -> bool {
            self.combat
        }
        fn options_camera_mode(&mut self) -> u8 {
            self.options_mode
        }
        fn set_camera_mode(&mut self, mode: u8) {
            self.log(format!("SetCameraMode {mode}"));
        }
        fn has_behaviour(&mut self, kind: u32) -> bool {
            match kind {
                STICK => self.stick.is_some(),
                COMBAT => self.combat_there,
                _ => false,
            }
        }
        fn current_behaviour(&mut self) -> Option<u32> {
            self.current
        }
        fn current_placement(&mut self) -> (V3, Q) {
            self.placement
        }
        fn stick(&mut self) -> Option<&mut StickCamera> {
            self.stick.as_mut()
        }
        fn free_look(&mut self) -> Option<&mut FreeLook> {
            None
        }
        fn navigate(&mut self) -> Option<&mut [f32; 2]> {
            None
        }
        fn combat_camera(&mut self) -> Option<&mut f32> {
            None
        }
        fn combat_swing(&mut self, _turn: f32) {}
        fn combat_put_at_desired_location(&mut self) {
            self.log("PutAtDesiredLocation");
        }
        fn follow_data(&mut self) -> Option<&mut [f32; 3]> {
            None
        }
        fn has_player_creature(&mut self) -> bool {
            false
        }
        fn set_player_f460(&mut self, _value: f32) {}
        fn player_orientation(&mut self) -> Q {
            [1.0, 0.0, 0.0, 0.0]
        }
        fn roll(&mut self, _q: Q) -> f32 {
            0.0
        }
        fn set_player_direction(&mut self, _direction: V3) {}
        fn set_server_direction(&mut self, _direction: V3) -> bool {
            false
        }
        fn new_stick_on_leader(&mut self) -> Option<(StickCamera, CameraCreatureParts)> {
            self.log("new stick on the leader");
            self.leader.then(|| (stick(), PARTS))
        }
        fn leader_parts(&mut self) -> Option<CameraCreatureParts> {
            self.log("the leader's parts");
            self.leader.then_some(PARTS)
        }
        fn new_stick_restored(&mut self, saved: &SavedCamera) -> StickCamera {
            self.log(format!("new stick restored {:#x} {}", saved.f14, saved.eye_height));
            stick()
        }
        fn new_stick_on(&mut self, id: u32) -> Option<(StickCamera, CameraCreatureParts)> {
            self.log(format!("new stick on {id:#x}"));
            Some((stick(), PARTS))
        }
        fn creature_parts(&mut self, _id: u32) -> Option<CameraCreatureParts> {
            self.creature.then_some(PARTS)
        }
        fn stick_spot(&mut self) -> V3 {
            [4.0, 5.0, 6.0]
        }
        fn swap_followed(&mut self, keep: u32) {
            self.log(format!("{keep}"));
        }
        fn set_holder_position(&mut self, p: V3) {
            self.log(format!("holder at {p:?}"));
        }
        fn new_free_look_on_leader(&mut self) -> bool {
            self.log("new free look on the leader");
            self.leader
        }
        fn new_free_look_restored(&mut self) {
            self.log("new free look restored");
        }
        fn set_current_stick(&mut self, stick: StickCamera) {
            self.log(format!("SetBehaviour stick first {}", stick.first_frame));
            self.stick = Some(stick);
        }
        fn set_current_free_look(&mut self) {
            self.log("SetBehaviour free look");
        }
        fn new_combat_camera(&mut self) {
            self.log("new combat camera");
        }
        fn new_dialog_camera(&mut self, param: u32) {
            self.log(format!("new dialog camera {param}"));
        }
        fn set_current_new(&mut self) {
            self.log("SetBehaviour new");
        }
        fn place_camera_object(&mut self, position: V3, orientation: Q) {
            self.log(format!("placed {position:?} {orientation:?}"));
        }
        fn after_restore(&mut self) {
            self.log("internal");
        }
        fn follow_node(&mut self, _id: u32) -> bool {
            self.node
        }
        fn follow_node_attach(&mut self) -> Option<V3> {
            self.camera_object.then_some([7.0, 8.0, 9.0])
        }
        fn aurora_follow(&mut self) -> Option<&mut AuroraFollow> {
            self.data.as_mut()
        }
        fn camera_locked(&mut self) -> bool {
            let after = self.data.is_some_and(|d| d.f38 == 750.0);
            self.log(format!("lockcamera after the stores {after}"));
            self.locked
        }
        fn follow_globals(&mut self) -> [f32; 4] {
            [5.0, 20.0, 1.0, 50.0]
        }
        fn update_shadows(&mut self, old: u32) {
            self.log(format!("UpdateShadowBlob {old:#x}"));
        }
        fn set_clip(&mut self, near: f32, far: f32) {
            self.log(format!("clip {near} {far}"));
        }
        fn hook_to_area(&mut self) {
            self.log("hook in the area");
        }
        fn object_part_exists(&mut self, _id: u32) -> bool {
            self.part
        }
        fn hook_place(&mut self, position: V3, orientation: Q) {
            self.log(format!("hook at {position:?} {orientation:?}"));
        }
        fn camera_on_hook(&mut self) {
            self.log("camerahook");
        }
        fn hook_reset(&mut self) {
            self.log("hook reset");
        }
        fn hook_animation_length(&mut self, name: &str) -> f32 {
            self.log(format!("length of {name}"));
            self.length
        }
        fn hook_play(&mut self, name: &str, speed: f32, mode: u32, start: f32) {
            self.log(format!("play {name} {speed} {mode} {start}"));
        }
        fn dialog_wait(&mut self, delay: f32) {
            self.log(format!("wait {delay}"));
        }
    }

    fn saved(f4: u32, followed: bool) -> SavedCamera {
        SavedCamera { kind: 1, f4, followed, style_row: 2, f14: 9, eye_height: 1.0, f1c: -1, tilt: 3.0 }
    }

    fn eye() -> f32 {
        (1.25f64 + f64::from(0.1f32)) as f32
    }

    #[test]
    fn restore_in_combat_builds_the_combat_camera() {
        let mut m = ModuleCamera::default();
        let mut h = Host { combat: true, options_mode: 3, stick: Some(stick()), combat_there: true, ..Host::default() };
        h.stick.as_mut().unwrap().f68 = 0x77;
        assert_eq!(m.restore_camera(&mut h), 1);
        assert_eq!(h.calls, ["new combat camera", "SetCameraMode 6", "SetBehaviour new", "PutAtDesiredLocation"]);
        // SaveCameraSettings ran on the stick camera (the options' mode 3).
        assert_eq!((m.saved.kind, m.saved.f14), (1, 0x77));
    }

    #[test]
    fn restore_without_saved_settings_sets_the_stick_mode() {
        let mut m = ModuleCamera::default();
        let mut h = Host::default();
        assert_eq!(m.restore_camera(&mut h), 0);
        assert_eq!(h.calls, ["SetCameraMode 3"]);
    }

    #[test]
    fn restore_in_the_dialogue_mode_does_nothing() {
        let mut m = ModuleCamera { mode: MODE_DIALOG, saved: saved(0, false), ..ModuleCamera::default() };
        let mut h = Host { leader: true, ..Host::default() };
        assert_eq!(m.restore_camera(&mut h), 0);
        assert!(h.calls.is_empty());
    }

    #[test]
    fn restore_on_the_leader_after_a_conversation() {
        // stays 7 (the navigate mode) and is what SetCameraMode gets.
        let mut m = ModuleCamera { mode: MODE_NAVIGATE, saved: saved(0, false), ..ModuleCamera::default() };
        let mut h = Host { leader: true, current: Some(DIALOG), ..Host::default() };
        assert_eq!(m.restore_camera(&mut h), 1);
        assert_eq!(h.calls, ["new stick on the leader", "SetBehaviour stick first 1", "internal", "SetCameraMode 7"]);
        let s = h.stick.unwrap();
        assert_eq!(s.f68, 0x55);
        // (float)(head + (double)offset).
        assert_eq!(s.eye_height.to_bits(), eye().to_bits());
        assert_eq!(m.mode, MODE_NAVIGATE);
    }

    #[test]
    fn restore_without_a_leader_still_finishes() {
        let mut m = ModuleCamera { saved: saved(1, false), ..ModuleCamera::default() };
        let mut h = Host { current: Some(FREE_LOOK), ..Host::default() };
        assert_eq!(m.restore_camera(&mut h), 1);
        assert_eq!(h.calls, ["new free look on the leader", "internal", "SetCameraMode 3"]);
    }

    #[test]
    fn restore_from_saved_settings_after_the_combat_camera() {
        let mut m = ModuleCamera { mode: MODE_FREE_LOOK, saved: saved(0, true), ..ModuleCamera::default() };
        let q = [0.5, 0.5, 0.5, 0.5];
        let mut h = Host { leader: true, current: Some(COMBAT), placement: ([1.0, 2.0, 3.0], q), ..Host::default() };
        assert_eq!(m.restore_camera(&mut h), 1);
        assert_eq!(
            h.calls,
            [
                "the leader's parts".to_string(),
                format!("new stick restored 0x55 {}", eye()),
                "placed [1.0, 2.0, 3.0] [0.5, 0.5, 0.5, 0.5]".to_string(),
                "SetBehaviour stick first 0".to_string(),
                "internal".to_string(),
                "SetCameraMode 3".to_string(),
            ]
        );
        let s = h.stick.unwrap();
        assert_eq!((s.p38, s.p50, s.commanded), ([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], q));
        assert_eq!(m.mode, MODE_STICK);
    }

    #[test]
    fn restore_the_free_look_from_saved_settings() {
        let mut m = ModuleCamera { saved: saved(1, true), ..ModuleCamera::default() };
        let mut h = Host::default();
        assert_eq!(m.restore_camera(&mut h), 1);
        assert_eq!(h.calls, ["new free look restored", "SetBehaviour free look", "internal", "SetCameraMode 5"]);
        assert_eq!(m.mode, MODE_FREE_LOOK);
    }

    #[test]
    fn the_combat_and_dialogue_cameras_save_only_from_the_stick_mode() {
        let mut m = ModuleCamera::default();
        let mut h = Host { options_mode: 4, stick: Some(stick()), ..Host::default() };
        assert_eq!(m.set_combat_camera(&mut h), 1);
        assert_eq!(m.saved.kind, 0);
        m.start_dialog_camera(9, &mut h);
        assert_eq!(h.calls, ["new combat camera", "SetCameraMode 6", "SetBehaviour new", "new dialog camera 9", "SetCameraMode 4", "SetBehaviour new"]);
        assert_eq!(m.saved.kind, 0);
    }

    #[test]
    fn set_camera_follow_in_the_stick_mode() {
        let mut m = ModuleCamera::default();
        let mut h = Host { creature: true, ..Host::default() };
        assert!(m.set_camera_follow(0x12, 0, &mut h));
        assert_eq!(h.calls, ["new stick on 0x12", "SetBehaviour stick first 0", "0", "holder at [4.0, 5.0, 6.0]"]);
        let s = h.stick.unwrap();
        assert_eq!((s.f68, s.p50), (0x55, [4.0, 5.0, 6.0]));
        assert_eq!(s.eye_height.to_bits(), eye().to_bits());
        assert_eq!(m.followed, 0x12);
        // Kept: the camera stays where it is; a stick camera is there, so none is built.
        h.calls.clear();
        h.stick.as_mut().unwrap().p50 = [0.0; 3];
        assert!(m.set_camera_follow(0x13, 1, &mut h));
        assert_eq!(h.calls, ["1"]);
        assert_eq!(h.stick.unwrap().p50, [0.0; 3]);
        // No creature, or combat: nothing.
        let mut h = Host::default();
        assert!(!m.set_camera_follow(0x14, 0, &mut h));
        let mut h = Host { combat: true, creature: true, ..Host::default() };
        assert!(!m.set_camera_follow(0x14, 0, &mut h));
        assert!(h.calls.is_empty());
        assert_eq!(m.followed, 0x13);
    }

    #[test]
    fn set_camera_follow_with_the_aurora_follow_camera() {
        let mut m = ModuleCamera { mode: MODE_DIALOG, followed: 0x20, f64: [1.0, 2.0, 3.0], ..ModuleCamera::default() };
        let mut h = Host { node: true, camera_object: true, data: Some(AuroraFollow::default()), locked: true, ..Host::default() };
        assert!(m.set_camera_follow(0x21, 1, &mut h));
        assert_eq!(h.calls, ["lockcamera after the stores true", "UpdateShadowBlob 0x20"]);
        let d = h.data.unwrap();
        assert_eq!((d.f38, d.f44, d.f58, d.f64, d.f5c, d.f60, d.f68, d.f6c), (750.0, 50.0, 1.0, 1.0, 1.0, 50.0, 5.0, 20.0));
        assert_eq!((d.f24, d.f30), ([1.0, 2.0, 3.0], 0.0));
        assert_eq!((m.followed, m.f8c, m.follow_spot), (0x21, 1, [7.0, 8.0, 9.0]));
        for x in [f32::NAN, -2.0] {
            let mut m = ModuleCamera { mode: MODE_COMBAT, f74: [x, 6.0, 7.0], ..ModuleCamera::default() };
            let mut h = Host { node: true, camera_object: true, data: Some(AuroraFollow::default()), ..Host::default() };
            m.set_camera_follow(1, 0, &mut h);
            let d = h.data.unwrap();
            assert_eq!((d.f30.to_bits(), d.f3c, d.f44, d.f58), (x.to_bits(), 6.0, 7.0, 0.0));
        }
        // Without the camera object: the ids only.
        let mut m = ModuleCamera { mode: MODE_DIALOG, ..ModuleCamera::default() };
        let mut h = Host { node: true, ..Host::default() };
        assert!(m.set_camera_follow(5, 2, &mut h));
        assert!(h.calls.is_empty());
        assert_eq!((m.followed, m.f8c), (5, 2));
        let mut h = Host::default();
        assert!(!m.set_camera_follow(6, 0, &mut h));
        assert_eq!(m.followed, 5);
    }

    #[test]
    fn the_dialogue_hook_needs_a_first_byte() {
        let mut m = ModuleCamera::default();
        assert!(!m.make_dialog_hook(&[0, b'a', b'b']));
        assert!(!m.make_dialog_hook(&[]));
        assert!(m.make_dialog_hook(b"camhook"));
        assert!(m.hook);
        assert!(!m.make_dialog_hook(b"camhook2"));
    }

    #[test]
    fn the_dialogue_hook_plays_the_camera_animation() {
        let mut m = ModuleCamera { hook: true, ..ModuleCamera::default() };
        let mut h = Host { options_mode: 3, stick: Some(stick()), part: true, length: 2.5, ..Host::default() };
        let length = m.place_dialog_hook(1003, 0.5, 7, &mut h);
        assert_eq!(length, 2.5);
        let name = crate::dialog_camera::camera_animation_name(1003);
        assert_eq!(m.animation, name);
        assert_eq!(m.saved.kind, 1);
        assert_eq!(
            h.calls,
            [
                "clip 0.1 10000".to_string(),
                "hook in the area".to_string(),
                "hook at [0.0, 0.0, 0.0] [1.0, 0.0, 0.0, 0.0]".to_string(),
                "camerahook".to_string(),
                "hook reset".to_string(),
                format!("length of {name}"),
                format!("play {name} 1 3 0"),
                "wait 0.5".to_string(),
            ]
        );
        // A looping animation (0x578..0x6bf) plays in mode 2; a length not above 0 is +0 (-0
        // too), a NaN stays; no wait for a NaN or negative delay.
        for (length, delay, out) in [(-1.0f32, 0.0f32, 0.0f32), (-0.0, f32::NAN, 0.0), (f32::NAN, -1.0, f32::NAN)] {
            let mut h = Host { part: true, length, ..Host::default() };
            let got = m.place_dialog_hook(0x578, delay, 7, &mut h);
            assert_eq!(got.to_bits(), out.to_bits());
            assert!(h.calls.iter().any(|c| c.ends_with(" 1 2 0")));
            assert!(!h.calls.iter().any(|c| c.starts_with("wait")));
        }
        // OBJECT_INVALID, no hook, or the object's part missing: 0.
        let mut h = Host { part: true, length: 1.0, ..Host::default() };
        assert_eq!(m.place_dialog_hook(1003, 0.0, 0x7f00_0000, &mut h), 0.0);
        assert!(h.calls.is_empty());
        let mut h = Host { length: 1.0, ..Host::default() };
        assert_eq!(m.place_dialog_hook(1003, 0.0, 7, &mut h), 0.0);
        assert_eq!(h.calls, ["clip 0.1 10000", "hook in the area"]);
        let mut none = ModuleCamera::default();
        assert_eq!(none.place_dialog_hook(1003, 0.0, 7, &mut h), 0.0);
    }

    #[test]
    fn the_navigate_inputs_keep_a_nans_flipped_sign() {
        assert_eq!(negated_times_60(f32::from_bits(0x7fc0_0000)).to_bits(), 0xffc0_0000);
        assert_eq!(negated_times_60(f32::from_bits(0xff80_0001)).to_bits(), 0x7fc0_0001);
        assert_eq!(negated_times_60(0.5), -30.0);
    }

    #[test]
    fn the_free_look_step_holds_the_turn_to_thirty() {
        // x = turn / 2 held to +-30, then (speed * dt) * -x.
        assert_eq!(free_look_step(100.0, 2.0, 0.5), -30.0);
        assert_eq!(free_look_step(-100.0, 2.0, 0.5), 30.0);
        assert_eq!(free_look_step(10.0, 2.0, 0.5), -5.0);
    }
}
