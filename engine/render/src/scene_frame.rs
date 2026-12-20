//! - Scene::virtual method, the per-frame call: the first draw's warm-up, the frame count
//! the focus Gob put at the scene's point, the waiting textures, the draw lists
//! the OpenGL state, then virtual method and the
//! counters
//! - Scene::virtual method, the draw: the dirt textures, the camera into the vertex
//! programs' env[92..89] (an NV2x card only), the fog, the rooms, the coloured volumes, the
//! shadows, the Gob lists, the particles, the sabers, the attached effects, the stencil list, the
//! frame-buffer effects and the flares, each behind its gate
//! - Scene::virtual method, every Gob's Animate, last to first
//! - Scene::virtual method, the scene's segment test: the rooms (or the scene's BSP), then
//! the Gobs.

// The negated compares are the game's: a NaN takes the branch the x87 flags send it down.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::aur_math::V3;
use crate::hit_check::HitInfo;

/// The capabilities the scene enables and disables.
pub mod cap {
    /// [0]
    pub const BLEND: u32 = 0xbe2;
    /// [1]
    pub const ALPHA_TEST: u32 = 0xbc0;
    /// [2]
    pub const FOG: u32 = 0xb60;
    /// [4]
    pub const TEXTURE_2D: u32 = 0xde1;
    /// [5]
    pub const LIGHTING: u32 = 0xb50;
    /// [10]
    pub const STENCIL_TEST: u32 = 0xb90;
    /// [11]
    pub const DEPTH_TEST: u32 = 0xb71;
    /// GL_COLOR_MATERIAL, an immediate.
    pub const COLOR_MATERIAL: u32 = 0xb57;
}

/// The client states (the table at : [0] texture coordinates, [1] normals, [2] colours
/// [3] vertices).
pub mod client {
    pub const TEXTURE_COORD_ARRAY: u32 = 0x8078;
    pub const NORMAL_ARRAY: u32 = 0x8075;
    pub const COLOR_ARRAY: u32 = 0x8076;
    pub const VERTEX_ARRAY: u32 = 0x8074;
}

/// GL_SRC_ALPHA and GL_ONE_MINUS_SRC_ALPHA.
pub const SRC_ALPHA: u32 = 0x302;
pub const ONE_MINUS_SRC_ALPHA: u32 = 0x303;
/// The depth and alpha functions: [3] GL_LEQUAL, [4] GL_GREATER.
pub const LEQUAL: u32 = 0x203;
pub const GREATER: u32 = 0x204;
pub const FRONT: u32 = 0x404;
pub const AMBIENT: u32 = 0x1200;
pub const DIFFUSE: u32 = 0x1201;
pub const EMISSION: u32 = 0x1600;
/// GL_LIGHT_MODEL_AMBIENT.
pub const LIGHT_MODEL_AMBIENT: u32 = 0xb53;
/// GL_VERTEX_PROGRAM_ARB, the target of the env parameters.
pub const VERTEX_PROGRAM: u32 = 0x8620;
/// The attribute bits virtual method pushes (GL_ENABLE_BIT | GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT
/// |...: 0x6080).
pub const FRAME_ATTRIBUTES: u32 = 0x6080;
/// GLRender::primTypeTranslationTable: DrawFromVerts' primitive by the game's index.
pub const PRIMITIVES: [u32; 8] = [0, 1, 3, 4, 5, 6, 7, 8];
/// The first env parameter the camera's frame goes to.
pub const CAMERA_ENV: u32 = 0x5c;
/// The light set-up's reach for a Gob of a scene with no rooms.
pub const ROOMLESS_REACH: f32 = 2.0;
pub const GOB_LIGHTS: u32 = 3;

/// One OpenGL call of the scene's frame, with its arguments as the engine passes them.
#[derive(Clone, Debug, PartialEq)]
pub enum Gl {
    Enable(u32),
    Disable(u32),
    EnableClientState(u32),
    DisableClientState(u32),
    BlendFunc(u32, u32),
    /// glDepthMask (its argument pushed as a dword).
    DepthMask(u32),
    DepthFunc(u32),
    AlphaFunc(u32, f32),
    PushAttrib(u32),
    PopAttrib,
    /// glMaterialfv(face, name, the four floats).
    Material(u32, u32, [f32; 4]),
    /// glLightModelfv(name, the four floats Homogenize made).
    LightModel(u32, [f32; 4]),
    StencilMask(u32),
    /// glStencilFunc(func, ref, mask).
    StencilFunc(u32, i32, u32),
    StencilOp(u32, u32, u32),
    ColorMask([u32; 4]),
    FrontFace(u32),
    PushMatrix,
    PopMatrix,
    Translate(V3),
    /// glMultMatrixf.
    MultMatrix([f32; 16]),
    /// glColor4f.
    Color([f32; 4]),
    /// glColor4fv.
    ColorV([f32; 4]),
    Begin(u32),
    /// glVertex3fv.
    Vertex(V3),
    End,
    /// An ARB program's env parameter (target, index, x, y, z, w): glProgramEnvParameter4fARB
    /// or the pointer it calls.
    ProgramEnv(u32, u32, [f32; 4]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum List {
    SceneGobs,
    /// The Gobs Animate runs on before the draw when the draw does not.
    Animated,
    Sabers,
    Attached,
    Parts67,
    Parts68,
    Triggers,
}

/// What the scene's frame calls of its own collaborators, in the game's order.
pub trait FrameHost {
    /// An OpenGL call.
    fn gl(&mut self, call: Gl);
    /// The window's message pump, called before
    /// each Gob of a pass.
    fn pump(&mut self);
    /// A list's count and item (see [`List`]).
    fn list_len(&self, list: List) -> i32;
    fn list_item(&self, list: List, i: i32) -> u32;
    fn position(&self, gob: u32) -> V3;
    fn radius(&self, gob: u32) -> f32;
    /// A Gob's shadow light record.
    fn light_record(&self, gob: u32) -> u32;
    /// A Gob's byte.
    fn animated_by_draw(&self, gob: u32) -> bool;
    /// A trigger volume's byte.
    fn trigger_stenciled(&self, volume: u32) -> bool;

    fn lights_prioritize(&mut self, at: V3);
    fn lights_enable(&mut self);
    fn lights_dynamic_only(&mut self);
    fn lights_highest(&mut self, count: u32);
    fn lights_highest_fade(&mut self, count: u32, record: u32);
    fn lights_for_gob(&mut self, at: V3, radius: f32);
    /// the fixed-function lights within reach (ff_lights.rs `enable_near`).
    fn lights_near(&mut self, at: V3, reach: f32);
    /// the list of the lights chosen; virtual method
    /// copies it (CExoArrayList<int>::List) and frees the copy.
    fn chosen_lights(&mut self, which: u32) -> Vec<u32>;
    /// The LightManager's.
    fn lights_first(&self) -> u32;
    fn light_frame(&mut self);

    /// A Gob's draw, Animate, and the attached
    /// effect's draw.
    fn gob_draw(&mut self, gob: u32);
    fn gob_animate(&mut self, gob: u32, dt: f32);
    fn gob_draw_attached(&mut self, gob: u32);
    /// A part's draw: the part lists and the trigger volumes.
    fn part_draw(&mut self, part: u32);
    /// : the beaming parts' colour state (beam_state.rs; [`beam_state_calls`] runs it over
    /// this host's GL).
    fn beam_state(&mut self);

    /// One of the scene's own virtuals, with its dword arguments: virtual method's
    /// and virtual method's calls to the passes.
    fn scene_call(&mut self, slot: u32, args: &[u32]);
}

/// DrawFromVerts: glBegin with the
/// primitive [`PRIMITIVES`] gives, a glVertex3fv per vertex, glEnd.
pub fn draw_from_verts(host: &mut impl FrameHost, primitive: usize, vertices: &[V3]) {
    host.gl(Gl::Begin(PRIMITIVES[primitive]));
    for v in vertices {
        host.gl(Gl::Vertex(*v));
    }
    host.gl(Gl::End);
}

/// The lights a Gob of the sabers' and the second list's passes is drawn with: set up at the point
/// with the Gob's radius, prioritized at the point, then the three highest (faded with the Gob's
/// shadow light record when it has one).
fn gob_lights(host: &mut impl FrameHost, at: V3, radius: f32, record: u32) {
    host.lights_for_gob(at, radius);
    host.lights_prioritize(at);
    if record == 0 {
        host.lights_highest(GOB_LIGHTS);
    } else {
        host.lights_highest_fade(GOB_LIGHTS, record);
    }
}

/// Scene::virtual method, the saber list
/// after the particles: blending on, then each in list order lit at its position and drawn.
pub fn draw_sabers(host: &mut impl FrameHost) {
    host.gl(Gl::Enable(cap::BLEND));
    let mut i = 0;
    while i < host.list_len(List::Sabers) {
        let gob = host.list_item(List::Sabers, i);
        let at = host.position(gob);
        gob_lights(host, at, host.radius(gob), host.light_record(gob));
        host.gob_draw(gob);
        i += 1;
    }
}

pub fn draw_attached(host: &mut impl FrameHost) -> i32 {
    let shown = host.list_len(List::Attached);
    let mut i = 0;
    while i < host.list_len(List::Attached) {
        host.pump();
        let gob = host.list_item(List::Attached, i);
        let at = host.position(gob);
        host.lights_for_gob(at, host.radius(gob));
        host.lights_prioritize(at);
        host.lights_highest(GOB_LIGHTS);
        host.gob_draw_attached(gob);
        i += 1;
    }
    shown
}

/// Scene::virtual method, virtual method's state: the texture coordinate, vertex, normal and
/// colour arrays on, blending and the depth test on, depth writes off, SRC_ALPHA /
/// ONE_MINUS_SRC_ALPHA, lighting on; the attached effects (the scene's dispatch table, virtual method
/// here [`draw_attached`]); depth writes on again. Answers virtual method's count.
pub fn draw_attached_pass(host: &mut impl FrameHost) -> i32 {
    host.gl(Gl::EnableClientState(client::TEXTURE_COORD_ARRAY));
    host.gl(Gl::EnableClientState(client::VERTEX_ARRAY));
    host.gl(Gl::EnableClientState(client::NORMAL_ARRAY));
    host.gl(Gl::EnableClientState(client::COLOR_ARRAY));
    host.gl(Gl::Enable(cap::BLEND));
    host.gl(Gl::Enable(cap::DEPTH_TEST));
    host.gl(Gl::DepthMask(0));
    host.gl(Gl::BlendFunc(SRC_ALPHA, ONE_MINUS_SRC_ALPHA));
    host.gl(Gl::Enable(cap::LIGHTING));
    let shown = draw_attached(host);
    host.gl(Gl::DepthMask(1));
    shown
}

pub fn draw_parts_67(host: &mut impl FrameHost) -> bool {
    let first = host.lights_first();
    let chosen = host.chosen_lights(1);
    if chosen.len() == 1 && first != chosen[0] {
        return false;
    }
    let mut i = 0;
    while i < host.list_len(List::Parts67) {
        let part = host.list_item(List::Parts67, i);
        host.part_draw(part);
        i += 1;
    }
    true
}

pub fn draw_parts_68(host: &mut impl FrameHost, on: bool) {
    if !on {
        return;
    }
    host.beam_state();
    let mut i = 0;
    while i < host.list_len(List::Parts68) {
        let part = host.list_item(List::Parts68, i);
        host.part_draw(part);
        i += 1;
    }
}

/// (beam_state.rs) over a frame host's GL: what a host's `beam_state` runs (its five calls as
/// [`Gl::BlendFunc`], [`Gl::ColorMask`], [`Gl::Disable`], [`Gl::ColorV`] and [`Gl::StencilMask`]).
pub fn beam_state_calls(host: &mut impl FrameHost, g: &mut crate::beam_state::BeamGlobals) {
    struct Calls<'a, H: FrameHost>(&'a mut H);
    impl<H: FrameHost> crate::soft_shadows::SoftHost for Calls<'_, H> {
        fn call(&mut self, f: u32, a: &[u32]) -> u32 {
            use crate::beam_state::{GL_COLOR4FV, GL_COLOR_MASK};
            use crate::soft_shadows::gl;
            let call = match f {
                gl::BLEND_FUNC => Gl::BlendFunc(a[0], a[1]),
                GL_COLOR_MASK => Gl::ColorMask([a[0], a[1], a[2], a[3]]),
                gl::DISABLE => Gl::Disable(a[0]),
                GL_COLOR4FV => Gl::ColorV([a[0], a[1], a[2], a[3]].map(f32::from_bits)),
                _ => Gl::StencilMask(a[0]),
            };
            self.0.gl(call);
            0
        }
        fn generate(&mut self, _: u32, _: u32) -> u32 {
            0
        }
        fn get_integer(&mut self, _: u32) -> u32 {
            0
        }
        fn text(&mut self, _: u32, _: &[u32], _: &str) {}
    }
    crate::beam_state::beam_globals_update(&mut Calls(host), g);
}

pub fn draw_triggers_plain(host: &mut impl FrameHost, on: bool) {
    if !on {
        return;
    }
    host.gl(Gl::Disable(cap::BLEND));
    host.gl(Gl::Disable(cap::TEXTURE_2D));
    host.gl(Gl::Disable(cap::LIGHTING));
    let mut i = 0;
    while i < host.list_len(List::Triggers) {
        let volume = host.list_item(List::Triggers, i);
        if !host.trigger_stenciled(volume) {
            host.part_draw(volume);
        }
        i += 1;
    }
    host.gl(Gl::Enable(cap::BLEND));
    host.gl(Gl::Enable(cap::TEXTURE_2D));
    host.gl(Gl::Enable(cap::LIGHTING));
}

/// The scene's dispatch table offsets of the passes the frame calls.
pub mod slot {
    pub const V43: u32 = 0xa8;
    pub const V47: u32 = 0xb8;
    pub const V48: u32 = 0xbc;
    pub const V49: u32 = 0xc0;
    pub const V50: u32 = 0xc4;
    pub const V51: u32 = 0xc8;
    pub const V52: u32 = 0xcc;
    pub const V55: u32 = 0xd8;
    pub const V56: u32 = 0xdc;
    pub const V58: u32 = 0xe4;
    pub const V59: u32 = 0xe8;
    pub const V60: u32 = 0xec;
    pub const V62: u32 = 0xf4;
    pub const V70: u32 = 0x114;
    pub const V71: u32 = 0x118;
    pub const V72: u32 = 0x11c;
    pub const V74: u32 = 0x124;
    pub const V75: u32 = 0x128;
}

/// Scene::virtual method, the room pass's set-up: the light frame, the
/// LightManager's EnableLightsDynamicOnly, the front material white in ambient and diffuse and black
/// in emission (alpha 1), then the rooms and the grass.
pub fn draw_rooms(host: &mut impl FrameHost) {
    host.light_frame();
    host.lights_dynamic_only();
    let white = [1.0; 4];
    host.gl(Gl::Material(FRONT, AMBIENT, white));
    host.gl(Gl::Material(FRONT, DIFFUSE, white));
    host.gl(Gl::Material(FRONT, EMISSION, [0.0, 0.0, 0.0, 1.0]));
    host.scene_call(slot::V55, &[]);
    host.scene_call(slot::V62, &[]);
}

/// Scene::virtual method, the frame of a scene with no rooms and no BSP (the GUI's model
/// scenes): EnableLights, the alpha test off (the cap table's [1]), the light frame, then each of
/// the scene's Gobs with the fixed-function lights within 2 of its position and
/// drawn.
pub fn draw_roomless(host: &mut impl FrameHost) {
    host.lights_enable();
    host.gl(Gl::Disable(cap::ALPHA_TEST));
    host.light_frame();
    let mut i = 0;
    while i < host.list_len(List::SceneGobs) {
        let gob = host.list_item(List::SceneGobs, i);
        host.lights_near(host.position(gob), ROOMLESS_REACH);
        let gob = host.list_item(List::SceneGobs, i);
        host.gob_draw(gob);
        i += 1;
    }
}

pub fn animate(host: &mut impl FrameHost, replay: bool, dt: f32) {
    if replay {
        let mut k = host.list_len(List::Animated);
        while k != 0 {
            k -= 1;
            if k < host.list_len(List::Animated) {
                let gob = host.list_item(List::Animated, k);
                host.gob_animate(gob, dt);
            }
        }
    }
    let mut k = host.list_len(List::SceneGobs);
    while k != 0 {
        k -= 1;
        if k < host.list_len(List::SceneGobs) {
            let gob = host.list_item(List::SceneGobs, k);
            if !replay || !host.animated_by_draw(gob) {
                host.gob_animate(gob, dt);
            }
        }
    }
}

/// What the frame and the draw read of the scene (the real offsets).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneFrame {
    /// : the frames drawn (0 before the first: the warm-up).
    pub frames: u32,
    /// : the ambient colour (the light model's ambient during the Gobs).
    pub ambient: V3,
    /// : the scene's BSP (0 for none), : its room count, : the current room.
    pub bsp: u32,
    pub rooms: u32,
    pub current_room: u32,
    /// : the scene's point (the party leader's position: the focus Gob goes there).
    pub point: V3,
    pub noise: u32,
    pub distortion: u32,
    pub dirt: [u32; 3],
    pub clair: u32,
    pub holo: u32,
}

/// The switches and counters the draw reads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawGates {
    /// (1): the room pass.
    pub rooms: bool,
    /// (.bss, never written: the shipped game never sets it): the coloured stencil
    /// volumes' two sets.
    pub volumes: bool,
    /// : shadows on (swkotor2.ini Shadows).
    pub shadows: bool,
    /// (1): the Gob lists.
    pub gobs: bool,
    /// : the stencil list's count: above 0 the frame-buffer
    /// effects' mask takes 0x20.
    pub stenciled: i32,
    /// AurNV2xLevelShadersAvailable and (the ARB vertex programs loaded).
    pub nv2x: bool,
    pub arb_programs: bool,
    pub camera_position: V3,
    pub camera_orientation: [f32; 4],
}

/// The globals virtual method writes: (the holo texture), (the distortion
/// texture) and (fx_Clair01).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawGlobals {
    pub holo: u32,
    pub distortion: u32,
    pub clair: u32,
}

/// What virtual method calls besides the GL and the scene's passes.
pub trait DrawHost: FrameHost {
    fn dirt_texture(&mut self, slot: u32, texture: u32);
    /// : the stencil cleared to `(1 << (bits - 1)) - 1` and its mask 0xff.
    fn stencil_clear(&mut self);
    /// and (the scene): the debug spheres and walkmesh, the
    /// third debug draw (each does nothing unless a developer switch is on).
    fn debug_spheres(&mut self);
    fn debug_walkmesh(&mut self);
    fn debug_lines(&mut self);
    fn noise_texture(&mut self, texture: u32);
    fn frame_effects(&mut self, mask: u32);
    fn post_flare(&mut self, mask: u32);
}

/// The camera's frame for the vertex programs: env[0x5c] = (x axis's x, y's x, z's x, the
/// position's x), env[0x5b] and [0x5a] the same for y and z, env[0x59] = (0, 0, 0, 1); the axes
/// Quaternion::ydir and zdir make of the orientation (skin.rs `axes`, as
/// lays them in rows).
pub fn camera_env(position: V3, orientation: [f32; 4]) -> [[f32; 4]; 4] {
    let m = crate::skin::axes(orientation);
    [
        [m[0], m[3], m[6], position[0]],
        [m[1], m[4], m[7], position[1]],
        [m[2], m[5], m[8], position[2]],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Scene::virtual method, the scene's draw, step by step.
pub fn draw(host: &mut impl DrawHost, scene: &SceneFrame, gates: &DrawGates, globals: &mut DrawGlobals) {
    host.dirt_texture(0, scene.dirt[0]);
    host.dirt_texture(1, scene.dirt[1]);
    host.dirt_texture(2, scene.dirt[2]);
    globals.holo = scene.holo;
    if gates.nv2x {
        let env = camera_env(gates.camera_position, gates.camera_orientation);
        // The first through glProgramEnvParameter4fARB, the
        // other three through behind the same test.
        for (k, e) in env.iter().enumerate() {
            if gates.arb_programs {
                host.gl(Gl::ProgramEnv(VERTEX_PROGRAM, CAMERA_ENV - k as u32, *e));
            }
        }
    }
    host.scene_call(slot::V75, &[]);
    host.gl(Gl::Enable(cap::BLEND));
    host.gl(Gl::BlendFunc(SRC_ALPHA, ONE_MINUS_SRC_ALPHA));
    host.gl(Gl::Disable(cap::STENCIL_TEST));
    host.gl(Gl::DisableClientState(client::COLOR_ARRAY));
    host.gl(Gl::Disable(cap::COLOR_MATERIAL));
    host.gl(Gl::LightModel(LIGHT_MODEL_AMBIENT, [0.0, 0.0, 0.0, 1.0]));
    host.gl(Gl::DepthMask(1));
    if gates.rooms {
        host.scene_call(slot::V50, &[]);
    }
    host.gl(Gl::LightModel(LIGHT_MODEL_AMBIENT, [scene.ambient[0], scene.ambient[1], scene.ambient[2], 1.0]));
    host.gl(Gl::DisableClientState(client::COLOR_ARRAY));
    host.gl(Gl::Disable(cap::COLOR_MATERIAL));
    if gates.volumes {
        host.stencil_clear();
        host.scene_call(slot::V71, &[]);
        host.scene_call(slot::V72, &[0]);
    }
    host.stencil_clear();
    if scene.current_room != 0 && gates.shadows {
        host.scene_call(slot::V48, &[0, 1, 1, 0]);
    }
    if gates.gobs {
        host.scene_call(slot::V49, &[]);
        host.scene_call(slot::V58, &[]);
    }
    host.debug_spheres();
    host.debug_walkmesh();
    if gates.volumes {
        host.stencil_clear();
        host.scene_call(slot::V72, &[1]);
    }
    host.scene_call(slot::V70, &[]);
    host.scene_call(slot::V60, &[]);
    host.debug_lines();
    host.scene_call(slot::V52, &[]);
    host.scene_call(slot::V59, &[]);
    host.noise_texture(scene.noise);
    globals.distortion = scene.distortion;
    globals.clair = scene.clair;
    host.gl(Gl::AlphaFunc(GREATER, 0.0));
    if scene.current_room != 0 {
        host.frame_effects(if gates.stenciled > 0 { 0x3f } else { 0x1f });
    }
    host.scene_call(slot::V51, &[]);
    if scene.current_room != 0 {
        host.gl(Gl::Disable(cap::DEPTH_TEST));
        host.gl(Gl::Disable(cap::LIGHTING));
        host.post_flare(0x1f);
    }
    host.gl(Gl::Disable(cap::STENCIL_TEST));
    host.gl(Gl::Disable(cap::LIGHTING));
    host.gl(Gl::Enable(cap::ALPHA_TEST));
    host.gl(Gl::Enable(cap::DEPTH_TEST));
    host.gl(Gl::Enable(cap::BLEND));
    host.gl(Gl::Disable(cap::FOG));
    host.gl(Gl::DisableClientState(client::NORMAL_ARRAY));
    host.gl(Gl::DisableClientState(client::TEXTURE_COORD_ARRAY));
    host.gl(Gl::DisableClientState(client::VERTEX_ARRAY));
    host.gl(Gl::DisableClientState(client::COLOR_ARRAY));
    host.gl(Gl::Disable(cap::COLOR_MATERIAL));
}

/// The globals virtual method reads and writes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameGlobals {
    /// and both set: a replay frame (the frame count goes up after the
    /// draw instead of before it, and virtual method leaves the draw's Gobs alone).
    pub replay: bool,
    pub window_test: bool,
    /// : the alpha test's reference.
    pub alpha_reference: f32,
    /// : the frame time.
    pub dt: f32,
    pub last_scene: u32,
    pub time: u32,
    pub third: i32,
    pub drawing: u32,
    pub zeroed: [u32; 2],
    pub textures_current: u8,
    pub counted: [i32; 3],
    pub largest_sum: i32,
    pub largest: [i32; 2],
}

/// What virtual method calls besides the GL and the scene's passes.
pub trait FrameCallHost: FrameHost {
    /// AurATIValidate and timeGetTime.
    fn ati_validate(&mut self);
    fn time(&mut self) -> u32;
    /// : the first draw's emitter warm-up (Scene::warm_up).
    fn warm_up(&mut self);
    /// : whether the window has a client area to draw to.
    fn window_shown(&mut self) -> bool;
    fn focus_to(&mut self, point: V3);
    fn textures_make_current(&mut self);
    fn textures_refresh(&mut self);
    /// (the scene): the frame's draw lists (scene_rooms.rs).
    fn draw_lists(&mut self);
    fn wind_step(&mut self, dt: f32);
}

/// What Scene::virtual method calls. The hit record in hand is while the rooms are
/// tested.
pub trait SegmentHost {
    /// CHitInfo::ClearOutput on the scene's own record ([`HitInfo::clear_output`]).
    fn clear_output(&mut self, info: &mut HitInfo);
    fn room_count(&self) -> i32;
    fn room(&self, i: i32) -> u32;
    /// : the
    /// scene's BSP under the segment; it may write the point either way.
    fn bsp_hit(&mut self, bsp: u32, from: V3, to: V3, point: &mut V3, info: &HitInfo) -> bool;
    fn room_box(&mut self, room: u32, from: V3, to: V3) -> bool;
    /// : the room's
    /// walkmesh under the segment.
    fn room_hit(&mut self, room: u32, from: V3, to: V3, point: &mut V3, info: &HitInfo) -> bool;
    /// ( on the scene: from and to by value, the point's address, the
    /// record): the Gobs under the segment (hit_check.rs `gobs_hit`); answers the Gob.
    fn gobs_hit(&mut self, from: V3, to: V3, point: &mut V3, info: &mut HitInfo) -> u32;
    /// SafePointer<CAurObject>::operator= on the record's (the reference
    /// counts of the old and new Gob).
    fn hold_gob(&mut self, info: &mut HitInfo, gob: u32);
}

pub fn segment(host: &mut impl SegmentHost, bsp: u32, from: V3, to: V3, mut out: Option<&mut V3>, info: Option<&mut HitInfo>, default: &mut HitInfo) -> u32 {
    let info = match info {
        Some(info) => info,
        None => {
            host.clear_output(default);
            default
        }
    };
    let mut to = to;
    let mut gob = 0;
    let hit = |info: &mut HitInfo, kind: u32, to: V3, out: &mut Option<&mut V3>| {
        info.kind = kind;
        info.point = to;
        if let Some(o) = out.as_deref_mut() {
            *o = to;
        }
    };
    if info.skip_rooms == 0 {
        if host.room_count() == 0 {
            let mut point = to;
            let found = host.bsp_hit(bsp, from, to, &mut point, info);
            to = point;
            if found {
                hit(info, 1, to, &mut out);
            }
        }
        let mut i = 0;
        while i < host.room_count() {
            let room = host.room(i);
            if host.room_box(room, from, to) {
                let mut point = to;
                let found = host.room_hit(room, from, to, &mut point, info);
                to = point;
                if found {
                    hit(info, 1, to, &mut out);
                    info.room = room;
                }
            }
            i += 1;
        }
    }
    if info.rooms_only == 0 {
        let mut point = to;
        gob = host.gobs_hit(from, to, &mut point, info);
        to = point;
        if gob != 0 {
            hit(info, 2, to, &mut out);
        }
    }
    host.hold_gob(info, gob);
    info.gob = gob;
    info.kind
}

/// Scene::virtual method, the scene's frame, step by step. Answers whether it drew.
pub fn frame(host: &mut impl FrameCallHost, this: u32, scene: &mut SceneFrame, g: &mut FrameGlobals) -> bool {
    host.ati_validate();
    g.last_scene = this;
    g.time = host.time();
    if scene.frames == 0 {
        host.warm_up();
    }
    if !g.replay {
        scene.frames = scene.frames.wrapping_add(1);
    }
    g.third = g.third.wrapping_add(1).wrapping_rem(3);
    if !g.window_test || !host.window_shown() {
        if g.replay {
            scene.frames = scene.frames.wrapping_add(1);
        }
        return false;
    }
    g.zeroed = [0, 0];
    host.focus_to(scene.point);
    g.textures_current = 1;
    host.textures_make_current();
    host.textures_refresh();
    g.drawing = this;
    host.draw_lists();
    host.gl(Gl::PushAttrib(FRAME_ATTRIBUTES));
    host.gl(Gl::DepthFunc(LEQUAL));
    host.gl(Gl::EnableClientState(client::NORMAL_ARRAY));
    host.gl(Gl::EnableClientState(client::TEXTURE_COORD_ARRAY));
    host.gl(Gl::EnableClientState(client::VERTEX_ARRAY));
    host.gl(Gl::Enable(cap::ALPHA_TEST));
    host.gl(Gl::AlphaFunc(GREATER, g.alpha_reference));
    host.gl(Gl::Enable(cap::LIGHTING));
    if scene.bsp == 0 && scene.rooms == 0 {
        host.scene_call(slot::V74, &[]);
        g.drawing = 0;
        host.gl(Gl::PopAttrib);
        if g.replay {
            scene.frames = scene.frames.wrapping_add(1);
        }
        return true;
    }
    host.wind_step(g.dt);
    host.scene_call(slot::V47, &[]);
    host.gl(Gl::PopAttrib);
    g.drawing = 0;
    let sum = g.counted[0].wrapping_add(g.counted[1]).wrapping_add(g.counted[2]);
    if g.largest_sum < sum {
        g.largest_sum = sum;
    }
    if g.largest[0] < g.counted[1] {
        g.largest[0] = g.counted[1];
    }
    g.counted[1] = 0;
    if g.largest[1] < g.counted[2] {
        g.largest[1] = g.counted[2];
    }
    g.counted[2] = 0;
    host.scene_call(slot::V43, &[]);
    if g.replay {
        scene.frames = scene.frames.wrapping_add(1);
    }
    true
}

/// The name prefix virtual method tests.
pub const FOCUS_GOB_PREFIX: &str = "c_focusgob";
/// The node a Gob in a cutscene is lit at.
pub const CUTSCENE_DUMMY: &str = "cutscenedummy";

/// What virtual method calls besides the GL and the light manager.
pub trait SecondListHost: FrameHost {
    fn second_len(&self) -> i32;
    fn second_item(&self, i: i32) -> u32;
    /// _qsort of the list with (room_gob.rs's Gob order).
    fn sort_second(&mut self);
    fn lights_clear_counts(&mut self);
    fn sight_test(&mut self, gob: u32) -> bool;
    fn model_class(&self, gob: u32) -> Option<u16>;
    /// Gob::IsInCutscene.
    fn in_cutscene(&mut self, gob: u32) -> bool;
    fn find_part(&mut self, gob: u32, name: &str) -> u32;
    /// The part's dispatch table (the world position's and orientation's addresses): its frame.
    fn part_frame(&mut self, part: u32, position: &mut V3, orientation: &mut [f32; 4]);
    /// `_strnicmp == 0`.
    fn focus_named(&mut self, gob: u32) -> bool;
    /// The LightManager's virtual method.
    fn lights_focus(&mut self, count: u32, at: V3);
}

/// The switches virtual method reads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SecondListGates {
    pub replay: bool,
    /// the frame time a replay frame animates with.
    pub dt: f32,
    /// : characters drawn with the depth test off.
    pub characters_on_top: bool,
    /// : the focus Gob's lights.
    pub focus_lights: bool,
    /// (1): the Gobs drawn.
    pub draw: bool,
}

/// virtual method's cutscene dummy frame (the statics and, set to the
/// origin and (1, 0, 0, 0) the first time; the bits of say which are set).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DummyFrame {
    pub guard: u32,
    pub position: V3,
    pub orientation: [f32; 4],
}

pub fn draw_second_list(host: &mut impl SecondListHost, g: &SecondListGates, dummy: &mut DummyFrame) -> Option<i32> {
    if host.second_len() == 0 {
        return None;
    }
    host.sort_second();
    let shown = host.second_len();
    host.lights_clear_counts();
    let mut k = host.second_len();
    while k != 0 {
        k -= 1;
        host.pump();
        let gob = host.second_item(k);
        if g.replay {
            if k >= host.second_len() {
                continue;
            }
            host.gob_animate(gob, g.dt);
            if k >= host.second_len() {
                continue;
            }
        }
        if !host.sight_test(gob) {
            continue;
        }
        if g.characters_on_top && host.model_class(gob).is_some_and(|c| c & 4 != 0) {
            host.gl(Gl::Disable(cap::DEPTH_TEST));
        }
        let mut at = host.position(gob);
        let radius = host.radius(gob);
        let part = if host.in_cutscene(gob) { host.find_part(gob, CUTSCENE_DUMMY) } else { 0 };
        if part == 0 {
            host.lights_for_gob(at, radius);
        } else {
            if dummy.guard & 1 == 0 {
                dummy.guard |= 1;
                dummy.position = [0.0; 3];
            }
            if dummy.guard & 2 == 0 {
                dummy.guard |= 2;
                dummy.orientation = [1.0, 0.0, 0.0, 0.0];
            }
            host.part_frame(part, &mut dummy.position, &mut dummy.orientation);
            host.lights_for_gob(dummy.position, radius);
            at = dummy.position;
        }
        host.lights_prioritize(at);
        let record = host.light_record(gob);
        if record == 0 {
            host.lights_highest(GOB_LIGHTS);
        } else {
            host.lights_highest_fade(GOB_LIGHTS, record);
        }
        if g.focus_lights && host.focus_named(gob) {
            host.lights_focus(GOB_LIGHTS, host.position(gob));
        }
        host.gl(Gl::Enable(cap::BLEND));
        host.gl(Gl::BlendFunc(SRC_ALPHA, ONE_MINUS_SRC_ALPHA));
        if g.draw {
            host.gob_draw(gob);
        }
        if g.characters_on_top && host.model_class(gob).unwrap_or(0) & 4 != 0 {
            host.gl(Gl::Enable(cap::DEPTH_TEST));
        }
    }
    Some(shown)
}

/// A light of the LightManager's chosen list as the shadow passes read it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowLight {
    pub light: u32,
    pub radius: f32,
    pub shadow_radius: f32,
    pub position: V3,
}

impl ShadowLight {
    /// The reach: the shadow radius when it is above 0 (a NaN is not), else the radius.
    pub fn reach(&self) -> f32 {
        if self.shadow_radius > 0.0 { self.shadow_radius } else { self.radius }
    }
}

/// What virtual method and virtual method call.
pub trait ShadowHost: FrameHost {
    fn shadow_lights(&mut self) -> Vec<ShadowLight>;
    fn main_len(&self) -> i32;
    fn main_item(&self, i: i32) -> u32;
    fn controller(&self, gob: u32) -> u32;
    fn controller_says(&mut self, controller: u32) -> bool;
    fn shadow_switch(&self, gob: u32) -> i16;
    fn has_mesh(&self, gob: u32) -> bool;
    /// The Gob's model class word (None without a model).
    fn class_of(&self, gob: u32) -> Option<u16>;
    fn cast(&mut self, gob: u32, light: u32);
    fn parts_len(&self) -> i32;
    fn parts_item(&self, i: i32) -> u32;
    fn part_position(&self, part: u32) -> V3;
    fn part_orientation(&self, part: u32) -> [f32; 4];
    /// The part's dispatch table (the light's position by value, the reach): whether the light
    /// reaches it.
    fn part_reached(&mut self, part: u32, light: V3, reach: f32) -> bool;
    /// The part's Project.
    fn part_project(&mut self, part: u32, light: V3, reach: f32, plane: [f32; 4]);
}

pub const CASTER_RANGE: f32 = 35.0;

pub fn cast_shadows(host: &mut impl ShadowHost, replay: bool, dt: f32, range_on: bool, point: V3) -> Vec<(u32, u32)> {
    use crate::aur_math::{magnitude, sub};
    let mut casts = Vec::new();
    let lights = host.shadow_lights();
    if lights.is_empty() {
        return casts;
    }
    let mut k = host.main_len();
    while k != 0 {
        k -= 1;
        if replay {
            if k >= host.main_len() {
                continue;
            }
            let gob = host.main_item(k);
            if host.controller(gob) != 0 {
                host.gob_animate(gob, dt);
            }
            if k >= host.main_len() {
                continue;
            }
        }
        let gob = host.main_item(k);
        if host.shadow_switch(gob) == 0 || !host.has_mesh(gob) {
            continue;
        }
        if range_on {
            let d = magnitude(sub(point, host.position(gob)));
            if CASTER_RANGE < d {
                continue;
            }
        }
        let class = host.class_of(gob);
        let character = class.is_none_or(|c| c & 4 != 0);
        if !character {
            let controller = host.controller(gob);
            if controller == 0 || !host.controller_says(controller) {
                continue;
            }
        }
        for light in &lights {
            let reach = light.reach();
            let d = magnitude(sub(light.position, host.position(gob)));
            if d < reach {
                host.cast(gob, light.light);
                casts.push((gob, light.light));
            }
        }
    }
    casts
}

/// The smallest reach virtual method gives a light and what it adds to the far plane's
/// distance.
pub const PART_SHADOW_MIN_REACH: f32 = 5.0;
pub const FAR_PLANE_MARGIN: f64 = 0.05;

pub fn project_parts(host: &mut impl ShadowHost, far_plane: [f32; 4], snap: bool) {
    use crate::aur_math::{conjugate, plane_to_local, rotate, sub};
    let plane = [far_plane[0], far_plane[1], far_plane[2], (f64::from(far_plane[3]) + FAR_PLANE_MARGIN) as f32];
    let lights = host.shadow_lights();
    for light in &lights {
        let reach = light.reach();
        let reach = if PART_SHADOW_MIN_REACH < reach { reach } else { PART_SHADOW_MIN_REACH };
        let mut i = 0;
        while i < host.parts_len() {
            let part = host.parts_item(i);
            if host.part_reached(part, light.position, reach) {
                host.gl(Gl::PushMatrix);
                let (p, q) = (host.part_position(part), host.part_orientation(part));
                host.gl(Gl::MultMatrix(crate::aur_camera_draw::quaternion_matrix(p, q)));
                let local_plane = plane_to_local(plane, p, q, snap);
                let local_light = rotate(conjugate(q), sub(light.position, p), snap);
                host.part_project(part, local_light, reach, local_plane);
                host.gl(Gl::PopMatrix);
            }
            i += 1;
        }
    }
}

/// glFrontFace's two: GL_CW, GL_CCW.
pub const CW: u32 = 0x900;
pub const CCW: u32 = 0x901;
/// The stencil operations and the
/// functions.
pub const KEEP: u32 = 0x1e00;
pub const INCR: u32 = 0x1e02;
pub const DECR: u32 = 0x1e03;
pub const ALWAYS: u32 = 0x207;
/// The pulse's clock step: `(dt + dt) × π` a call.
pub const PULSE_PI: f64 = 3.141_592_741_012_573_2;
/// The frustum planes whose neighbours' crosses are the quad's corners (camera, 16 bytes a
/// plane): `n5 × n2`, `n3 × n5`, `n4 × n3`, `n2 × n4`, the game's order (its first corner's x is
/// `p2.z·p5.y − p2.y·p5.z`).
pub const QUAD_PLANES: [(usize, usize); 4] = [(5, 2), (3, 5), (4, 3), (2, 4)];
/// DrawFromVerts' index of GL_QUADS.
pub const QUADS_INDEX: usize = 6;

/// A trigger volume as virtual method reads it (a PartTrigger, which AurPartTriggerCreate files in the
/// rooms' lists and copies to; ren-gob-animate-triggers-emitters'
/// trigger_part.rs builds them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    pub volume: u32,
    /// : drawn by the stencil passes; : which of the two passes.
    pub stenciled: bool,
    pub pass: u8,
    pub colour: [f32; 4],
    pub pulse: bool,
    pub rate: f32,
}

/// What virtual method calls besides the GL.
pub trait VolumeHost {
    fn gl(&mut self, call: Gl);
    /// : the stencil's bits (glGetIntegerv(GL_STENCIL_BITS), kept); 0 draws nothing.
    fn stencil_bits(&mut self) -> i32;
    /// : the stencil cleared to `(1 << (bits - 1)) - 1`, its mask 0xff.
    fn stencil_clear(&mut self);
    /// The trigger list, read again before each.
    fn volumes_len(&self) -> i32;
    fn volume(&self, i: i32) -> Volume;
    /// The volume's own draw.
    fn fill(&mut self, volume: u32);
}

/// The quad's corners: the normalized crosses of the frustum planes' normals (`normals`, the
/// camera's planes), each `a × b` of [`QUAD_PLANES`] in doubles stored as floats, then
/// `normalize`.
pub fn quad_corners(normals: &[V3; 6]) -> [V3; 4] {
    QUAD_PLANES.map(|(a, b)| crate::bump::normalize(crate::aur_math::cross(normals[a], normals[b])))
}

/// The pulsing alpha: `sin(clock × rate)` (the product a float, the sine stored as a float) plus 1,
/// times alpha × 0.5, a float.
pub fn pulse_alpha(clock: f32, rate: f32, alpha: f32) -> f32 {
    let angle = (f64::from(clock) * f64::from(rate)) as f32;
    let s = f64::from(angle).sin() as f32;
    ((f64::from(alpha) * 0.5) * (f64::from(s) + 1.0)) as f32
}

/// The shipped game never runs it: virtual method calls virtual method and both virtual method passes only
/// with set, a.bss dword no instruction writes (its only references are the two
/// reads at and ), so the trigger volumes are filed every frame and never drawn.
#[allow(clippy::too_many_arguments)]
pub fn draw_triggers_stenciled(host: &mut impl VolumeHost, pass: u8, on: bool, clock: &mut f32, dt: f32, normals: &[V3; 6], camera: V3) {
    let bits = host.stencil_bits();
    if bits == 0 {
        return;
    }
    *clock = ((f64::from(dt) + f64::from(dt)) * PULSE_PI + f64::from(*clock)) as f32;
    if !on {
        return;
    }
    host.gl(Gl::Disable(cap::BLEND));
    host.gl(Gl::Disable(cap::TEXTURE_2D));
    host.gl(Gl::Disable(cap::LIGHTING));
    host.gl(Gl::Disable(cap::ALPHA_TEST));
    let mut chosen = Vec::new();
    let mut i = 0;
    while i < host.volumes_len() {
        let v = host.volume(i);
        if v.stenciled && v.pass == pass {
            chosen.push(v);
        }
        i += 1;
    }
    let reference = 1u32.wrapping_shl(bits.wrapping_sub(1) as u32) as i32;
    for v in &chosen {
        host.stencil_clear();
        host.gl(Gl::StencilMask(0xff));
        host.gl(Gl::Enable(cap::STENCIL_TEST));
        host.gl(Gl::DepthMask(0));
        host.gl(Gl::ColorMask([0; 4]));
        host.gl(Gl::StencilFunc(ALWAYS, 0xf, 0xf));
        host.gl(Gl::StencilOp(KEEP, INCR, KEEP));
        host.gl(Gl::FrontFace(CW));
        host.fill(v.volume);
        host.gl(Gl::StencilOp(KEEP, DECR, KEEP));
        host.gl(Gl::FrontFace(CCW));
        host.fill(v.volume);
        host.gl(Gl::FrontFace(CCW));
        host.gl(Gl::ColorMask([1; 4]));
        let corners = quad_corners(normals);
        host.gl(Gl::PushMatrix);
        host.gl(Gl::Translate(camera));
        host.gl(Gl::Enable(cap::BLEND));
        host.gl(Gl::BlendFunc(SRC_ALPHA, ONE_MINUS_SRC_ALPHA));
        host.gl(Gl::StencilFunc(LEQUAL, reference, 0xffff_ffff));
        host.gl(Gl::StencilOp(KEEP, KEEP, KEEP));
        if v.pulse {
            let [r, g, b, a] = v.colour;
            host.gl(Gl::Color([r, g, b, pulse_alpha(*clock, v.rate, a)]));
        } else {
            host.gl(Gl::ColorV(v.colour));
        }
        host.gl(Gl::Begin(PRIMITIVES[QUADS_INDEX]));
        for c in corners {
            host.gl(Gl::Vertex(c));
        }
        host.gl(Gl::End);
        host.gl(Gl::PopMatrix);
        host.gl(Gl::Disable(cap::STENCIL_TEST));
        host.gl(Gl::DepthMask(1));
    }
    host.gl(Gl::Enable(cap::ALPHA_TEST));
    host.gl(Gl::Enable(cap::BLEND));
    host.gl(Gl::Enable(cap::TEXTURE_2D));
    host.gl(Gl::Enable(cap::LIGHTING));
}

/// The room cell grid's cell size.
pub const ROOM_CELL: f32 = 2.6;

/// The cells along one axis: `(hi − lo) / 2.6` (a float), the CRT's ceil of it stored as a float,
/// rounded to an int (fistp: out of range or a NaN gives i32::MIN).
pub fn room_cells(lo: f32, hi: f32) -> i32 {
    let q = ((f64::from(hi) - f64::from(lo)) / f64::from(ROOM_CELL)) as f32;
    let c = f64::from(q).ceil() as f32;
    if c.is_nan() || f64::from(c) >= 2_147_483_648.0 || f64::from(c) < -2_147_483_648.0 { i32::MIN } else { c.round_ties_even() as i32 }
}

pub fn room_cell_grid(min: V3, max: V3) -> Option<Vec<Vec<u32>>> {
    let (x, y) = (room_cells(min[0], max[0]), room_cells(min[1], max[1]));
    if x < 0 || y < 0 {
        return None;
    }
    Some(vec![vec![0; y as usize]; x as usize])
}

/// The box a static part's box starts from: every vertex lowers the min
/// from 1e5 and raises the max from −1e5.
pub const PART_BOX_START: f32 = 100_000.0;
pub const PART_BOX_SNAP: f32 = 0.001;

/// What reads of a static part's mesh.
pub trait PartVertices {
    /// MaxTree::AsModel on the node's +8, its vertex pool, GLRender::LockPool(pool, 0, 0
    /// 8): the pool.
    fn lock(&mut self) -> u32;
    fn count(&self) -> i16;
    fn vertex(&self, i: i32) -> V3;
    /// GLRender::UnlockPool (the model's pool again).
    fn unlock(&mut self);
}

pub fn static_part_box(host: &mut impl PartVertices, position: V3, orientation: [f32; 4], snap: bool) -> (V3, V3) {
    use crate::aur_math::{add, max_corner, min_corner, rotate};
    let mut lo = [PART_BOX_START; 3];
    let mut hi = [-PART_BOX_START; 3];
    host.lock();
    let mut i = 0;
    while i < i32::from(host.count()) {
        let v = rotate(orientation, host.vertex(i), snap);
        let p = crate::scene_record::snap_point(add(position, v), PART_BOX_SNAP);
        lo = min_corner(lo, p);
        hi = max_corner(hi, p);
        i += 1;
    }
    host.unlock();
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every call as a line, and the lists the host answers.
    #[derive(Default)]
    struct Rec {
        log: Vec<String>,
        gobs: Vec<u32>,
        animated: Vec<u32>,
        by_draw: Vec<u32>,
        triggers: Vec<(u32, bool)>,
        window: bool,
    }

    impl FrameHost for Rec {
        fn gl(&mut self, call: Gl) {
            self.log.push(format!("{call:?}"));
        }
        fn pump(&mut self) {
            self.log.push("pump".into());
        }
        fn list_len(&self, list: List) -> i32 {
            match list {
                List::SceneGobs => self.gobs.len() as i32,
                List::Animated => self.animated.len() as i32,
                List::Triggers => self.triggers.len() as i32,
                _ => 0,
            }
        }
        fn list_item(&self, list: List, i: i32) -> u32 {
            match list {
                List::SceneGobs => self.gobs[i as usize],
                List::Animated => self.animated[i as usize],
                List::Triggers => self.triggers[i as usize].0,
                _ => 0,
            }
        }
        fn position(&self, _: u32) -> V3 {
            [0.0; 3]
        }
        fn radius(&self, _: u32) -> f32 {
            1.0
        }
        fn light_record(&self, _: u32) -> u32 {
            0
        }
        fn animated_by_draw(&self, gob: u32) -> bool {
            self.by_draw.contains(&gob)
        }
        fn trigger_stenciled(&self, volume: u32) -> bool {
            self.triggers.iter().any(|&(v, s)| v == volume && s)
        }
        fn lights_prioritize(&mut self, _: V3) {}
        fn lights_enable(&mut self) {
            self.log.push("lights_enable".into());
        }
        fn lights_dynamic_only(&mut self) {}
        fn lights_highest(&mut self, _: u32) {}
        fn lights_highest_fade(&mut self, _: u32, _: u32) {}
        fn lights_for_gob(&mut self, _: V3, _: f32) {}
        fn lights_near(&mut self, _: V3, _: f32) {}
        fn chosen_lights(&mut self, _: u32) -> Vec<u32> {
            Vec::new()
        }
        fn lights_first(&self) -> u32 {
            0
        }
        fn light_frame(&mut self) {}
        fn gob_draw(&mut self, gob: u32) {
            self.log.push(format!("draw {gob}"));
        }
        fn gob_animate(&mut self, gob: u32, _: f32) {
            self.log.push(format!("animate {gob}"));
        }
        fn gob_draw_attached(&mut self, _: u32) {}
        fn part_draw(&mut self, part: u32) {
            self.log.push(format!("part {part}"));
        }
        fn beam_state(&mut self) {}
        fn scene_call(&mut self, slot: u32, args: &[u32]) {
            self.log.push(format!("v{} {args:?}", slot / 4 + 1));
        }
    }

    impl DrawHost for Rec {
        fn dirt_texture(&mut self, _: u32, _: u32) {}
        fn stencil_clear(&mut self) {
            self.log.push("stencil_clear".into());
        }
        fn debug_spheres(&mut self) {}
        fn debug_walkmesh(&mut self) {}
        fn debug_lines(&mut self) {}
        fn noise_texture(&mut self, _: u32) {}
        fn frame_effects(&mut self, mask: u32) {
            self.log.push(format!("effects {mask:#x}"));
        }
        fn post_flare(&mut self, _: u32) {}
    }

    impl FrameCallHost for Rec {
        fn ati_validate(&mut self) {}
        fn time(&mut self) -> u32 {
            0
        }
        fn warm_up(&mut self) {
            self.log.push("warm_up".into());
        }
        fn window_shown(&mut self) -> bool {
            self.window
        }
        fn focus_to(&mut self, _: V3) {}
        fn textures_make_current(&mut self) {}
        fn textures_refresh(&mut self) {}
        fn draw_lists(&mut self) {
            self.log.push("draw_lists".into());
        }
        fn wind_step(&mut self, _: f32) {}
    }

    fn passes(log: &[String]) -> Vec<&str> {
        log.iter().filter(|l| l.starts_with('v') || l.starts_with("stencil") || l.starts_with("effects")).map(String::as_str).collect()
    }

    #[test]
    fn the_beam_state_runs_over_the_frame_gl() {
        let mut host = Rec::default();
        let mut g = crate::beam_state::BeamGlobals::image();
        beam_state_calls(&mut host, &mut g);
        assert_eq!(host.log, ["BlendFunc(770, 1)", "ColorMask([1, 1, 1, 1])", "Disable(2896)", "ColorV([1.0, 1.0, 1.0, 0.2])", "StencilMask(0)"]);
    }

    #[test]
    fn the_draw_runs_its_passes_in_order() {
        let mut host = Rec::default();
        let scene = SceneFrame { current_room: 7, ..Default::default() };
        let all = DrawGates { rooms: true, volumes: true, shadows: true, gobs: true, stenciled: 2, ..Default::default() };
        draw(&mut host, &scene, &all, &mut DrawGlobals::default());
        let expected = [
            "v75 []",
            "v50 []",
            "stencil_clear",
            "v71 []",
            "v72 [0]",
            "stencil_clear",
            "v48 [0, 1, 1, 0]",
            "v49 []",
            "v58 []",
            "stencil_clear",
            "v72 [1]",
            "v70 []",
            "v60 []",
            "v52 []",
            "v59 []",
            "effects 0x3f",
            "v51 []",
        ];
        assert_eq!(passes(&host.log), expected);
        // Every switch off and no current room: no rooms, volumes, shadows, Gob lists or
        // frame-buffer effects; the particles still before the sabers.
        let mut host = Rec::default();
        draw(&mut host, &SceneFrame::default(), &DrawGates::default(), &mut DrawGlobals::default());
        assert_eq!(passes(&host.log), ["v75 []", "stencil_clear", "v70 []", "v60 []", "v52 []", "v59 []", "v51 []"]);
    }

    /// virtual method: the warm-up only before the first frame; with clear or the window
    /// test failing nothing is drawn (and a replay frame still counts); a scene with neither a BSP
    /// nor rooms draws through virtual method, any other through virtual method and then
    /// virtual method; a replay frame counts after the draw instead of before it.
    #[test]
    fn the_frame_gates_and_counts() {
        let mut host = Rec { window: true, ..Default::default() };
        let mut scene = SceneFrame { rooms: 3, ..Default::default() };
        let mut g = FrameGlobals { window_test: true, ..Default::default() };
        assert!(frame(&mut host, 1, &mut scene, &mut g));
        assert_eq!(passes(&host.log), ["v47 []", "v43 []"]);
        assert!(host.log.iter().any(|l| l == "warm_up"));
        assert_eq!(scene.frames, 1);
        host.log.clear();
        assert!(frame(&mut host, 1, &mut scene, &mut g));
        assert!(!host.log.iter().any(|l| l == "warm_up"));
        assert_eq!(scene.frames, 2);
        // No rooms and no BSP: virtual method.
        let mut host = Rec { window: true, ..Default::default() };
        let mut roomless = SceneFrame { frames: 5, ..Default::default() };
        assert!(frame(&mut host, 1, &mut roomless, &mut g));
        assert_eq!(passes(&host.log), ["v74 []"]);
        // The window test off or failing: no draw lists, no passes.
        for (test, shown) in [(false, true), (true, false)] {
            let mut host = Rec { window: shown, ..Default::default() };
            let mut g = FrameGlobals { window_test: test, ..Default::default() };
            assert!(!frame(&mut host, 1, &mut scene, &mut g));
            assert!(!host.log.iter().any(|l| l == "draw_lists") && passes(&host.log).is_empty());
        }
        // A replay frame counts once, after the draw (and once when it isn't drawn).
        let mut host = Rec { window: true, ..Default::default() };
        let mut g = FrameGlobals { window_test: true, replay: true, ..Default::default() };
        let mut s = SceneFrame { rooms: 1, frames: 9, ..Default::default() };
        assert!(frame(&mut host, 1, &mut s, &mut g));
        assert_eq!(s.frames, 10);
        let mut host = Rec { window: false, ..Default::default() };
        assert!(!frame(&mut host, 1, &mut s, &mut g));
        assert_eq!(s.frames, 11);
    }

    /// virtual method: every Gob's Animate from the last to the first; in a replay frame the list
    /// first (also last to first), then only the Gobs whose byte is clear.
    #[test]
    fn every_gob_animates_last_to_first() {
        let mut host = Rec { gobs: vec![1, 2, 3], animated: vec![10, 11], by_draw: vec![2], ..Default::default() };
        animate(&mut host, false, 0.1);
        assert_eq!(host.log, ["animate 3", "animate 2", "animate 1"]);
        host.log.clear();
        animate(&mut host, true, 0.1);
        assert_eq!(host.log, ["animate 11", "animate 10", "animate 3", "animate 1"]);
    }

    /// virtual method: nothing with clear; else blending, texturing and lighting off
    /// the volumes whose is clear drawn through dispatch table in list order, the three on.
    #[test]
    fn the_plain_trigger_pass_skips_the_stenciled_volumes() {
        let mut host = Rec { triggers: vec![(5, false), (6, true), (7, false)], ..Default::default() };
        draw_triggers_plain(&mut host, false);
        assert!(host.log.is_empty());
        draw_triggers_plain(&mut host, true);
        let parts: Vec<&str> = host.log.iter().filter(|l| l.starts_with("part")).map(String::as_str).collect();
        assert_eq!(parts, ["part 5", "part 7"]);
        assert_eq!(host.log.first().map(String::as_str), Some("Disable(3042)"));
        assert_eq!(host.log.last().map(String::as_str), Some("Enable(2896)"));
    }

    struct Volumes {
        log: Vec<String>,
        bits: i32,
        volumes: Vec<Volume>,
    }

    impl VolumeHost for Volumes {
        fn gl(&mut self, call: Gl) {
            self.log.push(format!("{call:?}"));
        }
        fn stencil_bits(&mut self) -> i32 {
            self.bits
        }
        fn stencil_clear(&mut self) {
            self.log.push("stencil_clear".into());
        }
        fn volumes_len(&self) -> i32 {
            self.volumes.len() as i32
        }
        fn volume(&self, i: i32) -> Volume {
            self.volumes[i as usize]
        }
        fn fill(&mut self, volume: u32) {
            self.log.push(format!("fill {volume}"));
        }
    }

    #[test]
    fn the_stencil_passes_fill_each_volume_then_colour_the_quad() {
        let v = |volume, stenciled, pass, pulse| Volume { volume, stenciled, pass, colour: [1.0, 1.0, 0.0, 0.35], pulse, rate: 1.0 };
        let mut normals = [[0.0; 3]; 6];
        normals[2] = [0.0, 0.0, 1.0];
        normals[5] = [0.0, 1.0, 0.0];
        normals[3] = [1.0, 0.0, 0.0];
        normals[4] = [0.0, 0.0, -1.0];
        let mut host = Volumes { log: Vec::new(), bits: 0, volumes: vec![v(1, true, 0, false)] };
        let mut clock = 2.0;
        draw_triggers_stenciled(&mut host, 0, true, &mut clock, 0.5, &normals, [0.0; 3]);
        assert!(host.log.is_empty());
        assert_eq!(clock, 2.0);
        host.bits = 8;
        draw_triggers_stenciled(&mut host, 0, false, &mut clock, 0.5, &normals, [0.0; 3]);
        assert!(host.log.is_empty());
        assert_eq!(clock, (2.0 + f64::from(std::f32::consts::PI)) as f32);
        host.volumes = vec![v(1, true, 1, false), v(2, false, 0, false), v(3, true, 0, true)];
        let mut clock = 0.0;
        draw_triggers_stenciled(&mut host, 0, true, &mut clock, 0.0, &normals, [4.0, 5.0, 6.0]);
        let fills: Vec<&str> = host.log.iter().filter(|l| l.starts_with("fill")).map(String::as_str).collect();
        assert_eq!(fills, ["fill 3", "fill 3"]);
        let at = |s: &str| host.log.iter().position(|l| l == s).unwrap_or_else(|| panic!("no {s} in {:?}", host.log));
        assert!(at("StencilFunc(519, 15, 15)") < at("StencilOp(7680, 7682, 7680)"));
        assert!(at("FrontFace(2304)") < at("StencilOp(7680, 7683, 7680)"));
        at("StencilFunc(515, 128, 4294967295)");
        at("Translate([4.0, 5.0, 6.0])");
        // The pulsing alpha at clock 0: (sin 0 + 1) × 0.35 × 0.5.
        at(&format!("{:?}", Gl::Color([1.0, 1.0, 0.0, (f64::from(0.35f32) * 0.5) as f32])));
        let corners = quad_corners(&normals);
        assert_eq!(corners[0], [1.0, 0.0, 0.0]);
        // n3 × n5 = (+x) × (+y) = +z; n4 × n3 = (−z) × (+x) = −y; n2 × n4 = (+z) × (−z) = 0, which
        // normalize answers as (1, 0, 0).
        assert_eq!(corners[1], [0.0, 0.0, 1.0]);
        assert_eq!(corners[2], [0.0, -1.0, 0.0]);
        assert_eq!(corners[3], [1.0, 0.0, 0.0]);
        assert_eq!(pulse_alpha(std::f32::consts::FRAC_PI_2, 1.0, 0.25), 0.25);
    }

    /// : the cells along an axis are ceil((max − min) / 2.6); a
    /// negative count on either axis leaves the grid empty, a zero one makes no cells.
    #[test]
    fn the_grass_grid_has_a_cell_per_started_two_point_six_metres() {
        assert_eq!(ROOM_CELL.to_bits(), 0x4026_6666);
        assert_eq!(room_cells(0.0, 2.6), 1);
        assert_eq!(room_cells(0.0, 2.7), 2);
        assert_eq!(room_cells(0.0, 0.0), 0);
        assert_eq!(room_cells(0.0, -2.7), -1);
        assert_eq!(room_cells(0.0, f32::NAN), i32::MIN);
        let grid = room_cell_grid([0.0, 0.0, 0.0], [5.2, 2.7, 1.0]).expect("a grid");
        assert_eq!((grid.len(), grid[0].len()), (2, 2));
        assert_eq!(room_cell_grid([0.0; 3], [0.0, 5.0, 1.0]), Some(Vec::new()));
        assert_eq!(room_cell_grid([0.0; 3], [5.0, -3.0, 1.0]), None);
    }

    struct Mesh(Vec<V3>, Vec<&'static str>);

    impl PartVertices for Mesh {
        fn lock(&mut self) -> u32 {
            self.1.push("lock");
            1
        }
        fn count(&self) -> i16 {
            self.0.len() as i16
        }
        fn vertex(&self, i: i32) -> V3 {
            self.0[i as usize]
        }
        fn unlock(&mut self) {
            self.1.push("unlock");
        }
    }

    #[test]
    fn a_static_parts_box_is_its_snapped_vertices() {
        assert_eq!(PART_BOX_SNAP.to_bits(), 0x3a83_126f);
        let mut empty = Mesh(Vec::new(), Vec::new());
        assert_eq!(static_part_box(&mut empty, [1.0; 3], [1.0, 0.0, 0.0, 0.0], true), ([1e5; 3], [-1e5; 3]));
        assert_eq!(empty.1, ["lock", "unlock"]);
        let mut mesh = Mesh(vec![[1.0, 0.0, 0.0], [0.0, 2.0, -1.0]], Vec::new());
        // A half turn about z (w first): (x, y, z) -> (−x, −y, z).
        let (lo, hi) = static_part_box(&mut mesh, [10.0, 20.0, 30.0], [0.0, 0.0, 0.0, 1.0], true);
        let s = |p: V3| crate::scene_record::snap_point(p, PART_BOX_SNAP);
        let (a, b) = (s([9.0, 20.0, 30.0]), s([10.0, 18.0, 29.0]));
        assert_eq!(lo, [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])]);
        assert_eq!(hi, [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]);
    }
}
