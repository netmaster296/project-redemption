use crate::animbase_rest::{Object, through_x87};
use crate::appearance::ResRef;
use crate::vfx_dispatch::Exo;

/// The object's size.
pub const SIZE: usize = 0xfc;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The effect's fields.
pub mod off {
    pub const COLOURS: usize = 0x00;
    /// CExoString: the beam's node on the other object.
    pub const SOURCE: usize = 0x24;
    /// CExoString: the node on the object (the spell visual's node, ApplyModelAttachment's hook).
    pub const TARGET: usize = 0x2c;
    /// LoadVisualEffect's last three arguments.
    pub const EXTRA: usize = 0x34;
    pub const OBJECT_ID: usize = 0x40;
    pub const OTHER_ID: usize = 0x44;
    pub const THIRD_ID: usize = 0x48;
    /// Each model's phase timer (ms).
    pub const TIMERS: usize = 0x4c;
    /// Each model's phase (a word: 1 impact, 2 duration, 3 cessation).
    pub const STATES: usize = 0x58;
    /// Three dwords and three words the constructor clears.
    pub const CLEARED_60: usize = 0x60;
    pub const CLEARED_6C: usize = 0x6c;
    /// The root, impact and head models (Gobs).
    pub const MODELS: usize = 0x74;
    /// Three more Gobs UnloadVisualEffect deletes.
    pub const SECOND_MODELS: usize = 0x80;
    /// The programmatic effect's model.
    pub const PROG_MODEL: usize = 0x8c;
    /// What each model lingers after its last phase (ms).
    pub const LINGER: usize = 0x90;
    /// The programmatic phase's timer (ms).
    pub const PROG_MS: usize = 0x9c;
    /// The impact, duration and cessation codes (words, 0xffff none).
    pub const IMPACT: usize = 0xa0;
    pub const DURATION: usize = 0xa2;
    pub const CESSATION: usize = 0xa4;
    pub const SHOWN: usize = 0xa8;
    /// Each model gone (a dword each).
    pub const GONE: usize = 0xac;
    pub const DONE: usize = 0xb8;
    /// Not started (set again by the stop).
    pub const FRESH: usize = 0xbc;
    pub const STOPPED: usize = 0xc0;
    /// The visual (a word).
    pub const VISUAL: usize = 0xc4;
    /// The programmatic phase (a byte: 1 impact, 2 duration, 3 cessation, 0 none).
    pub const PHASE: usize = 0xc6;
    /// The ranges' own phase byte (the pulse, the camera).
    pub const PULSE: usize = 0xc7;
    /// Kept (a byte: AddVisualEffect's second argument 0).
    pub const KEPT: usize = 0xc8;
    /// The alpha shown and the alpha started at (floats).
    pub const ALPHA: usize = 0xcc;
    pub const BASE_ALPHA: usize = 0xd0;
    pub const FLAG_D4: usize = 0xd4;
    /// The priority and the hard-coded class (bytes).
    pub const PRIORITY: usize = 0xd8;
    pub const CLASS: usize = 0xd9;
    pub const CLEARED_DC: usize = 0xdc;
    pub const ATTACHED: usize = 0xe0;
    /// The 1500 range's remembered camera value and the mode's float.
    pub const CAMERA_VALUE: usize = 0xe4;
    pub const CAMERA_HELD: usize = 0xe8;
    /// SoundDuration's looping source (a CExoSoundSource *).
    pub const SOUND: usize = 0xec;
    /// StartVisualEffect has run once.
    pub const STARTED: usize = 0xf0;
    /// The programmatic effect applied.
    pub const APPLIED: usize = 0xf4;
    /// The models hang on the head's model (a byte).
    pub const ON_HEAD: usize = 0xf8;
}

/// The effect's own functions the ones here call, by address.
pub mod fx {
    pub const TARGET: u32 = 0x0087_7dc0;
    pub const OTHER: u32 = 0x0087_7e10;
    pub const THIRD: u32 = 0x0087_7e60;
    pub const FREE_PROG: u32 = 0x0087_7d20;
    pub const LOAD_PROG: u32 = 0x0087_7750;
    pub const APPLY: u32 = 0x0087_2910;
    pub const REMOVE: u32 = 0x0087_61f0;
    pub const CLASS: u32 = 0x0087_7ed0;
    pub const GET_CLASS: u32 = 0x0087_7eb0;
    pub const IMPACT_MS: u32 = 0x0087_6e80;
    pub const CESSATION_MS: u32 = 0x0087_6f10;
    pub const UPDATE: u32 = 0x0087_6f40;
    pub const LINGER: u32 = 0x0087_6e20;
    pub const DETACH: u32 = 0x0087_8050;
    pub const UNLOAD: u32 = 0x0087_0ff0;
    pub const RUMBLE: u32 = 0x0087_96a0;
    pub const ATTACH_MODEL: u32 = 0x0087_96f0;
    pub const BEAM_ATTACH: u32 = 0x0087_8930;
    pub const LIGHT_ATTACH: u32 = 0x0087_89f0;
    pub const SPELL_VISUAL: u32 = 0x0087_3070;
    pub const DISTORTION: u32 = 0x0087_9600;
    pub const SHELL: u32 = 0x0087_8f10;
    pub const TEXTURE_REPLACE: u32 = 0x0087_3b00;
    pub const PULSE: u32 = 0x0087_4640;
    pub const COLOUR: u32 = 0x0087_3df0;
    pub const ENV_MAP: u32 = 0x0087_3d00;
    pub const CAMERA_REMOVE: u32 = 0x0087_67a0;
    pub const UPDATE_400: u32 = 0x0087_7250;
    pub const UPDATE_500: u32 = 0x0087_6ff0;
    pub const UPDATE_1500: u32 = 0x0087_75e0;
    pub const UPDATE_1600: u32 = 0x0087_9460;
    pub const LOAD_ATTACHMENT: u32 = 0x0087_7c40;
    pub const LOAD_SPELL: u32 = 0x0087_7ba0;
    pub const LOAD_BEAM: u32 = 0x0087_78f0;
    pub const LOAD_400: u32 = 0x0087_7b50;
    pub const LOAD_LIGHT: u32 = 0x0087_7830;
}

/// Non-virtual functions of other objects the effect calls, by address.
pub mod call {
    /// : the object's anim base RestoreEnvMap.
    pub const RESTORE_ENV_MAP: u32 = 0x007f_06f0;
    /// : the object's anim base RestoreTexture.
    pub const RESTORE_TEXTURE: u32 = 0x007f_0720;
    /// : the object's anim base SetAlpha.
    pub const SET_ALPHA: u32 = 0x007f_03b0;
    pub const SHELL_ON: u32 = 0x007f_2450;
    pub const SHELL_OFF: u32 = 0x007f_2490;
    /// The anim base's distortion on and off (0x7f2650, 0x7f2680).
    pub const DISTORTION_ON: u32 = 0x007f_2650;
    pub const DISTORTION_OFF: u32 = 0x007f_2680;
    /// CSWCArea::UpdateShadowingLights (on the area).
    pub const UPDATE_SHADOWING_LIGHTS: u32 = 0x007a_a7a0;
    /// void_return on a creature: the 700 range's call that does nothing.
    pub const VOID_RETURN: u32 = 0x0062_3320;
    /// CExoSoundSource's Set3D(1), SetPriorityGroup(0xd), SetLooping(1), Play, SetPosition(&position, 0.0) and
    /// Decref.
    pub const SOUND_SET_3D: u32 = 0x0070_acf0;
    pub const SOUND_PRIORITY: u32 = 0x0070_acc0;
    pub const SOUND_LOOPING: u32 = 0x0070_ae30;
    pub const SOUND_PLAY: u32 = 0x0070_ad50;
    pub const SOUND_POSITION: u32 = 0x0070_ae90;
    pub const SOUND_DECREF: u32 = 0x0070_af80;
    /// (ShakeType 1) and CSWCModule::ShakeCamera(delay, duration) on the
    /// module.
    pub const SHAKE_ONE: u32 = 0x007f_aa90;
    pub const SHAKE_CAMERA: u32 = 0x007f_aa20;
}

/// Globals: the client app manager (its +4 the client app), the rules ( the 2DA set: visualeffects.2da
/// appearance.2da), the column indices the 2DA loader cached and the game's CExoSound.
pub mod global {
    pub const APP_MANAGER: u32 = 0x00a1_b4a4;
    pub const RULES: u32 = 0x00a1_b4d0;
    pub const SOUND: u32 = 0x00a1_b494;
    /// appearance.2da SIZECATEGORY's column.
    pub const SIZE_CATEGORY: u32 = 0x00a0_fdf4;
    /// visualeffects.2da's ShakeType, ShakeDuration, ShakeDelay, SoundImpact and SoundDuration columns.
    pub const SHAKE_TYPE: u32 = 0x00a0_fe9c;
    pub const SHAKE_DURATION: u32 = 0x00a0_fea0;
    pub const SHAKE_DELAY: u32 = 0x00a0_fea4;
    pub const SOUND_IMPACT: u32 = 0x00a0_fea8;
    pub const SOUND_DURATION: u32 = 0x00a0_feac;
    /// The byte CGameObjectArray::GetGameObject answers on success (0).
    pub const FOUND: u32 = 0x0099_447f;
}

/// What the effect's functions ask outside the effect, in the game's order. Objects, Gobs and tables are the game's
/// pointers; floats are the bits the engine passes.
pub trait ObjHost {
    /// A dword, word or byte of memory outside the effect, and a dword written there.
    fn word(&mut self, at: u32) -> u32;
    fn half(&mut self, at: u32) -> u16;
    fn byte(&mut self, at: u32) -> u8;
    fn set_word(&mut self, at: u32, value: u32);
    /// The text of the CExoString at `at` (up to its NUL; empty without a buffer).
    fn exo_text(&mut self, at: u32) -> Vec<u8>;
    fn fx(&mut self, function: u32, args: &[u32]) -> u32;
    fn attach_model(&mut self, model: u32, parent: u32, node: &[u8]);
    /// A non-virtual function of another object ([`call`]) with its dwords.
    fn call(&mut self, function: u32, this: u32, args: &[u32]) -> u32;
    /// CSWCObject::EnableBumpedOutShell(the CResRef's 16 bytes, the bump) (0x7f2450).
    fn object_shell_on(&mut self, object: u32, name: &ResRef, bump: u32);
    fn client_options(&mut self, app: u32) -> u32;
    fn player_creature(&mut self, app: u32) -> u32;
    fn module(&mut self, app: u32) -> u32;
    fn module_camera(&mut self, app: u32) -> u32;
    fn item_by_id(&mut self, app: u32, id: u32) -> u32;
    fn paused_by_combat(&mut self, app: u32) -> u32;
    fn object_array(&mut self, app: u32) -> u32;
    fn object_by_id(&mut self, app: u32, id: u32) -> u32;
    /// CGameObjectArray::GetGameObject(id, &out): the byte it answers and the object it writes.
    fn game_object(&mut self, array: u32, id: u32) -> (u8, u32);
    /// CSWCCreature::GetEquippedItemID(slot).
    fn equipped_item_id(&mut self, creature: u32, slot: u32) -> u32;
    fn as_client_object(&mut self, object: u32) -> u32;
    fn as_creature(&mut self, object: u32) -> u32;
    fn as_placeable(&mut self, object: u32) -> u32;
    fn as_door(&mut self, object: u32) -> u32;
    fn object_model(&mut self, object: u32, kind: u8) -> u32;
    fn object_hilite(&mut self, object: u32, colour: u32, slot: u32, third: u32, flag: u32);
    /// The anim base's dispatch table (UnloadModel).
    fn anim_unload(&mut self, anim: u32);
    fn gob_play(&mut self, gob: u32, name: &[u8], speed: u32, flags: u32, start: u32) -> u32;
    fn gob_length(&mut self, gob: u32, name: &[u8]) -> u32;
    fn gob_attach(&mut self, gob: u32, parent: u32, node: Option<&[u8]>, mode: u32);
    fn gob_scene(&mut self, gob: u32, scene: u32);
    fn gob_c4(&mut self, gob: u32, value: u32);
    fn gob_e4(&mut self, gob: u32);
    fn gob_delete(&mut self, gob: u32);
    fn gob_node(&mut self, gob: u32, slot: u32, name: &[u8]) -> (u32, [u32; 3], [u32; 4]);
    fn gob_set_node(&mut self, gob: u32, name: &[u8], position: [u32; 3], orientation: [u32; 4]);
    fn gob_has_node(&mut self, gob: u32, name: &[u8]) -> u32;
    fn gob_reference(&mut self, gob: u32, target: u32, node: &[u8]);
    fn gob_shell(&mut self, gob: u32, name: &[u8], bump: u32);
    fn gob_shell_off(&mut self, gob: u32);
    fn new_aur_object(&mut self, name: &[u8], kind: &[u8]) -> u32;
    fn string_by_label(&mut self, table: u32, label: &[u8], column: &[u8]) -> (Vec<u8>, bool);
    fn string_by_label_at(&mut self, table: u32, label: &[u8], column: u32) -> (Vec<u8>, bool);
    fn string_at_named(&mut self, table: u32, row: u32, column: &[u8]) -> (Vec<u8>, bool);
    fn int_by_label(&mut self, table: u32, label: &[u8], column: &[u8]) -> (u32, bool);
    fn int_by_label_at(&mut self, table: u32, label: &[u8], column: u32) -> (u32, bool);
    fn int_at(&mut self, table: u32, row: u32, column: u32) -> (u32, bool);
    fn float_by_label_at(&mut self, table: u32, label: &[u8], column: u32) -> (u32, bool);
    #[allow(clippy::too_many_arguments)]
    fn play_one_shot(&mut self, sound: u32, name: &ResRef, position: [u32; 3], height: u32, group: u32, second: u32, third: u32, fourth: u32, fifth: u32);
    #[allow(clippy::too_many_arguments)]
    fn play_one_shot_internal(&mut self, internal: u32, name: u32, position: [u32; 3], group: u8, second: u32, third: u8, fourth: u32, fifth: u32) -> u32;
    fn new_block(&mut self, size: u32) -> u32;
    fn sound_source_new(&mut self, block: u32, name: &ResRef) -> u32;
    /// A CExoSoundSource's deleting destructor.
    fn sound_source_delete(&mut self, source: u32);
    fn camera_get(&mut self, camera: u32) -> u32;
    fn camera_move(&mut self, camera: u32, value: u32, seconds: u32, flag: u32);
    fn camera_stop(&mut self, camera: u32, flag: u32);
    fn camera_set(&mut self, camera: u32, value: u32);
    fn camera_mode(&mut self, camera: u32) -> u32;
    fn mode_type(&mut self, mode: u32) -> u32;
}

fn set_u16(o: &mut Object, at: usize, v: u16) {
    o.bytes[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

/// The client app (the manager's +4).
fn app(h: &mut impl ObjHost) -> u32 {
    let manager = h.word(global::APP_MANAGER);
    h.word(manager.wrapping_add(4))
}

fn table(h: &mut impl ObjHost, offset: u32) -> u32 {
    let rules = h.word(global::RULES);
    let set = h.word(rules.wrapping_add(0x130));
    h.word(set.wrapping_add(offset))
}

const VISUALS: u32 = 0x1c;
const APPEARANCE: u32 = 0x10;

/// `CExoString(int)`: the decimal text of a visual.
pub fn label(visual: u16) -> Vec<u8> {
    visual.to_string().into_bytes()
}

/// under the chop control word, the low dword kept (the game's every
/// seconds-to-milliseconds): the product is exact at the x87's 53 bits; a NaN or a product out of the 64-bit range is
/// the integer indefinite, whose low dword is 0.
pub fn ms_of(bits: u32) -> u32 {
    let x = f64::from(f32::from_bits(through_x87(bits))) * 1000.0;
    if x.is_nan() || x >= 9_223_372_036_854_775_808.0 || x < -9_223_372_036_854_775_808.0 {
        return 0;
    }
    x.trunc() as i64 as u32
}

/// `fld dword a; fadd dword b; fstp dword` at the game's 53 bits (the rounding to 53 and then 24 bits is the single
/// rounding of a float sum): a NaN operand comes out quiet (the sound's height, 1.5 where the effects call it, is
/// never one).
pub fn x87_add(a: u32, b: u32) -> u32 {
    let (fa, fb) = (f32::from_bits(a), f32::from_bits(b));
    if fa.is_nan() {
        return through_x87(a);
    }
    if fb.is_nan() {
        return through_x87(b);
    }
    (fa + fb).to_bits()
}

fn node_name(h: &mut impl ObjHost, placeable: u32, door: u32, names: (&[u8], &[u8], &[u8])) -> Vec<u8> {
    let (plain, placeable_suffix, door_suffix) = names;
    if placeable != 0 {
        let mut t = h.exo_text(placeable.wrapping_add(0x148));
        t.extend_from_slice(placeable_suffix);
        t
    } else if door != 0 {
        let mut t = h.exo_text(door.wrapping_add(0x134));
        t.extend_from_slice(door_suffix);
        t
    } else {
        plain.to_vec()
    }
}

/// The names of a slot's node (root, impact, head).
pub fn slot_names(slot: usize) -> (&'static [u8], &'static [u8], &'static [u8]) {
    match slot {
        0 => (b"root", b"_ground", b"grnd"),
        1 => (b"impact", b"_impact", b"impc"),
        _ => (b"talkdummy", b"_head_hit", b"hhit"),
    }
}

/// The names of the beam's source node by LoadVisualEffect's seventh argument.
pub fn source_names(flag: u8) -> (&'static [u8], &'static [u8], &'static [u8]) {
    match flag {
        0 => (b"handconjure", b"_hand", b"impc"),
        1 => (b"impact", b"_impact", b"impc"),
        2 => (b"headconjure", b"_head", b"impc"),
        3 => (b"lhand", b"_ground", b"grnd"),
        4 => (b"rhand", b"_ground", b"grnd"),
        _ => (b"root", b"_ground", b"grnd"),
    }
}

/// The names of the node on the object by LoadVisualEffect's eighth argument.
pub fn target_names(flag: u8) -> (&'static [u8], &'static [u8], &'static [u8]) {
    if flag <= 1 { (b"impact", b"_impact", b"impc") } else { (b"root", b"_ground", b"grnd") }
}

pub fn construct(o: &mut Object, source: &mut Exo, target: &mut Exo) {
    for i in 0..9 {
        o.set_u32(off::COLOURS + 4 * i, 0);
    }
    *source = Exo::default();
    *target = Exo::default();
    o.bytes[off::SOURCE..off::SOURCE + 16].fill(0);
    for i in 0..3 {
        o.set_u32(off::EXTRA + 4 * i, 0);
    }
    source.assign(b"");
    for at in [off::OBJECT_ID, off::OTHER_ID, off::THIRD_ID] {
        o.set_u32(at, INVALID);
    }
    for i in 0..3 {
        o.set_u32(off::MODELS + 4 * i, 0);
        o.set_u32(off::SECOND_MODELS + 4 * i, 0);
        o.set_u32(off::TIMERS + 4 * i, 0);
        set_u16(o, off::STATES + 2 * i, 0);
        o.set_u32(off::CLEARED_60 + 4 * i, 0);
        set_u16(o, off::CLEARED_6C + 2 * i, 0);
    }
    for at in [off::IMPACT, off::DURATION, off::CESSATION, off::VISUAL] {
        set_u16(o, at, 0);
    }
    for at in [off::SHOWN, off::GONE, off::GONE + 4, off::GONE + 8, off::DONE, off::LINGER, off::LINGER + 4, off::LINGER + 8, off::PROG_MS] {
        o.set_u32(at, 0);
    }
    o.set_u8(off::PHASE, 0);
    o.set_u8(off::PULSE, 0);
    for at in [off::PROG_MODEL, off::FRESH, off::STOPPED] {
        o.set_u32(at, 0);
    }
    o.set_u32(off::ALPHA, 0x3f80_0000);
    o.set_u32(off::BASE_ALPHA, 0);
    o.set_u32(off::FLAG_D4, 0);
    o.set_u8(off::PRIORITY, 0);
    o.set_u8(off::CLASS, 0);
    for i in 0..7 {
        o.set_u32(off::CLEARED_DC + 4 * i, 0);
    }
    o.set_u8(off::ON_HEAD, 0);
}

/// LoadVisualEffect's arguments after the visual: AddVisualEffect's once flag (0 kept), the object's, the other
/// object's and the third object's ids, the beam's two body-part bytes and the three words kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Load {
    pub visual: u16,
    pub once: u32,
    pub object: u32,
    pub other: u32,
    pub third: u32,
    pub source_flag: u8,
    pub target_flag: u8,
    pub extra: [u32; 3],
}

/// The low-quality and low-violence swaps of one of LoadVisualEffect's names (the client options' first dword bit 7
/// clear: the row's LowQuality label replaces the name; their byte below 2: the LowViolence label does, or for
/// the impact and the root the name read from that label's row). `reread` reads the name again from a row.
fn swaps(h: &mut impl ObjHost, table: u32, row: &[u8], name: &mut Vec<u8>, reread: impl FnOnce(&mut ReadName, &[u8], &mut Vec<u8>)) {
    let app_ = app(h);
    let options = h.client_options(app_);
    if (h.word(options) >> 7) & 1 == 0 {
        let (text, found) = h.string_by_label(table, row, b"LowQuality");
        if found {
            *name = text;
        }
    }
    let app_ = app(h);
    let options = h.client_options(app_);
    if h.byte(options.wrapping_add(0x7a)) < 2 {
        let (low, found) = h.string_by_label(table, row, b"LowViolence");
        if found {
            let mut read = |label: &[u8], column: &[u8]| h.string_by_label(table, label, column).0;
            reread(&mut read, &low, name);
        }
    }
}

/// A name read from a row (its label) and a column (its name), as the swaps and the roots read them.
type ReadName<'a> = dyn FnMut(&[u8], &[u8]) -> Vec<u8> + 'a;

/// The root model's name by the size (H above 4, then still empty L above 3, then M above 0), read from `from`'s row.
fn roots(size: i32, read: &mut ReadName, from: &[u8], root: &mut Vec<u8>) {
    if size > 4 {
        *root = read(from, b"Imp_Root_H_Node");
    }
    if size > 3 && root.is_empty() {
        *root = read(from, b"Imp_Root_L_Node");
    }
    if size > 0 && root.is_empty() {
        *root = read(from, b"Imp_Root_M_Node");
    }
}

pub fn load_visual_effect(o: &mut Object, source: &mut Exo, target: &mut Exo, h: &mut impl ObjHost, a: &Load) -> u32 {
    set_u16(o, off::VISUAL, a.visual);
    o.set_u32(off::OBJECT_ID, a.object);
    o.set_u32(off::OTHER_ID, a.other);
    o.set_u32(off::THIRD_ID, a.third);
    let object = h.fx(fx::TARGET, &[]);
    if object == 0 {
        return 0;
    }
    let other = h.fx(fx::OTHER, &[]);
    let row = label(a.visual);
    let visuals = table(h, VISUALS);
    let _type_fd = h.string_by_label(visuals, &row, b"Type_FD");
    let visuals = table(h, VISUALS);
    let (mut headcon, _) = h.string_by_label(visuals, &row, b"Imp_HeadCon_Node");
    if !headcon.is_empty() {
        let visuals = table(h, VISUALS);
        swaps(h, visuals, &row, &mut headcon, |_, low, name| *name = low.to_vec());
    }
    let visuals = table(h, VISUALS);
    let (mut impact, _) = h.string_by_label(visuals, &row, b"Imp_Impact_Node");
    if !impact.is_empty() {
        let visuals = table(h, VISUALS);
        swaps(h, visuals, &row, &mut impact, |read, low, name| *name = read(low, b"Imp_Impact_Node"));
    }
    let creature = h.as_creature(object);
    let size = if creature == 0 {
        3
    } else {
        let stats = h.word(creature.wrapping_add(0x224));
        let row_index = h.half(stats.wrapping_add(0x18));
        let appearance = table(h, APPEARANCE);
        let column = h.word(global::SIZE_CATEGORY);
        let (value, found) = h.int_at(appearance, u32::from(row_index), column);
        if found { value as i32 } else { 3 }
    };
    let mut root = Vec::new();
    {
        let visuals = table(h, VISUALS);
        let mut read = |label: &[u8], column: &[u8]| h.string_by_label(visuals, label, column).0;
        roots(size, &mut read, &row, &mut root);
    }
    if !root.is_empty() {
        let visuals = table(h, VISUALS);
        swaps(h, visuals, &row, &mut root, |read, low, name| roots(size, read, low, name));
    }
    let (mut codes, mut found) = ([0u32; 3], [false; 3]);
    if root.is_empty() {
        for (i, column) in [&b"ProgFX_Impact"[..], b"ProgFX_Duration", b"ProgFX_Cessation"].into_iter().enumerate() {
            let visuals = table(h, VISUALS);
            (codes[i], found[i]) = h.int_by_label(visuals, &row, column);
        }
    }
    let (placeable, door) = if other != 0 { (h.as_placeable(other), h.as_door(other)) } else { (0, 0) };
    let name = node_name(h, placeable, door, source_names(a.source_flag));
    source.assign(&name);
    let placeable = h.as_placeable(object);
    let door = h.as_door(object);
    let name = node_name(h, placeable, door, target_names(a.target_flag));
    target.assign(&name);
    if other != 0 {
        let gob = h.object_model(other, 0xff);
        if gob != 0 && h.gob_has_node(gob, source.cstr()) == 0 {
            source.assign(b"root");
        }
    }
    let gob = h.object_model(object, 0xff);
    if gob != 0 && h.gob_has_node(gob, target.cstr()) == 0 {
        target.assign(b"root");
    }
    for i in 0..3 {
        o.set_u32(off::EXTRA + 4 * i, a.extra[i]);
    }
    for at in [off::IMPACT, off::DURATION, off::CESSATION] {
        set_u16(o, at, 0xffff);
    }
    for i in 0..3 {
        o.set_u32(off::GONE + 4 * i, 1);
    }
    o.set_u8(off::KEPT, u8::from(a.once == 0));
    if found[0] {
        set_u16(o, off::IMPACT, codes[0] as u16);
    }
    if a.once == 0 {
        if found[1] {
            set_u16(o, off::DURATION, codes[1] as u16);
        }
        if found[2] {
            set_u16(o, off::CESSATION, codes[2] as u16);
        }
    }
    for (slot, (name, kind)) in [(&root, &b"fxground"[..]), (&impact, b"fximpact"), (&headcon, b"fxhead")].into_iter().enumerate() {
        if name.is_empty() {
            continue;
        }
        let model = h.new_aur_object(name, kind);
        o.set_u32(off::MODELS + 4 * slot, model);
        if model != 0 {
            o.set_u32(off::GONE + 4 * slot, 0);
            h.gob_c4(model, 3);
            h.gob_e4(model);
        }
    }
    o.set_u32(off::PROG_MS, 0);
    let (a0, a2, a4) = (o.u16(off::IMPACT), o.u16(off::DURATION), o.u16(off::CESSATION));
    if a0 == 0xffff {
        if a2 == 0xffff && a4 != 0xffff {
            let ms = h.fx(fx::CESSATION_MS, &[u32::from(a4)]);
            o.set_u32(off::PROG_MS, ms);
        }
    } else {
        let ms = h.fx(fx::IMPACT_MS, &[u32::from(a0)]);
        o.set_u32(off::PROG_MS, ms);
    }
    o.set_u32(off::FRESH, 1);
    o.set_u32(off::STARTED, 0);
    1
}

/// UnloadVisualEffect: the programmatic model freed, then each slot's model and its second
/// model deleted and cleared.
pub fn unload(o: &mut Object, h: &mut impl ObjHost) {
    h.fx(fx::FREE_PROG, &[]);
    for i in 0..3 {
        for at in [off::MODELS + 4 * i, off::SECOND_MODELS + 4 * i] {
            let g = o.u32(at);
            if g != 0 {
                h.gob_delete(g);
                o.set_u32(at, 0);
            }
        }
    }
}

fn end_sound(o: &mut Object, h: &mut impl ObjHost) {
    let s = o.u32(off::SOUND);
    if s != 0 {
        h.call(call::SOUND_DECREF, s, &[]);
        let s = o.u32(off::SOUND);
        if s != 0 {
            h.sound_source_delete(s);
        }
        o.set_u32(off::SOUND, 0);
    }
}

/// The code of the running programmatic phase.
fn running(o: &Object) -> Option<u16> {
    match o.u8(off::PHASE) {
        1 => Some(o.u16(off::IMPACT)),
        2 => Some(o.u16(off::DURATION)),
        3 => Some(o.u16(off::CESSATION)),
        _ => None,
    }
}

/// the unload with the removal: the running phase's programmatic effect removed (not for
/// a code of 0xffff), UnloadVisualEffect, the phase and the class cleared, the looping sound ended.
pub fn unload_all(o: &mut Object, h: &mut impl ObjHost) {
    if let Some(code) = running(o)
        && code != 0xffff
    {
        h.fx(fx::REMOVE, &[u32::from(code)]);
    }
    h.fx(fx::UNLOAD, &[]);
    o.set_u8(off::PHASE, 0);
    o.set_u8(off::CLASS, 0);
    end_sound(o, h);
}

/// The slots' models hung on the object's model: each present slot's node by
/// [`slot_names`] and AttachVFXModelToTargetModel; the head's on the head's model (GetModel 0xfe) when the object's
/// anim base is the body-and-head kind. The node's text stays in `node`.
fn attach_slots(o: &Object, h: &mut impl ObjHost, object: u32, gob: u32, placeable: u32, door: u32, node: &mut Exo) {
    for slot in 0..3 {
        let model = o.u32(off::MODELS + 4 * slot);
        if model == 0 {
            continue;
        }
        let name = node_name(h, placeable, door, slot_names(slot));
        node.assign(&name);
        let parent = if slot == 2 {
            let anim = h.word(object.wrapping_add(0x68));
            if anim == 0 || h.byte(anim.wrapping_add(0xc4)) != 3 { gob } else { h.object_model(object, 0xfe) }
        } else {
            gob
        };
        h.attach_model(model, parent, &node.text_or_empty());
    }
}

impl Exo {
    /// The text CStr gives (empty without a buffer).
    pub fn text_or_empty(&self) -> Vec<u8> {
        self.cstr().to_vec()
    }
}

pub fn show(o: &mut Object, h: &mut impl ObjHost, force: u32) -> u32 {
    if force == 0 && o.u32(off::SHOWN) != 0 {
        return 1;
    }
    let app_ = app(h);
    let array = h.object_array(app_);
    if array == 0 {
        return 0;
    }
    let (answer, game) = h.game_object(array, o.u32(off::OBJECT_ID));
    if answer != h.byte(global::FOUND) {
        return 0;
    }
    let object = h.as_client_object(game);
    let gob = h.object_model(object, 0xff);
    let mut node = Exo::default();
    let placeable = h.as_placeable(object);
    let door = h.as_door(object);
    attach_slots(o, h, object, gob, placeable, door, &mut node);
    let prog = o.u32(off::PROG_MODEL);
    if prog != 0 {
        let placeable = h.as_placeable(object);
        let name = node_name(h, placeable, door, slot_names(0));
        node.assign(&name);
        h.gob_attach(prog, gob, Some(node.cstr()), 0);
    }
    o.set_u32(off::SHOWN, 1);
    o.set_u32(off::ATTACHED, 1);
    if let Some(code) = running(o)
        && code != 0xffff
    {
        h.fx(fx::APPLY, &[u32::from(code)]);
    }
    1
}

/// IsDone: the three models gone, stopped and no programmatic phase.
pub fn is_done(o: &Object) -> u32 {
    let gone = (0..3).all(|i| o.u32(off::GONE + 4 * i) != 0);
    u32::from(gone && o.u32(off::STOPPED) != 0 && o.u8(off::PHASE) == 0)
}

/// A programmatic phase begun (StartVisualEffect, the frame, the stop): the old model freed (`free`), the code's
/// model loaded and applied.
fn begin(h: &mut impl ObjHost, code: u16, free: bool) {
    if free {
        h.fx(fx::FREE_PROG, &[]);
    }
    h.fx(fx::LOAD_PROG, &[u32::from(code)]);
    h.fx(fx::APPLY, &[u32::from(code)]);
}

/// The hard-coded class of a code, its byte.
fn class(h: &mut impl ObjHost, code: u16) -> u8 {
    h.fx(fx::CLASS, &[u32::from(code)]) as u8
}

pub fn start(o: &mut Object, h: &mut impl ObjHost) {
    if o.u32(off::FRESH) == 0 || o.u32(off::STOPPED) != 0 {
        return;
    }
    let mut nothing = true;
    for i in 0..3 {
        o.set_u32(off::TIMERS + 4 * i, 0);
        let model = o.u32(off::MODELS + 4 * i);
        if model == 0 {
            continue;
        }
        nothing = false;
        if h.gob_play(model, b"impact", 0x3f80_0000, 1, 0) == 0 {
            if o.u8(off::KEPT) == 1 {
                set_u16(o, off::STATES + 2 * i, 2);
                h.gob_play(model, b"duration", 0x3f80_0000, 0, 0);
            } else {
                set_u16(o, off::STATES + 2 * i, 1);
                o.set_u32(off::TIMERS + 4 * i, 1000);
            }
        } else {
            set_u16(o, off::STATES + 2 * i, 1);
            let length = h.gob_length(model, b"impact");
            o.set_u32(off::TIMERS + 4 * i, ms_of(length));
        }
    }
    o.set_u8(off::PHASE, 0);
    let (a0, a2, a4) = (o.u16(off::IMPACT), o.u16(off::DURATION), o.u16(off::CESSATION));
    if a0 != 0xffff {
        begin(h, a0, true);
        o.set_u8(off::PHASE, 1);
        let c = class(h, a0);
        o.set_u8(off::CLASS, c);
        let ms = h.fx(fx::IMPACT_MS, &[u32::from(a0)]);
        o.set_u32(off::PROG_MS, ms);
        nothing = false;
    } else if a2 != 0xffff {
        begin(h, a2, true);
        o.set_u8(off::PHASE, 2);
        let c = class(h, a2);
        o.set_u8(off::CLASS, c);
        nothing = false;
    } else if a4 != 0xffff {
        begin(h, a4, true);
        o.set_u8(off::PHASE, 3);
        let c = class(h, a4);
        o.set_u8(off::CLASS, c);
        let ms = h.fx(fx::CESSATION_MS, &[u32::from(a4)]);
        o.set_u32(off::PROG_MS, ms);
        nothing = false;
    }
    let row = label(o.u16(off::VISUAL));
    if o.u8(off::PRIORITY) == 0 {
        let visuals = table(h, VISUALS);
        let column = h.word(global::SHAKE_TYPE);
        let (kind, found) = h.int_by_label_at(visuals, &row, column);
        let kind = if found { kind } else { 0 };
        let visuals = table(h, VISUALS);
        let column = h.word(global::SHAKE_DURATION);
        let (duration, found) = h.float_by_label_at(visuals, &row, column);
        let duration = if found { duration } else { 0 };
        let visuals = table(h, VISUALS);
        let column = h.word(global::SHAKE_DELAY);
        let (delay, found) = h.float_by_label_at(visuals, &row, column);
        let delay = if found { delay } else { 0 };
        if kind == 1 {
            let app_ = app(h);
            let ms = ms_of(delay);
            let module = h.module(app_);
            h.call(call::SHAKE_ONE, module, &[ms]);
        } else if kind == 2 {
            let app_ = app(h);
            let (duration_ms, delay_ms) = (ms_of(duration), ms_of(delay));
            let module = h.module(app_);
            h.call(call::SHAKE_CAMERA, module, &[delay_ms, duration_ms]);
        }
    }
    let object = h.fx(fx::TARGET, &[]);
    let visuals = table(h, VISUALS);
    let column = h.word(global::SOUND_IMPACT);
    let (mut once, found) = h.string_by_label_at(visuals, &row, column);
    if !found {
        once.clear();
    }
    let visuals = table(h, VISUALS);
    let column = h.word(global::SOUND_DURATION);
    let (mut looping, found) = h.string_by_label_at(visuals, &row, column);
    if !found {
        looping.clear();
    }
    if object != 0 && !once.is_empty() {
        let at = [0, 4, 8].map(|k| h.word(object.wrapping_add(0x24 + k)));
        let sound = h.word(global::SOUND);
        h.play_one_shot(sound, &ResRef::from_exo(&once), at, 0x3fc0_0000, 0xd, 0, 0, 0, 0);
    }
    if !looping.is_empty() {
        let block = h.new_block(8);
        let source = if block != 0 { h.sound_source_new(block, &ResRef::from_exo(&looping)) } else { 0 };
        o.set_u32(off::SOUND, source);
        if source != 0 {
            h.call(call::SOUND_SET_3D, source, &[1]);
            h.call(call::SOUND_PRIORITY, source, &[0xd]);
            h.call(call::SOUND_LOOPING, source, &[1]);
            h.call(call::SOUND_PLAY, source, &[]);
        }
    }
    o.set_u32(off::FRESH, 0);
    if nothing {
        o.set_u32(off::STOPPED, 1);
    }
    if o.u32(off::STARTED) == 0 {
        h.fx(fx::RUMBLE, &[]);
        o.set_u32(off::STARTED, 1);
    }
}

/// Whether two codes are both lights (300-399), as the stop compares them unsigned.
fn both_lights(a2: u16, a4: u16) -> bool {
    (300..=399).contains(&a2) && (300..=399).contains(&a4)
}

pub fn stop(o: &mut Object, h: &mut impl ObjHost, stop: u32) {
    if o.u32(off::FRESH) != 0 {
        o.set_u32(off::STOPPED, stop);
        return;
    }
    o.set_u32(off::FRESH, 1);
    o.set_u32(off::STOPPED, stop);
    let mut cessation = false;
    for i in 0..3 {
        o.set_u32(off::TIMERS + 4 * i, 0);
        let model = o.u32(off::MODELS + 4 * i);
        if model == 0 {
            continue;
        }
        let length = h.gob_length(model, b"cessation");
        if h.gob_play(model, b"cessation", 0x3f80_0000, 1, 0) == 0 {
            o.set_u32(off::GONE, 1);
        } else {
            set_u16(o, off::STATES + 2 * i, 3);
            let ms = ms_of(length);
            o.set_u32(off::TIMERS + 4 * i, ms);
            o.set_u32(off::LINGER, ms.wrapping_add(3000));
            cessation = true;
        }
    }
    if stop != 0 && !cessation {
        o.set_u32(off::DONE, 1);
    }
    let (a0, a2, a4) = (o.u16(off::IMPACT), o.u16(off::DURATION), o.u16(off::CESSATION));
    let lights = both_lights(a2, a4);
    match o.u8(off::PHASE) {
        2 => {
            if !lights {
                h.fx(fx::REMOVE, &[u32::from(a2)]);
                h.fx(fx::FREE_PROG, &[]);
            }
            if o.u16(off::CESSATION) == 0xffff {
                o.set_u8(off::PHASE, 0);
            } else {
                o.set_u8(off::PHASE, 3);
                let c = class(h, o.u16(off::CESSATION));
                o.set_u8(off::CLASS, c);
                let ms = h.fx(fx::CESSATION_MS, &[u32::from(o.u16(off::CESSATION))]);
                o.set_u32(off::PROG_MS, ms);
            }
        }
        1 => {
            h.fx(fx::REMOVE, &[u32::from(a0)]);
            h.fx(fx::FREE_PROG, &[]);
        }
        _ => {}
    }
    if a4 != 0xffff {
        if !lights {
            h.fx(fx::LOAD_PROG, &[u32::from(a4)]);
        }
        h.fx(fx::APPLY, &[u32::from(a4)]);
    }
    let object = h.fx(fx::TARGET, &[]);
    let row = label(o.u16(off::VISUAL));
    let visuals = table(h, VISUALS);
    let (mut name, found) = h.string_by_label(visuals, &row, b"SoundCessation");
    if !found {
        name.clear();
    }
    if object != 0 && !name.is_empty() {
        let at = [0, 4, 8].map(|k| h.word(object.wrapping_add(0x24 + k)));
        let sound = h.word(global::SOUND);
        h.play_one_shot(sound, &ResRef::from_exo(&name), at, 0x3fc0_0000, 0xd, 0, 0, 0, 0);
    }
    end_sound(o, h);
    if o.u32(off::ATTACHED) == 0 {
        h.fx(fx::DETACH, &[]);
    }
}

/// : the first slot whose model it is lingers 3000 ms.
pub fn linger(o: &mut Object, model: u32) {
    for i in 0..3 {
        if model == o.u32(off::MODELS + 4 * i) {
            o.set_u32(off::LINGER + 4 * i, 3000);
            return;
        }
    }
}

pub fn impact_ms(o: &Object, h: &mut impl ObjHost, code: u16) -> u32 {
    if code == 0xffff {
        return 0;
    }
    let prog = o.u32(off::PROG_MODEL);
    if prog == 0 || code != 0x4b1 {
        return 1000;
    }
    ms_of(h.gob_length(prog, b"impact"))
}

pub fn cessation_ms(code: u16) -> u32 {
    if code == 0xffff { 0 } else { 1000 }
}

pub fn update(h: &mut impl ObjHost, code: u16, ms: u32) {
    match code {
        400..500 => {
            h.fx(fx::UPDATE_400, &[ms]);
        }
        500..600 => {
            h.fx(fx::UPDATE_500, &[ms]);
        }
        0x5dc..0x640 => {
            h.fx(fx::UPDATE_1500, &[u32::from(code), ms]);
        }
        0x640..0x6a4 => {
            h.fx(fx::UPDATE_1600, &[ms]);
        }
        _ => {}
    }
}

pub fn frame(o: &mut Object, h: &mut impl ObjHost, ms: u32) {
    let object = h.fx(fx::TARGET, &[]);
    if object == 0 {
        return;
    }
    let phase = o.u8(off::PHASE);
    if phase == 1 || phase == 3 {
        if ms < o.u32(off::PROG_MS) {
            o.set_u32(off::PROG_MS, o.u32(off::PROG_MS).wrapping_sub(ms));
            if o.u32(off::SHOWN) != 0 && o.u32(off::ATTACHED) != 0 {
                if o.u32(off::STOPPED) == 0 && o.u8(off::PHASE) == 1 {
                    h.fx(fx::UPDATE, &[u32::from(o.u16(off::IMPACT)), ms]);
                } else if o.u8(off::PHASE) == 3 {
                    h.fx(fx::UPDATE, &[u32::from(o.u16(off::CESSATION)), ms]);
                }
            }
        } else {
            o.set_u32(off::PROG_MS, 0);
            if o.u8(off::PHASE) == 1 {
                h.fx(fx::REMOVE, &[u32::from(o.u16(off::IMPACT))]);
                h.fx(fx::FREE_PROG, &[]);
                if o.u8(off::KEPT) == 0 {
                    o.set_u8(off::PHASE, 0);
                    o.set_u32(off::STOPPED, 1);
                } else if o.u32(off::STOPPED) == 0 {
                    o.set_u8(off::PHASE, 2);
                    let c = class(h, o.u16(off::DURATION));
                    o.set_u8(off::CLASS, c);
                    begin(h, o.u16(off::DURATION), false);
                    if o.u32(off::ATTACHED) == 0 {
                        h.fx(fx::DETACH, &[]);
                    }
                }
            } else if o.u8(off::PHASE) == 3 {
                if o.u32(off::ATTACHED) != 0 {
                    h.fx(fx::REMOVE, &[u32::from(o.u16(off::CESSATION))]);
                }
                h.fx(fx::FREE_PROG, &[]);
                o.set_u8(off::PHASE, 0);
            }
        }
    } else if phase == 2 && o.u32(off::SHOWN) != 0 && o.u32(off::ATTACHED) != 0 && o.u32(off::STOPPED) == 0 {
        h.fx(fx::UPDATE, &[u32::from(o.u16(off::DURATION)), ms]);
    }
    for i in 0..3 {
        let at = off::TIMERS + 4 * i;
        if o.u32(at) == 0 {
            continue;
        }
        if ms < o.u32(at) {
            o.set_u32(at, o.u32(at).wrapping_sub(ms));
            continue;
        }
        o.set_u32(at, 0);
        let model = o.u32(off::MODELS + 4 * i);
        match o.u16(off::STATES + 2 * i) {
            1 => {
                if o.u8(off::KEPT) == 0 {
                    h.fx(fx::LINGER, &[model]);
                    o.set_u32(off::DONE, 1);
                    o.set_u32(off::STOPPED, 1);
                } else {
                    set_u16(o, off::STATES + 2 * i, 2);
                    h.gob_play(model, b"duration", 0x3f80_0000, 0, 0);
                }
            }
            3 => {
                h.fx(fx::LINGER, &[model]);
                o.set_u32(off::DONE, 1);
                o.set_u32(off::STOPPED, 1);
            }
            _ => {}
        }
    }
    let source = o.u32(off::SOUND);
    if source != 0 {
        h.call(call::SOUND_POSITION, source, &[object.wrapping_add(0x24), 0]);
    }
    if o.u32(off::DONE) == 0 {
        return;
    }
    for i in 0..3 {
        if o.u32(off::GONE + 4 * i) == 0 {
            let at = off::LINGER + 4 * i;
            if ms < o.u32(at) {
                o.set_u32(at, o.u32(at).wrapping_sub(ms));
            } else {
                o.set_u32(off::GONE + 4 * i, 1);
            }
        }
    }
}

pub fn load_prog(h: &mut impl ObjHost, code: u16) -> u32 {
    let f = match code {
        300..400 => fx::LOAD_LIGHT,
        400..500 => fx::LOAD_400,
        600..700 => fx::LOAD_BEAM,
        0x4b0..0x514 => fx::LOAD_SPELL,
        0x6a4..0x708 => fx::LOAD_ATTACHMENT,
        _ => return 1,
    };
    h.fx(f, &[u32::from(code)])
}

/// A programmatic model made (LoadBeam, LoadSpellVisual): kept; a beam's made one gets (3) and.
fn made(o: &mut Object, model: u32) -> bool {
    o.set_u32(off::PROG_MODEL, model);
    model != 0
}

pub fn load_beam(o: &mut Object, h: &mut impl ObjHost, code: u16) -> u32 {
    let name = crate::vfx::beam_model(code).unwrap_or("");
    let model = h.new_aur_object(name.as_bytes(), b"fxbeam");
    if made(o, model) {
        h.gob_c4(model, 3);
        h.gob_e4(model);
        1
    } else {
        0
    }
}

pub fn load_400(o: &mut Object, code: u16) -> u32 {
    if crate::vfx_ranges::starts_dimmed_400(code) {
        o.set_u32(off::BASE_ALPHA, 0x3f00_0000);
    }
    1
}

pub fn load_spell_visual(o: &mut Object, h: &mut impl ObjHost, code: u16) -> u32 {
    let model = match code.wrapping_sub(0x4b0) {
        0 | 1 => h.new_aur_object(b"v_fizzle_imp", b"fxfail"),
        2 => h.new_aur_object(b"v_fresist_imp", b"fxresist"),
        _ => return 0,
    };
    u32::from(made(o, model))
}

/// : the programmatic model detached, out of the scene, deleted and
/// cleared.
pub fn free_prog(o: &mut Object, h: &mut impl ObjHost) {
    let g = o.u32(off::PROG_MODEL);
    if g != 0 {
        h.gob_attach(g, 0, None, 0);
        h.gob_scene(g, 0);
        h.gob_delete(g);
        o.set_u32(off::PROG_MODEL, 0);
    }
}

pub fn object_at(o: &Object, h: &mut impl ObjHost, id_at: usize) -> u32 {
    let app_ = app(h);
    let game = h.object_by_id(app_, o.u32(id_at));
    if game == 0 { 0 } else { h.as_client_object(game) }
}

pub fn get_class(o: &Object) -> u8 {
    o.u8(off::CLASS)
}

pub fn class_of(code: u16) -> u8 {
    crate::vfx::progfx_class(code)
}

/// DetachVisualEffect: not attached; each present model detached and out of the scene
/// the programmatic model too, after, for a light (class 4) on the player's own creature in an area, that
/// area's shadowing lights updated.
pub fn detach(o: &mut Object, h: &mut impl ObjHost) {
    o.set_u32(off::ATTACHED, 0);
    for i in 0..3 {
        let g = o.u32(off::MODELS + 4 * i);
        if g != 0 {
            h.gob_attach(g, 0, None, 0);
            h.gob_scene(g, 0);
        }
    }
    let prog = o.u32(off::PROG_MODEL);
    if prog == 0 {
        return;
    }
    if h.fx(fx::GET_CLASS, &[]) as u8 == 4 {
        let object = h.fx(fx::TARGET, &[]);
        if object != 0 {
            let creature = h.as_creature(object);
            if creature != 0 {
                let app_ = app(h);
                let player = h.player_creature(app_);
                if creature == player {
                    let area = h.word(creature.wrapping_add(0x20));
                    if area != 0 {
                        h.call(call::UPDATE_SHADOWING_LIGHTS, area, &[]);
                    }
                }
            }
        }
    }
    let prog = o.u32(off::PROG_MODEL);
    h.gob_attach(prog, 0, None, 0);
    h.gob_scene(prog, 0);
}

pub fn reattach(o: &mut Object, h: &mut impl ObjHost, target: &Exo) {
    let object = h.fx(fx::TARGET, &[]);
    if object == 0 {
        return;
    }
    let gob = h.object_model(object, if o.u8(off::ON_HEAD) == 0 { 0xff } else { 0xfe });
    if gob == 0 {
        return;
    }
    o.set_u32(off::ATTACHED, 1);
    let placeable = h.as_placeable(object);
    let door = h.as_door(object);
    let mut node = Exo::default();
    attach_slots(o, h, object, gob, placeable, door, &mut node);
    let code = running(o).unwrap_or(0xffff);
    let prog = o.u32(off::PROG_MODEL);
    if prog != 0 {
        match code {
            600..700 => {
                h.fx(fx::BEAM_ATTACH, &[]);
            }
            300..400 => {
                h.fx(fx::LIGHT_ATTACH, &[]);
            }
            0x4b0..0x514 => {
                h.fx(fx::SPELL_VISUAL, &[u32::from(code)]);
            }
            _ => h.gob_attach(prog, gob, Some(target.cstr()), 0),
        }
    }
    let c = u32::from(code);
    match code {
        100..200 => {
            h.fx(fx::ENV_MAP, &[c]);
        }
        200..300 => {
            h.fx(fx::COLOUR, &[c]);
        }
        400..500 => {
            if code - 400 == 1 || code - 400 == 4 {
                h.call(call::SET_ALPHA, object, &[through_x87(o.u32(off::ALPHA)), 0xff]);
            } else {
                h.fx(fx::PULSE, &[c]);
            }
        }
        500..600 => h.object_hilite(object, o.field(0x18), 3, 0, 1),
        1000..1100 => {
            h.fx(fx::TEXTURE_REPLACE, &[c]);
        }
        0x578..0x5dc => {
            h.fx(fx::SHELL, &[c]);
        }
        0x708..0x76c => {
            h.fx(fx::DISTORTION, &[c]);
        }
        _ => {}
    }
}

pub fn attach_model(o: &Object, h: &mut impl ObjHost, model: u32, parent: u32, node: &[u8]) {
    let visuals = table(h, VISUALS);
    let (value, found) = h.int_by_label(visuals, &label(o.u16(off::VISUAL)), b"OrientationOff");
    let off_ = if found { value } else { 0 };
    if off_ == 0 {
        h.gob_attach(model, parent, Some(node), 0);
        return;
    }
    h.gob_attach(model, parent, Some(node), 3);
    let (_, position, _) = h.gob_node(model, 0x98, b"root");
    h.gob_set_node(model, b"root", position, [0x3f80_0000, 0, 0, 0]);
}

pub fn beam_attach(o: &Object, h: &mut impl ObjHost, source: &Exo, target: &Exo) {
    let object = h.fx(fx::TARGET, &[]);
    let other = h.fx(fx::OTHER, &[]);
    if object == 0 || other == 0 || o.u32(off::PROG_MODEL) == 0 {
        return;
    }
    let gob = h.object_model(other, 0xff);
    h.gob_attach(o.u32(off::PROG_MODEL), gob, Some(source.cstr()), 0);
    let gob = h.object_model(object, 0xff);
    h.gob_reference(o.u32(off::PROG_MODEL), gob, target.cstr());
}

pub fn apply_beam(o: &Object, h: &mut impl ObjHost) {
    h.fx(fx::BEAM_ATTACH, &[]);
    h.gob_play(o.u32(off::PROG_MODEL), b"cast01", 0x3f80_0000, 0, 0);
}

/// The quaternion turns 1202's model by: the vector from the object to the other object (each
/// component an x87 float difference), zero when its dot product (a float) is at most 1e-4 (the float as a double)
/// made unit, YawPitchRoll(Yaw(it), 0, 0).
pub fn facing(object_at: [u32; 3], other_at: [u32; 3]) -> [u32; 4] {
    let sub = |a: u32, b: u32| {
        let (fa, fb) = (f32::from_bits(a), f32::from_bits(b));
        // fld b; fsubr a: a - b at 53 bits, stored as a float (a NaN operand comes out quiet).
        if fb.is_nan() {
            through_x87(b)
        } else if fa.is_nan() {
            through_x87(a)
        } else {
            ((f64::from(fa) - f64::from(fb)) as f32).to_bits()
        }
    };
    let mut v = [0, 1, 2].map(|k| f32::from_bits(sub(other_at[k], object_at[k])));
    let [x, y, z] = v.map(f64::from);
    let dot = ((x * x + y * y) + z * z) as f32;
    if f64::from(dot) <= f64::from(1e-4f32) {
        v = [0.0; 3];
    }
    let n = tsl_items::spawn_bag::normalize(v);
    tsl_items::spawn_bag::yaw_pitch_roll(tsl_items::spawn_bag::yaw(n), 0.0, 0.0).map(f32::to_bits)
}

pub fn spell_visual(o: &Object, h: &mut impl ObjHost, target: &mut Exo, code: u16) {
    match code.wrapping_sub(0x4b0) {
        0 => target.assign(b"headconjure"),
        1 => target.assign(b"handconjure"),
        2 => target.assign(b"impact"),
        _ => {}
    }
    let prog = o.u32(off::PROG_MODEL);
    if prog == 0 {
        return;
    }
    if code.wrapping_sub(0x4b0) == 2 {
        let other = h.fx(fx::OTHER, &[]);
        let object = h.fx(fx::TARGET, &[]);
        let (_, position, mut orientation) = h.gob_node(prog, 0x98, b"root");
        if other != 0 && object != 0 {
            let other_at = [0, 4, 8].map(|k| h.word(other.wrapping_add(0x24 + k)));
            let object_at = [0, 4, 8].map(|k| h.word(object.wrapping_add(0x24 + k)));
            orientation = facing(object_at, other_at);
        }
        h.gob_set_node(prog, b"root", position, orientation);
        let object = h.fx(fx::TARGET, &[]);
        let gob = h.object_model(object, 0xff);
        h.gob_attach(prog, gob, Some(target.cstr()), 3);
    } else {
        let object = h.fx(fx::TARGET, &[]);
        let gob = h.object_model(object, 0xff);
        h.gob_attach(prog, gob, Some(target.cstr()), 0);
    }
    h.gob_play(prog, b"impact", 0x3f80_0000, 1, 0);
}

pub fn apply_700(h: &mut impl ObjHost) {
    let app_ = app(h);
    let options = h.client_options(app_);
    if h.byte(options.wrapping_add(0x7a)) < 2 {
        return;
    }
    let object = h.fx(fx::TARGET, &[]);
    if object == 0 {
        return;
    }
    let creature = h.as_creature(object);
    if creature != 0 {
        h.call(call::VOID_RETURN, creature, &[]);
    }
    let anim = h.word(object.wrapping_add(0x68));
    h.anim_unload(anim);
}

pub fn apply_chunk(h: &mut impl ObjHost) {
    let app_ = app(h);
    let options = h.client_options(app_);
    if h.byte(options.wrapping_add(0x7a)) < 2 {
        return;
    }
    let object = h.fx(fx::TARGET, &[]);
    let area = h.word(object.wrapping_add(0x20));
    if object == 0 || area == 0 {
        return;
    }
    let creature = h.as_creature(object);
    if creature == 0 {
        return;
    }
    if h.object_model(creature, 0xff) != 0 {
        let gob = h.object_model(creature, 0xff);
        h.gob_node(gob, 0xa0, b"impact");
    }
    let stats = h.word(creature.wrapping_add(0x224));
    let row = h.half(stats.wrapping_add(0x18));
    let appearance = table(h, APPEARANCE);
    h.string_at_named(appearance, u32::from(row), b"bloodcolr");
    let stats = h.word(creature.wrapping_add(0x224));
    let row = h.half(stats.wrapping_add(0x18));
    let appearance = table(h, APPEARANCE);
    let column = h.word(global::SIZE_CATEGORY);
    h.int_at(appearance, u32::from(row), column);
}

/// The player's creature and the object, each found, and their ids (+4).
fn player_and_object(h: &mut impl ObjHost) -> (u32, u32) {
    let app_ = app(h);
    let player = h.player_creature(app_);
    let object = h.fx(fx::TARGET, &[]);
    (player, object)
}

/// The camera's current mode of type 0x106a.
fn camera_mode(h: &mut impl ObjHost) -> u32 {
    let app_ = app(h);
    let camera = h.module_camera(app_);
    h.camera_mode(camera)
}

pub fn apply_1500(o: &mut Object, h: &mut impl ObjHost, code: u16) {
    let (player, object) = player_and_object(h);
    if player == 0 || object == 0 {
        return;
    }
    if h.word(player.wrapping_add(4)) != h.word(object.wrapping_add(4)) {
        return;
    }
    let app_ = app(h);
    let camera = h.module_camera(app_);
    if camera == 0 || code != 0x5dc {
        return;
    }
    let value = h.camera_get(camera);
    o.set_u32(off::CAMERA_VALUE, through_x87(value));
    let mode = camera_mode(h);
    if mode != 0 && h.mode_type(mode) == 0x106a {
        let held = h.word(mode.wrapping_add(0x16c));
        o.set_u32(off::CAMERA_HELD, through_x87(held));
        h.set_word(mode.wrapping_add(0x84), 1);
    }
    if mode != 0 {
        h.mode_type(mode);
    }
    h.camera_move(camera, crate::vfx_ranges::CAMERA_TARGET.to_bits(), crate::vfx_ranges::CAMERA_SECONDS.to_bits(), 0);
    o.set_u8(off::PULSE, 0);
    o.set_u32(off::PROG_MS, crate::vfx_ranges::CAMERA_TIMER_MS);
}

pub fn remove_1500(o: &Object, h: &mut impl ObjHost, code: u16, force: u32) {
    let (player, object) = player_and_object(h);
    if player == 0 || object == 0 {
        return;
    }
    if force == 0 && h.word(player.wrapping_add(4)) != h.word(object.wrapping_add(4)) {
        return;
    }
    let app_ = app(h);
    let camera = h.module_camera(app_);
    if camera == 0 || code != 0x5dc {
        return;
    }
    h.camera_stop(camera, 0);
    h.camera_set(camera, through_x87(o.u32(off::CAMERA_VALUE)));
    let mode = camera_mode(h);
    if mode != 0 && h.mode_type(mode) == 0x106a {
        h.set_word(mode.wrapping_add(0x16c), through_x87(o.u32(off::CAMERA_HELD)));
        h.set_word(mode.wrapping_add(0x84), 0);
    }
    if mode != 0 {
        h.mode_type(mode);
    }
}

pub fn update_1500(o: &mut Object, h: &mut impl ObjHost, code: u16) {
    let (player, object) = player_and_object(h);
    let gone = player == 0 || object == 0 || h.word(object.wrapping_add(4)) != h.word(player.wrapping_add(4));
    if gone || {
        let app_ = app(h);
        h.paused_by_combat(app_) != 0
    } {
        h.fx(fx::CAMERA_REMOVE, &[u32::from(code), 1]);
        return;
    }
    if o.u8(off::PULSE) != 0 {
        return;
    }
    let app_ = app(h);
    let camera = h.module_camera(app_);
    if camera == 0 || o.u8(off::PULSE) != 0 {
        return;
    }
    let timer = o.u32(off::PROG_MS);
    if f64::from(timer) > 4000.0 {
        return;
    }
    if code == 0x5dc {
        h.camera_stop(camera, 0);
        let seconds = (f64::from(timer) / 1000.0) as f32;
        h.camera_move(camera, through_x87(o.u32(off::CAMERA_VALUE)), seconds.to_bits(), 0);
    }
    o.set_u8(off::PULSE, 1);
}

pub fn remove_env_map(h: &mut impl ObjHost) {
    let object = h.fx(fx::TARGET, &[]);
    if object != 0 {
        h.call(call::RESTORE_ENV_MAP, object, &[]);
        h.call(call::RESTORE_TEXTURE, object, &[]);
    }
}

pub fn distortion(h: &mut impl ObjHost, code: u16, on: bool) {
    let object = h.fx(fx::TARGET, &[]);
    if object != 0 && code == 0x708 {
        h.call(if on { call::DISTORTION_ON } else { call::DISTORTION_OFF }, object, &[]);
    }
}

pub fn apply_shell(o: &mut Object, h: &mut impl ObjHost, code: u16) {
    o.set_u8(off::PRIORITY, 0x14);
    let object = h.fx(fx::TARGET, &[]);
    if object == 0 {
        return;
    }
    let Some(name) = crate::vfx::shell_texture(code) else { return };
    let resref = ResRef::from_exo(name.as_bytes());
    let bump = crate::vfx::SHELL_BUMP.to_bits();
    h.object_shell_on(object, &resref, bump);
    let creature = h.as_creature(object);
    if creature != 0 {
        let app_ = app(h);
        let id = h.equipped_item_id(creature, 1);
        let item = h.item_by_id(app_, id);
        if item != 0 {
            h.object_shell_on(item.wrapping_add(0x10), &resref, bump);
        }
    }
}

/// (1400-1499 removal): with the object, its shell off, and a creature's head-slot item's too.
pub fn remove_shell(h: &mut impl ObjHost) {
    let object = h.fx(fx::TARGET, &[]);
    if object == 0 {
        return;
    }
    h.call(call::SHELL_OFF, object, &[]);
    let creature = h.as_creature(object);
    if creature != 0 {
        let app_ = app(h);
        let id = h.equipped_item_id(creature, 1);
        let item = h.item_by_id(app_, id);
        if item != 0 {
            h.call(call::SHELL_OFF, item.wrapping_add(0x10), &[]);
        }
    }
}

pub fn enable_bumped_out_shell(h: &mut impl ObjHost, anim: u32, name: &ResRef, bump: u32) -> u32 {
    let gob = h.word(anim.wrapping_add(0xb8));
    if gob == 0 {
        return 0;
    }
    let mut text = name.text().to_vec();
    text.make_ascii_lowercase();
    h.gob_shell(gob, &text, through_x87(bump));
    1
}

pub fn disable_bumped_out_shell(h: &mut impl ObjHost, anim: u32) -> u32 {
    let gob = h.word(anim.wrapping_add(0xb8));
    if gob == 0 {
        return 0;
    }
    h.gob_shell_off(gob);
    1
}

#[allow(clippy::too_many_arguments)]
pub fn play_3d_one_shot_sound(h: &mut impl ObjHost, sound: u32, name: u32, position: [u32; 3], height: u32, group: u8, a: u32, b: u8, c: u32, d: u32) -> u32 {
    let internal = h.word(sound);
    if internal == 0 {
        return 0;
    }
    let z = x87_add(position[2], height);
    h.play_one_shot_internal(internal, name, [position[0], position[1], z], group, a, b, through_x87(c), through_x87(d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::ObjectKind;

    #[test]
    fn node_names_are_the_scenes() {
        // vfx.rs's slot_node, beam_source_node and beam_target_node make the same names (ASCII prefixes).
        for (kind, which) in [(ObjectKind::Placeable, 0), (ObjectKind::Door, 1), (ObjectKind::Creature, 2)] {
            for slot in 0..3 {
                let (plain, p, d) = slot_names(slot);
                let mine = match which {
                    0 => [b"plc_x".as_slice(), p].concat(),
                    1 => [b"dor_x".as_slice(), d].concat(),
                    _ => plain.to_vec(),
                };
                let prefix = if which == 0 { "plc_x" } else { "dor_x" };
                assert_eq!(crate::vfx::slot_node(kind, prefix, slot).into_bytes(), mine);
            }
            for flag in 0..8u8 {
                let (plain, p, d) = source_names(flag);
                let prefix = if which == 0 { "plc_x" } else { "dor_x" };
                let mine = match which {
                    0 => [prefix.as_bytes(), p].concat(),
                    1 => [prefix.as_bytes(), d].concat(),
                    _ => plain.to_vec(),
                };
                assert_eq!(crate::vfx::beam_source_node(kind, prefix, flag).into_bytes(), mine);
                let (plain, p, d) = target_names(flag);
                let mine = match which {
                    0 => [prefix.as_bytes(), p].concat(),
                    1 => [prefix.as_bytes(), d].concat(),
                    _ => plain.to_vec(),
                };
                assert_eq!(crate::vfx::beam_target_node(kind, prefix, flag).into_bytes(), mine);
            }
        }
    }

    #[test]
    fn milliseconds_as_fistp_gives_them() {
        // From StartVisualEffect's `fld; fmul 1000.0; fistp qword` under chop: truncated, low dword; NaN and out of
        // range the integer indefinite's low dword, 0.
        assert_eq!(ms_of(1.5f32.to_bits()), 1500);
        assert_eq!(ms_of(0.0019999f32.to_bits()), 1);
        assert_eq!(ms_of((-0.0025f32).to_bits()), (-2i32) as u32);
        assert_eq!(ms_of(f32::NAN.to_bits()), 0);
        assert_eq!(ms_of(1e30f32.to_bits()), 0);
        // 5e12 as a float is 4,999,999,913,984 s: times 1000 (exact at the x87's 64 bits) 4,999,999,913,984,000, whose low
        // dword is 851,443,712.
        assert_eq!(ms_of(5e12f32.to_bits()), 851_443_712);
    }

    #[test]
    fn classes_slip_at_1300() {
        // compares 0x72 and 0x74 where 0x578 and 0x6a4 were meant.
        assert_eq!(class_of(1299), 0xc);
        assert_eq!(class_of(1300), 0xf);
        assert_eq!(class_of(1599), 0xf);
        assert_eq!(class_of(1600), 0);
        assert_eq!(class_of(0xffff), 0);
    }

    #[test]
    fn facing_turns_toward_the_other_object() {
        // The other object straight up the y axis: Yaw 0, the identity.
        let q = facing([0f32, 0.0, 0.0].map(f32::to_bits), [0f32, 5.0, 0.0].map(f32::to_bits));
        assert_eq!(q, [1.0f32, 0.0, 0.0, 0.0].map(f32::to_bits));
        // Too close (dot product at most 1e-4): the zero vector, which normalize makes (1, 0, 0): Yaw -90.
        let close = facing([0f32; 3].map(f32::to_bits), [0.01f32, 0.0, 0.0].map(f32::to_bits));
        let far = facing([0f32; 3].map(f32::to_bits), [1.0f32, 0.0, 0.0].map(f32::to_bits));
        assert_eq!(close, far);
    }

    /// LoadVisualEffect run over C2DA's readers for a lone object: the
    /// options' first dword and byte, the object a creature of a size category (None: not a creature; Some(None):
    /// its appearance cell not found), no other object and no model to check nodes on. Records NewCAurObject's names.
    struct TableHost<'a> {
        visuals: &'a tsl_world::c2da::C2da,
        options: (u32, u8),
        size: Option<Option<i32>>,
        made: Vec<(Vec<u8>, Vec<u8>)>,
    }

    const OBJECT: u32 = 0x10;
    const CREATURE: u32 = 0x20;

    impl ObjHost for TableHost<'_> {
        fn word(&mut self, at: u32) -> u32 {
            match at {
                global::RULES => 0x100,
                0x230 => 0x200,
                0x21c => 0x300,
                0x210 => 0x400,
                global::APP_MANAGER => 0x500,
                0x504 => 0x600,
                0x700 => self.options.0,
                global::SIZE_CATEGORY => 7,
                a if a == CREATURE + 0x224 => 0x800,
                _ => 0,
            }
        }
        fn half(&mut self, at: u32) -> u16 {
            assert_eq!(at, 0x818);
            12
        }
        fn byte(&mut self, at: u32) -> u8 {
            assert_eq!(at, 0x77a);
            self.options.1
        }
        fn set_word(&mut self, _: u32, _: u32) {
            unreachable!()
        }
        fn exo_text(&mut self, _: u32) -> Vec<u8> {
            unreachable!()
        }
        fn fx(&mut self, function: u32, _: &[u32]) -> u32 {
            match function {
                fx::TARGET => OBJECT,
                fx::OTHER => 0,
                _ => 1000,
            }
        }
        fn attach_model(&mut self, _: u32, _: u32, _: &[u8]) {
            unreachable!()
        }
        fn call(&mut self, _: u32, _: u32, _: &[u32]) -> u32 {
            unreachable!()
        }
        fn object_shell_on(&mut self, _: u32, _: &ResRef, _: u32) {
            unreachable!()
        }
        fn client_options(&mut self, app: u32) -> u32 {
            assert_eq!(app, 0x600);
            0x700
        }
        fn player_creature(&mut self, _: u32) -> u32 {
            unreachable!()
        }
        fn module(&mut self, _: u32) -> u32 {
            unreachable!()
        }
        fn module_camera(&mut self, _: u32) -> u32 {
            unreachable!()
        }
        fn item_by_id(&mut self, _: u32, _: u32) -> u32 {
            unreachable!()
        }
        fn paused_by_combat(&mut self, _: u32) -> u32 {
            unreachable!()
        }
        fn object_array(&mut self, _: u32) -> u32 {
            unreachable!()
        }
        fn object_by_id(&mut self, _: u32, _: u32) -> u32 {
            unreachable!()
        }
        fn game_object(&mut self, _: u32, _: u32) -> (u8, u32) {
            unreachable!()
        }
        fn equipped_item_id(&mut self, _: u32, _: u32) -> u32 {
            unreachable!()
        }
        fn as_client_object(&mut self, _: u32) -> u32 {
            unreachable!()
        }
        fn as_creature(&mut self, _: u32) -> u32 {
            if self.size.is_some() { CREATURE } else { 0 }
        }
        fn as_placeable(&mut self, _: u32) -> u32 {
            0
        }
        fn as_door(&mut self, _: u32) -> u32 {
            0
        }
        fn object_model(&mut self, _: u32, _: u8) -> u32 {
            0
        }
        fn object_hilite(&mut self, _: u32, _: u32, _: u32, _: u32, _: u32) {
            unreachable!()
        }
        fn anim_unload(&mut self, _: u32) {
            unreachable!()
        }
        fn gob_play(&mut self, _: u32, _: &[u8], _: u32, _: u32, _: u32) -> u32 {
            unreachable!()
        }
        fn gob_length(&mut self, _: u32, _: &[u8]) -> u32 {
            unreachable!()
        }
        fn gob_attach(&mut self, _: u32, _: u32, _: Option<&[u8]>, _: u32) {
            unreachable!()
        }
        fn gob_scene(&mut self, _: u32, _: u32) {
            unreachable!()
        }
        fn gob_c4(&mut self, _: u32, _: u32) {}
        fn gob_e4(&mut self, _: u32) {}
        fn gob_delete(&mut self, _: u32) {
            unreachable!()
        }
        fn gob_node(&mut self, _: u32, _: u32, _: &[u8]) -> (u32, [u32; 3], [u32; 4]) {
            unreachable!()
        }
        fn gob_set_node(&mut self, _: u32, _: &[u8], _: [u32; 3], _: [u32; 4]) {
            unreachable!()
        }
        fn gob_has_node(&mut self, _: u32, _: &[u8]) -> u32 {
            unreachable!()
        }
        fn gob_reference(&mut self, _: u32, _: u32, _: &[u8]) {
            unreachable!()
        }
        fn gob_shell(&mut self, _: u32, _: &[u8], _: u32) {
            unreachable!()
        }
        fn gob_shell_off(&mut self, _: u32) {
            unreachable!()
        }
        fn new_aur_object(&mut self, name: &[u8], kind: &[u8]) -> u32 {
            self.made.push((kind.to_vec(), name.to_vec()));
            0x900 + self.made.len() as u32
        }
        fn string_by_label(&mut self, table: u32, label: &[u8], column: &[u8]) -> (Vec<u8>, bool) {
            assert_eq!(table, 0x300);
            let t = self.visuals;
            t.string_entry(t.row_by_label(label).unwrap_or(-1), column)
        }
        fn string_by_label_at(&mut self, _: u32, _: &[u8], _: u32) -> (Vec<u8>, bool) {
            unreachable!()
        }
        fn string_at_named(&mut self, _: u32, _: u32, _: &[u8]) -> (Vec<u8>, bool) {
            unreachable!()
        }
        fn int_by_label(&mut self, table: u32, label: &[u8], column: &[u8]) -> (u32, bool) {
            assert_eq!(table, 0x300);
            let t = self.visuals;
            let (v, found) = t.int_entry(t.row_by_label(label).unwrap_or(-1), column);
            (v.unwrap_or(0) as u32, found)
        }
        fn int_by_label_at(&mut self, _: u32, _: &[u8], _: u32) -> (u32, bool) {
            unreachable!()
        }
        fn int_at(&mut self, table: u32, row: u32, column: u32) -> (u32, bool) {
            assert_eq!((table, row, column), (0x400, 12, 7));
            match self.size {
                Some(Some(size)) => (size as u32, true),
                _ => (0, false),
            }
        }
        fn float_by_label_at(&mut self, _: u32, _: &[u8], _: u32) -> (u32, bool) {
            unreachable!()
        }
        fn play_one_shot(&mut self, _: u32, _: &ResRef, _: [u32; 3], _: u32, _: u32, _: u32, _: u32, _: u32, _: u32) {
            unreachable!()
        }
        fn play_one_shot_internal(&mut self, _: u32, _: u32, _: [u32; 3], _: u8, _: u32, _: u8, _: u32, _: u32) -> u32 {
            unreachable!()
        }
        fn new_block(&mut self, _: u32) -> u32 {
            unreachable!()
        }
        fn sound_source_new(&mut self, _: u32, _: &ResRef) -> u32 {
            unreachable!()
        }
        fn sound_source_delete(&mut self, _: u32) {
            unreachable!()
        }
        fn camera_get(&mut self, _: u32) -> u32 {
            unreachable!()
        }
        fn camera_move(&mut self, _: u32, _: u32, _: u32, _: u32) {
            unreachable!()
        }
        fn camera_stop(&mut self, _: u32, _: u32) {
            unreachable!()
        }
        fn camera_set(&mut self, _: u32, _: u32) {
            unreachable!()
        }
        fn camera_mode(&mut self, _: u32) -> u32 {
            unreachable!()
        }
        fn mode_type(&mut self, _: u32) -> u32 {
            unreachable!()
        }
    }

    #[test]
    fn the_scenes_rows_match_expected() {
        let Some(game) = crate::steam_install().filter(|g| g.join("chitin.key").is_file()) else { return };
        let mut res = crate::resources::Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK).expect("resources");
        let bytes = res.read("visualeffects", "2da").expect("read").expect("visualeffects.2da");
        let visuals = tsl_world::c2da::C2da::load(&bytes).expect("C2DA");
        let table = res.table("visualeffects").expect("TwoDA");
        let mut visuals_checked = 0;
        let labels: Vec<u16> = table.row_labels.iter().filter_map(|l| l.trim().parse().ok()).chain([0, 999, 4999, 0xffff]).collect();
        for &visual in &labels {
            let row = crate::vfx::Row::read(&table, visual);
            let label = label(visual);
            for size in [None, Some(None), Some(Some(0)), Some(Some(1)), Some(Some(2)), Some(Some(3)), Some(Some(4)), Some(Some(5)), Some(Some(6))] {
                for once in [0u32, 1] {
                    for options in [(0x80u32, 2u8), (0, 0), (0x80, 1), (0, 3)] {
                        let mut h = TableHost { visuals: &visuals, options, size, made: Vec::new() };
                        let mut o = Object::new(0, vec![0xcd; SIZE]);
                        let (mut source, mut target) = (Exo::default(), Exo::default());
                        let a = Load { visual, once, object: 7, other: INVALID, third: INVALID, source_flag: 5, target_flag: 2, extra: [0; 3] };
                        assert_eq!(load_visual_effect(&mut o, &mut source, &mut target, &mut h, &a), 1);
                        let named = |kind: &[u8]| h.made.iter().find(|m| m.0 == kind).map(|m| String::from_utf8(m.1.clone()).unwrap()).unwrap_or_default();
                        let exe_models = [named(b"fxground"), named(b"fximpact"), named(b"fxhead")];
                        let code = |at: usize| Some(o.u16(at)).filter(|&c| c != 0xffff);
                        let exe_codes = [code(off::IMPACT), code(off::DURATION), code(off::CESSATION)];
                        let scene_size = match size {
                            None | Some(None) => None,
                            Some(Some(s)) => Some(s),
                        };
                        let scene = crate::vfx::load(&row, scene_size, once != 0);
                        assert_eq!(scene.models, exe_models, "visual {visual} size {size:?} once {once} options {options:?}");
                        assert_eq!(scene.progfx, exe_codes, "visual {visual} size {size:?} once {once}");
                    }
                }
            }
            // StartVisualEffect's reads by the cached indices (not found: 0, 0.0, ""), StopVisualEffect's by name.
            let r = visuals.row_by_label(&label).unwrap_or(-1);
            let at = |name: &str| visuals.column_index(name.as_bytes());
            let (kind, found) = visuals.int_entry_at(r, at("ShakeType"));
            assert_eq!(row.shake_type, if found { kind.unwrap_or(0) } else { 0 }, "visual {visual} ShakeType");
            for (name, value) in [("ShakeDelay", row.shake_delay), ("ShakeDuration", row.shake_duration)] {
                let (v, found) = visuals.float_entry_at(r, at(name));
                assert_eq!(value.to_bits(), if found { v.to_bits() } else { 0 }, "visual {visual} {name}");
            }
            for (name, value) in [("SoundImpact", &row.sound_impact), ("SoundDuration", &row.sound_duration), ("SoundCessation", &row.sound_cessation)] {
                let (text, found) = if name == "SoundCessation" {
                    visuals.string_entry(r, name.as_bytes())
                } else {
                    match visuals.cell_text(r, at(name)) {
                        Some(t) => (t.to_vec(), !t.is_empty()),
                        None => (Vec::new(), false),
                    }
                };
                assert_eq!(value.as_bytes(), if found { &text[..] } else { b"" }, "visual {visual} {name}");
            }
            let (v, found) = visuals.int_entry(r, b"OrientationOff");
            assert_eq!(row.orientation_off, found && v.unwrap_or(0) != 0, "visual {visual} OrientationOff");
            visuals_checked += 1;
        }
        println!("{visuals_checked} visuals of the install's visualeffects.2da (and four it lacks): the scene's reading is the game's");
        assert_eq!(visuals_checked, labels.len());
        assert!(visuals_checked > 160, "{visuals_checked} rows");
    }

    #[test]
    fn sums_on_the_x87() {
        assert_eq!(x87_add(1.0f32.to_bits(), 1.5f32.to_bits()), 2.5f32.to_bits());
        assert_eq!(x87_add(0x7f80_0001, 1.5f32.to_bits()), 0x7fc0_0001);
    }
}
