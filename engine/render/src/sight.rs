//! The client's line of sight and the hit check's ignore list, as the engine runs them:

use tsl_walkmesh::HitReport;

use crate::aur_math::V3;
use crate::hit_check::HitInfo;

/// The eye's height above the looker's position.
pub const EYE: f64 = 1.5;

/// The record's ignore list (CHitInfo : a CExoArrayList<int> of Gobs; the count
/// the capacity).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IgnoreList {
    pub items: Vec<u32>,
    pub capacity: u32,
}

impl IgnoreList {
    /// (CExoArrayList<int>::Add): a full list grows to twice its capacity
    /// or to 16 from none; the value appended (no test for one already there).
    pub fn add(&mut self, value: u32) {
        if self.items.len() as u32 == self.capacity {
            self.capacity = if self.capacity != 0 { self.capacity << 1 } else { 0x10 };
        }
        self.items.push(value);
    }
}

/// The scene's own hit record with its ignore list.
#[derive(Clone, Debug, PartialEq)]
pub struct SightRecord {
    pub info: HitInfo,
    pub ignore: IgnoreList,
}

impl Default for SightRecord {
    /// As the static initializer at leaves it: CHitInfo(0, 0xbfffffff, 0).
    fn default() -> SightRecord {
        SightRecord { info: HitInfo::new(0, crate::scene_hits::MATERIALS, 0), ignore: IgnoreList::default() }
    }
}

/// What asks.
pub trait TraceHost {
    /// The client app's server app: 0 for none.
    fn server_app(&self) -> u32;
    /// CServerExoApp::GetModule.
    fn module(&mut self, app: u32) -> u32;
    /// CSWSModule::GetArea.
    fn module_area(&mut self, module: u32) -> u32;
    fn room(&mut self, area: u32, i: i32) -> u32;
    fn room_trace(&mut self, room: u32, from: V3, to: V3, report: &mut HitReport) -> bool;
    fn flag_622c(&self) -> u32;
    fn set_flag_622c(&mut self, value: u32);
    fn scene_segment(&mut self, scene: u32, from: V3, to: V3, record: &mut SightRecord) -> u32;
}

pub trait SightHost: TraceHost {
    /// An object's position.
    fn position(&self, object: u32) -> V3;
    fn scene_of(&self, creature: u32) -> u32;
    /// The object's dispatch table : the height it is seen at (return value).
    fn see_height(&mut self, object: u32) -> f64;
    /// The object's dispatch table (part, 1): the model, 0 for none.
    fn model(&mut self, object: u32, part: u8) -> u32;
    /// The Gob's dispatch table : the object behind it, 0 for none.
    fn gob_object(&mut self, gob: u32) -> u32;
    /// The object's dispatch table cast at `slot` (0x14 door, 0x4c placeable).
    fn cast(&mut self, object: u32, slot: u32) -> u32;
    /// CSWCDoor::GetServerDoor.
    fn server_door(&mut self, door: u32) -> u32;
    /// The server door's OpenState.
    fn open_state(&self, server: u32) -> u8;
}

/// : 0 nothing in the way, 1 a room (the server's walkmesh
/// or the scene's rooms), 2 a Gob.
pub fn trace(h: &mut impl TraceHost, scene: u32, from: V3, to: V3, record: &mut SightRecord) -> u32 {
    let app = h.server_app();
    let mut report = HitReport::new();
    let mut answer = 0;
    let mut to = to;
    if app != 0 {
        let module = h.module(app);
        if module != 0 {
            let area = h.module_area(module);
            if area != 0 {
                let mut i = 0;
                while h.room(area, i) != 0 {
                    report.found = 0;
                    report.bit = 0;
                    report.point = [0.0; 3];
                    let room = h.room(area, i);
                    if h.room_trace(room, from, to, &mut report) {
                        answer = 1;
                        to = report.point;
                    }
                    i += 1;
                }
            }
        }
    }
    let kept = h.flag_622c();
    h.set_flag_622c(0);
    let kind = h.scene_segment(scene, from, to, record);
    if kind != 0 {
        answer = kind;
    }
    h.set_flag_622c(kept);
    answer
}

/// on `looker`: whether the looker sees the target (see the module's notes).
pub fn line_of_sight(h: &mut impl SightHost, looker: u32, target: u32, record: &mut SightRecord) -> bool {
    if target == 0 {
        return false;
    }
    let p = h.position(looker);
    let eye = [p[0], p[1], (f64::from(p[2]) + EYE) as f32];
    let t = h.position(target);
    let height = h.see_height(target);
    let at = [t[0], t[1], (height + f64::from(t[2])) as f32];
    record.info.clear_output();
    record.info.camera = 1;
    record.ignore.items.clear();
    let m = h.model(looker, 0xff);
    record.ignore.add(m);
    let m = h.model(looker, 0xfe);
    if m != 0 {
        record.ignore.add(m);
    }
    let m = h.model(target, 0xff);
    record.ignore.add(m);
    let m = h.model(target, 0xfe);
    if m != 0 {
        record.ignore.add(m);
    }
    let mut kind = 0;
    let mut again = true;
    while again {
        again = false;
        record.info.clear_output();
        let scene = h.scene_of(looker);
        kind = trace(h, scene, eye, at, record);
        if kind != 2 {
            continue;
        }
        let object = h.gob_object(record.info.gob);
        if object == 0 {
            kind = 1;
        } else if h.cast(object, 0x14) != 0 {
            let door = h.cast(object, 0x14);
            let server = h.server_door(door);
            if server != 0 && h.open_state(server) == 0 {
                kind = 1;
            } else {
                let door = h.cast(object, 0x14);
                let m = h.model(door, 0xff);
                record.ignore.add(m);
                again = true;
            }
        } else if h.cast(object, 0x4c) != 0 {
            let placeable = h.cast(object, 0x4c);
            let m = h.model(placeable, 0xff);
            record.ignore.add(m);
            again = true;
        }
    }
    kind != 1
}

/// What SetHitcheckIgnoreList asks.
pub trait IgnoreHost {
    fn game_object(&mut self, id: u32) -> u32;
    /// The object's dispatch table slot `slot` with no arguments ( the owner, the creature cast
    /// the item cast).
    fn vcall(&mut self, object: u32, slot: u32) -> u32;
    /// The object's dispatch table (part, 1).
    fn model(&mut self, object: u32, part: u8) -> u32;
    /// The client creature's and that.
    fn creature_record(&self, creature: u32) -> u32;
    fn record_item(&self, record: u32) -> u32;
    /// CClientExoApp::GetItemByGameObjectID.
    fn item_by_id(&mut self, id: u32) -> u32;
    fn item_model(&mut self, item: u32, part: u8) -> u32;
    /// CSWCCreature::GetEquippedItemID.
    fn equipped_item_id(&mut self, creature: u32, slot: u32) -> u32;
    fn item_base_id(&self, item: u32) -> u32;
    fn base_item(&mut self, base: u32) -> u32;
    /// The area's Gob list, None without an area.
    fn area_gobs(&self) -> Option<Vec<u32>>;
}

/// SetHitcheckIgnoreList(list) over the client's ignore list `ids` (each node's data:
/// None for a null pointer).
pub fn set_ignore_list(h: &mut impl IgnoreHost, ids: &[Option<u32>], list: &mut IgnoreList) {
    for id in ids {
        let Some(id) = *id else { continue };
        let object = h.game_object(id);
        if object == 0 {
            continue;
        }
        let owner = h.vcall(object, 0xc);
        if owner == 0 {
            continue;
        }
        let creature = h.vcall(owner, 0x2c);
        let _item = h.vcall(owner, 0x34);
        if h.model(owner, 0xff) != 0 {
            let m = h.model(owner, 0xff);
            list.add(m);
        }
        if creature == 0 {
            continue;
        }
        let record = h.creature_record(creature);
        if record != 0 {
            let item = h.item_by_id(h.record_item(record));
            if item != 0 && h.item_model(item, 0xff) != 0 {
                let m = h.item_model(item, 0xff);
                list.add(m);
            }
            if h.model(creature, 0xfe) != 0 {
                let m = h.model(creature, 0xfe);
                list.add(m);
            }
            if h.record_item(record) == crate::hud_builders::INVALID {
                if h.model(creature, 0xfe) != 0 {
                    let m = h.model(creature, 0xfe);
                    list.add(m);
                }
            } else {
                let item = h.item_by_id(h.record_item(record));
                if item != 0 && h.item_model(item, 0xff) != 0 {
                    let m = h.item_model(item, 0xff);
                    list.add(m);
                }
            }
        }
        let id = h.equipped_item_id(creature, 0x10);
        let item = h.item_by_id(id);
        if item != 0 {
            let _base = h.base_item(h.item_base_id(item));
            if h.item_model(item, 0xff) != 0 {
                let m = h.item_model(item, 0xff);
                list.add(m);
            }
        }
        let id = h.equipped_item_id(creature, 0x20);
        let item = h.item_by_id(id);
        if item != 0 && h.item_model(item, 0xff) != 0 {
            let m = h.item_model(item, 0xff);
            list.add(m);
        }
    }
    if let Some(gobs) = h.area_gobs() {
        for g in gobs {
            if g != 0 {
                list.add(g);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct T {
        log: Vec<String>,
        rooms: Vec<Option<V3>>,
        /// Scripted answers of the scene's test, each with the Gob it holds.
        scene: Vec<(u32, u32)>,
        flag: u32,
        /// Gob → object, object → (door cast, placeable cast), door → open state.
        objects: Vec<(u32, u32)>,
        doors: Vec<(u32, u32, Option<u8>)>,
        placeables: Vec<u32>,
    }

    impl TraceHost for T {
        fn server_app(&self) -> u32 {
            1
        }
        fn module(&mut self, _: u32) -> u32 {
            self.log.push("GetModule".into());
            2
        }
        fn module_area(&mut self, _: u32) -> u32 {
            self.log.push("GetArea".into());
            3
        }
        fn room(&mut self, _: u32, i: i32) -> u32 {
            if (i as usize) < self.rooms.len() { 0x10 + i as u32 } else { 0 }
        }
        fn room_trace(&mut self, room: u32, from: V3, to: V3, report: &mut HitReport) -> bool {
            self.log.push(format!("room {room:#x} {from:?} {to:?} face {}", report.face));
            match self.rooms[(room - 0x10) as usize] {
                Some(p) => {
                    report.found = 1;
                    report.face = 7;
                    report.point = p;
                    true
                }
                None => false,
            }
        }
        fn flag_622c(&self) -> u32 {
            self.flag
        }
        fn set_flag_622c(&mut self, v: u32) {
            self.flag = v;
        }
        fn scene_segment(&mut self, _: u32, from: V3, to: V3, record: &mut SightRecord) -> u32 {
            self.log.push(format!("scene {from:?} {to:?} flag {} ignore {:?}", self.flag, record.ignore.items));
            let (kind, gob) = if self.scene.is_empty() { (0, 0) } else { self.scene.remove(0) };
            record.info.kind = kind;
            record.info.gob = gob;
            kind
        }
    }

    impl SightHost for T {
        fn position(&self, o: u32) -> V3 {
            [o as f32, 0.0, 0.1]
        }
        fn scene_of(&self, _: u32) -> u32 {
            0x188
        }
        fn see_height(&mut self, _: u32) -> f64 {
            self.log.push("internal".into());
            1.25
        }
        fn model(&mut self, object: u32, part: u8) -> u32 {
            if part == 0xff { object + 0x100 } else { 0 }
        }
        fn gob_object(&mut self, gob: u32) -> u32 {
            self.objects.iter().find(|o| o.0 == gob).map_or(0, |o| o.1)
        }
        fn cast(&mut self, object: u32, slot: u32) -> u32 {
            match slot {
                0x14 => self.doors.iter().find(|d| d.0 == object).map_or(0, |d| d.1),
                _ => u32::from(self.placeables.contains(&object)) * object,
            }
        }
        fn server_door(&mut self, door: u32) -> u32 {
            self.doors.iter().find(|d| d.1 == door).and_then(|d| d.2).map_or(0, |_| door + 1)
        }
        fn open_state(&self, server: u32) -> u8 {
            self.doors.iter().find(|d| d.1 + 1 == server).and_then(|d| d.2).unwrap_or(0)
        }
    }

    /// : every room traced with the segment as the earlier ones shortened it, one
    /// report whose face carries over; the scene's answer over the rooms'; cleared
    /// around the scene's test.
    #[test]
    fn the_trace() {
        let mut h = T { rooms: vec![None, Some([1.0, 0.0, 0.5]), None], flag: 9, ..Default::default() };
        let mut r = SightRecord::default();
        let got = trace(&mut h, 0x188, [0.0; 3], [5.0, 0.0, 0.5], &mut r);
        assert_eq!(got, 1);
        assert_eq!(h.log[2], "room 0x10 [0.0, 0.0, 0.0] [5.0, 0.0, 0.5] face -1");
        assert_eq!(h.log[4], "room 0x12 [0.0, 0.0, 0.0] [1.0, 0.0, 0.5] face 7");
        assert_eq!(h.log[5], "scene [0.0, 0.0, 0.0] [1.0, 0.0, 0.5] flag 0 ignore []");
        assert_eq!(h.flag, 9);
        h.scene = vec![(2, 0x44)];
        assert_eq!(trace(&mut h, 0x188, [0.0; 3], [5.0, 0.0, 0.5], &mut r), 2);
    }

    /// : the eye 1.5 up and the target's, the models on the list, an open
    /// door and a placeable looked past (each a retry), a shut door blocking, a Gob with no object
    /// blocking, a creature's Gob seen.
    #[test]
    fn the_line_of_sight() {
        let mut h = T { rooms: vec![None], ..Default::default() };
        let mut r = SightRecord::default();
        r.ignore.items = vec![1, 2, 3];
        r.ignore.capacity = 0x10;
        assert!(line_of_sight(&mut h, 5, 6, &mut r));
        assert_eq!(r.ignore.items, vec![0x105, 0x106]);
        assert_eq!(r.info.camera, 1);
        let eye = (f64::from(0.1f32) + 1.5) as f32;
        let at = (1.25 + f64::from(0.1f32)) as f32;
        assert!(h.log.iter().any(|l| *l == format!("scene [5.0, 0.0, {eye:?}] [6.0, 0.0, {at:?}] flag 0 ignore [261, 262]")));
        // An open door, then a placeable, then nothing: seen after two retries.
        let mut h = T { rooms: vec![], scene: vec![(2, 0x50), (2, 0x60), (0, 0)], objects: vec![(0x50, 0x51), (0x60, 0x61)], doors: vec![(0x51, 0x52, Some(1))], placeables: vec![0x61], ..Default::default() };
        let mut r = SightRecord::default();
        assert!(line_of_sight(&mut h, 5, 6, &mut r));
        assert_eq!(r.ignore.items, vec![0x105, 0x106, 0x152, 0x161]);
        // A shut door blocks; a door without a server door is looked past.
        let mut h = T { scene: vec![(2, 0x50)], objects: vec![(0x50, 0x51)], doors: vec![(0x51, 0x52, Some(0))], ..Default::default() };
        assert!(!line_of_sight(&mut h, 5, 6, &mut SightRecord::default()));
        let mut h = T { scene: vec![(2, 0x50), (0, 0)], objects: vec![(0x50, 0x51)], doors: vec![(0x51, 0x52, None)], ..Default::default() };
        assert!(line_of_sight(&mut h, 5, 6, &mut SightRecord::default()));
        // No object behind the Gob: blocked; another object (a creature): seen.
        let mut h = T { scene: vec![(2, 0x50)], ..Default::default() };
        assert!(!line_of_sight(&mut h, 5, 6, &mut SightRecord::default()));
        let mut h = T { scene: vec![(2, 0x50)], objects: vec![(0x50, 0x70)], ..Default::default() };
        assert!(line_of_sight(&mut h, 5, 6, &mut SightRecord::default()));
        // A room: blocked; no target: false.
        let mut h = T { scene: vec![(1, 0)], ..Default::default() };
        assert!(!line_of_sight(&mut h, 5, 6, &mut SightRecord::default()));
        assert!(!line_of_sight(&mut T::default(), 5, 0, &mut SightRecord::default()));
    }

    /// : 16 from none, then doubling; no duplicate test.
    #[test]
    fn the_list_grows() {
        let mut l = IgnoreList::default();
        for i in 0..17 {
            l.add(i % 2);
        }
        assert_eq!((l.items.len(), l.capacity), (17, 0x20));
        let mut l = IgnoreList { items: vec![], capacity: 3 };
        l.add(1);
        assert_eq!(l.capacity, 3);
    }

    struct I {
        log: Vec<String>,
        record: u32,
        record_item: u32,
    }

    impl IgnoreHost for I {
        fn game_object(&mut self, id: u32) -> u32 {
            self.log.push(format!("GetGameObject {id:#x}"));
            if id == 0 { 0 } else { id + 0x1000 }
        }
        fn vcall(&mut self, object: u32, slot: u32) -> u32 {
            self.log.push(format!("{object:#x}+{slot:#x}"));
            match slot {
                0xc => object + 0x1000,
                0x2c => object,
                _ => 0,
            }
        }
        fn model(&mut self, object: u32, part: u8) -> u32 {
            self.log.push(format!("{object:#x} model {part:#x}"));
            object + u32::from(part)
        }
        fn creature_record(&self, _: u32) -> u32 {
            self.record
        }
        fn record_item(&self, _: u32) -> u32 {
            self.record_item
        }
        fn item_by_id(&mut self, id: u32) -> u32 {
            self.log.push(format!("GetItemByGameObjectID {id:#x}"));
            if id == crate::hud_builders::INVALID { 0 } else { id }
        }
        fn item_model(&mut self, item: u32, part: u8) -> u32 {
            self.log.push(format!("item {item:#x} model {part:#x}"));
            item + u32::from(part)
        }
        fn equipped_item_id(&mut self, _: u32, slot: u32) -> u32 {
            self.log.push(format!("GetEquippedItemID {slot:#x}"));
            if slot == 0x10 { 0x500 } else { crate::hud_builders::INVALID }
        }
        fn item_base_id(&self, _: u32) -> u32 {
            4
        }
        fn base_item(&mut self, b: u32) -> u32 {
            self.log.push(format!("GetBaseItem {b}"));
            0
        }
        fn area_gobs(&self) -> Option<Vec<u32>> {
            Some(vec![0x900, 0, 0x901])
        }
    }

    /// SetHitcheckIgnoreList: the owner's model, the creature's record item, its 0xfe (twice for
    /// an invalid record item), the right hand's and left hand's items, the area's Gobs.
    #[test]
    fn the_ignore_list() {
        let mut h = I { log: Vec::new(), record: 0x40, record_item: crate::hud_builders::INVALID };
        let mut l = IgnoreList::default();
        set_ignore_list(&mut h, &[None, Some(0x10)], &mut l);
        assert_eq!(l.items, vec![0x210f, 0x210e, 0x210e, 0x5ff, 0x900, 0x901]);
        assert_eq!(h.log[..6], ["GetGameObject 0x10", "0x1010+0xc", "0x2010+0x2c", "0x2010+0x34", "0x2010 model 0xff", "0x2010 model 0xff"]);
        let mut h = I { log: Vec::new(), record: 0x40, record_item: 0x600 };
        let mut l = IgnoreList::default();
        set_ignore_list(&mut h, &[Some(0x10)], &mut l);
        assert_eq!(l.items, vec![0x210f, 0x6ff, 0x210e, 0x6ff, 0x5ff, 0x900, 0x901]);
    }
}
