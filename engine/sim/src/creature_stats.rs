//! The creature engine functions (tsl-nwscript's `commands::creature`, the handlers over
//! tsl-rules) answered over the simulation: tsl-rules reads the area's creatures through
//! tsl-world's `RulesView`, and the handlers' own lookups go through the runner's objects.

use tsl_nwscript::commands::creature::{self, Found, ScriptObjects};
use tsl_nwscript::commands::globals;
use tsl_nwscript::commands::kind;
use tsl_nwscript::vm::Value;
use tsl_rules::{Answer, Left};
use tsl_world::ObjectId;
use tsl_world::rules_view::{RulesServer, RulesView};

use crate::area::Thing;
use crate::script::{Answer as HostAnswer, Runner};

/// The runner's objects as the handlers look them up.
struct SimObjects<'a> {
    runner: &'a Runner,
}

impl SimObjects<'_> {
    fn thing(&self, id: u32) -> Option<&Thing> {
        self.runner.server.area.as_ref()?.get(ObjectId(id))
    }
}

impl<'v> ScriptObjects<RulesView<'v>> for SimObjects<'_> {
    fn script_object(&self, w: &RulesView<'v>, id: u32) -> Answer<Option<Found<ObjectId>>> {
        let Some(k) = self.runner.object_kind(id) else { return Ok(None) };
        let creature = (k == kind::CREATURE).then_some(ObjectId(id)).filter(|c| w.creature(*c).is_some());
        if k == kind::CREATURE && creature.is_none() {
            // A creature the view doesn't hold (not in the area): not modelled.
            return Err(Left);
        }
        Ok(Some(Found { kind: k, creature }))
    }

    fn gender(&self, w: &RulesView<'v>, s: ObjectId) -> u8 {
        w.creature(s).map_or(0, |c| c.stats.gender)
    }

    fn subrace(&self, w: &RulesView<'v>, s: ObjectId) -> u8 {
        w.creature(s).map_or(0, |c| c.stats.subrace_index)
    }

    /// CSWSObject's (and a door's or placeable's, which share it): current plus bonus as a
    /// short, or the maximum.
    fn object_hit_points(&self, _w: &RulesView<'v>, id: u32, maximum: bool) -> Answer<i16> {
        let Some(t) = self.thing(id) else { return Err(Left) };
        let o = t.object();
        Ok(if maximum { o.max_hp as i16 } else { (o.current_hp as u16).wrapping_add(o.bonus_hp as u16) as i16 })
    }

    /// A placeable's or door's GetDead (plot never is), else CSWSObject's: at 0 hit points or
    /// below.
    fn object_dead(&self, w: &RulesView<'v>, id: u32) -> Answer<bool> {
        let Some(t) = self.thing(id) else { return Err(Left) };
        if matches!(t, Thing::Placeable(_) | Thing::Door(_)) && t.object().plot != 0 {
            return Ok(false);
        }
        Ok(self.object_hit_points(w, id, false)? <= 0)
    }
}

/// The server's state tsl-rules reads besides the creatures.
pub(crate) fn rules_server(runner: &Runner) -> RulesServer {
    let s = &runner.server;
    let pc_level = globals::name_arg("G_PC_LEVEL").map(|n| s.globals.get(&n, globals::Kind::Number));
    RulesServer {
        pc_level,
        client_party: s.party.creatures.clone(),
        difficulty: s.rules.difficulty as u32,
        rand_seed: s.rand_seed,
        effect_counter: s.effect_counter,
        // The party table's PT_CONTROLLED_NPC: GetMaxHitPoints' player path is the
        // player playing itself (-1).
        played_npc: s.party.table.as_ref().and_then(|t| i32::try_from(t.controlled_npc).ok()).unwrap_or(-1),
        sanctuary: s.sanctuary.clone(),
        module: s.module.id,
        // The world time ApplyEffect gives a temporary effect its expiry from, on the world
        // timer's day.
        world_time: s.clock.world_time().unwrap_or((0, 0)),
        timer: tsl_rules::world_timer::WorldTimer { ms_per_day: s.clock.day_ms, seconds_per_day: s.clock.day_seconds },
        // CFactionManager (GetIsNPCFaction's last faction): the factions less the player's.
        npc_factions: Some(s.factions.count),
        // Co-op: the creatures guests drive count as players at a round's end.
        extra_players: s.coop_players.clone(),
        ..RulesServer::default()
    }
}

/// Routines in `commands::creature::ROUTINES` whose single object parameter defaults to
/// `OBJECT_SELF` in `nwscript.nss`.
fn defaults_to_self(routine: &str) -> bool {
    matches!(
        routine,
        "GetAbilityModifier"
            | "GetSkillRank"
            | "GetSkillRankBase"
            | "GetHasFeat"
            | "GetFeatAcquired"
            | "GetHasSpell"
            | "GetSpellAcquired"
            | "GetCurrentHitPoints"
            | "GetMaxHitPoints"
            | "GetCurrentForcePoints"
            | "GetMaxForcePoints"
    )
}

/// One of `commands::creature::ROUTINES`, answered; None for another routine.
pub fn answer(runner: &Runner, me: u32, routine: &str, args: &[Value]) -> Option<HostAnswer> {
    if !creature::ROUTINES.contains(&routine) {
        return None;
    }
    let ints: Vec<i32> = args.iter().filter_map(|a| if let Value::Int(v) = a { Some(*v) } else { None }).collect();
    let mut objects: Vec<u32> = args.iter().filter_map(|a| if let Value::Object(v) = a { Some(*v) } else { None }).collect();
    if objects.is_empty() && defaults_to_self(routine) {
        objects.push(me);
    }
    let Some(tables) = runner.server.rules.rule_tables.as_ref() else { return Some(HostAnswer::NotModelled("no rule tables")) };
    let creatures = match runner.server.area.as_ref() {
        Some(area) => area.objects.values().filter_map(|t| if let Thing::Creature(c) = t { Some(&c.data) } else { None }).collect(),
        None => Vec::new(),
    };
    let view = RulesView::new(tables, creatures, rules_server(runner));
    let objects_view = SimObjects { runner };
    Some(match creature::answer(&view, &objects_view, routine, &ints, &objects)? {
        Ok(v) => HostAnswer::Push(vec![Value::Int(v)]),
        Err(Left) => HostAnswer::NotModelled("left: where the game would read through null, or a creature outside the area"),
    })
}

/// CSWSCreature::IsDebilitated(flagged_too) of a creature of the area: tsl-rules'
/// `stats::debilitated` over the rules view. None without the creature or the rule tables, or
/// where the rules leave it.
pub fn debilitated(runner: &Runner, id: u32, flagged_too: bool) -> Option<bool> {
    let tables = runner.server.rules.rule_tables.as_ref()?;
    let c = runner.server.area.as_ref()?.creature(ObjectId(id))?;
    let view = RulesView::new(tables, vec![&c.data], rules_server(runner));
    tsl_rules::stats::debilitated(&view, ObjectId(id), flagged_too).ok()
}

/// as SpawnInHeartbeatPerception runs it for a creature not yet spawned (before
/// its OnSpawn): a creature with a MultiplierSet that isn't a party member takes G_PC_LEVEL as
/// its PCLevelAtSpawn and its base maximum hit points scaled by autobalance.2da's VPMult
/// (`tsl_rules::tables::vp_scaled_hit_points`), then its current hit points become
/// GetMaxHitPoints(1). Left (nothing changed) without the table or G_PC_LEVEL.
pub fn scale_at_spawn(runner: &mut Runner, id: u32) {
    let Some(level) = rules_server(runner).pc_level else { return };
    // SpawnInHeartbeatPerception calls it only while the spawn script hasn't fired
    // a creature loaded from a save (or legacy save where PCLevelAtSpawn was already written)
    // must never scale a second time.
    let Some(vp) = runner
        .creature_of(id)
        .filter(|c| c.data.creation_script_fired == 0 && c.data.pc_level_at_spawn == 0 && c.data.multiplier_set != 0 && c.data.party_member == 0)
        .and_then(|c| {
            let table = runner.server.rules.rule_tables.as_ref()?.autobalance.as_ref()?;
            Some(table.float_entry(c.data.multiplier_set as i32, b"VPMult").0)
        })
    else {
        return;
    };
    if let Some(area) = runner.server.area.as_mut()
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
    {
        c.data.pc_level_at_spawn = level as u8;
        c.data.object.max_hp = tsl_rules::tables::vp_scaled_hit_points(c.data.object.max_hp as i16, level as i8, vp) as u32;
    }
    let max = crate::combat::with_view(runner, &mut crate::script::Quiet, |v| tsl_rules::creature::max_hit_points_virtual(v, ObjectId(id), true));
    if let Some(Ok(max)) = max
        && let Some(area) = runner.server.area.as_mut()
        && let Some(Thing::Creature(c)) = area.objects.get_mut(&ObjectId(id))
    {
        c.data.object.set_current_hp(max as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::{Area, Thing};
    use crate::script::{Quiet, Runner};
    use crate::server::Server;
    use tsl_world::creature::Creature;

    fn autobalance_bytes() -> Vec<u8> {
        let mut t = Vec::new();
        t.extend_from_slice(b"2DA V2.b\n");
        t.extend_from_slice(b"label\tVPMult\t\0");
        t.extend_from_slice(&2u32.to_le_bytes());
        t.extend_from_slice(b"0\t1\t");
        let data = b"none\00.0\0droid\00.5\0";
        for o in [0u16, 5, 9, 15] {
            t.extend_from_slice(&o.to_le_bytes());
        }
        t.extend_from_slice(&(data.len() as u16).to_le_bytes());
        t.extend_from_slice(data);
        t
    }

    #[test]
    fn spawn_in_sets_creation_script_fired_and_never_compounds_hp() {
        let mut server = Server::blank_for_test();
        let tables = tsl_world::tables::RuleTables::load(|name| name.eq_ignore_ascii_case("autobalance").then(autobalance_bytes));
        server.rules.rule_tables = Some(tables);
        server.globals.add_new(b"G_PC_LEVEL", globals::KIND_NUMBER);
        assert!(server.globals.set(&globals::name_arg("G_PC_LEVEL").unwrap(), globals::Kind::Number, 6));
        let id = 0x1234u32;
        let mut cr = Creature::new(ObjectId(id));
        cr.object.max_hp = 9;
        cr.object.set_current_hp(9);
        cr.multiplier_set = 1;
        cr.creation_script_fired = 0;
        cr.pc_level_at_spawn = 0;
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        area.list.push(ObjectId(id));
        area.objects.insert(
            ObjectId(id),
            Thing::Creature(Box::new(crate::area::Creature { data: cr, pathfind: tsl_walkmesh::Walker::new(id, 0.4, 0.4, 1.8) })),
        );
        server.area = Some(area);
        let mut runner = Runner::new(
            server,
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        runner.server.state_mut(id).spawned = false;

        runner.spawn_in(id, false, &mut Quiet);
        let c = runner.creature_of(id).expect("creature");
        assert_eq!(c.data.creation_script_fired, 1, "spawn_in must mark CreatnScrptFird = 1");
        assert_eq!(c.data.pc_level_at_spawn, 6);
        assert_eq!(c.data.object.max_hp, 27, "9 base HP scales once at PC level 6 with VPMult 0.5");

        // Re-running scale_at_spawn (or simulating a legacy save where CreatnScrptFird was 0
        // but PCLevelAtSpawn was already populated) must not compound HP again.
        scale_at_spawn(&mut runner, id);
        assert_eq!(runner.creature_of(id).unwrap().data.object.max_hp, 27);

        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(id)) {
            c.data.creation_script_fired = 0;
        }
        scale_at_spawn(&mut runner, id);
        assert_eq!(runner.creature_of(id).unwrap().data.object.max_hp, 27, "legacy save with pc_level_at_spawn != 0 must not re-scale");
    }

    #[test]
    fn get_ability_modifier_supports_explicit_creature_and_default_object_self() {
        let mut server = Server::blank_for_test();
        server.rules.rule_tables = Some(tsl_world::tables::RuleTables::load(|_| None));
        let id = 0x2345u32;
        let mut cr = Creature::new(ObjectId(id));
        cr.stats.rules.ability_modifiers = [2, 1, 3, 0, -1, 4]; // STR+2, DEX+1, CON+3, INT+0, WIS-1, CHA+4
        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(&tsl_formats::lyt::Layout::default(), tsl_walkmesh::SurfaceMaterials::from_masks(masks), |_| Ok(None)).unwrap();
        let mut area = Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        area.list.push(ObjectId(id));
        area.objects.insert(
            ObjectId(id),
            Thing::Creature(Box::new(crate::area::Creature { data: cr, pathfind: tsl_walkmesh::Walker::new(id, 0.4, 0.4, 1.8) })),
        );
        server.area = Some(area);
        let runner = Runner::new(
            server,
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );

        // Explicit 2-arg call: GetAbilityModifier(ABILITY_CONSTITUTION=2, id)
        assert_eq!(
            answer(&runner, 0x9999, "GetAbilityModifier", &[Value::Int(2), Value::Object(id)]),
            Some(HostAnswer::Push(vec![Value::Int(3)])),
        );
        // 1-arg call with default oCreature = OBJECT_SELF: GetAbilityModifier(ABILITY_CHARISMA=5)
        assert_eq!(
            answer(&runner, id, "GetAbilityModifier", &[Value::Int(5)]),
            Some(HostAnswer::Push(vec![Value::Int(4)])),
        );
        // Out-of-range ability returns 0
        assert_eq!(
            answer(&runner, id, "GetAbilityModifier", &[Value::Int(99), Value::Object(id)]),
            Some(HostAnswer::Push(vec![Value::Int(0)])),
        );
    }
}
