use std::collections::HashMap;

use super::*;

// --- LoadFromTemplate ---

#[derive(Default)]
struct Utc {
    stats: u32,
    fields: HashMap<&'static str, u32>,
    log: Vec<String>,
    opens: Vec<String>,
    present: Vec<&'static [u8]>,
}

impl Utc {
    fn get(&mut self, label: &str) -> u32 {
        self.log.push(format!("read {label}"));
        self.fields.get(label).copied().unwrap_or(0)
    }
}

impl TemplateSteps for Utc {
    fn read_stats(&mut self) -> u32 {
        self.log.push("stats".into());
        self.stats
    }
    fn read_scripts(&mut self) {
        self.log.push("scripts".into());
    }
    fn read_items(&mut self, use_templates: bool) {
        self.log.push(format!("items {use_templates}"));
    }
    fn read_spells(&mut self) {
        self.log.push("spells".into());
    }
    fn byte(&mut self, label: &str) -> u8 {
        self.get(label) as u8
    }
    fn word(&mut self, label: &str) -> u16 {
        self.get(label) as u16
    }
    fn int(&mut self, label: &str) -> i32 {
        self.get(label) as i32
    }
    fn float(&mut self, label: &str) -> u32 {
        self.get(label)
    }
    fn set_disguised(&mut self, value: u32) {
        self.log.push(format!("+116c {value}"));
    }
    fn set_disguise_appearance(&mut self, value: u16) {
        self.log.push(format!("+1170 {value}"));
    }
    fn set_stealth(&mut self, on: u32) {
        self.log.push(format!("SetActivity(1, {on}, 0)"));
    }
    fn load_object_state(&mut self) {
        self.log.push("LoadObjectState".into());
    }
    fn set_joining_xp(&mut self, xp: i32) {
        self.log.push(format!("+26c {xp}"));
    }
    fn set_position(&mut self, position: [u32; 3]) {
        self.log.push(format!("SetPosition {:?}", position.map(f32::from_bits)));
    }
    fn set_orientation(&mut self, orientation: [u32; 3]) {
        self.log.push(format!("SetOrientation {:?}", orientation.map(f32::from_bits)));
    }
    fn post_process(&mut self) {
        self.log.push("PostProcess".into());
    }
}

#[test]
fn load_from_template_in_order() {
    let mut w = Utc::default();
    w.fields.insert("PM_IsDisguised", 1);
    w.fields.insert("PM_Appearance", 77);
    w.fields.insert("StealthMode", 1);
    w.fields.insert("XPosition", 1.5f32.to_bits());
    w.fields.insert("YOrientation", 1.0f32.to_bits());
    w.fields.insert("JoiningXP", 250);
    assert_eq!(load_from_template_body(&mut w, true), 1);
    assert_eq!(
        w.log,
        [
            "stats",
            "scripts",
            "items true",
            "spells",
            "read PM_IsDisguised",
            "+116c 1",
            "read PM_Appearance",
            "+1170 77",
            "read StealthMode",
            "SetActivity(1, 1, 0)",
            "LoadObjectState",
            "read XPosition",
            "read YPosition",
            "read ZPosition",
            "read XOrientation",
            "read YOrientation",
            "read ZOrientation",
            "read JoiningXP",
            "+26c 250",
            "SetPosition [1.5, 0.0, 0.0]",
            "SetOrientation [0.0, 1.0, 0.0]",
            "PostProcess",
        ]
    );
}

#[test]
fn no_disguise_no_appearance_read_and_a_zero_orientation_is_left() {
    let mut w = Utc::default();
    w.fields.insert("XOrientation", (-0.0f32).to_bits());
    load_from_template_body(&mut w, false);
    assert!(!w.log.iter().any(|l| l.contains("PM_Appearance") || l.contains("+1170") || l.contains("SetOrientation")));
    assert!(w.log.contains(&"items false".to_string()));
    // ReadStatsFromGff failing stops it.
    let mut w = Utc { stats: 1, ..Utc::default() };
    assert_eq!(load_from_template_body(&mut w, true), 0);
    assert_eq!(w.log, ["stats"]);
}

#[test]
fn the_template_or_nw_badger() {
    let open = |w: &mut Utc, name: &[u8]| {
        w.opens.push(String::from_utf8_lossy(name).into_owned());
        w.present.contains(&name)
    };
    let mut w = Utc { present: vec![b"n_dog"], ..Utc::default() };
    assert_eq!(load_from_template(&mut w, b"n_dog", true, open), 1);
    assert_eq!(w.opens, ["n_dog"]);
    let mut w = Utc { present: vec![b"NW_BADGER"], ..Utc::default() };
    assert_eq!(load_from_template(&mut w, b"gone", true, open), 1);
    assert_eq!(w.opens, ["gone", "NW_BADGER"]);
    let mut w = Utc::default();
    assert_eq!(load_from_template(&mut w, b"gone", true, open), 0);
    assert!(w.log.is_empty());
}

// --- ReadItemsFromGff ---

#[derive(Default)]
struct Items {
    size: u32,
    cell: Option<i32>,
    party: bool,
    lists: HashMap<&'static str, Vec<(u32, u32, Option<[u8; 16]>, bool)>>,
    existing: HashMap<u32, u32>,
    refuse: Vec<u32>,
    log: Vec<String>,
}

impl ItemsLoad for Items {
    type Item = u32;
    fn size(&mut self) -> u32 {
        self.size
    }
    fn appearance_size(&mut self) -> Option<i32> {
        self.log.push("SIZECATEGORY".into());
        self.cell
    }
    fn set_size(&mut self, size: u32) {
        self.log.push(format!("+53c {size}"));
    }
    fn party_holds(&mut self) -> bool {
        self.party
    }
    fn set_unfit(&mut self, value: u32) {
        self.log.push(format!("+11e0 {value}"));
    }
    fn list(&mut self, label: &str) -> Option<u32> {
        self.lists.get(label).map(|l| l.len() as u32)
    }
    fn object_id(&mut self, label: &str, index: u32) -> u32 {
        self.lists[label][index as usize].0
    }
    fn element_type(&mut self, label: &str, index: u32) -> u32 {
        self.lists[label][index as usize].1
    }
    fn object_exists(&mut self, id: u32) -> bool {
        self.existing.contains_key(&id)
    }
    fn new_item(&mut self, id: u32) -> u32 {
        self.log.push(format!("new {id:#x}"));
        id
    }
    fn load_item(&mut self, item: &mut u32, _label: &str, _index: u32) -> bool {
        self.log.push(format!("LoadItem {item:#x}"));
        true
    }
    fn template_name(&mut self, label: &str, index: u32, field: &str) -> Option<[u8; 16]> {
        self.log.push(format!("{field}"));
        self.lists[label][index as usize].2
    }
    fn load_item_template(&mut self, _item: &mut u32, _name: &[u8; 16]) -> bool {
        true
    }
    fn read_dropable(&mut self, _item: &mut u32, _label: &str, _index: u32) {
        self.log.push("Dropable".into());
    }
    fn delete_item(&mut self, item: u32) {
        self.log.push(format!("delete {item:#x}"));
    }
    fn existing_item(&mut self, id: u32) -> Option<(u32, u32)> {
        self.existing.get(&id).map(|&p| (id, p))
    }
    fn set_possessor(&mut self, item: &mut u32, flag: u32) {
        self.log.push(format!("possessor {item:#x} {flag}"));
    }
    fn can_equip(&mut self, item: &mut u32, slot: &mut u32) -> bool {
        self.log.push(format!("CanEquip {item:#x} {slot:#x}"));
        !self.refuse.contains(item)
    }
    fn equip(&mut self, slot: u32, item: u32) {
        self.log.push(format!("Equip {slot:#x} {item:#x}"));
    }
    fn add_item(&mut self, item: u32, repository: u32, a: u32, b: u32, c: u32) -> (u32, Option<u32>) {
        self.log.push(format!("AddItem {item:#x} repo {repository} ({a}, {b}, {c})"));
        (1, Some(item))
    }
    fn creature_id(&mut self) -> u32 {
        0x40
    }
}

const RES: Option<[u8; 16]> = Some([b'a'; 16]);

#[test]
fn read_items_in_order() {
    let mut w = Items { size: 0, cell: Some(3), party: true, ..Items::default() };
    w.lists.insert("Equip_ItemList", vec![(0x100, 0x10, RES, true), (0x101, 2, RES, true)]);
    w.lists.insert("ItemList", vec![(0x102, 0, RES, true)]);
    w.refuse = vec![INVALID];
    // With templates and without ids (LoadFromTemplate's (0, 1, 1)): every new item has
    // OBJECT_INVALID; both equips are refused here, the body slot's sets.
    read_items_from_gff(&mut w, false, 1, true).unwrap();
    assert_eq!(
        w.log,
        [
            "SIZECATEGORY",
            "+53c 3",
            "+11e0 0",
            "new 0x7f000000",
            "EquippedRes",
            "Dropable",
            "possessor 0x7f000000 1",
            "CanEquip 0x7f000000 0x10",
            "AddItem 0x7f000000 repo 1 (1, 0, 0)",
            "new 0x7f000000",
            "EquippedRes",
            "Dropable",
            "possessor 0x7f000000 1",
            "CanEquip 0x7f000000 0x2",
            "+11e0 1",
            "AddItem 0x7f000000 repo 1 (1, 0, 0)",
            "new 0x7f000000",
            "InventoryRes",
            "Dropable",
            "AddItem 0x7f000000 repo 1 (0, 0, 1)",
            "possessor 0x7f000000 1",
        ]
    );
}

#[test]
fn ids_existing_items_and_failed_templates() {
    let mut w = Items { size: 4, ..Items::default() };
    w.lists.insert("Equip_ItemList", vec![(0x100, 0x10, RES, true), (0x101, 0x20, None, true), (0x103, 0x20, RES, true)]);
    w.lists.insert("ItemList", vec![(0x102, 0, RES, true), (0x104, 0, RES, true)]);
    w.existing.insert(0x100, 0x40);
    w.existing.insert(0x102, 0x41);
    w.existing.insert(0x104, 0x40);
    w.refuse = vec![0x103];
    // A save's (1, flag 0, no templates): LoadItem; the existing 0x100 is the creature's and is
    // equipped again; 0x102 is another's and left; a refused new one goes to (the
    // party table's : 0 here) with AddItem(1, 0, 0).
    read_items_from_gff(&mut w, true, 0, false).unwrap();
    assert_eq!(
        w.log,
        [
            "+11e0 0",
            "possessor 0x100 0",
            "CanEquip 0x100 0x10",
            "Equip 0x10 0x100",
            "new 0x101",
            "LoadItem 0x101",
            "possessor 0x101 0",
            "CanEquip 0x101 0x20",
            "Equip 0x20 0x101",
            "new 0x103",
            "LoadItem 0x103",
            "possessor 0x103 0",
            "CanEquip 0x103 0x20",
            "AddItem 0x103 repo 0 (1, 0, 0)",
            "AddItem 0x104 repo 1 (0, 0, 1)",
        ]
    );
    // A template that isn't there: the new item deleted.
    let mut w = Items { size: 4, ..Items::default() };
    w.lists.insert("ItemList", vec![(0x102, 0, None, true)]);
    read_items_from_gff(&mut w, false, 1, true).unwrap();
    assert_eq!(w.log, ["+11e0 0", "new 0x7f000000", "InventoryRes", "delete 0x7f000000"]);
    // The size cell missing: the game's stack leftover.
    let mut w = Items::default();
    assert!(read_items_from_gff(&mut w, false, 1, true).is_err());
}

// --- PostProcess ---

#[derive(Default)]
struct Post {
    is_pc: u32,
    faction: u32,
    factions: Vec<u32>,
    pc_faction: bool,
    hp: Vec<i16>,
    pc: u32,
    log: Vec<String>,
}

impl PostSteps for Post {
    fn stats_is_pc(&mut self) -> u32 {
        self.is_pc
    }
    fn stats_faction(&mut self) -> u32 {
        self.faction
    }
    fn set_stats_faction(&mut self, id: u32) {
        self.log.push(format!("+78 {id:#x}"));
    }
    fn set_stats_faction_joined(&mut self, id: u32) {
        self.log.push(format!("+7c {id}"));
    }
    fn equipped_items(&mut self) -> Vec<u32> {
        vec![1, 2]
    }
    fn repository_items(&mut self) -> Vec<u32> {
        vec![3]
    }
    fn set_pc(&mut self, value: u32) {
        self.log.push(format!("+10e8 {value}"));
        self.pc = value;
    }
    fn pc(&mut self) -> u32 {
        self.pc
    }
    fn pc_faction(&mut self) -> bool {
        self.pc_faction
    }
    fn faction_exists(&mut self, id: u32) -> bool {
        self.factions.contains(&id)
    }
    fn current_hit_points(&mut self) -> i16 {
        self.hp.remove(0)
    }
    fn set_commandable(&mut self, value: u32) {
        self.log.push(format!("+ec {value}"));
    }
    fn set_word_1114(&mut self, value: u16) {
        self.log.push(format!("+1114 {value}"));
    }
    fn set_raiseable(&mut self, value: u32) {
        self.log.push(format!("+f4 {value}"));
    }
    fn call(&mut self, call: PostCall) {
        self.log.push(format!("{call:?}"));
    }
}

#[test]
fn post_process_for_a_pc() {
    let mut w = Post { is_pc: 1, pc_faction: true, hp: vec![10], ..Post::default() };
    post_process(&mut w);
    assert_eq!(
        w.log,
        [
            "AiLevel4",
            "ItemFlag8 { item: 1 }",
            "ItemFlag8 { item: 2 }",
            "ItemFlag8 { item: 3 }",
            "ModuleTag",
            "+10e8 1",
            "JoinPcFaction",
            "+7c 0",
            "PathfindingSizes",
            "RaceEffect",
            "+f4 1",
            "UpdateAppearance",
        ]
    );
}

#[test]
fn post_process_factions_and_the_dead() {
    let mut w = Post { faction: 5, factions: vec![5], hp: vec![3], ..Post::default() };
    post_process(&mut w);
    assert_eq!(w.log, ["ModuleTag", "+10e8 0", "+78 0xffffffff", "JoinFaction(5)", "+7c 5", "PathfindingSizes", "RaceEffect", "UpdateAppearance"]);
    // A missing faction: Hostile1, 1. Dead at 0: the death animation, 0 and 0
    // (no second hit point read for a non-PC).
    let mut w = Post { faction: 9, hp: vec![0], ..Post::default() };
    post_process(&mut w);
    assert_eq!(w.log[3..], ["JoinHostile1(9)", "+7c 1", "PathfindingSizes", "RaceEffect", "DeadAnimation", "+ec 0", "+1114 0", "UpdateAppearance"]);
    // A PC at -5 keeps (-10 or fewer clears it); a PC without the manager's faction.
    let mut w = Post { is_pc: 1, hp: vec![-5, -5], ..Post::default() };
    post_process(&mut w);
    assert!(w.log.contains(&"+ec 0".to_string()) && !w.log.iter().any(|l| l.starts_with("+1114")) && !w.log.contains(&"JoinPcFaction".to_string()));
    let mut w = Post { is_pc: 1, hp: vec![-5, -10], ..Post::default() };
    post_process(&mut w);
    assert!(w.log.contains(&"+1114 0".to_string()));
}
