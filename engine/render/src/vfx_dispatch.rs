//! The effect is its bytes and the CExoString it keeps at
//! ([`Exo`], ApplyModelAttachment's hook). What the functions ask outside the effect is an [`FxHost`]: the
//! effect's object and its virtual methods, the Gobs' virtual methods, the client app's getters, the screen
//! fade's three functions, the range functions the dispatchers call (by address) and the reads and writes the
//! functions make in other objects.

use crate::animbase_rest::{Object, through_x87};
use crate::appearance::ResRef;

/// The effect's fields.
pub mod off {
    pub const HOOK: usize = 0x2c;
    pub const OBJECT_ID: usize = 0x40;
    pub const MODELS: usize = 0x74;
    pub const PROG_MODEL: usize = 0x8c;
    pub const IMPACT: usize = 0xa0;
    pub const DURATION: usize = 0xa2;
    pub const CESSATION: usize = 0xa4;
    pub const SHOWN: usize = 0xa8;
    pub const VISUAL: usize = 0xc4;
    pub const PHASE: usize = 0xc6;
    pub const FLAG_D4: usize = 0xd4;
    pub const ATTACHED: usize = 0xe0;
    pub const APPLIED: usize = 0xf4;
    pub const ON_HEAD: usize = 0xf8;
}

/// A CExoString's state as the functions see it: whether it has a buffer, the text up to its NUL and the buffer's
/// size (its +4).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exo {
    pub buffer: bool,
    pub text: Vec<u8>,
    pub size: u32,
}

impl Exo {
    /// CExoString::operator=(char const *): a buffer too small for the text (or any buffer, for an empty
    /// text) is freed; a non-empty text gets a buffer of its length + 1 when there is none and is copied in (a bigger
    /// old buffer is kept, its size too).
    pub fn assign(&mut self, text: &[u8]) {
        let len = text.len() as u32;
        if self.buffer && self.size < len + 1 {
            *self = Exo::default();
        }
        if len > 0 {
            if !self.buffer {
                self.buffer = true;
                self.size = len + 1;
            }
            self.text = text.to_vec();
            return;
        }
        *self = Exo::default();
    }

    /// CExoString::CStr: the text ("" without a buffer).
    pub fn cstr(&self) -> &[u8] {
        if self.buffer { &self.text } else { b"" }
    }
}

pub mod range {
    pub const APPLY_ENVIRONMENT_MAP: u32 = 0x0087_3d00;
    pub const APPLY_COLOUR: u32 = 0x0087_3df0;
    pub const APPLY_LIGHT_SOURCE: u32 = 0x0087_3f70;
    pub const APPLY_PULSE: u32 = 0x0087_4640;
    pub const APPLY_TWO_COLOURS: u32 = 0x0087_47b0;
    pub const APPLY_BEAM: u32 = 0x0087_4880;
    pub const APPLY_UNLOAD: u32 = 0x0087_48d0;
    pub const APPLY_CHUNK: u32 = 0x0087_4960;
    pub const APPLY_MIRV: u32 = 0x0087_5730;
    pub const APPLY_TEXTURE_REPLACE: u32 = 0x0087_3b00;
    pub const APPLY_CHEAT: u32 = 0x0087_2b50;
    pub const APPLY_SPELL_VISUAL: u32 = 0x0087_3070;
    pub const APPLY_THROW: u32 = 0x0087_3360;
    pub const APPLY_BUMPED_OUT_SHELL: u32 = 0x0087_8f10;
    pub const APPLY_CAMERA: u32 = 0x0087_5d50;
    pub const APPLY_FADE: u32 = 0x0087_9310;
    pub const APPLY_MODEL_ATTACHMENT: u32 = 0x0087_5ee0;
    pub const APPLY_DISTORTION: u32 = 0x0087_9600;
    pub const REMOVE_ENVIRONMENT_MAP: u32 = 0x0087_64d0;
    pub const REMOVE_UNHILITE: u32 = 0x0087_6510;
    pub const REMOVE_LIGHT: u32 = 0x0087_6550;
    pub const REMOVE_PULSE: u32 = 0x0087_66c0;
    pub const REMOVE_BEAM: u32 = 0x0087_6740;
    pub const REMOVE_TEXTURE_REPLACE: u32 = 0x0087_6400;
    pub const REMOVE_SHELL: u32 = 0x0087_9290;
    pub const REMOVE_CAMERA: u32 = 0x0087_67a0;
    pub const REMOVE_FADE: u32 = 0x0087_93f0;
    pub const REMOVE_MODEL_ATTACHMENT: u32 = 0x0087_6090;
    pub const REMOVE_DISTORTION: u32 = 0x0087_9650;
}

/// What the effect functions ask outside the effect, in the game's order. Objects and Gobs are the game's pointers
/// floats their bits.
pub trait FxHost {
    /// : the client object of the effect's id (0 when the client has none).
    fn target(&mut self) -> u32;
    fn word(&mut self, object: u32, offset: u32) -> u32;
    fn set_word(&mut self, object: u32, offset: u32, value: u32);
    fn object_model(&mut self, object: u32, kind: u8) -> u32;
    fn as_creature(&mut self, object: u32) -> u32;
    fn player_creature(&mut self) -> u32;
    fn mini_game(&mut self) -> u32;
    fn module(&mut self) -> u32;
    fn item_by_id(&mut self, id: u32) -> u32;
    fn server_creature(&mut self, creature: u32) -> u32;
    fn is_debilitated(&mut self, server: u32) -> u32;
    fn equipped_item_id(&mut self, creature: u32, slot: u32) -> u32;
    fn restore_texture(&mut self, object: u32);
    /// CSWCArea::UpdateShadowingLights on an area.
    fn update_shadowing_lights(&mut self, area: u32);
    fn area_light_off(&mut self, light: u32);
    /// RequestPoolManagerSys's release on the area's with a Gob: the Gob given back to the area.
    fn area_release(&mut self, pool: u32, gob: u32);
    fn gob_attach(&mut self, gob: u32, parent: u32, node: Option<&[u8]>);
    fn gob_set_scene(&mut self, gob: u32, scene: u32);
    fn gob_play(&mut self, gob: u32, name: &[u8], speed: u32, flags: u32, start: u32);
    fn gob_c4(&mut self, gob: u32, value: u32);
    /// NewCAurObject(name, kind, 0, 0).
    fn new_aur_object(&mut self, name: &[u8], kind: &[u8]) -> u32;
    /// : the count of effects holding the screen fade (a signed word).
    fn fade_count(&mut self) -> i16;
    fn set_fade_count(&mut self, count: i16);
    fn fade_strength(&mut self, strength: u32);
    fn fade_up(&mut self);
    fn fade_down(&mut self);
    fn rumble(&mut self, visual: u16, on: u32, at: u32);
    /// A range function the dispatchers call: the code, and second word.
    fn range(&mut self, function: u32, code: Option<u16>, second: Option<u32>);
    fn object_replace_texture(&mut self, object: u32, old: &ResRef, new: &ResRef, keep: u32);
    /// The object's dispatch table : SetEnvMap(on, remember, the CResRef).
    fn object_set_env_map(&mut self, object: u32, on: u32, remember: u32, name: &ResRef);
    fn new_block(&mut self, size: u32) -> u32;
    fn construct_anim_base(&mut self, block: u32) -> u32;
    fn resref_str(&mut self, name: &ResRef);
    fn anim_load_model(&mut self, anim: u32, name: &ResRef, kind: u8) -> u32;
    fn anim_model(&mut self, anim: u32, kind: u8) -> u32;
    fn gob_call(&mut self, gob: u32, slot: u32, arg: Option<u32>);
    fn object_hilite(&mut self, object: u32, colour: [u32; 3], slot: u32, third: u32, flag: u32);
}

/// The object type CSWCVisualEffect::LoadModel gives its Gob.
pub const VISUAL_EFFECT_TYPE: u32 = 0xb;

pub fn load_visual_effect_model(o: &mut Object, h: &mut impl FxHost, name: &ResRef) -> u32 {
    const ANIM: usize = 0x68;
    if o.u32(ANIM) == 0 {
        let block = h.new_block(0xfc);
        let anim = if block != 0 { h.construct_anim_base(block) } else { 0 };
        o.set_u32(ANIM, anim);
        if o.u32(ANIM) == 0 {
            return 0;
        }
    }
    h.resref_str(name);
    if h.anim_load_model(o.u32(ANIM), name, 0xff) == 0 {
        h.resref_str(name);
        return 0;
    }
    let gob = h.anim_model(o.u32(ANIM), 0xff);
    if gob == 0 {
        return 0;
    }
    h.gob_call(gob, 0x7c, Some(VISUAL_EFFECT_TYPE));
    h.gob_call(gob, 0x74, Some(o.at));
    h.gob_call(gob, 0xc4, Some(3));
    h.object_hilite(o.at, [0x3f80_0000; 3], 3, 0, 0);
    if o.u32(0x12c) != 0 {
        h.gob_call(gob, 0xdc, None);
    }
    1
}

pub fn apply(o: &mut Object, h: &mut impl FxHost, code: u16) {
    if o.u32(off::SHOWN) == 0 || o.u32(off::APPLIED) != 0 {
        return;
    }
    use range::*;
    let bands: [(u16, u32); 18] = [
        (200, APPLY_ENVIRONMENT_MAP),
        (300, APPLY_COLOUR),
        (400, APPLY_LIGHT_SOURCE),
        (500, APPLY_PULSE),
        (600, APPLY_TWO_COLOURS),
        (700, APPLY_BEAM),
        (800, APPLY_UNLOAD),
        (900, APPLY_CHUNK),
        (1000, APPLY_MIRV),
        (0x44c, APPLY_TEXTURE_REPLACE),
        (0x4b0, APPLY_CHEAT),
        (0x514, APPLY_SPELL_VISUAL),
        (0x578, APPLY_THROW),
        (0x5dc, APPLY_BUMPED_OUT_SHELL),
        (0x640, APPLY_CAMERA),
        (0x6a4, APPLY_FADE),
        (0x708, APPLY_MODEL_ATTACHMENT),
        (0x76c, APPLY_DISTORTION),
    ];
    if let Some(&(_, f)) = bands.iter().find(|&&(below, _)| code < below) {
        h.range(f, Some(code), None);
    }
    o.set_u32(off::APPLIED, 1);
}

pub fn remove(o: &mut Object, h: &mut impl FxHost, code: u16) {
    if o.u32(off::SHOWN) == 0 || o.u32(off::APPLIED) == 0 {
        return;
    }
    use range::*;
    let within = |lo: u16, hi: u16| (lo..=hi).contains(&code);
    if within(100, 199) {
        h.range(REMOVE_ENVIRONMENT_MAP, Some(code), None);
    } else if within(200, 299) {
        h.range(REMOVE_UNHILITE, Some(code), None);
    } else if within(300, 399) {
        h.range(REMOVE_LIGHT, Some(code), None);
    } else if within(400, 499) {
        h.range(REMOVE_PULSE, Some(code), None);
    } else if within(500, 599) {
        h.range(REMOVE_UNHILITE, Some(code), None);
    } else if within(600, 699) {
        h.range(REMOVE_BEAM, Some(code), None);
    } else if within(1000, 1099) {
        h.range(REMOVE_TEXTURE_REPLACE, Some(code), None);
    } else if within(0x578, 0x5db) {
        h.range(REMOVE_SHELL, None, None);
    } else if within(0x5dc, 0x63f) {
        h.range(REMOVE_CAMERA, Some(code), Some(0));
    } else if within(0x640, 0x6a3) {
        h.range(REMOVE_FADE, None, None);
    } else if within(0x6a4, 0x707) {
        h.range(REMOVE_MODEL_ATTACHMENT, Some(code), None);
    } else if within(0x708, 0x76b) {
        h.range(REMOVE_DISTORTION, Some(code), None);
    }
    o.set_u32(off::APPLIED, 0);
}

/// The screen fade's strength the 1601/1602 apply sets.
pub const FADE_STRENGTH: u32 = 0x3f40_0000;

pub fn fade_in(_o: &Object, h: &mut impl FxHost, code: u16) {
    let target = h.target();
    if target == 0 {
        return;
    }
    let k = code.wrapping_sub(0x640);
    if k != 1 && k != 2 {
        return;
    }
    let count = h.fade_count().wrapping_add(1);
    h.set_fade_count(count);
    let player = h.player_creature();
    if player != 0 && h.word(player, 4) != h.word(target, 4) {
        return;
    }
    if h.fade_count() == 1 && h.mini_game() == 0 {
        h.fade_strength(FADE_STRENGTH);
        h.fade_up();
    }
}

/// (1600-1699's removal, no argument): with the object there, the count down (held at 0); at 0 and with
/// no mini game the screen fade goes down.
pub fn fade_out(_o: &Object, h: &mut impl FxHost) {
    if h.target() == 0 {
        return;
    }
    let count = h.fade_count().wrapping_sub(1);
    h.set_fade_count(count);
    if h.fade_count() < 0 {
        h.set_fade_count(0);
    }
    if h.fade_count() == 0 && h.mini_game() == 0 {
        h.fade_down();
    }
}

pub fn fade_update(o: &mut Object, h: &mut impl FxHost) {
    let player = h.player_creature();
    if player == 0 {
        return;
    }
    let code = match o.u8(off::PHASE) {
        1 => o.u16(off::IMPACT),
        3 => o.u16(off::CESSATION),
        2 => o.u16(off::DURATION),
        _ => 0,
    };
    let target = h.target();
    if target != 0 {
        let mut stop = h.word(target, 4) != h.word(player, 4);
        let creature = h.as_creature(target);
        if !stop && creature != 0 {
            let server = h.server_creature(creature);
            if server != 0 && h.is_debilitated(server) != 0 && h.word(target, 4) == h.word(player, 4) {
                stop = true;
            }
        }
        if stop {
            remove(o, h, code);
            return;
        }
    }
    apply(o, h, code);
    let hp = f32::from_bits(h.word(player, 0x3c8));
    let stats = h.word(player, 0x224);
    let max = f32::from_bits(h.word(stats, 0x5c));
    // The x87's NaN rules (of two NaNs the larger significand wins), at 53 bits, each step stored as a float.
    use crate::process_input::x87;
    let mut ratio = x87::store(x87::div(x87::load(hp), x87::load(max)));
    if f64::from(ratio) > 1.0 {
        ratio = 1.0;
    }
    h.fade_strength(x87::store(x87::mul(x87::load(ratio), 0.75)).to_bits());
}

pub fn apply_model_attachment(o: &mut Object, hook: &mut Exo, h: &mut impl FxHost, code: u16) {
    let k = code.wrapping_sub(0x6a4);
    match k {
        0 => hook.assign(b"medalhook"),
        1 => hook.assign(b"revmask1hook"),
        2 => hook.assign(b"revmask2hook"),
        3 => hook.assign(b"maskhook"),
        _ => {}
    }
    let gob = o.u32(off::PROG_MODEL);
    if gob == 0 {
        return;
    }
    if k == 3 {
        let target = h.target();
        let mut model = h.object_model(target, 0xfe);
        if model != 0 {
            o.set_u8(off::ON_HEAD, 1);
        } else {
            let target = h.target();
            model = h.object_model(target, 0xff);
        }
        h.gob_attach(gob, model, Some(hook.cstr()));
        h.gob_play(o.u32(off::PROG_MODEL), b"impact", 0x3f80_0000, 4, 0);
    } else {
        let target = h.target();
        let model = h.object_model(target, 0xff);
        h.gob_attach(gob, model, Some(hook.cstr()));
    }
}

pub fn remove_model_attachment(o: &mut Object, h: &mut impl FxHost, code: u16) {
    let gob = o.u32(off::PROG_MODEL);
    if gob == 0 {
        return;
    }
    if code.wrapping_sub(0x6a4) == 3 {
        h.gob_play(gob, b"stop", 0, 1, 0);
        h.gob_attach(o.u32(off::PROG_MODEL), 0, None);
        let mut released = false;
        let module = h.module();
        if module != 0 {
            let area = h.word(module, 0x48);
            if area != 0 {
                let gob = o.u32(off::PROG_MODEL);
                if gob != 0 {
                    h.area_release(area.wrapping_add(0x288), gob);
                }
                released = true;
            }
        }
        if released {
            o.set_u32(off::PROG_MODEL, 0);
        } else {
            h.gob_set_scene(o.u32(off::PROG_MODEL), 0);
        }
    } else {
        h.gob_attach(gob, 0, None);
        h.gob_set_scene(o.u32(off::PROG_MODEL), 0);
    }
}

pub fn load_model_attachment(o: &mut Object, h: &mut impl FxHost, code: u16) -> u32 {
    let (name, kind): (&[u8], &[u8]) = match code {
        0x6a4 => (b"v_medal_dur", b"fxmedal"),
        0x6a5 => (b"v_revmask1_dur", b"fxrevanmask1"),
        0x6a6 => (b"v_revmask2_dur", b"fxrevanmask2"),
        0x6a7 => (b"v_MthMst", b"v_MthMst"),
        _ => return u32::from(o.u32(off::PROG_MODEL) != 0),
    };
    let gob = h.new_aur_object(name, kind);
    o.set_u32(off::PROG_MODEL, gob);
    u32::from(gob != 0)
}

pub fn detach(o: &mut Object, h: &mut impl FxHost) {
    if o.u32(off::SHOWN) == 0 {
        return;
    }
    for slot in 0..3 {
        let at = off::MODELS + 4 * slot;
        if o.u32(at) != 0 {
            h.gob_attach(o.u32(at), 0, None);
            h.gob_set_scene(o.u32(at), 0);
        }
    }
    if o.u32(off::PROG_MODEL) != 0 {
        h.gob_attach(o.u32(off::PROG_MODEL), 0, None);
        h.gob_set_scene(o.u32(off::PROG_MODEL), 0);
    }
    let code = match o.u8(off::PHASE) {
        1 => Some(o.u16(off::IMPACT)),
        2 => Some(o.u16(off::DURATION)),
        3 => Some(o.u16(off::CESSATION)),
        _ => None,
    };
    if let Some(code) = code.filter(|&c| c != 0xffff) {
        remove(o, h, code);
    }
    o.set_u32(off::SHOWN, 0);
    o.set_u32(off::ATTACHED, 0);
}

pub fn remove_beam(o: &Object, h: &mut impl FxHost) {
    let gob = o.u32(off::PROG_MODEL);
    if gob != 0 {
        h.gob_attach(gob, 0, None);
        h.gob_set_scene(o.u32(off::PROG_MODEL), 0);
    }
}

/// (no argument): with the object there, the client app's (the visual, 1, the object's
/// ): the visual's rumble at the object.
pub fn rumble(o: &Object, h: &mut impl FxHost) {
    let target = h.target();
    if target != 0 {
        h.rumble(o.u16(off::VISUAL), 1, target.wrapping_add(0x24));
    }
}

pub fn set_flag_d4(o: &mut Object, on: u32) {
    if o.u32(off::PROG_MODEL) != 0 {
        o.set_u32(off::FLAG_D4, u32::from(on != 0));
    }
}

pub fn remove_light(o: &Object, h: &mut impl FxHost, code: u16) {
    if o.u32(off::PROG_MODEL) == 0 {
        return;
    }
    let target = h.target();
    if o.u32(off::ATTACHED) != 0 && target != 0 {
        let creature = h.as_creature(target);
        if creature != 0 && creature == h.player_creature() {
            let area = h.word(creature, 0x20);
            if area != 0 {
                h.update_shadowing_lights(area);
            }
        }
    }
    if code.wrapping_sub(0x12c) == 0x21 && h.player_creature() != 0 {
        let player = h.player_creature();
        if o.u32(off::OBJECT_ID) == h.word(player, 4) {
            let module = h.module();
            if module != 0 {
                let area = h.word(module, 0x48);
                if area != 0 {
                    let light = h.word(area, 0x188);
                    h.area_light_off(light);
                }
            }
        }
    }
    h.gob_attach(o.u32(off::PROG_MODEL), 0, None);
    h.gob_set_scene(o.u32(off::PROG_MODEL), 0);
}

pub fn load_light_source(o: &mut Object, h: &mut impl FxHost) -> u32 {
    if h.target() == 0 {
        return 0;
    }
    let gob = h.new_aur_object(b"fx_light_clr", b"fx_light");
    o.set_u32(off::PROG_MODEL, gob);
    if gob == 0 {
        return 0;
    }
    h.gob_c4(o.u32(off::PROG_MODEL), 3);
    1
}

pub fn remove_texture_replace(_o: &Object, h: &mut impl FxHost) {
    let target = h.target();
    if target == 0 {
        return;
    }
    for at in [0xc, 0x10, 0x14] {
        if h.word(target, at) == 1 {
            h.set_word(target, at, 0);
        }
    }
    h.restore_texture(target);
    let creature = h.as_creature(target);
    if creature != 0 {
        let id = h.equipped_item_id(creature, 1);
        let item = h.item_by_id(id);
        if item != 0 {
            h.restore_texture(item.wrapping_add(0x10));
        }
    }
}

pub fn apply_environment_map(_o: &Object, h: &mut impl FxHost, code: u16) {
    let target = h.target();
    if target == 0 {
        return;
    }
    let name = format!("vdu_envmap{:03}", code.wrapping_sub(100));
    h.object_replace_texture(target, &ResRef::default(), &ResRef::default(), 0);
    h.object_set_env_map(target, 1, 0, &ResRef::from_exo(name.as_bytes()));
}

pub fn apply_texture_replace(_o: &Object, h: &mut impl FxHost, code: u16) {
    let target = h.target();
    if target == 0 {
        return;
    }
    let (name, flag): (&[u8], u32) = match code.wrapping_sub(1000).wrapping_sub(10) {
        0 => (b"vdu_tex_stone", 0xc),
        10 => (b"vdu_tex_grstone", 0xc),
        20 => (b"vdu_tex_bark", 0x10),
        30 => (b"vdu_tex_shade", 0x14),
        _ => return,
    };
    h.set_word(target, flag, 1);
    let name = ResRef::from_exo(name);
    h.object_replace_texture(target, &ResRef::default(), &name, 0);
    let creature = h.as_creature(target);
    if creature != 0 {
        let id = h.equipped_item_id(creature, 1);
        let item = h.item_by_id(id);
        if item != 0 {
            h.object_replace_texture(item.wrapping_add(0x10), &ResRef::default(), &name, 0);
        }
    }
}

/// The floats through the x87 of the stand-ins that take them.
pub fn x87(bits: u32) -> u32 {
    through_x87(bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Spy {
        calls: Vec<String>,
        target: u32,
        player: u32,
        words: std::collections::HashMap<(u32, u32), u32>,
        count: i16,
        model: u32,
        made: u32,
    }

    impl FxHost for Spy {
        fn target(&mut self) -> u32 {
            self.target
        }
        fn word(&mut self, object: u32, offset: u32) -> u32 {
            self.words.get(&(object, offset)).copied().unwrap_or(0)
        }
        fn set_word(&mut self, object: u32, offset: u32, value: u32) {
            self.calls.push(format!("set {object:x}+{offset:x} {value}"));
        }
        fn object_model(&mut self, object: u32, kind: u8) -> u32 {
            self.calls.push(format!("model {object:x} {kind:x}"));
            if kind == 0xfe { self.model } else { 0x77 }
        }
        fn as_creature(&mut self, object: u32) -> u32 {
            object
        }
        fn player_creature(&mut self) -> u32 {
            self.player
        }
        fn mini_game(&mut self) -> u32 {
            0
        }
        fn module(&mut self) -> u32 {
            0
        }
        fn item_by_id(&mut self, _id: u32) -> u32 {
            0
        }
        fn server_creature(&mut self, _c: u32) -> u32 {
            0
        }
        fn is_debilitated(&mut self, _s: u32) -> u32 {
            0
        }
        fn equipped_item_id(&mut self, _c: u32, _s: u32) -> u32 {
            0
        }
        fn restore_texture(&mut self, object: u32) {
            self.calls.push(format!("restore {object:x}"));
        }
        fn update_shadowing_lights(&mut self, area: u32) {
            self.calls.push(format!("shadowing {area:x}"));
        }
        fn area_light_off(&mut self, light: u32) {
            self.calls.push(format!("light off {light:x}"));
        }
        fn area_release(&mut self, pool: u32, gob: u32) {
            self.calls.push(format!("release {pool:x} {gob:x}"));
        }
        fn gob_attach(&mut self, gob: u32, parent: u32, node: Option<&[u8]>) {
            self.calls.push(format!("{gob:x}.attach {parent:x} {:?}", node.map(String::from_utf8_lossy)));
        }
        fn gob_set_scene(&mut self, gob: u32, scene: u32) {
            self.calls.push(format!("{gob:x}.scene {scene:x}"));
        }
        fn gob_play(&mut self, gob: u32, name: &[u8], speed: u32, flags: u32, start: u32) {
            self.calls.push(format!("{gob:x}.play {} {speed:x} {flags} {start:x}", String::from_utf8_lossy(name)));
        }
        fn gob_c4(&mut self, gob: u32, value: u32) {
            self.calls.push(format!("{gob:x}.c4 {value}"));
        }
        fn new_aur_object(&mut self, name: &[u8], kind: &[u8]) -> u32 {
            self.calls.push(format!("new {} {}", String::from_utf8_lossy(name), String::from_utf8_lossy(kind)));
            self.made
        }
        fn fade_count(&mut self) -> i16 {
            self.count
        }
        fn set_fade_count(&mut self, count: i16) {
            self.count = count;
        }
        fn fade_strength(&mut self, strength: u32) {
            self.calls.push(format!("strength {strength:x}"));
        }
        fn fade_up(&mut self) {
            self.calls.push("up".into());
        }
        fn fade_down(&mut self) {
            self.calls.push("down".into());
        }
        fn rumble(&mut self, visual: u16, on: u32, at: u32) {
            self.calls.push(format!("rumble {visual} {on} {at:x}"));
        }
        fn range(&mut self, function: u32, code: Option<u16>, second: Option<u32>) {
            self.calls.push(format!("{function:x} {code:?} {second:?}"));
        }
        fn object_replace_texture(&mut self, object: u32, old: &ResRef, new: &ResRef, keep: u32) {
            self.calls.push(format!("{object:x}.replace {:?} {:?} {keep}", old.as_string(), new.as_string()));
        }
        fn object_set_env_map(&mut self, object: u32, on: u32, remember: u32, name: &ResRef) {
            self.calls.push(format!("{object:x}.env {on} {remember} {:?}", name.as_string()));
        }
        fn new_block(&mut self, size: u32) -> u32 {
            self.calls.push(format!("new {size:#x}"));
            self.made
        }
        fn construct_anim_base(&mut self, block: u32) -> u32 {
            self.calls.push(format!("ctor {block:x}"));
            block
        }
        fn resref_str(&mut self, name: &ResRef) {
            self.calls.push(format!("str {:?}", name.as_string()));
        }
        fn anim_load_model(&mut self, anim: u32, name: &ResRef, kind: u8) -> u32 {
            self.calls.push(format!("{anim:x}.load {:?} {kind:x}", name.as_string()));
            self.model
        }
        fn anim_model(&mut self, anim: u32, kind: u8) -> u32 {
            self.calls.push(format!("{anim:x}.model {kind:x}"));
            self.model
        }
        fn gob_call(&mut self, gob: u32, slot: u32, arg: Option<u32>) {
            self.calls.push(format!("{gob:x}.{slot:#x} {arg:x?}"));
        }
        fn object_hilite(&mut self, object: u32, colour: [u32; 3], slot: u32, third: u32, flag: u32) {
            self.calls.push(format!("{object:x}.hilite {colour:x?} {slot} {third:x} {flag}"));
        }
    }

    #[test]
    fn a_visual_effect_object_makes_its_anim_base() {
        let mut o = Object::new(0x900, vec![0; 0x200]);
        let mut h = Spy { made: 0x50, model: 0x60, ..Spy::default() };
        assert_eq!(load_visual_effect_model(&mut o, &mut h, &ResRef::from_c(b"v_fx")), 1);
        assert_eq!(o.u32(0x68), 0x50);
        assert_eq!(
            h.calls,
            ["new 0xfc", "ctor 50", "str \"v_fx\"", "50.load \"v_fx\" ff", "50.model ff", "60.0x7c Some(b)", "60.0x74 Some(900)", "60.0xc4 Some(3)", "900.hilite [3f800000, 3f800000, 3f800000] 3 0 0"]
        );
        h.model = 0;
        h.calls.clear();
        assert_eq!(load_visual_effect_model(&mut o, &mut h, &ResRef::from_c(b"none")), 0);
        assert_eq!(h.calls, ["str \"none\"", "50.load \"none\" ff", "str \"none\""]);
    }

    #[test]
    fn env_map_and_texture_names() {
        let o = effect();
        let mut h = Spy { target: 0x10, ..Spy::default() };
        apply_environment_map(&o, &mut h, 103);
        apply_environment_map(&o, &mut h, 99);
        apply_texture_replace(&o, &mut h, 1030);
        apply_texture_replace(&o, &mut h, 1031);
        assert_eq!(
            h.calls,
            [
                "10.replace \"\" \"\" 0",
                "10.env 1 0 \"vdu_envmap003\"",
                "10.replace \"\" \"\" 0",
                "10.env 1 0 \"vdu_envmap65535\"",
                "set 10+10 1",
                "10.replace \"\" \"vdu_tex_bark\" 0",
            ]
        );
    }

    fn effect() -> Object {
        Object::new(0, vec![0; 0x100])
    }

    #[test]
    fn the_dispatchers_pick_the_band() {
        let mut o = effect();
        let mut h = Spy::default();
        apply(&mut o, &mut h, 5);
        assert!(h.calls.is_empty(), "not shown");
        o.set_u32(off::SHOWN, 1);
        for code in [0u16, 199, 200, 999, 1000, 1099, 1100, 1199, 1200, 1299, 1300, 1399, 1700, 1899, 1900] {
            o.set_u32(off::APPLIED, 0);
            apply(&mut o, &mut h, code);
            assert_eq!(o.u32(off::APPLIED), 1);
        }
        assert_eq!(
            h.calls,
            [
                "873d00 Some(0) None",
                "873d00 Some(199) None",
                "873df0 Some(200) None",
                "875730 Some(999) None",
                "873b00 Some(1000) None",
                "873b00 Some(1099) None",
                "872b50 Some(1100) None",
                "872b50 Some(1199) None",
                "873070 Some(1200) None",
                "873070 Some(1299) None",
                "873360 Some(1300) None",
                "873360 Some(1399) None",
                "875ee0 Some(1700) None",
                "879600 Some(1899) None",
            ]
        );
        h.calls.clear();
        for code in [50u16, 100, 250, 550, 750, 1100, 1450, 1550, 1650, 1750, 1850, 1950] {
            o.set_u32(off::APPLIED, 1);
            remove(&mut o, &mut h, code);
            assert_eq!(o.u32(off::APPLIED), 0);
        }
        assert_eq!(
            h.calls,
            [
                "8764d0 Some(100) None",
                "876510 Some(250) None",
                "876510 Some(550) None",
                "879290 None None",
                "8767a0 Some(1550) Some(0)",
                "8793f0 None None",
                "876090 Some(1750) None",
                "879650 Some(1850) None",
            ]
        );
    }

    #[test]
    fn the_fade_counts_a_word() {
        let o = effect();
        let mut h = Spy { target: 0x10, player: 0x20, ..Spy::default() };
        h.words.insert((0x10, 4), 7);
        h.words.insert((0x20, 4), 7);
        fade_in(&o, &mut h, 1601);
        assert_eq!(h.calls, ["strength 3f400000", "up"]);
        fade_in(&o, &mut h, 1602);
        fade_in(&o, &mut h, 1603);
        assert_eq!(h.count, 2);
        fade_out(&o, &mut h);
        fade_out(&o, &mut h);
        fade_out(&o, &mut h);
        assert_eq!(h.count, 0);
        assert_eq!(h.calls[2..], ["down", "down"]);
        h.count = i16::MAX;
        fade_in(&o, &mut h, 1601);
        assert_eq!(h.count, i16::MIN, "the word wraps");
    }

    #[test]
    fn attachments() {
        let mut o = effect();
        let mut hook = Exo { buffer: true, text: b"old".to_vec(), size: 40 };
        let mut h = Spy { target: 0x10, made: 0x50, model: 0x66, ..Spy::default() };
        assert_eq!(load_model_attachment(&mut o, &mut h, 0x6a7), 1);
        apply_model_attachment(&mut o, &mut hook, &mut h, 0x6a7);
        assert_eq!(hook, Exo { buffer: true, text: b"maskhook".to_vec(), size: 40 });
        assert_eq!(o.u8(off::ON_HEAD), 1);
        assert_eq!(h.calls, ["new v_MthMst v_MthMst", "model 10 fe", "50.attach 66 Some(\"maskhook\")", "50.play impact 3f800000 4 0"]);
        h.calls.clear();
        remove_model_attachment(&mut o, &mut h, 0x6a7);
        assert_eq!(h.calls, ["50.play stop 0 1 0", "50.attach 0 None", "50.scene 0"]);
        // A code outside the four leaves the model and the hook.
        assert_eq!(load_model_attachment(&mut o, &mut h, 0x6a8), 1);
        let mut small = Exo { buffer: true, text: b"ab".to_vec(), size: 3 };
        small.assign(b"medalhook");
        assert_eq!(small, Exo { buffer: true, text: b"medalhook".to_vec(), size: 10 });
        small.assign(b"");
        assert_eq!(small, Exo::default());
    }
}
