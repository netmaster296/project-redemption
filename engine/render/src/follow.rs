//! The game's follow camera: CSWCameraOnAStick, the camera "on a
//! stick" behind the player, which --play uses in place of the free camera.
//!
//! Each frame: the commanded orientation turns by the frame's input (the
//! rotate keys through the yaw's RK4 with the ini's Keyboard Camera DPS, Acceleration and
//! Deceleration; mouse look by the mouse's travel at once, the RK4 fed the travel over the mouse
//! sensitivity so it coasts after; a combat target framed 15° aside); the stick's end
//! is the target (the creature's feet raised by the eye height) less the stick
//! along the stick's yaw, the stick closing half its gap to the style's DISTANCE each frame and
//! HEIGHT above the target; the collision keeps it out of the creatures and pulls
//! it in by the deepest of four rays; then it looks at the creature (Control_SetCameraOrientation:
//! the yaw toward it, the pitch 90 + the tilt, the tilt held to −TILTUP..TILTDOWN, which pins it
//! in every KOTOR II style but QAVis).
//!
//! Angles are the engine's: `Yaw(v) = atan2(−x, y)` in degrees (0 looks along +Y, 90 along
//! −X), a pitch of 90 is level and less looks down (YawPitchRoll's pitch is about X).

use glam::{Vec2, Vec3};
use tsl_formats::twoda::TwoDA;
use tsl_walkmesh::{MeshRef, Placement, RoomMesh};
use tsl_world::object::{normalize, yaw};

use crate::camera::Camera;
use crate::follow_state::{NO_TARGET, Q, StickCamera, StickGlobals, StickHost, V3, WORDS};
use crate::head_turn::{quaternion_yaw, yaw_pitch_roll};

/// camerastyle.2da's row, as reads it when the area's style is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraStyle {
    /// DISTANCE: the stick's length (m_fDist).
    pub distance: f32,
    /// SPEED (m_fSpeed; the stick camera's frame doesn't read it).
    pub speed: f32,
    /// PITCH: m_fPresetPitch, the constructor's tilt (held by TILTUP/TILTDOWN at once) and the
    /// save thumbnail's pitch.
    pub pitch: f32,
    /// TILTUP and TILTDOWN: the tilt's bounds, −TILTUP..TILTDOWN.
    pub tilt_up: f32,
    pub tilt_down: f32,
    /// HEIGHT: how far above the target the camera sits (m_fHeight).
    pub height: f32,
    /// TILTSPEED and ROTATION (read; the frame doesn't use them).
    pub tilt_speed: f32,
    pub rotation: f32,
    /// VIEWANGLE: the vertical field of view (0 → 55).
    pub view_angle: f32,
}

impl Default for CameraStyle {
    /// camerastyle.2da's DEFAULT row.
    fn default() -> CameraStyle {
        CameraStyle { distance: 3.2, speed: 20.0, pitch: 83.0, tilt_up: 10.0, tilt_down: -10.0, height: 0.45, tilt_speed: 30.0, rotation: 180.0, view_angle: 55.0 }
    }
}

impl CameraStyle {
    /// Row `row` of camerastyle.2da, each cell as C2DA::GetFLOATEntry reads it ((float)atof; an
    /// empty or missing cell is 0). An unknown row, or no table: here the DEFAULT row (the game's
    /// falls back to distance 6.25, speed 20, pitch 80, height 3.5 without the table
    /// and reads nothing for a row past the table's).
    pub fn from_table(table: Option<&TwoDA>, row: usize) -> CameraStyle {
        let d = CameraStyle::default();
        let Some(t) = table.filter(|t| row < t.rows()) else { return d };
        let get = |column: &str| t.get(row, column).map_or(0.0, |v| tsl_world::crt::to_f32(tsl_world::crt::atof(v.trim().as_bytes())));
        let view_angle = get("viewangle");
        CameraStyle {
            distance: get("distance"),
            speed: get("speed"),
            pitch: get("pitch"),
            tilt_up: get("tiltup"),
            tilt_down: get("tiltdown"),
            height: get("height"),
            tilt_speed: get("tiltspeed"),
            rotation: get("rotation"),
            view_angle: if view_angle == 0.0 { 55.0 } else { view_angle },
        }
    }

    /// The column reads (its names), 0 for any other.
    fn column(&self, column: &str) -> f32 {
        match column {
            "DISTANCE" => self.distance,
            "SPEED" => self.speed,
            "PITCH" => self.pitch,
            "TILTUP" => self.tilt_up,
            "TILTDOWN" => self.tilt_down,
            "HEIGHT" => self.height,
            "TILTSPEED" => self.tilt_speed,
            "ROTATION" => self.rotation,
            "VIEWANGLE" => self.view_angle,
            _ => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraOptions {
    pub dps: f32,
    pub acceleration: f32,
    pub deceleration: f32,
    pub sensitivity: f32,
}

impl Default for CameraOptions {
    /// The install's ini.
    fn default() -> CameraOptions {
        CameraOptions { dps: 200.0, acceleration: 500.0, deceleration: 2000.0, sensitivity: 44.0 }
    }
}

impl CameraOptions {
    /// CClientOptions::GetMouseSenSetting on the ini's number as the options byte
    /// (CExoString::AsINT, stored as a byte): `(b / 100) × 45 + 10`, a float.
    pub fn mouse_sensitivity(&self) -> f32 {
        let byte = (self.sensitivity as i32) as u8;
        ((f64::from(byte) / 100.0) * 45.0 + 10.0) as f32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FollowInput {
    /// Mouse look: the frame's turn in degrees (the
    /// game's sensitivity × the mouse's x travel) and tilt (sensitivity × y / 10).
    pub mouse_look: bool,
    pub turn: f32,
    pub tilt: f32,
    pub axis: f32,
    /// Where the combat target (`FollowCamera::target`) stands this frame (the client object's
    /// lookup); None while it doesn't exist.
    pub target_position: Option<Vec3>,
}

/// What the camera's rays can hit: the first point along the segment, nearest `from`.
pub trait CameraRays {
    fn first_hit(&self, from: Vec3, to: Vec3) -> Option<Vec3>;

    /// The area's creatures as sees them: where each stands, its pathfinding
    /// radius and its camera radius
    fn creatures(&self) -> Vec<CameraCreature> {
        Vec::new()
    }
}

/// A creature the camera keeps out of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraCreature {
    pub position: Vec3,
    pub radius: f32,
    pub camera_radius: f32,
}

impl CameraCreature {
    /// One standing at `position` with its pathfinding and camera radii.
    pub fn at(position: [f32; 3], radius: f32, camera_radius: f32) -> CameraCreature {
        CameraCreature { position: Vec3::from(position), radius, camera_radius }
    }
}

/// The rooms' walkmeshes, the Gobs Scene::virtual method tests
/// (doors and the placeables whose model sets the 0x400 class bit, against their
/// drawn triangles as they stand now) and the creatures' camera circles. Without a scene, the
/// closed doors' walkmeshes stand in for the doors.
pub struct AreaRays<'a> {
    /// None: no area to walk on (`World::Server` with no server area handed in): the rooms meet nothing.
    pub walkmesh: Option<&'a tsl_walkmesh::Area>,
    pub sim: Option<&'a crate::area::SimArea>,
    pub scene: Option<&'a crate::scene::Scene>,
    /// appearance.2da, for the creatures' radii.
    pub appearance: Option<&'a TwoDA>,
}

impl CameraRays for AreaRays<'_> {
    fn first_hit(&self, from: Vec3, to: Vec3) -> Option<Vec3> {
        let mut best: Option<(f32, Vec3)> = None;
        let debug = std::env::var_os("TSL_CAMERA_DEBUG").is_some();
        let mut consider = |mesh: RoomMesh<'_>, what: String| {
            if let Ok(Some(hit)) = mesh.any_hit(from.to_array(), to.to_array()) {
                let p = Vec3::from(hit.point);
                let d = p.distance_squared(from);
                if debug {
                    eprintln!("  {what} face {} at {p:?}", hit.face);
                }
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, p));
                }
            }
        };
        if let Some(walkmesh) = self.walkmesh {
            for room in 0..walkmesh.rooms.len() {
                if let Some(mesh) = walkmesh.room_mesh(room) {
                    consider(mesh, format!("room {room} {}", walkmesh.rooms[room].model));
                }
            }
        }
        match (self.scene, self.sim) {
            (Some(scene), _) => {
                if let Some((p, what)) = scene.camera_ray(from, to) {
                    if debug {
                        eprintln!("  {what} at {p:?}");
                    }
                    let d = p.distance_squared(from);
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, p));
                    }
                }
            }
            (None, Some(sim)) => {
                for (id, walkmesh) in &sim.walkmeshes {
                    let tsl_sim::area::ObjectWalkmesh::Door(meshes) = walkmesh else { continue };
                    let Some(tsl_sim::Thing::Door(door)) = sim.get(*id) else { continue };
                    if door.current_open_state != tsl_sim::door::CLOSED {
                        continue;
                    }
                    let Some(closed) = &meshes[0] else { continue };
                    let placement = Placement { position: door.object.position(), offset: closed.position, orientation: door.orientation_quaternion.map(f32::from_bits) };
                    consider(RoomMesh::new(MeshRef::from(closed).placed(placement), DOOR_MASKS), format!("door {:#x} {:?}", id.0, String::from_utf8_lossy(&door.object.tag)));
                }
            }
            (None, None) => {}
        }
        best.map(|(_, p)| p)
    }

    fn creatures(&self) -> Vec<CameraCreature> {
        let Some(sim) = self.sim else { return Vec::new() };
        let number = |row: usize, column: &str| self.appearance.and_then(|t| t.get(row, column)).and_then(|v| v.trim().parse::<f32>().ok());
        sim.things()
            .filter_map(|t| match t {
                tsl_sim::Thing::Creature(c) => Some(c),
                _ => None,
            })
            .map(|c| {
                // : PERSPACE (else 0.6), CREPERSPACE, CAMERASPACE (else CREPERSPACE).
                let row = c.data.stats.appearance_type as usize;
                let radius = number(row, "perspace").unwrap_or(0.6);
                let personal = number(row, "creperspace").unwrap_or(0.6);
                CameraCreature { position: Vec3::from(c.data.object.position()), radius, camera_radius: number(row, "cameraspace").unwrap_or(personal) }
            })
            .collect()
    }
}

/// Door walkmeshes check every material (their GetWalkCheckMaterialMask).
const DOOR_MASKS: tsl_walkmesh::MaterialMasks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: u32::MAX, line_of_sight: 0, all: u32::MAX };

impl<'a> crate::player::Ground<'a> {
    /// What the camera's rays meet on this ground (the walkmeshes and the creatures only).
    pub fn rays(self) -> AreaRays<'a> {
        match self {
            crate::player::Ground::Sim(sim) => AreaRays { walkmesh: Some(&sim.walkmesh), sim: Some(sim), scene: None, appearance: None },
            crate::player::Ground::Walls(area) => AreaRays { walkmesh: Some(area), sim: None, scene: None, appearance: None },
            crate::player::Ground::None => AreaRays { walkmesh: None, sim: None, scene: None, appearance: None },
        }
    }

    /// What the camera's rays meet on this ground and in `scene` (its doors and placeables).
    pub fn rays_in(self, scene: &'a crate::scene::Scene, appearance: Option<&'a TwoDA>) -> AreaRays<'a> {
        AreaRays { scene: Some(scene), appearance, ..self.rays() }
    }
}

impl crate::player::World {
    /// What the camera's rays meet in this world (the walkmeshes and the creatures only); `World::Server` meets nothing
    /// without the server's area (`Ground::rays`).
    pub fn rays(&self) -> AreaRays<'_> {
        self.ground(None).rays()
    }

    /// What the camera's rays meet in this world and `scene` (its doors and placeables).
    pub fn rays_in<'a>(&'a self, scene: &'a crate::scene::Scene, appearance: Option<&'a TwoDA>) -> AreaRays<'a> {
        self.ground(None).rays_in(scene, appearance)
    }
}

/// Nothing in the way.
pub struct NoRays;

impl CameraRays for NoRays {
    fn first_hit(&self, _from: Vec3, _to: Vec3) -> Option<Vec3> {
        None
    }
}

/// The creatures as walks them: the area's object list sorted by x (here only the
/// creatures, in a stable sort by x; ids 1, 2,... in that order).
struct CameraCrowd(Vec<CameraCreature>);

impl tsl_walkmesh::AreaObjects for CameraCrowd {
    fn count(&self) -> usize {
        self.0.len()
    }
    fn id(&self, index: usize) -> u32 {
        1 + index as u32
    }
    fn x(&self, id: u32) -> Option<f32> {
        self.0.get((id as usize).checked_sub(1)?).map(|c| c.position.x)
    }
    fn creature(&self, _: u32) -> Option<tsl_walkmesh::Creature> {
        None
    }
    fn no_doors_or_placeables(&self, _: [f32; 3], _: [f32; 3], _: f32, _: f32, _: f32, _: u32) -> tsl_walkmesh::Checked<bool> {
        Ok(true)
    }
    fn no_doors_or_placeables_near(&self, _: [f32; 3], _: [f32; 3], _: f32, _: f32, _: f32) -> tsl_walkmesh::Checked<bool> {
        Ok(true)
    }
}

impl tsl_walkmesh::area_rest::CameraCreatures for CameraCrowd {
    fn camera_creature(&self, id: u32) -> Option<tsl_walkmesh::area_rest::CameraCreature> {
        let c = self.0.get((id as usize).checked_sub(1)?)?;
        Some(tsl_walkmesh::area_rest::CameraCreature { position: c.position.to_array(), radius: c.radius, camera_radius: c.camera_radius })
    }
}

/// : the camera kept out of the creatures between it and the eye, the game's
/// arithmetic (tsl-walkmesh `area_rest::keep_out_of_creatures`, walkmesh-reference `--queries`
/// checks it against the game's own): the creatures within 3 m of the segment's box and farther
/// from the eye than their pathfinding radius are gathered; then, while any moved it, a camera
/// inside a creature's camera circle (flat) is pulled back along the flattened line from the
/// eye to the crossing nearest the eye, less 0.001, its height taken between the eye's and the
/// camera's by the squared share of the flat distance left (less 0.01).
pub fn keep_out_of_creatures(eye: Vec3, camera: Vec3, creatures: &[CameraCreature]) -> Vec3 {
    let mut sorted = creatures.to_vec();
    sorted.sort_by(|a, b| a.position.x.total_cmp(&b.position.x));
    let (_, out) = tsl_walkmesh::area_rest::keep_out_of_creatures(&CameraCrowd(sorted), eye.to_array(), camera.to_array());
    Vec3::from(out)
}

/// The camera object CSWCameraOnAStick moves (the module camera's CAurObject: its and
/// ) as redemption keeps it: where it is, how it is turned and its lens's field of view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraObject {
    pub position: V3,
    pub orientation: Q,
    pub fov: f32,
}

/// The stick camera's world in redemption: the camera object, the followed creature (its feet and
/// orientation), the area's rays and creatures, the ini's numbers and the frame's input. The
/// base behaviour always runs; the mouse calls are the window's (nothing here); there is no
/// input class 2, no screen over the game, no aiming.
pub struct ViewHost<'a, R: CameraRays + ?Sized> {
    pub object: &'a mut CameraObject,
    pub feet: V3,
    pub facing: Q,
    pub rays: &'a R,
    pub style: &'a CameraStyle,
    pub options: &'a CameraOptions,
    pub input: &'a FollowInput,
    /// The Mouse Look option (the ini's [Game Options] Mouse Look: CClientOptions +8 bit 1).
    pub mouse_look_option: bool,
    /// The combat target's id.
    pub target: u32,
}

impl<R: CameraRays + ?Sized> StickHost for ViewHost<'_, R> {
    fn behavior_control(&mut self, _dt: f32) -> bool {
        true
    }
    fn followed_position(&mut self) -> V3 {
        self.feet
    }
    fn followed_orientation(&mut self) -> Q {
        self.facing
    }
    fn camera_position(&mut self) -> V3 {
        self.object.position
    }
    fn camera_orientation(&mut self) -> Q {
        self.object.orientation
    }
    fn set_camera_position(&mut self, p: V3) {
        self.object.position = p;
    }
    fn set_camera_orientation(&mut self, q: Q) {
        self.object.orientation = q;
    }
    fn release_camera(&mut self) {}
    fn field_of_view(&mut self) -> f32 {
        self.object.fov
    }
    fn set_field_of_view(&mut self, degrees: f32) {
        self.object.fov = degrees;
    }
    fn keyboard_camera(&mut self) -> [f32; 3] {
        [self.options.dps, self.options.acceleration, self.options.deceleration]
    }
    fn mouse_sensitivity(&mut self) -> f32 {
        self.options.mouse_sensitivity()
    }
    fn options_flags(&mut self) -> u32 {
        (self.mouse_look_option as u32) << 1
    }
    fn mouse_look(&mut self) -> u32 {
        self.input.mouse_look as u32
    }
    fn input_class(&mut self) -> i32 {
        0
    }
    fn in_game_gui_busy(&mut self) -> u32 {
        0
    }
    fn aiming(&mut self) -> bool {
        false
    }
    fn store_mouse_position(&mut self) {}
    fn restore_mouse_position(&mut self) {}
    fn hide_mouse(&mut self) {}
    fn show_mouse(&mut self) {}
    fn object_position(&mut self, id: u32) -> Option<V3> {
        self.input.target_position.filter(|_| id == self.target).map(|p| p.to_array())
    }
    fn keep_out(&mut self, eye: V3, camera: V3) -> Option<V3> {
        Some(keep_out_of_creatures(Vec3::from(eye), Vec3::from(camera), &self.rays.creatures()).to_array())
    }
    fn ray(&mut self, from: V3, to: V3) -> Option<V3> {
        self.rays.first_hit(Vec3::from(from), Vec3::from(to)).map(|p| p.to_array())
    }
    fn style_rows(&mut self) -> Option<i32> {
        Some(0)
    }
    fn style_float(&mut self, _row: i32, column: &str) -> f32 {
        self.style.column(column)
    }
}

/// The frames FollowCamera::new runs to settle the camera, as the game runs them under its
/// loading screen (the distance closes half its gap a frame).
const SETTLE_FRAMES: u32 = 30;

/// Recommended lower bound and hard safety cap for opt-in directional combat camera impulse
/// amplitude (meters), keeping impacts crisp and grounded without causing motion sickness.
pub const COMBAT_SHAKE_MIN_AMP_M: f32 = 0.012;
pub const COMBAT_SHAKE_MAX_AMP_M: f32 = 0.055;
/// Recommended lower bound and hard safety cap for opt-in directional combat camera impulse
/// duration (seconds).
pub const COMBAT_SHAKE_MIN_DUR_S: f32 = 0.08;
pub const COMBAT_SHAKE_MAX_DUR_S: f32 = 0.18;
/// Spring-damped oscillation frequency (Hz) for tactile directional combat camera punch.
const COMBAT_SHAKE_FREQ_HZ: f32 = 12.0;
/// Hard safety caps for heavy cinematic capital-ship hull-impact camera shakes (e.g. turbolaser
/// impacts slamming into the Republic Command Ship during the Battle of Malachor V).
pub const HULL_SHAKE_MAX_AMP_M: f32 = 0.26;
pub const HULL_SHAKE_MAX_DUR_S: f32 = 1.80;

/// The follow camera as redemption drives it: the standalone CSWCameraOnAStick (`stick`), its camera
/// object, the followed creature's orientation and the globals the camera reads, with the
/// fields the viewer reads mirrored after each frame.
#[derive(Clone, Debug, PartialEq)]
pub struct FollowCamera {
    pub style: CameraStyle,
    pub options: CameraOptions,
    /// CSWCameraOnAStick at the game's offsets.
    pub stick: StickCamera,
    pub object: CameraObject,
    /// the game's globals the camera reads and writes (TILTUP and TILTDOWN among them).
    pub globals: StickGlobals,
    /// The followed creature's orientation (its camera part's): upright, facing its way.
    pub facing: Q,
    /// The ini's Mouse Look (mouse look without the button; the button stops it).
    pub mouse_look_option: bool,
    /// The commanded orientation's yaw, the engine's degrees: set it to turn the
    /// camera there at the next frame.
    pub yaw: f32,
    /// The tilt, degrees added to the level pitch of 90.
    pub tilt: f32,
    /// Where the camera is (the camera object's position); set it to move the camera.
    pub position: Vec3,
    /// The eye height: the creature's CAMERAHOOK height (else its HEIGHT) plus
    /// appearance.2da CameraHeightOffset; the target is the feet raised by it.
    pub eye_height: f32,
    /// How the camera looks, the engine's degrees: the yaw toward the creature and the pitch
    /// (Control_SetCameraOrientation's YawPitchRoll), shake included.
    pub look_yaw: f32,
    pub look_pitch: f32,
    /// The combat target.
    pub target: Option<u32>,
    /// The swing's rate.
    pub swing_rate: f32,
    /// The camera shake's offsets, as the
    /// module's shake update last wrote them.
    pub shake: [f32; 2],
    /// The yaw the stick's commanded orientation last had (a changed `yaw` is applied).
    applied_yaw: f32,
    /// Opt-in directional combat impact camera shake amplitude (meters; `0.0` = inert).
    combat_shake_amp: f32,
    /// Remaining time (seconds) for the active combat impact impulse (`0.0` = inert).
    combat_shake_timer: f32,
    /// Total duration (seconds) of the active combat impact impulse.
    combat_shake_dur: f32,
    /// Normalized world-space impulse direction for directional combat impact shake.
    combat_shake_dir: Vec3,
}

/// The engine's Yaw of a direction: atan2(−x, y) in degrees (0 for no direction).
pub fn yaw_of(d: Vec2) -> f32 {
    if d.x == 0.0 && d.y == 0.0 { 0.0 } else { (-d.x).atan2(d.y).to_degrees() }
}

/// The direction an engine yaw looks along: Rz(yaw) · (0, 1, 0).
pub fn direction_of(yaw: f32) -> Vec2 {
    let (s, c) = yaw.to_radians().sin_cos();
    Vec2::new(-s, c)
}

pub fn vector_magnitude(v: Vec3) -> f32 {
    crate::follow_state::magnitude(v.to_array())
}

#[allow(clippy::too_many_arguments)]
pub fn stick_end(yaw: f32, snap: bool, swing_rate: f32, distance: f32, height: f32, camera: Vec3, target: Vec3, dt: f32, first: Option<[f32; 4]>) -> (Vec3, Option<f32>) {
    let mut stick = StickCamera::from_words(&[0; WORDS]);
    stick.commanded = tsl_world::object::quaternion(crate::follow_state::Z_AXIS, (f64::from(yaw) * crate::follow_state::DEG_TO_RAD) as f32);
    stick.snap = snap as u32;
    stick.swing_rate = swing_rate;
    stick.distance = distance;
    stick.height = height;
    stick.first_frame = first.is_some() as u32;
    let mut object = CameraObject { position: camera.to_array(), orientation: [1.0, 0.0, 0.0, 0.0], fov: 55.0 };
    let (style, options, input) = (CameraStyle::default(), CameraOptions::default(), FollowInput::default());
    let mut host = ViewHost { object: &mut object, feet: [0.0; 3], facing: first.unwrap_or([1.0, 0.0, 0.0, 0.0]), rays: &NoRays, style: &style, options: &options, input: &input, mouse_look_option: false, target: NO_TARGET };
    let p = stick.stick_end(camera.to_array(), target.to_array(), dt, &mut host);
    (Vec3::from(p), first.map(|_| quaternion_yaw(stick.commanded)))
}

impl FollowCamera {
    /// A camera on `feet`'s creature facing `facing` (radians counterclockwise from +X, the
    /// creature's), as CSWCModule::SetCameraFollow builds it (the follow constructor with
    /// the style, then the eye height), settled by the frames the game runs under its loading
    /// screen.
    pub fn new(style: CameraStyle, options: CameraOptions, feet: Vec3, facing: f32, eye_height: f32) -> FollowCamera {
        let facing = yaw_pitch_roll(yaw_of(Vec2::from_angle(facing)), 0.0, 0.0);
        let mut object = CameraObject { position: feet.to_array(), orientation: [1.0, 0.0, 0.0, 0.0], fov: style.view_angle };
        let mut globals = StickGlobals::default();
        let input = FollowInput::default();
        let mut host = ViewHost { object: &mut object, feet: feet.to_array(), facing, rays: &NoRays, style: &style, options: &options, input: &input, mouse_look_option: false, target: NO_TARGET };
        let mut stick = StickCamera::new_follow(&[0; WORDS], 0, 0, &mut host, &mut globals);
        stick.eye_height = eye_height;
        let mut camera = FollowCamera {
            style,
            options,
            stick,
            object,
            globals,
            facing,
            mouse_look_option: false,
            yaw: 0.0,
            tilt: 0.0,
            position: Vec3::from(object.position),
            eye_height,
            look_yaw: 0.0,
            look_pitch: 0.0,
            target: None,
            swing_rate: 0.0,
            shake: [0.0; 2],
            applied_yaw: 0.0,
            combat_shake_amp: 0.0,
            combat_shake_timer: 0.0,
            combat_shake_dur: 0.0,
            combat_shake_dir: Vec3::ZERO,
        };
        camera.mirror(feet);
        for _ in 0..SETTLE_FRAMES {
            camera.frame(feet, Vec3::Z, &input, 1.0 / 30.0, &NoRays);
        }
        camera
    }

    pub fn set_target(&mut self, target: Option<u32>) {
        if let Some(id) = target.filter(|_| self.stick.followed) {
            self.stick.target = id;
            self.target = Some(id);
        }
    }

    /// Explicitly clears the combat framing target so non-combat movement or mouse-look does not swing the camera.
    pub fn clear_target(&mut self) {
        self.stick.target = NO_TARGET;
        self.target = None;
    }

    /// The viewer's mirrors from the stick and the camera object; the look as
    /// Control_SetCameraOrientation computed it.
    fn mirror(&mut self, feet: Vec3) {
        self.yaw = quaternion_yaw(self.stick.commanded);
        self.applied_yaw = self.yaw;
        self.tilt = self.stick.tilt;
        self.position = Vec3::from(self.object.position);
        self.eye_height = self.stick.eye_height;
        self.target = (self.stick.target != NO_TARGET).then_some(self.stick.target);
        self.swing_rate = self.stick.swing_rate;
        let d = |x: f32| f64::from(x);
        let mut toward = crate::follow_state::sub(feet.to_array(), self.object.position);
        toward[2] = 0.0;
        self.look_yaw = (d(yaw(normalize(toward))) + d(self.stick.shake[0])) as f32;
        self.look_pitch = ((d(self.stick.tilt) + 90.0) + d(self.stick.shake[1])) as f32;
    }

    /// One frame: the creature's feet are at `feet` (its up is its orientation's, upright here)
    /// `dt` seconds on. The input goes on the stick as CSWCModule's input functions write it
    /// (FollowInput), the shake's offsets as writes them, a changed `yaw` as the
    /// commanded orientation and a changed `position` as the camera object's; then Control.
    pub fn frame(&mut self, feet: Vec3, _up: Vec3, input: &FollowInput, dt: f32, rays: &impl CameraRays) {
        if self.yaw.to_bits() != self.applied_yaw.to_bits() {
            self.stick.commanded = yaw_pitch_roll(self.yaw, 0.0, 0.0);
        }
        self.object.position = self.position.to_array();
        self.stick.shake = self.shake;
        // calls: AcclTiltCamera(0), then the keys or the mouse.
        crate::follow_module::accl_tilt_stick(&mut self.stick, 0.0);
        if input.axis != 0.0 {
            crate::follow_module::rotate_keys_stick(&mut self.stick, input.axis);
        } else {
            crate::follow_module::mouse_yaw_stick(&mut self.stick, if input.mouse_look { input.turn } else { 0.0 });
            if input.mouse_look {
                crate::follow_module::mouse_tilt_stick(&mut self.stick, input.tilt);
            }
        }
        let mut host = ViewHost {
            object: &mut self.object,
            feet: feet.to_array(),
            facing: self.facing,
            rays,
            style: &self.style,
            options: &self.options,
            input,
            mouse_look_option: self.mouse_look_option,
            target: self.stick.target,
        };
        self.stick.control(dt, &mut host, &mut self.globals);
        self.mirror(feet);
        if self.combat_shake_timer > 0.0 && dt.is_finite() && dt > 0.0 {
            self.combat_shake_timer = (self.combat_shake_timer - dt).max(0.0);
            if self.combat_shake_timer <= 0.0 {
                self.clear_combat_impulse();
            }
        }
    }

    /// Adds a lightweight, opt-in directional spring-damped combat impact camera impulse
    /// (recommended `0.012–0.055 m` over `0.08–0.18 s`, clamped at [`COMBAT_SHAKE_MAX_AMP_M`] /
    /// [`COMBAT_SHAKE_MAX_DUR_S`] to prevent motion sickness).
    ///
    /// Applied strictly as a render-time offset inside [`Self::camera`] so the standalone KOTOR II
    /// stick physics, collision rays, and oracle tests remain 100% bit-for-bit untouched.
    pub fn add_combat_impulse(&mut self, world_dir: Vec3, amplitude_m: f32, duration_s: f32) {
        if !amplitude_m.is_finite() || amplitude_m <= 0.0 || !duration_s.is_finite() || duration_s <= 0.0 {
            return;
        }
        let amp = amplitude_m.clamp(0.0, COMBAT_SHAKE_MAX_AMP_M);
        let dur = duration_s.clamp(0.01, COMBAT_SHAKE_MAX_DUR_S);
        let current_eff = if self.combat_shake_timer > 0.0 && self.combat_shake_dur > 0.0 {
            self.combat_shake_amp * (self.combat_shake_timer / self.combat_shake_dur)
        } else {
            0.0
        };
        if amp < current_eff {
            return;
        }
        let dir = if world_dir.is_finite() && world_dir.length_squared() > 1e-6 {
            world_dir.normalize()
        } else {
            let fwd = direction_of(self.look_yaw);
            Vec3::new(fwd.x, fwd.y, 0.0)
        };
        self.combat_shake_amp = amp;
        self.combat_shake_timer = dur;
        self.combat_shake_dur = dur;
        self.combat_shake_dir = dir;
    }

    /// Adds a heavy cinematic capital-ship hull-impact camera shake (up to [`HULL_SHAKE_MAX_AMP_M`]
    /// over [`HULL_SHAKE_MAX_DUR_S`]), layering multi-axis deck heave and subtle angular rattle on
    /// top of the primary directional shockwave while keeping standard combat impulses untouched.
    pub fn add_hull_impact_shake(&mut self, world_dir: Vec3, amplitude_m: f32, duration_s: f32) {
        if !amplitude_m.is_finite() || amplitude_m <= 0.0 || !duration_s.is_finite() || duration_s <= 0.0 {
            return;
        }
        let amp = amplitude_m.clamp(0.0, HULL_SHAKE_MAX_AMP_M);
        let dur = duration_s.clamp(0.05, HULL_SHAKE_MAX_DUR_S);
        let current_eff = if self.combat_shake_timer > 0.0 && self.combat_shake_dur > 0.0 {
            self.combat_shake_amp * (self.combat_shake_timer / self.combat_shake_dur)
        } else {
            0.0
        };
        if amp < current_eff {
            return;
        }
        let dir = if world_dir.is_finite() && world_dir.length_squared() > 1e-6 {
            world_dir.normalize()
        } else {
            let fwd = direction_of(self.look_yaw);
            Vec3::new(fwd.x, fwd.y, 0.35).normalize()
        };
        self.combat_shake_amp = amp;
        self.combat_shake_timer = dur;
        self.combat_shake_dur = dur;
        self.combat_shake_dir = dir;
    }

    /// Current render-only directional combat camera impulse offset (`Vec3::ZERO` when inactive).
    pub fn combat_shake_offset(&self) -> Vec3 {
        if self.combat_shake_timer <= 0.0 || self.combat_shake_dur <= 0.0 || self.combat_shake_amp <= 0.0 {
            return Vec3::ZERO;
        }
        let elapsed = (self.combat_shake_dur - self.combat_shake_timer).max(0.0);
        let frac = (self.combat_shake_timer / self.combat_shake_dur).clamp(0.0, 1.0);
        let env = frac * frac;
        let wave = (elapsed * COMBAT_SHAKE_FREQ_HZ * std::f32::consts::TAU + std::f32::consts::FRAC_PI_2).sin();
        let primary = self.combat_shake_dir * (self.combat_shake_amp * env * wave);
        if self.combat_shake_amp <= COMBAT_SHAKE_MAX_AMP_M {
            return primary;
        }
        // Heavy capital-ship hull-impact shake: layer lower-frequency vertical deck heave (Z)
        // and cross-hull lateral judder so a turbolaser blast feels massive and physical.
        let cross = Vec3::new(-self.combat_shake_dir.y, self.combat_shake_dir.x, 0.0).normalize_or_zero();
        let heave_wave = (elapsed * 7.5 * std::f32::consts::TAU).sin();
        let lateral_wave = (elapsed * 16.5 * std::f32::consts::TAU + 0.9).sin();
        primary
            + Vec3::Z * (self.combat_shake_amp * 0.48 * env * heave_wave)
            + cross * (self.combat_shake_amp * 0.32 * env * lateral_wave)
    }

    /// Render-only yaw/pitch rattle (degrees) for heavy capital-ship hull-impact shakes
    /// (`(0.0, 0.0)` for all standard combat impulses `<= COMBAT_SHAKE_MAX_AMP_M`).
    pub fn hull_shake_angles(&self) -> (f32, f32) {
        if self.combat_shake_timer <= 0.0
            || self.combat_shake_dur <= 0.0
            || self.combat_shake_amp <= COMBAT_SHAKE_MAX_AMP_M
        {
            return (0.0, 0.0);
        }
        let elapsed = (self.combat_shake_dur - self.combat_shake_timer).max(0.0);
        let frac = (self.combat_shake_timer / self.combat_shake_dur).clamp(0.0, 1.0);
        let env = frac * frac;
        let strength = (self.combat_shake_amp / HULL_SHAKE_MAX_AMP_M).clamp(0.0, 1.0) * env;
        let yaw_deg = (elapsed * 11.2 * std::f32::consts::TAU + 0.4).sin() * 1.35 * strength;
        let pitch_deg = (elapsed * 8.7 * std::f32::consts::TAU + std::f32::consts::FRAC_PI_2).sin() * 1.85 * strength;
        (yaw_deg, pitch_deg)
    }

    /// Whether a directional combat impact camera impulse is currently decaying.
    #[inline]
    pub fn is_combat_shaking(&self) -> bool {
        self.combat_shake_timer > 0.0
    }

    /// Immediately clears any active directional combat impact camera impulse.
    pub fn clear_combat_impulse(&mut self) {
        self.combat_shake_amp = 0.0;
        self.combat_shake_timer = 0.0;
        self.combat_shake_dur = 0.0;
        self.combat_shake_dir = Vec3::ZERO;
    }

    /// The camera as redemption draws it (its yaw counterclockwise from +X, its pitch up from
    /// level), with `fov`.
    pub fn camera(&self, fov: f32) -> Camera {
        if self.combat_shake_timer > 0.0 {
            let pos = self.position + self.combat_shake_offset();
            let (yaw_jolt, pitch_jolt) = self.hull_shake_angles();
            Camera {
                fov,
                ..Camera::new(pos, self.look_yaw + 90.0 + yaw_jolt, self.look_pitch - 90.0 + pitch_jolt)
            }
        } else {
            Camera { fov, ..Camera::new(self.position, self.look_yaw + 90.0, self.look_pitch - 90.0) }
        }
    }

    /// The camera's yaw as the drive wants it (degrees counterclockwise from +X).
    pub fn drive_yaw(&self) -> f32 {
        self.look_yaw + 90.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleShake {
    /// : the ms of shaking left (counted down after the delay; less than 0 after the frame
    /// that ends it, which subtracts that frame's ms from 0).
    pub left: i32,
    /// : ShakeCamera sets 70 (0x46) and the cancel 0; the frame doesn't read it.
    pub e0: i32,
    /// : the ms of delay left before the shaking.
    pub delay: i32,
    /// : the shake's whole duration (the cosine's period).
    pub total: i32,
    /// : ShakeCamera and the cancel set 1 (unread here).
    pub ec: i32,
    pub type1: [i32; 3],
}

impl Default for ModuleShake {
    fn default() -> ModuleShake {
        ModuleShake { left: 0, e0: 0, delay: 0, total: 0, ec: 1, type1: [0, 0, 1] }
    }
}

/// `(longlong)(seconds * 1000.0)` as StartVisualEffect computes the shake's times: the float
/// times the double 1000 (exact), truncated toward zero, the low 32 bits kept.
pub fn shake_ms(seconds: f32) -> i32 {
    (f64::from(seconds) * 1000.0) as i64 as i32
}

/// scale of the amplitude (π/180 as a double; the result is used as
/// degrees).
const SHAKE_DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;
/// 2π as the engine writes it.
const SHAKE_TWO_PI: f64 = 6.283_185_2;
const SHAKE_AMPLITUDE: f32 = 20.0;
const SHAKE_PERIOD_MS: f32 = 30.0;

pub const SHAKE_CAMERAS: [(u32, usize, usize); 4] = [(0x106a, 0x90, 0x94), (0x1070, 0x14, 0x18), (0x106d, 0x2c, 0x30), (0x106e, 0x70, 0x74)];

impl ModuleShake {
    /// whole: with none of `SHAKE_CAMERAS` there (`present`, in that order) it
    /// returns before anything; else [`ModuleShake::frame`], whose offsets go to the first
    /// camera there (its index in `SHAKE_CAMERAS`).
    pub fn frame_on(&mut self, dt: f32, present: [bool; 4], enabled: bool, rand: &mut dyn FnMut() -> i32) -> Option<(usize, [f32; 2])> {
        let camera = present.iter().position(|&p| p)?;
        self.frame(dt, enabled, rand).map(|offsets| (camera, offsets))
    }

    /// CSWCModule::ShakeCamera (0x7faa20): a duration of 0, or one shorter than what is left,
    /// changes nothing.
    pub fn shake_camera(&mut self, delay_ms: i32, duration_ms: i32) {
        if duration_ms != 0 && self.left <= duration_ms {
            self.left = duration_ms;
            self.total = duration_ms;
            self.delay = delay_ms;
            self.e0 = 0x46;
            self.ec = 1;
        }
    }

    pub fn shake_type1(&mut self, delay_ms: i32) {
        if self.type1[0] == 0 {
            self.type1 = [0x32, delay_ms, 1];
        }
    }

    /// the module's frame of `dt` seconds with the stick camera there: the shake
    /// option off (client options bit 2 clear) cancels type 1 if it is pending, else a running
    /// shake; then the frame's ms, `(int)(dt * 1000.0)`, go to the delay
    /// first and the shake after. While shaking the offsets are written (Some)
    /// and the frame's ms come off what is left; the frame that runs out writes 0, 0.
    ///
    /// The offsets: `angle = (float)(sin(left·2π/30)·((cos(left·2π/total) + 1)·20)·π/180)`
    /// (each sine and cosine stored as a float, the rest in doubles as the x87 at 53 bits keeps
    /// them), and each offset is `angle × (((rand + 1) & 1) − 1)`, so 0 or −angle: the yaw's
    /// rand first, the pitch's second.
    pub fn frame(&mut self, dt: f32, enabled: bool, rand: &mut dyn FnMut() -> i32) -> Option<[f32; 2]> {
        if !enabled {
            if self.type1[0] != 0 {
                self.type1 = [0, 0, 1];
            } else if self.left > 0 {
                self.left = 0;
                self.delay = 0;
                self.e0 = 0;
                self.ec = 1;
            }
        }
        let mut ms = (f64::from(dt) * 1000.0) as i32;
        if self.left <= 0 {
            return None;
        }
        if self.delay > 0 {
            if self.delay > ms {
                self.delay -= ms;
            } else {
                ms -= self.delay;
                self.delay = 0;
            }
        }
        if self.delay != 0 {
            return None;
        }
        let offsets = if self.left <= ms {
            self.left = 0;
            [0.0, 0.0]
        } else {
            let left = f64::from(self.left);
            let a = ((left * SHAKE_TWO_PI) / f64::from(self.total)).cos() as f32;
            let amplitude = (f64::from(a) + 1.0) * f64::from(SHAKE_AMPLITUDE);
            let s = ((left * SHAKE_TWO_PI) / f64::from(SHAKE_PERIOD_MS)).sin() as f32;
            let angle = (f64::from(s) * amplitude * SHAKE_DEG_TO_RAD) as f32;
            let sign = |r: i32| ((r.wrapping_add(1) & 1) - 1) as f32;
            let yaw = (f64::from(sign(rand())) * f64::from(angle)) as f32;
            let pitch = (f64::from(sign(rand())) * f64::from(angle)) as f32;
            [yaw, pitch]
        };
        self.left = self.left.wrapping_sub(ms);
        Some(offsets)
    }
}

/// The eye height: the body model's CAMERAHOOK node's rest height
/// in model space when it has one (CSWCCreatureAppearance::GetHeadHeightOffset), else
/// appearance.2da HEIGHT, plus the row's CameraHeightOffset.
pub fn eye_height(scene: &crate::scene::Scene, instance: Option<usize>, appearance: Option<&TwoDA>, row: Option<usize>) -> f32 {
    let number = |column: &str| appearance.zip(row).and_then(|(t, r)| t.get(r, column)).and_then(|v| v.trim().parse::<f32>().ok());
    let hook = instance.and_then(|i| scene.instances.get(i)).and_then(|inst| {
        let node = inst.model.nodes.iter().position(|n| n.name.eq_ignore_ascii_case("camerahook"))?;
        inst.rest_model.get(node).map(|m| m.w_axis.z)
    });
    hook.or_else(|| number("height")).unwrap_or(crate::player::DEFAULT_HEIGHT) + number("cameraheightoffset").unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Wall {
        /// A wall in the plane x = this, from y −10..10, z 0..10.
        x: f32,
    }

    impl CameraRays for Wall {
        fn first_hit(&self, from: Vec3, to: Vec3) -> Option<Vec3> {
            let (a, b) = (from.x - self.x, to.x - self.x);
            if a * b >= 0.0 {
                return None;
            }
            let t = a / (a - b);
            Some(from + (to - from) * t)
        }
    }

    #[test]
    fn the_style_reads_the_row() {
        let t = TwoDA::parse(b"2DA V2.0\n\n name distance pitch height speed tiltup tiltdown tiltspeed rotation viewangle\n0 DEFAULT 3.2 83 0.45 20 10 -10 30 180 55\n1 EbonHawk 1.3 78 0.15 20 0 0 30 280 60\n").unwrap();
        assert_eq!(CameraStyle::from_table(Some(&t), 0), CameraStyle::default());
        let hawk = CameraStyle::from_table(Some(&t), 1);
        assert_eq!((hawk.distance, hawk.height, hawk.view_angle, hawk.tilt_up, hawk.tilt_down), (1.3, 0.15, 60.0, 0.0, 0.0));
        assert_eq!(CameraStyle::from_table(Some(&t), 7), CameraStyle::default());
    }

    #[test]
    fn yaw_conventions() {
        assert!((yaw_of(Vec2::Y)).abs() < 1e-5);
        assert!((yaw_of(Vec2::X) + 90.0).abs() < 1e-5);
        assert!((yaw_of(-Vec2::X) - 90.0).abs() < 1e-5);
        assert!((direction_of(-90.0) - Vec2::X).length() < 1e-6);
        assert_eq!(yaw_of(Vec2::ZERO), 0.0);
    }

    #[test]
    fn settled_behind_the_creature() {
        // Facing +X at the origin, eye 1.5 up: 3.2 behind along −X, 0.45 above the eye,
        // looking along +X and 10 degrees down (the DEFAULT tilt is pinned at −10).
        let c = FollowCamera::new(CameraStyle::default(), CameraOptions::default(), Vec3::ZERO, 0.0, 1.5);
        assert!((c.position - Vec3::new(-3.2, 0.0, 1.95)).length() < 1e-5, "{:?}", c.position);
        let cam = c.camera(55.0);
        assert!(cam.yaw.abs() < 1e-4 && (cam.pitch + 10.0).abs() < 1e-4, "{cam:?}");
        assert_eq!(c.tilt, -10.0);
        // A level style: the EbonHawk's tilt bounds are 0.
        let hawk = CameraStyle { tilt_up: 0.0, tilt_down: 0.0, ..CameraStyle::default() };
        let c = FollowCamera::new(hawk, CameraOptions::default(), Vec3::ZERO, 0.0, 1.5);
        assert!(c.camera(55.0).pitch.abs() < 1e-5);
    }

    #[test]
    fn the_distance_eases_and_the_keys_turn() {
        let mut c = FollowCamera::new(CameraStyle::default(), CameraOptions::default(), Vec3::ZERO, 0.0, 1.5);
        // Pulled in to 1 m: half the gap closes each frame.
        c.position = Vec3::new(-1.0, 0.0, 1.95);
        c.frame(Vec3::ZERO, Vec3::Z, &FollowInput::default(), 1.0 / 30.0, &NoRays);
        let d = c.position.distance(Vec3::new(0.0, 0.0, 1.5));
        assert!((d - (3.2 + (1.0 - 3.2) * 0.5)).abs() < 0.3, "{d}");
        for _ in 0..20 {
            c.frame(Vec3::ZERO, Vec3::Z, &FollowInput::default(), 1.0 / 30.0, &NoRays);
        }
        let d = c.position.truncate().length();
        assert!((d - 3.2).abs() < 1e-3, "{d}");
        // Turning right for a second: the DPS ramps to 200 with a 0.4 s time constant, so the
        // yaw falls by about 140 degrees, and the camera swings to the creature's left.
        let before = c.yaw;
        for _ in 0..30 {
            c.frame(Vec3::ZERO, Vec3::Z, &FollowInput { axis: 1.0, ..Default::default() }, 1.0 / 30.0, &NoRays);
        }
        // (The yaw is Yaw of the commanded quaternion: −180..180.)
        let turned = (before - c.yaw).rem_euclid(360.0);
        assert!(turned > 120.0 && turned < 160.0, "{turned}");
        assert!((c.stick.yaw_rk4.next_velocity[1] - 200.0).abs() < 20.0, "{:?}", c.stick.yaw_rk4.next_velocity);
        // Letting go: the deceleration (2000 at 200) stops it within a few frames.
        for _ in 0..30 {
            c.frame(Vec3::ZERO, Vec3::Z, &FollowInput::default(), 1.0 / 30.0, &NoRays);
        }
        assert!(c.stick.yaw_rk4.next_velocity[1].abs() < 0.1, "{:?}", c.stick.yaw_rk4.next_velocity);
        // Mouse look turns at once.
        let before = c.yaw;
        c.frame(Vec3::ZERO, Vec3::Z, &FollowInput { mouse_look: true, turn: 30.0, ..Default::default() }, 1.0 / 30.0, &NoRays);
        assert!(((before - c.yaw).rem_euclid(360.0) - 30.0).abs() < 1e-3, "{}", before - c.yaw);
    }

    #[test]
    fn a_wall_pulls_the_camera_in_and_up() {
        let mut c = FollowCamera::new(CameraStyle::default(), CameraOptions::default(), Vec3::ZERO, 0.0, 1.5);
        let wall = Wall { x: -2.0 };
        for _ in 0..10 {
            c.frame(Vec3::ZERO, Vec3::Z, &FollowInput::default(), 1.0 / 30.0, &Wall { x: -2.0 });
        }
        // Settled, the stick reaches 2.6 (half way back to 3.2 from the wall), the hit at
        // x = -2 is 0.6 past the wall, so the camera is pulled 0.6 toward the eye (which
        // lowers it by 0.1) and standalone 0.5 × 0.6 / 2.65 = 0.11.
        assert!(c.position.x > -2.05 && c.position.x < -1.9, "{:?}", c.position);
        assert!((c.position.z - 1.96).abs() < 0.03, "{:?}", c.position);
        assert!(wall.first_hit(Vec3::new(0.0, 0.0, 1.5), c.position).is_none() || c.position.x >= -2.0);
        // The look still finds the creature.
        let cam = c.camera(55.0);
        assert!(cam.yaw.abs() < 1e-3, "{cam:?}");
    }

    #[test]
    fn a_target_is_framed_fifteen_degrees_aside() {
        // Facing +X at the origin; the target ahead and to the left (+Y).
        let mut c = FollowCamera::new(CameraStyle::default(), CameraOptions::default(), Vec3::ZERO, 0.0, 1.5);
        c.set_target(Some(7));
        let at = Vec3::new(10.0, 5.0, 0.0);
        let input = FollowInput { target_position: Some(at), ..Default::default() };
        c.frame(Vec3::ZERO, Vec3::Z, &input, 1.0 / 30.0, &NoRays);
        let framed = yaw_of(Vec2::new(10.0, 5.0)) - 15.0;
        assert!((c.yaw - framed).abs() < 1e-4, "{} vs {framed}", c.yaw);
        // The stick swings there over a few tenths of a second rather than at once: the
        // rate starts at the floor (2.5 of the gap a second).
        let first = c.look_yaw;
        assert!(first < -85.0, "{first}");
        for _ in 0..60 {
            c.frame(Vec3::ZERO, Vec3::Z, &input, 1.0 / 30.0, &NoRays);
        }
        assert!((c.look_yaw - framed).abs() < 0.5, "{} vs {framed}", c.look_yaw);
        assert_eq!(c.target, Some(7));
        assert!(c.swing_rate >= 2.5 && c.swing_rate <= 7.5);
        // A turn lets it go, and the stick follows the commanded yaw again at once.
        c.frame(Vec3::ZERO, Vec3::Z, &FollowInput { axis: 1.0, target_position: Some(at), ..Default::default() }, 1.0 / 30.0, &NoRays);
        assert_eq!((c.target, c.swing_rate), (None, 0.0));
    }

    #[test]
    fn a_near_target_is_let_go_after_one_frame() {
        let mut c = FollowCamera::new(CameraStyle::default(), CameraOptions::default(), Vec3::ZERO, 0.0, 1.5);
        c.set_target(Some(7));
        let input = FollowInput { target_position: Some(Vec3::new(2.0, 0.5, 0.0)), ..Default::default() };
        c.frame(Vec3::ZERO, Vec3::Z, &input, 1.0 / 30.0, &NoRays);
        // 0.5 m to the side: under 0.866, so let go, but this frame's yaw is still set.
        assert_eq!(c.target, None);
        assert!((c.yaw - (yaw_of(Vec2::new(2.0, 0.5)) - 15.0)).abs() < 1e-4);
    }

    #[test]
    fn the_camera_keeps_out_of_creatures() {
        let eye = Vec3::new(0.0, 0.0, 1.5);
        let camera = Vec3::new(-3.2, 0.0, 1.95);
        let party = CameraCreature { position: Vec3::new(-3.0, 0.1, 0.0), radius: 0.35, camera_radius: 0.4 };
        let out = keep_out_of_creatures(eye, camera, &[party]);
        // The circle's near crossing, 0.001 toward the eye, its height by the squared share.
        let x = -3.0 + (0.16f32 - 0.01).sqrt() + 0.001;
        assert!((out.x - x).abs() < 1e-4 && out.y.abs() < 1e-6, "{out:?}");
        let share = (x / 3.2) * (x / 3.2);
        assert!((out.z - (1.5 + 0.45 * share - 0.01)).abs() < 1e-4, "{out:?}");
        // The followed creature itself (at the eye, within its own radius) is passed over,
        // and so is a camera outside every circle.
        let me = CameraCreature { position: Vec3::ZERO, radius: 0.35, camera_radius: 0.4 };
        assert_eq!(keep_out_of_creatures(eye, camera, &[me]), camera);
        let aside = CameraCreature { position: Vec3::new(-3.0, 2.0, 0.0), ..party };
        assert_eq!(keep_out_of_creatures(eye, camera, &[aside]), camera);
    }

    #[test]
    fn the_stick_end_correctly() {
        let target = Vec3::new(5.0, 7.0, 1.5);
        // The length eases from the flat distance (1 m, whatever the camera's height).
        let (p, _) = stick_end(0.0, true, 0.0, 3.2, 0.45, Vec3::new(5.0, 6.0, 9.0), target, 0.03, None);
        assert_eq!(p, Vec3::new(5.0, 7.0 - 2.1, 1.95));
        // A yaw within 0.03 degrees of 0 leaves the stick on +Y: the quaternion's w rounds to 1.
        let (p, _) = stick_end(0.02, true, 0.0, 3.2, 0.45, Vec3::new(5.0, 3.8, 1.95), target, 0.03, None);
        assert_eq!(p.x, 5.0);
        let (p, _) = stick_end(-0.02, true, 0.0, 3.2, 0.45, Vec3::new(5.0, 3.8, 1.95), target, 0.03, None);
        assert_eq!(p.x, 5.0);
        // Yaw 90 looks along -X, so the camera sits on +X.
        let (p, _) = stick_end(90.0, true, 0.0, 3.2, 0.45, Vec3::new(8.2, 7.0, 1.95), target, 0.03, None);
        assert!((p - Vec3::new(8.2, 7.0, 1.95)).length() < 1e-5, "{p:?}");
        // Swinging: from the camera's yaw toward the commanded one by gap x rate x dt.
        let (p, _) = stick_end(90.0, false, 5.0, 3.2, 0.45, Vec3::new(5.0, 3.8, 1.95), target, 0.1, None);
        let swung = yaw_of(Vec2::new(target.x - p.x, target.y - p.y));
        assert!((swung - 45.0).abs() < 1e-3, "{swung}");
    }

    #[test]
    fn the_stick_gap_wraps() {
        use crate::follow_state::yaw_gap;
        assert_eq!(yaw_gap(10.0, 20.0), 10.0);
        assert_eq!(yaw_gap(350.0, 10.0), 20.0);
        assert_eq!(yaw_gap(10.0, 350.0), -20.0);
        assert_eq!(yaw_gap(-10.0, 10.0), 20.0);
        assert_eq!(yaw_gap(0.0, 180.0), 180.0);
    }

    #[test]
    fn the_chase_ramps_and_decays() {
        // The yaw's RK4 with the ini's numbers, fed the axis as the turn feeds it.
        let mut k = crate::follow_state::Rk4::split();
        (k.max, k.accel, k.decel) = (200.0, 500.0, Some(2000.0));
        let mut moved = 0.0;
        for _ in 0..60 {
            moved += k.update([0.0, 1.0, 0.0], 1.0 / 30.0, [true, false, false, false]).1[1];
        }
        assert!((k.next_velocity[1] - 200.0).abs() < 2.0, "{:?}", k.next_velocity);
        assert!(moved > 300.0 && moved < 340.0, "{moved}");
        for _ in 0..30 {
            k.update([0.0; 3], 1.0 / 30.0, [true, false, false, false]);
        }
        assert!(k.next_velocity[1].abs() < 0.1, "{:?}", k.next_velocity);
        // dt is held at 0.2 s.
        let (mut a, mut b) = (crate::follow_state::Rk4::split(), crate::follow_state::Rk4::split());
        assert_eq!(a.update([0.0, 1.0, 0.0], 0.2, [true, false, false, false]), b.update([0.0, 1.0, 0.0], 1.0, [true, false, false, false]));
    }

    #[test]
    fn shake_camera_takes_the_longer() {
        let mut m = ModuleShake::default();
        m.shake_camera(100, 0);
        assert_eq!(m, ModuleShake::default(), "a duration of 0 does nothing");
        m.shake_camera(100, 1000);
        assert_eq!((m.left, m.total, m.delay, m.e0, m.ec), (1000, 1000, 100, 0x46, 1));
        m.shake_camera(0, 500);
        assert_eq!((m.left, m.delay), (1000, 100), "shorter than what is left");
        m.shake_type1(250);
        assert_eq!(m.type1, [0x32, 250, 1]);
        m.shake_type1(10);
        assert_eq!(m.type1, [0x32, 250, 1], "type 1 only while is 0");
        assert_eq!(shake_ms(0.7), 699, "chopped");
    }

    /// : the delay first, then offsets of 0 or −angle (the yaw's rand first) while
    /// shaking; the frame that runs out writes 0, 0 and leaves what is left below 0; nothing
    /// without a camera.
    #[test]
    fn the_shake_frame() {
        let mut m = ModuleShake::default();
        m.shake_camera(50, 100);
        let mut draws = vec![1, 2, 3, 4];
        let mut rand = || draws.remove(0);
        // dt 1/30: 33 ms (truncated). 50 ms of delay take the first frame and 16 of the second.
        assert_eq!(m.frame(1.0 / 30.0, true, &mut rand), None);
        assert_eq!(m.delay, 17);
        let o = m.frame(1.0 / 30.0, true, &mut rand).unwrap();
        assert_eq!(m.left, 100 - 16);
        // rand 1 is odd: −angle on the yaw; 2 even: 0 on the pitch.
        assert!(o[0] != 0.0 && o[1] == 0.0, "{o:?}");
        let o2 = m.frame(1.0 / 30.0, true, &mut rand).unwrap();
        assert!(o2[0] != 0.0 && o2[1] == 0.0, "{o2:?}");
        assert_eq!(m.left, 100 - 16 - 33);
        // 51 left, 33 a frame: one more shaking frame, then the end.
        assert!(m.frame(1.0 / 30.0, false, &mut || 0).is_none(), "the option off cancels");
        assert_eq!((m.left, m.delay, m.e0, m.ec), (0, 0, 0, 1));
        let mut m = ModuleShake::default();
        m.shake_camera(0, 40);
        // rand odd for both: −angle on both. 40 left, 33 a frame.
        let o = m.frame(1.0 / 30.0, true, &mut || 1).unwrap();
        assert!(o[0] == o[1] && o[0] != 0.0, "{o:?}");
        assert_eq!(m.left, 7);
        assert_eq!(m.frame(1.0 / 30.0, true, &mut || 1), Some([0.0, 0.0]));
        assert_eq!(m.left, -33, "the frame that ends it subtracts from 0");
        assert_eq!(m.frame_on(1.0 / 30.0, [false; 4], true, &mut || 1), None);
    }

    #[test]
    fn high_fps_distance_ease_matches_30hz_elapsed_time_and_swing_never_overshoots() {
        let mut c30 = FollowCamera::new(CameraStyle::default(), CameraOptions::default(), Vec3::ZERO, 0.0, 1.5);
        let mut c120 = FollowCamera::new(CameraStyle::default(), CameraOptions::default(), Vec3::ZERO, 0.0, 1.5);
        c30.position = Vec3::new(-1.0, 0.0, 1.95);
        c120.position = Vec3::new(-1.0, 0.0, 1.95);
        // 1 frame at 30 Hz vs 4 frames at 120 Hz: same elapsed time -> same eased distance.
        c30.frame(Vec3::ZERO, Vec3::Z, &FollowInput::default(), 1.0 / 30.0, &NoRays);
        for _ in 0..4 {
            c120.frame(Vec3::ZERO, Vec3::Z, &FollowInput::default(), 1.0 / 120.0, &NoRays);
        }
        assert!((c30.position.x - c120.position.x).abs() < 1e-3, "{} vs {}", c30.position.x, c120.position.x);
        // Overshoot guard: swing_rate * dt > 1.0 lands cleanly on target yaw without overshooting.
        let target = Vec3::new(5.0, 7.0, 1.5);
        let (p, _) = stick_end(90.0, false, 20.0, 3.2, 0.45, Vec3::new(5.0, 3.8, 1.95), target, 0.1, None);
        let swung = yaw_of(Vec2::new(target.x - p.x, target.y - p.y));
        assert!((swung - 90.0).abs() < 1e-3, "expected clamped swing at 90 deg, got {swung}");
    }

    #[test]
    fn combat_impulse_shakes_directionally_and_decays_cleanly_to_zero() {
        let mut cam = FollowCamera::new(CameraStyle::default(), CameraOptions::default(), Vec3::ZERO, 0.0, 1.5);
        let mut oracle = cam.clone();

        // Untouched camera is bit-for-bit identical to oracle baseline.
        assert!(!cam.is_combat_shaking());
        assert_eq!(cam.combat_shake_offset(), Vec3::ZERO);
        let (a0, b0) = (cam.camera(55.0), oracle.camera(55.0));
        assert_eq!((a0.position, a0.yaw, a0.pitch, a0.fov), (b0.position, b0.yaw, b0.pitch, b0.fov));

        // Oversized impulse clamps cleanly to COMBAT_SHAKE_MAX_AMP_M (0.055 m) and COMBAT_SHAKE_MAX_DUR_S (0.18 s).
        let dir = Vec3::new(0.0, 3.0, 4.0); // non-unit -> normalized (0, 0.6, 0.8)
        cam.add_combat_impulse(dir, 0.25, 0.50);
        assert!(cam.is_combat_shaking());
        let initial_offset = cam.combat_shake_offset();
        assert!((initial_offset.length() - COMBAT_SHAKE_MAX_AMP_M).abs() < 1e-5, "{initial_offset:?}");
        assert!((initial_offset.normalize() - dir.normalize()).length() < 1e-5);
        // Rendered camera reflects directional offset while underlying stick `position` stays unpolluted!
        assert_eq!(cam.position, oracle.position);
        assert!((cam.camera(55.0).position - (oracle.position + initial_offset)).length() < 1e-5);

        // Weaker follow-up impulse must NOT override an active stronger impact.
        cam.add_combat_impulse(Vec3::X, 0.012, 0.08);
        assert!((cam.combat_shake_offset() - initial_offset).length() < 1e-5);

        // Step across 0.18 s at 60 Hz: oscillation rebounds along axis, stays <= 0.055 m, and decays to exact zero.
        let mut saw_rebound = false;
        let unit = dir.normalize();
        for _ in 0..12 {
            cam.frame(Vec3::ZERO, Vec3::Z, &FollowInput::default(), 1.0 / 60.0, &NoRays);
            oracle.frame(Vec3::ZERO, Vec3::Z, &FollowInput::default(), 1.0 / 60.0, &NoRays);
            let off = cam.combat_shake_offset();
            assert!(off.length() <= COMBAT_SHAKE_MAX_AMP_M + 1e-6);
            if off.dot(unit) < -0.005 {
                saw_rebound = true;
            }
            // Stick camera position remains bit-for-bit identical to oracle every single frame!
            assert_eq!(cam.position, oracle.position);
        }
        assert!(saw_rebound, "spring-damped combat impulse should exhibit tactile counter-rebound");
        assert!(!cam.is_combat_shaking());
        assert_eq!(cam.combat_shake_offset(), Vec3::ZERO);
        let (a1, b1) = (cam.camera(55.0), oracle.camera(55.0));
        assert_eq!((a1.position, a1.yaw, a1.pitch, a1.fov), (b1.position, b1.yaw, b1.pitch, b1.fov));
        assert_eq!(cam, oracle);
    }

    #[test]
    fn hull_impact_shake_jolts_multi_axis_and_decays_cleanly_to_zero() {
        let mut cam = FollowCamera::new(CameraStyle::default(), CameraOptions::default(), Vec3::ZERO, 0.0, 1.5);
        let mut oracle = cam.clone();

        cam.add_combat_impulse(Vec3::X, 0.055, 0.15);
        assert_eq!(cam.hull_shake_angles(), (0.0, 0.0));
        cam.clear_combat_impulse();

        cam.add_hull_impact_shake(Vec3::new(0.85, -0.35, 0.42), 0.22, 1.45);
        assert!(cam.is_combat_shaking());
        let off0 = cam.combat_shake_offset();
        assert!(off0.length() > COMBAT_SHAKE_MAX_AMP_M * 2.5, "expected heavy hull displacement, got {off0:?}");
        let (yj0, pj0) = cam.hull_shake_angles();
        assert!(pj0.abs() > 0.5 || yj0.abs() > 0.2, "expected angular camera rattle, got ({yj0}, {pj0})");
        assert_eq!(cam.position, oracle.position);

        for _ in 0..92 {
            cam.frame(Vec3::ZERO, Vec3::Z, &FollowInput::default(), 1.0 / 60.0, &NoRays);
            oracle.frame(Vec3::ZERO, Vec3::Z, &FollowInput::default(), 1.0 / 60.0, &NoRays);
            assert_eq!(cam.position, oracle.position);
        }
        assert!(!cam.is_combat_shaking());
        assert_eq!(cam.combat_shake_offset(), Vec3::ZERO);
        assert_eq!(cam.hull_shake_angles(), (0.0, 0.0));
        assert_eq!(cam, oracle);
    }
}
