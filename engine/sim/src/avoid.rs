//! CAvoidCreature: the local dispatched a walking creature plots around another one
//! standing in its way (CAvoidCreature::PlotPathAroundCreature, from
//! WalkUpdateLocationDistance when finds a creature on the step), as
//! tsl-walkmesh lifts it (`Planner::avoid_begin`, `avoid_detour`, checked bit for bit against
//! the game's own code by walkmesh-reference) over the simulation's area: its walkmesh for the
//! hexagon's heights and TestDirectLine, its objects for the legs' tests, the factions for the
//! blocker's reputation toward the walker. The walker's k_def_pathfail01 runs where the engine
//! runs it.
//!
//! The engine's CAvoidCreature is a local of WalkUpdateLocationDistance whose +0 (the way round
//! first) comes from the walker's pathing record; the way round it ends with goes back.

use tsl_walkmesh::pathfind::{AreaScratch, AvoidBegin, AvoidRecord, AvoidWorld, Avoiding, Blocker, PathInfo, PathPoint, PathWorld, Planner, avoid_field};
use tsl_walkmesh::{Bad, Checked, Vec3};
use tsl_world::object::ObjectId;

use crate::script::{Observer, Runner};
use crate::server::SimArea;

const SLACK: f32 = 0.2;
/// The path-fail script PlotPathAroundCreature runs on the walker.
pub const PATH_FAIL_SCRIPT: &[u8] = tsl_walkmesh::pathfind::PATH_FAIL_SCRIPT;

/// The planner's view of the simulation for a dispatched.
struct AvoidSim<'a> {
    runner: &'a Runner,
    area: &'a SimArea,
}

impl PathWorld for AvoidSim<'_> {
    type Rooms = tsl_walkmesh::Area;
    type Objects = SimArea;

    fn rooms(&self) -> &tsl_walkmesh::Area {
        &self.area.walkmesh
    }

    fn objects(&self) -> &SimArea {
        self.area
    }

    fn surface_walk(&self, material: u32) -> Option<i32> {
        use crate::area::Walkmesh;
        self.area.walkmesh.walk(material)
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
        let c = self.area.creature(ObjectId(id))?;
        Some((c.pathfind.radius, c.data.object.position()))
    }

    fn creature_78(&self, id: u32) -> Option<u32> {
        self.area.creature(ObjectId(id)).map(|_| 1)
    }

    fn area_id(&self) -> Option<u32> {
        Some(self.area.header.id.0)
    }
}

impl AvoidWorld for AvoidSim<'_> {
    fn reputation(&mut self, of: u32, toward: u32) -> Checked<i32> {
        self.runner.reputation(of, toward).ok_or(Bad)
    }

    fn module_height(&mut self, point: Vec3) -> Checked<f32> {
        Ok(tsl_walkmesh::compute_height(&self.area.walkmesh, point, true, None)?.0)
    }
}

impl Runner {
    /// Runs one phase of PlotPathAroundCreature on the walker's request, put back after.
    fn avoid_phase<T>(&mut self, id: u32, phase: impl FnOnce(&mut Planner<'_, AvoidSim<'_>>) -> Checked<T>) -> Checked<T> {
        let info = self.server.state_mut(id).motion.path.as_mut().map(|p| std::mem::replace(&mut p.info, PathInfo::zeroed())).ok_or(Bad)?;
        let (result, info) = {
            let Some(area) = self.server.area.as_ref() else { return Err(Bad) };
            let mut world = AvoidSim { runner: self, area };
            let mut planner = Planner::new(&mut world, info, AreaScratch::default());
            let result = phase(&mut planner);
            (result, planner.info)
        };
        if let Some(p) = self.server.state_mut(id).motion.path.as_mut() {
            p.info = info;
        }
        result
    }

    /// CAvoidCreature::PlotPathAroundCreature for the walker `id` and the creature
    /// `blocker` in its way, the way round `backwards` first.
    /// 1: the path now goes round; 0: no way round (the walker's k_def_pathfail01 has run)
    /// -2: the path ends inside the hexagon. The way round it ends with.
    pub fn plot_path_around_creature(&mut self, id: u32, blocker: u32, backwards: bool, observer: &mut dyn Observer) -> (i32, bool) {
        let (Some(b), Some(c)) = (self.creature_of(blocker), self.creature_of(id)) else { return (0, backwards) };
        let avoiding = Avoiding {
            walker: id,
            facing: c.data.object.orientation(),
            blocker,
            blocker_position: b.data.object.position(),
            blocker_space: b.pathfind.personal_space,
            slack: SLACK,
            skip_identity: false,
        };
        // The record as WalkUpdateLocationDistance makes it.
        let mut record = AvoidRecord { words: [0; tsl_walkmesh::pathfind::AVOID_WORDS] };
        record.reset();
        record.set(avoid_field::BACKWARDS, u32::from(backwards));
        match self.avoid_phase(id, |p| p.avoid_begin(&avoiding)) {
            Ok(AvoidBegin::Hostile) => {
                self.action_script(PATH_FAIL_SCRIPT, id, observer);
                if self.commandable(id) {
                    return (0, backwards);
                }
            }
            Ok(AvoidBegin::Calm) => {}
            Err(_) => return (0, backwards),
        }
        let Ok(end) = self.avoid_phase(id, |p| p.avoid_detour(&mut record, &avoiding)) else { return (0, backwards) };
        if end.path_fail {
            self.action_script(PATH_FAIL_SCRIPT, id, observer);
        }
        (end.code, record.u(avoid_field::BACKWARDS) != 0)
    }


    /// GetReputation (tsl-nwscript's commands::factions) of `target` towards `source`.
    pub fn reputation(&self, target: u32, source: u32) -> Option<i32> {
        tsl_nwscript::commands::factions::reputation(&self.server.factions, &RunnerObjects(self), target, source, -1, 0)
    }
}

/// The simulation's objects as reputation reads them (host.rs's SimObjects, over the runner).
struct RunnerObjects<'a>(&'a Runner);

impl tsl_nwscript::commands::factions::Objects for RunnerObjects<'_> {
    fn exists(&self, id: u32) -> Option<bool> {
        Some(self.0.object_kind(id).is_some())
    }

    fn creator(&self, id: u32) -> Option<Option<u32>> {
        Some(match self.0.thing(id) {
            Some(crate::area::Thing::AreaOfEffect(a)) => Some(a.creator),
            _ => None,
        })
    }

    fn faction(&self, id: u32) -> Option<Option<i32>> {
        use crate::area::Thing;
        Some(match self.0.thing(id) {
            Some(Thing::Creature(c)) => Some(c.data.stats.faction as i32),
            Some(Thing::Door(d)) => Some(d.faction as i32),
            Some(Thing::Encounter(e)) => Some(e.faction as i32),
            Some(Thing::Placeable(p)) => Some(p.faction as i32),
            Some(Thing::Trigger(t)) => Some(t.faction as i32),
            _ => None,
        })
    }

    fn creature(&self, id: u32) -> Option<Option<bool>> {
        Some(self.0.creature_of(id).map(|_| self.0.party_member(id)))
    }

    fn faction_holder(&self, id: u32) -> Option<bool> {
        use crate::area::Thing;
        Some(matches!(self.0.thing(id), Some(Thing::Placeable(_) | Thing::Encounter(_) | Thing::Door(_) | Thing::Trigger(_))))
    }
}

