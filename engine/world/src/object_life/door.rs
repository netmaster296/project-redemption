use super::{Declined, Field, Freed, Life, Store, Template, Update, Value, base, delete_tail, difficulty_adjustment, object_fields, store, trap_dc_byte, trap_dc_int, unlock_dc};
use crate::door::Door;
use crate::object::{Object, ObjectId};

/// CSWSDoor's size, the dispatch table and CSWSObject's object type.
pub const SIZE: usize = 0x424;
pub const VTABLE: u32 = 0x0099_770c;
pub const OBJECT_TYPE: u8 = 0x0a;
pub const ANIMATION: u32 = 0x2726;
/// The animations SetOpenState plays for the states 0 to 3, and the busted static door's.
pub const STATE_ANIMATIONS: [u32; 4] = [0x2726, 0x2742, 0x2743, 0x2758];
pub const BUSTED: u32 = 0x27a9;
pub const WALKMESHES: usize = 3;
/// The heartbeat interval and OnHeartbeat's slot.
pub const HEARTBEAT_MS: u32 = 6000;
pub const ON_OPEN: usize = 0;
pub const ON_HEARTBEAT: usize = 5;

pub mod field {
    pub const SCRIPTS: u16 = 0x268;
    pub const APPEARANCE: u16 = 0x2e0;
    pub const GENERIC_TYPE: u16 = 0x2e1;
    pub const CONVERSATION: u16 = 0x2e2;
    pub const BEARING: u16 = 0x2f4;
    pub const FACTION: u16 = 0x2f8;
    pub const FORT: u16 = 0x2fc;
    pub const REF: u16 = 0x2fd;
    pub const WILL: u16 = 0x2fe;
    pub const OPEN_LOCK_DC: u16 = 0x2ff;
    pub const CLOSE_LOCK_DC: u16 = 0x300;
    pub const SECRET_DOOR_DC: u16 = 0x301;
    pub const HARDNESS: u16 = 0x302;
    pub const LOCKED: u16 = 0x304;
    pub const LOCKABLE: u16 = 0x308;
    pub const OPEN_LOCK_DIFF: u16 = 0x30c;
    pub const OPEN_LOCK_DIFF_MOD: u16 = 0x30d;
    pub const OWNER_DEMOLITIONS: u16 = 0x310;
    pub const USE_TWEAK_COLOR: u16 = 0x314;
    pub const TWEAK_COLOR: u16 = 0x318;
    pub const OPEN_STATE: u16 = 0x31c;
    pub const CURRENT_OPEN_STATE: u16 = 0x31d;
    pub const KEY_NAME: u16 = 0x320;
    pub const KEY_REQUIRED: u16 = 0x328;
    pub const TRAP_LIST: u16 = 0x32c;
    pub const TRAP_FLAG: u16 = 0x338;
    pub const DISARM_DC: u16 = 0x33c;
    pub const DETECT_DC: u16 = 0x33d;
    pub const AUTO_REMOVE_KEY: u16 = 0x340;
    pub const DWORD_344: u16 = 0x344;
    pub const TRAP_TYPE: u16 = 0x348;
    pub const TRAP_DISARMABLE: u16 = 0x34c;
    pub const TRAP_DETECTABLE: u16 = 0x350;
    pub const TRAP_ONE_SHOT: u16 = 0x354;
    pub const VISIBLE_MODEL: u16 = 0x358;
    pub const HEARTBEAT_DAY: u16 = 0x35c;
    pub const HEARTBEAT_TIME: u16 = 0x360;
    pub const LAST_LOCKED: u16 = 0x364;
    pub const LAST_UNLOCKED: u16 = 0x368;
    pub const LAST_OPENED: u16 = 0x36c;
    pub const LAST_CLOSED: u16 = 0x370;
    pub const LAST_USED: u16 = 0x374;
    pub const LAST_DISARMED: u16 = 0x378;
    pub const WALKMESHES: u16 = 0x37c;
    pub const BOX_MIN: u16 = 0x388;
    pub const BOX_MAX: u16 = 0x394;
    pub const OUTLINE: u16 = 0x3a0;
    pub const OUTLINE_COUNT: u16 = 0x3d0;
    pub const LINKED_TO_FLAGS: u16 = 0x3d4;
    pub const LINKED_TO: u16 = 0x3d8;
    pub const LINKED_TO_MODULE: u16 = 0x3e0;
    pub const LINKED_DOOR: u16 = 0x3e8;
    pub const LOC_NAME: u16 = 0x3ec;
    pub const DESCRIPTION: u16 = 0x3f4;
    pub const LOAD_SCREEN_ID: u16 = 0x3fc;
    pub const QUATERNION: u16 = 0x400;
    pub const STATIC: u16 = 0x410;
    pub const PRECISE_USE: u16 = 0x414;
    pub const TRANSITION_DESTINATION: u16 = 0x418;
    pub const TRAP_TRIGGER: u16 = 0x420;
}

/// The fields of CSWSDoor that tsl-world's `Door` (what the loaders read) doesn't hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoorLife {
    pub dword_344: u32,
    pub last_heartbeat: (u32, u32),
    pub last: [u32; 6],
    /// : whether each walkmesh pointer is set.
    pub walkmeshes: [bool; WALKMESHES],
    pub box_min: [u32; 3],
    pub box_max: [u32; 3],
    /// (float bits): the closed walkmesh's outline, four corners.
    pub outline: [[u32; 3]; 4],
    /// : the outline's corner count (4 once AddToArea found the box, 0 after the
    /// destructor).
    pub outline_count: u32,
    pub linked_door: u32,
    /// : the trap's trigger.
    pub trap_trigger: u32,
}

impl Default for DoorLife {
    fn default() -> DoorLife {
        DoorLife {
            dword_344: 0,
            last_heartbeat: (0, 0),
            last: [super::INVALID; 6],
            walkmeshes: [false; WALKMESHES],
            box_min: [0; 3],
            box_max: [0; 3],
            outline: [[0; 3]; 4],
            outline_count: 0,
            linked_door: super::INVALID,
            trap_trigger: 0,
        }
    }
}

/// The constructor's own stores, in its order; the four outline corners
/// are a loop of four 12-byte vectors. The fifteen scripts' operator=
/// ("default"), KeyName's operator=("") and the member constructors are calls.
pub const STORES: [Store; 64] = [
    store(0x0061_6ab8, 0x000, 4, VTABLE),
    store(0x0061_6b23, field::BOX_MIN, 4, 0),
    store(0x0061_6b2a, field::BOX_MIN + 4, 4, 0),
    store(0x0061_6b32, field::BOX_MIN + 8, 4, 0),
    store(0x0061_6b46, field::BOX_MAX, 4, 0),
    store(0x0061_6b4d, field::BOX_MAX + 4, 4, 0),
    store(0x0061_6b55, field::BOX_MAX + 8, 4, 0),
    Store { at: 0x0061_6b7a, offset: field::OUTLINE, width: 4, value: 0, repeat: (12, 4) },
    Store { at: 0x0061_6b81, offset: field::OUTLINE + 4, width: 4, value: 0, repeat: (12, 4) },
    Store { at: 0x0061_6b89, offset: field::OUTLINE + 8, width: 4, value: 0, repeat: (12, 4) },
    store(0x0061_6bef, field::QUATERNION + 12, 4, 0),
    store(0x0061_6bf7, field::QUATERNION + 8, 4, 0),
    store(0x0061_6bff, field::QUATERNION + 4, 4, 0),
    store(0x0061_6c07, field::QUATERNION, 4, 0x3f80_0000),
    store(0x0061_6c3f, base::ANIMATION, 4, ANIMATION),
    store(0x0061_6c4c, field::LAST_OPENED, 4, super::INVALID),
    store(0x0061_6c59, field::LAST_CLOSED, 4, super::INVALID),
    store(0x0061_6c66, field::LAST_LOCKED, 4, super::INVALID),
    store(0x0061_6c73, field::LAST_UNLOCKED, 4, super::INVALID),
    store(0x0061_6c80, field::LAST_DISARMED, 4, super::INVALID),
    store(0x0061_6c8d, field::LAST_USED, 4, super::INVALID),
    store(0x0061_6ccb, field::APPEARANCE, 1, 0),
    store(0x0061_6cd5, field::GENERIC_TYPE, 1, 0),
    store(0x0061_6cdf, field::AUTO_REMOVE_KEY, 4, 0),
    store(0x0061_6cec, field::DISARM_DC, 1, 0),
    store(0x0061_6cf6, field::DETECT_DC, 1, 0),
    store(0x0061_6d00, field::TRAP_FLAG, 4, 0),
    store(0x0061_6d0d, field::DWORD_344, 4, 0),
    store(0x0061_6d1a, field::TRAP_TYPE, 1, 0xff),
    store(0x0061_6d24, field::TRAP_DETECTABLE, 4, 1),
    store(0x0061_6d31, field::TRAP_DISARMABLE, 4, 1),
    store(0x0061_6d3e, field::TRAP_ONE_SHOT, 4, 1),
    store(0x0061_6d4d, field::BEARING, 4, 0),
    store(0x0061_6d56, field::FACTION, 4, 0),
    store(0x0061_6d63, field::FORT, 1, 0),
    store(0x0061_6d6d, field::REF, 1, 0),
    store(0x0061_6d77, field::WILL, 1, 0),
    store(0x0061_6d94, field::KEY_REQUIRED, 4, 0),
    store(0x0061_6da1, field::OPEN_LOCK_DC, 1, 0),
    store(0x0061_6dab, field::CLOSE_LOCK_DC, 1, 0),
    store(0x0061_6db5, field::SECRET_DOOR_DC, 1, 0),
    store(0x0061_6dbf, field::HARDNESS, 1, 0),
    store(0x0061_6dc9, field::LOCKED, 4, 0),
    store(0x0061_6dd6, field::LOCKABLE, 4, 0),
    store(0x0061_6de3, field::OPEN_STATE, 1, 0),
    store(0x0061_6ded, field::CURRENT_OPEN_STATE, 1, 0),
    store(0x0061_6df7, field::VISIBLE_MODEL, 4, 1),
    store(0x0061_6e04, field::OPEN_LOCK_DIFF, 1, 1),
    store(0x0061_6e0e, field::OPEN_LOCK_DIFF_MOD, 1, 0),
    store(0x0061_6e18, field::OWNER_DEMOLITIONS, 4, 0),
    store(0x0061_6e25, field::USE_TWEAK_COLOR, 1, 0),
    store(0x0061_6e2f, field::TWEAK_COLOR, 4, 0),
    store(0x0061_6e3c, field::HEARTBEAT_DAY, 4, 0),
    store(0x0061_6e49, field::HEARTBEAT_TIME, 4, 0),
    store(0x0061_6e56, field::LINKED_TO_FLAGS, 1, 0),
    store(0x0061_6e60, field::LINKED_DOOR, 4, super::INVALID),
    store(0x0061_6e73, field::WALKMESHES, 4, 0),
    store(0x0061_6e87, field::WALKMESHES + 4, 4, 0),
    store(0x0061_6e9a, field::WALKMESHES + 8, 4, 0),
    store(0x0061_6ea8, field::OUTLINE_COUNT, 4, 0),
    store(0x0061_6eb7, field::LOAD_SCREEN_ID, 2, 0),
    store(0x0061_6ec1, field::STATIC, 4, 0),
    store(0x0061_6ece, field::PRECISE_USE, 4, 0),
    store(0x0061_6edb, field::TRAP_TRIGGER, 4, 0),
];

/// What the constructor asks of the rest of the server.
pub trait Construct {
    /// CSWSObject::CSWSObject(type, id, 0): the id the object took.
    fn object(&mut self, kind: u8, id: u32) -> u32;
    /// CServerAIMaster::AddObject(the door, 0).
    fn ai_add(&mut self, level: u32);
}

pub fn construct<C: Construct + ?Sized>(env: &mut C, id: u32) -> (Door, DoorLife) {
    let id = env.object(OBJECT_TYPE, id);
    env.ai_add(0);
    (Door::new(ObjectId(id)), DoorLife::default())
}

/// What the constructor leaves in the door, by offset.
pub fn constructed(d: &Door, l: &DoorLife) -> Vec<Field> {
    let mut out = vec![(0x000, Value::Dword(VTABLE))];
    out.extend(object_fields(&d.object));
    out.push((base::PC_LEVEL, Value::Byte(d.pc_level_at_spawn)));
    for (i, s) in d.scripts.iter().enumerate() {
        out.push((field::SCRIPTS + 8 * i as u16, Value::Text(s.clone())));
    }
    out.extend([
        (field::APPEARANCE, Value::Byte(d.appearance)),
        (field::GENERIC_TYPE, Value::Byte(d.generic_type)),
        (field::CONVERSATION, Value::ResRef(d.conversation)),
        (field::BEARING, Value::Float(d.bearing)),
        (field::FACTION, Value::Dword(d.faction)),
        (field::FORT, Value::Byte(d.fort)),
        (field::REF, Value::Byte(d.reflex)),
        (field::WILL, Value::Byte(d.will)),
        (field::OPEN_LOCK_DC, Value::Byte(d.open_lock_dc)),
        (field::CLOSE_LOCK_DC, Value::Byte(d.close_lock_dc)),
        (field::SECRET_DOOR_DC, Value::Byte(d.secret_door_dc)),
        (field::HARDNESS, Value::Byte(d.hardness)),
        (field::LOCKED, Value::Dword(d.locked)),
        (field::LOCKABLE, Value::Dword(d.lockable)),
        (field::OPEN_LOCK_DIFF, Value::Byte(d.open_lock_diff)),
        (field::OPEN_LOCK_DIFF_MOD, Value::Byte(d.open_lock_diff_mod)),
        (field::OWNER_DEMOLITIONS, Value::Dword(d.owner_demolitions)),
        (field::USE_TWEAK_COLOR, Value::Byte(d.use_tweak_color)),
        (field::TWEAK_COLOR, Value::Dword(d.tweak_color)),
        (field::OPEN_STATE, Value::Byte(d.open_state)),
        (field::CURRENT_OPEN_STATE, Value::Byte(d.current_open_state)),
        (field::KEY_NAME, Value::Text(d.key_name.clone())),
        (field::KEY_REQUIRED, Value::Dword(d.key_required)),
        (field::TRAP_LIST, Value::EmptyList),
        (field::TRAP_FLAG, Value::Dword(d.trap_flag)),
        (field::DISARM_DC, Value::Byte(d.disarm_dc)),
        (field::DETECT_DC, Value::Byte(d.trap_detect_dc)),
        (field::AUTO_REMOVE_KEY, Value::Dword(d.auto_remove_key)),
        (field::DWORD_344, Value::Dword(l.dword_344)),
        (field::TRAP_TYPE, Value::Byte(d.trap_type)),
        (field::TRAP_DISARMABLE, Value::Dword(d.trap_disarmable)),
        (field::TRAP_DETECTABLE, Value::Dword(d.trap_detectable)),
        (field::TRAP_ONE_SHOT, Value::Dword(d.trap_one_shot)),
        (field::VISIBLE_MODEL, Value::Dword(d.visible_model)),
        (field::HEARTBEAT_DAY, Value::Dword(l.last_heartbeat.0)),
        (field::HEARTBEAT_TIME, Value::Dword(l.last_heartbeat.1)),
    ]);
    for (i, id) in l.last.iter().enumerate() {
        out.push((field::LAST_LOCKED + 4 * i as u16, Value::Dword(*id)));
    }
    for (i, set) in l.walkmeshes.iter().enumerate() {
        // Only a NULL pointer is a value the constructor fixes.
        if !set {
            out.push((field::WALKMESHES + 4 * i as u16, Value::Dword(0)));
        }
    }
    for i in 0..3u16 {
        out.push((field::BOX_MIN + 4 * i, Value::Float(l.box_min[i as usize])));
        out.push((field::BOX_MAX + 4 * i, Value::Float(l.box_max[i as usize])));
    }
    for (c, corner) in l.outline.iter().enumerate() {
        for (i, v) in corner.iter().enumerate() {
            out.push((field::OUTLINE + 12 * c as u16 + 4 * i as u16, Value::Float(*v)));
        }
    }
    out.extend([
        (field::OUTLINE_COUNT, Value::Dword(l.outline_count)),
        (field::LINKED_TO_FLAGS, Value::Byte(d.linked_to_flags)),
        (field::LINKED_TO, Value::Text(d.linked_to.clone())),
        (field::LINKED_TO_MODULE, Value::Text(d.linked_to_module.clone())),
        (field::LINKED_DOOR, Value::Dword(l.linked_door)),
        (field::LOC_NAME, Value::EmptyLoc),
        (field::DESCRIPTION, Value::EmptyLoc),
        (field::LOAD_SCREEN_ID, Value::Word(d.load_screen_id)),
        (field::STATIC, Value::Dword(d.is_static)),
        (field::PRECISE_USE, Value::Dword(d.precise_use)),
        (field::TRANSITION_DESTINATION, Value::EmptyLoc),
        (field::TRAP_TRIGGER, Value::Dword(l.trap_trigger)),
    ]);
    for (i, q) in d.orientation_quaternion.iter().enumerate() {
        out.push((field::QUATERNION + 4 * i as u16, Value::Float(*q)));
    }
    out.sort_by_key(|f| f.0);
    out
}

pub fn dialog_resref(d: &Door) -> [u8; 16] {
    d.conversation
}

pub const fn first_name_offset() -> u16 {
    field::LOC_NAME
}

/// What the door's AddToArea and RemoveFromArea ask beyond [`Life`]: the area's static boxes
/// (CSWArea's, srv-obj-area-objects-rest's) and the walkmeshes (CSWCollisionMesh's).
pub trait Walkmeshes {
    /// CSWArea::AddStaticBoundingBox(id, &min, &max) on the area handed to AddToArea.
    fn add_static_box(&mut self, area: u32, id: u32, min: [f32; 3], max: [f32; 3]);
    /// CSWArea::RemoveStaticBoundingBox(id) on the area.
    fn remove_static_box(&mut self, area: u32, id: u32);
    /// Walkmesh `i` placed where the door stands: its the position, its the
    /// quaternion.
    fn place(&mut self, i: usize, position: [f32; 3], quaternion: [f32; 4]);
    /// CSWCollisionMesh::GetMeshBoundingBox(&min, &max) on walkmesh `i`: its answer
    /// `min` and `max` hold what the caller left in them and keep it when the mesh writes none.
    fn mesh_box(&mut self, i: usize, min: &mut [f32; 3], max: &mut [f32; 3]) -> u32;
    /// CSWCollisionMesh::GetMeshOutline(&a, &b, &c, &d) on walkmesh 0.
    fn mesh_outline(&mut self, corners: &mut [[f32; 3]; 4]);
    /// The debug flag (draw the door meshes): set, the engine renders them
    /// (CSWCollisionMesh::RenderMesh) and calls inside the box's loop.
    fn drawing(&mut self) -> bool;
}

pub fn mesh_bounding_box<W: Walkmeshes + ?Sized>(d: &Door, env: &mut W, position: [f32; 3]) -> Result<([f32; 3], [f32; 3], bool), Declined> {
    if env.drawing() {
        return Err(Declined("CSWSDoor::GetMeshBoundingBox: the debug flag draws the meshes"));
    }
    let quaternion = d.orientation_quaternion.map(f32::from_bits);
    let (mut min, mut max) = ([0.0f32; 3], [0.0f32; 3]);
    let (mut out_min, mut out_max) = ([0.0f32; 3], [0.0f32; 3]);
    let mut closed_ok = false;
    for i in 0..WALKMESHES {
        env.place(i, position, quaternion);
        let ok = env.mesh_box(i, &mut min, &mut max) != 0;
        if i == 0 {
            closed_ok = ok;
            (out_min, out_max) = (min, max);
        } else if ok {
            for k in 0..3 {
                if out_min[k] > min[k] {
                    out_min[k] = min[k];
                }
            }
            for k in 0..3 {
                if out_max[k] < max[k] {
                    out_max[k] = max[k];
                }
            }
        }
    }
    Ok((out_min, out_max, closed_ok))
}

pub fn mesh_outline<W: Walkmeshes + ?Sized>(d: &Door, env: &mut W, position: [f32; 3]) -> [[f32; 3]; 4] {
    env.place(0, position, d.orientation_quaternion.map(f32::from_bits));
    let mut corners = [[0.0f32; 3]; 4];
    env.mesh_outline(&mut corners);
    corners
}

/// CSWSDoor::RemoveFromArea: in an area, out of its object list, out of its trap list
/// when the id is there exactly once, and its static box removed; then no area and the position
/// (0, 0, 0) (`SetPosition(v, 1, 1, 0)`). GetArea is asked again for each use.
pub fn remove_from_area<L: Life + Walkmeshes + ?Sized>(o: &mut Object, env: &mut L) {
    let id = o.id.0;
    if env.area(o).is_some() {
        if let Some(area) = env.area(o) {
            env.area_removes(area, id);
        }
        if let Some(area) = env.area(o)
            && env.traps_count(area, id) == 1
            && let Some(area) = env.area(o)
        {
            env.traps_remove(area, id);
        }
        if let Some(area) = env.area(o) {
            env.remove_static_box(area, id);
        }
        if let Some(area) = env.area(o) {
            env.subareas_remove(area, id);
        }
    }
    env.set_area(o, None);
    env.set_position(o, [0.0; 3], 1, 1, 0);
}

pub fn add_to_area<L: Life + Walkmeshes + ?Sized>(d: &mut Door, l: &mut DoorLife, env: &mut L, area: Option<u32>, at: [f32; 3], flag: u32) -> Result<(), Declined> {
    remove_from_area(&mut d.object, env);
    let Some(area) = area else { return Ok(()) };
    let id = d.object.id.0;
    env.set_area(&mut d.object, Some(area));
    env.set_position(&mut d.object, at, 0, 1, 0);
    env.area_adds(area, id, flag);
    env.subareas_append(area, id);
    let position = d.object.position();
    let (min, max, closed_ok) = mesh_bounding_box(d, env, position)?;
    l.box_min = min.map(f32::to_bits);
    l.box_max = max.map(f32::to_bits);
    if closed_ok && d.open_state < 3 {
        env.add_static_box(area, id, min, max);
        l.outline = mesh_outline(d, env, position).map(|c| c.map(f32::to_bits));
        l.outline_count = 4;
    }
    Ok(())
}

/// CSWSDoor::~CSWSDoor: the dispatch table; RemoveFromArea when in an area; out of the AI
/// master's lists; with a module out of its lookup table; each walkmesh that is set destroyed and
/// deleted and its pointer cleared (0 to 2, the globals' order); the corner count 0. The strings
/// the trap list (Free) and ~CSWSObject are the language's.
pub fn destroy<L: Life + Walkmeshes + ?Sized>(d: &mut Door, l: &mut DoorLife, env: &mut L) {
    if env.area(&d.object).is_some() {
        remove_from_area(&mut d.object, env);
    }
    env.ai_remove(d.object.id.0);
    if env.module() {
        env.lookup_remove(&d.object.tag, d.object.id.0);
    }
    for i in 0..WALKMESHES {
        if l.walkmeshes[i] {
            env.free(Freed::DoorWalkmesh(i));
            l.walkmeshes[i] = false;
        }
    }
    l.outline_count = 0;
}

pub fn delete<L: Life + Walkmeshes + ?Sized>(d: &mut Door, l: &mut DoorLife, env: &mut L, flags: u32) {
    destroy(d, l, env);
    delete_tail(env, flags);
}

/// CSWSDoor::AIUpdate: the timer and the world time; 6 s or more since the last
/// heartbeat (the milliseconds, unsigned): if there was one (its time not 0) and the door is not
/// dead, PCLevelAtSpawn takes G_PC_LEVEL while it is 0 and OnHeartbeat runs; either way the
/// heartbeat is now. Then UpdateEffectList and RunActions. (A door's first update only stores
/// the time.)
pub fn ai_update<U: Update + ?Sized>(env: &mut U) {
    let timer = env.high_resolution_timer();
    let now = env.world_time();
    let last = env.last_heartbeat();
    let (_, ms) = env.subtract(now, last);
    if ms >= HEARTBEAT_MS {
        if last.1 != 0 && !env.is_dead() {
            if env.pc_level_at_spawn() == 0 {
                let level = env.pc_level();
                env.set_pc_level_at_spawn(level);
            }
            env.run_script(ON_HEARTBEAT);
        }
        env.set_last_heartbeat(now);
    }
    env.update_effect_list(now);
    env.run_actions(now, timer);
}

pub fn dead(d: &Door, object_dead: impl FnOnce() -> bool) -> bool {
    if d.object.plot != 0 { false } else { object_dead() }
}

/// What OpenDoor and the linked door ask of the server.
pub trait Doors {
    /// : the object, then its AsSWSObject's position; None
    /// when no object has the id.
    fn object_position(&mut self, id: u32) -> Option<[f32; 3]>;
    /// CServerExoApp::GetDoorByGameObjectID(id): whether it is a door.
    fn is_door(&mut self, id: u32) -> bool;
    /// on the module (&LinkedTo, 0): the first object with that tag (OBJECT_INVALID
    /// when none).
    fn find_by_tag(&mut self, tag: &[u8]) -> u32;
    fn object_exists(&mut self, id: u32) -> bool;
    /// The linked object's AsSWSDoor: whether it is a door.
    fn is_door_object(&mut self, id: u32) -> bool;
    /// SetOpenState(state, keep) on the door with this id (the linked door).
    fn set_open_state(&mut self, id: u32, state: u8, keep: bool);
    /// : the last call OpenDoor makes
    /// which an implementor may run once it has put the door back.
    fn run_script(&mut self, slot: usize);
}

pub fn is_linked(d: &Door) -> bool {
    matches!(d.linked_to_flags, 1 | 2)
}

/// (no arguments): the door this one is linked to, when GetIsLinked: the cached id
/// when it is a door; else LinkedTo's first holder in the module's tag table, cached
/// when an object has that id. Answers the object's id (None: NULL).
pub fn linked_door<D: Doors + ?Sized>(d: &Door, l: &mut DoorLife, env: &mut D) -> Option<u32> {
    if !is_linked(d) {
        return None;
    }
    if env.is_door(l.linked_door) {
        return Some(l.linked_door);
    }
    l.linked_door = env.find_by_tag(&d.linked_to);
    env.object_exists(l.linked_door).then_some(l.linked_door)
}

pub fn open_door<D: Doors + ?Sized>(d: &mut Door, l: &mut DoorLife, env: &mut D, opener: u32) {
    let mut state = 2u8;
    if let Some(at) = env.object_position(opener) {
        let p = d.object.position();
        let away = [0, 1, 2].map(|i| (at[i] as f64 - p[i] as f64) as f32);
        if crate::object::dot(away, d.object.orientation()) > 0.0 {
            state = 1;
        }
    }
    l.last[2] = opener;
    d.set_open_state(state, true);
    if let Some(linked) = linked_door(d, l, env)
        && env.is_door_object(linked)
    {
        env.set_open_state(linked, state, true);
    }
    env.run_script(ON_OPEN);
}

pub fn set_open_state(d: &mut Door, state: u8, keep: bool) {
    d.set_open_state(state, keep);
}

pub fn set_orientation(d: &mut Door, q: [f32; 4]) {
    d.set_orientation(q);
}

/// What asks of the area.
pub trait Commit {
    /// CSWSObject::GetArea: whether the door is in one.
    fn in_area(&mut self) -> bool;
    /// : the area's creatures
    /// moved out of the box.
    fn clear_box(&mut self, position: [f32; 3], min: [f32; 3], max: [f32; 3], closed: bool);
}

pub fn commit_open_state<C: Commit + ?Sized>(d: &mut Door, l: &DoorLife, env: &mut C) -> bool {
    let before = d.open_state;
    d.open_state = d.current_open_state;
    let changed = d.open_state != before;
    if changed && d.open_state != 3 && env.in_area() {
        env.clear_box(d.object.position(), l.box_min.map(f32::from_bits), l.box_max.map(f32::from_bits), d.open_state == 0);
    }
    changed
}

/// What PostProcess asks.
pub trait Finish {
    fn apply_hardness(&mut self, hardness: u8);
    /// genericdoors.2da's StaticAnim for the row (C2DA::GetCExoStringEntry on CSWRules
    /// ): None when it isn't there.
    fn static_anim(&mut self, row: u8) -> Option<Vec<u8>>;
}

/// CSWSDoor::PostProcess: with a Hardness above 0 the hardness effect; a door without
/// a visible model is destroyed (SetOpenState(3, 1)) and plot; a Static door whose StaticAnim is
/// "busted" (CompareNoCase; a missing cell reads "") plays 0x27a9.
pub fn post_process<F: Finish + ?Sized>(d: &mut Door, env: &mut F) {
    if d.hardness > 0 {
        env.apply_hardness(d.hardness);
    }
    if d.visible_model == 0 {
        d.set_open_state(3, true);
        d.object.plot = 1;
    }
    if d.is_static != 0 {
        let anim = env.static_anim(d.generic_type).unwrap_or_default();
        if anim.eq_ignore_ascii_case(b"busted") {
            d.object.set_animation(BUSTED);
        }
    }
}

/// (a door's detect DC): the stored byte plus the difficulty's adjustment
/// as an int, at least 1; the low byte.
pub fn detect_dc(d: &Door, difficulty: u8) -> u8 {
    trap_dc_int(d.trap_detect_dc as i32, difficulty_adjustment(difficulty)) as u8
}

/// (a door's disarm DC): the stored byte plus the adjustment, as a byte
/// at least 1.
pub fn disarm_dc(d: &Door, difficulty: u8) -> u8 {
    trap_dc_byte(d.disarm_dc, difficulty_adjustment(difficulty))
}

pub fn open_lock_dc(d: &Door, difficulty: u8) -> u8 {
    unlock_dc(false, d.open_lock_dc, d.open_lock_diff, d.open_lock_diff_mod, d.pc_level_at_spawn, difficulty_adjustment(difficulty))
}

/// The UTD's resource type and label.
pub const UTD: (u16, &[u8; 4]) = (0x7fa, b"UTD ");

pub fn load_from_template<T: Template + ?Sized>(t: &mut T, resref: &[u8; 16]) -> Result<u32, Declined> {
    let Some(there) = t.open(UTD.0, UTD.1, resref) else { return Err(Declined("CSWSDoor::LoadFromTemplate: operator new failed")) };
    if !there {
        t.close();
        return Ok(0);
    }
    let loaded = t.load();
    t.close();
    Ok(loaded)
}
