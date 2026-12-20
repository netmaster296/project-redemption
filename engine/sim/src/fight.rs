//! A recording's fights in a replay: the
//! attacks the game resolved (the runtime `A` lines, `record_attacks = on`: ResolveAttack's
//! attacker, target and rand seed around it) drive the simulation's rounds.
//!
//! The rounds run as before (the round's timers, the attack actions, the delivery, the damage
//! handler, the deaths), with three things from the recording:
//! - **when**: an attack action reaches ResolveAttack only once the recording has the game's
//! next attack by that attacker (the attacks before the next recorded run are known); until
//! then it waits, as a paused round does
//! - **whom**: the game's target (the round's own target search can choose another)
//! - **the dice**: rand's seed is the game's when ResolveAttack starts (`RulesView::replay_seed`
//! `Calls::attack_resolving`), so the attack roll, the damage dice, the special attacks and the
//! client's animation pick roll what the game rolled. The seed when the simulation's resolver
//! returns is compared with the game's (`same_rand`): a difference is a resolver drawing
//! rand more or fewer times than the game's (or the creatures' state differing).
//!
//! Attacks by the cast path are counted and left: the
//! simulation's casts don't resolve attacks. An attack the simulation's attacker never gets to
//! (dead, casting, out of reach) is dropped once it is `STALE_MS` old.

use std::collections::{BTreeMap, VecDeque};

use tsl_nwscript::scriptlog::Attack;

/// A recorded attack the simulation hasn't resolved this long after the recording reached it is
/// dropped: two combat rounds.
pub const STALE_MS: u32 = 6000;

/// A recorded attack and its world time: the game's (the recording's), else when the replay
/// reached it.
type Waiting = (Attack, (u32, u32));

/// The attacks waiting for the simulation's rounds, by attacker.
#[derive(Clone, Debug, Default)]
pub struct Fights {
    pending: BTreeMap<u32, VecDeque<Waiting>>,
    pub stats: FightStats,
    /// The world time the replay's clock has reached (set as it passes): an attack the game
    /// resolved later (`Attack::time`) isn't reached yet, so the simulation's attacker can't
    /// resolve it before the game did. None (or an attack without a time): every attack added
    /// is reached.
    pub reached: Option<(u32, u32)>,
    /// TSL_FIGHT_TRACE set: what each attacker with a waiting attack did, tick by tick, since
    /// its last attack resolved (a diagnostic printed with each drop).
    pub watch: Option<BTreeMap<u32, Watch>>,
    /// Some attack carried the game's time (`Attack::time`): the recording says when each attack
    /// resolved, not only before which run.
    pub timed: bool,
}

/// What an attacker with a waiting attack did (`Fights::watch`).
#[derive(Clone, Debug, Default)]
pub struct Watch {
    /// Ticks by what they found: the queue's head action (hex kind), `dead`, `empty`.
    pub ticks: BTreeMap<String, u32>,
    /// The attack action out of range (a move queued), in range with the attack put back.
    pub out_of_range: u32,
    pub put_back: u32,
    /// How its moves ended.
    pub stops: BTreeMap<String, u32>,
}

impl Watch {
    pub fn summary(&self) -> String {
        let ticks: Vec<String> = self.ticks.iter().map(|(k, v)| format!("{k}:{v}")).collect();
        let stops: Vec<String> = self.stops.iter().map(|(k, v)| format!("{k}:{v}")).collect();
        format!("ticks [{}] out-of-range {} put-back {} stops [{}]", ticks.join(" "), self.out_of_range, self.put_back, stops.join(" "))
    }
}

/// How the recording's attacks went in the simulation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FightStats {
    /// `A` lines read (every caller).
    pub recorded: u64,
    /// The cast path's (left to the casts).
    pub cast_path: u64,
    /// Resolved by the simulation's round with the game's seed.
    pub replayed: u64,
    /// Of those, rand's seed after the simulation's resolver was the game's.
    pub same_rand: u64,
    /// Replayed against the game's target where the action had another.
    pub retargeted: u64,
    /// Dropped: the simulation's attacker didn't get to them in time.
    pub dropped: u64,
    /// A few attacks whose rand use differed: attacker, target, the seeds.
    pub examples: Vec<String>,
}

impl Fights {
    /// The attacker's watch, if tracing and it has a waiting attack.
    pub fn watching(&mut self, attacker: u32) -> Option<&mut Watch> {
        if !self.pending.get(&attacker).is_some_and(|q| !q.is_empty()) {
            return None;
        }
        self.watch.as_mut().map(|w| w.entry(attacker).or_default())
    }

    /// The attacks recorded before (or during) the next run, reached at `now`: each stamped
    /// with the world time the game resolved it at where the recording has it (`Attack::time`),
    /// else with `now`.
    pub fn add(&mut self, attacks: &[Attack], now: (u32, u32)) {
        for a in attacks {
            self.stats.recorded += 1;
            if a.via == b'c' {
                self.stats.cast_path += 1;
                continue;
            }
            self.timed |= a.time.is_some();
            self.pending.entry(a.attacker).or_default().push_back((*a, a.time.unwrap_or(now)));
        }
    }

    /// Drops the attacker's attacks older than `STALE_MS` at `now` (`age` gives how long ago
    /// a time was, None for a time not yet reached); the dropped ones come back.
    pub fn expire(&mut self, attacker: u32, age: impl Fn((u32, u32)) -> Option<u32>) -> Vec<Waiting> {
        let mut dropped = Vec::new();
        let Some(queue) = self.pending.get_mut(&attacker) else { return dropped };
        while let Some((_, at)) = queue.front() {
            if age(*at).is_some_and(|ms| ms > STALE_MS) {
                dropped.extend(queue.pop_front());
                self.stats.dropped += 1;
            } else {
                break;
            }
        }
        dropped
    }

    /// Drops the attacker's next attack at once (its target is not there to be attacked): the
    /// attack and its time come back, as from `expire`.
    pub fn drop_next(&mut self, attacker: u32) -> Option<Waiting> {
        let dropped = self.pending.get_mut(&attacker)?.pop_front()?;
        self.stats.dropped += 1;
        Some(dropped)
    }

    /// Whether the replay's clock has reached the attack's recorded time (a time of day is
    /// below a day's length, so (day, ms) order as tuples).
    fn is_reached(&self, a: &Attack) -> bool {
        match (a.time, self.reached) {
            (Some(at), Some(now)) => at <= now,
            _ => true,
        }
    }

    /// The attacker's next recorded attack, if the recording has reached one.
    pub fn next(&self, attacker: u32) -> Option<Attack> {
        self.pending.get(&attacker).and_then(|q| q.front()).map(|(a, _)| *a).filter(|a| self.is_reached(a))
    }

    /// The attacker's next recorded attack and its time, reached or not.
    pub fn upcoming(&self, attacker: u32) -> Option<(Attack, (u32, u32))> {
        self.pending.get(&attacker).and_then(|q| q.front()).copied()
    }

    /// Takes the attacker's next attack (to resolve), if reached.
    pub fn take(&mut self, attacker: u32) -> Option<Waiting> {
        self.next(attacker)?;
        self.pending.get_mut(&attacker).and_then(VecDeque::pop_front)
    }

    /// Puts an attack back at the front (the round didn't get to ResolveAttack).
    pub fn put_back(&mut self, attack: Attack, at: (u32, u32)) {
        self.pending.entry(attack.attacker).or_default().push_front((attack, at));
    }

    /// Notes a resolved attack: the seed the simulation's resolver left.
    pub fn resolved(&mut self, attack: &Attack, seed_after: u32, retargeted: bool) {
        if let Some(w) = self.watch.as_mut() {
            w.remove(&attack.attacker);
        }
        self.stats.replayed += 1;
        self.stats.retargeted += retargeted as u64;
        if seed_after == attack.seed_out {
            self.stats.same_rand += 1;
        } else if self.stats.examples.len() < 4 {
            self.stats.examples.push(format!(
                "{:#x} on {:#x}: seed {:08x} -> game {:08x}, sim {seed_after:08x}",
                attack.attacker, attack.target, attack.seed_in, attack.seed_out
            ));
        }
    }

    /// Attacks still waiting.
    pub fn left(&self) -> u64 {
        self.pending.values().map(|q| q.len() as u64).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_time_stamps_the_attack_and_holds_it_until_the_clock_reaches_it() {
        let mut f = Fights::default();
        let timed = |seed, ms| Attack { time: Some((0xeb, ms)), ..attack(1, 2, seed, b'a') };
        // Added (with the next run) at 5,000 ms; the game resolved them at 4,200 and 4,900.
        f.reached = Some((0xeb, 4000));
        f.add(&[timed(10, 4200), timed(20, 4900)], (0xeb, 5000));
        assert_eq!((f.next(1), f.take(1).map(|(a, _)| a.seed_in)), (None, None));
        f.reached = Some((0xeb, 4200));
        let (a, at) = f.take(1).unwrap();
        assert_eq!((a.seed_in, at), (10, (0xeb, 4200)));
        assert_eq!(f.next(1), None);
        // Past midnight is later.
        f.reached = Some((0xec, 0));
        assert_eq!(f.next(1).map(|a| a.seed_in), Some(20));
        // Staleness counts from the game's time: 6.1 s after 4,900.
        f.expire(1, |at| Some(11_000 - at.1));
        assert_eq!((f.next(1), f.stats.dropped), (None, 1));
        // An untimed attack is reached when added, stamped with `now`, whatever the clock.
        f.reached = Some((0, 0));
        f.add(&[attack(3, 4, 30, b'a')], (0xeb, 7000));
        assert_eq!(f.take(3).map(|(a, at)| (a.seed_in, at)), Some((30, (0xeb, 7000))));
    }

    fn attack(attacker: u32, target: u32, seed: u32, via: u8) -> Attack {
        Attack { attacker, target, seed_in: seed, seed_out: seed + 1, via, time: None }
    }

    #[test]
    fn attacks_wait_per_attacker_in_order_and_go_stale() {
        let mut f = Fights::default();
        f.add(&[attack(1, 2, 10, b'a'), attack(2, 1, 20, b'a'), attack(1, 3, 30, b'a'), attack(1, 2, 40, b'c')], (0, 1000));
        assert_eq!((f.stats.recorded, f.stats.cast_path, f.left()), (4, 1, 3));
        assert_eq!(f.next(1).map(|a| a.seed_in), Some(10));
        let (a, at) = f.take(1).unwrap();
        f.put_back(a, at);
        assert_eq!(f.take(1).map(|(a, _)| a.seed_in), Some(10));
        f.resolved(&a, 11, false);
        f.resolved(&attack(1, 3, 30, b'a'), 99, true);
        assert_eq!((f.stats.replayed, f.stats.same_rand, f.stats.retargeted, f.stats.examples.len()), (2, 1, 1, 1));
        // 7 s later, the attacker's waiting attack is dropped; the other attacker's stays until asked.
        f.expire(1, |at| Some(8000 - at.1));
        assert_eq!((f.next(1), f.stats.dropped, f.left()), (None, 1, 1));
        f.expire(2, |at| Some(1000u32.saturating_sub(at.1)));
        assert_eq!(f.next(2).map(|a| a.target), Some(1));
    }
}
