//! The area's event handler, : UpdateState hands an area's events to it on the
//! area's AsSWSArea.

use super::{Call, Event, Field, Host, KIND_UNSET, NewEvent, Query, Script};
use crate::kind;

/// The area's fields (CSWSArea, the AsSWSArea pointer's offsets).
pub mod field {
    use super::Field;
    /// The area's id (the object's +4).
    pub const ID: Field = Field::word(0x124);
    /// The last heartbeat's day and time.
    pub const HEARTBEAT_DAY: Field = Field::word(0x140);
    pub const HEARTBEAT_TIME: Field = Field::word(0x144);
    /// GetEnteringObject, GetExitingObject, GetUserDefinedEventNumber.
    pub const LAST_ENTERED: Field = Field::word(0x1d8);
    pub const LAST_EXITED: Field = Field::word(0x1dc);
    pub const USER_DEFINED_EVENT: Field = Field::word(0x1e0);
    /// A transition pending and its id (a byte).
    pub const TRANSITION_PENDING: Field = Field::word(0x2f8);
    pub const TRANSITION_ID: Field = Field::byte(0x2fd);
}

/// The area's four scripts from.
pub mod script {
    pub const ON_HEARTBEAT: u16 = slot(0);
    pub const ON_USER_DEFINED: u16 = slot(1);
    pub const ON_ENTER: u16 = slot(2);
    pub const ON_EXIT: u16 = slot(3);

    pub const fn slot(i: u16) -> u16 {
        0x168 + 8 * i
    }
}

/// The effect type the area applies.
pub const AREA_EFFECT_TYPE: u16 = 0x1e;
/// The transition's event comes back 500 ms on.
pub const TRANSITION_DELAY_MS: u32 = 500;
/// How many of the transition event's strings are copied and handed on.
pub const TRANSITION_STRINGS: usize = 8;

pub fn event_handler<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    match e.kind {
        kind::TIMED_EVENT => {
            if e.data.word != 0 {
                h.call(Call::RunSituation { object: me });
            }
        }
        kind::SPAWN_BODY_BAG => {
            let placeable = e.data.at(0);
            if e.data.word != 0 && h.ask(Query::IsPlaceable(placeable)) != 0 {
                let position = [e.data.at(1), e.data.at(2), e.data.at(3)];
                h.call(Call::AddPlaceableToArea { placeable, position });
                if h.ask(Query::PlaceableMesh(placeable)) != 0 {
                    h.call(Call::BodyBagCollision { placeable, position });
                }
            }
        }
        kind::APPLY_EFFECT => {
            if e.data.word != 0 && e.data.short(8) == AREA_EFFECT_TYPE {
                let position = [h.ask(Query::EffectFloat(0)), h.ask(Query::EffectFloat(1)), h.ask(Query::EffectFloat(2))];
                h.call(Call::AreaApplyEffect { position });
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
                0xb => {
                    h.set(field::USER_DEFINED_EVENT, ev.integer(0) as u32);
                    run(h, script::ON_USER_DEFINED);
                }
                0xc => {
                    h.set(field::LAST_ENTERED, e.caller);
                    let saved = h.ask(Query::LoadFromSaveGame);
                    h.call(Call::SetLoadFromSaveGame(ev.integer(0) as u32));
                    run(h, script::ON_ENTER);
                    h.call(Call::SetLoadFromSaveGame(saved));
                }
                0xd => {
                    h.set(field::LAST_EXITED, e.caller);
                    run(h, script::ON_EXIT);
                }
                _ => {}
            }
            if e.data.word != 0 {
                h.call(Call::FreeScriptEvent);
            }
        }
        kind::AREA_TRANSITION => {
            let ev = e.data.event();
            if h.get(field::TRANSITION_PENDING) == 0 {
                let id = h.call(Call::NextTransitionId) as u8;
                let mut event = NewEvent::new(KIND_UNSET).integer(0, id as i32);
                for i in 0..TRANSITION_STRINGS {
                    event = event.string(i as u32, ev.string(i));
                }
                h.call(Call::AddEvent { days: 0, ms: TRANSITION_DELAY_MS, caller: me, object: me, kind: kind::AREA_TRANSITION, event: Some(event) });
                h.call(Call::StartFade);
                h.call(Call::SetTransitionPending { pending: 1, id });
            } else {
                let pending = h.get(field::TRANSITION_ID) as u8;
                if ev.integer(0) as u32 == pending as u32 {
                    h.call(Call::TransitionMove((0..TRANSITION_STRINGS).map(|i| ev.string(i).to_vec()).collect()));
                    h.call(Call::SetTransitionPending { pending: 0, id: 0 });
                }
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
    use super::*;
    use crate::ScriptEvent;
    use crate::handlers::Data;
    use crate::handlers::tests::Mock;

    const ME: u32 = 0x7f00_0001;

    fn event(kind: u32, caller: u32, data: Data) -> Event {
        Event { kind, caller, data, day: 5, time: 6 }
    }

    fn signal(kind: u16, integers: Vec<i32>) -> Event {
        event(kind::SIGNAL_EVENT, 0x20, Data::script(ScriptEvent { kind, integers, ..ScriptEvent::default() }))
    }

    fn run(slot: u16) -> Call {
        Call::RunScript { script: Script::Slot(slot), object: ME }
    }

    #[test]
    fn the_script_events() {
        let mut m = Mock::new(ME);
        event_handler(&mut m, &signal(0, vec![]));
        assert_eq!((m.fields[&field::HEARTBEAT_DAY], m.fields[&field::HEARTBEAT_TIME]), (5, 6));
        event_handler(&mut m, &signal(0xb, vec![2001]));
        event_handler(&mut m, &signal(0xd, vec![]));
        assert_eq!((m.fields[&field::USER_DEFINED_EVENT], m.fields[&field::LAST_EXITED]), (2001, 0x20));
        assert_eq!(m.calls, [run(0x168), Call::FreeScriptEvent, run(0x170), Call::FreeScriptEvent, run(0x180), Call::FreeScriptEvent]);
    }

    #[test]
    fn entered_runs_on_enter_with_the_event_s_load_from_save() {
        let mut m = Mock::new(ME);
        m.answers.insert(Query::LoadFromSaveGame, 0);
        event_handler(&mut m, &signal(0xc, vec![1]));
        assert_eq!(m.fields[&field::LAST_ENTERED], 0x20);
        assert_eq!(m.calls, [Call::SetLoadFromSaveGame(1), run(0x178), Call::SetLoadFromSaveGame(0), Call::FreeScriptEvent]);
    }

    #[test]
    fn a_body_bag_goes_into_the_area_with_its_box() {
        let data = Data { word: 0x600, script: None, words: vec![0x44, 1, 2, 3] };
        let mut m = Mock::new(ME);
        m.answers.insert(Query::IsPlaceable(0x44), 1);
        m.answers.insert(Query::PlaceableMesh(0x44), 1);
        event_handler(&mut m, &event(kind::SPAWN_BODY_BAG, 0x20, data.clone()));
        assert_eq!(m.calls, [Call::AddPlaceableToArea { placeable: 0x44, position: [1, 2, 3] }, Call::BodyBagCollision { placeable: 0x44, position: [1, 2, 3] }]);
        // No mesh: no box; not a placeable: nothing.
        let mut m = Mock::new(ME);
        m.answers.insert(Query::IsPlaceable(0x44), 1);
        event_handler(&mut m, &event(kind::SPAWN_BODY_BAG, 0x20, data.clone()));
        assert_eq!(m.calls.len(), 1);
        let mut m = Mock::new(ME);
        event_handler(&mut m, &event(kind::SPAWN_BODY_BAG, 0x20, data));
        assert!(m.calls.is_empty());
    }

    #[test]
    fn only_an_effect_of_type_0x1e_is_applied() {
        let mut m = Mock::new(ME);
        for i in 0..3u8 {
            m.answers.insert(Query::EffectFloat(i), (i as f32 + 0.5).to_bits());
        }
        event_handler(&mut m, &event(kind::APPLY_EFFECT, 0x20, Data { word: 0x700, script: None, words: vec![0, 0, 0x1e] }));
        event_handler(&mut m, &event(kind::APPLY_EFFECT, 0x20, Data { word: 0x700, script: None, words: vec![0, 0, 0x28] }));
        assert_eq!(m.calls, [Call::AreaApplyEffect { position: [0.5f32.to_bits(), 1.5f32.to_bits(), 2.5f32.to_bits()] }]);
    }

    #[test]
    fn a_transition_posts_itself_then_moves_the_module() {
        let strings: Vec<Vec<u8>> = ["301nar", "wp_from_tel", "", "", "", "", "", "x"].iter().map(|s| s.as_bytes().to_vec()).collect();
        let data = || Data::script(ScriptEvent { kind: 0, integers: vec![0], strings: strings.clone(), ..ScriptEvent::default() });
        let mut m = Mock::new(ME);
        m.next_transition = 9;
        event_handler(&mut m, &event(kind::AREA_TRANSITION, ME, data()));
        let mut posted = NewEvent::new(KIND_UNSET).integer(0, 9);
        for (i, s) in strings.iter().enumerate() {
            posted = posted.string(i as u32, s);
        }
        assert_eq!(
            m.calls,
            [
                Call::NextTransitionId,
                Call::AddEvent { days: 0, ms: 500, caller: ME, object: ME, kind: 26, event: Some(posted) },
                Call::StartFade,
                Call::SetTransitionPending { pending: 1, id: 9 },
                Call::FreeScriptEvent,
            ]
        );
        // The event back, with the pending id: the move.
        let mut m = Mock::new(ME);
        m.fields.insert(field::TRANSITION_PENDING, 1);
        m.fields.insert(field::TRANSITION_ID, 9);
        let back = Data::script(ScriptEvent { kind: 0, integers: vec![9], strings: strings.clone(), ..ScriptEvent::default() });
        event_handler(&mut m, &event(kind::AREA_TRANSITION, ME, back));
        assert_eq!(m.calls, [Call::TransitionMove(strings.clone()), Call::SetTransitionPending { pending: 0, id: 0 }, Call::FreeScriptEvent]);
        // Another id: nothing but the free.
        let mut m = Mock::new(ME);
        m.fields.insert(field::TRANSITION_PENDING, 1);
        m.fields.insert(field::TRANSITION_ID, 8);
        event_handler(&mut m, &event(kind::AREA_TRANSITION, ME, data()));
        assert_eq!(m.calls, [Call::FreeScriptEvent]);
    }
}
