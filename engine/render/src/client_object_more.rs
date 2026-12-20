//! The rest of CSWCObject, the client object base class, offset for
//! offset and step by step with the game: position and orientation, the sync handlers, names and portraits, the
//! textures and environment maps handed to the anim base, the server object behind the client one, the feedback text
//! QueuedCallback (the "done<animation>" event), the animation column tests, the fire-and-forget entry points, and
//! the visual effect list's own allocation (AddVisualEffect, UpdateVisualEffectsList, KillAllVisualEffects).

use crate::aur_math;
use crate::bump::normalize;
use crate::client_object::{TYPE_DOOR, TYPE_ITEM, TYPE_PLACEABLE};

/// A call through the dispatch table of the call's `this`: `SLOT | byte offset`.
pub const SLOT: u32 = 0xf000_0000;

/// What a call out of a standalone function hands on, as both sides log it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    /// A dword as pushed (an int, a float's bits, a pointer the callee keeps or hands on).
    W(u32),
    /// The address of one of the caller's locals (an out argument, a scratch object): not compared.
    Local,
    /// A `char *`: the text up to its NUL.
    Text(Vec<u8>),
    /// A `CExoString *`: its text.
    Exo(Vec<u8>),
    /// A `Vector *`: its three floats' bits.
    V3([u32; 3]),
    /// A `Quaternion *`: its four floats' bits.
    Q4([u32; 4]),
    /// A `CResRef *`: its 16 bytes.
    Res([u8; 16]),
    /// A pointer to a dword the callee reads (and may write back through `Answer::out`): the dword.
    Ptr(u32),
}

/// What a callee answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub eax: u32,
    /// st0, for a callee that returns a float.
    pub st0: f32,
    /// The dwords the callee wrote through its out arguments (`Arg::Local` and `Arg::Ptr`), in order.
    pub out: Vec<u32>,
    /// The text of a CExoString the callee filled.
    pub text: Vec<u8>,
}

/// What a standalone function reads, writes and calls.
pub trait Env {
    fn call(&mut self, callee: u32, this: Arg, args: &[Arg]) -> Answer;
    /// The dword at `address`.
    fn peek(&self, address: u32) -> u32;
    /// Writes the dword at `address`.
    fn poke(&mut self, address: u32, value: u32);
}

pub fn peek8(e: &impl Env, address: u32) -> u8 {
    (e.peek(address & !3) >> ((address & 3) * 8)) as u8
}

pub fn peek16(e: &impl Env, address: u32) -> u16 {
    if address & 3 == 3 {
        u16::from(peek8(e, address)) | u16::from(peek8(e, address + 1)) << 8
    } else {
        (e.peek(address & !3) >> ((address & 3) * 8)) as u16
    }
}

pub fn poke8(e: &mut impl Env, address: u32, value: u8) {
    let at = address & !3;
    let shift = (address & 3) * 8;
    let old = e.peek(at);
    e.poke(at, (old & !(0xff << shift)) | (u32::from(value) << shift));
}

pub fn poke16(e: &mut impl Env, address: u32, value: u16) {
    if address & 3 == 3 {
        poke8(e, address, value as u8);
        poke8(e, address + 1, (value >> 8) as u8);
    } else {
        let at = address & !3;
        let shift = (address & 3) * 8;
        let old = e.peek(at);
        e.poke(at, (old & !(0xffff << shift)) | (u32::from(value) << shift));
    }
}

pub fn peek3(e: &impl Env, address: u32) -> [u32; 3] {
    [e.peek(address), e.peek(address + 4), e.peek(address + 8)]
}

pub fn peek_res(e: &impl Env, address: u32) -> [u8; 16] {
    let mut r = [0u8; 16];
    for (i, b) in r.iter_mut().enumerate() {
        *b = peek8(e, address + i as u32);
    }
    r
}

pub fn c(e: &mut impl Env, callee: u32, this: u32, args: &[Arg]) -> u32 {
    e.call(callee, Arg::W(this), args).eax
}

pub fn v(e: &mut impl Env, object: u32, slot: u32, args: &[Arg]) -> u32 {
    e.call(SLOT | slot, Arg::W(object), args).eax
}

/// `fld dword` then `fstp dword`: a signalling NaN comes out quiet, anything else as it was.
pub fn fld_fstp(bits: u32) -> u32 {
    if bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0 { bits | 0x0040_0000 } else { bits }
}

/// `fld dword a; fadd dword b; fstp dword` at the game's 53 bits, `a` the operand `fld` loads (and so quiets) and `b`
/// the memory operand: area_load.rs' `fld_fadd` (of two NaNs the quieted `a` unless `b` is quiet with the larger
/// significand; one NaN quiet; an infinity less itself the real indefinite 0xffc00000; else the sum rounded once to
/// the double and stored as a float). Until ren-fb-init-last-rows-3 this answered the quiet one of a signalling `a` and
/// a quiet `b`, which the `fld` makes two quiet NaNs.
pub fn x87_add_f32(a: u32, b: u32) -> u32 {
    fld_fadd(a, b)
}

pub fn fld_fadd(a: u32, b: u32) -> u32 {
    x87_nan(a, b).unwrap_or_else(|| stored_f64(f64::from(f32::from_bits(a)) + f64::from(f32::from_bits(b))))
}

fn x87_nan(a: u32, b: u32) -> Option<u32> {
    let nan = |x: u32| x & 0x7f80_0000 == 0x7f80_0000 && x & 0x007f_ffff != 0;
    let a = fld_fstp(a);
    match (nan(a), nan(b)) {
        (true, true) => Some(if b & 0x0040_0000 == 0 || a & 0x007f_ffff >= b & 0x007f_ffff { a } else { b }),
        (true, false) => Some(a),
        (false, true) => Some(b | 0x0040_0000),
        _ => None,
    }
}

fn stored_f64(x: f64) -> u32 {
    if x.is_nan() { 0xffc0_0000 } else { (x as f32).to_bits() }
}

pub fn fld_fmul(a: u32, b: u32) -> u32 {
    x87_nan(a, b).unwrap_or_else(|| stored_f64(f64::from(f32::from_bits(a)) * f64::from(f32::from_bits(b))))
}

pub fn fld_fdiv(a: u32, b: u32) -> u32 {
    x87_nan(a, b).unwrap_or_else(|| stored_f64(f64::from(f32::from_bits(a)) / f64::from(f32::from_bits(b))))
}

use Arg::{Local, W};

/// g_pAppManager: +4 the client app, +8 the server app.
pub const APP_MANAGER: u32 = 0x00a1_b4a4;
pub const RULES: u32 = 0x00a1_b4d0;
/// The global SetPosition tests before its four dropped products (set nowhere the client reads it).
pub const POSITION_GLOBAL: u32 = 0x00a7_fe98;
/// animations.2da's "parry" and "attack" column indices (CTwoDimArrays::Load2DArrays).
pub const PARRY_COLUMN: u32 = 0x00a0_fe3c;
pub const ATTACK_COLUMN: u32 = 0x00a0_fe4c;

/// The callees, by the game's addresses.
pub mod callee {
    pub const OPERATOR_MUL: u32 = 0x0044_c8a0;
    pub const RETURN_TRUE_4: u32 = 0x0078_eb80;
    pub const GET_SERVER_PLACEABLE: u32 = 0x0084_2d00;
    pub const SET_FADE_STATE: u32 = 0x007f_18c0;
    pub const SET_DESIRED_FADE_STATE: u32 = 0x007f_1650;
    pub const GET_CURRENT_ANIMATION: u32 = 0x007e_d7d0;
    pub const ANIMATION_FIRE_FORGET: u32 = 0x007e_f5d0;
    pub const EXO_FROM_TEXT: u32 = 0x0073_3570;
    pub const EXO_EMPTY: u32 = 0x0073_3540;
    pub const EXO_DESTROY: u32 = 0x0073_3780;
    pub const EXO_ASSIGN: u32 = 0x0073_37c0;
    pub const EXO_CSTR: u32 = 0x0073_4010;
    pub const PORTRAIT_NEW: u32 = 0x0085_e890;
    pub const PORTRAIT_SET_ID: u32 = 0x0085_ead0;
    pub const PORTRAIT_GET: u32 = 0x0085_e8c0;
    pub const VOID_RETURN: u32 = 0x0062_3320;
    pub const VOID_RETURN_4: u32 = 0x0040_e770;
    pub const RESREF_ASSIGN: u32 = 0x0071_0ca0;
    pub const CLIENT_TO_SERVER_ID: u32 = 0x0051_c8b0;
    pub const SERVER_OBJECT_BY_ID: u32 = 0x0051_c0a0;
    pub const ATTACHMENT_FROM_CLIENT: u32 = 0x0054_a8e0;
    pub const SERVER_CLEAR_ALL_ACTIONS: u32 = 0x0051_cb10;
    pub const SERVER_CLEAR_COMBAT: u32 = 0x0051_cba0;
    pub const OPERATOR_NEW: u32 = 0x0091_9723;
    pub const OPERATOR_DELETE: u32 = 0x0091_96fd;
    pub const SOUND_SOURCE_NEW: u32 = 0x0070_ab90;
    pub const CLIENT_MODE: u32 = 0x0073_fe00;
    pub const GET_SWC_MESSAGE: u32 = 0x0073_f810;
    pub const MESSAGE_SEND_STATE: u32 = 0x0087_9d90;
    pub const GET_IN_GAME_GUI: u32 = 0x0073_f750;
    pub const IS_FIRE_FORGET_DIALOG: u32 = 0x007c_b010;
    pub const IS_LOOPING_DIALOG: u32 = 0x007c_ae60;
    pub const GET_INT_ENTRY: u32 = 0x0071_b8b0;
    pub const ANIMATION_HIDE_EQUIPPED: u32 = 0x007e_f910;
    pub const SHOW_EQUIPPED_ITEMS: u32 = 0x0077_3af0;
    pub const DOOR_ADD_FIRE_FORGET: u32 = 0x0087_bbd0;
    pub const PLACEABLE_ADD_FIRE_FORGET: u32 = 0x0084_1c70;
    pub const TRIGGER_ADD_FIRE_FORGET: u32 = 0x0087_f3a0;
    pub const INSERT_FIRE_FORGET: u32 = 0x007e_fc40;
    pub const REMOVE_TOP_FIRE_FORGET: u32 = 0x007f_00b0;
    pub const CREATURE_SYNC_STATE: u32 = 0x0077_f580;
    pub const GET_MODULE: u32 = 0x0073_f430;
    pub const RESREF_EQUALS: u32 = 0x0071_0c20;
    pub const RESREF_TO_STRING: u32 = 0x0071_0930;
    pub const RESREF_FROM_STRING: u32 = 0x0071_0810;
    pub const EFFECT_NEW: u32 = 0x0086_f110;
    pub const EFFECT_LOAD: u32 = 0x0086_f530;
    pub const EFFECT_DESTROY: u32 = 0x0086_f480;
    pub const LIST_ADD_TAIL: u32 = 0x0054_aa30;
    pub const EFFECT_START: u32 = 0x0087_1a10;
    pub const EFFECT_SHOW: u32 = 0x0087_10d0;
    pub const EFFECT_DETACH: u32 = 0x0087_8050;
    pub const EFFECT_CLASS: u32 = 0x0087_7eb0;
    pub const LIST_GET_HEAD: u32 = 0x007a_1720;
    pub const LIST_GET_AT_HEAD: u32 = 0x0052_1060;
    pub const EFFECT_CLEAR_STEP: u32 = 0x0087_6910;
    pub const EFFECT_IS_DONE: u32 = 0x0087_19b0;
    pub const DETACH_MATCHING_CLASS: u32 = 0x007f_0f70;
    pub const LIST_GET_NEXT: u32 = 0x0058_c370;
    pub const LIST_REMOVE: u32 = 0x0064_dde0;
    pub const EFFECT_UNLOAD: u32 = 0x0087_0ff0;
    pub const LIST_IS_EMPTY: u32 = 0x007a_1780;
    pub const LIST_REMOVE_HEAD: u32 = 0x007f_2a90;
    pub const EFFECT_APPLY_STEP: u32 = 0x0087_27f0;
}
use callee as k;

/// The object's own dispatch table slots these functions call (byte offsets).
pub mod slot {
    /// The deleting destructor (with 1: free the block).
    pub const DELETE: u32 = 0x0;
    pub const AS_DOOR: u32 = 0x14;
    pub const AS_CREATURE: u32 = 0x2c;
    pub const AS_TRIGGER: u32 = 0x3c;
    pub const AS_PLACEABLE: u32 = 0x4c;
    pub const SET_ORIENTATION: u32 = 0x88;
    pub const SET_POSITION: u32 = 0x8c;
    /// After a position or orientation change.
    pub const MOVED: u32 = 0x90;
    /// The model (with 0xff and a flag).
    pub const GET_MODEL: u32 = 0x98;
    pub const SET_ANIMATION: u32 = 0x9c;
    pub const ADD_FIRE_FORGET: u32 = 0xa0;
    pub const HAS_VISUAL_EFFECT: u32 = 0xcc;
    pub const ACTIVATE_HARD_CODED: u32 = 0xdc;
    pub const SET_PORTRAIT: u32 = 0xec;
    pub const SET_PORTRAIT_RESREF: u32 = 0xf0;
}

/// The anim base's slots (byte offsets).
pub mod anim_slot {
    pub const GET_MODEL: u32 = 0x8;
    pub const REPLACE_TEXTURE: u32 = 0x18;
    pub const REPLACE_PART_TEXTURE: u32 = 0x1c;
    pub const ANIMATION_NAME: u32 = 0x40;
    pub const SET_ORIENTATION: u32 = 0x64;
    pub const SET_POSITION: u32 = 0x68;
    pub const SET_PART_ENV_MAP: u32 = 0x98;
    pub const SET_ENV_MAP: u32 = 0x9c;
    pub const MAP_ANIMATION: u32 = 0xe0;
}

pub const DROPPED_PRODUCTS: [[u32; 3]; 4] = [
    [0x3dcc_cccd, 0x3dcc_cccd, 0x3dcc_cccd],
    [0xbdcc_cccd, 0xbdcc_cccd, 0x3dcc_cccd],
    [0xbdcc_cccd, 0x3dcc_cccd, 0x3dcc_cccd],
    [0x3dcc_cccd, 0xbdcc_cccd, 0x3dcc_cccd],
];

fn client_app(e: &impl Env) -> u32 {
    e.peek(e.peek(APP_MANAGER) + 4)
}

fn server_app(e: &impl Env) -> u32 {
    e.peek(e.peek(APP_MANAGER) + 8)
}

pub fn set_position(e: &mut impl Env, o: u32, p: u32) {
    let at = peek3(e, p);
    for (i, w) in at.iter().enumerate() {
        e.poke(o + 0x24 + 4 * i as u32, *w);
    }
    if e.peek(POSITION_GLOBAL) != 0 && v(e, o, slot::AS_CREATURE, &[]) != 0 {
        for product in DROPPED_PRODUCTS {
            e.call(k::OPERATOR_MUL, W(0), &[Local, Arg::V3(peek3(e, p)), Arg::V3(product)]);
        }
    }
    let kind = peek8(e, o + 8);
    if kind == TYPE_PLACEABLE || kind == TYPE_DOOR || kind == TYPE_ITEM {
        let mut show = true;
        if kind == TYPE_PLACEABLE {
            let placeable = v(e, o, slot::AS_PLACEABLE, &[]);
            let server = c(e, k::GET_SERVER_PLACEABLE, placeable, &[]);
            if server != 0 && e.peek(server + 0x498) != 0 && e.peek(server + 0x49c) == 0 {
                show = false;
            }
        }
        if show {
            let area = e.peek(o + 0x20);
            if area != 0 && c(e, k::RETURN_TRUE_4, area, &[Arg::V3(peek3(e, p))]) != 0 {
                c(e, k::SET_FADE_STATE, o, &[W(1)]);
                c(e, k::SET_DESIRED_FADE_STATE, o, &[W(1), W(0), W(0), W(0)]);
            }
        }
    }
    let anim = e.peek(o + 0x68);
    if anim != 0 && e.peek(o + 0x50) == 0 {
        v(e, anim, anim_slot::SET_POSITION, &[Arg::V3(peek3(e, p))]);
    }
    v(e, o, slot::MOVED, &[]);
}

pub fn set_orientation(e: &mut impl Env, o: u32, p: u32) {
    let given = peek3(e, p);
    let n = normalize(given.map(f32::from_bits));
    for (i, x) in n.iter().enumerate() {
        e.poke(o + 0x30 + 4 * i as u32, x.to_bits());
    }
    let anim = e.peek(o + 0x68);
    if anim != 0 && e.peek(o + 0x50) == 0 {
        v(e, anim, anim_slot::SET_ORIENTATION, &[Arg::V3(peek3(e, p))]);
    }
    v(e, o, slot::MOVED, &[]);
}

pub fn sync_position(e: &mut impl Env, o: u32, position: u32) {
    v(e, o, slot::SET_POSITION, &[W(position)]);
}

pub fn sync_orientation(e: &mut impl Env, o: u32, orientation: u32) {
    v(e, o, slot::SET_ORIENTATION, &[W(orientation)]);
}

pub fn sync_animation(e: &mut impl Env, o: u32, id: u32, speed: u32) {
    e.poke(o + 0x4c, fld_fstp(speed));
    let current = c(e, k::GET_CURRENT_ANIMATION, o, &[]);
    if id != current & 0xffff {
        let word = id & 0xffff;
        if c(e, k::ANIMATION_FIRE_FORGET, o, &[W(word)]) != 0 {
            v(e, o, slot::ADD_FIRE_FORGET, &[W(word), W(0)]);
        } else {
            v(e, o, slot::SET_ANIMATION, &[W(word), W(0), W(0)]);
        }
    }
}

pub fn get_name(e: &mut impl Env, _o: u32, out: u32) -> u32 {
    c(e, k::EXO_FROM_TEXT, out, &[Arg::Text(Vec::new())]);
    out
}

pub fn get_portrait(e: &mut impl Env, o: u32, out: u32, flag: u8) -> u32 {
    c(e, k::PORTRAIT_GET, o + 0xa8, &[W(out), W(u32::from(flag))]);
    out
}

pub fn set_portrait_id(e: &mut impl Env, o: u32, id: u16) {
    e.call(k::PORTRAIT_NEW, Local, &[]);
    if e.call(k::PORTRAIT_SET_ID, Local, &[W(u32::from(id))]).eax != 0 {
        e.call(k::PORTRAIT_GET, Local, &[Local, W(0)]);
        v(e, o, slot::SET_PORTRAIT, &[Local]);
    }
    poke16(e, o + 0xb8, id);
    e.call(k::VOID_RETURN, Local, &[]);
}

pub fn set_portrait(e: &mut impl Env, o: u32, resref: u32) {
    e.call(k::RESREF_ASSIGN, W(o + 0xa8), &[Local, Arg::Res(peek_res(e, resref))]);
    let r = v(e, o, slot::SET_PORTRAIT_RESREF, &[Local, W(1)]);
    c(e, k::VOID_RETURN_4, o, &[W(r)]);
}

pub fn replace_part_texture(e: &mut impl Env, o: u32, part: u8, a: u32, b: u32, d: u32) -> u32 {
    let anim = e.peek(o + 0x68);
    if anim == 0 { 0 } else { v(e, anim, anim_slot::REPLACE_PART_TEXTURE, &[W(u32::from(part)), W(a), W(b), W(d)]) }
}

pub fn replace_texture(e: &mut impl Env, o: u32, a: u32, b: u32, d: u32) -> u32 {
    let anim = e.peek(o + 0x68);
    if anim == 0 { 0 } else { v(e, anim, anim_slot::REPLACE_TEXTURE, &[W(a), W(b), W(d)]) }
}

pub fn get_server_object(e: &mut impl Env, o: u32) -> u32 {
    if e.peek(o + 0xf8) == 0 {
        if e.peek(o + 0xe4) != 0 {
            return 0;
        }
        if server_app(e) == 0 {
            return 0;
        }
        let id = e.peek(o + 4);
        let server = server_app(e);
        let server_id = c(e, k::CLIENT_TO_SERVER_ID, server, &[W(id)]);
        let server = server_app(e);
        let object = c(e, k::SERVER_OBJECT_BY_ID, server, &[W(server_id)]);
        if object != 0 {
            let s = v(e, object, 0x10, &[]);
            e.poke(o + 0xf8, s);
            if e.peek(o + 0xf8) != 0 {
                let s = e.peek(o + 0xf8);
                c(e, k::ATTACHMENT_FROM_CLIENT, s, &[W(o)]);
            }
        }
    }
    e.peek(o + 0xf8)
}

pub fn set_sound_source(e: &mut impl Env, o: u32, name: u32, value: u32) {
    if e.peek(o + 0xc8) != 0 {
        let old = e.peek(o + 0xc8);
        if old != 0 {
            v(e, old, slot::DELETE, &[W(1)]);
        }
    }
    let block = c(e, k::OPERATOR_NEW, 0, &[W(8)]);
    let source = if block != 0 { c(e, k::SOUND_SOURCE_NEW, block, &[W(name)]) } else { 0 };
    e.poke(o + 0xc8, source);
    e.poke(o + 0xd0, value);
}

pub fn set_model_d8(e: &mut impl Env, o: u32, on: u32, value: u32) {
    let model = v(e, o, slot::GET_MODEL, &[W(0xff), W(0)]);
    if model == 0 {
        return;
    }
    let app = client_app(e);
    let mode = c(e, k::CLIENT_MODE, app, &[]) as u8;
    if mode == 2 || on == 0 {
        v(e, model, 0xd8, &[W(0), W(0), W(0), W(0)]);
    } else {
        v(e, model, 0xd8, &[W(1), W(fld_fstp(value)), W(0), W(0)]);
    }
}

pub fn acid_flight_ms(e: &mut impl Env, o: u32, p: u32, fast: u32) -> u32 {
    let to = peek3(e, p).map(f32::from_bits);
    let from = peek3(e, o + 0x24).map(f32::from_bits);
    let distance = aur_math::magnitude(aur_math::sub(to, from));
    crate::vfx_ranges::acid_ms(distance, fast != 0)
}

pub fn message_send_state(e: &mut impl Env, o: u32, value: u32, other: u32) {
    if other != 0 {
        clear_all_actions(e, other);
    }
    let app = client_app(e);
    let message = c(e, k::GET_SWC_MESSAGE, app, &[]);
    let id = e.peek(o + 4);
    c(e, k::MESSAGE_SEND_STATE, message, &[W(id), W(value & 0xbfff_ffff)]);
}

/// CSWCObject::ClearAllActions (0x7f24c0): CServerExoApp::ClearAllActions of the server id of the object's id.
pub fn clear_all_actions(e: &mut impl Env, o: u32) {
    let server = server_app(e);
    let id = e.peek(o + 4);
    let server_id = c(e, k::CLIENT_TO_SERVER_ID, server, &[W(id)]);
    c(e, k::SERVER_CLEAR_ALL_ACTIONS, server, &[W(server_id)]);
}

pub fn server_clear_combat(e: &mut impl Env, o: u32) {
    let server = server_app(e);
    let id = e.peek(o + 4);
    let server_id = c(e, k::CLIENT_TO_SERVER_ID, server, &[W(id)]);
    c(e, k::SERVER_CLEAR_COMBAT, server, &[W(server_id)]);
}

pub fn set_feedback_info(e: &mut impl Env, o: u32, text: u32) {
    let given = exo_at(e, text);
    c(e, k::EXO_ASSIGN, o + 0xe8, &[Arg::Exo(given)]);
    e.poke(o + 0xf0, 5000);
}

pub fn feedback_info(e: &mut impl Env, o: u32, out: u32, time: u32) {
    let text = exo_at(e, o + 0xe8);
    c(e, k::EXO_ASSIGN, out, &[Arg::Exo(text)]);
    let t = e.peek(o + 0xf0);
    e.poke(time, t);
}

pub fn attachment_from_server_object(e: &mut impl Env, o: u32, server: u32) {
    e.poke(o + 0xf8, server);
}

/// CSWCObject::DetachFromServerObject (0x7f2630).
pub fn detach_from_server_object(e: &mut impl Env, o: u32) {
    e.poke(o + 0xf8, 0);
}

/// The text of the CExoString at `at` (its buffer pointer's bytes up to the NUL), read through the Env.
pub fn exo_at(e: &impl Env, at: u32) -> Vec<u8> {
    let p = e.peek(at);
    text_at(e, p)
}

/// The bytes at `p` up to a NUL (empty for a null pointer; at most 4096).
pub fn text_at(e: &impl Env, p: u32) -> Vec<u8> {
    let mut out = Vec::new();
    if p == 0 {
        return out;
    }
    for i in 0..4096u32 {
        let b = peek8(e, p + i);
        if b == 0 {
            break;
        }
        out.push(b);
    }
    out
}

/// The CRT's `_strnicmp` / `_stricmp` in the "C" locale: the bytes compared folded to lower case.
fn same_ignoring_case(a: &[u8], b: &[u8]) -> bool {
    a.eq_ignore_ascii_case(b)
}

pub fn queued_callback(e: &mut impl Env, o: u32, text: u32) {
    if peek16(e, o + 0x4a) == 0 {
        return;
    }
    let event = text_at(e, text);
    // _strnicmp(event, "DONE", 4): the first four bytes (fewer when the text is shorter, the NUL compared).
    let mut head = event.iter().copied().take(4).collect::<Vec<u8>>();
    if head.len() < 4 {
        head.push(0);
    }
    let done = b"DONE\0";
    if !same_ignoring_case(&head, &done[..head.len()]) {
        return;
    }
    let anim = e.peek(o + 0x68);
    let current = u32::from(peek16(e, o + 0x48));
    // The name comes back in a local CExoString (the slot answers its out argument); CStr hands sprintf its buffer
    // and the local is destroyed before the compare.
    let name = e.call(SLOT | anim_slot::ANIMATION_NAME, W(anim), &[Local, W(current)]).text;
    e.call(k::EXO_CSTR, Local, &[]);
    e.call(k::EXO_DESTROY, Local, &[]);
    let mut wanted = b"done".to_vec();
    wanted.extend_from_slice(&name);
    if same_ignoring_case(&event, &wanted) {
        let queued = peek16(e, o + 0x4a);
        poke16(e, o + 0x48, queued);
        poke16(e, o + 0x4a, 0);
    }
}

/// ( `(a, text, object)`): the animation event's callback (RegisterCallbacks' "*" handler):
/// QueuedCallback on the object.
pub fn queued_callback_thunk(e: &mut impl Env, _a: u32, text: u32, object: u32) {
    queued_callback(e, object, text);
}

pub fn animation_dialog(e: &mut impl Env, _o: u32, id: u16) -> u32 {
    let app = client_app(e);
    let gui = c(e, k::GET_IN_GAME_GUI, app, &[]);
    if c(e, k::IS_FIRE_FORGET_DIALOG, gui, &[W(u32::from(id))]) != 0 {
        return 1;
    }
    let app = client_app(e);
    let gui = c(e, k::GET_IN_GAME_GUI, app, &[]);
    u32::from(c(e, k::IS_LOOPING_DIALOG, gui, &[W(u32::from(id))]) != 0)
}

fn animation_column(e: &mut impl Env, o: u32, id: u32, column_global: u32) -> u32 {
    let mut id = id & 0xffff;
    let anim = e.peek(o + 0x68);
    if anim != 0 {
        id = v(e, anim, anim_slot::MAP_ANIMATION, &[W(id)]) & 0xffff;
    }
    let rules = e.peek(RULES);
    let tables = e.peek(rules + 0x130);
    let table = e.peek(tables + 0xcc);
    let column = e.peek(column_global);
    let a = e.call(k::GET_INT_ENTRY, W(table), &[W(id), W(column), Arg::Ptr(0)]);
    let value = a.out.first().copied().unwrap_or(0);
    u32::from(a.eax != 0 && value != 0)
}

pub fn animation_parry(e: &mut impl Env, o: u32, id: u16) -> u32 {
    animation_column(e, o, u32::from(id), PARRY_COLUMN)
}

pub fn animation_attack(e: &mut impl Env, o: u32, id: u16) -> u32 {
    animation_column(e, o, u32::from(id), ATTACK_COLUMN)
}

pub fn test_and_re_equip_weapons(e: &mut impl Env, o: u32, id: u16) {
    let hides = c(e, k::ANIMATION_HIDE_EQUIPPED, o, &[W(u32::from(id))]);
    let show = hides == 0;
    if v(e, o, slot::AS_CREATURE, &[]) == 0 {
        return;
    }
    let creature = v(e, o, slot::AS_CREATURE, &[]);
    if e.peek(creature + 0x3e4) == 0 || !show {
        return;
    }
    let app = client_app(e);
    let gui = c(e, k::GET_IN_GAME_GUI, app, &[]);
    if e.peek(gui + 0xcc) != 0 {
        return;
    }
    let creature = v(e, o, slot::AS_CREATURE, &[]);
    c(e, k::SHOW_EQUIPPED_ITEMS, creature, &[]);
}

pub fn add_fire_forget_animation(e: &mut impl Env, o: u32, id: u16, data: u32) {
    let id = u32::from(id);
    if v(e, o, slot::AS_CREATURE, &[]) != 0 {
        let creature = v(e, o, slot::AS_CREATURE, &[]);
        v(e, creature, slot::ADD_FIRE_FORGET, &[W(id), W(data)]);
        return;
    }
    for (cast, add) in [(slot::AS_DOOR, k::DOOR_ADD_FIRE_FORGET), (slot::AS_PLACEABLE, k::PLACEABLE_ADD_FIRE_FORGET), (slot::AS_TRIGGER, k::TRIGGER_ADD_FIRE_FORGET)] {
        if v(e, o, cast, &[]) != 0 {
            let object = v(e, o, cast, &[]);
            c(e, add, object, &[W(id), W(data), W(0)]);
            return;
        }
    }
    c(e, k::INSERT_FIRE_FORGET, o, &[W(id), W(500), W(1.0f32.to_bits()), W(data), W(0)]);
}

/// CSWCObject::RemoveAllFireForgetAnimations: RemoveTopFireForgetAnimation as many times as the table's
/// length.
pub fn remove_all_fire_forget_animations(e: &mut impl Env, o: u32) {
    let mut i = 0u32;
    while (i as i32) < i32::from(peek16(e, o + 0x5a)) {
        c(e, k::REMOVE_TOP_FIRE_FORGET, o, &[]);
        i += 1;
    }
}

pub fn take_anim_base(e: &mut impl Env, o: u32, other: u32) {
    if other == 0 {
        return;
    }
    if e.peek(o + 0x68) != 0 {
        let old = e.peek(o + 0x68);
        if old != 0 {
            v(e, old, slot::DELETE, &[W(1)]);
        }
    }
    if v(e, other, slot::AS_CREATURE, &[]) != 0 {
        let creature = v(e, other, slot::AS_CREATURE, &[]);
        c(e, k::CREATURE_SYNC_STATE, creature, &[]);
    }
    let anim = e.peek(other + 0x68);
    e.poke(o + 0x68, anim);
    let anim = e.peek(other + 0x68);
    let model = v(e, anim, anim_slot::GET_MODEL, &[W(0xff)]);
    v(e, model, 0x74, &[W(o)]);
    let anim = e.peek(other + 0x68);
    let model = v(e, anim, anim_slot::GET_MODEL, &[W(0xff)]);
    let kind = u32::from(peek8(e, o + 8));
    v(e, model, 0x7c, &[W(kind)]);
    e.poke(other + 0x68, 0);
}

/// The name SetEnvMap hands the anim base: the resref's text, or for "DEFAULT" the area's environment map ( of
/// the module's area, CopyToString of a copy of its 16 bytes; nothing without a module or an area). `None`: the
/// name came out empty.
fn env_map_name(e: &mut impl Env, resref: u32) -> Option<()> {
    let app = client_app(e);
    let module = c(e, k::GET_MODULE, app, &[]);
    let name = peek_res(e, resref);
    if e.call(k::RESREF_EQUALS, Arg::Res(name), &[Arg::Text(b"DEFAULT".to_vec())]).eax != 0 {
        let mut text = Vec::new();
        if module != 0 {
            let area = e.peek(module + 0x48);
            if area != 0 {
                let copy = peek_res(e, area + 0xbc);
                text = e.call(k::RESREF_TO_STRING, Arg::Res(copy), &[Local]).text;
            }
        }
        // _strlen of the local CExoString's buffer (a null buffer is 0 long).
        if text.is_empty() {
            return None;
        }
    } else {
        e.call(k::RESREF_TO_STRING, Arg::Res(name), &[Local]);
    }
    e.call(k::RESREF_FROM_STRING, Local, &[Local]);
    Some(())
}

pub fn set_env_map(e: &mut impl Env, o: u32, a: u32, b: u32, resref: u32) -> u32 {
    e.call(k::EXO_EMPTY, Local, &[]);
    let anim = e.peek(o + 0x68);
    if anim == 0 {
        e.call(k::EXO_DESTROY, Local, &[]);
        return 0;
    }
    if env_map_name(e, resref).is_none() {
        e.call(k::EXO_DESTROY, Local, &[]);
        return 0;
    }
    let anim = e.peek(o + 0x68);
    let r = v(e, anim, anim_slot::SET_ENV_MAP, &[W(a), W(b), Local]);
    e.call(k::EXO_DESTROY, Local, &[]);
    r
}

pub fn set_part_env_map(e: &mut impl Env, o: u32, part: u8, a: u32, b: u32, resref: u32) -> u32 {
    e.call(k::EXO_EMPTY, Local, &[]);
    let anim = e.peek(o + 0x68);
    if anim == 0 {
        e.call(k::EXO_DESTROY, Local, &[]);
        return 0;
    }
    if env_map_name(e, resref).is_none() {
        e.call(k::EXO_DESTROY, Local, &[]);
        return 0;
    }
    let anim = e.peek(o + 0x68);
    let r = v(e, anim, anim_slot::SET_PART_ENV_MAP, &[W(u32::from(part)), W(a), W(b), Local]);
    e.call(k::EXO_DESTROY, Local, &[]);
    r
}

#[allow(clippy::too_many_arguments)]
pub fn add_visual_effect(e: &mut impl Env, o: u32, id: u16, a: u32, b: u32, d: u32, f: u8, g: u8, p: u32) -> u32 {
    if id == 0x3fc && v(e, o, slot::HAS_VISUAL_EFFECT, &[W(0x3fc)]) != 0 {
        return 1;
    }
    let block = c(e, k::OPERATOR_NEW, 0, &[W(0xfc)]);
    let effect = if block != 0 { c(e, k::EFFECT_NEW, block, &[]) } else { 0 };
    if effect == 0 {
        return 0;
    }
    let at = peek3(e, p);
    let own = e.peek(o + 4);
    let loaded = c(e, k::EFFECT_LOAD, effect, &[W(u32::from(id)), W(a), W(own), W(b), W(d), W(u32::from(f)), W(u32::from(g)), W(at[0]), W(at[1]), W(at[2])]);
    if loaded == 0 {
        c(e, k::EFFECT_DESTROY, effect, &[]);
        c(e, k::OPERATOR_DELETE, 0, &[W(effect)]);
        return 0;
    }
    c(e, k::LIST_ADD_TAIL, o + 0x6c, &[W(effect)]);
    c(e, k::EFFECT_START, effect, &[]);
    c(e, k::EFFECT_SHOW, effect, &[W(0)]);
    c(e, k::EFFECT_DETACH, effect, &[]);
    let class = c(e, k::EFFECT_CLASS, effect, &[]) & 0xff;
    v(e, o, slot::ACTIVATE_HARD_CODED, &[W(class)]);
    1
}

pub fn update_visual_effects_list(e: &mut impl Env, o: u32) {
    let list = o + 0x6c;
    let mut position = c(e, k::LIST_GET_HEAD, list, &[]);
    let mut effect = c(e, k::LIST_GET_AT_HEAD, list, &[]);
    while effect != 0 {
        let w44 = e.peek(o + 0x44);
        c(e, k::EFFECT_CLEAR_STEP, effect, &[W(w44)]);
        let class = c(e, k::EFFECT_CLASS, effect, &[]) & 0xff;
        v(e, o, slot::ACTIVATE_HARD_CODED, &[W(class)]);
        if c(e, k::EFFECT_IS_DONE, effect, &[]) != 0 {
            if peek8(e, effect + 0xc8) == 0 {
                c(e, k::DETACH_MATCHING_CLASS, o, &[W(effect)]);
                let class = c(e, k::EFFECT_CLASS, effect, &[]) & 0xff;
                v(e, o, slot::ACTIVATE_HARD_CODED, &[W(class)]);
            }
            let a = e.call(k::LIST_GET_NEXT, W(list), &[Arg::Ptr(position)]);
            let next_position = a.out.first().copied().unwrap_or(position);
            let next = a.eax;
            c(e, k::LIST_REMOVE, list, &[W(position)]);
            c(e, k::EFFECT_UNLOAD, effect, &[]);
            c(e, k::EFFECT_DESTROY, effect, &[]);
            c(e, k::OPERATOR_DELETE, 0, &[W(effect)]);
            effect = next;
            position = next_position;
        } else {
            let a = e.call(k::LIST_GET_NEXT, W(list), &[Arg::Ptr(position)]);
            position = a.out.first().copied().unwrap_or(position);
            effect = a.eax;
        }
    }
}

/// CSWCObject::KillAllVisualEffects: until the list is empty, its head taken off and
/// when it held an effect, the destructor and the free.
pub fn kill_all_visual_effects(e: &mut impl Env, o: u32) {
    let list = o + 0x6c;
    while c(e, k::LIST_IS_EMPTY, list, &[]) == 0 {
        let effect = c(e, k::LIST_REMOVE_HEAD, list, &[]);
        if effect != 0 {
            c(e, k::EFFECT_APPLY_STEP, effect, &[]);
            c(e, k::EFFECT_DESTROY, effect, &[]);
            c(e, k::OPERATOR_DELETE, 0, &[W(effect)]);
        }
    }
}

/// CSWCClientExoApp::GetModuleCamera and GetSWGuiManager, the callees GetReticlePoint adds.
pub const GET_MODULE_CAMERA: u32 = 0x0073_f490;
pub const GET_SWGUI_MANAGER: u32 = 0x0073_fea0;

pub fn get_reticle_point(e: &mut impl Env, o: u32, p: u32) -> u32 {
    let mut result = 0u32;
    let anim = e.peek(o + 0x68);
    if anim == 0 {
        return 0;
    }
    let mut hook = 0;
    let model = v(e, anim, anim_slot::GET_MODEL, &[W(0xff)]);
    if model != 0 {
        hook = v(e, model, 0x10c, &[Arg::Text(b"lookathook".to_vec())]);
        if hook != 0 {
            // The node's writes its position through p (and a quaternion into a local).
            let at = e.call(SLOT | 0xc, W(hook), &[W(p), Local]).out;
            for i in 0..3 {
                e.poke(p + 4 * i as u32, at.get(i).copied().unwrap_or(0));
            }
            let app = client_app(e);
            let camera = c(e, GET_MODULE_CAMERA, app, &[]);
            let q = e.call(SLOT | 0x24, W(camera), &[Local]).out;
            let q: [f32; 4] = std::array::from_fn(|i| f32::from_bits(q.get(i).copied().unwrap_or(0)));
            let z = crate::animbase::zdir(q);
            let dir = [-z[0], -z[1], -z[2]];
            let point = peek3(e, p).map(f32::from_bits);
            let ahead = f64::from(aur_math::dot(point, dir));
            let eye = e.call(SLOT | 0x20, W(camera), &[Local]).out;
            let eye: [f32; 3] = std::array::from_fn(|i| f32::from_bits(eye.get(i).copied().unwrap_or(0)));
            let behind = f64::from(aur_math::dot(eye, dir));
            result = if behind < ahead { 1 } else { 2 };
            let at = peek3(e, p);
            let screen = e.call(SLOT | 0x28, W(camera), &[Local, W(at[0]), W(at[1]), W(at[2]), W(1)]).out;
            for i in 0..3 {
                e.poke(p + 4 * i as u32, screen.get(i).copied().unwrap_or(0));
            }
            let app = client_app(e);
            let gui = c(e, GET_SWGUI_MANAGER, app, &[]);
            let width = f64::from(peek16(e, gui + 0x6c) as i16);
            let x = (width * f64::from(f32::from_bits(e.peek(p)))) as f32;
            e.poke(p, x.to_bits());
            let app = client_app(e);
            let gui = c(e, GET_SWGUI_MANAGER, app, &[]);
            let height = f64::from(peek16(e, gui + 0x6e) as i16);
            let y = (height * f64::from(f32::from_bits(e.peek(p + 4)))) as f32;
            e.poke(p + 4, y.to_bits());
        }
    }
    if hook == 0 {
        result = v(e, anim, 0xdc, &[W(p)]) & 0xff;
    }
    result
}

/// The callees SetAnimation adds.
pub mod anim_callee {
    pub const GET_SERVER_CREATURE: u32 = 0x0077_d800;
    pub const PLAY_OUT_OF_PLACE: u32 = 0x007e_f730;
    pub const RESET_FIDGET: u32 = 0x0077_4b40;
    pub const HIDE_EQUIPPED_ITEMS: u32 = 0x0077_3a10;
    pub const GET_PAUSE_READY: u32 = 0x0077_59b0;
    pub const ANIMATION_LOOPING: u32 = 0x007e_f500;
    pub const SET_LOOPING: u32 = 0x007e_d950;
    pub const ABORT_FIRE_FORGET: u32 = 0x007f_0300;
    pub const GET_INT_NAMED: u32 = 0x0071_bcf0;
    pub const GET_STRING_NAMED: u32 = 0x0071_b1d0;
    pub const AREA_FIRE_AND_FORGET: u32 = 0x007a_7ac0;
    pub const ATTACK_DATA_NEW: u32 = 0x0076_4320;
    pub const ANIMATION_LENGTH: u32 = 0x007e_d910;
    pub const ANIMATION_STATIONARY: u32 = 0x007e_f2c0;
    pub const FACE_TARGET_STEP: u32 = 0x0076_7a80;
    pub const TEST_AND_RE_EQUIP: u32 = 0x007e_eee0;
    pub const RESREF_NEW: u32 = 0x0071_07f0;
    pub const EXO_ASSIGN_TEXT: u32 = 0x0073_38d0;
}

/// The looping animations SetAnimation stops on the anim base's overlay layer ( `(id, 0)`) when the object shows
/// one, in the game's order; with the third argument 1 the new number is just taken.
pub const OVERLAY_LOOPS: [u16; 8] = [0x272e, 0x27ab, 0x2736, 0x27aa, 0x2737, 0x2738, 0x2739, 0x273a];

/// x87 `fistp dword` with the control word set to chop: the 32-bit integer (0x80000000, the integer indefinite, for
/// NaN and anything outside the range).
pub fn fistp32(x: f64) -> u32 {
    if x.is_nan() || !(-2_147_483_648.0..2_147_483_648.0).contains(&x) { 0x8000_0000 } else { x.trunc() as i32 as u32 }
}


/// - Nothing while the conversation's GUI hold and the object's are both up, without an anim base, or for
/// a number its anim base lacks (0).
/// - A creature's idle timer restarted for anything but the pause; its items hidden
/// (HideEquippedItems with two blank resrefs) for an animation that hides them, else TestAndReEquipweapons.
/// - : the walk (0x2712) for the run (0x2714), else the pause. A creature changing animation whose is set
/// has.
pub fn set_animation(e: &mut impl Env, o: u32, id_arg: u32, keep: u32) -> u32 {
    use anim_callee as a;
    let id = id_arg & 0xffff;
    // The dead creature's gate.
    if server_app(e) != 0 && v(e, o, slot::AS_CREATURE, &[]) != 0 {
        let creature = v(e, o, slot::AS_CREATURE, &[]);
        let server = c(e, a::GET_SERVER_CREATURE, creature, &[]);
        let dead = if server == 0 || v(e, server, 0x94, &[]) != 0 {
            true
        } else if e.peek(server + 0x11ac) != 0 {
            (v(e, server, 0x9c, &[W(0)]) as u16 as i16) <= 0
        } else {
            false
        };
        if dead && id != 0x2716 && id != 0x2718 && id != 0x27ac {
            return 0;
        }
    }
    let app = client_app(e);
    let gui = c(e, k::GET_IN_GAME_GUI, app, &[]);
    if e.peek(gui + 0xd8) != 0 && e.peek(o + 0x54) != 0 {
        return 0;
    }
    if e.peek(o + 0x68) == 0 {
        return 0;
    }
    let anim = e.peek(o + 0x68);
    if v(e, anim, 0x50, &[W(id)]) == 0 {
        return 0;
    }
    let mut no_blend = false;
    if e.peek(o + 0x50) != 0 {
        e.poke(o + 0x50, 0);
        let position = peek3(e, o + 0x24);
        let orientation = peek3(e, o + 0x30);
        let anim = e.peek(o + 0x68);
        v(e, anim, anim_slot::SET_POSITION, &[Arg::V3(position)]);
        let anim = e.peek(o + 0x68);
        v(e, anim, anim_slot::SET_ORIENTATION, &[Arg::V3(orientation)]);
        let anim = e.peek(o + 0x68);
        v(e, anim, 0x6c, &[W(0)]);
        let anim = e.peek(o + 0x68);
        v(e, anim, 0x70, &[W(0)]);
        no_blend = true;
    }
    if c(e, a::PLAY_OUT_OF_PLACE, o, &[W(id)]) != 0 {
        e.poke(o + 0x50, 1);
        let anim = e.peek(o + 0x68);
        v(e, anim, anim_slot::SET_POSITION, &[Arg::V3([0, 0, 0])]);
        let anim = e.peek(o + 0x68);
        v(e, anim, 0x60, &[Arg::Q4([1.0f32.to_bits(), 0, 0, 0])]);
        let anim = e.peek(o + 0x68);
        v(e, anim, 0x6c, &[W(1)]);
        let anim = e.peek(o + 0x68);
        v(e, anim, 0x70, &[W(1)]);
        no_blend = true;
        e.poke(o + 0x54, 1);
    }
    if v(e, o, slot::AS_CREATURE, &[]) != 0 {
        if id != 10000 {
            let creature = v(e, o, slot::AS_CREATURE, &[]);
            c(e, a::RESET_FIDGET, creature, &[]);
        }
        if c(e, k::ANIMATION_HIDE_EQUIPPED, o, &[W(id)]) != 0 {
            e.call(a::RESREF_NEW, Local, &[]);
            e.call(a::RESREF_NEW, Local, &[]);
            let creature = v(e, o, slot::AS_CREATURE, &[]);
            c(e, a::HIDE_EQUIPPED_ITEMS, creature, &[Local, Local]);
        } else {
            let current = u32::from(peek16(e, o + 0x48));
            c(e, a::TEST_AND_RE_EQUIP, o, &[W(current), W(id)]);
        }
    }
    for overlay in OVERLAY_LOOPS {
        if peek16(e, o + 0x58) == overlay {
            let anim = e.peek(o + 0x68);
            v(e, anim, 0x44, &[W(u32::from(overlay)), W(0)]);
            if keep == 1 {
                poke16(e, o + 0x58, id as u16);
                poke16(e, o + 0x48, id as u16);
                return 1;
            }
        }
    }
    let pause_ready = if v(e, o, slot::AS_CREATURE, &[]) != 0 {
        let creature = v(e, o, slot::AS_CREATURE, &[]);
        c(e, a::GET_PAUSE_READY, creature, &[])
    } else {
        10000
    };
    if c(e, a::ANIMATION_LOOPING, o, &[W(id)]) != 0 {
        if id != u32::from(peek16(e, o + 0x58)) {
            let was = u32::from(peek16(e, o + 0x58));
            if (id == 0 && was == 1) || (id == 1 && was == 0) {
                c(e, a::SET_LOOPING, o, &[W(id)]);
                return 1;
            }
            let mut i = 0i32;
            while i < i32::from(peek16(e, o + 0x5a)) {
                c(e, k::REMOVE_TOP_FIRE_FORGET, o, &[]);
                i += 1;
            }
            let (first, next) = transition(e, o, id, pause_ready);
            if first == pause_ready {
                c(e, a::SET_LOOPING, o, &[W(id)]);
            } else if next == pause_ready {
                if c(e, a::ANIMATION_LOOPING, o, &[W(id)]) != 0 {
                    c(e, a::SET_LOOPING, o, &[W(id)]);
                } else {
                    c(e, a::SET_LOOPING, o, &[W(10000)]);
                }
                v(e, o, slot::ADD_FIRE_FORGET, &[W(first & 0xffff), W(0)]);
            } else {
                let block = c(e, k::OPERATOR_NEW, 0, &[W(0x48)]);
                let data = if block != 0 { c(e, a::ATTACK_DATA_NEW, block, &[]) } else { 0 };
                poke8(e, data, 5);
                poke16(e, data + 0x1a, next as u16);
                let length = f32::from_bits(fld_fstp(e.call(a::ANIMATION_LENGTH, W(o), &[W(first & 0xffff)]).st0.to_bits()));
                poke16(e, data + 0x18, fistp32(f64::from(length)) as u16);
                let speed = fld_fstp(e.peek(o + 0x4c));
                e.poke(data + 0x44, speed);
                v(e, o, slot::ADD_FIRE_FORGET, &[W(first & 0xffff), W(data)]);
                c(e, a::SET_LOOPING, o, &[W(id)]);
            }
        }
        let current = u32::from(peek16(e, o + 0x48));
        if c(e, a::ANIMATION_LOOPING, o, &[W(current)]) == 0 {
            let current = u32::from(peek16(e, o + 0x48));
            if c(e, a::ANIMATION_STATIONARY, o, &[W(current)]) == 1 && (e.peek(o + 0x64) as i32) > 0 {
                return 1;
            }
        }
    }
    poke16(e, o + 0xba, if id == 0x2714 { 0x2712 } else { 0x2710 });
    if u32::from(peek16(e, o + 0x48)) != id && v(e, o, slot::AS_CREATURE, &[]) != 0 {
        let creature = v(e, o, slot::AS_CREATURE, &[]);
        if e.peek(creature + 0x2e4) != 0 {
            let creature = v(e, o, slot::AS_CREATURE, &[]);
            c(e, a::FACE_TARGET_STEP, creature, &[W(0)]);
        }
    }
    let mut phase = 0u32;
    let anim = e.peek(o + 0x68);
    let current = u32::from(peek16(e, o + 0x48));
    // The answers come back in st0 (a signalling NaN is loaded quiet).
    let st0 = |a: Answer| f32::from_bits(fld_fstp(a.st0.to_bits()));
    let old_length = st0(e.call(SLOT | 0x38, W(anim), &[W(current)]));
    if old_length != 0.0 && u32::from(peek16(e, o + 0x48)) != id {
        let anim = e.peek(o + 0x68);
        let current = u32::from(peek16(e, o + 0x48));
        let time = st0(e.call(SLOT | 0x3c, W(anim), &[W(current)]));
        // fld dword time; fdiv dword old_length; fstp dword (both already stored from st0, so quiet).
        let ratio = f32::from_bits(fld_fdiv(time.to_bits(), old_length.to_bits()));
        let anim = e.peek(o + 0x68);
        let new_length = st0(e.call(SLOT | 0x38, W(anim), &[W(id)]));
        // The new length in st0 (the call's answer); fmul dword ratio; fstp dword.
        let scaled = f32::from_bits(fld_fmul(new_length.to_bits(), ratio.to_bits()));
        phase = ((f64::from(scaled) / 1000.0) as f32).to_bits();
    }
    poke16(e, o + 0x48, id as u16);
    let speed = fld_fstp(e.peek(o + 0x4c));
    let anim = e.peek(o + 0x68);
    v(e, anim, 0x54, &[W(id), W(speed), W(if no_blend { 2 } else { 0 }), W(phase)])
}

/// SetAnimation's transition between two loops: (`first`, `next`) from the pause-ready animation, by the new number
/// and the old loop, in the game's order (later tests override earlier ones). The deaths abort the queue
/// (AbortFireForgetAnimation(1)) and play the appearance's DeathVFX.
fn transition(e: &mut impl Env, o: u32, id: u32, pause_ready: u32) -> (u32, u32) {
    use anim_callee as a;
    let mut first = pause_ready;
    let mut next = pause_ready;
    if id == 0x2791 {
        first = 0x2791;
    }
    if id == 0x2792 {
        first = 0x2792;
    }
    if id == 0x2730 || id == 0x2731 {
        first = 0x27fd;
    }
    if loop_of(e, o) == 0x2730 || loop_of(e, o) == 0x2731 {
        first = 0x27fe;
    }
    if id == 0x2726 {
        first = if u32::from(peek16(e, o + 0x48)) == 0x2742 { 0x150 } else { 0x151 };
    }
    if loop_of(e, o) == 0x2726 {
        first = if id == 0x2742 { 0x14e } else { 0x14f };
    }
    if !matches!(id, 0x277a..=0x277c | 0x277e..=0x2784) {
        if id == 0x275b {
            first = 0x138;
        }
        if loop_of(e, o) == 0x275b {
            first = 0x139;
        }
        if id == 0x275a {
            first = 0x13a;
        }
        if loop_of(e, o) == 0x275a {
            first = 0x13b;
        }
        if id == 0x2759 {
            first = 0x13b;
        }
        if loop_of(e, o) == 0x2759 {
            first = 0x13a;
        }
    }
    if id == 0x279b {
        first = 0x55;
    }
    if loop_of(e, o) == 0x279b {
        first = 0x56;
    }
    if id == 0x28b2 {
        first = 0x1c8;
    }
    if matches!(id, 0x28b8..=0x28bc) {
        first = 0x14;
    }
    if id == 0x2905 {
        first = 0x22f;
    }
    if id == 0x2758 {
        let kind = peek8(e, o + 8);
        if kind == TYPE_PLACEABLE {
            first = 0x132;
        } else if kind == TYPE_DOOR {
            first = 0x149;
        }
    }
    if loop_of(e, o) == 0x2716 {
        first = 0x27ef;
    }
    if loop_of(e, o) == 0x2718 {
        first = 0x27f0;
    }
    if loop_of(e, o) == 0x2715 {
        first = 0x27ef;
        if id == 0x2716 {
            first = 0x27ed;
        }
    }
    if loop_of(e, o) == 0x2717 {
        first = 0x27f0;
        if id == 0x2718 {
            first = 0x27ee;
        }
    }
    if id == 0x2715 {
        first = 0x27eb;
    }
    if id == 0x2717 {
        first = 0x27ec;
    }
    if id == 0x2716 {
        c(e, a::ABORT_FIRE_FORGET, o, &[W(1)]);
        first = 0x27ed;
        next = pause_ready;
    }
    if id == 0x2718 {
        c(e, a::ABORT_FIRE_FORGET, o, &[W(1)]);
        first = 0x27ee;
        next = pause_ready;
    }
    if (id == 0x2716 || id == 0x2718) && v(e, o, slot::AS_CREATURE, &[]) != 0 {
        death_effect(e, o);
    }
    if loop_of(e, o) == 0x28a2 {
        first = pause_ready;
    }
    if loop_of(e, o) == 0x2785 || loop_of(e, o) == 0x28a0 {
        c(e, a::ABORT_FIRE_FORGET, o, &[W(1)]);
        (first, next) = if humanoid(e, o) { (0x55, 0x56) } else { (0x110, 0x111) };
    }
    if id == 0x27ac {
        if loop_of(e, o) == 0x279b {
            if humanoid(e, o) {
                first = 0x176;
            } else {
                first = pause_ready;
            }
            next = pause_ready;
        } else if humanoid(e, o) {
            first = 0x55;
            next = 0x176;
        } else {
            first = 0x110;
            next = pause_ready;
        }
    }
    if loop_of(e, o) == 0x27ac {
        first = if humanoid(e, o) { 0x56 } else { 0x111 };
        next = pause_ready;
    }
    if id == 0x27b3 || id == 0x27b4 {
        first = 0x17f;
    }
    if loop_of(e, o) == 0x27b3 || loop_of(e, o) == 0x27b4 {
        if id == 0x2716 {
            first = 0x50;
        } else if id != 0x27b3 && id != 0x27b4 {
            first = 0x281f;
        }
    }
    (first, next)
}

/// The loop an object shows.
fn loop_of(e: &impl Env, o: u32) -> u32 {
    u32::from(peek16(e, o + 0x58))
}

/// GetProperty0x68's : the anim base plays the full (humanoid) set.
fn humanoid(e: &impl Env, o: u32) -> bool {
    peek8(e, e.peek(o + 0x68) + 0xc6) == 1
}

fn death_effect(e: &mut impl Env, o: u32) {
    use anim_callee as a;
    e.call(k::EXO_FROM_TEXT, Local, &[Arg::Text(b"DeathVFX".to_vec())]);
    let creature = v(e, o, slot::AS_CREATURE, &[]);
    let row = u32::from(peek16(e, e.peek(creature + 0x224) + 0x18));
    let appearance = e.peek(e.peek(e.peek(RULES) + 0x130) + 0x10);
    let found = e.call(a::GET_INT_NAMED, W(appearance), &[W(row), Arg::Exo(b"DeathVFX".to_vec()), Local]);
    let effect = found.out.first().copied().unwrap_or(0);
    e.call(k::EXO_DESTROY, Local, &[]);
    if found.eax == 0 {
        return;
    }
    e.call(k::EXO_EMPTY, Local, &[]);
    let model = v(e, o, slot::GET_MODEL, &[W(0xff), W(0)]);
    e.call(k::EXO_FROM_TEXT, Local, &[Arg::Text(b"DeathVFXNode".to_vec())]);
    let creature = v(e, o, slot::AS_CREATURE, &[]);
    let row = u32::from(peek16(e, e.peek(creature + 0x224) + 0x18));
    let appearance = e.peek(e.peek(e.peek(RULES) + 0x130) + 0x10);
    let cell = e.call(a::GET_STRING_NAMED, W(appearance), &[W(row), Arg::Exo(b"DeathVFXNode".to_vec()), Local]);
    let mut node = cell.text.clone();
    e.call(k::EXO_DESTROY, Local, &[]);
    if cell.eax == 0 {
        e.call(a::EXO_ASSIGN_TEXT, Local, &[Arg::Text(b"impact".to_vec())]);
        node = b"impact".to_vec();
    }
    if model != 0 {
        e.call(k::EXO_CSTR, Local, &[]);
        let at = e.call(SLOT | 0x98, W(model), &[Arg::Text(node), Local, Local]);
        let mut place = [0u32; 3];
        if at.eax == 0 {
            let position = peek3(e, o + 0x24);
            for (i, lift) in [0.0f32, 0.0, 1.0].iter().enumerate() {
                place[i] = fld_fadd(lift.to_bits(), position[i]);
            }
        } else {
            for (i, w) in place.iter_mut().enumerate() {
                *w = at.out.get(i).copied().unwrap_or(0);
            }
        }
        if e.peek(o + 0x20) != 0 {
            let area = e.peek(o + 0x20);
            c(e, a::AREA_FIRE_AND_FORGET, area, &[W(effect & 0xffff), W(place[0]), W(place[1]), W(place[2])]);
        }
    }
    e.call(k::EXO_DESTROY, Local, &[]);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A test Env: memory as a map of dwords, every call logged and answered by a closure.
    pub struct Mem {
        pub words: HashMap<u32, u32>,
        pub calls: Vec<(u32, Arg, Vec<Arg>)>,
        pub answer: Box<dyn FnMut(u32, &Arg, &[Arg]) -> Answer>,
    }

    impl Mem {
        pub fn new() -> Mem {
            Mem { words: HashMap::new(), calls: Vec::new(), answer: Box::new(|_, _, _| Answer::default()) }
        }
    }

    impl Env for Mem {
        fn call(&mut self, callee: u32, this: Arg, args: &[Arg]) -> Answer {
            let a = (self.answer)(callee, &this, args);
            self.calls.push((callee, this, args.to_vec()));
            a
        }
        fn peek(&self, address: u32) -> u32 {
            *self.words.get(&address).unwrap_or(&0)
        }
        fn poke(&mut self, address: u32, value: u32) {
            self.words.insert(address, value);
        }
    }


    #[test]
    fn the_x87_keeps_the_quiet_nan_or_the_larger_significand() {
        // From the x87's rules (Intel's table 4-7) with `a` loaded by fld: a quiet `a` against a signalling `b` keeps
        // `a`; a signalling `a` is quiet once loaded, so against a quiet `b` the larger significand wins (the register's
        // on a tie): 0x7f80_0001 loads as 0x7fc0_0001, larger than 0x7fc0_0000. Two QNaNs: the larger significand.
        assert_eq!(x87_add_f32(0x7fc0_0000, 0x7f80_0001), 0x7fc0_0000);
        assert_eq!(x87_add_f32(0x7f80_0001, 0x7fc0_0000), 0x7fc0_0001);
        assert_eq!(x87_add_f32(0x7f80_0001, 0x7fc0_0005), 0x7fc0_0005);
        assert_eq!(x87_add_f32(0x7f80_0005, 0x7f80_0001), 0x7fc0_0005);
        assert_eq!(x87_add_f32(0xff80_0001, 0x7f80_0001), 0xffc0_0001);
        assert_eq!(x87_add_f32(0x7fc0_0000, 0x7fc0_0005), 0x7fc0_0005);
        assert_eq!(x87_add_f32(0x7fc0_0005, 0x7fc0_0005), 0x7fc0_0005);
        assert_eq!(x87_add_f32(0x7f80_0003, 0x3f80_0000), 0x7fc0_0003);
        assert_eq!(x87_add_f32(0x3f80_0000, 0x7f80_0003), 0x7fc0_0003);
        // An infinity less itself: the real indefinite, whatever the compiler folds (black_box keeps it at run time).
        assert_eq!(x87_add_f32(0x7f80_0000, 0xff80_0000), 0xffc0_0000);
        assert_eq!(x87_add_f32(std::hint::black_box(0xff80_0000), std::hint::black_box(0x7f80_0000)), 0xffc0_0000);
        assert_eq!(x87_add_f32(1.5f32.to_bits(), 2.25f32.to_bits()), 3.75f32.to_bits());
        // The quotient and product SetAnimation's phase takes (fld_fdiv, fld_fmul): 0 / 0 and inf * 0 the indefinite.
        // Uses local fld_fdiv, fld_fmul helpers.
        assert_eq!(fld_fdiv(0, 0), 0xffc0_0000);
        assert_eq!(fld_fdiv(0x7f80_0000, 0x7f80_0000), 0xffc0_0000);
        assert_eq!(fld_fmul(0x7f80_0000, 0), 0xffc0_0000);
        assert_eq!(fld_fdiv(3f32.to_bits(), 2f32.to_bits()), 1.5f32.to_bits());
        assert_eq!(fld_fdiv(0x7fc0_0002, 0x7fc0_0001), 0x7fc0_0002);
    }

    #[test]
    fn a_quiet_nan_stays_and_a_signalling_one_is_quieted() {
        assert_eq!(fld_fstp(0x7f80_0001), 0x7fc0_0001);
        assert_eq!(fld_fstp(0xffc0_0000), 0xffc0_0000);
        assert_eq!(fld_fstp(0x7f80_0000), 0x7f80_0000);
        assert_eq!(fld_fstp(1.5f32.to_bits()), 1.5f32.to_bits());
    }

    #[test]
    fn the_queued_animation_becomes_current_on_its_done_event() {
        let mut m = Mem::new();
        let o = 0x1000;
        m.poke(o + 0x48, 0x0005_2711);
        m.poke(o + 0x68, 0x3000);
        // "DONEready" at 0x4000.
        for (i, ch) in b"DONEready\0\0\0".chunks(4).enumerate() {
            m.poke(0x4000 + 4 * i as u32, u32::from_le_bytes(ch.try_into().unwrap()));
        }
        m.answer = Box::new(|_, _, _| Answer { text: b"READY".to_vec(), ..Answer::default() });
        queued_callback(&mut m, o, 0x4000);
        assert_eq!(m.peek(o + 0x48), 5);
        assert_eq!(m.calls[0], (SLOT | 0x40, W(0x3000), vec![Local, W(0x2711)]));
        // Another text: the queue stays.
        m.poke(o + 0x48, 0x0005_2711);
        m.answer = Box::new(|_, _, _| Answer { text: b"walk".to_vec(), ..Answer::default() });
        queued_callback(&mut m, o, 0x4000);
        assert_eq!(m.peek(o + 0x48), 0x0005_2711);
    }

    #[test]
    fn add_fire_forget_goes_to_the_objects_own_kind() {
        let mut m = Mem::new();
        let o = 0x1000;
        // Not a creature or a door; a placeable at 0x5000.
        m.answer = Box::new(|callee, _, _| Answer { eax: if callee == SLOT | slot::AS_PLACEABLE { 0x5000 } else { 0 }, ..Answer::default() });
        add_fire_forget_animation(&mut m, o, 0x2742, 7);
        let names: Vec<u32> = m.calls.iter().map(|c| c.0).collect();
        assert_eq!(names, [SLOT | 0x2c, SLOT | 0x14, SLOT | 0x4c, SLOT | 0x4c, k::PLACEABLE_ADD_FIRE_FORGET]);
        assert_eq!(m.calls[4].1, W(0x5000));
        // Nothing of those: the object's own table.
        m.calls.clear();
        m.answer = Box::new(|_, _, _| Answer::default());
        add_fire_forget_animation(&mut m, o, 0x2742, 7);
        assert_eq!(m.calls.last().unwrap().2, vec![W(0x2742), W(500), W(0x3f80_0000), W(7), W(0)]);
    }
}
