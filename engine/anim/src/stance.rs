//! Opt-in lightsaber and unarmed form stance clip resolution.
//!
//! Maps KOTOR II's existing `Creature::current_form` (`0x102..=0x108`) and weapon wield
//! style to `rk_stance_*` / `g{2,3,4}r{2..7}` clips with automatic fallback to vanilla
//! `g{2,3,4,8,10}r1` whenever a custom stance clip is not mounted.

use std::rc::Rc;

use tsl_formats::mdl::Model;

use crate::CombatAnimMode;

/// KOTOR II lightsaber forms (`Creature::current_form` / `RulesView::active_form`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum LightsaberForm {
    ShiiCho = 0x102,
    Makashi = 0x103,
    Soresu = 0x104,
    Ataru = 0x105,
    Shien = 0x106,
    Niman = 0x107,
    Juyo = 0x108,
}

impl LightsaberForm {
    /// Decodes a `Creature::current_form` raw `u16` (`0x102..=0x108`).
    pub fn from_id(form_id: u16) -> Option<Self> {
        match form_id {
            0x102 => Some(Self::ShiiCho),
            0x103 => Some(Self::Makashi),
            0x104 => Some(Self::Soresu),
            0x105 => Some(Self::Ataru),
            0x106 => Some(Self::Shien),
            0x107 => Some(Self::Niman),
            0x108 => Some(Self::Juyo),
            _ => None,
        }
    }

    /// Lowercase identifier used in `rk_stance_<slug>_<wield>` clip names.
    pub fn slug(self) -> &'static str {
        match self {
            Self::ShiiCho => "shiicho",
            Self::Makashi => "makashi",
            Self::Soresu => "soresu",
            Self::Ataru => "ataru",
            Self::Shien => "shien",
            Self::Niman => "niman",
            Self::Juyo => "juyo",
        }
    }

    /// Numeric stance digit (`1` for Shii-Cho `g*r1`, `2..=7` for Makashi..Juyo `g*r2..g*r7`).
    pub fn rank_digit(self) -> u8 {
        match self {
            Self::ShiiCho => 1,
            Self::Makashi => 2,
            Self::Soresu => 3,
            Self::Ataru => 4,
            Self::Shien => 5,
            Self::Niman => 6,
            Self::Juyo => 7,
        }
    }

    /// All 7 KOTOR II lightsaber forms in canonical order.
    pub const ALL: [Self; 7] = [
        Self::ShiiCho,
        Self::Makashi,
        Self::Soresu,
        Self::Ataru,
        Self::Shien,
        Self::Niman,
        Self::Juyo,
    ];
}

/// Weapon wield category matching KOTOR II's `AnimSet::stance` (`2`, `3`, `4`, `8`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WeaponWield {
    /// Single-blade lightsaber / 1H melee (`stance = 2`, `g2r*`).
    OneHand,
    /// Double-bladed lightsaber / 2H staff (`stance = 3`, `g3r*`).
    TwoHand,
    /// Dual-wield lightsabers / 1H+1H (`stance = 4`, `g4r*`).
    DualWield,
    /// Empty hands (`stance = 8`, `g8r1`).
    Unarmed,
    /// Empty hands with Martial Arts / Echani feat 207 (`stance = 8`, `g10r1`).
    UnarmedStyle,
}

impl WeaponWield {
    /// Converts `tsl_render::client_anim::AnimSet`'s `(stance, unarmed_style)` pair.
    pub fn from_anim_stance(stance: u8, unarmed_style: bool) -> Option<Self> {
        match stance {
            2 => Some(Self::OneHand),
            3 => Some(Self::TwoHand),
            4 => Some(Self::DualWield),
            8 => Some(if unarmed_style { Self::UnarmedStyle } else { Self::Unarmed }),
            _ => None,
        }
    }

    /// Vanilla ready-stance clip name (`g2r1`, `g3r1`, `g4r1`, `g8r1`, `g10r1`).
    pub fn vanilla_ready_clip(self) -> &'static str {
        match self {
            Self::OneHand => "g2r1",
            Self::TwoHand => "g3r1",
            Self::DualWield => "g4r1",
            Self::Unarmed => "g8r1",
            Self::UnarmedStyle => "g10r1",
        }
    }

    fn weapon_prefix(self) -> Option<&'static str> {
        match self {
            Self::OneHand => Some("g2"),
            Self::TwoHand => Some("g3"),
            Self::DualWield => Some("g4"),
            Self::Unarmed | Self::UnarmedStyle => None,
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Self::OneHand => "1h",
            Self::TwoHand => "2h",
            Self::DualWield => "dw",
            Self::Unarmed => "unarmed",
            Self::UnarmedStyle => "unarmed_style",
        }
    }
}

/// Ordered candidate clip names for `(form_id, wield)`, from most specific Redeemed clip down
/// to the guaranteed vanilla `g*r1` fallback.
pub fn form_stance_candidates(form_id: u16, wield: WeaponWield) -> Vec<String> {
    let mut out = Vec::with_capacity(5);
    let mut push_unique = |name: String| {
        if !out.iter().any(|s| s == &name) {
            out.push(name);
        }
    };

    match wield {
        WeaponWield::Unarmed => {
            push_unique("rk_stance_unarmed".into());
            push_unique("g8r1".into());
        }
        WeaponWield::UnarmedStyle => {
            push_unique("rk_stance_unarmed_style".into());
            push_unique("rk_stance_unarmed".into());
            push_unique("g10r1".into());
            push_unique("g8r1".into());
        }
        WeaponWield::OneHand | WeaponWield::TwoHand | WeaponWield::DualWield => {
            let prefix = wield.weapon_prefix().unwrap();
            if let Some(form) = LightsaberForm::from_id(form_id) {
                let slug = form.slug();
                let digit = form.rank_digit();
                push_unique(format!("rk_stance_{slug}_{}", wield.slug()));
                push_unique(format!("rk_stance_{slug}"));
                if digit >= 2 {
                    push_unique(format!("{prefix}r{digit}"));
                    // Share 1H form stance (`g2r2..g2r7`) cleanly when dedicated 2H/DW clip isn't authored yet.
                    if prefix != "g2" {
                        push_unique(format!("g2r{digit}"));
                    }
                }
            }
            push_unique(wield.vanilla_ready_clip().into());
        }
    }

    out
}

/// Resolves the best mounted stance idle clip for `(form_id, wield)` using `has_clip`.
///
/// Automatically falls back to the vanilla ready clip (`g2r1` / `g3r1` / `g4r1` / `g8r1` / `g10r1`)
/// when no custom stance clip is mounted — never returning an unmounted name if a vanilla clip
/// exists, and always returning a valid clip name even if `has_clip` is false for all candidates.
pub fn form_stance_clip<F>(form_id: u16, wield: WeaponWield, has_clip: F) -> String
where
    F: Fn(&str) -> bool,
{
    for candidate in form_stance_candidates(form_id, wield) {
        if has_clip(&candidate) {
            return candidate;
        }
    }
    wield.vanilla_ready_clip().to_string()
}

/// Mode-gated form stance resolver: in [`CombatAnimMode::Vanilla`], ALWAYS returns the exact
/// vanilla ready clip (`g2r1`/`g3r1`/`g4r1`/`g8r1`/`g10r1`) without consulting custom clips.
pub fn form_stance_clip_for_mode<F>(mode: CombatAnimMode, form_id: u16, wield: WeaponWield, has_clip: F) -> String
where
    F: Fn(&str) -> bool,
{
    if mode.is_vanilla() {
        return wield.vanilla_ready_clip().to_string();
    }
    form_stance_clip(form_id, wield, has_clip)
}

/// Convenience resolver querying a supermodel `chain` directly.
pub fn form_stance_clip_in_chain(
    mode: CombatAnimMode,
    form_id: u16,
    wield: WeaponWield,
    chain: &[Rc<Model>],
) -> String {
    form_stance_clip_for_mode(mode, form_id, wield, |name| {
        chain.iter().any(|m| m.animations.iter().any(|a| a.name.eq_ignore_ascii_case(name)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn resolves_all_forms_with_graceful_fallback_to_vanilla() {
        // Pack containing only g2r2..g2r7 (like our Blender-authored s_redeemed_combat.mdl).
        let mounted: HashSet<&str> = ["g2r1", "g3r1", "g4r1", "g2r2", "g2r3", "g2r4", "g2r5", "g2r6", "g2r7"].into();
        let has = |name: &str| mounted.contains(name);

        // Shii-Cho (0x102) -> vanilla g2r1 / g3r1 / g4r1 when no rk_stance_shiicho exists.
        assert_eq!(form_stance_clip(0x102, WeaponWield::OneHand, has), "g2r1");
        assert_eq!(form_stance_clip(0x102, WeaponWield::TwoHand, has), "g3r1");
        assert_eq!(form_stance_clip(0x102, WeaponWield::DualWield, has), "g4r1");

        // Makashi..Juyo (0x103..=0x108) resolve to g2r2..g2r7 on 1H, and degrade to g2r* on 2H/DW!
        assert_eq!(form_stance_clip(0x103, WeaponWield::OneHand, has), "g2r2");
        assert_eq!(form_stance_clip(0x104, WeaponWield::OneHand, has), "g2r3");
        assert_eq!(form_stance_clip(0x105, WeaponWield::OneHand, has), "g2r4");
        assert_eq!(form_stance_clip(0x106, WeaponWield::OneHand, has), "g2r5");
        assert_eq!(form_stance_clip(0x107, WeaponWield::OneHand, has), "g2r6");
        assert_eq!(form_stance_clip(0x108, WeaponWield::OneHand, has), "g2r7");
        assert_eq!(form_stance_clip(0x103, WeaponWield::TwoHand, has), "g2r2");

        // When dedicated g3r2 or rk_stance_makashi_2h IS mounted, prefer the most specific clip!
        let rich: HashSet<&str> = ["g2r1", "g3r1", "g2r2", "g3r2", "rk_stance_makashi_1h"].into();
        assert_eq!(form_stance_clip(0x103, WeaponWield::OneHand, |n| rich.contains(n)), "rk_stance_makashi_1h");
        assert_eq!(form_stance_clip(0x103, WeaponWield::TwoHand, |n| rich.contains(n)), "g3r2");

        // When NO custom clips are mounted (vanilla install): always falls back to g*r1!
        let vanilla_only: HashSet<&str> = ["g2r1", "g3r1", "g4r1", "g8r1", "g10r1"].into();
        for form in LightsaberForm::ALL {
            assert_eq!(form_stance_clip(form as u16, WeaponWield::OneHand, |n| vanilla_only.contains(n)), "g2r1");
            assert_eq!(form_stance_clip(form as u16, WeaponWield::TwoHand, |n| vanilla_only.contains(n)), "g3r1");
            assert_eq!(form_stance_clip(form as u16, WeaponWield::DualWield, |n| vanilla_only.contains(n)), "g4r1");
        }

        // Vanilla mode ALWAYS returns vanilla ready regardless of mounted packs.
        assert_eq!(form_stance_clip_for_mode(CombatAnimMode::Vanilla, 0x108, WeaponWield::OneHand, has), "g2r1");
        assert_eq!(form_stance_clip_for_mode(CombatAnimMode::Redeemed, 0x108, WeaponWield::OneHand, has), "g2r7");
    }
}
