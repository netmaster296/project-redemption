//! tsl-actions' heartbeat lifts in the simulation (heartbeat.rs there): AIUpdate's hit point
//! and Force regeneration and the excited state timer
//! and tsl-ai's ComputeAIState over the creature's queue.
//!
//! The creature is read and written through tsl-world's rules view (its hit points, stats
//! feats, skill ranks, effects, Force points); regeneration.2da is the rules' table
//! (`CombatTables::regeneration`). The stats' fractions live beside the creature
//! (`State::regeneration`). The excited state is a field kept beside the combat round.
//!
//! Not modelled, counted in `Stats::engine_not_modelled`: the room's Force rating (
//! tsl-world doesn't keep the area's ForceRating list; 0, which is what the game reads for a
//! position in no room with the runtime `uninitialized = zero`), weapon test (form
//! 0x107 in combat: answered 0), the battle music (the client's). (the Force point
//! fraction) is srv-cre-stats-rest's to lift; its few steps are repeated here so the simulation
//! can run (`force_fraction`).

use std::ffi::CStr;

use tsl_actions::field::{Base, Field};
use tsl_actions::heartbeat::{self as lift, Call, Regeneration, Timers};
use tsl_combat::CreatureField;
use tsl_combat::Fields;
use tsl_rules::{Ability, CreatureStats, Creatures, Effects};
use tsl_world::ObjectId;
use tsl_world::rules_view::RulesView;

use crate::script::{Observer, Runner};

/// The lifts run (the default); `TSL_SIM_NO_HEARTBEAT=1` counts the calls as not modelled
/// instead, as before them (to compare a replay with and without).
pub fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TSL_SIM_NO_HEARTBEAT").is_none())
}

impl Runner {
    /// and for a creature (AIUpdate's step 8): false when the rules
    /// view couldn't be made (no rules tables or no area).
    pub fn regenerate(&mut self, id: u32, observer: &mut dyn Observer) -> bool {
        let _ = observer;
        let mut fractions = self.server.state(id).map_or((0.0, 0.0), |s| s.regeneration);
        let has_area = self.server.area.is_some();
        let elapsed = self.server.state(id).map_or(0, |s| s.motion.elapsed);
        let mut unmodelled = Vec::new();
        let hold = self.server.party.disable_regen;
        let done = crate::combat::with_creature_view(self, id, |v| {
            let mut w = SimRegen { v, c: ObjectId(id), fractions: &mut fractions, elapsed, has_area, hold, unmodelled: &mut unmodelled, left: false };
            lift::regenerate_hit_points(&mut w);
            lift::regenerate_force(&mut w);
            !w.left
        });
        for what in unmodelled {
            self.not_modelled(what);
        }
        if done == Some(true) {
            self.server.state_mut(id).regeneration = fractions;
            true
        } else {
            self.not_modelled("AIUpdate: regeneration (a creature the rules view can't answer)");
            false
        }
    }

    /// CSWSCreature::UpdateExcitedStateTimer for a creature.
    pub fn update_excited_state_timer(&mut self, id: u32) {
        let mut w = SimTimers { r: self, id };
        lift::update_excited_state_timer(&mut w);
    }

    /// for a creature: sets the excitement countdown and switches battle music on
    /// when this creature is the controlled client creature with a living hostile within 30 m.
    pub fn excite(&mut self, id: u32, row: u8) {
        let mut w = SimTimers { r: self, id };
        lift::excite(&mut w, row);
    }

    /// CSWSCreature::ComputeAIState: the state from the queue's nodes (an attack's
    /// target its first word) and the creature's own action (/, which the simulation
    /// doesn't keep: 0xffff, nothing).
    pub fn compute_ai_state(&mut self, id: u32) {
        let nodes: Vec<(u32, u32)> = self.server.state(id).map_or_else(Vec::new, |s| s.actions.nodes.iter().map(|n| (n.kind, n.word(0))).collect());
        let (state, target) = tsl_ai::state::compute_ai_state(&nodes, 0xffff, lift::INVALID);
        crate::combat::set_field(self, id, AI_STATE, state as u32);
        crate::combat::set_field(self, id, AI_STATE_TARGET, target);
    }
}

pub const AI_STATE: CreatureField = CreatureField(0x1116, 1);
pub const AI_STATE_TARGET: CreatureField = CreatureField(0x1118, 4);

/// : tsl-rules' lift (`stats_rest::add_force_fraction`).
fn force_fraction(acc: f32, amount: f32) -> (f32, i16) {
    tsl_rules::stats_rest::add_force_fraction(acc, amount)
}

struct SimRegen<'a, 'v> {
    v: &'a mut RulesView<'v>,
    c: ObjectId,
    fractions: &'a mut (f32, f32),
    elapsed: u32,
    has_area: bool,
    /// The party table's (DisableHealthRegen's value).
    hold: u32,
    unmodelled: &'a mut Vec<&'static str>,
    /// A read the view left (a creature it can't answer for): the regeneration is abandoned.
    left: bool,
}

impl SimRegen<'_, '_> {
    fn answer<T: Default>(&mut self, a: tsl_rules::Answer<T>) -> T {
        a.unwrap_or_else(|_| {
            self.left = true;
            T::default()
        })
    }
}

impl Regeneration for SimRegen<'_, '_> {
    fn get(&mut self, f: Field) -> u32 {
        use lift::field::*;
        let s = self.c;
        match f {
            _ if f == ELAPSED => self.elapsed,
            _ if f == IN_COMBAT => self.v.creature_field(self.c, CreatureField(0x520, 4)),
            _ if f == COMBAT_KIND => self.v.creature_field(self.c, CreatureField(0x11e8, 1)) & 0xff,
            _ if f == CURRENT_FORM => self.v.creature(self.c).map_or(0, |c| c.current_form),
            _ if f == RACE => self.v.race(s) as u32,
            _ if f == CON_MODIFIER => self.v.ability_modifier(s, Ability::Con) as u8 as u32,
            _ if f == WIS_MODIFIER => self.v.ability_modifier(s, Ability::Wis) as u8 as u32,
            _ if f == FORCE_POINTS => self.v.force_points(s) as u16 as u32,
            _ if f == FORCE_BONUS => self.v.force_points_bonus(s) as u32,
            _ if f == ALIGNMENT => self.v.alignment(s) as u16 as u32,
            _ if f == HIT_POINT_FRACTION => self.fractions.0.to_bits(),
            _ => {
                self.left = true;
                0
            }
        }
    }

    fn set(&mut self, f: Field, value: u32) {
        use lift::field::*;
        if f == HIT_POINT_FRACTION {
            self.fractions.0 = f32::from_bits(value);
        } else if f == FORCE_POINTS {
            self.v.set_force_points(self.c, value as u16 as i16);
        } else {
            self.left = true;
        }
    }

    fn max_hit_points(&mut self) -> i16 {
        let a = tsl_rules::creature::max_hit_points_virtual(&*self.v, self.c, true);
        self.answer(a)
    }

    fn current_hit_points(&mut self) -> i16 {
        let a = self.v.current_hit_points_alone(self.c);
        self.answer(a)
    }

    /// The party table's : DisableHealthRegen's value.
    fn party_table_hold(&mut self) -> u32 {
        self.hold
    }

    fn regeneration(&mut self, label: &'static CStr) -> f32 {
        let Some(t) = self.v.tables.combat.regeneration.as_ref() else {
            self.left = true;
            return 0.0;
        };
        let row = t.row_by_label(label.to_bytes()).unwrap_or(-1);
        t.float_entry(row, lift::COLUMN.to_bytes()).0
    }

    fn skill_rank(&mut self, skill: u8) -> i8 {
        self.v.skill_rank(self.c, skill)
    }

    fn has_feat(&mut self, feat: u16) -> bool {
        tsl_rules::stats::has_feat(&*self.v, self.c, feat)
    }

    fn effect_types(&mut self) -> Vec<u16> {
        let n = self.v.effect_count(self.c).max(0) as usize;
        (0..n).map(|i| self.v.effect_type(self.v.effect(self.c, i))).collect()
    }

    fn effect_integer(&mut self, index: usize) -> i32 {
        let e = self.v.effect(self.c, index);
        self.v.effect_int(e, 0)
    }

    fn has_area(&mut self) -> bool {
        self.has_area
    }

    fn max_force_points(&mut self) -> i16 {
        let a = tsl_rules::creature::max_force_points(&*self.v, self.c);
        self.answer(a)
    }

    fn force_rating_here(&mut self) -> i32 {
        self.unmodelled.push("AIUpdate: the room's Force rating");
        0
    }

    fn form_weapon(&mut self) -> u32 {
        self.unmodelled.push("AIUpdate: weapon test (0 here)");
        0
    }

    fn add_force_fraction(&mut self, amount: f32) -> i16 {
        let (left, whole) = force_fraction(self.fractions.1, amount);
        self.fractions.1 = left;
        whole
    }

    fn call(&mut self, call: Call) {
        match call {
            Call::SetCurrentHitPoints(hp) => tsl_rules::attributes::set_current_hit_points(&mut *self.v, self.c, hp),
            _ => self.left = true,
        }
    }
}

/// The elapsed time and the excitement as AIUpdate's fields over the simulation.
struct SimTimers<'a> {
    r: &'a mut Runner,
    id: u32,
}

impl Timers for SimTimers<'_> {
    fn get(&mut self, f: Field) -> u32 {
        match f.base {
            Base::Creature if f == lift::field::ELAPSED => self.r.server.state(self.id).map_or(0, |s| s.motion.elapsed),
            Base::Creature => crate::combat::field(self.r, self.id, CreatureField(f.offset, f.width)),
            // The area's music object: the client's (there is one wherever music plays).
            _ => 1,
        }
    }

    fn set(&mut self, f: Field, value: u32) {
        if f.base == Base::Creature {
            crate::combat::set_field(self.r, self.id, CreatureField(f.offset, f.width), f.fit(value));
        }
    }

    /// Vanilla `GetClientObjectByObjectId(id)`: only the player's controlled creature switches battle music.
    fn client_object(&mut self) -> bool {
        crate::creature_ops::has_client(self.r, self.id)
    }

    fn has_area(&mut self) -> bool {
        self.r.server.area.is_some()
    }

    fn duration(&mut self, row: u8) -> Option<u32> {
        let table = self.r.server.excited_durations.get_or_insert_with(|| {
            let bytes = self.r.server.resman.read("excitedduration", tsl_formats::ResType(2017)).ok().flatten();
            let parsed = bytes.as_deref().and_then(|b| tsl_formats::twoda::TwoDA::parse(b).ok());
            match parsed {
                Some(t) => (0..t.row_labels.len())
                    .map(|i| t.get(i, "duration").and_then(|s| s.trim().parse::<u32>().ok()))
                    .collect(),
                None => vec![Some(5000), Some(15000), Some(10000)],
            }
        });
        table.get(usize::from(row)).copied().flatten()
    }

    fn target_within_30(&mut self) -> u32 {
        let Some(me) = self.r.creature_of(self.id) else { return lift::INVALID };
        let origin = me.data.object.position();
        let Some(area) = self.r.server.area.as_ref() else { return lift::INVALID };
        let nearby: Vec<u32> = area
            .objects
            .values()
            .filter_map(|t| {
                let crate::area::Thing::Creature(c) = t else { return None };
                let cid = c.data.object.id.0;
                if cid == self.id {
                    return None;
                }
                let p = c.data.object.position();
                let dx = p[0] - origin[0];
                let dy = p[1] - origin[1];
                let dz = p[2] - origin[2];
                (dx * dx + dy * dy + dz * dz <= 900.0).then_some(cid)
            })
            .collect();
        for cid in nearby {
            if self.r.get_dead(cid) {
                continue;
            }
            if self.r.reputation(self.id, cid).is_some_and(|rep| rep <= 10)
                || self.r.reputation(cid, self.id).is_some_and(|rep| rep <= 10)
            {
                return cid;
            }
        }
        lift::INVALID
    }

    fn call(&mut self, call: Call) {
        if let Call::BattleMusic(on) = call {
            use tsl_nwscript::commands::presentation::{MusicOp, Request};
            let area = self.r.server.area_id();
            crate::presentation::push_request(self.r, Request::Music { area, op: MusicOp::BattlePlaying(on != 0) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_force_fraction_floors_and_ceils_below_zero() {
        assert_eq!(force_fraction(0.25, 1.0), (0.25, 1));
        let (left, whole) = force_fraction(0.0, -1.5);
        assert_eq!((left, whole), (-0.5, -1));
    }
}
