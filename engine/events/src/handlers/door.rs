//! CSWSDoor::EventHandler.

use super::trigger::{DEFAULT_CLICK, PARTY_APART, TRANSITION_DELAY_MS, dead_or_dying};
use super::{Call, Event, Field, Host, Message, NewEvent, Query, Script, distance_squared, empty_or_default, is_default, object, position};
use crate::{INVALID, ScriptEvent, kind};

/// The door's own fields the handler reads and writes.
pub mod field {
    use super::Field;
    /// The door's faction.
    pub const FACTION: Field = Field::word(0x2f8);
    pub const LOCKED: Field = Field::word(0x304);
    pub const TRAP_LIST: u16 = 0x32c;
    pub const TRAP_LIST_COUNT: Field = Field::word(0x330);
    /// Trapped.
    pub const TRAP_FLAG: Field = Field::word(0x338);
    pub const TRAP_ONE_SHOT: Field = Field::word(0x354);
    /// The last heartbeat's day and time.
    pub const HEARTBEAT_DAY: Field = Field::word(0x35c);
    pub const HEARTBEAT_TIME: Field = Field::word(0x360);
    /// GetLastLocked, GetLastUnlocked, GetLastClosedBy.
    pub const LAST_LOCKED: Field = Field::word(0x364);
    pub const LAST_UNLOCKED: Field = Field::word(0x368);
    pub const LAST_CLOSED: Field = Field::word(0x370);
    /// The last to work the door (click, fail to open, set off or try to disarm its trap).
    pub const LAST_USED: Field = Field::word(0x374);
    /// GetLastDisarmed.
    pub const LAST_DISARMED: Field = Field::word(0x378);
    /// The waypoint's tag and the module a linked door leads to (CExoStrings).
    pub const LINKED_TO: u16 = 0x3d8;
    pub const LINKED_TO_MODULE: u16 = 0x3e0;
    /// The loading screen a transition shows.
    pub const LOAD_SCREEN_ID: Field = Field::short(0x3fc);
    /// The trap's trigger (a CSWSTrigger pointer).
    pub const TRAP_TRIGGER: u16 = 0x420;
}

/// The door's scripts: fifteen CExoStrings from, in tsl-world's `door::SCRIPTS` order.
pub mod script {
    pub const ON_OPEN: u16 = slot(0);
    pub const ON_CLOSED: u16 = slot(1);
    pub const ON_DAMAGED: u16 = slot(2);
    pub const ON_DEATH: u16 = slot(3);
    pub const ON_DISARM: u16 = slot(4);
    pub const ON_HEARTBEAT: u16 = slot(5);
    pub const ON_LOCK: u16 = slot(6);
    pub const ON_MELEE_ATTACKED: u16 = slot(7);
    pub const ON_SPELL_CAST_AT: u16 = slot(8);
    pub const ON_TRAP_TRIGGERED: u16 = slot(9);
    pub const ON_UNLOCK: u16 = slot(10);
    pub const ON_USER_DEFINED: u16 = slot(11);
    pub const ON_CLICK: u16 = slot(12);
    pub const ON_DIALOG: u16 = slot(13);
    pub const ON_FAIL_TO_OPEN: u16 = slot(14);

    pub const fn slot(i: u16) -> u16 {
        0x268 + 8 * i
    }
}

/// A conversation's default script.
pub const DEFAULT_DIALOGUE: &str = "k_hen_dialogue01";
/// The square of the 4 m within which an attacker sets off a trapped door's trap (4 * 4,
/// stored).
pub const TRAP_RANGE_SQUARED: f32 = 16.0;
/// The feat whose holder doesn't set traps off.
pub const TRAP_IMMUNE_FEAT: u8 = 5;
/// The reputation from which a creature counts as friendly (0x5a).
pub const FRIENDLY: i32 = 90;
/// Demolitions (GetSkillRank's skill).
pub const DEMOLITIONS: u8 = 1;
/// The action type... looks for in the door's queue on a failed open (0x14).
pub const OPEN_ACTION: u32 = 0x14;
/// The feedback a creature gets for a door that won't open (0xd), and for setting off a trap
/// (0x52).
pub const FEEDBACK_LOCKED: u32 = 0xd;
pub const FEEDBACK_TRAP: u32 = 0x52;

/// CSWSDoor::EventHandler.
pub fn event_handler<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    match e.kind {
        kind::FEEDBACK_MESSAGE => feedback(h, e),
        kind::ON_MELEE_ATTACKED => melee_attacked(h, e, script::ON_MELEE_ATTACKED, field::TRAP_FLAG),
        kind::SIGNAL_EVENT => {
            let ev = e.data.event();
            signal(h, e, &ev);
            if e.data.word != 0 {
                h.call(Call::FreeScriptEvent);
            }
        }
        kind::TIMED_EVENT => {
            if e.data.word != 0 {
                h.call(Call::RunSituation { object: me });
            }
        }
        kind::OPEN_OBJECT => {
            h.call(Call::OpenDoor(e.caller));
        }
        kind::CLOSE_OBJECT => {
            h.set(field::LAST_CLOSED, e.caller);
            h.call(Call::SetOpenState(0));
            h.call(Call::CloseLinkedDoor);
            h.call(Call::RunScript { script: Script::Slot(script::ON_CLOSED), object: me });
        }
        kind::APPLY_EFFECT => {
            if e.data.word != 0 {
                h.call(Call::ApplyEffect { flag: 0 });
            }
        }
        kind::DESTROY_OBJECT => {
            if h.get(object::DESTROYABLE) == 0 {
                return;
            }
            if h.ask(Query::IsLinked) == 0 {
                h.call(Call::RemoveFromArea);
                h.call(Call::Delete);
            } else {
                if h.ask(Query::InArea) != 0 {
                    h.call(Call::RemoveStaticBoundingBox);
                }
                h.call(Call::SetOpenState(3));
            }
        }
        kind::PLAY_ANIMATION => {
            if e.data.word != 0 && h.ask(Query::OwnDead) == 0 {
                h.call(Call::SetAnimation(e.data.word));
            }
        }
        _ => {}
    }
}

/// FEEDBACK_MESSAGE as the door and the placeable take it.
pub(crate) fn feedback<H: Host + ?Sized>(h: &mut H, e: &Event) {
    if e.data.word == 0 {
        return;
    }
    let creature = h.ask(Query::IsCreature(e.caller)) != 0;
    let message = e.data.event();
    if message.kind as u8 == 1 {
        if creature {
            h.call(Call::BroadcastSavingThrow { creature: e.caller });
        }
        h.call(Call::FreeMessage);
    } else if creature {
        h.call(Call::Feedback { creature: e.caller, message: message.integer(0) as u32, data: Message::Data });
    } else {
        h.call(Call::FreeMessage);
    }
}

/// The inventory slot of the weapon an attack was made with, by the attack's.
pub fn weapon_slot(weapon: u8) -> Option<u32> {
    match weapon {
        1 | 6 => Some(0x10),
        2 => Some(0x20),
        7 | 8 => Some(8),
        3 => Some(0x4000),
        4 => Some(0x8000),
        5 => Some(0x10000),
        _ => None,
    }
}

/// ON_MELEE_ATTACKED as the door and the placeable take it (their script slot and trap flag).
/// The game reads the caller's creature only when there is attack data; with none it reads
/// whatever its stack holds (here: no creature).
pub(crate) fn melee_attacked<H: Host + ?Sized>(h: &mut H, e: &Event, on_attacked: u16, trap: Field) {
    let me = h.id();
    let mut creature = false;
    let mut item = None;
    if e.data.word != 0 {
        let debug = h.ask(Query::AttackDebug) != 0;
        creature = h.ask(Query::IsCreature(e.caller)) != 0;
        h.call(Call::AttackNote { attacker: e.caller, target: me, debug, creature });
        h.set(object::LAST_ATTACK_TYPE, e.data.short(0x64) as u32);
        h.set(object::LAST_ATTACK_MODE, e.data.byte(0x3b) as u32);
        item = weapon_slot(e.data.byte(0x3a)).map(|slot| h.ask(Query::ItemInSlot(e.caller, slot)));
    }
    h.set(object::LAST_ATTACKER, e.caller);
    h.call(Call::SetLastHostileActor(e.caller));
    if creature {
        h.call(Call::CombatTarget { creature: e.caller, target: INVALID });
        h.call(Call::EnterCombat { creature: e.caller });
        h.call(Call::SetLastWeapon { creature: e.caller, item: item.unwrap_or(INVALID) });
    }
    h.call(Call::RunScript { script: Script::Slot(on_attacked), object: me });
    if h.get(trap) != 1 || !creature {
        return;
    }
    let near = distance_squared(position(h, Some(e.caller)), position(h, None));
    // fcompp, `test ah, 1`: 16 < d (or unordered) leaves it.
    if !(TRAP_RANGE_SQUARED < near) && !near.is_nan() {
        h.call(Call::AddEvent { days: 0, ms: 0, caller: e.caller, object: me, kind: kind::SIGNAL_EVENT, event: Some(NewEvent::new(0x1a)) });
    }
}

fn signal<H: Host + ?Sized>(h: &mut H, e: &Event, ev: &ScriptEvent) {
    let me = h.id();
    let run = |h: &mut H, slot: u16| {
        h.call(Call::RunScript { script: Script::Slot(slot), object: me });
    };
    match ev.kind {
        0x22 => {
            h.set(field::LAST_USED, e.caller);
            run(h, script::ON_FAIL_TO_OPEN);
            if h.get(field::LOCKED) != 0 && h.ask(Query::HasAction(OPEN_ACTION, me)) == 0 && ev.integer(0) == 0 && h.ask(Query::IsCreature(e.caller)) != 0 {
                h.call(Call::Feedback { creature: e.caller, message: FEEDBACK_LOCKED, data: Message::Objects(vec![me]) });
            }
        }
        4 => {
            h.set(object::LAST_DAMAGER, e.caller);
            h.call(Call::SetLastHostileActor(e.caller));
            run(h, script::ON_DAMAGED);
        }
        0xa => {
            h.set(object::LAST_KILLER, e.caller);
            run(h, script::ON_DEATH);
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
        0 => {
            h.set(field::HEARTBEAT_DAY, e.day);
            h.set(field::HEARTBEAT_TIME, e.time);
            run(h, script::ON_HEARTBEAT);
        }
        0x1a => trap_or_lock(h, e, ev),
        7 => {
            conversation(h, e, ev);
            if is_default(&h.text(script::ON_DIALOG)) {
                h.call(Call::SetScript { slot: script::ON_DIALOG, text: DEFAULT_DIALOGUE });
            }
            run(h, script::ON_DIALOG);
        }
        0x1c => {
            h.set(field::LAST_LOCKED, e.caller);
            run(h, script::ON_LOCK);
        }
        0x1d => {
            h.set(field::LAST_UNLOCKED, e.caller);
            run(h, script::ON_UNLOCK);
        }
        2 => {
            spell_cast_at(h, ev);
            run(h, script::ON_SPELL_CAST_AT);
        }
        0xb => {
            h.set(object::USER_DEFINED_EVENT, ev.integer(0) as u32);
            run(h, script::ON_USER_DEFINED);
        }
        0x1e => clicked(h, ev),
        _ => {}
    }
}

/// The dialogue event's bookkeeping (doors, placeables and creatures alike): the speaker, the
/// listen number, the resref, the argument, the server's conversation state, the matched
/// strings.
pub(crate) fn conversation<H: Host + ?Sized>(h: &mut H, e: &Event, ev: &ScriptEvent) {
    h.set(object::LAST_SPEAKER, e.caller);
    h.set(object::LISTEN_NUMBER, ev.integer(1) as u32);
    h.call(Call::SetConversation(ev.string(0).to_vec()));
    h.call(Call::SetLastConversation(ev.string(0).to_vec()));
    h.set(object::CONVERSATION_ARGUMENT, ev.integer(2) as u32);
    h.call(Call::SetActionConversation(1));
    h.call(Call::SetIgnoreConversationStartRange(ev.integer(3)));
    h.call(Call::ClearMatchedExpressionStrings);
    let mut i = 1;
    while i < ev.integer(0) {
        h.call(Call::AddMatchedExpressionString(ev.string(i as usize).to_vec()));
        i += 1;
    }
}

/// The spell-cast-at event's records (doors and placeables): the caster, the spell, harmful;
/// a harmful one makes the caster the hostile actor and puts a creature caster in combat.
pub(crate) fn spell_cast_at<H: Host + ?Sized>(h: &mut H, ev: &ScriptEvent) {
    h.set(object::LAST_SPELL_CASTER, ev.object(0));
    h.set(object::LAST_SPELL, ev.integer(0) as u32);
    h.set(object::LAST_SPELL_HARMFUL, ev.integer(1) as u32);
    if h.get(object::LAST_SPELL_HARMFUL) != 0 {
        let caster = h.get(object::LAST_SPELL_CASTER);
        h.call(Call::SetLastHostileActor(caster));
        let caster = h.get(object::LAST_SPELL_CASTER);
        if h.ask(Query::IsCreature(caster)) != 0 {
            h.call(Call::CombatTarget { creature: caster, target: INVALID });
            h.call(Call::CombatMode { creature: caster, mode: 2 });
            h.call(Call::EnterCombat { creature: caster });
        }
    }
}

fn trap_or_lock<H: Host + ?Sized>(h: &mut H, e: &Event, ev: &ScriptEvent) {
    let me = h.id();
    let (open, not_disarm, disarm) = (ev.integer(4), ev.integer(1), ev.integer(2));
    if open != 0 {
        h.set(field::LOCKED, 0);
        h.call(Call::OpenDoor(me));
        return;
    }
    if disarm != 0 && not_disarm == 0 {
        if h.get(field::TRAP_FLAG) == 0 {
            return;
        }
        let rank = h.ask(Query::SkillRank(e.caller, DEMOLITIONS)) as u8 as i8 as i32;
        let roll = ev.integer(3);
        let total = (rank / 2 + 0x14).wrapping_add(roll);
        let dc = h.ask(Query::DisarmDc) as u8 as u32;
        let success = total >= dc as i32;
        if success {
            h.call(Call::AddEvent { days: 0, ms: 1000, caller: e.caller, object: me, kind: kind::SIGNAL_EVENT, event: Some(NewEvent::new(0x1a).integer(4, 1)) });
            h.call(Call::AddEvent { days: 0, ms: 0, caller: e.caller, object: me, kind: kind::SIGNAL_EVENT, event: Some(NewEvent::new(0x1d)) });
        }
        h.call(Call::DisarmMessage { success, total, rank, roll, dc });
        h.set(field::LAST_USED, e.caller);
        h.set(field::TRAP_FLAG, 0);
        h.call(Call::RemoveFromTrapList);
        if h.get(field::TRAP_LIST_COUNT) as i32 > 0 {
            h.call(Call::ClearList(field::TRAP_LIST));
        }
        h.call(Call::DeleteTrapTrigger(field::TRAP_TRIGGER));
        return;
    }
    let creature = h.ask(Query::IsCreature(e.caller)) != 0;
    if creature && h.ask(Query::Feat(e.caller, TRAP_IMMUNE_FEAT)) != 0 {
        return;
    }
    if ev.integer(0) == 0 && (h.ask(Query::Reputation(e.caller)) as i32 >= FRIENDLY || h.get(field::FACTION) == h.ask(Query::Faction(e.caller))) {
        return;
    }
    if h.get(field::TRAP_FLAG) == 0 {
        return;
    }
    if creature {
        h.call(Call::Feedback { creature: e.caller, message: FEEDBACK_TRAP, data: Message::None });
    }
    h.set(field::LAST_USED, e.caller);
    h.call(Call::RunScript { script: Script::Slot(script::ON_TRAP_TRIGGERED), object: me });
    if h.get(field::TRAP_ONE_SHOT) != 0 {
        h.set(field::TRAP_FLAG, 0);
        h.call(Call::RemoveFromTrapList);
    }
    if h.get(field::TRAP_LIST_COUNT) as i32 > 0 {
        h.call(Call::ClearList(field::TRAP_LIST));
    }
    h.call(Call::DeleteTrapTrigger(field::TRAP_TRIGGER));
}

fn clicked<H: Host + ?Sized>(h: &mut H, ev: &ScriptEvent) {
    let me = h.id();
    let clicker = ev.object(0);
    h.set(field::LAST_USED, clicker);
    let creature = h.ask(Query::IsCreature(clicker)) != 0;
    if h.ask(Query::IsLinked) == 0 {
        if empty_or_default(&h.text(script::ON_CLICK)) && h.ask(Query::IsLinked) == 1 {
            h.call(Call::SetScript { slot: script::ON_CLICK, text: DEFAULT_CLICK });
        }
        if h.ask(Query::IsPlayer(clicker)) != 0 {
            let screen = h.get(field::LOAD_SCREEN_ID) as u16;
            if screen != 0 {
                h.call(Call::SetAreaTransitionBmp { player: clicker, id: screen });
            }
        }
        h.call(Call::RunScript { script: Script::Slot(script::ON_CLICK), object: me });
        return;
    }
    let in_area = h.ask(Query::InArea) != 0;
    if !creature || h.ask(Query::GuiBusy) != 0 {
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
        if ev.integer(0) != pending as i32 {
            return;
        }
        if dead_or_dying(h, clicker) {
            h.call(Call::EndFade);
        } else {
            h.call(Call::MoveToModule { module: field::LINKED_TO_MODULE, waypoint: field::LINKED_TO });
        }
        h.call(Call::SetTransitionPending { pending: 0, id: 0 });
        return;
    }
    if h.ask(Query::CreatureIsPc(clicker)) == 0 && h.ask(Query::PartyLeader(clicker)) == 0 {
        return;
    }
    if h.ask(Query::PartyTogether) == 0 {
        h.call(Call::RunScript { script: Script::Named(PARTY_APART), object: clicker });
        return;
    }
    let id = h.call(Call::NextTransitionId) as u8;
    let event = NewEvent::new(0x1e).object(0, clicker).integer(0, id as i32);
    h.call(Call::AddEvent { days: 0, ms: TRANSITION_DELAY_MS, caller: me, object: me, kind: kind::SIGNAL_EVENT, event: Some(event) });
    h.call(Call::StartFade);
    h.call(Call::SetTransitionPending { pending: 1, id });
    h.call(Call::Pause);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::tests::Mock;
    use crate::handlers::{Data, Event};

    fn signal(kind: u16, caller: u32, objects: Vec<u32>, integers: Vec<i32>, strings: Vec<&[u8]>) -> Event {
        let strings = strings.into_iter().map(|s| s.to_vec()).collect();
        Event { kind: kind::SIGNAL_EVENT, caller, data: Data::script(ScriptEvent { kind, objects, integers, strings, ..ScriptEvent::default() }), day: 3, time: 4 }
    }

    #[test]
    fn close_closes_the_linked_door_and_runs_on_closed() {
        let mut m = Mock::new(0x60);
        event_handler(&mut m, &Event { kind: kind::CLOSE_OBJECT, caller: 0x20, data: Data::none(), day: 0, time: 0 });
        assert_eq!(m.fields[&field::LAST_CLOSED], 0x20);
        assert_eq!(m.calls, [Call::SetOpenState(0), Call::CloseLinkedDoor, Call::RunScript { script: Script::Slot(script::ON_CLOSED), object: 0x60 }]);
    }

    #[test]
    fn dialogue_defaults_only_a_default_script() {
        let mut m = Mock::new(0x60);
        m.texts.insert(script::ON_DIALOG, b"default".to_vec());
        event_handler(&mut m, &signal(7, 0x20, vec![], vec![3, 5, 6, 1], vec![b"dlg", b"a", b"b"]));
        assert_eq!(
            m.calls,
            [
                Call::SetConversation(b"dlg".to_vec()),
                Call::SetLastConversation(b"dlg".to_vec()),
                Call::SetActionConversation(1),
                Call::SetIgnoreConversationStartRange(1),
                Call::ClearMatchedExpressionStrings,
                Call::AddMatchedExpressionString(b"a".to_vec()),
                Call::AddMatchedExpressionString(b"b".to_vec()),
                Call::SetScript { slot: script::ON_DIALOG, text: DEFAULT_DIALOGUE },
                Call::RunScript { script: Script::Slot(script::ON_DIALOG), object: 0x60 },
                Call::FreeScriptEvent
            ]
        );
        assert_eq!((m.fields[&object::LAST_SPEAKER], m.fields[&object::LISTEN_NUMBER], m.fields[&object::CONVERSATION_ARGUMENT]), (0x20, 5, 6));
        // An empty OnDialog stays empty (only "default" is defaulted on a door).
        let mut m = Mock::new(0x60);
        event_handler(&mut m, &signal(7, 0x20, vec![], vec![0], vec![b"dlg"]));
        assert!(!m.calls.iter().any(|c| matches!(c, Call::SetScript { .. })));
    }

    #[test]
    fn an_attacker_in_range_sets_a_trap_off() {
        let mut m = Mock::new(0x60);
        m.fields.insert(field::TRAP_FLAG, 1);
        m.answers.insert(Query::IsCreature(0x20), 1);
        m.answers.insert(Query::ItemInSlot(0x20, 0x10), 0x99);
        for (i, v) in [1.0f32, 2.0, 0.0].into_iter().enumerate() {
            m.answers.insert(Query::Position(0x20, i as u8), v.to_bits());
            m.answers.insert(Query::OwnPosition(i as u8), (v + 2.0).to_bits());
        }
        let mut words = vec![0u32; 0x20];
        words[0x3a / 4] = 1 << 16; // : weapon 1 (the right hand)
        words[0x64 / 4] = 7;
        let e = Event { kind: kind::ON_MELEE_ATTACKED, caller: 0x20, data: Data { word: 1, script: None, words }, day: 0, time: 0 };
        event_handler(&mut m, &e);
        assert_eq!(m.fields[&object::LAST_ATTACK_TYPE], 7);
        assert_eq!(
            m.calls,
            [
                Call::AttackNote { attacker: 0x20, target: 0x60, debug: false, creature: true },
                Call::SetLastHostileActor(0x20),
                Call::CombatTarget { creature: 0x20, target: INVALID },
                Call::EnterCombat { creature: 0x20 },
                Call::SetLastWeapon { creature: 0x20, item: 0x99 },
                Call::RunScript { script: Script::Slot(script::ON_MELEE_ATTACKED), object: 0x60 },
                Call::AddEvent { days: 0, ms: 0, caller: 0x20, object: 0x60, kind: 10, event: Some(NewEvent::new(0x1a)) },
            ]
        );
    }

    #[test]
    fn a_disarm_attempt_rolls_against_the_dc() {
        let mut m = Mock::new(0x60);
        m.fields.insert(field::TRAP_FLAG, 1);
        m.answers.insert(Query::SkillRank(0x20, DEMOLITIONS), (-3i8) as u8 as u32);
        m.answers.insert(Query::DisarmDc, 20);
        // -3 / 2 = -1 (toward zero), + 20 + roll 1 = 20: success.
        event_handler(&mut m, &signal(0x1a, 0x20, vec![], vec![0, 0, 1, 1, 0], vec![]));
        assert_eq!(m.calls[2], Call::DisarmMessage { success: true, total: 20, rank: -3, roll: 1, dc: 20 });
        assert_eq!(m.fields[&field::TRAP_FLAG], 0);
        assert_eq!(m.calls[3..], [Call::RemoveFromTrapList, Call::DeleteTrapTrigger(field::TRAP_TRIGGER), Call::FreeScriptEvent]);
    }
}
