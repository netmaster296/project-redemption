//! Reputation: how one object regards another, 0..=100
//! from the faction manager's matrix (CFactionManager: its NPC faction count and a
//! (count + 1) * count array of reputations ). GetIsEnemy / GetIsFriend / GetIsNeutral
//! compare it with 10 and 90, GetNearestCreature's reputation criterion too.
//!
//! The matrix is filled from repute.2da (CFactionManager::LoadReputations : every cell
//! of rows 0..=count and its numeric columns, set as (row, column)), then a saved game's RepList
//! (FactionID1, FactionID2, FactionRep). The setter stores (a, b) at
//! a * count + b - 1 for 0 < b <= count and 0 <= a <= count, the value clamped to 0..=100; the
//! getter reads (a, b) at b * count + a - 1.

/// Neutral.
pub const NEUTRAL: i32 = 50;
/// Deep enough for every chain the game can build (area of effect → creator → reversed).
pub const DEPTH: u32 = 8;

/// The faction manager's matrix as the getter reads it.
pub trait Matrix {
    /// The NPC faction count.
    fn count(&self) -> i32;
    /// The entry at `index` if within the array (None past its length: neutral); outer None
    /// where the matrix can't be read.
    fn entry(&self, index: i32) -> Option<Option<i32>>;
}

/// CFactionManager::GetNPCFactionReputation: how faction `b` regards faction `a`
/// neutral when neither is an NPC faction (1..=count), the other way round when only `b` is
/// and outside the matrix.
pub fn npc_reputation<M: Matrix + ?Sized>(m: &M, a: i32, b: i32) -> Option<i32> {
    let count = m.count();
    let npc = |f: i32| (1..=count).contains(&f);
    if !npc(a) {
        return if npc(b) { npc_reputation(m, b, a) } else { Some(NEUTRAL) };
    }
    let index = b.wrapping_mul(count).wrapping_add(a).wrapping_sub(1);
    if index < 0 {
        return Some(NEUTRAL);
    }
    Some(m.entry(index)?.unwrap_or(NEUTRAL))
}

/// A matrix of its own: what tsl-sim keeps.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub count: i32,
    pub values: Vec<i32>,
}

impl Matrix for Table {
    fn count(&self) -> i32 {
        self.count
    }

    fn entry(&self, index: i32) -> Option<Option<i32>> {
        Some(usize::try_from(index).ok().and_then(|i| self.values.get(i)).copied())
    }
}

impl Table {
    /// LoadReputations' array: (count + 1) * count entries of 100.
    pub fn new(count: i32) -> Table {
        Table { count, values: vec![100; ((count + 1).max(0) * count.max(0)) as usize] }
    }

    /// : (a, b) at a * count + b - 1, the value clamped to 0..=100.
    pub fn set(&mut self, a: i32, b: i32, value: i32) {
        if 0 < b && b <= self.count && 0 <= a && a <= self.count {
            let index = (a * self.count - 1 + b) as usize;
            if let Some(v) = self.values.get_mut(index) {
                *v = value.clamp(0, 100);
            }
        }
    }

    /// LoadReputations from repute.2da: `cell(row, column)` for rows 0..=rows and columns
    /// 0..columns (the label column counted, as the game's C2DA counts it), each set as
    /// (row, column) until a cell isn't there.
    pub fn load_2da(&mut self, rows: i32, columns: i32, cell: impl Fn(i32, i32) -> Option<i32>) {
        for row in 0..=rows {
            for column in 0..columns {
                let Some(value) = cell(row, column) else { return };
                self.set(row, column, value);
            }
        }
    }
}

/// What reputation asks of the objects (each None: unsure).
pub trait Objects {
    /// Whether the id names an object.
    fn exists(&self, id: u32) -> Option<bool>;
    /// An area of effect's creator (None: not an area of effect).
    fn creator(&self, id: u32) -> Option<Option<u32>>;
    /// CServerExoAppInternal::GetFactionOfObject: a creature's by its stats; doors
    /// encounters, placeables and triggers their own; anything else none.
    fn faction(&self, id: u32) -> Option<Option<i32>>;
    /// A creature (a CSWSCreature), and whether it's a party member.
    fn creature(&self, id: u32) -> Option<Option<bool>>;
    /// A placeable, encounter, door or trigger (reputation then faction to faction).
    fn faction_holder(&self, id: u32) -> Option<bool>;
}

/// CSWSObject::GetReputation: how `target` regards `source`, 0..=100. `forced` is
/// the game's override (-1: none). An area of effect stands in for its creator on either side
/// an NPC-faction target asks the other way round when the source isn't in one; a creature's
/// : party members like each other fully
/// otherwise faction to faction with party members counted as faction 0.
pub fn reputation<M: Matrix + ?Sized, O: Objects + ?Sized>(m: &M, o: &O, target: u32, source: u32, forced: i32, depth: u32) -> Option<i32> {
    if depth > DEPTH {
        return None;
    }
    if forced != -1 {
        return Some(forced);
    }
    if !o.exists(source)? {
        return Some(NEUTRAL);
    }
    let original = source;
    let source = o.creator(source)?.unwrap_or(source);
    if let Some(creator) = o.creator(target)? {
        if !o.exists(creator)? {
            return Some(NEUTRAL);
        }
        return reputation(m, o, creator, source, forced, depth + 1);
    }
    let Some(source_faction) = o.faction(source)? else { return Some(NEUTRAL) };
    let Some(target_faction) = o.faction(target)? else { return Some(NEUTRAL) };
    if source == target {
        return Some(100);
    }
    let count = m.count();
    let npc = |f: i32| (1..=count).contains(&f);
    if !npc(source_faction) && npc(target_faction) {
        // The other way round, from the source as it was passed (an area of effect, not its
        // creator).
        return reputation(m, o, original, target, forced, depth + 1);
    }
    let value = if let Some(target_party) = o.creature(target)? {
        let source_party = o.creature(source)?.unwrap_or(false);
        if target_party && source_party {
            100
        } else {
            let own = if target_party { 0 } else { target_faction };
            let theirs = if source_party { 0 } else { source_faction };
            npc_reputation(m, theirs, own)?
        }
    } else if o.faction_holder(target)? {
        npc_reputation(m, source_faction, target_faction)?
    } else {
        0
    };
    Some(value.clamp(0, 100))
}

// --- The faction handlers (srv-cre-script-routines-party-journal-items) ------------------------------

use super::presentation::{Done, POP_FAILED, Stack};
use super::script_routines::{Handler, Obj};

/// The routines.
pub mod routine {
    pub const ACTION_SURRENDER_TO_ENEMIES: u16 = 379;
    pub const SURRENDER_TO_ENEMIES: u16 = 476;
    pub const SURRENDER_BY_FACTION: u16 = 736;
    pub const CHANGE_FACTION_BY_FACTION: u16 = 737;
    pub const SURRENDER_RETAIN_BUFFS: u16 = 762;
}

/// (address, size, routines, 0xfffff82f immediates, 0xfffff830 immediates, what).
pub const HANDLERS: &[Handler] = &[
    Handler { address: 0x0069_6e10, size: 520, routines: &[736, 737], pop_codes: 2, push_codes: 0, name: "SurrenderByFaction / ChangeFactionByFaction" },
    Handler { address: 0x0069_42f0, size: 269, routines: &[379, 476, 762], pop_codes: 0, push_codes: 0, name: "ActionSurrenderToEnemies / SurrenderToEnemies / SurrenderRetainBuffs" },
];

/// The handler for a routine.
pub fn handler_of(routine: u16) -> Option<&'static Handler> {
    HANDLERS.iter().find(|h| h.routines.contains(&routine))
}

/// The surrender action (AddAction's type) and its group.
pub const SURRENDER_ACTION: u32 = 0x41;
pub const SURRENDER_GROUP: u32 = 0xffff;

/// What a faction handler does, in the order the engine calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactionCall {
    /// CSWSFaction::AddMember(creature, 0) on the manager's faction `faction`.
    AddMember { faction: i32, creature: u32 },
    /// CSWSCreature::SetCombatState(0, 1, 0).
    StopCombat { creature: u32 },
    /// CSWSObject::ClearAllActions(1).
    ClearActions { creature: u32 },
    /// : the area's creatures fighting this one let go.
    ReleaseAttackers { creature: u32 },
    /// CSWSCreature::ClearVisibleList.
    ClearVisible { creature: u32 },
    /// CSWSCreature::UpdateVisibleList(0).
    UpdateVisible { creature: u32 },
    /// CSWSObject::AddAction(0x41, 0xffff, no parameters).
    SurrenderAction { creature: u32 },
    Surrender { creature: u32, retain_buffs: bool },
}

/// What the faction handlers ask of the world.
pub trait FactionRoutines {
    /// The commands' +4 (OBJECT_SELF's flag) and +8 (OBJECT_SELF).
    fn caller(&self) -> (i32, u32);
    /// GetGameObject(id): the object and its casts, None for none.
    fn object(&mut self, id: u32) -> Option<Obj>;
    /// The object's area: AsSWSObject's CSWSObject::GetArea, else its own AsSWSArea; None for none.
    fn area_of(&mut self, id: u32) -> Option<u32>;
    /// CServerExoApp::GetFactionManager is not null.
    fn has_manager(&mut self) -> bool;
    /// CFactionManager::GetFaction(n) is not null.
    fn faction_exists(&mut self, n: i32) -> bool;
    /// The area's objects in GetFirstObjectInArea / GetNextObjectInArea's order.
    fn area_objects(&mut self, area: u32) -> Vec<u32>;
    /// GetCreatureByGameObjectID(id)'s stats' faction, None for no creature.
    fn creature_faction(&mut self, id: u32) -> Option<i32>;
    /// The creature's stats' player character flag.
    fn player_character(&mut self, creature: u32) -> i32;
    /// Make the call.
    fn call(&mut self, call: FactionCall);
}

/// Why a faction handler's lift leaves the call to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declined {
    /// A creature would join a faction the manager doesn't have (AddMember on null).
    NoFaction,
}

/// Run the handler of `routine`: None for a routine these handlers don't hold.
pub fn run(routine: u16, _argc: i32, stack: &mut dyn Stack, env: &mut dyn FactionRoutines) -> Option<Result<Done, Declined>> {
    use routine::*;
    Some(match routine {
        SURRENDER_BY_FACTION | CHANGE_FACTION_BY_FACTION => by_faction(routine, stack, env),
        ACTION_SURRENDER_TO_ENEMIES | SURRENDER_TO_ENEMIES | SURRENDER_RETAIN_BUFFS => {
            surrender(routine, env);
            Ok(Done { code: 0, push: None })
        }
        _ => return None,
    })
}

fn by_faction(routine: u16, stack: &mut dyn Stack, env: &mut dyn FactionRoutines) -> Result<Done, Declined> {
    let failed = Done { code: POP_FAILED, push: None };
    let Some(from) = stack.int() else { return Ok(failed) };
    let Some(to) = stack.int() else { return Ok(failed) };
    let done = Ok(Done { code: 0, push: None });
    let (valid, me) = env.caller();
    if valid == 0 || env.object(me).is_none() {
        return done;
    }
    let Some(area) = env.area_of(me) else { return done };
    if !env.has_manager() {
        return done;
    }
    let exists = env.faction_exists(to);
    let objects = env.area_objects(area);
    let movers: Vec<u32> = objects.into_iter().filter(|&id| env.creature_faction(id) == Some(from)).collect();
    if !movers.is_empty() && !exists {
        return Err(Declined::NoFaction);
    }
    for creature in movers {
        env.call(FactionCall::AddMember { faction: to, creature });
        if routine == routine::SURRENDER_BY_FACTION {
            env.call(FactionCall::StopCombat { creature });
            env.call(FactionCall::ClearActions { creature });
            env.call(FactionCall::ReleaseAttackers { creature });
        } else {
            env.call(FactionCall::ClearVisible { creature });
            env.call(FactionCall::UpdateVisible { creature });
        }
    }
    done
}

fn surrender(routine: u16, env: &mut dyn FactionRoutines) {
    let (valid, me) = env.caller();
    if valid != 1 || !env.object(me).is_some_and(|o| o.creature) || env.player_character(me) != 0 {
        return;
    }
    env.call(match routine {
        routine::ACTION_SURRENDER_TO_ENEMIES => FactionCall::SurrenderAction { creature: me },
        routine::SURRENDER_TO_ENEMIES => FactionCall::Surrender { creature: me, retain_buffs: false },
        _ => FactionCall::Surrender { creature: me, retain_buffs: true },
    });
}

#[cfg(test)]
#[path = "factions_handlers_tests.rs"]
mod handler_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_set_and_get_are_transposed() {
        let mut t = Table::new(3);
        assert_eq!(t.values.len(), 12);
        // (row 2, column 1) set: how faction 2 regards faction 1.
        t.set(2, 1, 7);
        assert_eq!(npc_reputation(&t, 1, 2), Some(7));
        assert_eq!(npc_reputation(&t, 2, 1), Some(100));
        // The player faction (0) asks the other way round; neither NPC: neutral.
        assert_eq!(npc_reputation(&t, 0, 0), Some(NEUTRAL));
        t.set(0, 2, 30);
        assert_eq!(npc_reputation(&t, 2, 0), Some(30));
        assert_eq!(npc_reputation(&t, 0, 2), Some(30));
        // Clamped; out of range ignored.
        t.set(1, 1, 300);
        assert_eq!(npc_reputation(&t, 1, 1), Some(100));
        t.set(1, 0, 5);
        t.set(4, 1, 5);
        assert_eq!(t.values.iter().filter(|&&v| v == 5).count(), 0);
    }

    struct World;

    impl Objects for World {
        fn exists(&self, id: u32) -> Option<bool> {
            Some(id < 10)
        }
        fn creator(&self, id: u32) -> Option<Option<u32>> {
            Some((id == 9).then_some(1))
        }
        fn faction(&self, id: u32) -> Option<Option<i32>> {
            Some(match id {
                1 | 2 => Some(1),
                3 => Some(2),
                4 => Some(0),
                _ => None,
            })
        }
        fn creature(&self, id: u32) -> Option<Option<bool>> {
            Some(matches!(id, 1..=4).then_some(id == 1 || id == 4))
        }
        fn faction_holder(&self, _: u32) -> Option<bool> {
            Some(false)
        }
    }

    #[test]
    fn reputation_follows_parties_and_factions() {
        let mut t = Table::new(2);
        t.set(2, 1, 0); // faction 2 hates faction 1
        t.set(1, 2, 0);
        // Party members like each other fully (1 and 4).
        assert_eq!(reputation(&t, &World, 1, 4, -1, 0), Some(100));
        // 3 (faction 2) regards 2 (faction 1): 0.
        assert_eq!(reputation(&t, &World, 3, 2, -1, 0), Some(0));
        // The area of effect 9 stands in for its creator 1.
        assert_eq!(reputation(&t, &World, 9, 4, -1, 0), Some(100));
        // A source that isn't there: neutral; a forced value wins.
        assert_eq!(reputation(&t, &World, 3, 20, -1, 0), Some(NEUTRAL));
        assert_eq!(reputation(&t, &World, 3, 2, 77, 0), Some(77));
        // An object of no faction: neutral.
        assert_eq!(reputation(&t, &World, 5, 3, -1, 0), Some(NEUTRAL));
    }
}
