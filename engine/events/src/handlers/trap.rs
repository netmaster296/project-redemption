//! - none (no key): CSWSCreature::SendFeedbackMessage(0x52, 0) on the creature, the trigger's
//! OnTrapTriggered (GetScript 4) then its ScriptOnEnter (GetScript 1) run as the trigger
//! and a one-shot trap posts itself DESTROY_OBJECT
//! (AddEventDeltaTime).
//!
//! (the trigger's `this`, the creature's id, the integer): 1 unless one of these
//! makes it 0 (every test is made; none stops the others):
//! - creator = GetCreatureByGameObjectID, creature = GetCreatureByGameObjectID(id); no
//! creature: 1 at once.
//! - integer 0: with a creator whose CSWSCreature::GetFaction (CFactionManager::GetFaction of its
//! stats' faction) isn't null, the creature's GetReputation toward the creator above 10 (signed)
//! or else the trap's faction the creature's: 0; without a creator
//! the same with the creature's reputation toward the trap itself (its id, +4). (A creator
//! without a faction tests nothing.)
//! - on the creature's stats: an effect immunity of that
//! type (tsl-rules `stats::effect_immunity`, no attacker).
//! - CSWSCreatureStats::HasFeat(0xee) on the creature's stats.
//! - a party member: the client's party's character 0 (CClientExoApp::GetSWParty
//! CSWParty::GetCharacter(0)), its server creature (CSWCCreature::GetServerCreature), and
//! HasFeat(0xef) on that one's stats.

use super::{Call, Field, Host, Message, Query, Script, trigger};
use crate::kind;

/// OBJECT_INVALID, FindItemWithTag's "none".
pub const INVALID: u32 = 0x7f00_0000;
/// The feedback message for a trap set off.
pub const SET_OFF_FEEDBACK: u32 = 0x52;
pub const TRAP_IMMUNITY: u8 = 5;
/// The feat whose holder doesn't set traps off.
pub const IMMUNE_FEAT: u16 = 0xee;
/// The feat that, held by the client party's first character, keeps party members from setting
/// traps off.
pub const PARTY_FEAT: u16 = 0xef;
/// A reputation above this keeps the creature from setting off its friend's trap.
pub const FRIENDLY: i32 = 10;
/// The inventory slots searched for the key (1 << 0 .. 1 << 19).
pub const SLOTS: u32 = 0x14;

/// The trap trigger's fields (the trigger's offsets; tsl-world's Trigger loads them).
pub mod field {
    use super::Field;
    /// KeyName (a CExoString).
    pub const KEY_NAME: u16 = 0x2bc;
    /// Faction.
    pub const FACTION: Field = Field::word(0x2f8);
    /// AutoRemoveKey.
    pub const AUTO_REMOVE_KEY: Field = Field::word(0x30c);
    /// TrapOneShot.
    pub const ONE_SHOT: Field = Field::word(0x310);
    /// CreatorId.
    pub const CREATOR: Field = Field::word(0x328);
}

/// A question only the trap's two functions ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrapQuery {
    /// CSWSCreature::GetFaction on the creature isn't null.
    HasFaction(u32),
    /// CSWSObject::GetReputation(toward, 0) on `of`, as an int's bits.
    Reputation { of: u32, toward: u32 },
    Immune(u32, u8),
    /// CSWSCreatureStats::HasFeat(feat) on the creature's stats.
    HasFeat(u32, u16),
    /// CSWSCreatureStats::HasFeat(feat) on the stats of the server creature of the client party's
    /// character 0 (0 when there is none).
    PartyCharacterFeat(u16),
    /// on the creature, then CItemRepository::FindItemWithTag(the trap's key):
    /// the item's id, OBJECT_INVALID for none.
    KeyInRepository(u32),
    /// The creature's inventory slot `i` (GetItemInSlot(1 << i) on ) holds an item whose
    /// tag TypeMatches the trap's key: 1.
    KeyInSlot(u32, u32),
    /// That slot's item's id.
    SlotItem(u32, u32),
}

/// A game function only the trap calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrapCall {
    RemoveKey { creature: u32, item: u32 },
    ClearSlot { creature: u32, item: u32 },
    /// The item's scalar deleting destructor.
    DeleteItem(u32),
}

/// : whether `creature` sets the trap off (1) or not (0).
pub fn sets_off<H: Host + ?Sized>(h: &mut H, creature: u32, integer: i32) -> u32 {
    let mut answer = 1;
    let creator = h.get(field::CREATOR);
    let has_creator = h.ask(Query::IsCreature(creator)) != 0;
    if h.ask(Query::IsCreature(creature)) == 0 {
        return answer;
    }
    if integer == 0 {
        let toward = if has_creator {
            (h.ask(Query::Trap(TrapQuery::HasFaction(creator))) != 0).then_some(creator)
        } else {
            Some(h.id())
        };
        if let Some(toward) = toward {
            let reputation = h.ask(Query::Trap(TrapQuery::Reputation { of: creature, toward })) as i32;
            if reputation > FRIENDLY || h.get(field::FACTION) == h.ask(Query::Faction(creature)) {
                answer = 0;
            }
        }
    }
    if h.ask(Query::Trap(TrapQuery::Immune(creature, TRAP_IMMUNITY))) != 0 {
        answer = 0;
    }
    if h.ask(Query::Trap(TrapQuery::HasFeat(creature, IMMUNE_FEAT))) != 0 {
        answer = 0;
    }
    if h.ask(Query::PartyMember(creature)) != 0 && h.ask(Query::Trap(TrapQuery::PartyCharacterFeat(PARTY_FEAT))) != 0 {
        answer = 0;
    }
    answer
}

/// on the trap trigger (the handler's object) with the entered event's integer 0.
pub fn trap_entered<H: Host + ?Sized>(h: &mut H, integer: i32) {
    let me = h.id();
    let creature = h.get(trigger::field::LAST_ENTERED);
    if h.ask(Query::IsCreature(creature)) == 0 || sets_off(h, creature, integer) == 0 {
        return;
    }
    let mut key = h.ask(Query::Trap(TrapQuery::KeyInRepository(creature)));
    if key == INVALID {
        for slot in 0..SLOTS {
            if h.ask(Query::Trap(TrapQuery::KeyInSlot(creature, slot))) != 0 {
                key = h.ask(Query::Trap(TrapQuery::SlotItem(creature, slot)));
            }
        }
    }
    let destroy = Call::AddEvent { days: 0, ms: 0, caller: me, object: me, kind: kind::DESTROY_OBJECT, event: None };
    if h.ask(Query::IsItem(key)) == 0 {
        h.call(Call::Feedback { creature, message: SET_OFF_FEEDBACK, data: Message::None });
        h.call(Call::RunScript { script: Script::Slot(trigger::script::TRAP_TRIGGERED), object: me });
        h.call(Call::RunScript { script: Script::Slot(trigger::script::ON_ENTER), object: me });
        if h.get(field::ONE_SHOT) != 0 {
            h.call(destroy);
        }
    } else {
        if h.get(field::AUTO_REMOVE_KEY) != 0 {
            h.call(Call::Trap(TrapCall::RemoveKey { creature, item: key }));
            h.call(Call::Trap(TrapCall::ClearSlot { creature, item: key }));
            h.call(Call::Trap(TrapCall::DeleteItem(key)));
        }
        let entered = h.get(trigger::field::LAST_ENTERED);
        h.set(trigger::field::LAST_DISARMED, entered);
        h.call(Call::RunScript { script: Script::Slot(trigger::script::ON_DISARM), object: me });
        h.call(destroy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::tests::Mock;

    const ME: u32 = 0x70;
    const WHO: u32 = 0x20;
    const CREATOR: u32 = 0x21;
    const KEY: u32 = 0x400;

    fn trap() -> Mock {
        let mut m = Mock::new(ME);
        m.fields.insert(trigger::field::LAST_ENTERED, WHO);
        m.fields.insert(field::CREATOR, INVALID);
        m.fields.insert(field::FACTION, 1);
        m.answers.insert(Query::IsCreature(WHO), 1);
        m.answers.insert(Query::Faction(WHO), 2);
        m.answers.insert(Query::Trap(TrapQuery::KeyInRepository(WHO)), INVALID);
        m
    }

    fn destroy() -> Call {
        Call::AddEvent { days: 0, ms: 0, caller: ME, object: ME, kind: kind::DESTROY_OBJECT, event: None }
    }

    fn set_off(one_shot: bool) -> Vec<Call> {
        let mut want = vec![
            Call::Feedback { creature: WHO, message: SET_OFF_FEEDBACK, data: Message::None },
            Call::RunScript { script: Script::Slot(trigger::script::TRAP_TRIGGERED), object: ME },
            Call::RunScript { script: Script::Slot(trigger::script::ON_ENTER), object: ME },
        ];
        if one_shot {
            want.push(destroy());
        }
        want
    }

    #[test]
    fn a_creature_without_the_key_sets_it_off_and_a_one_shot_trap_goes() {
        for one_shot in [0, 1, 7] {
            let mut m = trap();
            m.fields.insert(field::ONE_SHOT, one_shot);
            trap_entered(&mut m, 0);
            assert_eq!(m.calls, set_off(one_shot != 0), "one shot {one_shot}");
            assert_eq!(m.fields.get(&trigger::field::LAST_DISARMED), None);
        }
    }

    #[test]
    fn no_creature_or_one_that_doesn_t_set_it_off_does_nothing() {
        let mut m = trap();
        m.answers.remove(&Query::IsCreature(WHO));
        trap_entered(&mut m, 0);
        assert!(m.calls.is_empty());
        // Each of the tests alone keeps it from going off.
        let cases: Vec<Box<dyn Fn(&mut Mock)>> = vec![
            Box::new(|m| {
                m.answers.insert(Query::Trap(TrapQuery::Reputation { of: WHO, toward: ME }), 11);
            }),
            Box::new(|m| {
                m.answers.insert(Query::Faction(WHO), 1);
            }),
            Box::new(|m| {
                m.answers.insert(Query::Trap(TrapQuery::Immune(WHO, TRAP_IMMUNITY)), 1);
            }),
            Box::new(|m| {
                m.answers.insert(Query::Trap(TrapQuery::HasFeat(WHO, IMMUNE_FEAT)), 1);
            }),
            Box::new(|m| {
                m.answers.insert(Query::PartyMember(WHO), 1);
                m.answers.insert(Query::Trap(TrapQuery::PartyCharacterFeat(PARTY_FEAT)), 1);
            }),
        ];
        for (i, case) in cases.iter().enumerate() {
            let mut m = trap();
            case(&mut m);
            trap_entered(&mut m, 0);
            assert!(m.calls.is_empty(), "case {i}: {:?}", m.calls);
        }
        // The reputation test is signed and strict: 10 sets it off, -1 too.
        for rep in [10u32, 0xffff_ffff] {
            let mut m = trap();
            m.answers.insert(Query::Trap(TrapQuery::Reputation { of: WHO, toward: ME }), rep);
            trap_entered(&mut m, 0);
            assert_eq!(m.calls, set_off(false), "reputation {rep:#x}");
        }
        // A party member without the party character's feat sets it off.
        let mut m = trap();
        m.answers.insert(Query::PartyMember(WHO), 1);
        trap_entered(&mut m, 0);
        assert_eq!(m.calls, set_off(false));
    }

    #[test]
    fn an_integer_other_than_0_skips_the_faction_tests() {
        let mut m = trap();
        m.answers.insert(Query::Faction(WHO), 1);
        m.answers.insert(Query::Trap(TrapQuery::Reputation { of: WHO, toward: ME }), 100);
        trap_entered(&mut m, 1);
        assert_eq!(m.calls, set_off(false));
    }

    #[test]
    fn a_creator_s_trap_asks_the_reputation_toward_the_creator_and_only_with_a_faction() {
        // A creator with a faction: the reputation toward it.
        let mut m = trap();
        m.fields.insert(field::CREATOR, CREATOR);
        m.answers.insert(Query::IsCreature(CREATOR), 1);
        m.answers.insert(Query::Trap(TrapQuery::HasFaction(CREATOR)), 1);
        m.answers.insert(Query::Trap(TrapQuery::Reputation { of: WHO, toward: CREATOR }), 50);
        trap_entered(&mut m, 0);
        assert!(m.calls.is_empty());
        // Without a faction no faction test at all: even the trap's own faction sets it off.
        let mut m = trap();
        m.fields.insert(field::CREATOR, CREATOR);
        m.answers.insert(Query::IsCreature(CREATOR), 1);
        m.answers.insert(Query::Faction(WHO), 1);
        m.answers.insert(Query::Trap(TrapQuery::Reputation { of: WHO, toward: CREATOR }), 50);
        trap_entered(&mut m, 0);
        assert_eq!(m.calls, set_off(false));
        // A creator id that isn't a creature: the trap's own reputation.
        let mut m = trap();
        m.fields.insert(field::CREATOR, CREATOR);
        m.answers.insert(Query::Trap(TrapQuery::Reputation { of: WHO, toward: ME }), 50);
        trap_entered(&mut m, 0);
        assert!(m.calls.is_empty());
    }

    #[test]
    fn the_key_disarms_it_and_auto_remove_takes_the_key() {
        for (auto, in_repo) in [(0, true), (1, true), (1, false)] {
            let mut m = trap();
            m.fields.insert(field::AUTO_REMOVE_KEY, auto);
            if in_repo {
                m.answers.insert(Query::Trap(TrapQuery::KeyInRepository(WHO)), KEY);
            } else {
                // Worn: the last slot that matches wins.
                for (slot, id) in [(3, 0x401), (11, KEY)] {
                    m.answers.insert(Query::Trap(TrapQuery::KeyInSlot(WHO, slot)), 1);
                    m.answers.insert(Query::Trap(TrapQuery::SlotItem(WHO, slot)), id);
                }
                m.answers.insert(Query::IsItem(0x401), 1);
            }
            m.answers.insert(Query::IsItem(KEY), 1);
            trap_entered(&mut m, 0);
            let mut want = Vec::new();
            if auto != 0 {
                want.extend([
                    Call::Trap(TrapCall::RemoveKey { creature: WHO, item: KEY }),
                    Call::Trap(TrapCall::ClearSlot { creature: WHO, item: KEY }),
                    Call::Trap(TrapCall::DeleteItem(KEY)),
                ]);
            }
            want.extend([Call::RunScript { script: Script::Slot(trigger::script::ON_DISARM), object: ME }, destroy()]);
            assert_eq!(m.calls, want, "auto {auto} in repository {in_repo}");
            assert_eq!(m.fields[&trigger::field::LAST_DISARMED], WHO);
        }
        // A key the item lookup doesn't find: set off.
        let mut m = trap();
        m.answers.insert(Query::Trap(TrapQuery::KeyInRepository(WHO)), KEY);
        trap_entered(&mut m, 0);
        assert_eq!(m.calls, set_off(false));
    }


}
