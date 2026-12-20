use crate::layout::{INVALID, Part, Slot, byte, dword, part, value};

pub const SIZE: usize = 0x338;
/// GAME_OBJECT_TYPES' area.
pub const OBJECT_TYPE: u32 = 4;

pub mod at {
    /// The CGameObject's id.
    pub const ID: usize = 0x124;
    pub const RESREF: usize = 0x110;
    pub const WORLD_DAY: usize = 0x23c;
    pub const WORLD_TIME: usize = 0x240;
    /// The CSWSAmbientSound the constructor makes.
    pub const AMBIENT_SOUND: usize = 0x22c;
}

/// The constructors' own writes, in their order, but the runtime values (`Area`).
pub const LAYOUT: &[Slot] = &[
    // CSWArea::CSWArea.
    dword(0x54, 0),
    dword(0x58, 0),
    dword(0x5c, 0),
    part(0xbc, Part::EmptyResRef),
    part(0xf0, Part::EmptyResRef),
    dword(0x04, 0),
    dword(0x0c, 0),
    dword(0x08, 0),
    dword(0x68, 0),
    dword(0x6c, 0),
    dword(0x70, 0),
    dword(0x74, 0),
    dword(0x78, 0),
    dword(0x80, 0),
    dword(0x84, 0),
    dword(0x88, 0),
    dword(0x8c, 0),
    dword(0x90, 0),
    dword(0x94, 0),
    dword(0x9c, 0),
    dword(0xa0, 1),
    dword(0xa4, 0),
    byte(0xa8, 0),
    byte(0xa9, 0),
    byte(0xaa, 0),
    byte(0xab, 0),
    dword(0xac, 0),
    dword(0xb0, 0),
    byte(0xb4, 50),
    dword(0x1c, 0),
    dword(0x20, 0),
    dword(0x24, 0),
    dword(0x28, 0),
    dword(0x18, 0),
    dword(0x34, 0),
    dword(0x40, 0),
    dword(0x4c, 0),
    dword(0x50, 0),
    dword(0xb8, 0),
    // CSWSArea's: the vtables (CSWArea's, the ARE helper's, the CGameObject's), the helper's
    // +4/+8 (CResHelper's constructor), the type.
    part(0x00, Part::Vtable(0x0099_2fa8)),
    part(0x104, Part::Vtable(0x0099_2fa0)),
    part(0x120, Part::Vtable(0x0099_2f2c)),
    byte(0x128, OBJECT_TYPE),
    part(0x130, Part::EmptyArray),
    part(0x148, Part::EmptyLinkedList),
    part(0x14c, Part::EmptyString),
    part(0x154, Part::EmptyLocString),
    part(0x15c, Part::EmptyString),
    // The four area scripts.
    part(0x168, Part::EmptyString),
    part(0x170, Part::EmptyString),
    part(0x178, Part::EmptyString),
    part(0x180, Part::EmptyString),
    part(0x194, Part::EmptyArray),
    part(0x1a4, Part::EmptyArray),
    part(0x1e8, Part::EmptyArray),
    dword(0x1f4, 0),
    part(0x1f8, Part::Zeroes(0x34)),
    part(0x2a0, Part::EmptyArray),
    part(0x2ac, Part::EmptyArray),
    part(0x2b8, Part::EmptyArray),
    part(0x2c4, Part::EmptyArray),
    part(0x2d0, Part::EmptyArray),
    // operator new(0xc): the ids block.
    part(0x164, Part::Allocated),
    dword(0x188, 0),
    value(0x247, 1, 0),
    dword(0x13c, 0),
    dword(0x12c, 0),
    dword(0x18c, 0),
    dword(0x190, 0),
    dword(0x140, 0),
    dword(0x144, 0),
    dword(0x1b8, 0),
    dword(0x274, 0),
    // ( here.)
    part(0x1b4, Part::Allocated),
    // CSWArea::InitializeStaticObjects.
    dword(0x3c, 0),
    dword(0x30, 0),
    dword(0x10, 0),
    dword(0x14, 0),
    dword(0x38, 0),
    dword(0x2c, 0),
    dword(0x44, 0),
    dword(0x48, 0),
    // (The id here.)
    dword(0x1e4, 0),
    part(at::AMBIENT_SOUND, Part::Allocated),
    // (GetWorldTime here.)
    byte(0x230, 0),
    dword(0x234, 0),
    dword(0x238, 0),
    byte(0x244, 0xff),
    byte(0x245, 0),
    dword(0x248, 0),
    dword(0x2dc, 0),
    dword(0x2e0, 0),
    dword(0x2e4, 0),
    dword(0x25c, 0),
    dword(0x260, 0),
    dword(0x264, 0),
    dword(0x268, 0),
    dword(0x1b0, 0),
    value(0x24c, 2, 0),
    dword(0x250, 0),
    dword(0x254, 0),
    dword(0x280, 0),
    dword(0x284, 0),
    dword(0x288, 0),
    dword(0x28c, 0),
    dword(0x290, 0),
    dword(0x294, 0),
    dword(0x298, 0),
    dword(0x29c, 0),
    dword(0x2e8, 0),
    dword(0x2ec, 0),
    dword(0x2f0, 0),
    dword(0x2f4, 0),
    dword(0x2f8, 0),
    byte(0x2fc, 0),
    byte(0x2fd, 0),
    dword(0x334, 0),
];

/// What the constructor's run decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub id: u32,
    /// The ARE helper's resref and the demand flag.
    pub resref: String,
    pub demand: u32,
    pub world_time: [u32; 2],
}

/// The game the constructor runs over.
pub trait NewArea {
    fn set_are_resref(&mut self, resref: &str, demand: u32);
    /// AddInternalObject: the id it gives.
    fn add_object(&mut self) -> u32;
    /// AddObjectAtPos(id): the object keeps the id.
    fn add_object_at(&mut self, id: u32);
    fn world_time(&mut self) -> [u32; 2];
}

/// CSWSArea::CSWSArea(name, demand, id)'s calls in order (`LAYOUT` the rest).
pub fn construct(h: &mut impl NewArea, resref: &str, demand: u32, id: u32) -> Area {
    h.set_are_resref(resref, demand);
    let id = if id == INVALID {
        h.add_object()
    } else {
        h.add_object_at(id);
        id
    };
    let world_time = h.world_time();
    Area { id, resref: resref.to_string(), demand, world_time }
}

/// answers.
pub mod step {
    /// The area loaded.
    pub const DONE: u32 = 0;
    /// operator new failed.
    pub const NO_AREA: u32 = 3;
    /// CSWSArea::LoadArea failed.
    pub const NOT_LOADED: u32 = 4;
}

/// The module's side of.
pub trait LoadAreaStep: NewArea {
    /// The module's (its state is a save).
    fn is_save_game(&mut self) -> u32;
    /// : the area's id (a saved module's, read; a fresh module's, written).
    fn area_id(&mut self) -> u32;
    fn set_area_id(&mut self, id: u32);
    /// : the area's resref (Mod_Entry_Area).
    fn area_resref(&mut self) -> String;
    /// (CSWSArea::LoadArea(from_save)) on the new area: LoadAreaHeader, the rooms
    /// LoadGIT, LoadPathPoints; false when it fails.
    fn load_area(&mut self, from_save: u32) -> bool;
    /// On a failure: CRes::Release (the IFO), CSWSModule::RemoveModuleResources and (for
    /// a failed load) the area's deleting destructor.
    fn fail(&mut self, delete_area: bool);
    /// The load bar's counter = step and the stall event
    /// (CSWSMessage::SendServerToPlayerLoadBar_UpdateStallEvent(step, -1)).
    fn advance(&mut self, step: u32);
}

/// : the module's area made and loaded.
pub fn load_area_step(h: &mut impl LoadAreaStep, step: u32) -> u32 {
    let saved = h.is_save_game();
    let id = if saved != 0 { h.area_id() } else { INVALID };
    let resref = h.area_resref();
    let area = construct(h, &resref, 0, id);
    if !h.load_area(saved) {
        h.fail(true);
        return step::NOT_LOADED;
    }
    if saved == 0 {
        h.set_area_id(area.id);
    }
    h.advance(step + 1);
    step::DONE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Image, check};

    #[test]
    fn the_layout_fits_the_object() {
        let mut covered = vec![0u8; SIZE];
        for s in LAYOUT {
            let end = s.offset + s.part.size();
            assert!(end <= SIZE, "{s:?}");
            for c in &mut covered[s.offset..end] {
                *c += 1;
            }
        }
        for at in [at::ID, at::RESREF, at::WORLD_DAY, at::WORLD_TIME] {
            assert_eq!(covered[at], 0, "{at:#x}");
        }
        let twice: Vec<usize> = (0..SIZE).filter(|&i| covered[i] > 1).collect();
        assert!(twice.iter().all(|&i| (0x1c..0x54).contains(&i)), "{twice:x?}");
        let image = Image::constructed(SIZE, LAYOUT, 0xcd);
        assert!(check(&image, image.base, LAYOUT).is_empty());
    }

    #[derive(Default)]
    struct Host {
        calls: Vec<String>,
        saved: u32,
        area_id: u32,
        loads: bool,
    }

    impl NewArea for Host {
        fn set_are_resref(&mut self, resref: &str, demand: u32) {
            self.calls.push(format!("resref {resref} {demand}"));
        }
        fn add_object(&mut self) -> u32 {
            self.calls.push("object".into());
            1
        }
        fn add_object_at(&mut self, id: u32) {
            self.calls.push(format!("object at {id:#x}"));
        }
        fn world_time(&mut self) -> [u32; 2] {
            [0, 0]
        }
    }

    impl LoadAreaStep for Host {
        fn is_save_game(&mut self) -> u32 {
            self.saved
        }
        fn area_id(&mut self) -> u32 {
            self.area_id
        }
        fn set_area_id(&mut self, id: u32) {
            self.calls.push(format!("area id {id:#x}"));
        }
        fn area_resref(&mut self) -> String {
            "101per".into()
        }
        fn load_area(&mut self, from_save: u32) -> bool {
            self.calls.push(format!("load {from_save}"));
            self.loads
        }
        fn fail(&mut self, delete: bool) {
            self.calls.push(format!("fail {delete}"));
        }
        fn advance(&mut self, step: u32) {
            self.calls.push(format!("step {step}"));
        }
    }

    #[test]
    fn a_fresh_module_takes_a_new_id_a_saved_one_keeps_its_own() {
        let mut h = Host { loads: true, ..Host::default() };
        assert_eq!(load_area_step(&mut h, 3), step::DONE);
        assert_eq!(h.calls, ["resref 101per 0", "object", "load 0", "area id 0x1", "step 4"]);
        let mut h = Host { loads: true, saved: 1, area_id: 0x2a, ..Host::default() };
        assert_eq!(load_area_step(&mut h, 0), step::DONE);
        assert_eq!(h.calls, ["resref 101per 0", "object at 0x2a", "load 1", "step 1"]);
        let mut h = Host::default();
        assert_eq!(load_area_step(&mut h, 0), step::NOT_LOADED);
        assert_eq!(h.calls.last().map(String::as_str), Some("fail true"));
    }
}
