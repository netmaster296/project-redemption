use super::{Call, Event, Field, Host, Script, object};
use crate::kind;

/// CSWSWaypoint::EventHandler.
pub fn waypoint<H: Host + ?Sized>(h: &mut H, e: &Event) {
    if e.kind == kind::DESTROY_OBJECT && h.get(object::DESTROYABLE) != 0 {
        h.call(Call::Delete);
    }
}

/// The store's fields and script.
pub mod store_field {
    use super::Field;
    /// GetLastOpenedBy (the caller of the open event).
    pub const LAST_OPENER: Field = Field::word(0x27c);
    /// OnOpenStore.
    pub const ON_OPEN_STORE: u16 = 0x268;
}

/// CSWSStore::EventHandler.
pub fn store<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    match e.kind {
        kind::SIGNAL_EVENT => {
            // The type is read off the data before its null test (the game would fault on none).
            if e.data.event().kind == crate::script_event::OPEN_STORE {
                h.set(store_field::LAST_OPENER, e.caller);
                h.call(Call::RunScript { script: Script::Slot(store_field::ON_OPEN_STORE), object: me });
            }
            if e.data.word != 0 {
                h.call(Call::FreeScriptEvent);
            }
        }
        kind::TIMED_EVENT => {
            if e.data.word != 0 {
                h.call(Call::RunSituation { object: me });
            }
        }
        kind::DESTROY_OBJECT => {
            h.call(Call::Delete);
        }
        _ => {}
    }
}

/// The area of effect's fields and scripts.
pub mod aoe_field {
    use super::Field;
    /// GetEnteringObject, GetExitingObject.
    pub const LAST_ENTERED: Field = Field::word(0x290);
    pub const LAST_EXITED: Field = Field::word(0x294);
    /// Its four scripts from (OnHeartbeat, OnUserDefined, OnObjEnter, OnObjExit).
    pub const fn slot(i: u16) -> u16 {
        0x2a0 + 8 * i
    }
    pub const ON_ENTER: u16 = slot(2);
    pub const ON_EXIT: u16 = slot(3);
}

/// CSWSAreaOfEffectObject::EventHandler.
pub fn area_of_effect<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    match e.kind {
        kind::TIMED_EVENT => {
            if e.data.word != 0 {
                h.call(Call::RunSituation { object: me });
            }
        }
        kind::SIGNAL_EVENT => {
            let ev = e.data.event();
            match ev.kind {
                0xc => {
                    h.set(aoe_field::LAST_ENTERED, ev.object(0));
                    h.call(Call::RunScript { script: Script::Slot(aoe_field::ON_ENTER), object: me });
                }
                0xd => {
                    h.set(aoe_field::LAST_EXITED, ev.object(0));
                    h.call(Call::RunScript { script: Script::Slot(aoe_field::ON_EXIT), object: me });
                }
                _ => {}
            }
            if e.data.word != 0 {
                h.call(Call::FreeScriptEvent);
            }
        }
        kind::DESTROY_OBJECT if h.get(object::DESTROYABLE) != 0 => {
            h.call(Call::RemoveFromArea);
            h.call(Call::Delete);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ScriptEvent;
    use crate::handlers::tests::Mock;
    use crate::handlers::{Data, Event};

    fn event(kind: u32, data: Data) -> Event {
        Event { kind, caller: 0x20, data, day: 0, time: 0 }
    }

    fn signal(kind: u16, objects: Vec<u32>) -> Event {
        event(kind::SIGNAL_EVENT, Data::script(ScriptEvent { kind, objects, ..ScriptEvent::default() }))
    }

    #[test]
    fn a_waypoint_is_deleted_only_when_destroyable() {
        let mut m = Mock::new(0x80);
        waypoint(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
        assert!(m.calls.is_empty());
        m.fields.insert(object::DESTROYABLE, 1);
        waypoint(&mut m, &event(kind::SIGNAL_EVENT, Data::none()));
        waypoint(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
        assert_eq!(m.calls, [Call::Delete]);
    }

    #[test]
    fn a_store_opened_runs_on_open_store() {
        let mut m = Mock::new(0x81);
        store(&mut m, &signal(0x16, vec![]));
        assert_eq!(m.fields[&store_field::LAST_OPENER], 0x20);
        assert_eq!(m.calls, [Call::RunScript { script: Script::Slot(0x268), object: 0x81 }, Call::FreeScriptEvent]);
        // Any other signal is only freed; a destroy deletes it whatever says.
        let mut m = Mock::new(0x81);
        store(&mut m, &signal(0xb, vec![]));
        store(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
        store(&mut m, &event(kind::TIMED_EVENT, Data::word(0x500)));
        assert_eq!(m.calls, [Call::FreeScriptEvent, Call::Delete, Call::RunSituation { object: 0x81 }]);
    }

    #[test]
    fn an_area_of_effect_entered_and_exited() {
        let mut m = Mock::new(0x82);
        area_of_effect(&mut m, &signal(0xc, vec![0x30]));
        area_of_effect(&mut m, &signal(0xd, vec![0x31]));
        assert_eq!((m.fields[&aoe_field::LAST_ENTERED], m.fields[&aoe_field::LAST_EXITED]), (0x30, 0x31));
        assert_eq!(
            m.calls,
            [
                Call::RunScript { script: Script::Slot(0x2b0), object: 0x82 },
                Call::FreeScriptEvent,
                Call::RunScript { script: Script::Slot(0x2b8), object: 0x82 },
                Call::FreeScriptEvent
            ]
        );
        let mut m = Mock::new(0x82);
        m.fields.insert(object::DESTROYABLE, 1);
        area_of_effect(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
        assert_eq!(m.calls, [Call::RemoveFromArea, Call::Delete]);
    }
}
