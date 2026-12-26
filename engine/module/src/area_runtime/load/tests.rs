use super::res_helper::{self, ResHelper};
use super::*;
use std::collections::HashMap;

#[derive(Default)]
struct Area {
    bytes: HashMap<usize, u8>,
    fields: HashMap<usize, u32>,
    calls: Vec<String>,
    layout_rooms: Vec<&'static str>,
    are_rooms: Vec<&'static str>,
    git: (bool, bool),
    bytes_read: HashMap<&'static str, u8>,
    properties: bool,
    read: HashMap<&'static str, u32>,
    are_restrict: Option<u8>,
}

impl Fields for Area {
    fn byte(&self, at: usize) -> u8 {
        self.bytes.get(&at).copied().unwrap_or(0)
    }
    fn set_byte(&mut self, at: usize, v: u8) {
        self.calls.push(format!("byte {at:#x} = {v}"));
        self.bytes.insert(at, v);
    }
    fn field(&self, at: usize) -> u32 {
        self.fields.get(&at).copied().unwrap_or(0)
    }
    fn set_field(&mut self, at: usize, v: u32) {
        self.calls.push(format!("field {at:#x} = {v:#x}"));
        self.fields.insert(at, v);
    }
}

impl Load for Area {
    fn demand_are(&mut self) -> bool {
        self.calls.push("demand".into());
        true
    }
    fn load_area_header(&mut self) {
        self.calls.push("header".into());
        self.fields.insert(at::ROOM_COUNT, self.are_rooms.len() as u32);
    }
    fn load_layout(&mut self) {
        self.calls.push("layout".into());
        self.fields.insert(at::LAYOUT_ROOMS, self.layout_rooms.len() as u32);
        self.fields.insert(at::GRID_W, 0x28);
        self.fields.insert(at::GRID_H, 0x28);
    }
    fn layout_room_name(&self, i: i32) -> Vec<u8> {
        self.layout_rooms[i as usize].as_bytes().to_vec()
    }
    fn are_room_named(&self, j: i32, name: &[u8]) -> bool {
        self.are_rooms[j as usize].as_bytes().eq_ignore_ascii_case(name)
    }
    fn set_room_index(&mut self, i: i32, j: u8) {
        self.calls.push(format!("room {i} -> {j}"));
    }
    fn load_git(&mut self, from_save: u32) {
        self.calls.push(format!("git {from_save}"));
    }
    fn load_path_points(&mut self) {
        self.calls.push("pth".into());
    }
    fn release_are(&mut self) {
        self.calls.push("release".into());
    }
    fn add_to_tag_table(&mut self) {
        self.calls.push("tag table".into());
    }
}

#[test]
fn the_area_load_matches_layout_rooms_to_are_rooms_by_name_and_sizes_its_grid() {
    let mut a = Area { layout_rooms: vec!["m01aa_01a", "m01aa_02a", "m01aa_09z"], are_rooms: vec!["M01AA_02A", "m01aa_01a"], ..Area::default() };
    assert_eq!(load_area(&mut a, 1), 1);
    // The layout room's index into the .are's rooms (case-blind); room 2 has no .are room.
    assert_eq!(
        a.calls,
        ["demand", "header", "layout", "room 0 -> 1", "room 1 -> 0", "git 1", "pth", "release", "tag table", "byte 0x247 = 200"]
    );
    // A layout with more rooms than ARE rooms does not write past ROOM_COUNT.
    let mut b = Area { layout_rooms: vec!["unmatched", "M01AA_02A", "m01aa_01a"], are_rooms: vec!["M01AA_02A", "m01aa_01a"], ..Area::default() };
    assert_eq!(load_area(&mut b, 0), 1);
    let room_writes: Vec<&String> = b.calls.iter().filter(|c| c.starts_with("room ")).collect();
    assert_eq!(room_writes, ["room 1 -> 0"]);
    // 40 x 40 cells / 8 = 200; ceil before the truncation.
    assert_eq!(grid_size(0x28, 0x28), 200);
    assert_eq!(grid_size(3, 3), 2);
    assert_eq!(grid_size(0, 7), 0);
    // A product past 255 keeps its low byte (`mov byte, al`).
    assert_eq!(grid_size(64, 64), 0);
}

#[derive(Default)]
struct Rooms {
    fields: HashMap<usize, u32>,
    count: u32,
    loads: bool,
    calls: Vec<String>,
}

impl Fields for Rooms {
    fn byte(&self, _: usize) -> u8 {
        0
    }
    fn set_byte(&mut self, _: usize, _: u8) {}
    fn field(&self, at: usize) -> u32 {
        self.fields.get(&at).copied().unwrap_or(0)
    }
    fn set_field(&mut self, at: usize, v: u32) {
        self.calls.push(format!("field {at:#x} = {v:#x}"));
        self.fields.insert(at, v);
    }
}

impl Layout for Rooms {
    fn default_grid(&self) -> (u32, u32) {
        (40, 40)
    }
    fn new_layout(&mut self) -> bool {
        self.calls.push("new layout".into());
        true
    }
    fn load(&mut self) -> bool {
        self.calls.push("load".into());
        self.loads
    }
    fn room_count(&self) -> u32 {
        self.count
    }
    fn new_rooms(&mut self, count: u32) -> u32 {
        self.calls.push(format!("new rooms {count}"));
        0x9000
    }
    fn set_room_info(&mut self, i: i32) {
        self.calls.push(format!("info {i}"));
    }
    fn prepare_room(&mut self, i: i32) {
        self.calls.push(format!("prepare {i}"));
    }
    fn rooms_adjacent(&mut self, i: i32, j: i32) {
        self.calls.push(format!("adjacent {i} {j}"));
    }
    fn link_rooms(&mut self, i: i32, j: i32) {
        self.calls.push(format!("link {i} {j}"));
    }
    fn finish_room(&mut self, i: i32) {
        self.calls.push(format!("finish {i}"));
    }
    fn unload(&mut self, made: bool) {
        self.calls.push(format!("unload {made}"));
    }
}

#[test]
fn the_layout_makes_its_rooms_and_their_pairs() {
    let mut r = Rooms { count: 3, loads: true, ..Rooms::default() };
    assert!(load_layout(&mut r));
    assert_eq!(
        r.calls,
        [
            "field 0x8 = 0x28",
            "field 0xc = 0x28",
            "new layout",
            "load",
            "field 0x250 = 0x3",
            "new rooms 3",
            "info 0",
            "prepare 0",
            "info 1",
            "prepare 1",
            "info 2",
            "prepare 2",
            "adjacent 0 1",
            "adjacent 0 2",
            "adjacent 1 2",
            "link 0 1",
            "link 0 2",
            "link 1 2",
            "finish 0",
            "finish 1",
            "finish 2",
            "field 0x254 = 0x9000",
            "unload true",
        ]
    );
    // A layout that doesn't load: no rooms, the layout still unloaded and deleted.
    let mut r = Rooms { count: 3, ..Rooms::default() };
    assert!(!load_layout(&mut r));
    assert_eq!(r.calls, ["field 0x8 = 0x28", "field 0xc = 0x28", "new layout", "load", "unload true"]);
    // No rooms: null, nothing made.
    let mut r = Rooms { loads: true, ..Rooms::default() };
    assert_eq!(make_rooms(&mut r), 0);
    assert!(r.calls.is_empty());
}

impl Git for Area {
    fn exists(&mut self) -> bool {
        self.calls.push("exists".into());
        self.git.0
    }
    fn open(&mut self) -> bool {
        self.calls.push("open".into());
        self.git.1
    }
    fn close(&mut self) {
        self.calls.push("close".into());
    }
    fn release_are(&mut self) {
        self.calls.push("release are".into());
    }
    fn load_variables(&mut self) {
        self.calls.push("variables".into());
    }
    fn top_byte(&mut self, label: &str) -> u8 {
        self.calls.push(format!("read {label}"));
        self.bytes_read.get(label).copied().unwrap_or(0)
    }
    fn load_list(&mut self, list: ListLoader, from_save: u32, use_templates: u32) {
        self.calls.push(format!("{list:?} {from_save} {use_templates}"));
    }
    fn load_properties(&mut self) {
        self.calls.push("properties".into());
    }
    fn load_maps(&mut self) {
        self.calls.push("maps".into());
    }
    fn load_placeable_cameras(&mut self) {
        self.calls.push("cameras".into());
    }
}

#[test]
fn load_git_reads_a_saves_weather_then_the_lists_in_order() {
    let mut a = Area { git: (true, true), bytes_read: HashMap::from([("CurrentWeather", 2), ("WeatherStarted", 1), ("UseTemplates", 0)]), ..Area::default() };
    assert_eq!(load_git(&mut a, 1), 1);
    let lists: Vec<String> = LIST_LOADERS.iter().map(|l| format!("{l:?} 1 0")).collect();
    let mut want: Vec<String> = ["exists", "open", "variables", "read CurrentWeather", "byte 0x230 = 2", "read WeatherStarted", "field 0x234 = 0x1", "read UseTemplates"].map(String::from).to_vec();
    want.extend(lists);
    want.extend(["properties", "maps", "cameras", "close"].map(String::from));
    assert_eq!(a.calls, want);
    // An interior forgets a saved weather.
    let mut a = Area { git: (true, true), bytes_read: HashMap::from([("CurrentWeather", 2), ("WeatherStarted", 1)]), ..Area::default() };
    a.fields.insert(at::FLAGS, 1);
    load_git(&mut a, 1);
    assert_eq!((a.bytes[&at::WEATHER], a.fields[&at::WEATHER_STARTED]), (0xff, 0));
    // A first load reads no weather; a GIT that doesn't load releases the ARE.
    let mut a = Area { git: (true, true), ..Area::default() };
    load_git(&mut a, 0);
    assert_eq!(a.calls[..3], ["exists", "open", "read UseTemplates"]);
    let mut a = Area { git: (true, false), ..Area::default() };
    assert_eq!(load_git(&mut a, 1), 0);
    assert_eq!(a.calls, ["exists", "open", "close"]);
    let mut a = Area::default();
    assert_eq!(load_git(&mut a, 1), 0);
    assert_eq!(a.calls, ["exists"]);
}

impl Properties for Area {
    fn properties_struct(&mut self) -> bool {
        self.properties
    }
    fn byte_field(&mut self, label: &str, default: u8) -> u8 {
        self.calls.push(format!("byte {label} ({default})"));
        self.read.get(label).map_or(default, |&v| v as u8)
    }
    fn dword_field(&mut self, label: &str, default: u32) -> u32 {
        self.calls.push(format!("dword {label} ({default})"));
        self.read.get(label).copied().unwrap_or(default)
    }
    fn restrict_mode_from_are(&mut self, default: u8) -> u8 {
        self.calls.push(format!("are RestrictMode ({default})"));
        self.are_restrict.unwrap_or(default)
    }
    fn set_restrict_mode(&mut self, mode: u32) {
        self.calls.push(format!("restrict {mode}"));
    }
    fn load_ambient_properties(&mut self) -> u32 {
        self.calls.push("ambient".into());
        1
    }
}

#[test]
fn load_properties_reads_restrict_mode_from_the_are_and_stealth_through_its_setters() {
    let mut a = Area { properties: true, read: HashMap::from([("StealthXPMax", 50), ("StealthXPCurrent", 80)]), are_restrict: Some(2), ..Area::default() };
    a.fields.insert(at::RESTRICT_MODE, 1);
    assert_eq!(load_properties(&mut a), 1);
    let reads: Vec<&String> = a.calls.iter().filter(|c| !c.starts_with("field") && !c.starts_with("byte 0x")).collect();
    assert_eq!(
        reads,
        [
            "byte Unescapable (0)",
            "are RestrictMode (1)",
            "restrict 2",
            "dword StealthXPMax (0)",
            "dword StealthXPCurrent (50)",
            "dword StealthXPLoss (0)",
            "byte StealthXPEnabled (0)",
            "byte TransPending (0)",
            "byte TransPendNextID (0)",
            "byte TransPendCurrID (0)",
            "dword SunFogColor (0)",
            "ambient"
        ]
    );
    // The current is at most the maximum.
    assert_eq!((a.fields[&at::STEALTH_XP_MAX], a.fields[&at::STEALTH_XP_CURRENT]), (50, 50));
    let mut a = Area::default();
    assert_eq!(load_properties(&mut a), 0);
    assert!(a.calls.is_empty());
}

#[derive(Default)]
struct Map {
    has: (bool, bool, bool),
    calls: Vec<String>,
}

impl Maps for Map {
    fn map_struct(&mut self) -> bool {
        self.has.0
    }
    fn int_field(&mut self, label: &str) -> u32 {
        if label.ends_with('X') { 64 } else { 32 }
    }
    fn dword_field(&mut self, _: &str) -> u32 {
        0x100
    }
    fn alloc(&mut self, bytes: u32) {
        self.calls.push(format!("alloc {bytes:#x}"));
    }
    fn read_data(&mut self, size: u32) -> bool {
        self.calls.push(format!("read {size:#x}"));
        self.has.1
    }
    fn module_has_map(&mut self) -> bool {
        self.has.2
    }
    fn load_saved_area_map_data(&mut self, dwords: u32, x: u32, y: u32) {
        self.calls.push(format!("map {dwords:#x} {x} {y}"));
    }
    fn free(&mut self) {
        self.calls.push("free".into());
    }
}

#[test]
fn load_maps_hands_the_module_a_quarter_of_the_bytes_as_dwords() {
    let mut m = Map { has: (true, true, true), ..Map::default() };
    assert_eq!(load_maps(&mut m), 1);
    assert_eq!(m.calls, ["alloc 0x400", "read 0x100", "map 0x40 64 32", "free"]);
    let mut m = Map { has: (true, false, true), ..Map::default() };
    assert_eq!(load_maps(&mut m), 0);
    assert_eq!(m.calls, ["alloc 0x400", "read 0x100", "free"]);
    let mut m = Map { has: (true, true, false), ..Map::default() };
    assert_eq!(load_maps(&mut m), 1);
    let mut m = Map::default();
    assert_eq!(load_maps(&mut m), 0);
    assert!(m.calls.is_empty());
}

#[derive(Default)]
struct Cams {
    elements: Vec<Option<u32>>,
    calls: Vec<String>,
}

impl Cameras for Cams {
    type Element = u32;
    fn camera_count(&mut self) -> i32 {
        self.elements.len() as i32
    }
    fn camera_element(&mut self, i: i32) -> Option<u32> {
        self.elements[i as usize]
    }
    fn read_camera(&mut self, e: u32) -> Camera {
        Camera { id: e, position: [0; 3], orientation: CAMERA_ORIENTATION_DEFAULT, pitch: 0, height: 0, field_of_view: DEFAULT_FIELD_OF_VIEW.to_bits(), mic_range: 0 }
    }
    fn initialize(&mut self, count: i32) {
        self.calls.push(format!("init {count}"));
    }
    fn set_camera(&mut self, i: i32, c: Camera) {
        self.calls.push(format!("camera {i} id {}", c.id));
    }
}

#[test]
fn cameras_keep_the_last_good_element_and_stop_at_71() {
    let mut c = Cams { elements: vec![Some(10), None, Some(12)], ..Cams::default() };
    assert_eq!(load_placeable_cameras(&mut c), Ok(()));
    assert_eq!(c.calls, ["init 3", "camera 0 id 10", "camera 1 id 10", "camera 2 id 12"]);
    let mut c = Cams { elements: vec![None], ..Cams::default() };
    assert!(load_placeable_cameras(&mut c).is_err());
    let mut c = Cams { elements: vec![Some(1); 71], ..Cams::default() };
    load_placeable_cameras(&mut c).unwrap();
    assert!(c.calls.is_empty());
}

#[derive(Default)]
struct Audio {
    fields: HashMap<usize, u32>,
    calls: Vec<String>,
    next: u32,
}

impl Fields for Audio {
    fn byte(&self, _: usize) -> u8 {
        0
    }
    fn set_byte(&mut self, _: usize, _: u8) {}
    fn field(&self, at: usize) -> u32 {
        self.fields.get(&at).copied().unwrap_or(0)
    }
    fn set_field(&mut self, at: usize, v: u32) {
        self.calls.push(format!("{at:#x} = {v:#x}"));
        self.fields.insert(at, v);
    }
}

impl RoomAudio for Audio {
    fn delete_names(&mut self, names: u32) {
        self.calls.push(format!("delete names {names:#x}"));
    }
    fn free(&mut self, block: u32) {
        self.calls.push(format!("free {block:#x}"));
    }
    fn new_names(&mut self, count: u32) -> u32 {
        self.calls.push(format!("new names {count}"));
        0x100
    }
    fn alloc(&mut self, bytes: u32) -> u32 {
        self.next += 0x10;
        self.calls.push(format!("alloc {bytes}"));
        0x1000 + self.next
    }
}

#[test]
fn the_room_arrays_are_made_again_and_the_index_block_is_freed() {
    let mut a = Audio::default();
    for (at, v) in [(at::ROOM_NAMES, 0x50), (at::ROOM_ENV_AUDIO, 0x51), (at::ROOM_FORCE, 0x52), (at::ROOM_INDEX, 0x53)] {
        a.fields.insert(at, v);
    }
    initialize_room_audio_params(&mut a, 3);
    assert_eq!(
        a.calls,
        [
            "delete names 0x50",
            "0x280 = 0x0",
            "free 0x51",
            "0x284 = 0x0",
            "free 0x52",
            "0x294 = 0x0",
            "free 0x53",
            "0x29c = 0x0",
            "new names 3",
            "0x280 = 0x100",
            "alloc 12",
            "0x284 = 0x1010",
            "alloc 12",
            "0x288 = 0x1020",
            "alloc 12",
            "0x294 = 0x1030",
            "alloc 3",
            "0x298 = 0x1040",
            "alloc 3",
            "0x29c = 0x1050",
        ]
    );
    // When LAYOUT_ROOMS exceeds count, ROOM_INDEX is sized for LAYOUT_ROOMS.
    let mut b = Audio::default();
    b.fields.insert(at::LAYOUT_ROOMS, 5);
    initialize_room_audio_params(&mut b, 2);
    assert!(b.calls.ends_with(&["alloc 5".to_string(), "0x29c = 0x1050".to_string()]), "{:?}", b.calls);
}

#[derive(Default)]
struct Helper {
    fields: HashMap<usize, u32>,
    resref: [u8; 16],
    held: HashMap<[u8; 16], u32>,
    others: bool,
    calls: Vec<String>,
}

impl ResHelper for Helper {
    fn field(&self, at: usize) -> u32 {
        self.fields.get(&at).copied().unwrap_or(0)
    }
    fn set_field(&mut self, at: usize, v: u32) {
        self.calls.push(format!("field({at:#x}) = {v:#x}"));
        self.fields.insert(at, v);
    }
    fn resref(&self) -> [u8; 16] {
        self.resref
    }
    fn set_resref(&mut self, r: [u8; 16]) {
        self.calls.push(format!("resref {}", String::from_utf8_lossy(&r).trim_end_matches('\0')));
        self.resref = r;
    }
    fn cancel_request(&mut self, res: u32) {
        self.calls.push(format!("cancel {res:#x}"));
    }
    fn release_res_object(&mut self, res: u32) -> u32 {
        self.calls.push(format!("release {res:#x}"));
        self.others as u32
    }
    fn delete_res(&mut self, res: u32) {
        self.calls.push(format!("delete {res:#x}"));
    }
    fn get_res_object(&mut self, r: &[u8; 16], kind: u16) -> u32 {
        self.calls.push(format!("get {kind}"));
        self.held.get(r).copied().unwrap_or(0)
    }
    fn new_res(&mut self, _: &[u8; 16], kind: u16) -> u32 {
        self.calls.push(format!("new {kind}"));
        0x700
    }
    fn request(&mut self, res: u32) {
        self.calls.push(format!("request {res:#x}"));
    }
}

fn resref(s: &str) -> [u8; 16] {
    let mut r = [0u8; 16];
    r[..s.len()].copy_from_slice(s.as_bytes());
    r
}

#[test]
fn the_res_helper_lets_the_old_resource_go_and_takes_the_new_one() {
    let mut h = Helper::default();
    res_helper::construct(&mut h, res_helper::ARE.0);
    assert_eq!(h.calls, ["field(0x0) = 0x993968", "resref ", "field(0x8) = 0x0", "field(0x4) = 0x0"]);
    h.calls.clear();
    res_helper::set_res_ref(&mut h, resref("201tel"), 1, res_helper::ARE.1);
    assert_eq!(h.calls, ["get 2012", "new 2012", "field(0x8) = 0x700", "field(0x4) = 0x1", "request 0x700", "resref 201tel"]);
    // The same resref: nothing.
    h.calls.clear();
    res_helper::set_res_ref(&mut h, resref("201tel"), 1, res_helper::ARE.1);
    assert!(h.calls.is_empty());
    // Another: the request cancelled and +4 cleared, the old released and deleted, one the
    // resource manager holds taken without a request.
    h.held.insert(resref("202tel"), 0x800);
    h.calls.clear();
    res_helper::set_res_ref(&mut h, resref("202tel"), 0, res_helper::ARE.1);
    assert_eq!(h.calls, ["cancel 0x700", "field(0x4) = 0x0", "release 0x700", "delete 0x700", "field(0x8) = 0x0", "get 2012", "field(0x8) = 0x800", "resref 202tel"]);
    // Empty: no CRes, held by others so not deleted (and no stale request cancelled).
    h.others = true;
    h.calls.clear();
    res_helper::set_res_ref(&mut h, [0; 16], 0, res_helper::ARE.1);
    assert_eq!(h.calls, ["release 0x800", "field(0x8) = 0x0", "field(0x8) = 0x0", "resref "]);
    // The destructor with a CRes and a resref: the request cancelled and cleared.
    let mut h = Helper { resref: resref("x"), ..Helper::default() };
    h.fields.insert(res_helper::RES, 0x900);
    h.fields.insert(res_helper::REQUESTED, 1);
    res_helper::destroy(&mut h, res_helper::IFO.0);
    assert_eq!(h.calls, ["field(0x0) = 0x994ea4", "cancel 0x900", "field(0x4) = 0x0", "release 0x900", "delete 0x900", "field(0x8) = 0x0"]);
    // A resref whose first byte is 0 is empty to the template, whatever follows.
    assert!(res_helper::empty(&[0, b'a', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
}
