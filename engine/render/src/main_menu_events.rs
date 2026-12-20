//! The main menu's constructor tail, OnPanelAdded and mods button as the lists of calls the engine makes (package
//! cli-scr-newgame-panel-events-3; the same shape as chargen_events.rs, whose `Effect` they are):

use crate::chargen_events::{Effect, On, With, fun};

const RES_MAN: u32 = 0x00a1_b490;
const SOUND: u32 = 0x00a1_b494;
const TLK: u32 = 0x00a1_b4b0;

/// The file type RemoveFile is asked for (0x56: the folder).
pub const FOLDER_TYPE: u32 = 0x56;
/// The units of free space (16 KB) a save needs, 0xc80, and what the test folder adds (0x640), then two more.
pub const SPACE_NEEDED: u64 = 0xc80;
pub const FOLDER_EXTRA: u64 = 0x640;
pub const SPACE_EXTRA: u64 = 2;
pub const UNIT: u64 = 0x4000;
/// The test folder the check makes and removes: Format("SAVES:%06d - %s", 1, "AUTOSAVE").
pub const TEST_FOLDER: &str = "SAVES:000001 - AUTOSAVE";
/// The strref of the box (CUSTOM0, "%2.3f", the megabytes missing, is its token 0).
pub const LOW_DISK_BOX: u32 = 0xbe61;
/// The text of the mods box.
pub const MODS_TEXT: &str = "You must restart the game to toggle the mods.  Would you like to exit the game now?";

/// The megabytes the free space of SAVES: is short of the check's need, when it is: the units free
/// (`__aulldiv(bytes, 0x4000)`), against 0xc80 + 2; the difference's low word
/// shifted left 14 as a signed int, times the double 9.999999974752427e-07, stored as a float.
pub fn shortfall(free_bytes: u64, folder_made: bool) -> Option<f32> {
    let units = free_bytes / UNIT;
    let need = SPACE_NEEDED + if folder_made { FOLDER_EXTRA } else { 0 } + SPACE_EXTRA;
    if need <= units {
        return None;
    }
    let short = (need.wrapping_sub(units) as u32).wrapping_shl(14) as i32;
    Some((f64::from(short) * 9.999999974752427e-07) as f32)
}

/// Format("%2.3f", the float as a double).
pub fn megabytes_text(megabytes: f32) -> String {
    format!("{:2.3}", f64::from(megabytes))
}

/// The tail of the constructor.
pub fn constructor_tail() -> Vec<Effect> {
    let with = |function, text: &str, rest: &[u32]| Effect::CallWith { function, on: On::Global(RES_MAN), args: std::iter::once(With::Text(text.as_bytes().to_vec())).chain(rest.iter().map(|&n| With::Num(n))).collect() };
    vec![
        with(fun::REMOVE_FILE, "HD0:GAMEINPROGRESS", &[FOLDER_TYPE]),
        Effect::CleanDirectory("GAMEINPROGRESS:"),
        with(fun::REMOVE_FILE, "HD0:CURRENTGAME", &[FOLDER_TYPE]),
        Effect::CleanDirectory("CURRENTGAME:"),
        Effect::CleanDirectory("REBOOTDATA:"),
        Effect::Call { function: fun::PAUSE_REQUEST, on: On::Global(SOUND), args: vec![0, 0] },
        Effect::Store { at: 0x1c98, value: 0 },
        Effect::Store { at: 0x1c9c, value: 0 },
        Effect::Store { at: 0x1ca4, value: 0 },
    ]
}

/// CSWGuiMainMenu::virtual method: `free_bytes` is what GetFreeDiskSpace("SAVES:") answers, `folder_made` whether
/// CreateDirectory2 of the test folder succeeded (it is removed again at once), `simple` the text GetSimpleString gave for
/// 0xbe61 (the token set first) and `parsed` what ParseStr made of it.
pub fn added(free_bytes: u64, folder_made: bool, simple: &[u8], parsed: &[u8]) -> Vec<Effect> {
    let res = |function, args: Vec<With>| Effect::CallWith { function, on: On::Global(RES_MAN), args };
    let folder = || With::Text(TEST_FOLDER.as_bytes().to_vec());
    let mut out = vec![res(fun::GET_FREE_DISK_SPACE, vec![With::Text(b"SAVES:".to_vec())]), res(fun::CREATE_DIRECTORY, vec![folder()])];
    if folder_made {
        out.push(res(fun::NUKE_DIRECTORY, vec![folder(), With::Num(1), With::Num(1)]));
    }
    let Some(megabytes) = shortfall(free_bytes, folder_made) else {
        out.push(Effect::Call { function: fun::SHOW_MOUSE, on: On::Client, args: vec![0xffff] });
        return out;
    };
    let tlk = |function, args: Vec<With>| Effect::CallWith { function, on: On::Global(TLK), args };
    out.push(Effect::Call { function: fun::GET_IN_GAME_GUI, on: On::Client, args: Vec::new() });
    out.push(tlk(fun::SET_CUSTOM_TOKEN, vec![With::Num(0), With::Text(megabytes_text(megabytes).into_bytes())]));
    out.push(Effect::Call { function: fun::GET_SIMPLE_STRING, on: On::Global(TLK), args: vec![LOW_DISK_BOX] });
    out.push(tlk(fun::PARSE_STR, vec![With::Text(simple.to_vec())]));
    out.push(Effect::Call { function: fun::SET_ALLOW_CANCEL, on: On::Box, args: vec![0] });
    out.push(Effect::VirtualWith { on: On::Box, slot: fun::BOX_SET_TEXT, args: vec![With::Text(parsed.to_vec())] });
    out.push(Effect::CallWith { function: fun::SET_CALLBACK, on: On::Box, args: vec![With::Panel, With::Num(fun::QUIT_CALLBACK), With::Num(0)] });
    out.push(Effect::CallWith { function: fun::ADD_PANEL, on: On::Manager, args: vec![With::Box, With::Num(1), With::Num(1)] });
    out
}

/// (the mods button): the box made, kept at
/// Cancel allowed, the text, added to the manager (1, 1), the callback. `block` is what allocator gave.
pub fn mods_button(block: u32) -> Vec<Effect> {
    vec![
        Effect::Call { function: fun::NEW, on: On::Local, args: vec![0x9c8] },
        Effect::CallWith { function: fun::MESSAGE_BOX_NEW, on: On::Box, args: vec![With::Manager] },
        Effect::Store { at: 0x1ac4, value: block },
        Effect::Call { function: fun::SET_ALLOW_CANCEL, on: On::Box, args: vec![1] },
        Effect::VirtualWith { on: On::Box, slot: fun::BOX_SET_TEXT, args: vec![With::Text(MODS_TEXT.as_bytes().to_vec())] },
        Effect::Call { function: fun::GET_SW_GUI_MANAGER, on: On::Client, args: Vec::new() },
        Effect::CallWith { function: fun::ADD_PANEL, on: On::Manager, args: vec![With::Box, With::Num(1), With::Num(1)] },
        Effect::CallWith { function: fun::SET_CALLBACK, on: On::Box, args: vec![With::Panel, With::Num(fun::MODS_CALLBACK), With::Num(0)] },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constructors_tail_empties_the_last_games_folders() {
        let tail = constructor_tail();
        let calls: Vec<String> = tail
            .iter()
            .filter_map(|e| match e {
                Effect::CallWith { function, args, .. } if *function == fun::REMOVE_FILE => Some(format!("remove {:?} {:?}", args[0], args[1])),
                Effect::CleanDirectory(a) => Some(format!("clean {a}")),
                Effect::Call { function, args, .. } if *function == fun::PAUSE_REQUEST => Some(format!("pause {args:?}")),
                _ => None,
            })
            .collect();
        assert_eq!(
            calls,
            [
                format!("remove {:?} {:?}", With::Text(b"HD0:GAMEINPROGRESS".to_vec()), With::Num(0x56)),
                "clean GAMEINPROGRESS:".to_string(),
                format!("remove {:?} {:?}", With::Text(b"HD0:CURRENTGAME".to_vec()), With::Num(0x56)),
                "clean CURRENTGAME:".to_string(),
                "clean REBOOTDATA:".to_string(),
                "pause [0, 0]".to_string(),
            ]
        );
        // The gate's three words are zero after it.
        let zero: Vec<u32> = tail.iter().filter_map(|e| if let Effect::Store { at, value: 0 } = e { Some(*at) } else { None }).collect();
        assert_eq!(zero, [0x1c98, 0x1c9c, 0x1ca4]);
    }

    #[test]
    fn the_free_space_check_wants_the_saves_and_the_test_folder() {
        let need = 0xc80 + 0x640 + 2;
        assert_eq!(shortfall(need * UNIT, true), None);
        assert_eq!(shortfall(need * UNIT + 100, true), None);
        let short = shortfall((need - 5) * UNIT + 100, true).expect("short");
        assert_eq!(megabytes_text(short), "0.082");
        // Without the test folder the need is 0xc82 units.
        assert_eq!(shortfall(0xc82 * UNIT, false), None);
        assert!(shortfall(0xc81 * UNIT, false).is_some());
        // A full disk: 4802 units, 78.67 megabytes.
        assert_eq!(megabytes_text(shortfall(0, true).expect("short")), "78.676");
    }

    #[test]
    fn the_low_disk_box_is_cancel_less_and_quits() {
        let e = added(0, true, b"short", b"short");
        let at = |f: u32| e.iter().position(|x| matches!(x, Effect::Call { function, .. } | Effect::CallWith { function, .. } if *function == f));
        assert!(at(fun::SET_ALLOW_CANCEL).unwrap() < at(fun::SET_CALLBACK).unwrap());
        assert!(matches!(&e[at(fun::SET_ALLOW_CANCEL).unwrap()], Effect::Call { args, .. } if args == &[0]));
        assert!(matches!(&e[at(fun::SET_CALLBACK).unwrap()], Effect::CallWith { args, .. } if args[1] == With::Num(fun::QUIT_CALLBACK)));
        assert!(at(fun::SHOW_MOUSE).is_none());
        // Enough space: only the mouse.
        let ok = added(u64::MAX, false, b"", b"");
        assert!(matches!(ok.last(), Some(Effect::Call { function, args, .. }) if *function == fun::SHOW_MOUSE && args == &[0xffff]));
        assert!(!ok.iter().any(|x| matches!(x, Effect::CallWith { function, .. } if *function == fun::NUKE_DIRECTORY)));
    }
}
