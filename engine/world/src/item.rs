//! CSWSItem: an item, in an inventory, a store or
//! on the ground. CSWSItem::LoadDataFromGff reads one from a UTI or an item struct
//! CSWSItem::LoadItem is a list's entry (a template plus the entry's Dropable and
//! Pickpocketable, or LoadDataFromGff on the entry).

use crate::gff::{Reader, Reads};
use crate::loc::{Loc, Talk};
use crate::object::{INVALID, Object, ObjectId};
use crate::properties::{ItemProperty, load_properties};
use crate::rules::Rules;
use tsl_items::object::{self, Detached, Image};

/// The item flag bits.
pub mod flags {
    pub const IDENTIFIED: u32 = 1 << 0;
    pub const INFINITE: u32 = 1 << 2;
    pub const DROPABLE: u32 = 1 << 3;
    pub const PICKPOCKETABLE: u32 = 1 << 4;
    pub const STOLEN: u32 = 1 << 5;
    pub const NON_EQUIPPABLE: u32 = 1 << 6;
    pub const NEW: u32 = 1 << 7;
    pub const DELETING: u32 = 1 << 8;
    /// The bits LoadDataFromGff sets.
    pub const LOADED: u32 = DROPABLE | PICKPOCKETABLE | STOLEN | NON_EQUIPPABLE | NEW | DELETING;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub object: Object,
    /// baseitems.2da row.
    pub base_item: u32,
    pub charges: u32,
    pub max_charges: u32,
    pub add_cost: u32,
    pub model_variation: u8,
    pub body_variation: u8,
    pub texture_variation: u8,
    pub desc_identified: Loc,
    pub description: Loc,
    pub localized_name: Loc,
    /// `flags` bits.
    pub flags: u32,
    pub stack_size: u32,
    pub upgrades: u32,
    pub upgrade_level: u32,
    pub upgrade_slots: [u32; 6],
    /// : who holds it (a creature, a placeable, a store or a container item); OBJECT_INVALID
    /// for an item that is made but not placed (CSWSItem::SetPossessor changes it).
    pub possessor: ObjectId,
    /// Not the game's: its properties (and what they work out: armour class, weight,
    /// identified when there are none) aren't modelled yet.
    pub properties_pending: bool,
    /// Not the game's: a container's items (ReadContainerItemsFromGff, run by LoadDataFromGff)
    /// aren't read by `load_data`; the GIT loader reads them into `contents`.
    pub container_pending: bool,
    /// A container's items, in list order.
    pub contents: Vec<Item>,
    /// Not the game's: the PropertiesList entries as read (PropertyName, Subtype, CostTable,
    /// CostValue, Param1, Param1Value, ChanceAppear, UsesPerDay, UpgradeType). The properties
    /// themselves (CSWItemProperty, active or not) aren't modelled; stacking compares these.
    pub property_entries: Vec<[u32; 9]>,
    /// Not the game's: a base item the base item table doesn't have (the game reads through a
    /// null entry for its variations).
    pub base_item_missing: bool,
    pub properties: [Vec<ItemProperty>; 2],
    /// What equipping it set on it (CSWSItemPropertyHandler's field handlers; 0 as the
    /// constructor leaves them).
    pub equipped_fields: EquippedFields,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EquippedFields {
    pub door_cutting: u32,
    pub door_sabering: u32,
    pub rapid_shot: u32,
    pub sniper: u32,
    pub dex_bonus: i32,
}

/// What an item's loader reads of its base item (CSWBaseItemArray, from baseitems.2da).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaseItem {
    /// ModelType: 1 for items with body variations (armour).
    pub model_type: u8,
    /// BodyVar: A..Z as 1..26, else 1.
    pub body_variation: u8,
    /// Container.
    pub container: u32,
    /// ItemType: gold 23, components 50, chemicals 51, a pazaak card 42 are
    /// counted rather than kept in a creature's inventory.
    pub item_type: u8,
    /// Stacking: the most a stack holds.
    pub stacking: u16,
    /// BaseAC: ComputeArmorClass's for a model type 1 item.
    pub base_ac: u8,
    pub weight: u8,
}

impl Item {
    /// `new CSWSItem(id)`: tsl-items' lift of the constructor on
    /// the object CSWSObject's constructor makes - base item 30, model variation 1, 50 charges
    /// a stack of 1, droppable and pickpocketable, no possessor, the animation 10001 - with the
    /// fields the constructor leaves (the maximum charges) at 0.
    pub fn new(id: ObjectId) -> Item {
        let mut item = Item::blank(id);
        let mut image = item.image();
        object::construct(&mut Detached, &mut image, id.0);
        item.set_image(&image);
        // Empty upgrade slots are -1 (u32::MAX), matching LoadDataFromGff's default; 0 is a real upgrade row.
        item.upgrade_slots = [u32::MAX; 6];
        item
    }

    /// The fields before the constructor runs (CSWSObject's object, the rest 0).
    fn blank(id: ObjectId) -> Item {
        Item {
            object: Object::new(id),
            base_item: 0,
            charges: 0,
            max_charges: 0,
            add_cost: 0,
            model_variation: 0,
            body_variation: 0,
            texture_variation: 0,
            desc_identified: Loc::default(),
            description: Loc::default(),
            localized_name: Loc::default(),
            flags: 0,
            stack_size: 1,
            upgrades: 0,
            upgrade_level: 0,
            upgrade_slots: [u32::MAX; 6],
            possessor: INVALID,
            properties_pending: false,
            container_pending: false,
            contents: Vec::new(),
            property_entries: Vec::new(),
            base_item_missing: false,
            properties: Default::default(),
            equipped_fields: EquippedFields::default(),
        }
    }

    /// The CSWSItem fields tsl-items' object functions read and write, from this item. Not kept
    /// here, so 0 in the image: CSWItem's six bytes, the uses shown, the armour class
    /// and the weight. A container's repository is its contents' ids (None
    /// for none: an empty bag and an item without a repository look the same).
    pub fn image(&self) -> Image<Loc> {
        Image {
            id: self.object.id.0,
            item_bytes: [0; 6],
            base_item: self.base_item,
            tag: self.object.tag.clone(),
            animation: self.object.animation,
            uses_shown: 0,
            uses: [0; 8],
            armor_class: 0,
            active: self.properties[0].iter().map(ItemProperty::to_raw).collect(),
            passive: self.properties[1].iter().map(ItemProperty::to_raw).collect(),
            charges: self.charges,
            max_charges: self.max_charges,
            add_cost: self.add_cost,
            model_variation: self.model_variation,
            body_variation: self.body_variation,
            texture_variation: self.texture_variation,
            possessor: self.possessor.0,
            repository: (!self.contents.is_empty()).then(|| object::Repository {
                holder: self.object.id.0,
                new_count: 0,
                sorted: false,
                ids: self.contents.iter().map(|i| i.object.id.0).collect(),
            }),
            desc_identified: self.desc_identified.clone(),
            description: self.description.clone(),
            name: self.localized_name.clone(),
            flags: self.flags,
            stack: self.stack_size,
            weight: 0,
            upgrades: self.upgrades,
            door_cutting: self.equipped_fields.door_cutting,
            door_sabering: self.equipped_fields.door_sabering,
            rapid_shot: self.equipped_fields.rapid_shot,
            sniper: self.equipped_fields.sniper,
            dex_bonus: self.equipped_fields.dex_bonus as u32,
            upgrade_level: self.upgrade_level,
            upgrade_slots: self.upgrade_slots,
        }
    }

    /// The image's fields back into this item (what `image` leaves out stays as it is; the
    /// contents are not touched).
    pub fn set_image(&mut self, i: &Image<Loc>) {
        self.object.id = ObjectId(i.id);
        self.base_item = i.base_item;
        self.object.tag = i.tag.clone();
        self.object.animation = i.animation;
        self.properties = [i.active.iter().map(ItemProperty::from_raw).collect(), i.passive.iter().map(ItemProperty::from_raw).collect()];
        self.charges = i.charges;
        self.max_charges = i.max_charges;
        self.add_cost = i.add_cost;
        self.model_variation = i.model_variation;
        self.body_variation = i.body_variation;
        self.texture_variation = i.texture_variation;
        self.possessor = ObjectId(i.possessor);
        self.desc_identified = i.desc_identified.clone();
        self.description = i.description.clone();
        self.localized_name = i.name.clone();
        self.flags = i.flags;
        self.stack_size = i.stack;
        self.upgrades = i.upgrades;
        self.equipped_fields = EquippedFields {
            door_cutting: i.door_cutting,
            door_sabering: i.door_sabering,
            rapid_shot: i.rapid_shot,
            sniper: i.sniper,
            dex_bonus: i.dex_bonus as i32,
        };
        self.upgrade_level = i.upgrade_level;
        self.upgrade_slots = i.upgrade_slots;
    }

    pub fn cost(&self, multiplier: f32) -> u32 {
        if self.object.plot == 1 {
            return 0;
        }
        let product = f64::from(self.add_cost as i32) * f64::from(multiplier);
        let truncated = if product.is_nan() || product.abs() >= 9_223_372_036_854_775_808.0 { i64::MIN } else { product.trunc() as i64 };
        let low = truncated as u32;
        if low <= 1 { 1 } else { low }
    }

    /// CSWSItem::CopyItem(src) on `self`, an item the constructor made: tsl-items'
    /// lift (object::copy_item) on the two items' images - the three names, the tag, the
    /// possessor, both property lists, the cost and charges, the variations, the stack, the
    /// upgrades, the base item and the flag bits for identified, infinite and not equippable.
    /// Not copied: the plot flag, the stolen and new bits (the constructor's droppable and
    /// pickpocketable stay) and a container's items. False (the game answers 0, copying
    /// nothing) for a container that holds items. (The copy also files the tag in the module's
    /// table: the caller's.) tsl-world's own notes on the properties come along.
    pub fn copy_from(&mut self, src: &Item) -> bool {
        let mut image = self.image();
        if !object::copy_item(&mut Detached, &mut image, Some(&src.image())) {
            return false;
        }
        self.set_image(&image);
        self.property_entries = src.property_entries.clone();
        self.properties_pending = src.properties_pending;
        self.base_item_missing = src.base_item_missing;
        true
    }

    /// CSWSItem::CompareItem(other): whether two items can stack - the same upgrades
    /// property counts, plot flag, charges, base item, stolen flag, model, body and texture
    /// variations, tag and localized name, and property for property the same type, subtype, cost
    /// table and value, param and its value, uses per day and upgrade type (the passive list is
    /// compared twice, as the game does). The stack size isn't compared. None where the game's
    /// name comparison would fall back to the talk table.
    pub fn compare(&self, other: &Item) -> Option<bool> {
        if self.upgrades != other.upgrades
            || self.properties[0].len() != other.properties[0].len()
            || self.properties[1].len() != other.properties[1].len()
            || self.object.plot != other.object.plot
            || self.charges != other.charges
            || self.base_item != other.base_item
            || (self.flags ^ other.flags) & flags::STOLEN != 0
            || (self.model_variation, self.body_variation, self.texture_variation) != (other.model_variation, other.body_variation, other.texture_variation)
            || self.object.tag != other.object.tag
        {
            return Some(false);
        }
        if !loc_equal(&self.localized_name, &other.localized_name)? {
            return Some(false);
        }
        for list in [0, 1, 1] {
            for (a, b) in self.properties[list].iter().zip(&other.properties[list]) {
                let same = a.kind == b.kind
                    && a.subtype == b.subtype
                    && a.cost_table == b.cost_table
                    && a.cost_value == b.cost_value
                    && a.param1 == b.param1
                    && a.param1_value == b.param1_value
                    && a.uses_per_day == b.uses_per_day
                    && a.upgrade_type == b.upgrade_type;
                if !same {
                    return Some(false);
                }
            }
        }
        Some(true)
    }

    /// CSWSItem::MergeItem(other): when CompareItem says they stack, this takes the
    /// other's stack up to the base item's Stacking: true when all of it fitted, false when this
    /// was filled to the limit and the rest stays on `other` (or they don't compare, and
    /// nothing changes). None where the game reads through a null base item or CompareItem
    /// can't tell.
    pub fn merge(&mut self, other: &mut Item, rules: &dyn Rules) -> Option<bool> {
        if !self.compare(other)? {
            return Some(false);
        }
        let limit = rules.base_item(self.base_item)?.stacking as i32;
        let (mine, theirs) = (self.stack_size as i32, other.stack_size as i32);
        if mine.wrapping_add(theirs) > limit {
            self.stack_size = limit as u32;
            other.stack_size = mine.wrapping_add(theirs).wrapping_sub(limit) as u32;
            Some(false)
        } else {
            self.stack_size = theirs.wrapping_add(mine) as u32;
            Some(true)
        }
    }

    fn set_flag(&mut self, bit: u32, on: bool) {
        self.flags = (self.flags & !bit) | if on { bit } else { 0 };
    }

    fn flag(&self, bit: u32) -> u8 {
        (self.flags & bit != 0) as u8
    }

    pub fn load_data<R: Reader + ?Sized>(&mut self, r: &R, s: u32, talk: &dyn Talk, rules: &dyn Rules) {
        self.base_item = r.int(s, "BaseItem", self.base_item).1;
        self.object.tag = r.text(s, "Tag", &self.object.tag.clone()).1.to_ascii_lowercase();
        // Identified (bit 0) is set again after the properties when the item has none.
        let _ = r.byte(s, "Identified", 1);
        // Description's default is DescIdentified, DescIdentified's the new Description (the
        // getter both go through was compiled with a constant).
        let current = self.desc_identified.clone();
        self.description = Loc::read(r, s, "Description", &current, talk).1;
        let description = self.description.clone();
        self.desc_identified = Loc::read(r, s, "DescIdentified", &description, talk).1;
        let current = self.localized_name.clone();
        self.localized_name = Loc::read(r, s, "LocalizedName", &current, talk).1;
        self.stack_size = r.word(s, "StackSize", self.stack_size as u16).1 as u32;
        let v = r.byte(s, "Stolen", self.flag(flags::STOLEN)).1;
        self.set_flag(flags::STOLEN, v & 1 != 0);
        self.upgrades = r.dword(s, "Upgrades", self.upgrades).1;
        // UpgradeLevel's default is Upgrades' low byte (as the game has it).
        self.upgrade_level = r.byte(s, "UpgradeLevel", self.upgrades as u8).1 as u32;
        for i in 0..6 {
            self.upgrade_slots[i] = r.int(s, &format!("UpgradeSlot{i}"), u32::MAX).1;
        }
        let v = r.byte(s, "Dropable", 0).1;
        self.set_flag(flags::DROPABLE, v & 1 != 0);
        let v = r.byte(s, "Pickpocketable", 0).1;
        self.set_flag(flags::PICKPOCKETABLE, v & 1 != 0);
        let v = r.byte(s, "NonEquippable", self.flag(flags::NON_EQUIPPABLE)).1;
        self.set_flag(flags::NON_EQUIPPABLE, v & 1 != 0);
        let (found, mut variation) = r.byte(s, "ModelVariation", self.model_variation);
        if !found {
            variation = r.byte(s, "ModelPart1", variation).1;
            if variation == 0 {
                variation = 1;
            }
        }
        self.model_variation = variation;
        let base = rules.base_item(self.base_item);
        match base {
            Some(base) => {
                if base.model_type == 1 {
                    self.body_variation = base.body_variation;
                    self.texture_variation = r.byte(s, "TextureVar", 1).1;
                }
            }
            None => self.base_item_missing = true,
        }
        self.charges = r.byte(s, "Charges", 0x32).1 as u32;
        self.max_charges = r.byte(s, "MaxCharges", self.charges as u8).1 as u32;
        let v = r.byte(s, "NewItem", self.flag(flags::NEW)).1;
        self.set_flag(flags::NEW, v & 1 != 0);
        let v = r.byte(s, "DELETING", self.flag(flags::DELETING)).1;
        self.set_flag(flags::DELETING, v & 1 != 0);
        self.add_cost = r.dword(s, "AddCost", self.add_cost).1;
        if base.is_some_and(|b| b.container != 0) {
            self.container_pending = true;
        }
        self.object.plot = r.byte(s, "Plot", self.object.plot as u8).1 as u32;
        if let Some(list) = r.list(s, b"PropertiesList") {
            let entries: Vec<u32> = (0..r.list_count(&list)).filter_map(|i| r.list_element(&list, i)).collect();
            self.properties_pending = !entries.is_empty();
            self.property_entries = entries
                .into_iter()
                .map(|e| {
                    [
                        r.word(e, "PropertyName", 0).1 as u32,
                        r.word(e, "Subtype", 0).1 as u32,
                        r.byte(e, "CostTable", 0).1 as u32,
                        r.word(e, "CostValue", 0).1 as u32,
                        r.byte(e, "Param1", 0).1 as u32,
                        r.byte(e, "Param1Value", 0).1 as u32,
                        r.byte(e, "ChanceAppear", 0).1 as u32,
                        r.byte(e, "UsesPerDay", 0).1 as u32,
                        r.byte(e, "UpgradeType", 0).1 as u32,
                    ]
                })
                .collect();
            if !self.property_entries.is_empty() {
                self.properties = load_properties(r, s);
            }
        }
    }

    pub fn load_item_fields<R: Reader + ?Sized>(&mut self, r: &R, s: u32) -> bool {
        let template = r.resref(s, b"EquippedRes", [0; 16]).0 != 0 || r.resref(s, b"InventoryRes", [0; 16]).0 != 0;
        if template {
            for (label, bit) in [("Dropable", flags::DROPABLE), ("Pickpocketable", flags::PICKPOCKETABLE)] {
                let (found, v) = r.byte(s, label, 0);
                if found {
                    self.set_flag(bit, v & 1 != 0);
                }
            }
        }
        template
    }
}

/// - both fetched (the flag GetString sets when it cached the talk table's text): the same
/// strref
/// - one fetched: the other has no strings and the same strref
/// - neither: the same number of strings, each string of the first equal to what the second's
/// GetString(language = the first's key, gender 0) gives - which looks the second up by key
/// times 2 (the key is already language * 2 + gender: a game quirk) - and the same strref.
///
/// None where that lookup finds nothing, because the game then falls back to the talk table.
pub fn loc_equal(a: &Loc, b: &Loc) -> Option<bool> {
    let same_strref = a.strref == b.strref;
    match (a.fetched, b.fetched) {
        (true, true) => return Some(same_strref),
        (true, false) => return Some(b.strings.is_empty() && same_strref),
        (false, true) => return Some(a.strings.is_empty() && same_strref),
        (false, false) => {}
    }
    if a.strings.len() != b.strings.len() {
        return Some(false);
    }
    for (key, text) in &a.strings {
        let lookup = key.wrapping_mul(2);
        let (_, found) = b.strings.iter().find(|(k, _)| *k == lookup)?;
        if found != text {
            return Some(false);
        }
    }
    Some(same_strref)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{NoRules, Table};

    /// Base item 5 stacks to 99.
    struct Stacks;

    impl Rules for Stacks {
        fn string(&self, t: Table, r: i32, c: &str) -> Option<(Vec<u8>, bool)> {
            NoRules.string(t, r, c)
        }
        fn int(&self, t: Table, r: i32, c: &str) -> Option<(Option<i32>, bool)> {
            NoRules.int(t, r, c)
        }
        fn float(&self, t: Table, r: i32, c: &str) -> Option<(f32, bool)> {
            NoRules.float(t, r, c)
        }
        fn difficulty(&self) -> u8 {
            1
        }
        fn base_item(&self, id: u32) -> Option<BaseItem> {
            (id == 5).then_some(BaseItem { model_type: 0, body_variation: 1, container: 0, item_type: 0, stacking: 99, base_ac: 0, weight: 0 })
        }
        fn has(&self, _: Table) -> bool {
            false
        }
        fn race_count(&self) -> u8 {
            u8::MAX
        }
    }

    fn item(id: u32, stack: u32) -> Item {
        let mut i = Item::new(ObjectId(id));
        i.base_item = 5;
        i.stack_size = stack;
        i.object.tag = b"g_i_medeqpmnt01".to_vec();
        i.localized_name = Loc::new(12345);
        i
    }

    #[test]
    fn like_items_compare_equal_and_differences_show() {
        let a = item(1, 3);
        let mut b = item(2, 9);
        assert_eq!(a.compare(&b), Some(true), "the stack size isn't compared");
        b.charges = 4;
        assert_eq!(a.compare(&b), Some(false));
        let mut b = item(2, 9);
        b.flags |= flags::STOLEN;
        assert_eq!(a.compare(&b), Some(false), "the stolen flag");
        let mut b = item(2, 9);
        b.properties[1].push(ItemProperty { kind: 5, ..ItemProperty::default() });
        assert_eq!(a.compare(&b), Some(false), "a property the other lacks");
        let mut a2 = a.clone();
        a2.properties[1].push(ItemProperty { kind: 5, ..ItemProperty::default() });
        assert_eq!(a2.compare(&b), Some(true));
        b.properties[1][0].cost_value = 3;
        assert_eq!(a2.compare(&b), Some(false), "a property's cost value");
    }

    #[test]
    fn names_compare_as_the_game_does() {
        // Strings of their own: by the second's lookup of key * 2 (a quirk: key 0 finds key 0).
        let mut a = Loc::new(7);
        a.strings.push((0, b"Medpac".to_vec()));
        let mut b = a.clone();
        assert_eq!(loc_equal(&a, &b), Some(true));
        b.strings[0].1 = b"Medpak".to_vec();
        assert_eq!(loc_equal(&a, &b), Some(false));
        b.strings[0].1 = b"Medpac".to_vec();
        b.strref = 8;
        assert_eq!(loc_equal(&a, &b), Some(false), "the strref");
        // A string of language 1 (key 2) looks for key 4 in the other: not found, the game goes to
        // the talk table.
        let mut a = Loc::new(7);
        a.strings.push((2, b"Medpac".to_vec()));
        assert_eq!(loc_equal(&a, &a.clone()), None);
        // Fetched flags: both, the strref decides.
        let (mut a, mut b) = (Loc::new(7), Loc::new(7));
        a.fetched = true;
        b.fetched = true;
        a.strings.push((0, b"x".to_vec()));
        assert_eq!(loc_equal(&a, &b), Some(true));
        b.fetched = false;
        assert_eq!(loc_equal(&a, &b), Some(true), "one fetched: the other has no strings");
        b.strings.push((0, b"y".to_vec()));
        assert_eq!(loc_equal(&a, &b), Some(false));
    }

    #[test]
    fn merging_stacks() {
        let rules = Stacks;
        let (mut a, mut b) = (item(1, 90), item(2, 5));
        assert_eq!(a.merge(&mut b, &rules), Some(true));
        assert_eq!((a.stack_size, b.stack_size), (95, 5), "the other is deleted by the caller");
        let (mut a, mut b) = (item(1, 90), item(2, 20));
        assert_eq!(a.merge(&mut b, &rules), Some(false));
        assert_eq!((a.stack_size, b.stack_size), (99, 11), "filled to the limit, the rest stays");
        let (mut a, mut b) = (item(1, 90), item(2, 20));
        b.charges = 1;
        assert_eq!(a.merge(&mut b, &rules), Some(false));
        assert_eq!((a.stack_size, b.stack_size), (90, 20), "not comparable: nothing changes");
        let (mut a, mut b) = (item(1, 1), item(2, 1));
        a.base_item = 6;
        b.base_item = 6;
        assert_eq!(a.merge(&mut b, &rules), None, "a base item the table doesn't have");
    }
}
