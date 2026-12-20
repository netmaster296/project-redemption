//! Script routines that talk to the conversation machinery from outside a conversation: the
//! VM's parameters, the dialogue window's return button, and who spoke last.
//!
//! - **ResetDialogState**: the in-game GUI's `SetGlobalDialogState(0)`: the client's.

use super::INVALID;

/// How many parameters the VM keeps.
pub const PARAMETERS: usize = 5;

/// GetScriptParameter's value.
pub fn script_parameter(params: &[i32; PARAMETERS], n: i32) -> i32 {
    match usize::try_from(n) {
        Ok(n @ 1..=PARAMETERS) => params[n - 1],
        _ => 0,
    }
}

pub fn set_script_parameters(
    ints: [i32; PARAMETERS],
    string_now: &tsl_rules::game_effect::Exo,
    string: &tsl_rules::game_effect::Exo,
) -> ([i32; PARAMETERS], tsl_rules::game_effect::Exo) {
    (ints, tsl_rules::game_effect::exo_assigned(string_now, string))
}

/// GetScriptStringParameter's string as a script sees it. None for text the runtime
/// can't tell from a null CExoString (empty) or that has a NUL in it: those stay with the game.
pub fn script_string_parameter(bytes: &[u8]) -> Option<String> {
    (!bytes.is_empty() && !bytes.contains(&0)).then(|| bytes.iter().map(|&b| b as char).collect())
}

pub fn return_strref(show: i32, strref: i32, query: Option<i32>) -> [i32; 3] {
    [show, strref, query.unwrap_or(0)]
}

/// GetLastSpeaker's answer: the creature's for an object that is a creature
/// (`field`), OBJECT_INVALID otherwise.
pub fn last_speaker(field: Option<u32>) -> u32 {
    field.unwrap_or(INVALID)
}

pub fn listen_pattern_number(field: Option<i32>) -> i32 {
    field.unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_are_one_to_five_and_anything_else_is_zero() {
        let params = [11, 22, 33, 44, 55];
        assert_eq!([1, 2, 3, 4, 5].map(|n| script_parameter(&params, n)), params);
        // : `local_c < 1 || 5 < local_c` is 0.
        for n in [0, 6, -1, i32::MIN, i32::MAX] {
            assert_eq!(script_parameter(&params, n), 0, "{n}");
        }
    }

    #[test]
    fn a_string_parameter_the_dll_cant_tell_from_null_stays_with_the_game() {
        assert_eq!(script_string_parameter(b"101per2b").as_deref(), Some("101per2b"));
        assert_eq!(script_string_parameter(b""), None);
        assert_eq!(script_string_parameter(b"a\0b"), None);
        // One byte per character, as the VM's strings are.
        assert_eq!(script_string_parameter(&[0xe9, b'x']).unwrap().chars().map(|c| c as u32).collect::<Vec<_>>(), [0xe9, b'x' as u32]);
    }

    #[test]
    fn the_return_button_words() {
        // The 75 recorded calls: SetReturnStrref(0, 38550, 0).
        assert_eq!(return_strref(0, 38550, Some(0)), [0, 38550, 0]);
        assert_eq!(return_strref(1, -1, Some(5)), [1, -1, 5]);
        assert_eq!(return_strref(1, 1234, None), [1, 1234, 0]);
    }

    #[test]
    fn the_last_speaker_and_listen_number_have_their_defaults() {
        assert_eq!(last_speaker(None), INVALID);
        assert_eq!(last_speaker(Some(0x7fff_fff0)), 0x7fff_fff0);
        assert_eq!(listen_pattern_number(None), 0);
        assert_eq!(listen_pattern_number(Some(-4)), -4);
    }
}
