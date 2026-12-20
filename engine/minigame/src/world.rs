//! What CClientExoApp holds for the minigame: the minigame object array (CSWMiniGameObjectArray
//! GetMGOArray), the minigame (CSWMiniGame, GetMiniGame), and here also the gun banks and the
//! behaviours the engine allocates on its heap (by index), and globals.

use crate::behavior::Behavior;
use crate::game::{Globals, MiniGame};
use crate::gunbank::GunBank;
use crate::objects::{Follower, ObjectBase, Player, ResRef, NO_RESREF};
use crate::Gob;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Obstacle {
    pub base: ObjectBase,
    pub model: Gob,
    pub scripts: [ResRef; 5],
}

/// One object in the array: a CSWMiniGameObject of one of its three classes.
#[derive(Clone, Debug, PartialEq)]
pub enum Object {
    Player(Box<Player>),
    Enemy(Box<Follower>),
    Obstacle(Box<Obstacle>),
}

/// casts (its third argument): the object as it is, or through one of its virtual
/// `As` functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cast {
    /// 0: any object.
    Any,
    /// 1: dispatch table, a player.
    Player,
    /// 2: dispatch table, an enemy.
    Enemy,
    /// 3: dispatch table, an obstacle.
    Obstacle,
    /// 4: dispatch table, a track follower (a player or an enemy).
    Follower,
    /// 5: an enemy whose trigger byte is set.
    Trigger,
}

impl Object {
    pub fn base(&self) -> &ObjectBase {
        match self {
            Object::Player(p) => &p.follower.base,
            Object::Enemy(f) => &f.base,
            Object::Obstacle(o) => &o.base,
        }
    }

    pub fn base_mut(&mut self) -> &mut ObjectBase {
        match self {
            Object::Player(p) => &mut p.follower.base,
            Object::Enemy(f) => &mut f.base,
            Object::Obstacle(o) => &mut o.base,
        }
    }

    /// dispatch table (CSWTrackFollower's self_return, the obstacle's return_zero).
    pub fn follower(&self) -> Option<&Follower> {
        match self {
            Object::Player(p) => Some(&p.follower),
            Object::Enemy(f) => Some(f),
            Object::Obstacle(_) => None,
        }
    }

    pub fn follower_mut(&mut self) -> Option<&mut Follower> {
        match self {
            Object::Player(p) => Some(&mut p.follower),
            Object::Enemy(f) => Some(f),
            Object::Obstacle(_) => None,
        }
    }

    /// dispatch table.
    pub fn player(&self) -> Option<&Player> {
        match self {
            Object::Player(p) => Some(p),
            _ => None,
        }
    }

    pub fn player_mut(&mut self) -> Option<&mut Player> {
        match self {
            Object::Player(p) => Some(p),
            _ => None,
        }
    }

    /// dispatch table.
    pub fn obstacle(&self) -> Option<&Obstacle> {
        match self {
            Object::Obstacle(o) => Some(o),
            _ => None,
        }
    }

    /// Whether the cast answers.
    pub fn is(&self, cast: Cast) -> bool {
        match cast {
            Cast::Any => true,
            Cast::Player => matches!(self, Object::Player(_)),
            Cast::Enemy => matches!(self, Object::Enemy(_)),
            Cast::Obstacle => matches!(self, Object::Obstacle(_)),
            Cast::Follower => !matches!(self, Object::Obstacle(_)),
            Cast::Trigger => matches!(self, Object::Enemy(f) if f.trigger),
        }
    }

    /// dispatch table, the target kind a bullet's type is matched against: a player's 1
    /// (return_true), an enemy's 2.
    pub fn target_kind(&self) -> u32 {
        match self {
            Object::Player(_) => 1,
            Object::Enemy(_) => 2,
            Object::Obstacle(_) => 0,
        }
    }

    /// dispatch table, GetScriptName (CSWTrackFollower's : 0..12; CSWMGObstacle's :
    /// 0..4): the name, or an empty CResRef outside the range.
    pub fn script_name(&self, i: i32) -> ResRef {
        match self {
            Object::Obstacle(o) => {
                if (0..5).contains(&i) {
                    o.scripts[i as usize]
                } else {
                    NO_RESREF
                }
            }
            _ => {
                let f = self.follower().unwrap();
                if (0..13).contains(&i) { f.scripts[i as usize] } else { NO_RESREF }
            }
        }
    }

    pub fn set_script_name(&mut self, i: i32, name: ResRef) {
        match self {
            Object::Obstacle(o) => {
                if (0..5).contains(&i) {
                    o.scripts[i as usize] = name;
                }
            }
            _ => {
                let f = self.follower_mut().unwrap();
                if (0..13).contains(&i) {
                    f.scripts[i as usize] = name;
                }
            }
        }
    }

    /// dispatch table +4, GetName (CSWTrackFollower::GetName : the track model's name, dispatch table
    /// CSWMGObstacle::GetName : the model's): "" without one.
    pub fn name<H: crate::Host + ?Sized>(&self, host: &mut H) -> String {
        let gob = match self {
            Object::Obstacle(o) => o.model,
            _ => self.follower().unwrap().track,
        };
        if gob == 0 { String::new() } else { host.object_name(gob) }
    }
}

/// CSWMiniGameObjectArray: the next index to try (+0) and 255 slots (+4).
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectArray {
    pub next: i32,
    pub slots: Vec<Option<Object>>,
}

/// The array's slots.
pub const SLOTS: usize = 0xff;
/// The id that means none (findNextEmptyIndex's answer for a full array, the "last" fields' reset).
pub const NONE: u32 = 0xff;

impl Default for ObjectArray {
    /// : every slot empty, the next index 0.
    fn default() -> ObjectArray {
        ObjectArray { next: 0, slots: vec![None; SLOTS] }
    }
}

impl ObjectArray {
    pub fn get(&self, index: u32, cast: Cast) -> Option<&Object> {
        if index > 0xfe {
            return None;
        }
        self.slots[index as usize].as_ref().filter(|o| o.is(cast))
    }

    pub fn get_mut(&mut self, index: u32, cast: Cast) -> Option<&mut Object> {
        if index > 0xfe {
            return None;
        }
        self.slots[index as usize].as_mut().filter(|o| o.is(cast))
    }

    /// The follower at an index (cast 4).
    pub fn follower(&self, index: u32) -> Option<&Follower> {
        self.get(index, Cast::Follower).and_then(Object::follower)
    }

    pub fn follower_mut(&mut self, index: u32) -> Option<&mut Follower> {
        self.get_mut(index, Cast::Follower).and_then(Object::follower_mut)
    }

    pub fn player_mut(&mut self, index: u32) -> Option<&mut Player> {
        self.get_mut(index, Cast::Player).and_then(Object::player_mut)
    }

    /// CSWMiniGameObjectArray::findNextEmptyIndex: from the next index on, wrapping
    /// at 0xff, the first empty slot (the next index left on it); 0xff when all are taken.
    pub fn find_next_empty(&mut self) -> u32 {
        let start = self.next;
        loop {
            if self.slots[self.next as usize].is_none() {
                return self.next as u32;
            }
            self.next += 1;
            if self.next == 0xff {
                self.next = 0;
            }
            if self.next == start {
                return NONE;
            }
        }
    }

    /// CSWMiniGameObjectArray::GetMiniGameObjectByName: the first
    /// object whose GetName matches the name, ignoring case (_stricmp).
    pub fn by_name<H: crate::Host + ?Sized>(&self, host: &mut H, name: &str) -> Option<u32> {
        for i in 0..SLOTS {
            if let Some(o) = &self.slots[i]
                && o.name(host).eq_ignore_ascii_case(name) {
                    return Some(i as u32);
                }
        }
        None
    }

    /// CSWMiniGameObject::CSWMiniGameObject's registration: the object takes the next
    /// empty slot, its id. (the engine writes past its array for a full one; here the object isn't
    /// kept.)
    pub fn add(&mut self, mut object: Object) -> u32 {
        let id = self.find_next_empty();
        object.base_mut().id = id;
        if (id as usize) < SLOTS {
            self.slots[id as usize] = Some(object);
        }
        id
    }

    /// CSWMiniGameObject::~CSWMiniGameObject: the slot emptied.
    pub fn remove(&mut self, id: u32) -> Option<Object> {
        if (id as usize) < SLOTS { self.slots[id as usize].take() } else { None }
    }
}

/// CSWMiniGameObject's constructor's fields: the kind, no "last" objects (0xff), the rest empty.
pub fn new_base(kind: u32) -> ObjectBase {
    ObjectBase { kind, last_shooter: NONE, last_follower: NONE, ..ObjectBase::default() }
}

/// What the client app holds for the minigame.
#[derive(Clone, Debug, Default)]
pub struct World {
    pub objects: ObjectArray,
    pub game: MiniGame,
    /// The gun banks (CSWMGGunBank and CSWMGTargettingGunBank, by index; None once deleted).
    pub banks: Vec<Option<GunBank>>,
    /// The behaviours set on Gobs (by index; None once deleted).
    pub behaviors: Vec<Option<Behavior>>,
    /// Which Gob carries which of those behaviours (Gob::SetBehavior, recorded).
    pub behavior_gobs: Vec<(Gob, usize)>,
    pub globals: Globals,
}

impl World {
    /// A new gun bank's index.
    pub fn add_bank(&mut self, bank: GunBank) -> usize {
        self.banks.push(Some(bank));
        self.banks.len() - 1
    }

    /// A new behaviour's index.
    pub fn add_behavior(&mut self, behavior: Behavior) -> usize {
        self.behaviors.push(Some(behavior));
        self.behaviors.len() - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enemy() -> Object {
        Object::Enemy(Box::new(Follower { base: new_base(crate::objects::kind::ENEMY), ..Follower::default() }))
    }

    #[test]
    fn the_array_hands_out_slots_from_its_next_index_and_wraps() {
        let mut a = ObjectArray::default();
        assert_eq!(a.add(enemy()), 0);
        assert_eq!(a.add(enemy()), 1);
        a.remove(0);
        // The next index stays on the last one handed out: slot 1 is taken, so 2.
        assert_eq!(a.add(enemy()), 2);
        a.next = 0xfe;
        assert_eq!(a.add(enemy()), 0xfe);
        // From 0xfe: taken, 0xff wraps to 0, which is free again.
        assert_eq!(a.add(enemy()), 0);
        // Taken now: 0, 1, 2 and 0xfe; the other 0xfb slots fill up, then nothing is free.
        for _ in 0..0xfb {
            assert_ne!(a.add(enemy()), NONE);
        }
        assert_eq!(a.find_next_empty(), NONE);
    }

    #[test]
    fn the_casts() {
        let mut a = ObjectArray::default();
        let e = a.add(enemy());
        assert!(a.get(e, Cast::Follower).is_some());
        assert!(a.get(e, Cast::Enemy).is_some());
        assert!(a.get(e, Cast::Player).is_none());
        assert!(a.get(e, Cast::Trigger).is_none());
        a.follower_mut(e).unwrap().trigger = true;
        assert!(a.get(e, Cast::Trigger).is_some());
        assert!(a.get(0xff, Cast::Any).is_none());
        assert!(a.get(5, Cast::Any).is_none());
    }

    #[test]
    fn script_names_stay_in_their_ranges() {
        let mut o = enemy();
        o.set_script_name(12, crate::objects::resref("x"));
        o.set_script_name(13, crate::objects::resref("y"));
        assert_eq!(o.script_name(12), crate::objects::resref("x"));
        assert_eq!(o.script_name(13), NO_RESREF);
        let mut ob = Object::Obstacle(Box::default());
        ob.set_script_name(5, crate::objects::resref("z"));
        assert_eq!(ob.script_name(4), NO_RESREF);
    }
}
