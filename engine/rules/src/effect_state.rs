//! - type 8, set state: the "debilitated" state byte
//! (creature : confused 1, frightened 2, stunned 4, paralyzed 5, sleep 6, horrified 8
//! knocked down 0xe, droid confused 0x10, mind trick 0x12, droid scramble 0x13), the immunities
//! and feature immunities that refuse each state, an AI state effect (23) and a type 9 effect
//! that does the rest
//! - type 9: clears the actions and the combat round's
//! actions, applies the state's own effects (AI state, saves, a visual), the ambient animation
//! the end-of-round script and the visible list on removal
//! - type 20, knockdown: the combat round's pause, the fall
//! animation by the creator's side, a set-state 0xe effect
//! - types 1 and 3, haste and slow: the net of haste and slow
//! effects decides the internal 41 or 42 effect
//! - type 21, deaf: an AI state and an arcane spell failure
//! - type 45, curse: six ability
//! decreases, the CON one queued as an event from the creator
//! - type 46, silence: an AI
//! state and
//! - type 60, force push: the creature turned away from the
//! pusher and walked (the quick walk) up to a distance along the line, then a set state
//! 9; its removal an orientation unlock and a 2.55 s AI state.
//!
//! - type 44, modify attacks: the combat round's second
//! extra-attacks count plus or minus integer 0
//! - types 51 and 52, dispel all and dispel best: a d20
//! against the level of whoever cast each magical effect on the target, the winners removed by
//! a queued event (kind 0xe) and the spells named to the clients.
//!
//! - types 35 and 5, poison and disease: the immunity and
//! plot refusals, the saving throw (`Step::Save`: the plan holds both outcomes and the world
//! rolls once), the first ApplyPoisonDamage and the effect's own timing integers
//! - type 63, sanctuary: a Will save per
//! creature of the area that has the caster in its visible list, the entry's sanctuary bits
//! (+4 bits 2-3), and the module's list.
//!
//! A handler is `(list handler, object, effect[, loading])`: the object and effect are
//! Options, and where the game would read through a null pointer, past an effect's integers or
//! past an attack array the plan is Left before anything changes.

use crate::effect_extra::VisualWorld;
use crate::effect_rest as rest;
use crate::game_effect::{DURATION_BITS, DURATION_INSTANT, KIND_BITS, KIND_MAGICAL};
use crate::{Answer, CreatureEffectField, EffectGroup, Left, Need};

// --- the effect types and constants -------------------------------------------------------------

pub const TYPE_HASTE: u16 = 1;
pub const TYPE_SLOW: u16 = 3;
pub const TYPE_SET_STATE: u16 = 8;
pub const TYPE_STATE: u16 = 9;
pub const TYPE_ATTACK_DECREASE: u16 = 0xb;
pub const TYPE_ENTANGLE: u16 = 0x12;
pub const TYPE_KNOCKDOWN: u16 = 0x14;
pub const TYPE_AI_STATE: u16 = 0x17;
pub const TYPE_SAVE_DECREASE: u16 = 0x1b;
pub const TYPE_MOVEMENT_INCREASE: u16 = 0x1c;
pub const TYPE_MOVEMENT_DECREASE: u16 = 0x1d;
pub const TYPE_VISUAL: u16 = 0x1e;
pub const TYPE_ABILITY_DECREASE: u16 = 0x25;
pub const TYPE_LINK: u16 = 0x28;
pub const TYPE_HASTE_INTERNAL: u16 = 0x29;
pub const TYPE_SLOW_INTERNAL: u16 = 0x2a;
pub const TYPE_AC_INCREASE: u16 = 0x30;
pub const TYPE_AC_DECREASE: u16 = 0x31;
pub const TYPE_59: u16 = 0x3b;
pub const TYPE_DEAF: u16 = 0x15;
pub const TYPE_ARCANE_SPELL_FAILURE: u16 = 0x19;
pub const TYPE_CURSE: u16 = 0x2d;
pub const TYPE_SILENCE: u16 = 0x2e;
pub const TYPE_FORCE_PUSH: u16 = 0x3c;
pub const TYPE_MODIFY_ATTACKS: u16 = 0x2c;
pub const TYPE_DISPEL_ALL: u16 = 0x33;
pub const TYPE_DISPEL_BEST: u16 = 0x34;
pub const TYPE_DISGUISE: u16 = 0x3e;
pub const TYPE_DISEASE: u16 = 5;
pub const TYPE_POISON: u16 = 0x23;
pub const TYPE_INVISIBILITY: u16 = 0x2f;
pub const TYPE_SANCTUARY: u16 = 0x3f;
pub const TYPE_FORCE_RESISTED: u16 = 0x69;
// Round 10: the rest of the small ones.
pub const TYPE_53: u16 = 0x35;
pub const TYPE_54: u16 = 0x36;
pub const TYPE_69: u16 = 0x45;
pub const TYPE_84: u16 = 0x54;
pub const TYPE_86: u16 = 0x56;
pub const TYPE_HEAL_FORCE_POINTS: u16 = 0x60;
pub const TYPE_HEAL: u16 = 0x27;

/// Type 53 copies its effect as an AC decrease (integer 5, the damage flags: natural AC, the dword
/// 0x4007 pushed) and an arcane spell failure of this many percent (`push 0x1e`).
pub const T53_AC_FLAGS: i32 = 0x4007;
pub const T53_SPELL_FAILURE: i32 = 0x1e;
/// Type 84 (instant only) applies a new type 84 effect as a temporary one of this duration (the
/// float 6.0, `0x40c00000`).
pub const T84_DURATION: u32 = 0x40c0_0000;
/// Force heal's feedback (SendFeedbackMessage's message, data: object 0 = the creature, integer 0
/// = the amount).
pub const FEEDBACK_FORCE_HEAL: u16 = 0xe4;

/// The kind of event the dispels queue to take an effect off (CServerAIMaster::AddEventDeltaTime's
/// kind, the dword at; kind 5, the dword at, applies one).
pub const EVENT_REMOVE_EFFECT: u32 = 0xe;
/// The dispels' die: RollDice(1, 20) (the pushes `push 0x14; push 1`), added to the dispeller's
/// level and set against the level of the effect's creator plus this.
pub const DISPEL_DIE: (u8, u8) = (1, 20);
pub const DISPEL_BASE: i32 = 11;
/// SendServerToPlayerCCMessage's kind for the dispels' message: object 0 the target, integer 0 how
/// many spells (dispel all; dispel best sends 1), then the spell ids.
pub const DISPEL_MESSAGE_KIND: u8 = 0xf;


/// immunities the two ask (poison 2, disease 3) and the feedback each sends to the
/// effect's creator and to the object when it is immune (object 0 = the object's id; the poison's
/// message carries the integers 0, 0, 0x2000 as well).
pub const IMMUNITY_POISON: u8 = 2;
pub const IMMUNITY_DISEASE: u8 = 3;
pub const FEEDBACK_IMMUNE_POISON: u16 = 0x3e;
pub const FEEDBACK_IMMUNE_DISEASE: u16 = 0x7d;
pub const POISON_FEEDBACK_INTEGERS: [i32; 3] = [0, 0, 0x2000];
/// SavingThrowRoll's save numbers and kinds: fortitude (1) of kind 0xc for the poison and of kind 5
/// for the disease, will (3) of kind 0 for the sanctuary.
pub const SAVE_FORTITUDE: u8 = 1;
pub const SAVE_WILL: u8 = 3;
pub const SAVE_KIND_POISON: u8 = 0xc;
pub const SAVE_KIND_DISEASE: u8 = 5;
pub const SAVE_KIND_SANCTUARY: u8 = 0;
/// A poison cast by these spells (7, 0x26) that is saved against shows the Force-resisted visual
/// (effect 105, object 0 the creator) before the effect ends.
pub const POISON_RESISTED_SPELLS: [i32; 2] = [7, 0x26];
/// A failed poison save: BroadcastVoiceChat(0x1c), the effect's float 0 (ticks so far) set to 2.0
/// and the first ApplyPoisonDamage with 1.0 ticks.
pub const VOICE_CHAT_POISONED: u32 = 0x1c;
pub const POISON_TICKS_AFTER_FIRST: u32 = 0x4000_0000;
pub const POISON_FIRST_TICKS: u32 = 0x3f80_0000;
/// The visuals the two show (visualeffects.2da rows): the poison's fresh visual (instant, object 0 the
/// creator) and the disease's copy.
pub const POISON_VISUAL: i32 = 0x3eb;
pub const DISEASE_VISUAL: i32 = 0x33;
/// The sanctuary's bits in a visible-list entry's flags byte (+4, bits 2-3): a failed save is 1, a
/// made one 2; the mask the write clears them with.
pub const SANCTUARY_MASK: u8 = 0xf3;
pub const SANCTUARY_FAILED: u8 = 1;
pub const SANCTUARY_MADE: u8 = 2;
/// The sanctuary's removal walks the creature's effects from the invisibility run (the stats'
/// ) while their type is at most this.
pub const SANCTUARY_LAST_TYPE: u16 = 0x3f;

/// Deaf's AI state mask (-0x11) and arcane spell failure (20%); silence's AI state mask (-9).
pub const AI_DEAF: i32 = -0x11;
pub const DEAF_SPELL_FAILURE: i32 = 0x14;
pub const AI_SILENCED: i32 = -9;
/// The immunities and messages deaf (8, 0x8c), silence (0xb, 0x91) and curse (0x11, 0x8d) ask
/// and send.
pub const IMMUNITY_DEAF: u8 = 8;
pub const FEEDBACK_IMMUNE_DEAF: u16 = 0x8c;
pub const IMMUNITY_SILENCE: u8 = 0xb;
pub const FEEDBACK_IMMUNE_SILENCE: u16 = 0x91;
pub const IMMUNITY_CURSE: u8 = 0x11;
pub const FEEDBACK_IMMUNE_CURSE: u16 = 0x8d;
/// The ability curse queues as an event instead of applying it (CON: the third of six).
pub const CURSE_QUEUED_ABILITY: usize = 2;
/// CServerAIMaster::AddEventDeltaTime's apply-the-effect kind.
pub const EVENT_APPLY_EFFECT: u32 = 5;
/// Force push's distance when the effect's float 3 is 0 (the float at; the compare is
/// with the double 0.0 at ).
pub const PUSH_DEFAULT_DISTANCE: f32 = 5.0;
/// The pushed creature's path (CPathfindInformation : the number of floats in the points
/// block, two points x, y) and its movement state while pushed.
pub const PUSH_PATH_FLOATS: u32 = 4;
pub const PUSH_MOVEMENT_STATE: u32 = 4;
/// The set state the push ends with (a temporary type 8 copy, integer 0).
pub const PUSH_SET_STATE: i32 = 9;
/// The push removal's AI state: asleep's mask for 2.55 s.
pub const PUSH_END_DURATION: u32 = 0x4023_3333;

/// The AI state masks the handlers apply.
pub const AI_STUNNED: i32 = 0xfffffeff_u32 as i32;
pub const AI_HELD: i32 = -3;
pub const AI_PARALYZED: i32 = -15;
pub const AI_ASLEEP: i32 = 0xfffffea1_u32 as i32;

/// Duration types the made effects take: the words at (1, temporary), (2
/// permanent) and (4, innate).
pub const DURATION_TEMPORARY: u16 = 1;
pub const DURATION_PERMANENT: u16 = 2;
pub const DURATION_INNATE: u16 = 4;

/// The knockdown copy's duration: the effect's plus 1.5.
pub const KNOCKDOWN_EXTRA: f64 = 1.5;
/// The facing limit of the knockdown's fall: a creator in front (a dot
/// of the creature's facing and the way to the creator at least this) falls back.
pub const FACING_LIMIT: f64 = 0.707;
/// The knockdown animations (SetAnimation, virtual slot 0x7c): forward 0x2715, backward 0x2717
/// getting up 0x2711; the standing animation ends with.
pub const ANIMATION_FALL_FORWARD: u16 = 0x2715;
pub const ANIMATION_FALL_BACK: u16 = 0x2717;
pub const ANIMATION_GET_UP: u16 = 0x2711;
pub const ANIMATION_STAND: u16 = 10000;
/// The state the knockdown sets (8 with integer 0 = 0xe): also the state that refuses a second
/// knockdown.
pub const STATE_KNOCKED_DOWN: u8 = 0xe;
/// A pause by nobody.
pub const PAUSED_BY_NOBODY: u32 = 0x7f00_0000;
pub const SCRIPT_STATE_END: u8 = 6;

/// The feedback messages (SendFeedbackMessage, data: the target's id as object 0).
pub const FEEDBACK_IMMUNE_HASTE_SLOW: u16 = 0x92;
pub const FEEDBACK_IMMUNE_ENTANGLE: u16 = 0x90;
pub const FEEDBACK_IMMUNE_KNOCKDOWN: u16 = 0x81;

/// The immunities the handlers ask.
pub const IMMUNITY_SLOW: u8 = 9;
pub const IMMUNITY_ENTANGLE: u8 = 10;
pub const IMMUNITY_KNOCKDOWN: u8 = 0x1c;

/// One refusal: (state, integer 1 must be 0, immunity, feats, message).
pub type Refusal = (i32, bool, Option<u8>, &'static [u16], u16);

pub const SET_STATE_REFUSALS: [Refusal; 9] = [
    (6, false, Some(0xd), &[], 0x87),
    (5, true, Some(6), &[100], 0x82),
    (0x12, true, Some(1), &[], 0x84),
    (4, true, Some(0xc), &[99, 100], 0x8a),
    (1, false, Some(0x10), &[], 0x89),
    (0x10, false, Some(0x21), &[], 0xe7),
    (2, false, Some(4), &[200], 0x80),
    (8, true, None, &[0x62, 200], 0xe3),
    (0xe, true, Some(0x1c), &[], 0x81),
];

/// feedback by the immunity column that matched (0x84... 0x89); a column not
/// here sends none.
pub const IMMUNITY_MESSAGES: [(u8, u16); 20] = [
    (1, 0x84),
    (2, 0x85),
    (3, 0x7d),
    (4, 0x80),
    (6, 0x82),
    (7, 0x8b),
    (8, 0x8c),
    (9, 0x92),
    (10, 0x90),
    (0xb, 0x91),
    (0xc, 0x8a),
    (0xd, 0x87),
    (0x10, 0x89),
    (0x11, 0x8d),
    (0x12, 0x88),
    (0x1c, 0x81),
    (0x1d, 0x83),
    (0x1f, 0x7e),
    (0x20, 0x7f),
    (0x21, 0x89),
];
/// gameeffects.2da's immunity columns, read at 1..=34.
pub const IMMUNITY_COLUMNS: i32 = 0x22;

/// : gameeffects.2da's row for an effect (0: none).
pub fn game_effects_row(kind: u16, first: i32) -> i32 {
    match kind {
        8 => match first {
            8 => 0xd,
            7 => 0xf,
            5 => 0x12,
            4 => 0x13,
            3 => 0x15,
            1 => 0x16,
            6 => 0x17,
            2 => 0x18,
            0x13 => 0x19,
            0x12 => 0x1a,
            _ => 0,
        },
        0xb => 4,
        0xe => 5,
        0x11 => 6,
        0x12 => 1,
        0x13 => 0x14,
        0x1b => 9,
        0x1d => 8,
        0x22 => 10,
        0x23 => 2,
        0x25 => 3,
        0x31 => 7,
        0x38 => 0xb,
        0x5d => 0xc,
        0x5e => 0xd,
        0x5f => 0xe,
        0x61 => 0xf,
        99 => 0x10,
        100 => 0x11,
        _ => 0,
    }
}

// --- what the handlers ask of the world --------------------------------------------------------

/// The fields of the creator's current attack (CSWSCombatAttackData) the handlers write:
/// the state the attack caused (a byte), the target resisted it, it debilitated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttackMark {
    State,
    Resisted,
    Debilitated,
}

impl AttackMark {
    /// (offset, width) in CSWSCombatAttackData.
    pub fn layout(self) -> (u16, u8) {
        match self {
            AttackMark::State => (0x145, 1),
            AttackMark::Resisted => (0x150, 4),
            AttackMark::Debilitated => (0x154, 4),
        }
    }
}

/// What the state handlers need besides the effect machinery.
pub trait StateWorld: VisualWorld {
    /// CSWSObject : commandable.
    fn set_commandable(&mut self, o: Self::Object, value: u32);
    /// Creature : the debilitating state (read through `Creatures::held_state`).
    fn set_held_state(&mut self, c: Self::Creature, value: u8);
    fn set_state_flags(&mut self, c: Self::Creature, f390: u32, f394: u32);
    fn ambient_form(&self, c: Self::Creature) -> u8;
    /// Creature : when not 0 a removal doesn't refresh the visible list.
    fn visible_list_frozen(&self, c: Self::Creature) -> u32;
    /// CSWSObject : the orientation.
    fn orientation(&self, c: Self::Creature) -> [f32; 3];
    /// The creature's combat round is there: the current attack's index
    /// else None. Left for an index past the round's attack array (the game writes past it).
    fn round_attack(&self, c: Self::Creature) -> Answer<Option<u8>>;
    /// The combat round's (paused); Left without a round (the game reads through null).
    fn round_paused(&self, c: Self::Creature) -> Answer<u32>;
    /// A field of the attack `index` of the creature's round; Left for an index past the array.
    fn set_attack_mark(&mut self, c: Self::Creature, index: u8, mark: AttackMark, value: u32) -> Answer<()>;
    /// gameeffects.2da: C2DA::GetINTEntry(row, column index) as the
    /// handler's local holds it after (0 for a cell not found). Left without the table.
    fn game_effects_int(&self, row: i32, column: i32) -> Answer<i32>;
    fn effect_linked(&self, e: Self::Effect, i: usize) -> Option<Self::Effect>;
    /// SendFeedbackMessage(message, a CSWCCMessageData with object 0 = `about`) to a creature.
    fn send_feedback_about(&mut self, c: Self::Creature, message: u16, about: u32) -> Answer<()>;
    /// CSWSObject::ClearAllActions(flag) on the creature.
    fn clear_all_actions(&mut self, c: Self::Creature, flag: u32) -> Answer<()>;
    /// CSWSCombatRound::RemoveAllActions on the creature's round.
    fn round_remove_all_actions(&mut self, c: Self::Creature) -> Answer<()>;
    /// on the creature's round.
    fn round_set_paused(&mut self, c: Self::Creature, paused: u32, by: u32) -> Answer<()>;
    /// CSWSCombatRound::SetPauseTimer(ms, fixed) on the creature's round.
    fn round_set_pause_timer(&mut self, c: Self::Creature, ms: u32, fixed: u32) -> Answer<()>;
    /// CSWSCreature::SetAmbientAnimationState(state).
    fn set_ambient_animation_state(&mut self, c: Self::Creature, state: u8) -> Answer<()>;
    /// : the script run.
    fn run_creature_script(&mut self, c: Self::Creature, slot: u8) -> Answer<()>;
    fn refresh_visible_list(&mut self, c: Self::Creature) -> Answer<()>;

    // Force push (60). The defaults leave the handler to the game (Left).

    /// CSWSObject of an object (its position).
    fn pusher_position(&self, _o: Self::Object) -> Answer<[f32; 3]> {
        Err(Left)
    }
    /// The creature's CPathfindInformation: its radius (+4) and height, the
    /// walker TestDirectLine is asked with. Left without one (the game reads through null).
    fn push_walker(&self, _c: Self::Creature) -> Answer<(f32, f32)> {
        Err(Left)
    }
    /// Whether the creature has a CPathfindInformation for the path to go in: the
    /// handler reads it (after SetOrientation) on every push, the walkmesh test or not. Left
    /// without one (the game reads through null), so a plan never turns a creature it can't push.
    fn push_has_path(&self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// CServerExoApp::TestDirectLine(the creature's id, its area's walkmesh, from, to
    /// &radius, height, 1, &hit): the answer (1 clear, 0 no line, else blocked) and
    /// the hit report's point (+4; read only when blocked).
    fn push_direct_line(&self, _c: Self::Creature, _from: [f32; 3], _to: [f32; 3], _radius: f32, _height: f32) -> Answer<(i32, [f32; 3])> {
        Err(Left)
    }
    /// CSWSObject::SetOrientation(&facing) on the creature.
    fn push_set_orientation(&mut self, _c: Self::Creature, _facing: [f32; 3]) -> Answer<()> {
        Err(Left)
    }
    fn set_push_path(&mut self, _c: Self::Creature, _points: [f32; 4]) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::WalkUpdateLocation_QuickWalk(restart).
    fn push_quick_walk(&mut self, _c: Self::Creature, _restart: u32) -> Answer<u32> {
        Err(Left)
    }
    /// CSWSCreature::SetLockOrientationToObject(target, flag).
    fn push_lock_orientation(&mut self, _c: Self::Creature, _target: u32, _flag: u32) -> Answer<()> {
        Err(Left)
    }

    // Round 8: modify attacks (44), disguise (62) and the dispels (51, 52). The defaults leave
    // the handler to the game (Left).

    /// The creature's combat round : more extra attacks. Left without a
    /// round (the game reads through null).
    fn round_more_extra_attacks(&self, _c: Self::Creature) -> Answer<i32> {
        Err(Left)
    }
    fn set_round_more_extra_attacks(&mut self, _c: Self::Creature, _value: i32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSObject : IsDestroyable (the disguise's removal skips a dead creature that is).
    fn object_destroyable(&self, _o: Self::Object) -> Answer<u32> {
        Err(Left)
    }
    /// Whether the world can swap an appearance at all (asked by the plan, before any step).
    fn disguise_ready(&self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    fn set_disguise(&mut self, _c: Self::Creature, _appearance: i32, _loading: u32) -> Answer<u32> {
        Err(Left)
    }
    fn remove_disguise(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// rand's seed written for good (the dispels' rolls). The default is `set_rand_seed`; a
    /// world that only records that call for a shadow comparison writes the seed here itself.
    fn write_rand_seed(&mut self, seed: u32) {
        self.may_write_rand_seed();
        self.set_rand_seed(seed);
    }
    /// SendServerToPlayerCCMessage(the client of `of`, 0xf, {object 0 = about, integers}, 0):
    /// nothing when `of` has no client (GetClientObjectByObjectId answers 0).
    fn send_dispel_message(&mut self, _of: u32, _about: u32, _integers: &[i32]) -> Answer<()> {
        Err(Left)
    }

    // Round 9: poison (35), disease (5) and sanctuary (63). The defaults leave the handler to
    // the game (Left).

    /// SendFeedbackMessage(message, a CSWCCMessageData with object 0 = `about` and integers 0..)
    /// to a creature (the poison's refusal).
    fn send_feedback_ints(&mut self, _c: Self::Creature, _message: u16, _about: u32, _integers: &[i32]) -> Answer<()> {
        Err(Left)
    }
    /// : the
    /// poison's name as floaty text to the players of its faction within 30 m in its area.
    fn broadcast_floaty(&mut self, _c: Self::Creature, _name: i32) -> Answer<()> {
        Err(Left)
    }
    fn broadcast_voice_chat(&mut self, _c: Self::Creature, _which: u32) -> Answer<()> {
        Err(Left)
    }
    /// The module's minutes per hour, which the disease's incubation counts in.
    fn module_minutes_per_hour(&self) -> Answer<u8> {
        Err(Left)
    }
    /// The object ids of the object's area, in the area's order
    /// None: the object has no area.
    fn area_objects(&self, _o: Self::Object) -> Answer<Option<Vec<u32>>> {
        Err(Left)
    }
    /// The flags byte (+4) of the creature's visible-list entry for `id` (CSWSCreature::
    /// GetVisibleListElement); None: no entry.
    fn visible_flags(&self, _c: Self::Creature, _id: u32) -> Answer<Option<u8>> {
        Err(Left)
    }
    /// The entry's flags byte written.
    fn set_visible_flags(&mut self, _c: Self::Creature, _id: u32, _flags: u8) -> Answer<()> {
        Err(Left)
    }
    fn remove_from_visible_list(&mut self, _c: Self::Creature, _id: u32) -> Answer<()> {
        Err(Left)
    }
    fn lose_sight_of(&mut self, _caster: Self::Creature, _target: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// The module's list (the creatures under sanctuary): whether `id` is in it
    /// (CExoArrayList::Count(id)!= 0), AddUnique (Count 0, then Add) and remove (the first
    /// entry equal to `id`).
    fn sanctuary_listed(&self, _id: u32) -> Answer<bool> {
        Err(Left)
    }
    fn sanctuary_add(&mut self, _id: u32) -> Answer<()> {
        Err(Left)
    }
    fn sanctuary_remove(&mut self, _id: u32) -> Answer<()> {
        Err(Left)
    }

    // Round 11 (effect_rest.rs). The defaults leave the handler to the game (Left).

    /// CServerExoApp::GetActivePauseState.
    fn active_pause_state(&self) -> Answer<u8> {
        Err(Left)
    }
    /// CServerExoApp::GetActiveTimer(the object's id), then GetWorldTime: (day, time).
    fn active_time(&self, _o: Self::Object) -> Answer<(u32, u32)> {
        Err(Left)
    }
    fn set_force_resistance(&mut self, _s: Self::Stats, _decrease: bool, _value: u8) -> Answer<()> {
        Err(Left)
    }
    /// A class slot's drained levels written ( store; the
    /// caller has checked the slot).
    fn set_slot_drained(&mut self, _s: Self::Stats, _slot: u8, _value: u8) -> Answer<()> {
        Err(Left)
    }
    /// A game function round 11 calls (effect_rest.rs `RestCall`).
    fn rest_call(&mut self, _call: crate::effect_rest::RestCall<Self::Creature>) -> Answer<()> {
        Err(Left)
    }

    // Round 12 (effect_last.rs). The defaults leave the handler to the game (Left).

    /// CSWSObject : IsRaiseable.
    fn object_raiseable(&self, _o: Self::Object) -> Answer<u32> {
        Err(Left)
    }
    /// The creature's virtual GetMaxHitPoints(1) (slot 0x98).
    fn max_hit_points(&self, _c: Self::Creature) -> Answer<i16> {
        Err(Left)
    }
    /// CServerExoApp::GetFactionOfObject(id): None where it writes nothing to its out.
    fn faction_of_object(&self, _id: u32) -> Answer<Option<i32>> {
        Err(Left)
    }
    /// CServerExoApp::GetFactionManager != 0.
    fn faction_manager_present(&self) -> Answer<bool> {
        Err(Left)
    }
    /// CFactionManager::GetIsNPCFaction(faction).
    fn is_npc_faction(&self, _faction: i32) -> Answer<bool> {
        Err(Left)
    }
    /// A game function round 12 calls on the handler's object (effect_last.rs `LastCall`).
    fn last_call(&mut self, _o: Self::Object, _call: crate::effect_last::LastCall<Self::Creature>) -> Answer<()> {
        Err(Left)
    }
    /// appearance.2da's BLOODCOLR for the creature's appearance through
    /// C2DA::GetCExoStringEntry: the text when the cell is found.
    fn blood_colour(&self, _c: Self::Creature) -> Answer<Option<Vec<u8>>> {
        Err(Left)
    }
    /// CGameEffect::CopyEffect(from, 0) into `to`.
    fn copy_effect_into(&mut self, _to: Self::Effect, _from: Self::Effect) -> Answer<()> {
        Err(Left)
    }
    /// RemoveEffect(e) then ApplyEffect(e, 0, 0) on the same pointer (true seeing's removal: the
    /// game applies the effect RemoveEffect freed).
    fn reapply_freed(&mut self, _o: Self::Object, _e: Self::Effect) -> Answer<()> {
        Err(Left)
    }
    /// A field round 12 writes (effect_last.rs `LastField`).
    fn set_last_field(&mut self, _o: Self::Object, _field: crate::effect_last::LastField, _value: u32) -> Answer<()> {
        Err(Left)
    }

    // Round 13 (effect_spawn.rs). The defaults leave the handler to the game (Left).

    /// CServerExoApp::GetAreaByGameObjectID(id) != 0.
    fn area_exists(&self, _id: u32) -> Answer<bool> {
        Err(Left)
    }
    /// CSWSObject : the id of the object's area.
    fn object_area_id(&self, _o: Self::Object) -> Answer<u32> {
        Err(Left)
    }
    /// CSWSArea::ComputeSafeLocation(&point, range, the creature's CPathfindInformation, straight,
    /// &out) on the area with that id: Some(out) when it answers 1 (it writes the point to out first
    /// and leaves it there when it finds none).
    fn safe_location(&self, _area: u32, _point: [f32; 3], _range: f32, _walker: Self::Creature, _straight: u32) -> Answer<Option<[f32; 3]>> {
        Err(Left)
    }
    /// CSWSArea::ComputeHeight(&point, flag, 0, 0) on the area with that id (the answer in st0, a
    /// float).
    fn area_height(&self, _area: u32, _point: [f32; 3], _flag: u32) -> Answer<f32> {
        Err(Left)
    }
    /// CServerExoApp::TestSafeLocation(id, &point) != 0.
    fn test_safe_location(&self, _id: u32, _point: [f32; 3]) -> Answer<bool> {
        Err(Left)
    }
    /// CSWSCreature::DesiredAttackRange(target, choreographed).
    fn desired_attack_range(&self, _c: Self::Creature, _target: u32, _choreographed: u32) -> Answer<f32> {
        Err(Left)
    }
    /// The creature's combat round (the choreography's master flag); Left without a round.
    fn round_master_flag(&self, _c: Self::Creature) -> Answer<u32> {
        Err(Left)
    }
    /// CSWInventory::GetItemInSlot(slot) on the creature's inventory: the item's id.
    fn slot_item_id(&self, _c: Self::Creature, _slot: u32) -> Answer<Option<u32>> {
        Err(Left)
    }
    fn item_drop_flags(&self, _item: u32) -> Answer<(bool, u32)> {
        Err(Left)
    }
    /// CSWSCreature (type 87 does nothing while it is 0).
    fn disarmable(&self, _c: Self::Creature) -> Answer<u32> {
        Err(Left)
    }
    /// The client party's size at which type 89 makes no creature (the immediate at : 3, or
    /// what legacy-hook's party_slots patched in).
    fn party_limit(&self) -> Answer<i32> {
        Err(Left)
    }
    /// CGameEffect::CopyStringFromList(i): the text (None for a null string).
    fn effect_string(&self, _e: Self::Effect, _i: usize) -> Answer<Option<Vec<u8>>> {
        Err(Left)
    }
    /// A game function round 13 calls (effect_spawn.rs `SpawnCall`), with the handler's object and
    /// effect (a spawn that keeps its creature sets the effect's object 1 to it).
    fn spawn_call(&mut self, _o: Self::Object, _e: Option<Self::Effect>, _call: crate::effect_spawn::SpawnCall) -> Answer<()> {
        Err(Left)
    }
    /// CServerAIMaster::AddEventDeltaTime(0, delay, caller, target, kind, effect).
    fn queue_effect_event_after(&mut self, _delay_ms: u32, _caller: u32, _target: u32, _kind: u32, _e: Self::Effect) -> Answer<()> {
        Err(Left)
    }
}

// --- the plans ------------------------------------------------------------------------------------

/// A copy of the applied effect (the copy constructor: its id, subtype, duration, expiry; as many
/// integers, zeroed), changed so and applied with ApplyEffect(copy, loading, 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    pub kind: u16,
    pub ints: Vec<(usize, i32)>,
    /// set to these bits (the knockdown's duration + 1.5).
    pub duration: Option<u32>,
    /// The duration type (subtype bits 0-2) set.
    pub duration_type: Option<u16>,
    /// SetExpiryTime(day, time) (type 9's state 4).
    pub expiry: Option<[u32; 2]>,
}

impl Copied {
    pub fn of(kind: u16, ints: &[(usize, i32)]) -> Copied {
        Copied { kind, ints: ints.to_vec(), duration: None, duration_type: None, expiry: None }
    }
}

/// A new CGameEffect(1) (an id from the counter, 8 integers), set up and applied: SetCreator
/// first where there is one, the duration type, the magical kind bits, the duration, = 0
/// (unless `keep_with_id`), the type, the spell, integer 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub kind: u16,
    pub creator: Option<u32>,
    pub duration_type: u16,
    pub magical: bool,
    pub spell: Option<i32>,
    pub int0: Option<i32>,
    /// set to these bits (the push removal's 2.55 s).
    pub duration: Option<u32>,
    /// left at the constructor's 1 (the push removal doesn't clear it).
    pub keep_with_id: bool,
}

/// One thing a handler does, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step<C> {
    Copy { copy: Copied, loading: u32 },
    New { made: Made, loading: u32 },
    RemoveById(u64),
    Feedback { to: C, message: u16, about: u32 },
    Commandable(u32),
    Held(u8),
    StateFlags(u32, u32),
    Field(CreatureEffectField, u32),
    /// The creator's current attack (index) marked.
    Mark { attacker: C, index: u8, mark: AttackMark, value: u32 },
    ClearAllActions,
    RoundRemoveAllActions,
    RoundPaused { paused: u32, by: u32 },
    RoundPauseTimer { ms: u32, fixed: u32 },
    Animation(u16),
    /// (`reset_ambient`), worked out when it runs.
    ResetAmbient,
    Script(u8),
    RefreshVisibleList,
    /// A copy queued as an event: CServerAIMaster::AddEventDeltaTime(0, 0, creator, the
    /// object's id, 5, copy) (curse's CON decrease).
    QueueCopy { copy: Copied, creator: u32 },
    /// CSWSObject::SetOrientation(facing) (force push): the floats' bits.
    Orientation([u32; 3]),
    /// The push's path (`StateWorld::set_push_path`): the creature's x, y and the target's (the
    /// floats' bits).
    PushPath([u32; 4]),
    /// WalkUpdateLocation_QuickWalk(restart).
    QuickWalk(u32),
    /// SetLockOrientationToObject(target, flag).
    LockOrientation { target: u32, flag: u32 },
    /// The creature's round set (modify attacks).
    RoundMoreExtra(i32),
    /// SetInteger(`integer`, value) on the effect at `index` of the object's list (the older
    /// disguise).
    SetListed { index: usize, integer: usize, value: i32 },
    /// SetDisguise(appearance, effect, loading, 0).
    SetDisguise { appearance: i32, loading: u32 },
    /// RemoveDisguise(effect).
    RemoveDisguise,
    /// The disguise's removal marks its own effect used up: integer 1 = 1, duration type
    /// temporary, duration 0.0.
    EndOwnEffect,
    /// AddEventDeltaTime(0, 0, creator, the object's id, 0xe, the effect at `index` of the
    /// object's list): the dispel's removal.
    Dispel { index: usize, creator: u32 },
    /// A dispel message to the client of `of`, about `about`.
    DispelMessage { of: u32, about: u32, integers: Vec<i32> },
    /// rand's seed after the dispel's roll(s).
    Seed(u32),
    /// Round 9. SetInteger(index, value) on the handler's own effect.
    OwnInt(usize, i32),
    /// SetFloat(index, bits) on the handler's own effect.
    OwnFloat(usize, u32),
    /// The handler's own effect's duration type (subtype bits 0-2) and, when given, its duration
    OwnDuration { duration_type: u16, duration: Option<u32> },
    /// AddEventDeltaTime(0, 0, creator, the object's id, 0xe, the handler's own effect).
    RemoveOwn { creator: u32 },
    /// A new CGameEffect(1) of this type (the id from the counter, "made with an id" left), the
    /// duration type replaced when given, the integers set in this order and object 0, applied.
    NewBare { kind: u16, duration_type: Option<u16>, ints: Vec<(usize, i32)>, object0: Option<u32>, loading: u32 },
    /// SendFeedbackMessage(message, {object 0 = about, integers}) to `to`.
    FeedbackInts { to: C, message: u16, about: u32, integers: Vec<i32> },
    /// : the poison's name to the creature's faction.
    FloatyBroadcast { name: i32 },
    /// BroadcastVoiceChat(which).
    VoiceChat(u32),
    /// DisplayFloatyDataToSelf(0) on the creature.
    FloatySelf,
    /// CSWSCreature::ApplyPoisonDamage(row, the handler's effect, loading, ticks) with the
    /// ticks' bits (tsl-rules' `payloads::apply_poison_damage`).
    PoisonDamage { row: i32, loading: u32, ticks: u32 },
    /// The creature's : the id of the poisoning effect.
    PoisonEffect(u64),
    /// SavingThrowRoll(`who`, save, dc, kind, versus, 1, 0, 0) and what follows: `made` then,
    /// when `made_ret` is Some, the handler ends with that answer; `failed` then the steps after
    /// this one. The shadow decides by the game's calls which way the game's roll went.
    Save { who: C, save: u8, dc: u16, kind: u8, versus: u32, made: Vec<Step<C>>, made_ret: Option<u32>, failed: Vec<Step<C>> },
    /// The visible-list entry of `owner` for `id`: flags & 0xf3 | bits << 2 (the sanctuary's
    /// state: 1 failed, 2 made, 0 cleared).
    VisibleBits { owner: C, id: u32, bits: u8 },
    /// on the caster with the target.
    LoseSight { caster: C, target: C },
    /// owner.RemoveFromVisibleList(id).
    VisibleRemove { owner: C, id: u32 },
    /// The module's list: AddUnique(id) / remove the first `id` when it has any.
    SanctuaryAdd(u32),
    SanctuaryRemove(u32),
    /// Round 10. The stats' current Force points set (the word).
    ForcePoints(i16),
    /// Round 11 (effect_rest.rs). A game function called at its address (the runtime) or recorded for
    /// the simulation (tsl-world).
    Rest(crate::effect_rest::RestCall<C>),
    ForceResistance { decrease: bool, value: u8 },
    /// on the creature's stats: the slot's drained levels, written only
    /// for a slot the creature has.
    Drained { slot: u8, value: u8 },
    /// SetExpiryTime(day, time) on the effect at `index` of the object's list.
    ListedExpiry { index: usize, expiry: [u32; 2] },
    /// A new effect as `made` says with its float 0 set, applied to the object.
    NewWithFloat { made: Made, float0: u32, loading: u32 },
    /// Round 12 (effect_last.rs).
    Last(crate::effect_last::LastStep<C>),
    /// Round 13 (effect_spawn.rs).
    Spawn(crate::effect_spawn::SpawnStep<C>),
}

/// A handler's plan: its answer and what it does to the object (and its creature).
#[derive(Clone, Debug)]
pub struct Plan<O, C> {
    pub ret: u32,
    pub object: Option<O>,
    pub creature: Option<C>,
    pub steps: Vec<Step<C>>,
}

impl<O, C> Plan<O, C> {
    fn done(ret: u32) -> Plan<O, C> {
        Plan { ret, object: None, creature: None, steps: Vec::new() }
    }

    /// The effects the plan applies or removes (its ApplyEffect and RemoveEffectById calls).
    pub fn effect_calls(&self) -> usize {
        self.steps
            .iter()
            .filter(|s| matches!(s, Step::Copy { .. } | Step::New { .. } | Step::RemoveById(_) | Step::QueueCopy { .. } | Step::NewBare { .. } | Step::NewWithFloat { .. } | Step::Last(crate::effect_last::LastStep::New(_)) | Step::Spawn(crate::effect_spawn::SpawnStep::QueueCopy { .. } | crate::effect_spawn::SpawnStep::CopyOn { .. })))
            .count()
    }
}

impl<O: Clone, C: Clone> Plan<O, C> {
    /// The plan with each `Step::Save` taken the way `outcomes` say (true: made; in the order
    /// the saves come; one missing is failed): the branch's steps in its place, and the plan
    /// ended where a made save ends the handler (with that answer).
    pub fn resolved(&self, outcomes: &[bool]) -> Plan<O, C> {
        fn walk<C: Clone>(steps: &[Step<C>], outcomes: &mut std::slice::Iter<bool>, out: &mut Vec<Step<C>>) -> Option<u32> {
            for step in steps {
                if let Step::Save { made, made_ret, failed, .. } = step {
                    if outcomes.next().copied().unwrap_or(false) {
                        if let Some(r) = walk(made, outcomes, out) {
                            return Some(r);
                        }
                        if made_ret.is_some() {
                            return *made_ret;
                        }
                    } else if let Some(r) = walk(failed, outcomes, out) {
                        return Some(r);
                    }
                } else {
                    out.push(step.clone());
                }
            }
            None
        }
        let mut steps = Vec::new();
        let ret = walk(&self.steps, &mut outcomes.iter(), &mut steps).unwrap_or(self.ret);
        Plan { ret, object: self.object.clone(), creature: self.creature.clone(), steps }
    }

    /// How many saving throws the plan asks (those inside a branch included).
    pub fn saves(&self) -> usize {
        fn count<C>(steps: &[Step<C>]) -> usize {
            steps.iter().map(|s| if let Step::Save { made, failed, .. } = s { 1 + count(made) + count(failed) } else { 0 }).sum()
        }
        count(&self.steps)
    }
}

/// "Any race" is what the copies put in their race
/// integer.
///
/// The integers the copies set must be within the effect's (the game writes past them into its
/// heap otherwise).
fn integers_present<W: StateWorld + ?Sized, C>(w: &W, e: W::Effect, steps: &[Step<C>]) -> Answer<()> {
    let top = steps
        .iter()
        .filter_map(|s| match s {
            Step::Copy { copy, .. } | Step::QueueCopy { copy, .. } => copy.ints.iter().map(|i| i.0).max(),
            _ => None,
        })
        .max();
    if let Some(top) = top {
        w.effect_integer(e, top)?;
    }
    Ok(())
}

/// The refusal every immunity check sends: feedback with the target's id to the effect's creator
/// (a creature; a copy of the message) and to the target, and the attack mark where noted.
fn refusal<C: Copy>(steps: &mut Vec<Step<C>>, target: C, target_id: u32, creator: Option<C>, message: u16, mark: Option<(C, u8)>) {
    if let Some(maker) = creator {
        steps.push(Step::Feedback { to: maker, message, about: target_id });
        if let Some((attacker, index)) = mark {
            steps.push(Step::Mark { attacker, index, mark: AttackMark::Resisted, value: 1 });
        }
    }
    steps.push(Step::Feedback { to: target, message, about: target_id });
}

/// Whether the creature can't fall or get up now: GetDead (slot 0x94), or a party member
/// at 0 hit points or below (GetCurrentHitPoints(0), slot 0x9c).
fn down<W: StateWorld + ?Sized>(w: &W, c: W::Creature) -> Answer<bool> {
    if w.dead(c)? {
        return Ok(true);
    }
    Ok(w.party_member(c) != 0 && w.current_hit_points(c)? < 1)
}

/// on a creature's stats: whether an immunity covers the effect (by its row
/// of gameeffects.2da: a column set and the creature immune to that column's immunity, for any
/// attacker), and the message it sends (None: none for that column); not covered, its linked
/// effects are asked in turn. Links (40) and visuals (30) aren't asked themselves.
pub fn link_immunity<W: StateWorld + ?Sized>(w: &W, s: W::Stats, e: W::Effect, depth: u32) -> Answer<Option<(W::Effect, Option<u16>)>> {
    if depth > crate::game_effect::MAX_DEPTH {
        return Err(Left);
    }
    let kind = w.effect_type(e);
    if kind != TYPE_LINK && kind != TYPE_VISUAL {
        let row = game_effects_row(kind, w.effect_integer(e, 0)?);
        if row != 0 {
            for column in 0..IMMUNITY_COLUMNS {
                if w.game_effects_int(row, column + 1)? != 0 && crate::stats::effect_immunity(w, s, column as u8, None)? {
                    let message = IMMUNITY_MESSAGES.iter().find(|m| m.0 as i32 == column).map(|m| m.1);
                    return Ok(Some((e, message)));
                }
            }
        }
    }
    for i in 0..2 {
        if let Some(link) = w.effect_linked(e, i)
            && let Some(found) = link_immunity(w, s, link, depth + 1)?
        {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// The creator's current attack: the creature by the effect's creator id, its round's current
/// attack index (None: no creature or no round).
fn creator_attack<W: StateWorld + ?Sized>(w: &W, creator: Option<W::Creature>) -> Answer<Option<(W::Creature, u8)>> {
    let Some(maker) = creator else { return Ok(None) };
    Ok(w.round_attack(maker)?.map(|index| (maker, index)))
}

pub fn plan_set_state<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let stats = w.creature_stats(c);
    let Some(e) = e else { return Ok(Plan::done(0)) };
    let mut steps = Vec::new();
    let int1 = w.effect_integer(e, 1)?;
    if int1 == 0
        && let Some(s) = stats
        && let Some((which, message)) = link_immunity(w, s, e, 0)?
    {
        if let Some(message) = message {
            let creator = w.creature_by_id(w.effect_creator(which))?;
            refusal(&mut steps, c, w.object_id(o), creator, message, None);
        }
        return Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps });
    }
    let creator = w.creature_by_id(w.effect_creator(e))?;
    let state = w.effect_integer(e, 0)?;
    let attack = creator_attack(w, creator)?;
    if let Some((attacker, index)) = attack {
        steps.push(Step::Mark { attacker, index, mark: AttackMark::State, value: state as u8 as u32 });
    }
    if let Some(&(_, needs_zero, immunity, feats, message)) = SET_STATE_REFUSALS.iter().find(|r| r.0 == state)
        && (!needs_zero || int1 == 0)
    {
        let s = stats.need()?;
        let mut refused = match immunity {
            Some(i) => crate::stats::effect_immunity(w, s, i, creator)?,
            None => false,
        };
        for &feat in feats {
            refused = refused || crate::stats::has_feat(w, s, feat);
        }
        if refused {
            refusal(&mut steps, c, w.object_id(o), creator, message, attack);
            return Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps });
        }
    }
    steps.push(Step::Copy { copy: Copied::of(TYPE_AI_STATE, &[(0, AI_STUNNED)]), loading });
    if (w.held_state(c) as i32) < state {
        steps.push(Step::Held(state as u8));
        // The walk moves on after a removal too, so the effect after a removed one (which the
        // removal moved down) is skipped.
        let mut effects = w.object_effects(o)?;
        let mut i = 0;
        while i < effects.len() && w.effect_type(effects[i]) < 10 {
            if w.effect_type(effects[i]) == TYPE_STATE {
                let id = w.effect_id(effects[i]);
                steps.push(Step::RemoveById(id));
                effects.retain(|&x| w.effect_id(x) != id);
            }
            i += 1;
        }
        let made = Made { kind: TYPE_STATE, creator: Some(w.effect_creator(e)), duration_type: DURATION_INNATE, magical: false, spell: Some(w.effect_spell(e)), int0: Some(state), duration: None, keep_with_id: false };
        steps.push(Step::New { made, loading });
    }
    integers_present(w, e, &steps)?;
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

/// type 8's removal: commandable again, the state byte 0; the strongest other
/// set-state effect (by integer 0, above 0) becomes the state: the type 9 effects are removed
/// (by id) and a new permanent type 9 effect of its creator with that state applied, the
/// creature not commandable. Taken off (1).
pub fn plan_set_state_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let mut steps = vec![Step::Commandable(1), Step::Held(0)];
    let mut effects = w.object_effects(o)?;
    if !effects.is_empty() {
        let (mut best, mut creator) = (0i32, crate::game_effect::INVALID);
        let mut i = 0;
        while i < effects.len() && w.effect_type(effects[i]) < 9 {
            let x = effects[i];
            if w.effect_type(x) == TYPE_SET_STATE && Some(x) != e && w.effect_integer(x, 0)? > best {
                best = w.effect_integer(x, 0)?;
                creator = w.effect_creator(x);
            }
            i += 1;
        }
        // The type 9 effects from there, removed by id (the walk doesn't move on after one).
        while i < effects.len() && w.effect_type(effects[i]) < 10 {
            if w.effect_type(effects[i]) == TYPE_STATE {
                let id = w.effect_id(effects[i]);
                steps.push(Step::RemoveById(id));
                effects.retain(|&x| w.effect_id(x) != id);
            } else {
                i += 1;
            }
        }
        if best != 0 {
            steps.push(Step::Held(best as u8));
            steps.push(Step::Commandable(0));
            let made = Made { kind: TYPE_STATE, creator: Some(creator), duration_type: DURATION_PERMANENT, magical: false, spell: None, int0: Some(best), duration: None, keep_with_id: false };
            steps.push(Step::New { made, loading: 0 });
        }
    }
    Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps })
}

pub fn plan_state<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let c = w.object_creature(o)?;
    let e = e.need()?;
    let mut steps = Vec::new();
    let Some(c) = c else {
        // The game's tail then marks the creator's attack with an unset state and reads the
        // creature's id through null: fine only without a creator creature.
        if w.creature_by_id(w.effect_creator(e))?.is_some() {
            return Err(Left);
        }
        return Ok(Plan::done(0));
    };
    let state = w.effect_integer(e, 0)?;
    steps.push(Step::StateFlags(0, 1));
    if state != 9 {
        // RemoveAllActions reads the round without a check.
        w.round_attack(c)?.need()?;
        steps.push(Step::Commandable(1));
        steps.push(Step::ClearAllActions);
        steps.push(Step::RoundRemoveAllActions);
        steps.push(Step::Commandable(0));
    }
    let ai = |value: i32| Step::Copy { copy: Copied::of(TYPE_AI_STATE, &[(0, value)]), loading };
    let saves = |w: &W| -> Answer<Step<W::Creature>> { Ok(Step::Copy { copy: Copied::of(TYPE_SAVE_DECREASE, &[(0, 2), (1, 0), (3, w.race_count()? as i32)]), loading }) };
    match state {
        2 => steps.push(saves(w)?),
        3 => {
            steps.push(Step::Copy { copy: Copied::of(TYPE_VISUAL, &[(0, 0x3ef)]), loading });
            steps.push(saves(w)?);
            steps.push(ai(AI_HELD));
            steps.push(Step::ResetAmbient);
        }
        4 | 0x12 | 0x13 => {
            let expiry = Some(w.effect_expiry(e));
            steps.push(Step::Copy { copy: Copied { expiry, ..Copied::of(TYPE_AI_STATE, &[(0, AI_HELD)]) }, loading });
            steps.push(Step::Copy { copy: Copied { expiry, ..Copied::of(TYPE_VISUAL, &[(0, 0x7d2)]) }, loading });
            steps.push(Step::ResetAmbient);
        }
        5 => {
            steps.push(ai(AI_PARALYZED));
            steps.push(Step::ResetAmbient);
        }
        6 => {
            steps.push(ai(AI_ASLEEP));
            steps.push(Step::ResetAmbient);
        }
        7..=10 | 0xe | 0xf | 0x11 => {
            steps.push(ai(AI_HELD));
            steps.push(Step::ResetAmbient);
        }
        _ => {}
    }
    if state == 9
        && let Some(maker) = w.creature_by_id(w.effect_creator(e))?
    {
        // No null check of the creator's round here.
        let index = w.round_attack(maker)?.need()?;
        steps.push(Step::Mark { attacker: maker, index, mark: AttackMark::Debilitated, value: 1 });
        steps.push(Step::Mark { attacker: maker, index, mark: AttackMark::State, value: 9 });
    }
    integers_present(w, e, &steps)?;
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

pub fn plan_state_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let c = w.object_creature(o)?;
    let (Some(c), Some(e)) = (c, e) else { return Ok(Plan::done(1)) };
    let mut steps = Vec::new();
    match w.effect_integer(e, 0)? {
        1 | 3..=10 | 0xe..=0x13 => {
            steps.push(Step::Script(SCRIPT_STATE_END));
            steps.push(Step::ResetAmbient);
        }
        0xc | 0xd => steps.push(Step::ResetAmbient),
        _ => {}
    }
    if w.visible_list_frozen(c) == 0 {
        steps.push(Step::RefreshVisibleList);
    }
    Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps })
}

/// type 18 (entangle): immunity 10 against the creator: 0x90 to both, not kept; a
/// plot creature: not kept; else the actions cleared and three copies applied: an attack decrease
/// (2, 0, any race), an ability decrease (DEX by 4) and an AI state (-3). Kept (0).
pub fn plan_entangle<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let e = e.need()?;
    let creator = w.creature_by_id(w.effect_creator(e))?;
    let s = w.creature_stats(c).need()?;
    let mut steps = Vec::new();
    if crate::stats::effect_immunity(w, s, IMMUNITY_ENTANGLE, creator)? {
        refusal(&mut steps, c, w.object_id(o), creator, FEEDBACK_IMMUNE_ENTANGLE, None);
        return Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps });
    }
    if w.object_plot(w.object_of(c)) != 0 {
        return Ok(Plan::done(1));
    }
    steps.push(Step::ClearAllActions);
    steps.push(Step::Copy { copy: Copied::of(TYPE_ATTACK_DECREASE, &[(0, 2), (1, 0), (2, w.race_count()? as i32)]), loading });
    steps.push(Step::Copy { copy: Copied::of(TYPE_ABILITY_DECREASE, &[(0, 1), (1, 4)]), loading });
    steps.push(Step::Copy { copy: Copied::of(TYPE_AI_STATE, &[(0, AI_HELD)]), loading });
    integers_present(w, e, &steps)?;
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

/// type 18's removal: the visible list refreshed on a creature.
/// Taken off (1).
pub fn plan_entangle_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>) -> Answer<Plan<W::Object, W::Creature>> {
    let Some(o) = o else { return Ok(Plan::done(1)) };
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let steps = if w.visible_list_frozen(c) == 0 { vec![Step::RefreshVisibleList] } else { Vec::new() };
    Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps })
}

/// a - b, each difference rounded to a float (fld; fsubr; fstp dword).
pub fn difference(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (a[i] as f64 - b[i] as f64) as f32)
}

/// normalize over vector_magnitude: the sum of squares z² + (y² + x²) at
/// double precision stored as a float, its root as a float; below 1e-9 (the double at
/// ) the vector (1, 0, 0), else each component times the reciprocal (a float).
pub fn normalize(v: [f32; 3]) -> [f32; 3] {
    let [x, y, z] = v.map(|c| c as f64);
    let squares = (z * z + (y * y + x * x)) as f32;
    let m = (squares as f64).sqrt() as f32;
    if (m as f64) < 1e-9 {
        return [1.0, 0.0, 0.0];
    }
    let inverse = (1.0 / m as f64) as f32;
    v.map(|c| (inverse as f64 * c as f64) as f32)
}

/// The knockdown's fall: the way from the creature to the creator and the creature's facing,
/// both normalized; their dot product (z·z + (y·y + x·x) at double precision, stored as a float)
/// below 0.707 or unordered (`test ah, 1`): forward, else back.
pub fn fall_animation(position: [f32; 3], orientation: [f32; 3], creator: [f32; 3]) -> u16 {
    let way = normalize(difference(creator, position));
    let facing = normalize(orientation);
    let p: [f64; 3] = std::array::from_fn(|i| way[i] as f64 * facing[i] as f64);
    let dot = (p[2] + (p[1] + p[0])) as f32;
    if (dot as f64) < FACING_LIMIT || dot.is_nan() { ANIMATION_FALL_FORWARD } else { ANIMATION_FALL_BACK }
}

/// The knockdown copy's duration: the effect's plus 1.5, stored as a float.
pub fn knockdown_duration(bits: u32) -> u32 {
    ((f32::from_bits(bits) as f64 + KNOCKDOWN_EXTRA) as f32).to_bits()
}

/// type 20 (knockdown): immunity 0x1c against the creator: 0x81 to both, not
/// kept; a plot creature or one knocked down already: not kept. With the effect
/// on a creature neither dead nor a party member at 0 hit points: the round paused by the
/// creator, its pause timer fixed at 0, a copy as AI state (0xfffffeff, its duration + 1.5)
/// applied, not commandable, the fall animation by the creator's side (back when the creator
/// isn't an object), and a temporary set-state 0xe copy applied (loading 0). Kept (0).
pub fn plan_knockdown<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let e = e.need()?;
    let creator_id = w.effect_creator(e);
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let creator = w.creature_by_id(creator_id)?;
    let s = w.creature_stats(c).need()?;
    let mut steps = Vec::new();
    if crate::stats::effect_immunity(w, s, IMMUNITY_KNOCKDOWN, creator)? {
        refusal(&mut steps, c, w.object_id(o), creator, FEEDBACK_IMMUNE_KNOCKDOWN, None);
        return Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps });
    }
    if w.object_plot(w.object_of(c)) != 0 || w.held_state(c) == STATE_KNOCKED_DOWN {
        return Ok(Plan::done(1));
    }
    if down(w, c)? {
        return Ok(Plan::done(0));
    }
    // The round is read without a check.
    w.round_paused(c)?;
    steps.push(Step::RoundPaused { paused: 1, by: creator_id });
    steps.push(Step::RoundPauseTimer { ms: 0, fixed: 1 });
    let duration = knockdown_duration(w.effect_duration(e));
    steps.push(Step::Copy { copy: Copied { duration: Some(duration), ..Copied::of(TYPE_AI_STATE, &[(0, AI_STUNNED)]) }, loading });
    steps.push(Step::Commandable(0));
    // GetGameObject(creator) then its AsSWSCreature (slot 0x30), used without a check.
    let animation = match w.object_by_id(creator_id)? {
        Some(maker) => {
            let maker = w.object_creature(maker)?.need()?;
            fall_animation(w.position(c), w.orientation(c), w.position(maker))
        }
        None => ANIMATION_FALL_BACK,
    };
    steps.push(Step::Animation(animation));
    steps.push(Step::Copy { copy: Copied { duration_type: Some(DURATION_TEMPORARY), ..Copied::of(TYPE_SET_STATE, &[(0, STATE_KNOCKED_DOWN as i32)]) }, loading: 0 });
    integers_present(w, e, &steps)?;
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

/// type 20's removal: a paused round unpaused (by nobody) with its timer cleared
/// a creature neither dead nor down at 0 hit points gets up (0x2711) and is commandable. Taken
/// off (1).
pub fn plan_knockdown_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let (Some(c), Some(_)) = (w.object_creature(o)?, e) else { return Ok(Plan::done(1)) };
    let mut steps = Vec::new();
    if w.round_paused(c)? != 0 {
        steps.push(Step::RoundPaused { paused: 0, by: PAUSED_BY_NOBODY });
        steps.push(Step::RoundPauseTimer { ms: 0, fixed: 0 });
    }
    if !down(w, c)? {
        steps.push(Step::Animation(ANIMATION_GET_UP));
        steps.push(Step::Commandable(1));
    }
    Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps })
}

/// The net of haste (+1) and slow (-1) effects at the start of the object's list (the walk stops
/// past type 3).
fn haste_net<W: StateWorld + ?Sized>(w: &W, effects: &[W::Effect]) -> i32 {
    let mut net = 0;
    for &x in effects {
        match w.effect_type(x) {
            TYPE_HASTE => net += 1,
            TYPE_SLOW => net -= 1,
            k if k > TYPE_SLOW => break,
            _ => {}
        }
    }
    net
}

/// The first effect of `kind` in the sorted list (the walk ends past it).
fn first_of<W: StateWorld + ?Sized>(w: &W, effects: &[W::Effect], kind: u16) -> Option<u64> {
    for &x in effects {
        let k = w.effect_type(x);
        if k == kind {
            return Some(w.effect_id(x));
        }
        if k > kind {
            return None;
        }
    }
    None
}

/// What a change of the haste net does: the old net's sign against the new one's; a positive old
/// net loses its internal haste, a negative one its internal slow, a zero one gains the new
/// sign's internal effect.
fn haste_change<W: StateWorld + ?Sized>(w: &W, effects: &[W::Effect], old: i32, new: i32, spell: Option<i32>, loading: u32) -> Vec<Step<W::Creature>> {
    let (before, after) = (old.signum(), new.signum());
    if before == after {
        return Vec::new();
    }
    let removed = match before {
        1 => first_of(w, effects, TYPE_HASTE_INTERNAL),
        -1 => first_of(w, effects, TYPE_SLOW_INTERNAL),
        _ => {
            let kind = if after < 1 { TYPE_SLOW_INTERNAL } else { TYPE_HASTE_INTERNAL };
            let made = Made { kind, creator: None, duration_type: DURATION_INNATE, magical: true, spell, int0: None, duration: None, keep_with_id: false };
            return vec![Step::New { made, loading }];
        }
    };
    removed.map(Step::RemoveById).into_iter().collect()
}

/// types 1 (haste) and 3 (slow): a slow the creature is immune to (immunity 9
/// against the creator) sends 0x92 to both and isn't kept; otherwise the change in the net of
/// haste and slow effects decides the internal effect (41 or 42) added or removed. Kept (0).
pub fn plan_haste<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let e = e.need()?;
    let haste = w.effect_type(e) == TYPE_HASTE;
    let creator = w.creature_by_id(w.effect_creator(e))?;
    let mut steps = Vec::new();
    if !haste && crate::stats::effect_immunity(w, w.creature_stats(c).need()?, IMMUNITY_SLOW, creator)? {
        refusal(&mut steps, c, w.object_id(o), creator, FEEDBACK_IMMUNE_HASTE_SLOW, None);
        return Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps });
    }
    let effects = w.object_effects(o)?;
    let net = haste_net(w, &effects);
    let steps = haste_change(w, &effects, net, net + if haste { 1 } else { -1 }, Some(w.effect_spell(e)), loading);
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

/// the removal of 1 and 3: the creature no longer hasted or slowed (
/// = 0), then the change in the net (the removed effect still counted in the list)
/// decides the internal effect removed or added (loading 0, no spell). Taken off (1).
pub fn plan_haste_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let e = e.need()?;
    let mut steps = vec![Step::Field(CreatureEffectField::Hasted, 0), Step::Field(CreatureEffectField::Slowed, 0)];
    let slow = w.effect_type(e) != TYPE_HASTE;
    let effects = w.object_effects(o)?;
    let net = haste_net(w, &effects);
    steps.extend(haste_change(w, &effects, net, net + if slow { 1 } else { -1 }, None, 0));
    Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps })
}

/// type 41 (internal haste): a movement increase (150) and an AC increase (0, 4
/// any race, 0x4007 at 5) applied, then = 0 and = 1. Kept (0).
pub fn plan_haste_internal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let e = e.need()?;
    let any = w.race_count()? as i32;
    let steps = vec![
        Step::Copy { copy: Copied::of(TYPE_MOVEMENT_INCREASE, &[(0, 0x96)]), loading },
        Step::Copy { copy: Copied::of(TYPE_AC_INCREASE, &[(0, 0), (1, 4), (2, any), (5, 0x4007)]), loading },
        Step::Field(CreatureEffectField::Slowed, 0),
        Step::Field(CreatureEffectField::Hasted, 1),
    ];
    integers_present(w, e, &steps)?;
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

/// type 42 (internal slow): a movement decrease (50), an AC decrease (0, 2, any
/// race, 0x4007 at 5), an attack decrease (2, 0, any race), a save decrease (2, 2, any race at
/// 3) and a type 59 effect applied, then = 0 and = 1. Kept (0).
pub fn plan_slow_internal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let e = e.need()?;
    let any = w.race_count()? as i32;
    let steps = vec![
        Step::Copy { copy: Copied::of(TYPE_MOVEMENT_DECREASE, &[(0, 0x32)]), loading },
        Step::Copy { copy: Copied::of(TYPE_AC_DECREASE, &[(0, 0), (1, 2), (2, any), (5, 0x4007)]), loading },
        Step::Copy { copy: Copied::of(TYPE_ATTACK_DECREASE, &[(0, 2), (1, 0), (2, any)]), loading },
        Step::Copy { copy: Copied::of(TYPE_SAVE_DECREASE, &[(0, 2), (1, 2), (3, any)]), loading },
        Step::Copy { copy: Copied::of(TYPE_59, &[(0, 0)]), loading },
        Step::Field(CreatureEffectField::Hasted, 0),
        Step::Field(CreatureEffectField::Slowed, 1),
    ];
    integers_present(w, e, &steps)?;
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

// --- deaf, curse, silence, force push -------------------------------------------------------------

/// type 21 (deaf): on a creature (else kept, nothing done), immunity 8 against the
/// creator sends 0x8c to both and isn't kept; a plot creature: not kept; else two copies applied
/// with the loading flag - an AI state (-0x11) and an arcane spell failure (20). Kept (0). The
/// effect is read (its creator) before it is checked, the stats without a check: Left for
/// either null.
pub fn plan_deaf<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let e = e.need()?;
    let creator = w.creature_by_id(w.effect_creator(e))?;
    let s = w.creature_stats(c).need()?;
    let mut steps = Vec::new();
    if crate::stats::effect_immunity(w, s, IMMUNITY_DEAF, creator)? {
        refusal(&mut steps, c, w.object_id(o), creator, FEEDBACK_IMMUNE_DEAF, None);
        return Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps });
    }
    if w.object_plot(w.object_of(c)) != 0 {
        return Ok(Plan::done(1));
    }
    // Both copies are made before the first is applied; neither ApplyEffect changes the effect
    // they copy.
    steps.push(Step::Copy { copy: Copied::of(TYPE_AI_STATE, &[(0, AI_DEAF)]), loading });
    steps.push(Step::Copy { copy: Copied::of(TYPE_ARCANE_SPELL_FAILURE, &[(0, DEAF_SPELL_FAILURE)]), loading });
    integers_present(w, e, &steps)?;
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

/// type 45 (curse): on a creature (else kept, nothing done); a plot one: not
/// kept; immunity 0x11 against the creator sends 0x8d to both and isn't kept; else six copies
/// as ability decreases (37: integer 0 the ability 0-5, 1 the effect's integer of that index)
/// applied with the loading flag - but CON's (2), queued as an apply-effect event from the
/// creator (its creature's id, read without a check: Left without a creator creature). Kept
/// (0).
pub fn plan_curse<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    if w.object_plot(w.object_of(c)) != 0 {
        return Ok(Plan::done(1));
    }
    let e = e.need()?;
    let creator = w.creature_by_id(w.effect_creator(e))?;
    let s = w.creature_stats(c).need()?;
    let mut steps = Vec::new();
    if crate::stats::effect_immunity(w, s, IMMUNITY_CURSE, creator)? {
        refusal(&mut steps, c, w.object_id(o), creator, FEEDBACK_IMMUNE_CURSE, None);
        return Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps });
    }
    for ability in 0..6usize {
        let copy = Copied::of(TYPE_ABILITY_DECREASE, &[(0, ability as i32), (1, w.effect_integer(e, ability)?)]);
        if ability == CURSE_QUEUED_ABILITY {
            let maker = creator.need()?;
            steps.push(Step::QueueCopy { copy, creator: w.creature_id(maker) });
        } else {
            steps.push(Step::Copy { copy, loading });
        }
    }
    integers_present(w, e, &steps)?;
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

/// type 46 (silence): on a creature (else kept, nothing done), immunity 0xb against
/// the creator sends 0x91 to both and isn't kept; a plot creature: not kept; else a copy as an
/// AI state (-9) applied with the loading flag and = 1. Kept (0). The effect is read
/// without a check (Left for none).
pub fn plan_silence<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let e = e.need()?;
    let creator = w.creature_by_id(w.effect_creator(e))?;
    let s = w.creature_stats(c).need()?;
    let mut steps = Vec::new();
    if crate::stats::effect_immunity(w, s, IMMUNITY_SILENCE, creator)? {
        refusal(&mut steps, c, w.object_id(o), creator, FEEDBACK_IMMUNE_SILENCE, None);
        return Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps });
    }
    if w.object_plot(w.object_of(c)) != 0 {
        return Ok(Plan::done(1));
    }
    steps.push(Step::Copy { copy: Copied::of(TYPE_AI_STATE, &[(0, AI_SILENCED)]), loading });
    steps.push(Step::Field(CreatureEffectField::Silenced, 1));
    integers_present(w, e, &steps)?;
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

/// Where force push sends the creature: from `position`, away from `origin` by `distance`
/// (the effect's float 3; 0 means 5): the way (position - origin, each difference a float)
/// normalized, times the distance (each product a float), plus the position (operator*
/// : b + a, each a float). Also the facing it is given: the way reversed.
pub fn push_target(position: [f32; 3], origin: [f32; 3], distance: f32) -> ([f32; 3], [f32; 3]) {
    // fld dword; fcomp qword 0.0; test ah, 0x44; jp: only an ordered equal takes the default.
    let distance = if distance as f64 == 0.0 { PUSH_DEFAULT_DISTANCE } else { distance };
    let n = normalize(difference(position, origin));
    let step: [f32; 3] = std::array::from_fn(|i| (distance as f64 * n[i] as f64) as f32);
    let target = std::array::from_fn(|i| (step[i] as f64 + position[i] as f64) as f32);
    (target, n.map(|x| -x))
}

/// type 60 (force push; `loading` unused): on a creature, with the effect's
/// creator an object (GetGameObject, then its AsSWSObject; else kept, nothing done). Integer 0
/// at 0 pushes away from the creator's position; else from the effect's floats 0-2, and
/// integer 1 not 0 skips the walkmesh test. The target (`push_target`); the creature faces back
/// toward the pusher (SetOrientation); unless skipped, TestDirectLine from the creature to the
/// target with its walker's radius and height: no line (0) keeps it where it is, a blocked one
/// (not 1) stops at the hit point. Then the path (`set_push_path`: the creature's x, y and the
/// target's), the quick walk (restart 1), and a copy as a temporary set state 9 applied
/// (loading 0). Kept (0).
pub fn plan_force_push<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let e = e.need()?;
    let Some(pusher) = w.object_by_id(w.effect_creator(e))? else { return Ok(Plan::done(0)) };
    let Some(pusher) = w.as_sws_object(pusher)? else { return Ok(Plan::done(0)) };
    let (origin, test) = if w.effect_integer(e, 0)? == 0 {
        (w.pusher_position(pusher)?, true)
    } else {
        let f = |i: usize| f32::from_bits(w.effect_float(e, i));
        ([f(0), f(1), f(2)], w.effect_integer(e, 1)? == 0)
    };
    // The game writes the path through after SetOrientation: asked here, before any step.
    w.push_has_path(c)?;
    let position = w.position(c);
    let (mut target, facing) = push_target(position, origin, f32::from_bits(w.effect_float(e, 3)));
    let mut steps = vec![Step::Orientation(facing.map(f32::to_bits))];
    if test {
        let (radius, height) = w.push_walker(c)?;
        match w.push_direct_line(c, position, target, radius, height)? {
            (1, _) => {}
            (0, _) => target = position,
            (_, hit) => target = hit,
        }
    }
    steps.push(Step::PushPath([position[0], position[1], target[0], target[1]].map(f32::to_bits)));
    steps.push(Step::QuickWalk(1));
    steps.push(Step::Copy { copy: Copied { duration_type: Some(DURATION_TEMPORARY), ..Copied::of(TYPE_SET_STATE, &[(0, PUSH_SET_STATE)]) }, loading: 0 });
    integers_present(w, e, &steps)?;
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

/// type 60's removal: on a creature, SetLockOrientationToObject(nobody, 0) and a
/// new CGameEffect(1) - temporary, 2.55 s, SetCreator(its own creator: nobody), an AI state
/// (asleep's mask) - applied (loading 0). Taken off (1).
pub fn plan_force_push_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let made = Made {
        kind: TYPE_AI_STATE,
        creator: Some(crate::game_effect::INVALID),
        duration_type: DURATION_TEMPORARY,
        magical: false,
        spell: None,
        int0: Some(AI_ASLEEP),
        duration: Some(PUSH_END_DURATION),
        keep_with_id: true,
    };
    let steps = vec![Step::LockOrientation { target: crate::game_effect::INVALID, flag: 0 }, Step::New { made, loading: 0 }];
    Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps })
}

// --- modify attacks, disguise and the dispels (round 8) ------------------------------------------

pub fn plan_modify_attacks<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, apply: bool) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let ret = if apply { 0 } else { 1 };
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(ret)) };
    let old = w.round_more_extra_attacks(c)?;
    let by = w.effect_integer(e.need()?, 0)?;
    let new = if apply { old.wrapping_add(by) } else { old.wrapping_sub(by) };
    Ok(Plan { ret, object: Some(o), creature: Some(c), steps: vec![Step::RoundMoreExtra(new)] })
}

/// type 62 (disguise): not a creature: not kept (1). Not loading and the creature
/// dead (GetDead): 1. Else the first other type 62 effect in the creature's list (another id)
/// gets integer 1 = 1 and is removed by id (its removal restores the appearance); then
/// SetDisguise(integer 0, the effect, loading, 0). Kept (0), whether or not the creature was
/// already disguised.
pub fn plan_disguise<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    if loading == 0 && w.dead(c)? {
        return Ok(Plan::done(1));
    }
    let e = e.need()?;
    let mut steps = Vec::new();
    for (index, x) in w.object_effects(o)?.into_iter().enumerate() {
        if w.effect_type(x) == TYPE_DISGUISE && w.effect_id(x) != w.effect_id(e) {
            w.effect_integer(x, 1)?;
            steps.push(Step::SetListed { index, integer: 1, value: 1 });
            steps.push(Step::RemoveById(w.effect_id(x)));
            break;
        }
    }
    w.disguise_ready(c)?;
    steps.push(Step::SetDisguise { appearance: w.effect_integer(e, 0)?, loading });
    Ok(Plan { ret: 0, object: Some(o), creature: Some(c), steps })
}

pub fn plan_disguise_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    if w.dead(c)? && w.visible_list_frozen(c) == 0 && w.object_destroyable(o)? != 0 {
        return Ok(Plan::done(1));
    }
    let e = e.need()?;
    w.disguise_ready(c)?;
    let mut steps = Vec::new();
    if w.effect_integer(e, 1)? == 0 {
        steps.push(Step::EndOwnEffect);
    }
    steps.push(Step::RemoveDisguise);
    Ok(Plan { ret: 1, object: Some(o), creature: Some(c), steps })
}

/// What a dispel knows of who cast it: the creature (GetGameObject then AsSWSCreature), its id
/// and its level (CSWSCreatureStats::GetLevel(0), a byte).
fn dispeller<W: StateWorld + ?Sized>(w: &W, e: W::Effect) -> Answer<Option<(W::Creature, u32, i32)>> {
    let Some(object) = w.object_by_id(w.effect_creator(e))? else { return Ok(None) };
    let Some(c) = w.object_creature(object)? else { return Ok(None) };
    let stats = w.creature_stats(c).need()?;
    Ok(Some((c, w.object_id(object), crate::stats::level(w, stats, false)? as i32)))
}

/// Whether an effect is one a dispel can take: magical, temporary or permanent.
fn dispellable<W: StateWorld + ?Sized>(w: &W, x: W::Effect) -> bool {
    let subtype = w.effect_subtype(x);
    subtype & KIND_BITS == KIND_MAGICAL && matches!(subtype & DURATION_BITS, DURATION_TEMPORARY | DURATION_PERMANENT)
}

/// The roll a dispel makes: RollDice(1, 20) on a copy of the seed (the seed after goes in the
/// plan as `Step::Seed`).
fn dispel_roll(seed: &mut u32) -> i32 {
    let (next, total) = crate::dice::roll(*seed, DISPEL_DIE.0, DISPEL_DIE.1);
    *seed = next;
    total as i32
}

/// The level of whoever made an effect, for `plan_dispel_all`: 0 without a creature.
fn maker_level<W: StateWorld + ?Sized>(w: &W, x: W::Effect) -> Answer<i32> {
    let Some(object) = w.object_by_id(w.effect_creator(x))? else { return Ok(0) };
    let Some(c) = w.object_creature(object)? else { return Ok(0) };
    let stats = w.creature_stats(c).need()?;
    Ok(crate::stats::level(w, stats, false)? as i32)
}

/// type 51 (dispel all): the dispeller is the effect's creator (a creature, else
/// not kept: 1). For each magical, temporary or permanent effect on the object whose id hasn't
/// been tried (each id once: the effects a spell makes share one), the level of whoever made it
/// is found (0 for none) and a d20 rolled; a roll plus the dispeller's level above that level
/// plus 11 queues the effect's removal (an event of kind 0xe from the dispel's creator to the
/// object) and, when its spell id isn't -1, counts the spell for the message. After the pass
/// when any spell was counted the object's client and (when the dispeller is someone else) the
/// dispeller's get {object 0 = the object; integer 0 = the count, then the spells}. Not kept (1).
pub fn plan_dispel_all<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let (o, e) = (o.need()?, e.need()?);
    let Some((caster, caster_id, level)) = dispeller(w, e)? else { return Ok(Plan::done(1)) };
    let creator = w.effect_creator(e);
    let target = w.object_id(o);
    let mut steps = Vec::new();
    let mut seen: Vec<u64> = Vec::new();
    let mut spells = Vec::new();
    let mut seed = None;
    for (index, x) in w.object_effects(o)?.into_iter().enumerate() {
        if !dispellable(w, x) {
            continue;
        }
        let id = w.effect_id(x);
        if seen.contains(&id) {
            continue;
        }
        let theirs = maker_level(w, x)?;
        let mut s = match seed {
            Some(s) => s,
            None => w.rand_seed()?,
        };
        let roll = dispel_roll(&mut s);
        seed = Some(s);
        if roll + level > theirs + DISPEL_BASE {
            steps.push(Step::Dispel { index, creator });
            if w.effect_spell(x) != -1 {
                spells.push(w.effect_spell(x));
            }
        }
        seen.push(id);
    }
    if let Some(s) = seed {
        steps.push(Step::Seed(s));
    }
    if !spells.is_empty() {
        let mut integers = vec![spells.len() as i32];
        integers.extend(&spells);
        steps.push(Step::DispelMessage { of: target, about: target, integers: integers.clone() });
        if caster_id != target {
            steps.push(Step::DispelMessage { of: caster_id, about: target, integers });
        }
    }
    Ok(Plan { ret: 1, object: Some(o), creature: Some(caster), steps })
}

/// type 52 (dispel best): the dispeller as in type 51. Repeatedly: the first
/// untried magical, temporary or permanent effect on the object whose maker is no creature, or
/// is one of a level above 0 (the game's "best level" local stays 0), is rolled for (a d20 plus
/// the dispeller's level above 11): a win names its spell (when not -1) to the object's client
/// alone ({object 0 = the object; integer 0 = 1, integer 1 = the spell}), queues its removal
/// and stops; a loss adds its id to the tried ones and goes round again. No candidate left
/// stops it too. Not kept (1).
pub fn plan_dispel_best<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let (o, e) = (o.need()?, e.need()?);
    let Some((caster, _, level)) = dispeller(w, e)? else { return Ok(Plan::done(1)) };
    let creator = w.effect_creator(e);
    let target = w.object_id(o);
    let effects = w.object_effects(o)?;
    let mut steps = Vec::new();
    let mut seen: Vec<u64> = Vec::new();
    let mut seed = None;
    loop {
        let mut pick = None;
        let mut best_level = -1i32;
        for (index, &x) in effects.iter().enumerate() {
            if !dispellable(w, x) || seen.contains(&w.effect_id(x)) {
                continue;
            }
            let level_of = match w.creature_by_id(w.effect_creator(x))? {
                Some(maker) => {
                    let stats = w.creature_stats(maker).need()?;
                    crate::stats::level(w, stats, false)? as i32
                }
                None => 0,
            };
            if level_of > best_level {
                best_level = level_of;
                pick = Some(index);
            }
        }
        let Some(index) = pick else { break };
        let x = effects[index];
        let mut s = match seed {
            Some(s) => s,
            None => w.rand_seed()?,
        };
        let roll = dispel_roll(&mut s);
        seed = Some(s);
        if roll + level > best_level + DISPEL_BASE {
            if w.effect_spell(x) != -1 {
                steps.push(Step::DispelMessage { of: target, about: target, integers: vec![1, w.effect_spell(x)] });
            }
            steps.push(Step::Dispel { index, creator });
            break;
        }
        seen.push(w.effect_id(x));
    }
    if let Some(s) = seed {
        steps.push(Step::Seed(s));
    }
    Ok(Plan { ret: 1, object: Some(o), creature: Some(caster), steps })
}

// --- round 9: poison, disease and sanctuary ------------------------------------------------------

fn finish<O, C>(ret: u32, o: O, c: C, steps: Vec<Step<C>>) -> Plan<O, C> {
    Plan { ret, object: Some(o), creature: Some(c), steps }
}

/// A 2DA cell the handler keeps in a local it does not set first: Left when the cell is missing
/// (the local holds whatever the stack did).
fn cell<W: StateWorld + ?Sized>(w: &W, poison: bool, row: i32, column: &[u8]) -> Answer<i32> {
    w.table_int(poison, row, column)?.0.need()
}

/// The highest integer of the handler's own effect a (nested) plan writes: the effect must have it.
fn own_ints_top<C>(steps: &[Step<C>]) -> Option<usize> {
    steps
        .iter()
        .filter_map(|s| match s {
            Step::OwnInt(i, _) | Step::OwnFloat(i, _) => Some(*i),
            Step::Save { made, failed, .. } => own_ints_top(made).max(own_ints_top(failed)),
            _ => None,
        })
        .max()
}

/// SetInteger and SetFloat don't check the index: the plan is Left unless the effect has what the
/// plan writes (and what its copies set).
fn own_ints_present<W: StateWorld + ?Sized>(w: &W, e: W::Effect, steps: &[Step<W::Creature>]) -> Answer<()> {
    if let Some(top) = own_ints_top(steps) {
        w.effect_integer(e, top)?;
    }
    integers_present(w, e, steps)
}

/// - Not a creature: nothing. A plot creature, a dead one, or a party member at 0 hit points or
/// below, or one already poisoned: the effect's removal is queued
/// (AddEventDeltaTime(0, 0, creator, the creature, 0xe, effect)).
/// - Not loading: poison immunity (against the creator) sends 0x3e {object 0 = the creature
/// integers 0, 0, 0x2000} to the creator and the creature and queues the removal. Else the world
/// time goes into integers 1-2; without poison.2da the removal is queued. Else a fortitude save
/// against the row's DC_SAVE (kind 0xc, versus the creator): made, an effect cast by spell 7 or
/// 0x26 shows the Force-resisted effect (105, object 0 the creator) and the removal is queued
/// failed, the row's Name goes out as floaty text and BroadcastVoiceChat(0x1c), float 0 = 2.0, the
/// first ApplyPoisonDamage(row, effect, loading, 1.0), integers 3-4 = the time, 5 = DURATION
/// temporary for DURATION x 1000 ms, 6 = PERIOD, 7 = loading.
/// - Then, the save made or not (a made one has ended above): a visual (30, instant, integer 0
/// 0x3eb, integer 2 0, object 0 the creator) is applied and the creature remembers the poison
pub fn plan_poison<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let (o, e) = (o.need()?, e.need()?);
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let creator = w.effect_creator(e);
    let end = Step::RemoveOwn { creator };
    if w.object_plot(o) != 0 || down(w, c)? || w.creature_effect_field(c, CreatureEffectField::Poisoned) == 1 {
        return Ok(finish(0, o, c, vec![end]));
    }
    let mut steps = Vec::new();
    if loading == 0 {
        let maker = w.creature_by_id(creator)?;
        let stats = w.creature_stats(c).need()?;
        if crate::stats::effect_immunity(w, stats, IMMUNITY_POISON, maker)? {
            let about = w.object_id(o);
            let integers = POISON_FEEDBACK_INTEGERS.to_vec();
            if let Some(maker) = maker {
                steps.push(Step::FeedbackInts { to: maker, message: FEEDBACK_IMMUNE_POISON, about, integers: integers.clone() });
            }
            steps.push(Step::FeedbackInts { to: c, message: FEEDBACK_IMMUNE_POISON, about, integers });
            steps.push(end);
            return Ok(finish(0, o, c, steps));
        }
        let (day, time) = w.world_time()?;
        steps.push(Step::OwnInt(1, day as i32));
        steps.push(Step::OwnInt(2, time as i32));
        if !w.table_loaded(true)? {
            steps.push(end);
            own_ints_present(w, e, &steps)?;
            return Ok(finish(0, o, c, steps));
        }
        let row = w.effect_integer(e, 0)?;
        let dc = cell(w, true, row, b"DC_SAVE")? as u16;
        let mut made = Vec::new();
        if POISON_RESISTED_SPELLS.contains(&w.effect_spell(e)) {
            made.push(Step::NewBare { kind: TYPE_FORCE_RESISTED, duration_type: None, ints: Vec::new(), object0: Some(creator), loading });
        }
        made.push(end);
        let name = cell(w, true, row, b"Name")?;
        let mut failed = vec![Step::FloatyBroadcast { name }, Step::VoiceChat(VOICE_CHAT_POISONED), Step::OwnFloat(0, POISON_TICKS_AFTER_FIRST), Step::PoisonDamage { row, loading, ticks: POISON_FIRST_TICKS }, Step::OwnInt(3, day as i32), Step::OwnInt(4, time as i32)];
        let duration = cell(w, true, row, b"DURATION")?;
        failed.push(Step::OwnInt(5, duration));
        // fild; fmul by the double 1000.0; stored as a float.
        failed.push(Step::OwnDuration { duration_type: DURATION_TEMPORARY, duration: Some((((duration as f64) * 1000.0) as f32).to_bits()) });
        let period = cell(w, true, row, b"PERIOD")?;
        failed.push(Step::OwnInt(6, period));
        failed.push(Step::OwnInt(7, loading as i32));
        steps.push(Step::Save { who: c, save: SAVE_FORTITUDE, dc, kind: SAVE_KIND_POISON, versus: creator, made, made_ret: Some(0), failed });
    }
    steps.push(Step::NewBare { kind: TYPE_VISUAL, duration_type: Some(DURATION_INSTANT), ints: vec![(0, POISON_VISUAL), (2, 0)], object0: Some(creator), loading: 0 });
    steps.push(Step::Field(CreatureEffectField::Poisoned, 1));
    steps.push(Step::PoisonEffect(w.effect_id(e)));
    own_ints_present(w, e, &steps)?;
    Ok(finish(0, o, c, steps))
}

pub fn plan_disease<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let (o, e) = (o.need()?, e.need()?);
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let creator = w.effect_creator(e);
    let mut steps = Vec::new();
    if loading == 0 {
        if w.effect_subtype(e) & DURATION_BITS == DURATION_INSTANT {
            steps.push(Step::OwnDuration { duration_type: DURATION_PERMANENT, duration: None });
        }
        let row = w.effect_integer(e, 0)?;
        if w.object_plot(o) != 0 {
            own_ints_present(w, e, &steps)?;
            return Ok(finish(1, o, c, steps));
        }
        let maker = w.creature_by_id(creator)?;
        let stats = w.creature_stats(c).need()?;
        if crate::stats::effect_immunity(w, stats, IMMUNITY_DISEASE, maker)? {
            let about = w.object_id(o);
            if let Some(maker) = maker {
                steps.push(Step::Feedback { to: maker, message: FEEDBACK_IMMUNE_DISEASE, about });
            }
            steps.push(Step::Feedback { to: c, message: FEEDBACK_IMMUNE_DISEASE, about });
            return Ok(finish(1, o, c, steps));
        }
        for x in w.object_effects(o)? {
            if w.effect_type(x) == TYPE_DISEASE {
                own_ints_present(w, e, &steps)?;
                return Ok(finish(1, o, c, steps));
            }
        }
        if !w.table_loaded(false)? {
            return Err(Left);
        }
        let dc = cell(w, false, row, b"First_Save")? as u16;
        let (day, time) = w.world_time()?;
        let hours = cell(w, false, row, b"Incu_Hours")?;
        let minutes = w.module_minutes_per_hour()?;
        let timer = w.object_timer(o)?;
        let total_ms = (minutes as u64) * (MS_PER_MINUTE as u64) * (hours.max(0) as u64);
        let ms_per_day = timer.ms_per_day.max(1) as u64;
        let span_days = (total_ms / ms_per_day).min(u32::MAX as u64) as u32;
        let span_ms = (total_ms % ms_per_day) as u32;
        let (next_day, next_time) = timer.add_world_times((day, time), (span_days, span_ms)).need()?;
        let failed = vec![Step::FloatySelf, Step::OwnInt(3, next_day as i32), Step::OwnInt(4, next_time as i32)];
        steps.push(Step::Save { who: c, save: SAVE_FORTITUDE, dc, kind: SAVE_KIND_DISEASE, versus: creator, made: Vec::new(), made_ret: Some(1), failed });
    }
    steps.push(Step::Copy { copy: Copied::of(TYPE_VISUAL, &[(0, DISEASE_VISUAL)]), loading });
    steps.push(Step::Field(CreatureEffectField::Diseased, 1));
    own_ints_present(w, e, &steps)?;
    Ok(finish(0, o, c, steps))
}

/// A minute in milliseconds, which the disease's incubation counts in.
pub const MS_PER_MINUTE: u32 = 60_000;

pub fn plan_sanctuary<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let (o, e) = (o.need()?, e.need()?);
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let Some(ids) = w.area_objects(o)? else { return Ok(Plan::done(0)) };
    let dc = w.effect_integer(e, 4)? as u8;
    let me = w.creature_id(c);
    let mut steps = Vec::new();
    for id in ids {
        let Some(other) = w.creature_by_id(id)? else { continue };
        if w.creature_id(other) == me || w.visible_flags(other, me)?.is_none() {
            continue;
        }
        let made = vec![Step::VisibleBits { owner: other, id: me, bits: SANCTUARY_MADE }];
        let failed = vec![Step::LoseSight { caster: c, target: other }, Step::VisibleBits { owner: other, id: me, bits: SANCTUARY_FAILED }];
        steps.push(Step::Save { who: other, save: SAVE_WILL, dc: dc as u16, kind: SAVE_KIND_SANCTUARY, versus: me, made, made_ret: None, failed });
    }
    steps.push(Step::SanctuaryAdd(me));
    Ok(finish(0, o, c, steps))
}

pub fn plan_sanctuary_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let (o, e) = (o.need()?, e.need()?);
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let Some(ids) = w.area_objects(o)? else { return Ok(Plan::done(1)) };
    let me = w.creature_id(c);
    let mut steps = Vec::new();
    let mut listed = Vec::new();
    for id in ids {
        let Some(other) = w.creature_by_id(id)? else { continue };
        let Some(flags) = w.visible_flags(other, me)? else { continue };
        match flags >> 2 & 3 {
            1 => listed.push(other),
            2 => steps.push(Step::VisibleBits { owner: other, id: me, bits: 0 }),
            _ => {}
        }
    }
    let stats = w.creature_stats(c).need()?;
    let effects = w.object_effects(o)?;
    let (mut other_cover, mut other_sanctuary) = (false, false);
    let mut i = w.first_effect(stats, EffectGroup::Invisibility) as usize;
    while i < effects.len() && w.effect_type(effects[i]) <= SANCTUARY_LAST_TYPE {
        let kind = w.effect_type(effects[i]);
        if (kind == TYPE_INVISIBILITY || kind == TYPE_SANCTUARY) && w.effect_id(effects[i]) != w.effect_id(e) {
            other_cover = true;
            if kind == TYPE_SANCTUARY {
                other_sanctuary = true;
            }
        }
        i += 1;
    }
    if !other_cover {
        steps.push(Step::SanctuaryRemove(me));
    }
    if !other_sanctuary {
        for other in listed {
            steps.push(Step::VisibleRemove { owner: other, id: me });
        }
    }
    Ok(finish(1, o, c, steps))
}

// --- the rest of the small handlers (round 10) -----------------------------------------------------

pub fn plan_invisibility<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let mut steps = Vec::new();
    if e.is_some() {
        steps.push(Step::SanctuaryAdd(w.creature_id(c)));
    }
    Ok(finish(0, o, c, steps))
}

pub fn plan_invisibility_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let stats = w.creature_stats(c).need()?;
    let effects = w.object_effects(o)?;
    let mut other_cover = false;
    let mut i = w.first_effect(stats, EffectGroup::Invisibility) as usize;
    while i < effects.len() && w.effect_type(effects[i]) <= SANCTUARY_LAST_TYPE {
        let kind = w.effect_type(effects[i]);
        if (kind == TYPE_INVISIBILITY || kind == TYPE_SANCTUARY) && w.effect_id(effects[i]) != w.effect_id(e.need()?) {
            other_cover = true;
        }
        i += 1;
    }
    let mut steps = Vec::new();
    if !other_cover {
        steps.push(Step::SanctuaryRemove(w.creature_id(c)));
    }
    Ok(finish(1, o, c, steps))
}

pub fn plan_type53<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    if w.object_plot(w.object_of(c)) != 0 {
        return Ok(finish(1, o, c, Vec::new()));
    }
    let e = e.need()?;
    let int0 = w.effect_integer(e, 0)?;
    let any = w.race_count()? as i32;
    let steps = vec![
        Step::Field(CreatureEffectField::Flag53, 1),
        Step::Copy { copy: Copied::of(TYPE_AC_DECREASE, &[(0, 0), (1, int0), (2, any), (5, T53_AC_FLAGS)]), loading },
        Step::Copy { copy: Copied::of(TYPE_ARCANE_SPELL_FAILURE, &[(0, T53_SPELL_FAILURE)]), loading },
    ];
    integers_present(w, e, &steps)?;
    Ok(finish(0, o, c, steps))
}

pub fn plan_type54<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(0)) };
    let e = e.need()?;
    let int0 = w.effect_integer(e, 0)?;
    let steps = vec![Step::Copy { copy: Copied::of(TYPE_VISUAL, &[(0, int0)]), loading }];
    Ok(finish(0, o, c, steps))
}

pub fn plan_type69<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    w.effect_integer(e.need()?, 0)?;
    Ok(finish(1, o, c, Vec::new()))
}

pub fn plan_type84<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let e = e.need()?;
    // Keep temporary/permanent wounding effects (ret 0) so they tick on expiry;
    // instant triggers spawn the temporary wounding effect and are discarded (ret 1).
    if w.effect_subtype(e) & DURATION_BITS != 0 {
        return Ok(finish(0, o, c, Vec::new()));
    }
    let made = Made { kind: TYPE_84, creator: Some(w.effect_creator(e)), duration_type: DURATION_TEMPORARY, magical: false, spell: None, int0: None, duration: Some(T84_DURATION), keep_with_id: true };
    Ok(finish(1, o, c, vec![Step::New { made, loading }]))
}

pub fn plan_type86<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    let _ = o.need()?;
    let e = e.need()?;
    let maker = w.effect_creator(e);
    let Some(c) = w.creature_by_id(maker)? else { return Ok(Plan::done(1)) };
    let (a, b) = (w.effect_integer(e, 0)?, w.effect_integer(e, 1)?);
    let made = Made { kind: TYPE_HEAL, creator: Some(maker), duration_type: DURATION_INSTANT, magical: false, spell: None, int0: Some(if b < a { b } else { a }), duration: None, keep_with_id: true };
    Ok(Plan { ret: 1, object: Some(w.object_of(c)), creature: Some(c), steps: vec![Step::New { made, loading }] })
}

pub fn plan_type96<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(Plan::done(1)) };
    let Some(s) = w.creature_stats(c) else { return Ok(Plan::done(1)) };
    let amount = w.effect_integer(e.need()?, 0)?;
    let bonus = w.force_points_bonus(s) as i16 as i32;
    let cur = w.force_points(s) as i32;
    let max = crate::creature::max_force_points(w, c)? as i32;
    let total = cur.saturating_add(bonus).saturating_add(amount).min(max);
    let base = total.saturating_sub(bonus).clamp(0, i16::MAX as i32);
    let steps = vec![Step::ForcePoints(base as i16), Step::FeedbackInts { to: c, message: FEEDBACK_FORCE_HEAL, about: w.creature_id(c), integers: vec![amount] }];
    Ok(finish(1, o, c, steps))
}


pub fn ambient_for_state(held: u8) -> u8 {
    match held {
        6 => 0xb,
        4 | 0x12 | 0x13 => 2,
        7 => 5,
        9 => 9,
        0xc => 10,
        0xd => 0xd,
        0xa => 6,
        8 => 7,
        3 => 8,
        5 => 0xc,
        0xe => 0xf,
        0xf => 0x10,
        _ => 0,
    }
}

/// : a creature up gets the ambient state of its debilitating state; a down one
/// (dead, or a party member at 0 hit points) gets 4 unless its form byte is 4, 3 or 0xe; then
/// the standing animation (10000).
pub fn reset_ambient<W: StateWorld + ?Sized>(w: &mut W, c: W::Creature) -> Answer<()> {
    if !down(w, c)? {
        w.set_ambient_animation_state(c, ambient_for_state(w.held_state(c)))?;
    } else if !matches!(w.ambient_form(c), 4 | 3 | 0xe) {
        w.set_ambient_animation_state(c, 4)?;
    }
    w.play_animation(w.object_of(c), ANIMATION_STAND)
}

// --- performing a plan ----------------------------------------------------------------------------

/// The copy a step describes, made (not applied).
fn copied_effect<W: StateWorld + ?Sized>(w: &mut W, e: W::Effect, copy: &Copied) -> Answer<W::Effect> {
    let x = w.copy_effect(e)?;
    if let Some(bits) = copy.duration {
        w.set_effect_duration(x, bits);
    }
    w.set_effect_type(x, copy.kind);
    if let Some(d) = copy.duration_type {
        let subtype = w.effect_subtype(x) & !DURATION_BITS | d;
        w.set_effect_subtype(x, subtype);
    }
    for &(i, v) in &copy.ints {
        w.set_effect_integer(x, i, v);
    }
    if let Some(expiry) = copy.expiry {
        w.set_effect_expiry(x, expiry);
    }
    Ok(x)
}

fn apply_copied<W: StateWorld + ?Sized>(w: &mut W, target: W::Object, e: W::Effect, copy: &Copied, loading: u32) -> Answer<()> {
    let x = copied_effect(w, e, copy)?;
    w.apply_effect_nested(target, x, loading, 0)
}

fn apply_made<W: StateWorld + ?Sized>(w: &mut W, target: W::Object, made: &Made, loading: u32) -> Answer<()> {
    let x = w.new_effect_with_id()?;
    if let Some(id) = made.creator {
        w.set_effect_creator(x, id)?;
    }
    let mut subtype = w.effect_subtype(x) & !DURATION_BITS | made.duration_type;
    if made.magical {
        subtype = subtype & !KIND_BITS | KIND_MAGICAL;
    }
    w.set_effect_subtype(x, subtype);
    if let Some(bits) = made.duration {
        w.set_effect_duration(x, bits);
    }
    if let Some(spell) = made.spell {
        w.set_effect_spell(x, spell);
    }
    if !made.keep_with_id {
        w.set_effect_with_id(x, 0);
    }
    w.set_effect_type(x, made.kind);
    if let Some(v) = made.int0 {
        w.set_effect_integer(x, 0, v);
    }
    w.apply_effect_nested(target, x, loading, 0)
}

/// Does a plan's steps in order (the effect is the one the handler was given). Returns the
/// handler's answer.
pub fn perform<W: StateWorld + ?Sized>(w: &mut W, plan: &Plan<W::Object, W::Creature>, e: Option<W::Effect>) -> Answer<u32> {
    let Some(o) = plan.object else { return Ok(plan.ret) };
    let Some(c) = plan.creature else {
        // Round 11's plans on an object that isn't a creature (time stop, type 80).
        crate::effect_rest::perform_object(w, o, &plan.steps)?;
        return Ok(plan.ret);
    };
    Ok(perform_steps(w, o, c, e, &plan.steps)?.unwrap_or(plan.ret))
}

/// The steps in order; Some(answer) when a made saving throw ended the handler.
fn perform_steps<W: StateWorld + ?Sized>(w: &mut W, o: W::Object, c: W::Creature, e: Option<W::Effect>, steps: &[Step<W::Creature>]) -> Answer<Option<u32>> {
    for step in steps {
        match step {
            Step::Copy { copy, loading } => apply_copied(w, o, e.need()?, copy, *loading)?,
            Step::New { made, loading } => apply_made(w, o, made, *loading)?,
            Step::RemoveById(id) => {
                w.remove_effect_by_id_nested(o, *id)?;
            }
            Step::Feedback { to, message, about } => w.send_feedback_about(*to, *message, *about)?,
            Step::Commandable(v) => w.set_commandable(o, *v),
            Step::Held(v) => w.set_held_state(c, *v),
            Step::StateFlags(a, b) => w.set_state_flags(c, *a, *b),
            Step::Field(f, v) => w.set_creature_effect_field(c, *f, *v),
            Step::Mark { attacker, index, mark, value } => w.set_attack_mark(*attacker, *index, *mark, *value)?,
            Step::ClearAllActions => w.clear_all_actions(c, 1)?,
            Step::RoundRemoveAllActions => w.round_remove_all_actions(c)?,
            Step::RoundPaused { paused, by } => w.round_set_paused(c, *paused, *by)?,
            Step::RoundPauseTimer { ms, fixed } => w.round_set_pause_timer(c, *ms, *fixed)?,
            Step::Animation(a) => w.play_animation(o, *a)?,
            Step::ResetAmbient => reset_ambient(w, c)?,
            Step::Script(slot) => w.run_creature_script(c, *slot)?,
            Step::RefreshVisibleList => w.refresh_visible_list(c)?,
            Step::QueueCopy { copy, creator } => {
                let x = copied_effect(w, e.need()?, copy)?;
                let target = w.object_id(o);
                w.queue_effect_event(*creator, target, EVENT_APPLY_EFFECT, x)?;
            }
            Step::Orientation(facing) => w.push_set_orientation(c, facing.map(f32::from_bits))?,
            Step::PushPath(points) => w.set_push_path(c, points.map(f32::from_bits))?,
            Step::QuickWalk(restart) => {
                w.push_quick_walk(c, *restart)?;
            }
            Step::LockOrientation { target, flag } => w.push_lock_orientation(c, *target, *flag)?,
            Step::RoundMoreExtra(v) => w.set_round_more_extra_attacks(c, *v)?,
            Step::SetListed { index, integer, value } => {
                let x = *w.object_effects(o)?.get(*index).need()?;
                w.set_effect_integer(x, *integer, *value);
            }
            Step::SetDisguise { appearance, loading } => {
                w.set_disguise(c, *appearance, *loading)?;
            }
            Step::RemoveDisguise => w.remove_disguise(c)?,
            Step::EndOwnEffect => {
                let x = e.need()?;
                w.set_effect_integer(x, 1, 1);
                let subtype = w.effect_subtype(x) & !DURATION_BITS | DURATION_TEMPORARY;
                w.set_effect_subtype(x, subtype);
                w.set_effect_duration(x, 0);
            }
            Step::Dispel { index, creator } => {
                let x = *w.object_effects(o)?.get(*index).need()?;
                w.queue_effect_event(*creator, w.object_id(o), EVENT_REMOVE_EFFECT, x)?;
            }
            Step::DispelMessage { of, about, integers } => w.send_dispel_message(*of, *about, integers)?,
            Step::Seed(seed) => w.write_rand_seed(*seed),
            Step::OwnInt(i, v) => w.set_effect_integer(e.need()?, *i, *v),
            Step::OwnFloat(i, bits) => w.set_effect_float(e.need()?, *i, *bits),
            Step::OwnDuration { duration_type, duration } => {
                let x = e.need()?;
                let subtype = w.effect_subtype(x) & !DURATION_BITS | duration_type;
                w.set_effect_subtype(x, subtype);
                if let Some(bits) = duration {
                    w.set_effect_duration(x, *bits);
                }
            }
            Step::RemoveOwn { creator } => {
                let target = w.object_id(o);
                w.queue_effect_event(*creator, target, EVENT_REMOVE_EFFECT, e.need()?)?;
            }
            Step::NewBare { kind, duration_type, ints, object0, loading } => {
                let x = w.new_effect_with_id()?;
                w.set_effect_type(x, *kind);
                if let Some(d) = duration_type {
                    let subtype = w.effect_subtype(x) & !DURATION_BITS | d;
                    w.set_effect_subtype(x, subtype);
                }
                for &(i, v) in ints {
                    w.set_effect_integer(x, i, v);
                }
                if let Some(id) = object0 {
                    w.set_effect_object(x, 0, *id);
                }
                w.apply_effect_nested(o, x, *loading, 0)?;
            }
            Step::FeedbackInts { to, message, about, integers } => w.send_feedback_ints(*to, *message, *about, integers)?,
            Step::FloatyBroadcast { name } => w.broadcast_floaty(c, *name)?,
            Step::VoiceChat(which) => w.broadcast_voice_chat(c, *which)?,
            Step::FloatySelf => w.floaty_to_self(c, 0)?,
            Step::PoisonDamage { row, loading, ticks } => {
                let x = e.need()?;
                crate::payloads::apply_poison_damage(&mut crate::effect_ticks::ObjectTicks { w: &mut *w, o }, x, *row, *loading, *ticks)?;
            }
            Step::PoisonEffect(id) => w.set_poison_effect(c, *id),
            Step::Save { who, save, dc, kind, versus, made, made_ret, failed } => {
                if w.saving_throw(*who, *save, *dc, *kind, *versus)? {
                    if let Some(r) = perform_steps(w, o, c, e, made)? {
                        return Ok(Some(r));
                    }
                    if made_ret.is_some() {
                        return Ok(*made_ret);
                    }
                } else if let Some(r) = perform_steps(w, o, c, e, failed)? {
                    return Ok(Some(r));
                }
            }
            Step::VisibleBits { owner, id, bits } => {
                if let Some(flags) = w.visible_flags(*owner, *id)? {
                    w.set_visible_flags(*owner, *id, flags & SANCTUARY_MASK | (bits & 3) << 2)?;
                }
            }
            Step::LoseSight { caster, target } => w.lose_sight_of(*caster, *target)?,
            Step::VisibleRemove { owner, id } => w.remove_from_visible_list(*owner, *id)?,
            Step::SanctuaryAdd(id) => {
                if !w.sanctuary_listed(*id)? {
                    w.sanctuary_add(*id)?;
                }
            }
            Step::SanctuaryRemove(id) => {
                if w.sanctuary_listed(*id)? {
                    w.sanctuary_remove(*id)?;
                }
            }
            Step::ForcePoints(v) => {
                let s = w.creature_stats(c).need()?;
                w.set_force_points(s, *v);
            }
            Step::Rest(call) => w.rest_call(call.clone())?,
            Step::ForceResistance { decrease, value } => {
                let s = w.creature_stats(c).need()?;
                w.set_force_resistance(s, *decrease, *value)?;
            }
            Step::Drained { slot, value } => {
                let s = w.creature_stats(c).need()?;
                if *slot < w.class_count(s) {
                    w.set_slot_drained(s, *slot, *value)?;
                }
            }
            Step::ListedExpiry { index, expiry } => crate::effect_rest::listed_expiry(w, o, *index, *expiry)?,
            Step::NewWithFloat { made, float0, loading } => crate::effect_rest::apply_made_with_float(w, o, made, *float0, *loading)?,
            Step::Last(step) => crate::effect_last::perform_last(w, o, Some(c), e, step)?,
            Step::Spawn(step) => crate::effect_spawn::perform_spawn_step(w, o, e, step)?,
        }
    }
    Ok(None)
}

/// The handlers here, by the game function they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handler {
    SetState,
    SetStateRemove,
    State,
    StateRemove,
    Entangle,
    EntangleRemove,
    Knockdown,
    KnockdownRemove,
    Haste,
    HasteRemove,
    HasteInternal,
    SlowInternal,
    Deaf,
    Curse,
    Silence,
    ForcePush,
    ForcePushRemove,
    ModifyAttacks,
    ModifyAttacksRemove,
    Disguise,
    DisguiseRemove,
    DispelAll,
    DispelBest,
    Poison,
    Disease,
    Sanctuary,
    SanctuaryRemove,
    Invisibility,
    InvisibilityRemove,
    Type53,
    Type54,
    Type69,
    Type84,
    Type86,
    Type96,
    // Round 11 (effect_rest.rs).
    Regenerate,
    ForceResistanceUp,
    ForceResistanceUpRemove,
    ForceResistanceDown,
    ForceResistanceDownRemove,
    SummonRemove,
    TimeStop,
    TimeStopRemove,
    Type57,
    Type80,
    Type81,
    NegativeLevelRemove,
    Darkness,
    BlindnessRemove,
    // Round 12 (effect_last.rs).
    Resurrection,
    Blindness,
    Type115,
    Type115Remove,
    Type116,
    Type117,
    TempHpRemove,
    Type57Remove,
    Type84Remove,
    NegativeLevel,
    Ultravision,
    UltravisionRemove,
    TrueSeeing,
    TrueSeeingRemove,
    // Round 13 (effect_spawn.rs).
    Move,
    MoveRemove,
    Disarm,
    ForceJump,
    ForceJumpLand,
    Summon,
    PartyCreature,
}

impl Handler {
    /// The game function.
    pub fn address(self) -> u32 {
        match self {
            Handler::SetState => 0x0059_cba0,
            Handler::SetStateRemove => 0x0059_db50,
            Handler::State => 0x0059_de30,
            Handler::StateRemove => 0x0059_e860,
            Handler::Entangle => 0x0059_b520,
            Handler::EntangleRemove => 0x0059_b870,
            Handler::Knockdown => 0x0059_b8d0,
            Handler::KnockdownRemove => 0x0059_be80,
            Handler::Haste => 0x005a_0c50,
            Handler::HasteRemove => 0x005a_1210,
            Handler::HasteInternal => 0x005a_1700,
            Handler::SlowInternal => 0x005a_18d0,
            Handler::Deaf => 0x0059_c550,
            Handler::Curse => 0x005a_2710,
            Handler::Silence => 0x005a_2c70,
            Handler::ForcePush => 0x005a_7e70,
            Handler::ForcePushRemove => 0x005a_8410,
            Handler::ModifyAttacks => 0x005a_2640,
            Handler::ModifyAttacksRemove => 0x005a_26a0,
            Handler::Disguise => 0x005a_4a40,
            Handler::DisguiseRemove => 0x005a_4bb0,
            Handler::DispelAll => 0x005a_2ee0,
            Handler::DispelBest => 0x005a_3390,
            Handler::Poison => 0x0059_fd20,
            Handler::Disease => 0x005a_06f0,
            Handler::Sanctuary => 0x005a_1e70,
            Handler::SanctuaryRemove => 0x005a_2070,
            Handler::Invisibility => 0x005a_1c50,
            Handler::InvisibilityRemove => 0x005a_1cc0,
            Handler::Type53 => 0x005a_3800,
            Handler::Type54 => 0x005a_2450,
            Handler::Type69 => 0x005a_2530,
            Handler::Type84 => 0x005a_6dd0,
            Handler::Type86 => 0x005a_72c0,
            Handler::Type96 => 0x005a_8660,
            Handler::Regenerate => 0x0059_fcb0,
            Handler::ForceResistanceUp => 0x0059_f710,
            Handler::ForceResistanceUpRemove => 0x0059_f7d0,
            Handler::ForceResistanceDown => 0x0059_f9d0,
            Handler::ForceResistanceDownRemove => 0x0059_fae0,
            Handler::SummonRemove => 0x0059_9d90,
            Handler::TimeStop => 0x005a_4d70,
            Handler::TimeStopRemove => 0x005a_4f20,
            Handler::Type57 => 0x005a_3cd0,
            Handler::Type80 => 0x005a_64c0,
            Handler::Type81 => 0x005a_6570,
            Handler::NegativeLevelRemove => 0x005a_6c60,
            Handler::Darkness => 0x005a_5ee0,
            Handler::BlindnessRemove => 0x005a_5d60,
            Handler::Resurrection => 0x0059_9050,
            Handler::Blindness => 0x005a_5990,
            Handler::Type115 => 0x0059_51a0,
            Handler::Type115Remove => 0x0059_53e0,
            Handler::Type116 => 0x0059_5690,
            Handler::Type117 => 0x0059_57b0,
            Handler::TempHpRemove => 0x0059_acc0,
            Handler::Type57Remove => 0x005a_3e80,
            Handler::Type84Remove => 0x005a_6ef0,
            Handler::NegativeLevel => 0x005a_65d0,
            Handler::Ultravision => 0x005a_5130,
            Handler::UltravisionRemove => 0x005a_53c0,
            Handler::TrueSeeing => 0x005a_5600,
            Handler::TrueSeeingRemove => 0x005a_57e0,
            Handler::Move => 0x005a_60b0,
            Handler::MoveRemove => 0x005a_6280,
            Handler::Disarm => 0x0059_bf80,
            Handler::ForceJump => 0x005a_7610,
            Handler::ForceJumpLand => 0x005a_7820,
            Handler::Summon => 0x0059_9500,
            Handler::PartyCreature => 0x0059_9a10,
        }
    }

    /// The effect types whose apply (true) or remove handler this is.
    pub fn types(self) -> (&'static [u16], bool) {
        match self {
            Handler::SetState => (&[8], true),
            Handler::SetStateRemove => (&[8], false),
            Handler::State => (&[9], true),
            Handler::StateRemove => (&[9], false),
            Handler::Entangle => (&[0x12], true),
            Handler::EntangleRemove => (&[0x12], false),
            Handler::Knockdown => (&[0x14], true),
            Handler::KnockdownRemove => (&[0x14], false),
            Handler::Haste => (&[1, 3], true),
            Handler::HasteRemove => (&[1, 3], false),
            Handler::HasteInternal => (&[0x29], true),
            Handler::SlowInternal => (&[0x2a], true),
            Handler::Deaf => (&[0x15], true),
            Handler::Curse => (&[0x2d], true),
            Handler::Silence => (&[0x2e], true),
            Handler::ForcePush => (&[0x3c], true),
            Handler::ForcePushRemove => (&[0x3c], false),
            Handler::ModifyAttacks => (&[0x2c], true),
            Handler::ModifyAttacksRemove => (&[0x2c], false),
            Handler::Disguise => (&[0x3e], true),
            Handler::DisguiseRemove => (&[0x3e], false),
            Handler::DispelAll => (&[0x33], true),
            Handler::DispelBest => (&[0x34], true),
            Handler::Poison => (&[0x23], true),
            Handler::Disease => (&[5], true),
            Handler::Sanctuary => (&[0x3f], true),
            Handler::SanctuaryRemove => (&[0x3f], false),
            Handler::Invisibility => (&[0x2f], true),
            Handler::InvisibilityRemove => (&[0x2f], false),
            Handler::Type53 => (&[0x35], true),
            Handler::Type54 => (&[0x36], true),
            Handler::Type69 => (&[0x45], true),
            Handler::Type84 => (&[0x54], true),
            Handler::Type86 => (&[0x56], true),
            Handler::Type96 => (&[0x60], true),
            Handler::Regenerate => (&[7], true),
            Handler::ForceResistanceUp => (&[0x21], true),
            Handler::ForceResistanceUpRemove => (&[0x21], false),
            Handler::ForceResistanceDown => (&[0x22], true),
            Handler::ForceResistanceDownRemove => (&[0x22], false),
            Handler::SummonRemove => (&[6, 0x59], false),
            Handler::TimeStop => (&[0x40], true),
            Handler::TimeStopRemove => (&[0x40], false),
            Handler::Type57 => (&[0x39], true),
            Handler::Type80 => (&[0x50], true),
            Handler::Type81 => (&[0x51], true),
            Handler::NegativeLevelRemove => (&[0x52], false),
            Handler::Darkness => (&[0x4a], true),
            Handler::BlindnessRemove => (&[0x49], false),
            Handler::Resurrection => (&[4], true),
            Handler::Blindness => (&[0x49], true),
            Handler::Type115 => (&[0x73], true),
            Handler::Type115Remove => (&[0x73], false),
            Handler::Type116 => (&[0x74], true),
            Handler::Type117 => (&[0x75], true),
            Handler::TempHpRemove => (&[0xf], false),
            Handler::Type57Remove => (&[0x39], false),
            Handler::Type84Remove => (&[0x54], false),
            Handler::NegativeLevel => (&[0x52], true),
            Handler::Ultravision => (&[0x47], true),
            Handler::UltravisionRemove => (&[0x47], false),
            Handler::TrueSeeing => (&[0x48], true),
            Handler::TrueSeeingRemove => (&[0x48], false),
            Handler::Move => (&[79], true),
            Handler::MoveRemove => (&[79], false),
            Handler::Disarm => (&[87], true),
            Handler::ForceJump => (&[102], true),
            Handler::ForceJumpLand => (&[103], true),
            Handler::Summon => (&[6], true),
            Handler::PartyCreature => (&[89], true),
        }
    }

    pub const ALL: [Handler; 70] = [
        Handler::SetState,
        Handler::SetStateRemove,
        Handler::State,
        Handler::StateRemove,
        Handler::Entangle,
        Handler::EntangleRemove,
        Handler::Knockdown,
        Handler::KnockdownRemove,
        Handler::Haste,
        Handler::HasteRemove,
        Handler::HasteInternal,
        Handler::SlowInternal,
        Handler::Deaf,
        Handler::Curse,
        Handler::Silence,
        Handler::ForcePush,
        Handler::ForcePushRemove,
        Handler::ModifyAttacks,
        Handler::ModifyAttacksRemove,
        Handler::Disguise,
        Handler::DisguiseRemove,
        Handler::DispelAll,
        Handler::DispelBest,
        Handler::Poison,
        Handler::Disease,
        Handler::Sanctuary,
        Handler::SanctuaryRemove,
        Handler::Invisibility,
        Handler::InvisibilityRemove,
        Handler::Type53,
        Handler::Type54,
        Handler::Type69,
        Handler::Type84,
        Handler::Type86,
        Handler::Type96,
        Handler::Regenerate,
        Handler::ForceResistanceUp,
        Handler::ForceResistanceUpRemove,
        Handler::ForceResistanceDown,
        Handler::ForceResistanceDownRemove,
        Handler::SummonRemove,
        Handler::TimeStop,
        Handler::TimeStopRemove,
        Handler::Type57,
        Handler::Type80,
        Handler::Type81,
        Handler::NegativeLevelRemove,
        Handler::Darkness,
        Handler::BlindnessRemove,
        Handler::Resurrection,
        Handler::Blindness,
        Handler::Type115,
        Handler::Type115Remove,
        Handler::Type116,
        Handler::Type117,
        Handler::TempHpRemove,
        Handler::Type57Remove,
        Handler::Type84Remove,
        Handler::NegativeLevel,
        Handler::Ultravision,
        Handler::UltravisionRemove,
        Handler::TrueSeeing,
        Handler::TrueSeeingRemove,
        Handler::Move,
        Handler::MoveRemove,
        Handler::Disarm,
        Handler::ForceJump,
        Handler::ForceJumpLand,
        Handler::Summon,
        Handler::PartyCreature,
    ];

    /// The handlers of round 6 (stun, knockdown, entangle, haste and slow: `effects_state`)
    /// the rest are round 7's (deaf, curse, silence, force push: the runtime `effects_debuff`)
    /// and round 8's (`round8`).
    pub fn round6(self) -> bool {
        !self.round7() && !self.round8() && !self.round11() && !self.round12() && !self.round13()
    }

    /// Round 13 (effect_spawn.rs; the runtime `effects_spawn`): 79 and its removal, 87, the force
    /// jump's 102 and 103, the summon (6) and the party creature (89).
    pub fn round13(self) -> bool {
        matches!(self, Handler::Move | Handler::MoveRemove | Handler::Disarm | Handler::ForceJump | Handler::ForceJumpLand | Handler::Summon | Handler::PartyCreature)
    }

    /// Round 12 (effect_last.rs; the runtime `effects_last`): resurrection, blindness's apply, 115 and
    /// its removal, 116, 117, the removals of 15, 57 and 84, negative level, ultravision and true
    /// seeing with their removals.
    pub fn round12(self) -> bool {
        matches!(
            self,
            Handler::Resurrection | Handler::Blindness | Handler::Type115 | Handler::Type115Remove | Handler::Type116 | Handler::Type117 | Handler::TempHpRemove | Handler::Type57Remove | Handler::Type84Remove | Handler::NegativeLevel | Handler::Ultravision | Handler::UltravisionRemove | Handler::TrueSeeing | Handler::TrueSeeingRemove
        )
    }

    /// Round 11 (effect_rest.rs; the runtime `effects_rest`): regenerate, Force resistance up and
    /// down, the summon's removal, time stop, 57, 80, 81, negative level's removal, darkness and
    /// blindness's removal.
    pub fn round11(self) -> bool {
        matches!(
            self,
            Handler::Regenerate
                | Handler::ForceResistanceUp
                | Handler::ForceResistanceUpRemove
                | Handler::ForceResistanceDown
                | Handler::ForceResistanceDownRemove
                | Handler::SummonRemove
                | Handler::TimeStop
                | Handler::TimeStopRemove
                | Handler::Type57
                | Handler::Type80
                | Handler::Type81
                | Handler::NegativeLevelRemove
                | Handler::Darkness
                | Handler::BlindnessRemove
        )
    }

    /// Deaf, curse, silence and force push (`effects_debuff`).
    pub fn round7(self) -> bool {
        matches!(self, Handler::Deaf | Handler::Curse | Handler::Silence | Handler::ForcePush | Handler::ForcePushRemove)
    }

    /// Modify attacks, disguise and the dispels (`effects_more`), and round 9's poison, disease
    /// and sanctuary, which join them.
    pub fn round8(self) -> bool {
        matches!(
            self,
            Handler::ModifyAttacks | Handler::ModifyAttacksRemove | Handler::Disguise | Handler::DisguiseRemove | Handler::DispelAll | Handler::DispelBest | Handler::Poison | Handler::Disease | Handler::Sanctuary | Handler::SanctuaryRemove
        ) || self.round10()
    }

    /// Invisibility and the small ones of round 10 (`effects_more` too): 47, 53, 54, 69, 84, 86, 96.
    pub fn round10(self) -> bool {
        matches!(self, Handler::Invisibility | Handler::InvisibilityRemove | Handler::Type53 | Handler::Type54 | Handler::Type69 | Handler::Type84 | Handler::Type86 | Handler::Type96)
    }

    /// Poison, disease and sanctuary (round 9): the ones that ask a saving throw.
    pub fn round9(self) -> bool {
        matches!(self, Handler::Poison | Handler::Disease | Handler::Sanctuary | Handler::SanctuaryRemove)
    }

    /// The handler for an effect type's apply or remove slot.
    pub fn of(kind: u16, apply: bool) -> Option<Handler> {
        Handler::ALL.into_iter().find(|h| {
            let (types, a) = h.types();
            a == apply && types.contains(&kind)
        })
    }

    /// The plan, from reads only.
    pub fn plan<W: StateWorld + ?Sized>(self, w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
        match self {
            Handler::SetState => plan_set_state(w, o, e, loading),
            Handler::SetStateRemove => plan_set_state_removal(w, o, e),
            Handler::State => plan_state(w, o, e, loading),
            Handler::StateRemove => plan_state_removal(w, o, e),
            Handler::Entangle => plan_entangle(w, o, e, loading),
            Handler::EntangleRemove => plan_entangle_removal(w, o),
            Handler::Knockdown => plan_knockdown(w, o, e, loading),
            Handler::KnockdownRemove => plan_knockdown_removal(w, o, e),
            Handler::Haste => plan_haste(w, o, e, loading),
            Handler::HasteRemove => plan_haste_removal(w, o, e),
            Handler::HasteInternal => plan_haste_internal(w, o, e, loading),
            Handler::SlowInternal => plan_slow_internal(w, o, e, loading),
            Handler::Deaf => plan_deaf(w, o, e, loading),
            Handler::Curse => plan_curse(w, o, e, loading),
            Handler::Silence => plan_silence(w, o, e, loading),
            Handler::ForcePush => plan_force_push(w, o, e),
            Handler::ForcePushRemove => plan_force_push_removal(w, o),
            Handler::ModifyAttacks => plan_modify_attacks(w, o, e, true),
            Handler::ModifyAttacksRemove => plan_modify_attacks(w, o, e, false),
            Handler::Disguise => plan_disguise(w, o, e, loading),
            Handler::DisguiseRemove => plan_disguise_removal(w, o, e),
            Handler::DispelAll => plan_dispel_all(w, o, e),
            Handler::DispelBest => plan_dispel_best(w, o, e),
            Handler::Poison => plan_poison(w, o, e, loading),
            Handler::Disease => plan_disease(w, o, e, loading),
            Handler::Sanctuary => plan_sanctuary(w, o, e),
            Handler::SanctuaryRemove => plan_sanctuary_removal(w, o, e),
            Handler::Invisibility => plan_invisibility(w, o, e),
            Handler::InvisibilityRemove => plan_invisibility_removal(w, o, e),
            Handler::Type53 => plan_type53(w, o, e, loading),
            Handler::Type54 => plan_type54(w, o, e, loading),
            Handler::Type69 => plan_type69(w, o, e),
            Handler::Type84 => plan_type84(w, o, e, loading),
            Handler::Type86 => plan_type86(w, o, e, loading),
            Handler::Type96 => plan_type96(w, o, e),
            Handler::Regenerate => rest::plan_regenerate(w, o, e),
            Handler::ForceResistanceUp => rest::plan_force_resistance_up(w, o, e),
            Handler::ForceResistanceUpRemove => rest::plan_force_resistance_up_removal(w, o, e),
            Handler::ForceResistanceDown => rest::plan_force_resistance_down(w, o, e),
            Handler::ForceResistanceDownRemove => rest::plan_force_resistance_down_removal(w, o, e),
            Handler::SummonRemove => rest::plan_summon_removal(w, e),
            Handler::TimeStop => rest::plan_time_stop(w, o, e),
            Handler::TimeStopRemove => rest::plan_time_stop_removal(w, o),
            Handler::Type57 => rest::plan_type57(w, o, e, loading),
            Handler::Type80 => rest::plan_type80(w, o, e),
            Handler::Type81 => rest::plan_type81(w, o),
            Handler::NegativeLevelRemove => rest::plan_negative_level_removal(w, o, e),
            Handler::Darkness => rest::plan_darkness(w, o, e, loading),
            Handler::BlindnessRemove => rest::plan_blindness_removal(w, o, e),
            Handler::Resurrection => crate::effect_last::plan_resurrection(w, o, e),
            Handler::Blindness => crate::effect_last::plan_blindness(w, o, e, loading),
            Handler::Type115 => crate::effect_last::plan_type115(w, o, e, loading),
            Handler::Type115Remove => crate::effect_last::plan_type115_removal(w, o, e),
            Handler::Type116 => crate::effect_last::plan_type116(w, o),
            Handler::Type117 => crate::effect_last::plan_type117(w, o, e),
            Handler::TempHpRemove => crate::effect_last::plan_temporary_hit_points_removal(w, o, e),
            Handler::Type57Remove => crate::effect_last::plan_type57_removal(w, o, e),
            Handler::Type84Remove => crate::effect_last::plan_type84_removal(w, o, e),
            Handler::NegativeLevel => crate::effect_last::plan_negative_level(w, o, e, loading),
            Handler::Ultravision => crate::effect_last::plan_ultravision(w, o, e, loading),
            Handler::UltravisionRemove => crate::effect_last::plan_ultravision_removal(w, o, e),
            Handler::TrueSeeing => crate::effect_last::plan_true_seeing(w, o),
            Handler::TrueSeeingRemove => crate::effect_last::plan_true_seeing_removal(w, o, e),
            Handler::Move => crate::effect_spawn::plan_move(w, o, e),
            Handler::MoveRemove => crate::effect_spawn::plan_move_removal(w, o, e),
            Handler::Disarm => crate::effect_spawn::plan_disarm(w, o, e),
            Handler::ForceJump => crate::effect_spawn::plan_force_jump(w, o, e),
            Handler::ForceJumpLand => crate::effect_spawn::plan_force_jump_land(w, o, e),
            Handler::Summon => crate::effect_spawn::plan_summon(w, o, e, loading),
            Handler::PartyCreature => crate::effect_spawn::plan_party_creature(w, o, e),
        }
    }

    /// The handler whole: its plan, then the plan done.
    pub fn run<W: StateWorld + ?Sized>(self, w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<u32> {
        let plan = self.plan(w, o, e, loading)?;
        perform(w, &plan, e)
    }
}

/// OnEffectApplied's dispatch for the types here (None: not one of them).
pub fn on_apply<W: StateWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Option<Answer<u32>> {
    let kind = w.effect_type(e?);
    Some(Handler::of(kind, true)?.run(w, o, e, loading))
}

/// OnEffectRemoved's dispatch for the types here.
pub fn on_remove<W: StateWorld + ?Sized>(w: &mut W, o: Option<W::Object>, e: Option<W::Effect>) -> Option<Answer<u32>> {
    let kind = w.effect_type(e?);
    Some(Handler::of(kind, false)?.run(w, o, e, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handlers_are_the_tables_entries() {
        let (apply, remove) = crate::effect_small::handler_tables();
        for h in Handler::ALL {
            let (types, is_apply) = h.types();
            for &k in types {
                let table = if is_apply { apply } else { remove };
                assert_eq!(table[k as usize], h.address(), "{h:?} type {k}");
            }
        }
        // 41's and 42's removals are effect_handlers.rs's, as are silence's and
        // curse's; deaf has none.
        assert_eq!(remove[0x29], 0x5a1890);
        assert_eq!(remove[0x2a], 0x5a1c10);
        assert_eq!(remove[0x2e], 0x5a2e90);
        assert_eq!(remove[0x2d], 0x59f6f0);
        assert_eq!(remove[0x15], 0);
        for (kind, apply) in [(0x2e, false), (0x2d, false), (0x15, false)] {
            assert_eq!(Handler::of(kind, apply), None);
        }
    }

    #[test]
    fn the_fall_is_back_with_the_creator_in_front() {
        // Facing +x, creator ahead: back; behind or to the side: forward.
        assert_eq!(fall_animation([0.0; 3], [1.0, 0.0, 0.0], [5.0, 0.0, 0.0]), ANIMATION_FALL_BACK);
        assert_eq!(fall_animation([0.0; 3], [1.0, 0.0, 0.0], [-5.0, 0.0, 0.0]), ANIMATION_FALL_FORWARD);
        assert_eq!(fall_animation([0.0; 3], [1.0, 0.0, 0.0], [0.0, 5.0, 0.0]), ANIMATION_FALL_FORWARD);
        // 45 degrees is cos 0.70710677 >= 0.707: back; a little more is forward.
        assert_eq!(fall_animation([0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]), ANIMATION_FALL_BACK);
        assert_eq!(fall_animation([0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0002, 0.0]), ANIMATION_FALL_BACK);
        assert_eq!(fall_animation([0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.001, 0.0]), ANIMATION_FALL_FORWARD);
        // The creator on the creature: normalize's (1, 0, 0).
        assert_eq!(fall_animation([2.0, 3.0, 0.0], [1.0, 0.0, 0.0], [2.0, 3.0, 0.0]), ANIMATION_FALL_BACK);
        assert_eq!(fall_animation([2.0, 3.0, 0.0], [0.0, 1.0, 0.0], [2.0, 3.0, 0.0]), ANIMATION_FALL_FORWARD);
        // A NaN facing compares unordered: forward.
        assert_eq!(fall_animation([0.0; 3], [f32::NAN, 0.0, 0.0], [5.0, 0.0, 0.0]), ANIMATION_FALL_FORWARD);
    }

    #[test]
    fn the_knockdown_lasts_one_and_a_half_seconds_longer_in_float() {
        assert_eq!(f32::from_bits(knockdown_duration(3.0f32.to_bits())), 4.5);
        assert_eq!(knockdown_duration(0.1f32.to_bits()), ((0.1f32 as f64 + 1.5) as f32).to_bits());
        assert_ne!(knockdown_duration(0.1f32.to_bits()), (0.1f32 + 1.5f32).to_bits() ^ 1);
    }

    #[test]
    fn the_push_goes_away_from_the_pusher_in_floats() {
        // From (3, 4, 0) away from the origin: |d| = 5 exactly, the reciprocal 0.2f, the way
        // (0.6f, 0.8f, 0) (0.2f x 3 rounds to 0.6f, x 4 is exact). A distance of 0 is 5: 0.6f x 5
        // = 3 + 2^-23, half way between 3 and the next float (2^-22 apart), goes to the even
        // 3.0; 0.8f x 5 = 4 + 2^-24 rounds to 4.0. The facing is the way reversed (fchs: -0.0
        // for 0).
        let (target, facing) = push_target([3.0, 4.0, 0.0], [0.0; 3], 0.0);
        assert_eq!(target, [6.0, 8.0, 0.0]);
        assert_eq!(facing.map(f32::to_bits), [(-0.6f32).to_bits(), (-0.8f32).to_bits(), (-0.0f32).to_bits()]);
        // -0.0 is the default too (an ordered equal); a NaN distance isn't (unordered: kept).
        assert_eq!(push_target([3.0, 4.0, 0.0], [0.0; 3], -0.0).0, [6.0, 8.0, 0.0]);
        assert!(push_target([3.0, 4.0, 0.0], [0.0; 3], f32::NAN).0[0].is_nan());
        // A distance of 2 from (1, 0, 0) away from (0, 0, 0): (3, 0, 0).
        assert_eq!(push_target([1.0, 0.0, 0.0], [0.0; 3], 2.0).0, [3.0, 0.0, 0.0]);
        // The pusher on the creature: normalize's (1, 0, 0), so +x by the distance.
        assert_eq!(push_target([2.0, 2.0, 1.0], [2.0, 2.0, 1.0], 3.0).0, [5.0, 2.0, 1.0]);
    }

    #[test]
    fn the_ambient_states_follow_expected() {
        let pairs = [(6, 0xb), (4, 2), (0x12, 2), (0x13, 2), (7, 5), (9, 9), (0xc, 10), (0xd, 0xd), (0xa, 6), (8, 7), (3, 8), (5, 0xc), (0xe, 0xf), (0xf, 0x10), (0, 0), (1, 0), (2, 0), (0x10, 0), (0x11, 0)];
        for (held, state) in pairs {
            assert_eq!(ambient_for_state(held), state, "state {held:#x}");
        }
    }

    #[test]
    fn the_rows_match_expected() {
        assert_eq!(game_effects_row(8, 4), 0x13);
        assert_eq!(game_effects_row(8, 0xe), 0);
        assert_eq!(game_effects_row(0x14, 0), 0);
        assert_eq!(game_effects_row(0x12, 7), 1);
        assert_eq!(game_effects_row(100, 0), 0x11);
    }
}
