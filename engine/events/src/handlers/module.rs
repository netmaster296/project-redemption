//! The module's event handler, : UpdateState hands the module's events to it on the
//! module's AsSWSModule.
//!
//! TIMED_EVENT (1) runs the situation as the module; SIGNAL_EVENT (10) runs the script for the
//! CScriptEvent's type, then frees the event:

use super::{Call, Event, Field, Host, Query, Script};
use crate::kind;

/// The module's fields (CSWSModule, the AsSWSModule pointer's offsets).
pub mod field {
    use super::Field;
    /// The module's id.
    pub const ID: Field = Field::word(0x20);
    pub const HEARTBEAT_DAY: Field = Field::word(0x148);
    pub const HEARTBEAT_TIME: Field = Field::word(0x14c);
    pub const USER_DEFINED_EVENT: Field = Field::word(0x168);
    pub const LAST_ENTERED: Field = Field::word(0x16c);
    pub const LAST_EXITED: Field = Field::word(0x170);
    /// GetModuleItemAcquired, GetModuleItemAcquiredFrom.
    pub const ITEM_ACQUIRED: Field = Field::word(0x174);
    pub const ITEM_ACQUIRED_FROM: Field = Field::word(0x178);
    /// GetModuleItemLost, GetModuleItemLostBy.
    pub const ITEM_LOST: Field = Field::word(0x17c);
    pub const ITEM_LOST_BY: Field = Field::word(0x180);
    /// The resting player and its rest event's integer 0 (a byte).
    pub const LAST_RESTED: Field = Field::word(0x184);
    pub const REST_EVENT: Field = Field::byte(0x188);
    pub const LAST_PLAYER_DIED: Field = Field::word(0x18c);
    pub const LAST_PLAYER_DYING: Field = Field::word(0x190);
    pub const LAST_SPAWN_BUTTON: Field = Field::word(0x194);
    /// The activated item, its activator, its target and the area, then the target location.
    pub const ACTIVATED: [Field; 4] = [Field::word(0x198), Field::word(0x19c), Field::word(0x1a0), Field::word(0x1a4)];
    pub const ACTIVATED_LOCATION: [Field; 3] = [Field::word(0x1a8), Field::word(0x1ac), Field::word(0x1b0)];
    /// GetPCLevellingUp.
    pub const LEVELLING_UP: Field = Field::word(0x1b4);
    /// The equipped item.
    pub const LAST_EQUIPPED: Field = Field::word(0x1bc);
}

/// The module's fifteen scripts from (tsl-world's module script order).
pub mod script {
    pub const ON_HEARTBEAT: u16 = slot(0);
    pub const ON_USER_DEFINED: u16 = slot(1);
    pub const ON_MODULE_LOAD: u16 = slot(2);
    pub const ON_MODULE_START: u16 = slot(3);
    pub const ON_CLIENT_ENTER: u16 = slot(4);
    pub const ON_CLIENT_LEAVE: u16 = slot(5);
    pub const ON_ACTIVATE_ITEM: u16 = slot(6);
    pub const ON_ACQUIRE_ITEM: u16 = slot(7);
    pub const ON_UNACQUIRE_ITEM: u16 = slot(8);
    pub const ON_PLAYER_DEATH: u16 = slot(9);
    pub const ON_PLAYER_DYING: u16 = slot(10);
    pub const ON_SPAWN_BUTTON_DOWN: u16 = slot(11);
    pub const ON_PLAYER_REST: u16 = slot(12);
    pub const ON_PLAYER_LEVEL_UP: u16 = slot(13);
    pub const ON_EQUIP_ITEM: u16 = slot(14);

    pub const fn slot(i: u16) -> u16 {
        0xd0 + 8 * i
    }
}

pub fn event_handler<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    match e.kind {
        kind::TIMED_EVENT => {
            if e.data.word != 0 {
                h.call(Call::RunSituation { object: me });
            }
        }
        kind::SIGNAL_EVENT => {
            let ev = e.data.event();
            let run = |h: &mut H, slot: u16| {
                h.call(Call::RunScript { script: Script::Slot(slot), object: me });
            };
            match ev.kind {
                0 => {
                    h.set(field::HEARTBEAT_DAY, e.day);
                    h.set(field::HEARTBEAT_TIME, e.time);
                    run(h, script::ON_HEARTBEAT);
                }
                0xa => {
                    h.set(field::LAST_PLAYER_DIED, e.caller);
                    run(h, script::ON_PLAYER_DEATH);
                }
                0xb => {
                    h.set(field::USER_DEFINED_EVENT, ev.integer(0) as u32);
                    run(h, script::ON_USER_DEFINED);
                }
                0xe => {
                    h.set(field::LAST_ENTERED, ev.object(0));
                    run(h, script::ON_CLIENT_ENTER);
                }
                0xf => {
                    h.set(field::LAST_EXITED, ev.object(0));
                    run(h, script::ON_CLIENT_LEAVE);
                }
                0x10 => run(h, script::ON_MODULE_START),
                0x11 => run(h, script::ON_MODULE_LOAD),
                0x12 => {
                    for (i, &f) in field::ACTIVATED.iter().enumerate() {
                        h.set(f, ev.object(i));
                    }
                    // CSWCCMessageData's GetFloat
                    // returned in return value and stored: exact but for a signalling NaN, quieted.
                    for (i, &f) in field::ACTIVATED_LOCATION.iter().enumerate() {
                        h.set(f, super::x87_stored(ev.float(i).to_bits()));
                    }
                    run(h, script::ON_ACTIVATE_ITEM);
                }
                0x13 => {
                    h.set(field::ITEM_ACQUIRED_FROM, ev.object(1));
                    h.set(field::ITEM_ACQUIRED, ev.object(0));
                    run(h, script::ON_ACQUIRE_ITEM);
                }
                0x14 => {
                    h.set(field::ITEM_LOST, ev.object(0));
                    h.set(field::ITEM_LOST_BY, e.caller);
                    run(h, script::ON_UNACQUIRE_ITEM);
                }
                0x20 => {
                    h.set(field::LAST_PLAYER_DYING, e.caller);
                    run(h, script::ON_PLAYER_DYING);
                }
                0x21 => {
                    h.set(field::LAST_SPAWN_BUTTON, e.caller);
                    run(h, script::ON_SPAWN_BUTTON_DOWN);
                }
                0x23 => {
                    h.set(field::LAST_RESTED, e.caller);
                    h.set(field::REST_EVENT, ev.integer(0) as u32);
                    run(h, script::ON_PLAYER_REST);
                }
                0x24 => {
                    if h.ask(Query::GameObjectIsCreature(e.caller)) != 0 {
                        h.call(Call::DeleteGameObject(e.caller));
                    }
                }
                0x25 => {
                    h.set(field::LEVELLING_UP, e.caller);
                    run(h, script::ON_PLAYER_LEVEL_UP);
                }
                0x26 => {
                    h.set(field::LAST_EQUIPPED, ev.object(0));
                    run(h, script::ON_EQUIP_ITEM);
                }
                _ => {}
            }
            if e.data.word != 0 {
                h.call(Call::FreeScriptEvent);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_activated_item_s_location_is_stored_as_the_x87_stores_it() {
        // returns the float in return value (fld); the handler stores it (fstp) and copies it
        // through the x87 again: a signalling NaN comes back quiet, a denormal unchanged.
        assert_eq!(super::super::x87_stored(0x7f80_0001), 0x7fc0_0001);
        assert_eq!(super::super::x87_stored(0x0000_0001), 0x0000_0001);
        assert_eq!(super::super::x87_stored(0xbf80_0000), 0xbf80_0000);
        let mut m = Mock::new(ME);
        let ev = ScriptEvent { kind: 0x12, floats: vec![f32::from_bits(0x7f80_0001), 2.5, -0.0], ..ScriptEvent::default() };
        event_handler(&mut m, &Event { kind: kind::SIGNAL_EVENT, caller: 1, data: Data::script(ev), day: 0, time: 0 });
        assert_eq!(field::ACTIVATED_LOCATION.map(|f| m.fields[&f]), [0x7fc0_0001, 2.5f32.to_bits(), 0x8000_0000]);
    }

    use super::*;
    use crate::ScriptEvent;
    use crate::handlers::Data;
    use crate::handlers::tests::Mock;

    const ME: u32 = 0x7f00_0002;

    fn signal(kind: u16, objects: Vec<u32>, integers: Vec<i32>, floats: Vec<f32>) -> Event {
        Event { kind: kind::SIGNAL_EVENT, caller: 0x20, data: Data::script(ScriptEvent { kind, objects, integers, floats, ..ScriptEvent::default() }), day: 8, time: 9 }
    }

    fn run(slot: u16) -> Call {
        Call::RunScript { script: Script::Slot(slot), object: ME }
    }

    #[test]
    fn each_script_event_runs_its_script() {
        // (type, the script) for the ones that only note the caller or nothing.
        let cases = [
            (0xa, Some(field::LAST_PLAYER_DIED), script::ON_PLAYER_DEATH),
            (0x10, None, script::ON_MODULE_START),
            (0x11, None, script::ON_MODULE_LOAD),
            (0x20, Some(field::LAST_PLAYER_DYING), script::ON_PLAYER_DYING),
            (0x21, Some(field::LAST_SPAWN_BUTTON), script::ON_SPAWN_BUTTON_DOWN),
            (0x25, Some(field::LEVELLING_UP), script::ON_PLAYER_LEVEL_UP),
        ];
        for (kind, f, slot) in cases {
            let mut m = Mock::new(ME);
            event_handler(&mut m, &signal(kind, vec![], vec![], vec![]));
            assert_eq!(m.calls, [run(slot), Call::FreeScriptEvent], "{kind:#x}");
            if let Some(f) = f {
                assert_eq!(m.fields[&f], 0x20, "{kind:#x}");
            }
        }
        assert_eq!((script::ON_PLAYER_LEVEL_UP, script::ON_EQUIP_ITEM), (0x138, 0x140));
    }

    #[test]
    fn heartbeat_user_defined_clients_and_items() {
        let mut m = Mock::new(ME);
        event_handler(&mut m, &signal(0, vec![], vec![], vec![]));
        event_handler(&mut m, &signal(0xb, vec![], vec![-5], vec![]));
        event_handler(&mut m, &signal(0xe, vec![0x30], vec![], vec![]));
        event_handler(&mut m, &signal(0xf, vec![0x31], vec![], vec![]));
        event_handler(&mut m, &signal(0x13, vec![0x40, 0x41], vec![], vec![]));
        event_handler(&mut m, &signal(0x14, vec![0x42], vec![], vec![]));
        event_handler(&mut m, &signal(0x23, vec![], vec![0x1ff], vec![]));
        event_handler(&mut m, &signal(0x26, vec![0x43], vec![], vec![]));
        let f = |x| m.fields[&x];
        assert_eq!((f(field::HEARTBEAT_DAY), f(field::HEARTBEAT_TIME), f(field::USER_DEFINED_EVENT)), (8, 9, (-5i32) as u32));
        assert_eq!((f(field::LAST_ENTERED), f(field::LAST_EXITED), f(field::ITEM_ACQUIRED), f(field::ITEM_ACQUIRED_FROM)), (0x30, 0x31, 0x40, 0x41));
        assert_eq!((f(field::ITEM_LOST), f(field::ITEM_LOST_BY), f(field::LAST_RESTED), f(field::LAST_EQUIPPED)), (0x42, 0x20, 0x20, 0x43));
        // The rest event's integer 0 is a byte (the Mock keeps what it's given; the hosts mask).
        assert_eq!(f(field::REST_EVENT), 0x1ff);
        let scripts: Vec<&Call> = m.calls.iter().filter(|c| matches!(c, Call::RunScript { .. })).collect();
        assert_eq!(
            scripts,
            [&run(0xd0), &run(0xd8), &run(0xf0), &run(0xf8), &run(0x108), &run(0x110), &run(0x130), &run(0x140)]
        );
    }

    #[test]
    fn an_item_activated_notes_its_objects_and_location() {
        let mut m = Mock::new(ME);
        event_handler(&mut m, &signal(0x12, vec![1, 2, 3, 4], vec![], vec![1.5, -2.25, 0.1]));
        let got: Vec<u32> = field::ACTIVATED.iter().chain(&field::ACTIVATED_LOCATION).map(|f| m.fields[f]).collect();
        assert_eq!(got, [1, 2, 3, 4, 1.5f32.to_bits(), (-2.25f32).to_bits(), 0.1f32.to_bits()]);
        assert_eq!(m.calls, [run(0x100), Call::FreeScriptEvent]);
    }

    #[test]
    fn a_creature_is_deleted_at_once() {
        let mut m = Mock::new(ME);
        m.answers.insert(Query::GameObjectIsCreature(0x20), 1);
        event_handler(&mut m, &signal(0x24, vec![], vec![], vec![]));
        assert_eq!(m.calls, [Call::DeleteGameObject(0x20), Call::FreeScriptEvent]);
        let mut m = Mock::new(ME);
        event_handler(&mut m, &signal(0x24, vec![], vec![], vec![]));
        assert_eq!(m.calls, [Call::FreeScriptEvent]);
    }
}
