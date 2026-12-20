//! CSWCDoor, the client's door: the pure core of what a door shows and plays.
//!
//! From the engine:
//! - the constructor: the animation shown is 0x2726 (closed); the door's type bytes
//! (+0x?? DoorTypes row, GenericDoors row) are 0xff, its hit-check state 0
//! - AIUpdate: the same clock as the placeable's (`PlaceableClient::ai_update_clock`)
//! then AnimationUpdate, then UpdateAreaTransitionDisplay, then FadeObject
//! - AnimationUpdate: a fire-and-forget animation showing runs its time down; below 0
//! the looping animation is set again and the time left is 0. A looping animation showing lets
//! the first queued play (flag 1): the number shown, the time left set, the entry removed; the
//! opening (0x14e, 0x14f), closing (0x150, 0x151) and destroyed (0x149) transitions play their
//! sound (Play3DOneShotSound at the door, height 1.5, group 0x16): the DoorTypes row's
//! SoundAppType when the first type byte is not 0, else the GenericDoors row's (second byte)
//! then placeableobjsnds.2da's `opened` (opening), `closed` (closing), `destroyed`. Then, whether
//! or not one played, the number shown sets the hit-check state: 0x2726 0, 0x2742
//! 1, 0x2743 2, 0x2758 3
//! - : stores that state and tells the Gob `0` for state 0
//! and `1` for 1..=3 (a closed door is picked by the mouse, an open or broken one is not)
//! - MoveNextDoorState is the animation-event callback LoadModel registers:
//! it moves the server door on at the event "door" or at "done" followed by
//! "opening" or "closing" (compared 7 characters, ignoring case)
//! - SetIsAreaTransition: clears the "trans" animation when turned off; keeps the flag
//! - AddFireAndForgetAnimation: `object_anim::ObjectAnim::add_fire_forget`
//!
//! Not here: UpdateAreaTransitionDisplay's branch for a door with a Gob (the usual
//! one): see `transition_candidate` for the branch without one, which the engine tests with the
//! player's facing and 8 metres.

use crate::client_anim::AnimBase;
use crate::object_anim::{Kind, ObjectAnim, Table};
use tsl_formats::twoda::TwoDA;

/// What a new door shows: closed.
pub const INITIAL: u16 = 0x2726;
/// The area transition prompt looks at doors no farther than this (squared: 64, the distance of exactly 8 m
/// included) ...
pub const TRANSITION_RANGE_SQ: f32 = 64.0;
/// ... and at least 0.866 m ahead along the player's facing (the dot product is not divided by the
/// distance, so the 0.866 is metres, not a cosine; the float dot is compared with the double 0.866).
pub const TRANSITION_COS: f64 = 0.866;

/// CSWCAnimBaseDoor::ServerToClientAnimation. `alt` is the anim base's : the
/// destroyed number 0x2758 plays row 0x14a with it, 0x147 without.
pub fn server_to_client_with(id: u16, alt: bool) -> u16 {
    if id < 0x2759 {
        return match id {
            0x2758 => {
                if alt { 0x14a } else { 0x147 }
            }
            0x271e => 0x148,
            0x2726 => 0x14d,
            0x2742 => 0x14b,
            0x2743 => 0x14c,
            _ => id,
        };
    }
    match id {
        0x275d | 0x27e5..=0x27e8 => 0x148,
        0x27a9 => 0x16e,
        0x281d => 0x158,
        _ => id,
    }
}

/// The mapping with `alt` off (the fn-pointer form `ObjectAnim` holds).
pub fn server_to_client(id: u16) -> u16 {
    server_to_client_with(id, false)
}

/// What CSWCAnimBaseDoor::SetAnimationInternal hands the Gob: the PlayAnimation flags
/// (3 for the transitions that play once, 2 for the loops of the states, none: the empty name).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Play {
    pub flags: u32,
    pub named: bool,
}

pub fn play_of(id: u16) -> Play {
    if id > 0x2743 {
        return match id {
            0x2758 | 0x27a9 => Play { flags: 2, named: true },
            0x275d | 0x27e5..=0x27e8 => Play { flags: 3, named: true },
            _ => Play { flags: 0, named: false },
        };
    }
    if id < 0x2742 {
        if id < 0x271f {
            if id == 0x271e || id == 0x149 || (0x14e..0x152).contains(&id) {
                return Play { flags: 3, named: true };
            }
        } else if id == 0x2726 {
            return Play { flags: 2, named: true };
        }
        return Play { flags: 0, named: false };
    }
    Play { flags: 2, named: true }
}

/// MoveNextDoorState's test of the animation event's name: "door" (the whole name
/// ignoring case), or a name starting "done" and then "opening" or "closing" (seven characters
/// ignoring case). Then the server door moves on.
pub fn is_move_next_door_event(name: &str) -> bool {
    if name.eq_ignore_ascii_case("door") {
        return true;
    }
    let b = name.as_bytes();
    if b.len() >= 4 && b[..4].eq_ignore_ascii_case(b"done") {
        let rest = &b[4..];
        let starts = |w: &[u8]| rest.len() >= w.len() && rest[..w.len()].eq_ignore_ascii_case(w);
        return starts(b"opening") || starts(b"closing");
    }
    false
}

/// value for the Gob: None where the state leaves it alone (a
/// state above 3 is stored and told nothing).
pub fn gob_hit_flag(state: u8) -> Option<bool> {
    match state {
        0 => Some(false),
        1..=3 => Some(true),
        _ => None,
    }
}

/// The hit-check state the number shown sets in AnimationUpdate.
pub fn state_for(current: u16) -> Option<u8> {
    match current {
        0x2726 => Some(0),
        0x2742 => Some(1),
        0x2743 => Some(2),
        0x2758 => Some(3),
        _ => None,
    }
}

/// The column of placeableobjsnds.2da a transition plays.
pub fn transition_sound_column(id: u16) -> Option<&'static str> {
    match id {
        0x14e | 0x14f => Some("opened"),
        0x150 | 0x151 => Some("closed"),
        0x149 => Some("destroyed"),
        _ => None,
    }
}

/// One thing the scene does for the door.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Play3DOneShotSound(resref, position, 1.5, group 0x16).
    OneShot { resref: String, position: [f32; 3], height: f32, group: u32 },
    /// : the Gob's flag.
    GobHitFlag(bool),
}

/// The client door.
#[derive(Clone, Debug)]
pub struct DoorClient {
    pub anim: ObjectAnim,
    pub fade_ms: u32,
    pub position: [f32; 3],
    pub state: u8,
    /// The type bytes: the DoorTypes row, the GenericDoors row. 0xff before they are set.
    pub door_type: u8,
    pub generic_type: u8,
    /// : the door is an area transition.
    pub area_transition: bool,
    /// : the text the door's 'A' record writes last (tsl-net door_apply.rs, `ObjStep::Text` : the
    /// transition's destination as the server's message carries it); CSWCDoor::GetModelName copies it.
    pub model_name: Vec<u8>,
}

impl DoorClient {
    /// CSWCDoor::CSWCDoor.
    pub fn new(position: [f32; 3]) -> DoorClient {
        DoorClient { anim: ObjectAnim::new(Kind::Door, INITIAL, server_to_client), fade_ms: 0, position, state: 0, door_type: 0xff, generic_type: 0xff, area_transition: false, model_name: Vec::new() }
    }

    /// CSWCDoor::GetModelName: a copy (a CExoString constructed from it into the caller's
    /// return slot); SetTransitionObject takes a door's prompt text from it.
    pub fn get_model_name(&self) -> Vec<u8> {
        self.model_name.clone()
    }

    /// AIUpdate's clock: as the placeable's.
    pub fn ai_update_clock(&mut self, dt_ms: u32) {
        self.anim.dt_ms = dt_ms;
        if self.fade_ms != 0 {
            self.fade_ms = self.fade_ms.saturating_sub(dt_ms);
        }
    }

    /// The SoundAppType row of the sound tables for this door: the DoorTypes row's when the first
    /// type byte is not 0, else the GenericDoors row's.
    pub fn sound_app_type(&self, doortypes: &TwoDA, genericdoors: &TwoDA) -> Option<usize> {
        let (table, row) = if self.door_type != 0 { (doortypes, self.door_type) } else { (genericdoors, self.generic_type) };
        table.get(row as usize, "SoundAppType")?.trim().parse::<i32>().ok().and_then(|v| usize::try_from(v).ok())
    }

    /// : the state, and what the Gob is told.
    pub fn set_state(&mut self, state: u8) -> Option<Effect> {
        self.state = state;
        gob_hit_flag(state).map(Effect::GobHitFlag)
    }

    /// CSWCDoor::AnimationUpdate. `sound_app` is `sound_app_type`'s answer, `sounds`
    /// placeableobjsnds.2da.
    pub fn animation_update<B: AnimBase>(&mut self, base: &mut B, t: &Table, sound_app: Option<usize>, sounds: Option<&TwoDA>) -> Vec<Effect> {
        let mut effects = Vec::new();
        if self.anim.showing_fire_and_forget(t) {
            self.anim.remaining = self.anim.remaining.wrapping_sub(self.anim.dt_ms as i32);
            if self.anim.remaining < 0 {
                let looping = self.anim.looping;
                self.anim.set_animation(looping, false, base, t);
                self.anim.remaining = 0;
            }
        }
        if t.looping(self.anim.current, self.anim.map) {
            if let Some((id, speed, time)) = self.anim.top() {
                self.anim.current = id;
                base.play(id, speed, 1, 0.0);
                self.anim.remaining = time as i32;
                self.anim.remove_top();
                if let (Some(column), Some(row), Some(sounds)) = (transition_sound_column(id), sound_app, sounds)
                    && let Some(resref) = sounds.get(row, column)
                {
                    effects.push(Effect::OneShot { resref: resref.to_string(), position: self.position, height: 1.5, group: 0x16 });
                }
            }
            if let Some(state) = state_for(self.anim.current)
                && let Some(e) = self.set_state(state)
            {
                effects.push(e);
            }
        }
        effects
    }

    /// CSWCDoor::SetIsAreaTransition: true when the "trans" animation must be stopped
    /// (turning the flag off); the flag is kept either way.
    pub fn set_is_area_transition(&mut self, on: bool) -> bool {
        self.area_transition = on;
        !on
    }

    /// CSWCDoor::AddFireAndForgetAnimation.
    pub fn add_fire_forget<B: AnimBase>(&mut self, id: u16, base: &mut B) {
        self.anim.add_fire_forget(id, base);
    }
}

/// The animations.2da row a door's open state change queues first (CSWCObject::SetAnimation's
/// transition, `object_anim.rs`): closed to the front open state 0x14e (opening1), to the back
/// 0x14f; the front open state to closed 0x150 (closing1), the back 0x151. States are the
/// server's OpenState: 0 closed, 1 front, 2 back. None for any other change.
pub fn transition_row(was: u8, now: u8) -> Option<u16> {
    match (was, now) {
        (0, 1) => Some(0x14e),
        (0, 2) => Some(0x14f),
        (1, 0) => Some(0x150),
        (2, 0) => Some(0x151),
        _ => None,
    }
}

/// The three tables a door's sound comes from.
pub struct DoorSounds {
    pub doortypes: TwoDA,
    pub genericdoors: TwoDA,
    pub sounds: TwoDA,
}

impl DoorSounds {
    /// The sound the transition from open state `was` to `now` plays for a door of the DoorTypes
    /// row `door_type` (0: a generic door) and the GenericDoors row `generic_type`, at `position`.
    pub fn for_change(&self, door_type: u8, generic_type: u8, was: u8, now: u8, position: [f32; 3]) -> Option<Effect> {
        let id = transition_row(was, now)?;
        let mut door = DoorClient::new(position);
        door.door_type = door_type;
        door.generic_type = generic_type;
        let row = door.sound_app_type(&self.doortypes, &self.genericdoors)?;
        let resref = self.sounds.get(row, transition_sound_column(id)?)?;
        Some(Effect::OneShot { resref: resref.to_string(), position, height: 1.5, group: 0x16 })
    }
}

pub fn transition_candidate(facing: [f32; 3], to_door: [f32; 3]) -> Option<f32> {
    use crate::world_objects::{fcom, length_squared, parity};
    let w = f64::from;
    let dot = (w(facing[2]) * w(to_door[2]) + (w(facing[1]) * w(to_door[1]) + w(facing[0]) * w(to_door[0]))) as f32;
    // `jp` after `test ah, 0x41`: on above 0 or unordered.
    if !parity(fcom(w(dot), 0.0), 0x41) {
        return None;
    }
    let dist_sq = length_squared(to_door);
    if parity(fcom(w(dist_sq), f64::from(TRANSITION_RANGE_SQ)), 0x41) || fcom(w(dot), TRANSITION_COS) & 0x01 != 0 {
        return None;
    }
    Some(dot)
}

/// Whether the offered door replaces the one on offer, for the branch without a Gob ( end
/// there): nothing on offer (the id 0x7f000000), or this door is nearer to the player than the one
/// offered. The branch WITH a Gob compares the other way round (the door is offered when the one on
/// offer is the nearer: world_objects/door.rs `update_area_transition_display`, the game's own).
pub fn replaces_offer(offered_id: u32, door_dist_sq: f32, offered_dist_sq: f32) -> bool {
    offered_id == 0x7f00_0000 || door_dist_sq < offered_dist_sq
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Base {
        played: Vec<(u16, f32, u32)>,
    }
    impl AnimBase for Base {
        fn has(&self, _id: u16) -> bool {
            true
        }
        fn length_ms(&self, _id: u16) -> f32 {
            2000.0
        }
        fn time_ms(&self, _id: u16) -> f32 {
            0.0
        }
        fn play(&mut self, id: u16, speed: f32, flags: u32, _start: f32) {
            self.played.push((id, speed, flags));
        }
        fn overlay(&mut self, _id: u16, _speed: f32, _flags: u32) {}
    }

    fn rows() -> Table {
        let mut t = TwoDA::new(["name", "looping", "fireforget", "stationary"].map(String::from).to_vec());
        for row in 0..0x200u32 {
            let (looping, ff) = match row {
                0x14b..=0x14d | 0x147 | 0x14a => (1, 0),
                0x149 | 0x14e..=0x151 => (0, 1),
                _ => (0, 0),
            };
            t.push_row(row.to_string(), vec!["x".into(), looping.to_string(), ff.to_string(), "1".into()]);
        }
        Table::new(&t)
    }

    fn sounds() -> TwoDA {
        let mut t = TwoDA::new(["label", "opened", "closed", "destroyed", "used"].map(String::from).to_vec());
        t.push_row("0", ["a", "d_open", "d_close", "d_dead", ""].map(String::from).to_vec());
        t
    }

    #[test]
    fn the_anim_base_numbers_and_flags_are_expected() {
        assert_eq!(server_to_client_with(0x2758, false), 0x147);
        assert_eq!(server_to_client_with(0x2758, true), 0x14a);
        assert_eq!(server_to_client(0x2726), 0x14d);
        assert_eq!(server_to_client(0x2742), 0x14b);
        assert_eq!(server_to_client(0x2743), 0x14c);
        assert_eq!(server_to_client(0x271e), 0x148);
        assert_eq!(server_to_client(0x27e6), 0x148);
        assert_eq!(server_to_client(0x27a9), 0x16e);
        assert_eq!(server_to_client(0x281d), 0x158);
        assert_eq!(server_to_client(0x14e), 0x14e);
        assert_eq!(play_of(0x2726), Play { flags: 2, named: true });
        assert_eq!(play_of(0x2742), Play { flags: 2, named: true });
        assert_eq!(play_of(0x2743), Play { flags: 2, named: true });
        assert_eq!(play_of(0x2758), Play { flags: 2, named: true });
        assert_eq!(play_of(0x27a9), Play { flags: 2, named: true });
        assert_eq!(play_of(0x14e), Play { flags: 3, named: true });
        assert_eq!(play_of(0x151), Play { flags: 3, named: true });
        assert_eq!(play_of(0x149), Play { flags: 3, named: true });
        assert_eq!(play_of(0x271e), Play { flags: 3, named: true });
        assert_eq!(play_of(0x275d), Play { flags: 3, named: true });
        assert_eq!(play_of(0x152), Play { flags: 0, named: false });
        assert_eq!(play_of(0x14d), Play { flags: 0, named: false });
        assert_eq!(play_of(0x2759), Play { flags: 0, named: false });
    }

    #[test]
    fn the_move_next_door_state_events() {
        assert!(is_move_next_door_event("door"));
        assert!(is_move_next_door_event("DOOR"));
        assert!(!is_move_next_door_event("doors"));
        assert!(is_move_next_door_event("doneopening"));
        assert!(is_move_next_door_event("DoneClosing"));
        assert!(is_move_next_door_event("doneopening2"), "only seven characters are compared");
        assert!(!is_move_next_door_event("done"));
        assert!(!is_move_next_door_event("doneopen"));
        assert!(!is_move_next_door_event("opening"));
    }

    #[test]
    fn get_model_name_copies_the_text_at_0x140() {
        let mut d = DoorClient::new([0.0; 3]);
        assert!(d.get_model_name().is_empty());
        d.model_name = b"Telos Citadel Station - Residential 082 West".to_vec();
        let copy = d.get_model_name();
        assert_eq!(copy, d.model_name);
        let mut p = crate::gui_areatrans::AreaTransition::new(80);
        p.set_transition_object(5, [0.0; 3], || Some((crate::gui_areatrans::Object::Door, String::from_utf8_lossy(&d.get_model_name()).into_owned())));
        assert_eq!(p.text, "Residential 082 West");
    }

    #[test]
    fn the_gob_flag_follows_the_state() {
        let mut d = DoorClient::new([0.0; 3]);
        assert_eq!(d.set_state(1), Some(Effect::GobHitFlag(true)));
        assert_eq!(d.set_state(0), Some(Effect::GobHitFlag(false)));
        assert_eq!(d.set_state(3), Some(Effect::GobHitFlag(true)));
        assert_eq!(d.set_state(9), None);
        assert_eq!(d.state, 9);
        assert_eq!(state_for(0x2726), Some(0));
        assert_eq!(state_for(0x2742), Some(1));
        assert_eq!(state_for(0x2743), Some(2));
        assert_eq!(state_for(0x2758), Some(3));
        assert_eq!(state_for(0x14e), None);
    }

    #[test]
    fn opening_plays_its_sound_then_the_open_state_clears_the_mouse_flag_and_the_loop_returns() {
        let t = rows();
        let s = sounds();
        let mut base = Base { played: vec![] };
        let mut d = DoorClient::new([4.0, 5.0, 0.0]);
        d.anim.current = 0x2726;
        d.anim.looping = 0x2726;
        // Row 0x14d (closed) is a loop in the stub: the opening transition is queued.
        d.add_fire_forget(0x14e, &mut base);
        assert_eq!(d.anim.queue[0].time, 2000);
        d.anim.dt_ms = 16;
        let e = d.animation_update(&mut base, &t, Some(0), Some(&s));
        assert_eq!(base.played, vec![(0x14e, 1.0, 1)]);
        assert_eq!(e[0], Effect::OneShot { resref: "d_open".into(), position: [4.0, 5.0, 0.0], height: 1.5, group: 0x16 });
        // The number shown is 0x14e now, not one of the four states: no flag told.
        assert_eq!(e.len(), 1);
        assert_eq!(d.anim.remaining, 2000);
        // The transition runs down and the looping animation is set again; the door's time left is 0.
        d.anim.looping = 0x2742;
        let mut told = vec![];
        for _ in 0..130 {
            d.anim.dt_ms = 16;
            told.extend(d.animation_update(&mut base, &t, Some(0), Some(&s)));
        }
        assert_eq!(d.anim.current, 0x2742);
        assert!(told.contains(&Effect::GobHitFlag(true)), "{told:?}");
        assert_eq!(d.state, 1);
    }

    #[test]
    fn closing_and_destroyed_sounds_and_a_door_without_sound_rows() {
        let t = rows();
        let s = sounds();
        let mut base = Base { played: vec![] };
        let mut d = DoorClient::new([0.0; 3]);
        d.anim.current = 0x2742;
        d.anim.looping = 0x2742;
        d.add_fire_forget(0x150, &mut base);
        let e = d.animation_update(&mut base, &t, Some(0), Some(&s));
        assert!(matches!(&e[0], Effect::OneShot { resref, .. } if resref == "d_close"));
        d.anim.current = 0x2742;
        d.add_fire_forget(0x149, &mut base);
        let e = d.animation_update(&mut base, &t, Some(0), Some(&s));
        assert!(matches!(&e[0], Effect::OneShot { resref, .. } if resref == "d_dead"));
        d.anim.current = 0x2742;
        d.add_fire_forget(0x14f, &mut base);
        assert!(d.animation_update(&mut base, &t, None, Some(&s)).iter().all(|e| matches!(e, Effect::GobHitFlag(_))), "no SoundAppType: no sound");
    }

    #[test]
    fn the_sound_row_comes_from_the_door_type_unless_its_byte_is_zero() {
        let mut doortypes = TwoDA::new(["label", "SoundAppType"].map(String::from).to_vec());
        for i in 0..3 {
            doortypes.push_row(i.to_string(), vec!["x".into(), (10 + i).to_string()]);
        }
        let mut generic = TwoDA::new(["label", "SoundAppType"].map(String::from).to_vec());
        for i in 0..4 {
            generic.push_row(i.to_string(), vec!["g".into(), (20 + i).to_string()]);
        }
        let mut d = DoorClient::new([0.0; 3]);
        assert_eq!((d.door_type, d.generic_type), (0xff, 0xff), "the constructor");
        d.door_type = 2;
        d.generic_type = 3;
        assert_eq!(d.sound_app_type(&doortypes, &generic), Some(12));
        d.door_type = 0;
        assert_eq!(d.sound_app_type(&doortypes, &generic), Some(23));
        d.generic_type = 9;
        assert_eq!(d.sound_app_type(&doortypes, &generic), None);
    }

    #[test]
    fn the_transition_candidate_is_ahead_near_and_at_least_0_866_along_the_facing() {
        let f = [1.0, 0.0, 0.0];
        assert_eq!(transition_candidate(f, [3.0, 0.0, 0.0]), Some(3.0));
        // Behind, level, or too far.
        assert_eq!(transition_candidate(f, [-3.0, 0.0, 0.0]), None);
        assert_eq!(transition_candidate(f, [0.0, 3.0, 0.0]), None);
        assert_eq!(transition_candidate(f, [8.0, 0.0, 0.0]), Some(8.0));
        assert_eq!(transition_candidate(f, [8.001, 0.0, 0.0]), None);
        assert_eq!(transition_candidate(f, [7.9, 0.0, 0.0]), Some(7.9));
        // The dot is a length, not a cosine: 0.8 m ahead is too little, 0.9 m is enough.
        assert_eq!(transition_candidate(f, [0.8, 0.0, 0.0]), None, "dot 0.8 is under 0.866");
        assert_eq!(transition_candidate(f, [0.9, 0.1, 0.0]), Some(0.9));
        assert!(replaces_offer(0x7f00_0000, 50.0, 1.0));
        assert!(replaces_offer(5, 4.0, 9.0));
        assert!(!replaces_offer(5, 9.0, 9.0));
    }

    #[test]
    fn an_open_state_change_plays_the_openings_or_closings_sound_of_its_doors_row() {
        assert_eq!(transition_row(0, 1), Some(0x14e));
        assert_eq!(transition_row(0, 2), Some(0x14f));
        assert_eq!(transition_row(1, 0), Some(0x150));
        assert_eq!(transition_row(2, 0), Some(0x151));
        assert_eq!(transition_row(1, 2), None);
        assert_eq!(transition_row(0, 0), None);
        let mut doortypes = TwoDA::new(["label", "SoundAppType"].map(String::from).to_vec());
        doortypes.push_row("0", vec!["generic".into(), "".into()]);
        doortypes.push_row("1", vec!["metal".into(), "0".into()]);
        let mut generic = TwoDA::new(["label", "SoundAppType"].map(String::from).to_vec());
        generic.push_row("0", vec!["a".into(), "".into()]);
        generic.push_row("1", vec!["b".into(), "0".into()]);
        let s = DoorSounds { doortypes, genericdoors: generic, sounds: sounds() };
        let at = [1.0, 2.0, 3.0];
        // A generic door (DoorTypes row 0) reads its GenericDoors row.
        assert_eq!(s.for_change(0, 1, 0, 1, at), Some(Effect::OneShot { resref: "d_open".into(), position: at, height: 1.5, group: 0x16 }));
        assert!(matches!(s.for_change(1, 0, 2, 0, at), Some(Effect::OneShot { resref, .. }) if resref == "d_close"));
        // A row without a SoundAppType: silent.
        assert_eq!(s.for_change(0, 0, 0, 1, at), None);
        assert_eq!(s.for_change(0, 1, 1, 2, at), None);
    }

    /// The install's tables: every door of a generic row that has a SoundAppType gets opening and
    /// closing sounds from placeableobjsnds.2da. Skipped without the install.
    #[test]
    fn the_install_tables_give_a_generic_door_its_sounds() {
        let Some(dir) = std::env::var_os("TSL_DIR").map(std::path::PathBuf::from).or_else(crate::steam_install) else {
            eprintln!("skipped: no KOTOR II install");
            return;
        };
        if !dir.join("chitin.key").is_file() {
            eprintln!("skipped: no KOTOR II install");
            return;
        }
        let mut res = crate::resources::Resources::new(&dir, None, crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let table = |res: &mut crate::resources::Resources, n: &str| {
            let t = res.table(n).unwrap_or_else(|| panic!("{n}.2da"));
            TwoDA::parse(&t.write().unwrap()).unwrap()
        };
        let s = DoorSounds { doortypes: table(&mut res, "doortypes"), genericdoors: table(&mut res, "genericdoors"), sounds: table(&mut res, "placeableobjsnds") };
        let mut with_sound = 0;
        for generic in 0..s.genericdoors.rows() {
            let Some(open) = s.for_change(0, generic as u8, 0, 1, [0.0; 3]) else { continue };
            let Some(close) = s.for_change(0, generic as u8, 1, 0, [0.0; 3]) else { continue };
            with_sound += 1;
            let (Effect::OneShot { resref: o, .. }, Effect::OneShot { resref: c, .. }) = (open, close) else { unreachable!() };
            assert!(!o.is_empty() && !c.is_empty());
        }
        assert!(with_sound > 3, "{with_sound} generic doors with sounds");
        for column in ["opened", "closed", "destroyed"] {
            assert!(s.sounds.column(column).is_some(), "{column}");
        }
    }

    #[test]
    fn set_is_area_transition_stops_the_trans_animation_when_turned_off() {
        let mut d = DoorClient::new([0.0; 3]);
        assert!(!d.set_is_area_transition(true));
        assert!(d.area_transition);
        assert!(d.set_is_area_transition(false));
        assert!(!d.area_transition);
    }
}
