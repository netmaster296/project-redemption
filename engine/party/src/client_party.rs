//! ResetAllFollowData and PositionParty are position.rs's (over `Placement`); its
//! `reset_follow_points` is [`reset`] with the flag clear.

// The branches mirror the x87 tests (`fcomp` + `test ah,..`), NaN included: `!(a < b)` is not `a >= b`.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::follow_data::{self, Statics, before, dot, normalize, quiet, quiet_bits, r, scale, sqrt_f, sub, turn, w, yaw as heading, z_turn};
use crate::position::{DEG_TO_RAD, add, z_quaternion};
use crate::{Answer, INVALID, Left, Vec3};

/// CSWParty's fields (offsets in the game's layout; `party_slots = 4` moves everything past the
/// slots, which the runtime declines).
pub mod layout {
    /// The slots' start (SLOT0), size (SLOT) and count (SLOTS), a slot's follow mode (STATE) and
    /// formation offset (OFFSET), the follow data (FOLLOW) and `slot(n, field)`: position.rs's, which
    /// PositionParty's lift reads the same party with.
    pub use crate::position::client::{FOLLOW, OFFSET, SLOT, SLOT0, SLOTS, STATE, slot};

    /// The object's size.
    pub const PARTY_SIZE: usize = 0x1290;
    /// How many characters the slots hold.
    pub const COUNT: usize = 0x00;
    /// SetLeader does its ranges, game object and scripts part only while this is set (the
    /// constructor sets 1).
    pub const LEADING: usize = 0x08;
    /// AddCharacter sets it to 1 every time.
    pub const ADDED: usize = 0x18;
    // The slots are CSWPartyMemberData (0x88 bytes from SLOT0). A slot's fields, from the slot's
    // start (position.rs's `client` names some of them: HEAD_POINT is its POINT, HEAD_PATH its
    // POINT_FLOAT, FOLLOW_POINT its ORIGIN, FOLLOW_PATH its INDEX; tsl-walkmesh's follow.rs
    // `entry` names HEAD_POINT HEADING and FOLLOW_POINT POINT).
    /// The client object id (OBJECT_INVALID: free).
    pub const ID: usize = 0x00;
    // STATE (+4): the follow mode (-1 after a reset; TestAndResetPath sets 4, FollowStateChanged
    // 6 to 9).
    /// The point the follower heads for and its trail index.
    pub const HEAD_POINT: usize = 0x18;
    pub const HEAD_PATH: usize = 0x24;
    /// The follow point (RecaulateFollowPoint's) and its trail index.
    pub const FOLLOW_POINT: usize = 0x28;
    pub const FOLLOW_PATH: usize = 0x34;
    // OFFSET: the formation offset.
    /// The follower's pace.
    pub const PACE: usize = 0x48;
    /// Where the follower last faced (TestAndResetPath's direction).
    pub const FACING: usize = 0x4c;
    /// Set to 1 by SetLeader when the leader changed.
    pub const DIRECTION: usize = 0x70;
    /// The last target (slot 0's: SetLeader's, handed to SetLastTarget).
    pub const TARGET: usize = 0x80;
    /// CSWPartyMemberData::SetCombatMessage's message (0x1b2c7: none).
    pub const COMBAT_MESSAGE: usize = 0x84;
    /// The formation (0 to 2, -1 to -3, -9999 before the first), its scalar (the followers'
    /// spacing along the trail) and the flag InvertFormation flips (a byte).
    pub const FORMATION: usize = 0x1bc;
    pub const SCALAR: usize = 0x1c0;
    pub const INVERTED: usize = 0x1c4;
    /// The formations' offsets: three of 0x24 bytes (three offsets each, the third unused), and
    /// their scalars; a second set for the negative formations, which SetFormation takes only when
    /// their byte is set.
    pub const FORMATIONS: usize = 0x1c8;
    pub const FORMATION_SCALARS: usize = 0x234;
    pub const FORMATIONS_B: usize = 0x240;
    pub const FORMATION_FLAGS: usize = 0x2ab;
    /// The leader's last position (Update moves it when the leader has gone a metre), the
    /// followers' script timer, a point half the scalar behind the leader when it last turned
    /// and the leader's turn then (a quaternion).
    pub const LEADER_LAST: usize = 0x2b0;
    pub const TIMER: usize = 0x2bc;
    pub const TURN_POINT: usize = 0x2c0;
    pub const TURN: usize = 0x2cc;
    // FOLLOW: the follow data (CSWPartyFollowDataArray, follow_data.rs).
}

/// The follow-leader action (AddCharacter queues it; ProcessPoint asks HasAction for it).
pub const FOLLOW_ACTION: u32 = 0x3d;
/// CSWPartyMemberData's "no combat message".
pub const NO_COMBAT_MESSAGE: u32 = 0x1b2c7;
/// The scripts the client party runs.
pub const LEADER_CHANGED: &str = "k_hen_leadchng";
pub const RETREAT: &str = "k_hen_retreat";
pub const EXIT_5M: &str = "k_hen_exit5m";
pub const ENTER_5M: &str = "k_hen_enter5m";
pub const ACTION_VIDEO: u16 = 0x6f;
pub const ACTION_VIDEO_OFF: u16 = 0x72;

pub type Handle = u32;

/// What the client party's functions read and call besides the party's own bytes. Each method is
/// one game call (named as the game's) or one field of an object. Queries that an implementation
/// can't answer answer `Err(Left)` (the lift then declines; the game answers).
pub trait ClientPartyEnv {
    // --- the party's own memory ----------------------------------------------------------------

    /// A dword of the party at an offset of [`layout`] (below `PARTY_SIZE`).
    fn party_read(&self, at: usize) -> u32;
    fn party_write(&mut self, at: usize, value: u32);
    fn party_byte(&self, at: usize) -> u8 {
        let word = self.party_read(at & !3);
        (word >> (8 * (at & 3))) as u8
    }
    fn set_party_byte(&mut self, at: usize, value: u8) {
        let base = at & !3;
        let shift = 8 * (at & 3);
        let word = self.party_read(base) & !(0xff << shift) | (value as u32) << shift;
        self.party_write(base, word);
    }
    /// ProcessPoint's and SmoothFollowPath's statics.
    fn statics(&mut self) -> &mut Statics;
    /// The party's own address, which the constructor writes (the follow data's
    /// pointer back to it); 0 where it has none.
    fn party_address(&self) -> u32 {
        0
    }

    // --- switches (static data) ---------------------------------------------------------------

    /// (1): a rotation of w = +-1 is taken as none.
    fn rotation_shortcut(&self) -> bool {
        true
    }
    /// (1): ProcessPoint may smooth the trail.
    fn smoothing(&self) -> bool {
        true
    }
    /// (-1): a follow state that overrides the table's in GetFollowRange.
    fn follow_state_override(&self) -> i32 {
        -1
    }

    // --- the apps -------------------------------------------------------------------------------

    fn app_manager(&self) -> bool {
        true
    }
    /// Its server app (+8) isn't null.
    fn server_app(&self) -> bool {
        true
    }

    // --- ids and objects ------------------------------------------------------------------------

    /// CServerExoApp::ClientToServerObjectId.
    fn client_to_server(&mut self, id: u32) -> Answer<u32>;
    /// CClientExoAppInternal::ServerToClientObjectId.
    fn server_to_client(&mut self, id: u32) -> Answer<u32>;
    /// CServerExoApp::GetCreatureByGameObjectID: None for null.
    fn server_creature(&mut self, id: u32) -> Answer<Option<Handle>>;
    /// CClientExoApp::GetCreatureByGameObjectID: None for null.
    fn client_creature(&mut self, id: u32) -> Answer<Option<Handle>>;
    /// CSWCCreature::GetServerCreature on a client creature.
    fn server_creature_of(&mut self, _client: Handle) -> Answer<Option<Handle>> {
        Err(Left)
    }

    // --- a server creature's fields -------------------------------------------------------------

    /// ` + 4` and `+ 0x14`: the walker's radius and height TestDirectLine is given.
    fn walk_radius(&self, c: Handle) -> Answer<f32>;
    fn walk_height(&self, c: Handle) -> Answer<f32>;
    /// : the position.
    fn creature_position(&self, c: Handle) -> Answer<Vec3>;
    /// CSWSCreature::HasAction(kind).
    fn has_action(&mut self, c: Handle, kind: u32) -> Answer<bool>;
    /// The action queue's types
    /// in order.
    fn action_types(&self, _c: Handle) -> Answer<Vec<u16>> {
        Err(Left)
    }
    fn stats_video_effect(&self, _c: Handle) -> Answer<u32> {
        Err(Left)
    }
    /// The stats' IsPC.
    fn is_pc(&self, _c: Handle) -> Answer<u32> {
        Err(Left)
    }
    /// The follow info's (the follower is within 5 m); None when is null.
    fn follow_flag(&self, _c: Handle) -> Answer<Option<u32>> {
        Err(Left)
    }
    fn set_follow_flag(&mut self, _c: Handle, _value: u32) -> Answer<()> {
        Err(Left)
    }
    /// : the creature's last target.
    fn last_target(&self, _c: Handle) -> Answer<u32> {
        Err(Left)
    }
    fn set_perception_ranges(&mut self, _c: Handle, _primary: f32, _secondary: f32) -> Answer<()> {
        Err(Left)
    }
    fn in_combat(&self, _c: Handle) -> Answer<bool> {
        Err(Left)
    }
    /// GetCurrentHitPoints(0), a short.
    fn current_hit_points(&mut self, _c: Handle) -> Answer<i16> {
        Err(Left)
    }
    /// Whether `c` is alive and commandable (not dead/KO'd/paralyzed/mind-controlled) and may
    /// become the controlled party leader. Defaults to checking `current_hit_points(c) > 0`
    /// whenever the environment implements `current_hit_points`.
    fn can_lead(&mut self, c: Handle) -> Answer<bool> {
        match self.current_hit_points(c) {
            Ok(hp) => Ok(hp > 0),
            Err(Left) => Ok(true),
        }
    }
    /// `CSWSObject::AddAction(0x3d, 0xffff, 0, ...)`: the follow-leader action, a new group.
    fn add_follow_action(&mut self, _c: Handle) -> Answer<()> {
        Err(Left)
    }
    fn clear_perception(&mut self, _c: Handle) -> Answer<()> {
        Err(Left)
    }
    /// `CSWSCreature::SetVisibilityList`, or `(0)` for None.
    fn set_visibility_list(&mut self, _c: Handle, _from: Option<Handle>) -> Answer<()> {
        Err(Left)
    }
    /// `CSWSCreature::UpdateVisibleList(0)`.
    fn update_visible_list(&mut self, _c: Handle) -> Answer<()> {
        Err(Left)
    }

    // --- a client creature's fields -------------------------------------------------------------

    fn client_id(&self, _c: Handle) -> Answer<u32> {
        Err(Left)
    }
    fn client_position(&self, c: Handle) -> Answer<Vec3>;
    fn client_orientation(&self, _c: Handle) -> Answer<Vec3> {
        Err(Left)
    }
    fn client_appearance(&self, _c: Handle) -> Answer<u16> {
        Err(Left)
    }
    /// (bit 0: combat mode).
    fn client_flags(&self, _c: Handle) -> Answer<u32> {
        Err(Left)
    }

    // --- the walkmesh ---------------------------------------------------------------------------

    /// `CServerExoApp::TestDirectLine(client id, &unused, &from, &to, &radius, height, 1, hit)`:
    /// the answer (1 clear, 0 no line, -3 a creature in the way,...), with the hit report's
    /// object as the call leaves it in `hit` (it comes in as the report held it; None:
    /// no report, a null pointer).
    fn test_direct_line(&mut self, id: u32, from: Vec3, to: Vec3, radius: f32, height: f32, hit: Option<&mut u32>) -> Answer<i32>;
    /// CServerExoApp::GetAreaByGameObjectID->ComputeSafeLocation(&spot, radius
    /// creature's, 1, &out): whether it found one (out as the call leaves it). A null
    /// area is Left (the game would call through null).
    fn area_safe_location(&mut self, _c: Handle, _spot: Vec3, _radius: f32, _out: &mut Vec3) -> Answer<bool> {
        Err(Left)
    }

    // --- the client ------------------------------------------------------------------------------

    /// `CClientExoApp::GetInGameGui` and its (a modal panel up).
    fn gui_busy(&mut self) -> Answer<bool> {
        Err(Left)
    }
    fn video_effect(&mut self) -> Answer<u32> {
        Err(Left)
    }
    /// (EnableVideoEffect) and CClientExoApp::DisableVideoEffect.
    fn enable_video_effect(&mut self, _effect: u32) -> Answer<()> {
        Err(Left)
    }
    fn disable_video_effect(&mut self) -> Answer<()> {
        Err(Left)
    }
    fn video_flag(&mut self) -> Answer<bool> {
        Err(Left)
    }
    /// `C2DA::GetFLOATEntry(row, CExoString(column), &value)` on ranges.2da:
    /// `value` as the call leaves it (it starts as the caller's).
    fn ranges_float(&mut self, row: i32, column: &str, value: &mut f32) -> Answer<()>;
    /// : the script run on the object.
    fn run_script(&mut self, _script: &str, _id: u32) -> Answer<()> {
        Err(Left)
    }
    /// `CServerExoApp::GetPartyTable->`: the party's follow state.
    fn follow_state(&mut self) -> Answer<i32>;
    /// `CClientExoApp::SetLastTarget(id, 0)`.
    fn set_last_target(&mut self, _id: u32) -> Answer<()> {
        Err(Left)
    }
    /// `CClientExoApp::UpdateRoom` (a client creature).
    fn update_room(&mut self, _c: Handle) -> Answer<()> {
        Err(Left)
    }
    /// `CServerExoApp::GetPlayerList->GetAtHead->SetGameObject(creature)`.
    fn set_player_game_object(&mut self, _c: Handle) -> Answer<()> {
        Err(Left)
    }
    /// `CSWPartyTable::GetIsLeader` and the setter mis-named the same
    /// on the server's table with a server id.
    fn table_is_leader(&mut self, _id: u32) -> Answer<bool> {
        Err(Left)
    }
    fn table_set_leader(&mut self, _id: u32) -> Answer<()> {
        Err(Left)
    }
    /// `CClientExoApp::SetCombatMode(flag)`.
    fn set_combat_mode(&mut self, _flag: u32) -> Answer<()> {
        Err(Left)
    }
    /// `CClientExoApp::GetInGameGui->SetCombatMessage(message)`.
    fn gui_combat_message(&mut self, _message: u32) -> Answer<()> {
        Err(Left)
    }
    /// `CClientExoApp::GetPlayerCreatureId`.
    fn player_creature_id(&mut self) -> Answer<u32> {
        Err(Left)
    }
    /// `CClientExoApp::GetAreaNotReadyToDisplay`.
    fn area_not_ready(&mut self) -> Answer<bool> {
        Err(Left)
    }
    /// `GetSWCMessage(1)->SendPlayerToServerGuiInventory_Status(1)`, then
    /// `GetSWCMessage->` (AddCharacter's first slot).
    fn send_inventory_status(&mut self) -> Answer<()> {
        Err(Left)
    }
    /// `CServerExoApp::GetPartyTable->TransferInventory(creature)`.
    fn transfer_inventory(&mut self, _c: Handle) -> Answer<()> {
        Err(Left)
    }
    /// `CClientExoApp::SetFutureLeader(id)`.
    fn set_future_leader(&mut self, _id: u32) -> Answer<()> {
        Err(Left)
    }
    fn hud_reset_selection(&mut self) -> Answer<()> {
        Err(Left)
    }
    /// (the server's player creature id).
    fn server_player_creature(&mut self) -> Answer<u32> {
        Err(Left)
    }
}

// --- the party's memory ------------------------------------------------------------------------

fn dword<E: ClientPartyEnv + ?Sized>(e: &E, at: usize) -> u32 {
    e.party_read(at)
}

fn int<E: ClientPartyEnv + ?Sized>(e: &E, at: usize) -> i32 {
    e.party_read(at) as i32
}

fn float<E: ClientPartyEnv + ?Sized>(e: &E, at: usize) -> f32 {
    f32::from_bits(e.party_read(at))
}

fn vec<E: ClientPartyEnv + ?Sized>(e: &E, at: usize) -> Vec3 {
    [0, 1, 2].map(|i| f32::from_bits(e.party_read(at + 4 * i)))
}

fn set_vec<E: ClientPartyEnv + ?Sized>(e: &mut E, at: usize, v: Vec3) {
    for (i, c) in v.iter().enumerate() {
        e.party_write(at + 4 * i, c.to_bits());
    }
}

/// The leader's turn written.
fn set_turn<E: ClientPartyEnv + ?Sized>(e: &mut E, q: [f32; 4]) {
    for (i, c) in q.iter().enumerate() {
        e.party_write(layout::TURN + 4 * i, c.to_bits());
    }
}

/// Three dwords copied (`mov`), `from` to `to`.
fn copy3<E: ClientPartyEnv + ?Sized>(e: &mut E, to: usize, from: usize) {
    for k in 0..3 {
        let v = e.party_read(from + 4 * k);
        e.party_write(to + 4 * k, v);
    }
}

/// A slot field's offset for a slot index the code doesn't bound: Left outside the party.
fn slot_at(slot: i32, field: usize, size: usize) -> Answer<usize> {
    let at = layout::SLOT0 as i64 + slot as i64 * layout::SLOT as i64 + field as i64;
    if at < 0 || at as usize + size > layout::PARTY_SIZE {
        return Err(Left);
    }
    Ok(at as usize)
}

/// A whole party image, for the implementations: 0x1290 bytes read and written at the game's
/// offsets.
#[derive(Clone, PartialEq, Eq)]
pub struct PartyImage(pub Box<[u8; layout::PARTY_SIZE]>);

impl Default for PartyImage {
    fn default() -> PartyImage {
        PartyImage(Box::new([0; layout::PARTY_SIZE]))
    }
}

impl std::fmt::Debug for PartyImage {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "PartyImage({} bytes, count {})", layout::PARTY_SIZE, self.read(layout::COUNT))
    }
}

impl PartyImage {
    /// The dword at `at`; 0 past the end.
    pub fn read(&self, at: usize) -> u32 {
        match self.0.get(at..at.wrapping_add(4)) {
            Some(b) => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            None => 0,
        }
    }
    /// Writes past the end are dropped.
    pub fn write(&mut self, at: usize, value: u32) {
        if let Some(b) = self.0.get_mut(at..at.wrapping_add(4)) {
            b.copy_from_slice(&value.to_le_bytes());
        }
    }
    pub fn byte(&self, at: usize) -> u8 {
        self.0.get(at).copied().unwrap_or(0)
    }
    pub fn set_byte(&mut self, at: usize, value: u8) {
        if let Some(b) = self.0.get_mut(at) {
            *b = value;
        }
    }
    /// The offsets of the dwords that differ from `other`'s.
    pub fn differences(&self, other: &PartyImage) -> Vec<usize> {
        (0..layout::PARTY_SIZE).step_by(4).filter(|&at| self.read(at) != other.read(at)).collect()
    }
}

// --- the constructor, the slots and the formation ------------------------------------------------

fn member_data_init<E: ClientPartyEnv + ?Sized>(e: &mut E, base: usize) {
    e.party_write(base + 0x04, 0xffff_ffff);
    e.party_write(base + 0x34, 0);
    e.party_write(base + 0x44, 0);
    e.party_write(base + 0x48, 0);
    e.party_write(base + 0x68, 0);
    set_vec(e, base + 0x0c, [0.0; 3]);
    set_vec(e, base + 0x18, [0.0; 3]);
    set_vec(e, base + 0x28, [0.0; 3]);
    set_vec(e, base + 0x4c, [0.0, 1.0, 0.0]);
    e.party_write(base + 0x58, 1.0f32.to_bits());
    e.party_write(base + 0x80, INVALID);
    e.party_write(base + 0x84, NO_COMBAT_MESSAGE);
}

pub fn construct_slot<E: ClientPartyEnv + ?Sized>(e: &mut E, slot: i32) {
    let base = layout::slot(slot, 0);
    for off in [0x0c, 0x18, 0x28, 0x38, 0x4c, 0x5c, 0x74] {
        set_vec(e, base + off, [0.0; 3]);
    }
    member_data_init(e, base);
    e.party_write(base + 0x24, 0);
    e.party_write(base, INVALID);
    e.party_write(base + 0x08, 1.0f32.to_bits());
    e.party_write(base + 0x70, 0);
}

/// : the
/// party built in place. Bytes it doesn't write keep what was there.
pub fn construct<E: ClientPartyEnv + ?Sized>(e: &mut E) {
    set_vec(e, 0x0c, [0.0; 3]);
    for slot in 0..layout::SLOTS {
        construct_slot(e, slot);
    }
    for i in 0..9 {
        set_vec(e, layout::FORMATIONS + 12 * i, [0.0; 3]);
    }
    for i in 0..9 {
        set_vec(e, layout::FORMATIONS_B + 12 * i, [0.0; 3]);
    }
    set_vec(e, layout::LEADER_LAST, [0.0; 3]);
    set_vec(e, layout::TURN_POINT, [0.0; 3]);
    e.party_write(layout::TURN + 0xc, 0);
    e.party_write(layout::TURN + 0x8, 0);
    e.party_write(layout::TURN + 0x4, 0);
    e.party_write(layout::TURN, 1.0f32.to_bits());
    follow_data::construct(e);
    e.party_write(layout::FORMATION_SCALARS, 1.5f32.to_bits());
    set_vec(e, layout::FORMATIONS, [1.5, -0.7, 0.0]);
    set_vec(e, layout::FORMATIONS + 0xc, [-1.5, 0.8, 0.0]);
    e.party_write(layout::FORMATION_SCALARS + 4, 1.5f32.to_bits());
    set_vec(e, layout::FORMATIONS + 0x24, [0.0; 3]);
    set_vec(e, layout::FORMATIONS + 0x30, [0.0; 3]);
    e.party_write(layout::FORMATION_SCALARS + 8, 1.5f32.to_bits());
    set_vec(e, layout::FORMATIONS + 0x48, [-2.0, 1.5, 0.0]);
    set_vec(e, layout::FORMATIONS + 0x54, [2.0, 4.5, 0.0]);
    e.set_party_byte(layout::INVERTED, 0);
    e.party_write(layout::FORMATION, (-9999i32) as u32);
    set_formation(e, 0);
    e.party_write(layout::SCALAR, 1.0f32.to_bits());
    for i in 1..4 {
        e.set_party_byte(layout::FORMATION_FLAGS + i, 0);
    }
    for slot in 0..layout::SLOTS {
        e.party_write(layout::slot(slot, layout::ID), INVALID);
    }
    e.party_write(layout::COUNT, 0);
    e.party_write(0x04, 0);
    e.party_write(layout::ADDED, 0);
    e.party_write(layout::LEADING, 1);
    set_vec(e, 0x0c, [0.0; 3]);
    e.party_write(0x1c, 0);
    e.party_write(0x20, 0.5f32.to_bits());
    set_vec(e, layout::LEADER_LAST, [0.0; 3]);
    e.party_write(layout::TIMER, 0);
    let address = e.party_address();
    e.party_write(layout::FOLLOW + follow_data::at::PARTY, address);
    e.party_write(layout::slot(0, 0x08), 0);
    e.party_write(layout::slot(1, 0x08), 1.5f32.to_bits());
    e.party_write(layout::slot(2, 0x08), 3.0f32.to_bits());
}

pub fn set_formation<E: ClientPartyEnv + ?Sized>(e: &mut E, index: i32) {
    if index == int(e, layout::FORMATION) || index >= 3 {
        return;
    }
    let mut swap = true;
    if (0..3).contains(&index) {
        let i = index as usize;
        copy3(e, layout::slot(1, layout::OFFSET), layout::FORMATIONS + i * 0x24);
        copy3(e, layout::slot(2, layout::OFFSET), layout::FORMATIONS + 0xc + i * 0x24);
        let scalar = quiet_bits(dword(e, layout::FORMATION_SCALARS + 4 * i));
        e.party_write(layout::SCALAR, scalar);
        e.party_write(layout::FORMATION, index as u32);
    } else if index == -9999 {
        let mut next = int(e, layout::FORMATION).wrapping_add(1);
        if next >= 3 {
            next = -3;
        }
        while next < 0 && e.party_byte(layout::FORMATION_FLAGS.wrapping_add(next.wrapping_neg() as usize)) == 0 {
            next += 1;
        }
        set_formation(e, next);
        swap = false;
    } else if (-3..0).contains(&index) && e.party_byte(layout::FORMATION_FLAGS + index.unsigned_abs() as usize) != 0 {
        let i = (-index - 1) as usize;
        copy3(e, layout::slot(1, layout::OFFSET), layout::FORMATIONS_B + i * 0x24);
        copy3(e, layout::slot(2, layout::OFFSET), layout::FORMATIONS_B + 0xc + i * 0x24);
        let scalar = quiet_bits(dword(e, 0x230 + 4 * index.unsigned_abs() as usize));
        e.party_write(layout::SCALAR, scalar);
        e.party_write(layout::FORMATION, index as u32);
    } else {
        swap = false;
    }
    if swap && e.party_byte(layout::INVERTED) != 0 {
        let one = layout::slot(1, layout::OFFSET);
        let two = layout::slot(2, layout::OFFSET);
        let first = [0, 1, 2].map(|k| dword(e, one + 4 * k));
        copy3(e, one, two);
        for (k, v) in first.iter().enumerate() {
            e.party_write(two + 4 * k, *v);
        }
    }
}

/// CSWParty::InvertFormation: the x of
/// both followers' offsets negated (through the FPU; y and z copied), the flag flipped.
pub fn invert_formation<E: ClientPartyEnv + ?Sized>(e: &mut E) {
    for slot in [1, 2] {
        let at = layout::slot(slot, layout::OFFSET);
        let x = follow_data::negate(float(e, at));
        e.party_write(at, x.to_bits());
    }
    let flag = e.party_byte(layout::INVERTED);
    e.set_party_byte(layout::INVERTED, (flag == 0) as u8);
}

// --- the slots -----------------------------------------------------------------------------------

pub fn is_party_member<E: ClientPartyEnv + ?Sized>(e: &E, id: u32) -> bool {
    let mut i = 0;
    while i < int(e, layout::COUNT) {
        let Ok(at) = slot_at(i, layout::ID, 4) else { return false };
        if dword(e, at) == id {
            return true;
        }
        i += 1;
    }
    false
}

pub fn get_index<E: ClientPartyEnv + ?Sized>(e: &E, id: u32) -> i32 {
    if id == INVALID {
        return -1;
    }
    let mut i = 0;
    while i < int(e, layout::COUNT) {
        let Ok(at) = slot_at(i, layout::ID, 4) else { return -1 };
        if dword(e, at) == id {
            return i;
        }
        i += 1;
    }
    -1
}

pub fn get_character<E: ClientPartyEnv + ?Sized>(e: &mut E, index: i32) -> Answer<Option<Handle>> {
    if index < 0 || index >= int(e, layout::COUNT) {
        return Ok(None);
    }
    let id = dword(e, slot_at(index, layout::ID, 4)?);
    e.client_creature(id)
}

/// CSWParty::GetPlayerCharacter: GetCharacter(0).
pub fn get_player_character<E: ClientPartyEnv + ?Sized>(e: &mut E) -> Answer<Option<Handle>> {
    get_character(e, 0)
}

/// CSWParty::ClearParty: each slot below the count OBJECT_INVALID, the
/// count 0.
pub fn clear_party<E: ClientPartyEnv + ?Sized>(e: &mut E) {
    let mut i = 0;
    while i < int(e, layout::COUNT) {
        let Ok(at) = slot_at(i, layout::ID, 4) else { break };
        e.party_write(at, INVALID);
        i += 1;
    }
    e.party_write(layout::COUNT, 0);
}

pub fn remove_at<E: ClientPartyEnv + ?Sized>(e: &mut E, index: i32) -> Answer<Option<Handle>> {
    if !e.app_manager() {
        return Ok(None);
    }
    let id = dword(e, slot_at(index, layout::ID, 4)?);
    let creature = e.client_creature(id)?;
    let mut i = index;
    while i < 2 {
        let next = dword(e, slot_at(i + 1, layout::ID, 4)?);
        e.party_write(slot_at(i, layout::ID, 4)?, next);
        i += 1;
    }
    e.party_write(layout::slot(2, layout::ID), INVALID);
    let count = int(e, layout::COUNT).wrapping_sub(1);
    e.party_write(layout::COUNT, count as u32);
    e.hud_reset_selection()?;
    Ok(creature)
}

pub fn remove_character<E: ClientPartyEnv + ?Sized>(e: &mut E, id: u32) -> Answer<bool> {
    let index = get_index(e, id);
    if index == -1 {
        return Ok(false);
    }
    Ok(remove_at(e, index)?.is_some())
}

pub fn has_appearance<E: ClientPartyEnv + ?Sized>(e: &mut E, appearance: u16) -> Answer<bool> {
    let mut i = 0;
    while i < int(e, layout::COUNT) {
        let c = get_character(e, i)?.ok_or(Left)?;
        if e.client_appearance(c)? == appearance {
            return Ok(true);
        }
        i += 1;
    }
    Ok(false)
}

pub fn set_combat_message<E: ClientPartyEnv + ?Sized>(e: &mut E, slot: i32, message: u32) -> Answer<()> {
    let at = slot_at(slot, layout::COMBAT_MESSAGE, 4)?;
    e.party_write(at, message);
    let player = e.player_creature_id()?;
    if dword(e, slot_at(slot, layout::ID, 4)?) == player {
        let message = dword(e, at);
        e.gui_combat_message(message)?;
    }
    Ok(())
}

// --- the follow points -------------------------------------------------------------------------

/// The column names ranges.2da is read with.
const PRIMARY: &str = "PrimaryRange";
const SECONDARY: &str = "SecondaryRange";

/// CSWParty::GetFollowRange (a float in return value; it pops nothing, so its caller's pushes
/// for GetPointBackFromStart stay): ranges.2da's PrimaryRange of row 14 for follow state 0 or row
/// 15 for 1, else 5.0; the value as the
/// read leaves it when the cell isn't there.
pub fn get_follow_range<E: ClientPartyEnv + ?Sized>(e: &mut E) -> Answer<f32> {
    let mut range = 5.0f32;
    let mut state = e.follow_state()?;
    if e.follow_state_override() != -1 {
        state = e.follow_state_override();
    }
    match state {
        0 => e.ranges_float(0xe, PRIMARY, &mut range)?,
        1 => e.ranges_float(0xf, PRIMARY, &mut range)?,
        _ => {}
    }
    Ok(range)
}

/// CSWParty::RecaulateFollowPoint: follower 1's follow point is the
/// follow range less the formation's scalar back along the trail, follower 2's the range plus it
/// (GetPointBackFromStart with the slot, which stops at the slot's own heading point); each is
/// written (point and index) only when the call answers true. One buffer serves both calls: the
/// point starts at (0, 0, 0) and a call that answers true without writing it (the distance ran
/// out) leaves the previous one there.
pub fn recalculate_follow_point<E: ClientPartyEnv + ?Sized>(e: &mut E) -> Answer<()> {
    let mut point = [0.0f32; 3];
    let mut index = 0i32;
    let range = get_follow_range(e)?;
    let distance = r(w(range) - w(float(e, layout::SCALAR)));
    if follow_data::point_back_from_start(e, distance, &mut point, &mut index, 1)? {
        set_vec(e, layout::slot(1, layout::FOLLOW_POINT), point);
        e.party_write(layout::slot(1, layout::FOLLOW_PATH), index as u32);
    }
    let range = get_follow_range(e)?;
    let distance = r(w(range) + w(float(e, layout::SCALAR)));
    if follow_data::point_back_from_start(e, distance, &mut point, &mut index, 2)? {
        set_vec(e, layout::slot(2, layout::FOLLOW_POINT), point);
        e.party_write(layout::slot(2, layout::FOLLOW_PATH), index as u32);
    }
    Ok(())
}

/// CSWParty::FollowStateChanged: the follow
/// points worked out again, then every slot's follow mode 1, 2, 3, 4 becomes 6, 9, 7, 8.
pub fn follow_state_changed<E: ClientPartyEnv + ?Sized>(e: &mut E) -> Answer<()> {
    recalculate_follow_point(e)?;
    for slot in 0..layout::SLOTS {
        let at = layout::slot(slot, layout::STATE);
        let next = match int(e, at) {
            1 => 6,
            2 => 9,
            3 => 7,
            4 => 8,
            _ => continue,
        };
        e.party_write(at, next);
    }
    Ok(())
}

/// CSWParty::TestAndResetPath: the trail's direction
/// at its newest point ((0, 1, 0) turned by the point's yaw) dotted with where the nearer follower
/// last faced; when that is below 0 (strictly, and not a NaN) the followers have doubled back:
/// the follow points are worked out again, each follower slot (1 and 2) with a character and a
/// follow mode other than -1, 0, 5, 6 or 7 heads for its follow point (index and point copied)
/// in mode 4, the formation is mirrored, and the answer is true.
pub fn test_and_reset_path<E: ClientPartyEnv + ?Sized>(e: &mut E) -> Answer<bool> {
    let last = before(int(e, layout::FOLLOW + follow_data::at::HEAD));
    let yaw = quiet(follow_data::point_yaw(e, last)?);
    let ahead = turn(z_turn(yaw), [0.0, 1.0, 0.0], e.rotation_shortcut());
    let nearer = follow_data::nearer_follower(e);
    let facing = vec(e, slot_at(nearer, layout::FACING, 12)?);
    if !(dot(ahead, facing) < 0.0) {
        return Ok(false);
    }
    recalculate_follow_point(e)?;
    for slot in 1..=2 {
        if get_character(e, slot)?.is_none() {
            continue;
        }
        let state = int(e, layout::slot(slot, layout::STATE));
        if matches!(state, -1 | 0 | 5 | 6 | 7) {
            continue;
        }
        let path = dword(e, layout::slot(slot, layout::FOLLOW_PATH));
        e.party_write(layout::slot(slot, layout::HEAD_PATH), path);
        copy3(e, layout::slot(slot, layout::HEAD_POINT), layout::slot(slot, layout::FOLLOW_POINT));
        e.party_write(layout::slot(slot, layout::STATE), 4);
    }
    invert_formation(e);
    Ok(true)
}

/// The radius CSWParty::Reset finds the followers' spots within.
const RESET_RADIUS: f32 = 2.0;
/// The spacing of those spots behind the leader and ProcessPoint's unused third
/// argument.
const RESET_SPACING: f32 = 1.5;

pub fn reset<E: ClientPartyEnv + ?Sized>(e: &mut E, position: Vec3, yaw: f32, flag: bool) -> Answer<()> {
    follow_data::reset(e, position, yaw);
    if !flag {
        return Ok(());
    }
    let angle = r(w(yaw) * DEG_TO_RAD);
    let q = z_quaternion(angle);
    let ahead = turn(q, [0.0, 1.0, 0.0], e.rotation_shortcut());
    let back = ahead.map(follow_data::negate);
    let mut step = back.map(|c| r(w(c) * w(RESET_SPACING)));
    let mut out = [0.0f32; 3];
    let leader = dword(e, layout::slot(0, layout::ID));
    let sid = e.client_to_server(leader)?;
    if let Some(c) = e.server_creature(sid)? {
        for follower in [1, 2] {
            if follower == 2 {
                step = step.map(|s| r(w(s) + w(s)));
            }
            let spot = add(step, position);
            if e.area_safe_location(c, spot, RESET_RADIUS, &mut out)? {
                set_vec(e, layout::slot(follower, layout::FOLLOW_POINT), out);
                e.party_write(layout::slot(follower, layout::FOLLOW_PATH), 0);
                follow_data::process_point(e, out, yaw)?;
            }
        }
    }
    follow_data::process_point(e, position, yaw)
}

// --- the frame -----------------------------------------------------------------------------------

const TURN_MOVE: f64 = 100.0;
const LEADER_MOVE: f64 = 1.0;
const FOLLOWER_FAR: f64 = 49.0;
const FIVE_METRES: f64 = 25.0;
const HALF: f64 = 0.5;
/// The video effects Update turns off when one of them is on and nothing asks for one.
const VIDEO_EFFECTS: [u32; 4] = [4, 7, 8, 9];

/// The calls Update makes to test the video effect on: asked again for each value
/// (4, 7, 8, 9) until one matches.
fn video_effect_is_one_of<E: ClientPartyEnv + ?Sized>(e: &mut E) -> Answer<bool> {
    for v in VIDEO_EFFECTS {
        if e.video_effect()? == v {
            return Ok(true);
        }
    }
    Ok(false)
}

/// 1. The video effects: with a leader character, a server app and no modal panel, the leader's
/// server creature's action queue is looked at (action 0x6f asks for its stats' effect, 0x72
/// for effect 4 and ends the look): the renderer's flag at with no 0x72 turns the
/// effect off; with neither action, an effect of 4, 7, 8 or 9 is turned off; 0x72 enables
/// effect 4, else 0x6f the stats' one. With a modal panel up, an effect of 4, 7, 8 or 9 is
/// turned off.
/// 2. With a leader character: the point half the scalar behind the leader is the turn point
/// when the old one is 10 m off; once the leader is a metre from its last position, that
/// position moves to the leader and the turn point moves the same distance towards the new
/// spot (both with the leader's turn).
/// 3. When the further follower is 7 m off the trail (squared 49) and no panel is up, the path
/// is tested (TestAndResetPath) and, unless it flipped, the follow points worked out again.
/// 4. The timer grows by `dt`; each follower with a follow info: once the timer reaches
/// ranges.2da row 16's SecondaryRange, a follower further than its PrimaryRange runs
/// k_hen_retreat; one that left 5 m of the leader runs k_hen_exit5m (its flag cleared), one
/// that came within 5 m k_hen_enter5m (flag set). The timer goes back to 0 after a retreat.
pub fn update<E: ClientPartyEnv + ?Sized>(e: &mut E, dt: f32) -> Answer<()> {
    let mut turn_point = vec(e, layout::TURN_POINT);
    let leader = get_character(e, 0)?;
    let panel = e.gui_busy()?;
    let server = e.server_app();
    match leader {
        Some(c) if server && !panel => {
            let id = e.client_id(c)?;
            let sid = e.client_to_server(id)?;
            let s = e.server_creature(sid)?.ok_or(Left)?;
            let mut wants_effect = false;
            let mut wants_off = false;
            for kind in e.action_types(s)? {
                if kind == ACTION_VIDEO {
                    wants_effect = true;
                } else if kind == ACTION_VIDEO_OFF {
                    wants_off = true;
                    break;
                }
            }
            if e.video_flag()? && !wants_off {
                e.disable_video_effect()?;
            } else if !wants_effect && !wants_off {
                if video_effect_is_one_of(e)? {
                    e.disable_video_effect()?;
                }
            } else if wants_off {
                e.enable_video_effect(4)?;
            } else if wants_effect {
                let effect = e.stats_video_effect(s)?;
                e.enable_video_effect(effect)?;
            }
        }
        _ => {
            if panel && video_effect_is_one_of(e)? {
                e.disable_video_effect()?;
            }
        }
    }
    if let Some(c) = leader {
        let facing = e.client_orientation(c)?;
        let angle = r(w(heading(facing)) * DEG_TO_RAD);
        // Quaternion((0, 0, 1) of, angle).
        let q = z_quaternion(angle);
        let position = e.client_position(c)?;
        let moved = sub(vec(e, layout::LEADER_LAST), position);
        let moved2 = dot(moved, moved);
        let half = r(w(float(e, layout::SCALAR)) * HALF);
        let behind = scale(facing, half);
        let spot = sub(position, behind);
        let off = sub(vec(e, layout::TURN_POINT), spot);
        if !(w(dot(off, off)) < TURN_MOVE) {
            set_vec(e, layout::TURN_POINT, spot);
            turn_point = spot;
            set_turn(e, q);
        }
        if !(w(moved2) < LEADER_MOVE) {
            set_vec(e, layout::LEADER_LAST, position);
            set_vec(e, layout::LEADER_LAST, position);
            let distance = sqrt_f(moved2);
            let toward = [0, 1, 2].map(|k| r(w(spot[k]) - w(turn_point[k])));
            let unit = normalize(toward);
            let step = unit.map(|u| r(w(distance) * w(u)));
            let to = [0, 1, 2].map(|k| r(w(step[k]) + w(turn_point[k])));
            set_vec(e, layout::TURN_POINT, to);
            set_turn(e, q);
        }
    }
    let furthest = follow_data::furthest_follower(e);
    if get_character(e, furthest)?.is_some() && !e.gui_busy()? {
        let off_trail = follow_data::point_on_line_distance_from_leader(e, furthest, true)?;
        if !(w(off_trail) < FOLLOWER_FAR) && !test_and_reset_path(e)? {
            recalculate_follow_point(e)?;
        }
    }
    let timer = r(w(float(e, layout::TIMER)) + w(dt));
    e.party_write(layout::TIMER, timer.to_bits());
    let mut primary = 0.0f32;
    e.ranges_float(0x10, PRIMARY, &mut primary)?;
    let primary = r(w(primary) * w(primary));
    let mut secondary = 0.0f32;
    e.ranges_float(0x10, SECONDARY, &mut secondary)?;
    let mut retreated = false;
    let mut slot = 1;
    while slot < int(e, layout::COUNT) {
        let id = dword(e, slot_at(slot, layout::ID, 4)?);
        let sid = e.client_to_server(id)?;
        let creature = e.server_creature(sid)?;
        if let Some(c) = creature
            && let Some(flag) = e.follow_flag(c)?
        {
            let leader = leader.ok_or(Left)?;
            let character = get_character(e, slot)?.ok_or(Left)?;
            let d = sub(e.client_position(leader)?, e.client_position(character)?);
            let distance = dot(d, d);
            let timer = float(e, layout::TIMER);
            if secondary <= timer && primary <= distance {
                retreated = true;
                e.run_script(RETREAT, sid)?;
            }
            let near = w(distance) <= FIVE_METRES;
            if !near && flag != 0 {
                e.run_script(EXIT_5M, sid)?;
                e.set_follow_flag(c, 0)?;
            } else if near && flag == 0 {
                e.run_script(ENTER_5M, sid)?;
                e.set_follow_flag(c, 1)?;
            }
        }
        slot += 1;
    }
    if retreated {
        e.party_write(layout::TIMER, 0);
    }
    Ok(())
}

// --- the party as a whole ----------------------------------------------------------------------

/// CSWParty::IsPartyTogether (queried by doors, triggers, the map, party selection, and the
/// area transition screen): checks that the server's player creature and every slot's creature
/// have hit points above 0 (a slot without a server creature passes).
pub fn is_party_together<E: ClientPartyEnv + ?Sized>(e: &mut E) -> Answer<bool> {
    let id = e.server_player_creature()?;
    let Some(c) = e.server_creature(id)? else { return Ok(false) };
    if e.current_hit_points(c)? <= 0 {
        return Ok(false);
    }
    let mut i = 0;
    while i < int(e, layout::COUNT) {
        let id = dword(e, slot_at(i, layout::ID, 4)?);
        let sid = e.client_to_server(id)?;
        if let Some(c) = e.server_creature(sid)?
            && e.current_hit_points(c)? <= 0
        {
            return Ok(false);
        }
        i += 1;
    }
    Ok(true)
}

/// Queried by party selection: returns whether the player's creature or any slot's
/// creature is in combat. No player creature: false.
pub fn any_in_combat<E: ClientPartyEnv + ?Sized>(e: &mut E) -> Answer<bool> {
    let player = e.player_creature_id()?;
    let sid = e.client_to_server(player)?;
    let Some(c) = e.server_creature(sid)? else { return Ok(false) };
    if e.in_combat(c)? {
        return Ok(true);
    }
    let mut i = 0;
    while i < int(e, layout::COUNT) {
        let id = dword(e, slot_at(i, layout::ID, 4)?);
        let sid = e.client_to_server(id)?;
        if let Some(c) = e.server_creature(sid)?
            && e.in_combat(c)?
        {
            return Ok(true);
        }
        i += 1;
    }
    Ok(false)
}

/// RotationArc: the shortest turn from `from` to `to` as a quaternion (w, x, y, z).
/// Both are normalized in place (Vector::Normalize); d is their dot product; d at or below -1
/// gives (0, 1, 0, 0), else s = sqrt((d + 1) + (d + 1)) and (s / 2, (from x to) / s). The game
/// also leaves the answer in the globals.. it uses as its buffer (nothing else reads
/// them); the Rust keeps no such buffer.
pub fn rotation_arc(from: Vec3, to: Vec3) -> [f32; 4] {
    let a = normalize(from);
    let b = normalize(to);
    // `fld to.y; fmul from.z; fld to.z; fmul from.y; fsubrp`: to.z from.y - to.y from.z (from x to).
    let cross = [
        r(w(b[2]) * w(a[1]) - w(b[1]) * w(a[2])),
        r(w(b[0]) * w(a[2]) - w(b[2]) * w(a[0])),
        r(w(b[1]) * w(a[0]) - w(b[0]) * w(a[1])),
    ];
    let d = r(w(b[2]) * w(a[2]) + (w(b[1]) * w(a[1]) + w(b[0]) * w(a[0])));
    // `fcomp -1.0; test ah, 0x41; jp`: on when d > -1 or unordered.
    if d <= -1.0 {
        return [0.0, 1.0, 0.0, 0.0];
    }
    let s = sqrt_f(r((w(d) + 1.0) + (w(d) + 1.0)));
    [r(w(s) / 2.0), r(w(cross[0]) / w(s)), r(w(cross[1]) / w(s)), r(w(cross[2]) / w(s))]
}

pub fn selection_spot<E: ClientPartyEnv + ?Sized>(e: &E, position: Vec3, direction: Vec3, slot: i32) -> Vec3 {
    if slot == 0 {
        return position;
    }
    if slot < 0 {
        return [0.0; 3];
    }
    let q = rotation_arc([0.0, 1.0, 0.0], direction);
    let offset = if (1..3).contains(&slot) {
        vec(e, layout::slot(slot, layout::OFFSET))
    } else {
        // 4-player Co-op / expanded party slot beyond the 3-slot fixed client array.
        [0.0, -1.5 * (slot - 1) as f32, 0.0]
    };
    let turned = turn(q, offset, e.rotation_shortcut());
    add(position, turned)
}

// --- the leader ----------------------------------------------------------------------------------

/// A target that never comes round (not in the slots) would loop forever in the game: Left after
/// three rotations. The new leader's server creature is used without a test (Left for none).
pub fn set_leader<E: ClientPartyEnv + ?Sized>(e: &mut E, index: i32) -> Answer<()> {
    let old_first = dword(e, layout::slot(0, layout::ID));
    let mut target = INVALID;
    if int(e, layout::COUNT) <= 1 || index == 0 {
        return Ok(());
    }
    if index == -2 {
        let count = int(e, layout::COUNT).min(layout::SLOTS);
        for slot in 1..count {
            let cand = dword(e, layout::slot(slot, layout::ID));
            if cand == INVALID {
                continue;
            }
            let sid = e.client_to_server(cand)?;
            if let Some(c) = e.server_creature(sid)?
                && !e.can_lead(c)?
            {
                continue;
            }
            target = cand;
            break;
        }
    } else if index == -3 {
        for slot in 0..3 {
            let id = dword(e, layout::slot(slot, layout::ID));
            let sid = e.client_to_server(id)?;
            if let Some(c) = e.server_creature(sid)?
                && e.is_pc(c)? != 0
            {
                if e.can_lead(c)? {
                    target = dword(e, layout::slot(slot, layout::ID));
                }
                break;
            }
        }
    } else if index > 0 && index < int(e, layout::COUNT) {
        let cand = dword(e, slot_at(index, layout::ID, 4)?);
        if cand != INVALID {
            let sid = e.client_to_server(cand)?;
            let allowed = match e.server_creature(sid)? {
                Some(c) => e.can_lead(c)?,
                None => true,
            };
            if allowed {
                target = cand;
            }
        }
    }
    if target == INVALID {
        return Ok(());
    }
    let mut last_target = INVALID;
    if get_character(e, 0)?.is_some() {
        let c = get_character(e, 0)?.ok_or(Left)?;
        if e.server_creature_of(c)?.is_some() {
            let c = get_character(e, 0)?.ok_or(Left)?;
            let s = e.server_creature_of(c)?.ok_or(Left)?;
            last_target = e.last_target(s)?;
        }
    }
    e.party_write(layout::slot(0, layout::TARGET), last_target);
    e.set_last_target(last_target)?;
    let mut rotations = 0;
    while dword(e, layout::slot(0, layout::ID)) != target {
        rotations += 1;
        if rotations > 3 {
            return Err(Left);
        }
        let first = dword(e, layout::slot(0, layout::ID));
        let first_target = dword(e, layout::slot(0, layout::TARGET));
        let first_message = dword(e, layout::slot(0, layout::COMBAT_MESSAGE));
        let mut i = 0;
        while i < 2 {
            let id = dword(e, layout::slot(i + 1, layout::ID));
            e.party_write(layout::slot(i, layout::ID), id);
            let t = dword(e, layout::slot(i + 1, layout::TARGET));
            e.party_write(layout::slot(i, layout::TARGET), t);
            let m = dword(e, layout::slot(i + 1, layout::COMBAT_MESSAGE));
            e.party_write(layout::slot(i, layout::COMBAT_MESSAGE), m);
            if dword(e, layout::slot(i, layout::ID)) == INVALID {
                break;
            }
            i += 1;
        }
        e.party_write(layout::slot(i, layout::ID), first);
        e.party_write(layout::slot(i, layout::TARGET), first_target);
        e.party_write(layout::slot(i, layout::COMBAT_MESSAGE), first_message);
    }
    let leader_client = e.client_creature(target)?;
    if let Some(c) = leader_client {
        e.update_room(c)?;
    }
    if dword(e, layout::LEADING) == 0 {
        return Ok(());
    }
    let mut leader_primary = 0.0f32;
    let mut leader_secondary = 0.0f32;
    let mut follower_primary = 0.0f32;
    let mut follower_secondary = 0.0f32;
    e.ranges_float(0xc, PRIMARY, &mut leader_primary)?;
    e.ranges_float(0xc, SECONDARY, &mut leader_secondary)?;
    e.ranges_float(0xb, PRIMARY, &mut follower_primary)?;
    e.ranges_float(0xb, SECONDARY, &mut follower_secondary)?;
    let first = dword(e, layout::slot(0, layout::ID));
    let sid = e.client_to_server(first)?;
    let leader = e.server_creature(sid)?;
    let target_sid = e.client_to_server(target)?;
    e.table_set_leader(target_sid)?;
    let leader = leader.ok_or(Left)?;
    e.set_player_game_object(leader)?;
    e.set_perception_ranges(leader, leader_primary, leader_secondary)?;
    let old = e.client_creature(old_first)?;
    if let Some(old) = old
        && old_first != target
        && let Some(old_server) = e.server_creature_of(old)?
    {
        e.clear_perception(leader)?;
        e.set_visibility_list(leader, Some(old_server))?;
        e.set_perception_ranges(old_server, follower_primary, follower_secondary)?;
        e.set_visibility_list(old_server, None)?;
        e.update_visible_list(old_server)?;
    }
    if old_first != dword(e, layout::slot(0, layout::ID)) {
        let first = dword(e, layout::slot(0, layout::ID));
        let sid = e.client_to_server(first)?;
        e.run_script(LEADER_CHANGED, sid)?;
        for slot in 0..3 {
            e.party_write(layout::slot(slot, layout::DIRECTION), 1);
        }
    }
    let target_id = dword(e, layout::slot(0, layout::TARGET));
    e.set_last_target(target_id)?;
    if let Some(c) = leader_client {
        let combat = e.client_flags(c)? & 1;
        e.set_combat_mode(combat)?;
        if e.client_flags(c)? & 1 != 0 {
            let message = dword(e, layout::slot(0, layout::COMBAT_MESSAGE));
            if message != NO_COMBAT_MESSAGE {
                e.gui_combat_message(message)?;
            }
        }
    }
    Ok(())
}

pub fn add_character<E: ClientPartyEnv + ?Sized>(e: &mut E, id: u32) -> Answer<i32> {
    let mut slot = -1;
    if id == INVALID {
        return Ok(-1);
    }
    let server = e.server_app();
    let creature = if server {
        let sid = e.client_to_server(id)?;
        e.server_creature(sid)?
    } else {
        None
    };
    let Some(c) = creature else { return Ok(-1) };
    for i in 0..3 {
        let held = dword(e, layout::slot(i, layout::ID));
        if held == id {
            return Ok(i);
        }
        if dword(e, layout::slot(i, layout::ID)) != INVALID {
            continue;
        }
        e.party_write(layout::slot(i, layout::ID), id);
        e.party_write(layout::slot(i, layout::STATE), 0xffff_ffff);
        if i == 0 {
            let mut primary = 0.0f32;
            let mut secondary = 0.0f32;
            e.ranges_float(0xc, PRIMARY, &mut primary)?;
            e.ranges_float(0xc, SECONDARY, &mut secondary)?;
            e.send_inventory_status()?;
            e.set_perception_ranges(c, primary, secondary)?;
        } else {
            let mut primary = 0.0f32;
            let mut secondary = 0.0f32;
            e.ranges_float(0xb, PRIMARY, &mut primary)?;
            e.ranges_float(0xb, SECONDARY, &mut secondary)?;
            e.set_perception_ranges(c, primary, secondary)?;
            e.add_follow_action(c)?;
        }
        let count = int(e, layout::COUNT).wrapping_add(1);
        e.party_write(layout::COUNT, count as u32);
        slot = i;
        break;
    }
    if e.player_creature_id()? == id && server {
        e.transfer_inventory(c)?;
    }
    if server {
        let not_ready = e.area_not_ready()?;
        let sid = e.client_to_server(id)?;
        if e.table_is_leader(sid)? {
            if not_ready {
                e.set_future_leader(id)?;
            } else {
                set_leader(e, slot)?;
            }
        } else {
            let first = dword(e, layout::slot(0, layout::ID));
            let sid = e.client_to_server(first)?;
            if !e.table_is_leader(sid)? && e.is_pc(c)? != 0 {
                set_leader(e, slot)?;
            }
        }
    }
    e.party_write(layout::ADDED, 1);
    Ok(slot)
}
