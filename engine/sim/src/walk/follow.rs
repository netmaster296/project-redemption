//! The followers' walk in tsl-sim: the world (tsl-walkmesh `follow`, a party member following its
//! leader; WalkUpdateLocation_QuickWalk's movement state 3) and the eleven follow modes it steps through
//! run over, with the client's party they read: CSWParty's
//! slots, its trail of the leader's steps (CSWPartyFollowDataArray) and the follow points, which
//! `party_world::ClientFollow` keeps as tsl-party's standalone functions leave them (`ClientFollow::on`).
//!
//! **Who steers a follower.** The server does. (action 0x3d, ActionFollowLeader) only sets the
//! creature's movement state 3 and stays on the queue; the quick walk of the server's UpdateState
//! calls, which works out
//! where the party's follow data puts the follower, walks the SERVER creature there (CSWSObject::SetPosition)
//! and only tells its client creature where to look (CSWCCreature::LookAt). The client's party decides
//! the plan (CSWParty::Update: RecaulateFollowPoint, TestAndResetPath; ProcessPoint from the leader's own
//! steps), the server's walk carries it out. What the party table holds for a creature without a slot
//! (a follower the client has not got, or no party image yet) is "answer 1 at once and stand": the same
//! as before this module.
//!
//! The leader's pace is the one thing here the simulation
//! does not own: the viewer's drive writes it (`PlaySim::sync_player`).

use tsl_nwscript::commands::actions::move_flags;
use tsl_party::client_party::{self as cp, layout};
use tsl_party::follow_data::{self, at as trail};
use tsl_walkmesh::follow_modes::{self, FollowModeWorld, PathData, param};
use tsl_walkmesh::move_to_point::MoveAction;
use tsl_walkmesh::pathfind::field;
use tsl_walkmesh::walk::{FollowEntry, WalkWorld};
use tsl_walkmesh::{Bad, Checked, Vec3, WalkHitInfo, Walker};

use super::{WalkSim, move_params};
use crate::actions::Param;
use crate::subarea::Crossing;

/// A party entry is 0x88 bytes (CSWPartyMemberData); the follow walk reads and writes within it.
const ENTRY_BYTES: usize = 0x88;

/// The follow movement's trail point: where the leader was and the way it faced, in degrees.
fn trail_at(index: i32) -> Checked<usize> {
    if !(0..trail::POINTS).contains(&index) {
        return Err(Bad);
    }
    Ok(layout::FOLLOW + index as usize * trail::POINT_SIZE)
}

/// AddActionToFront's (type, word) pair as the simulation's parameter (1 int, 2 float, 3 object).
fn typed(ty: u32, word: u32) -> Param {
    match ty {
        param::FLOAT => Param::Float(f32::from_bits(word)),
        param::OBJECT => Param::Object(word),
        _ => Param::Int(word as i32),
    }
}

impl WalkSim<'_> {
    fn party_word(&self, at: usize) -> Checked<u32> {
        self.runner.server.party.client_follow.image.as_ref().map(|i| i.read(at)).ok_or(Bad)
    }

    fn set_party_word(&mut self, at: usize, value: u32) {
        if let Some(i) = self.runner.server.party.client_follow.image.as_mut() {
            i.write(at, value);
        }
    }

    fn party_vec(&self, at: usize) -> Checked<Vec3> {
        Ok([0, 1, 2].map(|k| f32::from_bits(self.party_word(at + 4 * k).unwrap_or(0))))
    }

    /// The server position of the client party's slot 0, the leader (`GetCharacter(0)`'s server creature).
    fn leader_server(&self) -> Option<(u32, Vec3)> {
        let id = self.runner.server.party.client_follow.image.as_ref().filter(|i| i.read(layout::COUNT) as i32 > 0).map(|i| i.read(layout::slot(0, layout::ID)))?;
        self.runner.position_of(id).map(|p| (id, p))
    }

    /// CSWParty::GetIndex of the walker (`PartyLookup::ByServerId` and `ByClientCreature` are the same ids here).
    pub(super) fn f_party_index(&mut self) -> Option<usize> {
        self.runner.server.party.client_follow.index_of(self.id)
    }

    pub(super) fn f_entry(&mut self, index: usize) -> Checked<FollowEntry> {
        let at = |offset: usize| layout::slot(index as i32, offset);
        Ok(FollowEntry {
            kind: self.party_word(at(layout::STATE))?,
            heading: self.party_vec(at(layout::HEAD_POINT))?,
            point: self.party_vec(at(layout::FOLLOW_POINT))?,
            path: self.party_word(at(layout::FOLLOW_PATH))?,
            offset: self.party_vec(at(layout::OFFSET))?,
            leader_at: self.party_vec(at(0x74))?,
        })
    }

    pub(super) fn f_word(&mut self, index: usize, offset: usize) -> Checked<u32> {
        if offset >= ENTRY_BYTES {
            return Err(Bad);
        }
        self.party_word(layout::slot(index as i32, offset))
    }

    pub(super) fn f_set_word(&mut self, index: usize, offset: usize, value: u32) {
        if offset < ENTRY_BYTES {
            self.set_party_word(layout::slot(index as i32, offset), value);
        }
    }

    pub(super) fn f_set_vec(&mut self, index: usize, offset: usize, v: Vec3) {
        for (k, c) in v.into_iter().enumerate() {
            self.f_set_word(index, offset + 4 * k, c.to_bits());
        }
    }

    /// CSWPartyFollowDataArray::GetPathData(path)'s : the angle of a trail point, in degrees.
    pub(super) fn f_path_angle(&mut self, path: u32) -> Checked<f32> {
        let at = trail_at(path as i32)?;
        Ok(f32::from_bits(self.party_word(at + trail::YAW)?))
    }

    /// GetCharacter(0).
    pub(super) fn f_leader(&mut self) -> Checked<(u32, Vec3)> {
        self.leader_server().ok_or(Bad)
    }

    pub(super) fn f_walker_leads(&mut self) -> bool {
        self.f_party_index() == Some(0)
    }

    /// The leader's rate; Err where the party has no leader creature.
    pub(super) fn f_leader_rate(&mut self) -> Checked<f32> {
        self.leader_server().ok_or(Bad)?;
        Ok(self.runner.server.party.client_follow.leader_rate)
    }

    /// CSWPartyFollowDataArray::ProcessPoint(position, Yaw(facing), the third argument) on the party's trail
    /// (the third, 0.5 from the quick walk and the request's radius from a push, is not read).
    pub(super) fn f_process_point(&mut self, position: Vec3, facing: Vec3) {
        let yaw = follow_data::yaw(facing);
        let _ = crate::party_world::with_client_party(self.runner, |e| follow_data::process_point(e, position, yaw));
        // The viewer's per-frame ProcessPoint (`client_party_frame`) is for a leader the server does not walk: this
        // point is taken.
        self.runner.server.party.client_follow.last = Some((position, yaw));
    }

    pub(super) fn f_recalculate(&mut self) {
        let _ = crate::party_world::with_client_party(self.runner, |e| cp::recalculate_follow_point(e));
    }

    /// CSWCCreature::GetHeadTurnHorizontal: appearance.2da's HEAD_ARC_H of the walker's appearance
    /// 40 degrees where the cell is not there.
    pub(super) fn f_head_turn(&mut self) -> Checked<f32> {
        use tsl_world::rules::{Rules, Table};
        let row = self.runner.creature_of(self.id).ok_or(Bad)?.data.appearance.appearance_type as i32;
        Ok(match self.runner.server.rules.float(Table::Appearance, row, "HEAD_ARC_H") {
            Some((value, true)) => value,
            _ => 40.0,
        })
    }

    /// CSWCCreature::LookAt(target, 8.0) on the walker's client creature: the viewer's head turns read it
    /// (`ClientFollow::looks`).
    pub(super) fn f_look_at(&mut self, target: u32) {
        let id = self.id;
        self.runner.server.party.client_follow.looks.insert(id, target);
    }

    /// : the subareas a client-moved creature crossed, and UpdateSubareasOnMoveTo, transitions off.
    pub(super) fn f_moved(&mut self, from: Vec3, to: Vec3) {
        self.runner.update_subareas_on_move(self.id, from, to, Crossing::Walked, false);
    }

    /// mode call: the follow mode the entry's kind names, over the party's trail.
    pub(super) fn f_mode(&mut self, index: usize, kind: u32, distance: &mut f32) -> Checked<u32> {
        let mut world = SimModes { w: self, index, last_code: 1 };
        follow_modes::follow_mode(&mut world, kind, distance, index as u32)
    }

    fn request_walker(&self) -> Walker {
        Walker {
            id: self.info(field::CREATURE),
            ignore: [self.info(field::IGNORE), self.info(field::IGNORE + 4)],
            radius: f32::from_bits(self.info(field::RADIUS)),
            personal_space: f32::from_bits(self.info(field::PERSONAL_SPACE)),
            height: f32::from_bits(self.info(field::HEIGHT)),
            skip_creatures: self.info(field::SKIP_CREATURES) != 0,
            object: self.info(field::OBJECT),
        }
    }
}

/// The follow modes' world over the walker's party entry (`index`) and the party's trail.
struct SimModes<'w, 'a> {
    w: &'w mut WalkSim<'a>,
    index: usize,
    /// The engine's answer of the last TestDirectLine the modes asked (1 clear, 0 off the walkmesh, -1 a wall, -2 a door or
    /// placeable, -3 a creature): what an OnBlocked they post was blocked by.
    last_code: i32,
}

impl SimModes<'_, '_> {
    fn trail_word(&self, at: usize) -> Checked<u32> {
        self.w.party_word(at)
    }
}

impl FollowModeWorld for SimModes<'_, '_> {
    fn entry_word(&mut self, offset: usize) -> Checked<u32> {
        self.w.f_word(self.index, offset)
    }

    fn set_entry_word(&mut self, offset: usize, value: u32) {
        self.w.f_set_word(self.index, offset, value);
    }

    fn path_data(&mut self, index: i32) -> Checked<PathData> {
        let at = trail_at(index)?;
        let f = |k: usize| self.trail_word(at + 4 * k).map(f32::from_bits);
        Ok(PathData { point: [f(0)?, f(1)?, f(2)?], angle: f(3)? })
    }

    fn follow_head(&mut self) -> Checked<i32> {
        Ok(self.trail_word(layout::FOLLOW + trail::HEAD)? as i32)
    }

    fn follow_count(&mut self) -> Checked<i32> {
        Ok(self.trail_word(layout::FOLLOW + trail::FILLED)? as i32)
    }

    /// : tsl-party's lift over the party.
    fn advance_on_trail(&mut self, distance: f32, _index: u32, heading: Vec3, heading_path: i32, point: Vec3, point_path: i32) -> Checked<(f32, Vec3, i32)> {
        let (mut out, mut out_path) = ([0.0f32; 3], 0i32);
        let left = crate::party_world::with_client_party(self.w.runner, |e| follow_data::walk_along(e, distance, heading, heading_path, point, point_path, &mut out, &mut out_path)).ok_or(Bad)?.map_err(|_| Bad)?;
        Ok((left, out, out_path))
    }

    fn point_back_from_start(&mut self, distance: f32) -> Checked<Option<(Vec3, i32)>> {
        let (mut point, mut path) = ([0.0f32; 3], 0i32);
        let found = crate::party_world::with_client_party(self.w.runner, |e| follow_data::point_back_from_start(e, distance, &mut point, &mut path, 0)).ok_or(Bad)?.map_err(|_| Bad)?;
        Ok(found.then_some((point, path)))
    }

    fn recalculate_follow_point(&mut self) {
        self.w.f_recalculate();
    }

    fn shortcut(&mut self) -> bool {
        true
    }

    fn server_to_client(&mut self, id: u32) -> u32 {
        id
    }

    fn is_party_member(&mut self, client_id: u32) -> Checked<bool> {
        self.trail_word(layout::COUNT)?;
        Ok(self.w.runner.server.party.client_follow.index_of(client_id).is_some())
    }

    fn leader_client_position(&mut self) -> Checked<Vec3> {
        Ok(self.w.leader_server().ok_or(Bad)?.1)
    }

    fn leader_server_position(&mut self) -> Checked<Option<Vec3>> {
        Ok(self.w.leader_server().map(|(_, p)| p))
    }

    fn walker_id(&mut self) -> u32 {
        self.w.id
    }

    fn walker_area(&mut self) -> u32 {
        self.w.runner.server.area_id()
    }

    fn walker_position(&mut self) -> Vec3 {
        WalkWorld::walker_position(&mut *self.w)
    }

    fn walk_elapsed(&mut self) -> u32 {
        WalkWorld::walk_elapsed(&mut *self.w)
    }

    fn commandable(&mut self) -> u32 {
        u32::from(self.w.runner.commandable(self.w.id))
    }

    fn set_commandable(&mut self, value: u32) {
        let id = self.w.id;
        self.w.runner.server.state_mut(id).commandable = value != 0;
    }

    fn set_walker_state(&mut self, state: u32) {
        WalkWorld::set_walker_state(&mut *self.w, state);
    }

    fn request_word(&mut self, offset: usize) -> u32 {
        self.w.info(offset)
    }

    fn set_request_word(&mut self, offset: usize, value: u32) {
        self.w.set_info(offset, value);
    }

    fn in_area(&mut self) -> bool {
        WalkWorld::in_area(&mut *self.w)
    }

    fn area_id(&mut self) -> Checked<u32> {
        Ok(self.w.runner.server.area_id())
    }

    fn compute_height(&mut self, point: Vec3) -> Checked<f32> {
        WalkWorld::compute_height(&mut *self.w, point)
    }

    /// CSWSArea::TestDirectLine(from, to, &radius, height, 0, hit) as the walker walks it, its report filled
    /// (`direct_line`); the engine's code. Fellow party members are ignored during follow-mode line checks
    /// so two companions pass smoothly single-file through narrow Peragus/Harbinger doorways without
    /// locking each other into 50-frame `OnBlocked` stalls (walls, closed doors, placeables, and non-party
    /// creatures still block normally).
    fn test_direct_line(&mut self, from: Vec3, to: Vec3, radius: f32, height: f32, hit: Option<&mut WalkHitInfo>) -> Checked<i32> {
        let mut walker = self.w.request_walker();
        walker.radius = radius;
        walker.height = height;
        let my_id = self.w.id;
        let others: Vec<u32> = self
            .w
            .runner
            .server
            .party
            .client_slots
            .iter()
            .copied()
            .filter(|&cid| cid != my_id && cid != tsl_nwscript::commands::INVALID)
            .take(2)
            .collect();
        if let Some(&a) = others.first() {
            walker.ignore[0] = a;
        }
        if let Some(&b) = others.get(1) {
            walker.ignore[1] = b;
        }
        let area = self.w.runner.server.area.as_ref().ok_or(Bad)?;
        let mut scratch = WalkHitInfo::new();
        let report = hit.unwrap_or(&mut scratch);
        let code = crate::direct_line::test_direct_line_hit(area, &walker, from, to, radius, height, report)?.engine_code();
        self.last_code = code;
        Ok(code)
    }

    fn safe_point(&mut self, point: Vec3) -> Checked<bool> {
        WalkWorld::safe_spot(&mut *self.w, point)
    }

    /// CSWSArea::ComputeSafeLocation(&point, range, the walker's request, 0, &point): no line test; the point
    /// as it leaves it.
    fn compute_safe_location(&mut self, point: Vec3, range: f32) -> Checked<Vec3> {
        let walker = self.w.request_walker();
        let area = self.w.runner.server.area.as_ref().ok_or(Bad)?;
        Ok(area.compute_safe_location(point, range, &walker, false)?.unwrap_or(point))
    }

    /// : the group of the first action of that type in the queue.
    fn action_group(&mut self, kind: u32) -> Checked<Option<u16>> {
        Ok(self.w.runner.server.state(self.w.id).and_then(|s| s.actions.nodes.iter().find(|n| n.kind == kind).map(|n| n.group)))
    }

    fn add_action_to_front(&mut self, kind: u32, group: u16, params: &[(u32, u32)]) {
        let id = self.w.id;
        self.w.runner.queue_mut(id).add_to_front(kind, group, params.iter().map(|&(t, w)| typed(t, w)).collect());
    }

    fn add_move_to_front(&mut self, m: &MoveAction) {
        let flags = move_flags(m.run, m.client_path, m.timeout, m.shorten, m.formation, m.bits_7, m.bit_9, m.bit_10);
        let params = move_params(m.goal, m.area, m.target, flags, m.range, m.client_id, m.timeout, [m.offset[0], m.offset[1]], m.deadline);
        let id = self.w.id;
        self.w.runner.add_move_to_front(id, m.group, params);
    }

    /// AddEventDeltaTime(0, 0, object, walker, 10, a script event of type 0x1f): what blocked the walk (the hit
    /// report's object, OBJECT_INVALID when it names none) tells the walker.
    fn post_blocked(&mut self, object: u32, walker: u32) {
        // The reason a follower that does not move is not moving: the step's own line test refused it. The lift posts the event
        // and ends the mode for this frame; the log says what refused the step and where the follower stood.
        let what = match self.last_code {
            -1 => "a wall",
            -2 => "a door or a placeable",
            0 => "the edge of the walkmesh",
            -3 => "a creature",
            _ => "something",
        };
        let by = if object == tsl_nwscript::commands::INVALID { "the hit report names no object".to_string() } else { format!("the hit report names {}", crate::action_log::who(self.w.runner, object)) };
        let mode = self.w.party_word(layout::slot(self.index as i32, layout::STATE)).map_or(-2, |m| m as i32);
        let at = self.w.runner.position_of(walker).unwrap_or([0.0; 3]);
        let line = format!(
            "{} following the leader from ({:.2}, {:.2}, {:.2}) in follow mode {mode}: the step's line test (TestDirectLine {}) met {what} ({by}): the walk's OnBlocked (event 0x1f) is posted to it and its walk ends for this frame",
            crate::action_log::who(self.w.runner, walker),
            at[0],
            at[1],
            at[2],
            self.last_code,
        );
        crate::action_log::note_keyed(self.w.runner, (walker, 0x1f, &format!("{what}{object:#x}")), line);
        WalkWorld::post_blocked(&mut *self.w, object, walker);
    }
}
