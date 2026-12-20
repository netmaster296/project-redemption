//! - ([`entry_portrait`]): an entry's portrait resref ( + 0x10 * index for 0.. 2, else an empty
//! one; saveslots.rs `Slot::portraits`)
//! - ([`entry_path`]): an entry's folder, "SAVES:%06d - %s" of its number and the text after the
//! number
//! - / ([`cloud_toggle`], [`cloud_event`]): CB_CLOUDSAVE's handler: the Steam Cloud option
//! flipped, the list read again with the selection kept in range, the options written
//! - ([`name_done`]): the name box's callback, WriteGame with the typed name on OK
//! - ([`switch_characters`]): Switch Characters: the next PC name of the filter (wrapping at
//! ) and the list again (gui_saveload.rs `step_filter`)
//! - ([`allow_load`]): = 1, the flag that lets load from the game
//! - ([`load_if_same_player`]): the list's first entry loaded when its PC name is the
//! party table's (CompareNoCase)
//! - ([`remove_name`]): a name taken out of a list of CExoStrings
//! - ([`cloud_limit_box`]): the "too many cloud saves" box (override/custom.txt's string 2, no Cancel):
//! HandleSaveButton's answer to a tenth cloud save with the option on.
//!
//! The screen's own functions (the constructor, the list, ShowGame, LoadData, the entries' texts, the buttons
//! WriteGame, the name panel) are saveload_screen_lifted.rs's (chk-saveload-3); `standalone` below lists them too.

use tsl_net::client::world_host::{APP_MANAGER, Arg, VIRTUAL, WorldHost, client_app};

pub const LOAD_PROGRESS: u32 = 0x0085_2990;
pub const ENTRY_PORTRAIT: u32 = 0x0085_6f90;
pub const ENTRY_PATH: u32 = 0x0085_6ff0;
pub const CLOUD_TOGGLE: u32 = 0x0085_83f0;
pub const CLOUD_EVENT: u32 = 0x0085_84a0;
pub const NAME_DONE: u32 = 0x0085_84d0;
pub const SWITCH_CHARACTERS: u32 = 0x0085_91d0;
pub const ALLOW_LOAD: u32 = 0x0085_9250;
pub const LOAD_IF_SAME_PLAYER: u32 = 0x0085_9270;
pub const REMOVE_NAME: u32 = 0x0085_93c0;
pub const CLOUD_LIMIT_BOX: u32 = 0x0085_7f20;

/// The callees, by address.
pub mod callee {
    pub const LOAD_BAR: u32 = 0x0074_05d0;
    pub const UPDATE_SCREEN: u32 = 0x0040_9ed0;
    pub const NAMES_RESET: u32 = 0x0074_13e0;
    pub const FILL: u32 = 0x0085_19f0;
    pub const SET_SELECTED: u32 = 0x0041_e870;
    pub const GET_CONTROL: u32 = 0x0041_ff70;
    pub const SAVE_OPTIONS: u32 = 0x0074_0b40;
    /// CSWGuiSaveLoad::WriteGame(&name).
    pub const WRITE_GAME: u32 = 0x0085_45c0;
    pub const PLAY_GUI_SOUND: u32 = 0x0041_22a0;
    pub const REFRESH: u32 = 0x0085_2380;
    /// (an entry: its PC name), CServerExoApp::GetPartyTable, (the party table's
    /// PC name), (the load).
    pub const ENTRY_PC_NAME: u32 = 0x0085_2340;
    pub const PARTY_TABLE: u32 = 0x0051_c8d0;
    pub const TABLE_PC_NAME: u32 = 0x0053_55f0;
    pub const LOAD: u32 = 0x0085_3a00;
    /// TypeMatch(&value) (CExoString's equality, on an element), (the list's Remove at an index).
    pub const TYPE_MATCH: u32 = 0x0073_39d0;
    pub const REMOVE_AT: u32 = 0x0061_6a10;
    pub const NEW: u32 = 0x0091_9723;
    pub const MESSAGE_BOX: u32 = 0x0075_ae40;
    pub const SET_ALLOW_CANCEL: u32 = 0x0075_bb00;
    pub const CUSTOM_TEXT: u32 = 0x0075_3c40;
    pub const SW_GUI_MANAGER: u32 = 0x0073_fea0;
    pub const ADD_PANEL: u32 = 0x0041_0530;
}
use callee as c;

/// The Steam Cloud option.
pub const CLOUD: u32 = 0x00a7_ea88;
/// UpdateScreen's interval.
pub const FRAME: f32 = 0.033_333_335;
/// CSWGuiMessageBox's size (operator new's argument).
pub const MESSAGE_BOX_SIZE: u32 = 0x9c8;

/// `float-to-int` of an x87 value: truncation toward zero; out of the int's range or NaN, 0x80000000.
pub fn ftol(x: f64) -> i32 {
    if x.is_nan() || x <= -2_147_483_649.0 || x >= 2_147_483_648.0 { i32::MIN } else { x.trunc() as i32 }
}

/// The bar value sets: `fild done; fidiv total; fimul span` (doubles), `float-to-int`, plus `base`.
pub fn progress_value(done: i32, total: i32, base: i32, span: i32) -> i32 {
    ftol(f64::from(done) / f64::from(total) * f64::from(span)).wrapping_add(base)
}

pub fn load_progress(h: &mut impl WorldHost, done: i32, total: i32, base: i32, span: i32) -> u32 {
    let value = progress_value(done, total, base, span);
    let app = client_app(h);
    h.call(c::LOAD_BAR, app, &[Arg::Int(value as u32), Arg::Int(1)]);
    h.call(c::UPDATE_SCREEN, 0, &[Arg::Int(FRAME.to_bits()), Arg::Int(0), Arg::Int(0)]);
    0
}

pub fn entry_portrait(h: &mut impl WorldHost, entry: u32, out: u32, index: i32) -> u32 {
    for k in 0..4u32 {
        let v = if (0..3).contains(&index) { h.read(entry.wrapping_add(0x22c).wrapping_add(16 * index as u32).wrapping_add(4 * k)) } else { 0 };
        h.write(out.wrapping_add(4 * k), v);
    }
    out
}

/// The text formats: "SAVES:%06d - %s".
pub fn entry_path_text(number: i32, tail: &[u8]) -> Vec<u8> {
    let mut t = format!("SAVES:{number:06} - ").into_bytes();
    t.extend_from_slice(tail);
    t
}

pub fn entry_path(h: &mut impl WorldHost, entry: u32, out: u32) -> u32 {
    let tail = h.text(entry.wrapping_add(0x1f4));
    let number = h.read(entry.wrapping_add(0x1d4)) as i32;
    h.set_text(out, &entry_path_text(number, &tail));
    out
}

/// (on the screen).
pub fn cloud_toggle(h: &mut impl WorldHost, screen: u32) {
    let on = h.read_byte(CLOUD);
    h.write_byte(CLOUD, u8::from(on == 0));
    h.call(c::NAMES_RESET, screen.wrapping_add(0x1e30), &[Arg::Int(0)]);
    let flags = h.read(screen.wrapping_add(0x68));
    h.write(screen.wrapping_add(0x68), flags & !4);
    let selected = i32::from(h.read_word(screen.wrapping_add(0xc46)) as i16);
    h.call(c::FILL, screen, &[]);
    let count = h.read(screen.wrapping_add(0xc20)) as i32;
    let row = if selected < count.wrapping_sub(1) { selected } else { count.wrapping_sub(1) };
    h.call(c::SET_SELECTED, screen.wrapping_add(0x970), &[Arg::Int(row as u32), Arg::Int(0)]);
    let app = client_app(h);
    h.call(c::SAVE_OPTIONS, app, &[]);
}

pub fn cloud_event(h: &mut impl WorldHost, screen: u32, control: u32) {
    if h.read(control.wrapping_add(0x50)) != 0 {
        cloud_toggle(h, screen);
    }
}

pub fn name_done(h: &mut impl WorldHost, screen: u32, button: u32, name: &[u8]) {
    if button == 1 {
        h.call(c::WRITE_GAME, screen, &[Arg::text(name)]);
    }
}

pub fn switch_characters(h: &mut impl WorldHost, screen: u32, control: u32) {
    if control != 0 && h.read(control.wrapping_add(0x50)) == 0 {
        return;
    }
    let manager = h.read(screen.wrapping_add(0x1c));
    h.call(c::PLAY_GUI_SOUND, manager, &[Arg::Int(0)]);
    let filter = h.read(screen.wrapping_add(0x1e2c)).wrapping_add(1);
    h.write(screen.wrapping_add(0x1e2c), filter);
    if filter as i32 >= h.read(screen.wrapping_add(0x1e34)) as i32 {
        h.write(screen.wrapping_add(0x1e2c), 0);
    }
    h.call(c::REFRESH, screen, &[]);
}

pub fn allow_load(h: &mut impl WorldHost, screen: u32) {
    h.write(screen.wrapping_add(0x1e40), 1);
}

/// CExoString::CompareNoCase over two texts both made by their functions (never a null buffer): equal lengths and each
/// byte equal or the same letter A .. Z in the other case.
pub fn same_no_case(a: &[u8], b: &[u8]) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// (on the screen): answers 1 when it loaded.
pub fn load_if_same_player(h: &mut impl WorldHost, screen: u32) -> u32 {
    let entry = h.call(c::GET_CONTROL, screen.wrapping_add(0x970), &[Arg::Int(0)]);
    if entry == 0 {
        return 0;
    }
    let (_, name) = h.call_string(c::ENTRY_PC_NAME, entry, &[Arg::Local]);
    let manager = h.read(APP_MANAGER);
    let server = h.read(manager.wrapping_add(8));
    if server == 0 {
        return 0;
    }
    let table = h.call(c::PARTY_TABLE, server, &[]);
    let (_, pc) = h.call_string(c::TABLE_PC_NAME, table, &[Arg::Local]);
    if !same_no_case(&pc, &name) {
        return 0;
    }
    h.call(c::LOAD, screen, &[Arg::Int(entry)]);
    1
}

pub fn remove_name(h: &mut impl WorldHost, list: u32, value: &[u8]) {
    let mut i = 0i32;
    while i < h.read(list.wrapping_add(4)) as i32 {
        let data = h.read(list);
        if h.call(c::TYPE_MATCH, data.wrapping_add(8 * i as u32), &[Arg::text(value)]) != 0 {
            break;
        }
        i += 1;
    }
    if i != h.read(list.wrapping_add(4)) as i32 {
        h.call(c::REMOVE_AT, list, &[Arg::Int(i as u32)]);
    }
}

/// (on the screen): a new CSWGuiMessageBox (0x9c8 bytes) over the screen's manager kept, no
/// Cancel, custom.txt's string 2 as its text (by value: the buffer and its size), AddPanel(box, 1, 1) on the app's GUI
/// manager.
pub fn cloud_limit_box(h: &mut impl WorldHost, screen: u32) {
    let block = h.call(c::NEW, 0, &[Arg::Int(MESSAGE_BOX_SIZE)]);
    let message_box = if block == 0 { 0 } else {
        let manager = h.read(screen.wrapping_add(0x1c));
        h.call(c::MESSAGE_BOX, block, &[Arg::Int(manager)])
    };
    h.write(screen.wrapping_add(0x11b8), message_box);
    let message_box = h.read(screen.wrapping_add(0x11b8));
    if message_box == 0 {
        // the engine goes on through the null box: it crashes; the standalone flow stops.
        return;
    }
    h.call(c::SET_ALLOW_CANCEL, message_box, &[Arg::Int(0)]);
    let text_at = h.call(c::CUSTOM_TEXT, 0, &[Arg::Int(2)]);
    let mut text = Vec::new();
    if text_at != 0 {
        loop {
            let b = h.read_byte(text_at.wrapping_add(text.len() as u32));
            if b == 0 {
                break;
            }
            text.push(b);
        }
    }
    let message_box = h.read(screen.wrapping_add(0x11b8));
    // CExoString(const char *) of a null pointer is (null, 0); of a text, its copy and strlen + 1.
    let size = if text_at == 0 { 0 } else { text.len() as u32 + 1 };
    h.call(VIRTUAL | 0x74, message_box, &[Arg::Text(text), Arg::Int(size)]);
    let app = client_app(h);
    let manager = h.call(c::SW_GUI_MANAGER, app, &[]);
    let message_box = h.read(screen.wrapping_add(0x11b8));
    h.call(c::ADD_PANEL, manager, &[Arg::Int(message_box), Arg::Int(1), Arg::Int(1)]);
}

pub const READ_PARAMS: u32 = 0x0085_3550;
pub mod params_callee {
    pub const READ_STRING: u32 = 0x0071_8f90;
    pub const READ_BYTE: u32 = 0x0071_8a00;
    pub const READ_WORD: u32 = 0x0071_8b00;
    pub const READ_DWORD: u32 = 0x0071_8c00;
    pub const GET_STRUCT: u32 = 0x0071_8960;
    pub const STATUS_SUMMARY: u32 = 0x005f_d040;
}

/// The strings reads into the parameters, by offset: the load screen's music, the waypoint the module starts
/// at and the six movies the module change plays.
pub const PARAM_STRINGS: [(u32, &[u8]); 8] = [
    (0x00, b"LOADMUSIC"),
    (0x08, b"STARTWAYPOINT"),
    (0x10, b"MOVIE1"),
    (0x18, b"MOVIE2"),
    (0x20, b"MOVIE3"),
    (0x28, b"MOVIE4"),
    (0x30, b"MOVIE5"),
    (0x38, b"MOVIE6"),
];

pub fn read_autosave_params(h: &mut impl WorldHost, params: u32, gff: u32, s: u32) {
    use params_callee as p;
    for (offset, label) in PARAM_STRINGS {
        let field = params.wrapping_add(offset);
        let default = h.text(field);
        let (_, text) = h.call_string(p::READ_STRING, gff, &[Arg::Local, Arg::Int(s), Arg::text(label), Arg::Local, Arg::Text(default)]);
        h.set_text(field, &text);
    }
    let read = |h: &mut _, f: u32, label: &[u8]| -> u32 { WorldHost::call(h, f, gff, &[Arg::Int(s), Arg::text(label), Arg::Local, Arg::Int(0)]) };
    let year = read(h, p::READ_DWORD, b"TIME_YEAR");
    let month = read(h, p::READ_BYTE, b"TIME_MONTH") as u8;
    let day = read(h, p::READ_BYTE, b"TIME_DAY") as u8;
    let hour = read(h, p::READ_BYTE, b"TIME_HOUR") as u8;
    let minute = read(h, p::READ_WORD, b"TIME_MINUTE") as u16;
    let second = read(h, p::READ_WORD, b"TIME_SECOND") as u16;
    let millisecond = read(h, p::READ_WORD, b"TIME_MILLISECOND") as u16;
    h.write(params.wrapping_add(0x40), year);
    h.write_byte(params.wrapping_add(0x44), month);
    h.write_byte(params.wrapping_add(0x45), day);
    h.write_byte(params.wrapping_add(0x46), hour);
    h.write_word(params.wrapping_add(0x48), minute);
    h.write_word(params.wrapping_add(0x4a), second);
    h.write_word(params.wrapping_add(0x4c), millisecond);
    let pause_day = read(h, p::READ_DWORD, b"TIME_PAUSEDAY");
    h.write(params.wrapping_add(0x50), pause_day);
    let pause_time = read(h, p::READ_DWORD, b"TIME_PAUSETIME");
    h.write(params.wrapping_add(0x54), pause_time);
    if h.call(p::GET_STRUCT, gff, &[Arg::Local, Arg::Int(s), Arg::text(b"STATUSSUMMARY")]) != 0 {
        h.call(p::STATUS_SUMMARY, params.wrapping_add(0x58), &[Arg::Int(gff), Arg::Local]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_progress_value() {
        assert_eq!(progress_value(0, 10, 10, 10), 10);
        assert_eq!(progress_value(5, 10, 10, 10), 15);
        assert_eq!(progress_value(9, 10, 10, 10), 19);
        assert_eq!(progress_value(10, 10, 10, 10), 20);
        assert_eq!(progress_value(1, 3, 10, 10), 13, "3.33 truncated");
        assert_eq!(progress_value(-1, 3, 10, 10), 7, "-3.33 truncated toward zero");
        assert_eq!(progress_value(0, 0, 10, 10), i32::MIN.wrapping_add(10));
        assert_eq!(progress_value(1, 0, 10, 10), i32::MIN.wrapping_add(10));
        assert_eq!(FRAME.to_bits(), 0x3d08_8889, "the float");
    }

    #[test]
    fn the_entry_path() {
        assert_eq!(entry_path_text(18, b"Game17"), b"SAVES:000018 - Game17");
        assert_eq!(entry_path_text(-1, b""), b"SAVES:-00001 - ");
        assert_eq!(entry_path_text(1_234_567, b"x"), b"SAVES:1234567 - x");
    }
}
