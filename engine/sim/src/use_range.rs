use tsl_walkmesh::pathfind::field;
use tsl_walkmesh::use_range::{self as lift, Detail, Door, Placeable, Trigger, TriggerShape, UseMesh, UseObject, UseRangeWorld, UseRequest, UseWalker};
use tsl_walkmesh::{Bad, Checked, Placement, Vec3, Walker};
use tsl_world::ObjectId;

use crate::area::{ObjectWalkmesh, Thing, Walkmesh as _};
use crate::script::Runner;
use crate::server::SimArea;

/// The walker `id` and the simulation, as the standalone use ranges read them.
pub struct SimUse<'a> {
    runner: &'a Runner,
    id: u32,
}

impl<'a> SimUse<'a> {
    /// None when `id` is not a creature of the area.
    pub fn new(runner: &'a Runner, id: u32) -> Option<SimUse<'a>> {
        runner.creature_of(id)?;
        Some(SimUse { runner, id })
    }

    fn area(&self) -> Checked<&'a SimArea> {
        self.runner.server.area.as_ref().ok_or(Bad)
    }

    fn walker_path(&self) -> Option<&'a crate::path::PathRequest> {
        self.runner.server.state(self.id).and_then(|s| s.motion.path.as_ref())
    }

    /// A door's or placeable's walkmesh as the use positions read it.
    fn mesh(&self, mesh: &tsl_formats::bwm::Walkmesh, position: Vec3, orientation: [u32; 4]) -> UseMesh {
        UseMesh {
            world_space: mesh.mesh_type != 0,
            placement: Placement { position, offset: mesh.position, orientation: orientation.map(f32::from_bits) },
            use_positions: mesh.use_positions,
        }
    }
}

impl UseRangeWorld for SimUse<'_> {
    type Rooms = tsl_walkmesh::Area;
    type Objects = SimArea;
    type Statics = SimArea;

    fn rooms(&self) -> Checked<&tsl_walkmesh::Area> {
        Ok(&self.area()?.walkmesh)
    }

    fn objects(&self) -> Checked<&SimArea> {
        self.area()
    }

    fn statics(&self) -> Checked<&SimArea> {
        self.area()
    }

    fn surface_walk(&self, material: u32) -> Option<i32> {
        self.area().ok()?.walkmesh.walk(material)
    }

    fn walker(&self) -> UseWalker {
        let position = self.runner.thing(self.id).map_or([0.0; 3], |t| t.object().position());
        UseWalker { id: self.id, area: self.runner.server.area_id(), position }
    }

    /// The creature's CPathfindInformation: the radius, the range to add when the target
    /// is the request's goal and the goal's object (OBJECT_INVALID unless a walk
    /// set it).
    fn request(&self) -> UseRequest {
        match self.walker_path() {
            Some(p) => UseRequest { radius: p.info.f(field::RADIUS), goal_range: p.info.f(0x0c), goal: p.info.u(0x38) },
            None => UseRequest { radius: self.runner.creature_of(self.id).map_or(0.0, |c| c.pathfind.radius), goal_range: 0.0, goal: lift::INVALID },
        }
    }

    fn safe_walker(&self) -> Walker {
        match self.walker_path() {
            Some(p) => p.info.walker(),
            None => self.runner.creature_of(self.id).map(|c| c.pathfind).unwrap_or_else(|| Walker::new(self.id, 0.4, 0.4, 1.0)),
        }
    }

    fn has_effect(&self, effect: u16) -> Checked<bool> {
        Ok(self.runner.creature_of(self.id).ok_or(Bad)?.data.effects.iter().any(|e| e.kind == effect))
    }

    /// The area's walking creature is not kept here.
    fn set_walking_creature(&mut self) {}

    fn object(&self, id: u32) -> Checked<Option<UseObject>> {
        let Some(thing) = self.runner.thing(id) else { return Ok(None) };
        let area = self.runner.server.area_id();
        let o = thing.object();
        let (position, kind) = (o.position(), crate::host::thing_kind(thing));
        let detail = match thing {
            Thing::Creature(_) => Detail::Creature { request: true },
            Thing::Trigger(t) => Detail::Trigger(Some(Trigger { transition: t.is_transition != 0, shape: TriggerShape { trap: t.is_trap != 0, position, corners: t.indices.len() as i32 } })),
            Thing::Placeable(p) => {
                let mesh = match self.area()?.walkmeshes.get(&p.object.id) {
                    Some(ObjectWalkmesh::Placeable(Some(m))) => self.mesh(m, position, p.orientation_quaternion),
                    // A placeable without a walkmesh: its use positions are the origin of its own
                    // frame, which LocalToWorld puts at its position.
                    _ => UseMesh { world_space: false, placement: Placement { position, offset: [0.0; 3], orientation: [1.0, 0.0, 0.0, 0.0] }, use_positions: [[0.0; 3]; 2] },
                };
                let precise = tsl_world::rules::int_or(&self.runner.server.rules, tsl_world::rules::Table::Placeables, p.appearance as i32, "PreciseUse", 0) == 1;
                Detail::Placeable(Some(Placeable { precise_use: precise, corpse: p.is_corpse != 0, position, mesh }))
            }
            Thing::Door(d) => Detail::Door(Some(Door { animation: d.object.animation, precise_use: d.precise_use != 0, locked: d.locked != 0 })),
            _ => Detail::Other,
        };
        Ok(Some(UseObject { id, kind, area, position, detail }))
    }

    fn object_exists(&self, id: u32) -> bool {
        self.runner.thing(id).is_some()
    }

    fn door_mesh(&self, door: u32, slot: usize) -> Checked<UseMesh> {
        let Some(Thing::Door(d)) = self.runner.thing(door) else { return Err(Bad) };
        let Some(ObjectWalkmesh::Door(meshes)) = self.area()?.walkmeshes.get(&ObjectId(door)) else { return Err(Bad) };
        let mesh = meshes.get(slot).and_then(|m| m.as_ref()).ok_or(Bad)?;
        Ok(self.mesh(mesh, d.object.position(), d.orientation_quaternion))
    }

    fn trigger_corner(&self, trigger: u32, k: usize) -> Checked<Vec3> {
        let Some(Thing::Trigger(t)) = self.runner.thing(trigger) else { return Err(Bad) };
        let index = t.indices.get(k).copied().flatten().ok_or(Bad)? as usize;
        Ok(t.points.get(index).ok_or(Bad)?.map(f32::from_bits))
    }

    fn trap_range(&self) -> Checked<Option<f32>> {
        Ok(Some(crate::trigger::trap_radius(&self.runner.server.rules)))
    }

    fn in_trigger(&self, trigger: u32, position: Vec3) -> Checked<u32> {
        let Some(Thing::Trigger(t)) = self.runner.thing(trigger) else { return Err(Bad) };
        Ok(u32::from(crate::trigger::in_trigger(t, position, crate::trigger::trap_radius(&self.runner.server.rules))?))
    }

    /// Only the list mode asks, which tsl-sim's callers never use (GetIsInUseRange(target, extra, 0, 0)).
    fn see_through(&self, _id: u32) -> Checked<Option<bool>> {
        Ok(None)
    }
}

/// A door's use point and range facts for the walker `creature` (tsl-walkmesh's `door_use`): None
/// for a door that is not there or a creature that is not.
pub fn door_use(runner: &Runner, creature: u32, door: u32) -> Option<lift::DoorUse> {
    let mut world = SimUse::new(runner, creature)?;
    lift::door_use(&mut world, door).ok().flatten()
}

/// A placeable's nearest action point and use ranges (both `flag5 = false` and `flag5 = true`)
/// for the walker `creature`: None when either object is absent or not a placeable.
pub fn placeable_use(runner: &Runner, creature: u32, placeable: u32) -> Option<([f32; 3], f32, f32)> {
    if !matches!(runner.thing(placeable), Some(Thing::Placeable(_))) {
        return None;
    }
    let mut world = SimUse::new(runner, creature)?;
    let u0 = lift::get_use_range(&mut world, placeable, false, false).ok()?;
    let u1 = lift::get_use_range(&mut world, placeable, true, false).ok()?;
    let point = u0.point.or(u1.point)?;
    Some((point, u0.range, u1.range))
}

impl Runner {
    /// The use point and range CSWSCreature::GetUseRange gives `creature` for
    /// `target` (tsl-walkmesh's lift over the simulation: `SimUse`): None for a target that is
    /// not there, or a query the
    /// lift declines.
    pub fn use_range(&self, creature: u32, target: u32) -> Option<(Vec3, f32)> {
        let mut world = SimUse::new(self, creature)?;
        let used = lift::get_use_range(&mut world, target, false, false).ok()?;
        used.point.map(|p| (p, used.range))
    }

    /// CSWSCreature::GetIsInUseRange(target, extra, 0, 0), tsl-walkmesh's lift over the
    /// simulation: in the same area, a transition trigger by whether the creature stands in it
    /// else the use point in sight from the creature's eyes and within the range plus `extra`
    /// plus 0.1, seen from above.
    pub fn in_use_range(&self, creature: u32, target: u32, extra: f32) -> bool {
        let Some(mut world) = SimUse::new(self, creature) else { return false };
        lift::get_is_in_use_range(&mut world, target, extra, 0, false).is_ok_and(|answer| answer != 0)
    }
}
