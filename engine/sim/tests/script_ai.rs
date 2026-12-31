//! The script routines k_ai_master calls, answered over tsl-world (sim/src/script_ai.rs), on the
//! arena save: the AI's styles, the equipped items and names, the effect walk, the talents and
//! the facing - and a fight in which the AI's scripts run without a routine left unmodelled
//! (needs the install and the arena save; skipped without them).

use std::path::PathBuf;

use tsl_nwscript::commands::INVALID;
use tsl_nwscript::vm::Value;
use tsl_rules::game_effect::GameEffect;
use tsl_sim::script::{Answer, ENGINE_EFFECT, ENGINE_TALENT, Engine, Lenient, Runner};
use tsl_sim::script_ai::answer;
use tsl_sim::server::Server;
use tsl_world::ObjectId;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn arena() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_ARENA_SAVE", "");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or arena save; skipped");
        return None;
    }
    let server = Server::load_save(&game, &save).unwrap();
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(server, defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    r.queue_load_events();
    r.run_due_events(&mut lenient);
    tsl_sim::load::leader_change_begins(&mut r);
    tsl_sim::load::leader_set(&mut r);
    Some(r)
}

fn ask(r: &mut Runner, me: u32, routine: &str, args: &[Value]) -> Vec<Value> {
    let mut observer = Lenient::new(&r.scripts.defs);
    match answer(r, &mut observer, me, routine, args) {
        Some(Answer::Push(v)) => v,
        other => panic!("{routine}: {other:?}"),
    }
}

fn int_of(v: &[Value]) -> i32 {
    match v {
        [Value::Int(i)] => *i,
        _ => panic!("{v:?}"),
    }
}

fn object_of(v: &[Value]) -> u32 {
    match v {
        [Value::Object(o)] => *o,
        _ => panic!("{v:?}"),
    }
}

fn talent(r: &mut Runner, kind: &str, id: i32) -> Value {
    match ask(r, INVALID, kind, &[Value::Int(id)]).as_slice() {
        [t @ Value::Engine(ENGINE_TALENT, _)] => t.clone(),
        v => panic!("{v:?}"),
    }
}

#[test]
fn styles_items_and_names() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let c = r.creature_of(player).unwrap().data.clone();
    // GetNPCAIStyle is the creature's AIState; an object that isn't a creature gives 0.
    assert_eq!(int_of(&ask(&mut r, player, "GetNPCAIStyle", &[Value::Object(player)])), c.stats.ai_state as i32);
    assert_eq!(int_of(&ask(&mut r, player, "GetNPCAIStyle", &[Value::Object(INVALID)])), 0);
    let table = r.server.party.table.as_ref().unwrap().ai_state;
    assert_eq!(int_of(&ask(&mut r, player, "GetPartyAIStyle", &[])), table as i32);
    // Nothing queued by a user.
    assert_eq!(int_of(&ask(&mut r, player, "GetUserActionsPending", &[])), 0);
    // A creature that never fought: the last round's kind is -1 (the constructor's), no combat feat.
    assert_eq!(int_of(&ask(&mut r, player, "GetLastAttackAction", &[Value::Object(player)])), -1);
    assert_eq!(int_of(&ask(&mut r, player, "GetLastCombatFeatUsed", &[Value::Object(player)])), 0);
    // The equipped items by slot: the slot's bit keys the equipment.
    assert!(!c.equipment.is_empty(), "the player wears something");
    for (bit, item) in &c.equipment {
        let slot = bit.trailing_zeros() as i32;
        let found = object_of(&ask(&mut r, player, "GetItemInSlot", &[Value::Int(slot), Value::Object(player)]));
        assert_eq!(found, item.object.id.0, "slot {slot}");
        assert_eq!(int_of(&ask(&mut r, player, "GetBaseItemType", &[Value::Object(found)])), item.base_item as i32);
    }
    assert_eq!(object_of(&ask(&mut r, player, "GetItemInSlot", &[Value::Int(12), Value::Object(player)])), INVALID);
    assert_eq!(object_of(&ask(&mut r, player, "GetItemInSlot", &[Value::Int(0), Value::Object(INVALID)])), INVALID);
    assert_eq!(int_of(&ask(&mut r, player, "GetBaseItemType", &[Value::Object(player)])), 0x100);
    // GetName: the creature's first and last name.
    let name = ask(&mut r, player, "GetName", &[Value::Object(player)]);
    assert!(matches!(name.as_slice(), [Value::String(s)] if !s.is_empty()), "{name:?}");
    eprintln!("the player is called {name:?}");
    // Nothing there: the empty name (what the game answered in every recorded call).
    assert_eq!(ask(&mut r, player, "GetName", &[Value::Object(INVALID)]), vec![Value::String(String::new())]);
}

#[test]
fn the_facing_turns_the_caller() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let at = r.creature_of(player).unwrap().data.object.position();
    ask(&mut r, player, "SetFacingPoint", &[Value::Float(at[0]), Value::Float(at[1] + 5.0), Value::Float(at[2])]);
    let o = r.creature_of(player).unwrap().data.object.orientation();
    assert!(o[0].abs() < 1e-6 && (o[1] - 1.0).abs() < 1e-6, "{o:?}");
    // The point it stands on changes nothing.
    ask(&mut r, player, "SetFacingPoint", &[Value::Float(at[0]), Value::Float(at[1]), Value::Float(at[2])]);
    assert_eq!(r.creature_of(player).unwrap().data.object.orientation(), o);
    // SetFacing(degrees): (cos, sin, 0).
    ask(&mut r, player, "SetFacing", &[Value::Float(180.0)]);
    let o = r.creature_of(player).unwrap().data.object.orientation();
    assert!((o[0] + 1.0).abs() < 1e-6 && o[1].abs() < 1e-3, "{o:?}");
}

#[test]
fn the_effect_walk_skips_what_scripts_never_see() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let valid = |r: &mut Runner, e: &Value| int_of(&ask(r, player, "GetIsEffectValid", std::slice::from_ref(e)));
    let first = |r: &mut Runner, routine: &str| match ask(r, player, routine, &[Value::Object(player)]).as_slice() {
        [e @ Value::Engine(ENGINE_EFFECT, _)] => e.clone(),
        v => panic!("{v:?}"),
    };
    // Replace the list with three effects: a hidden icon, a temporary one and an instant one
    // after a permanent one.
    let make = |kind: u16, subtype: u16, spell: i32, creator: u32| {
        let mut e = GameEffect::new(100 + kind as u64, 1);
        e.kind = kind;
        e.subtype = subtype;
        e.spell = spell;
        e.creator = creator;
        tsl_world::effects::Effect::of(e)
    };
    {
        let area = r.server.area.as_mut().unwrap();
        let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(player)) else { panic!("the player") };
        c.data.effects = vec![make(67, 2, -1, INVALID), make(15, 1, 5, player), make(3, 0, -1, INVALID), make(7, 2, 9, player)];
    }
    let e = first(&mut r, "GetFirstEffect");
    assert_eq!(valid(&mut r, &e), 1);
    // The hidden type is skipped: the walk begins at the temporary effect (type 15: EFFECT_TYPE 9).
    assert_eq!(int_of(&ask(&mut r, player, "GetEffectType", std::slice::from_ref(&e))), 9);
    assert_eq!(int_of(&ask(&mut r, player, "GetEffectDurationType", std::slice::from_ref(&e))), 1);
    assert_eq!(int_of(&ask(&mut r, player, "GetEffectSpellId", std::slice::from_ref(&e))), 5);
    assert_eq!(object_of(&ask(&mut r, player, "GetEffectCreator", std::slice::from_ref(&e))), player);
    // The instant one is skipped too; the permanent one (type 7: EFFECT_TYPE 3) is next.
    let e = first(&mut r, "GetNextEffect");
    assert_eq!(valid(&mut r, &e), 1);
    assert_eq!(int_of(&ask(&mut r, player, "GetEffectType", std::slice::from_ref(&e))), 3);
    // Past the end: no effect, and the walk starts over.
    let e = first(&mut r, "GetNextEffect");
    assert_eq!(valid(&mut r, &e), 0);
    assert_eq!(r.server.state(player).map_or(9, |s| s.effect_walk), 0);
    let e = first(&mut r, "GetFirstEffect");
    assert_eq!(int_of(&ask(&mut r, player, "GetEffectType", std::slice::from_ref(&e))), 9);
    // An object that isn't there has no effects; each "no effect" took an id.
    let before = r.server.effect_counter;
    let none = match ask(&mut r, player, "GetFirstEffect", &[Value::Object(INVALID)]).as_slice() {
        [e @ Value::Engine(ENGINE_EFFECT, _)] => e.clone(),
        v => panic!("{v:?}"),
    };
    assert_eq!(valid(&mut r, &none), 0);
    assert_eq!(r.server.effect_counter, before + 1);
    // The default structure is no effect either.
    assert_eq!(valid(&mut r, &Value::Engine(ENGINE_EFFECT, 0)), 0);
}

#[test]
fn talents_are_made_read_and_chosen() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    // The constructors and what reads them back.
    let spell = talent(&mut r, "TalentSpell", 23);
    assert_eq!(int_of(&ask(&mut r, player, "GetTypeFromTalent", std::slice::from_ref(&spell))), 0);
    assert_eq!(int_of(&ask(&mut r, player, "GetIdFromTalent", std::slice::from_ref(&spell))), 23);
    assert_eq!(int_of(&ask(&mut r, player, "GetIsTalentValid", std::slice::from_ref(&spell))), 1);
    // Spell 23's category in spells.2da (0x1301).
    assert_eq!(int_of(&ask(&mut r, player, "GetCategoryFromTalent", std::slice::from_ref(&spell))), 0x1301);
    let feat = talent(&mut r, "TalentFeat", 17);
    assert_eq!(int_of(&ask(&mut r, player, "GetTypeFromTalent", std::slice::from_ref(&feat))), 1);
    assert_eq!(int_of(&ask(&mut r, player, "GetCategoryFromTalent", std::slice::from_ref(&feat))), 0x1104);
    let skill = talent(&mut r, "TalentSkill", 3);
    assert_eq!(int_of(&ask(&mut r, player, "GetTypeFromTalent", std::slice::from_ref(&skill))), 2);
    assert_eq!(int_of(&ask(&mut r, player, "GetCategoryFromTalent", std::slice::from_ref(&skill))), 0);
    // A null creature gives an invalid talent without a roll.
    let seed = r.server.rand_seed;
    let none = match ask(&mut r, player, "GetCreatureTalentRandom", &[Value::Int(0xffff), Value::Object(INVALID), Value::Int(0)]).as_slice() {
        [t @ Value::Engine(ENGINE_TALENT, _)] => t.clone(),
        v => panic!("{v:?}"),
    };
    assert_eq!(int_of(&ask(&mut r, player, "GetIsTalentValid", std::slice::from_ref(&none))), 0);
    assert_eq!(r.server.rand_seed, seed, "no roll for no creature");
    // Every creature of the area picks the same talent from the same seed, and what it picks it has.
    let ids: Vec<u32> = r.server.area.as_ref().unwrap().list.iter().filter(|id| r.creature_of(id.0).is_some()).map(|id| id.0).collect();
    let (mut picked, mut valid, mut items_picked) = (0, 0, 0);
    for id in ids {
        let mut results = Vec::new();
        for _ in 0..2 {
            r.server.rand_seed = 12345;
            let mut observer = Lenient::new(&r.scripts.defs);
            let got = match answer(&mut r, &mut observer, id, "GetCreatureTalentRandom", &[Value::Int(0xffff), Value::Object(id), Value::Int(0)]) {
                Some(Answer::Push(v)) => v,
                Some(Answer::NotModelled(why)) => {
                    results.clear();
                    let c = &r.creature_of(id).unwrap().data;
                    eprintln!("{id:#x}: left ({why}); party {}, classes {:?}, feats {}, inventory {:?}, equipment {:?}", c.party_member, [c.stats.rules.slot_class(0), c.stats.rules.slot_class(1)], 0, c.inventory.iter().map(|i| (i.base_item, i.properties[0].iter().map(|p| p.kind).collect::<Vec<_>>())).collect::<Vec<_>>(), c.equipment.iter().map(|(s, i)| (*s, i.properties[0].iter().map(|p| p.kind).collect::<Vec<_>>())).collect::<Vec<_>>());
                    break;
                }
                other => panic!("{other:?}"),
            };
            let t = got[0].clone();
            let (kind, tid) = (int_of(&ask(&mut r, id, "GetTypeFromTalent", std::slice::from_ref(&t))), int_of(&ask(&mut r, id, "GetIdFromTalent", std::slice::from_ref(&t))));
            results.push((kind, tid, r.server.rand_seed));
            // A spell an item gave carries the item and the property it came from.
            if let Value::Engine(_, h) = &t
                && let Some(Engine::Talent { item, property, .. }) = r.engine_value(*h)
                && *item != INVALID
            {
                let c = &r.creature_of(id).unwrap().data;
                let found = c.inventory.iter().chain(c.equipment.iter().map(|(_, i)| i)).find(|i| i.object.id.0 == *item).or_else(|| r.server.party.items.iter().find(|i| i.object.id.0 == *item));
                let found = found.expect("an item of the creature's");
                assert_eq!(found.properties[0][*property as usize].kind, 10, "the property is a cast-spell one");
                assert_eq!(found.properties[0][*property as usize].subtype as i32, tid);
                items_picked += 1;
            }
            if kind != -1 {
                let has = int_of(&ask(&mut r, id, "GetCreatureHasTalent", &[t, Value::Object(id)]));
                assert_eq!(has, 1, "{id:#x} picked ({kind}, {tid}) without having it");
            }
        }
        if results.len() == 2 {
            assert_eq!(results[0], results[1], "{id:#x}: the same seed gives the same talent");
            picked += 1;
            valid += (results[0].0 != -1) as i32;
        }
    }
    eprintln!("{picked} creatures picked a talent, {valid} of them a valid one, {items_picked} picks of an item's spell");
    assert!(picked > 0, "a creature whose talent the lift answers");
}

/// The fight of tests/combat.rs, with the AI's scripts running: none of the routines of
/// script_ai.rs is left unmodelled.
#[test]
fn the_ai_scripts_run_without_unmodelled_routines() {
    let Some(mut r) = arena() else { return };
    let mut lenient = Lenient::new(&r.scripts.defs);
    let player = r.server.party.creatures[0];
    let party = r.server.party.creatures.clone();
    let area = r.server.area.as_ref().expect("an area");
    let at = r.creature_of(player).expect("the player").data.object.position.map(f32::from_bits);
    let mut others: Vec<(u32, f32)> = area
        .list
        .iter()
        .filter_map(|id| area.creature(*id).map(|c| (id.0, c.data.object.position.map(f32::from_bits), c.data.object.current_hp)))
        .filter(|(id, _, hp)| !party.contains(id) && *hp > 0)
        .map(|(id, p, _)| (id, (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)))
        .collect();
    others.sort_by(|a, b| a.1.total_cmp(&b.1));
    let first = others[0].0;
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(first))
    {
        c.data.stats.faction = 1;
    }
    let first_at = r.creature_of(first).unwrap().data.object.position.map(f32::from_bits);
    r.set_position(player, [first_at[0] + 1.2, first_at[1], first_at[2]]);
    r.action_call(player, "ActionAttack", &[Value::Object(first), Value::Int(0)], None);
    for _ in 0..600 {
        r.frame(33_000, &mut lenient);
    }
    eprintln!("not modelled: {:?}", r.stats.not_modelled);
    eprintln!("answered leniently: {:?}", lenient.answered);
    let mine = [
        "GetNPCAIStyle", "GetPartyAIStyle", "GetUserActionsPending", "GetLastAttackAction", "GetItemInSlot", "GetFirstEffect", "GetNextEffect", "SetFacingPoint", "GetIsTalentValid", "GetTypeFromTalent",
        "GetIdFromTalent", "TalentSpell", "GetName", "GetCreatureTalentBest", "GetCreatureTalentRandom", "GetCreatureHasTalent",
    ];
    for routine in mine {
        assert!(!r.stats.not_modelled.contains_key(routine), "{routine} is still not modelled");
    }
}

#[test]
fn immunities_forms_and_the_rest() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let others: Vec<u32> = r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).filter(|&id| r.creature_of(id).is_some_and(|c| c.data.party_member == 0)).collect();
    let victim = others[0];
    // Effect type 0x12 is gameeffects.2da's row 1: the immunity columns it names.
    let column = {
        let t = r.server.rules.rule_tables.as_ref().unwrap().combat.game_effects.as_ref().unwrap();
        (0..34).find(|c| t.int_entry_at(1, c + 1).0.unwrap_or(0) != 0).expect("an immunity row 1 names")
    };
    let make = |kind: u16, ints: &[i32]| {
        let mut e = GameEffect::new(500 + kind as u64, 1);
        e.kind = kind;
        e.subtype = 2;
        for (i, v) in ints.iter().enumerate() {
            e.set_int(i, *v);
        }
        e
    };
    let handle = |r: &mut Runner, e: GameEffect| Value::Engine(ENGINE_EFFECT, r.new_engine(tsl_sim::script::Engine::Effect(Box::new(e))));
    let stopped = make(0x12, &[]);
    let any_race = r.server.rules.rule_tables.as_ref().unwrap().races.len() as i32;
    let ask_link = |r: &mut Runner, e: &Value| int_of(&ask(r, player, "GetIsLinkImmune", &[Value::Object(victim), e.clone()]));
    let e = handle(&mut r, stopped.clone());
    assert_eq!(ask_link(&mut r, &e), 0);
    // The creature takes an immunity (type 22: which, race, alignment) to what the row names.
    {
        let area = r.server.area.as_mut().unwrap();
        let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(victim)) else { panic!("the victim") };
        let ptrs = &mut c.data.stats.rules.effect_ptrs;
        tsl_world::effects::apply(&mut c.data.effects, ptrs, tsl_world::effects::Effect::of(make(22, &[column, any_race, 0])));
    }
    assert_eq!(ask_link(&mut r, &e), 1);
    // A link carrying such an effect is stopped, and an effect with nothing to stop is not.
    let mut link = make(0x28, &[]);
    link.links[0] = Some(Box::new(stopped));
    let l = handle(&mut r, link);
    assert_eq!(ask_link(&mut r, &l), 1);
    let harmless = handle(&mut r, make(0x28, &[]));
    assert_eq!(ask_link(&mut r, &harmless), 0);
    // Something that isn't a creature is never immune.
    assert_eq!(int_of(&ask(&mut r, player, "GetIsLinkImmune", &[Value::Object(INVALID), e])), 0);
    // SpeakString has nothing to answer; no form is active; the last result of a template's creature is 0.
    assert!(ask(&mut r, player, "SpeakString", &[Value::String("GEN_COMBAT_ACTIVE".into()), Value::Int(3)]).is_empty());
    assert_eq!(int_of(&ask(&mut r, player, "IsFormActive", &[Value::Object(victim), Value::Int(0x102)])), 0);
    assert_eq!(int_of(&ask(&mut r, player, "GetLastAttackResult", &[Value::Object(victim)])), 0);
}

#[test]
fn setters_write_what_the_getters_read() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let victim = r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| r.creature_of(id).is_some_and(|c| c.data.party_member == 0)).unwrap();
    ask(&mut r, player, "SetNPCAIStyle", &[Value::Object(victim), Value::Int(3)]);
    assert_eq!(int_of(&ask(&mut r, player, "GetNPCAIStyle", &[Value::Object(victim)])), 3);
    // An object that isn't a creature (or isn't there) takes nothing.
    ask(&mut r, player, "SetNPCAIStyle", &[Value::Object(INVALID), Value::Int(5)]);
    ask(&mut r, player, "SetAreaUnescapable", &[Value::Int(1)]);
    assert_eq!(r.server.area_header.unescapable, 1);
    ask(&mut r, player, "SetDisableTransit", &[Value::Int(1)]);
    assert_eq!(r.server.area_header.disable_transit, 1);
    ask(&mut r, player, "SetForceAlwaysUpdate", &[Value::Object(victim), Value::Int(1)]);
    assert_eq!(r.server.state(victim).map(|s| s.always_update), Some(1));
    // The AI list of the level: 3 for any number but 0, 1, 2 and 4.
    ask(&mut r, player, "SetCreatureAILevel", &[Value::Object(victim), Value::Int(9)]);
    assert_eq!(r.server.ai.levels.get(&victim), Some(&3));
    ask(&mut r, player, "SetCreatureAILevel", &[Value::Object(victim), Value::Int(4)]);
    assert_eq!(r.server.ai.levels.get(&victim), Some(&4));
}

#[test]
fn effects_are_constructed_and_applied() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let victim = r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| r.creature_of(id).is_some_and(|c| c.data.party_member == 0 && c.data.object.current_hp > 20)).unwrap();
    let effect = |r: &mut Runner, routine: &str, args: &[Value]| match ask(r, player, routine, args).as_slice() {
        [e @ Value::Engine(ENGINE_EFFECT, _)] => e.clone(),
        v => panic!("{routine}: {v:?}"),
    };
    // A constructor takes the next id and the caller as creator.
    let before = r.server.effect_counter;
    let slow = effect(&mut r, "EffectMovementSpeedDecrease", &[Value::Int(50)]);
    assert_eq!(r.server.effect_counter, before + 1);
    assert_eq!(object_of(&ask(&mut r, player, "GetEffectCreator", std::slice::from_ref(&slow))), player);
    // Temporary for six seconds on the victim: it is in the list with an expiry, and a script
    // finds it with GetFirstEffect.
    let hp_before = r.creature_of(victim).unwrap().data.object.current_hp;
    ask(&mut r, player, "ApplyEffectToObject", &[Value::Int(1), slow, Value::Object(victim), Value::Float(6.0)]);
    {
        let c = &r.creature_of(victim).unwrap().data;
        let e = c.effects.iter().find(|e| e.kind == 0x1d).expect("the effect on the victim");
        assert_eq!(e.duration_type(), 1);
        assert_eq!(f32::from_bits(e.duration), 6.0);
        assert_ne!(e.expiry, [0, 0], "a temporary effect's expiry is set from the world time");
    }
    let first = match ask(&mut r, player, "GetFirstEffect", &[Value::Object(victim)]).as_slice() {
        [e @ Value::Engine(ENGINE_EFFECT, _)] => e.clone(),
        v => panic!("{v:?}"),
    };
    assert_eq!(int_of(&ask(&mut r, player, "GetIsEffectValid", std::slice::from_ref(&first))), 1);
    // An instant damage effect runs the game's handler (OnApplyDamage, tsl-combat's
    // `effect_handlers`): the hit points go down by the amount less what the victim resists.
    let damage = effect(&mut r, "EffectDamage", &[Value::Int(7), Value::Int(8), Value::Int(0)]);
    let mut observer = Lenient::new(&r.scripts.defs);
    let done = answer(&mut r, &mut observer, player, "ApplyEffectToObject", &[Value::Int(0), damage, Value::Object(victim), Value::Float(0.0)]);
    assert!(matches!(done, Some(Answer::Push(ref v)) if v.is_empty()), "{done:?}");
    let hp_hurt = r.creature_of(victim).unwrap().data.object.current_hp as i32;
    assert!(hp_hurt < hp_before as i32 && hp_hurt >= hp_before as i32 - 7, "hit points {hp_before} -> {hp_hurt}");
    // The damage was never kept: the list holds the slow only; the victim's last damager is the caller.
    assert!(r.creature_of(victim).unwrap().data.effects.iter().all(|e| e.kind != 38));
    assert_eq!(tsl_sim::combat::field(&r, victim, tsl_sim::combat::LAST_DAMAGER), player);
    // A heal brings them back, as far as the maximum.
    let heal = effect(&mut r, "EffectHeal", &[Value::Int(3)]);
    let done = answer(&mut r, &mut observer, player, "ApplyEffectToObject", &[Value::Int(0), heal, Value::Object(victim), Value::Float(0.0)]);
    assert!(matches!(done, Some(Answer::Push(ref v)) if v.is_empty()), "{done:?}");
    assert_eq!(r.creature_of(victim).unwrap().data.object.current_hp as i32, hp_hurt + 3);
    // A link of an attack bonus and an armor bonus applies both, each as its own effect.
    let (attack, armor) = (effect(&mut r, "EffectAttackIncrease", &[Value::Int(2), Value::Int(0)]), effect(&mut r, "EffectACIncrease", &[Value::Int(2), Value::Int(0), Value::Int(0)]));
    let link = effect(&mut r, "EffectLinkEffects", &[attack, armor]);
    assert_eq!(int_of(&ask(&mut r, player, "GetEffectDurationType", std::slice::from_ref(&link))), 0);
    let done = answer(&mut r, &mut observer, player, "ApplyEffectToObject", &[Value::Int(2), link, Value::Object(victim), Value::Float(0.0)]);
    assert!(matches!(done, Some(Answer::Push(ref v)) if v.is_empty()), "{done:?}");
    {
        let list = &r.creature_of(victim).unwrap().data.effects;
        assert!(list.iter().any(|e| e.kind == 0x0a) && list.iter().any(|e| e.kind == 0x30), "{:?}", list.iter().map(|e| e.kind).collect::<Vec<_>>());
        assert!(list.iter().all(|e| e.kind != 0x28), "the link itself isn't kept");
    }
    // A link of a paralysis (set state 5) and a haste: both handlers are tsl-rules' now
    // (effect_state), so both are applied (or refused by an immunity, as the game's are).
    let (paralyze, haste) = (effect(&mut r, "EffectParalyze", &[]), effect(&mut r, "EffectHaste", &[]));
    let link = effect(&mut r, "EffectLinkEffects", &[paralyze, haste]);
    assert_eq!(int_of(&ask(&mut r, player, "GetEffectDurationType", std::slice::from_ref(&link))), 0);
    let done = answer(&mut r, &mut observer, player, "ApplyEffectToObject", &[Value::Int(0), link, Value::Object(victim), Value::Float(0.0)]);
    assert!(matches!(done, Some(Answer::Push(ref v)) if v.is_empty()), "{done:?}");
    assert!(r.creature_of(victim).unwrap().data.effects.iter().any(|e| e.kind == 1), "the haste is on");
    let (paralyze, haste) = (effect(&mut r, "EffectParalyze", &[]), effect(&mut r, "EffectHaste", &[]));
    let link = effect(&mut r, "EffectLinkEffects", &[paralyze, haste]);
    // A target that isn't there takes nothing; one that isn't a creature is left.
    ask(&mut r, player, "ApplyEffectToObject", &[Value::Int(2), link, Value::Object(INVALID), Value::Float(0.0)]);
}

#[test]
fn cancel_combat_ends_a_creatures_fight() {
    use tsl_combat::creature_field::{ATTACK_TARGET, IN_COMBAT};
    let Some(mut r) = arena() else { return };
    let mut lenient = Lenient::new(&r.scripts.defs);
    let player = r.server.party.creatures[0];
    let party = r.server.party.creatures.clone();
    let area = r.server.area.as_ref().expect("an area");
    let at = r.creature_of(player).expect("the player").data.object.position.map(f32::from_bits);
    let mut others: Vec<(u32, f32)> = area
        .list
        .iter()
        .filter_map(|id| area.creature(*id).map(|c| (id.0, c.data.object.position.map(f32::from_bits), c.data.object.current_hp)))
        .filter(|(id, _, hp)| !party.contains(id) && *hp > 0)
        .map(|(id, p, _)| (id, (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)))
        .collect();
    others.sort_by(|a, b| a.1.total_cmp(&b.1));
    let first = others[0].0;
    if let Some(area) = r.server.area.as_mut()
        && let Some(tsl_sim::area::Thing::Creature(c)) = area.objects.get_mut(&ObjectId(first))
    {
        c.data.stats.faction = 1;
    }
    let first_at = r.creature_of(first).unwrap().data.object.position.map(f32::from_bits);
    r.set_position(player, [first_at[0] + 1.2, first_at[1], first_at[2]]);
    r.action_call(player, "ActionAttack", &[Value::Object(first), Value::Int(0)], None);
    let mut fighting = false;
    for _ in 0..300 {
        r.frame(33_000, &mut lenient);
        if tsl_sim::combat::field(&r, first, IN_COMBAT) != 0 && tsl_sim::combat::field(&r, first, ATTACK_TARGET) != 0 {
            fighting = true;
            break;
        }
    }
    assert!(fighting, "the attacked creature fights back");
    let mut observer = Lenient::new(&r.scripts.defs);
    assert!(matches!(answer(&mut r, &mut observer, first, "CancelCombat", &[Value::Object(first)]), Some(Answer::Push(v)) if v.is_empty()));
    assert_eq!(tsl_sim::combat::field(&r, first, IN_COMBAT), 0);
    assert_eq!(tsl_sim::combat::field(&r, first, ATTACK_TARGET), INVALID);
    assert!(r.queue_mut(first).nodes.iter().all(|n| !matches!(n.kind, 0xc | 0xf | 0x2e)), "no attack action is left");
    assert_eq!(int_of(&ask(&mut r, first, "GetLastAttackAction", &[Value::Object(first)])), -1, "the round's last kind is back to the constructor's");
    // A party member too (tsl-combat's SetCombatState clears its)
    // nothing is there for an invalid object.
    assert!(matches!(answer(&mut r, &mut observer, player, "CancelCombat", &[Value::Object(player)]), Some(Answer::Push(v)) if v.is_empty()));
    assert_eq!(tsl_sim::combat::field(&r, player, IN_COMBAT), 0);
    assert!(ask(&mut r, first, "CancelCombat", &[Value::Object(INVALID)]).is_empty());
}

#[test]
fn saving_throws_roll_over_the_combat_rules() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    let victim = r.server.area.as_ref().unwrap().list.iter().map(|id| id.0).find(|&id| r.creature_of(id).is_some_and(|c| c.data.party_member == 0)).unwrap();
    // A DC nobody can fail and one nobody can make: made (1) and failed (0), each a d20 off the seed.
    for (routine, dc, expected) in [("FortitudeSave", 0, 1), ("ReflexSave", 0, 1), ("WillSave", 0, 1), ("FortitudeSave", 200, 0), ("WillSave", 200, 0)] {
        let seed = r.server.rand_seed;
        let outcome = int_of(&ask(&mut r, victim, routine, &[Value::Object(victim), Value::Int(dc), Value::Int(0), Value::Object(player)]));
        assert_eq!(outcome, expected, "{routine} against {dc}");
        assert_ne!(r.server.rand_seed, seed, "the d20 was rolled");
    }
    // Something that isn't a creature rolls nothing.
    let seed = r.server.rand_seed;
    assert_eq!(int_of(&ask(&mut r, victim, "ReflexSave", &[Value::Object(INVALID), Value::Int(10), Value::Int(0), Value::Object(player)])), 0);
    assert_eq!(r.server.rand_seed, seed);
}

/// A creature of the area, to change.
fn creature_mut(r: &mut Runner, id: u32) -> &mut tsl_world::Creature {
    match r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
        Some(tsl_sim::area::Thing::Creature(c)) => &mut c.data,
        _ => panic!("no creature {id:#x}"),
    }
}

#[test]
fn size_movement_type_and_poison() {
    let Some(mut r) = arena() else { return };
    let player = r.server.party.creatures[0];
    // GetCreatureSize: the creature's size, 0 for no creature.
    let size = |r: &mut Runner, o: u32| match tsl_sim::creature_stats::answer(r, player, "GetCreatureSize", &[Value::Object(o)]) {
        Some(Answer::Push(v)) => int_of(&v),
        other => panic!("{other:?}"),
    };
    let stored = r.creature_of(player).unwrap().data.creature_size as i32;
    assert_eq!(size(&mut r, player), stored);
    assert_eq!(size(&mut r, INVALID), 0);
    creature_mut(&mut r, player).creature_size = 5;
    assert_eq!(size(&mut r, player), 5);
    // GetCreatureMovmentType: the creaturespeed.2da row; 1 for no creature.
    let kind = |r: &mut Runner, o: u32| int_of(&ask(r, player, "GetCreatureMovmentType", &[Value::Object(o)]));
    assert_eq!(kind(&mut r, INVALID), 1);
    creature_mut(&mut r, player).stats.movement_rate = 2;
    assert_eq!(kind(&mut r, player), 2);
    // Rate 7 is the row named by the appearance's MOVERATE.
    creature_mut(&mut r, player).stats.movement_rate = 7;
    let row = r.movement_row(player).expect("the table is installed");
    assert_eq!(kind(&mut r, player), row);
    assert!((0..40).contains(&row), "{row}");
    // GetIsPoisoned: the creature's flag, 0 for anything else.
    let poisoned = |r: &mut Runner, o: u32| int_of(&ask(r, player, "GetIsPoisoned", &[Value::Object(o)]));
    assert_eq!(poisoned(&mut r, player), 0);
    creature_mut(&mut r, player).effect_fields.poisoned = 1;
    assert_eq!(poisoned(&mut r, player), 1);
    assert_eq!(poisoned(&mut r, INVALID), 0);
    let area = r.server.area_id();
    assert_eq!(poisoned(&mut r, area), 0);
}
