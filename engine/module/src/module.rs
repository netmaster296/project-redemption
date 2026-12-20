use crate::layout::{INVALID, Part, Slot, byte, dword, part};

pub const SIZE: usize = 0x244;
/// GAME_OBJECT_TYPES' module.
pub const OBJECT_TYPE: u32 = 3;

/// Offsets the runtime values go to.
pub mod at {
    /// The CGameObject's id.
    pub const ID: usize = 0x20;
    /// The IFO helper's resref.
    pub const IFO_RESREF: usize = 0x0c;
    /// "CURRENTGAME:" + the module's name: what AddModuleResources and RemoveModuleResources take.
    pub const RESOURCE_NAME: usize = 0x5c;
    /// CURRENTGAME: holds the module's saved state (Mod_IsSaveGame's default in LoadModuleStart).
    pub const IS_SAVE_GAME: usize = 0x1e8;
    pub const WORLD_DAY: usize = 0x1e0;
    pub const WORLD_TIME: usize = 0x1e4;
}

/// The constructor's own writes, in its order, but the runtime values (`Module`).
pub const LAYOUT: &[Slot] = &[
    part(0x00, Part::Vtable(0x0099_49b0)),
    part(0x1c, Part::Vtable(0x0099_493c)),
    byte(0x24, OBJECT_TYPE),
    part(0x28, Part::EmptyLinkedList),
    part(0x2c, Part::EmptyLinkedList),
    part(0x30, Part::EmptyResRef),
    part(0x48, Part::EmptyLinkedList),
    part(0x4c, Part::EmptyLocString),
    part(0x64, Part::EmptyLocString),
    part(0x6c, Part::EmptyResRef),
    part(0x7c, Part::EmptyResRef),
    // (the CSWSScriptVar list) and the DWORD after it.
    part(0x8c, Part::EmptyArray),
    dword(0x98, 0),
    part(0x9c, Part::Zeroes(0x34)),
    // The 15 script names.
    part(0xd0, Part::EmptyString),
    part(0xd8, Part::EmptyString),
    part(0xe0, Part::EmptyString),
    part(0xe8, Part::EmptyString),
    part(0xf0, Part::EmptyString),
    part(0xf8, Part::EmptyString),
    part(0x100, Part::EmptyString),
    part(0x108, Part::EmptyString),
    part(0x110, Part::EmptyString),
    part(0x118, Part::EmptyString),
    part(0x120, Part::EmptyString),
    part(0x128, Part::EmptyString),
    part(0x130, Part::EmptyString),
    part(0x138, Part::EmptyString),
    part(0x140, Part::EmptyString),
    part(0x150, Part::EmptyArray),
    part(0x15c, Part::EmptyArray),
    // : three floats 0.0.
    dword(0x1a8, 0),
    dword(0x1ac, 0),
    dword(0x1b0, 0),
    part(0x1ec, Part::EmptyArray),
    part(0x1fc, Part::EmptyArray),
    part(0x224, Part::EmptyString),
    // operator new(0x28) (the Mod_ID block), new(0x24) with a CResRef (the entry block), new
    // CSWSAreaMap.
    part(0x54, Part::Allocated),
    part(0x58, Part::Allocated),
    part(0x238, Part::Allocated),
    dword(0x148, 0),
    dword(0x14c, 0),
    dword(0x44, 1),
    dword(0x168, 0),
    dword(0x16c, INVALID),
    dword(0x170, INVALID),
    dword(0x174, INVALID),
    dword(0x178, INVALID),
    dword(0x18c, INVALID),
    dword(0x17c, INVALID),
    dword(0x180, INVALID),
    dword(0x184, INVALID),
    byte(0x188, 0),
    dword(0x198, INVALID),
    dword(0x19c, INVALID),
    dword(0x1a0, INVALID),
    dword(0x1a4, INVALID),
    dword(0x1b4, INVALID),
    dword(0x1b8, INVALID),
    dword(0x1bc, INVALID),
    dword(0x190, INVALID),
    dword(0x194, INVALID),
    dword(0x234, 0),
    dword(0x220, 0),
    byte(0x230, 2),
    // Mod_MinPerHour, Mod_DawnHour, Mod_DuskHour; the start month, day and hour as bytes; the
    // XP scale; the start year, month, day and hour as DWORDs; the
    // transition; the day phase.
    byte(0x1c0, 5),
    byte(0x1c1, 0),
    byte(0x1c2, 0),
    byte(0x1c3, 1),
    byte(0x1c4, 1),
    byte(0x1c5, 0),
    byte(0x1c6, 10),
    dword(0x1c8, 1340),
    dword(0x1cc, 1),
    dword(0x1d0, 1),
    dword(0x1d4, 0),
    dword(0x1d8, 0),
    byte(0x1dc, 0),
    dword(0x1f8, 1),
    // The save archive's state: the CERFFile, the IFO's struct, its
    // CResGFF, the party ids.
    dword(0x208, 0),
    dword(0x20c, 0),
    dword(0x210, 0),
    dword(0x214, 0),
    // (SetResRef twice, AddInternalObject, GetWorldTime here.)
    part(0x218, Part::EmptyString),
    dword(0x22c, u32::MAX),
    dword(0x240, 0),
    dword(0x23c, INVALID),
];

/// What the constructor's run decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    /// : AddInternalObject's id.
    pub id: u32,
    pub resource_name: String,
    /// as AddModuleResources left it.
    pub is_save_game: u32,
    pub world_time: [u32; 2],
    /// The IFO helper's resref and the demand flag SetResRef was given.
    pub ifo: (String, u32),
}

/// The game the constructor runs over.
pub trait NewModule {
    /// = value (the module's "CURRENTGAME: holds its saved state").
    fn set_current_game_flag(&mut self, value: u32);
    fn current_game_flag(&mut self) -> u32;
    /// CSWSModule::AddModuleResources(resource name) on the module (`resources::add_module_resources`).
    fn add_module_resources(&mut self, resource_name: &str);
    fn set_ifo_resref(&mut self, resref: &str, demand: u32);
    /// CServerExoApp::GetObjectArray->AddInternalObject(&id, object, 0): the id it gives.
    fn add_object(&mut self) -> u32;
    /// CServerExoApp::GetWorldTimer->GetWorldTime(&day, &time).
    fn world_time(&mut self) -> [u32; 2];
}

/// The module's resource name for `name` ("CURRENTGAME:" + name: CExoString::operator+).
pub fn resource_name(name: &str) -> String {
    format!("CURRENTGAME:{name}")
}

/// CSWSModule::CSWSModule(name, demand, from_save)'s calls in order (`LAYOUT` the rest).
pub fn construct(h: &mut impl NewModule, name: &str, demand: u32) -> Module {
    let resource_name = resource_name(name);
    h.set_current_game_flag(0);
    h.add_module_resources(&resource_name);
    let is_save_game = h.current_game_flag();
    h.set_ifo_resref("", 0);
    h.set_ifo_resref("MODULE", demand);
    let id = h.add_object();
    let world_time = h.world_time();
    Module { id, resource_name, is_save_game, world_time, ifo: ("MODULE".to_string(), demand) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Image, check};

    /// Every slot within the object, none overlapping another but the ones the constructor
    /// writes twice (none here).
    #[test]
    fn the_layout_fits_the_object() {
        let mut covered = vec![false; SIZE];
        for s in LAYOUT {
            let end = s.offset + s.part.size();
            assert!(end <= SIZE, "{s:?}");
            for c in &mut covered[s.offset..end] {
                assert!(!*c, "{s:?} overlaps");
                *c = true;
            }
        }
        for at in [at::ID, at::RESOURCE_NAME, at::IS_SAVE_GAME, at::WORLD_DAY, at::WORLD_TIME, at::IFO_RESREF] {
            assert!(!covered[at], "{at:#x}");
        }
        let image = Image::constructed(SIZE, LAYOUT, 0xcd);
        assert!(check(&image, image.base, LAYOUT).is_empty());
    }

    struct Host {
        calls: Vec<String>,
        flag: u32,
        sav: bool,
    }

    impl NewModule for Host {
        fn set_current_game_flag(&mut self, value: u32) {
            self.flag = value;
            self.calls.push(format!("flag {value}"));
        }
        fn current_game_flag(&mut self) -> u32 {
            self.flag
        }
        fn add_module_resources(&mut self, name: &str) {
            if self.sav {
                self.flag = 1;
            }
            self.calls.push(format!("add {name}"));
        }
        fn set_ifo_resref(&mut self, resref: &str, demand: u32) {
            self.calls.push(format!("resref {resref:?} {demand}"));
        }
        fn add_object(&mut self) -> u32 {
            self.calls.push("object".into());
            7
        }
        fn world_time(&mut self) -> [u32; 2] {
            self.calls.push("time".into());
            [2, 3]
        }
    }

    #[test]
    fn construct_calls_in_the_constructors_order() {
        let mut h = Host { calls: Vec::new(), flag: 9, sav: true };
        let m = construct(&mut h, "001EBO", 0);
        assert_eq!(h.calls, ["flag 0", "add CURRENTGAME:001EBO", "resref \"\" 0", "resref \"MODULE\" 0", "object", "time"]);
        assert_eq!(m, Module { id: 7, resource_name: "CURRENTGAME:001EBO".into(), is_save_game: 1, world_time: [2, 3], ifo: ("MODULE".into(), 0) });
        let mut h = Host { calls: Vec::new(), flag: 9, sav: false };
        assert_eq!(construct(&mut h, "x", 1).is_save_game, 0);
    }
}
