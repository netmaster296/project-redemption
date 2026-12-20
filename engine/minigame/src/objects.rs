//! The minigame's objects as the engine lays them out (lib.rs has the map): the common
//! CSWMiniGameObject part, CSWTrackFollower, its two classes CSWMiniPlayer and CSWMiniEnemy, and
//! CSWMGObstacle.

use crate::{Gob, V3};

/// A CResRef: 16 bytes, NUL padded.
pub type ResRef = [u8; 16];

/// The empty CResRef.
pub const NO_RESREF: ResRef = [0; 16];

/// A CResRef from text, cut at 16 bytes.
pub fn resref(text: &str) -> ResRef {
    let mut r = NO_RESREF;
    for (d, s) in r.iter_mut().zip(text.bytes()) {
        *d = s;
    }
    r
}

/// The text of a CResRef (up to the first NUL), as CResRef::CopyToString gives it.
pub fn resref_text(r: &ResRef) -> String {
    let end = r.iter().position(|&b| b == 0).unwrap_or(16);
    String::from_utf8_lossy(&r[..end]).into_owned()
}

/// CResRef::IsValid: the first byte isn't NUL.
pub fn resref_valid(r: &ResRef) -> bool {
    r[0] != 0
}

/// MiniGameObjectTypes (CSWMiniGameObject +4).
pub mod kind {
    pub const PLAYER: u32 = 0;
    pub const ENEMY: u32 = 1;
    pub const OBSTACLE: u32 = 2;
}

/// A CSWMGBullet (0x28 bytes): what a gun bank fires and what a hit leaves on its target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bullet {
    pub damage: i32,
    pub speed: f32,
    pub rate_of_fire: f32,
    pub lifespan: f32,
    pub target_type: u32,
    /// : a float the engine never reads, kept as its bits.
    pub unused: u32,
    /// : the collision sound.
    pub collision_sound: ResRef,
}

impl Bullet {
    pub fn copied(&self) -> Bullet {
        let quiet = |x: f32| if x.is_nan() { f32::from_bits(x.to_bits() | 0x0040_0000) } else { x };
        Bullet {
            speed: quiet(self.speed),
            rate_of_fire: quiet(self.rate_of_fire),
            lifespan: quiet(self.lifespan),
            unused: quiet(f32::from_bits(self.unused)).to_bits(),
            ..*self
        }
    }
}

/// CSWMGTargettingParameters (0x10 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Targetting {
    /// : the horizontal spread (degrees; -1 any).
    pub horizontal_spread: f32,
    /// : the sensing radius.
    pub sensing_radius: f32,
    /// : the vertical spread (degrees; -1 any).
    pub vertical_spread: f32,
    /// : the inaccuracy.
    pub inaccuracy: f32,
}

/// CSWMiniGameObject's own fields (0x4-0x5f).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ObjectBase {
    /// : the kind (`kind::PLAYER`,...).
    pub kind: u32,
    pub event_name: String,
    pub event_gob: Gob,
    /// : the slot in the object array, the id scripts see.
    pub id: u32,
    pub delete: bool,
    /// The bullet that last hit it (CSWMGBullet in the object, filled by HitCheckBullet).
    pub last_bullet: Bullet,
    /// The name of the part the last bullet hit.
    pub last_hit_part: String,
    /// : the last bullet's shooter (an object id, 0xff none).
    pub last_shooter: u32,
    /// : the follower that last hit it or that it last hit (0xff none).
    pub last_follower: u32,
    /// : where the last bullet hit.
    pub hit_position: V3,
}

pub use crate::Sound;

/// CSWTrackFollower's fields (0x60-0x1cf) and CSWMiniEnemy's trigger byte.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Follower {
    pub base: ObjectBase,
    /// : the track model the follower rides.
    pub track: Gob,
    /// : the models, each with its "rotating" byte (8-byte entries).
    pub models: Vec<(Gob, bool)>,
    pub banks: Vec<Option<usize>>,
    /// : the loops (-1 forever).
    pub loops: i32,
    /// : the sphere radius.
    pub radius: f32,
    /// : bit 0 going (the track animation started), bit 1 dead.
    pub flags: u32,
    pub hit_points: i32,
    pub max_hit_points: i32,
    /// : the damage a bump does.
    pub bump_damage: i32,
    /// : the speed (100 the track's own).
    pub speed: f32,
    pub invincible: f32,
    pub invincible_period: f32,
    /// : the 13 script names (0 OnCreate... 12 OnHitWorld).
    pub scripts: [crate::objects::ResRef; 13],
    /// : the engine sound.
    pub engine: Option<Sound>,
    /// : the death sound.
    pub death_sound: ResRef,
    pub sound_params: [[u32; 3]; 2],
    /// : the obstacle it last hit (0xff none).
    pub last_obstacle: u32,
    pub last_fired: Bullet,
    /// : the hit points the next change adds.
    pub hp_change: i32,
    /// : CSWMiniEnemy's trigger byte.
    pub trigger: bool,
}

/// CSWMiniPlayer's fields (0x1d0-0x27f).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Player {
    pub follower: Follower,
    /// : the offset from the track point.
    pub offset: V3,
    /// : the bank (-10 to 10).
    pub bank: i32,
    /// : set by a bump this frame.
    pub bumped: bool,
    pub min_speed: f32,
    pub max_speed: f32,
    pub acceleration: f32,
    pub tunnel_positive: V3,
    pub tunnel_negative: V3,
    pub tunnel_infinite: V3,
    pub origin: V3,
    pub target_offset: V3,
    pub track_start: V3,
    pub camera_hook: Gob,
    pub camera_rotate: bool,
}
