//! CSWSCreature::AIUpdate (the creature's AIUpdate virtual, no arguments
//! ): a creature's turn when CServerAIMaster::UpdateState reaches it in its AI level's list.
//! In the game's order:
//!
//! standalone a call at a time, as `clear` is: fields through `get`/`set`, every game call a query
//! or an `AiCall` in the game's order. The AI levels are tsl-events' (`tsl_events::ai`): the world
//! answers and SetAILevel from the AI master's lists.

use crate::field::Field;
use crate::run::INVALID;

/// The fields AIUpdate reads and writes.
pub mod field {
    use crate::field::Field;
    /// CGameObject +4: the object's id.
    pub const ID: Field = Field::creature(0x04);
    /// CSWSObject : the AI level (-1: in no list; tsl-events' `ai`).
    pub const AI_LEVEL: Field = Field::creature(0x78);
    /// CSWSObject : the position (x, y, z as float bits; `.at(1)`, `.at(2)`).
    pub const POSITION: Field = Field::creature(0x94);
    pub const LAST_UPDATE_DAY: Field = Field::creature(0xac);
    pub const LAST_UPDATE_MS: Field = Field::creature(0xb0);
    /// CSWSObject : the milliseconds since the last update (tsl-combat's UPDATE_MS).
    pub const ELAPSED: Field = Field::creature(0xd0);
    /// CSWSObject : the animation the server set.
    pub const ANIMATION: Field = Field::creature(0xd8);
    /// : the stats' combat information is to be updated.
    pub const COMBAT_INFORMATION: Field = Field::creature(0x384);
    pub const FIELD_3D8: Field = Field::creature(0x3d8);
    pub const ACTION_BAR_DAY: Field = Field::creature(0x3e0);
    pub const ACTION_BAR_MS: Field = Field::creature(0x3e4);
    pub const IN_COMBAT: Field = Field::creature(0x520);
    pub const COMBAT_STATE_TIMER: Field = Field::creature(0x524);
    pub const FIELD_528: Field = Field::creature(0x528);
    pub const COMBAT_SCRIPT_TIMER: Field = Field::creature(0x570);
    pub const FIELD_574: Field = Field::creature(0x574);
    pub const FIELD_578: Field = Field::creature(0x578);
    pub const FIELD_57C: Field = Field::creature(0x57c);
    /// : eight timers counted down to 0.
    pub const TIMERS: Field = Field::creature(0x10bc);
    /// : the action bar is kept (tsl-combat's DYING).
    pub const ACTION_BAR: Field = Field::creature(0x10e8);
    /// : in the player's party.
    pub const PARTY_MEMBER: Field = Field::creature(0x11ac);
    pub const MOVEMENT_STATE: Field = Field::creature(0x11b0);
    pub const JUMP_HEIGHT: Field = Field::creature(0x11b8);
    /// : the stealth XP timer.
    pub const STEALTH_XP_TIMER: Field = Field::creature(0x11cc);
    /// : a countdown to 0.
    pub const FIELD_11D8: Field = Field::creature(0x11d8);
    /// (a byte): the combat state SetCombatState is given.
    pub const COMBAT_STATE: Field = Field::creature_byte(0x11e8);
    /// CSWSCreatureStats : a player character.
    pub const IS_PC: Field = Field::stats(0x6c);
    /// CSWSArea : the players in the area (IncrementPlayersInArea's count).
    pub const AREA_PLAYERS: Field = Field::area(0x12c);
    pub const AREA_STEALTH_XP_CURRENT: Field = Field::area(0x2ec);
    pub const AREA_STEALTH_XP_LOSS: Field = Field::area(0x2f0);
    pub const AREA_STEALTH_XP_ENABLED: Field = Field::area(0x2f4);
}

/// The globals AIUpdate reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Global {
    /// : the CON stat listing, cleared once a party member has made it.
    ConStatListing,
    DistanceListing,
    HitPointListing,
    ModuleListing,
    ModuleListing2,
    Flag3d8,
}

impl Global {
    /// Where the engine keeps it.
    pub fn address(self) -> u32 {
        match self {
            Global::ConStatListing => 0x00a7_e098,
            Global::DistanceListing => 0x00a7_e0d4,
            Global::HitPointListing => 0x00a7_e088,
            Global::ModuleListing => 0x00a7_e08c,
            Global::ModuleListing2 => 0x00a7_e090,
            Global::Flag3d8 => 0x00a0_f5a0,
        }
    }

    /// The listings an update with one on is left to the game for.
    pub const LISTINGS: [Global; 5] = [Global::ConStatListing, Global::DistanceListing, Global::HitPointListing, Global::ModuleListing, Global::ModuleListing2];
}

/// The animations that keep counting.
pub const COUNTED_ANIMATIONS: [u32; 3] = [0x2714, 0x2767, 0x2766];
/// The creature script slot AIUpdate runs in combat.
pub const COMBAT_SCRIPT: usize = 6;
/// The client party slot's distance ComputeSafeLocation is given.
pub const SAFE_RANGE: f32 = 5.0;

/// What AIUpdate does to the game, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiCall {
    ConStat,
    SetAiLevel(i32),
    SpawnInHeartbeatPerception(u32),
    CombatRoundTimers,
    /// CSWSCreature::UpdateExcitedStateTimer.
    UpdateExcitedStateTimer,
    UpdateEffectList(u32, u32),
    RunActions { now: (u32, u32), timer: u64 },
    SetPosition([u32; 3]),
    /// CSWSCreature::ComputeAIState.
    ComputeAIState,
    /// : the search for mines and traps (Awareness rolls by the detect mode).
    SearchForTraps,
    SetActivity(u32, u32, u32),
    SetCombatState(u32, u32, u32),
    RunCombatScript,
    /// : hit points regained (regeneration's 2DA, the party table).
    RegenerateHitPoints,
    /// : Force regained (FPRegenTime, In/OutOfCombatFPBase).
    RegenerateForce,
    Set578(u32),
    VoidReturn(u32),
    /// CSWSCreature::UpdateActionQueue.
    UpdateActionQueue,
    /// CSWSCreatureStats::UpdateCombatInformation on the stats.
    UpdateCombatInformation,
    SetStealthXp(u32),
}

/// What AIUpdate asks of the creature and the game around it, in the game's terms.
pub trait AiUpdateWorld {
    /// A field's value (an area field only after `has_area` answered yes).
    fn get(&mut self, f: Field) -> u32;
    fn set(&mut self, f: Field, value: u32);
    fn global(&mut self, g: Global) -> u32;
    fn set_global(&mut self, g: Global, value: u32);
    fn high_resolution_timer(&mut self) -> u64;
    fn server_objects(&mut self);
    fn world_time(&mut self) -> (u32, u32);
    /// CServerExoApp::GetPauseTimer, then GetWorldTime.
    fn pause_time(&mut self) -> (u32, u32);
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32), out: &mut (u32, u32)) -> u32;
    /// CSWSObject::GetArea: the creature is in an area.
    fn has_area(&mut self) -> bool;
    fn compute_height(&mut self, point: [u32; 3], room: &mut u32, hint: bool) -> u32;
    /// CServerExoApp::GetPlayerCreatureId.
    fn player_creature(&mut self) -> u32;
    fn in_game_gui(&mut self, offset: u16) -> u32;
    /// CClientExoAppInternal::ServerToClientObjectId of the creature's id, then CSWParty::GetIndex
    /// on CClientExoApp::GetSWParty: its client party slot, -1 for none.
    fn client_party_index(&mut self) -> i32;
    /// CClientExoApp::GetSWParty: the slot's position as
    /// float bits; None when the slot's address is 0.
    fn client_party_position(&mut self, slot: i32) -> Option<[u32; 3]>;
    fn compute_safe_location(&mut self, point: &mut [u32; 3]) -> u32;
    fn dead(&mut self) -> u32;
    fn current_hit_points(&mut self) -> i16;
    /// The client party's leader as a server id (CClientExoApp::GetSWParty, CSWParty::GetCharacter(0)
    /// +4, CServerExoApp::ClientToServerObjectId; each only when the one before answered): 0 for none.
    fn client_party_leader(&mut self) -> u32;
    /// One of AIUpdate's calls, where it makes it.
    fn call(&mut self, call: AiCall);
    /// The creature is gone after a call (only tsl-sim's objects can be: OnSpawn destroying it;
    /// the game's AIUpdate goes on with `this`).
    fn gone(&mut self) -> bool {
        false
    }
}

/// CSWSCreature::AIUpdate.
pub fn ai_update<W: AiUpdateWorld + ?Sized>(w: &mut W) {
    use field::*;
    // : the CON stat listing, once.
    if w.global(Global::ConStatListing) != 0 && w.get(PARTY_MEMBER) != 0 {
        w.set_global(Global::ConStatListing, 0);
        w.call(AiCall::ConStat);
    }
    let timer = w.high_resolution_timer();
    w.server_objects();
    if (w.get(IS_PC) == 1 || w.get(PARTY_MEMBER) != 0) && w.get(AI_LEVEL) as i32 != 4 {
        w.call(AiCall::SetAiLevel(4));
    }
    w.call(AiCall::SpawnInHeartbeatPerception(1));
    if w.gone() {
        return;
    }
    // : the update's time, and since the last one (the outs start at 0).
    let now = w.world_time();
    let mut since = (0, 0);
    let last = (w.get(LAST_UPDATE_DAY), w.get(LAST_UPDATE_MS));
    w.subtract_world_times(now, last, &mut since);
    w.set(ELAPSED, since.1);
    w.call(AiCall::CombatRoundTimers);
    w.call(AiCall::UpdateExcitedStateTimer);
    w.call(AiCall::UpdateEffectList(now.0, now.1));
    w.call(AiCall::RunActions { now, timer });
    if w.gone() {
        return;
    }
    w.set(LAST_UPDATE_DAY, now.0);
    w.set(LAST_UPDATE_MS, now.1);
    // : onto the walkmesh.
    let area = w.has_area();
    if area {
        let mut room = 0u32;
        let position = |w: &mut W| [w.get(POSITION), w.get(POSITION.at(1)), w.get(POSITION.at(2))];
        let mut point = position(w);
        let here = point;
        point[2] = w.compute_height(here, &mut room, true);
        if room == 0 && w.get(PARTY_MEMBER) != 0 && w.get(ID) != w.player_creature() && w.in_game_gui(0xcc) == 0 && w.in_game_gui(0xd8) == 0 {
            let slot = w.client_party_index();
            if slot != -1
                && let Some(at) = w.client_party_position(slot)
            {
                point = at;
                if w.compute_safe_location(&mut point) != 0 {
                    // The height of the creature's own position again, not the safe spot's.
                    let here = position(w);
                    point[2] = w.compute_height(here, &mut room, false);
                }
            }
        }
        let state = w.get(MOVEMENT_STATE);
        if state == 4 || state == 5 {
            point[2] = (f32::from_bits(point[2]) + f32::from_bits(w.get(JUMP_HEIGHT))).to_bits();
        }
        w.call(AiCall::SetPosition(point));
    }
    w.call(AiCall::ComputeAIState);
    if area {
        w.call(AiCall::SearchForTraps);
    }
    // : the combat state.
    if w.get(IN_COMBAT) == 1 {
        if w.get(COMBAT_STATE) == 1 {
            w.call(AiCall::SetActivity(1, 0, 0));
        }
        if w.get(COMBAT_STATE_TIMER) as i32 <= 0 {
            let state = w.get(COMBAT_STATE);
            w.call(AiCall::SetCombatState(0, state, 0));
        } else if w.get(FIELD_528) == 0 {
            let t = w.get(COMBAT_STATE_TIMER).wrapping_sub(w.get(ELAPSED));
            w.set(COMBAT_STATE_TIMER, t);
        }
    }
    count_down(w, FIELD_11D8, 0);
    // : the combat script every 3 s.
    if w.get(IN_COMBAT) == 1 {
        if w.get(COMBAT_SCRIPT_TIMER) as i32 <= 0 {
            if w.dead() == 0 {
                w.call(AiCall::RunCombatScript);
            }
            w.set(COMBAT_SCRIPT_TIMER, 3000);
        }
        let t = w.get(COMBAT_SCRIPT_TIMER).wrapping_sub(w.get(ELAPSED));
        w.set(COMBAT_SCRIPT_TIMER, t);
    }
    if w.dead() == 0 {
        let dying = w.get(PARTY_MEMBER) != 0 && w.current_hit_points() <= 0;
        if !dying && w.get(PARTY_MEMBER) != 0 {
            w.call(AiCall::RegenerateHitPoints);
            w.call(AiCall::RegenerateForce);
        }
    }
    // : the hit point listing, locals only; : the leader for the
    // module listing, looked up every update.
    w.client_party_leader();
    if w.get(FIELD_578) == 1 {
        if w.get(FIELD_57C) as i32 <= 0 {
            w.call(AiCall::Set578(0));
            w.set(FIELD_57C, 0);
        } else {
            let t = w.get(FIELD_57C).wrapping_sub(w.get(ELAPSED));
            w.set(FIELD_57C, t);
        }
    }
    if COUNTED_ANIMATIONS.contains(&w.get(ANIMATION)) {
        if w.get(FIELD_574) as i32 <= 0 {
            if w.get(FIELD_578) == 0 {
                w.call(AiCall::VoidReturn(INVALID));
            }
            w.set(FIELD_574, 1500);
        } else {
            let t = w.get(FIELD_574).wrapping_sub(w.get(ELAPSED));
            w.set(FIELD_574, t);
        }
    }
    // : the action bar every 300 ms of the pause timer.
    if w.get(ACTION_BAR) == 1 {
        let pause = w.pause_time();
        // The game's outs aren't set before this call (stack leftovers when it refuses).
        let mut since = (0, 0);
        let last = (w.get(ACTION_BAR_DAY), w.get(ACTION_BAR_MS));
        w.subtract_world_times(pause, last, &mut since);
        if since.1 >= 300 {
            w.call(AiCall::UpdateActionQueue);
            w.set(ACTION_BAR_DAY, pause.0);
            w.set(ACTION_BAR_MS, pause.1);
        }
    }
    for i in 0..8 {
        count_down(w, TIMERS.at(i), 0);
    }
    if w.global(Global::Flag3d8) == 1 {
        let t = w.get(FIELD_3D8);
        let e = w.get(ELAPSED);
        w.set(FIELD_3D8, if t > e { t - e } else { 8000 });
    }
    if w.get(COMBAT_INFORMATION) == 1 {
        w.call(AiCall::UpdateCombatInformation);
        w.set(COMBAT_INFORMATION, 0);
    }
    // : the AI level by the fight and the area's players.
    if w.get(IN_COMBAT) == 1 {
        let level = w.get(AI_LEVEL) as i32;
        if level == 1 || level == 0 {
            w.call(AiCall::SetAiLevel(2));
        }
    } else if w.get(AI_LEVEL) as i32 == 2 && area {
        let players = w.get(AREA_PLAYERS);
        w.call(AiCall::SetAiLevel(if players == 0 { 0 } else { 1 }));
    }
    // : the stealth XP.
    if area {
        if w.get(AREA_STEALTH_XP_ENABLED) != 0 {
            let t = w.get(STEALTH_XP_TIMER);
            if t != 0 {
                let e = w.get(ELAPSED);
                if t > e && t != u32::MAX {
                    w.set(STEALTH_XP_TIMER, t - e);
                } else {
                    let current = w.get(AREA_STEALTH_XP_CURRENT);
                    let loss = w.get(AREA_STEALTH_XP_LOSS);
                    w.call(AiCall::SetStealthXp(current.saturating_sub(loss)));
                    w.set(STEALTH_XP_TIMER, 0);
                }
            }
        } else {
            w.set(STEALTH_XP_TIMER, 0);
        }
    }
}

/// A timer counted down by (unsigned): set and more than the elapsed time, it loses it
/// set and not more, `run_out`.
fn count_down<W: AiUpdateWorld + ?Sized>(w: &mut W, f: Field, run_out: u32) {
    let t = w.get(f);
    if t != 0 {
        let e = w.get(field::ELAPSED);
        w.set(f, if t > e { t - e } else { run_out });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A creature whose queries answer from fields, calls recorded with the order of the queries.
    #[derive(Default)]
    struct Mock {
        fields: HashMap<Field, u32>,
        globals: HashMap<Global, u32>,
        area: bool,
        now: (u32, u32),
        pause: (u32, u32),
        room: u32,
        player: u32,
        slot: i32,
        safe: Option<[u32; 3]>,
        dead: u32,
        hit_points: i16,
        heights: Vec<([u32; 3], bool)>,
        calls: Vec<AiCall>,
        asked: Vec<&'static str>,
    }

    impl AiUpdateWorld for Mock {
        fn get(&mut self, f: Field) -> u32 {
            self.fields.get(&f).copied().unwrap_or(0)
        }
        fn set(&mut self, f: Field, value: u32) {
            self.fields.insert(f, f.fit(value));
        }
        fn global(&mut self, g: Global) -> u32 {
            self.globals.get(&g).copied().unwrap_or(0)
        }
        fn set_global(&mut self, g: Global, value: u32) {
            self.globals.insert(g, value);
        }
        fn high_resolution_timer(&mut self) -> u64 {
            self.asked.push("timer");
            77
        }
        fn server_objects(&mut self) {
            self.asked.push("server");
        }
        fn world_time(&mut self) -> (u32, u32) {
            self.asked.push("now");
            self.now
        }
        fn pause_time(&mut self) -> (u32, u32) {
            self.asked.push("pause");
            self.pause
        }
        fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32), out: &mut (u32, u32)) -> u32 {
            if (a.0, a.1) < (b.0, b.1) {
                return 0xffff_fffe;
            }
            *out = (a.0 - b.0, a.1.wrapping_sub(b.1));
            0
        }
        fn has_area(&mut self) -> bool {
            self.area
        }
        fn compute_height(&mut self, point: [u32; 3], room: &mut u32, hint: bool) -> u32 {
            self.heights.push((point, hint));
            *room = self.room;
            2.5f32.to_bits()
        }
        fn player_creature(&mut self) -> u32 {
            self.player
        }
        fn in_game_gui(&mut self, _offset: u16) -> u32 {
            0
        }
        fn client_party_index(&mut self) -> i32 {
            self.slot
        }
        fn client_party_position(&mut self, _slot: i32) -> Option<[u32; 3]> {
            Some([1.0f32.to_bits(), 2.0f32.to_bits(), 3.0f32.to_bits()])
        }
        fn compute_safe_location(&mut self, point: &mut [u32; 3]) -> u32 {
            match self.safe {
                Some(p) => {
                    *point = p;
                    1
                }
                None => 0,
            }
        }
        fn dead(&mut self) -> u32 {
            self.dead
        }
        fn current_hit_points(&mut self) -> i16 {
            self.hit_points
        }
        fn client_party_leader(&mut self) -> u32 {
            self.asked.push("leader");
            0
        }
        fn call(&mut self, call: AiCall) {
            if let AiCall::SetAiLevel(l) = call {
                self.fields.insert(field::AI_LEVEL, l as u32);
            }
            self.calls.push(call);
        }
    }

    fn creature() -> Mock {
        let mut m = Mock { now: (3, 5000), ..Mock::default() };
        m.fields.insert(field::ID, 0x10);
        m.fields.insert(field::LAST_UPDATE_DAY, 3);
        m.fields.insert(field::LAST_UPDATE_MS, 4900);
        m.fields.insert(field::AI_LEVEL, 1);
        m
    }

    #[test]
    fn an_idle_creature_without_an_area_spawns_runs_its_actions_and_keeps_the_time() {
        let mut w = creature();
        ai_update(&mut w);
        use AiCall::*;
        assert_eq!(
            w.calls,
            [
                SpawnInHeartbeatPerception(1),
                CombatRoundTimers,
                UpdateExcitedStateTimer,
                UpdateEffectList(3, 5000),
                RunActions { now: (3, 5000), timer: 77 },
                ComputeAIState,
            ]
        );
        assert_eq!(w.get(field::ELAPSED), 100);
        assert_eq!((w.get(field::LAST_UPDATE_DAY), w.get(field::LAST_UPDATE_MS)), (3, 5000));
        assert_eq!(w.asked, ["timer", "server", "now", "leader"]);
    }

    #[test]
    fn a_last_update_after_now_leaves_zero_elapsed() {
        let mut w = creature();
        w.fields.insert(field::LAST_UPDATE_MS, 6000);
        w.fields.insert(field::ELAPSED, 55);
        ai_update(&mut w);
        assert_eq!(w.get(field::ELAPSED), 0);
    }

    #[test]
    fn a_party_member_goes_to_level_four_and_regenerates() {
        let mut w = creature();
        w.fields.insert(field::PARTY_MEMBER, 1);
        w.hit_points = 5;
        ai_update(&mut w);
        assert_eq!(w.calls[0], AiCall::SetAiLevel(4));
        assert!(w.calls.contains(&AiCall::RegenerateHitPoints) && w.calls.contains(&AiCall::RegenerateForce));
        // Dying (below 1) it doesn't.
        let mut w = creature();
        w.fields.insert(field::PARTY_MEMBER, 1);
        ai_update(&mut w);
        assert!(!w.calls.contains(&AiCall::RegenerateHitPoints));
    }

    #[test]
    fn in_an_area_the_creature_takes_the_height_and_a_jump_adds_its_own() {
        let mut w = Mock { area: true, room: 1, ..creature() };
        w.fields.insert(field::MOVEMENT_STATE, 4);
        w.fields.insert(field::JUMP_HEIGHT, 0.5f32.to_bits());
        w.fields.insert(field::POSITION, 7.0f32.to_bits());
        w.fields.insert(field::AREA_PLAYERS, 1);
        ai_update(&mut w);
        assert!(w.calls.contains(&AiCall::SetPosition([7.0f32.to_bits(), 0, 3.0f32.to_bits()])));
        assert!(w.calls.contains(&AiCall::SearchForTraps));
        assert_eq!(w.heights, [([7.0f32.to_bits(), 0, 0], true)]);
    }

    #[test]
    fn a_party_member_off_the_rooms_goes_to_a_safe_spot_by_its_slot() {
        let mut w = Mock { area: true, room: 0, player: 0x99, slot: 1, ..creature() };
        w.fields.insert(field::PARTY_MEMBER, 1);
        w.hit_points = 1;
        w.safe = Some([4.0f32.to_bits(), 5.0f32.to_bits(), 6.0f32.to_bits()]);
        ai_update(&mut w);
        assert!(w.calls.contains(&AiCall::SetPosition([4.0f32.to_bits(), 5.0f32.to_bits(), 2.5f32.to_bits()])));
        // The second height is the creature's own position's, without the hint.
        assert_eq!(w.heights[1], ([0, 0, 0], false));
    }

    #[test]
    fn combat_runs_the_script_every_three_seconds_and_raises_the_level() {
        let mut w = Mock { area: true, room: 1, ..creature() };
        w.fields.insert(field::IN_COMBAT, 1);
        w.fields.insert(field::COMBAT_STATE_TIMER, 400);
        ai_update(&mut w);
        assert!(w.calls.contains(&AiCall::RunCombatScript));
        assert_eq!(w.get(field::COMBAT_SCRIPT_TIMER), 2900);
        assert_eq!(w.get(field::COMBAT_STATE_TIMER), 300);
        assert_eq!(*w.calls.last().unwrap(), AiCall::SetAiLevel(2));
        // Out of combat, level 2 goes to 0 in an area without players.
        let mut w = Mock { area: true, room: 1, ..creature() };
        w.fields.insert(field::AI_LEVEL, 2);
        ai_update(&mut w);
        assert_eq!(*w.calls.last().unwrap(), AiCall::SetAiLevel(0));
    }

    #[test]
    fn the_action_bar_every_300_ms_of_the_pause_timer_and_the_timers() {
        let mut w = Mock { pause: (1, 1000), ..creature() };
        w.fields.insert(field::ACTION_BAR, 1);
        w.fields.insert(field::ACTION_BAR_MS, 600);
        w.fields.insert(field::ACTION_BAR_DAY, 1);
        w.fields.insert(field::TIMERS.at(3), 150);
        w.fields.insert(field::TIMERS.at(4), 50);
        ai_update(&mut w);
        assert!(w.calls.contains(&AiCall::UpdateActionQueue));
        assert_eq!(w.get(field::ACTION_BAR_MS), 1000);
        assert_eq!((w.get(field::TIMERS.at(3)), w.get(field::TIMERS.at(4))), (50, 0));
        // 200 ms later than the last refresh: not yet.
        let mut w = Mock { pause: (1, 800), ..creature() };
        w.fields.insert(field::ACTION_BAR, 1);
        w.fields.insert(field::ACTION_BAR_MS, 600);
        w.fields.insert(field::ACTION_BAR_DAY, 1);
        ai_update(&mut w);
        assert!(!w.calls.contains(&AiCall::UpdateActionQueue));
    }

    #[test]
    fn the_stealth_xp_timer_takes_the_loss_when_it_runs_out() {
        let mut w = Mock { area: true, room: 1, ..creature() };
        w.fields.insert(field::AREA_STEALTH_XP_ENABLED, 1);
        w.fields.insert(field::AREA_STEALTH_XP_CURRENT, 30);
        w.fields.insert(field::AREA_STEALTH_XP_LOSS, 50);
        w.fields.insert(field::STEALTH_XP_TIMER, 80);
        ai_update(&mut w);
        assert_eq!(*w.calls.last().unwrap(), AiCall::SetStealthXp(0));
        assert_eq!(w.get(field::STEALTH_XP_TIMER), 0);
        // Disabled: the timer is 0.
        let mut w = Mock { area: true, room: 1, ..creature() };
        w.fields.insert(field::STEALTH_XP_TIMER, 80);
        ai_update(&mut w);
        assert_eq!(w.get(field::STEALTH_XP_TIMER), 0);
    }

    #[test]
    fn the_con_listing_is_made_once_by_a_party_member() {
        let mut w = creature();
        w.globals.insert(Global::ConStatListing, 1);
        w.fields.insert(field::PARTY_MEMBER, 1);
        w.hit_points = 3;
        ai_update(&mut w);
        assert_eq!(w.calls[0], AiCall::ConStat);
        assert_eq!(w.global(Global::ConStatListing), 0);
    }
}
