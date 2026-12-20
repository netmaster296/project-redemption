use super::{
    ACTION_GROUP, ACTION_MESSAGE, CheatAsk, CheatCall, EFFECT_1E, EFFECT_26, EVENT_EFFECT, Effect, EffectStep, SUBTYPE_INSTANT, ask, call, creature_unchecked,
    orientation, player_object, position,
};
use crate::toserver::input::bad;
use crate::toserver::{Ask, Call, MessageReader, NONE, Oid, Param, Res, Server, vec3};

/// The goon's two names and its four script slots (0, 3, 4 and 10 of the
/// table, 8 bytes apiece).
pub const GOON_FIRST_NAME: &[u8] = b"Hostile";
pub const GOON_LAST_NAME: &[u8] = b"Nudist";
pub const GOON_SCRIPTS: [(u32, &[u8]); 4] = [(0, b"b_heart"), (3, b"b_attacked"), (4, b"b_damage"), (10, b"b_death")];
/// The name offsets in the creature's stats.
pub const STATS_FIRST_NAME: u32 = 0x34;
pub const STATS_LAST_NAME: u32 = 0x3c;
/// The texts the goon sends the player (`%d` of the coordinates truncated).
pub const GOON_HIDING: &str = "Debug target position: (%d, %d, %d).";
pub const GOON_NO_PLACE: &str = "No spawn position available.";
pub const GOON_NO_HIDING: &str = "Debug target position: (%d, %d, %d)";
/// ComputeNonVisibleLocation's range and the standalone flow of the player's y (15.0, a
/// double).
pub const GOON_RANGE: f32 = 30.0;
pub const GOON_LIFT: f64 = 15.0;
/// The goon's item kind in CExoResMan::Exists (UTI).
pub const KIND_UTI: u32 = 0x7e9;
/// The offset of the dword ComputeNonVisibleLocation gets from the goon.
pub const GOON_HINT: u32 = 0x26c;
/// The nasty's trigger size and the vector scale and the smite's (
/// 4.0).
pub const NASTY_SIZE: f32 = 2.5;
pub const SMITE_SCALE: f32 = 4.0;
/// `Virtual7c`'s arguments at the ends of the nasty and the smite.
pub const NASTY_VIRTUAL: u32 = 0x2715;
pub const SMITE_VIRTUAL: u32 = 0x2721;

fn ftol(v: f32) -> i32 {
    // (_ftol2): truncation, the x87 indefinite for what does not fit.
    if v.is_nan() || v >= 2_147_483_648.0 || v < -2_147_483_648.0 { i32::MIN } else { v as i32 }
}

fn format_d(template: &str, v: [f32; 3]) -> Vec<u8> {
    let mut out = String::new();
    let mut rest = template;
    for c in v {
        let (head, tail) = rest.split_once("%d").expect("three %d");
        out.push_str(head);
        out.push_str(&ftol(c).to_string());
        rest = tail;
    }
    out.push_str(rest);
    out.into_bytes()
}

/// vector_magnitude: the squares' sum `z + (y + x)` stored as a float, its square root as a
/// float.
fn magnitude(v: [f32; 3]) -> f32 {
    let [x, y, z] = v.map(f64::from);
    let squares = (z * z + (y * y + x * x)) as f32;
    f64::from(squares).sqrt() as f32
}

/// `fistp` with the control word set to chop: the 64-bit result's low dword (the indefinite value
/// for what does not fit or is a NaN).
fn chop(v: f64) -> i32 {
    let r = if v.is_nan() || v.abs() >= 9.223_372_036_854_776e18 { i64::MIN } else { v as i64 };
    r as i32
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| (f64::from(a[i]) + f64::from(b[i])) as f32)
}

fn message(s: &mut impl Server, creature: Oid, text: Vec<u8>) -> Res<()> {
    s.act(Call::AddAction { object: creature, kind: ACTION_MESSAGE, group: ACTION_GROUP, params: vec![Param::Str(text), Param::Int(1)] })?;
    Ok(())
}

/// 0xe: the hide-and-seek goon. Reads an object (unused), a BYTE and a resref (the item to drop
/// where it hides); gives 0 on an overflow or bytes left over, builds a creature, an encounter and
/// asks the module's area for a place the player cannot see.
pub fn goon(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<Option<u32>> {
    let _creator = m.object();
    let byte = m.byte();
    let resref = m.resref(16);
    if bad(m) {
        return Ok(Some(0));
    }
    let creature = call(s, CheatCall::CreatureNew)?;
    call(s, CheatCall::GoonFields { creature, word: byte as u32 })?;
    call(s, CheatCall::GoonName { creature, offset: STATS_FIRST_NAME, text: GOON_FIRST_NAME.to_vec() })?;
    call(s, CheatCall::GoonName { creature, offset: STATS_LAST_NAME, text: GOON_LAST_NAME.to_vec() })?;
    let area = ask(s, CheatAsk::ModuleArea)?;
    if area == 0 {
        return Ok(None);
    }
    call(s, CheatCall::EncounterNew { area })?;
    let Some(object) = player_object(s, player)? else {
        return Err(crate::toserver::Decline::Refused("a goon with no player object (the game dereferences null)"));
    };
    let here = position(s, object)?;
    let want = vec3([here[0], (f64::from(here[1]) + GOON_LIFT) as f32, here[2]]);
    let hint = ask(s, CheatAsk::HandleDword { handle: creature, offset: GOON_HINT })?;
    let found = ask(s, CheatAsk::NonVisibleLocation { area, point: want, hint, range: GOON_RANGE.to_bits(), creature })? == 1;
    let out = s.point_out()?.map(f32::from_bits);
    let pc = creature_unchecked(s, object)?;
    let z;
    if found {
        z = f32::from_bits(ask(s, CheatAsk::Height { area, point: vec3(out) })?);
        message(s, pc, format_d(GOON_HIDING, [out[0], out[1], z]))?;
    } else {
        if out == [-1.0, -1.0, -1.0] {
            message(s, pc, GOON_NO_PLACE.as_bytes().to_vec())?;
            return Ok(Some(0));
        }
        z = f32::from_bits(ask(s, CheatAsk::Height { area, point: vec3(out) })?);
        message(s, pc, format_d(GOON_NO_HIDING, [out[0], out[1], z]))?;
    }
    for (slot, text) in GOON_SCRIPTS {
        call(s, CheatCall::GoonScript { creature, slot, text: text.to_vec() })?;
    }
    let at = vec3([out[0], out[1], z]);
    call(s, CheatCall::GoonPlace { creature, area, at })?;
    if s.ask(Ask::ResourceExists { resref, kind: KIND_UTI })? != 0 {
        call(s, CheatCall::GoonItem { resref, area, at })?;
    }
    Ok(Some(1))
}

/// 0xb: the nasty. Reads a BOOL (unused); makes a square trigger 2.5 in front of the player and
/// every other creature in it gets an effect (type 0x26, the object 0xa) and the player's
/// client is told (`SendServerToPlayerCheatNasty`). Gives 0.
pub fn nasty(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<()> {
    let _flag = m.boolean();
    if bad(m) {
        return Ok(());
    }
    let object = player_object(s, player)?.ok_or(crate::toserver::Decline::Refused("a nasty with no player object (the game dereferences null)"))?;
    let creature = creature_unchecked(s, object)?;
    let area = ask(s, CheatAsk::ObjectArea(creature))?;
    let trigger = call(s, CheatCall::TriggerNew)?;
    let o = orientation(s, creature)?;
    let scaled = o.map(|c| (f64::from(NASTY_SIZE) * f64::from(-c)) as f32);
    let at = vec3(add(scaled, position(s, creature)?));
    let area_again = ask(s, CheatAsk::ObjectArea(creature))?;
    call(s, CheatCall::TriggerSquare { trigger, area: area_again, at, size: NASTY_SIZE.to_bits() })?;
    let client = ask(s, CheatAsk::ClientObjectPlayer(creature))?;
    if client != NONE {
        call(s, CheatCall::Nasty { player: client, object: creature })?;
    }
    let mut next = Some(ask(s, CheatAsk::AreaFirst(area))?).filter(|&id| id != NONE);
    while let Some(id) = next {
        if s.ask(Ask::Exists(id))? != 0 && s.ask(Ask::IsCreature(id))? != 0 && id != creature && ask(s, CheatAsk::InTrigger { trigger, creature: id })? != 0 {
            let effect = Effect {
                kind: EFFECT_26,
                steps: vec![
                    EffectStep::Subtype(SUBTYPE_INSTANT),
                    EffectStep::NumIntegers(0x15),
                    EffectStep::Integer(0, 0xa),
                    EffectStep::Integer(0x10, 0x3e8),
                    EffectStep::ObjectId(0, creature),
                ],
            };
            call(s, CheatCall::ApplyEffect { to: id, effect })?;
            let client = ask(s, CheatAsk::ClientObjectPlayer(id))?;
            if client != NONE {
                call(s, CheatCall::Nasty { player: client, object: creature })?;
            }
        }
        next = Some(ask(s, CheatAsk::AreaNext { area, after: id })?).filter(|&id| id != NONE);
    }
    call(s, CheatCall::Virtual7c { object: creature, argument: NASTY_VIRTUAL })?;
    call(s, CheatCall::TriggerDelete { trigger })?;
    Ok(())
}

fn event(creator: Oid, kind: u16, extra: Vec<EffectStep>) -> Effect {
    let mut steps = vec![EffectStep::Subtype(SUBTYPE_INSTANT), EffectStep::Creator(creator)];
    steps.extend(extra);
    Effect { kind, steps }
}

/// 0xd: the smite. Reads a BOOL (unused); an effect (type 0x1e, integer 0x20) four player-lengths
/// in front of the player, then for every other creature in the area `rand % 3` volleys of four
/// effects (three of type 0x1e, one of 0x26) delayed 3000 + `rand % 0x8fc` ms and by the
/// distance's flight time more. Gives 0.
pub fn smite(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<()> {
    let _flag = m.boolean();
    if bad(m) {
        return Ok(());
    }
    let object = player_object(s, player)?.ok_or(crate::toserver::Decline::Refused("a smite with no player object (the game dereferences null)"))?;
    let me = creature_unchecked(s, object)?;
    let area = ask(s, CheatAsk::ObjectArea(me))?;
    let Some(first) = Some(ask(s, CheatAsk::AreaFirst(area))?).filter(|&id| id != NONE) else { return Ok(()) };
    let facing = orientation(s, me)?;
    let scaled = facing.map(|c| (f64::from(SMITE_SCALE) * f64::from(c)) as f32);
    let here = position(s, me)?;
    let at = vec3(add(scaled, here));
    call(s, CheatCall::AreaApplyEffect { area, effect: event(me, EFFECT_1E, vec![EffectStep::Integer(0, 0x20)]), at, facing: vec3(facing) })?;
    call(s, CheatCall::Virtual7c { object: me, argument: SMITE_VIRTUAL })?;
    let mut next = Some(first);
    while let Some(id) = next {
        if s.ask(Ask::CreatureById(id))? != 0 && id != me {
            let mut k = 0i32;
            loop {
                let draw = call(s, CheatCall::Rand)? as i32;
                if k >= draw % 3 {
                    break;
                }
                let delay = (call(s, CheatCall::Rand)? as i32 % 0x8fc + 3000) as u32;
                let first = event(me, EFFECT_1E, vec![]);
                call(s, CheatCall::AddEffectEvent { delay, caller: me, object: id, kind: EVENT_EFFECT, effect: first })?;
                let mine = position(s, me)?;
                let theirs = position(s, id)?;
                let d = [0, 1, 2].map(|i| (f64::from(theirs[i]) - f64::from(mine[i])) as f32);
                let length = magnitude(d);
                let root = f64::from(length).ln() as f32;
                let ms = chop(f64::from(length) / (f64::from(root) * 3.0 + 2.0) * 1000.0);
                let delay = delay.wrapping_add(ms as u32);
                let second = event(me, EFFECT_1E, vec![]);
                call(s, CheatCall::AddEffectEvent { delay, caller: me, object: id, kind: EVENT_EFFECT, effect: second })?;
                let third = event(me, EFFECT_1E, vec![EffectStep::Integer(0, 0x3d)]);
                call(s, CheatCall::AddEffectEvent { delay, caller: me, object: id, kind: EVENT_EFFECT, effect: third })?;
                let mut steps = vec![EffectStep::NumIntegers(0x15), EffectStep::Integer(0, 0x32)];
                steps.extend((1..=12).map(|i| EffectStep::Integer(i, u32::MAX)));
                steps.push(EffectStep::Integer(0x10, 0x3e8));
                let fourth = event(me, EFFECT_26, steps);
                call(s, CheatCall::AddEffectEvent { delay, caller: me, object: id, kind: EVENT_EFFECT, effect: fourth })?;
                k += 1;
            }
        }
        next = Some(ask(s, CheatAsk::AreaNext { area, after: id })?).filter(|&id| id != NONE);
    }
    Ok(())
}
