use crate::gui_colours as colour;

/// A label's text and, when the function sets one, its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub text: Vec<u8>,
    pub colour: Option<[f32; 3]>,
}

/// labels for a power.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerInfo {
    /// LBL_NAME's string reference.
    pub name: u32,
    /// The description's string reference.
    pub description: u32,
    /// LBL_BONUS's text: the talk table's 0xbb10 (not set for the secret powers).
    pub bonus_label: Option<u32>,
    /// LBL_BONUSVAL: the adjustment ("-1", "0", "+2") coloured orange, normal or red.
    pub bonus: Shown,
    /// LBL_RANKVAL: the spell's own cost; LBL_TOTALVAL: what it costs this creature.
    pub rank: Vec<u8>,
    pub total: Vec<u8>,
}

/// The powers 0xb0 to 0xb4, 0xb6 and 0x10e: a player-made character that doesn't know one has them listed hidden
/// (CreatePowerChart's last branch) and the info shows `--` and 0x1ea73's text.
pub fn is_secret_power(id: i32) -> bool {
    matches!(id, 0xb0..=0xb4 | 0xb6 | 0x10e)
}

/// as calls it (`this` the spell, 5 stack arguments: the alignment rounded down to tens, 1 (the
/// party member's multiplier), the area's alignment zone at the creature, the active form, the charisma modifier byte):
/// the spell's ForcePoints, 0 when it has none; else, for GoodEvil 'G' (the GoodCost column of forceadjust.2da)
/// or 'E' (EvilCost) the multiplier at row alignment / 10 (1.0 when missing or neither), less 0.05 per charisma point
/// when above 1 (not below 1), the cost `ftol(base * multiplier)`; a row under 5 adds `zone / 20`, over 5 takes it off
/// (row 5 neither); at least 1; forms 0x10a and 0x10c cost 1.2 times that, truncated. Mirrors tsl-rules' `force_point_cost`
pub fn force_cost(base: u8, side: u8, alignment: u16, multiplier_at: &dyn Fn(i32, bool) -> Option<f32>, zone: i32, form: i32, charisma: i8) -> i32 {
    if base == 0 {
        return 0;
    }
    let row = (alignment as i32) / 10;
    let mut multiplier = 1.0f32;
    match side {
        b'G' => multiplier = multiplier_at(row, true).unwrap_or(multiplier),
        b'E' => multiplier = multiplier_at(row, false).unwrap_or(multiplier),
        _ => {}
    }
    if multiplier > 1.0 && charisma > 0 {
        multiplier = (multiplier as f64 - charisma as f64 * 0.050_000_000_745_058_06) as f32;
        if multiplier < 1.0 {
            multiplier = 1.0;
        }
    }
    let mut cost = (base as f64 * multiplier as f64) as i32;
    let shift = zone / 20;
    if row > 5 {
        cost -= shift;
    } else if row < 5 {
        cost += shift;
    }
    cost = cost.max(1);
    if form == 0x10a || form == 0x10c {
        cost = (cost as f64 * 1.200_000_047_683_715_8) as i32;
    }
    cost
}

pub fn power_info(id: i32, base: u8, name: u32, description: u32, cost: i32, knows: bool) -> PowerInfo {
    if is_secret_power(id) && !knows {
        let dashes = || b"--".to_vec();
        return PowerInfo { name: 0x1ea73, description: 0x1ea74, bonus_label: None, bonus: Shown { text: dashes(), colour: Some(colour::NORMAL) }, rank: dashes(), total: dashes() };
    }
    let diff = cost - base as i32;
    let (text, shade) = if diff < 0 {
        (format!("{diff}"), colour::ORANGE)
    } else if diff < 1 {
        (format!("{diff}"), colour::NORMAL)
    } else {
        (format!("+{diff}"), colour::RED)
    };
    PowerInfo { name, description, bonus_label: Some(0xbb10), bonus: Shown { text: text.into_bytes(), colour: Some(shade) }, rank: base.to_string().into_bytes(), total: (base as i32 + diff).to_string().into_bytes() }
}

/// labels for a skill row of (rank, bonus): LBL_RANKVAL the rank, LBL_BONUSVAL the bonus (a plus sign
/// when above 0, orange; below 0 red; 0 normal), LBL_TOTALVAL their sum; the name and description come from the skill.
pub fn skill_info(rank: i32, bonus: i32) -> (Vec<u8>, Shown, Vec<u8>) {
    let (text, shade) = if bonus > 0 {
        (format!("+{bonus}"), colour::ORANGE)
    } else if bonus < 0 {
        (format!("{bonus}"), colour::RED)
    } else {
        ("0".to_string(), colour::NORMAL)
    };
    (rank.to_string().into_bytes(), Shown { text: text.into_bytes(), colour: Some(shade) }, (rank + bonus).to_string().into_bytes())
}

/// Talk-table StrRef for the Intelligence attribute description (`dialog.tlk` row `0xe2` = 226,
/// used by character creation and level-up attribute screens).
pub const STRREF_INTELLIGENCE_DESC: u32 = 0xe2;

/// Pure-ASCII note appended to the Intelligence attribute description so players see that
/// Intelligence expands Critical Threat Rate in both Classic d20 and Redeemed Action Combat.
pub const INTELLIGENCE_CRIT_NOTE: &str =
    "Higher Intelligence also sharpens tactical precision, expanding Critical Threat Range (+1 per +2 positive INT modifier starting at INT 12, up to +4 at INT 24+).";

/// Appends [`INTELLIGENCE_CRIT_NOTE`] to an Intelligence attribute description (idempotent).
pub fn append_intelligence_crit_note(base: &str) -> String {
    if base.contains("Critical Threat Range") {
        return base.to_string();
    }
    let trimmed = base.trim_end();
    if trimmed.is_empty() {
        INTELLIGENCE_CRIT_NOTE.to_string()
    } else {
        format!("{trimmed}\n\n{INTELLIGENCE_CRIT_NOTE}")
    }
}

/// The empty id of a chart cell as stores it.
pub const NONE: u32 = 0xffff_ffff;

/// What reads of a feat's record: the first and second prerequisite and whether
/// CSWRules::GetFeat answers (the feat is defined).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatRow {
    pub prerequisite: [u16; 2],
}

/// the feats pane's chart: `tiered` is list (the feats by prerequisites: none first). Each feat
/// of it but 0xcf and 0xee that has a record: one with a first prerequisite ends the list (the sort puts those last); one
/// without that the creature has opens a row, [the feat, the feat after it in the list that needs it alone and the creature
/// has (the last such one, until both places are filled), the one that needs it and a second feat], 0xffffffff for a place
/// not filled. `record` is CSWRules::GetFeat; `has` the creature's HasFeat.
pub fn abilities_feat_rows(tiered: &[u16], record: &dyn Fn(u16) -> Option<FeatRow>, has: &dyn Fn(u16) -> bool) -> Vec<[u32; 3]> {
    let mut rows = Vec::new();
    for (i, &feat) in tiered.iter().enumerate() {
        let Some(rec) = record(feat) else { continue };
        if feat == 0xcf || feat == 0xee {
            continue;
        }
        if rec.prerequisite[0] != 0xffff {
            break;
        }
        if !has(feat) {
            continue;
        }
        let (mut second, mut third) = (NONE, NONE);
        let mut k = i + 1;
        while k < tiered.len() && (second == NONE || third == NONE) {
            let next = tiered[k];
            if has(next)
                && let Some(r) = record(next)
                && r.prerequisite[0] == feat
            {
                if r.prerequisite[1] == 0xffff {
                    second = next as u32;
                } else {
                    third = next as u32;
                }
            }
            k += 1;
        }
        rows.push([feat as u32, second, third]);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adjust(light: f32, dark: f32) -> impl Fn(i32, bool) -> Option<f32> {
        move |_, l| Some(if l { light } else { dark })
    }

    #[test]
    fn a_power_costs_what_expected() {
        let none = |_: i32, _: bool| None;
        assert_eq!(force_cost(0, b'G', 50, &adjust(2.0, 2.0), 40, 0, 0), 0);
        // Neither side, or no table: the base alone; the zone shifts by row (under 5 more, over 5 less, 5 neither).
        assert_eq!(force_cost(4, b'?', 50, &none, 100, 0, 0), 4);
        assert_eq!(force_cost(4, b'G', 50, &none, 100, 0, 0), 4);
        assert_eq!(force_cost(4, b'?', 20, &none, 100, 0, 0), 9);
        assert_eq!(force_cost(4, b'?', 90, &none, 100, 0, 0), 1);
        assert_eq!(force_cost(10, b'?', 90, &none, 100, 0, 0), 5);
        // The multiplier: the light side's GoodCost on 'G', the dark side's EvilCost on 'E'.
        assert_eq!(force_cost(4, b'G', 50, &adjust(1.5, 1.0), 0, 0, 0), 6);
        assert_eq!(force_cost(4, b'E', 50, &adjust(1.5, 1.0), 0, 0, 0), 4);
        // Charisma takes 0.05 per point off a multiplier above 1 (f32 steps), and not below 1.
        assert_eq!(force_cost(10, b'G', 50, &adjust(1.5, 1.0), 0, 0, 4), 12, "1.5 - 4 * 0.05 is 1.2999999523 in f32, ten times that truncates");
        assert_eq!(force_cost(10, b'G', 50, &adjust(1.5, 1.0), 0, 0, 20), 10);
        assert_eq!(force_cost(10, b'G', 50, &adjust(1.5, 1.0), 0, 0, -3), 15);
        // The floor of 1, and the two forms' 20% more.
        assert_eq!(force_cost(1, b'?', 90, &none, 400, 0, 0), 1);
        assert_eq!(force_cost(10, b'?', 50, &none, 0, 0x10a, 0), 12);
        assert_eq!(force_cost(10, b'?', 50, &none, 0, 0x10c, 0), 12);
        assert_eq!(force_cost(10, b'?', 50, &none, 0, 0x10b, 0), 10);
        // The alignment's row is its tens.
        assert_eq!(force_cost(4, b'?', 59, &none, 100, 0, 0), 4);
        assert_eq!(force_cost(4, b'?', 49, &none, 100, 0, 0), 9);
    }

    /// labels: the adjustment below zero in orange, zero in the normal colour, above zero with a plus in
    /// red; the base and the total; the secret powers' dashes when not known.
    #[test]
    fn a_powers_labels() {
        let i = power_info(0x10, 4, 7, 8, 3, true);
        assert_eq!((i.name, i.description, i.bonus_label), (7, 8, Some(0xbb10)));
        assert_eq!(i.bonus, Shown { text: b"-1".to_vec(), colour: Some(colour::ORANGE) });
        assert_eq!((i.rank.as_slice(), i.total.as_slice()), (b"4".as_slice(), b"3".as_slice()));
        let i = power_info(0x10, 4, 7, 8, 4, true);
        assert_eq!(i.bonus, Shown { text: b"0".to_vec(), colour: Some(colour::NORMAL) });
        let i = power_info(0x10, 4, 7, 8, 6, false);
        assert_eq!(i.bonus, Shown { text: b"+2".to_vec(), colour: Some(colour::RED) });
        assert_eq!(i.total, b"6");
        // The secret ones: 0xb0 to 0xb4, 0xb6 and 0x10e, unknown.
        for id in [0xb0, 0xb1, 0xb2, 0xb3, 0xb4, 0xb6, 0x10e] {
            let i = power_info(id, 4, 7, 8, 6, false);
            assert_eq!((i.name, i.description, i.bonus_label), (0x1ea73, 0x1ea74, None), "{id:#x}");
            assert_eq!((i.bonus.text.as_slice(), i.rank.as_slice(), i.total.as_slice()), (b"--".as_slice(), b"--".as_slice(), b"--".as_slice()));
            assert_eq!(i.bonus.colour, Some(colour::NORMAL));
            // Known, they are listed like any other.
            assert_eq!(power_info(id, 4, 7, 8, 6, true).name, 7);
        }
        for id in [0xaf, 0xb5, 0xb7, 0x10d, 0x10f] {
            assert!(!is_secret_power(id), "{id:#x}");
        }
    }

    /// labels: the rank as it is, the bonus with its sign and colour, their sum.
    #[test]
    fn a_skills_labels() {
        let (rank, bonus, total) = skill_info(5, 2);
        assert_eq!((rank.as_slice(), total.as_slice()), (b"5".as_slice(), b"7".as_slice()));
        assert_eq!(bonus, Shown { text: b"+2".to_vec(), colour: Some(colour::ORANGE) });
        let (_, bonus, total) = skill_info(3, -1);
        assert_eq!((bonus.text.as_slice(), bonus.colour, total.as_slice()), (b"-1".as_slice(), Some(colour::RED), b"2".as_slice()));
        let (rank, bonus, total) = skill_info(0, 0);
        assert_eq!((rank.as_slice(), bonus.text.as_slice(), bonus.colour, total.as_slice()), (b"0".as_slice(), b"0".as_slice(), Some(colour::NORMAL), b"0".as_slice()));
    }

    #[test]
    fn the_feats_pane_chart() {
        let rec = |f: u16| -> Option<FeatRow> {
            let p = match f {
                1 | 2 | 0xcf | 0xee | 9 => [0xffff, 0xffff],
                3 => [1, 0xffff],
                4 => [1, 2],
                5 => [3, 0xffff],
                6 => [3, 4],
                7 => [2, 0xffff],
                _ => return None,
            };
            Some(FeatRow { prerequisite: p })
        };
        // : no prerequisite first, then one, then two.
        let tiered = [1u16, 0xcf, 2, 9, 0xee, 3, 5, 7, 4, 6];
        let has = |set: &'static [u16]| move |f: u16| set.contains(&f);
        // The creature has 1, 3, 4 and 5: 1's row has 3 second (needs 1 alone) and 4 third (1 and 2), the next place after
        // both are filled stops the scan; 2 isn't had: no row.
        assert_eq!(abilities_feat_rows(&tiered, &rec, &has(&[1, 3, 4, 5])), vec![[1, 3, 4]]);
        // Had 2 and 7 (needs 2): 2's row has 7 second.
        assert_eq!(abilities_feat_rows(&tiered, &rec, &has(&[2, 7])), vec![[2, 7, NONE]]);
        // 0xcf, 0xee and a feat without a record are left out; a had feat of tier 0 alone is a row of its own.
        assert_eq!(abilities_feat_rows(&tiered, &rec, &has(&[1, 2, 9, 0xcf, 0xee])), vec![[1, NONE, NONE], [2, NONE, NONE], [9, NONE, NONE]]);
        // The first feat with a prerequisite ends the list: a tier-0 feat after it would not be looked at.
        let late = [1u16, 3, 2];
        assert_eq!(abilities_feat_rows(&late, &rec, &has(&[1, 2, 3])), vec![[1, 3, NONE]]);
        // The last candidate wins until both places are filled: 3 then 5 both need ... (5 needs 3, not 1): only 3.
        let two = [1u16, 3, 3];
        assert_eq!(abilities_feat_rows(&two, &rec, &has(&[1, 3])), vec![[1, 3, NONE]]);
    }

    #[test]
    fn cantina_brawler_appears_at_end_of_character_feats_screen_once_taken() {
        let brawler = tsl_rules::combat::FEAT_CANTINA_BRAWLER;
        let rec = |f: u16| -> Option<FeatRow> {
            let p = match f {
                1 | 2 => [0xffff, 0xffff],
                f if f == brawler => [0xffff, 0xffff],
                3 => [1, 0xffff],
                _ => return None,
            };
            Some(FeatRow { prerequisite: p })
        };
        let tiered = [1u16, 2, brawler, 3];
        let had = [1u16, 2, 3, brawler];
        let rows = abilities_feat_rows(&tiered, &rec, &|f| had.contains(&f));
        assert_eq!(rows.last().copied(), Some([u32::from(brawler), NONE, NONE]));
    }

    #[test]
    fn cantina_brawler_strings_and_icon_tga_contract() {
        let name = tsl_rules::combat::cantina_brawler_strref_text(tsl_rules::combat::STRREF_CANTINA_BRAWLER_NAME)
            .expect("custom name strref");
        let desc = tsl_rules::combat::cantina_brawler_strref_text(tsl_rules::combat::STRREF_CANTINA_BRAWLER_DESC)
            .expect("custom desc strref");
        assert_eq!(name, "Cantina Brawler");
        assert!(name.is_ascii() && desc.is_ascii());
        assert!(desc.contains("Strength modifier") && desc.contains("No other effects."));

        let icon_name = std::str::from_utf8(tsl_rules::combat::CANTINA_BRAWLER_ICON).expect("ascii icon resref");
        assert_eq!(icon_name, "pr_feat_brawler");
        assert!(icon_name.len() <= 16);

        let worktree_tga = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("pack")
            .join("ui")
            .join(format!("{icon_name}.tga"));
        let candidates = [
            Some(worktree_tga),
            crate::discover_pack_dir().map(|d| d.join("ui").join(format!("{icon_name}.tga"))),
        ];
        let path = candidates
            .into_iter()
            .flatten()
            .find(|p| p.is_file())
            .expect("pack/ui/pr_feat_brawler.tga must exist (run tools/assets/build_brawler_feat_icon.py)");
        assert!(
            path.with_extension("png").is_file(),
            "pack/ui/pr_feat_brawler.png must exist alongside {}",
            path.display()
        );
        let bytes = std::fs::read(&path).expect("read pr_feat_brawler.tga");
        let tex = tsl_formats::texture::Texture::parse("tga", &bytes).expect("parse uncompressed 32-bit TGA");
        assert_eq!((tex.width, tex.height), (256, 256));
        assert_eq!(tex.format, tsl_formats::texture::PixelFormat::Bgra);
        assert!(tex.uses_alpha(), "icon must carry an alpha silhouette");
        let raw = &tex.layers[0][0];
        let w = tex.width as usize;
        let h = tex.height as usize;
        assert_eq!(raw.len(), w * h * 4);
        let mut border_max_alpha = 0u8;
        for x in 0..w {
            border_max_alpha = border_max_alpha.max(raw[x * 4 + 3]).max(raw[((h - 1) * w + x) * 4 + 3]);
        }
        for y in 0..h {
            border_max_alpha = border_max_alpha.max(raw[(y * w) * 4 + 3]).max(raw[(y * w + w - 1) * 4 + 3]);
        }
        assert_eq!(border_max_alpha, 0, "outer 1px border must be 100% transparent");
        let opaque_pixels = raw.chunks_exact(4).filter(|px| px[3] > 24).count();
        assert!(opaque_pixels > 10_000, "icon silhouette unexpectedly empty: {opaque_pixels}");
    }

    #[test]
    fn intelligence_crit_note_is_ascii_and_idempotent() {
        assert!(INTELLIGENCE_CRIT_NOTE.is_ascii());
        let retail = "Intelligence represents knowledge and reasoning.";
        let enriched = append_intelligence_crit_note(retail);
        assert!(enriched.is_ascii());
        assert!(enriched.starts_with(retail));
        assert!(enriched.contains("Critical Threat Range"));
        assert!(enriched.contains("INT 12"));
        assert_eq!(append_intelligence_crit_note(&enriched), enriched, "note append must be idempotent");
        assert_eq!(append_intelligence_crit_note(""), INTELLIGENCE_CRIT_NOTE);
    }

    #[test]
    fn tactical_precognition_appears_on_character_feats_screen_only_when_taught() {
        let tactical = tsl_rules::combat::FEAT_TACTICAL_INSIGHT;
        let brawler = tsl_rules::combat::FEAT_CANTINA_BRAWLER;
        let rec = |f: u16| -> Option<FeatRow> {
            let p = match f {
                1 | 2 => [0xffff, 0xffff],
                f if f == brawler || f == tactical => [0xffff, 0xffff],
                3 => [1, 0xffff],
                _ => return None,
            };
            Some(FeatRow { prerequisite: p })
        };
        let tiered = [1u16, 2, brawler, tactical, 3];
        // Untaught: must NOT appear on Character Feats screen.
        let untaught = [1u16, 2, 3];
        let rows_before = abilities_feat_rows(&tiered, &rec, &|f| untaught.contains(&f));
        assert!(!rows_before.iter().any(|r| r[0] == u32::from(tactical)));
        // Taught by Mikal: appears cleanly on Character Feats screen!
        let taught = [1u16, 2, 3, tactical];
        let rows_after = abilities_feat_rows(&tiered, &rec, &|f| taught.contains(&f));
        assert_eq!(rows_after.last().copied(), Some([u32::from(tactical), NONE, NONE]));

        // Pure ASCII StrRefs & icon contract.
        let name = tsl_rules::combat::custom_feat_strref_text(tsl_rules::combat::STRREF_TACTICAL_INSIGHT_NAME)
            .expect("custom name strref");
        let desc = tsl_rules::combat::custom_feat_strref_text(tsl_rules::combat::STRREF_TACTICAL_INSIGHT_DESC)
            .expect("custom desc strref");
        assert_eq!(name, "Tactical Precognition");
        assert!(name.is_ascii() && desc.is_ascii());
        assert!(desc.contains("Intelligence modifier") && desc.contains("Attack"));
        let icon = std::str::from_utf8(tsl_rules::combat::TACTICAL_INSIGHT_ICON).expect("ascii icon");
        assert_eq!(icon, "ip_precog");
        assert!(icon.len() <= 16);
    }
}
