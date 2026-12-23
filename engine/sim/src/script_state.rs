//! Script routines on the server's own state that the runtime answered from game memory alone:
//! gold and stack sizes, the dialogue window's return button, the VM's parameters and the
//! location globals. The rules are tsl-nwscript's `commands` (`holdings`, `globals`), shared with
//! legacy-hook's world.rs / batch17.rs / batch18.rs / queries.rs; the writes that make items
//! are tsl-items' lifts over `SimItems`. Each arm names its handler.
//!
//! - **SetItemStackSize**: `holdings::stack_change`; the client's feedback for a party
//! member's stack isn't kept.
//! - **GiveGoldToCreature**: `AddGold` on a creature (`World::add_gold`: a party member's
//! gold is the party table's).
//! - **TakeGoldFromCreature**: `holdings::take_amount`, the creature's gold set lower
//! and OBJECT_SELF given it unless `destroy`: a creature as AddGold, a placeable
//! (`placeable_acquire_item`) or a container item (`add_item`) a new `g_i_credits001` stacked to
//! the amount.
//! - **GetScriptParameter** and **GetScriptStringParameter**: the VM's
//! parameters, which a dialogue node's script sets (sim/src/dialogue.rs writes them)
//! `Server::script_params_unknown` marks a replay, where the conversation that set them wasn't
//! run: they answer "not modelled" until the simulation's own dialogue sets some. This arm
//! comes before dialogue.rs's, which answers the same two from the same fields.

use tsl_items::{Kind, World};
use tsl_nwscript::commands::holdings::{self, Entry, Holdings, StackChange};
use tsl_nwscript::commands::{INVALID, dialog, globals};
use tsl_nwscript::vm::Value;

use crate::host::{Host, find_item};
use crate::items::{Repo, SimItems};
use crate::script::{Answer, ENGINE_LOCATION, Engine, Runner};

/// The credits item's template (`CResRef("g_i_credits001")`).
const CREDITS_TEMPLATE: &[u8] = b"g_i_credits001";

fn int(args: &[Value], i: usize) -> Option<i32> {
    match args.get(i)? {
        Value::Int(v) => Some(*v),
        _ => None,
    }
}

fn object(args: &[Value], i: usize) -> Option<u32> {
    match args.get(i)? {
        Value::Object(v) => Some(*v),
        _ => None,
    }
}

fn string(args: &[Value], i: usize) -> Option<&str> {
    match args.get(i)? {
        Value::String(v) => Some(v),
        _ => None,
    }
}

fn ints(v: i32) -> Answer {
    Answer::Push(vec![Value::Int(v)])
}

fn void() -> Answer {
    Answer::Push(Vec::new())
}

const UNSURE: &str = "an item the simulation doesn't model (a base item the table lacks)";

/// The reads over the simulation: repositories are `Repo`s (a placeable's, a container's).
impl Holdings for SimItems<'_> {
    type List = Repo;

    fn entries(&self, list: Repo) -> Option<Vec<Entry<Repo>>> {
        let rules = &self.runner.server.rules;
        let mut out = Vec::new();
        for item in self.list_ref(list)? {
            let base = tsl_world::Rules::base_item(rules, item.base_item).filter(|_| !item.base_item_missing)?;
            let id = item.object.id.0;
            out.push(Entry { id, inner: (!item.contents.is_empty()).then_some(Repo::Bag(id)), item_type: base.item_type });
        }
        Some(out)
    }

    fn creature_gold(&self, id: u32) -> Option<Option<i32>> {
        if self.kind(id) != Some(Kind::Creature) {
            return Some(None);
        }
        World::gold(self, id).ok().map(Some)
    }

    fn placeable_repository(&self, id: u32) -> Option<Option<Repo>> {
        Some((self.kind(id) == Some(Kind::Placeable) && self.placeable_has_repo(id)).then_some(Repo::Placeable(id)))
    }

    fn item_stack(&self, id: u32) -> Option<Option<i32>> {
        if self.kind(id) != Some(Kind::Item) {
            return Some(None);
        }
        Some(find_item(&self.runner.server, id).map(|i| i.stack_size as i32))
    }
}

/// The routines of this module for the running script's host; None for any other.
pub fn answer(host: &mut Host<'_>, name: &str, a: &[Value]) -> Option<Answer> {
    let me = host.self_object;
    // The faction routines (script_factions.rs, over tsl-world's faction.rs).
    if let Some(answer) = crate::script_factions::answer(host.runner, name, a) {
        return Some(answer);
    }
    Some(match name {
        "GetGold" => {
            let id = object(a, 0)?;
            let world = SimItems::new(&mut *host.runner);
            holdings::get_gold(&world, id).map_or(Answer::NotModelled(UNSURE), ints)
        }
        "GetNumStackedItems" | "GetItemStackSize" => {
            let item = object(a, 0)?;
            let world = SimItems::new(&mut *host.runner);
            let v = if name == "GetNumStackedItems" { holdings::get_num_stacked_items(&world, item) } else { holdings::get_item_stack_size(&world, item) };
            v.map_or(Answer::NotModelled(UNSURE), ints)
        }
        "SetItemStackSize" => set_item_stack_size(host.runner, object(a, 0)?, int(a, 1)?),
        "GiveGoldToCreature" => {
            let (creature, amount) = (object(a, 0)?, int(a, 1)?);
            if amount < 1 {
                return Some(void());
            }
            let mut world = SimItems::new(&mut *host.runner);
            if world.kind(creature) == Some(Kind::Creature) && world.add_gold(creature, amount).is_err() {
                return Some(Answer::NotModelled("a creature whose gold the simulation doesn't keep"));
            }
            void()
        }
        "TakeGoldFromCreature" => take_gold(host.runner, me, int(a, 0)?, object(a, 1)?, int(a, 2).unwrap_or(0)),
        "SetReturnStrref" => {
            // The third argument is popped only by a call that passes it.
            let query = if a.len() > 2 { Some(int(a, 2)?) } else { None };
            host.runner.server.return_strref = dialog::return_strref(int(a, 0)?, int(a, 1)?, query);
            void()
        }
        "GetScriptParameter" | "GetScriptStringParameter" => {
            let s = &host.runner.server;
            if s.script_params_unknown && s.script_params == [0; dialog::PARAMETERS] && s.script_string.is_empty() {
                return Some(Answer::NotModelled("the parameters a conversation the replay didn't run set"));
            }
            if name == "GetScriptParameter" {
                ints(dialog::script_parameter(&s.script_params, int(a, 0)?))
            } else {
                Answer::Push(vec![Value::String(s.script_string.iter().map(|&b| b as char).collect())])
            }
        }
        "GetGlobalLocation" => {
            let Some(name) = globals::name_arg(string(a, 0)?) else { return Some(Answer::NotModelled("an empty global name")) };
            match host.runner.server.globals.location(&name) {
                Some(words) => {
                    let position = [f32::from_bits(words[0]), f32::from_bits(words[1]), f32::from_bits(words[2])];
                    let orientation = [f32::from_bits(words[3]), f32::from_bits(words[4]), f32::from_bits(words[5])];
                    let h = host.runner.new_engine(Engine::Location { position, orientation });
                    Answer::Push(vec![Value::Engine(ENGINE_LOCATION, h)])
                }
                None => Answer::NotModelled("a location global past the table's room"),
            }
        }
        "SetGlobalLocation" => {
            let Some(name) = globals::name_arg(string(a, 0)?) else { return Some(Answer::NotModelled("an empty global name")) };
            let Value::Engine(ENGINE_LOCATION, h) = a.get(1)? else { return None };
            let Some(Engine::Location { position: p, orientation: o }) = host.runner.engine_value(*h).cloned() else {
                return Some(Answer::NotModelled("a location not made here"));
            };
            let words = [p[0], p[1], p[2], o[0], o[1], o[2]].map(f32::to_bits);
            match globals::write_location(&host.runner.server.globals, &name, words) {
                Some(_) => {
                    host.runner.server.globals.set_location(&name, words);
                    void()
                }
                None => Answer::NotModelled("a location global past the table's room"),
            }
        }
        _ => return None,
    })
}

/// SetItemStackSize on the item's own holder: `holdings::stack_change` against the
/// base item's stack limit.
fn set_item_stack_size(runner: &mut Runner, item: u32, size: i32) -> Answer {
    let mut world = SimItems::new(runner);
    if world.kind(item) != Some(Kind::Item) {
        return void();
    }
    let Some((old, limit)) = find_item(&world.runner.server, item).filter(|i| !i.base_item_missing).and_then(|i| {
        let base = tsl_world::Rules::base_item(&world.runner.server.rules, i.base_item)?;
        Some((i.stack_size as i32, base.stacking))
    }) else {
        return Answer::NotModelled(UNSURE);
    };
    let holder = World::item_possessor(&world, item);
    let party_holder = world.kind(holder) == Some(Kind::Creature) && world.is_party_member(holder);
    match holdings::stack_change(old, size, limit, party_holder) {
        StackChange::Unchanged => {}
        // The client's feedback and GUI update aren't kept.
        StackChange::Write(new) | StackChange::WriteAndTell { size: new, .. } => world.set_item_stack(item, new as u32),
    }
    void()
}

/// TakeGoldFromCreature: see the module's notes.
fn take_gold(runner: &mut Runner, me: u32, amount: i32, creature: u32, destroy: i32) -> Answer {
    let mut w = SimItems::new(runner);
    if amount < 1 || w.kind(creature) != Some(Kind::Creature) {
        return void();
    }
    let Ok(gold) = World::gold(&w, creature) else { return Answer::NotModelled("a creature whose gold the simulation doesn't keep") };
    let Some(amount) = holdings::take_amount(amount, gold) else { return void() };
    // OBJECT_SELF must be an object at all, or nothing is taken.
    let Some(holder) = w.kind(me) else { return void() };
    let (left, _) = holdings::gold_after_take(gold, amount);
    let party_payer = w.runner.party_member(creature);
    if w.set_gold(creature, left).is_err() {
        return Answer::NotModelled("a creature whose gold the simulation doesn't keep");
    }
    if party_payer && amount > 0 {
        w.runner.server.summary_events.push((1, (-amount) as u32));
    }
    if destroy != 0 {
        return void();
    }
    match holder {
        Kind::Creature => {
            if w.add_gold(me, amount).is_err() {
                return Answer::NotModelled("a creature whose gold the simulation doesn't keep");
            }
        }
        Kind::Placeable if w.placeable_has_inventory(me) && w.placeable_has_repo(me) => {
            let Some(mut item) = credits(&mut w, amount) else { return Answer::NotModelled(UNSURE) };
            if tsl_items::acquire::placeable_acquire_item(&mut w, me, &mut item, INVALID, 1).is_err() {
                return Answer::NotModelled("an item path the simulation leaves to the game");
            }
        }
        Kind::Item => {
            let bag = match (w.item_base(me).and_then(|b| w.base_facts(b)), w.bag_repo(me)) {
                (Ok(Some(f)), Ok(Some(repo))) if f.container != 0 => Some(repo),
                (Ok(_), Ok(_)) => None,
                _ => return Answer::NotModelled(UNSURE),
            };
            if let Some(repo) = bag {
                let Some(mut item) = credits(&mut w, amount) else { return Answer::NotModelled(UNSURE) };
                if tsl_items::acquire::add_item(&mut w, repo, &mut item, 1, 0, true).is_err() {
                    return Answer::NotModelled("an item path the simulation leaves to the game");
                }
            }
        }
        _ => {}
    }
    void()
}

/// A new `g_i_credits001` (`new CSWSItem(OBJECT_INVALID)`, LoadFromTemplate) stacked to `amount`
/// : the item's id, held aside for the repository to take.
fn credits(w: &mut SimItems<'_>, amount: i32) -> Option<Option<u32>> {
    let id = w.construct_item().ok()?;
    if !w.load_template(id, CREDITS_TEMPLATE).ok()? {
        return None;
    }
    w.set_item_stack(id, amount as u32);
    Some(Some(id))
}
