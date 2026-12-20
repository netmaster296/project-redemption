//! The walker's CPathfindInformation and the creature fields the walk writes are read and
//! written through `WalkWorld`, as the engine does in place: the runtime over the game's memory
//! tsl-sim over its own creatures. The pure queries (heights
//! lines of sight, the door, placeable and creature tests) are tsl-walkmesh's own over
//! `PathWorld`'s rooms and objects; everything else the walk does to the game (BumpFriends
//! the door's blocked event, PlotPathAroundCreature, the animations, freeing the path, the
//! subareas crossed) is a `WalkWorld` call made where the engine makes it.

use crate::collision::WalkHitInfo;
use crate::geometry::{add, dot, normalize, r, scale, sqrt_f, sub, w};
use crate::mesh::{Bad, Checked};
use crate::pathfind::{PathWorld, field};
use crate::safe::{CreatureTest, Walker, no_creatures_on_line_report};
use crate::set_animation::AnimationWorld;
use crate::statics::{clear_line_of_sight_whole, no_non_walk_polys_detailed};
use crate::{Vec3, area::compute_height};

pub const INVALID: u32 = 0x7f00_0000;

/// The CPathfindInformation fields the walk uses beyond the planner's (`pathfind::field`).
pub mod walk_field {
    /// The object the walk leads to (its use range ends the walk); empties it
    /// while it tests a step, so the creature test doesn't pass over it.
    pub const TARGET: usize = 0x30;
    /// The walk's index into the smoothed path (in floats).
    pub const WALK_INDEX: usize = 0x9c;
    /// Set: stop short of the target once it is in sight within (AddMoveToPointAction's
    /// bit 10).
    pub const STOP_BY_SIGHT: usize = 0x240;
    /// The way round the last creature avoided went (CAvoidCreature +0).
    pub const WAY_ROUND: usize = 0x244;
    /// The creature last walked round, and where it stood.
    pub const AVOIDED: usize = 0x254;
    pub const AVOIDED_AT: usize = 0x258;
    /// How many steps a creature or object has blocked: after 5 the walk gives up.
    pub const BLOCKED: usize = 0x268;
}
use walk_field::*;

/// The animations the walk checks and sets.
pub mod animation {
    pub const WALK: u32 = 0x2712;
    pub const WALK_BACKWARDS: u32 = 0x2713;
    pub const RUN: u32 = 0x2714;
    /// A door's while it is closed.
    pub const DOOR_CLOSED: u32 = 0x2726;
}

/// The script event a closed door posts to the creature it blocks (CScriptEvent type 0x1f).
pub const EVENT_BLOCKED: u16 = 0x1f;

// --- the speeds and the path left ----------------------------------------------------------------

/// : the creature's movement factor, plus 0.1 with feat 0xc3 (each sum
/// stored), kept within 0.125..=1.5 (NaN passes).
pub fn speed_factor(factor: f32, quick: bool) -> f32 {
    let mut f = factor;
    if quick {
        f = r(w(f) + 0.100_000_001_490_116_12);
    }
    // `test ah, 5; jp`: below 0.125 (ordered) clamps.
    if f < 0.125 {
        return 0.125;
    }
    // `test ah, 0x41; jne`: above 1.5 clamps.
    if f > 1.5 { 1.5 } else { f }
}

pub fn walk_speed(walk_rate: f32, factor: f32, follow: impl FnOnce() -> Option<f32>) -> f32 {
    let v = r(w(factor) * (w(walk_rate) * 1000.0));
    // `test ah, 0x41; jp`: neither below nor equal (or unordered).
    if v <= 100.0 {
        return 0.0;
    }
    match follow() {
        Some(rate) => r(w(rate) * 1000.0),
        None => v,
    }
}

/// : the running speed, `factor * (rate * 1000)` stored, at least 1000.
pub fn run_speed(run_rate: f32, factor: f32) -> f32 {
    let v = r(w(factor) * (w(run_rate) * 1000.0));
    // `test ah, 5; jp`: below 1000 (ordered) is raised.
    if v < 1000.0 { 1000.0 } else { v }
}

/// : the length of the path left: from the creature to the waypoint at the walk's
/// index (the waypoint at height 0), then waypoint to waypoint, each length added to the total
/// and stored.
pub fn path_remaining(position: Vec3, smooth: &[f32], index: usize, count: usize) -> Checked<f32> {
    let mut total = 0.0f32;
    let mut i = index;
    while i < count {
        let here = [*smooth.get(i).ok_or(Bad)?, *smooth.get(i + 1).ok_or(Bad)?, 0.0];
        let from = if i == index { position } else { [*smooth.get(i - 2).ok_or(Bad)?, *smooth.get(i - 1).ok_or(Bad)?, 0.0] };
        total = r(w(crate::geometry::length(sub(here, from))) + w(total));
        i += 2;
    }
    Ok(total)
}

// --- the walk's world ------------------------------------------------------------------------------

/// The walker as the walk reads it: its id (+4), position, facing and animation
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mover {
    pub id: u32,
    pub position: Vec3,
    pub facing: Vec3,
    pub animation: u32,
}

pub fn quiet(x: f32) -> f32 {
    if x.is_nan() { f32::from_bits(x.to_bits() | 0x0040_0000) } else { x }
}

/// What the walk asks of the game besides the pathfinder's view of the area.
pub trait WalkWorld: PathWorld + AnimationWorld {
    /// CSWSObject::GetArea: whether the walker is in an area.
    fn in_area(&mut self) -> bool;
    /// The walker's position, as it stands now.
    fn walker_position(&mut self) -> Vec3;
    /// The walker's id, position, facing and animation, as they stand now.
    fn mover(&mut self) -> Mover;
    /// A word of the walker's CPathfindInformation, and a write to one.
    fn info(&self, offset: usize) -> u32;
    fn set_info(&mut self, offset: usize, value: u32);
    /// The smoothed path's float `index`.
    fn smooth(&mut self, index: usize) -> Checked<f32>;
    fn free_smooth(&mut self);
    /// CSWSCreature::GetUseRange(target, point, range, 0, 0) for the walker: the use point and
    /// range, None where it answers 0.
    fn use_range(&mut self, target: u32) -> Checked<Option<(Vec3, f32)>>;
    /// GetGameObject and AsSWSObject: the object's id when it exists (ClearLineOfSight's
    /// ignore list).
    fn object_exists(&self, id: u32) -> bool;
    fn creature(&mut self, id: u32) -> Option<(Vec3, Vec3)>;
    /// CSWSCreature::BumpFriends(friend, to, from) on the walker: a friend in the way stepping
    /// aside.
    fn bump_friends(&mut self, friend: u32, to: Vec3, from: Vec3) -> Checked<bool>;
    /// GetDoorByGameObjectID: the door's animation, None for no door.
    fn door_animation(&mut self, id: u32) -> Option<u32>;
    /// AddEventDeltaTime(0, 0, door, walker, 10, CScriptEvent(0x1f)): the door that blocked the
    /// walk tells the walker.
    fn post_blocked(&mut self, door: u32, walker: u32);
    /// CAvoidCreature::PlotPathAroundCreature for the walker and the creature in its way, the
    /// record's +0 (the way round first) given: its answer and the record's +0 after.
    fn plot_path_around(&mut self, way_round: u32, blocker: u32) -> Checked<(i32, u32)>;
    /// The creature's CPathfindInformation written.
    fn set_way_round(&mut self, creature: u32, value: u32);
    /// The virtual at 0x7c on the walker (SetAnimation) with GetPauseReadyAnimation's answer,
    /// and with `animation`. What the creature then holds is not always the animation asked for:
    /// `set_animation::animation_after` says (READY in combat is PAUSE, an injured walk is
    /// 0x276d, ...); a world that keeps the animation itself stores that, one that calls the
    /// game's virtual lets the game.
    fn pause(&mut self);
    fn set_animation(&mut self, animation: u32);
    /// CServerExoApp::GetPlayerCreatureId.
    fn player_creature(&mut self) -> u32;
    /// CGuiInGame::SetCombatMessage (the client's "can't get past" line).
    fn combat_message(&mut self);
    /// on the walker's area: the subareas the walk from `from` to `to` crosses
    /// appended to the walk's list.
    fn subareas_crossed(&mut self, from: Vec3, to: Vec3);

    // WalkUpdateLocation's own calls.

    fn walk_speed(&mut self) -> f32;
    fn run_speed(&mut self) -> f32;
    /// The walker's (the fraction of full speed it walks at) written.
    fn set_speed(&mut self, speed: f32);
    /// : set, every walk goes 15 times as far.
    fn fast_walk(&self) -> bool;
    /// The walk's list of subareas crossed made (an empty CExoArrayList), and freed.
    fn walk_begins(&mut self);
    fn walk_ends(&mut self);
    /// CSWSCreature::AutoCloseGUIPanels(1).
    fn close_gui_panels(&mut self);
    /// CSWSCreature::UpdateSubareasOnMoveTo(its position, `to`, 1, the walk's list, 0).
    fn update_subareas(&mut self, to: Vec3);
    /// CSWSObject::SetPosition(position, 1, 1, 0) and SetOrientation(facing) on the walker.
    fn set_position(&mut self, position: Vec3);
    fn set_orientation(&mut self, facing: Vec3);
    /// The client's party follow point (a walker with set that is the client party's
    /// character 0: CSWPartyFollowDataArray::ProcessPoint(position, Yaw(facing, 0.5))).
    fn party_follow(&mut self, position: Vec3, facing: Vec3);
    /// GetGameObject on the walk's target: what the walk's end looks at.
    fn target(&mut self, id: u32) -> Target;
    /// CSWSCreature::GetIsInUseRange(target, 0.0, 0, 0) for the walker.
    fn in_use_range(&mut self, target: u32) -> Checked<bool>;
    /// AddEventDeltaTime(0, 0, walker, target, 10, CScriptEvent(0x1e) with the walker as its
    /// object): the walker clicked its target.
    fn post_clicked(&mut self, walker: u32, target: u32);
    /// CPathfindInformation::ResetAtEndOfPath on the walker's request.
    fn reset_at_end_of_path(&mut self);

    /// WalkUpdateLocationDistance, as WalkUpdateLocation calls it: this crate's, unless the
    /// world answers it otherwise (the runtime calls the game's address, so each level keeps its
    /// own mode).
    fn walk_distance(&mut self, mover: &Mover, distance: f32, position: &mut Vec3, facing: &mut Vec3) -> Checked<bool> {
        walk_update_location_distance(self, mover, distance, position, facing)
    }

    /// as WalkUpdateLocationDistance calls it: this crate's, unless the world
    /// answers it otherwise.
    fn step(&mut self, walker: u32, from: Vec3, to: Vec3) -> Checked<Step> {
        step_test(self, walker, from, to)
    }

    // WalkUpdateLocation_QuickWalk's own calls (`walk_update_location_quick`). The defaults are a
    // world without a client: nothing is steered, so the quick walk ends at its first test and
    // none of the others is asked. A world whose creatures a client steers answers them all.

    /// : a client steers the walker (its walks are QuickWalk's).
    fn steered(&mut self) -> bool {
        false
    }
    /// the movement state (the field MoveWorld's `movement_state` reads), and a write.
    fn walker_state(&mut self) -> u32 {
        1
    }
    fn set_walker_state(&mut self, _state: u32) {}
    /// written (the walk's end clears it).
    fn set_walker_11f0(&mut self, _value: u32) {}
    /// : running.
    fn walker_runs(&mut self) -> bool {
        false
    }
    /// bit 1: the walker may move.
    fn walker_mobile(&mut self) -> bool {
        true
    }
    /// : the fraction of full speed the walk is at (CSWSObject's constructor sets 1).
    fn walker_speed(&mut self) -> f32 {
        1.0
    }
    fn walk_clock(&mut self) -> (u32, u32) {
        (0, 0)
    }
    fn set_walk_clock(&mut self, _at: (u32, u32)) {}
    /// : the milliseconds since the walk began (SubtractWorldTimes' out-parameter), and a
    /// write.
    fn walk_elapsed(&mut self) -> u32 {
        0
    }
    fn set_walk_elapsed(&mut self, _ms: u32) {}
    /// CServerExoApp::GetActiveTimer(the walker's id) -> GetWorldTime: (day, time of day).
    fn active_time(&mut self) -> (u32, u32) {
        (0, 0)
    }
    /// GetWorldTimer -> GetWorldTime.
    fn timer_time(&mut self) -> (u32, u32) {
        self.active_time()
    }
    /// GetWorldTimer's CWorldTimer::SubtractWorldTimes(a, b): (days, milliseconds), None where
    /// it refuses (`a` before `b`: -2, nothing written).
    fn timer_subtract(&mut self, _a: (u32, u32), _b: (u32, u32)) -> Option<(u32, u32)> {
        None
    }
    /// GetWorldTimer's CWorldTimer::CompareWorldTimes(a, b): 1, 0, -1 (-2 for a time of day past
    /// a day).
    fn timer_compare(&mut self, a: (u32, u32), b: (u32, u32)) -> i32 {
        match a.cmp(&b) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        }
    }
    /// The walks QuickWalk hands states 3 to 6 to: (3, a party member following its
    /// leader) and (4, 5 and 6, a creature pushed or jumping), their answers. This
    /// crate's (`follow`), unless the world answers them otherwise (the runtime calls the game's
    /// addresses, so each keeps its own mode).
    fn follow_walk(&mut self, state: u32) -> Checked<u32> {
        if state == self::state::FOLLOW { crate::follow::walk_update_location_follow(self) } else { crate::follow::walk_update_location_pushed(self) }
    }
    /// CSWSCreature::ForceMoveToPoint with a CSWSForcedAction holding the area, goal and
    /// target.
    fn force_move(&mut self, _area: u32, _goal: Vec3, _target: u32) {}
    fn drop_move_action(&mut self, _check_empty: bool) {}
    /// CSWSCreature::HasAction(kind): an action of that type in the queue.
    fn has_action(&mut self, _kind: u32) -> bool {
        false
    }
    /// : the first move to a point in the queue: its goal
    /// None for none; and the goal written.
    fn move_action_goal(&mut self) -> Option<Vec3> {
        None
    }
    fn set_move_action_goal(&mut self, _goal: Vec3) {}
    /// CSWSArea::TestSafeLocationPoint(point, the walker's request) on its area.
    fn safe_spot(&mut self, point: Vec3) -> Checked<bool> {
        let me = walker(self);
        crate::safe::test_safe_location_point(self.rooms(), self.objects(), point, &me)
    }
    /// : set, a rotation of w = 1 or -1 is taken as none (its static value is 1).
    fn follow_shortcut(&mut self) -> bool {
        true
    }

    // The client's party (CClientExoApp::GetSWParty): its entries and the
    // follow data.

    /// CSWParty::GetIndex of the walker: by its client creature's id (`ByClientCreature`,
    /// GetClientCreature +4) or by ServerToClientObjectId (`ByServerId`); None for -1.
    fn party_index(&mut self, _lookup: PartyLookup) -> Option<usize> {
        None
    }
    /// The party entry's fields the walk reads.
    fn follow_entry(&mut self, _index: usize) -> Checked<FollowEntry> {
        Err(Bad)
    }
    /// The entry's (where its creature stands) written.
    fn set_follow_position(&mut self, _index: usize, _position: Vec3) {}
    fn set_follow_point(&mut self, _index: usize, _point: Vec3, _path: u32) {}
    /// CSWParty::GetCharacter(0)'s (the leader's rate), Err for no character.
    fn leader_rate(&mut self) -> Checked<f32> {
        Err(Bad)
    }
    /// GetCharacter(0) exists and ClientToServerObjectId of its id is the walker's.
    fn walker_leads(&mut self) -> bool {
        false
    }
    /// The creature of the party's first entry (ClientToServerObjectId, then
    /// GetCreatureByGameObjectID): its position, None for none.
    fn leader_position(&mut self) -> Option<Vec3> {
        None
    }
    /// CSWPartyFollowDataArray::ProcessPoint(position, Yaw(facing, 0.5), 0.5) on the party's
    /// follow data.
    fn process_follow_point(&mut self, _position: Vec3, _facing: Vec3) {}
    /// GetClientCreature, and CSWCCreature::ResetCameraToFollow on it when there is one.
    fn reset_follow_camera(&mut self) {}
    /// CSWParty::RecaulateFollowPoint.
    fn recalculate_follow_point(&mut self) {}
    /// CSWPartyFollowDataArray::GetPathData(path)'s : the path's angle in degrees.
    fn path_data_angle(&mut self, _path: u32) -> Checked<f32> {
        Err(Bad)
    }

    // The follow walks' own calls. The
    // defaults are a world without a client: no party, and the
    // push's fields kept nowhere.

    /// : how far a push or jump has carried the walker so far, and a write.
    fn walk_covered(&mut self) -> f32 {
        0.0
    }
    fn set_walk_covered(&mut self, _covered: f32) {}
    fn set_walk_rise(&mut self, _rise: f32) {}
    /// CSWPartyFollowDataArray::ProcessPoint(position, Yaw(facing), third) on the client party's
    /// follow data (the quick walk's is `process_follow_point`, third 0.5).
    fn process_follow_point_by(&mut self, _position: Vec3, _facing: Vec3, _third: f32) {}
    /// (a debug switch, 0 unless set): then writes the walker's party
    /// index to, which Rust doesn't (it declines).
    fn follow_debug(&mut self) -> bool {
        false
    }
    /// A word of the client party's entry `index`, and a write.
    fn follow_word(&mut self, _index: usize, _offset: usize) -> Checked<u32> {
        Err(Bad)
    }
    fn set_follow_word(&mut self, _index: usize, _offset: usize, _value: u32) {}
    fn follow_mode(&mut self, _index: usize, _kind: u32, _distance: &mut f32) -> Checked<u32> {
        Err(Bad)
    }
    /// The walker's area's (the creature TestDirectLine's tests take as the walker) set
    /// to the walker's request.
    fn set_area_walker(&mut self) {}
    /// CSWSArea::TestDirectLine(from, to, &radius, height, 0, 0) == 1 on the walker's area, its
    /// request the area's walker: tsl-walkmesh's, unless the world answers it otherwise.
    fn test_direct_line(&mut self, from: Vec3, to: Vec3, radius: f32, height: f32) -> Checked<bool> {
        let me = walker(self);
        let mut objects = crate::safe::WalkerObjects { objects: self.objects(), walker: &me };
        Ok(crate::area::test_direct_line(self.rooms(), from, to, radius, height, &mut objects)? == crate::area::DirectLine::Clear)
    }
    /// CSWSArea::ComputeHeight(point, 1, 0, 0) on the walker's area, stored as a float:
    /// tsl-walkmesh's, unless the world answers it otherwise.
    fn compute_height(&mut self, point: Vec3) -> Checked<f32> {
        height(self, point)
    }
    /// (CServerExoApp, the walker's id, &from, &to): the subareas a client-moved
    /// creature crossed and UpdateSubareasOnMoveTo.
    fn follow_moved(&mut self, _from: Vec3, _to: Vec3) {}
    /// CSWParty::GetCharacter(0) (a client creature): its id (+4) and position; Err for
    /// none.
    fn leader_client(&mut self) -> Checked<(u32, Vec3)> {
        Err(Bad)
    }
    /// CSWCCreature::GetHeadTurnHorizontal of the walker's client creature (appearance.2da's
    /// float, in degrees); Err for no client creature.
    fn head_turn(&mut self) -> Checked<f32> {
        Err(Bad)
    }
    /// CSWCCreature::LookAt(target, 8.0) on the walker's client creature.
    fn look_at(&mut self, _target: u32) {}
}

/// How the quick walk finds the walker in the client's party (CSWParty::GetIndex's id).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartyLookup {
    /// CSWSCreature::GetClientCreature's +4 (the speed's look).
    ByClientCreature,
    /// CClientExoAppInternal::ServerToClientObjectId of the walker's id (the later looks).
    ByServerId,
}

/// A party entry's fields as the quick walk reads them (offsets from the entry, CSWParty +
/// 0x88 * index).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FollowEntry {
    /// : how the follower gets back (6: to its formation point, 7: to the point itself).
    pub kind: u32,
    /// : the point it heads for.
    pub heading: Vec3,
    /// : the follow point.
    pub point: Vec3,
    /// : its path data (CSWPartyFollowDataArray's index).
    pub path: u32,
    /// : its formation offset.
    pub offset: Vec3,
    /// : where the leader was.
    pub leader_at: Vec3,
}

/// What the walk's target is, as WalkUpdateLocation looks at it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// No object, or one the walk's end doesn't look at.
    Other,
    /// A trigger and its (set: the walk doesn't click it).
    Trigger { trap: bool },
    /// A door: CSWSDoor::GetIsLinked, and (0: closed).
    Door { linked: bool, open: u8 },
    /// A creature (only the quick walk looks at it): where it stands.
    Creature { position: Vec3 },
}

/// SetAnimation's argument at the walk's end (ANIMATION_READY).
pub const READY: u32 = 0x2710;

/// The walker as the area's tests read its CPathfindInformation.
fn walker<W: WalkWorld + ?Sized>(world: &W) -> Walker {
    Walker {
        id: world.info(field::CREATURE),
        ignore: [world.info(field::IGNORE), world.info(field::IGNORE + 4)],
        radius: f32::from_bits(world.info(field::RADIUS)),
        personal_space: f32::from_bits(world.info(field::PERSONAL_SPACE)),
        height: f32::from_bits(world.info(field::HEIGHT)),
        skip_creatures: world.info(field::SKIP_CREATURES) != 0,
        object: world.info(field::OBJECT),
    }
}

fn info_f<W: WalkWorld + ?Sized>(world: &W, offset: usize) -> f32 {
    f32::from_bits(world.info(offset))
}

/// CSWSArea::ComputeHeight(point, 1, 0, 0), stored as a float.
fn height<W: WalkWorld + ?Sized>(world: &W, point: Vec3) -> Checked<f32> {
    Ok(compute_height(world.rooms(), point, true, None)?.0)
}

// --- : a step's test --------------------------------------------------------------------

/// answer: whether the step is clear, and when it isn't, where the report says
/// to stop and the creature in the way (OBJECT_INVALID: none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub clear: bool,
    pub stop: Vec3,
    pub creature: u32,
}

/// on the walker: whether a step is clear of
/// doors and placeables (NoNonWalkPolysDetailed between the lower end less 0.1 and the higher
/// end plus the walker's height plus 0.1, passing over its object) and creatures
/// (NoCreaturesOnLine with the report), with its target out of the request while it tests. A
/// friend in the way may step aside (BumpFriends), and if the line is then clear the step is
/// a closed door in the way (with no creature) posts its blocked event to the walker. A walker
/// in no area passes.
pub fn step_test<W: WalkWorld + ?Sized>(world: &mut W, walker_id: u32, from: Vec3, to: Vec3) -> Checked<Step> {
    if !world.in_area() {
        return Ok(Step { clear: true, stop: [0.0; 3], creature: INVALID });
    }
    let target = world.info(TARGET);
    world.set_info(TARGET, INVALID);
    let result = step_test_inner(world, walker_id, from, to);
    world.set_info(TARGET, target);
    result
}

/// What asks the area about a step before it bumps a friend or posts a door's blocked event: whether no
/// door or placeable is in the way (NoNonWalkPolysDetailed between the lower end less 0.1 and the higher end plus the
/// walker's height plus 0.1, its first out-parameter the door or placeable met), then, only when none is, whether no
/// creature is (NoCreaturesOnLine with the report, its out-parameter the creature met), and the report's stop point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepQueries {
    pub objects_clear: bool,
    /// The door or placeable NoNonWalkPolysDetailed named (None: none).
    pub door: Option<u32>,
    /// Both tests passed: the step is clear.
    pub clear: bool,
    /// The creature NoCreaturesOnLine's out-parameter named (OBJECT_INVALID: none, or the test was not run).
    pub creature: u32,
    pub stop: Vec3,
}

/// two queries for `me` (its radius, height and the ids the creature test passes over) over `objects`:
/// [`StepQueries`]. `step_test` is these, then the bump and the door's event; a walk that is not the server's (redemption
/// route along a planned path) asks the same queries.
pub fn step_queries(objects: &(impl crate::safe::AreaObjects + crate::statics::Statics), from: Vec3, to: Vec3, me: &Walker) -> Checked<StepQueries> {
    // `fcompp; test ah, 0x41; jne`: the end's height is the lower unless it is above.
    let (lo, hi) = if to[2] > from[2] { (from[2], to[2]) } else { (to[2], from[2]) };
    let lo = r(w(lo) - 0.100_000_001_490_116_12);
    let hi = r(w(me.height) + 0.100_000_001_490_116_12 + w(hi));
    let mut report = WalkHitInfo::new();
    let (objects_clear, door) = no_non_walk_polys_detailed(objects, from, to, lo, hi, me.radius, &[], Some(&mut report), false)?;
    let mut creature = INVALID;
    if objects_clear {
        let test = CreatureTest { unordered_passes: true, passes_over: false, overlap_passes: true };
        let line = no_creatures_on_line_report(objects, from, to, me, test, Some(&mut report))?;
        if let Some(out) = line.out {
            creature = out;
        }
        if line.blocker.is_none() {
            return Ok(StepQueries { objects_clear, door, clear: true, creature: INVALID, stop: [0.0; 3] });
        }
    }
    Ok(StepQueries { objects_clear, door, clear: false, creature, stop: report.stop })
}

fn step_test_inner<W: WalkWorld + ?Sized>(world: &mut W, walker_id: u32, from: Vec3, to: Vec3) -> Checked<Step> {
    let me = walker(world);
    let q = step_queries(world.objects(), from, to, &me)?;
    if q.clear {
        return Ok(Step { clear: true, stop: [0.0; 3], creature: INVALID });
    }
    let (objects_clear, door, creature_out, stop) = (q.objects_clear, q.door, q.creature, q.stop);
    let mut clear = false;
    if creature_out != INVALID {
        if world.creature(creature_out).is_some() && world.bump_friends(creature_out, to, from)? {
            let test = CreatureTest { unordered_passes: true, passes_over: false, overlap_passes: false };
            let me = walker(world);
            if no_creatures_on_line_report(world.objects(), from, to, &me, test, None)?.blocker.is_none() {
                clear = true;
            }
        }
    } else if !objects_clear
        && let Some(door) = door
        && world.door_animation(door) == Some(animation::DOOR_CLOSED)
    {
        world.post_blocked(door, walker_id);
    }
    Ok(Step { clear, stop, creature: creature_out })
}

// --- WalkUpdateLocationDistance ---------------------------------------------------------------------

/// The walk stops where the walker stands: the pause animation, the position out-parameter the
/// walker's position (read again: a path-fail script may have moved it).
fn stop<W: WalkWorld + ?Sized>(world: &mut W, position: &mut Vec3) -> bool {
    world.pause();
    *position = world.walker_position();
    true
}

/// The walk gives up: the smoothed path dropped, then `stop`.
fn give_up<W: WalkWorld + ?Sized>(world: &mut W, position: &mut Vec3) -> bool {
    world.set_info(field::SMOOTH_COUNT, 0);
    world.free_smooth();
    stop(world, position)
}

/// CSWSCreature::WalkUpdateLocationDistance(distance, position out, facing out, subareas):
/// `distance` along the smoothed path from the walker's position, the waypoints taken from the
/// walk's index, each step's ends dropped onto the walkmesh
/// and tested (`step_test`); the subareas each part crosses go to the walk's list. True when the
/// walk ended: at the path's end, when the target is in use range (or, for a stop-by-sight walk
/// in sight within the stop distance), and when a step is blocked: by an object or the target
/// itself (the path dropped), or by a creature, which is walked round where it can be (the
/// blocker's way round set to match) and else stops the walk (the player's client told). A
/// two-point walk whose goal is within 2 m behind the walker walks backwards. The out-parameters
/// are written where the engine writes them (neither for a walker in no area).
pub fn walk_update_location_distance<W: WalkWorld + ?Sized>(world: &mut W, mover: &Mover, distance: f32, position: &mut Vec3, facing: &mut Vec3) -> Checked<bool> {
    if !world.in_area() {
        return Ok(false);
    }
    let count = world.info(field::SMOOTH_COUNT) as i32;
    let mut index = world.info(WALK_INDEX) as i32;
    let mut left = distance;
    let mut at = mover.position;
    *facing = mover.facing;
    let mut done = false;
    let mut ended = index == count || count == 0;
    let target = world.info(TARGET);
    if target != INVALID
        && let Some((point, range)) = world.use_range(target)?
    {
        let d = sub(mover.position, point);
        // `fld range; fmul range; fcompp; test ah, 1; jne`: on unless range * range is below.
        if !(w(range) * w(range) < w(dot(d, d))) {
            return Ok(stop(world, position));
        }
    }
    if world.info(STOP_BY_SIGHT) != 0
        && target != INVALID
        && let Some((point, range)) = world.use_range(target)?
        && range < info_f(world, field::STOP_SHORT)
    {
        let d = sub(mover.position, point);
        let eye = [mover.position[0], mover.position[1], r(w(mover.position[2]) + 1.5)];
        let to = [point[0], point[1], r(w(point[2]) + 1.5)];
        let short = info_f(world, field::STOP_SHORT);
        if !(w(short) * w(short) < w(dot(d, d))) {
            let ignore: Vec<u32> = [mover.id, target].into_iter().filter(|&id| world.object_exists(id)).collect();
            let sight = clear_line_of_sight_whole(world.rooms(), world.objects(), eye, to, ignore, None, false)?;
            if sight.clear {
                let lo = r(w(eye[2]) - 0.009_999_999_776_482_582);
                let hi = r(w(eye[2]) + 0.009_999_999_776_482_582);
                let radius = info_f(world, field::RADIUS);
                let (clear, _) = no_non_walk_polys_detailed(world.objects(), eye, to, lo, hi, radius, &[], None, false)?;
                if clear {
                    return Ok(stop(world, position));
                }
            }
        }
    }
    while !done && index < count {
        let i = usize::try_from(index).map_err(|_| Bad)?;
        let next = [world.smooth(i)?, world.smooth(i + 1)?, 0.0];
        let mut d = sub(next, at);
        d[2] = 0.0;
        let dd = dot(d, d);
        let step = if dd < r(w(left) * w(left)) && dd != 0.0 { sqrt_f(dd) } else { left };
        let from = [at[0], at[1], height(world, at)?];
        let mut to = add(at, scale(normalize(d), step));
        to[2] = height(world, to)?;
        // `test ah, 0x41; jne` twice: both above 0 (ordered).
        if dd > 0.0 && step > 0.0 {
            let test = world.step(mover.id, from, to)?;
            if !test.clear {
                let blocked = world.info(BLOCKED).wrapping_add(1);
                world.set_info(BLOCKED, blocked);
                if blocked as i32 > 5 || (target != INVALID && test.creature == target) {
                    return Ok(give_up(world, position));
                }
                return walk_round(world, mover, position, test.creature);
            }
        }
        // `fcompp; test ah, 1; jne`: the waypoint is reached when it is nearer than what is left
        // (or unordered).
        if !(dd >= r(w(left) * w(left))) {
            world.subareas_crossed(at, next);
            left = r(w(left) - w(crate::geometry::length(d)));
            at = next;
            at[2] = height(world, at)?;
            index += 2;
            world.set_info(WALK_INDEX, index as u32);
            if index == count {
                // `test ah, 0x44; jnp`: a zero length keeps the facing.
                if dot(d, d) != 0.0 {
                    *facing = normalize(d);
                }
                done = true;
                ended = true;
            }
        } else {
            // What is left ends before the waypoint.
            if dd != 0.0 {
                let to = add(at, scale(normalize(d), left));
                world.subareas_crossed(at, to);
                *facing = normalize(d);
                at = to;
                at[2] = height(world, at)?;
            }
            done = true;
            ended = false;
        }
    }
    if count == 4 {
        let next = [world.smooth(2)?, world.smooth(3)?, 0.0];
        let mut d = sub(next, mover.position);
        d[2] = 0.0;
        // on the animation's low word; `test ah, 0x41; jp`: within 2 m (at or below 4).
        if matches!(mover.animation & 0xffff, 0x2712 | 0x276d | 0x2795) && dot(d, d) <= 4.0 {
            let ahead = r(w(mover.facing[0]) * w(facing[0]) + w(facing[1]) * w(mover.facing[1]));
            if w(ahead) < -0.707_000_017_166_137_7 {
                *facing = [-facing[0], -facing[1], 0.0];
                if mover.animation != animation::WALK_BACKWARDS {
                    world.set_animation(animation::WALK_BACKWARDS);
                }
            }
        }
    }
    if world.in_area() {
        at[2] = height(world, at)?;
    }
    *position = at;
    Ok(ended)
}

/// The creature in the way: walked round (CAvoidCreature), unless it is the one last walked
/// round and hasn't moved, or isn't a creature at all.
fn walk_round<W: WalkWorld + ?Sized>(world: &mut W, mover: &Mover, position: &mut Vec3, blocker: u32) -> Checked<bool> {
    let Some((blocker_at, blocker_facing)) = world.creature(blocker) else {
        return Ok(stop(world, position));
    };
    if blocker == world.info(AVOIDED) {
        let avoided_at = [AVOIDED_AT, AVOIDED_AT + 4, AVOIDED_AT + 8].map(|o| info_f(world, o));
        let moved = sub(avoided_at, blocker_at);
        // `fcomp; test ah, 0x41; jne`: still in the way unless it moved more than the slack.
        if !(w(dot(moved, moved)) > 9.999_999_747_378_752e-6) {
            return Ok(stop(world, position));
        }
    }
    *position = world.walker_position();
    let way_round = world.info(WAY_ROUND);
    let (code, way_after) = world.plot_path_around(way_round, blocker)?;
    if code == 0 {
        world.set_info(AVOIDED, INVALID);
        for o in [AVOIDED_AT, AVOIDED_AT + 4, AVOIDED_AT + 8] {
            world.set_info(o, 0);
        }
        stop(world, position);
        if mover.id == world.player_creature() {
            world.combat_message();
        }
        return Ok(true);
    }
    if world.info(WAY_ROUND) != way_after {
        world.set_info(WAY_ROUND, way_after);
    }
    // The blocker goes round the other way when it faces the walker's way, the same way when it
    // faces it (`test ah, 5; jp`: at or above 0, or unordered, is the first).
    let mine = world.info(WAY_ROUND);
    if !(dot(mover.facing, blocker_facing) < 0.0) {
        world.set_way_round(blocker, u32::from(mine == 0));
    } else {
        world.set_way_round(blocker, mine);
    }
    if code == -2 {
        world.pause();
        return Ok(true);
    }
    Ok(false)
}

// --- WalkUpdateLocation ---------------------------------------------------------------------------

/// on the walker: `path_remaining` from where it stands along its smoothed path.
pub fn remaining<W: WalkWorld + ?Sized>(world: &mut W) -> Checked<f32> {
    let count = world.info(field::SMOOTH_COUNT) as i32;
    let index = world.info(WALK_INDEX) as i32;
    let position = world.walker_position();
    let mut total = 0.0f32;
    let mut i = index;
    while i < count {
        let at = usize::try_from(i).map_err(|_| Bad)?;
        let here = [world.smooth(at)?, world.smooth(at + 1)?, 0.0];
        let from = if i == index { position } else { [world.smooth(at.checked_sub(2).ok_or(Bad)?)?, world.smooth(at - 1)?, 0.0] };
        total = r(w(crate::geometry::length(sub(here, from))) + w(total));
        i += 2;
    }
    Ok(total)
}

/// CSWSCreature::WalkUpdateLocation: the walker's walk for this AI update. 1 while it
/// walks on, 2 when it is done.
///
/// The distance is the time since the last update at the walking or running speed (by
/// its animation; any other animation reads an unset speed: declined), eased in from (the
/// fraction of full speed, up by a second's worth a second) and out over the last half second of
/// the path; keeps the new fraction. The walk along the path (`walk_update_location_distance`)
/// is done again shortened when it climbs or drops more than a millimetre, from the same walk
/// index, its subareas added to the same list. Then the walker moves there: GUI panels closed
/// the subareas entered and left, the position, the facing (level, normalized), the client's
/// party follow point. A target trigger (not a trap) or linked door in use range is clicked
/// (done), unless the door is closed: its blocked event, and the walk goes on. A walk at its end
/// resets the request and stands ready.
pub fn walk_update_location<W: WalkWorld + ?Sized>(world: &mut W, elapsed: u32, speed: f32) -> Checked<u32> {
    if elapsed == 0 {
        return Ok(1);
    }
    let mover = world.mover();
    let rate = match mover.animation {
        animation::WALK | animation::WALK_BACKWARDS => world.walk_speed(),
        animation::RUN => world.run_speed(),
        _ => return Err(Bad),
    };
    // `fild qword`: the milliseconds exactly.
    let e = f64::from(elapsed);
    let mut end = 1.0f32;
    let left = remaining(world)?;
    let ease = r(w(rate) * 1000.0 / 2_000_000.0);
    // `fcompp; test ah, 1; jne`: eased out when the path left is within the ease (ordered).
    if ease >= left {
        // `fcomp; test ah, 1; jne`: the unstored ratio below 0.01 (or unordered) gives 0.1.
        end = if !(w(left) / w(ease) >= 0.009_999_999_776_482_582) { 0.1 } else { sqrt_f(r(w(left) / w(ease))) };
        end = r(w(end) - e / 1000.0);
    }
    // `fcomp 1.0; test ah, 0x41; jp`: eased in from a fraction at or below 1 (ordered).
    if speed <= 1.0 {
        let ramp = e / 1000.0 + w(speed);
        // `fcompp; test ah, 1; jne`: the ramp unless the end is below it (or unordered).
        if w(end) >= ramp {
            end = r(ramp);
        }
    }
    if w(end) <= 0.100_000_001_490_116_12 {
        end = 0.1;
    }
    let mut distance = r(e * w(rate) * (w(speed) + w(end)) / 2.0 / 1_000_000.0);
    world.set_speed(end);
    if world.fast_walk() {
        distance = r(w(distance) * 15.0);
    }
    let mut position = [0.0f32; 3];
    let mut facing = [0.0f32; 3];
    world.walk_begins();
    let outcome = walk_update_location_rest(world, distance, &mut position, &mut facing);
    world.walk_ends();
    outcome
}

/// WalkUpdateLocation from its first walk along the path, while the walk's list exists.
fn walk_update_location_rest<W: WalkWorld + ?Sized>(world: &mut W, distance: f32, position: &mut Vec3, facing: &mut Vec3) -> Checked<u32> {
    let saved = world.info(WALK_INDEX);
    let mover = world.mover();
    let mut ended = world.walk_distance(&mover, distance, position, facing)?;
    let z = world.walker_position()[2];
    // `fsub; fcomp -0.001; test ah, 0x41; jnp`, then `fcomp 0.001; test ah, 1; jne`, on the
    // unstored difference.
    let climb = w(position[2]) - w(z);
    if climb <= -0.001_000_000_047_497_451_3 || climb >= 0.001_000_000_047_497_451_3 {
        let along = normalize([distance, 0.0, r(climb)]);
        let distance = r(w(distance) * w(along[0]));
        world.set_info(WALK_INDEX, saved);
        let mover = world.mover();
        ended = world.walk_distance(&mover, distance, position, facing)?;
    }
    world.close_gui_panels();
    world.update_subareas(*position);
    world.set_position(*position);
    facing[2] = 0.0;
    *facing = normalize(*facing);
    world.set_orientation(*facing);
    world.party_follow(*position, *facing);
    let walker = world.mover().id;
    let target = world.info(TARGET);
    match world.target(target) {
        Target::Trigger { trap: false } if world.in_use_range(target)? => {
            world.post_clicked(walker, target);
            world.set_animation(READY);
            return Ok(2);
        }
        Target::Door { linked: true, open } if world.in_use_range(target)? => {
            if open == 0 {
                world.post_blocked(target, walker);
                return Ok(1);
            }
            world.post_clicked(walker, target);
            world.set_animation(READY);
            return Ok(2);
        }
        _ => {}
    }
    if ended {
        world.reset_at_end_of_path();
        world.set_animation(READY);
        return Ok(2);
    }
    Ok(1)
}

// --- WalkUpdateLocation_QuickWalk -----------------------------------------------------------------

pub const WALKING: u32 = 1;
pub const DONE: u32 = 2;

/// Movement states the quick walk looks at: stopped (1), a move queued (2), the
/// party's follow walks (3; 4, 5 and 6), waiting (7); -1 is written when the follower's goal
/// moved (the move starts again).
pub mod state {
    pub const STOPPED: u32 = 1;
    pub const QUEUED: u32 = 2;
    pub const FOLLOW: u32 = 3;
    pub const FOLLOW_NEAR: [u32; 3] = [4, 5, 6];
    pub const WAITING: u32 = 7;
    pub const MOVED: u32 = u32::MAX;
}

/// The actions HasAction looks for: a move to a point (1) and following the leader (0x3d).
pub const ACTION_MOVE: u32 = 1;
pub const ACTION_FOLLOW: u32 = 0x3d;
/// The feat whose holder walks at its own pace when stealthed.
pub const FEAT_OWN_PACE: u32 = 0xc5;
pub mod quick_field {
    pub const DEADLINE_SET: usize = 0x26c;
    pub const DEADLINE: usize = 0x270;
    pub const TARGET_AT: usize = 0x248;
}

/// : the fraction of full speed the walk eases to. 1, or near the
/// path's end the square root of the
/// share left (0.1 below a hundredth) less the seconds elapsed; from a fraction at or below 1
/// at most a second's worth a second more; at least 0.1. `elapsed` is taken as the
/// signed int `fild dword` loads.
pub fn quick_ease<W: WalkWorld + ?Sized>(world: &mut W, speed: f32, elapsed: u32) -> Checked<f32> {
    let left = remaining(world)?;
    let held = world.walker_speed();
    Ok(ease_from(left, speed, elapsed, held))
}

pub fn ease_from(left: f32, speed: f32, elapsed: u32, held: f32) -> f32 {
    // `fmul dword 1000.0; fdiv qword 2e6; fstp`.
    let ease = r(w(speed) * 1000.0 / 2_000_000.0);
    let seconds = f64::from(elapsed as i32) / 1000.0;
    let mut end = 1.0f32;
    // `fld left; fld ease; fcompp; test ah, 1; jne`: eased when ease is at or above left.
    if w(ease) >= w(left) {
        // `fdiv; fcomp 0.01; test ah, 1; jne`: below a hundredth (or unordered) gives 0.1.
        end = if !(w(left) / w(ease) >= 0.009_999_999_776_482_582) { 0.1 } else { sqrt_f(r(w(left) / w(ease))) };
        end = r(w(end) - seconds);
    }
    // `fcomp 1.0; test ah, 0x41; jp`: at or below 1 (ordered).
    if w(held) <= 1.0 {
        let ramp = seconds + w(held);
        // `fld end; fcompp; test ah, 1; jne`: the ramp unless the end is below it (or NaN).
        if w(end) >= ramp {
            end = r(ramp);
        }
    }
    // `fcomp 0.1; test ah, 0x41; jp`: at or below 0.1 (ordered) is 0.1.
    if w(end) <= 0.100_000_001_490_116_12 {
        end = 0.1;
    }
    end
}

/// DegToRad, `degrees * 0.01745329238474369` stored, and Quaternion::Quaternion((0, 0
/// 1), radians): the identity for 0; else (w, x, y, z) = (cos h, s * 0, s * 0, s * 1)
/// with h the half angle stored as a float and s = sin h stored (vectorComponentMult keeps a
/// negative s's -0).
pub fn z_rotation(degrees: f32) -> [f32; 4] {
    let radians = r(w(degrees) * 0.017_453_292_384_743_69);
    // `fcomp 0.0; test ah, 0x44; jp`: exactly 0 (NaN isn't).
    if radians == 0.0 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let half = r(w(radians) / 2.0);
    let c = r(w(half).cos());
    let s = r(w(half).sin());
    let axis = scale([0.0, 0.0, 1.0], s);
    [c, axis[0], axis[1], axis[2]]
}

/// The follower's way back, as the quick walk works it out after RecaulateFollowPoint: the
/// formation offset turned by the path's angle (unless the shortcut takes a rotation of w = 1 or
/// -1 as none) and added to the follow point (`operator*`, `b + a`); its height is the caller's.
pub fn follow_point(entry: &FollowEntry, degrees: f32, shortcut: bool) -> Vec3 {
    let q = z_rotation(degrees);
    // `fcomp 1.0; test ah, 0x44; jnp` and `fcomp -1.0; test ah, 0x44; jp`.
    let turned = if shortcut && (q[0] == 1.0 || q[0] == -1.0) { entry.offset } else { crate::move_to_point::rotate(q, entry.offset) };
    add(entry.point, turned)
}

/// The quick walk's own return: the walk's list freed first.
fn quick_done<W: WalkWorld + ?Sized>(world: &mut W, answer: u32) -> Checked<u32> {
    world.walk_ends();
    Ok(answer)
}

/// CSWSCreature::WalkUpdateLocation_QuickWalk(restart): the walk of a creature a
/// client steers, every AI update while it moves. 1 while it walks on, 2 when it is done.
pub fn walk_update_location_quick<W: WalkWorld + ?Sized>(world: &mut W, restart: u32) -> Checked<u32> {
    if !world.steered() || world.walker_state() == state::STOPPED || world.dead() != 0 {
        return Ok(DONE);
    }
    if world.party_member() && world.current_hit_points() <= 0 {
        return Ok(DONE);
    }
    let now = world.active_time();
    let began = world.walk_clock();
    if let Some((_, ms)) = world.timer_subtract(now, began) {
        world.set_walk_elapsed(ms);
    }
    if restart != 0 {
        world.set_walk_elapsed(0);
        world.set_walk_clock(now);
    }
    let moving = world.walker_state();
    if moving == state::FOLLOW || state::FOLLOW_NEAR.contains(&moving) {
        let answer = world.follow_walk(moving)?;
        world.set_walk_clock(now);
        return Ok(answer);
    }
    if moving == state::WAITING {
        world.set_walk_clock(now);
        return Ok(WALKING);
    }
    if world.info(quick_field::DEADLINE_SET) != 0 {
        let at = world.timer_time();
        let deadline = (world.info(quick_field::DEADLINE), world.info(quick_field::DEADLINE + 4));
        if world.timer_compare(at, deadline) >= 0 {
            let goal = [field::GOAL, field::GOAL + 4, field::GOAL + 8].map(|o| info_f(world, o));
            let area = world.info(field::GOAL_AREA);
            let target = world.info(TARGET);
            world.set_walker_state(state::STOPPED);
            world.force_move(area, goal, target);
            world.drop_move_action(false);
            world.pause();
            for o in [quick_field::DEADLINE_SET, quick_field::DEADLINE, quick_field::DEADLINE + 4] {
                world.set_info(o, 0);
            }
            return Ok(DONE);
        }
    }
    let elapsed = world.walk_elapsed();
    if elapsed == 0 {
        return Ok(WALKING);
    }
    world.set_walk_clock(now);
    let mut speed;
    if !world.stealthed() || world.has_feat(FEAT_OWN_PACE) {
        if !world.walker_runs() {
            if world.walker_mobile() {
                world.set_animation(animation::WALK);
            }
            speed = world.walk_speed();
        } else {
            if world.walker_mobile() {
                world.set_animation(animation::RUN);
            }
            speed = world.run_speed();
        }
    } else {
        speed = world.walk_speed();
    }
    // `fcomp 0.0; test ah, 0x44; jp`: exactly 0 waits.
    if speed == 0.0 {
        return Ok(WALKING);
    }
    if world.party_member()
        && world.has_action(ACTION_FOLLOW)
        && let Some(index) = world.party_index(PartyLookup::ByClientCreature)
    {
        let entry = world.follow_entry(index)?;
        // Vector::operator-= (the point it heads for less the follow point), the squares'
        // sum `z + (y + x)` stored.
        let moved = dot_inline_v(sub(entry.heading, entry.point));
        // `fcomp 0.001; test ah, 1; jne`: moved at least a millimetre's square (ordered).
        if w(moved) >= 0.001_000_000_047_497_451_3 {
            let rate = world.leader_rate()?;
            let run = world.run_speed();
            // `fld rate; fmul 1000.0; fcompp; test ah, 5; jp`: the leader's rate unless it is
            // below the running speed (ordered).
            speed = if w(rate) * 1000.0 < w(run) { world.run_speed() } else { r(w(world.leader_rate()?) * 1000.0) };
        }
        // `fcomp; test ah, 0x41; jp` against 1, then 225: at or below each (ordered).
        let factor = if w(moved) <= 1.0 {
            0.899_999_976_158_142_1
        } else if w(moved) <= 225.0 {
            1.200_000_047_683_715_8
        } else {
            1.5
        };
        speed = r(w(speed) * factor);
    }
    let ease = quick_ease(world, speed, elapsed)?;
    // `fild qword elapsed; fmul speed; fld; fadd ease; fmulp; fdiv 2.0; fdiv 1e6`.
    let mut distance = r(f64::from(elapsed) * w(speed) * (w(world.walker_speed()) + w(ease)) / 2.0 / 1_000_000.0);
    if world.fast_walk() {
        distance = r(w(distance) * 15.0);
    }
    world.set_speed(ease);
    let mut position = [0.0f32; 3];
    let mut facing = [0.0f32; 3];
    world.walk_begins();
    match quick_walk_rest(world, distance, &mut position, &mut facing) {
        Ok(answer) => quick_done(world, answer),
        Err(e) => {
            world.walk_ends();
            Err(e)
        }
    }
}

/// `z * z + (y * y + x * x)` stored, the sums the quick walk writes inline.
fn dot_inline_v(v: Vec3) -> f32 {
    crate::geometry::dot_inline(v, v)
}

/// The quick walk from its first walk along the path, while the walk's list exists.
fn quick_walk_rest<W: WalkWorld + ?Sized>(world: &mut W, distance: f32, position: &mut Vec3, facing: &mut Vec3) -> Checked<u32> {
    let saved = world.info(WALK_INDEX);
    let mover = world.mover();
    let mut ended = world.walk_distance(&mover, distance, position, facing)?;
    let z = world.walker_position()[2];
    // `fsub; fcomp -0.001; test ah, 0x41; jnp`, then `fcomp 0.001; test ah, 1; jne`, on the
    // unstored difference.
    let climb = w(position[2]) - w(z);
    if climb <= -0.001_000_000_047_497_451_3 || climb >= 0.001_000_000_047_497_451_3 {
        let along = normalize([distance, 0.0, r(climb)]);
        let distance = r(w(distance) * w(along[0]));
        world.set_info(WALK_INDEX, saved);
        let mover = world.mover();
        ended = world.walk_distance(&mover, distance, position, facing)?;
    }
    world.close_gui_panels();
    world.update_subareas(*position);
    world.set_position(*position);
    let party = world.party_member();
    if party && let Some(index) = world.party_index(PartyLookup::ByServerId) {
        world.set_follow_position(index, *position);
    }
    facing[2] = 0.0;
    *facing = normalize(*facing);
    world.set_orientation(*facing);
    if party && world.walker_leads() {
        world.process_follow_point(*position, *facing);
        world.reset_follow_camera();
    }
    if party && let Some(index) = world.party_index(PartyLookup::ByServerId) {
        let entry = world.follow_entry(index)?;
        let leader = world.leader_position();
        let behind = leader.map_or([0.0; 3], |at| sub(at, entry.leader_at));
        if leader.is_some() && world.has_action(ACTION_FOLLOW) && !ended {
            // `fcomp 49.0; test ah, 1; jne`: 7 m or more behind (ordered).
            if w(dot_inline_v(behind)) >= 49.0 {
                return follow_back(world, index);
            }
        }
        if world.has_action(ACTION_MOVE) && !ended {
            let goal = world.move_action_goal().unwrap_or([0.0; 3]);
            world.set_walker_state(state::MOVED);
            set_info_v(world, quick_field::TARGET_AT, goal);
        }
    }
    let target = world.info(TARGET);
    match world.target(target) {
        Target::Trigger { trap: false } if world.in_use_range(target)? => {
            let walker = world.mover().id;
            world.post_clicked(walker, target);
            world.set_animation(READY);
            return Ok(DONE);
        }
        Target::Door { linked: true, open } if world.in_use_range(target)? => {
            let walker = world.mover().id;
            if open != 0 {
                world.post_clicked(walker, target);
                world.set_animation(READY);
                return Ok(DONE);
            }
            world.post_blocked(target, walker);
            world.set_animation(READY);
            return Ok(WALKING);
        }
        Target::Creature { position: at } => {
            let was = [quick_field::TARGET_AT, quick_field::TARGET_AT + 4, quick_field::TARGET_AT + 8].map(|o| info_f(world, o));
            // `fcomp 4.0; test ah, 1; jne`: moved 2 m or more (ordered).
            if w(dot_inline_v(sub(at, was))) >= 4.0 {
                world.set_walker_state(state::MOVED);
                set_info_v(world, quick_field::TARGET_AT, at);
                return Ok(WALKING);
            }
        }
        _ => {}
    }
    if ended && world.walker_state() != state::QUEUED {
        world.reset_at_end_of_path();
        world.set_walker_state(state::STOPPED);
        world.set_walker_11f0(0);
        world.drop_move_action(true);
        world.pause();
        return Ok(DONE);
    }
    Ok(WALKING)
}

fn follow_back<W: WalkWorld + ?Sized>(world: &mut W, index: usize) -> Checked<u32> {
    world.recalculate_follow_point();
    let entry = world.follow_entry(index)?;
    let degrees = world.path_data_angle(entry.path)?;
    world.set_follow_point(index, entry.point, entry.path);
    let shortcut = world.follow_shortcut();
    let mut back = follow_point(&entry, degrees, shortcut);
    if !world.in_area() {
        return Err(Bad);
    }
    back[2] = height(world, back)?;
    let mut found = None;
    if entry.kind == 6 && world.safe_spot(back)? {
        found = Some(back);
    } else if entry.kind == 7 && world.safe_spot(entry.point)? {
        found = Some(entry.point);
    }
    if let Some(spot) = found {
        world.set_walker_state(state::MOVED);
        set_info_v(world, quick_field::TARGET_AT, spot);
        if world.move_action_goal().is_some() {
            world.set_move_action_goal(spot);
        }
    }
    Ok(WALKING)
}

fn set_info_v<W: WalkWorld + ?Sized>(world: &mut W, offset: usize, v: Vec3) {
    for (k, c) in v.into_iter().enumerate() {
        world.set_info(offset + 4 * k, c.to_bits());
    }
}


#[cfg(test)]
mod quick_tests {
    //! The quick walk's branches over a scripted world: each test sets up what the engine's
    //! calls answer and checks the calls the walk makes, in order, and its answer.
    use super::*;
    use crate::move_to_point::tests::Empty;
    use crate::pathfind::{Blocker, PathPoint};
    use crate::set_animation::AnimationWorld;

    struct Quick {
        info: Vec<u32>,
        smooth: Vec<f32>,
        position: Vec3,
        steered: bool,
        state: u32,
        dead: u32,
        party: bool,
        hit_points: i16,
        now: (u32, u32),
        clock: (u32, u32),
        elapsed: u32,
        speed: f32,
        walk: f32,
        run: f32,
        runs: bool,
        mobile: bool,
        stealthed: bool,
        own_pace: bool,
        actions: Vec<u32>,
        index: Option<usize>,
        entry: FollowEntry,
        /// The entry after RecaulateFollowPoint.
        recalculated: Option<FollowEntry>,
        rate: f32,
        leads: bool,
        leader: Option<Vec3>,
        angle: f32,
        safe: Vec<bool>,
        target: Target,
        in_use_range: bool,
        goal: Option<Vec3>,
        /// What each walk along the path answers: (position, facing, ended).
        walks: Vec<(Vec3, Vec3, bool)>,
        follow_answer: u32,
        calls: Vec<String>,
        /// The walker's animation, as SetAnimation leaves it.
        held: u32,
        /// The animation each walk along the path was handed.
        walked_with: Vec<u32>,
    }

    impl Quick {
        fn new() -> Quick {
            let mut info = vec![0u32; 0x278 / 4];
            info[TARGET / 4] = INVALID;
            info[field::SMOOTH_COUNT / 4] = 4;
            Quick {
                info,
                // A path along x, far longer than a frame's walk.
                smooth: vec![0.0, 0.0, 100.0, 0.0],
                position: [0.0; 3],
                steered: true,
                state: 0,
                dead: 0,
                party: false,
                hit_points: 10,
                now: (3, 5000),
                clock: (3, 4900),
                elapsed: 0,
                speed: 1.0,
                walk: 1750.0,
                run: 5400.0,
                runs: false,
                mobile: true,
                stealthed: false,
                own_pace: false,
                actions: vec![ACTION_MOVE],
                index: None,
                entry: FollowEntry::default(),
                recalculated: None,
                rate: 6.0,
                leads: false,
                leader: None,
                angle: 0.0,
                safe: Vec::new(),
                target: Target::Other,
                in_use_range: false,
                goal: Some([7.0, 8.0, 9.0]),
                walks: vec![([0.1, 0.0, 0.0], [1.0, 0.0, 0.0], false)],
                follow_answer: 1,
                calls: Vec::new(),
                held: animation::WALK,
                walked_with: Vec::new(),
            }
        }

        fn note(&mut self, s: impl Into<String>) {
            self.calls.push(s.into());
        }

        fn has(&self, s: &str) -> bool {
            self.calls.iter().any(|c| c == s)
        }
    }

    impl PathWorld for Quick {
        type Rooms = Empty;
        type Objects = Empty;
        fn rooms(&self) -> &Empty {
            &Empty
        }
        fn objects(&self) -> &Empty {
            &Empty
        }
        fn surface_walk(&self, _: u32) -> Option<i32> {
            Some(1)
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
        fn blocker(&mut self, _: u32) -> Blocker {
            Blocker::None
        }
        fn creature_radius(&self, _: u32) -> Option<(f32, Vec3)> {
            None
        }
        fn creature_78(&self, _: u32) -> Option<u32> {
            None
        }
        fn area_id(&self) -> Option<u32> {
            Some(0x100)
        }
    }

    impl AnimationWorld for Quick {
        fn dead(&mut self) -> u32 {
            self.dead
        }
        fn party_member(&mut self) -> bool {
            self.party
        }
        fn current_hit_points(&mut self) -> i16 {
            self.hit_points
        }
        fn max_hit_points(&mut self) -> i16 {
            10
        }
        fn ambient_state(&mut self) -> u8 {
            0
        }
        fn in_combat(&mut self) -> bool {
            false
        }
        fn injured_anim_disabled(&mut self) -> bool {
            true
        }
        fn shows_injured_gait(&mut self) -> bool {
            false
        }
        fn stealthed(&mut self) -> bool {
            self.stealthed
        }
        fn has_feat(&mut self, feat: u32) -> bool {
            feat == FEAT_OWN_PACE && self.own_pace
        }
    }

    impl WalkWorld for Quick {
        fn in_area(&mut self) -> bool {
            true
        }
        fn walker_position(&mut self) -> Vec3 {
            self.position
        }
        fn mover(&mut self) -> Mover {
            Mover { id: 0x42, position: self.position, facing: [1.0, 0.0, 0.0], animation: self.held }
        }
        fn info(&self, offset: usize) -> u32 {
            self.info[offset / 4]
        }
        fn set_info(&mut self, offset: usize, value: u32) {
            self.info[offset / 4] = value;
        }
        fn smooth(&mut self, index: usize) -> Checked<f32> {
            self.smooth.get(index).copied().ok_or(Bad)
        }
        fn free_smooth(&mut self) {}
        fn use_range(&mut self, _: u32) -> Checked<Option<(Vec3, f32)>> {
            Ok(None)
        }
        fn object_exists(&self, _: u32) -> bool {
            false
        }
        fn creature(&mut self, _: u32) -> Option<(Vec3, Vec3)> {
            None
        }
        fn bump_friends(&mut self, _: u32, _: Vec3, _: Vec3) -> Checked<bool> {
            Ok(false)
        }
        fn door_animation(&mut self, _: u32) -> Option<u32> {
            None
        }
        fn post_blocked(&mut self, door: u32, walker: u32) {
            self.note(format!("blocked {door:#x} {walker:#x}"));
        }
        fn plot_path_around(&mut self, _: u32, _: u32) -> Checked<(i32, u32)> {
            Err(Bad)
        }
        fn set_way_round(&mut self, _: u32, _: u32) {}
        fn pause(&mut self) {
            self.note("pause");
        }
        fn set_animation(&mut self, animation: u32) {
            self.note(format!("animation {animation:#x}"));
            self.held = animation;
        }
        fn player_creature(&mut self) -> u32 {
            INVALID
        }
        fn combat_message(&mut self) {}
        fn subareas_crossed(&mut self, _: Vec3, _: Vec3) {}
        fn walk_speed(&mut self) -> f32 {
            self.note("walk speed");
            self.walk
        }
        fn run_speed(&mut self) -> f32 {
            self.note("run speed");
            self.run
        }
        fn set_speed(&mut self, speed: f32) {
            self.note(format!("{:#x}", speed.to_bits()));
        }
        fn fast_walk(&self) -> bool {
            false
        }
        fn walk_begins(&mut self) {
            self.note("list");
        }
        fn walk_ends(&mut self) {
            self.note("free");
        }
        fn close_gui_panels(&mut self) {
            self.note("close gui");
        }
        fn update_subareas(&mut self, _: Vec3) {
            self.note("subareas");
        }
        fn set_position(&mut self, position: Vec3) {
            self.note(format!("position {position:?}"));
        }
        fn set_orientation(&mut self, facing: Vec3) {
            self.note(format!("facing {facing:?}"));
        }
        fn party_follow(&mut self, _: Vec3, _: Vec3) {
            self.note("WalkUpdateLocation's follow point");
        }
        fn target(&mut self, _: u32) -> Target {
            self.target
        }
        fn in_use_range(&mut self, _: u32) -> Checked<bool> {
            Ok(self.in_use_range)
        }
        fn post_clicked(&mut self, walker: u32, target: u32) {
            self.note(format!("clicked {walker:#x} {target:#x}"));
        }
        fn reset_at_end_of_path(&mut self) {
            self.note("reset at end");
        }
        fn walk_distance(&mut self, mover: &Mover, distance: f32, position: &mut Vec3, facing: &mut Vec3) -> Checked<bool> {
            self.note(format!("walk {:#x}", distance.to_bits()));
            self.walked_with.push(mover.animation);
            let (p, f, ended) = if self.walks.is_empty() { return Err(Bad) } else { self.walks.remove(0) };
            *position = p;
            *facing = f;
            Ok(ended)
        }

        fn steered(&mut self) -> bool {
            self.steered
        }
        fn walker_state(&mut self) -> u32 {
            self.state
        }
        fn set_walker_state(&mut self, state: u32) {
            self.note(format!("state {}", state as i32));
            self.state = state;
        }
        fn set_walker_11f0(&mut self, value: u32) {
            self.note(format!("{value}"));
        }
        fn walker_runs(&mut self) -> bool {
            self.runs
        }
        fn walker_mobile(&mut self) -> bool {
            self.mobile
        }
        fn walker_speed(&mut self) -> f32 {
            self.speed
        }
        fn walk_clock(&mut self) -> (u32, u32) {
            self.clock
        }
        fn set_walk_clock(&mut self, at: (u32, u32)) {
            self.clock = at;
        }
        fn walk_elapsed(&mut self) -> u32 {
            self.elapsed
        }
        fn set_walk_elapsed(&mut self, ms: u32) {
            self.elapsed = ms;
        }
        fn active_time(&mut self) -> (u32, u32) {
            self.now
        }
        fn timer_subtract(&mut self, a: (u32, u32), b: (u32, u32)) -> Option<(u32, u32)> {
            (a >= b && a.0 == b.0).then(|| (0, a.1 - b.1))
        }
        fn follow_walk(&mut self, state: u32) -> Checked<u32> {
            self.note(format!("follow walk {state}"));
            Ok(self.follow_answer)
        }
        fn force_move(&mut self, area: u32, goal: Vec3, target: u32) {
            self.note(format!("force {area:#x} {goal:?} {target:#x}"));
        }
        fn drop_move_action(&mut self, check_empty: bool) {
            self.note(format!("drop head {check_empty}"));
        }
        fn has_action(&mut self, kind: u32) -> bool {
            self.actions.contains(&kind)
        }
        fn move_action_goal(&mut self) -> Option<Vec3> {
            self.goal
        }
        fn set_move_action_goal(&mut self, goal: Vec3) {
            self.note(format!("move goal {goal:?}"));
        }
        fn safe_spot(&mut self, point: Vec3) -> Checked<bool> {
            self.note(format!("safe? {point:?}"));
            Ok(if self.safe.is_empty() { false } else { self.safe.remove(0) })
        }
        fn party_index(&mut self, _: PartyLookup) -> Option<usize> {
            self.index
        }
        fn follow_entry(&mut self, _: usize) -> Checked<FollowEntry> {
            Ok(self.entry)
        }
        fn set_follow_position(&mut self, index: usize, position: Vec3) {
            self.note(format!("entry {index} at {position:?}"));
        }
        fn set_follow_point(&mut self, index: usize, point: Vec3, path: u32) {
            self.note(format!("entry {index} heads {point:?} path {path}"));
        }
        fn leader_rate(&mut self) -> Checked<f32> {
            Ok(self.rate)
        }
        fn walker_leads(&mut self) -> bool {
            self.leads
        }
        fn leader_position(&mut self) -> Option<Vec3> {
            self.leader
        }
        fn process_follow_point(&mut self, _: Vec3, _: Vec3) {
            self.note("process point");
        }
        fn reset_follow_camera(&mut self) {
            self.note("camera");
        }
        fn recalculate_follow_point(&mut self) {
            self.note("recalculate");
            if let Some(e) = self.recalculated {
                self.entry = e;
            }
        }
        fn path_data_angle(&mut self, _: u32) -> Checked<f32> {
            Ok(self.angle)
        }
    }

    #[test]
    fn a_creature_no_client_steers_a_stopped_or_dead_one_is_done_at_once() {
        for setup in [
            (|q: &mut Quick| q.steered = false) as fn(&mut Quick),
            |q| q.state = state::STOPPED,
            |q| q.dead = 1,
            |q| {
                q.party = true;
                q.hit_points = 0;
            },
        ] {
            let mut q = Quick::new();
            setup(&mut q);
            assert_eq!(walk_update_location_quick(&mut q, 0), Ok(DONE));
            assert!(q.calls.is_empty(), "{:?}", q.calls);
            assert_eq!(q.clock, (3, 4900));
        }
        // A party member at 1 hit point walks on.
        let mut q = Quick::new();
        q.party = true;
        q.hit_points = 1;
        assert_eq!(walk_update_location_quick(&mut q, 0), Ok(WALKING));
    }

    #[test]
    fn the_walk_along_the_path_reads_the_animation_just_asked_for() {
        for (runs, mobile, asked) in [(false, true, animation::WALK), (true, true, animation::RUN), (false, false, animation::WALK_BACKWARDS)] {
            let mut q = Quick::new();
            q.elapsed = 32;
            q.held = animation::WALK_BACKWARDS;
            q.runs = runs;
            q.mobile = mobile;
            // A climb: the second walk from the same index.
            q.walks = vec![([0.1, 0.0, 0.5], [1.0, 0.0, 0.0], false), ([0.1, 0.0, 0.0], [1.0, 0.0, 0.0], false)];
            assert_eq!(walk_update_location_quick(&mut q, 0), Ok(WALKING));
            assert_eq!(q.walked_with, vec![asked, asked], "runs {runs} mobile {mobile}");
        }
    }

    #[test]
    fn a_restart_starts_the_clock_and_waits_for_time_to_pass() {
        let mut q = Quick::new();
        assert_eq!(walk_update_location_quick(&mut q, 1), Ok(WALKING));
        assert_eq!((q.elapsed, q.clock), (0, (3, 5000)));
        assert!(q.calls.is_empty(), "{:?}", q.calls);
        // A refused subtraction (the clock after now) leaves, and no time has passed for
        // the walk while it is 0.
        let mut q = Quick::new();
        q.clock = (4, 0);
        assert_eq!(walk_update_location_quick(&mut q, 0), Ok(WALKING));
        assert_eq!((q.elapsed, q.clock), (0, (4, 0)));
    }

    #[test]
    fn the_follow_walks_and_a_waiting_walker_only_move_the_clock() {
        for (s, answer) in [(3, 2), (4, 1), (5, 2), (6, 1), (7, 1)] {
            let mut q = Quick::new();
            q.state = s;
            q.follow_answer = answer;
            assert_eq!(walk_update_location_quick(&mut q, 0), Ok(answer));
            assert_eq!((q.elapsed, q.clock), (100, (3, 5000)));
            let expected: Vec<String> = if s == 7 { vec![] } else { vec![format!("follow walk {s}")] };
            assert_eq!(q.calls, expected);
        }
    }

    #[test]
    fn a_passed_deadline_jumps_to_the_goal_and_drops_the_move() {
        let mut q = Quick::new();
        q.info[quick_field::DEADLINE_SET / 4] = 1;
        q.info[quick_field::DEADLINE / 4] = 3;
        q.info[quick_field::DEADLINE / 4 + 1] = 5000;
        for (k, v) in [1.0f32, 2.0, 3.0].into_iter().enumerate() {
            q.info[field::GOAL / 4 + k] = v.to_bits();
        }
        q.info[field::GOAL_AREA / 4] = 0x55;
        q.info[TARGET / 4] = 0x77;
        assert_eq!(walk_update_location_quick(&mut q, 0), Ok(DONE));
        assert_eq!(q.calls, ["state 1", "force 0x55 [1.0, 2.0, 3.0] 0x77", "drop head false", "pause"]);
        assert_eq!(&q.info[quick_field::DEADLINE_SET / 4..quick_field::DEADLINE / 4 + 2], [0, 0, 0]);
        // The clock isn't moved on.
        assert_eq!(q.clock, (3, 4900));
        // A deadline a millisecond away: the walk goes on.
        let mut q = Quick::new();
        q.info[quick_field::DEADLINE_SET / 4] = 1;
        q.info[quick_field::DEADLINE / 4] = 3;
        q.info[quick_field::DEADLINE / 4 + 1] = 5001;
        assert_eq!(walk_update_location_quick(&mut q, 0), Ok(WALKING));
        assert!(!q.calls.iter().any(|c| c.starts_with("force")));
    }

    #[test]
    fn a_walk_asks_its_gait_moves_the_walker_and_stops_at_the_path_end() {
        let mut q = Quick::new();
        // 100 ms at 1750 thousandths a second, 1 and the ease 1 (the path's end is far):
        // 0.175 m, the float nearest.
        assert_eq!(walk_update_location_quick(&mut q, 0), Ok(WALKING));
        assert_eq!(q.clock, (3, 5000));
        assert_eq!(
            q.calls,
            [
                "animation 0x2712".to_string(),
                "walk speed".into(),
                format!("{:#x}", 1.0f32.to_bits()),
                "list".into(),
                format!("walk {:#x}", 0.175f32.to_bits()),
                "close gui".into(),
                "subareas".into(),
                "position [0.1, 0.0, 0.0]".into(),
                "facing [1.0, 0.0, 0.0]".into(),
                "free".into(),
            ]
        );
        // Running, and a walker that can't move isn't asked its gait.
        let mut q = Quick::new();
        q.runs = true;
        q.mobile = false;
        walk_update_location_quick(&mut q, 0).unwrap();
        assert_eq!(&q.calls[..2], ["run speed", &format!("{:#x}", 1.0f32.to_bits())]);
        // Stealthed without feat 0xc5: the walking speed whatever the gait, nothing asked.
        let mut q = Quick::new();
        q.runs = true;
        q.stealthed = true;
        walk_update_location_quick(&mut q, 0).unwrap();
        assert_eq!(q.calls[0], "walk speed");
        // ... with it, the gait's.
        let mut q = Quick::new();
        q.runs = true;
        q.stealthed = true;
        q.own_pace = true;
        walk_update_location_quick(&mut q, 0).unwrap();
        assert_eq!(&q.calls[..2], ["animation 0x2714", "run speed"]);
        // A speed of 0 waits after the clock moved.
        let mut q = Quick::new();
        q.walk = 0.0;
        assert_eq!(walk_update_location_quick(&mut q, 0), Ok(WALKING));
        assert_eq!(q.calls, ["animation 0x2712", "walk speed"]);
        assert_eq!(q.clock, (3, 5000));
        // The path's end: the request reset, stopped, the move dropped, standing.
        let mut q = Quick::new();
        q.walks = vec![([0.1, 0.0, 0.0], [1.0, 0.0, 0.0], true)];
        assert_eq!(walk_update_location_quick(&mut q, 0), Ok(DONE));
        let end: Vec<&str> = q.calls[q.calls.len() - 6..].iter().map(String::as_str).collect();
        assert_eq!(end, ["reset at end", "state 1", "0", "drop head true", "pause", "free"]);
        // ... unless a move was queued meanwhile.
        let mut q = Quick::new();
        q.state = state::QUEUED;
        q.walks = vec![([0.1, 0.0, 0.0], [1.0, 0.0, 0.0], true)];
        assert_eq!(walk_update_location_quick(&mut q, 0), Ok(WALKING));
        assert!(!q.has("reset at end"));
    }

    #[test]
    fn a_climb_walks_again_shortened_from_the_same_waypoint() {
        let mut q = Quick::new();
        q.info[WALK_INDEX / 4] = 2;
        q.walks = vec![([0.1, 0.0, 0.5], [1.0, 0.0, 0.0], false), ([0.09, 0.0, 0.4], [1.0, 0.0, 0.0], false)];
        // The first walk moves the index on; the second starts from where the first did.
        walk_update_location_quick(&mut q, 0).unwrap();
        let walks: Vec<&String> = q.calls.iter().filter(|c| c.starts_with("walk 0x")).collect();
        assert_eq!(walks.len(), 2);
        let along = normalize([0.175, 0.0, 0.5]);
        let shortened = (0.175f32 as f64 * along[0] as f64) as f32;
        assert_eq!(*walks[1], format!("walk {:#x}", shortened.to_bits()));
        assert!(q.has("position [0.09, 0.0, 0.4]"));
    }

    #[test]
    fn a_follower_goes_at_the_leaders_rate_scaled_by_how_far_its_point_moved() {
        // (how far the point moved squared, the leader's rate, the expected speed): within a
        // millimetre's square its own speed; at or above, the leader's rate times 1000 unless
        // that is below its running speed; then 0.9 within 1 m, 1.2 within 15, else 1.5.
        let cases = [
            (0.0f32, 6.0f32, (1750.0f64 * 0.899_999_976_158_142_1) as f32),
            (1.0, 6.0, (6000.0f64 * 0.899_999_976_158_142_1) as f32),
            (100.0, 6.0, (6000.0f64 * 1.200_000_047_683_715_8) as f32),
            (225.0, 6.0, (6000.0f64 * 1.200_000_047_683_715_8) as f32),
            (400.0, 6.0, 9000.0),
            (400.0, 5.0, 8100.0),
        ];
        for (moved, rate, speed) in cases {
            let mut q = Quick::new();
            q.party = true;
            q.actions = vec![ACTION_MOVE, ACTION_FOLLOW];
            q.index = Some(1);
            q.rate = rate;
            q.entry.heading = [moved.sqrt(), 0.0, 0.0];
            // A second of walking from 1 at an ease of 1: the distance is the speed in
            // thousandths.
            q.clock = (3, 4000);
            walk_update_location_quick(&mut q, 0).unwrap();
            let expected = (1000.0f64 * f64::from(speed) / 1_000_000.0) as f32;
            assert!(q.has(&format!("walk {:#x}", expected.to_bits())), "moved {moved} rate {rate}: {:?}", q.calls);
        }
    }

    #[test]
    fn a_party_member_updates_its_entry_and_the_leader_its_follow_point() {
        let mut q = Quick::new();
        q.party = true;
        q.index = Some(2);
        q.leads = true;
        walk_update_location_quick(&mut q, 0).unwrap();
        let at = |s: &str| q.calls.iter().position(|c| c == s).unwrap_or_else(|| panic!("{s}: {:?}", q.calls));
        assert!(at("position [0.1, 0.0, 0.0]") < at("entry 2 at [0.1, 0.0, 0.0]"));
        assert!(at("entry 2 at [0.1, 0.0, 0.0]") < at("facing [1.0, 0.0, 0.0]"));
        assert!(at("facing [1.0, 0.0, 0.0]") < at("process point"));
        assert!(at("process point") < at("camera"));
        // Still walking with a move action: the move starts again for its goal.
        assert_eq!(q.state, state::MOVED);
        assert_eq!(&q.info[quick_field::TARGET_AT / 4..quick_field::TARGET_AT / 4 + 3], [7.0f32, 8.0, 9.0].map(f32::to_bits));
    }

    #[test]
    fn a_follower_7_m_behind_heads_back_for_a_safe_spot() {
        let setup = |kind: u32, safe: Vec<bool>| {
            let mut q = Quick::new();
            q.party = true;
            q.index = Some(1);
            q.actions = vec![ACTION_MOVE, ACTION_FOLLOW];
            q.leader = Some([7.0, 0.0, 0.0]);
            q.safe = safe;
            q.recalculated = Some(FollowEntry { kind, point: [4.0, 5.0, 6.0], path: 9, ..FollowEntry::default() });
            q
        };
        // Kind 6: the formation point (no offset here, no rotation), at the walkmesh's height (0
        // with no rooms), is safe.
        let mut q = setup(6, vec![true]);
        assert_eq!(walk_update_location_quick(&mut q, 0), Ok(WALKING));
        let tail: Vec<&str> = q.calls[q.calls.len() - 6..].iter().map(String::as_str).collect();
        assert_eq!(
            tail,
            ["recalculate", "entry 1 heads [4.0, 5.0, 6.0] path 9", "safe? [4.0, 5.0, 0.0]", "state -1", "move goal [4.0, 5.0, 0.0]", "free"]
        );
        // Kind 7: the follow point itself.
        let mut q = setup(7, vec![true]);
        walk_update_location_quick(&mut q, 0).unwrap();
        assert!(q.has("safe? [4.0, 5.0, 6.0]") && q.has("move goal [4.0, 5.0, 6.0]"));
        // Kind 6 not safe: no second test, the move is left, and nothing after (no target).
        let mut q = setup(6, vec![false]);
        q.target = Target::Trigger { trap: false };
        q.in_use_range = true;
        assert_eq!(walk_update_location_quick(&mut q, 0), Ok(WALKING));
        assert_eq!(q.calls.iter().filter(|c| c.starts_with("safe?")).count(), 1);
        assert!(!q.calls.iter().any(|c| c.starts_with("state") || c.starts_with("clicked")));
        // Under 7 m: the ordinary case.
        let mut q = setup(6, vec![true]);
        q.leader = Some([6.999, 0.0, 0.0]);
        walk_update_location_quick(&mut q, 0).unwrap();
        assert!(!q.has("recalculate"));
    }

    #[test]
    fn the_target_is_clicked_or_blocks_or_its_moving_restarts_the_move() {
        let run = |target: Target, in_range: bool| {
            let mut q = Quick::new();
            q.info[TARGET / 4] = 0x99;
            q.target = target;
            q.in_use_range = in_range;
            let answer = walk_update_location_quick(&mut q, 0).unwrap();
            (answer, q)
        };
        let (a, q) = run(Target::Trigger { trap: false }, true);
        assert_eq!(a, DONE);
        assert!(q.has("clicked 0x42 0x99") && q.has("animation 0x2710"));
        let (a, q) = run(Target::Trigger { trap: true }, true);
        assert_eq!(a, WALKING);
        assert!(!q.has("clicked 0x42 0x99"));
        let (a, q) = run(Target::Door { linked: true, open: 1 }, true);
        assert_eq!(a, DONE);
        assert!(q.has("clicked 0x42 0x99"));
        // A closed door: its blocked event, standing, and the walk goes on.
        let (a, q) = run(Target::Door { linked: true, open: 0 }, true);
        assert_eq!(a, WALKING);
        assert!(q.has("blocked 0x99 0x42") && q.has("animation 0x2710"));
        let (a, _) = run(Target::Door { linked: true, open: 1 }, false);
        assert_eq!(a, WALKING);
        // A creature that moved 2 m from where the move saw it.
        let (a, q) = run(Target::Creature { position: [2.0, 0.0, 0.0] }, false);
        assert_eq!(a, WALKING);
        assert_eq!(q.state, state::MOVED);
        assert_eq!(q.info[quick_field::TARGET_AT / 4], 2.0f32.to_bits());
        let (_, q) = run(Target::Creature { position: [1.999, 0.0, 0.0] }, false);
        assert_eq!(q.state, 0);
    }

    #[test]
    fn the_ease_ramps_from_the_speed_held_and_slows_near_the_end() {
        // Far from the end: 1, or the held fraction plus the seconds when that is lower.
        let mut q = Quick::new();
        assert_eq!(quick_ease(&mut q, 1750.0, 100), Ok(1.0));
        q.speed = 0.5;
        assert_eq!(quick_ease(&mut q, 1750.0, 100), Ok((0.1f64 + 0.5) as f32));
        // A held fraction above 1 doesn't ramp.
        q.speed = 1.5;
        assert_eq!(quick_ease(&mut q, 1750.0, 100), Ok(1.0));
        // The path's end within 0.875 m (1750 * 1000 / 2e6): the root of the share left, less
        // the seconds.
        let mut q = Quick::new();
        q.smooth = vec![0.0, 0.0, 0.5, 0.0];
        let share = (0.5f64 / 0.875f64) as f32;
        let root = (f64::from(share).sqrt()) as f32;
        assert_eq!(quick_ease(&mut q, 1750.0, 100), Ok((f64::from(root) - 0.1) as f32));
        // At the end: 0.1.
        q.smooth = vec![0.0, 0.0, 0.0, 0.0];
        assert_eq!(quick_ease(&mut q, 1750.0, 100), Ok(0.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_factor_is_clamped_and_the_quick_feat_adds_a_tenth() {
        assert_eq!(speed_factor(1.0, false), 1.0);
        assert_eq!(speed_factor(1.0, true), (1.0f64 + 0.100_000_001_490_116_12) as f32);
        assert_eq!(speed_factor(0.0, false), 0.125);
        assert_eq!(speed_factor(2.0, false), 1.5);
        assert!(speed_factor(f32::NAN, false).is_nan());
    }

    #[test]
    fn walking_is_zero_at_or_below_a_tenth_of_a_metre_a_second_and_running_is_at_least_one() {
        assert_eq!(walk_speed(0.1, 1.0, || None), 0.0);
        assert_eq!(walk_speed(1.75, 1.0, || None), 1750.0);
        assert_eq!(walk_speed(1.75, 1.0, || Some(2.0)), 2000.0);
        // The product keeps its double until it is stored.
        let factor = speed_factor(1.0, true);
        assert_eq!(walk_speed(1.3, factor, || None), (f64::from(factor) * (f64::from(1.3f32) * 1000.0)) as f32);
        assert_eq!(run_speed(0.5, 1.0), 1000.0);
        assert_eq!(run_speed(5.4, 1.0), 5400.0);
    }

    #[test]
    fn the_path_left_starts_from_the_walker_and_counts_each_leg_once() {
        // From (0, 0, 2) to (3, 4) is the 3-4-5 triangle with the height in it.
        let smooth = [0.0, 0.0, 3.0, 4.0, 3.0, 10.0];
        let left = path_remaining([0.0, 0.0, 2.0], &smooth, 2, 6).unwrap();
        let first = crate::geometry::length([3.0, 4.0, -2.0]);
        assert_eq!(left, (6.0f64 + f64::from(first)) as f32);
        assert_eq!(path_remaining([0.0, 0.0, 0.0], &smooth, 6, 6).unwrap(), 0.0);
        assert!(path_remaining([0.0; 3], &smooth, 4, 8).is_err());
    }
}
