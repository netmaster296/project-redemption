//! Pops the subject, the alignment, the shift, then (argc 4 or more) "don't modify NPCs" (default
//! 0); a failed pop is -2001. A subject GetCreatureByGameObjectID doesn't find: nothing. Else, with
//! `a` the stats' good/evil as it is before the call:
//! - alignment 1 (neutral): toward 50 - above 50 the shift is `-min(shift, a - 50)` (the game's
//! `-shift > -(a - 50)` test), else `min(shift, 50 - a)`; 2 (light): `shift`; 3 (dark): `-shift`
//! anything else 0 (each kept as a short)
//! - on the stats (tsl-rules' `stats_rest::shift_alignment`)
//! - when the flag is 0: a CSWCCMessageData (new, 0x34) with integer 0 the alignment and 1 the
//! shift as popped, or for alignment 1 integer 0 = 3 when `a` was above 50 (else 2) and 1 =
//! abs(shift); CSWSCreature::SendFeedbackMessage(0x6c, it); then for a party
//! member and a shift that isn't 0, the in-game GUI's.
//!
//! Returns 0.

use super::presentation::{Done, POP_FAILED, Stack};
use super::script_routines::Handler;

pub const ADJUST_ALIGNMENT: u16 = 201;

pub const HANDLERS: &[Handler] = &[Handler { address: 0x0066cb50, size: 1630, routines: &[201], pop_codes: 2, push_codes: 0, name: "AdjustAlignment" }];

pub const DARK_TOTAL: &str = "G_PC_Dark_Total";
pub const LIGHT_TOTAL: &str = "G_PC_Light_Total";
pub const FEEDBACK: u16 = 0x6c;
pub const GUI_NOTICE: i32 = 4;
pub const TOTAL_CAP: u8 = 0x7f;

/// What the handler does, in the game's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlignmentCall {
    /// on the global variable table.
    SetGlobalNumber { name: &'static str, value: u8 },
    /// on the creature's stats.
    Shift { creature: u32, amount: i16, quiet: i32 },
    /// SendFeedbackMessage(0x6c, a message with these integers, in their Set order).
    Feedback { creature: u32, message: u16, ints: [(u32, i32); 2] },
    /// on the client's in-game GUI.
    GuiNotice { kind: i32, value: i32 },
}

pub trait AlignmentEnv {
    /// CServerExoApp::GetCreatureByGameObjectID is not null.
    fn is_creature(&mut self, id: u32) -> bool;
    /// The stats'.
    fn good_evil(&mut self, creature: u32) -> i16;
    /// is not 0.
    fn player_created(&mut self, creature: u32) -> bool;
    /// is not 0.
    fn party_member(&mut self, creature: u32) -> bool;
    /// : the number's byte (0 when there is none).
    fn global_number(&mut self, name: &'static str) -> u8;
    fn call(&mut self, call: AlignmentCall);
}

fn grow_total(env: &mut dyn AlignmentEnv, name: &'static str, by: i32) {
    let v = env.global_number(name) as i8 as i32;
    if v >= TOTAL_CAP as i32 {
        return;
    }
    let sum = v.wrapping_add(by);
    let value = if sum > TOTAL_CAP as i32 { TOTAL_CAP } else { sum as u8 };
    env.call(AlignmentCall::SetGlobalNumber { name, value });
}

/// The shift the handler works out (a short) for the alignment, the popped shift and `a`.
pub fn shift_for(alignment: i32, shift: i32, a: i16) -> i16 {
    let a = a as i32;
    match alignment {
        1 if a > 0x32 => {
            let toward = (a - 0x32).wrapping_neg();
            (if shift.wrapping_neg() > toward { shift.wrapping_neg() } else { toward }) as i16
        }
        1 => {
            let room = 0x32 - a;
            (if shift < room { shift } else { room }) as i16
        }
        2 => shift as i16,
        3 => shift.wrapping_neg() as i16,
        _ => 0,
    }
}

/// Run the handler: None for another routine.
pub fn run(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn AlignmentEnv) -> Option<Done> {
    if routine != ADJUST_ALIGNMENT {
        return None;
    }
    let failed = Done { code: POP_FAILED, push: None };
    let (Some(subject), Some(alignment), Some(amount)) = (stack.object(), stack.int(), stack.int()) else { return Some(failed) };
    let quiet = if argc >= 4 {
        match stack.int() {
            Some(v) => v,
            None => return Some(failed),
        }
    } else {
        0
    };
    let done = Done { code: 0, push: None };
    if !env.is_creature(subject) {
        return Some(done);
    }
    let a = env.good_evil(subject);
    let shift = shift_for(alignment, amount, a);
    if (1..=3).contains(&alignment) && env.player_created(subject) && quiet == 0 {
        match alignment {
            1 if shift < 0 => grow_total(env, DARK_TOTAL, -(shift as i32)),
            1 if shift > 0 => grow_total(env, LIGHT_TOTAL, shift as i32),
            2 => grow_total(env, LIGHT_TOTAL, shift as i32),
            3 => grow_total(env, DARK_TOTAL, -(shift as i32)),
            _ => {}
        }
    }
    env.call(AlignmentCall::Shift { creature: subject, amount: shift, quiet });
    if quiet == 0 {
        let ints = if alignment != 1 { [(0, alignment), (1, amount)] } else { [(0, if a > 0x32 { 3 } else { 2 }), (1, amount.wrapping_abs())] };
        env.call(AlignmentCall::Feedback { creature: subject, message: FEEDBACK, ints });
        if shift != 0 && env.party_member(subject) {
            env.call(AlignmentCall::GuiNotice { kind: GUI_NOTICE, value: shift as i32 });
        }
    }
    Some(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::presentation::Args;
    use crate::vm::Value;

    #[derive(Default)]
    struct World {
        a: i16,
        player: bool,
        party: bool,
        dark: u8,
        light: u8,
        calls: Vec<AlignmentCall>,
    }

    impl AlignmentEnv for World {
        fn is_creature(&mut self, id: u32) -> bool {
            id == 5
        }
        fn good_evil(&mut self, _: u32) -> i16 {
            self.a
        }
        fn player_created(&mut self, _: u32) -> bool {
            self.player
        }
        fn party_member(&mut self, _: u32) -> bool {
            self.party
        }
        fn global_number(&mut self, name: &'static str) -> u8 {
            if name == DARK_TOTAL { self.dark } else { self.light }
        }
        fn call(&mut self, call: AlignmentCall) {
            self.calls.push(call);
        }
    }

    fn adjust(w: &mut World, args: &[Value]) -> Done {
        run(ADJUST_ALIGNMENT, args.len() as i32, &mut Args::new(args), w).unwrap()
    }

    fn args(alignment: i32, shift: i32, quiet: i32) -> [Value; 4] {
        [Value::Object(5), Value::Int(alignment), Value::Int(shift), Value::Int(quiet)]
    }

    #[test]
    fn the_shift_for_each_alignment() {
        // Neutral pulls toward 50 by at most the shift.
        assert_eq!(shift_for(1, 10, 70), -10);
        assert_eq!(shift_for(1, 30, 70), -20);
        assert_eq!(shift_for(1, 10, 45), 5);
        assert_eq!(shift_for(1, 3, 45), 3);
        assert_eq!(shift_for(1, 10, 50), 0);
        // A negative shift: above 50 -(-5) > -(20) gives 5 (away from 50); below, -5.
        assert_eq!(shift_for(1, -5, 70), 5);
        assert_eq!(shift_for(1, -5, 30), -5);
        assert_eq!(shift_for(2, 7, 30), 7);
        assert_eq!(shift_for(3, 7, 30), -7);
        assert_eq!(shift_for(4, 7, 30), 0);
        // Kept as a short.
        assert_eq!(shift_for(2, 0x1_0005, 30), 5);
    }

    #[test]
    fn the_totals_the_shift_and_the_feedback() {
        let mut w = World { a: 30, player: true, party: true, dark: 5, light: 120, ..World::default() };
        assert_eq!(adjust(&mut w, &args(3, 7, 0)).code, 0);
        assert_eq!(w.calls, [
            AlignmentCall::SetGlobalNumber { name: DARK_TOTAL, value: 12 },
            AlignmentCall::Shift { creature: 5, amount: -7, quiet: 0 },
            AlignmentCall::Feedback { creature: 5, message: 0x6c, ints: [(0, 3), (1, 7)] },
            AlignmentCall::GuiNotice { kind: 4, value: -7 },
        ]);
        // The light total past 0x7f is 0x7f; at 0x7f (or a negative byte past it) it stays.
        let mut w = World { a: 30, player: true, light: 120, ..World::default() };
        adjust(&mut w, &args(2, 20, 0));
        assert_eq!(w.calls[0], AlignmentCall::SetGlobalNumber { name: LIGHT_TOTAL, value: 0x7f });
        let mut w = World { a: 30, player: true, light: 0x7f, ..World::default() };
        adjust(&mut w, &args(2, 20, 0));
        assert!(matches!(w.calls[0], AlignmentCall::Shift { .. }));
        // A byte read as signed: 0x90 is -112, below the cap: -112 + 20.
        let mut w = World { a: 30, player: true, light: 0x90, ..World::default() };
        adjust(&mut w, &args(2, 20, 0));
        assert_eq!(w.calls[0], AlignmentCall::SetGlobalNumber { name: LIGHT_TOTAL, value: (-92i32) as u8 });
        // Alignment 2 with a negative shift still adds it to the light total (its low byte).
        let mut w = World { a: 30, player: true, light: 3, ..World::default() };
        adjust(&mut w, &args(2, -10, 0));
        assert_eq!(w.calls[0], AlignmentCall::SetGlobalNumber { name: LIGHT_TOTAL, value: (-7i32) as u8 });
        // Neutral above 50 with a negative shift moves away from 50 (+4): the light total grows; the
        // message is (3, |shift|).
        let mut w = World { a: 70, player: true, ..World::default() };
        adjust(&mut w, &args(1, -4, 0));
        assert_eq!(w.calls[0], AlignmentCall::SetGlobalNumber { name: LIGHT_TOTAL, value: 4 });
        assert_eq!(w.calls[2], AlignmentCall::Feedback { creature: 5, message: 0x6c, ints: [(0, 3), (1, 4)] });
        let mut w = World { a: 30, ..World::default() };
        adjust(&mut w, &args(1, -4, 0));
        assert_eq!(w.calls[1], AlignmentCall::Feedback { creature: 5, message: 0x6c, ints: [(0, 2), (1, 4)] });
        // Not the player's: no totals; a zero shift or no party: no notice.
        let mut w = World { a: 50, party: true, ..World::default() };
        adjust(&mut w, &args(1, 9, 0));
        assert_eq!(w.calls.len(), 2);
    }

    #[test]
    fn quiet_and_the_pops() {
        // The flag: no totals, no feedback; the shift is passed it.
        let mut w = World { a: 30, player: true, party: true, ..World::default() };
        adjust(&mut w, &args(2, 6, 1));
        assert_eq!(w.calls, [AlignmentCall::Shift { creature: 5, amount: 6, quiet: 1 }]);
        // argc 3: no fourth pop, flag 0.
        let mut w = World { a: 30, ..World::default() };
        adjust(&mut w, &args(2, 6, 0)[..3]);
        assert_eq!(w.calls.len(), 2);
        // No creature: nothing; failed pops -2001.
        let mut w = World::default();
        assert_eq!(adjust(&mut w, &[Value::Object(6), Value::Int(2), Value::Int(1)]).code, 0);
        assert!(w.calls.is_empty());
        assert_eq!(adjust(&mut w, &[Value::Object(5), Value::Int(2)]).code, -2001);
        assert_eq!(adjust(&mut w, &[Value::Object(5), Value::Int(2), Value::Int(1), Value::Float(0.0)]).code, -2001);
    }
}
