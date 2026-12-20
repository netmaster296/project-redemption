//! - **Choreographed** (a lightsaber duel's animations): both creatures hold a melee weapon in
//! the right hand (a base item that isn't ranged and whose wield type is neither 1 nor 8), or
//! both hold nothing there and have feat 0xcf.
//! - **Desired range**: 1.4 choreographed, else 1.6 plus both creatures'
//! appearance.2da HITRADIUS, each sum stored as a float.
//! - **Maximum range** (melee): choreographed, GetUseRange's 1.4 for a creature plus 0.1; else
//! the desired range (unchoreographed) plus 0.5; both addends doubles ( is 0.1f widened
//! 0.5), the x87 sums stored as floats.

use tsl_rules::BaseItemField;
use tsl_rules::combat::held;
use tsl_rules::stats::{SLOT_RIGHT, has_feat};

use crate::*;

/// The constants: 1.4 (choreographed, and GetUseRange's for a creature), 1.6, 0.5, 0.1.
pub const CHOREOGRAPHED_RANGE: f32 = 1.4;
pub const DESIRED_BASE: f32 = 1.6;
const MAX_EXTRA: f64 = 0.5;
const USE_RANGE_EXTRA: f32 = 0.1;
/// The feat that makes unarmed fighters duel (0xcf).
pub const FEAT_UNARMED_DUEL: u16 = 0xcf;

/// The right hand's weapon fits a duel: a base item not ranged, wield type not 1 or 8.
/// None: nothing held.
fn duel_weapon<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<Option<bool>> {
    let Some(item) = held(w, c, SLOT_RIGHT)? else { return Ok(None) };
    let base = w.item_base(item)?.need()?;
    let wield = w.base_field(base, BaseItemField::WieldType) as u8;
    let ranged = w.base_field(base, BaseItemField::Ranged) as u8;
    Ok(Some(ranged == 0 && wield != 1 && wield != 8))
}

/// CSWSCombatRound::ResolveChoreographedState(target) for the creature's round.
pub fn resolve_choreographed_state<W: CombatWorld + ?Sized>(w: &W, c: W::Creature, target: u32) -> Answer<bool> {
    let victim = match w.object_by_id(target)? {
        Some(o) => w.object_creature(o)?,
        None => None,
    };
    match duel_weapon(w, c)? {
        Some(fits) => {
            if !fits {
                return Ok(false);
            }
            let Some(victim) = victim else { return Ok(false) };
            Ok(duel_weapon(w, victim)? == Some(true))
        }
        None => {
            let stats = w.creature_stats(c).need()?;
            if !has_feat(w, stats, FEAT_UNARMED_DUEL) {
                return Ok(false);
            }
            let Some(victim) = victim else { return Ok(false) };
            if held(w, victim, SLOT_RIGHT)?.is_some() {
                return Ok(false);
            }
            let theirs = w.creature_stats(victim).need()?;
            Ok(has_feat(w, theirs, FEAT_UNARMED_DUEL))
        }
    }
}

/// CSWSCreature::DesiredAttackRange(target, choreographed) for a creature target (None for a
/// target that isn't one: a door's or placeable's comes from GetUseRange, not standalone here).
pub fn desired_attack_range<W: CombatWorld + ?Sized>(w: &W, c: W::Creature, target: u32, choreographed: bool) -> Answer<Option<f32>> {
    let Some(o) = w.object_by_id(target)? else { return Ok(None) };
    let Some(victim) = w.object_creature(o)? else { return Ok(None) };
    if choreographed {
        return Ok(Some(CHOREOGRAPHED_RANGE));
    }
    Ok(Some(sum_radii(w.hit_radius(c)?, w.hit_radius(victim)?)))
}

/// 1.6 plus the two HITRADIUS entries, each sum a float.
pub fn sum_radii(own: f32, theirs: f32) -> f32 {
    let first = DESIRED_BASE + own;
    first + theirs
}

/// CSWSCreature::MaxAttackRange(target, choreographed, 0) without a ranged weapon, for a
/// creature target (None for another).
pub fn max_melee_range<W: CombatWorld + ?Sized>(w: &W, c: W::Creature, target: u32, choreographed: bool) -> Answer<Option<f32>> {
    if choreographed {
        let Some(o) = w.object_by_id(target)? else { return Ok(None) };
        if w.object_creature(o)?.is_none() {
            return Ok(None);
        }
        return Ok(Some((CHOREOGRAPHED_RANGE as f64 + USE_RANGE_EXTRA as f64) as f32));
    }
    Ok(desired_attack_range(w, c, target, false)?.map(melee_max_of))
}

/// MaxAttackRange's melee sum: the desired range plus 0.5 (a double), stored as a float.
pub fn melee_max_of(desired: f32) -> f32 {
    (desired as f64 + MAX_EXTRA) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_from_the_constants() {
        // Two creatures of hit radius 0.6: 1.6 + 0.6 + 0.6 desired, half a metre more at most.
        let desired = sum_radii(0.6, 0.6);
        assert_eq!(desired, (1.6f32 + 0.6f32) + 0.6f32);
        assert_eq!(melee_max_of(desired), (desired as f64 + 0.5) as f32);
        assert!((melee_max_of(desired) - 3.3).abs() < 1e-6);
        // Choreographed: GetUseRange's 1.4 for a creature plus 0.1.
        assert!(((CHOREOGRAPHED_RANGE as f64 + USE_RANGE_EXTRA as f64) as f32 - 1.5).abs() < 1e-6);
    }
}
