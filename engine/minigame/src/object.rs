//! Each event runs the object's script of that number through the host ( with the
//! object's id) when one is named; the numbers are LoadScripts': 0 OnCreate, 1 OnHitBullet
//! 2 OnHitFollower, 3 OnAnimEvent, 4 OnHeartbeat, and for followers 5 OnDamage, 6 OnDeath
//! 7 OnFire, 8 OnHitObstacle, 9 OnTrackLoop, 10 OnAccelerate, 11 OnBrake, 12 OnHitWorld.

use tsl_world::gff::Reader;

use crate::objects::{ResRef, NO_RESREF, kind, resref_text, resref_valid};
use crate::world::{Cast, NONE, Object, Obstacle, World, new_base};
use crate::{Gob, Host};

/// The script names LoadScripts reads, in their numbers' order.
pub const BASE_SCRIPTS: [&str; 5] = ["OnCreate", "OnHitBullet", "OnHitFollower", "OnAnimEvent", "OnHeartbeat"];
pub const FOLLOWER_SCRIPTS: [&str; 8] = ["OnDamage", "OnDeath", "OnFire", "OnHitObstacle", "OnTrackLoop", "OnAccelerate", "OnBrake", "OnHitWorld"];

/// A script name read with ReadFieldCResRef and an empty default.
pub fn read_resref<R: Reader + ?Sized>(gff: &R, s: u32, label: &str) -> ResRef {
    gff.resref(s, label.as_bytes(), NO_RESREF).1
}

impl World {
    /// Runs the object's script `n` when it has one; whether it did. (The pattern every event
    /// starts with: GetScriptName, CResRef::IsValid, CopyToString,.)
    pub fn run_event<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, n: i32) -> bool {
        let Some(o) = self.objects.get(id, Cast::Any) else { return false };
        let script = o.script_name(n);
        if resref_valid(&script) {
            host.run_script(&resref_text(&script), id);
            true
        } else {
            false
        }
    }

    pub fn object_update<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        self.run_event(host, id, 4);
    }

    /// CSWMiniGameObject::OnCreate: a follower's OnCreate (an obstacle's AsFollower is
    /// none: its OnCreate never runs here).
    pub fn on_create<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        if self.objects.follower(id).is_some() {
            self.run_event(host, id, 0);
        }
    }

    pub fn on_hit_bullet<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, from_script: bool) {
        if !from_script && self.run_event(host, id, 1) {
            return;
        }
        let Some(o) = self.objects.get(id, Cast::Any) else { return };
        let bullet = o.base().last_bullet;
        let at = o.base().hit_position;
        if o.follower().is_some() && o.target_kind() & bullet.target_type != 0 {
            self.damage(host, id, bullet.damage.wrapping_neg());
        }
        if resref_valid(&bullet.collision_sound) {
            let is_player = self.objects.get(id, Cast::Any).is_some_and(|o| o.player().is_some());
            let group = if is_player { 0x17 } else { 0x18 };
            host.play_sound_3d(&resref_text(&bullet.collision_sound), at, group);
        }
    }

    pub fn on_hit_follower<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, from_script: bool) {
        if !from_script {
            self.run_event(host, id, 2);
        }
    }

    pub fn on_accelerate<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, from_script: bool) {
        if !from_script {
            self.run_event(host, id, 10);
        }
    }

    pub fn on_brake<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, from_script: bool) {
        if !from_script {
            self.run_event(host, id, 11);
        }
    }

    pub fn on_anim_key<H: Host + ?Sized>(&mut self, host: &mut H, gob: Gob, event: &str, id: u32) {
        let lower = event.to_ascii_lowercase();
        if lower.starts_with("custom_") {
            let Some(o) = self.objects.get_mut(id, Cast::Any) else { return };
            let script = o.script_name(3);
            let b = o.base_mut();
            b.event_gob = gob;
            b.event_name = event[7..].to_string();
            if resref_valid(&script) {
                host.run_script(&resref_text(&script), id);
            }
        } else if lower.starts_with("loop") {
            let Some(o) = self.objects.get_mut(id, Cast::Any) else { return };
            let is_player = o.player().is_some();
            let Some(f) = o.follower_mut() else { return };
            if f.loops != -1 {
                let loops = f.loops - 1;
                if loops <= 0 {
                    f.loops = 0;
                } else {
                    if is_player {
                        f.loops = loops;
                    } else {
                        crate::physics::enemy_set_looping(f, loops);
                    }
                    let speed = f.speed;
                    f.set_speed(host, speed);
                }
            }
            self.run_event(host, id, 9);
        }
    }

    /// CSWMGObstacle::CSWMGObstacle: the base (kind 2), no scripts, the model.
    pub fn new_obstacle(&mut self, model: Gob) -> u32 {
        let o = Obstacle { base: new_base(kind::OBSTACLE), model, scripts: [NO_RESREF; 5] };
        self.objects.add(Object::Obstacle(Box::new(o)))
    }

    /// CSWMGObstacle::~CSWMGObstacle: the model deleted, the slot emptied.
    pub fn delete_obstacle<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        if let Some(Object::Obstacle(o)) = self.objects.remove(id)
            && o.model != 0 {
                host.delete_object(o.model);
            }
    }

    /// CSWMGObstacle::PlayAnimation.
    pub fn obstacle_play<H: Host + ?Sized>(&self, host: &mut H, id: u32, name: Option<&str>, speed: f32, flags: u32) {
        if let Some(o) = self.objects.get(id, Cast::Obstacle).and_then(Object::obstacle)
            && o.model != 0 {
                host.play_animation(o.model, name, speed, flags);
            }
    }

    pub fn load_base_scripts<R: Reader + ?Sized>(&mut self, gff: &R, s: u32, id: u32) {
        for (n, label) in BASE_SCRIPTS.iter().enumerate() {
            let r = read_resref(gff, s, label);
            if let Some(o) = self.objects.get_mut(id, Cast::Any) {
                o.set_script_name(n as i32, r);
            }
        }
    }

    /// The obstacle's Load: its scripts
    /// when there is a "Scripts" struct, then OnCreate; true.
    pub fn load_obstacle<R: Reader + ?Sized, H: Host + ?Sized>(&mut self, gff: &R, host: &mut H, s: u32, id: u32) -> bool {
        if let Some(scripts) = gff.struct_from_struct(s, b"Scripts") {
            self.load_base_scripts(gff, scripts, id);
        }
        self.on_create(host, id);
        true
    }

    pub fn last_shooter(&mut self, id: u32) -> Option<u32> {
        let at = self.objects.get(id, Cast::Any)?.base().last_shooter;
        if self.objects.get(at, Cast::Follower).is_some() {
            return Some(at);
        }
        self.objects.get_mut(id, Cast::Any)?.base_mut().last_shooter = NONE;
        None
    }

    pub fn last_follower(&mut self, id: u32) -> Option<u32> {
        let at = self.objects.get(id, Cast::Any)?.base().last_follower;
        if self.objects.get(at, Cast::Follower).is_some() {
            return Some(at);
        }
        self.objects.get_mut(id, Cast::Any)?.base_mut().last_follower = NONE;
        None
    }

    pub fn last_obstacle(&mut self, id: u32) -> Option<u32> {
        let at = self.objects.follower(id)?.last_obstacle;
        if self.objects.get(at, Cast::Obstacle).is_some() {
            return Some(at);
        }
        self.objects.follower_mut(id)?.last_obstacle = NONE;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::resref;

    #[derive(Default)]
    struct Log(Vec<String>);

    impl Host for Log {
        fn run_script(&mut self, script: &str, object: u32) {
            self.0.push(format!("{script}@{object}"));
        }
    }

    #[test]
    fn the_events_run_their_scripts_by_number() {
        let mut w = World::default();
        let id = w.new_obstacle(7);
        w.objects.get_mut(id, Cast::Any).unwrap().set_script_name(2, resref("hitfol"));
        w.objects.get_mut(id, Cast::Any).unwrap().set_script_name(4, resref("beat"));
        let mut h = Log::default();
        w.on_hit_follower(&mut h, id, true);
        w.on_hit_follower(&mut h, id, false);
        w.object_update(&mut h, id);
        // An obstacle's OnCreate isn't run: its AsFollower is none.
        w.objects.get_mut(id, Cast::Any).unwrap().set_script_name(0, resref("create"));
        w.on_create(&mut h, id);
        assert_eq!(h.0, ["hitfol@0", "beat@0"]);
    }

    #[test]
    fn a_stale_last_object_resets_to_0xff() {
        let mut w = World::default();
        let id = w.new_obstacle(7);
        w.objects.get_mut(id, Cast::Any).unwrap().base_mut().last_follower = 3;
        assert_eq!(w.last_follower(id), None);
        assert_eq!(w.objects.get(id, Cast::Any).unwrap().base().last_follower, NONE);
    }
}
