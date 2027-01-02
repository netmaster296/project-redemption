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
        // Undivided Balance Charisma buff (+1 Baseline / +3 Mastery) & Section 7.4 Prestige Mastery
        // (+3 INT Echo Duelist / +3 WIS Echo Historian / +3 CHA Echo Manipulator) when the Exile qualifies.
        balance_cha_bonus: crate::undivided::active_exile_balance_cha_bonus(s),
        undivided_prestige_bonus: crate::undivided_prestige::active_exile_prestige_mastery_bonus(s),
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

    #[test]
    fn undivided_balance_buff_boosts_only_exile_charisma_score_mod_and_natural_fp_cost() {
        let mut server = Server::blank_for_test();
        let force_adjust = {
            let mut t = Vec::new();
            t.extend_from_slice(b"2DA V2.b\n");
            t.extend_from_slice(b"label\tGoodCost\tEvilCost\t\0");
            t.extend_from_slice(&11u32.to_le_bytes());
            t.extend_from_slice(b"0\t1\t2\t3\t4\t5\t6\t7\t8\t9\t10\t");
            let mut data = Vec::new();
            let mut offs: Vec<u16> = Vec::new();
            for row in 0..=10 {
                let good = if row < 5 { "1.50" } else { "1.00" };
                let evil = if row > 5 { "1.50" } else { "1.00" };
                for s in [format!("r{row}"), good.to_string(), evil.to_string()] {
                    offs.push(data.len() as u16);
                    data.extend_from_slice(s.as_bytes());
                    data.push(0);
                }
            }
            for o in offs {
                t.extend_from_slice(&o.to_le_bytes());
            }
            t.extend_from_slice(&(data.len() as u16).to_le_bytes());
            t.extend_from_slice(&data);
            t
        };
        let mut tables = tsl_world::tables::RuleTables::load(|name| {
            name.eq_ignore_ascii_case("forceadjust").then(|| force_adjust.clone())
        });
        tables.spells.push(tsl_world::tables::SpellDef {
            force_cost: 20,
            side: b'E' as i8,
            user_type: 1,
            ..Default::default()
        });
        server.rules.rule_tables = Some(tables);

        let exile_id = 0x8000_0010u32;
        let atton_id = 0x8000_0011u32;
        let mut pc = Creature::new(ObjectId(exile_id));
        pc.object.tag = b"exile".to_vec();
        pc.player_created = 1;
        pc.party_member = 1;
        pc.stats.is_pc = 1;
        pc.stats.race = 6;
        // GFF abilities order: [STR, DEX, INT, WIS, CON, CHA]
        pc.stats.abilities = [12, 12, 14, 14, 12, 11];
        // Rules ability_modifiers order: [STR, DEX, CON, INT, WIS, CHA]
        pc.stats.rules.class_count = 0;
        pc.stats.rules.ability_modifiers = [1, 1, 1, 2, 2, 0];
        pc.stats.good_evil = 62;

        let mut atton = Creature::new(ObjectId(atton_id));
        atton.object.tag = b"atton".to_vec();
        atton.party_member = 1;
        atton.stats.race = 6;
        atton.stats.abilities = [12, 14, 12, 10, 12, 11];
        atton.stats.rules.class_count = 0;
        atton.stats.rules.ability_modifiers = [1, 2, 1, 1, 0, 0];
        atton.stats.good_evil = 50;

        let masks = tsl_walkmesh::MaterialMasks { walkable: 0, walk_check: 0, line_of_sight: 0, all: 0 };
        let walkmesh = tsl_walkmesh::Area::new(
            &tsl_formats::lyt::Layout::default(),
            tsl_walkmesh::SurfaceMaterials::from_masks(masks),
            |_| Ok(None),
        )
        .unwrap();
        let mut area = Area::new(tsl_world::Area::new(ObjectId(1)), walkmesh);
        for (id, cr) in [(exile_id, pc), (atton_id, atton)] {
            area.list.push(ObjectId(id));
            area.objects.insert(
                ObjectId(id),
                Thing::Creature(Box::new(crate::area::Creature {
                    data: cr,
                    pathfind: tsl_walkmesh::Walker::new(id, 0.4, 0.4, 1.8),
                })),
            );
        }
        server.area = Some(area);
        server.party.creatures = vec![exile_id, atton_id];
        server.party.npcs = vec![-1, 0];

        let mut runner = Runner::new(
            server,
            tsl_nwscript::nss::Definitions {
                functions: Vec::new(),
                constants: Vec::new(),
                engine_types: Vec::new(),
            },
        );

        let eval_stats = |r: &Runner, who: u32| {
            let tables = r.server.rules.rule_tables.as_ref().unwrap();
            let creatures: Vec<&Creature> = r
                .server
                .area
                .as_ref()
                .unwrap()
                .objects
                .values()
                .filter_map(|t| if let Thing::Creature(c) = t { Some(&c.data) } else { None })
                .collect();
            let view = RulesView::new(tables, creatures, rules_server(r));
            let o = ObjectId(who);
            use tsl_rules::CreatureStats as _;
            let scores = [
                tsl_rules::stats::ability_score(&view, o, tsl_rules::Ability::Str).unwrap(),
                tsl_rules::stats::ability_score(&view, o, tsl_rules::Ability::Dex).unwrap(),
                tsl_rules::stats::ability_score(&view, o, tsl_rules::Ability::Con).unwrap(),
                tsl_rules::stats::ability_score(&view, o, tsl_rules::Ability::Int).unwrap(),
                tsl_rules::stats::ability_score(&view, o, tsl_rules::Ability::Wis).unwrap(),
                tsl_rules::stats::ability_score(&view, o, tsl_rules::Ability::Cha).unwrap(),
            ];
            let cha_mod = view.ability_modifier(o, tsl_rules::Ability::Cha);
            let fp_cost = tsl_rules::stats::force_point_cost(
                &view,
                0,
                r.creature_of(who).unwrap().data.stats.good_evil as i32,
                true,
                0,
                0,
                cha_mod,
            )
            .unwrap();
            let fort = tsl_rules::stats::fort_save(&view, o, false).unwrap();
            let refl = tsl_rules::stats::reflex_save(&view, o, false).unwrap();
            let will = tsl_rules::stats::will_save(&view, o, false).unwrap();
            let ac = tsl_rules::creature::armor_class(&view, o).unwrap();
            (scores, cha_mod, fp_cost, [fort, refl, will], ac)
        };

        // 0 pts: Balance inactive -> CHA 11 (+0), Evil power at good_evil=62 costs 20 * 1.50 = 30 FP.
        let (s0, cm0, fp0, saves0, ac0) = eval_stats(&runner, exile_id);
        assert_eq!(s0, [12, 12, 12, 14, 14, 11]);
        assert_eq!(cm0, 0);
        assert_eq!(fp0, 30);

        // Early-game low total (< 50) inside tight band (60): strictly ZERO free early balance buffs!
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
            c.data.stats.good_evil = 60;
        }
        crate::undivided::set_global(&mut runner.server, "G_PC_Light_Total", 4);
        crate::undivided::set_global(&mut runner.server, "G_PC_Dark_Total", 2);
        let (s_early, cm_early, fp_early, _, _) = eval_stats(&runner, exile_id);
        assert_eq!(s_early, [12, 12, 12, 14, 14, 11], "Early < 50 alignment total grants 0 CHA");
        assert_eq!(cm_early, 0);
        assert_eq!(fp_early, 30);

        // Earned >= 50 cumulative shifts at outer tight band (good_evil = 60): +1 CHA!
        // CHA 11 -> 12 (+1 mod), naturally reducing Evil power cost from 30 -> 29 FP!
        // Saves, AC, STR, DEX, CON, INT, WIS remain 100% unchanged!
        crate::undivided::set_global(&mut runner.server, "G_PC_Light_Total", 25);
        crate::undivided::set_global(&mut runner.server, "G_PC_Dark_Total", 25);
        let (s1, cm1, fp1, saves1, ac1) = eval_stats(&runner, exile_id);
        assert_eq!(s1, [12, 12, 12, 14, 14, 12], "Outer tight band grants ONLY +1 CHA");
        assert_eq!(cm1, 1);
        assert_eq!(fp1, 29, "higher CHA naturally discounts cross-alignment Force power cost");
        assert_eq!(saves1, saves0, "zero save bonuses");
        assert_eq!(ac1, ac0, "zero defense bonuses");
        assert_eq!(
            answer(&runner, exile_id, "GetAbilityModifier", &[Value::Int(5), Value::Object(exile_id)]),
            Some(HostAnswer::Push(vec![Value::Int(1)]))
        );

        // Mid tight band (good_evil = 56): +2 CHA (11 -> 13, +1 mod)!
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
            c.data.stats.good_evil = 56;
        }
        let (s_mid, cm_mid, _, saves_mid, ac_mid) = eval_stats(&runner, exile_id);
        assert_eq!(s_mid, [12, 12, 12, 14, 14, 13], "Mid tight band grants +2 CHA");
        assert_eq!(cm_mid, 1);
        assert_eq!(saves_mid, saves0);
        assert_eq!(ac_mid, ac0);

        // Tight center Mastery (good_evil = 50, earned >= 50): +3 CHA Base Mastery cap (11 -> 14, +2 mod), never +4!
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
            c.data.stats.good_evil = 50;
        }
        crate::undivided::set_global(&mut runner.server, crate::phase_a::GLOBAL_UNDIVIDED_PTS, 3);
        let (s2, cm2, _, saves2, ac2) = eval_stats(&runner, exile_id);
        assert_eq!(s2, [12, 12, 12, 14, 14, 14], "Center Mastery grants +3 CHA total (11 -> 14), never +4");
        assert_eq!(cm2, 2);
        assert_eq!(saves2, saves0);
        assert_eq!(ac2, ac0);

        // Base CHA 12 -> Center Mastery 15 (+2 mod) stays exact!
        if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
            c.data.stats.abilities[5] = 12;
            c.data.stats.rules.ability_modifiers[5] = 1;
        }
        let (s2b, cm2b, _, _, _) = eval_stats(&runner, exile_id);
        assert_eq!(s2b[5], 15);
        assert_eq!(cm2b, 2);

        // Atton NEVER receives the Balance CHA buff even when Exile has Mastery.
        let (sa, cma, _, _, _) = eval_stats(&runner, atton_id);
        assert_eq!(sa[5], 11);
        assert_eq!(cma, 0);

        // Drifting Exile outside tight 40..=60 (61 or 75) immediately drops the Balance CHA buff back to base.
        for out_ge in [61u16, 75] {
            if let Some(Thing::Creature(c)) = runner.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(exile_id)) {
                c.data.stats.good_evil = out_ge;
            }
            let (s_out, cm_out, _, _, _) = eval_stats(&runner, exile_id);
            assert_eq!(s_out[5], 12);
            assert_eq!(cm_out, 1);
        }
    }
}
