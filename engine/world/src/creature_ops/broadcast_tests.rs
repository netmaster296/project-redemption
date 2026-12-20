use std::collections::HashMap;

use super::*;

const ME: u32 = 0x10;
const AREA: u32 = 7;

#[derive(Default)]
struct Mock {
    faction: Option<Vec<u32>>,
    clients: HashMap<u32, Client>,
    objects: HashMap<u32, (u32, [f32; 3])>,
    own: (u32, [f32; 3]),
    area: u32,
    creatures: Vec<u32>,
    player: u32,
    rolls: Vec<i32>,
    spell: SpellView,
    places: HashMap<u32, [f32; 3]>,
    range: f32,
    calls: Vec<String>,
}

impl Mock {
    /// Three faction members with players: one near (5 m), one in the area 40 m away, one in
    /// another area; a member without a client.
    fn party() -> Mock {
        let mut m = Mock { faction: Some(vec![0x20, 0x21, 0x22, 0x23]), own: (AREA, [0.0; 3]), area: 0xa000, ..Mock::default() };
        for (id, handle, player, at) in [(0x20, 0x100, 1, (AREA, [3.0, 4.0, 0.0])), (0x21, 0x101, 2, (AREA, [40.0, 0.0, 0.0])), (0x22, 0x102, 3, (AREA + 1, [0.0; 3]))] {
            m.clients.insert(id, Client { handle, player_id: player });
            m.objects.insert(handle, at);
        }
        m
    }

    fn sent(&self) -> Vec<String> {
        self.calls.clone()
    }
}

impl Clients for Mock {
    fn id(&mut self) -> Answer<u32> {
        Ok(ME)
    }
    fn has_faction(&mut self) -> Answer<bool> {
        Ok(self.faction.is_some())
    }
    fn faction_members(&mut self) -> Answer<Vec<u32>> {
        self.faction.clone().ok_or(super::super::Left("no faction"))
    }
    fn client_of(&mut self, id: u32) -> Answer<Option<Client>> {
        Ok(self.clients.get(&id).copied())
    }
    fn player_object(&mut self, client: Client) -> Answer<Option<(u32, [f32; 3])>> {
        Ok(self.objects.get(&client.handle).copied())
    }
    fn own_place(&mut self) -> Answer<(u32, [f32; 3])> {
        Ok(self.own)
    }
    fn send_cc(&mut self, player_id: u32, kind: u8, data: &Message) -> Answer<()> {
        self.calls.push(format!("cc {player_id} {kind:#x} {:?}", data.ints));
        Ok(())
    }
    fn voice_chat(&mut self, client: Client, object: u32, which: u8) -> Answer<()> {
        self.calls.push(format!("voice {:#x} {object:#x} {which}", client.handle));
        Ok(())
    }
    fn area(&mut self) -> Answer<u32> {
        Ok(self.area)
    }
    fn area_creatures(&mut self, _area: u32) -> Answer<Vec<u32>> {
        Ok(self.creatures.clone())
    }
    fn player_creature_id(&mut self) -> Answer<u32> {
        Ok(self.player)
    }
    fn rand(&mut self) -> Answer<i32> {
        Ok(self.rolls.remove(0))
    }
    fn spell(&mut self, _spell: u32) -> Answer<SpellView> {
        Ok(self.spell)
    }
    fn clear_witnesses(&mut self) -> Answer<()> {
        self.calls.push("witnesses cleared".into());
        Ok(())
    }
    fn creature_place(&mut self, id: u32) -> Answer<Option<[f32; 3]>> {
        Ok(self.places.get(&id).copied())
    }
    fn witness_range(&mut self) -> Answer<f32> {
        Ok(self.range)
    }
    fn add_witness(&mut self, id: u32) -> Answer<()> {
        self.calls.push(format!("witness {id:#x}"));
        Ok(())
    }
    fn visible_element(&mut self, of: u32) -> Answer<()> {
        self.calls.push(format!("visible element {of:#x}"));
        Ok(())
    }
}

fn data() -> Message {
    Message::new(0).int(0, 5)
}

#[test]
fn the_faction_broadcasts_reach_the_near_players_with_their_kinds() {
    let cases: [(&str, fn(&mut Mock, &Message) -> Answer<()>, u8); 7] = [
        ("combat 0", |m, d| combat_message(m, d, 0), 3),
        ("combat 1", |m, d| combat_message(m, d, 1), 2),
        ("kill", kill_message, 4),
        ("floaty", broadcast_floaty_data, 0xb),
        ("summary", attack_summary, 0x12),
        ("feedback", |m, d| combat_feedback(m, 0x17, d), 0x17),
        ("poison", poison_message, 0x1b),
    ];
    for (name, f, kind) in cases {
        let mut m = Mock::party();
        f(&mut m, &data()).unwrap();
        assert_eq!(m.sent(), [format!("cc 1 {kind:#x} [5]")], "{name}");
    }
}

#[test]
fn the_area_broadcasts_have_no_range() {
    let mut m = Mock::party();
    broadcast_stealth_detection_data(&mut m, &data()).unwrap();
    assert_eq!(m.sent(), ["cc 1 0x10 [5]", "cc 2 0x10 [5]"]);
    let mut m = Mock::party();
    area_message(&mut m, &data()).unwrap();
    assert_eq!(m.sent(), ["cc 1 0x13 [5]", "cc 2 0x13 [5]"]);
}

#[test]
fn only_the_guarded_broadcasts_survive_a_creature_without_a_faction() {
    let guarded: [fn(&mut Mock, &Message) -> Answer<()>; 3] = [kill_message, attack_summary, poison_message];
    for f in guarded {
        let mut m = Mock::party();
        m.faction = None;
        f(&mut m, &data()).unwrap();
        assert!(m.calls.is_empty());
    }
    let mut m = Mock::party();
    m.faction = None;
    assert!(combat_message(&mut m, &data(), 0).is_err());
    assert!(broadcast_floaty_data(&mut m, &data()).is_err());
}

#[test]
fn the_own_player_broadcasts() {
    // BroadcastSkillData: kind 9 (`push 9`) to GetClientObjectByObjectId(+4); BroadcastSavingThrowData kind 7.
    let mut m = Mock::party();
    m.clients.insert(ME, Client { handle: 0x200, player_id: 9 });
    broadcast_skill_data(&mut m, Some(data())).unwrap();
    broadcast_saving_throw_data(&mut m, &data()).unwrap();
    assert_eq!(m.sent(), ["cc 9 0x9 [5]", "cc 9 0x7 [5]"]);
    // No client: nothing sent (the skill data is still deleted).
    let mut m = Mock::party();
    broadcast_skill_data(&mut m, Some(data())).unwrap();
    broadcast_saving_throw_data(&mut m, &data()).unwrap();
    assert!(m.calls.is_empty());
}

#[test]
fn thirty_metres_is_inside_and_a_hair_more_is_not() {
    // `fcompp` of 900.0 against the stored dotProd, `test ah, 1; jne`: equal is within.
    assert!(super::super::within_30m([30.0, 0.0, 0.0], [0.0; 3]));
    assert!(!super::super::within_30m([30.000_002, 0.0, 0.0], [0.0; 3]));
    assert!(super::super::within_30m([18.0, 24.0, 0.0], [0.0; 3]));
    assert!(!super::super::within_30m([f32::NAN, 0.0, 0.0], [0.0; 3]), "unordered: C0 set, skipped");
}

#[test]
fn the_battle_cry_is_rand_mod_5_plus_one() {
    // : _rand, cdq, idiv 5; 0..3 give 1..4, the rest 5.
    assert_eq!([0, 1, 2, 3, 4, 5, 9, 32767].map(battle_cry), [1, 2, 3, 4, 5, 1, 5, 3]);
    let mut m = Mock::party();
    m.player = 0x20;
    m.rolls = vec![7];
    broadcast_battle_cry(&mut m).unwrap();
    assert_eq!(m.sent(), ["voice 0x100 0x10 3"]);
    // The player too far: no rand call (the roll stays).
    let mut m = Mock::party();
    m.player = 0x21;
    m.rolls = vec![7];
    broadcast_battle_cry(&mut m).unwrap();
    assert!(m.calls.is_empty());
    assert_eq!(m.rolls, [7]);
    // No area: nothing.
    let mut m = Mock::party();
    m.area = 0;
    m.player = 0x20;
    broadcast_battle_cry(&mut m).unwrap();
    assert!(m.calls.is_empty());
}

#[test]
fn the_voice_chat_goes_to_the_areas_players_nearby() {
    // The area's list, each one's client and object, the range; the CSWSPlayer itself
    // is the first argument, the creature's id the second.
    let mut m = Mock::party();
    m.creatures = vec![0x22, 0x21, 0x23, 0x20];
    broadcast_voice_chat(&mut m, 0x2a).unwrap();
    assert_eq!(m.sent(), ["voice 0x100 0x10 42"]);
}

#[test]
fn the_spell_witnesses_are_the_creatures_within_the_rules_range() {
    // : (the list emptied), then for each creature of the area within the
    // range (`test ah, 5; jp`: equal is in), (appended).
    let mut m = Mock { area: 0xa000, own: (AREA, [0.0; 3]), range: 10.0, creatures: vec![1, 2, 3, 4], ..Mock::default() };
    m.places = HashMap::from([(1, [10.0, 0.0, 0.0]), (2, [10.000_001, 0.0, 0.0]), (4, [0.0, 6.0, 8.0])]);
    spell_witnesses(&mut m, 0x55, 0x30).unwrap();
    assert_eq!(m.calls, ["witnesses cleared", "witness 0x1", "witness 0x4"]);
    m.calls.clear();
    m.spell = SpellView { byte_14c: 1, dword_150: 0 };
    spell_witnesses(&mut m, 0x55, 0x30).unwrap();
    assert_eq!(m.calls, ["witnesses cleared", "visible element 0x1", "visible element 0x4"]);
    // No area: the list is left alone.
    let mut m = Mock::default();
    spell_witnesses(&mut m, 0x55, 0x30).unwrap();
    assert!(m.calls.is_empty());
    assert!(within_range([f32::NAN, 0.0, 0.0], [0.0; 3], 10.0), "unordered passes `jp`");
    let w = witness_message(ME, 0x55, 0x30);
    assert_eq!((w.objects, w.ints), (vec![ME, 0x7f00_0000, 0x30], vec![0x55, 0, 1]));
}

/// The other creature of a pair: a second faction (one member with player 7, near).
impl OtherClients for Mock {
    fn with_creature(&mut self, id: u32, f: &mut dyn FnMut(&mut dyn Clients) -> Answer<()>) -> Answer<bool> {
        self.calls.push(format!("creature {id:#x}"));
        if id != 0x40 {
            return Ok(false);
        }
        let mut other = Mock { faction: Some(vec![0x41]), own: (AREA, [0.0; 3]), ..Mock::default() };
        other.clients.insert(0x41, Client { handle: 0x300, player_id: 7 });
        other.objects.insert(0x300, (AREA, [1.0, 0.0, 0.0]));
        f(&mut other)?;
        self.calls.extend(other.calls);
        Ok(true)
    }
}

#[test]
fn the_feedback_pairs_send_from_both_creatures() {
    let kinds: Vec<u8> = FEEDBACK_PAIRS.iter().map(|p| p.1).collect();
    assert_eq!(kinds, [0x14, 0x15, 0x16, 0x17, 0x19, 0x1a]);
    for (i, (address, _)) in FEEDBACK_PAIRS.iter().enumerate() {
        assert_eq!(*address, 0x0057_a240 + 0x50 * i as u32, "76-byte functions padded to 0x50");
    }
    let mut m = Mock::party();
    combat_feedback_pair(&mut m, 0x19, 0x40, &data()).unwrap();
    assert_eq!(m.sent(), ["cc 1 0x19 [5]", "creature 0x40", "cc 7 0x19 [5]"]);
    // No such creature: the attacker's side only.
    let mut m = Mock::party();
    combat_feedback_pair(&mut m, 0x14, 0x99, &data()).unwrap();
    assert_eq!(m.sent(), ["cc 1 0x14 [5]", "creature 0x99"]);
    // A creature without a faction: tests GetFaction, nothing from it, the lookup still made.
    let mut m = Mock::party();
    m.faction = None;
    combat_feedback_pair(&mut m, 0x1a, 0x40, &data()).unwrap();
    assert_eq!(m.sent(), ["creature 0x40", "cc 7 0x1a [5]"]);
}
