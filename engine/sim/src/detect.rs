//! Periodic trap/mine detection over
//! the simulation's area, creatures, and traps.

use tsl_actions::detect::{self, Detect, DetectCall, Trap, field};
use tsl_actions::field::Field;
use tsl_world::ObjectId;
use tsl_world::rules::{Rules as _, Table};

use crate::area::Thing;
use crate::script::Runner;

impl Runner {
    /// Runs (`SearchForTraps`) for creature `id`.
    pub fn search_for_traps(&mut self, id: u32) {
        if self.creature_of(id).is_none() || self.get_dead(id) {
            return;
        }
        let mines = self.area_mines_mut().cloned().unwrap_or_default();
        let mut world = SimDetect { runner: self, me: id, mines };
        let _ = detect::search_for_traps(&mut world);
    }
}

struct SimDetect<'a> {
    runner: &'a mut Runner,
    me: u32,
    mines: Vec<u32>,
}

impl SimDetect<'_> {
    fn detect_dc_of(&self, trap_type: u8, dc_mod: u32) -> i32 {
        // Trigger::load (tsl-world/trigger.rs), TriggerFields (SetMine), Door::load, and
        // Placeable::load / ArmTrap already store the base detect DC (from traps.2da
        // `DetectDCMod` or the GFF `TrapDetectDC` field). Only fall back to traps.2da when 0 so
        // the base DC is never double-counted (matching `tsl_actions::mines::disarm_dc`).
        let base = if dc_mod != 0 {
            dc_mod as i32
        } else {
            tsl_world::rules::int_value(&self.runner.server.rules, Table::Traps, trap_type as i32, "detectdcmod").unwrap_or(0)
        };
        let diff = tsl_actions::mines::difficulty_mod(self.runner.server.rules.difficulty());
        (base + diff).max(1)
    }
}

impl Detect for SimDetect<'_> {
    fn get(&mut self, f: Field) -> u32 {
        let id = self.me;
        let state = self.runner.server.state(id);
        let creature = self.runner.creature_of(id).map(|c| &c.data);
        match f {
            field::ID => id,
            field::ANIMATION => state.map_or(10000, |s| s.motion.animation),
            field::DETECT_MODE => state.map_or(crate::perception::DETECT_ON_LOAD, |s| s.perception.detect_mode) as u32,
            field::SEARCH_DAY => state.map_or(0, |s| s.last_trap_search.0),
            field::SEARCH_MS => state.map_or(0, |s| s.last_trap_search.1),
            field::PARTY_MEMBER => u32::from(self.runner.party_member(id)),
            field::SNEAKING => state.map_or(0, |s| u32::from(s.perception.stealth_mode != 0)),
            field::IS_PC => creature.map_or(0, |c| c.stats.is_pc),
            field::FACTION => creature.map_or(0, |c| c.stats.faction),
            _ => 0,
        }
    }

    fn set(&mut self, f: Field, value: u32) {
        let state = self.runner.server.state_mut(self.me);
        match f {
            field::SEARCH_DAY => state.last_trap_search.0 = value,
            field::SEARCH_MS => state.last_trap_search.1 = value,
            _ => {}
        }
    }

    fn world_time(&mut self) -> (u32, u32) {
        self.runner.now()
    }

    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        self.runner.server.clock.subtract(a, b)
    }

    fn has_area(&mut self) -> bool {
        self.runner.server.area.is_some()
    }

    fn area_count(&mut self) -> i32 {
        self.mines.len() as i32
    }

    fn area_id_at(&mut self, index: i32) -> u32 {
        self.mines.get(index as usize).copied().unwrap_or(0)
    }

    fn object_exists(&mut self, id: u32) -> bool {
        self.runner.thing(id).is_some()
    }

    fn is_trap(&mut self, id: u32, kind: Trap) -> bool {
        match (self.runner.thing(id), kind) {
            (Some(Thing::Trigger(_)), Trap::Trigger) => true,
            (Some(Thing::Door(_)), Trap::Door) => true,
            (Some(Thing::Placeable(_)), Trap::Placeable) => true,
            _ => false,
        }
    }

    fn roll_d10(&mut self) -> u16 {
        (self.runner.rand() % 10 + 1) as u16
    }

    fn client_creature(&mut self) -> Option<(u32, u8)> {
        let sneaking = self.runner.server.state(self.me).map_or(0, |s| u8::from(s.perception.stealth_mode != 0));
        Some((1, sneaking))
    }

    fn nearest_point(&mut self, trigger: u32, at: [f32; 3]) -> [f32; 3] {
        let Some(Thing::Trigger(t)) = self.runner.thing(trigger) else {
            return at;
        };
        if t.points.is_empty() {
            return t.object.position();
        }
        // Nearest point along trigger polygon vertices (or centroid if inside); also check centroid
        // so walking right up to the mine's visual model always registers within range.
        let mut best = [0.0f32; 3];
        let mut best_d2 = f32::INFINITY;
        let mut sum = [0.0f32; 3];
        for p in &t.points {
            let pt = p.map(f32::from_bits);
            sum[0] += pt[0];
            sum[1] += pt[1];
            sum[2] += pt[2];
            let dx = at[0] - pt[0];
            let dy = at[1] - pt[1];
            let dz = at[2] - pt[2];
            let d2 = dx * dx + dy * dy + dz * dz;
            if d2 < best_d2 {
                best_d2 = d2;
                best = pt;
            }
        }
        let n = t.points.len() as f32;
        let center = [sum[0] / n, sum[1] / n, sum[2] / n];
        let dx = at[0] - center[0];
        let dy = at[1] - center[1];
        let dz = at[2] - center[2];
        if dx * dx + dy * dy + dz * dz < best_d2 { center } else { best }
    }

    fn detected_count(&mut self, object: u32, _kind: Trap, id: u32) -> i32 {
        self.runner.server.state(object).map_or(0, |s| s.trap_found_by.iter().filter(|&&d| d == id).count() as i32)
    }

    fn trapped(&mut self, object: u32, kind: Trap) -> u32 {
        match (self.runner.thing(object), kind) {
            (Some(Thing::Trigger(t)), Trap::Trigger) => u32::from(t.is_trap != 0 && t.trap_detectable != 0),
            (Some(Thing::Door(d)), Trap::Door) => u32::from(d.trap_flag != 0 && d.trap_detectable != 0),
            (Some(Thing::Placeable(p)), Trap::Placeable) => u32::from(p.trap_flag != 0 && p.trap_detectable != 0),
            _ => 0,
        }
    }

    fn position(&mut self, object: u32) -> [f32; 3] {
        self.runner.thing(object).map_or([0.0; 3], |t| t.object().position())
    }

    fn own_position(&mut self) -> [f32; 3] {
        self.position(self.me)
    }

    fn reputation(&mut self, object: u32, toward: u32) -> i32 {
        self.runner.reputation(object, toward).unwrap_or(50)
    }

    fn trap_faction(&mut self, object: u32, kind: Trap) -> u32 {
        match (self.runner.thing(object), kind) {
            (Some(Thing::Trigger(t)), Trap::Trigger) => t.faction,
            (Some(Thing::Door(d)), Trap::Door) => d.faction,
            (Some(Thing::Placeable(p)), Trap::Placeable) => p.faction,
            _ => 0,
        }
    }

    fn skill_rank(&mut self, skill: u8) -> i8 {
        let Some(c) = self.runner.creature_of(self.me) else { return 0 };
        let effective = self.runner.server.rules.rule_tables.as_ref().and_then(|tables| {
            let view = tsl_world::rules_view::RulesView::new(tables, vec![&c.data], crate::creature_stats::rules_server(self.runner));
            tsl_rules::stats::skill_rank(&view, ObjectId(self.me), skill, None, false).ok()
        });
        effective.unwrap_or_else(|| c.data.stats.rules.skill_ranks.get(skill as usize).copied().unwrap_or(0) as u8) as i8
    }

    fn detect_dc(&mut self, object: u32, kind: Trap) -> i32 {
        match (self.runner.thing(object), kind) {
            (Some(Thing::Trigger(t)), Trap::Trigger) => self.detect_dc_of(t.trap_type, t.detect_dc_mod),
            (Some(Thing::Door(d)), Trap::Door) => self.detect_dc_of(d.trap_type, u32::from(d.trap_detect_dc)),
            (Some(Thing::Placeable(p)), Trap::Placeable) => self.detect_dc_of(p.trap_type, u32::from(p.trap_detect_dc)),
            _ => 99,
        }
    }

    fn detected(&mut self, object: u32, _kind: Trap) -> u32 {
        u32::from(self.runner.server.state(object).is_some_and(|s| s.trap_flagged))
    }

    fn client_party_count(&mut self) -> i32 {
        let p = &self.runner.server.party;
        if !p.creatures.is_empty() { p.creatures.len() as i32 } else { p.client_slots.len() as i32 }
    }

    fn client_party_id(&mut self, index: i32) -> u32 {
        let p = &self.runner.server.party;
        let list = if !p.creatures.is_empty() { &p.creatures } else { &p.client_slots };
        list.get(index as usize).copied().unwrap_or(0)
    }

    fn call(&mut self, call: DetectCall) {
        match call {
            DetectCall::AiMasterBusy => {}
            DetectCall::Feedback { trigger, roll, rank, dc } => {
                if self.runner.party_member(self.me) {
                    self.runner.server.party.calls.push(crate::party_world::Call::TrapDetected {
                        creature: self.me,
                        trigger,
                        roll,
                        rank,
                        dc,
                    });
                }
            }
            DetectCall::AddUnique { object, id, .. } => {
                let share_party = self.runner.party_member(self.me) || self.runner.party_member(id);
                let members: Vec<u32> = if share_party {
                    self.runner
                        .server
                        .party
                        .creatures
                        .iter()
                        .chain(self.runner.server.party.client_slots.iter())
                        .copied()
                        .collect()
                } else {
                    Vec::new()
                };
                let list = &mut self.runner.server.state_mut(object).trap_found_by;
                if !list.contains(&id) {
                    list.push(id);
                }
                for pm in members {
                    if pm != 0 && !list.contains(&pm) {
                        list.push(pm);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_world::c2da::C2da;

    fn runner_with_traps(difficulty: u8) -> Runner {
        let mut r = Runner::new(
            crate::server::Server::blank_for_test(),
            tsl_nwscript::nss::Definitions { functions: Vec::new(), constants: Vec::new(), engine_types: Vec::new() },
        );
        // Minimal 2DA v2.b binary or parsed table: use C2da::from_columns_rows if available, or 2DA V2.b bytes.
        // Build a valid 2DA V2.b buffer with 16 rows where row 14=10, row 15=15.
        let mut buf = Vec::new();
        buf.extend_from_slice(b"2DA V2.b\n");
        buf.extend_from_slice(b"DetectDCMod\0\0");
        let rows = 16u32;
        buf.extend_from_slice(&rows.to_le_bytes());
        for i in 0..rows {
            buf.extend_from_slice(format!("{i}\t").as_bytes());
        }
        // Data block: "0\0" at 0, "10\0" at 2, "15\0" at 5
        let data = b"0\010\015\0";
        for i in 0..rows {
            let off: u16 = match i {
                14 => 2,
                15 => 5,
                _ => 0,
            };
            buf.extend_from_slice(&off.to_le_bytes());
        }
        buf.extend_from_slice(&(data.len() as u16).to_le_bytes());
        buf.extend_from_slice(data);
        let c2da = C2da::load(&buf).expect("valid 2da");
        r.server.rules.insert(Table::Traps, c2da);
        r.server.rules.difficulty = difficulty;
        r
    }

    #[test]
    fn detect_dc_does_not_double_count_preloaded_trigger_dc() {
        let mut r = runner_with_traps(1);
        let sim = SimDetect { runner: &mut r, me: 1, mines: Vec::new() };
        // Trigger::load already copies traps.2da DetectDCMod (15) into Trigger.detect_dc_mod.
        assert_eq!(sim.detect_dc_of(15, 15), 15);
        // Fallback to traps.2da when field is 0.
        assert_eq!(sim.detect_dc_of(15, 0), 15);
        assert_eq!(sim.detect_dc_of(14, 10), 10);

        let mut r_easy = runner_with_traps(0);
        let sim_easy = SimDetect { runner: &mut r_easy, me: 1, mines: Vec::new() };
        assert_eq!(sim_easy.detect_dc_of(15, 15), 10);

        let mut r_hard = runner_with_traps(2);
        let sim_hard = SimDetect { runner: &mut r_hard, me: 1, mines: Vec::new() };
        assert_eq!(sim_hard.detect_dc_of(15, 15), 20);
    }
}
