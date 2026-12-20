use std::collections::HashMap;

use super::*;
use crate::creature_ops::{EffectView, NewEffect};

const ME: u32 = 0x10;
const OLD: u32 = 0xa000;
const NEW: u32 = 0xb000;

/// Records every call that changes something (the reads answer from the fields).
struct Mock {
    client: bool,
    area: u32,
    ids: HashMap<u32, u32>,
    players: HashMap<u32, i32>,
    aoes: Vec<u32>,
    module: Vec<u8>,
    race: u16,
    effects: Vec<EffectView>,
    last_area: u32,
    ai_level: u32,
    load_from_save: bool,
    creatures: HashMap<u32, Vec<u32>>,
    gone: Vec<u32>,
    visible: HashMap<u32, u8>,
    calls: Vec<String>,
}

impl Mock {
    fn new(area: u32) -> Mock {
        Mock {
            client: false,
            area,
            ids: HashMap::from([(OLD, 1), (NEW, 2)]),
            players: HashMap::from([(OLD, 1), (NEW, 1)]),
            aoes: Vec::new(),
            module: b"203TEL".to_vec(),
            race: 6,
            effects: Vec::new(),
            last_area: 1,
            ai_level: 0,
            load_from_save: false,
            creatures: HashMap::new(),
            gone: Vec::new(),
            visible: HashMap::new(),
            calls: Vec::new(),
        }
    }

    fn did(&mut self, s: String) -> Answer<()> {
        self.calls.push(s);
        Ok(())
    }
}

impl AreaLife for Mock {
    fn has_client(&mut self) -> Answer<bool> {
        Ok(self.client)
    }
    fn area(&mut self) -> Answer<u32> {
        Ok(self.area)
    }
    fn area_object_id(&mut self, area: u32) -> Answer<u32> {
        Ok(self.ids[&area])
    }
    fn area_players(&mut self, area: u32) -> Answer<i32> {
        Ok(self.players[&area])
    }
    fn has_ai_master(&mut self) -> Answer<bool> {
        Ok(true)
    }
    fn aoe_ids(&mut self) -> Answer<Vec<u32>> {
        Ok(self.aoes.clone())
    }
    fn is_aoe(&mut self, id: u32) -> Answer<bool> {
        Ok(id != 0x999)
    }
    fn aoe_add_to_area(&mut self, id: u32, area: u32, at: [f32; 3]) -> Answer<()> {
        self.did(format!("aoe {id:#x} AddToArea {area:#x} {at:?} 1"))
    }
    fn aoe_remove_from_area(&mut self, id: u32) -> Answer<()> {
        self.did(format!("aoe {id:#x} RemoveFromArea"))
    }
    fn module_name(&mut self) -> Answer<Vec<u8>> {
        Ok(self.module.clone())
    }
    fn race(&mut self) -> Answer<u16> {
        Ok(self.race)
    }
    fn effects(&mut self) -> Answer<Vec<EffectView>> {
        Ok(self.effects.clone())
    }
    fn remove_effect_by_id(&mut self, id: u64) -> Answer<()> {
        self.effects.retain(|e| e.id != id);
        self.did(format!("RemoveEffectById {id:#x}"))
    }
    fn apply_effect(&mut self, effect: NewEffect) -> Answer<()> {
        self.did(format!("ApplyEffect type {} duration {} creator {:#x} ints {:?}", effect.kind, effect.duration_type, effect.creator, effect.ints))
    }
    fn last_area_id(&mut self) -> Answer<u32> {
        Ok(self.last_area)
    }
    fn set_last_place(&mut self, area_id: u32, at: [f32; 3]) -> Answer<()> {
        self.last_area = area_id;
        self.did(format!("last place {area_id} {at:?}, = 0"))
    }
    fn has_message(&mut self) -> Answer<bool> {
        Ok(true)
    }
    fn send_client_area(&mut self, area: u32, at: [f32; 3]) -> Answer<()> {
        self.did(format!("SendServerToPlayerArea_ClientArea {area:#x} {at:?}"))
    }
    fn set_area(&mut self, area: u32) -> Answer<()> {
        self.area = area;
        self.did(format!("SetArea {area:#x}"))
    }
    fn set_position(&mut self, at: [f32; 3], a: u32, b: u32, c: u32) -> Answer<()> {
        self.did(format!("SetPosition {at:?} {a} {b} {c}"))
    }
    fn area_add_object(&mut self, area: u32, flag: u32) -> Answer<()> {
        self.did(format!("{area:#x} AddObjectToArea {ME:#x} {flag}"))
    }
    fn area_remove_object(&mut self, area: u32) -> Answer<()> {
        self.did(format!("{area:#x} RemoveObjectFromArea {ME:#x}"))
    }
    fn ai_level(&mut self) -> Answer<u32> {
        Ok(self.ai_level)
    }
    fn set_ai_level(&mut self, level: u32) -> Answer<()> {
        self.ai_level = level;
        self.did(format!("SetAILevel {level}"))
    }
    fn load_from_save(&mut self) -> Answer<bool> {
        Ok(self.load_from_save)
    }
    fn update_subareas(&mut self, area_id: u32, events: u32) -> Answer<()> {
        self.did(format!("{area_id} {events}"))
    }
    fn clear_visible_list(&mut self) -> Answer<()> {
        self.did("ClearVisibleList".into())
    }
    fn area_creatures(&mut self, area: u32) -> Answer<Vec<u32>> {
        Ok(self.creatures.get(&area).cloned().unwrap_or_default())
    }
    fn creature_exists(&mut self, id: u32) -> Answer<bool> {
        Ok(!self.gone.contains(&id))
    }
    fn visible_flags(&mut self, of: u32) -> Answer<Option<u8>> {
        Ok(self.visible.get(&of).copied())
    }
    fn perception_event(&mut self, to: u32, kind: i32) -> Answer<()> {
        self.did(format!("AddEventDeltaTime 0 0 {ME:#x} {to:#x} 10 [1, int {kind}, object {ME:#x}]"))
    }
    fn remove_from_visible_list(&mut self, of: u32) -> Answer<()> {
        self.did(format!("{of:#x} RemoveFromVisibleList {ME:#x}"))
    }
}

const AT: [f32; 3] = [1.0, 2.0, 3.0];

#[test]
fn remove_from_area_in_no_area_only_clears() {
    // : GetArea 0 skips RemoveObjectFromArea; ClearVisibleList; GetArea 0 skips the
    // perceivers; SetArea(0); SetPosition((0, 0, 0), 1, 1, 0).
    let mut m = Mock::new(0);
    remove_from_area(&mut m, 0).unwrap();
    assert_eq!(m.calls, ["ClearVisibleList", "SetArea 0x0", "SetPosition [0.0, 0.0, 0.0] 1 1 0"]);
}

#[test]
fn remove_from_area_tells_who_heard_then_who_saw() {
    // : (flags >> 1) & 1 queues kind 1, then flags & 1
    // kind 3, then RemoveFromVisibleList; a creature
    // GetCreatureByGameObjectID doesn't answer, or with no entry, is skipped.
    let mut m = Mock::new(OLD);
    m.creatures.insert(OLD, vec![0x20, 0x21, 0x22, 0x23]);
    m.visible = HashMap::from([(0x20, HEARD | SEEN), (0x21, SEEN | 0x10), (0x22, 0)]);
    m.gone = vec![0x23];
    m.aoes = vec![0x50, 0x999];
    remove_from_area(&mut m, 0).unwrap();
    assert_eq!(
        m.calls,
        [
            "0xa000 RemoveObjectFromArea 0x10",
            "ClearVisibleList",
            "AddEventDeltaTime 0 0 0x10 0x20 10 [1, int 1, object 0x10]",
            "AddEventDeltaTime 0 0 0x10 0x20 10 [1, int 3, object 0x10]",
            "0x20 RemoveFromVisibleList 0x10",
            "AddEventDeltaTime 0 0 0x10 0x21 10 [1, int 3, object 0x10]",
            "0x21 RemoveFromVisibleList 0x10",
            "0x22 RemoveFromVisibleList 0x10",
            "aoe 0x50 RemoveFromArea",
            "SetArea 0x0",
            "SetPosition [0.0, 0.0, 0.0] 1 1 0",
        ]
    );
}

#[test]
fn a_quiet_removal_tells_no_one() {
    let mut m = Mock::new(OLD);
    m.creatures.insert(OLD, vec![0x20]);
    m.visible.insert(0x20, SEEN);
    remove_from_area(&mut m, 1).unwrap();
    assert_eq!(m.calls, ["0xa000 RemoveObjectFromArea 0x10", "SetArea 0x0", "SetPosition [0.0, 0.0, 0.0] 1 1 0"]);
}

#[test]
fn a_creature_placed_in_its_own_area_is_not_removed_or_added_again() {
    // : GetArea == area and reload 0 skip RemoveFromArea; the same skips
    // AddObjectToArea; level 0 with players goes to 1; subareas with events (not from a save).
    let mut m = Mock::new(OLD);
    m.aoes = vec![0x50];
    add_to_area(&mut m, ME, OLD, AT, 0, 1).unwrap();
    assert_eq!(
        m.calls,
        [
            "aoe 0x50 AddToArea 0xa000 [1.0, 2.0, 3.0] 1",
            "SetPosition [1.0, 2.0, 3.0] 1 1 0",
            "SetArea 0xa000",
            "SetAILevel 1",
            "1 1",
        ]
    );
}

#[test]
fn a_creature_entering_another_area_leaves_its_own_first() {
    // RemoveFromArea(0), then AddObjectToArea(id, reload == 0) (`sete al`
    // at ). No subareas when the last argument is 0; a save's load passes events 0.
    let mut m = Mock::new(OLD);
    m.ai_level = 1;
    m.players.insert(NEW, 0);
    add_to_area(&mut m, ME, NEW, AT, 0, 0).unwrap();
    assert_eq!(
        m.calls,
        [
            "0xa000 RemoveObjectFromArea 0x10",
            "ClearVisibleList",
            "SetArea 0x0",
            "SetPosition [0.0, 0.0, 0.0] 1 1 0",
            "SetPosition [1.0, 2.0, 3.0] 1 1 0",
            "0xb000 AddObjectToArea 0x10 1",
            "SetArea 0xb000",
            "SetAILevel 0",
        ]
    );
    let mut m = Mock::new(OLD);
    m.load_from_save = true;
    add_to_area(&mut m, ME, OLD, AT, 0, 1).unwrap();
    assert_eq!(m.calls.last().unwrap(), "1 0");
}

#[test]
fn a_reload_removes_and_adds_with_flag_0() {
    // reload 1: RemoveFromArea(0) even in its own area, and AddObjectToArea(id, 0).
    let mut m = Mock::new(OLD);
    m.ai_level = 2;
    add_to_area(&mut m, ME, OLD, AT, 1, 0).unwrap();
    assert!(m.calls.contains(&"0xa000 AddObjectToArea 0x10 0".to_string()), "{:?}", m.calls);
    assert_eq!(m.calls[0], "0xa000 RemoveObjectFromArea 0x10");
    assert!(!m.calls.iter().any(|c| c.starts_with("SetAILevel")), "level 2 stays");
}

#[test]
fn no_area_is_a_removal_that_still_moves_the_areas_of_effect() {
    let mut m = Mock::new(OLD);
    m.aoes = vec![0x50];
    add_to_area(&mut m, ME, 0, AT, 0, 1).unwrap();
    assert_eq!(
        m.calls,
        [
            "0xa000 RemoveObjectFromArea 0x10",
            "ClearVisibleList",
            "aoe 0x50 RemoveFromArea",
            "SetArea 0x0",
            "SetPosition [0.0, 0.0, 0.0] 1 1 0",
            "aoe 0x50 AddToArea 0x0 [1.0, 2.0, 3.0] 1",
        ]
    );
}

#[test]
fn a_player_entering_an_area_that_isnt_its_last_waits_for_its_client() {
    let mut m = Mock::new(OLD);
    m.client = true;
    add_to_area(&mut m, ME, NEW, AT, 0, 1).unwrap();
    assert_eq!(
        &m.calls[4..],
        [
            "last place 2 [1.0, 2.0, 3.0], = 0",
            "SendServerToPlayerArea_ClientArea 0xb000 [1.0, 2.0, 3.0]",
            "SetArea 0x0",
            "SetPosition [1.0, 2.0, 3.0] 0 1 0",
        ]
    );
    // Its last area already: placed as any creature.
    let mut m = Mock::new(OLD);
    m.client = true;
    m.last_area = 2;
    add_to_area(&mut m, ME, NEW, AT, 0, 0).unwrap();
    assert!(m.calls.contains(&"0xb000 AddObjectToArea 0x10 1".to_string()), "{:?}", m.calls);
}

#[test]
fn the_cold_of_261tel() {
    // CompareNoCase("261tel") answers 1 (equal): a creature without the visual gets it (type 30
    // at, duration type 2 at, SetCreator, SetInteger(0, 0x1b5b), ApplyEffect(e, 0, 0)).
    let mut m = Mock::new(NEW);
    m.module = b"261TEL".to_vec();
    add_to_area(&mut m, ME, NEW, AT, 0, 0).unwrap();
    assert_eq!(m.calls[0], "ApplyEffect type 30 duration 2 creator 0x10 ints [(0, 7003)]");
    // One that has it already, or a droid, gets nothing.
    let cold = EffectView { id: 0x77, kind: 30, int0: 0x1b5b, ..EffectView::default() };
    for (race, effects) in [(6, vec![cold]), (5, vec![])] {
        let mut m = Mock::new(NEW);
        m.module = b"261tel".to_vec();
        m.race = race;
        m.effects = effects;
        add_to_area(&mut m, ME, NEW, AT, 0, 0).unwrap();
        assert!(!m.calls.iter().any(|c| c.starts_with("ApplyEffect")), "{:?}", m.calls);
    }
    // Elsewhere the first such visual comes off (RemoveEffectById, then the loop stops); another
    // visual of type 30 stays.
    let other = EffectView { id: 0x76, kind: 30, int0: 0x1b5c, ..EffectView::default() };
    let mut m = Mock::new(NEW);
    m.effects = vec![other, cold, EffectView { id: 0x78, ..cold }];
    add_to_area(&mut m, ME, NEW, AT, 0, 0).unwrap();
    assert_eq!(m.calls[0], "RemoveEffectById 0x77");
    assert_eq!(m.effects.len(), 2);
    // A droid keeps it.
    let mut m = Mock::new(NEW);
    m.race = 5;
    m.effects = vec![cold];
    add_to_area(&mut m, ME, NEW, AT, 0, 0).unwrap();
    assert_eq!(m.effects.len(), 1);
}

#[test]
fn the_cold_visual_is_of_duration_type_2_with_eight_integers() {
    let e = cold_effect(ME);
    assert_eq!((e.kind, e.duration_type, e.flags, e.integers, e.creator), (30, 2, 0, 8, ME));
    assert_eq!(e.ints, [(0, 0x1b5b)]);
}
