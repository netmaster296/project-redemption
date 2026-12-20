//! CSWMiniGame (0x11c bytes) and its small functions.

use crate::objects::ResRef;
use crate::{Gob, State6, V3};

/// A track (0x1c bytes, CSWMiniGame::AddTrack): its model's name and where it starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub name: ResRef,
    pub position: V3,
}

/// An explosion left by a bullet (0x20 bytes, HitCheckBullet): the bullet's Gob (a safe pointer),
/// where it hit and its turn, put back on the Gob by the next frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Explosion {
    pub gob: Gob,
    pub position: V3,
    pub orientation: [f32; 4],
}

/// CSWMiniGame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MiniGame {
    /// : the music (a streaming sound source).
    pub music: u32,
    /// : the camera.
    pub camera: u32,
    /// : the player's object id (None: no player).
    pub player: Option<u32>,
    pub area: u32,
    /// : the enemies' object ids.
    pub enemies: Vec<u32>,
    pub tracks: Vec<Track>,
    /// : the obstacles' object ids.
    pub obstacles: Vec<u32>,
    /// : the bullets in flight (safe pointers to their Gobs: 0 once the Gob is gone).
    pub bullets: Vec<Gob>,
    pub explosions: Vec<Explosion>,
    pub near_clip: f32,
    pub far_clip: f32,
    pub view_angle: f32,
    /// : the movement per second.
    pub movement: f32,
    /// : the bump plane (0 none, 1 x, 2 y, 3 z).
    pub bump_plane: i32,
    /// : the depth-of-field flags ("DOF", three bits).
    pub dof: u32,
    /// : the type (1 swoop race, 2 turret).
    pub kind: i32,
    pub axis_x: i32,
    pub axis_y: i32,
    pub lean: f32,
    pub lean_snapped: i32,
    pub use_inertia: u8,
    pub do_bumping: u8,
    /// : the music's name.
    pub music_name: ResRef,
    /// : the room the player is in.
    pub room: u32,
    /// : 1 the RK4 inertia, 0 direct movement.
    pub inertia: i32,
    /// : the input the last RK4 step ended with.
    pub last_input: V3,
    /// : the lateral acceleration.
    pub lateral: f32,
    pub state: State6,
    pub next: State6,
    /// : three floats the constructor sets to 1.
    pub scale: V3,
    /// : the party's swoop upgrade levels (swoopupgrade.2da "level" of the party table's six).
    pub upgrades: [i32; 6],
    /// : the swoop's vertical velocity.
    pub vertical: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Globals {
    pub catch_up: i32,
    pub wanted_speed: f32,
    pub applied_speed: f32,
    /// (1): the inline Quaternion x Vector skips a turn whose w is exactly 1 or -1.
    pub snap: bool,
}

impl Default for Globals {
    fn default() -> Globals {
        Globals { catch_up: 1, wanted_speed: 100.0, applied_speed: 100.0, snap: true }
    }
}
