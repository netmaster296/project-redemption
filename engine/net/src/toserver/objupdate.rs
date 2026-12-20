//! - 'R' 0x52: the movement rate ( and the stats', SetMovementRate(7), the
//! pathfinder's speed from creaturespeed.2da, ComputeStepTolerance).
//! - 'C' 0x43 / 'M' 0x4d: a new effect (type 6 / 0x59) with an object, three floats and a string
//! applied to the player's object.
//! - 'A' 0x41: an object id (read, never used), three FLOATs, a BYTE count, two BYTEs nobody
//! uses and a resref; when nothing overflowed or is left and the resref names a.uti
//! (`CExoResMan::Exists(&resref, 0x7e9, 0)`), a new item (`allocator(0x30c)`
//! `CSWSItem(OBJECT_INVALID)`) loads the template, takes the count as its stack size
//! when it is not 0, is placed at the position (`SetPosition(&v, 1, 1, 0)` on its ) and
//! added to the module's area (`AddToArea(area, x, y, z, 1)`).
//! - 'D' 0x44: an object id; `CGameObjectArray::Delete(id, &object)`, and when the object is an
//! item (`AsSWSItem`) its deleting destructor (an object of another type is only taken out of
//! the array, as the game does).
//!
//! The appearance records look their creature up with CGameObjectArray::GetGameObject and read
//! the out-pointer whether or not it was found (an uninitialized local): an unknown id is refused.

use super::{Ask, AskExt, Call, Decline, MessageReader, Res, Server, vec3};
use super::input::bad;

/// The appearance block's fields (CSWSCreature offsets).
pub mod field {
    pub const WORD_1184: u32 = 0x1184;
    pub const BYTE_1186: u32 = 0x1186;
    pub const BYTE_1187: u32 = 0x1187;
    pub const BYTE_1188: u32 = 0x1188;
    pub const BYTE_1189: u32 = 0x1189;
    pub const BYTE_118A: u32 = 0x118a;
    pub const BYTE_118B: u32 = 0x118b;
    pub const BYTE_118C: u32 = 0x118c;
}

/// The resource type of an item template (.uti).
pub const ITEM_TEMPLATE: u32 = 0x7e9;

pub const EFFECT_C: u16 = 6;
pub const EFFECT_M: u16 = 0x59;

/// The creature an appearance record names: refused when the id isn't in the object array (the
/// game reads an uninitialized out-pointer), None when it isn't a creature.
fn creature(s: &mut impl Server, id: u32) -> Res<Option<u32>> {
    if !s.yes(Ask::Exists(id))? {
        return Err(Decline::Refused("a GameObjUpdate record for an unknown object (the game reads an uninitialized pointer)"));
    }
    Ok(s.yes(Ask::IsCreature(id))?.then_some(id))
}

fn write_byte(s: &mut impl Server, creature: u32, offset: u32, value: u8) -> Res<()> {
    s.act(Call::WriteCreature { creature, offset, width: 1, value: value as u32 })?;
    Ok(())
}

pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<()> {
    if m.overflowed() || minor != 1 {
        return Ok(());
    }
    if !s.yes(Ask::ServerParts)? {
        // : the rest of the message skipped.
        m.skip_rest();
        return Ok(());
    }
    let record = m.byte();
    if m.overflowed() {
        return Ok(());
    }
    match record {
        b'A' => {
            m.object();
            let at = [m.float(), m.float(), m.float()];
            let count = m.byte();
            m.byte();
            m.byte();
            let resref = m.resref(0x10);
            if bad(m) {
                return Ok(());
            }
            if !s.yes(Ask::ResourceExists { resref, kind: ITEM_TEMPLATE })? {
                return Ok(());
            }
            let item = s.act(Call::ItemNew)?;
            s.act(Call::ItemLoadTemplate { item, resref })?;
            if count != 0 {
                s.act(Call::ItemSetStack { item, count })?;
            }
            s.act(Call::ItemSetPosition { item, at: vec3(at) })?;
            let area = s.act(Call::ModuleArea)?;
            if area == 0 {
                return Err(Decline::Refused("a GameObjUpdate item for a module with no area (AddToArea on null)"));
            }
            s.act(Call::ItemAddToArea { item, area, at: vec3(at) })?;
            Ok(())
        }
        b'D' => {
            let id = m.object();
            if bad(m) {
                return Ok(());
            }
            let object = s.act(Call::ObjectArrayDelete { id })?;
            if object == 0 {
                return Ok(());
            }
            if let Some(item) = s.object(Ask::HandleAsItem(object))? {
                s.act(Call::ItemDelete { item })?;
            }
            Ok(())
        }
        b'C' | b'M' => {
            let object = m.object();
            let floats = [m.float(), m.float(), m.float()];
            let text = m.exo_string();
            if bad(m) {
                return Ok(());
            }
            let to = s
                .object(Ask::PlayerObject(player))?
                .ok_or(Decline::Refused("a GameObjUpdate effect for a player without an object (applied to null)"))?;
            let kind = if record == b'C' { EFFECT_C } else { EFFECT_M };
            s.act(Call::ApplyEffect { to, kind, object, floats: vec3(floats), text })?;
            Ok(())
        }
        b'G' | b'H' | b'T' => {
            let id = m.object();
            let value = m.byte();
            if bad(m) {
                return Ok(());
            }
            let Some(c) = creature(s, id)? else { return Ok(()) };
            let offset = match record {
                b'G' => field::BYTE_1187,
                b'H' => field::BYTE_118C,
                _ => field::BYTE_1186,
            };
            write_byte(s, c, offset, value)
        }
        b'L' => {
            let id = m.object();
            let which = m.byte();
            let value = m.byte();
            if bad(m) {
                return Ok(());
            }
            let Some(c) = creature(s, id)? else { return Ok(()) };
            let offset = match which {
                0 => field::BYTE_1188,
                1 => field::BYTE_1189,
                6 => field::BYTE_118A,
                7 => field::BYTE_118B,
                _ => return Ok(()),
            };
            write_byte(s, c, offset, value)
        }
        b'P' => {
            let id = m.object();
            if m.overflowed() {
                return Ok(());
            }
            let Some(c) = creature(s, id)? else {
                m.skip_rest();
                return Ok(());
            };
            let word = m.word();
            let bytes = [m.byte(), m.byte(), m.byte(), m.byte()];
            if bad(m) {
                return Ok(());
            }
            s.act(Call::WriteCreature { creature: c, offset: field::WORD_1184, width: 2, value: word as u32 })?;
            for (i, b) in bytes.into_iter().enumerate() {
                write_byte(s, c, field::BYTE_1186 + i as u32, b)?;
            }
            s.act(Call::Creature57fce0 { creature: c })?;
            Ok(())
        }
        b'R' => {
            let id = m.object();
            let rate = m.word();
            if bad(m) {
                return Ok(());
            }
            let Some(c) = creature(s, id)? else { return Ok(()) };
            s.act(Call::WriteCreature { creature: c, offset: field::WORD_1184, width: 2, value: rate as u32 })?;
            s.act(Call::WriteStats194 { creature: c, value: rate as u32 })?;
            s.act(Call::SetMovementRate { creature: c, rate: 7 })?;
            let speed = s.ask(Ask::SpeedTableFloat(rate as u32))?;
            if speed != super::NONE {
                s.act(Call::WritePath { creature: c, offset: 4, value: speed })?;
                s.act(Call::ComputeStepTolerance { creature: c })?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{Fake, PC};
    use super::super::{Ask, Call, Decline, handle as dispatch, vec3};

    fn frame(record: u8, body: &[u8]) -> Vec<u8> {
        let mut f = vec![b'p', 5, 1, record];
        f.extend_from_slice(body);
        f
    }

    fn item_body(count: u8, name: &[u8]) -> Vec<u8> {
        let mut b = 0x44u32.to_le_bytes().to_vec();
        for v in [1.0f32, 2.0, 3.0] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&[count, 9, 9]);
        let mut name = name.to_vec();
        name.resize(16, 0);
        b.extend_from_slice(&name);
        b
    }

    fn world() -> Fake {
        let mut w = Fake::permissive();
        w.fallback = |q| match q {
            Ask::ServerParts | Ask::ResourceExists { .. } | Ask::Exists(_) | Ask::IsCreature(_) | Ask::PlayerExists(_) => 1,
            Ask::PlayerObject(_) => PC,
            _ => 0,
        };
        w.returns.insert("ItemNew", 0xabc);
        w.returns.insert("ModuleArea", 0xdef);
        w
    }

    /// : the template exists, a stack size is stored when not 0, then the
    /// position and the area.
    #[test]
    fn an_item_record_makes_an_item_in_the_modules_area() {
        let body = item_body(5, b"g_i_credits01");
        let mut w = world();
        let h = dispatch(&mut w, 1, &frame(b'A', &body)).unwrap();
        assert_eq!(h.read as usize, body.len() + 1);
        let mut resref = [0u8; 16];
        resref[..13].copy_from_slice(b"g_i_credits01");
        assert_eq!(
            w.calls,
            vec![
                Call::ItemNew,
                Call::ItemLoadTemplate { item: 0xabc, resref },
                Call::ItemSetStack { item: 0xabc, count: 5 },
                Call::ItemSetPosition { item: 0xabc, at: vec3([1.0, 2.0, 3.0]) },
                Call::ModuleArea,
                Call::ItemAddToArea { item: 0xabc, area: 0xdef, at: vec3([1.0, 2.0, 3.0]) },
            ]
        );
        // A zero count leaves the template's stack; an unknown template makes nothing.
        let mut w = world();
        dispatch(&mut w, 1, &frame(b'A', &item_body(0, b"g_i_x"))).unwrap();
        assert!(!w.calls.iter().any(|c| matches!(c, Call::ItemSetStack { .. })));
        let mut w = world().with(Ask::ResourceExists { resref: *b"nothing\0\0\0\0\0\0\0\0\0", kind: 0x7e9 }, 0);
        dispatch(&mut w, 1, &frame(b'A', &item_body(1, b"nothing"))).unwrap();
        assert!(w.calls.is_empty());
        // A short or long record makes nothing; no area is refused.
        let mut w = world();
        dispatch(&mut w, 1, &frame(b'A', &body[..20])).unwrap();
        assert!(w.calls.is_empty());
        let mut w = world().returning("ModuleArea", 0);
        assert!(matches!(dispatch(&mut w, 1, &frame(b'A', &body)), Err(Decline::Refused(_))));
    }

    #[test]
    fn a_delete_record_destroys_an_item_and_only_releases_another_object() {
        let mut w = world().returning("ObjectArrayDelete", 0x555).with(Ask::HandleAsItem(0x555), 0x555);
        dispatch(&mut w, 1, &frame(b'D', &7u32.to_le_bytes())).unwrap();
        assert_eq!(w.calls, vec![Call::ObjectArrayDelete { id: 7 }, Call::ItemDelete { item: 0x555 }]);
        let mut w = world().returning("ObjectArrayDelete", 0x555).with(Ask::HandleAsItem(0x555), u32::MAX);
        dispatch(&mut w, 1, &frame(b'D', &7u32.to_le_bytes())).unwrap();
        assert_eq!(w.calls, vec![Call::ObjectArrayDelete { id: 7 }]);
        let mut w = world().returning("ObjectArrayDelete", 0);
        dispatch(&mut w, 1, &frame(b'D', &7u32.to_le_bytes())).unwrap();
        assert_eq!(w.calls.len(), 1);
        // Bytes left: nothing is deleted.
        let mut w = world();
        let mut body = 7u32.to_le_bytes().to_vec();
        body.push(0);
        dispatch(&mut w, 1, &frame(b'D', &body)).unwrap();
        assert!(w.calls.is_empty());
    }
}
