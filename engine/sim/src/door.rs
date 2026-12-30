//! Doors opening and closing (CSWSDoor's open and close events). Opening or closing changes a
//! door's current state and its animation at once; the state that decides its walkmesh
//! follows only when the client's animation of it reaches its "door" event
//! or ends: `commit_door`.

use tsl_world::object_life::door;
use tsl_world::{INVALID, ObjectId};

use crate::area::{Area, Thing};

/// CSWSDoor and values: closed, open one way, open the other, and the state of
/// a door without a visible model.
pub const CLOSED: u8 = 0;
pub const OPEN_FRONT: u8 = 1;
pub const OPEN_BACK: u8 = 2;

impl<W> Area<W> {
    /// CSWSDoor::OpenDoor: object_life's lift over the area, the opener a position
    /// (`opener`: None, no such object): open state 1 when the opener stands on the side the door
    /// faces, else 2 (3 for a door without a visible model), keeping OpenState; the linked door
    /// (GetIsLinked: LinkedToFlags 1 or 2; lookup of LinkedTo, here the first
    /// object of the area with that tag) the same when it is a door. Returns the state set. OnOpen
    /// is run.rs's (`door_event`, the standalone flow's last call); the opener's id isn't kept.
    pub fn open_door(&mut self, door: ObjectId, opener: Option<[f32; 3]>) -> Option<u8> {
        let Some(Thing::Door(d)) = self.objects.get(&door) else { return None };
        let mut d = (**d).clone();
        let mut life = door::DoorLife::default();
        let mut env = AreaDoors { area: self, opener };
        door::open_door(&mut d, &mut life, &mut env, INVALID.0);
        let set = d.current_open_state;
        if let Some(Thing::Door(slot)) = self.objects.get_mut(&door) {
            **slot = d;
        }
        Some(set)
    }

    /// CSWSDoor's close event (6): current state 0 (3 without a visible model), OpenState kept,
    /// and the same for the linked door. (Its OnClosed script isn't modelled.)
    pub fn close_door(&mut self, door: ObjectId) -> Option<u8> {
        let Some(Thing::Door(d)) = self.objects.get_mut(&door) else { return None };
        d.set_open_state(CLOSED, true);
        let set = d.current_open_state;
        if let Some(linked) = self.linked_door(door)
            && let Some(Thing::Door(l)) = self.objects.get_mut(&linked)
        {
            l.set_open_state(CLOSED, true);
        }
        Some(set)
    }

    /// (MoveNextDoorState, when the client's animation of the door reaches its
    /// "door" event or ends): object_life's lift; OpenState becomes the current state, which
    /// switches the walkmesh the door's static box tests. Returns whether it changed. When a door
    /// commits closed (`open_state == 0`), any creature caught inside the door's closed footprint
    /// is gently nudged to the nearest safe location so nobody is ever trapped inside a closed door.
    pub fn commit_door(&mut self, door: ObjectId) -> bool {
        let Some(Thing::Door(d)) = self.objects.get_mut(&door) else { return false };
        let changed = door::commit_open_state(d, &door::DoorLife::default(), &mut NoClearing);
        let closed_now = changed && d.open_state == CLOSED;
        if closed_now
            && let Some(sb) = self.statics.iter().find(|b| b.id == door.0).copied()
        {
            let caught: Vec<(ObjectId, [f32; 3], tsl_walkmesh::Walker)> = self
                .list
                .iter()
                .filter_map(|&cid| {
                    let Thing::Creature(c) = self.objects.get(&cid)? else { return None };
                    if c.passed_over() {
                        return None;
                    }
                    let p = c.data.object.position();
                    let r = c.pathfind.radius.max(0.25);
                    let in_xy = p[0] + r >= sb.min[0]
                        && p[0] - r <= sb.max[0]
                        && p[1] + r >= sb.min[1]
                        && p[1] - r <= sb.max[1]
                        && p[2] + c.pathfind.height >= sb.min[2]
                        && p[2] <= sb.max[2] + 0.5;
                    in_xy.then_some((cid, p, c.pathfind))
                })
                .collect();
            let mut nudges = Vec::new();
            for (cid, pos, walker) in caught {
                let overlaps_door = !tsl_walkmesh::Statics::walkmesh_clear(
                    &*self,
                    door.0,
                    pos,
                    [pos[0] + 0.01, pos[1] + 0.01, pos[2]],
                    pos[2] - 0.1,
                    pos[2] + walker.height + 0.1,
                    walker.radius,
                    None,
                )
                .unwrap_or(true);
                if overlaps_door {
                    let door_pos = self.objects.get(&door).map(|t| t.object().position()).unwrap_or(pos);
                    let mut out_dir = [pos[0] - door_pos[0], pos[1] - door_pos[1], 0.0];
                    let len = (out_dir[0] * out_dir[0] + out_dir[1] * out_dir[1]).sqrt();
                    if len > 1e-4 {
                        out_dir[0] /= len;
                        out_dir[1] /= len;
                    } else if let Some(Thing::Door(d)) = self.objects.get(&door) {
                        out_dir = d.object.orientation();
                    }
                    let push = [pos[0] + out_dir[0] * (walker.radius + 0.6), pos[1] + out_dir[1] * (walker.radius + 0.6), pos[2]];
                    nudges.push((cid, push, walker));
                }
            }
            for (cid, target, walker) in nudges {
                let clear = tsl_walkmesh::Statics::walkmesh_clear(
                    &*self,
                    door.0,
                    target,
                    [target[0] + 0.01, target[1] + 0.01, target[2]],
                    target[2] - 0.1,
                    target[2] + walker.height + 0.1,
                    walker.radius,
                    None,
                )
                .unwrap_or(false);
                if clear {
                    let at = [target[0], target[1], target[2]];
                    self.set_position(cid, at.map(f32::to_bits), true);
                }
            }
        }
        changed
    }

    /// : the door `door` is linked to, when LinkedToFlags is 1 or 2.
    pub(crate) fn linked_door(&self, door: ObjectId) -> Option<ObjectId> {
        let Some(Thing::Door(d)) = self.objects.get(&door) else { return None };
        if !door::is_linked(d) || d.linked_to.is_empty() {
            return None;
        }
        let tag = d.linked_to.to_ascii_lowercase();
        self.list.iter().copied().find(|id| *id != door && matches!(self.objects.get(id), Some(Thing::Door(o)) if o.object.tag == tag))
    }
}

/// OpenDoor's calls over the area.
struct AreaDoors<'a, W> {
    area: &'a mut Area<W>,
    opener: Option<[f32; 3]>,
}

impl<W> door::Doors for AreaDoors<'_, W> {
    fn object_position(&mut self, _: u32) -> Option<[f32; 3]> {
        self.opener
    }

    fn is_door(&mut self, id: u32) -> bool {
        matches!(self.area.objects.get(&ObjectId(id)), Some(Thing::Door(_)))
    }

    /// The module's tag table's first holder of the tag : the area's
    /// first object with it, the door itself included.
    fn find_by_tag(&mut self, tag: &[u8]) -> u32 {
        let tag = tag.to_ascii_lowercase();
        self.area.list.iter().copied().find(|id| self.area.objects.get(id).is_some_and(|t| t.object().tag == tag)).map_or(INVALID.0, |id| id.0)
    }

    fn object_exists(&mut self, id: u32) -> bool {
        self.area.objects.contains_key(&ObjectId(id))
    }

    fn is_door_object(&mut self, id: u32) -> bool {
        self.is_door(id)
    }

    fn set_open_state(&mut self, id: u32, state: u8, keep: bool) {
        if let Some(Thing::Door(l)) = self.area.objects.get_mut(&ObjectId(id)) {
            l.set_open_state(state, keep);
        }
    }

    /// OnOpen: run.rs runs it (`door_event`).
    fn run_script(&mut self, _: usize) {}
}

/// area: the creatures in the box aren't moved.
struct NoClearing;

impl door::Commit for NoClearing {
    fn in_area(&mut self) -> bool {
        true
    }
    fn clear_box(&mut self, _: [f32; 3], _: [f32; 3], _: [f32; 3], _: bool) {}
}
