//! git.rs runs LoadFromTemplate and ReadItemsFromGff through these for every creature tsl-world
//! loads (its `TemplateSteps` and `CreatureItems`); PostProcess's steps tsl-world models (the PC
//! flag, the racial type effect with around it, the death state, raiseable) run
//! through [`post_process`] in both loaders, the others (SetAILevel, the items' flag 8, the module's
//! tag table, the faction membership, UpdateAppearanceDependantInfo) are named calls
//! the world doesn't model (`PostCall`). The DLL's `areas = shadow` compares what tsl-world loads
//! with what the game's loaders leave ("areas DIFFERENT").

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The template LoadFromTemplate falls back on when the UTC is missing.
pub const FALLBACK: &[u8] = b"NW_BADGER";

// --- LoadFromTemplate -------------------------------------------------------------------------------

/// What LoadFromTemplate reads and calls once the UTC is open, in its order.
pub trait TemplateSteps {
    /// CSWSCreatureStats::ReadStatsFromGff: 0 when it read.
    fn read_stats(&mut self) -> u32;
    /// CSWSCreature::ReadScriptsFromGff(gff, top).
    fn read_scripts(&mut self);
    /// ReadItemsFromGff(gff, top, 0, 1, use_templates) ([`read_items_from_gff`]).
    fn read_items(&mut self, use_templates: bool);
    /// CSWSCreatureStats::ReadSpellsFromGff(gff, top).
    fn read_spells(&mut self);
    /// CResGFF::ReadFieldBYTE / WORD / INT / FLOAT(top, label, &found, 0): the value (the float's
    /// bits).
    fn byte(&mut self, label: &str) -> u8;
    fn word(&mut self, label: &str) -> u16;
    fn int(&mut self, label: &str) -> i32;
    fn float(&mut self, label: &str) -> u32;
    fn set_disguised(&mut self, value: u32);
    fn set_disguise_appearance(&mut self, value: u16);
    /// CSWSCreature::SetActivity(1, the StealthMode byte, 0).
    fn set_stealth(&mut self, on: u32);
    /// CSWSObject::LoadObjectState(gff, top).
    fn load_object_state(&mut self);
    /// : JoiningXP.
    fn set_joining_xp(&mut self, xp: i32);
    /// CSWSObject::SetPosition(&position, 1, 1, 0) and SetOrientation(&orientation) (floats' bits).
    fn set_position(&mut self, position: [u32; 3]);
    fn set_orientation(&mut self, orientation: [u32; 3]);
    /// CSWSCreature::PostProcess ([`post_process`]).
    fn post_process(&mut self);
}

/// LoadFromTemplate past the opening: 0 when ReadStatsFromGff fails (the GFF
/// deleted), else the scripts, ReadItemsFromGff(0, 1, use_templates), the known powers, the
/// disguise (PM_IsDisguised, then PM_Appearance only when set), StealthMode into SetActivity(1)
/// LoadObjectState, the six position and orientation floats then JoiningXP, SetPosition, the
/// orientation unless all three are 0.0 (`==`: -0.0 counts), PostProcess; 1.
pub fn load_from_template_body<W: TemplateSteps + ?Sized>(w: &mut W, use_templates: bool) -> u32 {
    if w.read_stats() != 0 {
        return 0;
    }
    w.read_scripts();
    w.read_items(use_templates);
    w.read_spells();
    let disguised = w.byte("PM_IsDisguised") as u32;
    w.set_disguised(disguised);
    if disguised != 0 {
        let a = w.word("PM_Appearance");
        w.set_disguise_appearance(a);
    }
    let stealth = w.byte("StealthMode") as u32;
    w.set_stealth(stealth);
    w.load_object_state();
    let position = ["XPosition", "YPosition", "ZPosition"].map(|l| w.float(l));
    let orientation = ["XOrientation", "YOrientation", "ZOrientation"].map(|l| w.float(l));
    let xp = w.int("JoiningXP");
    w.set_joining_xp(xp);
    w.set_position(position);
    if orientation.iter().any(|&o| f32::from_bits(o) != 0.0) {
        w.set_orientation(orientation);
    }
    w.post_process();
    1
}

pub fn load_from_template<W: TemplateSteps + ?Sized>(w: &mut W, resref: &[u8], use_templates: bool, mut open: impl FnMut(&mut W, &[u8]) -> bool) -> u32 {
    if !open(w, resref) && !open(w, FALLBACK) {
        return 0;
    }
    load_from_template_body(w, use_templates)
}

// --- ReadItemsFromGff -------------------------------------------------------------------------------

/// What ReadItemsFromGff reads and calls.
pub trait ItemsLoad {
    /// An item as the loader holds it (a new one made, or one already there by its id).
    type Item;
    /// : the creature size.
    fn size(&mut self) -> u32;
    /// C2DA::GetINTEntry on appearance.2da
    /// : None when the cell isn't there (the game stores a stack leftover).
    fn appearance_size(&mut self) -> Option<i32>;
    fn set_size(&mut self, size: u32);
    /// CServerExoApp::GetPartyTable and its : a refused item goes to the party's repository.
    fn party_holds(&mut self) -> bool;
    /// : an equipped item that didn't fit the body slot.
    fn set_unfit(&mut self, value: u32);
    /// CResGFF::GetList(struct, label): its element count when it is there.
    fn list(&mut self, label: &str) -> Option<u32>;
    /// The element's ObjectId (ReadFieldDWORD, OBJECT_INVALID by default) and its struct id
    /// (GetElementType: the equipped slot).
    fn object_id(&mut self, label: &str, index: u32) -> u32;
    fn element_type(&mut self, label: &str, index: u32) -> u32;
    /// : a game object has the id.
    fn object_exists(&mut self, id: u32) -> bool;
    /// new CSWSItem(id).
    fn new_item(&mut self, id: u32) -> Self::Item;
    /// CSWSItem::LoadItem(gff, element) (0 fails).
    fn load_item(&mut self, item: &mut Self::Item, label: &str, index: u32) -> bool;
    /// ReadFieldCResRef(element, EquippedRes / InventoryRes): the resref when found.
    fn template_name(&mut self, label: &str, index: u32, field: &str) -> Option<[u8; 16]>;
    /// CSWSItem::LoadFromTemplate(resref).
    fn load_item_template(&mut self, item: &mut Self::Item, name: &[u8; 16]) -> bool;
    /// ReadFieldBYTE(element, "Dropable", 0)'s bit 0 into the item's bit 3.
    fn read_dropable(&mut self, item: &mut Self::Item, label: &str, index: u32);
    /// The item's deleting destructor.
    fn delete_item(&mut self, item: Self::Item);
    /// CServerExoApp::GetItemByGameObjectID(id) and its (the game reads it without a null
    /// test: None is its crash).
    fn existing_item(&mut self, id: u32) -> Option<(Self::Item, u32)>;
    /// on the item (SetPossessor).
    fn set_possessor(&mut self, item: &mut Self::Item, flag: u32);
    /// (CanEquipItem): the slot it may change.
    fn can_equip(&mut self, item: &mut Self::Item, slot: &mut u32) -> bool;
    /// (EquipItem).
    fn equip(&mut self, slot: u32, item: Self::Item);
    /// 's CItemRepository::AddItem(&item, a, b, c) (the
    /// repository the party's for a member asked with 1, else the creature's own): its answer
    /// and the item when it is still the loader's (None when it was stacked away and deleted).
    fn add_item(&mut self, item: Self::Item, repository: u32, a: u32, b: u32, c: u32) -> (u32, Option<Self::Item>);
    /// The id of the creature loading (+4).
    fn creature_id(&mut self) -> u32;
}

/// The body slot (CSWInventory's bit 1): a refused item meant for it sets.
pub const SLOT_BODY: u32 = 2;

/// A new item from an element: LoadItem, or (with templates) the resref field's template and
/// then the element's Dropable; None when it was deleted.
fn new_item_from<W: ItemsLoad + ?Sized>(w: &mut W, id: u32, label: &str, index: u32, field: &str, use_templates: bool) -> Option<W::Item> {
    let mut item = w.new_item(id);
    let kept = if !use_templates {
        w.load_item(&mut item, label, index)
    } else {
        match w.template_name(label, index, field) {
            Some(name) if w.load_item_template(&mut item, &name) => {
                w.read_dropable(&mut item, label, index);
                true
            }
            _ => false,
        }
    };
    if kept {
        Some(item)
    } else {
        w.delete_item(item);
        None
    }
}

/// - a creature size of 0 takes appearance.2da's SIZECATEGORY
/// - the party table's picks the repository a refused new item goes to; = 0
/// - Equip_ItemList, each element (its ObjectId only with `read_ids`; OBJECT_INVALID kept
/// otherwise): no object with the id: a new item ([`new_item_from`] with EquippedRes), its
/// possessor set (`flag`), CanEquipItem with the element's struct id as the slot: refused, the
/// body slot sets and it goes to the repository (AddItem(1, 0, 0)); else EquipItem. An
/// item already there whose is the creature: the same without, into the
/// creature's own repository with AddItem(1, 0, 1)
/// - ItemList, each element: a new item (InventoryRes) into the creature's repository with
/// AddItem(0, 0, 1) and, when it answers and the item is still there, its possessor set; an
/// item already there whose is the creature: AddItem(0, 0, 1).
///
/// Err(Left) where the game reads a stack leftover (the size cell missing) or through null (an
/// object of the id that is no item).
pub fn read_items_from_gff<W: ItemsLoad + ?Sized>(w: &mut W, read_ids: bool, flag: u32, use_templates: bool) -> tsl_rules::Answer<()> {
    if w.size() == 0 {
        let size = w.appearance_size().ok_or(tsl_rules::Left)?;
        w.set_size(size as u32);
    }
    let party = w.party_holds();
    w.set_unfit(0);
    let me = w.creature_id();
    let mut id = INVALID;
    for (label, field, equip) in [("Equip_ItemList", "EquippedRes", true), ("ItemList", "InventoryRes", false)] {
        let Some(count) = w.list(label) else { continue };
        for i in 0..count {
            if read_ids {
                id = w.object_id(label, i);
            }
            if !w.object_exists(id) {
                let Some(mut item) = new_item_from(w, id, label, i, field, use_templates) else { continue };
                if equip {
                    let mut slot = w.element_type(label, i);
                    w.set_possessor(&mut item, flag);
                    if w.can_equip(&mut item, &mut slot) {
                        w.equip(slot, item);
                    } else {
                        if slot == SLOT_BODY {
                            w.set_unfit(1);
                        }
                        w.add_item(item, party as u32, 1, 0, 0);
                    }
                } else {
                    let (added, kept) = w.add_item(item, 1, 0, 0, 1);
                    if added != 0
                        && let Some(mut item) = kept
                    {
                        w.set_possessor(&mut item, flag);
                    }
                }
            } else {
                let (mut item, possessor) = w.existing_item(id).ok_or(tsl_rules::Left)?;
                if possessor != me {
                    continue;
                }
                if equip {
                    let mut slot = w.element_type(label, i);
                    w.set_possessor(&mut item, flag);
                    if w.can_equip(&mut item, &mut slot) {
                        w.equip(slot, item);
                    } else {
                        w.add_item(item, 1, 1, 0, 1);
                    }
                } else {
                    w.add_item(item, 1, 0, 0, 1);
                }
            }
        }
    }
    Ok(())
}

// --- PostProcess -----------------------------------------------------------------------------------

/// What PostProcess calls that tsl-world may not model, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PostCall {
    /// CServerAIMaster::SetAILevel(creature, 4) (a PC).
    AiLevel4,
    /// The item's bit 3 set: each equipped item of the 20 slots, then each item of the
    /// repository (a PC).
    ItemFlag8 { item: u32 },
    ModuleTag,
    /// CSWSFaction::AddMember(id, 0) on the PC faction, when there
    /// is one.
    JoinPcFaction,
    /// CFactionManager::GetFaction(id) answered: AddMember(id, 0) on it.
    JoinFaction(u32),
    /// The faction didn't exist: "Cannot set creature %s to faction %d because faction does not
    /// exist! Setting to Hostile1." formatted and dropped, GetFaction(1), AddMember.
    JoinHostile1(u32),
    /// : the pathfinding sizes (tsl-world creature_ops::appearance).
    PathfindingSizes,
    /// CSWSObject::ApplyEffect(the racial type effect: CGameEffect(1), type 0x44, duration 4, the
    /// creature its creator, integer 0 the race), 0, 0) between = 1 and 0.
    RaceEffect,
    /// The virtual SetAnimation(0x2718) (a creature at 0 hit points or fewer).
    DeadAnimation,
    /// CSWSCreature::UpdateAppearanceDependantInfo(0) (tsl-world creature_ops::appearance).
    UpdateAppearance,
}

/// What PostProcess reads and writes.
pub trait PostSteps {
    fn stats_is_pc(&mut self) -> u32;
    fn stats_faction(&mut self) -> u32;
    fn set_stats_faction(&mut self, id: u32);
    /// The stats' (the faction it joined).
    fn set_stats_faction_joined(&mut self, id: u32);
    /// The items equipped (slot by slot) and in the repository (ItemListGetItem).
    fn equipped_items(&mut self) -> Vec<u32>;
    fn repository_items(&mut self) -> Vec<u32>;
    /// (the PC flag) written and read back.
    fn set_pc(&mut self, value: u32);
    fn pc(&mut self) -> u32;
    /// CServerExoApp::GetFactionManager is there and its (the PC faction) set.
    fn pc_faction(&mut self) -> bool;
    /// CFactionManager::GetFaction(id) answered.
    fn faction_exists(&mut self, id: u32) -> bool;
    /// The virtual GetCurrentHitPoints(0), a short.
    fn current_hit_points(&mut self) -> i16;
    fn set_commandable(&mut self, value: u32);
    fn set_word_1114(&mut self, value: u16);
    fn set_raiseable(&mut self, value: u32);
    fn call(&mut self, call: PostCall);
}

pub fn post_process<W: PostSteps + ?Sized>(w: &mut W) {
    if w.stats_is_pc() == 1 {
        w.call(PostCall::AiLevel4);
        for item in w.equipped_items() {
            w.call(PostCall::ItemFlag8 { item });
        }
        for item in w.repository_items() {
            w.call(PostCall::ItemFlag8 { item });
        }
    }
    w.call(PostCall::ModuleTag);
    let pc = w.stats_is_pc();
    w.set_pc(pc);
    if w.pc() == 1 {
        if w.pc_faction() {
            w.call(PostCall::JoinPcFaction);
        }
        w.set_stats_faction_joined(0);
    } else {
        let id = w.stats_faction();
        w.set_stats_faction(u32::MAX);
        if w.faction_exists(id) {
            w.call(PostCall::JoinFaction(id));
            w.set_stats_faction_joined(id);
        } else {
            w.call(PostCall::JoinHostile1(id));
            w.set_stats_faction_joined(1);
        }
    }
    w.call(PostCall::PathfindingSizes);
    w.call(PostCall::RaceEffect);
    if w.current_hit_points() < 1 {
        w.call(PostCall::DeadAnimation);
        w.set_commandable(0);
        if w.pc() == 0 || w.current_hit_points() <= -10 {
            w.set_word_1114(0);
        }
    }
    if w.pc() == 1 {
        w.set_raiseable(1);
    }
    w.call(PostCall::UpdateAppearance);
}

#[cfg(test)]
#[path = "creature_template_tests.rs"]
mod tests;
