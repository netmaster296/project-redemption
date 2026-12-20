//! - a creature hearing a creature: when its visible-list entry for the speaker
//! (GetVisibleListElement) has the heard bit (flags +4 bit 1), and with `silent` either the
//! seen bit (bit 0) or a squared distance (`dz² + (dy² + dx²)`, a float) below 100
//! - a creature hearing anything else: unless its GetListenCheckDistance squared (a float) is
//! below the squared distance (not unordered)
//! - anything else: always.
//!
//! Then TestListenExpression(text): a
//! number >= 0 queues CScriptEvent 7 (integer 0 the expression's kept-string count, 1 the
//! number, strings 1 to count - 1 its kept strings) by AddEventDeltaTime(0, 0, speaker
//! listener, 10, event), whatever the listener is.

// The x87 tests treat NaN their own way; "not (a >= b)" says exactly which.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

/// The script event BroadcastDialog builds (CScriptEvent's type word).
pub const DIALOGUE_EVENT: u16 = 7;
/// AddEventDeltaTime's event kind.
pub const SIGNAL_EVENT: u32 = 10;
/// The silent talk's squared reach without being seen.
const SILENT_REACH: f64 = 100.0;

/// What BroadcastDialog reads of the speaker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speaker {
    /// CGameObject +4.
    pub id: u32,
    /// CSWSObject.
    pub position: [f32; 3],
    /// AsSWSCreature is not null.
    pub creature: bool,
    /// CSWSObject::GetArea is not null.
    pub in_area: bool,
}

/// An object of the area's list as the walk sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    pub position: [f32; 3],
    /// (SetListening) nonzero.
    pub listening: bool,
    /// AsSWSCreature is not null.
    pub creature: bool,
}

/// A read the world can't answer for this listener (the walk goes on to the next object; the
/// caller decides what an unknown listener means).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unknown;

/// What the broadcast reads beyond the speaker.
pub trait BroadcastWorld {
    fn list_len(&self) -> usize;
    fn list_id(&self, index: usize) -> u32;
    /// CSWSArea::GetFirstObjectIndiceByX(x): the index, None where the game's out-parameter
    /// stays -1.
    fn first_index_by_x(&self, x: f32) -> Option<usize>;
    /// CGameObjectArray::GetGameObject(id): Err() when the array doesn't hold the id (the
    /// walk ends), Ok(None) for a null object, else the object.
    #[allow(clippy::result_unit_err)]
    fn object(&self, id: u32) -> Result<Option<Listener>, ()>;
    /// CSWSCreature::GetVisibleListElement(speaker) on the listener: the entry's flags byte
    /// (+4), None for no entry.
    fn visible_flags(&self, listener: u32, speaker: u32) -> Result<Option<u8>, Unknown>;
    /// CSWSCreature::GetListenCheckDistance on the listener, stored as a float.
    fn listen_check_distance(&self, listener: u32) -> Result<f32, Unknown>;
    /// CSWSObject::TestListenExpression(text) on the listener: the first matching expression's
    /// number and TestString's kept strings (their count is the event's integer 0), None for -1.
    #[allow(clippy::type_complexity)]
    fn test_listen(&mut self, listener: u32, text: &[u8]) -> Result<Option<(i32, Vec<Vec<u8>>)>, Unknown>;
}

/// The dialogue event a listener gets, as BroadcastDialog fills it.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub listener: u32,
    /// Integer 0: the expression's kept-string count.
    pub count: i32,
    /// Integer 1: the expression's number.
    pub number: i32,
    /// Strings 1 to count - 1 (string 0 stays empty).
    pub strings: Vec<Vec<u8>>,
}

/// What a broadcast did: the events in the list's order (each queued at once, from the
/// speaker, kind SIGNAL_EVENT), and the listeners the world couldn't answer for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Broadcast {
    pub heard: Vec<Heard>,
    pub unknown: Vec<u32>,
}

fn w(v: f32) -> f64 {
    f64::from(v)
}

/// CSWSObject::BroadcastDialog of `speaker` saying `text` over `range`; `silent` is
/// its third argument (the silent talk's test).
pub fn broadcast_dialog(world: &mut impl BroadcastWorld, speaker: &Speaker, text: &[u8], range: f32, silent: bool) -> Broadcast {
    let mut out = Broadcast::default();
    if !speaker.in_area {
        return out;
    }
    let me = speaker.position;
    let low = (w(me[0]) - w(range)) as f32;
    let Some(mut index) = world.first_index_by_x(low) else { return out };
    while index < world.list_len() {
        let id = world.list_id(index);
        index += 1;
        let Ok(object) = world.object(id) else { return out };
        let Some(listener) = object else { continue };
        if id == speaker.id {
            continue;
        }
        let at = listener.position;
        let high = (w(me[0]) + w(range)) as f32;
        // `fld high; fld x; fcompp; test ah, 0x41; jne`: on unless x is above.
        if at[0] > high {
            return out;
        }
        let d = [(w(me[0]) - w(at[0])) as f32, (w(me[1]) - w(at[1])) as f32, (w(me[2]) - w(at[2])) as f32];
        let d2 = ((w(d[0]) * w(d[0]) + w(d[1]) * w(d[1])) + w(d[2]) * w(d[2])) as f32;
        let r2 = (w(range) * w(range)) as f32;
        // `fld d2; fld r2; fcompp; test ah, 1; jne`: off when r2 < d2 or unordered.
        if !(r2 >= d2) || !listener.listening {
            continue;
        }
        let hears = if listener.creature && speaker.creature {
            match world.visible_flags(id, speaker.id) {
                Err(Unknown) => {
                    out.unknown.push(id);
                    continue;
                }
                Ok(Some(flags)) if flags & 2 != 0 => {
                    let near = (w(d[2]) * w(d[2]) + (w(d[1]) * w(d[1]) + w(d[0]) * w(d[0]))) as f32;
                    // `fcomp 100; test ah, 1; jne`: kept when below (or unordered).
                    !(silent && flags & 1 == 0 && w(near) >= SILENT_REACH)
                }
                Ok(_) => false,
            }
        } else if listener.creature {
            let Ok(distance) = world.listen_check_distance(id) else {
                out.unknown.push(id);
                continue;
            };
            let reach = (w(distance) * w(distance)) as f32;
            // `fld s; fld reach; fcompp; test ah, 5; jp`: off only when reach < s.
            !(reach < d2)
        } else {
            true
        };
        if !hears {
            continue;
        }
        match world.test_listen(id, text) {
            Err(Unknown) => out.unknown.push(id),
            Ok(None) => {}
            Ok(Some((number, matched))) => {
                let strings = matched.iter().skip(1).cloned().collect();
                out.heard.push(Heard { listener: id, count: matched.len() as i32, number, strings });
            }
        }
    }
    out
}

/// A listener's kept matched strings (CSWSObject, a CExoArrayList<CExoString *>
/// {data, count, allocated }), which the dialogue event's handlers (the creature's
/// placeable's and door's EventHandler, case 7) fill and GetMatchedSubstring reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MatchedStrings {
    pub strings: Vec<Vec<u8>>,
    /// The array's allocated size.
    pub allocated: usize,
}

impl MatchedStrings {
    pub fn add(&mut self, text: &[u8]) {
        if self.strings.len() == self.allocated {
            self.allocated = if self.allocated == 0 { 0x10 } else { self.allocated << 1 };
        }
        self.strings.push(text.to_vec());
    }

    /// CSWSObject::ClearMatchedExpressionStrings: each string freed, then the array's
    /// size set to 0 (the block freed, allocated 0).
    pub fn clear(&mut self) {
        self.strings.clear();
        self.allocated = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct World {
        list: Vec<(u32, Result<Option<Listener>, ()>)>,
        flags: Option<u8>,
        distance: f32,
        pattern: &'static [u8],
        tested: Vec<u32>,
    }

    impl BroadcastWorld for World {
        fn list_len(&self) -> usize {
            self.list.len()
        }
        fn list_id(&self, index: usize) -> u32 {
            self.list[index].0
        }
        fn first_index_by_x(&self, x: f32) -> Option<usize> {
            self.list.iter().position(|(_, o)| matches!(o, Ok(Some(l)) if l.position[0] >= x))
        }
        fn object(&self, id: u32) -> Result<Option<Listener>, ()> {
            self.list.iter().find(|(i, _)| *i == id).map_or(Err(()), |(_, o)| *o)
        }
        fn visible_flags(&self, _: u32, _: u32) -> Result<Option<u8>, Unknown> {
            Ok(self.flags)
        }
        fn listen_check_distance(&self, _: u32) -> Result<f32, Unknown> {
            Ok(self.distance)
        }
        fn test_listen(&mut self, listener: u32, text: &[u8]) -> Result<Option<(i32, Vec<Vec<u8>>)>, Unknown> {
            self.tested.push(listener);
            Ok((text == self.pattern).then(|| (4, vec![text.to_vec(), b"tail".to_vec()])))
        }
    }

    fn at(x: f32, creature: bool) -> Result<Option<Listener>, ()> {
        Ok(Some(Listener { position: [x, 0.0, 0.0], listening: true, creature }))
    }

    const SPEAKER: Speaker = Speaker { id: 1, position: [0.0; 3], creature: true, in_area: true };

    fn world(list: Vec<(u32, Result<Option<Listener>, ()>)>) -> World {
        World { list, flags: Some(2), distance: 5.0, pattern: b"GEN_I_WAS_ATTACKED", tested: Vec::new() }
    }

    #[test]
    fn listeners_in_range_hear_in_list_order() {
        let mut w = world(vec![(9, at(-30.0, true)), (2, at(-3.0, true)), (1, at(0.0, true)), (3, at(2.0, false)), (4, at(9.0, true))]);
        let b = broadcast_dialog(&mut w, &SPEAKER, b"GEN_I_WAS_ATTACKED", 5.0, false);
        // 9 is before the range's start, the speaker is passed over, 4 is past the end.
        assert_eq!(b.heard.iter().map(|h| h.listener).collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(b.heard[0], Heard { listener: 2, count: 2, number: 4, strings: vec![b"tail".to_vec()] });
        assert_eq!(w.tested, vec![2, 3]);
    }

    #[test]
    fn creatures_need_the_heard_bit_and_silence_needs_sight_or_closeness() {
        let list = vec![(2, at(3.0, true)), (3, at(12.0, true))];
        let mut w = World { flags: Some(1), ..world(list.clone()) };
        assert!(broadcast_dialog(&mut w, &SPEAKER, b"GEN_I_WAS_ATTACKED", 35.0, false).heard.is_empty());
        let mut w = World { flags: None, ..world(list.clone()) };
        assert!(broadcast_dialog(&mut w, &SPEAKER, b"GEN_I_WAS_ATTACKED", 35.0, false).heard.is_empty());
        // Heard but not seen, silent: only within 10 m.
        let mut w = world(list.clone());
        let b = broadcast_dialog(&mut w, &SPEAKER, b"GEN_I_WAS_ATTACKED", 35.0, true);
        assert_eq!(b.heard.iter().map(|h| h.listener).collect::<Vec<_>>(), vec![2]);
        let mut w = World { flags: Some(3), ..world(list) };
        assert_eq!(broadcast_dialog(&mut w, &SPEAKER, b"GEN_I_WAS_ATTACKED", 35.0, true).heard.len(), 2);
    }

    #[test]
    fn a_non_creature_speaker_is_heard_within_the_listen_distance() {
        let speaker = Speaker { creature: false, ..SPEAKER };
        let mut w = world(vec![(2, at(4.0, true)), (3, at(6.0, true)), (5, at(7.0, false))]);
        let b = broadcast_dialog(&mut w, &speaker, b"GEN_I_WAS_ATTACKED", 50.0, false);
        // The creature at 6 is past its listen distance of 5; the placeable hears regardless.
        assert_eq!(b.heard.iter().map(|h| h.listener).collect::<Vec<_>>(), vec![2, 5]);
    }

    #[test]
    fn matched_strings_grow_by_doubling_and_clear_to_nothing() {
        let mut m = MatchedStrings::default();
        m.add(b"a");
        assert_eq!((m.strings.len(), m.allocated), (1, 16));
        for _ in 0..16 {
            m.add(b"b");
        }
        assert_eq!((m.strings.len(), m.allocated), (17, 32));
        m.clear();
        assert_eq!(m, MatchedStrings::default());
    }

    #[test]
    fn a_missing_object_ends_the_walk() {
        let mut w = world(vec![(2, at(1.0, true)), (6, Err(())), (3, at(2.0, true))]);
        // GetGameObject fails for 6 (the stand-in lookup finds it with an error).
        let b = broadcast_dialog(&mut w, &SPEAKER, b"GEN_I_WAS_ATTACKED", 5.0, false);
        assert_eq!(b.heard.iter().map(|h| h.listener).collect::<Vec<_>>(), vec![2]);
        // Not listening, out of reach, no match, no area.
        let mut w = world(vec![(2, Ok(Some(Listener { position: [1.0, 0.0, 0.0], listening: false, creature: true })))]);
        assert!(broadcast_dialog(&mut w, &SPEAKER, b"GEN_I_WAS_ATTACKED", 5.0, false).heard.is_empty());
        let mut w = world(vec![(2, at(1.0, true))]);
        assert!(broadcast_dialog(&mut w, &SPEAKER, b"other", 5.0, false).heard.is_empty());
        let nowhere = Speaker { in_area: false, ..SPEAKER };
        assert!(broadcast_dialog(&mut w, &nowhere, b"GEN_I_WAS_ATTACKED", 5.0, false).heard.is_empty());
    }
}
