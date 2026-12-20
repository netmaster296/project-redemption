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
    /// switches the walkmesh the door's static box tests. Returns whether it changed. (When it
    /// changes to other than 3, moves creatures out of the door's box: not modelled.)
    pub fn commit_door(&mut self, door: ObjectId) -> bool {
        let Some(Thing::Door(d)) = self.objects.get_mut(&door) else { return false };
        door::commit_open_state(d, &door::DoorLife::default(), &mut NoClearing)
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
