//! A writer returns the whole frame (`Writer::finish`'s 'P', major, minor and the body), or the
//! 3-byte `header_only` frame for the ones the game sends without a buffer. Whether the frame goes
//! out at all, and to whom, is the caller's: the runtime messages.rs reads the inputs from the game
//! and sends the player the game's function was given (0xfffffff7, `ALL_PLAYERS`, for the
//! broadcast ones).
//!
//! WriteFLOAT callers load every float with fld/fstp first, so a signaling NaN goes out quiet:
//! the float arguments here are raw bits (`u32`), and the writers apply `x87_round_trip`.

use crate::loc::LocWire;
use crate::write::{Writer, header_only, x87_round_trip};

/// The player id the broadcast writers pass SendServerToPlayerMessage (0xfffffff7).
pub const ALL_PLAYERS: u32 = 0xffff_fff7;

pub const MAJOR_SERVER_STATUS: u8 = 1;
pub const MAJOR_MODULE: u8 = 3;
pub const MAJOR_VOICE_CHAT: u8 = 0x1a;
pub const MAJOR_PROJECTILE: u8 = 0x22;
pub const MAJOR_LOAD_BAR: u8 = 0x2c;
pub const MAJOR_TOKENS: u8 = 0x32;

/// The token number the custom token list keeps tokens above (a DWORD in the
/// game's data holding 9; the compare is signed).
pub const TOKEN_FLOOR: i32 = 9;

fn float(w: &mut Writer, bits: u32) {
    w.dword(x87_round_trip(bits));
}

fn vector(w: &mut Writer, v: [u32; 3]) {
    v.iter().for_each(|&c| float(w, c));
}

pub fn voice_play(object: u32, value: u8) -> Vec<u8> {
    let mut w = Writer::new();
    w.object_id(object);
    w.byte(value);
    w.finish(MAJOR_VOICE_CHAT, 1)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Projectile {
    /// + 0xc and + 0x10: OBJIDs (the shooter, the target).
    pub source: u32,
    pub target: u32,
    /// + 0x14..: six floats.
    pub floats: [u32; 6],
    /// + 0x2c.
    pub dword_2c: u32,
    /// + 0x30: the kind; 6 and 7 choose the tail.
    pub kind: u8,
    /// + 0x34 (written for kinds 6 and 7).
    pub dword_34: u32,
    /// + 0x38 and + 0x3c (written for the other kinds).
    pub byte_38: u8,
    pub byte_3c: u8,
    /// + 0x40: a BYTE (all kinds but 6).
    pub byte_40: u8,
    /// + 0x44 (a DWORD) and + 0x48.
    pub dword_44: u32,
    pub dword_48: u32,
}

/// : OBJID, OBJID, 6 FLOATs, DWORD + 0x2c, BYTE kind, DWORD + 0x44, DWORD + 0x48
/// then kind 6: DWORD + 0x34; kind 7: DWORD + 0x34, BYTE + 0x40; any other: BYTE + 0x40
/// BYTE + 0x38, BYTE + 0x3c.
pub fn projectile(p: &Projectile) -> Vec<u8> {
    let mut w = Writer::new();
    w.object_id(p.source);
    w.object_id(p.target);
    p.floats.iter().for_each(|&f| float(&mut w, f));
    w.dword(p.dword_2c);
    w.byte(p.kind);
    w.dword(p.dword_44);
    w.dword(p.dword_48);
    match p.kind {
        6 => w.dword(p.dword_34),
        7 => {
            w.dword(p.dword_34);
            w.byte(p.byte_40);
        }
        _ => {
            w.byte(p.byte_40);
            w.byte(p.byte_38);
            w.byte(p.byte_3c);
        }
    }
    w.finish(MAJOR_PROJECTILE, 1)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProjectileEnd {
    pub source: u32,
    pub target: u32,
    /// + 0x14 and + 0x20: two vectors, as bits.
    pub from: [u32; 3],
    pub to: [u32; 3],
    /// + 0x2c.
    pub dword_2c: u32,
    /// + 0x30.
    pub byte_30: u8,
    /// + 0x34.
    pub dword_34: u32,
    /// + 0x38 and + 0x3c.
    pub byte_38: u8,
    pub byte_3c: u8,
    /// + 0x40.
    pub dword_40: u32,
}

/// : OBJID, OBJID, VECTOR, VECTOR, DWORD, BYTE, DWORD, BYTE, BYTE, DWORD.
pub fn projectile_end(p: &ProjectileEnd) -> Vec<u8> {
    let mut w = Writer::new();
    w.object_id(p.source);
    w.object_id(p.target);
    vector(&mut w, p.from);
    vector(&mut w, p.to);
    w.dword(p.dword_2c);
    w.byte(p.byte_30);
    w.dword(p.dword_34);
    w.byte(p.byte_38);
    w.byte(p.byte_3c);
    w.dword(p.dword_40);
    w.finish(MAJOR_PROJECTILE, 2)
}

pub fn object_control(object: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.object_id(object);
    w.finish(5, 2)
}

pub fn destroy_item(object: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.object_id(object);
    w.finish(5, 7)
}

pub fn luo_destroyed(object: u32, players: &[(u32, bool)]) -> Vec<(u32, Vec<u8>)> {
    players
        .iter()
        .filter(|p| p.1)
        .map(|&(id, _)| {
            let mut w = Writer::new();
            w.object_id(object);
            (id, w.finish(5, 6))
        })
        .collect()
}

pub fn party_list(minor: u8, ids: &[u32], left_out: u32) -> Vec<u8> {
    let kept: Vec<u32> = ids.iter().copied().filter(|&i| i != left_out).collect();
    let mut w = Writer::new();
    w.dword(kept.len() as u32);
    kept.iter().for_each(|&i| w.object_id(i));
    w.finish(0xe, minor)
}

pub fn server_status(mode: i16) -> Option<Vec<u8>> {
    let minor = match mode {
        0 => 2,
        1 => 1,
        2 => 3,
        _ => return None,
    };
    Some(header_only(MAJOR_SERVER_STATUS, minor))
}

pub fn frame_2_5() -> Vec<u8> {
    header_only(2, 5)
}

/// What reads of the module (`this`, the CSWSModule).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleInfo {
    /// The CExoString at + 0x5c, from the first ':' on (strchr(name, ':') + 1). The game crashes
    /// on a name without a colon (strchr gives NULL, and the string is built from address 1):
    /// `name_after_colon` is None there and the runtime leaves the call to the game.
    pub name_after_colon: Vec<u8>,
    /// WriteCExoLocStringServer(module + 0x64, 0), chosen (loc.rs).
    pub title: LocWire,
    /// + 0x1c0.
    pub byte_1c0: u8,
    /// Two whole CResRefs, + 0x6c and + 0x7c (16 bytes each).
    pub resref_a: [u8; 16],
    pub resref_b: [u8; 16],
}

/// What follows strchr(name, ':'), or None for a name without one.
pub fn name_after_colon(name: &[u8]) -> Option<&[u8]> {
    let name = crate::write::c_str(name);
    name.iter().position(|&b| b == b':').map(|i| &name[i + 1..])
}

/// body: CExoString, CExoLocString, BYTE, CResRef, CResRef.
pub fn module_info_body(w: &mut Writer, m: &ModuleInfo) {
    w.exo_string(&m.name_after_colon);
    w.loc(&m.title);
    w.byte(m.byte_1c0);
    w.resref(&m.resref_a, 16);
    w.resref(&m.resref_b, 16);
}

pub fn module_info(server_mode: i16, has_module: bool, m: &ModuleInfo) -> Option<Vec<u8>> {
    if !matches!(server_mode, 1 | 2) || !has_module {
        return None;
    }
    let mut w = Writer::new();
    module_info_body(&mut w, m);
    Some(w.finish(MAJOR_MODULE, 1))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModuleFlags {
    /// + 0xc: the mask (BYTE).
    pub mask: u8,
    /// + 0x20: written with bit 1; with 3 or 4 a DWORD (+ 0x24) follows.
    pub byte_20: u8,
    pub dword_24: u32,
    /// + 0x1c, + 0x18, + 0x14: BYTEs of bits 2, 4 and 8.
    pub byte_1c: u8,
    pub byte_18: u8,
    pub byte_14: u8,
    /// + 0x10: the DWORD of bit 0x10.
    pub dword_10: u32,
}

/// : BYTE mask; bit 1: BYTE + 0x20 (and for 3 or 4 DWORD + 0x24); bit 2: BYTE
/// + 0x1c; bit 4: BYTE + 0x18; bit 8: BYTE + 0x14; bit 0x10: DWORD + 0x10.
pub fn module_flags(m: &ModuleFlags) -> Vec<u8> {
    let mut w = Writer::new();
    w.byte(m.mask);
    if m.mask & 1 != 0 {
        w.byte(m.byte_20);
        if m.byte_20 == 3 || m.byte_20 == 4 {
            w.dword(m.dword_24);
        }
    }
    if m.mask & 2 != 0 {
        w.byte(m.byte_1c);
    }
    if m.mask & 4 != 0 {
        w.byte(m.byte_18);
    }
    if m.mask & 8 != 0 {
        w.byte(m.byte_14);
    }
    if m.mask & 0x10 != 0 {
        w.dword(m.dword_10);
    }
    w.finish(MAJOR_MODULE, 3)
}

pub fn frame_3_0d(value: u8) -> Vec<u8> {
    let mut w = Writer::new();
    w.byte(value);
    w.finish(MAJOR_MODULE, 0xd)
}

/// (no arguments), to everyone: a bare 3 / 0xb.
pub fn frame_3_0b() -> Vec<u8> {
    header_only(MAJOR_MODULE, 0xb)
}

pub fn frame_3_0c(value: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.boolean(value);
    w.finish(MAJOR_MODULE, 0xc)
}

pub fn load_bar_begin(value: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.dword(value);
    w.finish(MAJOR_LOAD_BAR, 1)
}

pub fn load_bar_update(a: u32, b: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.dword(a);
    w.dword(b);
    w.finish(MAJOR_LOAD_BAR, 2)
}

pub fn load_bar_end(a: u32, b: u32) -> Vec<u8> {
    let mut w = Writer::new();
    w.dword(a);
    w.dword(b);
    w.finish(MAJOR_LOAD_BAR, 3)
}

pub fn area_visual_effect(effect: u16, position: [u32; 3]) -> Vec<u8> {
    let mut w = Writer::new();
    w.word(effect);
    vector(&mut w, position);
    w.finish(4, 2)
}

pub fn custom_tokens(tokens: &[(i32, &[u8])]) -> Option<Vec<u8>> {
    let sent: Vec<&(i32, &[u8])> = tokens.iter().filter(|t| t.0 > TOKEN_FLOOR).collect();
    if sent.is_empty() {
        return None;
    }
    let mut w = Writer::new();
    w.dword(sent.len() as u32);
    for &&(number, text) in &sent {
        w.dword(number as u32);
        w.exo_string(text);
    }
    Some(w.finish(MAJOR_TOKENS, 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_modes() {
        assert_eq!(server_status(0), Some(vec![b'P', 1, 2]));
        assert_eq!(server_status(1), Some(vec![b'P', 1, 1]));
        assert_eq!(server_status(2), Some(vec![b'P', 1, 3]));
        assert_eq!(server_status(3), None);
        assert_eq!(server_status(-1), None);
    }

    #[test]
    fn the_party_list_leaves_one_out() {
        let f = party_list(1, &[0x10, 0x20, 0x10, 0x30], 0x10);
        assert_eq!(f, [b"P\x0e\x01".as_slice(), &[2, 0, 0, 0, 0x20, 0, 0, 0x80, 0x30, 0, 0, 0x80]].concat());
    }

    #[test]
    fn the_tokens_above_nine() {
        assert_eq!(custom_tokens(&[(1, b"a"), (9, b"b")]), None);
        let f = custom_tokens(&[(5, b"x"), (10, b"ab\0c"), (-3, b"y"), (0x7fff_ffff, b"")]).unwrap();
        assert_eq!(f, [b"P\x32\x02".as_slice(), &[2, 0, 0, 0, 10, 0, 0, 0, 2, 0, 0, 0], b"ab", &[0xff, 0xff, 0xff, 0x7f, 0, 0, 0, 0]].concat());
    }

    #[test]
    fn the_module_info_needs_a_colon_a_mode_and_a_module() {
        assert_eq!(name_after_colon(b"abc:def\0junk"), Some(b"def".as_slice()));
        assert_eq!(name_after_colon(b"a:b:c"), Some(b"b:c".as_slice()));
        assert_eq!(name_after_colon(b"none"), None);
        let m = ModuleInfo { name_after_colon: b"x".to_vec(), title: LocWire::Text(b"T".to_vec()), byte_1c0: 7, resref_a: [1; 16], resref_b: [2; 16] };
        assert!(module_info(0, true, &m).is_none() && module_info(1, false, &m).is_none());
        let f = module_info(2, true, &m).unwrap();
        assert_eq!(&f[..3], b"P\x03\x01");
        assert_eq!(f.len(), 3 + 5 + 4 + 5 + 1 + 32);
    }

    #[test]
    fn the_module_flags_by_mask() {
        let m = ModuleFlags { mask: 0x1f, byte_20: 3, dword_24: 0x11, byte_1c: 2, byte_18: 4, byte_14: 8, dword_10: 0x99 };
        assert_eq!(module_flags(&m), [b"P\x03\x03".as_slice(), &[0x1f, 3, 0x11, 0, 0, 0, 2, 4, 8, 0x99, 0, 0, 0]].concat());
        assert_eq!(module_flags(&ModuleFlags { mask: 1, byte_20: 5, dword_24: 7, ..m }), [b'P', 3, 3, 1, 5]);
    }

    #[test]
    fn projectile_tails() {
        let p = Projectile { kind: 6, dword_34: 9, byte_38: 1, byte_3c: 2, byte_40: 3, ..Default::default() };
        assert_eq!(projectile(&p).len(), 3 + 8 + 24 + 4 + 1 + 8 + 4);
        assert_eq!(projectile(&Projectile { kind: 7, ..p }).len(), 3 + 8 + 24 + 4 + 1 + 8 + 5);
        assert_eq!(projectile(&Projectile { kind: 1, ..p }).len(), 3 + 8 + 24 + 4 + 1 + 8 + 3);
    }

    #[test]
    fn a_signaling_nan_goes_out_quiet() {
        let f = area_visual_effect(1, [0x7f80_0001, 0, 0]);
        assert_eq!(&f[5..9], &0x7fc0_0001u32.to_le_bytes());
    }

    #[test]
    fn destroyed_luos_go_to_their_holders() {
        let sends = luo_destroyed(0x5, &[(1, true), (2, false), (3, true)]);
        assert_eq!(sends.iter().map(|s| s.0).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(sends[0].1, [b'P', 5, 6, 5, 0, 0, 0x80]);
    }
}
