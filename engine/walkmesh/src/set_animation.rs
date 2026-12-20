//! The animation a creature holds after CSWSCreature::SetAnimation, the virtual at
//! 0x7c every walk handler calls with the animation it wants.
//!
//! The handlers ask for WALK (0x2712), RUN (0x2714), READY (10000) or PAUSE (0x2711); what
//! lands in the creature's is not always that:
//!
//! The server reads the client's options and party here (the injured gait is the client's to
//! show, but the server's field is what the clients are sent and what WalkUpdateLocation reads
//! its speed by: it reads none for 0x276d and 0x276e, see `walk_update_location`). The rest of
//! the function (the client creature's AnimationFireAndForget, the dirty flag) changes nothing
//! the walk reads.

use crate::walk::{READY, animation::{RUN, WALK}};

/// ANIMATION_PAUSE (10001): the pause stance of a creature in combat.
pub const PAUSE: u32 = 0x2711;
/// What a creature below a fifth of its hit points walks and runs as.
pub const INJURED_WALK: u32 = 0x276d;
pub const INJURED_RUN: u32 = 0x276e;
/// What a creature in stealth mode walks and runs as, without feat 0xc5.
pub const STEALTH_WALK: u32 = 0x2795;
/// The feat the stealth gait test asks about.
pub const FEAT_STEALTH_GAIT: u32 = 0xc5;
/// The animations a dead creature takes (the ones that kill, and a party member's fall).
pub const DEATH_ANIMATIONS: [u32; 3] = [0x2716, 0x2718, 0x27ac];

/// The ambient animation states 2 to 17 and the animation each stands for (the jump table at
/// indexed by the state less 2).
pub const FORM_ANIMATIONS: [u32; 16] =
    [0x274a, 0x2718, 0x2716, 0x27a6, 0x2785, 0x278c, 0x2786, 0x28a0, 0x28a1, 0x2799, 0x279a, 0x28a2, 0x27ac, 0x279b, 0x28b0, 0x28b2];

/// A creature below this share of its hit points is injured.
pub const INJURED_BELOW: f32 = 0.2;

/// What SetAnimation asks of the creature it is called on.
pub trait AnimationWorld {
    /// The virtual at 0x94 (GetDead): 1 for a dead creature (never a party member).
    fn dead(&mut self) -> u32;
    /// : a member of the party.
    fn party_member(&mut self) -> bool;
    /// The virtual at 0x9c with 0 (GetCurrentHitPoints), as the short it returns.
    fn current_hit_points(&mut self) -> i16;
    /// The virtual at 0x98 with 1 (GetMaxHitPoints), as the short it returns.
    fn max_hit_points(&mut self) -> i16;
    /// a byte: the ambient animation state (the creature's form).
    fn ambient_state(&mut self) -> u8;
    /// : in combat.
    fn in_combat(&mut self) -> bool;
    /// : appearance.2da's DisableInjuredAnim.
    fn injured_anim_disabled(&mut self) -> bool;
    /// What the client says about the injured gait: its camera mode
    /// is not 5, or the party's first character exists and is another creature than this one.
    /// A server with no client (tsl-sim) answers false: the injured gait is for a client to
    /// show, and a creature that held it would walk at a speed the engine never sets.
    fn shows_injured_gait(&mut self) -> bool;
    fn stealthed(&mut self) -> bool;
    /// CSWSCreatureStats::HasFeat on the creature's stats.
    fn has_feat(&mut self, feat: u32) -> bool;
}

/// The animation a request for PAUSE (10000) or READY (10001) becomes for a creature whose ambient
/// animation state is 2..=17 (the first rule above): its form's. `requested` otherwise
/// and for every other request. The dead-creature rule is not applied (the death effect asks
/// before its hit points drop, so the creature that dies takes its death form).
pub fn form_animation(ambient_state: u8, requested: u32) -> u32 {
    match (requested, ambient_state) {
        (PAUSE | READY, 2..=17) => FORM_ANIMATIONS[usize::from(ambient_state) - 2],
        _ => requested,
    }
}

/// CSWSCreature::IsInjured: the creature's appearance allows it and its hit points
/// over its maximum, as the float the code stores them as, are below 0.2. A quotient that is
/// not a number (0 over 0) is not below anything; a negative over 0 is.
pub fn injured<W: AnimationWorld + ?Sized>(world: &mut W) -> bool {
    if world.injured_anim_disabled() {
        return false;
    }
    let hit_points = world.current_hit_points();
    let maximum = world.max_hit_points();
    // `fild; fild; fdivr; fstp dword`: the quotient stored as a float; `fcompp; test ah, 0x41;
    // jne`: injured only when 0.2 is above it (ordered).
    let ratio = (f64::from(hit_points) / f64::from(maximum)) as f32;
    ratio < INJURED_BELOW
}

/// The animation the creature holds after SetAnimation(`requested`): None when the creature
/// keeps the one it had (a dead creature asked for anything but a death animation).
pub fn animation_after<W: AnimationWorld + ?Sized>(world: &mut W, requested: u32) -> Option<u32> {
    let mut animation = requested;
    if requested == PAUSE || requested == READY {
        let state = world.ambient_state();
        animation = match state {
            2..=17 => FORM_ANIMATIONS[usize::from(state) - 2],
            _ if world.in_combat() => PAUSE,
            _ => READY,
        };
    } else if requested == u32::MAX {
        animation = READY;
    }
    // Only a walk or a run is changed below (the first step never gives either).
    if animation == WALK || animation == RUN {
        if world.shows_injured_gait() && injured(world) {
            animation = if animation == WALK { INJURED_WALK } else { INJURED_RUN };
        } else if world.stealthed() && !world.has_feat(FEAT_STEALTH_GAIT) {
            animation = STEALTH_WALK;
        }
    }
    // The dead keep their animation (a party member at 0 hit points is dying, not dead).
    let down = world.dead() != 0 || (world.party_member() && world.current_hit_points() <= 0);
    if down && !DEATH_ANIMATIONS.contains(&animation) {
        return None;
    }
    Some(animation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_animation_of_a_pause_or_ready_request() {
        // The jump table at : states 2..=17 are the 16 forms; the death's 3 and 4 are
        // 0x2718 and 0x2716.
        for state in 2..=17u8 {
            for asked in [PAUSE, READY] {
                assert_eq!(form_animation(state, asked), FORM_ANIMATIONS[usize::from(state) - 2]);
            }
        }
        assert_eq!((form_animation(3, READY), form_animation(4, READY)), (0x2718, 0x2716));
        // No form (0, 1, 18 and over), or a request that is neither: as asked.
        for state in [0u8, 1, 18, 255] {
            assert_eq!(form_animation(state, READY), READY);
        }
        assert_eq!(form_animation(4, WALK), WALK);
        assert_eq!(form_animation(4, 0x2716), 0x2716);
    }

    /// A creature as SetAnimation asks about it.
    #[derive(Clone)]
    struct Creature {
        hit_points: i16,
        maximum: i16,
        party: bool,
        dead: bool,
        state: u8,
        combat: bool,
        disabled: bool,
        client: bool,
        stealth: bool,
        feats: Vec<u32>,
    }

    impl Creature {
        /// A healthy creature out of combat, in the default form, under a client that shows the
        /// injured gait.
        fn new() -> Creature {
            Creature { hit_points: 40, maximum: 40, party: false, dead: false, state: 0, combat: false, disabled: false, client: true, stealth: false, feats: Vec::new() }
        }

        fn hurt(hit_points: i16) -> Creature {
            Creature { hit_points, ..Creature::new() }
        }
    }

    impl AnimationWorld for Creature {
        fn dead(&mut self) -> u32 {
            u32::from(self.dead)
        }
        fn party_member(&mut self) -> bool {
            self.party
        }
        fn current_hit_points(&mut self) -> i16 {
            self.hit_points
        }
        fn max_hit_points(&mut self) -> i16 {
            self.maximum
        }
        fn ambient_state(&mut self) -> u8 {
            self.state
        }
        fn in_combat(&mut self) -> bool {
            self.combat
        }
        fn injured_anim_disabled(&mut self) -> bool {
            self.disabled
        }
        fn shows_injured_gait(&mut self) -> bool {
            self.client
        }
        fn stealthed(&mut self) -> bool {
            self.stealth
        }
        fn has_feat(&mut self, feat: u32) -> bool {
            self.feats.contains(&feat)
        }
    }

    fn after(c: &mut Creature, requested: u32) -> Option<u32> {
        animation_after(c, requested)
    }

    #[test]
    fn a_party_member_below_a_fifth_walks_and_runs_injured() {
        let mut c = Creature { party: true, ..Creature::hurt(6) };
        assert_eq!(after(&mut c, WALK), Some(INJURED_WALK));
        assert_eq!(after(&mut c, RUN), Some(INJURED_RUN));
        // Exactly a fifth is not below it: 8 over 40 is the float 0.2 itself.
        let mut c = Creature { party: true, ..Creature::hurt(8) };
        assert_eq!(after(&mut c, WALK), Some(WALK));
        let mut c = Creature { party: true, ..Creature::hurt(7) };
        assert_eq!(after(&mut c, RUN), Some(INJURED_RUN));
    }

    #[test]
    fn a_healthy_creature_walks_and_runs_plainly() {
        let mut c = Creature::new();
        assert_eq!(after(&mut c, WALK), Some(WALK));
        assert_eq!(after(&mut c, RUN), Some(RUN));
        assert_eq!(after(&mut c, 0x2713), Some(0x2713));
    }

    #[test]
    fn the_injured_gait_is_the_clients_to_show_and_the_appearance_to_allow() {
        let mut c = Creature { client: false, party: true, ..Creature::hurt(1) };
        assert_eq!(after(&mut c, WALK), Some(WALK));
        let mut c = Creature { disabled: true, party: true, ..Creature::hurt(1) };
        assert_eq!(after(&mut c, RUN), Some(RUN));
    }

    #[test]
    fn only_a_walk_or_a_run_is_the_injured_gait() {
        let mut c = Creature { party: true, ..Creature::hurt(1) };
        assert_eq!(after(&mut c, 0x2713), Some(0x2713));
        assert_eq!(after(&mut c, READY), Some(READY));
        assert_eq!(after(&mut c, 0x2715), Some(0x2715));
    }

    #[test]
    fn the_ratio_is_stored_as_a_float_and_compared_as_the_code_does() {
        assert!(injured(&mut Creature { hit_points: -3, maximum: 0, ..Creature::new() }));
        assert!(!injured(&mut Creature { hit_points: 0, maximum: 0, ..Creature::new() }));
        assert!(!injured(&mut Creature { hit_points: 5, maximum: 0, ..Creature::new() }));
        assert!(injured(&mut Creature { hit_points: 0, maximum: 1, ..Creature::new() }));
        assert!(injured(&mut Creature { hit_points: -9, maximum: 12, ..Creature::new() }));
        // 1 over 5 is the double 0.2, stored as the float 0.2: not below it.
        assert!(!injured(&mut Creature { hit_points: 1, maximum: 5, ..Creature::new() }));
        assert!(injured(&mut Creature { hit_points: 1999, maximum: 10000, ..Creature::new() }));
        assert!(!injured(&mut Creature { hit_points: 2001, maximum: 10000, ..Creature::new() }));
    }

    /// The tour's lines: PAUSE asked of a creature out of combat is stored as 0x2710 (the game
    /// 0x2710, Rust 0x2711).
    #[test]
    fn pause_out_of_combat_is_ready() {
        let mut c = Creature::new();
        assert_eq!(after(&mut c, PAUSE), Some(READY));
        assert_eq!(after(&mut c, READY), Some(READY));
        assert_eq!(after(&mut c, u32::MAX), Some(READY));
    }

    /// The arena's line for walker 0x30a: READY asked of a creature in combat is stored as 0x2711
    /// (the game 0x2711, Rust 0x2710).
    #[test]
    fn ready_in_combat_is_pause() {
        let mut c = Creature { combat: true, ..Creature::new() };
        assert_eq!(after(&mut c, READY), Some(PAUSE));
        assert_eq!(after(&mut c, PAUSE), Some(PAUSE));
        assert_eq!(after(&mut c, u32::MAX), Some(READY));
    }

    #[test]
    fn the_form_decides_the_stance_first() {
        for state in 2u8..=17 {
            let mut c = Creature { state, combat: true, ..Creature::new() };
            let expected = FORM_ANIMATIONS[usize::from(state) - 2];
            assert_eq!(after(&mut c, READY), Some(expected), "state {state}");
            assert_eq!(after(&mut c, PAUSE), Some(expected), "state {state}");
            assert_eq!(after(&mut c, WALK), Some(WALK), "state {state}");
        }
        for state in [0u8, 1, 18, 200, 255] {
            let mut c = Creature { state, ..Creature::new() };
            assert_eq!(after(&mut c, PAUSE), Some(READY), "state {state}");
        }
        // The table at : state 3 is 0x2718, 4 is 0x2716, 0xe is 0x27ac.
        assert_eq!(FORM_ANIMATIONS[3 - 2], 0x2718);
        assert_eq!(FORM_ANIMATIONS[4 - 2], 0x2716);
        assert_eq!(FORM_ANIMATIONS[0xe - 2], 0x27ac);
    }

    #[test]
    fn stealth_without_the_feat_is_the_stealth_gait() {
        let mut c = Creature { stealth: true, ..Creature::new() };
        assert_eq!(after(&mut c, WALK), Some(STEALTH_WALK));
        assert_eq!(after(&mut c, RUN), Some(STEALTH_WALK));
        assert_eq!(after(&mut c, READY), Some(READY));
        c.feats.push(FEAT_STEALTH_GAIT);
        assert_eq!(after(&mut c, RUN), Some(RUN));
        // The injured gait comes before it.
        let mut c = Creature { stealth: true, party: true, ..Creature::hurt(1) };
        assert_eq!(after(&mut c, WALK), Some(INJURED_WALK));
        let mut c = Creature { stealth: true, party: true, client: false, ..Creature::hurt(1) };
        assert_eq!(after(&mut c, WALK), Some(STEALTH_WALK));
    }

    #[test]
    fn the_dead_keep_their_animation_but_for_a_death() {
        let mut c = Creature { dead: true, ..Creature::hurt(0) };
        assert_eq!(after(&mut c, READY), None);
        assert_eq!(after(&mut c, WALK), None);
        assert_eq!(after(&mut c, 0x2716), Some(0x2716));
        assert_eq!(after(&mut c, 0x2718), Some(0x2718));
        assert_eq!(after(&mut c, 0x27ac), Some(0x27ac));
        // A form animation that is a death one is let through (state 4 is 0x2716).
        let mut c = Creature { dead: true, state: 4, ..Creature::hurt(0) };
        assert_eq!(after(&mut c, READY), Some(0x2716));
    }

    #[test]
    fn a_party_member_at_zero_is_down_but_not_dead() {
        let mut c = Creature { party: true, ..Creature::hurt(0) };
        assert_eq!(c.dead(), 0);
        assert_eq!(after(&mut c, READY), None);
        assert_eq!(after(&mut c, PAUSE), None);
        let mut c = Creature { party: true, ..Creature::hurt(1) };
        assert_eq!(after(&mut c, READY), Some(READY));
        // Not a party member: only GetDead decides (the runtime asks the virtual).
        let mut c = Creature::hurt(-5);
        assert_eq!(after(&mut c, READY), Some(READY));
    }
}
