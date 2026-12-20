//! The client's party control (CClientExoAppInternal and CSWCCreature): which character the
//! player drives, from the Tab key and the party buttons. The server half (SwitchPlayerCharacter
//! CreateParty) is tsl-party's; what the client does here is its own: the party's slots
//! the follow data
//! reset, the camera, the voice.
//!
//! - CSWParty::SetLeader's choice of the new leader and the rotation of the slots are the party
//! package's (tsl-sim `Party::set_leader_slot`); [`Slots::set_leader`] repeats the two parts that
//! ChangeCharacter's callers depend on (the codes -2 and -3) so the logic can be tested whole.

use crate::hud_callbacks::INVALID;

/// The sound set entries PlayCharacterSelectSound picks among.
pub const SELECT_SOUNDS: [u16; 3] = [7, 8, 9];

/// PlayCharacterSelectSound: `rand % 3` picks sound set entry 7, 8 or 9 (the
/// creature's PlaySoundSetSound(entry, 1)). `rand` is the CRT's (0 to 0x7fff).
pub fn select_sound_entry(rand: i32) -> u16 {
    match rand % 3 {
        0 => 7,
        1 => 8,
        _ => 9,
    }
}

/// One thing the client does.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// CSWParty::ResetAllFollowData(position, yaw, 1) with the new leader's position and yaw.
    ResetFollow { position: [f32; 3], yaw: f32 },
    /// The new leader's server creature: its action-target field set to
    /// OBJECT_INVALID and RemoveAction(0x3d) (the follow action).
    DropFollowAction(u32),
    /// CSWCModule::SetCameraFollow(creature, 1).
    CameraFollow(u32),
    /// PlayCharacterSelectSound on the creature.
    SelectSound(u32),
    /// ResetDriveAcceleration, then = 1.
    ResetDrive,
    /// CSWCCreature::SwitchMode(mode).
    SwitchMode { creature: u32, on: bool },
    /// CSWSPlayer::SetGameObject(creature) for the player at the head of the player list.
    PlayerGameObject(u32),
    /// The two creatures' visible-object lists traded: the new leader gets
    /// the old one's, the old one the new one's.
    SwapVisibility { from: u32, to: u32 },
    /// CSWParty::SetLeader(code or index).
    SetLeader(i32),
    /// CClientExoAppInternal (SetPlayerCreature).
    PlayerCreature(u32),
}

/// What the party asks of a character.
pub trait Characters {
    /// The character has a server creature that is dead, or is a party member
    /// with 0 or fewer hit points.
    fn dead(&self, id: u32) -> bool;
    fn party_member_down(&self, id: u32) -> bool;
    /// The character has a server creature at all.
    fn exists(&self, id: u32) -> bool;
    /// Stats of the server creature: SetLeader's -3 takes the first slot that has it.
    fn controllable(&self, id: u32) -> bool;
    fn placement(&self, id: u32) -> ([f32; 3], f32);
}

/// CSWParty's slots (the ids, the driven character first).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slots {
    pub ids: Vec<u32>,
    /// The most the client party holds (3; 4 with the runtime four slots).
    pub cap: usize,
}

impl Slots {
    pub fn new(ids: &[u32]) -> Slots {
        Slots { ids: ids.to_vec(), cap: 3 }
    }

    /// CSWParty::GetPlayerCharacter.
    pub fn player(&self) -> Option<u32> {
        self.ids.first().copied()
    }

    /// CSWParty::GetIndex.
    pub fn index_of(&self, id: u32) -> Option<usize> {
        self.ids.iter().position(|&i| i == id)
    }

    /// CSWParty::AddCharacter's slot choice: false when the character is there or there is no
    /// free slot (the runtime layout aside, which the party package keeps).
    pub fn add(&mut self, id: u32) -> bool {
        if self.ids.contains(&id) || self.ids.len() >= self.cap {
            return false;
        }
        self.ids.push(id);
        true
    }

    /// CSWParty::RemoveCharacter.
    pub fn remove(&mut self, id: u32) -> bool {
        match self.index_of(id) {
            Some(at) => {
                self.ids.remove(at);
                true
            }
            None => false,
        }
    }

    /// CSWParty::SetLeader's choice of the new leader for `code`: nothing for fewer
    /// than two characters or code 0; -2 the second slot; -3 the first of the three slots whose
    /// character is controllable; a number from 1 to the count - 1 that slot. Then the slots
    /// turn (the first goes to the end) until the choice is first. The new first character when
    /// something was chosen.
    pub fn set_leader(&mut self, code: i32, who: &dyn Characters) -> Option<u32> {
        if self.ids.len() < 2 || code == 0 {
            return None;
        }
        let chosen = match code {
            -2 => Some(self.ids[1]),
            -3 => self.ids.iter().take(3).copied().find(|&i| who.controllable(i)),
            c if c > 0 && (c as usize) < self.ids.len() => Some(self.ids[c as usize]),
            _ => None,
        }?;
        while self.ids[0] != chosen {
            self.ids.rotate_left(1);
        }
        Some(chosen)
    }
}

/// CClientExoAppInternal::ChangeCharacter(code, sound): SetLeader(code); when the
/// driven character is still the same nothing else happens. Otherwise the new one: the follow
/// data is reset at its position and yaw, its server creature drops its action target and the
/// follow action (0x3d); a creature that is dead, or a party member at 0 hit points or fewer
/// is voiceless (sound off); the camera follows it, the select sound plays (when `sound` is
/// set), the drive acceleration is reset and set.
pub fn change_character(slots: &mut Slots, code: i32, sound: bool, who: &dyn Characters) -> Vec<Effect> {
    let before = slots.player();
    let mut out = vec![Effect::SetLeader(code)];
    slots.set_leader(code, who);
    let Some(now) = slots.player() else { return out };
    if before == Some(now) {
        return out;
    }
    let (position, yaw) = who.placement(now);
    out.push(Effect::ResetFollow { position, yaw });
    let mut sound = sound;
    if who.exists(now) {
        out.push(Effect::DropFollowAction(now));
        if who.dead(now) || who.party_member_down(now) {
            sound = false;
        }
    }
    out.push(Effect::CameraFollow(now));
    if sound {
        out.push(Effect::SelectSound(now));
    }
    out.push(Effect::ResetDrive);
    out
}

/// What ChangeCharacterToNextLivingPartyMember reads besides the characters.
#[derive(Clone, Copy, Debug)]
pub struct NextIn {
    /// CServerExoApp exists (`*`).
    pub server: bool,
    /// The client object of the server's player creature exists.
    pub player_object: bool,
    /// The first argument was non-zero and the creature the object's names exists, is not
    /// dead, and is not a party member at 0 hit points or fewer: the search keeps to it.
    pub keep: bool,
}

/// CClientExoAppInternal::ChangeCharacterToNextLivingPartyMember(keep, sound, steps) (
/// the Tab key calls it with 1): 1 for no steps; 0 without the server or the player's client
/// object. Otherwise `steps` living characters are passed with ChangeCharacter(-2, 0), at most
/// 3 x `steps` dead or down ones tolerated (each dead or down one costs one of them; a living
/// one counts, when the search is not kept to a creature or the kept one is that creature, which
/// it always is). Found and the driven character changed: the select sound (when `sound`) and
/// 1; found and unchanged: 0; the budget gone: 0; the loop ended otherwise (no characters):
/// ChangeCharacter back to `home` and 0.
pub fn change_to_next_living(slots: &mut Slots, who: &dyn Characters, i: NextIn, sound: bool, steps: u8, home: Option<u32>, effects: &mut Vec<Effect>) -> u32 {
    if steps == 0 {
        return 1;
    }
    if !i.server || !i.player_object {
        return 0;
    }
    let start = slots.player();
    let mut found = 0u8;
    let mut budget = i32::from(steps) * 3;
    let mut current = None;
    while found != steps && budget > 0 {
        effects.extend(change_character(slots, -2, false, who));
        current = slots.player();
        if let Some(c) = current {
            let dead = who.dead(c);
            let down = who.party_member_down(c);
            if dead || down {
                budget -= 1;
            }
            if !dead && !down {
                found += 1;
            }
        } else {
            // No character at all: the loop would not end in the engine (it keeps trying); stop.
            break;
        }
    }
    if found == steps && budget > 0 {
        if start == slots.player() {
            return 0;
        }
        if sound && let Some(c) = current {
            effects.push(Effect::SelectSound(c));
        }
        1
    } else if budget == 0 {
        0
    } else {
        if let Some(h) = home.and_then(|h| slots.index_of(h)) {
            effects.extend(change_character(slots, h as i32, false, who));
        }
        0
    }
}

pub fn crown_future_leader(slots: &mut Slots, who: &dyn Characters, future: &mut u32, player: &mut u32, effects: &mut Vec<Effect>) -> bool {
    if *future == INVALID {
        return false;
    }
    let index = slots.index_of(*future);
    if !who.exists(*future) {
        *future = INVALID;
        return false;
    }
    let old = *player;
    match index {
        Some(0) => {
            *player = *future;
            effects.push(Effect::PlayerCreature(*future));
            effects.push(Effect::PlayerGameObject(*future));
        }
        Some(i) => {
            effects.push(Effect::SetLeader(i as i32));
            slots.set_leader(i as i32, who);
        }
        None => {}
    }
    if old != *future {
        effects.push(Effect::SwapVisibility { from: old, to: *future });
    }
    effects.push(Effect::SwitchMode { creature: *future, on: true });
    *future = INVALID;
    true
}

/// CClientExoAppInternal::SetPlayerCreature: takes the creature, and with the
/// party up it is added to the client party.
pub fn set_player_creature(player: &mut u32, party_up: bool, slots: &mut Slots, creature: u32) {
    *player = creature;
    if party_up {
        slots.add(creature);
    }
}

/// CSWCCreature::SetInParty: the same value is 1 and nothing more. Else takes
/// it; out of the party (0): the client's own player creature first makes SetLeader(-3) (the
/// first controllable one leads), then RemoveCharacter; into it, AddCharacter. The answer is
/// that of Add/RemoveCharacter (1 for success; false adds/removes answer 0).
pub fn set_in_party(flag: &mut i32, value: i32, creature: u32, is_player_creature: bool, slots: &mut Slots, who: &dyn Characters) -> u32 {
    if *flag == value {
        return 1;
    }
    *flag = value;
    if value == 0 {
        if is_player_creature {
            slots.set_leader(-3, who);
        }
        u32::from(slots.remove(creature))
    } else {
        u32::from(slots.add(creature))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Crew {
        dead: Vec<u32>,
        down: Vec<u32>,
        gone: Vec<u32>,
        uncontrollable: Vec<u32>,
    }

    impl Characters for Crew {
        fn dead(&self, id: u32) -> bool {
            self.dead.contains(&id)
        }
        fn party_member_down(&self, id: u32) -> bool {
            self.down.contains(&id)
        }
        fn exists(&self, id: u32) -> bool {
            !self.gone.contains(&id)
        }
        fn controllable(&self, id: u32) -> bool {
            !self.uncontrollable.contains(&id)
        }
        fn placement(&self, id: u32) -> ([f32; 3], f32) {
            ([id as f32, 2.0, 3.0], 0.5)
        }
    }

    /// PlayCharacterSelectSound: rand % 3 of 0, 1, 2 gives 7, 8, 9.
    #[test]
    fn the_select_sound_is_seven_to_nine() {
        assert_eq!([0, 1, 2, 3, 4, 5, 32767].map(select_sound_entry), [7, 8, 9, 7, 8, 9, 8]);
    }

    /// SetLeader's codes: -2 the second slot, -3 the first controllable of three, n that slot; the
    /// slots turn until it is first.
    #[test]
    fn the_leader_codes() {
        let crew = Crew { uncontrollable: vec![1, 2], ..Default::default() };
        let mut s = Slots::new(&[1, 2, 3]);
        assert_eq!(s.set_leader(-2, &crew), Some(2));
        assert_eq!(s.ids, vec![2, 3, 1]);
        let mut s = Slots::new(&[1, 2, 3]);
        assert_eq!(s.set_leader(-3, &crew), Some(3));
        assert_eq!(s.ids, vec![3, 1, 2]);
        let mut s = Slots::new(&[1, 2, 3]);
        assert_eq!(s.set_leader(2, &crew), Some(3));
        assert_eq!(s.set_leader(0, &crew), None);
        assert_eq!(s.set_leader(3, &crew), None);
        assert_eq!(Slots::new(&[1]).set_leader(-2, &crew), None);
    }

    /// ChangeCharacter: nothing but SetLeader when the driven character stays; else the follow
    /// reset at the new one's place, the follow action dropped, the camera, the voice, the drive.
    #[test]
    fn changing_character() {
        let crew = Crew::default();
        let mut s = Slots::new(&[1, 2, 3]);
        let e = change_character(&mut s, 2, true, &crew);
        assert_eq!(
            e,
            vec![
                Effect::SetLeader(2),
                Effect::ResetFollow { position: [3.0, 2.0, 3.0], yaw: 0.5 },
                Effect::DropFollowAction(3),
                Effect::CameraFollow(3),
                Effect::SelectSound(3),
                Effect::ResetDrive
            ]
        );
        assert_eq!(s.ids, vec![3, 1, 2]);
        assert_eq!(change_character(&mut s, 0, true, &crew), vec![Effect::SetLeader(0)]);
        // No sound asked, or a downed character: no voice.
        let mut s = Slots::new(&[1, 2]);
        assert!(!change_character(&mut s, 1, false, &crew).contains(&Effect::SelectSound(2)));
        let down = Crew { down: vec![1], ..Default::default() };
        let mut s = Slots::new(&[2, 1]);
        let e = change_character(&mut s, 1, true, &down);
        assert!(e.contains(&Effect::CameraFollow(1)) && !e.iter().any(|e| matches!(e, Effect::SelectSound(_))));
        let dead = Crew { dead: vec![1], ..Default::default() };
        let mut s = Slots::new(&[2, 1]);
        assert!(!change_character(&mut s, 1, true, &dead).iter().any(|e| matches!(e, Effect::SelectSound(_))));
        // A character with no server creature isn't asked to drop its action.
        let gone = Crew { gone: vec![1], ..Default::default() };
        let mut s = Slots::new(&[2, 1]);
        let e = change_character(&mut s, 1, true, &gone);
        assert!(!e.iter().any(|e| matches!(e, Effect::DropFollowAction(_))) && e.contains(&Effect::SelectSound(1)));
    }

    fn next(slots: &mut Slots, crew: &Crew, sound: bool, steps: u8) -> (u32, Vec<Effect>) {
        let mut e = Vec::new();
        let r = change_to_next_living(slots, crew, NextIn { server: true, player_object: true, keep: false }, sound, steps, None, &mut e);
        (r, e)
    }

    /// Tab: the next living character leads and speaks; with the next one down it moves on; with
    /// the whole party down (3 x steps tries) it gives up with 0.
    #[test]
    fn tab_takes_the_next_living_character() {
        let crew = Crew::default();
        let mut s = Slots::new(&[1, 2, 3]);
        let (r, e) = next(&mut s, &crew, true, 1);
        assert_eq!((r, s.ids.clone()), (1, vec![2, 3, 1]));
        assert_eq!(e.iter().filter(|e| matches!(e, Effect::SelectSound(_))).count(), 1);
        // The change itself plays no sound (ChangeCharacter(-2, 0)); Tab's one does.
        let down = Crew { dead: vec![2], ..Default::default() };
        let mut s = Slots::new(&[1, 2, 3]);
        assert_eq!(next(&mut s, &down, true, 1).0, 1);
        assert_eq!(s.ids[0], 3);
        // Everyone else down: budget 3 spent going round, back on the same one: 0.
        let all = Crew { dead: vec![2, 3], ..Default::default() };
        let mut s = Slots::new(&[1, 2, 3]);
        assert_eq!(next(&mut s, &all, true, 1).0, 0);
        assert_eq!(s.ids[0], 1);
        // Two steps pass two living characters.
        let mut s = Slots::new(&[1, 2, 3]);
        assert_eq!(next(&mut s, &crew, false, 2).0, 1);
        assert_eq!(s.ids[0], 3);
        // The gates.
        let mut s = Slots::new(&[1, 2, 3]);
        let mut e = Vec::new();
        assert_eq!(change_to_next_living(&mut s, &crew, NextIn { server: true, player_object: true, keep: false }, true, 0, None, &mut e), 1);
        assert_eq!(change_to_next_living(&mut s, &crew, NextIn { server: false, player_object: true, keep: false }, true, 1, None, &mut e), 0);
        assert_eq!(change_to_next_living(&mut s, &crew, NextIn { server: true, player_object: false, keep: false }, true, 1, None, &mut e), 0);
        assert_eq!(s.ids, vec![1, 2, 3]);
    }

    /// CrownFutureLeader: INVALID is false; a creature without a server creature is dropped; the
    /// one in front becomes the player creature; one behind is SetLeader's index; the visible
    /// lists trade when the driven creature changes; the field is INVALID at the end.
    #[test]
    fn crowning_the_future_leader() {
        let crew = Crew::default();
        let mut s = Slots::new(&[1, 2, 3]);
        let (mut future, mut player) = (INVALID, 1);
        let mut e = Vec::new();
        assert!(!crown_future_leader(&mut s, &crew, &mut future, &mut player, &mut e));
        future = 3;
        assert!(crown_future_leader(&mut s, &crew, &mut future, &mut player, &mut e));
        assert_eq!(e, vec![Effect::SetLeader(2), Effect::SwapVisibility { from: 1, to: 3 }, Effect::SwitchMode { creature: 3, on: true }]);
        assert_eq!((future, s.ids.clone()), (INVALID, vec![3, 1, 2]));
        // In front already: the player creature is set, the server player follows.
        let (mut future, mut player, mut e) = (3, 1, Vec::new());
        assert!(crown_future_leader(&mut s, &crew, &mut future, &mut player, &mut e));
        assert_eq!(player, 3);
        assert_eq!(e, vec![Effect::PlayerCreature(3), Effect::PlayerGameObject(3), Effect::SwapVisibility { from: 1, to: 3 }, Effect::SwitchMode { creature: 3, on: true }]);
        // Already the driven creature: no trade.
        let (mut future, mut player, mut e) = (3, 3, Vec::new());
        crown_future_leader(&mut s, &crew, &mut future, &mut player, &mut e);
        assert!(!e.iter().any(|e| matches!(e, Effect::SwapVisibility { .. })));
        // Gone.
        let gone = Crew { gone: vec![2], ..Default::default() };
        let (mut future, mut player, mut e) = (2, 3, Vec::new());
        assert!(!crown_future_leader(&mut s, &gone, &mut future, &mut player, &mut e));
        assert_eq!(future, INVALID);
        assert!(e.is_empty());
    }

    /// SetPlayerCreature adds to the party only with; SetInParty's answers and the -3 leader
    /// change for the player creature leaving.
    #[test]
    fn the_player_creature_and_the_party_flag() {
        let crew = Crew::default();
        let mut s = Slots::new(&[1, 2]);
        let mut player = 1;
        set_player_creature(&mut player, false, &mut s, 9);
        assert_eq!((player, s.ids.clone()), (9, vec![1, 2]));
        set_player_creature(&mut player, true, &mut s, 3);
        assert_eq!((player, s.ids.clone()), (3, vec![1, 2, 3]));
        set_player_creature(&mut player, true, &mut s, 4);
        assert_eq!(s.ids, vec![1, 2, 3]);
        let mut flag = 1;
        assert_eq!(set_in_party(&mut flag, 1, 3, false, &mut s, &crew), 1);
        assert_eq!(set_in_party(&mut flag, 0, 1, true, &mut s, &crew), 1);
        assert_eq!((flag, s.ids.clone()), (0, vec![2, 3]));
        assert_eq!(set_in_party(&mut flag, 1, 1, false, &mut s, &crew), 1);
        assert_eq!(s.ids, vec![2, 3, 1]);
        assert_eq!(set_in_party(&mut flag, 0, 7, false, &mut s, &crew), 0);
    }
}
