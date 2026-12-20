//! The creature's look by the 'P' record (plan 3's render client, wave 2: rc-client-appearance): the render client
//! dresses each creature from the record the server sends, `HandleServerToPlayerCreatureUpdate_Appearance` (
//! called by for the record's BYTE 5), as the game's client does, instead of reading the server's creature
//! (wave 1's `ServerPeek::creature_to_dress`).
//!
//! The state the handler keeps on the client creature, at the game's offsets ([`CreatureLook`]):
//!
//! A creature's 'A' makes no model in the engine (its model comes with the 'P' that follows in the same visit): the render
//! client builds none at the 'A' either. A creature that has no body once the frame is applied (no 'P' after its 'A'
//! or a 'P' whose rebuild failed) is dressed by the server's creature as wave 1 did, counted (ui: client: creature
//! 0x.. "tag" dressed by peek, no 'P'), so a record that fails never leaves a creature without a model.
//!
//! Every record applied logs `ui: client: P...`; every rebuild `ui: client: P 0x.. "tag" rebuilt body...` (or the
//! first build's `ui: client: A creature... -> instance N at...`); the tallies `ui: client: P records...`.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use glam::Vec3;
use tsl_formats::twoda::TwoDA;
use tsl_net::client::consume::BaseItemShape;
use tsl_net::client::world::Applied;
use tsl_net::ids::ClientId;
use tsl_net::loc::LocWire;
use tsl_net::update::{Appearance as Record, EquipRecord, ItemDetails};

use crate::appearance::{Appearance, OBJECT_INVALID, SIZE};
use crate::area::{ObjectKind, Placed, Wielded};
use crate::dress::{Dress, Wearer};
use crate::render_client::{ClientIo, ID_MASK, RenderClient};
use crate::resources::Resources;
use crate::scene::Scene;
use crate::server_peek::CreatureStats;

/// The look the handler copies from the creature's appearance block and hands the rebuild: its first 60 bytes (15
/// DWORDs; copies 15 DWORDs to ).
pub const LOOK: usize = 0x3c;
/// delay when the game runs; 1 while it is paused (the next AIUpdate).
pub const QUEUED_MS: u32 = 0x1f4;
/// The rebuild flags of a new body.
pub const BODY_FLAGS: u8 = 0xef;
/// The equipment slots the record follows.
pub const SLOT_HEAD: u32 = 1;
pub const SLOT_BODY: u32 = 2;
pub const SLOT_RIGHT: u32 = 0x10;
pub const SLOT_LEFT: u32 = 0x20;
/// The hands: (slot, the body's hook node). SwitchWeaponEvent wields the right weapon slot (0x10) as hand 1
/// GetModel(0xf7), and the left (0x20) as hand 0, GetModel(0xfb); the models hang on "rhand" and "lhand".
pub const HANDS: [(u32, &str); 2] = [(SLOT_RIGHT, "rhand"), (SLOT_LEFT, "lhand")];

/// The creature's appearance block's first [`LOOK`] bytes.
pub fn look_of(a: &Appearance) -> [u8; LOOK] {
    let mut b = [0u8; SIZE];
    a.write_to(&mut b);
    b[..LOOK].try_into().expect("60 bytes")
}

/// The record reads (the handler's 60-byte local; the builders read nothing past it).
pub fn record_of(look: &[u8; LOOK]) -> Appearance {
    let mut b = [0u8; SIZE];
    b[..LOOK].copy_from_slice(look);
    Appearance::from_bytes(&b)
}

fn word(look: &[u8; LOOK], at: usize) -> u16 {
    u16::from_le_bytes([look[at], look[at + 1]])
}

fn dword(look: &[u8; LOOK], at: usize) -> u32 {
    u32::from_le_bytes(look[at..at + 4].try_into().expect("4 bytes"))
}

/// An item the client made or found (`GetItemByGameObjectID`) for an equipment
/// entry: its CSWCItem fields the look and the scene read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientItem {
    /// The id as sent.
    pub id: u32,
    /// The base item.
    pub base: u32,
    pub variation: u8,
    pub gender: u8,
    /// The model resref CreateItem left (GetModelResRef's, else the base item's DefaultModel), None when
    /// neither exists.
    pub model: Option<String>,
    /// The item's Gob (dispatch table (0xff, 1)): the handler loaded its model for a head or hand slot.
    pub model_loaded: bool,
    /// HandleServerToPlayerActiveItemProperties's fields, as the record carried them.
    pub details: ItemDetails,
}

/// What the scene shows of a creature: the dress, the hands' models (slot 0x10, 0x20) and who dressed it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub dress: Dress,
    pub row: u16,
    pub hands: [Option<String>; 2],
    /// Dressed by a 'P' record (false: by the server's creature, the fallback).
    pub by_record: bool,
}

/// The 'P' handler's state on a client creature.
#[derive(Clone, Debug)]
pub struct CreatureLook {
    /// : the CSWCCreatureAppearance (the constructor's at the 'A').
    pub block: Appearance,
    /// SetEquippedItemID / GetEquippedItemID by slot: the item's id as sent (OBJECT_INVALID for none).
    pub equipped: BTreeMap<u32, u32>,
    pub last_instant: BTreeMap<u32, u32>,
    pub queued: Option<[u8; LOOK]>,
    pub timer: u32,
    /// : the appearance row the block had before the handler stored the record's.
    pub old_row: u16,
    /// : the player's creature's camera follows it again once the queued rebuild ran (ReAttachCamera).
    pub reattach_camera: bool,
    /// SetSoundSet's WORD (the record's 0x2000), SetNewLoopingCreatureSound's resref, the stats' names
    pub sound_set: Option<u16>,
    pub looping_sound: Option<String>,
    pub names: Option<(LocWire, LocWire)>,
    /// The records applied.
    pub records: u32,
    /// What the scene shows, once a body was built.
    pub shown: Option<Shown>,
}

impl Default for CreatureLook {
    fn default() -> Self {
        CreatureLook::new()
    }
}

impl CreatureLook {
    /// A creature the 'A' made: CSWCCreature's constructor with CSWCCreatureAppearance(creature), every
    /// slot empty.
    pub fn new() -> CreatureLook {
        CreatureLook {
            block: Appearance::new(1),
            equipped: BTreeMap::new(),
            last_instant: BTreeMap::new(),
            queued: None,
            timer: 0,
            old_row: 0,
            reattach_camera: false,
            sound_set: None,
            looping_sound: None,
            names: None,
            records: 0,
            shown: None,
        }
    }

    /// GetEquippedItemID(slot).
    pub fn equipped(&self, slot: u32) -> u32 {
        self.equipped.get(&slot).copied().unwrap_or(OBJECT_INVALID)
    }

    /// GetLastInstant(slot).
    pub fn last_instant(&self, slot: u32) -> u32 {
        self.last_instant.get(&slot).copied().unwrap_or(0)
    }
}

/// What the handler asks outside the creature and the message: the client's facts at the record.
pub struct Facts<'a> {
    /// The creature's dispatch table (0xff, 0): it has a model (a body built).
    pub has_model: bool,
    /// CClientExoApp::GetAreaNotReadyToDisplay: the load is not over.
    pub area_not_ready: bool,
    pub paused: bool,
    /// CClientExoApp::GetPlayerCreature is this creature.
    pub is_player: bool,
    /// GetServerCreature's tag, None without a server creature.
    pub server_tag: Option<&'a [u8]>,
    /// CSWBaseItemArray::GetBaseItem(id): its ModelType 1 (`variations`) and ItemType shape, None without a row.
    pub base_item: &'a dyn Fn(u32) -> Option<BaseItemShape>,
    /// appearance.2da's SoundAppType of a row, and appearancesndset.2da's Looping of that row (C2DA::GetINTEntry and
    /// GetCExoStringEntry on the rules' list and ): the resref when the cell is there.
    pub looping: &'a dyn Fn(u16) -> Option<String>,
    /// CreateItem's model resref of (base item, ModelVariation, gender letter).
    pub item_model: &'a dyn Fn(u32, u8, u8) -> Option<String>,
}

/// What the handler did with the rebuild.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rebuild {
    /// The flags were 0: nothing to rebuild.
    None,
    /// at once (the area not ready to display).
    Now,
    Queued(u32),
}

/// One record through the handler's first half: the look and the flags, the items made
/// the equips of the head and body slots, the hands' entries kept for after it.
#[derive(Clone, Debug, PartialEq)]
pub struct Decision {
    /// The handler's answer: 0 when it returned early (an item's colours it never read, a failed rebuild).
    pub answer: u32,
    /// The look after the record's fields and the equipment.
    pub look: [u8; LOOK],
    /// The rebuild flags.
    pub flags: u8,
    pub rebuild: Rebuild,
    /// The looping sound changed (mask 1 with a new appearance): stopped the old one when there was one
    /// and SetNewLoopingCreatureSound set this one (None: the table had none).
    pub looping_sound: Option<Option<String>>,
    pub sound_set: Option<u16>,
    pub names: Option<(LocWire, LocWire)>,
    /// CreateItem's calls: (id as sent, base item, variation, gender letter).
    pub created: Vec<(u32, u32, u8, u8)>,
    /// Entries the handler skips (`continue`): an item it could not make, or whose base item the rules lack.
    pub skipped: Vec<u32>,
    /// EquipToInventorySlot(slot, item, 0) calls, in order: (slot, the item's id as sent or OBJECT_INVALID).
    pub equips: Vec<(u32, u32)>,
    /// The hands set without EquipToInventorySlot (a creature with no model yet:, SetEquippedItemID
    /// UpdateWeaponClass, SwitchWeaponEvent "Loading"): (slot, id).
    pub held: Vec<(u32, u32)>,
    /// SetLastInstant calls, in order.
    pub instants: Vec<(u32, u32)>,
    /// The weapon switches that play the draw ( PlayDrawAnimation(0x2806) test on the client's side:
    /// a hand's slot, the last-instant flag 0, another item than the one the hand showed), by slot.
    pub draws: Vec<u32>,
    pub hands_changed: bool,
    pub stored_row: Option<(u16, u16)>,
    /// set (the player's creature with a queued rebuild).
    pub reattach_camera: bool,
}

/// The hand state the handler keeps through the entries (its locals for 0x20 and 0x10).
#[derive(Clone, Copy, Default)]
struct Hand {
    /// The item (its id as sent), None for a 'D'.
    item: Option<u32>,
    changed: bool,
    instant: u32,
}

/// first half, up to the rebuild (its caller runs the rebuild, then [`finish`]): the record's fields into
/// the look in the handler's order, the rebuild flags against the creature's block, the equipment entries (the items
/// made, the armour's and the head's slots equipped, the hands kept).
pub fn begin(look: &mut CreatureLook, items: &mut HashMap<u32, ClientItem>, r: &Record, f: &Facts) -> (Decision, [Hand2; 2]) {
    let mask = r.flags;
    let mut d = Decision {
        answer: 1,
        look: look_of(&look.block),
        flags: 0,
        rebuild: Rebuild::None,
        looping_sound: None,
        sound_set: None,
        names: None,
        created: Vec::new(),
        skipped: Vec::new(),
        equips: Vec::new(),
        held: Vec::new(),
        instants: Vec::new(),
        draws: Vec::new(),
        hands_changed: false,
        stored_row: None,
        reattach_camera: false,
    };
    // 0x400: the names.
    if mask & 0x400 != 0
        && let Some(n) = &r.names
    {
        d.names = Some(n.clone());
    }
    let l = &mut d.look;
    // 1: the appearance WORD; a new one changes the looping creature sound ( when is set, then
    // appearance.2da's soundapptype row's Looping in appearancesndset.2da: SetNewLoopingCreatureSound when found).
    if mask & 1 != 0 {
        if r.w1184 != word(l, 0x18) {
            d.looping_sound = Some((f.looping)(r.w1184));
        }
        l[0x18..0x1a].copy_from_slice(&r.w1184.to_le_bytes());
    }
    for (bit, at, v) in [(2u32, 0x1c, r.b1186), (4, 0x1b, r.b1187), (0x80, 0x1a, r.b118c)] {
        if mask & bit != 0 {
            l[at] = v;
        }
    }
    // 0x4000: ReadBOOL keeps the first byte.
    if mask & 0x4000 != 0 {
        l[0x30..0x34].copy_from_slice(&(r.bool_1190 & 0xff).to_le_bytes());
    }
    for (bit, at, v) in [(0x8000u32, 0x34, r.b1194), (0x800, 0x21, r.b118d), (0x1000, 0x22, r.b118e), (8, 0x1d, r.b1188), (0x10, 0x1e, r.b1189), (0x20, 0x1f, r.b118a), (0x40, 0x20, r.b118b)] {
        if mask & bit != 0 {
            l[at] = v;
        }
    }
    // 0x2000: SetSoundSet.
    if mask & 0x2000 != 0 {
        d.sound_set = Some(r.w10ec);
    }
    // The flags, each test against the creature's block as it stands.
    let block = look_of(&look.block);
    if word(l, 0x18) != word(&block, 0x18) || l[0x1c] != block[0x1c] || l[0x1b] != block[0x1b] {
        d.flags = BODY_FLAGS;
    }
    if l[0x1a] != block[0x1a] || l[0x34] != block[0x34] || dword(l, 0x30) != dword(&block, 0x30) {
        d.flags |= 2;
    }
    if l[0x21] != block[0x21] {
        d.flags |= 4;
    }
    if l[0x22] != block[0x22] {
        d.flags |= 8;
    }
    // The equipment (0x200).
    let mut hands = [Hand2::default(); 2];
    let (mut right, mut left) = (Hand::default(), Hand::default());
    let entries: &[EquipRecord] = r.equipment.as_ref().map_or(&[], |(_, list)| list.as_slice());
    // variation and colour BYTEs live in the handler's frame from one entry to the next.
    let mut colours: Option<(u8, u8)> = None;
    let mut variation: Option<u8> = None;
    for e in entries {
        let (slot, instant) = match e {
            EquipRecord::Equip { slot, last_instant, .. } | EquipRecord::Unequip { slot, last_instant } => (*slot, *last_instant & 0xff),
        };
        if slot == SLOT_RIGHT {
            left.instant = instant;
        } else if slot == SLOT_LEFT {
            right.instant = instant;
        }
        match e {
            EquipRecord::Equip { item, .. } => {
                // The id as sent: the writer's server form with bit 31.
                let id = client_form(item.id);
                if let Some((v, c)) = item.look.look {
                    variation = Some(v);
                    if c.is_some() {
                        colours = c;
                    }
                }
                let key = id & ID_MASK;
                let found = items.contains_key(&key);
                if !found {
                    // CreateItem(base, variation, the look's gender: 'M' for 0, else 'F'); a missing base item makes none.
                    let gender = if l[0x1b] == 0 { b'M' } else { b'F' };
                    let Some(v) = variation else {
                        d.answer = 0;
                        return (d, hands);
                    };
                    if (f.base_item)(item.look.base_item).is_none() {
                        d.skipped.push(id);
                        continue;
                    }
                    let model = (f.item_model)(item.look.base_item, v, gender);
                    items.insert(key, ClientItem { id, base: item.look.base_item, variation: v, gender, model, model_loaded: false, details: ItemDetails::default() });
                    d.created.push((id, item.look.base_item, v, gender));
                } else if items.get(&key).is_some_and(|i| (f.base_item)(i.base).is_none()) {
                    d.skipped.push(id);
                    continue;
                }
                let it = items.get_mut(&key).expect("made or found");
                // : the item's properties.
                it.details = item.details.clone();
                let Some(shape) = (f.base_item)(it.base) else {
                    d.answer = 0;
                    return (d, hands);
                };
                if shape.variations {
                    let Some((a, b)) = colours else {
                        d.answer = 0;
                        return (d, hands);
                    };
                    l[0] = a;
                    l[1] = b;
                }
                let own_head = match f.server_tag {
                    Some(tag) => {
                        let is = |t: &[u8]| tag.eq_ignore_ascii_case(t);
                        !(is(b"kreia") || is(b"visasmarr") || (is(b"handmaiden") && word(l, 0x18) == 0x1c6))
                    }
                    None => true,
                };
                if matches!(slot, SLOT_HEAD | SLOT_RIGHT | SLOT_LEFT) {
                    if !it.model_loaded {
                        if slot != SLOT_HEAD || own_head {
                            // dispatch table : the model loaded (its Gob, when the model exists).
                            it.model_loaded = it.model.is_some();
                        }
                    } else if slot == SLOT_HEAD && !own_head {
                        it.model_loaded = false;
                    }
                }
                match slot {
                    SLOT_BODY => {
                        // The armour: worn, its six part BYTEs (CSWCItem +4..+9: CSWItem's constructor
                        // zeroes them and nothing writes them) as WORDs.
                        l[0x14..0x18].copy_from_slice(&1u32.to_le_bytes());
                        l[2..0xe].fill(0);
                        d.flags |= 1;
                        d.equips.push((SLOT_BODY, id));
                        look.equipped.insert(SLOT_BODY, id);
                    }
                    SLOT_HEAD => {
                        l[0x10..0x14].copy_from_slice(&id.to_le_bytes());
                        d.flags |= 2;
                        d.equips.push((SLOT_HEAD, id));
                        look.equipped.insert(SLOT_HEAD, id);
                    }
                    SLOT_LEFT => {
                        right.item = Some(id);
                        right.changed = true;
                    }
                    SLOT_RIGHT => {
                        left.item = Some(id);
                        left.changed = true;
                    }
                    _ => {}
                }
            }
            EquipRecord::Unequip { .. } => {
                if slot == SLOT_BODY {
                    l[2..0xe].fill(0);
                    l[0x14..0x18].fill(0);
                    l[0] = 0;
                    d.flags |= 1;
                } else if slot == SLOT_HEAD {
                    l[0x10..0x14].copy_from_slice(&OBJECT_INVALID.to_le_bytes());
                    d.flags |= 2;
                }
                if slot == SLOT_LEFT {
                    right = Hand { item: None, changed: true, ..right };
                } else if slot == SLOT_RIGHT {
                    left = Hand { item: None, changed: true, ..left };
                } else {
                    d.equips.push((slot, OBJECT_INVALID));
                    look.equipped.insert(slot, OBJECT_INVALID);
                }
            }
        }
    }
    // The handler's own names for its locals: `right` holds slot 0x20, `left` slot 0x10 (it treats them in that
    // order after the rebuild).
    hands[0] = Hand2 { slot: SLOT_LEFT, item: right.item, changed: right.changed, instant: right.instant };
    hands[1] = Hand2 { slot: SLOT_RIGHT, item: left.item, changed: left.changed, instant: left.instant };
    // The rebuild: at once while the area is not ready, else queued.
    if d.flags != 0 {
        if f.area_not_ready {
            d.rebuild = Rebuild::Now;
        } else {
            let delay = if f.paused { 1 } else { QUEUED_MS };
            look.queued = Some(d.look);
            look.timer = delay;
            d.rebuild = Rebuild::Queued(delay);
        }
    }
    (d, hands)
}

/// A hand as the handler's second half takes it (slot 0x20 first, then 0x10).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hand2 {
    pub slot: u32,
    pub item: Option<u32>,
    pub changed: bool,
    pub instant: u32,
}

/// second half, after the rebuild ran: the
/// appearance row stored, the hands equipped (EquipToInventorySlot, or held quietly by a creature without a model)
/// the player's camera asked to follow again. The record's fields that are not the look (the sound set, the looping
/// sound, the names) are the creature's from here on.
pub fn finish(look: &mut CreatureLook, items: &HashMap<u32, ClientItem>, d: &mut Decision, hands: [Hand2; 2], f: &Facts, rebuilt: bool) {
    if d.answer == 0 {
        return;
    }
    if d.rebuild == Rebuild::Now && !rebuilt {
        d.answer = 0;
        return;
    }
    if let Some(s) = d.sound_set {
        look.sound_set = Some(s);
    }
    if let Some(sound) = &d.looping_sound {
        look.looping_sound = sound.clone();
    }
    if d.names.is_some() {
        look.names = d.names.clone();
    }
    // The row stored: not when a rebuild is queued and the block already has the record's row.
    let row = word(&d.look, 0x18);
    if !(look.timer != 0 && row == look.block.appearance) {
        look.old_row = look.block.appearance;
        d.stored_row = Some((look.block.appearance, row));
        look.block.appearance = row;
    }
    for h in hands {
        if !h.changed {
            continue;
        }
        d.hands_changed = true;
        let shown_before = shown_item(look, items, h.slot);
        d.instants.push((h.slot, h.instant));
        look.last_instant.insert(h.slot, h.instant);
        match h.item {
            None => {
                d.equips.push((h.slot, OBJECT_INVALID));
                look.equipped.insert(h.slot, OBJECT_INVALID);
                // (EquipToInventorySlot's weapon switch) with no item: a draw when the hand showed one.
                if h.instant == 0 && shown_before.is_some() {
                    d.draws.push(h.slot);
                }
            }
            Some(id) => {
                if !f.has_model {
                    d.held.push((h.slot, id));
                    look.equipped.insert(h.slot, id);
                } else {
                    d.equips.push((h.slot, id));
                    look.equipped.insert(h.slot, id);
                    if h.instant == 0 && shown_before != Some(id & ID_MASK) {
                        d.draws.push(h.slot);
                    }
                }
                if h.slot == SLOT_RIGHT {
                    d.instants.push((SLOT_RIGHT, 0));
                    look.last_instant.insert(SLOT_RIGHT, 0);
                }
            }
        }
    }
    if f.is_player && look.timer != 0 {
        look.reattach_camera = true;
        d.reattach_camera = true;
    }
}

/// The item the hand's part shows: the
/// slot's item when its model is loaded.
fn shown_item(look: &CreatureLook, items: &HashMap<u32, ClientItem>, slot: u32) -> Option<u32> {
    let id = look.equipped(slot);
    (id != OBJECT_INVALID).then_some(id & ID_MASK).filter(|k| items.get(k).is_some_and(|i| i.model_loaded))
}

/// id: the server's with bit 31 (OBJECT_INVALID kept).
fn client_form(id: u32) -> u32 {
    if id == OBJECT_INVALID { id } else { id | 0x8000_0000 }
}

pub fn ai_update(look: &mut CreatureLook, frame_ms: u32) -> Option<[u8; LOOK]> {
    if look.timer == 0 {
        return None;
    }
    if look.timer == 1 {
        look.timer = 0;
    }
    if frame_ms < look.timer {
        look.timer -= frame_ms;
        return None;
    }
    look.timer = 0;
    look.block.appearance = look.old_row;
    look.queued
}

/// What one record or rebuild did, for the tally line.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub records: u64,
    pub full: u64,
    pub delta: u64,
    pub declined: u64,
    pub rebuilt_now: u64,
    pub queued: u64,
    pub rebuilds: u64,
    pub unchanged: u64,
    pub failed: u64,
    pub items_made: u64,
    pub hands_swapped: u64,
    pub draws: u64,
    pub dressed_by_peek: u64,
    pub effects_left: u64,
    /// The handler's calls with no scene effect in redemption (the looping creature sound, the names, the item
    /// properties), by name.
    pub counted: BTreeMap<&'static str, u64>,
}

impl Tally {
    fn count(&mut self, what: &'static str) {
        *self.counted.entry(what).or_default() += 1;
    }

    /// The tally lines (`ui: client: P records ...`).
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "ui: client: P records {} (full {}, delta {}), declined {}; rebuilt at once {}, queued {}; rebuilds {} ({} the same dress, {} failed); items made {}, hands swapped {}, draws {}; dressed by peek, no 'P' {}; effects left on a rebuilt body {}",
            self.records, self.full, self.delta, self.declined, self.rebuilt_now, self.queued, self.rebuilds, self.unchanged, self.failed, self.items_made, self.hands_swapped, self.draws, self.dressed_by_peek, self.effects_left
        )];
        if !self.counted.is_empty() {
            let counted: Vec<String> = self.counted.iter().map(|(k, n)| format!("{k} x{n}")).collect();
            out.push(format!("ui: client: P calls with no scene effect yet: {}", counted.join(", ")));
        }
        out
    }
}

/// The client's state a record met (RenderClient `decisions`, for the differential check against tsl-net's lift of
/// render/tests/client_appearance.rs): the creature's look and the items, and the handler's facts.
#[derive(Clone, Debug)]
pub struct Before {
    pub look: CreatureLook,
    pub items: HashMap<u32, ClientItem>,
    pub has_model: bool,
    pub area_not_ready: bool,
    pub paused: bool,
    pub is_player: bool,
    pub server_tag: Option<Vec<u8>>,
}

/// One record the client applied, with the state it met and what it decided.
#[derive(Clone, Debug)]
pub struct RecordApplied {
    /// The creature's id as sent.
    pub id: u32,
    pub record: Record,
    pub before: Before,
    pub decision: Decision,
}

/// A body the client built again, for the viewer (`PlaySim`): the driven creature's instance and the camera move to
/// the new body (ReAttachCamera's SetCameraFollow when `reattach_camera`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rebuilt {
    pub id: u32,
    pub old: Option<usize>,
    pub new: usize,
    pub reattach_camera: bool,
}

/// What the scene's creature instances carry beside the Placed (Scene::add_sim_creature's, from the look).
#[derive(Clone, Debug, Default)]
pub struct Extra {
    pub id: u32,
    pub row: u16,
    pub stats: CreatureStats,
    pub audio: crate::sound_calls::CreatureAudio,
}

/// The 2DAs the mapping reads, cloned out of the client's tables (appearance.2da, appearancesndset.2da, baseitems.2da).
#[derive(Clone, Default)]
pub struct Tables {
    pub appearance: Option<Rc<TwoDA>>,
    pub sounds: Option<Rc<TwoDA>>,
    pub baseitems: Option<Rc<TwoDA>>,
}

impl Tables {
    fn int(t: Option<&TwoDA>, row: usize, column: &str) -> Option<i64> {
        let s = t?.get(row, column)?.trim().to_string();
        s.parse::<i64>().ok()
    }

    /// GetBaseItem's shape.
    pub fn base_item(&self, base: u32) -> Option<BaseItemShape> {
        let t = self.baseitems.as_deref()?;
        if base as usize >= t.rows() {
            return None;
        }
        let m = Self::int(Some(t), base as usize, "modeltype").unwrap_or(0);
        let i = Self::int(Some(t), base as usize, "itemtype").unwrap_or(0);
        Some(BaseItemShape::from_columns(m, i))
    }

    /// The looping sound of an appearance row: soundapptype (0, the local's start, when the cell is missing) and that
    /// row's Looping in appearancesndset.2da, when it is there.
    pub fn looping(&self, row: u16) -> Option<String> {
        let sound_row = Self::int(self.appearance.as_deref(), usize::from(row), "soundapptype").unwrap_or(0);
        let cell = self.sounds.as_deref()?.get(usize::try_from(sound_row).ok()?, "looping")?.trim().to_string();
        (!cell.is_empty() && cell != "****").then_some(cell)
    }

    /// appearance.2da WEAPONSCALE (1 where it is blank) and MODELTYPE of a row.
    fn weapon_scale(&self, row: u16) -> f32 {
        self.appearance.as_deref().and_then(|t| t.get(usize::from(row), "weaponscale")).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(1.0)
    }

    fn model_type(&self, row: u16) -> String {
        self.appearance.as_deref().and_then(|t| t.get(usize::from(row), "modeltype")).map(|m| m.trim().to_ascii_uppercase()).unwrap_or_default()
    }
}

impl RenderClient {
    /// The 'P' record on the client's creature: refused (answer 0, applied) when the client
    /// has no such creature or no module; else [`begin`], the rebuild at once when the area is not ready, [`finish`]
    /// and the scene brought in line (the hands, a rebuilt body).
    pub(crate) fn appearance_record(&mut self, id: ClientId, r: &Record, io: &mut ClientIo) -> Applied {
        let key = id.raw() & ID_MASK;
        let tag = self.tag_of_creature(key, io);
        let creature = self.objects.get(&key).filter(|o| o.kind == crate::render_client::Kind::Creature).map(|o| o.instance);
        let Some(instance) = creature else {
            self.appearance.declined += 1;
            self.log.push(format!("ui: client: P {key:#x} \"{tag}\": the client has no such creature (the handler answers 0)"));
            return Ok(());
        };
        if !self.module {
            self.appearance.declined += 1;
            self.log.push(format!("ui: client: P {key:#x} \"{tag}\": the client has no module (the handler answers 0)"));
            return Ok(());
        }
        self.appearance.records += 1;
        if r.flags == 0xffff {
            self.appearance.full += 1;
        } else if r.flags & 0x200 != 0 {
            self.appearance.delta += 1;
        }
        let tables = self.appearance_tables();
        let stats = io.peek.creature_stats(key);
        let mut res = io.scene.own_resources().ok();
        let model_of = |base: u32, variation: u8, gender: u8| -> Option<String> {
            // CreateItem: GetModelResRef with the gender letter (0 'M' for dress.rs's item_model), else the
            // DefaultModel.
            let res = res.as_mut()?;
            crate::dress::item_model(res, base, variation, if gender == b'M' { 0 } else { 1 })
        };
        let model_cell = std::cell::RefCell::new(model_of);
        let base_item = |b: u32| tables.base_item(b);
        let looping = |row: u16| tables.looping(row);
        let item_model = |b: u32, v: u8, g: u8| (model_cell.borrow_mut())(b, v, g);
        let facts = Facts {
            has_model: instance.is_some(),
            area_not_ready: self.area_not_ready,
            paused: self.paused,
            is_player: self.player_creature() == Some(key),
            server_tag: stats.as_ref().map(|s| s.tag.as_slice()),
            base_item: &base_item,
            looping: &looping,
            item_model: &item_model,
        };
        let mut look = self.looks.remove(&key).unwrap_or_default();
        // The state the handler meets, for the differential check (`decisions`, off unless a test asks).
        let before = self.decisions.is_some().then(|| Before {
            look: look.clone(),
            items: self.items.clone(),
            has_model: facts.has_model,
            area_not_ready: facts.area_not_ready,
            paused: facts.paused,
            is_player: facts.is_player,
            server_tag: facts.server_tag.map(<[u8]>::to_vec),
        });
        look.records += 1;
        let (mut d, hands) = begin(&mut look, &mut self.items, r, &facts);
        if let Some(res) = res.take() {
            io.scene.vfx.res = Some(res);
        }
        let mut rebuilt = true;
        if d.answer != 0 && d.rebuild == Rebuild::Now {
            self.appearance.rebuilt_now += 1;
            self.looks.insert(key, look);
            rebuilt = self.rebuild_look(key, Some(d.look), "its 'P' at once (the area not ready to display)", io);
            look = self.looks.remove(&key).expect("put back");
        }
        if let Rebuild::Queued(_) = d.rebuild {
            self.appearance.queued += 1;
        }
        let base_item = |b: u32| tables.base_item(b);
        let looping = |row: u16| tables.looping(row);
        let no_model = |_: u32, _: u8, _: u8| None;
        let has_model = self.objects.get(&key).is_some_and(|o| o.instance.is_some());
        let facts = Facts {
            has_model: instance.is_some(),
            area_not_ready: self.area_not_ready,
            paused: self.paused,
            is_player: self.player_creature() == Some(key),
            server_tag: stats.as_ref().map(|s| s.tag.as_slice()),
            base_item: &base_item,
            looping: &looping,
            item_model: &no_model,
        };
        finish(&mut look, &self.items, &mut d, hands, &facts, rebuilt);
        self.appearance.items_made += d.created.len() as u64;
        if d.looping_sound.is_some() {
            self.appearance.count("the looping creature sound");
        }
        if d.names.is_some() {
            self.appearance.count("the names");
        }
        let line = describe(key, &tag, r, &d, &look);
        self.log.push(line);
        self.looks.insert(key, look);
        if let (Some(list), Some(before)) = (self.decisions.as_mut(), before) {
            list.push(RecordApplied { id: id.raw(), record: r.clone(), before, decision: d.clone() });
        }
        if d.answer != 0 && has_model {
            self.sync_look(key, &d, io);
        }
        Ok(())
    }

    /// The tables the mapping reads.
    fn appearance_tables(&self) -> Tables {
        Tables { appearance: self.tables.appearance.clone(), sounds: self.tables.appearancesndset.clone(), baseitems: self.tables.baseitems.clone() }
    }

    fn tag_of_creature(&self, key: u32, io: &ClientIo) -> String {
        self.objects.get(&key).map(|o| o.tag.clone()).filter(|t| !t.is_empty()).or_else(|| io.peek.log_tag(key)).unwrap_or_default()
    }

    /// The creature's AIUpdate's queued rebuild ([`ai_update`]), then ReAttachCamera for the player's creature.
    pub(crate) fn appearance_ai_update(&mut self, key: u32, frame_ms: u32, io: &mut ClientIo) {
        let Some(look) = self.looks.get_mut(&key) else { return };
        let Some(due) = ai_update(look, frame_ms) else { return };
        self.rebuild_look(key, Some(due), "its queued 'P'", io);
    }

    /// The creatures this frame's 'A' records made that have no body once the frame is applied (no 'P' after the 'A',
    /// or one whose rebuild failed), with no rebuild queued: dressed by the server's creature (wave 1's look), counted.
    pub(crate) fn dress_pending(&mut self, io: &mut ClientIo) {
        for key in std::mem::take(&mut self.pending_dress) {
            let Some(o) = self.objects.get(&key) else { continue };
            if o.instance.is_some() || self.looks.get(&key).is_some_and(|l| l.timer != 0) {
                continue;
            }
            let tag = self.tag_of_creature(key, io);
            let why = match self.looks.get(&key) {
                Some(l) if l.records > 0 => "its 'P' built no body",
                _ => "no 'P'",
            };
            self.appearance.dressed_by_peek += 1;
            self.log.push(format!("ui: client: creature {key:#x} \"{tag}\" dressed by peek, {why} (the server's creature, wave 1's look)"));
            self.rebuild_look(key, None, "the server's creature (no 'P')", io);
        }
    }

    /// The body built again from `look`, or from the server's creature
    /// (`None`: the fallback), and the scene's object made or replaced. True when a body was built.
    pub(crate) fn rebuild_look(&mut self, key: u32, look: Option<[u8; LOOK]>, why: &str, io: &mut ClientIo) -> bool {
        let tag = self.tag_of_creature(key, io);
        let tables = self.appearance_tables();
        let stats = io.peek.creature_stats(key).unwrap_or_default();
        let Some(o) = self.objects.get(&key) else { return false };
        let old = o.instance;
        let block = o.block;
        let hidden = !o.hid.is_empty();
        let mut res = match io.scene.own_resources() {
            Ok(res) => res,
            Err(e) => {
                self.log.push(format!("ui: client: P {key:#x} \"{tag}\": no resources to rebuild: {e}"));
                return false;
            }
        };
        self.appearance.rebuilds += 1;
        let mut entry = self.looks.remove(&key).unwrap_or_default();
        let built = match look {
            Some(look) => self.placed_from_look(key, &tag, &look, &stats, &tables, &mut entry, &mut res),
            None => match io.peek.creature_to_dress(key) {
                Some(c) => crate::area::creature_placed_with_dress(&mut res, &c).map(|(p, dress)| {
                    let shown = Shown {
                        dress,
                        row: c.stats.appearance_type,
                        hands: [None, None],
                        by_record: false,
                    };
                    let extra = Extra { id: key, row: c.stats.appearance_type, stats: CreatureStats::of(&c), audio: crate::area::creature_audio(&c) };
                    (p, extra, shown)
                }),
                None => Err("the server has no creature to dress".to_string()),
            },
        };
        let (mut placed, extra, shown) = match built {
            Ok(b) => b,
            Err(e) => {
                io.scene.vfx.res = Some(res);
                self.appearance.failed += 1;
                self.log.push(format!("ui: client: P {key:#x} \"{tag}\": no body ({why}): {e}"));
                self.looks.insert(key, entry);
                return false;
            }
        };
        // Same dress, same hands: the body stands.
        if old.is_some() && entry.shown.as_ref() == Some(&shown) {
            io.scene.vfx.res = Some(res);
            self.appearance.unchanged += 1;
            self.log.push(format!("ui: client: P {key:#x} \"{tag}\" rebuilt by {why}: the same body {} (instance {old:?} stays)", shown.dress.model));
            self.looks.insert(key, entry);
            return true;
        }
        let p = block.position;
        let [ox, oy, _] = block.orientation;
        placed.position = p;
        placed.facing = if ox == 0.0 && oy == 0.0 { 0.0 } else { oy.atan2(ox) - std::f32::consts::FRAC_PI_2 };
        let result = match old {
            Some(old) => io.scene.replace_client_creature(&mut res, old, placed, &extra).map(|new| (new, Some(old))),
            None => io.scene.add_client_creature(&mut res, &placed, &extra).map(|new| (new, None)),
        };
        io.scene.vfx.res = Some(res);
        let (new, old) = match result {
            Ok(r) => r,
            Err(e) => {
                self.appearance.failed += 1;
                self.log.push(format!("ui: client: P {key:#x} \"{tag}\": the body {} did not load ({why}): {e}", shown.dress.model));
                self.looks.insert(key, entry);
                return false;
            }
        };
        let left = old.map_or(0, |old| io.scene.vfx.running().iter().filter(|(_, i, stopping)| *i == Some(old) && !stopping).count());
        self.appearance.effects_left += left as u64;
        let model = shown.dress.model.clone();
        let hands = shown.hands.clone();
        let by_record = shown.by_record;
        entry.shown = Some(shown);
        let reattach = std::mem::take(&mut entry.reattach_camera) && self.player_creature() == Some(key);
        self.looks.insert(key, entry);
        let o = self.objects.get_mut(&key).expect("checked");
        o.instance = Some(new);
        o.block.anim_base = 1;
        if hidden {
            let _ = io.scene.hide_instances(new);
            o.hid = io.scene.object_instances(new);
        }
        let in_party = o.in_party;
        self.rebuilt.push(Rebuilt { id: key, old, new, reattach_camera: reattach });
        let hands_text = |h: &Option<String>| h.clone().unwrap_or_else(|| "-".to_string());
        match old {
            None => self.log.push(format!(
                "ui: client: A creature {key:#x} \"{tag}\" -> instance {new} at {:.2},{:.2},{:.2} (in party {in_party}; dressed by {}: body {model}, hands {}/{}; {why})",
                p[0],
                p[1],
                p[2],
                if by_record { "its 'P'" } else { "the server's creature" },
                hands_text(&hands[0]),
                hands_text(&hands[1])
            )),
            Some(old) => self.log.push(format!(
                "ui: client: P {key:#x} \"{tag}\" rebuilt body {model} (hands {}/{}) -> instance {new}, instance {old} hidden ({why}){}{}",
                hands_text(&hands[0]),
                hands_text(&hands[1]),
                if left > 0 { format!("; {left} visual effects stay on the old body") } else { String::new() },
                if reattach { "; the camera follows the new body (ReAttachCamera)" } else { "" }
            )),
        }
        true
    }

    /// The scene's object of a look: the dress, the
    /// hands' items, the client's animation set (UpdateWeaponClass's stance by the hands' base items), the creature's
    /// sounds and head turns. The block the builders leave becomes the creature's.
    #[allow(clippy::too_many_arguments)]
    fn placed_from_look(
        &self,
        key: u32,
        tag: &str,
        look: &[u8; LOOK],
        stats: &CreatureStats,
        tables: &Tables,
        entry: &mut CreatureLook,
        res: &mut Resources,
    ) -> Result<(Placed, Extra, Shown), String> {
        let record = record_of(look);
        let head_id = record.head_item;
        let head_item = (head_id != OBJECT_INVALID).then(|| (head_id, self.items.get(&(head_id & ID_MASK)).filter(|i| i.model_loaded).and_then(|i| i.model.clone())));
        let wearer = Wearer { tag: stats.tag.clone(), good_evil: stats.good_evil as i16, head_item };
        // The block the builders leave is the creature's from here on (appearance.rs's lift: what each builder copies
        // from the record; a B appearance's phenotype and colours stay the constructor's, as in the engine).
        let (dress, block) = crate::dress::dress_look_block(res, &wearer, record).map_err(|e| e.to_string())?;
        entry.block = block;
        let row = dress.appearance;
        let hands = self.hand_models(entry);
        let scale = tables.weapon_scale(row);
        let mut weapons: Vec<Wielded> =
            HANDS.iter().zip(&hands).filter_map(|((_, hook), m)| m.as_ref().map(|m| Wielded { hook: hook.to_string(), model: m.clone(), scale })).collect();
        weapons.extend(dress.headgear.clone());
        let bases = self.hand_bases(entry);
        let client = crate::client_anim::creature_set(&tables.model_type(row), bases[0], bases[1], stats.unarmed_style, tables.baseitems.as_deref());
        let body = self.items.get(&(entry.equipped(SLOT_BODY) & ID_MASK)).map(|i| i.base);
        let audio = crate::sound_calls::CreatureAudio { sound_set: entry.sound_set.map_or(-1, |s| s as i16), appearance: row, right: bases[0], left: bases[1], body };
        let placed = Placed {
            kind: ObjectKind::Creature,
            object: Some(tsl_world::ObjectId(key)),
            model: dress.model.clone(),
            position: [0.0; 3],
            facing: 0.0,
            head: dress.head.clone(),
            head_texture: dress.head_texture.clone(),
            texture: dress.texture.clone(),
            tweak_colour: None,
            animation: None,
            template: tag.to_string(),
            weapons,
            client: Some(client),
        };
        let shown = Shown { dress, row, hands, by_record: true };
        Ok((placed, Extra { id: key, row, stats: stats.clone(), audio }, shown))
    }

    /// The models the hands show: each hand slot's item whose model the handler loaded.
    fn hand_models(&self, look: &CreatureLook) -> [Option<String>; 2] {
        HANDS.map(|(slot, _)| self.items.get(&(look.equipped(slot) & ID_MASK)).filter(|i| i.model_loaded && look.equipped(slot) != OBJECT_INVALID).and_then(|i| i.model.clone()))
    }

    /// The hands' base items (UpdateWeaponClass's, the creature's sounds').
    fn hand_bases(&self, look: &CreatureLook) -> [Option<u32>; 2] {
        HANDS.map(|(slot, _)| (look.equipped(slot) != OBJECT_INVALID).then(|| self.items.get(&(look.equipped(slot) & ID_MASK)).map(|i| i.base)).flatten())
    }

    /// After a record on a creature with a body: the hands' items swapped where they changed (EquipToInventorySlot's
    /// on the old item's model, on the new), the draw played ( PlayDrawAnimation: the anim
    /// base must have 0x2806 and the creature be shown, client_anim.rs `weapon_changed`), UpdateWeaponClass's stance
    /// SetSoundSet and the hands' base items on the creature's sounds.
    fn sync_look(&mut self, key: u32, d: &Decision, io: &mut ClientIo) {
        self.sync_hands(key, &d.draws, io);
    }

    /// [`Self::sync_look`] for the slots whose draw the caller decided (a 'P' record's, or an item 'A's
    /// EquipToInventorySlot(slot, 0, 0), client_item.rs).
    pub(crate) fn sync_hands(&mut self, key: u32, draws: &[u32], io: &mut ClientIo) {
        let tag = self.tag_of_creature(key, io);
        let Some(instance) = self.objects.get(&key).and_then(|o| o.instance) else { return };
        let tables = self.appearance_tables();
        let stats = io.peek.creature_stats(key).unwrap_or_default();
        let Some(look) = self.looks.get(&key) else { return };
        let Some(shown) = look.shown.clone() else { return };
        let hands = self.hand_models(look);
        let bases = self.hand_bases(look);
        let body = self.items.get(&(look.equipped(SLOT_BODY) & ID_MASK)).map(|i| i.base);
        let sound_set = look.sound_set;
        if let Some(audio) = io.scene.creature_audio.get_mut(&key) {
            if let Some(s) = sound_set {
                audio.sound_set = s as i16;
            }
            audio.right = bases[0];
            audio.left = bases[1];
            audio.body = body;
        }
        if hands != shown.hands {
            let mut res = match io.scene.own_resources() {
                Ok(res) => res,
                Err(_) => return,
            };
            let scale = tables.weapon_scale(shown.row);
            let mut added = Vec::new();
            for (k, (_, hook)) in HANDS.iter().enumerate() {
                if hands[k] == shown.hands[k] {
                    continue;
                }
                self.appearance.hands_swapped += 1;
                let (new, gone) = io.scene.set_hand(&mut res, instance, hook, hands[k].as_deref(), scale);
                added.extend(new);
                // An item hidden for good is not shown again by a fade-in.
                if let Some(o) = self.objects.get_mut(&key) {
                    o.hid.retain(|i| !gone.contains(i));
                }
                self.log.push(format!(
                    "ui: client: P {key:#x} \"{tag}\" hand {hook}: {} -> {} (instance {new:?})",
                    shown.hands[k].as_deref().unwrap_or("-"),
                    hands[k].as_deref().unwrap_or("-")
                ));
            }
            io.scene.vfx.res = Some(res);
            // UpdateWeaponClass: the stance the hands' base items give.
            let set = crate::client_anim::creature_set(&tables.model_type(shown.row), bases[0], bases[1], stats.unarmed_style, tables.baseitems.as_deref());
            io.scene.set_client_weapons(instance, set);
            if let Some(o) = self.objects.get_mut(&key)
                && !o.hid.is_empty()
            {
                for i in &added {
                    io.scene.instances[*i].hidden = true;
                }
                o.hid.extend(added);
            }
            if let Some(look) = self.looks.get_mut(&key)
                && let Some(s) = look.shown.as_mut()
            {
                s.hands = hands;
            }
        }
        for slot in draws {
            self.appearance.draws += 1;
            io.scene.client_draw(instance);
            self.log.push(format!("ui: client: P {key:#x} \"{tag}\" draw"));
        }
    }

    /// The rebuilt bodies since the last call (the viewer moves its driven creature and camera to them).
    pub fn take_rebuilt(&mut self) -> Vec<Rebuilt> {
        std::mem::take(&mut self.rebuilt)
    }

    /// The creature's appearance row as the client holds it, None before its first
    /// record.
    pub fn appearance_row(&self, server_id: u32) -> Option<u16> {
        self.looks.get(&(server_id & ID_MASK)).filter(|l| l.records > 0).map(|l| l.block.appearance)
    }
}

#[allow(dead_code)]
fn empty_dress(row: u16) -> Dress {
    Dress { model: String::new(), head: None, head_texture: None, texture: None, headgear: None, env_map: None, head_env_map: None, appearance: row }
}

/// The record's log line.
fn describe(key: u32, tag: &str, r: &Record, d: &Decision, look: &CreatureLook) -> String {
    let l = &d.look;
    let entries: Vec<String> = r
        .equipment
        .iter()
        .flat_map(|(_, list)| list)
        .map(|e| match e {
            EquipRecord::Equip { slot, last_instant, item } => {
                format!("A slot {slot:#x} item {:#x} base {} variation {:?} instant {}", item.id, item.look.base_item, item.look.look.map(|l| l.0), last_instant & 0xff)
            }
            EquipRecord::Unequip { slot, last_instant } => format!("D slot {slot:#x} instant {}", last_instant & 0xff),
        })
        .collect();
    let rebuild = match d.rebuild {
        Rebuild::None => "no rebuild".to_string(),
        Rebuild::Now => "rebuilt at once".to_string(),
        Rebuild::Queued(ms) => format!("rebuild queued, {ms} ms"),
    };
    format!(
        "ui: client: P {key:#x} \"{tag}\" flags {:#06x}: row {} head {} gender {} phenotype {} colours {:?} backup head {} duplicating head {} tail {} wings {}; armour {} variation {}/{} head item {:#x}; rebuild flags {:#x}, {rebuild}; equipment [{}]; items made {}; equips {:x?}; held {:x?}; draws {:x?}; sound set {:?}; answer {} (record {})",
        r.flags,
        word(l, 0x18),
        l[0x1a],
        l[0x1b],
        l[0x1c],
        &l[0x1d..0x21],
        dword(l, 0x30),
        l[0x34],
        l[0x21],
        l[0x22],
        dword(l, 0x14),
        l[0],
        l[1],
        dword(l, 0x10),
        d.flags,
        entries.join(", "),
        d.created.len(),
        d.equips,
        d.held,
        d.draws,
        look.sound_set,
        d.answer,
        look.records
    )
}

impl Scene {
    /// A render-client creature's instances from its look (Scene::add_sim_creature's for a creature of tsl-world): the
    /// body, head, headgear and hands as the area's load places them (`Scene::add_object`), its head tracking
    /// (appearance.2da), its sounds, the Gob flags the area's load gives a creature (GobSight from GoodEvil and the
    /// racial type, the hologram).
    pub fn add_client_creature(&mut self, res: &mut Resources, placed: &Placed, extra: &Extra) -> Result<usize, String> {
        let first = self.instances.len();
        let body = self.add_object(res, placed).ok_or_else(|| format!("creature {}: its model {} did not load", placed.template, placed.model))?;
        if let Some(track) = res.table("appearance").and_then(|t| crate::head_turn::HeadTrack::from_appearance(&t, usize::from(extra.row))) {
            self.head_turns.tracks.insert(body, track);
        }
        self.creature_audio.insert(extra.id, extra.audio.clone());
        let sight = crate::part_draw::GobSight::creature(extra.stats.good_evil, extra.stats.race);
        let flags = &mut self.gob_flags;
        flags.sight.resize(self.instances.len(), None);
        flags.hologram.resize(self.instances.len(), false);
        for i in first..self.instances.len() {
            match self.instances[i].placed.kind {
                ObjectKind::Creature => {
                    flags.sight[i] = Some(sight);
                    flags.hologram[i] = extra.stats.hologram;
                }
                ObjectKind::Item if extra.stats.hologram => {
                    flags.hologram[i] = true;
                }
                _ => {}
            }
        }
        if extra.stats.hologram && flags.holotex.is_none() {
            flags.holotex = res.texture("holotex");
        }
        Ok(body)
    }

    /// A creature's body built again: the new instances where the old body stands now
    /// (the mirror moves it), the old ones out of the scene as a removed object's (`remove_object`: hidden, their head
    /// turns let go), the shadow focus moved over. The new body's client animation starts from its pause; the viewer
    /// asks the server's animation again (playsim.rs, a new instance) and moves its driven creature (`Rebuilt`).
    pub fn replace_client_creature(&mut self, res: &mut Resources, old: usize, mut placed: Placed, extra: &Extra) -> Result<usize, String> {
        let Some(inst) = self.instances.get(old) else { return Err(format!("no instance {old}")) };
        let (_, rotation, at) = inst.base.to_scale_rotation_translation();
        let x = rotation * Vec3::X;
        placed.position = at.into();
        placed.facing = x.y.atan2(x.x);
        let hidden = inst.hidden;
        let focus = self.shadow_focus == Some(old);
        let prev_server = inst.client.as_ref().and_then(|c| c.server);
        let prev_current = inst.client.as_ref().map(|c| c.anim.current).filter(|&a| a != 0);
        let prev_queue = inst.client.as_ref().map(|c| c.anim.queue.clone()).unwrap_or_default();
        let prev_remaining = inst.client.as_ref().map_or(0, |c| c.anim.remaining);
        let prev_now = inst.client.as_ref().map_or(0, |c| c.anim.now);
        let prev_looping = inst.client.as_ref().map_or(0, |c| c.anim.looping);
        let prev_clock = inst.clock;
        let prev_started = inst.started;
        let prev_facing = inst.client.as_ref().and_then(|c| c.facing);
        let new = self.add_client_creature(res, &placed, extra)?;
        let keep_active = prev_current.filter(|&a| prev_remaining > 0 || a >= 10000);
        if let Some(a) = keep_active.or(prev_server).or(prev_current) {
            self.with_client(new, |c, base, t| {
                c.facing = prev_facing;
                c.server = prev_server.or(Some(a));
                c.anim.now = prev_now;
                c.anim.looping = prev_looping;
                if keep_active.is_some() {
                    c.anim.set_animation(a, false, base, t);
                    c.anim.remaining = prev_remaining;
                } else if matches!(a, 0x2716 | 0x2718 | 0x27ac) {
                    c.anim.update_animation(a, base, t);
                } else {
                    c.anim.sync(a, 1.0, base, t);
                }
                c.anim.queue = prev_queue;
            });
            if keep_active.is_some()
                && let Some(new_inst) = self.instances.get_mut(new)
            {
                new_inst.clock = prev_clock;
                new_inst.started = prev_started;
                new_inst.weight = 1.0;
            }
        }
        self.remove_object(old, None);
        self.head_turns.tracks.remove(&old);
        if focus {
            self.shadow_focus = Some(new);
        }
        if hidden {
            self.hide_instances(new);
        }
        Ok(new)
    }

    /// A hand's item: the
    /// items hanging on the body's `hook` hidden, the new model hung there at the appearance's weapon scale (powered
    /// when the creature is in combat, as SetCombatState left its hands). The new instance and the instances hidden.
    pub fn set_hand(&mut self, res: &mut Resources, body: usize, hook: &str, model: Option<&str>, scale: f32) -> (Option<usize>, Vec<usize>) {
        let mut hidden = Vec::new();
        let Some(node) = self.instances.get(body).and_then(|b| b.model.find(hook)) else { return (None, hidden) };
        let on: Vec<usize> =
            (0..self.instances.len()).filter(|&i| self.instances[i].attach == Some((body, node)) && self.instances[i].placed.kind == ObjectKind::Item && !self.instances[i].hidden).collect();
        // Collect the old hand item(s) and any attached descendants (e.g. weapon feat VFX emitters),
        // then hide AND detach them (`attach = None`) so `SceneBase::hide_items(false)` after
        // cutscenes or animations can never resurrect previously unequipped weapons onto the hand.
        let mut detach = Vec::new();
        for i in on {
            for j in 0..self.instances.len() {
                let mut at = j;
                for _ in 0..64 {
                    if at == i {
                        detach.push(j);
                        break;
                    }
                    match self.instances[at].attach {
                        Some((parent, _)) => at = parent,
                        None => break,
                    }
                }
            }
        }
        for j in detach {
            if !self.instances[j].hidden {
                self.instances[j].hidden = true;
                hidden.push(j);
            }
            self.instances[j].attach = None;
        }
        let Some(model) = model else { return (None, hidden) };
        let placed = Placed {
            kind: ObjectKind::Item,
            model: model.to_string(),
            head: None,
            head_texture: None,
            texture: None,
            tweak_colour: None,
            animation: None,
            weapons: Vec::new(),
            client: None,
            ..self.instances[body].placed.clone()
        };
        let Some(item) = self.add(res, placed, Some((body, node))) else { return (None, hidden) };
        self.instances[item].scale = scale;
        if self.gob_flags.hologram(body) {
            self.gob_flags.sight.resize(self.instances.len(), None);
            self.gob_flags.hologram.resize(self.instances.len(), false);
            self.gob_flags.hologram[item] = true;
            if self.gob_flags.holotex.is_none() {
                self.gob_flags.holotex = res.texture("holotex");
            }
        }
        if self.instances[body].hidden {
            self.instances[item].hidden = true;
        }
        let powered = self.instances[body].client.as_ref().is_some_and(|c| c.anim.combat && !c.anim.server.is_some_and(|s| s.down()));
        if powered {
            self.set_animation(item, &["powered"]);
        }
        (Some(item), hidden)
    }

    /// UpdateWeaponClass on a body: the stance, saber and powered bits the hands' items give
    /// (client_anim.rs `creature_set`), the combat state kept.
    pub fn set_client_weapons(&mut self, body: usize, set: crate::client_anim::ClientSet) {
        let Some(c) = self.instances.get_mut(body).and_then(|i| i.client.as_mut()) else { return };
        let combat = c.anim.combat;
        c.anim.set = crate::client_anim::AnimSet { powered: c.anim.set.powered, ..set.set };
        c.unpowered_item = set.unpowered_item;
        c.holds_saber = set.holds_saber;
        c.power(combat);
    }
}

#[cfg(test)]
#[path = "client_appearance_tests.rs"]
mod tests;
