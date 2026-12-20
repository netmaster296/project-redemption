//! CSWSTrigger::EventHandler.
//!
//! The event's CScriptEvent is freed after any SIGNAL_EVENT.
//!
//! A transition entered by a creature while the in-game GUI isn't busy, in an
//! area, linked to a module:
//! - no transition pending in the area: only the player character or the
//! party's leader goes on. A party not together runs k_trg_transfail on the creature
//! otherwise the trigger posts itself the entered event again 500 ms on (its object 0 and
//! integer 0 the event's, integer 1 the area's next transition id), the screen fades
//! (StartGlobalFade) and the area notes the transition pending with that id; the server
//! pauses (SetPauseState(2, 0)).
//! - that event coming back (its integer 1 the pending id): a living creature (not a party
//! member at 0 hit points or below) moves the game to the module (the
//! module, the waypoint ); a dead or dying one takes the fade down instead
//! either way nothing is pending any more.
//! - no creature or the GUI busy: nothing is pending any more.

use super::{Call, Event, Field, Host, NewEvent, Query, Script, empty_or_default, object};
use crate::kind;

/// The trigger's fields the handler reads and writes.
pub mod field {
    use super::Field;
    /// The waypoint's tag and the module a transition leads to (CExoStrings).
    pub const LINKED_TO: u16 = 0x270;
    pub const LINKED_TO_MODULE: u16 = 0x278;
    /// GetEnteringObject / GetClickingObject.
    pub const LAST_ENTERED: Field = Field::word(0x2dc);
    /// GetExitingObject.
    pub const LAST_EXITED: Field = Field::word(0x2e0);
    /// GetLastDisarmed.
    pub const LAST_DISARMED: Field = Field::word(0x2e4);
    /// Set: an area transition.
    pub const IS_TRANSITION: Field = Field::word(0x2f4);
    /// Set: a trap.
    pub const IS_TRAP: Field = Field::word(0x2fc);
    /// The loading screen a transition shows.
    pub const LOAD_SCREEN_ID: Field = Field::short(0x348);
}

pub mod script {
    pub const HEARTBEAT: u16 = slot(0);
    pub const ON_ENTER: u16 = slot(1);
    pub const ON_EXIT: u16 = slot(2);
    pub const USER_DEFINED: u16 = slot(3);
    pub const TRAP_TRIGGERED: u16 = slot(4);
    pub const ON_DISARM: u16 = slot(5);
    pub const ON_CLICK: u16 = slot(6);

    pub const fn slot(i: u16) -> u16 {
        0x284 + 8 * i
    }
}

/// The transition's module move takes 500 ms to come back.
pub const TRANSITION_DELAY_MS: u32 = 500;
/// The script a transition runs when the party isn't together.
pub const PARTY_APART: &str = "k_trg_transfail";
/// A transition's OnClick when it has none.
pub const DEFAULT_CLICK: &str = "NW_G0_Transition";

/// CSWSTrigger::EventHandler.
pub fn event_handler<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    match e.kind {
        kind::TIMED_EVENT => {
            if e.data.word != 0 {
                h.call(Call::RunSituation { object: me });
            }
        }
        kind::DESTROY_OBJECT => {
            if h.get(object::DESTROYABLE) != 0 {
                h.call(Call::RemoveFromArea);
                h.call(Call::Delete);
            }
        }
        kind::SIGNAL_EVENT => {
            let ev = e.data.event();
            match ev.kind {
                0xc => {
                    entered(h, &ev);
                    h.call(Call::SetFadeOutTime(1));
                }
                0xd => {
                    h.set(field::LAST_EXITED, ev.object(0));
                    h.call(Call::RunScript { script: Script::Slot(script::ON_EXIT), object: me });
                }
                0xb => {
                    h.set(object::USER_DEFINED_EVENT, ev.integer(0) as u32);
                    h.call(Call::RunScript { script: Script::Slot(script::USER_DEFINED), object: me });
                }
                0x18 => {
                    h.set(field::LAST_DISARMED, e.caller);
                    h.call(Call::RunScript { script: Script::Slot(script::ON_DISARM), object: me });
                }
                0x1e => clicked(h, &ev),
                _ => {}
            }
            if e.data.word != 0 {
                h.call(Call::FreeScriptEvent);
            }
        }
        _ => {}
    }
}

fn entered<H: Host + ?Sized>(h: &mut H, ev: &crate::ScriptEvent) {
    let me = h.id();
    let integer = ev.integer(0);
    h.set(field::LAST_ENTERED, ev.object(0));
    let creature = ev.object(0);
    let is_creature = h.ask(Query::IsCreature(creature)) != 0;
    if h.get(field::IS_TRANSITION) == 0 {
        if h.get(field::IS_TRAP) == 0 {
            h.call(Call::RunScript { script: Script::Slot(script::ON_ENTER), object: me });
        } else {
            h.call(Call::TrapEntered { integer });
        }
        return;
    }
    let in_area = h.ask(Query::InArea) != 0;
    if !is_creature || h.ask(Query::GuiBusy) != 0 {
        if in_area {
            h.call(Call::SetTransitionPending { pending: 0, id: 0 });
        }
        return;
    }
    if !in_area || h.text(field::LINKED_TO_MODULE).is_empty() {
        return;
    }
    if h.ask(Query::TransitionPending) != 0 {
        let pending = h.ask(Query::TransitionId) as u8;
        if ev.integer(1) != pending as i32 {
            return;
        }
        if dead_or_dying(h, creature) {
            h.call(Call::EndFade);
        } else {
            h.call(Call::MoveToModule { module: field::LINKED_TO_MODULE, waypoint: field::LINKED_TO });
        }
        h.call(Call::SetTransitionPending { pending: 0, id: 0 });
        return;
    }
    if h.ask(Query::CreatureIsPc(creature)) == 0 && h.ask(Query::PartyLeader(creature)) == 0 {
        return;
    }
    if h.ask(Query::PartyTogether) == 0 {
        h.call(Call::RunScript { script: Script::Named(PARTY_APART), object: creature });
        return;
    }
    let id = h.call(Call::NextTransitionId) as u8;
    let event = NewEvent::new(0xc).object(0, ev.object(0)).integer(0, integer).integer(1, id as i32);
    h.call(Call::AddEvent { days: 0, ms: TRANSITION_DELAY_MS, caller: me, object: me, kind: kind::SIGNAL_EVENT, event: Some(event) });
    h.call(Call::StartFade);
    h.call(Call::SetTransitionPending { pending: 1, id });
    h.call(Call::Pause);
}

/// GetDead, or a party member at 0 hit points or below.
pub(crate) fn dead_or_dying<H: Host + ?Sized>(h: &mut H, creature: u32) -> bool {
    if h.ask(Query::Dead(creature)) != 0 {
        return true;
    }
    h.ask(Query::PartyMember(creature)) != 0 && (h.ask(Query::HitPoints(creature)) as i16) < 1
}

fn clicked<H: Host + ?Sized>(h: &mut H, ev: &crate::ScriptEvent) {
    let me = h.id();
    h.set(field::LAST_ENTERED, ev.object(0));
    if empty_or_default(&h.text(script::ON_CLICK)) && h.get(field::IS_TRANSITION) == 1 {
        h.call(Call::SetScript { slot: script::ON_CLICK, text: DEFAULT_CLICK });
    }
    let player = ev.object(0);
    if h.ask(Query::IsPlayer(player)) != 0 {
        let screen = h.get(field::LOAD_SCREEN_ID) as u16;
        if screen != 0 {
            h.call(Call::SetAreaTransitionBmp { player, id: screen });
        }
    }
    h.call(Call::RunScript { script: Script::Slot(script::ON_CLICK), object: me });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::tests::Mock;
    use crate::handlers::{Data, Event};
    use crate::ScriptEvent;

    fn signal(kind: u16, objects: Vec<u32>, integers: Vec<i32>) -> Event {
        Event { kind: kind::SIGNAL_EVENT, caller: 0x10, data: Data::script(ScriptEvent { kind, objects, integers, ..ScriptEvent::default() }), day: 1, time: 2 }
    }

    #[test]
    fn an_ordinary_trigger_runs_its_on_enter_and_frees_the_event() {
        let mut m = Mock::new(0x50);
        event_handler(&mut m, &signal(0xc, vec![0x20], vec![1]));
        assert_eq!(m.fields[&field::LAST_ENTERED], 0x20);
        assert_eq!(m.calls, [Call::RunScript { script: Script::Slot(script::ON_ENTER), object: 0x50 }, Call::SetFadeOutTime(1), Call::FreeScriptEvent]);
    }

    #[test]
    fn a_transition_with_the_party_together_posts_its_event_and_pauses() {
        let mut m = Mock::new(0x50);
        m.fields.insert(field::IS_TRANSITION, 1);
        m.answers.insert(Query::IsCreature(0x20), 1);
        m.answers.insert(Query::InArea, 1);
        m.texts.insert(field::LINKED_TO_MODULE, b"201tel".to_vec());
        m.answers.insert(Query::CreatureIsPc(0x20), 1);
        m.answers.insert(Query::PartyTogether, 1);
        m.next_transition = 7;
        event_handler(&mut m, &signal(0xc, vec![0x20], vec![3]));
        let event = NewEvent::new(0xc).object(0, 0x20).integer(0, 3).integer(1, 7);
        assert_eq!(
            m.calls,
            [
                Call::NextTransitionId,
                Call::AddEvent { days: 0, ms: 500, caller: 0x50, object: 0x50, kind: 10, event: Some(event) },
                Call::StartFade,
                Call::SetTransitionPending { pending: 1, id: 7 },
                Call::Pause,
                Call::SetFadeOutTime(1),
                Call::FreeScriptEvent
            ]
        );
        // The event coming back moves the game to the module.
        let mut m2 = Mock::new(0x50);
        m2.fields.insert(field::IS_TRANSITION, 1);
        m2.answers.insert(Query::IsCreature(0x20), 1);
        m2.answers.insert(Query::InArea, 1);
        m2.texts.insert(field::LINKED_TO_MODULE, b"201tel".to_vec());
        m2.answers.insert(Query::TransitionPending, 1);
        m2.answers.insert(Query::TransitionId, 7);
        event_handler(&mut m2, &signal(0xc, vec![0x20], vec![3, 7]));
        assert_eq!(m2.calls[..2], [Call::MoveToModule { module: 0x278, waypoint: 0x270 }, Call::SetTransitionPending { pending: 0, id: 0 }]);
    }

    #[test]
    fn a_transition_click_defaults_its_script() {
        let mut m = Mock::new(0x50);
        m.fields.insert(field::IS_TRANSITION, 1);
        m.texts.insert(script::ON_CLICK, b"default".to_vec());
        m.answers.insert(Query::IsPlayer(0x20), 1);
        m.fields.insert(field::LOAD_SCREEN_ID, 12);
        event_handler(&mut m, &signal(0x1e, vec![0x20], vec![]));
        assert_eq!(
            m.calls,
            [
                Call::SetScript { slot: script::ON_CLICK, text: DEFAULT_CLICK },
                Call::SetAreaTransitionBmp { player: 0x20, id: 12 },
                Call::RunScript { script: Script::Slot(script::ON_CLICK), object: 0x50 },
                Call::FreeScriptEvent
            ]
        );
    }
}
