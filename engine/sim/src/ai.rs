//! The creature AI in the simulation. The decision is k_ai_master's (the script
//! host runs it); the engine code it and the combat round lean on is tsl-ai's. Here:
//! - what a searcher's target search needs that tsl-world doesn't hold (`AiSenses`: the area's list
//!   its visible list, the personal spaces, a line of sight over the area's walkmesh) and the
//!   reputations both ways between it and every listed object, for the combat view
//!   (`combat::with_view_for`);
//! - live Classic-mode Consular / `Jedi Support` (`AISTATE = 13 / 0x0d`) combat-round dispatch
//!   via [`try_jedi_support_combat_round`], calling `tsl_ai::jedi_support::choose_jedi_support_action`
//!   over a live `RulesView` when `!server.classic_vanilla_only`.

use std::collections::HashMap;

use tsl_ai::jedi_support::{
    BuffFamily, ClassicAllyHealth, ClassicHostileTarget, ClassicSupportAction,
    ClassicSupportConfig, ClassicSupportContext, DEFAULT_CASTER_MAX_RANGE_M,
    NPC_AISTYLE_PARTY_SUPPORT, choose_jedi_support_action, spell_id,
};
use tsl_ai::target::ai_state as reputation_band;
use tsl_nwscript::commands::actions::kind as action_kind;
use tsl_nwscript::commands::globals::Kind as LocalKind;
use tsl_nwscript::commands::{INVALID, locals};
use tsl_nwscript::vm::Value;
use tsl_rules::effect_state::{TYPE_ENTANGLE, TYPE_KNOCKDOWN, TYPE_SET_STATE, TYPE_STATE};
use tsl_rules::game_effect::{DURATION_BITS, DURATION_TEMPORARY};
use tsl_world::ObjectId;
use tsl_world::ai_view::{AiSenses, LineOfSight, repository_casts_of};
use tsl_world::rules_view::RulesView;

use crate::area::Thing;
use crate::events::{ScriptEvent, script_event};
use crate::script::Runner;

/// Retail KOTOR II `k_ai_master` combat-round & determination event IDs (`k_inc_switch.nss`).
const KOTOR_DEFAULT_EVENT_ON_COMBAT_ROUND_END: i32 = 1003;
const KOTOR_HENCH_EVENT_ON_PERCEPTION: i32 = 2002;
const KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END: i32 = 2003;
const KOTOR_HENCH_EVENT_ON_ATTACKED: i32 = 2005;
const KOTOR_AI_DETERMINE_COMBAT_ROUND_SELF: i32 = 3001;
const KOTOR_AI_DETERMINE_COMBAT_ROUND_PC: i32 = 3002;
const KOTOR_AI_DETERMINE_COMBAT_ROUND_LEADER: i32 = 3003;

/// Retail `k_inc_generic.nss` local boolean flags on creatures.
const SW_FLAG_EVENT_ON_COMBAT_ROUND_END: i32 = 25;
const SW_FLAG_SPECTATOR_STATE: i32 = 86;
const SW_FLAG_AI_OFF: i32 = 87;

/// Retail `racialtypes.2da` Droid race ID (`RACIAL_TYPE_DROID = 5`).
const RACIAL_TYPE_DROID: u16 = 5;

/// Retail `CSWSCreature` Force immunity effect type (`engine/combat/src/cast.rs:30`).
const EFFECT_FORCE_IMMUNITY: u16 = 50;

/// Maximum vertical elevation delta (meters) allowed for targeting allies and hostiles
/// so multi-deck catwalk companions never target or cast through steel decking.
const MAX_CLASSIC_VERTICAL_DELTA_M: f32 = 4.5;

/// Maximum 2D distance (meters) at which a non-solo companion will adopt the party leader's
/// active attack target when the companion cannot directly see that target yet.
const MAX_LEADER_TARGET_ADOPT_RANGE_M: f32 = 25.0;

/// The AI can be switched off (TSL_SIM_NO_AI set): the round's search finds no target, as
/// before tsl-ai.
pub fn enabled() -> bool {
    std::env::var_os("TSL_SIM_NO_AI").is_none()
}

/// The searcher's senses, with no line of sight yet (`rooms_line_of_sight` borrows the area's
/// walkmesh beside the view's creatures).
pub fn senses_for(runner: &Runner, searcher: u32) -> Option<AiSenses<'static>> {
    let area = runner.server.area.as_ref()?;
    let list: Vec<u32> = area.list.iter().map(|o| o.0).collect();
    let mut objects = HashMap::new();
    let mut personal_spaces = HashMap::new();
    for &id in &list {
        match area.get(ObjectId(id)) {
            Some(Thing::Creature(c)) => {
                personal_spaces.insert(id, c.pathfind.personal_space);
            }
            Some(t) => {
                objects.insert(id, t.object().position.map(f32::from_bits));
            }
            None => {}
        }
    }
    let seen = runner.server.state(searcher).map(|s| s.perception.visible.iter().filter(|e| e.seen()).map(|e| e.id).collect()).unwrap_or_default();
    Some(AiSenses { searcher, list, objects, seen, personal_spaces, line_of_sight: Box::new(|_, _| None) })
}

/// CSWSObject::GetReputation both ways between the searcher and every object of the area's
/// list, as (of, toward, value) for `RulesView::reputations`.
pub fn reputations_for(runner: &Runner, searcher: u32) -> Vec<(u32, u32, i32)> {
    let Some(area) = runner.server.area.as_ref() else { return Vec::new() };
    let mut out = Vec::with_capacity(area.list.len() * 2);
    for o in &area.list {
        // runner.reputation(target, source): how the target regards the source, stored as
        // (source, target, r) - RulesView::reputations' order.
        if let Some(r) = runner.reputation(o.0, searcher) {
            out.push((searcher, o.0, r));
        }
        if let Some(r) = runner.reputation(searcher, o.0) {
            out.push((o.0, searcher, r));
        }
    }
    out
}

/// The line of sight the search draws, over the area's rooms (tsl-walkmesh's
/// ClearLineOfSight). The doors and placeables in the way aren't tested here: the view holds
/// the area's objects while the search runs (perception.rs's `line_of_sight` tests them).
pub fn rooms_line_of_sight(rooms: &tsl_walkmesh::Area) -> LineOfSight<'_> {
    Box::new(move |from, to| tsl_walkmesh::clear_line_of_sight(rooms, from, to, true, None).ok().map(|(clear, _)| clear))
}

// ============================================================================
// Classic Consular / Jedi Support AI (AISTATE = 13 / 0x0d) Live Combat Hook
// ============================================================================

#[inline]
fn pos_is_finite(p: [f32; 3]) -> bool {
    p[0].is_finite() && p[1].is_finite() && p[2].is_finite()
}

#[inline]
fn dist_2d(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    (dx * dx + dy * dy).sqrt()
}

#[inline]
fn local_bool(runner: &Runner, id: u32, index: i32) -> bool {
    runner
        .server
        .state(id)
        .is_some_and(|s| locals::value(&s.locals, index, LocalKind::Boolean) != 0)
}

#[inline]
fn is_party_member(runner: &Runner, id: u32) -> bool {
    runner.server.party.creatures.contains(&id)
        || runner.creature_of(id).is_some_and(|c| c.data.party_member != 0)
}

#[inline]
fn is_hostile_pair(runner: &Runner, observer_id: u32, other_id: u32) -> bool {
    if observer_id == other_id {
        return false;
    }
    let rep = runner
        .reputation(other_id, observer_id)
        .or_else(|| runner.reputation(observer_id, other_id));
    reputation_band(rep) == 2
}

#[inline]
fn creature_is_live_hostile(runner: &Runner, caster_id: u32, caster_pos: [f32; 3], cand_id: u32) -> bool {
    if cand_id == INVALID || cand_id == caster_id || is_party_member(runner, cand_id) {
        return false;
    }
    let Some(c) = runner.creature_of(cand_id) else {
        return false;
    };
    let hp = c.data.object.current_hit_points() as i32;
    if hp <= 0 || c.data.effect_fields.ai_state == 0 {
        return false;
    }
    let pos = c.data.object.position();
    if !pos_is_finite(pos) || (pos[2] - caster_pos[2]).abs() > MAX_CLASSIC_VERTICAL_DELTA_M {
        return false;
    }
    if crate::phase_a::is_unarmed_circuit_fighter(runner, cand_id) {
        return false;
    }
    is_hostile_pair(runner, caster_id, cand_id)
}

fn creature_has_force_immunity(c: &tsl_world::Creature) -> bool {
    c.effects
        .iter()
        .any(|e| e.data.kind == EFFECT_FORCE_IMMUNITY && e.int(0) == -1)
}

fn creature_is_crowd_controlled(c: &tsl_world::Creature) -> bool {
    if c.effect_fields.held != 0 {
        return true;
    }
    c.effects.iter().any(|e| {
        matches!(
            e.data.kind,
            TYPE_SET_STATE | TYPE_STATE | TYPE_KNOCKDOWN | TYPE_ENTANGLE
        )
    })
}

fn creature_is_debuffed(c: &tsl_world::Creature) -> bool {
    c.effects.iter().any(|e| {
        matches!(
            e.data.spell,
            spell_id::SLOW
                | spell_id::AFFLICTION
                | spell_id::PLAGUE
                | spell_id::FORCE_SCREAM
                | spell_id::IMPROVED_FORCE_SCREAM
                | spell_id::MASTER_FORCE_SCREAM
        )
    })
}

fn creature_has_force_buffs(c: &tsl_world::Creature) -> bool {
    c.effects
        .iter()
        .any(|e| !BuffFamily::covered_by_spell(e.data.spell).is_empty())
}

fn collect_active_buff_timers(
    runner: &Runner,
    caster_id: u32,
    leader_id: u32,
) -> HashMap<BuffFamily, f32> {
    let mut timers: HashMap<BuffFamily, f32> = HashMap::new();
    let now = runner.now();
    let day_ms = f64::from(runner.server.clock.day_ms.max(1));

    let mut scan = |creature_id: u32, party_wide_only: bool| {
        let Some(c) = runner.creature_of(creature_id) else {
            return;
        };
        for eff in &c.data.effects {
            let families = BuffFamily::covered_by_spell(eff.data.spell);
            if families.is_empty() {
                continue;
            }
            let is_temp = (eff.data.subtype & DURATION_BITS) == DURATION_TEMPORARY;
            let rem_s = if is_temp && (eff.data.expiry[0] != 0 || eff.data.expiry[1] != 0) {
                let expiry = (eff.data.expiry[0], eff.data.expiry[1]);
                match runner.server.clock.subtract(expiry, now) {
                    Some((days, ms)) => {
                        let total_ms = f64::from(days) * day_ms + f64::from(ms);
                        (total_ms / 1000.0) as f32
                    }
                    None => 0.0,
                }
            } else {
                // Permanent / undated active effect: let `choose_jedi_support_action` read it as
                // fresh via `World::effect_spell`, or record fresh duration for leader-shared buffs.
                if party_wide_only { 30.0 } else { continue }
            };
            for &fam in families {
                if party_wide_only
                    && !matches!(
                        fam,
                        BuffFamily::Valor
                            | BuffFamily::BattleMeditation
                            | BuffFamily::EnergyResistance
                            | BuffFamily::InspireFollowers
                    )
                {
                    continue;
                }
                timers
                    .entry(fam)
                    .and_modify(|cur| {
                        if rem_s > *cur {
                            *cur = rem_s;
                        }
                    })
                    .or_insert(rem_s);
            }
        }
    };

    scan(caster_id, false);
    if leader_id != INVALID && leader_id != caster_id {
        scan(leader_id, true);
    }
    timers
}

fn compute_ally_max_hp(
    tables: &tsl_world::tables::RuleTables,
    creatures: &[&tsl_world::Creature],
    view: &RulesView<'_>,
    base_server: &tsl_world::rules_view::RulesServer,
    c: &tsl_world::Creature,
    hp: i32,
) -> i32 {
    let raw_max_hp = c.object.max_hp as i32 + c.object.bonus_hp as i32;
    let virtual_hp = if c.stats.is_pc == 1
        && c.object.max_hp == 0
        && !c.stats.rules.level_stats.is_empty()
        && base_server.played_npc != -1
    {
        let mut pc_server = base_server.clone();
        pc_server.played_npc = -1;
        let pc_view = RulesView::new(tables, creatures.to_vec(), pc_server);
        tsl_rules::creature::max_hit_points_virtual(&pc_view, c.object.id, true)
    } else {
        tsl_rules::creature::max_hit_points_virtual(view, c.object.id, true)
    };
    virtual_hp
        .map(|m| i32::from(m) + c.object.bonus_hp as i32)
        .unwrap_or(raw_max_hp)
        .max(hp)
        .max(1)
}

#[allow(clippy::too_many_arguments)]
fn collect_jedi_support_allies(
    runner: &Runner,
    tables: &tsl_world::tables::RuleTables,
    creatures: &[&tsl_world::Creature],
    view: &RulesView<'_>,
    base_server: &tsl_world::rules_view::RulesServer,
    caster_id: u32,
    caster_pos: [f32; 3],
    leader_id: u32,
    max_range_m: f32,
) -> Vec<ClassicAllyHealth> {
    let mut ids: Vec<u32> = if runner.server.party.client_ready
        && !runner.server.party.client_slots.is_empty()
    {
        runner.server.party.client_slots.clone()
    } else {
        runner.server.party.creatures.clone()
    };
    if !ids.contains(&caster_id) {
        ids.push(caster_id);
    }
    ids.sort_unstable();
    ids.dedup();

    let mut allies = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(c) = runner.creature_of(id) else {
            continue;
        };
        let pos = c.data.object.position();
        if id != caster_id {
            if !pos_is_finite(pos)
                || dist_2d(caster_pos, pos) > max_range_m
                || (pos[2] - caster_pos[2]).abs() > MAX_CLASSIC_VERTICAL_DELTA_M
            {
                continue;
            }
        }
        let hp = c.data.object.current_hit_points() as i32;
        let max_hp = compute_ally_max_hp(tables, creatures, view, base_server, &c.data, hp);
        allies.push(ClassicAllyHealth {
            object_id: id,
            hp,
            max_hp,
            is_leader: id == leader_id,
            conscious: hp > 0,
        });
    }
    allies
}

fn find_jedi_support_hostile_target(
    runner: &Runner,
    caster_id: u32,
    caster_pos: [f32; 3],
    leader_id: u32,
    solo: bool,
) -> Option<ClassicHostileTarget> {
    let area = runner.server.area.as_ref()?;
    let caster_in_combat = crate::combat::in_combat(runner, caster_id);

    // 1. When not in Solo Mode, prefer the party leader's active hostile target (focus-fire
    //    parity with retail), capped to local combat proximity (<= 25 m 2D or directly seen;
    //    vertical delta <= 4.5 m enforced by `creature_is_live_hostile`) so parked/distant
    //    companions never snatch invisible cross-module targets behind walls.
    let mut chosen_id: Option<u32> = None;
    if !solo && leader_id != INVALID {
        let leader_target = crate::combat::field(
            runner,
            leader_id,
            tsl_combat::creature_field::ATTACK_TARGET,
        );
        if creature_is_live_hostile(runner, caster_id, caster_pos, leader_target)
            && let Some(lt) = runner.creature_of(leader_target)
        {
            let lt_dist = dist_2d(caster_pos, lt.data.object.position());
            let lt_seen = runner.server.state(caster_id).is_some_and(|s| {
                s.perception
                    .visible
                    .iter()
                    .any(|e| e.id == leader_target && e.seen())
            });
            if lt_dist <= MAX_LEADER_TARGET_ADOPT_RANGE_M || lt_seen {
                chosen_id = Some(leader_target);
            }
        }
    }

    // 2. Otherwise prefer the caster's own attack target or last hostile attacker.
    if chosen_id.is_none() {
        for field_key in [
            tsl_combat::creature_field::ATTACK_TARGET,
            crate::combat::LAST_ATTACKER,
        ] {
            let cand = crate::combat::field(runner, caster_id, field_key);
            if creature_is_live_hostile(runner, caster_id, caster_pos, cand) {
                chosen_id = Some(cand);
                break;
            }
        }
    }

    // 3. Otherwise pick the nearest live hostile creature seen by the caster (or within 20 m
    //    when already engaged in combat so stale perception lists never blind the Consular).
    if chosen_id.is_none() {
        let mut best: Option<(u32, f32)> = None;
        for &oid in &area.list {
            let id = oid.0;
            if !creature_is_live_hostile(runner, caster_id, caster_pos, id) {
                continue;
            }
            let Some(c) = runner.creature_of(id) else {
                continue;
            };
            let pos = c.data.object.position();
            let d = dist_2d(caster_pos, pos);
            let seen = runner.server.state(caster_id).is_some_and(|s| {
                s.perception
                    .visible
                    .iter()
                    .any(|e| e.id == id && e.seen())
            });
            if !seen && !(caster_in_combat && d <= 20.0) {
                continue;
            }
            if best.is_none_or(|(best_id, best_d)| {
                d.total_cmp(&best_d).then_with(|| id.cmp(&best_id)).is_lt()
            }) {
                best = Some((id, d));
            }
        }
        chosen_id = best.map(|(id, _)| id);
    }

    let target_id = chosen_id?;
    let target = &runner.creature_of(target_id)?.data;
    let target_pos = target.object.position();
    let distance_m = dist_2d(caster_pos, target_pos);

    let mut nearby = 0u8;
    for &oid in &area.list {
        let id = oid.0;
        if !creature_is_live_hostile(runner, caster_id, caster_pos, id) {
            continue;
        }
        if let Some(other) = runner.creature_of(id)
            && dist_2d(target_pos, other.data.object.position()) <= 6.0
        {
            nearby = nearby.saturating_add(1);
        }
    }

    Some(ClassicHostileTarget {
        object_id: target_id,
        distance_m,
        is_droid: target.stats.race == RACIAL_TYPE_DROID,
        force_immune: creature_has_force_immunity(target),
        crowd_controlled: creature_is_crowd_controlled(target),
        debuffed: creature_is_debuffed(target),
        has_force_buffs: creature_has_force_buffs(target),
        nearby_hostile_count: nearby.max(1),
    })
}

fn clear_ai_combat_round_actions(runner: &mut Runner, caster_id: u32) {
    if let Some(area) = runner.server.area.as_mut()
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(caster_id))
    {
        c.data.combat_round.actions.retain(|a| a.param_84 != 0);
    }
}

fn signal_combat_round_end_user_defined(runner: &mut Runner, caster_id: u32, event_var: i32) {
    if matches!(
        event_var,
        KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END | KOTOR_DEFAULT_EVENT_ON_COMBAT_ROUND_END
    ) && local_bool(runner, caster_id, SW_FLAG_EVENT_ON_COMBAT_ROUND_END)
    {
        let ev = ScriptEvent {
            integers: vec![KOTOR_DEFAULT_EVENT_ON_COMBAT_ROUND_END],
            ..ScriptEvent::new(script_event::USER_DEFINED)
        };
        runner.signal(caster_id, caster_id, ev);
    }
}

/// Live Classic-mode `Jedi Support` (`AISTATE = 13 / 0x0d`) combat-round hook called from
/// `Host::execute_script` when `k_ai_master` is invoked on a party companion.
///
/// Returns `true` when the upgraded Consular AI handled this combat round (queuing a Force cast,
/// mid-range stand-off reposition, or clean weapon fallback), and `false` to defer untouched to
/// vanilla `k_ai_master` (including `classic_vanilla_only == true`, non-`13` styles `9/11/12`,
/// non-Force companions on `13`, out-of-combat cleanup, and disabled AI).
pub fn try_jedi_support_combat_round(
    runner: &mut Runner,
    caster_id: u32,
    event_var: i32,
) -> bool {
    if runner.server.classic_vanilla_only || !enabled() {
        return false;
    }
    if !matches!(
        event_var,
        KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
            | KOTOR_DEFAULT_EVENT_ON_COMBAT_ROUND_END
            | KOTOR_HENCH_EVENT_ON_PERCEPTION
            | KOTOR_HENCH_EVENT_ON_ATTACKED
            | KOTOR_AI_DETERMINE_COMBAT_ROUND_SELF
            | KOTOR_AI_DETERMINE_COMBAT_ROUND_PC
            | KOTOR_AI_DETERMINE_COMBAT_ROUND_LEADER
    ) {
        return false;
    }
    if crate::dialogue::running(runner).is_some()
        || crate::phase_a::is_unarmed_ring_bout(runner)
        || runner.server.area_header.restrict_mode != 0
    {
        return false;
    }
    if caster_id == INVALID || !is_party_member(runner, caster_id) || !runner.commandable(caster_id) {
        return false;
    }
    let leader_id = runner.server.party.controlled_creature();
    if caster_id == leader_id {
        return false;
    }
    if local_bool(runner, caster_id, SW_FLAG_AI_OFF)
        || local_bool(runner, caster_id, SW_FLAG_SPECTATOR_STATE)
    {
        return false;
    }

    let (caster_pos, caster_ai_style) = {
        let Some(c) = runner.creature_of(caster_id) else {
            return false;
        };
        if c.data.stats.ai_state != NPC_AISTYLE_PARTY_SUPPORT
            || c.data.stats.race == RACIAL_TYPE_DROID
            || (c.data.object.current_hit_points() as i32) <= 0
            || c.data.effect_fields.ai_state == 0
            || c.data.effect_fields.held != 0
            || c.data.combat_round.actions.iter().any(|a| a.param_84 != 0)
        {
            return false;
        }
        let pos = c.data.object.position();
        if !pos_is_finite(pos) {
            return false;
        }
        (pos, c.data.stats.ai_state)
    };

    // Do not interrupt an in-progress Force cast mid-conjure.
    if runner
        .server
        .state(caster_id)
        .is_some_and(|s| s.actions.running == action_kind::CAST_SPELL as u16)
    {
        signal_combat_round_end_user_defined(runner, caster_id, event_var);
        return true;
    }

    // Match retail case 2002 (`ON_PERCEPTION`) and 2005 (`ON_ATTACKED`): only react if not
    // already fighting/targeting, and on perception only when unstealthed and newly seeing a live
    // hostile creature so the Consular opens with buffs/powers instead of a melee rush on sight.
    if matches!(
        event_var,
        KOTOR_HENCH_EVENT_ON_PERCEPTION | KOTOR_HENCH_EVENT_ON_ATTACKED
    ) {
        let already_engaged = crate::combat::in_combat(runner, caster_id)
            || runner.server.state(caster_id).is_some_and(|s| {
                s.actions.has(action_kind::ATTACK) || s.actions.has(action_kind::CAST_SPELL)
            });
        if already_engaged {
            return false;
        }
        if event_var == KOTOR_HENCH_EVENT_ON_PERCEPTION {
            let saw_hostile = runner.server.state(caster_id).is_some_and(|s| {
                s.perception.stealth_mode == 0
                    && s.perception.records.seen != 0
                    && creature_is_live_hostile(
                        runner,
                        caster_id,
                        caster_pos,
                        s.perception.records.perceived,
                    )
            });
            if !saw_hostile {
                return false;
            }
        }
    }

    // Match retail `GN_RunJediSupportAIRoutine`: if not in solo mode and the leader is bashing a
    // door or placeable (no hostile creatures engaged), do not burn buffs on crate-bashing.
    let solo = runner.server.party.table.as_ref().is_some_and(|t| t.solo_mode);
    if !solo && leader_id != INVALID {
        let leader_target = crate::combat::field(
            runner,
            leader_id,
            tsl_combat::creature_field::ATTACK_TARGET,
        );
        if matches!(
            runner.thing(leader_target),
            Some(Thing::Door(_) | Thing::Placeable(_))
        ) {
            return false;
        }
    }

    let config = ClassicSupportConfig::default();
    let Some(target) =
        find_jedi_support_hostile_target(runner, caster_id, caster_pos, leader_id, solo)
    else {
        // No live hostile target -> let vanilla k_ai_master run CancelCombat + ActionFollowLeader.
        return false;
    };
    let active_buff_remaining_s = collect_active_buff_timers(runner, caster_id, leader_id);

    let decision = {
        let Some(tables) = runner.server.rules.rule_tables.as_ref() else {
            return false;
        };
        let Some(area) = runner.server.area.as_ref() else {
            return false;
        };
        let creatures: Vec<&tsl_world::Creature> = area
            .objects
            .values()
            .filter_map(|t| match t {
                Thing::Creature(c) => Some(&c.data),
                _ => None,
            })
            .collect();
        let mut server = crate::creature_stats::rules_server(runner);
        server.party_item_casts = repository_casts_of(&runner.server.party.items, tables);
        let base_server = server.clone();
        let view = RulesView::new(tables, creatures.clone(), server);
        let allies = collect_jedi_support_allies(
            runner,
            tables,
            &creatures,
            &view,
            &base_server,
            caster_id,
            caster_pos,
            leader_id,
            DEFAULT_CASTER_MAX_RANGE_M,
        );
        let ctx = ClassicSupportContext {
            ai_style: caster_ai_style,
            allies,
            target: Some(target),
            active_buff_remaining_s,
            config,
        };
        match choose_jedi_support_action(&view, ObjectId(caster_id), &ctx) {
            Ok(action) => action,
            Err(_) => return false,
        }
    };

    match decision {
        ClassicSupportAction::CastForcePower {
            spell_id,
            target_id,
            class_slot,
            ..
        } => {
            let pos = runner
                .thing(target_id)
                .map_or(caster_pos, |t| t.object().position());
            let args = [
                spell_id as u32,
                u32::from(class_slot),
                0,
                0xff,
                0,
                pos[0].to_bits(),
                pos[1].to_bits(),
                pos[2].to_bits(),
                target_id,
                0,
                0,
                0,
                0,
                0,
                0,
                u32::MAX,
                0xff,
                0,
            ];
            let saved_nodes = runner.server.state(caster_id).map(|s| s.actions.nodes.clone());
            let saved_round_actions = runner
                .creature_of(caster_id)
                .map(|c| c.data.combat_round.actions.clone());
            let saved_second_target = crate::combat::field(
                runner,
                caster_id,
                tsl_combat::creature_field::SECOND_TARGET,
            );
            runner.clear_all_actions(caster_id, true);
            clear_ai_combat_round_actions(runner, caster_id);
            crate::combat::set_field(
                runner,
                caster_id,
                tsl_combat::creature_field::SECOND_TARGET,
                INVALID,
            );
            let queued = crate::cast::add_cast_spell_actions(runner, caster_id, &args);
            if queued == 0 {
                if let Some(nodes) = saved_nodes {
                    runner.queue_mut(caster_id).nodes = nodes;
                }
                if let Some(actions) = saved_round_actions
                    && let Some(area) = runner.server.area.as_mut()
                    && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(caster_id))
                {
                    c.data.combat_round.actions = actions;
                }
                crate::combat::set_field(
                    runner,
                    caster_id,
                    tsl_combat::creature_field::SECOND_TARGET,
                    saved_second_target,
                );
                return false;
            }
            crate::listen::speak(
                runner,
                caster_id,
                b"GEN_I_WAS_ATTACKED",
                crate::listen::volume::SILENT_TALK,
            );
            signal_combat_round_end_user_defined(runner, caster_id, event_var);
            true
        }
        ClassicSupportAction::RepositionToMidRange {
            target_id,
            desired_distance_m,
        } => {
            if runner.thing(target_id).is_none() {
                return false;
            }
            let stand_off = if desired_distance_m.is_finite() && desired_distance_m > 1.0 {
                desired_distance_m
            } else {
                config.ideal_standoff_m
            };
            crate::listen::speak(
                runner,
                caster_id,
                b"GEN_I_WAS_ATTACKED",
                crate::listen::volume::SILENT_TALK,
            );
            runner.clear_all_actions(caster_id, true);
            clear_ai_combat_round_actions(runner, caster_id);
            // Use `ActionMoveToObject` with `stand_off` range so pathfinding walks cleanly along
            // the live area walkmesh toward the target and stops at mid-range (~10.5 m) without
            // ever projecting an unvalidated off-walkmesh point inside walls or pits.
            let _ = runner.action_call(
                caster_id,
                "ActionMoveToObject",
                &[
                    Value::Object(target_id),
                    Value::Int(1),
                    Value::Float(stand_off),
                ],
                None,
            );
            signal_combat_round_end_user_defined(runner, caster_id, event_var);
            true
        }
        ClassicSupportAction::FallbackWeaponAttack { target_id } => {
            crate::listen::speak(
                runner,
                caster_id,
                b"GEN_I_WAS_ATTACKED",
                crate::listen::volume::SILENT_TALK,
            );
            runner.clear_all_actions(caster_id, true);
            clear_ai_combat_round_actions(runner, caster_id);
            crate::combat::add_attack_actions_queued(runner, caster_id, target_id, 0, 0, 0);
            signal_combat_round_end_user_defined(runner, caster_id, event_var);
            true
        }
        ClassicSupportAction::DeferToStyle(_)
        | ClassicSupportAction::NonForceGrenadierSupport { .. }
        | ClassicSupportAction::Idle => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_nwscript::nss::Definitions;
    use tsl_rules::game_effect::GameEffect;
    use tsl_world::Creature;
    use tsl_world::effects::Effect;
    use tsl_world::tables::{ClassDef, RuleTables, SpellDef};

    use crate::area::{Area, Creature as AreaCreature};
    use crate::server::Server;

    const CLASS_JEDI_CONSULAR: u8 = 5;
    const CLASS_SOLDIER: u8 = 0;

    fn test_rule_tables() -> RuleTables {
        let mut tables = RuleTables::load(|_| None);
        tables.classes.resize_with(18, || ClassDef {
            attack: [0; 61],
            fort: [0; 61],
            will: [0; 61],
            reflex: [0; 61],
            natural_ac: None,
            skills: Vec::new(),
            spell_gain: [0; 61],
            spell_known: [0; 61],
        });
        tables.spells.resize_with(275, SpellDef::default);
        tables.spell_ranges = [2.0, 2.5, 8.0, 14.0, 20.0, 28.0];
        let mut add_spell = |id: usize, cost: u8| {
            tables.spells[id] = SpellDef {
                category: 0x1101,
                max_cr: 10,
                excluded: false,
                force_cost: cost,
                side: 0,
                user_type: 1,
                range: b'M',
                ..SpellDef::default()
            };
        };
        add_spell(spell_id::MASTER_VALOR as usize, 25);
        add_spell(spell_id::FORCE_BARRIER as usize, 20);
        add_spell(spell_id::MASTER_HEAL as usize, 25);
        add_spell(spell_id::STASIS_FIELD as usize, 25);
        add_spell(spell_id::FORCE_STORM as usize, 20);
        add_spell(spell_id::DESTROY_DROID as usize, 15);
        tables
    }

    #[allow(clippy::too_many_arguments)]
    fn make_creature(
        id: u32,
        pos: [f32; 3],
        hp: i32,
        max_hp: i32,
        fp: i16,
        class_id: u8,
        ai_state: u16,
        party_member: u32,
        faction: u32,
        race: u16,
        known_spells: &[i32],
    ) -> Creature {
        let mut c = Creature::new(ObjectId(id));
        c.object.area = ObjectId(1);
        c.object.set_position(pos.map(f32::to_bits), false);
        c.object.max_hp = max_hp as u32;
        c.object.current_hp = hp as u32;
        c.object.bonus_hp = 0;
        c.party_member = party_member;
        c.stats.faction = faction;
        c.stats.race = race;
        c.stats.ai_state = ai_state;
        c.stats.good_evil = 50;
        c.stats.force_points = fp.max(0) as u16;
        c.stats.rules.current_force_points = fp;
        c.stats.rules.class_count = 1;
        c.stats.rules.classes[0].class = class_id;
        c.stats.rules.classes[0].level = 16;
        c.stats.rules.classes[0].known[0] = known_spells.to_vec();
        c
    }

    struct ClassicCombatFixture {
        runner: Runner,
        exile_id: u32,
        kreia_id: u32,
        foe_id: u32,
    }

    fn fixture(exile_hp: i32, foe_pos: [f32; 3], foe_race: u16) -> ClassicCombatFixture {
        let mut server = Server::blank_for_test();
        server.area_header = tsl_world::Area::new(ObjectId(1));
        server.factions = tsl_nwscript::commands::factions::Table::new(6);
        server.factions.set(0, 1, 0); // PC (0) vs Hostile_1 (1) = 0 (hostile)
        server.rules.rule_tables = Some(test_rule_tables());
        server.party.table = Some(tsl_formats::save::PartyTable {
            pc_name: "Exile".to_string(),
            credits: 0,
            components: 0,
            chemicals: 0,
            swoop_times: [0; 3],
            xp_pool: 0,
            seconds_played: 0,
            controlled_npc: -1,
            solo_mode: false,
            cheat_used: 0,
            members: Vec::new(),
            puppets: Vec::new(),
            npcs: Vec::new(),
            puppets_available: Vec::new(),
            influence: vec![50; 12],
            ai_state: 0,
            follow_state: 0,
            galaxy_map: None,
            pazaak_cards: Vec::new(),
            pazaak_side_deck: Vec::new(),
            tutorials_shown: Vec::new(),
            last_gui_panel: 0,
            cost_multipliers: Vec::new(),
            journal_sort_order: 0,
            journal: Vec::new(),
            feedback_log: Vec::new(),
            dialogue_log: Vec::new(),
            combat_log: Vec::new(),
        });

        let exile_id = 0x10u32;
        let kreia_id = 0x20u32;
        let foe_id = 0x30u32;

        let exile = make_creature(
            exile_id,
            [1.0, 0.0, 0.0],
            exile_hp,
            150,
            180,
            CLASS_JEDI_CONSULAR,
            NPC_AISTYLE_PARTY_SUPPORT,
            1,
            0, // PC faction
            6, // Human
            &[spell_id::MASTER_VALOR, spell_id::FORCE_STORM],
        );
        let kreia = make_creature(
            kreia_id,
            [0.0, 0.0, 0.0],
            120,
            120,
            200,
            CLASS_JEDI_CONSULAR,
            NPC_AISTYLE_PARTY_SUPPORT,
            1,
            0, // PC faction
            6, // Human
            &[
                spell_id::MASTER_VALOR,
                spell_id::MASTER_HEAL,
                spell_id::STASIS_FIELD,
                spell_id::FORCE_STORM,
                spell_id::DESTROY_DROID,
            ],
        );
        let foe = make_creature(
            foe_id,
            foe_pos,
            160,
            160,
            0,
            CLASS_SOLDIER,
            0,
            0,
            1, // Hostile faction
            foe_race,
            &[],
        );

        let masks = tsl_walkmesh::MaterialMasks {
            walkable: 0,
            walk_check: 0,
            line_of_sight: 0,
            all: 0,
        };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        for c in [exile, kreia, foe] {
            let cid = c.object.id;
            area.objects.insert(
                cid,
                Thing::Creature(Box::new(AreaCreature {
                    data: c,
                    pathfind: tsl_walkmesh::Walker::new(cid.0, 0.4, 0.4, 1.8),
                })),
            );
            area.list.push(cid);
        }
        server.area = Some(area);
        server.party.creatures = vec![exile_id, kreia_id];
        server.party.npcs = vec![-1, 6];
        server.party.client_slots = vec![exile_id, kreia_id];
        server.party.client_ready = true;

        let mut runner = Runner::new(server, Definitions::parse("").unwrap());
        // Establish mutual hostility via combat state & leader attack target.
        crate::combat::set_field(
            &mut runner,
            exile_id,
            tsl_combat::creature_field::ATTACK_TARGET,
            foe_id,
        );
        crate::combat::set_field(
            &mut runner,
            kreia_id,
            tsl_combat::creature_field::IN_COMBAT,
            1,
        );
        ClassicCombatFixture {
            runner,
            exile_id,
            kreia_id,
            foe_id,
        }
    }

    fn execute_k_ai_master(runner: &mut Runner, target: u32, var: i32) {
        let _ = runner.engine_call(
            "ExecuteScript",
            &[
                Value::String("k_ai_master".to_string()),
                Value::Object(target),
                Value::Int(var),
            ],
            target,
        );
    }

    fn first_queued_round_spell(runner: &Runner, id: u32) -> Option<(u32, u32)> {
        runner.creature_of(id).and_then(|c| {
            c.data
                .combat_round
                .actions
                .iter()
                .find(|a| a.kind == tsl_combat::cast::ROUND_SPELL)
                .map(|a| (a.spell, a.target))
        })
    }

    #[test]
    fn classic_aistate_13_kreia_proactively_buffs_then_casts_midrange_cc_via_k_ai_master() {
        let mut f = fixture(150, [10.0, 0.0, 0.0], 6);

        // 1. Round 1 via Host::execute_script("k_ai_master", kreia, 2003): Kreia casts Master Valor
        //    (36) on herself instead of charging blindly into melee!
        execute_k_ai_master(&mut f.runner, f.kreia_id, KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END);
        assert_eq!(
            first_queued_round_spell(&f.runner, f.kreia_id),
            Some((spell_id::MASTER_VALOR as u32, f.kreia_id)),
            "Kreia must proactively cast Master Valor at combat engage"
        );

        // 2. Apply active Valor effect (fresh permanent/long duration) -> Round 2 casts Stasis Field
        //    (44) on the hostile enemy instead of double-casting Valor or running into melee!
        if let Some(Thing::Creature(c)) = f
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(f.kreia_id))
        {
            let mut e = GameEffect::new(100, 1);
            e.spell = spell_id::MASTER_VALOR;
            e.subtype = tsl_rules::game_effect::DURATION_PERMANENT;
            c.data.effects.push(Effect::of(e));
        }
        execute_k_ai_master(&mut f.runner, f.kreia_id, KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END);
        assert_eq!(
            first_queued_round_spell(&f.runner, f.kreia_id),
            Some((spell_id::STASIS_FIELD as u32, f.foe_id)),
            "with Valor active, Kreia must cast mid-range Stasis Field instead of melee"
        );
    }

    #[test]
    fn classic_aistate_13_heals_injured_exile_and_refreshes_expiring_valor() {
        // 1. Injured Exile (40 / 150 HP = 26.7% <= 40% urgent threshold) -> Kreia immediately casts
        //    Master Heal (134) targeting Exile, preempting uncast Valor!
        let mut f = fixture(40, [10.0, 0.0, 0.0], 6);
        execute_k_ai_master(&mut f.runner, f.kreia_id, KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END);
        assert_eq!(
            first_queued_round_spell(&f.runner, f.kreia_id),
            Some((spell_id::MASTER_HEAL as u32, f.exile_id)),
            "Kreia must triage urgent injured Exile with Master Heal"
        );

        // 2. Exile healthy + Valor temporary effect expiring in 2.0 s (<= 4.0 s refresh lead) ->
        //    Kreia proactively refreshes Master Valor before it drops!
        let mut f2 = fixture(150, [10.0, 0.0, 0.0], 6);
        let now = f2.runner.now();
        let expiry = f2.runner.server.clock.add(now, (0, 2000)).unwrap();
        if let Some(Thing::Creature(c)) = f2
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(f2.kreia_id))
        {
            let mut e = GameEffect::new(101, 1);
            e.spell = spell_id::MASTER_VALOR;
            e.subtype = DURATION_TEMPORARY;
            e.expiry = [expiry.0, expiry.1];
            c.data.effects.push(Effect::of(e));
        }
        execute_k_ai_master(&mut f2.runner, f2.kreia_id, KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END);
        assert_eq!(
            first_queued_round_spell(&f2.runner, f2.kreia_id),
            Some((spell_id::MASTER_VALOR as u32, f2.kreia_id)),
            "expiring temporary Valor (2 s left) must be refreshed proactively"
        );
    }

    #[test]
    fn classic_aistate_13_targets_droids_repositions_to_midrange_and_falls_back_cleanly() {
        // 1. Droid foe + Valor active -> casts Destroy Droid (13)!
        let mut f = fixture(150, [10.0, 0.0, 0.0], RACIAL_TYPE_DROID);
        if let Some(Thing::Creature(c)) = f
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(f.kreia_id))
        {
            let mut e = GameEffect::new(102, 1);
            e.spell = spell_id::MASTER_VALOR;
            e.subtype = tsl_rules::game_effect::DURATION_PERMANENT;
            c.data.effects.push(Effect::of(e));
        }
        execute_k_ai_master(&mut f.runner, f.kreia_id, KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END);
        assert_eq!(
            first_queued_round_spell(&f.runner, f.kreia_id),
            Some((spell_id::DESTROY_DROID as u32, f.foe_id))
        );

        // 2. Out-of-range enemy (20 m > 14 m) with Valor active -> queues walkmesh-safe
        //    `ActionMoveToObject(foe_id, 1, 10.5)` (`MOVE_TO_POINT` + `CHECK_MOVE_TO_OBJECT_RADIUS`)!
        let mut far = fixture(150, [20.0, 0.0, 0.0], 6);
        if let Some(Thing::Creature(c)) = far
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(far.kreia_id))
        {
            let mut e = GameEffect::new(103, 1);
            e.spell = spell_id::MASTER_VALOR;
            e.subtype = tsl_rules::game_effect::DURATION_PERMANENT;
            c.data.effects.push(Effect::of(e));
        }
        execute_k_ai_master(&mut far.runner, far.kreia_id, KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END);
        let st = far
            .runner
            .server
            .state(far.kreia_id)
            .expect("caster action state");
        let move_node = st
            .actions
            .nodes
            .iter()
            .find(|n| n.kind == action_kind::MOVE_TO_POINT)
            .expect("out-of-range Consular must queue MOVE_TO_POINT via ActionMoveToObject");
        assert_eq!(
            move_node.object(4),
            far.foe_id,
            "MOVE_TO_POINT must walk toward the live target object"
        );
        let check_node = st
            .actions
            .nodes
            .iter()
            .find(|n| n.kind == action_kind::CHECK_MOVE_TO_OBJECT_RADIUS)
            .expect("ActionMoveToObject must pair MOVE_TO_POINT with CHECK_MOVE_TO_OBJECT_RADIUS");
        assert_eq!(check_node.object(0), far.foe_id);
        let stand_off = check_node.float(2);
        assert!(
            (stand_off - 10.5).abs() < 0.01,
            "ActionMoveToObject stand-off range must be 10.5 m, got {stand_off}"
        );

        // 3. Out of FP -> clean weapon fallback (queues attack action, NOT a Force cast)!
        let mut oom = fixture(150, [10.0, 0.0, 0.0], 6);
        if let Some(Thing::Creature(c)) = oom
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(oom.kreia_id))
        {
            c.data.stats.rules.current_force_points = 0;
        }
        assert!(try_jedi_support_combat_round(
            &mut oom.runner,
            oom.kreia_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
        ));
        assert_eq!(first_queued_round_spell(&oom.runner, oom.kreia_id), None);
        assert!(
            oom.runner
                .creature_of(oom.kreia_id)
                .unwrap()
                .data
                .combat_round
                .actions
                .iter()
                .any(|a| a.target == oom.foe_id),
            "OOM Consular must cleanly fall back to attacking target"
        );

        // 4. Force-immune enemy (`EFFECT_FORCE_IMMUNITY` kind 50, int0 = -1) with Valor active ->
        //    clean weapon fallback (does NOT waste FP on immune enemy)!
        let mut imm = fixture(150, [10.0, 0.0, 0.0], 6);
        if let Some(Thing::Creature(c)) = imm
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(imm.kreia_id))
        {
            let mut e = GameEffect::new(104, 1);
            e.spell = spell_id::MASTER_VALOR;
            e.subtype = tsl_rules::game_effect::DURATION_PERMANENT;
            c.data.effects.push(Effect::of(e));
        }
        if let Some(Thing::Creature(foe)) = imm
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(imm.foe_id))
        {
            let mut fi = GameEffect::new(105, 1);
            fi.kind = EFFECT_FORCE_IMMUNITY;
            fi.ints = Some(vec![-1]);
            foe.data.effects.push(Effect::of(fi));
        }
        execute_k_ai_master(
            &mut imm.runner,
            imm.kreia_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END,
        );
        assert_eq!(
            first_queued_round_spell(&imm.runner, imm.kreia_id),
            None,
            "Force-immune target must not receive wasted hostile Force spells"
        );
        assert!(
            imm.runner
                .creature_of(imm.kreia_id)
                .unwrap()
                .data
                .combat_round
                .actions
                .iter()
                .any(|a| a.target == imm.foe_id),
            "Force-immune target must receive clean weapon attack fallback"
        );
    }

    #[test]
    fn guards_classic_vanilla_only_non_13_styles_non_force_grenadier_ai_off_and_pc_switch() {
        // 1. classic_vanilla_only == true -> NEVER intercepts!
        let mut van = fixture(40, [10.0, 0.0, 0.0], 6);
        van.runner.server.classic_vanilla_only = true;
        assert!(!try_jedi_support_combat_round(
            &mut van.runner,
            van.kreia_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
        ));

        // 2. AISTATE = 9 (Aggressive) -> untouched!
        let mut aggro = fixture(40, [10.0, 0.0, 0.0], 6);
        if let Some(Thing::Creature(c)) = aggro
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(aggro.kreia_id))
        {
            c.data.stats.ai_state = 9;
        }
        assert!(!try_jedi_support_combat_round(
            &mut aggro.runner,
            aggro.kreia_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
        ));

        // 3. Non-Force companion on AISTATE = 13 (Grenadier) -> defers cleanly to vanilla!
        let mut non_force = fixture(150, [10.0, 0.0, 0.0], 6);
        if let Some(Thing::Creature(c)) = non_force
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(non_force.kreia_id))
        {
            c.data.stats.rules.classes[0].class = CLASS_SOLDIER;
            c.data.stats.rules.classes[0].known[0].clear();
        }
        assert!(!try_jedi_support_combat_round(
            &mut non_force.runner,
            non_force.kreia_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
        ));

        // 4. SW_FLAG_AI_OFF (local bool 87) -> untouched!
        let mut ai_off = fixture(40, [10.0, 0.0, 0.0], 6);
        assert!(locals::set(
            &mut ai_off.runner.server.state_mut(ai_off.kreia_id).locals,
            SW_FLAG_AI_OFF,
            1,
            LocalKind::Boolean
        ));
        assert!(!try_jedi_support_combat_round(
            &mut ai_off.runner,
            ai_off.kreia_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
        ));

        // 5. Player-controlled Consular Exile -> untouched; after switching party leader to Kreia
        //    so Consular Exile is AI-controlled -> Exile runs upgraded Jedi Support AI!
        let mut pc_sw = fixture(150, [10.0, 0.0, 0.0], 6);
        assert!(!try_jedi_support_combat_round(
            &mut pc_sw.runner,
            pc_sw.exile_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
        ));
        pc_sw.runner.server.party.controlled = Some(pc_sw.kreia_id);
        pc_sw.runner.server.party.table.as_mut().unwrap().controlled_npc = 6;
        pc_sw.runner.server.party.client_slots = vec![pc_sw.kreia_id, pc_sw.exile_id];
        crate::combat::set_field(
            &mut pc_sw.runner,
            pc_sw.kreia_id,
            tsl_combat::creature_field::ATTACK_TARGET,
            pc_sw.foe_id,
        );
        assert!(try_jedi_support_combat_round(
            &mut pc_sw.runner,
            pc_sw.exile_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
        ));
        assert_eq!(
            first_queued_round_spell(&pc_sw.runner, pc_sw.exile_id),
            Some((spell_id::MASTER_VALOR as u32, pc_sw.exile_id))
        );

        // 6. Held/stunned caster & death-effect-killed target (`ai_state == 0`) are ignored safely.
        let mut stunned = fixture(40, [10.0, 0.0, 0.0], 6);
        if let Some(Thing::Creature(c)) = stunned
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(stunned.kreia_id))
        {
            c.data.effect_fields.held = 1;
        }
        assert!(!try_jedi_support_combat_round(
            &mut stunned.runner,
            stunned.kreia_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
        ));

        let mut dead_foe = fixture(150, [10.0, 0.0, 0.0], 6);
        if let Some(Thing::Creature(foe)) = dead_foe
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(dead_foe.foe_id))
        {
            foe.data.effect_fields.ai_state = 0;
        }
        assert!(!try_jedi_support_combat_round(
            &mut dead_foe.runner,
            dead_foe.kreia_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
        ));

        // 7. Initial sight via ON_PERCEPTION (2002): stealthed Kreia stays hidden, unstealthed
        //    Kreia immediately opens with Master Valor instead of vanilla melee rush!
        let mut perc = fixture(150, [10.0, 0.0, 0.0], 6);
        crate::combat::set_field(
            &mut perc.runner,
            perc.exile_id,
            tsl_combat::creature_field::ATTACK_TARGET,
            INVALID,
        );
        crate::combat::set_field(
            &mut perc.runner,
            perc.kreia_id,
            tsl_combat::creature_field::IN_COMBAT,
            0,
        );
        {
            let st = perc.runner.server.state_mut(perc.kreia_id);
            st.perception.records.event(perc.foe_id, crate::perception::kind::SEEN);
            st.perception.visible.push(crate::perception::Entry {
                id: perc.foe_id,
                flags: crate::perception::SEEN,
            });
            st.perception.stealth_mode = 1;
        }
        assert!(!try_jedi_support_combat_round(
            &mut perc.runner,
            perc.kreia_id,
            KOTOR_HENCH_EVENT_ON_PERCEPTION
        ));
        perc.runner.server.state_mut(perc.kreia_id).perception.stealth_mode = 0;
        execute_k_ai_master(&mut perc.runner, perc.kreia_id, KOTOR_HENCH_EVENT_ON_PERCEPTION);
        assert_eq!(
            first_queued_round_spell(&perc.runner, perc.kreia_id),
            Some((spell_id::MASTER_VALOR as u32, perc.kreia_id)),
            "unstealthed Consular seeing a hostile via k_ai_master(2002) must open with Valor"
        );
    }

    #[test]
    fn chargen_pc_zero_raw_max_hp_uses_lvlstatlist_virtual_max_hp_for_urgent_heal() {
        // Real CharGen Exile (`is_pc == 1`) has raw `object.max_hp == 0`, with true max HP
        // computed from `LvlStatList` + CON mod via `max_hit_points_virtual` (10 levels *
        // (8 hit_die + 2 CON) = 100 HP). At 25 HP (25% <= 40%), Kreia MUST urgently heal!
        let mut f = fixture(25, [10.0, 0.0, 0.0], 6);
        if let Some(Thing::Creature(exile)) = f
            .runner
            .server
            .area
            .as_mut()
            .unwrap()
            .objects
            .get_mut(&ObjectId(f.exile_id))
        {
            exile.data.stats.is_pc = 1;
            exile.data.object.max_hp = 0;
            exile.data.object.current_hp = 25;
            exile.data.stats.rules.ability_modifiers = [0, 0, 2, 0, 0, 0]; // CON +2
            exile.data.stats.rules.classes[0].level = 10;
            exile.data.stats.rules.level_stats = vec![
                tsl_world::stats::LevelStats {
                    skill_points: 0,
                    ability: 0,
                    hit_die: 8,
                    class: CLASS_JEDI_CONSULAR,
                    force: 8,
                    known: Vec::new(),
                    removed: Vec::new(),
                    skill_changes: [0; 8],
                    feats: Vec::new(),
                };
                10
            ];
        }
        execute_k_ai_master(
            &mut f.runner,
            f.kreia_id,
            KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END,
        );
        assert_eq!(
            first_queued_round_spell(&f.runner, f.kreia_id),
            Some((spell_id::MASTER_HEAL as u32, f.exile_id)),
            "Kreia must compute real virtual max HP (100) for CharGen PC (raw max_hp=0) and cast Master Heal at 25 HP"
        );
    }

    #[test]
    fn solo_mode_and_distant_unseen_leader_targets_are_never_snatched_across_rooms() {
        // 1. Solo Mode (`solo_mode == true`): parked Kreia behind closed doors must NOT snatch
        //    the scouting leader's hostile target (even at 10 m or 35 m away)!
        let mut solo = fixture(150, [35.0, 0.0, 0.0], 6);
        solo.runner.server.party.table.as_mut().unwrap().solo_mode = true;
        crate::combat::set_field(
            &mut solo.runner,
            solo.kreia_id,
            tsl_combat::creature_field::IN_COMBAT,
            0,
        );
        assert!(
            !try_jedi_support_combat_round(
                &mut solo.runner,
                solo.kreia_id,
                KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
            ),
            "Solo Mode parked Kreia must ignore leader's remote 35 m target"
        );
        assert_eq!(first_queued_round_spell(&solo.runner, solo.kreia_id), None);

        // Even if the leader fights 10 m away while solo_mode == true and Kreia isn't perceiving
        // or fighting the foe herself, Solo Mode skips Step 1 (`leader_target`) completely.
        let mut solo_near = fixture(150, [10.0, 0.0, 0.0], 6);
        solo_near
            .runner
            .server
            .party
            .table
            .as_mut()
            .unwrap()
            .solo_mode = true;
        crate::combat::set_field(
            &mut solo_near.runner,
            solo_near.kreia_id,
            tsl_combat::creature_field::IN_COMBAT,
            0,
        );
        assert!(
            !try_jedi_support_combat_round(
                &mut solo_near.runner,
                solo_near.kreia_id,
                KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
            ),
            "Solo Mode must skip leader target adoption completely"
        );

        // 2. Non-solo mode (`solo_mode == false`): unseen leader target 35 m away (> 25 m cap)
        //    must NOT be snatched across rooms behind walls!
        let mut far_unseen = fixture(150, [35.0, 0.0, 0.0], 6);
        crate::combat::set_field(
            &mut far_unseen.runner,
            far_unseen.kreia_id,
            tsl_combat::creature_field::IN_COMBAT,
            0,
        );
        assert!(
            !try_jedi_support_combat_round(
                &mut far_unseen.runner,
                far_unseen.kreia_id,
                KOTOR_HENCH_EVENT_ON_COMBAT_ROUND_END
            ),
            "non-solo companion must not adopt an unseen leader target 35 m away (> 25 m cap)"
        );
    }
}
