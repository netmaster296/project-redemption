//! The perception engine functions: what a creature's last perception event left
//! (GetLastPerceived, GetLastPerceptionHeard / Seen / Inaudible / Vanished) and what its visible
//! list says of another object (GetObjectSeen, GetObjectHeard). legacy-hook answers the trait
//! from the game's CSWSCreature; tsl-sim from its
//! perception (sim/src/perception.rs).

use super::INVALID;

/// A creature's perception records, as its EventHandler sets
/// them for a perception event (CScriptEvent type 1): the object perceived and which kind the
/// event was (only one of the four is set).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Records {
    pub perceived: u32,
    pub heard: i32,
    pub seen: i32,
    pub inaudible: i32,
    pub vanished: i32,
}

impl Records {
    /// What the creature's constructor leaves.
    pub const NONE: Records = Records { perceived: INVALID, heard: 0, seen: 0, inaudible: 0, vanished: 0 };

    /// CSWSCreature::EventHandler's perception event (type 1): the object, and the kind its
    /// integer 0 names (0 heard, 1 inaudible, 2 seen, 3 vanished; any other leaves the four
    /// flags as they were).
    pub fn event(&mut self, object: u32, kind: i32) {
        self.perceived = object;
        let flags = match kind {
            0 => [1, 0, 0, 0],
            1 => [0, 0, 1, 0],
            2 => [0, 1, 0, 0],
            3 => [0, 0, 0, 1],
            _ => return,
        };
        [self.heard, self.seen, self.inaudible, self.vanished] = flags;
    }
}

/// A visible-list entry's flags byte (+4 of the 8-byte entry): bit 0 seen, bit 1 heard, bits
/// 2-3 a two-bit field the listen test reads, bit 4 invisible.
pub const SEEN: u8 = 1;
pub const HEARD: u8 = 2;

/// What the handlers ask.
pub trait Perceptions {
    /// The object's records: None for no object, Some(None) for an object without a
    /// CSWSCreature.
    fn records(&self, id: u32) -> Option<Option<Records>>;
    /// The visible-list flags of `perceiver` for `target` (0 when not in its list): Some(None)
    /// for no object or one without a CSWSCreature; None where it can't tell.
    fn visible_flags(&self, perceiver: u32, target: u32) -> Option<Option<u8>>;
}

/// Which record GetLastPerception* reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Last {
    Heard,
    Seen,
    Inaudible,
    Vanished,
}

/// GetLastPerceived: the caller's last perceived object, OBJECT_INVALID for one
/// without a CSWSCreature. None where the caller doesn't exist (the game reads through null).
pub fn last_perceived(p: &impl Perceptions, caller: u32) -> Option<u32> {
    Some(p.records(caller)?.map_or(INVALID, |r| r.perceived))
}

/// GetLastPerceptionHeard / Seen / Inaudible / Vanished: the caller's flag, 0
/// for no creature (or no object).
pub fn last_perception(p: &impl Perceptions, caller: u32, which: Last) -> i32 {
    let Some(Some(r)) = p.records(caller) else { return 0 };
    match which {
        Last::Heard => r.heard,
        Last::Seen => r.seen,
        Last::Inaudible => r.inaudible,
        Last::Vanished => r.vanished,
    }
}

/// GetObjectSeen / GetObjectHeard(target, source): whether the source creature's
/// visible list has the target with that flag; 0 for a source without a CSWSCreature. None
/// where the list can't be read.
pub fn object_perceived(p: &impl Perceptions, target: u32, source: u32, flag: u8) -> Option<i32> {
    Some(p.visible_flags(source, target)?.map_or(0, |flags| (flags & flag != 0) as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_sets_one_flag() {
        let mut r = Records::NONE;
        r.event(7, 2);
        assert_eq!(r, Records { perceived: 7, heard: 0, seen: 1, inaudible: 0, vanished: 0 });
        r.event(8, 1);
        assert_eq!(r, Records { perceived: 8, heard: 0, seen: 0, inaudible: 1, vanished: 0 });
        // Another kind: the object, the flags kept.
        r.event(9, 7);
        assert_eq!(r, Records { perceived: 9, heard: 0, seen: 0, inaudible: 1, vanished: 0 });
    }
}
