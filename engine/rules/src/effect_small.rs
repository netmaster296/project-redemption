//! - `CSWSEffectListHandler::virtual method`, the constructor of the two tables of
//! 0x76 handler addresses (`HANDLER_ADDRESSES`)
//! - type 83: the creature's bonus feat list
//! - type 67, the effect icon: the creature's list of
//! icon entries, filled from effecticon.2da
//! - type 107, OnApplyForceShield: a visual and a damage resistance effect from
//! the Force shield 2DA row the effect names
//! - types 108 and 109: per class slot, ability effects (and
//! Force or hit points) and an icon, for the player's creature.
//!
//! A handler is `(list handler, object, effect[, loading])`; the object and effect are
//! Options here, and a handler that would read through a null one is Left (the game would
//! crash) except where it checks. Anything the game would do with memory it doesn't own (an
//! integer past an effect's count, an index past a list) is Left before the handler starts
//! changing anything it can't put back.

use crate::effect_extra::VisualWorld;
use crate::game_effect::{KIND_BITS, KIND_MAGICAL};
use crate::{Answer, Left, Need};

/// What virtual method stores: (effect type, apply handler, remove handler), the two
/// tables' non-null entries (0: none). The tables are 0x76 pointers each (0x1d8 bytes, at +4
/// and +8 of the list handler); every other entry is zero.
pub const HANDLER_ADDRESSES: [(u16, u32, u32); 116] = [
    (1, 0x005a0c50, 0x005a1210),
    (2, 0x005a65c0, 0x00000000),
    (3, 0x005a0c50, 0x005a1210),
    (4, 0x00599050, 0x00000000),
    (5, 0x005a06f0, 0x005a0c00),
    (6, 0x00599500, 0x00599d90),
    (7, 0x0059fcb0, 0x00000000),
    (8, 0x0059cba0, 0x0059db50),
    (9, 0x0059de30, 0x0059e860),
    (10, 0x0059a9e0, 0x0059aa40),
    (11, 0x0059aa90, 0x0059aa40),
    (12, 0x005a65c0, 0x00000000),
    (13, 0x0059ab70, 0x0059aa40),
    (14, 0x0059abb0, 0x0059aa40),
    (15, 0x0059ac50, 0x0059acc0),
    (16, 0x0059b130, 0x0059b1a0),
    (17, 0x0059b2e0, 0x0059b3e0),
    (18, 0x0059b520, 0x0059b870),
    (19, 0x00597d90, 0x00000000),
    (20, 0x0059b8d0, 0x0059be80),
    (21, 0x0059c550, 0x00000000),
    (22, 0x005a75e0, 0x0059f6f0),
    (23, 0x0059c3b0, 0x0059c420),
    (24, 0x0059c7f0, 0x0059c890),
    (25, 0x0059c9b0, 0x0059ca50),
    (26, 0x00599de0, 0x0059aa40),
    (27, 0x00599e40, 0x0059aa40),
    (28, 0x0059e970, 0x0059ea10),
    (29, 0x0059eb80, 0x0059ea10),
    (30, 0x0059ec70, 0x0059f120),
    (31, 0x0059f150, 0x0059f4f0),
    (32, 0x0059f5a0, 0x0059f6f0),
    (33, 0x0059f710, 0x0059f7d0),
    (34, 0x0059f9d0, 0x0059fae0),
    (35, 0x0059fd20, 0x005a0640),
    (36, 0x00599260, 0x00599330),
    (37, 0x00599380, 0x005994b0),
    (38, 0x005959e0, 0x00000000),
    (39, 0x00597750, 0x00000000),
    (40, 0x005a1680, 0x00000000),
    (41, 0x005a1700, 0x005a1890),
    (42, 0x005a18d0, 0x005a1c10),
    (43, 0x005a75e0, 0x005a8530),
    (44, 0x005a2640, 0x005a26a0),
    (45, 0x005a2710, 0x0059f6f0),
    (46, 0x005a2c70, 0x005a2e90),
    (47, 0x005a1c50, 0x005a1cc0),
    (48, 0x00599f00, 0x0059a200),
    (49, 0x0059a4b0, 0x0059a730),
    (50, 0x005a65c0, 0x0059f6f0),
    (51, 0x005a2ee0, 0x00000000),
    (52, 0x005a3390, 0x00000000),
    (53, 0x005a3800, 0x005a39c0),
    (54, 0x005a2450, 0x0059f6f0),
    (55, 0x005a3b80, 0x0059f6f0),
    (56, 0x005a3bf0, 0x0059f6f0),
    (57, 0x005a3cd0, 0x005a3e80),
    (58, 0x005a4280, 0x005a42e0),
    (59, 0x005a3a10, 0x005a3a80),
    (60, 0x005a7e70, 0x005a8410),
    (61, 0x005a65c0, 0x0059f6f0),
    (62, 0x005a4a40, 0x005a4bb0),
    (63, 0x005a1e70, 0x005a2070),
    (64, 0x005a4d70, 0x005a4f20),
    (65, 0x005a65c0, 0x0059f6f0),
    (66, 0x005a75e0, 0x005a8530),
    (67, 0x005a43c0, 0x005a48b0),
    (68, 0x005a4f70, 0x0059f6f0),
    (69, 0x005a2530, 0x0059f6f0),
    (70, 0x005a4fd0, 0x005a5020),
    (71, 0x005a5130, 0x005a53c0),
    (72, 0x005a5600, 0x005a57e0),
    (73, 0x005a5990, 0x005a5d60),
    (74, 0x005a5ee0, 0x0059f6f0),
    (75, 0x005a5ea0, 0x0059f6f0),
    (76, 0x005a5ea0, 0x0059f6f0),
    (77, 0x005a6050, 0x0059f6f0),
    (78, 0x005a65c0, 0x0059f6f0),
    (79, 0x005a60b0, 0x005a6280),
    (80, 0x005a64c0, 0x00000000),
    (81, 0x005a6570, 0x00000000),
    (82, 0x005a65d0, 0x005a6c60),
    (83, 0x005a6cf0, 0x005a6d60),
    (84, 0x005a6dd0, 0x005a6ef0),
    (86, 0x005a72c0, 0x00000000),
    (87, 0x0059bf80, 0x0059f6f0),
    (88, 0x005a6050, 0x0059f6f0),
    (89, 0x00599a10, 0x00599d90),
    (90, 0x005a7520, 0x00000000),
    (91, 0x005a7410, 0x005a7490),
    (92, 0x005a75e0, 0x005a8530),
    (93, 0x005a75e0, 0x005a8530),
    (94, 0x005a75e0, 0x005a8530),
    (95, 0x005a8560, 0x00000000),
    (96, 0x005a8660, 0x00000000),
    (97, 0x005a75e0, 0x005a8530),
    (98, 0x005a87e0, 0x005a8820),
    (99, 0x005a75e0, 0x005a8530),
    (100, 0x005a8860, 0x005a94e0),
    (101, 0x00598e80, 0x00598ef0),
    (102, 0x005a7610, 0x0059f6f0),
    (103, 0x005a7820, 0x0059f6f0),
    (104, 0x00598f40, 0x00598fe0),
    (105, 0x005a9520, 0x00000000),
    (106, 0x005a9640, 0x00000000),
    (107, 0x00594810, 0x0059f6f0),
    (108, 0x005a9730, 0x0059f6f0),
    (109, 0x005a9ba0, 0x0059f6f0),
    (110, 0x005a65c0, 0x0059f6f0),
    (111, 0x00594f50, 0x005950b0),
    (112, 0x005a65c0, 0x0059f6f0),
    (113, 0x005a65c0, 0x0059f6f0),
    (114, 0x005a65c0, 0x0059f6f0),
    (115, 0x005951a0, 0x005953e0),
    (116, 0x00595690, 0x00000000),
    (117, 0x005957b0, 0x00000000),
];

/// The tables' size: types 0-0x75.
pub const HANDLER_TABLE_TYPES: usize = 0x76;
/// Each table's allocation.
pub const HANDLER_TABLE_BYTES: u32 = 0x1d8;

/// virtual method's tables: (apply, remove) addresses by effect type, zero where the game stores
/// none.
pub fn handler_tables() -> ([u32; HANDLER_TABLE_TYPES], [u32; HANDLER_TABLE_TYPES]) {
    let mut apply = [0; HANDLER_TABLE_TYPES];
    let mut remove = [0; HANDLER_TABLE_TYPES];
    for &(kind, a, r) in &HANDLER_ADDRESSES {
        apply[kind as usize] = a;
        remove[kind as usize] = r;
    }
    (apply, remove)
}

// --- a CExoArrayList<u16> ---------------------------------------------------------------------

/// A `CExoArrayList<unsigned short>` {data, count, allocated} as a value: its entries and the
/// allocated count.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct U16List {
    pub items: Vec<u16>,
    pub capacity: i32,
}

/// The most entries the model grows a list to (past this the game's allocation is the game's).
const MAX_GROWN: i32 = 0x0100_0000;

impl U16List {
    /// (append): a full list (count equals allocated) first grows (
    /// allocated becomes 16, or twice what it was; the entries are copied into the new block
    /// and the old one freed), then the value goes in at the count. Returns the new allocated
    /// count when it grew. Left where the game would write past the block (a count past the
    /// allocated count) or a growth too large to model.
    pub fn append(&mut self, value: u16) -> Answer<Option<i32>> {
        let count = self.items.len() as i32;
        let mut grew = None;
        if count == self.capacity {
            let new = if self.capacity == 0 { 0x10 } else { self.capacity.wrapping_shl(1) };
            if new <= count || new > MAX_GROWN {
                return Err(Left);
            }
            self.capacity = new;
            grew = Some(new);
        } else if count > self.capacity {
            return Err(Left);
        }
        self.items.push(value);
        Ok(grew)
    }

    /// (remove the first entry equal to the value; moves the later
    /// ones down and counts one less): whether one was removed.
    pub fn remove_value(&mut self, value: u16) -> bool {
        match self.items.iter().position(|&v| v == value) {
            Some(i) => {
                self.items.remove(i);
                true
            }
            None => false,
        }
    }
}

// --- the icon list ----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IconEntry {
    pub icon: u16,
    pub resref: [u8; 16],
    pub good: u32,
    pub priority: u16,
    pub found: u32,
    pub name_str_ref: u32,
}

/// An entry's size.
pub const ICON_ENTRY_SIZE: u32 = 0x24;

/// CResRef::operator=(CExoString): the text's first 16 bytes lowercased (C locale)
/// zero padded.
pub fn resref_of(text: &[u8]) -> [u8; 16] {
    let mut out = [0u8; 16];
    let text = text.split(|&b| b == 0).next().unwrap_or(&[]);
    for (to, &from) in out.iter_mut().zip(text) {
        *to = from.to_ascii_lowercase();
    }
    out
}

/// The duration type the icon handler refuses: an instant one isn't kept (the word at
pub const ICON_REFUSED_DURATION: u16 = 0;
/// The effect type for icons, whose first index the stats keep.
pub const TYPE_ICON: u16 = 0x43;
/// The effecticon.2da columns, in the order the handler reads them.
pub const ICON_COLUMNS: [&[u8]; 4] = [b"IconResRef", b"Good", b"Priority", b"NameStrRef"];

// --- what the handlers ask of the world --------------------------------------------------------

/// What these handlers need besides the effect machinery.
pub trait SmallWorld: VisualWorld {
    /// The creature's bonus feat list. Left where the list isn't readable.
    fn bonus_feat_list(&self, s: Self::Stats) -> Answer<U16List>;
    /// Makes the list `after` what the game's / leave from `before`:
    /// a grown list in a new block (the entries copied, the old block freed).
    fn set_bonus_feat_list(&mut self, s: Self::Stats, before: &U16List, after: &U16List) -> Answer<()>;

    /// The creature's icon list: the entries in order. Left where unreadable.
    fn icon_list(&self, c: Self::Creature) -> Answer<Vec<IconEntry>>;
    /// effecticon.2da: GetCExoStringEntry(row, column), the text and
    /// whether the cell was found. Left without the table.
    fn icon_table_text(&self, row: i32, column: &[u8]) -> Answer<(Vec<u8>, bool)>;
    /// GetINTEntry(row, column): what it writes to its out-value (None: left as it was) and
    /// whether the cell was found.
    fn icon_table_int(&self, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)>;
    /// A new entry (operator new 0x24, the CResRef constructor and the fields) inserted at
    /// `at` (CExoArrayList<pointer>::Insert).
    fn icon_insert(&mut self, c: Self::Creature, entry: &IconEntry, at: usize) -> Answer<()>;
    /// The entry at `at` freed, then RemoveAt(at).
    fn icon_remove(&mut self, c: Self::Creature, at: usize) -> Answer<()>;

    /// The creature is the one the client plays: GetClientObjectByObjectId(its id) is an
    /// object whose id is the creature's.
    fn is_client_creature(&self, c: Self::Creature) -> Answer<bool>;
    /// The rules' "any race" byte.
    fn any_race_byte(&self) -> Answer<u8>;
    /// The creature's appearance.
    fn creature_appearance(&self, c: Self::Creature) -> u16;
    /// CSWSCreature::GetClientCreature(c) is there and its CSWCCreature::GetForceShield is not
    /// 0.
    fn client_force_shield(&self, c: Self::Creature) -> Answer<bool>;
    /// The Force shield 2DA: GetINTEntry(row label, column) - what it
    /// writes (None: left as it was) and whether found. Left without the table.
    fn shield_table_int(&self, row: &[u8], column: &[u8]) -> Answer<(Option<i32>, bool)>;
}

// --- 83: the bonus feat list -----------------------------------------------------------------

/// What an 83 handler does: its answer and, on a creature, the list before and after.
pub struct FeatPlan<S> {
    pub ret: u32,
    pub stats: Option<S>,
    pub change: Option<(U16List, U16List)>,
}

/// (`remove` false) and (`remove`), type 83: on a creature, integer
/// 0 (a short) joins the bonus feat list (apply: kept, 0), or the first entry equal to it
/// leaves (remove: taken off, 1). Not a creature: 1 either way. Everything the game would read
/// is read here; nothing is changed.
pub fn plan_bonus_feat<W: SmallWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, remove: bool) -> Answer<FeatPlan<W::Stats>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(FeatPlan { ret: 1, stats: None, change: None }) };
    let value = w.effect_integer(e.need()?, 0)? as u16;
    let s = w.creature_stats(c).need()?;
    let before = w.bonus_feat_list(s)?;
    let mut after = before.clone();
    if remove {
        after.remove_value(value);
    } else {
        after.append(value)?;
    }
    Ok(FeatPlan { ret: remove as u32, stats: Some(s), change: (after != before).then_some((before, after)) })
}

/// Does a plan.
pub fn perform_bonus_feat<W: SmallWorld + ?Sized>(w: &mut W, plan: &FeatPlan<W::Stats>) -> Answer<u32> {
    if let (Some(s), Some((before, after))) = (plan.stats, &plan.change) {
        w.set_bonus_feat_list(s, before, after)?;
    }
    Ok(plan.ret)
}

/// Type 83's apply handler whole.
pub fn apply_bonus_feat<W: SmallWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let plan = plan_bonus_feat(w, o, e, false)?;
    perform_bonus_feat(w, &plan)
}

/// Type 83's removal whole.
pub fn remove_bonus_feat<W: SmallWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let plan = plan_bonus_feat(w, o, e, true)?;
    perform_bonus_feat(w, &plan)
}

// --- 67: the effect icon ---------------------------------------------------------------------

/// What a 67 handler does: its answer and what it does to the creature's icon list.
pub struct IconPlan<C> {
    pub ret: u32,
    pub creature: Option<C>,
    /// Apply: a new entry and where it goes.
    pub insert: Option<(IconEntry, usize)>,
    /// Remove: the entry at this index is freed and taken out.
    pub remove: Option<usize>,
}

impl<C> IconPlan<C> {
    fn done(ret: u32) -> IconPlan<C> {
        IconPlan { ret, creature: None, insert: None, remove: None }
    }
}

/// type 67: no object or no creature: not kept (1); an instant icon isn't kept
/// one the creature's list already has (the same icon, as shorts) is kept without a second
/// entry; otherwise effecticon.2da's row gives the entry (IconResRef, Good, Priority and
/// NameStrRef must all be there, else not kept) and it goes in after every leading entry whose
/// priority is not above its own; kept (0).
pub fn plan_icon<W: SmallWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<IconPlan<W::Creature>> {
    let Some(o) = o else { return Ok(IconPlan::done(1)) };
    let Some(c) = w.object_creature(o)? else { return Ok(IconPlan::done(1)) };
    let e = e.need()?;
    let icon = w.effect_integer(e, 0)? as i16;
    if w.effect_subtype(e) & 7 == ICON_REFUSED_DURATION {
        return Ok(IconPlan::done(1));
    }
    let list = w.icon_list(c)?;
    if list.iter().any(|entry| entry.icon as i16 == icon) {
        return Ok(IconPlan::done(0));
    }
    let row = icon as i32;
    let (text, found) = w.icon_table_text(row, ICON_COLUMNS[0])?;
    if !found {
        return Ok(IconPlan::done(1));
    }
    let (good, found) = w.icon_table_int(row, ICON_COLUMNS[1])?;
    if !found {
        return Ok(IconPlan::done(1));
    }
    let (priority, found) = w.icon_table_int(row, ICON_COLUMNS[2])?;
    if !found {
        return Ok(IconPlan::done(1));
    }
    let (name, found) = w.icon_table_int(row, ICON_COLUMNS[3])?;
    if !found {
        return Ok(IconPlan::done(1));
    }
    // "Good" again, whose answer the entry keeps.
    let (_, found_again) = w.icon_table_int(row, ICON_COLUMNS[1])?;
    // A read that found its cell wrote its value.
    let (good, priority, name) = (good.need()?, priority.need()?, name.need()?);
    let entry = IconEntry { icon: icon as u16, resref: resref_of(&text), good: (good != 0) as u32, priority: priority as u16, found: found_again as u32, name_str_ref: name as u32 };
    let at = list.iter().take_while(|other| other.priority as i32 <= priority).count();
    Ok(IconPlan { ret: 0, creature: Some(c), insert: Some((entry, at)), remove: None })
}

/// type 67's removal: the entry with the effect's icon (a byte; the list is
/// searched from its end) is freed and removed unless another icon effect on the creature has
/// the same icon. Taken off (1). The game's search ends only at a match: an icon the list
/// doesn't have runs off the list, which is Left.
pub fn plan_icon_removal<W: SmallWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<IconPlan<W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(IconPlan::done(1)) };
    let e = e.need()?;
    let s = w.creature_stats(c).need()?;
    let effects = w.object_effects(o)?;
    let first = w.effect_start(s, TYPE_ICON);
    let icon = w.effect_integer(e, 0)? as i16;
    let mut other = false;
    let mut i = first;
    while (i as usize) < effects.len() {
        let x = effects[i as usize];
        if w.effect_type(x) != TYPE_ICON {
            break;
        }
        if x != e && w.effect_integer(x, 0)? as i16 == icon {
            other = true;
        }
        i = i.wrapping_add(1);
    }
    let list = w.icon_list(c)?;
    let remove = if other { None } else { list.iter().rposition(|entry| entry.icon as i16 == icon) };
    Ok(IconPlan { ret: 1, creature: Some(c), insert: None, remove })
}

/// Does a plan.
pub fn perform_icon<W: SmallWorld + ?Sized>(w: &mut W, plan: &IconPlan<W::Creature>) -> Answer<u32> {
    if let Some(c) = plan.creature {
        if let Some((entry, at)) = &plan.insert {
            w.icon_insert(c, entry, *at)?;
        }
        if let Some(at) = plan.remove {
            w.icon_remove(c, at)?;
        }
    }
    Ok(plan.ret)
}

/// Type 67's apply handler whole.
pub fn apply_icon<W: SmallWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let plan = plan_icon(w, o, e)?;
    perform_icon(w, &plan)
}

/// Type 67's removal whole.
pub fn remove_icon<W: SmallWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let plan = plan_icon_removal(w, o, e)?;
    perform_icon(w, &plan)
}

// --- 107, 108, 109: planned, then run ---------------------------------------------------------

/// Class ids of the three kinds the Force-point and attribute effects care about (the bytes at
/// three each).
pub const CLASSES_FORCE: [u8; 3] = [4, 12, 15];
pub const CLASSES_BODY: [u8; 3] = [3, 11, 14];
pub const CLASSES_MIND: [u8; 3] = [5, 13, 16];

pub const TYPE_ABILITY_INCREASE: u16 = 0x24;
pub const TYPE_DAMAGE_INCREASE: u16 = 0x0d;
pub const TYPE_VISUAL: u16 = 0x1e;
pub const TYPE_DAMAGE_RESISTANCE: u16 = 2;
/// Effect type 107 (the Force shield) itself.
pub const TYPE_FORCE_SHIELD: u16 = 0x6b;
pub const TYPE_BONUS_FEAT: u16 = 0x53;
pub const TYPE_PLAYER_CLASS: u16 = 0x6c;
pub const TYPE_PLAYER_CLASS_2: u16 = 0x6d;

/// An effect these handlers make: a copy of the applied effect (the copy constructor: its id,
/// subtype, timing, creator and spell, as many integers zeroed, no type) with the type and
/// integers set, `SetCreator(creator)` first where there is one, and the kind bits set to
/// magical where `magical`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopySpec {
    pub kind: u16,
    pub ints: Vec<(usize, i32)>,
    pub creator: Option<u32>,
    pub magical: bool,
}

impl CopySpec {
    fn of(kind: u16, ints: &[(usize, i32)]) -> CopySpec {
        CopySpec { kind, ints: ints.to_vec(), creator: None, magical: false }
    }
}

/// What a handler does, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Apply a copy to the target (ApplyEffect(copy, 0, 0)).
    Apply(CopySpec),
    /// 108: the same, then the current Force points move by the change it made in the
    /// maximum.
    ApplyMovingForce(CopySpec),
    /// 108: the same, then the current hit points move by the change it made in the maximum.
    ApplyMovingHitPoints(CopySpec),
    /// 109: the current Force points go up by this much.
    AddForcePoints(i32),
    /// 107: CSWSObject::RemoveEffectById(id) on the target.
    RemoveById(u64),
}

impl Action {
    fn spec(&self) -> Option<&CopySpec> {
        match self {
            Action::Apply(s) | Action::ApplyMovingForce(s) | Action::ApplyMovingHitPoints(s) => Some(s),
            _ => None,
        }
    }
}

/// A handler's plan: its answer and the actions it takes on the target (and the creature, for
/// Force and hit points).
pub struct Plan<O, C> {
    pub ret: u32,
    pub target: Option<O>,
    pub creature: Option<C>,
    pub actions: Vec<Action>,
}

impl<O, C> Plan<O, C> {
    fn done(ret: u32) -> Plan<O, C> {
        Plan { ret, target: None, creature: None, actions: Vec::new() }
    }
}

/// The copies set integers of their own: the effect must have as many as the highest index set
/// (the game writes past a copy's integers otherwise - its heap).
fn integers_present<W: SmallWorld + ?Sized>(w: &W, e: W::Effect, actions: &[Action]) -> Answer<()> {
    let top = actions.iter().filter_map(Action::spec).flat_map(|s| s.ints.iter().map(|i| i.0)).max();
    if let Some(top) = top {
        w.effect_integer(e, top)?;
    }
    Ok(())
}

/// The player's creature, per class slot: what the class slots (read once) add to a plan.
fn per_class<W: SmallWorld + ?Sized>(w: &W, c: W::Creature, s: W::Stats, mut each: impl FnMut(u8) -> Answer<()>) -> Answer<()> {
    if !w.is_client_creature(c)? {
        return Ok(());
    }
    for slot in 0..w.class_count(s) {
        each(w.slot_class(s, slot))?;
    }
    Ok(())
}

/// type 108: for the player's creature, per class slot - a Force class: an
/// ability effect for WIS (4) of +3, and the current Force points move by the change it made
/// in the maximum; a body class: STR +3; a mind class: CON +3, and the current hit points move
/// by the change it made in the maximum. Then the icon 0x3c. Not a creature or without stats:
/// not kept (1); otherwise kept (0).
pub fn plan_108<W: SmallWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let Some(s) = w.creature_stats(c) else { return Ok(Plan::done(1)) };
    let e = e.need()?;
    let mut actions = Vec::new();
    per_class(w, c, s, |class| {
        if CLASSES_FORCE.contains(&class) {
            actions.push(Action::ApplyMovingForce(CopySpec::of(TYPE_ABILITY_INCREASE, &[(0, 4), (1, 3)])));
        } else if CLASSES_BODY.contains(&class) {
            actions.push(Action::Apply(CopySpec::of(TYPE_ABILITY_INCREASE, &[(0, 0), (1, 3)])));
        } else if CLASSES_MIND.contains(&class) {
            actions.push(Action::ApplyMovingHitPoints(CopySpec::of(TYPE_ABILITY_INCREASE, &[(0, 2), (1, 3)])));
        }
        Ok(())
    })?;
    actions.push(Action::Apply(CopySpec::of(TYPE_ICON, &[(0, 0x3c)])));
    integers_present(w, e, &actions)?;
    Ok(Plan { ret: 0, target: Some(w.object_of(c)), creature: Some(c), actions })
}

/// type 109: for the player's creature, per class slot - a Force class: 50 more
/// current Force points; a body class: two damage increases (integers 8, 3, any race, and 1
/// then 2 at 5); a mind class: DEX +3. Then the icon 0x3e. Kept (0), but not a creature or
/// without stats: 1.
pub fn plan_109<W: SmallWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let Some(s) = w.creature_stats(c) else { return Ok(Plan::done(1)) };
    let e = e.need()?;
    let mut actions = Vec::new();
    per_class(w, c, s, |class| {
        if CLASSES_FORCE.contains(&class) {
            actions.push(Action::AddForcePoints(0x32));
        } else if CLASSES_BODY.contains(&class) {
            for n in [1, 2] {
                let any_race = w.any_race_byte()? as i32;
                actions.push(Action::Apply(CopySpec::of(TYPE_DAMAGE_INCREASE, &[(0, 8), (1, 3), (2, any_race), (5, n)])));
            }
        } else if CLASSES_MIND.contains(&class) {
            actions.push(Action::Apply(CopySpec::of(TYPE_ABILITY_INCREASE, &[(0, 1), (1, 3)])));
        }
        Ok(())
    })?;
    actions.push(Action::Apply(CopySpec::of(TYPE_ICON, &[(0, 0x3e)])));
    integers_present(w, e, &actions)?;
    Ok(Plan { ret: 0, target: Some(w.object_of(c)), creature: Some(c), actions })
}

/// Returns the single Section 7.4 Undivided Prestige Mastery `Action` (`+3` ability bonus)
/// designed to stack cleanly atop `99d7f5e`'s Base Undivided Mastery (`+3 CHA` via
/// `BalanceBuffTier::Mastery`), achieving exact `+6` total 1:1 parity with vanilla Light/Dark
/// Side Mastery (`plan_108`/`plan_109`) with zero Base `+3 CHA` double-counting:
/// - `EchoDuelist` (`0x0b`): `+3 INT` (NWScript ability `3`)
/// - `EchoHistorian` (`0x0d`): `+3 WIS` (NWScript ability `4`, shifting current Force points)
/// - `EchoManipulator` (`0x0c`): `+3 CHA` (NWScript ability `5`, shifting current Force points)
/// - `ClassicViaUndivided`: `None` (no custom Undivided prestige mastery bonus).
pub fn undivided_prestige_mastery_action(
    archetype: crate::levelup::UndividedPrestigeArchetype,
) -> Option<Action> {
    use crate::levelup::UndividedPrestigeArchetype;
    match archetype {
        UndividedPrestigeArchetype::EchoDuelist => {
            Some(Action::Apply(CopySpec::of(TYPE_ABILITY_INCREASE, &[(0, 3), (1, 3)])))
        }
        UndividedPrestigeArchetype::EchoHistorian => {
            Some(Action::ApplyMovingForce(CopySpec::of(TYPE_ABILITY_INCREASE, &[(0, 4), (1, 3)])))
        }
        UndividedPrestigeArchetype::EchoManipulator => {
            Some(Action::ApplyMovingForce(CopySpec::of(TYPE_ABILITY_INCREASE, &[(0, 5), (1, 3)])))
        }
        UndividedPrestigeArchetype::ClassicViaUndivided => None,
    }
}

/// Computes the exact Section 7.4 Undivided Prestige Mastery action list (0 or 1 action) for a
/// creature's class slots, alignment (`0..=100`), `undivided_tier`, and `PR_UND_PRESTIGE`
/// archetype. Grants ONLY the Prestige `+3` (never Base `+3 CHA`), and only when `is_client`
/// is true, alignment lies inside `35..=65`, `undivided_tier >= 2`, and the creature holds the
/// archetype's underlying prestige class slot (`0x0b` / `0x0d` / `0x0c`).
pub fn undivided_prestige_mastery_actions(
    is_client: bool,
    class_slots: &[u8],
    align: i16,
    undivided_tier: u8,
    archetype: Option<crate::levelup::UndividedPrestigeArchetype>,
) -> Vec<Action> {
    if !is_client
        || undivided_tier < 2
        || align < crate::levelup::UNDIVIDED_MASTERY_ALIGN_MIN
        || align > crate::levelup::UNDIVIDED_MASTERY_ALIGN_MAX
    {
        return Vec::new();
    }
    let Some(arch) = archetype else {
        return Vec::new();
    };
    let Some(expected_class) = arch.underlying_class_id() else {
        return Vec::new();
    };
    if !class_slots.contains(&expected_class) {
        return Vec::new();
    }
    undivided_prestige_mastery_action(arch).into_iter().collect()
}

/// Section 7.4 Part 2 Undivided Prestige Mastery plan (parallel to [`plan_108`] and [`plan_109`]):
/// preserves vanilla Light (`>= 90`) and Dark (`<= 10`) mastery plans 100% untouched while
/// planning ONLY the single Prestige `+3` ability effect (`EchoDuelist +3 INT`,
/// `EchoHistorian +3 WIS`, `EchoManipulator +3 CHA`) for the player's creature inside the
/// Undivided Mastery band (`35..=65`, `undivided_tier >= 2`), stacking cleanly atop `99d7f5e`'s
/// Base `+3 CHA` for exact `+6` total parity (zero Base double-counting).
pub fn plan_undivided_prestige_mastery<W: SmallWorld + ?Sized>(
    w: &W,
    o: Option<W::Object>,
    e: Option<W::Effect>,
    align: i16,
    undivided_tier: u8,
    archetype: Option<crate::levelup::UndividedPrestigeArchetype>,
) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let Some(s) = w.creature_stats(c) else { return Ok(Plan::done(1)) };
    let e = e.need()?;
    let is_client = w.is_client_creature(c)?;
    let mut slots = Vec::with_capacity(usize::from(w.class_count(s)));
    for slot in 0..w.class_count(s) {
        slots.push(w.slot_class(s, slot));
    }
    let actions = undivided_prestige_mastery_actions(is_client, &slots, align, undivided_tier, archetype);
    integers_present(w, e, &actions)?;
    Ok(Plan { ret: 0, target: Some(w.object_of(c)), creature: Some(c), actions })
}

/// Applies Section 7.4 Part 2 Undivided Prestige Mastery whole (plan, then run).
pub fn apply_undivided_prestige_mastery<W: SmallWorld + ?Sized>(
    w: &mut W,
    o: Option<W::Object>,
    e: Option<W::Effect>,
    align: i16,
    undivided_tier: u8,
    archetype: Option<crate::levelup::UndividedPrestigeArchetype>,
) -> Answer<u32> {
    let plan = plan_undivided_prestige_mastery(w, o, e, align, undivided_tier, archetype)?;
    run_plan(w, &plan, e)
}

/// The Force shield 2DA's columns: each appearance column with the visual effect column that
/// goes with it, and the visual effect column used when none matches.
pub const SHIELD_APPEARANCES: [(&[u8], &[u8]); 4] = [
    (b"Appearance_01", b"VisualEffect_01"),
    (b"Appearance_02", b"VisualEffect_02"),
    (b"Appearance_03", b"VisualEffect_03"),
    (b"Appearance_04", b"VisualEffect_04"),
];
pub const SHIELD_DEFAULT_VISUAL: &[u8] = b"VisualEffectDef";
/// The columns read after it, in order: DamageFlags, VulnerFlags, Resistance, Amount, Permanent.
pub const SHIELD_COLUMNS: [&[u8]; 5] = [b"DamageFlags", b"VulnerFlags", b"Resistance", b"Amount", b"Permanent"];

/// OnApplyForceShield, type 107: nothing for no object, no creature or no effect
/// (0). On a creature whose client copy has a shield, the first shield effect already on it is
/// removed (by id). Then the row labelled with integer 0 is read: the visual effect column of
/// the first appearance column that holds the creature's appearance (else VisualEffectDef)
/// then DamageFlags, VulnerFlags, Resistance, Amount and Permanent (zero where a read left
/// them). A visual effect (type 30, integer 0 the visual) and a magical damage resistance
/// (type 2: flags, resistance, amount, vulnerability flags, 1), both from copies of the effect
/// created by the object, are applied. Always 0 (kept).
pub fn plan_force_shield<W: SmallWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let Some(o) = o else { return Ok(Plan::done(0)) };
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let Some(e) = e else { return Ok(Plan::done(0)) };
    let appearance = w.creature_appearance(c) as i32;
    let mut actions = Vec::new();
    let _ = w.client_force_shield(c)?;
    let mut replaced: Vec<u64> = Vec::new();
    for x in w.object_effects(o)? {
        let kind = w.effect_type(x);
        if kind == TYPE_FORCE_SHIELD && x != e {
            let id = w.effect_id(x);
            if !replaced.contains(&id) {
                replaced.push(id);
            }
        }
        if kind > TYPE_FORCE_SHIELD {
            break;
        }
    }
    for id in replaced {
        actions.push(Action::RemoveById(id));
    }
    let row = w.effect_integer(e, 0)?.to_string().into_bytes();
    let mut column = SHIELD_DEFAULT_VISUAL;
    let mut index = 0i32;
    for (look, visual) in SHIELD_APPEARANCES {
        let (value, found) = w.shield_table_int(&row, look)?;
        if let Some(v) = value {
            index = v;
        }
        if found && appearance == index {
            column = visual;
            break;
        }
    }
    let mut visual = 0i32;
    if let (Some(v), _) = w.shield_table_int(&row, column)? {
        visual = v;
    }
    let mut read = [0i32; 5];
    for (slot, name) in SHIELD_COLUMNS.iter().enumerate() {
        if let (Some(v), _) = w.shield_table_int(&row, name)? {
            read[slot] = v;
        }
    }
    let [damage, vulnerable, resistance, amount, _permanent] = read;
    let id = w.object_id(o);
    actions.push(Action::Apply(CopySpec { kind: TYPE_VISUAL, ints: vec![(0, visual)], creator: Some(id), magical: false }));
    actions.push(Action::Apply(CopySpec {
        kind: TYPE_DAMAGE_RESISTANCE,
        ints: vec![(0, damage), (1, resistance), (2, amount), (3, vulnerable), (4, 1)],
        creator: Some(id),
        magical: true,
    }));
    integers_present(w, e, &actions)?;
    Ok(Plan { ret: 0, target: Some(o), creature: Some(c), actions })
}

/// Makes a copy of `e` as the spec says and applies it to `target`.
fn apply_copy<W: SmallWorld + ?Sized>(w: &mut W, target: W::Object, e: W::Effect, spec: &CopySpec) -> Answer<()> {
    let copy = w.copy_effect(e)?;
    if let Some(id) = spec.creator {
        w.set_effect_creator(copy, id)?;
    }
    w.set_effect_type(copy, spec.kind);
    if spec.magical {
        let subtype = w.effect_subtype(copy) & !KIND_BITS | KIND_MAGICAL;
        w.set_effect_subtype(copy, subtype);
    }
    for &(i, v) in &spec.ints {
        w.set_effect_integer(copy, i, v);
    }
    w.apply_effect_nested(target, copy, 0, 0)
}

/// Does a plan: its actions in order. Returns the handler's answer.
pub fn run_plan<W: SmallWorld + ?Sized>(w: &mut W, plan: &Plan<W::Object, W::Creature>, e: Option<W::Effect>) -> Answer<u32> {
    let (Some(target), Some(c), Some(e)) = (plan.target, plan.creature, e) else { return Ok(plan.ret) };
    let s = w.creature_stats(c);
    for action in &plan.actions {
        match action {
            Action::Apply(spec) => apply_copy(w, target, e, spec)?,
            Action::ApplyMovingForce(spec) => {
                let s = s.need()?;
                let before_max = crate::creature::max_force_points(w, c)? as i32;
                let before_cur = w.force_points(s) as i32;
                apply_copy(w, target, e, spec)?;
                let after_max = crate::creature::max_force_points(w, c)? as i32;
                let points = (before_cur + (after_max - before_max)).clamp(0, i16::MAX as i32);
                w.set_force_points(s, points as i16);
            }
            Action::ApplyMovingHitPoints(spec) => {
                let before_max = crate::creature::max_hit_points_virtual(w, c, false)? as i32;
                let before_cur = w.current_hit_points_alone(c)? as i32;
                apply_copy(w, target, e, spec)?;
                let after_max = crate::creature::max_hit_points_virtual(w, c, false)? as i32;
                let o = w.object_of(c);
                crate::attributes::set_current_hit_points(w, o, before_cur + (after_max - before_max));
            }
            Action::AddForcePoints(n) => {
                let s = s.need()?;
                w.set_force_points(s, (w.force_points(s) as i32 + n) as i16);
            }
            Action::RemoveById(id) => {
                w.remove_effect_by_id_nested(target, *id)?;
            }
        }
    }
    Ok(plan.ret)
}

/// Type 108 whole (plan, then run).
pub fn apply_108<W: SmallWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let plan = plan_108(w, o, e)?;
    run_plan(w, &plan, e)
}

/// Type 109 whole.
pub fn apply_109<W: SmallWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let plan = plan_109(w, o, e)?;
    run_plan(w, &plan, e)
}

/// Type 107 whole.
pub fn apply_force_shield<W: SmallWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<u32> {
    let plan = plan_force_shield(w, o, e)?;
    run_plan(w, &plan, e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handler_tables_have_the_games_shape() {
        let (apply, remove) = handler_tables();
        assert_eq!(HANDLER_ADDRESSES.len(), 116);
        // Types 1-0x75 but 85 have an apply handler; the types with none are the ones
        // effect_handlers lists.
        assert_eq!(apply.iter().filter(|&&a| a != 0).count(), 116);
        assert_eq!(remove.iter().filter(|&&r| r != 0).count(), HANDLER_TABLE_TYPES - crate::effect_handlers::NO_REMOVE_HANDLER.len());
        assert_eq!(apply[0], 0);
        assert_eq!(apply[85], 0);
        for k in crate::effect_handlers::NO_REMOVE_HANDLER {
            assert_eq!(remove[k as usize], 0, "type {k}");
        }
        assert!(HANDLER_ADDRESSES.windows(2).all(|w| w[0].0 < w[1].0));
        // The handlers this module lifts.
        assert_eq!([apply[83], remove[83]], [0x5a6cf0, 0x5a6d60]);
        assert_eq!([apply[67], remove[67]], [0x5a43c0, 0x5a48b0]);
        assert_eq!([apply[107], remove[107]], [0x594810, 0x59f6f0]);
        assert_eq!([apply[108], remove[108]], [0x5a9730, 0x59f6f0]);
        assert_eq!([apply[109], remove[109]], [0x5a9ba0, 0x59f6f0]);
    }

    #[test]
    fn a_list_grows_by_doubling_from_sixteen() {
        let mut l = U16List { items: Vec::new(), capacity: 0 };
        assert_eq!(l.append(7), Ok(Some(16)));
        for v in 1..16 {
            assert_eq!(l.append(v), Ok(None));
        }
        assert_eq!((l.items.len(), l.capacity), (16, 16));
        assert_eq!(l.append(99), Ok(Some(32)));
        assert_eq!(l.items[16], 99);
        assert_eq!(l.items[0], 7);
        // Spare room: no growth.
        let mut roomy = U16List { items: vec![1], capacity: 5 };
        assert_eq!(roomy.append(2), Ok(None));
        assert_eq!(roomy.capacity, 5);
        // A list the game would overrun, or grow by gigabytes: Left, and untouched.
        let mut over = U16List { items: vec![1, 2, 3], capacity: 2 };
        assert_eq!(over.append(4), Err(Left));
        assert_eq!(over.items.len(), 3);
        let mut huge = U16List { items: Vec::new(), capacity: 0x0100_0000 };
        huge.items = vec![0; 3];
        huge.capacity = 3;
        assert_eq!(huge.append(1), Ok(Some(6)));
        let mut wrapped = U16List { items: vec![0; 2], capacity: 2 };
        wrapped.capacity = 2;
        assert_eq!(wrapped.append(1), Ok(Some(4)));
    }

    #[test]
    fn removing_a_value_takes_the_first_and_closes_up() {
        let mut l = U16List { items: vec![5, 9, 5, 3], capacity: 16 };
        assert!(l.remove_value(5));
        assert_eq!(l.items, vec![9, 5, 3]);
        assert!(!l.remove_value(77));
        assert_eq!(l.items, vec![9, 5, 3]);
        assert_eq!(l.capacity, 16);
    }

    #[test]
    fn a_resref_is_lowercased_and_cut_at_sixteen() {
        assert_eq!(&resref_of(b"ip_Force_Armor")[..14], b"ip_force_armor");
        assert_eq!(resref_of(b"AbcdefghijklmnopQRS"), *b"abcdefghijklmnop");
        assert_eq!(resref_of(b""), [0; 16]);
        assert_eq!(resref_of(b"a\0b")[..2], [b'a', 0]);
    }

    #[test]
    fn undivided_prestige_mastery_plans_only_prestige_plus_three_without_base_double_count() {
        use crate::levelup::UndividedPrestigeArchetype;

        // Echo Duelist (0x0b): +3 INT (NWScript ability 3), never double-counts Base +3 CHA.
        let ed = undivided_prestige_mastery_actions(
            true,
            &[3, 0x0b],
            50,
            2,
            Some(UndividedPrestigeArchetype::EchoDuelist),
        );
        assert_eq!(ed, vec![Action::Apply(CopySpec::of(TYPE_ABILITY_INCREASE, &[(0, 3), (1, 3)]))]);

        // Echo Historian (0x0d): +3 WIS (NWScript ability 4), shifting current Force points.
        let eh = undivided_prestige_mastery_actions(
            true,
            &[5, 0x0d],
            35,
            2,
            Some(UndividedPrestigeArchetype::EchoHistorian),
        );
        assert_eq!(eh, vec![Action::ApplyMovingForce(CopySpec::of(TYPE_ABILITY_INCREASE, &[(0, 4), (1, 3)]))]);

        // Echo Manipulator (0x0c): +3 CHA (NWScript ability 5), shifting Force points (+6 CHA total w/ Base +3).
        let em = undivided_prestige_mastery_actions(
            true,
            &[4, 0x0c],
            65,
            2,
            Some(UndividedPrestigeArchetype::EchoManipulator),
        );
        assert_eq!(em, vec![Action::ApplyMovingForce(CopySpec::of(TYPE_ABILITY_INCREASE, &[(0, 5), (1, 3)]))]);

        // Strict guards: non-client companion, ClassicViaUndivided, missing prestige slot,
        // tier < 2, or alignment outside 35..=65 all emit 0 actions.
        assert!(undivided_prestige_mastery_actions(false, &[3, 0x0b], 50, 2, Some(UndividedPrestigeArchetype::EchoDuelist)).is_empty());
        assert!(undivided_prestige_mastery_actions(true, &[3, 0x0b], 50, 2, Some(UndividedPrestigeArchetype::ClassicViaUndivided)).is_empty());
        assert!(undivided_prestige_mastery_actions(true, &[3], 50, 2, Some(UndividedPrestigeArchetype::EchoDuelist)).is_empty());
        assert!(undivided_prestige_mastery_actions(true, &[3, 0x0d], 50, 2, Some(UndividedPrestigeArchetype::EchoDuelist)).is_empty());
        assert!(undivided_prestige_mastery_actions(true, &[3, 0x0b], 50, 1, Some(UndividedPrestigeArchetype::EchoDuelist)).is_empty());
        assert!(undivided_prestige_mastery_actions(true, &[3, 0x0b], 34, 2, Some(UndividedPrestigeArchetype::EchoDuelist)).is_empty());
        assert!(undivided_prestige_mastery_actions(true, &[3, 0x0b], 66, 2, Some(UndividedPrestigeArchetype::EchoDuelist)).is_empty());
        assert!(undivided_prestige_mastery_actions(true, &[3, 0x0b], 95, 2, Some(UndividedPrestigeArchetype::EchoDuelist)).is_empty());
        assert!(undivided_prestige_mastery_actions(true, &[3, 0x0b], 5, 2, Some(UndividedPrestigeArchetype::EchoDuelist)).is_empty());
        // Even duplicate class slots only emit a single Prestige +3 action.
        assert_eq!(
            undivided_prestige_mastery_actions(true, &[0x0b, 0x0b], 50, 2, Some(UndividedPrestigeArchetype::EchoDuelist)).len(),
            1
        );
    }
}
