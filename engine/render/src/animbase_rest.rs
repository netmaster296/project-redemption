//! The kinds a caller passes: 0xff (-1) the body, 0xfd (-3) the tail, 0xfc (-4) the wings.

use crate::appearance::ResRef;

/// CSWCAnimBase's size, and CSWCAnimBaseTW's.
pub const BASE_SIZE: usize = 0xfc;
pub const TW_SIZE: usize = 0x180;

/// The vftables the constructors write: CSWAnimBase's, CSWCAnimBase's, CSWCAnimBaseTW's.
pub const SW_ANIM_BASE_VFTABLE: u32 = 0x009a_486c;
pub const ANIM_BASE_VFTABLE: u32 = 0x009a_454c;
pub const TW_VFTABLE: u32 = 0x009a_4bdc;

/// The kinds.
pub const BODY: u8 = 0xff;
pub const TAIL: u8 = 0xfd;
pub const WINGS: u8 = 0xfc;

pub mod off {
    /// The body's kept palette words (ten), their count and the first word's index in the palette passed.
    pub const WORDS: usize = 0x14;
    pub const COUNT: usize = 0x28;
    pub const FIRST: usize = 0x29;
    /// The body's texture (the kept ReplaceTexture's new name, or the model LoadModel loaded) and whether the kept one
    /// is a palette range (RestoreTexture reapplies it).
    pub const TEXTURE: usize = 0x2c;
    pub const PALETTE: usize = 0x3c;
    /// The environment map and its switch (SetEnvMap; animbase.rs).
    pub const ENV_MAP: usize = 0x40;
    pub const ENV_ON: usize = 0x50;
    /// The five highlight colours (12 bytes each), their "on" words and their flags.
    pub const COLOURS: usize = 0x54;
    pub const ON: usize = 0x90;
    pub const FLAGS: usize = 0xa4;
    /// The body's Gob.
    pub const GOB: usize = 0xb8;
    /// The alpha (SetAlpha's; 1.0 from the constructor).
    pub const ALPHA: usize = 0xc0;
    /// The kind byte the derived constructors set (0xb a TW, 1 a head, 2 items in hand).
    pub const KIND: usize = 0xc4;
    /// The smoothed quaternion.
    pub const SMOOTH: usize = 0xec;
    /// CSWCAnimBaseTW's: the tail's kept palette words, count and first; the wings'.
    pub const TAIL_WORDS: usize = 0xfc;
    pub const TAIL_COUNT: usize = 0x110;
    pub const TAIL_FIRST: usize = 0x111;
    pub const WINGS_WORDS: usize = 0x112;
    pub const WINGS_COUNT: usize = 0x126;
    pub const WINGS_FIRST: usize = 0x127;
    /// The tail's texture and palette flag, the wings'.
    pub const TAIL_TEXTURE: usize = 0x128;
    pub const TAIL_PALETTE: usize = 0x138;
    pub const WINGS_TEXTURE: usize = 0x13c;
    pub const WINGS_PALETTE: usize = 0x14c;
    /// The tail's environment map and switch, the wings'.
    pub const TAIL_ENV_MAP: usize = 0x150;
    pub const TAIL_ENV_ON: usize = 0x160;
    pub const WINGS_ENV_MAP: usize = 0x164;
    pub const WINGS_ENV_ON: usize = 0x174;
    /// The tail's and the wings' Gobs.
    pub const TAIL_GOB: usize = 0x178;
    pub const WINGS_GOB: usize = 0x17c;
}

/// An anim base object's bytes and its address (`at`: what a pointer to one of its fields is, for the calls that
/// hand one out; 0 in the standalone engine).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub at: u32,
    pub bytes: Vec<u8>,
}

impl Object {
    pub fn new(at: u32, bytes: Vec<u8>) -> Object {
        Object { at, bytes }
    }

    pub fn u8(&self, o: usize) -> u8 {
        self.bytes[o]
    }

    pub fn u16(&self, o: usize) -> u16 {
        u16::from_le_bytes(self.bytes[o..o + 2].try_into().expect("2 bytes"))
    }

    pub fn u32(&self, o: usize) -> u32 {
        u32::from_le_bytes(self.bytes[o..o + 4].try_into().expect("4 bytes"))
    }

    pub fn set_u8(&mut self, o: usize, v: u8) {
        self.bytes[o] = v;
    }

    pub fn set_u32(&mut self, o: usize, v: u32) {
        self.bytes[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }

    pub fn resref(&self, o: usize) -> ResRef {
        ResRef(self.bytes[o..o + 16].try_into().expect("16 bytes"))
    }

    pub fn set_resref(&mut self, o: usize, r: &ResRef) {
        self.bytes[o..o + 16].copy_from_slice(&r.0);
    }

    /// `_memcpy(this + o, data, len)`: the engine writes past the object when the range is longer than its room; the
    /// image takes what fits in it.
    pub fn copy_in(&mut self, o: usize, data: &[u8]) {
        let end = (o + data.len()).min(self.bytes.len());
        if o < end {
            self.bytes[o..end].copy_from_slice(&data[..end - o]);
        }
    }

    /// The address of a field.
    pub fn field(&self, o: usize) -> u32 {
        self.at.wrapping_add(o as u32)
    }

    pub fn gob(&self) -> u32 {
        self.u32(off::GOB)
    }
}

/// What the functions ask outside the object, in the game's order. Gobs are the game's pointers; floats are their bits
/// as the engine passes them (`fld`/`fstp` of a signalling NaN makes it quiet: [`through_x87`]).
pub trait BaseHost {
    /// Gob : the Gob put in a scene.
    fn gob_set_scene(&mut self, gob: u32, scene: u32);
    /// Gob : a node's position and orientation by name, into the outs (left as they were when the
    /// node isn't there); the answer is whether it was.
    fn gob_node(&mut self, gob: u32, node: &[u8], position: &mut [u32; 3], orientation: &mut [u32; 4]) -> u32;
    /// Gob : ReplaceTexture(old, new), both lowercased C strings.
    fn gob_replace_texture(&mut self, gob: u32, old: &[u8], new: &[u8]);
    /// Gob : the palette ReplaceTexture(old, new, count, palette, first).
    fn gob_replace_texture_palette(&mut self, gob: u32, old: &[u8], new: &[u8], count: u32, palette: u32, first: u32);
    /// Gob : its textures restored.
    fn gob_restore_texture(&mut self, gob: u32);
    /// Gob : an animation by name: the answer and the two outs it always writes (the time and the
    /// length, bits).
    fn gob_animation(&mut self, gob: u32, name: &[u8]) -> (u32, u32, u32);
    /// Gob : PlayAnimation(name, speed, flags, start); the answer.
    fn gob_play_animation(&mut self, gob: u32, name: &[u8], speed: u32, flags: u32, start: u32) -> u32;
    /// Gob and : the visemes on "talk".
    fn gob_visemes(&mut self, gob: u32, name: &[u8], on: Option<(u32, u32, u32, u32)>);
    fn gob_set_orientation(&mut self, gob: u32, q: [u32; 4]);
    fn gob_set_position(&mut self, gob: u32, p: [u32; 3]);
    fn gob_slot(&mut self, gob: u32, slot: u32);
    /// Gob +0 with 1: the scalar deleting destructor.
    fn gob_delete(&mut self, gob: u32);
    fn gob_set_illumination(&mut self, gob: u32, colour: [u32; 3]);
    fn gob_set_colour_shift(&mut self, gob: u32, colour: [u32; 3], alpha: u32);
    fn gob_scene(&mut self, gob: u32) -> u32;
    /// The object's own (AttachToScene).
    fn vcall_attach_to_scene(&mut self, scene: u32);
    /// The object's own : the palette ReplaceTexture of a part (what the RestoreTextures reapply).
    #[allow(clippy::too_many_arguments)]
    fn vcall_replace_texture_palette_part(&mut self, part: u8, old: &ResRef, new: &ResRef, count: u32, palette: u32, keep: u32, first: u32) -> u32;
    /// The object's own : GetAnimationName(animation), the CExoString's text.
    fn vcall_animation_name(&mut self, animation: u16) -> Vec<u8>;
    /// The object's own : ShowShadowBlob(on).
    fn vcall_show_shadow_blob(&mut self, on: u32);
    /// The object's own : SetAnimationInternal(gob, animation, speed, flags, start).
    fn vcall_set_animation_internal(&mut self, gob: u32, animation: u16, speed: u32, flags: u32, start: u32) -> u32;
    /// CSWCAnimBase::SetAnimationInternal, called directly.
    fn base_set_animation_internal(&mut self, gob: u32, animation: u16, speed: u32, flags: u32, start: u32) -> u32;
    /// NewCAurObject(name, kind, 0, 0).
    fn new_aur_object(&mut self, name: &[u8], kind: &[u8]) -> u32;
    /// CExoString::Format of LoadModel's warning that the node `node` of the model `model` is turned: the
    /// string is destroyed unread, so a player sees nothing.
    fn dummy_warning(&mut self, node: &[u8], model: &[u8]);
    fn module(&mut self) -> u32;
    fn module_area(&mut self, module: u32) -> u32;
    fn area_188(&mut self, area: u32) -> u32;
    /// `count` bytes at a game address (the palette range ReplaceTexture keeps).
    fn read(&mut self, address: u32, count: u32) -> Vec<u8>;
}

/// `fld dword` then `fstp dword` of these bits: a signalling NaN comes out quiet.
pub fn through_x87(bits: u32) -> u32 {
    crate::client_object_more::fld_fstp(bits)
}

/// CResRef::CopyToString then `__strlwr`: the text up to the NUL (16 bytes at most), A-Z lowercased.
fn lower(r: &ResRef) -> Vec<u8> {
    r.text().to_ascii_lowercase()
}

/// CResRef::operator=(CResRef const &): all 16 bytes through `_tolower`.
fn lowered(r: &ResRef) -> ResRef {
    ResRef(r.0.map(|b| b.to_ascii_lowercase()))
}

/// The empty CResRef (`CResRef`, "").
fn empty() -> ResRef {
    ResRef([0; 16])
}

const F32_ONE: u32 = 0x3f80_0000;

pub fn construct(o: &mut Object) {
    o.set_u32(0, SW_ANIM_BASE_VFTABLE);
    o.set_u32(4, 0);
    o.set_u32(8, 0);
    o.set_u32(0, ANIM_BASE_VFTABLE);
    o.set_resref(off::TEXTURE, &empty());
    o.set_resref(off::ENV_MAP, &empty());
    for i in 0..15 {
        o.set_u32(off::COLOURS + 4 * i, 0);
    }
    o.set_u32(off::SMOOTH + 0xc, 0);
    o.set_u32(off::SMOOTH + 8, 0);
    o.set_u32(off::SMOOTH + 4, 0);
    o.set_u32(off::SMOOTH, F32_ONE);
    o.set_u32(off::GOB, 0);
    for b in 0xc4..0xc8 {
        o.set_u8(b, 0);
    }
    o.set_u8(0xd0, 0);
    o.set_u32(0xd4, 0);
    o.set_u32(0xd8, 0);
    o.set_resref(off::TEXTURE, &empty());
    o.set_u32(off::PALETTE, 0);
    o.set_u8(off::COUNT, 0);
    o.set_u8(off::FIRST, 0);
    o.copy_in(off::WORDS, &[0; 0x14]);
    for i in 0..5 {
        o.set_u32(off::ON + 4 * i, 0);
        o.set_u32(off::FLAGS + 4 * i, 0);
    }
    o.set_resref(off::ENV_MAP, &empty());
    o.set_u32(off::ENV_ON, 0);
    o.set_u32(off::ALPHA, F32_ONE);
    o.set_u8(0xc8, 0);
    o.set_u32(0xcc, 0);
    o.set_u32(0xdc, 1);
    o.set_u32(0xbc, 0);
    o.set_u32(0xe0, 0);
    o.set_u32(0xe4, 0);
    o.set_u32(0xe8, 0);
    for (i, v) in [F32_ONE, 0, 0, 0].into_iter().enumerate() {
        o.set_u32(off::SMOOTH + 4 * i, v);
    }
}

pub fn attach_to_scene(o: &Object, h: &mut impl BaseHost, scene: u32) {
    let gob = o.gob();
    if gob != 0 {
        h.gob_set_scene(gob, scene);
    }
}

/// The dummy test of LoadModel: the node's orientation (w, x, y, z bits as the out quaternion holds them) is not the
/// identity: x, y or z not equal to 0.0, or w not equal to 1.0 (`fcomp; test ah, 0x44; jp`: a NaN is "not equal").
fn turned(q: &[u32; 4]) -> bool {
    let f = |i: usize| f64::from(f32::from_bits(q[i]));
    f(1) != 0.0 || f(2) != 0.0 || f(3) != 0.0 || f(0) != 1.0
}

pub fn load_model(o: &mut Object, h: &mut impl BaseHost, name: &ResRef, kind: u8) -> u32 {
    let mut position = [0u32; 3];
    let mut orientation = [F32_ONE, 0, 0, 0];
    if kind != BODY {
        return 0;
    }
    let text = name.text().to_vec();
    let gob = h.new_aur_object(&text, b"body");
    o.set_u32(off::GOB, gob);
    if gob == 0 {
        return 0;
    }
    for node in [&b"handconjure"[..], b"headconjure"] {
        if h.gob_node(o.gob(), node, &mut position, &mut orientation) != 0 && turned(&orientation) {
            h.dummy_warning(node, &text);
        }
    }
    o.set_resref(off::TEXTURE, &lowered(name));
    o.set_u32(off::PALETTE, 0);
    h.vcall_show_shadow_blob(0);
    1
}

pub fn replace_texture(o: &mut Object, h: &mut impl BaseHost, old: &ResRef, new: &ResRef, keep: u32) -> u32 {
    let gob = o.gob();
    if gob == 0 {
        return 0;
    }
    h.gob_replace_texture(gob, &lower(old), &lower(new));
    if keep != 0 {
        o.set_resref(off::TEXTURE, &lowered(new));
        o.set_u32(off::PALETTE, 0);
    }
    1
}

pub fn replace_texture_part(o: &mut Object, h: &mut impl BaseHost, kind: u8, old: &ResRef, new: &ResRef, keep: u32) -> u32 {
    if o.gob() == 0 || kind != BODY {
        return 0;
    }
    replace_texture(o, h, old, new, keep)
}

/// The palette range one Gob is given and, with `keep`, what the object keeps of it: the texture, the palette flag 1
/// the count's and the first's low bytes and `count * 2` bytes from `palette + first * 2` (32-bit arithmetic, as the
/// game's `shl` and `lea` make them).
#[allow(clippy::too_many_arguments)]
fn palette_on(
    o: &mut Object,
    h: &mut impl BaseHost,
    gob: u32,
    (texture, flag, count_at, first_at, words): (usize, usize, usize, usize, usize),
    (old, new): (&ResRef, &ResRef),
    (count, palette, keep, first): (u32, u32, u32, u32),
) {
    h.gob_replace_texture_palette(gob, &lower(old), &lower(new), count, palette, first);
    if keep != 0 {
        o.set_resref(texture, &lowered(new));
        o.set_u32(flag, 1);
        o.set_u8(count_at, count as u8);
        o.set_u8(first_at, first as u8);
        let data = h.read(palette.wrapping_add(first.wrapping_mul(2)), count.wrapping_shl(1));
        o.copy_in(words, &data);
    }
}

const BODY_RANGE: (usize, usize, usize, usize, usize) = (off::TEXTURE, off::PALETTE, off::COUNT, off::FIRST, off::WORDS);
const TAIL_RANGE: (usize, usize, usize, usize, usize) = (off::TAIL_TEXTURE, off::TAIL_PALETTE, off::TAIL_COUNT, off::TAIL_FIRST, off::TAIL_WORDS);
const WINGS_RANGE: (usize, usize, usize, usize, usize) = (off::WINGS_TEXTURE, off::WINGS_PALETTE, off::WINGS_COUNT, off::WINGS_FIRST, off::WINGS_WORDS);

#[allow(clippy::too_many_arguments)]
pub fn replace_texture_palette_part(
    o: &mut Object,
    h: &mut impl BaseHost,
    kind: u8,
    old: &ResRef,
    new: &ResRef,
    count: u32,
    palette: u32,
    keep: u32,
    first: u32,
) -> u32 {
    let gob = o.gob();
    if gob == 0 || kind != BODY {
        return 0;
    }
    palette_on(o, h, gob, BODY_RANGE, (old, new), (count, palette, keep, first));
    1
}

#[allow(clippy::too_many_arguments)]
pub fn replace_texture_palette(o: &mut Object, h: &mut impl BaseHost, old: &ResRef, new: &ResRef, count: u32, palette: u32, keep: u32, first: u32) -> u32 {
    let gob = o.gob();
    if gob == 0 {
        return 0;
    }
    palette_on(o, h, gob, BODY_RANGE, (old, new), (count, palette, keep, first));
    1
}

/// The kept palette range reapplied through the dispatch table's : the kind, "" as the old name, the kept texture (by
/// pointer: its value here), the count, the kept words (by pointer), keep 0 and the first.
fn reapply(o: &Object, h: &mut impl BaseHost, kind: u8, (texture, _, count, first, words): (usize, usize, usize, usize, usize)) -> u32 {
    h.vcall_replace_texture_palette_part(kind, &empty(), &o.resref(texture), u32::from(o.u8(count)), o.field(words), 0, u32::from(o.u8(first)))
}

/// RestoreTexture: with a Gob, the kept palette range reapplied when there is one
/// . Answers whether there is a Gob.
pub fn restore_texture(o: &Object, h: &mut impl BaseHost) -> u32 {
    if o.gob() == 0 {
        return 0;
    }
    if o.u32(off::PALETTE) != 0 {
        reapply(o, h, BODY, BODY_RANGE);
    }
    1
}

pub fn restore_texture_part(o: &Object, h: &mut impl BaseHost, kind: u8) -> u32 {
    let gob = o.gob();
    if gob == 0 || kind != BODY {
        return 0;
    }
    if o.u32(off::PALETTE) == 0 {
        h.gob_restore_texture(gob);
    } else {
        reapply(o, h, BODY, BODY_RANGE);
    }
    1
}

pub fn overlay_animation_playing(o: &Object, h: &mut impl BaseHost, animation: u16) -> u32 {
    let gob = o.gob();
    if gob == 0 {
        return 0;
    }
    let name = h.vcall_animation_name(animation);
    let (_, time, _) = h.gob_animation(gob, &name);
    u32::from(f64::from(f32::from_bits(time)) > 0.0)
}

pub fn overlay_animation(o: &Object, h: &mut impl BaseHost, animation: u16) -> u32 {
    let gob = o.gob();
    if gob == 0 {
        return 0;
    }
    let name = h.vcall_animation_name(animation);
    let (found, _, _) = h.gob_animation(gob, &name);
    u32::from(found != 0)
}

pub fn animation_exists(o: &Object, h: &mut impl BaseHost, animation: u16) -> u32 {
    let name = h.vcall_animation_name(animation);
    let gob = o.gob();
    if gob == 0 {
        return 0;
    }
    let (_, _, length) = h.gob_animation(gob, &name);
    u32::from(f64::from(f32::from_bits(length)) >= 0.0)
}

pub fn set_animation_on_sub_object(o: &Object, h: &mut impl BaseHost, kind: u8, animation: u16, speed: u32, flags: u32, start: u32) -> u32 {
    if kind != BODY {
        return 0;
    }
    h.vcall_set_animation_internal(o.gob(), animation, through_x87(speed), flags, through_x87(start))
}

#[allow(clippy::too_many_arguments)]
pub fn set_animation_on_sub_object_internal(h: &mut impl BaseHost, gob: u32, kind: u8, animation: u16, speed: u32, flags: u32, start: u32) -> u32 {
    if kind != BODY {
        return 0;
    }
    h.vcall_set_animation_internal(gob, animation, through_x87(speed), flags, through_x87(start))
}

pub fn set_animation_visemes(o: &Object, h: &mut impl BaseHost, a: u32, b: u32, c: u32, d: u32) -> u32 {
    let gob = o.gob();
    if gob == 0 {
        return 0;
    }
    if a != 0 && b != 0 {
        h.gob_visemes(gob, b"talk", Some((a, b, c, through_x87(d))));
    } else {
        h.gob_visemes(gob, b"talk", None);
    }
    1
}

pub fn set_orientation_facing(o: &Object, h: &mut impl BaseHost, facing: [f32; 3]) -> u32 {
    let gob = o.gob();
    if gob == 0 {
        return 0;
    }
    let yaw = tsl_world::object::yaw(facing);
    let q = crate::head_turn::yaw_pitch_roll(yaw, 0.0, 0.0);
    h.gob_set_orientation(gob, q.map(f32::to_bits));
    1
}

pub fn set_orientation(o: &Object, h: &mut impl BaseHost, q: [u32; 4]) -> u32 {
    let gob = o.gob();
    if gob == 0 {
        return 0;
    }
    h.gob_set_orientation(gob, q);
    1
}

pub fn set_position(o: &Object, h: &mut impl BaseHost, p: [u32; 3]) -> u32 {
    let gob = o.gob();
    if gob == 0 {
        return 0;
    }
    h.gob_set_position(gob, p);
    1
}

pub fn set_always_render(o: &Object, h: &mut impl BaseHost, on: u32) {
    let gob = o.gob();
    if gob != 0 {
        h.gob_slot(gob, if on == 0 { 0x134 } else { 0x130 });
    }
}

pub fn set_in_cutscene(o: &Object, h: &mut impl BaseHost, on: u32) {
    let gob = o.gob();
    if gob != 0 {
        h.gob_slot(gob, if on == 0 { 0x13c } else { 0x138 });
    }
}

pub fn unload_model(o: &mut Object, h: &mut impl BaseHost) {
    if o.gob() == 0 {
        return;
    }
    h.vcall_attach_to_scene(0);
    let gob = o.gob();
    if gob != 0 {
        h.gob_delete(gob);
    }
    o.set_u32(off::GOB, 0);
}

pub fn unload_model_part(o: &mut Object, h: &mut impl BaseHost, kind: u8) {
    if kind == BODY {
        unload_model(o, h);
    }
}

pub fn hilite(o: &mut Object, h: &mut impl BaseHost, colour: [u32; 3], slot: u8, flag: u32) -> u32 {
    if o.gob() == 0 || slot >= 5 {
        return 0;
    }
    let s = usize::from(slot);
    for (i, c) in colour.iter().enumerate() {
        o.set_u32(off::COLOURS + 0xc * s + 4 * i, *c);
    }
    o.set_u32(off::ON + 4 * s, 1);
    o.set_u32(off::FLAGS + 4 * s, flag);
    refresh_hilite(o, h);
    1
}

pub fn unhilite(o: &mut Object, h: &mut impl BaseHost, slot: u8) -> u32 {
    if o.gob() == 0 || slot >= 5 {
        return 0;
    }
    o.set_u32(off::ON + 4 * usize::from(slot), 0);
    refresh_hilite(o, h);
    1
}

pub fn refresh_hilite(o: &Object, h: &mut impl BaseHost) {
    if o.gob() == 0 {
        return;
    }
    let mut slot = 0;
    while slot < 5 {
        if o.u32(off::ON + 4 * slot) != 0 {
            let colour = [0, 1, 2].map(|i| o.u32(off::COLOURS + 0xc * slot + 4 * i));
            h.gob_set_illumination(o.gob(), colour);
            let colour = [0, 1, 2].map(|i| o.u32(off::COLOURS + 0xc * slot + 4 * i));
            h.gob_set_colour_shift(o.gob(), colour, through_x87(o.u32(off::ALPHA)));
            if o.u32(off::FLAGS + 4 * slot) != 0 && h.module() != 0 {
                let module = h.module();
                if h.module_area(module) != 0 {
                    let module = h.module();
                    let area = h.module_area(module);
                    h.area_188(area);
                    h.gob_scene(o.gob());
                }
            }
            break;
        }
        slot += 1;
    }
    if slot == 5 {
        h.gob_set_illumination(o.gob(), [0; 3]);
        h.gob_set_colour_shift(o.gob(), [F32_ONE; 3], through_x87(o.u32(off::ALPHA)));
        if h.module() != 0 {
            let module = h.module();
            if h.module_area(module) != 0 {
                let module = h.module();
                let area = h.module_area(module);
                h.area_188(area);
            }
        }
    }
}

pub fn turn_on_shadows(o: &Object, h: &mut impl BaseHost) {
    let gob = o.gob();
    if gob != 0 {
        h.gob_slot(gob, 0xc0);
    }
}

pub fn turn_off_shadows(o: &Object, h: &mut impl BaseHost) {
    let gob = o.gob();
    if gob != 0 {
        h.gob_slot(gob, 0xbc);
    }
}

pub fn tw_construct(o: &mut Object) {
    construct(o);
    o.set_u32(0, TW_VFTABLE);
    for at in [off::TAIL_TEXTURE, off::WINGS_TEXTURE, off::TAIL_ENV_MAP, off::WINGS_ENV_MAP] {
        o.set_resref(at, &empty());
    }
    o.set_u8(off::KIND, 0xb);
    o.set_u32(off::TAIL_GOB, 0);
    o.set_u32(off::WINGS_GOB, 0);
    o.set_resref(off::TAIL_TEXTURE, &empty());
    o.set_u32(off::TAIL_PALETTE, 0);
    o.set_u8(off::TAIL_COUNT, 0);
    o.set_u8(off::TAIL_FIRST, 0);
    o.copy_in(off::TAIL_WORDS, &[0; 0x14]);
    o.set_resref(off::WINGS_TEXTURE, &empty());
    o.set_u32(off::WINGS_PALETTE, 0);
    o.set_u8(off::WINGS_COUNT, 0);
    o.set_u8(off::WINGS_FIRST, 0);
    o.copy_in(off::WINGS_WORDS, &[0; 0x14]);
    o.set_resref(off::TAIL_ENV_MAP, &empty());
    o.set_u32(off::TAIL_ENV_ON, 0);
    o.set_resref(off::WINGS_ENV_MAP, &empty());
    o.set_u32(off::WINGS_ENV_ON, 0);
}

#[allow(clippy::too_many_arguments)]
pub fn tw_replace_texture_palette_part(
    o: &mut Object,
    h: &mut impl BaseHost,
    kind: u8,
    old: &ResRef,
    new: &ResRef,
    count: u32,
    palette: u32,
    keep: u32,
    first: u32,
) -> u32 {
    let (gob_at, range) = match kind {
        TAIL => (off::TAIL_GOB, TAIL_RANGE),
        WINGS => (off::WINGS_GOB, WINGS_RANGE),
        _ => return replace_texture_palette_part(o, h, BODY, old, new, count, palette, keep, first),
    };
    let gob = o.u32(gob_at);
    if gob == 0 {
        return 0;
    }
    palette_on(o, h, gob, range, (old, new), (count, palette, keep, first));
    1
}

#[allow(clippy::too_many_arguments)]
pub fn tw_replace_texture_palette(o: &mut Object, h: &mut impl BaseHost, old: &ResRef, new: &ResRef, count: u32, palette: u32, keep: u32, first: u32) -> u32 {
    for (gob_at, range) in [(off::TAIL_GOB, TAIL_RANGE), (off::WINGS_GOB, WINGS_RANGE)] {
        let gob = o.u32(gob_at);
        if gob != 0 {
            palette_on(o, h, gob, range, (old, new), (count, palette, keep, first));
        }
    }
    replace_texture_palette(o, h, old, new, count, palette, keep, first)
}

/// CSWCAnimBaseTW::ReplaceTexture: each part with a Gob and a
/// kept palette range has it reapplied through the dispatch table's (kind 0xfd, then 0xfc), then the anim base's
/// RestoreTexture; answers that one's answer.
pub fn tw_restore_texture(o: &Object, h: &mut impl BaseHost) -> u32 {
    if o.u32(off::TAIL_GOB) != 0 && o.u32(off::TAIL_PALETTE) != 0 {
        reapply(o, h, TAIL, TAIL_RANGE);
    }
    if o.u32(off::WINGS_GOB) != 0 && o.u32(off::WINGS_PALETTE) != 0 {
        reapply(o, h, WINGS, WINGS_RANGE);
    }
    restore_texture(o, h)
}

pub fn tw_restore_texture_part(o: &Object, h: &mut impl BaseHost, kind: u8) -> u32 {
    let (gob_at, flag, range) = match kind {
        TAIL => (off::TAIL_GOB, off::TAIL_PALETTE, TAIL_RANGE),
        WINGS => (off::WINGS_GOB, off::WINGS_PALETTE, WINGS_RANGE),
        _ => return restore_texture_part(o, h, kind),
    };
    let gob = o.u32(gob_at);
    if gob == 0 {
        return 0;
    }
    if o.u32(flag) == 0 {
        h.gob_restore_texture(gob);
    } else {
        reapply(o, h, kind, range);
    }
    1
}

#[allow(clippy::too_many_arguments)]
pub fn tw_set_animation_on_sub_object_internal(o: &Object, h: &mut impl BaseHost, gob: u32, kind: u8, animation: u16, speed: u32, flags: u32, start: u32) -> u32 {
    let name = h.vcall_animation_name(animation);
    let (speed, start) = (through_x87(speed), through_x87(start));
    let part_gob = match kind {
        BODY => return h.base_set_animation_internal(gob, animation, speed, flags, start),
        TAIL => o.u32(off::TAIL_GOB),
        WINGS => o.u32(off::WINGS_GOB),
        _ => return 0,
    };
    if part_gob == 0 {
        return 0;
    }
    let answer = h.gob_play_animation(part_gob, &name, speed, flags, start);
    if answer == 0 {
        h.gob_play_animation(part_gob, b"default", speed, flags, start);
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Spy {
        calls: Vec<String>,
        node: Option<[u32; 4]>,
        animation: (u32, u32, u32),
        made: u32,
        module: u32,
        area: u32,
        answer: u32,
    }

    impl BaseHost for Spy {
        fn gob_set_scene(&mut self, gob: u32, scene: u32) {
            self.calls.push(format!("{gob:x}.scene {scene:x}"));
        }
        fn gob_node(&mut self, gob: u32, node: &[u8], _p: &mut [u32; 3], q: &mut [u32; 4]) -> u32 {
            self.calls.push(format!("{gob:x}.node {}", String::from_utf8_lossy(node)));
            match self.node {
                Some(n) => {
                    *q = n;
                    1
                }
                None => 0,
            }
        }
        fn gob_replace_texture(&mut self, gob: u32, old: &[u8], new: &[u8]) {
            self.calls.push(format!("{gob:x}.replace {} {}", String::from_utf8_lossy(old), String::from_utf8_lossy(new)));
        }
        fn gob_replace_texture_palette(&mut self, gob: u32, old: &[u8], new: &[u8], count: u32, palette: u32, first: u32) {
            self.calls.push(format!("{gob:x}.palette {} {} {count} {palette:x} {first}", String::from_utf8_lossy(old), String::from_utf8_lossy(new)));
        }
        fn gob_restore_texture(&mut self, gob: u32) {
            self.calls.push(format!("{gob:x}.restore"));
        }
        fn gob_animation(&mut self, gob: u32, name: &[u8]) -> (u32, u32, u32) {
            self.calls.push(format!("{gob:x}.animation {}", String::from_utf8_lossy(name)));
            self.animation
        }
        fn gob_play_animation(&mut self, gob: u32, name: &[u8], _s: u32, _f: u32, _t: u32) -> u32 {
            self.calls.push(format!("{gob:x}.play {}", String::from_utf8_lossy(name)));
            self.answer
        }
        fn gob_visemes(&mut self, gob: u32, name: &[u8], on: Option<(u32, u32, u32, u32)>) {
            self.calls.push(format!("{gob:x}.visemes {} {on:?}", String::from_utf8_lossy(name)));
        }
        fn gob_set_orientation(&mut self, gob: u32, q: [u32; 4]) {
            self.calls.push(format!("{gob:x}.orient {q:x?}"));
        }
        fn gob_set_position(&mut self, gob: u32, p: [u32; 3]) {
            self.calls.push(format!("{gob:x}.position {p:x?}"));
        }
        fn gob_slot(&mut self, gob: u32, slot: u32) {
            self.calls.push(format!("{gob:x}.{slot:#x}"));
        }
        fn gob_delete(&mut self, gob: u32) {
            self.calls.push(format!("{gob:x}.delete"));
        }
        fn gob_set_illumination(&mut self, gob: u32, c: [u32; 3]) {
            self.calls.push(format!("{gob:x}.illum {c:x?}"));
        }
        fn gob_set_colour_shift(&mut self, gob: u32, c: [u32; 3], a: u32) {
            self.calls.push(format!("{gob:x}.shift {c:x?} {a:x}"));
        }
        fn gob_scene(&mut self, gob: u32) -> u32 {
            self.calls.push(format!("{gob:x}.getscene"));
            0
        }
        fn vcall_attach_to_scene(&mut self, scene: u32) {
            self.calls.push(format!("attach {scene:x}"));
        }
        fn vcall_replace_texture_palette_part(&mut self, part: u8, old: &ResRef, new: &ResRef, count: u32, palette: u32, keep: u32, first: u32) -> u32 {
            self.calls.push(format!("v14 {part:x} {:?} {:?} {count} {palette:x} {keep} {first}", old.as_string(), new.as_string()));
            7
        }
        fn vcall_animation_name(&mut self, animation: u16) -> Vec<u8> {
            self.calls.push(format!("name {animation}"));
            format!("anim{animation}").into_bytes()
        }
        fn vcall_show_shadow_blob(&mut self, on: u32) {
            self.calls.push(format!("blob {on}"));
        }
        fn vcall_set_animation_internal(&mut self, gob: u32, animation: u16, _s: u32, flags: u32, _t: u32) -> u32 {
            self.calls.push(format!("vf0 {gob:x} {animation} {flags}"));
            9
        }
        fn base_set_animation_internal(&mut self, gob: u32, animation: u16, _s: u32, flags: u32, _t: u32) -> u32 {
            self.calls.push(format!("base {gob:x} {animation} {flags}"));
            8
        }
        fn new_aur_object(&mut self, name: &[u8], kind: &[u8]) -> u32 {
            self.calls.push(format!("new {} {}", String::from_utf8_lossy(name), String::from_utf8_lossy(kind)));
            self.made
        }
        fn dummy_warning(&mut self, node: &[u8], model: &[u8]) {
            self.calls.push(format!("warn {} {}", String::from_utf8_lossy(node), String::from_utf8_lossy(model)));
        }
        fn module(&mut self) -> u32 {
            self.calls.push("module".into());
            self.module
        }
        fn module_area(&mut self, _m: u32) -> u32 {
            self.area
        }
        fn area_188(&mut self, _a: u32) -> u32 {
            self.calls.push("area+0x188".into());
            0
        }
        fn read(&mut self, address: u32, count: u32) -> Vec<u8> {
            (0..count).map(|i| (address.wrapping_add(i)) as u8).collect()
        }
    }

    fn object(gob: u32) -> Object {
        let mut o = Object::new(0x1000, vec![0xcd; TW_SIZE]);
        o.set_u32(off::GOB, gob);
        o
    }

    #[test]
    fn construct_leaves_the_unset_bytes() {
        let mut o = Object::new(0, vec![0xab; TW_SIZE]);
        construct(&mut o);
        assert_eq!(o.u32(0), ANIM_BASE_VFTABLE);
        assert_eq!(o.u32(off::SMOOTH), F32_ONE);
        assert_eq!(o.u32(off::ALPHA), F32_ONE);
        assert_eq!(o.u32(0xdc), 1);
        for b in (0xc..0x14).chain([0x2a, 0x2b, 0xc9, 0xca, 0xcb, 0xd1, 0xd2, 0xd3]) {
            assert_eq!(o.u8(b), 0xab, "{b:#x}");
        }
        assert!(o.bytes[BASE_SIZE..].iter().all(|&b| b == 0xab));
        tw_construct(&mut o);
        assert_eq!(o.u32(0), TW_VFTABLE);
        assert_eq!(o.u8(off::KIND), 0xb);
        assert_eq!(o.u32(off::WINGS_GOB), 0);
    }

    #[test]
    fn load_model_warns_on_a_turned_dummy() {
        let mut o = object(0);
        let mut h = Spy { made: 0x50, node: Some([F32_ONE, 0, 0, 0]), ..Spy::default() };
        assert_eq!(load_model(&mut o, &mut h, &ResRef::from_c(b"N_Bith"), 0), 0);
        assert!(h.calls.is_empty());
        let name = ResRef(*b"P_BastilaBB\0\0\0\0\0");
        assert_eq!(load_model(&mut o, &mut h, &name, BODY), 1);
        assert_eq!(h.calls, ["new P_BastilaBB body", "50.node handconjure", "50.node headconjure", "blob 0"]);
        assert_eq!(o.resref(off::TEXTURE).as_string(), "p_bastilabb");
        h.calls.clear();
        h.node = Some([F32_ONE, 0, 0x8000_0000, 0]);
        load_model(&mut o, &mut h, &name, BODY);
        // -0.0 equals 0.0: not turned.
        assert!(!h.calls.iter().any(|c| c.starts_with("warn")));
        h.calls.clear();
        h.node = Some([0x7fc0_0000, 0, 0, 0]);
        load_model(&mut o, &mut h, &name, BODY);
        assert_eq!(h.calls[2], "warn handconjure P_BastilaBB");
        h.made = 0;
        h.calls.clear();
        assert_eq!(load_model(&mut o, &mut h, &name, BODY), 0);
        assert_eq!(o.gob(), 0);
    }

    #[test]
    fn the_palette_range_runs_over_the_object() {
        let mut o = object(0x50);
        let mut h = Spy::default();
        // Twelve words: the last two land on the count, the first and the two bytes after them.
        assert_eq!(replace_texture_palette_part(&mut o, &mut h, BODY, &ResRef::from_c(b"Old"), &ResRef::from_c(b"New"), 12, 0x100, 1, 1), 1);
        assert_eq!(h.calls, ["50.palette old new 12 100 1"]);
        assert_eq!(o.u32(off::PALETTE), 1);
        assert_eq!(o.u8(off::COUNT), 0x16);
        assert_eq!(o.u8(off::FIRST), 0x17);
        assert_eq!(o.u8(0x2b), 0x19);
        assert_eq!(o.u8(off::WORDS), 0x02);
        assert_eq!(o.resref(off::TEXTURE).as_string(), "new");
        // Another kind: nothing.
        assert_eq!(replace_texture_palette_part(&mut o, &mut h, TAIL, &ResRef::default(), &ResRef::default(), 1, 0, 1, 0), 0);
    }

    #[test]
    fn restore_reapplies_the_kept_range() {
        let mut o = object(0x50);
        o.set_u32(off::PALETTE, 0);
        let mut h = Spy::default();
        assert_eq!(restore_texture(&o, &mut h), 1);
        assert!(h.calls.is_empty());
        assert_eq!(restore_texture_part(&o, &mut h, BODY), 1);
        assert_eq!(h.calls, ["50.restore"]);
        h.calls.clear();
        o.set_u32(off::PALETTE, 2);
        o.set_resref(off::TEXTURE, &ResRef::from_c(b"tex"));
        o.set_u8(off::COUNT, 3);
        o.set_u8(off::FIRST, 4);
        assert_eq!(restore_texture_part(&o, &mut h, BODY), 1);
        assert_eq!(h.calls, ["v14 ff \"\" \"tex\" 3 1014 0 4"]);
        assert_eq!(restore_texture_part(&o, &mut h, TAIL), 0);
        assert_eq!(restore_texture(&object(0), &mut h), 0);
    }

    #[test]
    fn refresh_hilite_asks_the_module_only_with_the_flag() {
        let mut o = object(0x50);
        for i in 0..5 {
            o.set_u32(off::ON + 4 * i, 0);
        }
        o.set_u32(off::ALPHA, F32_ONE);
        let mut h = Spy { module: 0x900, area: 0x910, ..Spy::default() };
        assert_eq!(hilite(&mut o, &mut h, [1, 2, 3], 2, 0), 1);
        assert_eq!(h.calls, ["50.illum [1, 2, 3]", "50.shift [1, 2, 3] 3f800000"]);
        h.calls.clear();
        hilite(&mut o, &mut h, [4, 5, 6], 1, 1);
        assert_eq!(h.calls, ["50.illum [4, 5, 6]", "50.shift [4, 5, 6] 3f800000", "module", "module", "module", "area+0x188", "50.getscene"]);
        h.calls.clear();
        unhilite(&mut o, &mut h, 1);
        unhilite(&mut o, &mut h, 2);
        assert_eq!(h.calls[2..], ["50.illum [0, 0, 0]", "50.shift [3f800000, 3f800000, 3f800000] 3f800000", "module", "module", "module", "area+0x188"]);
        assert_eq!(hilite(&mut o, &mut h, [0; 3], 5, 0), 0);
    }

    #[test]
    fn tw_parts_and_their_fallbacks() {
        let mut o = object(0x50);
        o.set_u32(off::TAIL_GOB, 0x60);
        o.set_u32(off::WINGS_GOB, 0);
        o.set_u32(off::TAIL_PALETTE, 0);
        let mut h = Spy::default();
        assert_eq!(tw_replace_texture_palette_part(&mut o, &mut h, WINGS, &ResRef::default(), &ResRef::default(), 1, 0, 1, 0), 0);
        assert_eq!(tw_replace_texture_palette_part(&mut o, &mut h, TAIL, &ResRef::from_c(b"A"), &ResRef::from_c(b"B"), 2, 0x40, 1, 0), 1);
        assert_eq!(o.u32(off::TAIL_PALETTE), 1);
        assert_eq!(o.u8(off::TAIL_COUNT), 2);
        assert_eq!(&o.bytes[off::TAIL_WORDS..off::TAIL_WORDS + 4], &[0x40, 0x41, 0x42, 0x43]);
        h.calls.clear();
        // 0xfe (a head) is the anim base's with 0xff.
        o.set_u32(off::PALETTE, 0);
        assert_eq!(tw_replace_texture_palette_part(&mut o, &mut h, 0xfe, &ResRef::default(), &ResRef::default(), 0, 0, 0, 0), 1);
        assert_eq!(h.calls, ["50.palette   0 0 0"]);
        h.calls.clear();
        assert_eq!(tw_restore_texture_part(&o, &mut h, TAIL), 1);
        assert_eq!(tw_restore_texture(&o, &mut h), 1);
        assert_eq!(h.calls, ["v14 fd \"\" \"b\" 2 10fc 0 0", "v14 fd \"\" \"b\" 2 10fc 0 0"]);
        h.calls.clear();
        assert_eq!(tw_set_animation_on_sub_object_internal(&o, &mut h, 0x50, TAIL, 4, 0, 0, 0), 0);
        assert_eq!(h.calls, ["name 4", "60.play anim4", "60.play default"]);
        h.calls.clear();
        assert_eq!(tw_set_animation_on_sub_object_internal(&o, &mut h, 0x50, BODY, 4, 0, 2, 0), 8);
        assert_eq!(tw_set_animation_on_sub_object_internal(&o, &mut h, 0x50, WINGS, 4, 0, 2, 0), 0);
        assert_eq!(tw_set_animation_on_sub_object_internal(&o, &mut h, 0x50, 3, 4, 0, 2, 0), 0);
        assert_eq!(h.calls, ["name 4", "base 50 4 2", "name 4", "name 4"]);
    }

    #[test]
    fn the_getters_compare_as_the_x87_does() {
        let o = object(0x50);
        let mut h = Spy { animation: (0, 0x7fc0_0000, 0x8000_0000), ..Spy::default() };
        // A NaN time is not above 0; -0.0 is 0.0 or more.
        assert_eq!(overlay_animation_playing(&o, &mut h, 3), 0);
        assert_eq!(animation_exists(&o, &mut h, 3), 1);
        assert_eq!(overlay_animation(&o, &mut h, 3), 0);
        h.animation = (5, 0x3f80_0000, 0xbf80_0000);
        assert_eq!(overlay_animation_playing(&o, &mut h, 3), 1);
        assert_eq!(animation_exists(&o, &mut h, 3), 0);
        assert_eq!(overlay_animation(&o, &mut h, 3), 1);
        // AnimationExists asks the name even without a Gob.
        let mut h = Spy::default();
        assert_eq!(animation_exists(&object(0), &mut h, 9), 0);
        assert_eq!(h.calls, ["name 9"]);
    }

    #[test]
    fn the_forwarders() {
        let mut o = object(0x50);
        let mut h = Spy::default();
        assert_eq!(set_animation_on_sub_object(&object(0), &mut h, BODY, 2, 0x7f80_0001, 3, 0), 9);
        assert_eq!(set_animation_on_sub_object(&o, &mut h, TAIL, 2, 0, 3, 0), 0);
        assert_eq!(set_animation_on_sub_object_internal(&mut h, 0x77, BODY, 2, 0, 3, 0), 9);
        assert_eq!(set_animation_visemes(&o, &mut h, 1, 0, 2, 0x7f80_0001), 1);
        assert_eq!(set_animation_visemes(&o, &mut h, 1, 2, 3, 0x7f80_0001), 1);
        set_always_render(&o, &mut h, 2);
        set_in_cutscene(&o, &mut h, 0);
        turn_on_shadows(&o, &mut h);
        turn_off_shadows(&o, &mut h);
        unload_model_part(&mut o, &mut h, TAIL);
        unload_model_part(&mut o, &mut h, BODY);
        assert_eq!(o.gob(), 0);
        unload_model(&mut o, &mut h);
        assert_eq!(
            h.calls,
            [
                "vf0 0 2 3",
                "vf0 77 2 3",
                "50.visemes talk None",
                "50.visemes talk Some((1, 2, 3, 2143289345))",
                "50.0x130",
                "50.0x13c",
                "50.0xc0",
                "50.0xbc",
                "attach 0",
                "50.delete",
            ]
        );
    }
}
