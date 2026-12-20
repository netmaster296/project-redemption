use crate::client_object_more::{APP_MANAGER, Arg, Env, RULES, SLOT, c, exo_at, peek3, peek8, peek16, poke8, poke16, v};
use crate::creature_equip::{Block, get_equipped_item_id};

use Arg::{Local, W};

/// The item block's size (CSWCMessage::CreateItem's operator new).
pub const SIZE: u32 = 0x1a8;
/// The CSWCObject inside the item.
pub const OBJECT: u32 = 0x10;
/// The vtables the constructor stores: CSWCItem's (the CSWItem part) and its CSWCObject one.
pub const ITEM_VTABLE: u32 = 0x009a_2748;
pub const OBJECT_VTABLE: u32 = 0x009a_25fc;
/// The global and the two position functions test (the ground's slope followed).
pub const GROUND_GLOBAL: u32 = 0x00a7_ffd8;
/// The hit checks' global virtual method sets to 1 around when the slope is not followed.
pub const HIT_GLOBAL: u32 = 0x00a7_3274;
/// The sound object (CExoSound *).
pub const SOUND: u32 = 0x00a1_b494;
/// The talk table (CTlkTable *) and the byte GetName hands it.
pub const TLK: u32 = 0x00a1_b4b0;
pub const TLK_FLAG: u32 = 0x0099_c4a2;
/// The byte CGameObjectArray::Delete's answer is compared with.
pub const DELETE_OK: u32 = 0x0099_447f;
/// The item type byte (CTwoDimArrays' 6).
pub const TYPE_ITEM_GLOBAL: u32 = 0x0099_4475;

pub mod callee {
    pub const CSWITEM_NEW: u32 = 0x006d_6da0;
    pub const OBJECT_NEW: u32 = 0x007e_d050;
    pub const RESREF_NEW: u32 = 0x0071_07f0;
    pub const GET_WORLD_TIMER: u32 = 0x0073_f3b0;
    pub const GET_WORLD_TIME: u32 = 0x0051_ad20;
    pub const SUBTRACT_WORLD_TIMES: u32 = 0x0051_af60;
    pub const FADE_OBJECT: u32 = 0x007f_12d0;
    pub const GET_AI_MASTER: u32 = 0x0073_f790;
    pub const AI_LIST_REMOVE: u32 = 0x007a_21d0;
    pub const AI_MASTER_REMOVE: u32 = 0x007a_2540;
    pub const AI_MASTER_ADD: u32 = 0x007a_2510;
    pub const GET_OBJECT_ARRAY: u32 = 0x0073_f4b0;
    pub const OBJECT_ARRAY_DELETE: u32 = 0x0053_ded0;
    pub const ANIM_BASE_NEW: u32 = 0x0085_f7e0;
    pub const GET_SERVER_CREATURE: u32 = 0x0077_d800;
    pub const GET_BASE_ITEM: u32 = 0x006d_5200;
    pub const RESREF_ASSIGN_TEXT: u32 = 0x0071_0eb0;
    pub const GET_ITEM_DROP_SOUND: u32 = 0x0073_fc30;
    pub const PLAY_ONE_SHOT: u32 = 0x0070_ba40;
    pub const COMPUTE_HEIGHT: u32 = 0x0051_ca40;
    pub const SET_AREA: u32 = 0x007f_1b80;
    pub const NEW_AUR_OBJECT: u32 = 0x0046_2320;
    pub const TLK_FETCH: u32 = 0x0071_df90;
    pub const EXO_COPY: u32 = 0x0073_35f0;
    pub const EXO_PLUS: u32 = 0x0073_3df0;
    pub const SET_POSITION: u32 = 0x007e_ef90;
    pub const GET_SERVER_OBJECT: u32 = 0x007f_2540;
    pub const GET_CREATURE_BY_ID: u32 = 0x0073_f550;
    pub const GET_AREA_NOT_READY: u32 = 0x0074_0020;
    pub const IS_GLOBAL_FADING: u32 = 0x007c_bc40;
    pub const SOUND_SET_3D: u32 = 0x0070_acf0;
    pub const SOUND_SET_POSITION: u32 = 0x0070_ae90;
    pub const SOUND_SET_PRIORITY_GROUP: u32 = 0x0070_acc0;
    pub const SOUND_SET_LOOPING: u32 = 0x0070_ae30;
    pub const SOUND_PLAY: u32 = 0x0070_ad50;
    pub const SOUND_DECREF: u32 = 0x0070_af80;
    pub const PLAY_3D_ONE_SHOT: u32 = 0x0070_ba90;
}
use callee as k;
use crate::client_object_more::callee as ok;

const ONE: u32 = 0x3f80_0000;

fn client_app(e: &impl Env) -> u32 {
    e.peek(e.peek(APP_MANAGER) + 4)
}

fn server_app(e: &impl Env) -> u32 {
    e.peek(e.peek(APP_MANAGER) + 8)
}

pub fn base_item(e: &mut impl Env, item: u32) -> u32 {
    let array = e.peek(e.peek(RULES) + 0x34);
    let id = e.peek(item + 0xc);
    c(e, k::GET_BASE_ITEM, array, &[W(id)])
}

/// CSWCItem::GetEquippedBy (0x7fd840, client_item.rs, run inside): the creature holding the item, 0 for nobody.
pub fn equipped_by(e: &mut impl Env, item: u32) -> u32 {
    let id = e.peek(item + 0x160);
    if id == 0x7f00_0000 {
        return 0;
    }
    let app = client_app(e);
    c(e, k::GET_CREATURE_BY_ID, app, &[W(id)])
}

pub fn construct(e: &mut impl Env, item: u32, base: u32) -> u32 {
    c(e, k::CSWITEM_NEW, item, &[]);
    let kind = u32::from(peek8(e, TYPE_ITEM_GLOBAL));
    c(e, k::OBJECT_NEW, item + OBJECT, &[W(kind)]);
    e.poke(item, ITEM_VTABLE);
    e.poke(item + OBJECT, OBJECT_VTABLE);
    c(e, k::RESREF_NEW, item + 0x128, &[]);
    c(e, k::RESREF_NEW, item + 0x138, &[]);
    c(e, ok::EXO_EMPTY, item + 0x18c, &[]);
    e.poke(item + 0x148, 0);
    e.poke(item + 0x150, 0xffff_ffff);
    e.poke(item + 0x14c, 0xffff_ffff);
    e.poke(item + 0x160, 0x7f00_0000);
    poke8(e, item + 0x15d, 0xff);
    poke8(e, item + 0x15c, 0xff);
    e.poke(item + 0xc, base);
    e.poke(item + 0x154, 0xffff_ffff);
    e.poke(item + 0x158, 0xffff_ffff);
    e.poke(item + 0x164, 0x7f00_0000);
    poke8(e, item + 0x15f, 0xff);
    poke8(e, item + 0x15e, 0xff);
    e.poke(item + 0x120, 0);
    e.poke(item + 0x124, 0);
    e.poke(item + 0x114, 0);
    e.poke(item + 0x168, 0);
    e.poke(item + 0x184, 0xffff_ffff);
    e.poke(item + 0x188, 0);
    e.poke(item + 0x10c, 0);
    poke8(e, item + 0x11c, 1);
    for i in 0..8 {
        poke16(e, item + 0x16c + 2 * i, 0);
    }
    poke8(e, item + 0x11d, 0);
    poke8(e, item + 0x17c, 0xff);
    e.poke(item + 0x194, 0);
    e.poke(item + 0x198, 0);
    e.poke(item + 0x1a4, 0);
    e.poke(item + 0x19c, 0);
    e.poke(item + 0x1a0, 0);
    item
}

pub fn update(e: &mut impl Env, o: u32) {
    let app = client_app(e);
    let timer = c(e, k::GET_WORLD_TIMER, app, &[]);
    let now = e.call(k::GET_WORLD_TIME, W(timer), &[Local, Local]).out;
    let (day, ms) = (now.first().copied().unwrap_or(0), now.get(1).copied().unwrap_or(0));
    let app = client_app(e);
    let (d0, m0) = (e.peek(o + 0x3c), e.peek(o + 0x40));
    let timer = c(e, k::GET_WORLD_TIMER, app, &[]);
    let since = e.call(k::SUBTRACT_WORLD_TIMES, W(timer), &[W(day), W(ms), W(d0), W(m0), Local, Local]).out;
    e.poke(o + 0x44, since.get(1).copied().unwrap_or(0));
    v(e, o, 0xe8, &[]);
    if c(e, k::FADE_OBJECT, o, &[]) != 0 {
        let listed = if o.wrapping_sub(OBJECT) == 0 { 0 } else { o };
        let app = client_app(e);
        let master = c(e, k::GET_AI_MASTER, app, &[]);
        c(e, k::AI_LIST_REMOVE, master + 4, &[W(listed)]);
        let id = e.peek(o + 4);
        let app = client_app(e);
        let array = c(e, k::GET_OBJECT_ARRAY, app, &[]);
        let a = e.call(k::OBJECT_ARRAY_DELETE, W(array), &[W(id), Local]);
        let found = a.out.first().copied().unwrap_or(0);
        if (a.eax & 0xff) as u8 == peek8(e, DELETE_OK) && found != 0 {
            let item = o.wrapping_sub(OBJECT);
            if item != 0 {
                v(e, item, 0, &[W(1)]);
            }
            return;
        }
    }
    if e.peek(o + 0x184) != 0 {
        let visual = e.peek(o + 0x184);
        let a = e.call(SLOT | 0x1c, W(visual), &[Arg::Text(b"impact".to_vec()), Local, W(0)]);
        let time = a.out.first().copied().unwrap_or(0);
        if f32::from_bits(time) == -1.0 {
            let visual = e.peek(o + 0x184);
            v(e, visual, 0x50, &[W(0), Arg::Text(Vec::new()), W(0)]);
            let visual = e.peek(o + 0x184);
            if visual != 0 {
                v(e, visual, 0, &[W(1)]);
            }
            e.poke(o + 0x184, 0);
            let listed = if o.wrapping_sub(OBJECT) == 0 { 0 } else { o };
            let app = client_app(e);
            let master = c(e, k::GET_AI_MASTER, app, &[]);
            c(e, k::AI_MASTER_REMOVE, master, &[W(listed)]);
        }
    }
    e.poke(o + 0x3c, day);
    e.poke(o + 0x40, ms);
}

pub fn load_model(e: &mut impl Env, o: u32, name: u32, part: u8) -> u32 {
    if e.peek(o + 0x68) == 0 {
        let block = c(e, ok::OPERATOR_NEW, 0, &[W(0xfc)]);
        let anim = if block != 0 { c(e, k::ANIM_BASE_NEW, block, &[]) } else { 0 };
        e.poke(o + 0x68, anim);
        if e.peek(o + 0x68) == 0 {
            return 0;
        }
    }
    let anim = e.peek(o + 0x68);
    if v(e, anim, 0xc, &[W(name), W(u32::from(part))]) == 0 {
        return 0;
    }
    let anim = e.peek(o + 0x68);
    let model = v(e, anim, 0x8, &[W(u32::from(part))]);
    if model != 0 {
        v(e, model, 0x74, &[W(o.wrapping_sub(OBJECT))]);
        let kind = u32::from(peek8(e, TYPE_ITEM_GLOBAL));
        v(e, model, 0x7c, &[W(kind)]);
    }
    v(e, model, 0xc4, &[W(5)]);
    if part == 0xff {
        e.poke(o + 0xa4, 0x3f00_0000);
    }
    1
}

pub fn set_possessor(e: &mut impl Env, item: u32, creature: u32) {
    let model = v(e, item + OBJECT, 0x98, &[W(0xff), W(1)]);
    if creature != 0 {
        let id = e.peek(creature + 4);
        e.poke(item + 0x160, id);
        let server = c(e, k::GET_SERVER_CREATURE, creature, &[]);
        if server != 0 && model != 0 {
            let a = u32::from(e.peek(server + 0x24c) != 0);
            v(e, model, 0x18c, &[W(a)]);
            let b = u32::from(e.peek(server + 0x254) == 0);
            v(e, model, 0x1a0, &[W(b)]);
        } else if model != 0 {
            v(e, model, 0x18c, &[W(0)]);
            v(e, model, 0x1a0, &[W(1)]);
        }
    } else {
        e.poke(item + 0x160, 0x7f00_0000);
        if model != 0 {
            v(e, model, 0x18c, &[W(0)]);
            v(e, model, 0x1a0, &[W(1)]);
        }
    }
}

/// Unloads the client item's animation base, deletes it, and clears its slot.
pub fn unload_anim_base(e: &mut impl Env, o: u32) {
    if e.peek(o + 0x68) == 0 {
        return;
    }
    let anim = e.peek(o + 0x68);
    v(e, anim, 0x78, &[]);
    let anim = e.peek(o + 0x68);
    if anim != 0 {
        v(e, anim, 0, &[W(1)]);
    }
    e.poke(o + 0x68, 0);
}

/// The armour drop sounds by the item's (the base item types 0x1f..0x26).
pub const ARMOUR_DROP: [&str; 4] = ["it_armorleather", "it_armorchain", "it_armorplate", "it_materialcloth"];

/// CSWCItem::PlayDropSound: a resref; for a base item whose type byte is 0x1f
/// to 0x26 the armour's sound by (0..3; else none), else CClientExoApp::GetItemDropSound of the base item's
/// (InvSoundType) assigned; then CExoSound::PlayOneShotSound `(resref, 0xb, 0, 0, 0.0, 0.0)`.
pub fn play_drop_sound(e: &mut impl Env, item: u32) {
    e.call(k::RESREF_NEW, Local, &[]);
    let base = base_item(e, item);
    let mut armour = false;
    if peek8(e, base + 0xac) >= 0x1f {
        let base = base_item(e, item);
        armour = peek8(e, base + 0xac) <= 0x26;
    }
    if armour {
        if let Some(name) = ARMOUR_DROP.get(usize::from(peek8(e, item + 0x110))) {
            e.call(k::RESREF_ASSIGN_TEXT, Local, &[Local, Arg::Text(name.as_bytes().to_vec())]);
        }
    } else {
        let array = e.peek(e.peek(RULES) + 0x34);
        let id = e.peek(item + 0xc);
        let base = c(e, k::GET_BASE_ITEM, array, &[W(id)]);
        let kind = u32::from(peek8(e, base + 0x78));
        let app = client_app(e);
        e.call(k::GET_ITEM_DROP_SOUND, W(app), &[Local, W(kind)]);
        // operator= of what GetItemDropSound answers (its out argument, the local).
        e.call(ok::RESREF_ASSIGN, Local, &[Local, Local]);
    }
    let sound = e.peek(SOUND);
    c(e, k::PLAY_ONE_SHOT, sound, &[Local, W(0xb), W(0), W(0), W(0), W(0)]);
}

pub fn ground_height(e: &mut impl Env, item: u32, at: [u32; 3]) -> [u32; 3] {
    let mut at = at;
    at[2] = 0;
    if e.peek(item + 0x30) != 0 {
        let area = e.peek(item + 0x30);
        let server = server_app(e);
        // st0 stored as a float (a signalling NaN comes back quiet through the load).
        let z = e.call(k::COMPUTE_HEIGHT, W(server), &[W(area + 0x110), Arg::V3(at), W(1)]).st0;
        at[2] = crate::client_object_more::fld_fstp(z.to_bits());
    }
    at
}

/// The quaternion product writes out: `l` the YawPitchRoll turn, `r` the
/// RotationArc one (both w, x, y, z), each part four f32 products summed in the x87 at 53 bits in the game's order
/// stored as a float.
pub fn ground_turn_product(l: [f32; 4], r: [f32; 4]) -> [f32; 4] {
    let p = |a: f32, b: f32| f64::from(a) * f64::from(b);
    let [l0, l1, l2, l3] = l;
    let [r0, r1, r2, r3] = r;
    let w = ((p(l0, r0) - p(l1, r1)) - p(l2, r2)) - p(l3, r3);
    let x = ((p(l1, r0) + p(l0, r1)) + p(l3, r2)) - p(l2, r3);
    let y = ((p(l2, r0) - p(l3, r1)) + p(l0, r2)) + p(l1, r3);
    let z = ((p(l3, r0) + p(l2, r1)) - p(l1, r2)) + p(l0, r3);
    [w as f32, x as f32, y as f32, z as f32]
}

pub fn ground_turn(e: &mut impl Env, item: u32, up: [u32; 3]) {
    let mut roll = 0.0f32;
    let mut pitch = 0.0f32;
    let base = base_item(e, item);
    if peek8(e, base + 0x88) == 1 {
        roll = 90.0;
    } else {
        let base = base_item(e, item);
        if peek8(e, base + 0x88) == 2 {
            pitch = 90.0;
        }
    }
    let facing = peek3(e, item + 0x40).map(f32::from_bits);
    let yaw = crate::minimap::yaw(facing);
    let mut turn = crate::head_turn::yaw_pitch_roll(yaw, pitch, roll);
    if e.peek(GROUND_GLOBAL) != 0 {
        let arc = crate::head_turn::rotation_arc([0.0, 0.0, 1.0], up.map(f32::from_bits));
        // The four floats go through fld/fstp twice (a NaN stays a NaN: the x87 makes no signalling one).
        turn = ground_turn_product(turn, arc);
    }
    let anim = e.peek(item + 0x78);
    if anim != 0 {
        v(e, anim, 0x60, &[Arg::Q4(turn.map(f32::to_bits))]);
    }
}

pub fn set_orientation(e: &mut impl Env, o: u32, p: u32) {
    let given = peek3(e, p);
    for (i, w) in given.iter().enumerate() {
        e.poke(o + 0x30 + 4 * i as u32, *w);
    }
    let item = o.wrapping_sub(OBJECT);
    if e.peek(GROUND_GLOBAL) != 0 && e.peek(o + 0x20) != 0 {
        let at = peek3(e, o + 0x24);
        ground_height(e, item, at);
    }
    ground_turn(e, item, [0, 0, ONE]);
}

pub fn set_position(e: &mut impl Env, o: u32, p: u32) {
    let item = o.wrapping_sub(OBJECT);
    let mut at = peek3(e, p);
    if e.peek(GROUND_GLOBAL) != 0 {
        at = ground_height(e, item, at);
    } else {
        let saved = e.peek(HIT_GLOBAL);
        e.poke(HIT_GLOBAL, 1);
        at = ground_height(e, item, at);
        e.poke(HIT_GLOBAL, saved);
    }
    at[2] = raised(at[2]);
    c(e, k::SET_POSITION, o, &[Arg::V3(at)]);
    if e.peek(GROUND_GLOBAL) != 0 {
        let facing = peek3(e, o + 0x30).map(f32::from_bits);
        let length = crate::aur_math::dot(facing, facing);
        if f64::from(length) > 9.999_999_747_378_752e-6 {
            ground_turn(e, item, [0, 0, ONE]);
        }
    }
}

pub fn set_area(e: &mut impl Env, o: u32, area: u32) {
    let item = o.wrapping_sub(OBJECT);
    if area != 0 {
        unhang_model(e, item);
    } else {
        hang_model(e, item);
    }
    let moved = area != 0 && e.peek(o + 0x20) != area;
    c(e, k::SET_AREA, o, &[W(area)]);
    if moved {
        v(e, o, 0x8c, &[W(o + 0x24)]);
    }
}

pub fn anim_base_74(e: &mut impl Env, item: u32) {
    let anim = e.peek(item + 0x78);
    if anim != 0 {
        v(e, anim, 0x74, &[W(0xfc)]);
    }
}

/// (`this` the item): with an anim base, the model 0xfc hung
/// on the main model (0xff) at "root" (its `(model, "root", 0)`).
pub fn hang_model(e: &mut impl Env, item: u32) {
    if e.peek(item + 0x78) == 0 {
        return;
    }
    let part = v(e, item + OBJECT, 0x98, &[W(0xfc), W(1)]);
    if part == 0 {
        return;
    }
    let main = v(e, item + OBJECT, 0x98, &[W(0xff), W(1)]);
    if main == 0 {
        return;
    }
    v(e, part, 0x50, &[W(main), Arg::Text(b"root".to_vec()), W(0)]);
}

/// (`this` the item): with an anim base, the model 0xfc taken off ( `(0, 0, 0)`, (0)).
pub fn unhang_model(e: &mut impl Env, item: u32) {
    if e.peek(item + 0x78) == 0 {
        return;
    }
    let part = v(e, item + OBJECT, 0x98, &[W(0xfc), W(1)]);
    if part == 0 {
        return;
    }
    v(e, part, 0x50, &[W(0), W(0), W(0)]);
    v(e, part, 0x4c, &[W(0)]);
}

pub fn special_attack(e: &mut impl Env, item: u32, model: u32, node: u32) {
    if e.peek(item + 0x194) != 0 {
        let old = e.peek(item + 0x194);
        if old != 0 {
            v(e, old, 0, &[W(1)]);
        }
        e.poke(item + 0x194, 0);
    }
    e.call(ok::EXO_CSTR, W(model), &[]);
    let name = exo_at(e, model);
    let aur = c(e, k::NEW_AUR_OBJECT, 0, &[Arg::Text(name), Arg::Text(b"specialattack".to_vec()), W(0), W(0)]);
    e.poke(item + 0x194, aur);
    if e.peek(item + 0x194) != 0 {
        e.call(ok::EXO_CSTR, W(node), &[]);
        let at = exo_at(e, node);
        let main = v(e, item + OBJECT, 0x98, &[W(0xff), W(1)]);
        let aur = e.peek(item + 0x194);
        v(e, aur, 0x50, &[W(main), Arg::Text(at), W(0)]);
        let aur = e.peek(item + 0x194);
        v(e, aur, 0x18, &[Arg::Text(b"impact".to_vec()), W(ONE), W(1), W(0)]);
    }
    let listed = if item == 0 { 0 } else { item + OBJECT };
    let app = client_app(e);
    let master = c(e, k::GET_AI_MASTER, app, &[]);
    c(e, k::AI_MASTER_ADD, master, &[W(listed)]);
}

pub fn get_name(e: &mut impl Env, item: u32, out: u32, identified_only: u32) -> u32 {
    // The three locals: two CExoStrings and a CResRef (their constructors; the strings' destructors at the end).
    e.call(ok::EXO_EMPTY, Local, &[]);
    e.call(k::RESREF_NEW, Local, &[]);
    e.call(ok::EXO_EMPTY, Local, &[]);
    let own = item + 0x18c;
    if identified_only == 0 {
        let text = exo_at(e, own);
        c(e, k::EXO_COPY, out, &[Arg::Exo(text)]);
        e.call(ok::EXO_DESTROY, Local, &[]);
        e.call(ok::EXO_DESTROY, Local, &[]);
        return out;
    }
    let length = exo_at(e, own).len() as i32;
    if length > 0 && e.peek(item + 0x114) != 0 {
        let text = exo_at(e, own);
        c(e, k::EXO_COPY, out, &[Arg::Exo(text)]);
        e.call(ok::EXO_DESTROY, Local, &[]);
        e.call(ok::EXO_DESTROY, Local, &[]);
        return out;
    }
    let array = e.peek(e.peek(RULES) + 0x34);
    let id = e.peek(item + 0xc);
    let base = c(e, k::GET_BASE_ITEM, array, &[W(id)]);
    let strref = e.peek(base);
    let tlk = e.peek(TLK);
    let flag = u32::from(peek8(e, TLK_FLAG));
    e.call(k::TLK_FETCH, W(tlk), &[W(strref), Local, W(flag)]);
    e.call(ok::EXO_ASSIGN, Local, &[Local]);
    if e.peek(item + 0x114) == 0 {
        let tlk = e.peek(TLK);
        let flag = u32::from(peek8(e, TLK_FLAG));
        e.call(k::TLK_FETCH, W(tlk), &[W(0), Local, W(flag)]);
        e.call(ok::EXO_FROM_TEXT, Local, &[Arg::Text(b" ".to_vec())]);
        e.call(k::EXO_PLUS, Local, &[Local, Local]);
        e.call(k::EXO_PLUS, Local, &[Local, Local]);
        e.call(ok::EXO_ASSIGN, Local, &[Local]);
        e.call(ok::EXO_DESTROY, Local, &[]);
        e.call(ok::EXO_DESTROY, Local, &[]);
        e.call(ok::EXO_DESTROY, Local, &[]);
    }
    c(e, k::EXO_COPY, out, &[Local]);
    e.call(ok::EXO_DESTROY, Local, &[]);
    e.call(ok::EXO_DESTROY, Local, &[]);
    out
}

pub fn set_charges(e: &mut impl Env, item: u32, index: i32, charges: u16) {
    if index >= 8 {
        return;
    }
    poke16(e, item.wrapping_add(0x16c).wrapping_add((index as u32).wrapping_mul(2)), charges);
    if index != i32::from(peek8(e, item + 0x17c)) || charges != 0 {
        return;
    }
    let mut i = 0i32;
    while i < 8 {
        // GetActiveProperty (0x7fd970, client_item.rs): the address of property i inside the count.
        let count = e.peek(item + 0x120) as i32;
        let property = if i < count { (i as u32).wrapping_mul(0x1c).wrapping_add(e.peek(item + 0x124)) } else { 0 };
        if property != 0 && peek16(e, property) == 10 && peek16(e, item + 0x16c + 2 * i as u32) != 0 {
            poke8(e, item + 0x17c, i as u8);
            break;
        }
        i += 1;
    }
    if i == 8 {
        poke8(e, item + 0x17c, 0xff);
    }
}

pub fn resolve_powered_animations(e: &mut impl Env, item: u32, on: u32) {
    let app = client_app(e);
    let holder = e.peek(item + 0x160);
    let creature = c(e, k::GET_CREATURE_BY_ID, app, &[W(holder)]);
    if creature == 0 {
        return;
    }
    let mut bits = 0u8;
    let creature_block = EnvBlock(e, creature);
    let id = e.peek(item + 0x14);
    if get_equipped_item_id(&creature_block, 0x10) == id {
        bits = 1;
    } else if get_equipped_item_id(&creature_block, 0x20) == e.peek(item + 0x14) {
        bits = 2;
    }
    let anim = e.peek(creature + 0x68);
    if anim == 0 {
        return;
    }
    let was = e.peek(item + 0x19c);
    if on != 0 && was == 0 {
        bits |= peek8(e, e.peek(creature + 0x68) + 0xe8);
    } else if on == 0 && was != 0 {
        bits = peek8(e, e.peek(creature + 0x68) + 0xe8) & !bits;
    } else if on == 0 && was == 0 {
        bits &= 0xfc;
    }
    let mut saber = false;
    for kind in [0x27u8, 0x28, 0x29] {
        let base = base_item(e, item);
        if peek8(e, base + 0xac) == kind {
            saber = true;
            break;
        }
    }
    if saber {
        bits &= 0xfb;
    } else {
        bits |= 4;
    }
    let anim = e.peek(creature + 0x68);
    e.poke(anim + 0xe8, u32::from(bits));
}

/// An object's block read through the Env.
struct EnvBlock<'a, E: Env>(&'a E, u32);

impl<E: Env> Block for EnvBlock<'_, E> {
    fn dword(&self, offset: usize) -> u32 {
        self.0.peek(self.1 + offset as u32)
    }
    fn set_dword(&mut self, _: usize, _: u32) {}
}

pub fn power_item(e: &mut impl Env, item: u32, on: u32, force: u32, animate: u32, quiet: u32) {
    let mut animated = 0u32;
    let app = client_app(e);
    let module = c(e, ok::GET_MODULE, app, &[]);
    let area = e.peek(module + 0x48);
    if e.peek(area + 0x268) != 0 {
        return;
    }
    if equipped_by(e, item) != 0 {
        let holder = equipped_by(e, item);
        if e.peek(holder + 0x3f0) == 1 && force == 0 {
            return;
        }
    }
    if on == 1 {
        let app = client_app(e);
        if c(e, k::GET_AREA_NOT_READY, app, &[]) == 1 {
            let app = client_app(e);
            let gui = c(e, ok::GET_IN_GAME_GUI, app, &[]);
            if c(e, k::IS_GLOBAL_FADING, gui, &[]) == 0 {
                resolve_powered_animations(e, item, 0);
                return;
            }
        }
    }
    resolve_powered_animations(e, item, on);
    let array = e.peek(e.peek(RULES) + 0x34);
    let id = e.peek(item + 0xc);
    let base = c(e, k::GET_BASE_ITEM, array, &[W(id)]);
    if e.peek(base + 0x90) != 1 {
        return;
    }
    let app = client_app(e);
    let holder = e.peek(item + 0x160);
    c(e, k::GET_CREATURE_BY_ID, app, &[W(holder)]);
    let anim = e.peek(item + OBJECT + 0x68);
    if anim == 0 {
        return;
    }
    if on != e.peek(item + 0x19c) {
        let model = v(e, anim, 0x8, &[W(0xff)]);
        let out = e.call(SLOT | 0x64, W(model), &[Local]).out;
        let at = [out.first().copied().unwrap_or(0), out.get(1).copied().unwrap_or(0), out.get(2).copied().unwrap_or(0)];
        let (first, second);
        if e.peek(item + 0x1a4) == 0 {
            let block = c(e, ok::OPERATOR_NEW, 0, &[W(8)]);
            let source = if block != 0 {
                let array = e.peek(e.peek(RULES) + 0x34);
                let id = e.peek(item + 0xc);
                let base = c(e, k::GET_BASE_ITEM, array, &[W(id)]);
                let name = exo_at(e, base + 0x94);
                e.call(ok::RESREF_FROM_STRING, Local, &[Arg::Exo(name)]);
                c(e, ok::SOUND_SOURCE_NEW, block, &[Local])
            } else {
                0
            };
            e.poke(item + 0x1a4, source);
            let source = e.peek(item + 0x1a4);
            c(e, k::SOUND_SET_3D, source, &[W(1)]);
            let source = e.peek(item + 0x1a4);
            c(e, k::SOUND_SET_POSITION, source, &[Arg::V3(at), W(0)]);
        }
        if on != 0 {
            (first, second) = (0x128u32, 0x129u32);
            if quiet == 0 && e.peek(item + 0x1a4) != 0 {
                let s = e.peek(item + 0x1a4);
                c(e, k::SOUND_SET_PRIORITY_GROUP, s, &[W(0x15)]);
                let s = e.peek(item + 0x1a4);
                c(e, k::SOUND_SET_LOOPING, s, &[W(1)]);
                let s = e.peek(item + 0x1a4);
                c(e, k::SOUND_SET_3D, s, &[W(1)]);
                let s = e.peek(item + 0x1a4);
                c(e, k::SOUND_SET_POSITION, s, &[Arg::V3(at), W(0)]);
                let s = e.peek(item + 0x1a4);
                c(e, k::SOUND_PLAY, s, &[]);
            }
        } else {
            (first, second) = (0x12au32, 0x164u32);
            if e.peek(item + 0x1a4) != 0 {
                let s = e.peek(item + 0x1a4);
                c(e, k::SOUND_DECREF, s, &[]);
            }
        }
        if animate != 0 {
            if e.peek(item + 0x19c) == 0 {
                let anim = e.peek(item + 0x78);
                if v(e, anim, 0x8, &[W(0xff)]) != 0 {
                    let anim = e.peek(item + 0x78);
                    let model = v(e, anim, 0x8, &[W(0xff)]);
                    v(e, model, 0x18, &[Arg::Text(b"NULL".to_vec()), W(ONE), W(0), W(0)]);
                }
                if quiet == 0 {
                    play_blade_sound(e, item, 0x9c, at);
                }
            } else if quiet == 0 {
                play_blade_sound(e, item, 0xa4, at);
            }
            let anim = e.peek(item + 0x78);
            v(e, anim, 0x54, &[W(first & 0xffff), W(ONE), W(1), W(0)]);
            animated = 1;
        }
        let anim = e.peek(item + 0x78);
        if animated == 1 {
            v(e, anim, 0x54, &[W(second & 0xffff), W(ONE), W(0x20), W(0)]);
        } else {
            v(e, anim, 0x54, &[W(second & 0xffff), W(ONE), W(0), W(0)]);
        }
    }
    e.poke(item + 0x19c, on);
}

/// The ignite or off sound of the base item, a CResRef from its CExoString, played in 3D at the
/// model's position `(resref, x, y, z, 0.0, 0x15, 0, 0, 0.0, 0.0)`.
fn play_blade_sound(e: &mut impl Env, item: u32, field: u32, at: [u32; 3]) {
    let array = e.peek(e.peek(RULES) + 0x34);
    let id = e.peek(item + 0xc);
    let base = c(e, k::GET_BASE_ITEM, array, &[W(id)]);
    let name = exo_at(e, base + field);
    e.call(ok::RESREF_FROM_STRING, Local, &[Arg::Exo(name)]);
    let sound = e.peek(SOUND);
    c(e, k::PLAY_3D_ONE_SHOT, sound, &[Local, W(at[0]), W(at[1]), W(at[2]), W(0), W(0x15), W(0), W(0), W(0), W(0)]);
}

/// CSWCItem::GetServerItem: the server object's dispatch table (GetServerObject asked
/// twice), 0 without one.
pub fn get_server_item(e: &mut impl Env, item: u32) -> u32 {
    if c(e, k::GET_SERVER_OBJECT, item + OBJECT, &[]) == 0 {
        return 0;
    }
    let server = c(e, k::GET_SERVER_OBJECT, item + OBJECT, &[]);
    v(e, server, 0x38, &[])
}

/// The x87 store of the item's raised z: the double is 0.1f widened
/// (0.10000000149011612).
pub fn raised(z: u32) -> u32 {
    ((f64::from(f32::from_bits(z)) + f64::from(0.1f32)) as f32).to_bits()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_object_more::tests::Mem;
    use crate::client_object_more::Answer;

    #[test]
    fn the_active_property_moves_to_the_next_charged_one() {
        let mut m = Mem::new();
        let item = 0x1000;
        // Three properties at 0x5000: types 10, 3, 10; charges 0, 4, 2; the active one is 0.
        m.poke(item + 0x120, 3);
        m.poke(item + 0x124, 0x5000);
        m.poke(0x5000, 10);
        m.poke(0x501c, 3);
        m.poke(0x5038, 10);
        m.poke(item + 0x16c, 0x0004_0000);
        m.poke(item + 0x170, 2);
        m.poke(item + 0x17c, 0);
        set_charges(&mut m, item, 0, 0);
        assert_eq!(peek8(&m, item + 0x17c), 2);
        // None left: 0xff.
        m.poke(item + 0x170, 0);
        set_charges(&mut m, item, 2, 0);
        assert_eq!(peek8(&m, item + 0x17c), 0xff);
    }

    #[test]
    fn a_lightsaber_clears_bit_four_and_the_hand_is_or_ed_in() {
        let mut m = Mem::new();
        let (item, creature, anim, base) = (0x1000, 0x2000, 0x3000, 0x4000);
        m.poke(item + 0x160, 0x7f00_0001);
        m.poke(item + 0x14, 0x7f00_0099);
        m.poke(creature + 0x68, anim);
        m.poke(anim + 0xe8, 0x8);
        // The right hand's slot (0x10) holds the item.
        let right = crate::creature_equip::item_offset(0x10).unwrap() as u32;
        m.poke(creature + right, 0x7f00_0099);
        m.poke(base + 0xac, 0x28);
        m.answer = Box::new(move |callee, _, _| Answer { eax: if callee == k::GET_CREATURE_BY_ID { creature } else { base }, ..Answer::default() });
        resolve_powered_animations(&mut m, item, 1);
        assert_eq!(m.peek(anim + 0xe8), 0x9);
    }
}
