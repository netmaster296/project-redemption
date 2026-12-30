//! A creature's walking fields are `Motion`: its CPathfindInformation (a `PathRequest`, whose
//! words keep the game's offsets) and the CSWSCreature fields the handlers read and write.
//!
//! A creature in the way: CAvoidCreature's dispatched round it (`avoid`).
//!
//! A creature a client steers (`Runner::steered`: the player and the party members with
//! `Runner::steer_party`, as TestObjectVisible makes them, and any creature `Runner::steer` set) walks
//! by WalkUpdateLocation_QuickWalk:
//! AIActionMoveToPoint starts it (`Runner::quick_walk`) and UpdateState's quick walks take it on
//! (`quick_walks`). Its follow walks (movement states 3 to 6) are tsl-walkmesh's `follow` lifts; the
//! client's party they read isn't modelled (a follower stands).
//!
//! Not modelled yet: BumpFriends (the walk's `WalkWorld` answers "no bump": a friend in the
//! way doesn't step aside); the movement factor's effects; the client's party
//! follow point, its follow rate and the client-side paths; the party's formation offsets
//! moves between areas.

use tsl_nwscript::commands::actions::{ANIMATION_READY, GROUP_NEW, Outcome, kind, move_flags};
use tsl_nwscript::commands::{INVALID, dot_self, sub};
use tsl_walkmesh::pathfind::{Blocker, Dropped, Outcome as PathOutcome, PathPoint, PathWorld, field};
use tsl_walkmesh::set_animation::{AnimationWorld, animation_after};
use tsl_walkmesh::walk::{self as lift, Target, WalkWorld, walk_field};
use tsl_walkmesh::{Bad, Checked, Vec3};
use tsl_world::ObjectId;

use crate::actions::{Node, Param, move_params};
use crate::area::Thing;
use crate::path::{PathRequest, STEP_BUDGET};
use crate::script::{Observer, Runner};
use crate::server::SimArea;
use crate::subarea::{Crossing, Mover};

mod follow;

/// The timer budget a move's path step gets: the game's 1000 microseconds on a
/// machine a hundred times as fast as tsl-sim's deterministic clock (`path::Clock`, ten
/// checkpoints a step), so that a plan finishes in the step that starts it or the next (the
/// path-point planner always ends its first step after choosing its two path points), as it
/// does on today's machines; creatures set off the update after they are told to.
/// fix5-fight-101per measured the cost (engine/sim, "ScriptEndRound every
/// 3 s"): a search that cannot finish burns this budget every step for all 101 steps, where
/// the game's step costs a millisecond of real time - the droids across the closed Peragus
/// doors cost 100 frames of this work apiece. `WALK_STEP_BUDGET = STEP_BUDGET` (1:1 with the
/// game's number) makes ten checkpoints a step: the failing searches get cheap but reachable
/// ones stop mid-way where the game's millisecond would finish them, so paths the game finds
/// can fail here. Left at the calibrated 100 times; the planner's per-round cost is the
/// thing to bring down.
pub const WALK_STEP_BUDGET: u64 = STEP_BUDGET * 100;

/// CSWSCreature::GetUseRange's range for a creature target.
pub const CREATURE_USE_RANGE: f32 = 1.4;

/// A door's animation while it is closed.
pub const DOOR_CLOSED: u32 = lift::animation::DOOR_CLOSED;

/// The animations the walk sets.
pub const ANIMATION_PAUSE: u32 = 0x2711;
pub const ANIMATION_WALK: u32 = lift::animation::WALK;
pub const ANIMATION_WALK_BACK: u32 = lift::animation::WALK_BACKWARDS;
pub const ANIMATION_RUN: u32 = lift::animation::RUN;

/// The feat adds a tenth to the movement factor for.
const FEAT_QUICK: u16 = 0xc3;
/// `feat.2da` row 197 (`0xc5` `STEALTH_RUN`): lets a stealthed creature run at full speed.
const FEAT_STEALTH_RUN: u16 = 0xc5;

/// CPathfindInformation fields the walk keeps beyond the planner's (`avoid` uses some).
pub const WALK_INDEX: usize = info::WALK_INDEX;
pub const AVOIDED: usize = info::AVOIDED;
pub const AVOIDED_AT: usize = info::AVOIDED_AT;
pub const AVOID_BACKWARDS: usize = info::AVOID_BACKWARDS;
pub const PATH_FAILED_ON: usize = info::PATH_FAILED_ON;

mod info {
    use super::walk_field;
    /// Set when the goal changed: starts the request again.
    pub const NEW_REQUEST: usize = 0x58;
    /// Set: the next start resets the inter-tile and grid searches only.
    pub const TILE_RESET: usize = 0xa4;
    /// The way round the last creature avoided went.
    pub const AVOID_BACKWARDS: usize = walk_field::WAY_ROUND;
    /// The hostile creature a dispatched failed on.
    pub const PATH_FAILED_ON: usize = 0x264;
    /// The client's path id.
    pub const CLIENT_PATH: usize = 0x28;
    /// The walk's index into the smoothed waypoints (in floats).
    pub const WALK_INDEX: usize = walk_field::WALK_INDEX;
    /// The target object (its creature test passes over it),.
    pub const TARGET: usize = walk_field::TARGET;
    /// Stop short by line of sight (AddMoveToPointAction's bit 10).
    pub const STOP_BY_SIGHT: usize = walk_field::STOP_BY_SIGHT;
    pub const AVOIDED: usize = walk_field::AVOIDED;
    pub const AVOIDED_AT: usize = walk_field::AVOIDED_AT;
    /// The target creature's position when the move began.
    pub const TARGET_AT: usize = 0x248;
    /// How many steps a creature blocked: after 5 the walk gives up.
    pub const BLOCKED: usize = walk_field::BLOCKED;
    /// The pathing target AddMoveToPointAction clears.
    pub const PATHING_TARGET: usize = 0x26c;
}

/// A creature's walking state: its CPathfindInformation and the CSWSCreature fields
/// the move handlers use.
#[derive(Clone, Debug)]
pub struct Motion {
    /// None until the creature first walks (then made as CPathfindInformation's constructor
    /// leaves it, for the creature's walker).
    pub path: Option<PathRequest>,
    /// : the fraction of full speed the walk is at (eases in after a stop and out at a
    /// path's end); CSWSObject's constructor sets 1.
    pub speed: f32,
    /// : the animation the server set.
    pub animation: u32,
    /// Monotonic counter bumped on every server `SetAnimation` (models `CSWSObject::SetDirtyFlag(0)`
    /// so re-applying the same looping pose ID, e.g. `0x28b2` after a dialog close reset, re-syncs
    /// the client animator via `ClientServerSyncHandler_Animation`).
    pub anim_serial: u32,
    /// : the movement state (2: a move to a point was added; 0 walking; 1 stopped; 3
    /// following the leader; -1 a move began).
    pub movement_state: i32,
    pub walk_started: (u32, u32),
    pub walk_elapsed: u32,
    /// : a client steers the creature. Its walks are then the quick walk's
    /// AIActionMoveToPoint starts them and UpdateState's quick walks (`quick_walks`) take them on.
    /// Set by `Runner::steer`; `Runner::steered` adds the player and the party members while
    /// `Runner::steer_party` is on (its default).
    pub client: bool,
    /// : milliseconds since the creature's last AI update (AIUpdate's).
    pub elapsed: u32,
    pub last_update: Option<(u32, u32)>,
    /// : the object the path leads to.
    pub walking_to: u32,
    /// : running.
    pub running: bool,
    /// The creature's walk and run speeds (creaturespeed.2da's, as SetMovementRate read them)
    /// and whether it may move at all.
    pub rates: Option<Rates>,
    /// Why its last move ended.
    pub stop: Option<Stop>,
    /// The door that last blocked it.
    pub blocking_door: u32,
    /// The door or placeable the last blocked step named in the way (the step test's report; not a
    /// game field): the log line of a stopped walk says which one.
    pub blocker: u32,
    /// After a move that arrived: how far from its path's last point it stopped (from above).
    pub arrival: Option<f32>,
    /// How many times the pathfinder put it on a safe spot near its start.
    pub relocations: u32,
    /// : the drive's speed factor (AIActionDrive's first run sets 1, or less when its
    /// step had to turn; drive.rs).
    pub drive_factor: f32,
    /// : 1 while a drive action runs.
    pub driving: u32,
}

impl Stop {
    /// What the game's code that ended the move did, for the log (the addresses are its functions).
    pub fn reason(self) -> &'static str {
        match self {
            Stop::Arrived => "the path's end was reached",
            Stop::AlreadyThere => "the creature was within 0.1 m of the goal",
            Stop::InUseRange => "the creature is in use range of the target",
            Stop::Reached => "the target trigger or linked door was reached and clicked",
            Stop::NoPath => "the pathfinder found no path",
            Stop::Deadline => "the forced move's deadline passed: a jump to the goal",
            Stop::Blocked => "a wall, door or placeable on the step",
            Stop::BlockedTooOften => "creatures blocked the walk six times, or the target itself stood in the way",
            Stop::NoDetour => "no detour round the creature in the way (PlotPathAroundCreature; its OnBlocked script ran)",
            Stop::GoalInsideDetour => "the path ends inside the hexagon round the creature in the way (PlotPathAroundCreature)",
            Stop::StillInTheWay => "the creature in the way was already walked round and has not moved",
            Stop::CantMove => "the creature cannot move: dead or a party member below 1 hit point, or its movement rate is 1",
            Stop::Declined => "the walk could not go on (tsl-walkmesh declined a path or walkmesh it cannot read): this port's gap, the game never gets here",
        }
    }
}

/// Why a move to a point ended (for the tests and redemption; the game keeps no such record).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stop {
    /// The path's end reached.
    Arrived,
    /// Within 0.1 of the goal when the move began.
    AlreadyThere,
    /// In use range of the target creature (or, for a walk that stops by sight, the target's
    /// use point in sight within the stop-short distance).
    InUseRange,
    /// A target trigger or linked door reached (its click posted).
    Reached,
    /// The pathfinder found no path (a 2 to 4 s wait follows).
    NoPath,
    /// The deadline of a forced move passed: a jump there.
    Deadline,
    /// A wall, door or placeable on the step.
    Blocked,
    /// Creatures blocked the walk six times, or the target itself stood in the way.
    BlockedTooOften,
    /// No dispatched round the creature in the way (k_def_pathfail01 ran).
    NoDetour,
    /// The path ends inside the hexagon round the creature in the way.
    GoalInsideDetour,
    /// The creature in the way was already walked round, and hasn't moved.
    StillInTheWay,
    /// A creature that can't move (movement rate 1), or a dead one.
    CantMove,
    /// The walk couldn't go on (tsl-walkmesh's walk declined: an animation WalkUpdateLocation
    /// reads no speed for, a path or walkmesh it can't read): the walker paused there and the
    /// move failed. The game never gets here.
    Declined,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rates {
    pub walk: f32,
    pub run: f32,
    pub mobile: bool,
}

impl Default for Motion {
    fn default() -> Motion {
        Motion {
            path: None,
            speed: 1.0,
            animation: ANIMATION_READY as u32,
            anim_serial: 0,
            movement_state: 0,
            walk_started: (0, 0),
            walk_elapsed: 0,
            client: false,
            elapsed: 0,
            last_update: None,
            walking_to: INVALID,
            running: false,
            rates: None,
            stop: None,
            blocking_door: INVALID,
            blocker: INVALID,
            arrival: None,
            relocations: 0,
            drive_factor: 1.0,
            driving: 0,
        }
    }
}

impl Motion {
    pub fn clear_target(&mut self) {
        if let Some(p) = self.path.as_mut() {
            p.info.set_v(info::PATHING_TARGET, [0.0; 3]);
        }
    }

    pub fn clear_avoidance(&mut self) {
        if let Some(p) = self.path.as_mut() {
            p.info.set(info::AVOIDED, INVALID);
            p.info.set_v(info::AVOIDED_AT, [0.0; 3]);
        }
    }

    /// CPathfindInformation::ResetAtEndOfPath: the goal, start and their areas
    /// cleared, the request not new, and ResetInterAreaSearchData: not reversed
    /// done.
    pub fn reset_at_end_of_path(&mut self) {
        let Some(p) = self.path.as_mut() else { return };
        for offset in [0x194, 0x40, 0x44, 0x48, 0x4c, 0x54, 0x58, 0x5c, 0x60, 0x64, 0x68, 0x70, 0x74, 0x78, 0x7c, 0x80] {
            p.info.set(offset, 0);
        }
        p.info.set(field::REVERSED, 0);
        p.info.set(field::DONE, 1);
        for offset in [0x1c, 0x20, 0x24] {
            p.info.set(offset, 0);
        }
    }

    /// The pathing record's radius (+4): GetUseRange's base.
    pub fn radius(&self) -> f32 {
        self.path.as_ref().map_or(0.0, |p| p.info.f(field::RADIUS))
    }
}

fn stop_distance(d: Vec3, range: f32, has_area: bool, clear: impl FnOnce() -> bool) -> f32 {
    if !has_area {
        return 0.0;
    }
    let sum = r(w(d[0]) * w(d[0]) + w(d[1]) * w(d[1]) + w(d[2]) * w(d[2]));
    if w(sum) < w(range) * w(range) && !clear() { 0.0 } else { range }
}

/// x87 arithmetic: widen, compute, store as a float.
fn r(x: f64) -> f32 {
    x as f32
}

fn w(x: f32) -> f64 {
    x as f64
}

fn diff(a: Vec3, b: Vec3) -> Vec3 {
    [sub(a[0], b[0]), sub(a[1], b[1]), sub(a[2], b[2])]
}

/// vector_magnitude.
pub fn vector_magnitude(v: Vec3) -> f32 {
    magnitude(v)
}

fn magnitude(v: Vec3) -> f32 {
    r(w(tsl_nwscript::commands::squares(v)).sqrt())
}

impl Runner {
    /// A move ended, and why.
    fn stopped(&mut self, id: u32, why: Stop) {
        if !matches!(why, Stop::Arrived | Stop::AlreadyThere | Stop::InUseRange | Stop::Reached | Stop::NoPath) && self.party_member(id) {
            let at = self.position_of(id).unwrap_or([0.0; 3]);
            // The step test's report names the door or placeable it found in the way (not a game field).
            let in_the_way = match self.server.state(id).map(|s| s.motion.blocker) {
                Some(o) if why == Stop::Blocked && o != INVALID => {
                    let state = match self.thing(o) {
                        Some(Thing::Door(d)) => format!("a door, open state {}, animation {:#x}", d.current_open_state, d.object.animation),
                        Some(Thing::Placeable(_)) => "a placeable".to_string(),
                        _ => "an object".to_string(),
                    };
                    format!(" [in the way: {} {state}]", crate::action_log::who(self, o))
                }
                _ => String::new(),
            };
            let line = format!("MoveToPoint of {} ended {why:?} at ({:.2}, {:.2}, {:.2}): {}{in_the_way}", crate::action_log::who(self, id), at[0], at[1], at[2], why.reason());
            crate::action_log::note_keyed(self, (id, kind::MOVE_TO_POINT, &format!("{why:?}")), line);
        }
        self.server.state_mut(id).motion.stop = Some(why);
        *self.stats.move_stops.entry(format!("{why:?}")).or_default() += 1;
        if let Some(w) = self.fights.as_mut().and_then(|f| f.watching(id)) {
            *w.stops.entry(format!("{why:?}")).or_default() += 1;
        }
    }

    /// rand on the game thread's seed.
    pub fn rand(&mut self) -> i32 {
        let (next, value) = tsl_nwscript::commands::random::rand_step(self.server.rand_seed);
        self.server.rand_seed = next;
        value
    }

    /// The current world time.
    pub fn now(&self) -> (u32, u32) {
        self.server.clock.world_time().unwrap_or((0, 0))
    }

    fn position_of(&self, id: u32) -> Option<Vec3> {
        self.thing(id).map(|t| t.object().position())
    }

    /// first gates: GetDead (the virtual at 0x94: 0 hit points or
    /// below, not a party member), and for a party member GetCurrentHitPoints(0)
    /// the virtual's short, under 1. The live points, not the save's raw CurrentHitPoints:
    /// a loaded PC whose save field holds 0 still walks when the rules give it hit points
    /// (the 101PER arrival save: that field 0, live points 26).
    pub fn dead_or_dying(&self, id: u32) -> bool {
        self.get_dead(id) || (self.party_member(id) && self.current_hp(id).is_some_and(|hp| hp < 1))
    }

    /// CSWSArea::ComputeHeight(point, 1, 0, 0): the height of the walk-check face found under
    /// the point (0 over no room).
    pub fn compute_height(&self, point: Vec3) -> f32 {
        let Some(area) = self.server.area.as_ref() else { return point[2] };
        tsl_walkmesh::compute_height(&area.walkmesh, point, true, None).map_or(point[2], |(h, _)| h)
    }

    /// The creature's walking fields, its CPathfindInformation made when it has none (the
    /// constructor's, for its walker: no goal, done).
    pub(crate) fn motion_ready(&mut self, id: u32) -> Option<()> {
        let (has_path, has_rates) = self
            .server
            .state(id)
            .map_or((false, false), |s| (s.motion.path.is_some(), s.motion.rates.is_some()));
        if has_path && has_rates {
            return self.creature_of(id).map(|_| ());
        }
        let walker = self.creature_of(id)?.pathfind;
        let rates = (!has_rates).then(|| self.rates(id));
        let m = &mut self.server.state_mut(id).motion;
        if m.path.is_none() {
            let mut p = PathRequest::new(&walker, [0.0; 3], [0.0; 3], 0, 0.0);
            p.info.set(field::START_AREA, 0);
            p.info.set(field::DONE, 1);
            p.info.set(info::AVOIDED, INVALID);
            m.path = Some(p);
        }
        if let Some(rates) = rates
            && m.rates.is_none()
        {
            m.rates = Some(rates);
        }
        Some(())
    }

    /// The creaturespeed.2da row SetMovementRate leaves in the stats' (what
    /// GetCreatureMovmentType answers): rate 7 is the row whose 2DAName is the appearance's
    /// MOVERATE (ignoring case; row 0 when there is none), any other rate is the row. None for
    /// no creature, or rate 7 without the table.
    pub fn movement_row(&self, id: u32) -> Option<i32> {
        use tsl_world::rules::{Rules, Table};
        let c = self.creature_of(id)?;
        let rate = c.data.stats.movement_rate;
        if rate != 7 {
            return Some(rate as i32);
        }
        let speeds = self.speeds.as_ref()?;
        let moverate = self.server.rules.string(Table::Appearance, c.data.appearance.appearance_type as i32, "MOVERATE").map(|(s, _)| s).unwrap_or_default();
        let name = String::from_utf8_lossy(&moverate).to_ascii_lowercase();
        Some((0..speeds.rows()).find(|&r| speeds.get(r, "2DAName").is_some_and(|n| n.to_ascii_lowercase() == name)).unwrap_or(0) as i32)
    }

    /// CSWSCreatureStats::SetMovementRate as the creature's stats left it: rate 7
    /// looks up the creaturespeed.2da row whose 2DAName is the appearance's MOVERATE (ignoring
    /// case; row 0 when none), any other rate is the row; WALKRATE and RUNRATE from it. Rate 1
    /// leaves the creature unable to move.
    pub fn rates(&self, id: u32) -> Rates {
        let Some(c) = self.creature_of(id) else { return Rates { walk: 0.0, run: 0.0, mobile: true } };
        let rate = c.data.stats.movement_rate;
        let speeds = self.speeds.as_ref();
        let row = self.movement_row(id).unwrap_or(0) as usize;
        let read = |column: &str| speeds.and_then(|t| t.get(row, column)).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
        Rates { walk: read("WALKRATE"), run: read("RUNRATE"), mobile: rate != 1 }
    }

    /// (tsl-walkmesh's `speed_factor`): the creature's movement rate factor
    /// plus 0.1 with feat 0xc3, within 0.125..=1.5.
    fn speed_factor(&self, id: u32) -> f32 {
        let Some(c) = self.creature_of(id) else { return lift::speed_factor(1.0, false) };
        let rate = f32::from_bits(c.data.effect_fields.movement_rate);
        let rate = if rate.is_finite() && rate > 0.0 { rate } else { 1.0 };
        let quick = c.data.stats.rules.feats.contains(&FEAT_QUICK);
        lift::speed_factor(rate, quick)
    }

    /// True when creature `id` is sneaking without the Stealth Run feat (`0xc5`) and must walk
    /// rather than run.
    pub fn stealth_walking(&self, id: u32) -> bool {
        let stealthed = self.server.state(id).is_some_and(|s| s.perception.stealth_mode != 0);
        stealthed && !self.creature_of(id).is_some_and(|c| c.data.stats.rules.feats.contains(&FEAT_STEALTH_RUN))
    }

    /// (walking) and (running), tsl-walkmesh's `walk_speed` and
    /// `run_speed` over the creature's rates: the speed in thousandths of a metre per second.
    /// A walk of 100 or less is 0; a run is at least 1000. The client creature's rate a
    /// follower walks at isn't modelled (no client).
    pub(crate) fn speed(&self, id: u32, run: bool) -> f32 {
        let run = run && !self.stealth_walking(id);
        let rates = self.server.state(id).and_then(|s| s.motion.rates).unwrap_or(Rates { walk: 0.0, run: 0.0, mobile: true });
        let factor = self.speed_factor(id);
        if run { lift::run_speed(rates.run, factor) } else { lift::walk_speed(rates.walk, factor, || None) }
    }

    /// The virtual at 0x7c, CSWSCreature::SetAnimation: the creature holds what
    /// tsl-walkmesh's `animation_after` makes of `requested` (READY in combat is PAUSE, PAUSE
    /// out of it is READY, a form's animation,...), or keeps its animation (the dead).
    pub fn set_animation(&mut self, id: u32, requested: u32, observer: &mut dyn Observer) {
        let mut world = WalkSim::new(self, observer, id);
        world.set_animation(requested);
    }

    fn pause_ready_animation(&self, id: u32) -> u32 {
        if crate::combat::field(self, id, tsl_combat::creature_field::IN_COMBAT) != 0 { ANIMATION_PAUSE } else { ANIMATION_READY as u32 }
    }

    // GetUseRange and GetIsInUseRange: use_range.rs (tsl-walkmesh's lifts over the simulation).

    /// CSWSCreature::AIActionMoveToPoint on the node at the head of `id`'s queue
    /// (taken off it while it runs). See the module's notes for what isn't modelled.
    pub fn ai_move_to_point(&mut self, id: u32, node: &mut Node, observer: &mut dyn Observer) -> Outcome {
        if self.dead_or_dying(id) {
            self.stopped(id, Stop::CantMove);
            self.stats.action_why = Some("AIActionMoveToPoint: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))".into());
            return Outcome::Failed;
        }
        if self.motion_ready(id).is_none() {
            self.stats.action_why = Some("AIActionMoveToPoint: the creature has no pathfinding record in this port".into());
            return Outcome::Failed;
        }
        // : a creature a client steers keeps its movement state, and one walking
        // (0) or following (4, 5, 6) is left to UpdateState's quick walks: in progress. Any other
        // creature's movement state starts over.
        let client = self.steered(id);
        if client {
            if matches!(self.server.state(id).map(|s| s.motion.movement_state), Some(0 | 4 | 5 | 6)) {
                return Outcome::InProgress;
            }
        } else {
            self.server.state_mut(id).motion.movement_state = -1;
        }
        let goal = [node.float(0), node.float(1), node.float(2)];
        let area = node.object(3);
        let target = if node.count() < 5 { INVALID } else { node.object(4) };
        let flags = if node.count() < 6 { 0 } else { node.word(5) };
        let mut run = if self.stealth_walking(id) { 0 } else { flags & 1 };
        let client_path = flags >> 1 & 1;
        let shorten = flags >> 3 & 1;
        let formation = flags >> 4 & 7;
        let bits_7 = flags >> 7 & 3;
        let bit_9 = flags >> 9 & 1;
        let bit_10 = flags >> 10 & 1;
        let timed = flags & 4 != 0;
        if let Some(p) = self.server.state_mut(id).motion.path.as_mut() {
            p.info.set(info::STOP_BY_SIGHT, bit_10);
        }
        // == 1 (walking forced): not modelled.
        let _ = &mut run;
        let at = self.position_of(id).unwrap_or([0.0; 3]);
        let range = if node.count() < 7 {
            0.0
        } else {
            let area = self.server.area.as_ref();
            stop_distance(diff(goal, at), node.float(6), area.is_some(), || area.is_some_and(|a| a.walkmesh.clear_line_of_sight(at, goal).map(|r| r.is_ok()).unwrap_or(false)))
        };
        let client_id = if node.count() < 8 { 0 } else { node.word(7) };
        let timeout = if node.count() < 9 { 0.0 } else { node.float(8) };
        let offset = if node.count() > 9 { [node.float(9), node.float(10)] } else { [0.0; 2] };
        let timer = if node.count() > 0xb { (node.word(11), node.word(12)) } else { (0, 0) };
        let now = self.now();
        // A deadline passed: ForceMoveToPoint (a jump there).
        if timer.0 != 0 && timer.1 != 0 && self.server.clock.compare(now, timer) >= 0 {
            self.server.state_mut(id).motion.movement_state = 1;
            self.jump_to(id, goal, 20.0, true);
            self.stopped(id, Stop::Deadline);
            return Outcome::Complete;
        }
        // A timeout: the move again at the head, with the deadline it gives.
        if timed && timeout > 0.0 {
            let ms = tsl_walkmesh::pathfind::ftol(w(timeout) * 1000.0) as u32;
            let deadline = self.server.clock.add(now, (0, ms)).unwrap_or(now);
            let flags = move_flags(run, client_path, 0.0, shorten, formation, bits_7, bit_9, bit_10);
            let params = move_params(goal, area, target, flags, range, client_id, 0.0, offset, deadline);
            self.add_move_to_front(id, node.group, params);
            let m = &mut self.server.state_mut(id).motion;
            if let Some(p) = m.path.as_mut() {
                p.info.set_v(info::PATHING_TARGET, [0.0; 3]);
            }
            m.movement_state = 1;
            return Outcome::Complete;
        }
        let area_id = self.server.area_id();
        match self.thing(target).map(|t| (crate::host::thing_kind(t), t.object().position())) {
            Some((tsl_nwscript::commands::kind::CREATURE, target_at)) => {
                if let Some(p) = self.server.state_mut(id).motion.path.as_mut() {
                    p.info.set_v(info::TARGET_AT, target_at);
                }
                // Formation offsets (from the client's party leader) aren't modelled.
                let threshold = {
                    let t = r(w(magnitude(diff(at, target_at))) / 2.5);
                    if t <= 2.0 { 2.0 } else { t }
                };
                let moved = diff(goal, target_at);
                if area_id != area || r(w(threshold) * w(threshold)) < dot_self(moved) {
                    let walker = self.creature_of(id).map(|c| c.pathfind);
                    let safe = walker.and_then(|walker| self.server.area.as_ref()?.compute_safe_location(target_at, 20.0, &walker, true).ok().flatten());
                    let safe = safe.unwrap_or(target_at);
                    if dot_self(diff(target_at, safe)) < dot_self(moved) {
                        let flags = move_flags(run, client_path, 0.0, shorten, formation, bits_7, bit_9, 0);
                        let params = move_params(safe, area_id, target, flags, range, client_id, 0.0, offset, timer);
                        self.add_move_to_front(id, node.group, params);
                        return Outcome::Complete;
                    }
                }
                let use_range = self.use_range(id, target).map_or(0.0, |(_, r)| r);
                if offset == [0.0; 2] && self.in_use_range(id, target, r(w(range) - w(use_range))) {
                    let m = &mut self.server.state_mut(id).motion;
                    m.reset_at_end_of_path();
                    m.movement_state = 1;
                    self.set_animation(id, ANIMATION_READY as u32, observer);
                    self.stopped(id, Stop::InUseRange);
                    return Outcome::Complete;
                }
            }
            Some((tsl_nwscript::commands::kind::TRIGGER, target_at)) => {
                if let Some(p) = self.server.state_mut(id).motion.path.as_mut() {
                    p.info.set_v(info::TARGET_AT, target_at);
                }
                // A trigger whose is set walks to its nearest point: not modelled.
                if self.in_use_range(id, target, 0.0) {
                    self.post_script_event(id, target, crate::events::script_event::CLICKED, vec![id]);
                    self.set_animation(id, ANIMATION_READY as u32, observer);
                    self.stopped(id, Stop::Reached);
                    return Outcome::Complete;
                }
            }
            // A placeable (case 9 of AIActionMoveToPoint's switch on the target's kind, jumped to at
            // its GetUseRange call is at ):
            // where it stands is kept, and a move that is not yet for its use point
            // (bit 9 of the node's flags clear) goes again for it.
            Some((tsl_nwscript::commands::kind::PLACEABLE, target_at)) => {
                if let Some(p) = self.server.state_mut(id).motion.path.as_mut() {
                    p.info.set_v(info::TARGET_AT, target_at);
                }
                if bit_9 == 0
                    && let Some(done) = self.move_to_use_point(id, node, goal, area, target, range, [run, client_path, shorten, formation, bits_7, bit_9], (client_id, offset, timer))
                {
                    return done;
                }
            }
            // A door: where it stands is
            // kept; a linked door in use range is clicked, or for a closed one blocked (its
            // event, still in progress); else a move not yet for its use point goes again for it.
            Some((tsl_nwscript::commands::kind::DOOR, target_at)) => {
                if let Some(p) = self.server.state_mut(id).motion.path.as_mut() {
                    p.info.set_v(info::TARGET_AT, target_at);
                }
                let (linked, open) = match self.thing(target) {
                    Some(Thing::Door(d)) => (matches!(d.linked_to_flags, 1 | 2), d.open_state),
                    _ => (false, 0),
                };
                if linked && self.in_use_range(id, target, 0.0) {
                    if open == 0 {
                        self.post_script_event(target, id, crate::events::script_event::BLOCKED, Vec::new());
                        return Outcome::InProgress;
                    }
                    self.post_script_event(id, target, crate::events::script_event::CLICKED, vec![id]);
                    self.set_animation(id, ANIMATION_READY as u32, observer);
                    if let Some(p) = self.server.state_mut(id).motion.path.as_mut() {
                        reset_grid_search(p);
                        reset_way_points(p);
                        reset_inter_tile_search(p);
                    }
                    self.server.state_mut(id).motion.movement_state = 1;
                    self.stopped(id, Stop::Reached);
                    return Outcome::Complete;
                }
                if bit_9 == 0
                    && let Some(done) = self.move_to_use_point(id, node, goal, area, target, range, [run, client_path, shorten, formation, bits_7, bit_9], (client_id, offset, timer))
                {
                    return done;
                }
            }
            _ => {}
        }
        let mobile = self.server.state(id).and_then(|s| s.motion.rates).is_none_or(|r| r.mobile);
        if !mobile {
            self.stopped(id, Stop::CantMove);
            self.stats.action_why = Some("AIActionMoveToPoint: the creature cannot move".into());
            return Outcome::Failed;
        }
        if self.server.area.is_none() {
            return Outcome::InProgress;
        }
        // Already there (within 0.1, in the goal's area): put on the goal if it's safe.
        let d = diff(goal, at);
        if area_id == area && dot_self(d) < 0.01 {
            let walker = self.creature_of(id).map(|c| c.pathfind);
            let safe = walker.is_some_and(|walker| {
                let a = self.server.area.as_ref().expect("area");
                tsl_walkmesh::test_safe_location_point(&a.walkmesh, a, goal, &walker).unwrap_or(false)
            });
            if safe {
                self.set_position(id, goal);
            }
            self.set_animation(id, ANIMATION_PAUSE, observer);
            self.stopped(id, Stop::AlreadyThere);
            return Outcome::Complete;
        }
        let ignore_cre_path = self.creature_of(id).is_some_and(|c| c.data.ignore_cre_path != 0);
        let last_attack_target = self.creature_of(id).and_then(|c| c.data.combat_round.creature_fields.iter().find(|f| f.0 == tsl_combat::creature_field::LAST_ATTACK_TARGET.0).map(|f| f.1));
        {
            let m = &mut self.server.state_mut(id).motion;
            let p = m.path.as_mut().expect("path");
            p.info.set(field::OWNER, (client_path != 0) as u32);
            p.info.set(field::CREATURE, id);
            p.info.set(info::TARGET, target);
            let (saved, saved_area) = if p.info.u(field::REVERSED) == 0 {
                (p.info.v(field::GOAL), p.info.u(field::GOAL_AREA))
            } else {
                (p.info.v(field::START), p.info.u(field::START_AREA))
            };
            let moved = diff(goal, saved);
            if saved_area != area || 0.01 <= dot_self(moved) {
                // A new goal for the same record: the goal and start set, so that
                // starts the request again (its searches' state, not all of it).
                m.stop = None;
                p.info.set_v(field::GOAL, goal);
                p.info.set(field::GOAL_AREA, area);
                p.info.set_f(field::STOP_SHORT, range);
                p.compute_step_tolerance();
                p.info.set_v(field::START, at);
                p.info.set(field::START_AREA, area_id);
                p.info.set(info::NEW_REQUEST, 1);
                p.info.set(field::DONE, 0);
            }
        }
        let done = self.server.state(id).and_then(|s| s.motion.path.as_ref()).is_some_and(|p| p.done());
        if done {
            let now = self.now();
            let m = &mut self.server.state_mut(id).motion;
            m.walk_started = now;
            m.movement_state = 0;
            self.set_animation(id, if run == 0 { ANIMATION_WALK } else { ANIMATION_RUN }, observer);
            // : a client's walk is the quick walks' (in progress).
            if client {
                return Outcome::InProgress;
            }
            return self.walk_update_location(id, observer);
        }
        {
            let m = &mut self.server.state_mut(id).motion;
            let p = m.path.as_mut().expect("path");
            p.info.set(field::SHORTEN, shorten);
            p.info.set(info::BLOCKED, 0);
            if plans_on_grid(last_attack_target, d) {
                p.info.set(field::GRID_ONLY, 1);
            }
            // : a client's movement state is 2 while it plans.
            if client {
                m.movement_state = 2;
            }
            if ignore_cre_path {
                p.info.set(field::SKIP_CREATURES, 1);
            }
        }
        let outcome = self.path_step(id);
        if let Some(p) = self.server.state_mut(id).motion.path.as_mut() {
            p.info.set(field::SHORTEN, 0);
        }
        match outcome {
            Some(PathOutcome::Done) => {
                let m = &mut self.server.state_mut(id).motion;
                let p = m.path.as_mut().expect("path");
                let to = p.info.u(info::TARGET);
                m.walking_to = to;
                p.info.set(info::AVOIDED, INVALID);
                p.info.set_v(info::AVOIDED_AT, [0.0; 3]);
                if to != target {
                    node.set_word(4, to);
                }
                p.info.set(info::CLIENT_PATH, client_id & 0xff);
                p.info.set(info::WALK_INDEX, 0);
                m.running = run != 0;
                self.set_animation(id, if run == 0 { ANIMATION_WALK } else { ANIMATION_RUN }, observer);
                if client {
                    // : the walk's clock now, movement state 0, QuickWalk(1) (which
                    // only starts its clock: no time has passed).
                    let now = self.now();
                    let m = &mut self.server.state_mut(id).motion;
                    m.walk_started = now;
                    m.movement_state = 0;
                    return match self.quick_walk(id, 1, observer) {
                        lift::DONE => Outcome::Complete,
                        _ => Outcome::InProgress,
                    };
                }
                self.walk_update_location(id, observer)
            }
            Some(PathOutcome::InProgress) => Outcome::InProgress,
            _ => {
                // No path: stand, start again from here, and wait 2 to 4 seconds (0.1 for the
                // player) before the next action.
                self.note_no_path(id, node, goal, area, range);
                let at = self.position_of(id).unwrap_or(at);
                let is_player = self.server.party.controlled_creature() == id;
                let m = &mut self.server.state_mut(id).motion;
                // A client's movement state is 2 again (tsl-walkmesh's ai_action_move_to_point).
                if client {
                    m.movement_state = 2;
                }
                // failure branch starts the next move from here by moving the
                // *goal* (0x1c/0x20) here, not the start: the queued walk's goal check in
                // read_node then sees a new goal and starts the request again. Leaving the goal
                // at the use point keeps the failed request's DONE with an empty path, and the
                // move is "arrived" where it stands without ever planning again.
                if let Some(p) = m.path.as_mut() {
                    p.info.set(info::CLIENT_PATH, client_id & 0xff);
                    p.info.set_v(field::GOAL, at);
                    p.info.set(field::GOAL_AREA, area_id);
                }
                self.set_animation(id, ANIMATION_READY as u32, observer);
                self.stopped(id, Stop::NoPath);
                let roll = self.rand();
                let seconds = r(w(r(w((roll % 100) as f32) / 50.0)) + 2.0);
                let seconds = if is_player { 0.1 } else { seconds };
                self.server.state_mut(id).actions.add_to_front(kind::WAIT, node.group, vec![Param::Float(seconds)]);
                if timer.0 != 0 && timer.1 != 0 {
                    // Orient along the travel vector (or target waypoint facing) when a forced move
                    // snaps directly to `goal` on `NoPath` so NPCs don't stay facing backwards.
                    let dx = goal[0] - at[0];
                    let dy = goal[1] - at[1];
                    let len = (dx * dx + dy * dy).sqrt();
                    let ori = if let Some(Thing::Waypoint(w)) = self.thing(target) {
                        let o = w.object.orientation();
                        if o[0] != 0.0 || o[1] != 0.0 { Some(o) } else { None }
                    } else {
                        None
                    }
                    .or_else(|| (len > 1e-4).then_some([dx / len, dy / len, 0.0]));
                    if let Some(o) = ori
                        && let Some(t) = self.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id)))
                    {
                        t.object_mut().set_orientation(o.map(f32::to_bits));
                    }
                    self.set_position(id, goal);
                    return Outcome::Complete;
                }
                Outcome::Failed
            }
        }
    }

    /// A placeable or door not yet in use range, for a move whose bit 9 is clear: the move goes
    /// again for its use point with its use range (bit 9 set, so this happens once), unless the
    /// move already is that (the same range and the point within a millimetre of the goal). Some
    /// answer where the handler ends here.
    #[allow(clippy::too_many_arguments)]
    fn move_to_use_point(&mut self, id: u32, node: &Node, goal: Vec3, area: u32, target: u32, range: f32, flags: [u32; 6], more: (u32, [f32; 2], (u32, u32))) -> Option<Outcome> {
        let (point, use_range) = self.use_range(id, target)?;
        if use_range == range && vector_magnitude(diff(point, goal)) <= 0.001 {
            return None;
        }
        let [run, client_path, shorten, formation, bits_7, _] = flags;
        let (client_id, offset, timer) = more;
        let bits = move_flags(run, client_path, 0.0, shorten, formation, bits_7, 1, 0);
        let params = move_params(point, area, target, bits, use_range, client_id, 0.0, offset, timer);
        self.add_move_to_front(id, node.group, params);
        self.server.state_mut(id).motion.movement_state = 1;
        Some(Outcome::Complete)
    }

    /// The log line for a move whose path request failed, with the
    /// request as the planner left it, before the failure branch moves its goal. The escape's
    /// 005EBO failure (the log of round 5b: state 1 after 1 steps) is the game's own answer under
    /// the recorded inputs: its, run in walkmesh-reference for the log's named requests
    /// (`--path-from`/`--path-to`, fix6-005ebo-planner-against-the-exe), fails each of them in
    /// one step exactly as here, because from those starts no path point of 003ebo.pth has a
    /// clear direct line. That is the recorded inputs' answer, not a proof about every point of
    /// the arrival alcove of room 003eboo or every goal in the boarders' hall.
    /// Figures:, "The 005EBO arrival alcove".
    fn note_no_path(&mut self, id: u32, node: &Node, goal: Vec3, area: u32, range: f32) {
        let Some(p) = self.server.state(id).and_then(|s| s.motion.path.as_ref()) else { return };
        let i = &p.info;
        let (start, steps, direct, grid, shorten, state) = (i.v(field::START), i.i(field::STEPS), i.i(field::DIRECT), i.u(field::GRID_ONLY), i.u(field::SHORTEN), i.u(field::POINT_STATE));
        let target = node.object(4);
        let line = format!(
            "MoveToPoint of {} to ({:.2}, {:.2}, {:.2}) in area {area:#x} (target {}, stop short {range:.2}) failed: the pathfinder found no path from ({:.2}, {:.2}, {:.2}) after {steps} steps (direct line verdict {direct}, grid only {grid}, shorten {shorten}, path point state {state}); AIActionMoveToPoint answers 3 and queues its pathfinding wait",
            crate::action_log::who(self, id),
            goal[0], goal[1], goal[2],
            if target == INVALID { "none".to_string() } else { crate::action_log::who(self, target) },
            start[0], start[1], start[2],
        );
        let key = format!("{:x?} {area:#x}", goal.map(f32::to_bits));
        // The reason costs a walk over the area's path points: only for a line that is written.
        let why = if crate::action_log::will_note(self, (id, kind::MOVE_TO_POINT, &key)) { self.why_no_path(id) } else { String::new() };
        crate::action_log::note_keyed(self, (id, kind::MOVE_TO_POINT, &key), format!("{line}{why}"));
        self.stats.action_why = Some("the move's path request failed (the line above): AIActionMoveToPoint failure branch".into());
    }

    /// Why the path-point search of a creature's failed request found nothing, for the log line: where
    /// the start's and the goal's path points lie among the area's (the.pth's connections: the game's
    /// search follows only those), and which links dropped (a placeable, or a
    /// door with its Static flag, on the link). The arrival of 103PER is an example of the first: its
    /// path points 4 to 8 are a group of five the file connects to nothing else, so a search from there
    /// ends in the engine as it does here.
    fn why_no_path(&mut self, id: u32) -> String {
        let Some(request) = self.server.state(id).and_then(|s| s.motion.path.clone()) else { return String::new() };
        let mut paths = self.area_paths();
        let reach = self.server.area.as_ref().map(|area| paths.reach(area, &request));
        let points = paths.points.points.clone();
        self.server.area_paths = Some(paths);
        let (start, goal) = (request.info.u(field::START_POINT), request.info.u(field::GOAL_POINT));
        if points.is_empty() {
            return "; path points: this area has none; the grid search (PlotGridPath) found no path.".into();
        }
        if start as usize >= points.len() || goal as usize >= points.len() {
            return "; path points: none chosen (ClosestPathPoint found no point the start or the goal can walk to).".into();
        }
        let at = |i: u32| format!("point {i} at ({:.2}, {:.2})", points[i as usize].x, points[i as usize].y);
        let Some(Ok(reach)) = reach else { return String::new() };
        if !reach.connections.contains(&goal) {
            let mut group = reach.connections.clone();
            group.sort_unstable();
            let list = if group.len() <= 8 { format!(" ({group:?})") } else { String::new() };
            return format!(
                "path points: the area's.pth connects the start's {} to {} of {} points{list} and not to the goal's {}; a search between them runs out of points, in the game's as here.",
                at(start),
                group.len(),
                points.len(),
                at(goal)
            );
        }
        if !reach.reached.contains(&goal) {
            let cuts: Vec<String> = reach
                .dropped
                .iter()
                .filter(|d| !reach.reached.contains(&d.to))
                .take(4)
                .map(|d| {
                    let what = match d.why {
                        Dropped::Placeable => "a placeable",
                        Dropped::StaticDoor => "a static door",
                        Dropped::CreatureLost => "a creature not found",
                    };
                    let place = self.thing(d.object).map(|t| t.object().position()).map_or(String::new(), |p| format!(" at ({:.2}, {:.2})", p[0], p[1]));
                    format!("{what} {}{place} on the link from point {} to point {}", crate::action_log::who(self, d.object), d.from, d.to)
                })
                .collect();
            return format!(
                "path points: the connections lead from the start's {} to the goal's {}, but drops the links the way takes ({} of {} points reached): {}.",
                at(start),
                at(goal),
                reach.reached.len(),
                points.len(),
                cuts.join("; ")
            );
        }
        format!(
            "path points: the links lead from the start's {} to the goal's {} ({} points reached); the search did not finish within {} steps, or a later join of the path failed (path point state {}).",
            at(start),
            at(goal),
            reach.reached.len(),
            crate::path::MAX_STEPS,
            request.info.u(field::POINT_STATE)
        )
    }

    /// The area's pathfinding: its path points (the area's .pth, CSWSArea::LoadPathPoints) and the
    /// planner's scratch, made when the area is new. They are the area's (`Server::area_paths`, dropped
    /// whenever an area is loaded): a module change makes a new area, whose id is 1 in every module, so
    /// the planner can't be told from the one of the module left by that id.
    fn area_paths(&mut self) -> crate::path::Paths {
        match self.server.area_paths.take() {
            Some(paths) => paths,
            None => {
                let name = self.server.module.entry_area.to_ascii_lowercase();
                let points = self.server.resman.read(&name, tsl_formats::ResType(3003)).ok().flatten().and_then(|pth| crate::path::PathPoints::parse(&pth)).unwrap_or_default();
                crate::path::Paths::new(points)
            }
        }
    }

    /// → : one step of the creature's request with the step budget
    /// the request started again first when says (`restart`).
    fn path_step(&mut self, id: u32) -> Option<PathOutcome> {
        let mut request = self.server.state_mut(id).motion.path.take()?;
        if request.info.u(info::NEW_REQUEST) == 1 {
            restart(&mut request);
        }
        let mut paths = self.area_paths();
        let result = match self.server.area.as_ref() {
            // A Checked error here is the planner refusing the request (a malformed block or
            // table): the game's answers 1, 2 or 3 and has no such return, so it
            // is a gap in our model. Counted, so a replay or test sees it; the move still
            // takes the no-path branch like a failed outcome.
            Some(area) => {
                let ps_before = request.info.u(field::POINT_STATE);
                let grid_only = request.info.u(field::GRID_ONLY);
                let started = std::time::Instant::now();
                let answer = paths.step(area, &mut request, WALK_STEP_BUDGET);
                let elapsed_ns = started.elapsed().as_nanos() as u64;
                let elapsed_ms = elapsed_ns as f32 / 1e6;
                self.stats.path_micros += elapsed_ns / 1000;
                crate::ai_update::update_sim_frame_telemetry(|t| {
                    t.path_ms += elapsed_ms;
                    t.path_calls = t.path_calls.saturating_add(1);
                    if elapsed_ms >= 1.0 && elapsed_ms > t.slow_path_ms {
                        let tag = area
                            .creature(ObjectId(id))
                            .map(|c| String::from_utf8_lossy(&c.data.object.tag))
                            .unwrap_or_default();
                        let label = if tag.is_empty() {
                            format!("{id:#x}")
                        } else {
                            format!("{id:#x}({tag})")
                        };
                        t.record_slow_path(elapsed_ms, &label);
                    }
                });
                if crate::ai_update::walk_prof_enabled() {
                    crate::ai_update::WALK_PROF_DATA.with(|d| {
                        let mut p = d.borrow_mut();
                        p.path_ns += elapsed_ns;
                        p.path_calls += 1;
                    });
                    if elapsed_ns > 5_000_000 {
                        let tag = area
                            .creature(ObjectId(id))
                            .map(|c| String::from_utf8_lossy(&c.data.object.tag).into_owned())
                            .unwrap_or_default();
                        let ps_after = request.info.u(field::POINT_STATE);
                        let direct = request.info.i(field::DIRECT);
                        let sp = request.info.u(field::START_POINT);
                        let gp = request.info.u(field::GOAL_POINT);
                        let steps = request.info.i(field::STEPS);
                        let (out_s, rds, lc, lr) = match &answer {
                            Ok(s) => (format!("{:?}", s.outcome), s.readings, s.links_computed, s.links_replayed),
                            Err(_) => ("Err".to_string(), 0, 0, 0),
                        };
                        eprintln!(
                            "        [path-spike {id:#x}({tag})] {elapsed_ms:.2}ms state={ps_before}->{ps_after} grid_only={grid_only} direct={direct} pts={sp}->{gp} steps={steps} reads={rds} links={lc}/{lr} out={out_s}"
                        );
                    }
                }
                match answer {
                    Ok(step) => {
                        self.stats.path_steps += 1;
                        self.stats.path_steps_failed += u64::from(step.outcome == PathOutcome::Failed);
                        self.stats.path_links_computed += u64::from(step.links_computed);
                        self.stats.path_links_replayed += u64::from(step.links_replayed);
                        Some(step)
                    }
                    Err(_) => {
                        self.stats.planner_refusals += 1;
                        None
                    }
                }
            }
            None => None,
        };
        if let Some(step) = &result
            && let Some(area) = self.server.area.as_mut()
        {
            crate::path::apply(area, &step.effects);
            let moved = step.effects.iter().filter(|e| matches!(e, tsl_walkmesh::pathfind::Effect::SetPosition { creature, .. } if *creature == id)).count();
            self.server.state_mut(id).motion.relocations += moved as u32;
        }
        self.server.area_paths = Some(paths);
        self.server.state_mut(id).motion.path = Some(request);
        Some(result.map_or(PathOutcome::Failed, |s| s.outcome))
    }

    /// AddMoveToPointActionToFront: movement state 2, the pathing target cleared
    /// action 1 at the head.
    pub fn add_move_to_front(&mut self, id: u32, group: u16, params: Vec<Param>) {
        let m = &mut self.server.state_mut(id).motion;
        m.movement_state = 2;
        m.clear_target();
        self.server.state_mut(id).actions.add_to_front(kind::MOVE_TO_POINT, group, params);
    }

    /// CSWSObject::SetPosition(point, 1, 1, 0) for an object of the area (the list kept in x
    /// order).
    pub fn set_position(&mut self, id: u32, point: Vec3) {
        if let Some(area) = self.server.area.as_mut() {
            area.set_position(ObjectId(id), point.map(f32::to_bits), true);
        }
    }

    /// A script event for `object` from `caller`, due now (AddEventDeltaTime(0, 0, caller,
    /// object, 10, event)).
    pub fn post_script_event(&mut self, caller: u32, object: u32, event: u16, objects: Vec<u32>) {
        let e = crate::events::ScriptEvent { objects, ..crate::events::ScriptEvent::new(event) };
        self.signal(caller, object, e);
    }

    /// CSWSCreature::WalkUpdateLocation for `id`: tsl-walkmesh's lift
    /// (`walk::walk_update_location`) over the simulation (`WalkSim`), with the creature's time
    /// since its last AI update and its fraction of full speed. In progress while
    /// it walks on; complete when the walk is done, with why it stopped (worked out from the
    /// calls the walk made: `Calls::why`), or Arrived at the path's end. A walk the standalone flow
    /// declines stops the walker where it stands and fails the move (`Stop::Declined`).
    pub fn walk_update_location(&mut self, id: u32, observer: &mut dyn Observer) -> Outcome {
        let Some((elapsed, speed)) = self.server.state(id).filter(|s| s.motion.path.is_some()).map(|s| (s.motion.elapsed, s.motion.speed)) else {
            return Outcome::InProgress;
        };
        if self.creature_of(id).is_none() {
            return Outcome::InProgress;
        }
        let t0 = crate::ai_update::walk_prof_enabled().then(std::time::Instant::now);
        let mut world = WalkSim::new(self, observer, id);
        let answer = lift::walk_update_location(&mut world, elapsed, speed);
        if let Some(t0) = t0 {
            let ns = t0.elapsed().as_nanos() as u64;
            crate::ai_update::WALK_PROF_DATA.with(|d| {
                let mut p = d.borrow_mut();
                p.walk_ns += ns;
                p.walk_calls += 1;
            });
        }
        if answer.is_err() {
            world.pause();
        }
        let (why, clicked) = (world.why, world.calls.clicked);
        match answer {
            Ok(2) if clicked => {
                self.stopped(id, Stop::Reached);
                Outcome::Complete
            }
            Ok(2) => {
                if let Some(why) = why {
                    self.stopped(id, why);
                } else if self.server.state(id).is_some_and(|s| s.motion.stop.is_none()) {
                    self.stopped(id, Stop::Arrived);
                    // How far from the path's last point it stands, seen from above.
                    let end = self.server.state(id).and_then(|s| s.motion.path.as_ref()).and_then(|p| p.waypoints().last().copied());
                    let at = self.position_of(id).unwrap_or([0.0; 3]);
                    self.server.state_mut(id).motion.arrival = end.map(|e| magnitude([sub(e[0], at[0]), sub(e[1], at[1]), 0.0]));
                }
                Outcome::Complete
            }
            Ok(_) => Outcome::InProgress,
            Err(_) => {
                self.stopped(id, Stop::Declined);
                Outcome::Failed
            }
        }
    }

    /// : whether a client steers the creature: `Motion::client` (`steer`), or with
    /// `steer_party` the player or a party member (TestObjectVisible's first rule for a creature:
    /// the player's own, or set). The game also steers any creature on the player's visible
    /// list (seen or heard); tsl-sim doesn't.
    pub fn steered(&self, id: u32) -> bool {
        self.server.state(id).is_some_and(|s| s.motion.client) || (self.steer_party && self.party_member(id))
    }

    /// A client steers the creature or not: its walks become the quick walk's.
    pub fn steer(&mut self, id: u32, client: bool) {
        self.server.state_mut(id).motion.client = client;
        self.steered_gen = self.steered_gen.wrapping_add(1);
    }

    /// CSWSCreature::WalkUpdateLocation_QuickWalk(restart) for `id`: tsl-walkmesh's
    /// lift (`walk::walk_update_location_quick`) over the simulation (`WalkSim`): 1 while it
    /// walks on, 2 when it is done. A walk that moved and ended keeps why it stopped (as
    /// `walk_update_location`); a deadline's jump is `Stop::Deadline`. A walk the standalone flow declines
    /// (a path or walkmesh it can't read: the game never gets there) pauses the walker, drops
    /// its move as the walk's end does, keeps `Stop::Declined` and is done.
    pub fn quick_walk(&mut self, id: u32, restart: u32, observer: &mut dyn Observer) -> u32 {
        // The game's creatures always have their CPathfindInformation.
        if self.motion_ready(id).is_none() {
            return lift::DONE;
        }
        let following = self.server.state(id).is_some_and(|s| s.motion.movement_state == lift::state::FOLLOW as i32);
        let in_dialog_or_cutscene = self.server.dialogue.gui_state != 0
            || (self.server.dialogue.gui_owner != 0
                && self.server.dialogue.gui_owner != tsl_nwscript::commands::INVALID)
            || crate::dialogue::running(self).is_some()
            || self.server.cutscene.camera_mode != 0;
        // Honor Solo Mode strictly, pause party follow during dialogues/cutscenes (so companions
        // stand cleanly in frame instead of skating along stale follow trails while explicit
        // scripted `ActionMoveTo*` moves in movement_state 0 still run normally), and yield to
        // external Redeemed combat control: keep `walk_started` fresh so follow resumes smoothly
        // without a giant elapsed-time jump.
        if following
            && self.party_member(id)
            && (in_dialog_or_cutscene
                || self.server.party.table.as_ref().is_some_and(|t| t.solo_mode)
                || self.server.party.client_follow.external_combat.contains(&id))
        {
            let now = self.now();
            let st = self.server.state_mut(id);
            st.motion.walk_started = now;
            if in_dialog_or_cutscene
                && matches!(st.motion.animation, 0x2712 | 0x2713 | 0x2714 | 0x276d | 0x276e)
            {
                st.motion.animation = 0x2710;
            }
            return lift::WALKING;
        }
        let mut world = WalkSim::new(self, observer, id);
        let answer = lift::walk_update_location_quick(&mut world, restart);
        if answer.is_err() {
            world.pause();
            world.drop_move_action(true);
        }
        let (why, clicked, walked) = (world.why, world.calls.clicked, world.walked);
        match answer {
            Ok(lift::DONE) if clicked => {
                self.stopped(id, Stop::Reached);
                lift::DONE
            }
            Ok(lift::DONE) if walked => {
                if let Some(why) = why {
                    self.stopped(id, why);
                } else if self.server.state(id).is_some_and(|s| s.motion.stop.is_none()) {
                    self.stopped(id, Stop::Arrived);
                    let end = self.server.state(id).and_then(|s| s.motion.path.as_ref()).and_then(|p| p.waypoints().last().copied());
                    let at = self.position_of(id).unwrap_or([0.0; 3]);
                    self.server.state_mut(id).motion.arrival = end.map(|e| magnitude([sub(e[0], at[0]), sub(e[1], at[1]), 0.0]));
                }
                lift::DONE
            }
            Ok(answer) => answer,
            Err(_) => {
                self.server.state_mut(id).motion.movement_state = 1;
                if following && self.party_member(id) {
                    // A follower's walk is (walk/follow.rs): what it reads of the client's party, the
                    // trail or the area, this port could not give it.
                    let at = self.position_of(id).unwrap_or([0.0; 3]);
                    let line = format!(
                        "the follow walk of {} declined at ({:.2}, {:.2}, {:.2}): the client party, its trail or the area gave it nothing to read (this port's gap, the game never gets here); the follower stands this update",
                        crate::action_log::who(self, id),
                        at[0],
                        at[1],
                        at[2]
                    );
                    crate::action_log::note_keyed(self, (id, kind::FOLLOW_LEADER, "walk declined"), line);
                }
                self.stopped(id, Stop::Declined);
                lift::DONE
            }
        }
    }

    /// CSWSCreature::UpdateSubareasOnMoveTo for a creature of the area moving from
    /// `from` to `to`: its subareas kept, the enter and exit events posted.
    pub fn update_subareas_on_move(&mut self, id: u32, from: Vec3, to: Vec3, crossing: Crossing, transitions: bool) {
        let trap_radius = *self.trap_radius.get_or_insert_with(|| crate::trigger::trap_radius(&self.server.rules));
        let moved = {
            let crate::server::Server { area, states, party, .. } = &mut self.server;
            let had: &[ObjectId] = states.get(&id).map_or(&[], |s| s.subareas.as_slice());
            let in_party = party.creatures.contains(&id);
            let leader = party.client_slots.first().or_else(|| party.creatures.first()) == Some(&id);
            let mover = Mover { id: ObjectId(id), subareas: had, party: in_party, leader };
            area.as_mut().and_then(|a| a.update_subareas_on_move_to(&mover, from, to, crossing, transitions, trap_radius).ok())
        };
        if let Some(moved) = moved {
            if let Some(now) = moved.subareas {
                self.server.state_mut(id).subareas = now;
            }
            if !moved.events.is_empty() {
                self.post_subarea_events(&moved.events);
            }
        }
    }

    /// A creature put at `point` (ComputeSafeLocation within `range`, with or without the line
    /// test): SetPosition and its subareas updated as a jump.
    /// Whether a place was found.
    pub fn jump_to(&mut self, id: u32, point: Vec3, range: f32, straight: bool) -> bool {
        let Some(walker) = self.creature_of(id).map(|c| c.pathfind) else { return false };
        let found = self.server.area.as_ref().and_then(|a| a.compute_safe_location(point, range, &walker, straight).ok().flatten());
        let Some(spot) = found else { return false };
        self.set_position(id, spot);
        self.update_subareas_on_jump(id, spot, true);
        true
    }

    /// (`at`, the creature's area, `events`) for a creature of the area put at
    /// `at`: its subareas there kept, the enter and exit events posted when `events`
    pub fn update_subareas_on_jump(&mut self, id: u32, at: Vec3, events: bool) {
        let trap_radius = *self.trap_radius.get_or_insert_with(|| crate::trigger::trap_radius(&self.server.rules));
        let moved = {
            let crate::server::Server { area, states, party, .. } = &mut self.server;
            let had: &[ObjectId] = states.get(&id).map_or(&[], |s| s.subareas.as_slice());
            let in_party = party.creatures.contains(&id);
            let leader = party.client_slots.first().or_else(|| party.creatures.first()) == Some(&id);
            let mover = Mover { id: ObjectId(id), subareas: had, party: in_party, leader };
            area.as_mut().and_then(|a| a.update_subareas_on_jump(&mover, at, events, trap_radius).ok())
        };
        if let Some(moved) = moved {
            if let Some(now) = moved.subareas {
                self.server.state_mut(id).subareas = now;
            }
            if !moved.events.is_empty() {
                self.post_subarea_events(&moved.events);
            }
        }
    }

    /// AddPathfindingWaitActionToFront: a wait of `seconds` (0.3 for 0; 0.1 for the
    /// player) at the head, in `group`.
    pub fn add_pathfinding_wait(&mut self, id: u32, group: u16, seconds: f32) {
        let mut s = if seconds != 0.0 { seconds } else { 0.3 };
        if self.server.party.controlled_creature() == id {
            s = 0.1;
        }
        self.server.state_mut(id).actions.add_to_front(kind::WAIT, group, vec![Param::Float(s)]);
    }
}

// --- tsl-walkmesh's walk over the simulation ------------------------------------------------------

/// What one WalkUpdateLocationDistance did that says why it stopped (the engine keeps no such
/// record: `Calls::why` reads it off the calls the lift made where the engine makes them).
#[derive(Clone, Copy, Debug, Default)]
struct Calls {
    /// The step found blocked (the walk ends there, one way or another).
    blocked: Option<lift::Step>,
    /// The smoothed path dropped: blocked six times, or by the target itself.
    gave_up: bool,
    /// PlotPathAroundCreature's answer.
    plotted: Option<i32>,
    /// The walker paused (the use-range and sight stops, and every stop for a step).
    paused: bool,
    /// WalkUpdateLocation clicked its target (a trigger or linked door reached).
    clicked: bool,
}

impl Calls {
    /// Why a WalkUpdateLocationDistance that ended stopped, None for the path's end.
    fn why(&self, runner: &Runner) -> Option<Stop> {
        if self.gave_up {
            return Some(Stop::BlockedTooOften);
        }
        match self.plotted {
            Some(0) => return Some(Stop::NoDetour),
            Some(-2) => return Some(Stop::GoalInsideDetour),
            _ => {}
        }
        if let Some(step) = self.blocked {
            // Not walked round: no creature in the way (a wall, door or placeable), or the
            // creature last walked round, still where it stood.
            return Some(if runner.creature_of(step.creature).is_some() { Stop::StillInTheWay } else { Stop::Blocked });
        }
        self.paused.then_some(Stop::InUseRange)
    }
}

/// tsl-walkmesh's walk (`tsl_walkmesh::walk`) over the simulation, for the walker `id`: its
/// CPathfindInformation (`Motion::path`) and the creature fields the walk reads and writes
/// (`Motion`, the object's position and facing), the area's rooms and objects for the walk's
/// queries, the events its calls post and the scripts PlotPathAroundCreature runs. Made only
/// for a creature of the area (the walk never takes the area away: modules change between
/// frames).
struct WalkSim<'a> {
    runner: &'a mut Runner,
    observer: &'a mut dyn Observer,
    id: u32,
    /// The walk's list of the subareas it crossed (WalkUpdateLocation's CExoArrayList).
    crossed: Vec<ObjectId>,
    /// The last WalkUpdateLocationDistance's calls, and why it stopped.
    calls: Calls,
    why: Option<Stop>,
    /// A walk along the path ran (the quick walk got past its waits).
    walked: bool,
}

/// What a client creature asks of its server creature when it animates (CSWCObject::SetAnimation's
/// dead gate, CSWCCreature::GetPauseReadyAnimation's injured pause).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreatureHealth {
    /// GetDead (the virtual at 0x94).
    pub dead: bool,
    /// : a member of the party.
    pub party_member: bool,
    /// GetCurrentHitPoints, as the short the virtual returns.
    pub hit_points: i16,
}

impl Runner {
    /// The server creature's answers to the client creature's animation (None: not a creature of
    /// the area).
    pub fn creature_health(&self, id: u32) -> Option<CreatureHealth> {
        self.creature_of(id)?;
        Some(CreatureHealth { dead: self.get_dead(id), party_member: self.party_member(id), hit_points: self.current_hp(id).unwrap_or(0) })
    }

    /// CServerExoApp::IsInjured of a creature of the area:
    /// the maximum hit points are the virtual's (the rules' view), so it costs a view; ask when
    /// the hit points change.
    pub fn creature_injured(&mut self, id: u32, observer: &mut dyn Observer) -> bool {
        if self.creature_of(id).is_none() {
            return false;
        }
        let mut world = WalkSim::new(self, observer, id);
        tsl_walkmesh::set_animation::injured(&mut world)
    }
}

impl<'a> WalkSim<'a> {
    fn new(runner: &'a mut Runner, observer: &'a mut dyn Observer, id: u32) -> WalkSim<'a> {
        WalkSim { runner, observer, id, crossed: Vec::new(), calls: Calls::default(), why: None, walked: false }
    }

    fn area(&self) -> &SimArea {
        self.runner.server.area.as_ref().expect("the walk runs for a creature of the area")
    }

    fn path(&self) -> Option<&PathRequest> {
        self.runner.server.state(self.id)?.motion.path.as_ref()
    }

    fn path_mut(&mut self) -> Option<&mut PathRequest> {
        self.runner.server.state_mut(self.id).motion.path.as_mut()
    }

    /// The door or placeable test of the step named in the way (NoNonWalkPolysDetailed's
    /// answer, the report's, which the engine keeps in its report only): the same test asked again, for
    /// the log line of a walk that ended Blocked (OBJECT_INVALID: none found).
    fn step_blocker(&self, from: Vec3, to: Vec3) -> u32 {
        let Some(p) = self.path() else { return INVALID };
        let (radius, height) = (p.info.f(field::RADIUS), p.info.f(field::HEIGHT));
        let (low, high) = if to[2] > from[2] { (from[2], to[2]) } else { (to[2], from[2]) };
        let lo = r(w(low) - 0.100_000_001_490_116_12);
        let hi = r(w(height) + 0.100_000_001_490_116_12 + w(high));
        match tsl_walkmesh::no_non_walk_polys_detailed(self.area(), from, to, lo, hi, radius, &[], None, false) {
            Ok((false, Some(id))) => id,
            _ => INVALID,
        }
    }
}

impl PathWorld for WalkSim<'_> {
    type Rooms = tsl_walkmesh::Area;
    type Objects = SimArea;

    fn rooms(&self) -> &tsl_walkmesh::Area {
        &self.area().walkmesh
    }

    fn objects(&self) -> &SimArea {
        self.area()
    }

    fn surface_walk(&self, material: u32) -> Option<i32> {
        use crate::area::Walkmesh;
        self.area().walkmesh.walk(material)
    }

    fn path_points(&self) -> &[PathPoint] {
        &[]
    }

    fn connections(&self) -> &[u32] {
        &[]
    }

    fn timer(&mut self) -> u64 {
        0
    }

    fn blocker(&mut self, _id: u32) -> Blocker {
        Blocker::None
    }

    fn creature_radius(&self, id: u32) -> Option<(f32, Vec3)> {
        let c = self.area().creature(ObjectId(id))?;
        Some((c.pathfind.radius, c.data.object.position()))
    }

    fn creature_78(&self, id: u32) -> Option<u32> {
        self.area().creature(ObjectId(id)).map(|_| 1)
    }

    fn area_id(&self) -> Option<u32> {
        Some(self.area().header.id.0)
    }
}

/// What SetAnimation asks of the creature. The sim has no client: its camera mode and party
/// are the client's, so the injured gait (0x276d, 0x276e, which WalkUpdateLocation reads no
/// speed for) is never shown here, and the server's hit point maximum isn't asked.
impl AnimationWorld for WalkSim<'_> {
    fn dead(&mut self) -> u32 {
        u32::from(self.runner.get_dead(self.id))
    }

    fn party_member(&mut self) -> bool {
        self.runner.party_member(self.id)
    }

    fn current_hit_points(&mut self) -> i16 {
        self.runner.current_hp(self.id).unwrap_or(0)
    }

    fn max_hit_points(&mut self) -> i16 {
        let id = self.id;
        match crate::combat::with_view(&mut *self.runner, &mut *self.observer, |v| tsl_rules::creature::max_hit_points_virtual(v, ObjectId(id), true)) {
            Some(Ok(max)) => max,
            _ => 0,
        }
    }

    fn ambient_state(&mut self) -> u8 {
        self.runner.creature_of(self.id).map_or(0, |c| c.data.ambient_animation)
    }

    fn in_combat(&mut self) -> bool {
        crate::combat::field(self.runner, self.id, tsl_combat::creature_field::IN_COMBAT) != 0
    }

    /// appearance.2da's DisableInjuredAnim of the creature's appearance.
    fn injured_anim_disabled(&mut self) -> bool {
        use tsl_world::rules::{Rules, Table};
        let Some(app) = self.runner.creature_of(self.id).map(|c| c.data.appearance.appearance_type) else { return false };
        if let Some(&cached) = self.runner.injured_anim_disabled.get(&app) {
            return cached;
        }
        let cell = self.runner.server.rules.string(Table::Appearance, app as i32, "DisableInjuredAnim").map(|(s, _)| s).unwrap_or_default();
        let disabled = String::from_utf8_lossy(&cell).trim().parse::<i32>().is_ok_and(|v| v != 0);
        self.runner.injured_anim_disabled.insert(app, disabled);
        disabled
    }

    fn shows_injured_gait(&mut self) -> bool {
        false
    }

    /// bit 0 (the activity flags) or active stealth mode.
    fn stealthed(&mut self) -> bool {
        self.runner.server.state(self.id).is_some_and(|s| s.perception.stealth_mode != 0)
            || crate::combat::field(self.runner, self.id, tsl_combat::cast::field::ACTIVITY_1120) & 1 != 0
    }

    fn has_feat(&mut self, feat: u32) -> bool {
        self.runner.creature_of(self.id).is_some_and(|c| c.data.stats.rules.feats.contains(&(feat as u16)))
    }
}

impl WalkWorld for WalkSim<'_> {
    fn in_area(&mut self) -> bool {
        self.runner.thing(self.id).is_some()
    }

    fn walker_position(&mut self) -> Vec3 {
        self.runner.position_of(self.id).unwrap_or([0.0; 3])
    }

    fn mover(&mut self) -> lift::Mover {
        let (position, facing) = self.runner.thing(self.id).map_or(([0.0; 3], [0.0; 3]), |t| (t.object().position(), t.object().orientation()));
        let animation = self.runner.server.state(self.id).map_or(ANIMATION_READY as u32, |s| s.motion.animation);
        lift::Mover { id: self.id, position, facing, animation }
    }

    fn info(&self, offset: usize) -> u32 {
        self.path().map_or(0, |p| p.info.u(offset))
    }

    fn set_info(&mut self, offset: usize, value: u32) {
        if let Some(p) = self.path_mut() {
            p.info.set(offset, value);
        }
    }

    fn smooth(&mut self, index: usize) -> Checked<f32> {
        let p = self.path().ok_or(Bad)?;
        if index >= p.info.i(field::SMOOTH_COUNT).max(0) as usize {
            return Err(Bad);
        }
        p.info.loaded(field::SMOOTH).ok_or(Bad)?.f(index)
    }

    fn free_smooth(&mut self) {
        self.calls.gave_up = true;
        if let Some(p) = self.path_mut() {
            p.info.put(field::SMOOTH, None);
        }
    }

    /// The sim's GetUseRange.
    fn use_range(&mut self, target: u32) -> Checked<Option<(Vec3, f32)>> {
        Ok(self.runner.use_range(self.id, target))
    }

    fn object_exists(&self, id: u32) -> bool {
        self.runner.thing(id).is_some()
    }

    fn creature(&mut self, id: u32) -> Option<(Vec3, Vec3)> {
        self.runner.creature_of(id).map(|c| (c.data.object.position(), c.data.object.orientation()))
    }

    /// CSWSCreature::BumpFriends(friend, to, from): tsl-walkmesh's lift (move_checks.rs `SimBump`):
    /// the party's leader walking into a party member steps it aside.
    fn bump_friends(&mut self, friend: u32, to: Vec3, from: Vec3) -> Checked<bool> {
        self.runner.bump_friends(self.id, friend, to, from)
    }

    fn door_animation(&mut self, id: u32) -> Option<u32> {
        match self.runner.thing(id) {
            Some(Thing::Door(d)) => Some(d.object.animation),
            _ => None,
        }
    }

    fn post_blocked(&mut self, door: u32, walker: u32) {
        self.runner.post_script_event(door, walker, crate::events::script_event::BLOCKED, Vec::new());
    }

    fn plot_path_around(&mut self, way_round: u32, blocker: u32) -> Checked<(i32, u32)> {
        let (code, way) = self.runner.plot_path_around_creature(self.id, blocker, way_round != 0, &mut *self.observer);
        self.calls.plotted = Some(code);
        Ok((code, u32::from(way)))
    }

    fn set_way_round(&mut self, creature: u32, value: u32) {
        if self.runner.motion_ready(creature).is_some()
            && let Some(p) = self.runner.server.state_mut(creature).motion.path.as_mut()
        {
            p.info.set(walk_field::WAY_ROUND, value);
        }
    }

    fn pause(&mut self) {
        self.calls.paused = true;
        let animation = self.runner.pause_ready_animation(self.id);
        self.set_animation(animation);
    }

    fn set_animation(&mut self, animation: u32) {
        if let Some(held) = animation_after(self, animation) {
            let motion = &mut self.runner.server.state_mut(self.id).motion;
            motion.animation = held;
            motion.anim_serial = motion.anim_serial.wrapping_add(1);
        }
    }

    fn player_creature(&mut self) -> u32 {
        self.runner.server.party.controlled_creature()
    }

    /// The client's "can't get past" line: no client.
    fn combat_message(&mut self) {}

    fn subareas_crossed(&mut self, from: Vec3, to: Vec3) {
        if let Some(area) = self.runner.server.area.as_ref() {
            let _ = crate::subarea::subareas_crossed(area, from, to, &mut self.crossed);
        }
    }

    fn walk_speed(&mut self) -> f32 {
        self.runner.speed(self.id, false)
    }

    fn run_speed(&mut self) -> f32 {
        self.runner.speed(self.id, true)
    }

    fn set_speed(&mut self, speed: f32) {
        self.runner.server.state_mut(self.id).motion.speed = speed;
    }

    fn fast_walk(&self) -> bool {
        false
    }

    fn walk_begins(&mut self) {
        self.crossed.clear();
    }

    fn walk_ends(&mut self) {
        self.crossed.clear();
    }

    /// The client's GUI panels: no client.
    fn close_gui_panels(&mut self) {}

    /// UpdateSubareasOnMoveTo(its position, `to`, 1, the walk's list, 0): without transitions.
    fn update_subareas(&mut self, to: Vec3) {
        let from = self.walker_position();
        self.runner.update_subareas_on_move(self.id, from, to, Crossing::Given(Some(&self.crossed)), false);
    }

    fn set_position(&mut self, position: Vec3) {
        self.runner.set_position(self.id, position);
    }

    fn set_orientation(&mut self, facing: Vec3) {
        if let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(self.id))) {
            c.data.object.set_orientation(facing.map(f32::to_bits));
        }
    }

    /// The client's party follow point: no client.
    fn party_follow(&mut self, _position: Vec3, _facing: Vec3) {}

    fn target(&mut self, id: u32) -> Target {
        match self.runner.thing(id) {
            Some(Thing::Trigger(t)) => Target::Trigger { trap: t.is_trap != 0 },
            Some(Thing::Door(d)) => Target::Door { linked: matches!(d.linked_to_flags, 1 | 2), open: d.open_state },
            // Only the quick walk looks at a creature target (WalkUpdateLocation passes over it).
            Some(Thing::Creature(c)) => Target::Creature { position: c.data.object.position() },
            _ => Target::Other,
        }
    }

    /// The sim's GetIsInUseRange (`Runner::in_use_range`, approximate).
    fn in_use_range(&mut self, target: u32) -> Checked<bool> {
        Ok(self.runner.in_use_range(self.id, target, 0.0))
    }

    fn post_clicked(&mut self, walker: u32, target: u32) {
        self.calls.clicked = true;
        self.runner.post_script_event(walker, target, crate::events::script_event::CLICKED, vec![walker]);
    }

    fn reset_at_end_of_path(&mut self) {
        self.runner.server.state_mut(self.id).motion.reset_at_end_of_path();
    }

    /// The lift's, with why it stopped worked out from its calls.
    fn walk_distance(&mut self, mover: &lift::Mover, distance: f32, position: &mut Vec3, facing: &mut Vec3) -> Checked<bool> {
        let clicked = self.calls.clicked;
        self.calls = Calls { clicked, ..Calls::default() };
        self.walked = true;
        let ended = lift::walk_update_location_distance(self, mover, distance, position, facing)?;
        self.why = if ended { self.calls.why(self.runner) } else { None };
        Ok(ended)
    }

    /// The lift's, the blocked step kept for `Calls::why`.
    fn step(&mut self, walker: u32, from: Vec3, to: Vec3) -> Checked<lift::Step> {
        let step = lift::step_test(self, walker, from, to)?;
        if !step.clear {
            self.calls.blocked = Some(step);
            if walker == self.id && step.creature == INVALID {
                let blocker = self.step_blocker(from, to);
                self.runner.server.state_mut(self.id).motion.blocker = blocker;
            }
        }
        Ok(step)
    }

    // The quick walk's own (`walk_update_location_quick`), for a creature a client steers. The
    // client's party (its follow data, RecaulateFollowPoint) isn't modelled: the trait's
    // defaults (no party index) stand.

    fn steered(&mut self) -> bool {
        self.runner.steered(self.id)
    }

    fn walker_state(&mut self) -> u32 {
        self.runner.server.state(self.id).map_or(1, |s| s.motion.movement_state as u32)
    }

    fn set_walker_state(&mut self, state: u32) {
        self.runner.server.state_mut(self.id).motion.movement_state = state as i32;
    }

    fn walker_runs(&mut self) -> bool {
        !self.runner.stealth_walking(self.id) && self.runner.server.state(self.id).is_some_and(|s| s.motion.running)
    }

    fn walker_mobile(&mut self) -> bool {
        self.runner.server.state(self.id).and_then(|s| s.motion.rates).is_none_or(|r| r.mobile)
    }

    fn walker_speed(&mut self) -> f32 {
        self.runner.server.state(self.id).map_or(1.0, |s| s.motion.speed)
    }

    fn walk_clock(&mut self) -> (u32, u32) {
        self.runner.server.state(self.id).map_or((0, 0), |s| s.motion.walk_started)
    }

    fn set_walk_clock(&mut self, at: (u32, u32)) {
        self.runner.server.state_mut(self.id).motion.walk_started = at;
    }

    fn walk_elapsed(&mut self) -> u32 {
        self.runner.server.state(self.id).map_or(0, |s| s.motion.walk_elapsed)
    }

    fn set_walk_elapsed(&mut self, ms: u32) {
        self.runner.server.state_mut(self.id).motion.walk_elapsed = ms;
    }

    /// The world timer (tsl-sim has one timer: the active timer is the world's).
    fn active_time(&mut self) -> (u32, u32) {
        self.runner.now()
    }

    fn timer_subtract(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
        self.runner.server.clock.subtract(a, b)
    }

    fn timer_compare(&mut self, a: (u32, u32), b: (u32, u32)) -> i32 {
        self.runner.server.clock.compare(a, b)
    }

    // The follow walks (movement states 3 to 6) are tsl-walkmesh's lifts (the trait's default
    // `follow`). A follower's reads the client's party (walk/follow.rs: the slots, the
    // leader's trail and the follow points `party_world::ClientFollow` keeps while it is `on`); without
    // the party's image (no party index) it answers 1 at once and the follower stands, as
    // AIActionFollowLeader leaves it. would carry a pushed or jumping creature along its
    // path (nothing in tsl-sim sets states 4 to 6 yet).

    fn party_index(&mut self, _lookup: lift::PartyLookup) -> Option<usize> {
        self.f_party_index()
    }

    fn follow_entry(&mut self, index: usize) -> Checked<lift::FollowEntry> {
        self.f_entry(index)
    }

    /// The entry's, where its creature stands.
    fn set_follow_position(&mut self, index: usize, position: Vec3) {
        self.f_set_vec(index, 0x5c, position);
    }

    fn set_follow_point(&mut self, index: usize, point: Vec3, path: u32) {
        self.f_set_vec(index, 0x18, point);
        self.f_set_word(index, 0x24, path);
    }

    fn leader_rate(&mut self) -> Checked<f32> {
        self.f_leader_rate()
    }

    fn walker_leads(&mut self) -> bool {
        self.f_walker_leads()
    }

    fn leader_position(&mut self) -> Option<Vec3> {
        self.f_leader().ok().map(|(_, p)| p)
    }

    fn process_follow_point(&mut self, position: Vec3, facing: Vec3) {
        self.f_process_point(position, facing);
    }

    /// CSWCCreature::ResetCameraToFollow: the camera is the viewer's.
    fn reset_follow_camera(&mut self) {}

    fn recalculate_follow_point(&mut self) {
        self.f_recalculate();
    }

    fn path_data_angle(&mut self, path: u32) -> Checked<f32> {
        self.f_path_angle(path)
    }

    fn process_follow_point_by(&mut self, position: Vec3, facing: Vec3, _third: f32) {
        self.f_process_point(position, facing);
    }

    fn follow_word(&mut self, index: usize, offset: usize) -> Checked<u32> {
        self.f_word(index, offset)
    }

    fn set_follow_word(&mut self, index: usize, offset: usize, value: u32) {
        self.f_set_word(index, offset, value);
    }

    /// Follow-walk direct line check (`walk_update_location_follow`): while following the leader,
    /// ignore fellow party members (preventing single-file doorway companion-vs-companion jams)
    /// and match `follow_modes`'s narrow doorway clearance (`radius - 0.1`) so steps approved by
    /// the follow modes through narrow Peragus/Harbinger doorways are never rejected by full radius.
    fn test_direct_line(&mut self, from: Vec3, to: Vec3, radius: f32, height: f32) -> Checked<bool> {
        let mut me = tsl_walkmesh::Walker {
            id: self.info(field::CREATURE),
            ignore: [self.info(field::IGNORE), self.info(field::IGNORE + 4)],
            radius,
            personal_space: f32::from_bits(self.info(field::PERSONAL_SPACE)),
            height,
            skip_creatures: self.info(field::SKIP_CREATURES) != 0,
            object: self.info(field::OBJECT),
        };
        let is_follower = self.runner.server.state(self.id).is_some_and(|s| s.motion.movement_state == lift::state::FOLLOW as i32)
            && self.runner.server.party.client_follow.index_of(self.id).is_some_and(|slot| slot > 0);
        if is_follower {
            let others: Vec<u32> = self
                .runner
                .server
                .party
                .client_slots
                .iter()
                .copied()
                .filter(|&cid| cid != self.id && cid != INVALID)
                .take(2)
                .collect();
            if let Some(&a) = others.first() {
                me.ignore[0] = a;
            }
            if let Some(&b) = others.get(1) {
                me.ignore[1] = b;
            }
        }
        let area = self.area();
        let mut objects = tsl_walkmesh::WalkerObjects { objects: area, walker: &me };
        if tsl_walkmesh::test_direct_line(&area.walkmesh, from, to, radius, height, &mut objects)? == tsl_walkmesh::DirectLine::Clear {
            return Ok(true);
        }
        if is_follower {
            let narrow = (radius - 0.1).max(0.20);
            if narrow < radius {
                me.radius = narrow;
                let mut objects = tsl_walkmesh::WalkerObjects { objects: area, walker: &me };
                return Ok(tsl_walkmesh::test_direct_line(&area.walkmesh, from, to, narrow, height, &mut objects)? == tsl_walkmesh::DirectLine::Clear);
            }
        }
        Ok(false)
    }

    fn follow_mode(&mut self, index: usize, kind: u32, distance: &mut f32) -> Checked<u32> {
        self.f_mode(index, kind, distance)
    }

    fn follow_moved(&mut self, from: Vec3, to: Vec3) {
        self.f_moved(from, to);
    }

    fn leader_client(&mut self) -> Checked<(u32, Vec3)> {
        self.f_leader()
    }

    fn head_turn(&mut self) -> Checked<f32> {
        self.f_head_turn()
    }

    fn look_at(&mut self, target: u32) {
        self.f_look_at(target);
    }

    /// ForceMoveToPoint as the sim's own deadline does it (a jump to the goal, within 20 m).
    fn force_move(&mut self, _area: u32, goal: Vec3, _target: u32) {
        self.runner.jump_to(self.id, goal, 20.0, true);
        self.runner.stopped(self.id, Stop::Deadline);
    }

    /// RemoveHead on the queue: a move to a point goes, anything else
    /// stays at the head.
    fn drop_move_action(&mut self, _check_empty: bool) {
        let q = &mut self.runner.server.state_mut(self.id).actions;
        if q.nodes.front().is_some_and(|n| n.kind == kind::MOVE_TO_POINT) {
            q.nodes.pop_front();
            q.started = (0, 0);
        }
    }

    fn has_action(&mut self, kind: u32) -> bool {
        self.runner.server.state(self.id).is_some_and(|s| s.actions.has(kind))
    }

    /// : the first move to a point in the queue, its goal (parameters 0 to 2).
    fn move_action_goal(&mut self) -> Option<Vec3> {
        let q = &self.runner.server.state(self.id)?.actions;
        let n = q.nodes.iter().find(|n| n.kind == kind::MOVE_TO_POINT)?;
        Some([n.float(0), n.float(1), n.float(2)])
    }

    fn set_move_action_goal(&mut self, goal: Vec3) {
        let q = &mut self.runner.server.state_mut(self.id).actions;
        if let Some(n) = q.nodes.iter_mut().find(|n| n.kind == kind::MOVE_TO_POINT) {
            for (i, c) in goal.into_iter().enumerate() {
                n.set_word(i, c.to_bits());
            }
        }
    }
}

/// CServerAIMaster::UpdateState's quick walks for `level` (tsl-events' `quick_walks`, the loop at
/// ) over the simulation's AI lists: each creature a client steers whose first action is
/// a move, a follow (0x3d) or 0x46, or whose movement state is 4, 5 or 6, takes a QuickWalk(0)
/// step; one that is done stands (movement state 1).
pub fn quick_walks(runner: &mut Runner, level: usize, observer: &mut dyn Observer) {
    struct Lists<'a> {
        runner: &'a mut Runner,
        observer: &'a mut dyn Observer,
    }
    impl tsl_events::update::QuickWalks for Lists<'_> {
        type Object = u32;
        fn count(&mut self, level: usize) -> usize {
            self.runner.server.ai.lists[level].len()
        }
        /// : an object above the area's and module's types.
        fn object_at(&mut self, level: usize, index: usize) -> Option<u32> {
            let id = *self.runner.server.ai.lists[level].get(index)?;
            self.runner.object_kind(id).filter(|&k| k > tsl_events::update::AREA_TYPE).map(|_| id)
        }
        fn walker(&mut self, id: u32) -> tsl_events::update::Walker {
            let s = self.runner.server.state(id);
            tsl_events::update::Walker {
                client: self.runner.steered(id),
                creature: self.runner.creature_of(id).is_some(),
                first_action: s.and_then(|s| s.actions.nodes.front()).map(|n| n.kind),
                movement_state: s.map_or(0, |s| s.motion.movement_state),
            }
        }
        fn quick_walk(&mut self, id: u32) -> u32 {
            self.runner.quick_walk(id, 0, &mut *self.observer)
        }
        fn set_movement_state(&mut self, id: u32, state: i32) {
            self.runner.server.state_mut(id).motion.movement_state = state;
        }
    }
    tsl_events::update::quick_walks(&mut Lists { runner, observer }, level);
}

/// Runs the exact `tsl_events::update::quick_walks` step restricted to a pre-filtered list of
/// steered creature IDs belonging to `level` (preserving exact `ai.lists[level]` order).
pub fn quick_walks_subset(runner: &mut Runner, level: usize, candidates: &[u32], observer: &mut dyn Observer) {
    for &id in candidates {
        if !runner.server.ai.lists[level].contains(&id) {
            continue;
        }
        if !runner.object_kind(id).is_some_and(|k| k > tsl_events::update::AREA_TYPE) {
            continue;
        }
        let s = runner.server.state(id);
        let w = tsl_events::update::Walker {
            client: runner.steered(id),
            creature: runner.creature_of(id).is_some(),
            first_action: s.and_then(|s| s.actions.nodes.front()).map(|n| n.kind),
            movement_state: s.map_or(0, |s| s.motion.movement_state),
        };
        if tsl_events::update::walks_quickly(&w)
            && runner.quick_walk(id, 0, observer) == tsl_events::update::QUICK_WALK_STOPPED
        {
            runner.server.state_mut(id).motion.movement_state = 1;
        }
    }
}

fn plans_on_grid(last_attack_target: Option<u32>, d: Vec3) -> bool {
    last_attack_target.is_some_and(|t| t != INVALID) && dot_self(d) < 25.0
}

/// Zeroes the words at `offsets` and frees the blocks there.
fn clear(p: &mut PathRequest, offsets: &[usize]) {
    for &o in offsets {
        p.info.set(o, 0);
        p.info.put(o, None);
    }
}

/// CPathfindInformation::ResetGridSearchData.
fn reset_grid_search(p: &mut PathRequest) {
    clear(p, &[0x168, 0x170, 0x174, 0x178, 0x17c, 0x180, 0x184, 0x188, 0x18c]);
    p.info.set(0x164, 0x442f_0000);
    p.info.set(0x190, 700);
    p.info.set(0x1d4, 0x47c3_5000);
}

fn reset_way_points(p: &mut PathRequest) {
    clear(p, &[0x8c, 0x90, 0x94, 0x98, 0x9c, 0xf8, 0x104, 0x108, 0x10c, 0x110, 0x118, 0x11c]);
    p.info.set(0x114, 0x3f80_0000);
}

fn reset_inter_tile_search(p: &mut PathRequest) {
    clear(p, &[0xc0, 0xc4, 0xc8, 0xcc, 0xd0, 0xd4, 0xd8, 0xdc, 0xe0, 0xf4]);
}

pub fn restart(p: &mut PathRequest) {
    if p.info.u(info::TILE_RESET) == 1 {
        reset_inter_tile_search(p);
        reset_grid_search(p);
        p.info.set(info::TILE_RESET, 0);
    } else {
        let reversed = p.info.u(field::REVERSED);
        p.info.set(field::DONE, 1);
        clear(p, &[0x1c, 0x20, 0x24, 0xb4, 0xb8, 0xa0, 0xa4, 0xa8, 0xac, 0xb0]);
        reset_grid_search(p);
        reset_way_points(p);
        reset_inter_tile_search(p);
        clear(p, &[0x1d0, 0x1b8, 0x1bc, 0x1c0, 0x1c4, 0x1c8, 0x1cc, 0x1dc, 0x1d8]);
        p.info.set(0x20c, 0x442f_0000);
        p.info.set(0x1d4, 0x7f7f_ffff);
        p.info.set(field::REVERSED, reversed);
    }
    p.info.set(field::STEPS, 0);
    p.info.set(field::DONE, 0);
    p.info.set(info::NEW_REQUEST, 0);
}

/// The smoothed waypoints set to `points`. A list past a block's cap (4 MB:
/// no spliced path comes near it) leaves the request's waypoints as they were.
pub fn set_waypoints(p: &mut PathRequest, points: &[[f32; 2]]) {
    let Ok(mut block) = tsl_walkmesh::pathfind::Block::of(points.len(), 8) else {
        return;
    };
    block.words = points.iter().flat_map(|q| [q[0].to_bits(), q[1].to_bits()]).collect();
    p.info.set(field::SMOOTH_COUNT, (points.len() * 2) as u32);
    p.info.put(field::SMOOTH, Some(block));
}

/// A new group for the actions a handler adds.
pub const NEW: u16 = GROUP_NEW;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attacker_plans_a_near_goal_on_the_grid() {
        let near = [3.0, 3.99, 0.0];
        // Attacking (a last attack target): within 5 m on the grid alone; at 5 m or more not.
        assert!(plans_on_grid(Some(0x302), near));
        assert!(!plans_on_grid(Some(0x302), [3.0, 4.0, 0.0]));
        assert!(!plans_on_grid(Some(0x302), [6.0, 0.0, 0.0]));
        // No last attack target (OBJECT_INVALID, or the field never written): the path points.
        assert!(!plans_on_grid(Some(INVALID), near));
        assert!(!plans_on_grid(None, near));
        // Object 0 is a target like any other.
        assert!(plans_on_grid(Some(0), near));
    }

    /// The stop distance's test: a creature with no area drops it whether or
    /// not the goal is within it; the squares are summed unrounded and the total stored once, so
    /// a goal (-2.6158113, 1.5493815, 0.5465975) away is within 3.0889838 (rounding each square to
    /// a float first put it outside).
    #[test]
    fn the_stop_distance_follows_expected_sum_and_its_area_test() {
        let d = [3223808372u32, 1069961762, 1057746384].map(f32::from_bits);
        let range = f32::from_bits(0x4045_b1e9);
        assert_eq!(stop_distance(d, range, true, || false), 0.0, "within it and out of sight: dropped");
        assert_eq!(stop_distance(d, range, true, || true), range, "within it and in sight: kept");
        assert_eq!(stop_distance([10.0, 0.0, 0.0], 2.0, false, || true), 0.0, "no area: dropped though the goal is farther");
        assert_eq!(stop_distance([10.0, 0.0, 0.0], 2.0, true, || false), 2.0, "farther than it: kept");
        assert_eq!(stop_distance([f32::NAN, 0.0, 0.0], 2.0, true, || false), 2.0, "unordered: kept");
    }

    /// Whether the server's queue holds the script event (caller, object, type).
    fn signalled(r: &Runner, caller: u32, object: u32, kind: u16) -> bool {
        r.server.events.events.iter().any(|e| e.caller == caller && e.object == object && matches!(&e.data, crate::events::Data::Script(s) if s.kind == kind))
    }

    #[test]
    fn a_linked_door_still_swinging_open_blocks_and_an_open_one_is_clicked() {
        let Some((mut r, _)) = crate::test_world::new_game() else { return };
        let pc = r.server.party.creatures[0];
        let area = r.server.area.as_ref().unwrap();
        let door = area.list.iter().map(|o| o.0).find(|&id| matches!(r.thing(id), Some(Thing::Door(_)))).expect("a door in 001EBO");
        let at = r.thing(door).unwrap().object().position();
        let set_door = |r: &mut Runner, open_state: u8, current: u8| {
            if let Some(Thing::Door(d)) = r.server.area.as_mut().unwrap().objects.get_mut(&ObjectId(door)) {
                d.linked_to_flags = 1;
                d.open_state = open_state;
                d.current_open_state = current;
            }
        };
        set_door(&mut r, 0, 1);
        r.motion_ready(pc).expect("a pathing record");
        let (point, _) = r.use_range(pc, door).expect("the door's use point");
        r.set_position(pc, point);
        assert!(r.in_use_range(pc, door, 0.0), "the player stands in the door's use range");
        let area_id = r.server.area_id();
        let node = || Node { kind: kind::MOVE_TO_POINT, group: 0, params: crate::actions::move_params(at, area_id, door, 0, 0.0, 0, 0.0, [0.0; 2], (0, 0)), clearable: true };
        let mut quiet = crate::script::Quiet;
        r.server.state_mut(pc).motion.movement_state = 1;
        assert_eq!(r.ai_move_to_point(pc, &mut node(), &mut quiet), Outcome::InProgress, "a door still swinging open (OpenState 0) blocks");
        assert!(signalled(&r, door, pc, crate::events::script_event::BLOCKED));
        assert!(!signalled(&r, pc, door, crate::events::script_event::CLICKED));
        set_door(&mut r, 1, 1);
        r.server.state_mut(pc).motion.path.as_mut().unwrap().info.set(0x114, 0);
        r.server.state_mut(pc).motion.movement_state = 1;
        assert_eq!(r.ai_move_to_point(pc, &mut node(), &mut quiet), Outcome::Complete);
        assert!(signalled(&r, pc, door, crate::events::script_event::CLICKED));
        let m = &r.server.state(pc).unwrap().motion;
        assert_eq!(m.path.as_ref().unwrap().info.u(0x114), 0x3f80_0000, "ResetWayPointData");
        assert_eq!((m.movement_state, m.stop), (1, Some(Stop::Reached)));
    }
}
