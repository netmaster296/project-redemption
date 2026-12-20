//! Kept elsewhere because the scene lacks the field the host would need (each answered here as noted):
//! - turn and slide are `Scene::drive_creature`'s, run by playsim and window.rs before the frame with
//! the server's position and facing: the host's
//! is AnimateFireAndForget and, for a creature playsim drives (`Animator::server_moved`), its end
//! - the follower's frame is `Scene::follow_creature`'s, run by
//! playsim with the follow record it works out from the server's moves: reads 0 here, and the follower takes
//! part (AnimateFireAndForget)
//! - the driven player is the one `Scene::drive_pick` names this frame ( 1; the GUI's talkers, are
//! not the player then)
//! - the death gate's ground normal is the Z axis (the walkmesh is the play's, not the scene's) and
//! tilt is not applied (the scene sets the instance's facing: `set_transform`)
//!
//! `TSL_ANIM_DEBUG=1` prints `anim: fidget:...` when AIUpdate queues a fidget and `anim: death gate:...` when a
//! creature's gate turns.

use crate::client_anim::{AnimTable, ClientCreature, FireForget, Rand};
use crate::creature_ai::{self as ai, AiHost};
use crate::creature_combat::{Bits3, Mem};
use crate::creature_equip::Block;
use crate::creature_state::{APP_MANAGER, EXO_BASE};
use crate::scene::SceneBase;

const THIS: u32 = 0x0001_0000;
const BASE: u32 = 0x0002_0000;
const APPEARANCE: u32 = 0x0002_1000;
const SERVER: u32 = 0x0003_0000;
const GUI: u32 = 0x0004_0000;
const OPTIONS: u32 = 0x0004_1000;
const PARTY: u32 = 0x0004_2000;
const MANAGER: u32 = 0x0005_0000;
const CLIENT_APP: u32 = 0x0005_1000;
const SERVER_APP: u32 = 0x0005_2000;
const EXO: u32 = 0x0005_3000;
const TIMERS: u32 = 0x0005_4000;
const WORLD_TIMER: u32 = 0x0006_0000;
const MODULE: u32 = 0x0006_1000;

/// The fields AIUpdate keeps of its own, per creature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AiFields {
    pub world: (u32, u32),
    /// : the frame's milliseconds.
    pub frame: u32,
    pub f0: u32,
    pub t15c: u32,
    pub t160: u32,
    pub t328: u32,
    /// (-1: none) and : the low-resolution countdown and the time it was last taken.
    pub low: u32,
    pub low_at: u32,
    /// The first frame has set the world time.
    pub started: bool,
    /// The death gate's last verdict (for TSL_ANIM_DEBUG).
    pub dead: Option<bool>,
    /// Whether this creature currently has an active rolling/shuffling walk loop (R2-35, R2-49).
    pub walk_loop_playing: bool,
    /// Last world position observed by `walk_sound` and accumulated stationary milliseconds,
    /// so a droid standing still at a door never plays a stuck rolling/whirring loop.
    pub last_walk_pos: Option<[f32; 3]>,
    pub still_ms: u32,
}

impl Default for AiFields {
    fn default() -> AiFields {
        AiFields {
            world: (0, 0),
            frame: 0,
            f0: 0,
            t15c: ai::TIMER_15C,
            t160: ai::TIMER_160,
            t328: 0,
            low: u32::MAX,
            low_at: 0,
            started: false,
            dead: None,
            walk_loop_playing: false,
            last_walk_pos: None,
            still_ms: 0,
        }
    }
}

/// What the driven player's takes: the drive's forward speed (m/s) and the gait (`Scene::drive_pick`).
pub type DrivePick = (f32, crate::motion::Gait);

/// A scene creature as AIUpdate's host.
pub struct SceneAi<'a, 'b, R: Rand> {
    pub c: &'a mut ClientCreature,
    pub base: &'a mut SceneBase<'b>,
    pub table: &'a AnimTable,
    pub rand: &'a mut R,
    pub globals: &'a mut Vec<(u32, u32)>,
    /// The scene's client clock (ms) and the player creature's id.
    pub now: u64,
    pub player: u32,
    pub id: u32,
    /// The in-game GUI's (a conversation up: the fidgets wait).
    pub held: bool,
    pub position: [f32; 3],
    pub facing: [f32; 3],
    pub ground_tilt: u32,
    /// The drive's pick for this frame.
    pub drive: Option<DrivePick>,
    /// The fidget queued this frame: (the fidget, the timer and the due before).
    pub fidget: Option<(u16, u32, u32)>,
    pub drove: bool,
    pub left: Option<u16>,
    /// Cached room walkmesh faces for `ground_normal` (R2-36 sloped-floor `GROUNDTILT`).
    pub ground_faces: std::rc::Rc<Vec<([glam::Vec3; 3], u32)>>,
    /// Rolling/shuffling loop descriptor from `footstepsounds.2da` (`Rolling`, priority group, `PitchOffset`).
    pub walk_loop: Option<(String, u8, f32)>,
    /// Tilted up-vector written by `anim_base_tilt` this frame.
    pub tilt_up: Option<glam::Vec3>,
}

impl<R: Rand> SceneAi<'_, '_, R> {
    fn field(&self, offset: u32) -> u32 {
        let a = &self.c.anim;
        let f = &self.c.ai;
        let v3 = |v: [f32; 3], k: u32| v[(k / 4) as usize].to_bits();
        match offset {
            4 => self.id,
            0x24 | 0x28 | 0x2c => v3(self.position, offset - 0x24),
            0x1e4 | 0x1e8 | 0x1ec => v3(self.position, offset - 0x1e4),
            0x30 | 0x34 | 0x38 => v3(self.facing, offset - 0x30),
            0x3c => f.world.0,
            0x40 => f.world.1,
            0x44 => f.frame,
            0x48 => u32::from(a.current),
            0x50 => u32::from(a.out_of_place),
            0x68 => BASE,
            0x90 => 1,
            0xf0 => f.f0,
            0x138 => u32::from(a.combat),
            0x15c => f.t15c,
            0x160 => f.t160,
            0x224 => APPEARANCE,
            0x328 => f.t328,
            0x3a8 => a.fidget.elapsed,
            0x3ac => a.fidget.due,
            0x3c0 => u32::from(self.drive.is_some()),
            0x45c => u32::from(a.draw_pending),
            0x464 => f.low,
            0x468 => f.low_at,
            _ => 0,
        }
    }

    fn set_field(&mut self, offset: u32, value: u32) {
        let f = &mut self.c.ai;
        match offset {
            0x3c => f.world.0 = value,
            0x40 => f.world.1 = value,
            0x44 => f.frame = value,
            0xf0 => f.f0 = value,
            0x15c => f.t15c = value,
            0x160 => f.t160 = value,
            0x328 => f.t328 = value,
            0x3a8 => self.c.anim.fidget.elapsed = value,
            0x3ac => self.c.anim.fidget.due = value,
            0x464 => f.low = value,
            0x468 => f.low_at = value,
            _ => {}
        }
    }
}

impl<R: Rand> Block for SceneAi<'_, '_, R> {
    fn dword(&self, offset: usize) -> u32 {
        self.field(offset as u32)
    }
    fn set_dword(&mut self, offset: usize, value: u32) {
        self.set_field(offset as u32, value);
    }
}

impl<R: Rand> Mem for SceneAi<'_, '_, R> {
    fn this(&self) -> u32 {
        THIS
    }
    fn peek(&self, object: u32, offset: u32) -> u32 {
        let at = object.wrapping_add(offset);
        let server = self.c.anim.server;
        match at {
            x if (THIS..THIS + 0x480).contains(&x) => self.field(x - THIS),
            x if x == BASE + 0xc4 => u32::from(self.c.anim.set.humanoid) << 16,
            x if x == APPEARANCE + 0x38 => self.ground_tilt,
            x if x == SERVER + 0x11ac => u32::from(server.is_some_and(|s| s.party_member)),
            x if x == GUI + 0xcc => u32::from(self.held),
            x if x == MANAGER + 4 => CLIENT_APP,
            x if x == MANAGER + 8 => SERVER_APP,
            x if x == EXO + 4 => TIMERS,
            _ => 0,
        }
    }
    fn poke(&mut self, object: u32, offset: u32, value: u32) {
        let at = object.wrapping_add(offset);
        if (THIS..THIS + 0x480).contains(&at) {
            self.set_field(at - THIS, value);
        }
    }
    fn global(&self, address: u32) -> u32 {
        match address {
            APP_MANAGER => MANAGER,
            EXO_BASE => EXO,
            x if x == ai::UP + 8 => 1.0f32.to_bits(),
            _ => self.globals.iter().rev().find(|g| g.0 == address).map_or(0, |g| g.1),
        }
    }
    fn exo_text(&self, _address: u32) -> String {
        String::new()
    }
}

impl<R: Rand> AiHost for SceneAi<'_, '_, R> {
    fn low_resolution_timer(&mut self, _timers: u32) -> u32 {
        self.now as u32
    }
    fn object_world_timer(&mut self, _app: u32, _id: u32) -> u32 {
        WORLD_TIMER
    }
    fn world_time(&mut self, _timer: u32) -> (u32, u32) {
        (0, self.now as u32)
    }
    fn world_timer(&mut self, _app: u32) -> u32 {
        WORLD_TIMER
    }
    fn subtract_world_times(&mut self, _timer: u32, _day: u32, ms: u32, _day2: u32, ms2: u32) -> (u32, u32) {
        (0, ms.wrapping_sub(ms2))
    }
    fn paused_by_combat(&mut self, _app: u32) -> u32 {
        u32::from(self.c.anim.paused_by_combat)
    }
    fn in_game_gui(&mut self, _app: u32) -> u32 {
        GUI
    }
    fn player_creature_id(&mut self, _app: u32) -> u32 {
        self.player
    }
    fn party(&mut self, _app: u32) -> u32 {
        PARTY
    }
    fn party_index(&mut self, _party: u32, _id: u32) -> u32 {
        0
    }
    fn module(&mut self, _app: u32) -> u32 {
        MODULE
    }
    fn client_options(&mut self, _app: u32) -> u32 {
        OPTIONS
    }
    fn client_ai_master(&mut self, _app: u32) -> u32 {
        0
    }
    fn game_object_array(&mut self, _app: u32) -> u32 {
        0
    }
    fn gui_talker(&mut self, _gui: u32, _id: u32) -> u32 {
        0
    }
    fn rand(&mut self) -> i32 {
        self.rand.rand()
    }
    fn attack_data_ctor(&mut self, _at: u32) {}
    fn atexit(&mut self, _function: u32) {}
    fn set_global(&mut self, address: u32, value: u32) {
        self.globals.retain(|g| g.0 != address);
        self.globals.push((address, value));
    }
    fn play_draw_animation(&mut self, id: u32) {
        self.c.anim.play_draw(id as u16, self.base);
    }
    fn add_fire_forget_animation(&mut self, id: u32, _data: u32) {
        // AIUpdate's only AddFireForgetAnimation is the fidget's.
        self.fidget = Some((id as u16, self.c.anim.fidget.elapsed, self.c.anim.fidget.due));
        self.c.anim.add_fire_forget(id as u16, FireForget::Plain, self.base, self.table);
    }
    fn update_pop_up_bubble(&mut self) {}
    fn drive_animation_blocked(&mut self) -> u32 {
        if self.c.anim.server.is_some_and(|s| s.debilitated) {
            return 1;
        }
        let standing = self.drive.is_some_and(|(forward, _)| forward.abs() < 1e-4);
        let cur = self.c.anim.current;
        // Never block transitioning out of WALK/RUN (non-stationary, looping==0, fireforget==0)
        // or standing with stale queue/remaining from a prior FF clip (prevents permanent walk deadlock).
        if !self.table.stationary(cur, &self.c.anim.set) {
            return 0;
        }
        let non_idle = !matches!(
            cur,
            crate::client_anim::ids::PAUSE
                | crate::client_anim::ids::READY
                | crate::client_anim::ids::PAUSE_INJURED
        );
        let action_anim = non_idle && self.c.anim.server.is_some_and(|s| s.actions_pending);
        let is_flourish = matches!(cur, 0x27ae | 0x2806);
        let playing_ff = !self.c.anim.queue.is_empty()
            || (self.c.anim.remaining > 0 && (is_flourish || self.table.fire_and_forget(cur, &self.c.anim.set)));
        u32::from(standing && (playing_ff || action_anim))
    }
    fn server_moved_frame(&mut self) {
        let ms = self.c.ai.frame;
        self.c.anim.animate_fire_and_forget(ms, self.base, self.table);
        if self.c.anim.server_moved {
            self.c.anim.server_moved_stance(self.base, self.table);
        }
    }
    fn animate_fire_and_forget(&mut self) {
        let ms = self.c.ai.frame;
        self.c.anim.animate_fire_and_forget(ms, self.base, self.table);
    }
    fn drive_animation(&mut self) {
        let Some((forward, gait)) = self.drive else { return };
        // If standing still after a walk/run with a fire-and-forget action animation (e.g.
        // `disablemine` 0x279d) already queued, return to `self.c.anim.looping` instead of letting
        // `drive_animation` pick a different looping stance (PAUSE vs READY) that clears `queue`.
        if forward.abs() < 1e-4
            && !self.table.stationary(self.c.anim.current, &self.c.anim.set)
            && !self.c.anim.queue.is_empty()
        {
            let looping = self.c.anim.looping;
            self.c.anim.speed = 1.0;
            self.c.anim.set_animation(looping, false, self.base, self.table);
            self.drove = true;
            return;
        }
        let ms = self.c.ai.frame;
        let mut m = crate::motion_scene::SceneMotion::new(self.c, self.base, self.table, ms, gait);
        m.forward = forward;
        crate::creature_motion::drive_animation(&mut m);
        let current = m.c.anim.current;
        let left = crate::creature_motion::Striding::dialog_animation(&m, current).then_some(current);
        self.drove = true;
        self.left = left;
    }
    fn follow_animation_update(&mut self) {}
    fn move_creature_to_position(&mut self, _position: Bits3) {}
    fn server_creature(&mut self) -> u32 {
        if self.c.anim.server.is_some() { SERVER } else { 0 }
    }
    fn following(&mut self, _creature: u32) -> u32 {
        0
    }
    fn server_dead(&mut self, _creature: u32) -> u32 {
        u32::from(self.c.anim.server.is_some_and(|s| s.dead))
    }
    fn server_hit_points(&mut self, _creature: u32) -> i16 {
        self.c.anim.server.map_or(0, |s| s.hit_points)
    }
    fn is_object_corpse(&mut self, _area: u32, _id: u32) -> u32 {
        0
    }
    fn ground_normal(&mut self, _app: u32, position: Bits3) -> Bits3 {
        let [x, y, z] = position.map(f32::from_bits);
        let mut best: Option<(f32, glam::Vec3)> = None;
        for &(t, _) in self.ground_faces.iter() {
            if let Some(h) = crate::combat_fx::vertical_hit(t, x, y)
                && h <= z + 1.0
                && h >= z - 5.0
                && best.is_none_or(|(b, _)| h > b)
            {
                let mut n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
                if n.z < 0.0 {
                    n = -n;
                }
                if n.length_squared() > 0.25 {
                    best = Some((h, n));
                }
            }
        }
        let n = best.map_or(glam::Vec3::Z, |(_, n)| n);
        [n.x, n.y, n.z].map(f32::to_bits)
    }
    fn pitch(&mut self, v: Bits3) -> f32 {
        crate::combat_fx::vector_pitch(v.map(f32::from_bits))
    }
    fn anim_base_tilt(&mut self, _base: u32, direction: Bits3, _facing: Bits3) {
        let d = glam::Vec3::from(direction.map(f32::from_bits)).normalize_or(glam::Vec3::Z);
        self.tilt_up = Some(if d.z > 0.0 { d } else { glam::Vec3::Z });
    }
    fn combat_frame(&mut self) {}
    fn update_visual_effects(&mut self) {}
    fn void_return(&mut self) {}
    fn item_in_slot(&mut self, _inventory: u32, _slot: u32) -> u32 {
        0
    }
    fn power_server_item(&mut self, _item: u32, _a: u32, _b: u32, _c: u32) {}
    fn sound_set_position(&mut self, _sound: u32, _position: Bits3, _distance: f32) {}
    fn sound_set_3d(&mut self, _sound: u32, _on: u32) {}
    fn sound_play(&mut self, _sound: u32) {}
    fn compute_weapon_overlays(&mut self, _a: u32, _b: u32) {}
    fn appearance_back(&mut self) {}
    fn re_attach_camera(&mut self) {}
    fn fade_object(&mut self) -> u32 {
        0
    }
    fn ai_list_remove(&mut self, _list: u32, _object: u32) {}
    fn array_delete(&mut self, _array: u32, _id: u32) -> (u8, u32) {
        (1, 0)
    }
    fn delete_self(&mut self, _flag: u32) {}
    fn highlight(&mut self, _on: u32, _value: f32) {}
    fn anim_base_d4(&mut self, _base: u32) {}
    fn anim_base_c4(&mut self, _base: u32, _player: u32) {}
    fn walk_sound(&mut self) {
        let inst_rate = self.base.scene.instances.get(self.base.instance).map_or(0.0, |i| i.rate);
        let stationary_still = walk_loop_suppressed(&mut self.c.ai, self.position, inst_rate);
        let Some((ref sound, group, pitch_offset)) = self.walk_loop else {
            if self.c.ai.walk_loop_playing {
                self.c.ai.walk_loop_playing = false;
                crate::sound_calls::push(crate::sound_calls::Call::WalkLoop {
                    object: self.id,
                    sound: None,
                    group: 0x12,
                    at: self.position,
                    pitch_scale: 1.0,
                });
            }
            return;
        };
        let mode = if stationary_still { None } else { crate::creature_loop::loop_mode(self.c.anim.current) };
        match mode {
            Some(mode) => {
                let pitch_scale = if mode != 0 { (1.0 + pitch_offset).clamp(0.5, 2.0) } else { 1.0 };
                self.c.ai.walk_loop_playing = true;
                crate::sound_calls::push(crate::sound_calls::Call::WalkLoop {
                    object: self.id,
                    sound: Some(sound.clone()),
                    group,
                    at: self.position,
                    pitch_scale,
                });
            }
            None if self.c.ai.walk_loop_playing => {
                self.c.ai.walk_loop_playing = false;
                crate::sound_calls::push(crate::sound_calls::Call::WalkLoop {
                    object: self.id,
                    sound: None,
                    group,
                    at: self.position,
                    pitch_scale: 1.0,
                });
            }
            None => {}
        }
    }
}

/// Tracks whether a creature's world XY position has stalled or its animation playback rate is
/// effectively frozen, so rolling/shuffling droid loops never keep humming while stationary.
/// Anchors `last_walk_pos` only when displacement exceeds the jitter threshold so slow-crawling
/// droids at high FPS (sub-millimetre per-frame steps) accumulate displacement instead of being
/// falsely treated as stationary.
fn walk_loop_suppressed(ai: &mut AiFields, position: [f32; 3], inst_rate: f32) -> bool {
    let moved = match ai.last_walk_pos {
        Some(prev) => {
            let dx = position[0] - prev[0];
            let dy = position[1] - prev[1];
            dx * dx + dy * dy > 1e-6
        }
        None => {
            ai.last_walk_pos = Some(position);
            false
        }
    };
    if moved {
        ai.last_walk_pos = Some(position);
        ai.still_ms = 0;
    } else {
        ai.still_ms = ai.still_ms.saturating_add(ai.frame);
    }
    ai.still_ms >= 120 || inst_rate < 0.05
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn droid_walk_loop_stops_when_stationary_or_frozen() {
        let mut ai = AiFields::default();
        ai.frame = 50;

        // First sample seeds last_walk_pos; frozen animation rate (< 0.05) immediately suppresses.
        assert!(walk_loop_suppressed(&mut ai, [0.0, 0.0, 0.0], 0.01));

        // Moving with active animation playback resets stillness and allows the rolling loop.
        assert!(!walk_loop_suppressed(&mut ai, [0.25, 0.0, 0.0], 1.0));
        assert_eq!(ai.still_ms, 0);

        // Standing still at a door for < 120 ms tolerates a brief 1-frame pause, then stops at >= 120 ms.
        assert!(!walk_loop_suppressed(&mut ai, [0.25, 0.0, 0.0], 1.0));
        assert!(!walk_loop_suppressed(&mut ai, [0.25, 0.0, 0.0], 1.0));
        assert!(walk_loop_suppressed(&mut ai, [0.25, 0.0, 0.0], 1.0));
        assert_eq!(ai.still_ms, 150);

        // Resuming movement clears the stillness counter cleanly.
        assert!(!walk_loop_suppressed(&mut ai, [0.5, 0.0, 0.0], 1.0));
        assert_eq!(ai.still_ms, 0);
    }
}
