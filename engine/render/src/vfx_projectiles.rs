use tsl_net::client::world_host::{APP_MANAGER, Arg, VIRTUAL, WorldHost, client_app};

use crate::appearance::ResRef;
use crate::aur_math::{magnitude, quaternion};
use crate::process_input::x87::{add, div, load, mul, store, sub};
use crate::render_options::ftol2_sse2;
use crate::vfx_ranges::flight_ms;

pub const APPLY_THROW: u32 = 0x0087_3360;
pub const ATTACH_LIGHT: u32 = 0x0087_89f0;
pub const APPLY_LIGHT_SOURCE: u32 = 0x0087_3f70;
pub const APPLY_MIRV: u32 = 0x0087_5730;
pub const APPLY_CHEAT: u32 = 0x0087_2b50;

/// The callees, by address.
pub mod callee {
    pub const TARGET: u32 = 0x0087_7dc0;
    pub const OTHER: u32 = 0x0087_7e10;
    pub const THIRD: u32 = 0x0087_7e60;
    /// (a CSWCCreature): its server creature's as a float in return value (37.0 without one).
    pub const THROW_SPEED: u32 = 0x0077_fce0;
    /// CSWCCreature::GetEquippedItemID(slot), CClientExoApp::GetItemByGameObjectID(id).
    pub const EQUIPPED_ITEM_ID: u32 = 0x0076_e610;
    pub const GET_ITEM: u32 = 0x0073_f530;
    /// allocator(size) and CSWCProjectile::CSWCProjectile (on the block; answers it).
    pub const NEW: u32 = 0x0091_9723;
    pub const PROJECTILE: u32 = 0x008e_54e0;
    /// CSWCProjectile's setters: SetProjectileSpellId(id), SetDesiredTargetObject(id, &node), SetDesiredPositionTimer(ms),
    /// SetAnimation(n), SetProjectileType(n).
    pub const SET_SPELL_ID: u32 = 0x008e_da80;
    pub const SET_TARGET: u32 = 0x008e_e300;
    pub const SET_TIMER: u32 = 0x008e_7200;
    pub const SET_ANIMATION: u32 = 0x008e_e260;
    pub const SET_TYPE: u32 = 0x008e_8f50;
    pub const SET_EFFECT_SPELL_ID: u32 = 0x005e_f180;
    /// CClientExoApp::GetModule, GetPlayerCreature, GetCreatureByGameObjectID(id).
    pub const GET_MODULE: u32 = 0x0073_f430;
    pub const PLAYER_CREATURE: u32 = 0x0073_f450;
    pub const GET_CREATURE: u32 = 0x0073_f550;
    /// CSWCArea::UpdateShadowingLights (the area).
    pub const UPDATE_SHADOWING_LIGHTS: u32 = 0x007a_a7a0;
    /// and, as ApplyLightSource calls
    /// them.
    pub const ATTACH_LIGHT: u32 = super::ATTACH_LIGHT;
    pub const SET_FLAG_D4: u32 = 0x0087_8010;
    pub const FLIGHT_TIME: u32 = 0x007f_1d60;
    pub const PLAY_3D: u32 = 0x0070_ba90;
}
use callee as c;

/// The sound system, Play3DOneShotSound's `this`.
pub const SOUND: u32 = 0x00a1_b494;
/// : the rotation's identity shortcut for w = +-1.
pub const SNAP: u32 = 0x00a0_f190;
/// The throw's angle, the float at (70 degrees in radians).
pub const THROW_ANGLE: u32 = 0x3f9c_61aa;
/// The throw's speed without a server creature.
pub const THROW_SPEED: f32 = 37.0;
/// ApplyLightSource's speed for the second set of codes.
pub const BACKWARDS: u32 = 0xbe9e_b852;
/// Play3DOneShotSound's volume for the cheat bolt and the spell launch.
pub const LOUD: u32 = 0x3fc0_0000;

const ONE: u32 = 0x3f80_0000;
/// A local orientation the node calls fill: (1, 0, 0, 0).
const IDENTITY: [u32; 4] = [ONE, 0, 0, 0];

fn into_area(h: &mut impl WorldHost, projectile: u32) {
    let app = client_app(h);
    let module = h.call(c::GET_MODULE, app, &[]);
    if module == 0 {
        return;
    }
    let area = h.read(module.wrapping_add(0x48));
    if area == 0 {
        return;
    }
    let scene = h.read(area.wrapping_add(0x188));
    h.call(VIRTUAL | 0x94, projectile, &[Arg::Int(scene)]);
}

/// Three floats' bits at `at`.
fn vector(h: &mut impl WorldHost, at: u32) -> [u32; 3] {
    [0, 4, 8].map(|o| h.read(at.wrapping_add(o)))
}

fn put_vector(h: &mut impl WorldHost, at: u32, v: [u32; 3]) {
    for (i, x) in v.into_iter().enumerate() {
        h.write(at.wrapping_add(4 * i as u32), x);
    }
}

fn floats(v: &[u32]) -> Arg {
    Arg::Floats(v.to_vec())
}

/// `operator new(0x1c8)` and the constructor when it gave a block.
fn new_projectile(h: &mut impl WorldHost) -> u32 {
    let block = h.call(c::NEW, 0, &[Arg::Int(0x1c8)]);
    if block == 0 { 0 } else { h.call(c::PROJECTILE, block, &[]) }
}

/// The node call of a model: the locals as the callee
/// leaves them.
fn node(h: &mut impl WorldHost, slot: u32, model: u32, name: &[u8], position: &mut [u32; 3], orientation: &mut [u32; 4]) -> u32 {
    let mut out = [0u32; 7];
    out[..3].copy_from_slice(position);
    out[3..].copy_from_slice(orientation);
    let eax = h.call_floats(VIRTUAL | slot, model, &[Arg::text(name), floats(position), floats(orientation)], &mut out);
    position.copy_from_slice(&out[..3]);
    orientation.copy_from_slice(&out[3..]);
    eax
}

/// stored, per component: `a - b`.
pub fn difference(a: [u32; 3], b: [u32; 3]) -> [u32; 3] {
    [0, 1, 2].map(|i| store(sub(load(f32::from_bits(a[i])), load(f32::from_bits(b[i])))).to_bits())
}

/// The vector from the effect's other object to the one it is on, its length.
fn length(h: &mut impl WorldHost, target: u32, other: u32) -> f32 {
    let to = vector(h, target.wrapping_add(0x24));
    let from = vector(h, other.wrapping_add(0x24));
    magnitude(difference(to, from).map(f32::from_bits))
}

/// operator==(Vector, Vector) against (0, 0, 0): each component `fucompp`-equal (a NaN is not).
fn is_zero(v: [u32; 3]) -> bool {
    v.iter().all(|&x| f32::from_bits(x) == 0.0)
}

pub fn rotate(q: [f32; 4], v: [f32; 3], snap: bool) -> [f32; 3] {
    let [qw, x, y, z] = q;
    if snap && (qw == 1.0 || qw == -1.0) {
        return v;
    }
    let p = |a: f32, b: f32| store(mul(load(a), load(b)));
    let (xx, yy, zz) = (p(x, x), p(y, y), p(z, z));
    let (xy, xz, xw) = (p(x, y), p(x, z), p(x, qw));
    let (yz, yw, zw) = (p(y, z), p(y, qw), p(z, qw));
    let [vx, vy, vz] = v.map(load);
    let twice = |s: f64| mul(s, 2.0);
    let one_less = |s: f64| sub(1.0, mul(s, 2.0));
    let l = load;
    let rx = add(mul(vz, twice(add(l(yw), l(xz)))), add(mul(vy, twice(sub(l(xy), l(zw)))), mul(vx, one_less(add(l(zz), l(yy))))));
    let ry = add(mul(vz, twice(sub(l(yz), l(xw)))), add(mul(vy, one_less(add(l(zz), l(xx)))), mul(vx, twice(add(l(zw), l(xy))))));
    let rz = add(mul(vz, one_less(add(l(yy), l(xx)))), add(mul(vy, twice(add(l(xw), l(yz)))), mul(vx, twice(sub(l(xz), l(yw))))));
    [store(rx), store(ry), store(rz)]
}

/// The throw's axis: the direction `d` crossed with (0, 0, 1) as the engine writes it
/// `(1 d.y - 0 d.z, 0 d.z - 1 d.x, 0 d.x - 0 d.y)`, each product and difference at the 53 bits, a float.
pub fn throw_axis(d: [f32; 3]) -> [f32; 3] {
    let [dx, dy, dz] = d.map(load);
    [store(sub(mul(1.0, dy), mul(0.0, dz))), store(sub(mul(0.0, dz), mul(1.0, dx))), store(sub(mul(0.0, dx), mul(0.0, dy)))]
}

pub fn throw_ms(length: f32, speed: f32) -> u32 {
    ftol2_sse2(mul(div(load(length), load(speed)), 2000.0)) as u32
}

pub fn apply_throw(h: &mut impl WorldHost, effect: u32) {
    let target = h.call(c::TARGET, effect, &[]);
    let other = h.call(c::OTHER, effect, &[]);
    let third = h.call(c::THIRD, effect, &[]);
    let mut speed = THROW_SPEED;
    if third != 0 && h.call(VIRTUAL | 0x2c, third, &[]) != 0 {
        let creature = h.call(VIRTUAL | 0x2c, third, &[]);
        speed = h.call_float(c::THROW_SPEED, creature, &[]);
    }
    if target == 0 || other == 0 || third == 0 || h.call(VIRTUAL | 0x2c, third, &[]) == 0 {
        return;
    }
    let creature = h.call(VIRTUAL | 0x2c, third, &[]);
    let app = client_app(h);
    let id = h.call(c::EQUIPPED_ITEM_ID, creature, &[Arg::Int(0x10)]);
    let item = h.call(c::GET_ITEM, app, &[Arg::Int(id)]);
    if item == 0 {
        return;
    }
    let projectile = new_projectile(h);
    h.call(c::SET_SPELL_ID, projectile, &[Arg::Int(0x31)]);
    let thrower = h.read(third.wrapping_add(4));
    h.write(projectile.wrapping_add(0x1c4), thrower);
    // CResRef::CResRef(char const *) on the item's (self_return): up to 16 bytes or the NUL.
    let name: Vec<u8> = (0..16).map(|i| h.read_byte(item.wrapping_add(0x128 + i))).collect();
    h.call(VIRTUAL | 0x78, projectile, &[Arg::ResRef(ResRef::from_c(&name).0), Arg::Int(0xff), Arg::Int(0)]);
    let gob = h.call(VIRTUAL | 0x98, projectile, &[Arg::Int(0xff), Arg::Int(1)]);
    h.call(VIRTUAL | 0xe0, gob, &[]);
    let mut position = [0u32; 3];
    let mut orientation = IDENTITY;
    if h.read(other.wrapping_add(4)) == h.read(third.wrapping_add(4)) {
        let model = h.call(VIRTUAL | 0x98, creature, &[Arg::Int(0xff), Arg::Int(1)]);
        node(h, 0x98, model, b"rhand", &mut position, &mut orientation);
    } else {
        let model = h.call(VIRTUAL | 0x98, other, &[Arg::Int(0xff), Arg::Int(1)]);
        node(h, 0x98, model, b"impact", &mut position, &mut orientation);
    }
    h.call(VIRTUAL | 0x8c, projectile, &[floats(&position)]);
    let projectile_id = h.read(projectile.wrapping_add(4));
    h.call(c::SET_EFFECT_SPELL_ID, creature, &[Arg::Int(projectile_id)]);
    let d = vector(h, other.wrapping_add(0x30)).map(f32::from_bits);
    let q = quaternion(throw_axis(d), f32::from_bits(THROW_ANGLE));
    let snap = h.read(SNAP) != 0;
    let turned = rotate(q, d, snap);
    h.call(VIRTUAL | 0x88, projectile, &[floats(&turned.map(f32::to_bits))]);
    let at = vector(h, target.wrapping_add(0x24));
    put_vector(h, projectile.wrapping_add(0x114), at);
    let target_id = h.read(target.wrapping_add(4));
    let node_name: &[u8] = if third == target { b"rhand" } else { b"" };
    h.call(c::SET_TARGET, projectile, &[Arg::Int(target_id), Arg::text(node_name)]);
    let ms = throw_ms(length(h, target, other), speed);
    h.call(c::SET_TIMER, projectile, &[Arg::Int(ms)]);
    h.call(c::SET_ANIMATION, projectile, &[Arg::Int(3)]);
    h.call(c::SET_TYPE, projectile, &[Arg::Int(1)]);
    h.write_byte(projectile.wrapping_add(0x158), 0);
    into_area(h, projectile);
}

pub fn attach_light(h: &mut impl WorldHost, effect: u32) {
    let mut orientation = IDENTITY;
    let mut position = [0u32; 3];
    let target = h.call(c::TARGET, effect, &[]);
    if target == 0 || h.read(effect.wrapping_add(0x8c)) == 0 {
        return;
    }
    let model = h.call(VIRTUAL | 0x98, target, &[Arg::Int(0xff), Arg::Int(1)]);
    if model == 0 {
        return;
    }
    let placeable = h.call(VIRTUAL | 0x4c, target, &[]);
    let door = h.call(VIRTUAL | 0x14, target, &[]);
    let raise = |p: &mut [u32; 3], dy: f64, dz: f64| {
        p[1] = store(add(load(f32::from_bits(p[1])), dy)).to_bits();
        p[2] = store(add(load(f32::from_bits(p[2])), dz)).to_bits();
    };
    if h.call(VIRTUAL | 0x2c, target, &[]) != 0 {
        node(h, 0xa0, model, b"headconjure", &mut position, &mut orientation);
        raise(&mut position, 0.75, 0.5);
    } else if placeable != 0 {
        let mut name = h.text(placeable.wrapping_add(0x148));
        name.extend_from_slice(b"_head_hit");
        node(h, 0xa0, model, &name, &mut position, &mut orientation);
        raise(&mut position, 0.375, 0.25);
    } else if door != 0 {
        let mut name = h.text(door.wrapping_add(0x134));
        name.extend_from_slice(b"hhit");
        node(h, 0xa0, model, &name, &mut position, &mut orientation);
        raise(&mut position, 0.375, 0.25);
    } else {
        orientation = IDENTITY;
        position = [0; 3];
    }
    let light = h.read(effect.wrapping_add(0x8c));
    let mut args = vec![Arg::text(b"root")];
    args.extend(position.iter().chain(&orientation).map(|&x| Arg::Int(x)));
    h.call(VIRTUAL | 0x9c, light, &args);
    let hook = if placeable != 0 {
        let mut n = h.text(placeable.wrapping_add(0x148));
        n.extend_from_slice(b"_ground");
        n
    } else if door != 0 {
        let mut n = h.text(door.wrapping_add(0x134));
        n.extend_from_slice(b"grnd");
        n
    } else {
        b"root".to_vec()
    };
    let light = h.read(effect.wrapping_add(0x8c));
    h.call(VIRTUAL | 0x50, light, &[Arg::Int(model), Arg::text(&hook), Arg::Int(0)]);
    let creature = h.call(VIRTUAL | 0x2c, target, &[]);
    if creature != 0 {
        let app = client_app(h);
        if creature == h.call(c::PLAYER_CREATURE, app, &[]) {
            let area = h.read(creature.wrapping_add(0x20));
            if area != 0 {
                h.call(c::UPDATE_SHADOWING_LIGHTS, area, &[]);
            }
        }
    }
}

const LIGHTS: [&[u8]; 0x21] = [
    b"White_5m", b"White_10m", b"White_15m", b"White_20m", b"Blue_5m", b"Blue_10m", b"Blue_15m", b"Blue_20m", b"Yello_5m",
    b"Yello_10m", b"Yello_15m", b"Yello_20m", b"Red_5m", b"Red_10m", b"Red_15m", b"Red_20m", b"Orng_5m", b"Orng_10m",
    b"Orng_15m", b"Orng_20m", b"Purp_5m", b"Purp_10m", b"Purp_15m", b"Purp_20m", b"Gren_5m", b"Gren_10m", b"Gren_15m",
    b"Gren_20m", b"Dark_Vision", b"Blind_Vision", b"Low_Light_Vision", b"Ultra_Vision", b"darkness",
];

pub fn apply_light_source(h: &mut impl WorldHost, effect: u32, code: u16) {
    let mut name: Vec<u8> = Vec::new();
    let target = h.call(c::TARGET, effect, &[]);
    if target == 0 || h.read(effect.wrapping_add(0x8c)) == 0 {
        return;
    }
    let k = code.wrapping_sub(300);
    let mut dynamic = 1u32;
    h.write_byte(effect.wrapping_add(0xd8), 0x14);
    match k {
        0..=0x20 | 0x32..=0x52 => {
            let base = if k >= 0x32 { k - 0x32 } else { k };
            name = LIGHTS[base as usize].to_vec();
            if base < 0x1c {
                if base % 4 == 0 {
                    dynamic = 0;
                }
            } else {
                dynamic = 0;
                let (priority, vision) = [(0x33u8, 1u32), (0x35, 1), (0x34, 1), (0x31, 0), (0x32, 1)][(base - 0x1c) as usize];
                h.write_byte(effect.wrapping_add(0xd8), priority);
                h.write(effect.wrapping_add(0xdc), vision);
            }
        }
        0x21 => {
            let manager = h.read(APP_MANAGER);
            if h.read(manager.wrapping_add(4)) != 0 {
                let app = client_app(h);
                if h.call(c::PLAYER_CREATURE, app, &[]) != 0 {
                    let app = client_app(h);
                    let player = h.call(c::PLAYER_CREATURE, app, &[]);
                    let player_id = h.read(player.wrapping_add(4));
                    let id = h.read(effect.wrapping_add(0x40));
                    if id == player_id {
                        let app = client_app(h);
                        let creature = h.call(c::GET_CREATURE, app, &[Arg::Int(id)]);
                        if creature != 0 {
                            name = b"Blind_Vision".to_vec();
                            dynamic = 0;
                            h.write_byte(effect.wrapping_add(0xd8), 0xd);
                            h.write(effect.wrapping_add(0xdc), 0);
                        }
                        let app = client_app(h);
                        let module = h.call(c::GET_MODULE, app, &[]);
                        if module != 0 {
                            let area = h.read(module.wrapping_add(0x48));
                            if area != 0 {
                                let light = h.read(area.wrapping_add(0x188));
                                let model = h.read(effect.wrapping_add(0x8c));
                                h.call(VIRTUAL | 0x68, light, &[Arg::Int(model)]);
                            }
                        }
                    }
                }
            }
        }
        _ => return,
    }
    h.call(c::ATTACH_LIGHT, effect, &[]);
    let speed = if k >= 0x32 { BACKWARDS } else { ONE };
    let model = h.read(effect.wrapping_add(0x8c));
    h.call(VIRTUAL | 0x18, model, &[Arg::text(&name), Arg::Int(speed), Arg::Int(3), Arg::Int(0)]);
    h.call(c::SET_FLAG_D4, effect, &[Arg::Int(dynamic)]);
    let creature = h.call(VIRTUAL | 0x2c, target, &[]);
    let app = client_app(h);
    let player = h.call(c::PLAYER_CREATURE, app, &[]);
    let group = if creature != 0 && creature == player { 2 } else { 4 };
    let model = h.read(effect.wrapping_add(0x8c));
    h.call(VIRTUAL | 0xc4, model, &[Arg::Int(group)]);
}

pub fn apply_mirv(h: &mut impl WorldHost, effect: u32, code: u16) {
    let mut position = [0u32; 3];
    let mut orientation = IDENTITY;
    let mut name: &[u8] = b"";
    let target = h.call(c::TARGET, effect, &[]);
    let other = h.call(c::OTHER, effect, &[]);
    if target == 0 || other == 0 {
        return;
    }
    let projectile = new_projectile(h);
    h.call(c::SET_SPELL_ID, projectile, &[Arg::Int(0x154)]);
    let k = code.wrapping_sub(900);
    match k {
        0 => name = b"vpr_magmisl",
        1 => {
            name = b"vpr_arofire";
            h.write_byte(projectile.wrapping_add(0x1a1), 2);
        }
        2 => {
            name = b"vpr_aroacid";
            h.write_byte(projectile.wrapping_add(0x1a1), 2);
        }
        _ => {}
    }
    if h.call(VIRTUAL | 0x78, projectile, &[Arg::ResRef(ResRef::from_exo(name).0), Arg::Int(0xff), Arg::Int(0)]) == 0 {
        if projectile != 0 {
            h.call(VIRTUAL, projectile, &[Arg::Int(1)]);
        }
        return;
    }
    let model = h.call(VIRTUAL | 0x98, other, &[Arg::Int(0xff), Arg::Int(1)]);
    if node(h, 0x98, model, b"handconjure", &mut position, &mut orientation) == 0 {
        position = vector(h, other.wrapping_add(0x24));
    }
    h.call(VIRTUAL | 0x8c, projectile, &[floats(&position)]);
    let facing = vector(h, other.wrapping_add(0x30));
    h.call(VIRTUAL | 0x88, projectile, &[floats(&facing)]);
    into_area(h, projectile);
    h.call(c::SET_ANIMATION, projectile, &[Arg::Int(1)]);
    aim(h, effect, target, projectile);
    match k {
        0 | 1 => {
            let ms = flight_ms(length(h, target, other)) as u32;
            h.call(c::SET_TIMER, projectile, &[Arg::Int(ms)]);
            h.call(c::SET_TYPE, projectile, &[Arg::Int(4)]);
        }
        2 => {
            let point = vector(h, target.wrapping_add(0x24));
            let ms = h.call(c::FLIGHT_TIME, projectile, &[floats(&point), Arg::Int(0)]);
            h.call(c::SET_TIMER, projectile, &[Arg::Int(ms.wrapping_shl(1))]);
            h.call(c::SET_TYPE, projectile, &[Arg::Int(1)]);
        }
        _ => {}
    }
}

fn aim(h: &mut impl WorldHost, effect: u32, target: u32, projectile: u32) {
    let point = vector(h, effect.wrapping_add(0x34));
    if is_zero(point) {
        let at = vector(h, target.wrapping_add(0x24));
        put_vector(h, projectile.wrapping_add(0x114), at);
        let id = h.read(target.wrapping_add(4));
        h.call(c::SET_TARGET, projectile, &[Arg::Int(id), Arg::text(b"")]);
    } else {
        put_vector(h, projectile.wrapping_add(0x114), point);
    }
}

pub fn apply_cheat(h: &mut impl WorldHost, effect: u32, code: u16) {
    let target = h.call(c::TARGET, effect, &[]);
    let other = h.call(c::OTHER, effect, &[]);
    if target == 0 || other == 0 {
        return;
    }
    let projectile = new_projectile(h);
    let name: &[u8] = if code == 0x44c { b"vpr_kngpow" } else { b"" };
    if h.call(VIRTUAL | 0x78, projectile, &[Arg::ResRef(ResRef::from_exo(name).0), Arg::Int(0xff), Arg::Int(0)]) == 0 {
        if projectile != 0 {
            h.call(VIRTUAL, projectile, &[Arg::Int(1)]);
        }
        return;
    }
    let d = vector(h, other.wrapping_add(0x30));
    let ahead = d.map(|x| store(mul(4.0, load(f32::from_bits(x)))));
    let p = vector(h, other.wrapping_add(0x24));
    let mut start = [0, 1, 2].map(|i| store(add(load(ahead[i]), load(f32::from_bits(p[i])))).to_bits());
    start[2] = store(add(load(f32::from_bits(start[2])), 1.0)).to_bits();
    h.call(VIRTUAL | 0x8c, projectile, &[floats(&start)]);
    h.call(VIRTUAL | 0x88, projectile, &[floats(&d)]);
    into_area(h, projectile);
    h.call(c::SET_ANIMATION, projectile, &[Arg::Int(1)]);
    h.call(c::SET_SPELL_ID, projectile, &[Arg::Int(0x2af8)]);
    aim(h, effect, target, projectile);
    if code != 0x44c {
        return;
    }
    let ms = flight_ms(length(h, target, other)) as u32;
    h.call(c::SET_TIMER, projectile, &[Arg::Int(ms)]);
    h.write_byte(projectile.wrapping_add(0x1a1), 2);
    h.call(c::SET_TYPE, projectile, &[Arg::Int(4)]);
    let sound = ResRef::from_c(b"c_cow_atk1");
    let at = vector(h, other.wrapping_add(0x24));
    let system = h.read(SOUND);
    let mut args = vec![Arg::ResRef(sound.0)];
    args.extend(at.iter().map(|&x| Arg::Int(x)));
    args.extend([LOUD, 0xd, 0, 0, 0, 0].map(Arg::Int));
    h.call(c::PLAY_3D, system, &args);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_net::client::world_host::Recording;

    fn bits(v: [f32; 3]) -> [u32; 3] {
        v.map(f32::to_bits)
    }

    #[test]
    fn the_throw_turns_the_direction_seventy_degrees_about_its_cross_with_z() {
        // d = (1, 0, 0): the axis (0, -1, 0); a 70 degree turn about -y takes x towards +z.
        let d = [1.0f32, 0.0, 0.0];
        assert_eq!(throw_axis(d), [0.0, -1.0, 0.0]);
        let q = quaternion(throw_axis(d), f32::from_bits(THROW_ANGLE));
        let v = rotate(q, d, true);
        assert!((v[0] - 70f32.to_radians().cos()).abs() < 1e-6 && (v[2] - 70f32.to_radians().sin()).abs() < 1e-6, "{v:?}");
        assert_eq!(v[1], 0.0);
        // w = 1 with the shortcut keeps the vector; without it the products run (and give it back too).
        assert_eq!(rotate([1.0, 0.0, 0.0, 0.0], [3.0, 4.0, 5.0], true), [3.0, 4.0, 5.0]);
        assert_eq!(rotate([1.0, 0.0, 0.0, 0.0], [3.0, 4.0, 5.0], false), [3.0, 4.0, 5.0]);
        // 0 * inf in the axis is the x87's NaN.
        assert!(throw_axis([1.0, 2.0, f32::INFINITY])[0].is_nan());
    }

    #[test]
    fn the_throw_flight_is_twice_the_length_over_the_speed_in_ms() {
        assert_eq!(throw_ms(37.0, 37.0), 2000);
        assert_eq!(throw_ms(10.0, 37.0), 540);
        assert_eq!(throw_ms(f32::NAN, 37.0), 0x8000_0000);
        assert_eq!(throw_ms(1e30, 1.0), 0x8000_0000);
        assert_eq!(throw_ms(1.0, 0.0), 0x8000_0000);
    }

    #[test]
    fn the_throw_builds_a_projectile_from_the_thrown_item() {
        let mut h = Recording::new();
        let (effect, target, other, third, creature, item, projectile) = (0x1000, 0x2000, 0x3000, 0x4000, 0x5000, 0x6000, 0x7000);
        h.answer(c::TARGET, &[target]);
        h.answer(c::OTHER, &[other]);
        h.answer(c::THIRD, &[third]);
        h.answer(VIRTUAL | 0x2c, &[creature]);
        h.floats.insert(c::THROW_SPEED, 10.0);
        h.answer(c::GET_ITEM, &[item]);
        h.answer(c::NEW, &[projectile]);
        h.answer(c::PROJECTILE, &[projectile]);
        h.answer(VIRTUAL | 0x98, &[0x8000, 0x8100]);
        for (i, b) in b"W_LSABER_01\0".iter().enumerate() {
            h.memory.insert(item + 0x128 + i as u32, *b);
        }
        h.poke(third + 4, 0x11);
        h.poke(other + 4, 0x22);
        h.poke(target + 4, 0x33);
        h.poke(other + 0x30, 1f32.to_bits());
        h.poke(target + 0x24, 20f32.to_bits());
        h.poke(other + 0x24, 10f32.to_bits());
        h.poke(SNAP, 1);
        h.floats_out.insert(VIRTUAL | 0x98, vec![vec![1, 2, 3, ONE, 0, 0, 0]]);
        apply_throw(&mut h, effect);
        let calls = h.called();
        assert_eq!(calls.iter().filter(|&&f| f == c::THROW_SPEED).count(), 1);
        let load = h.calls.iter().find(|c| c.0 == VIRTUAL | 0x78).unwrap();
        assert_eq!(load.2[0], Arg::ResRef(*b"w_lsaber_01\0\0\0\0\0"));
        let impact = h.calls.iter().find(|c| c.0 == VIRTUAL | 0x98 && c.1 == 0x8100).unwrap();
        assert_eq!(impact.2[0], Arg::Text(b"impact".to_vec()));
        let at = h.calls.iter().find(|c| c.0 == VIRTUAL | 0x8c).unwrap();
        assert_eq!(at.2, [Arg::Floats(vec![1, 2, 3])]);
        let target_call = h.calls.iter().find(|c| c.0 == c::SET_TARGET).unwrap();
        assert_eq!(target_call.2, [Arg::Int(0x33), Arg::Text(Vec::new())]);
        let timer = h.calls.iter().find(|c| c.0 == c::SET_TIMER).unwrap();
        assert_eq!(timer.2, [Arg::Int(2000)]);
        assert!(h.stores.contains(&(projectile + 0x1c4, 0x11, 4)));
        assert!(h.stores.contains(&(projectile + 0x114, 20f32.to_bits(), 4)));
        assert!(h.stores.contains(&(projectile + 0x158, 0, 1)));
        let tail: Vec<u32> = calls[calls.len() - 4..].to_vec();
        assert_eq!(tail, [c::SET_TIMER, c::SET_ANIMATION, c::SET_TYPE, c::GET_MODULE]);
    }

    #[test]
    fn no_item_in_slot_16_throws_nothing() {
        let mut h = Recording::new();
        h.answer(c::TARGET, &[0x2000]);
        h.answer(c::OTHER, &[0x3000]);
        h.answer(c::THIRD, &[0x4000]);
        h.answer(VIRTUAL | 0x2c, &[0x5000]);
        apply_throw(&mut h, 0x1000);
        assert_eq!(h.calls.last().unwrap().0, c::GET_ITEM);
        assert!(!h.called().contains(&c::NEW));
    }

    #[test]
    fn light_names_priorities_and_speeds() {
        let mut h = Recording::new();
        h.answer(c::TARGET, &[0x2000]);
        h.poke(0x1000 + 0x8c, 0x9000);
        apply_light_source(&mut h, 0x1000, 305);
        let play = h.calls.iter().find(|c| c.0 == VIRTUAL | 0x18).unwrap();
        assert_eq!(play.2, [Arg::Text(b"Blue_10m".to_vec()), Arg::Int(ONE), Arg::Int(3), Arg::Int(0)]);
        assert_eq!(h.calls.iter().find(|c| c.0 == c::SET_FLAG_D4).unwrap().2, [Arg::Int(1)]);
        let mut h = Recording::new();
        h.answer(c::TARGET, &[0x2000]);
        h.poke(0x1000 + 0x8c, 0x9000);
        apply_light_source(&mut h, 0x1000, 300 + 0x32 + 0x1d);
        let play = h.calls.iter().find(|c| c.0 == VIRTUAL | 0x18).unwrap();
        assert_eq!(play.2[..2], [Arg::Text(b"Blind_Vision".to_vec()), Arg::Int(BACKWARDS)]);
        assert!(h.stores.contains(&(0x1000 + 0xd8, 0x35, 1)) && h.stores.contains(&(0x1000 + 0xdc, 1, 4)));
        assert_eq!(h.calls.iter().find(|c| c.0 == c::SET_FLAG_D4).unwrap().2, [Arg::Int(0)]);
        // Outside the table only the priority is written.
        for code in [300 + 0x22, 300 + 0x31, 300 + 0x53, 299] {
            let mut h = Recording::new();
            h.answer(c::TARGET, &[0x2000]);
            h.poke(0x1000 + 0x8c, 0x9000);
            apply_light_source(&mut h, 0x1000, code);
            assert_eq!(h.stores, [(0x1000 + 0xd8, 0x14, 1)], "{code}");
            assert_eq!(h.called(), [c::TARGET]);
        }
    }

    #[test]
    fn the_hook_node_by_object_kind() {
        let mut h = Recording::new();
        h.answer(c::TARGET, &[0x2000]);
        h.poke(0x1000 + 0x8c, 0x9000);
        h.answer(VIRTUAL | 0x98, &[0x8000]);
        h.answer(VIRTUAL | 0x4c, &[0x2000]);
        h.texts.insert(0x2000 + 0x148, b"plc_lamp".to_vec());
        h.floats_out.insert(VIRTUAL | 0xa0, vec![vec![0, 0, 0, ONE, 0, 0, 0]]);
        attach_light(&mut h, 0x1000);
        let query = h.calls.iter().find(|c| c.0 == VIRTUAL | 0xa0).unwrap();
        assert_eq!(query.2[0], Arg::Text(b"plc_lamp_head_hit".to_vec()));
        let root = h.calls.iter().find(|c| c.0 == VIRTUAL | 0x9c).unwrap();
        assert_eq!(root.2[..4], [Arg::Text(b"root".to_vec()), Arg::Int(0), Arg::Int(0.375f32.to_bits()), Arg::Int(0.25f32.to_bits())]);
        let attach = h.calls.iter().find(|c| c.0 == VIRTUAL | 0x50).unwrap();
        assert_eq!(attach.2, [Arg::Int(0x8000), Arg::Text(b"plc_lamp_ground".to_vec()), Arg::Int(0)]);
    }

    #[test]
    fn mirv_codes_and_the_acid_time() {
        let mut h = Recording::new();
        h.answer(c::TARGET, &[0x2000]);
        h.answer(c::OTHER, &[0x3000]);
        h.answer(c::NEW, &[0x7000]);
        h.answer(c::PROJECTILE, &[0x7000]);
        h.answer(VIRTUAL | 0x78, &[1]);
        h.answer(VIRTUAL | 0x98, &[0x8000, 1]);
        h.answer(c::FLIGHT_TIME, &[250]);
        h.poke(0x1000 + 0x34, 5f32.to_bits());
        apply_mirv(&mut h, 0x1000, 902);
        assert_eq!(h.calls.iter().find(|c| c.0 == VIRTUAL | 0x78).unwrap().2[0], Arg::ResRef(*b"vpr_aroacid\0\0\0\0\0"));
        assert_eq!(h.calls.iter().find(|c| c.0 == c::SET_TIMER).unwrap().2, [Arg::Int(500)]);
        assert_eq!(h.calls.iter().find(|c| c.0 == c::SET_TYPE).unwrap().2, [Arg::Int(1)]);
        assert!(!h.called().contains(&c::SET_TARGET), "a point to fly to: no target");
        assert!(h.stores.contains(&(0x7000 + 0x1a1, 2, 1)) && h.stores.contains(&(0x7000 + 0x114, 5f32.to_bits(), 4)));
        // A model that fails deletes the projectile.
        let mut h = Recording::new();
        h.answer(c::TARGET, &[0x2000]);
        h.answer(c::OTHER, &[0x3000]);
        h.answer(c::NEW, &[0x7000]);
        h.answer(c::PROJECTILE, &[0x7000]);
        apply_mirv(&mut h, 0x1000, 905);
        assert_eq!(h.calls.last().unwrap(), &(VIRTUAL, 0x7000, vec![Arg::Int(1)]));
    }

    #[test]
    fn the_cheat_bolt_starts_four_ahead_and_a_metre_up() {
        let mut h = Recording::new();
        h.answer(c::TARGET, &[0x2000]);
        h.answer(c::OTHER, &[0x3000]);
        h.answer(c::NEW, &[0x7000]);
        h.answer(c::PROJECTILE, &[0x7000]);
        h.answer(VIRTUAL | 0x78, &[1]);
        h.poke(0x3000 + 0x24, 1f32.to_bits());
        h.poke(0x3000 + 0x30, 0.5f32.to_bits());
        h.poke(0x2000 + 0x24, 101f32.to_bits());
        h.poke(SOUND, 0xa000);
        apply_cheat(&mut h, 0x1000, 0x44c);
        let start = h.calls.iter().find(|c| c.0 == VIRTUAL | 0x8c).unwrap();
        assert_eq!(start.2, [Arg::Floats(bits([3.0, 0.0, 1.0]).to_vec())]);
        assert_eq!(h.calls.iter().find(|c| c.0 == c::SET_SPELL_ID).unwrap().2, [Arg::Int(0x2af8)]);
        assert_eq!(h.calls.iter().find(|c| c.0 == c::SET_TIMER).unwrap().2, [Arg::Int(flight_ms(100.0) as u32)]);
        let sound = h.calls.last().unwrap();
        assert_eq!((sound.0, sound.1), (c::PLAY_3D, 0xa000));
        assert_eq!(sound.2[0], Arg::ResRef(*b"c_cow_atk1\0\0\0\0\0\0"));
        assert_eq!(sound.2[4..], [LOUD, 0xd, 0, 0, 0, 0].map(Arg::Int));
    }
}
