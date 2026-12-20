//! CSWSCreature::AIActionHeal: a creature treating a target with an item
//! (a medpac) and the Treat Injury skill: UseSkill(7)'s action.
//!
//! The node: the target (object 0), the item (object 1), an integer passed on (int 2) and the
//! walk (int 3: out of range, walk first; cleared for the runs after the walk).
//!
//! - GetDead is called and its answer dropped; a party member below 1 hit point fails
//! - the activity reset; a target that isn't a creature, or an item that isn't
//! there, clears the heal's flag and fails
//! - out of the use range with the walk set, the heal goes back to the head (the walk cleared)
//! behind a facing action, the radius check (0x11) and a run to the target's use point; done
//! - the Treat Injury rank against the target (GetSkillRank(7, the target, 0)); the first run
//! sets the flag and puts the heal back behind the working animation (0x2721, 2 s); done
//! - the second: a d20 (RollDice(1, 20), always rolled; 20 and "taken" out of combat), the first
//! poison or disease on the target (its effects are sorted by type: the search stops past
//! poison's) and its DC (poison.2da's Save_DC or disease.2da's Subs_Save for the effect's
//! integer 0, at least 1; 0 without one). Without one: feedback 0x37, and a target at full hit
//! points gets feedback 0x38 and the heal fails (the flag stays set). A roll that meets the DC
//! removes the effect. Then the skill's broadcast, the item used up (one off its stack, or
//! removed), a heal effect (39) of the roll plus the rank and the visual effect 1001 (30) from
//! the healer on the target, the flag cleared; done.

use crate::interact::{
    Call, Checked, Decline, Flag, MoveToPoint, Node, Outcome, Param, dying, kind, to_front,
};
use crate::lock::{LockWorld, use_up};

/// The Treat Injury skill's row in skills.2da.
pub const TREAT_INJURY: u8 = 7;

/// The working animation, its speed and length.
const ANIMATION: i32 = 0x2721;
const ANIMATION_SPEED: f32 = 1.0;
const ANIMATION_SECONDS: f32 = 2.0;

/// The skill broadcast's first and last integer (Treat Injury's message).
const SKILL_MESSAGE: i32 = 0x14a;

/// The feedback messages: no poison or disease; the target isn't hurt.
const FEEDBACK_NOTHING_TO_CURE: u32 = 0x37;
const FEEDBACK_UNHURT: u32 = 0x38;

/// The visual effect the heal plays (visualeffects.2da).
const HEAL_VISUAL: i32 = 1001;

/// The effect types (CGameEffect +8) the heal reads and makes.
pub mod effect_kind {
    pub const DISEASE: u16 = 5;
    pub const VISUAL: u16 = 30;
    pub const POISON: u16 = 35;
    pub const HEAL: u16 = 39;
}

/// One of a creature's effects as the heal reads it: its
/// type (+8), its id (+0, +4) and its integer 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effect {
    pub kind: u16,
    pub id: (u32, u32),
    pub integer: i32,
}

/// What AIActionHeal reads beyond the lock handlers' world.
pub trait HealWorld: LockWorld {
    /// CSWSCreatureStats::GetSkillRank(skill, the creature `versus` (its virtual 0x10), 0) of
    /// the creature `id`, sign-extended.
    fn skill_rank_versus(&mut self, id: u32, skill: u8, versus: u32) -> Checked<i32>;
    /// CSWRules::RollDice(count, sides).
    fn roll_dice(&mut self, count: u8, sides: u8) -> Checked<u16>;
    /// The creature's effects in list order.
    fn effects(&mut self, id: u32) -> Checked<Vec<Effect>>;
    /// GetMaxHitPoints(1) (the virtual at 0x98), as the short it returns.
    fn max_hit_points(&mut self, id: u32) -> Checked<i16>;
    /// C2DA::GetINTEntry(row, column) of disease.2da's Subs_Save (`disease`) or poison.2da's
    /// Save_DC: 0 when it isn't there.
    fn ailment_dc(&mut self, disease: bool, row: i32) -> Checked<i32>;
}

/// The node again: target, item, the integer passed on, the walk.
fn params(target: u32, item: u32, extra: i32, walk: i32) -> Vec<Param> {
    vec![Param::Object(target), Param::Object(item), Param::Int(extra), Param::Int(walk)]
}

/// CSWSCreature::AIActionHeal.
pub fn ai_action_heal<W: HealWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    if dying(world, me)? {
        return crate::interact::refuse(world, 0x5d1a4f, "AIActionHeal: a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    let (target, item, extra, walk) = (node.object(0), node.object(1), node.int(2), node.int(3));
    if world.creature(target)?.is_none() {
        world.call(Call::SetFlag { id: me, flag: Flag::Healing, value: 0 })?;
        return crate::interact::refuse(world, 0x5d1af1, "AIActionHeal: the target is not a creature (GetCreatureByGameObjectID)");
    }
    if !world.object(item)?.is_some_and(|o| o.item) {
        world.call(Call::SetFlag { id: me, flag: Flag::Healing, value: 0 })?;
        return crate::interact::refuse(world, 0x5d1b31, "AIActionHeal: the item is not an item (GetItemByGameObjectID)");
    }
    if !world.in_use_range(me, target, 0.0)? && walk != 0 {
        let (point, range) = world.use_range(me, target)?;
        let area = world.object(me)?.ok_or(Decline)?.area;
        to_front(world, kind::HEAL, node.group, params(target, item, extra, 0))?;
        to_front(world, kind::CHANGE_FACING_OBJECT, node.group, vec![Param::Object(target)])?;
        to_front(
            world,
            kind::CHECK_MOVE_TO_OBJECT_RADIUS,
            node.group,
            vec![Param::Object(target), Param::Int(1), Param::Float(range), Param::Float(range), Param::Int(1)],
        )?;
        world.call(Call::AddMoveToFront { object: me, mv: MoveToPoint::run_to(node.group, point, area, target, range) })?;
        return Ok(Outcome::Complete);
    }
    let rank = world.skill_rank_versus(me, TREAT_INJURY, target)?;
    if world.flag(me, Flag::Healing)? == 0 {
        world.call(Call::SetFlag { id: me, flag: Flag::Healing, value: 1 })?;
        to_front(world, kind::HEAL, node.group, params(target, item, extra, walk))?;
        to_front(world, kind::PLAY_ANIMATION, node.group, vec![Param::Int(ANIMATION), Param::Float(ANIMATION_SPEED), Param::Float(ANIMATION_SECONDS), Param::Int(1)])?;
        return Ok(Outcome::Complete);
    }
    let rolled = world.roll_dice(1, 20)? as i32;
    // `cmp, 1`: the roll counts in combat; out of it 20 is taken.
    let in_combat = world.creature(me)?.ok_or(Decline)?.in_combat;
    let (d20, taken) = if in_combat { (rolled, 0) } else { (20, 1) };
    let mut ailment = None;
    for e in world.effects(target)? {
        if e.kind > effect_kind::POISON {
            break;
        }
        if e.kind == effect_kind::POISON || e.kind == effect_kind::DISEASE {
            ailment = Some(e);
            break;
        }
    }
    let dc = match &ailment {
        Some(e) => world.ailment_dc(e.kind == effect_kind::DISEASE, e.integer)?.max(1),
        None => 0,
    };
    let total = d20 + rank;
    match ailment {
        None => {
            world.call(Call::Feedback { id: me, message: FEEDBACK_NOTHING_TO_CURE, object: None })?;
            if world.current_hit_points(target)? >= world.max_hit_points(target)? {
                world.call(Call::Feedback { id: me, message: FEEDBACK_UNHURT, object: None })?;
                return crate::interact::refuse(world, 0x5d2140, "AIActionHeal: nothing to cure and the target is unhurt (its hit points at their maximum)");
            }
        }
        Some(e) if dc <= total => world.call(Call::RemoveEffect { id: target, effect: e.id })?,
        Some(_) => {}
    }
    let result = if dc <= total {
        1
    } else if taken != 0 {
        3
    } else {
        0
    };
    world.call(Call::SkillData { id: me, objects: vec![me], integers: [SKILL_MESSAGE, d20, rank, dc, taken, result, SKILL_MESSAGE].map(Some).to_vec() })?;
    use_up(world, me, item)?;
    world.call(Call::ApplyEffect { id: target, kind: effect_kind::HEAL, creator: me, value: total })?;
    world.call(Call::ApplyEffect { id: target, kind: effect_kind::VISUAL, creator: me, value: HEAL_VISUAL })?;
    world.call(Call::SetFlag { id: me, flag: Flag::Healing, value: 0 })?;
    Ok(Outcome::Complete)
}
