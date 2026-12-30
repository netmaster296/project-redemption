//! The movement AI's handlers over the simulation: tsl-actions' `move_checks` (the checks after
//! the moves, the facings, follow the leader and the owner), tsl-walkmesh's `random_walk` and
//! `bump` (BumpFriends, for the walk and the drive), each the game's own lift
//! (walkmesh-reference `--move-checks`).
//!
//! What the simulation answers the standalone flow with, where it has no model:
//! - one area: a creature or object of it is in area 1 (the area's handle), the area's id is the
//! server's; nothing is in another area, so the inter-area lists are never more than one leg
//! - no client party: the follow-radius check's entry and BumpFriends' entry are left, the leader
//! (CSWParty's first character) is the party's first creature, a server id is its client id
//! - no puppet owners (`has_owner` is 0), no orientation lock, taken as set
//! - (the point a creature moves away to: another package's lift) is a stand-in, the
//! point `distance` from the object straight out through the creature, counted in
//! `engine_not_modelled`; ComputeSafeLocationInDirection (BumpFriends' side search, also
//! another's) finds nothing
//! - the area's walking creature isn't kept (each query takes the creature's own).
//!
//! A lift that declines (it needs what the simulation can't give, e.g. the point check's read
//! through its run word) fails the action, counted in `actions_not_modelled`.

use tsl_actions::interact::{Checked, Decline, Param as LiftParam};
use tsl_actions::move_checks::{self as lift, CheckNode, GameObject, MoveCall, MoveCheckWorld, Owner, QueuedNode};
use tsl_nwscript::commands::INVALID;
use tsl_nwscript::commands::actions::Outcome;
use tsl_walkmesh::bump::{BumpCall, BumpCreature, BumpWorld};
use tsl_walkmesh::random_walk::{RandomWalkCall, RandomWalkWorld};
use tsl_walkmesh::{Bad, Vec3};
use tsl_world::ObjectId;

use crate::actions::{Node, Param, move_params};
use crate::script::Runner;

/// The simulation's one area, as the lifts hold an area: a handle that isn't 0.
const AREA: u32 = 1;

fn param(p: &LiftParam) -> Param {
    match p {
        LiftParam::Int(v) => Param::Int(*v),
        LiftParam::Float(v) => Param::Float(*v),
        LiftParam::Object(v) => Param::Object(*v),
        LiftParam::String(s) => Param::String(s.clone()),
    }
}

/// AddActionToFront's (type, word) pair as the simulation's parameter.
fn typed(ty: u32, word: u32) -> Param {
    match ty {
        2 => Param::Float(f32::from_bits(word)),
        3 => Param::Object(word),
        _ => Param::Int(word as i32),
    }
}

fn outcome(answer: u32) -> Outcome {
    match answer {
        1 => Outcome::InProgress,
        2 => Outcome::Complete,
        _ => Outcome::Failed,
    }
}

impl Runner {
    /// One of the movement handlers `move_checks::run` has (kinds 0x02, 0x03, 0x04, 0x0a, 0x11,
    /// 0x12, 0x13, 0x2c, 0x31, 0x3d, 0x40, 0x46) on the node at the head of `id`'s queue.
    pub(crate) fn move_check(&mut self, id: u32, node: &Node) -> Outcome {
        self.motion_ready(id);
        let mut words = [0u32; 13];
        for (i, w) in words.iter_mut().enumerate() {
            *w = node.word(i);
        }
        let check = CheckNode { group: node.group, words };
        let mut world = SimMoveChecks { r: self, id };
        match lift::run(&mut world, node.kind, &check) {
            Some(Ok(answer)) => {
                // ActionFollowLeader and CheckMoveToObjectRadius answering 3: the
                // game's test that refused it, for the line RunActions' failure makes (`action_log::failed`)
                // which had said "no reason" for them.
                if answer == lift::FAILED {
                    let why = match node.kind {
                        lift::kind::FOLLOW_LEADER => lift::follow_leader_refusal(&mut world).ok().flatten().map(|w| format!("(ActionFollowLeader): {w}")),
                        lift::kind::CHECK_MOVE_TO_OBJECT_RADIUS => {
                            lift::check_move_to_object_radius_refusal(&mut world, &check).ok().flatten().map(|w| format!("(CheckMoveToObjectRadius): {w}"))
                        }
                        _ => None,
                    };
                    if let Some(why) = why {
                        self.stats.action_why.get_or_insert(why);
                    }
                }
                outcome(answer)
            }
            Some(Err(Decline)) | None => {
                crate::action_log::not_modelled(self, node.kind);
                Outcome::Failed
            }
        }
    }

    /// (0x2d, ActionRandomWalk): tsl-walkmesh's lift.
    pub(crate) fn random_walk(&mut self, id: u32, node: &Node) -> Outcome {
        // Pause ambient bystander random walks while a conversation is active so wandering NPCs
        // (e.g. Telos citizens) cannot walk into and get stuck inside the talking player's model.
        let in_dialog = self.server.dialogue.gui_state != 0 || self.server.dialogue.gui_owner != 0;
        if in_dialog && !self.party_member(id) && id != self.server.dialogue.gui_owner {
            return Outcome::InProgress;
        }
        let words = [node.word(0), node.word(1), node.word(2), node.word(3)];
        let mut world = SimRandomWalk { r: self, id };
        match tsl_walkmesh::random_walk::random_walk(&mut world, node.group, words) {
            Ok(answer) => outcome(answer),
            Err(_) => {
                crate::action_log::not_modelled(self, node.kind);
                Outcome::Failed
            }
        }
    }

    /// CSWSCreature::BumpFriends(friend, a, b) on `walker`: tsl-walkmesh's lift over the
    /// simulation (the walk's step test passes (to, from), the drive (from, to)).
    pub fn bump_friends(&mut self, walker: u32, friend: u32, a: Vec3, b: Vec3) -> tsl_walkmesh::Checked<bool> {
        let mut world = SimBump { r: self, walker };
        tsl_walkmesh::bump::bump_friends(&mut world, friend, a, b)
    }

    /// The object's area handle: the simulation's one area for an object of it.
    fn area_handle(&self, id: u32) -> u32 {
        if self.thing(id).is_some() { AREA } else { 0 }
    }
}

/// The handlers' world over the simulation's creature `id`.
pub(crate) struct SimMoveChecks<'a> {
    pub(crate) r: &'a mut Runner,
    pub(crate) id: u32,
}

impl SimMoveChecks<'_> {
    fn game_kind(&self, id: u32) -> Option<u8> {
        if id == self.r.server.area_id() && id != INVALID {
            return Some(lift::AREA_TYPE);
        }
        self.r.thing(id).map(crate::host::thing_kind)
    }
}

impl MoveCheckWorld for SimMoveChecks<'_> {
    fn id(&self) -> u32 {
        self.id
    }

    fn refused(&mut self, address: u32, test: &'static str) {
        self.r.stats.action_why = Some(format!("{test}"));
    }

    /// GetDead (the virtual at 0x94): `Runner::get_dead`.
    fn dead(&mut self) -> Checked<u32> {
        Ok(u32::from(self.r.get_dead(self.id)))
    }

    fn party_member(&mut self) -> Checked<bool> {
        Ok(self.r.party_member(self.id))
    }

    /// The virtual GetCurrentHitPoints(0): the live points.
    fn current_hit_points(&mut self) -> Checked<i16> {
        Ok(self.r.current_hp(self.id).unwrap_or(0))
    }

    /// : taken as set (the follow-leader action tests it).
    fn word_500(&mut self) -> Checked<u32> {
        Ok(1)
    }

    /// No creature has an owner here.
    fn has_owner(&mut self) -> Checked<bool> {
        Ok(false)
    }

    fn movement_flags(&mut self) -> Checked<u16> {
        let mobile = self.r.server.state(self.id).and_then(|s| s.motion.rates).is_none_or(|r| r.mobile);
        Ok(if mobile { 2 } else { 0xfffd })
    }

    fn has_request(&mut self) -> Checked<bool> {
        Ok(self.r.server.state(self.id).is_some_and(|s| s.motion.path.is_some()))
    }

    fn request_word(&mut self, offset: usize) -> Checked<u32> {
        let path = self.r.server.state(self.id).and_then(|s| s.motion.path.as_ref()).ok_or(Decline)?;
        if offset / 4 >= path.info.words.len() {
            return Err(Decline);
        }
        Ok(path.info.u(offset))
    }

    /// No inter-area paths here.
    fn inter_area_entry(&mut self, _i: usize) -> Checked<u32> {
        Err(Decline)
    }

    fn position(&mut self) -> Checked<Vec3> {
        self.r.thing(self.id).map(|t| t.object().position()).ok_or(Decline)
    }

    fn area(&mut self) -> Checked<u32> {
        Ok(self.r.area_handle(self.id))
    }

    fn area_object_id(&mut self, area: u32) -> Checked<u32> {
        if area == AREA { Ok(self.r.server.area_id()) } else { Err(Decline) }
    }

    fn game_object(&mut self, id: u32) -> Checked<Option<GameObject>> {
        Ok(self.game_kind(id).map(|kind| GameObject { null: false, kind, as_object: kind != lift::AREA_TYPE, as_creature: self.r.creature_of(id).is_some() }))
    }

    fn object_area(&mut self, id: u32, _cast: bool) -> Checked<u32> {
        Ok(self.r.area_handle(id))
    }

    fn object_position(&mut self, id: u32, _cast: bool) -> Checked<Vec3> {
        self.r.thing(id).map(|t| t.object().position()).ok_or(Decline)
    }

    /// Every creature is in the area: never asked.
    fn creature_bound_at(&mut self, _id: u32) -> Checked<Vec3> {
        Err(Decline)
    }

    fn module_area(&mut self) -> Checked<u32> {
        Ok(if self.r.server.area.is_some() { AREA } else { 0 })
    }

    /// The simulation's GetUseRange (`Runner::use_range`): the radius when it gives no point.
    fn use_range(&mut self, target: u32) -> Checked<(Vec3, f32)> {
        let radius = self.r.server.state(self.id).map_or(0.0, |s| s.motion.radius());
        Ok(self.r.use_range(self.id, target).unwrap_or(([0.0; 3], radius)))
    }

    fn in_use_range(&mut self, target: u32, extra: f32, _list_mode: u32, _flag: u32) -> Checked<bool> {
        Ok(self.r.in_use_range(self.id, target, extra))
    }

    /// stand-in: `distance` from `of`, straight out through `from`.
    fn point_away(&mut self, _area: u32, from: Vec3, of: Vec3, distance: f32) -> Checked<Vec3> {
        Ok(point_away_stand_in(self.r, from, of, distance))
    }

    fn queue(&mut self) -> Checked<Vec<QueuedNode>> {
        Ok(self.r.server.state(self.id).map_or(Vec::new(), |s| s.actions.nodes.iter().map(|n| QueuedNode { kind: n.kind, word0: n.word(0), group: n.group }).collect()))
    }

    /// CSWParty::GetIndex of the creature: its slot in the client's party (`party_world::ClientFollow`; None
    /// while the follow movement keeps no party).
    fn client_party_index(&mut self) -> Checked<Option<usize>> {
        Ok(self.r.server.party.client_follow.index_of(self.id))
    }

    /// The client party's first character: the party's leader.
    fn client_leader(&mut self) -> Checked<u32> {
        Ok(self.r.server.party.client_slots.first().copied().unwrap_or(INVALID))
    }

    fn owner(&mut self) -> Checked<Option<Owner>> {
        Ok(None)
    }

    fn memory_word(&mut self, _address: u32) -> Checked<u32> {
        Err(Decline)
    }

    fn call(&mut self, call: MoveCall) -> Checked<()> {
        let (r, id) = (&mut *self.r, self.id);
        match call {
            MoveCall::AddActionToFront { kind, group, params } => {
                r.queue_mut(id).add_to_front(kind, group, params.iter().map(param).collect());
            }
            MoveCall::AddAction { kind, group, params } => {
                r.queue_mut(id).add(kind, group, params.iter().map(param).collect());
            }
            MoveCall::AddMoveToFront(mv) | MoveCall::AddMove(mv) => {
                let flags = tsl_nwscript::commands::actions::move_flags(mv.run, mv.client_path, mv.timeout, mv.shorten, mv.formation, mv.bits_7, mv.bit_9, mv.bit_10);
                let params = move_params(mv.point, mv.area, mv.target, flags, mv.range, mv.client_path_id, mv.timeout, mv.offset, mv.timer);
                r.add_move_to_front(id, mv.group, params);
            }
            MoveCall::AddPathfindingWait { group, seconds } => r.add_pathfinding_wait(id, group, seconds),
            MoveCall::SetOrientation(facing) => {
                if let Some(t) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&ObjectId(id))) {
                    t.object_mut().set_orientation(facing.map(f32::to_bits));
                }
            }
            MoveCall::CancelAction { group } => {
                // CSWSCreature::CancelAction: each node of the group whose ClearAction answers 1
                // goes.
                let nodes: Vec<Node> = r.server.state(id).map_or(Vec::new(), |s| s.actions.nodes.iter().cloned().collect());
                let mut kept = std::collections::VecDeque::new();
                for (i, n) in nodes.iter().enumerate() {
                    if n.group == group && r.clear_action(id, n, u32::from(i == 0)) == 1 {
                        continue;
                    }
                    kept.push_back(n.clone());
                }
                r.queue_mut(id).nodes = kept;
            }
            MoveCall::RequestWord { offset, value } => {
                if let Some(p) = r.server.state_mut(id).motion.path.as_mut() {
                    p.info.set(offset, value);
                }
            }
            MoveCall::MovementState(state) => r.server.state_mut(id).motion.movement_state = state as i32,
            // The client party's entry for the creature: its follow mode (+4).
            MoveCall::FollowEntryKind { index, kind } => set_follow_kind(r, index as i32, kind),
            // The rest touch what the simulation has no model of (no inter-area paths, no
            // orientation lock).
            MoveCall::SetLockOrientation { .. } | MoveCall::ResetInterAreaSearch | MoveCall::InterAreaLists { .. } | MoveCall::SetIntraAreaGoal => {}
        }
        Ok(())
    }
}

/// The random walk's world over the simulation's creature `id`.
struct SimRandomWalk<'a> {
    r: &'a mut Runner,
    id: u32,
}

impl RandomWalkWorld for SimRandomWalk<'_> {
    fn area_by_id(&mut self, id: u32) -> tsl_walkmesh::Checked<u32> {
        Ok(if self.r.server.area.is_some() && id == self.r.server.area_id() { AREA } else { 0 })
    }

    fn queue_empty(&mut self) -> tsl_walkmesh::Checked<bool> {
        Ok(self.r.server.state(self.id).is_none_or(|s| s.actions.nodes.is_empty()))
    }

    /// The AI level the simulation keeps (-1 when it has none, as AIUpdate's field reads it).
    fn ai_level(&mut self) -> tsl_walkmesh::Checked<i32> {
        Ok(self.r.server.ai.levels.get(&self.id).map_or(-1, |&l| l as i32))
    }

    fn position(&mut self) -> tsl_walkmesh::Checked<Vec3> {
        self.r.thing(self.id).map(|t| t.object().position()).ok_or(Bad)
    }

    fn request_word(&mut self, offset: usize) -> tsl_walkmesh::Checked<u32> {
        let walker = self.r.creature_of(self.id).map(|c| c.pathfind).ok_or(Bad)?;
        Ok(match offset {
            tsl_walkmesh::pathfind::field::RADIUS => walker.radius.to_bits(),
            tsl_walkmesh::pathfind::field::HEIGHT => walker.height.to_bits(),
            _ => return Err(Bad),
        })
    }

    fn rand(&mut self) -> tsl_walkmesh::Checked<i32> {
        Ok(self.r.rand())
    }

    fn compute_height(&mut self, _area: u32, point: Vec3) -> tsl_walkmesh::Checked<f32> {
        Ok(self.r.compute_height(point))
    }

    fn test_direct_line(&mut self, _area: u32, from: Vec3, to: Vec3, radius: f32, height: f32) -> tsl_walkmesh::Checked<i32> {
        let walker = self.r.creature_of(self.id).map(|c| c.pathfind).ok_or(Bad)?;
        let a = self.r.server.area.as_ref().ok_or(Bad)?;
        let line = tsl_walkmesh::test_direct_line(&a.walkmesh, from, to, radius, height, &mut tsl_walkmesh::WalkerObjects { objects: a, walker: &walker })?;
        Ok(i32::from(line == tsl_walkmesh::DirectLine::Clear))
    }

    fn call(&mut self, call: RandomWalkCall) -> tsl_walkmesh::Checked<()> {
        let (r, id) = (&mut *self.r, self.id);
        match call {
            RandomWalkCall::DeleteHead => {
                r.queue_mut(id).nodes.pop_front();
            }
            RandomWalkCall::AddActionToFront { kind, group, params } => {
                r.queue_mut(id).add_to_front(kind, group, params.iter().map(|&(t, w)| typed(t, w)).collect());
            }
            // The area's walking creature isn't kept.
            RandomWalkCall::SetAreaWalker => {}
            RandomWalkCall::AddMoveToFront(m) => {
                let flags = tsl_nwscript::commands::actions::move_flags(m.run, m.client_path, m.timeout, m.shorten, m.formation, m.bits_7, m.bit_9, m.bit_10);
                let params = move_params(m.goal, m.area, m.target, flags, m.range, m.client_id, m.timeout, [m.offset[0], m.offset[1]], m.deadline);
                r.add_move_to_front(id, m.group, params);
            }
        }
        Ok(())
    }
}

/// BumpFriends' world over the simulation: the walker and its friend are creatures of the area.
pub(crate) struct SimBump<'a> {
    r: &'a mut Runner,
    walker: u32,
}

impl SimBump<'_> {
    fn creature(&self, id: u32) -> tsl_walkmesh::Checked<BumpCreature> {
        let c = self.r.creature_of(id).ok_or(Bad)?;
        let o = &c.data.object;
        Ok(BumpCreature {
            id,
            position: o.position(),
            facing: o.orientation(),
            radius: c.pathfind.radius,
            personal_space: c.pathfind.personal_space,
            height: c.pathfind.height,
            party: self.r.party_member(id),
            owned: false,
            in_combat: crate::combat::in_combat(self.r, id),
        })
    }
}

impl BumpWorld for SimBump<'_> {
    fn walker(&mut self) -> tsl_walkmesh::Checked<BumpCreature> {
        self.creature(self.walker)
    }

    fn friend(&mut self, id: u32) -> tsl_walkmesh::Checked<BumpCreature> {
        self.creature(id)
    }

    fn gui_busy(&mut self) -> tsl_walkmesh::Checked<bool> {
        Ok(false)
    }

    /// CSWParty::GetCharacter(0): the client party's first character, the party's leader (its server id is its
    /// client id).
    fn client_first_character(&mut self) -> tsl_walkmesh::Checked<Option<u32>> {
        let p = &self.r.server.party;
        Ok(p.client_slots.first().or_else(|| p.creatures.first()).copied())
    }

    fn server_to_client(&mut self, id: u32) -> tsl_walkmesh::Checked<u32> {
        Ok(id)
    }

    fn reputation(&mut self, _friend: u32) -> tsl_walkmesh::Checked<i32> {
        Ok(0)
    }

    fn player_creature(&mut self) -> tsl_walkmesh::Checked<Option<u32>> {
        let id = self.r.server.party.controlled_creature();
        Ok((id != INVALID).then_some(id))
    }

    fn queue_head(&mut self, friend: u32) -> tsl_walkmesh::Checked<Option<u32>> {
        Ok(self.r.server.state(friend).and_then(|s| s.actions.nodes.front().map(|n| n.kind)))
    }

    fn queue_kinds(&mut self, friend: u32) -> tsl_walkmesh::Checked<Vec<u16>> {
        Ok(self.r.server.state(friend).map_or(Vec::new(), |s| s.actions.nodes.iter().map(|n| n.kind as u16).collect()))
    }

    fn round_busy(&mut self, _friend: u32) -> tsl_walkmesh::Checked<bool> {
        Ok(false)
    }

    /// ComputeSafeLocation with the friend's walker, among the area's creatures as they stand
    /// (the walker on the line, where the bump put it).
    fn safe_location(&mut self, point: Vec3, reach: f32, friend: u32) -> tsl_walkmesh::Checked<Option<Vec3>> {
        let walker = self.r.creature_of(friend).map(|c| c.pathfind).ok_or(Bad)?;
        let a = self.r.server.area.as_ref().ok_or(Bad)?;
        a.compute_safe_location(point, reach, &walker, true)
    }

    fn doors_clear(&mut self, from: Vec3, to: Vec3, low: f32, high: f32, radius: f32) -> tsl_walkmesh::Checked<bool> {
        let a = self.r.server.area.as_ref().ok_or(Bad)?;
        Ok(tsl_walkmesh::door_in_the_way_mode(a, from, to, low, high, radius, None, None)?.0)
    }

    /// CSWSArea::ComputeSafeLocationInDirection: allows BumpFriends to sidestep a blocking
    /// companion cleanly out of narrow doorways and corridors.
    fn safe_location_in_direction(&mut self, from: Vec3, direction: Vec3, reach: f32, friend: u32) -> tsl_walkmesh::Checked<Option<Vec3>> {
        let walker = self.r.creature_of(friend).map(|c| c.pathfind).ok_or(Bad)?;
        let a = self.r.server.area.as_ref().ok_or(Bad)?;
        tsl_walkmesh::area_queries::compute_safe_location_in_direction(&a.walkmesh, a, from, direction, reach, &walker, true, |m| {
            crate::area::Walkmesh::walk(&a.walkmesh, m)
        })
    }

    fn friend_area_id(&mut self, _friend: u32) -> tsl_walkmesh::Checked<u32> {
        Ok(self.r.server.area_id())
    }

    /// CSWParty::GetIndex of ServerToClientObjectId(friend): its slot in the client's party, -1 for none.
    fn client_party_index(&mut self, friend: u32) -> tsl_walkmesh::Checked<i32> {
        Ok(self.r.server.party.client_follow.index_of(friend).map_or(-1, |i| i as i32))
    }

    fn call(&mut self, call: BumpCall) -> tsl_walkmesh::Checked<()> {
        match call {
            BumpCall::SetPosition { id, position, .. } => self.r.set_position(id, position),
            BumpCall::ClearAllActions { id } => {
                // Remember whether a party follower was following the leader so bumping them out
                // of a doorway doesn't strand them idle until the next 6-second heartbeat!
                let was_following = self.r.party_member(id)
                    && self.r.server.party.client_follow.index_of(id).is_some_and(|slot| slot > 0)
                    && !self.r.server.party.table.as_ref().is_some_and(|t| t.solo_mode)
                    && self.r.server.state(id).is_some_and(|s| s.actions.has(tsl_nwscript::commands::actions::kind::FOLLOW_LEADER));
                self.r.clear_all_actions(id, true);
                if was_following {
                    self.r.queue_mut(id).add(
                        tsl_nwscript::commands::actions::kind::FOLLOW_LEADER,
                        tsl_nwscript::commands::actions::GROUP_NEW,
                        Vec::new(),
                    );
                }
            }
            BumpCall::AddMoveToFront { id, action: m } => {
                let flags = tsl_nwscript::commands::actions::move_flags(m.run, m.client_path, m.timeout, m.shorten, m.formation, m.bits_7, m.bit_9, m.bit_10);
                let params = move_params(m.goal, m.area, m.target, flags, m.range, m.client_id, m.timeout, [m.offset[0], m.offset[1]], m.deadline);
                self.r.add_move_to_front(id, m.group, params);
            }
            // The friend's entry in the client party: its follow mode 0 (start over).
            BumpCall::FollowEntryKind { index, kind } => set_follow_kind(self.r, index, kind),
        }
        Ok(())
    }
}

/// The client party's entry `index` +4 (CSWPartyMemberData's follow mode) written. the game's index is
/// GetIndex's, unchecked (-1 writes before the party's slots); the simulation writes a slot of the party
/// it keeps and leaves anything else.
fn set_follow_kind(r: &mut Runner, index: i32, kind: u32) {
    use tsl_party::client_party::layout;
    if (0..layout::SLOTS).contains(&index)
        && let Some(image) = r.server.party.client_follow.image.as_mut()
    {
        image.write(layout::slot(index, layout::STATE), kind);
    }
}

/// stand-in (the move-away checks' and ActionMoveAwayFromLocation's handler's):
/// `distance` from `of`, straight out through `from`, counted not modelled.
pub(crate) fn point_away_stand_in(r: &mut Runner, from: Vec3, of: Vec3, distance: f32) -> Vec3 {
    r.not_modelled("(the point a move-away check goes to)");
    let d = [from[0] - of[0], from[1] - of[1], 0.0];
    let length = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let way = if length > 1e-6 { [d[0] / length, d[1] / length, 0.0] } else { [1.0, 0.0, 0.0] };
    let point = [of[0] + way[0] * distance, of[1] + way[1] * distance, of[2]];
    [point[0], point[1], r.compute_height(point)]
}
