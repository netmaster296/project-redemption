//! Combat in the simulation: the attack (0xc) and combat (0x3f) actions at a queue's head run
//! tsl-combat over tsl-world's combat view (the area's creatures held to change), the round
//! ticks once per creature update, the deliveries become AI events, and the damage effect
//! lands through the standalone dice. What the crate records (animations, scripts, the actions
//! it queues, the events it schedules) is carried out here, and what it can't answer (a
//! line of sight, the creature size table) is approximated and noted.

use tsl_combat::round::{self, INVALID};
use tsl_combat::{AttackActionParams, CreatureField, creature_field};
use tsl_rules::game_effect::GameEffect;
use tsl_world::ObjectId;
use tsl_world::combat_view::{CombatRecord, RecordedData};
use tsl_world::rules_view::RulesView;

use crate::actions::{Node, Param};
use crate::area::Thing;
use crate::events::{Data, ScriptEvent};
use tsl_nwscript::commands::actions::Outcome;
use crate::script::{Observer, Runner};
use tsl_nwscript::commands::actions::{GROUP_NEW, kind};
use tsl_nwscript::vm::Value;

/// A creature's script slots: attacked (3), damaged (4), the round's end (6).
pub const SCRIPT_ATTACKED: usize = 3;
pub const SCRIPT_DAMAGED: usize = 4;
pub const SCRIPT_END_ROUND: usize = 6;
/// CSWSObject's last attacker, last damager and last hostile actor
/// as the round keeps them beside the creature.
pub const LAST_ATTACKER: CreatureField = CreatureField(0x180, 4);
pub use tsl_combat::creature_field::LAST_DAMAGER;
pub const LAST_HOSTILE: CreatureField = CreatureField(0x17c, 4);
/// CSWSCreature : the weapon the creature last attacked with (GetLastWeaponUsed's).
pub const LAST_WEAPON: CreatureField = CreatureField(0x194, 4);
/// The melee ranges without creaturesize.2da (DesiredAttackRange's 1.6 plus the two
/// creatures' sizes; MaxAttackRange adds 0.5): an approximation noted in.
const MELEE_DESIRED: f32 = 1.8;
const MELEE_MAX: f32 = MELEE_DESIRED + 0.5;
/// A ranged weapon's range without its base item's (30 m when 0).
const RANGED_MAX: f32 = 30.0;
/// AI event 19: an on-hit effect to the attacker itself.
pub const EVENT_ITEM_ON_HIT: u32 = 0x13;
/// A creature's OnDeath script slot.
pub const SCRIPT_DEATH: usize = 10;

/// An observer for the calls that run no script.
struct Quiet;

impl Observer for Quiet {}

/// The combat simulation can be switched off (TSL_SIM_NO_COMBAT set): the actions wait as
/// before, the routines go unanswered - a baseline for the replays.
fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TSL_SIM_NO_COMBAT").is_none())
}

/// TSL_COMBAT_TRACE set: what the combat calls answered, on stderr.
fn trace(what: impl FnOnce() -> String) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("TSL_COMBAT_TRACE").is_some()) {
        eprintln!("combat: {}", what());
    }
}

/// : the creature is in combat (what the client's SetCombatState takes).
pub fn in_combat(runner: &Runner, id: u32) -> bool {
    field(runner, id, creature_field::IN_COMBAT) != 0
}

/// A creature field kept beside its round (matching CSWSCreature's constructor default for
/// = `OBJECT_INVALID` when unset).
pub fn field(runner: &Runner, id: u32, key: CreatureField) -> u32 {
    let default = if key.0 == crate::encounters::CREATURE_ENCOUNTER.0 { INVALID } else { 0 };
    runner.creature_of(id).and_then(|c| c.data.combat_round.creature_fields.iter().find(|f| f.0 == key.0).map(|f| f.1)).unwrap_or(default)
}

pub(crate) fn set_field(runner: &mut Runner, id: u32, key: CreatureField, value: u32) {
    let Some(area) = runner.server.area.as_mut() else { return };
    if let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id)) {
        let fields = &mut c.data.combat_round.creature_fields;
        match fields.iter_mut().find(|f| f.0 == key.0) {
            Some(f) => f.1 = value,
            None => fields.push((key.0, value)),
        }
    }
}

/// Lightweight single-creature `RulesView` for read-only stat/equipment queries (character sheet,
/// equipment attack/damage/AC previews, skill ranks). Avoids cloning the entire area's perception
/// lists, breakable doors, and spawn snapshots on every UI query.
pub fn with_creature_view<R>(runner: &mut Runner, id: u32, f: impl FnOnce(&mut RulesView) -> R) -> Option<R> {
    let mut server = crate::creature_stats::rules_server(runner);
    server.player = runner.server.party.controlled_creature();
    server.tactical_int_combat = crate::phase_c::is_int_combat_unlocked(runner);
    let tables = runner.server.rules.rule_tables.as_ref()?;
    let area = runner.server.area.as_mut()?;
    let Thing::Creature(c) = area.objects.get_mut(&ObjectId(id))? else { return None };
    let mut view = RulesView::new_mut(tables, vec![&mut c.data], server);
    view.answer_unmodelled = true;
    Some(f(&mut view))
}

/// Runs `f` over a combat view of the area's creatures (held to change); rand's seed comes
/// back, and what the crate recorded is carried out. None without an area or rule tables.
pub fn with_view<R>(runner: &mut Runner, observer: &mut dyn Observer, f: impl FnOnce(&mut RulesView) -> R) -> Option<R> {
    with_view_for(runner, observer, None, f)
}

/// The same, with the reputations of one creature toward every creature of the area filled
/// in (the attack actions ask them).
pub fn with_view_for<R>(runner: &mut Runner, observer: &mut dyn Observer, source: Option<u32>, f: impl FnOnce(&mut RulesView) -> R) -> Option<R> {
    with_view_modelled(runner, observer, source, true, f)
}

/// The same; with `answer_unmodelled` false an effect whose game handler isn't standalone yet (an
/// instant damage, a heal, a link, a visual) is left (`Left`) instead of answered as the combat
/// round needs it (not kept, the damage applied by tsl-combat itself).
pub fn with_view_modelled<R>(runner: &mut Runner, observer: &mut dyn Observer, source: Option<u32>, answer_unmodelled: bool, f: impl FnOnce(&mut RulesView) -> R) -> Option<R> {
    with_view_facts(runner, observer, source, answer_unmodelled, None, f)
}

/// The same, with doors an attack is on in it (`with_head_view_doors`).
pub fn with_view_doors<R>(runner: &mut Runner, observer: &mut dyn Observer, source: Option<u32>, door_targets: &[u32], f: impl FnOnce(&mut RulesView) -> R) -> Option<R> {
    with_view_inner(runner, observer, source, true, None, false, door_targets, f)
}

/// The same, with what a cast asks about the area (`cast::facts`).
pub fn with_view_facts<R>(runner: &mut Runner, observer: &mut dyn Observer, source: Option<u32>, answer_unmodelled: bool, facts: Option<tsl_world::cast_view::CastFacts>, f: impl FnOnce(&mut RulesView) -> R) -> Option<R> {
    with_view_inner(runner, observer, source, answer_unmodelled, facts, false, &[], f)
}

/// The view for the attack and combat actions' heads (tsl-combat's `heads`): the reputations
/// and the AI's search for the creature, what a cast asks (`cast::facts`: the personal spaces
/// its visible list, the area's objects), and the area's geometry (`HeadFacts`: the rooms' line
/// of sight and direct line - doors, placeables and creatures in the way aren't tested here -
/// and the walkers' radii and heights).
///
/// `seen`: the attack's target (replaying the game's fights: the recording's next attack's
/// target, when it has one), whose entry in the attacker's visible list is taken as seen and
/// not hidden. refusal (heads::can_see_target) is held back in the simulation:
/// its lists lag the game's (perception runs on its own schedule, and a list loaded from a save
/// has the listen field 1 on every entry, which the attack's test refuses until perception
/// rewrites it). With it, the arena replay 23:43 dropped 43 attacks (23 without), and in
/// `cast.rs` the target gave up its saved attack on a creature it hadn't perceived yet, fought
/// another, and took an on-hit effect whose saving throw the combat rules leave. Enable it once
/// the simulation's perception runs as the game's.
pub fn with_head_view<R>(runner: &mut Runner, observer: &mut dyn Observer, id: u32, seen: Option<u32>, f: impl FnOnce(&mut RulesView) -> R) -> Option<R> {
    with_head_view_doors(runner, observer, id, seen, &[], f)
}

/// The same for an attack on a door (`door_targets`: the door's use range and use point are worked
/// out for the attacker, and the door's hardness effect is on it, as its PostProcess left it).
pub fn with_head_view_doors<R>(runner: &mut Runner, observer: &mut dyn Observer, id: u32, seen: Option<u32>, door_targets: &[u32], f: impl FnOnce(&mut RulesView) -> R) -> Option<R> {
    // The items only when the round holds an item cast (AIActionCombat's case 10 asks them).
    let item_cast = runner.creature_of(id).is_some_and(|c| c.data.combat_round.actions.iter().any(|a| a.kind == tsl_combat::item_cast::ROUND_ITEM_CAST));
    let mut facts = if item_cast { crate::item_cast::facts(runner, id, None) } else { crate::cast::facts(runner, id) };
    if let Some(target) = seen {
        let flags = facts.visible.entry((id, target)).or_insert(0);
        *flags = (*flags | 0x01) & !(0x10 | 0x0c);
    }
    with_view_inner(runner, observer, Some(id), true, Some(facts), true, door_targets, f)
}

/// The view for an effect that asks the area's walkmesh (force push): the area's geometry for
/// `target` as `with_head_view` gives it (the rooms' direct line, the walkers' radii and
/// heights), strict (an unlifted handler is left), no cast facts.
pub fn with_push_view<R>(runner: &mut Runner, observer: &mut dyn Observer, target: u32, f: impl FnOnce(&mut RulesView) -> R) -> Option<R> {
    with_view_inner(runner, observer, Some(target), false, None, true, &[], f)
}

#[allow(clippy::too_many_arguments)]
fn with_view_inner<R>(runner: &mut Runner, observer: &mut dyn Observer, source: Option<u32>, answer_unmodelled: bool, facts: Option<tsl_world::cast_view::CastFacts>, heads: bool, door_targets: &[u32], f: impl FnOnce(&mut RulesView) -> R) -> Option<R> {
    if !enabled() {
        return None;
    }
    // The use range and use point of the doors and placeables an attack is on, for the attacker
    // (the head's GetUseRange, door_use_point, and placeable_action_point, worked out here where
    // the area isn't yet borrowed by the view's creatures).
    let door_uses: std::collections::HashMap<u32, tsl_walkmesh::use_range::DoorUse> = match source {
        Some(walker) if heads => door_targets.iter().filter_map(|&d| crate::use_range::door_use(runner, walker, d).map(|u| (d, u))).collect(),
        _ => Default::default(),
    };
    let door_found: std::collections::HashMap<u32, [f32; 3]> = door_uses.iter().map(|(&d, u)| (d, u.found)).collect();
    let placeable_uses: std::collections::HashMap<u32, ([f32; 3], f32, f32)> = match source {
        Some(walker) if heads => door_targets.iter().filter_map(|&p| crate::use_range::placeable_use(runner, walker, p).map(|u| (p, u))).collect(),
        _ => Default::default(),
    };
    let placeable_points: std::collections::HashMap<u32, [f32; 3]> = placeable_uses.iter().map(|(&p, u)| (p, u.0)).collect();
    // The walker's own pathing record, which GetUseRange reads.
    let head_requests: std::collections::HashMap<u32, (u32, f32)> = match source {
        Some(walker) if heads => runner.server.state(walker).and_then(|s| s.motion.path.as_ref()).map(|p| (walker, (p.info.u(0x38), p.info.f(0x0c)))).into_iter().collect(),
        _ => Default::default(),
    };
    let mut server = crate::creature_stats::rules_server(runner);
    server.player = runner.server.party.controlled_creature();
    server.tactical_int_combat = crate::phase_c::is_int_combat_unlocked(runner);
    let mut reputations = Vec::new();
    if let Some(source) = source {
        let ids: Vec<u32> = runner.server.area.as_ref().map(|a| a.objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some(c.data.object.id.0) } else { None }).collect()).unwrap_or_default();
        for target in ids {
            if let Some(r) = runner.reputation(target, source) {
                reputations.push((source, target, r));
            }
            if let Some(r) = runner.reputation(source, target) {
                reputations.push((target, source, r));
            }
        }
    }
    // The AI's target search for the source.
    let mut senses = None;
    if let Some(source) = source
        && crate::ai::enabled()
    {
        senses = crate::ai::senses_for(runner, source);
        if senses.is_some() {
            reputations.extend(crate::ai::reputations_for(runner, source));
        }
    }
    // The party's items cast spells too (a cast's item lookup); only worked out for a cast.
    let party_item_casts = if facts.is_some() { runner.server.rules.rule_tables.as_ref().and_then(|t| tsl_world::ai_view::repository_casts_of(&runner.server.party.items, t)) } else { None };
    // The creatures' commandable flag is the simulation's (SetCommandable, the actions): the
    // view sees it, and the state effects' changes to it (stun, knockdown) come back below.
    let commandable_before = sync_commandable_in(runner);
    let area_id = runner.server.area_id();
    let tables = runner.server.rules.rule_tables.as_ref()?;
    let perceived_lists: std::collections::HashMap<u32, Vec<tsl_world::creature::Perceived>> = runner.server.states.iter().map(|(id, st)| (*id, st.perception.visible.iter().map(|e| tsl_world::creature::Perceived { id: e.id, flags: e.flags }).collect())).collect();
    let queued_action_heads: std::collections::HashMap<u32, u32> = runner
        .server
        .states
        .iter()
        .filter_map(|(id, st)| st.actions.nodes.front().map(|n| (*id, n.kind)))
        .collect();
    let area = runner.server.area.as_mut()?;
    let crate::area::Area { objects, walkmesh, list, .. } = area;
    // The doors and placeables as the attack code reads them (`Breakable`), and what they were.
    let doors: Vec<(u32, tsl_world::breakable::Breakable)> = objects
        .values()
        .filter_map(|t| match t {
            Thing::Door(d) => Some((d.object.id.0, breakable_of(d))),
            Thing::Placeable(p) => Some((p.object.id.0, breakable_of_placeable(p))),
            _ => None,
        })
        .collect();
    let doors_before: std::collections::HashMap<u32, tsl_world::breakable::Breakable> = doors.iter().cloned().collect();
    let walkers: std::collections::HashMap<u32, (f32, f32)> = if heads { objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some((c.data.object.id.0, (c.pathfind.radius, c.pathfind.height))) } else { None }).collect() } else { Default::default() };
    // The creature test of the head's TestDirectLine, over a snapshot of the area's list (its
    // order, the x of every object, the creatures as the test sees them) and the walker.
    let crowd = if heads {
        let creature_of = |id: u32| match objects.get(&ObjectId(id)) {
            Some(Thing::Creature(c)) => Some(tsl_walkmesh::Creature { position: c.data.object.position(), personal_space: c.pathfind.personal_space, passed_over: c.passed_over() }),
            _ => None,
        };
        let walker = source.and_then(|id| if let Some(Thing::Creature(c)) = objects.get(&ObjectId(id)) { Some(c.pathfind) } else { None });
        Some(Crowd {
            list: list.iter().map(|o| o.0).collect(),
            x: objects.iter().map(|(id, t)| (id.0, t.object().position()[0])).collect(),
            creatures: list.iter().filter_map(|o| creature_of(o.0).map(|c| (o.0, c))).collect(),
            walker,
        })
    } else {
        None
    };
    let area_order: Vec<u32> = list.iter().map(|o| o.0).collect();
    // Round 13 of the effect handlers asks the area's safe locations and heights and the right
    // hands (spawn.rs).
    let spawn_snapshot = crate::spawn::snapshot(objects, list);
    // The sanctuary reads and writes the creatures' visible lists: the simulation's are the
    // truth (perception.rs), and what the view changed goes back below.
    let lists_in: Vec<(u32, Vec<tsl_world::creature::Perceived>)> = objects
        .values()
        .filter_map(|t| if let Thing::Creature(c) = t { Some(c.data.object.id.0) } else { None })
        .map(|id| (id, perceived_lists.get(&id).cloned().unwrap_or_default()))
        .collect();
    for (id, list) in &lists_in {
        if let Some(Thing::Creature(c)) = objects.get_mut(&ObjectId(*id)) {
            c.data.perception = list.clone();
        }
    }
    let creatures: Vec<&mut tsl_world::Creature> = objects.values_mut().filter_map(|t| if let Thing::Creature(c) = t { Some(&mut c.data) } else { None }).collect();
    server.party_item_casts = party_item_casts;
    let mut view = RulesView::new_mut(tables, creatures, server);
    view.queued_action_heads = queued_action_heads;
    view.answer_unmodelled = answer_unmodelled;
    view.area_effects = true;
    view.area_order = Some(area_order);
    {
        let rooms: &tsl_walkmesh::Area = walkmesh;
        let (snap, (hands, items)) = spawn_snapshot;
        view.spawns = Some(crate::spawn::facts(area_id, rooms, snap, hands, items));
    }
    view.casts = facts;
    view.set_breakables(doors, door_targets);
    view.reputations = reputations;
    view.ai = senses.map(|mut s| {
        s.line_of_sight = crate::ai::rooms_line_of_sight(walkmesh);
        s
    });
    if heads {
        let rooms: &tsl_walkmesh::Area = walkmesh;
        view.heads = Some(tsl_world::heads_view::HeadFacts {
            line_of_sight: Box::new(move |from, to| tsl_walkmesh::clear_line_of_sight(rooms, from, to, true, None).ok().map(|(clear, _)| clear)),
            direct_line: Box::new(move |from, to, radius, height, ignored| {
                let crowd = crowd.as_ref()?;
                let mut walker = crowd.walker?;
                walker.radius = radius;
                walker.height = height;
                if let Some(id) = ignored {
                    walker.ignore[0] = id;
                }
                tsl_walkmesh::test_direct_line(rooms, from, to, radius, height, &mut tsl_walkmesh::WalkerObjects { objects: crowd, walker: &walker }).ok().map(|d| d.engine_code())
            }),
            walkers,
            door_range: Some(Box::new(move |door, radius, goal, goal_range, flag5, flag6| {
                let u = door_uses.get(&door)?;
                let request = tsl_walkmesh::use_range::UseRequest { radius, goal_range, goal };
                let range = tsl_walkmesh::use_range::door_range(&request, door, u.icon, u.precise_locked, flag5, flag6, || Ok(u.safe)).ok()?;
                Some((range, u.point))
            })),
            door_point: Some(Box::new(move |door| door_found.get(&door).copied())),
            placeable_range: Some(Box::new(move |placeable, flag5| {
                let &(point, r0, r1) = placeable_uses.get(&placeable)?;
                Some((if flag5 { r1 } else { r0 }, point))
            })),
            placeable_point: Some(Box::new(move |placeable| placeable_points.get(&placeable).copied())),
            requests: head_requests,
        });
    }
    let r = f(&mut view);
    let seed = view.server.rand_seed;
    let sanctuary = std::mem::take(&mut view.server.sanctuary);
    // The visible lists the view changed (the sanctuary's bits and removals).
    let lists_out: Vec<(u32, Vec<tsl_world::creature::Perceived>)> = lists_in
        .iter()
        .filter_map(|(id, before)| view.creature(ObjectId(*id)).filter(|c| c.perception != *before).map(|c| (*id, c.perception.clone())))
        .collect();
    // The effect ids the view's CGameEffect(1)s took (the state effects make their 9, 41 and 42
    // effects so): the next effect made outside must not take one again.
    let counter = view.server.effect_counter;
    let record = std::mem::take(&mut view.combat);
    let doors_after = std::mem::take(&mut view.breakables);
    let deaths = std::mem::take(&mut view.writes.deaths);
    let sent = std::mem::take(&mut view.writes.client_visuals);
    let area_visuals = std::mem::take(&mut view.writes.visuals);
    let aoe_applied = std::mem::take(&mut view.writes.aoe_applied);
    let aoe_at_location = std::mem::take(&mut view.writes.aoe_at_location);
    let aoe_removed = std::mem::take(&mut view.writes.aoe_removed);
    // The effect events the handlers and ticks queued (AddEventDeltaTime(0, 0, creator,
    // target, 5 or 0xe, effect): curse's CON decrease, a poison's damage and its end).
    let effect_events = std::mem::take(&mut view.writes.events);
    drop(view);
    for e in effect_events {
        trace(|| format!("effect event {:#x} from {:#x} to {:#x}", e.kind, e.creator, e.target.0));
        runner.server.events.add_delta(&runner.server.clock, 0, 0, e.creator, e.target.0, e.kind, Data::Effect(Box::new(e.effect)));
    }
    for (o, visual) in &sent {
        runner.server.vfx.sent_once(o.0, visual);
    }
    for (_, visual, position) in area_visuals {
        runner.server.vfx.at_point(visual, position);
    }
    for (object, key, effect) in aoe_applied {
        if let Err(crate::aoe::Declined(why)) = runner.aoe_make_on_object(object, key, &effect, observer) {
            runner.not_modelled(why);
        }
    }
    for (_area, position, orientation, effect) in aoe_at_location {
        if let Err(crate::aoe::Declined(why)) = runner.aoe_make_at_location(position, orientation, &effect, observer) {
            runner.not_modelled(why);
        }
    }
    for id in aoe_removed {
        runner.aoe_removed_by_effect(id);
    }
    runner.server.rand_seed = seed;
    runner.server.sanctuary = sanctuary;
    // What the view did to the doors (their hit points, the plot flag, the lock) goes back to them.
    write_back_doors(runner, &doors_before, &doors_after);
    for (id, list) in lists_out {
        if let Some(st) = runner.server.states.get_mut(&id) {
            st.perception.visible = list.iter().map(|p| crate::perception::Entry { id: p.id, flags: p.flags }).collect();
        }
    }
    runner.server.effect_counter = runner.server.effect_counter.max(counter);
    sync_commandable_out(runner, &commandable_before);
    apply_record(runner, record, observer);
    for (c, creator) in deaths {
        died(runner, c.0, creator, observer);
    }
    Some(r)
}

/// A door as the attack code reads it (tsl-world's `Breakable`): its CSWSObject fields and the
/// open state, lock and hardness of its own.
fn breakable_of(d: &tsl_world::Door) -> tsl_world::breakable::Breakable {
    tsl_world::breakable::Breakable {
        kind: tsl_world::breakable::TYPE_DOOR,
        position: d.object.position.map(f32::from_bits),
        area: d.object.area.0,
        plot: d.object.plot,
        hit_points: d.object.current_hp as i32,
        max_hit_points: d.object.max_hp as i32,
        bonus_hit_points: d.object.bonus_hp as i32,
        min_one_hp: d.object.min_one_hp,
        open_state: d.open_state,
        locked: d.locked,
        animation: d.object.animation,
        hardness: d.hardness,
        open_on_bash: false,
    }
}

/// A placeable as the attack code reads it (tsl-world's `Breakable`): its CSWSObject fields,
/// lock, open state, and hardness.
fn breakable_of_placeable(p: &tsl_world::Placeable) -> tsl_world::breakable::Breakable {
    tsl_world::breakable::Breakable {
        kind: tsl_world::breakable::TYPE_PLACEABLE,
        position: p.object.position.map(f32::from_bits),
        area: p.object.area.0,
        plot: p.object.plot,
        hit_points: p.object.current_hp as i32,
        max_hit_points: p.object.max_hp as i32,
        bonus_hit_points: p.object.bonus_hp as i32,
        min_one_hp: p.object.min_one_hp,
        open_state: p.open as u8,
        locked: p.locked,
        animation: p.object.animation,
        hardness: p.hardness,
        open_on_bash: p.has_inventory != 0 && p.is_body_bag == 0 && p.die_when_empty == 0,
    }
}

/// What a view did to the doors and placeables it was given goes back to them: the hit points,
/// the plot flag, the lock and the animation (the event that plays the animation back is
/// `apply_record`'s).
fn write_back_doors(runner: &mut Runner, before: &std::collections::HashMap<u32, tsl_world::breakable::Breakable>, after: &std::collections::HashMap<u32, tsl_world::breakable::Breakable>) {
    let Some(area) = runner.server.area.as_mut() else { return };
    for (id, now) in after {
        if before.get(id) == Some(now) {
            continue;
        }
        match area.objects.get_mut(&ObjectId(*id)) {
            Some(Thing::Door(d)) => {
                d.object.current_hp = now.hit_points as u32;
                d.object.plot = now.plot;
                d.locked = now.locked;
                d.object.animation = now.animation;
            }
            Some(Thing::Placeable(p)) => {
                p.object.current_hp = now.hit_points as u32;
                p.object.plot = now.plot;
                p.locked = now.locked;
                p.open = u32::from(now.open_state);
                p.object.animation = now.animation;
            }
            _ => {}
        }
    }
}

/// The area's creatures' commandable flags put from the simulation's state into tsl-world's
/// creatures for a view; what they were.
fn sync_commandable_in(runner: &mut Runner) -> Vec<(u32, u32)> {
    let states: Vec<(u32, Option<bool>)> = runner.server.area.as_ref().map(|a| a.objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some(c.data.object.id.0) } else { None }).collect::<Vec<_>>()).unwrap_or_default().into_iter().map(|id| (id, runner.server.state(id).map(|s| s.commandable))).collect();
    let mut before = Vec::new();
    for (id, state) in states {
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
            if let Some(commandable) = state {
                c.data.commandable = commandable as u32;
            }
            before.push((id, c.data.commandable));
        }
    }
    before
}

/// The commandable flags a view changed (the state effects: a stun or knockdown takes it, its
/// end gives it back) back into the simulation's state.
fn sync_commandable_out(runner: &mut Runner, before: &[(u32, u32)]) {
    for &(id, was) in before {
        let now = runner.creature_of(id).map(|c| c.data.commandable);
        if let Some(now) = now
            && now != was
        {
            trace(|| format!("{id:#x} commandable {was} -> {now} (an effect)"));
            runner.server.state_mut(id).commandable = now != 0;
        }
    }
}

fn lose_sight(runner: &mut Runner, caster: u32, target: u32, observer: &mut dyn Observer) {
    if runner.creature_of(caster).is_none() || runner.creature_of(target).is_none() {
        return;
    }
    if !matches!(with_view(runner, observer, |v| tsl_combat::state::release_attacker(v, ObjectId(caster), target)), Some(Ok(()))) {
        runner.not_modelled("(a creature the standalone flow left)");
    }
}

/// A creature's action queue as ClearHostileActionsVersus walks it (tsl-combat's state.rs).
struct SimQueue<'a> {
    runner: &'a mut Runner,
    id: u32,
}

impl tsl_combat::state::ActionGroups for SimQueue<'_> {
    fn nodes(&self) -> tsl_combat::Answer<Vec<tsl_combat::state::QueueNode>> {
        let Some(st) = self.runner.server.state(self.id) else { return Ok(Vec::new()) };
        Ok(st.actions.nodes.iter().map(|n| tsl_combat::state::QueueNode { kind: n.kind, group: n.group, words: (0..n.count()).map(|i| n.word(i)).collect() }).collect())
    }
    /// : the group's nodes destroyed (no ClearAction).
    fn remove_group(&mut self, group: u16) -> tsl_combat::Answer<()> {
        self.runner.queue_mut(self.id).nodes.retain(|n| n.group != group);
        Ok(())
    }
    fn script_visible(&self, kind: u32) -> bool {
        tsl_nwscript::commands::actions::script_action(kind).is_some()
    }
}

/// CSWSCreature::ClearHostileActionsVersus(versus) on a creature's queue: tsl-combat's
/// `state::clear_hostile_actions_versus`.
pub fn clear_hostile_actions_versus(runner: &mut Runner, id: u32, versus: Option<u32>) {
    if runner.server.state(id).is_none() {
        return;
    }
    let before = runner.server.state(id).map_or(0, |s| s.actions.nodes.len());
    let _ = tsl_combat::state::clear_hostile_actions_versus(&mut SimQueue { runner, id }, versus);
    let after = runner.server.state(id).map_or(0, |s| s.actions.nodes.len());
    trace(|| format!("{id:#x} ClearHostileActionsVersus({versus:x?}): {before} -> {after} nodes"));
}

/// CSWSCreatureStats::UpdateCombatInformation on a creature's stats: tsl-combat's
/// `combat_info::update_combat_information` over the view (the block the saver writes).
pub fn update_combat_information(runner: &mut Runner, id: u32, observer: &mut dyn Observer) -> bool {
    let _ = observer;
    if !enabled() || runner.creature_of(id).is_none() {
        return false;
    }
    matches!(with_creature_view(runner, id, |v| tsl_combat::combat_info::update_combat_information(v, ObjectId(id))), Some(Ok(())))
}

/// Releases every creature in the area currently targeting `target` from combat against it
pub fn release_attackers(runner: &mut Runner, target: u32, observer: &mut dyn Observer) {
    let others: Vec<u32> = runner
        .server
        .area
        .as_ref()
        .map(|a| a.list.iter().map(|id| id.0).filter(|&id| id != target && a.creature(ObjectId(id)).is_some()).collect())
        .unwrap_or_default();
    for other in others {
        clear_hostile_actions_versus(runner, other, Some(target));
        let targeting = field(runner, other, tsl_combat::creature_field::ATTACK_TARGET) == target
            || field(runner, other, tsl_combat::creature_field::LAST_ATTACK_TARGET) == target
            || field(runner, other, tsl_combat::creature_field::SECOND_TARGET) == target;
        if targeting {
            let _ = cancel_combat(runner, other, 0, observer);
            runner.app_clear_all_actions(other);
        }
    }
}

/// Executes `SurrenderToEnemies` / `SurrenderRetainBuffs` / `AIActionSurrenderToEnemies` (`0x41`)
/// for a non-PC creature: moves it to neutral faction (Commoner/Standard Neutral `5`), cancels
/// combat, clears queued actions, and releases all attackers fighting it.
pub fn surrender_creature(runner: &mut Runner, id: u32, _retain_buffs: bool, observer: &mut dyn Observer) {
    let is_npc = runner.creature_of(id).is_some_and(|c| c.data.stats.is_pc == 0);
    if !is_npc {
        return;
    }
    if let Some(area) = runner.server.area.as_mut()
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
    {
        // Standard Neutral / Commoner faction (5 in KOTOR II repute.2da) if hostile.
        if c.data.stats.faction == 1 || c.data.stats.faction == 3 {
            c.data.stats.faction = 5;
        }
    }
    set_combat_state(runner, id, 0, 1, 0, observer);
    let _ = cancel_combat(runner, id, 0, observer);
    runner.app_clear_all_actions(id);
    release_attackers(runner, id, observer);
}

/// CancelCombat's : tsl-combat's `state::cancel_combat` (ClearAllActions(1)
/// SetCombatState(0, 1, 0), the hostile actor forgotten, ClearHostileActionsVersus(0)
/// EndCombatRound(flag), the round's INVALID). The view's ClearAllActions and the queue's
/// clear are carried out after the standalone flow's round and field writes (they touch the queue only).
pub fn cancel_combat(runner: &mut Runner, id: u32, flag: u32, observer: &mut dyn Observer) -> bool {
    if runner.creature_of(id).is_none() {
        return false;
    }
    matches!(with_view(runner, observer, |v| tsl_combat::state::cancel_combat(v, ObjectId(id), flag)), Some(Ok(())))
}

/// What the head's TestDirectLine asks of the area's objects (`with_head_view`): the list, the
/// objects' x and the creatures as the creature test sees them. Doors and placeables aren't in
/// the way here (their walkmeshes are the area's, which the view's creatures borrow): a gap.
struct Crowd {
    list: Vec<u32>,
    x: std::collections::HashMap<u32, f32>,
    creatures: std::collections::HashMap<u32, tsl_walkmesh::Creature>,
    walker: Option<tsl_walkmesh::Walker>,
}

impl tsl_walkmesh::AreaObjects for Crowd {
    fn count(&self) -> usize {
        self.list.len()
    }
    fn id(&self, index: usize) -> u32 {
        self.list[index]
    }
    fn x(&self, id: u32) -> Option<f32> {
        self.x.get(&id).copied()
    }
    fn creature(&self, id: u32) -> Option<tsl_walkmesh::Creature> {
        self.creatures.get(&id).copied()
    }
    fn no_doors_or_placeables(&self, _: [f32; 3], _: [f32; 3], _: f32, _: f32, _: f32, _: u32) -> tsl_walkmesh::Checked<bool> {
        Ok(true)
    }
    fn no_doors_or_placeables_near(&self, _: [f32; 3], _: [f32; 3], _: f32, _: f32, _: f32) -> tsl_walkmesh::Checked<bool> {
        Ok(true)
    }
}

pub fn set_combat_state(runner: &mut Runner, id: u32, state: u32, byte: u32, flag: u32, observer: &mut dyn Observer) {
    if runner.creature_of(id).is_none() {
        return;
    }
    let active = runner.creature_of(id).is_some_and(|c| c.data.combat_round.get(ROUND_ACTIVE, 4) != 0);
    let done = with_view(runner, observer, |v| tsl_combat::state::set_combat_state(v, ObjectId(id), state, byte as u8, flag));
    if !matches!(done, Some(Ok(()))) {
        runner.not_modelled("SetCombatState (a creature the lift left)");
        return;
    }
    if state == 0 {
        trace(|| format!("{id:#x} SetCombatState(0, {byte}, {flag}): out of combat, round actions removed{}", if active { ", the active round ended" } else { "" }));
    }
}

pub fn combat_state_versus(runner: &mut Runner, me: u32, other: u32, observer: &mut dyn Observer) {
    if runner.creature_of(me).is_none() {
        return;
    }
    let done = with_view_for(runner, observer, Some(other), |v| tsl_combat::state::combat_state_versus(v, ObjectId(me), other));
    if !matches!(done, Some(Ok(()))) {
        runner.not_modelled("(a creature the standalone flow left)");
    }
}

/// AddAttackActions' attack path: on the attacker with its own id.
pub fn enter_combat(runner: &mut Runner, id: u32, observer: &mut dyn Observer) {
    combat_state_versus(runner, id, id, observer);
}

/// CSWSCreature (the combat state's timer), (it holds the timer), (a byte:
/// the combat state's kind): tsl-combat's state.rs fields.
pub const COMBAT_STATE_TIMER: CreatureField = tsl_combat::state::field::COMBAT_TIMER;
pub const COMBAT_STATE_FLAG: CreatureField = tsl_combat::state::field::COMBAT_HOLD;
pub const COMBAT_STATE_BYTE: CreatureField = tsl_combat::state::field::COMBAT_KIND;
/// The combat round's "active" flag.
const ROUND_ACTIVE: usize = 0xa84;

/// A death scheduled by UpdateAttributesOnEffect (a CON loss to nothing): the game queues a death
/// effect (type 19, instant, integer 1, SetCreator(creator)) with AddEventDeltaTime(0, 0, creator,
/// creature, 5, effect) and its handler runs on the next pass; here it runs at once, through the
/// one handler (tsl-combat's `death`: the creature's actions cleared, its fight ended, the
/// OnDeath script, hit points to -11, its effects removed, the destruction queued).
fn died(runner: &mut Runner, id: u32, creator: u32, observer: &mut dyn Observer) {
    if runner.creature_of(id).is_none() {
        return;
    }
    if crate::phase_a::try_yield_unarmed_fighter(runner, id) {
        return;
    }
    if crate::disturbances::try_surrender_peragus_boss(runner, id) {
        return;
    }
    if crate::phase_c::try_handle_boss_defeat(runner, id) {
        return;
    }
    if crate::polar_vision::try_abort_vision_on_exile_ko(runner, id) {
        return;
    }
    crate::phase_b::on_creature_defeated(runner, id);
    let applied = with_view(runner, observer, |v| {
        let effect = v.build_effect(tsl_combat::NewEffect::new(tsl_combat::effect_type::DEATH, creator).int(1, 1))?;
        let handle = v.add_loose(effect);
        tsl_rules::effect_list::apply_effect(v, ObjectId(id), handle, 0, 0)
    });
    trace(|| format!("{id:#x} death effect from {creator:#x}: {applied:?}"));
}

/// What the crate recorded, carried out: animations on the creatures, scripts run, events
/// queued, the actions the round asked for.
fn apply_record(runner: &mut Runner, record: CombatRecord, observer: &mut dyn Observer) {
    // (Kept for a client to take; a server without one keeps the last 256.)
    runner.server.client_attacks.extend(record.attack_picks.iter().map(|&(c, row, ms)| (c.0, row, ms)));
    // The bolts and the attack rounds the clients are told of (client_combat.rs).
    if let Some(area) = runner.server.area.as_ref() {
        let position = |c: ObjectId| area.creature(c).map(|cr| cr.data.object.position());
        let round = |c: ObjectId| area.creature(c).map(|cr| crate::client_combat::round_attacks(&cr.data.combat_round));
        runner.server.client_combat.take(&record, position, round);
    }
    let excess = runner.server.client_attacks.len().saturating_sub(256);
    runner.server.client_attacks.drain(..excess);
    runner.server.client_last_targets.extend(record.client_last_targets.iter().copied());
    let excess = runner.server.client_last_targets.len().saturating_sub(256);
    runner.server.client_last_targets.drain(..excess);
    runner.server.client_notes.extend(record.client_notes.iter().copied());
    let excess = runner.server.client_notes.len().saturating_sub(256);
    runner.server.client_notes.drain(..excess);
    // Forward combat/effect feedback messages (`0x3e` immunity, `0x3f`/`0x42` resistance & shields,
    // `0x40`/`0x43` reduction, `0x44` spell immunity, etc.) for party members, deduplicating
    // identical messages sent to both attacker and defender within the same record.
    let mut seen_sends: Vec<(u16, Vec<u32>, Vec<i32>)> = Vec::new();
    for (c, sub, data) in record.sends {
        if !runner.party_member(c.0) {
            continue;
        }
        let (objects, integers, floats) = unpack_combat_feedback(sub, data.as_ref());
        let key = (sub, objects.clone(), integers.clone());
        if !seen_sends.contains(&key) {
            seen_sends.push(key);
            runner.server.party.calls.push(crate::party_world::Call::CombatFeedback { message: sub, objects, integers, floats });
        }
    }
    // Forward saving throw broadcasts (`saves.rs` -> CC kind 7, `ClientFeedback::K07`) whenever a
    // party member rolled or targeted the save, deduplicating duplicate recipient broadcasts.
    let mut seen_saves: Vec<Vec<u32>> = Vec::new();
    for (c, msg) in record.broadcasts {
        if msg.kind != 1 || msg.ints.len() < 7 {
            continue;
        }
        let roller = msg.ints[6];
        if !runner.party_member(c.0) && !runner.party_member(roller) {
            continue;
        }
        if !seen_saves.contains(&msg.ints) {
            seen_saves.push(msg.ints.clone());
            push_save_roll(runner, &msg);
        }
    }
    for (c, animation) in record.animations {
        trace(|| format!("{:#x} animation {animation:#x} (ambient {:?})", c.0, runner.creature_of(c.0).map(|cr| cr.data.ambient_animation)));
        let mut is_attack_round = false;
        if let Some(area) = runner.server.area.as_mut()
            && let Some(Thing::Creature(creature)) = area.objects.get_mut(&c)
        {
            // CSWSCreature::SetAnimation turns the pause and ready into the form's animation
            // (a creature whose death effect set its ambient state 3 or 4 dies as 0x2718 or
            // 0x2716, the animations the client's dead gate lets through). Note: combat_view maps
            // 0x504 directly onto creature.data.ambient_animation so death + horror removal stay in sync.
            creature.data.object.animation = tsl_walkmesh::set_animation::form_animation(creature.data.ambient_animation, animation as u32);
            is_attack_round = matches!(creature.data.object.animation, 0x2719 | 0x277d);
        }
        if is_attack_round {
            let st = runner.server.state_mut(c.0);
            st.attack_round_serial = st.attack_round_serial.wrapping_add(1);
        }
    }
    // Defer `DESTROY_OBJECT` until after `record.scripts` (matching `OnApplyDeath` /
    // `death.rs:152..270`, where `SCRIPT_DEATH` runs synchronously BEFORE `schedule_destruction`
    // queues the 3000 ms `EVENT_DESTROY`). Otherwise `DelayCommand(3.0,...)` from `OnDeath`
    // (e.g. `a_gbl_react` -> `000react.dlg`, `k_deadsis` -> `Atrend1`) gets inserted into the FIFO
    // event queue *after* `EVENT_DESTROY`, so the dying creature is deleted first and its timed
    // event is silently dropped!
    let mut deferred_destroy_events = Vec::new();
    for e in record.events {
        if e.kind == tsl_events::kind::DESTROY_OBJECT {
            deferred_destroy_events.push(e);
            continue;
        }
        trace(|| format!("event {:#x} from {:#x} to {:#x} in {} ms", e.kind, e.caller, e.object, e.ms));
        let data = match e.data {
            RecordedData::Value(v) => Data::Int(v),
            RecordedData::Attack(c, a) => Data::Attack(c.0, a),
            RecordedData::Effect(effect) => Data::Effect(Box::new(effect)),
            RecordedData::Message(m) => Data::Message(Box::new(m)),
            RecordedData::ScriptEvent(t) => Data::Script(ScriptEvent::new(t)),
            RecordedData::ScriptEventInt(t, integer) => Data::Script(ScriptEvent { integers: vec![integer], ..ScriptEvent::new(t) }),
        };
        runner.server.events.add_delta(&runner.server.clock, e.days, e.ms, e.caller, e.object, e.kind, data);
    }
    // A creature the death effect took (its AI state word cleared) is out of combat.
    for c in record.temp_killed {
        if runner.creature_of(c.0).is_some_and(|cr| cr.data.effect_fields.ai_state == 0) {
            set_field(runner, c.0, creature_field::IN_COMBAT, 0);
        }
        if runner.creature_of(c.0).is_some_and(|cr| cr.data.party_member != 0) || runner.server.party.creatures.contains(&c.0) {
            runner.server.temp_death.last_killed = Some(c.0);
        }
    }
    // CSWSEffectListHandler::OnApplyDeath -> death_auto_pause & player_death_gui: notify the client
    // when any party member falls so it auto-pauses ("Party Member Down", reason 9) and switches
    // control to the next living party member if the controlled leader fell.
    for c in record.death_auto_pauses {
        if runner.creature_of(c.0).is_some_and(|cr| cr.data.party_member != 0) || runner.server.party.creatures.contains(&c.0) {
            runner.server.temp_death.death_auto_pauses.push(c.0);
        }
    }
    for c in record.player_deaths {
        if runner.creature_of(c.0).is_some_and(|cr| cr.data.party_member != 0) || runner.server.party.creatures.contains(&c.0) {
            runner.server.temp_death.player_death_switches.push(c.0);
        }
    }
    for (c, id) in record.combat_states {
        combat_state_versus(runner, c.0, id, observer);
    }
    // Award kill XP after temp_killed / combat_states have updated IN_COMBAT so mid-combat kills
    // know whether remaining enemies are still active before firing k_level_dlg (R2-23).
    crate::kill_xp::drain(runner, &record.kill_experience, &record.kill_experience_at);
    for (c, flag) in record.cleared_actions {
        runner.clear_all_actions(c.0, flag != 0);
    }
    // CSWSCreature::SetLockOrientationToObject, which the combat code calls (AIActionPhysicalAttacks
    // at the end of its engage, the casts, the state effects, a death: OBJECT_INVALID with force 1) and which
    // the 'U' record's GetLockOrientationToObject tells the client creature to face.
    for (c, target) in record.orientation_locks {
        lock_orientation(runner, c.0, target, (target == INVALID) as u32);
    }
    // What tsl-combat's state functions handed on: the queues' hostile actions taken off; the
    // allies' excitement, the stealth effects, the round's equips and action 0x34 aren't modelled
    // (counted); the client creature's combat state and mode, the activities and the GUI's timing
    // bar are the client's.
    let state = record.state;
    for (c, versus) in state.hostile_clears {
        clear_hostile_actions_versus(runner, c.0, versus);
    }
    let _ = crate::disturbances::check_peragus_boss_low_hp_surrender(runner);
    for (who, kind) in state.excitements {
        runner.excite(who.0, kind);
    }
    for c in state.mode_effect_updates {
        // Sync stealth mode from combat field into perception state so both stay coherent.
        let mode = field(runner, c.0, tsl_combat::CreatureField(tsl_world::creature_new::STEALTH_MODE, 1)) != 0;
        runner.set_stealth_mode(c.0, mode, 0);
    }
    // Apply combat/cast activity clears (`combat_activity` / `set_activity` from ResolveAttack,
    // AIActionCombat, CastSpell, and grenade/item casts): clearing bit 0 breaks stealth.
    for (c, mask) in record.activities {
        runner.set_activity(c.0, mask, false, 0);
    }
    for _ in 0..state.equip_actions.len() + state.unequip_actions.len() {
        runner.not_modelled("ProcessPendingCombatActions' equip and unequip actions");
    }
    for _ in state.wait_actions {
        runner.not_modelled("action 0x34");
    }
    // Round 11's effect handlers (tsl-rules' effect_rest.rs): a placeable's event goes on the
    // queue, type 81's action 0x34 on the creature's queue; the summon's end, the
    // time stop's pause and hold, and the action 0x35 aren't modelled here (counted).
    for call in record.rest_calls {
        use tsl_rules::effect_rest::RestCall;
        match call {
            RestCall::QueueEvent { delay_ms, creator, target, kind } => {
                runner.server.events.add_delta(&runner.server.clock, 0, delay_ms, creator, target, kind, Data::None);
            }
            RestCall::Unsummon(_) => runner.not_modelled("(a summoned creature's end)"),
            RestCall::TogglePause(_) | RestCall::HoldTimeStop(_) | RestCall::ReleaseTimeStop(_) => runner.not_modelled("the time stop's pause"),
            // Type 81's (CreateObject's appear effect, create.rs):.
            RestCall::Action34(c) => {
                queue_wait_action(runner, c.0);
            }
            RestCall::Action35(..) => runner.not_modelled("action 0x35"),
        }
    }
    // Round 12's effect handlers (tsl-rules' effect_last.rs): a creature's new faction (the sim's
    // faction is the creature's stats' field), its actions cleared, a global number cleared; the
    // resurrection's 0x24/2 message is the client's (counted).
    for (o, call) in record.last_calls {
        use tsl_rules::effect_last::LastCall;
        match call {
            LastCall::AddFactionMember { faction, id } => {
                if let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                    c.data.stats.faction = faction as u32;
                }
            }
            LastCall::ClearObjectActions => runner.clear_all_actions(o.0, true),
            LastCall::GlobalNumberZero(name) => {
                if let Some(n) = tsl_nwscript::commands::globals::name_arg(name) {
                    runner.server.globals.set(&n, tsl_nwscript::commands::globals::Kind::Number, 0);
                }
            }
            LastCall::ResurrectMessage(_) => runner.not_modelled("(the resurrection's 0x24/2 message to the client)"),
            LastCall::SlotGlobal(_) | LastCall::Creature(_) => {}
        }
    }
    for (caster, target) in record.sanctuary_breaks {
        lose_sight(runner, caster.0, target.0, observer);
    }
    for (c, front, p) in record.queued_attacks {
        let mut params = vec![Param::Int(p.forced as i32), Param::Object(p.target), Param::Int(p.kind as i32), Param::Int(p.animation as i32), Param::Int(p.duration), Param::Int(p.flag as i32), Param::Int(p.special as i32)];
        if p.forced != 0 {
            params.extend([Param::Int(p.forced_a as i32), Param::Int(p.forced_result as i32), Param::Int(p.forced_b as i32)]);
        }
        if runner.server.state(c.0).is_some() {
            let queue = runner.queue_mut(c.0);
            if front {
                queue.add_to_front(kind::ATTACK, GROUP_NEW, params);
            } else {
                queue.add(kind::ATTACK, GROUP_NEW, params);
            }
        }
    }
    for c in record.combat_nodes {
        if runner.server.state(c.0).is_some() {
            runner.queue_mut(c.0).add_to_front(kind::COMBAT, GROUP_NEW, vec![Param::Int(1)]);
        }
    }
    // Force push: the walker's path (CPathfindInformation = 4 floats, the two
    // points, = 0) and movement state 4, then the quick walk the handler takes.
    for (c, points) in record.push_paths {
        if runner.motion_ready(c.0).is_some()
            && let Some(p) = runner.server.state_mut(c.0).motion.path.as_mut()
        {
            crate::walk::set_waypoints(p, &[[points[0], points[1]], [points[2], points[3]]]);
            p.info.set(0x9c, 0);
            runner.server.state_mut(c.0).motion.movement_state = tsl_rules::effect_state::PUSH_MOVEMENT_STATE as i32;
        }
    }
    for (c, restart) in record.quick_walks {
        runner.quick_walk(c.0, restart, observer);
    }
    // The doors the damage handler killed: CSWSDoor::OpenDoor(the attacker), which runs the door's OnOpen.
    for (door, opener) in record.door_opens {
        trace(|| format!("{door:#x}: the damage handler opens the dead door for {opener:#x}"));
        runner.door_event(door, opener, true, observer);
    }
    // Round 13's effect handlers (tsl-rules' effect_spawn.rs): spawn.rs carries out their calls.
    crate::spawn::apply(runner, record.spawn_calls, record.spawn_events, observer);
    crate::cast::apply_record(runner, record.casts);
    apply_heads(runner, record.heads);
    crate::item_cast::apply_record(runner, record.item_casts, observer);
    for (c, slot) in record.scripts {
        // CSWSCombatRound::EndCombatRound ran ScriptEndRound: reset CSWSCreature
        // (COMBAT_SCRIPT_TIMER = 3000 ms) so AIUpdate does not double-fire
        // k_def_combend01 again in the same round.
        if slot == tsl_combat::round::SCRIPT_ROUND_END {
            set_field(runner, c.0, tsl_combat::heads::field::COMBAT_SCRIPT_TIMER, 3000);
        }
        let script = runner.creature_of(c.0).map(|cr| cr.data.scripts[slot as usize].clone());
        if let Some(script) = script
            && !script.is_empty()
        {
            // Replaying, the recording runs it (`Runner::action_script`).
            runner.action_script(&script, c.0, observer);
        }
    }
    // Queue deferred `DESTROY_OBJECT` events after `SCRIPT_DEATH` so any equal-timestamp
    // `DelayCommand(3.0, ...)` queued on the dying creature executes before it is deleted.
    for e in deferred_destroy_events {
        trace(|| format!("event {:#x} from {:#x} to {:#x} in {} ms", e.kind, e.caller, e.object, e.ms));
        let data = match e.data {
            RecordedData::Value(v) => Data::Int(v),
            RecordedData::Attack(c, a) => Data::Attack(c.0, a),
            RecordedData::Effect(effect) => Data::Effect(Box::new(effect)),
            RecordedData::Message(m) => Data::Message(Box::new(m)),
            RecordedData::ScriptEvent(t) => Data::Script(ScriptEvent::new(t)),
            RecordedData::ScriptEventInt(t, integer) => Data::Script(ScriptEvent { integers: vec![integer], ..ScriptEvent::new(t) }),
        };
        runner.server.events.add_delta(&runner.server.clock, e.days, e.ms, e.caller, e.object, e.kind, data);
    }
    // CSWSEffectListHandler::OnApplyDeath -> CSWSEncounter::RemoveFromActiveCreatureCount(rating, 0):
    // runs after `SCRIPT_DEATH` (death.rs:274) so encounter `OnExhausted` sees globals set by `OnDeath`.
    for (_creature, encounter) in record.encounters_left {
        runner.encounter_creature_gone(encounter, observer);
    }
}

/// Unpacks a `tsl_combat::Message` for `AddFeedbackMessage(sub, data, "")`.
///
/// The damage/immunity/on-hit lifts pack the feedback sub-kind (or a 0 slot for `0x44`) at
/// `ints[0]` and payload integers starting at `ints[1]`, matching the server wire serializer
/// (`SendServerToPlayerCCMessage` kind 0xb) which re-indexes payload into `MessageData.ints[0..]`.
fn unpack_combat_feedback(sub: u16, msg: Option<&tsl_combat::Message>) -> (Vec<u32>, Vec<i32>, Vec<f32>) {
    let Some(m) = msg else { return (Vec::new(), Vec::new(), Vec::new()) };
    let skip_first = matches!(sub, 0x3e | 0x3f | 0x40 | 0x42 | 0x43 | 0x44 | 0x7e | 0x86 | 0x8e);
    let raw_ints = if skip_first { m.ints.get(1..).unwrap_or(&[]) } else { m.ints.as_slice() };
    let integers = raw_ints.iter().map(|&v| v as i32).collect();
    (m.objects.clone(), integers, m.floats.clone())
}

fn push_save_roll(runner: &mut Runner, msg: &tsl_combat::Message) {
    if msg.ints.len() < 7 {
        return;
    }
    runner.server.party.calls.push(crate::party_world::Call::SaveRoll {
        creature: msg.ints[6],
        save: msg.ints[0] as u8,
        kind: msg.ints[1] as u8,
        roll: msg.ints[2] as u8,
        bonus: msg.ints[3] as i32 as i8,
        base: msg.ints[4] as i32 as i8,
        dc: msg.ints[5] as u8,
    });
}

/// Delivers an `events::kind::FEEDBACK_MESSAGE` (`Data::Message`) scheduled by a melee/ranged
/// attack's `AttackList::Messages` (shield absorption, immunity, on-hit, attack-attached save).
pub(crate) fn deliver_combat_message(runner: &mut Runner, caller: u32, target: u32, msg: &tsl_combat::Message) {
    if !runner.party_member(caller) && !runner.party_member(target) {
        return;
    }
    if msg.kind == 1 {
        push_save_roll(runner, msg);
        return;
    }
    if let Some(&sub) = msg.ints.first()
        && sub > 0
        && sub <= u16::MAX as u32
    {
        let sub = sub as u16;
        let (objects, integers, floats) = unpack_combat_feedback(sub, Some(msg));
        runner.server.party.calls.push(crate::party_world::Call::CombatFeedback { message: sub, objects, integers, floats });
    }
}

/// SetLockOrientationToObject(target, force) on the simulation's creature:
/// the creature's takes `target`; letting go (OBJECT_INVALID; the death effect forces it) of a lock on
/// another object of a type above 4 turns it towards that object first. The server turns the creature no other
/// time: the facing a locked creature shows is the client creature's (`GetLockOrientationToObject`, the 'U'
/// record's orientation target).
pub(crate) fn lock_orientation(runner: &mut Runner, id: u32, target: u32, force: u32) {
    let before = crate::object_ai::locked_on(runner, id);
    runner.with_adders(id, |w| tsl_actions::adders::set_lock_orientation_to_object(w, id, target, force));
    let after = crate::object_ai::locked_on(runner, id);
    if before != after {
        trace(|| format!("{id:#x} locks its orientation on {after:#x} (was {before:#x})"));
    }
}

/// What the heads queued, at the front of each creature's queue in the game's order (the
/// nodes with the game's parameter words; a move as AddMoveToPointActionToFront lays it, the
/// creature's movement state 2 and its walk target cleared as there). The pathfinding record's
/// goal and goal range aren't kept by the simulation's walker; the party bar's messages are the
/// client's.
fn apply_heads(runner: &mut Runner, record: tsl_world::heads_view::HeadRecord) {
    use tsl_combat::heads::ActionParam;
    use tsl_world::heads_view::HeadNode;
    // The pathfinding record's goal and goal range the head wrote, on the walker the
    // moves it queued read them from (GetUseRange of a door adds the goal range to the radius, for the door
    // that is the goal). Only for an attack on a door: the replays of fights between creatures don't keep them.
    let at_a_door = record.pathing.iter().any(|(_, goal, _)| goal.is_some_and(|g| matches!(runner.thing(g), Some(Thing::Door(_)))));
    for (c, goal, range) in record.pathing.iter().filter(|_| at_a_door) {
        if let Some(p) = runner.server.state_mut(c.0).motion.path.as_mut() {
            if let Some(g) = goal {
                p.info.set(0x38, *g);
            }
            if let Some(r) = range {
                p.info.set_f(0x0c, *r);
            }
        }
    }
    for (c, n) in record.nodes {
        let id = c.0;
        if runner.server.state(id).is_none() {
            continue;
        }
        match n {
            HeadNode::Action { kind: k, group, params } => {
                let params: Vec<Param> = params
                    .iter()
                    .map(|p| match *p {
                        ActionParam::Int(v) => Param::Int(v as i32),
                        ActionParam::Float(v) => Param::Float(v),
                        ActionParam::Object(v) => Param::Object(v),
                    })
                    .collect();
                trace(|| format!("{id:#x} head queues {k:#x} (group {group}) {params:?}"));
                runner.queue_mut(id).add_to_front(k, group, params);
            }
            HeadNode::Move(mv) => {
                let flags = tsl_nwscript::commands::actions::move_flags(mv.run, mv.client_path, mv.timeout, mv.shorten, mv.formation, mv.bits_7, mv.bit_9, mv.bit_10);
                let params = crate::actions::move_params(mv.point, mv.area, mv.target, flags, mv.range, mv.client_path_id, mv.timeout, mv.offset, mv.timer);
                trace(|| format!("{id:#x} head queues a move to {:?} for {:#x} (range {}, group {})", mv.point, mv.target, mv.range, mv.group));
                let m = &mut runner.server.state_mut(id).motion;
                m.movement_state = 2;
                m.clear_target();
                runner.queue_mut(id).add_to_front(kind::MOVE_TO_POINT, mv.group, params);
            }
        }
    }
}

pub fn add_attack_actions_queued(runner: &mut Runner, me: u32, target: u32, feat: u16, p4: u32, p6: u32) {
    if p4 != 0 && p6 != 0 {
        // ClearAllActions(1), CSWSCombatRound::RemoveAllActions, ClearAllAttacks.
        runner.clear_all_actions(me, true);
        with_view(runner, &mut Quiet, |v| {
            use tsl_combat::Rounds;
            let r = round::round_of(v, ObjectId(me))?;
            v.round_actions_clear(r)?;
            v.clear_all_attacks(r)
        });
    }
    let r = with_view(runner, &mut Quiet, |v| round::add_attack_action(v, ObjectId(me), target, feat, p4, 1));
    trace(|| format!("{me:#x} AddAttackActions {target:#x} feat {feat} p4 {p4}: round action {r:?}"));
    note_attack_not_queued(runner, me, target);
    if !in_combat(runner, me) && me == runner.server.party.controlled_creature() {
        trace(|| format!("{me:#x} ActionManager(4): the player's creature out of combat, ClearAllActions(1)"));
        runner.clear_all_actions(me, true);
    }
    let queued = runner.server.state(me).is_some_and(|s| s.actions.has(kind::COMBAT));
    trace(|| format!("{me:#x} AddAttackActions: combat action {}", if queued { "already queued" } else { "queued at the front" }));
    if runner.creature_of(me).is_some() && !queued {
        runner.queue_mut(me).add_to_front(kind::COMBAT, GROUP_NEW, vec![Param::Int(1)]);
    }
}

/// An attack on a door or a placeable that AddAttackAction put no round action in for says why in the log
/// (the target menu may offer Bash on a door that has since opened or been broken, and the combat action then ends at once).
fn note_attack_not_queued(runner: &mut Runner, me: u32, target: u32) {
    let queued = runner.creature_of(me).is_some_and(|c| c.data.combat_round.actions.iter().any(|a| a.target == target));
    if queued {
        return;
    }
    let reason = match runner.thing(target) {
        Some(Thing::Door(d)) if d.object.plot == 0 && (d.object.current_hp as i32 + d.object.bonus_hp as i32) as i16 <= 0 => "its GetDead is true (no hit points, not a plot door: the attack is skipped before the tests)",
        Some(Thing::Door(d)) if d.open_state != 0 => "the door is open",
        Some(Thing::Door(_)) => "its GetCurrentHitPoints(0) is below 1",
        Some(Thing::Placeable(_)) => "its GetCurrentHitPoints(0) is below 1, or the game's object lookup finds none",
        _ => return,
    };
    let line = format!("the attack of {} on {} put no action in its combat round: CSWSCombatRound::AddAttackAction refuses, {reason}; the combat action ends at once", crate::action_log::who(runner, me), crate::action_log::who(runner, target));
    crate::action_log::note_keyed(runner, (me, 0x590a50, &format!("{target:#x}")), line);
}

/// CSWSCreature::AddAttackActions with the 14 arguments after the target as the client's input
/// messages pass them (tsl-net's `Call::AddAttackActions`: p3 the feat ... p16): p8 = 0 the
/// queued path above; otherwise the attack path (tsl-combat's `round::add_attack_actions`: the
/// attack action 0xc itself, as AIActionCombat queues it) with the node's parameters p9..p16.
pub fn add_attack_actions(runner: &mut Runner, me: u32, target: u32, args: &[u32; 14]) -> u32 {
    let [feat, p4, p5, p6, p7, p8, p9, p10, p11, p12, p13, p14, p15, p16] = *args;
    if p8 == 0 {
        add_attack_actions_queued(runner, me, target, feat as u16, p4, p6);
        return 1;
    }
    let params = AttackActionParams { forced: p13, target, kind: p9, animation: p10, duration: p11 as i32, flag: p12, special: feat as u16, forced_a: p14, forced_result: p15, forced_b: p16 };
    let r = with_view_for(runner, &mut Quiet, Some(me), |v| round::add_attack_actions(v, ObjectId(me), target, feat as u16, p5, p6, p7, params));
    trace(|| format!("{me:#x} AddAttackActions (attack path) {target:#x}: {r:?}"));
    match r {
        Some(Ok(n)) => n,
        _ => 0,
    }
}

/// CSWSCreature::ClearAction for a node ClearAllActions takes off (tsl-combat's
/// `round::clear_action`: an attack forgets the creature's attack targets, a cast its spell
/// targets).
pub fn clear_action(runner: &mut Runner, id: u32, kind: u16, head: bool) {
    if !enabled() || runner.creature_of(id).is_none() {
        return;
    }
    // The attack node's case (the attack targets forgotten) is held back: the simulation's
    // attack nodes outlive the game's (slaves waiting on masters out of phase, attacks waiting
    // for the recording), and forgetting there, where the game had no node to clear, made
    // every replay's deaths worse.
    if kind == round::ACTION_ATTACK {
        return;
    }
    let upcoming = runner.fights.as_ref().and_then(|f| f.upcoming(id)).map(|(a, at)| (a.target, runner.server.clock.subtract(at, runner.now())));
    let r = with_view(runner, &mut Quiet, |v| round::clear_action(v, ObjectId(id), kind, head));
    trace(|| format!("{id:#x} clear action {kind:#x} (head {head}): {r:?} upcoming {upcoming:x?}"));
}

/// RunActions on a creature with no actions: its attack targets forgotten (tsl-combat's
/// `round::forget_targets_when_idle`).
pub fn idle(runner: &mut Runner, id: u32) {
    if !enabled() {
        return;
    }
    let Some(c) = runner.creature_of(id) else {
        return;
    };
    let fields = [
        creature_field::LAST_ATTACK_TARGET,
        creature_field::ATTACK_TARGET,
        creature_field::SECOND_TARGET,
        creature_field::FIELD_56C,
    ];
    // Match `RulesView::creature_field`'s exact fallback (`c.data.field(offset, 4)`, which returns
    // `INVALID` for unset target fields per `creature_new.rs`): previously `combat::field` returned
    // `0 != INVALID`, causing every idle creature in the area to build a full-area `RulesView`
    // (`with_view`) every single frame just to perform a no-op!
    let all_invalid = fields.iter().all(|f| {
        let v = c
            .data
            .combat_round
            .creature_fields
            .iter()
            .find(|x| x.0 == f.0)
            .map_or_else(|| c.data.field(f.0, 4), |x| x.1);
        v == INVALID
    });
    if all_invalid {
        return;
    }
    trace(|| format!("{id:#x} idle: targets forgotten"));
    with_view(runner, &mut Quiet, |v| round::forget_targets_when_idle(v, ObjectId(id)));
}

/// CSWSCombatRound::ClearAllAttacks for a creature (ClearAllActions(1)).
pub fn clear_all_attacks(runner: &mut Runner, id: u32) {
    trace(|| format!("{id:#x} ClearAllActions(1): ClearAllAttacks"));
    if let Some(area) = runner.server.area.as_mut()
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
    {
        c.data.combat_round.clear_all_attacks();
    }
}

/// once per creature update: the round's tick with the update's ms.
pub fn tick(runner: &mut Runner, id: u32, elapsed: u32, observer: &mut dyn Observer) {
    if runner.creature_of(id).is_none() {
        return;
    }
    set_field(runner, id, creature_field::UPDATE_MS, elapsed);
    if runner.fights.as_ref().is_some_and(|f| f.watch.is_some()) {
        let what = if runner.dead_or_dying(id) {
            "dead".to_string()
        } else {
            let head = runner.server.state(id).and_then(|s| s.actions.nodes.front()).map_or("empty".to_string(), |n| format!("{:x}", n.kind));
            // With the round's state: active, paused, attacks started.
            let round = runner.creature_of(id).map(|c| {
                let r = &c.data.combat_round;
                format!("/a{}p{}s{}", r.get(0xa84, 4), r.get(0xaa8, 4), r.get(0xab8, 4) as i32)
            });
            head + &round.unwrap_or_default()
        };
        if let Some(w) = runner.fights.as_mut().and_then(|f| f.watching(id)) {
            *w.ticks.entry(what).or_default() += 1;
        }
    }
    if let Some(c) = runner.creature_of(id)
        && c.data.combat_round.get(0xaa8, 4) != 0
    {
        let r = &c.data.combat_round;
        trace(|| format!("{id:#x} tick ms={elapsed} paused by {:#x} timer {} fixed {} length {} history {} engaged {} master {} {:#x} slave {:#x}", r.get(0xaac, 4), r.get(0xab0, 4) as i32, r.get(0xab4, 4), r.get(0xa9c, 4) as i32, r.lists(r.current_attack()).history.len(), r.get(0xb08, 4), r.get(0xb0c, 4), r.get(0xb10, 4), r.get(0xb14, 4)));
    }
    // Exact fast path for `round::tick` (`increment_timer` in combat/src/round.rs:348-375):
    // when the round is not paused and advancing `Timer` by `elapsed` neither expires an active
    // round, underflows negative, nor triggers self-master cleanup, `round::tick` only writes
    // `Timer = timer.wrapping_add(elapsed)`. Skipping full-area `with_view_for` eliminates ~98%
    // of per-frame combat view builds with bit-for-bit identical state.
    if enabled()
        && runner.server.rules.rule_tables.is_some()
        && let Some(area) = runner.server.area.as_mut()
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
    {
        let r = &mut c.data.combat_round;
        if r.get(0xaa8, 4) == 0 {
            let new_timer = (r.get(0xa94, 4) as i32).wrapping_add(elapsed as i32);
            let active = r.get(0xa84, 4) != 0;
            let expired = new_timer >= r.get(0xa9c, 4) as i32;
            let master = r.get(0xb08, 4) != 0;
            let slave = r.get(0xb0c, 4) != 0;
            let self_master = master && !slave && r.get(0xb10, 4) == id;
            if !(active && expired) && new_timer >= 0 && !self_master {
                r.set(0xa94, 4, new_timer as u32);
                return;
            }
        }
    }
    // A round that can end in this tick may search for a new target (CreateNewAttackActions).
    let active = runner.creature_of(id).is_some_and(|c| c.data.combat_round.get(0xa84, 4) != 0);
    let r = with_view_for(runner, observer, active.then_some(id), |v| round::tick(v, ObjectId(id)));
    if r.is_some_and(|r| r.is_err()) {
        trace(|| format!("{id:#x} tick left"));
    }
}

/// Clears stale party-member combat actions targeting dead, dying, or non-hostile creatures when
/// a conversation/cutscene begins (`gui_state: 0 -> 1`), so companions (e.g. during Batu Rem's
/// post-fight `201tel` cutscene) never keep attacking corpses or plot-surrendered NPCs.
pub fn halt_stale_party_combat_for_dialog(runner: &mut Runner) {
    let party: Vec<u32> = runner.server.party.creatures.clone();
    for id in party {
        let Some(cr) = runner.creature_of(id) else { continue };
        let my_faction = cr.data.stats.faction;
        let stale_targets: Vec<u32> = cr
            .data
            .combat_round
            .actions
            .iter()
            .map(|a| a.target)
            .filter(|&target| target_is_stale_for_dialog(runner, my_faction, target))
            .collect();
        if stale_targets.is_empty() {
            continue;
        }
        let mut emptied = false;
        if let Some(area) = runner.server.area.as_mut()
            && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
        {
            c.data.combat_round.actions.retain(|a| !stale_targets.contains(&a.target));
            emptied = c.data.combat_round.actions.is_empty();
            if emptied {
                c.data.combat_round.set(0xa84, 4, 0);
                c.data.combat_round.set(0xaa8, 4, 0);
            }
        }
        if emptied {
            if runner.server.state(id).is_some() {
                runner
                    .server
                    .state_mut(id)
                    .actions
                    .nodes
                    .retain(|n| n.kind != kind::COMBAT && n.kind != u32::from(round::ACTION_ATTACK));
            }
            set_field(runner, id, creature_field::IN_COMBAT, 0);
            lock_orientation(runner, id, INVALID, 1);
        }
    }
}

fn target_is_stale_for_dialog(runner: &Runner, my_faction: u32, target: u32) -> bool {
    if target == INVALID || target == 0 {
        return true;
    }
    if runner.dead_or_dying(target) {
        return true;
    }
    if let Some(t) = runner.creature_of(target) {
        let hp = t.data.object.current_hit_points();
        if hp <= 0 || t.data.effect_fields.ai_state == 0 || (t.data.object.min_one_hp != 0 && hp <= 1) {
            return true;
        }
        let tf = t.data.stats.faction;
        // Player/friendly/neutral/commoner factions (0, 2, 4, 5, 6, 7) are non-hostile to party!
        if tf == my_faction || matches!(tf, 0 | 2 | 4 | 5 | 6 | 7) {
            return true;
        }
    }
    false
}

/// The combat action (0x3f) at the queue's head: AIActionCombat (tsl-combat's
/// `heads::ai_action_combat`, the whole function; its write of the node's first word kept).
pub fn combat_action(runner: &mut Runner, id: u32, node: &mut Node, observer: &mut dyn Observer) -> Outcome {
    if !enabled() {
        return Outcome::InProgress;
    }
    if runner.creature_of(id).is_none() {
        return Outcome::Failed;
    }
    if runner.server.dialogue.gui_state != 0 && runner.party_member(id) {
        let my_faction = runner.creature_of(id).map_or(2, |c| c.data.stats.faction);
        let all_stale = runner.creature_of(id).is_some_and(|c| {
            !c.data.combat_round.actions.is_empty()
                && c.data
                    .combat_round
                    .actions
                    .iter()
                    .all(|a| target_is_stale_for_dialog(runner, my_faction, a.target))
        });
        if all_stale {
            halt_stale_party_combat_for_dialog(runner);
            return Outcome::Complete;
        }
    }
    if waits_for_the_game(runner, id) {
        return Outcome::InProgress;
    }
    let mut an = action_node(node);
    let result = with_head_view(runner, observer, id, None, |v| tsl_combat::heads::ai_action_combat(v, ObjectId(id), &mut an));
    write_back(node, &an);
    trace(|| {
        let r = runner.creature_of(id).map(|c| {
            let r = &c.data.combat_round;
            format!("active {} paused {} started {} timer {} length {} actions {:?}", r.get(0xa84, 4), r.get(0xaa8, 4), r.get(0xab8, 4) as i32, r.get(0xa94, 4) as i32, r.get(0xa9c, 4) as i32, r.actions.iter().map(|a| format!("{}:{}", a.kind, a.feat)).collect::<Vec<_>>())
        });
        format!("{id:#x} combat action: {result:?} ({r:?})")
    });
    match result {
        Some(Ok(1)) => Outcome::InProgress,
        Some(Ok(4)) => Outcome::Requeue,
        Some(Ok(3)) => Outcome::Failed,
        Some(Ok(_)) => Outcome::Complete,
        _ => Outcome::Failed,
    }
}

/// A node's group and parameter words as the heads read them.
fn action_node(node: &Node) -> tsl_combat::heads::ActionNode {
    tsl_combat::heads::ActionNode { group: node.group, words: (0..node.count()).map(|i| node.word(i)).collect() }
}

/// The heads write only the node's first word.
fn write_back(node: &mut Node, an: &tsl_combat::heads::ActionNode) {
    let word = an.word(0);
    if node.word(0) == word {
        return;
    }
    match node.params.first_mut() {
        Some(p) => *p = Param::Int(word as i32),
        None => node.params.push(Param::Int(word as i32)),
    }
}

/// The attack action's parameters, as AddAction(0xc, ...) laid them.
fn params_of(node: &Node) -> AttackActionParams {
    let forced = node.int(0) as u32;
    AttackActionParams {
        forced,
        target: node.object(1),
        kind: node.int(2) as u32,
        animation: node.int(3) as u32,
        duration: node.int(4),
        flag: node.int(5) as u32,
        special: node.int(6) as u16,
        forced_a: if forced != 0 { node.int(7) as u32 } else { 0 },
        forced_result: if forced != 0 { node.int(8) as u32 } else { 4 },
        forced_b: if forced != 0 { node.int(9) as u32 } else { 0 },
    }
}

fn distance2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

/// The squared distance on the ground (AIActionPhysicalAttacks zeroes the difference's z), as a
/// float.
fn flat_distance2(a: [f32; 3], b: [f32; 3]) -> f32 {
    distance2([a[0], a[1], 0.0], [b[0], b[1], 0.0])
}

/// AIActionPhysicalAttacks' range test: (MaxAttackRange + 0.1)^2 below the squared distance
fn out_of_reach(d2: f32, max: f32) -> bool {
    let reach = max as f64 + 0.1f32 as f64;
    reach * reach < d2 as f64
}

/// The desired and the maximum melee range of an attack on a creature target (None for
/// another target): DesiredAttackRange and MaxAttackRange with ResolveChoreographedState's
/// answer, as AIActionPhysicalAttacks asks them.
fn melee_ranges(v: &mut RulesView, me: ObjectId, target: u32) -> Option<(f32, f32)> {
    let choreographed = tsl_combat::range::resolve_choreographed_state(v, me, target).ok()?;
    let desired = tsl_combat::range::desired_attack_range(v, me, target, choreographed).ok()??;
    let max = tsl_combat::range::max_melee_range(v, me, target, choreographed).ok()??;
    Some((desired, max))
}

/// The desired and maximum melee range of `me`'s attack on `target` (`melee_ranges`), outside an
/// attack action: None without combat, rule tables or a creature target.
pub fn attack_ranges(runner: &mut Runner, me: u32, target: u32) -> Option<(f32, f32)> {
    runner.creature_of(me)?;
    with_view(runner, &mut Quiet, |v| melee_ranges(v, ObjectId(me), target)).flatten()
}

/// The squared ground distance from `id` to `target` and the attack's desired and maximum
/// range: the game's melee ranges for the pair (tsl-combat's `range`: choreographed or the two
/// appearances' HITRADIUS), the old approximation where they can't be worked out, a ranged
/// weapon's. None without both creatures.
fn reach(runner: &mut Runner, id: u32, target: u32) -> Option<(f32, f32, f32)> {
    let own_at = runner.creature_of(id)?.data.object.position.map(f32::from_bits);
    let their_at = runner.creature_of(target)?.data.object.position.map(f32::from_bits);
    let ranged = runner.creature_of(id).and_then(|c| c.data.equipment.iter().find(|(slot, _)| *slot == 0x10).map(|(_, item)| item)).is_some_and(|item| {
        runner.server.rules.rule_tables.as_ref().and_then(|t| t.base_items.get(item.base_item as usize)).is_some_and(|b| b.ranged != 0)
    });
    let melee = if ranged { None } else { with_view(runner, &mut Quiet, |v| melee_ranges(v, ObjectId(id), target)).flatten() };
    let (desired, max) = match (ranged, melee) {
        (true, _) => (RANGED_MAX, RANGED_MAX),
        (false, Some(r)) => r,
        (false, None) => (MELEE_DESIRED, MELEE_MAX),
    };
    // AIActionPhysicalAttacks measures on the ground: the height difference is dropped.
    Some((flat_distance2(own_at, their_at), desired, max))
}

/// Replaying the game's fights: whether AIActionCombat would take an attack from the round now
/// that the game hadn't yet. The game's attack action resolves in the update that takes it when
/// its target is within reach, so the game took it when it resolved the attack: an attack at
/// the round's head against a target in reach (the recording's next target for the attacker,
/// else the action's) waits until the recording has reached that attack, as the attack action
/// itself would - but with the round's action still in the round, where a script's
/// ClearAllActions can't take it (and its feat) away. Out of reach, it is taken: the approach
/// comes first, in the game too. Only with the game's times (a recording without them says only
/// before which run an attack came).
fn waits_for_the_game(runner: &mut Runner, id: u32) -> bool {
    let Some(fights) = runner.fights.as_ref() else { return false };
    if !fights.timed || fights.next(id).is_some() {
        return false;
    }
    let upcoming = fights.upcoming(id).map(|(a, _)| a.target);
    let Some(c) = runner.creature_of(id) else { return false };
    let r = &c.data.combat_round;
    if r.get(0xaa8, 4) != 0 || r.get(0xab8, 4) as i32 > 0 {
        return false;
    }
    let timer = r.get(0xa94, 4) as i32;
    let Some(head) = r.actions.front() else { return false };
    if head.due > timer || !matches!(head.kind, 1 | 0xb) {
        return false;
    }
    let target = upcoming.unwrap_or(head.target);
    if runner.creature_of(target).is_none_or(|t| (t.data.object.current_hp as i32) < 1) {
        return false;
    }
    reach(runner, id, target).is_some_and(|(d2, _, max)| !out_of_reach(d2, max))
}

/// The attack action (0xc) at the queue's head: AIActionPhysicalAttacks, tsl-combat's whole
/// lift (`heads::approach`, then `heads::engage`): the attacker and target checked, the line of
/// sight, out of reach the attack queued again behind the game's check, turn and move (or too
/// close, the step back), in reach the round and ResolveAttack. Replaying the game's fights the
/// recording's target is the one, and the round half waits for the recording's attack (its
/// seed). Where the head can't be answered here (a door or placeable target's use range, a
/// direct line that isn't clear, a target in no area) the old approximation runs
/// (`attack_action_reaching`), counted as not modelled; TSL_SIM_OLD_HEADS set runs it always
/// (a baseline for the replays).
pub fn attack_action(runner: &mut Runner, id: u32, node: &mut Node, observer: &mut dyn Observer) -> Outcome {
    if !enabled() {
        return Outcome::InProgress;
    }
    if runner.creature_of(id).is_none() {
        return Outcome::Failed;
    }
    if std::env::var_os("TSL_SIM_OLD_HEADS").is_some() {
        return attack_action_reaching(runner, id, node, observer, false);
    }
    let mut an = action_node(node);
    // Replaying the game's fights: its next attack's target is the one (fight.rs).
    let recorded = recorded_attack(runner, id);
    let retargeted = recorded.is_some_and(|a| a.target != an.word(1));
    if let Some(a) = recorded {
        an.set_word(1, a.target);
    }
    let target = an.word(1);
    // (Replaying: the recording's attack is one the game saw; an attack it doesn't have goes by
    // the simulation's lists, which frees the attacker for the AI's next choice as the game's
    // creature was.)
    let seen = if runner.fights.is_some() { recorded.map(|a| a.target) } else { Some(target) };
    // A door or placeable as the target: its use range and use point for the attacker, its
    // hardness (the head and the round ask them), and the head's goal and goal range kept on the
    // walker the move reads them from.
    let doors: Vec<u32> = if matches!(runner.thing(target), Some(Thing::Door(_) | Thing::Placeable(_))) { vec![target] } else { Vec::new() };
    let head = with_head_view_doors(runner, observer, id, seen, &doors, |v| {
        let r = tsl_combat::heads::approach(v, ObjectId(id), &mut an);
        (r, !v.combat.heads.nodes.is_empty())
    });
    let engage = match head {
        None => return Outcome::Failed,
        Some((Err(_), _)) => {
            trace(|| format!("{id:#x} attack action on {target:#x}: the head left (the old approximation)"));
            runner.not_modelled("AIActionPhysicalAttacks: a door's or placeable's use range, a blocked direct line or a target in no area (the old approximation)");
            let line = format!("attack action of {} on {}: the standalone head of AIActionPhysicalAttacks answered Left (a placeable's use range and action point, a direct line the simulation cannot tell the hit point of, or a target in no area are not modelled); the old approximation runs, which fights creatures only", crate::action_log::who(runner, id), crate::action_log::who(runner, target));
            crate::action_log::note_keyed(runner, (id, kind::ATTACK, "head-left"), line);
            return attack_action_reaching(runner, id, node, observer, false);
        }
        Some((Ok(tsl_combat::heads::Approach::Return(r)), queued)) => {
            write_back(node, &an);
            trace(|| format!("{id:#x} attack action on {target:#x}: head answered {r} (queued {queued})"));
            if queued && let Some(w) = runner.fights.as_mut().and_then(|f| f.watching(id)) {
                w.out_of_range += 1;
            }
            return outcome_of(r);
        }
        Some((Ok(tsl_combat::heads::Approach::Engage(e)), _)) => e,
    };
    let outcome = resolve_replayed(runner, id, observer, retargeted, &doors, |v| tsl_combat::heads::engage(v, ObjectId(id), &mut an, &engage));
    write_back(node, &an);
    outcome
}

/// A handler's answer as RunActions takes it.
fn outcome_of(r: u32) -> Outcome {
    match r {
        1 => Outcome::InProgress,
        3 => Outcome::Failed,
        4 => Outcome::Requeue,
        _ => Outcome::Complete,
    }
}

/// The round half of an attack: replaying the game's fights, nothing before the game's attack
/// (the round waits) and rand's seed the game's for it; `run` (the round and ResolveAttack)
/// over the view; the resolved attack checked against the recording and logged.
fn resolve_replayed(runner: &mut Runner, id: u32, observer: &mut dyn Observer, retargeted: bool, doors: &[u32], run: impl FnOnce(&mut RulesView) -> tsl_combat::Answer<u32>) -> Outcome {
    let taken = match runner.fights.as_mut() {
        Some(fights) => match fights.take(id) {
            Some(t) => Some(t),
            None => return Outcome::InProgress,
        },
        None => None,
    };
    let result = with_view_doors(runner, observer, Some(id), doors, |v| {
        v.replay_seed = taken.map(|(a, _)| a.seed_in);
        let r = run(v);
        // TSL_HP_TRACE: the resolved attack's result and damage (the current attack data).
        if crate::replay::hp_trace() && !v.resolving.is_empty() {
            use tsl_combat::{AttackField, Attacks, RoundValue, Rounds};
            use tsl_rules::CombatRounds as _;
            if let Ok(rd) = round::round_of(v, ObjectId(id)) {
                let a = v.attack(rd, v.round_get(rd, RoundValue::CurrentAttack) as u8);
                let at = |o: u16| v.attack_get(a, AttackField::At(o, 1)) as u8 as i8 as i32;
                let target = v.resolving.first().map_or(INVALID, |r| r.0);
                eprintln!("hp attack {id:#x} on {target:#x}: result {} damage {} swings {} roll {} modifier {} ac {} special {:#x}", v.attack_get(a, AttackField::Result), tsl_combat::data::total_damage(v, a), round::swings(v, rd), at(0xc1), at(0xc2), at(0x104) as u8, v.attack_get(a, AttackField::Special));
            }
        }
        (r, v.resolving.first().copied(), v.server.rand_seed)
    });
    let resolved = result.as_ref().and_then(|(_, started, after)| started.map(|(target, before)| (target, before, *after)));
    if let (Some((a, at)), Some(fights)) = (taken, runner.fights.as_mut()) {
        match resolved {
            Some((_, _, after)) => {
                if fights.watch.is_some() {
                    let now = runner.server.clock.world_time().unwrap_or((0, 0));
                    let age = runner.server.clock.subtract(now, at).map_or(0, |d| d.1);
                    let late = if age > 1500 { fights.watch.as_ref().and_then(|w| w.get(&id)).map(|w| format!(" | late: {}", w.summary())).unwrap_or_default() } else { String::new() };
                    eprintln!("fight resolve: {id:#x} on {:#x} at {} age {age} ms same rand {} (rand() drawn: game {:?}, sim {:?}){late}", a.target, now.1, after == a.seed_out, draws(a.seed_in, a.seed_out), draws(a.seed_in, after));
                }
                fights.resolved(&a, after, retargeted)
            }
            None => {
                fights.put_back(a, at);
                if let Some(w) = fights.watching(id) {
                    w.put_back += 1;
                }
            }
        }
    }
    if let (Some((target, seed_in, seed_out)), Some(log)) = (resolved, runner.attack_log.as_mut()) {
        log.push(tsl_nwscript::scriptlog::Attack { attacker: id, target, seed_in, seed_out, via: b'a', time: None });
    }
    let result = result.map(|(r, _, _)| r);
    trace(|| format!("{id:#x} attack action round: {result:?}"));
    match result {
        Some(Ok(r)) => outcome_of(r),
        _ => Outcome::Failed,
    }
}

/// Replaying the game's fights, before a ClearAllActions takes the creature's attack action off:
/// when the recording has already reached the attacker's next attack, the game resolved it
/// before the script that clears it ran (the game's AI update comes first), so it resolves now,
/// where the attacker is (its approach in the simulation ran late) - and with the feat its
/// round action carried, which the clear would otherwise take away (the round's next action
/// would go first). An engaged slave still waits.
pub fn resolve_due_before_clear(runner: &mut Runner, id: u32) {
    // Only with the game's times: a recording without them says only before which run an
    // attack came, not that it came before this script.
    if !enabled() || runner.fights.as_ref().is_none_or(|f| !f.timed || f.next(id).is_none()) {
        return;
    }
    let Some(node) = runner.server.state(id).and_then(|s| s.actions.nodes.iter().find(|n| n.kind == kind::ATTACK).cloned()) else { return };
    trace(|| format!("{id:#x} resolves its due attack before a ClearAllActions"));
    attack_action_reaching(runner, id, &node, &mut Quiet, true);
}

/// The old approximation of AIActionPhysicalAttacks' head (before the lift): a dead or downed
/// attacker, or a target that is the attacker, stops it (3); a target gone or dead ends it (2);
/// out of the melee reach a move to the target goes in front and the attack waits behind it; in
/// reach (or `reached`: replaying, an attack the game already resolved) the round half.
fn attack_action_reaching(runner: &mut Runner, id: u32, node: &Node, observer: &mut dyn Observer, reached: bool) -> Outcome {
    if !enabled() {
        return Outcome::InProgress;
    }
    let mut params = params_of(node);
    // Replaying the game's fights: its next attack's target is the one (fight.rs).
    let recorded = recorded_attack(runner, id);
    let retargeted = recorded.is_some_and(|a| a.target != params.target);
    if let Some(a) = recorded {
        params.target = a.target;
    }
    let target = params.target;
    let Some(me) = runner.creature_of(id) else { return Outcome::Failed };
    let own_hp = me.data.object.current_hp as i32;
    let party = me.data.party_member != 0;
    if (party && own_hp < 1) || target == id {
        stop_attacking(runner, id, observer);
        return Outcome::Failed;
    }
    let Some(victim) = runner.creature_of(target) else { return Outcome::Complete };
    if (victim.data.object.current_hp as i32) < 1 {
        return Outcome::Complete;
    }
    let their_at = victim.data.object.position.map(f32::from_bits);
    let Some((d2, desired, max)) = reach(runner, id, target) else { return Outcome::Failed };
    if !reached && out_of_reach(d2, max) {
        trace(|| format!("{id:#x} attack action on {target:#x}: out of range ({} m of {max})", d2.sqrt()));
        if let Some(w) = runner.fights.as_mut().and_then(|f| f.watching(id)) {
            w.out_of_range += 1;
        }
        // The attack again behind a move to the target's reach.
        let queue = runner.queue_mut(id);
        queue.add_to_front(kind::ATTACK, GROUP_NEW, node.params.clone());
        let range = desired;
        let flags = tsl_nwscript::commands::actions::move_flags(1, 0, 0.0, 0, 0, 0, 0, 0);
        let area = runner.server.area_id();
        let params = vec![
            Param::Float(their_at[0]),
            Param::Float(their_at[1]),
            Param::Float(their_at[2]),
            Param::Object(area),
            Param::Object(target),
            Param::Int(flags as i32),
            Param::Float(range),
            Param::Int(0),
            Param::Float(0.0),
            Param::Float(0.0),
            Param::Float(0.0),
            Param::Int(0),
            Param::Int(0),
        ];
        let m = &mut runner.server.state_mut(id).motion;
        m.movement_state = 2;
        m.clear_target();
        runner.queue_mut(id).add_to_front(kind::MOVE_TO_POINT, GROUP_NEW, params);
        return Outcome::Complete;
    }
    resolve_replayed(runner, id, observer, retargeted, &[], |v| round::attack_action_tail(v, ObjectId(id), &params, true, true, false, 0).map(|s| s.result))
}

/// How many rand draws take the seed from `from` to `to` (the MSVC LCG), if under 1000: a
/// diagnostic for TSL_FIGHT_TRACE.
fn draws(from: u32, to: u32) -> Option<u32> {
    let mut seed = from;
    for n in 0..1000 {
        if seed == to {
            return Some(n);
        }
        seed = seed.wrapping_mul(0x343fd).wrapping_add(0x269ec3);
    }
    None
}

/// Replaying the game's fights: the attacker's next recorded attack (stale ones dropped first,
/// then those on a target that is not there to be attacked).
fn recorded_attack(runner: &mut Runner, id: u32) -> Option<tsl_nwscript::scriptlog::Attack> {
    let now = runner.now();
    let clock = &runner.server.clock;
    let fights = runner.fights.as_mut()?;
    let mut dropped: Vec<(tsl_nwscript::scriptlog::Attack, (u32, u32), &str)> = fights
        .expire(id, |at| clock.subtract(now, at).map(|(days, ms)| if days > 0 { u32::MAX } else { ms }))
        .into_iter()
        .map(|(a, at)| (a, at, "stale"))
        .collect();
    while let Some(next) = runner.fights.as_ref().and_then(|f| f.next(id)) {
        if runner.thing(next.target).is_some() && !runner.dead_or_dying(next.target) {
            break;
        }
        let Some((a, at)) = runner.fights.as_mut().and_then(|f| f.drop_next(id)) else { break };
        dropped.push((a, at, "its target is gone or dead"));
    }
    if !dropped.is_empty()
        && let Some(watch) = runner.fights.as_mut().and_then(|f| f.watch.as_mut()).map(|w| w.remove(&id).unwrap_or_default())
    {
        for (a, at, why) in &dropped {
            let engagement = engagement(runner, a.attacker, a.target);
            eprintln!("fight drop ({why}): {} | {engagement}", drop_note(runner, a, *at, &watch));
        }
    }
    runner.fights.as_ref()?.next(id)
}

/// The pair's engagement, for TSL_FIGHT_TRACE: the attacker's party flag, the target's last
/// and second attack targets, and both rounds' active, master and slave fields.
fn engagement(runner: &mut Runner, id: u32, target: u32) -> String {
    use tsl_combat::{Fields, RoundValue};
    use tsl_combat::round::round_of;
    with_view(runner, &mut Quiet, |v| {
        let round = |v: &RulesView, c: u32| -> String {
            let Ok(r) = round_of(v, ObjectId(c)) else { return "-".into() };
            let g = |k| tsl_combat::Rounds::round_get(v, r, k);
            format!("active {} mflag {} sflag {} master {:#x} slave {:#x}", g(RoundValue::Active), g(RoundValue::MasterFlag), g(RoundValue::SlaveFlag), g(RoundValue::Master), g(RoundValue::Slave))
        };
        if v.creature(ObjectId(target)).is_none() {
            return "target gone".to_string();
        }
        format!(
            "party {} | target last {:#x} second {:#x} | own round {} | target round {}",
            tsl_rules::Creatures::party_member(v, ObjectId(id)),
            v.creature_field(ObjectId(target), creature_field::LAST_ATTACK_TARGET),
            v.creature_field(ObjectId(target), creature_field::SECOND_TARGET),
            round(v, id),
            round(v, target)
        )
    })
    .unwrap_or_default()
}

/// A dropped attack, for TSL_FIGHT_TRACE: the attacker and target, how far apart, their hit
/// points, the attacker's queue and round, and what it did while the attack waited.
fn drop_note(runner: &Runner, a: &tsl_nwscript::scriptlog::Attack, at: (u32, u32), watch: &crate::fight::Watch) -> String {
    let id = a.attacker;
    let pos = |c: u32| runner.creature_of(c).map(|c| c.data.object.position.map(f32::from_bits));
    let d = match (pos(id), pos(a.target)) {
        (Some(p), Some(q)) => distance2(p, q).sqrt(),
        _ => -1.0,
    };
    let hp = |c: u32| runner.creature_of(c).map_or(i32::MIN, |c| c.data.object.current_hp as i32);
    let queue: Vec<String> = runner.server.state(id).map(|s| s.actions.nodes.iter().map(|n| format!("{:x}", n.kind)).collect()).unwrap_or_default();
    let round = runner.creature_of(id).map(|c| {
        let r = &c.data.combat_round;
        format!("active {} paused {:#x} started {} timer {} length {}", r.get(0xa84, 4), r.get(0xaac, 4), r.get(0xab8, 4) as i32, r.get(0xa94, 4) as i32, r.get(0xa9c, 4) as i32)
    });
    let age = runner.server.clock.subtract(runner.now(), at).map_or(0, |d| d.1);
    let near: Vec<String> = match (runner.server.area.as_ref(), pos(a.target)) {
        (Some(area), Some(t)) => area
            .objects
            .values()
            .filter_map(|th| if let Thing::Creature(c) = th { Some(c) } else { None })
            .filter(|c| c.data.object.id.0 != a.target && c.data.object.current_hp as i32 > 0)
            .map(|c| (c.data.object.id.0, distance2(c.data.object.position.map(f32::from_bits), t).sqrt()))
            .filter(|(_, d)| *d < 3.5)
            .map(|(i, d)| format!("{i:#x}@{d:.2}"))
            .collect(),
        _ => Vec::new(),
    };
    let radius = |c: u32| runner.server.state(c).map_or(-1.0, |s| s.motion.radius());
    let geo = format!("at {:?} target at {:?} radii {:.2}/{:.2} near target [{}]", pos(id), pos(a.target), radius(id), radius(a.target), near.join(" "));
    format!(
        "{id:#x} on {:#x} game {} age {age} ms d {d:.2} hp {} / {} target-dead {} queue [{}] round {} | {} | {geo}",
        a.target,
        at.1,
        hp(id),
        hp(a.target),
        runner.dead_or_dying(a.target),
        queue.join(" "),
        round.unwrap_or_default(),
        watch.summary()
    )
}

/// : the creature stops attacking.
fn stop_attacking(runner: &mut Runner, id: u32, observer: &mut dyn Observer) {
    if runner.creature_of(id).is_none() {
        return;
    }
    with_view(runner, observer, |v| round::stop_attacking(v, ObjectId(id)));
}

/// CSWSObject::SetLastHostileActor(actor, 0) on a creature (tsl-combat's
/// `effect_handlers::set_last_hostile_actor`): the writer behind ON_MELEE_ATTACKED (EventHandler
/// case 0xf), a hostile spell cast at the creature (script event 2 with its second integer 1)
/// and a disturbance (script event 27), besides the damage handler.
pub fn record_hostile_actor(runner: &mut Runner, object: u32, actor: u32, observer: &mut dyn Observer) {
    if runner.creature_of(object).is_none() {
        return;
    }
    let done = with_view(runner, observer, |v| tsl_combat::effect_handlers::set_last_hostile_actor(v, ObjectId(object), actor, 0));
    trace(|| format!("{object:#x} last hostile actor from {actor:#x}: {done:?}"));
}

pub(crate) fn queue_wait_action(runner: &mut Runner, id: u32) -> bool {
    if runner.creature_of(id).is_none() || !runner.server.state(id).is_some_and(|s| s.commandable) {
        return false;
    }
    let queue = runner.queue_mut(id);
    let group = queue.add(kind::APPEAR, GROUP_NEW, Vec::new());
    for n in queue.nodes.iter_mut().filter(|n| n.group == group) {
        n.clearable = false;
    }
    true
}

/// AI event 15 (ON_MELEE_ATTACKED) delivered to the target with no attack record:
/// CSWSCreature::EventHandler's case 0xf as tsl-events lifts it (creature_events.rs) - the
/// attacker becomes the last attacker and last hostile actor, both creatures are in combat
/// and a creature neither dead nor dying runs its OnAttacked script.
pub fn attacked_event(runner: &mut Runner, caller: u32, object: u32, observer: &mut dyn Observer) {
    if runner.creature_of(object).is_none() {
        return;
    }
    trace(|| format!("{object:#x} attacked by {caller:#x}"));
    let (day, time) = runner.now();
    let event = crate::events::Event { day, time, caller, object, kind: tsl_events::kind::ON_MELEE_ATTACKED, data: crate::events::Data::None };
    crate::creature_events::deliver(runner, event, observer);
}

/// AI event 5 (APPLY_EFFECT) with an effect the combat code built: ApplyEffect through tsl-rules,
/// so a damage effect lands through its handler (tsl-combat's `effect_handlers`: the slots, the
/// virtuals, ApplyDamageToHitPoints, OnDamaged, the death effect at no hit points) and every
/// other type through its own.
pub fn apply_effect_event(runner: &mut Runner, caller: u32, object: u32, effect: GameEffect, observer: &mut dyn Observer) {
    if runner.creature_of(object).is_none() {
        if matches!(runner.thing(object), Some(Thing::Door(_) | Thing::Placeable(_))) {
            apply_door_effect(runner, object, effect, observer);
        }
        return;
    }
    let _ = caller;
    let kind = effect.kind;
    let creator = effect.creator;
    let before = runner.creature_of(object).map_or(0, |c| c.data.object.current_hp as i32);
    let applied = with_view(runner, observer, |v| {
        let handle = v.add_loose(effect);
        tsl_rules::effect_list::apply_effect(v, ObjectId(object), handle, 0, 0)
    });
    trace(|| format!("{object:#x} effect type {kind} from {creator:#x}: {applied:?}, hp now {}", runner.creature_of(object).map_or(-1, |c| c.data.object.current_hp as i32)));
    let after = runner.creature_of(object).map_or(0, |c| c.data.object.current_hp as i32);
    // Getting attacked successfully (any landed hit delivering EFFECT_DAMAGE, or any HP loss)
    // breaks the defender's stealth immediately.
    if kind == tsl_combat::deliver::EFFECT_DAMAGE && matches!(applied, Some(Ok(_))) && (after < before || creator != object) {
        if runner.server.state(object).is_some_and(|s| s.perception.stealth_mode != 0) {
            runner.set_stealth_mode(object, false, 0);
        }
    }
    if crate::replay::hp_trace() {
        eprintln!("hp effect {object:#x} type {kind} from {creator:#x}: {before} -> {after} at {}", runner.now().1);
    }
    if runner.fights.as_ref().is_some_and(|f| f.watch.is_some()) {
        if before > 0 && after <= 0 {
            eprintln!("fight death: {object:#x} by {creator:#x} at {}", runner.now().1);
        }
    }
}

/// Applies real-time Redeemed Combat damage to a live simulation creature through KOTOR II's
/// authentic `EFFECT_DAMAGE` pipeline (`apply_effect_event` -> `effect_handlers::apply_damage`),
/// enforcing `plot`, `min_one_hp`, `LAST_DAMAGER`, `LAST_HOSTILE`, temporary HP absorption, and
/// firing `SCRIPT_DAMAGED` (which signals `UserDefined(1006)` for all scripted boss phases,
/// surrenders, yields, resurrections, and exploding droids across the entire campaign).
///
/// Returns `(before_hp, after_hp)`.
pub fn apply_redeemed_damage(runner: &mut Runner, attacker: u32, target: u32, amount: i32) -> (i32, i32) {
    let Some(before) = runner.creature_of(target).map(|c| c.data.object.current_hit_points() as i32) else {
        return (0, 0);
    };
    if before <= 0 {
        return (before, before);
    }
    let effect_id = runner.server.effect_counter;
    runner.server.effect_counter = runner.server.effect_counter.wrapping_add(1);
    let mut dmg = GameEffect::new(effect_id, 1);
    dmg.kind = tsl_combat::deliver::EFFECT_DAMAGE;
    dmg.creator = attacker;
    dmg.count = 22;
    let mut ints = vec![-1i32; 22];
    ints[14] = amount.max(1); // TOTAL
    ints[0x10] = 0;           // DELAY
    ints[0x11] = 0x4007;      // PHYSICAL
    ints[0x13] = 1;           // WORKED_OUT (Redeemed already applied combat rolls/DR)
    ints[0x14] = 0;           // SHIELD_FLAG
    ints[0x15] = 1;           // NO_MESSAGE (Redeemed HUD shows its own floating popups)
    dmg.ints = Some(ints);
    apply_effect_event(runner, attacker, target, dmg, &mut crate::script::Quiet);
    let after = runner.creature_of(target).map_or(0, |c| c.data.object.current_hit_points() as i32);
    if let Some(Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&ObjectId(target)))
    {
        c.data.current_hit_points_read = after.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    }
    (before, after)
}

/// AI event 5 (APPLY_EFFECT) on a door: an instant damage (type 38, which an attack's delivery
/// queues) goes through the damage handler's door branch (tsl-combat's `effect_handlers`:
/// from - the hit points, OnDamaged, and for a door at no hit points its lock
/// cleared and its opening, which runs OnOpen); any other type is not modelled and said so in the log.
fn apply_door_effect(runner: &mut Runner, door: u32, effect: GameEffect, observer: &mut dyn Observer) {
    let (kind, creator) = (effect.kind, effect.creator);
    if kind != tsl_combat::deliver::EFFECT_DAMAGE {
        let line = format!("an effect of type {kind} from {} applied to the door {}: only an instant damage is modelled for a door; nothing done", crate::action_log::who(runner, creator), crate::action_log::who(runner, door));
        crate::action_log::note_keyed(runner, (door, 0x5e, &format!("effect {kind}")), line);
        runner.not_modelled("an effect other than damage applied to a door");
        return;
    }
    let before = runner.thing(door).map_or(0, |t| t.object().current_hp as i32);
    let answer = with_view_doors(runner, observer, None, &[door], |v| {
        let handle = v.add_loose(effect);
        tsl_combat::effect_handlers::apply_damage(v, Some(ObjectId(door)), Some(handle), 0)
    });
    let after = runner.thing(door).map_or(0, |t| t.object().current_hp as i32);
    trace(|| format!("{door:#x} damage effect from {creator:#x}: {answer:?}, hit points {before} -> {after}"));
    if !matches!(answer, Some(Ok(_))) {
        let line = format!("the damage of {} to the door {} was not applied: the standalone damage handler's door branch answered {answer:?}", crate::action_log::who(runner, creator), crate::action_log::who(runner, door));
        crate::action_log::note_keyed(runner, (door, 0x5e, "damage left"), line);
        runner.not_modelled("a damage to a door");
    }
}

/// GetLastHostileActor: the object's recorded hostile actor, validated as the
/// game does on every read: a plot object, an actor that is gone, dead or a
/// party member at 0 hit points forgets it (the field is cleared) and answers OBJECT_INVALID.
/// Only a creature subject with a record is modelled (a missing object answers OBJECT_INVALID), and only a
/// creature as the actor (an area of effect standing for its creator, or another
/// kind of object, is left unmodelled).
fn last_hostile_actor(runner: &mut Runner, me: u32) -> Option<Value> {
    if runner.object_kind(me).is_none() {
        return Some(Value::Object(INVALID));
    }
    // Only creatures' records are written; the game records hostile actors on other objects
    // through events the simulation doesn't run (824 of 1,285 replayed answers had one). A live
    // world runs them (the doors' and placeables' ON_MELEE_ATTACKED handlers write in
    // the object's handler fields).
    let creature = runner.creature_of(me).is_some();
    if !creature && !runner.live() {
        return None;
    }
    let plot = runner.thing(me)?.object().plot;
    let recorded = if creature { field(runner, me, LAST_HOSTILE) } else { runner.server.state(me).and_then(|s| s.handler_fields.get(&(LAST_HOSTILE.0, 4)).copied()).unwrap_or(0) };
    let forget = |runner: &mut Runner| {
        if creature {
            set_field(runner, me, LAST_HOSTILE, INVALID);
        } else {
            runner.server.state_mut(me).handler_fields.insert((LAST_HOSTILE.0, 4), INVALID);
        }
    };
    if plot == 1 {
        if recorded != 0 && recorded != INVALID {
            forget(runner);
        }
        return Some(Value::Object(INVALID));
    }
    if recorded == INVALID {
        return Some(Value::Object(INVALID));
    }
    // Never written: CSWSObject's constructor leaves OBJECT_INVALID ( stores
    // tsl-objects' `construct`), which a world that runs its own fights has no other record to
    // differ from. A replay's game had fights the simulation doesn't run (target choice, powers
    // perception), and an INVALID there was 130 wrong answers of 172 in the replay, so it is
    // left to the game.
    if recorded == 0 {
        return runner.live().then_some(Value::Object(INVALID));
    }
    let gone = if runner.object_kind(recorded).is_none() {
        true
    } else if runner.creature_of(recorded).is_some() {
        runner.dead_or_dying(recorded)
    } else {
        return None;
    };
    if gone {
        forget(runner);
        return Some(Value::Object(INVALID));
    }
    Some(Value::Object(recorded))
}

/// The combat routines the scripts ask, from the creature fields the round keeps: an object
/// (OBJECT_INVALID while unset, or for no creature) or an integer.
pub fn answer(runner: &mut Runner, routine: &str, objects: &[u32]) -> Option<Value> {
    answer_for(runner, routine, objects, INVALID)
}

pub fn answer_for(runner: &mut Runner, routine: &str, objects: &[u32], me: u32) -> Option<Value> {
    if !enabled() {
        return None;
    }
    if routine == "GetLastHostileActor" {
        return last_hostile_actor(runner, objects.first().copied().unwrap_or(INVALID));
    }
    let live = runner.live();
    // A record of an object (CSWSObject's own field): a creature's is the round's side table's, the
    // others' the event handlers'; zero is never written (the answer is left to the game).
    let record = |runner: &Runner, id: u32, key: CreatureField| -> Option<Value> {
        let v = if runner.creature_of(id).is_some() { Some(field(runner, id, key)).filter(|&v| v != 0) } else { runner.server.state(id).and_then(|s| s.handler_fields.get(&(key.0, 4)).copied()) };
        match v {
            Some(v) => Some(Value::Object(v)),
            None => live.then_some(Value::Object(INVALID)),
        }
    };
    match routine {
        // GetLastAttacker, GetLastDamager, GetLastWeaponUsed
        // : the field, OBJECT_INVALID for no object.
        "GetLastAttacker" | "GetLastDamager" | "GetLastWeaponUsed" => {
            let subject = if routine == "GetLastDamager" { me } else { objects.first().copied().unwrap_or(INVALID) };
            if runner.object_kind(subject).is_none() || (routine == "GetLastWeaponUsed" && runner.creature_of(subject).is_none()) {
                return Some(Value::Object(INVALID));
            }
            let key = match routine {
                "GetLastAttacker" => LAST_ATTACKER,
                "GetLastDamager" => LAST_DAMAGER,
                _ => LAST_WEAPON,
            };
            return record(runner, subject, key);
        }
        _ => {}
    }
    let runner = &*runner;
    let object_field = |key: CreatureField| -> Value {
        let me = objects.first().copied().unwrap_or(INVALID);
        if runner.creature_of(me).is_none() {
            return Value::Object(INVALID);
        }
        let v = field(runner, me, key);
        Value::Object(if v == 0 { INVALID } else { v })
    };
    Some(match routine {
        "GetAttackTarget" => object_field(creature_field::ATTACK_TARGET),
        "GetLastHostileTarget" => object_field(creature_field::LAST_ROUND_TARGET),
        // The one-argument call (no bOnlyCountReal popped): `get_is_in_combat`.
        "GetIsInCombat" => get_is_in_combat_of(runner, objects.first().copied().unwrap_or(INVALID), 0),
        _ => return None,
    })
}

/// GetIsInCombat(oCreature, bOnlyCountReal) with the call's arguments as the VM popped them: the object, and
/// the integer only when the call passes more than one argument (`1 < param_2`); else 0. None with the combat answers off.
pub fn get_is_in_combat(runner: &Runner, args: &[Value]) -> Option<Value> {
    if !enabled() {
        return None;
    }
    let me = match args.first() {
        Some(Value::Object(o)) => *o,
        _ => INVALID,
    };
    let only_real = match args.get(1) {
        Some(Value::Int(v)) => *v,
        _ => 0,
    };
    Some(get_is_in_combat_of(runner, me, only_real))
}

fn get_is_in_combat_of(runner: &Runner, me: u32, only_real: i32) -> Value {
    if runner.creature_of(me).is_none() {
        return Value::Int(0);
    }
    let state = field(runner, me, creature_field::IN_COMBAT);
    let real = field(runner, me, COMBAT_STATE_BYTE) & 0xff;
    Value::Int(if state != 0 && only_real != 0 && real != 1 { 0 } else { state as i32 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_cover_adjacent_creatures() {
        assert!(distance2([0.0, 0.0, 0.0], [1.5, 0.0, 0.0]) < MELEE_MAX * MELEE_MAX);
    }

    /// AIActionPhysicalAttacks measures on the ground and compares (max + 0.1)^2 with the
    /// squared distance: a creature 2.65 m away (and a metre higher) is in reach of a 2.6 m
    /// attack, 2.75 m isn't.
    #[test]
    fn reach_is_measured_on_the_ground_with_a_tenth_to_spare() {
        let d2 = flat_distance2([0.0, 0.0, 0.0], [2.65, 0.0, 1.0]);
        assert_eq!(d2, 2.65f32 * 2.65);
        assert!(!out_of_reach(d2, 2.6));
        assert!(out_of_reach(flat_distance2([0.0; 3], [0.0, 2.75, 0.0]), 2.6));
    }

    #[test]
    fn round_end_script_resets_combat_script_timer_to_prevent_double_fire() {
        let mut runner = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let id = 0x70u32;
        let droid = tsl_world::Creature::new(ObjectId(id));
        area.list.push(ObjectId(id));
        area.objects.insert(
            ObjectId(id),
            Thing::Creature(Box::new(crate::area::Creature { data: droid, pathfind: tsl_walkmesh::Walker::new(id, 0.4, 0.4, 1.8) })),
        );
        runner.server.area = Some(area);
        assert_eq!(field(&runner, id, tsl_combat::heads::field::COMBAT_SCRIPT_TIMER), 0);

        let mut record = CombatRecord::default();
        record.scripts.push((ObjectId(id), tsl_combat::round::SCRIPT_ROUND_END));
        apply_record(&mut runner, record, &mut crate::script::Quiet);

        assert_eq!(field(&runner, id, tsl_combat::heads::field::COMBAT_SCRIPT_TIMER), 3000);
    }

    #[test]
    fn stealth_walking_respects_stealth_run_feat_and_combat_activities_break_stealth() {
        let mut runner = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let id = 0x71u32;
        let atton = tsl_world::Creature::new(ObjectId(id));
        area.list.push(ObjectId(id));
        area.objects.insert(
            ObjectId(id),
            Thing::Creature(Box::new(crate::area::Creature { data: atton, pathfind: tsl_walkmesh::Walker::new(id, 0.4, 0.4, 1.8) })),
        );
        runner.server.area = Some(area);
        runner.server.state_mut(id).motion.rates = Some(crate::walk::Rates { walk: 1.75, run: 5.4, mobile: true });

        // Out of stealth: runs at full run speed.
        assert!(!runner.stealth_walking(id));
        assert!(runner.speed(id, true) > 5000.0);

        // In stealth without feat 0xc5 (STEALTH_RUN): forced to walk speed.
        runner.set_stealth_mode(id, true, 0);
        assert!(runner.stealth_walking(id));
        assert!((runner.speed(id, true) - 1750.0).abs() < 1.0, "stealthed without 0xc5 must walk (got {})", runner.speed(id, true));

        // Granting feat 0xc5 (STEALTH_RUN) restores running speed while stealthed.
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
            c.data.stats.rules.feats.push(0xc5);
        }
        assert!(!runner.stealth_walking(id));
        assert!(runner.speed(id, true) > 5000.0);

        // Initiating an attack / hostile cast clears stealth via CombatRecord.activities.
        let mut record = CombatRecord::default();
        record.activities.push((ObjectId(id), 0xf));
        apply_record(&mut runner, record, &mut crate::script::Quiet);
        assert_eq!(runner.server.state(id).unwrap().perception.stealth_mode, 0, "combat activity clear must de-stealth attacker");
        assert_eq!(field(&runner, id, tsl_combat::cast::field::ACTIVITY_1120) & 1, 0);
    }

    #[test]
    fn combat_feedback_and_save_rolls_forward_to_party_calls_without_duplicates() {
        let mut runner = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        let t3 = 0x70u32;
        let droid = 0x220u32;
        runner.server.party.creatures.push(t3);

        // Shield absorption (0x42): damage.rs packs [0x42, absorbed, remaining] and sends to both
        // defender (droid) and attacker (t3). Unpacking strips the leading 0x42 sub-kind so
        // feedback.rs sees ints = [absorbed, remaining] and objects = [droid].
        let shield_msg = tsl_combat::Message::new(0).object(0, droid).int(0, 0x42).int(1, 22).int(2, 28);
        let save_msg = tsl_combat::Message::new(1).int(0, 2).int(1, 0).int(2, 15).int(3, 4).int(4, 3).int(5, 10).int(6, t3);

        let mut record = CombatRecord::default();
        record.sends.push((ObjectId(droid), 0x42, Some(shield_msg.clone())));
        record.sends.push((ObjectId(t3), 0x42, Some(shield_msg.clone())));
        record.sends.push((ObjectId(t3), 0x42, Some(shield_msg)));
        record.broadcasts.push((ObjectId(t3), save_msg.clone()));
        record.broadcasts.push((ObjectId(droid), save_msg));

        apply_record(&mut runner, record, &mut crate::script::Quiet);

        assert_eq!(
            runner.server.party.calls,
            vec![
                crate::party_world::Call::CombatFeedback {
                    message: 0x42,
                    objects: vec![droid],
                    integers: vec![22, 28],
                    floats: Vec::new(),
                },
                crate::party_world::Call::SaveRoll {
                    creature: t3,
                    save: 2,
                    kind: 0,
                    roll: 15,
                    bonus: 4,
                    base: 3,
                    dc: 10,
                },
            ]
        );
    }

    #[test]
    fn destroy_object_is_queued_after_script_death_and_set_is_destroyable_updates_creature() {
        use tsl_nwscript::vm::Value;
        use tsl_world::combat_view::{RecordedData, RecordedEvent};

        let mut runner = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        let id = 0x55u32;
        let mut c = tsl_world::Creature::new(ObjectId(id));
        c.is_destroyable = 1;
        c.scripts[tsl_combat::death::SCRIPT_DEATH as usize] = b"test_death_script".to_vec();
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        area.list.push(ObjectId(id));
        area.objects.insert(ObjectId(id), crate::area::Thing::Creature(Box::new(crate::area::Creature {
            data: c,
            pathfind: tsl_walkmesh::Walker::new(id, 0.35, 0.4, 1.0),
        })));
        runner.server.area = Some(area);
        runner.server.state_mut(id);

        // 1. SetIsDestroyable(FALSE) must update BOTH state.destroyable AND Creature.is_destroyable.
        let _ = runner.engine_call("SetIsDestroyable", &[Value::Int(0), Value::Int(1), Value::Int(1)], id);
        assert_eq!(runner.server.state(id).unwrap().destroyable, (0, 1, 1));
        let cr = runner.creature_of(id).expect("creature exists");
        assert_eq!((cr.data.is_destroyable, cr.data.is_raiseable, cr.data.dead_selectable), (0, 1, 1));

        // 2. apply_record defers DESTROY_OBJECT behind non-destroy events & SCRIPT_DEATH:
        // even if DESTROY_OBJECT was recorded first, any event queued before/during SCRIPT_DEATH
        // must stay ahead of DESTROY_OBJECT in the FIFO event queue for equal timestamps.
        let mut record = CombatRecord::default();
        record.events.push(RecordedEvent {
            days: 0,
            ms: 3000,
            caller: id,
            object: id,
            kind: tsl_events::kind::DESTROY_OBJECT,
            data: RecordedData::Value(0),
        });
        record.events.push(RecordedEvent {
            days: 0,
            ms: 3000,
            caller: id,
            object: id,
            kind: tsl_events::kind::TIMED_EVENT,
            data: RecordedData::Value(1),
        });
        apply_record(&mut runner, record, &mut crate::script::Quiet);
        let kinds: Vec<u32> = runner.server.events.events.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![tsl_events::kind::TIMED_EVENT, tsl_events::kind::DESTROY_OBJECT],
            "DESTROY_OBJECT must be queued after non-destroy events and SCRIPT_DEATH"
        );
    }

    #[test]
    fn bashing_a_locked_placeable_queues_damages_and_schedules_death_destroy() {
        let mut runner = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        runner.server.rules.rule_tables = Some(tsl_world::tables::RuleTables::load(|_| None));
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let pc = 0x70u32;
        let chest = 0x9bu32;

        let mut droid = tsl_world::Creature::new(ObjectId(pc));
        droid.object.area = ObjectId(1);
        droid.party_member = 1;
        droid.object.max_hp = 30;
        droid.object.current_hp = 30;
        droid.effect_fields.ai_state = 0x84;
        area.list.push(ObjectId(pc));
        area.objects.insert(
            ObjectId(pc),
            Thing::Creature(Box::new(crate::area::Creature { data: droid, pathfind: tsl_walkmesh::Walker::new(pc, 0.4, 0.4, 1.4) })),
        );

        let mut plc = tsl_world::Placeable::new(ObjectId(chest));
        plc.object.area = ObjectId(1);
        plc.object.tag = b"fl_spikes".to_vec();
        plc.object.max_hp = 15;
        plc.object.current_hp = 15;
        plc.object.animation = 0x275c;
        plc.locked = 1;
        plc.useable = 1;
        plc.has_inventory = 1;
        plc.hardness = 5;
        area.list.push(ObjectId(chest));
        area.objects.insert(ObjectId(chest), Thing::Placeable(Box::new(plc)));
        runner.server.area = Some(area);
        runner.server.party.creatures.push(pc);
        runner.server.party.client_slots.push(pc);
        runner.server.state_mut(pc);

        // 1. AddAttackAction must accept the locked placeable target and queue an attack round action.
        add_attack_actions_queued(&mut runner, pc, chest, 0, 0, 0);
        let round_targets: Vec<u32> = runner.creature_of(pc).unwrap().data.combat_round.actions.iter().map(|a| a.target).collect();
        assert_eq!(round_targets, vec![chest], "AddAttackAction must queue an attack against a locked placeable");

        // 2. Applying instant lethal damage to an inventory container (locker/cylinder) must clamp
        // HP to 0 (empty health bar), unlock & swing it open (`open = 1`, `animation = 0x275b`),
        // set plot = 1, fire OnDeath, and NOT schedule DESTROY_OBJECT so it stays in place!
        let mut dmg = GameEffect::new(99, 1);
        dmg.kind = tsl_combat::deliver::EFFECT_DAMAGE;
        dmg.creator = pc;
        dmg.count = 22;
        let mut ints = vec![-1i32; 22];
        ints[14] = 20; // TOTAL
        ints[0x10] = 0; // DELAY
        ints[0x11] = 0x4007; // PHYSICAL
        ints[0x13] = 1; // WORKED_OUT
        ints[0x14] = 0; // SHIELD_FLAG
        ints[0x15] = 0; // NO_MESSAGE
        dmg.ints = Some(ints);
        apply_effect_event(&mut runner, pc, chest, dmg, &mut crate::script::Quiet);
        let Thing::Placeable(after) = runner.thing(chest).expect("bashed locker must stay in the area") else {
            panic!("expected placeable");
        };
        assert_eq!(after.object.current_hp as i32, 0, "bashed locker HP must clamp to 0 for an empty health bar");
        assert_eq!(after.locked, 0, "bashed locker must unlock");
        assert_eq!(after.open, 1, "bashed locker must swing open");
        assert_eq!(after.object.animation, 0x275b, "bashed locker must transition to open animation 0x275b");
        assert_eq!(after.object.plot, 1, "bashed open locker sets plot=1 so it cannot be bashed repeatedly");
        let events: Vec<(u32, u32)> = runner.server.events.events.iter().filter(|e| e.object == chest).map(|e| (e.kind, e.time)).collect();
        assert!(events.iter().any(|&(k, _)| k == tsl_events::kind::SIGNAL_EVENT), "OnDamaged/OnDeath signal events must be queued: {events:?}");
        assert!(!events.iter().any(|&(k, _)| k == tsl_events::kind::DESTROY_OBJECT), "bashed container locker must NOT schedule DESTROY_OBJECT: {events:?}");
    }

    #[test]
    fn apply_redeemed_damage_respects_min_one_hp_plot_and_fires_on_damaged() {
        let mut runner = crate::script::Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions {
                functions: Vec::new(),
                constants: Vec::new(),
                engine_types: Vec::new(),
            },
        );
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let pc = 0x8000_1001u32;
        let boss = 0x8000_1002u32;

        let mut pc_c = tsl_world::Creature::new(ObjectId(pc));
        pc_c.object.area = ObjectId(1);
        pc_c.object.max_hp = 100;
        pc_c.object.current_hp = 100;
        pc_c.party_member = 1;
        pc_c.stats.faction = 2;
        area.list.push(ObjectId(pc));
        area.objects.insert(
            ObjectId(pc),
            Thing::Creature(Box::new(crate::area::Creature {
                data: pc_c,
                pathfind: tsl_walkmesh::Walker::new(pc, 0.4, 0.4, 1.4),
            })),
        );

        let mut boss_c = tsl_world::Creature::new(ObjectId(boss));
        boss_c.object.area = ObjectId(1);
        boss_c.object.tag = b"DarthSion".to_vec();
        boss_c.object.max_hp = 120;
        boss_c.object.current_hp = 120;
        boss_c.object.min_one_hp = 1;
        boss_c.stats.faction = 1;
        boss_c.scripts[SCRIPT_DAMAGED] = b"k_def_damage01".to_vec();
        area.list.push(ObjectId(boss));
        area.objects.insert(
            ObjectId(boss),
            Thing::Creature(Box::new(crate::area::Creature {
                data: boss_c,
                pathfind: tsl_walkmesh::Walker::new(boss, 0.4, 0.4, 1.4),
            })),
        );

        runner.server.area = Some(area);
        runner.server.party.creatures.push(pc);
        runner.server.party.client_slots.push(pc);
        runner.server.state_mut(pc);
        runner.server.state_mut(boss);

        // 1. Massive Redeemed damage against a `min_one_hp = 1` boss clamps at 1 HP and sets LAST_DAMAGER!
        let (before, after) = apply_redeemed_damage(&mut runner, pc, boss, 500);
        assert_eq!(before, 120);
        assert_eq!(after, 1, "Min1HP boss must clamp at exactly 1 HP under apply_redeemed_damage");
        assert_eq!(
            runner.creature_of(boss).unwrap().data.current_hit_points_read,
            1,
            "current_hit_points_read must mirror clamped 1 HP"
        );
        let last_dmg_actor = runner
            .creature_of(boss)
            .unwrap()
            .data
            .combat_round
            .creature_fields
            .iter()
            .find(|f| f.0 == LAST_DAMAGER.0)
            .map(|f| f.1);
        assert_eq!(last_dmg_actor, Some(pc), "LAST_DAMAGER must be recorded as the attacking PC");

        // 2. Plot-flagged creature takes 0 HP loss under apply_redeemed_damage!
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(boss))) {
            c.data.object.min_one_hp = 0;
            c.data.object.plot = 1;
            c.data.object.current_hp = 80;
        }
        let (pb, pa) = apply_redeemed_damage(&mut runner, pc, boss, 500);
        assert_eq!((pb, pa), (80, 80), "Plot-flagged creature must take 0 HP loss");
    }

    #[test]
    fn companion_combat_against_dead_or_surrendered_target_halts_when_dialog_starts() {
        let mut runner = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        runner.server.rules.rule_tables = Some(tsl_world::tables::RuleTables::load(|_| None));
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = crate::area::Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        let companion = 0x8000_2001u32;
        let batu = 0x8000_2002u32;

        let mut comp_c = tsl_world::Creature::new(ObjectId(companion));
        comp_c.object.area = ObjectId(1);
        comp_c.object.max_hp = 80;
        comp_c.object.current_hp = 80;
        comp_c.party_member = 1;
        comp_c.stats.faction = 2;
        comp_c.combat_round.set(0xa84, 4, 1);
        comp_c.combat_round.actions.push_back(tsl_world::round::RoundAction {
            target: batu,
            ..Default::default()
        });
        area.list.push(ObjectId(companion));
        area.objects.insert(
            ObjectId(companion),
            Thing::Creature(Box::new(crate::area::Creature {
                data: comp_c,
                pathfind: tsl_walkmesh::Walker::new(companion, 0.4, 0.4, 1.4),
            })),
        );

        let mut batu_c = tsl_world::Creature::new(ObjectId(batu));
        batu_c.object.area = ObjectId(1);
        batu_c.object.max_hp = 60;
        batu_c.object.current_hp = 0; // defeated / dead before post-fight cutscene
        batu_c.effect_fields.ai_state = 0;
        batu_c.stats.faction = 1;
        area.list.push(ObjectId(batu));
        area.objects.insert(
            ObjectId(batu),
            Thing::Creature(Box::new(crate::area::Creature {
                data: batu_c,
                pathfind: tsl_walkmesh::Walker::new(batu, 0.4, 0.4, 1.4),
            })),
        );

        runner.server.area = Some(area);
        runner.server.party.creatures.push(companion);
        runner.server.party.client_slots.push(companion);
        runner.queue_mut(companion).add_to_front(kind::COMBAT, GROUP_NEW, vec![Param::Int(1)]);
        set_field(&mut runner, companion, creature_field::IN_COMBAT, 1);

        // Entering a dialogue/cutscene (0 -> 1) must immediately halt the companion's stale attack!
        crate::dialogue::set_gui_state(&mut runner, 1, "test Batu Rem dialog".into());
        assert!(!in_combat(&runner, companion), "companion IN_COMBAT must clear on dialog start");
        assert!(
            runner.creature_of(companion).unwrap().data.combat_round.actions.is_empty(),
            "stale combat_round action targeting dead Batu Rem must be cleared"
        );
        assert!(
            !runner.server.state(companion).unwrap().actions.has(kind::COMBAT),
            "stale COMBAT queue action must be cleared on dialog start"
        );
    }
}
