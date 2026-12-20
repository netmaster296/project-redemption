//! First, whatever the event: a creature not spawned yet runs
//! SpawnInHeartbeatPerception(0). Then by the event's kind (each compared with the game's globals

use super::door::{DEFAULT_DIALOGUE, conversation, weapon_slot};
use super::{Call, Event, Field, Host, Message, NO_OBJECT, Query, Script, empty_or_default, object};
use crate::{INVALID, ScriptEvent, kind};

/// The creature's own fields the handler reads and writes (beside `handlers::object`'s).
pub mod field {
    use super::Field;
    /// Set while an effect of type 40 is applied from an event.
    pub const APPLYING_40: Field = Field::word(0x16c);
    /// The spell running (SetEffectSpellId's twin; -1 after).
    pub const CASTING: Field = Field::word(0x170);
    /// The disturbance's records: the disturber, the item (the object) and the type.
    pub const LAST_DISTURBER: Field = Field::word(0x188);
    pub const DISTURBED_ITEM: Field = Field::word(0x198);
    pub const DISTURBED_TYPE: Field = Field::word(0x19c);
    /// The spell's target location, target and id.
    pub const SPELL_LOCATION: [Field; 3] = [Field::word(0x1d4), Field::word(0x1d8), Field::word(0x1dc)];
    pub const SPELL_TARGET: Field = Field::word(0x1e0);
    pub const SPELL_ID: Field = Field::word(0x1e4);
    /// The spell impact's cost.
    pub const SPELL_COST: Field = Field::word(0x208);
    /// GetBlockingDoor (the blocked event's caller).
    pub const BLOCKING_DOOR: Field = Field::word(0x37c);
    /// Spawned (SpawnInHeartbeatPerception has run).
    pub const SPAWNED: Field = Field::word(0x38c);
    pub const PERCEIVED: Field = Field::word(0x1008);
    pub const HEARD: Field = Field::word(0x100c);
    pub const SEEN: Field = Field::word(0x1010);
    pub const INAUDIBLE: Field = Field::word(0x1014);
    pub const VANISHED: Field = Field::word(0x1018);
    /// The four flags in offset order.
    pub const PERCEPTION_FLAGS: [Field; 4] = [HEARD, SEEN, INAUDIBLE, VANISHED];
    /// The spell impact's object.
    pub const IMPACT_OBJECT: Field = Field::word(0x1064);
    /// An item's on-hit spell: set while it runs, and the item's level.
    pub const ON_HIT_SPELL: Field = Field::word(0x106c);
    pub const ON_HIT_LEVEL: Field = Field::word(0x1070);
    /// The player character.
    pub const IS_PC: Field = Field::word(0x10e8);
    /// The encounter it came from and whether it has left the encounter's count.
    pub const ENCOUNTER: Field = Field::word(0x1148);
    pub const LEFT_ENCOUNTER: Field = Field::word(0x114c);
    /// The appearance (FadeDelayOnDeath's row).
    pub const APPEARANCE: Field = Field::short(0x1184);
    /// A party member.
    pub const PARTY_MEMBER: Field = Field::word(0x11ac);
}

/// The creature's scripts (fourteen CExoStrings from, in tsl-world's order: GetScript
/// computes ` + 8 * i` for i < 0xe).
pub mod script {
    pub const HEARTBEAT: u16 = slot(0);
    pub const ON_NOTICE: u16 = slot(1);
    pub const SPELL_AT: u16 = slot(2);
    pub const ATTACKED: u16 = slot(3);
    pub const DAMAGED: u16 = slot(4);
    pub const DISTURBED: u16 = slot(5);
    pub const END_ROUND: u16 = slot(6);
    pub const DIALOGUE: u16 = slot(7);
    pub const SPAWN: u16 = slot(8);
    pub const RESTED: u16 = slot(9);
    pub const DEATH: u16 = slot(10);
    pub const USER_DEFINED: u16 = slot(11);
    pub const BLOCKED: u16 = slot(12);
    pub const END_DIALOGUE: u16 = slot(13);

    pub const fn slot(i: u16) -> u16 {
        0x270 + 8 * i
    }
}

pub const EFFECT_TYPE_40: u16 = 40;
pub const CREATURE_TYPE: u32 = 5;
pub const AREA_OF_EFFECT_TYPE: u32 = 11;
/// The projectile call's fixed third-from-last argument.
pub const PROJECTILE_MODE: u32 = 2;

/// CSWSCreature::EventHandler.
pub fn event_handler<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    if h.get(field::SPAWNED) == 0 {
        h.call(Call::SpawnInHeartbeatPerception);
    }
    match e.kind {
        kind::APPLY_EFFECT => {
            if e.data.word != 0 {
                let flag = e.data.short(8) == EFFECT_TYPE_40;
                if flag {
                    h.set(field::APPLYING_40, 1);
                }
                h.call(Call::ApplyEffect { flag: flag as u32 });
                if flag {
                    h.set(field::APPLYING_40, 0);
                }
            }
        }
        kind::REMOVE_EFFECT => {
            if e.data.word != 0 {
                h.call(Call::RemoveEffectById(e.data.at(0), e.data.at(1)));
            }
        }
        kind::REMOVE_FROM_AREA => {
            if e.data.word != 0 {
                h.call(Call::RemoveCreatureFromArea(e.data.word));
            }
        }
        kind::PLAY_ANIMATION => {
            if e.data.word != 0 && h.ask(Query::OwnDead) == 0 && !own_dying(h) {
                h.call(Call::SetAnimation(e.data.word));
            }
        }
        kind::TIMED_EVENT => {
            if e.data.word != 0 {
                h.call(Call::RunSituation { object: me });
            }
        }
        kind::BROADCAST_SAFE_PROJECTILE => {
            if e.data.word != 0 {
                projectile(h, e);
            }
        }
        kind::FEEDBACK_MESSAGE => {
            if e.data.word != 0 {
                feedback(h, e);
            }
        }
        kind::ON_MELEE_ATTACKED => melee_attacked(h, e),
        kind::SPELL_IMPACT | kind::ITEM_ON_HIT_SPELL_IMPACT => {
            if e.data.word != 0 && e.data.at(1) == e.caller {
                spell_impact(h, e);
            }
            h.call(Call::FreeData);
        }
        kind::DESTROY_OBJECT => destroy(h, e),
        kind::FORCED_ACTION => {
            // The record is read without a null test (a null one would crash the game).
            if h.call(Call::CancelAction(e.data.short(4))) == 1 && e.data.at(0) == 1 {
                h.call(Call::ForceMoveToPoint);
            }
            if e.data.word != 0 {
                h.call(Call::FreeData);
            }
        }
        kind::SIGNAL_EVENT => {
            let ev = e.data.event();
            signal(h, e, &ev);
            if e.data.word != 0 {
                h.call(Call::FreeScriptEvent);
            }
        }
        kind::CONTROLLER_RUMBLE => {
            h.call(Call::Rumble);
        }
        // BROADCAST_AOO: an empty function; anything else: nothing.
        _ => {}
    }
}

/// A party member at 0 hit points or below (GetCurrentHitPoints(0) as a short: `cwde`, `setle`).
fn own_dying<H: Host + ?Sized>(h: &mut H) -> bool {
    h.get(field::PARTY_MEMBER) != 0 && (h.ask(Query::OwnHitPoints) as i16) < 1
}

/// GetDead or dying: the test before the creature's scripts.
fn dead_or_dying<H: Host + ?Sized>(h: &mut H) -> bool {
    h.ask(Query::OwnDead) != 0 || own_dying(h)
}

fn run<H: Host + ?Sized>(h: &mut H, slot: u16) {
    let me = h.id();
    h.call(Call::RunScript { script: Script::Slot(slot), object: me });
}

fn projectile<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let target = e.data.at(3);
    let attacker = h.ask(Query::IsCreature(e.caller)) != 0;
    let victim = h.ask(Query::IsCreature(target)) != 0;
    if attacker && victim {
        let item = e.data.at(0x74 / 4);
        if h.ask(Query::LookupType(item)) != NO_OBJECT {
            let ammunition = h.ask(Query::AmmunitionType(item)) as u8;
            h.call(Call::Projectile { attacker: e.caller, target, kind: e.data.short(0x10), flag: e.data.byte(0x5c), ammunition });
        }
    }
    h.call(Call::FreeProjectile);
}

fn feedback<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    let creature = h.ask(Query::IsCreature(e.caller)) != 0;
    let message = e.data.event();
    let number = message.integer(0) as u32;
    match message.kind as u8 {
        1 => {
            h.call(Call::BroadcastSavingThrow { creature: me });
            if creature {
                h.call(Call::BroadcastSavingThrow { creature: e.caller });
            }
            h.call(Call::FreeMessage);
        }
        3 => {
            if creature {
                h.call(Call::Feedback { creature: e.caller, message: number, data: Message::Data });
            }
        }
        4 => {
            h.call(Call::Feedback { creature: me, message: number, data: Message::Data });
        }
        _ => {
            h.call(Call::CopyMessage);
            h.call(Call::Feedback { creature: me, message: number, data: Message::Data });
            if creature {
                h.call(Call::Feedback { creature: e.caller, message: number, data: Message::Copy });
            } else {
                h.call(Call::FreeCopy);
            }
        }
    }
}

fn melee_attacked<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let me = h.id();
    let creature = h.ask(Query::IsCreature(e.caller)) != 0;
    let mut item = None;
    if e.data.word != 0 {
        let debug = h.ask(Query::AttackDebug) != 0;
        let to_attacker = creature && h.ask(Query::OwnFaction) != h.ask(Query::Faction(e.caller));
        h.call(Call::CreatureAttackNote { attacker: e.caller, target: me, debug, to_attacker });
        h.set(object::LAST_ATTACK_TYPE, e.data.short(0x64) as u32);
        h.set(object::LAST_ATTACK_MODE, e.data.byte(0x3b) as u32);
        // The attacker's inventory is read whether or not it is a creature (a weapon type with
        // no creature would crash the game).
        item = weapon_slot(e.data.byte(0x3a)).map(|slot| h.ask(Query::ItemInSlot(e.caller, slot)));
    }
    h.set(object::LAST_ATTACKER, e.caller);
    h.call(Call::SetLastHostileActor(e.caller));
    if creature {
        h.call(Call::CombatTarget { creature: e.caller, target: me });
        h.call(Call::EnterCombat { creature: e.caller });
        h.call(Call::SetLastWeapon { creature: e.caller, item: item.unwrap_or(INVALID) });
    }
    h.call(Call::CombatTarget { creature: me, target: e.caller });
    h.call(Call::SetNotParty { creature: me });
    if !dead_or_dying(h) {
        run(h, script::ATTACKED);
        h.call(Call::RemoveAttackedEffects);
    }
}

fn spell_impact<H: Host + ?Sized>(h: &mut H, e: &Event) {
    let d = &e.data;
    let spell = d.at(0);
    let target = d.at(2);
    h.set(field::SPELL_ID, spell);
    h.set(field::SPELL_TARGET, target);
    for (i, f) in field::SPELL_LOCATION.into_iter().enumerate() {
        h.set(f, d.at(4 + i));
    }
    h.set(field::IMPACT_OBJECT, d.at(3));
    h.set(field::SPELL_COST, d.at(11));
    if target != INVALID && h.ask(Query::InSameArea(target)) != 0 {
        for (i, f) in field::SPELL_LOCATION.into_iter().enumerate() {
            let v = h.ask(Query::Position(target, i as u8));
            h.set(f, v);
        }
    }
    h.call(Call::SetEffectSpellId(spell));
    h.set(field::CASTING, spell);
    if e.kind == kind::ITEM_ON_HIT_SPELL_IMPACT {
        h.set(field::ON_HIT_SPELL, 1);
        h.set(field::ON_HIT_LEVEL, d.at(10));
        h.call(Call::OnHitSpell);
    }
    let me = h.id();
    h.call(Call::RunScript { script: Script::Data, object: me });
    h.call(Call::SetEffectSpellId(u32::MAX));
    h.set(field::CASTING, u32::MAX);
    h.set(field::ON_HIT_SPELL, 0);
    h.set(field::ON_HIT_LEVEL, u32::MAX);
}

fn destroy<H: Host + ?Sized>(h: &mut H, e: &Event) {
    if h.get(field::IS_PC) != 0 || h.get(object::DESTROYABLE) == 0 || h.get(field::PARTY_MEMBER) != 0 {
        return;
    }
    if h.ask(Query::OwnDead) != 0 {
        h.call(Call::SpawnBodyBag);
    }
    if e.data.word == 0 {
        if h.ask(Query::FadeDelayFound) != 0 {
            let delay = h.ask(Query::FadeDelay);
            h.call(Call::SetFadeOutTime(delay));
            h.call(Call::FadeMode(0));
        } else {
            h.call(Call::FadeMode(1));
        }
    }
    h.call(Call::RemoveCreatureFromArea(0));
    if h.ask(Query::InArea) != 0 {
        h.call(Call::LeaveTraps);
    }
    if h.get(field::LEFT_ENCOUNTER) == 0 {
        let encounter = h.get(field::ENCOUNTER);
        if h.ask(Query::IsEncounter(encounter)) != 0 {
            let rating = h.ask(Query::OwnChallengeRating);
            h.call(Call::RemoveFromEncounter { encounter, rating });
            h.set(field::LEFT_ENCOUNTER, 1);
        }
    }
    h.call(Call::Delete);
}

fn signal<H: Host + ?Sized>(h: &mut H, e: &Event, ev: &ScriptEvent) {
    match ev.kind {
        1 => perception(h, ev),
        2 => spell_cast_at(h, ev),
        7 => {
            conversation(h, e, ev);
            if empty_or_default(&h.text(script::DIALOGUE)) {
                h.call(Call::SetScript { slot: script::DIALOGUE, text: DEFAULT_DIALOGUE });
            }
            run(h, script::DIALOGUE);
        }
        0xb => {
            h.set(object::USER_DEFINED_EVENT, ev.integer(0) as u32);
            run(h, script::USER_DEFINED);
        }
        0x1b => {
            h.set(field::LAST_DISTURBER, e.caller);
            h.call(Call::SetLastHostileActor(e.caller));
            h.set(field::DISTURBED_TYPE, ev.integer(0) as u32);
            h.set(field::DISTURBED_ITEM, ev.object(0));
            run(h, script::DISTURBED);
        }
        0x1f => {
            let me = h.id();
            if h.ask(Query::IsPlayer(me)) == 0 {
                h.set(field::BLOCKING_DOOR, e.caller);
                run(h, script::BLOCKED);
            }
        }
        _ => {}
    }
}

/// The perception event's flags, by its integer 0 (0 heard, 1 inaudible, 2 seen, 3 vanished), in
/// `field::PERCEPTION_FLAGS`' order (heard, seen, inaudible, vanished); None leaves them.
pub fn perception_flags(integer: i32) -> Option<[u32; 4]> {
    match integer {
        1 => Some([0, 0, 1, 0]),
        0 => Some([1, 0, 0, 0]),
        3 => Some([0, 0, 0, 1]),
        2 => Some([0, 1, 0, 0]),
        _ => None,
    }
}

fn perception<H: Host + ?Sized>(h: &mut H, ev: &ScriptEvent) {
    h.set(field::PERCEIVED, ev.object(0));
    if let Some(flags) = perception_flags(ev.integer(0)) {
        for (f, v) in field::PERCEPTION_FLAGS.into_iter().zip(flags) {
            h.set(f, v);
        }
    }
    if h.get(field::PARTY_MEMBER) == 0 || h.ask(Query::ClientPartyMember) != 0 {
        run(h, script::ON_NOTICE);
    }
}

/// The spell-cast-at caster as the creature records it: a creature, an area of effect's
/// creature creator, else OBJECT_INVALID.
pub fn spell_caster<H: Host + ?Sized>(h: &mut H, object: u32) -> u32 {
    match h.ask(Query::LookupType(object)) {
        CREATURE_TYPE => object,
        AREA_OF_EFFECT_TYPE => {
            let creator = h.ask(Query::AreaOfEffectCreator(object));
            if h.ask(Query::IsCreature(creator)) != 0 { creator } else { INVALID }
        }
        _ => INVALID,
    }
}

fn spell_cast_at<H: Host + ?Sized>(h: &mut H, ev: &ScriptEvent) {
    let me = h.id();
    let caster = spell_caster(h, ev.object(0));
    h.set(object::LAST_SPELL_CASTER, caster);
    h.set(object::LAST_SPELL, ev.integer(0) as u32);
    h.set(object::LAST_SPELL_HARMFUL, ev.integer(1) as u32);
    if h.get(object::LAST_SPELL_HARMFUL) == 1 {
        let caster = h.get(object::LAST_SPELL_CASTER);
        h.call(Call::SetLastHostileActor(caster));
    }
    if !dead_or_dying(h) {
        run(h, script::SPELL_AT);
    }
    let caster = h.get(object::LAST_SPELL_CASTER);
    if h.ask(Query::IsCreature(caster)) == 0 {
        return;
    }
    if h.get(object::LAST_SPELL_HARMFUL) != 0 {
        h.call(Call::CombatTarget { creature: caster, target: me });
        h.call(Call::SetNotParty { creature: caster });
        h.call(Call::CombatMode { creature: caster, mode: 2 });
        h.call(Call::EnterCombat { creature: caster });
        h.call(Call::CombatTarget { creature: me, target: caster });
        h.call(Call::SetNotParty { creature: me });
        h.call(Call::CombatMode { creature: me, mode: 1 });
        let other = h.get(object::LAST_SPELL_CASTER);
        h.call(Call::AiReaction { object: me, other, value: 0 });
    } else {
        let other = h.get(object::LAST_SPELL_CASTER);
        h.call(Call::AiReaction { object: me, other, value: 3 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::tests::Mock;
    use crate::handlers::{Data, Event, NewEvent};

    const ME: u32 = 0x50;
    const CALLER: u32 = 0x20;

    /// A spawned creature (the mock answers 0 for anything else).
    fn creature() -> Mock {
        let mut m = Mock::new(ME);
        m.fields.insert(field::SPAWNED, 1);
        m
    }

    fn event(kind: u32, data: Data) -> Event {
        Event { kind, caller: CALLER, data, day: 3, time: 4 }
    }

    fn signal(kind: u16, objects: Vec<u32>, integers: Vec<i32>, strings: Vec<&str>) -> Event {
        let strings = strings.into_iter().map(|s| s.as_bytes().to_vec()).collect();
        event(kind::SIGNAL_EVENT, Data::script(ScriptEvent { kind, objects, integers, strings, ..ScriptEvent::default() }))
    }

    fn words(word: u32, words: Vec<u32>) -> Data {
        Data { word, script: None, words }
    }

    fn slot(slot: u16) -> Call {
        Call::RunScript { script: Script::Slot(slot), object: ME }
    }

    #[test]
    fn an_unspawned_creature_spawns_first_whatever_the_event() {
        let mut m = Mock::new(ME);
        event_handler(&mut m, &event(kind::BROADCAST_AOO, Data::word(0x9000)));
        assert_eq!(m.calls, [Call::SpawnInHeartbeatPerception]);
        let mut m = creature();
        event_handler(&mut m, &event(kind::BROADCAST_AOO, Data::word(0x9000)));
        event_handler(&mut m, &event(0x63, Data::word(0x9000)));
        assert!(m.calls.is_empty());
    }

    #[test]
    fn an_effect_of_type_40_holds_the_flag_around_its_application() {
        let mut m = creature();
        event_handler(&mut m, &event(kind::APPLY_EFFECT, words(0x9000, vec![1, 2, 40 | 0x7_0000])));
        assert_eq!(m.calls, [Call::ApplyEffect { flag: 1 }]);
        assert_eq!(m.fields[&field::APPLYING_40], 0);
        let mut m = creature();
        event_handler(&mut m, &event(kind::APPLY_EFFECT, words(0x9000, vec![1, 2, 41])));
        assert_eq!(m.calls, [Call::ApplyEffect { flag: 0 }]);
        assert!(!m.fields.contains_key(&field::APPLYING_40));
        // No data: nothing.
        let mut m = creature();
        event_handler(&mut m, &event(kind::APPLY_EFFECT, Data::none()));
        assert!(m.calls.is_empty());
    }

    #[test]
    fn removing_an_effect_or_the_creature_and_a_timed_event() {
        let mut m = creature();
        event_handler(&mut m, &event(kind::REMOVE_EFFECT, words(0x9000, vec![0x11, 0x22])));
        event_handler(&mut m, &event(kind::REMOVE_FROM_AREA, Data::word(7)));
        event_handler(&mut m, &event(kind::REMOVE_FROM_AREA, Data::none()));
        event_handler(&mut m, &event(kind::TIMED_EVENT, Data::word(0x9100)));
        event_handler(&mut m, &event(kind::TIMED_EVENT, Data::none()));
        event_handler(&mut m, &event(kind::CONTROLLER_RUMBLE, Data::word(3)));
        assert_eq!(m.calls, [Call::RemoveEffectById(0x11, 0x22), Call::RemoveCreatureFromArea(7), Call::RunSituation { object: ME }, Call::Rumble]);
    }

    #[test]
    fn an_animation_plays_unless_dead_or_dying() {
        let mut m = creature();
        event_handler(&mut m, &event(kind::PLAY_ANIMATION, Data::word(12)));
        assert_eq!(m.calls, [Call::SetAnimation(12)]);
        let mut m = creature();
        m.answers.insert(Query::OwnDead, 1);
        event_handler(&mut m, &event(kind::PLAY_ANIMATION, Data::word(12)));
        assert!(m.calls.is_empty());
        // A party member at 0 hit points (a short: 0x10000 is 0) is dying; one with 1 isn't.
        for (hp, plays) in [(0x1_0000u32, false), (0xffff, false), (1, true)] {
            let mut m = creature();
            m.fields.insert(field::PARTY_MEMBER, 1);
            m.answers.insert(Query::OwnHitPoints, hp);
            event_handler(&mut m, &event(kind::PLAY_ANIMATION, Data::word(12)));
            assert_eq!(!m.calls.is_empty(), plays, "{hp:#x}");
        }
    }

    #[test]
    fn a_projectile_between_two_creatures_with_an_item_is_shown() {
        let mut w = vec![0u32; 0x1e];
        w[3] = 0x30;
        w[0x10 / 4] = 0x0005_0102;
        w[0x5c / 4] = 0xaa07;
        w[0x74 / 4] = 0x99;
        let e = event(kind::BROADCAST_SAFE_PROJECTILE, words(0x9000, w));
        let mut m = creature();
        m.answers.insert(Query::IsCreature(CALLER), 1);
        m.answers.insert(Query::IsCreature(0x30), 1);
        m.answers.insert(Query::LookupType(0x99), 6);
        m.answers.insert(Query::AmmunitionType(0x99), 0x104);
        event_handler(&mut m, &e);
        assert_eq!(m.calls, [Call::Projectile { attacker: CALLER, target: 0x30, kind: 0x102, flag: 7, ammunition: 4 }, Call::FreeProjectile]);
        // No item, or the target not a creature: only the record freed.
        let mut m = creature();
        m.answers.insert(Query::IsCreature(CALLER), 1);
        m.answers.insert(Query::IsCreature(0x30), 1);
        m.answers.insert(Query::LookupType(0x99), NO_OBJECT);
        event_handler(&mut m, &e);
        assert_eq!(m.calls, [Call::FreeProjectile]);
    }

    fn message(kind: u16, number: i32) -> Event {
        event(kind::FEEDBACK_MESSAGE, Data::script(ScriptEvent { kind, integers: vec![number], ..ScriptEvent::default() }))
    }

    #[test]
    fn feedback_by_the_message_s_type() {
        let fb = |creature, data| Call::Feedback { creature, message: 9, data };
        for (kind, caller_creature, calls) in [
            (1, true, vec![Call::BroadcastSavingThrow { creature: ME }, Call::BroadcastSavingThrow { creature: CALLER }, Call::FreeMessage]),
            (1, false, vec![Call::BroadcastSavingThrow { creature: ME }, Call::FreeMessage]),
            (3, true, vec![fb(CALLER, Message::Data)]),
            (3, false, vec![]),
            (4, false, vec![fb(ME, Message::Data)]),
            (2, true, vec![Call::CopyMessage, fb(ME, Message::Data), fb(CALLER, Message::Copy)]),
            (0x102, false, vec![Call::CopyMessage, fb(ME, Message::Data), Call::FreeCopy]),
        ] {
            let mut m = creature();
            m.answers.insert(Query::IsCreature(CALLER), caller_creature as u32);
            event_handler(&mut m, &message(kind, 9));
            assert_eq!(m.calls, calls, "type {kind}, creature {caller_creature}");
        }
    }

    fn attack(weapon: u8) -> Data {
        let mut w = vec![0u32; 0x20];
        w[0x38 / 4] = (weapon as u32) << 16 | 0x0300_0000;
        w[0x64 / 4] = 0x1_0007;
        words(0x9000, w)
    }

    #[test]
    fn a_melee_attack_from_a_creature_of_another_faction() {
        let mut m = creature();
        m.answers.insert(Query::IsCreature(CALLER), 1);
        m.answers.insert(Query::OwnFaction, 1);
        m.answers.insert(Query::Faction(CALLER), 2);
        m.answers.insert(Query::ItemInSlot(CALLER, 0x10), 0x77);
        event_handler(&mut m, &event(kind::ON_MELEE_ATTACKED, attack(1)));
        assert_eq!(
            m.calls,
            [
                Call::CreatureAttackNote { attacker: CALLER, target: ME, debug: false, to_attacker: true },
                Call::SetLastHostileActor(CALLER),
                Call::CombatTarget { creature: CALLER, target: ME },
                Call::EnterCombat { creature: CALLER },
                Call::SetLastWeapon { creature: CALLER, item: 0x77 },
                Call::CombatTarget { creature: ME, target: CALLER },
                Call::SetNotParty { creature: ME },
                slot(script::ATTACKED),
                Call::RemoveAttackedEffects,
            ]
        );
        assert_eq!((m.fields[&object::LAST_ATTACK_TYPE], m.fields[&object::LAST_ATTACK_MODE], m.fields[&object::LAST_ATTACKER]), (7, 3, CALLER));
    }

    #[test]
    fn a_melee_attack_without_data_or_from_a_non_creature_on_a_dead_creature() {
        // The same faction: no note to the attacker; an unknown weapon type: OBJECT_INVALID.
        let mut m = creature();
        m.answers.insert(Query::IsCreature(CALLER), 1);
        event_handler(&mut m, &event(kind::ON_MELEE_ATTACKED, attack(9)));
        assert_eq!(m.calls[0], Call::CreatureAttackNote { attacker: CALLER, target: ME, debug: false, to_attacker: false });
        assert!(m.calls.contains(&Call::SetLastWeapon { creature: CALLER, item: INVALID }));
        // No data and no creature, the creature dead: its own side only, no script.
        let mut m = creature();
        m.answers.insert(Query::OwnDead, 1);
        event_handler(&mut m, &event(kind::ON_MELEE_ATTACKED, Data::none()));
        assert_eq!(m.calls, [Call::SetLastHostileActor(CALLER), Call::CombatTarget { creature: ME, target: CALLER }, Call::SetNotParty { creature: ME }]);
        assert!(!m.fields.contains_key(&object::LAST_ATTACK_TYPE));
    }

    fn impact(caster: u32, target: u32) -> Data {
        let mut w = vec![0u32; 0xc];
        w[0] = 0x2a;
        w[1] = caster;
        w[2] = target;
        w[3] = 0x41;
        w[4] = 1.5f32.to_bits();
        w[5] = 2.5f32.to_bits();
        w[6] = 3.5f32.to_bits();
        w[10] = 6;
        w[11] = 17;
        words(0x9000, w)
    }

    #[test]
    fn a_spell_impact_runs_its_script_with_the_spell_set() {
        let mut m = creature();
        event_handler(&mut m, &event(kind::SPELL_IMPACT, impact(CALLER, INVALID)));
        assert_eq!(m.calls, [Call::SetEffectSpellId(0x2a), Call::RunScript { script: Script::Data, object: ME }, Call::SetEffectSpellId(u32::MAX), Call::FreeData]);
        let f = |o: Field| m.fields[&o];
        assert_eq!((f(field::SPELL_ID), f(field::SPELL_TARGET), f(field::IMPACT_OBJECT), f(field::SPELL_COST)), (0x2a, INVALID, 0x41, 17));
        assert_eq!(field::SPELL_LOCATION.map(f), [1.5f32, 2.5, 3.5].map(f32::to_bits));
        assert_eq!((f(field::CASTING), f(field::ON_HIT_SPELL), f(field::ON_HIT_LEVEL)), (u32::MAX, 0, u32::MAX));
    }

    #[test]
    fn an_impact_on_a_target_in_the_area_takes_its_position_and_an_on_hit_its_level() {
        let mut m = creature();
        m.answers.insert(Query::InSameArea(0x30), 1);
        for i in 0..3 {
            m.answers.insert(Query::Position(0x30, i), 10 + i as u32);
        }
        // The fields at the script's call: the mock logs only the calls, so check the end
        // and that the on-hit call comes before the script.
        event_handler(&mut m, &event(kind::ITEM_ON_HIT_SPELL_IMPACT, impact(CALLER, 0x30)));
        assert_eq!(m.calls, [Call::SetEffectSpellId(0x2a), Call::OnHitSpell, Call::RunScript { script: Script::Data, object: ME }, Call::SetEffectSpellId(u32::MAX), Call::FreeData]);
        assert_eq!(field::SPELL_LOCATION.map(|o| m.fields[&o]), [10, 11, 12]);
        // From another caster (the record's +4 isn't the caller): only the record freed.
        let mut m = creature();
        event_handler(&mut m, &event(kind::SPELL_IMPACT, impact(0x31, INVALID)));
        assert_eq!(m.calls, [Call::FreeData]);
        assert!(m.fields.len() == 1);
    }

    #[test]
    fn a_destroyed_creature_leaves_its_bag_fades_and_leaves_its_encounter() {
        let mut m = creature();
        m.fields.insert(object::DESTROYABLE, 1);
        m.fields.insert(field::ENCOUNTER, 0x60);
        m.answers.insert(Query::OwnDead, 1);
        m.answers.insert(Query::FadeDelayFound, 1);
        m.answers.insert(Query::FadeDelay, 2500);
        m.answers.insert(Query::InArea, 1);
        m.answers.insert(Query::IsEncounter(0x60), 1);
        m.answers.insert(Query::OwnChallengeRating, 2.0f32.to_bits());
        event_handler(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
        assert_eq!(
            m.calls,
            [
                Call::SpawnBodyBag,
                Call::SetFadeOutTime(2500),
                Call::FadeMode(0),
                Call::RemoveCreatureFromArea(0),
                Call::LeaveTraps,
                Call::RemoveFromEncounter { encounter: 0x60, rating: 2.0f32.to_bits() },
                Call::Delete
            ]
        );
        assert_eq!(m.fields[&field::LEFT_ENCOUNTER], 1);
        // With data (no fade), alive, no fade delay row, outside an area, no encounter.
        let mut m = creature();
        m.fields.insert(object::DESTROYABLE, 1);
        event_handler(&mut m, &event(kind::DESTROY_OBJECT, Data::word(1)));
        assert_eq!(m.calls, [Call::RemoveCreatureFromArea(0), Call::Delete]);
        let mut m = creature();
        m.fields.insert(object::DESTROYABLE, 1);
        event_handler(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
        assert_eq!(m.calls, [Call::FadeMode(1), Call::RemoveCreatureFromArea(0), Call::Delete]);
        // The player, a party member or a creature that can't be destroyed: nothing.
        for f in [field::IS_PC, field::PARTY_MEMBER] {
            let mut m = creature();
            m.fields.insert(object::DESTROYABLE, 1);
            m.fields.insert(f, 1);
            event_handler(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
            assert!(m.calls.is_empty());
        }
        let mut m = creature();
        event_handler(&mut m, &event(kind::DESTROY_OBJECT, Data::none()));
        assert!(m.calls.is_empty());
    }

    #[test]
    fn a_forced_action_cancelled_forces_its_move() {
        let mut m = creature();
        m.call_answers = vec![1];
        event_handler(&mut m, &event(kind::FORCED_ACTION, words(0x9000, vec![1, 0x5_0042])));
        assert_eq!(m.calls, [Call::CancelAction(0x42), Call::ForceMoveToPoint, Call::FreeData]);
        // Not cancelled, or not a move.
        let mut m = creature();
        event_handler(&mut m, &event(kind::FORCED_ACTION, words(0x9000, vec![1, 0x42])));
        assert_eq!(m.calls, [Call::CancelAction(0x42), Call::FreeData]);
        let mut m = creature();
        m.call_answers = vec![1];
        event_handler(&mut m, &event(kind::FORCED_ACTION, words(0x9000, vec![2, 0x42])));
        assert_eq!(m.calls, [Call::CancelAction(0x42), Call::FreeData]);
    }

    #[test]
    fn perception_sets_one_flag_and_runs_on_notice() {
        for (integer, flags) in [(0, [1, 0, 0, 0]), (1, [0, 0, 1, 0]), (2, [0, 1, 0, 0]), (3, [0, 0, 0, 1])] {
            let mut m = creature();
            for f in field::PERCEPTION_FLAGS {
                m.fields.insert(f, 7);
            }
            event_handler(&mut m, &signal(1, vec![0x30], vec![integer], vec![]));
            assert_eq!(field::PERCEPTION_FLAGS.map(|f| m.fields[&f]), flags);
            assert_eq!(m.fields[&field::PERCEIVED], 0x30);
            assert_eq!(m.calls, [slot(script::ON_NOTICE), Call::FreeScriptEvent]);
        }
        // Another integer leaves the flags; a party member runs it only in the client's party.
        let mut m = creature();
        m.fields.insert(field::PARTY_MEMBER, 1);
        event_handler(&mut m, &signal(1, vec![0x30], vec![5], vec![]));
        assert!(!m.fields.contains_key(&field::SEEN));
        assert_eq!(m.calls, [Call::FreeScriptEvent]);
        m.calls.clear();
        m.answers.insert(Query::ClientPartyMember, 1);
        event_handler(&mut m, &signal(1, vec![0x30], vec![5], vec![]));
        assert_eq!(m.calls, [slot(script::ON_NOTICE), Call::FreeScriptEvent]);
    }

    #[test]
    fn a_harmful_spell_from_a_creature_turns_both_on_each_other() {
        let mut m = creature();
        m.answers.insert(Query::LookupType(CALLER), CREATURE_TYPE);
        m.answers.insert(Query::IsCreature(CALLER), 1);
        event_handler(&mut m, &signal(2, vec![CALLER], vec![0x15, 1], vec![]));
        assert_eq!(
            m.calls,
            [
                Call::SetLastHostileActor(CALLER),
                slot(script::SPELL_AT),
                Call::CombatTarget { creature: CALLER, target: ME },
                Call::SetNotParty { creature: CALLER },
                Call::CombatMode { creature: CALLER, mode: 2 },
                Call::EnterCombat { creature: CALLER },
                Call::CombatTarget { creature: ME, target: CALLER },
                Call::SetNotParty { creature: ME },
                Call::CombatMode { creature: ME, mode: 1 },
                Call::AiReaction { object: ME, other: CALLER, value: 0 },
                Call::FreeScriptEvent
            ]
        );
        assert_eq!((m.fields[&object::LAST_SPELL_CASTER], m.fields[&object::LAST_SPELL], m.fields[&object::LAST_SPELL_HARMFUL]), (CALLER, 0x15, 1));
    }

    #[test]
    fn a_spell_cast_at_from_an_area_of_effect_or_nothing() {
        // An area of effect stands for its creature creator; harmless: the AI note with 3.
        let mut m = creature();
        m.answers.insert(Query::LookupType(0x70), AREA_OF_EFFECT_TYPE);
        m.answers.insert(Query::AreaOfEffectCreator(0x70), CALLER);
        m.answers.insert(Query::IsCreature(CALLER), 1);
        event_handler(&mut m, &signal(2, vec![0x70], vec![0x15, 0], vec![]));
        assert_eq!(m.calls, [slot(script::SPELL_AT), Call::AiReaction { object: ME, other: CALLER, value: 3 }, Call::FreeScriptEvent]);
        // A harmful value other than 1 sets no hostile actor but still turns them on each other.
        let mut m = creature();
        m.answers.insert(Query::LookupType(CALLER), CREATURE_TYPE);
        m.answers.insert(Query::IsCreature(CALLER), 1);
        event_handler(&mut m, &signal(2, vec![CALLER], vec![0x15, 2], vec![]));
        assert_eq!(m.calls[0], slot(script::SPELL_AT));
        assert_eq!(m.calls[8], Call::AiReaction { object: ME, other: CALLER, value: 0 });
        // A placeable (or nothing): OBJECT_INVALID, no creature to turn on; a dying creature
        // doesn't run the script.
        let mut m = creature();
        m.answers.insert(Query::LookupType(0x71), 9);
        m.fields.insert(field::PARTY_MEMBER, 1);
        event_handler(&mut m, &signal(2, vec![0x71], vec![0x15, 1], vec![]));
        assert_eq!(m.fields[&object::LAST_SPELL_CASTER], INVALID);
        assert_eq!(m.calls, [Call::SetLastHostileActor(INVALID), Call::FreeScriptEvent]);
    }

    #[test]
    fn a_dialogue_event_keeps_its_records_and_defaults_an_empty_on_dialogue() {
        for (text, defaulted) in [("", true), ("default", true), ("k_talk", false)] {
            let mut m = creature();
            m.texts.insert(script::DIALOGUE, text.as_bytes().to_vec());
            event_handler(&mut m, &signal(7, vec![], vec![3, 15, 4, 1], vec!["c_dlg", "a", "b"]));
            let mut calls = vec![
                Call::SetConversation(b"c_dlg".to_vec()),
                Call::SetLastConversation(b"c_dlg".to_vec()),
                Call::SetActionConversation(1),
                Call::SetIgnoreConversationStartRange(1),
                Call::ClearMatchedExpressionStrings,
                Call::AddMatchedExpressionString(b"a".to_vec()),
                Call::AddMatchedExpressionString(b"b".to_vec()),
            ];
            if defaulted {
                calls.push(Call::SetScript { slot: script::DIALOGUE, text: DEFAULT_DIALOGUE });
            }
            calls.extend([slot(script::DIALOGUE), Call::FreeScriptEvent]);
            assert_eq!(m.calls, calls, "{text:?}");
            assert_eq!((m.fields[&object::LAST_SPEAKER], m.fields[&object::LISTEN_NUMBER], m.fields[&object::CONVERSATION_ARGUMENT]), (CALLER, 15, 4));
        }
    }

    #[test]
    fn user_defined_disturbed_and_blocked() {
        let mut m = creature();
        event_handler(&mut m, &signal(0xb, vec![], vec![1001], vec![]));
        event_handler(&mut m, &signal(0x1b, vec![0x88], vec![2], vec![]));
        event_handler(&mut m, &signal(0x1f, vec![], vec![], vec![]));
        assert_eq!(
            m.calls,
            [
                slot(script::USER_DEFINED),
                Call::FreeScriptEvent,
                Call::SetLastHostileActor(CALLER),
                slot(script::DISTURBED),
                Call::FreeScriptEvent,
                slot(script::BLOCKED),
                Call::FreeScriptEvent
            ]
        );
        let f = |o: Field| m.fields[&o];
        assert_eq!((f(object::USER_DEFINED_EVENT), f(field::LAST_DISTURBER), f(field::DISTURBED_TYPE), f(field::DISTURBED_ITEM), f(field::BLOCKING_DOOR)), (1001, CALLER, 2, 0x88, CALLER));
        // A creature a client controls isn't blocked; other script events (heartbeat, death)
        // do nothing but free the event.
        let mut m = creature();
        m.answers.insert(Query::IsPlayer(ME), 1);
        for kind in [0x1f, 0, 0xa, 4, 0x20] {
            event_handler(&mut m, &signal(kind, vec![], vec![], vec![]));
        }
        assert_eq!(m.calls, vec![Call::FreeScriptEvent; 5]);
    }

    #[test]
    fn the_perception_flags_are_the_records_the_script_functions_read() {
        use tsl_nwscript::commands::perception::Records;
        for integer in -1..5 {
            let mut r = Records { perceived: 1, heard: 7, seen: 7, inaudible: 7, vanished: 7 };
            r.event(0x30, integer);
            let records = [r.heard, r.seen, r.inaudible, r.vanished].map(|v| v as u32);
            assert_eq!(perception_flags(integer).unwrap_or([7; 4]), records, "{integer}");
        }
        assert_eq!((field::INAUDIBLE.offset, field::SEEN.offset), (0x1014, 0x1010));
    }

    #[test]
    fn the_script_slots_are_getscript_s() {
        assert_eq!([script::ON_NOTICE, script::SPELL_AT, script::ATTACKED, script::DISTURBED, script::DIALOGUE, script::USER_DEFINED, script::BLOCKED], [0x278, 0x280, 0x288, 0x298, 0x2a8, 0x2c8, 0x2d0]);
        let _ = NewEvent::new(0);
    }
}
