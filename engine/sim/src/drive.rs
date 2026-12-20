//! The client's drive messages (6/0x1d, 6/0x21) reach it through inputs.rs: tsl-net's
//! `drive_control` queues the action (`Runner::add_drive_action`), `abort_drive_control` sets
//! the running drive's steps left to 0 (`Runner::abort_drive`).
//!
//! What the simulation answers itself:
//! - the area's walking creature, which TestDirectLine tests creatures as: the game's
//! is whoever last set it (a pathfinder step, a safe location: often another creature); the
//! simulation doesn't track it and uses the driver's own request
//! - (no backward key, running walks): not loaded; 0
//! - BumpFriends: not modelled (as the walk's); TerminateClientSidePath and AutoCloseGUIPanels:
//! no client.

use tsl_nwscript::commands::actions::{Outcome, kind};
use tsl_walkmesh::drive::{self as lift, DriveAction, DriveNode, DriveWorld};
use tsl_walkmesh::pathfind::field;
use tsl_walkmesh::{Checked, Vec3, Walker};
use tsl_world::ObjectId;

use crate::actions::{Node, Param};
use crate::area::Thing;
use crate::script::{Observer, Runner};
use crate::server::SimArea;
use crate::subarea::Crossing;

/// tsl-walkmesh's drive over the simulation, for the creature `id` (of the area).
pub struct DriveSim<'a> {
    pub runner: &'a mut Runner,
    pub observer: &'a mut dyn Observer,
    pub id: u32,
}

impl DriveSim<'_> {
    fn area(&self) -> &SimArea {
        self.runner.server.area.as_ref().expect("the drive runs for a creature of the area")
    }

    fn info_block(&self) -> Option<&crate::path::PathRequest> {
        self.runner.server.state(self.id)?.motion.path.as_ref()
    }
}

impl DriveWorld for DriveSim<'_> {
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

    fn dead(&mut self) -> u32 {
        u32::from(self.runner.get_dead(self.id))
    }

    fn party_member(&mut self) -> bool {
        self.runner.party_member(self.id)
    }

    fn current_hit_points(&mut self) -> i16 {
        self.runner.current_hp(self.id).unwrap_or(0)
    }

    fn in_area(&mut self) -> bool {
        self.runner.thing(self.id).is_some()
    }

    fn id(&mut self) -> u32 {
        self.id
    }

    fn area_id(&mut self) -> u32 {
        self.area().header.id.0
    }

    fn position(&mut self) -> Vec3 {
        self.runner.thing(self.id).map_or([0.0; 3], |t| t.object().position())
    }

    fn facing(&mut self) -> Vec3 {
        self.runner.thing(self.id).map_or([0.0; 3], |t| t.object().orientation())
    }

    fn animation(&mut self) -> u32 {
        self.runner.server.state(self.id).map_or(10000, |s| s.motion.animation)
    }

    fn elapsed(&mut self) -> u32 {
        self.runner.server.state(self.id).map_or(0, |s| s.motion.elapsed)
    }

    fn flag_ff0(&mut self) -> u32 {
        0
    }

    fn factor(&mut self) -> f32 {
        self.runner.server.state(self.id).map_or(1.0, |s| s.motion.drive_factor)
    }

    fn set_factor(&mut self, factor: f32) {
        self.runner.server.state_mut(self.id).motion.drive_factor = factor;
    }

    fn set_driving(&mut self, value: u32) {
        self.runner.server.state_mut(self.id).motion.driving = value;
    }

    fn walk_speed(&mut self) -> f32 {
        self.runner.speed(self.id, false)
    }

    fn run_speed(&mut self) -> f32 {
        self.runner.speed(self.id, true)
    }

    fn info(&self, offset: usize) -> u32 {
        self.info_block().map_or(0, |p| p.info.u(offset))
    }

    fn set_info(&mut self, offset: usize, value: u32) {
        if let Some(p) = self.runner.server.state_mut(self.id).motion.path.as_mut() {
            p.info.set(offset, value);
        }
    }

    fn drive_point(&mut self) -> Checked<Option<[f32; 2]>> {
        let Some(p) = self.info_block() else { return Ok(None) };
        match p.info.loaded(field::SMOOTH) {
            None => Ok(None),
            Some(block) => Ok(Some([block.f(0)?, block.f(1)?])),
        }
    }

    fn set_drive_point(&mut self, point: [f32; 2]) {
        if let Some(p) = self.runner.server.state_mut(self.id).motion.path.as_mut() {
            crate::walk::set_waypoints(p, &[point]);
        }
    }

    /// Not tracked here: the driver's own request (see the module's notes).
    fn area_walker(&mut self) -> Option<Walker> {
        let w = |o: usize| self.info(o);
        Some(Walker {
            id: w(field::CREATURE),
            ignore: [w(field::IGNORE), w(field::IGNORE + 4)],
            radius: f32::from_bits(w(field::RADIUS)),
            personal_space: f32::from_bits(w(field::PERSONAL_SPACE)),
            height: f32::from_bits(w(field::HEIGHT)),
            skip_creatures: w(field::SKIP_CREATURES) != 0,
            object: w(field::OBJECT),
        })
    }

    fn area_walker_is_own(&mut self) {}

    fn set_position(&mut self, position: Vec3) {
        self.runner.set_position(self.id, position);
    }

    fn set_orientation(&mut self, facing: Vec3) {
        if let Some(Thing::Creature(c)) = self.runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(self.id))) {
            c.data.object.set_orientation(facing.map(f32::to_bits));
        }
    }

    fn set_animation(&mut self, animation: u32) {
        self.runner.set_animation(self.id, animation, &mut *self.observer);
    }

    fn creature_exists(&mut self, id: u32) -> bool {
        self.runner.creature_of(id).is_some()
    }

    /// CSWSCreature::BumpFriends(friend, from, to): tsl-walkmesh's lift (move_checks.rs
    /// `SimBump`); the drive reads no answer, and one the simulation can't give is passed over.
    fn bump_friends(&mut self, friend: u32, from: Vec3, to: Vec3) {
        let _ = self.runner.bump_friends(self.id, friend, from, to);
    }

    /// The client's path: no client.
    fn terminate_client_path(&mut self, _path: u32) {}

    fn queue_drive(&mut self, group: u16, params: [u32; 7]) {
        let [x, y, rest @ ..] = params;
        let mut list = vec![Param::Float(f32::from_bits(x)), Param::Float(f32::from_bits(y))];
        list.extend(rest.iter().map(|&v| Param::Int(v as i32)));
        self.runner.queue_mut(self.id).add(kind::DRIVE, group, list);
    }

    /// The client's GUI panels: no client.
    fn close_gui_panels(&mut self) {}

    /// UpdateSubareasOnMoveTo(from, to, 0, null, 1): the crossing worked out, with transitions.
    fn update_subareas(&mut self, from: Vec3, to: Vec3) {
        self.runner.update_subareas_on_move(self.id, from, to, Crossing::Walked, true);
    }

    fn door_crossed(&mut self, from: Vec3, to: Vec3) -> Checked<u32> {
        let area = self.area();
        Ok(lift::door_crossed(area, from, to, |id| match area.objects.get(&ObjectId(id)) {
            Some(Thing::Door(d)) => Some((d.object.position(), d.object.orientation())),
            _ => None,
        }))
    }

    fn door(&mut self, id: u32) -> Option<(bool, u8)> {
        match self.runner.thing(id) {
            Some(Thing::Door(d)) => Some((matches!(d.linked_to_flags, 1 | 2), d.open_state)),
            _ => None,
        }
    }

    fn post_clicked(&mut self, creature: u32, door: u32) {
        self.runner.post_script_event(creature, door, crate::events::script_event::CLICKED, vec![creature]);
    }
}

impl Runner {
    /// CSWSCreature::AIActionDrive for `id` on `node`: tsl-walkmesh's lift over the
    /// simulation; the node's steps left and fresh flag written back as the handler writes them.
    pub fn ai_drive(&mut self, id: u32, node: &mut Node, observer: &mut dyn Observer) -> Outcome {
        if self.server.area.is_none() || self.motion_ready(id).is_none() {
            return Outcome::Failed;
        }
        let mut drive = DriveNode { group: node.group, params: std::array::from_fn(|i| node.word(i)) };
        let before = drive.params;
        let answer = {
            let mut world = DriveSim { runner: self, observer, id };
            lift::ai_action_drive(&mut world, &mut drive)
        };
        for (i, (now, was)) in drive.params.iter().zip(before).enumerate() {
            if *now != was {
                node.set_word(i, *now);
            }
        }
        match answer {
            Ok(1) => Outcome::InProgress,
            Ok(2) => Outcome::Complete,
            _ => Outcome::Failed,
        }
    }

    /// CSWSCreature::AddDriveAction on `id` with the drive message's arguments: queued
    /// (1) unless the creature is in no area (0).
    pub fn add_drive_action(&mut self, id: u32, action: DriveAction, observer: &mut dyn Observer) -> u32 {
        if self.server.area.is_none() || self.thing(id).is_none() {
            return 0;
        }
        let mut world = DriveSim { runner: self, observer, id };
        u32::from(lift::add_drive_action(&mut world, action))
    }

    /// AbortDriveControl's write: the head action's (a drive's steps left) set to 0.
    pub fn abort_drive(&mut self, id: u32, value: u32) {
        if let Some(n) = self.server.state_mut(id).actions.nodes.front_mut() {
            n.set_word(lift::param::STEPS, value);
        }
    }
}
