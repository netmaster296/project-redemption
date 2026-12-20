//! CSWRules' tables as tsl-world loads them, against values read from the running game (the
//! DLL's areas self-test compares every field live: `areas: rule tables... against CSWRules`).

use std::path::Path;

use tsl_formats::ResType;
use tsl_resman::{Kind as Source, ResMan};
use tsl_world::TableSet;

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

#[test]
fn jedi_classes_have_their_spell_tables() {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() {
        return;
    }
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
    res.add("OVERRIDE:", Source::Directory, 0).expect("override");
    let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    let t = rules.rule_tables.as_ref().expect("the rule tables");
    // Jedi Guardian (3): NumSpellLevels is 1 at every level; ClassPowerGain's JGD column is
    // 2 at level 1, then 1.
    let jgd = &t.classes[3];
    assert_eq!(jgd.spell_gain[1], 1);
    assert_eq!(jgd.spell_known[1], 2);
    assert!(jgd.spell_gain[1..=50].iter().all(|&v| v == 1), "{:?}", &jgd.spell_gain[..]);
    assert_eq!(&jgd.spell_known[1..=4], &[2, 1, 1, 1]);
    // Jedi Consular (4): the JCN column.
    assert_eq!(&t.classes[4].spell_known[1..=6], &[2, 1, 2, 1, 1, 2]);
    // Level 0 and levels past 50 are never written; a class without a SpellGainTable has
    // neither table.
    assert_eq!((jgd.spell_gain[0], jgd.spell_known[0], jgd.spell_gain[51], jgd.spell_known[51]), (0, 0, 0, 0));
    for class in [0, 1, 2, 6, 7, 8] {
        let c = &t.classes[class];
        assert!(c.spell_gain.iter().chain(&c.spell_known).all(|&v| v == 0), "class {class}");
    }
}

fn install_tables() -> Option<tsl_world::tables::RuleTables> {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() {
        return None;
    }
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
    res.add("OVERRIDE:", Source::Directory, 0).expect("override");
    let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    rules.rule_tables
}

#[test]
fn talent_categories_and_ranks() {
    let Some(t) = install_tables() else { return };
    // Spells 3 and 4 have a category; 5 and 6, right after 4's 0x4101, have none: 0, not 4's.
    let spell = |i: usize| (t.spells[i].category, t.spells[i].max_cr);
    assert_eq!(spell(3), (0x1101, 6));
    assert_eq!(spell(4), (0x4101, 6));
    assert_eq!(spell(5), (0, 6));
    assert_eq!(spell(8), (0x1808, 3));
    assert_eq!(spell(147), (0x1201, 12));
    assert_eq!(spell(39), (0, 0));
    assert!(t.spells.iter().filter(|s| s.category != 0).count() > 60);
    // Feats: the defined ones' category and rank; an undefined feat keeps the constructor's.
    let feat = |i: usize| (t.feats[i].category, t.feats[i].max_cr);
    assert_eq!(feat(1), (0x1808, 6));
    assert_eq!(feat(3), (0, 3));
    assert_eq!(feat(17), (0x1104, 6));
    assert_eq!(feat(77), (0x1111, 9));
    assert!(t.feats.iter().filter(|f| !f.defined).all(|f| (f.category, f.max_cr) == (0, 0)));
}

/// spells.2da's cast columns and ranges.2da's PrimaryRange as CSWSpellArray::Load
/// and CSWRules' constructor keep them: Force Choke (9) is a medium-range power cast with the
/// "dark" animation (2) in 170 + 1330 ms with no projectile (ProjType 1); Force Jump (3) needs a
/// lightsaber (RequireItemMask 0x40) and forbids the guns (ForbidItemMask 0x3f).
#[test]
fn spell_cast_columns_and_ranges() {
    let Some(t) = install_tables() else { return };
    let choke = &t.spells[9];
    assert_eq!(choke.range, b'M');
    assert_eq!(choke.impact_script(), b"k_sp1_generic");
    assert_eq!((choke.conj_time, choke.cast_time, choke.catch_time), (170, 1330, 0));
    assert_eq!(choke.cast_anim, 2);
    assert_eq!((choke.proj, choke.proj_type), (0, 1));
    assert!(choke.hostile);
    assert_eq!(choke.class_levels[3], 9, "Inate");
    let jump = &t.spells[3];
    assert_eq!((jump.require_mask, jump.forbid_mask), (0x40, 0x3f));
    assert_eq!(jump.cast_anim, 8, "jump");
    assert_eq!(t.spells[4].catch_time, 500, "the advanced saber throw catches");
    // T, S, M, L: growing ranges.
    let r = t.spell_ranges;
    assert!(r[1] > 0.0 && r[1] < r[2] && r[2] < r[3] && r[3] < r[4], "{r:?}");
}
