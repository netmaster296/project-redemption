//! CSWSObject::UpdateEffectList(day, time) (from the creature's, placeable's and
//! door's AIUpdate): a walk over the effect list that
//! - ticks a regeneration effect (type 7): when the object is hurt (a creature: not dead, not
//! a party member at 0 hit points or below, its hit points below its maximum - or its Force
//! points below theirs when integer 4 is 0x36; another object: hit points below the maximum
//! and not dead) and the milliseconds since the last tick (integers 2-3, through the active
//! timer's SubtractWorldTimes) pass the interval (integer 1), a heal (type 39: the amount
//! integer 4, 1; instant; the regeneration's creator) is made with an id and applied, and the
//! tick time written
//! - ticks poison (35) and disease (5): the game's, not modelled (`EffectTicks::tick_poison`
//! and `tick_disease` answer Left)
//! - removes by id a temporary effect (duration type 1) whose expiry (GetExpiryTime) the time
//! has passed (CompareWorldTimes 1)
//!
//! and starts over from index 0 after a heal, a disease tick or a removal.
//!
//! The game keeps one pair of locals for the subtraction's result and the expiry read: a
//! regeneration whose last tick is in the future (SubtractWorldTimes refuses) compares its
//! interval with whatever the pair held (0 at first, the last expiry or elapsed time since).
//! `tick_list` keeps that pair too.

use crate::creature::{max_force_points, max_hit_points_virtual};
use crate::game_effect::{DURATION_BITS, DURATION_TEMPORARY};
use crate::world_timer::WorldTimer;
use crate::{Answer, EffectTicks, Need};

pub const TYPE_DISEASE: u16 = 5;
pub const TYPE_REGENERATE: u16 = 7;
pub const TYPE_POISON: u16 = 35;
pub const TYPE_HEAL: u16 = 39;
/// A regeneration's integer 4 that means Force points.
pub const REGENERATE_FORCE: i32 = 0x36;

/// One object's effect list as UpdateEffectList walks it.
pub trait TickWorld {
    type Effect: Copy;
    /// The object's active timer.
    fn timer(&self) -> Answer<WorldTimer>;
    /// The list as it is now.
    fn list(&self) -> Answer<Vec<Self::Effect>>;
    fn kind(&self, e: Self::Effect) -> u16;
    fn subtype(&self, e: Self::Effect) -> u16;
    fn id(&self, e: Self::Effect) -> u64;
    /// GetInteger(i) (Left where the effect hasn't it).
    fn int(&self, e: Self::Effect, i: usize) -> Answer<i32>;
    fn set_int(&mut self, e: Self::Effect, i: usize, value: i32);
    fn expiry(&self, e: Self::Effect) -> [u32; 2];
    /// AsSWSCreature answers.
    fn is_creature(&self) -> bool;
    /// The creature's GetDead; a party member at 0 hit points or below; its
    /// GetCurrentHitPoints(1) below its GetMaxHitPoints(1); its Force points below
    /// GetMaxForcePoints.
    fn dead(&self) -> Answer<bool>;
    fn party_down(&self) -> Answer<bool>;
    fn hurt(&self) -> Answer<bool>;
    fn force_hurt(&self) -> Answer<bool>;
    /// Not a creature: hit points below the maximum and not dead.
    fn object_hurt_alive(&self) -> Answer<bool>;
    /// The regeneration's heal, made and applied.
    fn heal(&mut self, regen: Self::Effect) -> Answer<()>;
    fn poison(&mut self, e: Self::Effect, now: (u32, u32)) -> Answer<()>;
    fn disease(&mut self, e: Self::Effect, now: (u32, u32)) -> Answer<()>;
    /// RemoveEffectById.
    fn remove_by_id(&mut self, id: u64) -> Answer<()>;
}

/// UpdateEffectList's walk on `t` at `now`.
pub fn tick_list<T: TickWorld + ?Sized>(t: &mut T, now: (u32, u32)) -> Answer<()> {
    let timer = t.timer()?;
    // The game's pair of locals (a day, a time), shared by the subtraction and the expiry read.
    let mut scratch = (0u32, 0u32);
    const MAX_TICK_STEPS: usize = 10_000;
    let mut i = 0usize;
    let mut steps = 0usize;
    loop {
        if steps >= MAX_TICK_STEPS {
            return Ok(());
        }
        steps += 1;
        let list = t.list()?;
        let Some(&e) = list.get(i) else { return Ok(()) };
        let mut restart = false;
        match t.kind(e) {
            TYPE_REGENERATE => {
                let last = (t.int(e, 2)? as u32, t.int(e, 3)? as u32);
                if let Some(elapsed) = timer.subtract_world_times(now, last) {
                    scratch = elapsed;
                }
                let wanted = if !t.is_creature() {
                    t.object_hurt_alive()?
                } else if t.dead()? || t.party_down()? {
                    false
                } else if t.int(e, 4)? == REGENERATE_FORCE {
                    t.force_hurt()?
                } else {
                    t.hurt()?
                };
                if wanted && (t.int(e, 1)? as u32) < scratch.1 {
                    t.heal(e)?;
                    t.set_int(e, 2, now.0 as i32);
                    t.set_int(e, 3, now.1 as i32);
                    restart = true;
                }
            }
            TYPE_POISON => t.poison(e, now)?,
            TYPE_DISEASE => {
                let due = (t.int(e, 3)? as u32, t.int(e, 4)? as u32);
                if timer.compare_world_times(now, due) >= 0 && t.is_creature() {
                    t.disease(e, now)?;
                    restart = true;
                }
            }
            _ => {}
        }
        if t.subtype(e) & DURATION_BITS == DURATION_TEMPORARY {
            let expiry = t.expiry(e);
            scratch = (expiry[0], expiry[1]);
            if timer.compare_world_times(now, scratch) == 1 {
                let id = t.id(e);
                t.remove_by_id(id)?;
                restart = true;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
        if restart {
            i = 0;
        }
    }
}

/// The heal a regeneration tick applies: CGameEffect(1), type 39, integers (the regeneration's
/// amount, its integer 4, 1), instant, SetCreator(the regeneration's creator), ApplyEffect
/// (not loading, no siblings). The regeneration's integers are read first (nothing is made
/// where the game would read past them).
pub fn regen_heal<W: EffectTicks + ?Sized>(w: &mut W, o: W::Object, regen: W::Effect) -> Answer<()> {
    let amount = w.effect_integer(regen, 0)?;
    let what = w.effect_integer(regen, 4)?;
    let creator = w.effect_creator(regen);
    let h = w.new_effect_with_id()?;
    w.set_effect_type(h, TYPE_HEAL);
    w.set_effect_integer(h, 0, amount);
    w.set_effect_integer(h, 1, what);
    w.set_effect_integer(h, 2, 1);
    let subtype = w.effect_subtype(h);
    w.set_effect_subtype(h, subtype & !DURATION_BITS);
    w.set_effect_creator(h, creator)?;
    w.apply_effect_nested(o, h, 0, 0)
}

/// An object's list over the full traits.
pub struct ObjectTicks<'a, W: EffectTicks + ?Sized> {
    pub w: &'a mut W,
    pub o: W::Object,
}

impl<W: EffectTicks + ?Sized> ObjectTicks<'_, W> {
    fn creature(&self) -> Answer<W::Creature> {
        self.w.object_creature(self.o)?.need()
    }
}

impl<W: EffectTicks + ?Sized> TickWorld for ObjectTicks<'_, W> {
    type Effect = W::Effect;
    fn timer(&self) -> Answer<WorldTimer> {
        self.w.object_timer(self.o)
    }
    fn list(&self) -> Answer<Vec<W::Effect>> {
        self.w.object_effects(self.o)
    }
    fn kind(&self, e: W::Effect) -> u16 {
        self.w.effect_type(e)
    }
    fn subtype(&self, e: W::Effect) -> u16 {
        self.w.effect_subtype(e)
    }
    fn id(&self, e: W::Effect) -> u64 {
        self.w.effect_id(e)
    }
    fn int(&self, e: W::Effect, i: usize) -> Answer<i32> {
        self.w.effect_integer(e, i)
    }
    fn set_int(&mut self, e: W::Effect, i: usize, value: i32) {
        self.w.set_effect_integer(e, i, value);
    }
    fn expiry(&self, e: W::Effect) -> [u32; 2] {
        self.w.effect_expiry(e)
    }
    fn is_creature(&self) -> bool {
        self.w.object_is_creature(self.o)
    }
    fn dead(&self) -> Answer<bool> {
        let c = self.creature()?;
        self.w.dead(c)
    }
    fn party_down(&self) -> Answer<bool> {
        let c = self.creature()?;
        Ok(self.w.party_member(c) != 0 && self.w.current_hit_points(c)? < 1)
    }
    fn hurt(&self) -> Answer<bool> {
        let c = self.creature()?;
        let max = max_hit_points_virtual(self.w, c, true)?;
        Ok(self.w.current_hit_points_alone(c)? < max)
    }
    fn force_hurt(&self) -> Answer<bool> {
        let c = self.creature()?;
        let s = self.w.creature_stats(c).need()?;
        let max = max_force_points(self.w, c)?;
        Ok(self.w.force_points(s) < max)
    }
    fn object_hurt_alive(&self) -> Answer<bool> {
        self.w.object_hurt_alive(self.o)
    }
    fn heal(&mut self, regen: W::Effect) -> Answer<()> {
        regen_heal(self.w, self.o, regen)
    }
    fn poison(&mut self, e: W::Effect, now: (u32, u32)) -> Answer<()> {
        self.w.tick_poison(self.o, e, now)
    }
    fn disease(&mut self, e: W::Effect, now: (u32, u32)) -> Answer<()> {
        self.w.tick_disease(self.o, e, now)
    }
    fn remove_by_id(&mut self, id: u64) -> Answer<()> {
        self.w.remove_effect_by_id_nested(self.o, id).map(|_| ())
    }
}

/// UpdateEffectList(day, time) on an object.
pub fn update_effect_list<W: EffectTicks + ?Sized>(w: &mut W, o: W::Object, now: (u32, u32)) -> Answer<()> {
    tick_list(&mut ObjectTicks { w, o }, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Left;

    /// A list as a model: (kind, subtype, id, ints, expiry).
    #[derive(Clone, Debug, PartialEq)]
    struct Entry {
        kind: u16,
        subtype: u16,
        id: u64,
        ints: Vec<i32>,
        expiry: [u32; 2],
    }

    struct Model {
        entries: Vec<Entry>,
        creature: bool,
        dead: bool,
        hurt: bool,
        calls: Vec<String>,
    }

    const TIMER: WorldTimer = WorldTimer { ms_per_day: 2_880_000, seconds_per_day: 2880 };

    impl TickWorld for Model {
        type Effect = u64;
        fn timer(&self) -> Answer<WorldTimer> {
            Ok(TIMER)
        }
        fn list(&self) -> Answer<Vec<u64>> {
            Ok(self.entries.iter().map(|e| e.id).collect())
        }
        fn kind(&self, e: u64) -> u16 {
            self.entries.iter().find(|x| x.id == e).unwrap().kind
        }
        fn subtype(&self, e: u64) -> u16 {
            self.entries.iter().find(|x| x.id == e).unwrap().subtype
        }
        fn id(&self, e: u64) -> u64 {
            e
        }
        fn int(&self, e: u64, i: usize) -> Answer<i32> {
            self.entries.iter().find(|x| x.id == e).unwrap().ints.get(i).copied().ok_or(Left)
        }
        fn set_int(&mut self, e: u64, i: usize, value: i32) {
            self.entries.iter_mut().find(|x| x.id == e).unwrap().ints[i] = value;
        }
        fn expiry(&self, e: u64) -> [u32; 2] {
            self.entries.iter().find(|x| x.id == e).unwrap().expiry
        }
        fn is_creature(&self) -> bool {
            self.creature
        }
        fn dead(&self) -> Answer<bool> {
            Ok(self.dead)
        }
        fn party_down(&self) -> Answer<bool> {
            Ok(false)
        }
        fn hurt(&self) -> Answer<bool> {
            Ok(self.hurt)
        }
        fn force_hurt(&self) -> Answer<bool> {
            Ok(false)
        }
        fn object_hurt_alive(&self) -> Answer<bool> {
            Ok(self.hurt && !self.dead)
        }
        fn heal(&mut self, regen: u64) -> Answer<()> {
            self.calls.push(format!("heal {regen}"));
            Ok(())
        }
        fn poison(&mut self, _e: u64, _now: (u32, u32)) -> Answer<()> {
            Err(Left)
        }
        /// ApplyDiseasePayload reschedules the next tick (here: a minute on).
        fn disease(&mut self, e: u64, now: (u32, u32)) -> Answer<()> {
            self.calls.push(format!("disease {e}"));
            self.set_int(e, 3, now.0 as i32);
            self.set_int(e, 4, now.1 as i32 + 60_000);
            Ok(())
        }
        fn remove_by_id(&mut self, id: u64) -> Answer<()> {
            self.calls.push(format!("remove {id}"));
            self.entries.retain(|x| x.id != id);
            Ok(())
        }
    }

    fn entry(kind: u16, subtype: u16, id: u64, ints: &[i32], expiry: [u32; 2]) -> Entry {
        Entry { kind, subtype, id, ints: ints.to_vec(), expiry }
    }

    #[test]
    fn expired_effects_go_and_the_walk_starts_over() {
        let now = (5, 1000);
        let mut m = Model {
            entries: vec![
                entry(10, 1, 1, &[], [5, 999]),
                entry(10, 2, 2, &[], [0, 0]),
                entry(22, 1, 3, &[], [5, 1000]),
                entry(36, 1, 4, &[], [4, 2_879_999]),
                entry(36, 1, 4, &[], [4, 2_879_999]),
                entry(48, 1, 5, &[], [6, 0]),
            ],
            creature: true,
            dead: false,
            hurt: false,
            calls: Vec::new(),
        };
        tick_list(&mut m, now).unwrap();
        // 1 expired; 3 expires at exactly now (not past: stays); 4 (both, by id); 5 later.
        assert_eq!(m.calls, ["remove 1", "remove 4"]);
        assert_eq!(m.entries.iter().map(|e| e.id).collect::<Vec<_>>(), [2, 3, 5]);
    }

    #[test]
    fn regeneration_ticks_when_hurt_and_the_interval_has_passed() {
        let now = (5, 10_000);
        let regen = |id: u64, last: (u32, u32)| entry(TYPE_REGENERATE, 2, id, &[3, 6000, last.0 as i32, last.1 as i32, 0, 0, 0, 0], [0; 2]);
        // 7 s since the last tick, a 6 s interval (in ms): a heal, the tick time written.
        let mut m = Model { entries: vec![regen(1, (5, 3000))], creature: true, dead: false, hurt: true, calls: Vec::new() };
        tick_list(&mut m, now).unwrap();
        assert_eq!(m.calls, ["heal 1"]);
        assert_eq!(&m.entries[0].ints[2..4], [5, 10_000]);
        // Not hurt: nothing; dead: nothing; 5 s only: nothing.
        for (hurt, dead, last) in [(false, false, (5, 3000)), (true, true, (5, 3000)), (true, false, (5, 5000))] {
            let mut m = Model { entries: vec![regen(1, last)], creature: true, dead, hurt, calls: Vec::new() };
            tick_list(&mut m, now).unwrap();
            assert!(m.calls.is_empty(), "{hurt} {dead} {last:?}");
        }
        // A placeable: its own hurt-and-alive check.
        let mut m = Model { entries: vec![regen(1, (5, 3000))], creature: false, dead: false, hurt: true, calls: Vec::new() };
        tick_list(&mut m, now).unwrap();
        assert_eq!(m.calls, ["heal 1"]);
        // The game's stale pair: a regeneration whose last tick is in the future compares its
        // interval with what the pair held - the expiry read of the temporary effect before it.
        let mut m = Model {
            entries: vec![entry(10, 1, 9, &[], [4, 2_000_000]), regen(1, (6, 0))],
            creature: true,
            dead: false,
            hurt: true,
            calls: Vec::new(),
        };
        tick_list(&mut m, now).unwrap();
        // The pair held (4, 2_000_000) from 9's expiry (not yet due: now is (5, 10_000)...
        // which is later: 9 goes, the walk restarts, then 9 is gone and the pair holds
        // (4, 2_000_000) still when 1's subtraction refuses: 6000 < 2_000_000, a heal.
        assert_eq!(m.calls, ["remove 9", "heal 1"]);
        // An integer the effect hasn't: left to the game.
        let mut m = Model { entries: vec![entry(TYPE_REGENERATE, 2, 1, &[3], [0; 2])], creature: true, dead: false, hurt: true, calls: Vec::new() };
        assert_eq!(tick_list(&mut m, now), Err(Left));
    }

    #[test]
    fn disease_ticks_when_due_and_poison_is_left() {
        let now = (5, 10_000);
        let mut m = Model {
            entries: vec![entry(TYPE_DISEASE, 2, 1, &[0, 0, 0, 5, 10_000, 0, 0, 0], [0; 2]), entry(TYPE_DISEASE, 2, 2, &[0, 0, 0, 5, 10_001, 0, 0, 0], [0; 2])],
            creature: true,
            dead: false,
            hurt: false,
            calls: Vec::new(),
        };
        tick_list(&mut m, now).unwrap();
        assert_eq!(m.calls, ["disease 1"]);
        let mut m = Model { entries: vec![entry(TYPE_POISON, 2, 1, &[0; 8], [0; 2])], creature: true, dead: false, hurt: false, calls: Vec::new() };
        assert_eq!(tick_list(&mut m, now), Err(Left));
    }

    #[test]
    fn tick_list_breaks_out_of_unbounded_restart_loops() {
        struct StickyExpiry;
        impl TickWorld for StickyExpiry {
            type Effect = u64;
            fn timer(&self) -> Answer<WorldTimer> { Ok(TIMER) }
            fn list(&self) -> Answer<Vec<u64>> { Ok(vec![1]) }
            fn kind(&self, _: u64) -> u16 { 10 }
            fn subtype(&self, _: u64) -> u16 { 1 } // Temporary
            fn id(&self, e: u64) -> u64 { e }
            fn int(&self, _: u64, _: usize) -> Answer<i32> { Err(Left) }
            fn set_int(&mut self, _: u64, _: usize, _: i32) {}
            fn expiry(&self, _: u64) -> [u32; 2] { [1, 0] } // Always expired
            fn is_creature(&self) -> bool { true }
            fn dead(&self) -> Answer<bool> { Ok(false) }
            fn party_down(&self) -> Answer<bool> { Ok(false) }
            fn hurt(&self) -> Answer<bool> { Ok(false) }
            fn force_hurt(&self) -> Answer<bool> { Ok(false) }
            fn object_hurt_alive(&self) -> Answer<bool> { Ok(false) }
            fn heal(&mut self, _: u64) -> Answer<()> { Ok(()) }
            fn poison(&mut self, _: u64, _: (u32, u32)) -> Answer<()> { Ok(()) }
            fn disease(&mut self, _: u64, _: (u32, u32)) -> Answer<()> { Ok(()) }
            fn remove_by_id(&mut self, _: u64) -> Answer<()> { Ok(()) } // Never removes -> would loop forever without cap
        }
        assert_eq!(tick_list(&mut StickyExpiry, (5, 0)), Ok(()));
    }
}
