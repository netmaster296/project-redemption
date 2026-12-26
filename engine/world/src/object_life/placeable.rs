use super::{Declined, Field, Freed, Life, Store, Template, Update, Value, base, delete_tail, difficulty_adjustment, held, object_fields, store, trap_dc_byte, unlock_dc};
use crate::object::{self, Object, ObjectId};
use crate::placeable::Placeable;

/// CSWSPlaceable's size, the dispatch table and CSWSObject's object type.
pub const SIZE: usize = 0x4b0;
pub const VTABLE: u32 = 0x0099_6a34;
pub const OBJECT_TYPE: u8 = 9;
/// The heartbeat interval and OnHeartbeat's slot.
pub const HEARTBEAT_MS: u32 = 6000;
pub const ON_HEARTBEAT: usize = 4;
/// OnEndDialogue's slot.
pub const ON_END_DIALOGUE: usize = 15;
/// Degrees to radians as AddToArea multiplies.
pub const DEGREES: f64 = 0.017_453_292_384_743_69;

pub mod field {
    pub const LOC_NAME: u16 = 0x268;
    pub const APPEARANCE: u16 = 0x270;
    pub const DESCRIPTION: u16 = 0x274;
    pub const FACTION: u16 = 0x27c;
    pub const CONVERSATION: u16 = 0x280;
    pub const GROUND_PILE: u16 = 0x294;
    pub const HARDNESS: u16 = 0x298;
    pub const BEARING: u16 = 0x29c;
    pub const KEY_NAME: u16 = 0x2a4;
    pub const OPEN_LOCK_DC: u16 = 0x2b4;
    pub const OPEN_LOCK_DIFF: u16 = 0x2b6;
    pub const OPEN_LOCK_DIFF_MOD: u16 = 0x2b7;
    pub const OWNER_DEMOLITIONS: u16 = 0x2b8;
    pub const USE_TWEAK_COLOR: u16 = 0x2bc;
    pub const TWEAK_COLOR: u16 = 0x2c0;
    pub const DETECT_DC: u16 = 0x2c4;
    pub const DISARM_DC: u16 = 0x2cc;
    pub const TRAP_DISARMABLE: u16 = 0x2d0;
    pub const TRAP_DETECTABLE: u16 = 0x2d4;
    pub const TRAP_ONE_SHOT: u16 = 0x2d8;
    pub const DWORD_2DC: u16 = 0x2dc;
    pub const TRAP_TYPE: u16 = 0x2e0;
    pub const SCRIPTS: u16 = 0x2e4;
    pub const TRAP_LIST: u16 = 0x370;
    pub const HAS_INVENTORY: u16 = 0x37c;
    pub const USEABLE: u16 = 0x380;
    pub const DWORD_384: u16 = 0x384;
    pub const DIE_WHEN_EMPTY: u16 = 0x38c;
    pub const OPEN: u16 = 0x390;
    pub const PRECISE_USE: u16 = 0x394;
    pub const HOSTILE: u16 = 0x398;
    pub const STATIC_BOX: u16 = 0x39c;
    pub const HEARTBEAT_DAY: u16 = 0x3a0;
    pub const HEARTBEAT_TIME: u16 = 0x3a4;
    /// The last opened, closed, used, trap user, disarmed, locked and unlocked by.
    pub const LAST: u16 = 0x3a8;
    pub const REPOSITORY: u16 = 0x3c4;
    pub const WORD_3C8: u16 = 0x3c8;
    pub const WORD_3CA: u16 = 0x3ca;
    pub const DWORD_3CC: u16 = 0x3cc;
    pub const TEMPLATE: u16 = 0x3d0;
    pub const EFFECT_SPELL: u16 = 0x3e0;
    pub const LIGHT_ON: u16 = 0x3e4;
    pub const LIGHT_CHANGED: u16 = 0x3e8;
    pub const BODY_BAG: u16 = 0x3ec;
    pub const NEVER_STATIC: u16 = 0x3f4;
    pub const MESH: u16 = 0x3f8;
    pub const MESH_MODEL: u16 = 0x404;
    pub const MESH_POSITION: u16 = 0x418;
    pub const MESH_QUATERNION: u16 = 0x430;
    pub const QUATERNION: u16 = 0x480;
    pub const DWORD_490: u16 = 0x490;
    /// Cleared by OnEndDialog.
    pub const IN_DIALOG: u16 = 0x494;
    pub const IS_BODY_BAG: u16 = 0x498;
    pub const BODY_BAG_VISIBLE: u16 = 0x49c;
    pub const BODY_BAG_OF: u16 = 0x4a0;
    pub const IS_CORPSE: u16 = 0x4a4;
    pub const DWORD_4A8: u16 = 0x4a8;
    pub const TRAP_TRIGGER: u16 = 0x4ac;
}

/// The fields of CSWSPlaceable that tsl-world's `Placeable` (what the loaders read) doesn't hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceableLife {
    pub dword_2dc: u32,
    pub dword_384: u32,
    /// : a creature has the inventory open.
    pub open: u32,
    pub precise_use: u32,
    pub hostile: u32,
    /// : the area's static box index (-1: none).
    pub static_box: i32,
    pub last_heartbeat: (u32, u32),
    pub last: [u32; 7],
    pub word_3c8: u16,
    pub word_3ca: u16,
    pub dword_3cc: u32,
    /// : SetEffectSpellId's spell (-1).
    pub effect_spell: u32,
    /// (float bits): the surface mesh's model, position and quaternion as
    /// AddToArea left them.
    pub mesh_model: [u8; 16],
    pub mesh_position: [u32; 3],
    pub mesh_quaternion: [u32; 4],
    pub dword_490: u32,
    pub in_dialog: u32,
    pub body_bag_visible: u32,
    pub body_bag_of: u32,
    pub dword_4a8: u32,
    pub trap_trigger: u32,
}

impl Default for PlaceableLife {
    fn default() -> PlaceableLife {
        PlaceableLife {
            dword_2dc: 0,
            dword_384: 0,
            open: 0,
            precise_use: 0,
            hostile: 0,
            static_box: -1,
            last_heartbeat: (0, 0),
            last: [super::INVALID; 7],
            word_3c8: 0,
            word_3ca: 0,
            dword_3cc: super::INVALID,
            effect_spell: 0xffff_ffff,
            mesh_model: [0; 16],
            mesh_position: [0; 3],
            mesh_quaternion: [0; 4],
            dword_490: 0,
            in_dialog: 0,
            body_bag_visible: 1,
            body_bag_of: super::INVALID,
            dword_4a8: 0,
            trap_trigger: 0,
        }
    }
}

pub const STORES: [Store; 49] = [
    store(0x005e_ed88, 0x000, 4, VTABLE),
    store(0x005e_ee37, field::QUATERNION + 12, 4, 0),
    store(0x005e_ee3f, field::QUATERNION + 8, 4, 0),
    store(0x005e_ee47, field::QUATERNION + 4, 4, 0),
    store(0x005e_ee4f, field::QUATERNION, 4, 0x3f80_0000),
    store(0x005e_ee74, field::DWORD_384, 4, 0),
    store(0x005e_ee81, field::OPEN, 4, 0),
    store(0x005e_ee8e, field::HEARTBEAT_DAY, 4, 0),
    store(0x005e_ee9b, field::HEARTBEAT_TIME, 4, 0),
    store(0x005e_eea8, field::LAST + 0x10, 4, super::INVALID),
    store(0x005e_eeb5, field::LAST + 0x14, 4, super::INVALID),
    store(0x005e_eec2, field::LAST + 0x18, 4, super::INVALID),
    store(0x005e_eecf, field::LAST + 0x0c, 4, super::INVALID),
    store(0x005e_eedc, field::LAST, 4, super::INVALID),
    store(0x005e_eee9, field::LAST + 0x04, 4, super::INVALID),
    store(0x005e_eef6, field::LAST + 0x08, 4, super::INVALID),
    store(0x005e_ef4d, field::DWORD_2DC, 4, 0),
    store(0x005e_ef5a, field::TRAP_DETECTABLE, 4, 1),
    store(0x005e_ef67, field::TRAP_DISARMABLE, 4, 1),
    store(0x005e_ef74, field::TRAP_ONE_SHOT, 4, 1),
    store(0x005e_ef81, field::OPEN_LOCK_DC, 1, 0),
    store(0x005e_ef8b, field::OPEN_LOCK_DIFF, 1, 1),
    store(0x005e_ef95, field::OPEN_LOCK_DIFF_MOD, 1, 0),
    store(0x005e_ef9f, field::OWNER_DEMOLITIONS, 4, 0),
    store(0x005e_efac, field::USE_TWEAK_COLOR, 1, 0),
    store(0x005e_efb6, field::TWEAK_COLOR, 4, 0),
    store(0x005e_efc3, field::TRAP_TYPE, 1, 0xff),
    store(0x005e_efcd, field::GROUND_PILE, 4, 0),
    store(0x005e_efda, field::DIE_WHEN_EMPTY, 4, 0),
    store(0x005e_efe9, field::WORD_3C8, 2, 0),
    store(0x005e_eff5, field::WORD_3CA, 2, 0),
    store(0x005e_f005, field::DWORD_3CC, 4, super::INVALID),
    store(0x005e_f00e, field::STATIC_BOX, 4, 0xffff_ffff),
    store(0x005e_f032, field::EFFECT_SPELL, 4, 0xffff_ffff),
    store(0x005e_f041, field::BEARING, 4, 0),
    store(0x005e_f04a, field::LIGHT_ON, 4, 1),
    store(0x005e_f057, field::LIGHT_CHANGED, 4, 0),
    store(0x005e_f064, field::NEVER_STATIC, 4, 0),
    store(0x005e_f07a, field::NEVER_STATIC, 4, 1),
    store(0x005e_f087, field::BODY_BAG, 1, 0),
    store(0x005e_f091, field::DWORD_490, 4, 0),
    store(0x005e_f09e, field::IN_DIALOG, 4, 0),
    store(0x005e_f0ab, field::PRECISE_USE, 4, 0),
    store(0x005e_f0b8, field::IS_BODY_BAG, 4, 0),
    store(0x005e_f0c5, field::BODY_BAG_VISIBLE, 4, 1),
    store(0x005e_f0d2, field::BODY_BAG_OF, 4, super::INVALID),
    store(0x005e_f0df, field::IS_CORPSE, 4, 0),
    store(0x005e_f0ec, field::DWORD_4A8, 4, 0),
    store(0x005e_f0f9, field::TRAP_TRIGGER, 4, 0),
];

/// The constructor's store of the new repository's address: not a constant.
pub const REPOSITORY_STORE: u32 = 0x005e_ef44;

/// What the constructor asks of the rest of the server.
pub trait Construct {
    /// CSWSObject::CSWSObject(type, id, 0): the id the object took.
    fn object(&mut self, kind: u8, id: u32) -> u32;
    /// CServerAIMaster::AddObject(the placeable, 0).
    fn ai_add(&mut self, level: u32);
    fn new_repository(&mut self, owner: u32) -> Option<u32>;
}

pub fn construct<C: Construct + ?Sized>(env: &mut C, id: u32) -> (Placeable, PlaceableLife, Option<u32>) {
    let asked = id;
    let id = env.object(OBJECT_TYPE, id);
    env.ai_add(0);
    let repository = env.new_repository(id);
    let mut p = Placeable::new(ObjectId(id));
    // The constructor tests the id it was handed, not the one CSWSObject took.
    p.never_static = (asked == super::INVALID) as u32;
    (p, PlaceableLife::default(), repository)
}

/// What the constructor leaves in the placeable, by offset (the fields it writes).
pub fn constructed(p: &Placeable, l: &PlaceableLife) -> Vec<Field> {
    let mut out = vec![(0x000, Value::Dword(VTABLE))];
    out.extend(object_fields(&p.object));
    out.push((base::PC_LEVEL, Value::Byte(p.pc_level_at_spawn)));
    for (i, s) in p.scripts.iter().enumerate() {
        out.push((field::SCRIPTS + 8 * i as u16, Value::Text(s.clone())));
    }
    out.extend([
        (field::LOC_NAME, Value::EmptyLoc),
        (field::DESCRIPTION, Value::EmptyLoc),
        (field::CONVERSATION, Value::ResRef(p.conversation)),
        (field::GROUND_PILE, Value::Dword(p.ground_pile)),
        (field::BEARING, Value::Float(p.bearing)),
        (field::KEY_NAME, Value::Text(p.key_name.clone())),
        (field::OPEN_LOCK_DC, Value::Byte(p.open_lock_dc)),
        (field::OPEN_LOCK_DIFF, Value::Byte(p.open_lock_diff)),
        (field::OPEN_LOCK_DIFF_MOD, Value::Byte(p.open_lock_diff_mod)),
        (field::OWNER_DEMOLITIONS, Value::Dword(p.owner_demolitions)),
        (field::USE_TWEAK_COLOR, Value::Byte(p.use_tweak_color)),
        (field::TWEAK_COLOR, Value::Dword(p.tweak_color)),
        (field::TRAP_DISARMABLE, Value::Dword(p.trap_disarmable)),
        (field::TRAP_DETECTABLE, Value::Dword(p.trap_detectable)),
        (field::TRAP_ONE_SHOT, Value::Dword(p.trap_one_shot)),
        (field::DWORD_2DC, Value::Dword(l.dword_2dc)),
        (field::TRAP_TYPE, Value::Byte(p.trap_type)),
        (field::TRAP_LIST, Value::EmptyList),
        (field::DWORD_384, Value::Dword(l.dword_384)),
        (field::DIE_WHEN_EMPTY, Value::Dword(p.die_when_empty)),
        (field::OPEN, Value::Dword(l.open)),
        (field::PRECISE_USE, Value::Dword(l.precise_use)),
        (field::STATIC_BOX, Value::Dword(l.static_box as u32)),
        (field::HEARTBEAT_DAY, Value::Dword(l.last_heartbeat.0)),
        (field::HEARTBEAT_TIME, Value::Dword(l.last_heartbeat.1)),
    ]);
    for (i, id) in l.last.iter().enumerate() {
        out.push((field::LAST + 4 * i as u16, Value::Dword(*id)));
    }
    out.extend([
        (field::WORD_3C8, Value::Word(l.word_3c8)),
        (field::WORD_3CA, Value::Word(l.word_3ca)),
        (field::DWORD_3CC, Value::Dword(l.dword_3cc)),
        (field::TEMPLATE, Value::ResRef(p.template)),
        (field::EFFECT_SPELL, Value::Dword(l.effect_spell)),
        (field::LIGHT_ON, Value::Dword(p.light_on)),
        (field::LIGHT_CHANGED, Value::Dword(p.light_changed)),
        (field::BODY_BAG, Value::Byte(p.body_bag)),
        (field::NEVER_STATIC, Value::Dword(p.never_static)),
        (field::DWORD_490, Value::Dword(l.dword_490)),
        (field::IN_DIALOG, Value::Dword(l.in_dialog)),
        (field::IS_BODY_BAG, Value::Dword(p.is_body_bag)),
        (field::BODY_BAG_VISIBLE, Value::Dword(l.body_bag_visible)),
        (field::BODY_BAG_OF, Value::Dword(l.body_bag_of)),
        (field::IS_CORPSE, Value::Dword(p.is_corpse)),
        (field::DWORD_4A8, Value::Dword(l.dword_4a8)),
        (field::TRAP_TRIGGER, Value::Dword(l.trap_trigger)),
    ]);
    for (i, q) in p.orientation_quaternion.iter().enumerate() {
        out.push((field::QUATERNION + 4 * i as u16, Value::Float(*q)));
    }
    out.sort_by_key(|f| f.0);
    out
}

pub fn dialog_resref(p: &Placeable) -> [u8; 16] {
    p.conversation
}

pub fn effect_spell_id(l: &PlaceableLife) -> u32 {
    l.effect_spell
}

pub fn set_effect_spell_id(l: &mut PlaceableLife, id: u32) {
    l.effect_spell = id;
}

/// What the placeable's destructor, AddToArea and RemoveFromArea ask beyond [`Life`].
pub trait Placed {
    /// placeables.2da's C2DA::GetINTEntry(appearance, column, &local):
    /// what the local holds after it (the cell's value; for a cell it doesn't find, what the
    /// caller's uninitialized local held, which the implementor answers).
    fn placeable_int(&mut self, appearance: u32, column: &str) -> i32;
    /// placeables.2da's GetCExoStringEntry(appearance, "ModelName", &s) into an empty string.
    fn model_name(&mut self, appearance: u32) -> Vec<u8>;
    /// CSWCollisionMesh::LoadMesh(0) on the surface mesh, whose model
    /// is `model`: whether it loaded.
    fn load_mesh(&mut self, model: &[u8; 16]) -> bool;
    /// CSWCollisionMesh::GetMeshBoundingBox(&min, &max) on the surface mesh placed at
    /// `position` with `quaternion`; min and max start 0.0 and keep what the mesh doesn't write.
    fn mesh_box(&mut self, position: [f32; 3], quaternion: [f32; 4], min: &mut [f32; 3], max: &mut [f32; 3]) -> u32;
    /// The debug flag (draw the placeable meshes).
    fn drawing(&mut self) -> bool;
    /// CSWArea::AddStaticBoundingBox(id, &min, &max) on the area handed in: the box's
    /// index.
    fn add_static_box(&mut self, area: u32, id: u32, min: [f32; 3], max: [f32; 3]) -> i32;
    /// CSWArea::RemoveStaticBoundingBox(id) on the area.
    fn remove_static_box(&mut self, area: u32, id: u32);
    /// The destructor's body bag poke: CClientExoAppInternal::ServerToClientObjectId(creature)
    /// and CClientExoApp::GetCreatureByGameObjectID; a client creature's (its body bag)
    /// becomes OBJECT_INVALID.
    fn clear_client_body_bag(&mut self, creature: u32);
}

/// CSWSPlaceable::RemoveFromArea: in an area, its static box removed when it has one
/// and out of the area's object list; then no area and the
/// position (0, 0, 0) (`SetPosition(v, 1, 1, 0)`). GetArea is asked again for each use.
pub fn remove_from_area<L: Life + Placed + ?Sized>(o: &mut Object, l: &mut PlaceableLife, env: &mut L) {
    let id = o.id.0;
    if env.area(o).is_some() {
        if l.static_box >= 0 {
            if let Some(area) = env.area(o) {
                env.remove_static_box(area, id);
            }
            l.static_box = -1;
        }
        if let Some(area) = env.area(o) {
            env.area_removes(area, id);
        }
        if let Some(area) = env.area(o)
            && env.traps_count(area, id) == 1
            && let Some(area) = env.area(o)
        {
            env.traps_remove(area, id);
        }
    }
    env.set_area(o, None);
    env.set_position(o, [0.0; 3], 1, 1, 0);
}

pub fn add_to_area<L: Life + Placed + ?Sized>(p: &mut Placeable, l: &mut PlaceableLife, env: &mut L, area: Option<u32>, at: [f32; 3]) -> Result<(), Declined> {
    remove_from_area(&mut p.object, l, env);
    let Some(area) = area else { return Ok(()) };
    let id = p.object.id.0;
    env.set_area(&mut p.object, Some(area));
    env.set_position(&mut p.object, at, 0, 1, 0);
    l.precise_use = (env.placeable_int(p.appearance, "PreciseUse") == 1) as u32;
    l.hostile = (env.placeable_int(p.appearance, "Hostile") == 1) as u32;
    let model = object::resref_of_text(&env.model_name(p.appearance));
    l.mesh_model = model;
    if env.load_mesh(&model) {
        let position = p.object.position();
        l.mesh_position = p.object.position;
        let angle = (object::yaw(p.object.orientation()) as f64 * DEGREES) as f32;
        let quaternion = object::quaternion([0.0, 0.0, 1.0], angle);
        l.mesh_quaternion = quaternion.map(f32::to_bits);
        let (mut min, mut max) = ([0.0f32; 3], [0.0f32; 3]);
        env.mesh_box(position, quaternion, &mut min, &mut max);
        if env.drawing() {
            return Err(Declined("CSWSPlaceable::AddToArea: the debug flag draws the mesh"));
        }
        l.static_box = env.add_static_box(area, id, min, max);
    }
    let held_area = held(env, &p.object, "CSWSPlaceable::AddToArea: GetArea answered NULL")?;
    env.area_adds(held_area, id, 1);
    Ok(())
}

/// CSWSPlaceable::~CSWSPlaceable: the dispatch table; the item repository destroyed and
/// deleted when set, and cleared; RemoveFromArea when in an area; out of the AI master's lists
/// with a module out of its lookup table; a body bag's client creature forgets it. The surface
/// mesh, the trap list, the strings and ~CSWSObject are the language's.
pub fn destroy<L: Life + Placed + ?Sized>(p: &mut Placeable, l: &mut PlaceableLife, env: &mut L, repository: &mut Option<u32>) {
    if repository.take().is_some() {
        env.free(Freed::PlaceableRepository);
    }
    if env.area(&p.object).is_some() {
        remove_from_area(&mut p.object, l, env);
    }
    env.ai_remove(p.object.id.0);
    if env.module() {
        env.lookup_remove(&p.object.tag, p.object.id.0);
    }
    if p.is_body_bag != 0 {
        env.clear_client_body_bag(l.body_bag_of);
    }
}

pub fn delete<L: Life + Placed + ?Sized>(p: &mut Placeable, l: &mut PlaceableLife, env: &mut L, repository: &mut Option<u32>, flags: u32) {
    destroy(p, l, env, repository);
    delete_tail(env, flags);
}

/// The UTP's resource type and label.
pub const UTP: (u16, &[u8; 4]) = (0x7fc, b"UTP ");

pub fn load_from_template<T: Template + ?Sized>(t: &mut T, resref: &[u8; 16]) -> Result<u32, Declined> {
    let Some(there) = t.open(UTP.0, UTP.1, resref) else { return Err(Declined("CSWSPlaceable::LoadFromTemplate: operator new failed")) };
    if !there {
        t.close();
        return Ok(0);
    }
    t.load();
    t.close();
    Ok(1)
}

/// What the hardness effect asks: as the door's PostProcess, with the effect's cleared after
/// the two SetIntegers.
pub trait Hardness {
    /// `new CGameEffect(1)`, type 2, duration bits `& ~7 | 2`, SetInteger(0, 0x3fff)
    /// SetInteger(1, hardness), = 0, CSWSObject::ApplyEffect(effect, 0, 0), set
    /// around it.
    fn apply_hardness(&mut self, hardness: u8);
}

/// (named CSWSModule::AddObjectToLookupTable in the export; LoadPlaceable's and
/// LoadBodyBag's last call): with a Hardness above 0, the hardness effect.
pub fn hardness_effect<H: Hardness + ?Sized>(p: &Placeable, env: &mut H) {
    if p.hardness > 0 {
        env.apply_hardness(p.hardness);
    }
}

/// CSWSPlaceable::AIUpdate: the timer and the world time; 6 s or more since the last
/// heartbeat (the milliseconds, unsigned): if there was one (its time not 0) and the placeable is
/// not dead, PCLevelAtSpawn takes G_PC_LEVEL while it is 0 and OnHeartbeat runs; either way the
/// heartbeat is now. Less than 6 s: a placeable that never beat (time 0) and isn't dead runs
/// OnHeartbeat now and its time becomes 1 (the day kept). Then UpdateEffectList and RunActions.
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
    } else if last.1 == 0 && !env.is_dead() {
        env.run_script(ON_HEARTBEAT);
        env.set_last_heartbeat((last.0, 1));
    }
    env.update_effect_list(now);
    env.run_actions(now, timer);
}

/// (a placeable's detect DC): the stored byte plus the difficulty's
/// adjustment, as a byte, at least 1.
pub fn detect_dc(p: &Placeable, difficulty: u8) -> u8 {
    trap_dc_byte(p.trap_detect_dc, difficulty_adjustment(difficulty))
}

pub fn disarm_dc(p: &Placeable, difficulty: u8) -> u8 {
    trap_dc_byte(p.disarm_dc, difficulty_adjustment(difficulty))
}

pub fn open_lock_dc(p: &Placeable, difficulty: u8) -> u8 {
    unlock_dc(true, p.open_lock_dc, p.open_lock_diff, p.open_lock_diff_mod, p.pc_level_at_spawn, difficulty_adjustment(difficulty))
}

pub fn do_damage(p: &Placeable, amount: i32, damage: impl FnOnce(i32)) {
    if p.object.plot == 0 {
        damage(amount);
    }
}

/// target: no object with the id, an object that is not a CSWSObject (its
/// AsSWSObject answers NULL), or a CSWSObject's area (GetArea) and position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    None,
    NotObject,
    Object { area: Option<u32>, position: [f32; 3] },
}

/// What the placeable's cast asks.
pub trait Cast {
    fn target(&mut self, id: u32) -> Target;
    /// The placeable's own area (GetArea).
    fn own_area(&mut self) -> Option<u32>;
    /// CSWSObject::AddAction(0xf, 0xffff, (1, spell), (1, metamagic), (3, target), (2, x), (2, y)
    /// (2, z), (1, word), then six (0, NULL) pairs): the cast action queued.
    fn add_cast_action(&mut self, spell: u32, metamagic: u32, target: u32, at: [f32; 3], word: u32);
}

pub fn cast_spell<C: Cast + ?Sized>(env: &mut C, spell: u32, metamagic: u32, location: [f32; 3], target: u32, cheat: bool, domain: u8) -> u32 {
    let mut at = location;
    if target != super::INVALID {
        match env.target(target) {
            Target::None => return 0,
            Target::NotObject => {}
            Target::Object { area, position } => {
                if area != env.own_area() {
                    return 0;
                }
                at = position;
            }
        }
    }
    let mut word = domain as u32;
    if cheat {
        word |= 0x8000_0000;
    }
    env.add_cast_action(spell, metamagic, target, at, word);
    1
}

/// What the light asks.
pub trait Light {
    /// placeables.2da's GetINTEntry(appearance, "LightColor"): whether the cell was found.
    fn light_color_found(&mut self, appearance: u32) -> bool;
}

pub fn set_light<G: Light + ?Sized>(p: &mut Placeable, env: &mut G, on: u32) {
    if p.light_on != on && env.light_color_found(p.appearance) {
        p.light_changed = 1;
        p.light_on = on;
    }
}

pub fn light_is_on<G: Light + ?Sized>(p: &Placeable, env: &mut G) -> u32 {
    if env.light_color_found(p.appearance) { p.light_on } else { 0 }
}

/// What ClosePlaceableForAllPlayers asks.
pub trait Players {
    /// CServerExoApp::GetPlayerList walked from GetHead with GetNext: each node's player
    /// (CExoLinkedList::GetAtPos: None for an empty node), its CSWSPlayer::GetGameObject's id
    /// (None: no game object) and the id its points at (the object whose GUI it has open).
    fn players(&mut self) -> Vec<Option<(Option<u32>, u32)>>;
    /// CSWSPlaceable::CloseInventory(creature, 1) on this placeable.
    fn close_inventory(&mut self, creature: u32);
}

/// CSWSPlaceable::ClosePlaceableForAllPlayers: every player with a game object whose
/// open object is this placeable has it closed for its creature, with the take (1).
pub fn close_for_all_players<P: Players + ?Sized>(id: u32, env: &mut P) {
    for player in env.players() {
        if let Some((Some(creature), open)) = player
            && open == id
        {
            env.close_inventory(creature);
        }
    }
}

pub fn set_orientation(p: &mut Placeable, q: [f32; 4]) {
    p.set_orientation(q);
}

pub fn on_end_dialog(l: &mut PlaceableLife, run_script: impl FnOnce(usize)) {
    run_script(ON_END_DIALOGUE);
    l.in_dialog = 0;
}

/// CSWSPlaceable::GetClientPlaceable: CSWSObject::GetClientObject
/// then its dispatch table (AsClientPlaceable) when there is one; None for none. (`client` answers
/// the cast.)
pub fn client_placeable(client: impl FnOnce() -> Option<u32>, cast: impl FnOnce(u32) -> Option<u32>) -> Option<u32> {
    client().and_then(cast)
}
