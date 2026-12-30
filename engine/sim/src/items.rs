//! Items arriving in inventories: CreateItemOnObject over
//! tsl-items' standalone `CSWSCreature::AcquireItem`, `CSWSPlaceable::AcquireItem`
//! `CItemRepository::AddItem` and `CSWSItem::SetPossessor`, on tsl-world's objects.
//!
//! [`SimItems`] is tsl-items' `World` over the server: creatures' inventories, the party's
//! (inventory.res, sorted as the game's repository is), placeables', stores' and bags' contents
//! are the `Vec<Item>`s tsl-world's objects hold (list order is the game's repository order)
//! an item that is made but not placed yet is held aside (`limbo`: the `CSWSItem **` the game
//! passes round). Ids are the module's counter's (`Server::ids`), taken when the item is
//! constructed, so a deleted item still used its id. The module's acquire and lose events and a
//! placeable's OnInventoryDisturbed go on the event queue as the game's `AddEventDeltaTime`
//! calls do.
//!
//! Not modelled (nothing here reads or answers them): the client's messages (the feedback text
//! the "item received" display, `SendServerPlayerItemUpdate_DestroyItem`), the AI master's lists
//! for items, each repository's count of new items (the item's bit 7 is kept) and the party's
//! Pazaak card counts beyond the table's. A store is modelled as far as the item moves go
//! (tsl-items' `store.rs`: OpenStore, the sell path CreateItemOnObject uses, the item split and
//! the buy path for the tests; the store screen itself is the game's).

use std::collections::HashMap;
use std::rc::Rc;

use tsl_items::{Answer, BaseFacts, Kind, Left, World};
use tsl_nwscript::commands::{INVALID, kind as object_kind};
use tsl_nwscript::vm::Value;
use tsl_world::loc::{NoTalk, Talk};
use tsl_world::talk::TalkTable;
use tsl_world::rules::{Rules as _, Table};
use tsl_world::{Item, ObjectId};

use crate::area::Thing;
use crate::events::{self, Data, ScriptEvent};
use crate::host::find_item;
use crate::script::{Answer as Reply, Runner};
use crate::server::{Server, SimArea};

/// Credits, chemicals and components are capped here.
const COUNTER_MAX: i32 = 999_999_999;

/// baseitems.2da's ItemType of a Pazaak side deck (FindItemWithBaseItemType(0x2b)).
const PAZAAK_SIDE_DECK: u8 = 0x2b;

/// The item with this id inside `items` or any container's contents.
fn within(items: &mut [Item], id: u32) -> Option<&mut Item> {
    for item in items {
        if item.object.id.0 == id {
            return Some(item);
        }
        if let Some(found) = within(&mut item.contents, id) {
            return Some(found);
        }
    }
    None
}

/// Who holds an item by where it sits: the player's creature for the party's items, a
/// creature for its inventory and equipment, a placeable, a store, or the container item it is
/// in; OBJECT_INVALID for an item on the ground or nowhere.
fn holder_of(s: &Server, id: u32) -> u32 {
    fn within(items: &[Item], holder: u32, id: u32) -> Option<u32> {
        for item in items {
            if item.object.id.0 == id {
                return Some(holder);
            }
            if let Some(found) = within(&item.contents, item.object.id.0, id) {
                return Some(found);
            }
        }
        None
    }
    if let Some(found) = within(&s.party.items, s.party.controlled_creature(), id) {
        return found;
    }
    let Some(area) = s.area.as_ref() else { return INVALID };
    for thing in area.objects.values() {
        let found = match thing {
            Thing::Creature(c) => {
                let held = within(&c.data.inventory, c.data.object.id.0, id);
                held.or_else(|| c.data.equipment.iter().find_map(|(_, i)| within(std::slice::from_ref(i), c.data.object.id.0, id)))
            }
            Thing::Placeable(p) => within(&p.inventory, p.object.id.0, id),
            Thing::Store(st) => within(&st.inventory, st.object.id.0, id),
            _ => None,
        };
        if let Some(found) = found {
            return found;
        }
    }
    INVALID
}

/// An item held anywhere in the party's inventory or the area's objects.
pub(crate) fn locate<'a>(party: &'a mut [Item], area: Option<&'a mut SimArea>, id: u32) -> Option<&'a mut Item> {
    if let Some(found) = within(party, id) {
        return Some(found);
    }
    for thing in area?.objects.values_mut() {
        let found = match thing {
            Thing::Creature(c) => {
                let c = &mut c.data;
                match within(&mut c.inventory, id) {
                    Some(item) => Some(item),
                    None => c.equipment.iter_mut().find_map(|(_, i)| within(std::slice::from_mut(i), id)),
                }
            }
            Thing::Placeable(p) => within(&mut p.inventory, id),
            Thing::Store(st) => within(&mut st.inventory, id),
            Thing::Item(i) => within(std::slice::from_mut(&mut **i), id),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// A CItemRepository of the simulation: a list of items by who holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repo {
    /// The party's (inventory.res's items).
    Party,
    Creature(u32),
    Placeable(u32),
    Store(u32),
    /// A container item's contents.
    Bag(u32),
}

/// tsl-items' `World` over the simulation.
pub struct SimItems<'a> {
    pub runner: &'a mut Runner,
    /// Items made and not yet in a repository (or deleted).
    limbo: HashMap<u32, Item>,
    /// The ids of the items made in this call: their possessor is what the code sets, never
    /// worked out from where they sit.
    made: Vec<u32>,
    /// The items whose possessor this call has set: from then on the field is the answer, even
    /// OBJECT_INVALID (RemoveItem's, before the next holder takes the item).
    set: std::collections::HashSet<u32>,
    /// Temporary `CSWSCreature::SetInParty` override used by `TransferInventory` (`0x5f8960`) so
    /// `item_repository` reads the creature's own inventory even while it is in the party.
    party_override: Option<(u32, u32)>,
    /// When `true`, acquiring a credits item (`ItemType::CREDITS`) from a container/loot drop
    /// silently adds credits to the party without triggering a modal Status Summary popup.
    pub(crate) suppress_credits_summary: bool,
    /// Display name of the most recently acquired item or Pazaak card for `notify_received`.
    last_received_name: Option<Vec<u8>>,
    talk: Option<Option<Rc<TalkTable>>>,
}

impl<'a> SimItems<'a> {
    pub fn new(runner: &'a mut Runner) -> SimItems<'a> {
        SimItems {
            runner,
            limbo: HashMap::new(),
            made: Vec::new(),
            set: std::collections::HashSet::new(),
            party_override: None,
            suppress_credits_summary: false,
            last_received_name: None,
            talk: None,
        }
    }

    /// GetPlayerCreatureId: the creature the player controls (a party member while one leads).
    fn controlled(&self) -> Option<u32> {
        let player = self.runner.server.party.controlled_creature();
        (player != INVALID && self.runner.object_kind(player).is_some()).then_some(player)
    }

    /// An item made elsewhere (AIActionRecoverMine's constructor) held as this call's own, for
    /// AddItem to take.
    pub fn adopt(&mut self, item: Item) {
        let id = item.object.id.0;
        self.limbo.insert(id, item);
        self.made.push(id);
    }

    /// The item back out of limbo when no repository took it.
    pub fn release(&mut self, id: u32) -> Option<Item> {
        self.limbo.remove(&id)
    }

    /// The talk table, loaded the first time it is asked for.
    fn talk(&mut self) -> Option<Rc<TalkTable>> {
        if self.talk.is_none() {
            self.talk = Some(crate::dialogue::talk_table(self.runner));
        }
        self.talk.clone().flatten()
    }

    fn server(&mut self) -> &mut Server {
        &mut self.runner.server
    }

    /// An item lying in the area (a `Thing::Item` of its objects) taken out of the objects and
    /// the list, as CSWSArea::RemoveObjectFromArea takes it.
    fn take_from_floor(&mut self, id: u32) -> Option<Item> {
        let area = self.runner.server.area.as_mut()?;
        if !matches!(area.objects.get(&ObjectId(id)), Some(Thing::Item(_))) {
            return None;
        }
        area.list.retain(|o| o.0 != id);
        match area.objects.remove(&ObjectId(id)) {
            Some(Thing::Item(it)) => Some(*it),
            _ => None,
        }
    }

    /// The item with this id (in limbo, or held).
    fn item(&self, id: u32) -> Option<&Item> {
        self.limbo.get(&id).or_else(|| find_item(&self.runner.server, id))
    }

    fn item_mut(&mut self, id: u32) -> Option<&mut Item> {
        if self.limbo.contains_key(&id) {
            return self.limbo.get_mut(&id);
        }
        let s = &mut self.runner.server;
        locate(&mut s.party.items, s.area.as_mut(), id)
    }

    /// The list a repository is.
    fn list(&mut self, repo: Repo) -> Option<&mut Vec<Item>> {
        let s = &mut self.runner.server;
        match repo {
            Repo::Party => Some(&mut s.party.items),
            Repo::Creature(id) => match s.area.as_mut()?.objects.get_mut(&ObjectId(id))? {
                Thing::Creature(c) => Some(&mut c.data.inventory),
                _ => None,
            },
            Repo::Placeable(id) => match s.area.as_mut()?.objects.get_mut(&ObjectId(id))? {
                Thing::Placeable(p) => Some(&mut p.inventory),
                _ => None,
            },
            Repo::Store(id) => match s.area.as_mut()?.objects.get_mut(&ObjectId(id))? {
                Thing::Store(st) => Some(&mut st.inventory),
                _ => None,
            },
            Repo::Bag(id) => {
                let (party, area) = (&mut s.party.items, s.area.as_mut());
                locate(party, area, id).map(|bag| &mut bag.contents)
            }
        }
    }

    pub(crate) fn list_ref(&self, repo: Repo) -> Option<&[Item]> {
        let s = &self.runner.server;
        match repo {
            Repo::Party => Some(&s.party.items),
            Repo::Creature(id) => match s.area.as_ref()?.objects.get(&ObjectId(id))? {
                Thing::Creature(c) => Some(&c.data.inventory),
                _ => None,
            },
            Repo::Placeable(id) => match s.area.as_ref()?.objects.get(&ObjectId(id))? {
                Thing::Placeable(p) => Some(&p.inventory),
                _ => None,
            },
            Repo::Store(id) => match s.area.as_ref()?.objects.get(&ObjectId(id))? {
                Thing::Store(st) => Some(&st.inventory),
                _ => None,
            },
            Repo::Bag(id) => find_item(s, id).map(|bag| bag.contents.as_slice()),
        }
    }

    /// Keeps the possessor an item's holder gives it, before the item moves: a loaded item's
    /// field is OBJECT_INVALID (the loaders' possessor isn't kept), and it would read as nobody's
    /// once it has left the list.
    pub fn pin_possessor(&mut self, item: u32) {
        let holder = self.item_possessor(item);
        if holder != INVALID {
            self.set_item_possessor(item, holder);
        }
    }

    /// `pin_possessor` for everything a creature wears and carries (its own list), before the
    /// equip functions or a body bag move them.
    pub fn pin_creature(&mut self, creature: u32) {
        let ids: Vec<u32> = match self.runner.creature_of(creature) {
            Some(c) => c.data.equipment.iter().map(|(_, i)| i.object.id.0).chain(c.data.inventory.iter().map(|i| i.object.id.0)).collect(),
            None => return,
        };
        for id in ids {
            self.pin_possessor(id);
        }
    }
}

impl SimItems<'_> {
    /// tsl-items' item property handlers on the creature and the item (wherever the item is: in
    /// limbo while it moves to or from a slot, else its holder's list): a rules view holding the
    /// creature alone, the simulation's server state and effect id counter, the game's unlifted
    /// effect handlers answered as their kind suggests. What the item's handlers set on it
    /// (DEXBonusMax, the item flags) is kept on the item.
    fn properties_on(&mut self, item: u32, creature: u32, run: impl FnOnce(&mut tsl_world::creature_load::PropertyView, ObjectId) -> tsl_items::Answer<()>) {
        let from_limbo = self.limbo.remove(&item);
        let in_limbo = from_limbo.is_some();
        let Some(mut held) = from_limbo.or_else(|| self.item(item).cloned()) else { return };
        let mut server = crate::creature_stats::rules_server(self.runner);
        server.player = self.runner.server.party.controlled_creature();
        let s = &mut self.runner.server;
        let tables = s.rules.rule_tables.as_ref();
        let counter = if let (Some(tables), Some(Thing::Creature(c))) = (tables, s.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature)))) {
            let mut v = tsl_world::rules_view::RulesView::new_mut(tables, vec![&mut c.data], server);
            v.answer_unmodelled = true;
            let mut p = tsl_world::creature_load::PropertyView { view: &mut v, item: &mut held };
            let _ = run(&mut p, ObjectId(creature));
            Some(v.server.effect_counter)
        } else {
            None
        };
        if let Some(n) = counter {
            s.effect_counter = s.effect_counter.max(n);
            s.sync_effect_counter();
        }
        if in_limbo {
            self.limbo.insert(item, held);
        } else if let Some(original) = self.item_mut(item) {
            original.equipped_fields = held.equipped_fields;
        }
    }
}

impl World for SimItems<'_> {
    type Repo = Repo;

    fn kind(&self, id: u32) -> Option<Kind> {
        if self.limbo.contains_key(&id) {
            return Some(Kind::Item);
        }
        Some(match self.runner.object_kind(id)? {
            object_kind::CREATURE => Kind::Creature,
            object_kind::ITEM => Kind::Item,
            object_kind::PLACEABLE => Kind::Placeable,
            object_kind::STORE => Kind::Store,
            _ => Kind::Other,
        })
    }

    fn module_id(&self) -> u32 {
        self.runner.server.module.id
    }

    /// AddItem's player 0 : the player character (the party creature whose stats say PC)
    /// not the one being controlled; the controlled creature where none is marked.
    fn host_player_object(&self) -> Option<u32> {
        let pc = self.runner.server.party.creatures.iter().copied().find(|&c| self.is_player_character(c));
        pc.or_else(|| self.controlled())
    }

    fn is_party_member(&self, creature: u32) -> bool {
        if let Some((id, flag)) = self.party_override
            && id == creature
        {
            return flag != 0;
        }
        self.runner.party_member(creature)
    }

    fn is_player_character(&self, creature: u32) -> bool {
        self.runner.creature_of(creature).is_some_and(|c| c.data.stats.is_pc != 0)
    }

    /// AddGold(amount, 1) and its two siblings, tsl-world's lifts (creature_ops.rs):
    /// the counter (a party member's is the table's) capped at 999,999,999, and the gain's
    /// feedback to the player's creature.
    fn add_gold(&mut self, creature: u32, amount: i32) -> Answer<()> {
        crate::creature_ops::add_counter_with_notice(
            self.runner,
            creature,
            None,
            amount,
            !self.suppress_credits_summary,
        )
        .map_err(|_| Left)
    }

    fn add_chemicals(&mut self, creature: u32, amount: i32) -> Answer<()> {
        crate::creature_ops::add_counter(self.runner, creature, Some(tsl_world::creature_ops::gold::Counter::Chemicals), amount).map_err(|_| Left)
    }

    fn add_components(&mut self, creature: u32, amount: i32) -> Answer<()> {
        crate::creature_ops::add_counter(self.runner, creature, Some(tsl_world::creature_ops::gold::Counter::Components), amount).map_err(|_| Left)
    }

    /// AddPazaakCard: the party table's count for the card (its variation picks the
    /// slot) goes up by the stack, and a party with no side deck item gets a
    /// g_I_PazSidebd001 in its repository.
    fn add_pazaak_card(&mut self, creature: u32, item: u32) -> Answer<()> {
        let (variation, stack) = match self.item(item) {
            Some(i) => (i.model_variation, i.stack_size as i32),
            None => return Err(Left),
        };
        let slot = match variation {
            1..=0x12 => (variation as usize + 0xb) % 0x12,
            0x13 => 0x16,
            0x14 => 0x13,
            0x15 => 0x12,
            0x16 => 0x14,
            0x17 => 0x15,
            _ => 0,
        };
        let card_name = self
            .item_name(item)
            .ok()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| pazaak_card_fallback_name(variation).as_bytes().to_vec());
        if let Some(table) = self.server().party.table.as_mut() {
            if table.pazaak_cards.len() < 23 {
                table.pazaak_cards.resize(23, 0);
            }
            if let Some(count) = table.pazaak_cards.get_mut(slot) {
                *count = i64::from((*count as i32).wrapping_add(stack));
            }
        }
        let repo = tsl_items::acquire::item_repository(&*self, creature, true)?;
        let has_deck = {
            let rules = &self.runner.server.rules;
            self.list_ref(repo).ok_or(Left)?.iter().any(|i| tsl_world::Rules::base_item(rules, i.base_item).is_some_and(|b| b.item_type == PAZAAK_SIDE_DECK))
        };
        if !has_deck {
            let id = self.construct_item()?;
            if self.load_template(id, b"g_i_pazsidebd001")? {
                let mut deck = Some(id);
                tsl_items::acquire::add_item(self, repo, &mut deck, 1, 0, true)?;
            } else {
                self.delete_item(id);
            }
        }
        self.last_received_name = Some(card_name);
        Ok(())
    }

    fn placeable_inventory_open(&self, placeable: u32) -> bool {
        self.runner.server.open_containers.contains(&placeable)
    }

    fn set_placeable_inventory_open(&mut self, placeable: u32, open: bool) {
        if open {
            self.server().open_containers.insert(placeable);
        } else {
            self.server().open_containers.remove(&placeable);
        }
    }

    fn set_placeable_useable(&mut self, placeable: u32, useable: bool) {
        if let Some(Thing::Placeable(p)) = self.server().area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(placeable))) {
            p.useable = u32::from(useable);
        }
    }

    /// GetClientObjectByObjectId finds the player whose game object (CSWSPlayer::GetGameObject)
    /// has the id: the creature the player controls, no other party member.
    fn opener_is_player(&self, opener: u32) -> bool {
        self.controlled() == Some(opener)
    }

    fn gui_busy(&self) -> bool {
        self.runner.server.dialogue.gui_state != 0
    }

    fn client_open_container(&mut self, placeable: u32, opener: u32, has_items: bool) {
        self.server().client_containers.push((placeable, opener, has_items));
    }

    /// on the item's : its local boolean `bit` (0x5e: a datapad read), where DisplayDatapad's
    /// request sets it too (presentation.rs).
    fn item_bit(&self, item: u32, bit: u32) -> bool {
        use tsl_nwscript::commands::{globals, locals};
        self.runner.server.state(item).is_some_and(|s| locals::value(&s.locals, bit as i32, globals::Kind::Boolean) != 0)
    }

    fn set_item_bit(&mut self, item: u32, bit: u32) {
        use tsl_nwscript::commands::{globals, locals};
        locals::set(&mut self.runner.server.state_mut(item).locals, bit as i32, 1, globals::Kind::Boolean);
    }

    fn datapad_message(&mut self, item: u32) {
        container_log(self.runner, format!("a datapad {item:#x} taken unread: its message box, marked read"));
        let requests = &mut self.runner.server.presentation.requests;
        if requests.len() >= crate::presentation::KEEP {
            requests.remove(0);
        }
        requests.push(tsl_nwscript::commands::presentation::Request::Datapad { placeable: item });
    }

    /// The placeable's SetAnimation (OpenInventory's and CloseInventory's 0x275b / 0x275c).
    fn set_placeable_animation(&mut self, placeable: u32, animation: u32) {
        if let Some(Thing::Placeable(p)) = self.server().area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(placeable))) {
            p.object.set_animation(animation);
        }
    }

    /// CloseInventory's DestroyObject: AI event 11 with no data, due now.
    fn post_destroy(&mut self, caller: u32, target: u32) {
        let s = self.server();
        s.events.add_delta(&s.clock, 0, 0, caller, target, events::kind::DESTROY_OBJECT, Data::None);
    }

    /// The transfer locker: the placeable tagged "lockertsfinv" (CompareNoCase).
    fn is_transfer_locker(&self, placeable: u32) -> bool {
        matches!(self.runner.thing(placeable), Some(Thing::Placeable(p)) if p.object.tag.eq_ignore_ascii_case(b"lockertsfinv"))
    }

    fn die_when_empty(&self, placeable: u32) -> bool {
        match self.runner.thing(placeable) {
            Some(Thing::Placeable(p)) => p.die_when_empty != 0,
            _ => false,
        }
    }

    fn item_exists(&self, item: u32) -> bool {
        self.item(item).is_some()
    }

    fn construct_item(&mut self) -> Answer<u32> {
        let id = self.server().ids.allocate(false);
        let mut item = Item::new(id);
        // CSWSItem's constructor: droppable and pickpocketable, nothing else of the flags.
        item.flags = tsl_items::flags::DROPABLE | tsl_items::flags::PICKPOCKETABLE;
        self.limbo.insert(id.0, item);
        self.made.push(id.0);
        Ok(id.0)
    }

    fn load_template(&mut self, item: u32, resref: &[u8]) -> Answer<bool> {
        let mut it = self.limbo.remove(&item).ok_or(Left)?;
        let mut name = [0u8; 16];
        for (slot, b) in name.iter_mut().zip(resref) {
            *slot = b.to_ascii_lowercase();
        }
        let talk = self.talk();
        let talk: &dyn Talk = match &talk {
            Some(t) => &**t,
            None => &NoTalk,
        };
        let s = &mut self.runner.server;
        let (loaded, made) = tsl_world::git::load_item_template(&mut it, &name, &mut s.ids, &s.resman, talk, &s.rules);
        if loaded {
            // LoadDataFromGff files the item in the module's tag table, then a container's
            // items in the order they were made.
            s.module.tags.add(&it.object.tag, item);
            let mut tags = Vec::new();
            collect_tags(&it.contents, &mut tags);
            for (id, tag) in tags {
                if made.iter().any(|c| c.kept && c.id.0 == id) {
                    s.module.tags.add(&tag, id);
                }
            }
        }
        self.limbo.insert(item, it);
        Ok(loaded)
    }

    fn delete_item(&mut self, item: u32) {
        self.limbo.remove(&item);
        let s = &mut self.runner.server;
        s.module.tags.remove(item);
        s.ai.remove(item);
        s.state_mut(item).destroyed = true;
    }

    fn item_base(&self, item: u32) -> Answer<u32> {
        match self.item(item) {
            Some(i) if !i.base_item_missing => Ok(i.base_item),
            _ => Err(Left),
        }
    }

    fn base_facts(&self, base: u32) -> Answer<Option<BaseFacts>> {
        let rules = &self.runner.server.rules;
        let int = |column: &str| rules.int(Table::BaseItems, base as i32, column).and_then(|(v, found)| v.filter(|_| found)).unwrap_or(0);
        Ok(tsl_world::Rules::base_item(rules, base).map(|b| BaseFacts {
            item_type: b.item_type,
            stacking: b.stacking,
            container: b.container,
            equipable_slots: int("equipableslots") as u32,
            weapon_type: int("weapontype") as u8,
            ranged: int("rangedweapon") as u8,
            base_ac: b.base_ac,
        }))
    }

    fn item_stack(&self, item: u32) -> i32 {
        self.item(item).map_or(0, |i| i.stack_size as i32)
    }

    fn set_item_stack(&mut self, item: u32, stack: u32) {
        if let Some(i) = self.item_mut(item) {
            i.stack_size = stack;
        }
    }

    fn item_upgrade_level(&self, item: u32) -> u8 {
        self.item(item).map_or(0, |i| i.upgrade_level as u8)
    }

    fn item_flags(&self, item: u32) -> u32 {
        self.item(item).map_or(0, |i| i.flags)
    }

    fn set_item_flags(&mut self, item: u32, flags: u32) {
        if let Some(i) = self.item_mut(item) {
            i.flags = flags;
        }
    }

    fn item_model_variation(&self, item: u32) -> u8 {
        self.item(item).map_or(0, |i| i.model_variation)
    }

    fn item_possessor(&self, item: u32) -> u32 {
        match self.item(item) {
            Some(i) if i.possessor.0 != INVALID => i.possessor.0,
            // An item the loaders put in a holder has the possessor the game's loaders gave
            // it (AcquireItem / SetPossessor) without the field being kept: the holder it sits in.
            Some(_) if !self.made.contains(&item) && !self.set.contains(&item) => holder_of(&self.runner.server, item),
            _ => INVALID,
        }
    }

    fn set_item_possessor(&mut self, item: u32, possessor: u32) {
        if let Some(i) = self.item_mut(item) {
            i.possessor = ObjectId(possessor);
            self.set.insert(item);
        }
    }

    fn item_name(&mut self, item: u32) -> Answer<Vec<u8>> {
        let talk = self.talk();
        let talk: &dyn Talk = match &talk {
            Some(t) => &**t,
            None => &NoTalk,
        };
        // The player's language is English here.
        match self.item_mut(item) {
            Some(i) => Ok(i.localized_name.get_string(0, 0, talk)),
            None => Err(Left),
        }
    }

    fn merge_item(&mut self, existing: u32, new: u32) -> Answer<bool> {
        // The arithmetic runs on copies; only the two stacks are written back (CompareItem and
        // the merge change nothing else).
        let mut theirs = self.item(new).cloned().ok_or(Left)?;
        let mut mine = self.item(existing).cloned().ok_or(Left)?;
        let before = mine.stack_size;
        let merged = mine.merge(&mut theirs, &self.runner.server.rules).ok_or(Left)?;
        self.set_item_stack(existing, mine.stack_size);
        self.set_item_stack(new, theirs.stack_size);
        // When CreateItemOnObject merges a stackable reward onto an existing party stack,
        // `set_possessor` sees `prev_creature == new_creature` and skips `ITEM_ACQUIRED`
        // feedback; capture the merged stack's name here so `notify_received` still surfaces
        // the Status Summary "Items Received" notice (containers never call `notify_received`).
        if mine.stack_size > before
            && self.runner.server.party.items.iter().any(|i| i.object.id.0 == existing)
            && let Ok(name) = self.item_name(existing)
            && !name.is_empty()
        {
            self.last_received_name = Some(name);
        }
        Ok(merged)
    }

    /// CSWSItem::RemoveFromArea: an item GetArea finds in an area (one lying on the
    /// floor: a `Thing::Item` of the area's objects) is taken out of it
    /// (CSWSArea::RemoveObjectFromArea: the objects and the list) and held aside, still an
    /// object, until it is deleted or a repository takes it; then, whatever GetArea answered
    /// SetArea(0) and SetPosition((0, 0, 0), 1, 1, 0).
    fn remove_from_area(&mut self, item: u32) {
        if let Some(it) = self.take_from_floor(item) {
            self.limbo.insert(item, it);
        }
        if let Some(i) = self.item_mut(item) {
            i.object.area = ObjectId(INVALID);
            i.object.set_position([0; 3], false);
        }
    }

    fn creature_repo(&self, creature: u32) -> Answer<Repo> {
        Ok(Repo::Creature(creature))
    }

    fn party_repo(&self) -> Answer<Repo> {
        Ok(Repo::Party)
    }

    fn placeable_repo(&self, placeable: u32) -> Answer<Repo> {
        Ok(Repo::Placeable(placeable))
    }

    fn bag_repo(&self, bag: u32) -> Answer<Option<Repo>> {
        Ok(self.item(bag).map(|_| Repo::Bag(bag)))
    }

    fn repo_holder(&self, repo: Repo) -> Answer<u32> {
        Ok(match repo {
            Repo::Party => self.runner.server.party.controlled_creature(),
            Repo::Creature(id) | Repo::Placeable(id) | Repo::Store(id) | Repo::Bag(id) => id,
        })
    }

    fn repo_sorted(&self, repo: Repo) -> Answer<bool> {
        Ok(repo == Repo::Party)
    }

    fn repo_ids(&self, repo: Repo) -> Answer<Vec<u32>> {
        Ok(self.list_ref(repo).map(|l| l.iter().map(|i| i.object.id.0).collect()).unwrap_or_default())
    }

    /// The repository takes the item: one held aside, or one lying on the floor (the game's
    /// repository takes the same object and RemoveFromArea takes it off the floor after
    /// AddItem; the simulation keeps an item in one place, so it moves now).
    fn repo_insert(&mut self, repo: Repo, at: Option<usize>, item: u32) {
        let it = match self.limbo.remove(&item) {
            Some(it) => it,
            None if self.list(repo).is_some() => match self.take_from_floor(item) {
                Some(it) => it,
                None => return,
            },
            None => return,
        };
        match self.list(repo) {
            Some(list) => {
                let at = at.unwrap_or(list.len()).min(list.len());
                list.insert(at, it);
            }
            None => {
                self.limbo.insert(item, it);
            }
        }
    }

    fn repo_new_count_up(&mut self, _repo: Repo) {
        // Not modelled: the repository's count of new items (the inventory screen's).
    }

    fn repo_new_count_down(&mut self, _repo: Repo) {}

    /// The item leaves the list but stays an object (held aside until it is deleted or put
    /// somewhere else), as the game's CItemRepository::RemoveItem leaves it.
    fn repo_remove_at(&mut self, repo: Repo, index: usize) {
        let Some(list) = self.list(repo) else { return };
        if index < list.len() {
            let item = list.remove(index);
            self.limbo.insert(item.object.id.0, item);
        }
    }

    fn item_equipped(&self, creature: u32, item: u32) -> Answer<bool> {
        Ok(self.runner.creature_of(creature).is_some_and(|c| c.data.equipment.iter().any(|(_, i)| i.object.id.0 == item)))
    }

    fn placeable_has_inventory(&self, placeable: u32) -> bool {
        matches!(self.runner.thing(placeable), Some(Thing::Placeable(p)) if p.has_inventory == 1)
    }

    fn post_event(&mut self, caller: u32, target: u32, kind: u16, integer: Option<i32>, objects: &[u32]) {
        let mut event = ScriptEvent::new(kind);
        event.integers.extend(integer);
        event.objects = objects.to_vec();
        let s = self.server();
        s.events.add_delta(&s.clock, 0, 0, caller, target, events::kind::SIGNAL_EVENT, Data::Script(event));
    }

    fn feedback(&mut self, creature: u32, message: u32, item: u32) {
        if message == tsl_items::message::ITEM_ACQUIRED
            && self.is_party_member(creature)
            && let Ok(name) = self.item_name(item)
            && !name.is_empty()
        {
            self.last_received_name = Some(name);
        }
    }

    fn notify_received(&mut self, creature: u32) {
        if !self.is_party_member(creature) {
            return;
        }
        let Some(name) = self.last_received_name.take() else {
            return;
        };
        if !name.is_empty() {
            self.runner.server.summary_received.push(name);
            // Status summary event::RECEIVED = 7
            self.runner.server.summary_events.push((7, 0));
        }
    }

    fn client_destroy_item(&mut self, _holder: u32, _item: u32) {}

    fn store_repo(&self, store: u32) -> Answer<Repo> {
        Ok(Repo::Store(store))
    }

    /// GetCost with the base item's cost multiplier at its load value, 1.0 (a save's
    /// PT_COST_MULT_LIST isn't read); Left where the game would read a base item that isn't there.
    fn item_cost(&self, item: u32) -> Answer<u32> {
        match self.item(item) {
            Some(i) if !i.base_item_missing => Ok(i.cost(1.0)),
            _ => Err(Left),
        }
    }

    fn item_plot(&self, item: u32) -> bool {
        self.item(item).is_some_and(|i| i.object.plot != 0)
    }

    fn compare_item(&mut self, existing: u32, other: u32) -> Answer<bool> {
        let (a, b) = (self.item(existing).ok_or(Left)?, self.item(other).ok_or(Left)?);
        a.compare(b).ok_or(Left)
    }

    /// FindItemWithTag: the list in order, each item's tag (CExoString ==: exact
    /// bytes) and then the items inside it.
    fn repo_find_tag(&self, repo: Repo, item: u32) -> Answer<Option<u32>> {
        fn find(items: &[Item], tag: &[u8]) -> Option<u32> {
            for item in items {
                if item.object.tag == tag {
                    return Some(item.object.id.0);
                }
                if let Some(found) = find(&item.contents, tag) {
                    return Some(found);
                }
            }
            None
        }
        let tag = self.item(item).ok_or(Left)?.object.tag.clone();
        Ok(find(self.list_ref(repo).ok_or(Left)?, &tag))
    }

    /// CopyItem: the copy takes the source's possessor (the holder it sits in, for a loaded
    /// item) and files its tag in the module's table.
    fn copy_item(&mut self, new: u32, src: u32) -> Answer<bool> {
        let holder = self.item_possessor(src);
        let source = self.item(src).cloned().ok_or(Left)?;
        let it = self.limbo.get_mut(&new).ok_or(Left)?;
        if !it.copy_from(&source) {
            return Ok(false);
        }
        it.possessor = ObjectId(holder);
        let tag = it.object.tag.clone();
        self.server().module.tags.add(&tag, new);
        Ok(true)
    }

    fn set_store_bonuses(&mut self, store: u32, mark_up: i32, mark_down: i32) {
        if let Some(Thing::Store(st)) = self.server().area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(store))) {
            st.bonus_mark_up = mark_up;
            st.bonus_mark_down = mark_down;
        }
    }

    fn is_player_object(&self, creature: u32) -> bool {
        self.controlled() == Some(creature)
    }

    fn client_open_store(&mut self, store: u32, pc: u32) {
        self.server().client_stores.push((store, pc));
    }

    fn store_marks(&self, store: u32) -> Answer<tsl_items::StoreMarks> {
        match self.runner.thing(store) {
            Some(Thing::Store(st)) => Ok(tsl_items::StoreMarks { mark_down: st.mark_down as i32, mark_up: st.mark_up as i32, bonus_mark_down: st.bonus_mark_down, bonus_mark_up: st.bonus_mark_up }),
            _ => Err(Left),
        }
    }

    // --- equipping, body bags, the party's inventory (tsl-items' equip.rs, bodybag.rs, party.rs) ---
    //
    // A creature's slots are tsl-world's `equipment` (slot bit, item): an item taken out of a slot
    // is held aside (limbo) until a repository takes it, as the game's CSWInventory only drops
    // the id. The item properties' effects are tsl-items' handlers over the creature
    // (`properties_on`), the body armour's AC the stats'. Not modelled: the worn weight, the
    // combat information, state and mode, stealth, the tutorial hints, the client's messages, an
    // item dropped at the creature's feet (it stays aside).

    /// ApplyItemProperties : tsl-items' handlers, their
    /// effects through ApplyEffect with the effect handlers on the creature.
    fn apply_item_properties(&mut self, item: u32, creature: u32, slot: u32, loading: u32) {
        self.properties_on(item, creature, |p, c| tsl_items::properties::apply_item_properties(p, (), c, slot, loading));
    }

    /// RemoveItemProperties : the remove handlers, then the
    /// creator sweep.
    fn remove_item_properties(&mut self, item: u32, creature: u32, slot: u32) {
        self.properties_on(item, creature, |p, c| tsl_items::properties::remove_item_properties(p, (), c, slot));
    }

    fn set_armor_base_ac(&mut self, creature: u32, ac: u8) {
        if let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature))) {
            c.data.stats.rules.ac_parts[0] = ac as i8;
        }
    }

    fn slot_id(&self, creature: u32, index: usize) -> Answer<u32> {
        let c = self.runner.creature_of(creature).ok_or(Left)?;
        let mask = tsl_items::slot::mask(index);
        Ok(c.data.equipment.iter().find(|(m, _)| *m == mask).map_or(INVALID, |(_, i)| i.object.id.0))
    }

    fn set_slot_id(&mut self, creature: u32, index: usize, id: u32) {
        let mask = tsl_items::slot::mask(index);
        let incoming = if id == INVALID { None } else { self.limbo.remove(&id) };
        let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature))) else {
            if let Some(item) = incoming {
                self.limbo.insert(id, item);
            }
            return;
        };
        let equipment = &mut c.data.equipment;
        let leaving = equipment.iter().position(|(m, _)| *m == mask).map(|at| equipment.remove(at).1);
        if let Some(item) = incoming {
            equipment.push((mask, item));
        }
        if let Some(old) = leaving {
            self.limbo.insert(old.object.id.0, old);
        }
    }

    /// CSWSCreature::SetLastInstantEquip: the right hand's or the left's
    /// kept in the creature's `State::handler_fields` (what the 'P' record's equip
    /// records send and clear: client_update/appearance.rs, rc-sim-appearance).
    fn set_last_instant_equip(&mut self, creature: u32, left: bool, value: u32) {
        let field = if left { crate::client_update::appearance::LAST_INSTANT_LEFT } else { crate::client_update::appearance::LAST_INSTANT_RIGHT };
        // A 0 on a creature with no script state reads as 0 already: no state is made for it.
        if value != 0 || self.runner.server.state(creature).is_some() {
            self.runner.server.state_mut(creature).handler_fields.insert(field, value);
        }
    }

    fn has_inventory(&self, creature: u32) -> Answer<bool> {
        Ok(self.runner.creature_of(creature).is_some())
    }

    /// CanEquipItem through tsl-items' lift over the
    /// simulation (`SimEquip`: proficiency, the use limitations, the hands and the second
    /// weapon set); its feedback goes to `feedback`.
    fn can_equip_item(&mut self, creature: u32, item: u32, slot: &mut u32) -> Answer<u8> {
        let mut rules = crate::equip_rules::SimEquip::new(&self.runner.server);
        let answer = tsl_items::can_equip::can_equip_item(&mut rules, creature, item, slot, true, false, true)?;
        for (who, message) in std::mem::take(&mut rules.sent) {
            self.feedback(who, message, item);
        }
        Ok(answer as u8)
    }

    fn item_weight(&self, _item: u32) -> Answer<i32> {
        Ok(0)
    }

    fn item_properties(&self, item: u32) -> Answer<Vec<tsl_items::RawProperty>> {
        let it = self.item(item).ok_or(Left)?;
        Ok(it.properties[1].iter().map(|p| p.to_raw()).collect())
    }

    fn set_item_properties(&mut self, item: u32, props: Vec<tsl_items::RawProperty>) {
        if let Some(it) = self.item_mut(item) {
            it.properties[1] = props.iter().map(tsl_world::properties::ItemProperty::from_raw).collect();
        }
    }

    fn tag(&self, id: u32) -> Vec<u8> {
        if let Some(i) = self.item(id) {
            return i.object.tag.clone();
        }
        self.runner.creature_of(id).map(|c| c.data.object.tag.clone()).unwrap_or_default()
    }

    fn appearance(&self, creature: u32) -> u16 {
        self.runner.creature_of(creature).map_or(0, |c| c.data.stats.appearance_type)
    }

    fn alignment(&self, creature: u32) -> i16 {
        self.runner.creature_of(creature).map_or(0, |c| c.data.stats.good_evil as i16)
    }

    fn appearance_cell(&self, row: u16, column: &str) -> Answer<Option<Vec<u8>>> {
        let (text, found) = self.runner.server.rules.string(Table::Appearance, row as i32, column).ok_or(Left)?;
        Ok(found.then_some(text))
    }

    /// : refused while disguised; else the stats' appearance
    /// and the creature's copy (the model and the safe location are the renderer's and the walk's).
    fn change_appearance(&mut self, creature: u32, appearance: u16) {
        if let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature)))
            && c.data.is_disguised == 0
        {
            c.data.stats.appearance_type = appearance;
            c.data.appearance.appearance_type = appearance;
        }
    }

    fn item_body_variation(&self, item: u32) -> u8 {
        self.item(item).map_or(0, |i| i.body_variation)
    }

    fn area_of(&self, id: u32) -> Option<u32> {
        let area = self.runner.server.area.as_ref()?;
        area.objects.contains_key(&ObjectId(id)).then_some(area.header.id.0)
    }

    fn player_creature(&self) -> Option<u32> {
        self.controlled()
    }

    /// The one player's: the creature it controls has a client (its messages aren't modelled).
    fn client_of(&self, creature: u32) -> Option<u32> {
        (self.controlled() == Some(creature)).then_some(0)
    }

    fn client_party_member(&self, id: u32) -> bool {
        self.runner.party_member(id)
    }

    fn party_available(&self, id: u32) -> bool {
        self.runner.party_member(id)
    }

    fn gold(&self, creature: u32) -> Answer<i32> {
        if self.runner.party_member(creature) {
            return Ok(self.runner.server.party.table.as_ref().ok_or(Left)?.credits as i32);
        }
        Ok(self.runner.creature_of(creature).ok_or(Left)?.data.gold as i32)
    }

    fn set_gold(&mut self, creature: u32, amount: i32) -> Answer<()> {
        let amount = amount.min(COUNTER_MAX);
        if self.runner.party_member(creature) {
            self.server().party.table.as_mut().ok_or(Left)?.credits = i64::from(amount);
            return Ok(());
        }
        let Some(Thing::Creature(c)) = self.server().area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(creature))) else { return Err(Left) };
        c.data.gold = amount as u32;
        Ok(())
    }

    fn placeable_has_repo(&self, placeable: u32) -> bool {
        matches!(self.runner.thing(placeable), Some(Thing::Placeable(_)))
    }

    fn own_counters(&self, creature: u32) -> Answer<[i32; 3]> {
        let c = &self.runner.creature_of(creature).ok_or(Left)?.data;
        Ok([c.gold as i32, c.item_component as i32, c.chemicals as i32])
    }

    fn add_party_counters(&mut self, amounts: [i32; 3]) {
        if let Some(t) = self.server().party.table.as_mut() {
            t.credits = i64::from((t.credits as i32).wrapping_add(amounts[0]));
            t.components = i64::from((t.components as i32).wrapping_add(amounts[1]));
            t.chemicals = i64::from((t.chemicals as i32).wrapping_add(amounts[2]));
        }
    }

    fn set_in_party(&mut self, creature: u32, flag: u32) {
        self.party_override = Some((creature, flag));
    }

    fn party_flag(&self, creature: u32) -> u32 {
        if let Some((id, flag)) = self.party_override
            && id == creature
        {
            return flag;
        }
        self.runner.party_member(creature) as u32
    }

    fn repo_clear(&mut self, repo: Repo) {
        // The ids leave the list; the items stay objects, held aside.
        if let Some(list) = self.list(repo) {
            let items: Vec<Item> = std::mem::take(list);
            for item in items {
                self.limbo.insert(item.object.id.0, item);
            }
        }
    }
}

/// Fallback English name for a Pazaak card variation when `dialog.tlk` is unavailable (e.g. unit tests).
pub(crate) fn pazaak_card_fallback_name(variation: u8) -> &'static str {
    match variation {
        1 => "Pazaak Card +1",
        2 => "Pazaak Card +2",
        3 => "Pazaak Card +3",
        4 => "Pazaak Card +4",
        5 => "Pazaak Card +5",
        6 => "Pazaak Card +6",
        7 => "Pazaak Card -1",
        8 => "Pazaak Card -2",
        9 => "Pazaak Card -3",
        10 => "Pazaak Card -4",
        11 => "Pazaak Card -5",
        12 => "Pazaak Card -6",
        13 => "Pazaak Card +/- 1",
        14 => "Pazaak Card +/- 2",
        15 => "Pazaak Card +/- 3",
        16 => "Pazaak Card +/- 4",
        17 => "Pazaak Card +/- 5",
        18 => "Pazaak Card +/- 6",
        19 => "Pazaak Card +/- 1/2",
        20 => "Pazaak Card Double",
        21 => "Pazaak Card Tiebreaker",
        22 => "Pazaak Card Flip 2 & 4",
        23 => "Pazaak Card Flip 3 & 6",
        _ => "Pazaak Card",
    }
}

/// Every contained item's id and tag.
pub(crate) fn collect_tags(items: &[Item], out: &mut Vec<(u32, Vec<u8>)>) {
    for item in items {
        out.push((item.object.id.0, item.object.tag.clone()));
        collect_tags(&item.contents, out);
    }
}

/// The routines of this module: CreateItemOnObject(resref, target = OBJECT_SELF, stack = 1,
/// hide message = 0). None for any other.
pub(crate) fn answer(runner: &mut Runner, name: &str, me: u32, a: &[Value]) -> Option<Reply> {
    match name {
        "CreateItemOnObject" => Some(create_item_on_object(runner, me, a)),
        "GiveItem" => Some(give_item(runner, a)),
        "OpenStore" => Some(open_store(runner, me, a)),
        _ => None,
    }
}

/// GiveItem(item, give to): for an item and an object that exist, the target
/// acquires it from the item's possessor - a creature through CSWSCreature::AcquireItem(item&
/// possessor, OBJECT_INVALID, 0)`, a placeable through `CSWSPlaceable::AcquireItem(item&
/// possessor, 0), a container item (its base item's Container set) through
/// `CSWSItem::AcquireItem(item&, possessor, 0)`; anything else (an item that isn't a
/// container too) does nothing. No answer.
fn give_item(runner: &mut Runner, a: &[Value]) -> Reply {
    let (Some(Value::Object(item)), Some(Value::Object(target))) = (a.first(), a.get(1)) else { return Reply::NotModelled("arguments of unexpected types") };
    let (item, target) = (*item, *target);
    let mut world = SimItems::new(runner);
    if !world.item_exists(item) {
        return Reply::Push(Vec::new());
    }
    world.pin_possessor(item);
    let from = world.item_possessor(item);
    let mut held = Some(item);
    let done = match world.kind(target) {
        Some(Kind::Creature) => tsl_items::acquire::creature_acquire_item(&mut world, target, &mut held, from, INVALID, 0).map(|_| ()),
        Some(Kind::Placeable) => tsl_items::acquire::placeable_acquire_item(&mut world, target, &mut held, from, 0).map(|_| ()),
        Some(Kind::Item) => {
            let container = world.item_base(target).and_then(|b| world.base_facts(b)).map(|f| f.is_some_and(|f| f.container != 0));
            match container {
                Ok(true) => tsl_items::acquire::bag_acquire_item(&mut world, target, &mut held, from, 0).map(|_| ()),
                Ok(false) => Ok(()),
                Err(e) => Err(e),
            }
        }
        _ => Ok(()),
    };
    match done {
        Ok(()) => Reply::Push(Vec::new()),
        Err(Left) => Reply::NotModelled("GiveItem of an item the lifts leave to the game (a base item the table lacks)"),
    }
}

/// The container window's give (message 6/0x24, -> AddGiveItemActions ->
/// AIActionGiveItem ): the item goes to the container through its AcquireItem. The
/// action's walk to the container (it must be within 5 m) is not run here; the window is only
/// open while the creature stands at the container.
///
/// The window sends a count of 1
/// so AIActionGiveItem `SplitItem`s one off a stack of two or more (a single item goes whole) and
/// the placeable takes that, with the flag 1 (0 only for a credits item, base item type 0x17).
pub fn give_item_to(runner: &mut Runner, item: u32, target: u32) -> bool {
    give_items_to(runner, item, target, 1)
}

/// `give_item_to` with the count the container window's give asks for ( with Shift held: the entry's
/// count): SplitItem(item, count).
pub fn give_items_to(runner: &mut Runner, item: u32, target: u32, count: i32) -> bool {
    let mut world = SimItems::new(runner);
    if !world.item_exists(item) || world.kind(target) != Some(Kind::Placeable) {
        return false;
    }
    world.pin_possessor(item);
    let from = world.item_possessor(item);
    let credits = world.item_base(item).and_then(|b| world.base_facts(b)).is_ok_and(|f| f.is_some_and(|f| f.item_type == tsl_items::item_type::CREDITS));
    let mut held = match tsl_items::store::split_item(&mut world, item, count) {
        Ok(split) => Some(split.unwrap_or(item)),
        Err(_) => return false,
    };
    tsl_items::acquire::placeable_acquire_item(&mut world, target, &mut held, from, u32::from(!credits)).is_ok()
}

/// The store screen's sell button on the server's side (tsl-items'
/// `screen_sell`): the player's gold (the screen's count, here the gold now) plus the sell price
/// (GetCost times MarkDown plus the bonus, over 100) is SetGold'd, a single item is taken out of
/// the party's repository (`CItemRepository::RemoveItem`), from a stack one is split off
/// (`SplitItem(item, 1)`), and hands it to the store. The item that went
/// to the store (the split's id for a stack), or None where the simulation can't say (a plot item
/// the store refuses: the game's answer 0).
pub fn sell_to_store(runner: &mut Runner, store: u32, item: u32) -> Option<u32> {
    let mut world = SimItems::new(runner);
    world.pin_possessor(item);
    let player = world.controlled()?;
    // The screen counts the player's gold from when it opened: here, the gold now.
    let gold = world.gold(player).ok()?;
    let (_, answer, sold) = tsl_items::store::screen_sell(&mut world, store, item, gold).ok()?;
    (answer == 1).then_some(sold)
}

/// The store screen's buy button on the server's side (tsl-items' `screen_buy`
/// for the player's creature, the screen's buyer: the gold less the buy price - GetCost times MarkUp
/// plus the bonus, over 100 - is SetGold'd), then, tsl-items'
/// `store_buy_item` (alone for another buyer). The answer (1, or 0 where the buyer refuses or the
/// store's list doesn't hold the item), None where the simulation can't say.
pub fn buy_from_store(runner: &mut Runner, store: u32, item: u32, buyer: u32) -> Option<u32> {
    let mut world = SimItems::new(runner);
    world.pin_possessor(item);
    if world.controlled() == Some(buyer) {
        let gold = world.gold(buyer).ok()?;
        return tsl_items::store::screen_buy(&mut world, store, item, gold).ok().map(|(_, answer)| answer);
    }
    tsl_items::store::store_buy_item(&mut world, store, item, buyer).ok()
}

/// The stores OpenStore has opened since the last call, as (store, pc): what the client's
/// is handed, for the viewer to put the store screen up.
pub fn take_store_opens(runner: &mut Runner) -> Vec<(u32, u32)> {
    std::mem::take(&mut runner.server.client_stores)
}

/// The container windows the server has sent since the last call: (placeable, opener, has_items).
pub fn take_container_opens(runner: &mut Runner) -> Vec<(u32, u32, bool)> {
    std::mem::take(&mut runner.server.client_containers)
}

/// A line for a viewer's log (the presentation log redemption prints as `scripts: container:...`), kept as
/// dialogue_start.rs's are.
pub(crate) fn container_log(runner: &mut Runner, line: String) {
    let log = &mut runner.server.presentation.log;
    if log.len() >= crate::module_change::KEEP {
        log.remove(0);
    }
    log.push(format!("container: {line}"));
}

/// An object as a log line names it: its id and tag.
fn describe(runner: &Runner, id: u32) -> String {
    let tag = crate::dialogue::tag_of(runner, id).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
    format!("{id:#x} ({tag})")
}

/// A placeable's script in the slot named (placeable.rs SCRIPTS), "" for none.
fn placeable_script(runner: &Runner, placeable: u32, slot: &str) -> String {
    let at = tsl_world::placeable::SCRIPTS.iter().position(|s| *s == slot);
    match (runner.thing(placeable), at) {
        (Some(Thing::Placeable(p)), Some(i)) => String::from_utf8_lossy(&p.scripts[i]).into_owned(),
        _ => String::new(),
    }
}

/// `CSWSPlaceable::OpenInventory` (tsl-items' container.rs) from AIActionUseObject's open; what it did is
/// logged, with the reason when it sent no window.
pub fn open_container(runner: &mut Runner, placeable: u32, opener: u32) -> Option<tsl_items::container::Opened> {
    use tsl_items::container::{Opened, Refusal};
    let mut world = SimItems::new(runner);
    let why = tsl_items::container::refusal(&world, placeable, opener);
    let opened = tsl_items::container::open_placeable(&mut world, placeable, opener).ok();
    drop(world);
    let (p, o) = (describe(runner, placeable), describe(runner, opener));
    let line = match (opened, why) {
        (Some(Opened::Window { has_items }), _) => {
            let held = match runner.thing(placeable) {
                Some(Thing::Placeable(pl)) => pl.inventory.len(),
                _ => 0,
            };
            let on_open = placeable_script(runner, placeable, "OnOpen");
            format!(
                "OpenInventory: {p} opened by {o}: its window sent to the player ({held} items, has_items {has_items}); OnOpen ({on_open}) queued (event 0x16 from the opener)"
            )
        }
        (Some(Opened::Refused), Some(r)) => format!(
            "OpenInventory: {p} for {o} sends no window: {}",
            match r {
                Refusal::Open => "its window is up already".to_string(),
                Refusal::NoInventory => "it has no inventory".to_string(),
                Refusal::GuiBusy => format!("the in-game GUI's dialog state is {}; the closed animation plays", runner.server.dialogue.gui_state),
                Refusal::NotAPlayer => format!(
                    "the opener is not the creature the player controls ({}): GetClientObjectByObjectId finds only a player's game object; the closed animation plays",
                    describe(runner, runner.server.party.controlled_creature())
                ),
            }
        ),
        (Some(Opened::Refused), None) => format!("OpenInventory: {p} for {o} sends no window"),
        (None, _) => format!("OpenInventory: {p} for {o}: the simulation has no answer for a question it asks (nothing opened)"),
    };
    container_log(runner, line);
    opened
}

/// The container window's close (message 25/2, `HandlePlayerToServerGuiContainerMessage`):
/// `CloseInventory(opener, take_all)`. Each item that leaves the container, where it went, OnClosed and the
/// destroy of a container that dies when empty are logged.
pub fn close_container(runner: &mut Runner, placeable: u32, opener: u32, take_all: bool) -> bool {
    let was_open = runner.server.open_containers.contains(&placeable);
    let before: Vec<u32> = match runner.thing(placeable) {
        Some(Thing::Placeable(p)) => p.inventory.iter().map(|i| i.object.id.0).collect(),
        _ => Vec::new(),
    };
    let mut world = SimItems::new(runner);
    // Looting credits from a corpse/container should NOT trigger a modal Status Summary popup.
    world.suppress_credits_summary = true;
    let names: Vec<String> = before.iter().map(|&i| world.item_name(i).map(|n| String::from_utf8_lossy(&n).into_owned()).unwrap_or_default()).collect();
    // Each item's baseitems.2da ItemType, which AddItem reads first: four kinds a
    // creature counts and does not keep.
    let types: Vec<Option<u8>> = before.iter().map(|&i| world.item_base(i).ok().and_then(|b| world.base_facts(b).ok().flatten()).map(|f| f.item_type)).collect();
    // The items' (the possessor) holds the container until SetPossessor moves it: CItemRepository::RemoveItem
    // leaves it, so the SetPossessor after AddItem sees the container as the previous holder and
    // posts its OnInventoryDisturbed (0x1b). The simulation keeps no field for a loaded item: pinned here.
    for &i in &before {
        world.pin_possessor(i);
    }
    let ok = tsl_items::container::close_placeable(&mut world, placeable, opener, take_all).is_ok();
    drop(world);
    let (p, o) = (describe(runner, placeable), describe(runner, opener));
    if !was_open {
        container_log(runner, format!("CloseInventory: {p} by {o} does nothing: its window is not open"));
        return ok;
    }
    let left: Vec<u32> = match runner.thing(placeable) {
        Some(Thing::Placeable(pl)) => pl.inventory.iter().map(|i| i.object.id.0).collect(),
        _ => Vec::new(),
    };
    // CloseInventory takes them from the end of the list (ItemListGetItem(count - 1)).
    for ((id, name), kind) in before.iter().zip(&names).zip(&types).rev() {
        if left.contains(id) {
            continue;
        }
        // AddItem for a creature: credits (ItemType 0x17) go to AddGold, chemicals
        // (0x32) and components (0x33) to their counters, a pazaak
        // card (0x2a) to AddPazaakCard; the item is then deleted. Any other item joins the list or
        // merges into a stack.
        use tsl_items::item_type as t;
        let into = match *kind {
            Some(t::CREDITS) => "counted as credits",
            Some(t::CHEMICALS) => "counted into the chemicals",
            Some(t::COMPONENTS) => "counted into the components",
            Some(t::PAZAAK_CARD) => "counted as a pazaak card",
            _ if runner.server.party.items.iter().any(|i| i.object.id.0 == *id) => "moved into the party's inventory (AddItem(&item, 1, 1, 1))",
            _ => "moved and merged into a stack the party holds (AddItem's merge)",
        };
        container_log(runner, format!("CloseInventory: {p}: {id:#x} \"{name}\" {into}"));
    }
    if take_all && !left.is_empty() {
        container_log(runner, format!("CloseInventory: {p}: {} items stay in it (the opener {o} is no player's, or the move was refused)", left.len()));
    }
    let on_closed = placeable_script(runner, placeable, "OnClosed");
    let destroyed = runner.server.events.events.iter().any(|e| e.object == placeable && e.caller == placeable && e.kind == events::kind::DESTROY_OBJECT);
    container_log(
        runner,
        format!(
            "CloseInventory: {p} closed by {o} (take all {take_all}): {} items taken; OnClosed ({on_closed}) queued (event 0x17 from the opener){}",
            before.len() - left.len().min(before.len()),
            if destroyed { "; empty and DieWhenEmpty: it stops being useable and its DestroyObject is queued" } else { "" }
        ),
    );
    ok
}

/// `CSWSMessage::HandlePlayerToServerGuiContainerMessage`, minor 2: the client's close (25/2: the
/// container and the BOOL) runs `CloseInventory` with the player's game object (CSWSPlayer::GetGameObject), not
/// the creature that opened it: the creature the player controls now.
pub fn close_container_from_player(runner: &mut Runner, placeable: u32, take_all: bool) -> bool {
    let player = runner.server.party.controlled_creature();
    container_log(runner, format!("the client's close (25/2) for {}: take all {take_all}, from the player's creature {}", describe(runner, placeable), describe(runner, player)));
    close_container(runner, placeable, player, take_all)
}

/// OpenStore(oStore, oPC, nBonusMarkUp = 0, nBonusMarkDown = 0) (
/// "Stores"): tsl-items' `open_store`. Applies live Galactic Economic Superiority trade pricing
/// modifiers (e.g., `-15%` planetary store discount when Republic Stability >= 65%!).
fn open_store(runner: &mut Runner, me: u32, a: &[Value]) -> Reply {
    let delta = if runner.server.classic_vanilla_only {
        0
    } else {
        crate::phase_d::galactic_economy(runner).store_markup_delta()
    };
    let mut quiet = crate::script::Quiet;
    if delta == 0 || a.len() < 2 {
        return crate::presentation::run(runner, &mut quiet, me, 378, a);
    }
    let mut adj = a.to_vec();
    let base_up = match adj.get(2) {
        Some(Value::Int(v)) => *v,
        _ => 0,
    };
    let base_dn = match adj.get(3) {
        Some(Value::Int(v)) => *v,
        _ => 0,
    };
    if adj.len() < 3 {
        adj.push(Value::Int(base_up + delta));
    } else {
        adj[2] = Value::Int(base_up + delta);
    }
    if adj.len() < 4 {
        adj.push(Value::Int(base_dn));
    }
    crate::presentation::run(runner, &mut quiet, me, 378, &adj)
}

fn create_item_on_object(runner: &mut Runner, me: u32, a: &[Value]) -> Reply {
    const BAD: Reply = Reply::NotModelled("arguments of unexpected types");
    let Some(Value::String(resref)) = a.first() else { return BAD };
    let target = match a.get(1) {
        Some(Value::Object(o)) => *o,
        None => me,
        _ => return BAD,
    };
    let int = |i: usize, default: i32| match a.get(i) {
        Some(Value::Int(v)) => Some(*v),
        None => Some(default),
        _ => None,
    };
    let (Some(stack), Some(hide)) = (int(2, 1), int(3, 0)) else { return BAD };
    let resref: Vec<u8> = resref.chars().map(|c| c as u32 as u8).collect();
    let mut world = SimItems::new(runner);
    match tsl_items::acquire::create_item_on_object(&mut world, &resref, target, stack, hide) {
        Ok(id) => Reply::Push(vec![Value::Object(id)]),
        Err(Left) => Reply::NotModelled("CreateItemOnObject's path the simulation doesn't model (a worn item, a base item the table lacks)"),
    }
}

#[cfg(test)]
mod fix4_tests {
    use super::*;

    #[test]
    fn an_items_bits_stay_with_the_item_and_the_open_windows_go_when_the_module_is_left() {
        let Some((mut r, _)) = crate::test_world::new_game() else { return };
        let item = 0x1234;
        {
            let mut w = SimItems::new(&mut r);
            assert!(!w.item_bit(item, tsl_items::container::READ_BIT));
            w.set_item_bit(item, tsl_items::container::READ_BIT);
            assert!(w.item_bit(item, tsl_items::container::READ_BIT));
            assert!(!w.item_bit(item, 0x5d));
        }
        r.server.open_containers.insert(0x99);
        let _ = r.server.stash();
        assert!(r.server.open_containers.is_empty());
    }

    #[test]
    fn stacked_create_item_on_object_still_emits_items_received_summary_notice() {
        let Some((mut r, _)) = crate::test_world::new_game() else { return };
        let leader = r.server.party.controlled_creature();
        r.server.summary_events.clear();
        r.server.summary_received.clear();

        // First CreateItemOnObject("g_i_medeqpmnt01", leader, 1, 0): fresh or merged stack.
        let args = [Value::String("g_i_medeqpmnt01".to_string()), Value::Object(leader), Value::Int(1), Value::Int(0)];
        let first = create_item_on_object(&mut r, leader, &args);
        assert!(matches!(first, Reply::Push(ref v) if matches!(v.first(), Some(Value::Object(id)) if *id != INVALID)), "first create failed: {first:?}");
        assert!(r.server.summary_events.contains(&(7, 0)), "first create must emit RECEIVED event");
        assert!(!r.server.summary_received.is_empty(), "first create must push item name");

        // Clear notices, then grant the same stackable item a second time (merges onto existing stack!).
        r.server.summary_events.clear();
        r.server.summary_received.clear();
        let before_stack: u32 = r
            .server
            .party
            .items
            .iter()
            .filter(|i| i.object.tag.eq_ignore_ascii_case(b"g_i_medeqpmnt01"))
            .map(|i| i.stack_size)
            .sum();

        let second = create_item_on_object(&mut r, leader, &args);
        assert!(matches!(second, Reply::Push(ref v) if matches!(v.first(), Some(Value::Object(id)) if *id != INVALID)), "second stacked create failed: {second:?}");
        let after_stack: u32 = r
            .server
            .party
            .items
            .iter()
            .filter(|i| i.object.tag.eq_ignore_ascii_case(b"g_i_medeqpmnt01"))
            .map(|i| i.stack_size)
            .sum();
        assert_eq!(after_stack, before_stack + 1, "second create must stack onto existing medpac stack");
        assert_eq!(r.server.summary_events, vec![(7, 0)], "stacked quest item must still queue RECEIVED popup");
        assert_eq!(r.server.summary_received.len(), 1, "stacked quest item must still push item display name");
    }

    #[test]
    fn retail_grenn_q_reward_231_implant_34_and_givecredits_execute_cleanly_with_popups() {
        let game = std::env::var_os("TSL_GAME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" }.into());
        if !game.join("chitin.key").exists() {
            return;
        }
        let res = crate::lifecycle::base_resources(&game).expect("base resources");
        let t = tsl_world::chargen::Tables::load(|name| res.read(name, tsl_formats::ResType(2017)).ok().flatten()).expect("chargen tables");
        let mut c = tsl_world::chargen::Character::class_selection(&t, &mut tsl_world::chargen::Rand(11)).remove(4);
        c.quick(&t);
        c.set_name(b"Meetra Surik").expect("pc name");
        let defs = crate::script::definitions(&game).expect("nwscript defs");
        let mut r = Runner::new(crate::server::Server::new_game(&game, "202tel", &c.bic(&t), 0).expect("load 202tel"), defs);
        let mut obs_load = crate::script::Lenient::new(&r.scripts.defs);
        crate::load::run_load(&mut r, 0, &mut obs_load);
        let leader = r.server.party.controlled_creature();

        // Set G_PC_LEVEL = 9 (matching Telos Citadel Station / 202tel) so a_give_q_reward(231)
        // resolves a level-scaled Armor Overlay upgrade (`u_a_over_*`).
        let g_pc_level = tsl_nwscript::commands::globals::name_arg("G_PC_LEVEL").unwrap();
        assert!(r.server.globals.set(&g_pc_level, tsl_nwscript::commands::globals::Kind::Number, 9));

        // 1) Lt. Grenn E[25] (False Batu Rem info): a_give_q_reward(231)
        r.server.summary_events.clear();
        r.server.summary_received.clear();
        r.server.script_params = [231, 0, 0, 0, 0];
        r.server.script_string.clear();
        let before_overlays: usize = r
            .server
            .party
            .items
            .iter()
            .filter(|i| i.object.tag.to_ascii_lowercase().starts_with(b"u_a_over_"))
            .count();
        let mut obs = crate::script::Lenient::new(&r.scripts.defs);
        assert_eq!(r.run_script(b"a_give_q_reward", leader, &mut obs), Some(Ok(())));
        assert!(obs.answered.is_empty(), "a_give_q_reward(231) must have 0 NotModelled errors, got: {:?}", obs.answered);
        let after_overlays: usize = r
            .server
            .party
            .items
            .iter()
            .filter(|i| i.object.tag.to_ascii_lowercase().starts_with(b"u_a_over_"))
            .count();
        assert_eq!(after_overlays, before_overlays + 1, "a_give_q_reward(231) must award a u_a_over_* Armor Overlay upgrade");
        assert!(r.server.summary_events.contains(&(7, 0)), "a_give_q_reward(231) must queue RECEIVED Status Summary event");
        assert!(!r.server.summary_received.is_empty(), "a_give_q_reward(231) must populate summary_received with item name");

        // 2) a_give_q_reward(340) (implant category: 340 / 10 == 34) exercises
        //    GetAbilityModifier(ABILITY_CONSTITUTION=2, GetFirstPC()) to pick e_imp1..4!
        if let Some(Thing::Creature(pc)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(leader)) {
            pc.data.stats.abilities[4] = 14; // CON = 14 (+2 modifier)
            pc.data.stats.rules.ability_modifiers[2] = 2;
        }
        r.server.summary_events.clear();
        r.server.summary_received.clear();
        r.server.script_params = [340, 0, 0, 0, 0];
        let before_imps: usize = r
            .server
            .party
            .items
            .iter()
            .filter(|i| i.object.tag.to_ascii_lowercase().starts_with(b"e_imp"))
            .count();
        let mut obs_imp = crate::script::Lenient::new(&r.scripts.defs);
        assert_eq!(r.run_script(b"a_give_q_reward", leader, &mut obs_imp), Some(Ok(())));
        assert!(obs_imp.answered.is_empty(), "a_give_q_reward(340) / GetAbilityModifier must have 0 NotModelled errors, got: {:?}", obs_imp.answered);
        let after_imps: usize = r
            .server
            .party
            .items
            .iter()
            .filter(|i| i.object.tag.to_ascii_lowercase().starts_with(b"e_imp"))
            .count();
        assert_eq!(after_imps, before_imps + 1, "a_give_q_reward(340) must award an e_imp* implant");
        assert!(r.server.summary_events.contains(&(7, 0)), "a_give_q_reward(340) must queue RECEIVED event");

        // 3) Lt. Grenn E[171] (Batono turn-in): a_givecredits(300)
        r.server.summary_events.clear();
        let before_gold = r.server.party.table.as_ref().unwrap().credits;
        r.server.script_params = [300, 0, 0, 0, 0];
        let mut obs_cr = crate::script::Lenient::new(&r.scripts.defs);
        assert_eq!(r.run_script(b"a_givecredits", leader, &mut obs_cr), Some(Ok(())));
        assert!(obs_cr.answered.is_empty(), "a_givecredits(300) must have 0 NotModelled errors, got: {:?}", obs_cr.answered);
        assert_eq!(r.server.party.table.as_ref().unwrap().credits, before_gold + 300, "a_givecredits(300) must add 300 credits");
        assert_eq!(r.server.summary_events, vec![(1, 300)], "a_givecredits(300) must emit Credits Received (1, 300)");

        // 4) Verify retail 202grenn.dlg E[17] (Escaped Killers): Script1=a_global_set(7) and
        //    Script2=a_givecredits(200) load independent ActionParam1b=200 via tsl_dialogue::Nodes,
        //    and E[25] (False Batu Rem) calls a_give_q_reward(231) while E[171] (Batono) calls a_givecredits(300).
        let raw_dlg = r
            .server
            .resman
            .read("202grenn", tsl_formats::ResType(2029))
            .expect("read 202grenn.dlg")
            .expect("202grenn.dlg present in 202tel");
        let file = tsl_world::gff::File::new(&raw_dlg).expect("gff 202grenn.dlg");
        let dlg = tsl_dialogue::model::Dlg::load(
            &file,
            &tsl_dialogue::res_from_text(b"202grenn"),
            true,
            &mut tsl_dialogue::NoAlienVoice,
        );
        use tsl_dialogue::flow::{NodeAt, Nodes};
        use tsl_dialogue::model::Which;
        let res_str = |r: [u8; 16]| {
            let end = r.iter().position(|&b| b == 0).unwrap_or(16);
            String::from_utf8_lossy(&r[..end]).to_ascii_lowercase()
        };
        assert_eq!(res_str(dlg.node_script(NodeAt::Entry(25), Which::Active)), "a_give_q_reward");
        assert_eq!(dlg.node_params(NodeAt::Entry(25), Which::Active).ints[0], 231);
        assert_eq!(res_str(dlg.node_script(NodeAt::Entry(171), Which::Active)), "a_givecredits");
        assert_eq!(dlg.node_params(NodeAt::Entry(171), Which::Active).ints[0], 300);
        assert_eq!(res_str(dlg.node_script(NodeAt::Entry(17), Which::Active)), "a_global_set");
        assert_eq!(dlg.node_params(NodeAt::Entry(17), Which::Active).ints[0], 7);
        assert_eq!(res_str(dlg.node_script(NodeAt::Entry(17), Which::Active2)), "a_givecredits");
        assert_eq!(dlg.node_params(NodeAt::Entry(17), Which::Active2).ints[0], 200);
    }
}
