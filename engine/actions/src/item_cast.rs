//! CSWSCreature::AIActionItemCastSpell: a creature using an item's
//! cast-spell property (a medpac, a stim, a grenade, a mine's or a shield's power):
//! AddItemCastSpellActions' action, from UseItem and the combat AI.
//!
//! The node: the item (object 0), the property's index (int 1), an unused int (2), the target
//! (object 3), the point (floats 4-6); the handler adds its start time (7, 8: the day and time
//! of day, the count then 9) on its first run, and a wait (9: set, 10: the animation, 11: until
//! the count 0xc) when a 0xc item (a shield) has gone off.
//!
//! - the start time read or written; a party member's client party slot gets combat message
//! 0x1b2c7; = 3000
//! - a dead creature, or a party member below 1 hit point: animation 10000, the cast flag
//! cleared, the spell action off the round and the pending actions processed
//! failed
//! - a set wait plays its animation until its time (still running), then ends (done)
//! - a target that isn't there, a creature target dead or dying, an item or property that
//! isn't there, a spell that isn't: the cast ends (the pause-ready animation, the flag
//! cleared, the round's spell action and pending actions); failed
//! - the animation and its two times by the item's base item type (a 'B' or 'F' MODELTYPE
//! creature gets the throwing, injecting and shield animations; other models 0x2711): the
//! window the cast waits for (before it the creature checks its uses and animates; after it
//! the spell goes off once) and the action's whole length
//! - a round not yet started starts against the target (engaged and master 1 for a
//! thrown item, else the round's own answers), its timers set to the length; the cast flag
//! set
//! - until the length the action runs on; then the cast ends (done).

use tsl_walkmesh::Vec3;

use crate::interact::{Call, Checked, Decline, INVALID, Node, Outcome, RoundCall, dot, dying, sub};

/// The combat message a party member's client slot shows while it uses an item.
pub const COMBAT_MESSAGE: u32 = 0x1b2c7;
/// (a timer the cast sets to 3 s).
pub const FIELD_570: usize = 0x570;
/// : the cast's target (or the area).
pub const FIELD_TARGET_OR_AREA: usize = 0x56c;
/// : an item cast is under way.
pub const FIELD_CASTING: usize = 0x1074;
/// The cast's fields: the spell, the target, the point (three words), the spell gone off, the
/// item, the "after the window" flag, the caster level.
pub const FIELD_SPELL: usize = 0x1e4;
pub const FIELD_SPELL_TARGET: usize = 0x1e0;
pub const FIELD_SPELL_POINT: usize = 0x1d4;
pub const FIELD_CAST_DONE: usize = 0x1f0;
pub const FIELD_ITEM: usize = 0x1064;
pub const FIELD_AFTER_WINDOW: usize = 0x106c;
pub const FIELD_LEVEL: usize = 0x1070;
/// The combat round's started flag and item cast count.
pub const ROUND_STARTED: usize = 0xa84;
pub const ROUND_CASTS: usize = 0xab8;
pub const NODE_70: usize = 0x70;
pub const NODE_COUNT: usize = 0x6e;

/// The animations.
const DEAD_ANIMATION: u32 = 10000;
const PLAIN: u32 = 0x2711;
const DEFAULT_ANIMATION: u32 = 0x2721;
const THROW_LAUNCHER: u32 = 0x28b1;
const THROW_FAR: u32 = 0x2791;
const THROW_NEAR: u32 = 0x2792;
const INJECT_SELF: u32 = 0x2756;
const INJECT_OTHER: u32 = 0x274d;
const USE_DEVICE: u32 = 0x2798;
const SHIELD_START: u32 = 0x2af9;
const SHIELD_END: u32 = 0x2afa;
/// A thrown item closer than this (squared) gets the near throw.
const NEAR_SQUARED: f64 = 10.0 * 10.0;
/// Out of uses.
const FEEDBACK_NO_USES: u32 = 0x17;
/// The cost values whose uses aren't counted.
const UNLIMITED: [u16; 2] = [0xd, 7];

/// The base item types the handler tells apart.
pub mod item_type {
    pub const GRENADE: u8 = 6;
    pub const SHIELD: u8 = 0xc;
    pub const DEVICE: u8 = 0x14;
    pub const MEDICAL: u8 = 0x19;
    pub const STIM: u8 = 0x1a;
    pub const INJECTION: u8 = 0x2d;
    pub const IMPLANT_DEVICE: u8 = 0x2f;
    pub const LAUNCHER: u8 = 0x30;
    pub const THROWN: u8 = 0x31;
}

/// An item's active property as the cast reads it: its subtype (+2, the spell row) and cost
/// value (+6: iprp_chargecost's row, how its uses count).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Property {
    pub subtype: u16,
    pub cost_value: u16,
}

/// A spell's fields the cast reads: HostileSetting and
/// CastTime.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spell {
    pub hostile: u32,
    pub cast_time: u32,
}

/// What AIActionItemCastSpell reads beyond `InteractWorld`.
pub trait CastWorld: crate::interact::InteractWorld {
    /// GetActiveTimer(id)'s GetWorldTime: (calendar day, time of day).
    fn world_time(&mut self, id: u32) -> Checked<(u32, u32)>;
    /// GetWorldTimer's SubtractWorldTimes(a, b): None when `a` is earlier (the game leaves its
    /// outputs, uninitialized locals here).
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Checked<Option<(u32, u32)>>;
    /// The creature's index in the client's party (CSWParty::GetIndex of its client id), None
    /// when it has none (below 0).
    fn client_party_index(&mut self, id: u32) -> Checked<Option<i32>>;
    /// A creature's (or its combat round's, `round`) word at `offset`.
    fn field(&mut self, id: u32, offset: usize, round: bool) -> Checked<u32>;
    /// CSWSItem::GetActiveProperty(index) of the item (None: none).
    fn property(&mut self, item: u32, index: u32) -> Checked<Option<Property>>;
    /// on the creature: the spell, a launcher's grenade for one.
    fn launcher_spell(&mut self, id: u32, row: u32) -> Checked<u32>;
    /// CSWSpellArray::GetSpell(id) (None: none).
    fn spell(&mut self, id: u32) -> Checked<Option<Spell>>;
    /// appearance.2da's MODELTYPE for the creature's appearance.
    fn model_type(&mut self, id: u32) -> Checked<Vec<u8>>;
    /// The item's base item's type.
    fn item_type(&mut self, item: u32) -> Checked<u8>;
    /// A launcher (type 0x30) in the creature's slot 0x100 or 0x80.
    fn launcher_equipped(&mut self, id: u32) -> Checked<bool>;
    /// The creature's client creature's GetAnimationLength(animation) (st0), None without one.
    fn creature_animation_length(&mut self, id: u32, animation: u32) -> Checked<Option<f64>>;
    /// CSWSCombatRound::ResolveEngagedState(target), and ResolveMasterState(target, &engaged):
    /// its answer and the engaged state it leaves.
    fn engaged_state(&mut self, id: u32, target: u32) -> Checked<u32>;
    fn master_state(&mut self, id: u32, target: u32, engaged: u32) -> Checked<(u32, u32)>;
    /// on the item: the property's uses left.
    fn uses_left(&mut self, item: u32, index: u8) -> Checked<u16>;
    /// CSWSCreature::GetPauseReadyAnimation.
    fn pause_ready_animation(&mut self, id: u32) -> Checked<u32>;
    /// on the creature's stats: its last class's level.
    fn last_class_level(&mut self, id: u32) -> Checked<u8>;
    /// CSWSCombatRound::GetSpellActionPending.
    fn spell_action_pending(&mut self, id: u32) -> Checked<bool>;
    /// CClientExoApp::GetClientOptions'.
    fn client_option_94(&mut self) -> Checked<u32>;
}

/// The run's locals the endings share.
struct Cast {
    me: u32,
}

impl Cast {
    /// The cast ends: the pause-ready animation (`animation` for the dead), the flag cleared,
    /// the spell action off the round, the pending actions processed.
    fn end<W: CastWorld + ?Sized>(&self, world: &mut W, animation: Option<u32>, outcome: Outcome) -> Checked<Outcome> {
        let me = self.me;
        let animation = match animation {
            Some(a) => a,
            None => world.pause_ready_animation(me)?,
        };
        world.call(Call::SetAnimation { id: me, animation })?;
        set(world, me, FIELD_CASTING, 0)?;
        world.call(Call::RemoveSpellFromRound { id: me })?;
        world.call(Call::ProcessPendingCombat { id: me })?;
        Ok(outcome)
    }
}

fn set<W: CastWorld + ?Sized>(world: &mut W, id: u32, offset: usize, value: u32) -> Checked<()> {
    world.call(Call::SetField { id, offset, value, round: false })
}

fn node_write<W: CastWorld + ?Sized>(world: &mut W, offset: usize, value: u32, bytes: u8) -> Checked<()> {
    world.call(Call::NodeWrite { offset, value, bytes })
}

/// The animation, the window the cast waits for and its length, by the item's type.
#[allow(clippy::too_many_arguments, clippy::neg_cmp_op_on_partial_ord)]
fn timing<W: CastWorld + ?Sized>(world: &mut W, me: u32, kind: u8, model: bool, target_creature: Option<u32>, point: Vec3, elapsed: u32, spell: &Spell) -> Checked<(u32, u32, u32, bool)> {
    use item_type::*;
    Ok(match kind {
        GRENADE | THROWN => {
            let (animation, window) = if !model {
                (PLAIN, 800)
            } else if world.launcher_equipped(me)? {
                (THROW_LAUNCHER, 0x3b6)
            } else {
                let at = world.object(me)?.ok_or(Decline)?.position;
                let d = sub(point, at);
                // `fcomp; test ah, 1; jne`: the near throw below 10 m (or unordered).
                if !(dot(d, d) as f64 >= NEAR_SQUARED) { (THROW_NEAR, 700) } else { (THROW_FAR, 800) }
            };
            (animation, window, 1500, true)
        }
        SHIELD => {
            let window = match world.creature_animation_length(me, SHIELD_START)? {
                // fistp under a truncating control word, its low word less 50.
                Some(length) => (length.trunc() as i64 as u32).wrapping_sub(50),
                None => 300,
            };
            (if elapsed < window { SHIELD_START } else { SHIELD_END }, window, 1500, false)
        }
        DEVICE => (if model { USE_DEVICE } else { PLAIN }, 600, 1000, false),
        MEDICAL | STIM | INJECTION => {
            let animation = if !model {
                PLAIN
            } else if target_creature == Some(me) {
                INJECT_SELF
            } else {
                INJECT_OTHER
            };
            (animation, 750, 1500, false)
        }
        IMPLANT_DEVICE => (if model { USE_DEVICE } else { PLAIN }, 750, 1500, false),
        _ => (DEFAULT_ANIMATION, 1, spell.cast_time.wrapping_add(1), false),
    })
}

/// CSWSCreature::AIActionItemCastSpell.
pub fn ai_action_item_cast_spell<W: CastWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    let cast = Cast { me };
    let (item, index, target) = (node.object(0), node.word(1), node.object(3));
    let point = [node.float(4), node.float(5), node.float(6)];
    let start = if node.count() < 9 {
        let now = world.world_time(me)?;
        node_write(world, 0x38 + 4 * 7, now.0, 4)?;
        node_write(world, 0x38 + 4 * 8, now.1, 4)?;
        node_write(world, NODE_COUNT, 9, 2)?;
        now
    } else {
        (node.word(7), node.word(8))
    };
    let (wait, wait_animation, wait_until) = if node.count() > 9 { (node.word(9), node.word(10) as u16, node.word(11)) } else { (0, 0, 0) };
    let creature = world.creature(me)?.ok_or(Decline)?;
    if creature.party
        && let Some(_) = world.client_party_index(me)?
    {
        world.call(Call::PartyCombatMessage { id: me, message: COMBAT_MESSAGE })?;
    }
    set(world, me, FIELD_570, 3000)?;
    if world.dead(me)? || dying(world, me)? {
        world.refused(0x5b835c, "AIActionItemCastSpell: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
        return cast.end(world, Some(DEAD_ANIMATION), Outcome::Failed);
    }
    let now = world.world_time(me)?;
    let elapsed = world.subtract_world_times(now, start)?.ok_or(Decline)?.1;
    if wait != 0 {
        if elapsed < wait_until {
            world.call(Call::SetAnimation { id: me, animation: wait_animation as u32 })?;
            return Ok(Outcome::InProgress);
        }
        return cast.end(world, None, Outcome::Complete);
    }
    let target_object = world.object(target)?;
    if target != INVALID && target_object.is_none() {
        world.refused(0x5b84da, "AIActionItemCastSpell: the target is not a game object");
        return cast.end(world, None, Outcome::Failed);
    }
    let mut target_creature = None;
    if target_object.is_some_and(|t| t.creature) {
        if world.dead(target)? || dying(world, target)? {
            world.refused(0x5b85e9, "AIActionItemCastSpell: the target creature is dead (GetDead) or a party member below 1 hit point");
            return cast.end(world, None, Outcome::Failed);
        }
        target_creature = Some(target);
    }
    let area = world.object(me)?.ok_or(Decline)?.area;
    set(world, me, FIELD_TARGET_OR_AREA, if target == INVALID { area } else { target })?;
    if !world.object(item)?.is_some_and(|o| o.item) {
        world.refused(0x5b86d4, "AIActionItemCastSpell: the item is not an item (GetItemByGameObjectID)");
        return cast.end(world, None, Outcome::Failed);
    }
    let Some(property) = world.property(item, index)? else {
        world.refused(0x5b8738, "AIActionItemCastSpell: the item has no property at the node's index");
        return cast.end(world, None, Outcome::Failed);
    };
    let spell_id = world.launcher_spell(me, property.subtype as u32)?;
    let Some(spell) = world.spell(spell_id)? else {
        world.refused(0x5b87da, "AIActionItemCastSpell: no spell for the property (spells.2da)");
        return cast.end(world, None, Outcome::Failed);
    };
    if spell.hostile != 0 {
        world.call(Call::ResetActivity { id: me, n: 1 })?;
        world.call(Call::SetCombatState { id: me, a: 1, b: 1, c: 0 })?;
    } else {
        world.call(Call::ResetActivity { id: me, n: 2 })?;
    }
    let now = world.world_time(me)?;
    let elapsed = world.subtract_world_times(now, start)?.ok_or(Decline)?.1;
    let model_type = world.model_type(me)?;
    let model = model_type.eq_ignore_ascii_case(b"B") || model_type.eq_ignore_ascii_case(b"F");
    node_write(world, NODE_70, 0, 4)?;
    let kind = world.item_type(item)?;
    let (animation, window, length, thrown) = timing(world, me, kind, model, target_creature, point, elapsed, &spell)?;
    if world.field(me, ROUND_STARTED, true)? == 0 {
        let (engaged, master) = if thrown {
            (1, 1)
        } else {
            let engaged = world.engaged_state(me, target)?;
            let (master, engaged) = world.master_state(me, target, engaged)?;
            (engaged, master)
        };
        world.call(Call::Round { id: me, call: RoundCall::Start { target, engaged, master } })?;
        world.call(Call::Round { id: me, call: RoundCall::SpellRound })?;
        world.call(Call::Round { id: me, call: RoundCall::Paused { by: me } })?;
        world.call(Call::Round { id: me, call: RoundCall::SetPauseTimer(length) })?;
        world.call(Call::Round { id: me, call: RoundCall::DecrementRoundLength(length) })?;
    }
    if world.field(me, FIELD_CASTING, false)? == 0 {
        // A medical item's void_return(OBJECT_INVALID) when it's no difficulty option: nothing.
        set(world, me, FIELD_CASTING, 1)?;
    }
    let injected = target_creature.is_some() && matches!(kind, item_type::MEDICAL | item_type::INJECTION | item_type::IMPLANT_DEVICE);
    let animated = if injected { target } else { me };
    if elapsed < window {
        let uses = world.uses_left(item, index as u8)?;
        if uses < 1 && !UNLIMITED.contains(&property.cost_value) {
            world.refused(0x5b9034, "AIActionItemCastSpell: the item has no uses left");
            let ended = cast.end(world, None, Outcome::Failed)?;
            world.call(Call::Feedback { id: me, message: FEEDBACK_NO_USES, object: None })?;
            return Ok(ended);
        }
        spell_fields(world, me, spell_id, target, point, item, 0)?;
        world.call(Call::SetAnimation { id: animated, animation })?;
        return Ok(Outcome::InProgress);
    }
    if world.field(me, FIELD_CAST_DONE, false)? == 0 {
        let uses = world.uses_left(item, index as u8)?;
        if uses < 1 && !UNLIMITED.contains(&property.cost_value) {
            world.refused(0x5b9034, "AIActionItemCastSpell: the item has no uses left");
            let ended = cast.end(world, None, Outcome::Failed)?;
            world.call(Call::Feedback { id: me, message: FEEDBACK_NO_USES, object: None })?;
            return Ok(ended);
        }
        spell_fields(world, me, spell_id, target, point, item, 1)?;
        world.call(Call::SetAnimation { id: animated, animation })?;
        let casts = world.field(me, ROUND_CASTS, true)?;
        world.call(Call::SetField { id: me, offset: ROUND_CASTS, value: casts.wrapping_add(1), round: true })?;
        let at = if kind == item_type::GRENADE && (spell_id as i32) < 0xf6 { INVALID } else { target };
        world.call(Call::ItemCast { id: me, spell: spell_id, point, target: at, item })?;
        if world.spell_action_pending(me)? {
            world.call(Call::Round { id: me, call: RoundCall::RemoveSpellAction })?;
        }
        if world.client_option_94()? == 0 {
            world.call(Call::UseCharge { item, property: index, user: me })?;
        }
        if kind == item_type::SHIELD {
            node_write(world, 0x38 + 4 * 9, 1, 4)?;
            node_write(world, 0x38 + 4 * 10, SHIELD_END, 2)?;
            node_write(world, 0x38 + 4 * 11, length, 4)?;
            node_write(world, NODE_COUNT, 0xc, 2)?;
        }
    }
    if elapsed < length {
        return Ok(Outcome::InProgress);
    }
    cast.end(world, None, Outcome::Complete)
}

fn spell_fields<W: CastWorld + ?Sized>(world: &mut W, me: u32, spell: u32, target: u32, point: Vec3, item: u32, after: u32) -> Checked<()> {
    set(world, me, FIELD_SPELL, spell)?;
    set(world, me, FIELD_SPELL_TARGET, target)?;
    for (i, c) in point.iter().enumerate() {
        set(world, me, FIELD_SPELL_POINT + 4 * i, c.to_bits())?;
    }
    set(world, me, FIELD_CAST_DONE, 0)?;
    set(world, me, FIELD_ITEM, item)?;
    set(world, me, FIELD_AFTER_WINDOW, after)?;
    world.call(Call::CastTravelTime { id: me })?;
    let level = world.last_class_level(me)?;
    set(world, me, FIELD_LEVEL, level as u32)
}

/// An active property as reads it: its type (+0, a cast spell is 10), cost value
/// (+6), Useable and UsesPerDay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PropertyUses {
    pub kind: u16,
    pub cost_value: u16,
    pub useable: u8,
    pub uses_per_day: u8,
}

/// on an item: the uses its cast-spell property has left (0 for none or for
/// another type): single use (1) the stack's low byte; 2-6 the charges over 5, 4, 3
/// 2, 1; 8-0xc the uses per day; 0xe-0x12 one; all only while the property is Useable.
pub fn uses_left(property: Option<PropertyUses>, stack: u32, charges: i32) -> u16 {
    let Some(p) = property.filter(|p| p.kind == 10) else { return 0 };
    if p.useable == 0 {
        return 0;
    }
    let per = |n: i32| if charges > 0 { (charges / n) as u16 } else { 0 };
    match p.cost_value {
        1 => (stack as u8) as u16,
        2 => per(5),
        3 => per(4),
        4 => per(3),
        5 => per(2),
        6 => per(1),
        8..=0xc if p.uses_per_day != 0 => p.uses_per_day as u16,
        0xe..=0x12 => 1,
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargeUsed {
    /// The cost value counts something else (the charges, the uses per day, a
    /// recharge time): the stack stays.
    Untouched,
    /// A single-use property (cost value 1) with a stack above 1: one off it (the stack left).
    /// The `jle` at compares signed.
    Stack(i32),
    /// A single-use property with a stack of 1 or less: the property's Useable cleared and
    /// the item destroyed. The stack stays as it was.
    LastUse,
}

impl ChargeUsed {
    /// The stack after the charge, given the stack before it.
    pub fn stack(self, before: i32) -> i32 {
        match self {
            ChargeUsed::Stack(left) => left,
            ChargeUsed::Untouched | ChargeUsed::LastUse => before,
        }
    }
}

/// effect on a stack of `stack` items for a property of cost value `cost_value`.
pub fn charge_used(cost_value: u16, stack: i32) -> ChargeUsed {
    match cost_value {
        1 if stack > 1 => ChargeUsed::Stack(stack - 1),
        1 => ChargeUsed::LastUse,
        _ => ChargeUsed::Untouched,
    }
}
