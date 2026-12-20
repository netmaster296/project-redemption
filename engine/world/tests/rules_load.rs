//! CSWRules' complete loaders (rules_load.rs) over the install's 2DAs (TSLRCM and mods in
//! override/), against tables.rs's lift of the fields the rules read (checked against the game
//! live by the areas self-test) and against values known from the game.

use std::path::Path;

use tsl_formats::ResType;
use tsl_resman::{Kind as Kind_, ResMan};
use tsl_world::TableSet;
use tsl_world::rules_load::{self, Files};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn resman() -> Option<ResMan> {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() {
        return None;
    }
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Kind_::KeyFile, 0).expect("chitin.key");
    res.add("OVERRIDE:", Kind_::Directory, 0).expect("override");
    Some(res)
}

#[test]
fn every_loader_agrees_with_the_rule_tables() {
    let Some(res) = resman() else { return };
    let two_da = ResType::from_extension("2da").expect("2da");
    let tables = TableSet::load(1, |name| res.read(name, two_da).ok().flatten()).rule_tables.expect("the rule tables");
    let mut src = Files(|name: &str| res.read(name, two_da).ok().flatten());

    let feats = rules_load::load_feats(&mut src).expect("feats");
    assert_eq!(feats.feats.len(), tables.feats.len());
    for (i, (f, d)) in feats.feats.iter().zip(&tables.feats).enumerate() {
        assert_eq!(f.defined(), d.defined, "feat {i}");
        if f.defined() {
            assert_eq!((f.category, f.max_cr, f.uses_per_day), (Some(d.category), Some(d.max_cr), d.uses_per_day), "feat {i}");
        }
    }
    assert_eq!(feats.defined.len(), feats.feats.iter().filter(|f| f.defined()).count());
    assert!(!feats.master.is_empty(), "masterfeats.2da has rows");

    let defined = |id: u16| feats.feats.get(id as usize).is_some_and(|f| f.defined());
    let classes = rules_load::load_classes(&mut src, &defined).expect("classes");
    assert_eq!(classes.len(), tables.classes.len());
    for (i, (c, d)) in classes.iter().zip(&tables.classes).enumerate() {
        assert_eq!(&c.attack[..], &d.attack[1..], "class {i} attack");
        assert_eq!(c.skill_point_base, d.fort[0], "class {i} SkillPointBase");
        assert_eq!((&c.fort[..], &c.will[..], &c.reflex[..]), (&d.fort[1..], &d.will[1..], &d.reflex[1..]), "class {i} saves");
        assert_eq!(c.armor_class.map(|a| a.map(|b| b as i8)), d.natural_ac, "class {i} armor class");
        let skills: Vec<(u16, i32, i32)> = c.skills.iter().flatten().map(|s| (s.skill, s.value, s.recommended)).collect();
        let expected: Vec<(u16, i32, i32)> = d.skills.iter().map(|s| (s.skill, s.value, s.recommended)).collect();
        assert_eq!(skills, expected, "class {i} skills");
        assert_eq!(&c.spell_gain[..], &d.spell_gain[1..51], "class {i} spell gain");
        assert_eq!(&c.spells_known[..], &d.spell_known[1..51], "class {i} spells known");
        assert_eq!(c.spells.len(), tables.spells.len(), "class {i}: a record per spell");
    }
    // Every class has a feat table over all of feat.2da's rows; the Jedi Guardian's (3)
    // includes feats granted at level 1.
    assert!(classes.iter().all(|c| c.feats.as_ref().is_some_and(|(rows, _)| *rows as usize == feats.feats.len())));
    let (_, jgd) = classes[3].feats.as_ref().unwrap();
    assert!(jgd.iter().any(|r| r.recommended.is_some() && r.granted == 1), "the Guardian has granted feats");

    let races = rules_load::load_races(&mut src).expect("races");
    assert_eq!(races.len(), tables.races.len());
    for (i, (r, d)) in races.iter().zip(&tables.races).enumerate() {
        // Mine are in the game's order (STR, DEX, INT, CHA, WIS, CON); tables.rs's in
        // tsl-rules' (STR, DEX, CON, INT, WIS, CHA).
        let a = r.adjustments.map(|b| b as i8);
        assert_eq!([a[0], a[1], a[5], a[2], a[4], a[3]], d.adjustments, "race {i}");
    }

    let skills = rules_load::load_skills(&mut src).expect("skills");
    assert_eq!(skills.len(), tables.skills.len());
    for (i, (s, d)) in skills.iter().zip(&tables.skills).enumerate() {
        assert_eq!((s.key_ability as i32, s.flags as u32 & 0x3f), (d.key_ability, d.flags), "skill {i}");
    }

    let spells = rules_load::load_spells(&mut src).expect("spells");
    assert_eq!(spells.len(), tables.spells.len());
    for (i, (s, d)) in spells.iter().zip(&tables.spells).enumerate() {
        assert_eq!((s.category, s.max_cr, s.force_points, s.good_evil as i8, s.user_type), (d.category, d.max_cr, d.force_cost, d.side, d.user_type), "spell {i}");
        assert_eq!((s.range.first().copied().unwrap_or(0), s.class_levels, s.conj_time, s.cast_time, s.catch_time), (d.range, d.class_levels, d.conj_time, d.cast_time, d.catch_time), "spell {i}");
        assert_eq!((s.proj, s.proj_type, s.alt_message, s.hostile != 0, s.require_mask as u32, s.forbid_mask as u32), (d.proj, d.proj_type, d.alt_message, d.hostile, d.require_mask, d.forbid_mask), "spell {i}");
        assert_eq!(&s.impact_script[..s.impact_script.len().min(16)], d.impact_script(), "spell {i}");
        assert_eq!(s.cast_anim, d.cast_anim, "spell {i} CastAnim");
    }

    let items = rules_load::load_base_items(&mut src).expect("base items");
    assert_eq!(items.len(), tables.base_items.len());
    for (i, (b, d)) in items.iter().zip(&tables.base_items).enumerate() {
        let mine = (b.equipable_slots, b.wield, b.weapon_type, b.damage_flags as u32, b.model_type, b.ranged, b.size, b.num_dice, b.die);
        let theirs = (d.equipable_slots, d.wield, d.weapon_type, d.damage_flags, d.model_type, d.ranged, d.size, d.num_dice, d.die);
        assert_eq!(mine, theirs, "base item {i}");
        let mine = (b.crit_threat, b.crit_mult, b.base_ac, b.ammunition_type, b.item_type, b.dex_bonus, b.specialization_feat, b.focus_feat);
        let theirs = (d.critical_threat, d.critical_multiplier, d.base_ac, d.ammunition_type, d.item_type, d.dex_bonus, d.specialization_feat, d.focus_feat);
        assert_eq!(mine, theirs, "base item {i}");
    }

    let difficulty = rules_load::load_difficulty(&mut src).expect("difficulty");
    assert_eq!(difficulty, tables.difficulty);
}

/// A few values as the game holds them.
#[test]
fn known_values() {
    let Some(res) = resman() else { return };
    let two_da = ResType::from_extension("2da").expect("2da");
    let mut src = Files(|name: &str| res.read(name, two_da).ok().flatten());
    let spells = rules_load::load_spells(&mut src).expect("spells");
    // Every row's id is its row; a spell without Proj has the default projectile.
    assert!(spells.iter().enumerate().all(|(i, s)| s.id == i as u32));
    assert!(spells.iter().filter(|s| s.proj == 0).all(|s| s.proj_type == 1 && &s.proj_model[..10] == b"sp_sumfire"));
    // Prerequisite lists always end up wrapped in marks.
    assert!(spells.iter().all(|s| matches!(s.prerequisites.first(), Some(b'_' | b':')) && matches!(s.prerequisites.last(), Some(b'_' | b':'))));
    let items = rules_load::load_base_items(&mut src).expect("base items");
    assert!(items.iter().all(|b| (1..=26).contains(&b.body_variation)));
}

/// tsl-world's TableSet::base_item (rules.rs) uppercases BodyVar before the letter check; the
/// game's loader uppercases into a temporary it drops and checks the cell as it is, so a
/// lowercase letter gives 1 there (rules_load.rs has the game's). The install has none.
#[test]
fn body_variation_letters_in_the_install() {
    let Some(res) = resman() else { return };
    let two_da = ResType::from_extension("2da").expect("2da");
    let bytes = res.read("baseitems", two_da).ok().flatten().expect("baseitems.2da");
    let t = tsl_world::c2da::C2da::load(&bytes).expect("parses");
    let lowercase: Vec<i32> = (0..t.rows()).filter(|&r| matches!(t.string_entry(r, b"BodyVar").0[..], [b'a'..=b'z'])).collect();
    assert!(lowercase.is_empty(), "baseitems.2da rows with a lowercase BodyVar (TableSet::base_item gives them the letter, the game 1): {lowercase:?}");
}
