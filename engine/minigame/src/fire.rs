//! FireGunCallback, the callbacks the minigame registers on Gobs and its behaviours'
//! Control, as the scene hands them back.

#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::neg_multiply)]

use crate::behavior::{Behavior, BulletFlight, Flight, types};
use crate::math::{Q4, V3, add, conjugate, direction_quaternion, fixed_order_mul, normalize, quaternion, r, rotate, scale, sub, w};
use crate::objects::resref_text;
use crate::world::{NONE, World};
use crate::{Callback, Gob, Host};

/// pi / 2 as a float (0x3fc90fdb).
const QUARTER: f32 = std::f32::consts::FRAC_PI_2;
/// The CRT rand's middle (0x3fff) the inaccuracy subtracts.
const RAND_MIDDLE: i32 = 0x3fff;

/// `sscanf(event, "fire%d")`: the number after "fire", with an optional sign. The format's "fire" is
/// matched as written (the event's case-blind "fire" was matched before): "Fire1", or "fire" with no
/// digits, leave the game's int unset and it formats its stack's leftovers (here 0).
fn fire_number(event: &str) -> i32 {
    event.strip_prefix("fire").and_then(|rest| crate::follower::scan_d(rest.as_bytes())).unwrap_or(0)
}

/// What FireGunCallback computes before it makes the bullet: where it starts and how it is
/// turned (the part's frame, or a targetting gun's aim with its inaccuracy).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub position: V3,
    pub orientation: Q4,
}

/// A targetting gun's aim: the target's aim point (its
/// position turned by its orientation, moved by the aim offset, turned back), pushed off by the
/// inaccuracy (three rand draws less 0x3fff, normalized, scaled by the target's radius times the
/// inaccuracy, its part along the line of fire taken off), then the turn from +Z onto the line from
/// the bullet hook to it, after a quarter turn about x.
pub fn aim<H: Host + ?Sized>(host: &mut H, from: V3, target_q: Q4, target_p: V3, offset: V3, inaccuracy: f32, target_radius: f32, snap: bool) -> Q4 {
    let turned = rotate(target_q, target_p, snap);
    let moved = [r(w(offset[0]) + w(turned[0])), r(w(offset[1]) + w(turned[1])), r(w(offset[2]) + w(turned[2]))];
    let mut point = rotate(conjugate(target_q), moved, snap);
    if 0.0 < inaccuracy {
        let a = host.rand() - RAND_MIDDLE;
        let b = host.rand() - RAND_MIDDLE;
        let c = host.rand() - RAND_MIDDLE;
        let v = normalize([a as f32, b as f32, c as f32]);
        let f = r(w(target_radius) * w(inaccuracy));
        let v = v.map(|x| r(w(x) * w(f)));
        let dir = normalize(sub(point, from));
        let along = r((w(v[2]) * w(dir[2]) + w(v[1]) * w(dir[1])) + w(v[0]) * w(dir[0]));
        let projected = scale(along, dir);
        let pushed = add(point, v);
        point = sub(pushed, projected);
    }
    let line = sub(point, from);
    let quarter = quaternion([1.0, 0.0, 0.0], QUARTER);
    fixed_order_mul(quarter, direction_quaternion(line))
}

impl World {
    /// FireGunCallback. On "fireN": the bullet starts at
    /// the gun's "bullethookN" part (none: an error line, nothing more) as a new Gob of the bank's
    /// bullet model, turned as the part (or, for a targetting bank, aimed at its gun's target: a
    /// gun without its TrackAndFire deletes the bullet), playing "ready". A bank of the player's
    /// track fires with the player's speed added for the bullet's start and its model's turn. The
    /// bullet goes into the gun's scene with a CSWMGBehaviorBullet of the bank's bullet and owner
    /// and joins the bullets in flight. On "startfire": the bank's OnFire.
    pub fn fire_gun_callback<H: Host + ?Sized>(&mut self, host: &mut H, gun: Gob, event: &str, bank: usize) {
        let lower = event.to_ascii_lowercase();
        if !lower.starts_with("fire") {
            if lower.starts_with("start") && lower[5..].starts_with("fire") {
                self.bank_on_fire(host, bank);
            }
            return;
        }
        let n = fire_number(event);
        let hook = format!("bullethook{n}");
        let Some((position, part_q)) = host.part_world(gun, &hook) else { return };
        let Some(b) = self.banks.get(bank).and_then(Option::as_ref) else { return };
        let (bullet_model, targetting, owner, bullet) = (b.bullet_model, b.targetting.is_some(), b.owner, b.bullet);
        let gob = host.new_object(&resref_text(&bullet_model));
        if gob == 0 {
            return;
        }
        let mut q = part_q;
        if targetting {
            if host.behavior(gun, types::TRACK_AND_FIRE).is_none() {
                host.delete_object(gob);
                return;
            }
            let Some(Behavior::Track(t)) = self.behavior_on(gun).and_then(|i| self.behaviors[i].clone()) else {
                host.delete_object(gob);
                return;
            };
            let tq = host.orientation(t.target);
            let tp = host.position(t.target);
            q = aim(host, position, tq, tp, t.target_offset, t.params.inaccuracy, t.target_radius, self.globals.snap);
        }
        host.play_animation(gob, Some("ready"), 1.0, 0);
        let player = self.game.player.and_then(|p| self.objects.follower(p)).map(|f| (f.track, f.speed, f.model(0)));
        let owner_track = owner.and_then(|o| self.objects.follower(o)).map(|f| f.track);
        let same_track = match (owner_track, player) {
            (Some(t), Some((pt, _, _))) => t == pt,
            _ => false,
        };
        if same_track {
            let (_, speed, model) = player.unwrap();
            let b = self.banks[bank].as_mut().unwrap();
            let s = r(w(b.bullet.speed) + w(speed));
            b.set_speed(s);
            q = host.orientation(model);
        }
        let scene = host.scene_of(gun);
        host.attach_to_scene(gob, scene);
        host.set_position(gob, position);
        host.set_orientation(gob, q);
        let flight_bullet = self.banks[bank].as_ref().map_or(bullet, |b| b.bullet);
        let flight = BulletFlight::new(gob, owner.unwrap_or(NONE), &flight_bullet);
        self.set_behavior(host, gob, Behavior::Bullet(flight));
        self.add_bullet(gob);
        if same_track {
            let (_, speed, _) = player.unwrap();
            let b = self.banks[bank].as_mut().unwrap();
            let s = r(w(b.bullet.speed) - w(speed));
            b.set_speed(s);
        }
    }

    /// A callback the scene hands back (lib.rs `Callback`): the Gob and the event it fired on.
    pub fn callback<H: Host + ?Sized>(&mut self, host: &mut H, gob: Gob, event: &str, callback: Callback) {
        match callback {
            Callback::StartTrack(id) => self.start_track(host, gob, id),
            Callback::AnimKey(id) => self.on_anim_key(host, gob, event, id),
            Callback::ReportKey => {}
            Callback::ModelDied(id) => self.model_died(host, gob, Some(id)),
            Callback::DeleteGob => {
                if gob != 0 {
                    host.delete_object(gob);
                }
                self.forget_gob(gob);
            }
            Callback::FireGun(bank) => self.fire_gun_callback(host, gob, event, bank),
            Callback::GunDied(bank) => self.gun_died(host, gob, Some(bank)),
        }
    }

    /// A behaviour's Control as the scene runs it each frame, with the base's answer
    /// (CAurBehaviorAttach::Control / CAurBehavior::Control): whether it stays.
    pub fn control_behavior<H: Host + ?Sized>(&mut self, host: &mut H, index: usize, base: bool, dt: f32) -> bool {
        let snap = self.globals.snap;
        let Some(b) = self.behaviors.get_mut(index).and_then(Option::as_mut) else { return false };
        match b {
            Behavior::Fire(f) => f.control(base, dt),
            Behavior::Track(t) if t.fires => t.track_and_fire(host, base, snap, dt),
            Behavior::Track(t) => t.track(host, base, snap),
            Behavior::Bullet(f) => {
                let owner = f.owner;
                match f.control(host, base, dt) {
                    Flight::Flew => true,
                    Flight::Stopped => false,
                    Flight::Spent => {
                        self.behaviors[index] = None;
                        self.behavior_gobs.retain(|e| e.0 != owner);
                        self.forget_gob(owner);
                        false
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fire_events_numbers() {
        assert_eq!(fire_number("fire2"), 2);
        assert_eq!(fire_number("fire13x"), 13);
        assert_eq!(fire_number("fire -4"), -4);
        assert_eq!(fire_number("FIRE13"), 0);
        assert_eq!(fire_number("fire"), 0);
    }
}
