use crate::creature_combat::{Mem, peek_u16};
use crate::creature_equip as eq;
use crate::creature_state::client_app;

/// the game's OBJECT_INVALID global.
pub const INVALID_GLOBAL: u32 = 0x0099_4484;
pub const FOUND_BYTE: u32 = 0x0099_447f;
/// The ready stance.
pub const READY: u16 = 0x2711;
pub const PORTRAITS: u32 = 0x40;
pub const PORTRAIT_PREFIX: &str = "po_";

/// The calls these functions make out of themselves. `object` arguments are addresses.
pub trait ModelHost: Mem {
    /// An object's dispatch table slot `slot` with no argument but `args` (the monk visual's (0), a deleting destructor's
    /// slot 0 with 1,...): its answer.
    fn virtual_call(&mut self, object: u32, slot: u32, args: &[u32]) -> u32;
    /// / `(record)` on the appearance, and return_true_4 on it for flags 4 and 8.
    fn appearance_part(&mut self, function: u32, appearance: u32, record: u32);
    /// GetGameObjectArray.
    fn game_object_array(&mut self) -> u32;
    /// CGameObjectArray::GetGameObject (`(id, &out)`): its byte answer and what it wrote.
    fn get_game_object(&mut self, array: u32, id: u32) -> (u8, u32);
    /// `(possessor)` on a client item.
    fn item_set_possessor(&mut self, item: u32, possessor: u32);
    /// The creature's dispatch table `(&out, flag)`: its portrait's sixteen bytes.
    fn portrait_resref(&mut self, flag: u32) -> [u8; 16];
    /// void_return on the creature: a no-op the engine calls with a value it built.
    fn void_return(&mut self, arg: u32);
    /// CSWCCreatureAppearance::SetAppearanceAlignment (`(good_evil)`).
    fn set_appearance_alignment(&mut self, appearance: u32, good_evil: u32);
    /// CExoString::operator=(const CExoString &) on `to`.
    fn exo_assign(&mut self, to: u32, from: u32);
    /// The anim base's dispatch table `(id, &name, hand, scale)` with an empty name: the hand's item hung (here: none).
    fn anim_base_hang(&mut self, base: u32, id: u32, name: &str, hand: u32, scale: f32);
    /// C2DA::GetCExoStringEntry by column name (`(row, &column, &out)`): the text it left (the cell, or the
    /// table's default when it answers 0).
    fn string_entry_named(&mut self, table: u32, row: u32, column: &str) -> String;

    // --- the weapon switch, the equip, the dressing driver, the draw key
    /// A Gob's (or an item's model's) dispatch table `(part, flag)`: its part.
    fn model_part(&mut self, object: u32, part: u32, flag: u32) -> u32;
    /// The anim base's dispatch table `(animation)`: 1 when it has the animation.
    fn anim_base_has(&mut self, base: u32, animation: u32) -> u32;
    /// CSWCCreature::ComputeWeaponOverlays (`(mode, unused)`) on `creature`.
    fn compute_weapon_overlays(&mut self, creature: u32, mode: u32, b: u32);
    /// on the creature: SetAnimation's fidget timer reset.
    fn reset_fidget(&mut self);
    /// CSWCCreature::PlayDrawAnimation (`(animation)`).
    fn play_draw_animation(&mut self, animation: u32);
    /// CSWCItem::PowerItem (0x7fe6c0, `(a, b, c, d)`).
    fn power_item(&mut self, item: u32, a: u32, b: u32, c: u32, d: u32);
    fn switch_weapon_event(&mut self, a: u32, name: u32, creature: u32);
    /// CClientExoApp::GetItemByGameObjectID.
    fn item_by_id(&mut self, id: u32) -> u32;
    /// CSWCCreature::UpdateWeaponClass.
    fn update_weapon_class(&mut self);
    fn appearance_build(&mut self, function: u32, appearance: u32, record: u32) -> u32;
    fn set_place(&mut self, slot: u32, value: [u32; 3]);
    /// CSWCObject::AnimationLooping (`(animation)`): 1 for a looping animation.
    fn animation_looping(&mut self, animation: u32) -> u32;
    /// CSWCObject::AbortFireForgetAnimation (0x7f0300, `(0)`).
    fn abort_fire_forget(&mut self, a: u32);
    /// CSWCCreature::UpdateShadowBlob.
    fn update_shadow_blob(&mut self);
    /// (the looping creature sound set up, creature_loop.rs).
    fn set_up_looping_sound(&mut self);
    /// on the appearance.
    fn appearance_finish(&mut self, appearance: u32);
    /// CClientExoAppInternal::GetPlayerCreature.
    fn internal_player_creature(&mut self, internal: u32) -> u32;
    /// CSWCObject::GetServerObject on `creature`, and the server object's dispatch table (AsSWSCreature):
    /// GetServerCreature's two calls.
    fn server_object_of(&mut self, creature: u32) -> u32;
    fn as_server_creature(&mut self, object: u32) -> u32;
    fn server_dead(&mut self, creature: u32) -> u32;
    fn server_hit_points(&mut self, creature: u32) -> i16;
    fn server_area(&mut self, creature: u32) -> u32;
    fn server_client_creature(&mut self, creature: u32) -> u32;
    /// : the client object an id names.
    fn game_object(&mut self, id: u32) -> u32;
    /// CSWSCreature::SetCombatState (`(a, b, c)`).
    fn server_set_combat_state(&mut self, creature: u32, a: u32, b: u32, c: u32);
    /// on the client internal: whether the player is moving (the draw plays on the overlay layer).
    fn moving(&mut self, internal: u32) -> u32;
    /// The anim base's dispatch table `(animation, 1)` (the row, a word) and `(row)` (the overlay played).
    fn anim_base_row(&mut self, base: u32, animation: u32, flag: u32) -> u16;
    fn anim_base_overlay(&mut self, base: u32, row: u32);
    /// CSWCObject::InsertFireForgetAnimation (`(animation, ms, speed, a, b)`).
    fn insert_fire_forget(&mut self, creature: u32, animation: u32, ms: u32, speed: f32, a: u32, b: u32);

    // --- LoadModel and RequestModel
    /// operator new and the anim base's constructor for `kind` (0 CSWCAnimBase 0xfc bytes, 1 CSWCAnimBaseHead 0x1d0, 2
    /// CSWCAnimBaseWield 0x1dc, 3 CSWCAnimBaseHeadWield 0x22c with 1, 0xb CSWCAnimBaseTW 0x180), the pointer moved to
    /// its virtual CSWCAnimBaseTW base for kinds 1 to 3 (the vbtable's +4); 0 when the allocation failed.
    fn new_anim_base(&mut self, kind: u8) -> u32;
    /// CSWAnimBase::Set (`(index, value)`).
    fn anim_base_set(&mut self, base: u32, index: u32, value: f32);
    /// The anim base's dispatch table `(&resref, part)`: its LoadModel.
    fn anim_base_load(&mut self, base: u32, resref: u32, part: u32) -> u32;
    /// The anim base's dispatch table +8 `(part)`: the part's Gob.
    fn anim_base_gob(&mut self, base: u32, part: u32) -> u32;
    fn gob_call(&mut self, gob: u32, slot: u32, args: &[u32]);
    /// The Gob's dispatch table `(name, &position, &orientation)`: whether the node was found, and the position it left
    /// (the caller's zeros otherwise).
    fn gob_node_position(&mut self, gob: u32, name: &str) -> (u32, [u32; 3]);
    /// RegisterCallbacks.
    fn register_callbacks(&mut self);
    /// CSWSCreature::GetMaxForcePoints.
    fn max_force_points(&mut self, creature: u32) -> u16;
    fn is_resident(&mut self, name: &str) -> u32;
    fn request_aurora_model(&mut self, name: &str);
}

pub const ANIM_BASE_SETTINGS: [f32; 4] = [1850.0, 6600.0, 0.925, 3.3];
/// The anim base kinds a model can ask for.
pub const ANIM_BASE_KINDS: [u8; 5] = [0, 1, 2, 3, 0xb];
/// LoadModel's shadow kind for the parts and the portrait id it compares with.
pub const SHADOW_KIND: u32 = 0x0099_4474;
pub const NO_PORTRAIT_ID: u32 = 0x0099_a8b8;
/// The node the head's conjure height comes from, and the height without it.
pub const HEAD_CONJURE: &str = "headconjure";
pub const CONJURE_HEIGHT: f32 = 2.1;

/// The kinds the game's switch builds (its jump table: 0..3 and 0xb; anything else answers 0).
fn builds(kind: u8) -> bool {
    ANIM_BASE_KINDS.contains(&kind)
}

fn set_up_anim_base<H: ModelHost + ?Sized>(h: &mut H, at: u32) {
    for (i, v) in ANIM_BASE_SETTINGS.iter().enumerate() {
        let base = h.peek(h.this(), at);
        h.anim_base_set(base, i as u32, *v);
    }
}

pub fn request_model<H: ModelHost + ?Sized>(h: &mut H, resref: u32, kind: u8) -> u32 {
    let this = h.this();
    let base = h.peek(this, 0x68);
    if base == 0 || crate::creature_combat::peek_u8(h, base, 0xc4) != kind {
        if !builds(kind) {
            return 0;
        }
        let new = h.new_anim_base(kind);
        h.poke(this, 0x370, new);
        if h.peek(this, 0x370) == 0 {
            return 0;
        }
        set_up_anim_base(h, 0x370);
        h.poke(this, 0x374, 0.0f32.to_bits());
        if h.peek(this, 0x68) == 0 {
            let new = h.peek(this, 0x370);
            h.poke(this, 0x68, new);
            h.poke(this, 0x200, 0.0f32.to_bits());
            h.poke(this, 0x370, 0);
        }
    }
    let name = crate::creature_state::resref_text(h, resref);
    if h.is_resident(&name) == 0 {
        h.request_aurora_model(&name);
    }
    1
}

/// The x87 steps of LoadModel's alignment colour: `t` as a float, then `t × p + (1 − t) × 0.65` and
/// its like at 53 bits, stored as floats.
fn alignment_colour(good_evil: i16) -> [f32; 4] {
    const MID: f64 = 0.649_999_976_158_142_1;
    const LIGHT_A: f64 = 0.009_999_999_776_482_582;
    const LIGHT_B: f64 = 0.050_000_000_745_058_06;
    let g = i32::from(good_evil);
    let mix = |t: f32, p: f64| ((f64::from(t) * p) + ((1.0 - f64::from(t)) * MID)) as f32;
    let up = |t: f32| (((1.0 - f64::from(t)) * MID) + f64::from(t)) as f32;
    if g > 60 {
        let t = (f64::from(g - 60) / 40.0) as f32;
        [mix(t, LIGHT_A), mix(t, LIGHT_B), 1.0, t]
    } else if g > 40 {
        if g >= 50 {
            let t = (f64::from(50 - g) / 10.0) as f32;
            [up(t), up(t), 0.9, t]
        } else {
            let t = (f64::from(g - 40) / 10.0) as f32;
            [1.0, up(t), up(t), t]
        }
    } else {
        let t = (f64::from(40 - g) / 40.0) as f32;
        [1.0, mix(t, LIGHT_B), mix(t, LIGHT_A), t]
    }
}

pub fn load_model<H: ModelHost + ?Sized>(h: &mut H, resref: u32, part: u8, kind: u8) -> u32 {
    let this = h.this();
    if h.peek(this, 0x370) != 0 {
        let old = h.peek(this, 0x68);
        if old != 0 {
            h.virtual_call(old, 0, &[1]);
            h.poke(this, 0x68, 0);
        }
        let new = h.peek(this, 0x370);
        h.poke(this, 0x68, new);
        h.poke(this, 0x370, 0);
        let pending = x87_float_copy(h.peek(this, 0x374));
        h.poke(this, 0x200, pending);
        h.poke(this, 0x374, 0.0f32.to_bits());
    }
    let base = h.peek(this, 0x68);
    if base == 0 || crate::creature_combat::peek_u8(h, base, 0xc4) != kind {
        let old = h.peek(this, 0x68);
        if old != 0 {
            h.virtual_call(old, 0, &[1]);
            h.poke(this, 0x68, 0);
        }
        if !builds(kind) {
            return 0;
        }
        let new = h.new_anim_base(kind);
        h.poke(this, 0x68, new);
        if h.peek(this, 0x68) == 0 {
            return 0;
        }
        set_up_anim_base(h, 0x68);
        h.poke(this, 0x200, 0.0f32.to_bits());
    }
    let base = h.peek(this, 0x68);
    if h.anim_base_load(base, resref, u32::from(part)) == 0 {
        return 0;
    }
    if !(0xfc..=0xff).contains(&part) {
        return 1;
    }
    let base = h.peek(this, 0x68);
    let gob = h.anim_base_gob(base, u32::from(part));
    h.gob_call(gob, 0x74, &[this]);
    let shadow = h.global(SHADOW_KIND & !3) >> ((SHADOW_KIND & 3) * 8) & 0xff;
    h.gob_call(gob, 0x7c, &[shadow]);
    if part == 0xff {
        h.register_callbacks();
        let (found, at) = h.gob_node_position(gob, HEAD_CONJURE);
        let height = if found != 0 {
            let z = f64::from(f32::from_bits(at[2]));
            (z - z * 0.300_000_011_920_928_96 / 2.400_000_095_367_431_6) as f32
        } else {
            CONJURE_HEIGHT
        };
        h.poke(this, 0xa4, height.to_bits());
    }
    let server = server_creature_of(h, this);
    if server != 0 && h.peek(server, 0x24c) != 0 {
        h.gob_call(gob, 0x18c, &[1]);
    }
    if server != 0 && h.peek(server, 0x254) != 0 {
        h.gob_call(gob, 0x1a0, &[0]);
    } else {
        h.gob_call(gob, 0x1a0, &[1]);
    }
    if server != 0 && h.peek(server, 0x254) != 0 {
        h.gob_call(gob, 0x1a0, &[0]);
    }
    let stats = h.peek(this, 0x310);
    let good_evil = peek_u16(h, stats, 0x80);
    h.gob_call(gob, 0x168, &[u32::from(good_evil)]);
    let colour = alignment_colour(good_evil as i16);
    h.gob_call(gob, 0x170, &colour.map(f32::to_bits));
    let stats = h.peek(this, 0x310);
    let portrait = peek_u16(h, stats, 0x24);
    let none = h.global(NO_PORTRAIT_ID & !3) >> ((NO_PORTRAIT_ID & 3) * 8) & 0xffff;
    h.gob_call(gob, 0x178, &[u32::from(u32::from(portrait) != none)]);
    h.gob_call(gob, 0x180, &[1]);
    let server = server_creature_of(h, this);
    if server != 0 {
        let points = h.max_force_points(server);
        h.gob_call(gob, 0x160, &[u32::from(points)]);
    }
    1
}

pub fn x87_float_copy(bits: u32) -> u32 {
    if bits & 0x7f80_0000 == 0x7f80_0000 && bits & 0x007f_ffff != 0 { bits | 0x0040_0000 } else { bits }
}

pub fn server_creature_of<H: ModelHost + ?Sized>(h: &mut H, creature: u32) -> u32 {
    if h.server_object_of(creature) == 0 {
        return 0;
    }
    let object = h.server_object_of(creature);
    h.as_server_creature(object)
}

pub fn unload_monk_visuals<H: ModelHost + ?Sized>(h: &mut H) {
    let this = h.this();
    let visual = h.peek(this, 0x178);
    if visual == 0 {
        return;
    }
    h.virtual_call(visual, 0x4c, &[0]);
    let visual = h.peek(this, 0x178);
    if visual != 0 {
        h.virtual_call(visual, 0, &[1]);
    }
    h.poke(this, 0x178, 0);
    h.poke(this, 0x17c, 0);
    h.poke(this, 0x180, 0);
}

/// : with ready (0x2711) the looping animation, the creature's dispatch table `(0x2711, 0, 0)`
/// asks for it again (EquipToInventorySlot's re-request); 1.
pub fn request_ready_again<H: ModelHost + ?Sized>(h: &mut H) -> u32 {
    let this = h.this();
    if peek_u16(h, this, 0x58) == READY {
        h.virtual_call(this, 0x9c, &[u32::from(READY), 0, 0]);
    }
    1
}

pub fn set_creature_type<H: ModelHost + ?Sized>(h: &mut H, kind: u8) {
    let this = h.this();
    poke_u8(h, this, 0x220, kind);
    let base = h.peek(this, 0x68);
    poke_u8(h, base, 0xc6, kind);
}

/// The appearance's part functions calls by flag bit (1, 2, 4, 8).
pub const APPEARANCE_PARTS: [u32; 4] = [0x0085_c220, 0x0085_c500, 0x0078_eb80, 0x0078_eb80];

pub fn set_appearance_record<H: ModelHost + ?Sized>(h: &mut H, record: u32, flags: u8) -> u32 {
    let this = h.this();
    for (bit, function) in APPEARANCE_PARTS.iter().enumerate() {
        if flags & (1 << bit) != 0 {
            let appearance = h.peek(this, 0x224);
            h.appearance_part(*function, appearance, record);
        }
    }
    for k in 0..15 {
        let v = h.peek(record, 4 * k);
        h.poke(this, 0x334 + 4 * k, v);
    }
    1
}

pub fn release_item<H: ModelHost + ?Sized>(h: &mut H, id: u32) {
    if id == h.global(INVALID_GLOBAL) {
        return;
    }
    let array = h.game_object_array();
    let (answer, object) = h.get_game_object(array, id);
    let found = (h.global(FOUND_BYTE & !3) >> ((FOUND_BYTE & 3) * 8)) as u8;
    if answer != found {
        return;
    }
    let item = h.virtual_call(object, 0x34, &[]);
    h.item_set_possessor(item, 0);
}

pub fn set_portrait<H: ModelHost + ?Sized>(h: &mut H, resref: u32) {
    let this = h.this();
    let new = h.bytes(resref, 0, 16);
    let current = h.portrait_resref(0);
    if current[..] != new[..] {
        let stats = h.peek(this, 0x310);
        let lowered: Vec<u8> = new.iter().map(|b| tolower(*b)).collect();
        for k in 0..4 {
            let v = u32::from_le_bytes(lowered[4 * k..4 * k + 4].try_into().unwrap());
            h.poke(stats, 0x70 + 4 * k as u32, v);
        }
        h.portrait_resref(1);
        h.void_return(0);
    }
}

/// The CRT's tolower in the "C" locale.
pub fn tolower(b: u8) -> u8 {
    b.to_ascii_lowercase()
}

pub fn release_items<H: ModelHost + ?Sized>(h: &mut H) {
    let this = h.this();
    for slot in 0u32..20 {
        let id = eq::get_equipped_item_id(&crate::creature_combat::Other(h, this), slot);
        release_item(h, id);
    }
    if h.peek(this, 0x68) == 0 {
        return;
    }
    for hand in [0, 1] {
        let base = h.peek(this, 0x68);
        let invalid = h.global(INVALID_GLOBAL);
        h.anim_base_hang(base, invalid, "", hand, 1.0);
    }
}

pub fn set_good_evil<H: ModelHost + ?Sized>(h: &mut H, value: u16) {
    let this = h.this();
    let stats = h.peek(this, 0x310);
    if stats != 0 {
        let v = (value as i16).clamp(0, 100) as u16;
        poke_u16(h, stats, 0x80, v);
    }
    let appearance = h.peek(this, 0x224);
    if appearance != 0 {
        h.set_appearance_alignment(appearance, u32::from(value));
    }
}

pub fn set_alignment_word<H: ModelHost + ?Sized>(h: &mut H, value: u16) {
    let this = h.this();
    let stats = h.peek(this, 0x310);
    if stats != 0 {
        let v = (value as i16).clamp(-1, 100) as u16;
        poke_u16(h, stats, 0x82, v);
    }
}

pub fn set_names<H: ModelHost + ?Sized>(h: &mut H, first: u32, last: u32) {
    let this = h.this();
    let stats = h.peek(this, 0x310);
    h.exo_assign(stats.wrapping_add(0x14), first);
    let stats = h.peek(this, 0x310);
    h.exo_assign(stats.wrapping_add(0x1c), last);
    h.void_return(0);
    let id = h.peek(this, 4);
    h.void_return(id);
}

pub fn set_primary_pc_portrait_id<H: ModelHost + ?Sized>(h: &mut H, id: u16) {
    let this = h.this();
    if id != 0xffff {
        let table = h.peek(h.peek(h.global(crate::creature_state::RULES), 0x130), PORTRAITS);
        let cell = h.string_entry_named(table, u32::from(id), "BaseResRef");
        let text = format!("{PORTRAIT_PREFIX}{cell}");
        let mut bytes = [0u8; 16];
        for (k, b) in text.bytes().take(16).enumerate() {
            bytes[k] = tolower(b);
        }
        for k in 0..4 {
            let v = u32::from_le_bytes(bytes[4 * k..4 * k + 4].try_into().unwrap());
            h.poke(this, 0x14 + 4 * k as u32, v);
        }
    }
    poke_u16(h, this, 0x24, id);
}

/// The draw animation the weapon switch plays (0x2806) and the hands' model parts (0xf7 the right, 0xfb the left).
pub const DRAW: u32 = 0x2806;

pub fn weapon_switch<H: ModelHost + ?Sized>(h: &mut H, slot: u32, item: u32, instant: u32, quiet: u32) {
    let this = h.this();
    let part = match slot {
        0x10 => Some(0xf7),
        0x20 => Some(0xfb),
        _ => None,
    };
    let instant = if part.is_none() { 1 } else { instant };
    if let (Some(part), 0) = (part, instant) {
        let base = h.peek(this, 0x68);
        if h.anim_base_has(base, DRAW) == 1 {
            let mut held = h.peek(this, 0x154);
            if quiet != 0 {
                held = 1;
            }
            let mut old = 0;
            let gob = h.model_part(this, part, 1);
            if gob != 0 && h.virtual_call(gob, 0x78, &[]) == 6 {
                old = h.virtual_call(gob, 0x70, &[]);
            }
            if item != old && held == 0 {
                h.compute_weapon_overlays(this, 0, 0);
                h.reset_fidget();
                if crate::creature_combat::peek_u8(h, this, 0x90) != 0 {
                    h.play_draw_animation(DRAW);
                }
                if old != 0 {
                    h.power_item(old, 0, 0, 1, 0);
                }
            }
        }
    }
    h.switch_weapon_event(0, 0, this);
}

/// The weapon slots that pair (the two hands, and the two alternate hands 0x40000 / 0x80000).
fn pair(slot: u32) -> u32 {
    match slot {
        0x10 => 0x20,
        0x20 => 0x10,
        0x40000 => 0x80000,
        _ => 0x40000,
    }
}

pub fn equip_to_inventory_slot<H: ModelHost + ?Sized>(h: &mut H, slot: u32, item: u32, quiet: u32) {
    let this = h.this();
    let get = |h: &H, slot: u32| eq::get_equipped_item_id(&crate::creature_combat::Other(h, this), slot);
    let (gob, new) = if item != 0 {
        let gob = h.model_part(item.wrapping_add(0x10), 0xff, 1);
        let id = h.peek(item, 0x14);
        h.item_set_possessor(item, this);
        (gob, id)
    } else {
        (0, eq::INVALID)
    };
    let old = get(h, slot);
    let old_item = h.item_by_id(old);
    let mut held = false;
    let mut hide = true;
    if (get(h, 0x20) == old || get(h, 0x10) == old) && slot != 0x10 && slot != 0x20 {
        hide = false;
    }
    let others: Option<[u32; 3]> = match slot {
        0x10 => Some([0x20, 0x40000, 0x80000]),
        0x20 => Some([0x10, 0x40000, 0x80000]),
        0x40000 => Some([0x10, 0x20, 0x80000]),
        0x80000 => Some([0x10, 0x20, 0x40000]),
        _ => None,
    };
    if let Some(others) = others
        && others.iter().any(|&o| get(h, o) == old)
    {
        held = true;
    }
    if old == h.global(INVALID_GLOBAL) {
        held = false;
    }
    let invalid = h.global(INVALID_GLOBAL);
    if others.is_some() {
        if get(h, slot) != new {
            let other = get(h, pair(slot));
            let keep = other != invalid && other == new;
            if !keep && !held {
                let id = get(h, slot);
                release_item(h, id);
            }
        }
        eq::set_equipped_item_id(&mut crate::creature_model::Own(h), slot, new);
        if slot == 0x10 || slot == 0x20 {
            h.update_weapon_class();
            let instant = eq::get_last_instant(&crate::creature_combat::Other(h, this), slot);
            weapon_switch(h, slot, item, instant, quiet);
            request_ready_again(h);
        }
    } else {
        if slot == 2 && gob != 0 {
            h.virtual_call(gob, 0x4c, &[0]);
        }
        if get(h, slot) != new {
            let id = get(h, slot);
            release_item(h, id);
        }
        eq::set_equipped_item_id(&mut crate::creature_model::Own(h), slot, new);
        if slot == 1 && item != 0 {
            let id = h.peek(this, 4);
            h.poke(item, 0x164, id);
        }
    }
    if old_item != 0 && old_item != item && h.model_part(old_item.wrapping_add(0x10), 0xff, 1) != 0 && hide {
        h.virtual_call(old_item.wrapping_add(0x10), 0x80, &[]);
    }
    if item != 0 {
        h.virtual_call(item.wrapping_add(0x10), 0x84, &[0]);
    }
}

/// The creature's own block through a host, for the standalone setters that write it.
pub struct Own<'a, H: Mem + ?Sized>(pub &'a mut H);

impl<H: Mem + ?Sized> eq::Block for Own<'_, H> {
    fn dword(&self, offset: usize) -> u32 {
        self.0.peek(self.0.this(), offset as u32)
    }
    fn set_dword(&mut self, offset: usize, value: u32) {
        let this = self.0.this();
        self.0.poke(this, offset as u32, value);
    }
}

/// The appearance builders runs by flag bit (2 the head, 4 the tail, 8 the wings); bit 1 is the body
pub const BODY: u32 = 0x0085_a1f0;
pub const APPEARANCE_BUILDERS: [u32; 3] = [0x0085_a6c0, 0x0085_a7c0, 0x0085_a8d0];

pub fn rebuild_appearance<H: ModelHost + ?Sized>(h: &mut H, record: u32, flags: u8, refresh: u32, keep_alignment: u32) -> u32 {
    let this = h.this();
    h.virtual_call(this, 0xe0, &[]);
    let looping = peek_u16(h, this, 0x58);
    if flags & 1 != 0 {
        let position = crate::creature_combat::peek3(h, this, 0x24);
        let target = crate::creature_combat::peek3(h, this, 0x1e4);
        let orientation = crate::creature_combat::peek3(h, this, 0x30);
        let moving = crate::creature_combat::peek3(h, this, 0x1cc);
        let standing = crate::creature_combat::peek3(h, this, 0x1d8);
        let appearance = h.peek(this, 0x224);
        if h.appearance_build(BODY, appearance, record) == 0 {
            return 0;
        }
        h.set_place(0x8c, position);
        for (k, v) in target.iter().enumerate() {
            h.poke(this, 0x1e4 + 4 * k as u32, *v);
        }
        h.set_place(0x88, orientation);
        let f = |v: [u32; 3]| [f32::from_bits(v[0]), f32::from_bits(v[1]), f32::from_bits(v[2])];
        for (at, v) in [(0x1cc, moving), (0x1d8, standing)] {
            let n = crate::combat_fx::normalize(f(v));
            for (k, x) in n.iter().enumerate() {
                h.poke(this, at + 4 * k as u32, x.to_bits());
            }
        }
    }
    for (bit, function) in APPEARANCE_BUILDERS.iter().enumerate() {
        if flags & (2 << bit) != 0 {
            let appearance = h.peek(this, 0x224);
            h.appearance_build(*function, appearance, record);
        }
    }
    if flags & 3 != 0 {
        if h.animation_looping(u32::from(looping)) == 1 {
            poke_u16(h, this, 0x58, looping);
        }
        h.abort_fire_forget(0);
    }
    h.update_shadow_blob();
    if refresh != 0 {
        h.virtual_call(this, 0xe4, &[]);
    }
    h.set_up_looping_sound();
    if keep_alignment == 0 {
        let stats = h.peek(this, 0x310);
        let good_evil = peek_u16(h, stats, 0x80);
        let appearance = h.peek(this, 0x224);
        h.set_appearance_alignment(appearance, u32::from(good_evil));
    }
    let appearance = h.peek(this, 0x224);
    h.appearance_finish(appearance);
    1
}

/// The draw key's overlay row (0x27ad), its fire-and-forget animation (0x27ae for 1500 ms) and the cooldown.
pub const DRAW_OVERLAY: u32 = 0x27ad;
pub const DRAW_KEY_ANIMATION: u32 = 0x27ae;
pub const DRAW_COOLDOWN_MS: u32 = 1000;

pub fn draw_weapons<H: ModelHost + ?Sized>(h: &mut H) {
    let internal = h.this();
    let first = h.internal_player_creature(internal);
    if h.peek(first, 0x464) as i32 > 0 {
        return;
    }
    let player = h.internal_player_creature(internal);
    h.compute_weapon_overlays(player, 0, 1);
    let player = h.internal_player_creature(internal);
    let server = server_creature_of(h, player);
    let down = server == 0 || h.server_dead(server) != 0 || (h.peek(server, 0x11ac) != 0 && h.server_hit_points(server) <= 0);
    if !down {
        let area = h.server_area(server);
        if h.peek(area, 0x2e4) != 0 {
            return;
        }
        let client = h.server_client_creature(server);
        let base = h.peek(client, 0x68);
        let stance = crate::creature_combat::peek_u8(h, base, 0xc5);
        if stance == 1 || stance == 8 {
            return;
        }
        for slot in [0x10, 0x20] {
            let player = h.internal_player_creature(internal);
            let id = eq::get_equipped_item_id(&crate::creature_combat::Other(h, player), slot);
            if id == eq::INVALID {
                continue;
            }
            let object = h.game_object(id);
            if object == 0 || h.virtual_call(object, 0x34, &[]) == 0 {
                continue;
            }
            let item = h.virtual_call(object, 0x34, &[]);
            h.power_item(item, 1, 0, 1, 0);
        }
        h.server_set_combat_state(server, 1, 2, 0);
    }
    if h.moving(internal) != 0 {
        let player = h.internal_player_creature(internal);
        let base = h.peek(player, 0x68);
        let player = h.internal_player_creature(internal);
        let base2 = h.peek(player, 0x68);
        let row = h.anim_base_row(base, DRAW_OVERLAY, 1);
        h.anim_base_overlay(base2, u32::from(row));
    } else {
        let player = h.internal_player_creature(internal);
        h.insert_fire_forget(player, DRAW_KEY_ANIMATION, 1500, 1.0, 0, 0);
    }
    h.poke(first, 0x464, DRAW_COOLDOWN_MS);
}

/// Writes the byte at `object + offset`.
pub fn poke_u8<H: Mem + ?Sized>(h: &mut H, object: u32, offset: u32, value: u8) {
    let at = offset & !3;
    let shift = (offset & 3) * 8;
    let old = h.peek(object, at);
    h.poke(object, at, (old & !(0xff << shift)) | (u32::from(value) << shift));
}

/// Writes the word at `object + offset` (any alignment).
pub fn poke_u16<H: Mem + ?Sized>(h: &mut H, object: u32, offset: u32, value: u16) {
    poke_u8(h, object, offset, value as u8);
    poke_u8(h, object, offset + 1, (value >> 8) as u8);
}

/// The word at `object + offset` (re-exported for the hosts).
pub fn word<H: Mem + ?Sized>(h: &H, object: u32, offset: u32) -> u16 {
    peek_u16(h, object, offset)
}

/// The client app, for the hosts.
pub fn app<H: Mem + ?Sized>(h: &H) -> u32 {
    client_app(h)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_alignment_colour_is_expected_x87() {
        assert_eq!(super::alignment_colour(100), [0.009_999_999_776_482_582f64 as f32, 0.050_000_000_745_058_06f64 as f32, 1.0, 1.0]);
        assert_eq!(super::alignment_colour(0), [1.0, 0.050_000_000_745_058_06f64 as f32, 0.009_999_999_776_482_582f64 as f32, 1.0]);
        let mid = 0.649_999_976_158_142_1f64 as f32;
        assert_eq!(super::alignment_colour(50), [mid, mid, 0.9, 0.0]);
        let c = super::alignment_colour(45);
        assert_eq!(c[0], 1.0);
        assert_eq!(c[1], ((1.0 - 0.5) * 0.649_999_976_158_142_1f64 + 0.5) as f32);
        assert_eq!(c[3], 0.5);
    }

    #[test]
    fn a_float_through_the_x87_stack_comes_out_quiet() {
        assert_eq!(super::x87_float_copy(0x7f80_0001), 0x7fc0_0001);
        assert_eq!(super::x87_float_copy(0xff80_0100), 0xffc0_0100);
        assert_eq!(super::x87_float_copy(0x7fc0_0000), 0x7fc0_0000);
        assert_eq!(super::x87_float_copy(0x7f80_0000), 0x7f80_0000);
        assert_eq!(super::x87_float_copy(0x3f80_0000), 0x3f80_0000);
    }

    #[test]
    fn the_alignment_clamps_match_expected() {
        for (v, a, b) in [(-5i16, 0i16, -1i16), (-1, 0, -1), (0, 0, 0), (55, 55, 55), (100, 100, 100), (101, 100, 100), (i16::MIN, 0, -1)] {
            assert_eq!(v.clamp(0, 100), a);
            assert_eq!(v.clamp(-1, 100), b);
        }
    }
}
