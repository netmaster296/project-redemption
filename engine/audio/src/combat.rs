//! Combat sounds: the weapon swing, hit, parry and clash one-shots ("Combat
//! sounds"). weaponsounds.2da has a row per baseitems.2da WeaponMatType
//! and columns Cloth0/1, Leather0/1, Armor0/1, ForceField0/1, Metal0/1
//! Wood0/1, Stone0/1 (the target's material), Parry0/1, SwingShort0-2, SwingLong0-2
//! SwingTwirl0-2, Clash0/1 and PitchOffset.

use tsl_formats::twoda::TwoDA;

/// The priority group of weapon sounds (Play3DOneShotSound's 0xf).
pub const GROUP: u8 = 15;
/// The height added to the attacker's z.
pub const RAISE: f32 = 1.5;

/// A sound to play: the resref and the pitch variance.
#[derive(Clone, Debug, PartialEq)]
pub struct OneShot {
    pub sound: String,
    pub pitch_variance: f32,
}

/// The animation events of the swing sounds and how many sounds each chooses from.
pub const SWING_EVENTS: [(&str, u32); 5] = [("SwingShort", 3), ("SwingLong", 3), ("SwingTwirl", 3), ("Clash", 2), ("HitParry", 2)];

/// The count of an event name (case-insensitive), None for any other event.
pub fn swing_count(event: &str) -> Option<u32> {
    SWING_EVENTS.iter().find(|(n, _)| n.eq_ignore_ascii_case(event)).map(|e| e.1)
}

fn cell(t: &TwoDA, row: usize, column: &str) -> Option<String> {
    t.get(row, column).map(str::trim).filter(|s| !s.is_empty() && *s != "****").map(str::to_ascii_lowercase)
}

#[derive(Debug, Default)]
pub struct WeaponSounds {
    table: Option<TwoDA>,
}

impl WeaponSounds {
    pub fn from_2da(t: TwoDA) -> WeaponSounds {
        WeaponSounds { table: Some(t) }
    }

    /// GetFLOATEntry(row, PitchOffset), 0 when the cell is empty.
    pub fn pitch_offset(&self, row: u32) -> f32 {
        self.table.as_ref().and_then(|t| cell(t, row as usize, "pitchoffset")).and_then(|v| v.parse().ok()).unwrap_or(0.0)
    }

    /// The cell `name` of `row` as a one-shot (the name has its digit on already).
    pub fn sound(&self, row: u32, name: &str) -> Option<OneShot> {
        let t = self.table.as_ref()?;
        Some(OneShot { sound: cell(t, row as usize, name)?, pitch_variance: self.pitch_offset(row) })
    }

    /// sound: `<event><digit>`.
    pub fn swing(&self, row: u32, event: &str, digit: u32) -> Option<OneShot> {
        self.sound(row, &format!("{event}{digit}"))
    }

    /// PlayHitSound's parry sound.
    pub fn parry(&self, row: u32, digit: u32) -> Option<OneShot> {
        self.sound(row, &format!("parry{digit}"))
    }

    /// PlayHitSound's hit sound: `<material><digit>`.
    pub fn hit(&self, row: u32, material: &str, digit: u32) -> Option<OneShot> {
        self.sound(row, &format!("{material}{digit}"))
    }
}

/// Canonical KOTOR II `baseitems.2da` row indices for lightsabers.
pub const BASE_ITEM_LIGHTSABER: u32 = 8;
pub const BASE_ITEM_DOUBLE_LIGHTSABER: u32 = 9;
pub const BASE_ITEM_SHORT_LIGHTSABER: u32 = 10;

/// Canonical KOTOR II `weaponsounds.2da` row index (`WeaponMatType`) for all lightsabers.
pub const WEAPON_MAT_LIGHTSABER: u32 = 1;

/// An equipped item as the sound code reads it: baseitems.2da row, WeaponMatType, ArmorType.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemSound {
    pub base_item: u32,
    pub weapon_mat_type: u32,
    pub armor_type: String,
}

/// Returns `true` for all three KOTOR II lightsaber base items:
/// single (`8`), double-bladed (`9`), and short (`10`).
pub fn is_lightsaber(base_item: u32) -> bool {
    matches!(base_item, BASE_ITEM_LIGHTSABER | BASE_ITEM_DOUBLE_LIGHTSABER | BASE_ITEM_SHORT_LIGHTSABER)
}

/// Returns `true` for a double-bladed lightsaber (`baseitems.2da` row `9`).
pub fn is_double_bladed_lightsaber(base_item: u32) -> bool {
    base_item == BASE_ITEM_DOUBLE_LIGHTSABER
}

/// Base items 8, 9 and 10, the lightsabers: on the left-hand item.
pub fn is_left_saber(base_item: u32) -> bool {
    is_lightsaber(base_item)
}

/// Guarantees single (`8`), double-bladed (`9`), and short (`10`) lightsabers always map to
/// `weaponsounds.2da` row `1` (`Lightsaber`), even if a table override leaves `WeaponMatType` zero/blank.
pub fn effective_weapon_mat_type(base_item: u32, raw_mat_type: u32) -> u32 {
    if is_lightsaber(base_item) {
        WEAPON_MAT_LIGHTSABER
    } else {
        raw_mat_type
    }
}

/// weapon row.
pub fn swing_row(right: Option<&ItemSound>, left: Option<&ItemSound>) -> u32 {
    let mut row = right.map_or(0, |i| effective_weapon_mat_type(i.base_item, i.weapon_mat_type));
    if let Some(l) = left
        && is_left_saber(l.base_item)
    {
        row = effective_weapon_mat_type(l.base_item, l.weapon_mat_type);
    }
    row
}

/// The attack kind and the creature's weapon class decide the hand
/// PlayHitSound reads: slot 0x10 for kind 1 or 6 or class 3, 0x20 for kind 2, else slot 0.
pub fn hit_hand(attack_kind: u8, weapon_class: u8) -> Option<u32> {
    if attack_kind == 1 || attack_kind == 6 || weapon_class == 3 {
        Some(0x10)
    } else if attack_kind == 2 {
        Some(0x20)
    } else {
        None
    }
}

/// Resolves the equipped [`ItemSound`] that struck a hit. For two-handed double-bladed lightsabers
/// (equipped in slot `0x10` with `left == None`), off-end strikes (`attack_kind == 2`) cleanly fall
/// back to the right-hand double-bladed lightsaber instead of unarmed (`None` -> row `0`).
pub fn hit_item<'a>(
    attack_kind: u8,
    weapon_class: u8,
    right: Option<&'a ItemSound>,
    left: Option<&'a ItemSound>,
) -> Option<&'a ItemSound> {
    match hit_hand(attack_kind, weapon_class)? {
        0x10 => right,
        0x20 => left.or_else(|| right.filter(|r| is_double_bladed_lightsaber(r.base_item))),
        _ => None,
    }
}

/// PlayHitSound's weapon row: the appearance's natural weapon when not 0, else the hand's item.
pub fn hit_row(natural_weapon: i32, hand_item: Option<&ItemSound>) -> u32 {
    if natural_weapon != 0 {
        natural_weapon as u32
    } else {
        hand_item.map_or(0, |i| effective_weapon_mat_type(i.base_item, i.weapon_mat_type))
    }
}

/// What PlayHitSound knows of a creature target.
#[derive(Clone, Debug, Default)]
pub struct CreatureTarget {
    pub force_shield: bool,
    pub flag_c: bool,
    pub flag_14: bool,
    pub flag_10: bool,
    /// appearancesndset.2da ArmorType of its SoundAppType row.
    pub appearance_armor: Option<String>,
    /// The base item in slot 2 (its ArmorType).
    pub body_armor: Option<ItemSound>,
}

/// The material word of a creature target.
pub fn creature_material(t: &CreatureTarget) -> String {
    if t.force_shield {
        return "forcefield".into();
    }
    if t.flag_c || t.flag_14 {
        return "stone".into();
    }
    if t.flag_10 {
        return "wood".into();
    }
    let mut m = t.appearance_armor.clone().filter(|s| !s.is_empty() && s != "****");
    if m.is_none() {
        m = t.body_armor.as_ref().map(|i| i.armor_type.clone()).filter(|s| !s.is_empty() && s != "****");
    }
    m.unwrap_or_else(|| "leather".into()).to_ascii_lowercase()
}

/// The raised position of a weapon sound.
pub fn raised(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[1], p[2] + RAISE]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> WeaponSounds {
        let cols: Vec<String> = ["label", "pitchoffset", "leather0", "leather1", "parry0", "parry1", "swingshort0", "swingshort1", "swingshort2", "clash0", "clash1", "hitparry0", "hitparry1"].iter().map(|s| s.to_string()).collect();
        let mut t = TwoDA::new(cols);
        let row = |l: &str, p: &str, rest: [&str; 11]| {
            let mut v = vec![l.to_string(), p.to_string()];
            v.extend(rest.iter().map(|s| s.to_string()));
            v
        };
        t.push_row("0", row("Unarmed", "****", ["u_l0", "u_l1", "u_p0", "u_p1", "u_s0", "u_s1", "u_s2", "u_c0", "u_c1", "u_h0", "u_h1"]));
        t.push_row("1", row("Saber", "0.1", ["s_l0", "s_l1", "s_p0", "s_p1", "s_s0", "s_s1", "s_s2", "s_c0", "s_c1", "s_h0", "s_h1"]));
        WeaponSounds::from_2da(t)
    }

    fn item(b: u32, w: u32, a: &str) -> ItemSound {
        ItemSound { base_item: b, weapon_mat_type: w, armor_type: a.into() }
    }

    #[test]
    fn the_events_pick_among_three_swings_or_two_clashes() {
        assert_eq!(swing_count("swingshort"), Some(3));
        assert_eq!(swing_count("SwingTwirl"), Some(3));
        assert_eq!(swing_count("Clash"), Some(2));
        assert_eq!(swing_count("HitParry"), Some(2));
        assert_eq!(swing_count("hit"), None);
    }

    #[test]
    fn a_swing_is_the_events_name_and_digit_in_the_weapons_row() {
        let w = table();
        assert_eq!(w.swing(1, "SwingShort", 2).unwrap(), OneShot { sound: "s_s2".into(), pitch_variance: 0.1 });
        assert_eq!(w.swing(0, "SwingShort", 0).unwrap().pitch_variance, 0.0);
        assert_eq!(w.swing(1, "swinglong", 0), None);
        assert_eq!(w.parry(1, 1).unwrap().sound, "s_p1");
        assert_eq!(w.hit(1, "leather", 0).unwrap().sound, "s_l0");
        assert_eq!(w.hit(1, "stone", 0), None);
    }

    #[test]
    fn a_left_hand_saber_takes_the_swing_row_over_the_right_hand() {
        let r = item(2, 2, "");
        assert_eq!(swing_row(Some(&r), None), 2);
        assert_eq!(swing_row(Some(&r), Some(&item(4, 5, ""))), 2);
        assert_eq!(swing_row(Some(&r), Some(&item(8, 1, ""))), 1);
        assert_eq!(swing_row(Some(&r), Some(&item(10, 1, ""))), 1);
        assert_eq!(swing_row(None, None), 0);
    }

    #[test]
    fn the_hit_reads_the_hand_the_attack_kind_names() {
        assert_eq!(hit_hand(1, 0), Some(0x10));
        assert_eq!(hit_hand(6, 0), Some(0x10));
        assert_eq!(hit_hand(5, 3), Some(0x10));
        assert_eq!(hit_hand(2, 0), Some(0x20));
        assert_eq!(hit_hand(7, 0), None);
        assert_eq!(hit_row(4, Some(&item(1, 9, ""))), 4);
        assert_eq!(hit_row(0, Some(&item(1, 9, ""))), 9);
        assert_eq!(hit_row(0, None), 0);
    }

    #[test]
    fn the_material_follows_expected_order() {
        let mut t = CreatureTarget { force_shield: true, flag_c: true, ..Default::default() };
        assert_eq!(creature_material(&t), "forcefield");
        t.force_shield = false;
        assert_eq!(creature_material(&t), "stone");
        t.flag_c = false;
        t.flag_10 = true;
        assert_eq!(creature_material(&t), "wood");
        t.flag_10 = false;
        assert_eq!(creature_material(&t), "leather");
        t.body_armor = Some(item(38, 0, "Cloth"));
        assert_eq!(creature_material(&t), "cloth");
        t.appearance_armor = Some("armor".into());
        assert_eq!(creature_material(&t), "armor");
    }

    #[test]
    fn the_sound_is_raised_one_and_a_half() {
        assert_eq!(raised([1.0, 2.0, 3.0]), [1.0, 2.0, 4.5]);
    }

    #[test]
    fn all_three_lightsaber_base_items_always_resolve_to_saber_mat_row() {
        for base_item in [BASE_ITEM_LIGHTSABER, BASE_ITEM_DOUBLE_LIGHTSABER, BASE_ITEM_SHORT_LIGHTSABER] {
            // Even if an override baseitems.2da left weapon_mat_type at 0, lightsabers never play unarmed/melee SFX.
            let saber_raw_zero = item(base_item, 0, "");
            assert_eq!(swing_row(Some(&saber_raw_zero), None), WEAPON_MAT_LIGHTSABER);
            assert_eq!(hit_row(0, Some(&saber_raw_zero)), WEAPON_MAT_LIGHTSABER);
        }
        // Double-bladed lightsaber off-end strike (`attack_kind = 2`, `weapon_class != 3`) with empty left hand
        // must still resolve to the double-bladed saber in slot 0x10, never Unarmed (`0`).
        let dbl = item(BASE_ITEM_DOUBLE_LIGHTSABER, WEAPON_MAT_LIGHTSABER, "");
        let chosen = hit_item(2, 2, Some(&dbl), None);
        assert_eq!(chosen, Some(&dbl));
        assert_eq!(hit_row(0, chosen), WEAPON_MAT_LIGHTSABER);
    }
}
