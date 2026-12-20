use super::*;
use crate::chargen::{self, ClassSlot, Stats, Tables};
use crate::rules_load::{Class, ClassFeat, ClassSkillRecord, Feat, Feats, Race, Skill};

fn class(name: i32, attack: u8) -> Class {
    Class {
        name,
        lower: 0,
        plural: -1,
        description: -1,
        icon: Vec::new(),
        attack: [attack; 60],
        hit_die: 8,
        force_die: 4,
        skill_point_base: 2,
        fort: [1; 60],
        will: [2; 60],
        reflex: [3; 60],
        armor_class: None,
        spells_known_table: None,
        spell_gain: [0; 50],
        spells_known: [0; 50],
        bonus_feats: [0; 50],
        regular_feats: [1; 50],
        skills: Some(vec![
            ClassSkillRecord { skill: 0, value: 1, recommended: 1 },
            ClassSkillRecord { skill: 2, value: 1, recommended: 2 },
        ]),
        feats: Some((4, vec![
            // Feat 1 granted at level 2 (list 0), feat 2 selectable (list 1), feat 3 _PC_Granted.
            ClassFeat { feat: 1, granted: 2, list: 0, pc_granted: 0, recommended: Some(0) },
            ClassFeat { feat: 2, granted: 0, list: 1, pc_granted: 0, recommended: Some(1) },
            ClassFeat { feat: 3, granted: 0, list: 2, pc_granted: 1, recommended: Some(0) },
            ClassFeat { feat: 4, granted: 0, list: 3, pc_granted: 0, recommended: Some(0) },
        ])),
        spells: Vec::new(),
        primary_ability: 0,
        recommended: [10; 6],
        align_restrict: 0,
        align_restrict_type: 0,
        player_class: 1,
        spell_caster: 0,
    }
}

fn skill(flags: u8) -> Skill {
    Skill { name: 0, description: 0, category: 0, max_cr: 0, icon: Vec::new(), key_ability: 0, flags }
}

fn tables() -> Tables {
    let mut feats: Vec<Feat> = (0..6).map(|_| Feat::new()).collect();
    // Feat 4: the party members' columns (HK47 at 3, Kreia -1).
    feats[4].npcs = [0, 0, 0, 3, 0, 5, 0xff];
    // Feat 5: Bao-Dur's column -1.
    feats[5].npcs = [0, 0xff, 0, 0, 0, 0, 0];
    let classes = vec![class(100, 1), class(101, 2)];
    let race = Race {
        name: 200,
        conver_name: 0,
        conver_name_lower: 0,
        plural: 0,
        description: 0,
        biography: -1,
        adjustments: [0; 6],
        endurance: 0,
        favored: 0xff,
        player_race: 1,
        feats: Some(vec![0]),
        age: 0,
        appearance: 0,
    };
    let races = (0..7).map(|_| race.clone()).collect();
    Tables {
        classes,
        races,
        // 0 untrained (2), 1 trained only, 2 Stealth (untrained, NPC can use, droid can't).
        skills: vec![skill(2 | 0x10), skill(0x10), skill(2 | 0x10)],
        feats: Feats { feats, defined: (0..6).collect(), master: Vec::new() },
        portraits: None,
    }
}

fn stats(t: &Tables) -> Stats {
    let mut s = Stats::new(t);
    s.classes = [ClassSlot { class: 0, level: 3 }, ClassSlot { class: 1, level: 2 }];
    s.class_count = 2;
    s
}

fn server(row: u8, level: i8, mult: f32) -> Server {
    Server { multiplier_row: row, level, multiplier: mult, pc_level: 7, ..Server::default() }
}

#[test]
fn level_0x844860_sums_and_multiplies() {
    let t = tables();
    let s = stats(&t);
    assert_eq!(s.total_level(None), 5);
    // No multiplier row, or either flag: the sum.
    assert_eq!(s.total_level(Some(&server(0, 4, 2.0))), 5);
    assert_eq!(s.total_level(Some(&Server { stats_6c: 1, ..server(3, 4, 2.0) })), 5);
    assert_eq!(s.total_level(Some(&Server { flag_11ac: 1, ..server(3, 4, 2.0) })), 5);
    // sum + trunc(level * mult) - 1.
    assert_eq!(s.total_level(Some(&server(3, 4, 1.5))), 5 + 6 - 1);
    assert_eq!(s.total_level(Some(&server(3, 3, 0.9))), 5 + 2 - 1);
    // 0: G_PC_LEVEL (7).
    assert_eq!(s.total_level(Some(&server(3, 0, 1.0))), 5 + 7 - 1);
    // A negative level counts as 1.
    assert_eq!(s.total_level(Some(&server(3, -3, 2.0))), 5 + 2 - 1);
    // Negative: 1.
    assert_eq!(s.total_level(Some(&server(3, 1, -20.0))), 1);
}

#[test]
fn powers_0x846dd0_0x848660_level_with_the_server_creature() {
    let t = tables();
    let mut s = stats(&t);
    s.class_count = 1;
    s.classes = [ClassSlot { class: 3, level: 3 }, ClassSlot { class: 0xff, level: 0 }];
    let table = b"2DA V2.0\n\n Label Name UserType Guardian\n0 a 0 1 6\n".to_vec();
    let spells = crate::rules_load::load_spells(&mut crate::rules_load::Files(|name: &str| (name == "spells").then(|| table.clone()))).unwrap();
    assert_eq!(spells[0].class_levels[0], 6);
    let screen = chargen::levelup::Powers { spells: &spells };
    let behind = server(3, 4, 1.5);
    assert_eq!(s.total_level(Some(&behind)), 8);
    assert!(!screen.prerequisites_met(&t, &s, &spells[0], &[]));
    assert!(screen.prerequisites_met_with(&t, &s, &spells[0], &[], Some(&behind)));
    assert!(!screen.eligible(&t, &s, 0, 1, &[]));
    assert!(screen.eligible_with(&t, &s, 0, 1, &[], Some(&behind)));
}
#[test]
fn armor_class_0x844a70_power_0xb3() {
    let t = tables();
    let mut s = stats(&t);
    s.armor_class = 12;
    s.abilities[4] = 14; // WIS +2
    let none = Server::default();
    assert_eq!(s.armor_class_with(true, Some(&none)), 12, "the power isn't known");
    s.known[1].push(0xb3);
    assert_eq!(s.armor_class_with(false, Some(&none)), 12);
    assert_eq!(s.armor_class_with(true, None), 12, "no server creature");
    assert_eq!(s.armor_class_with(true, Some(&none)), 14, "no body armour");
    assert_eq!(s.armor_class_with(true, Some(&Server { armor: Some(Some(0)), ..none.clone() })), 14);
    assert_eq!(s.armor_class_with(true, Some(&Server { armor: Some(Some(1)), ..none.clone() })), 12);
    assert_eq!(s.armor_class_with(true, Some(&Server { armor: Some(None), ..none.clone() })), 12);
    s.abilities[4] = 9; // -1: no bonus
    assert_eq!(s.armor_class_with(true, Some(&none)), 12);
    // Slot 1 counts only below the class count.
    s.abilities[4] = 14;
    s.class_count = 1;
    assert_eq!(s.armor_class_with(true, Some(&none)), 12);
}

#[test]
fn derived_block_0x848d90() {
    let mut t = tables();
    let mut s = stats(&t);
    // BAB: class 0 at 3 is 1, class 1 at 2 is 2: (3 + 4) / 5 = 1.
    s.set_str(&t, 16);
    assert_eq!(s.derived.unwrap().bytes, [1, 3, 3, 0, 0, 0, 0, 0, 0, 0, 1, 2]);
    // Class 1's table by level (1, 2, 3, ...): both slots class 1 at 9, 9 + 9 = 18: (18 + 4) / 5 = 4.
    for (i, v) in t.classes[1].attack.iter_mut().enumerate() {
        *v = i as u8 + 1;
    }
    s.classes[0].class = 1;
    s.classes[0].level = 9;
    s.set_slot_level(&t, 1, 9);
    assert_eq!(s.derived.unwrap().bytes[0], 4);
    s.set_str(&t, 3); // -4
    assert_eq!(s.derived.unwrap().bytes[1], 0xfc);
    // No block: nothing written.
    s.replace_derived(None);
    assert_eq!(s.derived_set, 1);
    s.set_str(&t, 10);
    assert!(s.derived.is_none());
}

#[test]
fn can_use_skill_0x845730_stealth_powers() {
    let t = tables();
    let mut s = stats(&t);
    assert!(!s.can_use_skill_whole(&t, 3), "past the skill count");
    // Trained only: a rank.
    assert!(!s.can_use_skill_whole(&t, 1));
    s.skill_ranks[1] = 1;
    assert!(s.can_use_skill_whole(&t, 1));
    // Stealth: the classes list it (skill 2 in their table).
    assert!(s.can_use_skill_whole(&t, 2));
    let mut t2 = tables();
    for c in &mut t2.classes {
        c.skills = Some(vec![]);
    }
    assert!(!s.can_use_skill_whole(&t2, 2));
    s.known[0].push(0x9d);
    assert!(s.can_use_skill_whole(&t2, 2));
    s.known[0].clear();
    s.feats.push(0xc9);
    assert!(s.can_use_skill_whole(&t2, 2));
}

#[test]
fn requirements_0x846b20_min_spell_level() {
    let mut t = tables();
    t.feats.feats[2].min_spell_level = 1;
    let s = stats(&t);
    assert!(!s.meets_requirements_whole(&t, 2, &[], None), "no spell caster");
    t.classes[1].spell_caster = 1;
    t.classes[1].spell_gain[1] = 2; // level 2: two spell levels
    let mut rows = vec![None; 50];
    rows[1] = Some(vec![3, 0]);
    t.classes[1].spells_known_table = Some(rows.clone());
    assert!(!s.meets_requirements_whole(&t, 2, &[], None), "the level 2 row's spell level 1 is 0");
    rows[1] = Some(vec![3, 5]);
    t.classes[1].spells_known_table = Some(rows);
    assert!(s.meets_requirements_whole(&t, 2, &[], None));
}

#[test]
fn class_spell_level_0x6f0a30() {
    let mut c = class(0, 0);
    c.spell_gain[1] = 2;
    let mut rows = vec![None; 50];
    rows[1] = Some(vec![3, 4]);
    c.spells_known_table = Some(rows);
    assert_eq!(class_spell_level(&c, 2, 0), 3);
    assert_eq!(class_spell_level(&c, 2, 1), 4);
    assert_eq!(class_spell_level(&c, 2, 2), 0, "at the gain");
    assert_eq!(class_spell_level(&c, 0, 0), 0);
    assert_eq!(class_spell_level(&c, 51, 0), 0);
    c.spells_known_table = None;
    assert_eq!(class_spell_level(&c, 2, 0), 0);
}

#[test]
fn eligibility_0x8480b0_party_columns() {
    let t = tables();
    let mut s = stats(&t);
    // Feat 5 selectable for no class: never eligible; Bao-Dur's -1 stops it before.
    s.tag = b"BaoDur".to_vec();
    assert!(!s.feat_eligible_whole(&t, 5, 1, 1, &[], None));
    // Feat 2: list 1 (regular), Kreia's column 0 (not -1): eligible for her.
    s.classes = [ClassSlot { class: 0, level: 1 }, ClassSlot { class: 0xff, level: 0 }];
    s.class_count = 1;
    s.tag = b"kreia".to_vec();
    assert!(s.feat_eligible_whole(&t, 2, 1, 0, &[], None));
    let mut t2 = tables();
    t2.feats.feats[2].npcs[6] = 0xff;
    assert!(!s.feat_eligible_whole(&t2, 2, 1, 0, &[], None));
    s.tag = b"atton".to_vec();
    assert!(s.feat_eligible_whole(&t2, 2, 1, 0, &[], None));
}

#[test]
fn level_feats_0x8470a0_party_columns() {
    let t = tables();
    let mut s = stats(&t);
    // Not the player, no granted feat at the last slot's level (feat 1 at 2: slot 1 is at 2).
    s.experience = 1;
    s.tag = b"HK47".to_vec();
    s.classes = [ClassSlot { class: 0, level: 1 }, ClassSlot { class: 1, level: 2 }];
    // Feat 4's HK47 column is 3: the sum.
    let got = s.grant_level_feats_whole(&t, false, None);
    assert_eq!(got, vec![1, 4]);
    // Atton's column is 5: not the sum.
    let mut s2 = stats(&t);
    s2.experience = 1;
    s2.tag = b"atton".to_vec();
    s2.classes = [ClassSlot { class: 0, level: 1 }, ClassSlot { class: 1, level: 2 }];
    assert_eq!(s2.grant_level_feats_whole(&t, false, None), vec![1]);
    // The player: _PC_Granted feat 3, then 0xce.
    let mut s3 = stats(&t);
    s3.experience = 1;
    s3.classes = [ClassSlot { class: 0, level: 1 }, ClassSlot { class: 1, level: 2 }];
    assert_eq!(s3.grant_level_feats_whole(&t, true, None), vec![1, 3, 0xce]);
    // Level 1 without experience: the race's feat 0 (by level, a server creature
    // whose multiplier makes 1).
    let mut s4 = stats(&t);
    s4.classes = [ClassSlot { class: 0, level: 1 }, ClassSlot { class: 0xff, level: 0 }];
    s4.class_count = 1;
    assert_eq!(s4.grant_level_feats_whole(&t, false, None), vec![0]);
    let mut s5 = s4.clone();
    assert_eq!(s5.grant_level_feats_whole(&t, false, Some(&server(1, 2, 2.0))), Vec::<u16>::new(), "level 1 + 4 - 1");
}

#[test]
fn recommended_skills_0x848870_g0t0() {
    let mut t = tables();
    t.skills[2].flags = 2 | 0x10; // NPCCanUse, not DroidCanUse
    let mut s = stats(&t);
    s.race = 5;
    s.skill_points = 40;
    s.recommended_skills_whole(&t, 0, false, Some(&Server { tag: b"T3M4".to_vec(), ..Server::default() }));
    assert_eq!(s.skill_ranks[2], 0, "a droid without DroidCanUse");
    s.recommended_skills_whole(&t, 0, false, Some(&Server { tag: b"G0T0".to_vec(), ..Server::default() }));
    assert!(s.skill_ranks[2] > 0, "G0T0's Stealth");
}

#[test]
fn strings_0x844780_0x844ba0() {
    let t = tables();
    let mut s = stats(&t);
    let tlk = |r: i32| format!("t{r}").into_bytes();
    assert_eq!(s.race_string(&t, &tlk), b"t200");
    s.subrace = b"Zabrak".to_vec();
    assert_eq!(s.race_string(&t, &tlk), b"Zabrak");
    assert_eq!(s.classes_string(&t, b'/', &tlk), b"t100 (3)/t101 (2)");
    assert_eq!(s.classes_string(&t, 0, &tlk), b"t100 (3)t101 (2)");
    s.class_count = 1;
    assert_eq!(s.classes_string(&t, b'/', &tlk), b"t100 (3)");
    assert_eq!(alignment_token(&tlk), b"t0");
}

#[test]
fn known_powers_0x8453e0_0x845440_0x8454a0() {
    let t = tables();
    let mut s = stats(&t);
    s.add_known_power(0, 5, 10);
    s.add_known_power(0, 5, 10);
    s.add_known_power(0, 10, 10);
    s.add_known_power(0, -1, 10);
    s.add_known_power(2, 6, 10);
    s.add_known_power(1, 7, 10);
    assert_eq!(s.known, [vec![5], vec![7]]);
    assert_eq!(s.known_spell(0, 0, 0), 5);
    assert_eq!(s.known_spell(0, 0, 1), -1);
    assert_eq!(s.known_spell(0, 1, 0), -1);
    assert_eq!(s.known_spell(2, 0, 0), -1);
    s.remove_known_power(0, 5, 10);
    assert!(s.known[0].is_empty());
    s.add_known_power(0, 5, 10);
    s.class_count = 1;
    s.reset_known_powers();
    assert_eq!(s.known, [vec![], vec![7]], "only the slots below the class count");
    s.reset_slot_powers(1);
    assert!(s.known[1].is_empty());
    s.spells_per_day = [3, 4];
    assert_eq!(s.spells_per_day_left(1, 0), 4);
    assert_eq!(s.spells_per_day_left(1, 1), 0);
    assert_eq!(s.spells_per_day_left(2, 0), 0);
}

#[test]
fn achievements_0x845270() {
    let t = tables();
    let mut s = stats(&t);
    s.known[0] = vec![0x11, 0x89, 0xb4, 0x24];
    s.known[1] = vec![0x86, 0xaf, 0x2c];
    assert!(s.power_achievements().is_empty());
    s.known[1].push(0xd);
    assert_eq!(s.power_achievements(), vec![0x27]);
    s.known[0].extend([0x9b, 0xb, 0x1f, 0xb1, 0xa1, 0x19, 0x26, 0x20]);
    assert_eq!(s.power_achievements(), vec![0x27, 0x26]);
}

#[test]
fn small_accessors() {
    let t = tables();
    let mut s = stats(&t);
    s.feats = vec![7, 9];
    assert_eq!(s.feat_at(1), 9);
    assert_eq!(s.feat_at(2), 0xffff);
    s.set_feat_uses(9, 2);
    s.set_feat_uses(7, 1);
    s.set_feat_uses(9, 0);
    assert_eq!(s.feat_uses, vec![(9, 0), (7, 1)]);
    s.clear_feat_lists();
    assert!(s.feats.is_empty() && s.feat_uses.is_empty());
    s.skill_totals[1] = 6;
    assert_eq!(s.skill_rank_total(&t, 1), 6);
    assert_eq!(s.skill_rank_total(&t, 3), 0);
    s.set_class_level(1, 4);
    s.set_class_level(2, 9);
    assert_eq!(s.classes[1].level, 4);
    s.max_hit_points = 33;
    assert_eq!(s.max_hit_points(), 33);
    assert!(list_holds(&[1, 2], 2) && !list_holds(&[], 0));
}

#[test]
fn recommended_skill_0x6f2970_falls_back() {
    let mut c = class(0, 0);
    c.skills = Some(vec![
        ClassSkillRecord { skill: 4, value: 0, recommended: 0 },
        ClassSkillRecord { skill: 5, value: 0, recommended: 1 },
        ClassSkillRecord { skill: 6, value: 0, recommended: 0 },
        ClassSkillRecord { skill: 7, value: 0, recommended: 0 },
    ]);
    assert_eq!(chargen::recommended_skill(&c, 1), Some(5));
    // No record recommends 2: the zeros counted up to the third (index 2), else the last.
    assert_eq!(chargen::recommended_skill(&c, 0), Some(4));
    assert_eq!(chargen::recommended_skill(&c, 2), Some(7));
    assert_eq!(chargen::recommended_skill(&c, 9), Some(7));
    c.skills = Some(vec![ClassSkillRecord { skill: 5, value: 0, recommended: 1 }]);
    assert_eq!(chargen::recommended_skill(&c, 2), None);
    c.skills = None;
    assert_eq!(chargen::recommended_skill(&c, 1), None);
}

#[test]
fn portrait_by_alignment_0x84a230() {
    let Some(dir) = std::env::var_os("REDEMPTION_GAME_DIR").or_else(|| std::env::var_os("TSL_GAME_DIR")) else { return };
    let path = std::path::PathBuf::from(dir).join("override").join("portraits.2da");
    let Ok(bytes) = std::fs::read(&path) else { return };
    let mut t = tables();
    let mut s = stats(&t);
    s.portrait = crate::chargen::resref16(b"po_own");
    s.portrait_id = 1;
    // No portraits.2da, or not the variant: the stats' own resref.
    assert_eq!(s.portrait_for_alignment(&t, true), b"po_own");
    t.portraits = Some(crate::c2da::C2da::load(&bytes).expect("portraits.2da"));
    assert_eq!(s.portrait_for_alignment(&t, false), b"po_own");
    // Row 1: BaseResRefE/VE/VVE po_pfha01d1, VVVE po_pfha01d2.
    for (ge, want) in [(0u16, &b"po_pfha01d2"[..]), (10, b"po_pfha01d2"), (11, b"po_pfha01d1"), (25, b"po_pfha01d1"), (31, b"po_pfha01d1"), (40, b"po_pfha01d1"), (41, b"po_own"), (100, b"po_own")] {
        s.good_evil = ge;
        assert_eq!(s.portrait_for_alignment(&t, true), want, "GoodEvil {ge}");
    }
    // Row 0's cells are empty: not found, the own resref.
    s.portrait_id = 0;
    s.good_evil = 5;
    assert_eq!(s.portrait_for_alignment(&t, true), b"po_own");
    // The id past the table (0xffff).
    s.portrait_id = 0xffff;
    assert_eq!(s.portrait_for_alignment(&t, true), b"po_own");
}

#[test]
fn portrait_by_alignment_0x84a230_is_a_lowercase_resref() {
    let mut t = tables();
    let mut s = stats(&t);
    s.portrait = crate::chargen::resref16(b"po_own");
    s.portrait_id = 0;
    t.portraits = Some(crate::c2da::C2da::load(b"2DA V2.0

 BaseResRefVVVE BaseResRefVVE BaseResRefVE BaseResRefE
0 PO_AbC PO_Def PO_Ghi PO_Jkl
").expect("a table"));
    for (ge, want) in [(0u16, &b"po_abc"[..]), (11, b"po_def"), (21, b"po_ghi"), (31, b"po_jkl"), (41, b"po_own")] {
        s.good_evil = ge;
        assert_eq!(s.portrait_for_alignment(&t, true), want, "GoodEvil {ge}");
    }
}

#[test]
fn quick_character_0x9161c0_grants_the_automatic_powers() {
    let mut t = tables();
    while t.classes.len() < 13 {
        t.classes.push(class(102, 1));
    }
    let mut c = chargen::Character::new(&t);
    c.stats.class_count = 1;
    c.stats.classes = [ClassSlot { class: 12, level: 1 }, ClassSlot { class: 0xff, level: 0 }];
    c.quick(&t);
    assert!(c.stats.known[0].contains(&0xa7), "{:?}", c.stats.known);
    // A level 1 Guardian (class 3) gets none: the Jedi level is not 11 to 14.
    let mut c = chargen::Character::new(&t);
    c.stats.class_count = 1;
    c.stats.classes = [ClassSlot { class: 3, level: 1 }, ClassSlot { class: 0xff, level: 0 }];
    c.quick(&t);
    assert!(c.stats.known[0].is_empty() && c.stats.known[1].is_empty());
}

#[test]
fn level_up_reset_0x847f10() {
    let t = tables();
    let mut s = stats(&t);
    s.experience = 1;
    s.classes = [ClassSlot { class: 0, level: 1 }, ClassSlot { class: 1, level: 2 }];
    s.skill_points = 9;
    s.skill_ranks[0] = 3;
    s.feats = vec![5];
    s.feat_uses = vec![(5, 1)];
    s.known = [vec![1], vec![2]];
    s.inventory = vec![[1; 16]];
    s.reset_level_up(&t, None);
    assert_eq!(s.skill_points, 0);
    assert_eq!(s.skill_ranks, vec![0; 3]);
    // The level's feats again (feat 1 at slot 1's level 2), not as the player.
    assert_eq!(s.feats, vec![1]);
    assert!(s.feat_uses.is_empty() && s.inventory.is_empty());
    assert_eq!(s.known, [Vec::<i32>::new(), Vec::new()]);
}

// --- the constructors, the count, the portraits and the range (cli-gui-saveload-sheet-stats) ---------

#[test]
fn known_spells_count_by_slot_and_kind() {
    let t = tables();
    let mut s = Stats::new(&t);
    s.known = [vec![1, 2, 3], vec![4]];
    assert_eq!((s.number_known_spells(0, 0), s.number_known_spells(1, 0)), (3, 1));
    assert_eq!(s.number_known_spells(0, 1), 0, "the second list, which the client never fills");
    assert_eq!((s.number_known_spells(2, 0), s.number_known_spells(0xff, 0)), (0, 0));
}

#[test]
fn the_class_slot_and_the_constructors_bytes() {
    let b = class_slot_bytes();
    assert_eq!(&b[0x18..0x1e], &[0, 0, 0xff, 0xff, 0, 0]);
    assert!(b[..0x18].iter().all(|&x| x == 0));
    let six = CONSTRUCTED.iter().find(|(o, _)| *o == 0x54).expect("internal").1;
    assert_eq!(f32::from_le_bytes(six.try_into().unwrap()), 6.0);
    assert_eq!((VTABLE, LEVEL_UP_VTABLE), (0x009a_3948, 0x009a_3950));
}

/// `Stats::constructed` is what alone leaves: no setter ran (the bases 0, the abilities 8 as stored), the
/// points unwritten, the class count 1 with slot 0 class 0 at level 1 and slot 1 0xff at 0.
#[test]
fn the_constructor_alone_runs_no_setter() {
    let t = tables();
    let c = Stats::constructed(&t);
    assert_eq!((c.abilities, c.base, c.ability_points, c.skill_points), ([8; 6], [0; 6], 0, 0));
    assert_eq!(c.classes, [ClassSlot { class: 0, level: 1 }, ClassSlot { class: 0xff, level: 0 }]);
    assert_eq!((c.class_count, c.race, c.appearance, c.good_evil, c.base_cnpc_alignment, c.portrait_id), (1, 6, 6, 50, 0xffff, 0xffff));
    assert_eq!((c.hit_points, c.current_hit_points, c.max_hit_points, c.armor_class), (0, 0, 0, 0));
    let n = Stats::new(&t);
    assert_eq!((n.ability_points, n.skill_points), (30, 0));
}

#[derive(Default)]
struct Rec {
    found: bool,
    answer: [u8; 16],
    exists: bool,
    resref: [u8; 16],
    calls: Vec<String>,
}

impl Portraits for Rec {
    fn reset(&mut self) {
        self.resref = [0; 16];
        self.calls.push("CSWPortrait".into());
    }
    fn set_resref(&mut self, r: [u8; 16]) {
        self.resref = r;
        self.calls.push(format!("operator= {}", String::from_utf8_lossy(&r).trim_end_matches('\0')));
    }
    fn set_portrait_id(&mut self, id: u16) -> bool {
        self.calls.push(format!("SetPortraitId {id}"));
        self.found
    }
    fn get_portrait(&mut self, variant: u32) -> [u8; 16] {
        self.calls.push(format!("GetPortrait {variant}"));
        self.answer
    }
    fn exists(&mut self, r: [u8; 16], kind: u32) -> bool {
        self.calls.push(format!("Exists {} {kind}", String::from_utf8_lossy(&r).trim_end_matches('\0')));
        self.exists
    }
}

fn rr(t: &[u8]) -> [u8; 16] {
    let mut o = [0u8; 16];
    o[..t.len()].copy_from_slice(t);
    o
}

#[test]
fn set_portrait_id_copies_the_portrait_when_found() {
    let t = tables();
    let mut s = Stats::new(&t);
    let mut p = Rec { found: true, answer: rr(b"PO_PKreia"), ..Rec::default() };
    s.set_portrait_id_with(&mut p, 7);
    assert_eq!((s.portrait, s.portrait_id), (rr(b"po_pkreia"), 7));
    assert_eq!(p.calls, ["CSWPortrait", "SetPortraitId 7", "GetPortrait 0"]);
    let mut p = Rec { found: false, answer: rr(b"x"), ..Rec::default() };
    s.set_portrait_id_with(&mut p, 9);
    assert_eq!((s.portrait, s.portrait_id), (rr(b"po_pkreia"), 9));
    assert_eq!(p.calls, ["CSWPortrait", "SetPortraitId 9"]);
}

/// CheckCustomPortrait: the resref into the local portrait, GetPortrait(3) asked as a TGA (type 3); found
/// 1; missing, "po_hu_f_99_" or "po_hu_m_99_" and 0.
#[test]
fn a_missing_custom_portrait_falls_back_by_gender() {
    let mut p = Rec { answer: rr(b"po_custom01s"), exists: true, ..Rec::default() };
    let mut r = rr(b"PO_Custom01");
    assert_eq!(check_custom_portrait(&mut p, &mut r, 1), 1);
    assert_eq!(r, rr(b"PO_Custom01"), "found: the caller's resref is left as it was");
    assert_eq!(p.calls, ["CSWPortrait", "operator= po_custom01", "GetPortrait 3", "Exists po_custom01s 3"]);
    let mut p = Rec { answer: rr(b"po_custom01s"), exists: false, ..Rec::default() };
    assert_eq!(check_custom_portrait(&mut p, &mut r, 0x100), 0);
    assert_eq!(r, rr(b"po_hu_f_99_"), "any nonzero is female");
    let mut p = Rec::default();
    let mut r = rr(b"x");
    assert_eq!(check_custom_portrait(&mut p, &mut r, 0), 0);
    assert_eq!(r, rr(b"po_hu_m_99_"));
}

#[test]
fn the_secondary_range_by_letter() {
    let f = [10, 20, 30, 40, 50];
    let got: Vec<Option<u32>> = [&b"T"[..], b"P", b"S", b"M", b"L", b"W", b"t", b"TT", b""].iter().map(|l| secondary_range(l, f)).collect();
    assert_eq!(got, [Some(10), Some(10), Some(20), Some(30), Some(40), Some(50), None, None, None]);
}
