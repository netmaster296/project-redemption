#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::behavior::{Behavior, types};
use crate::game::{Explosion, MiniGame, Track};
use crate::math::{V3, add, direction_quaternion, fixed_order_mul, normalize, quaternion, r, scale, segments_gap, sub, w};
use crate::objects::{ResRef, resref_text};
use crate::world::{Cast, NONE, Object, World};
use crate::{Callback, Gob, Host};

/// pi / 2 as a float (0x3fc90fdb): the explosion's and the bullet's quarter turn about x.
const QUARTER: f32 = std::f32::consts::FRAC_PI_2;
/// The 1.1 a bump pushes the player clear by.
const CLEAR: f64 = 1.100_000_023_841_858;

/// CSWMiniGame::CSWMiniGame: the area, no camera or player, the clip planes 0.1 and
/// 100, a view angle of 65, every switch zero but the RK4 inertia (1), the music source looping
/// (the host's `new_music`), the three scale floats 1, the area's resource (the host's, a CResHelper<CResARE>
/// member in the engine) and the party's six swoop upgrade levels.
pub fn new_game<H: Host + ?Sized>(host: &mut H, area: u32) -> MiniGame {
    let music = host.new_music();
    let mut g = MiniGame { area, music, near_clip: 0.1, far_clip: 100.0, view_angle: 65.0, inertia: 1, scale: [1.0; 3], ..MiniGame::default() };
    host.area_resource(area);
    for (i, level) in g.upgrades.iter_mut().enumerate() {
        *level = host.swoop_upgrade_level(i);
    }
    g
}

impl World {
    /// CSWMiniGame::Go: a swoop race forfeits until won (FORFEIT_SWOOPRACE set), the
    /// player goes, each
    /// enemy goes (a stale one leaves the list), the music plays.
    pub fn go_game<H: Host + ?Sized>(&mut self, host: &mut H) {
        if self.game.kind == 1 {
            host.set_global_boolean("FORFEIT_SWOOPRACE", false);
        }
        if let Some(p) = self.game.player {
            self.go(host, p);
        }
        for i in (0..self.game.enemies.len()).rev() {
            let e = self.game.enemies[i];
            if self.objects.get(e, Cast::Enemy).is_none() {
                self.game.enemies.remove(i);
            } else {
                self.go(host, e);
            }
        }
        if self.game.music != 0 {
            host.play_music(&resref_text(&self.game.music_name));
        }
    }

    pub fn enemy_at(&self, i: usize) -> Option<u32> {
        let id = *self.game.enemies.get(i)?;
        self.objects.get(id, Cast::Enemy).map(|_| id)
    }

    pub fn obstacle_at(&self, i: usize) -> Option<u32> {
        let id = *self.game.obstacles.get(i)?;
        self.objects.get(id, Cast::Obstacle).map(|_| id)
    }

    pub fn remove_enemy(&mut self, id: u32) -> bool {
        match self.game.enemies.iter().position(|&e| e == id) {
            Some(i) => {
                self.game.enemies.remove(i);
                true
            }
            None => false,
        }
    }

    pub fn remove_obstacle<H: Host + ?Sized>(&mut self, host: &mut H, id: u32) -> bool {
        match self.game.obstacles.iter().position(|&e| e == id) {
            Some(i) => {
                self.game.obstacles.remove(i);
                if let Some(o) = self.objects.get(id, Cast::Any).and_then(Object::obstacle) {
                    host.attach_to_scene(o.model, 0);
                }
                true
            }
            None => false,
        }
    }

    pub fn clear_enemies<H: Host + ?Sized>(&mut self, host: &mut H) -> usize {
        let n = self.game.enemies.len();
        for e in self.game.enemies.clone() {
            if self.objects.get(e, Cast::Enemy).is_some() {
                self.delete_follower(host, e);
            }
        }
        self.game.enemies.clear();
        n
    }

    /// : every obstacle deleted, the list emptied; the count.
    pub fn clear_obstacles<H: Host + ?Sized>(&mut self, host: &mut H) -> usize {
        let n = self.game.obstacles.len();
        for o in self.game.obstacles.clone() {
            if self.objects.get(o, Cast::Obstacle).is_some() {
                self.delete_obstacle(host, o);
            }
        }
        self.game.obstacles.clear();
        n
    }

    /// : every track freed, the list emptied; the count.
    pub fn clear_tracks(&mut self) -> usize {
        let n = self.game.tracks.len();
        self.game.tracks.clear();
        n
    }

    /// CSWMiniGame::~CSWMiniGame: no player, no enemies, tracks or
    /// obstacles, bullets/explosions/banks/behaviors cleared, music deleted, area resource released.
    pub fn delete_game<H: Host + ?Sized>(&mut self, host: &mut H) {
        self.set_player_object(host, None);
        self.clear_enemies(host);
        self.clear_tracks();
        self.clear_obstacles(host);
        for gob in self.game.bullets.drain(..) {
            if gob != 0 {
                host.delete_object(gob);
            }
        }
        self.game.explosions.clear();
        self.banks.clear();
        self.behaviors.clear();
        self.behavior_gobs.clear();
        if self.game.music != 0 {
            host.delete_music(self.game.music);
            self.game.music = 0;
        }
        host.release_area_resource();
    }

    pub fn track_at(&self, i: usize) -> Option<&Track> {
        self.game.tracks.get(i)
    }

    pub fn find_track(&self, name: &ResRef) -> Option<&Track> {
        self.game.tracks.iter().find(|t| t.name == *name)
    }

    pub fn add_track(&mut self, name: &ResRef, position: V3) -> usize {
        if let Some(i) = self.game.tracks.iter().position(|t| t.name == *name) {
            return i;
        }
        self.game.tracks.push(Track { name: *name, position });
        self.game.tracks.len() - 1
    }

    pub fn add_obstacle<H: Host + ?Sized>(&mut self, host: &mut H, name: &ResRef, position: V3) -> Option<u32> {
        let gob = host.new_object(&resref_text(name));
        if gob == 0 {
            return None;
        }
        host.set_position(gob, position);
        let scene = host.area_scene(self.game.area);
        host.attach_to_scene(gob, scene);
        host.play_animation(gob, Some("ready"), 1.0, 0);
        let id = self.new_obstacle(gob);
        self.game.obstacles.push(id);
        Some(id)
    }

    pub fn add_enemy<H: Host + ?Sized>(&mut self, host: &mut H, models: &[ResRef], rotating: &[bool], track: &ResRef) -> u32 {
        let id = crate::follower::add_enemy(self);
        for (i, m) in models.iter().enumerate() {
            let gob = host.new_object(&resref_text(m));
            if gob != 0
                && let Some(f) = self.objects.follower_mut(id) {
                    f.add_model(host, gob, rotating.get(i).copied().unwrap_or(false));
                }
        }
        self.place_track(host, id, track, 0);
        self.game.enemies.push(id);
        id
    }

    /// The track part both SetPlayers and AddEnemy share: the track's Gob placed at the named
    /// track's start, put in the area's scene and set with the attach type.
    fn place_track<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, track: &ResRef, attach: u32) {
        let gob = host.new_object(&resref_text(track));
        if gob == 0 {
            return;
        }
        if let Some(t) = self.find_track(track) {
            let at = t.position;
            host.set_position(gob, at);
        }
        let scene = host.area_scene(self.game.area);
        host.attach_to_scene(gob, scene);
        self.set_track(host, id, gob, attach);
    }

    pub fn set_player<H: Host + ?Sized>(&mut self, host: &mut H, models: &[ResRef], rotating: &[bool], track: &ResRef, camera: Option<(&ResRef, bool)>) -> Option<u32> {
        if let Some(old) = self.game.player {
            self.delete_follower(host, old);
        }
        let id = crate::follower::add_player(self);
        self.game.player = Some(id);
        for (i, m) in models.iter().enumerate() {
            let gob = host.new_object(&resref_text(m));
            if gob != 0
                && let Some(f) = self.objects.follower_mut(id) {
                    f.add_model(host, gob, rotating.get(i).copied().unwrap_or(false));
                }
        }
        let attach = self.game.attach_type();
        self.place_track(host, id, track, attach);
        if let Some((name, rotate)) = camera {
            let gob = host.new_object(&resref_text(name));
            if gob != 0 {
                let scene = host.area_scene(self.game.area);
                host.attach_to_scene(gob, scene);
                self.set_camera_hook(host, id, gob, rotate);
            }
        }
        let camera = self.game.camera;
        self.set_camera(host, camera);
        self.game.player
    }

    pub fn set_player_object<H: Host + ?Sized>(&mut self, host: &mut H, player: Option<u32>) -> Option<u32> {
        if let Some(old) = self.game.player {
            self.delete_follower(host, old);
        }
        self.game.player = player;
        let camera = self.game.camera;
        self.set_camera(host, camera);
        self.game.player
    }

    pub fn set_camera<H: Host + ?Sized>(&mut self, host: &mut H, camera: u32) -> u32 {
        self.game.camera = camera;
        let Some(player) = self.game.player.and_then(|p| self.objects.get(p, Cast::Player)).and_then(Object::player) else { return camera };
        if camera == 0 || player.follower.track == 0 {
            return camera;
        }
        let (models, track, hook) = (player.follower.models.clone(), player.follower.track, player.camera_hook);
        if self.game.kind == 1 {
            let mut found = None;
            for &(gob, _) in &models {
                if gob != 0
                    && let Some(part) = host.part(gob, "camerahook") {
                        found = Some((gob, part));
                        break;
                    }
            }
            match found {
                Some((gob, part)) => host.camera_attach_behavior(camera, gob, part),
                None => {
                    if let Some(part) = host.part(track, "camerahook") {
                        host.camera_attach_behavior(camera, track, part);
                    }
                }
            }
        } else if self.game.kind == 2 {
            host.camera_attach_hook(camera, hook, "camerahook");
        }
        host.camera_clip(camera, self.game.near_clip, self.game.far_clip);
        host.camera_view_angle(camera, self.game.view_angle);
        camera
    }

    /// : a bullet's Gob joins the bullets in flight (a SafePointer).
    pub fn add_bullet(&mut self, gob: Gob) {
        self.game.bullets.push(gob);
    }

    /// The scene telling the game a Gob was deleted: clear bullet safe pointers and prune behavior slots.
    pub fn forget_gob(&mut self, gob: Gob) {
        for b in self.game.bullets.iter_mut() {
            if *b == gob {
                *b = 0;
            }
        }
        let mut i = 0;
        while i < self.behavior_gobs.len() {
            if self.behavior_gobs[i].0 == gob {
                let (_, idx) = self.behavior_gobs.swap_remove(i);
                if let Some(slot) = self.behaviors.get_mut(idx) {
                    *slot = None;
                }
            } else {
                i += 1;
            }
        }
    }

    /// : the player back at its start: its track's animations stopped and rewound
    /// ("track" at 0, flags 2), velocity/position/input state zeroed (preserving `lateral`),
    /// offset set to 0, camera set again.
    pub fn reset_player<H: Host + ?Sized>(&mut self, host: &mut H) {
        let Some(id) = self.game.player else { return };
        let Some(track) = self.objects.follower(id).map(|f| f.track) else { return };
        host.position(track);
        host.part(track, "modelhook");
        host.play_animation(track, None, 0.0, 2);
        host.play_animation(track, Some("track"), 0.0, 2);
        let g = &mut self.game;
        g.state = [0.0; 6];
        g.next = [0.0; 6];
        g.last_input = [0.0; 3];
        g.vertical = 0.0;
        g.lean = 0.0;
        g.lean_snapped = 0;
        let kind = g.kind;
        if let Some(p) = self.objects.player_mut(id) {
            p.set_offset(kind, [0.0; 3]);
        }
        let camera = self.game.camera;
        self.set_camera(host, camera);
    }

    pub fn frame<H: Host + ?Sized>(&mut self, host: &mut H, dt: f32) {
        for i in 0..crate::world::SLOTS as u32 {
            if self.objects.get(i, Cast::Any).is_some_and(|o| o.base().delete) {
                self.objects.remove(i);
            }
        }
        if let Some(p) = self.game.player {
            self.follower_update(host, p, dt);
        }
        for i in (0..self.game.enemies.len()).rev() {
            let e = self.game.enemies[i];
            if self.objects.get(e, Cast::Enemy).is_none() {
                self.game.enemies.remove(i);
            } else {
                self.follower_update(host, e, dt);
            }
        }
        for i in (0..self.game.obstacles.len()).rev() {
            let o = self.game.obstacles[i];
            if self.objects.get(o, Cast::Obstacle).is_none() {
                self.game.obstacles.remove(i);
            } else {
                self.object_update(host, o);
            }
        }
        for i in (0..self.game.explosions.len()).rev() {
            let e = self.game.explosions.remove(i);
            host.set_position(e.gob, e.position);
            host.set_orientation(e.gob, e.orientation);
        }
        if let Some(p) = self.game.player
            && self.objects.follower(p).is_some_and(|f| f.flags & 1 != 0) {
                self.bullets_frame(host);
            }
        if let Some(p) = self.game.player
            && let Some(f) = self.objects.follower(p).filter(|f| !f.models.is_empty()) {
                let at = f.position(host);
                let room = host.room_at(self.game.area, at);
                if room != 0 {
                    self.game.room = room;
                }
            }
        if self.game.area != 0 {
            let scene = host.area_scene(self.game.area);
            if scene != 0 && self.game.room != 0 {
                host.scene_room(scene, self.game.room);
            }
        }
    }

    /// the bullets' checks: each bullet in flight (last first; one whose Gob is gone
    /// leaves the list) against the player, then the enemies, then the obstacles (a hit obstacle's
    /// OnHitBullet, its model's dispatch table, the obstacle deleted); in 107PER's turret, against the
    /// area's walls and its creatures and placeables (a script event with the damage). Then the
    /// player's step against each obstacle's "hitbump" and up to three bump rounds against the
    /// enemies, the first applying hits.
    pub fn bullets_frame<H: Host + ?Sized>(&mut self, host: &mut H) {
        for i in (0..self.game.bullets.len()).rev() {
            let gob = self.game.bullets[i];
            if gob == 0 {
                self.game.bullets.remove(i);
                continue;
            }
            let mut hit = false;
            if let Some(p) = self.game.player
                && self.bullet_hits_follower(host, p, gob) {
                    self.game.bullets.remove(i);
                    hit = true;
                }
            if !hit {
                for j in (0..self.game.enemies.len()).rev() {
                    let e = self.game.enemies[j];
                    if self.objects.get(e, Cast::Enemy).is_none() {
                        self.game.enemies.remove(j);
                        continue;
                    }
                    if self.bullet_hits_follower(host, e, gob) {
                        self.game.bullets.remove(i);
                        hit = true;
                        break;
                    }
                }
            }
            if !hit {
                for j in (0..self.game.obstacles.len()).rev() {
                    let o = self.game.obstacles[j];
                    let Some(model) = self.objects.get(o, Cast::Obstacle).and_then(Object::obstacle).map(|ob| ob.model) else {
                        self.game.obstacles.remove(j);
                        continue;
                    };
                    if self.hit_check_bullet(host, gob, model, o) {
                        self.on_hit_bullet(host, o, false);
                        self.game.bullets.remove(i);
                        hit = true;
                        host.obstacle_hit(model);
                        self.delete_obstacle(host, o);
                        self.game.obstacles.remove(j);
                        break;
                    }
                }
            }
            if !host.module_name().eq_ignore_ascii_case("107PER") {
                continue;
            }
            if hit || self.game.kind != 2 {
                continue;
            }
            let to = host.position(gob);
            let from = host.last_position(gob);
            if from == [0.0; 3] {
                continue;
            }
            if host.world_hit(from, to) {
                host.delete_object(gob);
                self.forget_gob(gob);
                self.game.bullets.remove(i);
                continue;
            }
            if let Some(object) = self.area_walk(host, gob) {
                let damage = match self.behavior_on(gob).and_then(|k| self.behaviors[k].as_ref()) {
                    Some(Behavior::Bullet(f)) => f.bullet.damage,
                    _ => 0,
                };
                host.post_bullet_damage(object, damage);
                host.delete_object(gob);
                self.forget_gob(gob);
                self.game.bullets.remove(i);
            }
        }
        let Some(p) = self.game.player else { return };
        for j in (0..self.game.obstacles.len()).rev() {
            if self.objects.follower(p).is_none_or(|f| f.flags & 2 != 0) {
                break;
            }
            let o = self.game.obstacles[j];
            if self.objects.get(o, Cast::Obstacle).is_none() {
                self.game.obstacles.remove(j);
            } else {
                self.obstacle_hit_check(host, p, o);
            }
        }
        if self.game.player.is_some_and(|p| self.objects.follower(p).is_some_and(|f| f.flags & 2 == 0)) {
            let mut round = 0;
            while round < 3 {
                let Some(p) = self.game.player else { break };
                if self.bump(host, p, round == 0) == 0 {
                    break;
                }
                round += 1;
            }
        }
    }

    pub fn area_walk<H: Host + ?Sized>(&mut self, host: &mut H, bullet: Gob) -> Option<u32> {
        if let Some(answer) = host.area_walk_whole(bullet) {
            return answer;
        }
        let mut object = host.first_area_object()?;
        loop {
            host.behavior(bullet, types::BULLET)?;
            let client = host.server_to_client_id(object);
            let client = host.client_object(client);
            if client != 0 && let Some(model) = Self::client_model(host, client) {
                let to = host.position(bullet);
                let from = host.last_position(bullet);
                if from != [0.0; 3] && host.model_hit(model, from, to) {
                    return Some(object);
                }
            }
            object = host.next_area_object(object)?;
        }
    }

    /// The model of a client object that is a creature or a placeable (see `area_walk`), if it has one.
    fn client_model<H: Host + ?Sized>(host: &mut H, client: u32) -> Option<Gob> {
        if host.as_creature(client) == 0 && host.as_placeable(client) == 0 {
            return None;
        }
        let model = if host.as_creature(client) != 0 {
            let creature = host.as_creature(client);
            let server = host.server_creature(creature);
            if server == 0 || host.server_creature_word_11ac(server) == 0 {
                let creature = host.as_creature(client);
                host.object_gob(creature)
            } else {
                0
            }
        } else {
            let placeable = host.as_placeable(client);
            host.object_gob(placeable)
        };
        (model != 0).then_some(model)
    }

    /// CSWMiniGame::HitCheckBullet (the bullet's Gob, a model, the object it
    /// belongs to): the bullet's step since last frame against the model's "root" part. A hit
    /// leaves the bullet, its shooter, the part and the place on the object and runs its
    /// OnHitBullet; the bullet then explodes ("explode", flags 3: put at the hit, turned to the
    /// hit's normal and a quarter turn about x, by the next frame; deleted on "doneexplode") outside
    /// 505OND and module000, else is deleted at once.
    pub fn hit_check_bullet<H: Host + ?Sized>(&mut self, host: &mut H, bullet: Gob, model: Gob, object: u32) -> bool {
        if host.behavior(bullet, types::BULLET).is_none() {
            return false;
        }
        let Some(root) = host.part(model, "root") else { return false };
        let to = host.position(bullet);
        let from = host.last_position(bullet);
        if from == [0.0; 3] {
            return false;
        }
        let Some(hit) = host.hit_check(model, root, from, to) else { return false };
        let (b, shooter) = match self.behavior_on(bullet).and_then(|k| self.behaviors[k].as_ref()) {
            Some(Behavior::Bullet(f)) => (f.bullet, f.shooter),
            _ => (Default::default(), NONE),
        };
        if let Some(o) = self.objects.get_mut(object, Cast::Any) {
            let base = o.base_mut();
            base.last_bullet = b.copied();
            base.last_shooter = shooter;
            base.last_hit_part = hit.part.clone();
            base.hit_position = hit.position;
        }
        self.on_hit_bullet(host, object, false);
        let module = host.module_name();
        let explode = !module.eq_ignore_ascii_case("505OND") && !{
            let again = host.module_name();
            again.eq_ignore_ascii_case("module000")
        };
        if !explode || !host.play_animation(bullet, Some("explode"), 1.0, 3) {
            host.delete_object(bullet);
            self.forget_gob(bullet);
            return true;
        }
        let turn = direction_quaternion(hit.normal);
        let quarter = quaternion([1.0, 0.0, 0.0], QUARTER);
        self.game.explosions.push(Explosion { gob: bullet, position: hit.position, orientation: fixed_order_mul(turn, quarter) });
        host.detach(bullet);
        host.register_callback(bullet, "doneexplode", Callback::DeleteGob);
        true
    }

    pub fn bump<H: Host + ?Sized>(&mut self, host: &mut H, id: u32, apply: bool) -> usize {
        let Some(models) = self.objects.follower(id).map(|f| f.models.clone()) else { return 0 };
        if models.is_empty() {
            return 0;
        }
        let first = models[0].0;
        let p = host.position(first);
        let before = host.last_position(first);
        let q = host.orientation(first);
        let _axis = self.game.bump_axis(q);
        let radius = self.objects.follower(id).unwrap().radius;
        let mut push = [0.0f32; 3];
        let mut bumps = 0usize;
        let mut worst = 0i32;
        let mut i = self.game.enemies.len();
        while i > 0 {
            i -= 1;
            let e = self.game.enemies[i];
            let Some(ef) = self.objects.get(e, Cast::Enemy).and_then(Object::follower) else {
                self.game.enemies.remove(i);
                continue;
            };
            if !(ef.trigger || self.game.do_bumping != 0) {
                continue;
            }
            let Some(&(em, _)) = ef.models.first() else { continue };
            if em == 0 {
                continue;
            }
            let (trigger, er) = (ef.trigger, ef.radius);
            let b = host.position(em);
            let e_before = host.last_position(em);
            let gap = segments_gap(before, p, e_before, b);
            if !(w(radius) + w(er) > w(gap)) {
                continue;
            }
            if trigger {
                if apply {
                    self.exchange_hits(host, id, e);
                }
                continue;
            }
            let d = sub(p, b);
            let k = r(w(er) + w(radius) + CLEAR);
            let t = scale(k, normalize(d));
            let s = add(t, b);
            let u = sub(s, p);
            push = add(push, u);
            if apply {
                let ef = self.objects.follower(e).unwrap();
                // (`fcomp; test ah, 0x41; jne` takes an unordered pair as "at most": a NaN timer is out of its invincibility.)
                if !(ef.invincible > 0.0) {
                    let damage = self.objects.follower(id).unwrap().bump_damage;
                    self.follower_hit(host, e);
                    self.damage(host, e, damage.wrapping_neg());
                    if let Some(ef) = self.objects.follower_mut(e) {
                        ef.invincible = ef.invincible_period;
                    }
                }
                let eb = self.objects.follower(e).map_or(0, |f| f.bump_damage);
                worst = if eb < worst { worst } else { eb };
                self.exchange_hits(host, id, e);
            }
            bumps += 1;
        }
        if bumps != 0 {
            let n = bumps as f32;
            if n != 0.0 {
                let inv = r(1.0 / w(n));
                push = push.map(|c| r(w(c) * w(inv)));
            }
            let kind = self.game.kind;
            let Some(pl) = self.objects.player_mut(id) else { return bumps };
            let mut o = add(push, pl.offset);
            pl.clamp_offset(kind, &mut o);
            let np = add(o, p);
            let step = sub(np, pl.offset);
            pl.offset = o;
            for &(gob, _) in &models {
                host.set_position(gob, step);
            }
            let f = &mut pl.follower;
            if f.invincible <= 0.0 {
                f.invincible = r(w(f.invincible_period) + w(f.invincible_period));
                if apply {
                    self.follower_hit(host, id);
                    self.damage(host, id, worst.wrapping_neg());
                    if let Some(pl) = self.objects.player_mut(id) {
                        pl.bumped = true;
                    }
                }
            }
        }
        bumps
    }

    /// The bump's exchange: the player's last follower is the enemy and its OnHitFollower runs,
    /// then the enemy's last follower is the player and its OnHitFollower.
    fn exchange_hits<H: Host + ?Sized>(&mut self, host: &mut H, player: u32, enemy: u32) {
        if let Some(o) = self.objects.get_mut(player, Cast::Any) {
            o.base_mut().last_follower = enemy;
        }
        self.on_hit_follower(host, player, false);
        if let Some(o) = self.objects.get_mut(enemy, Cast::Any) {
            o.base_mut().last_follower = player;
        }
        self.on_hit_follower(host, enemy, false);
    }
}

/// : called on `CSWMiniGame`, reads the three party-member
/// object IDs from `CServerExoApp::GetPartyTable` at ` + i * 4` (`i = 0, 1, 2`) into
/// locals and discards them without mutating any game state.
pub fn party_slot_ids(mut party_slot_id: impl FnMut(usize) -> u32) -> [u32; 3] {
    [party_slot_id(0), party_slot_id(1), party_slot_id(2)]
}

#[cfg(test)]
mod w10c_tests {
    use super::*;

    #[test]
    fn helper_reads_three_party_table_slots_in_order() {
        let mut seen = Vec::new();
        let ids = party_slot_ids(|slot| {
            seen.push(slot);
            0x8000_0010 + slot as u32
        });
        assert_eq!(seen, vec![0, 1, 2]);
        assert_eq!(ids, [0x8000_0010, 0x8000_0011, 0x8000_0012]);
    }
}
