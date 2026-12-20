//! The variants by the creature's server tag ("kreia", "visasmarr", and "handmaiden" with appearance 0x1c6): the head
//! slot item (1) keeps its own model off them and on a model they already have, the item's
//! texture is set to DEFAULT and it is shown: the hooded and unhooded heads of the three women whose
//! heads the game draws itself.

use super::read::ClientReader;
use super::world_host::{Arg, RULES, VIRTUAL, WorldHost, client_app, read_loc, resref_lower};
use crate::toserver::Decline;

pub const APPEARANCE: u32 = 0x0080_4f10;
pub const CREATE_ITEM: u32 = 0x0080_1fa0;
/// : the item's look (another package's; its reads are [`read_look`]).
pub const LOOK: u32 = 0x0080_fde0;

/// The callees.
pub mod callee {
    pub const OBJECT_ARRAY: u32 = 0x0073_f4b0;
    pub const GET_CREATURE: u32 = 0x0073_f550;
    pub const GET_MODULE: u32 = 0x0073_f430;
    /// (the creature): its names.
    pub const SET_NAMES: u32 = 0x0077_10b0;
    pub const STOP_LOOPING_SOUND: u32 = 0x0077_0f40;
    /// C2DA::GetINTEntry(row, &column, &out) and GetCExoStringEntry(row, &column, &out), by column name.
    pub const INT_ENTRY: u32 = 0x0071_bcf0;
    pub const STRING_ENTRY: u32 = 0x0071_b1d0;
    /// CSWCCreature::SetNewLoopingCreatureSound(&name), SetSoundSet(word).
    pub const SET_LOOPING_SOUND: u32 = 0x0077_0e60;
    pub const SET_SOUND_SET: u32 = 0x0076_5940;
    /// CClientExoApp::GetItemByGameObjectID(id).
    pub const GET_ITEM: u32 = 0x0073_f530;
    /// CGameObjectArray::AddExternalObject(&id, object, 1).
    pub const ADD_EXTERNAL: u32 = 0x0053_db00;
    /// CSWBaseItemArray::GetBaseItem(id).
    pub const BASE_ITEM: u32 = 0x006d_5200;
    /// HandleServerToPlayerActiveItemProperties(id) (on the message; it reads the item's properties).
    pub const ITEM_PROPERTIES: u32 = 0x0080_f870;
    /// CSWCCreature::GetServerCreature.
    pub const SERVER_CREATURE: u32 = 0x0077_d800;
    /// CSWCCreature::GetArmourClass (its answer is dropped).
    pub const ARMOUR_CLASS: u32 = 0x0077_0fa0;
    /// CSWCCreature::EquipToInventorySlot(slot, item, 0).
    pub const EQUIP: u32 = 0x0076_e130;
    pub const REBUILD: u32 = 0x0076_d200;
    pub const REBUILD_QUEUED: u32 = 0x0076_d4f0;
    /// CClientExoApp::GetAreaNotReadyToDisplay, (the client app).
    pub const AREA_NOT_READY: u32 = 0x0074_0020;
    pub const APP_FLAG: u32 = 0x0073_f680;
    /// CSWCCreature::SetLastInstant(slot, bool), SetEquippedItemID(slot, id), UpdateWeaponClass, UpdateShadowBlob.
    pub const SET_LAST_INSTANT: u32 = 0x0076_eb20;
    pub const SET_EQUIPPED_ID: u32 = 0x0076_e8a0;
    pub const UPDATE_WEAPON_CLASS: u32 = 0x0076_d590;
    pub const UPDATE_SHADOW_BLOB: u32 = 0x0077_4620;
    /// (the item).
    pub const ITEM_HELD: u32 = 0x007f_d700;
    /// SwitchWeaponEvent(0, "Loading", creature).
    pub const SWITCH_WEAPON: u32 = 0x0076_37e0;
    /// CClientExoApp::GetPlayerCreature, GetPlayerCreatureId, GetPlayerByGameObjectID(id), SetPlayerCreature(id),
    /// AttachPlayerGameObjectToArea; CSWCModule::SetCameraFollow(id, 0).
    pub const PLAYER_CREATURE: u32 = 0x0073_f450;
    pub const PLAYER_CREATURE_ID: u32 = 0x0073_f470;
    pub const PLAYER_BY_OBJECT: u32 = 0x0073_f510;
    pub const SET_PLAYER_CREATURE: u32 = 0x0073_f910;
    pub const ATTACH_PLAYER: u32 = 0x0073_f850;
    pub const CAMERA_FOLLOW: u32 = 0x007f_3770;
    /// CSWCObject::AnimationLooping(anim), SetLoopingAnimation(anim).
    pub const ANIMATION_LOOPING: u32 = 0x007e_f500;
    pub const SET_LOOPING_ANIMATION: u32 = 0x007e_d950;
    // CreateItem's.
    /// allocator(size), CSWCItem::CSWCItem(base).
    pub const NEW: u32 = 0x0091_9723;
    pub const ITEM_CONSTRUCT: u32 = 0x007f_cf90;
    /// CSWBaseItem::GetIconResRef(&out, b1, b2), GetModelResRef(&out, b1, b2) (the base item).
    pub const ICON_RESREF: u32 = 0x006d_4e60;
    pub const MODEL_RESREF: u32 = 0x006d_5000;
    /// CExoResMan::Exists(&resref, type, 0).
    pub const EXISTS: u32 = 0x0071_1ed0;
}
use callee as c;

/// The rebuild switch.
pub const REBUILD_GLOBAL: u32 = 0x00a1_0c08;
/// The resource manager.
pub const RESMAN: u32 = 0x00a1_b490;
/// OBJECT_INVALID's global and AddExternalObject's success byte.
pub const INVALID_GLOBAL: u32 = 0x0099_4484;
pub const ADDED_GLOBAL: u32 = 0x0099_447f;
/// The resource types CreateItem asks for: TGA (3), TPC (0xbbf), MDL (0x7d2).
pub const TGA: u32 = 3;
pub const TPC: u32 = 0xbbf;
pub const MDL: u32 = 0x7d2;
/// CSWCItem's size.
pub const ITEM_SIZE: u32 = 0x1a8;

fn resref(text: &[u8]) -> [u8; 16] {
    let mut r = [0u8; 16];
    for (o, &b) in r.iter_mut().zip(text) {
        *o = b.to_ascii_lowercase();
    }
    r
}

pub fn create_item(h: &mut impl WorldHost, base: u32, b1: u8, b2: u8) -> u32 {
    let block = h.call(c::NEW, 0, &[Arg::Int(ITEM_SIZE)]);
    let item = if block == 0 { 0 } else { h.call(c::ITEM_CONSTRUCT, block, &[Arg::Int(base)]) };
    if item == 0 {
        return 0;
    }
    let rules = h.read(RULES);
    let items = h.read(rules.wrapping_add(0x34));
    let base_item = h.call(c::BASE_ITEM, items, &[Arg::Int(base)]);
    if base_item == 0 {
        return 0;
    }
    let shape = [Arg::Local, Arg::Int(u32::from(b1)), Arg::Int(u32::from(b2))];
    let (_, icon) = h.call_resref(c::ICON_RESREF, base_item, &shape);
    let mut r = resref_lower(icon);
    let resman = h.read(RESMAN);
    if h.call(c::EXISTS, resman, &[Arg::ResRef(r), Arg::Int(TGA), Arg::Int(0)]) == 0 && h.call(c::EXISTS, resman, &[Arg::ResRef(r), Arg::Int(TPC), Arg::Int(0)]) == 0 {
        r = resref_lower(read16(h, base_item.wrapping_add(0x4c)));
        let missing = h.call(c::EXISTS, resman, &[Arg::ResRef(r), Arg::Int(TGA), Arg::Int(0)]) == 0
            || h.call(c::EXISTS, resman, &[Arg::ResRef(r), Arg::Int(TPC), Arg::Int(0)]) == 0;
        if missing {
            h.call_resref(c::ICON_RESREF, base_item, &shape);
        }
    }
    write16(h, item.wrapping_add(0x138), resref_lower(r));
    h.write_byte(item.wrapping_add(0x11c), b1);
    h.write_byte(item.wrapping_add(0x11d), b2);
    let (_, model) = h.call_resref(c::MODEL_RESREF, base_item, &shape);
    r = resref_lower(model);
    if h.call(c::EXISTS, resman, &[Arg::ResRef(r), Arg::Int(MDL), Arg::Int(0)]) == 0 {
        r = resref_lower(read16(h, base_item.wrapping_add(0x5c)));
        if h.call(c::EXISTS, resman, &[Arg::ResRef(r), Arg::Int(MDL), Arg::Int(0)]) == 0 {
            h.call_resref(c::MODEL_RESREF, base_item, &shape);
        }
    }
    write16(h, item.wrapping_add(0x128), resref_lower(r));
    item
}

fn read16(h: &mut impl WorldHost, at: u32) -> [u8; 16] {
    let mut r = [0u8; 16];
    for (i, b) in r.iter_mut().enumerate() {
        *b = h.read_byte(at.wrapping_add(i as u32));
    }
    r
}

fn write16(h: &mut impl WorldHost, at: u32, r: [u8; 16]) {
    super::world_host::write_resref(h, at, r);
}

/// What wrote through its pointers: the base item (always), the variation BYTE (None when the message ran
/// out after the DWORD) and the two BYTEs it reads only for a base item whose (ModelType) is 1. A None leaves the
/// caller's local as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub base: u32,
    pub variation: Option<u8>,
    pub colours: Option<(u8, u8)>,
}

pub fn read_look(r: &mut ClientReader, h: &mut impl WorldHost) -> Result<(bool, Look), Decline> {
    let mut look = Look { base: r.dword(), ..Look::default() };
    if r.overflowed() {
        return Ok((false, look));
    }
    look.variation = Some(r.byte());
    let rules = h.read(RULES);
    let items = h.read(rules.wrapping_add(0x34));
    let base_item = h.call(c::BASE_ITEM, items, &[Arg::Int(look.base)]);
    if base_item == 0 {
        return Err(Decline::Refused("an item look whose base item the rules do not have"));
    }
    if h.read_byte(base_item.wrapping_add(0x18)) == 1 {
        look.colours = Some((r.byte(), r.byte()));
    }
    Ok((true, look))
}

/// The handler's weapon slot state (0x20: the right hand, 0x10: the left).
#[derive(Clone, Copy, Default)]
struct Weapon {
    item: u32,
    changed: bool,
    instant: u32,
}

/// `HandleServerToPlayerCreatureUpdate_Appearance` (the 'P' record's bytes after its kind): `(answer, bytes read)`
/// refused where the engine would read through null or use a local it never set.
pub fn apply_appearance(body: &[u8], h: &mut impl WorldHost) -> Result<(u32, u32), Decline> {
    let mut r = ClientReader::new(body);
    let answer = appearance(&mut r, h)?;
    Ok((answer, r.position()))
}

fn appearance(r: &mut ClientReader, h: &mut impl WorldHost) -> Result<u32, Decline> {
    let msg = h.message();
    let mut id = r.client_object();
    let mask = r.word();
    if r.overflowed() {
        return Ok(0);
    }
    let app = client_app(h);
    let array = h.call(c::OBJECT_ARRAY, app, &[]);
    let creature = h.call(c::GET_CREATURE, app, &[Arg::Int(id)]);
    if creature == 0 {
        return Ok(0);
    }
    let mut module = h.call(c::GET_MODULE, app, &[]);
    if module == 0 {
        return Ok(0);
    }
    let area = h.read(module.wrapping_add(0x48));
    if area == 0 {
        return Ok(0);
    }
    if mask & 0x400 != 0 {
        let first = read_loc(r, h);
        let last = read_loc(r, h);
        if r.overflowed() {
            return Ok(0);
        }
        h.call(c::SET_NAMES, creature, &[Arg::text(&first), Arg::text(&last)]);
    }
    if r.overflowed() {
        return Ok(0);
    }
    let mut flags: u8 = 0;
    let mut new_body = false;
    let block = h.read(creature.wrapping_add(0x224));
    let mut look = [0u8; 60];
    for (i, b) in look.iter_mut().enumerate() {
        *b = h.read_byte(block.wrapping_add(i as u32));
    }
    let word = |l: &[u8; 60], at: usize| u16::from_le_bytes([l[at], l[at + 1]]);
    if mask & 1 != 0 {
        let appearance = r.word();
        if r.overflowed() {
            return Ok(0);
        }
        if appearance != word(&look, 0x18) {
            if h.read(creature.wrapping_add(0x184)) != 0 {
                h.call(c::STOP_LOOPING_SOUND, creature, &[]);
            }
            let rules = h.read(RULES);
            let list = h.read(rules.wrapping_add(0x130));
            let table = h.read(list.wrapping_add(0x10));
            // the game's out local is not set before the call: a row the table lacks leaves it uninitialized.
            let mut row = 0u32;
            h.call_out(c::INT_ENTRY, table, &[Arg::Int(u32::from(appearance)), Arg::text(b"soundapptype"), Arg::Local], &mut row);
            let rules = h.read(RULES);
            let list = h.read(rules.wrapping_add(0x130));
            let sounds = h.read(list.wrapping_add(0x60));
            let (found, name) = h.call_string(c::STRING_ENTRY, sounds, &[Arg::Int(row), Arg::text(b"Looping"), Arg::Local]);
            if found != 0 {
                h.call(c::SET_LOOPING_SOUND, creature, &[Arg::text(&name)]);
            }
        }
        look[0x18..0x1a].copy_from_slice(&appearance.to_le_bytes());
    }
    for (bit, at) in [(2u16, 0x1c), (4, 0x1b), (0x80, 0x1a)] {
        if mask & bit != 0 {
            look[at] = r.byte();
        }
    }
    if mask & 0x4000 != 0 {
        look[0x30..0x34].copy_from_slice(&r.boolean().to_le_bytes());
    }
    for (bit, at) in [(0x8000u16, 0x34), (0x800, 0x21), (0x1000, 0x22), (8, 0x1d), (0x10, 0x1e), (0x20, 0x1f), (0x40, 0x20)] {
        if mask & bit != 0 {
            look[at] = r.byte();
        }
    }
    if mask & 0x2000 != 0 {
        let set = r.word();
        h.call(c::SET_SOUND_SET, creature, &[Arg::Int(u32::from(set))]);
    }
    // Each test re-reads the creature's, as the engine does.
    let body_differs = word(&look, 0x18) != live_word(h, creature, 0x18) || look[0x1c] != live_byte(h, creature, 0x1c) || look[0x1b] != live_byte(h, creature, 0x1b);
    if body_differs {
        flags = 0xef;
        new_body = true;
    }
    if look[0x1a] != live_byte(h, creature, 0x1a)
        || look[0x34] != live_byte(h, creature, 0x34)
        || u32::from_le_bytes(look[0x30..0x34].try_into().unwrap()) != live_dword(h, creature, 0x30)
    {
        flags |= 2;
    }
    if look[0x21] != live_byte(h, creature, 0x21) {
        flags |= 4;
    }
    if look[0x22] != live_byte(h, creature, 0x22) {
        flags |= 8;
    }
    let has_model = h.call(VIRTUAL | 0x98, creature, &[Arg::Int(0xff), Arg::Int(0)]) != 0;
    let (mut right, mut left) = (Weapon::default(), Weapon::default());
    if mask & 0x200 != 0 {
        let count = r.byte();
        if r.overflowed() {
            return Ok(0);
        }
        // variation and two colour BYTEs live in the handler's frame from entry to entry; None: never
        // written.
        let mut colours: Option<(u8, u8)> = None;
        let mut variation: Option<u8> = None;
        for _ in 0..count {
            let kind = r.byte();
            id = r.client_object();
            let slot = r.dword();
            if slot == 0x10 {
                left.instant = r.boolean();
            } else if slot == 0x20 {
                right.instant = r.boolean();
            }
            if r.overflowed() {
                return Ok(0);
            }
            if kind == b'A' {
                let (_, l) = read_look(r, h)?;
                if let Some(c) = l.colours {
                    colours = Some(c);
                }
                if let Some(v) = l.variation {
                    variation = Some(v);
                }
                let app = client_app(h);
                let mut item = h.call(c::GET_ITEM, app, &[Arg::Int(id)]);
                let rules = h.read(RULES);
                if item == 0 {
                    let gender = if look[0x1b] == 0 { 0x4d } else { 0x46 };
                    let Some(variation) = variation else {
                        return Err(Decline::Refused("an item made with a variation the look reader never set"));
                    };
                    item = equip_create(h, msg, l.base, variation, gender);
                    if item == 0 {
                        continue;
                    }
                    h.call(VIRTUAL | 4, item.wrapping_add(0x10), &[Arg::Int(id)]);
                    // AddExternalObject(&id, object, 1): the id by its address (logged as its value).
                    let added = h.call(c::ADD_EXTERNAL, array, &[Arg::Int(id), Arg::Int(item.wrapping_add(0x10)), Arg::Int(1)]) as u8;
                    if added != h.read_byte(ADDED_GLOBAL) {
                        continue;
                    }
                } else {
                    let items = h.read(rules.wrapping_add(0x34));
                    let base = h.read(item.wrapping_add(0xc));
                    if h.call(c::BASE_ITEM, items, &[Arg::Int(base)]) == 0 {
                        continue;
                    }
                }
                h.call_reading(c::ITEM_PROPERTIES, msg, &[Arg::Int(id)], r);
                let rules = h.read(RULES);
                let items = h.read(rules.wrapping_add(0x34));
                let base = h.read(item.wrapping_add(0xc));
                let base_item = h.call(c::BASE_ITEM, items, &[Arg::Int(base)]);
                if base_item == 0 {
                    return Err(Decline::Refused("an equipped item whose base item the rules do not have"));
                }
                if h.read_byte(base_item.wrapping_add(0x18)) == 1 {
                    let Some((a, b)) = colours else {
                        return Err(Decline::Refused("an item's colours from locals the look reader never set"));
                    };
                    look[0] = a;
                    look[1] = b;
                }
                let mut own_head = true;
                let server = h.call(c::SERVER_CREATURE, creature, &[]);
                if server != 0 {
                    let tag = h.text(server.wrapping_add(0x18));
                    let is = |t: &[u8]| tag.eq_ignore_ascii_case(t);
                    if is(b"kreia") || is(b"visasmarr") || (is(b"handmaiden") && word(&look, 0x18) == 0x1c6) {
                        own_head = false;
                    }
                }
                let object = item.wrapping_add(0x10);
                if slot == 1 || slot == 0x10 || slot == 0x20 {
                    if h.call(VIRTUAL | 0x98, object, &[Arg::Int(0xff), Arg::Int(1)]) == 0 {
                        if slot != 1 || own_head {
                            let model = read16(h, item.wrapping_add(0x128));
                            h.call(VIRTUAL | 0x78, object, &[Arg::ResRef(model), Arg::Int(0xff), Arg::Int(0)]);
                            if h.read(base_item.wrapping_add(0x48)) == 1 {
                                h.call(VIRTUAL | 0xb0, object, &[Arg::Int(0xff), Arg::Int(1), Arg::ResRef(resref(b"default"))]);
                            }
                        }
                    } else if slot == 1 && !own_head {
                        h.call(VIRTUAL | 0xac, object, &[Arg::Int(0xff), Arg::Int(0), Arg::Int(1), Arg::ResRef(resref(b"DEFAULT"))]);
                        h.call(VIRTUAL | 0x7c, object, &[Arg::Int(0xff)]);
                    }
                }
                let joined = h.read(area.wrapping_add(0x188));
                h.call(VIRTUAL | 0x94, object, &[Arg::Int(joined)]);
                match slot {
                    2 => {
                        h.call(VIRTUAL | 0x94, object, &[Arg::Int(0)]);
                        h.call(c::ARMOUR_CLASS, creature, &[]);
                        look[0x14..0x18].copy_from_slice(&1u32.to_le_bytes());
                        for k in 0..6u32 {
                            let v = u16::from(h.read_byte(item.wrapping_add(4 + k)));
                            let at = 2 + 2 * k as usize;
                            look[at..at + 2].copy_from_slice(&v.to_le_bytes());
                        }
                        flags |= 1;
                        h.call(c::EQUIP, creature, &[Arg::Int(slot), Arg::Int(item), Arg::Int(0)]);
                    }
                    1 => {
                        h.call(VIRTUAL | 0x94, object, &[Arg::Int(0)]);
                        look[0x10..0x14].copy_from_slice(&id.to_le_bytes());
                        flags |= 2;
                        h.call(c::EQUIP, creature, &[Arg::Int(slot), Arg::Int(item), Arg::Int(0)]);
                    }
                    0x20 => right = Weapon { item, changed: true, ..right },
                    0x10 => left = Weapon { item, changed: true, ..left },
                    _ => {}
                }
            } else if kind == b'D' {
                if slot == 2 {
                    look[2..0xe].fill(0);
                    h.call(c::ARMOUR_CLASS, creature, &[]);
                    look[0x14..0x18].fill(0);
                    look[0] = 0;
                    flags |= 1;
                } else if slot == 1 {
                    let invalid = h.read(INVALID_GLOBAL);
                    look[0x10..0x14].copy_from_slice(&invalid.to_le_bytes());
                    flags |= 2;
                }
                if slot == 0x20 {
                    right = Weapon { item: 0, changed: true, ..right };
                } else if slot == 0x10 {
                    left = Weapon { item: 0, changed: true, ..left };
                }
                if slot != 0x20 && slot != 0x10 {
                    h.call(c::EQUIP, creature, &[Arg::Int(slot), Arg::Int(0), Arg::Int(0)]);
                }
            }
        }
    }
    let look_arg = || Arg::Floats(look.chunks(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect());
    let no_weapons = u32::from(!right.changed && !left.changed);
    let rebuild_global = h.read(REBUILD_GLOBAL);
    if flags != 0 {
        if rebuild_global == 0 {
            if h.call(c::REBUILD, creature, &[look_arg(), Arg::Int(u32::from(flags)), Arg::Int(no_weapons), Arg::Int(0)]) == 0 {
                return Ok(0);
            }
        } else {
            let app = client_app(h);
            if h.call(c::AREA_NOT_READY, app, &[]) != 0 {
                if h.call(c::REBUILD, creature, &[look_arg(), Arg::Int(0xef), Arg::Int(no_weapons), Arg::Int(0)]) == 0 {
                    return Ok(0);
                }
            } else {
                if h.call(c::REBUILD_QUEUED, creature, &[look_arg(), Arg::Int(u32::from(flags))]) == 0 {
                    return Ok(0);
                }
                let app = client_app(h);
                let soon = h.call(c::APP_FLAG, app, &[Arg::Int(1)]) != 0 || {
                    let app = client_app(h);
                    h.call(c::APP_FLAG, app, &[Arg::Int(2)]) != 0
                };
                h.write(creature.wrapping_add(0x328), if soon { 1 } else { 0x1f4 });
            }
        }
    }
    if h.read(REBUILD_GLOBAL) != 0 {
        let mut store = true;
        if h.read(creature.wrapping_add(0x328)) != 0 {
            let b = h.read(creature.wrapping_add(0x224));
            if word(&look, 0x18) == h.read_word(b.wrapping_add(0x18)) {
                store = false;
            }
        }
        if store {
            let b = h.read(creature.wrapping_add(0x224));
            let old = h.read_word(b.wrapping_add(0x18));
            h.write_word(creature.wrapping_add(0x3a4), old);
            let b = h.read(creature.wrapping_add(0x224));
            h.write_word(b.wrapping_add(0x18), word(&look, 0x18));
        }
    }
    for (slot, w) in [(0x20u32, right), (0x10, left)] {
        if !w.changed {
            continue;
        }
        if w.item == 0 {
            h.call(c::SET_LAST_INSTANT, creature, &[Arg::Int(slot), Arg::Int(w.instant)]);
            h.call(c::EQUIP, creature, &[Arg::Int(slot), Arg::Int(0), Arg::Int(0)]);
            continue;
        }
        let object = w.item.wrapping_add(0x10);
        let mut shared = false;
        for part in [0xfbu32, 0xf7] {
            let a = h.call(VIRTUAL | 0x98, creature, &[Arg::Int(part), Arg::Int(1)]);
            let b = h.call(VIRTUAL | 0x98, object, &[Arg::Int(0xff), Arg::Int(1)]);
            if a == b {
                shared = true;
            }
        }
        if !shared {
            h.call(VIRTUAL | 0x94, object, &[Arg::Int(0)]);
        }
        h.call(c::SET_LAST_INSTANT, creature, &[Arg::Int(slot), Arg::Int(w.instant)]);
        if !has_model {
            h.call(c::ITEM_HELD, w.item, &[Arg::Int(creature)]);
            let item_id = h.read(w.item.wrapping_add(0x14));
            h.call(c::SET_EQUIPPED_ID, creature, &[Arg::Int(slot), Arg::Int(item_id)]);
            h.call(c::UPDATE_WEAPON_CLASS, creature, &[]);
            h.call(c::SWITCH_WEAPON, 0, &[Arg::Int(0), Arg::text(b"Loading"), Arg::Int(creature)]);
        } else {
            h.call(c::EQUIP, creature, &[Arg::Int(slot), Arg::Int(w.item), Arg::Int(0)]);
        }
        if slot == 0x10 {
            h.call(c::SET_LAST_INSTANT, creature, &[Arg::Int(0x10), Arg::Int(0)]);
        }
    }
    if right.changed || left.changed {
        h.call(VIRTUAL | 0xe0, creature, &[]);
        h.call(VIRTUAL | 0xe4, creature, &[]);
    }
    h.call(c::UPDATE_SHADOW_BLOB, creature, &[]);
    if new_body {
        let joined = h.read(area.wrapping_add(0x188));
        h.call(VIRTUAL | 0x94, creature, &[Arg::Int(joined)]);
    }
    let app = client_app(h);
    if h.call(c::PLAYER_CREATURE, app, &[]) == creature {
        if h.read(REBUILD_GLOBAL) != 0 {
            if h.read(creature.wrapping_add(0x328)) != 0 {
                h.write(creature.wrapping_add(0x32c), 1);
            }
        } else if new_body {
            if h.read(module.wrapping_add(0x40)) == 0 {
                return Ok(0);
            }
            let own = h.read(creature.wrapping_add(4));
            h.call(c::CAMERA_FOLLOW, module, &[Arg::Int(own), Arg::Int(0)]);
        }
    } else {
        let own = h.read(creature.wrapping_add(4));
        let app = client_app(h);
        if h.call(c::PLAYER_CREATURE_ID, app, &[]) == own {
            let app = client_app(h);
            let player_id = h.call(c::PLAYER_CREATURE_ID, app, &[]);
            let player = h.call(c::PLAYER_BY_OBJECT, app, &[Arg::Int(player_id)]);
            if player != 0 {
                let own = h.read(creature.wrapping_add(4));
                h.write(player.wrapping_add(0x28), own);
            }
            let own = h.read(creature.wrapping_add(4));
            let app = client_app(h);
            h.call(c::SET_PLAYER_CREATURE, app, &[Arg::Int(own)]);
            let app = client_app(h);
            module = h.call(c::GET_MODULE, app, &[]);
            if module == 0 || h.read(module.wrapping_add(0x40)) == 0 {
                return Ok(0);
            }
            // The id the handler last read: the creature's, or the last equipment entry's item.
            let app = client_app(h);
            h.call(c::PLAYER_BY_OBJECT, app, &[Arg::Int(id)]);
            let app = client_app(h);
            h.call(c::ATTACH_PLAYER, app, &[]);
            if h.read(REBUILD_GLOBAL) != 0 {
                if h.read(creature.wrapping_add(0x328)) != 0 {
                    h.write(creature.wrapping_add(0x32c), 1);
                }
            } else {
                let own = h.read(creature.wrapping_add(4));
                h.call(c::CAMERA_FOLLOW, module, &[Arg::Int(own), Arg::Int(0)]);
            }
        }
    }
    if !has_model {
        let animation = h.read_word(creature.wrapping_add(0x3ec));
        if h.call(c::ANIMATION_LOOPING, creature, &[Arg::Int(u32::from(animation))]) != 0 {
            h.call(c::SET_LOOPING_ANIMATION, creature, &[Arg::Int(u32::from(animation))]);
        }
        h.call(VIRTUAL | 0x9c, creature, &[Arg::Int(u32::from(animation)), Arg::Int(0), Arg::Int(0)]);
    }
    Ok(1)
}

/// The creature's appearance block field at `at`, read through the pointer again.
fn live_byte(h: &mut impl WorldHost, creature: u32, at: u32) -> u8 {
    let b = h.read(creature.wrapping_add(0x224));
    h.read_byte(b.wrapping_add(at))
}

fn live_word(h: &mut impl WorldHost, creature: u32, at: u32) -> u16 {
    let b = h.read(creature.wrapping_add(0x224));
    h.read_word(b.wrapping_add(at))
}

fn live_dword(h: &mut impl WorldHost, creature: u32, at: u32) -> u32 {
    let b = h.read(creature.wrapping_add(0x224));
    h.read(b.wrapping_add(at))
}

/// CreateItem as the handler calls it.
fn equip_create(h: &mut impl WorldHost, _msg: u32, base: u32, variation: u8, gender: u8) -> u32 {
    create_item(h, base, variation, gender)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::world_host::{APP_MANAGER, Recording};

    const CREATURE: u32 = 0x5000;
    const BLOCK: u32 = 0x6000;

    fn world() -> Recording {
        let mut h = Recording::new();
        h.poke(APP_MANAGER, 0x100);
        h.poke(0x104, 0x1000);
        h.poke(RULES, 0x200);
        h.poke(0x234, 0x300);
        h.answer(c::GET_CREATURE, &[CREATURE]);
        h.answer(c::GET_MODULE, &[0x2000]);
        h.poke(0x2048, 0x3000);
        h.poke(0x3188, 0x77);
        h.poke(CREATURE + 0x224, BLOCK);
        h.poke(CREATURE + 4, 0x8000_0001);
        h.poke(REBUILD_GLOBAL, 0);
        h.answer(c::REBUILD, &[1]);
        h
    }

    #[test]
    fn a_new_appearance_rebuilds_the_body() {
        let mut body = 0x8000_0001u32.to_le_bytes().to_vec();
        body.extend(1u16.to_le_bytes());
        body.extend(0x1c6u16.to_le_bytes());
        let mut h = world();
        assert_eq!(apply_appearance(&body, &mut h).unwrap(), (1, 8));
        let called = h.called();
        assert!(called.contains(&c::INT_ENTRY) && called.contains(&c::STRING_ENTRY));
        let rebuild = h.calls.iter().find(|c| c.0 == c::REBUILD).unwrap();
        assert_eq!(rebuild.2[1], Arg::Int(0xef));
        // The looks' appearance WORD is the new one.
        let Arg::Floats(look) = &rebuild.2[0] else { panic!() };
        assert_eq!(look[6] & 0xffff, 0x1c6);
        // No model: the looping animation is started again.
        assert_eq!(called.last(), Some(&(VIRTUAL | 0x9c)));
    }

    #[test]
    fn an_item_equipped_in_the_armour_slot() {
        let mut body = 0x8000_0001u32.to_le_bytes().to_vec();
        body.extend(0x200u16.to_le_bytes());
        body.push(1);
        body.push(b'A');
        body.extend(0x8000_0040u32.to_le_bytes());
        body.extend(2u32.to_le_bytes());
        body.extend(7u32.to_le_bytes());
        body.push(3);
        let mut h = world();
        h.answer(c::GET_ITEM, &[0x7000]);
        h.poke(0x700c, 7);
        h.answer(c::BASE_ITEM, &[0x8000]);
        for (i, b) in [1u8, 2, 3, 4, 5, 6].into_iter().enumerate() {
            h.memory.insert(0x7004 + i as u32, b);
        }
        assert_eq!(apply_appearance(&body, &mut h).unwrap(), (1, body.len() as u32));
        let equip = h.calls.iter().find(|c| c.0 == c::EQUIP).unwrap();
        assert_eq!(equip.2, [Arg::Int(2), Arg::Int(0x7000), Arg::Int(0)]);
        let rebuild = h.calls.iter().find(|c| c.0 == c::REBUILD).unwrap();
        assert_eq!(rebuild.2[1], Arg::Int(1));
        let Arg::Floats(look) = &rebuild.2[0] else { panic!() };
        assert_eq!(look[0] >> 16, 1);
        assert_eq!(look[5], 1);
    }

    #[test]
    fn create_item_falls_back_to_the_base_items_defaults() {
        let mut h = world();
        h.answer(c::NEW, &[0x9000]);
        h.answer(c::ITEM_CONSTRUCT, &[0x9000]);
        h.answer(c::BASE_ITEM, &[0x8000]);
        h.resrefs.insert(c::ICON_RESREF, *b"I_ARMOR_01\0\0\0\0\0\0");
        h.resrefs.insert(c::MODEL_RESREF, *b"A_Body\0\0\0\0\0\0\0\0\0\0");
        for (i, b) in b"iw_default".iter().enumerate() {
            h.memory.insert(0x804c + i as u32, *b);
        }
        assert_eq!(create_item(&mut h, 7, 1, 0x4d), 0x9000);
        // Nothing exists: the icon falls back to and the model to, each missing call asked again.
        assert_eq!(h.read_byte(0x9138), b'i');
        assert_eq!(h.read_byte(0x911c), 1);
        assert_eq!(h.read_byte(0x911d), 0x4d);
        assert_eq!(h.called().iter().filter(|&&f| f == c::ICON_RESREF).count(), 2);
    }
}
