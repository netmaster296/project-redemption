//! The item casts: a creature using an item's cast-spell property
//! (a medpac, a stim, a grenade, a shield, a mine's power) from the AI's talents, the GUI or the
//! combat round, and the combat action's other hand-ons:
//!
//! The cast action itself, AIActionItemCastSpell, is tsl-actions'
//! `item_cast.rs` (standalone with the interaction handlers; the runtime `interact` shadows and replaces
//! it).
//!
//! Over [`ItemCastWorld`], stated with object ids so an adapter over game memory needs nothing
//! of tsl-combat's other traits: what the functions read, and the calls they hand on in the
//! game's order (the queue's AddAction / AddActionToFront and the moves, the round's actions
//! ClearAllActions, ActionManager, the client party bar's message). Every method is Left by
//! default.

use crate::cast::SpellInfo;
use crate::heads::{ActionParam, MoveToFront, dot, sub};
use crate::{Answer, Left, RoundActionData, ROUND_ACTION_WORDS};

pub const INVALID: u32 = 0x7f00_0000;
/// AddAction's group arguments: a new group, the current one.
pub const GROUP_NEW: u16 = 0xffff;
pub const GROUP_CURRENT: u16 = 0xfffe;

/// The action kinds these functions queue.
pub mod kind {
    pub const CHECK_MOVE_TO_OBJECT_RADIUS: u32 = 0x11;
    pub const CHECK_MOVE_TO_POINT_RADIUS: u32 = 0x12;
    pub const CHANGE_FACING_OBJECT: u32 = 0x13;
    pub const ITEM_CAST_SPELL: u32 = 0x2e;
    pub const CHANGE_FACING_POINT: u32 = 0x31;
    pub const COMBAT: u32 = 0x3f;
    /// two (mode 0 from the client or the round, mode 1).
    pub const RETARGET: u32 = 0x44;
    pub const RETARGET_1: u32 = 0x45;
    pub const SWITCH_WEAPONS: u32 = 0x47;
    /// The attack action UseItem asks for (GetNodeById(0xc)).
    pub const ATTACK: u32 = 0xc;
}

/// The round's action kinds made here: an item cast, a re-target
/// and a weapon switch.
pub const ROUND_ITEM_CAST: u8 = 10;
pub const ROUND_RETARGET: u8 = 0xd;
pub const ROUND_WEAPON_SWITCH: u8 = 0xe;

/// The client party bar's "moving to" message (CSWPartyMemberData::SetCombatMessage).
pub const PARTY_MESSAGE_APPROACHING: u32 = 0xa5ed;
/// An item property's types UseItem tells apart: a cast spell (10), a skill's use (0x25:
/// UseSkill 6) and a trap kit.
pub const PROPERTY_CAST_SPELL: u16 = 10;
pub const PROPERTY_USE_SKILL: u16 = 0x25;
pub const PROPERTY_TRAP: u16 = 0x2e;
/// The base item type of a launcher ('0'), and the one that sets no tutorial flag
/// (0x14).
pub const ITEM_TYPE_LAUNCHER: u8 = 0x30;
pub const ITEM_TYPE_DEVICE: u8 = 0x14;
/// UseItem's answer for a target its creature can't hear or see.
pub const UNSEEN: u32 = 2;
/// The script event UseItem signals to the area for the party table's tutorial flags (type
/// 0xb, integer 0 = 0xfa1), as AI event 10 at once.
pub const TUTORIAL_EVENT: u16 = 0xb;
pub const TUTORIAL_INTEGER: i32 = 0xfa1;

/// What the functions read of an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectFacts {
    /// AsSWSCreature answers.
    pub creature: bool,
    /// CSWSObject::GetArea's area id; None: in no area.
    pub area: Option<u32>,
    pub position: [f32; 3],
}

/// What the functions read of the creature itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreatureFacts {
    pub id: u32,
    /// : takes commands.
    pub commandable: bool,
    /// : in combat.
    pub in_combat: u32,
    /// : a party member.
    pub party: bool,
    pub position: [f32; 3],
    /// GetArea's area id; None in no area.
    pub area: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemFacts {
    pub base_type: u8,
    pub upgrades: u32,
}

/// An active property (CSWSItem::GetActiveProperty, 0x1c bytes): its type (+0), subtype (+2
/// a cast spell's spells.2da row), cost value (+6), Useable and the upgrade slot it needs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PropertyFacts {
    pub kind: u16,
    pub subtype: u16,
    pub cost_value: u16,
    pub useable: u8,
    pub upgrade_type: u8,
}

impl PropertyFacts {
    /// The upgrade gate the item lookups and UseItem test: no slot needed, or the item has it.
    pub fn upgrade_allows(&self, item: &ItemFacts) -> bool {
        self.upgrade_type == 0xff || (1u32 << (self.upgrade_type & 0x1f)) & item.upgrades != 0
    }
}

/// What the item casts read and hand on (Left by default). `c` is the acting creature's object
/// id.
pub trait ItemCastWorld {
    // --- reads ---------------------------------------------------------------------------------
    /// The creature's own fields (Left for an object that isn't a creature).
    fn creature(&self, _c: u32) -> Answer<CreatureFacts> {
        Err(Left)
    }
    /// : the game object, None for none.
    fn object(&self, _id: u32) -> Answer<Option<ObjectFacts>> {
        Err(Left)
    }
    /// CSWSCreature::GetVisibleListElement(id)'s flags byte (+4); None: no entry.
    fn visible_flags(&self, _c: u32, _id: u32) -> Answer<Option<u8>> {
        Err(Left)
    }
    /// GetItemByGameObjectID: None for none.
    fn item(&self, _item: u32) -> Answer<Option<ItemFacts>> {
        Err(Left)
    }
    /// CSWSItem::GetActiveProperty(index): None for an index outside the list (signed).
    fn active_property(&self, _item: u32, _index: u32) -> Answer<Option<PropertyFacts>> {
        Err(Left)
    }
    /// test: the inventory's slot 0x100 or 0x80 holds an item of base item type
    /// 0x30 (a launcher).
    fn launcher_equipped(&self, _c: u32) -> Answer<bool> {
        Err(Left)
    }
    /// CSWSpellArray::GetSpell(id): None for no spell, else its Range letter (0 for an empty
    /// one).
    fn spell_range_letter(&self, _spell: u32) -> Answer<Option<u8>> {
        Err(Left)
    }
    /// CSWRules +4.. (P, T, S, M, L, W).
    fn spell_ranges(&self) -> Answer<[f32; 6]> {
        Err(Left)
    }
    /// The creature's personal space.
    fn personal_space(&self, _c: u32) -> Answer<f32> {
        Err(Left)
    }
    /// on the creature's round: its first action is due.
    fn round_has_due_action(&self, _c: u32) -> Answer<bool> {
        Err(Left)
    }
    /// CSWSObject::GetNodeById(kind) finds a node of the kind in the queue.
    fn has_node(&self, _c: u32, _kind: u32) -> Answer<bool> {
        Err(Left)
    }
    /// The queue's head is there.
    fn queue_empty(&self, _c: u32) -> Answer<bool> {
        Err(Left)
    }
    /// : the creature may use the item (tsl-items' `can_use_item`, not
    /// strict).
    fn can_use_item(&self, _c: u32, _item: u32) -> Answer<bool> {
        Err(Left)
    }
    /// CServerExoApp::GetPartyTable's (None: no party table).
    fn party_table_flags(&self) -> Answer<Option<u32>> {
        Err(Left)
    }
    fn round_duration_base(&self) -> Answer<i32> {
        Err(Left)
    }

    // --- writes and hand-ons, in the game's order ----------------------------------------------
    fn set_field(&mut self, _c: u32, _offset: u16, _value: u32) -> Answer<()> {
        Err(Left)
    }
    /// The round's action, after the round's creature's took
    /// `target` when it was OBJECT_INVALID (`second_target`: does that; the other
    /// two don't).
    fn add_round_action(&mut self, _c: u32, _action: RoundActionData, _second_target: Option<u32>) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::ActionManager(n).
    fn action_manager(&mut self, _c: u32, _n: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSObject::AddAction (`front` false) or AddActionToFront.
    fn add_action(&mut self, _c: u32, _front: bool, _kind: u32, _group: u16, _params: &[ActionParam]) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::AddMoveToPointAction (`front` false) or AddMoveToPointActionToFront.
    fn add_move(&mut self, _c: u32, _front: bool, _mv: &MoveToFront) -> Answer<()> {
        Err(Left)
    }
    /// CSWPartyMemberData::SetCombatMessage(strref) on the client party's entry (nothing when
    /// CSWParty::GetIndex finds none).
    fn party_combat_message(&mut self, _c: u32, _strref: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSObject::ClearAllActions(flag).
    fn clear_all_actions(&mut self, _c: u32, _flag: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::ComputeAIState.
    fn compute_ai_state(&mut self, _c: u32) -> Answer<()> {
        Err(Left)
    }
    /// : the creature's combat state against the id.
    fn combat_state(&mut self, _c: u32, _id: u32) -> Answer<()> {
        Err(Left)
    }
    /// UseSkill(skill, sub, target, location, area, item, property): its answer.
    #[allow(clippy::too_many_arguments)]
    fn use_skill(&mut self, _c: u32, _skill: u32, _sub: u32, _target: u32, _location: [u32; 3], _area: u32, _item: u32, _property: u32) -> Answer<u32> {
        Err(Left)
    }
    /// : a trap kit's mine set: its answer.
    fn set_trap(&mut self, _c: u32, _item: u32, _target: u32, _location: [u32; 3], _area: u32) -> Answer<u32> {
        Err(Left)
    }
    /// The party table's written (the tutorial flag UseItem raises).
    fn set_party_table_tutorial(&mut self, _value: u32) -> Answer<()> {
        Err(Left)
    }
    /// A script event of `kind` with integer 0 = `integer` to the area from the area, at once
    /// (AddEventDeltaTime(0, 0, area, area, 10, event)).
    fn signal_area_event(&mut self, _area: u32, _kind: u16, _integer: i32) -> Answer<()> {
        Err(Left)
    }
}


/// : with a launcher equipped (slot 0x100, else 0x80, of base item type 0x30)
/// a grenade's spell becomes the launcher's (0x57..0x5f -> 0xf6..0xfe, 0xba -> 0xff, 0xbb ->
/// 0x100: the jump table at by the bytes at ); anything else is kept.
pub fn launcher_spell(row: u32, launcher: bool) -> u32 {
    if !launcher {
        return row;
    }
    match row {
        0x57..=0x5f => row - 0x57 + 0xf6,
        0xba => 0xff,
        0xbb => 0x100,
        _ => row,
    }
}

// --- the round's actions --------------------------------------------------------------------------

pub fn cleared_round_action() -> [u32; ROUND_ACTION_WORDS] {
    let mut w = [0u32; ROUND_ACTION_WORDS];
    w[0x14 / 4] = INVALID;
    w[0x18 / 4] = 1;
    w[0x20 / 4] = INVALID;
    w[0x44 / 4] = INVALID;
    w[0x64 / 4] = INVALID;
    w[0x7c / 4] = 4;
    w
}

/// The named fields of a round action read back from its words.
fn named(kind: u8, words: [u32; ROUND_ACTION_WORDS]) -> RoundActionData {
    RoundActionData {
        due: words[0] as i32,
        animation: words[1] as u16,
        duration: words[2] as i32,
        flag_c: words[3],
        kind,
        target: words[5],
        flag_18: words[6],
        spell: words[9],
        feat: words[0x5c / 4],
        extra: None,
        param_84: words[0x84 / 4],
        cast: None,
        raw: Some(Box::new(words)),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemCastArgs {
    pub item: u32,
    pub property: u32,
    pub sub: u32,
    pub point: [u32; 3],
    pub target: u32,
    pub arg_84: u32,
    pub area_target: u32,
    pub front: u32,
    pub from_round: u32,
}

impl ItemCastArgs {
    fn point(&self) -> [f32; 3] {
        self.point.map(f32::from_bits)
    }
}

pub fn item_cast_round_action(a: &ItemCastArgs) -> RoundActionData {
    let mut w = cleared_round_action();
    w[0x10 / 4] = ROUND_ITEM_CAST as u32;
    w[0x84 / 4] = a.arg_84;
    w[0x64 / 4] = a.item;
    w[0x68 / 4] = a.property;
    w[0x6c / 4] = a.sub;
    w[0x38 / 4] = a.point[0];
    w[0x3c / 4] = a.point[1];
    w[0x40 / 4] = a.point[2];
    w[0x44 / 4] = a.target;
    w[0x48 / 4] = a.area_target;
    named(ROUND_ITEM_CAST, w)
}

pub fn retarget_round_action(mode: u32, target: u32, p3: u32, duration_base: i32) -> RoundActionData {
    let mut w = cleared_round_action();
    w[0x10 / 4] = ROUND_RETARGET as u32;
    w[0x84 / 4] = p3;
    w[1] = 0x2711;
    w[2] = duration_base.wrapping_add(3000) as u32;
    w[3] = mode;
    w[5] = target;
    named(ROUND_RETARGET, w)
}

/// : a round action of kind 0xe with a duration of 1000 and 0.
pub fn weapon_switch_round_action() -> RoundActionData {
    let mut w = cleared_round_action();
    w[0x10 / 4] = ROUND_WEAPON_SWITCH as u32;
    w[2] = 1000;
    w[0x54 / 4] = 0;
    named(ROUND_WEAPON_SWITCH, w)
}

// --- AddItemCastSpellActions ----------------------------------------------------------------------

pub fn range_of(letter: u8, ranges: &[f32; 6], own_space: f32, target_space: Option<f32>) -> f32 {
    let letter = if letter == b'P' { b'T' } else { letter };
    let mut range = match letter {
        b'T' => ranges[1],
        b'S' => ranges[2],
        b'M' => ranges[3],
        b'L' => ranges[4],
        b'W' => ranges[5],
        _ => 0.0,
    };
    range = crate::cast::plus_space(range, own_space);
    if let Some(theirs) = target_space {
        range = crate::cast::plus_space(range, theirs);
    }
    range
}

/// The visible-list refusal AddItemCastSpellActions shares with AddCastSpellActions: no entry,
/// the listen field (bits 2-3) 1, or invisible (bit 4) and not seen (bit 0).
fn unseen(flags: Option<u8>) -> bool {
    match flags {
        None => true,
        Some(f) => f >> 2 & 3 == 1 || (f >> 4 & 1 == 1 && f & 1 == 0),
    }
}

/// The cast node's parameters (AddAction(0x2e, ...)): the item, the property, sub, the target,
/// the point (the one passed, not the target's position).
fn cast_params(a: &ItemCastArgs) -> [ActionParam; 7] {
    let p = a.point();
    [ActionParam::Object(a.item), ActionParam::Int(a.property), ActionParam::Int(a.sub), ActionParam::Object(a.target), ActionParam::Float(p[0]), ActionParam::Float(p[1]), ActionParam::Float(p[2])]
}

/// 0x11 (target, run 1, range, range, 1, 0, 1).
fn check_object(target: u32, range: f32) -> [ActionParam; 7] {
    [ActionParam::Object(target), ActionParam::Int(1), ActionParam::Float(range), ActionParam::Float(range), ActionParam::Int(1), ActionParam::Int(0), ActionParam::Int(1)]
}

/// 0x12 (x, y, z, area, target, run 1, range, 1).
fn check_point(point: [f32; 3], area: u32, target: u32, range: f32) -> [ActionParam; 8] {
    [ActionParam::Float(point[0]), ActionParam::Float(point[1]), ActionParam::Float(point[2]), ActionParam::Object(area), ActionParam::Object(target), ActionParam::Int(1), ActionParam::Float(range), ActionParam::Int(1)]
}

fn face_point(point: [f32; 3]) -> [ActionParam; 3] {
    point.map(ActionParam::Float)
}

/// CSWSCreature::AddItemCastSpellActions.
///
/// From a script or the GUI (`from_round` 0, UseItem): the round's item cast action
/// ActionManager(4) for a creature out of combat whose round **has** an action
/// due (the opposite of AddCastSpellActions' test), and the combat action (0x3f) at the queue's
/// end when none is queued; answers 1.
pub fn add_item_cast_spell_actions<W: ItemCastWorld + ?Sized>(w: &mut W, c: u32, a: &ItemCastArgs) -> Answer<u32> {
    if a.from_round == 0 {
        w.add_round_action(c, item_cast_round_action(a), Some(a.target))?;
        if w.creature(c)?.in_combat == 0 && w.round_has_due_action(c)? {
            w.action_manager(c, 4)?;
        }
        if !w.has_node(c, kind::COMBAT)? {
            w.add_action(c, false, kind::COMBAT, GROUP_NEW, &[ActionParam::Int(1)])?;
        }
        return Ok(1);
    }
    w.set_field(c, 0x568, INVALID)?;
    w.set_field(c, 0x56c, INVALID)?;
    let own = w.creature(c)?;
    let node_point = a.point();
    let mut point = node_point;
    let mut target = None;
    if a.target != INVALID {
        let Some(o) = w.object(a.target)? else { return Ok(0) };
        if o.area != own.area {
            return Ok(0);
        }
        point = o.position;
        target = Some(o);
    }
    if target.is_some_and(|o| o.creature) && a.target != own.id && !own.party && unseen(w.visible_flags(c, a.target)?) {
        return Ok(0);
    }
    if w.item(a.item)?.is_none() {
        return Ok(0);
    }
    // No active property: the row is an uninitialized local (ebp-8) the game passes on.
    let property = w.active_property(a.item, a.property)?.ok_or(Left)?;
    let spell = launcher_spell(property.subtype as u32, w.launcher_equipped(c)?);
    let Some(letter) = w.spell_range_letter(spell)? else { return Ok(0) };
    let Some(area) = own.area else { return Ok(0) };
    if !own.commandable {
        return Ok(0);
    }
    let target_space = match target {
        Some(o) if o.creature => Some(w.personal_space(a.target)?),
        _ => None,
    };
    let range = range_of(letter, &w.spell_ranges()?, w.personal_space(c)?, target_space);
    let d = sub(point, own.position);
    let d2 = dot(d, d);
    let r2 = (range as f64 * range as f64) as f32;
    let far = r2 < d2;
    let mv = |group: u16| MoveToFront::new(group, point, area, a.target, 1, range, 0.0, 1);
    let cast = cast_params(a);
    if a.front == 0 {
        let mut group = GROUP_NEW;
        if far {
            w.add_move(c, false, &mv(group))?;
            group = GROUP_CURRENT;
        }
        if a.target != INVALID {
            w.add_action(c, false, kind::CHECK_MOVE_TO_OBJECT_RADIUS, group, &check_object(a.target, range))?;
            group = GROUP_CURRENT;
            w.add_action(c, false, kind::CHANGE_FACING_OBJECT, group, &[ActionParam::Object(a.target)])?;
        } else {
            w.add_action(c, false, kind::CHECK_MOVE_TO_POINT_RADIUS, group, &check_point(node_point, area, a.target, range))?;
            group = GROUP_CURRENT;
            w.add_action(c, false, kind::CHANGE_FACING_POINT, group, &face_point(node_point))?;
        }
        w.add_action(c, false, kind::ITEM_CAST_SPELL, group, &cast)?;
    } else {
        w.add_action(c, true, kind::ITEM_CAST_SPELL, GROUP_NEW, &cast)?;
        let group = GROUP_CURRENT;
        if a.target != INVALID {
            w.add_action(c, true, kind::CHANGE_FACING_OBJECT, group, &[ActionParam::Object(a.target)])?;
            w.add_action(c, true, kind::CHECK_MOVE_TO_OBJECT_RADIUS, group, &check_object(a.target, range))?;
        } else {
            w.add_action(c, true, kind::CHANGE_FACING_POINT, group, &face_point(node_point))?;
            w.add_action(c, true, kind::CHECK_MOVE_TO_POINT_RADIUS, group, &check_point(node_point, area, a.target, range))?;
        }
        if far {
            w.add_move(c, true, &mv(group))?;
            // `fcomp qword [0.25]; test ah, 0x41; jne`: above 0.25 (ordered) only.
            if own.party && d2 as f64 > 0.25 {
                w.party_combat_message(c, PARTY_MESSAGE_APPROACHING)?;
            }
        }
    }
    w.set_field(c, 0x568, if a.area_target == 0 { a.target } else { area })?;
    Ok(1)
}

// --- UseItem --------------------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn use_item<W: ItemCastWorld + ?Sized>(w: &mut W, c: u32, item: u32, property: u8, sub: u8, target: u32, location: [u32; 3], area: u32, flag: u32) -> Answer<u32> {
    let Some(facts) = w.item(item)? else { return Ok(0) };
    if !w.can_use_item(c, item)? {
        return Ok(0);
    }
    let Some(p) = w.active_property(item, property as u32)? else { return Ok(0) };
    let mut answer = 0;
    if p.upgrade_allows(&facts) && p.kind == PROPERTY_CAST_SPELL {
        if p.useable != 0 {
            if let Some(o) = w.object(target)?
                && o.creature
                && let Some(flags) = w.visible_flags(c, target)?
                && flags >> 2 & 3 == 1
            {
                return Ok(UNSEEN);
            }
            let own = w.creature(c)?;
            let front = own.in_combat != 0 && w.has_node(c, kind::ATTACK)?;
            let args = ItemCastArgs { item, property: property as u32, sub: sub as u32, point: location, target, arg_84: flag, area_target: (target == INVALID) as u32, front: front as u32, from_round: 0 };
            answer = add_item_cast_spell_actions(w, c, &args)?;
        }
    } else if p.kind == PROPERTY_USE_SKILL {
        answer = w.use_skill(c, 6, 0, target, location, area, item, property as u32)?;
    } else if p.kind == PROPERTY_TRAP {
        answer = w.set_trap(c, item, target, location, area)?;
    }
    let own = w.creature(c)?;
    if own.party {
        let mut set = false;
        let flags = w.party_table_flags()?;
        if let Some(f) = flags
            && f & 2 != 0
        {
            w.set_party_table_tutorial(2)?;
            set = true;
        }
        if !set
            && let Some(f) = flags
            && f & 0x80 != 0
            && facts.base_type != ITEM_TYPE_DEVICE
        {
            w.set_party_table_tutorial(0x80)?;
            set = true;
        }
        if set && let Some(area) = own.area {
            w.signal_area_event(area, TUTORIAL_EVENT, TUTORIAL_INTEGER)?;
        }
    }
    Ok(answer)
}


#[allow(clippy::too_many_arguments)]
pub fn retarget<W: ItemCastWorld + ?Sized>(w: &mut W, c: u32, mode: u32, target: u32, p3: u32, clear: u32, front: u32, not_from_round: u32) -> Answer<u32> {
    // (GetClientObjectByObjectId(own id) first: its answer is unused.)
    let own = w.creature(c)?;
    if !own.commandable {
        return Ok(0);
    }
    match mode {
        0 if not_from_round == 0 => {
            let base = w.round_duration_base()?;
            w.add_round_action(c, retarget_round_action(mode, target, p3, base), None)?;
            if own.in_combat == 0 {
                w.action_manager(c, 4)?;
            }
            if !w.has_node(c, kind::COMBAT)? {
                w.add_action(c, true, kind::COMBAT, GROUP_NEW, &[ActionParam::Int(1)])?;
            }
            Ok(1)
        }
        0 => {
            w.compute_ai_state(c)?;
            if !w.creature(c)?.commandable {
                return Ok(0);
            }
            if clear != 0 {
                w.clear_all_actions(c, 1)?;
            }
            w.add_action(c, front != 0, kind::RETARGET, GROUP_NEW, &[ActionParam::Object(target)])?;
            w.combat_state(c, own.id)?;
            Ok(1)
        }
        1 => {
            w.add_action(c, false, kind::RETARGET_1, GROUP_NEW, &[])?;
            Ok(1)
        }
        _ => Ok(1),
    }
}

pub fn weapon_switch<W: ItemCastWorld + ?Sized>(w: &mut W, c: u32, flag: u32) -> Answer<u32> {
    let own = w.creature(c)?;
    if !own.commandable {
        return Ok(0);
    }
    if flag == 0 {
        if own.in_combat != 1 && !w.round_has_due_action(c)? {
            w.action_manager(c, 4)?;
        }
        if !w.queue_empty(c)? {
            w.add_round_action(c, weapon_switch_round_action(), None)?;
            if !w.has_node(c, kind::COMBAT)? {
                w.add_action(c, false, kind::COMBAT, GROUP_NEW, &[ActionParam::Int(1)])?;
            }
            return Ok(1);
        }
    }
    w.clear_all_actions(c, 1)?;
    w.add_action(c, false, kind::SWITCH_WEAPONS, GROUP_NEW, &[])?;
    Ok(1)
}

// --- : a placeable's cast -------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaceableCastNode {
    pub spell: u32,
    pub unused: u32,
    pub target: u32,
    pub point: [u32; 3],
    pub flags: u32,
}

/// What a placeable's cast reads and hands on (Left by default).
pub trait PlaceableCastWorld {
    /// The object's virtual IsDead answers 1.
    fn dead(&self, _p: u32) -> Answer<bool> {
        Err(Left)
    }
    /// CSWSpellArray::GetSpell(id).
    fn spell_info(&self, _spell: u32) -> Answer<Option<SpellInfo>> {
        Err(Left)
    }
    /// The object's position and its area's id (None: in no area).
    fn position_and_area(&self, _p: u32) -> Answer<([f32; 3], Option<u32>)> {
        Err(Left)
    }
    fn object_position(&self, _id: u32) -> Answer<Option<[f32; 3]>> {
        Err(Left)
    }
    fn set_cast_field(&mut self, _p: u32, _offset: u16, _value: u32) -> Answer<()> {
        Err(Left)
    }
    /// The clients' cast visual, counted.
    fn cast_visual(&mut self, _p: u32, _spell: u32, _target: u32) -> Answer<()> {
        Err(Left)
    }
    /// Cast visual with resolved target point and projectile travel time.
    fn cast_visual_at(&mut self, p: u32, spell: u32, target: u32, _point: [f32; 3], _travel_ms: u32) -> Answer<()> {
        self.cast_visual(p, spell, target)
    }
    /// AI event 8 to the object from itself after `ms` (AddEventDeltaTime(0, ms, p, p, 8, data)).
    fn schedule_impact(&mut self, _p: u32, _ms: u32, _impact: crate::cast::Impact) -> Answer<()> {
        Err(Left)
    }
}

/// travel time over the vector to the target (cast.rs `travel_time`'s math).
pub fn travel_ms(spell: &SpellInfo, v: [f32; 3], path: u8) -> u32 {
    crate::cast::travel_ms(spell, v, path)
}

pub fn placeable_cast_spell<W: PlaceableCastWorld + ?Sized>(w: &mut W, p: u32, node: &PlaceableCastNode) -> Answer<u32> {
    use crate::cast::field;
    if w.dead(p)? {
        return Ok(3);
    }
    let fake = node.flags & 0x8000_0000 != 0;
    let path = node.flags as u8;
    let Some(spell) = w.spell_info(node.spell)? else { return Ok(3) };
    w.set_cast_field(p, field::SPELL.0, node.spell)?;
    w.set_cast_field(p, field::TARGET.0, node.target)?;
    w.set_cast_field(p, field::LOCATION_X.0, node.point[0])?;
    w.set_cast_field(p, field::LOCATION_Y.0, node.point[1])?;
    w.set_cast_field(p, field::LOCATION_Z.0, node.point[2])?;
    w.set_cast_field(p, field::IMPACT_SENT.0, 0)?;
    w.set_cast_field(p, field::COST.0, 0)?;
    let (at, area) = w.position_and_area(p)?;
    let point = node.point.map(f32::from_bits);
    let ms = if spell.proj == 0 {
        0
    } else {
        let v = if node.target == INVALID {
            sub(point, at)
        } else {
            match w.object_position(node.target)? {
                Some(to) => sub(to, at),
                None => [0.0; 3],
            }
        };
        travel_ms(&spell, v, path)
    };
    w.set_cast_field(p, field::TRAVEL_MS.0, ms)?;
    w.cast_visual_at(p, node.spell, node.target, point, ms)?;
    if !fake {
        let impact = crate::cast::Impact { spell: node.spell, caster: p, target: node.target, object: INVALID, position: point, script: spell.impact_script().to_vec(), area: area.unwrap_or(INVALID), cost: 0 };
        w.schedule_impact(p, ms, impact)?;
    }
    w.set_cast_field(p, field::IMPACT_SENT.0, 1)?;
    Ok(2)
}

#[cfg(test)]
mod tests;
