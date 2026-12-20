use crate::INVALID;

/// first chain: (action kind, state) taken while the state is below 10.
pub const CHAIN: [(u32, u8); 23] = [
    (8, 0xc),
    (0xb, 0xd),
    (7, 0xa),
    (9, 0xb),
    (0xf, 0xe),
    (0x2e, 0xe),
    (0x14, 0xf),
    (0x15, 0x10),
    (0x19, 0x11),
    (0x1a, 0x12),
    (0x1b, 0x13),
    (0x1c, 0x14),
    (0x1d, 0x15),
    (0x22, 0x16),
    (0x23, 0x17),
    (0x26, 0x18),
    (0x27, 0x19),
    (0x28, 0x1a),
    (0x29, 0x1b),
    (0x2a, 0x1c),
    (0x36, 0x1d),
    (0x38, 0x1e),
    (0x43, 0x20),
];

/// The attack action.
pub const ATTACK: u32 = 0xc;

pub fn below_ten(state: u8) -> bool {
    (state as i32) < 10
}

pub fn apply(state: &mut (u8, u32), kind: u32, target: u32) {
    if let Some(&(_, s)) = CHAIN.iter().find(|c| c.0 == kind)
        && below_ten(state.0)
    {
        *state = (s, INVALID);
    }
    if kind == ATTACK && (state.0 == 0 || state.0 == 1) {
        *state = (2, target);
    }
    if (kind == 1 || kind == 0x33) && state.0 == 0 {
        *state = (1, INVALID);
    }
    if kind == 0x32 && (state.0 == 0 || state.0 == 1) {
        *state = (2, INVALID);
    }
    if kind == 0x44 && (state.0 == 0 || state.0 == 1) {
        *state = (0x21, INVALID);
    }
    if kind == 0x45 && state.0 == 0 {
        *state = (0x21, INVALID);
    }
}

pub fn compute_ai_state(nodes: &[(u32, u32)], current: u16, current_target: u32) -> (u8, u32) {
    let mut state = (0u8, INVALID);
    for &(kind, word) in nodes {
        apply(&mut state, kind, if kind == ATTACK { word } else { INVALID });
    }
    apply(&mut state, current as u32, current_target);
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attack_queued_gives_state_two_and_its_target() {
        assert_eq!(compute_ai_state(&[(ATTACK, 0x42)], 0xffff, 7), (2, 0x42));
        // A move (kind 1) first: state 1, then the attack from 1 takes 2.
        assert_eq!(compute_ai_state(&[(1, 9), (ATTACK, 0x42)], 0xffff, 7), (2, 0x42));
    }

    #[test]
    fn the_chain_takes_states_below_ten_only() {
        // A dialog (7) then a cast (0xf, the chain's 0xe): 0xa is not below 10, it stays.
        assert_eq!(compute_ai_state(&[(7, 0), (0xf, 0)], 0xffff, 0), (0xa, INVALID));
        // An attack after a chain state leaves it.
        assert_eq!(compute_ai_state(&[(0x2e, 0), (ATTACK, 5)], 0xffff, 0), (0xe, INVALID));
    }

    #[test]
    fn the_creatures_own_action_is_applied_last_with_its_target() {
        // = 0xffff (none) is still handed over (the guard never holds) and does nothing.
        assert_eq!(compute_ai_state(&[], 0xffff, 3), (0, INVALID));
        assert_eq!(compute_ai_state(&[], ATTACK as u16, 3), (2, 3));
        assert_eq!(compute_ai_state(&[(1, 0)], 0x45, 3), (1, INVALID), "0x45 only from 0");
        assert_eq!(compute_ai_state(&[(1, 0)], 0x44, 3), (0x21, INVALID));
        assert_eq!(compute_ai_state(&[], 0x32, 3), (2, INVALID));
    }

    #[test]
    fn below_ten_is_signed_on_the_byte_widened() {
        assert!(below_ten(9) && !below_ten(10) && !below_ten(0xff));
    }
}
