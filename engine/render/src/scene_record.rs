//! The Aurora scene's record as the engine builds it, and the small scene helpers around it, standalone
//! step for step:
//!
//! - Scene::virtual method, SetFogColour: the colour and its grey copy
//! -, the 0x98-byte holder Scene::virtual method (the NWN tile placer) fills, byte for
//! byte
//! -, a room's constructor
//!
//! redemption builds no record of its own ( section 14, "Scene::Scene against
//! Scene::build"): the area's.are fog replaces the constructor's defaults, as CSWCArea::LoadArea
//! does in the engine; effects.rs loads fx_Clair01 by name and stands in for filmnoisetex and
//! distortiontex; the three dirt textures and Holotex are not loaded.

// The negated compares are the game's: a NaN takes the branch the x87 flags send it down.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::aur_math::{V3, dot};

#[inline]
fn w(x: f32) -> f64 {
    f64::from(x)
}

#[inline]
fn r(x: f64) -> f32 {
    x as f32
}

/// The scene object's size.
pub const SCENE_SIZE: u32 = 0x318;
/// The vtables Scene::Scene sets: CAurScene's, then Scene's.
pub const CAURSCENE_VTABLE: u32 = 0x0098_bc7c;
pub const SCENE_VTABLE: u32 = 0x0098_bb44;
/// The focus Gob inside the scene; its model is
pub const FOCUS_GOB: u32 = 0x118;
pub const FOCUS_GOB_NAME: &str = "c_FocusGob";
/// The model the focus Gob gets: "c_FocusGobDummyModel%d" of, which goes up by one.
pub const FOCUS_MODEL_FORMAT: &str = "c_FocusGobDummyModel";
/// The effect textures the scene loads and where it keeps them, in the
/// constructor's order.
pub const EFFECT_TEXTURES: [(&str, u32); 7] = [
    ("dirtytex", 0xf8),
    ("dirtytex2", 0xfc),
    ("dirtytex3", 0x100),
    ("filmnoisetex", 0xf0),
    ("distortiontex", 0xf4),
    ("fx_Clair01", 0x104),
    ("Holotex", 0x108),
];
const GREY: [f64; 3] = [0.300_000_011_920_928_96, 0.589_999_973_773_956_3, 0.109_999_999_403_953_55];
const GREY_F: [f32; 3] = [0.3, 0.59, 0.11];
pub const FOG_START: f32 = 5.0;
pub const FOG_END: f32 = 40.0;
pub const FOG_DENSITY: f32 = 0.1;

pub type Store = (u32, Vec<u8>);

fn dword(at: u32, v: u32) -> Store {
    (at, v.to_le_bytes().to_vec())
}

fn float(at: u32, v: f32) -> Store {
    (at, v.to_le_bytes().to_vec())
}

fn byte(at: u32, v: u8) -> Store {
    (at, vec![v])
}

fn floats(at: u32, v: V3) -> Vec<Store> {
    vec![float(at, v[0]), float(at + 4, v[1]), float(at + 8, v[2])]
}

/// Applies stores to a copy of a block's bytes.
pub fn apply(block: &mut [u8], stores: &[Store]) {
    for (at, bytes) in stores {
        let at = *at as usize;
        block[at..at + bytes.len()].copy_from_slice(bytes);
    }
}

/// What Scene::Scene calls, in its order. Addresses are the game's; `this`-relative objects are
/// passed as their address (the scene's plus the offset).
pub trait SceneCtorHost {
    fn int_list(&mut self, at: u32);
    fn list(&mut self, at: u32);
    fn gob(&mut self, at: u32, name: &str);
    fn find_scene(&mut self, name: &str) -> u32;
    fn find_gob(&mut self, name: &str) -> u32;
    fn copy_name(&mut self, at: u32, name: &str);
    fn model_alloc(&mut self, size: u32) -> u32;
    fn model_construct(&mut self, at: u32, name: &str) -> u32;
    fn model_add_ref(&mut self, model: u32, gob: u32);
    /// allocator and the constructors of the LightManager and
    /// the WindManager.
    fn new_block(&mut self, size: u32) -> u32;
    fn light_manager(&mut self, at: u32) -> u32;
    fn wind_manager(&mut self, at: u32) -> u32;
    fn cube_map(&mut self) -> u32;
    fn set_texture(&mut self, at: u32, texture: u32);
    /// on the scene list at (an int list's add): the scene joins it.
    fn add_scene(&mut self, scene: u32);
    fn set_scene(&mut self, gob: u32, scene: u32);
    fn texture(&mut self, name: &str) -> u32;
    fn vertex_programs(&mut self) -> u32;
    fn reset_vertex_programs(&mut self);
}

/// The scene's fields the constructor leaves, for the renderer (the real offsets).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneRecord {
    /// : the scene's name ("%s", or "%s%d" with the first free number).
    pub name: Option<String>,
    /// : the fog colour (1, 1, 1).
    pub fog_colour: V3,
    /// : the grey copy virtual method uses while a video effect runs (brightness × 0.3, 0.59
    /// 0.11 here; SetFogColour makes it the colour's luminance in all three).
    pub fog_grey: V3,
    pub fog_start: f32,
    pub fog_end: f32,
    pub fog_density: f32,
    pub light_manager: u32,
    pub wind_manager: u32,
    /// : the focus Gob's model.
    pub focus_model: u32,
    /// The effect textures, as EFFECT_TEXTURES orders them.
    pub textures: [u32; 7],
}

/// The name the scene takes: `name`, else `name` followed by the first number from 1 that
/// neither a scene nor a Gob has (FindScene is asked first; FindGob only when it answers 0).
fn free_name(host: &mut impl SceneCtorHost, name: &str) -> String {
    let mut candidate = name.to_string();
    let mut k = 0u32;
    loop {
        let taken = host.find_scene(&candidate) != 0 || host.find_gob(&candidate) != 0;
        if !taken {
            return candidate;
        }
        k += 1;
        candidate = format!("{name}{k}");
    }
}

pub fn construct(host: &mut impl SceneCtorHost, this: u32, name: Option<&str>, brightness: f32, counter: &mut u32) -> (SceneRecord, Vec<Store>) {
    let mut s = Vec::new();
    host.int_list(this + 4);
    s.push(dword(0, CAURSCENE_VTABLE));
    s.push(dword(0, SCENE_VTABLE));
    host.list(this + 0x54);
    s.extend(floats(0x74, [0.0; 3]));
    s.extend(floats(0x80, [0.0; 3]));
    s.extend(floats(0x94, [0.0; 3]));
    host.int_list(this + 0xa0);
    s.push(dword(0xb0, 0));
    s.extend(floats(0xb4, [0.0; 3]));
    host.int_list(this + 0xc8);
    host.list(this + 0xd4);
    host.list(this + 0x10c);
    host.gob(this + FOCUS_GOB, FOCUS_GOB_NAME);
    s.push(byte(0x10, 0));
    let taken = name.map(|n| free_name(host, n));
    if let Some(t) = &taken {
        host.copy_name(this + 0x10, t);
    }
    let model_name = format!("{FOCUS_MODEL_FORMAT}{}", *counter as i32);
    *counter = counter.wrapping_add(1);
    let at = host.model_alloc(0xc4);
    let model = if at == 0 { 0 } else { host.model_construct(at, &model_name) };
    s.push(dword(0x19c, model));
    host.model_add_ref(model, this + FOCUS_GOB);
    s.extend(floats(0x94, [0.0; 3]));
    s.push(dword(0x60, 0));
    s.push(dword(0x6c, 0));
    s.extend(floats(0x74, [1.0; 3]));
    let grey = GREY.map(|k| r(w(brightness) * k));
    s.extend(floats(0x80, grey));
    s.push(float(0x64, FOG_START));
    s.push(float(0x68, FOG_END));
    s.push(float(0x70, FOG_DENSITY));
    s.push(dword(0x50, 0));
    let at = host.new_block(0xf8);
    let light_manager = if at == 0 { 0 } else { host.light_manager(at) };
    s.push(dword(0x8c, light_manager));
    let at = host.new_block(0x858);
    let wind_manager = if at == 0 { 0 } else { host.wind_manager(at) };
    s.push(dword(0x90, wind_manager));
    let cube = host.cube_map();
    host.set_texture(this + 0xb0, cube);
    s.push((0xe4, 1u16.to_le_bytes().to_vec()));
    s.push(float(0xc0, 0.0));
    host.add_scene(this);
    s.push(dword(0xac, 0));
    s.push(byte(0xe6, 1));
    s.push(byte(0xe7, 0));
    s.push(dword(0xe8, 0));
    s.push(float(0xec, 1.0));
    s.push(dword(0xcc, 0));
    host.set_scene(this + FOCUS_GOB, this);
    s.push(dword(0xe0, 0));
    let mut textures = [0u32; 7];
    for (k, (texture, at)) in EFFECT_TEXTURES.iter().enumerate() {
        textures[k] = host.texture(texture);
        s.push(dword(*at, textures[k]));
    }
    if host.vertex_programs() != 0 {
        host.reset_vertex_programs();
    }
    let record = SceneRecord {
        name: taken,
        fog_colour: [1.0; 3],
        fog_grey: grey,
        fog_start: FOG_START,
        fog_end: FOG_END,
        fog_density: FOG_DENSITY,
        light_manager,
        wind_manager,
        focus_model: model,
        textures,
    };
    (record, s)
}

pub fn set_fog_colour(colour: V3, brightness: f32) -> (V3, Vec<Store>) {
    let grey = r(w(dot(colour, GREY_F)) * w(brightness));
    let mut s = floats(0x74, colour);
    s.push(float(0x88, grey));
    s.push(float(0x84, grey));
    s.push(float(0x80, grey));
    ([grey; 3], s)
}

pub fn tile_holder() -> Vec<Store> {
    let list = |at: u32| vec![dword(at + 4, 0), dword(at + 8, 0), dword(at, 0)];
    let mut s = list(0x18);
    s.extend(floats(0x28, [0.0; 3]));
    s.extend(floats(0x38, [0.0; 3]));
    s.extend(floats(0x44, [0.0; 3]));
    for at in [0x5c, 0x68, 0x74, 0x80] {
        s.extend(list(at));
    }
    for at in [0x24, 0x00, 0x04, 0x08, 0x0c, 0x10, 0x14] {
        s.push(dword(at, 0));
    }
    s.push(dword(0x8c, 4));
    s.push(dword(0x34, 0));
    s.push(float(0x50, 1.0));
    s.push(float(0x54, 1.0));
    s.push(float(0x58, 0.0));
    s.push(byte(0x90, 0));
    s.push(float(0x94, 1.0));
    s.extend(floats(0x38, [1e6; 3]));
    s.extend(floats(0x44, [1e6; 3]));
    s
}

/// What a room's constructor calls.
pub trait RoomCtorHost {
    fn base(&mut self, at: u32, v: V3, f: f32);
    fn list(&mut self, at: u32);
    fn int_list(&mut self, at: u32);
    fn copy_name(&mut self, at: u32, name: u32);
}

pub fn room(host: &mut impl RoomCtorHost, this: u32, name: u32) -> Vec<Store> {
    host.base(this, [0.0; 3], 0.0);
    host.list(this + 0x5c);
    host.int_list(this + 0x68);
    host.copy_name(this + 0x78, name);
    vec![dword(0x74, 0), byte(0xb8, 0)]
}

/// CAurScene::ComputeStaticLighting: the scene's dispatch table (virtual method
/// which is empty) unless the scene is null. Answers whether it called.
pub fn compute_static_lighting(this: u32, mut call: impl FnMut(u32)) -> bool {
    if this == 0 {
        return false;
    }
    call(this);
    true
}

/// The degrees-to-radians double.
const DEG_TO_RAD: f64 = 0.017_453_292_384_743_69;

/// What calls.
pub trait WindHost {
    /// FindScene.
    fn find_scene(&mut self, name: &str) -> u32;
    /// The scene's (its WindManager).
    fn wind_of(&self, scene: u32) -> u32;
    fn set_direction(&mut self, wind: u32, a: f32, b: f32);
}

pub fn set_wind_direction(host: &mut impl WindHost, a: f32, b: f32) -> bool {
    let mut scene = host.find_scene("mainscene");
    if scene == 0 {
        scene = host.find_scene("scene");
    }
    if scene == 0 {
        return false;
    }
    let wind = host.wind_of(scene);
    host.set_direction(wind, r(w(a) * DEG_TO_RAD), r(w(b) * DEG_TO_RAD));
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub object: u32,
    /// : waiting for a refresh.
    pub waiting: u8,
    /// : non-zero when it has something to refresh.
    pub held: u32,
}

pub fn refresh_waiting(list: &mut [Waiting], mut call: impl FnMut(u32)) -> Vec<u32> {
    let mut called = Vec::new();
    for item in list.iter_mut() {
        if item.waiting != 0 && item.held != 0 {
            call(item.object);
            item.waiting = 0;
            called.push(item.object);
        }
    }
    called
}

/// which calls per axis: `floor(v / size + 0.5)`
/// (the sum a float, floor a float) times the size, a float.
pub fn snap(v: f32, size: f32) -> f32 {
    let q = r(w(v) / w(size) + 0.5);
    let f = r(w(q).floor());
    r(w(f) * w(size))
}

/// : the point snapped to the grid, each
/// axis by [`snap`]. snaps a room mesh's turned vertices to 0.001 before its box.
pub fn snap_point(p: V3, size: f32) -> V3 {
    p.map(|c| snap(c, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log(Vec<String>, Vec<&'static str>);

    impl SceneCtorHost for Log {
        fn int_list(&mut self, at: u32) {
            self.0.push(format!("int_list {at:#x}"));
        }
        fn list(&mut self, at: u32) {
            self.0.push(format!("list {at:#x}"));
        }
        fn gob(&mut self, at: u32, name: &str) {
            self.0.push(format!("gob {at:#x} {name}"));
        }
        fn find_scene(&mut self, name: &str) -> u32 {
            self.0.push(format!("find_scene {name}"));
            u32::from(self.1.contains(&name))
        }
        fn find_gob(&mut self, name: &str) -> u32 {
            self.0.push(format!("find_gob {name}"));
            0
        }
        fn copy_name(&mut self, _at: u32, name: &str) {
            self.0.push(format!("name {name}"));
        }
        fn model_alloc(&mut self, _: u32) -> u32 {
            0x100
        }
        fn model_construct(&mut self, _: u32, name: &str) -> u32 {
            self.0.push(format!("model {name}"));
            0x100
        }
        fn model_add_ref(&mut self, _: u32, _: u32) {}
        fn new_block(&mut self, size: u32) -> u32 {
            size
        }
        fn light_manager(&mut self, at: u32) -> u32 {
            at
        }
        fn wind_manager(&mut self, at: u32) -> u32 {
            at
        }
        fn cube_map(&mut self) -> u32 {
            7
        }
        fn set_texture(&mut self, _: u32, _: u32) {}
        fn add_scene(&mut self, _: u32) {}
        fn set_scene(&mut self, _: u32, _: u32) {}
        fn texture(&mut self, name: &str) -> u32 {
            self.0.push(format!("texture {name}"));
            1
        }
        fn vertex_programs(&mut self) -> u32 {
            0
        }
        fn reset_vertex_programs(&mut self) {}
    }

    /// Scene::Scene's defaults: white fog from 5 to 40 at 0.1, the grey copy
    /// as the brightness times 0.3, 0.59 and 0.11, the first free name, the focus model numbered
    /// by the counter, the seven effect textures in the constructor's order.
    #[test]
    fn the_scene_constructors_defaults() {
        let mut host = Log(Vec::new(), vec!["scene", "scene1"]);
        let mut counter = 6;
        let (record, stores) = construct(&mut host, 0x1000, Some("scene"), 0.65, &mut counter);
        assert_eq!(record.name.as_deref(), Some("scene2"));
        assert_eq!((record.fog_colour, record.fog_start, record.fog_end, record.fog_density), ([1.0; 3], 5.0, 40.0, 0.1));
        assert_eq!(record.fog_grey, [(0.65f32 as f64 * GREY[0]) as f32, (0.65f32 as f64 * GREY[1]) as f32, (0.65f32 as f64 * GREY[2]) as f32]);
        assert_eq!(counter, 7);
        assert!(host.0.contains(&"model c_FocusGobDummyModel6".to_string()));
        let textures: Vec<&String> = host.0.iter().filter(|l| l.starts_with("texture")).collect();
        assert_eq!(textures, ["texture dirtytex", "texture dirtytex2", "texture dirtytex3", "texture filmnoisetex", "texture distortiontex", "texture fx_Clair01", "texture Holotex"]);
        // FindGob is asked only when FindScene answers 0.
        let finds: Vec<&String> = host.0.iter().filter(|l| l.starts_with("find")).collect();
        assert_eq!(finds, ["find_scene scene", "find_scene scene1", "find_scene scene2", "find_gob scene2"]);
        let mut block = vec![0xaau8; SCENE_SIZE as usize];
        apply(&mut block, &stores);
        assert_eq!(&block[0xe4..0xe8], &[1, 0, 1, 0]);
        assert_eq!(&block[0xec..0xf0], &1.0f32.to_le_bytes());
        assert_eq!(&block[0..4], &SCENE_VTABLE.to_le_bytes());
    }

    #[test]
    fn set_fog_colour_writes_the_luminance_three_times() {
        let (grey, stores) = set_fog_colour([1.0, 1.0, 1.0], 1.0);
        let l = ((0.3f32 as f64 + 0.59f32 as f64) + 0.11f32 as f64) as f32;
        assert_eq!(grey, [l; 3]);
        assert_eq!(stores.iter().map(|s| s.0).collect::<Vec<_>>(), [0x74, 0x78, 0x7c, 0x88, 0x84, 0x80]);
    }

    #[test]
    fn the_tile_holder() {
        let mut block = vec![0xccu8; 0x98];
        apply(&mut block, &tile_holder());
        let untouched: Vec<usize> = (0..0x98).filter(|&i| block[i] == 0xcc).collect();
        assert_eq!(untouched, [0x91, 0x92, 0x93]);
        assert_eq!(&block[0x38..0x3c], &1e6f32.to_le_bytes());
        assert_eq!(&block[0x8c..0x90], &4u32.to_le_bytes());
    }

    #[test]
    fn the_grid_snap() {
        assert_eq!(snap(1.2344, 0.001), (1234.0f32 as f64 * 0.001f32 as f64) as f32);
        assert_eq!(snap(-0.0004, 0.001), 0.0);
        assert_eq!(snap(2.5, 1.0), 3.0);
        assert_eq!(snap_point([0.4, 0.6, -0.6], 1.0), [0.0, 1.0, -1.0]);
    }

    #[test]
    fn the_waiting_list_refreshes_once() {
        let mut list = [Waiting { object: 1, waiting: 1, held: 5 }, Waiting { object: 2, waiting: 1, held: 0 }, Waiting { object: 3, waiting: 0, held: 5 }];
        assert_eq!(refresh_waiting(&mut list, |_| {}), [1]);
        assert_eq!(list[0].waiting, 0);
        assert_eq!(refresh_waiting(&mut list, |_| {}), Vec::<u32>::new());
    }
}
