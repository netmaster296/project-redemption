//! The server's pathfinder (CSWSArea's path planning for a creature), rewritten from the engine.
//!
//! A creature's request lives in its CPathfindInformation (0x278 bytes, the creature's
//! ), and the AI master serves it a step at a time across frames: (`plan`)
//! tests the direct line, and otherwise searches the area's path-point graph
//! (CSWSArea::PlotPathPointPath, `plot_path_point_path`) or a grid around the start-goal line
//! (CSWSArea::PlotGridPath, `plot_grid_path`), then smooths the path. Each step is
//! time-sliced: it reads the high-resolution timer at fixed points and stops when its budget is
//! spent, keeping its state in the CPathfindInformation and in scratch fields of the area. The
//! search's results depend on where it stopped (a resumed search skips a bound, its
//! transposition table carries over), so the timer is an input here (`PathWorld::timer`): the
//! DLL replays the game's own readings in verification and reads the real timer in replace mode.
//!
//! The state is modelled as the engine stores it: `PathInfo` is the CPathfindInformation's
//! words with the heap blocks it points to (`Block`, which remembers the game address it was
//! read from), and `AreaScratch` the area's fields. Blocks the engine frees are listed in
//! `Planner::freed`; blocks it allocates are new (`at` None). The caller writes the result
//! back (allocating, copying, freeing as listed) and applies the side effects (`Effect`).
//!
//! Everything else the planner asks goes through `PathWorld`: the rooms (`Rooms`), the area's
//! objects as the safe-location queries and the creature test read them (`AreaObjects`) and
//! its doors' and placeables' static boxes and walkmeshes (`Statics`), the path points, the
//! timer, and a few looks at objects. The walkmesh, door, placeable and creature tests are
//! tsl-walkmesh's own (TestDirectLine, NoNonWalkPolysDetailed, NoCreaturesOnLine
//! TestSafeLocationPoint, ComputeSafeLocation), the same the runtime answers the game with.

mod avoid;
mod closest;
mod grid;
mod plan;
mod points;
pub mod reset;
mod smooth;

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use tsl_formats::bwm::Vec3;

use crate::area::{DirectLine, DirectLineObjects, Rooms, test_direct_line};
use crate::collision::{WalkHitInfo, no_non_walk_polys_report};
use crate::geometry::{r, w};
use crate::mesh::{Bad, Checked};
use crate::room::RoomMesh;
use crate::safe::{AreaObjects, CreatureTest, Walker, no_creatures_on_line_report};
use crate::statics::{Statics, no_non_walk_polys_detailed};

pub use avoid::{AVOID_SIZE, AVOID_WORDS, AvoidBegin, AvoidEnd, AvoidRecord, AvoidWorld, Avoiding, PATH_FAIL_SCRIPT, avoid_field, avoid_info, detour, inside, nearest_corner, splice};
pub use plan::Outcome;
pub use points::{Dropped, DroppedLink, Reach};

/// sizeof(CPathfindInformation).
pub const INFO_SIZE: usize = 0x278;
const INFO_WORDS: usize = INFO_SIZE / 4;

/// The CPathfindInformation fields the pathfinder uses (offsets).
pub mod field {
    /// Nonzero: the creature's request isn't its own (the fallback is skipped).
    pub const OWNER: usize = 0x00;
    pub const RADIUS: usize = 0x04;
    pub const PERSONAL_SPACE: usize = 0x08;
    pub const HEIGHT: usize = 0x14;
    /// Set while the path-point planner joins its ends by a grid search (no smoothing).
    pub const JOINING: usize = 0x1c;
    pub const GRID_STARTED: usize = 0x24;
    pub const CREATURE: usize = 0x2c;
    pub const IGNORE: usize = 0x30;
    /// Plan steps taken for this request.
    pub const STEPS: usize = 0x3c;
    pub const GOAL: usize = 0x5c;
    /// How far short of the goal to stop.
    pub const STOP_SHORT: usize = 0x68;
    /// The grid search's step tolerance (CPathfindInformation::ComputeStepTolerance).
    pub const STEP_TOLERANCE: usize = 0x6c;
    pub const GOAL_AREA: usize = 0x70;
    pub const START: usize = 0x74;
    pub const START_AREA: usize = 0x80;
    /// Set: the search runs from the goal back to the start; the result is reversed.
    pub const REVERSED: usize = 0x84;
    pub const DONE: usize = 0x88;
    /// The smoothed waypoints: count of floats, and the block.
    pub const SMOOTH_COUNT: usize = 0x8c;
    pub const SMOOTH: usize = 0x90;
    /// The raw waypoints.
    pub const WAYPOINT_COUNT: usize = 0x94;
    pub const WAYPOINTS: usize = 0x98;
    /// The grid search: its frame (origin count, length, 0, origin, across, along, up) and
    /// path blocks.
    pub const GRID_FRAME: usize = 0x120;
    /// The door or placeable the walker's object test leaves out.
    pub const OBJECT: usize = 0xbc;
    pub const GRID_PATH: usize = 0x15c;
    pub const GRID_PATH_COUNT: usize = 0x160;
    pub const GRID_LIMIT: usize = 0x164;
    pub const GRID_SAVED_BOUND: usize = 0x168;
    pub const GRID_SAVED_TABLE: usize = 0x16c;
    pub const GRID_SAVED_START: usize = 0x170;
    pub const GRID_SAVED_GOAL: usize = 0x17c;
    pub const GRID_BEST_COUNT: usize = 0x188;
    pub const GRID_BEST: usize = 0x18c;
    pub const GRID_BEST_DISTANCE: usize = 0x190;
    /// Set: plan by grid only. Set: shorten a blocked direct line by binary search first.
    pub const GRID_ONLY: usize = 0x194;
    pub const SHORTEN: usize = 0x198;
    /// The direct line's verdict, kept from the first step.
    pub const DIRECT: usize = 0x19c;
    pub const START_POINT: usize = 0x1a4;
    pub const GOAL_POINT: usize = 0x1a8;
    pub const POINT_PATH: usize = 0x1ac;
    pub const POINT_PATH_COUNT: usize = 0x1b0;
    pub const GRAPH_SAVED_TABLE: usize = 0x1b4;
    pub const GRAPH_SAVED_START: usize = 0x1b8;
    pub const GRAPH_SAVED_GOAL: usize = 0x1c4;
    pub const GRAPH_SAVED_BOUND: usize = 0x1d0;
    pub const GRAPH_BEST_DISTANCE: usize = 0x1d4;
    pub const GRAPH_BEST: usize = 0x1d8;
    pub const GRAPH_BEST_COUNT: usize = 0x1dc;
    /// PlotPathPointPath's state: 1 ends, 4 graph search, 2 head, 3 tail, 5 assemble.
    pub const POINT_STATE: usize = 0x1e0;
    pub const SAVED_START: usize = 0x1e4;
    pub const SAVED_GOAL: usize = 0x1f0;
    pub const HEAD_COUNT: usize = 0x1fc;
    pub const HEAD: usize = 0x200;
    pub const TAIL_COUNT: usize = 0x204;
    pub const TAIL: usize = 0x208;
    pub const GRAPH_LAST_DISTANCE: usize = 0x20c;
    pub const SKIP_CREATURES: usize = 0x210;
    /// The smoothing's state (0 assemble, 1 start, 2..4 passes) and its blocks.
    pub const SMOOTH_STATE: usize = 0x214;
    pub const PASS1_COUNT: usize = 0x218;
    pub const PASS1: usize = 0x21c;
    pub const PASS2_COUNT: usize = 0x220;
    pub const PASS3_COUNT: usize = 0x224;
    pub const PASS2: usize = 0x228;
    pub const PASS3: usize = 0x22c;
    pub const PASS_INDEX: usize = 0x230;
    pub const PASS_PENDING: usize = 0x234;
    pub const PASS_PENDING_POINTS: usize = 0x238;
    /// Set: don't stop short of the goal.
    pub const NO_STOP_SHORT: usize = 0x240;

    /// The fields that hold heap pointers.
    pub const POINTERS: [usize; 14] =
        [SMOOTH, WAYPOINTS, GRID_PATH, GRID_SAVED_TABLE, GRID_BEST, POINT_PATH, GRAPH_SAVED_TABLE, GRAPH_BEST, HEAD, TAIL, PASS1, PASS2, PASS3, PASS_PENDING_POINTS];
}

use field::*;

/// The largest block the planner makes or takes (4 MB; the largest it makes from real data is a
/// search table, 8 KB). Anything larger is a broken request: the step declines.
pub const MAX_BLOCK_BYTES: usize = 1 << 22;
pub const TABLE_BYTES: usize = 0x2000;
pub const TABLE_WORDS: usize = TABLE_BYTES / 4;
pub const TABLE_ENTRIES: usize = TABLE_WORDS / 4;

/// A block from the game's operator new, as words. `at` is where it lives in the game, None
/// for one the planner allocated.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub at: Option<usize>,
    pub words: Vec<u32>,
}

impl Block {
    /// operator new(bytes): its contents are whatever the heap held; zeros here (the engine
    /// writes every word it later reads, except where noted). Past MAX_BLOCK_BYTES: Bad.
    pub fn new(bytes: usize) -> Checked<Block> {
        if bytes > MAX_BLOCK_BYTES {
            return Err(Bad);
        }
        Ok(Block { at: None, words: vec![0; bytes.div_ceil(4)] })
    }

    /// operator new(count * size), the product checked.
    pub fn of(count: usize, size: usize) -> Checked<Block> {
        Block::new(count.checked_mul(size).ok_or(Bad)?)
    }

    /// A search table cleared as and clear one, every entry
    /// {0, 0, empty_cost, 0}: `table` where the area has one, else a new one. Bad for a block
    /// smaller than a table (the field held something else: the engine would write past its
    /// end).
    pub fn cleared_table(table: Option<Block>, empty_cost: u32) -> Checked<Block> {
        let mut table = match table {
            Some(table) => table,
            None => Block { at: None, words: vec![0; TABLE_WORDS] },
        };
        let entries = table.words.get_mut(..TABLE_WORDS).ok_or(Bad)?;
        for entry in entries.as_chunks_mut::<4>().0 {
            *entry = [0, 0, empty_cost, 0];
        }
        Ok(table)
    }

    pub fn f(&self, i: usize) -> Checked<f32> {
        self.words.get(i).map(|&w| f32::from_bits(w)).ok_or(Bad)
    }

    pub fn u(&self, i: usize) -> Checked<u32> {
        self.words.get(i).copied().ok_or(Bad)
    }

    pub fn set(&mut self, i: usize, value: u32) -> Checked<()> {
        *self.words.get_mut(i).ok_or(Bad)? = value;
        Ok(())
    }

    pub fn set_f(&mut self, i: usize, value: f32) -> Checked<()> {
        self.set(i, value.to_bits())
    }
}

/// The pointer field the planner never reads before it writes it: the grid search's path
/// allocated at the start of every grid step and freed at its end. Neither
/// CPathfindInformation's constructor nor its resets set it, so between grid steps it holds
/// whatever the heap held: it is never looked at.
pub const WRITTEN_FIRST: [usize; 1] = [GRID_PATH];

/// A CPathfindInformation: its words as stored, and the blocks its pointer fields point to
/// (`field::POINTERS`).
///
/// A request taken from the game keeps the blocks of its non-null pointer fields aside
/// (`pending`) until the step uses them, as the engine's step dereferences only the fields
/// its state makes live: a request a creature left or cancelled can hold pointers to blocks it
/// freed long ago, or that were never set (`WRITTEN_FIRST`). A pending field the step frees
/// or overwrites is never read; one it reads must have been readable (`Some`), else the step
/// declines (`Bad`). A field still pending after the step is untouched: its word is the
/// game's.
#[derive(Clone, Debug, PartialEq)]
pub struct PathInfo {
    pub words: Vec<u32>,
    blocks: BTreeMap<usize, Block>,
    /// Non-null pointer fields the step hasn't used yet: the block as read before the step,
    /// or None where it couldn't be read (or isn't, `WRITTEN_FIRST`).
    pending: BTreeMap<usize, Option<Block>>,
    /// The pending field whose unreadable block made the step decline.
    failed: Option<usize>,
}

impl PathInfo {
    /// A zeroed one (tests, the self-test's scratch request).
    pub fn zeroed() -> PathInfo {
        PathInfo { words: vec![0; INFO_WORDS], blocks: BTreeMap::new(), pending: BTreeMap::new(), failed: None }
    }

    /// A request as the game holds it: its words, and `read` for the block of each non-null
    /// pointer field (field, address), None where it can't be read. `WRITTEN_FIRST` fields
    /// aren't read.
    pub fn from_game(words: Vec<u32>, mut read: impl FnMut(usize, usize) -> Option<Block>) -> Checked<PathInfo> {
        if words.len() != INFO_WORDS {
            return Err(Bad);
        }
        let mut info = PathInfo { words, blocks: BTreeMap::new(), pending: BTreeMap::new(), failed: None };
        for f in POINTERS {
            let at = info.u(f) as usize;
            if at != 0 {
                let block = if WRITTEN_FIRST.contains(&f) { None } else { read(f, at) };
                info.pending.insert(f, block);
            }
        }
        Ok(info)
    }

    pub fn u(&self, offset: usize) -> u32 {
        self.words[offset / 4]
    }

    pub fn i(&self, offset: usize) -> i32 {
        self.u(offset) as i32
    }

    pub fn f(&self, offset: usize) -> f32 {
        f32::from_bits(self.u(offset))
    }

    pub fn v(&self, offset: usize) -> Vec3 {
        [self.f(offset), self.f(offset + 4), self.f(offset + 8)]
    }

    pub fn set(&mut self, offset: usize, value: u32) {
        self.words[offset / 4] = value;
    }

    pub fn set_f(&mut self, offset: usize, value: f32) {
        self.set(offset, value.to_bits());
    }

    pub fn set_v(&mut self, offset: usize, v: Vec3) {
        for (k, c) in v.into_iter().enumerate() {
            self.set_f(offset + 4 * k, c);
        }
    }

    /// A pending field's block brought in for the step to use (Bad: it couldn't be read).
    fn load(&mut self, offset: usize) -> Checked<()> {
        match self.pending.remove(&offset) {
            Some(Some(block)) => {
                self.blocks.insert(offset, block);
            }
            Some(None) => {
                self.failed = Some(offset);
                return Err(Bad);
            }
            None => {}
        }
        Ok(())
    }

    /// The field whose block the step needed and couldn't have (it declined for it).
    pub fn failed_load(&self) -> Option<usize> {
        self.failed
    }

    /// The field's block, for the step to read (None: null).
    pub fn block(&mut self, offset: usize) -> Checked<Option<&Block>> {
        self.load(offset)?;
        Ok(self.blocks.get(&offset))
    }

    pub fn block_mut(&mut self, offset: usize) -> Checked<&mut Block> {
        self.load(offset)?;
        self.blocks.get_mut(&offset).ok_or(Bad)
    }

    /// The field's block moved out (the field null), for the step to read.
    pub fn take(&mut self, offset: usize) -> Checked<Option<Block>> {
        self.load(offset)?;
        Ok(self.blocks.remove(&offset))
    }

    /// Whether the field is non-null (the engine's test before it frees or allocates), without
    /// reading the block.
    pub fn has(&self, offset: usize) -> bool {
        self.blocks.contains_key(&offset) || self.pending.contains_key(&offset)
    }

    /// The field nulled, its block given up without being read: the game address operator
    /// delete gets, None for null or a block the planner made.
    pub fn release(&mut self, offset: usize) -> Option<usize> {
        if self.pending.remove(&offset).is_some() {
            return Some(self.u(offset) as usize);
        }
        self.blocks.remove(&offset).and_then(|b| b.at)
    }

    /// The field set to `block` (None: null); what it held isn't read.
    pub fn put(&mut self, offset: usize, block: Option<Block>) {
        self.pending.remove(&offset);
        match block {
            Some(b) => {
                self.blocks.insert(offset, b);
            }
            None => {
                self.blocks.remove(&offset);
            }
        }
    }

    /// The block the step left in the field (made, kept or read), if any; for the caller's
    /// comparisons and write-back. A pending field has none.
    pub fn loaded(&self, offset: usize) -> Option<&Block> {
        self.blocks.get(&offset)
    }

    /// Whether the step never used the field: its word is still the game's, its block unread.
    pub fn untouched(&self, offset: usize) -> bool {
        self.pending.contains_key(&offset)
    }

    /// Every block made, kept or read, by field.
    pub fn blocks(&self) -> impl Iterator<Item = (&usize, &Block)> {
        self.blocks.iter()
    }

    /// The walker it describes, as the walkmesh queries read a CPathfindInformation.
    pub fn walker(&self) -> Walker {
        Walker {
            id: self.u(CREATURE),
            ignore: [self.u(IGNORE), self.u(IGNORE + 4)],
            radius: self.f(RADIUS),
            personal_space: self.f(PERSONAL_SPACE),
            height: self.f(HEIGHT),
            skip_creatures: self.u(SKIP_CREATURES) != 0,
            object: self.u(OBJECT),
        }
    }
}

/// The CSWSArea fields the pathfinder keeps its scratch in.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AreaScratch {
    /// points at the walker: set to this request.
    pub walker_set: bool,
    /// : the grid search's transposition table.
    pub grid_table: Option<Block>,
    pub grid_abort: u32,
    pub grid_nodes: u32,
    pub graph_abort: u32,
    pub graph_table: Option<Block>,
    pub graph_nodes: u32,
    /// : the path-point count, copied at each graph search.
    pub point_count: u32,
    /// points at the request while the graph search runs.
    pub searching: bool,
}

/// What the planner does to the game besides its own state, for the caller to apply.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// CSWSObject::SetPosition(position, 1, 1, 0) on the creature (its start moved to a safe
    /// spot).
    SetPosition { creature: u32, position: Vec3 },
    /// CServerExoApp::GetServerAIMaster = 1 (PlotGridPath).
    GridSearched,
    /// notice of a placeable in a path-point link's way: sprintf("\"%s\" at (
    /// %.1f, %.1f, %.1f )", its tag, its position) and AurPostString(text, 7, 15, 5.0).
    PlaceableInTheWay { placeable: u32 },
    DebugCleared,
}

/// One of the area's path points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathPoint {
    pub x: f32,
    pub y: f32,
    /// How many connections, and the first in the connection list.
    pub count: u32,
    pub first: u32,
}

/// What finds about an object in a path-point link's way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocker {
    /// No object, or its AsSWSObject is null: the link is kept.
    None,
    /// A placeable (AsSWSPlaceable non-null): the link is dropped, with a notice.
    Placeable,
    /// A door (AsSWSDoor non-null) and its : set, the link is dropped; else kept.
    Door(bool),
    /// Something else: kept.
    Other,
}

/// Everything the planner asks of the game besides its own state.
pub trait PathWorld {
    type Rooms: Rooms;
    /// The area's objects: the x-sorted list and its creatures (`AreaObjects`), and its doors'
    /// and placeables' static boxes and walkmeshes (`Statics`).
    type Objects: AreaObjects + Statics;
    fn rooms(&self) -> &Self::Rooms;
    fn objects(&self) -> &Self::Objects;
    /// surfacemat.2da's "Walk" (C2DA::GetINTEntry; None where it fails).
    fn surface_walk(&self, material: u32) -> Option<i32>;
    fn path_points(&self) -> &[PathPoint];
    fn connections(&self) -> &[u32];
    /// CExoTimers::GetHighResolutionTimer.
    fn timer(&mut self) -> u64;
    /// look at an object in a path-point link's way.
    fn blocker(&mut self, id: u32) -> Blocker;
    /// GetCreatureByGameObjectID: its CPathfindInformation's radius and its
    /// position, or None.
    fn creature_radius(&self, id: u32) -> Option<(f32, Vec3)>;
    /// GetCreatureByGameObjectID: the creature's, or None.
    fn creature_78(&self, id: u32) -> Option<u32>;
    /// The area's object id and whether it is the module's area for the request
    /// (CSWSModule::GetArea of the request's area id): None if the module has no such area.
    fn area_id(&self) -> Option<u32>;
    /// : the smoothing's time slice (10000 as shipped).
    fn smoothing_slice(&self) -> i32 {
        10000
    }
}

/// _ftol: a value truncated to a 64-bit integer, its low 32 bits; NaN and
/// values out of range give the integer indefinite (low bits 0).
pub fn ftol(x: f64) -> i32 {
    if x.is_nan() || !(-9.223_372_036_854_775e18..9.223_372_036_854_775e18).contains(&x) {
        return 0;
    }
    (x.trunc() as i64) as i32
}

/// A pathfinding step under way: the request, the area's scratch, the world, and what the
/// caller must do afterwards.
pub struct Planner<'w, W: PathWorld> {
    pub world: &'w mut W,
    pub info: PathInfo,
    pub area: AreaScratch,
    pub effects: Vec<Effect>,
    /// Game blocks the engine freed (operator delete), in order.
    pub freed: Vec<usize>,
    /// How many times the timer was read.
    pub timer_reads: u32,
    /// answers for the graph search's points, kept for the rest of the step (`links`).
    link_cache: Vec<Option<Rc<points::Links>>>,
    /// Per-`plot_grid_path` cache of 8-neighbor `grid_links` for `(cost == 0, x, y, z)`,
    /// avoiding 18x redundant `TestDirectLine` calls across iterative-deepening rounds.
    grid_neighbor_cache: HashMap<(bool, i32, i32, i32), Rc<[grid::Link]>>,
    /// Per-`plot_grid_path` cache of the goal-shortcut `grid_links` test for `(cost == 0, x, y, z)`.
    grid_shortcut_cache: HashMap<(bool, i32, i32, i32), Option<grid::Link>>,
    /// How many times the successors of a path point were worked out (each is the link tests of
    /// every connection of the point) and how many times a round asked again for one this step had
    /// worked out already (`links`): the measure of what a search costs, deterministic where time is not.
    pub links_computed: u32,
    pub links_replayed: u32,
    /// The links the link tests dropped in this step (`points::DroppedLink`).
    pub dropped: Vec<DroppedLink>,
    /// Work every link test out again at every ask, as the engine does (the reference the cache is checked against
    /// `links_computed` then counts the asks).
    pub no_link_cache: bool,
}

/// TestDirectLine's tests for the walker as the pathfinder asks them, with its hit report if
/// any: the room walls (CSWSRoom::NoNonWalkPolysOnRoom), the doors and placeables
/// (NoNonWalkPolysDetailed, the heights widened by 1000 each way) and the creatures (the
/// walker's skip flag, a radius of 0 or less failing, NoCreaturesOnLine), each filling the
/// report as the engine passes it on.
struct LineObjects<'a, O: AreaObjects + Statics> {
    objects: &'a O,
    walker: Walker,
    /// TestDirectLine's radius (the callers pass copies of the request's).
    radius: f32,
    report: Option<&'a mut WalkHitInfo>,
}

impl<O: AreaObjects + Statics> DirectLineObjects for LineObjects<'_, O> {
    fn walls(&mut self, mesh: &RoomMesh, start: Vec3, end: Vec3, min_z: f32, max_z: f32, radius: f32) -> Checked<bool> {
        no_non_walk_polys_report(mesh, start, end, min_z, max_z, radius, self.report.as_deref_mut())
    }

    fn objects(&mut self, start: Vec3, end: Vec3, min_z: f32, max_z: f32) -> Checked<bool> {
        let (low, high) = (r(w(min_z) - 1000.0), r(w(max_z) + 1000.0));
        Ok(no_non_walk_polys_detailed(self.objects, start, end, low, high, self.radius, &[], self.report.as_deref_mut(), false)?.0)
    }

    fn creatures(&mut self, start: Vec3, end: Vec3) -> Checked<bool> {
        if self.walker.skip_creatures {
            return Ok(true);
        }
        if self.radius.is_nan() || self.radius <= 0.0 {
            return Ok(false);
        }
        let line = no_creatures_on_line_report(self.objects, start, end, &self.walker, CreatureTest::DIRECT_LINE, self.report.as_deref_mut())?;
        Ok(line.blocker.is_none())
    }
}

impl<'w, W: PathWorld> Planner<'w, W> {
    pub fn new(world: &'w mut W, info: PathInfo, area: AreaScratch) -> Planner<'w, W> {
        Planner {
            world,
            info,
            area,
            effects: Vec::new(),
            freed: Vec::new(),
            timer_reads: 0,
            link_cache: Vec::new(),
            grid_neighbor_cache: HashMap::new(),
            grid_shortcut_cache: HashMap::new(),
            links_computed: 0,
            links_replayed: 0,
            dropped: Vec::new(),
            no_link_cache: false,
        }
    }

    fn timer(&mut self) -> u64 {
        self.timer_reads += 1;
        self.world.timer()
    }

    /// operator delete on a block (nothing for one the planner made).
    fn free(&mut self, block: Option<Block>) {
        if let Some(Block { at: Some(at), .. }) = block {
            self.freed.push(at);
        }
    }

    /// Frees the block in `offset` (if any, without reading it) and clears the field.
    fn free_field(&mut self, offset: usize) {
        if let Some(at) = self.info.release(offset) {
            self.freed.push(at);
        }
    }

    fn point(&self, index: u32) -> Checked<PathPoint> {
        self.world.path_points().get(index as usize).copied().ok_or(Bad)
    }

    /// CSWSArea::TestDirectLine for this request as the walker, with `radius` (TestDirectLine
    /// reads it through a pointer, so the callers pass copies).
    fn direct_line(&mut self, start: Vec3, end: Vec3, radius: f32, height: f32, report: Option<&mut WalkHitInfo>) -> Checked<i32> {
        let walker = self.info.walker();
        let mut objects = LineObjects { objects: self.world.objects(), walker, radius, report };
        let verdict: DirectLine = test_direct_line(self.world.rooms(), start, end, radius, height, &mut objects)?;
        Ok(verdict.engine_code())
    }

    /// CSWSArea::TestSafeLocationPoint for this request: whether the creature fits
    /// at `point` (tsl-walkmesh's `test_safe_location_point`). It points the area's walker at
    /// the request.
    pub fn test_safe_location_point(&mut self, point: Vec3) -> Checked<bool> {
        self.area.walker_set = true;
        let walker = self.info.walker();
        crate::safe::test_safe_location_point(self.world.rooms(), self.world.objects(), point, &walker)
    }

    /// CSWSArea::ComputeSafeLocation for this request: the nearest spot to `point`
    /// where the creature fits, within `reach` (tsl-walkmesh's `compute_safe_location`). It
    /// points the area's walker at the request.
    pub fn compute_safe_location(&mut self, point: Vec3, reach: f32, in_sight: bool) -> Checked<Option<Vec3>> {
        self.area.walker_set = true;
        let walker = self.info.walker();
        let world = &*self.world;
        crate::safe::compute_safe_location(world.rooms(), world.objects(), point, reach, &walker, in_sight, |m| world.surface_walk(m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words_with(fields: &[(usize, u32)]) -> Vec<u32> {
        let mut words = vec![0; INFO_WORDS];
        for &(offset, value) in fields {
            words[offset / 4] = value;
        }
        words
    }

    /// A request as a creature leaves one: the grid path never set, a live block, a stale one.
    /// Nothing is read until used; the grid path is never read; a stale field fails the step
    /// only when the step needs its block, and can be freed or replaced unread.
    #[test]
    fn a_requests_blocks_are_read_only_when_used() {
        let mut asked = Vec::new();
        let words = words_with(&[(GRID_PATH, 0xdead_beef), (POINT_PATH, 0x1000), (HEAD, 0x2000), (TAIL, 0x3000)]);
        let mut info = PathInfo::from_game(words, |f, at| {
            asked.push(f);
            (at == 0x1000).then(|| Block { at: Some(at), words: vec![7, 8] })
        })
        .unwrap();
        assert_eq!(asked, vec![POINT_PATH, HEAD, TAIL], "the grid path isn't read");
        assert!(info.has(GRID_PATH) && info.untouched(GRID_PATH));
        assert_eq!(info.block(POINT_PATH).unwrap().map(|b| b.words.clone()), Some(vec![7, 8]));
        assert!(!info.untouched(POINT_PATH));
        // HEAD couldn't be read: a step that needs it declines and names it.
        assert_eq!(info.block(HEAD), Err(Bad));
        assert_eq!(info.failed_load(), Some(HEAD));
        // TAIL freed without being read; the grid path replaced without being read.
        assert_eq!(info.release(TAIL), Some(0x3000));
        assert!(!info.has(TAIL));
        info.put(GRID_PATH, Some(Block::new(8).unwrap()));
        assert!(!info.untouched(GRID_PATH));
        assert_eq!(info.loaded(GRID_PATH).map(|b| b.words.len()), Some(2));
    }

    #[test]
    fn blocks_have_a_size_limit() {
        assert!(Block::new(MAX_BLOCK_BYTES).is_ok());
        assert_eq!(Block::new(MAX_BLOCK_BYTES + 1), Err(Bad));
        assert_eq!(Block::of(usize::MAX / 2, 4), Err(Bad));
        assert_eq!(PathInfo::from_game(vec![0; 3], |_, _| None), Err(Bad));
    }

    /// A search table the area (or a request's saved field) holds is cleared in place when it
    /// is at least a table long; a shorter live block (the field held something else) declines
    /// the step instead of being written past its end.
    #[test]
    fn a_search_table_must_be_whole() {
        let fresh = Block::cleared_table(None, 7).unwrap();
        assert_eq!((fresh.at, fresh.words.len()), (None, TABLE_WORDS));
        assert_eq!(&fresh.words[..8], &[0, 0, 7, 0, 0, 0, 7, 0]);
        assert_eq!(fresh.words[TABLE_WORDS - 2], 7);
        let kept = Block { at: Some(0x1000), words: vec![1; TABLE_WORDS + 4] };
        let cleared = Block::cleared_table(Some(kept), 7).unwrap();
        assert_eq!((cleared.at, cleared.words.len(), cleared.words[2], cleared.words[TABLE_WORDS]), (Some(0x1000), TABLE_WORDS + 4, 7, 1));
        let short = Block { at: Some(0x2000), words: vec![0; 16] };
        assert_eq!(Block::cleared_table(Some(short), 7), Err(Bad));
    }
}
