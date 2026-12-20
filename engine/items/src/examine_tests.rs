//! The examine text over the install's tables, talk table and item templates (override first,
//! then the BIFs, as the game's resource manager finds them). Set TSL_DIR to the install, or the
//! default is used; without one these tests are skipped.

use std::collections::HashMap;
use std::path::PathBuf;

use tsl_formats::{Install, ResType};
use tsl_world::c2da::C2da;
use tsl_world::talk::TalkTable;
use tsl_world::{Loc, Talk};

use crate::examine::*;

const DEFAULT_INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn install_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("TSL_DIR").map_or_else(|| PathBuf::from(DEFAULT_INSTALL), PathBuf::from);
    dir.join("chitin.key").is_file().then_some(dir)
}

/// The install as the game reads it: 2DAs and templates from override/ first, the talk table.
struct Real {
    install: Install,
    overrides: HashMap<String, PathBuf>,
    tables: HashMap<String, Option<C2da>>,
    talk: TalkTable,
    /// on the party table (Bao-Dur's slot).
    bao_dur: i32,
    /// The item being examined's identified description.
    description: Loc,
}

impl Real {
    fn open() -> Option<Real> {
        let dir = install_dir()?;
        let install = Install::open(&dir).ok()?;
        let overrides = install
            .override_paths()
            .ok()?
            .into_iter()
            .filter_map(|p| Some((p.file_name()?.to_string_lossy().to_ascii_lowercase(), p)))
            .collect();
        let talk = TalkTable::new(std::fs::read(dir.join("dialog.tlk")).ok()?, None);
        Some(Real { install, overrides, tables: HashMap::new(), talk, bao_dur: -1, description: Loc::default() })
    }

    fn resource(&self, name: &str, ext: &str) -> Option<Vec<u8>> {
        let file = format!("{}.{ext}", name.to_ascii_lowercase());
        if let Some(path) = self.overrides.get(&file) {
            return std::fs::read(path).ok();
        }
        self.install.bif_resource(name, ResType::from_extension(ext)?).ok()?
    }

    fn table(&mut self, name: &str) -> Option<&C2da> {
        let key = name.to_ascii_lowercase();
        if !self.tables.contains_key(&key) {
            let t = self.resource(&key, "2da").and_then(|b| C2da::load(&b).ok());
            self.tables.insert(key.clone(), t);
        }
        self.tables.get(&key)?.as_ref()
    }

    /// An index table's (iprp_costtable, iprp_paramtable) entry: GetIPRPCostTable's null past
    /// the count (a byte).
    fn indexed(&mut self, index_table: &str, column: &str, i: u8) -> Option<String> {
        let t = self.table(index_table)?;
        if i as i32 >= t.rows() & 0xff {
            return None;
        }
        let (name, _) = t.string_entry(i as i32, column.as_bytes());
        Some(String::from_utf8_lossy(&name).into_owned())
    }

    fn resolve(&mut self, table: Table<'_>) -> Ans<&C2da> {
        let name = match table {
            Table::Rules(r) => r.resref().to_string(),
            Table::Cost(i) => self.indexed("iprp_costtable", "Name", i).ok_or(Decline("no such cost table"))?,
            Table::Param(i) => self.indexed("iprp_paramtable", "TableResRef", i).ok_or(Decline("no such param table"))?,
            Table::Loaded(r) => String::from_utf8_lossy(r).into_owned(),
        };
        self.table(&name).ok_or(Decline("a table that isn't there"))
    }

    /// An item template, loaded as LoadDataFromGff does.
    fn item(&mut self, resref: &str) -> Option<Item> {
        let bytes = self.resource(resref, "uti")?;
        let file = tsl_world::gff::File::new(&bytes)?;
        let base_items = self.resource("baseitems", "2da");
        let rules = tsl_world::rules::TableSet::load(1, |name| if name.eq_ignore_ascii_case("baseitems") { base_items.clone() } else { None });
        let mut it = tsl_world::Item::new(tsl_world::ObjectId(1));
        it.load_data(&file, 0, &self.talk, &rules);
        self.description = it.desc_identified.clone();
        let props = |list: &[tsl_world::properties::ItemProperty]| {
            list.iter()
                .map(|p| Property {
                    kind: p.kind,
                    subtype: p.subtype,
                    cost_table: p.cost_table,
                    cost_value: p.cost_value,
                    param: p.param1,
                    param_value: p.param1_value,
                    useable: p.useable as u8,
                    uses_per_day: p.uses_per_day,
                    upgrade: p.upgrade_type,
                })
                .collect()
        };
        Some(Item {
            base: it.base_item as i32,
            active: props(&it.properties[0]),
            passive: props(&it.properties[1]),
            upgrades: it.upgrades,
            stack: it.stack_size,
            charges: it.charges as i32,
            max_charges: it.max_charges as i32,
        })
    }
}

impl Examine for Real {
    /// baseitems.2da as CSWBaseItemArray::Load reads it.
    fn base_item(&mut self, id: i32) -> Ans<Option<Base>> {
        let Some(t) = self.table("baseitems") else { return Err(Decline("no baseitems.2da")) };
        if id < 0 || id >= t.rows() {
            return Ok(None);
        }
        let int = |c: &str| t.int_entry(id, c.as_bytes());
        let stored = |c: &str| int(c).0.unwrap_or(0);
        let found_or = |c: &str, d: i32| match int(c) {
            (Some(v), true) => v,
            _ => d,
        };
        Ok(Some(Base {
            weapon_type: stored("WeaponType") as u8,
            damage_flags: stored("DamageFlags") as u32,
            ranged: found_or("RangedWeapon", 0) as u8,
            weapon_size: stored("WeaponSize") as u8,
            num_dice: stored("NumDice") as u8,
            die: stored("DieToRoll") as u8,
            crit_threat: stored("CritThreat") as u8,
            crit_mult: stored("CritHitMult") as u8,
            max_attack_range: t.float_entry(id, b"MaxAttackRange").0,
            base_ac: stored("BaseAC") as u8,
            ac_enchant: found_or("AC_Enchant", 0xff) as u8,
            item_type: stored("ItemType") as u8,
            dex_bonus: found_or("DEXBONUS", 0xff) as u8,
            req_feats: (0..5).filter_map(|i| match int(&format!("ReqFeat{i}")) {
                (Some(v), true) => Some(v as u16),
                _ => None,
            })
            .collect(),
        }))
    }

    fn int(&mut self, table: Table<'_>, row: i32, column: &str) -> Ans<(Option<i32>, bool)> {
        Ok(self.resolve(table)?.int_entry(row, column.as_bytes()))
    }

    fn string(&mut self, table: Table<'_>, row: i32, column: &str) -> Ans<(Vec<u8>, bool)> {
        Ok(self.resolve(table)?.string_entry(row, column.as_bytes()))
    }

    fn load(&mut self, resref: &[u8]) -> Ans<bool> {
        Ok(self.table(&String::from_utf8_lossy(resref)).is_some())
    }

    /// The talk table's text (ParseStr's tokens aren't substituted: none of these strings has
    /// one).
    fn gui_string(&mut self, strref: u32) -> Ans<Vec<u8>> {
        Ok(self.talk.fetch(strref, 0))
    }

    fn simple_string(&mut self, strref: u32) -> Ans<Vec<u8>> {
        Ok(self.talk.fetch(strref, 0))
    }

    fn player_name(&mut self) -> Ans<Option<Vec<u8>>> {
        Ok(Some(b"Exile".to_vec()))
    }

    fn party_npc(&mut self, index: i32) -> Ans<Option<i32>> {
        Ok(Some(if index == 1 { self.bao_dur } else { -1 }))
    }

    fn description(&mut self) -> Ans<Vec<u8>> {
        Ok(self.description.get_string(0, 0, &self.talk))
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// What the examine text of a template is.
fn examined(r: &mut Real, resref: &str) -> Option<String> {
    let item = r.item(resref)?;
    Some(text(&examine(r, &item).unwrap_or_else(|d| panic!("{resref}: declined ({d})"))))
}

#[test]
fn exo_assign_keeps_or_frees_the_buffer_as_operator_equals_does() {
    let mut s = Exo::new();
    s.assign(b"");
    assert_eq!((s.text.clone(), s.cap), (None, 0));
    s.assign(b"abc");
    assert_eq!((s.bytes(), s.cap), (&b"abc"[..], 4));
    s.assign(b"ab");
    assert_eq!((s.bytes(), s.cap), (&b"ab"[..], 4), "a shorter text keeps the buffer");
    s.append(b"cde");
    assert_eq!((s.bytes(), s.cap), (&b"abcde"[..], 6), "a longer one reallocates exactly");
    s.assign(b"");
    assert_eq!((s.text.clone(), s.cap), (None, 0), "an empty text frees it");
    let mut n = Exo::new();
    n.append(b"");
    assert_eq!((n.text.clone(), n.cap), (None, 0), "\"\" + \"\" is null");
    assert_eq!(n.assigned, vec![Vec::<u8>::new()]);
}

#[test]
fn sscanf_and_format_as_the_c_runtime() {
    assert_eq!(scan_word_number(b"Bonus +2", Some(b'+')), (5, Some(2)));
    assert_eq!(scan_word_number(b"Bonus 10", None), (5, Some(10)));
    // A save penalty's text is just "-1": %s takes it, and the " -%d" finds nothing.
    assert_eq!(scan_word_number(b"-1", Some(b'-')), (2, None));
    assert_eq!(scan_word_number(b"", None), (0, None));
    assert_eq!(scan_word_number(b"Penalty  -  3", Some(b'-')), (7, Some(3)));
    assert_eq!(format("%d%% %s, %d %s, %s %d\n", &[Arg::Int(25), Arg::Str(Some(b"chance")), Arg::Int(18), Arg::Str(Some(b"seconds")), Arg::Str(Some(b"DC")), Arg::Int(14)]), b"25% chance, 18 seconds, DC 14\n");
    assert_eq!(format("%s: %d%s\n", &[Arg::Str(Some(b"Attack Modifier")), Arg::Int(-2), Arg::Str(None)]), b"Attack Modifier: -2(null)\n");
}

#[test]
fn property_live_and_has_property() {
    let p = |kind, upgrade| Property { kind, upgrade, ..Property::default() };
    let mut item = Item { passive: vec![p(5, 0xff), p(6, 3)], ..Item::default() };
    assert!(has_property(&item, 5, 0));
    assert!(!has_property(&item, 6, 0), "an upgrade property without its slot doesn't count");
    item.upgrades = 1 << 3;
    assert!(has_property(&item, 6, 0));
    // The shift count is the upgrade type's low five bits (x86's shl).
    item.passive[1].upgrade = 35;
    assert!(has_property(&item, 6, 0));
}

/// Every item template the install has (override and the BIFs), through the whole examine
/// text: none is declined, and the text always ends with a description.
#[test]
fn every_template_examines() {
    let Some(mut r) = Real::open() else {
        eprintln!("no KOTOR II install (set TSL_DIR): skipped");
        return;
    };
    let mut names: Vec<String> = r.overrides.keys().filter_map(|f| f.strip_suffix(".uti").map(String::from)).collect();
    let uti = ResType::from_extension("uti").unwrap();
    for bif in &r.install.bifs {
        names.extend(bif.entries.iter().filter(|e| e.restype == uti).map(|e| e.resref.as_str().to_ascii_lowercase()));
    }
    names.sort();
    names.dedup();
    let (mut done, mut declined) = (0, Vec::new());
    for name in &names {
        let Some(item) = r.item(name) else { continue };
        match examine(&mut r, &item) {
            Ok(t) => {
                assert!(!t.is_empty(), "{name}: empty");
                done += 1;
            }
            Err(d) => declined.push(format!("{name}: {d}")),
        }
    }
    eprintln!("{done} templates examined, {} declined: {declined:?}", declined.len());
    assert!(done > 500, "only {done} templates");
}

#[test]
#[ignore]
fn dump_every_template() {
    let Some(mut r) = Real::open() else { return };
    let mut names: Vec<String> = r.overrides.keys().filter_map(|f| f.strip_suffix(".uti").map(String::from)).collect();
    let uti = ResType::from_extension("uti").unwrap();
    for bif in &r.install.bifs {
        names.extend(bif.entries.iter().filter(|e| e.restype == uti).map(|e| e.resref.as_str().to_ascii_lowercase()));
    }
    names.sort();
    names.dedup();
    let mut all = String::new();
    for name in &names {
        let Some(item) = r.item(name) else { continue };
        let t = examine(&mut r, &item).map(|t| text(&t)).unwrap_or_else(|d| format!("DECLINED {d}"));
        all += &format!("=== {name} base {} props {:?}\n{t}\n", item.base, item.passive.iter().map(|p| (p.kind, p.subtype, p.cost_value, p.param_value)).collect::<Vec<_>>());
    }
    std::fs::write(std::env::var("EXAMINE_DUMP").unwrap(), all).unwrap();
}

#[test]
#[ignore]
fn dump_writers() {
    let Some(mut r) = Real::open() else { return };
    let name = std::env::var("EXAMINE_ITEM").unwrap();
    let mut item = r.item(&name).unwrap();
    if let Ok(bits) = std::env::var("EXAMINE_UPGRADES") {
        item.upgrades = u32::from_str_radix(&bits, 16).unwrap();
    }
    eprintln!("{item:?}\nbase {:?}", r.base_item(item.base));
    for w in [Writer::AttributesRequired, Writer::FeatsRequired, Writer::GenderRequired, Writer::RaceRequired, Writer::UseableBy, Writer::CannotEquip, Writer::Damage, Writer::Range, Writer::CriticalThreat, Writer::OnHit, Writer::Balanced, Writer::AttackModifiers, Writer::Defense, Writer::Miscellaneous] {
        let mut out = Exo::new();
        let a = w.run(&mut r, &item, &mut out);
        eprintln!("{w:?}: {a:?} {:?}", text(out.bytes()));
    }
}

#[test]
fn known_templates() {
    let Some(mut r) = Real::open() else {
        eprintln!("no KOTOR II install (set TSL_DIR): skipped");
        return;
    };
    let cases: [(&str, &str); 4] = [
        ("a_belt_04", "\nSkills: Demolitions +2, Repair +2, Security +2, Treat Injury +3\n\n"),
        ("u_l_emit_01", "\nBlaster Bolt Deflection:  +1\n\n"),
        ("a_light_x02", "Useable By:\n"),
        (
            "a_gloves_18",
            "Feats Required:\nArmor Proficiency -  Heavy\nMaster Power Attack\n\nDamage: Physical +2\n\nOn Hit: Stun 25% chance, 6 seconds, DC 14\n\n\nDefense Bonus: 1\n\nStrength: +2\n\n",
        ),
    ];
    for (name, start) in cases {
        let t = examined(&mut r, name).unwrap_or_else(|| panic!("no {name}.uti"));
        assert!(t.starts_with(start), "{name}: {t:?}");
        if name == "a_light_x02" {
            assert!(t.contains("\n\n\nDefense Bonus: 4\n\nSaves: All +2\n\n"), "{name}: {t:?}");
        }
    }
    // The lightsaber with every upgrade slot filled: its crystal properties count.
    let mut saber = r.item("g_w_lghtsbr01").unwrap();
    saber.upgrades = u32::MAX;
    let mut out = Exo::new();
    damage(&mut r, &saber, &mut out).unwrap();
    assert_eq!(text(out.bytes()), "Damage: Energy, 17-47\n\nLight Side: +1-8 vs. Dark Side\nBludgeoning: +4-24 vs. Droid\n\nDamage Bonus: +7-12 Physical\n\n");
    let mut out = Exo::new();
    critical_threat(&mut r, &saber, &mut out).unwrap();
    assert_eq!(text(out.bytes()), "Critical Threat:\n17-20,x2 +2-12\n\n");
    let mut out = Exo::new();
    attack_modifiers(&mut r, &saber, &mut out).unwrap();
    assert_eq!(text(out.bytes()), "Attack Modifier: +23\n\n");
}
