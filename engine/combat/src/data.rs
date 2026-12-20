use crate::*;

/// The factor multiplies by: 3.321928 (1 / log10 2) as a float, widened.
const SLOT_FACTOR: f64 = 3.321928024291992;

/// log10(n) rounded to a float, when that float doesn't depend on the last bits of the C
/// runtime's log10 (the game's is MSVC's SSE2 one, Rust's the UCRT's: both within an ulp, and
/// the answer here is only given where 4 ulps either way round to the same float).
pub fn log10_as_float(n: i32) -> Option<f32> {
    let d = (n as f64).log10();
    if !d.is_finite() {
        return None;
    }
    if d == 0.0 {
        // log10(1): exactly 0 in any implementation.
        return Some(0.0);
    }
    let f = d as f32;
    let bits = d.to_bits();
    let near = |delta: i64| f64::from_bits((bits as i64 + delta) as u64) as f32;
    (near(-4) == f && near(4) == f).then_some(f)
}

/// 's arithmetic: log10(flags) as a float, times 3.321928, plus 0.5
/// stored as a float, rounded to the nearest integer with ties to even (frndint). For one bit
/// that is log2, but flags 2 and 4 both land in slot 2, a quirk the attack data lives with.
/// None for 0 or less and where
/// log10's float isn't certain.
pub fn slot_of(flags: i32) -> Option<i32> {
    if flags <= 0 {
        return None;
    }
    let log = log10_as_float(flags)?;
    let x = (log as f64 * SLOT_FACTOR + 0.5) as f32;
    let r = (x as f64).round_ties_even();
    (r.abs() < 2_147_483_648.0).then_some(r as i32)
}

pub fn damage_slot<W: Settings + ?Sized>(w: &mut W, flags: i32) -> Answer<i32> {
    if !w.floats_exact() {
        return Err(Left);
    }
    let slot = slot_of(flags).need()?;
    w.set_slot_global(slot);
    Ok(slot)
}

/// The damage field of a slot, where the game would write it: inside the attack data.
fn slot_field(slot: i32) -> Answer<AttackField> {
    let field = AttackField::Damage(slot);
    field.layout().need()?;
    Ok(field)
}

/// : the type's damage set to the amount (not below 0).
pub fn set_damage<W: Attacks + Settings + ?Sized>(w: &mut W, a: W::Attack, flags: u16, amount: i32) -> Answer<()> {
    let amount = amount.max(0);
    let slot = damage_slot(w, flags as i32)?;
    let field = slot_field(slot)?;
    w.attack_set(a, field, amount as u16 as u32);
    Ok(())
}

/// : the base damage's running total (slot 14): added when it's above 0
/// else set.
pub fn add_base_damage<W: Attacks + ?Sized>(w: &mut W, a: W::Attack, amount: i32) {
    let field = AttackField::Damage(14);
    let total = signed(w, a, field);
    let value = if total > 0 { total.wrapping_add(amount) } else { amount };
    w.attack_set(a, field, value as u16 as u32);
}

/// : the base damage's running total, sign-extended.
pub fn base_damage<W: Attacks + ?Sized>(w: &W, a: W::Attack) -> i32 {
    signed(w, a, AttackField::Damage(14))
}

/// CSWSCombatAttackData::AddDamage(flags, amount, add to the base total): to a
/// type that has damage above 0, added (at least 1); else set (not below 0).
pub fn add_damage<W: Attacks + Settings + ?Sized>(w: &mut W, a: W::Attack, flags: u16, amount: i32, total: bool) -> Answer<()> {
    let slot = damage_slot(w, flags as i32)?;
    let field = slot_field(slot)?;
    let current = signed(w, a, field);
    if current > 0 {
        let sum = current.wrapping_add(amount);
        w.attack_set(a, field, if sum < 1 { 1 } else { sum as u16 as u32 });
    } else {
        set_damage(w, a, flags, amount)?;
    }
    if total {
        add_base_damage(w, a, amount);
    }
    Ok(())
}

/// : the damage of every slot 0-13 that has some (0 or more), summed.
pub fn total_damage<W: Attacks + ?Sized>(w: &W, a: W::Attack) -> i32 {
    (0..DAMAGE_SLOTS - 1).map(|slot| signed(w, a, AttackField::Damage(slot))).filter(|&d| d > -1).fold(0i32, |s, d| s.wrapping_add(d))
}

/// CSWSCombatAttackData::GetDamage(flags): the damage of the first type the flags
/// have, in the game's order of bits (4-8, 3, 9-12, 0-2, 13), each from slot = its bit
/// sign-extended; 0 for none.
pub fn damage_of<W: Attacks + ?Sized>(w: &W, a: W::Attack, flags: u16) -> i32 {
    const ORDER: [i32; 14] = [4, 5, 6, 7, 8, 3, 9, 10, 11, 12, 0, 1, 2, 13];
    ORDER.iter().find(|&&bit| flags >> bit & 1 != 0).map_or(0, |&bit| signed(w, a, AttackField::Damage(bit)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_slots_round_half_to_even() {
        // log2(flag) + 0.5 lands on n + 0.5 for most single bits, and frndint rounds that to
        // the even neighbour: bludgeoning (1) is slot 0, but piercing (2) and slashing (4)
        // share slot 2.
        let slots: Vec<Option<i32>> = (0..16).map(|n| slot_of(1 << n)).collect();
        let expected = [0, 2, 2, 4, 4, 6, 6, 7, 8, 10, 10, 11, 12, 14, 14, 16];
        assert_eq!(slots, expected.map(Some).to_vec());
        assert_eq!(slot_of(0), None);
        assert_eq!(slot_of(-1), None);
    }

    #[test]
    fn mixed_flags_round_to_a_slot() {
        assert_eq!(slot_of(3), Some(2));
        assert_eq!(slot_of(7), Some(3));
        assert_eq!(slot_of(0x4007), Some(15));
        assert_eq!(slot_of(0x2007), Some(14));
    }

    #[test]
    fn log10_floats_are_only_given_when_certain() {
        let given = (1..=0xffffi32).filter(|&n| log10_as_float(n).is_some()).count();
        assert!(given > 0xff00, "{given}");
        assert_eq!(log10_as_float(1), Some(0.0));
        assert_eq!(log10_as_float(1000), Some(3.0));
    }
}
