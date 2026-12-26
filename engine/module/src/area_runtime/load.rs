use super::update::Fields;
use super::{Unknown, at};

pub const GRID_DIVISOR: f64 = 8.0;
pub const ROOM_TOLERANCE: f32 = 0.01;
pub const MAX_CAMERAS: i32 = 0x47;
pub const DEFAULT_FIELD_OF_VIEW: f32 = 55.0;

/// What asks of the area and the server.
pub trait Load: Fields {
    /// CRes::Demand on the ARE.
    fn demand_are(&mut self) -> bool;
    /// GetTopLevelStruct and CSWSArea::LoadAreaHeader(&top).
    fn load_area_header(&mut self);
    /// (`load_layout` over the host's `Layout`).
    fn load_layout(&mut self);
    fn layout_room_name(&self, i: i32) -> Vec<u8>;
    /// CExoString::CompareNoCase: nonzero when they are equal.
    fn are_room_named(&self, j: i32, name: &[u8]) -> bool;
    /// [i] = j (written through the block's pointer, whatever i).
    fn set_room_index(&mut self, i: i32, j: u8);
    /// LoadGIT(from_save) (`load_git` over the host's `Git`).
    fn load_git(&mut self, from_save: u32);
    /// LoadPathPoints(&top) (pathpoints.rs).
    fn load_path_points(&mut self);
    /// CRes::Release on the ARE.
    fn release_are(&mut self);
    fn add_to_tag_table(&mut self);
}

/// `_ftol`: toward zero as a 64-bit integer, the indefinite integer (0) for a NaN
/// or a value out of range; keeps its low byte.
fn ftol_low_byte(x: f32) -> u8 {
    if x.is_nan() || x.abs() >= 9.223_372e18 { 0 } else { (x.trunc() as i64) as u8 }
}

pub fn grid_size(w: u32, h: u32) -> u8 {
    let cells = (h as i32).wrapping_mul(w as i32);
    let eighth = (cells as f64 / GRID_DIVISOR) as f32;
    let up = (eighth as f64).ceil() as f32;
    ftol_low_byte(up)
}

/// : the area loaded.
pub fn load_area<H: Load + ?Sized>(h: &mut H, from_save: u32) -> u32 {
    if !h.demand_are() {
        return 0;
    }
    h.load_area_header();
    h.load_layout();
    let rooms = h.field(at::LAYOUT_ROOMS) as i32;
    let are_rooms = h.field(at::ROOM_COUNT) as i32;
    let index_limit = are_rooms.max(0);
    for i in 0..rooms.max(0) {
        let name = h.layout_room_name(i);
        if let Some(j) = (0..are_rooms.max(0)).find(|&j| h.are_room_named(j, &name)) {
            if i < index_limit && j <= u8::MAX as i32 {
                h.set_room_index(i, j as u8);
            }
        }
    }
    h.load_git(from_save);
    h.load_path_points();
    h.release_are();
    h.add_to_tag_table();
    let size = grid_size(h.field(at::GRID_W), h.field(at::GRID_H));
    h.set_byte(at::GRID_SIZE, size);
    1
}

/// What and ask of the layout and the rooms (CLYT and CSWSRoom are
/// the host's).
pub trait Layout: Fields {
    fn default_grid(&self) -> (u32, u32);
    /// operator new(0x60) and CLYT::CLYT (false: the allocation failed).
    fn new_layout(&mut self) -> bool;
    /// CLYT::LoadLayout.
    fn load(&mut self) -> bool;
    /// GetProperty0x24: the layout's room count.
    fn room_count(&self) -> u32;
    /// `new[]` of `count` CSWSRoom (0x4c bytes each, the count first): the array's address
    /// (0 when the allocation failed).
    fn new_rooms(&mut self, count: u32) -> u32;
    /// CSWRoom::SetRoomInfo(GetRoomName(i), GetRoomPosition(i)) on room i.
    fn set_room_info(&mut self, i: i32);
    fn prepare_room(&mut self, i: i32);
    /// on room i.
    fn rooms_adjacent(&mut self, i: i32, j: i32);
    /// on room i.
    fn link_rooms(&mut self, i: i32, j: i32);
    /// on room i.
    fn finish_room(&mut self, i: i32);
    /// CLYT::UnloadLayout, then the layout's deleting destructor (when it was made).
    fn unload(&mut self, made: bool);
}

/// : the rooms (0 for none).
pub fn make_rooms<H: Layout + ?Sized>(h: &mut H) -> u32 {
    let count = h.room_count();
    if count == 0 {
        return 0;
    }
    let rooms = h.new_rooms(count);
    let n = count as i32;
    for i in 0..n.max(0) {
        h.set_room_info(i);
        h.prepare_room(i);
    }
    for i in 0..n.max(0) {
        for j in i + 1..n {
            h.rooms_adjacent(i, j);
        }
    }
    for i in 0..n.max(0) {
        for j in i + 1..n {
            h.link_rooms(i, j);
        }
    }
    for i in 0..n.max(0) {
        h.finish_room(i);
    }
    rooms
}

/// : LoadLayout's answer.
pub fn load_layout<H: Layout + ?Sized>(h: &mut H) -> bool {
    let (w, hh) = h.default_grid();
    h.set_field(at::GRID_W, w);
    h.set_field(at::GRID_H, hh);
    let made = h.new_layout();
    let loaded = h.load();
    if loaded {
        let count = h.room_count();
        h.set_field(at::LAYOUT_ROOMS, count);
        let rooms = make_rooms(h);
        h.set_field(at::ROOMS, rooms);
    }
    h.unload(made);
    loaded
}

/// The ten list loaders LoadGIT calls, in its order (lists.rs and triggers.rs hold them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListLoader {
    Creatures,
    Items,
    Doors,
    Triggers,
    Encounters,
    Waypoints,
    Sounds,
    Placeables,
    Stores,
    AreaEffects,
}

pub const LIST_LOADERS: [ListLoader; 10] = [
    ListLoader::Creatures,
    ListLoader::Items,
    ListLoader::Doors,
    ListLoader::Triggers,
    ListLoader::Encounters,
    ListLoader::Waypoints,
    ListLoader::Sounds,
    ListLoader::Placeables,
    ListLoader::Stores,
    ListLoader::AreaEffects,
];

/// What LoadGIT asks of the GIT and the area.
pub trait Git: Fields {
    /// CExoResMan::Exists.
    fn exists(&mut self) -> bool;
    fn open(&mut self) -> bool;
    /// The GFF's deleting destructor.
    fn close(&mut self);
    /// CRes::Release on the ARE's CRes.
    fn release_are(&mut self);
    fn load_variables(&mut self);
    /// ReadFieldBYTE(top, label, 0).
    fn top_byte(&mut self, label: &str) -> u8;
    /// A list loader (gff, top, from_save, use_templates).
    fn load_list(&mut self, list: ListLoader, from_save: u32, use_templates: u32);
    /// LoadProperties, LoadMaps and LoadPlaceableCameras (gff, top).
    fn load_properties(&mut self);
    fn load_maps(&mut self);
    fn load_placeable_cameras(&mut self);
}

/// CSWSArea::LoadGIT(from_save).
pub fn load_git<H: Git + ?Sized>(h: &mut H, from_save: u32) -> u32 {
    if !h.exists() {
        return 0;
    }
    if !h.open() {
        h.close();
        return 0;
    }
    if from_save != 0 {
        h.load_variables();
        let weather = h.top_byte("CurrentWeather");
        h.set_byte(at::WEATHER, weather);
        let started = h.top_byte("WeatherStarted") as u32;
        h.set_field(at::WEATHER_STARTED, started);
        if h.field(at::FLAGS) & 1 != 0 {
            h.set_byte(at::WEATHER, 0xff);
            h.set_field(at::WEATHER_STARTED, 0);
        }
    }
    let use_templates = h.top_byte("UseTemplates") as u32;
    for list in LIST_LOADERS {
        h.load_list(list, from_save, use_templates);
    }
    h.load_properties();
    h.load_maps();
    h.load_placeable_cameras();
    h.close();
    1
}

/// What LoadProperties asks of the GIT's AreaProperties struct and the area.
pub trait Properties: Fields {
    /// GetStructFromStruct(top, "AreaProperties").
    fn properties_struct(&mut self) -> bool;
    /// ReadFieldBYTE / ReadFieldDWORD(the AreaProperties struct, label, default).
    fn byte_field(&mut self, label: &str, default: u8) -> u8;
    fn dword_field(&mut self, label: &str, default: u32) -> u32;
    /// ReadFieldBYTE on the ARE's CResGFF with the GIT's top struct handle
    /// "RestrictMode".
    fn restrict_mode_from_are(&mut self, default: u8) -> u8;
    /// (update.rs `set_restrict_mode` over the host's `Party`).
    fn set_restrict_mode(&mut self, mode: u32);
    fn load_ambient_properties(&mut self) -> u32;
}

/// LoadProperties(gff, top).
pub fn load_properties<H: Properties + ?Sized>(h: &mut H) -> u32 {
    if !h.properties_struct() {
        return 0;
    }
    let held = h.field(at::UNESCAPABLE) as u8;
    let v = h.byte_field("Unescapable", held) as u32;
    h.set_field(at::UNESCAPABLE, v);
    let held = h.field(at::RESTRICT_MODE) as u8;
    let mode = h.restrict_mode_from_are(held) as u32;
    h.set_restrict_mode(mode);
    let max = h.field(at::STEALTH_XP_MAX);
    let v = h.dword_field("StealthXPMax", max);
    super::update::set_stealth_xp_max(h, v);
    let max = h.field(at::STEALTH_XP_MAX);
    let v = h.dword_field("StealthXPCurrent", max);
    super::update::set_stealth_xp_current(h, v);
    let held = h.field(at::STEALTH_XP_LOSS);
    let v = h.dword_field("StealthXPLoss", held);
    h.set_field(at::STEALTH_XP_LOSS, v);
    let held = h.field(at::STEALTH_XP_ENABLED) as u8;
    let v = h.byte_field("StealthXPEnabled", held) as u32;
    h.set_field(at::STEALTH_XP_ENABLED, v);
    let held = h.field(at::TRANS_PENDING) as u8;
    let v = h.byte_field("TransPending", held) as u32;
    h.set_field(at::TRANS_PENDING, v);
    let held = h.byte(at::TRANS_NEXT_ID);
    let v = h.byte_field("TransPendNextID", held);
    h.set_byte(at::TRANS_NEXT_ID, v);
    let held = h.byte(at::TRANS_CURRENT_ID);
    let v = h.byte_field("TransPendCurrID", held);
    h.set_byte(at::TRANS_CURRENT_ID, v);
    let held = h.field(at::SUN_FOG_COLOR);
    let v = h.dword_field("SunFogColor", held);
    h.set_field(at::SUN_FOG_COLOR, v);
    h.load_ambient_properties()
}

/// What LoadMaps asks of the GIT's AreaMap struct and the module's map.
pub trait Maps {
    /// GetStructFromStruct(top, "AreaMap").
    fn map_struct(&mut self) -> bool;
    /// ReadFieldINT(struct, label, 0) / ReadFieldDWORD(struct, label, 0).
    fn int_field(&mut self, label: &str) -> u32;
    fn dword_field(&mut self, label: &str) -> u32;
    /// operator new(bytes) for the data.
    fn alloc(&mut self, bytes: u32);
    /// ReadFieldVOID(struct, data, size, "AreaMapData"): whether it was there.
    fn read_data(&mut self, size: u32) -> bool;
    /// The module's area map is there.
    fn module_has_map(&mut self) -> bool;
    /// CSWSAreaMap::LoadSavedAreaMapData(data, dwords, x, y) on it.
    fn load_saved_area_map_data(&mut self, dwords: u32, x: u32, y: u32);
    /// The data freed (when it was allocated).
    fn free(&mut self);
}

/// LoadMaps(gff, top).
pub fn load_maps<H: Maps + ?Sized>(h: &mut H) -> u32 {
    let mut allocated = false;
    let mut answer = 1;
    if !h.map_struct() {
        answer = 0;
    } else {
        let x = h.int_field("AreaMapResX");
        let y = h.int_field("AreaMapResY");
        let size = h.dword_field("AreaMapDataSize");
        // `-(hi != 0) | lo` of size * 4: an overflowing size asks for 0xffffffff bytes.
        let bytes = (size as u64 * 4).try_into().unwrap_or(u32::MAX);
        h.alloc(bytes);
        allocated = true;
        if !h.read_data(size) {
            answer = 0;
        } else if h.module_has_map() {
            h.load_saved_area_map_data(size >> 2, x, y);
        }
    }
    if allocated {
        h.free();
    }
    answer
}

/// A camera as LoadPlaceableCameras reads it (float bits as the GFF holds them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Camera {
    pub id: u32,
    pub position: [u32; 3],
    pub orientation: [u32; 4],
    pub pitch: u32,
    pub height: u32,
    pub field_of_view: u32,
    pub mic_range: u32,
}

/// The quaternion default LoadPlaceableCameras hands ReadFieldQuaternion ( on:
/// 1.0, then three zeros).
pub const CAMERA_ORIENTATION_DEFAULT: [u32; 4] = [0x3f80_0000, 0, 0, 0];

/// What LoadPlaceableCameras asks of the GIT's CameraList and the in-game GUI.
pub trait Cameras {
    type Element: Copy;
    /// GetList(top, "CameraList") and GetListCount.
    fn camera_count(&mut self) -> i32;
    /// GetListElement(i): None where it fails.
    fn camera_element(&mut self, i: i32) -> Option<Self::Element>;
    /// The element's CameraID ... MicRange with LoadPlaceableCameras' defaults.
    fn read_camera(&mut self, e: Self::Element) -> Camera;
    /// CGuiInGame::InitializePlaceableCameras(count).
    fn initialize(&mut self, count: i32);
    /// on the in-game GUI.
    fn set_camera(&mut self, i: i32, camera: Camera);
}

/// CSWSArea::LoadPlaceableCameras(gff, top).
pub fn load_placeable_cameras<H: Cameras + ?Sized>(h: &mut H) -> Result<(), Unknown> {
    let count = h.camera_count();
    if count >= MAX_CAMERAS {
        return Ok(());
    }
    h.initialize(count);
    let mut element: Option<H::Element> = None;
    for i in 0..count.max(0) {
        if let Some(e) = h.camera_element(i) {
            element = Some(e);
        }
        let e = element.ok_or(Unknown("LoadPlaceableCameras' first element failed: the handle is uninitialized"))?;
        let camera = h.read_camera(e);
        h.set_camera(i, camera);
    }
    Ok(())
}

/// What InitializeRoomAudioParams frees and allocates (the area's room arrays).
pub trait RoomAudio: Fields {
    /// The CExoString array's `vector deleting destructor`(3).
    fn delete_names(&mut self, names: u32);
    fn free(&mut self, block: u32);
    /// `new[]` of `count` CExoStrings (8 bytes each, the count first): the array (0 for none).
    fn new_names(&mut self, count: u32) -> u32;
    fn alloc(&mut self, bytes: u32) -> u32;
}

/// CSWSArea::InitializeRoomAudioParams(count).
pub fn initialize_room_audio_params<H: RoomAudio + ?Sized>(h: &mut H, count: u32) {
    let names = h.field(at::ROOM_NAMES);
    if names != 0 {
        h.delete_names(names);
        h.set_field(at::ROOM_NAMES, 0);
    }
    for slot in [at::ROOM_ENV_AUDIO, at::ROOM_AMBIENT_SCALE, at::ROOM_FORCE, at::ROOM_NO_WEATHER, at::ROOM_INDEX] {
        let block = h.field(slot);
        if block != 0 {
            h.free(block);
            h.set_field(slot, 0);
        }
    }
    if count == 0 {
        return;
    }
    let names = h.new_names(count);
    h.set_field(at::ROOM_NAMES, names);
    let words = (count as u64 * 4).try_into().unwrap_or(u32::MAX);
    for slot in [at::ROOM_ENV_AUDIO, at::ROOM_AMBIENT_SCALE, at::ROOM_FORCE] {
        let block = h.alloc(words);
        h.set_field(slot, block);
    }
    let no_weather = h.alloc(count);
    h.set_field(at::ROOM_NO_WEATHER, no_weather);
    let index_len = count.max(h.field(at::LAYOUT_ROOMS));
    let index_block = h.alloc(index_len);
    h.set_field(at::ROOM_INDEX, index_block);
}

/// CResHelper<T, type>: { dispatch table +0, requested +4, CRes +8, CResRef }.
pub mod res_helper {
    /// The helper's fields.
    pub const REQUESTED: usize = 0x4;
    pub const RES: usize = 0x8;
    pub const RESREF: usize = 0xc;
    /// The two instantiations:. (CSWSArea's own CResHelper dispatch table at
    /// is, written by its constructor and destructor; the template's are these.)
    pub const ARE: (u32, u16) = (0x0099_3968, 2012);
    pub const IFO: (u32, u16) = (0x0099_4ea4, 2014);

    /// The empty resref test the template makes (CResRef::operator==/!= with the C string at
    /// ""): a case-blind compare up to the string's NUL, so a resref is empty when its
    /// first byte is 0.
    pub fn empty(resref: &[u8; 16]) -> bool {
        resref[0] == 0
    }

    /// What the helper asks of the resource manager.
    pub trait ResHelper {
        fn field(&self, at: usize) -> u32;
        fn set_field(&mut self, at: usize, value: u32);
        /// The helper's CResRef.
        fn resref(&self) -> [u8; 16];
        /// CResRef::operator= on (lowercased, as the assignment does).
        fn set_resref(&mut self, resref: [u8; 16]);
        /// CRes::CancelRequest on the CRes.
        fn cancel_request(&mut self, res: u32);
        /// CExoResMan::ReleaseResObject(res): nonzero while others hold it.
        fn release_res_object(&mut self, res: u32) -> u32;
        /// The CRes's deleting destructor.
        fn delete_res(&mut self, res: u32);
        /// CExoResMan::GetResObject(resref, type): 0 for none.
        fn get_res_object(&mut self, resref: &[u8; 16], kind: u16) -> u32;
        /// allocator(0xa0) and the type's CRes (CResGFF with its dispatch table and "ARE " / "IFO "
        /// ), then CExoResMan::SetResObject(resref, type, it): the new CRes (0 when the
        /// allocation failed).
        fn new_res(&mut self, resref: &[u8; 16], kind: u16) -> u32;
        /// CRes::Request on it.
        fn request(&mut self, res: u32);
    }

    /// The constructor: the dispatch table, "" (CResRef, then operator= of the empty resref at
    /// ), +8 0, +4 0.
    pub fn construct<H: ResHelper + ?Sized>(h: &mut H, vtable: u32) {
        h.set_field(0, vtable);
        h.set_resref([0; 16]);
        h.set_field(RES, 0);
        h.set_field(REQUESTED, 0);
    }

    /// The destructor: with a CRes and a resref, a pending request cancelled (+4 0) and the CRes
    /// released, deleted when no one else holds it.
    pub fn destroy<H: ResHelper + ?Sized>(h: &mut H, vtable: u32) {
        h.set_field(0, vtable);
        let res = h.field(RES);
        if res != 0 && !empty(&h.resref()) {
            if h.field(REQUESTED) != 0 {
                h.cancel_request(res);
                h.set_field(REQUESTED, 0);
            }
            if h.release_res_object(res) == 0 {
                h.delete_res(res);
                h.set_field(RES, 0);
            }
        }
    }

    pub fn set_res_ref<H: ResHelper + ?Sized>(h: &mut H, resref: [u8; 16], demand: u32, kind: u16) {
        if h.resref() == resref {
            return;
        }
        let res = h.field(RES);
        if res != 0 && !empty(&h.resref()) {
            if h.field(REQUESTED) != 0 {
                h.cancel_request(res);
                h.set_field(REQUESTED, 0);
            }
            if h.release_res_object(res) == 0 {
                h.delete_res(res);
            }
            h.set_field(RES, 0);
        }
        if empty(&resref) {
            h.set_field(RES, 0);
            h.set_resref([0; 16]);
            return;
        }
        let mut res = h.get_res_object(&resref, kind);
        if res == 0 {
            res = h.new_res(&resref, kind);
        }
        if res != 0 {
            h.set_field(RES, res);
            if demand != 0 {
                h.set_field(REQUESTED, 1);
                h.request(res);
            }
            h.set_resref(resref);
        } else {
            h.set_field(RES, 0);
            h.set_resref([0; 16]);
        }
    }
}

#[cfg(test)]
mod tests;
