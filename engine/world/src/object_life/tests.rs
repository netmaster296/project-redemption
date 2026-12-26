use super::*;
use crate::door::Door;
use crate::placeable::Placeable;
use crate::trigger::Trigger;

const INV: u32 = INVALID;

// --- the constructors' stores ----------------------------------------------------------------------

/// The bytes a field leaves at its offset (strings, locs and lists are calls, not stores).
fn field_bytes(v: &Value) -> Option<Vec<u8>> {
    Some(match v {
        Value::Byte(b) => vec![*b],
        Value::Word(w) => w.to_le_bytes().to_vec(),
        Value::Dword(d) | Value::Float(d) => d.to_le_bytes().to_vec(),
        Value::ResRef(r) => r.to_vec(),
        Value::Text(_) | Value::EmptyLoc | Value::EmptyList => return None,
    })
}

/// What `fields` says the bytes at `offset..offset + width` hold, None where no field covers them.
fn laid(fields: &[Field], offset: u16, width: u8) -> Option<u32> {
    for (at, v) in fields {
        let Some(bytes) = field_bytes(v) else { continue };
        let (start, end) = (*at as usize, *at as usize + bytes.len());
        let (lo, hi) = (offset as usize, offset as usize + width as usize);
        if start <= lo && hi <= end {
            let mut out = [0u8; 4];
            out[..width as usize].copy_from_slice(&bytes[lo - start..hi - start]);
            return Some(u32::from_le_bytes(out));
        }
    }
    None
}

/// Each store's value is what the constructed object holds there, but for the stores a later one
/// (or a call: `rewritten`) overwrites.
fn check_against_fields(stores: &[Store], fields: &[Field], rewritten: &[u32]) {
    for (i, s) in stores.iter().enumerate() {
        if rewritten.contains(&s.at) || stores[i + 1..].iter().any(|t| t.offset == s.offset) {
            continue;
        }
        for k in 0..s.repeat.1 as u16 {
            let offset = s.offset + k * s.repeat.0;
            assert_eq!(laid(fields, offset, s.width), Some(s.value), "{:#x} (+{offset:#x})", s.at);
        }
    }
    // Every store in the instruction order the table lists.
    assert!(stores.windows(2).all(|w| w[0].at < w[1].at), "the table is in order");
}

#[test]
fn the_trigger_constructor_is_consistent() {
    struct C(Vec<String>, Option<f32>);
    impl trigger::Construct for C {
        fn object(&mut self, kind: u8, id: u32) -> u32 {
            self.0.push(format!("CSWSObject({kind}, {id:#x})"));
            0x81
        }
        fn ai_add(&mut self, level: u32) {
            self.0.push(format!("AddObject({level})"));
        }
        fn primary_range(&mut self, row: i32) -> Option<f32> {
            self.0.push(format!("GetFLOATEntry({row:#x})"));
            self.1
        }
        fn set_trap_radius(&mut self, r: f32) {
            self.0.push(format!("radius {r}"));
        }
    }
    let mut c = C(Vec::new(), None);
    let (t, l) = trigger::construct(&mut c, INV);
    assert_eq!(c.0, ["CSWSObject(7, 0x7f000000)", "AddObject(0)", "GetFLOATEntry(0x11)", "radius 1"]);
    let mut c = C(Vec::new(), Some(2.5));
    trigger::construct(&mut c, 0x90);
    assert_eq!(c.0[3], "radius 2.5");
    // SetAnimation(0x279f) last: the animation and the dirty flag 0.
    assert_eq!((t.object.animation, t.object.dirty), (0x279f, 1));
    let fields = trigger::constructed(&t, &l);
    check_against_fields(&trigger::STORES, &fields, &[0x0061_ddf0]);
    assert!(fields.contains(&(0x284, Value::Text(b"default".to_vec()))) && fields.contains(&(0x2b4, Value::Text(b"default".to_vec()))));
}

#[test]
fn the_door_constructor_is_consistent() {
    struct C(Vec<String>);
    impl door::Construct for C {
        fn object(&mut self, kind: u8, id: u32) -> u32 {
            self.0.push(format!("CSWSObject({kind}, {id:#x})"));
            id
        }
        fn ai_add(&mut self, level: u32) {
            self.0.push(format!("AddObject({level})"));
        }
    }
    let mut c = C(Vec::new());
    let (d, l) = door::construct(&mut c, 0x99);
    assert_eq!(c.0, ["CSWSObject(10, 0x99)", "AddObject(0)"]);
    let fields = door::constructed(&d, &l);
    check_against_fields(&door::STORES, &fields, &[]);
    for slot in 0..15 {
        assert!(fields.contains(&(0x268 + 8 * slot, Value::Text(b"default".to_vec()))), "script {slot}");
    }
}

#[test]
fn the_placeable_constructor_is_consistent() {
    struct C(Vec<String>);
    impl placeable::Construct for C {
        fn object(&mut self, kind: u8, id: u32) -> u32 {
            self.0.push(format!("CSWSObject({kind}, {id:#x})"));
            0x200
        }
        fn ai_add(&mut self, level: u32) {
            self.0.push(format!("AddObject({level})"));
        }
        fn new_repository(&mut self, owner: u32) -> Option<u32> {
            self.0.push(format!("CItemRepository({owner:#x}, 0)"));
            Some(1)
        }
    }
    let mut c = C(Vec::new());
    let (p, l, repo) = placeable::construct(&mut c, INV);
    // The repository takes the id CSWSObject took.
    assert_eq!(c.0, ["CSWSObject(9, 0x7f000000)", "AddObject(0)", "CItemRepository(0x200, 0)"]);
    assert_eq!((repo, p.never_static), (Some(1), 1));
    let fields = placeable::constructed(&p, &l);
    check_against_fields(&placeable::STORES, &fields, &[]);
    let (p, _, _) = placeable::construct(&mut C(Vec::new()), 0x44);
    assert_eq!(p.never_static, 0);
}

// --- a recording world -------------------------------------------------------------------------------

/// The calls in order; `areas` the ids that are areas; `traps` what Count answers.
#[derive(Default)]
struct World {
    calls: Vec<String>,
    areas: Vec<u32>,
    traps: i32,
    module: bool,
    mesh_boxes: Vec<(u32, [f32; 3], [f32; 3])>,
    outline: [[f32; 3]; 4],
    static_index: i32,
    mesh_loads: bool,
    ints: Vec<(&'static str, i32)>,
}

impl Life for World {
    fn area(&mut self, o: &Object) -> Option<u32> {
        self.calls.push("GetArea".into());
        self.areas.contains(&o.area.0).then_some(o.area.0)
    }
    fn set_area(&mut self, o: &mut Object, area: Option<u32>) {
        self.calls.push(format!("SetArea({area:?})"));
        o.area = ObjectId(area.unwrap_or(INV));
    }
    fn set_position(&mut self, o: &mut Object, at: [f32; 3], a: u32, b: u32, c: u32) {
        self.calls.push(format!("SetPosition({at:?}, {a}, {b}, {c})"));
        o.set_position(at.map(f32::to_bits), c != 0);
    }
    fn area_adds(&mut self, area: u32, id: u32, flag: u32) {
        self.calls.push(format!("{area:#x}.AddObjectToArea({id:#x}, {flag})"));
    }
    fn area_removes(&mut self, area: u32, id: u32) {
        self.calls.push(format!("{area:#x}.RemoveObjectFromArea({id:#x})"));
    }
    fn subareas_append(&mut self, area: u32, id: u32) {
        self.calls.push(format!("{area:#x}.subareas += {id:#x}"));
    }
    fn subareas_remove(&mut self, area: u32, id: u32) {
        self.calls.push(format!("{area:#x}.subareas -= {id:#x}"));
    }
    fn traps_count(&mut self, area: u32, id: u32) -> i32 {
        self.calls.push(format!("{area:#x}.traps.Count({id:#x})"));
        self.traps
    }
    fn traps_remove(&mut self, area: u32, id: u32) {
        self.calls.push(format!("{area:#x}.traps -= {id:#x}"));
    }
    fn ai_remove(&mut self, id: u32) {
        self.calls.push(format!("AI.RemoveObject({id:#x})"));
    }
    fn module(&mut self) -> bool {
        self.calls.push("GetModule".into());
        self.module
    }
    fn lookup_remove(&mut self, tag: &[u8], id: u32) {
        self.calls.push(format!("RemoveObjectFromLookupTable({}, {id:#x})", String::from_utf8_lossy(tag)));
    }
    fn free(&mut self, what: Freed) {
        self.calls.push(format!("free {what:?}"));
    }
}

impl door::Walkmeshes for World {
    fn add_static_box(&mut self, area: u32, id: u32, min: [f32; 3], max: [f32; 3]) {
        self.calls.push(format!("{area:#x}.AddStaticBoundingBox({id:#x}, {min:?}, {max:?})"));
    }
    fn remove_static_box(&mut self, area: u32, id: u32) {
        self.calls.push(format!("{area:#x}.RemoveStaticBoundingBox({id:#x})"));
    }
    fn place(&mut self, i: usize, position: [f32; 3], _: [f32; 4]) {
        self.calls.push(format!("mesh {i} at {position:?}"));
    }
    fn mesh_box(&mut self, i: usize, min: &mut [f32; 3], max: &mut [f32; 3]) -> u32 {
        self.calls.push(format!("mesh {i}.GetMeshBoundingBox"));
        let (ok, lo, hi) = self.mesh_boxes[i];
        if ok != 0 {
            (*min, *max) = (lo, hi);
        }
        ok
    }
    fn mesh_outline(&mut self, corners: &mut [[f32; 3]; 4]) {
        self.calls.push("mesh 0.GetMeshOutline".into());
        *corners = self.outline;
    }
    fn drawing(&mut self) -> bool {
        false
    }
}

impl placeable::Placed for World {
    fn placeable_int(&mut self, appearance: u32, column: &str) -> i32 {
        self.calls.push(format!("placeables.2da[{appearance}].{column}"));
        self.ints.iter().find(|(c, _)| *c == column).map_or(0, |(_, v)| *v)
    }
    fn model_name(&mut self, appearance: u32) -> Vec<u8> {
        self.calls.push(format!("placeables.2da[{appearance}].ModelName"));
        b"PLC_Chest".to_vec()
    }
    fn load_mesh(&mut self, model: &[u8; 16]) -> bool {
        self.calls.push(format!("LoadMesh({})", String::from_utf8_lossy(&crate::object::resref_text(model))));
        self.mesh_loads
    }
    fn mesh_box(&mut self, position: [f32; 3], _: [f32; 4], min: &mut [f32; 3], max: &mut [f32; 3]) -> u32 {
        self.calls.push(format!("GetMeshBoundingBox at {position:?} from {min:?} {max:?}"));
        (*min, *max) = ([-1.0; 3], [1.0; 3]);
        1
    }
    fn drawing(&mut self) -> bool {
        false
    }
    fn add_static_box(&mut self, area: u32, id: u32, min: [f32; 3], max: [f32; 3]) -> i32 {
        self.calls.push(format!("{area:#x}.AddStaticBoundingBox({id:#x}, {min:?}, {max:?})"));
        self.static_index
    }
    fn remove_static_box(&mut self, area: u32, id: u32) {
        self.calls.push(format!("{area:#x}.RemoveStaticBoundingBox({id:#x})"));
    }
    fn clear_client_body_bag(&mut self, creature: u32) {
        self.calls.push(format!("client body bag of {creature:#x}"));
    }
}

fn calls(w: &World) -> Vec<&str> {
    w.calls.iter().map(String::as_str).collect()
}

// --- AddToArea, RemoveFromArea, the destructors ----------------------------------------------------------

#[test]
fn a_trigger_joins_and_leaves_an_area() {
    let mut t = Trigger::new(ObjectId(0x60));
    t.points = vec![[2.0f32, 5.0, 0.0], [-1.0, 4.0, 0.0], [3.0, -2.0, 0.0]].into_iter().map(|p| p.map(f32::to_bits)).collect();
    t.indices = vec![Some(0), Some(1), Some(2)];
    let mut l = trigger::TriggerLife::default();
    let mut w = World { areas: vec![0xa], traps: 1, ..World::default() };
    trigger::add_to_area(&mut t, &mut l, &mut w, Some(0xa), [0.5, 0.5, 0.0], 0).unwrap();
    assert_eq!(&calls(&w)[3..], ["SetArea(Some(10))", "SetPosition([0.5, 0.5, 0.0], 0, 1, 0)", "GetArea", "0xa.AddObjectToArea(0x60, 0)", "GetArea", "0xa.subareas += 0x60"]);
    assert_eq!(l.bounds.map(f32::from_bits), [-1.0, 3.0, -2.0, 5.0]);
    w.calls.clear();
    // RemoveFromArea: the object list, the subareas, the trap list when Count is 1.
    trigger::remove_from_area(&mut t.object, &mut w);
    assert_eq!(
        calls(&w),
        [
            "GetArea",
            "GetArea",
            "0xa.RemoveObjectFromArea(0x60)",
            "GetArea",
            "0xa.subareas -= 0x60",
            "GetArea",
            "0xa.traps.Count(0x60)",
            "GetArea",
            "0xa.traps -= 0x60",
            "SetArea(None)",
            "SetPosition([0.0, 0.0, 0.0], 1, 1, 0)"
        ]
    );
    // Twice in the trap list: left there.
    t.object.area = ObjectId(0xa);
    let mut w = World { areas: vec![0xa], traps: 2, ..World::default() };
    trigger::remove_from_area(&mut t.object, &mut w);
    assert!(!w.calls.iter().any(|c| c.contains("traps -=")));
    t.object.area = ObjectId(0xa);
    let mut w = World { areas: vec![0xa], module: false, ..World::default() };
    trigger::destroy(&mut t, &mut w);
    assert_eq!(&calls(&w)[..3], ["free TriggerPoints", "free TriggerIndices", "GetArea"]);
    assert!(w.calls.contains(&"AI.RemoveObject(0x60)".to_string()) && !w.calls.iter().any(|c| c.contains("Lookup")));
}

#[test]
fn a_door_joins_and_leaves_an_area() {
    let mut d = Door::new(ObjectId(0x70));
    let mut l = door::DoorLife::default();
    let mut w = World {
        areas: vec![0xa],
        mesh_boxes: vec![(1, [0.0, -1.0, 0.0], [2.0, 1.0, 3.0]), (1, [-1.0, 0.5, f32::NAN], [1.0, 2.0, 1.0]), (1, [0.5, -2.0, -1.0], [1.5, 0.0, 4.0])],
        outline: [[1.0; 3], [2.0; 3], [3.0; 3], [4.0; 3]],
        ..World::default()
    };
    door::add_to_area(&mut d, &mut l, &mut w, Some(0xa), [5.0, 6.0, 7.0], 1).unwrap();
    // and on the area handed in; the three meshes placed at the new position
    // the box merged: lower minima and higher maxima only (a NaN changes nothing).
    let c = calls(&w);
    let i = c.iter().position(|c| *c == "0xa.AddObjectToArea(0x70, 1)").unwrap();
    assert_eq!(&c[i + 1..i + 3], ["0xa.subareas += 0x70", "mesh 0 at [5.0, 6.0, 7.0]"]);
    assert_eq!((l.box_min.map(f32::from_bits), l.box_max.map(f32::from_bits)), ([-1.0, -2.0, -1.0], [2.0, 2.0, 4.0]));
    assert!(w.calls.contains(&"0xa.AddStaticBoundingBox(0x70, [-1.0, -2.0, -1.0], [2.0, 2.0, 4.0])".to_string()));
    assert_eq!((l.outline_count, l.outline[3].map(f32::from_bits)), (4, [4.0; 3]));
    // Missing open walkmesh (i == 1): closed walkmesh (i == 0) still registers the static box.
    let mut d = Door::new(ObjectId(0x71));
    let mut l = door::DoorLife::default();
    let mut w = World { areas: vec![0xa], mesh_boxes: vec![(1, [0.0; 3], [1.0; 3]), (0, [9.0; 3], [9.0; 3]), (1, [0.0; 3], [1.0; 3])], ..World::default() };
    door::add_to_area(&mut d, &mut l, &mut w, Some(0xa), [0.0; 3], 0).unwrap();
    assert!(w.calls.iter().any(|c| c.contains("AddStaticBoundingBox(0x71")));
    assert_eq!(l.outline_count, 4);
    // Missing closed walkmesh (i == 0): no static box, no outline.
    let mut d_empty = Door::new(ObjectId(0x72));
    let mut l_empty = door::DoorLife::default();
    let mut w_empty = World { areas: vec![0xa], mesh_boxes: vec![(0, [0.0; 3], [0.0; 3]), (1, [0.0; 3], [1.0; 3]), (1, [0.0; 3], [1.0; 3])], ..World::default() };
    door::add_to_area(&mut d_empty, &mut l_empty, &mut w_empty, Some(0xa), [0.0; 3], 0).unwrap();
    assert!(!w_empty.calls.iter().any(|c| c.contains("AddStaticBoundingBox") || c.contains("Outline")));
    assert_eq!(l_empty.outline_count, 0);
    // Destroyed door (open_state == 3): must NOT register a static box on reload.
    let mut d_dead = Door::new(ObjectId(0x73));
    d_dead.open_state = 3;
    let mut l_dead = door::DoorLife::default();
    let mut w_dead = World { areas: vec![0xa], mesh_boxes: vec![(1, [0.0; 3], [1.0; 3]), (1, [0.0; 3], [1.0; 3]), (1, [0.0; 3], [1.0; 3])], ..World::default() };
    door::add_to_area(&mut d_dead, &mut l_dead, &mut w_dead, Some(0xa), [0.0; 3], 0).unwrap();
    assert!(!w_dead.calls.iter().any(|c| c.contains("AddStaticBoundingBox")));
    assert_eq!(l_dead.outline_count, 0);
    // RemoveFromArea: the list, the trap list on a single entry, the static box, and subareas.
    w.traps = 1;
    w.calls.clear();
    door::remove_from_area(&mut d.object, &mut w);
    assert_eq!(
        &calls(&w)[..11],
        [
            "GetArea",
            "GetArea",
            "0xa.RemoveObjectFromArea(0x71)",
            "GetArea",
            "0xa.traps.Count(0x71)",
            "GetArea",
            "0xa.traps -= 0x71",
            "GetArea",
            "0xa.RemoveStaticBoundingBox(0x71)",
            "GetArea",
            "0xa.subareas -= 0x71"
        ]
    );
    // The destructor frees each walkmesh that is set and clears the corner count.
    l.walkmeshes = [true, false, true];
    l.outline_count = 4;
    let mut w = World::default();
    door::destroy(&mut d, &mut l, &mut w);
    assert_eq!(calls(&w), ["GetArea", "AI.RemoveObject(0x71)", "GetModule", "free DoorWalkmesh(0)", "free DoorWalkmesh(2)"]);
    assert_eq!((l.walkmeshes, l.outline_count), ([false; 3], 0));
}

#[test]
fn a_placeable_joins_and_leaves_an_area() {
    let mut p = Placeable::new(ObjectId(0x80));
    p.appearance = 12;
    p.object.orientation = [0.0f32, 1.0, 0.0].map(f32::to_bits);
    let mut l = placeable::PlaceableLife::default();
    let mut w = World { areas: vec![0xa], mesh_loads: true, static_index: 3, ints: vec![("PreciseUse", 1), ("Hostile", 0)], ..World::default() };
    placeable::add_to_area(&mut p, &mut l, &mut w, Some(0xa), [1.0, 1.0, 0.0]).unwrap();
    let c = calls(&w);
    assert_eq!(
        &c[5..],
        [
            "placeables.2da[12].PreciseUse",
            "placeables.2da[12].Hostile",
            "placeables.2da[12].ModelName",
            "LoadMesh(plc_chest)",
            "GetMeshBoundingBox at [1.0, 1.0, 0.0] from [0.0, 0.0, 0.0] [0.0, 0.0, 0.0]",
            "0xa.AddStaticBoundingBox(0x80, [-1.0, -1.0, -1.0], [1.0, 1.0, 1.0])",
            "GetArea",
            "0xa.AddObjectToArea(0x80, 1)"
        ]
    );
    assert_eq!((l.precise_use, l.hostile, l.static_box), (1, 0, 3));
    // Facing +y: Yaw 0, the identity quaternion.
    assert_eq!(l.mesh_quaternion.map(f32::from_bits), [1.0, 0.0, 0.0, 0.0]);
    // RemoveFromArea: the static box (index not negative), the list, and traps when trapped.
    w.traps = 1;
    w.calls.clear();
    placeable::remove_from_area(&mut p.object, &mut l, &mut w);
    assert_eq!(&calls(&w)[..5], ["GetArea", "GetArea", "0xa.RemoveStaticBoundingBox(0x80)", "GetArea", "0xa.RemoveObjectFromArea(0x80)"]);
    assert!(w.calls.contains(&"0xa.traps -= 0x80".to_string()));
    assert_eq!(l.static_box, -1);
    // A mesh that doesn't load: no box, still AddObjectToArea(id, 1).
    let mut w = World { areas: vec![0xa], mesh_loads: false, ..World::default() };
    placeable::add_to_area(&mut p, &mut l, &mut w, Some(0xa), [1.0, 1.0, 0.0]).unwrap();
    assert!(!w.calls.iter().any(|c| c.contains("Bounding")) && w.calls.last().unwrap() == "0xa.AddObjectToArea(0x80, 1)");
    // The destructor: the repository first, then the area, the AI master, the module, a body bag's
    // client creature.
    p.is_body_bag = 1;
    l.body_bag_of = 0x33;
    let mut w = World { areas: vec![0xa], module: true, ..World::default() };
    let mut repo = Some(5);
    placeable::destroy(&mut p, &mut l, &mut w, &mut repo);
    let c = calls(&w);
    assert_eq!(c[0], "free PlaceableRepository");
    assert_eq!(&c[c.len() - 3..], ["GetModule", "RemoveObjectFromLookupTable(, 0x80)", "client body bag of 0x33"]);
    assert_eq!(repo, None);
}

// --- the AI updates --------------------------------------------------------------------------------------

/// An object's update: the world time, the heartbeat fields, the calls.
#[derive(Default)]
struct Upd {
    calls: Vec<String>,
    now: (u32, u32),
    last: (u32, u32),
    dead: bool,
    level: u8,
    pc_level: u8,
    animation: u32,
    trap: bool,
    shown: bool,
    faction: u32,
    player: Option<(u32, u32)>,
    reputation: i32,
    found: Vec<u32>,
}

impl Update for Upd {
    fn high_resolution_timer(&mut self) -> u64 {
        7
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.now
    }
    fn subtract(&mut self, a: (u32, u32), b: (u32, u32)) -> (u32, u32) {
        (a.0.wrapping_sub(b.0), a.1.wrapping_sub(b.1))
    }
    fn run_script(&mut self, slot: usize) {
        self.calls.push(format!("script {slot}"));
    }
    fn is_dead(&mut self) -> bool {
        self.calls.push("GetDead".into());
        self.dead
    }
    fn pc_level(&mut self) -> u8 {
        self.calls.push("G_PC_LEVEL".into());
        self.pc_level
    }
    fn update_effect_list(&mut self, _: (u32, u32)) {
        self.calls.push("UpdateEffectList".into());
    }
    fn run_actions(&mut self, now: (u32, u32), timer: u64) {
        self.calls.push(format!("RunActions({}, {}, {timer})", now.0, now.1));
    }
    fn animation(&mut self) -> u32 {
        self.animation
    }
    fn set_animation(&mut self, a: u32) {
        self.calls.push(format!("SetAnimation({a:#x})"));
        self.animation = a;
    }
    fn last_heartbeat(&mut self) -> (u32, u32) {
        self.last
    }
    fn set_last_heartbeat(&mut self, at: (u32, u32)) {
        self.last = at;
    }
    fn pc_level_at_spawn(&mut self) -> u8 {
        self.level
    }
    fn set_pc_level_at_spawn(&mut self, level: u8) {
        self.level = level;
    }
}

impl trigger::TrapSight for Upd {
    fn player_creature(&mut self) -> Option<(u32, u32)> {
        self.calls.push("player".into());
        self.player
    }
    fn reputation(&mut self, creature: u32) -> i32 {
        self.calls.push(format!("GetReputation({creature:#x})"));
        self.reputation
    }
    fn is_trap(&mut self) -> bool {
        self.trap
    }
    fn shown(&mut self) -> bool {
        self.shown
    }
    fn faction(&mut self) -> u32 {
        self.faction
    }
    fn found_by(&mut self, creature: u32) -> bool {
        self.found.contains(&creature)
    }
}

#[test]
fn a_door_beats_every_six_seconds_after_its_first_update() {
    // The first update (no heartbeat time yet) only stores the time.
    let mut u = Upd { now: (1, 6000), ..Upd::default() };
    door::ai_update(&mut u);
    assert_eq!(u.calls, ["UpdateEffectList", "RunActions(1, 6000, 7)"]);
    assert_eq!(u.last, (1, 6000));
    // 5999 ms on: nothing.
    u.now = (1, 11_999);
    u.calls.clear();
    door::ai_update(&mut u);
    assert_eq!(u.calls.len(), 2);
    // 6000 ms: GetDead, the level cached while 0, OnHeartbeat (slot 5).
    u.now = (1, 12_000);
    u.pc_level = 9;
    u.calls.clear();
    door::ai_update(&mut u);
    assert_eq!(u.calls, ["GetDead", "G_PC_LEVEL", "script 5", "UpdateEffectList", "RunActions(1, 12000, 7)"]);
    assert_eq!((u.level, u.last), (9, (1, 12_000)));
    // The level is cached once; a dead door doesn't beat but stores the time.
    u.now = (1, 18_000);
    u.calls.clear();
    door::ai_update(&mut u);
    assert_eq!(u.calls[..2], ["GetDead", "script 5"]);
    u.now = (1, 24_000);
    u.dead = true;
    u.calls.clear();
    door::ai_update(&mut u);
    assert_eq!(u.calls[0], "GetDead");
    assert_eq!(u.last, (1, 24_000));
}

#[test]
fn a_placeable_beats_at_once_then_every_six_seconds() {
    // Under 6 s with no heartbeat time: OnHeartbeat (slot 4) now, the time 1.
    let mut u = Upd { now: (3, 100), last: (3, 0), ..Upd::default() };
    placeable::ai_update(&mut u);
    assert_eq!(u.calls, ["GetDead", "script 4", "UpdateEffectList", "RunActions(3, 100, 7)"]);
    assert_eq!(u.last, (3, 1));
    // From then on every 6000 ms, with the level cached while 0.
    u.now = (3, 6001);
    u.pc_level = 4;
    u.calls.clear();
    placeable::ai_update(&mut u);
    assert_eq!(u.calls[..3], ["GetDead", "G_PC_LEVEL", "script 4"]);
    assert_eq!((u.last, u.level), ((3, 6001), 4));
    // A dead one under 6 s with no time: nothing, and the time stays 0.
    let mut u = Upd { now: (3, 100), dead: true, ..Upd::default() };
    placeable::ai_update(&mut u);
    assert_eq!((u.calls[0].as_str(), u.last), ("GetDead", (0, 0)));
}

#[test]
fn a_trigger_beats_and_shows_its_trap() {
    let mut u = Upd { now: (0, 6000), trap: true, animation: 0x279f, faction: 1, player: Some((0x10, 2)), reputation: 10, ..Upd::default() };
    trigger::ai_update(&mut u);
    // ScriptHeartbeat (slot 0) at 6000 ms; the player is of another faction, regarded below 90, and
    // hasn't found it: hidden (already), no SetAnimation.
    assert_eq!(u.calls, ["script 0", "player", "GetReputation(0x10)", "RunActions(0, 6000, 7)"]);
    // Found by the player: shown.
    u.found = vec![0x10];
    u.calls.clear();
    trigger::ai_update(&mut u);
    assert_eq!(u.calls, ["player", "GetReputation(0x10)", "SetAnimation(0x27a0)", "RunActions(0, 6000, 7)"]);
    // Of the player's faction: shown without asking GetReputation.
    let mut u = Upd { trap: true, faction: 2, player: Some((0x10, 2)), animation: 0x279f, last: (0, 1), now: (0, 2), ..Upd::default() };
    trigger::ai_update(&mut u);
    assert_eq!(u.calls, ["player", "SetAnimation(0x27a0)", "RunActions(0, 2, 7)"]);
    // set: shown whoever the player is; no player and not set: hidden.
    let mut u = Upd { trap: true, shown: true, animation: 0x279f, last: (0, 1), now: (0, 2), ..Upd::default() };
    trigger::ai_update(&mut u);
    assert_eq!(u.animation, 0x27a0);
    let mut u = Upd { trap: true, animation: 0x27a0, last: (0, 1), now: (0, 2), ..Upd::default() };
    trigger::ai_update(&mut u);
    assert_eq!(u.animation, 0x279f);
    // Not a trap: no sight at all.
    let mut u = Upd { last: (0, 1), now: (0, 2), ..Upd::default() };
    trigger::ai_update(&mut u);
    assert_eq!(u.calls, ["RunActions(0, 2, 7)"]);
}

// --- the helpers -----------------------------------------------------------------------------------------

#[test]
fn trap_and_unlock_dcs_follow_expected() {
    assert_eq!(trap_dc_byte(3, -5), 254);
    assert_eq!(trap_dc_byte(5, -5), 1);
    assert_eq!(trap_dc_byte(20, 5), 25);
    assert_eq!(trap_dc_byte(253, 5), 2);
    // : int arithmetic, at least 1, the low byte.
    assert_eq!(trap_dc_int(3, -5), 1);
    assert_eq!(trap_dc_int(253, 5), 258);
    let mut d = Door::new(ObjectId(1));
    d.trap_detect_dc = 253;
    assert_eq!(door::detect_dc(&d, 2), 2);
    d.disarm_dc = 3;
    assert_eq!(door::disarm_dc(&d, 0), 254);
    let mut t = Trigger::new(ObjectId(1));
    t.detect_dc_mod = 3;
    t.disarm_dc_mod = 30;
    assert_eq!((trigger::detect_dc(&t, 0), trigger::disarm_dc(&t, 2), trigger::disarm_dc(&t, 1)), (1, 35, 30));
    // / : a fixed DC (diff 4) above 0 (a door) or not negative (a
    // placeable); the bands' percentage only counts at 100.
    assert_eq!(unlock_dc(false, 5, 4, 0, 0, -5), 0);
    assert_eq!(unlock_dc(true, 5, 4, 0, 0, -5), 0);
    assert_eq!(unlock_dc(false, 6, 4, 0, 0, -5), 1);
    assert_eq!(unlock_dc(true, 4, 4, 0, 0, -5), 0);
    assert_eq!(unlock_dc(false, 30, 4, 0, 0, 5), 35);
    assert_eq!(unlock_dc(false, 0, 0, 0, 10, 0), 21);
    assert_eq!(unlock_dc(false, 0, 2, 0xfd, 10, 0), 18);
    assert_eq!(unlock_dc(false, 0, 3, 0, 10, 0), 38);
    assert_eq!(unlock_dc(false, 0, 9, 2, 10, 5), 28);
    let mut d = Door::new(ObjectId(1));
    d.open_lock_dc = 30;
    d.open_lock_diff = 4;
    assert_eq!((door::open_lock_dc(&d, 0), door::open_lock_dc(&d, 2)), (25, 35));
}

#[test]
fn the_trigger_bounds_cache_and_refill() {
    let mut t = Trigger::new(ObjectId(1));
    let mut l = trigger::TriggerLife::default();
    assert!(trigger::bounds(&t, &mut l).is_err(), "no points: point 0 is read through NULL");
    t.points = [[1.0f32, 1.0, 0.0], [f32::NAN, -3.0, 0.0], [4.0, 2.0, 0.0]].iter().map(|p| p.map(f32::to_bits)).collect();
    // min x, min y, max x, max y; the NaN x changes nothing.
    assert_eq!(trigger::bounds(&t, &mut l).unwrap(), [1.0, -3.0, 4.0, 2.0]);
    // Cached: later points don't change it until the cache collapses to a point.
    t.points.push([-9.0f32, 0.0, 0.0].map(f32::to_bits));
    assert_eq!(trigger::bounds(&t, &mut l).unwrap(), [1.0, -3.0, 4.0, 2.0]);
    l.bounds = [7.0f32, 7.0, 7.0, 7.0].map(f32::to_bits);
    assert_eq!(trigger::bounds(&t, &mut l).unwrap(), [-9.0, -3.0, 4.0, 2.0]);
}

#[test]
fn the_nearest_spot_inside_walks_a_five_by_five_grid() {
    let mut t = Trigger::new(ObjectId(1));
    t.points = [[0.0f32, 0.0, 0.0], [10.0, 10.0, 0.0]].iter().map(|p| p.map(f32::to_bits)).collect();
    let mut l = trigger::TriggerLife::default();
    let mut asked = Vec::new();
    let found = trigger::nearest_inside(&t, &mut l, [9.0, 1.0, 5.0], &mut |p| {
        asked.push(p);
        p[0] <= 6.0
    })
    .unwrap();
    // Steps of 2.0: 6 x 6 points; InTrigger is asked only for a nearer point, and of two as near
    // the first (y 0 before y 2) stays (`best > d2`).
    assert_eq!(found, Some([6.0, 0.0, 0.0]));
    assert!(asked.len() < 36 && asked[0] == [0.0, 0.0, 0.0]);
    // Nothing inside: None (the best stays 1e11, not below 1e10).
    let mut l = trigger::TriggerLife::default();
    assert_eq!(trigger::nearest_inside(&t, &mut l, [0.0; 3], &mut |_| false).unwrap(), None);
    // A flat box: the engine loops forever.
    t.points = [[0.0f32, 0.0, 0.0], [0.0, 10.0, 0.0]].iter().map(|p| p.map(f32::to_bits)).collect();
    let mut l = trigger::TriggerLife::default();
    assert!(trigger::nearest_inside(&t, &mut l, [0.0; 3], &mut |_| false).is_err());
}

#[test]
fn a_mine_square_takes_the_area_height_or_its_own() {
    struct S(Vec<String>);
    impl trigger::Square for S {
        fn height(&mut self, p: [f32; 3]) -> f32 {
            self.0.push(format!("height {p:?}"));
            if p[0] > 0.0 { 0.5 } else { 0.0 }
        }
        fn free(&mut self, what: Freed) {
            self.0.push(format!("free {what:?}"));
        }
    }
    let mut t = Trigger::new(ObjectId(1));
    t.object.position = [0.0f32, 0.0, 2.0].map(f32::to_bits);
    t.points = vec![[0; 3]];
    let mut s = S(Vec::new());
    trigger::place_square(&mut t, &mut s, 1.0, true);
    // The old points freed (the indices were not set); (-, +), (-, -), (+, -), (+, +); a height of
    // 0.0 is the trigger's own z.
    assert_eq!(s.0[0], "free TriggerPoints");
    assert_eq!(t.points.iter().map(|p| p.map(f32::from_bits)).collect::<Vec<_>>(), [[-1.0, 1.0, 2.0], [-1.0, -1.0, 2.0], [1.0, -1.0, 0.5], [1.0, 1.0, 0.5]]);
    assert_eq!(t.indices, [Some(0), Some(1), Some(2), Some(3)]);
    // Without an area: freed and empty.
    let mut s = S(Vec::new());
    trigger::place_square(&mut t, &mut s, 1.0, false);
    assert_eq!((s.0.len(), t.points.len()), (2, 0));
}

#[test]
fn opening_a_door_picks_the_side_and_runs_on_open() {
    struct D(Vec<String>, Option<[f32; 3]>, u32);
    impl door::Doors for D {
        fn object_position(&mut self, _: u32) -> Option<[f32; 3]> {
            self.1
        }
        fn is_door(&mut self, id: u32) -> bool {
            id == self.2
        }
        fn find_by_tag(&mut self, tag: &[u8]) -> u32 {
            self.0.push(format!("find {}", String::from_utf8_lossy(tag)));
            0x77
        }
        fn object_exists(&mut self, id: u32) -> bool {
            id == 0x77
        }
        fn is_door_object(&mut self, _: u32) -> bool {
            true
        }
        fn set_open_state(&mut self, id: u32, state: u8, keep: bool) {
            self.0.push(format!("{id:#x}.SetOpenState({state}, {keep})"));
        }
        fn run_script(&mut self, slot: usize) {
            self.0.push(format!("script {slot}"));
        }
    }
    let mut d = Door::new(ObjectId(1));
    d.object.orientation = [0.0f32, 1.0, 0.0].map(f32::to_bits);
    let mut l = door::DoorLife::default();
    // In front (dot > 0): state 1, animation 0x2742, the opener kept, OnOpen (slot 0).
    let mut e = D(Vec::new(), Some([0.0, 2.0, 0.0]), 0);
    door::open_door(&mut d, &mut l, &mut e, 0x42);
    assert_eq!((d.current_open_state, d.open_state, d.object.animation, l.last[2]), (1, 0, 0x2742, 0x42));
    assert_eq!(e.0, ["script 0"]);
    // Level with the door (dot 0) or no such opener: state 2.
    let mut e = D(Vec::new(), Some([3.0, 0.0, 0.0]), 0);
    door::open_door(&mut d, &mut l, &mut e, 0x42);
    assert_eq!(d.current_open_state, 2);
    // Linked (flags 2): the tag looked up and cached, the linked door opened the same way.
    d.linked_to_flags = 2;
    d.linked_to = b"other".to_vec();
    let mut e = D(Vec::new(), None, 0);
    door::open_door(&mut d, &mut l, &mut e, INV);
    assert_eq!(e.0, ["find other", "0x77.SetOpenState(2, true)", "script 0"]);
    assert_eq!(l.linked_door, 0x77);
    // Cached and a door now: no lookup.
    let mut e = D(Vec::new(), None, 0x77);
    assert_eq!(door::linked_door(&d, &mut l, &mut e), Some(0x77));
    assert!(e.0.is_empty());
}

#[test]
fn a_door_commits_its_state_and_clears_its_box() {
    struct C(Vec<String>);
    impl door::Commit for C {
        fn in_area(&mut self) -> bool {
            true
        }
        fn clear_box(&mut self, _: [f32; 3], _: [f32; 3], _: [f32; 3], closed: bool) {
            self.0.push(format!("clear closed={closed}"));
        }
    }
    let mut d = Door::new(ObjectId(1));
    let l = door::DoorLife::default();
    d.current_open_state = 1;
    let mut c = C(Vec::new());
    assert!(door::commit_open_state(&mut d, &l, &mut c));
    assert_eq!((d.open_state, c.0.clone()), (1, vec!["clear closed=false".to_string()]));
    // Back to closed: closed=true; to 3 (destroyed): no clearing.
    d.current_open_state = 0;
    door::commit_open_state(&mut d, &l, &mut c);
    d.current_open_state = 3;
    door::commit_open_state(&mut d, &l, &mut c);
    assert_eq!(c.0, ["clear closed=false", "clear closed=true"]);
    // Unchanged: nothing.
    assert!(!door::commit_open_state(&mut d, &l, &mut c));
}

#[test]
fn post_process_busts_a_static_door() {
    struct F(Vec<u8>, bool);
    impl door::Finish for F {
        fn apply_hardness(&mut self, h: u8) {
            self.0.push(h);
        }
        fn static_anim(&mut self, _: u8) -> Option<Vec<u8>> {
            self.1.then(|| b"BuStEd".to_vec())
        }
    }
    let mut d = Door::new(ObjectId(1));
    d.hardness = 4;
    d.is_static = 1;
    let mut f = F(Vec::new(), true);
    door::post_process(&mut d, &mut f);
    assert_eq!((f.0.as_slice(), d.object.animation), ([4u8].as_slice(), 0x27a9));
    // No visible model: state 3 kept, plot.
    let mut d = Door::new(ObjectId(1));
    d.visible_model = 0;
    door::post_process(&mut d, &mut F(Vec::new(), false));
    assert_eq!((d.current_open_state, d.open_state, d.object.plot, d.object.animation), (3, 0, 1, 0x2758));
}

#[test]
fn the_placeable_helpers_follow_expected() {
    struct G(bool);
    impl placeable::Light for G {
        fn light_color_found(&mut self, _: u32) -> bool {
            self.0
        }
    }
    let mut p = Placeable::new(ObjectId(1));
    // : only a change, and only with a LightColor.
    placeable::set_light(&mut p, &mut G(false), 0);
    assert_eq!((p.light_on, p.light_changed), (1, 0));
    placeable::set_light(&mut p, &mut G(true), 0);
    assert_eq!((p.light_on, p.light_changed), (0, 1));
    assert_eq!((placeable::light_is_on(&p, &mut G(false)), placeable::light_is_on(&p, &mut G(true))), (0, 0));
    // : no object with the id, another area, an object that isn't a CSWSObject.
    struct C(placeable::Target, Vec<String>);
    impl placeable::Cast for C {
        fn target(&mut self, _: u32) -> placeable::Target {
            self.0
        }
        fn own_area(&mut self) -> Option<u32> {
            Some(0xa)
        }
        fn add_cast_action(&mut self, spell: u32, metamagic: u32, target: u32, at: [f32; 3], word: u32) {
            self.1.push(format!("cast {spell} {metamagic} {target:#x} {at:?} {word:#x}"));
        }
    }
    let mut c = C(placeable::Target::None, Vec::new());
    assert_eq!(placeable::cast_spell(&mut c, 5, 0, [1.0; 3], 9, false, 3), 0);
    let mut c = C(placeable::Target::Object { area: Some(0xb), position: [2.0; 3] }, Vec::new());
    assert_eq!(placeable::cast_spell(&mut c, 5, 0, [1.0; 3], 9, false, 3), 0);
    let mut c = C(placeable::Target::Object { area: Some(0xa), position: [2.0; 3] }, Vec::new());
    assert_eq!(placeable::cast_spell(&mut c, 5, 1, [1.0; 3], 9, true, 3), 1);
    assert_eq!(c.1, ["cast 5 1 0x9 [2.0, 2.0, 2.0] 0x80000003"]);
    let mut c = C(placeable::Target::NotObject, Vec::new());
    placeable::cast_spell(&mut c, 5, 0, [1.0; 3], 9, false, 0);
    assert_eq!(c.1, ["cast 5 0 0x9 [1.0, 1.0, 1.0] 0x0"]);
    // ClosePlaceableForAllPlayers: players with a game object whose open object is this one.
    struct P(Vec<u32>);
    impl placeable::Players for P {
        fn players(&mut self) -> Vec<Option<(Option<u32>, u32)>> {
            vec![None, Some((None, 1)), Some((Some(0x10), 1)), Some((Some(0x11), 2))]
        }
        fn close_inventory(&mut self, creature: u32) {
            self.0.push(creature);
        }
    }
    let mut ps = P(Vec::new());
    placeable::close_for_all_players(1, &mut ps);
    assert_eq!(ps.0, [0x10]);
    // OnEndDialog: OnEndDialogue (slot 15), then cleared; DoDamage nothing while plot.
    let mut l = placeable::PlaceableLife { in_dialog: 1, ..Default::default() };
    let mut ran = None;
    placeable::on_end_dialog(&mut l, |s| ran = Some(s));
    assert_eq!((ran, l.in_dialog), (Some(15), 0));
    p.object.plot = 1;
    let mut hit = None;
    placeable::do_damage(&p, 3, |a| hit = Some(a));
    assert_eq!(hit, None);
    // GetEffectSpellId / SetEffectSpellId.
    assert_eq!(placeable::effect_spell_id(&l), 0xffff_ffff);
    placeable::set_effect_spell_id(&mut l, 12);
    assert_eq!(placeable::effect_spell_id(&l), 12);
}

#[test]
fn templates_answer_as_each_class_does() {
    struct T(Option<bool>, u32, Vec<String>);
    impl Template for T {
        fn open(&mut self, restype: u16, label: &[u8; 4], _: &[u8; 16]) -> Option<bool> {
            self.2.push(format!("open {restype:#x} {}", String::from_utf8_lossy(label)));
            self.0
        }
        fn load(&mut self) -> u32 {
            self.2.push("load".into());
            self.1
        }
        fn close(&mut self) {
            self.2.push("close".into());
        }
    }
    let r = [0u8; 16];
    // A door's and a trigger's answer is their loader's; a placeable's is 1.
    let mut t = T(Some(true), 0, Vec::new());
    assert_eq!(door::load_from_template(&mut t, &r), Ok(0));
    assert_eq!(t.2, ["open 0x7fa UTD ", "load", "close"]);
    assert_eq!(trigger::load_from_template(&mut T(Some(true), 0, Vec::new()), &r), Ok(0));
    assert_eq!(placeable::load_from_template(&mut T(Some(true), 0, Vec::new()), &r), Ok(1));
    // Not there: closed, 0, no load.
    let mut t = T(Some(false), 1, Vec::new());
    assert_eq!(placeable::load_from_template(&mut t, &r), Ok(0));
    assert_eq!(t.2, ["open 0x7fc UTP ", "close"]);
    // Allocation failure returns Err.
    assert!(placeable::load_from_template(&mut T(None, 1, Vec::new()), &r).is_err());
}

#[test]
fn the_door_box_merges_like_the_x87_compares() {
    let d = Door::new(ObjectId(1));
    // Closed walkmesh (i == 0) succeeds and merges with valid open walkmesh (i == 2) while skipping empty i == 1.
    let mut w = World { mesh_boxes: vec![(1, [1.0, 1.0, 1.0], [2.0, 2.0, 2.0]), (0, [9.0; 3], [9.0; 3]), (1, [0.5, 3.0, f32::NAN], [3.0, 1.0, f32::NAN])], ..World::default() };
    let (min, max, closed_ok) = door::mesh_bounding_box(&d, &mut w, [0.0; 3]).unwrap();
    assert_eq!((min[..2].to_vec(), max[..2].to_vec(), closed_ok), (vec![0.5, 1.0], vec![3.0, 2.0], true));
    assert_eq!((min[2], max[2]), (1.0, 2.0));
}
