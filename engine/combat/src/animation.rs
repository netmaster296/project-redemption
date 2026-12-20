use crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationInputs {
    pub sized: bool,
    pub target_present: bool,
    /// True when the target is a creature whose model is sized (`MODELTYPE` S or L: droids, beasts, turrets).
    /// Matches vanilla : non-duel strikes are used whenever EITHER combatant is sized.
    pub target_sized: bool,
    pub weapon_class: u8,
    pub variants: (u32, u32),
    pub has_feat_cf: bool,
    pub level: u8,
    pub has_animation_11a: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picked {
    pub row: i32,
    pub variants: (u32, u32),
}

/// The animation kind of a choreographed (lightsaber) attack.
pub const KIND_CHOREOGRAPHED: u16 = 0x277d;

/// The .rdata tables of rows (three or five shorts each), by weapon class.
const POWER_ONE: [i32; 3] = [0x71, 0x188, 0x189];
const FLURRY_ONE: [i32; 3] = [0x72, 0x18a, 0x18b];
const CRITICAL_ONE: [i32; 3] = [0x73, 0x18c, 0x18d];
const PLAIN_ONE: [i32; 5] = [0x7a, 0x7b, 0x19a, 0x19b, 0x19c];
const POWER_DOUBLE: [i32; 3] = [0x9a, 0x19d, 0x19e];
const FLURRY_DOUBLE: [i32; 3] = [0x9b, 0x19f, 0x1a0];
const CRITICAL_DOUBLE: [i32; 3] = [0x9c, 0x1a1, 0x1a2];
const PLAIN_DOUBLE: [i32; 5] = [0xa3, 0xa4, 0x1af, 0x1b0, 0x1b1];
const POWER_TWO: [i32; 3] = [0xc3, 0x1b2, 0x1b3];
const FLURRY_TWO: [i32; 3] = [0xc4, 0x1b4, 0x1b5];
const CRITICAL_TWO: [i32; 3] = [0xc5, 0x1b6, 0x1b7];
const PLAIN_TWO: [i32; 5] = [0xcc, 0xcd, 0x1c4, 0x1c5, 0x1c6];
const POWER_UNARMED: [i32; 3] = [0x1ee, 0x1ef, 0x1f0];
const FLURRY_UNARMED: [i32; 3] = [0x1f1, 0x1f2, 0x1f3];
const CRITICAL_UNARMED: [i32; 3] = [0x1f4, 0x1f5, 0x1f6];
const PLAIN_UNARMED: [i32; 5] = [0x209, 0x20a, 0x20b, 0x20c, 0x20d];

/// : the special attack is one of three (a feat ladder).
fn one_of(special: u16, feats: [u16; 3]) -> bool {
    feats.contains(&special)
}

/// `rand % n` for a positive n (rand is never negative).
fn rand_mod<W: tsl_rules::Server + ?Sized>(w: &mut W, n: i32) -> Answer<i32> {
    Ok(rand(w)? % n)
}

/// : the variant - for a choreographed attack without
/// a target a d5 rerolled while it repeats the last one, else a coin.
fn pick_variant<W: tsl_rules::Server + ?Sized>(w: &mut W, kind: u16, target_present: bool, last: u32) -> Answer<u32> {
    let v = if kind == KIND_CHOREOGRAPHED && !target_present {
        let mut v = last;
        while v == last {
            v = rand_mod(w, 5)? as u32;
        }
        v
    } else {
        rand_mod(w, 2)? as u32
    };
    Ok(v)
}

/// with the variant just picked:
/// the row (0 for none).
fn pick_row<W: tsl_rules::Server + ?Sized>(w: &mut W, kind: u16, special: u16, target_present: bool, variant: u32, i: AnimationInputs) -> Answer<i32> {
    let v = variant as i32;
    let class = i.weapon_class;
    if special == 0 || i.sized {
        if kind == KIND_CHOREOGRAPHED {
            if !target_present {
                return Ok(match class {
                    1 => (v & 1) + 0x57,
                    2 => v + 0x5e,
                    3 => v + 0x87,
                    4 => v + 0xb0,
                    8 => {
                        if !i.has_feat_cf {
                            (v & 1) + 0xf7
                        } else {
                            let n = if i.level < 10 {
                                if i.level < 7 {
                                    if i.level > 3 { 3 } else { 2 }
                                } else {
                                    4
                                }
                            } else {
                                5
                            };
                            v % n + 0x1dd
                        }
                    }
                    _ => 0,
                });
            }
            if !i.sized {
                return Ok(match class {
                    1 => v + 0x57,
                    2 => v + 0x7d,
                    3 => v + 0xa6,
                    4 => v + 0xcf,
                    8 => v + if i.has_feat_cf { 0x20f } else { 0xf7 },
                    _ => 0,
                });
            }
            return Ok(v + if i.has_animation_11a { 0x11a } else { 0x114 });
        }
        if i.sized {
            return Ok(v + 0x114);
        }
        let r = rand_mod(w, 5)? as usize;
        return Ok(match class {
            1 => v + 0x57,
            2 => PLAIN_ONE[r],
            3 => PLAIN_DOUBLE[r],
            4 => PLAIN_TWO[r],
            8 => {
                if !i.has_feat_cf {
                    v + 0xf7
                } else {
                    PLAIN_UNARMED[r]
                }
            }
            _ => 0,
        });
    }
    if one_of(special, [0x51, 0x13, 8]) {
        let r = rand_mod(w, 3)? as usize;
        return Ok(match class {
            1 => 0x57,
            2 => POWER_ONE[r],
            3 => POWER_DOUBLE[r],
            4 => POWER_TWO[r],
            8 => POWER_UNARMED[r],
            _ => 0,
        });
    }
    if one_of(special, [0x35, 0x5b, 0xb]) {
        let r = rand_mod(w, 3)? as usize;
        return Ok(match class {
            1 => 0x58,
            2 => FLURRY_ONE[r],
            3 => FLURRY_DOUBLE[r],
            4 => FLURRY_TWO[r],
            8 => FLURRY_UNARMED[r],
            _ => 0,
        });
    }
    if one_of(special, [0x53, 0x11, 0x1c]) {
        let r = rand_mod(w, 3)? as usize;
        return Ok(match class {
            1 => 0x57,
            2 => CRITICAL_ONE[r],
            3 => CRITICAL_DOUBLE[r],
            4 => CRITICAL_TWO[r],
            8 => CRITICAL_UNARMED[r],
            _ => 0,
        });
    }
    if special == 0xdc {
        return Ok(0x232);
    }
    if one_of(special, [0x67, 0x66, 0x65]) {
        return Ok(match class {
            2 => 0x182,
            3 => 0x183,
            4 => 0x184,
            _ => 0,
        });
    }
    Ok(0)
}

pub fn pick<W: tsl_rules::Server + ?Sized>(w: &mut W, kind: u16, special: u16, forced: u32, forced_animation: u32, i: AnimationInputs) -> Answer<Picked> {
    if forced != 0 {
        return Ok(Picked { row: forced_animation as i32, variants: i.variants });
    }
    let target_present = i.target_present && (i.sized || i.target_sized);
    let variant = pick_variant(w, kind, target_present, i.variants.1)?;
    let row = pick_row(w, kind, special, target_present, variant, i)?;
    Ok(Picked { row, variants: (variant, variant) })
}

/// The row's label: the number as text (CExoString(int)).
pub fn label(row: i32) -> Vec<u8> {
    row.to_string().into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_decimal() {
        assert_eq!(label(0x57), b"87".to_vec());
        assert_eq!(label(0), b"0".to_vec());
    }
}
