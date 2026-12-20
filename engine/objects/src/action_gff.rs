//! What CSWSObject::LoadObjectState reads and SaveObjectState (exported as
//! CSWSCreaturePartyFollowInfo::Save) writes: an object's effects, its two variable tables, its
//! action queue and Commandable, and a creature's listen patterns (its ExpressionList, read and
//! written by LoadCreature / SaveCreature beside them).
//!
//! **What the engine does that a saved game never asks of it** (each is a [`Decline`]): more than 13
//! parameters (the loader's 13-slot locals overflow; the saver reads past the node's slots), and an
//! unchecked read that finds nothing on its first try (the game then reads a local nothing wrote). On
//! a later try the last struct or list found is read again, as the game does.

use std::collections::VecDeque;

use tsl_world::gff::{Reader, Reads, ResList, quiet};
use tsl_world::save::gff::Out;

use crate::actions::{ActionNode, Groups, SLOTS, Value, add_action, param};

/// A case the standalone flow doesn't take because the engine would read memory nothing wrote or write past its
/// locals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decline {
    /// An unchecked read found nothing on its first try: the game reads an uninitialized local.
    Uninitialized(&'static str),
    /// A node with more than 13 parameters.
    TooManyParams(u16),
}

/// The VM's script situation functions the action list calls.
pub trait Situations<S> {
    fn load(&mut self, r: &dyn Reader, s: u32) -> S;
    fn save(&mut self, situation: &S, out: &mut Out);
}

/// The last struct or list an unchecked read found (what the game's local still holds).
#[derive(Default)]
struct Held {
    params: Option<ResList>,
    param: Option<u32>,
    value: Option<u32>,
}

fn held<T: Copy>(found: Option<T>, last: &mut Option<T>, what: &'static str) -> Result<T, Decline> {
    if let Some(v) = found {
        *last = Some(v);
    }
    last.ok_or(Decline::Uninitialized(what))
}

/// : the struct's ActionList added to the object's queue (AddAction at the
/// tail of `queue`, the groups through `groups`).
pub fn load_action_list<S>(r: &dyn Reader, s: u32, vm: &mut dyn Situations<S>, groups: &mut Groups, queue: &mut VecDeque<ActionNode<S>>) -> Result<(), Decline> {
    let Some(list) = r.list(s, b"ActionList") else { return Ok(()) };
    let mut last = Held::default();
    let mut i = 0;
    while i < r.list_count(&list) {
        if let Some(e) = r.list_element(&list, i) {
            let kind = r.dword(e, "ActionId", 0).1;
            let group = r.word(e, "GroupActionId", 0).1;
            let count = r.word(e, "NumParams", 0).1;
            let mut args: Vec<(u32, Value<S>)> = Vec::new();
            if count != 0 {
                if count as usize > SLOTS {
                    return Err(Decline::TooManyParams(count));
                }
                let params = held(r.list(e, b"Paramaters"), &mut last.params, "the Paramaters list")?;
                for k in 0..count as u32 {
                    let p = held(r.list_element(&params, k), &mut last.param, "a Paramaters element")?;
                    let t = r.dword(p, "Type", 0).1;
                    let value = match t {
                        param::INT => Value::Word(r.int(p, "Value", 0).1),
                        param::FLOAT => Value::Word(r.float(p, "Value", 0).1),
                        param::OBJECT => Value::Word(r.dword(p, "Value", 0).1),
                        param::STRING => Value::Text(r.text(p, "Value", b"").1),
                        param::SITUATION => {
                            let v = held(r.struct_from_struct(p, b"Value"), &mut last.value, "a situation's Value struct")?;
                            Value::Situation(vm.load(r, v))
                        }
                        _ => Value::Word(0),
                    };
                    args.push((t, value));
                }
            }
            add_action(groups, queue, kind, group, args);
        }
        i += 1;
    }
    Ok(())
}

/// : the ActionList of `queue` into the object's struct.
pub fn save_action_list<S>(queue: &VecDeque<ActionNode<S>>, vm: &mut dyn Situations<S>, out: &mut Out) -> Result<(), Decline> {
    let mut elements = Vec::with_capacity(queue.len());
    for node in queue {
        let mut e = Out::new(0);
        e.dword("ActionId", node.kind);
        e.word("GroupActionId", node.group as u32);
        e.word("NumParams", node.count as u32);
        if node.count != 0 {
            if node.count as usize > SLOTS {
                return Err(Decline::TooManyParams(node.count));
            }
            let mut params = Vec::with_capacity(node.count as usize);
            for k in 0..node.count as usize {
                let mut p = Out::new(1);
                let t = node.types[k];
                p.dword("Type", t);
                match (t, &node.values[k]) {
                    (param::INT, v) => p.int("Value", v.word()),
                    (param::FLOAT, v) => p.float("Value", quiet(v.word())),
                    (param::OBJECT, v) => p.dword("Value", v.word()),
                    (param::STRING, Value::Text(text)) => p.string("Value", text),
                    (param::STRING, _) => p.string("Value", b""),
                    (param::SITUATION, Value::Situation(sit)) => {
                        let mut value = Out::new(2);
                        vm.save(sit, &mut value);
                        p.structure("Value", value);
                    }
                    (param::SITUATION, _) => p.structure("Value", Out::new(2)),
                    _ => {}
                }
                params.push(p);
            }
            e.list("Paramaters", params);
        }
        elements.push(e);
    }
    out.list("ActionList", elements);
    Ok(())
}

/// What the effect list's loader and saver call: CGameEffect's own functions and the object's
/// ApplyEffect, over the world's effects `E`.
pub trait Effects<E> {
    /// `new CGameEffect(0)` then CGameEffect::LoadGameEffect(gff, struct).
    fn load_effect(&mut self, r: &dyn Reader, s: u32) -> E;
    fn load_flags(&self, effect: &E) -> (u32, u16);
    /// CSWSObject::ApplyEffect(effect, 1, 0) on the object.
    fn apply(&mut self, effect: E);
    /// ~CGameEffect and the block freed.
    fn destroy(&mut self, effect: E);
    fn count(&self) -> i32;
    /// CGameEffect::SaveGameEffect(gff, struct) of effect `i` into the element.
    fn save_effect(&mut self, i: usize, out: &mut Out);
}

pub const EQUIPPED: u16 = 3;

/// : the EffectList's effects loaded; each applied or destroyed.
pub fn load_effect_list<E>(r: &dyn Reader, s: u32, w: &mut dyn Effects<E>) -> Result<(), Decline> {
    let Some(list) = r.list(s, b"EffectList") else { return Ok(()) };
    let mut last = None;
    let mut i = 0;
    while i < r.list_count(&list) {
        let e = held(r.list_element(&list, i), &mut last, "an EffectList element")?;
        let effect = w.load_effect(r, e);
        let (skip, subtype) = w.load_flags(&effect);
        if skip == 1 || subtype & 7 == EQUIPPED {
            w.destroy(effect);
        } else {
            w.apply(effect);
        }
        i += 1;
    }
    Ok(())
}

/// : the effects into an EffectList, when there are any.
pub fn save_effect_list<E>(w: &mut dyn Effects<E>, out: &mut Out) {
    if w.count() <= 0 {
        return;
    }
    let mut elements = Vec::new();
    let mut i = 0;
    while i < w.count() {
        let mut e = Out::new(2);
        w.save_effect(i as usize, &mut e);
        elements.push(e);
        i += 1;
    }
    out.list("EffectList", elements);
}

pub trait VarTables {
    fn load(&mut self, r: &dyn Reader, s: u32);
    fn save(&mut self, out: &mut Out);
}

/// What LoadObjectState and SaveObjectState read and write beyond the effects and the tables: the
/// object's queue, its groups and.
pub struct QueueState<'a, S> {
    pub groups: &'a mut Groups,
    pub queue: &'a mut VecDeque<ActionNode<S>>,
    pub commandable: &'a mut u32,
}

/// CSWSObject::LoadObjectState(gff, struct).
pub fn load_object_state<S, E>(r: &dyn Reader, s: u32, effects: &mut dyn Effects<E>, tables: &mut dyn VarTables, vm: &mut dyn Situations<S>, state: QueueState<S>) -> Result<(), Decline> {
    load_effect_list(r, s, effects)?;
    tables.load(r, s);
    load_action_list(r, s, vm, state.groups, state.queue)?;
    *state.commandable = r.byte(s, "Commandable", 1).1 as u32;
    Ok(())
}

/// SaveObjectState(gff, struct).
pub fn save_object_state<S, E>(effects: &mut dyn Effects<E>, tables: &mut dyn VarTables, vm: &mut dyn Situations<S>, queue: &VecDeque<ActionNode<S>>, commandable: u32, out: &mut Out) -> Result<(), Decline> {
    save_effect_list(effects, out);
    tables.save(out);
    save_action_list(queue, vm, out)?;
    out.byte("Commandable", commandable & 0xff);
    Ok(())
}

/// A listen pattern as the object holds it (an entry : its number at +0, the pattern a
/// CExoString ).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub id: i32,
    pub text: Vec<u8>,
}

/// : each ExpressionList entry handed to (`set`: the pattern
/// added, or the one with that number replaced).
pub fn load_expression_list(r: &dyn Reader, s: u32, mut set: impl FnMut(&[u8], i32)) -> Result<(), Decline> {
    let Some(list) = r.list(s, b"ExpressionList") else { return Ok(()) };
    let mut last = None;
    let mut i = 0;
    while i < r.list_count(&list) {
        let e = held(r.list_element(&list, i), &mut last, "an ExpressionList element")?;
        let id = r.int(e, "ExpressionId", 0).1 as i32;
        let text = r.text(e, "ExpressionString", b"").1;
        set(&text, id);
        i += 1;
    }
    Ok(())
}

/// : the patterns into an ExpressionList, when there are any.
pub fn save_expression_list(patterns: &[Pattern], out: &mut Out) {
    if patterns.is_empty() {
        return;
    }
    let elements = patterns
        .iter()
        .map(|p| {
            let mut e = Out::new(5);
            e.int("ExpressionId", p.id as u32);
            e.string("ExpressionString", &p.text);
            e
        })
        .collect();
    out.list("ExpressionList", elements);
}

#[cfg(test)]
mod tests;
