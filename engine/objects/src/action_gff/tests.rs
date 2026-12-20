use std::collections::VecDeque;

use tsl_formats::gff::{Field, Gff, Struct, Value as GffValue};
use tsl_world::gff::{BYTE, DWORD, FLOAT, File, INT, LIST, Reader, STRING, STRUCT, WORD};
use tsl_world::save::gff::{F, Out, read_raw, write_gff};

use super::*;
use crate::actions::{ActionNode, GROUP_CURRENT, GROUP_NEW, Groups, Value, add_action, add_action_to_front, param};

/// A situation the tests can tell apart: the struct's "Name" text.
struct Vm {
    saved: Vec<u32>,
}

impl Situations<u32> for Vm {
    fn load(&mut self, r: &dyn Reader, s: u32) -> u32 {
        r.int(s, "Marker", 0).1
    }
    fn save(&mut self, situation: &u32, out: &mut Out) {
        self.saved.push(*situation);
        out.int("Marker", *situation);
    }
}

fn kinds(out: &Out) -> Vec<(String, u32)> {
    out.fields
        .iter()
        .map(|(l, f)| {
            let k = match f {
                F::Value(k, _) | F::Data(k, _) => *k,
                F::List(_) => LIST,
                F::Struct(_) => STRUCT,
                _ => u32::MAX,
            };
            (l.clone(), k)
        })
        .collect()
}

fn list<'a>(out: &'a Out, label: &str) -> &'a [Out] {
    match out.get(label) {
        Some(F::List(l)) => l,
        other => panic!("{label}: {other:?}"),
    }
}

fn a_queue() -> (Groups, VecDeque<ActionNode<u32>>) {
    let mut g = Groups { counter: 3, current: 0 };
    let mut q = VecDeque::new();
    let words = |v: &[(u32, u32)]| v.iter().map(|&(t, w)| (t, Value::Word(w))).collect::<Vec<_>>();
    add_action(&mut g, &mut q, 1, GROUP_NEW, words(&[(2, 1.25f32.to_bits()), (2, 0x8000_0000), (2, 7.5f32.to_bits()), (3, 0x7f00_0000), (3, 0x42), (1, 0xffff_fffb)]));
    add_action(&mut g, &mut q, 0x25, GROUP_CURRENT, vec![(param::SITUATION, Value::Situation(0x1234)), (param::STRING, Value::Text(b"k_ai_master".to_vec()))]);
    add_action(&mut g, &mut q, 0x1e, 0x77, Vec::new());
    add_action_to_front(&mut g, &mut q, 0x3d, GROUP_NEW, vec![(9, Value::Word(5))]);
    (g, q)
}

#[test]
fn the_action_list_is_written_in_the_savers_order_and_types() {
    let (_, q) = a_queue();
    let mut vm = Vm { saved: Vec::new() };
    let mut top = Out::new(u32::MAX);
    save_action_list(&q, &mut vm, &mut top).unwrap();
    let elements = list(&top, "ActionList");
    assert_eq!(elements.len(), 4);
    assert!(elements.iter().all(|e| e.id == 0), "ActionList elements are struct 0");
    let s = |l: &str| l.to_string();
    assert_eq!(kinds(&elements[1]), [(s("ActionId"), DWORD), (s("GroupActionId"), WORD), (s("NumParams"), WORD), (s("Paramaters"), LIST)]);
    // The head is the follow-leader action AddActionToFront put there: its unknown type 9 writes no Value.
    let head = &elements[0];
    assert_eq!((head.value("ActionId"), head.value("GroupActionId"), head.value("NumParams")), (Some(0x3d), Some(4), Some(1)));
    let p = list(head, "Paramaters");
    assert_eq!((p[0].id, kinds(&p[0])), (1, vec![(s("Type"), DWORD)]));
    // The move: floats as FLOATs, objects as DWORDs, the int as an INT.
    let mv = list(&elements[1], "Paramaters");
    let value_kinds: Vec<u32> = mv.iter().map(|p| kinds(p)[1].1).collect();
    assert_eq!(value_kinds, [FLOAT, FLOAT, FLOAT, DWORD, DWORD, INT]);
    assert_eq!(mv[1].value("Value"), Some(0x8000_0000), "-0.0 keeps its bits");
    // DoCommand: the situation in a struct 2 the VM fills, the string a CExoString.
    let dc = list(&elements[2], "Paramaters");
    match dc[0].get("Value") {
        Some(F::Struct(v)) => assert_eq!((v.id, v.value("Marker")), (2, Some(0x1234))),
        other => panic!("{other:?}"),
    }
    assert_eq!(kinds(&dc[1])[1], (s("Value"), STRING));
    assert_eq!(vm.saved, [0x1234]);
    // No parameters: no Paramaters list.
    assert_eq!(kinds(&elements[3]).len(), 3);
    // An empty queue still writes an empty ActionList.
    let mut top = Out::new(u32::MAX);
    save_action_list(&VecDeque::<ActionNode<u32>>::new(), &mut vm, &mut top).unwrap();
    assert_eq!(list(&top, "ActionList").len(), 0);
}

#[test]
fn the_action_list_round_trips_through_the_file() {
    let (_, q) = a_queue();
    let mut vm = Vm { saved: Vec::new() };
    let mut top = Out::new(u32::MAX);
    save_action_list(&q, &mut vm, &mut top).unwrap();
    let bytes = write_gff(b"GIT ", &top);
    let f = File::new(&bytes).unwrap();
    // The counter isn't saved: a fresh object's groups.
    let mut g = Groups::default();
    let mut back = VecDeque::new();
    load_action_list(&f, 0, &mut vm, &mut g, &mut back).unwrap();
    assert_eq!(back, q);
    assert_eq!(g, Groups::default(), "saved groups below 0xfffe take nothing from the counter");
    // And saving the loaded queue writes the same bytes.
    let mut again = Out::new(u32::MAX);
    save_action_list(&back, &mut vm, &mut again).unwrap();
    assert_eq!(write_gff(b"GIT ", &again), bytes);
    assert_eq!(read_raw(&bytes).unwrap().1, again);
}

fn element(fields: Vec<Field>) -> Struct {
    Struct { id: 0, fields }
}

fn field(label: &str, value: GffValue) -> Field {
    Field { label: label.into(), value }
}

fn param_struct(t: u32, value: Option<GffValue>) -> Struct {
    let mut fields = vec![field("Type", GffValue::Dword(t))];
    if let Some(v) = value {
        fields.push(field("Value", v));
    }
    Struct { id: 1, fields }
}

fn git(elements: Vec<Struct>) -> Vec<u8> {
    Gff { file_type: "GIT ".into(), root: Struct { id: u32::MAX, fields: vec![field("ActionList", GffValue::List(elements))] } }.write()
}

#[test]
fn saved_groups_0xffff_and_0xfffe_are_add_action_s_new_and_current() {
    let bytes = git(vec![
        element(vec![field("ActionId", GffValue::Dword(0x1e)), field("GroupActionId", GffValue::Word(0xffff)), field("NumParams", GffValue::Word(0))]),
        element(vec![field("ActionId", GffValue::Dword(0x1e)), field("GroupActionId", GffValue::Word(0xfffe)), field("NumParams", GffValue::Word(0))]),
        // Missing fields read 0.
        element(Vec::new()),
    ]);
    let f = File::new(&bytes).unwrap();
    let mut g = Groups { counter: 9, current: 2 };
    let mut q: VecDeque<ActionNode<u32>> = VecDeque::new();
    load_action_list(&f, 0, &mut Vm { saved: Vec::new() }, &mut g, &mut q).unwrap();
    let groups: Vec<u16> = q.iter().map(|n| n.group).collect();
    assert_eq!(groups, [9, 9, 0]);
    assert_eq!(g, Groups { counter: 10, current: 9 });
    assert_eq!((q[2].kind, q[2].count, q[2].flag), (0, 0, 1));
}

#[test]
fn a_type_0_parameter_ends_the_node_s_parameters() {
    let bytes = git(vec![element(vec![
        field("ActionId", GffValue::Dword(1)),
        field("GroupActionId", GffValue::Word(1)),
        field("NumParams", GffValue::Word(3)),
        field(
            "Paramaters",
            GffValue::List(vec![param_struct(1, Some(GffValue::Int(5))), param_struct(0, None), param_struct(1, Some(GffValue::Int(6)))]),
        ),
    ])]);
    let mut q: VecDeque<ActionNode<u32>> = VecDeque::new();
    load_action_list(&File::new(&bytes).unwrap(), 0, &mut Vm { saved: Vec::new() }, &mut Groups::default(), &mut q).unwrap();
    assert_eq!((q[0].count, q[0].word(0), q[0].types[2]), (1, 5, 0));
}

#[test]
fn the_loader_s_unchecked_reads() {
    let el = |count: u16, params: Option<Vec<Struct>>| {
        let mut f = vec![field("ActionId", GffValue::Dword(1)), field("GroupActionId", GffValue::Word(1)), field("NumParams", GffValue::Word(count))];
        if let Some(p) = params {
            f.push(field("Paramaters", GffValue::List(p)));
        }
        element(f)
    };
    let mut vm = Vm { saved: Vec::new() };
    // A first node whose parameters are missing: the game reads an uninitialized CResList.
    let bytes = git(vec![el(1, None)]);
    let mut q: VecDeque<ActionNode<u32>> = VecDeque::new();
    assert_eq!(load_action_list(&File::new(&bytes).unwrap(), 0, &mut vm, &mut Groups::default(), &mut q), Err(Decline::Uninitialized("the Paramaters list")));
    // A later one reads the last node's list again; a missing element the last element.
    let bytes = git(vec![el(1, Some(vec![param_struct(1, Some(GffValue::Int(41)))])), el(2, None)]);
    let mut q: VecDeque<ActionNode<u32>> = VecDeque::new();
    load_action_list(&File::new(&bytes).unwrap(), 0, &mut vm, &mut Groups::default(), &mut q).unwrap();
    assert_eq!((q[1].count, q[1].word(0), q[1].word(1)), (2, 41, 41));
    // More than 13 parameters overflow the loader's locals.
    let bytes = git(vec![el(14, Some(Vec::new()))]);
    let mut q: VecDeque<ActionNode<u32>> = VecDeque::new();
    assert_eq!(load_action_list(&File::new(&bytes).unwrap(), 0, &mut vm, &mut Groups::default(), &mut q), Err(Decline::TooManyParams(14)));
}

/// Effects as the tests hold them: the type, SubType and SkipOnLoad, and the calls made.
#[derive(Default)]
struct Fx {
    list: Vec<(u16, u16, u32)>,
    calls: Vec<String>,
}

impl Effects<(u16, u16, u32)> for Fx {
    fn load_effect(&mut self, r: &dyn Reader, s: u32) -> (u16, u16, u32) {
        let e = (r.word(s, "Type", 0).1, r.word(s, "SubType", 0).1, r.byte(s, "SkipOnLoad", 0).1 as u32);
        self.calls.push(format!("load {}", e.0));
        e
    }
    fn load_flags(&self, e: &(u16, u16, u32)) -> (u32, u16) {
        (e.2, e.1)
    }
    fn apply(&mut self, e: (u16, u16, u32)) {
        self.calls.push(format!("apply {}", e.0));
        self.list.push(e);
    }
    fn destroy(&mut self, e: (u16, u16, u32)) {
        self.calls.push(format!("destroy {}", e.0));
    }
    fn count(&self) -> i32 {
        self.list.len() as i32
    }
    fn save_effect(&mut self, i: usize, out: &mut Out) {
        out.word("Type", self.list[i].0 as u32);
    }
}

struct Tables(Vec<&'static str>);

impl VarTables for Tables {
    fn load(&mut self, _: &dyn Reader, _: u32) {
        self.0.push("load tables");
    }
    fn save(&mut self, out: &mut Out) {
        self.0.push("save tables");
        out.list("VarTable", Vec::new());
    }
}

#[test]
fn the_effect_list_drops_skipped_and_equipped_effects_and_is_written_only_with_effects() {
    let effect = |kind: u16, sub: u16, skip: u8| Struct {
        id: 2,
        fields: vec![field("Type", GffValue::Word(kind)), field("SubType", GffValue::Word(sub)), field("SkipOnLoad", GffValue::Byte(skip))],
    };
    let bytes = Gff {
        file_type: "UTC ".into(),
        root: Struct { id: u32::MAX, fields: vec![field("EffectList", GffValue::List(vec![effect(10, 1, 0), effect(11, 0xb, 0), effect(12, 2, 1), effect(13, 0x10, 0)]))] },
    }
    .write();
    let mut fx = Fx::default();
    load_effect_list(&File::new(&bytes).unwrap(), 0, &mut fx).unwrap();
    // SubType 0xb & 7 is 3 (equipped); 12 is skipped on load.
    assert_eq!(fx.calls, ["load 10", "apply 10", "load 11", "destroy 11", "load 12", "destroy 12", "load 13", "apply 13"]);
    let mut top = Out::new(u32::MAX);
    save_effect_list(&mut fx, &mut top);
    let l = list(&top, "EffectList");
    assert_eq!(l.iter().map(|e| (e.id, e.value("Type"))).collect::<Vec<_>>(), [(2, Some(10)), (2, Some(13))]);
    let mut none = Out::new(u32::MAX);
    save_effect_list(&mut Fx::default(), &mut none);
    assert!(none.fields.is_empty(), "no effects, no EffectList");
}

#[test]
fn the_object_state_goes_in_the_game_s_order_and_commandable_defaults_to_1() {
    let (_, q) = a_queue();
    let mut fx = Fx::default();
    fx.list.push((5, 1, 0));
    let mut tables = Tables(Vec::new());
    let mut vm = Vm { saved: Vec::new() };
    let mut top = Out::new(u32::MAX);
    save_object_state(&mut fx, &mut tables, &mut vm, &q, 0x102, &mut top).unwrap();
    let labels: Vec<&str> = top.fields.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(labels, ["EffectList", "VarTable", "ActionList", "Commandable"]);
    assert_eq!(top.get("Commandable"), Some(&F::Value(BYTE, 2)), "the low byte");
    let bytes = write_gff(b"UTP ", &top);
    let f = File::new(&bytes).unwrap();
    let (mut groups, mut queue, mut commandable) = (Groups::default(), VecDeque::new(), 7);
    let mut loaded = Fx::default();
    load_object_state(&f, 0, &mut loaded, &mut tables, &mut vm, QueueState { groups: &mut groups, queue: &mut queue, commandable: &mut commandable }).unwrap();
    assert_eq!((queue.len(), commandable, loaded.calls.as_slice()), (4, 2, &["load 5".to_string(), "apply 5".to_string()][..]));
    assert_eq!(tables.0, ["save tables", "load tables"]);
    let empty = Gff { file_type: "UTP ".into(), root: Struct { id: u32::MAX, fields: Vec::new() } }.write();
    load_object_state(&File::new(&empty).unwrap(), 0, &mut loaded, &mut tables, &mut vm, QueueState { groups: &mut groups, queue: &mut queue, commandable: &mut commandable }).unwrap();
    assert_eq!(commandable, 1);
}

#[test]
fn the_expression_list() {
    let patterns = vec![Pattern { id: 3, text: b"**".to_vec() }, Pattern { id: -1, text: b"halt".to_vec() }];
    let mut top = Out::new(u32::MAX);
    save_expression_list(&patterns, &mut top);
    let l = list(&top, "ExpressionList");
    let s = |l: &str| l.to_string();
    assert_eq!((l[0].id, kinds(&l[0])), (5, vec![(s("ExpressionId"), INT), (s("ExpressionString"), STRING)]));
    let bytes = write_gff(b"UTC ", &top);
    let mut set = Vec::new();
    load_expression_list(&File::new(&bytes).unwrap(), 0, |text, id| set.push(Pattern { id, text: text.to_vec() })).unwrap();
    assert_eq!(set, patterns);
    let mut none = Out::new(u32::MAX);
    save_expression_list(&[], &mut none);
    assert!(none.fields.is_empty());
}
