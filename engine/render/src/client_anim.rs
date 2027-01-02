//! - humanoid: CSWCCreatureAppearance::CreateSimple
//! makes it 1 when appearance.2da MODELTYPE's GetAnimType (an "S" in it 0xb, a "B"
//! 3, an "F" or "L" 2, else 0xb) is 2 or 3 and the string has no "L"; else 2. Humanoids play
//! the full set (pause1, walk, run...), the others the creature rows (cpause1, cwalk, crun).
//! - the weapon stance: by baseitems.2da
//! WeaponWield of the right hand's item (1 stun baton 1, 2 sword 2, 3 3, 4 5, 5 rifle 7, 6 9)
//! with an item in the left hand too 4 (WeaponWield 2) or 6 (4); empty hands 8; only a left
//! hand item 0.
//!
//! **Turning in place** (RotateCreatureToOrientation): a creature whose wanted direction is
//! more than 15° from its facing (the two Yaws subtracted without wrapping) while it shows the
//! pause, one of the other pauses (0x2736..0x273a, 0x27aa, 0x27ab, 0x272e) or ready (0x2711)
//! queues turnleft (row 367) when the direction is to its left (the cross product's z ≥ 0), else
//! turnright (368); a pause only for humanoids. Then the facing turns as motion.rs's Mover does.

use glam::Vec2;
use tsl_formats::twoda::TwoDA;

/// Server animation numbers the client maps.
pub mod ids {
    pub const PAUSE: u16 = 10000;
    pub const READY: u16 = 0x2711;
    pub const WALK: u16 = 0x2712;
    pub const WALK_BACK: u16 = 0x2713;
    pub const RUN: u16 = 0x2714;
    pub const HEAD_TURN_LEFT: u16 = 0x2745;
    pub const HEAD_TURN_RIGHT: u16 = 0x2746;
    pub const PAUSE_SCRATCH_HEAD: u16 = 0x2747;
    pub const PAUSE_BORED: u16 = 0x2748;
    pub const PAUSE_INJURED: u16 = 0x276c;
    pub const WALK_INJURED: u16 = 0x276d;
    pub const RUN_INJURED: u16 = 0x276e;
    pub const PAUSE2: u16 = 0x27a3;
    /// animations.2da rows played directly (below 1000 the number is the row).
    pub const TURN_LEFT: u16 = 0x16f;
    pub const TURN_RIGHT: u16 = 0x170;
}


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimSet {
    /// = 1: the full (humanoid) set.
    pub humanoid: bool,
    /// : the weapon stance.
    pub stance: u8,
    pub walk_only: bool,
    /// : a lightsaber in hand.
    pub saber: bool,
    /// : feat 207.
    pub unarmed_style: bool,
    /// low byte is not 0.
    pub powered: bool,
}

impl Default for AnimSet {
    /// A humanoid with empty hands.
    fn default() -> AnimSet {
        AnimSet { humanoid: true, stance: 8, walk_only: false, saber: false, unarmed_style: false, powered: false }
    }
}

/// CSWCCreatureAppearance::GetAnimType of an appearance.2da MODELTYPE.
pub fn anim_type(model_type: &str) -> u8 {
    if model_type.contains('S') {
        0xb
    } else if model_type.contains('B') {
        3
    } else if model_type.contains('F') || model_type.contains('L') {
        2
    } else {
        0xb
    }
}

/// CreateSimple's creature type: humanoid when GetAnimType is 2 or 3 and MODELTYPE has no "L".
pub fn humanoid(model_type: &str) -> bool {
    matches!(anim_type(model_type), 2 | 3) && !model_type.contains('L')
}

/// UpdateWeaponClass's stance from the hands' baseitems.2da WeaponWield (None: empty).
/// NOTE: in the engine, when both hands hold items, `WeaponWield` (and `WeaponType`)
/// are read from the **left** hand's base item, not the right hand's.
pub fn stance(right: Option<u8>, left: Option<u8>) -> u8 {
    match (right, left) {
        (None, None) => 8,
        (None, Some(_)) => 0,
        (Some(wield), None) => match wield {
            1 => 1,
            2 => 2,
            3 => 3,
            4 => 5,
            5 => 7,
            6 => 9,
            _ => 0,
        },
        (Some(_), Some(wield)) => match wield {
            2 => 4,
            4 => 6,
            _ => 0,
        },
    }
}

/// The base items that are lightsabers.
pub fn is_lightsaber(base_item: u32) -> bool {
    matches!(base_item, 8..=10)
}

/// CSWCAnimBase::ServerToClientAnimation: the animations.2da row a server animation number
/// plays (numbers it doesn't map are rows already). the game's branches as they are.
#[allow(clippy::if_same_then_else)]
pub fn server_to_client(id: u16, set: &AnimSet) -> u16 {
    let stance = set.stance;
    let c0 = i32::from(set.walk_only);
    let c4 = set.saber;
    let c8 = i32::from(set.unarmed_style);
    let powered = set.powered;
    let mut row = id;
    if set.humanoid {
        if id < 0x2820 {
            if id == 0x281f {
                row = 0x17f;
            } else {
                match id {
                    10000 | 0x27a5 => row = 6,
                    0x2711 | 0x27a4 => {
                        match stance {
                            1 => row = 0x5c,
                            2 => row = 0x85,
                            3 => row = 0xae,
                            4 => row = 0xd7,
                            5 => row = 0xdf,
                            6 => row = 0xed,
                            7 => row = 0xf5,
                            8 => {
                                row = if c8 == 0 { 0xf9 } else { 0x217 };
                            }
                            9 => row = 0xf5,
                            _ => {}
                        }
                    }
                    0x2712 | 0x2713 => {
                        if stance == 2 && powered {
                            row = 0x152;
                        } else if stance == 4 && powered {
                            row = 0x153;
                        } else if stance == 3 && powered {
                            row = 0x155;
                        } else if stance == 7 {
                            row = 0x154;
                        } else if stance == 9 {
                            row = 0x154;
                        } else {
                            row = 0;
                        }
                    }
                    0x2714 => {
                        if c0 == 0 {
                            if stance == 2 && powered {
                                row = 0x159;
                            } else if stance == 4 && powered {
                                row = 3;
                            } else if stance == 3 && powered {
                                row = 0x157;
                            } else if stance == 7 {
                                row = 0x156;
                            } else if stance == 9 {
                                row = 0x156;
                            } else {
                                row = 2;
                            }
                        } else {
                            row = 0;
                        }
                    }
                    0x2715 | 0x2717 => row = 0x55,
                    0x2716 => row = 0x51,
                    0x2718 => row = 0x53,
                    0x2719 | 0x277d => row = 300,
                    0x271b => row = 0x12e,
                    0x271c => row = 0x12d,
                    0x271e | 0x275d => row = 0x12f,
                    0x271f => row = 0x3e,
                    0x2720 => row = 0x40,
                    0x2721 => row = 0x3f,
                    0x2722 => row = 0x41,
                    0x2723 => row = 0x43,
                    0x2725 => row = 0x136,
                    0x2726 => row = 0x14d,
                    0x2727 => row = 0x4d,
                    0x272c => row = 0x21,
                    0x272d => row = 0x1f,
                    0x272e => row = 0x12,
                    0x2730 | 0x2731 => row = 0x18,
                    0x2732 => row = 0x10,
                    0x2733 => row = 0x13,
                    0x2736 => row = 0x19,
                    0x2737 => row = 0x1b,
                    0x2738 => row = 0x1a,
                    0x2739 => row = 0x1d,
                    0x273a => row = 0x1c,
                    0x273c => row = 0x11,
                    0x2744 => row = 7,
                    0x2745 => row = 0xb,
                    0x2746 => row = 10,
                    0x2747 => row = 0xc,
                    0x2748 => row = 0xd,
                    0x2749 => row = 0xe,
                    0x274a => row = 0xf,
                    0x274b => row = 0x28,
                    0x274c => row = 0x29,
                    0x274d => row = 0x46,
                    0x2756 => row = 0x25,
                    0x276c => row = 8,
                    0x276d => row = 1,
                    0x276e => {
                        row = if c0 == 0 { 4 } else { 1 };
                    }
                    0x2785 => row = 0x4b,
                    0x2786 => row = 0x10e,
                    0x2788 => row = 0x20,
                    0x2789 => row = 0x2c,
                    0x278a => row = 0x35,
                    0x278b => row = 0x36,
                    0x278c => row = 0x4a,
                    0x278d => row = 0x2b,
                    0x278e => row = 0x44,
                    0x278f => row = 0x26,
                    0x2790 => row = 0x2f,
                    0x2791 => row = 0x39,
                    0x2792 => row = 0x3a,
                    0x2793 => row = 0x30,
                    0x2794 | 0x279d => row = 0x33,
                    0x2795 => row = 5,
                    0x2796 => row = 0x2f,
                    0x2797 => row = 0x30,
                    0x2798 => row = 0x26,
                    0x2799 => row = 0x4c,
                    0x279a => row = 0x4e,
                    0x279b => row = 0x4f,
                    0x279c => row = 0x34,
                    0x279e => row = 0x15a,
                    0x27a1 => row = 0x163,
                    0x27a3 => row = 0x165,
                    0x27a6 => row = 0x48,
                    0x27a7 => row = 0x167,
                    0x27a8 => row = 0x168,
                    0x27aa => row = 0x172,
                    0x27ab => row = 0x173,
                    0x27ac => row = 0x177,
                    0x27ad => {
                        match stance {
                            2 => row = 0x179,
                            3 => row = 0x17a,
                            4 => row = 0x178,
                            5 => row = 0x1d9,
                            6 => row = 0x1da,
                            7 => row = 0x1db,
                            9 => row = 0x1dc,
                            _ => {}
                        }
                    }
                    0x27ae => {
                        match stance {
                            2 => row = 0x84,
                            3 => row = 0xad,
                            4 => row = 0xd6,
                            5 => row = 0xde,
                            6 => row = 0xec,
                            7 => row = 0xf4,
                            9 => row = 0xf4,
                            _ => {}
                        }
                    }
                    0x27af => row = 0x22,
                    0x27b0 => row = 0x23,
                    0x27b1 => row = 0x47,
                    0x27b2 => row = 0x45,
                    0x27b3 => row = 0x180,
                    0x27b4 => row = 0x181,
                    0x27b5 => row = 0x33,
                    0x27eb | 0x27ec => row = 0x55,
                    0x27ed => row = 0x50,
                    0x27ee => row = 0x52,
                    0x27ef => row = 0x17d,
                    0x27f0 => row = 0x17e,
                    0x27fd | 0x27fe => row = 0x17,
                    0x2806 => {
                        match stance {
                            1 => row = 0x5b,
                            2 => row = 0x84,
                            3 => row = 0xad,
                            4 => row = 0xd6,
                            5 => row = 0xde,
                            6 => row = 0xec,
                            7 => row = 0xf4,
                            8 => {
                                row = if c8 == 0 { 0x175 } else { 0x216 };
                            }
                            9 => row = 0xf4,
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        } else if id < 0x2af9 {
            if id == 11000 {
                row = 0x42;
            } else {
                match id {
                    0x283c => {
                        match stance {
                            2 => {
                                row = if !c4 { 0x1c7 } else { 0x6d };
                            }
                            3 => {
                                row = if !c4 { 0x1c7 } else { 0x96 };
                            }
                            4 => {
                                row = if !c4 { 0x1c7 } else { 0xbf };
                            }
                            8 => {
                                row = if c8 == 0 { 0x1c7 } else { 0x1ec };
                            }
                            _ => row = 0x1c7,
                        }
                    }
                    0x283d => {
                        match stance {
                            2 => {
                                row = if !c4 { 0x1c7 } else { 0x6e };
                            }
                            3 => {
                                row = if !c4 { 0x1c7 } else { 0x97 };
                            }
                            4 => {
                                row = if !c4 { 0x1c7 } else { 0xc0 };
                            }
                            8 => {
                                row = if c8 == 0 { 0x1c7 } else { 0x1ed };
                            }
                            _ => row = 0x1c7,
                        }
                    }
                    0x283e => {
                        match stance {
                            2 => row = 0x7c,
                            3 => row = 0xce,
                            4 => row = 0xa5,
                            5 => row = 0xdc,
                            6 => row = 0xea,
                            7 => row = 0xf2,
                            8 => {
                                row = if c8 == 0 { 0x118 } else { 0x20e };
                            }
                            9 => row = 0xf2,
                            _ => {}
                        }
                    }
                    0x28a0 => row = 0x54,
                    0x28a1 => row = 0x73,
                    0x28a2 => row = 0x54,
                    0x28a3 => row = 0x1ce,
                    0x28a4 => row = 0x1cf,
                    0x28a5 => row = 0x1d0,
                    0x28a6 => row = 0x1d1,
                    0x28a7 => row = 0x1d2,
                    0x28a8 => row = 0x1d3,
                    0x28a9 => row = 0x1d4,
                    0x28aa => row = 0x1d5,
                    0x28ab => row = 0x1d6,
                    0x28ac => row = 0x1d7,
                    0x28ad => row = 0x1d8,
                    0x28ae => row = 0x1cd,
                    0x28af => row = 0x1cb,
                    0x28b0 => row = 0x1cc,
                    0x28b1 => row = 0x218,
                    0x28b2 => row = 0x1c9,
                    0x28b3 => row = 0x1ca,
                    0x28b8 => row = 0x13c,
                    0x28b9 => row = 0x13d,
                    0x28ba => row = 0x13e,
                    0x28bb => row = 0x13f,
                    0x28bc => row = 0x140,
                    0x28bd => {
                        if stance == 2 {
                            row = 0x185;
                        } else if stance == 3 {
                            row = 0x186;
                        } else if stance == 4 {
                            row = 0x187;
                        }
                    }
                    0x2903 => row = 0x22d,
                    0x2904 => row = 0x22e,
                    0x2905 => row = 0x230,
                    0x2907 => row = 0x231,
                    0x2908 => row = 0x232,
                    0x2909 => row = 0x233,
                    0x290a => row = 0x234,
                    0x290b => row = 0x235,
                    0x290c => row = 0x236,
                    0x290d => row = 0x237,
                    0x290e => row = 0x238,
                    0x290f => row = 0x239,
                    _ => {}
                }
            }
        } else if id == 0x2af9 {
            row = 0x219;
        } else if id == 0x2afa {
            row = 0x21a;
        }
    } else if id < 0x283f {
        if id == 0x283e {
            row = 0x118;
        } else {
            match id {
                10000 | 0x2747 | 0x2748 | 0x2749 | 0x274a | 0x276c | 0x27a5 => row = 0x100,
                0x2711 | 0x27a4 => row = 0x116,
                0x2712 | 0x2713 | 0x2764 => row = 0xfd,
                0x2714 => {
                    row = if c0 == 0 { 0xff } else { 0xfd };
                }
                0x2716 | 0x2718 | 0x27ac => row = 0x113,
                0x2719 | 0x277d => row = 300,
                0x271b => row = 0x12e,
                0x271c => row = 0x12d,
                0x271e | 0x275d => row = 0x118,
                0x271f => row = 0x17b,
                0x2720 => row = 0x17b,
                0x2725 => row = 0x136,
                0x2726 => row = 0x14d,
                0x2727 => row = 0x10c,
                0x272c => row = 0x107,
                0x272e | 0x27ab => row = 0x12,
                0x2736..=0x273a => row = 0x105,
                0x273c => row = 0x104,
                0x2744 => row = 0x101,
                0x2745 => row = 0x102,
                0x2746 => row = 0x103,
                0x275a => row = 299,
                0x276d => row = 0xfe,
                0x276e => {
                    row = if c0 == 0 { 0xff } else { 0xfd };
                }
                0x2785 => row = 0x10a,
                0x2786 => row = 0x10e,
                0x278c => row = 0x4a,
                0x278d => row = 0x2b,
                0x2790 | 0x2793 => row = 0x105,
                0x2791 | 0x2792 => row = 0x118,
                0x2795 => row = 0xfd,
                0x2799 => row = 0x10b,
                0x279a => row = 0x10d,
                0x279e => row = 0x15a,
                0x27a3 => row = 0x166,
                0x27a6 => row = 0x108,
                0x27a8 => row = 0x171,
                0x27aa => row = 0x174,
                0x27eb | 0x27ec => row = 0x110,
                0x27ed | 0x27ee => row = 0x112,
                0x27ef | 0x27f0 => row = 0x111,
                0x2806 => {
                    match stance {
                        1 => row = 0x5b,
                        2 => row = 0x84,
                        3 => row = 0xad,
                        4 => row = 0xd6,
                        5 => row = 0xde,
                        6 => row = 0xec,
                        7 => row = 0xf4,
                        9 => row = 0xf4,
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    } else if id < 0x28b1 {
        if id == 0x28b0 {
            row = 0x1cc;
        } else if id == 0x28a0 {
            row = 0x10f;
        } else if id == 0x28a1 {
            row = 0x73;
        } else if id == 0x28a2 {
            row = 0x10f;
        }
    } else if id == 0x28b1 {
        row = 0x118;
    } else if id == 11000 {
        row = 0x17c;
    } else if id == 0x2af9 {
        row = 0x219;
    } else if id == 0x2afa {
        row = 0x21a;
    }
    row
}

/// CSWCAnimBase::GetAnimationName: animations.2da's Name for the row `id` plays; a row
/// without one names the cutscene animations by number, the group's letters after it (1000.. "cut001",
/// 1200.. "cut001w", 1400.. "cut001l", 1600.. "cut001wl"), and otherwise (but for 0x2772) the pause's name.
pub fn animation_name(animations: &TwoDA, id: u16, set: &AnimSet) -> Option<String> {
    let named = |row: u16| animations.get(row as usize, "name").map(str::trim).filter(|n| !n.is_empty() && *n != "****").map(str::to_string);
    if let Some(name) = named(server_to_client(id, set)) {
        return Some(name);
    }
    let numbered = match id {
        1000..=0x467 => Some(("", id - 1000)),
        0x4b0..=0x52f => Some(("w", id - 0x4b0)),
        0x578..=0x5f7 => Some(("l", id - 0x578)),
        0x640..=0x6bf => Some(("wl", id - 0x640)),
        _ => None,
    };
    if let Some((suffix, n)) = numbered {
        return Some(format!("cut{:03}{suffix}", n + 1));
    }
    if id != 0x2772 {
        return named(server_to_client(ids::PAUSE, set));
    }
    None
}


/// The C runtime's rand as the client draws from it.
pub trait Rand {
    fn rand(&mut self) -> i32;
}

impl Rand for crate::grass::MsvcRand {
    fn rand(&mut self) -> i32 {
        crate::grass::MsvcRand::rand(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fidget {
    pub elapsed: u32,
    pub due: u32,
}

impl Fidget {
    /// The constructor's: the first fidget 60 to 150 s in.
    pub fn new(rand: &mut impl Rand) -> Fidget {
        Fidget { elapsed: 0, due: (rand.rand() & 3) as u32 * 30000 + 60000 }
    }

    /// AIUpdate's step for a frame of `dt_ms` with the creature showing `current`: the timer
    /// runs while that is the pause (anything else, a fidget playing too, starts it again) and
    /// once due, gives the fidget to play (a server number) unless `blocked` (the in-game GUI's
    /// : a conversation up), which leaves it due.
    pub fn step(&mut self, dt_ms: u32, current: u16, humanoid: bool, blocked: bool, rand: &mut impl Rand) -> Option<u16> {
        if current != ids::PAUSE {
            self.elapsed = 0;
            return None;
        }
        self.elapsed = self.elapsed.wrapping_add(dt_ms);
        if self.elapsed < self.due || blocked {
            return None;
        }
        let fidget = if humanoid {
            match rand.rand() % 7 {
                0 => ids::HEAD_TURN_LEFT,
                1 => ids::HEAD_TURN_RIGHT,
                2 => ids::PAUSE_SCRATCH_HEAD,
                3 => ids::PAUSE_BORED,
                _ => ids::PAUSE2,
            }
        } else {
            match rand.rand() % 5 {
                0 => ids::HEAD_TURN_LEFT,
                1 => ids::HEAD_TURN_RIGHT,
                _ => ids::PAUSE2,
            }
        };
        self.elapsed = 0;
        self.due = (rand.rand() & 3) as u32 * 5000 + 15000;
        Some(fidget)
    }
}

/// The engine's Yaw of a direction (degrees, atan2(−x, y); 0 for none), as f32.
fn yaw(v: Vec2) -> f32 {
    if v.x == 0.0 && v.y == 0.0 { 0.0 } else { (-v.x).atan2(v.y).to_degrees() }
}

/// animations.2da's columns CSWCObject's Animation* tests read, by row (None where
/// C2DA::GetINTEntry fails: no row, an empty cell).
#[derive(Clone, Debug, Default)]
pub struct AnimTable {
    rows: Vec<[Option<bool>; 8]>,
}

const LOOPING: usize = 0;
const FIREFORGET: usize = 1;
const STATIONARY: usize = 2;
const OVERLAY: usize = 3;
const HIDE_EQUIPPED: usize = 4;
const WALKING: usize = 5;
const RUNNING: usize = 6;
const PAUSE: usize = 7;

/// CSWCObject::AnimationPlayOutOfPlace: the cutscene groups "w" (1200..1327) and
/// "wl" (1600..1727) play out of place, with the Gob taken off its spot (see `Animator::set_animation`).
pub fn play_out_of_place(id: u16) -> bool {
    matches!(id, 0x4b0..=0x52f | 0x640..=0x6bf)
}

impl AnimTable {
    pub fn new(t: &TwoDA) -> AnimTable {
        let columns = ["looping", "fireforget", "stationary", "overlay", "hideequippeditems", "walking", "running", "pause"];
        let rows = (0..t.rows()).map(|r| columns.map(|c| t.get(r, c).and_then(|v| v.trim().parse::<i32>().ok()).map(|v| v != 0))).collect();
        AnimTable { rows }
    }

    /// The column for the row the server number plays (the anim base's virtual method
    /// ServerToClientAnimation).
    fn entry(&self, id: u16, set: &AnimSet, column: usize) -> Option<bool> {
        self.rows.get(server_to_client(id, set) as usize).and_then(|r| r[column])
    }

    /// CSWCObject::AnimationLooping on a creature: the cutscene loops (0x578..0x5f7
    /// 0x640..0x6bf) or the row's Looping.
    pub fn looping(&self, id: u16, set: &AnimSet) -> bool {
        matches!(id, 0x578..=0x5f7 | 0x640..=0x6bf) || self.entry(id, set, LOOPING) == Some(true)
    }

    /// AnimationFireAndForget on a creature: the cutscene one-shots (1000..0x467
    /// 0x4b0..0x52f) or the row's FireForget.
    pub fn fire_and_forget(&self, id: u16, set: &AnimSet) -> bool {
        matches!(id, 1000..=0x467 | 0x4b0..=0x52f) || self.entry(id, set, FIREFORGET) == Some(true)
    }

    /// AnimationStationary: the row's Stationary, true without one.
    pub fn stationary(&self, id: u16, set: &AnimSet) -> bool {
        self.entry(id, set, STATIONARY) != Some(false)
    }

    /// AnimationOverlay: the row's Overlay.
    pub fn overlay(&self, id: u16, set: &AnimSet) -> bool {
        self.entry(id, set, OVERLAY) == Some(true)
    }

    /// AnimationHideEquippedItems on a creature: the row's HideEquippedItems (the
    /// column Load2DArrays caches at ) is set; the hands' items are put away while it plays.
    pub fn hide_equipped_items(&self, id: u16, set: &AnimSet) -> bool {
        self.entry(id, set, HIDE_EQUIPPED) == Some(true)
    }

    /// : the row's Walking; the
    /// position handler takes the walk speed and WALKDIST for it.
    pub fn walking(&self, id: u16, set: &AnimSet) -> bool {
        self.entry(id, set, WALKING) == Some(true)
    }

    pub fn running(&self, id: u16, set: &AnimSet) -> bool {
        self.entry(id, set, RUNNING) == Some(true)
    }

    pub fn pause(&self, id: u16, set: &AnimSet) -> bool {
        self.entry(id, set, PAUSE) == Some(true)
    }
}

/// The client creature's anim base and its Gob, as CSWCObject's animation code drives them:
/// the server numbers are named by the creature's set (GetAnimationName) on the adapter's side.
pub trait AnimBase {
    /// The anim base's virtual method: the model has the animation the number names.
    fn has(&self, id: u16) -> bool;
    /// GetAnimationLength: the animation's length in milliseconds, 0 without it.
    fn length_ms(&self, id: u16) -> f32;
    /// GetAnimationTime: how far the Gob's channel of that animation is, in
    /// milliseconds (0 when it isn't playing it).
    fn time_ms(&self, id: u16) -> f32;
    /// Gob::PlayAnimation of the number's animation: `speed` (negative
    /// plays from the end), `flags` (1 once, 2 out of place), `start` (seconds).
    fn play(&mut self, id: u16, speed: f32, flags: u32, start: f32);
    /// The overlay layer: PlayAnimation with
    /// `flags` 8 (| 1 once) to play it, 0x400 to let it fade out, 0x80 to drop it.
    fn overlay(&mut self, id: u16, speed: f32, flags: u32);
    /// The Gob taken off its place (`true`: SetAnimation puts its position at the origin and its
    /// orientation to the identity, and sets the Gob's flags 0x6c and 0x70) or put back where
    /// the object stands (`false`: the object's position and orientation, the
    /// flags cleared).
    fn out_of_place(&mut self, _on: bool) {}
    /// CSWCCreature::HideEquippedItems and ShowEquippedItems: the
    /// items in the hands put away or back.
    fn hide_items(&mut self, _hidden: bool) {}
    /// SetAnimation's death effect: appearance.2da's DeathVFX at DeathVFXNode (or "impact",
    /// else one metre over the creature's feet), a fire-and-forget visual effect.
    fn death_effect(&mut self, _appearance: Option<usize>) {}
}

/// What the client creature knows of its server creature (CSWCCreature::GetServerCreature):
/// the dead creature's gate in SetAnimation and the injured pause read it. `None` in the
/// Animator is a viewer with no server creature behind the client's (the model views); the
/// exe, with none, shows no animation at all but the deaths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServerView {
    /// The server creature's virtual method (GetDead).
    pub dead: bool,
    /// Its : a member of the party (which is down at 0 hit points, not dead).
    pub party_member: bool,
    /// Its virtual method with 0 (GetCurrentHitPoints), a short.
    pub hit_points: i16,
    /// CServerExoApp::IsInjured: under a fifth of its hit points and its appearance allows it.
    pub injured: bool,
    /// The client options' camera mode is 5 and the creature is the party's first
    /// character (GetPauseReadyAnimation shows these the plain pause).
    pub camera_leader: bool,
    /// True when the server creature has at least one queued action node (`!state.actions.nodes.is_empty`)
    /// matching vanilla `IsDriveAnimationBlocked` so standing drive_pick does not stomp active
    /// PlayAnimation / CastSpell / UseItem / Security animations back to PAUSE on frame 1.
    pub actions_pending: bool,
    /// True when `CSWSCreature::IsDebilitated(0)` is true (stunned, horrified, paralyzed, frozen, etc.),
    /// blocking drive_pick from overwriting the debilitation pose back to PAUSE.
    pub debilitated: bool,
}

impl ServerView {
    /// SetAnimation's test: dead, or a party member below 1 hit point.
    pub fn down(&self) -> bool {
        self.dead || (self.party_member && self.hit_points < 1)
    }
}

/// The server's animations a dead creature may still be given (SetAnimation's gate).
fn death_animation(id: u16) -> bool {
    matches!(id, 0x2716 | 0x2718 | 0x27ac)
}

/// CSWCCreature (PlayDrawAnimation's pending draw) when there is none.
pub const NO_DRAW: u16 = 0xffff;
/// The weapon draw: the server number a weapon
/// change plays, the moving overlay's, and the time a still draw takes (0x5dc).
pub const DRAW: u16 = 0x2806;
pub const DRAW_MOVING: u16 = 0x27ad;
pub const DRAW_MS: u32 = 0x5dc;

/// CSWCAnimBase::SetAnimationInternal: these play backwards (a negative speed): the
/// backward walk, standing up from a sit (0x27fe),...
fn backwards(id: u16) -> bool {
    matches!(id, 0x2713 | 0x2761 | 0x2763 | 0x27e4 | 0x27fe | 0x2810 | 0x2812 | 0x281f)
}

/// ... and these on the overlay layer: listening and talking (0x272e, 0x2736..0x273a), ...
fn overlay_id(id: u16) -> bool {
    matches!(id, 0x272d | 0x272e | 0x2732 | 0x2736..=0x273a | 0x2756 | 0x2757 | 0x2791 | 0x2792 | 0x2798 | 0x27aa | 0x27ab | 0x283e | 0x28b1)
}

/// The pauses a turn in place may start from (RotateCreatureToOrientation's list), and those
/// SetAnimation stops (on the overlay layer) when the creature's looping one is one of them.
const PAUSES: [u16; 9] = [ids::PAUSE, 0x2736, 0x2737, 0x2738, 0x2739, 0x273a, 0x27aa, 0x27ab, 0x272e];
const OVERLAY_LOOPS: [u16; 8] = [0x272e, 0x27ab, 0x2736, 0x27aa, 0x2737, 0x2738, 0x2739, 0x273a];

/// What a fire-and-forget animation comes with (CSWCCombatAttackData's kind, +0, and fields).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FireForget {
    /// None (or a fidget's empty data): it plays its length, scaled by the speed.
    Plain,
    /// Kind 5, SetAnimation's transition between two loops: the follow-up and the
    /// transition's length.
    Transition { next: u16, first_ms: u16 },
    /// Kind 1, an attack: the swing's duration (+8, ms), the row as `id`, and
    /// what follows it if known.
    Attack { duration_ms: u16, next: Option<u16> },
    /// Kind 6: played over a duration (+8, ms).
    Timed { duration_ms: u16 },
}

/// One queued fire-and-forget animation: the number
/// when it was queued (the world time, ms), its time and speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Queued {
    pub id: u16,
    pub due: u64,
    pub time: u32,
    pub speed: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animator {
    pub set: AnimSet,
    pub current: u16,
    pub speed: f32,
    pub looping: u16,
    pub queue: Vec<Queued>,
    pub remaining: i32,
    /// : what a slowed run shows (the walk while running, else the pause).
    pub walk_alt: u16,
    pub combat: bool,
    pub fidget: Fidget,
    /// The world time (ms) the queue's entries are stamped with.
    pub now: u64,
    /// The server creature behind it (GetServerCreature); None where no server is modelled.
    pub server: Option<ServerView>,
    /// CSWCObject : the Gob is off its place for an out-of-place animation.
    pub out_of_place: bool,
    /// CSWCObject : set with that, never cleared (a conversation's cutscene animation
    /// holds the creature, `dialog_gui`).
    pub cutscene_lock: bool,
    /// The in-game GUI's, AnimatedCut: the conversation up is an animated cut (the DLG's
    /// AnimatedCut byte; dialog_look.rs).
    pub dialog_gui: bool,
    /// The in-game GUI's : a conversation up (the items stay hidden, the fidgets wait).
    pub dialog_state: bool,
    /// CSWCCreature : HideEquippedItems has put the hands' items away.
    pub items_hidden: bool,
    /// CSWCCreature : a draw waiting for the combat pause to end (NO_DRAW: none).
    pub draw_pending: u16,
    /// CClientExoApp::GetPausedByCombat: the game stopped by combat (the auto-pause).
    pub paused_by_combat: bool,
    pub input_moving: bool,
    /// The creature's appearance.2da row (the death's visual effect reads the row's DeathVFX).
    pub appearance: Option<usize>,
    /// CSWCCreature : the creature update's state byte (the 0x40 group's first byte, the
    /// server creature's ComputeAIState byte : 2 with an attack queued).
    pub ai_state: u8,
    /// AIUpdate takes for this creature (one the server moves: neither the one the
    /// client drives nor a follower), whose end sets the ready and pause by `ai_state`.
    pub server_moved: bool,
}

impl Animator {
    /// A creature standing in its pause.
    pub fn new(set: AnimSet, rand: &mut impl Rand) -> Animator {
        Animator {
            set,
            current: ids::PAUSE,
            speed: 1.0,
            looping: ids::PAUSE,
            queue: Vec::new(),
            remaining: 0,
            walk_alt: ids::PAUSE,
            combat: false,
            fidget: Fidget::new(rand),
            now: 0,
            server: None,
            out_of_place: false,
            cutscene_lock: false,
            dialog_gui: false,
            dialog_state: false,
            items_hidden: false,
            draw_pending: NO_DRAW,
            paused_by_combat: false,
            input_moving: false,
            appearance: None,
            ai_state: 0,
            server_moved: false,
        }
    }

    /// CSWCCreature::GetPauseReadyAnimation: ready in combat mode; else the pause
    /// with no server (the client app's +8) or a creature that is not injured; the injured
    /// pause (0x276c) for an injured one, but the party's first character when the camera
    /// mode is 5.
    pub fn pause_ready(&self) -> u16 {
        if self.combat {
            return ids::READY;
        }
        match self.server {
            Some(s) if s.injured && !s.camera_leader => ids::PAUSE_INJURED,
            _ => ids::PAUSE,
        }
    }

    /// What (the creature the client drives: the player's own) and
    /// FollowAnimationUpdate show for the walk, the run and the pause the client picked: for an
    /// injured creature (not the party leader with the camera mode 5) the injured walk 0x276d
    /// run 0x276e and pause 0x276c; anything else as picked.
    pub fn injured_variant(&self, id: u16) -> u16 {
        if !matches!(self.server, Some(s) if s.injured && !s.camera_leader) {
            return id;
        }
        match id {
            ids::WALK => ids::WALK_INJURED,
            ids::RUN => ids::RUN_INJURED,
            ids::PAUSE => ids::PAUSE_INJURED,
            _ => id,
        }
    }

    /// SetLoopingAnimation: only a looping animation becomes the looping one.
    fn set_looping(&mut self, id: u16, t: &AnimTable) {
        if t.looping(id, &self.set) {
            self.looping = id;
        }
    }

    /// CSWCAnimBase::SetAnimationInternal's dispatch: a speed of 0 is 1, some numbers play
    /// backwards, the overlays go to their layer.
    pub(crate) fn base_play<B: AnimBase>(base: &mut B, id: u16, speed: f32, flags: u32, start: f32) {
        let mut speed = if speed == 0.0 { 1.0 } else { speed };
        if overlay_id(id) {
            Self::base_overlay(base, id, true);
            return;
        }
        if backwards(id) && speed >= 0.0 {
            speed = -speed;
        }
        base.play(id, speed, flags, start);
    }

    /// CSWCAnimBase::SetOverlayAnimation: playing sets flag 8, stopping sets 0x400
    /// (fading loops) or 0x80 (immediate drop); both paths then fall through to the second switch
    /// which ORs flag 1 on every non-looped id and sets `speed = -1.0` for `0x175`.
    pub fn base_overlay<B: AnimBase>(base: &mut B, id: u16, play: bool) {
        let mut flags = if !play {
            let fades = matches!(id, 0x272d | 0x272e | 0x2732 | 0x2736..=0x273a | 0x2756 | 0x2757 | 0x2798 | 0x27a1 | 0x27aa | 0x27ab);
            if fades { 0x400 } else { 0x80 }
        } else {
            8
        };
        let looped = matches!(id, 0x2736..=0x273a | 0x272e | 0x27aa | 0x27ab);
        let mut speed = 1.0;
        if id == 0x175 {
            flags |= 1;
            speed = -1.0;
        } else if !looped {
            flags |= 1;
        }
        base.overlay(id, speed, flags);
    }

    /// CSWCObject::AbortFireForgetAnimation (0x7f0300): the playing one's time is up; unless
    /// `keep`, the looping animation again.
    pub fn abort_fire_forget<B: AnimBase>(&mut self, keep: bool, base: &mut B, t: &AnimTable) {
        self.remaining = 0;
        if !keep {
            let looping = self.looping;
            self.set_animation(looping, false, base, t);
        }
    }

    /// CSWCObject::SetAnimation on a creature. A new looping
    /// animation clears the queue and, between some loops, queues the transition (sitting down
    /// and standing up, dying and getting up, knockdowns...); a fire-and-forget animation still
    /// playing over a stationary one keeps the screen until it is done (the looping one waits).
    /// Otherwise it plays: a loop replacing another starts at the same phase (its length × the
    /// old one's time / length). `keep` is the third argument (1: from a listening or talking
    /// loop, just take the number).
    ///
    /// The steps before it plays, in the game's order: the dead creature's gate (a creature
    /// whose server creature is gone, dead or a party member at 0 hit points takes no
    /// animation but the deaths 0x2716, 0x2718 and 0x27ac); a conversation's cutscene hold
    /// the model has it; the Gob put back from an earlier
    /// out-of-place animation (the next one then plays without blending, flag 2) and taken off
    /// its place for a new one (cutscene numbers 0x4b0..0x52f, 0x640..0x6bf); the hands' items
    /// put away for a row with HideEquippedItems, back otherwise unless a conversation is up. A
    /// death (0x2716, 0x2718) starting as the looping animation also plays appearance.2da's
    /// DeathVFX.
    pub fn set_animation<B: AnimBase>(&mut self, id: u16, keep: bool, base: &mut B, t: &AnimTable) -> bool {
        if let Some(server) = self.server
            && server.down()
            && !death_animation(id)
        {
            return false;
        }
        if self.dialog_gui && self.cutscene_lock {
            return false;
        }
        if !base.has(id) {
            return false;
        }
        let was_out = self.out_of_place;
        if was_out {
            self.out_of_place = false;
            base.out_of_place(false);
        }
        let mut flags = u32::from(was_out) << 1;
        if play_out_of_place(id) {
            self.out_of_place = true;
            base.out_of_place(true);
            flags = 2;
            self.cutscene_lock = true;
        }
        if id != ids::PAUSE {
            self.fidget.elapsed = 0;
        }
        if t.hide_equipped_items(id, &self.set) {
            base.hide_items(true);
            self.items_hidden = true;
        } else if self.items_hidden && !self.dialog_state {
            // TestAndReEquipweapons.
            base.hide_items(false);
            self.items_hidden = false;
        }
        if OVERLAY_LOOPS.contains(&self.looping) {
            Self::base_overlay(base, self.looping, false);
            if keep {
                self.looping = id;
                self.current = id;
                return true;
            }
        }
        let set = self.set;
        let pause_ready = self.pause_ready();
        if t.looping(id, &set) {
            if id != self.looping {
                let was = self.looping;
                // The walk and the injured walk swap without a transition.
                if (id == 0 && was == 1) || (id == 1 && was == 0) {
                    self.set_looping(id, t);
                    return true;
                }
                self.queue.clear();
                let (mut first, mut next) = (pause_ready, pause_ready);
                if id == 0x2791 {
                    first = 0x2791;
                }
                if id == 0x2792 {
                    first = 0x2792;
                }
                if id == 0x2730 || id == 0x2731 {
                    first = 0x27fd;
                }
                if was == 0x2730 || was == 0x2731 {
                    first = 0x27fe;
                }
                if id == 0x2726 {
                    first = if self.current == 0x2742 { 0x150 } else { 0x151 };
                }
                if was == 0x2726 {
                    first = if id == 0x2742 { 0x14e } else { 0x14f };
                }
                if !matches!(id, 0x277a..=0x277c | 0x277e..=0x2784) {
                    if id == 0x275b {
                        first = 0x138;
                    }
                    if was == 0x275b {
                        first = 0x139;
                    }
                    if id == 0x275a {
                        first = 0x13a;
                    }
                    if was == 0x275a {
                        first = 0x13b;
                    }
                    if id == 0x2759 {
                        first = 0x13b;
                    }
                    if was == 0x2759 {
                        first = 0x13a;
                    }
                }
                if id == 0x279b {
                    first = 0x55;
                }
                if was == 0x279b {
                    first = 0x56;
                }
                if id == 0x28b2 {
                    first = 0x1c8;
                }
                if matches!(id, 0x28b8..=0x28bc) {
                    first = 0x14;
                }
                if id == 0x2905 {
                    first = 0x22f;
                }
                // (0x2758 is a placeable's or a door's.)
                if was == 0x2716 {
                    first = 0x27ef;
                }
                if was == 0x2718 {
                    first = 0x27f0;
                }
                if was == 0x2715 {
                    first = if id == 0x2716 { 0x27ed } else { 0x27ef };
                }
                if was == 0x2717 {
                    first = if id == 0x2718 { 0x27ee } else { 0x27f0 };
                }
                if id == 0x2715 {
                    first = 0x27eb;
                }
                if id == 0x2717 {
                    first = 0x27ec;
                }
                if id == 0x2716 {
                    self.abort_fire_forget(true, base, t);
                    first = 0x27ed;
                }
                if id == 0x2718 {
                    self.abort_fire_forget(true, base, t);
                    first = 0x27ee;
                }
                if id == 0x2716 || id == 0x2718 {
                    base.death_effect(self.appearance);
                }
                if was == 0x28a2 {
                    first = pause_ready;
                }
                if was == 0x2785 || was == 0x28a0 {
                    self.abort_fire_forget(true, base, t);
                    (first, next) = if set.humanoid { (0x55, 0x56) } else { (0x110, 0x111) };
                }
                if id == 0x27ac {
                    if was == 0x279b {
                        first = if set.humanoid { 0x176 } else { pause_ready };
                        next = pause_ready;
                    } else {
                        (first, next) = if set.humanoid { (0x55, 0x176) } else { (0x110, pause_ready) };
                    }
                }
                if was == 0x27ac {
                    first = if set.humanoid { 0x56 } else { 0x111 };
                    next = pause_ready;
                }
                if id == 0x27b3 || id == 0x27b4 {
                    first = 0x17f;
                }
                if was == 0x27b3 || was == 0x27b4 {
                    if id == 0x2716 {
                        first = 0x50;
                    } else if id != 0x27b3 && id != 0x27b4 {
                        first = 0x281f;
                    }
                }
                if first == pause_ready {
                    self.set_looping(id, t);
                } else if next == pause_ready {
                    self.set_looping(id, t);
                    self.add_fire_forget(first, FireForget::Plain, base, t);
                } else {
                    let first_ms = base.length_ms(first) as u16;
                    self.add_fire_forget(first, FireForget::Transition { next, first_ms }, base, t);
                    self.set_looping(id, t);
                }
            }
            let current = self.current;
            // When CloseDialog (`keep == true`) explicitly returns a creature to PAUSE/READY,
            // do not let a long computer-use fire-and-forget clip (`0x278d` usecomp, 5.0 s)
            // keep typing in mid-air after the terminal closes.
            if keep && matches!(current, 0x278d) {
                self.remaining = 0;
            }
            if !t.looping(current, &set) && t.stationary(current, &set) && self.remaining > 0 {
                return true;
            }
        }
        if !t.stationary(id, &set) {
            // Starting locomotion (WALK/RUN) clears any leftover FF timer, cancels pending
            // console/unlock work clips, and drops stationary interaction loops (`0x2789`
            // usecomplp) from `self.looping` so stopping never snaps back into mid-air typing!
            self.remaining = 0;
            self.queue.retain(|q| !matches!(q.id, 0x278d | 0x2790 | 0x2793));
            if matches!(self.looping, 0x2789 | 0x275b) {
                self.set_looping(pause_ready, t);
            }
        }
        self.walk_alt = if id == ids::RUN { ids::WALK } else { ids::PAUSE };
        let mut start = 0.0f32;
        let length = base.length_ms(self.current);
        if length != 0.0 && self.current != id {
            let phase = base.time_ms(self.current) / length;
            start = (base.length_ms(id) * phase) / 1000.0;
        }
        self.current = id;
        Self::base_play(base, id, self.speed, flags, start);
        true
    }

    /// ClientServerSyncHandler_Position's speed: the animation showing plays on at `rate`
    /// (through SetAnimationInternal; its channel and time kept).
    pub fn play_current<B: AnimBase>(&self, rate: f32, base: &mut B) {
        Self::base_play(base, self.current, rate, 0, 0.0);
    }

    /// CSWCObject::InsertFireForgetAnimation with no delay: after those queued.
    fn insert(&mut self, id: u16, time: u32, speed: f32) {
        self.queue.push(Queued { id, due: self.now, time, speed });
    }

    /// CSWCCreature::AddFireForgetAnimation: queues `id` with the
    /// time it shows (milliseconds, truncated as the code's conversions are) and its speed.
    /// The attack's sound set lines, hit sounds and weapon overlays are not modelled.
    pub fn add_fire_forget<B: AnimBase>(&mut self, id: u16, data: FireForget, base: &mut B, t: &AnimTable) {
        let by_speed = |length: f32, speed: f32| -> u32 { if speed == 0.0 { length as u32 } else { (length / speed.abs()) as u32 } };
        let over = |length: f32, ms: f32| if ms == 0.0 { 0.0 } else { length / ms };
        if matches!(id, 0x2745..=0x2748 | 0x27a3) {
            let time = by_speed(base.length_ms(id), self.speed);
            self.insert(id, time, self.speed);
            return;
        }
        match data {
            FireForget::Plain => {
                let time = if id == 6 { 50 } else { by_speed(base.length_ms(id), self.speed) };
                self.insert(id, time, self.speed);
            }
            FireForget::Attack { duration_ms, next } => {
                let length = base.length_ms(id);
                let speed = over(length, duration_ms as f32);
                self.abort_fire_forget(false, base, t);
                self.insert(id, duration_ms as u32, speed);
                if let Some(next) = next
                    && next != ids::READY
                    && t.looping(self.current, &self.set)
                {
                    self.insert(next, duration_ms as u32, speed);
                }
            }
            FireForget::Transition { next, first_ms } => {
                let length = base.length_ms(id);
                let time = if matches!(id, 0x27eb..=0x27ee) { 1000 } else { length as u32 };
                self.insert(id, time, over(length, time as f32));
                let total = first_ms as f32 + length as u32 as f32;
                self.insert(next, total as u32, over(base.length_ms(next), total));
            }
            FireForget::Timed { duration_ms } => {
                let speed = over(base.length_ms(id), duration_ms as f32);
                self.insert(id, duration_ms as u32, speed);
            }
        }
    }

    /// GetTopFireForgetAnimation: the first queued once it is due, its time cut by
    /// how late it is (at least 50 ms) and its speed raised to match.
    fn top(&self) -> Option<(u16, f32, u32)> {
        let e = self.queue.first()?;
        if self.now < e.due {
            return None;
        }
        let late = (self.now - e.due) as i64;
        let time = (e.time as i64 - late).max(0x32);
        Some((e.id, (e.time as f32 * e.speed) / time as f32, time as u32))
    }

    /// CSWCCreature::AnimateFireAndForget: a fire-and-forget animation showing runs
    /// its time down by the frame's `dt_ms` and, when it's up, hands back to the looping one
    /// a looping one showing lets the first queued play (once, flag 1), for its time.
    pub fn animate_fire_and_forget<B: AnimBase>(&mut self, dt_ms: u32, base: &mut B, t: &AnimTable) {
        let set = self.set;
        if t.fire_and_forget(self.current, &set) {
            self.remaining = self.remaining.wrapping_sub(dt_ms as i32);
            if self.remaining < 0 {
                if t.overlay(self.current, &set) {
                    Self::base_overlay(base, self.current, false);
                }
                self.remaining = 0;
                let looping = self.looping;
                self.set_animation(looping, false, base, t);
            }
        }
        if t.looping(self.current, &set)
            && let Some((id, speed, time)) = self.top()
        {
            let hides = t.hide_equipped_items(id, &set);
            // TestAndReEquipweapons, then the number shown, then the items put away.
            if self.items_hidden && !hides && !self.dialog_state {
                base.hide_items(false);
                self.items_hidden = false;
            }
            self.current = id;
            if hides {
                base.hide_items(true);
                self.items_hidden = true;
            }
            // An earlier out-of-place animation: the Gob back on its place, the looping
            // animation set again (which leaves `current` the looping one while the Gob plays
            // the new number); a new one takes the Gob off it (flag 2 with the once flag).
            let mut flags = 1;
            if self.out_of_place {
                self.out_of_place = false;
                base.out_of_place(false);
                self.abort_fire_forget(false, base, t);
            }
            if play_out_of_place(id) {
                self.out_of_place = true;
                base.out_of_place(true);
                flags = 3;
                self.cutscene_lock = true;
            }
            if t.overlay(id, &set) {
                Self::base_overlay(base, id, true);
            } else {
                Self::base_play(base, id, speed, flags, 0.0);
            }
            self.remaining = time as i32;
            self.queue.remove(0);
        }
    }

    /// CSWCCreature::ClientServerSyncHandler_Animation: the server's animation and
    /// speed; a new one is queued (fire-and-forget) or set. The attacks, hit reactions and
    /// deaths come with the combat messages instead.
    pub fn sync<B: AnimBase>(&mut self, id: u16, speed: f32, base: &mut B, t: &AnimTable) {
        self.speed = speed;
        // 0x275b is a placeable open-container animation (row 0x138 close2open), never a valid
        // humanoid creature animation; syncing it onto a creature leaves `current = 0x275b`
        // (out-of-range stationary row) and freezes the player in a contorted pose.
        if id == 0x275b {
            return;
        }
        if matches!(id, 0x2719 | 0x277d | 0x271c | 0x271b | 0x271e | 0x2716 | 0x2718 | 0x27ac) || id == self.current {
            return;
        }
        if t.fire_and_forget(id, &self.set) {
            if matches!(id, 0x278d | 0x2790 | 0x2793) && self.queue.iter().any(|q| q.id == id) {
                return;
            }
            self.add_fire_forget(id, FireForget::Plain, base, t);
        } else {
            self.set_animation(id, false, base, t);
        }
    }

    /// The creature update's animation: the part
    /// for an animation that is not fire-and-forget calls SetAnimation(id, 0, 0). The deaths
    /// (0x2716, 0x2718, 0x27ac) reach the client this way, not through `sync`. (The rest of
    /// that handler's tests of the stationary and looping animations are the walk's, not
    /// modelled here.)
    pub fn update_animation<B: AnimBase>(&mut self, id: u16, base: &mut B, t: &AnimTable) {
        if !t.fire_and_forget(id, &self.set) {
            self.set_animation(id, false, base, t);
        }
    }

    /// CSWCCreature::PlayDrawAnimation: the weapon draw `id` (0x2806). While the
    /// game is paused by combat it waits; a creature the client's input is not moving
    /// plays it as a fire-and-forget animation of 1500 ms at speed 1 (InsertFireForgetAnimation
    /// the pending draw cleared); while the input moves the player, the draw plays on the
    /// overlay layer (0x27ad's row, the upper body), the pending draw left.
    pub fn play_draw<B: AnimBase>(&mut self, id: u16, base: &mut B) {
        if self.paused_by_combat {
            self.draw_pending = id;
        } else if !self.input_moving {
            self.insert(id, DRAW_MS, 1.0);
            self.draw_pending = NO_DRAW;
        } else {
            let row = server_to_client(DRAW_MOVING, &self.set);
            Self::base_overlay(base, row, true);
        }
    }

    /// draw for a weapon change in a hand (the right hand's item changes to one
    /// that is not the one before): with the model having the draw animation (0x2806), not a
    /// silent change and a creature that
    /// the client shows: PlayDrawAnimation.
    pub fn weapon_changed<B: AnimBase>(&mut self, quiet: bool, shown: bool, base: &mut B) {
        if base.has(DRAW) && !quiet && shown {
            self.play_draw(DRAW, base);
        }
    }

    /// RotateCreatureToOrientation's turn in place: facing `facing` (unit) and
    /// wanting `toward`, more than 15° apart (the two Yaws subtracted, unwrapped) while it shows
    /// a pause, ready or a head turn (cut short first): turnleft (row 367) when the way is to
    /// its left, else turnright (368), queued; from a pause only for humanoids. The turn queued.
    pub fn turn<B: AnimBase>(&mut self, facing: Vec2, toward: Vec2, base: &mut B, t: &AnimTable) -> Option<u16> {
        let toward = toward.normalize_or_zero();
        if toward == Vec2::ZERO {
            return None;
        }
        let dot = facing.dot(toward);
        let apart = (yaw(toward) - yaw(facing)).abs();
        let head_turn = matches!(self.current, ids::HEAD_TURN_LEFT | ids::HEAD_TURN_RIGHT);
        if !(dot < 1.0 && apart > 15.0 && (PAUSES.contains(&self.current) || self.current == ids::READY || head_turn)) {
            return None;
        }
        if head_turn {
            self.abort_fire_forget(false, base, t);
        }
        let current = self.current;
        let plays = if PAUSES.contains(&current) { self.set.humanoid } else { current == ids::READY };
        if !plays {
            return None;
        }
        // (facing × toward).z: the wanted way on the left.
        let row = if facing.perp_dot(toward) >= 0.0 { ids::TURN_LEFT } else { ids::TURN_RIGHT };
        self.add_fire_forget(row, FireForget::Plain, base, t);
        Some(row)
    }

    /// CSWCCreature::AIUpdate's animation part for a frame of `dt_ms`: the idle fidget
    /// (`blocked` by a conversation), then AnimateFireAndForget; the world time moves on after.
    pub fn ai_update<B: AnimBase>(&mut self, dt_ms: u32, blocked: bool, rand: &mut impl Rand, base: &mut B, t: &AnimTable) {
        self.dialog_state = blocked;
        // TestAndReEquipweapons: if an interaction animation (e.g. using a computer terminal)
        // hid equipped weapons while a dialog/computer UI was active, restore them immediately
        // once the dialog closes and the current animation no longer hides equipped items!
        if self.items_hidden && !self.dialog_state && !t.hide_equipped_items(self.current, &self.set) {
            base.hide_items(false);
            self.items_hidden = false;
        }
        // A draw that waited for the combat pause (the first thing AIUpdate does with it).
        if self.draw_pending != NO_DRAW && !self.paused_by_combat {
            let id = self.draw_pending;
            self.play_draw(id, base);
        }
        if let Some(f) = self.fidget.step(dt_ms, self.current, self.set.humanoid, blocked, rand) {
            self.add_fire_forget(f, FireForget::Plain, base, t);
        }
        self.animate_fire_and_forget(dt_ms, base, t);
        if self.server_moved {
            self.server_moved_stance(base, t);
        }
        self.now += dt_ms as u64;
    }

    pub fn server_moved_stance<B: AnimBase>(&mut self, base: &mut B, t: &AnimTable) {
        let in_state = crate::creature_motion::creature_state_is(self.ai_state, 0) || crate::creature_motion::creature_state_is(self.ai_state, 3);
        if self.current == ids::READY && !in_state && !self.combat {
            self.set_animation(ids::PAUSE, false, base, t);
        }
        let set = self.set;
        if t.pause(self.current, &set) && in_state {
            self.set_animation(ids::READY, false, base, t);
        }
        let injured = matches!(self.server, Some(s) if s.injured && !s.camera_leader);
        if t.pause(self.current, &set) && !matches!(self.current, 0x27a6 | 0x28b2 | 0x28b3) && injured {
            self.set_animation(ids::PAUSE_INJURED, false, base, t);
        }
    }
}

/// What a creature instance animates by: its animation state and, once the client moves it,
/// how it turns (motion.rs's Mover); its ResolveCreaturePoweredAnimations inputs; and the
/// server's animation it last took.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientCreature {
    pub anim: Animator,
    pub mover: Option<crate::motion::Mover>,
    /// ResolveCreaturePoweredAnimations' bit 4 (an item in hand that isn't a lightsaber) and
    /// whether a lightsaber is in hand (its powered bit set while ignited).
    pub unpowered_item: bool,
    pub holds_saber: bool,
    /// The server animation last synced.
    pub server: Option<u16>,
    /// : set by SetCombatState going into combat, LookAt turns no head
    /// while it is.
    pub look_blocked: bool,
    /// What RotateCreatureToOrientation reads of the server creature besides `anim.server`
    /// (creature_motion.rs; playsim.rs fills it from tsl-sim).
    pub facing_view: FacingView,
    /// as the engine keeps it: the facing, a vector (None until the client first turns it).
    pub facing: Option<[f32; 3]>,
    /// and (it
    /// is a run).
    pub picked: u32,
    pub running: u8,
    /// The fields AIUpdate keeps of its own (ai_scene.rs, creature_ai.rs).
    pub ai: crate::ai_scene::AiFields,
    /// The driven player's walk, run or pause for the frame (`Scene::drive_pick`): AIUpdate's.
    pub drive: Option<crate::ai_scene::DrivePick>,
    /// The server creature's (its movement state: 0 walking, 1 stopped, 3 following,...) as playsim gave it
    /// this frame, for test in `Scene::drive_creature`; None for a creature nothing told it of (the
    /// driven player's, window.rs), which keeps the one turn of before.
    pub movement_state: Option<i32>,
    /// Active KOTOR II Stealth Mode (`perception.stealth_mode != 0`), driving `strides::STEALTH` (`0x2795`).
    pub stealth: bool,
    /// Active Stealth Run feat (`feat.2da` row `0xc5` / `197`), allowing full run speed while stealthed.
    pub stealth_run: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FacingView {
    pub debilitated: bool,
    pub in_combat: bool,
    pub move_action: bool,
    pub attack_target: (u32, bool),
    pub spell_target: (u32, bool),
    pub orientation: [f32; 3],
}

impl Default for FacingView {
    fn default() -> FacingView {
        FacingView {
            debilitated: false,
            in_combat: false,
            move_action: false,
            attack_target: (crate::creature_motion::INVALID, false),
            spell_target: (crate::creature_motion::INVALID, false),
            orientation: [0.0, 1.0, 0.0],
        }
    }
}

/// What the client knows of a creature to animate it (tsl-render's Placed carries it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientSet {
    pub set: AnimSet,
    pub unpowered_item: bool,
    pub holds_saber: bool,
}

impl ClientCreature {
    /// A creature standing (the pause), its fidget timer started.
    pub fn new(look: ClientSet, rand: &mut impl Rand) -> ClientCreature {
        let ClientSet { set, unpowered_item, holds_saber } = look;
        let anim = Animator::new(AnimSet { powered: unpowered_item, ..set }, rand);
        ClientCreature { anim, mover: None, unpowered_item, holds_saber, server: None, look_blocked: false, facing_view: FacingView::default(), facing: None, picked: 0, running: 0, ai: Default::default(), drive: None, movement_state: None, stealth: false, stealth_run: false }
    }

    /// The lightsabers ignited (combat) or not: the powered flag again.
    pub fn power(&mut self, on: bool) {
        self.anim.set.powered = self.unpowered_item || (on && self.holds_saber);
    }
}

/// A creature's set from its appearance.2da MODELTYPE and the base items in its right and left
/// hands (baseitems.2da rows), with ResolveCreaturePoweredAnimations' bit 4 for each hand item
/// (set for an item whose ItemType isn't 39..41, cleared for one that is; right hand first) and
/// whether a lightsaber is held; `unarmed_style` is feat 207 (UpdateWeaponClass sets from it
/// when the server creature's is set; taken for every creature here).
pub fn creature_set(model_type: &str, right: Option<u32>, left: Option<u32>, unarmed_style: bool, baseitems: Option<&TwoDA>) -> ClientSet {
    let number = |row: u32, column: &str| baseitems.and_then(|t| t.get(row as usize, column)).and_then(|v| v.trim().parse::<i32>().ok());
    let wield = |item: Option<u32>| item.map(|b| number(b, "weaponwield").unwrap_or(0).clamp(0, 255) as u8);
    let set = AnimSet {
        humanoid: humanoid(model_type),
        stance: stance(wield(right), wield(left)),
        walk_only: false,
        saber: right.is_some_and(is_lightsaber) && left.is_none_or(is_lightsaber),
        unarmed_style,
        powered: false,
    };
    let mut bit4 = false;
    for item in [right, left].into_iter().flatten() {
        bit4 = !matches!(number(item, "itemtype"), Some(39..=41));
    }
    let holds_saber = [right, left].into_iter().flatten().any(is_lightsaber);
    ClientSet { set, unpowered_item: bit4, holds_saber }
}


#[cfg(test)]
mod tests {
    use super::*;

    struct Seq(Vec<i32>);
    impl Rand for Seq {
        fn rand(&mut self) -> i32 {
            self.0.remove(0)
        }
    }

    /// animations.2da's rows the tests use: walk 0, run 2, pause1 6, the fidgets, kneel 23 and
    /// meditate 24, ready g8r1 249, pause2 357, the turns 367 and 368 (the rest stationary,
    /// neither looping nor fire-and-forget).
    fn table() -> AnimTable {
        table_plus(&[])
    }

    /// The same with more rows: (row, [stationary, looping, fireforget, overlay, hide]).
    fn table_plus(extra: &[(u16, [i32; 5])]) -> AnimTable {
        let mut t = TwoDA::new(["name", "stationary", "looping", "fireforget", "overlay", "hideequippeditems"].map(String::from).to_vec());
        for row in 0..420u16 {
            let (name, stationary, looping, ff) = match row {
                0 => ("walk", 0, 0, 0),
                2 => ("run", 0, 0, 0),
                6 => ("pause1", 1, 1, 0),
                10 | 11 | 12 | 13 | 357 | 367 | 368 | 23 => ("ff", 1, 0, 1),
                24 | 249 => ("loop", 1, 1, 0),
                _ => ("", 1, 0, 0),
            };
            let mut cells = [name.to_string(), stationary.to_string(), looping.to_string(), ff.to_string(), "0".into(), "0".into()];
            if let Some((_, c)) = extra.iter().find(|e| e.0 == row) {
                cells = ["x".to_string(), c[0].to_string(), c[1].to_string(), c[2].to_string(), c[3].to_string(), c[4].to_string()];
            }
            t.push_row(row.to_string(), cells.to_vec());
        }
        AnimTable::new(&t)
    }

    /// The Gob side: each number's length, what was played, which channel shows and its time.
    #[derive(Default)]
    struct Base {
        lengths: Vec<(u16, f32)>,
        played: Vec<(u16, f32, u32, f32)>,
        showing: Option<u16>,
        time: f32,
        /// out_of_place(on) calls, hide_items(hidden) calls, death effects, overlays played.
        placed: Vec<bool>,
        hidden: Vec<bool>,
        deaths: usize,
        death_rows: Vec<Option<usize>>,
        overlays: Vec<(u16, f32, u32)>,
    }
    impl AnimBase for Base {
        fn has(&self, _id: u16) -> bool {
            true
        }
        fn length_ms(&self, id: u16) -> f32 {
            self.lengths.iter().find(|l| l.0 == id).map_or(1000.0, |l| l.1)
        }
        fn time_ms(&self, id: u16) -> f32 {
            if self.showing == Some(id) { self.time } else { 0.0 }
        }
        fn play(&mut self, id: u16, speed: f32, flags: u32, start: f32) {
            self.played.push((id, speed, flags, start));
            self.showing = Some(id);
        }
        fn overlay(&mut self, id: u16, speed: f32, flags: u32) {
            self.overlays.push((id, speed, flags));
        }
        fn out_of_place(&mut self, on: bool) {
            self.placed.push(on);
        }
        fn hide_items(&mut self, hidden: bool) {
            self.hidden.push(hidden);
        }
        fn death_effect(&mut self, appearance: Option<usize>) {
            self.deaths += 1;
            self.death_rows.push(appearance);
        }
    }

    fn animator() -> Animator {
        Animator::new(AnimSet::default(), &mut Seq(vec![0]))
    }

    #[test]
    fn the_rows_by_set() {
        let human = AnimSet::default();
        let beast = AnimSet { humanoid: false, ..human };
        // Pause, walk, run.
        assert_eq!(server_to_client(ids::PAUSE, &human), 6);
        assert_eq!(server_to_client(ids::WALK, &human), 0);
        assert_eq!(server_to_client(ids::RUN, &human), 2);
        assert_eq!(server_to_client(ids::PAUSE, &beast), 256);
        assert_eq!(server_to_client(ids::WALK, &beast), 253);
        assert_eq!(server_to_client(ids::RUN, &beast), 255);
        // Ready by stance: unarmed g8r1, a single saber g2r1 (133), a rifle g7r1 (245).
        assert_eq!(server_to_client(ids::READY, &human), 249);
        assert_eq!(server_to_client(ids::READY, &AnimSet { stance: 2, ..human }), 133);
        assert_eq!(server_to_client(ids::READY, &AnimSet { stance: 7, ..human }), 245);
        assert_eq!(server_to_client(ids::READY, &AnimSet { unarmed_style: true, ..human }), 535);
        // A rifle walks and runs with it; a sword stance only powered.
        let rifle = AnimSet { stance: 7, ..human };
        assert_eq!((server_to_client(ids::WALK, &rifle), server_to_client(ids::RUN, &rifle)), (340, 342));
        let sword = AnimSet { stance: 2, ..human };
        assert_eq!(server_to_client(ids::WALK, &sword), 0);
        assert_eq!(server_to_client(ids::WALK, &AnimSet { powered: true, ..sword }), 338);
        assert_eq!(server_to_client(ids::RUN, &AnimSet { powered: true, ..sword }), 345);
        // The fidgets.
        assert_eq!([0x2745, 0x2746, 0x2747, 0x2748, 0x27a3].map(|id| server_to_client(id, &human)), [11, 10, 12, 13, 357]);
        assert_eq!([0x2745, 0x2746, 0x2747, 0x27a3].map(|id| server_to_client(id, &beast)), [258, 259, 256, 358]);
        // Rows pass through.
        assert_eq!(server_to_client(ids::TURN_LEFT, &human), 367);
    }

    #[test]
    fn the_stances() {
        assert_eq!(stance(None, None), 8);
        assert_eq!(stance(Some(5), None), 7);
        assert_eq!(stance(Some(2), Some(2)), 4);
        assert_eq!(stance(Some(4), Some(1)), 0);
        assert_eq!(stance(Some(1), Some(4)), 6);
        assert_eq!(stance(None, Some(2)), 0);
        assert!(humanoid("B") && humanoid("F") && !humanoid("S") && !humanoid("L") && !humanoid(""));
    }

    #[test]
    fn names_fall_back_to_the_pause() {
        let t = TwoDA::parse(b"2DA V2.0\n\n name\n0 walk\n1 ****\n2 run\n3 ****\n4 ****\n5 ****\n6 pause1\n").unwrap();
        let human = AnimSet::default();
        assert_eq!(animation_name(&t, ids::RUN, &human).as_deref(), Some("run"));
        assert_eq!(animation_name(&t, 1, &human).as_deref(), Some("pause1"));
        assert_eq!(animation_name(&t, 1003, &human).as_deref(), Some("cut004"));
        assert_eq!(animation_name(&t, 0x4b0, &human).as_deref(), Some("cut001w"));
        assert_eq!(animation_name(&t, 0x579, &human).as_deref(), Some("cut002l"));
        assert_eq!(animation_name(&t, 0x6bf, &human).as_deref(), Some("cut128wl"));
    }

    #[test]
    fn the_table_flags() {
        let t = table();
        let human = AnimSet::default();
        assert!(t.looping(ids::PAUSE, &human) && !t.looping(ids::WALK, &human) && t.looping(ids::READY, &human));
        assert!(t.fire_and_forget(ids::HEAD_TURN_LEFT, &human) && t.fire_and_forget(ids::TURN_RIGHT, &human) && t.fire_and_forget(1010, &human));
        assert!(!t.stationary(ids::RUN, &human) && t.stationary(ids::PAUSE, &human) && t.stationary(0x7fff, &human));
        assert!(t.looping(0x5a0, &human));
    }

    #[test]
    fn fidgets_come_while_pausing() {
        // The first due at (1 & 3) × 30 s + 60 s = 90 s.
        let mut f = Fidget::new(&mut Seq(vec![1]));
        assert_eq!(f.due, 90000);
        let mut r = Seq(vec![3, 2]);
        assert_eq!(f.step(89999, ids::PAUSE, true, false, &mut r), None);
        // A conversation holds it back; it comes once it's over.
        assert_eq!(f.step(1, ids::PAUSE, true, true, &mut r), None);
        assert_eq!(f.step(0, ids::PAUSE, true, false, &mut r), Some(ids::PAUSE_BORED));
        assert_eq!((f.elapsed, f.due), (0, 25000));
        // Anything else shown starts it again (the fidget itself too).
        f.step(20000, ids::PAUSE, true, false, &mut r);
        f.step(16, ids::PAUSE_BORED, true, false, &mut r);
        assert_eq!(f.elapsed, 0);
        // A creature model: rand % 5.
        let mut f = Fidget { elapsed: 0, due: 10 };
        assert_eq!(f.step(10, ids::PAUSE, false, false, &mut Seq(vec![6, 0])), Some(ids::HEAD_TURN_RIGHT));
    }

    #[test]
    fn a_fidget_plays_once_and_hands_back_at_the_same_phase() {
        let t = table();
        let mut a = animator();
        a.fidget = Fidget { elapsed: 0, due: 100 };
        let mut base = Base { lengths: vec![(ids::PAUSE_BORED, 2500.0), (ids::PAUSE, 2000.0)], ..Base::default() };
        // Due this frame: queued and shown at once, once (flag 1), for its length.
        a.ai_update(100, false, &mut Seq(vec![3, 0]), &mut base, &t);
        assert_eq!(a.current, ids::PAUSE_BORED);
        assert_eq!(base.played.last(), Some(&(ids::PAUSE_BORED, 1.0, 1, 0.0)));
        assert_eq!(a.remaining, 2500);
        assert!(a.queue.is_empty());
        // Its time runs down; past it, the pause again, at the fidget's phase.
        a.ai_update(2000, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, ids::PAUSE_BORED);
        base.time = 2400.0;
        a.ai_update(501, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, ids::PAUSE);
        let (id, speed, flags, start) = *base.played.last().unwrap();
        assert_eq!((id, speed, flags), (ids::PAUSE, 1.0, 0));
        assert!((start - 2000.0 * (2400.0 / 2500.0) / 1000.0).abs() < 1e-6);
    }

    #[test]
    fn any_animation_but_the_pause_starts_the_fidget_time_again() {
        // from SetAnimation: cleared for anything but 10000; the
        // pause set again keeps the time it had.
        let t = table();
        let mut a = animator();
        let mut base = Base::default();
        a.fidget = Fidget { elapsed: 40_000, due: 90_000 };
        assert!(a.set_animation(ids::PAUSE, false, &mut base, &t));
        assert_eq!(a.fidget.elapsed, 40_000);
        assert!(a.set_animation(ids::WALK, false, &mut base, &t));
        assert_eq!(a.fidget.elapsed, 0);
        // The pause again within the frame: AIUpdate counts on from 0, not from 40 s.
        a.set_animation(ids::PAUSE, false, &mut base, &t);
        assert_eq!(a.fidget, Fidget { elapsed: 0, due: 90_000 });
        // Refused (the model hasn't it, the dead gate): no reset.
        a.fidget.elapsed = 5;
        a.server = Some(ServerView { dead: true, ..ServerView::default() });
        assert!(!a.set_animation(ids::WALK, false, &mut base, &t));
        assert_eq!(a.fidget.elapsed, 5);
    }

    #[test]
    fn walking_cuts_a_fidget_and_queued_ones_wait() {
        let t = table();
        let mut a = animator();
        let mut base = Base::default();
        a.add_fire_forget(ids::HEAD_TURN_LEFT, FireForget::Plain, &mut base, &t);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, ids::HEAD_TURN_LEFT);
        // The walk isn't looping: it plays over whatever shows, the looping one stays.
        a.speed = 1.6;
        assert!(a.set_animation(ids::WALK, false, &mut base, &t));
        assert_eq!((a.current, a.looping), (ids::WALK, ids::PAUSE));
        assert_eq!(base.played.last().map(|p| (p.0, p.1, p.2)), Some((ids::WALK, 1.6, 0)));
        // A fire-and-forget queued while walking waits for the pause; it comes late, so it's
        // cut short and sped up to end when it would have.
        a.speed = 1.0;
        a.add_fire_forget(ids::PAUSE_SCRATCH_HEAD, FireForget::Plain, &mut base, &t);
        a.ai_update(500, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, ids::WALK);
        a.set_animation(ids::PAUSE, false, &mut base, &t);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, ids::PAUSE_SCRATCH_HEAD);
        assert_eq!(a.remaining, 500);
        assert_eq!(base.played.last().map(|p| (p.0, p.1)), Some((ids::PAUSE_SCRATCH_HEAD, 2.0)));
    }

    #[test]
    fn a_new_loop_waits_for_the_fire_and_forget_showing() {
        let t = table();
        let mut a = animator();
        let mut base = Base::default();
        a.add_fire_forget(ids::PAUSE_BORED, FireForget::Plain, &mut base, &t);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        // Combat ready arrives (a loop): it becomes the looping one but the fidget keeps the
        // screen until its time is up.
        a.combat = true;
        assert!(a.set_animation(ids::READY, false, &mut base, &t));
        assert_eq!((a.current, a.looping), (ids::PAUSE_BORED, ids::READY));
        a.ai_update(1001, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, ids::READY);
    }

    #[test]
    fn kneeling_to_meditate_and_back() {
        let t = table();
        let mut a = animator();
        let mut base = Base { lengths: vec![(0x27fd, 1200.0), (0x27fe, 1200.0)], ..Base::default() };
        // The server's meditate (0x2730): the kneel (0x27fd) first, then the loop.
        a.sync(0x2730, 1.0, &mut base, &t);
        assert_eq!(a.looping, 0x2730);
        assert_eq!(a.queue.iter().map(|q| (q.id, q.time)).collect::<Vec<_>>(), [(0x27fd, 1200)]);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, 0x27fd);
        a.ai_update(1201, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, 0x2730);
        // Back to the pause: standing up is the kneel played backwards.
        a.sync(ids::PAUSE, 1.0, &mut base, &t);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, 0x27fe);
        assert_eq!(base.played.last().map(|p| (p.0, p.1, p.2)), Some((0x27fe, -1.0, 1)));
    }

    #[test]
    fn the_server_sync() {
        let t = table();
        let mut a = animator();
        let mut base = Base::default();
        // An attack comes with the combat messages, not the sync.
        a.sync(0x2719, 1.0, &mut base, &t);
        assert!(base.played.is_empty() && a.queue.is_empty());
        // A fire-and-forget number is queued; a loop is set.
        a.sync(ids::HEAD_TURN_RIGHT, 1.0, &mut base, &t);
        assert_eq!(a.queue.len(), 1);
        a.combat = true;
        a.sync(ids::READY, 1.0, &mut base, &t);
        assert_eq!((a.current, a.looping), (ids::READY, ids::READY));
        assert!(a.queue.is_empty());
    }

    #[test]
    fn an_attack_plays_over_its_duration() {
        let t = table();
        let mut a = animator();
        let mut base = Base { lengths: vec![(0x7a, 1500.0)], ..Base::default() };
        a.add_fire_forget(0x7a, FireForget::Attack { duration_ms: 1000, next: None }, &mut base, &t);
        a.ai_update(0, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, 0x7a);
        assert_eq!(base.played.last().map(|p| (p.0, p.1, p.2)), Some((0x7a, 1.5, 1)));
        assert_eq!(a.remaining, 1000);
    }

    #[test]
    fn turning_in_place() {
        let t = table();
        let east = Vec2::X;
        let mut base = Base::default();
        // North is to the left: turnleft queued, then played.
        let mut a = animator();
        assert_eq!(a.turn(east, Vec2::Y, &mut base, &t), Some(ids::TURN_LEFT));
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, ids::TURN_LEFT);
        // Already turning: none.
        assert_eq!(a.turn(east, Vec2::Y, &mut base, &t), None);
        // From ready, a creature model turns too; from a pause it doesn't.
        let mut a = Animator::new(AnimSet { humanoid: false, ..AnimSet::default() }, &mut Seq(vec![0]));
        assert_eq!(a.turn(east, Vec2::Y, &mut base, &t), None);
        a.current = ids::READY;
        assert_eq!(a.turn(east, -Vec2::Y, &mut base, &t), Some(ids::TURN_RIGHT));
        // Within 15 degrees, or walking: none.
        let mut a = animator();
        assert_eq!(a.turn(east, Vec2::from_angle(0.2), &mut base, &t), None);
        a.current = ids::WALK;
        assert_eq!(a.turn(east, Vec2::Y, &mut base, &t), None);
        // The Yaws aren't wrapped: 179° and −179° are 358° apart.
        let mut a = animator();
        let f = Vec2::from_angle(179f32.to_radians() + std::f32::consts::FRAC_PI_2);
        let g = Vec2::from_angle(-179f32.to_radians() + std::f32::consts::FRAC_PI_2);
        assert!(a.turn(f, g, &mut base, &t).is_some());
        // A head turn is cut short (the pause again) for the turn.
        let mut a = animator();
        a.add_fire_forget(ids::HEAD_TURN_LEFT, FireForget::Plain, &mut base, &t);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.turn(east, Vec2::Y, &mut base, &t), Some(ids::TURN_LEFT));
        assert_eq!(base.played.last().map(|p| p.0), Some(ids::PAUSE));
    }

    #[test]
    fn out_of_place_numbers() {
        // AnimationPlayOutOfPlace : 0x4b0..=0x52f and 0x640..=0x6bf, nothing else.
        for id in [0x4b0, 0x52f, 0x640, 0x6bf, 0x500] {
            assert!(play_out_of_place(id), "{id:#x}");
        }
        for id in [0x4af, 0x530, 0x63f, 0x6c0, 0, 1000, 0x578, 0xffff] {
            assert!(!play_out_of_place(id), "{id:#x}");
        }
    }

    #[test]
    fn a_cutscene_animation_takes_the_gob_off_its_place() {
        let t = table();
        let mut a = animator();
        let mut base = Base::default();
        assert!(a.set_animation(0x4b0, false, &mut base, &t));
        // The Gob off its place, the number played with flag 2 (no blending), the creature held.
        assert_eq!(base.placed, [true]);
        assert_eq!(base.played.last().map(|p| (p.0, p.2)), Some((0x4b0, 2)));
        assert!(a.out_of_place && a.cutscene_lock);
        // The next animation puts the Gob back first and plays with flag 2 too (the game's
        // local_14 is the old flag), then the ones after play as usual.
        assert!(a.set_animation(ids::WALK, false, &mut base, &t));
        assert_eq!(base.placed, [true, false]);
        assert_eq!(base.played.last().map(|p| (p.0, p.2)), Some((ids::WALK, 2)));
        assert!(!a.out_of_place);
        assert!(a.set_animation(ids::PAUSE, false, &mut base, &t));
        assert_eq!((base.placed.len(), base.played.last().map(|p| p.2)), (2, Some(0)));
        // While the in-game GUI's is set, a creature held by a cutscene animation takes no
        // other; with it clear it does.
        a.dialog_gui = true;
        assert!(!a.set_animation(ids::WALK, false, &mut base, &t));
        a.cutscene_lock = false;
        assert!(a.set_animation(ids::WALK, false, &mut base, &t));
    }

    #[test]
    fn a_queued_cutscene_animation_does_the_same() {
        let t = table();
        let mut a = animator();
        let mut base = Base { lengths: vec![(0x4b0, 3000.0), (ids::PAUSE, 2000.0)], ..Base::default() };
        a.add_fire_forget(0x4b0, FireForget::Plain, &mut base, &t);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        // AnimateFireAndForget: flags 1 | 2, the Gob off its place.
        assert_eq!(base.placed, [true]);
        assert_eq!(base.played.last().map(|p| (p.0, p.2)), Some((0x4b0, 3)));
        assert_eq!(a.current, 0x4b0);
        // When it is done the looping animation is set again.
        a.ai_update(3001, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, ids::PAUSE);
        assert_eq!(base.placed, [true, false]);
    }

    #[test]
    fn the_dead_creatures_gate() {
        let t = table();
        let mut base = Base::default();
        let view = |dead, party_member, hit_points| Some(ServerView { dead, party_member, hit_points, ..ServerView::default() });
        // Dead: nothing but the deaths 0x2716, 0x2718 and 0x27ac plays.
        let mut a = animator();
        a.server = view(true, false, -11);
        assert!(!a.set_animation(ids::WALK, false, &mut base, &t));
        assert!(!a.set_animation(ids::PAUSE, false, &mut base, &t));
        assert!(base.played.is_empty());
        for death in [0x2716, 0x2718, 0x27ac] {
            assert!(a.set_animation(death, false, &mut base, &t), "{death:#x}");
        }
        // A party member at 0 hit points (or below) is down; at 1 it is not; a creature at 0
        // that isn't a party member and isn't dead is not.
        for (party, hp, gated) in [(true, 0, true), (true, -4, true), (true, 1, false), (false, 0, false)] {
            let mut a = animator();
            a.server = view(false, party, hp);
            assert_eq!(!a.set_animation(ids::WALK, false, &mut Base::default(), &t), gated, "party {party} hp {hp}");
        }
        // No server creature modelled: the creature takes any.
        let mut a = animator();
        assert!(a.set_animation(ids::WALK, false, &mut base, &t));
    }

    #[test]
    fn a_death_plays_its_visual_effect_once() {
        let human = AnimSet::default();
        let (row_a, row_b) = (server_to_client(0x2716, &human), server_to_client(0x2718, &human));
        let t = table_plus(&[(row_a, [1, 1, 0, 0, 0]), (row_b, [1, 1, 0, 0, 0])]);
        let mut a = animator();
        a.appearance = Some(7);
        let mut base = Base { lengths: vec![(0x27ed, 1000.0), (0x27ee, 1000.0)], ..Base::default() };
        assert!(a.set_animation(0x2716, false, &mut base, &t));
        // The effect is asked for with the creature's appearance row (the client creature is out of
        // its instance while it animates, so the scene cannot look it up).
        assert_eq!(base.death_rows, [Some(7)]);
        // The fall (0x27ed) queued, the dead loop the looping animation, the effect asked for.
        assert_eq!((base.deaths, a.looping), (1, 0x2716));
        assert_eq!(a.queue.iter().map(|q| q.id).collect::<Vec<_>>(), [0x27ed]);
        // Again: already the looping animation, no second effect.
        assert!(a.set_animation(0x2716, false, &mut base, &t));
        assert_eq!(base.deaths, 1);
        // The other death (0x2718) has its own fall and effect.
        let mut a = animator();
        assert!(a.set_animation(0x2718, false, &mut base, &t));
        assert_eq!((base.deaths, a.queue.iter().map(|q| q.id).collect::<Vec<_>>()), (2, vec![0x27ee]));
        // Another loop does not.
        let mut a = animator();
        a.set_animation(0x27ac, false, &mut base, &t);
        assert_eq!(base.deaths, 2);
    }

    #[test]
    fn the_deaths_come_with_the_update_not_the_sync() {
        let human = AnimSet::default();
        let row = server_to_client(0x2716, &human);
        let t = table_plus(&[(row, [1, 1, 0, 0, 0])]);
        let mut a = animator();
        let mut base = Base::default();
        a.sync(0x2716, 1.0, &mut base, &t);
        assert_eq!((a.current, base.deaths), (ids::PAUSE, 0));
        a.update_animation(0x2716, &mut base, &t);
        assert_eq!((a.current, a.looping, base.deaths), (0x2716, 0x2716, 1));
        // A fire-and-forget number in an update is left to the queue's path.
        let mut b = animator();
        b.update_animation(ids::HEAD_TURN_LEFT, &mut base, &table());
        assert!(b.queue.is_empty() && b.current == ids::PAUSE);
    }

    #[test]
    fn items_are_put_away_for_the_rows_that_hide_them() {
        // Row 400 hides the hands' items (HideEquippedItems), row 401 does not.
        let t = table_plus(&[(400, [1, 0, 0, 0, 1]), (401, [1, 0, 0, 0, 0])]);
        let human = AnimSet::default();
        assert!(t.hide_equipped_items(400, &human) && !t.hide_equipped_items(401, &human) && !t.hide_equipped_items(6, &human));
        assert!(!t.hide_equipped_items(5000, &human));
        let mut a = animator();
        let mut base = Base::default();
        assert!(a.set_animation(400, false, &mut base, &t));
        assert_eq!((base.hidden.clone(), a.items_hidden), (vec![true], true));
        // The next animation that doesn't hide them puts them back (TestAndReEquipweapons),
        // unless a conversation is up.
        a.dialog_state = true;
        a.set_animation(401, false, &mut base, &t);
        assert_eq!((base.hidden.len(), a.items_hidden), (1, true));
        a.dialog_state = false;
        a.set_animation(ids::PAUSE, false, &mut base, &t);
        assert_eq!((base.hidden.clone(), a.items_hidden), (vec![true, false], false));
        // From the queue: hidden as it plays, back when the looping animation is set again.
        let t = table_plus(&[(400, [1, 0, 1, 0, 1])]);
        let mut a = animator();
        let mut base = Base::default();
        a.add_fire_forget(400, FireForget::Plain, &mut base, &t);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!((base.hidden.clone(), a.current), (vec![true], 400));
        a.ai_update(1001, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!((a.current, base.hidden.clone()), (ids::PAUSE, vec![true, false]));
        // Computer terminal regression: animation finishes while dialog_state=true, leaving
        // current=PAUSE and items_hidden=true; closing the computer (ai_update with blocked=false)
        // must immediately restore equipped weapons!
        let mut a = animator();
        let mut base = Base::default();
        assert!(a.set_animation(400, false, &mut base, &t));
        a.dialog_state = true;
        assert!(a.set_animation(ids::PAUSE, false, &mut base, &t));
        assert!(a.items_hidden, "weapons stay hidden while computer/dialog is open");
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert!(!a.items_hidden, "weapons must reappear immediately when computer/dialog closes");
        assert_eq!(base.hidden, vec![true, false]);
    }

    #[test]
    fn the_injured_pause() {
        let mut a = animator();
        assert_eq!(a.pause_ready(), ids::PAUSE);
        let hurt = ServerView { injured: true, ..ServerView::default() };
        // Injured: 0x276c; the party's first character with the camera mode 5: the plain pause;
        // not injured: the plain pause; in combat mode: ready.
        a.server = Some(hurt);
        assert_eq!(a.pause_ready(), ids::PAUSE_INJURED);
        a.server = Some(ServerView { camera_leader: true, ..hurt });
        assert_eq!(a.pause_ready(), ids::PAUSE);
        a.server = Some(ServerView::default());
        assert_eq!(a.pause_ready(), ids::PAUSE);
        a.server = Some(hurt);
        a.combat = true;
        assert_eq!(a.pause_ready(), ids::READY);
    }

    #[test]
    fn an_injured_creature_walks_runs_and_pauses_hurt() {
        let mut a = animator();
        for id in [ids::WALK, ids::RUN, ids::PAUSE, ids::READY, 0x2745] {
            assert_eq!(a.injured_variant(id), id);
        }
        a.server = Some(ServerView { injured: true, ..ServerView::default() });
        assert_eq!([ids::WALK, ids::RUN, ids::PAUSE, ids::READY, 0x2745].map(|id| a.injured_variant(id)), [0x276d, 0x276e, 0x276c, ids::READY, 0x2745]);
        a.server = Some(ServerView { injured: true, camera_leader: true, ..ServerView::default() });
        assert_eq!(a.injured_variant(ids::WALK), ids::WALK);
    }

    #[test]
    fn the_weapon_draw() {
        let t = table();
        let mut base = Base::default();
        // Still: a fire-and-forget animation of 1500 ms at speed 1, shown at once; the pending
        // draw cleared.
        let mut a = animator();
        a.draw_pending = DRAW;
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert!(a.queue.is_empty() && a.draw_pending == NO_DRAW && a.current == DRAW);
        assert_eq!(a.remaining, DRAW_MS as i32);
        assert_eq!(base.played.last().map(|p| (p.0, p.1, p.2)), Some((DRAW, 1.0, 1)));
        // While the game is paused by combat it waits, and plays when the pause ends.
        let mut a = animator();
        a.paused_by_combat = true;
        a.weapon_changed(false, true, &mut base);
        assert_eq!(a.draw_pending, DRAW);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!((a.current, a.queue.len()), (ids::PAUSE, 0));
        a.paused_by_combat = false;
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!((a.current, a.draw_pending), (DRAW, NO_DRAW));
        // The player moving: the draw is the overlay of 0x27ad's row, once (flags 8 | 1), and
        // stays pending.
        let mut a = animator();
        a.input_moving = true;
        a.weapon_changed(false, true, &mut base);
        let row = server_to_client(DRAW_MOVING, &a.set);
        assert_eq!(base.overlays.last(), Some(&(row, 1.0, 9)));
        assert!(a.queue.is_empty());
        // A silent change or one the client doesn't show does nothing.
        let mut a = animator();
        let before = base.overlays.len();
        a.weapon_changed(true, true, &mut base);
        a.weapon_changed(false, false, &mut base);
        assert!(a.queue.is_empty() && a.draw_pending == NO_DRAW && base.overlays.len() == before);
    }

    /// animations.2da's columns end reads, for the rows these numbers play with
    /// the default set (a humanoid with empty hands): pause1 6, pauseinj 8, pausepsn 15 and choke
    /// 0x48 (0x27a6's row) are Pause rows (Stationary, Looping, Pause 1, as the install's), g8r1
    /// 249 (ready) loops without Pause, g8a1 247 (an attack) and cdamages 280 (0x283e's row for
    /// this set) are fire-and-forget.
    fn stance_table() -> AnimTable {
        let mut t = TwoDA::new(["name", "stationary", "looping", "fireforget", "pause"].map(String::from).to_vec());
        for row in 0..300u16 {
            let cells: [&str; 5] = match row {
                6 | 8 | 15 | 0x48 => ["pause", "1", "1", "0", "1"],
                249 => ["g8r1", "1", "1", "0", "0"],
                247 | 280 => ["ff", "1", "0", "1", "0"],
                _ => ["", "1", "0", "0", "0"],
            };
            t.push_row(row.to_string(), cells.map(String::from).to_vec());
        }
        AnimTable::new(&t)
    }

    /// One of the server's creatures showing `current` (its looping animation the same).
    fn showing(current: u16, ai_state: u8) -> Animator {
        let mut a = animator();
        a.server = Some(ServerView::default());
        a.server_moved = true;
        (a.current, a.looping, a.ai_state) = (current, current, ai_state);
        a
    }

    #[test]
    fn a_creature_with_an_attack_queued_stands_ready() {
        let t = stance_table();
        for state in [2u8, 3, 0xe] {
            let mut a = showing(ids::PAUSE, state);
            a.server_moved_stance(&mut Base::default(), &t);
            assert_eq!((a.current, a.looping), (ids::READY, ids::READY), "state {state}");
        }
        // Any other state leaves the pause; so does a number whose row is no Pause (the walk).
        for state in [0u8, 1, 10, 0x10, 0x21, 0xff] {
            let mut a = showing(ids::PAUSE, state);
            a.server_moved_stance(&mut Base::default(), &t);
            assert_eq!(a.current, ids::PAUSE, "state {state}");
        }
        let mut a = showing(ids::WALK, 2);
        a.server_moved_stance(&mut Base::default(), &t);
        assert_eq!(a.current, ids::WALK);
        // The poisoned pause (0x274a, row 15) is a Pause row too.
        let mut a = showing(0x274a, 2);
        a.server_moved_stance(&mut Base::default(), &t);
        assert_eq!(a.current, ids::READY);
    }

    #[test]
    fn ready_goes_back_to_the_pause_out_of_the_fight() {
        let t = stance_table();
        // Ready, no combat state and the combat mode not 1: SetAnimation(10000, 0, 0).
        let mut a = showing(ids::READY, 0);
        a.server_moved_stance(&mut Base::default(), &t);
        assert_eq!((a.current, a.looping), (ids::PAUSE, ids::PAUSE));
        // In combat mode, or with an attack queued, it stays.
        let mut a = showing(ids::READY, 0);
        a.combat = true;
        a.server_moved_stance(&mut Base::default(), &t);
        assert_eq!(a.current, ids::READY);
        let mut a = showing(ids::READY, 2);
        a.server_moved_stance(&mut Base::default(), &t);
        assert_eq!(a.current, ids::READY);
    }

    #[test]
    fn a_hurt_creature_the_server_moves_pauses_hurt() {
        let t = stance_table();
        let hurt = ServerView { injured: true, ..ServerView::default() };
        // A Pause row (but 0x27a6) of an injured creature: the injured pause (0x276c).
        for id in [ids::PAUSE, 0x274a] {
            let mut a = showing(id, 0);
            a.server = Some(hurt);
            a.server_moved_stance(&mut Base::default(), &t);
            assert_eq!((a.current, a.looping), (ids::PAUSE_INJURED, ids::PAUSE_INJURED));
        }
        let mut a = showing(0x27a6, 0);
        a.server = Some(hurt);
        a.server_moved_stance(&mut Base::default(), &t);
        assert_eq!(a.current, 0x27a6);
        // The party's first character with the camera mode 5 keeps the plain pause.
        let mut a = showing(ids::PAUSE, 0);
        a.server = Some(ServerView { camera_leader: true, ..hurt });
        a.server_moved_stance(&mut Base::default(), &t);
        assert_eq!(a.current, ids::PAUSE);
        // The rules run in order and read again each time: ready out of the fight goes to
        // the pause and on to the injured pause in one frame (the arena's 0x80000002 at 323.8 s
        // in livebatch CA1: ready, then 0x276c as the loop, with no pause frame between).
        let mut a = showing(ids::READY, 0);
        a.server = Some(hurt);
        a.server_moved_stance(&mut Base::default(), &t);
        assert_eq!((a.current, a.looping), (ids::PAUSE_INJURED, ids::PAUSE_INJURED));
        // With an attack queued the pause becomes ready, which is no Pause row: no injured pause.
        let mut a = showing(ids::PAUSE, 2);
        a.server = Some(hurt);
        a.server_moved_stance(&mut Base::default(), &t);
        assert_eq!(a.current, ids::READY);
    }

    #[test]
    fn the_stance_comes_after_the_fire_and_forget_in_the_frame() {
        // AIUpdate: runs AnimateFireAndForget, then the stance: an attack whose
        // time is up hands back to the loop (the pause) and, with the attack still queued on the
        // server, the pause becomes ready in the same frame.
        let t = stance_table();
        let mut base = Base::default();
        let mut a = showing(ids::PAUSE, 2);
        a.add_fire_forget(247, FireForget::Attack { duration_ms: 1500, next: None }, &mut base, &t);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!((a.current, a.remaining), (247, 1500));
        a.ai_update(1501, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!((a.current, a.looping), (ids::READY, ids::READY));
        // A creature AIUpdate doesn't take for (the driven player, a follower) keeps
        // the pause.
        let mut a = showing(ids::PAUSE, 2);
        a.server_moved = false;
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, ids::PAUSE);
    }

    #[test]
    fn a_hit_reaction_without_its_animation_shows_fifty_ms() {
        // The server's damage effect sets 0x283e; the sync queues it as a
        // fire-and-forget number (its row, cdamages 280 for this set, is FireForget) for its length
        // over the speed: 0 for a model without the animation. GetTopFireForgetAnimation shows it
        // for at least 0x32 ms. The game's arena (CA1): 0x283e with 50 ms left on the unarmed
        // fighters, then the loop again.
        let t = stance_table();
        let mut base = Base { lengths: vec![(0x283e, 0.0)], ..Base::default() };
        let mut a = showing(ids::READY, 0);
        a.combat = true;
        a.sync(0x283e, 1.0, &mut base, &t);
        assert_eq!(a.queue.len(), 1);
        assert_eq!(a.queue[0].time, 0);
        a.ai_update(16, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!((a.current, a.remaining), (0x283e, 50));
        a.ai_update(51, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!(a.current, ids::READY);
    }

    #[test]
    fn a_knocked_down_creature_dies_where_it_lies() {
        // SetAnimation(0x27ac) from the knockdown loop 0x28a0 (row 0x54): the queue cut
        // (AbortFireForgetAnimation(1)), then for a humanoid the kind-5 pair 0x55 (g1y1) and 0x176
        // (die3): 0x55 for its length at the speed its length over that, 0x176 for the first's
        // length plus 0x55's at its own length over
        // that; 0x27ac (dead3, row 0x177) the loop. The game's arena:
        // 0x55 with 1066 ms left and one queued, then 0x176 with 1037 left 1096 ms later (2132
        // less the lateness), then 0x27ac.
        let t = table_plus(&[(0x54, [1, 1, 0, 0, 0]), (0x177, [1, 1, 0, 0, 0]), (0x55, [1, 0, 1, 0, 0]), (0x176, [1, 0, 1, 0, 0])]);
        let mut base = Base { lengths: vec![(0x55, 1066.0), (0x176, 1037.0)], ..Base::default() };
        let mut a = animator();
        assert!(a.set_animation(0x28a0, false, &mut base, &t));
        assert_eq!((a.current, a.looping), (0x28a0, 0x28a0));
        assert!(a.set_animation(0x27ac, false, &mut base, &t));
        assert_eq!((a.current, a.looping), (0x27ac, 0x27ac));
        assert_eq!(a.queue.iter().map(|q| (q.id, q.time)).collect::<Vec<_>>(), [(0x55, 1066), (0x176, 2132)]);
        assert_eq!(a.queue[1].speed.to_bits(), (1037.0f32 / 2132.0).to_bits());
        a.ai_update(33, false, &mut Seq(vec![]), &mut base, &t);
        assert_eq!((a.current, a.remaining, a.queue.len()), (0x55, 1066, 1));
        let mut frames = 0;
        while a.current == 0x55 {
            a.ai_update(33, false, &mut Seq(vec![]), &mut base, &t);
            frames += 1;
        }
        // 1066 ms run down by 33 a frame: the 33rd frame takes it below 0; 0x176 shows that frame,
        // its time cut by how late it is (the frames before it).
        assert_eq!((frames, a.current), (33, 0x176));
        assert_eq!(a.remaining, 2132 - 33 * 33);
        while a.current == 0x176 {
            a.ai_update(33, false, &mut Seq(vec![]), &mut base, &t);
        }
        assert_eq!((a.current, a.queue.len()), (0x27ac, 0));
    }

    #[test]
    fn crate_open_0x275b_and_computer_typing_never_freeze_or_stick_player() {
        // Row 0x2b (usecomp 0x278d): stationary FF; Row 0x2c (usecomplp 0x2789): stationary loop;
        // Row 0x30 (unlockcntr 0x2793): stationary FF with hideequippeditems=1.
        let t = table_plus(&[
            (0x2b, [1, 0, 1, 0, 0]),
            (0x2c, [1, 1, 0, 0, 0]),
            (0x30, [1, 0, 1, 0, 1]),
        ]);
        let mut base = Base {
            lengths: vec![(0x278d, 5000.0), (0x2789, 1567.0), (0x2793, 1667.0)],
            ..Base::default()
        };

        // 1. Placeable OPEN_ANIMATION (0x275b) synced onto a humanoid creature is ignored so it
        // never gets stuck as an out-of-range stationary row.
        let mut a = animator();
        a.sync(0x275b, 1.0, &mut base, &t);
        assert_eq!(a.current, ids::PAUSE);
        assert_eq!(a.looping, ids::PAUSE);

        // 2. Computer typing loop (0x2789 usecomplp) clears out of `looping` when the player
        // walks away so stopping or finishing an FF clip never snaps back into mid-air typing!
        a.sync(0x2789, 1.0, &mut base, &t);
        assert_eq!((a.current, a.looping), (0x2789, 0x2789));
        assert!(a.set_animation(ids::RUN, false, &mut base, &t));
        assert_eq!(a.current, ids::RUN);
        assert_eq!(a.looping, ids::PAUSE, "locomotion must clear usecomplp from looping");
        a.abort_fire_forget(false, &mut base, &t);
        assert_eq!(a.current, ids::PAUSE, "stopping after walking must return to PAUSE, not usecomplp");

        // 3. CloseDialog reset (`keep = true`) immediately aborts active 5s `usecomp` (0x278d).
        a.sync(0x278d, 1.0, &mut base, &t);
        a.animate_fire_and_forget(16, &mut base, &t);
        assert_eq!(a.current, 0x278d);
        assert!(a.remaining > 0);
        assert!(a.set_animation(ids::PAUSE, true, &mut base, &t));
        assert_eq!(a.current, ids::PAUSE);
        assert_eq!(a.remaining, 0);

        // 4. Duplicate `unlockcntr` (0x2793) syncs do not stack, and starting locomotion clears
        // the unlock timer/queue and restores hidden equipped items cleanly.
        a.sync(0x2793, 1.0, &mut base, &t);
        a.sync(0x2793, 1.0, &mut base, &t);
        assert_eq!(a.queue.len(), 1, "repeated unlockcntr syncs must not duplicate");
        a.animate_fire_and_forget(16, &mut base, &t);
        assert_eq!(a.current, 0x2793);
        assert!(a.items_hidden, "unlockcntr hides equipped items while unlocking");
        assert!(a.set_animation(ids::WALK, false, &mut base, &t));
        assert_eq!(a.current, ids::WALK);
        assert_eq!(a.remaining, 0);
        assert!(!a.items_hidden, "walking out of unlockcntr must restore equipped items");
    }
}
