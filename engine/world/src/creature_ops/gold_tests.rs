use super::*;
use crate::creature_ops::Left;

const ME: u32 = 0x10;

#[derive(Default)]
struct Mock {
    gold: i32,
    in_party: u32,
    own: [i32; 2],
    party: [i32; 2],
    client: Option<u32>,
    target: Option<Target>,
    calls: Vec<String>,
}

fn slot(c: Counter) -> usize {
    match c {
        Counter::Components => 0,
        Counter::Chemicals => 1,
    }
}

impl Counters for Mock {
    fn id(&mut self) -> Answer<u32> {
        Ok(ME)
    }
    fn gold(&mut self) -> Answer<i32> {
        Ok(self.gold)
    }
    fn set_gold(&mut self, amount: i32) -> Answer<()> {
        self.gold = amount;
        self.calls.push(format!("SetGold {amount}"));
        Ok(())
    }
    fn in_party(&mut self) -> Answer<u32> {
        Ok(self.in_party)
    }
    fn own(&mut self, c: Counter) -> Answer<i32> {
        Ok(self.own[slot(c)])
    }
    fn set_own(&mut self, c: Counter, value: i32) -> Answer<()> {
        self.own[slot(c)] = value;
        self.calls.push(format!("own {c:?} = {value}"));
        Ok(())
    }
    fn party(&mut self, c: Counter) -> Answer<i32> {
        Ok(self.party[slot(c)])
    }
    fn set_party(&mut self, c: Counter, value: i32) -> Answer<()> {
        self.party[slot(c)] = value;
        self.calls.push(format!("party {c:?} = {value}"));
        Ok(())
    }
    fn client_player_id(&mut self) -> Answer<Option<u32>> {
        Ok(self.client)
    }
    fn send_cc(&mut self, player_id: u32, kind: u8, data: &Message) -> Answer<()> {
        self.calls.push(format!("cc {player_id} {kind:#x} ints {:?} objects {:?}", data.ints, data.objects));
        Ok(())
    }
    fn new_item(&mut self, template: &[u8]) -> Answer<u32> {
        self.calls.push(format!("new item {}", String::from_utf8_lossy(template)));
        Ok(0x300)
    }
    fn set_stack_size(&mut self, item: u32, size: u32) -> Answer<()> {
        self.calls.push(format!("{item:#x} stack {size}"));
        Ok(())
    }
    fn set_possessor(&mut self, item: u32, possessor: u32) -> Answer<()> {
        self.calls.push(format!("{item:#x} {possessor:#x} 0 0 INVALID"));
        Ok(())
    }
    fn add_drop_item_actions(&mut self, item: u32, location: u32) -> Answer<()> {
        self.calls.push(format!("AddDropItemActions {item:#x} {location:#x} 1"));
        Ok(())
    }
    fn target(&mut self, _target: u32) -> Answer<Target> {
        self.target.ok_or(Left("no target"))
    }
    fn add_to_repository(&mut self, item: u32) -> Answer<()> {
        self.calls.push(format!("repository AddItem {item:#x} 1 0 1"));
        Ok(())
    }
    fn add_give_item_actions(&mut self, item: u32, target: u32) -> Answer<()> {
        self.calls.push(format!("AddGiveItemActions {item:#x} {target:#x} -1 0"));
        Ok(())
    }
    fn delete_item(&mut self, item: u32) -> Answer<()> {
        self.calls.push(format!("delete {item:#x}"));
        Ok(())
    }
}

#[test]
fn send_feedback_message_puts_the_message_in_integer_9_and_sends_kind_0xb() {
    // : SetInteger(9, message) on the data (a new one when null), then
    // SendServerToPlayerCCMessage(client +4, 0xb, data, 0).
    let mut m = Mock { client: Some(3), ..Mock::default() };
    send_feedback_message(&mut m, 0x52, None).unwrap();
    send_feedback_message(&mut m, 0x94, Some(Message::new(0).int(0, 7).object(0, 0x44))).unwrap();
    assert_eq!(m.calls, ["cc 3 0xb ints [0, 0, 0, 0, 0, 0, 0, 0, 0, 82] objects []", "cc 3 0xb ints [7, 0, 0, 0, 0, 0, 0, 0, 0, 148] objects [68]"]);
    // No client: nothing.
    let mut m = Mock::default();
    send_feedback_message(&mut m, 0x52, None).unwrap();
    assert!(m.calls.is_empty());
}

#[test]
fn add_gold_caps_and_tells_the_gain() {
    // : `cmp total, 0x3b9ac9ff; jle`; the change is total - GetGold before SetGold
    // feedback 0x94 only with feedback 1 and a change.
    let mut m = Mock { gold: 999_999_000, client: Some(1), ..Mock::default() };
    add_gold(&mut m, 5000, 1).unwrap();
    assert_eq!(m.gold, 999_999_999);
    assert_eq!(m.calls, ["SetGold 999999999", "cc 1 0xb ints [999, 0, 0, 0, 0, 0, 0, 0, 0, 148] objects []"]);
    m.calls.clear();
    add_gold(&mut m, 5, 1).unwrap();
    assert_eq!(m.calls, ["SetGold 999999999"], "capped already: no change, no feedback");
    let mut m = Mock { gold: 10, client: Some(1), ..Mock::default() };
    add_gold(&mut m, 5, 2).unwrap();
    assert_eq!(m.calls, ["SetGold 15"], "feedback 2 isn't 1");
    // A negative amount goes through the same path (and the "gain" is negative).
    add_gold(&mut m, -20, 1).unwrap();
    assert_eq!(m.gold, -5);
    assert_eq!(m.calls[2], format!("cc 1 0xb ints [{}, 0, 0, 0, 0, 0, 0, 0, 0, 148] objects []", (-20i32) as u32));
}

#[test]
fn remove_gold_stops_at_zero_and_tells_the_loss() {
    let mut m = Mock { gold: 30, client: Some(1), ..Mock::default() };
    remove_gold(&mut m, 50, 1).unwrap();
    assert_eq!(m.gold, 0);
    assert_eq!(m.calls, ["SetGold 0", "cc 1 0xb ints [30, 0, 0, 0, 0, 0, 0, 0, 0, 149] objects []"]);
}

#[test]
fn the_components_and_chemicals_are_the_party_tables_for_a_member() {
    let mut m = Mock { own: [4, 6], party: [100, 200], client: Some(2), ..Mock::default() };
    assert_eq!((counter(&mut m, Counter::Components).unwrap(), counter(&mut m, Counter::Chemicals).unwrap()), (4, 6));
    add_counter(&mut m, Counter::Components, 3, 1).unwrap();
    m.in_party = 1;
    assert_eq!(counter(&mut m, Counter::Chemicals).unwrap(), 200);
    add_counter(&mut m, Counter::Chemicals, 2_000_000_000, 1).unwrap();
    set_counter(&mut m, Counter::Components, i32::MAX).unwrap();
    assert_eq!(
        m.calls,
        [
            "own Components = 7",
            "cc 2 0xb ints [3, 0, 0, 0, 0, 0, 0, 0, 0, 233] objects []",
            "party Chemicals = 999999999",
            "cc 2 0xb ints [999999799, 0, 0, 0, 0, 0, 0, 0, 0, 234] objects []",
            "party Components = 999999999",
        ]
    );
}

#[test]
fn transfer_gold_by_target() {
    let head = ["new item g_i_credits001", "0x300 stack 40", "0x300 0x10 0 0 INVALID"];
    let mut m = Mock { gold: 40, ..Mock::default() };
    assert_eq!(transfer_gold(&mut m, 0x7f00_0000, 0x1234, 100).unwrap(), 1);
    assert_eq!(m.calls, [&head[..], &["AddDropItemActions 0x300 0x1234 1"]].concat());
    let mut m = Mock { gold: 40, target: Some(Target::Creature), ..Mock::default() };
    assert_eq!(transfer_gold(&mut m, 0x20, 0, 100).unwrap(), 1);
    assert_eq!(m.calls, [&head[..], &["repository AddItem 0x300 1 0 1", "SetGold 0"]].concat());
    // A placeable whose is 0, an item whose base item's isn't: given (-1, 0).
    for t in [Target::Placeable { flag_2a0: 0 }, Target::Item { base_70: 1 }] {
        let mut m = Mock { gold: 40, target: Some(t), ..Mock::default() };
        assert_eq!(transfer_gold(&mut m, 0x20, 0, 100).unwrap(), 1);
        assert_eq!(m.calls.last().unwrap(), "AddGiveItemActions 0x300 0x20 -1 0");
    }
    // Otherwise the item is deleted and the answer is 0.
    for t in [Target::Placeable { flag_2a0: 1 }, Target::Item { base_70: 0 }, Target::Missing, Target::Other] {
        let mut m = Mock { gold: 40, target: Some(t), ..Mock::default() };
        assert_eq!(transfer_gold(&mut m, 0x20, 0, 100).unwrap(), 0);
        assert_eq!(m.calls.last().unwrap(), "delete 0x300");
    }
    let mut m = Mock { gold: 40, ..Mock::default() };
    assert_eq!(transfer_gold(&mut m, 0x20, 0, 0).unwrap(), 0);
    assert!(m.calls.is_empty());
    // A negative gold is a large unsigned one: the amount stays.
    let mut m = Mock { gold: -1, ..Mock::default() };
    transfer_gold(&mut m, 0x7f00_0000, 0, 100).unwrap();
    assert_eq!(m.calls[1], "0x300 stack 100");
}
