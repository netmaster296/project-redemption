//! Every item template of the install through tsl-items' CSWSItem lifts as tsl-world runs them
//! : the constructor (object::construct), LoadFromTemplate
//! with LoadDataFromGff and a container's list (object::load_from_template
//! object::read_container_items) and CopyItem (object::copy_item) as the stores' buy path and
//! SplitItem use it on a new item. Without the install the test passes without checking.

use std::path::Path;

use tsl_formats::{Install, ResType};
use tsl_resman::{Kind as Source, ResMan};
use tsl_world::git::load_item_template;
use tsl_world::item::{Item, flags};
use tsl_world::talk::TalkTable;
use tsl_world::{ObjectId, ObjectIds, TableSet};

const INSTALL: &str = match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" };

fn resref(name: &str) -> [u8; 16] {
    let mut r = [0u8; 16];
    r[..name.len().min(16)].copy_from_slice(&name.as_bytes()[..name.len().min(16)]);
    r
}

#[test]
fn every_template_constructs_loads_and_copies_as_the_game() {
    let root = Path::new(INSTALL);
    if !root.join("chitin.key").is_file() {
        eprintln!("no KOTOR II install: skipped");
        return;
    }
    let mut res = ResMan::new(root);
    res.add("HD0:CHITIN", Source::KeyFile, 0).expect("chitin.key");
    res.add("OVERRIDE:", Source::Directory, 0).expect("override");
    let talk = TalkTable::new(std::fs::read(root.join("dialog.tlk")).expect("dialog.tlk"), None);
    let rules = TableSet::load(1, |name| res.read(name, ResType::from_extension("2da").expect("2da")).ok().flatten());
    let install = Install::open(root).expect("install");
    let uti = ResType::from_extension("uti").expect("uti");
    let mut names: Vec<String> = install
        .override_paths()
        .expect("override")
        .iter()
        .filter_map(|p| p.file_name()?.to_string_lossy().to_ascii_lowercase().strip_suffix(".uti").map(String::from))
        .collect();
    for bif in &install.bifs {
        names.extend(bif.entries.iter().filter(|e| e.restype == uti).map(|e| e.resref.as_str().to_ascii_lowercase()));
    }
    names.sort();
    names.dedup();
    assert!(names.len() > 900, "{} templates", names.len());

    let mut ids = ObjectIds::default();
    let (mut loaded, mut copied, mut full_bags) = (0, 0, 0);
    for name in &names {
        // The constructor's item: base item 30, model variation 1, 50 charges, a stack of 1,
        // droppable and pickpocketable, the animation 10001.
        let id = ids.allocate(false);
        let mut item = Item::new(id);
        assert_eq!((item.base_item, item.model_variation, item.charges, item.stack_size), (30, 1, 50, 1));
        assert_eq!(item.flags, flags::DROPABLE | flags::PICKPOCKETABLE);
        assert_eq!((item.object.animation, item.possessor.0), (0x2711, 0x7f00_0000));
        let (ok, _) = load_item_template(&mut item, &resref(name), &mut ids, &res, &talk, &rules);
        assert!(ok, "{name}.uti didn't load");
        loaded += 1;
        // The image the lifts run on gives the item back unchanged.
        let mut back = item.clone();
        back.set_image(&item.image());
        assert_eq!(back, item, "{name}: the image round trip");

        // CopyItem on a new item (the stores' infinite stock, SplitItem).
        let mut copy = Item::new(ids.allocate(false));
        let made = copy.clone();
        let answered = copy.copy_from(&item);
        if !item.contents.is_empty() {
            assert!(!answered, "{name}: a bag holding items is refused");
            assert_eq!(copy, made, "{name}: nothing copied");
            full_bags += 1;
            continue;
        }
        assert!(answered, "{name}");
        copied += 1;
        assert_eq!(copy.object.id, made.object.id, "{name}: the copy keeps its id");
        assert_eq!(
            (&copy.desc_identified, &copy.description, &copy.localized_name, &copy.object.tag),
            (&item.desc_identified, &item.description, &item.localized_name, &item.object.tag),
            "{name}: names and tag"
        );
        assert_eq!(copy.properties, item.properties, "{name}: both property lists");
        assert_eq!(
            (copy.base_item, copy.add_cost, copy.charges, copy.max_charges, copy.stack_size),
            (item.base_item, item.add_cost, item.charges, item.max_charges, item.stack_size),
            "{name}"
        );
        assert_eq!(
            (copy.model_variation, copy.body_variation, copy.texture_variation, copy.upgrades, copy.upgrade_level, copy.upgrade_slots),
            (item.model_variation, item.body_variation, item.texture_variation, item.upgrades, item.upgrade_level, item.upgrade_slots),
            "{name}"
        );
        let copied_bits = flags::IDENTIFIED | flags::INFINITE | flags::NON_EQUIPPABLE;
        assert_eq!(copy.flags & copied_bits, item.flags & copied_bits, "{name}: identified, infinite, not equippable");
        assert_eq!(copy.flags & !copied_bits, made.flags & !copied_bits, "{name}: stolen, new and the rest stay the constructor's");
        assert_eq!(copy.object.plot, made.object.plot, "{name}: the plot flag isn't copied");
        assert_eq!(copy.possessor, item.possessor, "{name}: the possessor is copied");
        assert_eq!(copy.equipped_fields, made.equipped_fields, "{name}: the handlers' fields aren't copied");
    }
    eprintln!("{loaded} templates loaded, {copied} copied, {full_bags} bags holding items refused");
    assert_eq!(loaded, names.len());
}

#[test]
fn a_copy_of_a_copy_is_the_same_item() {
    let mut a = Item::new(ObjectId(0x10));
    a.base_item = 7;
    a.object.tag = b"g_i_medeqpmnt01".to_vec();
    a.stack_size = 4;
    a.flags |= flags::STOLEN | flags::IDENTIFIED;
    let mut b = Item::new(ObjectId(0x11));
    assert!(b.copy_from(&a));
    let mut c = Item::new(ObjectId(0x12));
    assert!(c.copy_from(&b));
    assert_eq!((c.base_item, c.object.tag.clone(), c.stack_size), (7, a.object.tag.clone(), 4));
    assert_eq!(c.flags & flags::STOLEN, 0, "the stolen bit stays behind");
    assert_ne!(c.flags & flags::IDENTIFIED, 0);
}
