//! The functions are written against [`BagWorld`], which adds to [`World`] what these two read and
//! write. The writes go in two structs ([`LoadedBag`] for LoadBodyBag, [`BagMarks`] for what
//! SpawnBodyBag sets after the items are in) so an implementation cannot leave one out; each field
//! says which offset of the CSWSPlaceable it is. The order of the calls is the game's: the order
//! matters because AcquireItem reads the bag (HasInventory, DieWhenEmpty) while the items arrive
//! and the bag's own event goes on the queue after the events the items raised.

use crate::bodybag::{acquire_items_from_object, droppable_count};
use crate::{Answer, INVALID, Kind, World, flags};

/// The CScriptEvent-less event type SpawnBodyBag queues to the area (AI event 17
/// SPAWN_BODY_BAG; the global at ): the area's handler adds the bag to
/// the area.
pub const SPAWN_BODY_BAG_EVENT: u32 = 17;
/// `AddEventDeltaTime(0, 500, ...)`: the bag reaches the area half a second after the spawn.
pub const EVENT_DELAY_MS: u32 = 500;
pub const CREATURE_TYPE: u8 = 5;
pub const PLACEABLE_TYPE: u8 = 9;
/// placeables.2da's row LoadBodyBag gives a bag whose `appearance == 0xd9` hardness 1 (every other
/// row 5).
pub const THIN_BAG_APPEARANCE: i32 = 0xd9;
/// The Description strref LoadBodyBag gives every bag (0x96d4).
pub const DESCRIPTION_STRREF: u32 = 0x96d4;
/// The tag, `CExoString("Body Bag").LowerCase`.
pub const TAG: &[u8] = b"body bag";
pub const RESREF: [u8; 16] = *b"po_plc_b04_\0\0\0\0\0";

/// The 2DAs of CSWRules' CTwoDimArrays SpawnBodyBag and LoadBodyBag read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BagTable {
    /// appearance.2da.
    Appearance,
    /// placeables.2da.
    Placeables,
    /// bodybag.2da.
    BodyBag,
}

/// What LoadBodyBag leaves in the new placeable, field by field (the offsets are the
/// CSWSPlaceable's). Everything not named is the constructor's (`new CSWSPlaceable(OBJECT_INVALID)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedBag {
    /// : the placeables.2da row.
    pub appearance: u32,
    /// : a CExoLocString of this strref and no strings (placeables.2da's StrRef for the
    /// appearance, 0 where the cell is missing).
    pub name_strref: u32,
    /// : the same, `DESCRIPTION_STRREF`.
    pub description_strref: u32,
    /// (CSWSObject): `TAG`.
    pub tag: &'static [u8],
    /// : the template, empty.
    pub template: [u8; 16],
    pub portrait: [u8; 16],
    /// : the conversation, empty.
    pub conversation: [u8; 16],
    /// : the key name, empty.
    pub key_name: Vec<u8>,
    /// + 8 * slot for slots 0..=15 (slot 16 is left as the constructor made it: empty).
    pub scripts_cleared: usize,
    /// : 0.
    pub plot: u32,
    /// (CSWSObject maximum hit points) and the current hit points (SetCurrentHitPoints
    /// with the same number): 15.
    pub hit_points: u32,
    /// : 1.
    pub faction: u32,
    /// : 0.
    pub auto_remove_key: u32,
    pub trap_disarmable: u32,
    pub trap_detectable: u32,
    pub trap_flag: u32,
    pub trap_one_shot: u32,
    pub trap_type: u8,
    pub trap_detect_dc: u8,
    pub disarm_dc: u8,
    pub open_lock_dc: u8,
    pub open_lock_diff: u8,
    pub open_lock_diff_mod: u8,
    pub close_lock_dc: u8,
    /// (byte): 1 for appearance 0xd9, else 5.
    pub hardness: u8,
    pub fort: u8,
    pub will: u8,
    pub reflex: u8,
    pub lockable: u32,
    pub locked: u32,
    pub useable: u32,
    pub has_inventory: u32,
    pub key_required: u32,
    /// : 0.
    pub is_static: u32,
    pub animation: u32,
}

impl LoadedBag {
    /// LoadBodyBag's values for an appearance and the strref placeables.2da gave.
    pub fn new(appearance: i32, name_strref: u32) -> LoadedBag {
        LoadedBag {
            appearance: appearance as u32,
            name_strref,
            description_strref: DESCRIPTION_STRREF,
            tag: TAG,
            template: [0; 16],
            portrait: RESREF,
            conversation: [0; 16],
            key_name: Vec::new(),
            scripts_cleared: 16,
            plot: 0,
            hit_points: 0xf,
            faction: 1,
            auto_remove_key: 0,
            trap_disarmable: 1,
            trap_detectable: 1,
            trap_flag: 0,
            trap_one_shot: 1,
            trap_type: 0,
            trap_detect_dc: 0,
            disarm_dc: 0xf,
            open_lock_dc: 0x12,
            open_lock_diff: 1,
            open_lock_diff_mod: 0,
            close_lock_dc: 0,
            hardness: if appearance == THIN_BAG_APPEARANCE { 1 } else { 5 },
            fort: 0x10,
            will: 0,
            reflex: 0,
            lockable: 0,
            locked: 0,
            useable: 1,
            has_inventory: 1,
            key_required: 0,
            is_static: 0,
            animation: 10000,
        }
    }
}

/// What SpawnBodyBag writes on the bag once the items are in it (`AcquireItemsFromObject` has
/// run), in the game's order; the offsets are the CSWSPlaceable's.
#[derive(Clone, Debug, PartialEq)]
pub struct BagMarks {
    /// (IsBodyBag): 1.
    pub is_body_bag: u32,
    /// A creature's bag: = the creature's id and (IsBodyBagVisible) = 0. A
    /// placeable's leaves both as they were.
    pub owner: Option<u32>,
    /// again, when bodybag.2da has a Name for the source's own BodyBag row (not the row the
    /// appearance came through): a CExoLocString of this strref and no strings.
    pub name_strref: Option<u32>,
    /// (IsCorpse): the row's Corpse.
    pub is_corpse: u32,
    /// (DieWhenEmpty): 1 for a bag that is not a corpse.
    pub die_when_empty: u32,
    /// (HasInventory): Some(0) for a corpse whose repository is empty (the items it holds
    /// are the only thing it lets you take).
    pub has_inventory: Option<u32>,
    /// (plot): 1 for a bag that is not a corpse.
    pub plot: u32,
    /// `CSWSPlaceable::SetOrientation` with `YawPitchRoll(Yaw(o), Pitch(o), 0)` of the
    /// source's orientation, (w, x, y, z).
    pub orientation: [f32; 4],
    /// (PartyInteract): 1, written last.
    pub party_interact: u32,
}

pub trait BagTables {
    /// `C2DA::GetINTEntry(row, column, &out)` on the table: Some(value) where the cell is found
    /// (the function's true), None where it isn't (the row or column is missing, or the cell is
    /// "****"; the game's out value is then the table's default, which neither caller uses). Left
    /// where the table isn't loaded.
    fn int_entry(&self, table: BagTable, row: i32, column: &str) -> Answer<Option<i32>>;
    /// CSWSCreature (a byte): bodybag.2da's row for the creature.
    fn creature_body_bag(&self, creature: u32) -> u8;
    /// CSWSCreature (a word): the appearance.2da row.
    fn creature_appearance_type(&self, creature: u32) -> u16;
    /// CSWSPlaceable (a byte): bodybag.2da's row for the placeable.
    fn placeable_body_bag(&self, placeable: u32) -> u8;
    /// CSWSPlaceable : its appearance.
    fn placeable_appearance(&self, placeable: u32) -> u32;
}

/// What SpawnBodyBag and LoadBodyBag read and write beyond [`World`] and [`BagTables`].
pub trait BagWorld: World + BagTables {
    /// CSWSObject : the position (float bits).
    fn position_of(&self, id: u32) -> [u32; 3];
    /// CSWSObject : the orientation vector.
    fn orientation_of(&self, id: u32) -> [f32; 3];
    /// the first thing SpawnBodyBag does for an object of
    /// either type: the message (5 / 6, the object's id) to every player whose last update names
    /// the object. Nothing without clients.
    fn tell_players_object_gone(&mut self, _id: u32) {}
    /// `new CSWSPlaceable(OBJECT_INVALID)`: the module's next object id, a placeable
    /// the constructor made, in the object array and the AI master's lists. Left where the
    /// allocation fails (the game then answers OBJECT_INVALID).
    fn new_placeable(&mut self) -> Answer<u32>;
    /// The bag's deleting destructor (LoadBodyBag answered 0, which it never does).
    fn delete_placeable(&mut self, bag: u32);
    /// LoadBodyBag's writes, then the module's tag table and
    /// the placeable's hardness effect (type 2, permanent, integers 0x3fff and the
    /// hardness) in that order.
    fn load_bag(&mut self, bag: u32, loaded: &LoadedBag);
    /// SpawnBodyBag's writes after the items are in.
    fn finish_bag(&mut self, bag: u32, marks: &BagMarks);
    /// `AddEventDeltaTime(0, 500, caller, area, 17, {bag, position})`: the 16-byte record the
    /// area's handler reads (+0 the bag's id, +4 the position, float bits).
    fn post_bag_event(&mut self, caller: u32, area: u32, bag: u32, position: [u32; 3]);
}

/// (`this` the creature): the placeables.2da row its bag looks like. bodybag.2da's
/// Appearance for its own BodyBag row; where that has none, the row appearance.2da's Body_Bag
/// gives (0 if missing) and that row's Appearance; 3 where that has none either.
pub fn creature_bag_appearance<W: BagTables + ?Sized>(w: &W, creature: u32) -> Answer<i32> {
    let own = i32::from(w.creature_body_bag(creature));
    if let Some(v) = w.int_entry(BagTable::BodyBag, own, "Appearance")? {
        return Ok(v);
    }
    let row = w.int_entry(BagTable::Appearance, i32::from(w.creature_appearance_type(creature)), "Body_Bag")?.unwrap_or(0);
    Ok(w.int_entry(BagTable::BodyBag, row, "Appearance")?.unwrap_or(3))
}

/// `CSWSPlaceable::GetBodyBagAppearance`: the same walk from the
/// placeable's, but the second step reads appearance.2da's "BodyBag" column at the row of
/// the placeable's own (the engine does: a placeable's appearance indexes placeables.2da, so
/// this is what the game computes, not what it means), and the answer is cut to a byte.
pub fn placeable_bag_appearance<W: BagTables + ?Sized>(w: &W, placeable: u32) -> Answer<i32> {
    let own = i32::from(w.placeable_body_bag(placeable));
    if let Some(v) = w.int_entry(BagTable::BodyBag, own, "Appearance")? {
        return Ok(v & 0xff);
    }
    let row = w.int_entry(BagTable::Appearance, w.placeable_appearance(placeable) as i32, "BodyBag")?.unwrap_or(0);
    Ok(w.int_entry(BagTable::BodyBag, row, "Appearance")?.unwrap_or(3) & 0xff)
}

pub fn placeable_item_count<W: World + ?Sized>(w: &W, placeable: u32, droppable: bool) -> Answer<u32> {
    if !w.placeable_has_inventory(placeable) || !w.placeable_has_repo(placeable) {
        return Ok(0);
    }
    let repo = w.placeable_repo(placeable)?;
    let mut count = 0;
    for id in w.repo_ids(repo)? {
        if w.item_exists(id) && (!droppable || w.item_flags(id) & flags::DROPABLE != 0) {
            count += 1;
        }
    }
    Ok(count)
}

/// `CSWSPlaceable::LoadBodyBag(appearance)` on a placeable just made: placeables.2da's
/// StrRef for the row names it (0 where missing), then the fields of [`LoadedBag`]. Always
/// answers true.
pub fn load_body_bag<W: BagWorld + ?Sized>(w: &mut W, bag: u32, appearance: i32) -> Answer<bool> {
    let strref = w.int_entry(BagTable::Placeables, appearance, "StrRef")?.unwrap_or(0) as u32;
    w.load_bag(bag, &LoadedBag::new(appearance, strref));
    Ok(true)
}

/// `CSWSObject::SpawnBodyBag` on a creature or a placeable (`object` its id): the bag's id, or
/// OBJECT_INVALID where it leaves none - another type of object, no area, a creature whose
/// row isn't a corpse and that holds nothing droppable and no gold, a placeable with no items.
pub fn spawn_body_bag<W: BagWorld + ?Sized>(w: &mut W, object: u32) -> Answer<u32> {
    let creature = match w.kind(object) {
        Some(Kind::Creature) => true,
        Some(Kind::Placeable) => false,
        _ => return Ok(INVALID),
    };
    w.tell_players_object_gone(object);
    let Some(area) = w.area_of(object) else { return Ok(INVALID) };
    let mut corpse = false;
    let appearance;
    if creature {
        appearance = creature_bag_appearance(w, object)?;
        let mut row = i32::from(w.creature_body_bag(object));
        if row == 0 {
            row = w.int_entry(BagTable::Appearance, i32::from(w.creature_appearance_type(object)), "BODY_BAG")?.unwrap_or(0);
        }
        if let Some(v) = w.int_entry(BagTable::BodyBag, row, "Corpse")? {
            corpse = v != 0;
        }
        if !corpse && droppable_count(w, object, 1, 0, 0)? == 0 && w.gold(object)? == 0 {
            return Ok(INVALID);
        }
    } else {
        if placeable_item_count(w, object, false)? == 0 {
            return Ok(INVALID);
        }
        appearance = placeable_bag_appearance(w, object)?;
    }
    let bag = w.new_placeable()?;
    if !load_body_bag(w, bag, appearance)? {
        w.delete_placeable(bag);
        return Ok(INVALID);
    }
    // The answer (how many items the bag took) isn't looked at.
    let _ = acquire_items_from_object(w, bag, object, 1)?;
    let position = w.position_of(object);
    let own_row = if creature { w.creature_body_bag(object) } else { w.placeable_body_bag(object) };
    let name_strref = w.int_entry(BagTable::BodyBag, i32::from(own_row), "Name")?.map(|v| v as u32);
    let held = w.repo_ids(w.placeable_repo(bag)?)?.len();
    let marks = BagMarks {
        is_body_bag: 1,
        owner: creature.then_some(object),
        name_strref,
        is_corpse: corpse as u32,
        die_when_empty: (!corpse) as u32,
        has_inventory: (corpse && held == 0).then_some(0),
        plot: (!corpse) as u32,
        orientation: bag_orientation(w.orientation_of(object)),
        party_interact: 1,
    };
    w.finish_bag(bag, &marks);
    w.post_bag_event(object, area, bag, position);
    Ok(bag)
}


/// The constant at (a double): 180 / pi as a float.
const DEGREES: f64 = 57.295_776_367_187_5;
/// The constant at (a double): pi / 180 as a float.
const RADIANS: f64 = 0.017_453_292_384_743_69;

/// `Pitch(vector)`: the vector's elevation in degrees. y*y and x*x are stored as
/// floats, their sum too, then the square root (the CRT's, at double precision) as a float
/// atan2(z, that) as a float times `DEGREES`, stored as a float.
pub fn pitch(v: [f32; 3]) -> f32 {
    let [x, y, z] = v.map(f64::from);
    let yy = (y * y) as f32;
    let xx = (x * x) as f32;
    let sum = (f64::from(yy) + f64::from(xx)) as f32;
    let flat = f64::from(sum).sqrt() as f32;
    let angle = z.atan2(f64::from(flat)) as f32;
    (f64::from(angle) * DEGREES) as f32
}

/// `Yaw(vector)`: the vector's heading in degrees, atan2(-x, y) as a float times
/// `DEGREES` (0 when x and y are both 0).
pub fn yaw(v: [f32; 3]) -> f32 {
    if v[1] == 0.0 && v[0] == 0.0 {
        return 0.0;
    }
    let heading = f64::from(-v[0]).atan2(f64::from(v[1])) as f32;
    (f64::from(heading) * DEGREES) as f32
}

/// `vector_magnitude`-based `normalize` of a vector, as the quaternion constructor
/// calls it (and tsl-render's vfx_object.rs, 1202's facing).
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let [x, y, z] = v.map(f64::from);
    let squares = (z * z + (y * y + x * x)) as f32;
    let magnitude = f64::from(squares).sqrt() as f32;
    if f64::from(magnitude) >= 1e-9 || magnitude.is_nan() {
        let scale = (1.0 / f64::from(magnitude)) as f32;
        v.map(|c| (f64::from(c) * f64::from(scale)) as f32)
    } else {
        [1.0, 0.0, 0.0]
    }
}

fn quaternion(axis: [f32; 3], angle: f32) -> [f32; 4] {
    if angle == 0.0 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let axis = normalize(axis);
    let half = (f64::from(angle) / 2.0) as f32;
    let w = f64::from(half).cos() as f32;
    let s = f64::from(half).sin() as f32;
    let [x, y, z] = axis.map(|a| (f64::from(s) * f64::from(a)) as f32);
    [w, x, y, z]
}

fn multiply(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [aw, ax, ay, az] = a.map(f64::from);
    let [bw, bx, by, bz] = b.map(f64::from);
    [
        (((aw * bw - ax * bx) - ay * by) - az * bz) as f32,
        ((az * by + (aw * bx + ax * bw)) - ay * bz) as f32,
        (ax * bz + (aw * by + (ay * bw - az * bx))) as f32,
        (aw * bz + ((ay * bx + az * bw) - ax * by)) as f32,
    ]
}

/// `YawPitchRoll(out, yaw, pitch, roll)`, degrees in, (w, x, y, z) out: each angle is
/// scaled to radians as a float, then (pitch about X) * (yaw about Z), then (roll about Y) times
/// that.
pub fn yaw_pitch_roll(yaw: f32, pitch: f32, roll: f32) -> [f32; 4] {
    let radians = |degrees: f32| (f64::from(degrees) * RADIANS) as f32;
    let (roll, yaw, pitch) = (radians(roll), radians(yaw), radians(pitch));
    let about_x = quaternion([1.0, 0.0, 0.0], pitch);
    let about_z = quaternion([0.0, 0.0, 1.0], yaw);
    let turned = multiply(about_x, about_z);
    let about_y = quaternion([0.0, 1.0, 0.0], roll);
    multiply(about_y, turned)
}

/// The quaternion SpawnBodyBag hands `CSWSPlaceable::SetOrientation`:
/// `YawPitchRoll(Yaw(o), Pitch(o), 0.0)` of the source's orientation vector.
pub fn bag_orientation(o: [f32; 3]) -> [f32; 4] {
    yaw_pitch_roll(yaw(o), pitch(o), 0.0)
}
