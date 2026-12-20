//! Action queues: the action types CSWSObject::RunActions
//! dispatches, how AddAction numbers an action's group, what GetCurrentAction makes of a
//! queue, and the tables the Action* handlers map their arguments through. legacy-hook's
//! planners (world/actions.rs) and tsl-sim's queue (sim/src/actions.rs) both use these.

/// AddAction's group argument: a new group, or the object's current
/// group. Anything else is the group itself.
pub const GROUP_NEW: u16 = 0xffff;
pub const GROUP_CURRENT: u16 = 0xfffe;

/// GetCurrentAction's answers for an object without a queue and for an empty one.
pub const ACTION_INVALID: i32 = 0xffff;
pub const ACTION_QUEUE_EMPTY: i32 = 0xfffe;

/// The action types (CSWSObjectActionNode +0), as RunActions' switch has their handlers.
pub mod kind {
    pub const MOVE_TO_POINT: u32 = 0x01;
    pub const CHECK_MOVE_TO_OBJECT: u32 = 0x02;
    pub const CHECK_MOVE_AWAY_FROM_OBJECT: u32 = 0x03;
    pub const CHECK_INTER_AREA_PATHFINDING: u32 = 0x04;
    pub const JUMP_TO_POINT: u32 = 0x05;
    pub const PLAY_ANIMATION: u32 = 0x06;
    pub const PICK_UP_ITEM: u32 = 0x07;
    pub const EQUIP_ITEM: u32 = 0x08;
    pub const DROP_ITEM: u32 = 0x09;
    pub const CHECK_MOVE_TO_POINT: u32 = 0x0a;
    pub const UNEQUIP_ITEM: u32 = 0x0b;
    pub const ATTACK: u32 = 0x0c;
    pub const SPEAK: u32 = 0x0e;
    pub const CAST_SPELL: u32 = 0x0f;
    pub const WAIT_FOR_END_OF_ROUND: u32 = 0x10;
    pub const CHECK_MOVE_TO_OBJECT_RADIUS: u32 = 0x11;
    pub const CHECK_MOVE_TO_POINT_RADIUS: u32 = 0x12;
    pub const CHANGE_FACING_OBJECT: u32 = 0x13;
    pub const OPEN_DOOR: u32 = 0x14;
    pub const CLOSE_DOOR: u32 = 0x15;
    pub const ORIENT_CAMERA: u32 = 0x16;
    pub const PLAY_SOUND: u32 = 0x17;
    pub const DIALOG_OBJECT: u32 = 0x18;
    pub const WAIT: u32 = 0x1e;
    pub const PAUSE_DIALOG: u32 = 0x1f;
    pub const RESUME_DIALOG: u32 = 0x20;
    pub const SPEAK_STRREF: u32 = 0x21;
    pub const GIVE_ITEM: u32 = 0x22;
    pub const TAKE_ITEM: u32 = 0x23;
    pub const ENCOUNTER_DESTROY_SELF: u32 = 0x24;
    pub const DO_COMMAND: u32 = 0x25;
    pub const UNLOCK_OBJECT: u32 = 0x26;
    pub const LOCK_OBJECT: u32 = 0x27;
    pub const USE_OBJECT: u32 = 0x28;
    pub const REST: u32 = 0x2a;
    pub const CHECK_MOVE_AWAY_FROM_LOCATION: u32 = 0x2c;
    pub const RANDOM_WALK: u32 = 0x2d;
    pub const ITEM_CAST_SPELL: u32 = 0x2e;
    pub const SET_COMMANDABLE: u32 = 0x2f;
    pub const JUMP_TO_OBJECT: u32 = 0x30;
    pub const CHANGE_FACING_POINT: u32 = 0x31;
    pub const COUNTER_SPELL: u32 = 0x32;
    pub const DRIVE: u32 = 0x33;
    pub const APPEAR: u32 = 0x34;
    pub const DISAPPEAR: u32 = 0x35;
    pub const HEAL: u32 = 0x38;
    pub const ENTER_LIMBO: u32 = 0x3c;
    pub const FOLLOW_LEADER: u32 = 0x3d;
    pub const BARK_STRING: u32 = 0x3e;
    pub const COMBAT: u32 = 0x3f;
    pub const CHECK_MOVE_TO_FOLLOW_RADIUS: u32 = 0x40;
    pub const SURRENDER: u32 = 0x41;
    pub const FOLLOW_OWNER: u32 = 0x46;
    pub const SWITCH_WEAPONS: u32 = 0x47;
}

/// What a handler answers RunActions: 1 still running (the action goes back to
/// the head and the object's actions stop for this update), 2 done and 3 failed (the action
/// is deleted, and the next one runs), 4 to the back of the queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    InProgress = 1,
    Complete = 2,
    Failed = 3,
    Requeue = 4,
}

/// : after one of these (a jump, a move to a point, a drive) RunActions stops for
/// this update even when it is done.
pub fn ends_update(kind: u32) -> bool {
    matches!(kind, kind::JUMP_TO_POINT | kind::JUMP_TO_OBJECT | kind::MOVE_TO_POINT | kind::DRIVE)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Groups {
    pub counter: u16,
    pub current: u16,
}

impl Groups {
    /// The group AddAction gives an action added with `arg`: a new group is the counter, which
    /// counts on (0xffff becomes 0) and is the current group from then on (GetNewGroupId
    /// ); GROUP_CURRENT is the current group; anything else is itself. Also whether
    /// the counter moved.
    pub fn take(&mut self, arg: u16) -> (u16, bool) {
        match arg {
            GROUP_NEW => {
                let id = self.counter;
                self.counter = self.counter.wrapping_add(1);
                if self.counter == GROUP_NEW {
                    self.counter = 0;
                }
                self.current = id;
                (id, true)
            }
            GROUP_CURRENT => (self.current, false),
            g => (g, false),
        }
    }
}

/// (the action types a script can see) and table: game action
/// type → ACTION_* constant.
pub const SCRIPT_ACTIONS: [(u32, i32); 32] = [
    (1, 0), (7, 1), (9, 2), (12, 3), (15, 4), (20, 5), (21, 6), (24, 7), (25, 8), (26, 9), (27, 10), (28, 11),
    (29, 12), (30, 36), (38, 13), (39, 14), (40, 15), (41, 16), (42, 17), (43, 18), (46, 19), (50, 31), (54, 34),
    (55, 35), (56, 33), (61, 38), (63, 39), (67, 40), (68, 41), (69, 42), (70, 43), (71, 44),
];

/// The ACTION_* constant scripts see for a game action type, if they see it.
pub fn script_action(kind: u32) -> Option<i32> {
    SCRIPT_ACTIONS.iter().find(|&&(k, _)| k == kind).map(|&(_, v)| v)
}

/// GetCurrentAction over a queue given as (type, group) head first: over the head's
/// group, the last action a script can see; ACTION_QUEUE_EMPTY for an empty queue
/// ACTION_INVALID when the group has none a script sees.
pub fn current_action(queue: impl IntoIterator<Item = (u32, u16)>) -> i32 {
    let mut queue = queue.into_iter();
    let Some((first, group)) = queue.next() else { return ACTION_QUEUE_EMPTY };
    let mut value = script_action(first).unwrap_or(ACTION_INVALID);
    for (kind, g) in queue {
        if g != group {
            break;
        }
        if let Some(v) = script_action(kind) {
            value = v;
        }
    }
    value
}

/// ActionSpeakString's volume: 3 for whisper (1), 2 shout (2), 0xd silent talk
/// (3), 0xe silent shout (4), else 1 (talk).
pub fn speak_volume(volume: i32) -> i32 {
    match volume {
        1 => 3,
        2 => 2,
        3 => 0xd,
        4 => 0xe,
        _ => 1,
    }
}

/// ActionSpeakStringByStrRef's volume: 10 for whisper (1), 9 shout (2), else 8.
pub fn speak_strref_volume(volume: i32) -> i32 {
    match volume {
        1 => 10,
        2 => 9,
        _ => 8,
    }
}

/// The "ready" animation the handlers fall back to.
pub const ANIMATION_READY: i32 = 10000;

/// ActionPlayAnimation's creature animations 0..=124 (the jump table at, indexed
/// through ): the model animation, or None for 112 (which looks the appearance's model
/// type up in a 2DA). 42 stays as it is; the gaps are 10000. Above 10000 the animation less
/// 10000.
pub fn creature_animation(animation: i32) -> Option<i32> {
    const TABLE: [i32; 47] = [
        0x2710, 0x2744, 0x272e, 0x2730, 0x2731, 0x2736, 0x2737, 0x2738, 0x2739, 0x273a, 0x274b, 0x274c, 0x2749, 0x274a, 0x2788,
        0x2789, 0x278a, 0x278b, 0x278c, 0x2711, 0x2786, 0x2727, 0x2799, 0x279b, 0x27a7, 0x27a8, 0x2716, 0x27aa, 0x27ab, 0x27b0,
        0x27ac, 0x27b3, 0x27b4, 0x27b5, 0x2790, 0x28b2, 0x28b8, 0x28b9, 0x28ba, 0x28bb, 0x28bc, 0x28ae, 42, 0x2726, 0x2795, 0x27a6,
        0x28b3,
    ];
    if animation > ANIMATION_READY {
        return Some(animation - ANIMATION_READY);
    }
    Some(match animation as u32 {
        a @ 0..=46 => TABLE[a as usize],
        100 => 0x2745,
        101 => 0x2746,
        102 => 0x2747,
        103 => 0x2748,
        104 => 0x2732,
        105 => 0x2733,
        106 => 0x272d,
        107 => 0x272c,
        108..=110 => 0x273c,
        112 => return None,
        113 => 0x278d,
        114 => 0x278e,
        115 => 0x278f,
        117 => 0x2791,
        118 => 0x2792,
        119 => 0x279e,
        120 => 0x27af,
        121 => 0x2721,
        122 => 0x2725,
        124 => 0x28ae,
        _ => ANIMATION_READY,
    })
}

/// A placeable's animations 200..=213; anything else 10000.
pub fn placeable_animation(animation: i32) -> i32 {
    const TABLE: [i32; 14] = [0x2759, 0x275a, 0x275b, 0x275c, 0x277a, 0x277b, 0x277c, 0x277e, 0x277f, 0x2780, 0x2781, 0x2782, 0x2783, 0x2784];
    match (animation as u32).wrapping_sub(200) {
        i @ 0..=13 => TABLE[i as usize],
        _ => ANIMATION_READY,
    }
}

/// Whether ActionPlayAnimation with a negative duration plays the animation at once rather than
/// doing nothing: the
/// looping and fire-and-forget ones (0..=46) and the model's own (above 10000). "Plays" is the
/// object's virtual 0x7c, SetAnimation, called with the mapped animation.
pub fn plays_now(animation: i32) -> bool {
    (0..=46).contains(&animation) || animation > ANIMATION_READY
}

/// CSWSCreature::AddMoveToPointAction's flags word: run (bit
/// 0), the client-side path flag (bit 1), a timeout other than 0.0 (bit 2, NaN too), the
/// shorten flag (bit 3), the formation (bits 4..6), bits 7..8, bit 9 and bit 10.
#[allow(clippy::too_many_arguments)]
pub fn move_flags(run: u32, client_path: u32, timeout: f32, shorten: u32, formation: u32, bits_7: u32, bit_9: u32, bit_10: u32) -> u32 {
    let mut flags = client_path << 1 | run;
    if timeout != 0.0 {
        flags |= 4;
    }
    flags |= (formation & 7) << 4 | shorten << 3;
    if bits_7 != 0 {
        flags |= (bits_7 & 3) << 7;
    }
    flags | (bit_10 & 1) << 10 | (bit_9 & 1) << 9
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_groups_count_up_and_skip_0xffff() {
        let mut g = Groups { counter: 0xfffe, current: 7 };
        let taken: Vec<u16> = [GROUP_CURRENT, GROUP_NEW, GROUP_CURRENT, GROUP_NEW, 0x1234].iter().map(|&a| g.take(a).0).collect();
        assert_eq!(taken, [7, 0xfffe, 0xfffe, 0, 0x1234]);
        assert_eq!(g, Groups { counter: 1, current: 0 });
    }

    #[test]
    fn current_action_is_the_last_visible_one_of_the_first_group() {
        assert_eq!(current_action([]), ACTION_QUEUE_EMPTY);
        // Move to point (0), then a wait (36) in the same group: the wait.
        assert_eq!(current_action([(1, 3), (0x1e, 3), (0x14, 4)]), 36);
        // A group with nothing a script sees.
        assert_eq!(current_action([(0x2d, 3), (0x14, 4)]), ACTION_INVALID);
        assert_eq!(current_action([(0x14, 3), (0x2d, 3)]), 5);
    }

    #[test]
    fn move_flags_pack_as_the_game_does() {
        assert_eq!(move_flags(1, 0, 0.0, 0, 0, 0, 0, 0), 1);
        assert_eq!(move_flags(0, 0, 30.0, 0, 0, 0, 0, 0), 4);
        assert_eq!(move_flags(0, 0, f32::NAN, 0, 0, 1, 0, 0), 4 | 0x80);
        assert_eq!(move_flags(1, 1, 0.0, 1, 2, 0, 1, 1), 1 | 2 | 8 | 0x20 | 0x200 | 0x400);
    }
}
