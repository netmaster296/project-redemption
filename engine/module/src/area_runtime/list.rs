//! - Increment/DecrementPlayersInArea: the first player in
//! raises the AI level priority, the last out lowers it.
//! - (no arguments): every listed object's deleting destructor, last first; the
//! count 0.

use super::{SCRIPT_EVENT, at, kind};

/// What CGameObjectArray::GetGameObject finds for an id, as these functions read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// +4: the object's own id.
    pub id: u32,
    /// +8: its type.
    pub kind: u8,
    /// : its position (float bits; the list is sorted by x, [0]).
    pub position: [u32; 3],
    /// : its AI level.
    pub ai_level: u32,
}

/// The virtual casts these functions make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cast {
    /// AsSWSDoor,.
    Door,
    /// AsSWSCreature,.
    Creature,
    /// AsSWSTrigger,.
    Trigger,
    /// AsSWSPlaceable,.
    Placeable,
    /// AsAreaOfEffectObject,.
    AreaOfEffect,
}

impl Cast {
    /// The dispatch table slot's offset.
    pub fn slot(self) -> usize {
        match self {
            Cast::Door => 0x18,
            Cast::Creature => 0x30,
            Cast::Trigger => 0x40,
            Cast::Placeable => 0x48,
            Cast::AreaOfEffect => 0x50,
        }
    }
}

/// An event these functions post: a CScriptEvent of `script_event` (with integer 0 when set)
/// through AddEventDeltaTime(0, 0, caller, target, 10, event).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub script_event: u16,
    pub integer: Option<u32>,
    pub caller: u32,
    pub target: u32,
    /// Always `SCRIPT_EVENT` (10).
    pub kind: u32,
}

/// The area's list and the server's objects, as the list functions use them.
pub trait Objects {
    /// A DWORD of the area's (`at::*`).
    fn field(&self, at: usize) -> u32;
    fn set_field(&mut self, at: usize, value: u32);
    /// The list's count and its entry `i`.
    fn count(&self) -> i32 {
        self.field(at::OBJECT_COUNT) as i32
    }
    fn id_at(&self, i: i32) -> u32;
    /// The entry `i` written.
    fn set_id_at(&mut self, i: i32, id: u32);
    /// CExoArrayList::Count(id): how many entries are `id`.
    fn count_of(&self, id: u32) -> i32 {
        (0..self.count()).filter(|&i| self.id_at(i) == id).count() as i32
    }
    /// CExoArrayList<int>::remove(id): the first entry that is `id`, out.
    fn remove_first(&mut self, id: u32);
    /// CExoArrayList<pointer>::Insert(id, at).
    fn insert(&mut self, id: u32, at: i32);
    /// (CExoArrayList::Add).
    fn push(&mut self, id: u32);
    /// CGameObjectArray::GetGameObject(id): None when it doesn't answer OK (the byte at
    /// ) or the object is null.
    fn object(&self, id: u32) -> Option<Found>;
    /// The object's virtual cast answering (not null).
    fn cast(&self, id: u32, cast: Cast) -> bool;
    /// CSWSObject::GetDead.
    fn get_dead(&self, id: u32) -> bool;
    /// CServerExoApp::GetClientObjectByObjectId(id) answering an object: a player's.
    fn client_object(&self, id: u32) -> bool;
    /// CServerExoApp::GetLoadFromSaveGame.
    fn load_from_save_game(&self) -> u32;
    /// operator new(0x34), CScriptEvent, its type (and SetInteger(0, ..)), AddEventDeltaTime.
    fn post_event(&mut self, event: Event);
    /// CServerAIMaster::SetAILevel(object, level).
    fn set_ai_level(&mut self, id: u32, level: u32);
    /// The door cast's OnHeartbeat script: strlen of its text, 0 for none.
    fn door_heartbeat_len(&self, id: u32) -> i32;
    fn door_static(&self, id: u32) -> u32;
    fn placeable_static(&self, id: u32) -> u32;
    /// The object's deleting destructor.
    fn delete_object(&mut self, id: u32);
}

pub fn remove_first(list: &mut Vec<u32>, id: u32) {
    if let Some(i) = list.iter().position(|&x| x == id) {
        list.remove(i);
    }
}

#[allow(clippy::neg_cmp_op_on_partial_ord)]
fn past(x: u32, at: u32) -> bool {
    !(f32::from_bits(x) <= f32::from_bits(at))
}

/// CSWSArea::GetFirstObjectIndiceByX: the index of the first object at or past `x` (bits);
/// None (0) when every object's is before it, or when an id has no object.
pub fn first_object_indice_by_x<H: Objects + ?Sized>(h: &H, x: u32) -> Option<i32> {
    let count = h.count();
    let (mut low, mut high) = (0i32, count.wrapping_sub(1));
    while low < high || low == count.wrapping_sub(1) {
        let middle = low.wrapping_add(high) >> 1;
        let at = h.object(h.id_at(middle))?.position[0];
        if past(x, at) {
            low = middle.wrapping_add(1);
        } else {
            let last = middle == high;
            high = middle;
            if last {
                return Some(middle);
            }
        }
    }
    (low == high).then_some(low)
}

/// CSWSArea::AddObjectToArea(id, run_scripts).
pub fn add_object_to_area<H: Objects + ?Sized>(h: &mut H, id: u32, run_scripts: u32) -> u32 {
    let Some(found) = h.object(id) else { return 0 };
    if h.count_of(id) != 0 {
        remove_object_from_area(h, id);
    }
    match first_object_indice_by_x(h, found.position[0]) {
        Some(at) => h.insert(id, at),
        None => h.push(id),
    }
    if h.object(id).is_some() && h.cast(id, Cast::Creature) {
        if h.client_object(id) {
            increment_players_in_area(h);
        }
        if run_scripts == 1 {
            let integer = h.load_from_save_game();
            let target = h.field(at::ID);
            h.post_event(Event { script_event: 0xc, integer: Some(integer), caller: id, target, kind: SCRIPT_EVENT });
        }
    }
    1
}

/// CSWSArea::RemoveObjectFromArea(id).
pub fn remove_object_from_area<H: Objects + ?Sized>(h: &mut H, id: u32) -> u32 {
    let was_listed = h.count_of(id) != 0;
    if was_listed {
        h.remove_first(id);
    }
    let Some(found) = h.object(id) else { return 1 };
    let dead = found.kind > kind::LAST_NON_OBJECT && h.get_dead(id);
    if !h.cast(id, Cast::Creature) {
        return 1;
    }
    if was_listed && h.client_object(id) {
        decrement_players_in_area(h);
    }
    if dead {
        return 1;
    }
    let target = h.field(at::ID);
    h.post_event(Event { script_event: 0xd, integer: None, caller: id, target, kind: SCRIPT_EVENT });
    1
}

/// : the object moved
/// along the list, swapping it with each neighbour it has passed. At the list's end, or at or
/// before its next one (`test ah, 0x41; jp`: ordered and not past it), it moves towards the
/// front while the one before is past it (`test ah, 5; jp`) - but only when the one before has
/// no object or isn't at or before it to start with (`test ah, 1; jne`: past it, or
/// unordered); otherwise (past the next one, unordered, or the next one has no object) towards
/// the end while the next one is before it (`test ah, 0x41; jne`). A neighbour with no object
/// stops a move. Each swap writes the farther slot first. 1.
///
/// The index comes from CExoArrayList<int>::indexOf: -1 for an object not in the list, where
/// the game reads (and may swap into) the slots before the list's start: refused.
pub fn reorder<H: Objects + ?Sized>(h: &mut H, id: u32, x: u32) -> Result<u32, super::Unknown> {
    let Some(mut index) = (0..h.count()).find(|&i| h.id_at(i) == id) else {
        return Err(super::Unknown("on an object not in the list reads before the list"));
    };
    let count = h.count();
    let xf = f32::from_bits(x);
    let x_of = |h: &H, i: i32| h.object(h.id_at(i)).map(|o| f32::from_bits(o.position[0]));
    let before_next = index.wrapping_add(1) == count || x_of(h, index.wrapping_add(1)).is_some_and(|next| (xf < next) != (xf == next));
    if before_next {
        #[allow(clippy::neg_cmp_op_on_partial_ord)]
        let starts = index != 0 && x_of(h, index.wrapping_sub(1)).is_none_or(|previous| !(xf >= previous));
        if starts {
            while index != 0 && x_of(h, index.wrapping_sub(1)).is_some_and(|previous| xf < previous) {
                let (a, b) = (h.id_at(index.wrapping_sub(1)), h.id_at(index));
                h.set_id_at(index.wrapping_sub(1), b);
                h.set_id_at(index, a);
                index = index.wrapping_sub(1);
            }
        }
    } else {
        while index.wrapping_add(1) != count && x_of(h, index.wrapping_add(1)).is_some_and(|next| next < xf) {
            let (a, b) = (h.id_at(index.wrapping_add(1)), h.id_at(index));
            h.set_id_at(index.wrapping_add(1), b);
            h.set_id_at(index, a);
            index = index.wrapping_add(1);
        }
    }
    Ok(1)
}

/// CSWSArea::GetFirstObjectInArea: the iterator at 0; the first id when there is one.
pub fn get_first_object_in_area<H: Objects + ?Sized>(h: &mut H) -> Option<u32> {
    h.set_field(at::OBJECT_AT, 0);
    (h.count() != 0).then(|| h.id_at(h.field(at::OBJECT_AT) as i32))
}

/// CSWSArea::GetNextObjectInArea: the iterator on one; the id there while it is in the list.
pub fn get_next_object_in_area<H: Objects + ?Sized>(h: &mut H) -> Option<u32> {
    let next = (h.field(at::OBJECT_AT) as i32).wrapping_add(1);
    h.set_field(at::OBJECT_AT, next as u32);
    (next < h.count()).then(|| h.id_at(next))
}

/// CSWSArea::IncrementPlayersInArea.
pub fn increment_players_in_area<H: Objects + ?Sized>(h: &mut H) {
    if h.field(at::PLAYERS) == 0 {
        increase_ai_level_priority(h);
    }
    let players = h.field(at::PLAYERS).wrapping_add(1);
    h.set_field(at::PLAYERS, players);
}

/// CSWSArea::DecrementPlayersInArea.
pub fn decrement_players_in_area<H: Objects + ?Sized>(h: &mut H) {
    let current = h.field(at::PLAYERS);
    if current == 0 {
        return;
    }
    let players = current - 1;
    h.set_field(at::PLAYERS, players);
    if players == 0 {
        decrease_ai_level_priority(h);
    }
}

/// The objects the AI level functions walk: the list's ids that GetGameObject finds and that
/// are CSWSObjects (a type above 4), in the list's order, with what each holds.
fn listed_objects<H: Objects + ?Sized>(h: &H, i: i32) -> Option<(u32, Found)> {
    let id = h.id_at(i);
    let found = h.object(id)?;
    (found.kind > kind::LAST_NON_OBJECT).then_some((id, found))
}

/// CSWSArea::IncreaseAILevelPriority.
pub fn increase_ai_level_priority<H: Objects + ?Sized>(h: &mut H) {
    if h.count() == 0 {
        return;
    }
    let mut i = 0;
    while i < h.count() {
        if let Some((id, found)) = listed_objects(h, i)
            && found.ai_level == 0
        {
            if h.cast(id, Cast::Creature) || h.cast(id, Cast::AreaOfEffect) || h.cast(id, Cast::Trigger) {
                h.set_ai_level(id, 1);
            } else if h.cast(id, Cast::Door) {
                if h.door_heartbeat_len(id) > 0 && h.door_static(id) == 0 {
                    h.set_ai_level(id, 1);
                }
            } else if h.cast(id, Cast::Placeable) && h.placeable_static(id) == 0 {
                h.set_ai_level(id, 1);
            }
        }
        i += 1;
    }
}

/// CSWSArea::DecreaseAILevelPriority.
pub fn decrease_ai_level_priority<H: Objects + ?Sized>(h: &mut H) {
    if h.count() == 0 {
        return;
    }
    let mut i = 0;
    while i < h.count() {
        if let Some((id, found)) = listed_objects(h, i)
            && h.cast(id, Cast::Creature)
            && found.ai_level == 1
        {
            h.set_ai_level(id, 0);
        }
        i += 1;
    }
}

/// : every listed object deleted, last first (GetGameObject's answer isn't looked
/// at: an object it finds is deleted), then the count 0.
pub fn delete_objects<H: Objects + ?Sized>(h: &mut H) {
    let mut i = h.count();
    loop {
        i = i.wrapping_sub(1);
        if i < 0 {
            break;
        }
        let id = h.id_at(i);
        if h.object(id).is_some() {
            h.delete_object(id);
        }
    }
    h.set_field(at::OBJECT_COUNT, 0);
}

/// Checks whether `id` appears in the area's object list (a null or empty list returns false).
pub fn object_listed(objects: Option<&[u32]>, id: u32) -> bool {
    objects.is_some_and(|ids| ids.contains(&id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// An area's list over objects of its own, recording the calls the functions make.
    #[derive(Default)]
    pub(crate) struct Area {
        pub fields: HashMap<usize, u32>,
        pub list: Vec<u32>,
        pub objects: HashMap<u32, (Found, Vec<Cast>)>,
        pub dead: Vec<u32>,
        pub players: Vec<u32>,
        pub door: HashMap<u32, (i32, u32)>,
        pub placeable_static: HashMap<u32, u32>,
        pub calls: Vec<String>,
    }

    impl Area {
        pub fn add(&mut self, id: u32, kind: u8, x: f32, casts: &[Cast]) {
            self.objects.insert(id, (Found { id, kind, position: [x.to_bits(), 0, 0], ai_level: 0 }, casts.to_vec()));
        }
    }

    impl Objects for Area {
        fn field(&self, at: usize) -> u32 {
            if at == at::OBJECT_COUNT {
                return self.list.len() as u32;
            }
            self.fields.get(&at).copied().unwrap_or(0)
        }
        fn set_field(&mut self, at: usize, value: u32) {
            if at == at::OBJECT_COUNT {
                self.list.truncate(value as usize);
            }
            self.fields.insert(at, value);
        }
        fn id_at(&self, i: i32) -> u32 {
            self.list[i as usize]
        }
        fn set_id_at(&mut self, i: i32, id: u32) {
            self.list[i as usize] = id;
        }
        fn remove_first(&mut self, id: u32) {
            self.calls.push(format!("remove {id}"));
            super::remove_first(&mut self.list, id);
        }
        fn insert(&mut self, id: u32, at: i32) {
            self.calls.push(format!("insert {id} at {at}"));
            self.list.insert(at as usize, id);
        }
        fn push(&mut self, id: u32) {
            self.calls.push(format!("push {id}"));
            self.list.push(id);
        }
        fn object(&self, id: u32) -> Option<Found> {
            self.objects.get(&id).map(|o| o.0)
        }
        fn cast(&self, id: u32, cast: Cast) -> bool {
            self.objects.get(&id).is_some_and(|o| o.1.contains(&cast))
        }
        fn get_dead(&self, id: u32) -> bool {
            self.dead.contains(&id)
        }
        fn client_object(&self, id: u32) -> bool {
            self.players.contains(&id)
        }
        fn load_from_save_game(&self) -> u32 {
            7
        }
        fn post_event(&mut self, e: Event) {
            self.calls.push(format!("event {:#x} {:?} from {} to {:#x}", e.script_event, e.integer, e.caller, e.target));
        }
        fn set_ai_level(&mut self, id: u32, level: u32) {
            self.calls.push(format!("ai level {id} {level}"));
            if let Some(o) = self.objects.get_mut(&id) {
                o.0.ai_level = level;
            }
        }
        fn door_heartbeat_len(&self, id: u32) -> i32 {
            self.door.get(&id).map_or(0, |d| d.0)
        }
        fn door_static(&self, id: u32) -> u32 {
            self.door.get(&id).map_or(0, |d| d.1)
        }
        fn placeable_static(&self, id: u32) -> u32 {
            self.placeable_static.get(&id).copied().unwrap_or(0)
        }
        fn delete_object(&mut self, id: u32) {
            self.calls.push(format!("delete {id}"));
        }
    }

    fn xs(a: &Area) -> Vec<f32> {
        a.list.iter().map(|id| f32::from_bits(a.objects[id].0.position[0])).collect()
    }

    #[test]
    fn objects_go_in_before_the_first_at_or_past_their_x() {
        let mut a = Area::default();
        a.fields.insert(at::ID, 0x77);
        for (id, x) in [(1, 2.0), (2, 1.0), (3, 2.0), (4, 3.0), (5, 1.0)] {
            a.add(id, kind::CREATURE + 4, x, &[]);
            assert_eq!(add_object_to_area(&mut a, id, 1), 1);
        }
        // Equal xs come out reversed (the search finds the first equal one): the GIT writer's
        // area_order agrees (tsl-world save/git.rs `equal_xs_come_out_reversed`).
        assert_eq!(a.list, [5, 2, 3, 1, 4]);
        assert_eq!(xs(&a), [1.0, 1.0, 2.0, 2.0, 3.0]);
        // No events or players for objects that aren't creatures.
        assert!(a.calls.iter().all(|c| !c.starts_with("event")), "{:?}", a.calls);
        // An id without an object: 0, nothing.
        assert_eq!(add_object_to_area(&mut a, 99, 1), 0);
        // NaN goes right, past everything.
        a.add(6, 9, f32::NAN, &[]);
        add_object_to_area(&mut a, 6, 0);
        assert_eq!(a.list.last(), Some(&6));
    }

    #[test]
    fn a_creature_enters_with_its_event_and_a_player_raises_the_ai_levels() {
        let mut a = Area::default();
        a.fields.insert(at::ID, 0x77);
        a.add(10, kind::CREATURE, 5.0, &[Cast::Creature]);
        a.add(11, 9, 6.0, &[Cast::Placeable]);
        a.add(12, 0xa, 7.0, &[Cast::Door]);
        a.add(13, 0xa, 8.0, &[Cast::Door]);
        a.add(14, kind::TRIGGER, 9.0, &[Cast::Trigger]);
        a.add(15, 2, 1.0, &[Cast::Creature]);
        a.door.insert(12, (8, 0));
        a.door.insert(13, (8, 1));
        for id in [11, 12, 13, 14, 15] {
            add_object_to_area(&mut a, id, 0);
        }
        a.calls.clear();
        a.players.push(10);
        add_object_to_area(&mut a, 10, 1);
        // The first player raises every object at level 0 of the kinds listed (not the static
        // door, not the type-2 "creature"), in the list's order, before it counts and posts.
        assert_eq!(
            a.calls,
            ["insert 10 at 1", "ai level 10 1", "ai level 11 1", "ai level 12 1", "ai level 14 1", "event 0xc Some(7) from 10 to 0x77"]
        );
        assert_eq!(a.field(at::PLAYERS), 1);
        // Taken out: the exit event, the last player lowers the creatures at level 1 only.
        a.calls.clear();
        remove_object_from_area(&mut a, 10);
        assert_eq!(a.calls, ["remove 10", "event 0xd None from 10 to 0x77"]);
        assert_eq!(a.field(at::PLAYERS), 0);
        // It is out of the list before the last player leaves, so DecreaseAILevelPriority never
        // sees it: it stays at 1.
        assert_eq!(a.objects[&10].0.ai_level, 1);
        // Added again while listed: out (with its exit event) and in again.
        add_object_to_area(&mut a, 10, 0);
        a.calls.clear();
        add_object_to_area(&mut a, 10, 0);
        assert_eq!(a.calls, ["remove 10", "event 0xd None from 10 to 0x77", "insert 10 at 1"]);
        // A dead player leaves quietly (no OnExit event), but still decrements PLAYERS so
        // AI priority is not stuck high; removing again when unlisted does not underflow.
        a.dead.push(10);
        a.calls.clear();
        remove_object_from_area(&mut a, 10);
        assert_eq!(a.calls, ["remove 10"]);
        assert_eq!(a.field(at::PLAYERS), 0);
        remove_object_from_area(&mut a, 10);
        assert_eq!(a.field(at::PLAYERS), 0);
    }

    #[test]
    fn the_search_stops_at_an_id_without_an_object() {
        let mut a = Area::default();
        for (id, x) in [(1, 1.0), (2, 2.0), (3, 3.0)] {
            a.add(id, 9, x, &[]);
            add_object_to_area(&mut a, id, 0);
        }
        a.objects.remove(&2);
        // The middle entry is looked up first: gone, so the search answers 0 and the object is
        // appended whatever its x.
        a.add(4, 9, 0.5, &[]);
        assert_eq!(first_object_indice_by_x(&a, 0.5f32.to_bits()), None);
        add_object_to_area(&mut a, 4, 0);
        assert_eq!(a.list, [1, 2, 3, 4]);
    }

    #[test]
    fn a_moved_object_is_swapped_into_place() {
        let mut a = Area::default();
        for (id, x) in [(1, 1.0), (2, 2.0), (3, 3.0), (4, 4.0)] {
            a.add(id, 9, x, &[]);
            add_object_to_area(&mut a, id, 0);
        }
        // 4 moves to 1.5: towards the front past 3 and 2.
        a.objects.get_mut(&4).unwrap().0.position[0] = 1.5f32.to_bits();
        assert_eq!(reorder(&mut a, 4, 1.5f32.to_bits()), Ok(1));
        assert_eq!(a.list, [1, 4, 2, 3]);
        // 1 moves to 2.5: towards the end past 4 and 2.
        a.objects.get_mut(&1).unwrap().0.position[0] = 2.5f32.to_bits();
        reorder(&mut a, 1, 2.5f32.to_bits()).unwrap();
        assert_eq!(a.list, [4, 2, 1, 3]);
        // Equal to its next one: it doesn't move towards the end, and the one before isn't
        // past it, so not towards the front either.
        a.objects.get_mut(&2).unwrap().0.position[0] = 2.5f32.to_bits();
        reorder(&mut a, 2, 2.5f32.to_bits()).unwrap();
        assert_eq!(a.list, [4, 2, 1, 3]);
        // A NaN x: unordered with its next one, so it walks towards the end, where every
        // compare stops it at once.
        a.objects.get_mut(&2).unwrap().0.position[0] = f32::NAN.to_bits();
        reorder(&mut a, 2, f32::NAN.to_bits()).unwrap();
        assert_eq!(a.list, [4, 2, 1, 3]);
        // A NaN two places before: the walk to the front passes 2 (2.5), then `test ah, 5` sees
        // the NaN unordered and stops.
        a.objects.get_mut(&2).unwrap().0.position[0] = 2.5f32.to_bits();
        a.objects.get_mut(&4).unwrap().0.position[0] = f32::NAN.to_bits();
        a.objects.get_mut(&1).unwrap().0.position[0] = 2.0f32.to_bits();
        reorder(&mut a, 1, 2.0f32.to_bits()).unwrap();
        assert_eq!(a.list, [4, 1, 2, 3]);
        // An object not in the list: refused before anything is read.
        assert!(reorder(&mut a, 77, 0).is_err());
    }

    #[test]
    fn the_iterator_and_the_deletions() {
        let mut a = Area::default();
        assert_eq!(get_first_object_in_area(&mut a), None);
        for (id, x) in [(1, 1.0), (2, 2.0)] {
            a.add(id, 9, x, &[]);
            add_object_to_area(&mut a, id, 0);
        }
        assert_eq!(get_first_object_in_area(&mut a), Some(1));
        assert_eq!(get_next_object_in_area(&mut a), Some(2));
        assert_eq!(get_next_object_in_area(&mut a), None);
        assert_eq!(a.field(at::OBJECT_AT), 2);
        a.calls.clear();
        a.objects.remove(&1);
        delete_objects(&mut a);
        assert_eq!(a.calls, ["delete 2"]);
        assert_eq!(a.count(), 0);
        assert!(object_listed(Some(&[3, 9]), 9));
        assert!(!object_listed(Some(&[]), 9));
        assert!(!object_listed(None, 9));
    }
}
