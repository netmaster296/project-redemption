//! Over [`CombatWorld`] and [`Casts`]: what the cast reads of the spell table and hands to the
//! rest of the server (the action queue's nodes, the impact event, the clients' messages).
//! Every `Casts` method is Left by default, so an implementation answers what it can.

use crate::round::{self, INVALID, round_of};
use crate::*;
use tsl_rules::effect_handlers::quiet;
use tsl_rules::stats::{can_cast_as_class, force_point_cost, has_feat, level, spell_like_ready};
use tsl_rules::Ability;

/// CScriptTalent MultiClass for a spell-like ability, and "no class".
pub const CLASS_SPELL_LIKE: u8 = 0xfe;
pub const CLASS_NONE: u8 = 0xff;
/// The round action's kind for a spell.
pub const ROUND_SPELL: u8 = 9;
/// AddAction's group arguments: a new group, the current one.
pub const GROUP_NEW: u16 = 0xffff;
pub const GROUP_CURRENT: u16 = 0xfffe;
/// RunActions' answers.
pub const IN_PROGRESS: u32 = 1;
pub const DONE: u32 = 2;
pub const FAILED: u32 = 3;
/// The spells whose combat action keeps the creature's activity.
const KEEP_ACTIVITY_SPELLS: [u32; 6] = [0xb5, 200, 0xb6, 0xb8, 0xc9, 0x10d];
/// The effect type that breaks a cast at its conjure's end (step 12), and Force Body's.
const EFFECT_BREAKS_CAST: u16 = 18;
const EFFECT_FORCE_BODY: u16 = 110;
/// The effect of Force immunity against a spell, and the effect
/// list's sorted start the walk takes.
const EFFECT_FORCE_IMMUNITY: u16 = 50;
/// The feedback a broken cast sends, and ResistForce's immunity message.
const FEEDBACK_CAST_BROKEN: u16 = 0x41;
const FEEDBACK_IMMUNE: u16 = 0x44;
/// The party bar's messages (CSWPartyMemberData::SetCombatMessage): a party member casting
/// (AIActionCastSpell, `push 0x1b2c7`) and moving into range (AddCastSpellActions, `push 0xa5ed`).
pub const PARTY_MESSAGE_CASTING: u32 = 0x1b2c7;
pub const PARTY_MESSAGE_MOVING: u32 = 0xa5ed;

/// The CSWSObject / CSWSCreature fields the cast keeps (the constructor's values
/// in brackets).
pub mod field {
    use crate::CreatureField;
    pub const CASTING: CreatureField = CreatureField(0x170, 4);
    pub const LOCATION_X: CreatureField = CreatureField(0x1d4, 4);
    pub const LOCATION_Y: CreatureField = CreatureField(0x1d8, 4);
    pub const LOCATION_Z: CreatureField = CreatureField(0x1dc, 4);
    pub const TARGET: CreatureField = CreatureField(0x1e0, 4);
    pub const SPELL: CreatureField = CreatureField(0x1e4, 4);
    pub const DOMAIN: CreatureField = CreatureField(0x1e8, 1);
    pub const TRAVEL_MS: CreatureField = CreatureField(0x1ec, 4);
    pub const IMPACT_SENT: CreatureField = CreatureField(0x1f0, 4);
    pub const SPONTANEOUS: CreatureField = CreatureField(0x1f4, 4);
    pub const CLASS: CreatureField = CreatureField(0x1f8, 1);
    pub const META: CreatureField = CreatureField(0x1f9, 1);
    pub const LAST_CASTER: CreatureField = CreatureField(0x1fc, 4);
    pub const LAST_SPELL: CreatureField = CreatureField(0x200, 4);
    pub const LAST_HARMFUL: CreatureField = CreatureField(0x204, 4);
    pub const COST: CreatureField = CreatureField(0x208, 4);
    pub const FIELD_570: CreatureField = CreatureField(0x570, 4);
    pub const IMPACT_OBJECT: CreatureField = CreatureField(0x1064, 4);
    pub const PAID: CreatureField = CreatureField(0x1068, 4);
    pub const ON_HIT_SPELL: CreatureField = CreatureField(0x106c, 4);
    pub const ON_HIT_LEVEL: CreatureField = CreatureField(0x1070, 4);
    pub const ACTIVITY_1120: CreatureField = CreatureField(0x1120, 4);
    pub const ACTIVITY_1124: CreatureField = CreatureField(0x1124, 4);
    pub const FORCE_POWER_RESULT: CreatureField = CreatureField(0x5a8, 4);
    /// : the object's area.
    pub const AREA: CreatureField = CreatureField(0x90, 4);
}

/// spells.2da's columns the cast reads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpellInfo {
    /// Range's first letter.
    pub range: u8,
    /// ImpactScript, up to 16 bytes, 0-padded.
    pub impact_script: [u8; 16],
    pub class_levels: [u8; 10],
    pub conj_time: i32,
    pub cast_anim: u16,
    pub cast_time: i32,
    pub catch_time: i32,
    pub proj: i32,
    pub proj_type: u32,
    pub user_type: u8,
    pub force_points: u8,
    pub require_mask: u32,
    pub forbid_mask: u32,
}

impl SpellInfo {
    /// : the innate level.
    pub fn innate_level(&self) -> u8 {
        self.class_levels[3]
    }

    pub fn impact_script(&self) -> &[u8] {
        let n = self.impact_script.iter().position(|&b| b == 0).unwrap_or(16);
        &self.impact_script[..n]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CastParams {
    pub spell: u32,
    pub class: u32,
    pub domain: u32,
    pub meta: u32,
    pub spontaneous: u32,
    pub position: [u32; 3],
    pub target: u32,
    /// AddCastSpellActions' tenth argument.
    pub arg9: u32,
    pub area_target: u32,
    pub fake: u32,
    pub projectile: u8,
    pub instant: u32,
    pub feat: u32,
    pub caster_level: u8,
}

impl CastParams {
    pub fn position(&self) -> [f32; 3] {
        self.position.map(f32::from_bits)
    }

    /// The flags word the cast node carries: the projectile path, bit 31 fake, bit 30 instant.
    pub fn flags(&self) -> u32 {
        let mut flags = self.projectile as u32;
        if self.fake != 0 {
            flags |= 0x8000_0000;
        }
        if self.instant != 0 {
            flags |= 0x4000_0000;
        }
        flags
    }
}

/// The cast action's node (0xf): its twelve parameters in AddAction's order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CastNode {
    pub spell: u32,
    pub class: u32,
    pub domain: u32,
    pub meta: u32,
    pub spontaneous: u32,
    pub target: u32,
    pub position: [u32; 3],
    pub flags: u32,
    pub feat: u32,
    pub caster_level: u32,
}

impl CastNode {
    /// The node AddCastSpellActions pushes for these arguments: the point is the copy of the
    /// passed one its locals hold
    /// never a target's position (which replaces the arguments after the copy; see
    /// [`add_cast_spell_actions`]).
    fn from(p: &CastParams) -> CastNode {
        CastNode {
            spell: p.spell,
            class: p.class,
            domain: p.domain,
            meta: p.meta,
            spontaneous: p.spontaneous,
            target: p.target,
            position: p.position.map(quiet),
            flags: p.flags(),
            feat: p.feat,
            caster_level: p.caster_level as u32,
        }
    }

    pub fn position(&self) -> [f32; 3] {
        self.position.map(f32::from_bits)
    }
}

/// A node AddCastSpellActions queues, with its group argument (GROUP_NEW or GROUP_CURRENT).
#[derive(Clone, Debug, PartialEq)]
pub enum QueuedNode {
    /// 0xf.
    Cast { group: u16, node: CastNode },
    /// 0x31: face the point.
    FacePoint { group: u16, position: [f32; 3] },
    /// 0x13: face the object.
    FaceObject { group: u16, target: u32 },
    /// 0x12 (x, y, z, area, target, 1, range, 1).
    CheckPoint { group: u16, position: [f32; 3], area: u32, target: u32, range: f32 },
    /// 0x11 (target, 1, range, range, 1, `flag`, 1).
    CheckObject { group: u16, target: u32, range: f32, flag: u32 },
    /// AddMoveToPointAction(ToFront)(group, position, area, target, run 1, range, ...).
    Move { group: u16, position: [f32; 3], area: u32, target: u32, range: f32 },
}

/// A queued node as AddCastSpellActions hands it to the queue: AddAction / AddActionToFront's
/// kind, group and parameters (types and words), or AddMoveToPointAction(ToFront)'s seventeen
/// arguments.
#[derive(Clone, Debug, PartialEq)]
pub enum QueuedAction {
    Action { kind: u32, group: u16, params: Vec<crate::heads::ActionParam> },
    Move(crate::heads::MoveToFront),
}

/// The action kinds AddCastSpellActions queues.
pub mod node_kind {
    pub const MOVE: u32 = 1;
    pub const CAST: u32 = 0x0f;
    pub const CHECK_OBJECT: u32 = 0x11;
    pub const CHECK_POINT: u32 = 0x12;
    pub const FACE_OBJECT: u32 = 0x13;
    pub const FACE_POINT: u32 = 0x31;
    pub const COMBAT: u32 = 0x3f;
}

/// - 0x13: the target; 0x31: the point.
/// - The move: AddMoveToPointAction(ToFront)(group, the point, the area's id, the target, run 1
/// the range, timeout 0.0, then zeros, a zero offset, the timer 0, 0 and bit 10 = = 1).
pub fn queued_action(front: bool, n: &QueuedNode) -> QueuedAction {
    use crate::heads::ActionParam::{Float, Int, Object};
    let floats = |p: [f32; 3]| p.map(Float).to_vec();
    match *n {
        QueuedNode::Cast { group, node } => QueuedAction::Action {
            kind: node_kind::CAST,
            group,
            params: vec![
                Int(node.spell),
                Int(node.class),
                Int(node.domain),
                Int(node.meta),
                Int(node.spontaneous),
                Object(node.target),
                Float(f32::from_bits(node.position[0])),
                Float(f32::from_bits(node.position[1])),
                Float(f32::from_bits(node.position[2])),
                Int(node.flags),
                Int(node.feat),
                Int(node.caster_level),
            ],
        },
        QueuedNode::FacePoint { group, position } => QueuedAction::Action { kind: node_kind::FACE_POINT, group, params: floats(position) },
        QueuedNode::FaceObject { group, target } => QueuedAction::Action { kind: node_kind::FACE_OBJECT, group, params: vec![Object(target)] },
        QueuedNode::CheckPoint { group, position, area, target, range } => {
            let mut params = floats(position);
            params.extend([Object(area), Object(target), Int(1), Float(range)]);
            if front {
                params.push(Float(f32::from_bits(1)));
            }
            QueuedAction::Action { kind: node_kind::CHECK_POINT, group, params }
        }
        QueuedNode::CheckObject { group, target, range, flag } => QueuedAction::Action { kind: node_kind::CHECK_OBJECT, group, params: vec![Object(target), Int(1), Float(range), Float(range), Int(1), Int(flag), Int(1)] },
        QueuedNode::Move { group, position, area, target, range } => QueuedAction::Move(crate::heads::MoveToFront::new(group, position, area, target, 1, range, 0.0, 1)),
    }
}

pub fn spell_round_action(p: &CastParams) -> RoundActionData {
    let mut w = crate::item_cast::cleared_round_action();
    let byte = |word: u32, b: u8| (word & !0xff) | b as u32;
    w[0x10 / 4] = byte(w[0x10 / 4], ROUND_SPELL);
    w[1] = (w[1] & !0xffff) | 0x2721;
    w[2] = 500;
    w[0x84 / 4] = p.arg9;
    w[0x24 / 4] = p.spell;
    w[0x28 / 4] = p.class;
    w[0x2c / 4] = p.domain;
    w[0x30 / 4] = p.meta;
    w[0x34 / 4] = p.spontaneous;
    w[0x38 / 4] = p.position[0];
    w[0x3c / 4] = p.position[1];
    w[0x40 / 4] = p.position[2];
    w[0x44 / 4] = p.target;
    w[0x48 / 4] = p.area_target;
    w[0x4c / 4] = p.fake;
    w[0x50 / 4] = byte(w[0x50 / 4], p.projectile);
    w[0x54 / 4] = p.instant;
    w[0x5c / 4] = p.feat;
    w[0x60 / 4] = byte(w[0x60 / 4], p.caster_level);
    RoundActionData {
        due: w[0] as i32,
        animation: w[1] as u16,
        duration: w[2] as i32,
        flag_c: w[3],
        kind: ROUND_SPELL,
        target: p.target,
        flag_18: w[6],
        spell: p.spell,
        feat: p.feat,
        extra: None,
        param_84: p.arg9,
        cast: Some(*p),
        raw: Some(Box::new(w)),
    }
}

/// AI event 8's data.
#[derive(Clone, Debug, PartialEq)]
pub struct Impact {
    pub spell: u32,
    pub caster: u32,
    pub target: u32,
    pub object: u32,
    pub position: [f32; 3],
    pub script: Vec<u8>,
    pub area: u32,
    pub cost: i32,
}

/// What AddUseTalent*Actions decided besides a cast (the caller carries these out or leaves
/// them).
#[derive(Clone, Debug, PartialEq)]
pub enum UseTalent {
    /// Answered 0: nothing queued.
    Refused,
    /// The cast went into the round (AddCastSpellActions answered).
    Cast(u32),
    /// UseItem(item, property, ...) (`clear`: after ClearAllActions(1), the location case).
    UseItem { item: u32, property: i32, clear: bool },
    /// AddAttackActions(target, feat, 0, 0, 1, 0, 0, 1, ...): a feat attack in the round.
    Feat { target: u32, feat: u16 },
    /// UseSkill(skill, ...).
    Skill { skill: u8 },
    /// A talent of another type: answered 1, nothing done.
    Nothing,
}

/// What the cast reads and hands on beyond tsl-combat's other traits. Left by default.
pub trait Casts: Handles {
    /// CSWSpellArray::GetSpell(id)'s fields; None for no spell.
    fn spell_info(&self, _id: u32) -> Answer<Option<SpellInfo>> {
        Err(Left)
    }
    /// CSWRules +4.. (P, T, S, M, L, W).
    fn spell_ranges(&self) -> Answer<[f32; 6]> {
        Err(Left)
    }
    /// The creature's personal space.
    fn personal_space(&self, _c: Self::Creature) -> Answer<f32> {
        Err(Left)
    }
    /// The caster's visible-list entry for an object: its flags byte (None: no entry).
    fn visible_flags_of(&self, _c: Self::Creature, _id: u32) -> Answer<Option<u8>> {
        Err(Left)
    }
    /// CGameObjectArray::GetGameObject(id): the object's type byte (+8), its area (for
    /// GetArea) and position; None for no object.
    fn game_object(&self, _id: u32) -> Answer<Option<(u8, u32, [f32; 3])>> {
        Err(Left)
    }
    /// : a bit per equipped base item type (slots 0-19).
    fn equipped_item_types(&self, _c: Self::Creature) -> Answer<u32> {
        Err(Left)
    }
    /// : one use of the feat taken.
    fn take_feat_use(&mut self, _c: Self::Creature, _feat: u16) -> Answer<()> {
        Err(Left)
    }
    /// : an item of the caster's that casts the spell (its id and the
    /// property's index), None for none.
    fn item_casting(&self, _c: Self::Creature, _spell: u32) -> Answer<Option<(u32, i32)>> {
        Err(Left)
    }
    /// A node queued (AddAction / AddActionToFront, the moves' AddMoveToPointAction(ToFront)).
    fn queue_node(&mut self, _c: Self::Creature, _front: bool, _node: QueuedNode) -> Answer<()> {
        Err(Left)
    }
    /// GetNodeById(0x3f) then AddAction(0x3f, new group, 1) at the queue's end when none.
    fn queue_combat_node_if_none(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// The round's action list's spell action (kind 9) added.
    fn add_round_spell_action(&mut self, _c: Self::Creature, _params: CastParams) -> Answer<()> {
        Err(Left)
    }
    /// CSWSObject::SetOrientation(direction).
    fn set_orientation(&mut self, _c: Self::Creature, _direction: [f32; 3]) -> Answer<()> {
        Err(Left)
    }
    fn party_bar_message(&mut self, _c: Self::Creature, _strref: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::RemoveSpellActionFromRound: the round's due
    /// actions of kind 2 removed (the casts queue none; called at every exit of the cast action
    /// but the in-progress answer).
    fn remove_spell_action_from_round(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::ProcessPendingCombatActions: the round's due equip
    /// and unequip actions queued.
    fn process_pending_combat_actions(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// The stats' bonus Force points written.
    fn set_force_points_bonus(&mut self, _s: Self::Stats, _value: i16) -> Answer<()> {
        Err(Left)
    }
    /// : the first ready spell-like ability of the spell at that
    /// level becomes not ready.
    fn use_spell_like(&mut self, _s: Self::Stats, _spell: u32, _level: u8) -> Answer<()> {
        Err(Left)
    }
    /// CServerAIMaster::AddEventDeltaTime(0, ms, caster, caster, 8, impact).
    fn schedule_impact(&mut self, _c: Self::Creature, _ms: u32, _impact: Impact) -> Answer<()> {
        Err(Left)
    }
    /// The clients' messages: (the cast message), (the casting
    /// broadcast), (the cast visual). Nothing the server keeps.
    fn cast_message(&mut self, _c: Self::Creature, _spell: u32, _message: Message) -> Answer<()> {
        Err(Left)
    }
    fn casting_broadcast(&mut self, _c: Self::Creature, _spell: u32, _target: u32) -> Answer<()> {
        Err(Left)
    }
    fn cast_visual(&mut self, _c: Self::Creature, _spell: u32, _target: u32) -> Answer<()> {
        Err(Left)
    }
    /// Cast visual with resolved target point and projectile travel time (for ground-targeted spells/grenades).
    fn cast_visual_at(&mut self, c: Self::Creature, spell: u32, target: u32, _point: [f32; 3], _travel_ms: u32) -> Answer<()> {
        self.cast_visual(c, spell, target)
    }
    /// ResistForce's messages to the players (types 10 and 0x11).
    fn resist_messages(&mut self, _source: u32, _target: u32, _roll: u32, _level: u32, _resistance: i32) -> Answer<()> {
        Err(Left)
    }
}

pub trait CastWorld: CombatWorld + Casts {}

impl<T: CombatWorld + Casts> CastWorld for T {}

fn party_down<W: CastWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    Ok(w.party_member(c) != 0 && w.current_hit_points(c)? < 1)
}

// --- AddUseTalent*Actions ---------------------------------------------------------------------------

/// A CScriptTalent's fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Talent {
    pub kind: i32,
    pub id: i32,
    pub class: u8,
    pub item: u32,
    pub property: i32,
    pub caster_level: u8,
    pub meta: u8,
}

/// CSWSCreature::AddUseTalentOnObjectActions: the target must be a creature, the
/// caller take commands and be in an area; a spell becomes an item's use or a cast into the
/// round, a feat an attack, a skill its use.
pub fn use_talent_on_object<W: CastWorld + ?Sized>(w: &mut W, c: W::Creature, talent: Talent, target: u32) -> Answer<UseTalent> {
    let Some(victim) = w.creature_by_object_id(target)? else { return Ok(UseTalent::Refused) };
    if w.creature_field(c, CreatureField(0xec, 4)) == 0 || w.area_of(c)? == 0 {
        return Ok(UseTalent::Refused);
    }
    let position = w.object_position(w.creature_as_object(victim));
    Ok(match talent.kind {
        0 => {
            if talent.item == INVALID || talent.property == -1 {
                match w.item_casting(c, talent.id as u32)? {
                    Some((item, property)) => UseTalent::UseItem { item, property, clear: false },
                    None => {
                        let params = CastParams {
                            spell: talent.id as u32,
                            class: talent.class as u32,
                            meta: talent.meta as u32,
                            position: position.map(f32::to_bits),
                            target,
                            feat: u32::MAX,
                            caster_level: talent.caster_level,
                            ..CastParams::default()
                        };
                        UseTalent::Cast(add_cast_spell_actions(w, c, &params, false, false)?)
                    }
                }
            } else {
                UseTalent::UseItem { item: talent.item, property: talent.property & 0xff, clear: false }
            }
        }
        1 => UseTalent::Feat { target, feat: talent.id as u16 },
        2 => UseTalent::Skill { skill: talent.id as u8 },
        _ => UseTalent::Nothing,
    })
}

/// CSWSCreature::AddUseTalentAtLocationActions: the caller must take commands and be
/// in an area; only a spell does anything - an item's use after ClearAllActions(1), or a cast at
/// the point (an area target).
pub fn use_talent_at_location<W: CastWorld + ?Sized>(w: &mut W, c: W::Creature, talent: Talent, position: [f32; 3]) -> Answer<UseTalent> {
    if w.creature_field(c, CreatureField(0xec, 4)) == 0 {
        return Ok(UseTalent::Refused);
    }
    let area = w.area_of(c)?;
    if area == 0 || area == INVALID {
        return Ok(UseTalent::Refused);
    }
    if talent.kind != 0 {
        return Ok(UseTalent::Nothing);
    }
    Ok(if talent.item == INVALID || talent.property == -1 {
        match w.item_casting(c, talent.id as u32)? {
            Some((item, property)) => UseTalent::UseItem { item, property, clear: true },
            None => {
                let params = CastParams {
                    spell: talent.id as u32,
                    class: talent.class as u32,
                    meta: talent.meta as u32,
                    position: position.map(f32::to_bits),
                    target: INVALID,
                    area_target: 1,
                    feat: u32::MAX,
                    caster_level: talent.caster_level,
                    ..CastParams::default()
                };
                UseTalent::Cast(add_cast_spell_actions(w, c, &params, false, false)?)
            }
        }
    } else {
        UseTalent::UseItem { item: talent.item, property: talent.property & 0xff, clear: true }
    })
}

// --- AddCastSpellActions ------------------------------------------------------------------------------

/// CSWSCreature::ComputeSpellRange: the range letter's CSWRules float ("P" is read
/// as "T"; an unknown letter 0), plus the caster's personal space less 0.1 and the target
/// creature's less 0.1 (each sum one f32 store: see [`plus_space`]).
pub fn spell_range<W: CastWorld + ?Sized>(w: &W, c: W::Creature, spell: &SpellInfo, target: u32) -> Answer<f32> {
    let ranges = w.spell_ranges()?;
    let letter = if spell.range == b'P' { b'T' } else { spell.range };
    let mut range = match letter {
        b'T' => ranges[1],
        b'S' => ranges[2],
        b'M' => ranges[3],
        b'L' => ranges[4],
        b'W' => ranges[5],
        _ => 0.0,
    };
    let own = w.personal_space(c)?;
    range = plus_space(range, own);
    if let Some(other) = w.creature_by_object_id(target)? {
        let theirs = w.personal_space(other)?;
        range = plus_space(range, theirs);
    }
    Ok(range)
}

pub fn plus_space(range: f32, space: f32) -> f32 {
    ((space as f64 - 0.1f32 as f64) + range as f64) as f32
}

/// CSWSCreature::AddCastSpellActions. `front` is its add-to-front argument
/// `from_round` the last: 0 puts the cast in the round (a spell action, the action manager
/// the combat node); 1 (AIActionCombat's case 9) checks the cast and queues its nodes.
pub fn add_cast_spell_actions<W: CastWorld + ?Sized>(w: &mut W, c: W::Creature, p: &CastParams, front: bool, from_round: bool) -> Answer<u32> {
    if !from_round {
        if w.creature_field(c, creature_field::SECOND_TARGET) == INVALID {
            w.set_creature_field(c, creature_field::SECOND_TARGET, p.target);
        }
        w.add_round_spell_action(c, *p)?;
        if w.creature_field(c, creature_field::IN_COMBAT) == 0 && !round_has_due_action(w, c)? {
            w.action_manager(c, 4)?;
        }
        w.queue_combat_node_if_none(c)?;
        return Ok(1);
    }
    w.set_creature_field(c, creature_field::SECOND_TARGET, INVALID);
    w.set_creature_field(c, creature_field::FIELD_56C, INVALID);
    if p.fake == 0 && p.spontaneous == 0 && p.class != CLASS_NONE as u32 {
        let s = w.creature_stats(c).need()?;
        let castable = if p.class == CLASS_SPELL_LIKE as u32 { spell_like_ready(w, s, p.spell as i32)? } else { can_cast_as_class(w, s, p.spell as i32, p.class as u8)? };
        if !castable {
            return Ok(0);
        }
    }
    let own = w.creature_id(c);
    if p.fake == 0
        && let Some(victim) = w.creature_by_object_id(p.target)?
        && w.creature_id(victim) != own
        && w.party_member(c) == 0
    {
        let Some(flags) = w.visible_flags_of(c, p.target)? else { return Ok(0) };
        if flags >> 2 & 3 == 1 || (flags >> 4 & 1 == 1 && flags & 1 == 0) {
            return Ok(0);
        }
    }
    let mut position = p.position();
    if p.target != INVALID {
        let Some((kind, area, at)) = w.game_object(p.target)? else { return Ok(0) };
        if kind <= 4 || area != w.area_of(c)? {
            return Ok(0);
        }
        position = at;
    }
    let Some(spell) = w.spell_info(p.spell)? else { return Ok(0) };
    let area = w.area_of(c)?;
    if area == 0 || w.creature_field(c, CreatureField(0xec, 4)) == 0 {
        return Ok(0);
    }
    let area = w.area_id(area)?;
    let range = spell_range(w, c, &spell, p.target)?;
    let node = CastNode::from(p);
    let point = node.position();
    if p.instant == 1 {
        w.queue_node(c, front, QueuedNode::Cast { group: GROUP_NEW, node })?;
    } else {
        let at = w.object_position(w.creature_as_object(c));
        let d = roll::difference(position, at);
        let d2 = (d[2] as f64 * d[2] as f64 + (d[1] as f64 * d[1] as f64 + d[0] as f64 * d[0] as f64)) as f32;
        let far = ((range as f64 * range as f64) as f32) < d2;
        if !front {
            let mut group = GROUP_NEW;
            if far {
                w.queue_node(c, false, QueuedNode::Move { group, position, area, target: p.target, range })?;
                group = GROUP_CURRENT;
                w.queue_node(c, false, check_node(group, point, area, p.target, range, 1))?;
            }
            w.queue_node(c, false, face_node(group, point, p.target))?;
            w.queue_node(c, false, QueuedNode::Cast { group: GROUP_CURRENT, node })?;
        } else {
            w.queue_node(c, true, QueuedNode::Cast { group: GROUP_NEW, node })?;
            w.queue_node(c, true, face_node(GROUP_CURRENT, point, p.target))?;
            w.queue_node(c, true, check_node(GROUP_CURRENT, point, area, p.target, range, 0))?;
            if far {
                w.queue_node(c, true, QueuedNode::Move { group: GROUP_CURRENT, position, area, target: p.target, range })?;
                // : a party member farther than 0.5 m (`fcomp qword 0.25`
                // `test ah, 0x41; jne`: d^2 above 0.25) gets the party bar's 0xa5ed.
                if w.party_member(c) != 0 && d2 as f64 > 0.25 {
                    w.party_bar_message(c, PARTY_MESSAGE_MOVING)?;
                }
            }
        }
        let field = if p.area_target == 0 { p.target } else { area };
        w.set_creature_field(c, creature_field::SECOND_TARGET, field);
    }
    Ok(1)
}

fn face_node(group: u16, position: [f32; 3], target: u32) -> QueuedNode {
    if target == INVALID { QueuedNode::FacePoint { group, position } } else { QueuedNode::FaceObject { group, target } }
}

fn check_node(group: u16, position: [f32; 3], area: u32, target: u32, range: f32, flag: u32) -> QueuedNode {
    if target == INVALID { QueuedNode::CheckPoint { group, position, area, target, range } } else { QueuedNode::CheckObject { group, target, range, flag } }
}

/// : the round's first action is due (its due time at most the round timer).
fn round_has_due_action<W: CastWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    let r = round_of(w, c)?;
    Ok(w.round_action_first(r)?.is_some_and(|a| a.due <= w.round_get(r, RoundValue::Timer) as i32))
}

/// AIActionCombat's case 9: the round's spell action becomes AddCastSpellActions(..., add to
/// front 1, from round 1); the action is done with (answer 4).
pub fn combat_action_cast<W: CastWorld + ?Sized>(w: &mut W, c: W::Creature, params: &CastParams) -> Answer<u32> {
    add_cast_spell_actions(w, c, params, true, true)?;
    Ok(4)
}

// --- the cast action ----------------------------------------------------------------------------------

/// The node's flag (AddAction sets it; the cast clears it once paid) and the
/// milliseconds since the action began; `flag_set` says the update wrote the flag (its first past
/// the conjure time: stores the round's test there).
pub struct CastState {
    pub flag_70: u32,
    pub elapsed: u32,
    pub flag_set: bool,
}

/// A failed or cut short cast ( common exit is the catch's; the other failures share
/// this order): CSWSCreature::RemoveSpellActionFromRound, then ProcessPendingCombatActions (the
/// round's kind-2 actions removed, its due equips queued: nothing a cast queues), answering 3.
fn fail<W: CastWorld + ?Sized>(w: &mut W, c: W::Creature) -> Answer<u32> {
    w.remove_spell_action_from_round(c)?;
    w.process_pending_combat_actions(c)?;
    Ok(FAILED)
}

/// The conjure animation for CastAnim.
fn conjure_animation(anim: u16) -> u16 {
    match anim {
        3 => 11000,
        2 => 0x2720,
        1 => 0x271f,
        7 => 0x27b2,
        _ => 0x271f,
    }
}

/// The cast animation for CastAnim; None for 8 and 9.
fn cast_animation(anim: u16) -> Option<u16> {
    Some(match anim {
        2 => 0x2722,
        1 => 0x2721,
        3 => 0x2723,
        4 => 0x2724,
        7 => 0x274d,
        8 | 9 => return None,
        10 => 0x28ae,
        12 => 0x117,
        11 => 0x28af,
        _ => 0x274d,
    })
}

/// AIActionCastSpell: one update of the cast action. Answers 1 (in progress), 2
/// (done) or 3 (failed or cut short).
pub fn cast_spell_action<W: CastWorld + ?Sized>(w: &mut W, c: W::Creature, node: &CastNode, state: &mut CastState) -> Answer<u32> {
    if w.party_member(c) != 0 {
        w.party_bar_message(c, PARTY_MESSAGE_CASTING)?;
    }
    w.set_creature_field(c, field::FIELD_570, 3000);
    if w.dead(c)? || party_down(w, c)? {
        return fail(w, c);
    }
    let fake = node.flags & 0x8000_0000 != 0;
    let instant = node.flags & 0x4000_0000 != 0;
    let projectile = node.flags as u8;
    let target = node.target;
    let position = node.position();
    let own_object = w.creature_as_object(c);
    if target == INVALID {
        let d = roll::difference(position, w.object_position(own_object));
        if d != [0.0; 3] {
            w.set_orientation(c, normalize(d))?;
        }
    } else {
        w.lock_orientation(c, target)?;
    }
    let Some(spell) = w.spell_info(node.spell)? else { return fail(w, c) };
    let types = w.equipped_item_types(c)?;
    if spell.forbid_mask & types != 0 || spell.require_mask & types != spell.require_mask {
        return fail(w, c);
    }
    if node.feat != u32::MAX {
        let s = w.creature_stats(c).need()?;
        if tsl_rules::stats::feat_remaining_uses(w, s, node.feat as u16)? == 0 {
            return fail(w, c);
        }
    }
    let own_area = w.creature_field(c, field::AREA);
    w.set_creature_field(c, creature_field::FIELD_56C, if target == INVALID { own_area } else { target });
    let target_object = if target == INVALID { None } else { w.game_object(target)? };
    if target != INVALID && target_object.is_none() {
        return fail(w, c);
    }
    let victim = if target == INVALID { None } else { w.creature_by_object_id(target)? };
    if let Some(v) = victim
        && (w.dead(v)? || party_down(w, v)?)
    {
        return fail(w, c);
    }
    // Step 7: the activities.
    let keep = KEEP_ACTIVITY_SPELLS.contains(&node.spell);
    if keep && w.creature_field(c, field::ACTIVITY_1120) & 1 != 0 {
        let v = w.creature_field(c, field::ACTIVITY_1124);
        w.set_creature_field(c, field::ACTIVITY_1124, v | 1);
    }
    if !fake && !w.in_game_gui_flag()? {
        w.combat_activity(c, 1)?;
    }
    if keep && w.creature_field(c, field::ACTIVITY_1124) & 1 == 1 {
        let v = w.creature_field(c, field::ACTIVITY_1124);
        w.set_creature_field(c, field::ACTIVITY_1124, v & !1);
    }
    if instant {
        w.set_creature_field(c, field::SPELL, node.spell);
        w.set_creature_field(c, field::DOMAIN, node.domain);
        w.set_creature_field(c, field::TARGET, target);
        w.set_creature_field(c, field::LOCATION_X, node.position[0]);
        w.set_creature_field(c, field::LOCATION_Y, node.position[1]);
        w.set_creature_field(c, field::LOCATION_Z, node.position[2]);
        w.set_creature_field(c, field::CLASS, node.class);
        w.set_creature_field(c, field::IMPACT_OBJECT, INVALID);
        w.set_creature_field(c, field::SPONTANEOUS, node.spontaneous);
        w.set_creature_field(c, field::META, node.meta);
        w.set_creature_field(c, field::IMPACT_SENT, 0);
        w.set_creature_field(c, field::COST, 0);
        let ms = travel_time(w, c, &spell, projectile)?;
        w.set_creature_field(c, field::TRAVEL_MS, ms);
        if !fake {
            if w.area_of(c)? == 0 {
                return fail(w, c);
            }
            let class = node.class as u8;
            if class != CLASS_NONE && w.creature_field(c, field::PAID) == 0 {
                if node.spontaneous == 0 && !pay(w, c, node.spell, class, node.caster_level as u8)? {
                    return fail(w, c);
                }
                w.set_creature_field(c, field::PAID, 1);
            }
            impact(w, c, node.spell, position, target, node.class as u8, INVALID, projectile)?;
        } else {
            w.cast_visual_at(c, node.spell, target, position, ms)?;
            w.set_creature_field(c, field::IMPACT_SENT, 1);
        }
        w.lock_orientation(c, INVALID)?;
        w.set_creature_field(c, field::PAID, 0);
        if node.feat != u32::MAX {
            w.take_feat_use(c, node.feat as u16)?;
        }
        w.remove_spell_action_from_round(c)?;
        w.process_pending_combat_actions(c)?;
        return Ok(DONE);
    }
    let (conj, cast, catch) = (spell.conj_time as u32, spell.cast_time as u32, spell.catch_time as u32);
    let total = conj.wrapping_add(cast).wrapping_add(catch);
    let r = round_of(w, c)?;
    let own = w.creature_id(c);
    if w.round_get(r, RoundValue::Active) == 0 {
        let engaged = round::resolve_engaged_state(w, c, target)?;
        let master = round::resolve_master_state(w, c, target, engaged)?;
        round::start_combat_round(w, c, target, engaged, master as u32, 0, 0)?;
        spell_round(w, c, node.spell, fake as u32)?;
        round::set_paused(w, r, 1, own);
        round::set_pause_timer(w, r, total as i32, 0);
        round::decrement_round_length(w, c, total as i32, 0)?;
        if engaged != 0
            && let Some(v) = victim
            && w.creature_id(v) != own
            && !fake
        {
            round::start_combat_round(w, v, own, engaged, (!master) as u32, 0, 0)?;
            let theirs = round_of(w, v)?;
            round::set_paused(w, theirs, 1, w.creature_id(v));
            round::set_pause_timer(w, theirs, total as i32, 0);
            round::decrement_round_length(w, v, total as i32, 0)?;
        }
        if !fake {
            w.casting_broadcast(c, node.spell, target)?;
        }
    } else if w.round_get(r, RoundValue::Paused) == 0 && (w.round_get(r, RoundValue::AttacksStarted) as i32) < 1 {
        spell_round(w, c, node.spell, fake as u32)?;
        round::set_paused(w, r, 1, own);
        round::set_pause_timer(w, r, total as i32, 0);
        round::decrement_round_length(w, c, total as i32, 0)?;
        if w.round_get(r, RoundValue::MasterFlag) != 0
            && let Some(v) = victim
        {
            let theirs = round_of(w, v)?;
            round::set_paused(w, theirs, 1, w.creature_id(v));
            round::set_pause_timer(w, theirs, total as i32, 0);
            round::decrement_round_length(w, v, total as i32, 0)?;
        }
    }
    let elapsed = state.elapsed;
    if elapsed == 0 {
        w.set_creature_field(c, field::SPELL, node.spell);
        w.set_creature_field(c, field::DOMAIN, node.domain);
        w.set_creature_field(c, field::TARGET, target);
        w.set_creature_field(c, field::LOCATION_X, node.position[0]);
        w.set_creature_field(c, field::LOCATION_Y, node.position[1]);
        w.set_creature_field(c, field::LOCATION_Z, node.position[2]);
        w.set_creature_field(c, field::IMPACT_SENT, 0);
        w.set_creature_field(c, field::COST, 0);
    }
    if elapsed < conj {
        w.set_animation(c, conjure_animation(spell.cast_anim))?;
        return Ok(IN_PROGRESS);
    }
    if state.flag_70 == 1 {
        state.flag_70 = 0;
        state.flag_set = true;
        if !fake {
            if w.area_of(c)? == 0 {
                return fail(w, c);
            }
            let class = node.class as u8;
            if class != CLASS_NONE && w.creature_field(c, field::PAID) == 0 {
                if node.spontaneous == 0 && !pay(w, c, node.spell, class, node.caster_level as u8)? {
                    return fail(w, c);
                }
                w.set_creature_field(c, field::PAID, 1);
            }
            let count = w.effect_count(c).max(0) as usize;
            if (0..count).any(|i| w.effect_type(w.effect(c, i)) == EFFECT_BREAKS_CAST) {
                w.set_animation(c, 0x2711)?;
                w.lock_orientation(c, INVALID)?;
                w.set_creature_field(c, field::PAID, 0);
                if !instant {
                    w.send_feedback(c, FEEDBACK_CAST_BROKEN, None);
                }
                return fail(w, c);
            }
        }
        w.set_creature_field(c, field::CLASS, node.class);
        w.set_creature_field(c, field::IMPACT_OBJECT, INVALID);
        w.set_creature_field(c, field::SPONTANEOUS, node.spontaneous);
        w.set_creature_field(c, field::META, node.meta);
        let ms = travel_time(w, c, &spell, projectile)?;
        w.set_creature_field(c, field::TRAVEL_MS, ms);
    }
    if conj.wrapping_add(cast) <= elapsed && w.creature_field(c, field::IMPACT_SENT) != 0 {
        if elapsed < total {
            w.set_animation(c, 0x27b1)?;
            return Ok(IN_PROGRESS);
        }
        let ready = w.pause_ready_animation(c)?;
        w.set_animation(c, ready)?;
        w.lock_orientation(c, INVALID)?;
        w.set_creature_field(c, field::PAID, 0);
        if node.feat != u32::MAX {
            w.take_feat_use(c, node.feat as u16)?;
        }
        w.remove_spell_action_from_round(c)?;
        w.process_pending_combat_actions(c)?;
        return Ok(DONE);
    }
    if let Some(animation) = cast_animation(spell.cast_anim) {
        w.set_animation(c, animation)?;
    }
    if w.creature_field(c, field::IMPACT_SENT) == 0 {
        if !fake {
            let started = w.round_get(r, RoundValue::AttacksStarted);
            w.round_set(r, RoundValue::AttacksStarted, started.wrapping_add(1));
            impact(w, c, node.spell, position, target, node.class as u8, INVALID, projectile)?;
        } else {
            let ms = w.creature_field(c, field::TRAVEL_MS);
            w.cast_visual_at(c, node.spell, target, position, ms)?;
            w.set_creature_field(c, field::IMPACT_SENT, 1);
        }
    }
    Ok(IN_PROGRESS)
}

/// : the round is a spell's.
fn spell_round<W: CastWorld + ?Sized>(w: &mut W, c: W::Creature, spell: u32, fake: u32) -> Answer<()> {
    let r = round_of(w, c)?;
    w.round_set(r, RoundValue::SpellRound, 1);
    w.round_set(r, RoundValue::FlagA8c, fake);
    w.set_creature_field(c, creature_field::ROUND_KIND, 4);
    w.set_creature_field(c, creature_field::SPELL_ROUND_FIELD, spell);
    Ok(())
}

/// normalize: (1, 0, 0) below a magnitude of 1e-9; else each component times the
/// reciprocal (stored as a float).
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let m = roll::magnitude(v);
    if (m as f64) < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let inv = (1.0 / m as f64) as f32;
    v.map(|x| (x as f64 * inv as f64) as f32)
}

// --- paying ---------------------------------------------------------------------------------------------

/// The Force point cost of a spell for the caster as and work it out:
/// (the cost, the hit points' share under Force Body). The zone is Force rating
/// at the caster (tsl-rules' `alignment_zone`).
pub fn cast_cost<W: CastWorld + ?Sized>(w: &W, c: W::Creature, spell: u32) -> Answer<(i32, i32)> {
    let s = w.creature_stats(c).need()?;
    let handle = w.spell(spell as i32).need()?;
    let zone = w.alignment_zone(c)?;
    let cost = force_point_cost(w, handle, w.alignment(s) as i32, w.party_member(c) != 0, zone, w.active_form(c), w.ability_modifier(s, Ability::Cha))?;
    let count = w.effect_count(c).max(0) as usize;
    let force_body = (0..count).map(|i| w.effect(c, i)).find(|&e| w.effect_type(e) == EFFECT_FORCE_BODY).map(|e| w.effect_int(e, 0));
    Ok(match force_body {
        None | Some(-1) => (cost, 0),
        Some(level) => tsl_rules::stats::force_body_cost(cost, level),
    })
}

/// : already paid answers 1; a spell-like
/// ability is used up; otherwise takes the Force points (the bonus
/// first) and Force Body's hit points (the bonus hit points first), enforcing at least 1 HP
/// remaining before paying.
pub fn pay<W: CastWorld + ?Sized>(w: &mut W, c: W::Creature, spell: u32, class: u8, caster_level: u8) -> Answer<bool> {
    if w.creature_field(c, field::PAID) != 0 {
        return Ok(true);
    }
    let s = w.creature_stats(c).need()?;
    if class == CLASS_SPELL_LIKE {
        w.use_spell_like(s, spell, caster_level)?;
        return Ok(true);
    }
    if w.spell(spell as i32).is_none() {
        return Ok(false);
    }
    let (mut cost, mut hp_cost) = cast_cost(w, c, spell)?;
    if hp_cost > 0 && w.current_hit_points(c)? as i32 - hp_cost < 1 {
        return Ok(false);
    }
    let bonus = (w.force_points_bonus(s) as i16 as i32).max(0);
    if bonus >= cost {
        w.set_force_points_bonus(s, (bonus - cost) as i16)?;
    } else {
        w.set_force_points_bonus(s, 0)?;
        cost -= bonus;
        let current = w.force_points(s) as i32;
        let left = (current - cost).max(0) as i16;
        w.set_current_force_points(s, left)?;
    }
    if hp_cost > 0 {
        let bonus_hp = i32::from(w.bonus_hit_points(c)).max(0);
        if bonus_hp >= hp_cost {
            w.set_bonus_hit_points(c, bonus_hp - hp_cost);
        } else {
            w.set_bonus_hit_points(c, 0);
            hp_cost -= bonus_hp;
            let o = w.creature_as_object(c);
            let hp = w.hit_points_alone(o)? as i32;
            hp::set_current_hit_points(w, o, (hp - hp_cost).max(1));
        }
    }
    Ok(true)
}

// --- the travel time and the impact ----------------------------------------------------------------------

pub fn travel_time<W: CastWorld + ?Sized>(w: &W, c: W::Creature, spell: &SpellInfo, path: u8) -> Answer<u32> {
    if spell.proj == 0 {
        return Ok(0);
    }
    let at = w.object_position(w.creature_as_object(c));
    let target = w.creature_field(c, field::TARGET);
    let v = if target == INVALID {
        let to = [field::LOCATION_X, field::LOCATION_Y, field::LOCATION_Z].map(|f| f32::from_bits(w.creature_field(c, f)));
        roll::difference(to, at)
    } else {
        match w.game_object(target)? {
            Some((_, _, to)) => roll::difference(to, at),
            None => [0.0; 3],
        }
    };
    Ok(travel_ms(spell, v, path))
}

/// time for a spell with a projectile (Proj not 0) over the vector `v` to the
/// target, by the path (0: the spell's ProjType).
pub fn travel_ms(spell: &SpellInfo, v: [f32; 3], path: u8) -> u32 {
    let magnitude = roll::magnitude(v);
    let log = (magnitude as f64).ln() as f32;
    let mut speed = (log as f64 * 3.0 + 2.0) as f32;
    let path = if path == 0 { spell.proj_type as u8 } else { path };
    match path {
        1 => speed = (speed as f64 + speed as f64) as f32,
        3 => return 2000,
        5 => speed = (speed as f64 * 1.5) as f32,
        7 => speed = (magnitude as f64 / 2.0) as f32,
        8 => speed = (speed as f64 * 0.400_000_005_960_464_5) as f32,
        _ => {}
    }
    // fcomp 0.0 with `test ah, 0x41; jp`: below or equal (not unordered) is 1 ms.
    if speed <= 0.0 {
        return 1;
    }
    let ms = (magnitude as f64 / speed as f64 * 1000.0).trunc() as i64 as u32;
    if spell.proj_type == 6 { ms.wrapping_add(2500) } else { ms }
}

/// : with the impact
/// not sent yet, the cast message (a creature caster, not instant), the clients' visual and AI
/// event 8 after the travel time; then the impact is sent.
#[allow(clippy::too_many_arguments)]
pub fn impact<W: CastWorld + ?Sized>(w: &mut W, c: W::Creature, spell: u32, position: [f32; 3], target: u32, _class: u8, object: u32, _path: u8) -> Answer<()> {
    let Some(info) = w.spell_info(spell)? else { return Ok(()) };
    if w.creature_field(c, field::IMPACT_SENT) == 0 {
        let own = w.creature_id(c);
        let (cost, share) = cast_cost(w, c, spell)?;
        let s = w.creature_stats(c).need()?;
        let points = (w.force_points(s) as i32 + w.force_points_bonus(s) as i32) as i16;
        let hp = w.current_hit_points(c)?;
        let message = Message::new(0)
            .object(0, own)
            .object(1, object)
            .object(2, target)
            .int(0, spell)
            .int(1, info.force_points as u32)
            .int(2, cost as u32)
            .int(3, points as i32 as u32)
            .int(4, share as u32)
            .int(5, hp as i32 as u32);
        w.cast_message(c, spell, message)?;
        let ms = w.creature_field(c, field::TRAVEL_MS);
        w.cast_visual_at(c, spell, target, position, ms)?;
        let area = w.area_of(c)?;
        let area = if area == 0 { INVALID } else { w.area_id(area)? };
        let impact = Impact { spell, caster: own, target, object, position, script: info.impact_script().to_vec(), area, cost };
        w.schedule_impact(c, ms, impact)?;
    }
    w.set_creature_field(c, field::IMPACT_SENT, 1);
    Ok(())
}

// --- the routines -----------------------------------------------------------------------------------------

/// on a creature: GetLevel(1) + 5 + the CHA and WIS modifiers, 5 more for
/// spells 0x9f-0xa1, and +4 / +3 / +2 for the first of feats 0x5a, 0x59, 0x58 held.
pub fn spell_save_dc<W: CastWorld + ?Sized>(w: &W, c: W::Creature, spell: i32) -> Answer<i32> {
    let s = w.creature_stats(c).need()?;
    let mut dc = level(w, s, true)? as i32 + 5 + w.ability_modifier(s, Ability::Cha) as i32 + w.ability_modifier(s, Ability::Wis) as i32;
    if (0x9f..=0xa1).contains(&spell) {
        dc += 5;
    }
    if has_feat(w, s, 0x5a) {
        dc += 4;
    } else if has_feat(w, s, 0x59) {
        dc += 3;
    } else if has_feat(w, s, 0x58) {
        dc += 2;
    }
    Ok(dc)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AoeCreator {
    pub creator: u32,
    pub meta: Option<u8>,
    pub save_dc: Option<i32>,
    pub level: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AoeCaster {
    pub spell: i32,
    pub meta: u8,
    pub class: u8,
}

/// SetCreator's writes from what it asks (`save_dc`, `innate_level` GetSpell's
/// `class_level` ), in its order.
pub fn aoe_creator(
    creator: u32,
    caster: Option<AoeCaster>,
    save_dc: impl FnOnce(i32) -> Answer<i32>,
    innate_level: impl FnOnce(i32) -> Answer<Option<u8>>,
    class_level: impl FnOnce(u8) -> Answer<u8>,
) -> Answer<AoeCreator> {
    let mut out = AoeCreator { creator, ..AoeCreator::default() };
    let Some(c) = caster.filter(|c| c.spell != -1) else { return Ok(out) };
    out.meta = Some(c.meta);
    out.save_dc = Some(save_dc(c.spell)?);
    out.level = match c.class {
        0xff | 0xfe => innate_level(c.spell)?.map(|l| (l as u32 * 2).wrapping_sub(1)),
        slot => Some(class_level(slot)? as u32),
    };
    Ok(out)
}

/// SetCreator over the cast world: `caster` is the creator when GetCreatureByGameObjectID finds a
/// creature, with its GetEffectSpellId.
pub fn aoe_set_creator<W: CastWorld + ?Sized>(w: &W, creator: u32, caster: Option<(W::Creature, i32)>) -> Answer<AoeCreator> {
    let Some((c, spell)) = caster else { return aoe_creator(creator, None, |_| Ok(0), |_| Ok(None), |_| Ok(0)) };
    let info = AoeCaster { spell, meta: w.creature_field(c, field::META) as u8, class: w.creature_field(c, field::CLASS) as u8 };
    aoe_creator(
        creator,
        Some(info),
        |spell| spell_save_dc(w, c, spell),
        |spell| Ok(w.spell_info(spell as u32)?.map(|s| s.innate_level())),
        |slot| {
            let s = w.creature_stats(c).need()?;
            Ok(tsl_rules::stats::class_level(w, s, slot, true))
        },
    )
}

/// ResistForce(source, target) for a creature source and target: the caster
/// level, Force immunity (2), the target's Force resistance against d20 + caster level (1
/// resisted). `caller_aoe_level` is an area-of-effect caller's (None: the caller isn't
/// one). Non-creature subjects are the caller's to answer.
pub fn resist_force<W: CastWorld + ?Sized>(w: &mut W, source: W::Creature, target: W::Creature, caller_aoe_level: Option<u32>) -> Answer<i32> {
    let spell_id = w.creature_field(source, field::SPELL);
    let Some(spell) = w.spell_info(spell_id)? else { return Ok(0) };
    let level = match caller_aoe_level {
        Some(l) => l,
        None => {
            if w.creature_field(source, field::ON_HIT_SPELL) == 1 {
                w.creature_field(source, field::ON_HIT_LEVEL)
            } else {
                let class = w.creature_field(source, field::CLASS) as u8;
                if class == CLASS_NONE || class == CLASS_SPELL_LIKE {
                    (spell.innate_level() as u32).wrapping_mul(2).wrapping_sub(1)
                } else {
                    let s = w.creature_stats(source).need()?;
                    tsl_rules::stats::level(w, s, false)? as u32
                }
            }
        }
    };
    let count = w.effect_count(target).max(0) as usize;
    let s = w.creature_stats(target).need()?;
    let start = w.first_effect(s, tsl_rules::EffectGroup::ForceImmunity) as usize;
    let mut immune = false;
    for i in start..count {
        let e = w.effect(target, i);
        let kind = w.effect_type(e);
        if kind > EFFECT_FORCE_IMMUNITY {
            break;
        }
        if kind == EFFECT_FORCE_IMMUNITY && (w.effect_int(e, 0) == spell_id as i32 || w.effect_int(e, 0) == -1) {
            immune = true;
            break;
        }
    }
    if immune {
        let message = Message::new(0).int(1, spell_id).object(0, w.creature_id(target));
        w.send_feedback(target, FEEDBACK_IMMUNE, Some(message.clone()));
        w.send_feedback(source, FEEDBACK_IMMUNE, Some(message));
        return Ok(2);
    }
    match spell.user_type {
        1 => {
            let resistance = tsl_rules::stats::combat_info_difference(w, s) as i8 as i32;
            if resistance < 1 {
                return Ok(0);
            }
            let roll = roll_dice(w, 1, 20)? as u32;
            let resisted = ((roll + level) as i32) < resistance;
            if resisted {
                w.resist_messages(w.creature_id(source), w.creature_id(target), roll, level, resistance)?;
            }
            Ok(resisted as i32)
        }
        2 => Ok(0),
        _ => Ok(-1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_area_of_effects_creator() {
        let never = |_: i32| -> Answer<i32> { panic!("not asked") };
        assert_eq!(aoe_creator(7, None, never, |_| panic!(), |_| panic!()), Ok(AoeCreator { creator: 7, ..AoeCreator::default() }));
        let idle = AoeCaster { spell: -1, meta: 3, class: 0 };
        assert_eq!(aoe_creator(7, Some(idle), never, |_| panic!(), |_| panic!()), Ok(AoeCreator { creator: 7, ..AoeCreator::default() }));
        let item = AoeCaster { spell: 9, meta: 3, class: 0xff };
        let w = aoe_creator(7, Some(item), |s| Ok(10 + s), |s| Ok(Some(s as u8 - 6)), |_| panic!()).unwrap();
        assert_eq!(w, AoeCreator { creator: 7, meta: Some(3), save_dc: Some(19), level: Some(5) });
        let zero = aoe_creator(7, Some(AoeCaster { class: 0xfe, ..item }), |_| Ok(0), |_| Ok(Some(0)), |_| panic!()).unwrap();
        assert_eq!(zero.level, Some(u32::MAX));
        let missing = aoe_creator(7, Some(item), |_| Ok(0), |_| Ok(None), |_| panic!()).unwrap();
        assert_eq!(missing.level, None);
        let class = aoe_creator(7, Some(AoeCaster { class: 1, ..item }), |_| Ok(0), |_| panic!(), |slot| Ok(4 + slot)).unwrap();
        assert_eq!(class.level, Some(5));
    }

    #[test]
    fn animations_follow_cast_anim() {
        assert_eq!(conjure_animation(1), 0x271f);
        assert_eq!(conjure_animation(3), 11000);
        assert_eq!(cast_animation(1), Some(0x2721));
        assert_eq!(cast_animation(8), None);
        assert_eq!(cast_animation(12), Some(0x117));
    }

    #[test]
    fn flags_carry_fake_and_instant() {
        let p = CastParams { projectile: 3, fake: 1, instant: 1, ..CastParams::default() };
        assert_eq!(p.flags(), 0xc000_0003);
    }

    #[test]
    fn queued_actions_are_laid_out_as_game_pushes_them() {
        use crate::heads::ActionParam::{Float, Int, Object};
        let node = CastNode { spell: 9, class: 0xff, domain: 0, meta: 0xff, spontaneous: 0, target: 0x7f00_0005, position: [1.0f32.to_bits(), 2.0f32.to_bits(), 3.0f32.to_bits()], flags: 0x8000_0007, feat: u32::MAX, caster_level: 0xff };
        let QueuedAction::Action { kind, group, params } = queued_action(true, &QueuedNode::Cast { group: GROUP_NEW, node }) else { panic!("an action") };
        assert_eq!((kind, group), (0xf, 0xffff));
        assert_eq!(params, vec![Int(9), Int(0xff), Int(0), Int(0xff), Int(0), Object(0x7f00_0005), Float(1.0), Float(2.0), Float(3.0), Int(0x8000_0007), Int(u32::MAX), Int(0xff)]);
        let point = QueuedNode::CheckPoint { group: GROUP_CURRENT, position: [1.0, 2.0, 3.0], area: 0x7f00_0002, target: INVALID, range: 2.5 };
        let QueuedAction::Action { kind, params, .. } = queued_action(true, &point) else { panic!("an action") };
        assert_eq!(kind, 0x12);
        assert_eq!(params.len(), 8);
        assert_eq!(params[3..7], [Object(0x7f00_0002), Object(INVALID), Int(1), Float(2.5)]);
        let Float(last) = params[7] else { panic!("the eighth is a float pair") };
        assert_eq!(last.to_bits(), 1, "its word is the integer 1 ([ebp-0x48])");
        let QueuedAction::Action { params, .. } = queued_action(false, &point) else { panic!("an action") };
        assert_eq!(params.len(), 7);
        let QueuedAction::Action { kind, params, .. } = queued_action(true, &QueuedNode::CheckObject { group: GROUP_CURRENT, target: 0x7f00_0005, range: 2.5, flag: 0 }) else { panic!("an action") };
        assert_eq!((kind, params), (0x11, vec![Object(0x7f00_0005), Int(1), Float(2.5), Float(2.5), Int(1), Int(0), Int(1)]));
        let QueuedAction::Action { kind, params, .. } = queued_action(true, &QueuedNode::FaceObject { group: GROUP_CURRENT, target: 0x7f00_0005 }) else { panic!("an action") };
        assert_eq!((kind, params), (0x13, vec![Object(0x7f00_0005)]));
        let QueuedAction::Action { kind, params, .. } = queued_action(true, &QueuedNode::FacePoint { group: GROUP_CURRENT, position: [1.0, 2.0, 3.0] }) else { panic!("an action") };
        assert_eq!((kind, params), (0x31, vec![Float(1.0), Float(2.0), Float(3.0)]));
        let QueuedAction::Move(mv) = queued_action(true, &QueuedNode::Move { group: GROUP_CURRENT, position: [1.0, 2.0, 3.0], area: 0x7f00_0002, target: INVALID, range: 2.5 }) else { panic!("a move") };
        assert_eq!((mv.group, mv.point, mv.area, mv.target, mv.run, mv.range, mv.timeout, mv.bit_10), (GROUP_CURRENT, [1.0, 2.0, 3.0], 0x7f00_0002, INVALID, 1, 2.5, 0.0, 1));
        assert_eq!((mv.client_path, mv.client_path_id, mv.formation, mv.bits_7, mv.shorten, mv.bit_9, mv.offset, mv.timer), (0, 0, 0, 0, 0, 0, [0.0; 2], (0, 0)));
    }

    #[test]
    fn the_spell_round_action_is_laid_out_correctly() {
        let p = CastParams { spell: 9, class: 2, domain: 3, meta: 4, spontaneous: 5, position: [0x10, 0x11, 0x12], target: 0x7f00_0005, arg9: 0x99, area_target: 1, fake: 0, projectile: 7, instant: 0, feat: 0x55, caster_level: 0xfe };
        let a = spell_round_action(&p);
        let w = a.raw.expect("the words");
        let at = |offset: usize| w[offset / 4];
        assert_eq!((at(0x10) & 0xff, at(4) & 0xffff, at(8)), (9, 0x2721, 500));
        assert_eq!((at(0x24), at(0x28), at(0x2c), at(0x30), at(0x34)), (9, 2, 3, 4, 5));
        assert_eq!((at(0x38), at(0x3c), at(0x40), at(0x44), at(0x48), at(0x4c)), (0x10, 0x11, 0x12, 0x7f00_0005, 1, 0));
        assert_eq!((at(0x50) & 0xff, at(0x54), at(0x5c), at(0x60) & 0xff, at(0x84)), (7, 0, 0x55, 0xfe, 0x99));
        assert_eq!((at(0x14), at(0x18), at(0x20), at(0x64), at(0x7c)), (INVALID, 1, INVALID, INVALID, 4));
        assert_eq!((at(0), at(0xc)), (0, 0));
        assert_eq!((a.kind, a.cast), (ROUND_SPELL, Some(p)));
    }
}
