//! The character generation's character over the install's tables (chargen.rs): the class
//! selection's six characters, the quick character of each, the point buy, the skills and
//! feats screens' steps, and the character file read back by the server's loader
//! (git::load_player_character) with what was chosen. Without the install the tests pass
//! without checking anything.

use std::path::Path;

use tsl_formats::ResType;
use tsl_resman::{Kind as Source, ResMan};
use tsl_world::chargen::{self, Character, PointBuy, Rand, Refused, SLOTS, Tables};
use tsl_world::gff::{File, Reader, Reads};
use tsl_world::{NoTalk, ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn resman() -> Option<ResMan> {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() {
        return None;
    }
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
    res.add("OVERRIDE:", Source::Directory, 0).expect("override");
    Some(res)
}

fn tables(res: &ResMan) -> Tables {
    let two_da = ResType::from_extension("2da").expect("2da");
    Tables::load(|name| res.read(name, two_da).ok().flatten()).expect("the tables")
}

#[test]
fn the_class_selection_makes_six_jedi() {
    let Some(res) = resman() else { return };
    let t = tables(&res);
    let chars = Character::class_selection(&t, &mut Rand(1));
    assert_eq!(chars.len(), 6);
    for (c, slot) in chars.iter().zip(SLOTS) {
        let s = &c.stats;
        assert_eq!((s.class(0), s.gender, c.sound_set), (slot.class, slot.gender, slot.sound_set));
        assert_eq!((s.base, s.ability_points, s.level()), ([8; 6], 30, 1));
        // The portrait is a PC row of the gender, the appearance its column for the class.
        let list = chargen::portraits(&t, s.gender, s.class(0));
        let p = list.iter().find(|p| p.row == s.portrait_id).expect("the portrait is the gender's");
        assert_eq!(p.appearance, s.appearance);
        assert!(s.portrait.starts_with(b"po_p"), "{:?}", String::from_utf8_lossy(&s.portrait));
        // Human: no adjustments; CON 8 gives 1 hit point; 10 + DEX -1 is the armour class.
        assert_eq!((s.abilities, s.max_hit_points, s.armor_class), ([8; 6], 1, 9));
    }
    // Two of a gender never share a portrait (the constructor takes each draw out of its list).
    assert!(chars[0].stats.portrait_id != chars[1].stats.portrait_id && chars[1].stats.portrait_id != chars[2].stats.portrait_id);
}

#[test]
fn the_quick_character_takes_the_class_recommendations() {
    let Some(res) = resman() else { return };
    let t = tables(&res);
    for mut c in Character::class_selection(&t, &mut Rand(7)) {
        let class = c.stats.class(0);
        let row = t.class(class).expect("class");
        c.quick(&t);
        let s = &c.stats;
        let r = row.recommended;
        assert_eq!(s.base, r, "class {class}");
        // Every skill point is spent on the recommended skills, each within its cap.
        let spent: u32 = (0..t.skill_count() as u16).map(|k| s.skill_rank(k) as u32 * (2 - s.is_class_skill(&t, k) as u32)).sum();
        let expected = 4 * (row.skill_point_base as i32 + chargen::modifier(r[3]) as i32).max(1) as u32;
        assert_eq!(spent + s.skill_points as u32, expected, "class {class}");
        for k in 0..t.skill_count() as u16 {
            assert!(s.skill_rank(k) <= s.max_rank(&t, k));
        }
        assert!(!s.feats.is_empty());
        println!(
            "class {class} gender {}: STR..CHA {:?} AC {} HP {} saves {} {} {}, skills {:?} (left {}), feats {:?}",
            s.gender, s.base, s.armor_class, s.max_hit_points, s.fort, s.reflex, s.will, s.skill_ranks, s.skill_points, s.feats
        );
    }
}

#[test]
fn the_point_buy_and_skill_steps_follow_the_rules() {
    let Some(res) = resman() else { return };
    let t = tables(&res);
    let mut c = Character::class_selection(&t, &mut Rand(3)).remove(2);
    // The attributes: OK refused with points left, then spent on STR and CON.
    let mut p = PointBuy::new(&c.stats);
    assert_eq!(p.points, 30);
    assert_eq!(p.apply(&t, &mut c.stats), Err(Refused::PointsLeft));
    // STR 8 -> 16 costs 6 + 2 + 2, CON 8 -> 15 6 + 2, DEX 8 -> 12 4, WIS 8 -> 14 6, CHA 8 -> 10 2.
    for (i, n) in [(0, 8), (2, 7), (1, 4), (3, 6), (5, 2)] {
        for _ in 0..n {
            p.raise(i).unwrap();
        }
        if i == 0 {
            assert_eq!((p.values[0], p.points), (16, 20));
        }
    }
    assert_eq!(p.points, 0, "{p:?}");
    assert_eq!(p.raise(4), Ok(()));
    assert_eq!(p.values[4], 8);
    p.apply(&t, &mut c.stats).unwrap();
    assert_eq!(c.stats.base, [16, 12, 15, 8, 14, 10]);
    assert_eq!((c.stats.max_hit_points, c.stats.armor_class, c.stats.ability_points), (2, 11, 0));
    // The skills: the points are the class's base and the INT modifier, times 4.
    c.stats.add_skill_points_per_level(&t);
    let points = c.stats.skill_points;
    assert_eq!(points as i32, 4 * (t.class(3).unwrap().skill_point_base as i32 - 1).max(1));
    let class_skill = (0..8).find(|&k| c.stats.is_class_skill(&t, k)).expect("a class skill");
    assert!(c.stats.raise_skill(&t, class_skill));
    assert_eq!(c.stats.skill_points, points - 1);
    c.stats.lower_skill(&t, class_skill, 0);
    assert_eq!((c.stats.skill_points, c.stats.skill_rank(class_skill)), (points, 0));
}

#[test]
fn the_character_file_loads_back_as_chosen() {
    let Some(res) = resman() else { return };
    let t = tables(&res);
    let mut c = Character::class_selection(&t, &mut Rand(11)).remove(4);
    c.quick(&t);
    let list = chargen::portraits(&t, c.stats.gender, c.stats.class(0));
    c.set_portrait(&t, list[3]);
    c.set_name(b"Meetra Surik  ").unwrap();
    assert_eq!(c.file_name(), b"Meetra Surik");
    let bic = c.bic(&t);
    let gff = tsl_formats::gff::Gff::parse(&bic).expect("a GFF");
    assert_eq!(gff.file_type, "BIC ");
    let f = File::new(&bic).expect("readable");
    let top = f.top_level().unwrap_or(0);
    let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    let mut ids = ObjectIds::default();
    let (pc, _) = tsl_world::git::load_player_character(&f, top, &mut ids, &res, &NoTalk, &rules).expect("the character loads");
    let s = &c.stats;
    assert_eq!(pc.stats.rules.slot_class(0), s.class(0));
    assert_eq!(pc.stats.gender, s.gender);
    assert_eq!(pc.stats.appearance_type, s.appearance);
    assert_eq!(pc.object.portrait_id, list[3].row);
    // The loaded creature keeps them in Str, Dex, Int, Wis, Con, Cha order.
    let b = s.base;
    assert_eq!(pc.stats.abilities, [b[0], b[1], b[3], b[4], b[2], b[5]]);
    assert_eq!(pc.stats.rules.feats, s.feats);
    let ranks: Vec<u8> = pc.stats.rules.skill_ranks.iter().map(|&r| r as u8).collect();
    assert_eq!(ranks[..t.skill_count()], s.skill_ranks[..]);
    let name = pc.stats.first_name.strings.first().map(|x| x.1.clone()).unwrap_or_default();
    assert_eq!(name, b"Meetra Surik");
    println!("hit points: BIC HitPoints {} MaxHitPoints {} PregameCurrent {}; loaded max_hp {} current {}", f.short(top, "HitPoints", 0).1 as i16, f.short(top, "MaxHitPoints", 0).1 as i16, f.short(top, "PregameCurrent", 0).1 as i16, pc.object.max_hp as i32, pc.object.current_hp as i32);
    assert_eq!(f.byte(top, "Gender", 9).1, s.gender);
    assert_eq!(f.word(top, "SoundSetFile", 0).1, 0x53);
}

#[test]
fn random_names_come_from_the_name_tables() {
    let Some(res) = resman() else { return };
    let ltr = ResType::from_extension("ltr").expect("ltr");
    let table = |name: &str| chargen::Ltr::parse(&res.read(name, ltr).ok().flatten().expect("the table")).expect("an LTR");
    let (m, f, l) = (table("humanm"), table("humanf"), table("humanl"));
    assert_eq!((m.letters, f.letters, l.letters), (28, 28, 28));
    let mut rand = Rand(1);
    let none = |_: &[u8]| false;
    let mut seen = std::collections::HashSet::new();
    for first in [&m, &f] {
        for _ in 0..50 {
            let n = chargen::random_full_name(first, &l, 15, &mut rand, &none);
            let text = String::from_utf8(n.clone()).expect("ASCII");
            let (a, b) = text.split_once(' ').expect("a first and a last name");
            assert!(a.len() + b.len() <= 15 && a.len() >= 3 && b.len() >= 3, "{text}");
            assert!(a.as_bytes()[0].is_ascii_uppercase() && b.as_bytes()[0].is_ascii_uppercase(), "{text}");
            seen.insert(text);
        }
    }
    assert!(seen.len() > 90, "{seen:?}");
    // The same seed draws the same names; a filtered name is drawn again.
    let a = chargen::random_full_name(&m, &l, 15, &mut Rand(5), &none);
    let b = chargen::random_full_name(&m, &l, 15, &mut Rand(5), &none);
    assert_eq!(a, b);
    let first = chargen::random_name(&m, 6, &mut Rand(9), &none);
    let refused = first.clone();
    let other = chargen::random_name(&m, 6, &mut Rand(9), &|n: &[u8]| n == refused.as_slice());
    assert_ne!(first, other);
}

#[test]
fn the_feats_screen_picks_from_the_chart() {
    let Some(res) = resman() else { return };
    let t = tables(&res);
    let no_name = |f: u16| format!("{f:05}").into_bytes();
    for (slot, mut c) in Character::class_selection(&t, &mut Rand(2)).into_iter().enumerate().step_by(3) {
        let mut p = chargen::FeatPicker::new(&t, &mut c.stats, false);
        println!("slot {}: gains {:?}, left {}, granted {:?}, chart {:?}, available {:?}", slot + 1, p.gains, p.left, p.granted, p.chart, p.available);
        assert!(!p.granted.is_empty());
        if p.left == 0 {
            continue;
        }
        assert!(!p.chart.is_empty());
        // A granted feat can't be picked; OK refuses while picks are left; a pick spends one.
        assert_eq!(p.toggle(&t, &c.stats, p.granted[0], &no_name), Err(0xa4c7));
        assert_eq!(p.accept(&mut c.stats.clone()), Err(0xbe5a));
        let f = p.available[0];
        p.toggle(&t, &c.stats, f, &no_name).unwrap();
        assert_eq!((p.picks.clone(), p.left), (vec![f], p.gains.0 - 1));
        p.toggle(&t, &c.stats, f, &no_name).unwrap();
        assert!(p.picks.is_empty());
        // The recommendation is the quick character's choice.
        let rec = p.recommended(&t, &c.stats, &no_name);
        let mut quick = c.clone();
        quick.quick(&t);
        assert!(rec.iter().all(|f| quick.stats.feats.contains(f)), "{rec:?} vs {:?}", quick.stats.feats);
        let before = c.stats.feats.len();
        assert!(p.accept(&mut c.stats).is_ok() || p.left != 0);
        assert!(c.stats.feats.len() >= before);
    }
}

/// over the install: GetClassesString(10) of each class selection character (and of one with the class
/// twice, the second a level up) cut after the first newline and before the bracket: the class's own name and a space.
#[test]
fn the_level_up_cuts_the_class_string_to_the_class_name() {
    let Some(res) = resman() else { return };
    let Ok(install) = tsl_formats::Install::open(INSTALL) else { return };
    let Ok(tlk) = install.talk_table() else { return };
    let t = tables(&res);
    let talk = |strref: i32| -> Vec<u8> { tlk.text(strref as u32).unwrap_or_default().into_bytes() };
    let mut seen = 0;
    for c in Character::class_selection(&t, &mut Rand(3)) {
        let mut s = c.stats.clone();
        let name = talk(t.class(s.class(0)).expect("the class").name);
        assert!(!name.is_empty());
        // One class: the name and the space before its bracket.
        let line = s.classes_string(&t, 10, &talk);
        assert_eq!(chargen::levelup::level_up_class_text(&line), [name.clone(), b" ".to_vec()].concat());
        // Two classes: the second one's name.
        s.class_count = 2;
        s.set_class(1, s.class(0).wrapping_add(1));
        if let Some(second) = t.class(s.class(1)) {
            let line = s.classes_string(&t, 10, &talk);
            assert_eq!(chargen::levelup::level_up_class_text(&line), [talk(second.name), b" ".to_vec()].concat(), "{:?}", String::from_utf8_lossy(&line));
        }
        seen += 1;
    }
    assert_eq!(seen, 6);
}

#[test]
fn retail_install_places_cantina_brawler_last_for_baodur_and_exile() {
    let Some(res) = resman() else { return };
    let t = tables(&res);
    let brawler = tsl_rules::combat::FEAT_CANTINA_BRAWLER;
    assert!(t.feat(brawler).is_some(), "Cantina Brawler must exist on retail install");

    // Bao-Dur: Tech Specialist (classes.2da row 9, tag "baodur"), pending level-up from Lv6 -> Lv7 or Lv1 -> Lv2.
    let mut baodur = chargen::Stats::new(&t);
    baodur.tag = b"baodur".to_vec();
    baodur.classes[0] = chargen::ClassSlot { class: 9, level: 2 };
    let mut picker = chargen::FeatPicker::new_for(&t, &mut baodur, false, true);
    assert_eq!(
        picker.chart.last().copied(),
        Some([brawler, 0xffff, 0xffff]),
        "Cantina Brawler must be strictly the last row of Bao-Dur's Level-Up Feats menu"
    );
    assert_eq!(picker.state(brawler), chargen::FeatState::Available);
    picker.toggle(&t, &baodur, brawler, &|f| format!("{f:05}").into_bytes()).unwrap();
    picker.accept(&mut baodur).unwrap();
    assert!(baodur.has_feat(brawler));

    // Exile base Jedi classes (Guardian 3 @ Lv2, Consular 4 @ Lv3, Sentinel 5 @ Lv3): strictly last row and available.
    for (cls, lv) in [(3u8, 2u8), (4, 3), (5, 3)] {
        let mut exile = chargen::Stats::new(&t);
        exile.classes[0] = chargen::ClassSlot { class: cls, level: lv };
        let ep = chargen::FeatPicker::new_for(&t, &mut exile, false, true);
        assert_eq!(ep.chart.last().copied(), Some([brawler, 0xffff, 0xffff]), "class {cls} lv {lv}");
        assert_eq!(ep.state(brawler), chargen::FeatState::Available, "class {cls} lv {lv}");
    }
}
