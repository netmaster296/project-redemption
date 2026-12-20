//! The KOTOR II client sends two of these minors (15/2 and 15/4: `toserver::client::cheat_2`
//! and `cheat_4`, behind `GetCheatsTurnedOn`); the rest are NWN's and are standalone all the same.
//! The handler is one long chain of `if (minor ==...)` blocks, not a switch, and the order of
//! its tests is the order of the code below:

use super::input::bad;
use super::{Ask, AskExt, Call, Decline, INVALID, MessageReader, NONE, Oid, Param, Res, Server, Vec3, vec3};

// --- the data the handler reads from the engine -----------------------------------------------------

/// CNetLayer::GetPlayerInfo's record: the administrator flag.
pub const PLAYER_INFO_ADMIN: u32 = 0x24;
/// CSWSPlayer : toggled by 0xf.
pub const PLAYER_TOGGLE: u32 = 0x20;
/// CSWSCreature : toggled by 4 on the client's party.
pub const CREATURE_TOGGLE: u32 = 0xfc;
/// CSWSCreatureStats (a WORD): the Force points, set to the maximum by 2.
pub const STATS_FORCE_POINTS: u32 = 0x130;
/// The module's byte 0x19 sets.
pub const MODULE_BYTE: u32 = 0x230;
pub const AREA_WIDTH: u32 = 8;
pub const AREA_HEIGHT: u32 = 0xc;
pub const AREA_ID: u32 = 0x124;
pub const GLOBAL_COMBAT_LOG: u32 = 0x00a7_e084;
pub const GLOBAL_COMBAT_DEBUG: u32 = 0x00a0_f59c;
pub const GLOBAL_16: u32 = 0x00a0_f5a0;
/// The effects' type words: heal, Force points
/// 0x13, 0x1e, 0x26.
pub const EFFECT_HEAL: u16 = 4;
pub const EFFECT_FORCE: u16 = 0x27;
pub const EFFECT_13: u16 = 0x13;
pub const EFFECT_1E: u16 = 0x1e;
pub const EFFECT_26: u16 = 0x26;
/// The effect word : `& 0xfff8 | subtype`, 0 or 1 with a duration
pub const SUBTYPE_INSTANT: u16 = 0;
pub const SUBTYPE_TIMED: u16 = 1;
/// The event type AddEventDeltaTime gets from the smite.
pub const EVENT_EFFECT: u32 = 5;
/// The AddAction type 5 (walk to a point) and 0xe (a message to the player: AddAction's string
/// parameter is the text).
pub const ACTION_JUMP: u32 = 5;
pub const ACTION_MESSAGE: u32 = 0xe;
/// : the second parameter of the message action, an INT 1 pointer's target.
pub const ACTION_GROUP: u32 = 0xffff;
pub const RANGE_JUMP: f32 = 20.0;
pub const RANGE_UNSTICK: f32 = 10.0;
/// 0x20's step tolerance while it looks.
pub const STEP_TOLERANCE: f32 = 0.1;
/// The path record's field 0x20 touches (CPathfindInformation +4).
pub const PATH_TOLERANCE: u32 = 4;
/// 0x20 walks only when the safe location is farther than this (the float 0.01 as a double
/// squared).
pub const UNSTICK_MIN: f64 = 0.009_999_999_776_482_582;
/// 10.0 as a double: an area tile's size in meters.
pub const TILE: f64 = 10.0;
/// The spell cast's `0xff`, `-1` and the argument layout (see `cast_args`).
pub const CAST_ARGS: usize = 18;

/// The texts the handler sends the player (`Format` with the string at the address).
pub mod text {
    pub const AREA_NOT_VALID: &str = "Area %s not valid.";
    pub const NOT_A_VALID_AREA: &str = "Area %s is not a valid area.";
    pub const X_OUTSIDE: &str = "X co-ordinate outside of area, should be in [%f, %f]";
    pub const Y_OUTSIDE: &str = "Y co-ordinate outside of area, should be in [%f, %f]";
}

// --- what the handler asks and does beyond the Server trait's usual ------------------------------

/// A question only this handler asks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CheatAsk {
    DebugMode,
    /// `CNetLayer::GetPlayerInfo(CSWSPlayer + 4)`'s : the sender is an administrator; NONE
    /// when the record is null (the game dereferences it).
    PlayerAdmin(u32),
    /// The client app, the server app (`+ 8`) and the client's party
    /// (`CClientExoApp::GetSWParty`) all exist.
    ClientPartyExists,
    /// The client party's `GetPlayerCharacter->GetServerCreature`: its id, NONE for none.
    ClientPartyLeader,
    /// `CSWSModule::GetArea`: a handle to the module's area, 0 for none.
    ModuleArea,
    /// `CSWSObject::GetArea` of an object: a handle, 0 for none.
    ObjectArea(Oid),
    /// A dword of the CSWSArea behind a handle: [`AREA_WIDTH`], [`AREA_HEIGHT`], [`AREA_ID`].
    AreaDword { area: u32, offset: u32 },
    /// The object's virtual with 1 (a SHORT, sign-extended): maximum hit points.
    MaxHitPoints(Oid),
    /// `CSWSCreatureStats::GetExpNeededForLevelUp(1)`.
    ExpNeededForLevelUp(Oid),
    /// `CSWSCreature::GetMaxForcePoints`.
    MaxForcePoints(Oid),
    /// The object's orientation, one coordinate (0..3), as bits.
    Orientation(Oid, u8),
    /// `CSWSArea::ComputeSafeLocation(&point, range, creature's path record, straight, &out)`
    /// : found; the point comes back through [`Server::point_out`].
    SafeLocation { area: u32, point: Vec3, range: u32, creature: Oid, straight: u32 },
    /// `CSWSArea::GetFirstObjectInArea(&id)`: the first id, NONE when the area is
    /// empty.
    AreaFirst(u32),
    /// `CSWSArea::GetNextObjectInArea(&id)` after `after`: the next id, NONE at the end.
    AreaNext { area: u32, after: Oid },
    /// `CServerExoApp::GetClientObjectByObjectId(id)`: the client object's player id
    /// (its +4), NONE for none.
    ClientObjectPlayer(Oid),
    /// `CSWSTrigger::InTrigger(&point)` on a trigger handle, the point a creature's
    /// position.
    InTrigger { trigger: u32, creature: Oid },
    /// `CSWSArea::ComputeNonVisibleLocation(&point, hint, 1, &out, range, path)` for the
    /// goon: 1 when it found one; the point comes back through [`Server::point_out`].
    NonVisibleLocation { area: u32, point: Vec3, hint: u32, range: u32, creature: u32 },
    /// `CSWSArea::ComputeHeight(&point, 1)`: the height, as bits (the point's x and y
    /// are the ones asked).
    Height { area: u32, point: Vec3 },
    /// A dword of the goon creature handle at an offset (the dword `ComputeNonVisibleLocation`
    /// is given).
    HandleDword { handle: u32, offset: u32 },
}

/// A step of building a `CGameEffect` (`operator new(0x8c)`, the constructor with 1, then these in the
/// order the handler does them).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EffectStep {
    /// The word becomes `(old & 0xfff8) | subtype`.
    Subtype(u16),
    /// The duration float (the timed subtype's).
    Duration(u32),
    /// `SetCreator(id)`.
    Creator(Oid),
    /// `SetNumIntegers(n)`.
    NumIntegers(u32),
    /// `SetInteger(index, value)`.
    Integer(u32, u32),
    /// `SetObjectID(index, id)`.
    ObjectId(u32, Oid),
}

/// A `CGameEffect` as the handler builds it: the type word at +8, then the steps.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Effect {
    pub kind: u16,
    pub steps: Vec<EffectStep>,
}

impl Effect {
    fn new(kind: u16, steps: Vec<EffectStep>) -> Self {
        Effect { kind, steps }
    }
}

/// A call only this handler makes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CheatCall {
    SetDebugMode { on: u32 },
    SendDebugMode { on: u32 },
    /// `CSWSObject::ApplyEffect(effect, 0, 0)` on the object the handler holds (the
    /// player's object, or a `GetGameObject` pointer cast with `AsSWSObject`).
    ApplyEffect { to: Oid, effect: Effect },
    /// `CSWSArea::ApplyEffect(effect, &at, &facing)`.
    AreaApplyEffect { area: u32, effect: Effect, at: Vec3, facing: Vec3 },
    /// `CServerAIMaster::AddEventDeltaTime(0, delay, caller, object, kind, effect)` on
    /// `GetServerAIMaster`, the event data an effect.
    AddEffectEvent { delay: u32, caller: Oid, object: Oid, kind: u32, effect: Effect },
    /// The CRT's `rand`.
    Rand,
    /// `CSWSCreatureStats::SetExperience(xp)`.
    SetExperience { creature: Oid, experience: u32 },
    /// A WORD of the creature's stats written.
    WriteStatsWord { creature: Oid, offset: u32, value: u32 },
    /// A BYTE of the module written.
    WriteModuleByte { offset: u32, value: u32 },
    /// A dword global written.
    WriteGlobal { address: u32, value: u32 },
    /// The object's virtual with a parameter (0x2715 after the nasty, 0x2721 after the
    /// smite).
    Virtual7c { object: Oid, argument: u32 },
    Nasty { player: u32, object: Oid },
    /// `allocator(0x358)`, `CSWSTrigger::CSWSTrigger(OBJECT_INVALID)`: a handle.
    TriggerNew,
    TriggerSquare { trigger: u32, area: u32, at: Vec3, size: u32 },
    /// The trigger's deleting destructor.
    TriggerDelete { trigger: u32 },
    /// The goon: `allocator(0x1220)`, `CSWSCreature::CSWSCreature(OBJECT_INVALID, 0)`.
    CreatureNew,
    /// + 0x10 (a WORD) = the byte read, and (BYTEs) = 0 (the goon's three
    /// fields).
    GoonFields { creature: u32, word: u32 },
    /// The goon's first name and last name: `CExoLocString` of one string
    /// (`AddString(0, text, 0)`) assigned.
    GoonName { creature: u32, offset: u32, text: Vec<u8> },
    /// `allocator(0x368)`, `CSWSEncounter::CSWSEncounter(OBJECT_INVALID)`, then
    /// `AddToArea(area, its own x, y, z, 1)`: a handle.
    EncounterNew { area: u32 },
    /// The player creature queues the message action: `AddAction(0xe, 0xffff, text, INT 1)`.
    /// (The generic `Call::AddAction` carries it.)
    /// `creature + 0x270 + 8 * slot` = a string (the goon's script slots 0, 3, 4 and 10).
    GoonScript { creature: u32, slot: u32, text: Vec<u8> },
    GoonPlace { creature: u32, area: u32, at: Vec3 },
    GoonItem { resref: [u8; 16], area: u32, at: Vec3 },
}

// --- the handler -----------------------------------------------------------------------------------

/// The text up to its first NUL (what `CStr` hands `strlen` and `Format`).
fn c_str(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len())]
}

/// `Format(text, template % %s)`.
fn format_s(template: &str, text: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let (head, tail) = template.split_once("%s").unwrap_or((template, ""));
    out.extend_from_slice(head.as_bytes());
    out.extend_from_slice(c_str(text));
    out.extend_from_slice(tail.as_bytes());
    out
}

/// `Format(text, template, 0.0, high)`: two `%f` doubles (printf's six decimals).
fn format_range(template: &str, high: f64) -> Vec<u8> {
    let (head, rest) = template.split_once("%f").unwrap_or((template, ""));
    let (mid, tail) = rest.split_once("%f").unwrap_or((rest, ""));
    format!("{head}{:.6}{mid}{high:.6}{tail}", 0.0f64).into_bytes()
}

fn ask(s: &mut impl Server, q: CheatAsk) -> Res<u32> {
    s.ask(Ask::Cheat(q))
}

fn call(s: &mut impl Server, c: CheatCall) -> Res<u32> {
    s.act(Call::Cheat(c))
}

fn creature_of(s: &mut impl Server, object: Oid) -> Res<Option<Oid>> {
    Ok(s.yes(Ask::IsCreature(object))?.then_some(object))
}

fn float_ask(s: &mut impl Server, q: Ask) -> Res<f32> {
    Ok(f32::from_bits(s.ask(q)?))
}

fn position(s: &mut impl Server, o: Oid) -> Res<[f32; 3]> {
    Ok([float_ask(s, Ask::Position(o, 0))?, float_ask(s, Ask::Position(o, 1))?, float_ask(s, Ask::Position(o, 2))?])
}

fn orientation(s: &mut impl Server, o: Oid) -> Res<[f32; 3]> {
    let mut v = [0.0; 3];
    for (i, c) in v.iter_mut().enumerate() {
        *c = f32::from_bits(ask(s, CheatAsk::Orientation(o, i as u8))?);
    }
    Ok(v)
}

/// The player's object, the way the handler takes it: `CSWSPlayer::GetGameObject`, None when the
/// player has none.
fn player_object(s: &mut impl Server, player: u32) -> Res<Option<Oid>> {
    Ok(Some(s.ask(Ask::PlayerObject(player))?).filter(|&o| o != NONE))
}

/// `AsSWSCreature` of the player's object where the code uses the result without a test: the
/// game dereferences null when the object is no creature.
fn creature_unchecked(s: &mut impl Server, object: Oid) -> Res<Oid> {
    creature_of(s, object)?.ok_or(Decline::Refused("a cheat that uses the player's object as a creature when it is none (the game dereferences null)"))
}

/// A creature's stats the game writes through without a test.
fn stats_unchecked(s: &mut impl Server, creature: Oid) -> Res<()> {
    if s.yes(Ask::HasStats(creature))? {
        Ok(())
    } else {
        Err(Decline::Refused("a cheat that writes the stats of a creature without any (the game dereferences null)"))
    }
}

/// The handler: its return value. `player` is the sender's network id.
pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    if minor == 0x15 {
        let on = m.boolean();
        if bad(m) {
            return Ok(0);
        }
        let admin = ask(s, CheatAsk::PlayerAdmin(player))?;
        if admin == NONE {
            return Err(Decline::Refused("a debug mode switch from a player without a network record (the game dereferences null)"));
        }
        if admin == 0 {
            return Ok(1);
        }
        call(s, CheatCall::SetDebugMode { on })?;
        call(s, CheatCall::SendDebugMode { on })?;
    }
    if minor == 4 {
        return invulnerable(s);
    } else if minor == 2 {
        return heal(s, player);
    }
    if ask(s, CheatAsk::DebugMode)? == 0 {
        m.skip_rest();
        return Ok(1);
    }
    gated(s, player, minor, m)
}

/// 4: the invulnerable dword of every member of the client's party set to the opposite of the
/// leader's.
fn invulnerable(s: &mut impl Server) -> Res<u32> {
    if ask(s, CheatAsk::ClientPartyExists)? == 0 {
        return Ok(0);
    }
    let count = s.ask(Ask::ClientPartyCount)? as i32;
    let Some(leader) = s.object(Ask::Cheat(CheatAsk::ClientPartyLeader))? else { return Ok(0) };
    let value = (s.ask(Ask::CreatureDword(leader, CREATURE_TOGGLE))? == 0) as u32;
    for i in 0..count {
        if let Some(member) = s.object(Ask::ClientPartyMember(i as u32))? {
            s.act(Call::WriteCreature { creature: member, offset: CREATURE_TOGGLE, width: 4, value })?;
        }
    }
    Ok(1)
}

/// 2: heal and Force points.
fn heal(s: &mut impl Server, player: u32) -> Res<u32> {
    let Some(object) = player_object(s, player)? else { return Ok(0) };
    call(s, CheatCall::ApplyEffect { to: object, effect: Effect::new(EFFECT_HEAL, vec![EffectStep::Subtype(SUBTYPE_INSTANT)]) })?;
    let hit_points = ask(s, CheatAsk::MaxHitPoints(object))? as i16 as i32 as u32;
    let effect = Effect::new(EFFECT_FORCE, vec![EffectStep::Integer(0, hit_points), EffectStep::Subtype(SUBTYPE_INSTANT)]);
    call(s, CheatCall::ApplyEffect { to: object, effect })?;
    if let Some(creature) = creature_of(s, object)? {
        stats_unchecked(s, creature)?;
        let force = ask(s, CheatAsk::MaxForcePoints(creature))? as i16 as i32 as u32;
        call(s, CheatCall::WriteStatsWord { creature, offset: STATS_FORCE_POINTS, value: force })?;
    }
    Ok(1)
}

/// The minors behind the gate, in the code's order.
fn gated(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if minor == 0x12
        && let Some(object) = player_object(s, player)?
    {
        let creature = creature_unchecked(s, object)?;
        stats_unchecked(s, creature)?;
        if (s.ask(Ask::CreatureLevel(creature))? as u8) < 0x32 {
            let experience = ask(s, CheatAsk::ExpNeededForLevelUp(creature))?;
            call(s, CheatCall::SetExperience { creature, experience })?;
        }
    }
    match minor {
        1 => return jump(s, player, m),
        0x19 => {
            let byte = m.byte();
            if m.overflowed() {
                return Ok(0);
            }
            if s.yes(Ask::ModuleExists)? {
                call(s, CheatCall::WriteModuleByte { offset: MODULE_BYTE, value: byte as u32 })?;
            }
        }
        0x20 => return unstick(s, player),
        7 => return kill(s, m),
        9 => {
            let flag = m.boolean();
            if m.overflowed() {
                return Ok(0);
            }
            call(s, CheatCall::WriteGlobal { address: GLOBAL_COMBAT_LOG, value: flag })?;
            call(s, CheatCall::WriteGlobal { address: GLOBAL_COMBAT_DEBUG, value: flag })?;
            return Ok(1);
        }
        0x16 => {
            let flag = m.boolean();
            if m.overflowed() {
                return Ok(0);
            }
            call(s, CheatCall::WriteGlobal { address: GLOBAL_16, value: flag })?;
            return Ok(1);
        }
        3 => return cast(s, player, m),
        0xf => {
            let value = (s.ask(Ask::PlayerDword(player, PLAYER_TOGGLE))? == 0) as u32;
            s.act(Call::WritePlayerDword { player, offset: PLAYER_TOGGLE, value })?;
            return Ok(1);
        }
        8 => return script(s, player, m),
        0xa => {
            if let Some(done) = damage(s, m)? {
                return Ok(done);
            }
        }
        0xe => {
            if let Some(done) = goon(s, player, m)? {
                return Ok(done);
            }
        }
        0xb => nasty(s, player, m)?,
        0xd => smite(s, player, m)?,
        _ => {}
    }
    Ok(0)
}

/// An `AddAction` on the player's creature.
fn add_action(s: &mut impl Server, object: Oid, kind: u32, params: Vec<Param>) -> Res<()> {
    s.act(Call::AddAction { object, kind, group: ACTION_GROUP, params })?;
    Ok(())
}

/// A server message to the player (`SendServerToPlayerChatMessage(5, INVALID, text, id, "")`).
fn tell(s: &mut impl Server, player: u32, text: Vec<u8>) -> Res<()> {
    s.act(Call::ServerChat { player, text })?;
    Ok(())
}

/// 1: jump to a point.
fn jump(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<u32> {
    if !s.yes(Ask::ModuleExists)? {
        return Err(Decline::Refused("a jump with no module (the game dereferences null)"));
    }
    let Some(object) = player_object(s, player)? else { return Ok(0) };
    let Some(creature) = creature_of(s, object)? else { return Ok(0) };
    let name = m.exo_string();
    let x = m.float();
    let y = m.float();
    let z = m.float();
    if m.overflowed() {
        return Ok(0);
    }
    let mut area = ask(s, CheatAsk::ModuleArea)?;
    if area == 0 {
        area = ask(s, CheatAsk::ObjectArea(creature))?;
        if area == 0 {
            tell(s, player, format_s(text::AREA_NOT_VALID, &name))?;
            return Ok(0);
        }
        if !c_str(&name).is_empty() {
            tell(s, player, format_s(text::NOT_A_VALID_AREA, &name))?;
            return Ok(0);
        }
    }
    // `fcomp`: below 0.0, or past the area's tiles times 10.0 (an unordered x passes both).
    let width = f64::from(ask(s, CheatAsk::AreaDword { area, offset: AREA_WIDTH })? as i32) * TILE;
    if f64::from(x) < 0.0 || width < f64::from(x) {
        tell(s, player, format_range(text::X_OUTSIDE, width))?;
        return Ok(0);
    }
    let height = f64::from(ask(s, CheatAsk::AreaDword { area, offset: AREA_HEIGHT })? as i32) * TILE;
    if f64::from(y) < 0.0 || height < f64::from(y) {
        tell(s, player, format_range(text::Y_OUTSIDE, height))?;
        return Ok(0);
    }
    let id = ask(s, CheatAsk::AreaDword { area, offset: AREA_ID })?;
    let point = vec3([x, y, z]);
    let found = ask(s, CheatAsk::SafeLocation { area, point, range: RANGE_JUMP.to_bits(), creature, straight: 1 })? != 0;
    let at = if found { s.point_out()? } else { point };
    add_action(s, creature, ACTION_JUMP, vec![Param::Float(at[0]), Param::Float(at[1]), Param::Float(at[2]), Param::Object(id), Param::Int(0)])?;
    Ok(1)
}

/// 0x20: a safe location within 10 of the creature, and a walk there when it is farther than 0.1.
fn unstick(s: &mut impl Server, player: u32) -> Res<u32> {
    let Some(object) = player_object(s, player)? else { return Ok(0) };
    let Some(creature) = creature_of(s, object)? else { return Ok(0) };
    let area = ask(s, CheatAsk::ObjectArea(creature))?;
    if area == 0 {
        return Ok(0);
    }
    let id = ask(s, CheatAsk::AreaDword { area, offset: AREA_ID })?;
    let old = s.ask(Ask::Path(creature, PATH_TOLERANCE))?;
    s.act(Call::WritePath { creature, offset: PATH_TOLERANCE, value: STEP_TOLERANCE.to_bits() })?;
    s.act(Call::ComputeStepTolerance { creature })?;
    let here = position(s, creature)?;
    let found = ask(s, CheatAsk::SafeLocation { area, point: vec3(here), range: RANGE_UNSTICK.to_bits(), creature, straight: 1 })? != 0;
    if found {
        let at = s.point_out()?.map(f32::from_bits);
        let d = super::sub(at, here);
        let [x, y, z] = d.map(f64::from);
        let squared = (z * z + (y * y + x * x)) as f32;
        if f64::from(squared) > UNSTICK_MIN {
            s.act(Call::ClearAllActions { object: creature, flag: 1 })?;
            add_action(s, creature, ACTION_JUMP, vec![Param::float(at[0]), Param::float(at[1]), Param::float(at[2]), Param::Object(id), Param::Int(1)])?;
        }
    }
    s.act(Call::WritePath { creature, offset: PATH_TOLERANCE, value: old })?;
    s.act(Call::ComputeStepTolerance { creature })?;
    Ok(0)
}

/// 7: an effect of type 0x13 on the second object, made by the first.
fn kill(s: &mut impl Server, m: &mut MessageReader) -> Res<u32> {
    let creator = m.object();
    let target = m.object();
    if m.overflowed() {
        return Ok(0);
    }
    if s.yes(Ask::Exists(target))? && s.yes(Ask::IsObject(target))? {
        let effect = Effect::new(EFFECT_13, vec![EffectStep::Subtype(SUBTYPE_INSTANT), EffectStep::Creator(creator), EffectStep::Integer(0, 1), EffectStep::Integer(1, 1)]);
        call(s, CheatCall::ApplyEffect { to: target, effect })?;
        return Ok(1);
    }
    Ok(0)
}

/// The arguments of `CSWSCreature::AddCastSpellActions` the cheat passes.
fn cast_args(spell: u32, target: Oid, at: Vec3, has_location: u32) -> [u32; CAST_ARGS] {
    [spell, 0xff, 0, 0, 0, at[0], at[1], at[2], target, 0, has_location, 0, 0, 0, 0, u32::MAX, 0xff, 0]
}

/// 3: cast a spell.
fn cast(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<u32> {
    let Some(object) = player_object(s, player)? else { return Ok(0) };
    let Some(creature) = creature_of(s, object)? else { return Ok(0) };
    let spell = m.dword();
    let flags = m.byte();
    let mut target = INVALID;
    let mut at = [0; 3];
    if m.overflowed() {
        return Ok(0);
    }
    let mut has_location = 0;
    if flags & 1 != 0 {
        target = m.object();
        if m.overflowed() {
            return Ok(0);
        }
    }
    if flags & 2 != 0 {
        let v = [m.float(), m.float(), m.float()];
        if m.overflowed() {
            return Ok(0);
        }
        at = vec3(v);
        has_location = 1;
    }
    s.act(Call::ActionManager { creature, n: 1 })?;
    s.act(Call::AddCastSpellActions { creature, args: cast_args(spell, target, at, has_location) })?;
    Ok(1)
}

/// 8: run a script on the player's creature.
fn script(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<u32> {
    let Some(object) = player_object(s, player)? else { return Ok(0) };
    let Some(creature) = creature_of(s, object)? else { return Ok(0) };
    let name = m.exo_string();
    if bad(m) {
        return Ok(0);
    }
    s.act(Call::RunScript { script: name, object: creature, flag: 1 })?;
    Ok(1)
}

/// 0xa: an effect of type 0x1e on an object, with a duration when the float is not 0.
fn damage(s: &mut impl Server, m: &mut MessageReader) -> Res<Option<u32>> {
    let target = m.object();
    let word = m.word();
    let duration = m.float();
    let creator = m.object();
    let byte = m.byte();
    if m.overflowed() {
        return Ok(Some(0));
    }
    if !s.yes(Ask::Exists(target))? {
        return Ok(None);
    }
    let mut steps = vec![EffectStep::ObjectId(0, creator), EffectStep::Integer(0, word as u32), EffectStep::Integer(1, byte as u32)];
    // `fcomp`; `test ah, 0x44; jp`: equal to 0.0 takes the instant subtype, anything else
    // (a NaN too) the timed one with the float as its duration.
    if duration == 0.0 {
        steps.push(EffectStep::Subtype(SUBTYPE_INSTANT));
    } else {
        steps.push(EffectStep::Subtype(SUBTYPE_TIMED));
        steps.push(EffectStep::Duration(duration.to_bits()));
    }
    call(s, CheatCall::ApplyEffect { to: target, effect: Effect::new(EFFECT_1E, steps) })?;
    Ok(Some(1))
}

// --- the debug stunts ------------------------------------------------------------------------------

mod stunts;
pub use stunts::{goon, nasty, smite};

#[cfg(test)]
mod tests;
