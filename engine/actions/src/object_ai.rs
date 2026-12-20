//! Beside them : the object's queue cleared
//! (ClearAllActions(1)), effect 30 applied to its area at its place (with an area), and its
//! destroy event (0xb) at once.
//!
//! - "Dead or dying" is asked in two orders. The object handlers (speak's and DoCommand's
//! neighbours) ask AsSWSCreature first, its and GetCurrentHitPoints(0) below 1, then
//! GetDead; WaitForEndOfRound and the encounter's destroy ask GetDead first; action 0x45 asks the
//! hit points first. Speak, SpeakStrRef and the sound action ask neither.
//! - Pause and resume fail through the facing hook (the virtual at 0xc0 with OBJECT_INVALID, as
//! AIActionDialogObject's refusal does); Wait and DoCommand fail with nothing called.
//! - The wait is `fistp` with the control word set to chop, of the float times the double 1000.0
//! (an exact product), compared as unsigned with SubtractWorldTimes' milliseconds since the head
//! action began.
//! - Speak's message carries the text, -1 and an empty string; the volume is the second
//! parameter's low byte for both speech handlers.
//! - The sound goes to each player whose game object's area is the object's (GetArea's pointers:
//! two objects without an area compare equal) and whose squared distance, the sum of the three
//! squares stored as a float, is not above 1000 * 1000 (stored as a float).
//! - Appear and disappear play 0x274f / 0x274e for two seconds (the milliseconds since the head
//! action began below 2000), then a creature stands (speed 1.0, animation 0x2711); the speed is
//! the object's.

use crate::animation::AnimWorld;
use crate::field::Field;
use crate::interact::{Call, Checked, Decline, INVALID, InteractWorld, Node, Outcome, dying, event_kind};

/// The fields these handlers write.
pub mod field {
    use crate::field::Field;
    /// CSWSObject : the conversation the object paused (AIActionPauseDialog 1, resume 0).
    pub const DIALOG_PAUSED: Field = Field::creature(0x50);
    /// CSWSObject : the animation speed (a float).
    pub const ANIMATION_SPEED: Field = Field::creature(0xdc);
    /// CSWSObject : the object takes commands.
    pub const COMMANDABLE: Field = Field::creature(0xec);
    /// CSWSCreature (a byte): action 0x45's state (1 while it runs, 0xff when done).
    pub const BYTE_110C: Field = Field::creature_byte(0x110c);
    /// CSWSCreature : bit 2 (4) set while the creature's conversation is paused.
    pub const FLAGS_1124: Field = Field::creature(0x1124);
    /// CSWSCreature : an encounter's creature left its encounter's count.
    pub const LEFT_ENCOUNTER: Field = Field::creature(0x114c);
}

/// The animations AIActionAppear and AIActionDisappear play, and the stance they end in.
pub const ANIMATION_APPEAR: u32 = 0x274f;
pub const ANIMATION_DISAPPEAR: u32 = 0x274e;
pub const ANIMATION_STAND: u32 = 0x2711;
/// How long they play (ms).
pub const APPEAR_MS: u32 = 2000;
/// When an encounter's creature is destroyed after its action (ms).
pub const DESTROY_SELF_MS: u32 = 5000;
/// The sound action's reach: 1000 * 1000.
pub const SOUND_REACH_SQUARED: f32 = 1_000_000.0;

/// What the objects' own handlers read beyond `AnimWorld`, in the game's terms.
pub trait ObjectAiWorld: AnimWorld {
    fn action_started(&mut self) -> Checked<(u32, u32)>;
    /// CServerExoApp::GetSWSMessage is there.
    fn has_message(&mut self) -> Checked<bool>;
    /// CServerExoApp::GetPlayerList's players in its order: each player's id (CSWSPlayer +4) and
    /// its game object's id (CSWSPlayer::GetGameObject; None without one).
    fn players(&mut self) -> Checked<Vec<(u32, Option<u32>)>>;
    fn round_active(&mut self, id: u32) -> Checked<u32>;
    /// CSWSCombatRound::GetSpellActionPending on the creature's round.
    fn spell_pending(&mut self, id: u32) -> Checked<u32>;
    /// CServerExoApp::GetEncounterByGameObjectID: the encounter's id
    /// None when there is none.
    fn encounter_of(&mut self, id: u32) -> Checked<Option<u32>>;
    /// The creature's stats (a float).
    fn stats_88(&mut self, id: u32) -> Checked<f32>;
    /// A field of the object `id` (`Base::Creature`: the object's own), at its width.
    fn object_field(&mut self, id: u32, field: Field) -> Checked<u32>;
    /// on the object's queue: how many actions it holds (the running one
    /// is off it).
    fn queue_length(&mut self, id: u32) -> Checked<u32>;
}

/// The object handlers' "dead or dying": AsSWSCreature, a party member below 1 hit
/// point, then GetDead.
fn object_down<W: InteractWorld + ?Sized>(world: &mut W, me: u32) -> Checked<bool> {
    let down = world.creature(me)?.is_some() && dying(world, me)?;
    Ok(world.dead(me)? || down)
}

/// GetDead first, then a party member below 1 hit point (WaitForEndOfRound, the encounter's
/// destroy).
fn dead_then_dying<W: InteractWorld + ?Sized>(world: &mut W, me: u32) -> Checked<bool> {
    if world.dead(me)? {
        return Ok(true);
    }
    dying(world, me)
}

/// and SetActivity(1, 0, 0) on a creature (the speech handlers' and resume's).
fn stand_to_talk<W: InteractWorld + ?Sized>(world: &mut W, me: u32) -> Checked<()> {
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    world.call(Call::SetActivity { id: me, flags: 1, on: 0, extra: 0 })
}

pub fn ai_action_pause_dialog<W: ObjectAiWorld + ?Sized>(world: &mut W) -> Checked<Outcome> {
    let me = world.actor();
    if object_down(world, me)? {
        world.call(Call::FacingHook(INVALID))?;
        return crate::interact::refuse(world, 0x5d960e, "AIActionPauseDialog: the object is dead (GetDead) or a creature that is a party member below 1 hit point");
    }
    world.call(Call::Store { id: me, field: field::DIALOG_PAUSED, value: 1 })?;
    if world.creature(me)?.is_some() {
        world.call(Call::Bits { id: me, field: field::FLAGS_1124, mask: 4, on: true })?;
    }
    Ok(Outcome::Complete)
}

pub fn ai_action_resume_dialog<W: ObjectAiWorld + ?Sized>(world: &mut W) -> Checked<Outcome> {
    let me = world.actor();
    if object_down(world, me)? {
        world.call(Call::FacingHook(INVALID))?;
        return crate::interact::refuse(world, 0x5d972e, "AIActionResumeDialog: the object is dead (GetDead) or a creature that is a party member below 1 hit point");
    }
    world.call(Call::Store { id: me, field: field::DIALOG_PAUSED, value: 0 })?;
    if world.creature(me)?.is_some() {
        world.call(Call::ResetActivity { id: me, n: 2 })?;
        world.call(Call::Bits { id: me, field: field::FLAGS_1124, mask: 4, on: false })?;
        world.call(Call::SetActivity { id: me, flags: 1, on: 0, extra: 0 })?;
    }
    Ok(Outcome::Complete)
}

/// CSWSObject::AIActionSpeakStrRef: the strref (word 0) to the players
/// at the volume (word 1's low byte). Done.
pub fn ai_action_speak_strref<W: ObjectAiWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    if world.creature(me)?.is_some() {
        stand_to_talk(world, me)?;
    }
    let strref = node.word(0);
    let volume = node.word(1) as u8;
    world.call(Call::ChatStrRef { volume, id: me, strref })?;
    Ok(Outcome::Complete)
}

/// CSWSObject::AIActionSpeak: the text (string 0) to the players at the
/// volume (word 1's low byte). Done.
pub fn ai_action_speak<W: ObjectAiWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    if world.creature(me)?.is_some() {
        stand_to_talk(world, me)?;
    }
    let text = node.text(0).to_vec();
    let volume = node.word(1) as u8;
    world.call(Call::ChatMessage { volume, id: me, text })?;
    Ok(Outcome::Complete)
}

/// CSWSObject::AIActionDoCommand: the situation (word 0) runs for the
/// object and the node lets go of it.
pub fn ai_action_do_command<W: ObjectAiWorld + ?Sized>(world: &mut W) -> Checked<Outcome> {
    let me = world.actor();
    if object_down(world, me)? {
        return crate::interact::refuse(world, 0x5d9a57, "AIActionDoCommand: the object is dead (GetDead) or a creature that is a party member below 1 hit point");
    }
    world.call(Call::RunSituation { id: me })?;
    world.call(Call::NodeWrite { offset: 0x38, value: 0, bytes: 4 })?;
    Ok(Outcome::Complete)
}

pub fn ai_action_set_commandable<W: ObjectAiWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    if object_down(world, me)? {
        return crate::interact::refuse(world, 0x5e0ef3, "AIActionSetCommandable: the object is dead (GetDead) or a creature that is a party member below 1 hit point");
    }
    world.call(Call::Store { id: me, field: field::COMMANDABLE, value: node.word(0) })?;
    Ok(Outcome::Complete)
}

/// The wait in milliseconds: `fistp` (the control word set to chop) of `seconds * 1000.0`, the
/// low word of the 64-bit integer. The product is exact in an x87 register (a float's 24 bits
/// times 1000's 10) and in a double; out of range is the integer indefinite.
pub fn wait_ms(seconds: f32) -> u32 {
    let v = seconds as f64 * 1000.0;
    let wide: i64 = if v.is_nan() || v.abs() >= 2f64.powi(63) { i64::MIN } else { v.trunc() as i64 };
    wide as u32
}

/// CSWSObject::AIActionWait: still waiting until the seconds (float 0)
/// have passed since the head action began.
pub fn ai_action_wait<W: ObjectAiWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    if object_down(world, me)? {
        return crate::interact::refuse(world, 0x5d9b27, "AIActionWait: the object is dead (GetDead) or a creature that is a party member below 1 hit point");
    }
    let wait = wait_ms(node.float(0));
    let now = world.timer_time()?;
    let started = world.action_started()?;
    // A start after now leaves SubtractWorldTimes' outputs uninitialized.
    let waited = world.subtract_times(now, started)?.ok_or(Decline)?.1;
    Ok(if waited < wait { Outcome::InProgress } else { Outcome::Complete })
}

/// The squared length the sound action compares: x² + y², then + z², stored as a float.
pub fn sound_distance_squared(d: [f32; 3]) -> f32 {
    let (x, y, z) = (d[0] as f64, d[1] as f64, d[2] as f64);
    (x * x + y * y + z * z) as f32
}

/// The play-sound action: the sound (string 0) goes to
/// every player in reach. Done.
pub fn ai_action_play_sound<W: ObjectAiWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    let sound = node.text(0).to_vec();
    let message = world.has_message()?;
    let mine = world.object(me)?.ok_or(Decline)?;
    for (player, object) in world.players()? {
        let Some(id) = object else { continue };
        let Some(theirs) = world.object(id)? else { continue };
        if theirs.area != mine.area {
            continue;
        }
        let d = crate::interact::sub(theirs.position, mine.position);
        if sound_distance_squared(d) <= SOUND_REACH_SQUARED && message {
            world.call(Call::SoundMessage { player, id: me, sound: sound.clone() })?;
        }
    }
    Ok(Outcome::Complete)
}

/// CSWSCreature::AIActionWaitForEndOfRound: still running while the
/// creature's round is active and no spell action is pending on it.
pub fn ai_action_wait_for_end_of_round<W: ObjectAiWorld + ?Sized>(world: &mut W) -> Checked<Outcome> {
    let me = world.actor();
    if dead_then_dying(world, me)? {
        return crate::interact::refuse(world, 0x5d0c61, "AIActionWaitForEndOfRound: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    if world.round_active(me)? == 1 && world.spell_pending(me)? == 0 {
        return Ok(Outcome::InProgress);
    }
    Ok(Outcome::Complete)
}

/// CSWSCreature::AIActionAppear and AIActionDisappear (action
/// 0x35): the animation for two seconds, then a creature stands.
pub fn ai_action_appear<W: ObjectAiWorld + ?Sized>(world: &mut W, disappear: bool) -> Checked<Outcome> {
    let me = world.actor();
    let now = world.timer_time()?;
    let started = world.action_started()?;
    let since = world.subtract_times(now, started)?.ok_or(Decline)?.1;
    if since < APPEAR_MS {
        world.call(Call::Store { id: me, field: field::ANIMATION_SPEED, value: 1.0f32.to_bits() })?;
        let animation = if disappear { ANIMATION_DISAPPEAR } else { ANIMATION_APPEAR };
        world.call(Call::SetAnimation { id: me, animation })?;
        return Ok(Outcome::InProgress);
    }
    if world.creature(me)?.is_some() {
        world.call(Call::Store { id: me, field: field::ANIMATION_SPEED, value: 1.0f32.to_bits() })?;
        world.call(Call::SetAnimation { id: me, animation: ANIMATION_STAND })?;
    }
    Ok(Outcome::Complete)
}

/// CSWSCreature::AIActionEncounterCreatureDestroySelf: out of its
/// encounter's count, destroyed 5 s later, no more commands.
pub fn ai_action_encounter_destroy_self<W: ObjectAiWorld + ?Sized>(world: &mut W) -> Checked<Outcome> {
    let me = world.actor();
    if dead_then_dying(world, me)? {
        return crate::interact::refuse(world, 0x5bd111, "AIActionEncounterCreatureDestroySelf: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    if let Some(encounter) = world.encounter_of(me)? {
        let rating = world.stats_88(me)?;
        world.call(Call::EncounterRemove { encounter, rating })?;
        world.call(Call::Store { id: me, field: field::LEFT_ENCOUNTER, value: 1 })?;
    }
    world.call(Call::EventAfter { ms: DESTROY_SELF_MS, caller: me, object: me, kind: event_kind::DESTROY_OBJECT, script: None })?;
    world.call(Call::Store { id: me, field: field::COMMANDABLE, value: 0 })?;
    Ok(Outcome::Complete)
}

/// The effect applies to the area: type 30, subtype bits 0
pub const AREA_EFFECT_KIND: u16 = 30;

/// : ClearAllActions(1), effect 30 on the area at the object's place
/// and facing (only with an area), the destroy event (0xb) from and to the object at once.
pub fn clear_and_destroy<W: ObjectAiWorld + ?Sized>(world: &mut W) -> Checked<()> {
    let me = world.actor();
    world.call(Call::ClearAllActions { id: me, flag: 1 })?;
    let o = world.object(me)?.ok_or(Decline)?;
    if o.area != INVALID {
        world.call(Call::AreaEffect { id: me, kind: AREA_EFFECT_KIND, subtype: 0, position: o.position, facing: o.facing })?;
    }
    world.call(Call::Event { caller: me, object: me, kind: event_kind::DESTROY_OBJECT, script: None, absolute: false })
}

pub fn ai_action_45<W: ObjectAiWorld + ?Sized>(world: &mut W) -> Checked<Outcome> {
    let me = world.actor();
    let down = dying(world, me)?;
    if world.dead(me)? || down {
        return crate::interact::refuse(world, 0x5d2f04, "action 0x45: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    world.call(Call::ResetActivity { id: me, n: 2 })?;
    if world.object_field(me, field::BYTE_110C)? != 1 {
        world.call(Call::Store { id: me, field: field::BYTE_110C, value: 1 })?;
        world.call(Call::ResetAmbient { id: me })?;
        return Ok(Outcome::InProgress);
    }
    if world.queue_length(me)? <= 1 {
        return Ok(Outcome::InProgress);
    }
    world.call(Call::Store { id: me, field: field::BYTE_110C, value: 0xff })?;
    world.call(Call::ResetAmbient { id: me })?;
    Ok(Outcome::Complete)
}
