use std::collections::HashMap;

use crate::acquire::*;
use crate::*;

/// A repository, by who holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Repo {
    Creature(u32),
    Party,
    Placeable(u32),
    Store(u32),
    Bag(u32),
}

#[derive(Clone, Debug, Default)]
struct It {
    /// GetCost's result, and the plot flag (GetCost 0).
    cost: u32,
    plot: bool,
    tag: Vec<u8>,
    base: u32,
    stack: i32,
    flags: u32,
    texture: u8,
    possessor: u32,
    name: Vec<u8>,
    /// What CompareItem looks at in this world: items with the same key stack.
    key: u32,
}

#[derive(Clone, Debug)]
struct R {
    holder: u32,
    sorted: bool,
    ids: Vec<u32>,
    new_count: u32,
}

#[derive(Default)]
struct Mock {
    kinds: HashMap<u32, Kind>,
    items: HashMap<u32, It>,
    repos: HashMap<String, R>,
    next_id: u32,
    /// resref -> (base, key, name)
    templates: HashMap<Vec<u8>, (u32, u32, Vec<u8>)>,
    /// base -> facts
    bases: HashMap<u32, BaseFacts>,
    party: Vec<u32>,
    player_characters: Vec<u32>,
    host: Option<u32>,
    die_when_empty: Vec<u32>,
    events: Vec<(u32, u32, u16, Option<i32>, Vec<u32>)>,
    feedback: Vec<(u32, u32, u32)>,
    gold: HashMap<u32, i32>,
    chemicals: HashMap<u32, i32>,
    destroyed_on_client: Vec<(u32, u32)>,
    deleted: Vec<u32>,
    notified: Vec<u32>,
    removed_from_area: Vec<u32>,
    worn: Vec<(u32, u32)>,
    /// OpenStore's bonuses, by store.
    bonuses: HashMap<u32, (i32, i32)>,
    /// Creatures that are a player's own (GetClientObjectByObjectId).
    players: Vec<u32>,
    store_opened: Vec<(u32, u32)>,
    open_inventories: Vec<u32>,
    unuseable: Vec<u32>,
    containers_sent: Vec<(u32, u32, bool)>,
    gui_is_busy: bool,
    /// The placeables' SetAnimation calls, the DestroyObject events, the items' bits, the
    /// datapads shown, the transfer lockers (tagged "lockertsfinv").
    placeable_animations: Vec<(u32, u32)>,
    destroys: Vec<(u32, u32)>,
    item_bits: Vec<(u32, u32)>,
    datapads_shown: Vec<u32>,
    transfer_lockers: Vec<u32>,
    /// The in-game menu's equip screen shows a party member.
    menu_shows_member: bool,
    /// Container items with a repository of their own.
    bags: Vec<u32>,
    /// Creatures with a CSWInventory: their 20 ids.
    inventories: HashMap<u32, [u32; 20]>,
    /// What the equip and party functions called that this world only records.
    calls: Vec<String>,
    /// CanEquipItem's answers by (creature, item): the code and the slot it leaves; else the
    /// base item's EquipableSlots decide (1, or 2 for an occupied slot).
    can_equip: HashMap<(u32, u32), (u8, u32)>,
    worn_weight: HashMap<u32, i32>,
    armor_ac: HashMap<u32, u8>,
    last_instant: HashMap<(u32, bool), u32>,
    appearance: HashMap<u32, u16>,
    alignment: HashMap<u32, i16>,
    creature_tags: HashMap<u32, Vec<u8>>,
    cells: HashMap<(u16, String), Vec<u8>>,
    tutorial: Option<u32>,
    hint: Option<u32>,
    areas: HashMap<u32, u32>,
    clients: HashMap<u32, u32>,
    combat_modes: HashMap<u32, u8>,
    stealth: HashMap<u32, u8>,
    body_variations: HashMap<u32, u8>,
    own_counters: HashMap<u32, [i32; 3]>,
    party_counters: [i32; 3],
    party_made: bool,
    /// The stores' prices.
    marks: HashMap<u32, StoreMarks>,
    /// Every write, game call, event and message, in the order the standalone code made them
    /// (order_tests.rs compares it with the order the executable makes them in).
    order: Vec<String>,
    /// The items' passive property lists (upgrade tests).
    props: HashMap<u32, Vec<RawProperty>>,
    /// The bag windows sent (object_tests.rs): opener, bag, has items.
    bags_sent: Vec<(u32, u32, bool)>,
    /// The players' game objects by opener, and the players' open containers.
    game_objects: HashMap<u32, u32>,
    open_lists: Vec<(u32, u32)>,
}

fn key(repo: Repo) -> String {
    format!("{repo:?}")
}

impl Mock {
    /// One step for `order`.
    fn did(&mut self, what: String) {
        self.order.push(what);
    }

    fn new() -> Mock {
        Mock { next_id: 0x100, ..Mock::default() }
    }

    fn creature(&mut self, id: u32) {
        self.kinds.insert(id, Kind::Creature);
        self.repos.insert(key(Repo::Creature(id)), R { holder: id, sorted: false, ids: Vec::new(), new_count: 0 });
    }

    fn placeable(&mut self, id: u32) {
        self.kinds.insert(id, Kind::Placeable);
        self.repos.insert(key(Repo::Placeable(id)), R { holder: id, sorted: false, ids: Vec::new(), new_count: 0 });
    }

    fn store(&mut self, id: u32) {
        self.kinds.insert(id, Kind::Store);
        self.repos.insert(key(Repo::Store(id)), R { holder: id, sorted: false, ids: Vec::new(), new_count: 0 });
    }

    /// An item already in a store's list (placed as LoadStore leaves it), at the end: its tag,
    /// cost, base item, stack and flags; the possessor is the store.
    fn stock(&mut self, store: u32, tag: &str, cost: u32, base: u32, stack: i32, flags: u32) -> u32 {
        let id = self.construct_item().unwrap();
        let it = self.items.get_mut(&id).unwrap();
        it.tag = tag.as_bytes().to_vec();
        it.cost = cost;
        it.base = base;
        it.key = base;
        it.stack = stack;
        it.flags |= flags;
        it.possessor = store;
        self.repos.get_mut(&key(Repo::Store(store))).unwrap().ids.push(id);
        id
    }

    fn base(&mut self, base: u32, item_type: u8, stacking: u16) {
        self.bases.insert(base, BaseFacts { item_type, stacking, container: 0, equipable_slots: 0, weapon_type: 0, ranged: 0, base_ac: 0 });
    }

    fn template(&mut self, resref: &str, base: u32, name: &str) {
        self.templates.insert(resref.as_bytes().to_vec(), (base, base, name.as_bytes().to_vec()));
    }

    fn make_party_repo(&mut self, player: u32) {
        self.repos.insert(key(Repo::Party), R { holder: player, sorted: true, ids: Vec::new(), new_count: 0 });
    }

    /// A container item (base item 6: Container 1) on a creature, with an empty repository.
    fn bag_on(&mut self, creature: u32) -> u32 {
        self.bases.insert(6, BaseFacts { item_type: 0, stacking: 1, container: 1, equipable_slots: 0, weapon_type: 0, ranged: 0, base_ac: 0 });
        let id = self.construct_item().unwrap();
        let it = self.items.get_mut(&id).unwrap();
        it.base = 6;
        it.key = 6;
        it.possessor = creature;
        self.repos.get_mut(&key(Repo::Creature(creature))).unwrap().ids.insert(0, id);
        self.bags.push(id);
        self.repos.insert(key(Repo::Bag(id)), R { holder: id, sorted: false, ids: Vec::new(), new_count: 0 });
        id
    }

    fn ids(&self, repo: Repo) -> Vec<u32> {
        self.repos[&key(repo)].ids.clone()
    }

    fn live(&self, id: u32) -> bool {
        self.items.contains_key(&id)
    }
}

impl World for Mock {
    type Repo = Repo;

    fn kind(&self, id: u32) -> Option<Kind> {
        if self.items.contains_key(&id) {
            return Some(Kind::Item);
        }
        self.kinds.get(&id).copied()
    }
    fn module_id(&self) -> u32 {
        0
    }
    fn host_player_object(&self) -> Option<u32> {
        self.host
    }
    fn is_party_member(&self, creature: u32) -> bool {
        self.party.contains(&creature)
    }
    fn is_player_character(&self, creature: u32) -> bool {
        self.player_characters.contains(&creature)
    }
    fn gui_party_inventory(&self) -> bool {
        self.menu_shows_member
    }
    fn add_gold(&mut self, creature: u32, amount: i32) -> Answer<()> {
        *self.gold.entry(creature).or_default() += amount;
        Ok(())
    }
    fn add_chemicals(&mut self, creature: u32, amount: i32) -> Answer<()> {
        *self.chemicals.entry(creature).or_default() += amount;
        Ok(())
    }
    fn add_components(&mut self, _: u32, _: i32) -> Answer<()> {
        Ok(())
    }
    fn add_pazaak_card(&mut self, _: u32, _: u32) -> Answer<()> {
        Err(Left)
    }
    fn die_when_empty(&self, placeable: u32) -> bool {
        self.die_when_empty.contains(&placeable)
    }
    fn item_exists(&self, item: u32) -> bool {
        self.items.contains_key(&item)
    }
    fn construct_item(&mut self) -> Answer<u32> {
        let id = self.next_id;
        self.next_id += 1;
        self.items.insert(id, It { stack: 1, flags: flags::DROPABLE | flags::PICKPOCKETABLE, possessor: INVALID, ..It::default() });
        self.did(format!("new item {id:#x}"));
        Ok(id)
    }
    fn load_template(&mut self, item: u32, resref: &[u8]) -> Answer<bool> {
        self.did(format!("template {item:#x} {}", String::from_utf8_lossy(resref)));
        let Some((base, key, name)) = self.templates.get(resref).cloned() else { return Ok(false) };
        let it = self.items.get_mut(&item).unwrap();
        it.base = base;
        it.key = key;
        it.name = name;
        it.tag = resref.to_vec();
        it.cost = 100 * base;
        Ok(true)
    }
    fn delete_item(&mut self, item: u32) {
        self.did(format!("delete {item:#x}"));
        self.items.remove(&item);
        self.deleted.push(item);
    }
    fn item_base(&self, item: u32) -> Answer<u32> {
        Ok(self.items[&item].base)
    }
    fn base_facts(&self, base: u32) -> Answer<Option<BaseFacts>> {
        Ok(self.bases.get(&base).copied())
    }
    fn item_stack(&self, item: u32) -> i32 {
        self.items[&item].stack
    }
    fn set_item_stack(&mut self, item: u32, stack: u32) {
        self.did(format!("stack {item:#x} {stack}"));
        self.items.get_mut(&item).unwrap().stack = stack as i32;
    }
    fn item_flags(&self, item: u32) -> u32 {
        self.items[&item].flags
    }
    fn set_item_flags(&mut self, item: u32, flags: u32) {
        self.did(format!("flags {item:#x} {flags:#x}"));
        self.items.get_mut(&item).unwrap().flags = flags;
    }
    fn item_model_variation(&self, item: u32) -> u8 {
        self.items[&item].texture
    }
    fn item_possessor(&self, item: u32) -> u32 {
        self.items.get(&item).map_or(INVALID, |i| i.possessor)
    }
    fn set_item_possessor(&mut self, item: u32, possessor: u32) {
        self.did(format!("possessor {item:#x} {possessor:#x}"));
        self.items.get_mut(&item).unwrap().possessor = possessor;
    }
    fn item_name(&mut self, item: u32) -> Answer<Vec<u8>> {
        Ok(self.items[&item].name.clone())
    }
    fn merge_item(&mut self, existing: u32, new: u32) -> Answer<bool> {
        let (a, b) = (self.items[&existing].clone(), self.items[&new].clone());
        if a.key != b.key || a.name != b.name {
            return Ok(false);
        }
        let limit = self.bases[&a.base].stacking as i32;
        if a.stack + b.stack > limit {
            self.items.get_mut(&existing).unwrap().stack = limit;
            self.items.get_mut(&new).unwrap().stack = a.stack + b.stack - limit;
            Ok(false)
        } else {
            self.items.get_mut(&existing).unwrap().stack = a.stack + b.stack;
            Ok(true)
        }
    }
    fn remove_from_area(&mut self, item: u32) {
        self.did(format!("out of its area {item:#x}"));
        self.removed_from_area.push(item);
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
        Ok(self.bags.contains(&bag).then_some(Repo::Bag(bag)))
    }
    fn repo_holder(&self, repo: Repo) -> Answer<u32> {
        Ok(self.repos[&key(repo)].holder)
    }
    fn repo_sorted(&self, repo: Repo) -> Answer<bool> {
        Ok(self.repos[&key(repo)].sorted)
    }
    fn repo_ids(&self, repo: Repo) -> Answer<Vec<u32>> {
        Ok(self.ids(repo))
    }
    fn repo_insert(&mut self, repo: Repo, at: Option<usize>, item: u32) {
        self.did(format!("insert {repo:?} {at:?} {item:#x}"));
        let r = self.repos.get_mut(&key(repo)).unwrap();
        match at {
            Some(i) => r.ids.insert(i, item),
            None => r.ids.push(item),
        }
    }
    fn repo_new_count_up(&mut self, repo: Repo) {
        self.did(format!("new count up {repo:?}"));
        self.repos.get_mut(&key(repo)).unwrap().new_count += 1;
    }
    fn repo_new_count_down(&mut self, repo: Repo) {
        self.did(format!("new count down {repo:?}"));
        self.repos.get_mut(&key(repo)).unwrap().new_count -= 1;
    }
    fn repo_remove_at(&mut self, repo: Repo, index: usize) {
        self.did(format!("take {repo:?} {index}"));
        self.repos.get_mut(&key(repo)).unwrap().ids.remove(index);
    }
    fn item_equipped(&self, creature: u32, item: u32) -> Answer<bool> {
        Ok(self.worn.contains(&(creature, item)) || self.inventories.get(&creature).is_some_and(|s| s.contains(&item)))
    }
    fn placeable_has_inventory(&self, _: u32) -> bool {
        true
    }
    fn post_event(&mut self, caller: u32, target: u32, kind: u16, integer: Option<i32>, objects: &[u32]) {
        self.did(format!("event {kind:#x} {caller:#x} -> {target:#x} {integer:?} {objects:x?}"));
        self.events.push((caller, target, kind, integer, objects.to_vec()));
    }
    fn feedback(&mut self, creature: u32, message: u32, item: u32) {
        self.did(format!("feedback {creature} {message:#x} {item:#x}"));
        self.feedback.push((creature, message, item));
    }
    fn client_destroy_item(&mut self, holder: u32, item: u32) {
        self.destroyed_on_client.push((holder, item));
    }
    fn notify_received(&mut self, creature: u32) {
        self.notified.push(creature);
    }
    fn store_repo(&self, store: u32) -> Answer<Repo> {
        Ok(Repo::Store(store))
    }
    fn item_cost(&self, item: u32) -> Answer<u32> {
        Ok(self.items[&item].cost)
    }
    fn item_plot(&self, item: u32) -> bool {
        self.items[&item].plot
    }
    fn compare_item(&mut self, existing: u32, other: u32) -> Answer<bool> {
        let (a, b) = (&self.items[&existing], &self.items[&other]);
        Ok(a.key == b.key && a.name == b.name && a.base == b.base)
    }
    fn repo_find_tag(&self, repo: Repo, item: u32) -> Answer<Option<u32>> {
        let tag = &self.items[&item].tag;
        Ok(self.ids(repo).into_iter().find(|i| self.items.get(i).is_some_and(|it| it.tag == *tag)))
    }
    fn copy_item(&mut self, new: u32, src: u32) -> Answer<bool> {
        let s = self.items[&src].clone();
        let n = self.items.get_mut(&new).unwrap();
        n.base = s.base;
        n.key = s.key;
        n.name = s.name;
        n.tag = s.tag;
        n.cost = s.cost;
        n.possessor = s.possessor;
        n.stack = s.stack;
        n.flags = n.flags & !(flags::INFINITE | flags::IDENTIFIED) | s.flags & (flags::INFINITE | flags::IDENTIFIED);
        Ok(true)
    }
    fn set_store_bonuses(&mut self, store: u32, mark_up: i32, mark_down: i32) {
        self.bonuses.insert(store, (mark_up, mark_down));
    }
    fn is_player_object(&self, creature: u32) -> bool {
        self.players.contains(&creature)
    }
    fn client_open_store(&mut self, store: u32, pc: u32) {
        self.store_opened.push((store, pc));
    }
    fn placeable_inventory_open(&self, p: u32) -> bool {
        self.open_inventories.contains(&p)
    }
    fn set_placeable_inventory_open(&mut self, p: u32, open: bool) {
        self.open_inventories.retain(|&x| x != p);
        if open {
            self.open_inventories.push(p);
        }
    }
    fn set_placeable_useable(&mut self, p: u32, useable: bool) {
        if !useable {
            self.unuseable.push(p);
        }
    }
    fn opener_is_player(&self, o: u32) -> bool {
        self.players.contains(&o)
    }
    fn gui_busy(&self) -> bool {
        self.gui_is_busy
    }
    fn client_open_bag(&mut self, opener: u32, bag: u32, has: bool) {
        self.bags_sent.push((opener, bag, has));
    }
    fn player_game_object(&self, opener: u32) -> Option<u32> {
        self.game_objects.get(&opener).copied()
    }
    fn open_containers(&self) -> Vec<(u32, u32)> {
        self.open_lists.clone()
    }
    fn client_open_container(&mut self, p: u32, o: u32, has: bool) {
        self.containers_sent.push((p, o, has));
    }
    fn set_placeable_animation(&mut self, p: u32, animation: u32) {
        self.placeable_animations.push((p, animation));
    }
    fn post_destroy(&mut self, caller: u32, target: u32) {
        self.destroys.push((caller, target));
    }
    fn is_transfer_locker(&self, p: u32) -> bool {
        self.transfer_lockers.contains(&p)
    }
    fn item_bit(&self, item: u32, bit: u32) -> bool {
        self.item_bits.contains(&(item, bit))
    }
    fn set_item_bit(&mut self, item: u32, bit: u32) {
        if !self.item_bits.contains(&(item, bit)) {
            self.item_bits.push((item, bit));
        }
    }
    fn datapad_message(&mut self, item: u32) {
        self.datapads_shown.push(item);
    }

    // --- equipping, body bags, the party's inventory ----------------------------------------

    fn slot_id(&self, creature: u32, index: usize) -> Answer<u32> {
        Ok(self.inventories.get(&creature).ok_or(Left)?[index])
    }
    fn set_slot_id(&mut self, creature: u32, index: usize, id: u32) {
        self.did(format!("slot {creature} {:#x} = {id:#x}", crate::slot::mask(index)));
        self.inventories.get_mut(&creature).unwrap()[index] = id;
    }
    fn can_equip_item(&mut self, creature: u32, item: u32, slot: &mut u32) -> Answer<u8> {
        if let Some(&(code, now)) = self.can_equip.get(&(creature, item)) {
            *slot = now;
            return Ok(code);
        }
        let fits = self.bases.get(&self.items[&item].base).is_some_and(|b| b.equipable_slots & *slot != 0);
        let occupied = crate::slot::index(*slot).is_some_and(|i| self.inventories[&creature][i] != INVALID);
        Ok(match (fits, occupied) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        })
    }
    fn apply_item_properties(&mut self, item: u32, creature: u32, slot: u32, loading: u32) {
        self.did(format!("ApplyItemProperties {item:#x} {creature} {slot:#x} {loading}"));
        self.calls.push(format!("apply {item:#x} {creature} {slot:#x} {loading}"));
    }
    fn remove_item_properties(&mut self, item: u32, creature: u32, slot: u32) {
        self.did(format!("RemoveItemProperties {item:#x} {creature} {slot:#x}"));
        self.calls.push(format!("remove {item:#x} {creature} {slot:#x}"));
    }
    fn item_weight(&self, item: u32) -> Answer<i32> {
        Ok(5 * self.items[&item].stack)
    }
    fn worn_weight(&self, creature: u32) -> i32 {
        self.worn_weight.get(&creature).copied().unwrap_or(0)
    }
    fn set_worn_weight(&mut self, creature: u32, weight: i32) {
        self.did(format!("worn weight {creature} = {weight}"));
        self.worn_weight.insert(creature, weight);
    }
    fn mark_unequipped(&mut self, creature: u32) {
        self.did(format!("{creature} = 1"));
        self.calls.push(format!("unequipped flag {creature}"));
    }
    fn set_armor_base_ac(&mut self, creature: u32, ac: u8) {
        self.did(format!("armour AC {creature} = {ac}"));
        self.armor_ac.insert(creature, ac);
    }
    fn update_combat_information(&mut self, creature: u32) {
        self.did(format!("UpdateCombatInformation {creature}"));
        self.calls.push(format!("combat information {creature}"));
    }
    fn set_combat_state(&mut self, creature: u32, a: u32, b: u32, c: u32) {
        self.did(format!("SetCombatState {creature} {a} {b} {c}"));
        self.calls.push(format!("combat state {creature} {a} {b} {c}"));
    }
    fn combat_mode(&self, creature: u32) -> u8 {
        self.combat_modes.get(&creature).copied().unwrap_or(0)
    }
    fn set_combat_mode(&mut self, creature: u32, mode: u8, flag: u32) {
        self.did(format!("SetCombatMode {creature} {mode} {flag}"));
        self.calls.push(format!("combat mode {creature} {mode} {flag}"));
    }
    fn stealth_mode(&self, creature: u32) -> u8 {
        self.stealth.get(&creature).copied().unwrap_or(0)
    }
    fn toggle_stealth(&mut self, creature: u32) {
        self.did(format!("stealth toggle {creature}"));
        self.calls.push(format!("stealth {creature}"));
    }
    fn set_last_instant_equip(&mut self, creature: u32, left: bool, value: u32) {
        self.did(format!("last instant {creature} {} = {value}", if left { "left" } else { "right" }));
        self.last_instant.insert((creature, left), value);
    }
    fn tag(&self, id: u32) -> Vec<u8> {
        match self.items.get(&id) {
            Some(i) => i.tag.clone(),
            None => self.creature_tags.get(&id).cloned().unwrap_or_default(),
        }
    }
    fn appearance(&self, creature: u32) -> u16 {
        self.appearance.get(&creature).copied().unwrap_or(0)
    }
    fn alignment(&self, creature: u32) -> i16 {
        self.alignment.get(&creature).copied().unwrap_or(50)
    }
    fn appearance_cell(&self, row: u16, column: &str) -> Answer<Option<Vec<u8>>> {
        Ok(self.cells.get(&(row, column.to_string())).cloned())
    }
    fn change_appearance(&mut self, creature: u32, appearance: u16) {
        self.did(format!("{creature} {appearance:#x}"));
        self.calls.push(format!("appearance {creature} {appearance:#x}"));
        self.appearance.insert(creature, appearance);
    }
    fn item_body_variation(&self, item: u32) -> u8 {
        self.body_variations.get(&item).copied().unwrap_or(0)
    }
    fn tutorial_flags(&self) -> Option<u32> {
        self.tutorial
    }
    fn set_tutorial_hint(&mut self, hint: u32) {
        self.did(format!("tutorial hint = {hint:#x}"));
        self.hint = Some(hint);
    }
    fn area_of(&self, id: u32) -> Option<u32> {
        self.areas.get(&id).copied()
    }
    fn client_of(&self, creature: u32) -> Option<u32> {
        self.clients.get(&creature).copied()
    }
    fn player_creature(&self) -> Option<u32> {
        self.host
    }
    fn send_equip_cancel(&mut self, player: u32, item: u32, slot: u32) {
        self.did(format!("EquipCancel {player:#x} {item:#x} {slot:#x}"));
        self.calls.push(format!("equip cancel {player:#x} {item:#x} {slot:#x}"));
    }
    fn send_unequip_cancel(&mut self, player: u32, item: u32) {
        self.did(format!("UnequipCancel {player:#x} {item:#x}"));
        self.calls.push(format!("unequip cancel {player:#x} {item:#x}"));
    }
    fn send_unequipped(&mut self, player: u32, item: u32, instant: u32, last: u32) {
        self.did(format!("{player:#x} {item:#x} {instant} {last}"));
        self.calls.push(format!("unequipped {player:#x} {item:#x} {instant} {last}"));
    }
    fn clear_client_hands(&mut self, creature: u32, second: bool) {
        self.did(format!("client hands {creature} {second}"));
        self.calls.push(format!("client hands {creature} {second}"));
    }
    fn client_party_member(&self, id: u32) -> bool {
        self.party.contains(&id)
    }
    fn party_available(&self, id: u32) -> bool {
        self.party.contains(&id)
    }
    fn has_inventory(&self, creature: u32) -> Answer<bool> {
        Ok(self.inventories.contains_key(&creature))
    }
    fn drop_at_feet(&mut self, creature: u32, item: u32) {
        self.did(format!("AddToArea at {creature}'s feet {item:#x}"));
        self.calls.push(format!("drop {creature} {item:#x}"));
    }
    fn drop_at_position(&mut self, creature: u32, item: u32) {
        self.did(format!("AddToArea at {creature}'s position {item:#x}"));
        self.calls.push(format!("drop at {creature} {item:#x}"));
    }
    fn item_properties(&self, item: u32) -> Answer<Vec<RawProperty>> {
        Ok(self.props.get(&item).cloned().unwrap_or_default())
    }
    fn set_item_properties(&mut self, item: u32, props: Vec<RawProperty>) {
        self.did(format!("properties {item:#x} {}", props.len()));
        self.props.insert(item, props);
    }
    fn gold(&self, creature: u32) -> Answer<i32> {
        Ok(self.gold.get(&creature).copied().unwrap_or(0))
    }
    fn set_gold(&mut self, creature: u32, amount: i32) -> Answer<()> {
        self.did(format!("SetGold {creature} {amount}"));
        self.gold.insert(creature, amount);
        Ok(())
    }
    fn own_counters(&self, creature: u32) -> Answer<[i32; 3]> {
        Ok(self.own_counters.get(&creature).copied().unwrap_or_default())
    }
    fn add_party_counters(&mut self, amounts: [i32; 3]) {
        self.did(format!("party counters += {amounts:?}"));
        for (c, a) in self.party_counters.iter_mut().zip(amounts) {
            *c += a;
        }
    }
    fn set_in_party(&mut self, creature: u32, flag: u32) {
        self.did(format!("SetInParty {creature} {flag} 0"));
        self.calls.push(format!("in party {creature} {flag}"));
        self.party.retain(|&c| c != creature);
        if flag != 0 {
            self.party.push(creature);
        }
    }
    fn party_flag(&self, creature: u32) -> u32 {
        self.party.contains(&creature) as u32
    }
    fn has_party_repo(&self) -> bool {
        self.repos.contains_key(&key(Repo::Party))
    }
    fn make_party_repo(&mut self) -> Answer<()> {
        let player = self.host.ok_or(Left)?;
        Mock::make_party_repo(self, player);
        Ok(())
    }
    fn repo_clear(&mut self, repo: Repo) {
        self.did(format!("{repo:?}"));
        let r = self.repos.get_mut(&key(repo)).unwrap();
        r.ids.clear();
        r.new_count = 0;
    }
    fn set_repo_holder(&mut self, repo: Repo, holder: u32) {
        self.did(format!("holder {repo:?} = {holder:#x}"));
        self.repos.get_mut(&key(repo)).unwrap().holder = holder;
    }
    fn clear_party_made(&mut self) {
        self.did("party made = 0".to_string());
        self.party_made = false;
    }
    fn store_marks(&self, store: u32) -> Answer<StoreMarks> {
        self.marks.get(&store).copied().ok_or(Left)
    }
}

/// A world with a creature (id 4), a placeable (id 9), and the base items 1 (a weapon: one
/// to a stack), 2 (a stackable 99), 3 (credits), 4 (chemicals), 5 (a sorting rival of 2).
fn world() -> Mock {
    let mut w = Mock::new();
    w.creature(4);
    w.placeable(9);
    w.kinds.insert(7, Kind::Other);
    w.base(1, 0, 1);
    w.base(2, 0, 99);
    w.base(3, item_type::CREDITS, 15000);
    w.base(4, item_type::CHEMICALS, 15000);
    w.base(5, 0, 99);
    w.template("blaster", 1, "Blaster");
    w.template("medpac", 2, "Medpac");
    w.template("credits", 3, "Credits");
    w.template("chem", 4, "Chemicals");
    w.template("zap", 5, "Zap");
    w
}

#[test]
fn a_new_item_goes_to_the_front_of_a_creatures_list() {
    let mut w = world();
    let a = create_item_on_object(&mut w, b"blaster", 4, 1, 0).unwrap();
    let b = create_item_on_object(&mut w, b"medpac", 4, 1, 0).unwrap();
    assert_eq!((a, b), (0x100, 0x101));
    assert_eq!(w.ids(Repo::Creature(4)), [0x101, 0x100], "AddItem inserts at index 0");
    let i = &w.items[&0x100];
    assert_eq!(i.possessor, 4);
    assert_eq!(i.flags & flags::NEW, flags::NEW, "a new item");
    assert_eq!(w.repos[&key(Repo::Creature(4))].new_count, 2);
    // The module is told once per item: (item, creature), from the item.
    assert_eq!(w.events, [(0x100, 0, event::ACQUIRE, None, vec![0x100, 4]), (0x101, 0, event::ACQUIRE, None, vec![0x101, 4])]);
    // A creature that isn't the player's own gets feedback but no flags; the feedback goes to
    // the creature.
    assert_eq!(w.feedback, [(4, message::ITEM_ACQUIRED, 0x100), (4, message::ITEM_ACQUIRED, 0x101)]);
    assert!(w.notified.is_empty(), "not a party member");
}

#[test]
fn stacks_merge_and_the_answer_is_the_stack() {
    let mut w = world();
    let first = create_item_on_object(&mut w, b"medpac", 4, 10, 0).unwrap();
    let second = create_item_on_object(&mut w, b"medpac", 4, 5, 0).unwrap();
    assert_eq!(first, 0x100);
    assert_eq!(second, 0x100, "the stack it merged into");
    assert_eq!(w.items[&0x100].stack, 15);
    assert!(!w.live(0x101), "the new item was deleted: its id stays used");
    assert_eq!(w.next_id, 0x102);
    assert_eq!(w.ids(Repo::Creature(4)), [0x100]);
    assert_eq!(w.destroyed_on_client, [(4, 0x101)]);
    // The merge posts the acquire event (SetPossessor's same-possessor branch) from AddItem,
    // and AcquireItem's own SetPossessor posts it again.
    let acquires = w.events.iter().filter(|e| e.2 == event::ACQUIRE).count();
    assert_eq!(acquires, 1 + 2);
    // The new count went up for the first item and for the merge (AddItem's `new`).
    assert_eq!(w.repos[&key(Repo::Creature(4))].new_count, 2);
}

#[test]
fn a_stack_over_the_limit_keeps_the_rest_in_a_new_item() {
    let mut w = world();
    create_item_on_object(&mut w, b"medpac", 4, 90, 0).unwrap();
    let rest = create_item_on_object(&mut w, b"medpac", 4, 20, 0).unwrap();
    assert_eq!(w.items[&0x100].stack, 99);
    assert_eq!(rest, 0x101);
    assert_eq!(w.items[&0x101].stack, 11);
    assert_eq!(w.ids(Repo::Creature(4)), [0x101, 0x100]);
}

#[test]
fn the_stack_is_capped_by_the_base_item() {
    let mut w = world();
    let id = create_item_on_object(&mut w, b"medpac", 9, 500, 0).unwrap();
    assert_eq!(w.items[&id].stack, 99);
    let id = create_item_on_object(&mut w, b"blaster", 9, 7, 0).unwrap();
    assert_eq!(w.items[&id].stack, 1);
    // A stack of 0 (or less) deletes the item: OBJECT_INVALID, its id used.
    let before = w.next_id;
    assert_eq!(create_item_on_object(&mut w, b"blaster", 9, 0, 0).unwrap(), INVALID);
    assert_eq!(w.next_id, before + 1);
    assert_eq!(create_item_on_object(&mut w, b"blaster", 9, -3, 0).unwrap(), INVALID);
}

#[test]
fn credits_and_chemicals_are_counted_by_a_creature() {
    let mut w = world();
    let a = create_item_on_object(&mut w, b"credits", 4, 194, 0).unwrap();
    let b = create_item_on_object(&mut w, b"chem", 4, 41, 0).unwrap();
    let c = create_item_on_object(&mut w, b"blaster", 4, 1, 0).unwrap();
    assert_eq!((a, b), (INVALID, INVALID));
    assert_eq!(c, 0x102, "the counted items used ids 0x100 and 0x101");
    assert_eq!((w.gold[&4], w.chemicals[&4]), (194, 41));
    assert_eq!(w.deleted, [0x100, 0x101]);
    assert_eq!(w.ids(Repo::Creature(4)), [0x102]);
    // No acquire event for what was counted.
    assert_eq!(w.events.len(), 1);
}

#[test]
fn a_placeable_keeps_credits_as_an_item_and_sends_no_event() {
    let mut w = world();
    let id = create_item_on_object(&mut w, b"credits", 9, 194, 0).unwrap();
    assert_eq!(id, 0x100);
    assert_eq!(w.items[&id].stack, 194);
    assert_eq!(w.items[&id].possessor, 9);
    assert_eq!(w.ids(Repo::Placeable(9)), [0x100]);
    assert!(w.events.is_empty() && w.feedback.is_empty(), "a new item in a placeable has no previous holder");
    assert_eq!(w.removed_from_area, [0x100]);
    // The same item again: the credits stack.
    let again = create_item_on_object(&mut w, b"credits", 9, 6, 0).unwrap();
    assert_eq!(again, 0x100);
    assert_eq!(w.items[&0x100].stack, 200);
}

#[test]
fn no_target_no_id_and_a_missing_template_an_id() {
    let mut w = world();
    assert_eq!(create_item_on_object(&mut w, b"blaster", 0x55, 1, 0).unwrap(), INVALID);
    assert_eq!(w.next_id, 0x100, "no target: nothing made");
    assert_eq!(create_item_on_object(&mut w, b"nothing", 4, 1, 0).unwrap(), INVALID);
    assert_eq!(w.next_id, 0x101, "the constructor took an id before the template failed");
    assert_eq!(w.deleted, [0x100]);
    // A target that isn't a creature, placeable or store: made and deleted.
    assert_eq!(create_item_on_object(&mut w, b"blaster", 7, 1, 0).unwrap(), INVALID);
    assert_eq!((w.next_id, w.deleted.clone()), (0x102, vec![0x100, 0x101]));
}

#[test]
fn a_party_member_acquires_into_the_sorted_party_repository() {
    let mut w = world();
    // The player (7ffffff0), a member (4), the party's repository held by the player.
    w.creature(0x7fff_fff0);
    w.party = vec![0x7fff_fff0, 4];
    w.player_characters = vec![0x7fff_fff0];
    w.host = Some(0x7fff_fff0);
    w.make_party_repo(0x7fff_fff0);
    // medpac (base 2, "Medpac"), zap (base 5, "Zap"), blaster (base 1, "Blaster").
    let medpac = create_item_on_object(&mut w, b"medpac", 4, 3, 0).unwrap();
    let zap = create_item_on_object(&mut w, b"zap", 4, 1, 0).unwrap();
    let blaster = create_item_on_object(&mut w, b"blaster", 4, 1, 0).unwrap();
    assert_eq!(w.ids(Repo::Party), [blaster, medpac, zap], "by base item id");
    assert!(w.ids(Repo::Creature(4)).is_empty(), "the member's own repository is unused");
    // The same base item sorts by name: "Aaa" before "Medpac".
    w.templates.insert(b"aaa".to_vec(), (2, 77, b"Aaa".to_vec()));
    let aaa = create_item_on_object(&mut w, b"aaa", 0x7fff_fff0, 1, 0).unwrap();
    assert_eq!(w.ids(Repo::Party), [blaster, aaa, medpac, zap]);
    // The item was told of the host player first, then the member who got it: for the member
    // (not the player) the previous holder, the player, lost it.
    let lost: Vec<_> = w.events.iter().filter(|e| e.2 == event::LOSE).collect();
    assert_eq!(lost.len(), 3, "each member's item left the player's hands");
    assert_eq!(w.notified, [4, 4, 4, 0x7fff_fff0], "party members' GUI is told");
    // The player's creature made them droppable and pickpocketable (they already were).
    assert_eq!(w.items[&medpac].possessor, 4);
}

#[test]
fn the_player_gets_the_message_unless_hidden() {
    let mut w = world();
    w.creature(0x7fff_fff0);
    w.party = vec![0x7fff_fff0];
    w.player_characters = vec![0x7fff_fff0];
    w.host = Some(0x7fff_fff0);
    w.make_party_repo(0x7fff_fff0);
    create_item_on_object(&mut w, b"blaster", 0x7fff_fff0, 1, 1).unwrap();
    assert!(w.notified.is_empty());
    create_item_on_object(&mut w, b"blaster", 0x7fff_fff0, 1, 0).unwrap();
    assert_eq!(w.notified, [0x7fff_fff0]);
}

#[test]
fn a_possessor_change_between_two_creatures_tells_both() {
    let mut w = world();
    w.creature(5);
    let id = w.construct_item().unwrap();
    w.set_item_possessor(id, 4);
    w.items.get_mut(&id).unwrap().flags = 0;
    w.player_characters = vec![5];
    set_possessor(&mut w, id, 5, 1, 1, INVALID).unwrap();
    assert_eq!(w.items[&id].flags, flags::DROPABLE | flags::PICKPOCKETABLE, "the player's own character's items");
    assert_eq!(
        w.events,
        [(id, 0, event::LOSE, None, vec![id]), (id, 0, event::ACQUIRE, None, vec![id, 5])]
    );
    assert_eq!(w.feedback, [(4, message::ITEM_LOST, id), (5, message::ITEM_ACQUIRED, id)]);
    // Into a placeable: the creature's OnInventoryDisturbed on the placeable (adding).
    set_possessor(&mut w, id, 9, 1, 1, INVALID).unwrap();
    let last = w.events.last().unwrap();
    assert_eq!(last, &(5, 9, event::DISTURBED, Some(0), vec![id]));
    // ... and out again: the placeable is told of the removal (1) by the creature taking it;
    // a placeable that dies when empty isn't told.
    w.events.clear();
    w.die_when_empty.push(9);
    set_possessor(&mut w, id, 4, 1, 1, INVALID).unwrap();
    assert_eq!(w.events, [(id, 0, event::ACQUIRE, None, vec![id, 4])]);
}

#[test]
fn an_item_whose_possessor_isnt_the_giver_is_refused() {
    let mut w = world();
    let id = create_item_on_object(&mut w, b"blaster", 4, 1, 0).unwrap();
    w.creature(5);
    let mut item = Some(id);
    // The possessor isn't `from` and isn't in a bag: refused.
    assert_eq!(creature_acquire_item(&mut w, 5, &mut item, 9, INVALID, 1), Ok(0));
}

#[test]
fn destroying_an_item_takes_it_out_of_its_holder() {
    let mut w = world();
    let a = create_item_on_object(&mut w, b"blaster", 4, 1, 0).unwrap();
    let b = create_item_on_object(&mut w, b"medpac", 4, 1, 0).unwrap();
    let c = create_item_on_object(&mut w, b"zap", 9, 1, 0).unwrap();
    w.events.clear();
    w.feedback.clear();
    destroy_item(&mut w, a, 1).unwrap();
    assert_eq!(w.ids(Repo::Creature(4)), [b], "out of the list");
    assert!(!w.live(a) && w.deleted.contains(&a));
    // The module hears the loss (from the item, objects: the item) and the creature gets the
    // message; the item was new, so its repository's count went down.
    assert_eq!(w.events, [(a, 0, event::LOSE, None, vec![a])]);
    assert_eq!(w.feedback, [(4, message::ITEM_LOST, a)]);
    assert_eq!(w.repos[&key(Repo::Creature(4))].new_count, 1);
    // A placeable's item: out of its list, no event (nobody took it).
    w.events.clear();
    destroy_item(&mut w, c, 1).unwrap();
    assert!(w.ids(Repo::Placeable(9)).is_empty() && w.events.is_empty());
    // A worn item is Left.
    w.worn.push((4, b));
    assert_eq!(destroy_item(&mut w, b, 1), Err(Left));
    assert!(w.live(b), "nothing changed");
}

#[test]
fn giving_an_item_moves_it_between_creatures() {
    let mut w = world();
    w.creature(5);
    let id = create_item_on_object(&mut w, b"blaster", 4, 1, 0).unwrap();
    w.events.clear();
    w.feedback.clear();
    let mut item = Some(id);
    assert_eq!(creature_acquire_item(&mut w, 5, &mut item, 4, INVALID, 1), Ok(1));
    assert!(w.ids(Repo::Creature(4)).is_empty());
    assert_eq!(w.ids(Repo::Creature(5)), [id]);
    assert_eq!(w.items[&id].possessor, 5);
    // RemoveItem made the item nobody's (the lost event, the message to the giver), then the
    // acquire; the second SetPossessor sees no previous creature.
    let kinds: Vec<u16> = w.events.iter().map(|e| e.2).collect();
    assert_eq!(kinds, [event::LOSE, event::ACQUIRE]);
    assert_eq!(w.feedback, [(4, message::ITEM_LOST, id), (5, message::ITEM_ACQUIRED, id)]);
}

fn arena() -> Mock {
    let mut w = world();
    w.creature(0x7fff_fff0);
    w.party = vec![0x7fff_fff0];
    w.player_characters = vec![0x7fff_fff0];
    w.host = Some(0x7fff_fff0);
    w.make_party_repo(0x7fff_fff0);
    w.creature(0x30a);
    w.creature(0x30c);
    create_item_on_object(&mut w, b"medpac", 0x7fff_fff0, 2, 0).unwrap();
    w.events.clear();
    w.feedback.clear();
    w
}

/// GetItemRepository: `((member == 0 ||!asked) && menu == -1)` gives the creature's
/// own repository, anything else the party's.
#[test]
fn the_repository_is_the_partys_for_a_member_or_while_the_menu_shows_one() {
    let mut w = arena();
    assert_eq!(item_repository(&w, 0x7fff_fff0, true), Ok(Repo::Party));
    assert_eq!(item_repository(&w, 0x7fff_fff0, false), Ok(Repo::Creature(0x7fff_fff0)));
    assert_eq!(item_repository(&w, 0x30c, true), Ok(Repo::Creature(0x30c)));
    w.menu_shows_member = true;
    assert_eq!(item_repository(&w, 0x30c, true), Ok(Repo::Party));
    assert_eq!(item_repository(&w, 0x7fff_fff0, false), Ok(Repo::Party));
}

/// The arena's CSWSCreature::AcquireItem(item&, INVALID, INVALID, 1) on a spawned creature
/// (CreateItemOnObject): the game put the medpac into the creature's own list and left the
/// party's stack and new count alone. The DLL's plan merged it into the party's stack instead
/// ("repository's new count: game 190, rust 191"): its GUI read took the CGuiInGame's own
/// (past the object's end) for the in-game menu's, so every creature looked like it acquired
/// while the equip screen showed a party member - which is what the second half does.
#[test]
fn a_creature_outside_the_party_acquires_into_its_own_list_not_the_partys_stack() {
    let mut w = arena();
    let stack = w.ids(Repo::Party)[0];
    let party_count = w.repos[&key(Repo::Party)].new_count;
    let id = create_item_on_object(&mut w, b"medpac", 0x30c, 1, 0).unwrap();
    assert_ne!(id, stack, "a new item, not the party's stack");
    assert_eq!(w.ids(Repo::Creature(0x30c)), [id]);
    assert_eq!(w.repos[&key(Repo::Creature(0x30c))].new_count, 1);
    assert_eq!((w.ids(Repo::Party), w.items[&stack].stack), (vec![stack], 2), "the party's stack untouched");
    assert_eq!(w.repos[&key(Repo::Party)].new_count, party_count);
    assert_eq!(w.items[&id].possessor, 0x30c);
    assert_eq!(w.events, [(id, 0, event::ACQUIRE, None, vec![id, 0x30c])]);
    // While the equip screen shows a party member, the same call merges into the party's stack:
    // its count goes up, the new item is deleted
    // and the stack changes hands to the creature.
    w.menu_shows_member = true;
    let merged = create_item_on_object(&mut w, b"medpac", 0x30c, 1, 0).unwrap();
    assert_eq!(merged, stack);
    assert_eq!(w.items[&stack].stack, 3);
    assert_eq!(w.ids(Repo::Party), [stack]);
    assert_eq!(w.repos[&key(Repo::Party)].new_count, party_count + 1);
    assert_eq!(w.items[&stack].possessor, 0x30c);
}

/// The arena's other DIFFERENT line ("counter party internal field: game 4888, rust 5039"): credits
/// created on a creature outside the party go to AddGold on the creature itself, the holder of
/// its own repository, not to the party's purse. The party's repository's holder
/// is the player, whose AddGold is the party table's.
#[test]
fn credits_of_a_creature_outside_the_party_are_its_own() {
    let mut w = arena();
    assert_eq!(create_item_on_object(&mut w, b"credits", 0x30a, 151, 0).unwrap(), INVALID);
    assert_eq!(w.gold.get(&0x30a), Some(&151), "the creature's own gold");
    assert_eq!(w.gold.get(&0x7fff_fff0), None, "not the party's");
    assert!(w.ids(Repo::Creature(0x30a)).is_empty() && w.ids(Repo::Party).len() == 1, "counted, not kept");
    w.menu_shows_member = true;
    assert_eq!(create_item_on_object(&mut w, b"credits", 0x30a, 151, 0).unwrap(), INVALID);
    assert_eq!((w.gold[&0x30a], w.gold.get(&0x7fff_fff0)), (151, Some(&151)), "while the menu shows a member: the party's purse");
}

// --- stores ---------------------------------------------------------------------------------

use crate::store::*;

fn store_world() -> Mock {
    let mut w = world();
    w.store(8);
    w
}

/// A made item with a tag and a cost, not placed.
fn made(w: &mut Mock, tag: &str, cost: u32) -> u32 {
    let id = w.construct_item().unwrap();
    let it = w.items.get_mut(&id).unwrap();
    it.tag = tag.as_bytes().to_vec();
    it.cost = cost;
    it.base = 5;
    it.key = 5;
    it.name = tag.as_bytes().to_vec();
    id
}

#[test]
fn open_store_sets_the_clamped_bonuses_and_queues_the_open_event() {
    let mut w = store_world();
    w.creature(0x7fff_fff0);
    w.host = Some(0x7fff_fff0);
    w.players = vec![0x7fff_fff0];
    open_store(&mut w, 8, 0x7fff_fff0, 250, -3);
    assert_eq!(w.bonuses[&8], (100, -3));
    open_store(&mut w, 8, 0x7fff_fff0, -500, 100);
    assert_eq!(w.bonuses[&8], (-100, 100));
    assert_eq!(w.store_opened, [(8, 0x7fff_fff0), (8, 0x7fff_fff0)]);
    // From the PC when the PC is a player's own creature, else from the host player's.
    assert_eq!(w.events[0], (0x7fff_fff0, 8, event::OPEN_STORE, None, vec![]));
    open_store(&mut w, 8, 4, 0, 0);
    assert_eq!(w.events[2], (0x7fff_fff0, 8, event::OPEN_STORE, None, vec![]));
    w.players.push(4);
    open_store(&mut w, 8, 4, 0, 0);
    assert_eq!(w.events[3].0, 4);
    // Not a store (or nothing): nothing happens.
    let n = w.events.len();
    open_store(&mut w, 4, 4, 5, 5);
    open_store(&mut w, 0x55, 4, 5, 5);
    assert_eq!(w.events.len(), n);
    assert!(!w.bonuses.contains_key(&4));
}

#[test]
fn a_store_takes_an_item_made_on_it_by_cost() {
    let mut w = store_world();
    // The list descending by cost: 300, 200, 100.
    let (a, b, c) = (w.stock(8, "a", 300, 5, 1, 0), w.stock(8, "b", 200, 5, 1, 0), w.stock(8, "c", 100, 5, 1, 0));
    // blaster: base 1, cost 100: not above the first (300), so the scan from the end finds the
    // first item that costs more than 100: b (c costs 100, not more), and it goes in at b's index.
    let id = create_item_on_object(&mut w, b"blaster", 8, 1, 0).unwrap();
    assert_eq!(w.ids(Repo::Store(8)), [a, id, b, c]);
    // The item is the store's and identified; no events (a store is neither a creature nor a
    // placeable) and no feedback.
    let it = &w.items[&id];
    assert_eq!((it.possessor, it.flags & flags::IDENTIFIED), (8, flags::IDENTIFIED));
    assert!(w.events.is_empty() && w.feedback.is_empty());
    // zap (base 5, cost 500) costs more than the first: AddItem, index 0.
    let z = create_item_on_object(&mut w, b"zap", 8, 1, 0).unwrap();
    assert_eq!(w.ids(Repo::Store(8)), [z, a, id, b, c]);
}

#[test]
fn the_scan_from_the_end_puts_a_cheap_item_before_the_first_dearer_one() {
    let mut w = store_world();
    let (a, b, c) = (w.stock(8, "a", 100, 5, 1, 0), w.stock(8, "b", 50, 5, 1, 0), w.stock(8, "c", 10, 5, 1, 0));
    // 60 costs less than the first (100): scanning from the end, c (10) and b (50) cost less,
    // a (100) costs more: the item goes in at index 0.
    let n = made(&mut w, "n", 60);
    let mut held = Some(n);
    assert_eq!(store_insert_by_cost(&mut w, 8, &mut held, 0), Ok(1));
    assert_eq!(w.ids(Repo::Store(8)), [n, a, b, c]);
    // 5 costs less than everything: c (10) is the first from the end that costs more: the item
    // goes in at c's index, in front of it.
    let m = made(&mut w, "m", 5);
    let mut held = Some(m);
    assert_eq!(store_insert_by_cost(&mut w, 8, &mut held, 0), Ok(1));
    assert_eq!(w.ids(Repo::Store(8)), [n, a, b, m, c]);
    // One that costs as much as the first or more goes in front (AddItem: index 0).
    let big = made(&mut w, "big", 60);
    let mut held = Some(big);
    assert_eq!(store_insert_by_cost(&mut w, 8, &mut held, 0), Ok(1));
    assert_eq!(w.ids(Repo::Store(8)), [big, n, a, b, m, c]);
    // The loading flag skips the cost: AddItem alone.
    let x = made(&mut w, "x", 1);
    let mut held = Some(x);
    assert_eq!(store_insert_by_cost(&mut w, 8, &mut held, 1), Ok(1));
    assert_eq!(w.ids(Repo::Store(8))[0], x);
}

#[test]
fn an_item_already_in_the_stores_list_is_not_added_again() {
    let mut w = store_world();
    let a = w.stock(8, "a", 100, 5, 1, 0);
    let b = w.stock(8, "b", 10, 5, 1, 0);
    // b is cheaper than a, so the scan runs and meets b itself first: 0, nothing inserted.
    let mut held = Some(b);
    assert_eq!(store_insert_by_cost(&mut w, 8, &mut held, 0), Ok(0));
    assert_eq!(w.ids(Repo::Store(8)), [a, b]);
}

#[test]
fn a_sold_item_stacks_on_the_stores_one_by_one_not_by_its_stack() {
    let mut w = store_world();
    let s = w.stock(8, "medpac", 200, 2, 4, 0);
    w.items.get_mut(&s).unwrap().name = b"Medpac".to_vec();
    // Five medpacs made on the store: the store's stack gains one, the new item is deleted,
    // and the answer is still the new item's id.
    let id = create_item_on_object(&mut w, b"medpac", 8, 5, 0).unwrap();
    assert_eq!(id, 0x101, "the new item's id (the caller's pointer is not changed)");
    assert_eq!(w.items[&s].stack, 5);
    assert!(!w.live(id) && w.deleted.contains(&id));
    assert_eq!(w.ids(Repo::Store(8)), [s]);
    // An infinite stock doesn't change.
    w.items.get_mut(&s).unwrap().flags |= flags::INFINITE;
    create_item_on_object(&mut w, b"medpac", 8, 1, 0).unwrap();
    assert_eq!(w.items[&s].stack, 5);
    // The same tag but a different item (CompareItem says no): an entry of its own.
    w.items.get_mut(&s).unwrap().name = b"Other".to_vec();
    let id = create_item_on_object(&mut w, b"medpac", 8, 1, 0).unwrap();
    assert!(w.live(id));
    assert_eq!(w.ids(Repo::Store(8)).len(), 2);
}

#[test]
fn a_plot_item_is_refused_and_a_null_one() {
    let mut w = store_world();
    let id = w.construct_item().unwrap();
    w.items.get_mut(&id).unwrap().plot = true;
    assert_eq!(store_acquire_item(&mut w, 8, Some(id), 0), Ok(0));
    assert_eq!(store_acquire_item(&mut w, 8, None, 0), Ok(0));
    assert!(w.ids(Repo::Store(8)).is_empty() && w.live(id), "nothing happened to it");
    assert_eq!(w.items[&id].flags & flags::IDENTIFIED, 0, "not even identified");
}

#[test]
fn selling_from_a_creature_takes_the_item_out_first_with_the_lost_event() {
    let mut w = store_world();
    let a = create_item_on_object(&mut w, b"blaster", 4, 1, 0).unwrap();
    w.events.clear();
    w.feedback.clear();
    // The store screen takes the item out of the repository before the store sees it.
    w.repos.get_mut(&key(Repo::Creature(4))).unwrap().ids.clear();
    assert_eq!(store_acquire_item(&mut w, 8, Some(a), 0), Ok(1));
    assert_eq!(w.ids(Repo::Store(8)), [a]);
    assert_eq!(w.items[&a].possessor, 8);
    // RemoveItem told the module and the creature; the store's SetPossessor had no creature.
    assert_eq!(w.events, [(a, 0, event::LOSE, None, vec![a])]);
    assert_eq!(w.feedback, [(4, message::ITEM_LOST, a)]);
}

#[test]
fn buying_a_single_item_takes_it_out_of_the_store() {
    let mut w = store_world();
    let a = w.stock(8, "a", 100, 5, 1, 0);
    let b = w.stock(8, "b", 10, 5, 1, 0);
    assert_eq!(store_buy_item(&mut w, 8, a, 4), Ok(1));
    assert_eq!(w.ids(Repo::Store(8)), [b]);
    assert_eq!(w.ids(Repo::Creature(4)), [a]);
    assert_eq!(w.items[&a].possessor, 4);
    // From the store: neither a creature nor a placeable, so no lost event; the buyer gets the
    // acquire event and its message.
    assert_eq!(w.events, [(a, 0, event::ACQUIRE, None, vec![a, 4])]);
    assert_eq!(w.feedback, [(4, message::ITEM_ACQUIRED, a)]);
    // An item the store's list doesn't hold: 0, nothing bought.
    let stray = w.construct_item().unwrap();
    w.items.get_mut(&stray).unwrap().possessor = 8;
    assert_eq!(store_buy_item(&mut w, 8, stray, 4), Ok(0));
}

#[test]
fn buying_from_a_stack_splits_one_off() {
    let mut w = store_world();
    let a = w.stock(8, "a", 100, 2, 5, 0);
    let before = w.next_id;
    assert_eq!(store_buy_item(&mut w, 8, a, 4), Ok(1));
    assert_eq!(w.items[&a].stack, 4);
    assert_eq!(w.ids(Repo::Store(8)), [a]);
    let bought = w.ids(Repo::Creature(4))[0];
    assert_eq!(bought, before, "the split took the next id");
    assert_eq!((w.items[&bought].stack, w.items[&bought].possessor), (1, 4));
    assert_eq!(w.items[&bought].tag, b"a");
}

#[test]
fn buying_an_infinite_item_copies_it_without_the_flag() {
    let mut w = store_world();
    let a = w.stock(8, "a", 100, 2, 50, flags::INFINITE);
    assert_eq!(store_buy_item(&mut w, 8, a, 4), Ok(1));
    assert_eq!((w.items[&a].stack, w.items[&a].flags & flags::INFINITE), (50, flags::INFINITE), "the store's stays");
    let bought = w.ids(Repo::Creature(4))[0];
    assert_ne!(bought, a);
    assert_eq!((w.items[&bought].stack, w.items[&bought].flags & flags::INFINITE), (1, 0));
    // A second purchase of the same stock stacks onto the first in the buyer's list (AddItem).
    assert_eq!(store_buy_item(&mut w, 8, a, 4), Ok(1));
    assert_eq!(w.ids(Repo::Creature(4)), [bought]);
    assert_eq!(w.items[&bought].stack, 2);
}

#[test]
fn a_party_member_buys_into_the_party_repository() {
    let mut w = store_world();
    w.creature(0x7fff_fff0);
    w.party = vec![0x7fff_fff0, 4];
    w.player_characters = vec![0x7fff_fff0];
    w.host = Some(0x7fff_fff0);
    w.make_party_repo(0x7fff_fff0);
    let a = w.stock(8, "a", 100, 1, 1, 0);
    assert_eq!(store_buy_item(&mut w, 8, a, 4), Ok(1));
    assert_eq!(w.ids(Repo::Party), [a]);
    assert!(w.ids(Repo::Creature(4)).is_empty());
}

#[test]
fn destroying_a_stores_item_takes_it_out_of_the_list() {
    let mut w = store_world();
    let a = w.stock(8, "a", 100, 5, 1, 0);
    let b = w.stock(8, "b", 10, 5, 1, 0);
    destroy_item(&mut w, a, 1).unwrap();
    assert_eq!(w.ids(Repo::Store(8)), [b]);
    assert!(!w.live(a));
    assert!(w.events.is_empty(), "a store is neither a creature nor a placeable");
}

#[test]
fn a_bag_takes_an_item_from_the_creature_holding_it() {
    let mut w = world();
    let bag = w.bag_on(4);
    let id = create_item_on_object(&mut w, b"medpac", 4, 1, 0).unwrap();
    w.events.clear();
    w.feedback.clear();
    let mut item = Some(id);
    assert_eq!(bag_acquire_item(&mut w, bag, &mut item, 4, 1), Ok(1));
    assert_eq!(item, Some(id));
    assert_eq!(w.ids(Repo::Creature(4)), [bag], "out of the creature's list");
    assert_eq!(w.ids(Repo::Bag(bag)), [id], "into the bag's");
    assert_eq!(w.items[&id].possessor, bag);
    // RemoveItem made it nobody's (lost: event and message), then SetPossessor(bag): the bag's
    // holder is the creature, so the module hears of the acquisition by the creature and the
    // creature gets the message again.
    assert_eq!(w.events, [(id, 0, event::LOSE, None, vec![id]), (id, 0, event::ACQUIRE, None, vec![id, 4])]);
    assert_eq!(w.feedback, [(4, message::ITEM_LOST, id), (4, message::ITEM_ACQUIRED, id)]);
    // The new count of the bag's list went up (AddItem with `new`), the creature's down.
    assert_eq!(w.repos[&key(Repo::Bag(bag))].new_count, 1);
}

#[test]
fn a_bag_takes_an_item_out_of_another_bag_and_stacks_it() {
    let mut w = world();
    let (a, b) = (w.bag_on(4), w.bag_on(4));
    // Two medpacs: one in each bag.
    let first = create_item_on_object(&mut w, b"medpac", 4, 1, 0).unwrap();
    let mut item = Some(first);
    assert_eq!(bag_acquire_item(&mut w, a, &mut item, 4, 0), Ok(1));
    let second = create_item_on_object(&mut w, b"medpac", 4, 1, 0).unwrap();
    let mut item = Some(second);
    assert_eq!(bag_acquire_item(&mut w, b, &mut item, 4, 0), Ok(1));
    // From bag b (held by creature 4) into bag a: `from` is the creature, the item's possessor
    // the bag it holds. Out of b's list; into a's, where it stacks on the first.
    let mut item = Some(second);
    assert_eq!(bag_acquire_item(&mut w, a, &mut item, 4, 0), Ok(1));
    assert_eq!(item, Some(first), "the stack it merged into");
    assert!(w.ids(Repo::Bag(b)).is_empty());
    assert_eq!(w.ids(Repo::Bag(a)), [first]);
    assert_eq!(w.items[&first].stack, 2);
    assert!(!w.live(second));
}

#[test]
fn a_bag_refuses_an_item_its_giver_doesnt_hold() {
    let mut w = world();
    w.creature(5);
    let bag = w.bag_on(4);
    let id = create_item_on_object(&mut w, b"medpac", 5, 1, 0).unwrap();
    let mut item = Some(id);
    assert_eq!(bag_acquire_item(&mut w, bag, &mut item, 4, 1), Ok(0));
    assert_eq!(w.ids(Repo::Creature(5)), [id], "nothing moved");
    // A bag without a repository is the game's (its AddItem would read through null).
    let other = w.construct_item().unwrap();
    let mut item = Some(id);
    assert_eq!(bag_acquire_item(&mut w, other, &mut item, 5, 1), Err(Left));
}

#[test]
fn insert_at_adds_past_the_end_and_does_nothing_in_a_sorted_list() {
    let mut w = world();
    w.make_party_repo(4);
    let (a, b, c) = (w.construct_item().unwrap(), w.construct_item().unwrap(), w.construct_item().unwrap());
    repo_insert_at(&mut w, Repo::Creature(4), a, 0).unwrap();
    repo_insert_at(&mut w, Repo::Creature(4), b, 0).unwrap();
    assert_eq!(w.ids(Repo::Creature(4)), [b, a], "an index in the list: inserted there");
    repo_insert_at(&mut w, Repo::Creature(4), c, 2).unwrap();
    repo_insert_at(&mut w, Repo::Creature(4), c, -1).unwrap();
    assert_eq!(w.ids(Repo::Creature(4)), [b, a, c, c], "outside it: added at the end");
    repo_insert_at(&mut w, Repo::Party, a, 0).unwrap();
    assert!(w.ids(Repo::Party).is_empty(), "sorted: nothing");
    assert_eq!(w.repos[&key(Repo::Creature(4))].new_count, 0, "no new count");
}

#[test]
fn the_store_holds_an_item_only_in_its_own_list() {
    let mut w = store_world();
    let id = w.stock(8, "x", 10, 1, 1, 0);
    assert_eq!(crate::store::store_holds_item(&w, 8, id), Ok(true));
    let other = w.construct_item().unwrap();
    assert_eq!(crate::store::store_holds_item(&w, 8, other), Ok(false));
    assert_eq!(crate::store::store_holds_item(&w, 8, 0x999), Ok(false), "no such item");
}

#[test]
fn opening_a_container_sends_the_window_queues_the_event_and_marks_it() {
    use crate::container::*;
    let mut w = world();
    w.players.push(4);
    let a = made(&mut w, "a", 5);
    let mut it = Some(a);
    add_item(&mut w, Repo::Placeable(9), &mut it, 1, 0, false).unwrap();
    assert_eq!(open_placeable(&mut w, 9, 4), Ok(Opened::Window { has_items: true }));
    assert_eq!(w.containers_sent, [(9, 4, true)]);
    assert!(w.events.iter().any(|e| *e == (4, 9, 0x16, None, vec![])));
    // Already open: refused, nothing more is sent.
    assert_eq!(open_placeable(&mut w, 9, 4), Ok(Opened::Refused));
    assert_eq!(w.containers_sent.len(), 1);
}

#[test]
fn a_busy_gui_or_a_creature_that_is_no_players_opens_nothing() {
    use crate::container::*;
    let mut w = world();
    w.players.push(4);
    w.gui_is_busy = true;
    assert_eq!(open_placeable(&mut w, 9, 4), Ok(Opened::Refused));
    w.gui_is_busy = false;
    assert_eq!(open_placeable(&mut w, 9, 7), Ok(Opened::Refused));
    assert!(w.containers_sent.is_empty() && !w.open_inventories.contains(&9));
}

#[test]
fn the_refusal_is_the_first_test_that_holds() {
    use crate::container::*;
    let mut w = world();
    w.players.push(4);
    assert_eq!(refusal(&w, 9, 4), None);
    assert_eq!(refusal(&w, 9, 7), Some(Refusal::NotAPlayer));
    w.gui_is_busy = true;
    assert_eq!(refusal(&w, 9, 7), Some(Refusal::GuiBusy));
    w.gui_is_busy = false;
    open_placeable(&mut w, 9, 4).unwrap();
    w.gui_is_busy = true;
    assert_eq!(refusal(&w, 9, 7), Some(Refusal::Open));
}

#[test]
fn an_empty_container_is_sent_with_no_items() {
    use crate::container::*;
    let mut w = world();
    w.players.push(4);
    assert_eq!(open_placeable(&mut w, 9, 4), Ok(Opened::Window { has_items: false }));
}

#[test]
fn taking_all_moves_the_items_from_the_end_into_the_party_and_closes() {
    use crate::container::*;
    let mut w = world();
    w.players.push(4);
    w.party.push(4);
    w.repos.insert(key(Repo::Party), R { holder: 4, sorted: false, ids: Vec::new(), new_count: 0 });
    let (a, b, c) = (made(&mut w, "a", 1), made(&mut w, "b", 2), made(&mut w, "c", 3));
    for id in [a, b, c] {
        w.items.get_mut(&id).unwrap().key = id;
        let mut it = Some(id);
        add_item(&mut w, Repo::Placeable(9), &mut it, 1, 0, false).unwrap();
    }
    // The list is newest first; the engine takes index count - 1 each time.
    let before = w.ids(Repo::Placeable(9));
    open_placeable(&mut w, 9, 4).unwrap();
    w.order.clear();
    close_placeable(&mut w, 9, 4, true).unwrap();
    assert!(w.ids(Repo::Placeable(9)).is_empty());
    let mut got = w.ids(Repo::Party);
    got.sort();
    let mut want = before.clone();
    want.sort();
    assert_eq!(got, want);
    assert!(!w.open_inventories.contains(&9));
    assert!(w.events.iter().any(|e| e.2 == 0x17 && e.0 == 4 && e.1 == 9));
    // Not die-when-empty: no destroy event.
    assert!(!w.events.iter().any(|e| e.2 == 0xb));
}

#[test]
fn closing_without_taking_leaves_the_items() {
    use crate::container::*;
    let mut w = world();
    w.players.push(4);
    let a = made(&mut w, "a", 1);
    let mut it = Some(a);
    add_item(&mut w, Repo::Placeable(9), &mut it, 1, 0, false).unwrap();
    open_placeable(&mut w, 9, 4).unwrap();
    close_placeable(&mut w, 9, 4, false).unwrap();
    assert_eq!(w.ids(Repo::Placeable(9)), [a]);
    assert!(w.unuseable.is_empty());
}

#[test]
fn a_container_that_dies_when_empty_is_destroyed_once_emptied() {
    use crate::container::*;
    let mut w = world();
    w.players.push(4);
    w.party.push(4);
    w.repos.insert(key(Repo::Party), R { holder: 4, sorted: false, ids: Vec::new(), new_count: 0 });
    w.die_when_empty.push(9);
    let a = made(&mut w, "a", 1);
    let mut it = Some(a);
    add_item(&mut w, Repo::Placeable(9), &mut it, 1, 0, false).unwrap();
    open_placeable(&mut w, 9, 4).unwrap();
    close_placeable(&mut w, 9, 4, false).unwrap();
    assert!(w.unuseable.is_empty(), "still holds an item");
    open_placeable(&mut w, 9, 4).unwrap();
    close_placeable(&mut w, 9, 4, true).unwrap();
    assert_eq!(w.unuseable, [9]);
    // Its own DestroyObject, not a script event 0xb.
    assert_eq!(w.destroys, [(9, 9)]);
    assert!(!w.events.iter().any(|e| e.2 == 0xb));
}

#[test]
fn opening_and_closing_play_the_containers_animations() {
    use crate::container::*;
    let mut w = world();
    w.players.push(4);
    // A busy GUI or an opener that is no player's: the closed animation.
    w.gui_is_busy = true;
    assert_eq!(open_inventory(&mut w, 9, 4, true), Ok(Opened::Refused));
    w.gui_is_busy = false;
    assert_eq!(open_inventory(&mut w, 9, 7, true), Ok(Opened::Refused));
    assert_eq!(w.placeable_animations, [(9, CLOSED_ANIMATION), (9, CLOSED_ANIMATION)]);
    // Opened with the flag: the opened animation after the event; closing: the
    // closed one after OnClosed.
    w.placeable_animations.clear();
    open_inventory(&mut w, 9, 4, true).unwrap();
    assert_eq!(w.placeable_animations, [(9, OPENED_ANIMATION)]);
    close_inventory(&mut w, 9, 4, false).unwrap();
    assert_eq!(w.placeable_animations, [(9, OPENED_ANIMATION), (9, CLOSED_ANIMATION)]);
    open_placeable(&mut w, 9, 4).unwrap();
    w.placeable_animations.clear();
    assert_eq!(open_inventory(&mut w, 9, 4, true), Ok(Opened::Refused));
    assert!(w.placeable_animations.is_empty());
}

#[test]
fn a_datapad_taken_the_first_time_is_shown() {
    use crate::container::*;
    let mut w = world();
    w.players.push(4);
    w.party.push(4);
    w.repos.insert(key(Repo::Party), R { holder: 4, sorted: false, ids: Vec::new(), new_count: 0 });
    w.base(6, DATAPAD, 1);
    let (pad, other) = (made(&mut w, "pad", 1), made(&mut w, "other", 1));
    w.items.get_mut(&pad).unwrap().base = 6;
    for id in [pad, other] {
        let mut it = Some(id);
        add_item(&mut w, Repo::Placeable(9), &mut it, 1, 0, false).unwrap();
    }
    open_placeable(&mut w, 9, 4).unwrap();
    close_inventory(&mut w, 9, 4, true).unwrap();
    // Marked read (bit 0x5e) and shown once; the other item is no datapad.
    assert_eq!((w.datapads_shown.clone(), w.item_bits.clone()), (vec![pad], vec![(pad, READ_BIT)]));
    // The transfer locker's datapads count as read: marked, not shown.
    let mut w = world();
    w.players.push(4);
    w.party.push(4);
    w.repos.insert(key(Repo::Party), R { holder: 4, sorted: false, ids: Vec::new(), new_count: 0 });
    w.base(6, DATAPAD, 1);
    w.transfer_lockers.push(9);
    let pad = made(&mut w, "pad", 1);
    w.items.get_mut(&pad).unwrap().base = 6;
    let mut it = Some(pad);
    add_item(&mut w, Repo::Placeable(9), &mut it, 1, 0, false).unwrap();
    open_placeable(&mut w, 9, 4).unwrap();
    close_inventory(&mut w, 9, 4, true).unwrap();
    assert!(w.datapads_shown.is_empty() && w.item_bits == [(pad, READ_BIT)]);
    // Taking with an opener that is no player's moves nothing.
    let mut w = world();
    w.players.push(4);
    let a = made(&mut w, "a", 1);
    let mut it = Some(a);
    add_item(&mut w, Repo::Placeable(9), &mut it, 1, 0, false).unwrap();
    open_placeable(&mut w, 9, 4).unwrap();
    close_inventory(&mut w, 9, 7, true).unwrap();
    assert_eq!(w.ids(Repo::Placeable(9)), [a]);
}

#[test]
fn closing_a_container_that_is_not_open_does_nothing() {
    use crate::container::*;
    let mut w = world();
    close_placeable(&mut w, 9, 4, true).unwrap();
    assert!(w.events.is_empty());
}

#[test]
fn the_windows_titles_follow_what_the_container_holds() {
    use crate::container::title_strref;
    assert_eq!(title_strref(true, false), 0x189);
    assert_eq!(title_strref(true, true), 0x189);
    assert_eq!(title_strref(false, false), 0x18a);
    assert_eq!(title_strref(false, true), 0x1d462);
}


#[test]
fn the_stock_count_is_the_first_matching_stack_or_minus_one_for_an_infinite_one() {
    use crate::store::stack_count;
    let mut w = store_world();
    let (a, b, probe) = (made(&mut w, "a", 5), made(&mut w, "b", 5), made(&mut w, "p", 5));
    // `made` gives every item the same key/name-less identity: base 5, key 5, name = tag.
    for (id, name) in [(a, "same"), (b, "same"), (probe, "same")] {
        w.items.get_mut(&id).unwrap().name = name.as_bytes().to_vec();
    }
    w.items.get_mut(&a).unwrap().stack = 7;
    w.items.get_mut(&b).unwrap().stack = 3;
    for id in [a, b] {
        let mut it = Some(id);
        repo_insert_at(&mut w, Repo::Store(8), id, 0).unwrap();
        let _ = &mut it;
    }
    assert_eq!(w.ids(Repo::Store(8)), [b, a]);
    assert_eq!(stack_count(&mut w, Repo::Store(8), probe), Ok(3), "the first in the list");
    w.items.get_mut(&b).unwrap().flags |= flags::INFINITE;
    assert_eq!(stack_count(&mut w, Repo::Store(8), probe), Ok(-1));
    w.items.get_mut(&probe).unwrap().name = b"other".to_vec();
    assert_eq!(stack_count(&mut w, Repo::Store(8), probe), Ok(0), "CompareItem says they differ");
}

#[test]
fn the_equipped_count_walks_slot_bits_zero_to_nineteen_but_not_the_creatures_own() {
    use crate::store::equipped_count;
    let mut w = world();
    let (a, b, c, probe) = (made(&mut w, "a", 1), made(&mut w, "b", 1), made(&mut w, "c", 1), made(&mut w, "p", 1));
    for id in [a, b, c, probe] {
        w.items.get_mut(&id).unwrap().name = b"same".to_vec();
    }
    let mut slots = [INVALID; 20];
    slots[0] = a; // bit 0
    slots[5] = b; // bit 5
    slots[15] = c; // bit 18
    w.inventories.insert(4, slots);
    assert_eq!(equipped_count(&mut w, 4, probe), Ok(3));
    // Index 17 is bit 20 and index 11 is bit 14: the loop never asks for them.
    let mut slots = [INVALID; 20];
    slots[17] = a;
    slots[11] = b;
    w.inventories.insert(4, slots);
    assert_eq!(equipped_count(&mut w, 4, probe), Ok(0));
}

#[test]
fn screen_sell_refuses_plot_items_and_negative_markup_clamps_price_without_u32_wrap() {
    use crate::store::{buy_price, sell_price, screen_sell};
    let mut w = store_world();
    w.host = Some(4);
    let plot_item = made(&mut w, "quest_key", 1);
    w.items.get_mut(&plot_item).unwrap().plot = true;
    repo_insert_at(&mut w, Repo::Creature(4), plot_item, 0).unwrap();
    let (gold, ans, returned) = screen_sell(&mut w, 8, plot_item, 500).unwrap();
    assert_eq!((gold, ans, returned), (500, 0, plot_item));
    assert_eq!(w.ids(Repo::Creature(4)), [plot_item], "plot item must remain in inventory");
    assert!(w.ids(Repo::Store(8)).is_empty(), "plot item must never enter store");
    // Negative effective markup / markdown clamps to 0 instead of wrapping to ~4.29B credits.
    let normal = made(&mut w, "medpac", 2);
    w.items.get_mut(&normal).unwrap().cost = 100;
    w.marks.insert(8, StoreMarks { mark_up: 10, bonus_mark_up: -25, mark_down: 10, bonus_mark_down: -30 });
    assert_eq!(buy_price(&w, 8, normal), Ok(0));
    assert_eq!(sell_price(&w, 8, normal), Ok(0));
}

#[test]
fn secondary_weapon_unequip_skips_properties_and_weight_and_stack_merge_unequip_succeeds() {
    use crate::equip::{run_unequip, unequip_item};
    let mut w = world();
    let saber = made(&mut w, "saber2", 1);
    w.worn_weight.insert(4, 10);
    let mut slots = [INVALID; 20];
    slots[slot::index(slot::RIGHT_HAND_2).unwrap()] = saber;
    w.inventories.insert(4, slots);
    unequip_item(&mut w, 4, saber).unwrap();
    assert_eq!(w.worn_weight[&4], 10, "secondary weapon slot never contributed worn weight");
    assert!(!w.calls.iter().any(|c| c.starts_with("remove_props")), "secondary weapon slot never applied properties");
    // Stack-merge on unequip: existing identical grenade stack absorbs the unequipped one (held == None)
    // without returning Err(Left).
    let mut w = world();
    w.base(2, 0, 10); // stackable
    w.bases.get_mut(&2).unwrap().equipable_slots = slot::RIGHT_HAND;
    let existing = made(&mut w, "grenade", 2);
    let worn = made(&mut w, "grenade", 2);
    let key = w.items[&existing].key;
    w.items.get_mut(&worn).unwrap().key = key;
    w.items.get_mut(&existing).unwrap().stack = 2;
    w.items.get_mut(&worn).unwrap().stack = 1;
    w.items.get_mut(&worn).unwrap().possessor = 4;
    repo_insert_at(&mut w, Repo::Creature(4), existing, 0).unwrap();
    let mut slots = [INVALID; 20];
    slots[slot::index(slot::RIGHT_HAND).unwrap()] = worn;
    w.inventories.insert(4, slots);
    w.worn.push((4, worn));
    w.clients.insert(4, 1);
    assert_eq!(run_unequip(&mut w, 4, worn, INVALID, 1, None, 1, 0), Ok(1));
    assert_eq!(w.items[&existing].stack, 3);
}

#[test]
fn timed_cast_spell_item_recharges_across_midnight_day_rollover() {
    use crate::object::{Base, Env as ObjEnv, Image, ai_update};
    struct Clock { now: (u32, u32) }
    impl ObjEnv for Clock {
        fn base_item(&self, _: u32) -> Answer<Option<Base>> { Ok(None) }
        fn world_time(&mut self) -> (u32, u32) { self.now }
        fn subtract_world_times(&mut self, _a: (u32, u32), _b: (u32, u32)) -> (u32, u32) {
            // Day rolled over: 1 day and 500ms elapsed (< 60_000ms wait, but days == 1 > 0!).
            (1, 500)
        }
    }
    let mut prop = [0u8; 0x1c];
    prop[0..2].copy_from_slice(&10u16.to_le_bytes()); // CastSpell
    prop[6..8].copy_from_slice(&14u16.to_le_bytes()); // cost_value 14 (1 use / 1 min = 60_000ms)
    prop[0xc] = 0; // currently depleted (useable == 0)
    prop[0x11] = 0xff; // upgrade byte = 0xff (no upgrade gate)
    let mut img: Image<()> = Image {
        base_item: 1,
        active: vec![prop],
        ..Image::default()
    };
    ai_update(&mut Clock { now: (2, 500) }, &mut img);
    assert_eq!(img.active[0][0xc], 1, "item must recharge when days > 0 even if ms < wait");
}

#[test]
fn properties_remove_saves_deflect_freedom_and_consecutive_creator_effects() {
    use crate::properties::{self, Call as PropCall, DURATION_EQUIPPED, ItemFlag, Property, PropertyWorld, dispatch_remove, ty};
    struct PropMock {
        effects: Vec<(u64, u16, u32, [i32; 4])>,
    }
    impl PropertyWorld for PropMock {
        type Creature = u32;
        type Item = u32;
        type Effect = u64;
        fn item_id(&self, item: u32) -> u32 { item }
        fn passive_properties(&self, _: u32) -> Vec<Property> { Vec::new() }
        fn active_properties(&self, _: u32) -> Vec<Property> { Vec::new() }
        fn item_upgrades(&self, _: u32) -> u32 { 0 }
        fn base_wield(&self, _: u32) -> Answer<u8> { Ok(1) }
        fn base_ac_enchant(&self, _: u32) -> Answer<u8> { Ok(0) }
        fn base_damage_flags(&self, _: u32) -> Answer<i32> { Ok(1) }
        fn set_item_flag(&mut self, _: u32, _: ItemFlag) {}
        fn item_dex_bonus(&self, _: u32) -> i32 { 0 }
        fn set_item_dex_bonus(&mut self, _: u32, _: i32) {}
        fn cost_table_present(&self, _: u8) -> Answer<bool> { Ok(true) }
        fn cost_table_int(&self, _: u8, row: i32, _: &[u8]) -> Answer<(Option<i32>, bool)> { Ok((Some(row), true)) }
        fn melee_cost_int(&self, row: i32, _: &[u8]) -> Answer<(Option<i32>, bool)> { Ok((Some(row), true)) }
        fn any_race(&self) -> Answer<u8> { Ok(10) }
        fn has_stats(&self, _: u32) -> bool { true }
        fn dampen_counter(&self, _: u32) -> u8 { 0 }
        fn set_dampen_counter(&mut self, _: u32, _: u8) {}
        fn new_effect(&mut self, _: bool) -> Answer<u64> { Ok(99) }
        fn set_effect_type(&mut self, _: u64, _: u16) {}
        fn set_effect_subtype(&mut self, _: u64, _: u16) {}
        fn set_effect_creator(&mut self, _: u64, _: u32) -> Answer<()> { Ok(()) }
        fn set_effect_integer(&mut self, _: u64, _: usize, _: i32) {}
        fn copy_effect(&mut self, e: u64) -> Answer<u64> { Ok(e) }
        fn apply_effect(&mut self, _: u32, _: u64, _: u32, _: u32) -> Answer<()> { Ok(()) }
        fn discard_effect(&mut self, _: u64) {}
        fn leak_effect(&mut self, _: u64) {}
        fn effects(&self, _: u32) -> Answer<Vec<u64>> { Ok(self.effects.iter().map(|e| e.0).collect()) }
        fn first_index(&self, _: u32, _: u16) -> Answer<u16> { Ok(0) }
        fn effect_type(&self, id: u64) -> u16 { self.effects.iter().find(|e| e.0 == id).unwrap().1 }
        fn effect_subtype(&self, _: u64) -> u16 { DURATION_EQUIPPED }
        fn effect_creator(&self, id: u64) -> u32 { self.effects.iter().find(|e| e.0 == id).unwrap().2 }
        fn effect_id(&self, id: u64) -> u64 { id }
        fn effect_integer(&self, id: u64, i: usize) -> Answer<i32> { Ok(self.effects.iter().find(|e| e.0 == id).unwrap().3[i]) }
        fn remove_effect_by_id(&mut self, _: u32, id: u64) -> Answer<()> { self.effects.retain(|e| e.0 != id); Ok(()) }
        fn remove_effect(&mut self, _: u32, id: u64) -> Answer<()> { self.effects.retain(|e| e.0 != id); Ok(()) }
    }
    // 1. saves_remove cleans SAVE_UP/SAVE_DOWN; 2. freedom_remove cleans consecutive IMMUNITY;
    // 3. deflect_remove checks BOTH subtype (int 0) and value (int 1); 4. creator_sweep cleans consecutive effects.
    let mut p = PropMock {
        effects: vec![
            (1, ty::IMMUNITY, 0x99, [9, 0, 0, 0]),
            (2, ty::IMMUNITY, 0x99, [6, 0, 0, 0]),
            (3, ty::SAVE_UP, 0x99, [2, 0, 0, 10]),
            (4, ty::DEFLECT_UP, 0x99, [0, 2, 0, 0]),
            (5, ty::DEFLECT_UP, 0x99, [0, 5, 0, 0]),
        ],
    };
    let saves_prop = Property { kind: 26, subtype: 0, cost_table: 1, cost_value: 2, param1_value: 0, upgrade_type: 0xff };
    dispatch_remove(&mut p, PropCall { item: 0x99, property: saves_prop, creature: 1, slot: 0, loading: 0 }).unwrap();
    assert!(!p.effects.iter().any(|e| e.0 == 3), "saves_remove must remove SAVE_UP");
    let freedom_prop = Property { kind: 50, subtype: 0, cost_table: 0, cost_value: 0, param1_value: 0, upgrade_type: 0xff };
    dispatch_remove(&mut p, PropCall { item: 0x99, property: freedom_prop, creature: 1, slot: 0, loading: 0 }).unwrap();
    assert!(!p.effects.iter().any(|e| e.0 == 1 || e.0 == 2), "freedom_remove must remove consecutive IMMUNITY effects");
    let deflect_prop = Property { kind: 55, subtype: 0, cost_table: 1, cost_value: 2, param1_value: 0, upgrade_type: 0xff };
    dispatch_remove(&mut p, PropCall { item: 0x99, property: deflect_prop, creature: 1, slot: 0, loading: 0 }).unwrap();
    assert!(!p.effects.iter().any(|e| e.0 == 4) && p.effects.iter().any(|e| e.0 == 5), "deflect_remove matches subtype AND value");
    // creator_sweep removes consecutive remaining creator effects cleanly.
    p.effects.push((6, ty::AC_UP, 0x99, [1, 0, 0, 0]));
    properties::creator_sweep(&mut p, 1, 0x99).unwrap();
    assert!(p.effects.is_empty(), "creator_sweep must remove all consecutive effects from creator 0x99");
}
