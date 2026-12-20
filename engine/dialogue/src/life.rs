//! A conversation's life: CSWSDialog's constructor, StartConversation
//! and Cleanup, over the steps' `Host`. What the client does around them (the
//! dialogue state of the GUI, the camera, the fade, the window closing) and what only memory
//! is (the CResGFF, the new dialogue, the frees) are `Call`s a host performs.

use crate::flow::{At, Call, Class, Field, Host};
use crate::model::{INVALID_OBJECT, Res, res_empty, res_from_text};

/// CSWSDialog::CSWSDialog's dynamic fields as the steps name them (the rest of the 0x194 bytes
/// the lists, resrefs and the camera tables, `model::ANGLE_TABLE`, are a host's own), then
/// (the sound manager's music duck, a host's).
pub const CONSTRUCTED: [(Field, u32); 22] = [
    (Field::EndedWaiting, 0),
    (Field::Unskippable, 0),
    (Field::RepliesSent, 0),
    (Field::Ended, 0),
    (Field::CurrentEntry, 0),
    (Field::CurrentReply, u32::MAX),
    (Field::Language, 0),
    (Field::PcSpeaker, INVALID_OBJECT),
    (Field::Owner, INVALID_OBJECT),
    (Field::Multiplayer, 0),
    (Field::StartArg, 0),
    (Field::LastEntrySpeaker, INVALID_OBJECT),
    (Field::LastReplySpeaker, INVALID_OBJECT),
    (Field::FirstEntry, 0),
    (Field::FirstReply, 0),
    (Field::EndRan, 0),
    (Field::Cutscene, 0),
    (Field::Computer, 0),
    (Field::OwnerAiLevel, 2),
    (Field::SpawnWait, 0),
    (Field::SpawnDay, 0),
    (Field::SpawnMs, 0),
];

pub const CONSTRUCTOR: [(u32, u32); 79] = [
    (0x0, 0x99a080), (0x8, 0), (0x4, 0), (0x10, 0), (0xc, 0), (0x18, 0), (0x14, 0), (0x70, 0), (0x74, 0), (0x6c, 0), (0x78, 0xffffffff),
    (0x84, 0x7f000000), (0x80, 0x7f000000), (0x88, 0), (0x8c, 0), (0x90, 0), (0x94, 0), (0x98, 0x7f000000),
    (0x9c, 0x7f000000), (0x60, 0), (0x40, 0), (0x44, 0), (0x3c, 0), (0x64, 0), (0xa0, 0), (0xa4, 1), (0xa8, 0),
    (0xac, 1), (0xb0, 3), (0xb4, 1), (0xb8, 3), (0xbc, 2), (0xc0, 2), (0xc4, 1), (0xc8, 3), (0xcc, 1), (0xd0, 2),
    (0xd4, 1), (0xd8, 2), (0xdc, 1), (0xe0, 3), (0xe4, 2), (0xe8, 3), (0xec, 1), (0xf0, 1), (0xf4, 1), (0xf8, 0),
    (0xfc, 1), (0x100, 0), (0x104, 1), (0x108, 1), (0x10c, 2), (0x110, 3), (0x114, 1), (0x118, 2), (0x11c, 1),
    (0x120, 2), (0x124, 2), (0x128, 3), (0x12c, 3), (0x130, 3), (0x134, 1), (0x138, 3), (0x13c, 2), (0x140, 1),
    (0x144, 3), (0x148, 2), (0x14c, 2), (0x150, 0), (0x154, 0), (0x168, 0), (0x16c, 0), (0x170, 0), (0x174, 0),
    (0x178, 0), (0x184, 2), (0x188, 0), (0x18c, 0), (0x190, 0),
];

/// The constructor's byte store: (the language byte) =.
pub const CONSTRUCTOR_LANGUAGE: (u32, u32) = (0x7c, 0x0099_c4a2);

pub fn start_conversation(h: &mut dyn Host, speaker: u32, resref: &[u8], arg: u32) -> u32 {
    let owner = h.object_id();
    let pc = h.player_creature();
    let player = h.player_of(pc);
    h.call(Call::ClientConversationReset, At::None);
    if h.get(Field::Dialog) != 0 {
        if h.get(Field::DeleteDialog) != 0 {
            h.call(Call::DialogState { on: 0 }, At::None);
        }
        return 1;
    }
    for f in [Field::DelayEnd, Field::DelayEndMs, Field::DelayStart, Field::DelayStartMs, Field::Pending, Field::Paused] {
        h.set(f, 0);
    }
    h.set(Field::Obj74, 1);
    h.set(Field::Obj60, 0f32.to_bits());
    h.set(Field::Obj64, 0f32.to_bits());
    h.set(Field::Obj70, 0);
    h.set(Field::Obj68, 0);
    // CExoString == "": the owner's own (GetDialogResref), else the one named.
    let name: Res = if resref.is_empty() { h.own_conversation() } else { res_from_text(resref) };
    if res_empty(&name) {
        return 0;
    }
    h.call(Call::CarthFlag { on: name == res_from_text(b"carth") }, At::None);
    if h.call(Call::LoadConversation { resref: name }, At::None).value != 2 {
        return 0;
    }
    h.set(Field::StartArg, arg);
    h.call(Call::DialogState { on: 1 }, At::None);
    h.call(Call::RestoreCamera, At::None);
    if h.object_class(speaker) == Class::Missing {
        return 0;
    }
    // The player's creature's gender, a byte.
    let mut language = h.default_language();
    if let Some((_, creature)) = player
        && let Some(gender) = h.gender(creature)
    {
        language = gender;
    }
    if let Some((id, _)) = player {
        h.call(Call::AddPlayer { player: id, object: speaker, language }, At::None);
    }
    h.set(Field::PcSpeaker, speaker);
    let old = h.get(Field::Language);
    h.set(Field::Language, (old & !0xff) | language as u32);
    h.call(Call::SetDialogOwner { obj: speaker, id: owner }, At::None);
    if h.object_class(speaker) == Class::Creature {
        h.call(Call::ActionManager { obj: speaker, arg: 2 }, At::None);
        h.call(Call::SetActivity { obj: speaker, activity: 4, a: 1, b: 0 }, At::None);
    }
    h.call(Call::GuiOwner { id: owner }, At::None);
    h.call(Call::SetDialogOwner { obj: owner, id: owner }, At::None);
    h.set(Field::WaitFlags, 0);
    if h.is_creature() {
        h.call(Call::ActionManager { obj: owner, arg: 2 }, At::None);
        h.call(Call::SetActivity { obj: owner, activity: 4, a: 1, b: 0 }, At::None);
    }
    h.call(Call::SaveOwnerAi { obj: owner }, At::None);
    let entry = h.call(Call::StartingEntry { obj: owner }, At::None).value;
    let sent = h.call(Call::ObjSendEntry { obj: owner, entry }, At::None).value;
    h.call(Call::GuiConversationStarted, At::None);
    if sent != 0 {
        h.call(Call::ClientConversationStarted, At::None);
    } else {
        h.call(Call::ConversationFailed, At::None);
    }
    sent
}

pub fn cleanup(h: &mut dyn Host) {
    let owner = h.get(Field::Owner);
    let exists = h.object_class(owner) != Class::Missing;
    if exists && h.as_object(owner).is_some() {
        let level = h.get(Field::OwnerAiLevel);
        h.set(Field::AiLevel, level);
        h.call(Call::StopSound { obj: owner }, At::None);
    }
    if exists {
        let word = h.get(Field::AiByte);
        h.set(Field::AiLevel, word & 0xff);
        h.set(Field::AiByte, word | 0xff);
    }
    h.call(Call::Leave { id: owner }, At::None);
    if h.players().is_empty() {
        let pc = h.get(Field::PcSpeaker);
        h.call(Call::Leave { id: pc }, At::None);
    }
    while let Some(p) = h.players().first().copied() {
        h.remove_first_player();
        h.call(Call::CloseDialog, At::None);
        h.call(Call::Leave { id: p.object }, At::None);
    }
    let cache = h.speakers();
    if !cache.is_empty() {
        for (id, _) in &cache {
            h.call(Call::Leave { id: *id }, At::None);
        }
        h.clear_speakers();
    }
    h.call(Call::FreeNodes, At::None);
    for (f, v) in [
        (Field::Ended, 0),
        (Field::CurrentEntry, 0),
        (Field::RepliesSent, 0),
        (Field::CurrentReply, u32::MAX),
        (Field::Owner, INVALID_OBJECT),
        (Field::PcSpeaker, INVALID_OBJECT),
    ] {
        h.set(f, v);
    }
    let old = h.get(Field::Language);
    h.set(Field::Language, old & !0xff);
    h.set(Field::Multiplayer, 0);
    h.set(Field::StartArg, 0);
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::flow::{NodeAt, Params, Player, Ret};

    const PLAYER: u32 = 0x7fff_fff9;
    const OWNER: u32 = 2;

    /// A conversation's owner and the world around it, and the calls made in order.
    #[derive(Default)]
    struct World {
        fields: HashMap<Field, u32>,
        owner_creature: bool,
        players: Vec<Player>,
        speakers: Vec<(u32, Vec<u8>)>,
        calls: Vec<Call>,
    }

    impl Host for World {
        fn get(&mut self, f: Field) -> u32 {
            self.fields.get(&f).copied().unwrap_or(0)
        }
        fn set(&mut self, f: Field, value: u32) {
            self.fields.insert(f, value);
        }
        fn players(&mut self) -> Vec<Player> {
            self.players.clone()
        }
        fn clear_players(&mut self) {
            self.players.clear();
        }
        fn set_params(&mut self, _: Params) {}
        fn object_id(&mut self) -> u32 {
            OWNER
        }
        fn object_tag(&mut self) -> Option<Vec<u8>> {
            Some(b"T3M4".to_vec())
        }
        fn is_creature(&mut self) -> bool {
            self.owner_creature
        }
        fn object_class(&mut self, id: u32) -> Class {
            match id {
                OWNER if !self.owner_creature => Class::Placeable,
                INVALID_OBJECT => Class::Missing,
                _ => Class::Creature,
            }
        }
        fn as_object(&mut self, id: u32) -> Option<u32> {
            (id != INVALID_OBJECT).then_some(id)
        }
        fn area_objects(&mut self, _: u32) -> Option<Vec<u32>> {
            None
        }
        fn player_creature(&mut self) -> u32 {
            PLAYER
        }
        fn client_id(&mut self, id: u32) -> u32 {
            id
        }
        fn animated_cut(&mut self) -> bool {
            false
        }
        fn node_text(&mut self, _: NodeAt, _: u8) -> Vec<u8> {
            Vec::new()
        }
        fn call(&mut self, c: Call, _: At) -> Ret {
            let r = match &c {
                Call::LoadConversation { .. } => {
                    self.fields.insert(Field::Dialog, 0x0e61_4058);
                    Ret::of(2)
                }
                Call::StartingEntry { .. } => Ret::of(0),
                Call::ObjSendEntry { .. } => Ret::of(1),
                _ => Ret::default(),
            };
            self.calls.push(c);
            r
        }
        fn conversation_of(&mut self, _: u32) -> u32 {
            OWNER
        }
        fn speakers(&mut self) -> Vec<(u32, Vec<u8>)> {
            self.speakers.clone()
        }
        fn clear_speakers(&mut self) {
            self.speakers.clear();
        }
        fn push_speaker(&mut self, id: u32, tag: Vec<u8>) {
            self.speakers.push((id, tag));
        }
        fn player_of(&mut self, creature: u32) -> Option<(u32, u32)> {
            (creature == PLAYER).then_some((1, PLAYER))
        }
        fn gender(&mut self, _: u32) -> Option<u8> {
            Some(0)
        }
        fn own_conversation(&mut self) -> Res {
            res_from_text(b"201bay")
        }
        fn remove_first_player(&mut self) {
            if !self.players.is_empty() {
                self.players.remove(0);
            }
        }
    }

    /// The calls a shadow replay matches against the game's record: the hooked ones (what is
    /// inline in the game, the client's or memory, is left out).
    fn recorded(calls: &[Call]) -> Vec<Call> {
        calls
            .iter()
            .filter(|c| {
                !matches!(
                    c,
                    Call::ClientConversationReset
                        | Call::CarthFlag { .. }
                        | Call::LoadConversation { .. }
                        | Call::DialogState { .. }
                        | Call::RestoreCamera
                        | Call::AddPlayer { .. }
                        | Call::GuiOwner { .. }
                        | Call::GuiConversationStarted
                        | Call::ClientConversationStarted
                        | Call::ConversationFailed
                        | Call::CloseDialog
                        | Call::FreeNodes
                )
            })
            .cloned()
            .collect()
    }

    #[test]
    fn start_conversation_calls_in_the_games_order() {
        for owner_creature in [true, false] {
            let mut w = World { owner_creature, ..World::default() };
            assert_eq!(start_conversation(&mut w, PLAYER, b"", 0), 1);
            let mut want = vec![
                Call::SetDialogOwner { obj: PLAYER, id: OWNER },
                Call::ActionManager { obj: PLAYER, arg: 2 },
                Call::SetActivity { obj: PLAYER, activity: 4, a: 1, b: 0 },
                Call::SetDialogOwner { obj: OWNER, id: OWNER },
            ];
            if owner_creature {
                want.push(Call::ActionManager { obj: OWNER, arg: 2 });
                want.push(Call::SetActivity { obj: OWNER, activity: 4, a: 1, b: 0 });
            }
            want.extend([Call::SaveOwnerAi { obj: OWNER }, Call::StartingEntry { obj: OWNER }, Call::ObjSendEntry { obj: OWNER, entry: 0 }]);
            assert_eq!(recorded(&w.calls), want, "owner a creature: {owner_creature}");
            assert!(!w.calls.iter().any(|c| matches!(c, Call::SetActivity { activity: 1, .. })), "the unstealthing is LoadDialog's");
            // The inline ones in their place: the client reset first, the DLG (the owner's own)
            // loaded before the player's node.
            assert_eq!(w.calls[0], Call::ClientConversationReset);
            let at = |want: &Call| w.calls.iter().position(|c| c == want).unwrap();
            assert!(at(&Call::LoadConversation { resref: res_from_text(b"201bay") }) < at(&Call::AddPlayer { player: 1, object: PLAYER, language: 0 }));
            assert_eq!(w.get(Field::PcSpeaker), PLAYER);
        }
    }

    /// The same run's T3M4 conversation (201bay, object 0x2) ended with four speakers cached
    /// . Cleanup:
    /// the owner's line cut and the owner leaving, the PC speaker only without players, each
    /// player's window closed and its creature leaving, each cached speaker leaving, then the
    /// cache freed (its count 0) and the nodes.
    #[test]
    fn cleanup_empties_the_speaker_cache() {
        let mut w = World { owner_creature: true, ..World::default() };
        w.fields.insert(Field::Owner, OWNER);
        w.fields.insert(Field::PcSpeaker, PLAYER);
        w.players.push(Player { player: 1, object: PLAYER, language: 0 });
        w.speakers = [(OWNER, b"T3M4".to_vec()), (0x10, b"atton".to_vec()), (0x11, b"kreia".to_vec()), (OWNER, b"t3m4".to_vec())].into();
        cleanup(&mut w);
        assert_eq!(
            recorded(&w.calls),
            [
                Call::StopSound { obj: OWNER },
                Call::Leave { id: OWNER },
                Call::Leave { id: PLAYER },
                Call::Leave { id: OWNER },
                Call::Leave { id: 0x10 },
                Call::Leave { id: 0x11 },
                Call::Leave { id: OWNER },
            ]
        );
        assert_eq!(w.calls.iter().filter(|c| **c == Call::CloseDialog).count(), 1);
        assert!(w.speakers.is_empty() && w.players.is_empty());
        assert_eq!((w.get(Field::Owner), w.get(Field::PcSpeaker)), (INVALID_OBJECT, INVALID_OBJECT));
    }
}
