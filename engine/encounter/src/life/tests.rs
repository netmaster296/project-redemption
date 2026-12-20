use super::*;
use tsl_world::encounter::EncounterCreature;
use tsl_world::{Encounter, NoRules, ObjectId};

use crate::Slot;

/// Records each call as the engine makes it, with the area it is in.
#[derive(Default)]
struct Mock {
    area: Option<u32>,
    calls: Vec<String>,
    module: bool,
    /// A SetArea that does not take (GetArea still answers none).
    refuses: bool,
}

impl Life for Mock {
    fn area(&mut self) -> Option<u32> {
        self.area
    }
    fn area_removes(&mut self, area: u32) {
        self.calls.push(format!("RemoveObjectFromArea {area:#x}"));
    }
    fn subareas_remove(&mut self, area: u32) {
        self.calls.push(format!("subareas.remove {area:#x}"));
    }
    fn set_area(&mut self, area: Option<u32>) {
        self.calls.push(format!("SetArea {area:x?}"));
        if !self.refuses {
            self.area = area;
        }
    }
    fn set_position(&mut self, at: [f32; 3], a: u32, b: u32, c: u32) {
        self.calls.push(format!("SetPosition {at:?} {a} {b} {c}"));
    }
    fn area_adds(&mut self, area: u32, flag: u32) {
        self.calls.push(format!("AddObjectToArea {area:#x} {flag}"));
    }
    fn subareas_append(&mut self, area: u32) {
        self.calls.push(format!("subareas.append {area:#x}"));
    }
    fn ai_remove(&mut self) {
        self.calls.push("AIMaster.RemoveObject".into());
    }
    fn module(&mut self) -> bool {
        self.module
    }
    fn lookup_remove(&mut self) {
        self.calls.push("RemoveObjectFromLookupTable".into());
    }
    fn free(&mut self, what: Freed) {
        self.calls.push(format!("free {what:?}"));
    }
}

#[test]
fn remove_from_area_without_an_area_only_clears() {
    // : GetArea 0 skips both removals; SetArea(0), SetPosition((0,0,0), 1, 1, 0) follow.
    let mut m = Mock::default();
    remove_from_area(&mut m);
    assert_eq!(m.calls, ["SetArea None", "SetPosition [0.0, 0.0, 0.0] 1 1 0"]);
}

#[test]
fn remove_from_area_leaves_the_object_list_then_the_subarea_list() {
    let mut m = Mock { area: Some(0x1234), ..Mock::default() };
    remove_from_area(&mut m);
    assert_eq!(m.calls, ["RemoveObjectFromArea 0x1234", "subareas.remove 0x1234", "SetArea None", "SetPosition [0.0, 0.0, 0.0] 1 1 0"]);
    assert_eq!(m.area, None);
}

#[test]
fn add_to_area_removes_first_then_takes_the_area() {
    let mut m = Mock { area: Some(0x99), ..Mock::default() };
    add_to_area(&mut m, 0x10, [1.0, 2.0, 3.0], 7).unwrap();
    assert_eq!(
        m.calls,
        [
            "RemoveObjectFromArea 0x99",
            "subareas.remove 0x99",
            "SetArea None",
            "SetPosition [0.0, 0.0, 0.0] 1 1 0",
            "SetArea Some(10)",
            "SetPosition [1.0, 2.0, 3.0] 0 1 0",
            "AddObjectToArea 0x10 7",
            "subareas.append 0x10",
        ]
    );
}

#[test]
fn add_to_area_with_no_area_is_a_remove() {
    let mut m = Mock { area: Some(0x99), ..Mock::default() };
    add_to_area(&mut m, 0, [1.0, 2.0, 3.0], 7).unwrap();
    assert_eq!(m.calls.len(), 4, "{:?}", m.calls);
    assert_eq!(m.area, None);
}

#[test]
fn an_area_that_does_not_take_is_declined_not_called_on_null() {
    let mut m = Mock { refuses: true, ..Mock::default() };
    assert_eq!(add_to_area(&mut m, 0x10, [0.0; 3], 0), Err(Declined("AddToArea: the area did not take")));
    assert!(!m.calls.iter().any(|c| c.starts_with("AddObjectToArea")));
}

fn built() -> (Encounter, Runtime) {
    let mut e = Encounter::new(ObjectId(0x90), &NoRules);
    e.creatures = vec![EncounterCreature { resref: [0; 16], cr: 0, single_spawn: 0, guaranteed: 0 }];
    e.points = vec![[0; 3]; 4];
    e.indices = vec![Some(0); 4];
    e.spawn_points = vec![[0; 4]; 2];
    let mut rt = Runtime::new(&e);
    rt.spawn_list = vec![Slot { resref: [0; 16], cr: 0, pool: 0 }; 3];
    (e, rt)
}

#[test]
fn the_destructor_frees_in_order() {
    let (mut e, mut rt) = built();
    e.fractional_cr = Some([0; 5]);
    let mut m = Mock { area: Some(0x55), module: true, ..Mock::default() };
    destroy(&mut e, &mut rt, &mut m);
    assert_eq!(
        m.calls,
        [
            "RemoveObjectFromArea 0x55",
            "subareas.remove 0x55",
            "SetArea None",
            "SetPosition [0.0, 0.0, 0.0] 1 1 0",
            "AIMaster.RemoveObject",
            "RemoveObjectFromLookupTable",
            "free Creatures",
            "free InsideList",
            "free Points",
            "free Indices",
            "free SpawnPoints",
            "free SpawnEntry(2)",
            "free SpawnEntry(1)",
            "free SpawnEntry(0)",
            "free FractionalCr",
        ]
    );
    assert!(e.creatures.is_empty() && e.points.is_empty() && rt.spawn_list.is_empty() && e.fractional_cr.is_none());
}

#[test]
fn the_destructor_skips_what_was_never_allocated() {
    // The constructor always allocates the inside list; the rest only if a loader or the table made it.
    let mut e = Encounter::new(ObjectId(0x90), &NoRules);
    let mut rt = Runtime::new(&e);
    let mut m = Mock::default();
    destroy(&mut e, &mut rt, &mut m);
    let frees: Vec<&String> = m.calls.iter().filter(|c| c.starts_with("free")).collect();
    assert_eq!(frees, ["free InsideList"]);
    assert!(!m.calls.iter().any(|c| c.contains("LookupTable")), "no module, no lookup");
}

#[test]
fn the_constructor_reads_five_fractional_cr_floats() {
    let mut set = tsl_world::TableSet::new(1);
    set.insert(tsl_world::Table::FractionalCr, tsl_world::c2da::C2da::load(b"2DA V2.0

 Min
0 0.25
1 0.5
2 1.0
3 2.0
4 3.0
5 99.0
").unwrap());
    let e = Encounter::new(ObjectId(1), &set);
    assert_eq!(e.fractional_cr.map(|v| v.map(f32::from_bits)), Some([0.25, 0.5, 1.0, 2.0, 3.0]), "rows 0 to 4 only");
    assert_eq!(Encounter::new(ObjectId(1), &NoRules).fractional_cr, None, "no table, no vector");
    assert_eq!(e.active, 1, "SpawnIfAppropriate(1) in the constructor");
}

#[test]
fn the_powers_of_one_and_a_half() {
    let p = powers();
    assert_eq!((p[0], p[1], p[2], p[3], p[4]), (1.0, 1.5, 2.25, 3.375, 5.0625));
    // Squaring: 1.5^50 through 1.5^2, 1.5^4, 1.5^8, 1.5^16, 1.5^32 each rounded to a float.
    let mut by_hand = 1.0f32;
    let (mut b, mut n) = (1.5f32, 50u32);
    while n != 0 {
        if n & 1 != 0 {
            by_hand *= b;
        }
        n >>= 1;
        b *= b;
    }
    assert_eq!(p[50].to_bits(), by_hand.to_bits());
    assert_eq!(power(2.0, -3), 0.125);
    assert_eq!(power(7.0, 0), 1.0);
}
