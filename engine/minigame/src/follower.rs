#![allow(clippy::neg_cmp_op_on_partial_ord)]

use tsl_world::gff::{Reader, Reads, VECTOR};

use crate::behavior::types;
use crate::math::{V3, r, w};
use crate::object::{FOLLOWER_SCRIPTS, read_resref};
use crate::objects::{Bullet, Follower, Player, ResRef, Targetting, NO_RESREF, kind, resref, resref_text, resref_valid};
use crate::world::{Cast, NONE, Object, World, new_base};
use crate::{Callback, Gob, Host};

/// CSWTrackFollower::CSWTrackFollower: the base, no models, banks or scripts, 100
/// hit points, speed 100, one loop, no radius, bump damage or invincibility, the flags' two low
/// bits clear, no last obstacle (0xff), no HP change.
pub fn new_follower(object_kind: u32) -> Follower {
    Follower {
        base: new_base(object_kind),
        speed: 100.0,
        loops: 1,
        hit_points: 100,
        last_obstacle: NONE,
        scripts: [NO_RESREF; 13],
        ..Follower::default()
    }
}

/// CSWMiniPlayer::CSWMiniPlayer: the follower (kind 0), every offset, tunnel and
/// speed zero but the minimum and maximum speeds (100).
pub fn new_player() -> Player {
    Player { follower: new_follower(kind::PLAYER), min_speed: 100.0, max_speed: 100.0, ..Player::default() }
}

impl Follower {
    /// CSWTrackFollower::GetModel: the model at the index, or none.
    pub fn model(&self, i: usize) -> Gob {
        self.models.get(i).map_or(0, |m| m.0)
    }

    pub fn position<H: Host + ?Sized>(&self, host: &mut H) -> V3 {
        match self.models.first() {
            Some(&(gob, _)) => host.position(gob),
            None => [0.0; 3],
        }
    }

    pub fn bank(&self, i: i32) -> Option<usize> {
        if i < 0 { None } else { self.banks.get(i as usize).copied().flatten() }
    }

    pub fn sound(&self, i: i32) -> Option<crate::Sound> {
        if i == 0 { self.engine } else { None }
    }

    pub fn sound_name(&self, i: i32) -> ResRef {
        if i - 1 == 0 { self.death_sound } else { NO_RESREF }
    }

    pub fn sound_param(&self, i: i32, which: usize) -> u32 {
        if (0..2).contains(&i) { self.sound_params[i as usize][which] } else { 0 }
    }

    pub fn set_sound_param<H: Host + ?Sized>(&mut self, host: &mut H, i: i32, which: usize, v: u32) {
        if (0..2).contains(&i) {
            self.sound_params[i as usize][which] = v;
            if which == 0 && i < 1
                && let Some(s) = self.engine {
                    host.sound_volume(s, v as u8);
                }
        }
    }

    /// CSWTrackFollower::Update's own part: the invincibility counted down (0 once
    /// dt passes it, or when the difference is a NaN: the x87's `test ah, 0x41` takes unordered as
    /// "at most 0") and the engine sound kept at the follower.
    pub fn tick<H: Host + ?Sized>(&mut self, host: &mut H, dt: f32) {
        if 0.0 < self.invincible {
            let left = r(w(self.invincible) - w(dt));
            self.invincible = if left > 0.0 { left } else { 0.0 };
        }
        if let Some(s) = self.engine {
            let at = self.position(host);
            host.sound_position(s, at);
        }
    }

    pub fn add_model<H: Host + ?Sized>(&mut self, host: &mut H, gob: Gob, rotating: bool) -> Gob {
        if gob == 0 {
            return 0;
        }
        if self.models.iter().any(|m| m.0 == gob) {
            return gob;
        }
        self.models.push((gob, rotating));
        if self.track != 0 {
            host.attach(gob, self.track, Some("modelhook"), 0);
        }
        gob
    }

    pub fn remove_model<H: Host + ?Sized>(&mut self, host: &mut H, gob: Gob) -> Option<Gob> {
        let i = self.models.iter().position(|m| m.0 == gob)?;
        self.models.remove(i);
        host.attach(gob, 0, None, 0);
        Some(gob)
    }

    pub fn forget_bank(&mut self, bank: usize) {
        if self.flags & 2 != 0
            && let Some(i) = self.banks.iter().position(|b| *b == Some(bank)) {
                self.banks.remove(i);
            }
    }
}

impl World {
    /// on the owner of a bank.
    pub fn remove_dead_bank(&mut self, owner: u32, bank: usize) {
        if let Some(f) = self.objects.follower_mut(owner) {
            f.forget_bank(bank);
        }
    }

    /// : a dead follower's banks lose their owner.
    pub fn orphan_banks(&mut self, id: u32) {
        let Some(f) = self.objects.follower(id) else { return };
        if f.flags & 2 == 0 {
            return;
        }
        for b in f.banks.clone().into_iter().flatten() {
            if let Some(bank) = self.banks.get_mut(b).and_then(Option::as_mut) {
                bank.owner = None;
            }
        }
    }

    /// CSWTrackFollower::PlayAnimation: the models', then a player's camera
    /// hook model's.
    pub fn follower_play<H: Host + ?Sized>(&self, host: &mut H, id: u32, name: Option<&str>, speed: f32, flags: u32) {
        match self.objects.get(id, Cast::Any) {
            Some(Object::Player(p)) => p.play_animation(host, name, speed, flags),
            Some(Object::Enemy(f)) => f.play_animation_models(host, name, speed, flags),
            Some(Object::Obstacle(_)) => self.obstacle_play(host, id, name, speed, flags),
            None => {}
        }
    }

    pub fn follower_update<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, dt: f32) {
        self.object_update(host, id);
        if let Some(f) = self.objects.follower_mut(id) {
            f.tick(host, dt);
        }
    }

    pub fn set_track<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, track: Gob, attach: u32) -> Gob {
        let Some(f) = self.objects.follower(id) else { return 0 };
        if f.track == track { track } else { self.force_set_track(host, id, track, attach) }
    }

    pub fn force_set_track<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, track: Gob, attach: u32) -> Gob {
        let Some(o) = self.objects.get_mut(id, Cast::Any) else { return 0 };
        let is_player = o.player().is_some();
        let camera_hook = o.player().map_or(0, |p| p.camera_hook);
        let f = o.follower_mut().unwrap();
        if f.track != 0 && f.track != track {
            host.delete_object(f.track);
        }
        f.track = track;
        f.flags &= !1;
        if track != 0 {
            let hook = host.part(track, "modelhook");
            let at = hook.map_or([0.0; 3], |p| host.part_position(p));
            if is_player {
                host.register_callback(track, "starttrack", Callback::StartTrack(id));
            }
            for &(gob, rotating) in &f.models {
                host.attach(gob, track, Some("modelhook"), if rotating { attach } else { 0 });
                host.set_position(gob, at);
            }
            if is_player && camera_hook != 0 {
                host.attach(camera_hook, track, Some("modelhook"), attach);
            }
        }
        track
    }

    pub fn start_track<H: Host + ?Sized>(&mut self, host: &mut H, track: Gob, id: u32) {
        let hook = host.part(track, "modelhook");
        let at = hook.map_or([0.0; 3], |p| host.part_position(p));
        if let Some(p) = self.objects.player_mut(id) {
            p.track_start = at;
        }
    }

    /// (the follower goes): a follower not yet going registers the animation event
    /// callback on each model and plays "Ready_01"; a player's track reports its keys (flags
    /// 0x100); the track gets the event callback and its "track" animation at speed / 100 (flags 4
    /// 5 for one loop); the engine sound starts at the follower unless it already plays.
    pub fn go<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        let Some(o) = self.objects.get_mut(id, Cast::Any) else { return };
        let is_player = o.player().is_some();
        let f = o.follower_mut().unwrap();
        if f.track == 0 || f.flags & 1 != 0 {
            return;
        }
        let mut anim_flags = 4u32;
        if f.loops == 1 {
            anim_flags = 5;
        }
        for &(gob, _) in &f.models {
            host.register_callback(gob, "*", Callback::AnimKey(id));
            host.play_animation(gob, Some("Ready_01"), 1.0, 0);
        }
        if is_player {
            host.register_callback(f.track, "ReportKey", Callback::ReportKey);
            anim_flags |= 0x100;
        }
        host.register_callback(f.track, "*", Callback::AnimKey(id));
        host.play_animation(f.track, Some("track"), r(w(f.speed) / 100.0), anim_flags);
        f.flags |= 1;
        if let Some(s) = f.engine
            && !host.sound_playing(s) {
                let at = f.position(host);
                host.sound_position(s, at);
                host.sound_play(s);
            }
    }

    /// (the follower stops): a going follower's track animation stops (speed 0
    /// flags 0x11 or 0x14), it isn't going any more and its engine sound stops.
    pub fn stop<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        let Some(f) = self.objects.follower_mut(id) else { return };
        if f.track == 0 || f.flags & 1 == 0 {
            return;
        }
        let flags = if f.loops == 1 { crate::flags::TRACK_ONCE } else { crate::flags::TRACK_LOOPING };
        host.play_animation(f.track, Some("track"), 0.0, flags);
        f.flags &= !1;
        if let Some(s) = f.engine {
            host.sound_stop(s);
        }
    }

    pub fn on_death<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, from_script: bool) {
        if !from_script && self.run_event(host, id, 6) {
            return;
        }
        self.stop(host, id);
        let Some(o) = self.objects.get(id, Cast::Any) else { return };
        let is_player = o.player().is_some();
        let f = o.follower().unwrap();
        let death = f.sound_name(1);
        if resref_valid(&death) {
            let group = if is_player { 0x17 } else { 0x18 };
            let volume = if death == resref("mgs_accelpad") { 0x7f } else { 100 };
            host.play_sound(&resref_text(&death), group, volume);
        }
        let models = f.models.clone();
        for &(gob, _) in models.iter().rev() {
            host.play_animation(gob, None, 1.0, 0);
            if host.play_animation(gob, Some("die"), 1.0, 1) {
                host.register_callback(gob, "donedie", Callback::ModelDied(id));
            } else {
                if let Some(f) = self.objects.follower_mut(id) {
                    f.remove_model(host, gob);
                }
                host.delete_object(gob);
            }
        }
        let banks = self.objects.follower(id).map(|f| f.banks.clone()).unwrap_or_default();
        for b in banks.into_iter().flatten() {
            self.bank_die(host, b);
        }
        if self.objects.follower(id).is_some_and(|f| f.models.is_empty()) {
            if self.game.player == Some(id) {
                self.set_player_object(host, None);
            } else if let Some(o) = self.objects.get_mut(id, Cast::Any) {
                o.base_mut().delete = true;
            }
        }
        self.remove_enemy(id);
    }

    /// (Die): once only (the dead bit, 2), OnDeath.
    pub fn die<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        let Some(f) = self.objects.follower_mut(id) else { return };
        if f.flags & 2 == 0 {
            f.flags |= 2;
            self.on_death(host, id, false);
        }
    }

    /// (a dying model's "donedie"): the model removed and deleted; a follower left
    /// without models orphans its banks and goes (the player through SetPlayer(none), an enemy out
    /// of the enemies and deleted).
    pub fn model_died<H: Host + ?Sized>(&mut self, host: &mut H, gob: Gob, id: Option<u32>) {
        let Some(id) = id.filter(|&i| self.objects.follower(i).is_some()) else {
            if gob != 0 {
                host.delete_object(gob);
            }
            return;
        };
        if let Some(f) = self.objects.follower_mut(id) {
            f.remove_model(host, gob);
        }
        if gob != 0 {
            host.delete_object(gob);
        }
        if self.objects.follower(id).is_some_and(|f| f.models.is_empty()) {
            self.orphan_banks(id);
            if self.game.player == Some(id) {
                self.set_player_object(host, None);
            } else {
                self.remove_enemy(id);
                self.delete_follower(host, id);
            }
        }
    }

    /// Hit: "damage" once and back to "Ready_01" on the follower, and each bank's Hit.
    pub fn follower_hit<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        self.follower_play(host, id, Some("damage"), 1.0, 1);
        self.follower_play(host, id, Some("Ready_01"), 1.0, 0x20);
        let banks = self.objects.follower(id).map(|f| f.banks.clone()).unwrap_or_default();
        for b in banks.into_iter().flatten() {
            self.bank_hit(host, b);
        }
    }

    pub fn on_hit_obstacle<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, from_script: bool) {
        if !from_script && self.run_event(host, id, 8) {
            return;
        }
        if self.game.kind != 1 {
            if let Some(f) = self.objects.follower(id) {
                for &(gob, _) in &f.models {
                    host.detach(gob);
                }
            }
            self.die(host, id);
        }
    }

    pub fn obstacle_hit_check<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, obstacle: u32) {
        let Some(model) = self.objects.get(obstacle, Cast::Any).and_then(Object::obstacle).map(|o| o.model) else { return };
        if model == 0 {
            return;
        }
        let Some(part) = host.part(model, "hitbump") else { return };
        let Some(first) = self.objects.follower(id).and_then(|f| f.models.first().map(|m| m.0)) else { return };
        let from = host.last_position(first);
        let to = host.position(first);
        if host.hit_check(model, part, from, to).is_some() {
            if let Some(f) = self.objects.follower_mut(id) {
                f.last_obstacle = obstacle;
            }
            let o = self.objects.get_mut(obstacle, Cast::Any).unwrap();
            o.base_mut().last_follower = id;
            if resref_valid(&o.script_name(2)) {
                self.on_hit_follower(host, obstacle, false);
            } else {
                self.on_hit_obstacle(host, id, false);
            }
        }
    }

    pub fn on_damage<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, from_script: bool) {
        if !from_script && self.run_event(host, id, 5) {
            return;
        }
        let Some(f) = self.objects.follower_mut(id) else { return };
        f.hit_points = f.hit_points.wrapping_add(f.hp_change);
        if f.hp_change < 0 {
            if f.hit_points < 1 {
                self.die(host, id);
            } else {
                self.follower_play(host, id, Some("damage"), 1.0, 1);
                self.follower_play(host, id, Some("Ready_01"), 1.0, 0x20);
            }
        } else if f.hit_points >= f.max_hit_points {
            f.hit_points = f.max_hit_points;
        }
    }

    pub fn damage<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, change: i32) {
        if let Some(f) = self.objects.follower_mut(id) {
            f.hp_change = change;
        }
        self.on_damage(host, id, false);
    }

    pub fn bullet_hits_follower<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, bullet: Gob) -> bool {
        let found = host.behavior(bullet, types::BULLET);
        let shooter = found.and_then(|_| self.behavior_on(bullet)).and_then(|i| match self.behaviors[i].as_ref() {
            Some(crate::behavior::Behavior::Bullet(b)) => Some(b.shooter),
            _ => None,
        });
        if found.is_some() && shooter == Some(id) {
            return false;
        }
        let models: Vec<Gob> = match self.objects.follower(id) {
            Some(f) if !f.models.is_empty() => f.models.iter().map(|m| m.0).collect(),
            _ => return false,
        };
        for m in models {
            if self.hit_check_bullet(host, bullet, m, id) {
                return true;
            }
        }
        false
    }

    pub fn set_sound<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, n: i32, name: &ResRef) -> Option<crate::Sound> {
        let o = self.objects.get_mut(id, Cast::Any)?;
        let group = if o.player().is_some() { 0x17 } else { 0x18 };
        let f = o.follower_mut()?;
        if n < 0 {
            return None;
        }
        if n >= 1 {
            if n < 2 {
                f.death_sound = *name;
            }
            return None;
        }
        let volume = f.sound_params[0][0] as u8;
        match f.engine {
            None => {
                if resref_valid(name) {
                    let s = host.new_sound(&resref_text(name));
                    f.engine = Some(s);
                    let at = f.position(host);
                    host.sound_setup(s, at, volume, group);
                }
            }
            Some(s) => {
                let playing = host.sound_playing(s);
                if playing {
                    host.sound_stop(s);
                }
                if !resref_valid(name) {
                    host.delete_sound(s);
                    f.engine = None;
                } else {
                    host.sound_resref(s, &resref_text(name));
                    let at = f.position(host);
                    host.sound_setup(s, at, volume, group);
                    if playing {
                        host.sound_play(s);
                    }
                }
            }
        }
        f.engine
    }

    /// CSWTrackFollower::LoadSounds: "Engine" (looping) and "Death".
    pub fn load_sounds<R: Reader + ?Sized, H: Host + ?Sized>(&mut self, gff: &R, host: &mut H, s: u32, id: u32) {
        let engine = read_resref(gff, s, "Engine");
        if let Some(sound) = self.set_sound(host, id, 0, &engine) {
            host.sound_looping(sound);
        }
        let death = read_resref(gff, s, "Death");
        self.set_sound(host, id, 1, &death);
    }

    /// CSWTrackFollower::LoadScripts: the base five and the follower's eight.
    pub fn load_follower_scripts<R: Reader + ?Sized>(&mut self, gff: &R, s: u32, id: u32) {
        self.load_base_scripts(gff, s, id);
        for (n, label) in FOLLOWER_SCRIPTS.iter().enumerate() {
            let r = read_resref(gff, s, label);
            if let Some(o) = self.objects.get_mut(id, Cast::Any) {
                o.set_script_name(5 + n as i32, r);
            }
        }
    }

    pub fn load_follower<R: Reader + ?Sized, H: Host + ?Sized>(&mut self, gff: &R, host: &mut H, s: u32, id: u32) -> bool {
        let hp = gff.dword(s, "Hit_Points", 0).1;
        let max = gff.dword(s, "Max_HPs", 0).1;
        let radius = f32::from_bits(gff.float(s, "Sphere_Radius", (-1.0f32).to_bits()).1);
        let loops = gff.int(s, "Num_Loops", -10i32 as u32).1 as i32;
        let is_player = self.objects.get(id, Cast::Player).is_some();
        {
            let Some(f) = self.objects.follower_mut(id) else { return false };
            f.set_hit_points(hp as i32);
            f.set_max_hit_points(max as i32);
            f.set_radius(radius);
        }
        if is_player {
            if let Some(p) = self.objects.player_mut(id) {
                p.set_looping(loops);
            }
        } else if let Some(f) = self.objects.follower_mut(id) {
            crate::physics::enemy_set_looping(f, loops);
        }
        let bump = gff.int(s, "Bump_Damage", 0).1 as i32;
        let period = f32::from_bits(gff.float(s, "Invince_Period", 0).1);
        if let Some(f) = self.objects.follower_mut(id) {
            f.bump_damage = bump;
            f.set_invincible_period(period);
        }
        if let Some(list) = gff.list(s, b"Gun_Banks") {
            let n = gff.list_count(&list);
            for i in 0..n {
                if let Some(e) = gff.list_element(&list, i) {
                    if is_player {
                        self.player_load_gun(gff, host, e, id);
                    } else {
                        self.enemy_load_gun(gff, host, e, id);
                    }
                }
            }
            if n != 0 {
                self.attach_all_guns(host, id);
            }
        }
        if let Some(scripts) = gff.struct_from_struct(s, b"Scripts") {
            self.load_follower_scripts(gff, scripts, id);
        }
        if let Some(sounds) = gff.struct_from_struct(s, b"Sounds") {
            self.load_sounds(gff, host, sounds, id);
        }
        self.on_create(host, id);
        true
    }

    /// The player's Load: the follower's, then Minimum_Speed (-1), Maximum_Speed (100)
    /// and the acceleration from Accel_Secs (-1: the speeds' gap for 0 seconds, -1 for less, else
    /// the gap over the seconds), the tunnel (TunnelX/Y/ZPos,...Neg, TunnelInfinite), the start
    /// offset through SetOrigin and the target offset.
    pub fn load_player<R: Reader + ?Sized, H: Host + ?Sized>(&mut self, gff: &R, host: &mut H, s: u32, id: u32) -> bool {
        if !self.load_follower(gff, host, s, id) {
            return false;
        }
        let float = |label: &str, default: f32| f32::from_bits(gff.float(s, label, default.to_bits()).1);
        let min = float("Minimum_Speed", -1.0);
        let max = float("Maximum_Speed", 100.0);
        let secs = float("Accel_Secs", -1.0);
        let Some(p) = self.objects.player_mut(id) else { return false };
        p.set_min_speed(min);
        p.set_max_speed(max);
        let accel = if secs == 0.0 {
            r(w(max) - w(min))
        } else if secs <= 0.0 {
            -1.0
        } else {
            r((w(max) - w(min)) / w(secs))
        };
        p.set_acceleration(accel);
        p.tunnel_positive = [float("TunnelXPos", 0.0), float("TunnelYPos", 0.0), float("TunnelZPos", 0.0)];
        p.tunnel_negative = [float("TunnelXNeg", 0.0), float("TunnelYNeg", 0.0), float("TunnelZNeg", 0.0)];
        let raw = gff.vector(s, b"TunnelInfinite", [0; 12]).1;
        p.tunnel_infinite = [0, 4, 8].map(|o| f32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]]));
        let _ = VECTOR;
        let origin = [float("Start_Offset_X", 0.0), float("Start_Offset_Y", 0.0), float("Start_Offset_Z", 0.0)];
        p.set_origin(origin);
        p.target_offset = [float("Target_Offset_X", 0.0), float("Target_Offset_Y", 0.0), float("Target_Offset_Z", 0.0)];
        true
    }

    /// The enemy's Load: the follower's and the Trigger byte.
    pub fn load_enemy<R: Reader + ?Sized, H: Host + ?Sized>(&mut self, gff: &R, host: &mut H, s: u32, id: u32) -> bool {
        if !self.load_follower(gff, host, s, id) {
            return false;
        }
        let trigger = gff.byte(s, "Trigger", 0).1;
        if let Some(f) = self.objects.follower_mut(id) {
            f.trigger = trigger != 0;
        }
        true
    }

    /// A gun bank's common fields from its "Bullet" struct: (bullet model, the bullet) when every
    /// field LoadGun requires is there.
    fn read_bullet<R: Reader + ?Sized>(gff: &R, s: u32) -> Option<(ResRef, Bullet)> {
        let b = gff.struct_from_struct(s, b"Bullet")?;
        let model = read_resref(gff, b, "Bullet_Model");
        if !resref_valid(&model) {
            return None;
        }
        let mut bullet = Bullet::default();
        let (found, damage) = gff.dword(b, "Damage", 0);
        if !found {
            return None;
        }
        bullet.damage = damage as i32;
        let (found, v) = gff.float(b, "Lifespan", 0);
        if !found {
            return None;
        }
        bullet.lifespan = f32::from_bits(v);
        let (found, v) = gff.float(b, "Rate_Of_Fire", 0);
        if !found {
            return None;
        }
        bullet.rate_of_fire = f32::from_bits(v);
        let (found, v) = gff.float(b, "Speed", 0);
        if !found {
            return None;
        }
        bullet.speed = f32::from_bits(v);
        let (found, v) = gff.dword(b, "Target_Type", 0);
        if !found {
            return None;
        }
        bullet.target_type = v;
        bullet.collision_sound = read_resref(gff, b, "Collision_Sound");
        Some((model, bullet))
    }

    pub fn player_load_gun<R: Reader + ?Sized, H: Host + ?Sized>(&mut self, gff: &R, host: &mut H, s: u32, id: u32) {
        let bank = gff.dword(s, "BankID", u32::MAX).1 as i32;
        if bank == -1 {
            return;
        }
        let gun = read_resref(gff, s, "Gun_Model");
        if !resref_valid(&gun) {
            return;
        }
        let Some((bullet_model, bullet)) = Self::read_bullet(gff, s) else { return };
        let fire = read_resref(gff, s, "Fire_Sound");
        self.create_player_bank(host, id, bank, &bullet_model, &gun, &bullet, &fire);
    }

    /// CSWMiniEnemy::LoadGun: BankID, Gun_Model, Sensing_Radius
    /// Horiz_Spread, Vert_Spread (each required), Inaccuracy, the bullet, Fire_Sound, then
    /// CreateGunBank.
    pub fn enemy_load_gun<R: Reader + ?Sized, H: Host + ?Sized>(&mut self, gff: &R, host: &mut H, s: u32, id: u32) {
        let bank = gff.dword(s, "BankID", u32::MAX).1 as i32;
        if bank == -1 {
            return;
        }
        let gun = read_resref(gff, s, "Gun_Model");
        if !resref_valid(&gun) {
            return;
        }
        let mut params = Targetting::default();
        let (found, v) = gff.float(s, "Sensing_Radius", 0);
        if !found {
            return;
        }
        params.sensing_radius = f32::from_bits(v);
        let (found, v) = gff.float(s, "Horiz_Spread", 0);
        if !found {
            return;
        }
        params.horizontal_spread = f32::from_bits(v);
        let (found, v) = gff.float(s, "Vert_Spread", 0);
        if !found {
            return;
        }
        params.vertical_spread = f32::from_bits(v);
        params.inaccuracy = f32::from_bits(gff.float(s, "Inaccuracy", 0).1);
        let Some((bullet_model, bullet)) = Self::read_bullet(gff, s) else { return };
        let fire = read_resref(gff, s, "Fire_Sound");
        self.create_enemy_bank(host, id, bank, &bullet_model, &gun, &bullet, &params, &fire);
    }

    /// (the player's bank at an id): an empty slot below the count is filled (the
    /// new bank inserted, the empty entry after it removed); a taken one is left (an error line)
    /// past the count, empty slots up to it and the bank at the end. The fire sound is set on it.
    pub fn create_player_bank<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, bank: i32, bullet_model: &ResRef, gun_model: &ResRef, bullet: &Bullet, fire: &ResRef) {
        if bank < 0 {
            return;
        }
        let Some(count) = self.objects.follower(id).map(|f| f.banks.len() as i32) else { return };
        if bank < count && self.objects.follower(id).unwrap().banks[bank as usize].is_some() {
            return;
        }
        let new = self.new_gun_bank(host, id, bullet_model, gun_model, bullet);
        self.banks[new].as_mut().unwrap().fire_sound = *fire;
        self.place_bank(id, bank, count, new);
    }

    /// CSWMiniEnemy::CreateGunBank: the same with a targetting bank aimed at the game's
    /// player; filling an empty slot leaves the fire sound unset (only the appended bank gets it).
    pub fn create_enemy_bank<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, bank: i32, bullet_model: &ResRef, gun_model: &ResRef, bullet: &Bullet, params: &Targetting, fire: &ResRef) {
        if bank < 0 {
            return;
        }
        let Some(count) = self.objects.follower(id).map(|f| f.banks.len() as i32) else { return };
        if bank < count && self.objects.follower(id).unwrap().banks[bank as usize].is_some() {
            return;
        }
        let target = self.game.player;
        let new = self.new_targetting_bank(host, id, bullet_model, gun_model, bullet, params, target);
        if bank >= count {
            self.banks[new].as_mut().unwrap().fire_sound = *fire;
        }
        self.place_bank(id, bank, count, new);
    }

    fn place_bank(&mut self, id: u32, bank: i32, count: i32, new: usize) {
        let f = self.objects.follower_mut(id).unwrap();
        if bank < count {
            f.banks.insert(bank as usize, Some(new));
            f.banks.remove(bank as usize + 1);
        } else {
            while (f.banks.len() as i32) < bank {
                f.banks.push(None);
            }
            f.banks.push(Some(new));
        }
    }

    pub fn attach_guns<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, model: Gob) {
        for (part, name) in host.gun_attach_points(model) {
            let Some(n) = scan_bank(&name) else { continue };
            if n < 0 {
                continue;
            }
            let Some(f) = self.objects.follower(id) else { return };
            if (n as usize) < f.banks.len()
                && let Some(b) = f.banks[n as usize] {
                    self.add_gun(host, b, model, part);
                }
        }
    }

    /// : AttachGuns for every model.
    pub fn attach_all_guns<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        let models: Vec<Gob> = self.objects.follower(id).map(|f| f.models.iter().map(|m| m.0).collect()).unwrap_or_default();
        for m in models {
            self.attach_guns(host, id, m);
        }
    }

    pub fn player_fire<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        let banks = self.objects.follower(id).map(|f| f.banks.clone()).unwrap_or_default();
        for b in banks.into_iter().flatten() {
            self.bank_fire(host, b);
        }
    }

    pub fn set_camera_hook<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, gob: Gob, rotate: bool) {
        let attach = if rotate { self.game.attach_type() } else { 0 };
        let Some(p) = self.objects.player_mut(id) else { return };
        if p.camera_hook != 0 {
            host.delete_object(p.camera_hook);
        }
        p.camera_hook = gob;
        p.camera_rotate = rotate;
        if gob != 0 && p.follower.track != 0 {
            host.attach(gob, p.follower.track, Some("modelhook"), attach);
        }
    }

    /// The follower destructors: a player's
    /// camera hook model, every model, a living follower's banks (last first), the engine sound
    /// and the track deleted; the slot emptied.
    pub fn delete_follower<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) {
        let Some(o) = self.objects.remove(id) else { return };
        let f = match o {
            Object::Player(p) => {
                if p.camera_hook != 0 {
                    host.delete_object(p.camera_hook);
                }
                p.follower
            }
            Object::Enemy(f) => *f,
            Object::Obstacle(o) => {
                if o.model != 0 {
                    host.delete_object(o.model);
                }
                return;
            }
        };
        for &(gob, _) in &f.models {
            if gob != 0 {
                host.delete_object(gob);
            }
        }
        if f.flags & 2 == 0 {
            for b in f.banks.iter().rev().flatten() {
                self.delete_bank(host, *b);
            }
        }
        if let Some(s) = f.engine {
            host.sound_stop(s);
            host.delete_sound(s);
        }
        if f.track != 0 {
            host.delete_object(f.track);
        }
    }

    /// CSWMiniPlayer::AdjustPosition on the world's player (see physics.rs).
    pub fn adjust_player<H: Host + ?Sized>(&mut self, host: &mut H, bank: i32, relative: bool) {
        let Some(id) = self.game.player else { return };
        let game = self.game.clone();
        if let Some(p) = self.objects.player_mut(id) {
            p.adjust_position(&game, host, bank, relative);
        }
    }
}

/// sscanf(name, "gunbank%d-"): the bank number after a case-sensitive "gunbank" (the parts were
/// chosen by their case-blind prefix), an optional sign and digits.
pub fn scan_bank(name: &str) -> Option<i32> {
    scan_d(name.strip_prefix("gunbank")?.as_bytes())
}

/// What sscanf's `%d` stores, or None when it stores nothing: white space, a
/// sign, decimal digits accumulating in 32 bits without an overflow check.
pub fn scan_d(text: &[u8]) -> Option<i32> {
    let at = |i: usize| text.get(i).copied().unwrap_or(0);
    let mut i = 0;
    while matches!(at(i), b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let negative = at(i) == b'-';
    if matches!(at(i), b'-' | b'+') {
        i += 1;
    }
    let start = i;
    let mut n: u32 = 0;
    while at(i).is_ascii_digit() {
        n = n.wrapping_mul(10).wrapping_add((at(i) - b'0') as u32);
        i += 1;
    }
    (i != start).then_some(if negative { n.wrapping_neg() } else { n } as i32)
}

/// The new player's id in the array.
pub fn add_player(world: &mut World) -> u32 {
    world.objects.add(Object::Player(Box::new(new_player())))
}

/// A new enemy's id (CSWMiniGame::AddEnemy's inlined CSWMiniEnemy::CSWMiniEnemy).
pub fn add_enemy(world: &mut World) -> u32 {
    world.objects.add(Object::Enemy(Box::new(new_follower(kind::ENEMY))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_numbers_from_part_names() {
        assert_eq!(scan_bank("gunbank0-left"), Some(0));
        assert_eq!(scan_bank("gunbank12"), Some(12));
        assert_eq!(scan_bank("gunbank-1"), Some(-1));
        assert_eq!(scan_bank("gunbankx"), None);
        assert_eq!(scan_bank("GunBank1"), None);
        assert_eq!(scan_bank("gunbank +7-"), Some(7));
        // 32-bit accumulation, no overflow check: 4294967297 is 1.
        assert_eq!(scan_bank("gunbank4294967297"), Some(1));
    }

    #[test]
    fn a_new_follower_is_the_constructors() {
        let f = new_follower(kind::ENEMY);
        assert_eq!((f.speed, f.loops, f.hit_points, f.last_obstacle), (100.0, 1, 100, NONE));
        assert_eq!(f.base.last_shooter, NONE);
        let p = new_player();
        assert_eq!((p.min_speed, p.max_speed, p.acceleration), (100.0, 100.0, 0.0));
    }

    #[derive(Default)]
    struct Log(Vec<String>);

    impl Host for Log {
        fn play_animation(&mut self, gob: Gob, name: Option<&str>, speed: f32, flags: u32) -> bool {
            self.0.push(format!("play {gob} {name:?} {speed} {flags:#x}"));
            name != Some("die")
        }
        fn run_script(&mut self, script: &str, object: u32) {
            self.0.push(format!("script {script}@{object}"));
        }
        fn delete_object(&mut self, gob: Gob) {
            self.0.push(format!("delete {gob}"));
        }
        fn attach(&mut self, gob: Gob, parent: Gob, hook: Option<&str>, kind: u32) {
            self.0.push(format!("attach {gob} {parent} {hook:?} {kind}"));
        }
    }

    #[test]
    fn damage_kills_at_zero_and_a_gain_is_held_at_the_maximum() {
        let mut w = World::default();
        let id = add_enemy(&mut w);
        {
            let f = w.objects.follower_mut(id).unwrap();
            f.hit_points = 10;
            f.max_hit_points = 12;
            f.models.push((5, false));
        }
        let mut h = Log::default();
        w.damage(&mut h, id, 5);
        assert_eq!(w.objects.follower(id).unwrap().hit_points, 12);
        w.damage(&mut h, id, -4);
        assert_eq!(w.objects.follower(id).unwrap().hit_points, 8);
        assert_eq!(h.0, ["play 5 Some(\"damage\") 1 0x1", "play 5 Some(\"Ready_01\") 1 0x20"]);
        h.0.clear();
        w.damage(&mut h, id, -8);
        // Dead: the model has no "die", so it is removed and deleted; the enemy is marked.
        assert_eq!(w.objects.follower(id).unwrap().flags & 2, 2);
        assert!(w.objects.get(id, Cast::Any).unwrap().base().delete);
        assert!(h.0.contains(&"delete 5".to_string()));
    }

    #[test]
    fn a_bank_fills_its_slot_or_is_appended() {
        let mut w = World::default();
        let id = add_enemy(&mut w);
        let mut h = Log::default();
        let b = Bullet { rate_of_fire: 0.5, speed: 3.0, lifespan: 2.0, ..Bullet::default() };
        w.create_player_bank(&mut h, id, 2, &resref("blt"), &resref("gun"), &b, &resref("fire"));
        assert_eq!(w.objects.follower(id).unwrap().banks.len(), 3);
        assert_eq!(w.objects.follower(id).unwrap().banks[0], None);
        w.create_player_bank(&mut h, id, 0, &resref("blt"), &resref("gun"), &b, &resref("fire"));
        let banks = w.objects.follower(id).unwrap().banks.clone();
        assert_eq!(banks.len(), 3);
        assert!(banks[0].is_some());
        let bank = w.banks[banks[2].unwrap()].as_ref().unwrap();
        assert_eq!((bank.bullet.speed, bank.bullet.lifespan, bank.bullet.rate_of_fire), (3.0, 2.0, 0.5));
        assert_eq!(bank.fire_sound, resref("fire"));
    }
}
