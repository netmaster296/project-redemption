use super::{Declined, Field, Freed, Life, Store, Template, Update, Value, delete_tail, difficulty_adjustment, held, object_fields, store, trap_dc_int};
use crate::object::{Object, ObjectId};
use crate::trigger::Trigger;

/// CSWSTrigger's size, the dispatch table and CSWSObject's object type.
pub const SIZE: usize = 0x358;
pub const VTABLE: u32 = 0x0099_7884;
pub const OBJECT_TYPE: u8 = 7;
pub const ANIMATION: u32 = 0x2711;
/// The trap's animations: hidden (the constructor's SetAnimation) and seen.
pub const TRAP_HIDDEN: u32 = 0x279f;
pub const TRAP_SEEN: u32 = 0x27a0;
/// ranges.2da's TrapRadius row, whose PrimaryRange the constructor puts in the global.
pub const TRAP_RADIUS_ROW: i32 = 0x11;
/// The heartbeat interval (AIUpdate's `cmp ms, 0x1770; jb`).
pub const HEARTBEAT_MS: u32 = 6000;
pub const FRIENDLY: i32 = 0x5a;

/// The fields AIUpdate, AddToArea and the helpers read and write.
pub mod field {
    pub const USER_DEFINED_EVENT: u16 = 0x174;
    pub const NAME: u16 = 0x268;
    pub const LINKED_TO: u16 = 0x270;
    pub const LINKED_TO_MODULE: u16 = 0x278;
    pub const SCRIPTS: u16 = 0x284;
    pub const KEY_NAME: u16 = 0x2bc;
    pub const POINT_COUNT: u16 = 0x2c4;
    pub const POINTS: u16 = 0x2c8;
    pub const INDEX_COUNT: u16 = 0x2d4;
    pub const INDICES: u16 = 0x2d8;
    pub const LAST_ENTERED: u16 = 0x2dc;
    pub const LAST_EXITED: u16 = 0x2e0;
    pub const LAST_DISARMED: u16 = 0x2e4;
    /// The creatures that have found the trap (CExoArrayList<OBJECT_ID>).
    pub const FOUND_BY: u16 = 0x2e8;
    pub const IS_TRANSITION: u16 = 0x2f4;
    pub const FACTION: u16 = 0x2f8;
    pub const IS_TRAP: u16 = 0x2fc;
    pub const DETECTABLE: u16 = 0x300;
    pub const DISARMABLE: u16 = 0x304;
    /// Set: everyone sees the trap (AIUpdate shows it).
    pub const SHOWN: u16 = 0x308;
    pub const AUTO_REMOVE_KEY: u16 = 0x30c;
    pub const ONE_SHOT: u16 = 0x310;
    pub const TRAP_TYPE: u16 = 0x314;
    pub const DETECT_DC: u16 = 0x318;
    pub const DISARM_DC: u16 = 0x31c;
    pub const OWNER_DEMOLITIONS: u16 = 0x320;
    pub const HIGHLIGHT_HEIGHT: u16 = 0x324;
    pub const CREATOR: u16 = 0x328;
    /// cache: min x, max x, min y, max y.
    pub const BOUNDS: u16 = 0x32c;
    pub const CURSOR: u16 = 0x33c;
    pub const HEARTBEAT_TIME: u16 = 0x340;
    pub const HEARTBEAT_DAY: u16 = 0x344;
    pub const LOAD_SCREEN_ID: u16 = 0x348;
    pub const WORD_34A: u16 = 0x34a;
    pub const TRANSITION_DESTINATION: u16 = 0x34c;
    pub const SET_BY_PLAYER_PARTY: u16 = 0x354;
}

/// The fields of CSWSTrigger that tsl-world's `Trigger` (what the loaders read) doesn't hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggerLife {
    /// CSWSObject : the last user-defined event's number (the constructor clears it).
    pub user_defined_event: u32,
    pub last_entered: u32,
    pub last_exited: u32,
    pub last_disarmed: u32,
    /// : who has found the trap.
    pub found_by: Vec<u32>,
    pub shown: u32,
    pub bounds: [u32; 4],
    pub last_heartbeat: (u32, u32),
    pub word_34a: u16,
}

impl Default for TriggerLife {
    fn default() -> TriggerLife {
        TriggerLife { user_defined_event: 0, last_entered: super::INVALID, last_exited: super::INVALID, last_disarmed: super::INVALID, found_by: Vec::new(), shown: 0, bounds: [0; 4], last_heartbeat: (0, 0), word_34a: 0 }
    }
}

/// The constructor's own stores, in its order. The seven scripts' loop
/// (`operator=("default")` on + 8 * i), LinkedTo's and KeyName's `operator=("")`, the
/// CExoString/CExoLocString/CExoArrayList constructors and SetAnimation(0x279f) ( again and
/// the dirty flag 0) are calls.
pub const STORES: [Store; 36] = [
    store(0x0061_dd38, 0x000, 4, VTABLE),
    store(0x0061_ddf0, 0x0d8, 4, ANIMATION),
    store(0x0061_de75, field::POINT_COUNT, 4, 0),
    store(0x0061_de82, field::POINTS, 4, 0),
    store(0x0061_de8f, 0x2cc, 4, 0),
    store(0x0061_de9c, 0x2d0, 4, 0),
    store(0x0061_dea9, field::INDEX_COUNT, 4, 0),
    store(0x0061_deb6, field::INDICES, 4, 0),
    store(0x0061_dec3, field::USER_DEFINED_EVENT, 4, 0),
    store(0x0061_ded0, field::LAST_ENTERED, 4, super::INVALID),
    store(0x0061_dedd, field::LAST_EXITED, 4, super::INVALID),
    store(0x0061_deea, field::LAST_DISARMED, 4, super::INVALID),
    store(0x0061_def7, field::IS_TRANSITION, 4, 0),
    store(0x0061_df04, field::IS_TRAP, 4, 0),
    store(0x0061_df11, field::DETECTABLE, 4, 1),
    store(0x0061_df1e, field::DISARMABLE, 4, 1),
    store(0x0061_df2b, field::SHOWN, 4, 0),
    store(0x0061_df4b, field::AUTO_REMOVE_KEY, 4, 0),
    store(0x0061_df58, field::ONE_SHOT, 4, 1),
    store(0x0061_df65, field::TRAP_TYPE, 1, 0xff),
    store(0x0061_df6f, field::FACTION, 4, 0),
    store(0x0061_df7c, field::DETECT_DC, 4, 0),
    store(0x0061_df89, field::DISARM_DC, 4, 0),
    store(0x0061_df96, field::OWNER_DEMOLITIONS, 4, 0),
    store(0x0061_dfd6, field::BOUNDS, 4, 0),
    store(0x0061_dfe1, field::BOUNDS + 4, 4, 0),
    store(0x0061_dfec, field::BOUNDS + 8, 4, 0),
    store(0x0061_dff7, field::BOUNDS + 12, 4, 0),
    store(0x0061_e000, field::CURSOR, 1, 0),
    store(0x0061_e00a, field::HEARTBEAT_TIME, 4, 0),
    store(0x0061_e017, field::HEARTBEAT_DAY, 4, 0),
    store(0x0061_e024, field::CREATOR, 4, super::INVALID),
    store(0x0061_e037, field::HIGHLIGHT_HEIGHT, 4, 0x3dcc_cccd),
    store(0x0061_e042, field::LOAD_SCREEN_ID, 2, 0),
    store(0x0061_e04e, field::WORD_34A, 2, 0),
    store(0x0061_e058, field::SET_BY_PLAYER_PARTY, 4, 0),
];

/// What the constructor asks of the rest of the server.
pub trait Construct {
    /// CSWSObject::CSWSObject(type, id, 0): the id the object took.
    fn object(&mut self, kind: u8, id: u32) -> u32;
    /// CServerAIMaster::AddObject(the trigger, 0).
    fn ai_add(&mut self, level: u32);
    /// C2DA::GetFLOATEntry(row, "PrimaryRange", &global) on ranges.2da (CSWRules of the
    /// server's ): the value when found.
    fn primary_range(&mut self, row: i32) -> Option<f32>;
    /// The global : the trap radius InTrigger reads.
    fn set_trap_radius(&mut self, radius: f32);
}

pub fn construct<C: Construct + ?Sized>(env: &mut C, id: u32) -> (Trigger, TriggerLife) {
    let id = env.object(OBJECT_TYPE, id);
    env.ai_add(0);
    let found = env.primary_range(TRAP_RADIUS_ROW);
    env.set_trap_radius(found.unwrap_or(1.0));
    let mut t = Trigger::new(ObjectId(id));
    t.object.set_animation(TRAP_HIDDEN);
    (t, TriggerLife::default())
}

/// What the constructor leaves in the trigger, by offset (its fields as `Trigger::new` and
/// [`TriggerLife`] hold them, with SetAnimation's animation and dirty flag).
pub fn constructed(t: &Trigger, l: &TriggerLife) -> Vec<Field> {
    let mut out = vec![(0x000, Value::Dword(VTABLE))];
    out.extend(object_fields(&t.object));
    out.push((field::USER_DEFINED_EVENT, Value::Dword(l.user_defined_event)));
    out.push((field::NAME, Value::EmptyLoc));
    out.push((field::LINKED_TO, Value::Text(t.linked_to.clone())));
    out.push((field::LINKED_TO_MODULE, Value::Text(t.linked_to_module.clone())));
    for (i, s) in t.scripts.iter().enumerate() {
        out.push((field::SCRIPTS + 8 * i as u16, Value::Text(s.clone())));
    }
    out.push((field::KEY_NAME, Value::Text(t.key_name.clone())));
    out.extend([
        (field::POINT_COUNT, Value::Dword(t.points.len() as u32)),
        (field::POINTS, Value::Dword(0)),
        (0x2cc, Value::Dword(0)),
        (0x2d0, Value::Dword(0)),
        (field::INDEX_COUNT, Value::Dword(t.indices.len() as u32)),
        (field::INDICES, Value::Dword(0)),
        (field::LAST_ENTERED, Value::Dword(l.last_entered)),
        (field::LAST_EXITED, Value::Dword(l.last_exited)),
        (field::LAST_DISARMED, Value::Dword(l.last_disarmed)),
        (field::FOUND_BY, Value::EmptyList),
        (field::IS_TRANSITION, Value::Dword(t.is_transition)),
        (field::FACTION, Value::Dword(t.faction)),
        (field::IS_TRAP, Value::Dword(t.is_trap)),
        (field::DETECTABLE, Value::Dword(t.trap_detectable)),
        (field::DISARMABLE, Value::Dword(t.trap_disarmable)),
        (field::SHOWN, Value::Dword(l.shown)),
        (field::AUTO_REMOVE_KEY, Value::Dword(t.auto_remove_key)),
        (field::ONE_SHOT, Value::Dword(t.trap_one_shot)),
        (field::TRAP_TYPE, Value::Byte(t.trap_type)),
        (field::DETECT_DC, Value::Dword(t.detect_dc_mod)),
        (field::DISARM_DC, Value::Dword(t.disarm_dc_mod)),
        (field::OWNER_DEMOLITIONS, Value::Dword(t.owner_demolitions)),
        (field::HIGHLIGHT_HEIGHT, Value::Float(t.highlight_height)),
        (field::CREATOR, Value::Dword(t.creator)),
    ]);
    for (i, b) in l.bounds.iter().enumerate() {
        out.push((field::BOUNDS + 4 * i as u16, Value::Float(*b)));
    }
    out.extend([
        (field::CURSOR, Value::Byte(t.cursor)),
        (field::HEARTBEAT_TIME, Value::Dword(l.last_heartbeat.1)),
        (field::HEARTBEAT_DAY, Value::Dword(l.last_heartbeat.0)),
        (field::LOAD_SCREEN_ID, Value::Word(t.load_screen_id)),
        (field::WORD_34A, Value::Word(l.word_34a)),
        (field::TRANSITION_DESTINATION, Value::EmptyLoc),
        (field::SET_BY_PLAYER_PARTY, Value::Dword(t.set_by_player_party)),
    ]);
    out.sort_by_key(|f| f.0);
    out
}

pub const fn first_name_offset() -> u16 {
    field::NAME
}

pub fn script(t: &Trigger, slot: i32) -> Option<&[u8]> {
    if (0..7).contains(&slot) { Some(&t.scripts[slot as usize]) } else { None }
}

pub fn remove_from_area<L: Life + ?Sized>(o: &mut Object, env: &mut L) {
    let id = o.id.0;
    if env.area(o).is_some() {
        if let Some(area) = env.area(o) {
            env.area_removes(area, id);
        }
        if let Some(area) = env.area(o) {
            env.subareas_remove(area, id);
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

pub fn add_to_area<L: Life + ?Sized>(t: &mut Trigger, l: &mut TriggerLife, env: &mut L, area: Option<u32>, at: [f32; 3], flag: u32) -> Result<(), Declined> {
    remove_from_area(&mut t.object, env);
    let Some(area) = area else { return Ok(()) };
    let id = t.object.id.0;
    env.set_area(&mut t.object, Some(area));
    env.set_position(&mut t.object, at, 0, 1, 0);
    let held_area = held(env, &t.object, "CSWSTrigger::AddToArea: GetArea answered NULL")?;
    env.area_adds(held_area, id, flag);
    let held_area = held(env, &t.object, "CSWSTrigger::AddToArea: GetArea answered NULL")?;
    env.subareas_append(held_area, id);
    bounds(t, l)?;
    Ok(())
}

/// CSWSTrigger::~CSWSTrigger: the dispatch table; the points and indices
/// freed; RemoveFromArea when in an area; out of the AI master's
/// lists; with a module out of its lookup table. The strings, the found-by list (Free) and
/// ~CSWSObject are the language's.
pub fn destroy<L: Life + ?Sized>(t: &mut Trigger, env: &mut L) {
    env.free(Freed::TriggerPoints);
    env.free(Freed::TriggerIndices);
    t.points.clear();
    t.indices.clear();
    if env.area(&t.object).is_some() {
        remove_from_area(&mut t.object, env);
    }
    env.ai_remove(t.object.id.0);
    if env.module() {
        env.lookup_remove(&t.object.tag, t.object.id.0);
    }
}

pub fn delete<L: Life + ?Sized>(t: &mut Trigger, env: &mut L, flags: u32) {
    destroy(t, env);
    delete_tail(env, flags);
}

pub fn bounds(t: &Trigger, l: &mut TriggerLife) -> Result<[f32; 4], Declined> {
    let b = l.bounds.map(f32::from_bits);
    if b[0] == b[1] && b[2] == b[3] {
        let Some(first) = t.points.first() else { return Err(Declined(": the trigger has no points (NULL)")) };
        let (x, y) = (first[0], first[1]);
        let mut c = [x, x, y, y];
        for p in t.points.iter().skip(1) {
            let (px, py) = (f32::from_bits(p[0]), f32::from_bits(p[1]));
            if f32::from_bits(c[0]) > px {
                c[0] = p[0];
            }
            if f32::from_bits(c[2]) > py {
                c[2] = p[1];
            }
            if f32::from_bits(c[1]) < px {
                c[1] = p[0];
            }
            if f32::from_bits(c[3]) < py {
                c[3] = p[1];
            }
        }
        l.bounds = c;
    }
    let b = l.bounds.map(f32::from_bits);
    Ok([b[0], b[2], b[1], b[3]])
}

/// What asks of the module.
pub trait Transition {
    /// CSWSModule::GetWaypoint(&LinkedTo): the waypoint's id.
    fn waypoint(&mut self, linked_to: &[u8]) -> u32;
    /// CGameObjectArray::GetGameObject(id) answering 0 (found), the object's
    /// AsSWSWaypoint, its GetArea and the area's id (read through the
    /// AsSWSArea part's +4): None when the lookup fails. A waypoint in no area is a read through
    /// NULL + 0x124 in the engine: `Some(Err(..))`.
    fn waypoint_area(&mut self, waypoint: u32) -> Option<Result<u32, Declined>>;
}

/// (no arguments): the area a transition trigger leads to inside the module: none
/// (OBJECT_INVALID) unless it is a transition; else the area of the waypoint its LinkedTo
/// names, OBJECT_INVALID when no object has the waypoint's id.
pub fn transition_area<X: Transition + ?Sized>(t: &Trigger, env: &mut X) -> Result<u32, Declined> {
    if t.is_transition == 0 {
        return Ok(super::INVALID);
    }
    let waypoint = env.waypoint(&t.linked_to);
    match env.waypoint_area(waypoint) {
        Some(area) => area,
        None => Ok(super::INVALID),
    }
}

pub const FAR: f32 = 99_999_997_952.0;
pub const STEP: f64 = 0.200_000_002_980_232_24;
pub const FOUND_BELOW: f64 = 1e10;

#[allow(clippy::neg_cmp_op_on_partial_ord)] // the x87 compares' NaN behaviour, spelled as the engine tests
pub fn nearest_inside(t: &Trigger, l: &mut TriggerLife, from: [f32; 3], in_trigger: &mut dyn FnMut([f32; 3]) -> bool) -> Result<Option<[f32; 3]>, Declined> {
    let [min_x, min_y, max_x, max_y] = bounds(t, l)?;
    let step_x = ((max_x as f64 - min_x as f64) * STEP) as f32;
    let step_y = ((max_y as f64 - min_y as f64) * STEP) as f32;
    let mut best = FAR;
    let mut found = [0.0f32; 3];
    // `fld v; fld max; fcompp; test ah, 1; jne end`: the loop runs while max < v is false and the
    // compare ordered (a NaN ends it).
    let runs = |v: f32, max: f32| !(max < v) && !v.is_nan() && !max.is_nan();
    let mut x = min_x;
    while runs(x, max_x) {
        let mut y = min_y;
        while runs(y, max_y) {
            if !(step_y > 0.0) {
                return Err(Declined(": the y step is not above 0"));
            }
            let point = [x, y, 0.0];
            let d = [0, 1, 2].map(|i| (from[i] as f64 - point[i] as f64) as f32);
            let d2 = crate::object::dot(d, d);
            if best > d2 && in_trigger(point) {
                found = point;
                best = d2;
            }
            y = (y as f64 + step_y as f64) as f32;
        }
        if !(step_x > 0.0) {
            return Err(Declined(": the x step is not above 0"));
        }
        x = (x as f64 + step_x as f64) as f32;
    }
    Ok(((best as f64) < FOUND_BELOW).then_some(found))
}

/// (no arguments): the trap's detect DC, the stored int plus the
/// difficulty's adjustment, at least 1.
pub fn detect_dc(t: &Trigger, difficulty: u8) -> i32 {
    trap_dc_int(t.detect_dc_mod as i32, difficulty_adjustment(difficulty))
}

pub fn disarm_dc(t: &Trigger, difficulty: u8) -> i32 {
    trap_dc_int(t.disarm_dc_mod as i32, difficulty_adjustment(difficulty))
}

/// The UTT's resource type and label.
pub const UTT: (u16, &[u8; 4]) = (0x7f0, b"UTT ");

pub fn load_from_template<T: Template + ?Sized>(t: &mut T, resref: &[u8; 16]) -> Result<u32, Declined> {
    let Some(there) = t.open(UTT.0, UTT.1, resref) else { return Err(Declined("CSWSTrigger::LoadFromTemplate: operator new failed")) };
    if !there {
        t.close();
        return Ok(0);
    }
    let loaded = t.load();
    t.close();
    Ok(loaded)
}

/// What asks of the area and the allocator.
pub trait Square {
    /// CSWSArea::ComputeHeight(point, 1, 0, 0) on the area handed in.
    fn height(&mut self, point: [f32; 3]) -> f32;
    /// A block given back (the old points, then the old indices, each only when set).
    fn free(&mut self, what: Freed);
}

pub fn place_square<S: Square + ?Sized>(t: &mut Trigger, env: &mut S, half: f32, area: bool) {
    if !t.points.is_empty() {
        env.free(Freed::TriggerPoints);
    }
    if !t.indices.is_empty() {
        env.free(Freed::TriggerIndices);
    }
    t.points.clear();
    t.indices.clear();
    if !area {
        return;
    }
    let p = t.object.position();
    let sub = |a: f32, b: f32| (a as f64 - b as f64) as f32;
    let add = |a: f32, b: f32| (a as f64 + b as f64) as f32;
    let corners = [(sub(p[0], half), add(p[1], half)), (sub(p[0], half), sub(p[1], half)), (add(p[0], half), sub(p[1], half)), (add(p[0], half), add(p[1], half))];
    for (i, (x, y)) in corners.into_iter().enumerate() {
        let mut z = env.height([x, y, 0.0]);
        if z == 0.0 {
            z = p[2];
        }
        t.points.push([x.to_bits(), y.to_bits(), z.to_bits()]);
        t.indices.push(Some(i as u32));
    }
}

/// What the trap's sight in AIUpdate asks, and the trigger's fields it reads.
pub trait TrapSight {
    /// CServerExoApp::GetPlayerCreatureId and GetCreatureByGameObjectID: the player's creature
    /// its id and its stats' FactionID.
    fn player_creature(&mut self) -> Option<(u32, u32)>;
    /// CSWSObject::GetReputation(the trigger, creature, 0).
    fn reputation(&mut self, creature: u32) -> i32;
    fn is_trap(&mut self) -> bool;
    fn shown(&mut self) -> bool;
    fn faction(&mut self) -> u32;
    fn found_by(&mut self, creature: u32) -> bool;
}

/// ScriptHeartbeat's slot.
pub const HEARTBEAT: usize = 0;

pub fn ai_update<U: Update + TrapSight + ?Sized>(env: &mut U) {
    let timer = env.high_resolution_timer();
    let now = env.world_time();
    let last = env.last_heartbeat();
    let (_, ms) = env.subtract(now, last);
    if ms >= HEARTBEAT_MS {
        env.run_script(HEARTBEAT);
        env.set_last_heartbeat(now);
    }
    if env.is_trap() {
        let player = env.player_creature();
        let seen = if env.shown() {
            true
        } else {
            match player {
                None => false,
                Some((id, faction)) => env.faction() == faction || env.reputation(id) >= FRIENDLY || env.found_by(id),
            }
        };
        let animation = if seen { TRAP_SEEN } else { TRAP_HIDDEN };
        if env.animation() != animation {
            env.set_animation(animation);
        }
    }
    env.run_actions(now, timer);
}
