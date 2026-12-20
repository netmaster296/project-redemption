//! AIActionPhysicalAttacks has two halves joined at. [`approach`] is the head: the
//! node's words read back, the attacker and target checked, the line of
//! sight, the distances on the ground, and, out of reach (or too close: a step back), the attack
//! queued again behind the moves that bring it into reach; it answers [`Approach::Engage`] when
//! the attack goes on into the round. [`engage`] is the rest from the round's pause on
//! (ResolveEngagedState, StartCombatRound, the special attack, the pause, ResolveAttack).
//! [`physical_attacks`] runs both. A replay can stop between them (tsl-sim waits there for the
//! recording's attack).
//!
//! What the heads hand the rest of the server goes through [`HeadCalls`] (Left by default): the
//! queue's AddActionToFront and AddMoveToPointActionToFront with the game's parameters, the
//! walker's pathfinding record, the area's ClearLineOfSight and
//! TestDirectLine, GetUseRange for doors and placeables, the client party bar's messages.

use tsl_rules::BaseItemField;
use tsl_rules::combat::held;
use tsl_rules::stats::{SLOT_RIGHT, has_feat};

use crate::cast::{CastWorld, combat_action_cast};
use crate::round::{self, ANIMATION_ATTACK, INVALID, round_of};
use crate::*;

/// What RunActions does with a handler's answer: 1 keep running it, 2 done (taken off), 3
/// failed (its group taken off), 4 taken off and the queue run again.
pub const IN_PROGRESS: u32 = 1;
pub const DONE: u32 = 2;
pub const FAILED: u32 = 3;
pub const REQUEUE: u32 = 4;

/// The action kinds the heads queue.
pub const ACTION_ATTACK: u32 = 0xc;
pub const ACTION_CHECK_MOVE_TO_OBJECT_RADIUS: u32 = 0x11;
pub const ACTION_CHECK_MOVE_TO_POINT_RADIUS: u32 = 0x12;
pub const ACTION_CHANGE_FACING_OBJECT: u32 = 0x13;

/// The choreographed (paired) animation and the attack animation.
pub const ANIMATION_CHOREOGRAPHED: u16 = 0x277d;
/// CGameObject +8: the object types the heads tell apart.
pub const TYPE_CREATURE: u8 = 5;
pub const TYPE_PLACEABLE: u8 = 9;
pub const TYPE_DOOR: u8 = 10;
/// The client party bar's messages: "attacking" (0x1b2c7) and "moving to attack" (0xa5ed).
pub const PARTY_MESSAGE_ATTACKING: u32 = 0x1b2c7;
pub const PARTY_MESSAGE_APPROACHING: u32 = 0xa5ed;
/// The feedback message for no line of sight (0xda).
pub const FEEDBACK_NO_LINE_OF_SIGHT: u16 = 0xda;
/// The turret whose round never reaches out of its range.
pub const TURRET_TAG: &[u8] = b"g_turretbl002";
/// The creature's stats' word values whose moves only the leader makes (0xb, 0xc).
const FOLLOWS_LEADER: [u32; 2] = [0xb, 0xc];
/// The lightsaber throw feats (0x65, then 0x66 and 0x67 improved) and its effect (0x66).
pub const FEAT_LIGHTSABER_THROW: u16 = 0x65;
pub const FEAT_LIGHTSABER_THROW_2: u16 = 0x66;
pub const FEAT_LIGHTSABER_THROW_3: u16 = 0x67;
pub const EFFECT_LIGHTSABER_THROW: u16 = 0x66;
/// The special attack whose Whirlwind needs no weapon (0xdc).
const SPECIAL_UNARMED: u16 = 0xdc;

/// The creature fields the heads write or read (CSWSCreature offsets).
pub mod field {
    use crate::CreatureField;
    /// : the combat script's countdown (3000 at every attack action).
    pub const COMBAT_SCRIPT_TIMER: CreatureField = CreatureField(0x570, 4);
    pub const LOST_SIGHT_AT: [CreatureField; 3] = [CreatureField(0x558, 4), CreatureField(0x55c, 4), CreatureField(0x560, 4)];
    /// : the attack target (OBJECT_INVALID after a lost line of sight).
    pub const ATTACK_TARGET: CreatureField = CreatureField(0x548, 4);
    /// : the "dies at -10" flag (the PC side of the difficulty settings).
    pub const PC_SIDE: CreatureField = CreatureField(0x10e8, 4);
    /// : the AI state word (bits 0x80 and 4 let it attack).
    pub const AI_STATE: CreatureField = CreatureField(0x1114, 2);
    /// : the encounter the creature was spawned by.
    pub const ENCOUNTER: CreatureField = CreatureField(0x1148, 4);
}

/// One of AddActionToFront's parameter pairs (type 1 an integer, 2 a float, 3 an object), as
/// the node keeps it (a word).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ActionParam {
    Int(u32),
    Float(f32),
    Object(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveToFront {
    pub group: u16,
    pub point: [f32; 3],
    pub area: u32,
    pub target: u32,
    pub run: u32,
    pub range: f32,
    pub timeout: f32,
    pub client_path: u32,
    pub client_path_id: u32,
    pub formation: u32,
    pub bits_7: u32,
    pub shorten: u32,
    pub bit_9: u32,
    pub offset: [f32; 2],
    pub timer: (u32, u32),
    pub bit_10: u32,
}

impl MoveToFront {
    /// A move with everything after the timeout 0 but bit 10.
    #[allow(clippy::too_many_arguments)]
    pub fn new(group: u16, point: [f32; 3], area: u32, target: u32, run: u32, range: f32, timeout: f32, bit_10: u32) -> MoveToFront {
        MoveToFront { group, point, area, target, run, range, timeout, client_path: 0, client_path_id: 0, formation: 0, bits_7: 0, shorten: 0, bit_9: 0, offset: [0.0; 2], timer: (0, 0), bit_10 }
    }
}

/// An action node as a handler reads it: its group and its parameter words ( on
/// a word each; a word past the node's parameters reads 0).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActionNode {
    pub group: u16,
    pub words: Vec<u32>,
}

impl ActionNode {
    pub fn word(&self, i: usize) -> u32 {
        self.words.get(i).copied().unwrap_or(0)
    }

    /// `memcpy(node + 0x38 + 4 i, &value, 4)`.
    pub fn set_word(&mut self, i: usize, value: u32) {
        if self.words.len() <= i {
            self.words.resize(i + 1, 0);
        }
        self.words[i] = value;
    }
}

/// What the heads ask of the rest of the server beyond tsl-combat's other traits. Left by
/// default: an implementation answers what it models.
pub trait HeadCalls: Handles {
    /// CSWPartyMemberData::SetCombatMessage(strref) on the client party's entry for the creature
    /// (CSWParty::GetIndex of its client id; nothing when it isn't in the client's party).
    fn party_combat_message(&mut self, _c: Self::Creature, _strref: u32) -> Answer<()> {
        Err(Left)
    }
    fn set_pathing_goal_range(&mut self, _c: Self::Creature, _range: f32) -> Answer<()> {
        Err(Left)
    }
    /// ... the goal object written.
    fn set_pathing_goal(&mut self, _c: Self::Creature, _goal: u32) -> Answer<()> {
        Err(Left)
    }
    fn set_pathing_ignored(&mut self, _c: Self::Creature, _object: u32) -> Answer<()> {
        Err(Left)
    }
    /// ... the radius (+4) and height TestDirectLine walks with.
    fn pathing_radius_height(&self, _c: Self::Creature) -> Answer<(f32, f32)> {
        Err(Left)
    }
    /// CSWSCreature::GetUseRange(target, &position, &range, flag5, flag6): the range
    /// and the use point (`position` is what the caller passed in).
    fn use_range(&mut self, _c: Self::Creature, _target: u32, _position: [f32; 3], _flag5: u32, _flag6: u32) -> Answer<(f32, [f32; 3])> {
        Err(Left)
    }
    /// on a door: its use point nearest `from`.
    fn door_use_point(&mut self, _door: u32, _from: [f32; 3]) -> Answer<[f32; 3]> {
        Err(Left)
    }
    /// CSWSPlaceable::GetNearestActionPoint(&point, from).
    fn placeable_action_point(&mut self, _placeable: u32, _from: [f32; 3]) -> Answer<[f32; 3]> {
        Err(Left)
    }
    /// CSWSArea::ClearLineOfSight(from, to, &hit, &object, own id, target id, ranged, 0) in the
    /// creature's area.
    fn line_of_sight(&self, _c: Self::Creature, _from: [f32; 3], _to: [f32; 3], _target: u32, _ranged: u32) -> Answer<bool> {
        Err(Left)
    }
    /// CServerExoApp::TestDirectLine(own id, area, from, to, &radius, height, 1, &hit): the
    /// answer (1 clear) and the hit report's point (+4; only read when not clear).
    fn direct_line(&self, _c: Self::Creature, _from: [f32; 3], _to: [f32; 3], _radius: f32, _height: f32) -> Answer<(i32, [f32; 3])> {
        Err(Left)
    }
    /// TestDirectLine's own store before the area's test (the module's area's, the
    /// walker the test moves, becomes the creature's pathing record ). Made just before each
    /// `direct_line`; nothing by default (a world without the field).
    fn direct_line_walker(&mut self, _c: Self::Creature) -> Answer<()> {
        Ok(())
    }
    /// CSWSObject::AddActionToFront(kind, group, the parameter pairs).
    fn add_action_to_front(&mut self, _c: Self::Creature, _kind: u32, _group: u16, _params: &[ActionParam]) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::AddMoveToPointActionToFront.
    fn add_move_to_front(&mut self, _c: Self::Creature, _mv: &MoveToFront) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::IsCreature: appearance.2da's MODELTYPE starts with S or L.
    fn is_creature_model(&self, _c: Self::Creature) -> Answer<bool> {
        Err(Left)
    }
    /// CExoString::CompareNoCase of the object's tag with `tag`.
    fn tag_is(&self, _c: Self::Creature, _tag: &[u8]) -> Answer<bool> {
        Err(Left)
    }
    /// CSWParty::GetCharacter(0) of the client's party, as its server creature's id
    /// (OBJECT_INVALID for none).
    fn party_leader_id(&self) -> Answer<u32> {
        Err(Left)
    }
    /// The stats' word (AIState, the party AI's style; CSWGuiScriptSelect writes it).
    fn stats_ai_state(&self, _c: Self::Creature) -> Answer<u16> {
        Err(Left)
    }
    /// A creature target that is in no area: its (the area it is going to) and
    fn limbo(&self, _victim: Self::Creature) -> Answer<(u32, [f32; 3])> {
        Err(Left)
    }
    /// CSWSCreature::RunEquip(item, slot, flag) (AIActionCombat's case 6).
    fn run_equip(&mut self, _c: Self::Creature, _item: u32, _slot: u32, _flag: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::RunUnequip(item, slot, 1, 0, flag, 0) (case 7).
    fn run_unequip(&mut self, _c: Self::Creature, _item: u32, _slot: u32, _flag: u32) -> Answer<()> {
        Err(Left)
    }
    fn item_cast_facts(&self, _c: Self::Creature, _item: u32, _property: u32) -> Answer<Option<ItemCastFacts>> {
        Err(Left)
    }
    /// CSWSCreature::AddItemCastSpellActions(item, property, p3, point, target, p84, p48, 1, 1).
    #[allow(clippy::too_many_arguments)]
    fn add_item_cast_spell_actions(&mut self, _c: Self::Creature, _item: u32, _property: u32, _p3: u32, _point: [u32; 3], _target: u32, _p84: u32, _p48: u32) -> Answer<()> {
        Err(Left)
    }
    /// (case 13, the re-target action).
    fn retarget_action(&mut self, _c: Self::Creature, _flag: u32, _target: u32) -> Answer<()> {
        Err(Left)
    }
    /// on the creature's object (case 14).
    fn weapon_switch_action(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
}

/// What AIActionCombat's item cast reads about the item and its spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemCastFacts {
    pub row: u32,
    pub force_hostile: i32,
    pub remapped: u32,
    pub spell_154: Option<u32>,
    pub base_item_ac: u8,
}

/// Everything the heads need.
pub trait HeadWorld: CastWorld + HeadCalls {}

impl<T: CastWorld + HeadCalls> HeadWorld for T {}

// --- numerics ----------------------------------------------------------------------------------

/// Vector::operator-=: `a - b`, each a float.
pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// operator*, which returns `b + a`, each a float.
pub fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (b[i] as f64 + a[i] as f64) as f32)
}

/// vectorComponentMult: `s * v`, each a float.
pub fn scale(v: [f32; 3], s: f32) -> [f32; 3] {
    v.map(|c| (s as f64 * c as f64) as f32)
}

/// dotProd: `(a.x b.x + a.y b.y) + a.z b.z` at double precision, a float.
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    let p: [f64; 3] = std::array::from_fn(|i| a[i] as f64 * b[i] as f64);
    ((p[0] + p[1]) + p[2]) as f32
}

/// The squared distance on the ground from `from` to `to` (the difference's z zeroed, dotProd).
pub fn ground_distance2(from: [f32; 3], to: [f32; 3]) -> f32 {
    let mut d = sub(from, to);
    d[2] = 0.0;
    dot(d, d)
}

/// `x * x` stored as a float.
fn square(x: f32) -> f32 {
    (x as f64 * x as f64) as f32
}

/// `d2 < desired^2 - 0.2` (the square a float, the difference a double): too close.
pub fn too_close(d2: f32, desired: f32) -> bool {
    (d2 as f64) < square(desired) as f64 - 0.200_000_002_980_232_24
}

/// `(max + 0.1)^2` with the sum and the square each a float: the reach.
pub fn reach2(max: f32) -> f32 {
    square((max as f64 + 0.100_000_001_490_116_12) as f32)
}

/// A float plus a double constant, stored.
fn plus(x: f32, k: f64) -> f32 {
    (x as f64 + k) as f32
}

/// CSWSCreature::RangeWeaponEquipped: the right hand's base item is ranged.
pub fn range_weapon_equipped<W: CombatWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    let Some(item) = held(w, c, SLOT_RIGHT)? else { return Ok(false) };
    let base = w.item_base(item)?.need()?;
    Ok(w.base_field(base, BaseItemField::Ranged) as u8 != 0)
}

/// CSWSCreature::DesiredAttackRange(target, choreographed): a creature target's
/// (tsl-combat's `range`), a door's or placeable's use range (GetUseRange from its position)
/// 1.5 for another object, 0 for none.
pub fn desired_attack_range<W: HeadWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32, choreographed: bool) -> Answer<f32> {
    if let Some(r) = crate::range::desired_attack_range(w, c, target, choreographed)? {
        return Ok(r);
    }
    match w.game_object(target)? {
        None => Ok(0.0),
        Some((TYPE_DOOR | TYPE_PLACEABLE, _, position)) => Ok(w.use_range(c, target, position, 0, 0)?.0),
        Some(_) => Ok(1.5),
    }
}

// --- the small functions only the heads call ------------------------------------------------

/// : whether the attacker may attack what it sees: always for a door
/// or placeable target or a party member; else the target must be in its visible list, seen
/// (bit 0), not invisible to it (bit 4), and with `flag` not of listen field 1 (bits 2-3).
pub fn can_see_target<W: HeadWorld + ?Sized>(w: &W, c: W::Creature, target: u32, flag: u32) -> Answer<bool> {
    let door_or_placeable = matches!(w.game_object(target)?, Some((TYPE_DOOR | TYPE_PLACEABLE, ..)));
    if door_or_placeable || w.party_member(c) != 0 {
        return Ok(true);
    }
    let Some(flags) = w.visible_flags_of(c, target)? else { return Ok(false) };
    Ok(!((flag != 0 && flags >> 2 & 3 == 1) || flags >> 4 & 1 != 0 || flags & 1 == 0))
}

pub fn throw_distance2(own: [f32; 3], theirs: [f32; 3]) -> f32 {
    let d = sub(own, theirs);
    let p: [f64; 3] = std::array::from_fn(|i| d[i] as f64 * d[i] as f64);
    ((p[0] + p[1]) + p[2]) as f32
}

/// `fcomp qword [100.0]; fnstsw; test ah, 1; jne`: the throw goes on unless
/// the distance is below 100.0 or unordered (C0 set either way).
pub fn throw_far_enough(d2: f32) -> bool {
    d2 as f64 >= 100.0
}

/// : a lightsaber throw instead of the attack. For a creature
/// target, no feat yet, the attacker with Lightsaber Throw (0x65) and a lightsaber in either
/// hand, at least 10 m away ([`throw_distance2`] against 100.0) and a direct line
/// to it: the throw's effect (0x66, object 0 the target, integer 0 = 0) applied to the attacker
/// and the feat set to its best throw feat. Answers whether it threw.
pub fn lightsaber_throw<W: HeadWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32, feat: &mut u16) -> Answer<bool> {
    let Some(o) = w.object_by_id(target)? else { return Ok(false) };
    let Some(victim) = w.object_creature(o)? else { return Ok(false) };
    if *feat != 0 {
        return Ok(false);
    }
    let stats = w.creature_stats(c).need()?;
    if !has_feat(w, stats, FEAT_LIGHTSABER_THROW) || !crate::roll::lightsaber_in_hand(w, c)? {
        return Ok(false);
    }
    let own = w.object_position(w.creature_as_object(c));
    let theirs = w.object_position(w.creature_as_object(victim));
    if !throw_far_enough(throw_distance2(own, theirs)) {
        return Ok(false);
    }
    // The target's id: the object's +4. The walk
    // is tested with an empty resref area (TestDirectLine's wrapper doesn't look at it: CSWSModule::GetArea
    // takes none) and flags 0, 0 (no report).
    w.set_pathing_ignored(c, w.object_id(o))?;
    let (radius, height) = w.pathing_radius_height(c)?;
    w.direct_line_walker(c)?;
    let (line, _) = w.direct_line(c, own, theirs, radius, height)?;
    if line != 1 {
        return Ok(false);
    }
    // CGameEffect(1), its type, SetObjectID(0, target), SetInteger(0, 0): no SetCreator.
    let mut effect = NewEffect::new(EFFECT_LIGHTSABER_THROW, INVALID).int(0, 0);
    effect.objects.push((0, target));
    w.apply_new_effect(c, effect, 0, 0)?;
    *feat = if has_feat(w, stats, FEAT_LIGHTSABER_THROW_3) {
        FEAT_LIGHTSABER_THROW_3
    } else if has_feat(w, stats, FEAT_LIGHTSABER_THROW_2) {
        FEAT_LIGHTSABER_THROW_2
    } else {
        FEAT_LIGHTSABER_THROW
    };
    Ok(true)
}

/// : the node's first word becomes the target (the game writes
/// the attack's "forced" word, not its target), then turn (`round::retarget`).
pub fn retarget_node<W: CombatWorld + ?Sized>(w: &mut W, c: W::Creature, target: u32, node: &mut ActionNode) -> Answer<()> {
    node.set_word(0, target);
    round::retarget(w, c, target)
}

// --- AIActionPhysicalAttacks ---------------------------------------------------------------------

/// The attack node's words as AIActionPhysicalAttacks reads them back: forced, target, kind,
/// animation, duration, flag, the feat (a word's low half), and with `forced` the three more
/// (else 0, 4, 0).
pub fn attack_params(node: &ActionNode) -> AttackActionParams {
    let forced = node.word(0);
    AttackActionParams {
        forced,
        target: node.word(1),
        kind: node.word(2),
        animation: node.word(3),
        duration: node.word(4) as i32,
        flag: node.word(5),
        special: node.word(6) as u16,
        forced_a: if forced != 0 { node.word(7) } else { 0 },
        forced_result: if forced != 0 { node.word(8) } else { 4 },
        forced_b: if forced != 0 { node.word(9) } else { 0 },
    }
}

/// What the head hands the round half: the attack's parameters as the head left them (the
/// animation and the feat may have changed), whether the attacker's appearance can run
/// (RUNDIST, for a creature target), the squared ground distance, the maximum range and whether
/// it threw its lightsaber.
#[derive(Clone, Debug, PartialEq)]
pub struct Engage {
    pub params: AttackActionParams,
    pub runs: bool,
    pub distance2: f32,
    pub max: f32,
    pub thrown: bool,
}

/// The head's outcome: the handler's answer, or on into the round.
#[derive(Clone, Debug, PartialEq)]
pub enum Approach {
    Return(u32),
    Engage(Engage),
}

/// AIActionPhysicalAttacks' first test: the attack stops (
/// 3) for a dead attacker, a party member at no hit points, an AI state word without bit 0x80
/// or bit 4, or a target that is the attacker itself.
pub fn attack_stops(dead: bool, party: bool, hit_points: i16, ai_state: u16, target: u32, own: u32) -> bool {
    dead || (party && hit_points < 1) || ai_state & 0x80 != 0x80 || ai_state & 4 != 4 || target == own
}

/// AIActionPhysicalAttacks up to (see the module's text).
pub fn approach<W: HeadWorld + ?Sized>(w: &mut W, c: W::Creature, node: &mut ActionNode) -> Answer<Approach> {
    use Approach::Return;
    let own = w.creature_id(c);
    w.set_pathing_goal_range(c, 0.0)?;
    w.set_pathing_goal(c, INVALID)?;
    w.set_creature_field(c, field::COMBAT_SCRIPT_TIMER, 3000);
    let mut p = attack_params(node);
    let target = p.target;
    let party = w.party_member(c) != 0;
    if party {
        w.party_combat_message(c, PARTY_MESSAGE_ATTACKING)?;
    }
    let ai_state = w.creature_field(c, field::AI_STATE) as u16;
    let dead = w.dead(c)?;
    let hp = if party { w.current_hit_points(c)? } else { 1 };
    if attack_stops(dead, party, hp, ai_state, target, own) {
        round::stop_attacking(w, c)?;
        return Ok(Return(FAILED));
    }
    // The target: an object, not dead, not a party member at no
    // hit points, and seen.
    let Some(object) = w.object_by_id(target)? else { return Ok(Return(DONE)) };
    let victim = w.object_creature(object)?;
    let down = match victim {
        Some(v) => w.party_member(v) != 0 && w.current_hit_points(v)? < 1,
        None => false,
    };
    if w.object_dead(object)? || down || !can_see_target(w, c, target, 1)? {
        return Ok(Return(DONE));
    }
    let (kind, target_area, mut target_at) = w.game_object(target)?.need()?;
    let door = kind == TYPE_DOOR;
    let placeable = kind == TYPE_PLACEABLE;
    let choreographed = crate::range::resolve_choreographed_state(w, c, target)?;
    if choreographed {
        p.animation = ANIMATION_CHOREOGRAPHED as u32;
    }
    if door {
        w.set_pathing_goal(c, target)?;
        let (range, at) = w.use_range(c, target, target_at, 1, 0)?;
        target_at = at;
        w.set_pathing_goal_range(c, range)?;
    }
    let max = w.max_attack_range(c, target, choreographed as u32, 0)?;
    let mut desired = desired_attack_range(w, c, target, choreographed)?;
    let own_at = w.object_position(w.creature_as_object(c));
    let mut eyes = own_at;
    eyes[2] = plus(eyes[2], 1.5);
    let mut look_at = if door || placeable {
        let (_, at) = w.use_range(c, target, [0.0; 3], 0, 0)?;
        target_at = at;
        at
    } else {
        w.object_position(object)
    };
    look_at[2] = plus(look_at[2], 1.5);
    let mut sight = false;
    let own_area = w.area_of(c)?;
    if own_area != 0 {
        eyes[2] = plus(eyes[2], 0.009_999_999_776_482_582);
        look_at[2] = plus(look_at[2], -0.009_999_999_776_482_582);
        let ranged = range_weapon_equipped(w, c)?;
        sight = w.line_of_sight(c, eyes, look_at, target, ranged as u32)?;
        // (Melee in sight of a creature: the pathing record's and +8 are set and put back
        // at once - nothing changes.)
        if !sight {
            let lost: [u32; 3] = std::array::from_fn(|i| w.creature_field(c, field::LOST_SIGHT_AT[i]));
            let here = own_at.map(f32::to_bits);
            // operator== compares the floats: the same place (0.0 == -0.0 too).
            let same = (0..3).all(|i| f32::from_bits(lost[i]) == f32::from_bits(here[i]));
            if same && w.creature_field(c, field::PC_SIDE) != 0 {
                w.send_feedback(c, FEEDBACK_NO_LINE_OF_SIGHT, None);
                for f in field::LOST_SIGHT_AT {
                    w.set_creature_field(c, f, 0);
                }
                w.set_creature_field(c, field::ATTACK_TARGET, INVALID);
                let range = w.max_attack_range(c, own, 0, 1)?;
                let found = w.find_new_target(c, range, target, INVALID)?;
                if found == INVALID {
                    round::stop_attacking(w, c)?;
                    return Ok(Return(DONE));
                }
                if let Some((TYPE_CREATURE, ..)) = w.game_object(found)? {
                    retarget_node(w, c, found, node)?;
                    return Ok(Return(IN_PROGRESS));
                }
                round::stop_attacking(w, c)?;
                return Ok(Return(DONE));
            }
            for (i, f) in field::LOST_SIGHT_AT.into_iter().enumerate() {
                w.set_creature_field(c, f, here[i]);
            }
        } else {
            for f in field::LOST_SIGHT_AT {
                w.set_creature_field(c, f, 0);
            }
        }
    }
    let victim_at = w.object_position(object);
    let mut d = sub(own_at, target_at);
    d[2] = 0.0;
    let d2 = dot(d, d);
    let mut approach_at = [0.0f32; 3];
    if too_close(d2, desired) || door {
        if door {
            let v = crate::roll::normalize(sub(target_at, victim_at));
            approach_at = add(target_at, scale(scale(v, desired), 2.0));
        } else {
            let n = crate::roll::normalize([-d[0], -d[1], -d[2]]);
            approach_at = sub(victim_at, scale(n, desired));
        }
        let (radius, height) = w.pathing_radius_height(c)?;
        w.direct_line_walker(c)?;
        let (line, hit) = w.direct_line(c, own_at, approach_at, radius, height)?;
        if line != 1 {
            approach_at = hit;
            desired = crate::roll::magnitude(sub(victim_at, approach_at));
        }
    }
    let mut door_distance2 = 0.0f32;
    if door {
        let mut e = sub(own_at, approach_at);
        e[2] = 0.0;
        door_distance2 = dot(e, e);
    }
    let mut runs = true;
    if victim.is_some() {
        let row = w.appearance_row(c)?;
        let (run_distance, _) = w.float_entry(Table::Appearance, row as i32, c"RUNDIST")?;
        if (run_distance as f64) < 0.000_099_999_997_473_787_52 {
            runs = false;
        }
    }
    let mut thrown = false;
    if runs {
        let out = w.area_of(c)? != target_area
            || d2 > reach2(max)
            || (too_close(d2, desired) && !party)
            || !sight
            || (door && door_distance2 > square(desired));
        if out {
            let ranged = range_weapon_equipped(w, c)?;
            let mut move_close = too_close(d2, desired) || (door && door_distance2 > square(desired));
            if w.creature_field(c, creature_field::ATTACK_FLAG) != 0 {
                round::stop_attacking(w, c)?;
                return Ok(Return(FAILED));
            }
            let Some(area) = approach_area(w, c, target_area, victim, &mut target_at)? else {
                round::stop_attacking(w, c)?;
                return Ok(Return(FAILED));
            };
            let mut feat = p.special;
            if sight {
                thrown = lightsaber_throw(w, c, target, &mut feat)?;
                p.special = feat;
            }
            if !thrown {
                queue_approach(w, c, node.group, &p, target, area, target_at, desired, max, ranged, &mut move_close, door, placeable, approach_at, door_distance2, d2, victim)?;
                return Ok(Return(DONE));
            }
        }
    }
    Ok(Approach::Engage(Engage { params: p, runs, distance2: d2, max, thrown }))
}

pub fn approach_area<W: HeadWorld + ?Sized>(w: &mut W, c: W::Creature, target_area: u32, victim: Option<W::Creature>, target_at: &mut [f32; 3]) -> Answer<Option<u32>> {
    if target_area != 0 {
        return Ok(Some(w.area_id(target_area)?));
    }
    match victim {
        Some(v) if w.creature_field(c, field::ENCOUNTER) == INVALID => {
            let (area, at) = w.limbo(v)?;
            *target_at = at;
            Ok(Some(area))
        }
        _ => Ok(None),
    }
}

pub const REQUEUED_FEAT_WORD: usize = 6;
/// The bits of [`REQUEUED_FEAT_WORD`] the engine writes (the 2-byte local's).
pub const REQUEUED_FEAT_BITS: u32 = 0x0000_ffff;

/// The head's out-of-reach queueing: the attack again at the front, then
/// in front of it the check, the turn and the move to the target's reach, or (too close, or a
/// door far off) the move to the approach point.
#[allow(clippy::too_many_arguments)]
fn queue_approach<W: HeadWorld + ?Sized>(
    w: &mut W,
    c: W::Creature,
    group: u16,
    p: &AttackActionParams,
    target: u32,
    area: u32,
    mut target_at: [f32; 3],
    mut desired: f32,
    max: f32,
    ranged: bool,
    move_close: &mut bool,
    door: bool,
    placeable: bool,
    approach_at: [f32; 3],
    door_distance2: f32,
    d2: f32,
    victim: Option<W::Creature>,
) -> Answer<()> {
    let own = w.creature_id(c);
    let ai_kind = w.stats_ai_state(c)? as u32;
    let leader = w.party_leader_id()?;
    let own_at = w.object_position(w.creature_as_object(c));
    if door {
        let (range, at) = w.use_range(c, target, target_at, 1, 0)?;
        let _ = at;
        desired = range;
        target_at = w.door_use_point(target, own_at)?;
        w.set_pathing_goal(c, target)?;
        w.set_pathing_goal_range(c, range)?;
    } else if placeable {
        let (range, _) = w.use_range(c, target, target_at, 1, 0)?;
        desired = range;
        target_at = w.placeable_action_point(target, own_at)?;
        *move_close = false;
    }
    // The attack again (its ten words; the feat's word's high half is the game's stack, written 0
    // here: REQUEUED_FEAT_WORD).
    let words = [
        ActionParam::Int(p.forced),
        ActionParam::Object(target),
        ActionParam::Int(p.kind),
        ActionParam::Int(p.animation),
        ActionParam::Int(p.duration as u32),
        ActionParam::Int(p.flag),
        ActionParam::Int(p.special as u32),
        ActionParam::Int(p.forced_a),
        ActionParam::Int(p.forced_result),
        ActionParam::Int(p.forced_b),
    ];
    w.add_action_to_front(c, ACTION_ATTACK, group, &words)?;
    let run = 1u32;
    let follows = !FOLLOWS_LEADER.contains(&ai_kind) || leader == own;
    let party = w.party_member(c) != 0;
    if !*move_close {
        let range = if ranged { max } else { desired };
        if follows {
            let check = [ActionParam::Object(target), ActionParam::Int(run), ActionParam::Float(range), ActionParam::Float(max), ActionParam::Int(1), ActionParam::Int(0), ActionParam::Int(ranged as u32)];
            w.add_action_to_front(c, ACTION_CHECK_MOVE_TO_OBJECT_RADIUS, group, &check)?;
        }
        w.add_action_to_front(c, ACTION_CHANGE_FACING_OBJECT, group, &[ActionParam::Object(target)])?;
        let range = if ranged { max } else { desired };
        if let Some(v) = victim {
            let space = w.personal_space(v)?;
            w.set_pathing_goal_range(c, (desired as f64 - space as f64) as f32)?;
            w.set_pathing_goal(c, target)?;
        }
        if follows {
            w.add_move_to_front(c, &MoveToFront::new(group, target_at, area, target, run, range, 0.0, ranged as u32))?;
            if party && d2 as f64 > 0.25 {
                w.party_combat_message(c, PARTY_MESSAGE_APPROACHING)?;
            }
        }
    } else {
        let far = door && door_distance2 as f64 > 3.0;
        w.add_move_to_front(c, &MoveToFront::new(group, approach_at, area, INVALID, far as u32, 0.0, 0.0, 0))?;
        if party && d2 as f64 > 0.25 {
            w.party_combat_message(c, PARTY_MESSAGE_APPROACHING)?;
        }
    }
    Ok(())
}

pub fn engage<W: HeadWorld + ?Sized>(w: &mut W, c: W::Creature, node: &mut ActionNode, e: &Engage) -> Answer<u32> {
    match engage_until_resolve(w, c, node, e)? {
        EngageStep::Answer(a) => Ok(a),
        EngageStep::Resolve(call) => {
            crate::attack::resolve_attack(w, c, call.target, call.flag, call.duration, call.forced, call.forced_a, call.forced_result, call.forced_b)?;
            Ok(DONE)
        }
    }
}

/// ResolveAttack's arguments as `engage` hands them on (the target, the attack's
/// flag word, the duration and the forced result's words).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolveCall {
    pub target: u32,
    pub flag: u32,
    pub duration: i32,
    pub forced: u32,
    pub forced_a: u32,
    pub forced_result: u32,
    pub forced_b: u32,
}

/// Where `engage` stands when it has done everything but ResolveAttack: the handler's answer, or
/// the call it ends with (answering DONE after it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngageStep {
    Answer(u32),
    Resolve(ResolveCall),
}

pub fn engage_until_resolve<W: HeadWorld + ?Sized>(w: &mut W, c: W::Creature, node: &mut ActionNode, e: &Engage) -> Answer<EngageStep> {
    let own = w.creature_id(c);
    let Some(r) = w.combat_round(c) else {
        round::stop_attacking(w, c)?;
        return Ok(EngageStep::Answer(FAILED));
    };
    let p = &e.params;
    let mut target = p.target;
    if w.paused()? || w.round_get(r, RoundValue::Paused) != 0 {
        return Ok(EngageStep::Answer(IN_PROGRESS));
    }
    let engaged = round::resolve_engaged_state(w, c, target)?;
    let master = round::resolve_master_state(w, c, target, engaged)?;
    let mut animation = p.animation as u16;
    let feat = p.special;
    if engaged == 0 {
        animation = ANIMATION_ATTACK;
        round::start_combat_round(w, c, target, 0, master as u32, feat, p.forced)?;
    } else {
        let creature_model = w.is_creature_model(c)?
            || match w.creature_by_object_id(target)? {
                Some(v) => w.is_creature_model(v)?,
                None => false,
            };
        if creature_model {
            animation = ANIMATION_CHOREOGRAPHED;
        }
        if master {
            round::start_combat_round(w, c, target, engaged, 1, feat, p.forced)?;
            if let Some(victim) = w.creature_by_object_id(target)? {
                round::start_combat_round(w, victim, own, engaged, 0, 0, p.forced)?;
                w.set_creature_field(victim, creature_field::NOT_PARTY, 1);
            }
        }
    }
    if w.round_get(r, RoundValue::Active) == 0 {
        return Ok(EngageStep::Answer(IN_PROGRESS));
    }
    if (p.kind == 0xb || e.thrown) && w.creature_field(c, creature_field::NO_SPECIAL) as u16 == 0 {
        let a = w.attack(r, w.round_get(r, RoundValue::CurrentAttack) as u8);
        // A right-hand weapon, or Whirlwind (0xdc) unarmed.
        if held(w, c, SLOT_RIGHT)?.is_some() || (p.kind == 0xb && feat == SPECIAL_UNARMED) {
            w.attack_set(a, AttackField::Special, feat as u32);
        } else {
            let stats = w.creature_stats(c).need()?;
            if has_feat(w, stats, crate::range::FEAT_UNARMED_DUEL) && p.kind == 0xb && !e.thrown {
                w.attack_set(a, AttackField::Special, feat as u32);
            }
        }
    }
    w.set_animation(c, animation)?;
    w.set_creature_field(c, creature_field::LAST_ATTACK_TARGET, target);
    round::set_paused(w, r, 1, own);
    round::set_pause_timer(w, r, p.duration, 0);
    let started = w.round_get(r, RoundValue::AttacksStarted);
    w.round_set(r, RoundValue::AttacksStarted, started.wrapping_add(1));
    if engaged != 0 {
        if !master {
            if let Some(victim) = w.creature_by_object_id(target)? {
                let theirs = round_of(w, victim)?;
                let slave = w.round_get(theirs, RoundValue::Slave);
                round::set_paused(w, theirs, 1, slave);
                round::set_pause_timer(w, theirs, p.duration, 0);
            }
        } else if let Some(slave) = w.creature_by_object_id(w.round_get(r, RoundValue::Slave))? {
            let theirs = round_of(w, slave)?;
            let m = w.round_get(theirs, RoundValue::Master);
            round::set_paused(w, theirs, 1, m);
            round::set_pause_timer(w, theirs, p.duration, 1);
        }
    }
    let next = w.round_get(r, RoundValue::NextTarget);
    if next != INVALID {
        retarget_node(w, c, next, node)?;
        w.round_set(r, RoundValue::NextTarget, INVALID);
        target = next;
    }
    w.lock_orientation(c, target)?;
    let turret = !e.runs && w.tag_is(c, TURRET_TAG)?;
    if e.runs || (!turret && reach2(e.max) > e.distance2) {
        return Ok(EngageStep::Resolve(ResolveCall { target, flag: p.flag, duration: p.duration, forced: p.forced, forced_a: p.forced_a, forced_result: p.forced_result, forced_b: p.forced_b }));
    }
    Ok(EngageStep::Answer(DONE))
}

/// CSWSCreature::AIActionPhysicalAttacks whole: [`approach`], then [`engage`].
pub fn physical_attacks<W: HeadWorld + ?Sized>(w: &mut W, c: W::Creature, node: &mut ActionNode) -> Answer<u32> {
    match approach(w, c, node)? {
        Approach::Return(r) => Ok(r),
        Approach::Engage(e) => engage(w, c, node, &e),
    }
}

// --- AIActionCombat ----------------------------------------------------------------------------------

/// AIActionCombat's decision before it takes anything: its answer, or the round action it takes
/// (its kind, and whether SetActivity(1) runs: not for 10, 13 or a spell of a kept kind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CombatDispatch {
    Return(u32),
    Take { kind: u8, activity: bool },
}

/// The decision from the round's state: paused (the round's or GetPauseState(2)) 1
/// nothing due or an
/// attack started this round 2 for an inactive round, else 1; otherwise
/// the head action (kind, spell) is taken.
pub fn combat_dispatch(round_paused: bool, game_paused: bool, head: Option<(u8, u32)>, started: i32, active: bool) -> CombatDispatch {
    if round_paused || game_paused {
        return CombatDispatch::Return(IN_PROGRESS);
    }
    match head {
        Some((kind, spell)) if started < 1 => CombatDispatch::Take { kind, activity: kind != 10 && kind != 0xd && !round::KEEP_ACTIVITY_SPELLS.contains(&spell) },
        _ => CombatDispatch::Return(if active { IN_PROGRESS } else { DONE }),
    }
}

/// What AIActionCombat answers once it has taken an action of `kind`: 4 for an attack (1,
/// 0xb), a cast (9), an item cast (10; 1 instead against a dead creature), a move (12), a
/// re-target (13) and a weapon switch (14); 1 for the rest (a pause, an equip, an unequip,
/// kinds without a case).
pub fn combat_answer_for(kind: u8) -> u32 {
    match kind {
        1 | 0xb | 9 | 10 | 12 | 0xd | 14 => REQUEUE,
        _ => IN_PROGRESS,
    }
}

/// A round action's word at an offset: its raw words where the round keeps them, else the
/// fields RoundActionData names.
fn action_word(a: &RoundActionData, offset: usize) -> Answer<u32> {
    if let Some(raw) = &a.raw {
        return raw.get(offset / 4).copied().ok_or(Left);
    }
    Ok(match offset {
        0x00 => a.due as u32,
        0x08 => a.duration as u32,
        0x0c => a.flag_c,
        0x14 => a.target,
        0x18 => a.flag_18,
        0x24 => a.spell,
        0x84 => a.param_84,
        _ => return Err(Left),
    })
}

pub fn ai_action_combat<W: HeadWorld + ?Sized>(w: &mut W, c: W::Creature, node: &mut ActionNode) -> Answer<u32> {
    let r = round_of(w, c)?;
    let round_paused = w.round_get(r, RoundValue::Paused) != 0;
    // GetPauseState(2) is asked only when the round isn't paused (`||`).
    let game_paused = !round_paused && w.paused()?;
    let head = if round_paused || game_paused { None } else { w.round_action_head(r)? };
    let started = w.round_get(r, RoundValue::AttacksStarted) as i32;
    let active = w.round_get(r, RoundValue::Active) != 0;
    let activity = match combat_dispatch(round_paused, game_paused, head.as_ref().map(|h| (h.kind, h.spell)), started, active) {
        CombatDispatch::Return(r) => return Ok(r),
        CombatDispatch::Take { activity, .. } => activity,
    };
    node.set_word(0, 0);
    let Some(head) = head else { return Ok(IN_PROGRESS) };
    w.round_action_pop(r)?;
    w.round_set(r, RoundValue::ActionKind, head.kind as u32);
    w.round_set(r, RoundValue::ByteB24, head.kind as u32);
    if activity {
        w.set_activity(c, 1)?;
    }
    let own = w.creature_id(c);
    match head.kind {
        1 | 0xb => {
            let mut params = AttackActionParams { target: head.target, kind: head.kind as u32, animation: head.animation as u32, duration: head.duration, flag: head.flag_c, special: head.feat as u16, forced_result: 4, ..AttackActionParams::default() };
            let mut feat = head.feat as u16;
            if let Some(extra) = head.extra {
                params.forced = 1;
                params.forced_a = extra[0];
                params.forced_result = extra[1];
                params.forced_b = extra[2];
                params.special = 0;
                feat = 0;
            }
            // AddAttackActions(target, feat, 0, 0, 0, 1, 1,...) at and : p5 0, p6 0 (no
            // ClearAllActions), p7 1 (AddActionToFront), p8 1 (the attack path).
            round::add_attack_actions(w, c, head.target, feat, 0, 0, 1, params)?;
            Ok(REQUEUE)
        }
        3 | 6 | 7 => {
            round::set_paused(w, r, 1, own);
            round::set_pause_timer(w, r, head.duration, 0);
            match head.kind {
                6 => w.run_equip(c, head.target, action_word(&head, 0x1c)?, action_word(&head, 0x54)?)?,
                7 => w.run_unequip(c, head.target, action_word(&head, 0x20)?, action_word(&head, 0x54)?)?,
                _ => {}
            }
            Ok(IN_PROGRESS)
        }
        9 => {
            let Some(params) = head.cast else { return Err(Left) };
            combat_action_cast(w, c, &params)
        }
        10 => item_cast(w, c, &head),
        12 => {
            // `*(GetArea + 0x124)`, the area's id.
            let area = w.area_of(c)?;
            let area = w.area_id(area)?;
            let target = head.target;
            let run = action_word(&head, 0x54)?;
            let at = match w.game_object(target)? {
                Some((_, _, at)) if target != INVALID => Some(at),
                _ => None,
            };
            let point: [u32; 3] = if at.is_some() { [0; 3] } else { [action_word(&head, 0x38)?, action_word(&head, 0x3c)?, action_word(&head, 0x40)?] };
            let case = move_case(node.group, area, target, at, run, point);
            w.add_action_to_front(c, case.check_kind, node.group, &case.check)?;
            w.add_move_to_front(c, &case.mv)?;
            Ok(REQUEUE)
        }
        0xd => {
            w.retarget_action(c, head.flag_c, head.target)?;
            Ok(REQUEUE)
        }
        14 => {
            w.weapon_switch_action(c)?;
            Ok(REQUEUE)
        }
        _ => Ok(IN_PROGRESS),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MoveCase {
    pub check_kind: u32,
    pub check: Vec<ActionParam>,
    pub mv: MoveToFront,
}

pub fn move_case(group: u16, area: u32, target: u32, target_at: Option<[f32; 3]>, run: u32, point: [u32; 3]) -> MoveCase {
    let near = 0.2f32;
    let timeout = 0.1f32;
    match target_at {
        Some(at) => MoveCase {
            check_kind: ACTION_CHECK_MOVE_TO_OBJECT_RADIUS,
            check: vec![ActionParam::Object(target), ActionParam::Int(run), ActionParam::Float(near), ActionParam::Float(near), ActionParam::Int(1), ActionParam::Int(0), ActionParam::Int(0)],
            mv: MoveToFront::new(group, at, area, target, run, near, timeout, 0),
        },
        None => MoveCase {
            check_kind: ACTION_CHECK_MOVE_TO_POINT_RADIUS,
            check: vec![
                ActionParam::Float(f32::from_bits(point[0])),
                ActionParam::Float(f32::from_bits(point[1])),
                ActionParam::Float(f32::from_bits(point[2])),
                ActionParam::Object(area),
                ActionParam::Object(INVALID),
                ActionParam::Int(run),
                ActionParam::Float(near),
                ActionParam::Int(0),
            ],
            mv: MoveToFront::new(group, point.map(f32::from_bits), area, INVALID, run, near, timeout, 0),
        },
    }
}

/// AIActionCombat's case 10: a creature target that is dead gives up (1); else, for the item's
/// active property, a spell that keeps the activity sets it, and one not FORCEHOSTILE whose
/// target isn't the caster (and whose item isn't of base item kind 0x31 or 6) loses its target;
/// then AddItemCastSpellActions (4).
fn item_cast<W: HeadWorld + ?Sized>(w: &mut W, c: W::Creature, head: &RoundActionData) -> Answer<u32> {
    let mut target = action_word(head, 0x44)?;
    if let Some(o) = w.object_by_id(target)?
        && let Some(v) = w.object_creature(o)?
        && w.dead(v)?
    {
        return Ok(IN_PROGRESS);
    }
    let item = action_word(head, 0x64)?;
    let property = action_word(head, 0x68)?;
    if let Some(f) = w.item_cast_facts(c, item, property)? {
        if f.spell_154.is_some_and(|v| v != 0) {
            w.set_activity(c, 1)?;
        }
        if f.force_hostile < 1 && target != w.creature_id(c) {
            // The game reads the spell's here without checking it (a null spell would
            // fault): Left.
            let spell = f.spell_154.ok_or(Left)?;
            if spell != 0 && f.base_item_ac != 0x31 && f.base_item_ac != 6 {
                target = INVALID;
            }
        }
    }
    let point = [action_word(head, 0x38)?, action_word(head, 0x3c)?, action_word(head, 0x40)?];
    w.add_item_cast_spell_actions(c, item, property, action_word(head, 0x6c)?, point, target, action_word(head, 0x84)?, action_word(head, 0x48)?)?;
    Ok(REQUEUE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the sum and the square each stored as a float. The expected bits are worked out by hand
    /// from that sequence; each input is one where keeping the sum or the square a double gives
    /// a different float (3.3 is not: the old test's input couldn't tell them apart).
    #[test]
    fn the_reach_rounds_the_sum_and_the_square_to_floats() {
        for (max, bits, all_double) in [(2.55f32, 0x40e0_b850u32, 0x40e0_b851u32), (2.05, 0x4093_eb84, 0x4093_eb85), (1.5, 0x4023_d70b, 0x4023_d70a), (10.0, 0x42cc_0520, 0x42cc_051f)] {
            assert_eq!(reach2(max).to_bits(), bits, "reach2({max})");
            assert_eq!(((max as f64 + 0.1f32 as f64).powi(2) as f32).to_bits(), all_double, "the all-double square differs for {max}");
        }
        // At the edge: a squared distance equal to the reach is in reach (`test ah, 0x41; je`).
        let at = reach2(2.55);
        assert!(at <= reach2(2.55));
        assert!(f32::from_bits(at.to_bits() + 1) > reach2(2.55));
    }

    /// : (the square a float), fld
    /// fsub qword [0.2] (a double), (d2 below it). The inputs
    /// are floats right at the edge where a double square or a float difference answers the
    /// other way.
    #[test]
    fn too_close_compares_with_the_double_of_the_float_square() {
        // desired 1.95: the square stored as a float is 3.6025002..., less 0.2 is 3.6025002450
        // (a double); d2 = 3.6025002003 is below it. Kept a double, the square gives an edge of
        // 3.6025001830 (not below); the difference stored as a float is d2 itself (not below).
        let d2 = f32::from_bits(0x4066_8f5d);
        assert!(too_close(d2, 1.95));
        assert!((d2 as f64) >= 1.95f32 as f64 * 1.95f32 as f64 - 0.2f32 as f64, "a double square isn't too close");
        assert!(d2 >= ((1.95f32 * 1.95f32) as f64 - 0.2f32 as f64) as f32, "a float difference isn't too close");
        // desired 1.5 (an exact square): d2 = 2.05f (2.04999995...) is below 2.25 - 0.2f
        // (2.0499999970...), but not below the difference stored as a float (2.05f itself).
        let d2 = f32::from_bits(0x4003_3333);
        assert!(too_close(d2, 1.5));
        assert!(d2 >= (2.25f64 - 0.2f32 as f64) as f32);
        assert!(!too_close(2.25, 1.5));
    }

    /// dotProd: the products and their sums on the x87 at double precision, one store.
    /// The inputs are ones where summing floats step by step gives another float.
    #[test]
    fn vector_helpers_store_each_step() {
        let a = [f32::from_bits(0xc0ea_01c3), f32::from_bits(0x40de_5b8b), f32::from_bits(0x40a8_d0d5)];
        let b = [f32::from_bits(0xc09c_c17e), f32::from_bits(0xbdba_fa95), f32::from_bits(0xbf81_4d89)];
        assert_eq!(dot(a, b).to_bits(), 0x41ee_de73);
        let floats = (a[0] * b[0] + a[1] * b[1]) + a[2] * b[2];
        assert_eq!(floats.to_bits(), 0x41ee_de72, "float steps differ");
        assert_eq!(ground_distance2([3.0, 4.0, 7.0], [0.0, 0.0, -2.0]), 25.0);
        // operator- and operator* (b + a) are one rounding each.
        assert_eq!(sub([1.5, -2.0, 0.0], [0.25, 0.5, 5.0]), [1.25, -2.5, -5.0]);
        assert_eq!(add([1.5, -2.0, 0.0], [0.25, 0.5, 5.0]), [1.75, -1.5, 5.0]);
        assert_eq!(scale([0.25, 0.5, 5.0], 2.0), [0.5, 1.0, 10.0]);
    }

    /// distance: the three squares summed at double precision and
    /// stored as a float before `fcomp qword [100.0]`. (5.99999..., 8.0000095..., 0) sums to
    /// 99.9999980929 as a double, which the store rounds to 100.0: the engine throws; compared unstored (the
    /// lift before agent/combat-plan-fix4) it did not. A double at or above 100 can't round below it.
    #[test]
    fn the_throws_distance_is_stored_as_a_float_before_the_hundred() {
        let (x, y) = (f32::from_bits(0x40bf_ffe5), f32::from_bits(0x4100_000a));
        let d2 = throw_distance2([x, y, 0.0], [0.0; 3]);
        assert_eq!(d2, 100.0);
        assert!(throw_far_enough(d2));
        let unstored = x as f64 * x as f64 + y as f64 * y as f64;
        assert!(unstored < 100.0, "{unstored}");
        // Theirs minus own squares to the same.
        assert_eq!(throw_distance2([0.0; 3], [x, y, 0.0]), 100.0);
        // 9.99999... m on one axis stays short; 10 m is far enough; z counts.
        assert!(!throw_far_enough(throw_distance2([f32::from_bits(0x411f_ffff), 0.0, 0.0], [0.0; 3])));
        assert!(throw_far_enough(throw_distance2([10.0, 0.0, 0.0], [0.0; 3])));
        assert!(throw_far_enough(throw_distance2([6.0, 0.0, 8.0], [0.0; 3])));
        // Unordered (C0 set): no throw.
        assert!(!throw_far_enough(f32::NAN));
        let own = [f32::from_bits(0x4102_d044), f32::from_bits(0x4085_4eb3), f32::from_bits(0xbe39_4985)];
        let theirs = [f32::from_bits(0xc007_19db), f32::from_bits(0x3fae_b474), f32::from_bits(0xbe39_4898)];
        assert!(throw_far_enough(throw_distance2(own, theirs)));
    }

    #[test]
    fn attack_words_read_back_as_the_game_lays_them() {
        let node = ActionNode { group: 7, words: vec![0, 0x10, 0xb, 0x2719, 1500, 1, 0x1_0035] };
        let p = attack_params(&node);
        assert_eq!(p, AttackActionParams { forced: 0, target: 0x10, kind: 0xb, animation: 0x2719, duration: 1500, flag: 1, special: 0x35, forced_a: 0, forced_result: 4, forced_b: 0 });
        // The feat is word REQUEUED_FEAT_WORD, copied two bytes wide: whatever the
        // stack left in its high half when the head queued the node again reads back the same.
        let mut stale = node.clone();
        stale.set_word(REQUEUED_FEAT_WORD, 0x10d3_0035);
        assert_eq!(attack_params(&stale), p);
        assert_eq!(REQUEUED_FEAT_BITS, u16::MAX as u32);
        let forced = ActionNode { group: 7, words: vec![1, 0x10, 1, 0x2719, 1500, 0, 0, 9, 2, 3] };
        let p = attack_params(&forced);
        assert_eq!((p.forced_a, p.forced_result, p.forced_b), (9, 2, 3));
        let mut n = node.clone();
        n.set_word(0, 0x22);
        assert_eq!(n.words[0], 0x22);
        assert_eq!(attack_params(&n).forced, 0x22);
    }

    #[test]
    fn the_move_case_follows_expected() {
        let o = move_case(7, 0x55, 0x44, Some([1.0, 2.0, 3.0]), 1, [9, 9, 9]);
        assert_eq!(o.check_kind, 0x11);
        assert_eq!(o.check.len(), 7);
        assert_eq!(o.check[2], ActionParam::Float(f32::from_bits(0x3e4ccccd)));
        assert_eq!(o.mv.range.to_bits(), 0x3e4ccccd);
        assert_eq!(o.mv.timeout.to_bits(), 0x3dcccccd);
        assert_eq!((o.mv.group, o.mv.area, o.mv.target, o.mv.run, o.mv.point), (7, 0x55, 0x44, 1, [1.0, 2.0, 3.0]));
        let p = move_case(7, 0x55, 0x44, None, 0, [1.0f32.to_bits(), 2.0f32.to_bits(), 3.0f32.to_bits()]);
        assert_eq!(p.check_kind, 0x12);
        assert_eq!(p.check.len(), 8);
        assert_eq!(p.check[3], ActionParam::Object(0x55));
        assert_eq!(p.check[4], ActionParam::Object(INVALID));
        assert_eq!(p.mv.target, INVALID);
        assert_eq!(p.mv.point, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn the_combat_dispatch_follows_the_round() {
        use CombatDispatch::*;
        assert_eq!(combat_dispatch(true, false, Some((1, 0)), 0, true), Return(IN_PROGRESS));
        assert_eq!(combat_dispatch(false, true, Some((1, 0)), 0, true), Return(IN_PROGRESS));
        assert_eq!(combat_dispatch(false, false, None, 0, false), Return(DONE));
        assert_eq!(combat_dispatch(false, false, None, 0, true), Return(IN_PROGRESS));
        // An attack started this round holds the next action back.
        assert_eq!(combat_dispatch(false, false, Some((1, 0)), 1, true), Return(IN_PROGRESS));
        assert_eq!(combat_dispatch(false, false, Some((1, 0)), 1, false), Return(DONE));
        assert_eq!(combat_dispatch(false, false, Some((1, 0)), -1, true), Take { kind: 1, activity: true });
        assert_eq!(combat_dispatch(false, false, Some((10, 0)), 0, true), Take { kind: 10, activity: false });
        assert_eq!(combat_dispatch(false, false, Some((0xd, 0)), 0, true), Take { kind: 0xd, activity: false });
        assert_eq!(combat_dispatch(false, false, Some((9, 0xb5)), 0, true), Take { kind: 9, activity: false });
        assert_eq!(combat_dispatch(false, false, Some((9, 0xb7)), 0, true), Take { kind: 9, activity: true });
        // The jump table at : kinds 1..14, the others to the default (1).
        let answers: Vec<u32> = (0..=15).map(combat_answer_for).collect();
        assert_eq!(answers, [1, 4, 1, 1, 1, 1, 1, 1, 1, 4, 4, 4, 4, 4, 4, 1]);
    }

    #[test]
    fn the_attack_stops_as_the_first_test_says() {
        let own = 0x10;
        assert!(!attack_stops(false, false, 1, 0xffff, 0x20, own));
        assert!(attack_stops(true, false, 1, 0xffff, 0x20, own));
        assert!(attack_stops(false, true, 0, 0xffff, 0x20, own));
        assert!(!attack_stops(false, false, 0, 0xffff, 0x20, own));
        assert!(attack_stops(false, false, 1, 0xff7f, 0x20, own));
        assert!(attack_stops(false, false, 1, 0xfffb, 0x20, own));
        assert!(attack_stops(false, false, 1, 0xffff, own, own));
    }

    #[test]
    fn round_action_words_come_from_raw_or_the_named_fields() {
        let a = RoundActionData { target: 0x44, duration: 1500, flag_c: 1, spell: 0xb5, ..RoundActionData::default() };
        assert_eq!(action_word(&a, 0x14), Ok(0x44));
        assert_eq!(action_word(&a, 0x08), Ok(1500));
        assert_eq!(action_word(&a, 0x54), Err(Left));
        let mut raw = Box::new([0u32; ROUND_ACTION_WORDS]);
        raw[0x54 / 4] = 1;
        let b = RoundActionData { raw: Some(raw), ..a };
        assert_eq!(action_word(&b, 0x54), Ok(1));
    }
}
