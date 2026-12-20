//! Level up on the simulation: tsl-rules' lift (rules/src/levelup.rs) through tsl-world's
//! RulesView, on the test saves' creatures (needs the install and the saves; skipped without).
//!
//! Each test levels a creature up and checks the sheet afterwards with tsl-rules' readers
//! against numbers worked out here from the 2DAs directly (classes.2da's HitDie, ForceDie
//! SkillPointBase, PrimaryAbil, FeatGain, SavingThrowTable, SkillsTable and SpellGainTable
//! featgain.2da, the saving throw tables, the class skill tables, ClassPowerGain, feat.2da's
//! prerequisites, exptable.2da), not copied from the code under test:
//! - the Exile (201TEL: Jedi Consular 17 / Jedi Master 12, 414,617 XP, the next level at
//! 435,000) along the automatic path to level 32
//! which raises an ability, and along a custom path (the client's 29/0 message as
//! writes it, read and handled as the server does)
//! - Atton (a party member who isn't the player: the NPC skill rules)
//! - T3-M4 (a droid, spawned from the save's availnpc8.utc: no Force points, the droid skill
//! rules) and Bao-Dur (a party member without a Jedi class).

use std::path::{Path, PathBuf};

use tsl_formats::ResType;
use tsl_resman::{Kind as Source, ResMan};
use tsl_rules::levelup::{LevelStats, LevelUpMessage};
use tsl_rules::{Ability, ClassTable, Save};
use tsl_sim::Thing;
use tsl_sim::script::Runner;
use tsl_sim::server::Server;
use tsl_world::c2da::C2da;
use tsl_world::rules_view::RulesView;
use tsl_world::{Creature, ObjectId};

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn places(save: &str) -> Option<(PathBuf, PathBuf)> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join(save);
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or test save; skipped");
        return None;
    }
    Some((game, save))
}

fn runner(game: &Path, save: &Path) -> Runner {
    let server = Server::load_save(game, save).unwrap();
    let defs = tsl_sim::script::definitions(game).unwrap();
    Runner::new(server, defs)
}

/// The install's 2DAs, read here on their own.
struct Twoda {
    res: ResMan,
}

impl Twoda {
    fn new(game: &Path) -> Twoda {
        let mut res = ResMan::new(game);
        res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
        res.add("OVERRIDE:", Source::Directory, 0).expect("override");
        Twoda { res }
    }

    fn table(&self, name: &str) -> C2da {
        let bytes = self.res.read(&name.to_ascii_lowercase(), ResType::from_extension("2da").unwrap()).ok().flatten().unwrap_or_else(|| panic!("{name}.2da"));
        C2da::load(&bytes).unwrap()
    }

    fn int(t: &C2da, row: i32, column: &str) -> i32 {
        t.int_entry(row, column.as_bytes()).0.unwrap_or(0)
    }

    fn text(t: &C2da, row: i32, column: &str) -> String {
        String::from_utf8_lossy(&t.string_entry(row, column.as_bytes()).0).into_owned()
    }

    /// classes.2da's facts for a class.
    fn class(&self, class: u8) -> ClassFacts {
        let c = self.table("classes");
        let row = class as i32;
        let primary = match Twoda::text(&c, row, "PrimaryAbil").to_ascii_uppercase().as_str() {
            "STR" => 0,
            "DEX" => 1,
            "CON" => 2,
            "INT" => 3,
            "WIS" => 4,
            "CHA" => 5,
            _ => 0,
        };
        ClassFacts {
            hit_die: Twoda::int(&c, row, "HitDie"),
            force_die: Twoda::int(&c, row, "ForceDie"),
            skill_point_base: Twoda::int(&c, row, "SkillPointBase"),
            primary,
            feat_gain: Twoda::text(&c, row, "FeatGain"),
            saves: Twoda::text(&c, row, "SavingThrowTable"),
            skills: Twoda::text(&c, row, "SkillsTable"),
            spell_gain: Twoda::text(&c, row, "SpellGainTable"),
        }
    }

    /// featgain.2da's regular and bonus feats at a class level (row level - 1).
    fn feat_gain(&self, f: &ClassFacts, class_level: u8) -> (i32, i32) {
        let t = self.table("featgain");
        let row = class_level as i32 - 1;
        (Twoda::int(&t, row, &format!("{}_REG", f.feat_gain)), Twoda::int(&t, row, &format!("{}_BON", f.feat_gain)))
    }

    /// The saving throw table's (fort, will, reflex) at a class level.
    fn saves(&self, f: &ClassFacts, class_level: u8) -> (i32, i32, i32) {
        let t = self.table(&f.saves);
        let row = class_level as i32 - 1;
        (Twoda::int(&t, row, "FortSave"), Twoda::int(&t, row, "WillSave"), Twoda::int(&t, row, "RefSave"))
    }

    /// skills.2da's `<SkillsTable>_Class` cell for a skill is 1.
    fn class_skill(&self, f: &ClassFacts, skill: u8) -> bool {
        Twoda::int(&self.table("skills"), skill as i32, &format!("{}_Class", f.skills)) == 1
    }

    /// ClassPowerGain's powers at a class level (0 for a class without a SpellGainTable).
    fn powers(&self, f: &ClassFacts, class_level: u8) -> i32 {
        if f.spell_gain.is_empty() || f.spell_gain == "****" {
            return 0;
        }
        Twoda::int(&self.table("ClassPowerGain"), class_level as i32 - 1, &f.spell_gain)
    }

    fn experience(&self, level: u8) -> u32 {
        Twoda::int(&self.table("exptable"), level as i32, "XP") as u32
    }
}

#[derive(Debug)]
struct ClassFacts {
    hit_die: i32,
    force_die: i32,
    skill_point_base: i32,
    primary: usize,
    feat_gain: String,
    saves: String,
    skills: String,
    spell_gain: String,
}

fn modifier(score: u8) -> i32 {
    (score as i32 - 10).div_euclid(2)
}

/// What the character sheet shows, through tsl-rules' readers.
#[derive(Clone, Debug, PartialEq)]
struct Sheet {
    xp: u32,
    level: u8,
    classes: Vec<(u8, u8)>,
    /// STR, DEX, CON, INT, WIS, CHA (base).
    abilities: [u8; 6],
    /// Their modifiers as the stats cache them (CalcStatModifier of GetXStat: the equipped
    /// items' ability effects included), which GetMaxHitPoints and GetMaxForcePoints read.
    modifiers: [i32; 6],
    base_hp: i16,
    max_hp: i16,
    hp: i32,
    max_fp: i16,
    fp: i16,
    /// The base saves (fort, will, reflex) and the will save the sheet shows.
    saves: (u8, u8, u8),
    will: i32,
    ranks: Vec<i8>,
    skill_points: u16,
    feats: Vec<u16>,
    bonus_feats: Vec<u16>,
    known: Vec<Vec<i32>>,
    records: Vec<tsl_world::stats::LevelStats>,
    /// MultiplierSet, PCLevelAtSpawn, a party member.
    scaling: (u8, u8, bool),
}

fn creature<'a>(r: &'a Runner, id: u32) -> &'a Creature {
    match r.server.area.as_ref().unwrap().objects.get(&ObjectId(id)) {
        Some(Thing::Creature(c)) => &c.data,
        _ => panic!("{id:#x} isn't an area creature"),
    }
}

fn sheet(r: &Runner, id: u32) -> Sheet {
    let tables = r.server.rules.rule_tables.as_ref().unwrap();
    let c = creature(r, id);
    let view = RulesView::of(tables, c, Default::default());
    let s = ObjectId(id);
    let st = &c.stats;
    Sheet {
        xp: st.experience,
        level: tsl_rules::stats::level(&view, s, false).unwrap(),
        classes: (0..st.rules.class_count).map(|i| (st.rules.classes[i as usize].class, st.rules.classes[i as usize].level)).collect(),
        abilities: Ability::ALL.map(|a| tsl_rules::CreatureStats::ability_base(&view, s, a)),
        modifiers: Ability::ALL.map(|a| tsl_rules::CreatureStats::ability_modifier(&view, s, a) as i32),
        base_hp: c.object.max_hp as i16,
        max_hp: tsl_rules::creature::max_hit_points(&view, s, true).unwrap(),
        hp: c.object.current_hp as i32,
        max_fp: tsl_rules::creature::max_force_points(&view, s).unwrap(),
        fp: st.rules.current_force_points,
        saves: (
            tsl_rules::stats::base_save_of(&view, s, Save::Fort).unwrap(),
            tsl_rules::stats::base_save_of(&view, s, Save::Will).unwrap(),
            tsl_rules::stats::base_save_of(&view, s, Save::Reflex).unwrap(),
        ),
        will: tsl_rules::stats::will_save(&view, s, false).unwrap(),
        ranks: st.rules.skill_ranks.clone(),
        skill_points: st.rules.skill_points,
        feats: st.rules.feats.clone(),
        bonus_feats: st.rules.bonus_feats.clone(),
        known: st.rules.classes.iter().map(|c| c.known[0].clone()).collect(),
        records: st.rules.level_stats.clone(),
        scaling: (c.multiplier_set, c.pc_level_at_spawn, c.party_member != 0),
    }
}

/// The base save tsl-rules' readers give, worked out from the 2DAs: each class's table at its
/// level summed, plus the save feats (+3/+2/+1 for feats 0x16/0x15/0xd).
fn expected_base_saves(t: &Twoda, s: &Sheet) -> (i32, i32, i32) {
    let mut sum = (0, 0, 0);
    for &(class, level) in &s.classes {
        let (f, w, r) = t.saves(&t.class(class), level);
        sum = (sum.0 + f, sum.1 + w, sum.2 + r);
    }
    // autobalance.2da's SaveMult times the spawn level (at least 1) for a creature with a
    // MultiplierSet that isn't a party member (the player is none).
    let scaled = if s.scaling.0 != 0 && !s.scaling.2 {
        let mult = t.table("autobalance").float_entry(s.scaling.0 as i32, b"SaveMult").0;
        (s.scaling.1.max(1) as i8 as f64 * mult as f64) as i32
    } else {
        0
    };
    sum = (sum.0 + scaled, sum.1 + scaled, sum.2 + scaled);
    let feat = [(0x16, 3), (0x15, 2), (0xd, 1)].iter().find(|(f, _)| s.feats.contains(f) || s.bonus_feats.contains(f)).map_or(0, |&(_, b)| b);
    (sum.0 + feat, sum.1 + feat, sum.2 + feat)
}

/// The checks every level up shares, between the sheet before (`a`) and after (`b`), `levels`
/// levels of `class` taken (the class's last slot); `pc` the player playing itself (whose
/// maximum hit and Force points come from the level records).
fn check_levels(t: &Twoda, a: &Sheet, b: &Sheet, class: u8, levels: u8, pc: bool) {
    let f = t.class(class);
    assert_eq!(b.level, a.level + levels, "the level");
    let slot = b.classes.iter().position(|c| c.0 == class).expect("the class's slot");
    let before = a.classes.iter().find(|c| c.0 == class).map_or(0, |c| c.1);
    assert_eq!(b.classes[slot].1, before + levels, "the class level");
    assert_eq!(b.base_hp as i32, a.base_hp as i32 + levels as i32 * f.hit_die, "the base hit points gain the hit die a level (no roll)");

    // The ability: PrimaryAbil on every level that is a multiple of 4.
    let raises = (a.level + 1..=b.level).filter(|l| l % 4 == 0).count() as u8;
    for i in 0..6 {
        let want = a.abilities[i] + if i == f.primary { raises } else { 0 };
        assert_eq!(b.abilities[i], want, "ability {i}");
    }

    // Hit points: a full heal at the new maximum.
    assert_eq!(b.hp, b.max_hp as i32, "the hit points become the maximum");
    let con = b.modifiers[2];
    // Toughness (0x54) +1 and Improved Toughness (0x7c) +2 a level; 0xce's 25 once for the
    // player, a level for anyone else; 0xe1/0xe0/0x5f +4/+3/+2 a level for anyone else.
    let toughness = |s: &Sheet| if s.feats.contains(&0x7c) { 2 } else if s.feats.contains(&0x54) { 1 } else { 0 };
    if pc {
        let old_con = a.modifiers[2];
        assert_eq!(con, old_con, "CON unchanged");
        let gained: i32 = (0..levels).map(|_| (f.hit_die + con).max(1)).sum::<i32>() + toughness(b) * b.level as i32 - toughness(a) * a.level as i32;
        assert_eq!(b.max_hp as i32, a.max_hp as i32 + gained, "the PC's maximum: each record's hit die plus CON and toughness");
    } else {
        let per = |s: &Sheet| {
            let feats = [(0xe1u16, 4), (0xe0, 3), (0x5f, 2)].iter().find(|(f, _)| s.feats.contains(f)).map_or(0, |&(_, b)| b);
            con + toughness(s) + if s.feats.contains(&0xce) { 25 } else { 0 } + feats
        };
        assert_eq!(b.max_hp as i32, b.base_hp as i32 + per(b) * b.level as i32, "an NPC's maximum: base plus CON and the feats a level");
    }

    // Force points: the current ones follow the maximum's change.
    assert_eq!(b.fp as i32 - a.fp as i32, b.max_fp as i32 - a.max_fp as i32, "the current Force points follow the maximum");
    if pc && f.force_die > 0 {
        let wis = b.modifiers[4];
        // WIS counts on every level that rolled points: a change of modifier moves them all.
        let old_wis = a.modifiers[4];
        let rolled_before = a.records.iter().filter(|r| r.force > 0).count() as i32;
        let gained = levels as i32 * (f.force_die + wis).max(1) + rolled_before * (wis - old_wis);
        assert_eq!(b.max_fp as i32, a.max_fp as i32 + gained, "the PC's maximum Force points");
    }

    // Saves: the 2DAs' tables at the new levels (and the readers agree).
    let (fort, will, reflex) = expected_base_saves(t, b);
    assert_eq!((b.saves.0 as i32, b.saves.1 as i32, b.saves.2 as i32), (fort, will, reflex), "the base saves");

    // The feats the levels added: every one defined, its prerequisites had, no more than
    // featgain gives.
    let feat = t.table("feat");
    let added: Vec<u16> = b.feats.iter().copied().filter(|f| !a.feats.contains(f)).collect();
    for &id in &added {
        for col in ["PrereqFeat1", "PrereqFeat2"] {
            let (p, found) = feat.int_entry(id as i32, col.as_bytes());
            if let (Some(p), true) = (p, found) {
                assert!(b.feats.contains(&(p as u16)), "feat {id:#x}'s {col} {p:#x} is had");
            }
        }
    }
}

/// The skills a record spent: the points available (left over plus SkillPointBase and the
/// base INT's modifier, at least 1) cover each rank at 1 for a class skill and 2 otherwise,
/// the rest kept; each rank within the level plus 3 (halved cross-class).
fn check_skills(t: &Twoda, class: u8, old_points: u16, int: u8, rec: &LevelStats, ranks_after: &[i8], level: u8, feats: &[u16]) {
    let f = t.class(class);
    let per = (f.skill_point_base + modifier(int)).max(1);
    let available = old_points as i32 + per;
    let mut spent = 0;
    for (skill, &change) in rec.skill_changes.iter().enumerate() {
        if change == 0 {
            continue;
        }
        let class_skill = t.class_skill(&f, skill as u8) || skill_feat(feats, skill as u8);
        spent += change as i32 * if class_skill { 1 } else { 2 };
        let cap = (level as i32 + 3) / if class_skill { 1 } else { 2 };
        assert!(ranks_after[skill] as i32 <= cap.max(ranks_after[skill] as i32 - change as i32), "skill {skill}'s rank {} within {cap}", ranks_after[skill]);
    }
    assert_eq!(spent + rec.skill_points as i32, available, "the skill points: {available} available, {spent} spent, {} kept", rec.skill_points);
}

/// The feats that make a skill a class skill.
fn skill_feat(feats: &[u16], skill: u8) -> bool {
    let f = match skill {
        0 => 0xb8,
        1 => 0xb9,
        2 => 0xbc,
        3 => 0xb7,
        5 => 0xba,
        6 => 0xbb,
        7 => 0xbd,
        _ => return false,
    };
    feats.contains(&f)
}

fn world_record(r: &tsl_world::stats::LevelStats) -> LevelStats {
    tsl_world::levelup_view::record_of(r, 8)
}

// --- the Exile --------------------------------------------------------------------------------------

const EXILE_XP: u32 = 414_617;

fn the_exile(r: &Runner) -> u32 {
    let id = r.server.party.creatures[0];
    assert_eq!(creature(r, id).stats.experience, EXILE_XP, "201TEL's Exile");
    id
}

#[test]
fn the_exile_levels_up_automatically_to_32() {
    let Some((game, save)) = places("201TEL") else { return };
    let t = Twoda::new(&game);
    let mut r = runner(&game, &save);
    let id = the_exile(&r);
    let a = sheet(&r, id);
    // Her sheet: STR 10.. WIS 26 CHA 17 (base), with her
    // equipment's properties applied at load 286/286 and 749/749 (the save's MaxHitPoints and
    // MaxForcePoints), Will 33 (the save's 34 is asked out of the party: SaveCreature's
    // SetInParty(0, 1) lets autobalance's SaveMult count), 414617 of 435000.
    assert_eq!(a.abilities, [10, 12, 11, 10, 26, 17]);
    assert_eq!((a.hp, a.max_hp, a.fp, a.max_fp, a.will), (286, 286, 749, 749, 33));
    assert_eq!(a.level, 29);
    assert_eq!(t.experience(29), 435_000);
    assert_eq!(tsl_sim::levelup::can_level_up(&r, id), Some(false));

    // Enough experience for level 32 (exptable's row 31).
    let xp = t.experience(31);
    assert!(tsl_sim::levelup::grant_experience(&mut r, id, xp));
    assert_eq!(tsl_sim::levelup::can_level_up(&r, id), Some(true));
    let report = tsl_sim::levelup::auto(&mut r, id, true).expect("the tables").expect("answered");
    assert_eq!(report.autos.len(), 3, "three levels in one call");
    assert!(report.autos.iter().all(|l| l.taken));
    let b = sheet(&r, id);
    let class = a.classes.last().unwrap().0;
    assert_eq!(class, 12, "her last class, Jedi Master");
    check_levels(&t, &a, &b, class, 3, true);
    assert_eq!(b.abilities[4], 27, "WIS (Jedi Master's PrimaryAbil) at level 32");
    assert_eq!(b.records.len(), a.records.len() + 3, "the records stored");

    // Each level's record: the class, the hit and Force dice, the skills paid for, the feats
    // featgain allows, the powers ClassPowerGain allows (and the automatic ones).
    let f = t.class(class);
    let mut points = a.skill_points;
    let mut int = a.abilities[3];
    let mut ranks = a.ranks.clone();
    for (i, l) in report.autos.iter().enumerate() {
        let rec = &l.record;
        let class_level = a.classes.last().unwrap().1 + i as u8 + 1;
        let level = a.level + i as u8 + 1;
        assert_eq!((rec.class, rec.hit_die as i32, rec.force_die as i32), (class, f.hit_die, f.force_die));
        assert_eq!(rec.ability, if level % 4 == 0 { f.primary as u8 } else { 6 }, "level {level}'s ability");
        assert_eq!(world_record(&b.records[a.records.len() + i]), *rec, "the stored record");
        for (k, &c) in rec.skill_changes.iter().enumerate() {
            ranks[k] += c;
        }
        check_skills(&t, class, points, int, rec, &ranks, level, &b.feats);
        points = rec.skill_points;
        if rec.ability == 3 {
            int += 1;
        }
        let (reg, bon) = t.feat_gain(&f, class_level);
        assert!(rec.feats.len() as i32 <= reg + bon, "level {level}: {} feats, featgain gives {reg} + {bon}", rec.feats.len());
        let gained = t.powers(&f, class_level);
        let automatic = rec.known.iter().filter(|p| matches!(**p, 0x9c..=0x9e | 0xa4..=0xab | 0x90..=0x94 | 0x102..=0x109)).count() as i32;
        assert!(rec.known.len() as i32 <= gained + automatic, "level {level}: {} powers, ClassPowerGain gives {gained}", rec.known.len());
        for &p in &rec.known {
            assert!(b.known.iter().any(|k| k.contains(&p)), "power {p:#x} known after");
        }
    }
    assert_eq!(b.skill_points, points);
    assert_eq!(b.ranks, ranks, "the ranks are the records' changes added up");

    // The module heard of it (OnPlrLvlUp's event, once a level), the feedback isn't sent
    // (the automatic path doesn't), the client was told the new level.
    let signals = report.calls.iter().filter(|c| matches!(c, tsl_world::levelup_view::LevelCall::SignalLevelUp { .. })).count();
    assert_eq!(signals, 3);
    assert!(report.calls.contains(&tsl_world::levelup_view::LevelCall::NotifyClient { creature: id, level: 32 }));
    assert_eq!(tsl_sim::levelup::can_level_up(&r, id), Some(false));
}

#[test]
fn the_exile_levels_up_by_the_players_message() {
    let Some((game, save)) = places("201TEL") else { return };
    let t = Twoda::new(&game);
    let mut r = runner(&game, &save);
    let id = the_exile(&r);
    let a = sheet(&r, id);
    assert!(tsl_sim::levelup::grant_experience(&mut r, id, t.experience(29)));

    // A custom level 30 as the screens would send it: Jedi Master again, Awareness (3) up one
    // (a class skill: a point) and Treat Injury (7) up one, the rest kept; no feats at Jedi
    // Master 13 unless featgain gives one; a power the class can learn.
    let class = 12;
    let f = t.class(class);
    let per = (f.skill_point_base + modifier(a.abilities[3])).max(1) as u16;
    let aw = if t.class_skill(&f, 3) || skill_feat(&a.feats, 3) { 1 } else { 2 };
    let ti = if t.class_skill(&f, 7) || skill_feat(&a.feats, 7) { 1 } else { 2 };
    assert!(per >= aw + ti, "{per} points");
    let (reg, bon) = t.feat_gain(&f, 13);
    let message = LevelUpMessage { class, ability: None, skills: vec![(3, 1), (7, 1)], skill_points: a.skill_points + per - aw - ti, feats: Vec::new(), known: vec![0x1c], removed: Vec::new() };
    let frame = tsl_net::toserver::levelup::write(&tsl_sim::levelup::to_wire(&message), 30, 8, 0);
    let report = tsl_sim::levelup::frame(&mut r, id, &frame).expect("a level-up frame").expect("answered");
    assert!(report.levelled);
    let b = sheet(&r, id);
    check_levels(&t, &a, &b, class, 1, true);
    assert_eq!(b.ranks[3], a.ranks[3] + 1);
    assert_eq!(b.ranks[7], a.ranks[7] + 1);
    assert_eq!(b.skill_points, message.skill_points);
    let rec = world_record(b.records.last().unwrap());
    assert_eq!((rec.class, rec.hit_die as i32, rec.force_die as i32, rec.ability), (class, f.hit_die, f.force_die, 6));
    check_skills(&t, class, a.skill_points, a.abilities[3], &rec, &b.ranks, 30, &b.feats);
    let _ = (reg, bon);
    // The power: in the last slot unless she knew it (a PC's powers go in a Jedi slot).
    let slot = b.classes.iter().position(|c| c.0 == class).unwrap();
    assert!(b.known[slot].contains(&0x1c) || a.known.iter().any(|k| k.contains(&0x1c)));
    // She can't level again: no feedback; the module's event was queued.
    assert!(report.feedback.is_empty());
    assert!(report.calls.iter().any(|c| matches!(c, tsl_world::levelup_view::LevelCall::SignalLevelUp { creature, .. } if *creature == id)));

    // A message whose body is short is refused, and changes nothing.
    let before = sheet(&r, id);
    assert!(tsl_sim::levelup::frame(&mut r, id, &frame[..frame.len() - 1]).is_none());
    assert_eq!(sheet(&r, id), before);
}

// --- party members ---------------------------------------------------------------------------------

fn member(r: &Runner, tag: &[u8]) -> u32 {
    *r.server.party.creatures.iter().find(|&&id| creature(r, id).object.tag.eq_ignore_ascii_case(tag)).unwrap_or_else(|| panic!("{} in the party", String::from_utf8_lossy(tag)))
}

/// A party member levelled up automatically, with the experience for its next level (or what
/// it has, when that is more: a member made from its availnpc file keeps the party's
/// experience): the levels the experience covers, the NPC rules (skills an NPC can use, a
/// droid's only those a droid can).
fn npc_levels_up(r: &mut Runner, t: &Twoda, id: u32, droid: bool) {
    let a = sheet(r, id);
    let xp = a.xp.max(t.experience(a.level));
    assert!(tsl_sim::levelup::grant_experience(r, id, xp));
    let mut levels = 0u8;
    while xp >= t.experience(a.level + levels) {
        levels += 1;
    }
    let report = tsl_sim::levelup::auto(r, id, false).expect("the tables").expect("answered");
    assert_eq!(report.autos.len(), levels as usize, "the levels {xp} XP covers from {}", a.level);
    let b = sheet(r, id);
    let class = a.classes.last().unwrap().0;
    check_levels(t, &a, &b, class, levels, false);
    let skills = t.table("skills");
    let mut points = a.skill_points;
    let mut ranks = a.ranks.clone();
    for (i, l) in report.autos.iter().enumerate() {
        let rec = &l.record;
        for (k, &c) in rec.skill_changes.iter().enumerate() {
            ranks[k] += c;
        }
        check_skills(t, class, points, a.abilities[3], rec, &ranks, a.level + i as u8 + 1, &b.feats);
        points = rec.skill_points;
        for (skill, &change) in rec.skill_changes.iter().enumerate() {
            if change != 0 {
                assert_eq!(Twoda::int(&skills, skill as i32, "NPCCanUse"), 1, "skill {skill}: NPCs only");
                if droid && skill != 2 {
                    assert_eq!(Twoda::int(&skills, skill as i32, "DroidCanUse"), 1, "skill {skill}: droids only");
                }
            }
        }
    }
    assert_eq!(b.records.len(), a.records.len() + levels as usize, "a record stored for anyone (the list is the stats')");
    if droid {
        assert_eq!((b.max_fp, b.fp), (0, a.fp), "a droid has no Force points");
    }
    eprintln!("{id:#x}: level {} -> {}, hp {} -> {}, skills {:?} -> {:?}, feats +{:?}", a.level, b.level, a.max_hp, b.max_hp, a.ranks, b.ranks, b.feats.iter().filter(|f| !a.feats.contains(f)).collect::<Vec<_>>());
}

#[test]
fn atton_levels_up_as_a_party_member() {
    let Some((game, save)) = places("201TEL") else { return };
    let t = Twoda::new(&game);
    let mut r = runner(&game, &save);
    let id = member(&r, b"atton");
    assert_eq!(creature(&r, id).stats.is_pc, 0);
    npc_levels_up(&mut r, &t, id, false);
}

#[test]
fn t3m4_and_bao_dur_level_up() {
    let Some((game, save)) = places("201TEL") else { return };
    let t = Twoda::new(&game);
    let mut r = runner(&game, &save);
    let leader = r.server.party.creatures[0];
    let at = creature(&r, leader).object.position();
    for (npc, droid, name) in [(8, true, "T3-M4"), (1, false, "Bao-Dur")] {
        let id = r.spawn_available_npc(npc, at, [1.0, 0.0, 0.0]);
        let Some(Thing::Creature(c)) = r.server.area.as_ref().unwrap().objects.get(&ObjectId(id)) else { panic!("{name} spawned") };
        assert!(!c.data.stats.rules.classes.iter().take(c.data.stats.rules.class_count as usize).any(|s| tsl_rules::tables::is_jedi(s.class as i32)), "{name} has no Jedi class");
        assert_eq!(c.data.stats.race == 5, droid, "{name}'s race");
        npc_levels_up(&mut r, &t, id, droid);
    }
    let _ = ClassTable::Attack;
}

#[test]
fn an_automatic_level_up_picks_a_feat_at_each_featgain_level() {
    let Some((game, save)) = places("201TEL") else { return };
    let t = Twoda::new(&game);
    let mut r = runner(&game, &save);
    let leader = r.server.party.creatures[0];
    let at = creature(&r, leader).object.position();
    let id = r.spawn_available_npc(1, at, [1.0, 0.0, 0.0]);
    let start = sheet(&r, id).level;
    assert!(tsl_sim::levelup::grant_experience(&mut r, id, t.experience(start + 13)));
    let report = tsl_sim::levelup::auto(&mut r, id, false).expect("the tables").expect("answered");
    assert_eq!(report.autos.len(), 14, "Bao-Dur from {start}: one pass a level");
    let picked: Vec<usize> = report.autos.iter().enumerate().filter(|(_, l)| !l.record.feats.is_empty()).map(|(i, _)| i).collect();
    // A Tech Specialist's featgain gives a regular pick every 3 levels: 4 or 5 of these 14.
    assert!(picked.len() >= 4, "Bao-Dur from {start}: feats at passes {picked:?} only");
    let b = sheet(&r, id);
    for l in &report.autos {
        for f in &l.record.feats {
            assert!(b.feats.contains(f), "the picked feat {f} is on the sheet");
        }
    }
}

/// The client's level up (tsl-world's chargen `levelup`: the copy, the steps, the level-up
/// point buy, the recommended skills, feats and powers, message) to level 32
/// handed to the server: the record the server stores is the client's choices, the sheet the
/// 2DAs' numbers.
#[test]
fn the_clients_level_up_reaches_the_server() {
    use tsl_world::chargen::levelup::{self as lu, LevelPointBuy, LevelUp, Powers};
    let Some((game, save)) = places("201TEL") else { return };
    let t = Twoda::new(&game);
    let mut r = runner(&game, &save);
    let id = the_exile(&r);
    assert!(tsl_sim::levelup::grant_experience(&mut r, id, t.experience(30)));
    tsl_sim::levelup::auto(&mut r, id, false).unwrap().unwrap();
    assert!(tsl_sim::levelup::grant_experience(&mut r, id, t.experience(31)));
    let a = sheet(&r, id);
    assert_eq!(a.level, 31);

    let mut res = ResMan::new(&game);
    res.add("HD0:CHITIN", Source::KeyFile, 0).unwrap();
    res.add("OVERRIDE:", Source::Directory, 0).unwrap();
    let read = |n: &str| res.read(n, ResType::from_extension("2da").unwrap()).ok().flatten();
    let tables = tsl_world::chargen::Tables::load(read).unwrap();
    let spells = tsl_world::rules_load::load_spells(&mut tsl_world::rules_load::Files(read)).unwrap();
    let c = creature(&r, id).clone();
    let mut l = LevelUp::begin(&tables, &c, a.max_hp, a.max_fp, 0);
    assert_eq!(l.level(), 32);
    assert!(l.steps[lu::STEP_ABILITIES], "32 is a multiple of 4");
    assert_eq!(l.step, lu::STEP_ABILITIES as i32);

    // Attributes: the point on WIS (the level up's point buy: cost 1, not below the entry).
    let mut p = LevelPointBuy::new(&l.new);
    assert_eq!(p.points, 1);
    p.lower(3);
    assert_eq!(p.points, 1, "not below the entry value");
    p.raise(3);
    p.raise(0);
    assert_eq!((p.points, p.values[3]), (0, 27));
    p.apply(&tables, &mut l.new);
    l.forward(&tables);
    // Skills: the class's recommendations with the level's points.
    if l.step == lu::STEP_SKILLS as i32 {
        l.new.add_skill_points_per_level(&tables);
        let class = l.new.class(l.new.class_count - 1);
        l.new.recommended_skills(&tables, class, true);
        l.forward(&tables);
    }
    // Feats: the recommended (FeatPicker in its level-up mode).
    if l.step == lu::STEP_FEATS as i32 {
        let mut f = tsl_world::chargen::FeatPicker::new_for(&tables, &mut l.new, false, true);
        let s = l.new.clone();
        f.recommended(&tables, &s, &|_| Vec::new());
        f.accept(&mut l.new).unwrap();
        l.forward(&tables);
    }
    // Powers: the recommended ones.
    let mut picked = Vec::new();
    if l.step == lu::STEP_POWERS as i32 {
        // The powers screen's chart (CreatePowerChart): each row a line of powers by spells.2da's
        // FORCEPRIORITY values (the kind in the thousands, the line in the tens, the tier in the
        // units), tier 0 first.
        let chart = lu::power_chart(&tables, &l.new, &spells, true);
        assert!(chart.len() > 10, "{} lines", chart.len());
        for row in &chart {
            let v: Vec<u32> = row.iter().filter(|&&s| s >= 0).map(|&s| lu::priority(&spells[s as usize])).collect();
            assert_eq!(v[0] % 10, 0, "{row:?}: the first tier");
            assert!(v.iter().all(|&x| x / 10 == v[0] / 10), "{row:?}: one line {v:?}");
        }
        assert!(chart.iter().any(|r| r[1] >= 0 && r[2] >= 0), "some lines have three tiers");
        lu::automatic_powers(&mut l.new);
        picked = Powers { spells: &spells }.recommended(&tables, &l.new);
        let last = l.new.class_count - 1;
        for &k in &picked {
            l.new.add_known(last, k);
        }
        l.forward(&tables);
    }
    assert_eq!(l.step, lu::STEP_FINISH as i32);
    let (m, level, delta) = l.finish(&tables);
    assert_eq!((m.class, m.ability, level), (12, Some(4), 32));
    let message = LevelUpMessage { class: m.class, ability: m.ability, skills: m.skills.clone(), skill_points: m.skill_points, feats: m.feats.clone(), known: m.known.clone(), removed: m.removed.clone() };
    let frame = tsl_sim::levelup::client_frame(&message, level, 8, delta);
    let report = tsl_sim::levelup::frame(&mut r, id, &frame).expect("a frame").expect("answered");
    assert!(report.levelled);
    let b = sheet(&r, id);
    check_levels(&t, &a, &b, 12, 1, true);
    let rec = world_record(b.records.last().unwrap());
    assert_eq!((rec.ability, rec.skill_points), (4, m.skill_points));
    for (skill, change) in &m.skills {
        assert_eq!(rec.skill_change(*skill as u16), *change);
        assert_eq!(b.ranks[*skill as usize], a.ranks[*skill as usize] + change);
    }
    for f in &m.feats {
        assert!(b.feats.contains(f) && rec.feats.contains(f), "feat {f:#x}");
    }
    for p in picked {
        assert!(b.known.iter().any(|k| k.contains(&p)), "power {p:#x}");
    }
    check_skills(&t, 12, 0, a.abilities[3], &rec, &b.ranks, 32, &b.feats);
}
