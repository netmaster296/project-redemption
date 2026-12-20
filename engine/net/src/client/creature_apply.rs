//! The handler reads the record off the message and acts on the client creature (`GetCreatureByGameObjectID`, which
//! may find none: then it reads every field and writes nothing). Here the reads are the decoded record's fields, and
//! everything the handler does to the client is a call on an [`UpdateHost`], in the game's order:
//! - [`UpdateHost::load`]: a load from the creature (or the stats, appearance, property and party-status blocks it
//! points to) at the offset the engine reads, as a [`Field`]
//! - [`UpdateHost::step`]: a store ([`Step::Set`]) or a call that changes the client (an animation, a facing lock, the
//! waypoints, a feedback message, the stealth state, the perception list,...), each a [`Step`]
//! - the other methods: the questions the handler asks and branches on (the animation tests of `CSWCObject`, the
//! player's creature, the path's end, the hit-check and party tests,...).
//!
//! Three records are not applied (the game's handler is left to them):
//! - more than four attacks in an attack animation ([`Decline::Refused`]): the handler keeps the attacks in stack
//! arrays sized for three or four, and a fifth overwrites its stack cookie (the process ends)
//! - a target animation whose target BYTE is neither 1 nor 2: the handler hands its uninitialized local to the
//! attack data
//! - the stationary path the client keeps without reading its points (a creature whose path is active and whose
//! is not the record's path BYTE, with points sent for an animation the client thinks stationary): the
//! handler reads the rest of the record from where the points are, which the typed record cannot follow. This is
//! decided part way through, so a host that applies steps at once must be able to drop the record's steps.
//!
//! Two quirks of the engine that a record with exactly four attacks shows, and that are reproduced: the fourth
//! attack's first BOOL lands in the facing-lock object of the 0x2 bit and its second BOOL in the path's BOOL (the
//! arrays overlap the handler's own locals).
//!
//! The record's BOOLs are the bytes `ReadBOOL` returns (the wire DWORD's first byte); the decoded `Party` keeps
//! `flag_40` and `leader` as `bool`, so a wire byte other than 0 and 1 there is applied as 1 (the writer sends 0 or 1).

use super::read::ClientReader;
use super::world::{Applied, Deletion};
use crate::ids::{ClientId, OBJECT_INVALID};
use crate::loc::LocWire;
use crate::toserver::Decline;
use crate::update::{self, ActionTarget, UpdateObject, Vfx};
use crate::write::c_str;

/// The handler.
pub const HANDLER: u32 = 0x0080_79b0;

/// The squared-length limit of the handler's tests.
pub const SHORT: f64 = 1e-5f32 as f64;
/// The squared distance at which a stationary creature is moved at once.
pub const JUMP: f64 = 36.0;

pub const KEEPS_PLACE: [u16; 11] = [0x2716, 0x2718, 0x27ac, 0x272e, 0x27ab, 0x2736, 0x27aa, 0x2737, 0x2738, 0x2739, 0x273a];

/// The block a [`Field`] lives in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Base {
    /// The client creature (CSWCCreature, 0x470 bytes).
    Creature,
    /// `*(creature + 0x310)`, CSWCCreatureStats (the pointer the handler read on entry).
    Stats,
    /// `*(creature + 0x224)`, the creature's appearance block.
    Appearance,
    /// `*(creature + 0x68)` (`GetProperty0x68`), the model's property block.
    Property,
    /// `*(creature + 0x324)`, CSWCCreaturePartyStatus (0x20 bytes).
    PartyStatus,
}

/// How wide a [`Field`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Width {
    U8,
    U16,
    U32,
    /// A CExoString (8 bytes: the text pointer and the buffer size); stored by `CExoString::operator=`.
    Text,
}

/// A field the handler loads or stores, by the offset of the game's access.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    /// : the object id.
    Id,
    /// : what `ComputeZValue` takes first (tested for 0).
    ZSource,
    /// + 4i: the position.
    Position(u8),
    CurrentAnimation,
    /// (FLOAT): the animation speed.
    Speed,
    LoopingAnimation,
    /// : the property block's pointer (`GetProperty0x68`).
    PropertyPointer,
    /// : when 1, the next animation change sets the position at once.
    PlaceAtOnce,
    /// : the 0x1000 bit's BOOL (the hit-check flag).
    SheetFlag,
    Detect(u8),
    /// + 4i: the facing, for a creature that walks.
    FacingWalking(u8),
    /// + 4i: the facing.
    Facing(u8),
    /// + 4i: where a stationary creature stands.
    Target(u8),
    PathPoints,
    /// (BYTE).
    PathByteOld,
    /// (BYTE): the record's path BYTE.
    PathByte,
    /// (FLOAT).
    PathSpeed,
    Floats(u8),
    /// : the path is active.
    PathActive,
    Action,
    ActionObject,
    StateFlags,
    StateByte,
    Activity,
    StateObject,
    Standing,
    /// : the party status pointer (tested for 0).
    PartyStatusPointer,
    /// (a CExoArrayList of 8-byte entries: the id, then a flag BYTE): the perception list's count.
    PerceptionCount,
    /// Entry i's id.
    PerceptionId(u16),
    /// Entry i's flag BYTE (bit 0 seen, bit 1 heard, bit 4 the third BOOL).
    PerceptionBits(u16),
    AreaKey,
    /// : tested by the combat camera (0x40).
    CombatCameraFlag,
    SheetWord,
    SheetName,
    SheetByte(u8),
    ClassCount,
    Tag,
    HitPoints(u8),
    /// Stats (BYTE).
    DamageLevel,
    ForcePoints(u8),
    /// Appearance (FLOAT): the second 0x100 float / 1000.
    AppearanceHeight,
    /// Property : the 0x1000 bit's DWORD.
    PropertySheet,
    Party(u8),
    PartyCommander,
    PartyName,
}

/// The detect fields' offsets in the handler's order (0x20000: bits 0, 1, 2, 3, 4, 6, 5).
const DETECT: [u32; 7] = [0x198, 0x19c, 0x1a0, 0x1a4, 0x1a8, 0x1b0, 0x1b4];

impl Field {
    /// Where the field is: its block, its offset and its width.
    pub fn at(self) -> (Base, u32, Width) {
        use Base::*;
        use Width::*;
        let i = |n: u8| u32::from(n) * 4;
        match self {
            Field::Id => (Creature, 0x4, U32),
            Field::ZSource => (Creature, 0x20, U32),
            Field::Position(n) => (Creature, 0x24 + i(n), U32),
            Field::CurrentAnimation => (Creature, 0x48, U16),
            Field::Speed => (Creature, 0x4c, U32),
            Field::LoopingAnimation => (Creature, 0x58, U16),
            Field::PropertyPointer => (Creature, 0x68, U32),
            Field::PlaceAtOnce => (Creature, 0x9c, U32),
            Field::SheetFlag => (Creature, 0x190, U32),
            Field::Detect(bit) => (Creature, DETECT[bit as usize], U32),
            Field::FacingWalking(n) => (Creature, 0x1cc + i(n), U32),
            Field::Facing(n) => (Creature, 0x1d8 + i(n), U32),
            Field::Target(n) => (Creature, 0x1e4 + i(n), U32),
            Field::PathPoints => (Creature, 0x1f4, U16),
            Field::PathByteOld => (Creature, 0x1f7, U8),
            Field::PathByte => (Creature, 0x1f8, U8),
            Field::PathSpeed => (Creature, 0x204, U32),
            Field::Floats(n) => (Creature, 0x214 + i(n), U32),
            Field::PathActive => (Creature, 0x21c, U32),
            Field::Action => (Creature, 0x2dc, U32),
            Field::ActionObject => (Creature, 0x2e0, U32),
            Field::StateFlags => (Creature, 0x2e8, U16),
            Field::StateByte => (Creature, 0x2ea, U8),
            Field::Activity => (Creature, 0x2ec, U16),
            Field::StateObject => (Creature, 0x2f0, U32),
            Field::Standing => (Creature, 0x2f4, U8),
            Field::PartyStatusPointer => (Creature, 0x324, U32),
            Field::PerceptionCount => (Creature, 0x37c, U32),
            // The entries are reached through the list's data pointer; a host resolves them.
            Field::PerceptionId(_) => (Creature, 0x378, U32),
            Field::PerceptionBits(_) => (Creature, 0x378, U8),
            Field::AreaKey => (Creature, 0x3b4, U32),
            Field::CombatCameraFlag => (Creature, 0x3bc, U32),
            Field::SheetWord => (Stats, 0x24, U16),
            Field::SheetName => (Stats, 0x28, Text),
            Field::SheetByte(n) => (Stats, 0x30 + u32::from(n), U8),
            Field::ClassCount => (Stats, 0x32, U8),
            Field::Tag => (Stats, 0x84, Text),
            Field::HitPoints(n) => (Stats, [0x4c, 0x48, 0x4a, 0x4e][n as usize], U16),
            Field::DamageLevel => (Stats, 0x52, U8),
            Field::ForcePoints(n) => (Stats, [0x12a, 0x128, 0x12c, 0x126][n as usize], U16),
            Field::AppearanceHeight => (Appearance, 0x5c, U32),
            Field::PropertySheet => (Property, 0xd8, U32),
            Field::Party(n) => (PartyStatus, i(n), U32),
            Field::PartyCommander => (PartyStatus, 0x14, U32),
            Field::PartyName => (PartyStatus, 0x18, Text),
        }
    }
}

/// A store or a call the handler makes on the client, in its order.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// A store of the field's width (a FLOAT by its bits).
    Set { field: Field, value: u32 },
    /// `CExoString::operator=` into a text field.
    SetText { field: Field, text: Vec<u8> },
    /// Party status = the name `ReadCExoLocStringClient` makes of this loc string (a string reference is fetched
    /// from the talk table).
    SetLocText { field: Field, loc: LocWire },
    /// dispatch table (`SetPortraitId`) with the portrait WORD.
    PortraitId(u16),
    /// `C2DA::GetCExoStringEntry(portrait, "BaseResRef")` on portraits.2da: the handler
    /// builds "po_" + the entry into a resref it never uses (made with or without the creature).
    PortraitRow(u16),
    /// `CSWCCreatureStats::CheckCustomPortrait(&resref, custom)` (it may replace the resref with a
    /// default one), then dispatch table with the resref.
    CustomPortrait { resref: [u8; 16], custom: bool },
    /// `CSWCCreature::SetLockOrientationToObject(object, 0)`.
    LockOrientation { object: u32 },
    SetLoopingAnimation(u16),
    /// dispatch table with the position.
    SetPosition([u32; 3]),
    /// dispatch table `(animation, 0, 0)`.
    PlayAnimation(u16),
    /// The attack animations: a chain of `CSWCCombatAttackData` (0x48 bytes each, `allocator` and the
    /// constructor, linked through ) with one block per attack (one with the constructor's values for
    /// none), handed to dispatch table `(animation, first)`.
    AttackAnimation { animation: u16, attacks: Vec<AttackBlock> },
    TargetAnimation { animation: u16, kind: u8, object: u32, point: [u32; 3], action: u32, dword_1ec: u32 },
    ClearPath,
    /// `CSWCCreature::EvaluateNewWayPoints(n, points, path BYTE, &position)` over a fresh array of the
    /// record's points (freed after).
    EvaluateNewWayPoints { points: Vec<[u32; 3]>, path_byte: u8, position: [u32; 3] },
    MarkMoved,
    /// dispatch table with the vector `ComputeZValue` left (zeros when it was not called).
    SetZ([u32; 3]),
    /// dispatch table with the facing.
    SetOrientation([u32; 3]),
    /// A CSWCCMessageData (0x34 bytes) with SetObjectID(0, object), handed to AddFeedbackMessage(kind, data
    /// "").
    Feedback { kind: u16, object: u32 },
    /// `CExoSound::Play3DOneShotSound("sdr_invisible", position, 0.0, 0xb, 0, 0, 0.0, 0.0)` (on the sound
    /// object at ).
    StealthSound { position: [u32; 3] },
    /// `CSWCCreature::SetStealthState(state, flag)`.
    SetStealthState { state: u32, flag: u32 },
    HitcheckIgnore { add: bool, id: u32 },
    /// `CSWCCreature::ComputeWeaponOverlays(0, 0)`.
    ComputeWeaponOverlays,
    /// `CSWCItem::PowerItem(0, 0, 1, 0)` (0x7fe6c0) on the item this id found.
    PowerItem { item: u32 },
    /// on the client app.
    PartyNotice,
    /// `CSWCCreature::SetCombatState(state)`.
    SetCombatState(u32),
    CombatCamera,
    /// `GetInGameGui`, its answer dropped.
    InGameGui,
    AppearanceFlag(u32),
    /// dispatch table `(maximum)` on the object the creature's dispatch table `(slot, 0)` gave (slots 0xff, 0xfe).
    SlotForcePoints { slot: u32, maximum: u16 },
    NewPartyStatus,
    /// Perception entry i's flag BYTE = (BYTE & !0x13) | `bits` (bits 0, 1 and 4).
    PerceptionBits { index: u16, bits: u8 },
    /// Every perception entry freed and taken off the list (`DelIndex(0)` until it is empty).
    PerceptionClear,
    /// A new 8-byte entry
    /// added to the list; its index is the count before.
    PerceptionAdd { id: u32, bits: u8 },
    /// `CSWCCreature::UpdateRelativePerception(entry)`.
    UpdateRelativePerception { index: u16 },
    /// : stats = the WORD clamped to 0..=100 as a short, and
    /// `CSWCCreatureAppearance::SetAppearanceAlignment` when the creature has an appearance.
    SetAlignment(u16),
    SlotColour { slot: u32, alignment: u16, rgba: [u32; 4], flag: u32 },
    SetAlignment2(u16),
    /// `CSWCCreatureStats::SetClass(index, class)`.
    SetClass { index: u8, class: u8 },
    /// `CSWCCreatureStats::SetClassLevel(index, level)`.
    SetClassLevel { index: u8, level: u8 },
    JoinArea { area: u32 },
}

/// One attack of an attack animation, as the handler copies it into a `CSWCCombatAttackData`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AttackBlock {
    /// +4: the attacker (the record's id).
    pub attacker: u32,
    /// +8, : the record's third WORD and the damage WORD.
    pub w08: u16,
    pub damage: u16,
    /// (BYTE).
    pub b0c: u8,
    /// : the target.
    pub target: u32,
    pub w1a: u16,
    pub w1c: u16,
    pub w1e: u16,
    pub b20: u32,
    pub b24: u32,
    pub b28: u8,
}

/// The `CSWCObject` animation tests the handler branches on (each answers a BOOL it compares with 0 or 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Test {
    /// `AnimationStationary`.
    Stationary,
    /// `AnimationLooping`.
    Looping,
    /// `AnimationFireAndForget`.
    FireAndForget,
}

/// The client as the 'U' handler meets it.
pub trait UpdateHost {
    /// `CClientExoApp::GetCreatureByGameObjectID`: whether the client has the creature (asked on entry
    /// and again by the 0x80000 bit).
    fn find_creature(&mut self, id: u32) -> bool;
    /// A load (zero-extended; a FLOAT's bits).
    fn load(&mut self, field: Field) -> u32;
    /// A store or a call, in the handler's order. Stores must be visible to the loads after them.
    fn step(&mut self, step: Step);
    /// An animation test of the creature.
    fn test(&mut self, test: Test, animation: u16) -> u32;
    /// `CClientExoApp::GetPlayerCreatureId`.
    fn player_creature_id(&mut self) -> u32;
    /// `CClientExoApp::GetPlayerCreature`: the creature's id (+4), None when there is none.
    fn player_creature(&mut self) -> Option<u32>;
    /// The creature's dispatch table : the point its path leads to (None for a null pointer).
    fn path_end(&mut self) -> Option<[u32; 3]>;
    /// `HandleServerToPlayerUpdateVisualEffects` with the record's list, on the creature or (`false`) on
    /// none. False when it ran past the message: the handler then stops.
    fn visual_effects(&mut self, creature: bool, delta: &[(u8, Vfx)]) -> bool;
    /// `CSWCCreature::ComputeZValue(source, &position, position.z, &out)`: `out` after it (zeros before).
    fn compute_z(&mut self, source: u32, position: [u32; 3]) -> [u32; 3];
    /// `CClientExoApp::GetPlayerByGameObjectID` answers a player.
    fn is_player(&mut self, id: u32) -> bool;
    /// `CSWCCreature::GetEquippedItemID(slot)`.
    fn equipped_item(&mut self, slot: u32) -> u32;
    /// `CClientExoApp::GetItemByGameObjectID` finds an item.
    fn item_known(&mut self, id: u32) -> bool;
    /// `CSWParty::IsPartyMember(id)` on `GetSWParty`.
    fn party_member(&mut self, id: u32) -> bool;
    /// `GetSWParty`'s +0 (the member count).
    fn party_size(&mut self) -> i32;
    /// `GetClientOptions`'s (the camera option).
    fn camera_option(&mut self) -> u8;
    /// on the appearance block: the value in return value (`C2DA::GetFLOATEntry` * 1000.0 * 0.37).
    fn appearance_size(&mut self) -> f64;
    /// The creature's dispatch table `(slot, 0)` gives an object.
    fn slot_object(&mut self, slot: u32) -> bool;
    /// That object's dispatch table (its area), for slot 0xff.
    fn slot_object_area(&mut self, slot: u32) -> u32;
    /// `GetModule` and its area: the area's and, None without a module or an area.
    fn module_area(&mut self) -> Option<(u32, u32)>;
    fn not_app_object(&mut self, id: u32) -> bool;
}

/// `z*z + (y*y + x*x)` at double precision, stored as a FLOAT (the handler's x87 sequence).
pub fn sum_squares(v: [f32; 3]) -> f32 {
    let [x, y, z] = v.map(f64::from);
    (z * z + (y * y + x * x)) as f32
}

/// `fcomp; test ah, 0x41; jp`: at most the limit (not when greater or unordered).
fn at_most(x: f32, limit: f64) -> bool {
    f64::from(x) <= limit
}

/// `Vector::operator-=`: `a - b`, each component stored as a FLOAT.
pub fn difference(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `normalize`: (1, 0, 0) below a magnitude of 1e-9; else each component times 1 / magnitude (stored as
/// a FLOAT), each stored as a FLOAT. The magnitude is `vector_magnitude`: the square root of
/// `sum_squares`, stored as a FLOAT.
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let m = (f64::from(sum_squares(v))).sqrt() as f32;
    if f64::from(m) < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let inverse = (1.0 / f64::from(m)) as f32;
    v.map(|c| (f64::from(inverse) * f64::from(c)) as f32)
}

/// The alignment colour of the 0x1000 bit: `(r, g, b, a)` from the alignment WORD as a short.
pub fn alignment_colour(alignment: u16) -> [f32; 4] {
    let a = i32::from(alignment as i16);
    let p65 = f64::from(0.65f32);
    let p05 = f64::from(0.05f32);
    let p01 = f64::from(0.01f32);
    if a > 60 {
        let t = f64::from((f64::from(a - 60) / 40.0) as f32);
        let r = (t * p01 + (1.0 - t) * p65) as f32;
        let g = (t * p05 + (1.0 - t) * p65) as f32;
        [r, g, 1.0, t as f32]
    } else if a > 40 {
        let (r, g, b, t) = if a >= 50 {
            let t = f64::from((1.0 - f64::from(a - 50) / 10.0) as f32);
            let r = ((1.0 - t) * p65 + t) as f32;
            (r, r, 0.9f32, t)
        } else {
            let t = f64::from((f64::from(a - 40) / 10.0) as f32);
            let g = ((1.0 - t) * p65 + t) as f32;
            (1.0, g, g, t)
        };
        [r, g, b, (t * 0.5) as f32]
    } else {
        let t = f64::from((f64::from(40 - a) / 40.0) as f32);
        let g = (t * p05 + (1.0 - t) * p65) as f32;
        let b = (t * p01 + (1.0 - t) * p65) as f32;
        [1.0, g, b, t as f32]
    }
}

fn floats(bits: [u32; 3]) -> [f32; 3] {
    bits.map(f32::from_bits)
}

fn bits(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

pub fn target_played(animation: u16) -> u16 {
    match animation {
        0x2721 => 0x280a,
        0x2722 => 0x280b,
        0x2723 => 0x280c,
        0x2724 => 0x280d,
        0x274d => 0x2815,
        other => other,
    }
}

/// Why a record is left to the game before anything is applied, or None.
pub fn declined(u: &UpdateObject) -> Option<Decline> {
    if u.object_type != update::CREATURE {
        return Some(Decline::Left("an object type other than a creature"));
    }
    if u.mask & 4 == 0 {
        return None;
    }
    let Some(c) = u.creature_animation.as_ref() else {
        return Some(Decline::Left("a creature's 0x4 bit without its animation block"));
    };
    if update::anim_sends_attacks(u.animation) && c.attacks.len() > 4 {
        return Some(Decline::Refused("more than four attacks (the handler's stack arrays hold four; a fifth overwrites its cookie)"));
    }
    if update::anim_sends_target(u.animation) && c.target.is_none() {
        return Some(Decline::Left("a target BYTE other than 1 or 2 (the attack data takes the handler's uninitialized local)"));
    }
    None
}

/// HandleServerToPlayerCreatureUpdate_Update for one decoded creature record.
pub fn apply_update(u: &UpdateObject, host: &mut impl UpdateHost) -> Applied {
    if let Some(why) = declined(u) {
        return Err(why);
    }
    let id = u.id.raw();
    let mask = u.mask;
    let f = &u.creature;
    let has = host.find_creature(id);
    let load3 = |host: &mut dyn FnMut(Field) -> u32, field: fn(u8) -> Field| [host(field(0)), host(field(1)), host(field(2))];

    // 0x1 and 0x2: the record's position and facing, else the creature's.
    let mut position = [0u32; 3];
    if mask & 1 != 0 {
        position = u.position;
    } else if has {
        position = load3(&mut |x| host.load(x), Field::Position);
    }
    let mut facing = [0u32; 3];
    // : the facing-lock object (set by 0x2 only; the fourth attack's first BOOL lands here).
    let mut lock = OBJECT_INVALID;
    if mask & 2 != 0 {
        facing = u.orientation;
        lock = u.orientation_target.unwrap_or(ClientId::INVALID).raw();
        if f64::from(sum_squares(floats(facing))) < SHORT {
            facing[0] = 1.0f32.to_bits();
        }
    }

    // 0x20: the portrait.
    if mask & 0x20 != 0 {
        if has {
            host.step(Step::PortraitId(u.portrait));
        }
        if u.portrait >= 0xfffe {
            if has {
                host.step(Step::CustomPortrait { resref: u.portrait_resref, custom: u.portrait == 0xfffe });
            }
        } else {
            host.step(Step::PortraitRow(u.portrait));
        }
    }

    // 0x4: the speed, the animation and its sets.
    let mut animation: u16 = 0;
    if has {
        animation = host.load(Field::CurrentAnimation) as u16;
    }
    if mask & 4 != 0 && has {
        host.step(Step::Set { field: Field::Speed, value: u.anim_speed });
    }
    let mut from_message = true;
    let mut path_bool: u32 = 0;
    let mut attacks: Vec<AttackBlock> = Vec::new();
    let (mut action, mut kind, mut object, mut point, mut dword_1ec) = (0u32, 0u8, 0u32, [0u32; 3], 0u32);
    if mask & 4 != 0 {
        animation = u.animation;
        let c = u.creature_animation.as_ref().expect("declined() checked it");
        if update::anim_sends_attacks(animation) {
            for a in &c.attacks {
                attacks.push(AttackBlock {
                    attacker: id,
                    w08: a.w08,
                    damage: a.damage,
                    b0c: a.b5c,
                    target: a.target.raw(),
                    w1a: a.w12,
                    w1c: a.w14,
                    w1e: a.w64,
                    b20: a.b40 & 0xff,
                    b24: a.b48 & 0xff,
                    b28: a.b3a,
                });
            }
            // The fourth attack's BOOLs are stored over the facing lock and the path's BOOL.
            if let Some(a) = attacks.get(3) {
                lock = a.b20;
                path_bool = a.b24;
            }
        }
        if update::anim_sends_action(animation) {
            action = c.action;
            if has {
                host.step(Step::Set { field: Field::Action, value: c.action });
                host.step(Step::Set { field: Field::ActionObject, value: c.action_object.raw() });
            }
        }
        if update::anim_sends_target(animation) {
            match c.target.expect("declined() checked it") {
                ActionTarget::Object(o) => {
                    kind = 1;
                    object = o.raw();
                }
                ActionTarget::Point(p) => {
                    kind = 2;
                    object = OBJECT_INVALID;
                    point = p;
                }
            }
            dword_1ec = c.dword_1ec;
        }
    } else if has {
        from_message = false;
        animation = host.load(Field::CurrentAnimation) as u16;
    }

    // 0x8: the looping visual effects (the handler stops when its reader ran past the message).
    if mask & 8 != 0 && !host.visual_effects(has, &u.effects) {
        return Ok(());
    }

    // 0x4: the path BYTE.
    let mut path_byte: u8 = 0;
    if mask & 4 != 0 {
        path_byte = u.path.byte_28;
        if has {
            host.step(Step::Set { field: Field::PathByte, value: u32::from(path_byte) });
        }
    }
    let points: Vec<[u32; 3]> = u.path.points.iter().zip(u.path.point_z.iter().chain(std::iter::repeat(&0))).map(|(&(x, y), &z)| [x, y, z]).collect();
    let (mut path_speed, record_bool) = (1.0f32.to_bits(), u.path.bool_1138 & 0xff);
    // Reading the path's count, BOOL and FLOAT (the same in every branch that reads them).
    let read_path = |count: &mut u16, path_bool: &mut u32, path_speed: &mut u32| {
        *count = points.len() as u16;
        if *count > 0 {
            *path_bool = record_bool;
            if record_bool != 0 {
                *path_speed = u.path.float_1130;
            }
        }
    };

    // : the animation part is skipped (no creature, or a looping animation that keeps its place).
    let mut skip = !has;
    if has {
        if mask & 2 != 0 {
            let normal = bits(normalize(floats(facing)));
            for (i, &v) in normal.iter().enumerate() {
                host.step(Step::Set { field: Field::Facing(i as u8), value: v });
            }
            if host.load(Field::PathActive) != 0 {
                let own = host.load(Field::Id);
                if own != host.player_creature_id() {
                    let normal = bits(normalize(floats(facing)));
                    for (i, &v) in normal.iter().enumerate() {
                        host.step(Step::Set { field: Field::FacingWalking(i as u8), value: v });
                    }
                }
            }
            host.step(Step::LockOrientation { object: lock });
        }
        let old = host.load(Field::CurrentAnimation) as u16;
        if host.test(Test::Stationary, old) == 0
            && host.test(Test::Stationary, animation) == 1
            && host.test(Test::Looping, animation) == 1
            && !KEEPS_PLACE.contains(&animation)
        {
            host.step(Step::SetLoopingAnimation(animation));
            if let Some(end) = host.path_end() {
                if mask & 1 == 0 {
                    skip = true;
                } else {
                    let mut d = difference(floats(end), floats(position));
                    d[2] = 0.0;
                    if at_most(sum_squares(d), SHORT) {
                        skip = true;
                    }
                }
            }
        }
        if !skip {
            let place = (host.test(Test::Stationary, old) == 1 && host.test(Test::Stationary, animation) == 0 && {
                let here = load3(&mut |x| host.load(x), Field::Position);
                at_most(sum_squares(floats(here)), SHORT)
            }) || host.load(Field::PlaceAtOnce) == 1;
            if place {
                if mask & 1 != 0 {
                    host.step(Step::SetPosition(position));
                    for (i, &v) in position.iter().enumerate() {
                        host.step(Step::Set { field: Field::Target(i as u8), value: v });
                    }
                }
                host.step(Step::Set { field: Field::PlaceAtOnce, value: 0 });
            }
            if host.test(Test::FireAndForget, animation) == 0 {
                if from_message {
                    host.step(Step::PlayAnimation(animation));
                }
            } else if mask & 4 != 0 {
                if update::anim_sends_attacks(animation) {
                    host.step(Step::AttackAnimation { animation, attacks: attacks.clone() });
                } else if update::anim_sends_target(animation) {
                    host.step(Step::PlayAnimation(target_played(animation)));
                    host.step(Step::TargetAnimation { animation, kind, object, point, action, dword_1ec });
                }
            }
        }
    }

    if !skip {
        let mut count: u16 = 0;
        if host.test(Test::Stationary, animation) == 0 {
            if mask & 4 != 0 {
                read_path(&mut count, &mut path_bool, &mut path_speed);
            } else {
                count = host.load(Field::PathPoints) as u16;
            }
        } else {
            if mask & 4 != 0 {
                read_path(&mut count, &mut path_bool, &mut path_speed);
            }
            let keep = path_bool != 0 || host.load(Field::PathActive) != 0;
            if !keep || path_byte == 0 || host.load(Field::PathByteOld) as u8 == path_byte {
                host.step(Step::ClearPath);
                count = 0;
            } else if count != 0 {
                return Err(Decline::Left("a stationary path kept without reading its points (the handler reads the rest of the record from them)"));
            }
        }
        if count > 0 {
            let active = path_bool != 0 || host.load(Field::PathActive) != 0;
            host.step(Step::Set { field: Field::PathActive, value: active as u32 });
            host.step(Step::Set { field: Field::PathSpeed, value: path_speed });
        }
        if host.test(Test::Stationary, animation) == 0 && count > 0 {
            if mask & 4 != 0 {
                let mut ended = false;
                if let Some(end) = host.path_end() {
                    let last = floats(points[count as usize - 1]);
                    let mut d = difference(floats(end), last);
                    d[2] = 0.0;
                    if at_most(sum_squares(d), SHORT) {
                        let here = load3(&mut |x| host.load(x), Field::Position);
                        let mut e = difference(floats(here), last);
                        e[2] = 0.0;
                        if at_most(sum_squares(e), SHORT) {
                            let looping = host.load(Field::LoopingAnimation) as u16;
                            host.step(Step::PlayAnimation(looping));
                        }
                        ended = true;
                    }
                }
                if !ended {
                    host.step(Step::EvaluateNewWayPoints { points: points.clone(), path_byte, position });
                }
            }
            if mask & 2 != 0 && lock == OBJECT_INVALID {
                host.step(Step::LockOrientation { object: OBJECT_INVALID });
            }
        } else if host.load(Field::PathActive) == 0 || path_byte == 0 || host.load(Field::PathByteOld) as u8 == path_byte {
            let mut z = [0u32; 3];
            let source = host.load(Field::ZSource);
            if source != 0 {
                z = host.compute_z(source, position);
            }
            if mask & 1 != 0 {
                let target = load3(&mut |x| host.load(x), Field::Target);
                let d = difference(floats(target), floats(position));
                if SHORT < f64::from(sum_squares(d)) {
                    for (i, &v) in position.iter().enumerate() {
                        host.step(Step::Set { field: Field::Target(i as u8), value: v });
                    }
                    host.step(Step::MarkMoved);
                    host.step(Step::SetZ(z));
                }
                let here = floats(load3(&mut |x| host.load(x), Field::Position));
                let e = difference(here, floats(position));
                if at_most(sum_squares(here), SHORT) || f64::from(sum_squares(e)) >= JUMP {
                    host.step(Step::SetPosition(position));
                    host.step(Step::SetZ(z));
                    if mask & 2 != 0 {
                        host.step(Step::SetOrientation(facing));
                    }
                }
            }
        }
    } else if mask & 4 != 0 {
        let mut count = 0;
        read_path(&mut count, &mut path_bool, &mut path_speed);
        if count > 0 && has {
            let active = path_bool != 0 || host.load(Field::PathActive) != 0;
            host.step(Step::Set { field: Field::PathActive, value: active as u32 });
            host.step(Step::Set { field: Field::PathSpeed, value: path_speed });
        }
    }

    // 0x40: the AI state, stealth and combat state.
    if mask & 0x40 != 0 {
        let (state, flag, combat) = (f.b511, f.bool_11e4 & 0xff, f.bool_520 & 0xff);
        let state_object = if f.b1116 == 2 { f.id_1118.raw() } else { OBJECT_INVALID };
        if has && state <= 1 {
            let (was, kind) = if state == 1 { (0, 0x55) } else { (1, 0x56) };
            if host.load(Field::Detect(1)) == was {
                let object = host.load(Field::Id);
                host.step(Step::Feedback { kind, object });
                if host.load(Field::Id) == host.player_creature_id() {
                    let here = load3(&mut |x| host.load(x), Field::Position);
                    host.step(Step::StealthSound { position: here });
                }
            }
            host.step(Step::SetStealthState { state: u32::from(state), flag });
        }
        if f.w1114 == 0 {
            if has {
                let own = host.load(Field::Id);
                if !host.is_player(own) && host.load(Field::SheetFlag) == 0 {
                    let own = host.load(Field::Id);
                    host.step(Step::HitcheckIgnore { add: true, id: own });
                }
                host.step(Step::ComputeWeaponOverlays);
                for slot in [0x10, 0x20] {
                    let item = host.equipped_item(slot);
                    if host.item_known(item) {
                        host.step(Step::PowerItem { item });
                    }
                }
                let own = host.load(Field::Id);
                if host.party_member(own) && host.party_size() > 1 {
                    host.step(Step::PartyNotice);
                }
            }
        } else if has {
            let own = host.load(Field::Id);
            host.step(Step::HitcheckIgnore { add: false, id: own });
        }
        if has {
            host.step(Step::Set { field: Field::StateFlags, value: u32::from(f.w1114) });
            host.step(Step::Set { field: Field::StateByte, value: u32::from(f.b1116) });
            host.step(Step::Set { field: Field::Activity, value: u32::from(f.w1120) });
            host.step(Step::Set { field: Field::Standing, value: u32::from(f.ai_reputation) });
            host.step(Step::Set { field: Field::StateObject, value: state_object });
            host.step(Step::SetCombatState(combat));
            if combat != 0 && host.load(Field::CombatCameraFlag) != 0 && host.camera_option() == 5 {
                host.step(Step::CombatCamera);
            }
            host.step(Step::InGameGui);
        }
    }

    // 0x100: two floats, the appearance's height and its flag.
    if mask & 0x100 != 0 && has {
        let [a, b] = f.floats_100;
        host.step(Step::Set { field: Field::Floats(0), value: a });
        host.step(Step::Set { field: Field::Floats(1), value: b });
        let second = f64::from(f32::from_bits(b));
        host.step(Step::Set { field: Field::AppearanceHeight, value: ((second / 1000.0) as f32).to_bits() });
        let size = host.appearance_size();
        host.step(Step::AppearanceFlag(u32::from(second < size)));
    }

    // 0x40000 (the area), 0x200 (the tile) are read and dropped.

    if mask & 0x400 != 0 && has {
        for i in [1u8, 2, 0, 3] {
            host.step(Step::Set { field: Field::HitPoints(i), value: u32::from(f.hit_points[i as usize]) });
        }
    }

    // 0x80000: the Force points, on the creature a second lookup finds.
    if mask & 0x80000 != 0 && host.find_creature(id) {
        for i in [1u8, 2, 0, 3] {
            host.step(Step::Set { field: Field::ForcePoints(i), value: u32::from(f.force_points[i as usize]) });
        }
        for slot in [0xff, 0xfe] {
            if host.slot_object(slot) {
                host.step(Step::SlotForcePoints { slot, maximum: f.force_points[3] });
            }
        }
    }

    // 0x10000: the two names are read and dropped.

    // 0x4000: the party status.
    if mask & 0x4000 != 0 && has {
        let p = &f.party;
        let values = [p.bool_10e8 & 0xff, u32::from(p.flag_40), p.singleton & 0xff, u32::from(p.leader), p.bool_1038 & 0xff];
        if host.load(Field::PartyStatusPointer) == 0 {
            host.step(Step::NewPartyStatus);
        }
        for (i, &v) in values.iter().enumerate() {
            host.step(Step::Set { field: Field::Party(i as u8), value: v });
        }
        if values[4] != 0 {
            let (commander, name) = match &p.commander {
                Some((c, name, _)) => (c.raw(), name.clone()),
                None => (OBJECT_INVALID, LocWire::Text(Vec::new())),
            };
            host.step(Step::Set { field: Field::PartyCommander, value: commander });
            host.step(Step::SetLocText { field: Field::PartyName, loc: name });
        }
    }

    // 0x8000: the perception entry of the player's creature.
    if mask & 0x8000 != 0 {
        let player = host.player_creature().unwrap_or(OBJECT_INVALID);
        let v = f.visibility.unwrap_or_default().map(|b| (b & 0xff) as u8);
        if has {
            let count = host.load(Field::PerceptionCount) as i32;
            let mut found = None;
            for i in 0..count.max(0) {
                if host.load(Field::PerceptionId(i as u16)) == player {
                    found = Some(i as u16);
                    break;
                }
            }
            let third = (v[2] & 1) << 4;
            if player == id {
                let bits = 0x3 | third;
                let index = match found {
                    Some(i) => {
                        host.step(Step::PerceptionBits { index: i, bits });
                        i
                    }
                    None => {
                        let at = host.load(Field::PerceptionCount) as u16;
                        host.step(Step::PerceptionAdd { id: player, bits });
                        at
                    }
                };
                host.step(Step::UpdateRelativePerception { index });
            } else {
                let bits = ((v[1] & 1) << 1) | (v[0] & 1) | third;
                match found {
                    Some(i) => host.step(Step::PerceptionBits { index: i, bits }),
                    None => {
                        if count > 0 {
                            host.step(Step::PerceptionClear);
                        }
                        if player != OBJECT_INVALID {
                            host.step(Step::PerceptionAdd { id: player, bits });
                        }
                    }
                }
            }
        }
    }

    // 0x20000: the detect byte, a feedback message for each field it changes.
    if mask & 0x20000 != 0 && has {
        let feedback = [(0x53u16, 0x54u16), (0x55, 0x56), (0x57, 0x58), (0x59, 0x5a), (0x5b, 0x5c), (0xa6, 0xa7), (0xa8, 0xa9)];
        // The fields in the handler's order: bits 0 to 4, then 6, then 5.
        for (n, bit) in [0u8, 1, 2, 3, 4, 6, 5].into_iter().enumerate() {
            let field = Field::Detect(n as u8);
            let on = f.detect >> bit & 1 != 0;
            let (on_kind, off_kind) = feedback[n];
            if host.load(field) == u32::from(!on) {
                let object = host.load(Field::Id);
                host.step(Step::Feedback { kind: if on { on_kind } else { off_kind }, object });
            }
            if n == 1 {
                host.step(Step::SetStealthState { state: u32::from(on), flag: 0 });
            } else {
                host.step(Step::Set { field, value: u32::from(on) });
            }
        }
    }

    // 0x800: the damage level.
    if mask & 0x800 != 0 && has {
        host.step(Step::Set { field: Field::DamageLevel, value: u32::from(f.damage_level) });
    }

    // 0x1000: the sheet, the alignment's colour, the classes.
    if mask & 0x1000 != 0 {
        let s = &f.sheet;
        if has {
            host.step(Step::SetText { field: Field::Tag, text: c_str(&s.tag).to_vec() });
            host.step(Step::Set { field: Field::SheetWord, value: u32::from(s.w0e0) });
            host.step(Step::SetText { field: Field::SheetName, text: c_str(&s.s0e4).to_vec() });
            host.step(Step::Set { field: Field::SheetByte(0), value: u32::from(s.b0ec) });
            host.step(Step::Set { field: Field::SheetByte(1), value: u32::from(s.b064) });
            host.step(Step::SetAlignment(s.w18a));
            let rgba = alignment_colour(s.w18a).map(f32::to_bits);
            let flag = u32::from(s.w0e0 != 5);
            for slot in [0xff, 0xfe] {
                if host.slot_object(slot) {
                    host.step(Step::SlotColour { slot, alignment: s.w18a, rgba, flag });
                }
            }
            host.step(Step::SetAlignment2(s.w18c));
            if host.load(Field::PropertyPointer) != 0 {
                host.step(Step::Set { field: Field::PropertySheet, value: s.d1110 });
            }
            let sheet_flag = s.bool_f8 & 0xff;
            host.step(Step::Set { field: Field::SheetFlag, value: sheet_flag });
            if sheet_flag == 1 {
                let own = host.load(Field::Id);
                host.step(Step::HitcheckIgnore { add: false, id: own });
            } else {
                let own = host.load(Field::Id);
                if !host.is_player(own) && host.load(Field::StateFlags) == 0 {
                    let own = host.load(Field::Id);
                    host.step(Step::HitcheckIgnore { add: true, id: own });
                }
            }
            host.step(Step::Set { field: Field::ClassCount, value: s.classes.len() as u32 & 0xff });
        }
        for (i, &(class, level)) in s.classes.iter().enumerate() {
            if has {
                host.step(Step::SetClass { index: i as u8, class });
                host.step(Step::SetClassLevel { index: i as u8, level });
            }
        }
    }

    // 0x2000: the creature joins the module's area.
    if mask & 0x2000 != 0
        && has
        && let Some((key, area)) = host.module_area()
        && host.load(Field::AreaKey) == key
        && host.slot_object(0xff)
        && host.slot_object_area(0xff) != area
    {
        let own = host.load(Field::Id);
        if host.not_app_object(own) {
            host.step(Step::JoinArea { area });
        }
    }
    Ok(())
}


pub const CREATURE_ADD: u32 = 0x0080_4ad0;
/// the creature's 'D' record.
pub const CREATURE_DELETE: u32 = 0x0080_7730;
pub const SET_PLAYER_CREATURE: u32 = 0x0080_74e0;
pub const CREATURE_NAME: u32 = 0x0082_b0c0;

/// The 'A' record of a creature as reads it (after the object type BYTE).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreatureAdd {
    pub id: u32,
    /// The in-party BYTE (`SetInParty(byte == 1)`).
    pub in_party: u8,
    pub position: [u32; 3],
    pub facing: [u32; 3],
    /// Stored.
    pub word: u16,
}

/// The 'D' record of a creature as reads it: the id, two BOOLs, a DWORD and a BOOL.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreatureDelete {
    pub id: u32,
    /// Nonzero: the fade takes 0 ms, else 45,000.
    pub instant: u32,
    /// Picks the fade (see `apply_creature_delete`).
    pub hidden: u32,
    /// The fade's last argument when `hidden` is 0.
    pub dword: u32,
    /// Nonzero: a body bag may be left (the appearance's Body_Bag row in bodybag.2da).
    pub dead: u32,
}

/// Reads the creature 'A' record.
pub fn read_creature_add(bytes: &[u8]) -> Option<(CreatureAdd, u32)> {
    let mut r = ClientReader::new(bytes);
    let a = CreatureAdd {
        id: r.client_object(),
        in_party: r.byte(),
        position: [r.float_bits(), r.float_bits(), r.float_bits()],
        facing: [r.float_bits(), r.float_bits(), r.float_bits()],
        word: r.word(),
    };
    (!r.overflowed()).then_some((a, r.position()))
}

/// Reads the creature 'D' record.
pub fn read_creature_delete(bytes: &[u8]) -> Option<(CreatureDelete, u32)> {
    let mut r = ClientReader::new(bytes);
    let d = CreatureDelete { id: r.client_object(), instant: r.boolean(), hidden: r.boolean(), dword: r.dword(), dead: r.boolean() };
    (!r.overflowed()).then_some((d, r.position()))
}

impl CreatureAdd {
    /// The 'A' record's values from the typed record (`RecordValue::Create`: the id and the body):
    /// what `read_creature_add` gives for the same bytes. `None` for a body of another type.
    pub fn from_body(id: ClientId, body: &update::CreateBody) -> Option<CreatureAdd> {
        let update::CreateBody::Creature { flag_11ac, position, orientation, animation } = body else {
            return None;
        };
        Some(CreatureAdd { id: id.raw(), in_party: u8::from(*flag_11ac), position: *position, facing: *orientation, word: *animation })
    }
}

/// `CreatureAdd::from_body`; a body of another type gives the record with only the id.
impl From<(ClientId, &update::CreateBody)> for CreatureAdd {
    fn from((id, body): (ClientId, &update::CreateBody)) -> CreatureAdd {
        CreatureAdd::from_body(id, body).unwrap_or(CreatureAdd { id: id.raw(), ..Default::default() })
    }
}

/// The creature's 'D' values from the typed record (`RecordValue::Delete`; meaningful for object type 5):
/// what `read_creature_delete` gives for the same bytes.
impl From<&Deletion> for CreatureDelete {
    fn from(d: &Deletion) -> CreatureDelete {
        // The handler keeps a BOOL's first byte (`ReadBOOL`).
        CreatureDelete { id: d.id.raw(), instant: d.fields[0] & 0xff, hidden: d.fields[1] & 0xff, dword: d.fields[2], dead: d.fields[3] & 0xff }
    }
}

impl From<Deletion> for CreatureDelete {
    fn from(d: Deletion) -> CreatureDelete {
        CreatureDelete::from(&d)
    }
}

/// A field of the creature the life handlers load or store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LifeField {
    E4,
    /// (`Field::PlaceAtOnce`).
    PlaceAtOnce,
    FacingWalking(u8),
    Facing(u8),
    Target(u8),
    /// (WORD).
    Word3ec,
    B8,
    Follow(u8),
    Area,
    Id,
    AppearanceRow,
}

impl LifeField {
    /// The offset and the width (the appearance row's offset is into the appearance block).
    pub fn at(self) -> (u32, u8) {
        let i = |n: u8| u32::from(n) * 4;
        match self {
            LifeField::E4 => (0xe4, 4),
            LifeField::PlaceAtOnce => (0x9c, 4),
            LifeField::FacingWalking(n) => (0x1cc + i(n), 4),
            LifeField::Facing(n) => (0x1d8 + i(n), 4),
            LifeField::Target(n) => (0x1e4 + i(n), 4),
            LifeField::Word3ec => (0x3ec, 2),
            LifeField::B8 => (0x1b8, 4),
            LifeField::Follow(n) => (0x32c + i(n), 4),
            LifeField::Area => (0x20, 4),
            LifeField::Id => (0x4, 4),
            LifeField::AppearanceRow => (0x18, 2),
        }
    }
}

/// A store or a call of the life handlers, in their order. `Set` and the object calls act on the record's creature
/// (after `NewCreature`, on the creature just made).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LifeStep {
    Set { field: LifeField, value: u32 },
    /// on the player's creature (the party's effect toggle).
    PartyEffect(u32),
    /// `CSWCObject::SetDesiredFadeState(a, b, c, d)` (0x7f1650) and `SetFadeState(a)` (0x7f18c0).
    DesiredFade([u32; 4]),
    Fade(u32),
    /// `allocator(0x470)` and `CSWCCreature`'s constructor.
    NewCreature,
    SetId(u32),
    SetArea(u32),
    SetInParty(u32),
    SetPosition([u32; 3]),
    SetOrientation([u32; 3]),
    /// `GetClientAIMaster->AddObject(creature)`.
    AddToAiMaster,
    /// dispatch table `(area)`.
    JoinArea(u32),
    /// dispatch table.
    Vtable0xbc,
    /// `CSWCCreature::SetCombatState`.
    SetCombatState(u32),
    BodyBag(u32),
    /// on the client app.
    Call740fe0,
    /// `CClientExoApp::SetPlayerCreature(id)`.
    SetPlayerCreature(u32),
    /// The old creature's player object = id.
    PlayerObject(u32),
    /// `CSWCModule::SetCameraFollow(id, 1)` on the module's.
    CameraFollow(u32),
    /// `GetPlayerByGameObjectID(id)` with its answer dropped; `CSWCCreatureStats::GetMaxHitPoints` (dropped)
    /// `AttachPlayerGameObjectToArea`.
    PlayerByIdDropped(u32),
    MaxHitPoints,
    AttachToArea,
    /// dispatch table `(0x138b, 0, INVALID, INVALID, 0, 0, &zero)` on the new creature; dispatch table `(0x138b)` on the old.
    AddEffect,
    RemoveEffect,
    /// `SendPlayerToServerMessage(0xe, 2, 0, 0)` (the party message 14/2).
    SendPartyMessage,
    Call7736d0,
}

/// What `GetModule` gives the life handlers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Module {
    /// tested by SetPlayerCreature.
    pub m40: u32,
    /// the area (0 for none).
    pub area: u32,
    /// The area's and +4.
    pub area_188: u32,
    pub area_flags: u32,
}

/// The client as the life handlers meet it.
pub trait LifeHost {
    /// `GetCreatureByGameObjectID(id)` finds a creature.
    fn find_creature(&mut self, id: u32) -> bool;
    /// `GetPlayerCreature`: the creature's id, None for none.
    fn player_creature(&mut self) -> Option<u32>;
    /// A load from the record's creature.
    fn load(&mut self, field: LifeField) -> u32;
    fn step(&mut self, step: LifeStep);
    /// `GetModule`, None without a module.
    fn module(&mut self) -> Option<Module>;
    /// `GetGameObjectArray->AddExternalObject(&id, creature, 1)`: the BYTE it answers (0 is success).
    fn add_external_object(&mut self, id: u32) -> u8;
    /// `CSWCCreature::GetServerCreature` is not null.
    fn server_creature(&mut self) -> bool;
    /// appearance.2da's "Body_Bag" of the row and bodybag.2da's "Corpse" of that (`C2DA::GetINTEntry` by name,
    /// None when not found).
    fn body_bag(&mut self, row: u16) -> Option<u32>;
    fn corpse(&mut self, bag: u32) -> Option<u32>;
    /// `GetPlayerByGameObjectID(id)` finds a player.
    fn is_player(&mut self, id: u32) -> bool;
    /// The global at (when set the camera's follow flags are stored instead of SetCameraFollow).
    fn follow_global(&mut self) -> u32;
}

/// for one record: false where the handler returns 0 (the object array refused the creature).
pub fn apply_creature_add(a: &CreatureAdd, host: &mut impl LifeHost) -> Result<bool, Decline> {
    let player = host.player_creature();
    let had = host.find_creature(a.id);
    if had {
        host.step(LifeStep::Set { field: LifeField::E4, value: 0 });
        if player.is_some() {
            host.step(LifeStep::PartyEffect(a.id));
        }
        host.step(LifeStep::DesiredFade([1, 0, 0, 0]));
        host.step(LifeStep::Set { field: LifeField::PlaceAtOnce, value: 1 });
    }
    let Some(module) = host.module().filter(|m| m.area != 0) else {
        return Err(Decline::Refused("a creature's 'A' record without a module or an area (the handler reads through null)"));
    };
    if !had {
        if !host.find_creature(a.id) {
            host.step(LifeStep::NewCreature);
            host.step(LifeStep::SetId(a.id));
            host.step(LifeStep::SetArea(module.area));
            host.step(LifeStep::SetInParty(u32::from(a.in_party == 1)));
            host.step(LifeStep::SetPosition(a.position));
            host.step(LifeStep::SetOrientation(a.facing));
            let n = bits(normalize(floats(a.facing)));
            for (i, &v) in n.iter().enumerate() {
                host.step(LifeStep::Set { field: LifeField::FacingWalking(i as u8), value: v });
            }
            for (i, &v) in n.iter().enumerate() {
                host.step(LifeStep::Set { field: LifeField::Facing(i as u8), value: v });
            }
            for (i, &v) in a.position.iter().enumerate() {
                host.step(LifeStep::Set { field: LifeField::Target(i as u8), value: v });
            }
            if host.add_external_object(a.id) != 0 {
                return Ok(false);
            }
            host.step(LifeStep::AddToAiMaster);
        }
        if player.is_some() {
            host.step(LifeStep::PartyEffect(a.id));
        }
        host.step(LifeStep::Fade(1));
        host.step(LifeStep::DesiredFade([1, 0, 0, 0]));
    }
    host.step(LifeStep::JoinArea(module.area_188));
    host.step(LifeStep::Set { field: LifeField::Word3ec, value: u32::from(a.word) });
    host.step(LifeStep::Set { field: LifeField::E4, value: 0 });
    Ok(true)
}

/// for one record.
pub fn apply_creature_delete(d: &CreatureDelete, host: &mut impl LifeHost) {
    let time = if d.instant != 0 { 0 } else { 45_000 };
    if !host.find_creature(d.id) {
        return;
    }
    let server = host.server_creature();
    if d.dead == 0 {
        if d.hidden != 0 {
            host.step(LifeStep::Fade(0));
            host.step(LifeStep::DesiredFade([0, 1, time, 0]));
        } else {
            host.step(LifeStep::Fade(1));
            host.step(LifeStep::DesiredFade([0, 1, time, d.dword]));
        }
    } else if host.load(LifeField::Area) != 0 {
        let mut bag = true;
        let row = host.load(LifeField::AppearanceRow) as u16;
        if let Some(b) = host.body_bag(row)
            && let Some(corpse) = host.corpse(b)
            && corpse != 0
        {
            bag = false;
        }
        if bag {
            let id = host.load(LifeField::Id);
            host.step(LifeStep::BodyBag(id));
        }
    }
    host.step(LifeStep::Vtable0xbc);
    host.step(LifeStep::SetCombatState(0));
    host.step(LifeStep::Set { field: LifeField::B8, value: 0 });
    if server || host.load(LifeField::Area) == 0 {
        host.step(LifeStep::Set { field: LifeField::E4, value: 1 });
    }
}

/// : true where the handler returns 1.
pub fn apply_set_player_creature(id: u32, host: &mut impl LifeHost) -> bool {
    host.step(LifeStep::Call740fe0);
    let old = host.player_creature();
    host.step(LifeStep::SetPlayerCreature(id));
    if let Some(old) = old
        && host.is_player(old)
    {
        host.step(LifeStep::PlayerObject(id));
    }
    if !host.find_creature(id) {
        return false;
    }
    let Some(module) = host.module() else { return false };
    if module.m40 == 0 {
        return false;
    }
    let follow = |host: &mut dyn LifeHost| {
        if host.follow_global() == 0 {
            host.step(LifeStep::CameraFollow(id));
        } else {
            host.step(LifeStep::Set { field: LifeField::Follow(0), value: 1 });
            host.step(LifeStep::Set { field: LifeField::Follow(1), value: 1 });
        }
    };
    if old == Some(id) {
        follow(host);
        return true;
    }
    host.step(LifeStep::PlayerByIdDropped(id));
    host.step(LifeStep::MaxHitPoints);
    host.step(LifeStep::AttachToArea);
    follow(host);
    if host.module().is_some_and(|m| m.area != 0) && host.module().is_some_and(|m| m.area_flags & 8 != 0) {
        host.step(LifeStep::AddEffect);
        if old.is_some() {
            host.step(LifeStep::RemoveEffect);
        }
    }
    host.step(LifeStep::SendPartyMessage);
    true
}

/// for its id: true where it returns 1.
pub fn apply_creature_name(id: u32, host: &mut impl LifeHost) -> bool {
    if !host.find_creature(id) {
        return false;
    }
    host.step(LifeStep::Call7736d0);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limits_are_the_floats_widened() {
        assert_eq!(SHORT, 9.999_999_747_378_752e-6);
        assert_eq!(f64::from(0.65f32), 0.649_999_976_158_142_1);
    }

    #[test]
    fn normalize_follows_the_magnitude_and_the_reciprocal() {
        assert_eq!(normalize([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(normalize([3.0, 4.0, 0.0]), [0.6, 0.8, 0.0]);
        let n = normalize([1.0, 1.0, 1.0]);
        assert!(n.iter().all(|&c| (c - 0.577_350_3).abs() < 1e-6));
    }

    #[test]
    fn the_colour_bands_meet_where_the_handler_switches() {
        // Neutral (50): (0.65 + 0.35, ..., 0.9, 0.5): t = 1.0 then halved.
        assert_eq!(alignment_colour(50), [1.0, 1.0, 0.9, 0.5]);
        // Light side at 100: t = 1, r = 0.01, g = 0.05 (the floats the constants widen), b = 1.
        assert_eq!(alignment_colour(100), [0.01, 0.05, 1.0, 1.0]);
        // Dark side at 0: t = 1, r = 1, g = 0.05, b = 0.01; the words are shorts (-5 is past the dark end).
        assert_eq!(alignment_colour(0), [1.0, 0.05, 0.01, 1.0]);
        assert_eq!(alignment_colour((-5i16) as u16)[3], 1.125);
    }

    #[test]
    fn a_record_the_handler_cannot_survive_or_follow_is_declined() {
        use crate::update::{Attack, CreatureAnimation};
        let mut u = UpdateObject { object_type: update::CREATURE, mask: 4, animation: 0x2719, ..Default::default() };
        u.creature_animation = Some(CreatureAnimation { attacks: vec![Attack::default(); 5], ..Default::default() });
        assert!(matches!(declined(&u), Some(Decline::Refused(_))));
        u.creature_animation = Some(CreatureAnimation { attacks: vec![Attack::default(); 4], ..Default::default() });
        assert_eq!(declined(&u), None);
        u.animation = 0x2721;
        assert!(matches!(declined(&u), Some(Decline::Left(_))));
        u.object_type = 9;
        assert!(matches!(declined(&u), Some(Decline::Left(_))));
    }
}
