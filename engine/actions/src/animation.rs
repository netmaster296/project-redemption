//! The node: the animation (word 0), its speed (float, 1), its duration in seconds (float, 2)
//! a first-run flag (3), a "sound played" flag (4) and the sound's delay in ms (5). A run:
//! - an object that is dead, or a creature that is a party member below 1 hit point, fails
//! - the first run (word 3 is 1) notes the world timer's time in the object ( day
//! time of day) and clears the flag; for the player's creature the animations that have a
//! sound (0x2790 and 0x2793 the lock pick, 0x2794 0x2796 0x2797 0x279d the mine disarm, 0x279c
//! the mine arm, 0x28bd the door saber) set the delay (250 ms, 750 ms, and 0 for the saber)
//! and the other animations set the sound played
//! - the time since it began is the world timer's now less the stored time (a start after now
//! is the engine's uninitialized outputs: declined)
//! - with a duration of 30 s or more the same animation at the same speed queued right behind
//! is taken off and deleted, as many as follow one another
//! - the length is 1000 ms; with a client object the animation's length when above 0, and
//! whether it is fire-and-forget; over the speed's magnitude unless that is 0; a duration above
//! 0 s replaces it with the seconds * 1000 unless the animation is fire-and-forget
//! - once the delay has passed the sound plays once (PlayOneShotSound, resref by the table above)
//! and the flag is set
//! - the length is truncated (the engine sets the FPU to chop; 64 bits, the low word compared):
//! under it the speed is written, the animation set (virtual 0x7c) and the action goes
//! on (1); at or over it a creature has its speed set to 1.0 and its animation to 0x2711 (the
//! ready stance), and the action is done (2).

use crate::interact::{Call, Checked, Decline, InteractWorld, Node, Outcome, dying, kind};

const LOCK_PICK: &[u8] = b"gui_lockpick";
const DOOR_SABER: &[u8] = b"gui_doorsaber";
const MINE_DISARM: &[u8] = b"gui_minedisarm";
const MINE_ARM: &[u8] = b"gui_minearm";
/// The animation set when a creature's animation ends.
pub const READY: u32 = 0x2711;

/// What AIActionPlayAnimation reads beyond `InteractWorld`.
pub trait AnimWorld: InteractWorld {
    /// GetWorldTimer's GetWorldTime: (calendar day, time of day).
    fn timer_time(&mut self) -> Checked<(u32, u32)>;
    /// GetWorldTimer's SubtractWorldTimes(a, b): (days, ms), None when `a` is earlier.
    fn subtract_times(&mut self, a: (u32, u32), b: (u32, u32)) -> Checked<Option<(u32, u32)>>;
    fn animation_start(&mut self) -> Checked<(u32, u32)>;
    /// The object's client object's GetAnimationLength(animation) (as the float it is stored in)
    /// and AnimationFireAndForget(animation); None without a client object.
    fn client_animation(&mut self, animation: u16) -> Checked<Option<(f32, i32)>>;
    /// The running object's queue, head first, after the running node was taken off: each
    /// node's type and its first two words.
    fn queued(&mut self) -> Checked<Vec<(u32, u32, u32)>>;
    /// AsSWSCreature of the object is there.
    fn is_creature(&mut self) -> Checked<bool>;
}

/// The sound the animation plays, None for the others.
pub fn sound_of(animation: i32) -> Option<&'static [u8]> {
    match animation {
        0x2790 | 0x2793 => Some(LOCK_PICK),
        0x2794 | 0x2796 | 0x2797 | 0x279d => Some(MINE_DISARM),
        0x279c => Some(MINE_ARM),
        0x28bd => Some(DOOR_SABER),
        _ => None,
    }
}

/// The delay (ms) a first run of the player's animation sets, None when the animation sets the
/// sound played instead.
pub fn delay_of(animation: i32) -> Option<u32> {
    match animation {
        0x2790 | 0x2793 => Some(0xfa),
        0x2794 | 0x2796 | 0x2797 | 0x279c | 0x279d => Some(0x2ee),
        0x28bd => Some(0),
        _ => None,
    }
}

/// `fistp` with the control word set to chop, as the engine does it, the low 32 bits: out of
/// range answers the integer indefinite.
pub fn chop_low(length: f32) -> u32 {
    let v = length as f64;
    let wide: i64 = if v.is_nan() || v.abs() >= 2f64.powi(63) { i64::MIN } else { v.trunc() as i64 };
    wide as u32
}

/// CSWSObject::AIActionPlayAnimation.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn ai_action_play_animation<W: AnimWorld + ?Sized>(world: &mut W, node: &Node) -> Checked<Outcome> {
    let me = world.actor();
    let creature = world.is_creature()?;
    let dying = creature && dying(world, me)?;
    if world.dead(me)? || dying {
        return crate::interact::refuse(world, 0x5d9e6a, "AIActionPlayAnimation: the creature is dead (GetDead) or a party member below 1 hit point (GetCurrentHitPoints(0))");
    }
    let animation = node.int(0);
    let speed = node.float(1);
    let seconds = node.float(2);
    let mut first = node.int(3);
    let mut played = node.word(4);
    let mut delay = node.word(5);
    let animation16 = animation as u16;
    let now = world.timer_time()?;
    if first == 1 {
        world.call(Call::SetAnimationStart { id: me, day: now.0, time: now.1 })?;
        first = 0;
        world.call(Call::NodeWrite { offset: 0x44, value: first as u32, bytes: 4 })?;
        if world.player_creature()? == Some(me) {
            match delay_of(animation) {
                Some(ms) => delay = ms,
                None => {
                    played = 1;
                    world.call(Call::NodeWrite { offset: 0x48, value: played, bytes: 4 })?;
                }
            }
            world.call(Call::NodeWrite { offset: 0x4c, value: delay, bytes: 4 })?;
        }
    }
    let started = world.animation_start()?;
    let elapsed = world.subtract_times(now, started)?.ok_or(Decline)?.1;
    if seconds >= 30.0 {
        let queue = world.queued()?;
        for &(k, w0, w1) in &queue {
            if k == kind::PLAY_ANIMATION && w0 as i32 == animation && f32::from_bits(w1) == speed {
                world.call(Call::DeleteQueuedNode { id: me })?;
            } else {
                break;
            }
        }
    }
    let mut length = 1000.0f32;
    let mut fire = 0;
    let magnitude = (speed as f64).abs() as f32;
    if let Some((client_length, fire_and_forget)) = world.client_animation(animation16)? {
        if 0.0 < client_length {
            length = client_length;
        }
        fire = fire_and_forget;
    }
    if !(magnitude == 0.0) {
        length = (length as f64 / magnitude as f64) as f32;
    }
    if seconds > 0.0 && fire == 0 {
        length = (seconds as f64 * 1000.0) as f32;
    }
    if played == 0 && !(delay > elapsed) {
        played = 1;
        world.call(Call::NodeWrite { offset: 0x48, value: played, bytes: 4 })?;
        if let Some(name) = sound_of(animation) {
            world.call(Call::PlayOneShot { name: name.to_vec() })?;
        }
    }
    if elapsed < chop_low(length) {
        world.call(Call::SetAnimationSpeed { id: me, speed })?;
        world.call(Call::SetAnimation { id: me, animation: animation16 as u32 })?;
        return Ok(Outcome::InProgress);
    }
    if creature {
        world.call(Call::SetAnimationSpeed { id: me, speed: 1.0 })?;
        world.call(Call::SetAnimation { id: me, animation: READY })?;
    }
    Ok(Outcome::Complete)
}
