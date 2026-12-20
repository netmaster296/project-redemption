//! CSWSPlaceable::EventHandler.
//!
//! Unlike the door's, the placeable's disarm attempt divides the Demolitions rank by 20 (idiv
//! 0x14, not 2), a success only unlocks it ( = 0 and a 0x1d event: no open, no message
//! in the window), and a one-shot trap going off deletes its trap trigger before the trap's
//! list is emptied.

use super::door::{FEEDBACK_TRAP, FRIENDLY, TRAP_IMMUNE_FEAT, conversation, feedback, melee_attacked, spell_cast_at};
use super::{Call, Event, Field, Host, Message, NewEvent, Query, Script, empty_or_default, object};
use crate::{INVALID, ScriptEvent, kind};

/// The placeable's fields the handler reads and writes.
pub mod field {
    use super::Field;
    /// CSWSObject's spell fields a spell's impact writes (tsl-combat cast.rs names them for a
    /// creature): the spell being cast, the target's location, the target, the spell
    /// the record's (the cost).
    pub const CASTING: Field = Field::word(0x170);
    pub const LOCATION: [Field; 3] = [Field::word(0x1d4), Field::word(0x1d8), Field::word(0x1dc)];
    pub const TARGET: Field = Field::word(0x1e0);
    pub const SPELL: Field = Field::word(0x1e4);
    pub const COST: Field = Field::word(0x208);
    /// GetLastDisturbed and the disturbance's type and item (OnInvDisturbed).
    pub const LAST_DISTURBED: Field = Field::word(0x188);
    pub const DISTURBED_ITEM: Field = Field::word(0x198);
    pub const DISTURB_TYPE: Field = Field::word(0x19c);
    /// The placeable's faction (LoadPlaceable's "Faction").
    pub const FACTION: Field = Field::word(0x27c);
    /// "Locked".
    pub const LOCKED: Field = Field::word(0x2a0);
    /// "TrapFlag", "TrapOneShot".
    pub const TRAP_FLAG: Field = Field::word(0x2c8);
    pub const TRAP_ONE_SHOT: Field = Field::word(0x2d8);
    pub const TRAP_LIST: u16 = 0x370;
    pub const TRAP_LIST_COUNT: Field = Field::word(0x374);
    /// "Useable".
    pub const USEABLE: Field = Field::word(0x380);
    /// The last heartbeat's day and time.
    pub const HEARTBEAT_DAY: Field = Field::word(0x3a0);
    pub const HEARTBEAT_TIME: Field = Field::word(0x3a4);
    /// GetLastOpenedBy, GetLastClosedBy, GetLastUsedBy.
    pub const LAST_OPENED: Field = Field::word(0x3a8);
    pub const LAST_CLOSED: Field = Field::word(0x3ac);
    pub const LAST_USED: Field = Field::word(0x3b0);
    /// The last to work the trap or fail to open the placeable.
    pub const LAST_TRAP_USER: Field = Field::word(0x3b4);
    /// GetLastDisarmed, GetLastLocked, GetLastUnlocked.
    pub const LAST_DISARMED: Field = Field::word(0x3b8);
    pub const LAST_LOCKED: Field = Field::word(0x3bc);
    pub const LAST_UNLOCKED: Field = Field::word(0x3c0);
    /// SetEffectSpellId's field.
    pub const EFFECT_SPELL: Field = Field::word(0x3e0);
    /// The trap's trigger (a CSWSTrigger pointer).
    pub const TRAP_TRIGGER: u16 = 0x4ac;
}

/// The placeable's scripts: seventeen CExoStrings from, in tsl-world's
/// `placeable::SCRIPTS` order.
pub mod script {
    pub const ON_CLOSED: u16 = slot(0);
    pub const ON_DAMAGED: u16 = slot(1);
    pub const ON_DEATH: u16 = slot(2);
    pub const ON_DISARM: u16 = slot(3);
    pub const ON_HEARTBEAT: u16 = slot(4);
    pub const ON_INV_DISTURBED: u16 = slot(5);
    pub const ON_LOCK: u16 = slot(6);
    pub const ON_MELEE_ATTACKED: u16 = slot(7);
    pub const ON_OPEN: u16 = slot(8);
    pub const ON_SPELL_CAST_AT: u16 = slot(9);
    pub const ON_TRAP_TRIGGERED: u16 = slot(10);
    pub const ON_UNLOCK: u16 = slot(11);
    pub const ON_USED: u16 = slot(12);
    pub const ON_USER_DEFINED: u16 = slot(13);
    pub const ON_DIALOG: u16 = slot(14);
    pub const ON_END_DIALOGUE: u16 = slot(15);
    pub const ON_FAIL_TO_OPEN: u16 = slot(16);

    pub const fn slot(i: u16) -> u16 {
        0x2e4 + 8 * i
    }
}

/// A conversation's default script (an empty or "default" OnDialog).
pub const DEFAULT_DIALOGUE: &str = "k_hen_dialogue01";
/// The animation a dying placeable plays.
pub const DEATH_ANIMATION: u32 = 0x2758;
/// The trap trigger types whose client object is lowered on a disarm (3..=5).
pub const SUNK_TRAP_TYPES: std::ops::RangeInclusive<u8> = 3..=5;
/// CSWSPlaceable::EventHandler.
pub fn event_handler<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    match e.kind {
        kind::FEEDBACK_MESSAGE => feedback(h, e),
        kind::ON_MELEE_ATTACKED => melee_attacked(h, e, script::ON_MELEE_ATTACKED, field::TRAP_FLAG),
        kind::ACQUIRE_ITEM => {
            if h.ask(Query::IsItem(e.caller)) != 0 {
                h.call(Call::AcquireItem(e.caller));
            }
        }
        kind::SIGNAL_EVENT => {
            let ev = e.data.event();
            signal(h, e, &ev);
            if e.data.word != 0 {
                h.call(Call::FreeScriptEvent);
            }
        }
        kind::DESTROY_OBJECT => {
            h.call(Call::ClosePlaceable);
            h.call(Call::SpawnBodyBag);
            h.call(Call::RemoveFromArea);
            h.call(Call::Delete);
        }
        kind::REMOVE_FROM_AREA => {
            h.call(Call::RemoveFromArea);
        }
        kind::APPLY_EFFECT => {
            if e.data.word != 0 {
                h.call(Call::ApplyEffect { flag: 0 });
            }
        }
        kind::REMOVE_EFFECT => {
            if e.data.word != 0 {
                h.call(Call::RemoveEffectById(e.data.at(0), e.data.at(1)));
            }
        }
        kind::PLAY_ANIMATION => {
            if e.data.word != 0 && h.ask(Query::OwnDead) == 0 {
                h.call(Call::SetAnimation(e.data.word));
            }
        }
        kind::TIMED_EVENT => {
            if e.data.word != 0 {
                h.call(Call::RunSituation { object: me });
            }
        }
        kind::SPELL_IMPACT => {
            if e.data.word != 0 && e.data.at(1) == e.caller {
                impact(h, e);
            }
            h.call(Call::FreeData);
        }
        kind::OPEN_OBJECT if e.data.word != 0 => {
            h.call(Call::OpenInventory(e.data.at(0)));
            h.call(Call::FreeData);
        }
        _ => {}
    }
}

/// A spell's impact on the placeable (its record: +0 the spell, +4 the caster, +8 the target
/// the location, the impact script, the cost).
fn impact<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    let d = &e.data;
    h.set(field::SPELL, d.at(0));
    h.set(field::TARGET, d.at(2));
    for (i, &f) in field::LOCATION.iter().enumerate() {
        h.set(f, d.at(4 + i));
    }
    h.set(field::COST, d.at(0xb));
    let target = d.at(2);
    // GetGameObject's success code and a type above the area's; then the two GetAreas.
    if target != INVALID && h.ask(Query::InSameArea(target)) != 0 {
        for i in 0..3u8 {
            let v = h.ask(Query::Position(target, i));
            h.set(field::LOCATION[i as usize], v);
        }
    }
    h.call(Call::SetEffectSpellId(d.at(0)));
    h.set(field::CASTING, d.at(0));
    h.call(Call::RunScript { script: Script::Data, object: me });
    h.call(Call::SetEffectSpellId(u32::MAX));
}

fn signal<H: Host + ?Sized>(h: &mut H, e: &Event, ev: &ScriptEvent) {
    let me = h.id();
    let run = |h: &mut H, slot: u16| {
        h.call(Call::RunScript { script: Script::Slot(slot), object: me });
    };
    match ev.kind {
        0 => {
            h.set(field::HEARTBEAT_DAY, e.day);
            h.set(field::HEARTBEAT_TIME, e.time);
            run(h, script::ON_HEARTBEAT);
        }
        2 => {
            spell_cast_at(h, ev);
            run(h, script::ON_SPELL_CAST_AT);
        }
        4 => {
            h.set(object::LAST_DAMAGER, e.caller);
            h.call(Call::SetLastHostileActor(e.caller));
            run(h, script::ON_DAMAGED);
        }
        7 => {
            conversation(h, e, ev);
            if empty_or_default(&h.text(script::ON_DIALOG)) {
                h.call(Call::SetScript { slot: script::ON_DIALOG, text: DEFAULT_DIALOGUE });
            }
            run(h, script::ON_DIALOG);
        }
        0xa => {
            h.call(Call::SetAnimation(DEATH_ANIMATION));
            h.set(object::LAST_KILLER, e.caller);
            run(h, script::ON_DEATH);
        }
        0xb => {
            h.set(object::USER_DEFINED_EVENT, ev.integer(0) as u32);
            run(h, script::ON_USER_DEFINED);
        }
        0x16 => {
            h.set(field::LAST_OPENED, e.caller);
            run(h, script::ON_OPEN);
        }
        0x17 => {
            h.set(field::LAST_CLOSED, e.caller);
            run(h, script::ON_CLOSED);
        }
        0x18 => {
            if h.get(field::TRAP_FLAG) != 0 {
                h.set(field::TRAP_FLAG, 0);
                h.set(field::LAST_DISARMED, e.caller);
                run(h, script::ON_DISARM);
            }
            if h.get(field::TRAP_LIST_COUNT) as i32 > 0 {
                h.call(Call::ClearList(field::TRAP_LIST));
            }
        }
        0x19 => {
            if h.get(field::USEABLE) != 0 {
                h.set(field::LAST_USED, e.caller);
                run(h, script::ON_USED);
            }
        }
        0x1a => trap_or_disarm(h, e, ev),
        0x1b => {
            h.set(field::LAST_DISTURBED, e.caller);
            h.set(field::DISTURB_TYPE, ev.integer(0) as u32);
            h.set(field::DISTURBED_ITEM, ev.object(0));
            run(h, script::ON_INV_DISTURBED);
        }
        0x1c => {
            h.set(field::LAST_LOCKED, e.caller);
            run(h, script::ON_LOCK);
        }
        0x1d => {
            h.set(field::LAST_UNLOCKED, e.caller);
            run(h, script::ON_UNLOCK);
        }
        0x22 => {
            h.set(field::LAST_TRAP_USER, e.caller);
            run(h, script::ON_FAIL_TO_OPEN);
        }
        _ => {}
    }
}

/// The trap's list emptied when it holds anything.
fn clear_trap_list<H: Host + ?Sized>(h: &mut H) {
    if h.get(field::TRAP_LIST_COUNT) as i32 > 0 {
        h.call(Call::ClearList(field::TRAP_LIST));
    }
}

/// The trap trigger, when there is one, deleted (a disarm first lowers a type 3..=5
/// trap's visual).
fn delete_trap_trigger<H: Host + ?Sized>(h: &mut H, lower: bool) {
    if h.get(Field::word(field::TRAP_TRIGGER)) == 0 {
        return;
    }
    if lower && SUNK_TRAP_TYPES.contains(&(h.ask(Query::TrapTriggerType(field::TRAP_TRIGGER)) as u8)) {
        h.call(Call::LowerTrapVisual(field::TRAP_TRIGGER));
    }
    h.call(Call::DeleteTrapTrigger(field::TRAP_TRIGGER));
}

/// The script event 0x1a: integers 2 set and 1 clear, a disarm attempt (its roll integer 3);
/// otherwise the trap goes off on the caller (integer 0 set: even on a friend).
fn trap_or_disarm<H: Host + ?Sized>(h: &mut H, e: &Event, ev: &ScriptEvent) {
    let me = h.id();
    let (forced, not_disarm, disarm) = (ev.integer(0), ev.integer(1), ev.integer(2));
    let creature = h.ask(Query::IsCreature(e.caller)) != 0;
    if disarm != 0 && not_disarm == 0 {
        if h.get(field::TRAP_FLAG) == 0 {
            return;
        }
        let rank = h.ask(Query::SkillRank(e.caller, super::door::DEMOLITIONS)) as u8 as i8 as i32;
        let total = (rank / 20 + 20).wrapping_add(ev.integer(3));
        let dc = h.ask(Query::DisarmDc) as u8 as i32;
        if total >= dc {
            h.set(field::LOCKED, 0);
            // The caller is the creature's own id (+4): a disarm is a creature's action.
            h.call(Call::AddEvent { days: 0, ms: 0, caller: e.caller, object: me, kind: kind::SIGNAL_EVENT, event: Some(NewEvent::new(0x1d)) });
        }
        if creature {
            h.call(Call::Feedback { creature: e.caller, message: FEEDBACK_TRAP, data: Message::None });
        }
        h.set(field::LAST_TRAP_USER, e.caller);
        h.set(field::TRAP_FLAG, 0);
        h.call(Call::RemoveFromTrapList);
        clear_trap_list(h);
        delete_trap_trigger(h, true);
        return;
    }
    if creature && h.ask(Query::Feat(e.caller, TRAP_IMMUNE_FEAT)) != 0 {
        return;
    }
    if forced == 0 && (h.ask(Query::Reputation(e.caller)) as i32 >= FRIENDLY || h.get(field::FACTION) == h.ask(Query::Faction(e.caller))) {
        return;
    }
    if h.get(field::TRAP_FLAG) == 0 {
        return;
    }
    if creature {
        h.call(Call::Feedback { creature: e.caller, message: FEEDBACK_TRAP, data: Message::None });
    }
    h.set(field::LAST_TRAP_USER, e.caller);
    h.call(Call::RunScript { script: Script::Slot(script::ON_TRAP_TRIGGERED), object: me });
    if h.get(field::TRAP_ONE_SHOT) != 0 {
        h.set(field::TRAP_FLAG, 0);
        h.call(Call::RemoveFromTrapList);
        delete_trap_trigger(h, false);
    }
    clear_trap_list(h);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::tests::Mock;
    use crate::handlers::{Data, Event};

    const ME: u32 = 0x70;

    fn signal(kind: u16, caller: u32, objects: Vec<u32>, integers: Vec<i32>, strings: Vec<&[u8]>) -> Event {
        let strings = strings.into_iter().map(|s| s.to_vec()).collect();
        Event { kind: kind::SIGNAL_EVENT, caller, data: Data::script(ScriptEvent { kind, objects, integers, strings, ..ScriptEvent::default() }), day: 3, time: 4 }
    }

    fn run(slot: u16) -> Call {
        Call::RunScript { script: Script::Slot(slot), object: ME }
    }

    fn event(kind: u32, caller: u32, data: Data) -> Event {
        Event { kind, caller, data, day: 0, time: 0 }
    }

    #[test]
    fn each_script_event_notes_its_field_and_runs_its_slot() {
        // (type, the field the caller goes to, the script slot).
        let cases = [
            (0x04, object::LAST_DAMAGER, script::ON_DAMAGED),
            (0x0a, object::LAST_KILLER, script::ON_DEATH),
            (0x16, field::LAST_OPENED, script::ON_OPEN),
            (0x17, field::LAST_CLOSED, script::ON_CLOSED),
            (0x1c, field::LAST_LOCKED, script::ON_LOCK),
            (0x1d, field::LAST_UNLOCKED, script::ON_UNLOCK),
            (0x22, field::LAST_TRAP_USER, script::ON_FAIL_TO_OPEN),
        ];
        for (kind, f, slot) in cases {
            let mut m = Mock::new(ME);
            event_handler(&mut m, &signal(kind, 0x20, vec![], vec![], vec![]));
            assert_eq!(m.fields[&f], 0x20, "{kind:#x}");
            assert_eq!(m.calls.iter().filter(|c| matches!(c, Call::RunScript { .. })).collect::<Vec<_>>(), [&run(slot)], "{kind:#x}");
            assert_eq!(m.calls.last(), Some(&Call::FreeScriptEvent), "{kind:#x}");
        }
        assert_eq!((script::ON_HEARTBEAT, script::ON_MELEE_ATTACKED, script::ON_DIALOG, script::ON_FAIL_TO_OPEN), (0x304, 0x31c, 0x354, 0x364));
    }

    #[test]
    fn heartbeat_user_defined_and_disturbed() {
        let mut m = Mock::new(ME);
        event_handler(&mut m, &signal(0, 0x20, vec![], vec![], vec![]));
        assert_eq!((m.fields[&field::HEARTBEAT_DAY], m.fields[&field::HEARTBEAT_TIME]), (3, 4));
        assert_eq!(m.calls, [run(script::ON_HEARTBEAT), Call::FreeScriptEvent]);
        let mut m = Mock::new(ME);
        event_handler(&mut m, &signal(0xb, 0x20, vec![], vec![1007], vec![]));
        assert_eq!(m.fields[&object::USER_DEFINED_EVENT], 1007);
        assert_eq!(m.calls, [run(script::ON_USER_DEFINED), Call::FreeScriptEvent]);
        let mut m = Mock::new(ME);
        event_handler(&mut m, &signal(0x1b, 0x20, vec![0x99], vec![2], vec![]));
        assert_eq!((m.fields[&field::LAST_DISTURBED], m.fields[&field::DISTURB_TYPE], m.fields[&field::DISTURBED_ITEM]), (0x20, 2, 0x99));
        assert_eq!(m.calls, [run(script::ON_INV_DISTURBED), Call::FreeScriptEvent]);
    }

    #[test]
    fn death_plays_its_animation_first() {
        let mut m = Mock::new(ME);
        event_handler(&mut m, &signal(0xa, 0x20, vec![], vec![], vec![]));
        assert_eq!(m.calls, [Call::SetAnimation(0x2758), run(script::ON_DEATH), Call::FreeScriptEvent]);
    }

    #[test]
    fn used_only_when_useable() {
        let mut m = Mock::new(ME);
        event_handler(&mut m, &signal(0x19, 0x20, vec![], vec![], vec![]));
        assert_eq!(m.calls, [Call::FreeScriptEvent]);
        assert!(!m.fields.contains_key(&field::LAST_USED));
        let mut m = Mock::new(ME);
        m.fields.insert(field::USEABLE, 1);
        event_handler(&mut m, &signal(0x19, 0x20, vec![], vec![], vec![]));
        assert_eq!(m.fields[&field::LAST_USED], 0x20);
        assert_eq!(m.calls, [run(script::ON_USED), Call::FreeScriptEvent]);
    }

    #[test]
    fn dialogue_defaults_an_empty_or_default_script() {
        for text in [&b""[..], b"default"] {
            let mut m = Mock::new(ME);
            m.texts.insert(script::ON_DIALOG, text.to_vec());
            event_handler(&mut m, &signal(7, 0x20, vec![], vec![1, 5, 6, 0], vec![b"dlg"]));
            assert_eq!(
                m.calls[5..],
                [Call::SetScript { slot: script::ON_DIALOG, text: DEFAULT_DIALOGUE }, run(script::ON_DIALOG), Call::FreeScriptEvent],
                "{text:?}"
            );
        }
        let mut m = Mock::new(ME);
        m.texts.insert(script::ON_DIALOG, b"my_dlg".to_vec());
        event_handler(&mut m, &signal(7, 0x20, vec![], vec![1], vec![b"dlg"]));
        assert!(!m.calls.iter().any(|c| matches!(c, Call::SetScript { .. })));
    }

    #[test]
    fn disarmed_clears_the_trap_and_its_list() {
        let mut m = Mock::new(ME);
        m.fields.insert(field::TRAP_FLAG, 1);
        m.fields.insert(field::TRAP_LIST_COUNT, 2);
        event_handler(&mut m, &signal(0x18, 0x20, vec![], vec![], vec![]));
        assert_eq!((m.fields[&field::TRAP_FLAG], m.fields[&field::LAST_DISARMED]), (0, 0x20));
        assert_eq!(m.calls, [run(script::ON_DISARM), Call::ClearList(0x370), Call::FreeScriptEvent]);
    }

    #[test]
    fn a_disarm_attempt_divides_the_rank_by_twenty() {
        // Rank 39 / 20 = 1, + 20 + roll 3 = 24 against DC 24: a success unlocks it; no message.
        let mut m = Mock::new(ME);
        m.fields.insert(field::TRAP_FLAG, 1);
        m.fields.insert(field::LOCKED, 1);
        m.fields.insert(Field::word(field::TRAP_TRIGGER), 0x1234);
        m.answers.insert(Query::IsCreature(0x20), 1);
        m.answers.insert(Query::SkillRank(0x20, 1), 39);
        m.answers.insert(Query::DisarmDc, 24);
        m.answers.insert(Query::TrapTriggerType(field::TRAP_TRIGGER), 4);
        event_handler(&mut m, &signal(0x1a, 0x20, vec![], vec![0, 0, 1, 3], vec![]));
        assert_eq!((m.fields[&field::LOCKED], m.fields[&field::TRAP_FLAG], m.fields[&field::LAST_TRAP_USER]), (0, 0, 0x20));
        assert_eq!(
            m.calls,
            [
                Call::AddEvent { days: 0, ms: 0, caller: 0x20, object: ME, kind: 10, event: Some(NewEvent::new(0x1d)) },
                Call::Feedback { creature: 0x20, message: 0x52, data: Message::None },
                Call::RemoveFromTrapList,
                Call::LowerTrapVisual(field::TRAP_TRIGGER),
                Call::DeleteTrapTrigger(field::TRAP_TRIGGER),
                Call::FreeScriptEvent,
            ]
        );
        // DC 25: a failure still takes the trap off, without the unlock.
        let mut m = Mock::new(ME);
        m.fields.insert(field::TRAP_FLAG, 1);
        m.fields.insert(field::LOCKED, 1);
        m.answers.insert(Query::SkillRank(0x20, 1), 39);
        m.answers.insert(Query::DisarmDc, 25);
        event_handler(&mut m, &signal(0x1a, 0x20, vec![], vec![0, 0, 1, 3], vec![]));
        assert_eq!(m.fields[&field::LOCKED], 1);
        assert_eq!(m.calls, [Call::RemoveFromTrapList, Call::FreeScriptEvent]);
        // A negative rank rounds toward zero: -39 / 20 = -1.
        let mut m = Mock::new(ME);
        m.fields.insert(field::TRAP_FLAG, 1);
        m.answers.insert(Query::SkillRank(0x20, 1), (-39i8) as u8 as u32);
        m.answers.insert(Query::DisarmDc, 19);
        event_handler(&mut m, &signal(0x1a, 0x20, vec![], vec![0, 0, 1, 0], vec![]));
        assert!(matches!(m.calls[0], Call::AddEvent { .. }));
    }

    #[test]
    fn the_trap_goes_off_on_a_stranger_and_a_one_shot_deletes_its_trigger_first() {
        let mut m = Mock::new(ME);
        m.fields.insert(field::TRAP_FLAG, 1);
        m.fields.insert(field::TRAP_ONE_SHOT, 1);
        m.fields.insert(field::TRAP_LIST_COUNT, 1);
        m.fields.insert(field::FACTION, 2);
        m.fields.insert(Field::word(field::TRAP_TRIGGER), 0x1234);
        m.answers.insert(Query::IsCreature(0x20), 1);
        m.answers.insert(Query::Reputation(0x20), 10);
        m.answers.insert(Query::Faction(0x20), 1);
        event_handler(&mut m, &signal(0x1a, 0x20, vec![], vec![0, 0, 0], vec![]));
        assert_eq!(
            m.calls,
            [
                Call::Feedback { creature: 0x20, message: 0x52, data: Message::None },
                run(script::ON_TRAP_TRIGGERED),
                Call::RemoveFromTrapList,
                Call::DeleteTrapTrigger(field::TRAP_TRIGGER),
                Call::ClearList(0x370),
                Call::FreeScriptEvent,
            ]
        );
        assert_eq!((m.fields[&field::TRAP_FLAG], m.fields[&field::LAST_TRAP_USER]), (0, 0x20));
        // A friend (reputation 90) or the same faction leaves it, unless integer 0 forces it.
        for (rep, faction, forced) in [(90, 1, 0), (10, 2, 0)] {
            let mut m = Mock::new(ME);
            m.fields.insert(field::TRAP_FLAG, 1);
            m.fields.insert(field::FACTION, 2);
            m.answers.insert(Query::Reputation(0x20), rep);
            m.answers.insert(Query::Faction(0x20), faction);
            event_handler(&mut m, &signal(0x1a, 0x20, vec![], vec![forced, 0, 0], vec![]));
            assert_eq!(m.calls, [Call::FreeScriptEvent], "{rep} {faction}");
        }
        let mut m = Mock::new(ME);
        m.fields.insert(field::TRAP_FLAG, 1);
        m.fields.insert(field::FACTION, 2);
        m.answers.insert(Query::Faction(0x20), 2);
        event_handler(&mut m, &signal(0x1a, 0x20, vec![], vec![1, 0, 0], vec![]));
        assert_eq!(m.calls, [run(script::ON_TRAP_TRIGGERED), Call::FreeScriptEvent]);
        // A creature with the trap feat never sets it off.
        let mut m = Mock::new(ME);
        m.fields.insert(field::TRAP_FLAG, 1);
        m.answers.insert(Query::IsCreature(0x20), 1);
        m.answers.insert(Query::Feat(0x20, 5), 1);
        event_handler(&mut m, &signal(0x1a, 0x20, vec![], vec![1, 0, 0], vec![]));
        assert_eq!(m.calls, [Call::FreeScriptEvent]);
    }

    #[test]
    fn destroy_acquire_effects_and_animation() {
        let mut m = Mock::new(ME);
        event_handler(&mut m, &event(kind::DESTROY_OBJECT, 0x20, Data::none()));
        assert_eq!(m.calls, [Call::ClosePlaceable, Call::SpawnBodyBag, Call::RemoveFromArea, Call::Delete]);
        let mut m = Mock::new(ME);
        event_handler(&mut m, &event(kind::REMOVE_FROM_AREA, 0x20, Data::none()));
        assert_eq!(m.calls, [Call::RemoveFromArea]);
        let mut m = Mock::new(ME);
        m.answers.insert(Query::IsItem(0x30), 1);
        event_handler(&mut m, &event(kind::ACQUIRE_ITEM, 0x30, Data::none()));
        event_handler(&mut m, &event(kind::ACQUIRE_ITEM, 0x31, Data::none()));
        assert_eq!(m.calls, [Call::AcquireItem(0x30)]);
        let mut m = Mock::new(ME);
        event_handler(&mut m, &event(kind::REMOVE_EFFECT, 0x20, Data { word: 0x500, script: None, words: vec![7, 9] }));
        event_handler(&mut m, &event(kind::APPLY_EFFECT, 0x20, Data::word(0x600)));
        event_handler(&mut m, &event(kind::PLAY_ANIMATION, 0x20, Data::word(0x2711)));
        assert_eq!(m.calls, [Call::RemoveEffectById(7, 9), Call::ApplyEffect { flag: 0 }, Call::SetAnimation(0x2711)]);
        let mut m = Mock::new(ME);
        m.answers.insert(Query::OwnDead, 1);
        event_handler(&mut m, &event(kind::PLAY_ANIMATION, 0x20, Data::word(0x2711)));
        assert!(m.calls.is_empty());
    }

    #[test]
    fn opened_frees_its_word() {
        let mut m = Mock::new(ME);
        event_handler(&mut m, &event(kind::OPEN_OBJECT, 0x20, Data { word: 0x800, script: None, words: vec![0x21] }));
        assert_eq!(m.calls, [Call::OpenInventory(0x21), Call::FreeData]);
        let mut m = Mock::new(ME);
        event_handler(&mut m, &event(kind::OPEN_OBJECT, 0x20, Data::none()));
        assert!(m.calls.is_empty());
    }

    #[test]
    fn a_spell_impact_takes_its_target_s_position_in_the_same_area() {
        let mut words = vec![0u32; 0xc];
        words[0] = 45;
        words[1] = 0x20;
        words[2] = 0x40;
        words[4] = 1.0f32.to_bits();
        words[5] = 2.0f32.to_bits();
        words[6] = 3.0f32.to_bits();
        words[0xb] = 6;
        let e = event(kind::SPELL_IMPACT, 0x20, Data { word: 0x900, script: None, words: words.clone() });
        let mut m = Mock::new(ME);
        m.answers.insert(Query::InSameArea(0x40), 1);
        m.answers.insert(Query::Position(0x40, 0), 7.5f32.to_bits());
        event_handler(&mut m, &e);
        assert_eq!(m.calls, [Call::SetEffectSpellId(45), Call::RunScript { script: Script::Data, object: ME }, Call::SetEffectSpellId(u32::MAX), Call::FreeData]);
        assert_eq!((m.fields[&field::SPELL], m.fields[&field::TARGET], m.fields[&field::COST], m.fields[&field::CASTING]), (45, 0x40, 6, 45));
        assert_eq!((m.fields[&field::LOCATION[0]], m.fields[&field::LOCATION[1]]), (7.5f32.to_bits(), 0));
        // Another area: the record's location stays.
        let mut m = Mock::new(ME);
        event_handler(&mut m, &e);
        assert_eq!(m.fields[&field::LOCATION[2]], 3.0f32.to_bits());
        // Another caster than the record's: only the record freed.
        let mut m = Mock::new(ME);
        event_handler(&mut m, &event(kind::SPELL_IMPACT, 0x21, Data { word: 0x900, script: None, words }));
        assert_eq!(m.calls, [Call::FreeData]);
    }

    #[test]
    fn melee_and_feedback_are_the_door_s() {
        let mut m = Mock::new(ME);
        m.fields.insert(field::TRAP_FLAG, 1);
        m.answers.insert(Query::IsCreature(0x20), 1);
        let mut words = vec![0u32; 0x20];
        words[0x3a / 4] = 2 << 16;
        let e = event(kind::ON_MELEE_ATTACKED, 0x20, Data { word: 1, script: None, words });
        event_handler(&mut m, &e);
        // Both at the origin: within 4 m.
        assert_eq!(m.calls[5], run(script::ON_MELEE_ATTACKED));
        assert_eq!(m.calls[6], Call::AddEvent { days: 0, ms: 0, caller: 0x20, object: ME, kind: 10, event: Some(NewEvent::new(0x1a)) });
        let mut m = Mock::new(ME);
        let e = Event { kind: kind::FEEDBACK_MESSAGE, caller: 0x20, data: Data::script(ScriptEvent { kind: 3, integers: vec![0x44], ..ScriptEvent::default() }), day: 0, time: 0 };
        m.answers.insert(Query::IsCreature(0x20), 1);
        event_handler(&mut m, &e);
        assert_eq!(m.calls, [Call::Feedback { creature: 0x20, message: 0x44, data: Message::Data }]);
    }
}
