//! The script routines k_ai_master (GN_DetermineCombatRound and the rest of the creature AI's
//! scripts) calls, answered over tsl-world as the game answers them (the runtime
//! world.rs reads the same fields from the game's memory, live-checked there):
//!
//! - the AI style (GetNPCAIStyle: a creature's AIState, GetPartyAIStyle: the party table's)
//! GetUserActionsPending (an attack the player queued), GetLastAttackAction and
//! GetLastCombatFeatUsed (the combat round's last-round fields)
//! - GetItemInSlot, GetBaseItemType and GetName
//! - SetFacing and SetFacingPoint (an object turns on the spot)
//! - the effect walk (GetFirstEffect / GetNextEffect over a creature's list, with their
//! accessors GetIsEffectValid, GetEffectType, GetEffectDurationType, GetEffectSubType
//! GetEffectCreator and GetEffectSpellId)
//! - the talents: TalentSpell / TalentFeat / TalentSkill, GetIsTalentValid, GetTypeFromTalent
//! GetIdFromTalent, GetCategoryFromTalent, GetCreatureHasTalent and the talent choice
//! (GetCreatureTalentBest / Random) through tsl-ai's picker over tsl-world's view.
//!
//! What is left (`Answer::NotModelled`): the talent choice where tsl-ai leaves it (the items'
//! cast-spell properties, a skill talent), an effect walk on an object that isn't a creature
//! (tsl-world keeps no effects on the others), GetName of an object that isn't a creature.

use tsl_nwscript::builtins;
use tsl_nwscript::commands::INVALID;
use tsl_nwscript::commands::effect_constructors::{self, Env};
use tsl_nwscript::vm::Value;
use tsl_rules::game_effect::{self, GameEffect};
use tsl_rules::{Answer, Left};
use tsl_world::ObjectId;
use tsl_world::ai_view::{PickedTalent, TalentRequest, has_talent, pick_talent};
use tsl_world::rules_view::RulesView;

use crate::area::Thing;
use crate::script::{Answer as HostAnswer, ENGINE_EFFECT, ENGINE_TALENT, Engine, Observer, Runner};

const NOT_MODELLED: fn(&'static str) -> HostAnswer = HostAnswer::NotModelled;

/// An invalid talent's kind and id.
const TALENT_INVALID: i32 = -1;
/// GetBaseItemType's answer for anything that isn't an item (BASE_ITEM_INVALID).
const BASE_ITEM_INVALID: i32 = 0x100;
/// CSWSCreature's last round's kind and last combat feat
/// as the combat round keeps them (tsl-combat's `creature_field`s).
const LAST_ROUND_KIND: u16 = 0x588;
const LAST_ROUND_SPECIAL: u16 = 0x598;
/// A placeable's OnHeartbeat script slot.
const PLACEABLE_HEARTBEAT: usize = 4;
/// The equipment key of the right hand (slot 4's bit).
const RIGHT_HAND: u32 = 1 << 4;
/// An effect's type that scripts never see (the icon: EFFECT_TYPE 67 is "hidden").
const EFFECT_TYPE_HIDDEN: u16 = 67;
/// SubType bits 0-2 are the duration type; a valid effect's is instant to innate (0-4).
const DURATION_LAST_VALID: u16 = 4;
/// How far back an engine value of the same contents is looked for before a new one is made.
const INTERN_WINDOW: usize = 256;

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

fn string_arg(args: &[Value], i: usize) -> Option<Vec<u8>> {
    match args.get(i)? {
        Value::String(s) => Some(s.chars().map(|c| c as u32 as u8).collect()),
        _ => None,
    }
}

fn push_int(v: i32) -> HostAnswer {
    HostAnswer::Push(vec![Value::Int(v)])
}

fn push_object(v: u32) -> HostAnswer {
    HostAnswer::Push(vec![Value::Object(v)])
}

/// A creature of the area.
fn creature(runner: &Runner, id: u32) -> Option<&tsl_world::Creature> {
    runner.creature_of(id).map(|c| &c.data)
}

/// A creature field the combat round keeps (`creature_fields`), or the constructor's value
/// while nothing has written it.
fn round_field(c: &tsl_world::Creature, key: u16, constructed: u32) -> u32 {
    c.combat_round.creature_fields.iter().find(|f| f.0 == key).map_or(constructed, |f| f.1)
}

/// A talent engine value: its kind and id.
fn talent(runner: &Runner, args: &[Value], i: usize) -> Option<(i32, i32)> {
    match args.get(i)? {
        // The default structure (CScriptTalent's constructor): type -1, id -1.
        Value::Engine(ENGINE_TALENT, 0) => Some((TALENT_INVALID, TALENT_INVALID)),
        Value::Engine(ENGINE_TALENT, h) => match runner.engine_value(*h)? {
            Engine::Talent { kind, id, .. } => Some((*kind, *id)),
            _ => None,
        },
        _ => None,
    }
}

/// A talent as an engine value (an equal one made lately is reused); `item` and `property`
/// are an item talent's, OBJECT_INVALID and -1 for the others.
fn new_talent(runner: &mut Runner, kind: i32, id: i32, item: u32, property: i32) -> HostAnswer {
    new_talent_full(runner, Engine::Talent { kind, id, item, property, class: 0, caster_level: 0xff, meta: 0xff })
}

/// A talent engine value as given (an equal one made lately is reused).
fn new_talent_full(runner: &mut Runner, value: Engine) -> HostAnswer {
    let start = runner.engine.len().saturating_sub(INTERN_WINDOW);
    let handle = match runner.engine[start..].iter().rposition(|e| *e == value) {
        Some(at) => (start + at + 1) as u32,
        None => runner.new_engine(value),
    };
    HostAnswer::Push(vec![Value::Engine(ENGINE_TALENT, handle)])
}

/// An effect engine value's contents; the default structure (handle 0) is a new CGameEffect(1)
/// with no type, which no routine here finds valid.
pub(crate) fn effect(runner: &Runner, args: &[Value], i: usize) -> Option<GameEffect> {
    match args.get(i)? {
        Value::Engine(ENGINE_EFFECT, 0) => Some(GameEffect::new(0, 1)),
        Value::Engine(ENGINE_EFFECT, h) => match runner.engine_value(*h)? {
            Engine::Effect(e) => Some((**e).clone()),
            _ => None,
        },
        _ => None,
    }
}

/// One of the routines above, answered; None for another routine. `me` is the calling object.
pub fn answer(runner: &mut Runner, observer: &mut dyn Observer, me: u32, routine: &str, args: &[Value]) -> Option<HostAnswer> {
    Some(match routine {
        // --- the AI's styles and the combat round's fields -------------------------------------
        // GetNPCAIStyle; anything but a creature 0. For unconfigured party Force-casters (Kreia,
        // Jedi Consular, Jedi Master, Sith Lord, Echo Manipulator), initializes to Jedi Support
        // (`13` / `0x0d`) once without clobbering explicit player/script overrides (Entry #132).
        "GetNPCAIStyle" => {
            let id = object(args, 0)?;
            crate::party_world::ensure_default_jedi_support_ai(runner, id);
            push_int(creature(runner, id).map_or(0, |c| c.stats.ai_state as i32))
        }
        "GetCreatureMovmentType" => {
            let id = object(args, 0)?;
            match runner.creature_of(id) {
                None => push_int(1),
                Some(_) => runner.movement_row(id).map_or(NOT_MODELLED("a movement rate of 7 without creaturespeed.2da"), push_int),
            }
        }
        "GetIsPoisoned" => push_int(creature(runner, object(args, 0)?).map_or(0, |c| c.effect_fields.poisoned as i32)),
        // GetPartyAIStyle: the party table's (PT_AISTATE).
        "GetPartyAIStyle" => match runner.server.party.table.as_ref() {
            Some(t) => push_int(t.ai_state as i32),
            None => NOT_MODELLED("the party table's AI style without a table"),
        },
        "GetUserActionsPending" => user_actions_pending(runner, me),
        "GetLastAttackAction" => push_int(creature(runner, object(args, 0)?).map_or(0, |c| round_field(c, LAST_ROUND_KIND, u32::MAX) as i32)),
        "GetLastCombatFeatUsed" => push_int(creature(runner, object(args, 0)?).map_or(0, |c| round_field(c, LAST_ROUND_SPECIAL, 0) as i32)),
        "GetLastAttackResult" => match creature(runner, object(args, 0)?) {
            Some(c) if c.party_member != 0 || runner.server.party.creatures.contains(&c.object.id.0) => NOT_MODELLED("a field the game never writes, heap leftovers on a party member"),
            _ => push_int(0),
        },
        // IsFormActive: the creature's active form (CurrentForm), and for a lightsaber
        // form (0x102-0x108) a lightsaber (base item 8-10) in the right hand.
        "IsFormActive" => {
            let form = int(args, 1)?;
            let Some(c) = creature(runner, object(args, 0)?) else { return Some(push_int(0)) };
            if c.current_form as i32 != form {
                return Some(push_int(0));
            }
            if !(0x102..=0x108).contains(&form) {
                return Some(push_int(1));
            }
            push_int(c.equipment.iter().rev().find(|(bit, _)| *bit == RIGHT_HAND).is_some_and(|(_, i)| (8..=10).contains(&(i.base_item as i32))) as i32)
        }
        // SpeakString by OBJECT_SELF: the chat
        // message's BroadcastDialog, whose dialogue events reach the listeners (listen.rs).
        "SpeakString" => {
            let (text, volume) = (string_arg(args, 0)?, int(args, 1)?);
            crate::listen::speak(runner, me, &text, crate::listen::chat_volume(volume));
            HostAnswer::Push(Vec::new())
        }
        // --- setters the scripts that run beside the AI call ------------------------------------
        // SetNPCAIStyle: a creature's stats' AI style (a short); nothing for another object.
        // Latches per-creature `LOCAL_BOOL_AI_STYLE_OVERRIDE` so explicit choices (including 0)
        // are never overwritten by default Force-caster initialization (Entry #132).
        "SetNPCAIStyle" => {
            let (id, style) = (object(args, 0)?, int(args, 1)?);
            if let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                c.data.stats.ai_state = style as u16;
                crate::party_world::mark_explicit_ai_style_override(runner, id);
            }
            HostAnswer::Push(Vec::new())
        }
        "SetAreaUnescapable" => {
            runner.server.area_header.unescapable = int(args, 0)? as u32;
            HostAnswer::Push(Vec::new())
        }
        "SetDisableTransit" => {
            runner.server.area_header.disable_transit = int(args, 0)? as u32;
            HostAnswer::Push(Vec::new())
        }
        "SetForceAlwaysUpdate" => {
            let (id, on) = (object(args, 0)?, int(args, 1)?);
            if runner.object_kind(id).is_some() {
                runner.server.state_mut(id).always_update = on as u32;
            }
            HostAnswer::Push(Vec::new())
        }
        // RemoveHeartbeat: a placeable's heartbeat script emptied (slot 4).
        "RemoveHeartbeat" => {
            let id = object(args, 0)?;
            if let Some(Thing::Placeable(p)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                p.scripts[PLACEABLE_HEARTBEAT].clear();
            }
            HostAnswer::Push(Vec::new())
        }
        // SetCreatureAILevel: a creature goes to the AI list of its level (0, 1, 2, 4
        // any other number the third).
        "SetCreatureAILevel" => {
            let (id, level) = (object(args, 0)?, int(args, 1)?);
            if creature(runner, id).is_some() {
                let list = match level {
                    0..=2 | 4 => level as usize,
                    _ => 3,
                };
                runner.server.ai.set_level(id, list);
            }
            HostAnswer::Push(Vec::new())
        }
        // FortitudeSave / ReflexSave / WillSave(creature, dc, save type, versus): for a
        // creature, CSWSCreature::SavingThrowRoll(1 / 2 / 3, dc's low 16 bits, the type's low byte
        // versus, 1, 0, 0) - tsl-combat's lift over the combat view; 0 for anything else.
        "FortitudeSave" | "ReflexSave" | "WillSave" => {
            let target = object(args, 0)?;
            let dc = int(args, 1)?;
            let save_type = if args.len() > 2 { int(args, 2)? } else { 0 };
            let versus = if args.len() > 3 { object(args, 3)? } else { me };
            if creature(runner, target).is_none() {
                return Some(push_int(0));
            }
            let save = match routine {
                "FortitudeSave" => 1,
                "ReflexSave" => 2,
                _ => 3,
            };
            let rolled = crate::combat::with_view(runner, observer, |v| tsl_combat::saves::saving_throw_roll(v, ObjectId(target), save, dc as u16, save_type as u8, versus, 0));
            match rolled {
                Some(Ok(outcome)) => push_int(outcome as i32),
                _ => NOT_MODELLED("a saving throw the combat rules leave"),
            }
        }
        "CancelCombat" => cancel_combat(runner, observer, object(args, 0)?),
        // --- effects: the constructors and ApplyEffectToObject ---------------------------------
        // EffectAreaOfEffect(area effect id, OnEnter, Heartbeat, OnExit): type 31
        // "magical", the id as integer 0, floats 0-2 zero, the scripts as strings 0-2, the caller as
        // creator if it exists.
        "EffectAreaOfEffect" => {
            let (id, enter, beat, exit) = (int(args, 0)?, string_arg(args, 1)?, string_arg(args, 2)?, string_arg(args, 3)?);
            let counter = &mut runner.server.effect_counter;
            let mut e = GameEffect::new(*counter, 1);
            *counter += 1;
            e.kind = 0x1f;
            e.subtype = e.subtype & !game_effect::KIND_BITS | game_effect::KIND_MAGICAL;
            match e.ints.as_mut().and_then(|ints| ints.get_mut(0)) {
                Some(slot) => *slot = id,
                None => return Some(NOT_MODELLED("an effect without integers")),
            }
            e.floats[0] = 0;
            e.floats[1] = 0;
            e.floats[2] = 0;
            for (i, text) in [enter, beat, exit].iter().enumerate() {
                e.strings[i] = game_effect::Exo::of(text);
            }
            if runner.object_kind(me).is_some() {
                let env = SimEnv { runner: &mut *runner };
                if game_effect::set_creator(&mut e, me, &|id, spell| env.creator_and_spell(id, spell)).is_err() {
                    return Some(NOT_MODELLED("an effect's creator"));
                }
            }
            let handle = runner.new_engine(Engine::Effect(Box::new(e)));
            HostAnswer::Push(vec![Value::Engine(ENGINE_EFFECT, handle)])
        }
        r if effect_constructors::ROUTINES.contains(&r) => {
            let made = {
                let mut env = SimEnv { runner: &mut *runner };
                effect_constructors::construct(&mut env, me, r, args)?
            };
            match made {
                Ok(e) => {
                    let handle = runner.new_engine(Engine::Effect(Box::new(e)));
                    HostAnswer::Push(vec![Value::Engine(ENGINE_EFFECT, handle)])
                }
                Err(Left) => NOT_MODELLED("an effect constructor the simulation can't work out"),
            }
        }
        "ApplyEffectToObject" => apply_effect_to_object(runner, observer, int(args, 0)?, effect(runner, args, 1)?, object(args, 2)?, match args.get(3)? {
            Value::Float(v) => *v,
            _ => return None,
        }),
        // --- items and names ------------------------------------------------------------------
        "GetItemInSlot" => push_object(item_in_slot(runner, int(args, 0)?, object(args, 1)?)),
        // GetBaseItemType: the item's baseitems.2da row, 0x100 for anything but an item.
        "GetBaseItemType" => push_int(crate::host::find_item(&runner.server, object(args, 0)?).map_or(BASE_ITEM_INVALID, |i| i.base_item as i32)),
        "GetName" => name(runner, object(args, 0)?),
        // --- facing ---------------------------------------------------------------------------
        "SetFacing" => {
            let degrees = match args.first()? {
                Value::Float(v) => *v,
                _ => return None,
            };
            if !degrees.is_finite() {
                return Some(NOT_MODELLED("a NaN or infinite facing"));
            }
            let angle = (degrees as f64 * builtins::DEGREES_TO_RADIANS) as f32 as f64;
            turn(runner, me, [angle.cos() as f32, angle.sin() as f32, 0.0])
        }
        "SetFacingPoint" => {
            let target = match (args.first()?, args.get(1)?, args.get(2)?) {
                (Value::Float(x), Value::Float(y), Value::Float(z)) => [*x, *y, *z],
                _ => return None,
            };
            let Some(at) = runner.server.area.as_ref().and_then(|a| a.get(ObjectId(me))).map(|t| t.object().position()) else { return Some(HostAnswer::Push(Vec::new())) };
            let d: [f32; 3] = std::array::from_fn(|i| target[i] - at[i]);
            if d.iter().any(|c| c.is_nan()) {
                return Some(NOT_MODELLED("a NaN facing point"));
            }
            if d == [0.0; 3] {
                return Some(HostAnswer::Push(Vec::new()));
            }
            turn(runner, me, builtins::normalize(d))
        }
        // --- effects --------------------------------------------------------------------------
        "GetFirstEffect" | "GetNextEffect" => effect_walk(runner, object(args, 0)?, routine == "GetFirstEffect"),
        // GetIsLinkImmune: nothing for an object that isn't a creature; else
        // the effect, then each of its links, is stopped by an immunity gameeffects.2da's row
        // names and the creature has. (The game also sends the feedback messages to the clients.)
        "GetIsLinkImmune" => {
            let (target, e) = (object(args, 0)?, effect(runner, args, 1)?);
            if creature(runner, target).is_none() {
                return Some(push_int(0));
            }
            match crate::combat::with_view(runner, observer, |v| link_immune(v, ObjectId(target), &e, 0)) {
                Some(Ok(immune)) => push_int(immune as i32),
                _ => NOT_MODELLED("an immunity the combat view can't work out"),
            }
        }
        "GetIsEffectValid" => {
            let e = effect(runner, args, 0)?;
            push_int((e.kind != 0 && e.with_id != 0 && e.duration_type() <= DURATION_LAST_VALID) as i32)
        }
        "GetEffectType" => {
            let e = effect(runner, args, 0)?;
            match game_effect::script_type(e.kind, || e.int(0)) {
                Some(v) => push_int(v),
                None => NOT_MODELLED("an effect of type 8 without integers"),
            }
        }
        "GetEffectDurationType" => push_int(effect(runner, args, 0)?.duration_type() as i32),
        "GetEffectSubType" => push_int((effect(runner, args, 0)?.subtype & game_effect::KIND_BITS) as i32),
        "GetEffectCreator" => push_object(effect(runner, args, 0)?.creator),
        "GetEffectSpellId" => push_int(effect(runner, args, 0)?.spell),
        // --- talents --------------------------------------------------------------------------
        "TalentSpell" => new_talent(runner, 0, int(args, 0)?, INVALID, -1),
        "TalentFeat" => new_talent(runner, 1, int(args, 0)?, INVALID, -1),
        "TalentSkill" => new_talent(runner, 2, int(args, 0)?, INVALID, -1),
        "GetIsTalentValid" => push_int((talent(runner, args, 0)?.0 != TALENT_INVALID) as i32),
        "GetTypeFromTalent" => push_int(talent(runner, args, 0)?.0),
        "GetIdFromTalent" => push_int(talent(runner, args, 0)?.1),
        "GetCategoryFromTalent" => {
            let (kind, id) = talent(runner, args, 0)?;
            let tables = runner.server.rules.rule_tables.as_ref()?;
            push_int(match kind {
                0 => usize::try_from(id).ok().and_then(|i| tables.spells.get(i)).map_or(0, |s| s.category),
                1 => u16::try_from(id).ok().and_then(|i| tables.feats.get(i as usize)).filter(|f| f.defined).map_or(0, |f| f.category),
                _ => 0,
            })
        }
        "GetCreatureHasTalent" => {
            let (kind, id) = talent(runner, args, 0)?;
            has_talent_answer(runner, object(args, 1)?, kind, id)
        }
        "GetCreatureTalentBest" => {
            let request = TalentRequest::best(int(args, 0)?, int(args, 1)?, int(args, 3)?, int(args, 4)?, int(args, 5)?);
            creature_talent(runner, object(args, 2)?, request)
        }
        "GetCreatureTalentRandom" => creature_talent(runner, object(args, 1)?, TalentRequest::random(int(args, 0)?, int(args, 2)?)),
        _ => return None,
    })
}

/// GetUserActionsPending: the calling creature's combat round holds an
/// attack the player queued whose target and attacker both exist
/// and aren't dead creatures. The simulation queues no attack for a player (its actions' flag
/// is 0), so an action carrying the flag is left unmodelled rather than guessed at.
fn user_actions_pending(runner: &Runner, me: u32) -> HostAnswer {
    let Some(c) = creature(runner, me) else { return push_int(0) };
    if c.combat_round.actions.iter().any(|a| a.param_84 != 0) {
        return NOT_MODELLED("a round action queued by the user");
    }
    push_int(0)
}

/// GetItemInSlot(slot, creature): the item equipped in the inventory slot (its bit
/// is the equipment's key), for slots 0-10 and 14-19; OBJECT_INVALID otherwise.
fn item_in_slot(runner: &Runner, slot: i32, id: u32) -> u32 {
    let Some(c) = creature(runner, id) else { return INVALID };
    if !(0..=10).contains(&slot) && !(14..=19).contains(&slot) {
        return INVALID;
    }
    c.equipment.iter().find(|(bit, _)| *bit == 1u32 << slot).map_or(INVALID, |(_, item)| item.object.id.0)
}

/// GetName: an object's localized display name in English (creature first/last name
/// or door/placeable/trigger/item `loc_name`), returning `""` when missing or empty.
fn name(runner: &mut Runner, id: u32) -> HostAnswer {
    if runner.object_kind(id).is_none() {
        return HostAnswer::Push(vec![Value::String(String::new())]);
    }
    let talk = crate::dialogue::talk_table(runner);
    let talk: &dyn tsl_world::loc::Talk = match &talk {
        Some(t) => &**t,
        None => &tsl_world::loc::NoTalk,
    };
    let full: Vec<u8> = if let Some(c) = creature(runner, id) {
        let (mut first, mut last) = (c.stats.first_name.clone(), c.stats.last_name.clone());
        let (first, last) = (first.get_string(0, 0, talk), last.get_string(0, 0, talk));
        match (first.is_empty(), last.is_empty()) {
            (false, false) => [first.as_slice(), b" ", last.as_slice()].concat(),
            _ => [first, last].concat(),
        }
    } else if let Some(thing) = runner.thing(id) {
        let mut loc = match thing {
            Thing::Door(d) => Some(d.loc_name.clone()),
            Thing::Placeable(p) => Some(p.loc_name.clone()),
            Thing::Trigger(t) => Some(t.loc_name.clone()),
            Thing::Waypoint(w) => Some(w.localized_name.clone()),
            Thing::Store(s) => Some(s.loc_name.clone()),
            _ => None,
        };
        loc.as_mut().map(|l| l.get_string(0, 0, talk)).unwrap_or_default()
    } else if let Some(item) = crate::host::find_item(&runner.server, id) {
        let mut loc = item.localized_name.clone();
        loc.get_string(0, 0, talk)
    } else {
        Vec::new()
    };
    HostAnswer::Push(vec![Value::String(full.iter().map(|&b| b as char).collect())])
}

/// SetFacing / SetFacingPoint's turn of the calling object, an object above an area:
/// CSWSObject::SetOrientation (its dirty flag). Nothing for a caller that isn't there.
fn turn(runner: &mut Runner, me: u32, orientation: [f32; 3]) -> HostAnswer {
    if runner.object_kind(me).is_some()
        && let Some(area) = runner.server.area.as_mut()
        && let Some(t) = area.objects.get_mut(&ObjectId(me))
    {
        let bits = orientation.map(f32::to_bits);
        t.object_mut().set_orientation(bits);
        if let Some(q) = runner.server.dialogue.gui_feed.as_mut() {
            q.push_back(crate::dialogue::GuiArrival::SetFacing { object: me, orientation: bits });
        }
    }
    HostAnswer::Push(Vec::new())
}

/// GetFirstEffect / GetNextEffect: the next effect on the object that
/// has the id flag, isn't the hidden type and is temporary or permanent - its copy - and the
/// walk index moves past it; past the last the index goes back to 0 and
/// the "no effect" (a new CGameEffect(1), taking the next id) is the answer. GetFirstEffect
/// starts at 0. No object: the "no effect", nothing written.
fn effect_walk(runner: &mut Runner, id: u32, first: bool) -> HostAnswer {
    let found = match runner.object_kind(id) {
        None => None,
        Some(_) => match creature(runner, id) {
            None => None,
            Some(c) => {
                let start = if first { 0 } else { runner.server.state(id).map_or(0, |s| s.effect_walk) as usize };
                let list = &c.effects;
                let at = (start..list.len()).find(|&i| {
                    let e = &list[i].data;
                    e.with_id != 0 && e.kind != EFFECT_TYPE_HIDDEN && matches!(e.duration_type(), game_effect::DURATION_TEMPORARY | game_effect::DURATION_PERMANENT)
                });
                let next = at.map_or(0, |i| i + 1) as u16;
                let copy = at.map(|i| list[i].data.clone());
                runner.server.state_mut(id).effect_walk = next;
                copy
            }
        },
    };
    let e = found.unwrap_or_else(|| GameEffect::constructed(1, &mut runner.server.effect_counter));
    let handle = runner.new_engine(Engine::Effect(Box::new(e)));
    HostAnswer::Push(vec![Value::Engine(ENGINE_EFFECT, handle)])
}

/// The view tsl-ai's talent code reads: the area's creatures, rand's seed, and the party's
/// items' cast-spell properties (a party member's inventory).
fn view(runner: &Runner) -> Option<RulesView<'_>> {
    let tables = runner.server.rules.rule_tables.as_ref()?;
    let creatures = runner.server.area.as_ref()?.objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some(&c.data) } else { None }).collect();
    let mut server = crate::creature_stats::rules_server(runner);
    server.party_item_casts = tsl_world::ai_view::repository_casts_of(&runner.server.party.items, tables);
    Some(RulesView::new(tables, creatures, server))
}

/// A creature the talent code can work on: Some(Some) a creature of the area, Some(None) no
/// creature at all (a null one to the game), None one the area's view doesn't hold.
fn talent_subject(runner: &Runner, id: u32) -> Option<Option<ObjectId>> {
    if creature(runner, id).is_some() {
        return Some(Some(ObjectId(id)));
    }
    match runner.object_kind(id) {
        Some(tsl_nwscript::commands::kind::CREATURE) => None,
        _ => Some(None),
    }
}

/// GetCreatureHasTalent: 0 for no creature.
fn has_talent_answer(runner: &Runner, id: u32, kind: i32, talent_id: i32) -> HostAnswer {
    let Some(subject) = talent_subject(runner, id) else { return NOT_MODELLED("a creature outside the area") };
    let Some(c) = subject else { return push_int(0) };
    let Some(view) = view(runner) else { return NOT_MODELLED("no rule tables") };
    match has_talent(&view, c, kind, talent_id) {
        Ok(v) => push_int(v as i32),
        Err(Left) => NOT_MODELLED("a talent test the lift leaves to the game"),
    }
}

/// GetCreatureTalentBest / GetCreatureTalentRandom: a
/// null creature gives an invalid talent without a roll; else rand picks a side and the side's
/// choice a talent, the seed moving on.
fn creature_talent(runner: &mut Runner, id: u32, request: TalentRequest) -> HostAnswer {
    let Some(subject) = talent_subject(runner, id) else { return NOT_MODELLED("a creature outside the area") };
    let Some(c) = subject else { return new_talent(runner, TALENT_INVALID, TALENT_INVALID, INVALID, -1) };
    let seed = runner.server.rand_seed;
    let hint = runner.talent_hint;
    let picked: Answer<_> = match view(runner) {
        Some(view) => pick_talent(&view, c, request, seed).map(|p| match hint {
            Some(game) if !same_talent(&p, game) => games_pick(&view, c, request, p, game),
            _ => p,
        }),
        None => return NOT_MODELLED("no rule tables"),
    };
    match picked {
        Ok(p) => {
            runner.server.rand_seed = p.seed;
            new_talent_full(runner, Engine::Talent { kind: p.kind, id: p.id, item: p.item, property: p.property, class: p.class, caster_level: p.caster_level, meta: 0xff })
        }
        Err(Left) => NOT_MODELLED("a talent choice the lift leaves to the game"),
    }
}

/// Replaying (the seed search, replay.rs): a picker for what a recorded GetCreatureTalentBest /
/// Random call draws from rand, over the world as it is: the seed after the call from
/// `seed`, None where the simulation can't tell (a creature outside the area, a choice the
/// lift leaves). A null creature draws nothing.
pub(crate) fn talent_draws(runner: &Runner) -> Option<impl Fn(&str, &[Value], u32) -> Option<u32> + '_> {
    let view = view(runner)?;
    Some(move |name: &str, args: &[Value], seed: u32| {
        let (id, request) = match name {
            "GetCreatureTalentBest" => (object(args, 2)?, TalentRequest::best(int(args, 0)?, int(args, 1)?, int(args, 3)?, int(args, 4)?, int(args, 5)?)),
            "GetCreatureTalentRandom" => (object(args, 1)?, TalentRequest::random(int(args, 0)?, int(args, 2)?)),
            _ => return None,
        };
        match talent_subject(runner, id)? {
            None => Some(seed),
            Some(c) => pick_talent(&view, c, request, seed).ok().map(|p| p.seed),
        }
    })
}

/// Whether a pick is the talent (type, id) the game's call returned.
fn same_talent(p: &PickedTalent, (kind, id): (Option<i32>, Option<i32>)) -> bool {
    id.is_none_or(|id| id == p.id) && kind.is_none_or(|k| k == p.kind)
}

/// Replaying: the game's rand picked `game` where the simulation's seed picked `ours` (the
/// seed is shared with everything the client draws, so it is the game's only at attacks). The
/// picker over other seeds finds the game's talent with the fields its side gives it (a
/// power's class and caster level); the seed moves on as the simulation's pick moved it. None
/// of 512 seeds finding it (a talent the simulation's creature doesn't have): ours stays.
fn games_pick(view: &RulesView<'_>, c: ObjectId, request: TalentRequest, ours: PickedTalent, game: (Option<i32>, Option<i32>)) -> PickedTalent {
    let mut seed = ours.seed;
    for _ in 0..512 {
        seed = tsl_rules::dice::rand_step(seed).0;
        if let Ok(p) = pick_talent(view, c, request, seed)
            && same_talent(&p, game)
        {
            return PickedTalent { seed: ours.seed, ..p };
        }
    }
    ours
}

/// : an effect the creature is immune to, or any linked to it (to a depth of 16).
fn link_immune(v: &mut RulesView<'_>, target: ObjectId, e: &GameEffect, depth: u32) -> Answer<bool> {
    use tsl_combat::Calls as _;
    if depth > 16 {
        return Err(Left);
    }
    // GetInteger(0) is read whatever the type; type 8 goes by it.
    let first = if e.kind == 8 { e.int(0).ok_or(Left)? } else { e.int_or_zero(0) };
    if v.immune_to_effect(target, e.kind, first, e.creator)? {
        return Ok(true);
    }
    for link in e.links.iter().flatten() {
        if link_immune(v, target, link, depth + 1)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The constructors' world: the runner's objects, the effect id counter and the rules' counts.
struct SimEnv<'a> {
    runner: &'a mut Runner,
}

impl Env for SimEnv<'_> {
    fn effect_counter(&mut self) -> &mut u64 {
        &mut self.runner.server.effect_counter
    }

    fn creator_and_spell(&self, id: u32, spell: i32) -> Answer<(u32, i32)> {
        use tsl_nwscript::commands::kind;
        match self.runner.object_kind(id) {
            None => Ok((id, spell)),
            Some(k) if k <= kind::LAST_WITHOUT_POSITION => Ok((id, spell)),
            Some(kind::CREATURE) => Ok((id, self.runner.creature_of(id).map_or(-1, |c| c.data.effect_fields.effect_spell_id))),
            Some(kind::AREA_OF_EFFECT) => match self.runner.server.area.as_ref().and_then(|a| a.get(ObjectId(id))) {
                Some(Thing::AreaOfEffect(a)) => Ok((a.creator, a.spell_id as i32)),
                _ => Err(Left),
            },
            Some(kind::PLACEABLE) => {
                let field = (tsl_events::handlers::placeable::field::EFFECT_SPELL.offset, 4);
                let spell = self.runner.server.state(id).and_then(|s| s.handler_fields.get(&field).copied()).unwrap_or(u32::MAX);
                Ok((id, spell as i32))
            }
            Some(kind::ITEM | kind::TRIGGER | kind::DOOR | kind::WAYPOINT | kind::ENCOUNTER | kind::STORE | kind::SOUND) => Ok((id, -1)),
            Some(_) => Err(Left),
        }
    }

    fn object_exists(&self, id: u32) -> bool {
        self.runner.object_kind(id).is_some()
    }

    fn is_creature(&self, id: u32) -> bool {
        self.runner.creature_of(id).is_some()
    }

    fn any_race(&self) -> Answer<i32> {
        Ok(self.runner.server.rules.rule_tables.as_ref().ok_or(Left)?.races.len() as i32)
    }

    fn skill_count(&self) -> Answer<i32> {
        Ok(self.runner.server.rules.rule_tables.as_ref().ok_or(Left)?.skills.len() as i32)
    }

    fn spell_count(&self) -> Answer<i32> {
        Ok(self.runner.server.rules.rule_tables.as_ref().ok_or(Left)?.spells.len() as i32)
    }

    fn effect(&self, value: &Value) -> Option<GameEffect> {
        effect(self.runner, std::slice::from_ref(value), 0)
    }

    fn location(&self, value: &Value) -> Option<[f32; 3]> {
        match value {
            Value::Engine(crate::script::ENGINE_LOCATION, h) => match self.runner.engine_value(*h)? {
                Engine::Location { position, .. } => Some(*position),
                _ => None,
            },
            _ => None,
        }
    }
}

fn apply_effect_to_object(runner: &mut Runner, observer: &mut dyn Observer, duration_type: i32, mut e: GameEffect, target: u32, seconds: f32) -> HostAnswer {
    use tsl_rules::Effects as _;
    match duration_type {
        0 => e.subtype &= !game_effect::DURATION_BITS,
        1 => {
            // A temporary effect with non-positive duration (e.g. k_sup_droid Carbonite Projector
            // subtracting 6.0 from a 4.0 s duration on a made Reflex save -> -2.0 s) has no
            // active lifetime and must not briefly apply debilitation / ClearAllActions for 1 tick.
            if !(seconds > 0.0) {
                return HostAnswer::Push(Vec::new());
            }
            e.subtype = e.subtype & !game_effect::DURATION_BITS | game_effect::DURATION_TEMPORARY;
            e.duration = effect_constructors::x87_float(seconds.to_bits());
        }
        _ => e.subtype = e.subtype & !game_effect::DURATION_BITS | game_effect::DURATION_PERMANENT,
    }
    if runner.object_kind(target).is_none() {
        return HostAnswer::Push(Vec::new());
    }
    if creature(runner, target).is_none() {
        // Apply visual effects (EffectVisualEffect / EffectLink containing visuals) on doors and
        // placeables so force-cage shields, floor-screen VFX, and their visualeffects.2da sounds
        // reach the client (R2-03, R2-29). Other non-visual effects on non-creatures remain no-ops.
        if matches!(runner.thing(target), Some(Thing::Door(_) | Thing::Placeable(_))) {
            apply_object_visual_effect(runner, target, &e);
        }
        return HostAnswer::Push(Vec::new());
    }
    let link = e.kind == game_effect::TYPE_LINK;
    let push = has_force_push(&e);
    let c = ObjectId(target);
    let apply = |v: &mut RulesView| {
        if link {
            v.set_only_visuals(c, 1);
        }
        let handle = v.add_loose(e);
        let result = tsl_rules::effect_list::apply_effect(v, c, handle, 0, 1);
        v.set_only_visuals(c, 0);
        result
    };
    // A force push asks the area's walkmesh (TestDirectLine with the target's walker): the
    // view with the simulation's head facts for the target, strict as the plain one.
    let applied = if push { crate::combat::with_push_view(runner, observer, target, apply) } else { crate::combat::with_view_modelled(runner, observer, None, false, apply) };
    match applied {
        Some(Ok(())) => HostAnswer::Push(Vec::new()),
        _ => NOT_MODELLED("an effect the rules' ApplyEffect leaves"),
    }
}

/// The effect or one of its links is a force push (type 60).
fn has_force_push(e: &GameEffect) -> bool {
    e.kind == tsl_rules::effect_state::TYPE_FORCE_PUSH || e.links.iter().flatten().any(|l| has_force_push(l))
}

/// Applies visual effects (`TYPE_VISUAL` or visual children of `TYPE_LINK`) to a non-creature
/// object (door or placeable): instant/"F" visuals emit a one-shot VFX request; lasting visuals
/// join `State::looping_visuals` (synced by `vfx::sync_area` and `'U'` 0x8).
fn apply_object_visual_effect(runner: &mut Runner, target: u32, e: &GameEffect) {
    if e.kind == game_effect::TYPE_LINK {
        for link in e.links.iter().flatten() {
            apply_object_visual_effect(runner, target, link);
        }
        return;
    }
    if e.kind != game_effect::TYPE_VISUAL {
        return;
    }
    let ints = e.ints.as_deref().unwrap_or(&[]);
    let visual = ints.first().copied().unwrap_or(0);
    let flag = ints.get(1).copied().unwrap_or(0) as u8;
    let obj0 = e.objects.first().copied().unwrap_or(INVALID);
    let other = if obj0 == INVALID { e.creator } else { obj0 };
    let instant = (e.subtype & game_effect::DURATION_BITS) == game_effect::DURATION_INSTANT;
    let fire_and_forget = runner
        .server
        .resman
        .read("visualeffects", tsl_formats::ResType(2017))
        .ok()
        .flatten()
        .and_then(|b| tsl_formats::twoda::TwoDA::parse(&b).ok())
        .and_then(|t| {
            let label = visual.to_string();
            let row = t.row_labels.iter().position(|l| l.trim() == label)?;
            t.get(row, "type_fd").map(|v| v.trim().eq_ignore_ascii_case("F"))
        })
        .unwrap_or(false);
    if instant || fire_and_forget {
        let pos = runner.thing(target).map_or([0.0; 3], |t| t.object().position());
        runner.server.vfx.requests.push(crate::vfx::Request::Once {
            visual: visual as u16,
            on: target,
            point: pos,
            other,
            flag,
        });
    } else {
        let now = runner.now();
        let temporary = (e.subtype & game_effect::DURATION_BITS) == game_effect::DURATION_TEMPORARY;
        let dur = f32::from_bits(e.duration);
        let deadline = if temporary && dur.is_finite() && dur > 0.0 {
            let ms = (f64::from(dur) * 1000.0).round().clamp(1.0, u32::MAX as f64) as u32;
            runner.server.clock.add(now, (0, ms))
        } else {
            None
        };
        let st = runner.server.state_mut(target);
        if !st.looping_visuals.iter().any(|&(v, o, _)| v == visual as u16 && o == other) {
            st.looping_visuals.push((visual as u16, other, flag));
        }
        if let Some(until) = deadline {
            if let Some(entry) = st.looping_visual_deadlines.iter_mut().find(|(v, o, _)| *v == visual as u16 && *o == other) {
                entry.2 = until;
            } else {
                st.looping_visual_deadlines.push((visual as u16, other, until));
            }
        }
    }
}

/// A CSWSCreature field the combat round keeps beside it (`creature_fields`).
/// CancelCombat(creature) : tsl-combat's `state::cancel_combat` for a
/// creature (`combat::cancel_combat`): ClearAllActions(1), SetCombatState(0, 1, 0), the last
/// hostile actor forgotten, ClearHostileActionsVersus(0) (every hostile run's group out of the
/// queue), EndCombatRound(0), the round's engaged target forgotten. The client creature's combat
/// mode is the client's.
fn cancel_combat(runner: &mut Runner, observer: &mut dyn Observer, id: u32) -> HostAnswer {
    if creature(runner, id).is_none() {
        return HostAnswer::Push(Vec::new());
    }
    if !crate::combat::cancel_combat(runner, id, 0, observer) {
        return NOT_MODELLED("a combat round the rules can't end");
    }
    HostAnswer::Push(Vec::new())
}

/// SetCreator's (creator, spell) for `id` as the effect constructors here take it (`SimEnv`), for
/// the other modules that make effects (script_routines.rs: GetReflexAdjustedDamage's).
pub(crate) fn creator_and_spell(runner: &mut Runner, id: u32, spell: i32) -> tsl_rules::Answer<(u32, i32)> {
    SimEnv { runner }.creator_and_spell(id, spell)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::party_world::{
        CLASS_JEDI_CONSULAR, CLASS_JEDI_MASTER, CLASS_JEDI_SENTINEL, CLASS_JEDI_WEAPONMASTER,
        NPC_AISTYLE_JEDI_SUPPORT, NPC_AISTYLE_PARTY_RANGED,
    };
    use crate::server::Server;
    use tsl_nwscript::commands::globals;
    use tsl_nwscript::nss::Definitions;

    fn ask_int(r: &mut Runner, routine: &str, args: &[Value]) -> i32 {
        let mut obs = crate::script::Lenient::new(&r.scripts.defs);
        match answer(r, &mut obs, 0, routine, args) {
            Some(HostAnswer::Push(vals)) => match vals.first() {
                Some(Value::Int(v)) => *v,
                None => 0,
                other => panic!("unexpected {routine} push: {other:?}"),
            },
            other => panic!("unexpected {routine} answer: {other:?}"),
        }
    }

    fn setup_runner_with_pc(classes: &[(u8, u8)], abilities: [u8; 6], pr_und_prestige: u8) -> (Runner, u32) {
        let mut server = Server::blank_for_test();
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let pc_id = 0x7fff_ffffu32;
        let mut pc = tsl_world::Creature::new(ObjectId(pc_id));
        pc.object.tag = b"exile".to_vec();
        pc.stats.is_pc = 1;
        pc.party_member = 1;
        pc.stats.abilities = abilities;
        pc.stats.rules.class_count = classes.len().min(2) as u8;
        for (i, &(cid, lvl)) in classes.iter().take(2).enumerate() {
            pc.stats.rules.classes[i].class = cid;
            pc.stats.rules.classes[i].level = lvl;
        }
        area.objects.insert(ObjectId(pc_id), Thing::Creature(Box::new(crate::area::Creature {
            data: pc,
            pathfind: tsl_walkmesh::Walker::new(pc_id, 0.4, 0.4, 1.8),
        })));
        area.list.push(ObjectId(pc_id));
        server.area = Some(area);
        server.party.creatures = vec![pc_id];
        server.party.npcs = vec![-1];
        if pr_und_prestige != 0 {
            let key = crate::undivided_prestige::GLOBAL_UND_PRESTIGE.as_bytes();
            let _ = globals::add(&mut server.globals, key, globals::KIND_NUMBER);
            globals::set_value_number(&mut server.globals, key, pr_und_prestige);
        }
        (Runner::new(server, Definitions::parse("").unwrap()), pc_id)
    }

    #[test]
    fn get_and_set_npc_ai_style_entry132_defaults_and_overrides() {
        // 1. Echo Manipulator Exile (`PR_UND_PRESTIGE == 3`) defaults to Jedi Support (13).
        let (mut r_em, pc_em) = setup_runner_with_pc(
            &[(CLASS_JEDI_SENTINEL, 15), (CLASS_JEDI_MASTER, 1)],
            [12, 14, 14, 16, 12, 16],
            3,
        );
        assert_eq!(ask_int(&mut r_em, "GetNPCAIStyle", &[Value::Object(pc_em)]), i32::from(NPC_AISTYLE_JEDI_SUPPORT));

        // 2. Explicit SetNPCAIStyle to Ranged (11) or 0 is preserved on subsequent GetNPCAIStyle reads.
        ask_int(&mut r_em, "SetNPCAIStyle", &[Value::Object(pc_em), Value::Int(i32::from(NPC_AISTYLE_PARTY_RANGED))]);
        assert_eq!(ask_int(&mut r_em, "GetNPCAIStyle", &[Value::Object(pc_em)]), i32::from(NPC_AISTYLE_PARTY_RANGED));
        ask_int(&mut r_em, "SetNPCAIStyle", &[Value::Object(pc_em), Value::Int(0)]);
        assert_eq!(ask_int(&mut r_em, "GetNPCAIStyle", &[Value::Object(pc_em)]), 0);

        // 3. Echo Duelist Exile (`PR_UND_PRESTIGE == 1`) is skipped as martial hybrid (stays 0).
        let (mut r_ed, pc_ed) = setup_runner_with_pc(
            &[(CLASS_JEDI_CONSULAR, 15), (CLASS_JEDI_WEAPONMASTER, 1)],
            [14, 16, 12, 16, 14, 14],
            1,
        );
        assert_eq!(ask_int(&mut r_ed, "GetNPCAIStyle", &[Value::Object(pc_ed)]), 0);
    }
}
