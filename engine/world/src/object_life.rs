//! The life of placeables, doors, triggers and waypoints on the server, as the game lives it:
//! the constructors, the destructors (and their C++ deleting wrappers), LoadFromTemplate
//! AddToArea and RemoveFromArea, the AI updates and the small functions next to them. Each
//! function is the game's, written offset for offset and step by step; what it calls in the rest
//! of the server (the area's lists, the AI master, the module's tag table, the allocator, the
//! walkmeshes, the scripts) is a trait method named after the game's function, so tsl-sim answers
//! it over its own world and the runtime (legacy-hook's `object_life`) over the game's memory.
//!
//! The objects are tsl-world's structs (what the loaders read, `Door::new` and the others for
//! the constructors' named fields) plus, per class, the fields only the running object has
//! ([`trigger::TriggerLife`], [`door::DoorLife`], [`placeable::PlaceableLife`]). What each
//! constructor leaves in the object is [`Field`]s at their offsets (`constructed`), and every
//! store the constructor's own instructions make is in its `STORES` table, pinned to the game's
//! bytes by the tests.
//!
//! tsl-sim's object_life_lifted.rs lists every function held here whole.

use crate::object::{Object, ObjectId};

pub mod door;
pub mod placeable;
pub mod trigger;
#[cfg(test)]
mod tests;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// the engine would call through NULL, divide by zero or never return: the caller leaves the call
/// to the game (the runtime) or reports it (tsl-sim).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declined(pub &'static str);

/// A store a constructor's own instructions make: the instruction's address, the offset in the
/// object, the width in bytes and the value (a float's bits). A store in a loop is its first
/// iteration's, with the loop's stride and count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Store {
    pub at: u32,
    pub offset: u16,
    pub width: u8,
    pub value: u32,
    /// (stride, count) for a store a loop repeats; (0, 1) otherwise.
    pub repeat: (u16, u8),
}

/// A plain store.
pub const fn store(at: u32, offset: u16, width: u8, value: u32) -> Store {
    Store { at, offset, width, value, repeat: (0, 1) }
}

/// What an object holds at an offset once its constructor has returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Byte(u8),
    Word(u16),
    Dword(u32),
    /// A float's bits.
    Float(u32),
    /// A CExoString: its text (none and empty are the same to every reader: NULL or "").
    Text(Vec<u8>),
    /// An empty CExoLocString (CExoLocString::CExoLocString: no entries, strref -1).
    EmptyLoc,
    /// A CResRef's 16 bytes.
    ResRef([u8; 16]),
    /// An empty CExoArrayList (CExoArrayList::CExoArrayList(0): no elements, no buffer).
    EmptyList,
}

/// (offset, what the constructor leaves there).
pub type Field = (u16, Value);

/// CSWSObject's fields the lifecycle functions read and write, and those `Object` holds.
pub mod base {
    pub const ID: u16 = 0x04;
    pub const TAG: u16 = 0x18;
    pub const PORTRAIT_ID: u16 = 0x30;
    pub const AREA: u16 = 0x90;
    pub const POSITION: u16 = 0x94;
    pub const ORIENTATION: u16 = 0xa0;
    pub const ANIMATION: u16 = 0xd8;
    pub const CURRENT_HP: u16 = 0xe0;
    pub const MAX_HP: u16 = 0xe4;
    pub const BONUS_HP: u16 = 0xe8;
    pub const PLOT: u16 = 0xfc;
    pub const APPLYING: u16 = 0x214;
    pub const DIRTY: u16 = 0x224;
    pub const NOT_BLASTABLE: u16 = 0x228;
    pub const MIN_ONE_HP: u16 = 0x22c;
    /// PCLevelAtSpawn (a door's and a placeable's; CSWSObject's constructor clears it for all).
    pub const PC_LEVEL: u16 = 0x251;
}

/// The fields every class's constructor leaves in CSWSObject's part (CSWSObject::CSWSObject
/// as `Object::new` holds them, with the class's animation and its SetAnimation's
/// dirty flag): the id, the tag (empty), PortraitId, the area (none), the position, the
/// orientation, the animation, the hit points, plot, the first dirty DWORD, NotBlastable and
/// Min1HP. The rest of CSWSObject's constructor is srv-app-object-core's.
pub fn object_fields(o: &crate::Object) -> Vec<Field> {
    let mut out = vec![
        (base::ID, Value::Dword(o.id.0)),
        (base::TAG, Value::Text(o.tag.clone())),
        (base::PORTRAIT_ID, Value::Word(o.portrait_id)),
        (base::AREA, Value::Dword(o.area.0)),
    ];
    for (i, v) in o.position.iter().enumerate() {
        out.push((base::POSITION + 4 * i as u16, Value::Float(*v)));
    }
    for (i, v) in o.orientation.iter().enumerate() {
        out.push((base::ORIENTATION + 4 * i as u16, Value::Float(*v)));
    }
    out.extend([
        (base::ANIMATION, Value::Dword(o.animation)),
        (base::CURRENT_HP, Value::Dword(o.current_hp)),
        (base::MAX_HP, Value::Dword(o.max_hp)),
        (base::BONUS_HP, Value::Dword(o.bonus_hp)),
        (base::PLOT, Value::Dword(o.plot)),
        (base::DIRTY, Value::Dword(o.dirty)),
        (base::NOT_BLASTABLE, Value::Dword(o.not_blastable)),
        (base::MIN_ONE_HP, Value::Dword(o.min_one_hp)),
    ]);
    out
}

/// CSWSObject::GetArea answered again where the engine asks it again; a NULL there, which the next
/// call would be made on, is [`Declined`].
fn held<L: Life + ?Sized>(env: &mut L, o: &Object, why: &'static str) -> Result<u32, Declined> {
    env.area(o).ok_or(Declined(why))
}

/// What the AI updates (CSWSDoor::AIUpdate, CSWSTrigger::AIUpdate, CSWSPlaceable::AIUpdate) ask
/// of the server, one method per call, and the object's fields they read and write (through the
/// implementor, which knows the object: a script the update runs may change the object, so the
/// update holds no reference to it).
pub trait Update {
    /// CExoTimers::GetHighResolutionTimer: the 64-bit timer RunActions is handed.
    fn high_resolution_timer(&mut self) -> u64;
    /// GetWorldTimer + GetWorldTime: (day, time of day in milliseconds).
    fn world_time(&mut self) -> (u32, u32);
    /// CWorldTimer::SubtractWorldTimes(a, b): (days, milliseconds).
    fn subtract(&mut self, a: (u32, u32), b: (u32, u32)) -> (u32, u32);
    /// on the virtual machine: RunScript(the object's script in `slot`
    /// the object's id, 1).
    fn run_script(&mut self, slot: usize);
    /// The object's GetDead.
    fn is_dead(&mut self) -> bool;
    /// on table ("G_PC_LEVEL", &byte): the global number as a byte
    /// (the byte starts 0).
    fn pc_level(&mut self) -> u8;
    /// CSWSObject::UpdateEffectList(day, time).
    fn update_effect_list(&mut self, now: (u32, u32));
    /// CSWSObject::RunActions(day, time, timer).
    fn run_actions(&mut self, now: (u32, u32), timer: u64);
    /// The object's animation.
    fn animation(&mut self) -> u32;
    fn set_animation(&mut self, animation: u32);
    fn last_heartbeat(&mut self) -> (u32, u32);
    fn set_last_heartbeat(&mut self, at: (u32, u32));
    /// PCLevelAtSpawn.
    fn pc_level_at_spawn(&mut self) -> u8;
    fn set_pc_level_at_spawn(&mut self, level: u8);
}

/// What the lifecycle functions free, in
/// the game's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freed {
    /// The trigger's points and indices: the destructor frees both whether set
    /// or not, each only when set.
    TriggerPoints,
    TriggerIndices,
    /// A door walkmesh: ~CSWDoorSurfaceMesh, then allocator.
    DoorWalkmesh(usize),
    /// The placeable's item repository: ~CItemRepository, then allocator.
    PlaceableRepository,
    /// The object itself (the deleting destructor's operator delete).
    Object,
}

/// What AddToArea, RemoveFromArea and the destructors ask of the rest of the server: one method
/// per call the engine makes. CSWSObject's own GetArea, SetArea and SetPosition take the object
/// SetArea and SetPosition are tsl-world's models of them unless the implementor records them.
pub trait Life {
    /// CSWSObject::GetArea: the area names, if the object array holds one with
    /// that id (None: NULL).
    fn area(&mut self, o: &Object) -> Option<u32>;
    fn set_area(&mut self, o: &mut Object, area: Option<u32>) {
        o.area = ObjectId(area.unwrap_or(INVALID));
    }
    /// CSWSObject::SetPosition(position, a, b, c), the words as pushed: nothing for the
    /// same position; else the dirty flag 1 unless `c`, the position, and with `a` a creature's
    /// place in the area's sorted list (none of these classes is a creature).
    fn set_position(&mut self, o: &mut Object, at: [f32; 3], a: u32, b: u32, c: u32) {
        let _ = (a, b);
        o.set_position(at.map(f32::to_bits), c != 0);
    }
    /// CSWSArea::AddObjectToArea(id, flag) on `area`.
    fn area_adds(&mut self, area: u32, id: u32, flag: u32);
    /// CSWSArea::RemoveObjectFromArea(id) on `area`.
    fn area_removes(&mut self, area: u32, id: u32);
    fn subareas_append(&mut self, area: u32, id: u32);
    /// CExoArrayList<int>::remove: the id out of `area`'s subarea list.
    fn subareas_remove(&mut self, area: u32, id: u32);
    /// CExoArrayList::Count(id) on `area`'s trap list: how many times the id
    /// is in it.
    fn traps_count(&mut self, area: u32, id: u32) -> i32;
    /// CExoArrayList<int>::remove: the id out of `area`'s trap list.
    fn traps_remove(&mut self, area: u32, id: u32);
    /// CServerAIMaster::RemoveObject(the object).
    fn ai_remove(&mut self, id: u32);
    /// CServerExoApp::GetModule: whether there is a module.
    fn module(&mut self) -> bool;
    /// CSWSModule::RemoveObjectFromLookupTable(&tag, id).
    fn lookup_remove(&mut self, tag: &[u8], id: u32);
    /// A block given back.
    fn free(&mut self, what: Freed);
}

/// What LoadFromTemplate asks of the resource system and the class's loader.
pub trait Template {
    fn open(&mut self, restype: u16, label: &[u8; 4], resref: &[u8; 16]) -> Option<bool>;
    /// The class's loader on the GFF's top-level struct (CResGFF::GetTopLevelStruct): its answer.
    fn load(&mut self) -> u32;
    /// The GFF's deleting destructor.
    fn close(&mut self);
}

pub fn delete_tail<L: Life + ?Sized>(env: &mut L, flags: u32) {
    if flags & 1 != 0 {
        env.free(Freed::Object);
    }
}

/// The trap DCs' difficulty adjustment (CClientExoApp::GetClientOptions+4: 0 easy -5, 2 hard
/// +5, any other 0), as every DC helper computes it.
pub fn difficulty_adjustment(difficulty: u8) -> i32 {
    match difficulty {
        0 => -5,
        2 => 5,
        _ => 0,
    }
}

/// (a door's disarm DC), and (a placeable's detect and
/// disarm DCs): the stored byte plus the adjustment, cut to a byte, then at least 1 (a byte that
/// wraps to 0 is 1; one that wraps past 255 stays wrapped).
pub fn trap_dc_byte(stored: u8, adjust: i32) -> u8 {
    let v = (stored as i32).wrapping_add(adjust) as u8;
    if (v as i32) < 1 { 1 } else { v }
}

/// (a door's detect DC, its byte zero-extended), and (a
/// trigger's detect and disarm DCs, ints): the stored value plus the adjustment as an int, at least
/// 1. The door's answer is the int's low byte (`mov al`), a trigger's the int.
pub fn trap_dc_int(stored: i32, adjust: i32) -> i32 {
    let v = stored.wrapping_add(adjust);
    if v < 1 { 1 } else { v }
}

/// The unlock DC of a door and a placeable, over the lock's
/// OpenLockDC (`dc`), OpenLockDiff (`diff`), OpenLockDiffMod (`diff_mod`, a CHAR), the
/// PCLevelAtSpawn byte and the difficulty's adjustment ([`difficulty_adjustment`]: -5, 0, +5).
/// Diff 4: the DC plus the adjustment when that is above 0 (a door) / not negative (a placeable)
/// else 0. Any other diff: its percentage (0 -> 0, 1 -> 30, 2 -> 70, 3 -> 100, else 30) divided
/// by 100 times (level + 7), plus 0x15, the adjustment and the CHAR modifier, as a byte.
pub fn unlock_dc(placeable: bool, dc: u8, diff: u8, diff_mod: u8, level: u8, adjust: i32) -> u8 {
    if diff == 4 {
        let v = dc as i32 + adjust;
        let take = if placeable { v >= 0 } else { v > 0 };
        return if take { v as u8 } else { 0 };
    }
    let percent: i32 = match diff {
        0 => 0,
        1 => 0x1e,
        2 => 0x46,
        3 => 0x64,
        _ => 0x1e,
    };
    let v = adjust.wrapping_add((percent / 100).wrapping_mul(level as i32 + 7)).wrapping_add(0x15).wrapping_add(diff_mod as i8 as i32);
    v as u8
}
