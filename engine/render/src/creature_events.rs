//! The animation-event thunks of the client creature and the small functions behind them, offset for offset with the
//! exe (RegisterCallbacks, hooks them by event name onto a creature's anim base; each is a callback
//! `(a, b, creature)` whose third argument is the client creature the event plays on):
//!
//! - and (events that open and close the eyes):.
//! - : with an object, the client creature its id (+4) names, then
//! on that creature (the swing sound).
//! - : the creature its id names gets `ShowLightSaberContactVisual(object)`.
//! - : takes `value` unless it has it already or the right-hand item
//! (GetEquippedItemID(0x10)) is an item whose is 1.

use crate::creature_equip::{Block, get_equipped_item_id};

/// The event names and how many sounds each chooses from.
pub const SWING_EVENTS: [(&str, u32); 4] = [("SwingShort", 3), ("SwingLong", 3), ("SwingTwirl", 3), ("Clash", 2)];

/// The creature's field sets.
pub const FACE_STATE: usize = 0x2e4;
/// The item's field that stops it.
pub const ITEM_FIELD: usize = 0x198;
/// The footstep one-shot's priority group.
pub const FOOTSTEP_GROUP: u32 = 0x13;
/// The sound DoFootstepAudio plays (a digit follows).
pub const CREAK: &str = "as_cv_florcreak";

/// What these ask outside themselves.
pub trait EventHost: Block {
    /// CClientExoApp::GetItemByGameObjectID: an item handle, 0 for none.
    fn item_by_id(&mut self, id: u32) -> u32;
    /// The item's.
    fn item_field(&mut self, item: u32) -> u32;
    /// CClientExoApp::GetCreatureByGameObjectID: a client creature handle, 0 for none.
    fn creature_by_id(&mut self, id: u32) -> u32;
    /// The object's id (+4).
    fn object_id(&mut self, object: u32) -> u32;
    /// on a creature, `(name, object, count)`.
    fn swing_sound(&mut self, creature: u32, name: &str, object: u32, count: u32);
    /// ShowLightSaberContactVisual on a creature, `(object)`.
    fn saber_contact(&mut self, creature: u32, object: u32);
    /// on the creature the event plays on: the footstep.
    fn footstep(&mut self);
}

/// on the creature whose block is `h`.
pub fn set_face_state<H: EventHost + ?Sized>(h: &mut H, value: u32) {
    if h.dword(FACE_STATE) == value {
        return;
    }
    let id = get_equipped_item_id(h, 0x10);
    let item = h.item_by_id(id);
    // the engine also asks CSWBaseItemArray::GetBaseItem for the item's base item and drops the answer.
    if item != 0 && h.item_field(item) == 1 {
        return;
    }
    h.set_dword(FACE_STATE, value);
}

pub fn swing_event<H: EventHost + ?Sized>(h: &mut H, name: &str, object: u32, count: u32) {
    if object == 0 {
        return;
    }
    let id = h.object_id(object);
    let creature = h.creature_by_id(id);
    if creature != 0 {
        h.swing_sound(creature, name, object, count);
    }
}

pub fn swing_thunk<H: EventHost + ?Sized>(h: &mut H, which: usize, object: u32) {
    let (name, count) = SWING_EVENTS[which];
    swing_event(h, name, object, count);
}

pub fn face_state_on_thunk<H: EventHost + ?Sized>(h: &mut H) {
    set_face_state(h, 1);
}

pub fn face_state_off_thunk<H: EventHost + ?Sized>(h: &mut H) {
    set_face_state(h, 0);
}

pub fn footstep_thunk<H: EventHost + ?Sized>(h: &mut H) {
    h.footstep();
}

pub fn saber_contact_event<H: EventHost + ?Sized>(h: &mut H, object: u32) {
    if object == 0 {
        return;
    }
    let id = h.object_id(object);
    let creature = h.creature_by_id(id);
    if creature != 0 {
        h.saber_contact(creature, object);
    }
}

/// What DoFootstepAudio asks.
pub trait FootstepAudioHost: Block {
    /// CClientExoApp::GetPlayerCreatureId.
    fn player_creature_id(&mut self) -> u32;
    /// The CRT's rand.
    fn rand(&mut self) -> i32;
    /// CExoSound::Play3DOneShotSound: the sound, the position, the
    /// group; every other argument is 0.
    fn play_one_shot(&mut self, sound: &str, at: [u32; 3], group: u32);
}

/// CSWCCreature::DoFootstepAudio.
pub fn do_footstep_audio<H: FootstepAudioHost + ?Sized>(h: &mut H, flag: u8) {
    if flag != 0 {
        return;
    }
    let me = h.dword(4);
    if h.player_creature_id() != me {
        return;
    }
    if h.rand() % 100 >= 5 {
        return;
    }
    let digit = h.rand() % 3 + 1;
    let sound = format!("{CREAK}{digit}");
    let at = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
    h.play_one_shot(&sound, at, FOOTSTEP_GROUP);
}

/// The surface a creature lands on and the footstep table's column that names its landing sound
pub fn landing_column(surface: i32) -> Option<&'static str> {
    match surface {
        1 | 3 | 14 => Some("FallDirt"),
        4 | 5 | 9 | 15 => Some("FallHard"),
        6 | 11..=13 => Some("FallWater"),
        10 => Some("FallMetal"),
        _ => None,
    }
}

/// What the landing event asks.
pub trait LandingHost: Block {
    /// The word of the appearance block (appearance.2da's row); a read, not a call.
    fn appearance_row(&mut self) -> u16;
    /// C2DA::GetINTEntry on appearance.2da `(row, column global's value)`: the footstep table row (0 when the cell is
    /// missing: the engine then reads an uninitialised local, which no input of the check reaches).
    fn footstep_row(&mut self, row: u16, column: u32) -> i32;
    /// `(area, position)`: the material number under the position.
    fn surface_at(&mut self, area: u32, position: [u32; 3]) -> i32;
    /// C2DA::GetCExoStringEntry on the footstep table `(row, column name)`: the cell, None when missing.
    fn landing_cell(&mut self, row: i32, column: &str) -> Option<String>;
    /// CExoSound::Play3DOneShotSound: position as bits, group 0, every other argument 0.
    fn play_landing(&mut self, sound: &str, at: [u32; 3]);
}

/// ( `(a, b, creature)`): a creature landing plays the footstep table's sound for the surface (an
/// empty one when the table has none). `column`: the value of the global. `creature` is the third argument
/// `h` its block; None for a null creature.
pub fn landing_event<H: LandingHost + ?Sized>(h: &mut H, column: u32, creature: u32) {
    if creature == 0 {
        return;
    }
    let appearance_row = h.appearance_row();
    let row = h.footstep_row(appearance_row, column);
    let area = h.dword(0x20);
    let at = [h.dword(0x24), h.dword(0x28), h.dword(0x2c)];
    let surface = if area != 0 { h.surface_at(area, at) } else { 0 };
    let sound = landing_column(surface).and_then(|c| h.landing_cell(row, c)).unwrap_or_default();
    h.play_landing(&sound, at);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mem(Vec<u32>, Vec<String>);
    impl Block for Mem {
        fn dword(&self, o: usize) -> u32 {
            self.0[o / 4]
        }
        fn set_dword(&mut self, o: usize, v: u32) {
            self.0[o / 4] = v;
        }
    }
    impl EventHost for Mem {
        fn item_by_id(&mut self, id: u32) -> u32 {
            self.1.push(format!("item {id:#x}"));
            if id == 5 { 77 } else { 0 }
        }
        fn item_field(&mut self, _: u32) -> u32 {
            1
        }
        fn creature_by_id(&mut self, id: u32) -> u32 {
            id
        }
        fn object_id(&mut self, o: u32) -> u32 {
            o + 1
        }
        fn swing_sound(&mut self, c: u32, n: &str, o: u32, k: u32) {
            self.1.push(format!("swing {c} {n} {o} {k}"));
        }
        fn saber_contact(&mut self, c: u32, o: u32) {
            self.1.push(format!("contact {c} {o}"));
        }
        fn footstep(&mut self) {}
    }

    #[test]
    fn the_face_state_waits_while_a_saber_is_held() {
        // : changes only when the right-hand item is missing or its is not 1.
        let mut m = Mem(vec![0; 0x300 / 4], vec![]);
        m.0[0x238 / 4] = 5;
        set_face_state(&mut m, 1);
        assert_eq!(m.0[FACE_STATE / 4], 0);
        m.0[0x238 / 4] = 6;
        set_face_state(&mut m, 1);
        assert_eq!(m.0[FACE_STATE / 4], 1);
        m.1.clear();
        set_face_state(&mut m, 1);
        assert!(m.1.is_empty(), "no lookup when it already has the value");
    }

    #[test]
    fn the_surfaces_of_the_landing_table() {
        assert_eq!(landing_column(1), Some("FallDirt"));
        assert_eq!(landing_column(14), Some("FallDirt"));
        assert_eq!(landing_column(4), Some("FallHard"));
        assert_eq!(landing_column(15), Some("FallHard"));
        assert_eq!(landing_column(6), Some("FallWater"));
        assert_eq!(landing_column(13), Some("FallWater"));
        assert_eq!(landing_column(10), Some("FallMetal"));
        for none in [-1, 0, 2, 7, 8, 16, 100] {
            assert_eq!(landing_column(none), None);
        }
    }

    #[test]
    fn a_swing_goes_to_the_creature_the_objects_id_names() {
        let mut m = Mem(vec![0; 0x300 / 4], vec![]);
        swing_event(&mut m, "Clash", 9, 2);
        swing_event(&mut m, "Clash", 0, 2);
        assert_eq!(m.1, ["swing 10 Clash 9 2"]);
    }
}
