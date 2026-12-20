//! CSWCObject's animation state as the objects that stand in the world use it (placeables, doors
//! triggers), without a window or a Gob: the logic placeable_client.rs, door_client.rs and
//! trigger_client.rs share. `client_anim.rs`'s `Animator` is the creature's copy of the same code
//! (a creature has an animation set that maps the numbers; these objects map them with their own
//! anim base's ServerToClientAnimation, so the row of animations.2da a number plays differs).
//!
//! - CSWCObject::AnimationFireAndForget and AnimationLooping for an object
//! that is not a creature: the cutscene numbers 1000..0x467 and 0x4b0..0x52f are fire-and-forget
//! for a placeable too (type 9), the looping cutscene numbers for a creature only; otherwise the
//! anim base's number mapped to a row and the row's `fireforget` / `looping` column.
//! - CSWCObject::SetAnimation for these objects: the transitions between loops that
//! a placeable (0x2759..0x275b) and a door (0x2726, 0x2742) make. The creature-only numbers of
//! that function (deaths, sits, knock-downs: the `Animator`'s) never reach these objects and are
//! left out; the object has no server creature, so there is no dead gate and no equipment.

use crate::client_anim::{AnimBase, Animator, Queued};
use tsl_formats::twoda::TwoDA;

/// CSWCObject +8, the object type byte, of the objects here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Trigger = 7,
    Placeable = 9,
    Door = 10,
}

/// The pause the animation code falls back to for an object that is not a creature
/// (SetAnimation's `local_188 = 10000` when AsSWCCreature is null).
pub const PAUSE: u16 = 10000;

/// animations.2da's columns the Animation* tests read, by row.
#[derive(Clone, Debug, Default)]
pub struct Table {
    /// looping, fireforget, stationary per row (None: C2DA::GetINTEntry failed).
    rows: Vec<[Option<bool>; 3]>,
    /// The `name` column: "" for `****`.
    names: Vec<String>,
}

impl Table {
    pub fn new(t: &TwoDA) -> Table {
        let columns = ["looping", "fireforget", "stationary"];
        let rows = (0..t.rows()).map(|r| columns.map(|c| t.get(r, c).and_then(|v| v.trim().parse::<i32>().ok()).map(|v| v != 0))).collect();
        let names = (0..t.rows()).map(|r| t.get(r, "name").filter(|n| *n != "****").unwrap_or("").to_string()).collect();
        Table { rows, names }
    }

    fn entry(&self, row: u16, column: usize) -> Option<bool> {
        self.rows.get(row as usize).and_then(|r| r[column])
    }

    /// CSWCObject::AnimationFireAndForget on the object.
    pub fn fire_and_forget(&self, kind: Kind, id: u16, map: fn(u16) -> u16) -> bool {
        // The type byte 5 (a creature) or 9 (a placeable) with the cutscene one-shots.
        if kind == Kind::Placeable && matches!(id, 1000..=0x467 | 0x4b0..=0x52f) {
            return true;
        }
        self.entry(map(id), 1) == Some(true)
    }

    /// CSWCObject::AnimationLooping: the cutscene loops are a creature's (type 5) alone.
    pub fn looping(&self, id: u16, map: fn(u16) -> u16) -> bool {
        self.entry(map(id), 0) == Some(true)
    }

    /// CSWCObject::AnimationStationary: the row's column, true without one.
    pub fn stationary(&self, id: u16, map: fn(u16) -> u16) -> bool {
        self.entry(map(id), 2) != Some(false)
    }

    /// The row's name (animations.2da `name`), "" without one.
    pub fn name(&self, row: u16) -> &str {
        self.names.get(row as usize).map_or("", String::as_str)
    }
}

/// CSWCObject's animation fields for a placeable, a door or a trigger.
#[derive(Clone, Debug)]
pub struct ObjectAnim {
    pub kind: Kind,
    pub current: u16,
    pub speed: f32,
    pub looping: u16,
    pub queue: Vec<Queued>,
    /// : how long the fire-and-forget animation showing has left (ms).
    pub remaining: i32,
    /// : the milliseconds since the last AIUpdate.
    pub dt_ms: u32,
    /// The world time (ms) the queue's entries are stamped with.
    pub now: u64,
    /// / : the Gob is off its place for a cutscene animation (and stays locked).
    pub out_of_place: bool,
    pub cutscene_lock: bool,
    /// The in-game GUI's, AnimatedCut.
    pub dialog_gui: bool,
    /// The anim base's mapping of a number to an animations.2da row.
    pub map: fn(u16) -> u16,
}

/// The queue's capacity.
pub const QUEUE_CAPACITY: usize = 8;

impl ObjectAnim {
    /// A new object: CSWCObject's constructor leaves and at 0, the speed 1.0; the
    /// subclass's constructor sets (`shown`: 0x275c for a placeable, 0x2726 for a door).
    pub fn new(kind: Kind, shown: u16, map: fn(u16) -> u16) -> ObjectAnim {
        ObjectAnim { kind, current: shown, speed: 1.0, looping: 0, queue: Vec::new(), remaining: 0, dt_ms: 0, now: 0, out_of_place: false, cutscene_lock: false, dialog_gui: false, map }
    }

    /// CSWCObject::InsertFireForgetAnimation with no delay: after those queued. A full
    /// queue (8) takes no more.
    pub fn insert(&mut self, id: u16, time: u32, speed: f32) {
        if self.queue.len() < QUEUE_CAPACITY {
            self.queue.push(Queued { id, due: self.now, time, speed });
        }
    }

    /// GetTopFireForgetAnimation: the first queued once it is due: (number, speed
    /// time), the time cut by how late it is (at least 50 ms) and the speed raised to match.
    pub fn top(&self) -> Option<(u16, f32, u32)> {
        let e = self.queue.first()?;
        if self.now < e.due {
            return None;
        }
        let late = (self.now - e.due) as i64;
        let time = (e.time as i64 - late).max(0x32);
        Some((e.id, (e.time as f32 * e.speed) / time as f32, time as u32))
    }

    /// RemoveTopFireForgetAnimation (0x7f00b0).
    pub fn remove_top(&mut self) {
        if !self.queue.is_empty() {
            self.queue.remove(0);
        }
    }

    /// CSWCObject::SetLoopingAnimation: only a looping animation becomes the looping one.
    pub fn set_looping(&mut self, id: u16, t: &Table) {
        if t.looping(id, self.map) {
            self.looping = id;
        }
    }

    /// AbortFireForgetAnimation (0x7f0300): the time left is 0; unless `keep`, the looping
    /// animation is set again.
    pub fn abort_fire_forget<B: AnimBase>(&mut self, keep: bool, base: &mut B, t: &Table) {
        self.remaining = 0;
        if !keep {
            let looping = self.looping;
            self.set_animation(looping, false, base, t);
        }
    }

    /// CSWCObject::AnimationFireAndForget of the number shown.
    pub fn showing_fire_and_forget(&self, t: &Table) -> bool {
        t.fire_and_forget(self.kind, self.current, self.map)
    }

    /// CSWCObject::SetAnimation for these objects (see the module comment).
    /// `keep` is the third argument. Returns what the engine returns: 0 where the model has no such
    /// animation, else 1.
    pub fn set_animation<B: AnimBase>(&mut self, id: u16, keep: bool, base: &mut B, t: &Table) -> bool {
        // The in-game GUI's AnimatedCut with the object locked by a cutscene animation.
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
        if crate::client_anim::play_out_of_place(id) {
            self.out_of_place = true;
            base.out_of_place(true);
            flags = 2;
            self.cutscene_lock = true;
        }
        // The overlay loops are a creature's; the code still stops the one the looping number names.
        if matches!(self.looping, 0x272e | 0x27ab | 0x2736 | 0x27aa | 0x2737..=0x273a) {
            Animator::base_overlay(base, self.looping, false);
            if keep {
                self.looping = id;
                self.current = id;
                return true;
            }
        }
        let pause_ready = PAUSE;
        if t.looping(id, self.map) {
            if id != self.looping {
                let was = self.looping;
                if (id == 0 && was == 1) || (id == 1 && was == 0) {
                    self.set_looping(id, t);
                    return true;
                }
                self.queue.clear();
                let (mut first, next) = (pause_ready, pause_ready);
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
                // A door closing from the front or the back open state, and opening to either.
                if id == 0x2726 {
                    first = if self.current == 0x2742 { 0x150 } else { 0x151 };
                }
                if was == 0x2726 {
                    first = if id == 0x2742 { 0x14e } else { 0x14f };
                }
                // A placeable's on/off and open/close (not the 0x277a.. numbers).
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
                if first == pause_ready {
                    self.set_looping(id, t);
                } else if next == pause_ready {
                    self.set_looping(id, t);
                    self.add_fire_forget(first, base);
                }
            }
            let current = self.current;
            if !t.looping(current, self.map) && t.stationary(current, self.map) && self.remaining > 0 {
                return true;
            }
        }
        let mut start = 0.0f32;
        let length = base.length_ms(self.current);
        if length != 0.0 && self.current != id {
            let phase = base.time_ms(self.current) / length;
            start = (base.length_ms(id) * phase) / 1000.0;
        }
        self.current = id;
        base.play(id, if self.speed == 0.0 { 1.0 } else { self.speed }, flags, start);
        true
    }

    /// CSWCPlaceable::AddFireAndForgetAnimation and CSWCDoor's: the time it
    /// shows is the animation's length over the speed (a door with speed 0 the length; its speed
    /// is `abs`), cut to a whole number the way the engine stores it (all three set the x87's control
    /// word to 0xc00 round-toward-zero around the FISTP: `fist_chop`); the placeable divides by the
    /// speed as is and stores the quotient as an f32 first, the door does not (the
    /// FDIV's extended result goes straight to the FISTP). A trigger's is the length at speed 1.
    pub fn add_fire_forget<B: AnimBase>(&mut self, id: u16, base: &mut B) {
        let length = base.length_ms(id);
        let speed = self.speed;
        let time = match self.kind {
            Kind::Placeable => fist_chop(f64::from((length as f64 / speed as f64) as f32)),
            Kind::Door => {
                if speed == 0.0 {
                    fist_chop(f64::from(length))
                } else {
                    fist_chop(length as f64 / f64::from(speed.abs()))
                }
            }
            Kind::Trigger => fist_chop(f64::from(length)),
        };
        let speed = if self.kind == Kind::Trigger { 1.0 } else { speed };
        self.insert(id, time as u32, speed);
    }
}

pub fn fist_chop(x: f64) -> i64 {
    x as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(id: u16) -> u16 {
        id
    }

    struct Base {
        known: Vec<u16>,
        played: Vec<(u16, f32, u32, f32)>,
        len: f32,
    }
    impl AnimBase for Base {
        fn has(&self, id: u16) -> bool {
            self.known.contains(&id)
        }
        fn length_ms(&self, _id: u16) -> f32 {
            self.len
        }
        fn time_ms(&self, _id: u16) -> f32 {
            0.0
        }
        fn play(&mut self, id: u16, speed: f32, flags: u32, start: f32) {
            self.played.push((id, speed, flags, start));
        }
        fn overlay(&mut self, _id: u16, _speed: f32, _flags: u32) {}
    }

    /// A table with the rows of animations.2da that matter: 0x130.. placeables, 0x14e.. doors.
    fn table() -> Table {
        let mut t = TwoDA::new(["name", "looping", "fireforget", "stationary"].map(String::from).to_vec());
        for row in 0..0x200 {
            let (name, looping, ff) = match row {
                0x130 => ("default", 1, 0),
                0x133 => ("dead", 1, 0),
                0x134 => ("on", 1, 0),
                0x135 => ("off", 1, 0),
                0x136 => ("open", 1, 0),
                0x137 => ("close", 1, 0),
                0x138..=0x13b => ("trans", 0, 1),
                0x14d => ("closed", 1, 0),
                0x14b => ("opened1", 1, 0),
                0x14e..=0x151 => ("opening1", 0, 1),
                _ => ("****", 0, 0),
            };
            t.push_row(row.to_string(), vec![name.into(), looping.to_string(), ff.to_string(), "1".into()]);
        }
        Table::new(&t)
    }

    #[test]
    fn fire_and_forget_rows_and_cutscene_numbers() {
        let t = table();
        assert!(t.fire_and_forget(Kind::Placeable, 0x138, identity));
        assert!(!t.fire_and_forget(Kind::Placeable, 0x134, identity));
        // A placeable (type 9) takes the cutscene one-shots, a door does not.
        assert!(t.fire_and_forget(Kind::Placeable, 1000, identity));
        assert!(t.fire_and_forget(Kind::Placeable, 0x52f, identity));
        assert!(!t.fire_and_forget(Kind::Placeable, 0x468, identity));
        assert!(!t.fire_and_forget(Kind::Door, 1000, identity));
        assert!(!t.looping(0x578, identity));
    }

    #[test]
    fn a_door_closing_from_the_front_queues_closing1_and_opening_the_back_opening2() {
        let t = table();
        let mut base = Base { known: vec![0x2726, 0x2742, 0x2743], played: vec![], len: 1000.0 };
        let mut d = ObjectAnim::new(Kind::Door, 0x2726, identity);
        // Closed (looping 0x2726 via the first set) -> the front open loop 0x2742.
        d.looping = 0x2726;
        // The rows 0x2726/0x2742 are not in the stub table: make them loops by a custom map.
        fn map(id: u16) -> u16 {
            match id {
                0x2726 => 0x14d,
                0x2742 => 0x14b,
                0x2743 => 0x14b,
                _ => id,
            }
        }
        d.map = map;
        assert!(d.set_animation(0x2742, false, &mut base, &t));
        // 0x14e (opening1) queued once, the loop set, the looping animation is now 0x2742.
        assert_eq!(d.queue.len(), 1);
        assert_eq!(d.queue[0].id, 0x14e);
        assert_eq!(d.looping, 0x2742);
        // Then back to closed from the front: closing1 (0x150).
        d.queue.clear();
        d.current = 0x2742;
        assert!(d.set_animation(0x2726, false, &mut base, &t));
        assert_eq!(d.queue[0].id, 0x150);
        // From the back (shown 0x2743) it is closing2 (0x151).
        d.queue.clear();
        d.looping = 0x2743;
        d.current = 0x2743;
        d.looping = 0x2742;
        assert!(d.set_animation(0x2743, false, &mut base, &t));
    }

    #[test]
    fn a_placeable_opening_and_closing_queue_their_transitions() {
        let t = table();
        let mut base = Base { known: vec![0x275b, 0x275c, 0x2759, 0x275a], played: vec![], len: 800.0 };
        fn map(id: u16) -> u16 {
            match id {
                0x2759 => 0x134,
                0x275a => 0x135,
                0x275b => 0x136,
                0x275c => 0x137,
                _ => id,
            }
        }
        let mut p = ObjectAnim::new(Kind::Placeable, 0x275c, map);
        p.looping = 0x275c;
        assert!(p.set_animation(0x275b, false, &mut base, &t));
        // id 0x275b: close2open (0x138) is queued; then from open (was 0x275b) to closed: open2close (0x139).
        assert_eq!(p.queue[0].id, 0x138);
        assert_eq!(p.looping, 0x275b);
        p.queue.clear();
        assert!(p.set_animation(0x275c, false, &mut base, &t));
        assert_eq!(p.queue[0].id, 0x139);
        // Off: on2off (0x13a) queued when going to 0x275a, off2on (0x13b) leaving it; 0x2759 goes the other way.
        p.queue.clear();
        p.looping = 0x2759;
        assert!(p.set_animation(0x275a, false, &mut base, &t));
        assert_eq!(p.queue[0].id, 0x13a);
        p.queue.clear();
        assert!(p.set_animation(0x2759, false, &mut base, &t));
        assert_eq!(p.queue[0].id, 0x13b);
    }

    #[test]
    fn the_queue_is_eight_deep_and_the_top_is_cut_by_how_late_it_is() {
        let mut a = ObjectAnim::new(Kind::Placeable, 0x275c, identity);
        for i in 0..10 {
            a.now = 100;
            a.insert(0x138 + i % 4, 600, 1.0);
        }
        assert_eq!(a.queue.len(), 8);
        a.now = 100;
        assert_eq!(a.top(), Some((0x138, 1.0, 600)));
        // 580 ms late: 20 left is raised to the 50 ms floor and the speed with it.
        a.now = 680;
        let (id, speed, time) = a.top().unwrap();
        assert_eq!((id, time), (0x138, 50));
        assert_eq!(speed, 600.0 / 50.0);
        // Not due yet (stamped in the future): none.
        a.queue[0].due = 5000;
        assert_eq!(a.top(), None);
    }

    #[test]
    fn the_time_a_fire_and_forget_shows_is_the_length_over_the_speed_cut_toward_zero() {
        let mut base = Base { known: vec![], played: vec![], len: 1000.0 };
        let mut p = ObjectAnim::new(Kind::Placeable, 0x275c, identity);
        p.speed = 3.0;
        p.add_fire_forget(0x138, &mut base);
        assert_eq!(p.queue[0].time, 333);
        let mut d = ObjectAnim::new(Kind::Door, 0x2726, identity);
        d.speed = -3.0;
        base.len = 2500.0;
        d.add_fire_forget(0x14e, &mut base);
        // The door divides by |speed| and keeps the sign in the queue.
        assert_eq!(d.queue[0].time, 833);
        assert_eq!(d.queue[0].speed, -3.0);
        // A speed of 0 plays the length as is.
        d.speed = 0.0;
        d.add_fire_forget(0x14e, &mut base);
        assert_eq!(d.queue[1].time, 2500);
        // the engine sets the control word's rounding to toward zero before the FISTP: 2000 / 3 is 666, not 667.
        assert_eq!(fist_chop(2.5), 2);
        assert_eq!(fist_chop(3.5), 3);
        assert_eq!(fist_chop(666.67), 666);
        assert_eq!(fist_chop(-1.5), -1);
        base.len = 2000.0;
        p.speed = 3.0;
        p.queue.clear();
        p.add_fire_forget(0x138, &mut base);
        assert_eq!(p.queue[0].time, 666);
        d.speed = 3.0;
        d.add_fire_forget(0x14e, &mut base);
        assert_eq!(d.queue[2].time, 666);
        base.len = 2000.0;
        let mut t = ObjectAnim::new(Kind::Trigger, 0, identity);
        t.speed = 7.0;
        base.len = 300.9;
        t.add_fire_forget(0x15c, &mut base);
        assert_eq!((t.queue[0].time, t.queue[0].speed), (300, 1.0));
    }

    #[test]
    fn the_dead_air_of_a_locked_cutscene_object_takes_no_animation() {
        let t = table();
        let mut base = Base { known: vec![0x134], played: vec![], len: 100.0 };
        let mut p = ObjectAnim::new(Kind::Placeable, 0x275c, identity);
        p.dialog_gui = true;
        p.cutscene_lock = true;
        assert!(!p.set_animation(0x134, false, &mut base, &t));
        assert!(base.played.is_empty());
        // Without the animation in the model: not taken either.
        p.dialog_gui = false;
        assert!(!p.set_animation(0x999, false, &mut base, &t));
    }
}
