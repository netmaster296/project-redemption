//! - `HandlePlayerToServerInputWalkToWaypoint`, 6/1: walk to a point (or an object's
//! point); a creature in a fight (AI state 2) close to the point steps instead
//! (`DoCombatStep` 2-5, by where the point lies against its foe).
//! - `HandlePlayerToServerInputDriveControl`, 6/0x1d: the drive action.
//! - `HandlePlayerToServerInputCancelGuiTimingEvent`, 6/0x22: ClearAllActions(1).
//!
//! None of 6/1, 6/0x1d is sent by the KOTOR II client.

use super::input::bad;
use super::{Ask, AskExt, Call, MessageReader, Oid, Res, Server, dot, normalize, sub, vec3};

/// The combat step's facing test.
pub const STEP_COSINE: f32 = 0.707;
/// 6/1: a point within 0.1 of the path's end (squared, the float 0.01 as a double) only
/// updates the walk mode; a creature fighting within 1.5 of the point (2.25) steps.
pub const SAME_POINT: f64 = 0.009_999_999_776_482_582;
pub const STEP_RANGE: f64 = 2.25;
/// The drive action's type (the first action's dword +0).
pub const DRIVE_ACTION: u32 = 0x33;

/// CPathfindInformation fields WalkToWaypoint reads.
pub mod path {
    pub const SECOND: u32 = 0x84;
    pub const FIRST_POINT: u32 = 0x5c;
    pub const FIRST_OBJECT: u32 = 0x70;
    pub const SECOND_POINT: u32 = 0x74;
    pub const SECOND_OBJECT: u32 = 0x80;
    /// The walk mode byte the message carries.
    pub const MODE: u32 = 0x28;
    pub const FLAG_194: u32 = 0x194;
}

fn position(s: &mut impl Server, o: Oid) -> Res<[f32; 3]> {
    Ok([s.float(Ask::Position(o, 0))?, s.float(Ask::Position(o, 1))?, s.float(Ask::Position(o, 2))?])
}

fn path_float(s: &mut impl Server, c: Oid, offset: u32) -> Res<f32> {
    s.float(Ask::Path(c, offset))
}

/// 6/1.
pub fn walk_to_waypoint(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<u32> {
    let target = m.object();
    let point = [m.float(), m.float(), m.float()];
    let mode = m.byte() as u32;
    let first_flag = m.boolean();
    let second_flag = m.boolean();
    let flag_194 = m.byte();
    let other = m.object();
    if bad(m) {
        return Ok(0);
    }
    let Some(object) = s.object(Ask::PlayerObject(player))? else { return Ok(0) };
    if s.object(Ask::Area(object))?.is_none() {
        return Ok(0);
    }
    if s.yes(Ask::IsCreature(object))? {
        let c = object;
        if s.ask(Ask::Creature10f0(c))? != 0 {
            return Ok(0);
        }
        let (at, end_object) = if s.ask(Ask::Path(c, path::SECOND))? == 0 {
            (path::FIRST_POINT, path::FIRST_OBJECT)
        } else {
            (path::SECOND_POINT, path::SECOND_OBJECT)
        };
        let end = [path_float(s, c, at)?, path_float(s, c, at + 4)?, path_float(s, c, at + 8)?];
        let end_object = s.ask(Ask::Path(c, end_object))?;
        let d = sub(point, end);
        if end_object == target && (dot(d, d) as f64) < SAME_POINT {
            s.act(Call::WritePath { creature: c, offset: path::MODE, value: mode })?;
            return Ok(1);
        }
        s.act(Call::PathResetAtEnd { creature: c })?;
        if flag_194 == 1 {
            s.act(Call::WritePath { creature: c, offset: path::FLAG_194, value: 1 })?;
        }
    }
    if s.yes(Ask::IsCreature(object))? {
        let c = object;
        let here = position(s, c)?;
        let d = sub(here, point);
        if (dot(d, d) as f64) < STEP_RANGE && s.ask(Ask::AiState(c))? == 2 {
            let foe = s.ask(Ask::AiStateObject(c))?;
            if !s.yes(Ask::Exists(foe))? || !s.yes(Ask::IsObject(foe))? {
                return Ok(1);
            }
            s.act(Call::Round58fc60 { creature: c, a: 1, object: c })?;
            s.act(Call::RoundPauseTimer { creature: c, ms: 500, flag: 0 })?;
            let foe_at = position(s, foe)?;
            let here = position(s, c)?;
            let to_foe = normalize(sub(foe_at, here));
            let mut to_point = normalize(sub(point, here));
            to_point[2] = to_foe[2];
            let cosine = dot(to_foe, to_point);
            let kind = if cosine >= STEP_COSINE {
                2
            } else if cosine <= -STEP_COSINE {
                3
            } else {
                let [a0, a1, _] = to_foe.map(f64::from);
                let [b0, b1, _] = to_point.map(f64::from);
                let z = (b1 * a0 - b0 * a1) as f32;
                // `fcomp 0.0; test ah, 1`: below zero, or unordered.
                if z < 0.0 || z.is_nan() { 5 } else { 4 }
            };
            s.act(Call::DoCombatStep { creature: c, kind, ms: 500, target: foe })?;
            return Ok(1);
        }
    }
    if s.yes(Ask::IsCreature(object))? && s.ask(Ask::Commandable(object))? == 1 {
        let c = object;
        s.act(Call::ComputeAiState { creature: c })?;
        let group = if s.ask(Ask::AiState(c))? == 1 { 0xfffe } else { 0xffff };
        s.act(Call::SetCombatMode { creature: c, mode: 0, flag: 1 })?;
        s.act(Call::RoundReset { creature: c })?;
        s.act(Call::ActionManager { creature: c, n: 8 })?;
        let zero = 0f32.to_bits();
        let args = [group, 0, target, other, first_flag, zero, zero, second_flag, mode, 0, flag_194 as u32, 0, 0, 0, 0, 0, 0];
        s.act(Call::AddMoveToPointAction { creature: c, args, point: vec3(point), facing: [0; 3] })?;
    }
    Ok(1)
}

/// 6/0x1d.
pub fn drive_control(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<u32> {
    let x = m.float();
    let y = m.float();
    let w = m.word();
    let a = m.byte();
    let b = m.byte();
    if bad(m) {
        return Ok(0);
    }
    let Some(object) = s.object(Ask::PlayerObject(player))? else { return Ok(0) };
    if s.yes(Ask::IsCreature(object))? {
        let c = object;
        if s.ask(Ask::Creature10f0(c))? != 0 {
            return Ok(0);
        }
        if s.ask(Ask::Commandable(c))? == 1 {
            s.act(Call::SetCombatMode { creature: c, mode: 0, flag: 1 })?;
            s.act(Call::RoundReset { creature: c })?;
            s.act(Call::ClearAllActions { object: c, flag: 1 })?;
            s.act(Call::ActionManager { creature: c, n: 8 })?;
            s.act(Call::AddDriveAction { creature: c, group: 0xffff, v: vec3([x, y, 0.0]), a: w as u32, b: a as u32, c: b as u32, d: 2 })?;
        }
    }
    Ok(1)
}

/// 6/0x21.
pub fn abort_drive_control(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<u32> {
    if bad(m) {
        return Ok(0);
    }
    let Some(object) = s.object(Ask::PlayerObject(player))? else { return Ok(0) };
    if s.yes(Ask::IsCreature(object))? && s.ask(Ask::Commandable(object))? == 1 && s.ask(Ask::FirstAction(object))? == DRIVE_ACTION {
        s.act(Call::WriteFirstAction4c { creature: object, value: 0 })?;
    }
    Ok(1)
}

/// 6/0x22.
pub fn cancel_gui_timing_event(s: &mut impl Server, player: u32) -> Res<u32> {
    let Some(object) = s.object(Ask::PlayerObject(player))? else { return Ok(0) };
    if s.yes(Ask::IsCreature(object))? && s.ask(Ask::Commandable(object))? == 1 {
        s.act(Call::ClearAllActions { object, flag: 1 })?;
    }
    Ok(1)
}
