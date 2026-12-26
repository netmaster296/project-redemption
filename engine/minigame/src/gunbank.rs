//! The gun banks: CSWMGGunBank (0x6c bytes) and CSWMGTargettingGunBank (0x80)
//! CSWMGBullet's and CSWMGTargettingParameters' constructors, and the bank's gun callbacks.

use crate::behavior::{Behavior, Fire, Track, types};
use crate::objects::{Bullet, ResRef, Targetting, NO_RESREF, resref_text, resref_valid};
use crate::world::World;
use crate::{Callback, Gob, Host, Part};

/// CSWMGGunBank / CSWMGTargettingGunBank.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GunBank {
    pub bullet_model: ResRef,
    pub gun_model: ResRef,
    pub fire_sound: ResRef,
    pub guns: Vec<Gob>,
    pub bullet: Bullet,
    /// The owner's object id.
    pub owner: Option<u32>,
    /// A targetting bank's parameters and target (the player's object id).
    pub targetting: Option<(Targetting, Option<u32>)>,
}

/// CSWMGBullet::CSWMGBullet: all zero, no collision sound.
pub fn new_bullet() -> Bullet {
    Bullet::default()
}

/// CSWMGTargettingParameters::CSWMGTargettingParameters: all zero.
pub fn new_targetting() -> Targetting {
    Targetting::default()
}

impl GunBank {
    pub fn set_speed(&mut self, speed: f32) -> f32 {
        if 0.0 <= speed {
            self.bullet.speed = speed;
        }
        self.bullet.speed
    }

    pub fn set_lifespan(&mut self, lifespan: f32) -> f32 {
        if 0.0 < lifespan {
            self.bullet.lifespan = lifespan;
        }
        self.bullet.lifespan
    }

    pub fn set_target_type(&mut self, kind: u32) {
        if kind & 0x1111_1110 == 0 {
            self.bullet.target_type = kind;
        }
    }

    pub fn set_sensing_radius(&mut self, v: f32) -> f32 {
        let t = &mut self.targetting.get_or_insert_default().0;
        if 0.0 <= v {
            t.sensing_radius = v;
        }
        t.sensing_radius
    }

    pub fn set_horizontal_spread(&mut self, v: f32) -> f32 {
        let t = &mut self.targetting.get_or_insert_default().0;
        if 0.0 <= v || v == -1.0 {
            t.horizontal_spread = v;
        }
        t.horizontal_spread
    }

    pub fn set_vertical_spread(&mut self, v: f32) -> f32 {
        let t = &mut self.targetting.get_or_insert_default().0;
        if 0.0 <= v || v == -1.0 {
            t.vertical_spread = v;
        }
        t.vertical_spread
    }

    pub fn set_inaccuracy(&mut self, v: f32) -> f32 {
        let t = &mut self.targetting.get_or_insert_default().0;
        if 0.0 <= v {
            t.inaccuracy = v;
        }
        t.inaccuracy
    }

    /// dispatch table +8: CSWMGGunBank's return_zero, CSWMGTargettingGunBank's return_true.
    pub fn is_targetting(&self) -> bool {
        self.targetting.is_some()
    }
}

impl World {
    /// The minigame behaviour set on a Gob (this crate's record of Gob::SetBehavior).
    pub fn behavior_on(&self, gob: Gob) -> Option<usize> {
        self.behavior_gobs.iter().rev().find(|e| e.0 == gob).map(|e| e.1)
    }

    /// Gob::SetBehavior with one of the minigame's behaviours, recorded.
    pub fn set_behavior<H: Host + ?Sized>(&mut self, host: &mut H, gob: Gob, behavior: Behavior) -> usize {
        let index = self.add_behavior(behavior);
        self.behavior_gobs.retain(|e| e.0 != gob);
        self.behavior_gobs.push((gob, index));
        host.set_behavior(gob, Some(index));
        // The kind a host that keeps its own Gob records answers GetBehavior and the type by.
        if let Some(b) = self.behaviors[index].as_ref() {
            host.set_behavior_kind(gob, b.kind());
        }
        index
    }

    /// CSWMGGunBank::CSWMGGunBank: the bullet model, the gun model ( with
    /// no guns yet), the bullet's damage, then its speed, rate, lifespan and target type through
    /// their setters, its collision sound, the owner.
    pub fn new_gun_bank<H: Host + ?Sized>(&mut self, host: &mut H, owner: u32, bullet_model: &ResRef, gun_model: &ResRef, bullet: &Bullet) -> usize {
        let index = self.add_bank(GunBank { bullet_model: *bullet_model, bullet: new_bullet(), ..GunBank::default() });
        self.set_gun_model(host, index, gun_model);
        self.bank_rate_of_fire(host, index, bullet.rate_of_fire);
        let b = self.banks[index].as_mut().unwrap();
        b.bullet.damage = bullet.damage;
        b.set_speed(bullet.speed);
        b.set_lifespan(bullet.lifespan);
        b.set_target_type(bullet.target_type);
        b.bullet.collision_sound = bullet.collision_sound;
        b.owner = Some(owner);
        index
    }

    /// CSWMGTargettingGunBank::CSWMGTargettingGunBank: the bank, then the parameters
    /// through their setters (radius, horizontal, vertical, inaccuracy) and the target.
    pub fn new_targetting_bank<H: Host + ?Sized>(&mut self, host: &mut H, owner: u32, bullet_model: &ResRef, gun_model: &ResRef, bullet: &Bullet, params: &Targetting, target: Option<u32>) -> usize {
        let index = self.new_gun_bank(host, owner, bullet_model, gun_model, bullet);
        let b = self.banks[index].as_mut().unwrap();
        b.targetting = Some((new_targetting(), None));
        b.set_sensing_radius(params.sensing_radius);
        b.set_horizontal_spread(params.horizontal_spread);
        b.set_vertical_spread(params.vertical_spread);
        b.set_inaccuracy(params.inaccuracy);
        b.targetting.as_mut().unwrap().1 = target;
        index
    }

    pub fn set_gun_model<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize, model: &ResRef) {
        let Some(b) = self.banks[bank].as_mut() else { return };
        b.gun_model = *model;
        let count = b.guns.len();
        for _ in 0..count {
            let old = self.banks[bank].as_ref().unwrap().guns[0];
            let mut new_gob: Gob = 0;
            let mut parent: Gob = 0;
            let mut part: Part = 0;
            let mut target: Gob = 0;
            let old_behavior = host.behavior(old, u32::MAX);
            let old_kind = old_behavior.map(|b| host.behavior_type(b));
            let recorded = self.behavior_on(old).and_then(|i| self.behaviors[i].clone());
            match (&old_kind, &recorded) {
                (Some(types::TRACK_AND_FIRE), Some(Behavior::Track(t))) => {
                    target = t.target;
                    parent = t.parent;
                    part = t.part;
                }
                (Some(types::FIRE), Some(Behavior::Fire(f))) => {
                    parent = f.parent;
                    part = f.part;
                }
                _ => {}
            }
            if parent != 0 && part != 0 {
                let gun_model = self.banks[bank].as_ref().unwrap().gun_model;
                let gob = host.new_object(&resref_text(&gun_model));
                if gob != 0 {
                    new_gob = gob;
                    let kind = host.behavior_type(old_behavior.unwrap_or(0));
                    if kind == types::TRACK_AND_FIRE {
                        if let Some(Behavior::Track(t)) = &recorded {
                            let mut n = Track::new(gob, parent, part, target, true);
                            n.params = t.params;
                            n.target_radius = t.target_radius;
                            n.target_offset = t.target_offset;
                            n.set_rate_of_fire(t.rate);
                            n.sound = t.sound;
                            self.set_behavior(host, gob, Behavior::Track(n));
                            host.register_callback(gob, "*", Callback::FireGun(bank));
                        }
                    } else if kind == types::FIRE
                        && let Some(Behavior::Fire(f)) = &recorded {
                            let mut n = Fire::new(gob, parent, part);
                            n.set_rate_of_fire(f.rate);
                            n.sound = f.sound;
                            self.set_behavior(host, gob, Behavior::Fire(n));
                            host.register_callback(gob, "*", Callback::FireGun(bank));
                        }
                    host.attach_to_part(gob, parent, part);
                }
            }
            let b = self.banks[bank].as_mut().unwrap();
            b.guns.remove(0);
            if old != 0 {
                host.delete_object(old);
                self.forget_gob(old);
            }
            if new_gob != 0 {
                host.play_animation(new_gob, Some("ready"), 1.0, 0);
                self.banks[bank].as_mut().unwrap().guns.push(new_gob);
            }
        }
    }

    pub fn bank_rate_of_fire<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize, rate: f32) -> f32 {
        let Some(b) = self.banks[bank].as_mut() else { return 0.0 };
        if 0.0 <= rate {
            b.bullet.rate_of_fire = rate;
            let guns = b.guns.clone();
            for gun in guns {
                let kind = host.behavior(gun, u32::MAX).map(|h| host.behavior_type(h));
                if let Some(i) = self.behavior_on(gun) {
                    match (kind, self.behaviors[i].as_mut()) {
                        (Some(types::TRACK_AND_FIRE), Some(Behavior::Track(t))) => t.set_rate_of_fire(rate),
                        (Some(types::FIRE), Some(Behavior::Fire(f))) => f.set_rate_of_fire(rate),
                        _ => {}
                    }
                }
            }
        }
        self.banks[bank].as_ref().unwrap().bullet.rate_of_fire
    }

    pub fn add_gun<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize, parent: Gob, part: Part) {
        let Some(b) = self.banks[bank].as_ref() else { return };
        if b.targetting.is_some() {
            return self.add_targetting_gun(host, bank, parent, part);
        }
        if !resref_valid(&b.gun_model) || parent == 0 || part == 0 {
            return;
        }
        let (model, rate, sound) = (b.gun_model, b.bullet.rate_of_fire, b.fire_sound);
        let gob = host.new_object(&resref_text(&model));
        if gob == 0 {
            return;
        }
        let mut f = Fire::new(gob, parent, part);
        f.set_rate_of_fire(rate);
        f.sound = sound;
        self.set_behavior(host, gob, Behavior::Fire(f));
        host.register_callback(gob, "*", Callback::FireGun(bank));
        host.play_animation(gob, Some("ready"), 1.0, 0);
        self.banks[bank].as_mut().unwrap().guns.push(gob);
    }

    fn add_targetting_gun<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize, parent: Gob, part: Part) {
        let b = self.banks[bank].as_ref().unwrap();
        if !resref_valid(&b.gun_model) || parent == 0 || part == 0 {
            return;
        }
        let (model, rate, sound) = (b.gun_model, b.bullet.rate_of_fire, b.fire_sound);
        let (params, target) = b.targetting.unwrap();
        let gob = host.new_object(&resref_text(&model));
        if gob == 0 {
            return;
        }
        let target_follower = target.and_then(|t| self.objects.follower(t));
        let target_model = target_follower.and_then(|f| f.models.first().map(|m| m.0)).unwrap_or(0);
        let mut t = Track::new(gob, parent, part, target_model, true);
        t.set_rate_of_fire(rate);
        t.params = params;
        t.target_radius = target_follower.map_or(0.0, |f| f.radius);
        t.sound = sound;
        if let Some(p) = target.and_then(|t| self.objects.get(t, crate::world::Cast::Player)).and_then(|o| o.player()) {
            t.target_offset = p.target_offset;
        }
        self.set_behavior(host, gob, Behavior::Track(t));
        host.register_callback(gob, "*", Callback::FireGun(bank));
        host.play_animation(gob, Some("ready"), 1.0, 0);
        self.banks[bank].as_mut().unwrap().guns.push(gob);
    }

    pub fn remove_gun<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize, gun: Gob) -> bool {
        let Some(b) = self.banks[bank].as_mut() else { return false };
        let Some(i) = b.guns.iter().position(|&g| g == gun) else { return false };
        host.attach(gun, 0, None, 0);
        b.guns.remove(i);
        true
    }

    pub fn clear_guns<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize) -> usize {
        let Some(b) = self.banks[bank].as_mut() else { return 0 };
        let guns: Vec<Gob> = b.guns.drain(..).collect();
        let n = guns.len();
        for gun in guns.into_iter().rev() {
            host.attach(gun, 0, None, 0);
            if gun != 0 {
                host.delete_object(gun);
                self.forget_gob(gun);
            }
        }
        n
    }

    /// CSWMGGunBank::~CSWMGGunBank: the guns cleared, the bank gone.
    pub fn delete_bank<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize) {
        self.clear_guns(host, bank);
        self.banks[bank] = None;
    }

    /// CSWMGGunBank::Die: every gun, last first, stops its animation and
    /// plays "die" (once): one without it is removed and deleted at once, the others when it ends
    pub fn bank_die<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize) {
        let Some(b) = self.banks[bank].as_ref() else { return };
        if b.targetting.is_some() {
            return self.targetting_die(host, bank);
        }
        let guns = b.guns.clone();
        for &gun in guns.iter().rev() {
            host.play_animation(gun, None, 1.0, 0);
            if host.play_animation(gun, Some("die"), 1.0, 1) {
                host.register_callback(gun, "donedie", Callback::GunDied(bank));
            } else {
                self.remove_gun(host, bank, gun);
                if gun != 0 {
                    host.delete_object(gun);
                }
            }
        }
    }

    /// CSWMGTargettingGunBank::Die: a gun without its TrackAndFire, or one hanging from
    /// nothing, is removed and deleted; the others are left hanging from their part by a plain
    /// CAurBehaviorAttach, stop and play "die" as above.
    fn targetting_die<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize) {
        let guns = self.banks[bank].as_ref().unwrap().guns.clone();
        for &gun in guns.iter().rev() {
            let found = host.behavior(gun, types::TRACK_AND_FIRE);
            let hang = match (found, self.behavior_on(gun).and_then(|i| self.behaviors[i].as_ref())) {
                (Some(_), Some(Behavior::Track(t))) => Some((t.parent, t.part)),
                (Some(_), _) => Some((0, 0)),
                (None, _) => None,
            };
            match hang {
                Some((parent, part)) if parent != 0 && part != 0 => {
                    host.attach_behavior(gun, parent, part);
                    self.behavior_gobs.retain(|e| e.0 != gun);
                    host.play_animation(gun, None, 1.0, 0);
                    if host.play_animation(gun, Some("die"), 1.0, 1) {
                        host.register_callback(gun, "donedie", Callback::GunDied(bank));
                    } else {
                        self.remove_gun(host, bank, gun);
                        host.delete_object(gun);
                    }
                }
                _ => {
                    self.remove_gun(host, bank, gun);
                    if gun != 0 {
                        host.delete_object(gun);
                    }
                }
            }
        }
    }

    /// The bank's Hit: every gun plays "damage" once and goes back to "ready".
    pub fn bank_hit<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize) {
        let Some(b) = self.banks[bank].as_ref() else { return };
        for &gun in &b.guns {
            host.play_animation(gun, Some("damage"), 1.0, 1);
            host.play_animation(gun, Some("ready"), 1.0, 0x20);
        }
    }

    pub fn bank_fire<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize) {
        let Some(b) = self.banks[bank].as_ref() else { return };
        for gun in b.guns.clone() {
            if host.behavior(gun, types::FIRE).is_some()
                && let Some(Behavior::Fire(f)) = self.behavior_on(gun).and_then(|i| self.behaviors[i].as_mut()) {
                    f.fire(host);
                }
        }
    }

    /// ("startfire"): the owner's last fired bullet becomes the bank's and its
    /// OnFire script (7) runs.
    pub fn bank_on_fire<H: Host + ?Sized>(&mut self, host: &mut H, bank: usize) {
        let Some(b) = self.banks[bank].as_ref() else { return };
        let bullet = b.bullet;
        let Some(owner) = b.owner else { return };
        let Some(o) = self.objects.get_mut(owner, crate::world::Cast::Any) else { return };
        let script = o.script_name(7);
        if let Some(f) = o.follower_mut() {
            f.last_fired = bullet.copied();
        }
        if resref_valid(&script) {
            host.run_script(&resref_text(&script), owner);
        }
    }

    /// (a gun's "donedie"): the gun removed and deleted; a bank left without guns
    /// leaves its dead owner's list and is deleted.
    pub fn gun_died<H: Host + ?Sized>(&mut self, host: &mut H, gun: Gob, bank: Option<usize>) {
        let Some(bank) = bank.filter(|&b| self.banks.get(b).is_some_and(Option::is_some)) else {
            if gun != 0 {
                host.delete_object(gun);
            }
            return;
        };
        self.remove_gun(host, bank, gun);
        if gun != 0 {
            host.delete_object(gun);
            self.forget_gob(gun);
        }
        let b = self.banks[bank].as_ref().unwrap();
        if b.guns.is_empty() {
            if let Some(owner) = b.owner {
                self.remove_dead_bank(owner, bank);
            }
            self.delete_bank(host, bank);
        }
    }
}

/// The empty CResRef, for callers building banks by hand.
pub const EMPTY: ResRef = NO_RESREF;
