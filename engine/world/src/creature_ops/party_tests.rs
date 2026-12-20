use std::collections::HashMap;

use super::*;

const ME: u32 = 0x10;

#[derive(Default)]
struct Mock {
    in_party: u32,
    follow: bool,
    ai: u32,
    gui: i32,
    variation: u8,
    stack: i32,
    x298: i32,
    counts: HashMap<i32, i32>,
    deck: u32,
    clothes: u32,
    exists: Vec<u32>,
    loads: bool,
    held: bool,
    misfit: u32,
    items: Vec<Option<u32>>,
    props: HashMap<(u32, u32), Option<i32>>,
    saved: u32,
    saved_at: [f32; 3],
    at: [f32; 3],
    client_creature: bool,
    calls: Vec<String>,
}

impl Mock {
    fn did(&mut self, s: String) -> Answer<()> {
        self.calls.push(s);
        Ok(())
    }
}

impl Membership for Mock {
    fn id(&mut self) -> Answer<u32> {
        Ok(ME)
    }
    fn in_party(&mut self) -> Answer<u32> {
        Ok(self.in_party)
    }
    fn set_in_party_field(&mut self, value: u32) -> Answer<()> {
        self.in_party = value;
        self.did(format!("= {value}"))
    }
    fn set_puppet_field(&mut self, value: u32) -> Answer<()> {
        self.did(format!("= {value}"))
    }
    fn has_follow_info(&mut self) -> Answer<bool> {
        Ok(self.follow)
    }
    fn new_follow_info(&mut self) -> Answer<()> {
        self.follow = true;
        self.did("new follow info".into())
    }
    fn delete_follow_info(&mut self) -> Answer<()> {
        self.follow = false;
        self.did("delete follow info".into())
    }
    fn ai_level(&mut self) -> Answer<u32> {
        Ok(self.ai)
    }
    fn set_ai_level(&mut self, level: u32) -> Answer<()> {
        self.ai = level;
        self.did(format!("SetAILevel {level}"))
    }
    fn gui_slot(&mut self) -> Answer<i32> {
        Ok(self.gui)
    }
    fn item_variation(&mut self, _item: u32) -> Answer<u8> {
        Ok(self.variation)
    }
    fn item_stack(&mut self, _item: u32) -> Answer<i32> {
        Ok(self.stack)
    }
    fn item_298(&mut self, _item: u32) -> Answer<i32> {
        Ok(self.x298)
    }
    fn pazaak_count(&mut self, slot: i32) -> Answer<i32> {
        Ok(self.counts.get(&slot).copied().unwrap_or(0))
    }
    fn set_pazaak_count(&mut self, slot: i32, value: i32) -> Answer<()> {
        self.counts.insert(slot, value);
        self.did(format!("cards[{slot}] = {value}"))
    }
    fn find_with_base_item(&mut self, repo: Repo, base: u32) -> Answer<u32> {
        self.calls.push(format!("{repo:?} FindItemWithBaseItemType {base:#x} 0"));
        Ok(self.deck)
    }
    fn find_with_tag(&mut self, repo: Repo, tag: &[u8]) -> Answer<u32> {
        self.calls.push(format!("{repo:?} FindItemWithTag {}", String::from_utf8_lossy(tag)));
        Ok(self.clothes)
    }
    fn item_exists(&mut self, id: u32) -> Answer<bool> {
        Ok(self.exists.contains(&id))
    }
    fn construct_item(&mut self) -> Answer<u32> {
        self.calls.push("new CSWSItem".into());
        Ok(0x300)
    }
    fn load_template(&mut self, item: u32, template: &[u8]) -> Answer<bool> {
        self.calls.push(format!("{item:#x} LoadFromTemplate {}", String::from_utf8_lossy(template)));
        Ok(self.loads)
    }
    fn delete_item(&mut self, item: u32) -> Answer<()> {
        self.did(format!("delete {item:#x}"))
    }
    fn mark_item(&mut self, item: u32) -> Answer<()> {
        self.did(format!("{item:#x} |= 8"))
    }
    fn set_possessor(&mut self, item: u32, possessor: u32) -> Answer<()> {
        self.did(format!("{item:#x} {possessor:#x}"))
    }
    fn repo_add(&mut self, repo: Repo, item: u32) -> Answer<()> {
        self.did(format!("{repo:?} AddItem {item:#x} 1 0 1"))
    }
    fn repo_holds(&mut self, _repo: Repo, _item: u32) -> Answer<bool> {
        Ok(self.held)
    }
    fn repo_remove(&mut self, repo: Repo, item: u32) -> Answer<()> {
        self.did(format!("{repo:?} RemoveItem {item:#x}"))
    }
    fn equip(&mut self, slot: u32, item: u32) -> Answer<()> {
        self.did(format!("{slot} {item:#x} 1 0 0"))
    }
    fn misfit(&mut self) -> Answer<u32> {
        Ok(self.misfit)
    }
    fn set_misfit(&mut self, value: u32) -> Answer<()> {
        self.did(format!("= {value}"))
    }
    fn repo_items(&mut self, _repo: Repo) -> Answer<Vec<Option<u32>>> {
        Ok(self.items.clone())
    }
    fn has_property(&mut self, item: u32, property: u32) -> Answer<bool> {
        Ok(self.props.contains_key(&(item, property)))
    }
    fn property_value(&mut self, item: u32, property: u32) -> Answer<Option<i32>> {
        Ok(self.props.get(&(item, property)).copied().flatten())
    }
    fn item_name(&mut self, item: u32) -> Answer<Vec<u8>> {
        Ok(format!("card {item}").into_bytes())
    }
    fn item_icon(&mut self, _item: u32) -> Answer<[u8; 16]> {
        Ok([b'i'; 16])
    }
    fn run_end_dialogue(&mut self) -> Answer<()> {
        self.did("RunScript OnEndDialogue 0x10 1".into())
    }
    fn saved_place(&mut self) -> Answer<u32> {
        Ok(self.saved)
    }
    fn clear_saved_place(&mut self) -> Answer<()> {
        self.did("= 0".into())
    }
    fn saved_position(&mut self) -> Answer<[f32; 3]> {
        Ok(self.saved_at)
    }
    fn saved_facing(&mut self) -> Answer<[f32; 3]> {
        Ok([0.0, 1.0, 0.0])
    }
    fn position(&mut self) -> Answer<[f32; 3]> {
        Ok(self.at)
    }
    fn set_orientation(&mut self, facing: [f32; 3]) -> Answer<()> {
        self.did(format!("SetOrientation {facing:?}"))
    }
    fn has_client_creature(&mut self) -> Answer<bool> {
        Ok(self.client_creature)
    }
    fn client_set_facing(&mut self, facing: [f32; 3]) -> Answer<()> {
        self.did(format!("client {facing:?}"))
    }
}

#[test]
fn set_in_party_and_the_ai_level() {
    // : first; update 0 stops; a member: follow info (`push 0x3c`) when none
    // SetAILevel(4) when not 4; out: delete, SetAILevel(2) when not 2.
    let mut m = Mock::default();
    set_in_party(&mut m, 1, 0).unwrap();
    assert_eq!(m.calls, ["= 1"]);
    let mut m = Mock::default();
    set_in_party(&mut m, 1, 1).unwrap();
    set_in_party(&mut m, 1, 1).unwrap();
    set_in_party(&mut m, 0, 1).unwrap();
    assert_eq!(m.calls, ["= 1", "new follow info", "SetAILevel 4", "= 1", "= 0", "delete follow info", "SetAILevel 2"]);
    let mut m = Mock::default();
    set_puppet_in_party(&mut m, 1).unwrap();
    set_puppet_in_party(&mut m, 0).unwrap();
    assert_eq!(m.calls, ["= 1", "SetAILevel 4", "= 0", "SetAILevel 2"]);
}

#[test]
fn the_repository_choice() {
    for (in_party, party, gui, want) in [(0, 1, -1, Repo::Own), (1, 0, -1, Repo::Own), (1, 1, -1, Repo::Party), (0, 0, 3, Repo::Party)] {
        let mut m = Mock { in_party, gui, ..Mock::default() };
        assert_eq!(item_repository(&mut m, party).unwrap(), want);
    }
}

#[test]
fn the_pazaak_slots() {
    // (v + 0xb) % 0x12 for 1..=0x12, the jump table at for 0x13..=0x17.
    let got: Vec<i32> = [0u8, 1, 6, 7, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0xff].iter().map(|&v| pazaak_slot(v)).collect();
    assert_eq!(got, [0, 12, 17, 0, 11, 0x16, 0x13, 0x12, 0x14, 0x15, 0, 0]);
}

#[test]
fn add_pazaak_card_counts_and_gives_a_side_deck() {
    let mut m = Mock { variation: 1, stack: 3, deck: 0x7f00_0000, gui: 5, ..Mock::default() };
    m.counts.insert(12, 2);
    add_pazaak_card(&mut m, 0x200).unwrap();
    assert_eq!(
        m.calls,
        ["cards[12] = 5", "Party FindItemWithBaseItemType 0x2b 0", "new CSWSItem", "0x300 LoadFromTemplate g_I_PazSidebd001", "Party AddItem 0x300 1 0 1"]
    );
    // A deck already: no new item.
    let mut m = Mock { variation: 1, stack: 3, deck: 0x44, ..Mock::default() };
    add_pazaak_card(&mut m, 0x200).unwrap();
    assert_eq!(m.calls.len(), 2);
}

#[test]
fn taking_cards_back_uses_variation_minus_one() {
    let mut m = Mock { variation: 4, stack: 5, ..Mock::default() };
    m.counts.insert(3, 2);
    assert_eq!(take_pazaak_cards(&mut m, 0x200).unwrap(), 2);
    assert_eq!(m.counts[&3], 0);
    m.counts.insert(3, 9);
    assert_eq!(take_pazaak_cards(&mut m, 0x200).unwrap(), 5);
    assert_eq!(m.counts[&3], 4);
}

#[test]
fn the_deck_lists() {
    let mut m = Mock { items: vec![Some(1), Some(2), Some(3)], stack: 2, x298: 4, ..Mock::default() };
    m.props = HashMap::from([((1, 0x25), Some(1)), ((2, 0x25), Some(0)), ((3, 0x35), Some(7))]);
    let side = deck_entries(&mut m, 1).unwrap();
    assert_eq!(side, [DeckEntry { name: b"card 1".to_vec(), id: 0x4000_0001, icon: [b'i'; 16], count: Some(4) }]);
    let main = deck_entries(&mut m, 0).unwrap();
    assert_eq!(main, [DeckEntry { name: b"card 3".to_vec(), id: 0x4000_0003, icon: [b'i'; 16], count: None }]);
    assert!(deck_entries(&mut m, 2).unwrap().is_empty());
    m.items.push(None);
    assert!(deck_entries(&mut m, 1).is_err());
}

#[test]
fn the_forced_clothes() {
    let mut m = Mock::default();
    force_equip_clothing(&mut m).unwrap();
    assert!(m.calls.is_empty());
    let mut m = Mock { misfit: 1, gui: -1, clothes: 0x55, exists: vec![0x55], held: true, ..Mock::default() };
    force_equip_clothing(&mut m).unwrap();
    assert_eq!(m.calls, ["Own FindItemWithTag g_a_clothes01", "Own RemoveItem 0x55", "2 0x55 1 0 0", "= 0"]);
    let mut m = Mock { misfit: 1, gui: -1, clothes: 0x7f00_0000, loads: true, ..Mock::default() };
    force_equip_clothing(&mut m).unwrap();
    assert_eq!(
        m.calls,
        [
            "Own FindItemWithTag g_a_clothes01",
            "new CSWSItem",
            "0x300 LoadFromTemplate g_a_clothes01",
            "0x300 |= 8",
            "0x300 0x10",
            "2 0x300 1 0 0",
            "= 0",
        ]
    );
    let mut m = Mock { misfit: 1, clothes: 0x7f00_0000, loads: false, ..Mock::default() };
    force_equip_clothing(&mut m).unwrap();
    assert_eq!(m.calls[2..], ["0x300 LoadFromTemplate g_a_clothes01", "delete 0x300", "= 0"]);
}

#[test]
fn the_end_of_a_conversation_turns_a_member_back() {
    let mut m = Mock::default();
    end_dialogue(&mut m).unwrap();
    assert_eq!(m.calls, ["RunScript OnEndDialogue 0x10 1"]);
    let mut m = Mock { saved: 1, saved_at: [1.0, 2.0, 0.0], at: [1.0, 2.0, 0.0], client_creature: true, ..Mock::default() };
    end_dialogue(&mut m).unwrap();
    assert_eq!(m.calls, ["RunScript OnEndDialogue 0x10 1", "= 0", "SetOrientation [0.0, 1.0, 0.0]", "client [0.0, 1.0, 0.0]"]);
    let mut m = Mock { saved: 1, saved_at: [1.0, 2.0, 0.0], at: [1.0, 2.5, 0.0], ..Mock::default() };
    end_dialogue(&mut m).unwrap();
    assert_eq!(m.calls, ["RunScript OnEndDialogue 0x10 1", "= 0"]);
}
