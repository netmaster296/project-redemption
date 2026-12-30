//! CSWSCreature::AIUpdate and CSWSCreature::ClearAction in the simulation:
//! tsl-actions' lifts (`ai_update`, `clear`) over the simulation's creatures.
//!
//! AIUpdate (`Runner::ai_update`, a creature's turn in tsl-events' UpdateState): the AI levels are
//! tsl-events' lists (`Server::ai`: read from them, the party's SetAILevel(4) through
//! `tsl_events::ai::set_ai_level`; the fight's and the idle levels counted, not applied: see
//! `SimAiUpdate::call`); OnSpawn
//! the heartbeat and the perception are `Runner::spawn_in`; the time since the last update is the
//! creature's `Motion::elapsed`, the combat round's timers tsl-combat's tick (`combat::tick`)
//! RunActions tsl-actions' (`Runner::run_actions`); the height under the creature is the area's
//! walkmesh's (tsl-walkmesh's CSWSArea::ComputeHeight, no room hint; over no room the creature
//! keeps its height, where the game's would be 0), its position set when it changes; the stealth XP is the area header's; the timers AIUpdate counts down live beside the
//! creature's combat round (tsl-combat's creature fields). Not modelled, counted in
//! `Stats::engine_not_modelled`: the calls of engine code the simulation doesn't have (the
//! trap search, the activity and combat state, the combat script every 3 s - tsl-combat's rounds
//! don't yet reset its timer where the game's do -, the action bar) and the client party slot's
//! position (the client's). The regeneration, the excited state timer and ComputeAIState are
//! tsl-actions' and tsl-ai's lifts (heartbeat.rs).

use tsl_actions::ai_update::{self as lift, AiCall, AiUpdateWorld, Global};
use tsl_actions::clear::{self, ClearCall, ClearNode, ClearWorld, Placeable};
use tsl_actions::field::{Base, Field};
use tsl_combat::CreatureField;

use crate::actions::Node;
use crate::area::Thing;
use crate::script::{Observer, Runner};

const INVALID: u32 = 0x7f00_0000;

#[derive(Default)]
pub(crate) struct WalkProf {
    pub(crate) spawn_ns: u64,
    pub(crate) percep_ns: u64,
    pub(crate) actions_ns: u64,
    pub(crate) height_ns: u64,
    pub(crate) traps_ns: u64,
    pub(crate) effects_ns: u64,
    pub(crate) regen_ns: u64,
    pub(crate) cinfo_ns: u64,
    pub(crate) other_ai_ns: u64,
    pub(crate) noncr_ns: u64,
    pub(crate) events_ns: u64,
    pub(crate) clupd_ns: u64,
    pub(crate) qwalk_ns: u64,
    pub(crate) path_ns: u64,
    pub(crate) walk_ns: u64,
    pub(crate) path_calls: u32,
    pub(crate) walk_calls: u32,
    pub(crate) effects_calls: u32,
    pub(crate) uv_calls: u32,
    pub(crate) los_calls: u32,
    pub(crate) walls_calls: u32,
    pub(crate) views_built: u32,
}

/// Zero-allocation per-frame simulation timing snapshot captured on every `Runner::frame`
/// for live hitch telemetry (`perf_telemetry.rs`).
#[derive(Clone, Copy, Debug)]
pub struct SimFrameTelemetry {
    pub total_ms: f32,
    pub path_ms: f32,
    pub path_calls: u32,
    pub script_ms: f32,
    pub script_calls: u32,
    pub client_update_ms: f32,
    pub slow_path_ms: f32,
    pub slow_path_entity: [u8; 32],
    pub slow_path_entity_len: u8,
    pub slow_script_ms: f32,
    pub slow_script: [u8; 32],
    pub slow_script_len: u8,
}

impl Default for SimFrameTelemetry {
    fn default() -> Self {
        Self {
            total_ms: 0.0,
            path_ms: 0.0,
            path_calls: 0,
            script_ms: 0.0,
            script_calls: 0,
            client_update_ms: 0.0,
            slow_path_ms: 0.0,
            slow_path_entity: [0; 32],
            slow_path_entity_len: 0,
            slow_script_ms: 0.0,
            slow_script: [0; 32],
            slow_script_len: 0,
        }
    }
}

impl SimFrameTelemetry {
    #[inline]
    pub fn slow_path_entity_str(&self) -> &str {
        std::str::from_utf8(&self.slow_path_entity[..self.slow_path_entity_len as usize]).unwrap_or("")
    }

    #[inline]
    pub fn slow_script_str(&self) -> &str {
        std::str::from_utf8(&self.slow_script[..self.slow_script_len as usize]).unwrap_or("")
    }

    #[inline]
    pub(crate) fn record_slow_path(&mut self, ms: f32, label: &str) {
        if ms > self.slow_path_ms {
            self.slow_path_ms = ms;
            let bytes = label.as_bytes();
            let n = bytes.len().min(self.slow_path_entity.len());
            self.slow_path_entity[..n].copy_from_slice(&bytes[..n]);
            self.slow_path_entity_len = n as u8;
        }
    }

    #[inline]
    pub(crate) fn record_slow_script(&mut self, ms: f32, name: &str) {
        if ms > self.slow_script_ms {
            self.slow_script_ms = ms;
            let bytes = name.as_bytes();
            let n = bytes.len().min(self.slow_script.len());
            self.slow_script[..n].copy_from_slice(&bytes[..n]);
            self.slow_script_len = n as u8;
        }
    }
}

std::thread_local! {
    pub(crate) static WALK_PROF_DATA: std::cell::RefCell<WalkProf> = std::cell::RefCell::new(WalkProf::default());
    pub(crate) static SIM_FRAME_TELEM: std::cell::Cell<SimFrameTelemetry> = const { std::cell::Cell::new(SimFrameTelemetry {
        total_ms: 0.0,
        path_ms: 0.0,
        path_calls: 0,
        script_ms: 0.0,
        script_calls: 0,
        client_update_ms: 0.0,
        slow_path_ms: 0.0,
        slow_path_entity: [0; 32],
        slow_path_entity_len: 0,
        slow_script_ms: 0.0,
        slow_script: [0; 32],
        slow_script_len: 0,
    }) };
}

/// Resets the thread-local per-frame simulation telemetry accumulator at the start of `Runner::frame`.
#[inline]
pub fn reset_sim_frame_telemetry() {
    SIM_FRAME_TELEM.set(SimFrameTelemetry::default());
}

/// Reads the thread-local per-frame simulation telemetry captured during the latest `Runner::frame`.
#[inline]
pub fn last_sim_frame_telemetry() -> SimFrameTelemetry {
    SIM_FRAME_TELEM.get()
}

#[inline]
pub(crate) fn update_sim_frame_telemetry(f: impl FnOnce(&mut SimFrameTelemetry)) {
    let mut t = SIM_FRAME_TELEM.get();
    f(&mut t);
    SIM_FRAME_TELEM.set(t);
}

#[inline]
pub(crate) fn walk_prof_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("PR_PROFILE_WALK").is_ok_and(|v| !v.is_empty() && v != "0"))
}

pub(crate) fn walk_prof_reset() {
    WALK_PROF_DATA.with(|d| *d.borrow_mut() = WalkProf::default());
}

pub(crate) fn walk_prof_dump(frame: u64, of_day: u32, ml_ms: f64, post_ms: f64) {
    WALK_PROF_DATA.with(|d| {
        let p = d.borrow();
        eprintln!(
            "      [sim-sub f={frame:03} day={of_day}] ml={ml_ms:.2}ms | spn={:.2}(prc={:.2}) act={:.2}(path={:.2}/{} walk={:.2}/{}) eff={:.2}(n={}) rgn={:.2} cinf={:.2} ncr={:.2} ev={:.2} clu={:.2} qw={:.2} oth={:.2}",
            p.spawn_ns as f64 / 1e6,
            p.percep_ns as f64 / 1e6,
            p.actions_ns as f64 / 1e6,
            p.path_ns as f64 / 1e6,
            p.path_calls,
            p.walk_ns as f64 / 1e6,
            p.walk_calls,
            p.effects_ns as f64 / 1e6,
            p.effects_calls,
            p.regen_ns as f64 / 1e6,
            p.cinfo_ns as f64 / 1e6,
            p.noncr_ns as f64 / 1e6,
            p.events_ns as f64 / 1e6,
            p.clupd_ns as f64 / 1e6,
            p.qwalk_ns as f64 / 1e6,
            (p.other_ai_ns + p.height_ns + p.traps_ns) as f64 / 1e6 + post_ms,
        );
    });
}

impl Runner {
    /// AIUpdate runs the combat script (slot 6) every 3 s of combat (`combat_script`).
    pub fn enable_combat_script(&mut self) {
        self.combat_script = Some(true);
    }

    /// AIUpdate does not run it, whatever `live` says.
    pub fn disable_combat_script(&mut self) {
        self.combat_script = Some(false);
    }

    /// The creature's action queue as a log line has it: each action by its handler's name, a move with its goal,
    /// and the objects an action names.
    fn queue_text(&self, id: u32) -> String {
        let Some(state) = self.server.state(id) else { return "[]".into() };
        let nodes: Vec<String> = state
            .actions
            .nodes
            .iter()
            .map(|n| {
                let name = tsl_actions::run::CALLS.iter().find(|c| c.kind == n.kind).map_or_else(|| format!("action {:#x}", n.kind), |c| c.name.trim_start_matches("CSWSCreature::").trim_start_matches("CSWSObject::").to_string());
                if n.kind == tsl_nwscript::commands::actions::kind::MOVE_TO_POINT {
                    let f = |i: usize| f32::from_bits(n.word(i));
                    let target = n.word(4);
                    let target = if target == INVALID { String::new() } else { format!(" to {}", crate::action_log::who(self, target)) };
                    return format!("{name} ({:.2}, {:.2}, {:.2}){target}", f(0), f(1), f(2));
                }
                let objects: Vec<String> = n.params.iter().filter_map(|p| match p {
                    crate::actions::Param::Object(o) if *o != INVALID => Some(crate::action_log::who(self, *o)),
                    _ => None,
                }).collect();
                if objects.is_empty() { name } else { format!("{name} {}", objects.join(", ")) }
            })
            .collect();
        format!("[{}]", nodes.join("; "))
    }

    /// CSWSCreature::AIUpdate: tsl-actions' lift over the simulation (`SimAiUpdate`).
    pub fn ai_update(&mut self, id: u32, observer: &mut dyn Observer) {
        let mut w = SimAiUpdate { r: self, id, observer };
        lift::ai_update(&mut w);
    }

    /// CSWSCreature::ClearAction(node, head) for a creature, CSWSObject::ClearAction
    /// for anything else: 1 when the node may go.
    pub fn clear_action(&mut self, id: u32, node: &Node, head: u32) -> u32 {
        let view = ClearNode { kind: node.kind, clearable: node.clearable as u32, words: [node.word(0), node.word(1)] };
        let mut w = SimClear { r: self, id, kind: view.kind };
        if w.r.creature_of(id).is_none() {
            return clear::object_clear_action(&mut w, &view);
        }
        let answer = clear::clear_action(&mut w, &view, head);
        if answer == 1 {
            crate::combat::clear_action(self, id, view.kind as u16, head != 0);
        }
        answer
    }

    /// An engine call a lift makes that the simulation doesn't model.
    pub(crate) fn not_modelled(&mut self, what: &str) {
        *self.stats.engine_not_modelled.entry(what.to_string()).or_default() += 1;
    }
}

/// A creature field kept beside its combat round (tsl-combat's store), by AIUpdate's field.
fn round_field(f: Field) -> CreatureField {
    CreatureField(f.offset, f.width)
}

/// AIUpdate over the simulation.
pub(crate) struct SimAiUpdate<'a> {
    pub(crate) r: &'a mut Runner,
    pub(crate) id: u32,
    pub(crate) observer: &'a mut dyn Observer,
}

impl SimAiUpdate<'_> {
    fn position(&self) -> Option<[u32; 3]> {
        self.r.thing(self.id).map(|t| t.object().position().map(f32::to_bits))
    }

    fn area_header(&self) -> Option<&tsl_world::Area> {
        self.r.server.area.as_ref().map(|a| &a.header)
    }
}

impl AiUpdateWorld for SimAiUpdate<'_> {
    fn get(&mut self, f: Field) -> u32 {
        use lift::field::*;
        let r = &*self.r;
        let id = self.id;
        let motion = |m: fn(&crate::walk::Motion) -> u32| r.server.state(id).map_or(0, |s| m(&s.motion));
        match f {
            ID => id,
            AI_LEVEL => r.server.ai.levels.get(&id).map_or(-1, |&l| l as i32) as u32,
            PARTY_MEMBER => r.party_member(id) as u32,
            IS_PC => r.creature_of(id).map_or(0, |c| c.data.stats.is_pc),
            ELAPSED => motion(|m| m.elapsed),
            ANIMATION => motion(|m| m.animation),
            MOVEMENT_STATE => motion(|m| m.movement_state as u32),
            LAST_UPDATE_DAY | LAST_UPDATE_MS => {
                let now = r.now();
                let last = r.server.state(id).and_then(|s| s.motion.last_update).unwrap_or(now);
                if f == LAST_UPDATE_DAY { last.0 } else { last.1 }
            }
            _ if f.base == Base::Creature && (f.offset == POSITION.offset || f.offset == POSITION.offset + 4 || f.offset == POSITION.offset + 8) => {
                self.position().map_or(0, |p| p[((f.offset - POSITION.offset) / 4) as usize])
            }
            AREA_PLAYERS => (!r.server.party.creatures.is_empty()) as u32,
            AREA_STEALTH_XP_CURRENT => self.area_header().map_or(0, |h| h.stealth_xp_current),
            AREA_STEALTH_XP_LOSS => self.area_header().map_or(0, |h| h.stealth_xp_loss),
            AREA_STEALTH_XP_ENABLED => self.area_header().map_or(0, |h| h.stealth_xp_enabled),
            _ if f.base == Base::Creature => crate::combat::field(r, id, round_field(f)),
            _ => 0,
        }
    }

    fn set(&mut self, f: Field, value: u32) {
        use lift::field::*;
        let id = self.id;
        match f {
            ELAPSED => self.r.server.state_mut(id).motion.elapsed = value,
            LAST_UPDATE_DAY | LAST_UPDATE_MS => {
                if self.r.object_kind(id).is_none() {
                    return;
                }
                let now = self.r.now();
                let m = &mut self.r.server.state_mut(id).motion;
                let last = m.last_update.unwrap_or(now);
                m.last_update = Some(if f == LAST_UPDATE_DAY { (value, last.1) } else { (last.0, value) });
            }
            _ if f.base == Base::Creature => crate::combat::set_field(self.r, id, round_field(f), f.fit(value)),
            _ => {}
        }
    }

    /// No debug listing, no here.
    fn global(&mut self, _g: Global) -> u32 {
        0
    }

    fn set_global(&mut self, _g: Global, _value: u32) {}

    /// The simulation's frames have no high-resolution timer (its RunActions has no budget).
    fn high_resolution_timer(&mut self) -> u64 {
        0
    }

    fn server_objects(&mut self) {}

    fn world_time(&mut self) -> (u32, u32) {
        self.r.now()
    }

    /// The simulation's clock doesn't pause: the world time.
    fn pause_time(&mut self) -> (u32, u32) {
        self.r.now()
    }

    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32), out: &mut (u32, u32)) -> u32 {
        match self.r.server.clock.subtract(a, b) {
            Some(d) => {
                *out = d;
                0
            }
            None => 0xffff_fffe,
        }
    }

    fn has_area(&mut self) -> bool {
        self.r.server.area.is_some()
    }

    /// tsl-walkmesh's CSWSArea::ComputeHeight (the found face; the room hint isn't kept here).
    /// Over no room the game's answers 0 and the creature sinks to it; here it keeps its height
    /// (an area without a walkmesh - the tests' - would put every creature at 0).
    fn compute_height(&mut self, point: [u32; 3], room: &mut u32, _hint: bool) -> u32 {
        let t0 = walk_prof_enabled().then(std::time::Instant::now);
        let p = point.map(f32::from_bits);
        let Some(area) = self.r.server.area.as_ref() else { return point[2] };
        let res = match tsl_walkmesh::compute_height(&area.walkmesh, p, true, None) {
            Ok((height, found)) if found.room.is_some() => {
                *room = found.room.map_or(0, |r| r as u32 + 1);
                height.to_bits()
            }
            Ok(_) => {
                *room = 0;
                point[2]
            }
            // A walkmesh the lift can't read: where it is.
            Err(_) => {
                *room = 1;
                point[2]
            }
        };
        if let Some(t0) = t0 {
            WALK_PROF_DATA.with(|d| d.borrow_mut().height_ns += t0.elapsed().as_nanos() as u64);
        }
        res
    }

    fn player_creature(&mut self) -> u32 {
        self.r.server.party.controlled_creature()
    }

    /// No GUI screen up.
    fn in_game_gui(&mut self, _offset: u16) -> u32 {
        0
    }

    fn client_party_index(&mut self) -> i32 {
        self.r.server.party.client_slots.iter().position(|&c| c == self.id).map_or(-1, |i| i as i32)
    }

    /// The client party's slot heading position (`HEAD_POINT`) from `ClientFollow.image`,
    /// used by `AIUpdate` to recover a party member that ever steps onto an off-walkmesh seam.
    fn client_party_position(&mut self, slot: i32) -> Option<[u32; 3]> {
        use tsl_party::client_party::layout;
        if !(0..layout::SLOTS).contains(&slot) {
            return None;
        }
        let img = self.r.server.party.client_follow.image.as_ref()?;
        let base = layout::slot(slot, layout::HEAD_POINT);
        let p = [img.read(base), img.read(base + 4), img.read(base + 8)];
        if p.iter().all(|&w| f32::from_bits(w).is_finite()) && p != [0, 0, 0] {
            Some(p)
        } else {
            None
        }
    }

    fn compute_safe_location(&mut self, point: &mut [u32; 3]) -> u32 {
        let Some(walker) = self.r.creature_of(self.id).map(|c| c.pathfind) else { return 0 };
        let Some(area) = self.r.server.area.as_ref() else { return 0 };
        let p = point.map(f32::from_bits);
        match area.compute_safe_location(p, 5.0, &walker, true) {
            Ok(Some(safe)) => {
                *point = safe.map(f32::to_bits);
                1
            }
            _ => 0,
        }
    }

    /// The virtual GetDead: `Runner::get_dead`, the live hit points
    /// (not the save's raw CurrentHitPoints, which a loaded or made-by-script creature may leave
    /// at 0 while the rules give it hit points).
    fn dead(&mut self) -> u32 {
        self.r.get_dead(self.id) as u32
    }

    fn current_hit_points(&mut self) -> i16 {
        self.r.current_hp(self.id).unwrap_or(0)
    }

    fn client_party_leader(&mut self) -> u32 {
        self.r.server.party.client_slots.first().copied().unwrap_or(0)
    }

    fn call(&mut self, c: AiCall) {
        let id = self.id;
        match c {
            // The player's and the party's level 4. The fight's and the idle levels (0 and 1 to 2
            // in combat, 2 to 1 or 0 out of it) aren't applied: the frames give every level a
            // round (`SimMaster`), so a level only changes the order, and fighters changing lists
            // as they enter combat made sim/tests/fight.rs's replay of a fight from another seed
            // fall from 65 of 66 attacks to 64 of 75.
            AiCall::SetAiLevel(4) => {
                tsl_events::ai::set_ai_level(&mut self.r.server.ai, id, 4);
            }
            AiCall::SetAiLevel(level) => self.r.not_modelled(&format!("AIUpdate: CServerAIMaster::SetAILevel({level})")),
            AiCall::SpawnInHeartbeatPerception(flag) => {
                let t0 = walk_prof_enabled().then(std::time::Instant::now);
                self.r.spawn_in(id, flag != 0, self.observer);
                if let Some(t0) = t0 {
                    WALK_PROF_DATA.with(|d| d.borrow_mut().spawn_ns += t0.elapsed().as_nanos() as u64);
                }
            }
            AiCall::CombatRoundTimers => {
                let t0 = walk_prof_enabled().then(std::time::Instant::now);
                let elapsed = self.r.server.state(id).map_or(0, |s| s.motion.elapsed);
                crate::combat::tick(self.r, id, elapsed, self.observer);
                if let Some(t0) = t0 {
                    WALK_PROF_DATA.with(|d| d.borrow_mut().other_ai_ns += t0.elapsed().as_nanos() as u64);
                }
            }
            AiCall::RunActions { .. } => {
                let t0 = walk_prof_enabled().then(std::time::Instant::now);
                self.r.run_actions(id, self.observer);
                if let Some(t0) = t0 {
                    let ns = t0.elapsed().as_nanos() as u64;
                    WALK_PROF_DATA.with(|d| d.borrow_mut().actions_ns += ns);
                }
            }
            AiCall::SetPosition(point) => {
                if self.position() != Some(point)
                    && let Some(area) = self.r.server.area.as_mut()
                {
                    area.set_position(tsl_world::ObjectId(id), point, true);
                }
            }
            AiCall::Set578(flag) => {
                crate::combat::set_field(self.r, id, round_field(lift::field::FIELD_578), flag);
                if flag == 1 {
                    crate::combat::set_field(self.r, id, round_field(lift::field::FIELD_57C), 1500);
                }
            }
            // : StealthXPCurrent, no more than StealthXPMax.
            AiCall::SetStealthXp(value) => {
                if let Some(area) = self.r.server.area.as_mut() {
                    area.header.stealth_xp_current = value.min(area.header.stealth_xp_max);
                }
            }
            AiCall::VoidReturn(_) => {}
            AiCall::ConStat => self.r.not_modelled("AIUpdate: CSWSCreatureStats::GetCONStat"),
            // tsl-actions' lift (heartbeat.rs): the countdown; the battle music is the client's.
            AiCall::UpdateExcitedStateTimer if crate::heartbeat::enabled() => self.r.update_excited_state_timer(id),
            AiCall::UpdateExcitedStateTimer => self.r.not_modelled("AIUpdate: CSWSCreature::UpdateExcitedStateTimer"),
            // tsl-rules' effect_ticks over the view: the effects whose time is up are removed (a
            // stun's or knockdown's removal gives the creature back), regeneration, poison and
            // disease tick.
            AiCall::UpdateEffectList(day, ms) => {
                // Fast-skip building a full-area `RulesView` when the creature has no
                // periodic tick effects (Regenerate/Poison/Disease) and no temporary effect
                // whose expiry `(day, ms)` has passed — `effect_ticks::tick_list` is a pure
                // read-only no-op in that case.
                let timer = tsl_rules::world_timer::WorldTimer {
                    ms_per_day: self.r.server.clock.day_ms,
                    seconds_per_day: self.r.server.clock.day_seconds,
                };
                let needs_tick = self.r.creature_of(id).is_some_and(|c| {
                    c.data.effects.iter().any(|e| {
                        matches!(
                            e.kind,
                            tsl_rules::effect_ticks::TYPE_REGENERATE
                                | tsl_rules::effect_ticks::TYPE_POISON
                                | tsl_rules::effect_ticks::TYPE_DISEASE
                        ) || ((e.subtype & tsl_rules::game_effect::DURATION_BITS)
                            == tsl_rules::game_effect::DURATION_TEMPORARY
                            && timer.compare_world_times((day, ms), (e.expiry[0], e.expiry[1])) == 1)
                    })
                });
                if !needs_tick {
                    return;
                }
                let t0 = walk_prof_enabled().then(std::time::Instant::now);
                let ticked = crate::combat::with_view(self.r, self.observer, |v| tsl_rules::effect_ticks::update_effect_list(v, tsl_world::ObjectId(id), (day, ms)));
                if let Some(t0) = t0 {
                    WALK_PROF_DATA.with(|d| {
                        let mut p = d.borrow_mut();
                        p.effects_ns += t0.elapsed().as_nanos() as u64;
                        p.effects_calls += 1;
                    });
                }
                if !matches!(ticked, Some(Ok(()))) {
                    self.r.not_modelled("AIUpdate: CSWSObject::UpdateEffectList (a tick or removal left)");
                }
            }
            // tsl-ai's state.rs over the queue (heartbeat.rs).
            AiCall::ComputeAIState if crate::heartbeat::enabled() => self.r.compute_ai_state(id),
            AiCall::ComputeAIState => self.r.not_modelled("AIUpdate: CSWSCreature::ComputeAIState"),
            AiCall::SearchForTraps => {
                let t0 = walk_prof_enabled().then(std::time::Instant::now);
                self.r.search_for_traps(id);
                if let Some(t0) = t0 {
                    WALK_PROF_DATA.with(|d| d.borrow_mut().traps_ns += t0.elapsed().as_nanos() as u64);
                }
            }
            AiCall::SetActivity(flags, on, extra) => self.r.set_activity(id, flags, on != 0, extra),
            // : out of combat once the combat state's timer has run out (8 s after the
            // last attack queued).
            AiCall::SetCombatState(state, byte, flag) => crate::combat::set_combat_state(self.r, id, state, byte, flag, self.observer),
            // : the script of slot 6 (ScriptEndRound: k_def_combend01 -> k_ai_master for the droids) runs unless
            // the creature is dead (AIUpdate tested that). Off by default: see `Runner::combat_script`.
            AiCall::RunCombatScript if self.r.combat_script_on() => {
                // Do not let enemies re-queue combat attacks/powers every 3 s while an active
                // dialogue or cutscene is playing.
                if crate::dialogue::running(self.r).is_some() {
                    return;
                }
                let script = self.r.creature_of(id).map(|c| c.data.scripts[crate::combat::SCRIPT_END_ROUND].clone()).filter(|s| !s.is_empty());
                if let Some(script) = script {
                    let before = self.r.queue_text(id);
                    self.r.action_script(&script, id, self.observer);
                    // What the run did to the creature's queue, once for each outcome (a line a player's log can read:
                    // which droid the script sent where, or that it left it as it was).
                    let after = self.r.queue_text(id);
                    let name = String::from_utf8_lossy(&script).to_ascii_lowercase();
                    let line = format!("AIUpdate: the end-of-round script {name} ran for {}: its queue {before} -> {after}", crate::action_log::who(self.r, id));
                    crate::action_log::note_keyed(self.r, (id, 0x0056_99bc, &after), line);
                }
            }
            AiCall::RunCombatScript => self.r.not_modelled("AIUpdate: the combat script"),
            // tsl-actions' lifts over the rules view (heartbeat.rs), both at the first call.
            AiCall::RegenerateHitPoints if crate::heartbeat::enabled() => {
                let t0 = walk_prof_enabled().then(std::time::Instant::now);
                self.r.regenerate(id, self.observer);
                if let Some(t0) = t0 {
                    WALK_PROF_DATA.with(|d| d.borrow_mut().regen_ns += t0.elapsed().as_nanos() as u64);
                }
            }
            AiCall::RegenerateForce if crate::heartbeat::enabled() => {}
            AiCall::RegenerateHitPoints => self.r.not_modelled("AIUpdate: hit point regeneration"),
            AiCall::RegenerateForce => self.r.not_modelled("AIUpdate: Force regeneration"),
            AiCall::UpdateActionQueue => self.r.not_modelled("AIUpdate: CSWSCreature::UpdateActionQueue"),
            // tsl-combat's combat_info.rs over the view: the block the saver writes.
            AiCall::UpdateCombatInformation => {
                let t0 = walk_prof_enabled().then(std::time::Instant::now);
                let ok = crate::combat::update_combat_information(self.r, id, self.observer);
                if let Some(t0) = t0 {
                    WALK_PROF_DATA.with(|d| d.borrow_mut().cinfo_ns += t0.elapsed().as_nanos() as u64);
                }
                if !ok {
                    self.r.not_modelled("AIUpdate: CSWSCreatureStats::UpdateCombatInformation (left)");
                }
            }
        }
    }

    /// OnSpawn or an action destroyed it.
    fn gone(&mut self) -> bool {
        self.r.object_kind(self.id).is_none()
    }
}

/// ClearAction over the simulation.
struct SimClear<'a> {
    r: &'a mut Runner,
    id: u32,
    kind: u32,
}

impl SimClear<'_> {
    /// The cases tsl-combat's `round::clear_action` makes (with its own rules: an attack's held
    /// back): an attack, a cast, an item cast and the combat mode.
    fn combat_case(&self) -> bool {
        use tsl_actions::clear::kind;
        matches!(self.kind, kind::ATTACK | kind::CAST_SPELL | kind::ITEM_CAST_SPELL | clear::more_kind::COMBAT_MODE)
    }
}

impl ClearWorld for SimClear<'_> {
    /// The server has its message object.
    fn messages(&mut self) -> bool {
        true
    }

    /// There is no client.
    fn client_object(&mut self) -> Option<u32> {
        None
    }

    fn get(&mut self, f: Field) -> u32 {
        if f == clear::field::PARTY_MEMBER { self.r.party_member(self.id) as u32 } else { 0 }
    }

    fn client_party_index(&mut self) -> i32 {
        self.r.server.party.client_slots.iter().position(|&c| c == self.id).map_or(-1, |i| i as i32)
    }

    fn placeable(&mut self, id: u32) -> Option<Placeable> {
        match self.r.thing(id) {
            Some(Thing::Placeable(_)) => Some(Placeable { opening: self.r.server.state(id).is_some_and(|s| s.placeable_opening) as u32, animation: 0 }),
            _ => None,
        }
    }

    fn lock_orientation(&mut self) -> u32 {
        crate::object_ai::locked_on(self.r, self.id)
    }

    fn call(&mut self, c: ClearCall) {
        use clear::field::*;
        let id = self.id;
        match c {
            ClearCall::Set(f, v) if f == STARTED_DAY => self.r.queue_mut(id).started.0 = v,
            ClearCall::Set(f, v) if f == STARTED_MS => self.r.queue_mut(id).started.1 = v,
            ClearCall::Set(f, v) if f == DOOR_OPENING => self.r.queue_mut(id).door_pending = v != 0,
            ClearCall::Set(f, v) if f == FACED => self.r.queue_mut(id).lock_faced = v != 0,
            ClearCall::Set(f, v) if f == UNLOCK_ANIMATED => self.r.queue_mut(id).unlock_animated = v != 0,
            ClearCall::Set(f, v) if f == LOCK_ANIMATED => self.r.queue_mut(id).lock_animated = v != 0,
            ClearCall::Set(f, v) if f == MINE => self.r.queue_mut(id).mine = v != 0,
            ClearCall::Set(f, v) if f == MOVEMENT_STATE => self.r.server.state_mut(id).motion.movement_state = v as i32,
            ClearCall::Set(f, v) if f == DIALOG_50 => self.r.server.dialogue.object_mut(id).paused = v,
            ClearCall::Set(Field { base: Base::Placeable(p), offset: 0x4a8, .. }, v) => self.r.server.state_mut(p).placeable_opening = v != 0,
            ClearCall::SetAnimation(a) if !self.combat_case() => self.r.server.state_mut(id).motion.animation = a,
            // A conversation's action let go: the GUI's dialog state (dialogue_start.rs).
            // SetLockOrientationToObject(OBJECT_INVALID, 0): the lock let go (tsl-combat's `clear_action` lets go of its own after).
            ClearCall::SetLockOrientation(target, force) => crate::combat::lock_orientation(self.r, id, target, force),
            ClearCall::SetGlobalDialogState(state) => {
                let who = format!("ClearAction of the conversation action queued on {}", crate::dialogue_start::describe(self.r, id));
                crate::dialogue::set_gui_state(self.r, state, who);
            }
            ClearCall::ResetPartySlot(slot) => {
                if (0..tsl_party::client_party::layout::SLOTS).contains(&slot)
                    && let Some(image) = self.r.server.party.client_follow.image.as_mut()
                {
                    tsl_actions::heartbeat::reset_follow_slot(|offset, value| {
                        image.write(tsl_party::client_party::layout::slot(slot, offset as usize), value);
                    });
                }
            }
            _ => {}
        }
    }
}
