//! Area transitions: where a Type 1 trigger or a linked door leads, what
//! the server decides when the party's leader walks into one (CSWSTrigger::EventHandler's event
//! 0xc and CSWSDoor::EventHandler's 0x1e), and where the party stands in the module it leads
//! to (CServerExoAppInternal::MovePlayerToArea and CSWPartyTable::PositionParty).
//!
//! The engine follows a link only to another module: both handlers do nothing without a
//! LinkedToModule (KOTOR II has no NW_G0_Transition script for the rest), so a LinkedTo in
//! the same module is a script's business. With one, the first event marks the area's
//! transition pending (a new id), fades the screen for half a second, pauses the game and
//! posts the same event again 500 ms later; that second event, still pending with the same
//! id and the creature alive, has the server load LinkedToModule at its next main loop
//! (StartNewModule), the player starting at the waypoint tagged LinkedTo.

use tsl_walkmesh::Vec3;
use tsl_world::object::{self, Object};
use tsl_world::{Door, ObjectId, Trigger};

use crate::area::{Area, Walkmesh};

/// Where a transition leads: the module the server loads (LinkedToModule, CServerExoAppInternal
/// ) and the tag of the waypoint the player starts at there, both
/// lowercased.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub module: String,
    pub tag: Vec<u8>,
}

impl Destination {
    /// A trigger's or door's link, when the engine follows it: only with a LinkedToModule (the
    /// handlers' strlen test).
    pub fn of(linked_to: &[u8], linked_to_module: &[u8]) -> Option<Destination> {
        let module = &linked_to_module[..linked_to_module.iter().position(|&b| b == 0).unwrap_or(linked_to_module.len())];
        if module.is_empty() {
            return None;
        }
        Some(Destination { module: String::from_utf8_lossy(module).to_ascii_lowercase(), tag: linked_to.to_ascii_lowercase() })
    }
}

/// A trigger or door as a transition: whether it is one (a trigger's Type 1, a door's
/// GetIsLinked, LinkedToFlags 1 or 2), and its link.
#[derive(Clone, Copy, Debug)]
pub struct Link<'a> {
    pub transition: bool,
    pub linked_to: &'a [u8],
    pub linked_to_module: &'a [u8],
}

impl<'a> Link<'a> {
    pub fn trigger(t: &'a Trigger) -> Link<'a> {
        Link { transition: t.is_transition != 0, linked_to: &t.linked_to, linked_to_module: &t.linked_to_module }
    }

    /// CSWSDoor::GetIsLinked: LinkedToFlags 1 or 2.
    pub fn door(d: &'a Door) -> Link<'a> {
        Link { transition: matches!(d.linked_to_flags, 1 | 2), linked_to: &d.linked_to, linked_to_module: &d.linked_to_module }
    }
}

/// The creature an event names (its object 0), as the handlers ask about it: the player's own
/// character, the party's leader (CSWPartyTable::GetIsLeader), dead (GetDead), in the
/// party and its current hit points (GetCurrentHitPoints).
#[derive(Clone, Copy, Debug)]
pub struct Traveller {
    pub id: ObjectId,
    pub player: bool,
    pub leader: bool,
    pub dead: bool,
    pub party: bool,
    pub hit_points: i16,
}

/// CSWSArea's transition state: pending, the last id handed out and the
/// pending one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pending {
    pub pending: bool,
    pub last_id: u8,
    pub id: u8,
}

impl Pending {
    /// CSWSArea::GetNextTransitionPendingID: the next id, never 0.
    pub fn next_id(&mut self) -> u8 {
        self.last_id = self.last_id.wrapping_add(1);
        if self.last_id == 0 {
            self.last_id = 1;
        }
        self.last_id
    }

    /// CSWSArea::SetTransitionPending, which also turns the client's input off while
    /// pending.
    pub fn set(&mut self, pending: bool, id: u8) {
        self.pending = pending;
        self.id = id;
    }
}

/// What a transition event does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not a transition: the handler's other work (a trigger's trap or OnEnter, a door's
    /// OnClick).
    Other,
    /// Nothing (no such creature, a GUI up, no LinkedToModule, not the leader, an old id).
    Nothing,
    /// "k_trg_transfail" runs with the creature as OBJECT_SELF: someone in the party is down
    /// (CSWParty::IsPartyTogether: the player and every party member at 1 hit point or more).
    PartyApart,
    /// The transition starts: the area pending with `id`, a half-second fade, the game paused,
    /// and the same event posted to the trigger or door again in 500 ms carrying `id`.
    Starting { id: u8 },
    /// The server loads the destination at its next main loop; the area no longer pending.
    Go(Destination),
    /// The creature died meanwhile: the fade stopped, the area no longer pending.
    Stopped,
}

/// The transition part of CSWSTrigger::EventHandler's event 0xc (entered) and
/// CSWSDoor::EventHandler's 0x1e (clicked) on `link`, in an area with `pending` state.
/// `traveller` is the event's creature (None: GetCreatureByGameObjectID found none)
/// `gui_busy` the in-game GUI's (a panel up), `together` IsPartyTogether, and `id` the
/// pending id the event carries (a trigger's integer 1, a door's integer 0: 0 on the first).
pub fn on_event(link: &Link, traveller: Option<&Traveller>, gui_busy: bool, together: bool, id: u8, pending: &mut Pending) -> Outcome {
    if !link.transition {
        return Outcome::Other;
    }
    let Some(t) = traveller.filter(|_| !gui_busy) else {
        pending.set(false, 0);
        return Outcome::Nothing;
    };
    let Some(destination) = Destination::of(link.linked_to, link.linked_to_module) else { return Outcome::Nothing };
    if !pending.pending {
        if !t.player && !t.leader {
            return Outcome::Nothing;
        }
        if !together {
            return Outcome::PartyApart;
        }
        let id = pending.next_id();
        pending.set(true, id);
        return Outcome::Starting { id };
    }
    if id != pending.id {
        return Outcome::Nothing;
    }
    pending.set(false, 0);
    if t.dead || (t.party && t.hit_points < 1) { Outcome::Stopped } else { Outcome::Go(destination) }
}

/// CSWSModule::GetWaypoint (FindObjectByTagTypeOrdinal(tag, waypoint, 0)): the first waypoint
/// of `tags` (in the module's order) whose tag is `tag`, ignoring case.
pub fn start_waypoint<'a>(tags: impl Iterator<Item = &'a Vec<u8>>, tag: &[u8]) -> Option<usize> {
    let mut tags = tags;
    tags.position(|t| t.eq_ignore_ascii_case(tag))
}

/// CServerExoAppInternal::MovePlayerToArea's start: the waypoint tagged `tag` (its position, and
/// its facing for the player), else where the player was going (module.ifo's entry point for
/// a module loaded fresh, facing its entry direction).
pub fn arrival<'a>(waypoints: impl Iterator<Item = &'a Object>, tag: &[u8], entry: (Vec3, Vec3)) -> (Vec3, Vec3) {
    let waypoints: Vec<&Object> = waypoints.collect();
    match start_waypoint(waypoints.iter().map(|w| &w.tag), tag) {
        Some(at) => (waypoints[at].position(), waypoints[at].orientation()),
        None => entry,
    }
}

pub const FORMATION: [Vec3; 2] = [[1.5, -0.7, 0.0], [-1.5, 0.8, 0.0]];
/// The third follower's offset.
pub const FORMATION_THIRD: Vec3 = [0.0, 0.0, 0.0];

/// How far ComputeSafeLocation looks around the start point for the player, and around a
/// follower's place for it.
pub const PLAYER_SEARCH: f32 = 20.0;
pub const FOLLOWER_SEARCH: f32 = 10.0;

/// Where follower `slot` (0 or 1) goes around a leader at `leader` facing `facing`: the slot's
/// offset turned by the leader's yaw (Yaw: atan2(-x, y) in degrees, then DegToRad, a quaternion
/// about +z, its rotation matrix) and added to the leader's position (before
/// ComputeSafeLocation). Its float steps are tsl-party's `position::follower_spot` (the rotation is checked against the
/// x87 instructions in tsl-party's tests/x87_position.rs; the CRT's trigonometry is not).
pub fn follower_spot(leader: Vec3, facing: Vec3, slot: usize) -> Vec3 {
    follower_spot_at(FORMATION[slot.min(1)], leader, facing)
}

/// `follower_spot` for a given formation offset (the client's, which InvertFormation changes).
pub fn follower_spot_at(offset: Vec3, leader: Vec3, facing: Vec3) -> Vec3 {
    // PositionParty's own steps (tsl-party's position.rs: Yaw, DegToRad, the quaternion about +z,
    // the rotation matrix as the instructions evaluate it, the follow origin added); the follow
    // data's yaw after the reset is the leader's.
    tsl_party::position::follower_spot(leader, offset, tsl_party::position::yaw(facing))
}

impl<W: Walkmesh> Area<W> {
    /// MovePlayerToArea's placement of the player's creature at `start`: ComputeSafeLocation
    /// within PLAYER_SEARCH with its line test, else the start itself (also when the query
    /// declines).
    pub fn arrive(&self, walker: &tsl_walkmesh::Walker, start: Vec3) -> Vec3 {
        self.compute_safe_location(start, PLAYER_SEARCH, walker, true).ok().flatten().unwrap_or(start)
    }

    /// PositionParty's placement of follower `slot` around the leader: its formation spot,
    /// moved by ComputeSafeLocation within FOLLOWER_SEARCH without the line test (the spot
    /// itself when that finds nothing; the game's out-parameter is the spot then).
    pub fn follower(&self, walker: &tsl_walkmesh::Walker, leader: Vec3, facing: Vec3, slot: usize) -> Vec3 {
        self.follower_at(walker, leader, facing, FORMATION[slot.min(1)])
    }

    /// `follower` for a given formation offset.
    pub fn follower_at(&self, walker: &tsl_walkmesh::Walker, leader: Vec3, facing: Vec3, offset: Vec3) -> Vec3 {
        let spot = follower_spot_at(offset, leader, facing);
        self.compute_safe_location(spot, FOLLOWER_SEARCH, walker, false).ok().flatten().unwrap_or(spot)
    }
}

/// The facing a creature takes from the entry direction (x, y): normalized, (1, 0, 0) when
/// there is none.
pub fn facing(direction: [f32; 2]) -> Vec3 {
    object::normalize([direction[0], direction[1], 0.0])
}

pub const MODULE_CHANGE_NUMBERS: [&[u8]; 3] = [b"000_Human_Conf_Active", b"000_Beast_Conf_Active", b"000_Droid_Conf_Active"];

/// Clears `MODULE_CHANGE_NUMBERS` in `globals`; how many of them the table has.
pub fn clear_module_change_numbers(globals: &mut tsl_nwscript::commands::globals::Image) -> usize {
    use tsl_nwscript::commands::globals::Kind;
    MODULE_CHANGE_NUMBERS.iter().filter(|name| globals.set(name, Kind::Number, 0)).count()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_module_change_clears_the_three_conversion_numbers() {
        use tsl_nwscript::commands::globals::{Image, Kind};
        let mut g = Image::default();
        for (i, name) in super::MODULE_CHANGE_NUMBERS.iter().enumerate() {
            g.add(name, 1, i as u16);
            assert!(g.set(name, Kind::Number, 1));
        }
        g.add(b"000_Other", 1, 3);
        assert!(g.set(b"000_Other", Kind::Number, 1));
        assert_eq!(super::clear_module_change_numbers(&mut g), 3);
        for name in super::MODULE_CHANGE_NUMBERS {
            assert_eq!(g.get(name, Kind::Number), 0, "{}", String::from_utf8_lossy(name));
        }
        assert_eq!(g.get(b"000_Other", Kind::Number), 1, "the others stay");
        // Not in the catalogue: nothing to clear.
        assert_eq!(super::clear_module_change_numbers(&mut Image::default()), 0);
        assert_eq!(super::MODULE_CHANGE_NUMBERS.map(|n| String::from_utf8_lossy(n).into_owned()), ["000_Human_Conf_Active", "000_Beast_Conf_Active", "000_Droid_Conf_Active"]);
    }

    use super::*;

    fn leader() -> Traveller {
        Traveller { id: ObjectId(1), player: true, leader: true, dead: false, party: true, hit_points: 10 }
    }

    const LINK: Link = Link { transition: true, linked_to: b"From_203TEL", linked_to_module: b"204TEL" };

    #[test]
    fn a_transition_starts_then_goes_on_its_second_event() {
        let mut pending = Pending::default();
        let first = on_event(&LINK, Some(&leader()), false, true, 0, &mut pending);
        assert_eq!(first, Outcome::Starting { id: 1 });
        assert_eq!(pending, Pending { pending: true, last_id: 1, id: 1 });
        // Another event while pending, with an old id: nothing.
        assert_eq!(on_event(&LINK, Some(&leader()), false, true, 7, &mut pending), Outcome::Nothing);
        let go = on_event(&LINK, Some(&leader()), false, true, 1, &mut pending);
        assert_eq!(go, Outcome::Go(Destination { module: "204tel".into(), tag: b"from_203tel".to_vec() }));
        assert!(!pending.pending);
        // The next one gets the next id.
        assert_eq!(on_event(&LINK, Some(&leader()), false, true, 0, &mut pending), Outcome::Starting { id: 2 });
    }

    #[test]
    fn who_and_what_may_travel() {
        let mut pending = Pending::default();
        let follower = Traveller { player: false, leader: false, ..leader() };
        assert_eq!(on_event(&LINK, Some(&follower), false, true, 0, &mut pending), Outcome::Nothing);
        assert_eq!(on_event(&LINK, Some(&leader()), false, false, 0, &mut pending), Outcome::PartyApart);
        assert_eq!(on_event(&LINK, None, false, true, 0, &mut pending), Outcome::Nothing);
        let no_module = Link { linked_to_module: b"", ..LINK };
        assert_eq!(on_event(&no_module, Some(&leader()), false, true, 0, &mut pending), Outcome::Nothing);
        let not_one = Link { transition: false, ..LINK };
        assert_eq!(on_event(&not_one, Some(&leader()), false, true, 0, &mut pending), Outcome::Other);
        // Dead by the second event: stopped.
        assert_eq!(on_event(&LINK, Some(&leader()), false, true, 0, &mut pending), Outcome::Starting { id: 1 });
        let down = Traveller { hit_points: 0, ..leader() };
        assert_eq!(on_event(&LINK, Some(&down), false, true, 1, &mut pending), Outcome::Stopped);
        // A GUI up clears the pending transition.
        assert_eq!(on_event(&LINK, Some(&leader()), false, true, 0, &mut pending), Outcome::Starting { id: 2 });
        assert_eq!(on_event(&LINK, Some(&leader()), true, true, 2, &mut pending), Outcome::Nothing);
        assert!(!pending.pending);
    }

    #[test]
    fn pending_ids_skip_zero() {
        let mut pending = Pending { last_id: 255, ..Pending::default() };
        assert_eq!(pending.next_id(), 1);
    }

    #[test]
    fn followers_stand_right_behind_and_left_ahead() {
        // Facing +y: the offsets as they are.
        assert_eq!(follower_spot([10.0, 20.0, 1.0], [0.0, 1.0, 0.0], 0), [11.5, 19.3, 1.0]);
        assert_eq!(follower_spot([10.0, 20.0, 1.0], [0.0, 1.0, 0.0], 1), [8.5, 20.8, 1.0]);
        // Facing +x (yaw -90): the first follower behind (-x) and to the right (-y).
        let [x, y, _] = follower_spot([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 0);
        assert!((x + 0.7).abs() < 1e-5 && (y + 1.5).abs() < 1e-5, "{x} {y}");
    }
}
