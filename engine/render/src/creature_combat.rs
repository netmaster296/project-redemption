//! - `ShowLightSaberContactVisual`: visual 4011 at the model's "LightSaberHook".
//! - (the "hit" event): the hit sound, the flinch, the pain, the clash and the sparks (or a door's
//! 4003/4011 at its "lookathook").
//! - `SwitchWeaponEvent`: the weapons in hand redone (rhand, lhand).

use crate::creature_equip::{self as eq, Block, INVALID};

/// A float's bits.
pub type Bits3 = [u32; 3];

/// CTwoDimArrays offsets of the tables these read.
pub mod table {
    pub const APPEARANCE: u32 = 0x10;
    pub const SURFACEMAT: u32 = 0x18;
    pub const VISUALEFFECTS: u32 = 0x1c;
    pub const DOORTYPES: u32 = 0x28;
    pub const GENERICDOORS: u32 = 0x2c;
    pub const PLACEABLES: u32 = 0x30;
    pub const FOOTSTEPSOUNDS: u32 = 0x5c;
    pub const APPEARANCESNDSET: u32 = 0x60;
    pub const WEAPONSOUNDS: u32 = 0x64;
    pub const PLACEABLEOBJSNDS: u32 = 0x74;
}

/// A column the engine reads by index: the global CTwoDimArrays::Load2DArrays filled with its index, and its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column {
    pub global: u32,
    pub name: &'static str,
}

pub const FOOTSTEP_TYPE: Column = Column { global: 0x00a0_fdbc, name: "FootstepType" };
pub const SIZE_CATEGORY: Column = Column { global: 0x00a0_fdf4, name: "SIZECATEGORY" };
pub const SOUND_APP_TYPE: Column = Column { global: 0x00a0_fdf8, name: "SoundAppType" };
pub const SND_WEAPON: Column = Column { global: 0x00a0_fe10, name: "Weapon" };
pub const SND_ARMOR_TYPE: Column = Column { global: 0x00a0_fe14, name: "ArmorType" };
pub const ROLLING: Column = Column { global: 0x00a0_fe6c, name: "Rolling" };
pub const FOOTSTEP_PITCH: Column = Column { global: 0x00a0_fe70, name: "PitchOffset" };
pub const WEAPON_PITCH: Column = Column { global: 0x00a0_fe74, name: "PitchOffset" };
pub const SURFACE_NAME: Column = Column { global: 0x00a0_fe78, name: "Name" };
pub const DOOR_SOUND_APP_TYPE: Column = Column { global: 0x00a0_ff14, name: "SoundAppType" };
pub const GENERIC_SOUND_APP_TYPE: Column = Column { global: 0x00a0_ff18, name: "SoundAppType" };
pub const PLACEABLE_SOUND_APP_TYPE: Column = Column { global: 0x00a0_ff1c, name: "SoundAppType" };
pub const OBJSND_ARMOR_TYPE: Column = Column { global: 0x00a0_ff28, name: "ArmorType" };

/// The flinch the "hit" event plays on the target's overlay layer.
pub const FLINCH: u16 = 0x283e;
/// The ready stance (a reaction of "none").
pub const READY: u16 = 0x2711;
pub const FORCED_ROW: u32 = 0x00a7_eb08;
/// The cast animations.
pub const CAST_ANIMATIONS: [u16; 6] = [0x2721, 0x2722, 0x2723, 0x2724, 0x274d, 0x28a1];

/// Memory: the creature the function runs on is the [`Block`]; other objects (the attack data, the target, items,
/// anim bases, tables' rows) are read and written by address. A read, never a call.
pub trait Mem: Block {
    /// The creature's own address (compared with other objects, handed to calls).
    fn this(&self) -> u32;
    /// The dword at `object + offset`.
    fn peek(&self, object: u32, offset: u32) -> u32;
    /// Writes the dword at `object + offset`.
    fn poke(&mut self, object: u32, offset: u32, value: u32);
    /// The value of the game's global at `address`.
    fn global(&self, address: u32) -> u32;
    /// The text of the CExoString at `address` (up to its first NUL).
    fn exo_text(&self, address: u32) -> String;
    /// `len` bytes at `object + offset`.
    fn bytes(&self, object: u32, offset: u32, len: usize) -> Vec<u8> {
        (0..len as u32).map(|i| peek_u8(self, object, offset + i)).collect()
    }
}

/// The byte at `object + offset`.
pub fn peek_u8<H: Mem + ?Sized>(h: &H, object: u32, offset: u32) -> u8 {
    (h.peek(object, offset & !3) >> ((offset & 3) * 8)) as u8
}

/// The word at `object + offset`.
pub fn peek_u16<H: Mem + ?Sized>(h: &H, object: u32, offset: u32) -> u16 {
    if offset & 3 == 3 {
        u16::from(peek_u8(h, object, offset)) | u16::from(peek_u8(h, object, offset + 1)) << 8
    } else {
        (h.peek(object, offset & !3) >> ((offset & 3) * 8)) as u16
    }
}

/// Writes the word at an even `object + offset`.
pub fn poke_u16<H: Mem + ?Sized>(h: &mut H, object: u32, offset: u32, value: u16) {
    let at = offset & !3;
    let shift = (offset & 2) * 8;
    let old = h.peek(object, at);
    h.poke(object, at, (old & !(0xffff << shift)) | (u32::from(value) << shift));
}

/// The float at `object + offset`.
pub fn peek_f32<H: Mem + ?Sized>(h: &H, object: u32, offset: u32) -> f32 {
    f32::from_bits(h.peek(object, offset))
}

/// Three dwords at `object + offset` (a Vector).
pub fn peek3<H: Mem + ?Sized>(h: &H, object: u32, offset: u32) -> Bits3 {
    [h.peek(object, offset), h.peek(object, offset + 4), h.peek(object, offset + 8)]
}

/// Another object's block, for the standalone readers that take one (GetEquippedItemID on the target).
pub struct Other<'a, H: Mem + ?Sized>(pub &'a H, pub u32);

impl<H: Mem + ?Sized> Block for Other<'_, H> {
    fn dword(&self, offset: usize) -> u32 {
        self.0.peek(self.1, offset as u32)
    }
    fn set_dword(&mut self, _: usize, _: u32) {}
}

pub fn appearance_row<H: Mem + ?Sized>(h: &H, creature: u32) -> u16 {
    let appearance = h.peek(creature, 0x224);
    peek_u16(h, appearance, 0x18)
}

/// The weapon stance of an object's anim base.
pub fn stance<H: Mem + ?Sized>(h: &H, object: u32) -> u8 {
    let base = h.peek(object, 0x68);
    peek_u8(h, base, 0xc5)
}

/// x87 `fistp` with the truncating control word: the 64-bit integer's low dword (the integer indefinite, whose low
/// dword is 0, for NaN and anything outside the 64-bit range).
pub fn fistp_trunc(x: f64) -> u32 {
    if x.is_nan() || !(-9.223_372_036_854_776e18..9.223_372_036_854_776e18).contains(&x) {
        0
    } else {
        x.trunc() as i64 as u32
    }
}

fn f(x: f32) -> f64 {
    f64::from(x)
}

/// The calls these functions make out of themselves. `object` arguments are addresses (the scene's handles).
#[allow(clippy::too_many_arguments)]
pub trait CombatHost: Mem {
    // --- the client app (CClientExoApp; g_pAppManager +4)
    /// : the client object an id names, 0 for none.
    fn game_object(&mut self, id: u32) -> u32;
    /// CClientExoApp::GetCreatureByGameObjectID.
    fn creature_by_id(&mut self, id: u32) -> u32;
    /// CClientExoApp::GetItemByGameObjectID.
    fn item_by_id(&mut self, id: u32) -> u32;
    /// CClientExoApp::GetPlayerCreature.
    fn player_creature(&mut self) -> u32;
    /// CClientExoApp::GetPlayerCreatureId.
    fn player_creature_id(&mut self) -> u32;
    fn player_character(&mut self) -> u32;
    /// The CRT's rand.
    fn rand(&mut self) -> i32;

    // --- the object's virtuals
    /// dispatch table (the CSWCObject).
    fn as_object(&mut self, object: u32) -> u32;
    /// dispatch table (AsSWCDoor: itself for a door, 0 for a placeable).
    fn as_door(&mut self, object: u32) -> u32;
    /// dispatch table (AsSWCCreature).
    fn as_creature(&mut self, object: u32) -> u32;
    /// dispatch table (AsSWCPlaceable).
    fn as_placeable(&mut self, object: u32) -> u32;
    /// dispatch table `(part, flag)`: the object's model part (0xff the whole Gob; 0xf7 and 0xfb the hands' items).
    fn object_gob(&mut self, object: u32, part: u32, flag: u32) -> u32;
    /// dispatch table `(animation, 0, 0)`: the animation shown again.
    fn set_animation_now(&mut self, object: u32, animation: u16, a: u32, b: u32);
    /// dispatch table `(visual)`: whether the object shows a visual effect.
    fn has_visual_effect(&mut self, object: u32, visual: u32) -> u32;
    /// dispatch table of a hand's model part: the client item it shows.
    fn part_item(&mut self, part: u32) -> u32;

    // --- the anim base (CSWCAnimBase)
    /// dispatch table +8 `(part)`: its Gob.
    fn anim_base_gob(&mut self, base: u32, part: u32) -> u32;
    /// dispatch table `(animation, flag)`: the overlay animation.
    fn anim_base_overlay(&mut self, base: u32, animation: u16, flag: u32);
    /// dispatch table `(animation, speed, mode, blend)`.
    fn anim_base_play(&mut self, base: u32, animation: u16, speed: f32, mode: u32, blend: f32);
    /// dispatch table `(&orientation)` (a quaternion, w first).
    fn anim_base_orientation(&mut self, base: u32, q: [u32; 4]);
    /// dispatch table `(&orientation vector)`.
    fn anim_base_direction(&mut self, base: u32, v: Bits3);
    /// dispatch table `(&position)`.
    fn anim_base_position(&mut self, base: u32, p: Bits3);
    /// dispatch table `(flag)`.
    fn anim_base_6c(&mut self, base: u32, flag: u32);
    /// dispatch table `(flag)`.
    fn anim_base_70(&mut self, base: u32, flag: u32);
    /// dispatch table `(model, &node, right, scale)`: an item's model in a hand ("rhand", "lhand").
    fn anim_base_attach(&mut self, base: u32, model: u32, node: &str, right: u32, scale: f32);

    // --- the Gob (Aurora object)
    /// dispatch table `(callback, name, data, delay, 0)`: an animation-event handler; its handle.
    fn gob_add_event_handler(&mut self, gob: u32, callback: u32, name: &str, data: u32, delay: f32, last: u32) -> u32;
    /// dispatch table `(handle)`.
    fn gob_remove_event_handler(&mut self, gob: u32, handle: u32);
    /// dispatch table `(node, &position, &orientation)` with the position (0, 0, 0) and the orientation (1, 0, 0, 0):
    /// what it returns and the position it leaves.
    fn gob_node_position(&mut self, gob: u32, node: &str) -> (u32, Bits3);
    /// dispatch table `(animation, speed, once, blend)`.
    fn gob_play(&mut self, gob: u32, animation: &str, speed: f32, once: u32, blend: f32);
    /// dispatch table `(animation, &time, 0)` with the time 0: the time it leaves (its bits).
    fn gob_event_time(&mut self, gob: u32, animation: &str) -> u32;
    /// dispatch table +0 `(1)`: the deleting destructor.
    fn gob_delete(&mut self, gob: u32);
    /// dispatch table `(parent, node, mode)`.
    fn gob_attach(&mut self, gob: u32, parent: u32, node: &str, mode: u32);
    /// dispatch table `(&out, q)`: the orientation.
    fn gob_orient(&mut self, gob: u32, q: [u32; 4]);
    /// dispatch table `(value)` of an item's model (2 the player's, 4 another's).
    fn gob_c4(&mut self, gob: u32, value: u32);
    fn new_aur_object(&mut self, model: &str, kind: &str) -> u32;

    // --- CSWCObject's animation tests (over animations.2da) and the fire-and-forget queue
    fn animation_looping(&mut self, object: u32, animation: u16) -> u32;
    fn animation_parry(&mut self, object: u32, animation: u16) -> u32;
    fn animation_fire_and_forget(&mut self, object: u32, animation: u16) -> u32;
    fn animation_overlay(&mut self, object: u32, animation: u16) -> u32;
    fn animation_attack(&mut self, object: u32, animation: u16) -> u32;
    fn animation_hide_equipped_items(&mut self, object: u32, animation: u16) -> u32;
    fn animation_play_out_of_place(&mut self, object: u32, animation: u16) -> u32;
    fn animation_length(&mut self, object: u32, animation: u16) -> f64;
    /// CSWCObject::InsertFireForgetAnimation `(animation, ms, speed, data, 0)`.
    fn insert_fire_forget(&mut self, object: u32, animation: u16, ms: u32, speed: f32, data: u32, last: u32);
    /// CSWCObject::AbortFireForgetAnimation (0x7f0300).
    fn abort_fire_forget(&mut self, object: u32, arg: u32);
    /// CSWCObject::GetTopFireForgetAnimation: (returned, animation, speed bits, ms, data).
    fn top_fire_forget(&mut self, object: u32) -> (u32, u16, u32, u32, u32);
    /// CSWCObject::RemoveTopFireForgetAnimation (0x7f00b0).
    fn remove_top_fire_forget(&mut self, object: u32);
    /// CSWCObject::TestAndReEquipweapons `(old, new)`.
    fn test_and_re_equip_weapons(&mut self, object: u32, old: u16, new: u16);
    /// HideEquippedItems with two empty resrefs on the stack.
    fn hide_equipped_items(&mut self, creature: u32);
    /// CSWCCombatAttackData's copy on `to` from `from`.
    fn copy_attack_data(&mut self, to: u32, from: u32);
    /// void_return on the attack data, the first half of its delete.
    fn void_return(&mut self, object: u32);
    /// allocator.
    fn operator_delete(&mut self, block: u32);

    // --- the creature's own functions
    fn play_hit_sound(&mut self, creature: u32, data: u32, flag: u32) -> u32;
    /// SpawnHitVisuals `(flag, data, &direction, &node)`.
    fn spawn_hit_visuals(&mut self, creature: u32, flag: u32, data: u32, direction: Bits3, node: &str) -> u32;
    /// PlaySoundSetSound `(entry, flag)`.
    fn play_sound_set_sound(&mut self, creature: u32, entry: u16, flag: u32);
    /// : its appearance.2da MODELTYPE starts with S or L.
    fn sized(&mut self, creature: u32) -> u32;
    /// GetServerCreature.
    fn server_creature(&mut self, creature: u32) -> u32;
    /// CSWSCreature::IsDebilitated `(1)`.
    fn debilitated(&mut self, server: u32) -> u32;
    /// (creature_events.rs `set_face_state`).
    fn face_state(&mut self, creature: u32, value: u32);
    /// (footstep_fx.rs `footstep`).
    fn footstep(&mut self, creature: u32);
    /// DoFootstepVisual `(kind, flag)`.
    fn footstep_visual(&mut self, creature: u32, kind: u8, flag: u32);
    /// DoFootstepAudio.
    fn footstep_audio(&mut self, creature: u32, flag: u32);
    /// (the pad's rumble for the step).
    fn rumble(&mut self, creature: u32, row: u32);
    /// ComputeWeaponOverlays.
    fn compute_weapon_overlays(&mut self, creature: u32, mode: u32, b: u32);
    fn set_engaged_state(&mut self, creature: u32, value: u32);
    fn pick_reaction(&mut self, creature: u32, row: &mut u16, data: u32) -> u32;
    fn creature_combat_notify(&mut self, creature: u32);
    /// `(special, stance)`: a special attack's row.
    fn attack_row_special(&mut self, creature: u32, special: u32, stance: u8) -> u32;
    /// `(target)`.
    fn weapon_kind(&mut self, creature: u32, target: u32) -> u32;
    /// `(row, special, kind, stance)`.
    fn attack_row(&mut self, creature: u32, row: u16, special: u16, kind: u32, stance: u8) -> u32;
    /// `(row, reaction, class)`: the target's reaction row.
    fn reaction_row(&mut self, creature: u32, row: u16, reaction: u16, class: u8) -> u16;
    /// `(special, stance, ranged)` (`special_attack`).
    fn special_attack(&mut self, creature: u32, special: u16, stance: u8, ranged: u32);
    /// GetForceShield.
    fn force_shield(&mut self, creature: u32) -> u32;

    // --- the area (CSWCArea)
    /// ApplyFireAndForgetVisualEffect `(visual, position)`.
    fn area_fire_and_forget(&mut self, area: u32, visual: u32, at: Bits3);
    /// `(position)`: the surface material under it.
    fn surface_at(&mut self, area: u32, at: Bits3) -> i32;

    // --- the tables; each reader writes its out on every path
    /// C2DA::GetINTEntry by column index: the value it writes.
    fn int_at(&mut self, table: u32, row: i32, column: Column) -> i32;
    /// C2DA::GetCExoStringEntry by column index: (returned, the text it writes).
    fn string_at(&mut self, table: u32, row: i32, column: Column) -> (u32, String);
    /// C2DA::GetCExoStringEntry by column name: the text it writes.
    fn string_named(&mut self, table: u32, row: i32, column: &str) -> String;
    /// C2DA::GetCExoStringEntry by row label and column name: the text it writes.
    fn string_labelled(&mut self, table: u32, row: &str, column: &str) -> String;
    /// C2DA::GetFLOATEntry by column index: the float it writes.
    fn float_at(&mut self, table: u32, row: i32, column: Column) -> f32;
    /// C2DA::GetFLOATEntry by column name: (returned, the float it writes).
    fn float_named(&mut self, table: u32, row: i32, column: &str) -> (u32, f32);
    /// C2DA::GetINTEntry by column name: the value it writes.
    fn int_named(&mut self, table: u32, row: i32, column: &str) -> i32;
    fn base_item(&mut self, base: u32) -> u32;
    /// CSWItem::GetBaseItem on a client item.
    fn item_base_item(&mut self, item: u32) -> u32;

    // --- sound
    /// Play3DOneShotSound `(resref, position, height, group, 0, 0, 0.0, pitch)`.
    fn play_one_shot(&mut self, resref: &str, at: Bits3, height: f32, group: u8, a: u32, b: u32, c: f32, pitch: f32);
    /// `(group, &a, &range)`: the two floats it writes.
    fn group_range(&mut self, group: u8) -> (f32, f32);
    /// `(&listener)`: the position it writes.
    fn listener(&mut self) -> Bits3;

    // --- the spell cast visual
    fn spell(&mut self, id: u32) -> u32;
    fn unload_conjure_visual(&mut self, cast: u32);
    fn unload_cast_visual(&mut self, cast: u32);
    /// LoadConjureVisual: five resrefs by value (20 dwords) and the creature.
    fn load_conjure_visual(&mut self, cast: u32, resrefs: [u32; 20], creature: u32);
    /// `(ms)`: the frame.
    fn cast_visual_frame(&mut self, cast: u32, ms: u32);

    // --- items
    /// on the item `(creature)`.
    fn item_possessor(&mut self, item: u32, creature: u32);
    /// CSWCItem::PowerItem (0x7fe6c0).
    fn power_item(&mut self, item: u32, a: u32, b: u32, c: u32, d: u32);
    /// 0x7f2680 on the old item's.
    fn item_hide(&mut self, object: u32);
    /// 0x7f2650 on the new item's.
    fn item_show(&mut self, object: u32);
    /// on the item `(&model, &node)`.
    fn hang_on_item(&mut self, item: u32, model: &str, node: &str);

    // --- visual effects and the scene
    /// allocator.
    fn operator_new(&mut self, size: u32) -> u32;
    /// CSWCVisualEffect::CSWCVisualEffect `(1)`.
    fn visual_effect(&mut self, block: u32, arg: u32) -> u32;
    /// The effect's dispatch table `(&resref, part, flags)`: the model loaded.
    fn effect_load(&mut self, effect: u32, resref: &str, part: u32, flags: u32) -> u32;
    /// dispatch table `(scene)`.
    fn effect_scene(&mut self, effect: u32, scene: u32);
    /// dispatch table `(&position)`.
    fn effect_position(&mut self, effect: u32, at: Bits3);
    fn effect_orientation(&mut self, effect: u32, v: Bits3);
    /// CSWCVisualEffect::SetAnimation `(1)`.
    fn effect_set_animation(&mut self, effect: u32, arg: u32);
    /// CClientExoAppInternal::AddObjectModelDirectlyToIgnoreList `(id, &the CHitInfo's list)`.
    fn ignore_object(&mut self, id: u32);
    /// The area scene's dispatch table `(from, to, &point, &hit)` with a CHitInfo whose +0 is 1 (rooms only) and the
    /// hit-check global set to 1 for the call: (returned, the point it leaves; (0, 0, 0) in).
    fn scene_ray(&mut self, scene: u32, from: Bits3, to: Bits3) -> (u32, Bits3);

    // --- the client app internal
    /// on CClientExoAppInternal.
    fn internal_id(&mut self, internal: u32, a: u32) -> u32;
    /// CClientExoAppInternal::GetCreatureByGameObjectID.
    fn internal_creature(&mut self, internal: u32, id: u32) -> u32;
}

// ---------------------------------------------------------------------------------------------------------------
// RegisterCallbacks and the queued-animation callback

/// What a registered handler gets as its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Data {
    /// The creature.
    This,
    /// The creature's (its CSWCCombatAttackData).
    AttackData,
}

/// RegisterCallbacks' handlers in its order: (callback, event, data, delay, where the handle goes).
pub const CALLBACKS: [(u32, &str, Data, f32, usize); 16] = [
    (0x0076_2ee0, "snd_Footstep", Data::This, 50.0, 0x404),
    (0x0076_31d0, "hit", Data::AttackData, 9999.0, 0x408),
    (0x0076_4000, "snd_hitground", Data::This, 9999.0, 0x410),
    (0x0076_2f50, "SwingShort", Data::This, 9999.0, 0x414),
    (0x0076_2fc0, "SwingLong", Data::This, 9999.0, 0x418),
    (0x0076_3030, "SwingTwirl", Data::This, 9999.0, 0x41c),
    (0x0076_30a0, "Clash", Data::This, 9999.0, 0x420),
    (0x0076_3110, "Contact", Data::This, 9999.0, 0x424),
    (0x0076_3160, "HitParry", Data::This, 9999.0, 0x428),
    (0x0076_2ea0, "blur_start", Data::This, 9999.0, 0x42c),
    (0x0076_2ec0, "blur_end", Data::This, 9999.0, 0x430),
    (0x0076_2ec0, "doneattack01", Data::This, 9999.0, 0x434),
    (0x0076_2ec0, "doneattack02", Data::This, 9999.0, 0x438),
    (0x0077_37e0, "GetPersonalRadius", Data::This, 9999.0, 0x43c),
    (0x0077_3860, "GetCreatureRadius", Data::This, 9999.0, 0x440),
    (0x0077_38e0, "GetPath", Data::This, 9999.0, 0x444),
];

/// RegisterCallbacks. The anim base must exist: the engine calls through it
/// unchecked (a creature without one crashes there; none reaches it).
pub fn register_callbacks<H: CombatHost + ?Sized>(h: &mut H) {
    let base = h.dword(0x68);
    let gob = h.anim_base_gob(base, 0xff);
    if gob == 0 {
        return;
    }
    for (callback, name, data, delay, store) in CALLBACKS {
        let data = match data {
            Data::This => h.this(),
            Data::AttackData => h.dword(0x2d0),
        };
        let handle = h.gob_add_event_handler(gob, callback, name, data, delay, 0);
        h.set_dword(store, handle);
    }
}

/// The queued-animation handler.
pub const QUEUED_CALLBACK: u32 = 0x007f_2260;

pub fn set_queued_animation_callback<H: CombatHost + ?Sized>(h: &mut H) {
    if h.dword(0xf4) != 0 {
        return;
    }
    let this = h.this();
    let gob = h.object_gob(this, 0xff, 1);
    let data = h.as_object(this);
    let handle = h.gob_add_event_handler(gob, QUEUED_CALLBACK, "*", data, 9999.0, 0);
    h.set_dword(0xf4, handle);
}

/// CSWCCreature::ClearQuededAnimationCallback: the handler taken off the model; 1 when there was
/// one and a model.
pub fn clear_queued_animation_callback<H: CombatHost + ?Sized>(h: &mut H) -> u32 {
    let this = h.this();
    let gob = h.object_gob(this, 0xff, 1);
    let handle = h.dword(0xf4);
    if handle == 0 || gob == 0 {
        return 0;
    }
    h.gob_remove_event_handler(gob, handle);
    h.set_dword(0xf4, 0);
    1
}

// and ShowLightSaberContactVisual

pub fn discharge_row<H: CombatHost + ?Sized>(h: &mut H, internal: u32, a: u32, row: u32, set: u32, value: u32) -> u32 {
    let id = h.internal_id(internal, a);
    let creature = h.internal_creature(internal, id);
    if creature == 0 {
        return 0;
    }
    if set != 0 {
        h.poke(creature, 0x400, value);
        return value;
    }
    let stance = stance(h, creature);
    h.attack_row_special(creature, row, stance)
}

pub fn show_light_saber_contact_visual<H: CombatHost + ?Sized>(h: &mut H) -> u32 {
    let this = h.this();
    let gob = h.object_gob(this, 0xff, 1);
    let (found, at) = h.gob_node_position(gob, "LightSaberHook");
    if found == 0 {
        return 0;
    }
    let area = h.dword(0x20);
    h.area_fire_and_forget(area, 0xfab, at);
    1
}


pub fn pick_reaction<H: CombatHost + ?Sized>(h: &mut H, row: &mut u16, data: u32) -> u32 {
    let this = h.this();
    let target = h.game_object(h.peek(data, 0x14));
    if target == 0 {
        *row = 0xffff;
        poke_u16(h, data, 0x1a, 0xffff);
        return 0;
    }
    let own = stance(h, this);
    let object = h.as_object(target);
    let pending = h.dword(0x400);
    let picked = if pending != 0 {
        h.set_dword(0x400, 0);
        pending
    } else if h.global(FORCED_ROW) != 0 && h.dword(4) == u32::MAX {
        h.global(FORCED_ROW)
    } else if h.peek(data, 0x20) != 0 {
        let special = u32::from(peek_u16(h, data, 0x1e));
        h.attack_row_special(this, special, own)
    } else {
        let kind = h.weapon_kind(this, object);
        let special = peek_u16(h, data, 0x1e);
        h.attack_row(this, *row, special, kind, own)
    };
    let mut class = stance(h, object);
    if object != 0 && h.as_creature(object) != 0 {
        let creature = h.as_creature(object);
        if h.sized(creature) != 0 {
            class = 0;
        }
    }
    let reaction = peek_u16(h, data, 0x1a);
    let reaction = h.reaction_row(this, picked as u16, reaction, class);
    let special = peek_u16(h, data, 0x1e);
    let ranged = h.peek(data, 0x20);
    h.special_attack(this, special, own, ranged);
    *row = picked as u16;
    poke_u16(h, data, 0x1a, reaction);
    1
}

pub fn special_attack<H: CombatHost + ?Sized>(h: &mut H, special: u32, stance: u32, ranged: u32) {
    let by = |a: u32, b: u32, c: u32| crate::creature_loop::attack_data_follow_up(stance as i32, a, b, c);
    let row = match special {
        0x11 => by(0xfbb, 0xfac, 0xfbb),
        0x12 => 0xfad,
        0x13 => by(0xfb9, 0xfae, 0xfb9),
        0x14 => 0xfaf,
        0x1a => 0xfb0,
        0x1f => 0xfc6,
        0x35 => by(0xfbf, 0xfb1, 0xfbf),
        0x4d => 0xfb4,
        0x51 => by(0xfba, 0xfb2, 0xfba),
        0x52 => 0xfbd,
        0x53 => by(0xfbc, 0xfb3, 0xfbc),
        0x5b => by(0xfbe, 0xfb5, 0xfbe),
        0x5c => 0xfb6,
        _ => 0,
    };
    if row == 0 {
        return;
    }
    let model = h.string_labelled(table::VISUALEFFECTS, &(row as i32).to_string(), "Imp_Impact_Node");
    if model.is_empty() {
        return;
    }
    let node = if ranged != 0 { "bullethook" } else { "root" };
    let right = eq::get_equipped_item_id(h, 0x10);
    let item = h.item_by_id(right);
    if item != 0 {
        h.hang_on_item(item, &model, node);
    }
    if stance == 4 || stance == 6 {
        let left = eq::get_equipped_item_id(h, 0x20);
        let item = h.item_by_id(left);
        if item != 0 {
            h.hang_on_item(item, &model, node);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The "hit" event

fn hit_result(result: u8) -> bool {
    matches!(result, 1 | 2 | 3 | 5)
}

pub fn hit_event<H: CombatHost + ?Sized>(h: &mut H, data: u32) {
    if data == 0 {
        return;
    }
    let target = h.game_object(h.peek(data, 0x14));
    let attacker = h.game_object(h.peek(data, 4));
    if attacker == 0 || target == 0 {
        return;
    }
    if h.as_creature(attacker) == 0 {
        return;
    }
    let creature = h.as_creature(attacker);
    if h.peek(data, 0x20) != 0 {
        return;
    }
    let result = peek_u8(h, data, 0xc);
    if hit_result(result) {
        h.play_hit_sound(creature, data, 0);
        if h.as_creature(target) != 0 {
            let victim = h.as_creature(target);
            if h.sized(victim) != 0 {
                let mut flinch = true;
                let server = h.server_creature(victim);
                if server != 0 && h.debilitated(server) != 0 {
                    flinch = false;
                }
                if flinch && (peek_u16(h, data, 0x1e) != 0 || peek_u8(h, victim, 0x220) != 1) {
                    let base = h.peek(target, 0x68);
                    h.anim_base_overlay(base, FLINCH, 1);
                }
            }
        }
        if h.as_creature(target) != 0 {
            let victim = h.as_creature(target);
            let stats = h.peek(victim, 0x310);
            let hit_points = peek_u16(h, stats, 0x4c) as i16;
            if hit_points > 0 && h.peek(data, 0x24) == 0 {
                let player = h.player_character();
                let mine = player != 0 && h.peek(target, 4) == h.peek(player, 4);
                if mine || h.rand() % 5 == 0 {
                    let entry: u16 = if h.rand() % 2 != 0 { 13 } else { 14 };
                    let victim = h.as_creature(target);
                    h.play_sound_set_sound(victim, entry, 1);
                }
            }
        }
    } else {
        let mut clash = false;
        if result == 8 {
            let animation = peek_u16(h, target, 0x48);
            clash = h.animation_parry(target, animation) != 0;
        }
        if !clash && result == 4 {
            let animation = peek_u16(h, target, 0x48);
            clash = h.animation_parry(target, animation) != 0;
        }
        if clash {
            h.play_hit_sound(creature, data, 0);
            let row = appearance_row(h, creature);
            if h.int_named(table::APPEARANCE, i32::from(row), "ABORTONPARRY") != 0 {
                h.face_state(creature, 0);
                h.abort_fire_forget(creature, 0);
            }
            if h.peek(data, 0x40) != 0 {
                h.abort_fire_forget(target, 0);
            }
        }
    }
    if !hit_result(result) {
        return;
    }
    if h.as_creature(target) != 0 {
        let t = peek3(h, target, 0x24);
        let a = peek3(h, creature, 0x24);
        let sub = |i: usize| ((f(f32::from_bits(a[i])) - f(f32::from_bits(t[i]))) as f32).to_bits();
        let direction = [sub(0), sub(1), sub(2)];
        let victim = h.as_creature(target);
        h.spawn_hit_visuals(victim, 1, data, direction, "impact");
    } else if h.as_door(target) != 0 && h.peek(target, 0x20) != 0 {
        let base = h.peek(target, 0x68);
        let gob = h.anim_base_gob(base, 0xff);
        let (_, at) = h.gob_node_position(gob, "lookathook");
        let area = h.peek(target, 0x20);
        h.area_fire_and_forget(area, 0xfa3, at);
        let area = h.peek(target, 0x20);
        h.area_fire_and_forget(area, 0xfab, at);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// PlayHitSound and SpawnHitVisuals

pub fn play_hit_sound<H: CombatHost + ?Sized>(h: &mut H, data: u32, flag: u32) -> u32 {
    if data == 0 {
        return 0;
    }
    let target = h.game_object(h.peek(data, 0x14));
    if target == 0 || h.as_object(target) == 0 {
        return 0;
    }
    let object = h.as_object(target);
    // the game's locals start at 0 and 0.0 (the pitch); every reader below writes them.
    if flag != 0 || h.peek(data, 0x20) != 0 {
        return 1;
    }
    let this = h.this();
    let row = appearance_row(h, this);
    let mut sound_row = h.int_at(table::APPEARANCE, i32::from(row), SOUND_APP_TYPE);
    let mut weapon = h.int_at(table::APPEARANCESNDSET, sound_row, SND_WEAPON);
    if weapon == 0 {
        let kind = peek_u8(h, data, 0x28);
        let slot = if kind == 1 || kind == 6 || stance(h, this) == 3 {
            0x10
        } else if kind == 2 {
            0x20
        } else {
            0
        };
        let id = eq::get_equipped_item_id(h, slot);
        let item = h.item_by_id(id);
        if item != 0 {
            let base = h.base_item(h.peek(item, 0xc));
            weapon = i32::from(peek_u8(h, base, 0x8c));
        }
    }
    let result = peek_u8(h, data, 0xc);
    let mut parried = false;
    if result == 8 || result == 4 {
        let animation = peek_u16(h, object, 0x48);
        parried = h.animation_parry(object, animation) != 0;
    }
    let (sound, pitch) = if parried {
        let digit = h.rand() % 2;
        let column = format!("Parry{digit}");
        let sound = h.string_named(table::WEAPONSOUNDS, weapon, &column);
        (sound, h.float_at(table::WEAPONSOUNDS, weapon, WEAPON_PITCH))
    } else {
        let mut material = String::new();
        let kind = peek_u8(h, object, 8);
        if kind == 5 {
            let creature = h.as_creature(object);
            if h.force_shield(creature) != 0 {
                material = "forcefield".into();
            } else if h.peek(creature, 0xc) != 0 || h.peek(creature, 0x14) != 0 {
                material = "stone".into();
            } else if h.peek(creature, 0x10) != 0 {
                material = "wood".into();
            } else {
                let row = appearance_row(h, creature);
                sound_row = h.int_at(table::APPEARANCE, i32::from(row), SOUND_APP_TYPE);
                material = h.string_at(table::APPEARANCESNDSET, sound_row, SND_ARMOR_TYPE).1;
                if material.is_empty() {
                    let id = eq::get_equipped_item_id(&Other(&*h, creature), 2);
                    let item = h.item_by_id(id);
                    if item != 0 {
                        let base = h.item_base_item(item);
                        material = h.exo_text(base.wrapping_add(0xbc));
                    }
                }
                if material.is_empty() {
                    material = "leather".into();
                }
            }
        } else if kind == 10 {
            let door = h.as_door(object);
            let generic = peek_u8(h, door, 0x128);
            sound_row = if generic == 0 {
                let kind = peek_u8(h, door, 0x129);
                h.int_at(table::GENERICDOORS, i32::from(kind), GENERIC_SOUND_APP_TYPE)
            } else {
                h.int_at(table::DOORTYPES, i32::from(generic), DOOR_SOUND_APP_TYPE)
            };
            material = h.string_at(table::PLACEABLEOBJSNDS, sound_row, OBJSND_ARMOR_TYPE).1;
        } else if kind == 9 {
            let placeable = h.as_placeable(object);
            let appearance = h.peek(placeable, 0x10c);
            sound_row = h.int_at(table::PLACEABLES, appearance as i32, PLACEABLE_SOUND_APP_TYPE);
            material = h.string_at(table::PLACEABLEOBJSNDS, sound_row, OBJSND_ARMOR_TYPE).1;
        }
        let digit = h.rand() % 2;
        material.push_str(&digit.to_string());
        let sound = h.string_named(table::WEAPONSOUNDS, weapon, &material);
        (sound, h.float_at(table::WEAPONSOUNDS, weapon, WEAPON_PITCH))
    };
    let _ = sound_row;
    let at = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
    h.play_one_shot(&sound, at, 1.5, 0xf, 0, 0, 0.0, pitch);
    1
}

/// SpawnHitVisuals' visualeffects.2da row: 4024 for a ranged attack, 4003 for attack kind 7, else 4004.
pub fn hit_visual_row(ranged: u32, kind: u8) -> u32 {
    if ranged != 0 {
        0xfb8
    } else if kind == 7 {
        0xfa3
    } else {
        0xfa4
    }
}

pub fn hit_orientation(direction: [f32; 3], orientation: [f32; 3]) -> [f32; 4] {
    let n = tsl_world::object::normalize(direction);
    let o = orientation;
    let sum = (((f(n[0]) * f(o[0])) + f(n[1]) * f(o[1])) + f(n[2]) * f(o[2])) as f32;
    let c = if f(sum) > 1.0 { 1.0 } else { sum };
    let theta = f(c).acos() as f32;
    let on = tsl_world::object::normalize(o);
    let z = (f(on[1]) * f(direction[0]) - f(on[0]) * f(direction[1])) as f32;
    let q1 = tsl_world::object::quaternion([1.0, 0.0, 0.0], 1.0);
    let angle = if f(z) >= 0.0 { -theta } else { theta };
    let q2 = tsl_world::object::quaternion([0.0, 0.0, 1.0], angle);
    crate::head_turn::fixed_order_mul(q1, q2)
}

pub fn spawn_hit_visuals<H: CombatHost + ?Sized>(h: &mut H, flag: u8, data: u32, direction: [f32; 3], node: &str) -> u32 {
    if flag != 1 {
        return 0;
    }
    let row = hit_visual_row(h.peek(data, 0x20), peek_u8(h, data, 0x28));
    let model = h.string_labelled(table::VISUALEFFECTS, &(row as i32).to_string(), "imp_impact_node");
    for i in 0..12usize {
        let at = 0xfc + 4 * i;
        let mut slot = h.dword(at);
        if slot != 0 {
            let time = h.gob_event_time(slot, "impact");
            if f(f32::from_bits(time)) == -1.0 {
                h.gob_delete(slot);
                h.set_dword(at, 0);
                slot = 0;
            }
        }
        if slot != 0 {
            continue;
        }
        let gob = h.new_aur_object(&model, "blood");
        if gob == 0 {
            return 0;
        }
        let node = if node.is_empty() { "impact" } else { node };
        let this = h.this();
        let parent = h.object_gob(this, 0xff, 1);
        h.gob_attach(gob, parent, node, 3);
        let o = [0x30, 0x34, 0x38].map(|o| f32::from_bits(h.dword(o)));
        let q = hit_orientation(direction, o);
        let weapon = eq::get_attacking_weapon(h, u32::from(peek_u8(h, data, 0x28)));
        let item = h.item_by_id(weapon);
        if item != 0 {
            h.base_item(h.peek(item, 0xc));
        }
        h.gob_orient(gob, q.map(f32::to_bits));
        h.gob_play(gob, "impact", 1.0, 1, 0.0);
        h.set_dword(at, gob);
        return 1;
    }
    1
}

// ---------------------------------------------------------------------------------------------------------------
// AddFireForgetAnimation and AnimateFireAndForget

/// The time of an animation of `object` as the engine takes it: its length, over |speed| unless the speed is 0.
fn length_ms<H: CombatHost + ?Sized>(h: &mut H, object: u32, animation: u16, speed: f32) -> u32 {
    if f(speed) == 0.0 {
        fistp_trunc(h.animation_length(object, animation))
    } else {
        let a = f(speed).abs() as f32;
        fistp_trunc(h.animation_length(object, animation) / f(a))
    }
}

/// `ms` as the float the engine divides by (`fild` of the dword with a zero high word, over 1.0, stored).
fn ms_float(ms: u32) -> f32 {
    f64::from(ms) as f32
}

/// The speed that plays `length` in `time` (0 for no time).
fn speed_for(length: f32, time: f32) -> f32 {
    if f(time) == 0.0 { 0.0 } else { (f(length) / f(time)) as f32 }
}

pub fn add_fire_forget_animation<H: CombatHost + ?Sized>(h: &mut H, animation: u16, data: u32) {
    let this = h.this();
    let mut ms: u32 = 500;
    let own_speed = f32::from_bits(h.dword(0x4c));
    if matches!(animation, 0x2745..=0x2748 | 0x27a3) {
        ms = length_ms(h, this, animation, own_speed);
        h.insert_fire_forget(this, animation, ms, own_speed, data, 0);
        if data == 0 && h.dword(0x3b0) != 0 {
            h.creature_combat_notify(this);
        }
        return;
    }
    if h.dword(0x3b0) != 0 {
        h.creature_combat_notify(this);
    }
    if data == 0 {
        ms = length_ms(h, this, animation, own_speed);
        if animation == 6 {
            ms = 0x32;
        }
        h.insert_fire_forget(this, animation, ms, own_speed, 0, 0);
        return;
    }
    match peek_u8(h, data, 0) {
        1 => {
            h.compute_weapon_overlays(this, 0, 1);
            h.set_engaged_state(this, u32::from(animation == 0x277d));
            let mut row = animation;
            if h.pick_reaction(this, &mut row, data) == 0 {
                h.void_return(data);
                h.operator_delete(data);
                return;
            }
            let length = h.animation_length(this, row) as f32;
            ms = u32::from(peek_u16(h, data, 8));
            let speed = speed_for(length, ms_float(ms));
            h.abort_fire_forget(this, 0);
            let base = h.dword(0x68);
            if base != 0 && h.anim_base_gob(base, 0xff) != 0 {
                let gob = h.anim_base_gob(base, 0xff);
                h.gob_play(gob, "NULL", 1.0, 0, 0.0);
            }
            h.insert_fire_forget(this, row, ms, speed, data, 0);
            let target = h.creature_by_id(h.peek(data, 0x14));
            if target != 0 {
                if animation == 0x277d {
                    ms = u32::from(peek_u16(h, data, 8));
                    let speed = speed_for(length, ms_float(ms));
                    if h.peek(data, 0x20) != 0 {
                        let current = peek_u16(h, target, 0x48);
                        if h.animation_looping(this, current) != 0 && peek_u16(h, data, 0x1a) != READY {
                            let reaction = peek_u16(h, data, 0x1a);
                            h.insert_fire_forget(target, reaction, ms, speed, 0, 0);
                        }
                    } else {
                        ms = u32::from(peek_u16(h, data, 8));
                        let speed = speed_for(length, ms_float(ms));
                        if peek_u16(h, data, 0x1a) != READY {
                            h.abort_fire_forget(target, 0);
                            let base = h.peek(target, 0x68);
                            if base != 0 && h.anim_base_gob(base, 0xff) != 0 {
                                let gob = h.anim_base_gob(base, 0xff);
                                h.gob_play(gob, "NULL", 1.0, 0, 0.0);
                            }
                            let reaction = peek_u16(h, data, 0x1a);
                            h.insert_fire_forget(target, reaction, ms, speed, 0, 0);
                        }
                    }
                } else {
                    let current = peek_u16(h, target, 0x48);
                    if h.animation_looping(this, current) != 0 && peek_u16(h, data, 0x1a) != READY {
                        ms = u32::from(peek_u16(h, data, 8));
                        let speed = speed_for(length, ms_float(ms));
                        let reaction = peek_u16(h, data, 0x1a);
                        h.insert_fire_forget(target, reaction, ms, speed, 0, 0);
                    }
                }
            }
            h.play_hit_sound(this, data, 1);
            if h.peek(data, 0x20) == 0 {
                let player = h.player_character();
                let mine = player != 0 && h.dword(4) == h.peek(player, 4);
                if mine || h.rand() % 5 == 0 {
                    let entry = match h.rand() % 3 {
                        0 => 10,
                        1 => 11,
                        _ => 12,
                    };
                    h.play_sound_set_sound(this, entry, 1);
                }
            }
        }
        4 => {
            if CAST_ANIMATIONS.contains(&animation) {
                ms = 0x532;
            }
            let length = h.animation_length(this, animation) as f32;
            let speed = speed_for(length, ms_float(ms));
            h.insert_fire_forget(this, animation, ms, speed, data, 0);
        }
        5 => {
            ms = fistp_trunc(h.animation_length(this, animation));
            if matches!(animation, 0x27eb..=0x27ee) {
                ms = 1000;
            }
            let length = h.animation_length(this, animation) as f32;
            let speed = speed_for(length, ms_float(ms));
            h.insert_fire_forget(this, animation, ms, speed, 0, 0);
            ms = fistp_trunc(h.animation_length(this, animation));
            let follow = peek_u16(h, data, 0x1a);
            let length = h.animation_length(this, follow) as f32;
            let time = ms_float(ms);
            let time = (f64::from(peek_u16(h, data, 0x18)) + f(time)) as f32;
            let speed = speed_for(length, time);
            let follow = peek_u16(h, data, 0x1a);
            h.insert_fire_forget(this, follow, fistp_trunc(f(time)), speed, 0, 0);
            h.void_return(data);
            h.operator_delete(data);
        }
        6 => {
            ms = u32::from(peek_u16(h, data, 8));
            let length = h.animation_length(this, animation) as f32;
            let speed = speed_for(length, ms_float(ms));
            h.insert_fire_forget(this, animation, ms, speed, 0, 0);
            h.void_return(data);
            h.operator_delete(data);
        }
        _ => {}
    }
}

pub fn animate_fire_and_forget<H: CombatHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let current = peek_u16(h, this, 0x48);
    if h.animation_fire_and_forget(this, current) == 1 {
        let left = h.dword(0x64).wrapping_sub(h.dword(0x44));
        h.set_dword(0x64, left);
        if (left as i32) < 0 {
            let current = peek_u16(h, this, 0x48);
            if h.animation_overlay(this, current) != 0 {
                let base = h.dword(0x68);
                let current = peek_u16(h, this, 0x48);
                h.anim_base_overlay(base, current, 0);
            }
            h.set_dword(0x64, 0);
            let next = peek_u16(h, this, 0x58);
            h.set_animation_now(this, next, 0, 0);
        }
    }
    let current = peek_u16(h, this, 0x48);
    if h.animation_looping(this, current) != 1 {
        return;
    }
    let (got, animation, speed, ms, data) = h.top_fire_forget(this);
    if got != 1 {
        return;
    }
    let mut attack = 0;
    let mut cast = 0;
    if h.animation_attack(this, animation) != 0 || animation == READY {
        attack = data;
        if data != 0 {
            let to = h.dword(0x2d0);
            h.copy_attack_data(to, data);
        }
    }
    if matches!(animation, 0x2728..=0x272b) {
        h.footstep(this);
    }
    if CAST_ANIMATIONS.contains(&animation) {
        cast = data;
        if data != 0 {
            let to = h.dword(0x2d4);
            h.copy_attack_data(to, data);
        }
    }
    let old = peek_u16(h, this, 0x48);
    h.test_and_re_equip_weapons(this, old, animation);
    poke_u16(h, this, 0x48, animation);
    if h.animation_hide_equipped_items(this, animation) != 0 {
        crate_hide(h, this);
    }
    let mut out_of_place = false;
    if h.dword(0x50) != 0 {
        h.set_dword(0x50, 0);
        let p = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
        let o = [h.dword(0x30), h.dword(0x34), h.dword(0x38)];
        let base = h.dword(0x68);
        h.anim_base_position(base, p);
        let base = h.dword(0x68);
        h.anim_base_direction(base, o);
        let base = h.dword(0x68);
        h.anim_base_6c(base, 0);
        let base = h.dword(0x68);
        h.anim_base_70(base, 0);
        h.abort_fire_forget(this, 0);
    }
    if h.animation_play_out_of_place(this, animation) != 0 {
        h.set_dword(0x50, 1);
        let base = h.dword(0x68);
        h.anim_base_position(base, [0; 3]);
        let base = h.dword(0x68);
        h.anim_base_orientation(base, [1.0f32.to_bits(), 0, 0, 0]);
        let base = h.dword(0x68);
        h.anim_base_6c(base, 1);
        let base = h.dword(0x68);
        h.anim_base_70(base, 1);
        out_of_place = true;
        h.set_dword(0x54, 1);
    }
    let base = h.dword(0x68);
    if h.animation_overlay(this, animation) != 0 {
        h.anim_base_overlay(base, animation, 1);
    } else {
        h.anim_base_play(base, animation, f32::from_bits(speed), if out_of_place { 3 } else { 1 }, 0.0);
    }
    h.set_dword(0x64, ms);
    if data != 0 {
        h.play_hit_sound(this, data, 1);
    }
    h.remove_top_fire_forget(this);
    if attack != 0 {
        h.void_return(attack);
        h.operator_delete(attack);
    }
    if cast != 0 {
        h.void_return(cast);
        h.operator_delete(cast);
    }
}

/// HideEquippedItems with two empty resrefs, as AnimateFireAndForget calls it.
fn crate_hide<H: CombatHost + ?Sized>(h: &mut H, this: u32) {
    h.hide_equipped_items(this);
}

// ---------------------------------------------------------------------------------------------------------------
// SwitchWeaponEvent

pub fn switch_weapon_event<H: CombatHost + ?Sized>(h: &mut H, name: Option<&[u8]>) {
    let mut power = 1u32;
    let mut force = 0u32;
    let mut loading = 0u32;
    if name == Some(b"AppearanceForceUpdate") {
        force = 1;
        if h.dword(0x138) == 0 {
            power = 0;
        }
    }
    if name == Some(b"Loading") {
        loading = 1;
        power = 0;
    }
    let this = h.this();
    let right_id = eq::get_equipped_item_id(h, 0x10);
    let right = h.item_by_id(right_id);
    let left_id = eq::get_equipped_item_id(h, 0x20);
    let left = h.item_by_id(left_id);
    let row = appearance_row(h, this);
    let (found, value) = h.float_named(table::APPEARANCE, i32::from(row), "WEAPONSCALE");
    let scale = if found == 0 { 1.0 } else { value };
    let mut part_item = 0u32;
    if h.dword(0x278) != right_id || force != 0 {
        if right != 0 {
            hand(h, right, 0x278, "rhand", 1, power, 0x10, force | loading, scale);
        } else {
            empty_hand(h, &mut part_item, 0xf7, 1, force | loading);
        }
        h.set_dword(0x278, right_id);
    }
    if h.dword(0x27c) != left_id || force != 0 {
        if left != 0 {
            hand(h, left, 0x27c, "lhand", 0, power, 0x20, 0, scale);
        } else {
            empty_hand(h, &mut part_item, 0xfb, 0, 0);
        }
        h.set_dword(0x27c, left_id);
    }
}

#[allow(clippy::too_many_arguments)]
fn hand<H: CombatHost + ?Sized>(h: &mut H, item: u32, last: usize, node: &str, right: u32, power: u32, slot: u32, reload: u32, scale: f32) {
    let this = h.this();
    let gob = h.object_gob(item.wrapping_add(0x10), 0xff, 1);
    h.item_possessor(item, this);
    let id = h.dword(4);
    h.poke(item, 0x164, id);
    if gob == 0 {
        return;
    }
    let player = h.player_creature();
    h.gob_c4(gob, if this == player { 2 } else { 4 });
    if h.has_visual_effect(this, 8000) != 0 {
        let old = h.item_by_id(h.dword(last));
        if old != 0 {
            h.item_hide(old.wrapping_add(0x10));
        }
        if item != 0 {
            h.item_show(item.wrapping_add(0x10));
        }
    }
    let base = h.dword(0x68);
    let model = h.peek(item, 0x14);
    h.anim_base_attach(base, model, node, right, scale);
    let current = peek_u16(h, this, 0x48);
    if h.animation_looping(this, current) != 0 {
        let current = peek_u16(h, this, 0x48);
        h.set_animation_now(this, current, 0, 0);
    }
    let instant = eq::get_last_instant(h, slot);
    h.power_item(item, power, 0, u32::from(instant == 0), reload);
}

fn empty_hand<H: CombatHost + ?Sized>(h: &mut H, part_item: &mut u32, part: u32, right: u32, reload: u32) {
    let this = h.this();
    let model = h.object_gob(this, part, 1);
    if model != 0 {
        *part_item = h.part_item(model);
        if *part_item != 0 {
            h.poke(*part_item, 0x164, INVALID);
        }
    }
    if *part_item != 0 {
        let instant = eq::get_last_instant(h, 0x10);
        h.power_item(*part_item, 0, 0, u32::from(instant == 0), reload);
    }
    let base = h.dword(0x68);
    h.anim_base_attach(base, INVALID, "", right, 1.0);
}

// the spell cast's conjure visual

/// The animations that keep the conjure visual.
pub const CONJURE_ANIMATIONS: [u16; 14] = [0x271f, 0x2720, 0x2af8, 0x2721, 0x2722, 0x2723, 0x2724, 0x274d, 0x280a, 0x280b, 0x280c, 0x280d, 0x2815, 0x28a1];
/// The ones that start the cast at once (its second list): set before the conjure test, so only 0x271f
/// 0x2720 and 0x2af8 ever load a conjure visual.
pub const CAST_START_ANIMATIONS: [u16; 11] = [0x2721, 0x2722, 0x2723, 0x2724, 0x274d, 0x280a, 0x280b, 0x280c, 0x280d, 0x2815, 0x28a1];

/// A resref copied as CResRef's operator= does: sixteen bytes, each through tolower.
fn resref_lower<H: CombatHost + ?Sized>(h: &H, object: u32, offset: u32) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (i, b) in h.bytes(object, offset, 16).into_iter().enumerate() {
        out[i] = b.to_ascii_lowercase();
    }
    out
}

fn dwords(b: &[u8; 16]) -> [u32; 4] {
    std::array::from_fn(|i| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap()))
}

pub fn update_cast_visual<H: CombatHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let animation = peek_u16(h, this, 0x48);
    let mut on = 0u32;
    let mut spell = 0u32;
    if CONJURE_ANIMATIONS.contains(&animation) {
        on = 1;
        spell = h.spell(h.dword(0x2dc));
    }
    if CAST_START_ANIMATIONS.contains(&animation) && h.dword(0x2d8) == 0 {
        let cast = h.dword(0x308);
        h.poke(cast, 0x18, 5000);
        h.poke(cast, 0x1c, 5000);
        let cast = h.dword(0x308);
        h.poke(cast, 0x20, 0);
        h.set_dword(0x2d8, 1);
    }
    if on == 1 && h.dword(0x2d8) == 0 && spell != 0 {
        let mut hand = [0u8; 16];
        let stats = h.dword(0x310);
        let class = u32::from(peek_u16(h, stats, 0x24));
        let classes = h.peek(h.global(0x00a1_b4d0), 0x128);
        if h.peek(classes.wrapping_add(class.wrapping_mul(0x34)), 0x20) != 0 {
            let appearance = h.dword(0x224);
            hand = if peek_u8(h, appearance, 0x1b) == 1 { resref_lower(h, spell, 0x92) } else { resref_lower(h, spell, 0x82) };
        }
        let head = resref_lower(h, spell, 0xa2);
        let cast = h.dword(0x308);
        h.unload_conjure_visual(cast);
        let cast = h.dword(0x308);
        h.unload_cast_visual(cast);
        let mut args = [0u32; 20];
        for (k, offset) in [0x52u32, 0x62, 0x72].into_iter().enumerate() {
            for j in 0..4u32 {
                args[k * 4 + j as usize] = u32::from_le_bytes(h.bytes(spell, offset + 4 * j, 4).try_into().unwrap());
            }
        }
        args[12..16].copy_from_slice(&dwords(&hand));
        args[16..20].copy_from_slice(&dwords(&head));
        let cast = h.dword(0x308);
        h.load_conjure_visual(cast, args, this);
        let cast = h.dword(0x308);
        h.poke(cast, 0x18, 5000);
        h.poke(cast, 0x1c, 5000);
        let cast = h.dword(0x308);
        h.poke(cast, 0x20, 0);
    }
    if on == 0 && h.dword(0x2d8) == 1 {
        let cast = h.dword(0x308);
        if h.peek(cast, 0x20) == 0 {
            h.unload_conjure_visual(cast);
            let cast = h.dword(0x308);
            h.unload_cast_visual(cast);
        }
        h.set_dword(0x2dc, u32::MAX);
    }
    let cast = h.dword(0x308);
    let ms = h.dword(0x44);
    h.cast_visual_frame(cast, ms);
    h.set_dword(0x2d8, on);
}

/// Triggers [`switch_weapon_event`] immediately when a tactical dynamic weapon swap has updated
/// right/left hand equipment slots (`0x10`/`0x20`), refreshing `rhand`/`lhand` visuals and weapon power.
pub fn trigger_dynamic_weapon_switch<H: CombatHost + ?Sized>(h: &mut H) -> bool {
    let right_id = eq::get_equipped_item_id(h, 0x10);
    let left_id = eq::get_equipped_item_id(h, 0x20);
    if h.dword(0x278) == right_id && h.dword(0x27c) == left_id {
        return false;
    }
    switch_weapon_event(h, None);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fistp_truncates_like_the_x87() {
        assert_eq!(fistp_trunc(1499.9), 1499);
        assert_eq!(fistp_trunc(-0.5), 0);
        assert_eq!(fistp_trunc(-1.5), u32::MAX);
        assert_eq!(fistp_trunc(f64::NAN), 0);
        assert_eq!(fistp_trunc(1e300), 0);
        assert_eq!(fistp_trunc(4_294_967_296.0 + 7.0), 7);
    }

    #[test]
    fn the_callbacks_are_registered_in_order() {
        // : sixteen handlers, the footstep with 50.0, the rest 9999.0; the hit gets the attack data.
        assert_eq!(CALLBACKS[0], (0x0076_2ee0, "snd_Footstep", Data::This, 50.0, 0x404));
        assert_eq!(CALLBACKS[1].2, Data::AttackData);
        assert!(CALLBACKS.iter().skip(1).all(|c| c.3 == 9999.0));
        let stores: Vec<usize> = CALLBACKS.iter().map(|c| c.4).collect();
        assert_eq!(stores[..3], [0x404, 0x408, 0x410]);
        assert!(stores.windows(2).skip(2).all(|w| w[1] == w[0] + 4));
    }

    #[test]
    fn the_hit_visual_rows() {
        assert_eq!(hit_visual_row(1, 7), 4024);
        assert_eq!(hit_visual_row(0, 7), 4003);
        assert_eq!(hit_visual_row(0, 1), 4004);
    }
}
