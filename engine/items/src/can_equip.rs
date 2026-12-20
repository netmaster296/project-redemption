//! standalone out of the runtime `items/equip.rs` (which read game memory) over [`EquipRules`], the
//! creature, item and base item facts the checks read. legacy-hook implements it over game
//! memory (the runtime adapter), tsl-sim over tsl-world's creatures and items.
//!
//! `Answer` is `Err(Left)` where the game would read through a null pointer or the world can't be
//! sure of an answer (no stats, no inventory, a base item the rules lack, a 2DA, a changed C
//! locale for the case-blind tag compare): the game answers those.
//!
//! The answer codes of the slot checks and of CanEquipItem: 0 refused, 1 the slot is free, 2 the
//! slot's item comes off first, 3 both hands' items come off, 4 both of the second set's.

use crate::{Answer, Left};

/// A base item row's fields these checks read (CSWBaseItem).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EquipBase {
    /// EquipableSlots.
    pub slots: u32,
    /// WeaponWield: 1, 2 and 4 one-handed, 3, 5 and 6 two-handed.
    pub wield: u8,
    /// WeaponType: non-zero for a weapon.
    pub weapon_type: u8,
    /// RangedWeapon.
    pub ranged: u8,
    /// WeaponSize.
    pub weapon_size: u8,
    /// ItemType.
    pub item_type: u8,
    pub required_feats: Vec<u16>,
    /// DroidOrHuman: 1 humans, 2 droids, other non-zero nobody.
    pub droid_or_human: u8,
    /// DenySubrace, one bit per subrace.
    pub deny_subrace: u32,
}

/// What CanEquipItem and its checks read and send. Creatures and items are the world's ids
/// (the game's pointers in the runtime adapter); 0 is no item.
pub trait EquipRules {
    /// The creature has stats; Err where the game would crash on none.
    fn has_stats(&self, creature: u32) -> Answer<()>;
    /// The stats' IsPC byte is 1.
    fn is_pc(&self, creature: u32) -> Answer<bool>;
    /// `CSWSCreatureStats::GetLevel(0)`.
    fn level(&self, creature: u32) -> Answer<u8>;
    /// The stats' alignment.
    fn alignment(&self, creature: u32) -> Answer<i16>;
    /// The class ids of the stats' class slots.
    fn class_ids(&self, creature: u32) -> Answer<Vec<u16>>;
    fn race(&self, creature: u32) -> Answer<u16>;
    fn subrace(&self, creature: u32) -> Answer<u8>;
    /// The base ability score the attribute limitation reads for its subtype 0..=5 (STR, DEX
    /// CON, INT, WIS, CHA): the game reads CON for INT, kept by the implementation.
    fn base_score(&self, creature: u32, subtype: usize) -> Answer<u8>;
    /// `CSWSCreatureStats::HasFeat`.
    fn has_feat(&self, creature: u32, feat: u16) -> Answer<bool>;
    /// `GetFeatRemainingUses`.
    fn feat_uses_remaining(&self, creature: u32, feat: u16) -> Answer<u8>;
    /// What the creature's dispatch table slot 0x88 answers to the gender limitation: GetFirstName, so
    /// the low byte of the first name's address (a game bug; the gender would be GetGender).
    /// Err where the slot isn't GetFirstName.
    fn gender_byte(&self, creature: u32) -> Answer<u32>;
    /// The creature's tag, empty for none.
    fn creature_tag(&self, creature: u32) -> Answer<Vec<u8>>;
    /// The player's own creature: the PC limitation's subtype 0.
    fn is_players_own(&self, creature: u32) -> bool;
    /// IPRP_PC.2da's ExpectedTag for a row.
    fn iprp_pc_tag(&self, subtype: u16) -> Answer<Vec<u8>>;
    /// IPRP_ATTRIBCOST.2da's Value at a cost value: Some(value), or None for a cell that
    /// leaves the previous value as it was.
    fn attribute_cost(&self, cost: u16) -> Answer<Option<i32>>;
    /// `_stricmp(a, b) == 0` (Err once the C locale was changed).
    fn tags_equal(&self, a: &[u8], b: &[u8]) -> Answer<bool> {
        Ok(a.eq_ignore_ascii_case(b))
    }
    /// The server info's "items have a minimum level" flag.
    fn items_have_levels(&self) -> Answer<bool>;

    /// The item's base item id.
    fn item_base_id(&self, item: u32) -> Answer<i32>;
    /// The base item row: Ok(None) for an id the table lacks (the game's null entry), Err
    /// without rules.
    fn base(&self, id: i32) -> Answer<Option<EquipBase>>;
    /// The item's flags.
    fn item_flags(&self, item: u32) -> u32;
    /// `CSWSItem::GetMinEquipLevel`.
    fn min_equip_level(&self, item: u32) -> Answer<u8>;
    /// A live property (no upgrade slot needed, or the slot's upgrade fitted), active or
    /// passive, of this type (and subtype, unless 0).
    fn has_property(&self, item: u32, kind: u16, subtype: u16) -> bool;
    /// The live passive properties of a type: (subtype, cost value), in list order.
    fn passive(&self, item: u32, kind: u16) -> Vec<(u16, u16)>;
    /// `CSWInventory::GetItemInSlot(mask)`: the item there. Err where the creature has no
    /// inventory.
    fn slot_item(&self, creature: u32, mask: u32) -> Answer<Option<u32>>;
    /// SendFeedbackMessage(message) to the creature.
    fn feedback(&mut self, creature: u32, message: u32);

    /// What `can_use_item` also reads (the equip rules above don't): the creature's size
    /// and its current and maximum hit points.
    fn creature_size(&self, _creature: u32) -> Answer<i32> {
        Err(Left)
    }
    fn hit_points(&self, _creature: u32) -> Answer<(i16, i16)> {
        Err(Left)
    }
}

/// The slot bits: hands, and the second weapon set.
pub const SLOT_RIGHT: u32 = 0x10;
pub const SLOT_LEFT: u32 = 0x20;
pub const SLOT_RIGHT2: u32 = 0x4_0000;
pub const SLOT_LEFT2: u32 = 0x8_0000;
/// A feat that waives proficiency and use limitations (alignment, class, feat).
const FEAT_WAIVES_LIMITS: u16 = 0x5d;
/// Item property types: use limitations, and a CastSpell subtype that lifts DroidOrHuman.
pub const IP_CAST_SPELL: u16 = 10;
const IP_LIMIT_ALIGNMENT: u16 = 0x2b;
const IP_LIMIT_CLASS: u16 = 0x2c;
const IP_LIMIT_RACE: u16 = 0x2d;
const IP_LIMIT_FEAT: u16 = 0x39;
const IP_LIMIT_GENDER: u16 = 0x3c;
const IP_LIMIT_SUBRACE: u16 = 0x3d;
const IP_LIMIT_PC: u16 = 0x3e;
const IP_LIMIT_ATTRIBUTE: u16 = 0x45;
const CAST_SPELL_ANY_RACE: u16 = 0x81;
const RACE_HUMAN: u16 = 6;
const RACE_DROID: u16 = 5;
/// Base items Bao-Dur (tag "baodur") can't equip (his arm).
const BAODUR_DENIED: [i32; 8] = [0x23, 0x24, 0x25, 0x61, 0x62, 0x63, 0x64, 0x66];
/// An item flagged not equippable.
pub const FLAG_NOT_EQUIPPABLE: u32 = 1 << 6;
/// Feedback messages.
pub const FEEDBACK_LEVEL: u32 = 0x62;
pub const FEEDBACK_ALIGNMENT: u32 = 0xcf;
pub const FEEDBACK_CLASS: u32 = 0xd0;
pub const FEEDBACK_RACE: u32 = 0xd1;
pub const FEEDBACK_FEAT: u32 = 0x6b;
pub const FEEDBACK_GENDER: u32 = 0xe5;
pub const FEEDBACK_PC: u32 = 0xe6;
pub const FEEDBACK_ATTRIBUTE: u32 = 0xe8;
pub const FEEDBACK_BAODUR: u32 = 0xeb;
pub const FEEDBACK_NOT_PROFICIENT: u32 = 0x77;
pub const FEEDBACK_SLOT_TAKEN: u32 = 0x7b;

/// The base item row of an item: Ok(None) for the game's null entry.
fn base_of<E: EquipRules + ?Sized>(w: &E, item: u32) -> Answer<Option<EquipBase>> {
    w.base(w.item_base_id(item)?)
}

/// The base item row of an item where the game reads through a null entry (Err then).
fn base_need<E: EquipRules + ?Sized>(w: &E, item: u32) -> Answer<EquipBase> {
    base_of(w, item)?.ok_or(Left)
}

pub fn two_handed(base: &EquipBase) -> bool {
    matches!(base.wield, 3 | 5 | 6)
}

/// One-handed (wield 1, 2, 4).
pub fn one_handed(base: &EquipBase) -> bool {
    matches!(base.wield, 1 | 2 | 4)
}

/// : the base item's required feat at a byte index, 0xffff past the count.
pub fn required_feat(base: &EquipBase, index: u8) -> u16 {
    base.required_feats.get(index as usize).copied().unwrap_or(0xffff)
}

/// : 0 (a class limitation override that never applies).
pub fn class_override() -> u32 {
    0
}

/// : proficiency: a base item that fits no slot is refused; feat 0x5d waives
/// the rest; otherwise every required feat of the base item.
pub fn proficient<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32) -> Answer<bool> {
    let base = base_need(w, item)?;
    if base.slots == 0 {
        return Ok(false);
    }
    w.has_stats(creature)?;
    if w.has_feat(creature, FEAT_WAIVES_LIMITS)? {
        return Ok(true);
    }
    for &feat in &base.required_feats {
        if !w.has_feat(creature, feat)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// : UseLimitationAlignmentGroup (0x2b): with none, or feat 0x5d, allowed
/// otherwise a property whose subtype the alignment fits: 0 any, 1 neutral (41-59), 2 light
/// (60+), 3 dark (up to 40), 4 exactly 0, 5 exactly 100.
pub fn alignment_allowed<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32) -> Answer<bool> {
    if !w.has_property(item, IP_LIMIT_ALIGNMENT, 0) {
        return Ok(true);
    }
    w.has_stats(creature)?;
    if w.has_feat(creature, FEAT_WAIVES_LIMITS)? {
        return Ok(true);
    }
    let a = w.alignment(creature)? as i32;
    Ok(w.passive(item, IP_LIMIT_ALIGNMENT).into_iter().any(|(subtype, _)| match subtype {
        0 => true,
        1 => a < 60 && a > 40,
        2 => a >= 60,
        3 => a <= 40,
        4 => a == 0,
        5 => a == 100,
        _ => false,
    }))
}

/// : UseLimitationClass (0x2c): with none, or feat 0x5d, allowed; otherwise a
/// property whose subtype is one of the creature's classes.
pub fn class_allowed<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32) -> Answer<bool> {
    if !w.has_property(item, IP_LIMIT_CLASS, 0) {
        return Ok(true);
    }
    w.has_stats(creature)?;
    if w.has_feat(creature, FEAT_WAIVES_LIMITS)? {
        return Ok(true);
    }
    let classes = w.class_ids(creature)?;
    Ok(w.passive(item, IP_LIMIT_CLASS).into_iter().any(|(subtype, _)| classes.contains(&subtype)))
}

/// : race. The base item's DroidOrHuman (1 humans, 2 droids, other
/// non-zero: nobody) unless the item has a CastSpell property of subtype 0x81 - a mismatch is
/// refused when `strict`, allowed otherwise (without the subrace and property checks); the base
/// item's DenySubrace bit for the subrace; then with UseLimitationRacial (0x2d) or
/// UseLimitationSubrace (0x3d) properties, one must match (the subrace one never for droids).
pub fn race_allowed<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32, strict: bool) -> Answer<bool> {
    let any_race = w.has_property(item, IP_CAST_SPELL, 0) && w.has_property(item, IP_CAST_SPELL, CAST_SPELL_ANY_RACE);
    let base = base_need(w, item)?;
    w.has_stats(creature)?;
    let race = w.race(creature)?;
    let wanted = match base.droid_or_human {
        0 => None,
        _ if any_race => None,
        1 => Some(RACE_HUMAN),
        2 => Some(RACE_DROID),
        _ => return Ok(false),
    };
    if wanted.is_some_and(|wanted| wanted != race) {
        return Ok(!strict);
    }
    let subrace = w.subrace(creature)?;
    if base.deny_subrace & 1u32.wrapping_shl(subrace as u32) != 0 {
        return Ok(false);
    }
    if !w.has_property(item, IP_LIMIT_RACE, 0) && !w.has_property(item, IP_LIMIT_SUBRACE, 0) {
        return Ok(true);
    }
    // (The game walks the passive list once, in order; the two types are independent tests.)
    Ok(w.passive(item, IP_LIMIT_RACE).iter().any(|&(subtype, _)| race == subtype) || (race != RACE_DROID && w.passive(item, IP_LIMIT_SUBRACE).iter().any(|&(subtype, _)| subrace as u16 == subtype)))
}

/// : Use_Limitation_Feat (0x39): with none, or feat 0x5d, allowed; otherwise
/// every such property's feat must have uses left (GetFeatRemainingUses above 0).
pub fn feat_allowed<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32) -> Answer<bool> {
    if !w.has_property(item, IP_LIMIT_FEAT, 0) {
        return Ok(true);
    }
    w.has_stats(creature)?;
    if w.has_feat(creature, FEAT_WAIVES_LIMITS)? {
        return Ok(true);
    }
    for (feat, _) in w.passive(item, IP_LIMIT_FEAT) {
        if w.feat_uses_remaining(creature, feat)? == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// : UseLimitationGender (0x3c): each property's subtype against what the
/// creature's dispatch table slot 0x88 answers - GetFirstName, so the low byte of its name's address (a
/// game bug; the gender would be GetGender). A mismatch passes only for subtype 0 or 1 when that
/// byte is 2.
pub fn gender_allowed<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32) -> Answer<bool> {
    if !w.has_property(item, IP_LIMIT_GENDER, 0) {
        return Ok(true);
    }
    let limits = w.passive(item, IP_LIMIT_GENDER);
    if limits.is_empty() {
        return Ok(true);
    }
    let v = w.gender_byte(creature)?;
    for (subtype, _) in limits {
        let subtype = subtype as u32;
        if subtype != v && !(matches!(subtype, 0 | 1) && v == 2) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// : UseLimitationPC (0x3e): with no such passive property, allowed
/// otherwise one must name the creature: subtype 0 the player's own creature, others
/// IPRP_PC.2da's ExpectedTag for that row against its tag (_stricmp).
pub fn pc_allowed<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32) -> Answer<bool> {
    if !w.has_property(item, IP_LIMIT_PC, 0) {
        return Ok(true);
    }
    let limits = w.passive(item, IP_LIMIT_PC);
    if limits.is_empty() {
        return Ok(true);
    }
    let tag = w.creature_tag(creature)?;
    let mut allowed = false;
    for (subtype, _) in limits {
        if subtype == 0 {
            allowed |= w.is_players_own(creature);
            continue;
        }
        let expected = w.iprp_pc_tag(subtype)?;
        allowed |= w.tags_equal(&expected, &tag)?;
    }
    Ok(allowed)
}

/// : UseLimitationAttribute (0x45): each property's IPRP_ATTRIBCOST Value
/// (by its cost value) against the base ability score its subtype names (INT reads CON, as the
/// game does); below it, refused. A subtype past 5, or a cell that leaves the value as it was
/// keeps the previous one: with none yet, left to the game.
pub fn attribute_allowed<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32) -> Answer<bool> {
    if !w.has_property(item, IP_LIMIT_ATTRIBUTE, 0) {
        return Ok(true);
    }
    let limits = w.passive(item, IP_LIMIT_ATTRIBUTE);
    if limits.is_empty() {
        return Ok(true);
    }
    w.has_stats(creature)?;
    let (mut score, mut required): (Option<i32>, Option<i32>) = (None, None);
    for (subtype, cost) in limits {
        required = w.attribute_cost(cost)?.or(required);
        if subtype < 6 {
            score = Some(w.base_score(creature, subtype as usize)? as i32);
        }
        if score.ok_or(Left)? < required.ok_or(Left)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// : Bao-Dur (tag "baodur", any case) can't equip base items 0x23-0x25
/// 0x61-0x64 and 0x66.
pub fn baodur_allowed<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32) -> Answer<bool> {
    let tag = w.creature_tag(creature)?;
    let is_baodur = !tag.is_empty() && w.tags_equal(&tag, b"baodur")?;
    Ok(!is_baodur || !BAODUR_DENIED.contains(&w.item_base_id(item)?))
}

/// The two-slot rule for hands and
/// the second weapon set: 1 the slot is free (a free
/// left asked for with both free moves to the right), 2 an item there must come off first, 3/4 a
/// two-handed item or a mismatched pair (both come off); a slot moved to the right one is
/// written back into `slot`; 0 for another slot, no item, or only the left one held.
fn pair_slot<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32, slot: &mut u32, right_slot: u32, left_slot: u32, both: u32) -> Answer<u32> {
    if *slot != right_slot && *slot != left_slot {
        return Ok(0);
    }
    let right = w.slot_item(creature, right_slot)?;
    let left = w.slot_item(creature, left_slot)?;
    let rb = match right {
        Some(r) => base_of(w, r)?,
        None => None,
    };
    if item == 0 {
        return Ok(0);
    }
    let ib = base_of(w, item)?;
    let asked = *slot;
    // The game reads through null base items (and crashes): left to it.
    let ranged = |b: &Option<EquipBase>| -> Answer<bool> { b.as_ref().map(|b| b.ranged > 0).ok_or(Left) };
    match (right.is_some(), left.is_some()) {
        (false, false) => {
            if asked == left_slot {
                *slot = right_slot;
            }
            Ok(1)
        }
        (true, false) => {
            let ib = ib.as_ref().ok_or(Left)?;
            if two_handed(ib) {
                *slot = right_slot;
                return Ok(both);
            }
            let rb_ranged = ranged(&rb)?;
            if rb_ranged == (ib.ranged > 0) {
                // (one_handed reads the right hand's base item: null reads through it.)
                if one_handed(rb.as_ref().ok_or(Left)?) {
                    return Ok(if asked == left_slot { 1 } else { 2 });
                }
                *slot = right_slot;
                return Ok(2);
            }
            *slot = right_slot;
            Ok(2)
        }
        (true, true) => {
            let ib = ib.as_ref().ok_or(Left)?;
            if two_handed(ib) {
                *slot = right_slot;
                return Ok(both);
            }
            if ranged(&rb)? == (ib.ranged > 0) {
                return Ok(2);
            }
            *slot = right_slot;
            Ok(both)
        }
        (false, true) => Ok(0),
    }
}

/// : the hands.
pub fn hands_slot<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32, slot: &mut u32) -> Answer<u32> {
    pair_slot(w, creature, item, slot, SLOT_RIGHT, SLOT_LEFT, 3)
}

/// : the second weapon set's slots.
pub fn weapon_set2_slot<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32, slot: &mut u32) -> Answer<u32> {
    pair_slot(w, creature, item, slot, SLOT_RIGHT2, SLOT_LEFT2, 4)
}

/// : any other slot: not proficient, 0 (feedback
/// 0x77); an item there, 2 (feedback 0x7b); else 1. Feedback only when both flags are 1.
pub fn other_slot<E: EquipRules + ?Sized>(w: &mut E, creature: u32, item: u32, slot: u32, player: bool, feedback: bool) -> Answer<u32> {
    let tell = player && feedback;
    if !proficient(w, creature, item)? {
        if tell {
            w.feedback(creature, FEEDBACK_NOT_PROFICIENT);
        }
        return Ok(0);
    }
    if w.slot_item(creature, slot)?.is_some() {
        if tell {
            w.feedback(creature, FEEDBACK_SLOT_TAKEN);
        }
        return Ok(2);
    }
    Ok(1)
}

/// : 0 refused, 1 fits, 2
/// the slot's item comes off, 3/4 both hands' (or the second set's) items come off. `slot` is
/// left as the check leaves it (it may move a weapon to the right hand).
/// - a PC (with `player` and not `any_level`) below the item's minimum level while the server
/// enforces it: refused (feedback 0x62)
/// - an item flagged not equippable, or not proficient: refused
/// - the use limitations, each refused with its feedback (alignment 0xcf, class 0xd0, race 0xd1
/// feat 0x6b, gender 0xe5, PC 0xe6, attribute 0xe8, Bao-Dur 0xeb) when `player` and `feedback`
/// are both set
/// - the slot rule (hands, the second weapon set, others), then the base item's EquipableSlots
/// must have the slot (a second-set slot counts as the hand on its side).
pub fn can_equip_item<E: EquipRules + ?Sized>(w: &mut E, creature: u32, item: u32, slot: &mut u32, player: bool, any_level: bool, feedback: bool) -> Answer<u32> {
    w.has_stats(creature)?;
    if player && w.is_pc(creature)? && !any_level {
        let level = w.level(creature)?;
        if level < w.min_equip_level(item)? && w.items_have_levels()? {
            if feedback {
                w.feedback(creature, FEEDBACK_LEVEL);
            }
            return Ok(0);
        }
    }
    if w.item_flags(item) & FLAG_NOT_EQUIPPABLE != 0 {
        return Ok(0);
    }
    if !proficient(w, creature, item)? {
        return Ok(0);
    }
    type Limit<E> = fn(&E, u32, u32) -> Answer<bool>;
    let limits: [(Limit<E>, u32); 8] = [
        (alignment_allowed::<E>, FEEDBACK_ALIGNMENT),
        (class_allowed::<E>, FEEDBACK_CLASS),
        (|w, c, i| race_allowed(w, c, i, true), FEEDBACK_RACE),
        (feat_allowed::<E>, FEEDBACK_FEAT),
        (gender_allowed::<E>, FEEDBACK_GENDER),
        (pc_allowed::<E>, FEEDBACK_PC),
        (attribute_allowed::<E>, FEEDBACK_ATTRIBUTE),
        (baodur_allowed::<E>, FEEDBACK_BAODUR),
    ];
    for (check, message) in limits {
        if !check(w, creature, item)? {
            if player && feedback {
                w.feedback(creature, message);
            }
            return Ok(0);
        }
    }
    let asked = *slot;
    let answer = match asked {
        SLOT_RIGHT | SLOT_LEFT => hands_slot(w, creature, item, slot)?,
        SLOT_RIGHT2 | SLOT_LEFT2 => weapon_set2_slot(w, creature, item, slot)?,
        _ => other_slot(w, creature, item, asked, player, feedback)?,
    };
    // The slot the sub-check left (it may have moved it to the right one).
    let tested = match *slot {
        SLOT_RIGHT2 => *slot | SLOT_RIGHT,
        SLOT_LEFT2 => *slot | SLOT_LEFT,
        now => now,
    };
    let base = base_of(w, item)?;
    let fits = base.is_some_and(|b| b.slots & tested != 0);
    Ok(if fits { answer & 0xff } else { 0 })
}

/// (`this` the creature): whether the creature may use the item
/// (the inventory screen's activatable test and the item uses ask it): the alignment and class
/// limitations; the race one (`strict`: a mismatch refuses); medical supplies (item types 0x2d
/// and 0x1a) refused to a creature at full hit points when `strict`; then feat, gender, PC
/// attribute and Bao-Dur's arm; a player character below the item's minimum level while the
/// server enforces it; a weapon (a wield other than 8, a weapon type) more than one size above
/// the creature's; and proficiency with the first of the base item's slots (bits 0-19).
pub fn can_use_item<E: EquipRules + ?Sized>(w: &E, creature: u32, item: u32, strict: bool) -> Answer<bool> {
    if item == 0 {
        return Ok(false);
    }
    let mut ok = alignment_allowed(w, creature, item)?;
    if ok && !class_allowed(w, creature, item)? {
        ok = false;
    }
    if ok {
        if !race_allowed(w, creature, item, strict)? {
            ok = false;
        } else if strict && matches!(base_need(w, item)?.item_type, 0x2d | 0x1a) {
            let (current, maximum) = w.hit_points(creature)?;
            if current == maximum {
                ok = false;
            }
        }
    }
    for check in [feat_allowed::<E>, gender_allowed::<E>, pc_allowed::<E>, attribute_allowed::<E>, baodur_allowed::<E>] {
        if ok && !check(w, creature, item)? {
            ok = false;
        }
    }
    if w.is_pc(creature)? && w.level(creature)? < w.min_equip_level(item)? && w.items_have_levels()? {
        ok = false;
    }
    if ok {
        let base = base_of(w, item)?;
        if let Some(base) = &base
            && base.wield != 8
            && base.weapon_type != 0
            && base.weapon_size as i32 - w.creature_size(creature)? > 1
        {
            ok = false;
        }
        let slots = base.map_or(0, |b| b.slots);
        if let Some(bit) = (0..0x14).map(|b| 1u32 << b).find(|bit| slots & bit != 0)
            && !proficient(w, creature, item)?
        {
            let _ = bit;
            ok = false;
        }
    }
    Ok(ok)
}
