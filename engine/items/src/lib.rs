//! The functions are written against [`World`], which says what they read and write in the
//! game's terms: objects by id and kind, an item's fields (base item, stack, flags, possessor)
//! the repositories (a creature's, the party's, a placeable's, a bag's: their ids in list
//! order, their sorted flag, their count of new items), what leaves the function (the events
//! the module and placeables get, the feedback messages, the client's message when a stack
//! merged) and the few game functions this calls that aren't standalone (CompareItem and MergeItem
//! the counters that take gold, chemicals and components, loading a UTI). Two implementations
//! exist or are coming: tsl-sim's (`items.rs`) over tsl-world's objects, and legacy-hook's
//! over the running game's memory (in verification: the writes recorded, compared with the
//! game's).
//!
//! An item that is "held by a pointer" in the game (`CSWSItem **`: AddItem may replace it with
//! the stack it merged into, or null it when the item was counted instead of kept) is an
//! `Option<u32>` here: the id, or None.
//!
//! `Answer<T>` is `Err(Left)` where the implementation can't be sure of an answer (a base item
//! the game would read through null, a counter it doesn't model, a path that isn't standalone yet):
//! the game answers those, so a caller that gets `Left` after the function already changed
//! something (the implementation records its writes instead of making them in verification
//! tsl-sim checks before calling) must not use the state.

#![forbid(unsafe_code)]

pub mod acquire;
pub mod bodybag;
pub mod can_equip;
pub mod container;
pub mod create;
pub mod equip;
pub mod examine;
pub mod object;
pub mod party;
pub mod prop_text;
pub mod properties;
pub mod spawn_bag;
pub mod store;
pub mod upgrade;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod examine_tests;

pub use tsl_rules::{Answer, Left, Need};

thread_local! {
    static UNMODELLED: std::cell::Cell<Option<&'static std::panic::Location<'static>>> = const { std::cell::Cell::new(None) };
}

/// What a [`World`] method's default answers (`Left`) when the implementation doesn't model it
/// remembering which default it was (the trait method's own line): the runtime log names it
/// instead of an unexplained "left".
#[track_caller]
pub fn unmodelled<T>() -> Answer<T> {
    let at = std::panic::Location::caller();
    UNMODELLED.with(|l| l.set(Some(at)));
    Err(Left)
}

/// The last default that answered `Left` on this thread since [`forget_unmodelled`].
pub fn last_unmodelled() -> Option<&'static std::panic::Location<'static>> {
    UNMODELLED.with(|l| l.get())
}

pub fn forget_unmodelled() {
    UNMODELLED.with(|l| l.set(None));
}

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// CScriptEvent types the possessor change queues.
pub mod event {
    /// The module's OnAcquireItem: objects (item, new possessor), from the item to the module.
    pub const ACQUIRE: u16 = 0x13;
    /// The module's OnUnAcquireItem: objects (item), from the item to the module.
    pub const LOSE: u16 = 0x14;
    /// A placeable's OnInventoryDisturbed: integer 1 for an item leaving, 0 for one arriving,
    /// objects (item); from the creature or placeable on the other side.
    pub const DISTURBED: u16 = 0x1b;
    /// A store's open event (OpenStore): from the player to the store; its handler runs the
    /// store's OnOpenStore script.
    pub const OPEN_STORE: u16 = 0x16;
    /// EquipItem's: objects (the item), from the creature to the module.
    pub const EQUIPPED: u16 = 0x26;
    /// A user-defined event (integer 0: its number): EquipItem's tutorial hint, from the area
    /// to itself.
    pub const USER_DEFINED: u16 = 0xb;
    /// The tutorial hint's user-defined event number.
    pub const TUTORIAL_HINT: i32 = 0xfa1;
}

/// The feedback messages (CSWSCreature::SendFeedbackMessage's first argument; the data is the
/// item's id and the integer 1).
pub mod message {
    pub const ITEM_ACQUIRED: u32 = 0x32;
    pub const ITEM_LOST: u32 = 0x33;
}

/// CSWSItem bits.
pub mod flags {
    /// Identified.
    pub const IDENTIFIED: u32 = 1 << 0;
    /// A store's endless stock.
    pub const INFINITE: u32 = 1 << 2;
    pub const DROPABLE: u32 = 1 << 3;
    pub const PICKPOCKETABLE: u32 = 1 << 4;
    /// A new item (in a repository the inventory screen marks it).
    pub const NEW: u32 = 1 << 7;
}

/// baseitems.2da's ItemType values a creature counts rather than keeps.
pub mod item_type {
    pub const CREDITS: u8 = 0x17;
    pub const PAZAAK_CARD: u8 = 0x2a;
    /// A stealth unit: taking it off ends stealth mode (UnequipItem).
    pub const STEALTH_UNIT: u8 = 0x2c;
    pub const CHEMICALS: u8 = 0x32;
    pub const COMPONENTS: u8 = 0x33;
}

/// CSWInventory's slot bits (a bit's index is the slot's place among the inventory's 20 ids).
pub mod slot {
    pub const BODY: u32 = 0x2;
    pub const RIGHT_HAND: u32 = 0x10;
    pub const LEFT_HAND: u32 = 0x20;
    /// The second weapon set's hands (no properties applied, no weight, no event).
    pub const RIGHT_HAND_2: u32 = 0x40000;
    pub const LEFT_HAND_2: u32 = 0x80000;
    /// How many ids an inventory has (+4 on: GetSlot places 17 of them).
    pub const COUNT: usize = 20;

    /// `CSWInventory::GetSlot(mask)`'s place for a slot bit, as an index among the 20 ids: bits 0-10
    /// at 0-10, bits 14-19 at 11-16; None (GetSlot's null) for any other mask.
    pub fn index(mask: u32) -> Option<usize> {
        if mask.count_ones() != 1 {
            return None;
        }
        match mask.trailing_zeros() {
            b @ 0..=10 => Some(b as usize),
            b @ 14..=19 => Some(b as usize - 3),
            _ => None,
        }
    }

    /// `CSWInventory::GetSlotFromItem`'s bit for an index: 0-10 are bits 0-10, the rest bits 14
    /// and up.
    pub fn mask(index: usize) -> u32 {
        if index < 11 { 1 << index } else { 1 << (index + 3) }
    }
}

/// What `GetGameObject` finds under an id, by the object's type byte: 5 a creature, 6 an item,
/// 9 a placeable, 0xe a store, anything else (doors, triggers, areas...) `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Creature,
    Item,
    Placeable,
    Store,
    Other,
}

/// What an item's base item row holds that these functions read (CSWBaseItemArray's entry).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaseFacts {
    /// ItemType.
    pub item_type: u8,
    /// Stacking: the most a stack holds.
    pub stacking: u16,
    /// Container.
    pub container: u32,
    /// EquipableSlots: the slot bits the item may go in.
    pub equipable_slots: u32,
    /// WeaponType: nonzero for a weapon (an off-hand weapon moves to the main hand
    /// when the main hand's is taken off).
    pub weapon_type: u8,
    /// RangedWeapon: nonzero for a ranged weapon.
    pub ranged: u8,
    pub base_ac: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoreMarks {
    pub mark_down: i32,
    pub mark_up: i32,
    pub bonus_mark_down: i32,
    pub bonus_mark_up: i32,
}

/// What the standalone functions read and write. Each method is one game function or field read
/// named as the game's; `id` and `item` are object ids.
pub trait World {
    /// A CItemRepository: its address in the game, a holder's list in tsl-sim.
    type Repo: Copy + PartialEq + std::fmt::Debug;

    // --- the object array ---------------------------------------------------------------------

    /// and the object's type byte: None for no such object.
    fn kind(&self, id: u32) -> Option<Kind>;
    /// The module's object id (`CServerExoApp::GetModule` ): the events' target.
    fn module_id(&self) -> u32;
    /// The player with id 0's game object ('s ): the creature a
    /// sorted repository tells about the item. None: no such player.
    fn host_player_object(&self) -> Option<u32>;

    // --- creatures ----------------------------------------------------------------------------

    /// CSWSCreature.
    fn is_party_member(&self, creature: u32) -> bool;
    fn is_player_character(&self, creature: u32) -> bool;
    /// on the client's in-game GUI isn't -1: its in-game menu's (+8), the
    /// party member (NPC slot) the equip screen shows; -1 for the player character, without a
    /// menu, and after the screen closes. Every creature then acquires into the party's
    /// repository, party member or not.
    fn gui_party_inventory(&self) -> bool {
        false
    }
    /// `CSWSCreature::AddGold(amount, 1)`: the creature's gold (a party member's is the party
    /// table's) plus `amount`, at most 999,999,999, with the "gold received" feedback.
    fn add_gold(&mut self, creature: u32, amount: i32) -> Answer<()>;
    fn add_chemicals(&mut self, creature: u32, amount: i32) -> Answer<()>;
    fn add_components(&mut self, creature: u32, amount: i32) -> Answer<()>;
    /// `CSWSCreature::AddPazaakCard(item)`.
    fn add_pazaak_card(&mut self, creature: u32, item: u32) -> Answer<()>;

    /// `CSWInventory::GetItemInInventory(item)` on the creature's equipment: whether
    /// it wears the item. Left where the game would read an inventory it doesn't have.
    fn item_equipped(&self, creature: u32, item: u32) -> Answer<bool>;

    // --- placeables ---------------------------------------------------------------------------

    /// CSWSPlaceable (HasInventory).
    fn placeable_has_inventory(&self, placeable: u32) -> bool;

    /// CSWSPlaceable (DieWhenEmpty): its OnInventoryDisturbed event isn't sent when set.
    fn die_when_empty(&self, placeable: u32) -> bool;

    /// CSWSPlaceable : a creature has the placeable's inventory open (container.rs).
    fn placeable_inventory_open(&self, _placeable: u32) -> bool {
        false
    }
    /// written.
    fn set_placeable_inventory_open(&mut self, _placeable: u32, _open: bool) {}
    /// (Useable) written (a looted container that dies when empty stops being usable).
    fn set_placeable_useable(&mut self, _placeable: u32, _useable: bool) {}
    /// `CServerExoApp::GetClientObjectByObjectId(opener)` is not null: the opener is a player's.
    fn opener_is_player(&self, _opener: u32) -> bool {
        false
    }
    /// `CClientExoApp::GetInGameGui` : the in-game GUI is busy (a container window or
    /// another panel is up), so OpenInventory refuses.
    fn gui_busy(&self) -> bool {
        false
    }
    /// `CSWSMessage::SendServerToPlayerGuiContainerObject_Open(player, placeable, has_items)`:
    /// the client's container window (CSWGuiContainer, container_p).
    fn client_open_container(&mut self, _placeable: u32, _opener: u32, _has_items: bool) {}
    /// The placeable's SetAnimation: OpenInventory's and CloseInventory's 0x275b
    /// (opened) and 0x275c (closed).
    fn set_placeable_animation(&mut self, _placeable: u32, _animation: u32) {}
    /// `AddEventDeltaTime(0, 0, caller, target, 11, NULL)`: a DestroyObject event, due now
    /// (CloseInventory's for a container that dies when empty).
    fn post_destroy(&mut self, _caller: u32, _target: u32) {}
    /// The placeable's tag is "lockertsfinv" (CExoString::CompareNoCase): the transfer locker,
    /// whose datapads count as read.
    fn is_transfer_locker(&self, _placeable: u32) -> bool {
        false
    }
    /// An item's flag `bit` in its bit set (sets it): a
    /// datapad's 0x5e is "read".
    fn item_bit(&self, _item: u32, _bit: u32) -> bool {
        false
    }
    fn set_item_bit(&mut self, _item: u32, _bit: u32) {}
    /// The client's message box with a datapad's name (CloseInventory: the in-game GUI's
    /// message box, the item's identified name, fnt_d16x16, SetPausedByCombat(1, 0xc, 0)).
    fn datapad_message(&mut self, _item: u32) {}
    /// `CSWSMessage::SendServerToPlayerGuiContainerObject_Open(player, bag, has_items)` for a
    /// container item (CSWSItem::OpenInventory): the opener's client shows the bag's window.
    fn client_open_bag(&mut self, _opener: u32, _bag: u32, _has_items: bool) {}
    /// `GetClientObjectByObjectId(opener)`'s `CSWSPlayer::GetGameObject` id: the creature the
    /// opener's player plays (CSWSItem::CloseInventory gives a bag's items to it). None where
    /// the game would read through null.
    fn player_game_object(&self, _opener: u32) -> Option<u32> {
        None
    }
    /// Each player with a game object: the first id of its open-container list (the player's
    /// ) and its game object's id.
    fn open_containers(&self) -> Vec<(u32, u32)> {
        Vec::new()
    }

    // --- items --------------------------------------------------------------------------------

    /// `CServerExoApp::GetItemByGameObjectID(id)` is not null (an item in a repository, held
    /// by a creature or still on its way: the one being made is found too).
    fn item_exists(&self, item: u32) -> bool;
    /// `new CSWSItem(OBJECT_INVALID)`: the next object id, an item with no
    /// possessor, one stack, droppable and pickpocketable, in the AI master's lists.
    fn construct_item(&mut self) -> Answer<u32>;
    /// `CSWSItem::LoadFromTemplate(resref)` on an item just made: whether the UTI
    /// loaded (the item's tag is then in the module's table).
    fn load_template(&mut self, item: u32, resref: &[u8]) -> Answer<bool>;
    /// The item's deleting destructor: out of the module's tag table, the object
    /// array and the AI master's lists, and out of its area if it is in one.
    fn delete_item(&mut self, item: u32);
    /// `CSWItem::GetBaseItem` read as an id; Left where the game would read through a
    /// null base item.
    fn item_base(&self, item: u32) -> Answer<u32>;
    /// `CSWBaseItemArray::GetBaseItem(base)`: None for a base item the table doesn't
    /// have.
    fn base_facts(&self, base: u32) -> Answer<Option<BaseFacts>>;
    fn item_stack(&self, item: u32) -> i32;
    /// CSWSItem (a byte): the upgrade level the store screen's counts compare.
    fn item_upgrade_level(&self, _item: u32) -> u8 {
        0
    }
    fn set_item_stack(&mut self, item: u32, stack: u32);
    fn item_flags(&self, item: u32) -> u32;
    fn set_item_flags(&mut self, item: u32, flags: u32);
    /// the model variation (what AddItem compares, and AddPazaakCard's card number).
    fn item_model_variation(&self, item: u32) -> u8;
    fn item_possessor(&self, item: u32) -> u32;
    fn set_item_possessor(&mut self, item: u32, possessor: u32);
    /// `CExoLocString::GetString(player language, 0)` of the localized name: the text
    /// (the talk table's when the item has none of its own, which sets the string's fetched
    /// flag). Left where that can't be answered (no talk table).
    fn item_name(&mut self, item: u32) -> Answer<Vec<u8>>;
    /// `existing.MergeItem(new)`: CompareItem, then the stacks add up to the base
    /// item's Stacking. True (1) when all of `new` went into `existing`; false (0) when they
    /// don't compare, or when `existing` was filled to the limit and the rest stayed on `new`.
    fn merge_item(&mut self, existing: u32, new: u32) -> Answer<bool>;
    /// `CSWSItem::RemoveFromArea`.
    fn remove_from_area(&mut self, item: u32);

    // --- repositories -------------------------------------------------------------------------

    /// A creature's own repository: unsorted. Left where there is none.
    fn creature_repo(&self, creature: u32) -> Answer<Self::Repo>;
    /// The party's: sorted by base item and name; its
    /// holder is the player's creature. Left where the game would make it first.
    fn party_repo(&self) -> Answer<Self::Repo>;
    /// A placeable's: unsorted.
    fn placeable_repo(&self, placeable: u32) -> Answer<Self::Repo>;
    /// A container item's, None for an item without one.
    fn bag_repo(&self, bag: u32) -> Answer<Option<Self::Repo>>;
    /// The repository's holder id (+0): a creature's, the player's for the party's, a
    /// placeable's, a store's, a bag's.
    fn repo_holder(&self, repo: Self::Repo) -> Answer<u32>;
    /// Flags bit 0.
    fn repo_sorted(&self, repo: Self::Repo) -> Answer<bool>;
    fn repo_ids(&self, repo: Self::Repo) -> Answer<Vec<u32>>;
    /// `CExoArrayList::Insert(id, index)` (None: `Add` at the end); the item leaves the
    /// "made but not placed" set.
    fn repo_insert(&mut self, repo: Self::Repo, at: Option<usize>, item: u32);
    /// The repository's count of new items (+4) up by one.
    fn repo_new_count_up(&mut self, repo: Self::Repo);
    /// The repository's count of new items (+4) down by one.
    fn repo_new_count_down(&mut self, repo: Self::Repo);
    /// `CExoArrayList::DelIndex(index)`: the id at the index leaves the list, the rest move
    /// down one.
    fn repo_remove_at(&mut self, repo: Self::Repo, index: usize);

    // --- what leaves ----------------------------------------------------------------------------

    /// `AddEventDeltaTime(0, 0, caller, target, 10, CScriptEvent)`: a CScriptEvent of this
    /// type with an optional integer 0 and these objects, due now.
    fn post_event(&mut self, caller: u32, target: u32, kind: u16, integer: Option<i32>, objects: &[u32]);
    /// `CSWSCreature::SendFeedbackMessage(message, data)` with the item's id and the integer 1.
    fn feedback(&mut self, creature: u32, message: u32, item: u32);
    /// `CSWSMessage::SendServerPlayerItemUpdate_DestroyItem(item)` to the client of `holder` (a
    /// merged stack's removed item): nothing where the holder has no client.
    fn client_destroy_item(&mut self, holder: u32, item: u32);
    /// The client's in-game GUI is told an item arrived (CreateItemOnObject for a party member
    /// without the hide flag).
    fn notify_received(&mut self, _creature: u32) {}
    /// The client's in-game GUI is told an item was taken away (an item destroyed in a party
    /// member's inventory).
    fn notify_removed(&mut self, _creature: u32) {}

    // --- stores (store.rs; the defaults leave the store paths to the game) ---------------------

    /// A store's CItemRepository: unsorted.
    fn store_repo(&self, _store: u32) -> Answer<Self::Repo> {
        unmodelled()
    }
    /// `CSWSItem::GetCost`: 0 for a plot item, else AddCost times the base item's
    /// cost multiplier, at least 1.
    fn item_cost(&self, _item: u32) -> Answer<u32> {
        unmodelled()
    }
    /// The plot flag.
    fn item_plot(&self, _item: u32) -> bool {
        false
    }
    /// `CSWSItem::CompareItem(other)` on `existing`: whether the two stack (the stack
    /// sizes aren't compared). Left where the game's name comparison would use the talk table.
    fn compare_item(&mut self, _existing: u32, _other: u32) -> Answer<bool> {
        unmodelled()
    }
    /// `CItemRepository::FindItemWithTag(item's tag)`: the first item in the
    /// repository whose tag equals `item`'s (each bag's items searched right after the bag), or
    /// None for OBJECT_INVALID.
    fn repo_find_tag(&self, _repo: Self::Repo, _item: u32) -> Answer<Option<u32>> {
        unmodelled()
    }
    /// `CSWSItem::CopyItem(src)` on `new`, an item just made: the names, tag
    /// possessor, properties, cost, charges, variations, stack, upgrades, base item and the
    /// identified, infinite and not-equippable bits (the tag is filed in the module's table).
    /// False where the game copies nothing (a container that holds items).
    fn copy_item(&mut self, _new: u32, _src: u32) -> Answer<bool> {
        unmodelled()
    }
    fn set_store_bonuses(&mut self, _store: u32, _mark_up: i32, _mark_down: i32) {}
    /// `CServerExoApp::GetClientObjectByObjectId(id)` isn't null: a player's own creature.
    fn is_player_object(&self, _creature: u32) -> bool {
        false
    }
    /// The client opens the store screen for the player.
    fn client_open_store(&mut self, _store: u32, _pc: u32) {}
    /// The store's mark-up, mark-down and OpenStore's bonuses (the screen's prices).
    fn store_marks(&self, _store: u32) -> Answer<StoreMarks> {
        unmodelled()
    }

    // --- equipping and body bags (equip.rs, bodybag.rs; the defaults leave them to the game) ---
    //
    // A world that answers `slot_id` answers the rest of this section too: the equip functions
    // read a slot before anything else, so a world that doesn't is Left before any write.

    /// The creature's CSWInventory slot `index` (the slot bit's index, 0..20): the id
    /// there, OBJECT_INVALID for an empty slot. Left where the creature has no inventory.
    fn slot_id(&self, _creature: u32, _index: usize) -> Answer<u32> {
        unmodelled()
    }
    fn set_slot_id(&mut self, _creature: u32, _index: usize, _id: u32) {}
    /// : CanEquipItem with the player's level rule and its
    /// feedback, as RunEquip asks it. 1 it fits, 2 the slot's occupant goes first, 3 both hands
    /// are emptied first, 4 both of the second set's hands; anything else no. `slot` as the check
    /// leaves it (it may move a weapon to the other hand).
    fn can_equip_item(&mut self, _creature: u32, _item: u32, _slot: &mut u32) -> Answer<u8> {
        unmodelled()
    }
    /// on the item: its passive properties applied
    /// (each through the item property handlers, the effects made).
    fn apply_item_properties(&mut self, _item: u32, _creature: u32, _slot: u32, _loading: u32) {}
    fn remove_item_properties(&mut self, _item: u32, _creature: u32, _slot: u32) {}
    /// : the item's weight (a container's with what it holds).
    fn item_weight(&self, _item: u32) -> Answer<i32> {
        unmodelled()
    }
    /// CSWSCreature : the weight of what the creature wears.
    fn worn_weight(&self, _creature: u32) -> i32 {
        0
    }
    fn set_worn_weight(&mut self, _creature: u32, _weight: i32) {}
    /// CSWSCreature = 1 (UnequipItem sets it: the creature's equipment changed).
    fn mark_unequipped(&mut self, _creature: u32) {}
    /// The stats' : the BaseAC of the armour in the body slot, 0 without one
    fn set_armor_base_ac(&mut self, _creature: u32, _ac: u8) {}
    /// `CSWSCreatureStats::UpdateCombatInformation`.
    fn update_combat_information(&mut self, _creature: u32) {}
    /// `CSWSCreature::SetCombatState(a, b, c)`.
    fn set_combat_state(&mut self, _creature: u32, _a: u32, _b: u32, _c: u32) {}
    /// CSWSCreature : the combat mode (a byte: 1-3 the flurry / power / rapid modes, 5
    /// and 6 the ones a weapon change ends).
    fn combat_mode(&self, _creature: u32) -> u8 {
        0
    }
    /// `CSWSCreature::SetCombatMode(mode, flag)`.
    fn set_combat_mode(&mut self, _creature: u32, _mode: u8, _flag: u32) {}
    /// CSWSCreature : 1 while in stealth mode.
    fn stealth_mode(&self, _creature: u32) -> u8 {
        0
    }
    /// : stealth mode toggled (here: ended).
    fn toggle_stealth(&mut self, _creature: u32) {}
    /// The client's in-game GUI's is set: EquipItem then doesn't change the combat state.
    fn gui_keeps_combat_state(&self) -> bool {
        false
    }
    /// `CSWSCreature::SetLastInstantEquip(slot, value)`: for the right hand
    /// for the left (`left`); other slots write nothing.
    fn set_last_instant_equip(&mut self, _creature: u32, _left: bool, _value: u32) {}
    /// The object's tag: empty for none.
    fn tag(&self, _id: u32) -> Vec<u8> {
        Vec::new()
    }
    fn appearance(&self, _creature: u32) -> u16 {
        0
    }
    fn alignment(&self, _creature: u32) -> i16 {
        0
    }
    /// `C2DA::GetCExoStringEntry(row, column)` of appearance.2da: None where the cell isn't
    /// found (the game then uses an empty string).
    fn appearance_cell(&self, _row: u16, _column: &str) -> Answer<Option<Vec<u8>>> {
        unmodelled()
    }
    fn change_appearance(&mut self, _creature: u32, _appearance: u16) {}
    /// CSWSItem : the body variation (armour's: which appearance column it wears).
    fn item_body_variation(&self, _item: u32) -> u8 {
        0
    }
    /// The party table's tutorial flags, None without a party table.
    fn tutorial_flags(&self) -> Option<u32> {
        None
    }
    /// The party table's : the tutorial hint to show.
    fn set_tutorial_hint(&mut self, _hint: u32) {}
    /// `CSWSObject::GetArea`'s id, None for no area.
    fn area_of(&self, _id: u32) -> Option<u32> {
        None
    }
    /// `GetClientObjectByObjectId(creature)` and `GetSWSMessage` both there: the player's id
    /// (the client object's +4) the inventory messages go to; None otherwise.
    fn client_of(&self, _creature: u32) -> Option<u32> {
        None
    }
    /// `CServerExoApp::GetPlayerCreatureId` (the creature the player controls), None where
    /// `GetCreatureByGameObjectID` finds no creature for it.
    fn player_creature(&self) -> Option<u32> {
        None
    }
    /// `CSWSMessage::SendServerToPlayerInventory_EquipCancel(player, item, slot)`.
    fn send_equip_cancel(&mut self, _player: u32, _item: u32, _slot: u32) {}
    /// `CSWSMessage::SendServerToPlayerInventory_UnequipCancel(player, item)`.
    fn send_unequip_cancel(&mut self, _player: u32, _item: u32) {}
    /// : the unequip's message to the player.
    fn send_unequipped(&mut self, _player: u32, _item: u32, _instant: u32, _last: u32) {}
    fn clear_client_hands(&mut self, _creature: u32, _second: bool) {}
    /// `CSWParty::IsPartyMember(ServerToClientObjectId(id))`: the client's party lists the
    /// object (RunEquip's test for an item the party shares).
    fn client_party_member(&self, _id: u32) -> bool {
        false
    }
    /// `CSWPartyTable::GetIsAvailable(id)`.
    fn party_available(&self, _id: u32) -> bool {
        false
    }
    /// CSWSCreature isn't null (it has a CSWInventory).
    fn has_inventory(&self, _creature: u32) -> Answer<bool> {
        unmodelled()
    }
    /// `CSWSItem::AddToArea(GetArea(x, y, z + 0.2, 1), x, y, z + 0.2, 1)` at the creature's
    /// position: an item that found no room in a repository falls to the ground.
    fn drop_at_feet(&mut self, _creature: u32, _item: u32) {}
    /// `CSWSItem::AddToArea(GetArea, x, y, z, 1)` at the creature's position exactly (the
    /// player's split request puts what no repository took there: no 0.2 added to z).
    fn drop_at_position(&mut self, _creature: u32, _item: u32) {}
    fn gold(&self, _creature: u32) -> Answer<i32> {
        unmodelled()
    }
    /// `CSWSCreature::SetGold(amount)` (at most 999,999,999; no feedback).
    fn set_gold(&mut self, _creature: u32, _amount: i32) -> Answer<()> {
        unmodelled()
    }
    /// CSWSPlaceable isn't null (a placeable with a repository).
    fn placeable_has_repo(&self, _placeable: u32) -> bool {
        true
    }

    // --- the party's inventory (party.rs) ---------------------------------------------------------

    fn own_counters(&self, _creature: u32) -> Answer<[i32; 3]> {
        unmodelled()
    }
    /// The party table's gold, components and chemicals added to
    /// (no cap, no feedback: TransferInventory's sums).
    fn add_party_counters(&mut self, _amounts: [i32; 3]) {}
    /// `CSWSCreature::SetInParty(flag, 0)`.
    fn set_in_party(&mut self, _creature: u32, _flag: u32) {}
    /// CSWSCreature (the flag SetInParty writes).
    fn party_flag(&self, _creature: u32) -> u32 {
        0
    }
    /// Whether the party table has its repository.
    fn has_party_repo(&self) -> bool {
        true
    }
    /// `new CItemRepository(GetPlayerCreatureId, 1)` as the party table's (sorted).
    fn make_party_repo(&mut self) -> Answer<()> {
        unmodelled()
    }
    /// : the repository's count of new items is 0 and its list emptied (the ids
    /// gone, the items left as they are).
    fn repo_clear(&mut self, _repo: Self::Repo) {}
    /// `CItemRepository::SetParentId`'s write: the holder id (+0).
    fn set_repo_holder(&mut self, _repo: Self::Repo, _holder: u32) {}
    /// The party table's "party made" flag cleared (ClearItems).
    fn clear_party_made(&mut self) {}

    // --- the passive property list (upgrade.rs) ---------------------------------------------------

    /// The item's passive property list as the game keeps it (the count, the records at
    /// 0x1c bytes each; [`property_mark`] is the PropUpgrade word in each). Left where
    /// this world can't give the records.
    fn item_properties(&self, _item: u32) -> Answer<Vec<RawProperty>> {
        unmodelled()
    }
    /// The list replaced (the game frees the old records and allocates the new ones).
    fn set_item_properties(&mut self, _item: u32, _props: Vec<RawProperty>) {}
}

/// One entry of an item's property list as the game stores it.
pub type RawProperty = [u8; 0x1c];

/// A property record's PropUpgrade word: 0 for none, else the upgrade slot + 1.
pub fn property_mark(p: &RawProperty) -> u16 {
    u16::from_le_bytes([p[0x12], p[0x13]])
}

/// The PropUpgrade word written.
pub fn set_property_mark(p: &mut RawProperty, mark: u16) {
    p[0x12..0x14].copy_from_slice(&mark.to_le_bytes());
}
