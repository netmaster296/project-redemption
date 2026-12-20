//! CSWSEncounter::EventHandler: SIGNAL_EVENT only, then the event freed.

use super::{Call, Event, Field, Host, Script};
use crate::kind;

/// The encounter's fields.
pub mod field {
    use super::Field;
    /// GetEnteringObject, GetExitingObject.
    pub const LAST_ENTERED: Field = Field::word(0x320);
    pub const LAST_EXITED: Field = Field::word(0x324);
    /// GetUserDefinedEventNumber (the encounter keeps its own).
    pub const USER_DEFINED_EVENT: Field = Field::word(0x354);
}

/// Its five scripts from, in tsl-world's `encounter::SCRIPTS` order.
pub mod script {
    pub const ON_ENTERED: u16 = slot(0);
    pub const ON_EXIT: u16 = slot(1);
    pub const ON_HEARTBEAT: u16 = slot(2);
    pub const ON_EXHAUSTED: u16 = slot(3);
    pub const ON_USER_DEFINED: u16 = slot(4);

    pub const fn slot(i: u16) -> u16 {
        0x328 + 8 * i
    }
}

/// CSWSEncounter::EventHandler.
pub fn event_handler<H: Host + ?Sized>(h: &mut H, e: &Event) {
    if e.kind != kind::SIGNAL_EVENT {
        return;
    }
    let me = h.id();
    let run = |h: &mut H, slot: u16| {
        h.call(Call::RunScript { script: Script::Slot(slot), object: me });
    };
    let ev = e.data.event();
    match ev.kind {
        0xc => {
            h.set(field::LAST_ENTERED, ev.object(0));
            h.call(Call::EncounterEntered(ev.object(0)));
            run(h, script::ON_ENTERED);
        }
        0xd => {
            h.set(field::LAST_EXITED, ev.object(0));
            h.call(Call::EncounterExited);
            run(h, script::ON_EXIT);
        }
        0 => run(h, script::ON_HEARTBEAT),
        0x15 => run(h, script::ON_EXHAUSTED),
        0xb => {
            h.set(field::USER_DEFINED_EVENT, ev.integer(0) as u32);
            run(h, script::ON_USER_DEFINED);
        }
        _ => {}
    }
    if e.data.word != 0 {
        h.call(Call::FreeScriptEvent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScriptEvent;
    use crate::handlers::Data;
    use crate::handlers::tests::Mock;

    fn signal(kind: u16, objects: Vec<u32>, integers: Vec<i32>) -> Event {
        Event { kind: kind::SIGNAL_EVENT, caller: 0x20, data: Data::script(ScriptEvent { kind, objects, integers, ..ScriptEvent::default() }), day: 0, time: 0 }
    }

    #[test]
    fn each_script_event_runs_its_script() {
        let run = |slot| Call::RunScript { script: Script::Slot(slot), object: 0x90 };
        let mut m = Mock::new(0x90);
        event_handler(&mut m, &signal(0xc, vec![0x30], vec![]));
        assert_eq!(m.calls, [Call::EncounterEntered(0x30), run(0x328), Call::FreeScriptEvent]);
        assert_eq!(m.fields[&field::LAST_ENTERED], 0x30);
        let mut m = Mock::new(0x90);
        event_handler(&mut m, &signal(0xd, vec![0x31], vec![]));
        assert_eq!(m.calls, [Call::EncounterExited, run(0x330), Call::FreeScriptEvent]);
        assert_eq!(m.fields[&field::LAST_EXITED], 0x31);
        let mut m = Mock::new(0x90);
        event_handler(&mut m, &signal(0, vec![], vec![]));
        event_handler(&mut m, &signal(0x15, vec![], vec![]));
        event_handler(&mut m, &signal(0xb, vec![], vec![4000]));
        event_handler(&mut m, &signal(0x16, vec![], vec![]));
        assert_eq!(
            m.calls,
            [run(0x338), Call::FreeScriptEvent, run(0x340), Call::FreeScriptEvent, run(0x348), Call::FreeScriptEvent, Call::FreeScriptEvent]
        );
        assert_eq!(m.fields[&field::USER_DEFINED_EVENT], 4000);
        // Any other kind does nothing.
        let mut m = Mock::new(0x90);
        event_handler(&mut m, &Event { kind: kind::DESTROY_OBJECT, caller: 0x20, data: Data::none(), day: 0, time: 0 });
        assert!(m.calls.is_empty());
    }
}
