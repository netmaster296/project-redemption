//! The lives of the area objects the other object lifts leave: the
//! constructors, destructors, template loaders and AddToArea / RemoveFromArea of sound objects
//! stores, areas of effect and encounters; the sound object's setters and its broadcasts to the
//! players; CSWArea's setters, destructor and static bounding boxes; CSWRoom. Each function is
//! the game's, write for write and step by step: the calls it makes into the rest of the server
//! are [`Life`]'s methods (or [`Players`]' for the broadcasts), in the game's order. tsl-world's
//! GIT loader and tsl-sim implement them; [`Record`] keeps every call, for the tests and for the
//! DLL's `area_objects` shadow, which predicts with it and compares the fields the game wrote.
//!
//! A call's effect on the object's own fields (SetArea's, SetPosition's and its dirty
//! flag) is written here on the struct right after the call; the implementor does the rest of the
//! callee (the area's lists, the tables).
//!
//! The tables these functions are counted from are tsl-sim's `area_objects_lifted.rs` and
//! tsl-encounter's `standalone.rs` (the spawn entries).

use crate::aoe::AreaOfEffect;
use crate::area::Area;
use crate::encounter::{Encounter, EncounterCreature};
use crate::gff::Reader;
use crate::git::{Resources, restype};
use crate::loc::{Loc, Talk};
use crate::object::{INVALID, Object, ObjectId};
use crate::rules::{Rules, Table};
use crate::sound::Sound;
use crate::store::Store;

/// the engine would crash or never return here (a call on NULL, GetPosition's endless recursion):
/// the caller leaves it to the game, or the simulation declines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declined(pub &'static str);

/// A float's bits after an x87 `fld` / `fstp` (a signaling NaN comes out quiet).
pub fn x87(bits: u32) -> u32 {
    if bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0 { bits | 0x0040_0000 } else { bits }
}

/// What a destructor gives back, in the
/// order the engine does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freed {
    Sounds,
    /// CSWSStore : its CItemRepository.
    StoreRepository,
    /// CSWSAreaOfEffectObject : a rectangle's corners.
    Corners,
    /// The object's own block: a scalar deleting destructor's operator delete (flags bit 0).
    Object,
    AreaBlock(u16),
}

/// What CGameObjectArray::GetGameObject finds for an area of effect's linked object, and the
/// object's AsSWSCreature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Linked {
    /// No object has the id (or the lookup gave NULL).
    Missing,
    /// A creature.
    Creature,
    /// An object that isn't a creature: AsSWSCreature gives NULL and the game's list call on
    /// NULL + 0x364 would crash.
    Other,
}

/// Every call these functions make outside the object they run on. The implementor knows the
/// object (its id and its tag).
pub trait Life {
    fn area(&mut self) -> Option<ObjectId>;
    /// CSWSObject::SetArea.
    fn set_area(&mut self, area: Option<ObjectId>);
    /// CSWSObject::SetPosition(position, a, b, c), the arguments as pushed.
    fn set_position(&mut self, at: [u32; 3], a: u32, b: u32, c: u32);
    /// CSWSArea::AddObjectToArea(the object's id, flag) on `area`.
    fn area_adds(&mut self, area: ObjectId, flag: u32);
    /// CSWSArea::RemoveObjectFromArea(the object's id) on `area`.
    fn area_removes(&mut self, area: ObjectId);
    fn subareas_append(&mut self, area: ObjectId);
    fn subareas_remove(&mut self, area: ObjectId);
    /// CServerExoApp::GetModule: whether there is a module.
    fn module(&mut self) -> bool;
    /// on the module: the object filed in its tag table.
    fn module_files_tag(&mut self);
    fn module_unfiles_tag(&mut self);
    /// CServerAIMaster::AddObject(the object, 0).
    fn ai_add(&mut self);
    /// CServerAIMaster::RemoveObject.
    fn ai_remove(&mut self);
    /// GetWorldTimer and GetWorldTime: (calendar day, time of day).
    fn world_time(&mut self) -> (u32, u32);
    /// A block given back.
    fn free(&mut self, what: Freed);

    // --- an area of effect's -------------------------------------------------------------------
    /// CGameObjectArray::GetGameObject(id) and the object's AsSWSCreature.
    fn linked(&mut self, id: u32) -> Linked;
    /// CExoArrayList<int>::remove of the area of effect's id from creature `id`'s list.
    fn linked_list_remove(&mut self, id: u32);
    fn linked_list_append(&mut self, id: u32);
    /// CServerExoApp::GetCreatureByGameObjectID(id) and that creature's area (None: no creature).
    fn creature_area(&mut self, id: u32) -> Option<Option<ObjectId>>;
    /// CExoArrayList<int>::remove of the id from creature `id`'s subarea list.
    fn creature_subareas_remove(&mut self, id: u32);
    fn creature_subareas_add_unique(&mut self, id: u32);
    /// CSWSAreaOfEffectObject::RemoveFromSubAreas(flag) (tsl-sim's lift).
    fn remove_from_sub_areas(&mut self, flag: u32);
    /// CSWSAreaOfEffectObject::UpdateSubAreas(flag) (tsl-sim's lift).
    fn update_sub_areas(&mut self, flag: u32);
    /// The object's virtual (on): the client's visibility of it.
    fn visible(&mut self, on: u32);
    /// CSWSAreaOfEffectObject::GetPosition: None where it calls itself without end
    /// (a rectangle, or no linked object).
    fn aoe_position(&mut self) -> Option<[u32; 3]>;

    // --- an encounter's constructor ---------------------------------------------------------
    fn powers_append(&mut self, value: u32);
    /// CSWSEncounter::SpawnIfAppropriate(active) on the encounter (tsl-encounter's
    /// `spawn_if_appropriate`).
    fn spawn_if_appropriate(&mut self, e: &mut Encounter, active: u32);
}

/// One call of [`Life`], as [`Record`] keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    Area,
    SetArea(Option<ObjectId>),
    SetPosition([u32; 3], u32, u32, u32),
    AreaAdds(ObjectId, u32),
    AreaRemoves(ObjectId),
    SubareasAppend(ObjectId),
    SubareasRemove(ObjectId),
    Module,
    ModuleFilesTag,
    ModuleUnfilesTag,
    AiAdd,
    AiRemove,
    WorldTime,
    Free(Freed),
    Linked(u32),
    LinkedListRemove(u32),
    LinkedListAppend(u32),
    CreatureArea(u32),
    CreatureSubareasRemove(u32),
    CreatureSubareasAddUnique(u32),
    RemoveFromSubAreas(u32),
    UpdateSubAreas(u32),
    Visible(u32),
    AoePosition,
    PowersAppend(u32),
    SpawnIfAppropriate(u32),
}

/// A [`Life`] that keeps every call and answers from its fields: the object's area follows
/// `SetArea`, and SpawnIfAppropriate does what it does to an encounter with no area (Active
/// becomes its argument; the scan it starts finds nothing).
#[derive(Clone, Debug)]
pub struct Record {
    pub calls: Vec<Call>,
    pub area: Option<ObjectId>,
    pub module: bool,
    pub now: (u32, u32),
    /// What `linked` answers, by id (Missing for others).
    pub objects: Vec<(u32, Linked)>,
    /// What `creature_area` answers, by id.
    pub creatures: Vec<(u32, Option<ObjectId>)>,
    pub aoe_position: Option<[u32; 3]>,
}

impl Default for Record {
    fn default() -> Record {
        Record { calls: Vec::new(), area: None, module: true, now: (0, 0), objects: Vec::new(), creatures: Vec::new(), aoe_position: None }
    }
}

impl Life for Record {
    fn area(&mut self) -> Option<ObjectId> {
        self.calls.push(Call::Area);
        self.area
    }
    fn set_area(&mut self, area: Option<ObjectId>) {
        self.calls.push(Call::SetArea(area));
        self.area = area;
    }
    fn set_position(&mut self, at: [u32; 3], a: u32, b: u32, c: u32) {
        self.calls.push(Call::SetPosition(at, a, b, c));
    }
    fn area_adds(&mut self, area: ObjectId, flag: u32) {
        self.calls.push(Call::AreaAdds(area, flag));
    }
    fn area_removes(&mut self, area: ObjectId) {
        self.calls.push(Call::AreaRemoves(area));
    }
    fn subareas_append(&mut self, area: ObjectId) {
        self.calls.push(Call::SubareasAppend(area));
    }
    fn subareas_remove(&mut self, area: ObjectId) {
        self.calls.push(Call::SubareasRemove(area));
    }
    fn module(&mut self) -> bool {
        self.calls.push(Call::Module);
        self.module
    }
    fn module_files_tag(&mut self) {
        self.calls.push(Call::ModuleFilesTag);
    }
    fn module_unfiles_tag(&mut self) {
        self.calls.push(Call::ModuleUnfilesTag);
    }
    fn ai_add(&mut self) {
        self.calls.push(Call::AiAdd);
    }
    fn ai_remove(&mut self) {
        self.calls.push(Call::AiRemove);
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.calls.push(Call::WorldTime);
        self.now
    }
    fn free(&mut self, what: Freed) {
        self.calls.push(Call::Free(what));
    }
    fn linked(&mut self, id: u32) -> Linked {
        self.calls.push(Call::Linked(id));
        self.objects.iter().find(|(i, _)| *i == id).map_or(Linked::Missing, |o| o.1)
    }
    fn linked_list_remove(&mut self, id: u32) {
        self.calls.push(Call::LinkedListRemove(id));
    }
    fn linked_list_append(&mut self, id: u32) {
        self.calls.push(Call::LinkedListAppend(id));
    }
    fn creature_area(&mut self, id: u32) -> Option<Option<ObjectId>> {
        self.calls.push(Call::CreatureArea(id));
        self.creatures.iter().find(|(i, _)| *i == id).map(|c| c.1)
    }
    fn creature_subareas_remove(&mut self, id: u32) {
        self.calls.push(Call::CreatureSubareasRemove(id));
    }
    fn creature_subareas_add_unique(&mut self, id: u32) {
        self.calls.push(Call::CreatureSubareasAddUnique(id));
    }
    fn remove_from_sub_areas(&mut self, flag: u32) {
        self.calls.push(Call::RemoveFromSubAreas(flag));
    }
    fn update_sub_areas(&mut self, flag: u32) {
        self.calls.push(Call::UpdateSubAreas(flag));
    }
    fn visible(&mut self, on: u32) {
        self.calls.push(Call::Visible(on));
    }
    fn aoe_position(&mut self) -> Option<[u32; 3]> {
        self.calls.push(Call::AoePosition);
        self.aoe_position
    }
    fn powers_append(&mut self, value: u32) {
        self.calls.push(Call::PowersAppend(value));
    }
    fn spawn_if_appropriate(&mut self, e: &mut Encounter, active: u32) {
        self.calls.push(Call::SpawnIfAppropriate(active));
        e.active = active;
    }
}

pub fn destroy_with_flags<L: Life + ?Sized>(life: &mut L, flags: u32, destructor: impl FnOnce(&mut L)) {
    destructor(life);
    if flags & 1 != 0 {
        life.free(Freed::Object);
    }
}

// --- CSWSSoundObject ----------------------------------------------------------------------------

pub fn sound_event_handler(_sound: &mut Sound, _kind: u32, _caller: u32, _data: u32, _when: (u32, u32)) {}

pub fn sound_destroy<L: Life + ?Sized>(s: &mut Sound, life: &mut L) {
    life.free(Freed::Sounds);
    s.sounds.clear();
}

pub fn sound_load_from_template(s: &mut Sound, res: &dyn Resources, resref: &[u8; 16]) -> u32 {
    let mut answer = 0;
    if !res.with_gff(resref, restype::UTS, &mut |r| answer = s.load(r, r.top_level().unwrap_or(0))) {
        return 0;
    }
    answer
}

/// CSWSObject::SetArea's write: the area's id, OBJECT_INVALID for NULL.
fn set_area<L: Life + ?Sized>(o: &mut Object, life: &mut L, area: Option<ObjectId>) {
    life.set_area(area);
    o.area = area.unwrap_or(INVALID);
}

/// CSWSObject::SetPosition(v, a, b, c)'s write on the object (`c` is the quiet flag).
fn set_position<L: Life + ?Sized>(o: &mut Object, life: &mut L, at: [u32; 3], a: u32, b: u32, c: u32) {
    life.set_position(at, a, b, c);
    o.set_position(at, c != 0);
}

/// : when GetArea finds
/// one, its RemoveObjectFromArea (GetArea asked again); then SetArea(NULL).
pub fn sound_remove_from_area<L: Life + ?Sized>(o: &mut Object, life: &mut L) {
    if life.area().is_some()
        && let Some(area) = life.area()
    {
        life.area_removes(area);
    }
    set_area(o, life, None);
}

pub fn sound_add_to_area<L: Life + ?Sized>(o: &mut Object, life: &mut L, area: Option<ObjectId>, flag: u32) -> Result<(), Declined> {
    sound_remove_from_area(o, life);
    let Some(area) = area else { return Ok(()) };
    set_area(o, life, Some(area));
    life.area_adds(area, flag);
    if !life.module() {
        return Err(Declined("CSWSSoundObject::AddToArea: no module"));
    }
    life.module_files_tag();
    Ok(())
}

pub trait ClientSound {
    /// : whether the client has the sound object.
    fn client_sound(&mut self) -> bool;
    /// : the client sound's fade and stop.
    fn client_fade_and_stop(&mut self, argument: u32);
    fn client_volume(&mut self, volume: u32);
    /// : the pitch variance.
    fn client_pitch_variance(&mut self, value: u32);
    /// : the fixed variance.
    fn client_fixed_variance(&mut self, value: u32);
}

/// The client's object table as asks it.
pub trait ClientObjects {
    /// CClientExoAppInternal::ServerToClientObjectId.
    fn server_to_client(&mut self, id: u32) -> u32;
    /// CClientExoApp::GetSoundObjectByGameObjectID: whether there is one.
    fn sound_object(&mut self, client_id: u32) -> bool;
}

/// : the sound object's id (+4) turned into the client's
/// then the client's sound object by that id (what [`ClientSound::client_sound`] answers).
pub fn client_sound_object<C: ClientObjects + ?Sized>(client: &mut C, id: ObjectId) -> bool {
    let id = client.server_to_client(id.0);
    client.sound_object(id)
}

pub fn sound_fade_and_stop<C: ClientSound + ?Sized>(s: &mut Sound, client: &mut C, argument: u32) {
    s.active = 0;
    if client.client_sound() {
        client.client_fade_and_stop(argument);
    }
}

pub fn sound_set_volume<C: ClientSound + ?Sized>(s: &mut Sound, client: &mut C, volume: i32) {
    let v = if volume > 0x7f { 0x7f } else { volume };
    let v = if v < 0 { 0 } else { v } as u32;
    if v == s.volume {
        return;
    }
    s.volume = v;
    if client.client_sound() {
        client.client_volume(v);
    }
}

/// x87 `fucompp` then `test ah, 0x44; jnp`: true when the two are ordered and equal (so a NaN
/// on either side counts as a change, and 0.0 equals -0.0).
fn x87_equal(a: u32, b: u32) -> bool {
    f32::from_bits(a) == f32::from_bits(b)
}

pub fn sound_set_pitch_variance<C: ClientSound + ?Sized>(s: &mut Sound, client: &mut C, value: u32) {
    if x87_equal(s.pitch_variation, value) {
        return;
    }
    s.pitch_variation = x87(value);
    if client.client_sound() {
        client.client_pitch_variance(x87(value));
    }
}

pub fn sound_set_fixed_variance<C: ClientSound + ?Sized>(s: &mut Sound, client: &mut C, value: u32) {
    if x87_equal(s.fixed_variance, value) {
        return;
    }
    s.fixed_variance = x87(value);
    if client.client_sound() {
        client.client_fixed_variance(x87(value));
    }
}

/// A player as the broadcasts walk the server's player list (CServerExoApp::GetPlayerList, a
/// CExoLinkedList of CSWSPlayer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Player {
    /// The CSWSPlayer's id (+4): who SendServerToPlayerMessage sends to.
    pub id: u32,
    /// CSWSPlayer::GetGameObject is there and its AsSWSCreature isn't NULL.
    pub creature: bool,
    /// That creature's area's id, when it is in one.
    pub area: Option<ObjectId>,
}

/// The server's players and its message sending, as the broadcasts use them.
pub trait Players {
    /// CServerExoApp::GetSWSMessage: whether the server has its message object.
    fn sws_message(&mut self) -> bool;
    /// CServerExoApp::GetPlayerList, in list order (None: no list).
    fn player_list(&mut self) -> Option<Vec<Player>>;
    /// SendServerToPlayerMessage of a frame a writer built (tsl-net's: `tsl_net::rest::plain`).
    fn send(&mut self, player: u32, frame: Vec<u8>);
}

/// A server without clients (the standalone simulation's): the message object is there, the
/// player list is empty, so the broadcasts send nothing; no client holds a sound object.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoClients;

impl Players for NoClients {
    fn sws_message(&mut self) -> bool {
        true
    }
    fn player_list(&mut self) -> Option<Vec<Player>> {
        Some(Vec::new())
    }
    fn send(&mut self, _: u32, _: Vec<u8>) {}
}

impl ClientSound for NoClients {
    fn client_sound(&mut self) -> bool {
        false
    }
    fn client_fade_and_stop(&mut self, _: u32) {}
    fn client_volume(&mut self, _: u32) {}
    fn client_pitch_variance(&mut self, _: u32) {}
    fn client_fixed_variance(&mut self, _: u32) {}
}

/// The frame of one of tsl-net's linear writers (`tsl_net::rest::PLAIN`) for `args` (the player
/// first).
pub fn writer_frame(address: u32, args: &[u32]) -> Option<Vec<u8>> {
    let spec = tsl_net::rest::find(address)?;
    Some(tsl_net::rest::plain(spec, args, &[]))
}

/// The sound broadcasts' loop: with the message
/// object and the player list both there, every player whose game object is a creature gets
/// the writer's frame (the writer at `address`, the player and `args`).
fn broadcast<P: Players + ?Sized>(players: &mut P, address: u32, args: &[u32]) {
    let message = players.sws_message();
    let list = players.player_list();
    let (true, Some(list)) = (message, list) else { return };
    for p in list {
        if !p.creature {
            continue;
        }
        let mut all = vec![p.id];
        all.extend_from_slice(args);
        if let Some(frame) = writer_frame(address, &all) {
            players.send(p.id, frame);
        }
    }
}

pub const SOUND_PLAY_WRITER: u32 = 0x0063_aec0;
pub const SOUND_STOP_WRITER: u32 = 0x0063_af30;
pub const SOUND_POSITION_WRITER: u32 = 0x0063_afa0;

/// : Active 1, then every
/// player whose game object is a creature is sent 0x17/2 with the sound's id.
pub fn sound_play<P: Players + ?Sized>(s: &mut Sound, players: &mut P) {
    s.active = 1;
    broadcast(players, SOUND_PLAY_WRITER, &[s.object.id.0]);
}

/// (SoundObjectStop's): Active 0, then 0x17/3 to the same players.
pub fn sound_stop<P: Players + ?Sized>(s: &mut Sound, players: &mut P) {
    s.active = 0;
    broadcast(players, SOUND_STOP_WRITER, &[s.object.id.0]);
}

pub fn sound_set_position<L: Life + ?Sized, P: Players + ?Sized>(s: &mut Sound, life: &mut L, players: &mut P, at: [u32; 3]) {
    let here = s.object.position;
    if (0..3).all(|i| x87_equal(at[i], here[i])) {
        return;
    }
    set_position(&mut s.object, life, at, 1, 1, 0);
    broadcast(players, SOUND_POSITION_WRITER, &[s.object.id.0, at[0], at[1], at[2]]);
}

// --- CSWSStore ----------------------------------------------------------------------------------

pub fn construct_store<L: Life + ?Sized>(life: &mut L, id: ObjectId) -> Store {
    let s = Store::new(id);
    life.ai_add();
    s
}

pub fn store_destroy<L: Life + ?Sized>(s: &mut Store, life: &mut L) {
    life.free(Freed::StoreRepository);
    s.inventory.clear();
    if life.area().is_some() {
        void_return();
    }
    life.ai_remove();
    if life.module() {
        life.module_unfiles_tag();
    }
}

/// The empty function the store calls where an
/// area removal would be, the encounter's spawn entries' destructor in `delete`, and many GUI
/// vtables.
pub fn void_return() {}

pub fn store_load_from_template(res: &dyn Resources, resref: &[u8; 16], load_store: &mut dyn FnMut(&dyn Reader, u32)) -> u32 {
    if !res.with_gff(resref, restype::UTM, &mut |r| load_store(r, r.top_level().unwrap_or(0))) {
        let _message = format!("Store template {} doesn't exist.\n", String::from_utf8_lossy(&crate::object::resref_text(resref)));
        return 0;
    }
    1
}

pub fn store_add_to_area<L: Life + ?Sized>(s: &mut Store, life: &mut L, area: Option<ObjectId>, at: [u32; 3], flag: u32) -> Result<(), Declined> {
    void_return();
    let Some(area) = area else { return Ok(()) };
    set_area(&mut s.object, life, Some(area));
    set_position(&mut s.object, life, at.map(x87), 0, 1, 0);
    let Some(held) = life.area() else { return Err(Declined("CSWSStore::AddToArea: GetArea is NULL after SetArea")) };
    life.area_adds(held, flag);
    Ok(())
}

// --- CSWSAreaOfEffectObject ---------------------------------------------------------------------

pub fn aoe_effect_spell_id(a: &AreaOfEffect) -> u32 {
    a.spell_id
}

pub fn aoe_set_effect_spell_id(a: &mut AreaOfEffect, id: u32) {
    a.spell_id = id;
}

/// The linked object's lookup the destructor and make: a creature takes the call
/// `f`, a missing object nothing, any other object is the game's call on NULL + 0x364.
fn on_linked<L: Life + ?Sized>(life: &mut L, id: u32, f: fn(&mut L, u32)) -> Result<(), Declined> {
    match life.linked(id) {
        Linked::Creature => f(life, id),
        Linked::Missing => {}
        Linked::Other => return Err(Declined("the area of effect's linked object isn't a creature (AsSWSCreature is NULL)")),
    }
    Ok(())
}

pub fn aoe_destroy<L: Life + ?Sized>(a: &mut AreaOfEffect, life: &mut L) -> Result<(), Declined> {
    let linked_err = if a.linked_to_object != INVALID.0 {
        on_linked(life, a.linked_to_object, |l, id| l.linked_list_remove(id)).err()
    } else {
        None
    };
    aoe_remove_from_area(a, life);
    if a.corners.take().is_some() {
        life.free(Freed::Corners);
        a.corners_pending = false;
    }
    life.ai_remove();
    if life.module() {
        life.module_unfiles_tag();
    }
    match linked_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// CSWSAreaOfEffectObject::RemoveFromArea: in an area
/// RemoveFromSubAreas(1), the area's RemoveObjectFromArea and the id out of the area's subarea
/// list (GetArea asked for each); then SetArea(NULL), SetPosition((0, 0, 0), 1, 1, 0) and the
/// object's virtual (0).
pub fn aoe_remove_from_area<L: Life + ?Sized>(a: &mut AreaOfEffect, life: &mut L) {
    if life.area().is_some() {
        life.remove_from_sub_areas(1);
        if let Some(area) = life.area() {
            life.area_removes(area);
        }
        if let Some(area) = life.area() {
            life.subareas_remove(area);
        }
    }
    set_area(&mut a.object, life, None);
    set_position(&mut a.object, life, [0; 3], 1, 1, 0);
    life.visible(0);
}

/// `vectorComponentMult`: each component times `f`, stored as a float.
fn scaled(v: [f32; 3], f: f32) -> [f32; 3] {
    v.map(|c| f * c)
}

fn sum(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| b[i] + a[i])
}

/// Vector::operator-= as AddToArea calls it (out, a, b): `a - b`, each a float.
fn difference(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

/// The divisor of AddToArea's corner pass: the corners are halved.
const CORNER_DIVISOR: f32 = 2.0;

pub fn aoe_add_to_area<L: Life + ?Sized>(a: &mut AreaOfEffect, life: &mut L, area: Option<ObjectId>, at: [u32; 3], flag: u32) -> Result<(), Declined> {
    let Some(area) = area else { return Ok(()) };
    set_area(&mut a.object, life, Some(area));
    set_position(&mut a.object, life, at.map(x87), 0, 1, 0);
    if a.shape == 1
        && let Some(mut corners) = a.corners
    {
        let d = crate::object::normalize(a.object.orientation());
        let p = [-d[1], d[0], d[2]];
        let (width, length) = (f32::from_bits(a.width), f32::from_bits(a.length));
        let back = [-d[0], -d[1], -d[2]];
        let made = [
            sum(scaled(d, length), scaled(p, width)),
            difference(scaled(d, length), scaled(p, width)),
            difference(scaled(back, length), scaled(p, width)),
            sum(scaled(back, length), scaled(p, width)),
        ];
        for (c, m) in corners.iter_mut().zip(made) {
            *c = m.map(f32::to_bits);
        }
        a.corners = Some(corners);
        let factor = 1.0 / CORNER_DIVISOR;
        for i in 0..4 {
            let half = scaled(corners[i].map(f32::from_bits), factor);
            let Some(position) = life.aoe_position() else {
                return Err(Declined("CSWSAreaOfEffectObject::AddToArea: GetPosition calls itself without end (a rectangle)"));
            };
            corners[i] = sum(half, position.map(f32::from_bits)).map(f32::to_bits);
            a.corners = Some(corners);
        }
    }
    let Some(held) = life.area() else { return Err(Declined("CSWSAreaOfEffectObject::AddToArea: GetArea is NULL after SetArea")) };
    life.area_adds(held, flag);
    let Some(held) = life.area() else { return Err(Declined("CSWSAreaOfEffectObject::AddToArea: GetArea is NULL")) };
    life.subareas_append(held);
    life.visible(1);
    life.update_sub_areas(0);
    Ok(())
}

pub fn aoe_set_linked<L: Life + ?Sized>(a: &mut AreaOfEffect, life: &mut L, object: u32) -> Result<(), Declined> {
    if a.linked_to_object != INVALID.0 {
        on_linked(life, a.linked_to_object, |l, id| l.linked_list_remove(id))?;
    }
    a.linked_to_object = object;
    on_linked(life, object, |l, id| l.linked_list_append(id))
}

pub fn aoe_follow_jump<L: Life + ?Sized>(a: &mut AreaOfEffect, life: &mut L, area: Option<ObjectId>, at: [u32; 3]) {
    let linked = a.linked_to_object;
    if life.creature_area(linked).is_none() || life.area() != area {
        return;
    }
    life.creature_subareas_remove(linked);
    life.remove_from_sub_areas(0);
    set_position(&mut a.object, life, at, 1, 1, 0);
    life.creature_subareas_add_unique(linked);
    life.update_sub_areas(0);
}

// --- CSWSEncounter ------------------------------------------------------------------------------

pub fn construct_encounter<L: Life + ?Sized>(life: &mut L, id: ObjectId, rules: &dyn Rules) -> (Encounter, (u32, u32)) {
    life.ai_add();
    let now = life.world_time();
    for i in 0..0x33 {
        life.powers_append(i);
    }
    let mut e = Encounter::new(id, rules);
    life.spawn_if_appropriate(&mut e, 1);
    set_position(&mut e.object, life, [0; 3], 1, 1, 0);
    (e, now)
}

pub fn encounter_first_name(e: &Encounter) -> &Loc {
    &e.loc_name
}

#[allow(clippy::too_many_arguments)]
pub fn encounter_load_from_template(e: &mut Encounter, res: &dyn Resources, resref: &[u8; 16], default_shape: u32, position: Option<[u32; 3]>, talk: &dyn Talk, rules: &dyn Rules) -> u32 {
    let there = res.with_gff(resref, restype::UTE, &mut |r| {
        let top = r.top_level().unwrap_or(0);
        if default_shape == 0 {
            e.load(r, top, false, None, talk, rules);
        } else {
            e.load(r, top, true, position, talk, rules);
        }
        e.load_scripts(r, top);
    });
    if !there {
        let _message = format!("Encounter template {} doesn't exist.\n", String::from_utf8_lossy(&crate::object::resref_text(resref)));
        return 0;
    }
    1
}

pub fn encounter_load_entry<R: Reader + ?Sized>(e: &mut Encounter, r: &R, s: u32, talk: &dyn Talk, rules: &dyn Rules) -> u32 {
    if e.load(r, s, false, None, talk, rules) == 0 {
        return 0;
    }
    e.load_scripts(r, s);
    let mut marks = vec![[0u32; 3]; e.creatures.len()];
    resort(&mut e.creatures, &mut marks);
    if let Some(last) = marks.last() {
        e.last_cr = x87(last[0]);
    }
    1
}

pub fn resort(creatures: &mut [EncounterCreature], marks: &mut [[u32; 3]]) {
    let n = creatures.len();
    for _ in 0..n {
        for j in 0..n.saturating_sub(1) {
            if f32::from_bits(creatures[j + 1].cr) > f32::from_bits(creatures[j].cr) {
                creatures.swap(j, j + 1);
                creatures[j].cr = x87(creatures[j].cr);
                creatures[j + 1].cr = x87(creatures[j + 1].cr);
                if j + 1 < marks.len() {
                    marks.swap(j, j + 1);
                    for m in [j, j + 1] {
                        marks[m] = [x87(marks[m][0]), 0, 0];
                    }
                }
            }
        }
    }
}

/// `float-to-int` / `cvttsd2si`: the
/// double truncated to an int; NaN and anything out of range give 0x80000000.
pub fn ftol(x: f64) -> i32 {
    if x.is_nan() || x >= 2147483648.0 || x <= -2147483649.0 { i32::MIN } else { x.trunc() as i32 }
}

pub fn encounter_set_difficulty(e: &mut Encounter, rules: &dyn Rules, n: i32) {
    let mut value = 0.0f32;
    if let Some(rows) = rules.rows(Table::EncDifficulty) {
        if n >= rows || n < 0 {
            return;
        }
        if let Some((v, _)) = rules.float(Table::EncDifficulty, n, "VALUE") {
            value = v;
        }
    }
    e.difficulty = ftol(value as f64) as u32;
}

// --- CSWSAmbientSound ----------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerAmbient {
    /// : the music on.
    pub music_on: u32,
    /// : MusicDelay.
    pub music_delay: u32,
    pub music_day: u32,
    pub music_night: u32,
    /// : the battle music on.
    pub battle_on: u32,
    /// : MusicBattle.
    pub music_battle: u32,
    /// : the ambience on.
    pub ambient_on: u32,
    pub ambient_day: u32,
    pub ambient_night: u32,
    pub ambient_day_volume: u8,
    pub ambient_night_volume: u8,
    /// : the area's id.
    pub area: u32,
}

pub mod ambient_writer {
    pub const MUSIC: u32 = 0x0064_d1a0;
    pub const MUSIC_DELAY: u32 = 0x0064_d200;
    pub const MUSIC_TRACK: u32 = 0x0064_d260;
    pub const BATTLE: u32 = 0x0064_d2e0;
    pub const BATTLE_TRACK: u32 = 0x0064_d340;
    pub const AMBIENCE: u32 = 0x0064_d3a0;
    pub const AMBIENCE_TRACK: u32 = 0x0064_d400;
    pub const AMBIENCE_VOLUME: u32 = 0x0064_d470;
}

impl ServerAmbient {
    pub fn new(area: u32) -> ServerAmbient {
        ServerAmbient {
            music_on: 1,
            music_delay: 5000,
            music_day: 2,
            music_night: 3,
            battle_on: 0,
            music_battle: 1,
            ambient_on: 1,
            ambient_day: 1,
            ambient_night: 2,
            ambient_day_volume: 0,
            ambient_night_volume: 0,
            area,
        }
    }

    pub fn players_in_area<P: Players + ?Sized>(&self, players: &mut P) -> Vec<u32> {
        let Some(list) = players.player_list() else { return Vec::new() };
        list.into_iter().filter(|p| p.creature && p.area.is_some_and(|a| a.0 == self.area)).map(|p| p.id).collect()
    }

    /// The setters' tail: the players finds each get the writer's frame.
    fn tell<P: Players + ?Sized>(&self, players: &mut P, writer: u32, args: &[u32]) {
        for id in self.players_in_area(players) {
            let mut all = vec![id];
            all.extend_from_slice(args);
            if let Some(frame) = writer_frame(writer, &all) {
                players.send(id, frame);
            }
        }
    }

    pub fn play_music<P: Players + ?Sized>(&mut self, players: &mut P, on: u32) {
        players.sws_message();
        self.music_on = on;
        self.tell(players, ambient_writer::MUSIC, &[on]);
    }

    pub fn set_music_delay<P: Players + ?Sized>(&mut self, players: &mut P, ms: u32) {
        players.sws_message();
        if self.music_delay != ms {
            self.music_delay = ms;
            self.tell(players, ambient_writer::MUSIC_DELAY, &[ms]);
        }
    }

    pub fn set_music_day_track<P: Players + ?Sized>(&mut self, players: &mut P, track: u32, b: u32) {
        players.sws_message();
        self.music_day = track;
        self.tell(players, ambient_writer::MUSIC_TRACK, &[1, track, b]);
    }

    pub fn set_music_night_track<P: Players + ?Sized>(&mut self, players: &mut P, track: u32, b: u32) {
        players.sws_message();
        if self.music_night != track {
            self.music_night = track;
            self.tell(players, ambient_writer::MUSIC_TRACK, &[0, track, b]);
        }
    }

    pub fn play_battle_music<P: Players + ?Sized>(&mut self, players: &mut P, on: u32) {
        players.sws_message();
        if self.battle_on != on {
            self.battle_on = on;
            self.tell(players, ambient_writer::BATTLE, &[on]);
        }
    }

    pub fn set_battle_music_track<P: Players + ?Sized>(&mut self, players: &mut P, track: u32) {
        players.sws_message();
        if self.music_battle != track {
            self.music_battle = track;
            self.tell(players, ambient_writer::BATTLE_TRACK, &[track]);
        }
    }

    pub fn play_ambient_sound<P: Players + ?Sized>(&mut self, players: &mut P, on: u32) {
        players.sws_message();
        self.ambient_on = on;
        self.tell(players, ambient_writer::AMBIENCE, &[on]);
    }

    pub fn set_ambient_day_track<P: Players + ?Sized>(&mut self, players: &mut P, track: u32) {
        players.sws_message();
        if self.ambient_day != track {
            self.ambient_day = track;
            self.tell(players, ambient_writer::AMBIENCE_TRACK, &[1, track]);
        }
    }

    pub fn set_ambient_night_track<P: Players + ?Sized>(&mut self, players: &mut P, track: u32) {
        players.sws_message();
        if self.ambient_night != track {
            self.ambient_night = track;
            self.tell(players, ambient_writer::AMBIENCE_TRACK, &[0, track]);
        }
    }

    pub fn set_ambient_day_volume<P: Players + ?Sized>(&mut self, players: &mut P, volume: i32) {
        players.sws_message();
        if (0..=100).contains(&volume) && self.ambient_day_volume as i32 != volume {
            self.ambient_day_volume = volume as u8;
            self.tell(players, ambient_writer::AMBIENCE_VOLUME, &[1, volume as u32]);
        }
    }

    pub fn set_ambient_night_volume<P: Players + ?Sized>(&mut self, players: &mut P, volume: i32) {
        players.sws_message();
        if (0..=100).contains(&volume) && self.ambient_night_volume as i32 != volume {
            self.ambient_night_volume = volume as u8;
            self.tell(players, ambient_writer::AMBIENCE_VOLUME, &[0, volume as u32]);
        }
    }
}

// --- CSWArea ------------------------------------------------------------------------------------

/// CSWArea::~CSWArea: the dispatch table
/// then its nine blocks given back in this order.
pub const AREA_BLOCKS: [u16; 9] = [0x1c, 0x20, 0x24, 0x28, 0x18, 0x34, 0x40, 0x4c, 0x50];

pub fn area_destroy<L: Life + ?Sized>(life: &mut L) {
    for at in AREA_BLOCKS {
        life.free(Freed::AreaBlock(at));
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fog {
    pub words: [u32; 3],
    pub near: u32,
    pub far: u32,
}

pub fn area_set_fog(fog: &mut Fog, near: u32, far: u32, a: u32, b: u32, c: u32) -> u32 {
    fog.words = [a, b, c];
    fog.near = x87(near);
    fog.far = x87(far);
    1
}

pub fn area_set_is_night(area: &mut Area, value: u32) -> u32 {
    area.is_night = value;
    1
}

pub fn area_set_wind(area: &mut Area, power: u8) -> u32 {
    area.wind_power = power;
    1
}

/// A static bounding box, floats as
/// bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaticBox {
    pub min: [u32; 3],
    pub max: [u32; 3],
    pub id: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StaticBoxes {
    pub capacity: u32,
    pub boxes: Vec<StaticBox>,
}

pub fn add_static_bounding_box(s: &mut StaticBoxes, id: u32, min: [u32; 3], max: [u32; 3]) -> u32 {
    add_static_bounding_box_to(&mut s.capacity, &mut s.boxes, StaticBox { min, max, id })
}

/// AddStaticBoundingBox over any list of boxes (tsl-sim keeps tsl-walkmesh's) and its capacity.
pub fn add_static_bounding_box_to<B>(capacity: &mut u32, boxes: &mut Vec<B>, b: B) -> u32 {
    if boxes.len() as u32 == *capacity {
        let grown = capacity.wrapping_shl(1);
        *capacity = if (grown as i32) < 9 { 8 } else { grown };
    }
    boxes.push(b);
    boxes.len() as u32
}

pub fn remove_static_bounding_box(s: &mut StaticBoxes, id: u32) -> u32 {
    remove_static_bounding_box_from(&mut s.boxes, id, |b| b.id)
}

/// RemoveStaticBoundingBox over any list of boxes, `id_of` naming each box's id.
pub fn remove_static_bounding_box_from<B>(boxes: &mut Vec<B>, id: u32, id_of: impl Fn(&B) -> u32) -> u32 {
    match boxes.iter().position(|b| id_of(b) == id) {
        Some(at) => {
            boxes.remove(at);
            1
        }
        None => 0,
    }
}

// --- CSWRoom, CSWSRoom ----------------------------------------------------------------------------

/// CSWRoom: a layout room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    /// : the layout position (float bits).
    pub position: [u32; 3],
    /// : an orientation (w, x, y, z), (1, 0, 0, 0) from the constructor; nothing here writes it.
    pub orientation: [u32; 4],
    /// : the model's name (a CResRef).
    pub model: [u8; 16],
    /// : EnvAudio.
    pub env_audio: u32,
    /// : AmbientScale (float bits).
    pub ambient_scale: u32,
    /// : the layout names "****" (a room without a model).
    pub placeholder: u32,
}

/// The model name a placeholder room has.
pub const PLACEHOLDER_ROOM: &[u8] = b"****";

impl Room {
    pub fn new() -> Room {
        Room { position: [0; 3], orientation: [1.0f32.to_bits(), 0, 0, 0], model: [0; 16], env_audio: 0, ambient_scale: 1.0f32.to_bits(), placeholder: 0 }
    }

    pub fn set_room_info(&mut self, model: [u8; 16], position: [u32; 3]) {
        self.placeholder = resref_equals(&model, PLACEHOLDER_ROOM) as u32;
        self.model = model.map(|b| b.to_ascii_lowercase());
        self.position = position;
    }

    pub fn set_room_env_audio_props(&mut self, names: &[Vec<u8>], env_audio: &[u32], ambient_scale: &[u32]) {
        if self.placeholder != 0 {
            return;
        }
        let own = crate::object::resref_text(&self.model);
        let Some(i) = names.iter().position(|n| c_text(n).eq_ignore_ascii_case(&own)) else { return };
        if let (Some(&env), Some(&scale)) = (env_audio.get(i), ambient_scale.get(i)) {
            self.env_audio = env;
            self.ambient_scale = x87(scale);
        }
    }
}

impl Default for Room {
    fn default() -> Room {
        Room::new()
    }
}

/// The text up to its first NUL (a CExoString's CStr).
fn c_text(t: &[u8]) -> &[u8] {
    &t[..t.iter().position(|&b| b == 0).unwrap_or(t.len())]
}

fn resref_equals(name: &[u8; 16], text: &[u8]) -> bool {
    for (i, &n) in name.iter().enumerate() {
        let t = text.get(i).copied().unwrap_or(0);
        if !t.eq_ignore_ascii_case(&n) {
            return false;
        }
        if t == 0 {
            return true;
        }
    }
    true
}

/// What the CSWSRoom wrappers call on the room's walkmesh.
pub trait RoomMeshes {
    /// `new CSWRoomSurfaceMesh` (0xe8 bytes) and its constructor: the mesh's handle.
    fn new_mesh(&mut self) -> u32;
    /// ~CSWRoomSurfaceMesh and operator delete.
    fn delete_mesh(&mut self, mesh: u32);
    /// The mesh's virtual +8 (TransformToWorld) with the room's position.
    fn transform(&mut self, mesh: u32, position: [u32; 3]);
    /// on `mesh`(other mesh, value, this room's position, the other room's).
    fn stitch(&mut self, mesh: u32, other: u32, value: u32, position: [u32; 3], other_position: [u32; 3]) -> u32;
    /// on `mesh`(other mesh, a, b, this room's position, the other room's).
    fn stitch_pair(&mut self, mesh: u32, other: u32, a: u32, b: u32, position: [u32; 3], other_position: [u32; 3]) -> u32;
    /// The mesh's face normals, when it has them: face `face`'s.
    fn face_normal(&mut self, mesh: u32, face: i32) -> Option<[u32; 3]>;
}

/// CSWSRoom (0x4c bytes): CSWRoom and its walkmesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerRoom {
    pub room: Room,
    /// : the CSWRoomSurfaceMesh (0 for none).
    pub mesh: u32,
}

impl ServerRoom {
    pub fn new<M: RoomMeshes + ?Sized>(meshes: &mut M) -> ServerRoom {
        let room = Room::new();
        ServerRoom { room, mesh: meshes.new_mesh() }
    }

    /// CSWSRoom::~CSWSRoom: the mesh destroyed and freed when there is one, 0
    /// then ~CSWRoom.
    pub fn destroy<M: RoomMeshes + ?Sized>(&mut self, meshes: &mut M) {
        if self.mesh != 0 {
            meshes.delete_mesh(self.mesh);
        }
        self.mesh = 0;
    }

    /// : a room that isn't a
    /// placeholder has its mesh's virtual +8 called with its position.
    pub fn transform<M: RoomMeshes + ?Sized>(&self, meshes: &mut M) {
        if self.room.placeholder == 0 {
            meshes.transform(self.mesh, self.room.position);
        }
    }

    pub fn stitch<M: RoomMeshes + ?Sized>(&self, other: &ServerRoom, value: u32, meshes: &mut M) -> u32 {
        if self.room.placeholder != 0 || other.room.placeholder != 0 {
            return 0;
        }
        meshes.stitch(self.mesh, other.mesh, x87(value), self.room.position, other.room.position)
    }

    pub fn stitch_pair<M: RoomMeshes + ?Sized>(&self, other: &ServerRoom, a: u32, b: u32, meshes: &mut M) -> u32 {
        if self.room.placeholder != 0 || other.room.placeholder != 0 {
            return 0;
        }
        meshes.stitch_pair(self.mesh, other.mesh, a, b, self.room.position, other.room.position)
    }

    pub fn face_normal<M: RoomMeshes + ?Sized>(&self, face: i32, meshes: &mut M) -> [u32; 3] {
        let up = [0, 0, 1.0f32.to_bits()];
        if face < 0 {
            return up;
        }
        meshes.face_normal(self.mesh, face).unwrap_or(up)
    }
}

// --- CSWVarTable ----------------------------------------------------------------------------------

/// CSWVarTable's bytes (160 booleans as five words, then 32 numbers; nwscript's
/// `commands::locals::Image` reads and writes them: GetLocalBoolean's is
/// `locals::value(Boolean)`, SetLocalBoolean's `locals::write(Boolean)`
/// GetLocalNumber's `locals::value(Number)`).
pub const VAR_TABLE_SIZE: usize = 0x34;

/// (CSWVarTable's constructor, from CSWSObject's, CSWSArea's and CSWSModule's
/// plain ): the five words 0, then the 32 bytes 0.
pub fn var_table_new() -> [u8; VAR_TABLE_SIZE] {
    [0; VAR_TABLE_SIZE]
}

#[cfg(test)]
mod tests;
