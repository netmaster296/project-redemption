use std::path::PathBuf;

use tsl_nwscript::vm::Value;
use tsl_sim::area::Thing;
use tsl_sim::script::{Answer, Engine, Lenient, Runner};
use tsl_sim::server::Server;
use tsl_world::ObjectId;

const NONE: u32 = 0x7f00_0000;

fn env_or(var: &str, default: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| default.into())
}

fn runner() -> Option<Runner> {
    let game = env_or("TSL_GAME_DIR", match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    let save = env_or("TSL_TEST_SAVES", match option_env!("REDEMPTION_TEST_SAVES") { Some(s) => s, None => "" }).join("001EBO");
    if !game.join("chitin.key").exists() || !save.is_dir() {
        eprintln!("no install or 001EBO test save; skipped");
        return None;
    }
    let defs = tsl_sim::script::definitions(&game).unwrap();
    let mut r = Runner::new(Server::load_save(&game, &save).unwrap(), defs);
    let mut lenient = Lenient::new(&r.scripts.defs);
    tsl_sim::load::run_load(&mut r, 0, &mut lenient);
    Some(r)
}

fn player(r: &Runner) -> u32 {
    tsl_sim::dialogue::player_creature(r)
}

/// The area's objects of a kind (Thing's variant), by id.
fn things(r: &Runner, pick: impl Fn(&Thing) -> bool) -> Vec<u32> {
    let mut ids: Vec<u32> = r.server.area.as_ref().unwrap().objects.iter().filter(|(_, t)| pick(t)).map(|(id, _)| id.0).collect();
    ids.sort_unstable();
    ids
}

fn queue_kinds(r: &Runner, id: u32) -> Vec<u32> {
    r.server.state(id).map_or(Vec::new(), |s| s.actions.nodes.iter().map(|n| n.kind).collect())
}

#[test]
fn touch_attacks_roll_through_the_combat_view() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let others: Vec<u32> = things(&r, |t| matches!(t, Thing::Creature(_))).into_iter().filter(|&c| c != me).collect();
    let Some(&target) = others.first() else { return };
    for name in ["TouchAttackMelee", "TouchAttackRanged"] {
        match r.engine_call(name, &[Value::Object(target), Value::Int(1)], me) {
            Answer::Push(v) => assert!(matches!(v[..], [Value::Int(0..=2)]), "{name}: {v:?}"),
            other => panic!("{name}: {other:?}"),
        }
    }
    // A door or placeable is hit (1) without a roll; anything else 0; a missing target 0.
    if let Some(&door) = things(&r, |t| matches!(t, Thing::Door(_))).first() {
        assert!(matches!(r.engine_call("TouchAttackMelee", &[Value::Object(door), Value::Int(0)], me), Answer::Push(ref v) if v[..] == [Value::Int(1)]));
    }
    assert!(matches!(r.engine_call("TouchAttackMelee", &[Value::Object(NONE), Value::Int(1)], me), Answer::Push(ref v) if v[..] == [Value::Int(0)]));
    // The pops: -2001.
    assert!(matches!(r.engine_call("TouchAttackMelee", &[Value::Int(1)], me), Answer::Fail(-2001)));
}

#[test]
fn reflex_adjusted_damage_halves_on_a_save() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let counter = r.server.effect_counter;
    // DC 0: the save is made (a d20 plus a bonus against 0), so the damage is halved (or 0 with
    // Evasion) and the instant effect takes the next effect id.
    match r.engine_call("GetReflexAdjustedDamage", &[Value::Int(11), Value::Object(me), Value::Int(0), Value::Int(0), Value::Object(me)], me) {
        Answer::Push(v) => assert!(matches!(v[..], [Value::Int(5) | Value::Int(0)]), "{v:?}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(r.server.effect_counter, counter + 1);
    // Not a creature: the damage as it was, no roll, no effect.
    match r.engine_call("GetReflexAdjustedDamage", &[Value::Int(11), Value::Object(NONE), Value::Int(0), Value::Int(0), Value::Object(me)], me) {
        Answer::Push(v) => assert_eq!(v, [Value::Int(11)]),
        other => panic!("{other:?}"),
    }
    assert_eq!(r.server.effect_counter, counter + 1);
}

#[test]
fn adjust_alignment_moves_the_totals_and_the_good_evil() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let good_evil = |r: &Runner| r.creature_of(me).unwrap().data.stats.good_evil;
    let light = |r: &Runner| tsl_nwscript::commands::globals::get_value_number(&r.server.globals, b"G_PC_Light_Total").1;
    let player_created = r.creature_of(me).unwrap().data.player_created != 0;
    let (before, total) = (good_evil(&r), light(&r));
    match r.engine_call("AdjustAlignment", &[Value::Object(me), Value::Int(2), Value::Int(3), Value::Int(0)], me) {
        Answer::Push(v) => assert!(v.is_empty()),
        Answer::NotModelled(why) => panic!("{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(good_evil(&r), (before + 3).min(100));
    if player_created && (total as i8) < 0x7f {
        assert_eq!(light(&r), ((total as i8 as i32 + 3).min(0x7f)) as u8);
    }
    // "Don't modify NPCs": the totals stay, the shift still happens.
    let (before, total) = (good_evil(&r), light(&r));
    r.engine_call("AdjustAlignment", &[Value::Object(me), Value::Int(3), Value::Int(4), Value::Int(1)], me);
    assert_eq!((good_evil(&r), light(&r)), (before.saturating_sub(4), total));
    // No creature: nothing.
    assert!(matches!(r.engine_call("AdjustAlignment", &[Value::Object(NONE), Value::Int(2), Value::Int(3), Value::Int(0)], me), Answer::Push(_)));
}

#[test]
fn move_away_and_force_follow_queue_their_actions() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let at = r.thing(me).unwrap().object().position();
    // The location 1 m off: within 40 m, so a move (1) and the check again (0x2c).
    let h = r.new_engine(Engine::Location { position: [at[0] + 1.0, at[1], at[2]], orientation: [1.0, 0.0, 0.0] });
    let before = queue_kinds(&r, me);
    assert!(matches!(r.engine_call("ActionMoveAwayFromLocation", &[Value::Engine(2, h), Value::Int(1), Value::Float(40.0)], me), Answer::Push(_)));
    assert_eq!(queue_kinds(&r, me)[before.len()..], [1, 0x2c]);
    // Too far: nothing more.
    assert!(matches!(r.engine_call("ActionMoveAwayFromLocation", &[Value::Engine(2, h), Value::Int(1), Value::Float(0.5)], me), Answer::Push(_)));
    assert_eq!(queue_kinds(&r, me).len(), before.len() + 2);
    // Follow another creature: 0x37 then 0x3a.
    let others: Vec<u32> = things(&r, |t| matches!(t, Thing::Creature(_))).into_iter().filter(|&c| c != me).collect();
    if let Some(&other) = others.first() {
        assert!(matches!(r.engine_call("ActionForceFollowObject", &[Value::Object(other), Value::Float(2.0)], me), Answer::Push(_)));
        assert_eq!(queue_kinds(&r, me)[before.len() + 2..], [0x37, 0x3a]);
    }
}

#[test]
fn activate_item_makes_an_event() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let h = r.new_engine(Engine::Location { position: [1.0, 2.0, 3.0], orientation: [1.0, 0.0, 0.0] });
    let Answer::Push(v) = r.engine_call("EventActivateItem", &[Value::Object(NONE), Value::Engine(2, h), Value::Object(me)], me) else { panic!() };
    let [Value::Engine(1, e)] = v[..] else { panic!("{v:?}") };
    let Some(Engine::Event(event)) = r.engine_value(e) else { panic!() };
    assert_eq!((event.kind, &event.objects[..], &event.floats[..]), (0x12, &[NONE, me, NONE, me][..], &[1.0, 2.0, 3.0][..]));
}

#[test]
fn spawn_mine_lays_a_trap_trigger() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let at = r.thing(me).unwrap().object().position();
    let h = r.new_engine(Engine::Location { position: at, orientation: [1.0, 0.0, 0.0] });
    let triggers = things(&r, |t| matches!(t, Thing::Trigger(_)));
    match r.engine_call("SpawnMine", &[Value::Int(0), Value::Engine(2, h), Value::Int(10), Value::Int(20), Value::Object(me)], me) {
        Answer::Push(v) => assert!(v.is_empty()),
        other => panic!("{other:?}"),
    }
    let now = things(&r, |t| matches!(t, Thing::Trigger(_)));
    let new: Vec<u32> = now.iter().copied().filter(|t| !triggers.contains(t)).collect();
    assert_eq!(new.len(), 1);
    let Some(Thing::Trigger(t)) = r.server.area.as_ref().unwrap().objects.get(&ObjectId(new[0])) else { panic!() };
    assert_eq!((t.is_trap, t.trap_type), (1, 0));
    assert!(matches!(r.engine_call("SpawnMine", &[Value::Int(0)], me), Answer::Fail(-2001)));
}

#[test]
fn lock_object_still_queues_and_flourish_waits_on_the_client() {
    let Some(mut r) = runner() else { return };
    // A placeable caller: no Security test (only creatures take it); action 0x27 with the target.
    if let Some(&p) = things(&r, |t| matches!(t, Thing::Placeable(_))).first() {
        let before = queue_kinds(&r, p).len();
        assert!(matches!(r.engine_call("ActionLockObject", &[Value::Object(p)], p), Answer::Push(_)));
        assert_eq!(queue_kinds(&r, p)[before..], [0x27]);
        assert!(matches!(r.engine_call("ActionUnlockObject", &[Value::Object(p)], p), Answer::Push(_)));
        assert_eq!(queue_kinds(&r, p)[before..], [0x27, 0x26]);
    }
    let me = player(&r);
    // An Action* routine the standalone flow can't make whole here is the host's
    // unplanned action, as before the standalone flow: void, counted, nothing queued.
    let (before, unplanned) = (queue_kinds(&r, me).len(), r.stats.unplanned_actions.get("ActionEquipMostDamagingRanged").copied().unwrap_or(0));
    assert!(matches!(r.engine_call("ActionEquipMostDamagingRanged", &[Value::Object(NONE)], me), Answer::Push(_)));
    assert_eq!(r.stats.unplanned_actions.get("ActionEquipMostDamagingRanged").copied(), Some(unplanned + 1));
    assert_eq!(queue_kinds(&r, me).len(), before);
    assert!(matches!(r.engine_call("CreatureFlourishWeapon", &[Value::Object(me)], me), Answer::NotModelled(_)));
    // Not a creature: nothing, answered.
    assert!(matches!(r.engine_call("CreatureFlourishWeapon", &[Value::Object(NONE)], me), Answer::Push(_)));
}

#[test]
fn apply_effect_at_location_plays_a_visual() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let Answer::Push(e) = r.engine_call("EffectVisualEffect", &[Value::Int(1000), Value::Int(0)], me) else { return };
    let h = r.new_engine(Engine::Location { position: [1.0, 2.0, 3.0], orientation: [1.0, 0.0, 0.0] });
    match r.engine_call("ApplyEffectAtLocation", &[Value::Int(0), e[0].clone(), Value::Engine(2, h), Value::Float(0.0)], me) {
        Answer::Push(v) => assert!(v.is_empty()),
        other => panic!("{other:?}"),
    }
    assert!(matches!(r.engine_call("ApplyEffectAtLocation", &[Value::Int(0)], me), Answer::Fail(-2001)));
}

#[test]
fn take_and_give_queue_through_the_adders() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    // A placeable holding an item: the take adder walks (or runs) to it, then action 0x23.
    let chest = r.server.area.as_ref().unwrap().objects.iter().find_map(|(id, t)| match t {
        Thing::Placeable(p) if !p.inventory.is_empty() => Some((id.0, p.inventory[0].object.id.0)),
        _ => None,
    });
    if let Some((chest, item)) = chest {
        let before = queue_kinds(&r, me).len();
        assert!(matches!(r.engine_call("ActionTakeItem", &[Value::Object(item), Value::Object(chest)], me), Answer::Push(_)));
        assert_eq!(queue_kinds(&r, me)[before..], [1, 0x23]);
    }
    // A party item given to the player's own creature: 0x22 in the current group (the party's items
    // are the player's possessions only when names it; another possessor needs two party
    // members: either way at most one action).
    let party_item = r.server.party.items.first().map(|i| i.object.id.0);
    if let Some(item) = party_item {
        let before = queue_kinds(&r, me).len();
        assert!(matches!(r.engine_call("ActionGiveItem", &[Value::Object(item), Value::Object(me)], me), Answer::Push(_)));
        assert!(queue_kinds(&r, me).len() <= before + 1);
    }
    // No item: nothing.
    let before = queue_kinds(&r, me).len();
    assert!(matches!(r.engine_call("ActionGiveItem", &[Value::Object(NONE), Value::Object(me)], me), Answer::Push(_)));
    assert_eq!(queue_kinds(&r, me).len(), before);
}

/// ForceHeartbeat runs the creature's OnHeartbeat script at once and then
/// writes the active timer's world time as the creature's last heartbeat; an object that is no creature runs
/// nothing. Before, the host answered "not modelled" and a floating mine's OnPerception (k_fmine_onper: SetLocalBoolean
/// then ForceHeartbeat) never got its custom heartbeat (k_fm_cust_hbeat) to run, so the mines of 101PER's HK-50 fight
/// never went off (the fight's 30 ForceHeartbeat calls).
#[test]
fn force_heartbeat_runs_the_heartbeat_script_and_marks_the_last_heartbeat() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let others: Vec<u32> = things(&r, |t| matches!(t, Thing::Creature(_))).into_iter().filter(|&c| c != me).collect();
    let Some(&target) = others.first() else { return };
    // A script that exists in the install: the creature's heartbeat is the first slot of its script list.
    if let Some(Thing::Creature(c)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(target)) {
        c.data.scripts[0] = b"k_hen_heartbt01".to_vec();
    }
    r.server.state_mut(target).last_heartbeat = (0, 0);
    let before = r.stats.runs;
    let missing_before: u64 = r.stats.missing_scripts.values().sum();
    match r.engine_call("ForceHeartbeat", &[Value::Object(target)], me) {
        Answer::Push(v) => assert!(v.is_empty(), "void: {v:?}"),
        other => panic!("ForceHeartbeat: {other:?}"),
    }
    assert!(r.stats.runs > before, "the heartbeat script ran ({} -> {})", before, r.stats.runs);
    assert_eq!(r.stats.missing_scripts.values().sum::<u64>(), missing_before, "the script was found");
    let now = r.server.clock.world_time().unwrap_or((0, 0));
    assert_eq!(r.server.state(target).unwrap().last_heartbeat, now, ": the world time is the last heartbeat");
    // Not a creature: nothing runs and nothing is marked.
    if let Some(&door) = things(&r, |t| matches!(t, Thing::Door(_))).first() {
        let before = r.stats.runs;
        assert!(matches!(r.engine_call("ForceHeartbeat", &[Value::Object(door)], me), Answer::Push(ref v) if v.is_empty()));
        assert_eq!(r.stats.runs, before, "a door's heartbeat is not forced");
    }
    // The pop fails as the game's: -2001.
    assert!(matches!(r.engine_call("ForceHeartbeat", &[Value::Int(1)], me), Answer::Fail(-2001)));
}

#[test]
fn grant_feat_and_grant_spell_fill_the_stats() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let feats: Vec<(bool, u8)> = r.server.rules.rule_tables.as_ref().unwrap().feats.iter().map(|f| (f.defined, f.uses_per_day)).collect();
    let spell_count = r.server.rules.rule_tables.as_ref().unwrap().spells.len();
    let feat_ids = feats.len();
    let rules = |r: &Runner| r.creature_of(me).unwrap().data.stats.rules.clone();
    let owned = rules(&r).feats;
    let mut defined_ids = (0..feat_ids).filter(|&i| feats[i].0 && !owned.contains(&(i as u16)));
    let plain = defined_ids.next().unwrap() as u16;
    let with_uses = defined_ids.next().unwrap() as u16;
    let undefined = (0..feat_ids).find(|&i| !feats[i].0).unwrap() as u16;
    // The install's feat.2da leaves every UsesPerDay cell "****":
    // set one on the rules' row so the use-record branch runs.
    if let Some(row) = r.server.rules.rule_tables.as_mut().and_then(|t| t.feats.get_mut(usize::from(with_uses))) {
        row.uses_per_day = 3;
    }
    // A defined feat: on the list once, the second grant AddUnique leaves it alone.
    let before = rules(&r).feats.len();
    assert!(matches!(r.engine_call("GrantFeat", &[Value::Int(plain as i32), Value::Object(me)], me), Answer::Push(ref v) if v.is_empty()));
    assert_eq!(rules(&r).feats.len(), before + 1, "the feat was added");
    assert!(rules(&r).feats.contains(&plain));
    r.engine_call("GrantFeat", &[Value::Int(plain as i32), Value::Object(me)], me);
    assert_eq!(rules(&r).feats.iter().filter(|f| **f == plain).count(), 1, "AddUnique");
    // A feat with UsesPerDay: the list gets it and a {feat, used 0} record.
    r.engine_call("GrantFeat", &[Value::Int(with_uses as i32), Value::Object(me)], me);
    let st = rules(&r);
    assert!(st.feats.contains(&with_uses) && st.feat_uses.iter().any(|u| u.feat == with_uses && u.used == 0), "{st:?}");
    r.engine_call("GrantFeat", &[Value::Int(with_uses as i32), Value::Object(me)], me);
    assert_eq!(rules(&r).feat_uses.iter().filter(|u| u.feat == with_uses).count(), 1, "one use record");
    // A row that isn't defined (GetFeat returns null) and one past the count: nothing.
    r.engine_call("GrantFeat", &[Value::Int(undefined as i32), Value::Object(me)], me);
    r.engine_call("GrantFeat", &[Value::Int(feat_ids as i32), Value::Object(me)], me);
    let st = rules(&r);
    assert!(!st.feats.contains(&undefined) && !st.feats.contains(&(feat_ids as u16)));
    // Not a creature and the pop that fails.
    assert!(matches!(r.engine_call("GrantFeat", &[Value::Int(plain as i32), Value::Object(NONE)], me), Answer::Push(ref v) if v.is_empty()));
    assert!(matches!(r.engine_call("GrantFeat", &[Value::Int(plain as i32)], me), Answer::Fail(-2001)));
    // GrantSpell: the PC's last slot (its class a Jedi) gets the power into known[0], once; a
    // spell id past the CSWSpellArray's rows (GetSpell null) does nothing.
    let st = rules(&r);
    let slot = st.class_count as usize - 1;
    if r.creature_of(me).unwrap().data.stats.is_pc == 0 || !tsl_world::chargen::is_jedi(st.classes[slot].class) {
        eprintln!("the 001EBO player isn't a Jedi PC; the spell grant is unchecked");
        return;
    }
    let spell = 5;
    assert!((spell as usize) < spell_count);
    let known = |r: &Runner| rules(r).classes[slot].known[0].iter().filter(|s| **s == spell).count();
    assert!(matches!(r.engine_call("GrantSpell", &[Value::Int(spell), Value::Object(me)], me), Answer::Push(ref v) if v.is_empty()));
    assert_eq!(known(&r), 1, "the power on the known list");
    r.engine_call("GrantSpell", &[Value::Int(spell), Value::Object(me)], me);
    assert_eq!(known(&r), 1, "AddUnique");
    let len = rules(&r).classes[slot].known[0].len();
    r.engine_call("GrantSpell", &[Value::Int(spell_count as i32), Value::Object(me)], me);
    assert_eq!(rules(&r).classes[slot].known[0].len(), len, "a spell past the rows: nothing");
}

#[test]
fn set_player_restrict_mode_stores_and_unstealths_the_party() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let stealthed = |r: &Runner| tsl_sim::combat::field(r, me, tsl_combat::cast::field::ACTIVITY_1120) & 1 != 0;
    let put_stealth = |r: &mut Runner| {
        // The load already put the activity word there (the detect mode's activity bit): set the
        // stealth bit on the stored word.
        match r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(me)) {
            Some(Thing::Creature(c)) => match c.data.combat_round.creature_fields.iter_mut().find(|f| f.0 == 0x1120) {
                Some(f) => f.1 |= 1,
                None => c.data.combat_round.creature_fields.push((0x1120, 1)),
            },
            _ => panic!("{me:#x} is not a creature"),
        }
        r.server.state_mut(me).perception.stealth_mode = 1;
    };
    let stored = r.server.area_header.restrict_mode;
    let mode = if stored == 1 { 2 } else { 1 };
    // A mode that isn't a restriction: only stored, no unstealth.
    put_stealth(&mut r);
    assert!(matches!(r.engine_call("SetPlayerRestrictMode", &[Value::Int(0)], me), Answer::Push(ref v) if v.is_empty()));
    assert_eq!(r.server.area_header.restrict_mode, 0);
    assert!(stealthed(&r) && r.server.state(me).unwrap().perception.stealth_mode == 1, "mode 0 unstealths nothing");
    // The change to a restriction: the party is unstealthed and the argument recorded.
    assert!(matches!(r.engine_call("SetPlayerRestrictMode", &[Value::Int(mode)], me), Answer::Push(ref v) if v.is_empty()));
    assert_eq!(r.server.area_header.restrict_mode, mode as u32);
    assert!(!stealthed(&r), "the activity word's stealth bit is off");
    assert_eq!(r.server.state(me).unwrap().perception.stealth_mode, 0, ": the stealth mode off");
    assert_eq!(tsl_sim::combat::field(&r, me, tsl_combat::CreatureField(0x11e4, 4)), 1, "the stealth mode's argument");
    assert_eq!(r.engine_call("GetPlayerRestrictMode", &[Value::Object(me)], me), Answer::Push(vec![Value::Int(mode)]));
    // Stealthed again, the same mode: guard (the stored one already `mode`) leaves
    // it alone.
    put_stealth(&mut r);
    r.engine_call("SetPlayerRestrictMode", &[Value::Int(mode)], me);
    assert!(stealthed(&r) && r.server.state(me).unwrap().perception.stealth_mode == 1, "the mode didn't change: nothing unstealthed");
}

/// ApplyEffectToObject on an object whose CSWSObject cast fails (a placeable): the
/// exe calls neither CSWSObject::ApplyEffect nor the virtual apply, abandons the effect and
/// answers void - the trespasser droids of 105PER's k_plc_tresdrdlow (0x17e, 0x18c) get nothing.
/// Before, the host answered "not modelled".
#[test]
fn apply_effect_to_object_on_a_placeable_is_the_games_no_op() {
    let Some(mut r) = runner() else { return };
    let me = player(&r);
    let Some(&placeable) = things(&r, |t| matches!(t, Thing::Placeable(_))).first() else {
        eprintln!("no placeable in 001EBO; skipped");
        return;
    };
    let effect = match r.engine_call("EffectAreaOfEffect", &[Value::Int(0), Value::String(String::new()), Value::String("testhb".into()), Value::String(String::new())], me) {
        Answer::Push(v) => v[0].clone(),
        other => panic!("EffectAreaOfEffect: {other:?}"),
    };
    let subareas = r.server.area.as_ref().unwrap().subareas.len();
    let done = r.engine_call("ApplyEffectToObject", &[Value::Int(2), effect, Value::Object(placeable), Value::Float(0.0)], me);
    assert!(matches!(done, Answer::Push(ref v) if v.is_empty()), "{done:?}");
    assert_eq!(r.server.area.as_ref().unwrap().subareas.len(), subareas, "no area of effect was made on the placeable");
}
