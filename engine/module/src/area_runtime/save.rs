//! The area's side of SaveGIT: the ten list savers, SaveMaps and SavePlaceableCameras.
//!
//! - creatures (SaveCreatures also asks for the party table first, unused): a creature in the
//! player's party or with an owner it follows is skipped; SaveCreature
//! writes the object state itself (no SaveObjectState after it)
//! - placeables (SavePlaceables): a corpse is skipped.

/// The ten lists in SaveGIT's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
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

pub const LISTS: [List; 10] = [
    List::Creatures,
    List::Items,
    List::Doors,
    List::Triggers,
    List::Encounters,
    List::Waypoints,
    List::Sounds,
    List::Placeables,
    List::Stores,
    List::AreaEffects,
];

/// A saver's facts: its address, label, element struct id, cast slot, the object saver it calls
/// (address and name) and whether SaveObjectState follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saver {
    pub address: usize,
    pub name: &'static str,
    pub label: &'static str,
    pub struct_id: u32,
    pub cast: usize,
    pub saver: (usize, &'static str),
    pub object_state: bool,
}

impl List {
    pub fn saver(self) -> Saver {
        let s = |address, name, label, struct_id, cast, saver, object_state| Saver { address, name, label, struct_id, cast, saver, object_state };
        match self {
            List::Creatures => s(0x0052_a600, "CSWSArea::SaveCreatures", "Creature List", 4, 0x30, (0x0057_4500, "CSWSCreature::SaveCreature"), false),
            List::Items => s(0x0052_a730, "CSWSArea::SaveItems", "List", 0, 0x38, (0x0060_2dd0, "CSWSItem::SaveItem"), true),
            List::Doors => s(0x0052_a840, "CSWSArea::SaveDoors", "Door List", 8, 0x18, (0x0061_bfe0, "CSWSDoor::SaveDoor"), true),
            List::Triggers => s(0x0052_a950, "CSWSArea::SaveTriggers", "TriggerList", 1, 0x40, (0x0062_1ba0, "CSWSTrigger::SaveTrigger"), true),
            List::Encounters => s(0x0052_aa60, "CSWSArea::SaveEncounters", "Encounter List", 7, 0x5c, (0x0062_72c0, "CSWSEncounter::SaveEncounter"), true),
            List::Waypoints => s(0x0052_ab70, "CSWSArea::SaveWaypoints", "WaypointList", 5, 0x58, (0x0062_9040, "CSWSWaypoint::SaveWaypoint"), true),
            List::Sounds => s(0x0052_ac80, "CSWSArea::SaveSounds", "SoundList", 6, 0x68, (0x0062_9eb0, "CSWSSoundObject::Save"), true),
            List::Placeables => s(0x0052_ad90, "CSWSArea::SavePlaceables", "Placeable List", 9, 0x48, (0x005f_18c0, "CSWSPlaceable::SavePlaceable"), true),
            List::Stores => s(0x0052_aeb0, "CSWSArea::SaveStores", "StoreList", 0xb, 0x64, (0x0062_b5f0, "CSWSStore::SaveStore"), true),
            List::AreaEffects => s(0x0052_afc0, "CSWSArea::SaveAreaEffects", "AreaEffectList", 0xd, 0x50, (0x0062_dec0, "CSWSAreaOfEffectObject::SaveEffect"), true),
        }
    }

    /// The offset of the id the saver writes, from the cast's pointer.
    pub fn id_offset(self) -> usize {
        if self == List::Items { 0x14 } else { 4 }
    }
}

/// What a list saver asks of the server and the GFF.
pub trait SaveList {
    /// A list element (CResStruct).
    type Element: Copy;
    /// CResGFF::AddList(top, label).
    fn add_list(&mut self, label: &str);
    /// CGameObjectArray::GetGameObject(id) answering OK.
    fn found(&mut self, id: u32) -> bool;
    /// The cast object's id.
    fn object_id(&mut self, list: List, id: u32) -> u32;
    fn creature_party(&mut self, id: u32) -> (u32, u32);
    /// A placeable's (a corpse).
    fn placeable_corpse(&mut self, id: u32) -> u32;
    /// CResGFF::AddListElement(list, struct id).
    fn add_element(&mut self, struct_id: u32) -> Self::Element;
    /// WriteFieldDWORD(e, value, "ObjectId").
    fn write_object_id(&mut self, e: Self::Element, value: u32);
    /// The object's saver (gff, e).
    fn save(&mut self, list: List, id: u32, e: Self::Element);
    /// CSWSObject::SaveObjectState(gff, e) on the cast's CSWSObject.
    fn save_object_state(&mut self, list: List, id: u32, e: Self::Element);
}

/// A list saver (SaveCreatures ... SaveAreaEffects) over the ids SaveGIT filed into it.
pub fn save_list<H: SaveList + ?Sized>(h: &mut H, list: List, ids: &[u32]) {
    let saver = list.saver();
    h.add_list(saver.label);
    for &id in ids {
        if !h.found(id) {
            continue;
        }
        match list {
            List::Creatures => {
                let (party, owner) = h.creature_party(id);
                if party != 0 || owner != 0 {
                    continue;
                }
            }
            List::Placeables if h.placeable_corpse(id) != 0 => continue,
            _ => {}
        }
        let e = h.add_element(saver.struct_id);
        let object_id = h.object_id(list, id);
        h.write_object_id(e, object_id);
        h.save(list, id, e);
        if saver.object_state {
            h.save_object_state(list, id, e);
        }
    }
}

/// What SaveMaps asks of the module's map and the GFF.
pub trait SaveMaps {
    /// CServerExoApp::GetModule answering one, its set and that map's +4 not 0.
    fn module_map_has_data(&mut self) -> bool;
    /// CSWSAreaMap::GetMapData(&count, &x, &y): (count, x, y) and the data's address.
    fn map_data(&mut self) -> (u32, u32, u32, u32);
    /// AddStructToStruct(top, "AreaMap", 0x65).
    fn add_map_struct(&mut self);
    /// WriteFieldINT / WriteFieldDWORD / WriteFieldVOID on it.
    fn write_int(&mut self, label: &str, v: u32);
    fn write_dword(&mut self, label: &str, v: u32);
    fn write_data(&mut self, data: u32, size: u32);
}

/// SaveMaps(gff, top).
pub fn save_maps<H: SaveMaps + ?Sized>(h: &mut H) {
    if !h.module_map_has_data() {
        return;
    }
    let (count, x, y, data) = h.map_data();
    h.add_map_struct();
    h.write_int("AreaMapResX", x);
    h.write_int("AreaMapResY", y);
    let size = count.wrapping_shl(2);
    h.write_dword("AreaMapDataSize", size);
    h.write_data(data, size);
}

/// A placeable camera as the in-game GUI holds it (+0 id, +4 position, orientation
/// pitch, height, field of view, mic range; float bits).
pub type Camera = super::load::Camera;

/// What SavePlaceableCameras asks of the in-game GUI and the GFF.
pub trait SaveCameras {
    type Element: Copy;
    /// AddList(top, "CameraList").
    fn add_list(&mut self);
    /// The in-game GUI's camera count, read each turn.
    fn camera_count(&mut self) -> i32;
    /// CGuiInGame::GetPlaceableCamera(i): None for a null.
    fn camera(&mut self, i: i32) -> Option<Camera>;
    /// AddListElement(list, 0xe).
    fn add_element(&mut self) -> Self::Element;
    /// The element's fields in the saver's order.
    fn write_camera(&mut self, e: Self::Element, camera: Camera);
}

/// SavePlaceableCameras(gff, top).
pub fn save_placeable_cameras<H: SaveCameras + ?Sized>(h: &mut H) {
    h.add_list();
    let mut i = 0;
    while i < h.camera_count() {
        if let Some(camera) = h.camera(i) {
            let e = h.add_element();
            h.write_camera(e, camera);
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Gff {
        missing: Vec<u32>,
        party: HashMap<u32, (u32, u32)>,
        corpses: Vec<u32>,
        calls: Vec<String>,
        elements: u32,
    }

    impl SaveList for Gff {
        type Element = u32;
        fn add_list(&mut self, label: &str) {
            self.calls.push(format!("list {label}"));
        }
        fn found(&mut self, id: u32) -> bool {
            !self.missing.contains(&id)
        }
        fn object_id(&mut self, list: List, id: u32) -> u32 {
            if list == List::Items { id + 0x1000 } else { id }
        }
        fn creature_party(&mut self, id: u32) -> (u32, u32) {
            self.party.get(&id).copied().unwrap_or((0, 0))
        }
        fn placeable_corpse(&mut self, id: u32) -> u32 {
            self.corpses.contains(&id) as u32
        }
        fn add_element(&mut self, struct_id: u32) -> u32 {
            self.elements += 1;
            self.calls.push(format!("element {struct_id}"));
            self.elements
        }
        fn write_object_id(&mut self, e: u32, v: u32) {
            self.calls.push(format!("{e}: ObjectId {v:#x}"));
        }
        fn save(&mut self, list: List, id: u32, e: u32) {
            self.calls.push(format!("{e}: {} {id:#x}", list.saver().saver.1));
        }
        fn save_object_state(&mut self, _: List, _: u32, e: u32) {
            self.calls.push(format!("{e}: state"));
        }
    }

    #[test]
    fn the_savers_skip_what_their_kind_skips_and_creatures_save_their_own_state() {
        let mut g = Gff { missing: vec![3], party: HashMap::from([(2, (1, 0)), (4, (0, 1))]), ..Gff::default() };
        save_list(&mut g, List::Creatures, &[1, 2, 3, 4, 5]);
        assert_eq!(
            g.calls,
            ["list Creature List", "element 4", "1: ObjectId 0x1", "1: CSWSCreature::SaveCreature 0x1", "element 4", "2: ObjectId 0x5", "2: CSWSCreature::SaveCreature 0x5"]
        );
        let mut g = Gff { corpses: vec![8], ..Gff::default() };
        save_list(&mut g, List::Placeables, &[7, 8]);
        assert_eq!(g.calls, ["list Placeable List", "element 9", "1: ObjectId 0x7", "1: CSWSPlaceable::SavePlaceable 0x7", "1: state"]);
        let mut g = Gff::default();
        save_list(&mut g, List::Items, &[9]);
        assert_eq!(g.calls, ["list List", "element 0", "1: ObjectId 0x1009", "1: CSWSItem::SaveItem 0x9", "1: state"]);
        // An empty list is still added.
        let mut g = Gff::default();
        save_list(&mut g, List::Stores, &[]);
        assert_eq!(g.calls, ["list StoreList"]);
    }

    #[test]
    fn the_savers_table_is_savegits() {
        let ids: Vec<(&str, u32)> = LISTS.iter().map(|l| (l.saver().label, l.saver().struct_id)).collect();
        assert_eq!(
            ids,
            [("Creature List", 4), ("List", 0), ("Door List", 8), ("TriggerList", 1), ("Encounter List", 7), ("WaypointList", 5), ("SoundList", 6), ("Placeable List", 9), ("StoreList", 0xb), ("AreaEffectList", 0xd)]
        );
        // The savers sit 0x110 apart from SaveItems on, SavePlaceables 0x120.
        let addresses: Vec<usize> = LISTS.iter().map(|l| l.saver().address).collect();
        assert_eq!(addresses, [0x52a600, 0x52a730, 0x52a840, 0x52a950, 0x52aa60, 0x52ab70, 0x52ac80, 0x52ad90, 0x52aeb0, 0x52afc0]);
    }

    #[derive(Default)]
    struct Map {
        has: bool,
        calls: Vec<String>,
    }

    impl SaveMaps for Map {
        fn module_map_has_data(&mut self) -> bool {
            self.has
        }
        fn map_data(&mut self) -> (u32, u32, u32, u32) {
            (0x40, 64, 32, 0x5000)
        }
        fn add_map_struct(&mut self) {
            self.calls.push("AreaMap".into());
        }
        fn write_int(&mut self, label: &str, v: u32) {
            self.calls.push(format!("{label} {v}"));
        }
        fn write_dword(&mut self, label: &str, v: u32) {
            self.calls.push(format!("{label} {v:#x}"));
        }
        fn write_data(&mut self, data: u32, size: u32) {
            self.calls.push(format!("data {data:#x} {size:#x}"));
        }
    }

    #[test]
    fn save_maps_writes_four_bytes_a_dword() {
        let mut m = Map { has: true, ..Map::default() };
        save_maps(&mut m);
        assert_eq!(m.calls, ["AreaMap", "AreaMapResX 64", "AreaMapResY 32", "AreaMapDataSize 0x100", "data 0x5000 0x100"]);
        let mut m = Map::default();
        save_maps(&mut m);
        assert!(m.calls.is_empty());
    }

    #[derive(Default)]
    struct Gui {
        cameras: Vec<Option<u32>>,
        calls: Vec<String>,
    }

    impl SaveCameras for Gui {
        type Element = usize;
        fn add_list(&mut self) {
            self.calls.push("CameraList".into());
        }
        fn camera_count(&mut self) -> i32 {
            self.cameras.len() as i32
        }
        fn camera(&mut self, i: i32) -> Option<Camera> {
            self.cameras[i as usize].map(|id| Camera { id, position: [0; 3], orientation: [0; 4], pitch: 0, height: 0, field_of_view: 0, mic_range: 0 })
        }
        fn add_element(&mut self) -> usize {
            self.calls.push("element 14".into());
            self.calls.len()
        }
        fn write_camera(&mut self, _: usize, c: Camera) {
            self.calls.push(format!("camera {}", c.id));
        }
    }

    #[test]
    fn save_placeable_cameras_skips_the_null_ones() {
        let mut g = Gui { cameras: vec![Some(3), None, Some(5)], ..Gui::default() };
        save_placeable_cameras(&mut g);
        assert_eq!(g.calls, ["CameraList", "element 14", "camera 3", "element 14", "camera 5"]);
    }
}
