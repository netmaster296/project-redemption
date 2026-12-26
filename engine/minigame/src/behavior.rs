//! The minigame's scene behaviours: CSWMGBehaviorFire (a gun that fires on
//! command), CSWMGBehaviorTrack (a gun that turns to follow a target), CSWMGBehaviorTrackAndFire
//! (both, firing when on target) and CSWMGBehaviorBullet (a bullet flying straight until its
//! lifespan runs out).

#![allow(clippy::neg_cmp_op_on_partial_ord, clippy::neg_multiply)]

use crate::math::{V3, add, conjugate, dot, fixed_order_mul, pitch, r, roll, rotate, scale, sub, w, yaw, yaw_pitch_roll, ydir};
use crate::objects::{Bullet, ResRef, Targetting, NO_RESREF, resref_text, resref_valid};
use crate::{Gob, Host, Part};

/// The behaviour types.
pub mod types {
    pub const TRACK_AND_FIRE: u32 = 0xaaaa;
    pub const BULLET: u32 = 0xaaab;
    pub const TRACK: u32 = 0xaaac;
    pub const FIRE: u32 = 0xaaad;
}

/// CSWMGBehaviorFire (0x54 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fire {
    pub owner: Gob,
    pub parent: Gob,
    pub part: Part,
    /// : the fire sound.
    pub sound: ResRef,
    pub rate: f32,
    pub cooldown: f32,
}

/// CSWMGBehaviorTrack (0x64 bytes) and CSWMGBehaviorTrackAndFire (0x7c), which adds the fire sound
/// the rate and the cooldown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub owner: Gob,
    pub parent: Gob,
    pub part: Part,
    /// : the spreads, the sensing radius and the inaccuracy.
    pub params: Targetting,
    /// : whether the last Control found the target within the spreads.
    pub on_target: bool,
    /// : the target's sphere radius.
    pub target_radius: f32,
    /// : the target's model (a safe pointer: 0 once gone).
    pub target: Gob,
    /// : where on the target it aims, in the target's frame.
    pub target_offset: V3,
    /// TrackAndFire's.
    pub fires: bool,
    pub sound: ResRef,
    pub rate: f32,
    pub cooldown: f32,
}

/// CSWMGBehaviorBullet (0x40 bytes): the owner, the bullet and who fired it
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BulletFlight {
    pub owner: Gob,
    pub bullet: Bullet,
    pub shooter: u32,
}

/// One of the minigame's behaviours.
#[derive(Clone, Debug, PartialEq)]
pub enum Behavior {
    Fire(Fire),
    Track(Track),
    Bullet(BulletFlight),
}

impl Behavior {
    /// dispatch table.
    pub fn kind(&self) -> u32 {
        match self {
            Behavior::Fire(_) => types::FIRE,
            Behavior::Track(t) if t.fires => types::TRACK_AND_FIRE,
            Behavior::Track(_) => types::TRACK,
            Behavior::Bullet(_) => types::BULLET,
        }
    }
}

/// The cooldown both Controls count down: when above 0, `cooldown − dt`, held
/// at 0.
fn count_down(cooldown: &mut f32, dt: f32) {
    if 0.0 < *cooldown {
        let left = r(w(*cooldown) - w(dt));
        // `0 <= left` as the x87 tests it: a NaN goes to 0.
        *cooldown = if 0.0 <= left { left } else { 0.0 };
    }
}

/// Both SetRateOfFires: a running cooldown shortened by the rate's drop
/// (`cooldown − (rate − new)`, in doubles), then the new rate.
fn set_rate(rate: &mut f32, cooldown: &mut f32, new: f32) {
    if *cooldown < *rate && *cooldown != 0.0 {
        *cooldown = r(w(*cooldown) - (w(*rate) - w(new)));
    }
    *rate = new;
}

impl Fire {
    /// CSWMGBehaviorFire::CSWMGBehaviorFire: no sound, no cooldown (the rate is left as
    /// the heap had it until SetRateOfFire).
    pub fn new(owner: Gob, parent: Gob, part: Part) -> Fire {
        Fire { owner, parent, part, sound: NO_RESREF, rate: 0.0, cooldown: 0.0 }
    }

    pub fn control(&mut self, base: bool, dt: f32) -> bool {
        if !base {
            return false;
        }
        count_down(&mut self.cooldown, dt);
        true
    }

    /// CSWMGBehaviorFire::Fire: with no cooldown left, the cooldown
    /// restarts, the gun plays "fire" (once) and goes back to "ready" (flags 0x20), and the fire
    /// sound plays (group 0x17); whether it fired.
    pub fn fire<H: Host + ?Sized>(&mut self, host: &mut H) -> bool {
        if self.cooldown != 0.0 {
            return false;
        }
        self.cooldown = self.rate;
        host.play_animation(self.owner, Some("fire"), 1.0, 1);
        host.play_animation(self.owner, Some("ready"), 1.0, 0x20);
        if resref_valid(&self.sound) {
            host.play_sound(&resref_text(&self.sound), 0x17, 0);
        }
        true
    }

    pub fn set_rate_of_fire(&mut self, rate: f32) {
        set_rate(&mut self.rate, &mut self.cooldown, rate);
    }
}

impl Track {
    /// CSWMGBehaviorTrack::CSWMGBehaviorTrack: no parameters, not on target, the
    /// target's model kept (a dependency of the behaviour); TrackAndFire's constructor
    /// adds no sound and no cooldown.
    pub fn new(owner: Gob, parent: Gob, part: Part, target: Gob, fires: bool) -> Track {
        Track { owner, parent, part, target, fires, ..Track::default() }
    }

    pub fn track<H: Host + ?Sized>(&mut self, host: &mut H, base: bool, snap: bool) -> bool {
        self.on_target = false;
        if !base {
            return false;
        }
        if self.target == 0 {
            host.detach(self.owner);
            return false;
        }
        let q = host.orientation(self.owner);
        let p = host.position(self.owner);
        let turned = rotate(q, p, snap);
        let unturn = conjugate(q);
        let moved = add(turned, self.target_offset);
        let back = rotate(unturn, moved, snap);
        let unturn2 = conjugate(q);
        let target_p = host.position(self.target);
        let diff = sub(target_p, back);
        let aim = rotate(unturn2, diff, snap);
        let radius = self.params.sensing_radius;
        let squared = r(w(radius) * w(radius));
        // `fld r²; fcompp; test ah, 5; jp`: out of range only when r² is below the dot.
        if squared < dot(aim, aim) {
            return true;
        }
        let mut pitch = pitch(aim);
        let mut yaw = yaw(aim);
        self.on_target = true;
        if self.params.horizontal_spread >= 0.0 && r(w(yaw).abs()) > self.params.horizontal_spread {
            self.on_target = false;
            yaw = if yaw < 0.0 { r(-w(self.params.horizontal_spread)) } else { self.params.horizontal_spread };
        }
        if self.params.vertical_spread >= 0.0 && r(w(pitch).abs()) > self.params.vertical_spread {
            self.on_target = false;
            pitch = if pitch < 0.0 { r(-w(self.params.vertical_spread)) } else { self.params.vertical_spread };
        }
        let turn = yaw_pitch_roll(yaw, r(-w(pitch)), roll(q));
        host.set_orientation(self.owner, fixed_order_mul(q, turn));
        true
    }

    pub fn track_and_fire<H: Host + ?Sized>(&mut self, host: &mut H, base: bool, snap: bool, dt: f32) -> bool {
        if !self.track(host, base, snap) {
            return false;
        }
        count_down(&mut self.cooldown, dt);
        if self.on_target && self.cooldown == 0.0 {
            self.cooldown = self.rate;
            host.play_animation(self.owner, Some("fire"), 1.0, 1);
            host.play_animation(self.owner, Some("ready"), 1.0, 0x20);
            if resref_valid(&self.sound) {
                let at = host.position(self.owner);
                host.play_sound_3d(&resref_text(&self.sound), at, 0x18);
            }
        }
        true
    }

    pub fn set_rate_of_fire(&mut self, rate: f32) {
        set_rate(&mut self.rate, &mut self.cooldown, rate);
    }
}

/// What a bullet's Control did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flight {
    /// The base said stop.
    Stopped,
    /// It moved on.
    Flew,
    /// Its lifespan ran out: its Gob was deleted.
    Spent,
}

impl BulletFlight {
    pub fn new(owner: Gob, shooter: u32, bullet: &Bullet) -> BulletFlight {
        BulletFlight { owner, bullet: bullet.copied(), shooter }
    }

    pub fn control<H: Host + ?Sized>(&mut self, host: &mut H, base: bool, dt: f32) -> Flight {
        if !base {
            return Flight::Stopped;
        }
        self.bullet.lifespan = r(w(self.bullet.lifespan) - w(dt));
        let left = self.bullet.lifespan;
        // `fVar1 < 0.0 == (fVar1 == 0.0)`: on while above 0 (a NaN flies on).
        if !(left <= 0.0) {
            let p = host.position(self.owner);
            let q = host.orientation(self.owner);
            let step = r(w(dt) * w(self.bullet.speed));
            let along = scale(step, ydir(q));
            host.set_position(self.owner, add(along, p));
            Flight::Flew
        } else {
            if self.owner != 0 {
                host.delete_object(self.owner);
            }
            Flight::Spent
        }
    }
}
