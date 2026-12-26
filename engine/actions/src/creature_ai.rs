//! Beside them, two reputation helpers of the creature's: GetCreatureReputation and
//! (a faction's regard for the creature's moved by a delta), over tsl-nwscript's
//! faction matrix.

use crate::adders::field as adder_field;
use crate::field::Field;
use crate::interact::{Call, Checked, Decline, MoveToPoint, Node, Outcome, Param, RoundCall, dying, kind};
use crate::object_ai::ObjectAiWorld;
use tsl_nwscript::commands::factions::{Matrix, npc_reputation};

/// The fields these handlers write and read.
pub mod field {
    use crate::field::Field;
    /// CSWSCreature : the combat script's countdown (3000 at every update of action 0x44).
    pub const COMBAT_SCRIPT_TIMER: Field = Field::creature(0x570);
    pub const HOLD_DAY: Field = Field::creature(0x10b4);
    pub const HOLD_TIME: Field = Field::creature(0x10b8);
    /// CSWSCreature : set on a target action 0x44 started a round for.
    pub const NOT_PARTY_51C: Field = Field::creature(0x51c);
}

/// The counterspell's action, its feedback and combat mode.
pub const COUNTER_SPELL: u32 = 0x32;
pub const FEEDBACK_CANT_MOVE: u32 = 7;
pub const COMBAT_MODE_COUNTERSPELL: u8 = 4;
/// Action 0x44's party combat message, its countdown and its hold (ms).
pub const COMBAT_MESSAGE_44: u32 = 0x1b2c7;
pub const COMBAT_SCRIPT_MS: u32 = 3000;
pub const HOLD_MS: u32 = 1500;

/// What the two handlers read beyond `ObjectAiWorld`.
pub trait CreatureAiWorld: ObjectAiWorld {
    /// CServerExoApp::GetCreatureByGameObjectID(id) answers.
    fn creature_exists(&mut self, id: u32) -> Checked<bool>;
    /// CSWSObject::GetArea of `id`: its area's id, None without one.
    fn area_id(&mut self, id: u32) -> Checked<Option<u32>>;
    /// The float at CSWRules : the counterspell's range.
    fn counterspell_reach(&mut self) -> Checked<f32>;
    /// The client party's slot of `id` (CSWParty::GetIndex of its client id), None below 0.
    fn party_slot(&mut self, id: u32) -> Checked<Option<u32>>;
    /// The creature has a combat round.
    fn has_round(&mut self, id: u32) -> Checked<bool>;
    /// CServerExoApp::GetPauseState(n).
    fn pause_state(&mut self, n: u32) -> Checked<u32>;
    /// The creature's round's (paused).
    fn round_paused(&mut self, id: u32) -> Checked<u32>;
    /// CSWSCombatRound::ResolveEngagedState(target) on `id`'s round.
    fn resolve_engaged(&mut self, id: u32, target: u32) -> Checked<u32>;
    /// CSWSCombatRound::ResolveMasterState(target, &engaged) on `id`'s round: its answer and the
    /// engaged state it leaves.
    fn resolve_master(&mut self, id: u32, target: u32, engaged: u32) -> Checked<(u32, u32)>;
}

/// CSWSCreature::AIActionCounterSpell.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn ai_action_counter_spell<W: CreatureAiWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    world.dead(me)?;
    if dying(world, me)? {
        return crate::interact::refuse(world, 0x5d2650, "AIActionCounterSpell: a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    world.call(Call::ResetActivity { id: me, n: 4 })?;
    let target = node.object(0);
    if !world.creature_exists(target)? {
        return crate::interact::refuse(world, 0x5d269a, "AIActionCounterSpell: the target is not a creature (GetCreatureByGameObjectID)");
    }
    if world.dead(target)? || dying(world, target)? {
        return crate::interact::refuse(world, 0x5d26f6, "AIActionCounterSpell: the target is dead (GetDead) or a party member below 1 hit point");
    }
    let Some(area) = world.area_id(target)? else { return Ok(Outcome::InProgress) };
    let position = world.object(target)?.ok_or(Decline)?.position;
    let range = world.counterspell_reach()?;
    let mine = world.object(me)?.ok_or(Decline)?;
    let d = crate::interact::sub(mine.position, position);
    let my_area = world.area_id(me)?;
    // range * range stored as a float; dotProd stores its sum as a float too; `fcompp` and
    // `test ah, 5; jp`: within unless the limit is below (NaN counts as within).
    let limit = (range as f64 * range as f64) as f32;
    let within = my_area == Some(area) && !(limit < crate::interact::dot(d, d));
    if within {
        world.call(Call::Combat57ac30 { id: me, target })?;
        world.call(Call::Combat57a960 { id: me })?;
        if world.object_field(me, adder_field::COMBAT_MODE)? != COMBAT_MODE_COUNTERSPELL as u32 {
            world.call(Call::SetCombatMode { id: me, mode: COMBAT_MODE_COUNTERSPELL, flag: 0 })?;
        }
        if world.object_field(me, adder_field::COUNTERSPELL_TARGET)? != target {
            world.call(Call::Store { id: me, field: adder_field::COUNTERSPELL_TARGET, value: target })?;
        }
        if world.object_field(me, adder_field::LOCKED_ON)? != target {
            world.call(Call::SetLockOrientation { id: me, target, force: 0 })?;
        }
        return Ok(Outcome::InProgress);
    }
    if world.object_field(me, adder_field::MOBILITY)? & 2 != 2 {
        world.call(Call::Feedback { id: me, message: FEEDBACK_CANT_MOVE, object: None })?;
        return crate::interact::refuse(world, 0x5d2800, "AIActionCounterSpell: out of reach and the creature cannot move");
    }
    let group = node.group;
    world.call(Call::AddActionToFront { object: me, kind: COUNTER_SPELL, group, params: vec![Param::Object(target)] })?;
    let check = vec![Param::Object(target), Param::Int(1), Param::Float(range), Param::Float(range), Param::Int(1)];
    world.call(Call::AddActionToFront { object: me, kind: kind::CHECK_MOVE_TO_OBJECT_RADIUS, group, params: check })?;
    world.call(Call::AddMoveToFront { object: me, mv: MoveToPoint::run_to(group, position, area, target, range) })?;
    world.call(Call::AddPathfindingWait { object: me, group, seconds: 0.0 })?;
    Ok(Outcome::Complete)
}

fn store<W: CreatureAiWorld + ?Sized>(world: &mut W, id: u32, field: Field, value: u32) -> Checked<()> {
    world.call(Call::Store { id, field, value })
}

/// Action 0x44.
pub fn ai_action_44<W: CreatureAiWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    store(world, me, field::COMBAT_SCRIPT_TIMER, COMBAT_SCRIPT_MS)?;
    if world.creature(me)?.is_some_and(|c| c.party) && world.party_slot(me)?.is_some() {
        world.call(Call::PartyCombatMessage { id: me, message: COMBAT_MESSAGE_44 })?;
    }
    let down = dying(world, me)?;
    if world.dead(me)? || down || !world.has_round(me)? {
        world.call(Call::StopAttacking { id: me })?;
        return crate::interact::refuse(world, 0x5d2b02, "action 0x44: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0)), or it has no combat round");
    }
    if world.pause_state(2)? != 0 || world.round_paused(me)? != 0 {
        return Ok(Outcome::InProgress);
    }
    let target = node.object(0);
    if world.object_field(me, field::HOLD_DAY)? == 0 && world.object_field(me, field::HOLD_TIME)? == 0 {
        world.call(Call::SetAnimation { id: me, animation: crate::object_ai::ANIMATION_STAND })?;
        world.call(Call::SetLastAttackTarget { id: me, target })?;
        world.call(Call::SetLockOrientation { id: me, target, force: 0 })?;
        world.call(Call::ResetActivity { id: me, n: 4 })?;
    }
    if world.object_field(me, crate::object_ai::field::BYTE_110C)? != 0 {
        store(world, me, crate::object_ai::field::BYTE_110C, 0)?;
    }
    if world.round_active(me)? == 0 {
        let engaged = world.resolve_engaged(me, target)?;
        let (master, engaged) = world.resolve_master(me, target, engaged)?;
        let start = |world: &mut W| -> Checked<()> {
            let now = world.timer_time()?;
            store(world, me, field::HOLD_DAY, now.0)?;
            store(world, me, field::HOLD_TIME, now.1)?;
            world.call(Call::Round { id: me, call: RoundCall::Start { target, engaged, master } })
        };
        if engaged == 0 {
            start(world)?;
        } else if master != 0 {
            start(world)?;
            if world.creature_exists(target)? {
                world.call(Call::Round { id: target, call: RoundCall::Start { target: me, engaged, master: (master == 0) as u32 } })?;
                store(world, target, field::NOT_PARTY_51C, 1)?;
            }
        }
    }
    if world.round_active(me)? == 0 {
        return Ok(Outcome::InProgress);
    }
    let now = world.timer_time()?;
    let began = (world.object_field(me, field::HOLD_DAY)?, world.object_field(me, field::HOLD_TIME)?);
    let held = world.subtract_times(now, began)?.ok_or(Decline)?.1;
    if held < HOLD_MS {
        return Ok(Outcome::InProgress);
    }
    store(world, me, field::HOLD_DAY, 0)?;
    store(world, me, field::HOLD_TIME, 0)?;
    store(world, me, crate::object_ai::field::BYTE_110C, 0xff)?;
    Ok(Outcome::Complete)
}

// --- the creature's reputations --------------------------------------------------------------------

pub fn creature_reputation<M: Matrix + ?Sized>(m: &M, mine: i32, party: bool, source: Option<bool>, source_faction: i32) -> Option<i32> {
    let source_party = source == Some(true);
    if party && source_party {
        return Some(100);
    }
    let own = if party { 0 } else { mine };
    let theirs = if source_party { 0 } else { source_faction };
    npc_reputation(m, theirs, own)
}

pub trait FactionTable: Matrix {
    fn set_reputation(&mut self, a: i32, b: i32, value: i32);
}

impl FactionTable for tsl_nwscript::commands::factions::Table {
    fn set_reputation(&mut self, a: i32, b: i32, value: i32) {
        self.set(a, b, value);
    }
}

pub fn adjust_faction_reputation<M: FactionTable + ?Sized>(m: &mut M, mine: i32, faction: i32, delta: i32) -> Option<()> {
    if !(1..=m.count()).contains(&faction) {
        return Some(());
    }
    let value = npc_reputation(m, mine, faction)?;
    if mine != faction {
        let next = value.wrapping_add(delta);
        if (1..=m.count()).contains(&mine) {
            m.set_reputation(faction, mine, next);
        } else {
            m.set_reputation(mine, faction, next);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct RawMatrix {
        count: i32,
        cells: Vec<i32>,
    }
    impl Matrix for RawMatrix {
        fn count(&self) -> i32 { self.count }
        fn entry(&self, index: i32) -> Option<Option<i32>> {
            usize::try_from(index).ok().and_then(|i| self.cells.get(i).copied()).map(Some)
        }
    }
    impl FactionTable for RawMatrix {
        // Mirrors `tsl_nwscript::commands::factions::Table::set(a, b, v)` index layout: `a * count + b - 1`.
        fn set_reputation(&mut self, a: i32, b: i32, value: i32) {
            let idx = (a * self.count + b - 1) as usize;
            self.cells[idx] = value;
        }
    }

    #[test]
    fn adjust_faction_reputation_updates_npc_to_npc_cell_without_transposing() {
        let mut table = RawMatrix { count: 3, cells: vec![50; 3 * 4] };
        assert_eq!(npc_reputation(&table, 1, 2), Some(50));
        adjust_faction_reputation(&mut table, 1, 2, -30).unwrap();
        assert_eq!(npc_reputation(&table, 1, 2), Some(20), "adjusted cell must read back 20");
        assert_eq!(npc_reputation(&table, 2, 1), Some(50), "transposed cell must stay untouched");
        // Player faction 0 -> NPC faction 2 also round-trips cleanly.
        adjust_faction_reputation(&mut table, 0, 2, -15).unwrap();
        assert_eq!(npc_reputation(&table, 0, 2), Some(35));
    }
}
