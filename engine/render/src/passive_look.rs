use glam::Vec3;

use tsl_actions::passive::{self, PassiveWorld};

use crate::pick::{INVALID, PickKind, PickObject};

/// LookAt for the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// No LookAt call (the target kept as it was).
    Keep,
    /// LookAt(target, 10).
    At(u32),
    /// LookAt(0x7f000000, 10): the look cleared.
    Clear,
}

/// What a frame of DoPassiveSelection did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The target after the frame, and the look.
    Done { target: u32, look: Look },
    /// A hostile object is in : the hostile branches aren't modelled; nothing changed.
    Hostile,
}

/// The client's passive selection state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passive {
    /// bit 0: look at the target once it is seen (SetLastTarget `look` with a
    /// changed target); cleared at the end of every DoPassiveSelection.
    pub look_bit: bool,
    /// : how long the kept target has been out of sight.
    pub unseen: f32,
}

impl Default for Passive {
    fn default() -> Passive {
        Passive { look_bit: false, unseen: 0.0 }
    }
}

/// The id the player has in [`PassiveArea`]'s walk (no object of the area has it).
pub const PLAYER: u32 = 0x7f00_0001;

pub struct PassiveArea<'a> {
    at: Vec3,
    o: Vec3,
    list: Vec<u32>,
    objects: &'a [PickObject],
}

impl<'a> PassiveArea<'a> {
    pub fn new(at: Vec3, o: Vec3, objects: &'a [PickObject]) -> PassiveArea<'a> {
        let k = objects.iter().position(|c| c.position.x >= at.x).unwrap_or(objects.len());
        let mut list: Vec<u32> = objects.iter().map(|c| c.id).collect();
        list.insert(k, PLAYER);
        PassiveArea { at, o, list, objects }
    }

    fn kind(&self, id: u32) -> Option<&PickKind> {
        self.objects.iter().find(|c| c.id == id).map(|c| &c.kind)
    }
}

impl PassiveWorld for PassiveArea<'_> {
    fn id(&mut self) -> u32 {
        PLAYER
    }
    fn position(&mut self) -> [f32; 3] {
        self.at.to_array()
    }
    fn orientation(&mut self) -> [f32; 3] {
        self.o.to_array()
    }
    fn faction(&mut self) -> u32 {
        0
    }
    fn area_count(&mut self) -> i32 {
        self.list.len() as i32
    }
    fn area_id_at(&mut self, index: i32) -> u32 {
        self.list[index as usize]
    }
    fn object_type(&mut self, id: u32) -> Option<u8> {
        self.kind(id).map(|k| match k {
            PickKind::Creature { .. } => passive::kind::CREATURE,
            PickKind::Trigger { .. } => passive::kind::TRIGGER,
            PickKind::Placeable { .. } => passive::kind::PLACEABLE,
            PickKind::Door { .. } => passive::kind::DOOR,
            // An item (6): jump table takes no such type.
            PickKind::Item => 6,
        })
    }
    fn object_position(&mut self, id: u32) -> [f32; 3] {
        self.objects.iter().find(|c| c.id == id).map_or([0.0; 3], |c| c.position.to_array())
    }
    fn creature_dead(&mut self, id: u32) -> bool {
        matches!(self.kind(id), Some(PickKind::Creature { dead: true, .. }))
    }
    fn creature_party(&mut self, _id: u32) -> u32 {
        // PickKind's `dead` already counts a creature under 1 hit point.
        0
    }
    fn creature_hit_points(&mut self, _id: u32) -> i16 {
        1
    }
    fn visible_flags(&mut self, id: u32) -> Option<u8> {
        Some(matches!(self.kind(id), Some(PickKind::Creature { seen: true, .. })) as u8)
    }
    fn spot(&mut self, _id: u32) -> bool {
        false
    }
    fn ai_state_reputation(&mut self, id: u32) -> u8 {
        if matches!(self.kind(id), Some(PickKind::Creature { hostile: true, .. })) { 2 } else { 0 }
    }
    fn trigger(&mut self, id: u32) -> Option<(u32, u32)> {
        match self.kind(id) {
            Some(PickKind::Trigger { trap, .. }) => Some((*trap as u32, 0)),
            _ => None,
        }
    }
    fn trigger_detected(&mut self, _id: u32, _observer: u32) -> i32 {
        // `trap` already says the trigger shows to the player.
        1
    }
    fn placeable(&mut self, id: u32) -> Option<(u32, u32)> {
        match self.kind(id) {
            Some(PickKind::Placeable { useable, hostile, .. }) => Some((*useable as u32, *hostile as u32)),
            _ => None,
        }
    }
    fn door(&mut self, id: u32) -> Option<(u8, u32)> {
        match self.kind(id) {
            Some(PickKind::Door { is_static, open, .. }) => Some((*is_static as u8, *open as u32)),
            _ => None,
        }
    }
    fn reputation(&mut self, id: u32, _toward: u32) -> i32 {
        match self.kind(id) {
            Some(PickKind::Placeable { disliked: true, .. }) => 0,
            _ => 50,
        }
    }
}

/// about a creature at `at` with orientation `o` (as the server
/// holds it): (its third list, the candidates ahead nearest first; its fourth, all of them by the
/// angle from the facing).
pub fn lists(at: Vec3, o: Vec3, objects: &[PickObject]) -> (Vec<u32>, Vec<u32>) {
    let mut area = PassiveArea::new(at, o, objects);
    let (mut front, mut around) = (Vec::new(), Vec::new());
    passive::passive_lists(&mut area, 30.0, 10.0, &mut front, &mut around);
    (front, around)
}

/// third list: the candidates ahead of a creature at `at` with orientation `o`
/// nearest first.
pub fn front(at: Vec3, o: Vec3, objects: &[PickObject]) -> Vec<u32> {
    lists(at, o, objects).0
}

impl Passive {
    /// One frame of DoPassiveSelection: `target` the client's, `in_range` (pick.rs
    /// `in_range`), `front` the third list, `hostile` whether an id is a hostile creature or
    /// placeable, `seen`
    /// (the line of sight from the player), `dt` the frame's time.
    pub fn step(&mut self, dt: f32, target: u32, in_range: &[u32], front: &[u32], hostile: &dyn Fn(u32) -> bool, seen: &mut dyn FnMut(u32) -> bool) -> Step {
        if in_range.iter().any(|&id| hostile(id)) {
            return Step::Hostile;
        }
        let look_bit = self.look_bit;
        self.look_bit = false;
        let mut out = None;
        if target != INVALID && in_range.contains(&target) {
            if seen(target) {
                self.unseen = 0.0;
                out = Some(Step::Done { target, look: if look_bit { Look::At(target) } else { Look::Keep } });
            } else {
                self.unseen += dt;
                if 1.0 <= self.unseen {
                    self.unseen = 0.0;
                } else {
                    out = Some(Step::Done { target, look: Look::Keep });
                }
            }
        }
        if let Some(step) = out {
            return step;
        }
        // The front list's first in sight.
        for &id in front {
            if seen(id) {
                return Step::Done { target: id, look: Look::At(id) };
            }
        }
        Step::Done { target: INVALID, look: Look::Clear }
    }

    /// SetLastTarget: bit 0 becomes `look` when the target changes, else 0.
    pub fn set_last_target(&mut self, old: u32, new: u32, look: bool) {
        self.look_bit = old != new && look;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creature(id: u32, at: Vec3, hostile: bool) -> PickObject {
        PickObject { id, kind: PickKind::Creature { dead: false, corpse: false, hostile, confused: false, seen: true }, position: at }
    }

    /// cone: ahead within 10 m, nearest first; behind, beside (outside the cone
    /// from 4 m back) or too far are left out; an unseen or dead creature is no candidate.
    #[test]
    fn the_front_list_is_the_cone_ahead_nearest_first() {
        let at = Vec3::new(10.0, 20.0, 0.0);
        let o = Vec3::new(0.0, 1.0, 0.0);
        let objects = vec![
            creature(1, at + Vec3::new(0.0, 6.0, 0.0), false),
            creature(2, at + Vec3::new(0.5, 2.0, 0.0), false),
            // Behind.
            creature(3, at + Vec3::new(0.0, -2.0, 0.0), false),
            // Ahead but wide: from 4 m back, (3, 5) normalized is (0.514, 0.857) <= 0.866.
            creature(4, at + Vec3::new(3.0, 1.0, 0.0), false),
            // Just inside: (2, 5) is (0.371, 0.928).
            creature(5, at + Vec3::new(2.0, 1.0, 0.0), false),
            // Past 10 m.
            creature(6, at + Vec3::new(0.0, 10.5, 0.0), false),
            PickObject { id: 7, kind: PickKind::Creature { dead: true, corpse: true, hostile: false, confused: false, seen: true }, position: at + Vec3::Y },
        ];
        assert_eq!(front(at, o, &objects), vec![2, 5, 1]);
        // A hostile creature is in range to 30 m.
        assert_eq!(front(at, o, &[creature(8, at + Vec3::new(0.0, 25.0, 0.0), true)]), vec![8]);
        // Equal distances: the one the walk meets first goes first. The walk starts at the
        // player, put before the first object at or past its x, and steps outward, the lower
        // side first: here the player is first, so 9 and then 10.
        assert_eq!(front(at, o, &[creature(9, at + Vec3::new(1.0, 3.0, 0.0), false), creature(10, at + Vec3::new(-1.0, 3.0, 0.0), false)]), vec![9, 10]);
        // The area's list sorted by x (as tsl-sim keeps it): 10 (x 9), the player (x 10), 9 (x
        // 11): the lower side's 10 is met first.
        assert_eq!(front(at, o, &[creature(10, at + Vec3::new(-1.0, 3.0, 0.0), false), creature(9, at + Vec3::new(1.0, 3.0, 0.0), false)]), vec![10, 9]);
    }

    /// DoPassiveSelection's non-hostile frame: the target kept while seen (no LookAt unless bit 0
    /// was set), kept 1 s out of sight, then the front list's first seen becomes the target and is
    /// looked at; nothing in front clears the target and the look.
    #[test]
    fn the_passive_target_and_the_look() {
        let none = |_: u32| false;
        let mut p = Passive::default();
        // No target: the nearest ahead in sight.
        let step = p.step(0.033, INVALID, &[1, 2, 3], &[2, 1], &none, &mut |id| id != 2);
        assert_eq!(step, Step::Done { target: 1, look: Look::At(1) });
        // Kept: no LookAt.
        assert_eq!(p.step(0.033, 1, &[1, 2, 3], &[2, 1], &none, &mut |_| true), Step::Done { target: 1, look: Look::Keep });
        // A click on 3 (SetLastTarget(3, 0)): kept, not looked at.
        p.set_last_target(1, 3, false);
        assert_eq!(p.step(0.033, 3, &[1, 2, 3], &[2, 1], &none, &mut |_| true), Step::Done { target: 3, look: Look::Keep });
        // The server's attack on a new target (SetLastTarget(2, 1)): looked at once seen.
        p.set_last_target(3, 2, true);
        assert_eq!(p.step(0.033, 2, &[1, 2, 3], &[], &none, &mut |_| true), Step::Done { target: 2, look: Look::At(2) });
        assert!(!p.look_bit, "bit 0 is cleared at the end of every frame");
        // Out of sight: kept for a second, then the front list again.
        let mut frames = 0;
        loop {
            match p.step(0.25, 2, &[1, 2, 3], &[1], &none, &mut |id| id != 2) {
                Step::Done { target: 2, look: Look::Keep } => frames += 1,
                Step::Done { target: 1, look: Look::At(1) } => break,
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(frames, 3, "0.25, 0.5 and 0.75 s kept; at 1.0 s the target is let go");
        // Out and nothing ahead: no target, the look cleared.
        assert_eq!(p.step(0.033, 1, &[3], &[], &none, &mut |_| true), Step::Done { target: INVALID, look: Look::Clear });
        // A hostile creature in : not modelled.
        assert_eq!(p.step(0.033, INVALID, &[3, 4], &[3], &|id| id == 4, &mut |_| true), Step::Hostile);
    }
}
