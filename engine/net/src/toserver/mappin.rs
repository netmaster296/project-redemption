//! A pin lives in the player's creature's script variable table (the table at the creature's
//! ), under five names per pin number `n`: `NW_MAP_PIN_NTRY_n` (the note text, a
//! string), `NW_MAP_PIN_XPOS_n`, `_YPOS_n`, `_ZPOS_n` (floats) and `NW_MAP_PIN_AREA_n` (the
//! area's id, an object variable); `NW_TOTAL_MAP_PINS` counts the pins ever added.
//!
//! - Add reads three FLOATs and a string, tests only "bytes left" (it tested the overflow once
//! at the start), needs a player object that is a creature, bumps the total, writes the five
//! variables (the area is `GetArea`'s id: a creature without an area makes the game read
//! address 0x124, which Rust refuses) and sends the pin back
//! . It answers 1.
//! - Destroy reads an INT, tests the overflow then "bytes left", and destroys the five
//! variables (the string, three floats, the object) of that pin. It answers 1.
//! - Change reads the three FLOATs, the string and a DWORD pin number, then rewrites the five
//! variables of that number. It answers 1.
//! - A player without an object, or whose object is not a creature, answers 0.
//! - Any other minor answers 1.

use super::{Ask, AskExt, Call, Decline, MessageReader, Oid, Res, Server, VarKind, vec3};

/// The variable naming the number of pins.
pub const TOTAL: &[u8] = b"NW_TOTAL_MAP_PINS";

/// `Format("NW_MAP_PIN_<part>_%i", n)`.
pub fn name(part: &str, n: u32) -> Vec<u8> {
    format!("NW_MAP_PIN_{part}_{}", n as i32).into_bytes()
}

pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    match minor {
        2 => add(s, player, m),
        3 => destroy(s, player, m),
        5 => change(s, player, m),
        _ => Ok(1),
    }
}

/// The player's creature, or None where the handlers answer 0 (no object, not a creature).
fn creature(s: &mut impl Server, player: u32) -> Res<Option<Oid>> {
    let Some(object) = s.object(Ask::PlayerObject(player))? else { return Ok(None) };
    Ok(s.yes(Ask::IsCreature(object))?.then_some(object))
}

struct Pin {
    at: [f32; 3],
    text: Vec<u8>,
}

/// The reads add and change share: three FLOATs, the note.
fn read_pin(m: &mut MessageReader) -> Pin {
    let at = [m.float(), m.float(), m.float()];
    let text = m.exo_string();
    Pin { at, text }
}

/// The five variables of pin `n`, in the order the game writes them.
fn write_pin(s: &mut impl Server, creature: Oid, n: u32, pin: &Pin) -> Res<()> {
    s.act(Call::VarSetString { creature, name: name("NTRY", n), value: pin.text.clone() })?;
    for (part, v) in ["XPOS", "YPOS", "ZPOS"].into_iter().zip(pin.at) {
        s.act(Call::VarSetFloat { creature, name: name(part, n), value: v.to_bits() })?;
    }
    let area = s.object(Ask::Area(creature))?.ok_or(Decline::Refused("a map pin from a creature with no area (the game reads address 0x124)"))?;
    s.act(Call::VarSetObject { creature, name: name("AREA", n), value: area })?;
    Ok(())
}

fn add(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    let pin = read_pin(m);
    if m.left() {
        return Ok(0);
    }
    let Some(creature) = creature(s, player)? else { return Ok(0) };
    let n = s.act(Call::VarGetInt { creature, name: TOTAL.to_vec() })?.wrapping_add(1);
    s.act(Call::VarSetInt { creature, name: TOTAL.to_vec(), value: n })?;
    write_pin(s, creature, n, &pin)?;
    s.act(Call::MapPinSend { player, at: vec3(pin.at), text: pin.text, index: n })?;
    Ok(1)
}

fn destroy(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    let n = m.dword();
    if m.left() {
        return Ok(0);
    }
    let Some(creature) = creature(s, player)? else { return Ok(0) };
    for (kind, part) in [(VarKind::String, "NTRY"), (VarKind::Float, "XPOS"), (VarKind::Float, "YPOS"), (VarKind::Float, "ZPOS"), (VarKind::Object, "AREA")] {
        s.act(Call::VarDestroy { creature, kind, name: name(part, n) })?;
    }
    Ok(1)
}

fn change(s: &mut impl Server, player: u32, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    let pin = read_pin(m);
    let n = m.dword();
    if m.left() {
        return Ok(0);
    }
    let Some(creature) = creature(s, player)? else { return Ok(0) };
    write_pin(s, creature, n, &pin)?;
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::super::fake::{AREA, Fake, PC};
    use super::super::handle as dispatch;
    use super::*;

    fn pin_body(x: f32, y: f32, z: f32, text: &str) -> Vec<u8> {
        let mut b = Vec::new();
        for v in [x, y, z] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&(text.len() as u32).to_le_bytes());
        b.extend_from_slice(text.as_bytes());
        b
    }

    fn frame(minor: u8, body: &[u8]) -> Vec<u8> {
        let mut f = vec![b'p', 0x20, minor];
        f.extend_from_slice(body);
        f
    }

    #[test]
    fn adding_a_pin_bumps_the_total_and_writes_five_variables_in_the_games_order() {
        let mut w = Fake::permissive().returning("VarGetInt", 4);
        let body = pin_body(1.5, -2.0, 0.25, "camp");
        let h = dispatch(&mut w, 1, &frame(2, &body)).unwrap();
        assert_eq!((h.ret, h.read as usize), (Some(1), body.len()));
        assert_eq!(
            w.calls,
            vec![
                Call::VarGetInt { creature: PC, name: b"NW_TOTAL_MAP_PINS".to_vec() },
                Call::VarSetInt { creature: PC, name: b"NW_TOTAL_MAP_PINS".to_vec(), value: 5 },
                Call::VarSetString { creature: PC, name: b"NW_MAP_PIN_NTRY_5".to_vec(), value: b"camp".to_vec() },
                Call::VarSetFloat { creature: PC, name: b"NW_MAP_PIN_XPOS_5".to_vec(), value: 1.5f32.to_bits() },
                Call::VarSetFloat { creature: PC, name: b"NW_MAP_PIN_YPOS_5".to_vec(), value: (-2.0f32).to_bits() },
                Call::VarSetFloat { creature: PC, name: b"NW_MAP_PIN_ZPOS_5".to_vec(), value: 0.25f32.to_bits() },
                Call::VarSetObject { creature: PC, name: b"NW_MAP_PIN_AREA_5".to_vec(), value: AREA },
                Call::MapPinSend { player: 1, at: vec3([1.5, -2.0, 0.25]), text: b"camp".to_vec(), index: 5 },
            ]
        );
    }

    #[test]
    fn adding_needs_a_creature_with_an_area_and_a_whole_message() {
        let body = pin_body(0.0, 0.0, 0.0, "x");
        // No object, then an object that is not a creature: 0.
        let mut w = Fake::permissive().with(Ask::PlayerObject(1), u32::MAX);
        assert_eq!(dispatch(&mut w, 1, &frame(2, &body)).unwrap().ret, Some(0));
        let mut w = Fake::permissive().with(Ask::IsCreature(PC), 0);
        assert_eq!(dispatch(&mut w, 1, &frame(2, &body)).unwrap().ret, Some(0));
        assert!(w.calls.is_empty());
        // Overflow at the start (the check is of an unread message: never) and bytes left: 0.
        let mut long = body.clone();
        long.push(0);
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 1, &frame(2, &long)).unwrap().ret, Some(0));
        assert!(w.calls.is_empty());
        // A short message is not stopped by the overflow (only bytes left is tested): it adds a
        // pin of zeros and an empty note.
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 1, &frame(2, &[])).unwrap().ret, Some(1));
        assert_eq!(w.calls.len(), 8);
        // No area: the game reads address 0x124.
        let mut w = Fake::permissive().with(Ask::Area(PC), super::super::NONE);
        assert!(matches!(dispatch(&mut w, 1, &frame(2, &body)), Err(Decline::Refused(_))));
    }

    #[test]
    fn destroying_a_pin_clears_its_five_variables() {
        let mut w = Fake::permissive();
        let h = dispatch(&mut w, 1, &frame(3, &7u32.to_le_bytes())).unwrap();
        assert_eq!((h.ret, h.read), (Some(1), 4));
        let names: Vec<_> = w
            .calls
            .iter()
            .map(|c| match c {
                Call::VarDestroy { kind, name, .. } => (*kind, String::from_utf8(name.clone()).unwrap()),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            names,
            vec![
                (VarKind::String, "NW_MAP_PIN_NTRY_7".to_string()),
                (VarKind::Float, "NW_MAP_PIN_XPOS_7".to_string()),
                (VarKind::Float, "NW_MAP_PIN_YPOS_7".to_string()),
                (VarKind::Float, "NW_MAP_PIN_ZPOS_7".to_string()),
                (VarKind::Object, "NW_MAP_PIN_AREA_7".to_string()),
            ]
        );
        // A negative number prints signed (`%i`).
        let mut w = Fake::permissive();
        dispatch(&mut w, 1, &frame(3, &(-3i32).to_le_bytes())).unwrap();
        assert!(matches!(&w.calls[0], Call::VarDestroy { name, .. } if name == b"NW_MAP_PIN_NTRY_-3"));
        // Overflow is tested before the read only, so a short message destroys pin 0 (the read
        // gives 0); bytes left end it.
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 1, &frame(3, &[1, 0])).unwrap().ret, Some(1));
        assert!(matches!(&w.calls[0], Call::VarDestroy { name, .. } if name == b"NW_MAP_PIN_NTRY_0"));
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 1, &frame(3, &[1, 0, 0, 0, 9])).unwrap().ret, Some(0));
        assert!(w.calls.is_empty());
    }

    #[test]
    fn changing_a_pin_rewrites_the_variables_of_its_number() {
        let mut body = pin_body(3.0, 4.0, 5.0, "new");
        body.extend_from_slice(&2u32.to_le_bytes());
        let mut w = Fake::permissive();
        let h = dispatch(&mut w, 1, &frame(5, &body)).unwrap();
        assert_eq!((h.ret, h.read as usize), (Some(1), body.len()));
        assert_eq!(w.calls.len(), 5);
        assert_eq!(w.calls[0], Call::VarSetString { creature: PC, name: b"NW_MAP_PIN_NTRY_2".to_vec(), value: b"new".to_vec() });
        assert_eq!(w.calls[4], Call::VarSetObject { creature: PC, name: b"NW_MAP_PIN_AREA_2".to_vec(), value: AREA });
    }

    #[test]
    fn other_minors_answer_one() {
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 1, &frame(4, &[])).unwrap().ret, Some(1));
        assert!(w.calls.is_empty());
    }
}
