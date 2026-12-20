//! - `HandleServerToPlayerMessage`'s major 0x24: minor 1 reads two BOOLs, an INT
//! and a CExoString into locals and drops them, minor 2 asks for the in-game GUI and calls the empty `void_return` on
//! it, minor 3 reads a CExoString and drops it. Nothing a player sees: the panel the old notes named is not opened.
//! - Major 0x15, `HandleServerToPlayerGUICharacterSheet` with (minor
//! 1): a BOOL, and when set a DWORD and a BYTE; the client options' bit 4 and the in-game GUI's asked; the BYTE's
//! switch (1 to 9) only sets a local. Nothing visible.
//! - ([`apply_sheet_open`], the major 0x15 handler of the dispatcher's second table): minor 2 reads an
//! object id and asks for the in-game GUI, dropping both.
//!
//! Each answers what the game's handler returns and how many bytes it read; where the engine would read through null
//! (a missing module, area or ambient object, an item the array's object does not cast to) the standalone flow refuses
//! ([`Decline`]) and the caller leaves the frame alone.

use super::read::ClientReader;
use super::world_host::{Arg, RULES, VIRTUAL, WorldHost, client_app, resref_lower};
use crate::toserver::Decline;

pub const POPUP_PANEL: u32 = 0x0083_1c60;
pub const AMBIENT: u32 = 0x0083_1dd0;
/// The eight setters by minor (1 .. 8).
pub const AMBIENT_SETTERS: [u32; 8] = [0x0083_1e80, 0x0083_1f10, 0x0083_1fb0, 0x0083_2090, 0x0083_2130, 0x0083_21d0, 0x0083_2270, 0x0083_2340];
pub const CHARACTER_SHEET: u32 = 0x0083_2890;
pub const SHEET_OPTIONS: u32 = 0x0083_28f0;
pub const SHEET_OPEN: u32 = 0x0083_2a50;
pub const ITEM: u32 = 0x0083_2ae0;

/// The callees.
pub mod callee {
    /// CClientExoApp::GetModule, GetInGameGui, GetClientOptions.
    pub const GET_MODULE: u32 = 0x0073_f430;
    pub const IN_GAME_GUI: u32 = 0x0073_f750;
    pub const CLIENT_OPTIONS: u32 = 0x0072_fb00;
    pub const VOID_RETURN: u32 = 0x0062_3320;
    pub const DAY_VOLUME: u32 = 0x0089_0ec0;
    pub const NIGHT_VOLUME: u32 = 0x0089_0f90;
    pub const OBJECT_ARRAY: u32 = 0x0073_f4b0;
    pub const GET_GAME_OBJECT: u32 = 0x0053_dfb0;
    pub const ADD_EXTERNAL: u32 = 0x0053_db00;
    pub const SET_VISIBILITY: u32 = 0x007f_1c00;
    pub const AI_MASTER: u32 = 0x0073_f790;
    pub const ADD_OBJECT: u32 = 0x007a_2510;
    /// HandleServerToPlayerActiveItemProperties(id) (on the message; it reads the item's properties).
    pub const ITEM_PROPERTIES: u32 = 0x0080_f870;
    /// CSWBaseItemArray::GetBaseItem(id).
    pub const BASE_ITEM: u32 = 0x006d_5200;
}
use callee as c;

/// AddExternalObject's and GetGameObject's success byte.
pub const ADDED_GLOBAL: u32 = 0x0099_447f;

pub const AREA_AMBIENT: u32 = 0x1e0;

pub fn apply_popup_panel(minor: u8, body: &[u8], h: &mut impl WorldHost) -> (u32, u32) {
    let mut r = ClientReader::new(body);
    let answer = match minor {
        1 => {
            if r.overflowed() {
                0
            } else {
                r.boolean();
                r.boolean();
                r.dword();
                r.exo_string();
                u32::from(!(r.overflowed() || r.left()))
            }
        }
        2 => {
            let app = client_app(h);
            let gui = h.call(c::IN_GAME_GUI, app, &[]);
            h.call(c::VOID_RETURN, gui, &[]);
            1
        }
        3 => {
            r.exo_string();
            1
        }
        _ => 1,
    };
    (answer, r.position())
}

/// The area's ambient sound object, which the setters read without a test.
fn ambient_object(h: &mut impl WorldHost) -> Result<u32, Decline> {
    let app = client_app(h);
    let module = h.call(c::GET_MODULE, app, &[]);
    if module == 0 {
        return Err(Decline::Refused("an ambient sound message without a module"));
    }
    let area = h.read(module.wrapping_add(0x48));
    if area == 0 {
        return Err(Decline::Refused("an ambient sound message without an area"));
    }
    let object = h.read(area.wrapping_add(AREA_AMBIENT));
    if object == 0 {
        return Err(Decline::Refused("an ambient sound message without the area's sound object"));
    }
    Ok(object)
}

pub fn apply_ambient(minor: u8, body: &[u8], h: &mut impl WorldHost) -> Result<(u32, u32), Decline> {
    let mut r = ClientReader::new(body);
    let answer = if (1..=8).contains(&minor) { ambient_setter(minor, &mut r, h)? } else { 0 };
    Ok((answer, r.position()))
}

fn ambient_setter(minor: u8, r: &mut ClientReader, h: &mut impl WorldHost) -> Result<u32, Decline> {
    if r.overflowed() {
        return Ok(0);
    }
    // The reads, in each setter's order: a BOOL (1, 4, 6), an INT (2, 5), a BOOL, an INT and a BOOL (3), a BOOL and an
    // INT (7, 8).
    let (a, b, flag) = match minor {
        1 | 4 | 6 => (r.boolean(), 0, 0),
        2 | 5 => (r.dword(), 0, 0),
        3 => {
            let a = r.boolean();
            let b = r.dword();
            (a, b, r.boolean())
        }
        _ => {
            let a = r.boolean();
            (a, r.dword(), 0)
        }
    };
    if r.overflowed() || r.left() {
        return Ok(0);
    }
    let object = ambient_object(h)?;
    let int = Arg::Int;
    match minor {
        1 => h.call(VIRTUAL, object, &[int(a)]),
        2 => h.call(VIRTUAL | 4, object, &[int(a)]),
        3 if a != 0 => h.call(VIRTUAL | 8, object, &[int(b), int(0)]),
        3 => h.call(VIRTUAL | 0xc, object, &[int(b), int(flag)]),
        4 => h.call(VIRTUAL | 0x10, object, &[int(a)]),
        5 => h.call(VIRTUAL | 0x14, object, &[int(a)]),
        6 => h.call(VIRTUAL | 0x18, object, &[int(a)]),
        7 if a != 0 => h.call(VIRTUAL | 0x1c, object, &[int(b)]),
        7 => h.call(VIRTUAL | 0x20, object, &[int(b)]),
        _ if a != 0 => h.call(c::DAY_VOLUME, object, &[int(b)]),
        _ => h.call(c::NIGHT_VOLUME, object, &[int(b)]),
    };
    Ok(1)
}

pub fn apply_character_sheet(minor: u8, body: &[u8], h: &mut impl WorldHost) -> Result<(u32, u32), Decline> {
    let mut r = ClientReader::new(body);
    if r.overflowed() {
        return Ok((0, r.position()));
    }
    if minor == 1 {
        sheet_options(&mut r, h)?;
    }
    let answer = u32::from(!(r.overflowed() || r.left()));
    Ok((answer, r.position()))
}

/// : a BOOL, and when it is set a DWORD and a BYTE; past the end 0; then, with the client
/// options' first DWORD's bit 4, the in-game GUI and its (0 without either). The BYTE's switch sets a local and
/// nothing else.
pub fn sheet_options(r: &mut ClientReader, h: &mut impl WorldHost) -> Result<u32, Decline> {
    let set = r.boolean();
    if set != 0 {
        r.dword();
        r.byte();
    }
    if r.overflowed() {
        return Ok(0);
    }
    let app = client_app(h);
    let options = h.call(c::CLIENT_OPTIONS, app, &[]);
    if options == 0 {
        return Err(Decline::Refused("the character sheet message without client options"));
    }
    if (h.read(options) >> 4) & 1 != 0 {
        let app = client_app(h);
        let gui = h.call(c::IN_GAME_GUI, app, &[]);
        if gui == 0 || h.read(gui.wrapping_add(0x128)) == 0 {
            return Ok(0);
        }
    }
    Ok(1)
}

pub fn apply_sheet_open(minor: u8, body: &[u8], h: &mut impl WorldHost) -> (u32, u32) {
    let mut r = ClientReader::new(body);
    if r.overflowed() {
        return (0, r.position());
    }
    if minor == 2 {
        r.client_object();
        if r.overflowed() {
            return (0, r.position());
        }
        let app = client_app(h);
        h.call(c::IN_GAME_GUI, app, &[]);
    }
    (u32::from(!(r.overflowed() || r.left())), r.position())
}

/// (5/8, on the message): `(answer, bytes read)`.
pub fn apply_item(body: &[u8], h: &mut impl WorldHost) -> Result<(u32, u32), Decline> {
    let mut r = ClientReader::new(body);
    let answer = item(&mut r, h)?;
    Ok((answer, r.position()))
}

fn item(r: &mut ClientReader, h: &mut impl WorldHost) -> Result<u32, Decline> {
    let msg = h.message();
    let id = r.client_object();
    if r.overflowed() {
        return Ok(0);
    }
    let (_, look) = super::appearance_apply::read_look(r, h)?;
    let app = client_app(h);
    let module = h.call(c::GET_MODULE, app, &[]);
    if module == 0 {
        return Err(Decline::Refused("an item message without a module"));
    }
    let area = h.read(module.wrapping_add(0x48));
    let app = client_app(h);
    let array = h.call(c::OBJECT_ARRAY, app, &[]);
    // GetGameObject(id, &object): the object local is written only when it finds one.
    let mut object = 0u32;
    let found = h.call_out(c::GET_GAME_OBJECT, array, &[Arg::Int(id), Arg::Local], &mut object) as u8;
    let item = if found == h.read_byte(ADDED_GLOBAL) {
        if object == 0 {
            return Err(Decline::Refused("an item message whose array answer names no object"));
        }
        let item = h.call(VIRTUAL | 0x34, object, &[]);
        if item == 0 {
            return Err(Decline::Refused("an item message whose object is not an item"));
        }
        item
    } else {
        // CreateItem(base, variation, 'M'): the variation local is, never written when the message ran
        // out after the base item.
        let Some(variation) = look.variation else {
            return Err(Decline::Refused("an item made with a variation the look reader never set"));
        };
        let item = super::appearance_apply::create_item(h, look.base, variation, 0x4d);
        if item == 0 {
            return Ok(0);
        }
        h.call(VIRTUAL | 4, item.wrapping_add(0x10), &[Arg::Int(id)]);
        h.call(VIRTUAL | 0x84, item.wrapping_add(0x10), &[Arg::Int(area)]);
        // AddExternalObject(&id, object, 1): the id by its address (logged as its value; the callee may not change it).
        let added = h.call(c::ADD_EXTERNAL, array, &[Arg::Int(id), Arg::Int(item.wrapping_add(0x10)), Arg::Int(1)]) as u8;
        if added != h.read_byte(ADDED_GLOBAL) {
            return Ok(0);
        }
        item
    };
    let object = item.wrapping_add(0x10);
    h.write(item.wrapping_add(0x168), 0);
    h.call(c::SET_VISIBILITY, object, &[Arg::Int(area)]);
    if area == 0 {
        return Err(Decline::Refused("an item message without an area"));
    }
    let tag = h.read(area.wrapping_add(0x188));
    h.call(VIRTUAL | 0x94, object, &[Arg::Int(tag)]);
    let app = client_app(h);
    let master = h.call(c::AI_MASTER, app, &[]);
    h.call(c::ADD_OBJECT, master, &[Arg::Int(object)]);
    h.call_reading(c::ITEM_PROPERTIES, msg, &[Arg::Int(id)], r);
    let model = read16(h, item.wrapping_add(0x128));
    if h.call(VIRTUAL | 0x78, object, &[Arg::ResRef(model), Arg::Int(0xff), Arg::Int(0)]) == 0 {
        return Ok(0);
    }
    let base = h.read(item.wrapping_add(0xc));
    let rules = h.read(RULES);
    let items = h.read(rules.wrapping_add(0x34));
    let base_item = h.call(c::BASE_ITEM, items, &[Arg::Int(base)]);
    if base_item == 0 {
        return Err(Decline::Refused("an item whose base item the rules do not have"));
    }
    if h.read(base_item.wrapping_add(0x48)) != 0 {
        h.call(VIRTUAL | 0xb0, object, &[Arg::Int(0xff), Arg::Int(1), Arg::ResRef(resref_lower(*b"default\0\0\0\0\0\0\0\0\0"))]);
    }
    Ok(1)
}

fn read16(h: &mut impl WorldHost, at: u32) -> [u8; 16] {
    let mut r = [0u8; 16];
    for (i, b) in r.iter_mut().enumerate() {
        *b = h.read_byte(at.wrapping_add(i as u32));
    }
    r
}

/// The host the standalone engine runs [`apply_ambient`] over: a client with a module, an area and its ambient
/// sound object and nothing else; the calls the setter makes on the object are kept (`calls`: the dispatch table slot's
/// offset, or the volume setter's address, and the DWORD arguments).
#[derive(Clone, Debug, Default)]
pub struct AmbientOnly {
    pub calls: Vec<(u32, Vec<u32>)>,
}

impl AmbientOnly {
    /// The made-up addresses the host answers (any nonzero values do: nothing is read through them).
    const MODULE: u32 = 0x1000;
    const AREA: u32 = 0x2000;
    const OBJECT: u32 = 0x3000;
}

impl WorldHost for AmbientOnly {
    fn read(&mut self, at: u32) -> u32 {
        match at {
            x if x == Self::MODULE + 0x48 => Self::AREA,
            x if x == Self::AREA + AREA_AMBIENT => Self::OBJECT,
            _ => 0,
        }
    }
    fn read_word(&mut self, _: u32) -> u16 {
        0
    }
    fn read_byte(&mut self, _: u32) -> u8 {
        0
    }
    fn write(&mut self, _: u32, _: u32) {}
    fn write_word(&mut self, _: u32, _: u16) {}
    fn write_byte(&mut self, _: u32, _: u8) {}
    fn text(&mut self, _: u32) -> Vec<u8> {
        Vec::new()
    }
    fn set_text(&mut self, _: u32, _: &[u8]) {}
    fn call(&mut self, f: u32, this: u32, args: &[Arg]) -> u32 {
        if f == c::GET_MODULE {
            return Self::MODULE;
        }
        if this == Self::OBJECT {
            let slot = if f & VIRTUAL != 0 { f & !VIRTUAL } else { f };
            self.calls.push((slot, args.iter().map(|a| if let Arg::Int(v) = a { *v } else { 0 }).collect()));
        }
        0
    }
    fn call_float(&mut self, _: u32, _: u32, _: &[Arg]) -> f32 {
        0.0
    }
    fn call_string(&mut self, _: u32, _: u32, args: &[Arg]) -> (u32, Vec<u8>) {
        (0, super::world_host::string_before(args))
    }
    fn message(&mut self) -> u32 {
        0
    }
    fn call_out(&mut self, _: u32, _: u32, _: &[Arg], _: &mut u32) -> u32 {
        0
    }
    fn call_resref(&mut self, _: u32, _: u32, args: &[Arg]) -> (u32, [u8; 16]) {
        (0, args.iter().find_map(|a| if let Arg::ResRef(r) = a { Some(*r) } else { None }).unwrap_or([0; 16]))
    }
    fn loc_text(&mut self, _: &crate::loc::LocWire) -> Vec<u8> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(v: u32) -> [u8; 4] {
        v.to_le_bytes()
    }

    fn body(parts: &[u32]) -> Vec<u8> {
        parts.iter().flat_map(|&v| int(v)).collect()
    }

    #[test]
    fn each_ambient_minor_calls_its_slot() {
        type Case = (u8, Vec<u8>, (u32, Vec<u32>));
        let cases: [Case; 12] = [
            (1, body(&[1]), (0, vec![1])),
            (1, body(&[0x100]), (0, vec![0])),
            (2, body(&[7000]), (4, vec![7000])),
            (3, body(&[1, 12, 1]), (8, vec![12, 0])),
            (3, body(&[0, 12, 1]), (0xc, vec![12, 1])),
            (4, body(&[1]), (0x10, vec![1])),
            (5, body(&[33]), (0x14, vec![33])),
            (6, body(&[0]), (0x18, vec![0])),
            (7, body(&[1, 5]), (0x1c, vec![5])),
            (7, body(&[0, 5]), (0x20, vec![5])),
            (8, body(&[1, 80]), (c::DAY_VOLUME, vec![80])),
            (8, body(&[0, 80]), (c::NIGHT_VOLUME, vec![80])),
        ];
        for (minor, b, call) in cases {
            let mut h = AmbientOnly::default();
            let (answer, used) = apply_ambient(minor, &b, &mut h).expect("a module and an area");
            assert_eq!((answer, used), (1, b.len() as u32), "minor {minor}");
            assert_eq!(h.calls, vec![call], "minor {minor}");
        }
    }

    /// A body cut short or with a byte left answers 0 and calls nothing; a minor past 8 reads nothing.
    #[test]
    fn short_or_long_ambient_bodies_call_nothing() {
        let mut h = AmbientOnly::default();
        assert_eq!(apply_ambient(3, &body(&[1, 12]), &mut h).unwrap(), (0, 12));
        let mut long = body(&[1]);
        long.push(0);
        assert_eq!(apply_ambient(1, &long, &mut h).unwrap(), (0, 4));
        assert_eq!(apply_ambient(9, &body(&[1]), &mut h).unwrap(), (0, 0));
        assert_eq!(apply_ambient(0, &body(&[1]), &mut h).unwrap(), (0, 0));
        assert!(h.calls.is_empty());
    }

    /// reads: the DWORD and BYTE only behind a set BOOL; then answers 1 only when the body is
    /// used up exactly.
    #[test]
    fn the_character_sheet_reads_its_byte_behind_the_bool() {
        let mut h = AmbientOnly::default();
        // The options pointer the host gives is 0: the standalone flow refuses where the engine would read through it.
        assert!(apply_character_sheet(1, &body(&[0]), &mut h).is_err());
        // Minor 2 reads nothing: one byte left answers 0.
        assert_eq!(apply_character_sheet(2, &[0], &mut h).unwrap(), (0, 0));
        assert_eq!(apply_character_sheet(2, &[], &mut h).unwrap(), (1, 0));
        assert_eq!(apply_sheet_open(2, &body(&[0x8000_0001]), &mut h), (1, 4));
        assert_eq!(apply_sheet_open(1, &body(&[0x8000_0001]), &mut h), (0, 0));
        assert_eq!(apply_sheet_open(2, &[1, 2], &mut h), (0, 4));
    }

    /// consume.rs's major 0x30 reads what [`sheet_options`] reads (a BOOL, behind it a DWORD and a BYTE).
    #[test]
    fn consume_reads_what_the_timing_lift_reads() {
        for (set, more) in [(0u32, 0usize), (1, 5), (0x100, 0), (0x101, 5)] {
            let mut b = body(&[set]);
            b.extend(&[7u8, 0, 0, 0, 9][..more]);
            let mut frame = vec![b'P', 0x30, 1];
            frame.extend(&b);
            let mut r = ClientReader::new(&b);
            let _ = sheet_options(&mut r, &mut AmbientOnly::default());
            assert_eq!(super::super::consume::consumed(&frame), super::super::consume::Consumed::Bytes(r.position()), "BOOL {set:#x}");
        }
    }

    /// The pop-up panel's minors: 1 reads two BOOLs, an INT and a string (one byte left answers 0), 3 a string and
    /// answers 1 whatever is left.
    #[test]
    fn the_popup_panel_reads_and_drops() {
        let mut h = AmbientOnly::default();
        let mut b = body(&[1, 0, 9, 2]);
        b.extend(b"hi");
        assert_eq!(apply_popup_panel(1, &b, &mut h), (1, 18));
        b.push(0);
        assert_eq!(apply_popup_panel(1, &b, &mut h), (0, 18));
        assert_eq!(apply_popup_panel(3, &b, &mut h), (1, 5));
        assert_eq!(apply_popup_panel(4, &b, &mut h), (1, 0));
    }
}
