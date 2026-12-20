//! - ([`cloud_box_state`]): CB_CLOUDSAVE's state when the screen opens
//! - CSWGuiSaveLoadEntry's two constructors: ([`entry_new`], the empty entry) and ([`entry_copy`]
//! the copy: the button initialised from the other's, its flags copied bit by bit, its strings, portraits, time
//! stamp, PC name and four events)
//! - ([`quick_load`]): the in-game quick load (input event 0x107)

use tsl_net::client::world_host::{APP_MANAGER, Arg, VIRTUAL, WorldHost, client_app};

use crate::saveload_flow::{FRAME, entry_portrait, ftol};

pub const STAGE_UNPACK: u32 = 0x007d_1940;
pub const STAGE_LOAD: u32 = 0x0085_7490;
pub const STAGE_QUICK: u32 = 0x007d_1530;
pub const CLOUD_BOX_STATE: u32 = 0x0085_81e0;
pub const ENTRY_NEW: u32 = 0x0085_5410;
pub const ENTRY_COPY: u32 = 0x0085_57c0;
pub const LOAD_BUTTON: u32 = 0x0085_3a00;
pub const QUICK_LOAD: u32 = 0x007d_0f50;
pub const AUTOSAVE_LOAD: u32 = 0x0085_29e0;

/// the game's globals these functions read.
pub mod global {
    /// CExoResMan: the directory calls' `this`.
    pub const RESMAN: u32 = 0x00a1_b490;
    pub const EXO_BASE: u32 = 0x00a1_b488;
    /// The talk table.
    pub const TLK: u32 = 0x00a1_b4b0;
    /// Internal save-load callback state.
    pub const BEFORE_LOAD: u32 = 0x00a1_b494;
    pub const BEFORE_LOAD_ARG: u32 = 0x0099_c2a8;
    /// Connection mode flag handed to the client connector.
    pub const CONNECT_BYTE: u32 = 0x0099_b6d8;
}
use global as g;

pub mod callee {
    pub const CREATE_DIRECTORY: u32 = 0x0071_4f30;
    pub const CLEAN_DIRECTORY: u32 = 0x0071_56e0;
    pub const NUKE_DIRECTORY: u32 = 0x0071_5710;
    pub const FILE_COPY: u32 = 0x0071_5740;
    pub const ADD_RESOURCE_DIRECTORY: u32 = 0x0071_1690;
    pub const REMOVE_RESOURCE_DIRECTORY: u32 = 0x0071_1710;
    /// CExoAliasList::ResolveFileName(&out, &alias, 0xffff).
    pub const RESOLVE: u32 = 0x0073_97b0;
    pub const RENAME: u32 = 0x0092_2aed;
    /// CExoFile::CExoFile(&path, 0, &mode) on the CORRUPT file, (its write), CExoFile::Flush
    /// its destructor (CExoEncapsulatedFile's).
    pub const FILE_OPEN: u32 = 0x0073_97f0;
    pub const FILE_WRITE: u32 = 0x0073_9a80;
    pub const FILE_FLUSH: u32 = 0x0073_9900;
    pub const FILE_CLOSE: u32 = 0x0073_9880;
    pub const NEW: u32 = 0x0091_9723;
    pub const DELETE: u32 = 0x0091_96fd;
    pub const ERF_NEW: u32 = 0x0072_0b60;
    pub const ERF_OPEN: u32 = 0x0072_0e30;
    pub const ERF_READ: u32 = 0x0072_0fc0;
    pub const ERF_UNPACK: u32 = 0x0072_1ef0;
    pub const ERF_DELETE: u32 = 0x0072_0c20;
    /// CClientExoApp::GetLoadStep(n) (a BYTE).
    pub const GET_LOAD_STEP: u32 = 0x0074_0c60;
    pub const SHOW_SAVING: u32 = 0x0073_ff50;
    pub const VOID_RETURN_4: u32 = 0x0040_e770;
    pub const LIST_NEW: u32 = 0x0040_def0;
    pub const LIST_RESET: u32 = 0x0074_13e0;
    pub const LIST_DELETE: u32 = 0x0040_df30;
    /// : the folder's subfolders listed
    /// (on the screen): those without SAVEGAME.sav, or of the other cloud kind, dropped.
    pub const LIST_FOLDERS: u32 = 0x0073_6050;
    pub const FILTER_FOLDERS: u32 = 0x0085_8020;
    /// CSWGuiButton's constructor and Initialize(&extent, other); CSWGuiControl::AddEvent(event, a, b) and
    /// (an event's two DWORDs).
    pub const BUTTON_NEW: u32 = 0x0041_a510;
    pub const BUTTON_INIT: u32 = 0x0041_9e90;
    pub const ADD_EVENT: u32 = 0x0041_8af0;
    pub const GET_EVENT: u32 = 0x0041_8bb0;
    /// and (an entry's PC name, constructed).
    pub const GUI_SCALE: u32 = 0x0047_9ab0;
    pub const ENTRY_PC_NAME: u32 = 0x0085_2340;
    /// CSWGuiSaveLoadEntry::LoadData(&folder).
    pub const LOAD_DATA: u32 = 0x0085_5f30;
    /// CClientExoApp::GetInGameGui; CGuiInGame::SetGlobalUnpauseableState(1); (the in-game menu
    /// hidden); CSWGuiManager::PopModalPanel and AddPanel(panel, 1, 1).
    pub const IN_GAME_GUI: u32 = 0x0073_f750;
    pub const SET_UNPAUSEABLE: u32 = 0x007d_0af0;
    pub const HIDE_MENU: u32 = 0x007c_a060;
    pub const POP_MODAL: u32 = 0x0041_09c0;
    pub const ADD_PANEL: u32 = 0x0041_0530;
    /// The message box: SetAllowCancel(0), SetCallback(0, 0, 0); the talk table's GetSimpleString(&out, strref)
    /// SetCustomToken(n, &text) and ParseStr(&text); the box's text through its dispatch table (a CExoString by value).
    pub const SET_ALLOW_CANCEL: u32 = 0x0075_bb00;
    pub const SET_CALLBACK: u32 = 0x0075_ca30;
    pub const GET_SIMPLE_STRING: u32 = 0x0071_dee0;
    pub const SET_CUSTOM_TOKEN: u32 = 0x0071_e910;
    pub const PARSE_STR: u32 = 0x0071_ebd0;
    pub const BEFORE_LOAD: u32 = 0x0070_bc60;
    pub const LOAD_IN_GAME: u32 = 0x0074_0f00;
    pub const LOAD_FROM_MENU: u32 = 0x0074_0ee0;
    pub const BEFORE_STAGING: u32 = 0x005f_f000;
    pub const LOAD_SCREEN: u32 = 0x0074_0540;
    pub const LOAD_MUSIC: u32 = 0x0074_05a0;
    pub const SHOW_LOAD_SCREEN: u32 = 0x0073_ff20;
    pub const LOAD_BAR: u32 = 0x0074_05d0;
    pub const GAMEPLAY_HINT: u32 = 0x0074_0d30;
    pub const STORY_HINT: u32 = 0x0074_0d90;
    pub const NEXT_HINT: u32 = 0x0074_0dc0;
    pub const SET_HINT: u32 = 0x0074_0980;
    pub const HINT_TIMER: u32 = 0x0074_0ce0;
    pub const UPDATE_SCREEN: u32 = 0x0040_9ed0;
    pub const DESTROY_SERVER: u32 = 0x0040_1c70;
    pub const MANAGER_RESET: u32 = 0x0040_1bc0;
    pub const CLIENT_RESET: u32 = 0x0073_f250;
    pub const CLIENT_TIMER: u32 = 0x0073_f3b0;
    pub const SERVER_TIMER: u32 = 0x0051_c370;
    pub const PAUSE_TIMER: u32 = 0x0051_b050;
    pub const CONNECT_NAME: u32 = 0x0073_f310;
    pub const CONNECT: u32 = 0x0070_45b0;
    pub const SWC_MESSAGE: u32 = 0x0073_f810;
    pub const SEND_READY: u32 = 0x0087_a530;
    pub const PLAYER_NAME: u32 = 0x0073_ffc0;
    pub const SET_INPUT_CLASS: u32 = 0x0073_fee0;
    pub const DISABLE_INPUT: u32 = 0x0074_02d0;
    /// (the server app), and the load itself (number, &tail, &module) (the
    /// client app).
    pub const SERVER_LOADING: u32 = 0x0051_ce00;
    pub const CLIENT_LOADING: u32 = 0x0074_0c00;
    pub const LOAD_GAME: u32 = 0x0073_f720;
    pub const SERVER_PREPARE: u32 = 0x0051_c500;
    pub const SERVER_MODE: u32 = 0x0051_bf20;
    pub const PARTY_TABLE: u32 = 0x0051_c8d0;
    pub const LOAD_TABLE_INFO: u32 = 0x005f_bf60;
    pub const SERVER_PART: u32 = 0x0051_c890;
    pub const SERVER_PART_LOAD: u32 = 0x0065_6710;
    pub const MOVE_TO_WAYPOINT: u32 = 0x0051_bfa0;
    pub const MOVE_TO_TIME: u32 = 0x0051_cff0;
    pub const PAUSED_TIME_OF_DAY: u32 = 0x0051_cfa0;
    pub const PAUSED_CALENDAR_DAY: u32 = 0x0051_cf50;
    pub const SERVER_LOAD_FLAG: u32 = 0x0051_ce80;
    pub const START_MODULE: u32 = 0x0051_d090;
    pub const CLIENT_PIFO: u32 = 0x0074_05f0;
    pub const QUEUE_MOVIE: u32 = 0x0074_0180;
    pub const LOAD_STEP_WEIGHT: u32 = 0x0074_0c30;
    pub const STATUS_SUMMARY: u32 = 0x007c_f3b0;
    /// CResGFF(0, "NFO ", &resref) on a new 0xa0 block, GetTopLevelStruct(&out), GetStructFromStruct(&out, &struct
    /// label); the parameters' constructor, their reader (saveload_lifted.rs
    /// `read_autosave_params`), their destructor.
    pub const GFF_NEW: u32 = 0x0071_6fd0;
    pub const GFF_TOP: u32 = 0x0071_89d0;
    pub const GFF_STRUCT: u32 = 0x0071_8960;
    pub const PARAMS_NEW: u32 = 0x0053_c5c0;
    pub const PARAMS_READ: u32 = 0x0085_3550;
    pub const PARAMS_DELETE: u32 = 0x0053_cbd0;
}
use callee as c;

pub const LOCALS: u32 = 0x10ca_0000;
pub const LOCALS_END: u32 = 0x10cb_0000;
/// A CExoArrayList<CExoString>: +0 the data (CExoStrings, 8 bytes each), +4 the count.
pub const LOCAL_LIST: u32 = LOCALS;
/// The CORRUPT file (a CExoFile).
pub const LOCAL_FILE: u32 = LOCALS + 0x100;
pub const LOCAL_PARAMS: u32 = LOCALS + 0x200;
/// two event DWORDs: +0 the second argument of and AddEvent, +4 the third.
pub const LOCAL_EVENTS: u32 = LOCALS + 0x300;
pub const LOCAL_PORTRAIT: u32 = LOCALS + 0x400;

/// Whether `at` is one of the lifts' locals.
pub fn is_local(at: u32) -> bool {
    (LOCALS..LOCALS_END).contains(&at)
}

/// The aliases and names the functions build their paths from.
pub const SAVES: &[u8] = b"SAVES:";
pub const FUTURE: &[u8] = b"FUTUREGAME:";
pub const IN_PROGRESS: &[u8] = b"GAMEINPROGRESS:";
pub const TEMP: &[u8] = b"TEMP:";
pub const SEPARATOR: &[u8] = b"\\";
pub const SAVEGAME: &[u8] = b"SAVEGAME";
pub const CORRUPT: &[u8] = b"CORRUPT";
/// The CORRUPT file's mode.
pub const WRITE_MODE: &[u8] = b"wb+";
pub const BAD: &[u8] = b"Bad";
/// The waypoint text that means the module's own start.
pub const ANY_WAYPOINT: &[u8] = b"*";
pub const PLAYER_TEST: &[u8] = b"test";
/// folder: `"%06d - %s"` of 1 and "AUTOSAVE".
pub const AUTOSAVE_TAIL: &[u8] = b"AUTOSAVE";
/// FileCopy's resource type for pifo (IFO).
pub const RES_IFO: u32 = 0x7de;
/// Entry flags: bit 3 REBOOTAUTOSAVE, bit 4 PCAUTOSAVE.
pub const REBOOT_AUTOSAVE: u32 = 1 << 3;
pub const PC_AUTOSAVE: u32 = 1 << 4;

/// The folder name and the CORRUPT branch format: the tail alone for -1, else `"%06d - %s"`.
pub fn folder_name(number: i32, tail: &[u8]) -> Vec<u8> {
    if number == -1 {
        return tail.to_vec();
    }
    let mut t = format!("{number:06} - ").into_bytes();
    t.extend_from_slice(tail);
    t
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// `CExoString::Left(strlen(text) - 1)` as the twins call it on a resolved alias: the last character cut (a null or
/// empty text stays empty: the count -1 is negative).
pub fn cut_last(text: &[u8]) -> Vec<u8> {
    text[..text.len().saturating_sub(1)].to_vec()
}

/// A CExoString handed over by value: its text and its size (strlen + 1, or 0 for
/// an empty one, whose buffer stays null).
pub fn by_value(text: Vec<u8>) -> [Arg; 2] {
    let size = if text.is_empty() { 0 } else { text.len() as u32 + 1 };
    [Arg::Text(text), Arg::Int(size)]
}

fn resman(h: &mut impl WorldHost) -> u32 {
    h.read(g::RESMAN)
}

fn server_app(h: &mut impl WorldHost) -> u32 {
    let manager = h.read(APP_MANAGER);
    h.read(manager.wrapping_add(8))
}

/// UpdateScreen(1/30 s, 0, 0).
fn update_screen(h: &mut impl WorldHost) {
    h.call(c::UPDATE_SCREEN, 0, &[Arg::Int(FRAME.to_bits()), Arg::Int(0), Arg::Int(0)]);
}

/// on the client app.
fn bar(h: &mut impl WorldHost, value: u32) {
    let app = client_app(h);
    h.call(c::LOAD_BAR, app, &[Arg::Int(value), Arg::Int(1)]);
}

// --- the staging ---------------------------------------------------------------------------------------------------

pub fn stage_unpack(h: &mut impl WorldHost, number: i32, tail: &[u8]) -> u32 {
    let folder = folder_name(number, tail);
    let saves = cat(&[SAVES, &folder]);
    let rm = resman(h);
    h.call(c::CREATE_DIRECTORY, rm, &[Arg::text(FUTURE)]);
    let rm = resman(h);
    h.call(c::CLEAN_DIRECTORY, rm, &[Arg::text(FUTURE), Arg::Int(0), Arg::Int(0)]);
    let path = cat(&[&saves, SEPARATOR, SAVEGAME]);
    let block = h.call(c::NEW, 0, &[Arg::Int(0xd0)]);
    let erf = if block == 0 { 0 } else { h.call(c::ERF_NEW, block, &[]) };
    h.call(c::ERF_OPEN, erf, &[Arg::Text(path.clone())]);
    h.call(c::ERF_READ, erf, &[Arg::Text(path.clone())]);
    let app = client_app(h);
    let step = h.call(c::GET_LOAD_STEP, app, &[Arg::Int(0)]) & 0xff;
    h.call(
        c::ERF_UNPACK,
        erf,
        &[Arg::Text(path), Arg::text(FUTURE), Arg::Int(u32::MAX), Arg::Int(crate::saveload_flow::LOAD_PROGRESS), Arg::Int(0), Arg::Int(step)],
    );
    if erf != 0 {
        h.call(c::ERF_DELETE, erf, &[]);
        h.call(c::DELETE, 0, &[Arg::Int(erf)]);
    }
    1
}

/// The twins' body: `list` is (its `void_return(0xbc51)` in the CORRUPT branch).
fn stage(h: &mut impl WorldHost, this: u32, number: i32, tail: &[u8], list: bool) -> u32 {
    if h.call(STAGE_UNPACK, this, &[Arg::Int(number as u32), Arg::text(tail)]) != 0 {
        let base = h.read(g::EXO_BASE);
        let aliases = h.read(base.wrapping_add(0xc));
        let (_, in_progress) = h.call_string(c::RESOLVE, aliases, &[Arg::Local, Arg::text(IN_PROGRESS), Arg::Int(0xffff)]);
        let base = h.read(g::EXO_BASE);
        let aliases = h.read(base.wrapping_add(0xc));
        let (_, future) = h.call_string(c::RESOLVE, aliases, &[Arg::Local, Arg::text(FUTURE), Arg::Int(0xffff)]);
        let rm = resman(h);
        h.call(c::NUKE_DIRECTORY, rm, &[Arg::text(IN_PROGRESS), Arg::Int(1), Arg::Int(1)]);
        let future = cut_last(&future);
        let in_progress = cut_last(&in_progress);
        h.call(c::RENAME, 0, &[Arg::Text(future), Arg::Text(in_progress)]);
        return 1;
    }
    let folder = folder_name(number, tail);
    let saves = cat(&[SAVES, &folder]);
    let app = client_app(h);
    h.call(c::SHOW_SAVING, app, &[Arg::Int(0), Arg::Int(1), Arg::Int(1)]);
    if list {
        h.call(c::VOID_RETURN_4, this, &[Arg::Int(0xbc51)]);
    }
    let path = cat(&[&saves, SEPARATOR, CORRUPT]);
    h.call(c::FILE_OPEN, LOCAL_FILE, &[Arg::Text(path), Arg::Int(0), Arg::text(WRITE_MODE)]);
    h.call(c::FILE_WRITE, LOCAL_FILE, &[Arg::text(CORRUPT)]);
    h.call(c::FILE_FLUSH, LOCAL_FILE, &[]);
    h.call(c::FILE_CLOSE, LOCAL_FILE, &[]);
    0
}

pub fn stage_load(h: &mut impl WorldHost, screen: u32, number: i32, tail: &[u8]) -> u32 {
    stage(h, screen, number, tail, true)
}

pub fn stage_quick(h: &mut impl WorldHost, gui: u32, number: i32, tail: &[u8]) -> u32 {
    stage(h, gui, number, tail, false)
}

// --- CB_CLOUDSAVE ---------------------------------------------------------------------------------------------------

/// The folder scan makes twice: the list emptied or made by the caller, `SAVES:` listed and filtered; the
/// count it leaves.
fn scan(h: &mut impl WorldHost, screen: u32) -> i32 {
    let base = h.read(g::EXO_BASE);
    h.call(c::LIST_FOLDERS, base, &[Arg::Local, Arg::text(SAVES), Arg::Int(0xffff), Arg::Int(1), Arg::Int(1)]);
    h.call(c::FILTER_FOLDERS, screen, &[Arg::Local]);
    h.read(LOCAL_LIST.wrapping_add(4)) as i32
}

/// `!= 0 ? 0 : 1` on the cloud option's byte (`neg; sbb; add 1`).
fn flip_cloud(h: &mut impl WorldHost) {
    let on = h.read_byte(crate::saveload_flow::CLOUD);
    h.write_byte(crate::saveload_flow::CLOUD, u8::from(on == 0));
}

pub fn cloud_box_state(h: &mut impl WorldHost, screen: u32) {
    if h.read(screen.wrapping_add(0x68)) & 1 != 0 {
        return;
    }
    h.call(c::LIST_NEW, LOCAL_LIST, &[Arg::Int(0)]);
    if scan(h, screen) > 0 {
        flip_cloud(h);
        h.call(c::LIST_RESET, LOCAL_LIST, &[Arg::Int(0)]);
        if scan(h, screen) <= 0 {
            let check = h.call(VIRTUAL | 0x5c, screen.wrapping_add(0xef0), &[]);
            h.call(VIRTUAL | 0x88, check, &[Arg::Int(0)]);
        }
        flip_cloud(h);
    } else {
        flip_cloud(h);
        let on = u32::from(h.read_byte(crate::saveload_flow::CLOUD));
        let check = h.call(VIRTUAL | 0x5c, screen.wrapping_add(0xef0), &[]);
        let flags = h.read(check.wrapping_add(0x1d4));
        h.write(check.wrapping_add(0x1d4), (flags & !1) | (on & 1));
        let check = h.call(VIRTUAL | 0x5c, screen.wrapping_add(0xef0), &[]);
        h.call(VIRTUAL | 0x88, check, &[Arg::Int(0)]);
    }
    h.call(c::LIST_DELETE, LOCAL_LIST, &[]);
}

// --- the entries' constructors ----------------------------------------------------------------------------------------

/// CSWGuiRadioButton's and CSWGuiSaveLoadEntry's vtables, stored in that order.
pub const RADIO_VTABLE: u32 = 0x009a_40fc;
pub const ENTRY_VTABLE: u32 = 0x009a_4054;
/// The entry's CExoStrings, in the constructors' order.
pub const ENTRY_STRINGS: [u32; 8] = [0x1ec, 0x1f4, 0x1fc, 0x204, 0x20c, 0x214, 0x21c, 0x224];

/// What both constructors build before their own part: the button, the two vtables, the eight strings, the three
/// portraits (CResRef's constructor: sixteen zeros) and.
fn entry_members(h: &mut impl WorldHost, this: u32) {
    h.call(c::BUTTON_NEW, this, &[]);
    h.write(this, RADIO_VTABLE);
    h.write(this, ENTRY_VTABLE);
    for off in ENTRY_STRINGS {
        h.empty_text(this.wrapping_add(off));
    }
    for i in 0..3u32 {
        for k in 0..4u32 {
            h.write(this.wrapping_add(0x22c + 0x10 * i + 4 * k), 0);
        }
    }
    h.empty_text(this.wrapping_add(0x264));
}

fn set_flag(h: &mut impl WorldHost, this: u32, bit: u32, on: bool) {
    let at = this.wrapping_add(0x1d0);
    let flags = h.read(at);
    h.write(at, (flags & !(1 << bit)) | (u32::from(on) << bit));
}

/// (no arguments): the empty entry; answers `this`.
pub fn entry_new(h: &mut impl WorldHost, this: u32) -> u32 {
    entry_members(h, this);
    h.write_byte(this.wrapping_add(0x1e0), 0);
    for i in 0..10u32 {
        h.write_byte(this.wrapping_add(0x1e1 + i), 0);
    }
    set_flag(h, this, 0, false);
    set_flag(h, this, 3, false);
    set_flag(h, this, 4, false);
    h.write(this.wrapping_add(0x1d4), 0);
    h.write(this.wrapping_add(0x1d8), 0);
    set_flag(h, this, 2, false);
    h.write(this.wrapping_add(0x1dc), 0);
    set_flag(h, this, 1, false);
    set_flag(h, this, 6, false);
    set_flag(h, this, 7, false);
    set_flag(h, this, 8, false);
    h.set_text(this.wrapping_add(0x1ec), BAD);
    h.write(this.wrapping_add(0x26c), 0);
    h.write(this.wrapping_add(0x25c), 0);
    h.write(this.wrapping_add(0x260), 0);
    this
}

/// The events copies, in its order.
pub const COPIED_EVENTS: [u32; 4] = [0x27, 0x29, 0, 0x2a];
/// The height of the copy's extent before the scale (`fild 0x24`).
pub const ENTRY_HEIGHT: i32 = 0x24;

pub fn entry_copy(h: &mut impl WorldHost, this: u32, other: u32) -> u32 {
    entry_members(h, this);
    // The extent {0, 0, 0, 0x24 x the GUI's scale}: the scale stored as a float, the product on the x87 (exact in a
    // double: 36 times a float), truncated by __ftol.
    let scale = h.call_float(c::GUI_SCALE, 0, &[]);
    let height = ftol(f64::from(ENTRY_HEIGHT) * f64::from(scale));
    h.call(c::BUTTON_INIT, this, &[Arg::Floats(vec![0, 0, 0, height as u32]), Arg::Int(other)]);
    let b = h.read_byte(other.wrapping_add(0x1e0));
    h.write_byte(this.wrapping_add(0x1e0), b);
    for i in 0..10u32 {
        let b = h.read_byte(other.wrapping_add(0x1e1 + i));
        h.write_byte(this.wrapping_add(0x1e1 + i), b);
    }
    let bit = |h: &mut _, n: u32| WorldHost::read(h, other.wrapping_add(0x1d0)) >> n & 1 != 0;
    let copy = |h: &mut _, off: u32| {
        let v = WorldHost::read(h, other.wrapping_add(off));
        WorldHost::write(h, this.wrapping_add(off), v);
    };
    for n in [0, 3, 4] {
        let on = bit(h, n);
        set_flag(h, this, n, on);
    }
    copy(h, 0x1d4);
    copy(h, 0x1d8);
    let on = bit(h, 2);
    set_flag(h, this, 2, on);
    copy(h, 0x1dc);
    for n in [1, 6, 7] {
        let on = bit(h, n);
        set_flag(h, this, n, on);
    }
    let name = h.text(other.wrapping_add(0x1ec));
    h.set_text(this.wrapping_add(0x1ec), &name);
    for n in [8, 5] {
        let on = bit(h, n);
        set_flag(h, this, n, on);
    }
    for off in [0x1f4, 0x1fc, 0x204, 0x20c, 0x214, 0x21c] {
        let t = h.text(other.wrapping_add(off));
        h.set_text(this.wrapping_add(off), &t);
    }
    // The portraits: into a local, CResRef::operator= (lowercased) into the field.
    for i in 0..3u32 {
        entry_portrait(h, other, LOCAL_PORTRAIT, i as i32);
        let mut r = [0u8; 16];
        for (k, b) in r.iter_mut().enumerate() {
            *b = h.read_byte(LOCAL_PORTRAIT.wrapping_add(k as u32)).to_ascii_lowercase();
        }
        tsl_net::client::world_host::write_resref(h, this.wrapping_add(0x22c + 0x10 * i), r);
    }
    copy(h, 0x25c);
    copy(h, 0x260);
    let (_, pc) = h.call_string(c::ENTRY_PC_NAME, other, &[Arg::Local]);
    h.set_text(this.wrapping_add(0x264), &pc);
    copy(h, 0x26c);
    // The two event DWORDs, zeroed once; each event's kept from the call before when leaves them.
    h.write(LOCAL_EVENTS, 0);
    h.write(LOCAL_EVENTS.wrapping_add(4), 0);
    for event in COPIED_EVENTS {
        h.call(c::GET_EVENT, other, &[Arg::Int(event), Arg::Local, Arg::Local]);
        let (a, b) = (h.read(LOCAL_EVENTS), h.read(LOCAL_EVENTS.wrapping_add(4)));
        if b != 0 && a != 0 {
            h.call(c::ADD_EVENT, this, &[Arg::Int(event), Arg::Int(a), Arg::Int(b)]);
        }
    }
    this
}

// --- the load --------------------------------------------------------------------------------------------------------

/// The load screen's steps: the module's screen, no music, ShowLoadScreen(0, 1, 0), the hint
/// flags (GAMEPLAYHINT, STORYHINT0..9), the hint for the module and its timer.
fn load_screen(h: &mut impl WorldHost, app: u32, entry: u32) {
    let module = h.text(entry.wrapping_add(0x204));
    h.call(c::LOAD_SCREEN, app, &[Arg::Text(module.clone())]);
    h.call(c::LOAD_MUSIC, app, &[Arg::Text(Vec::new())]);
    h.call(c::SHOW_LOAD_SCREEN, app, &[Arg::Int(0), Arg::Int(1), Arg::Int(0)]);
    let hint = h.read_byte(entry.wrapping_add(0x1e0));
    h.call(c::GAMEPLAY_HINT, app, &[Arg::Int(u32::from(hint))]);
    for i in 0..10u32 {
        let story = h.read_byte(entry.wrapping_add(0x1e1 + i));
        h.call(c::STORY_HINT, app, &[Arg::Int(u32::from(story)), Arg::Int(i)]);
    }
    let strref = h.call(c::NEXT_HINT, app, &[Arg::Text(module), Arg::Int(2)]);
    h.call(c::SET_HINT, app, &[Arg::Int(strref)]);
    h.call(c::HINT_TIMER, app, &[Arg::Int(0)]);
}

/// The panel closed as the screen's closers mark it: loses 0x80 and takes 0x200 in 0x300.
fn mark_closed(h: &mut impl WorldHost, screen: u32) {
    let at = screen.wrapping_add(0x48);
    let v = h.read(at);
    h.write(at, v & 0xffff_ff7f);
    let v = h.read(at);
    h.write(at, (v & 0xffff_fcff) | 0x200);
}

/// The world paused ( on the app manager, the client's and the server's world timers).
fn pause_worlds(h: &mut impl WorldHost) {
    let manager = h.read(APP_MANAGER);
    h.call(c::MANAGER_RESET, manager, &[Arg::Int(0)]);
    let app = client_app(h);
    let timer = h.call(c::CLIENT_TIMER, app, &[]);
    h.call(c::PAUSE_TIMER, timer, &[]);
    let server = server_app(h);
    let timer = h.call(c::SERVER_TIMER, server, &[]);
    h.call(c::PAUSE_TIMER, timer, &[]);
}

fn connect(h: &mut impl WorldHost, app: u32) {
    let (_, name) = h.call_string(c::CONNECT_NAME, app, &[Arg::Local]);
    let net = h.call(VIRTUAL | 0x10, app, &[]);
    let byte = h.read_byte(g::CONNECT_BYTE);
    h.call(c::CONNECT, net, &[Arg::Int(0), Arg::Text(name), Arg::Text(Vec::new()), Arg::Int(10), Arg::Int(u32::from(byte))]);
    let message = h.call(c::SWC_MESSAGE, app, &[]);
    h.call(c::SEND_READY, message, &[]);
}

/// `while [[manager_at] + 0x98] != 0: PopModalPanel` (the modal panels all popped).
fn pop_modals(h: &mut impl WorldHost, manager_at: u32) {
    loop {
        let manager = h.read(manager_at);
        if h.read(manager.wrapping_add(0x98)) == 0 {
            break;
        }
        let manager = h.read(manager_at);
        h.call(c::POP_MODAL, manager, &[]);
    }
}

pub fn load_button(h: &mut impl WorldHost, screen: u32, entry: u32) {
    let from_menu = |h: &mut _| WorldHost::read(h, screen.wrapping_add(0x68)) >> 1 & 1 != 0;
    if !from_menu(h) {
        let app = client_app(h);
        let gui = h.call(c::IN_GAME_GUI, app, &[]);
        let message_box = h.read(gui.wrapping_add(0xa0));
        if h.read(message_box.wrapping_add(0x68)) & 1 == 0 && h.read(screen.wrapping_add(0x1e40)) == 0 {
            return;
        }
    }
    let sound = h.read(g::BEFORE_LOAD);
    let value = h.read(g::BEFORE_LOAD_ARG);
    h.call(c::BEFORE_LOAD, sound, &[Arg::Int(value), Arg::Int(0)]);
    let app = client_app(h);
    if from_menu(h) {
        h.call(c::LOAD_FROM_MENU, app, &[]);
    } else {
        h.call(c::LOAD_IN_GAME, app, &[]);
    }
    let app = client_app(h);
    h.call(c::BEFORE_STAGING, 0, &[]);
    let a = client_app(h);
    let gui = h.call(c::IN_GAME_GUI, a, &[]);
    h.call(c::SET_UNPAUSEABLE, gui, &[Arg::Int(1)]);
    let flags = h.read(entry.wrapping_add(0x1d0));
    if flags & REBOOT_AUTOSAVE != 0 {
        return;
    }
    if flags & PC_AUTOSAVE != 0 {
        let manager = h.read(screen.wrapping_add(0x1c));
        h.call(c::POP_MODAL, manager, &[]);
        let gui = h.call(c::IN_GAME_GUI, app, &[]);
        h.call(c::HIDE_MENU, gui, &[Arg::Int(0)]);
        let module = h.text(entry.wrapping_add(0x204));
        h.call(c::LOAD_SCREEN, app, &[Arg::Text(module)]);
        h.call(c::LOAD_MUSIC, app, &[Arg::Text(Vec::new())]);
        h.call(c::SHOW_LOAD_SCREEN, app, &[Arg::Int(1), Arg::Int(1), Arg::Int(0)]);
        h.call(c::LOAD_BAR, app, &[Arg::Int(0), Arg::Int(1)]);
        update_screen(h);
        if !from_menu(h) {
            let manager = h.read(APP_MANAGER);
            h.call(c::DESTROY_SERVER, manager, &[]);
            let a = client_app(h);
            h.call(c::CLIENT_RESET, a, &[]);
        }
        pause_worlds(h);
        connect(h, app);
        h.call(c::SET_INPUT_CLASS, app, &[Arg::Int(0), Arg::Int(1)]);
        h.call(c::DISABLE_INPUT, app, &[]);
        h.call(AUTOSAVE_LOAD, screen, &[Arg::Int(entry.wrapping_add(0x204))]);
        mark_closed(h, screen);
        return;
    }
    if from_menu(h) {
        load_screen(h, app, entry);
        let number = h.read(entry.wrapping_add(0x1d4));
        // The tail and the module copied into locals (CExoString's copy constructor) for the load below.
        let tail = h.text(entry.wrapping_add(0x1f4));
        let module = h.text(entry.wrapping_add(0x204));
        let n = h.read(entry.wrapping_add(0x1d4));
        if h.call(STAGE_LOAD, screen, &[Arg::Int(n), Arg::Text(tail.clone()), Arg::Int(entry)]) == 0 {
            return;
        }
        mark_closed(h, screen);
        pause_worlds(h);
        connect(h, app);
        h.call(c::PLAYER_NAME, app, &[Arg::text(PLAYER_TEST)]);
        h.call(c::SET_INPUT_CLASS, app, &[Arg::Int(0), Arg::Int(1)]);
        h.call(c::DISABLE_INPUT, app, &[]);
        let server = server_app(h);
        h.call(c::SERVER_LOADING, server, &[Arg::Int(1)]);
        let a = client_app(h);
        h.call(c::CLIENT_LOADING, a, &[Arg::Int(1)]);
        let a = client_app(h);
        h.call(c::LOAD_GAME, a, &[Arg::Int(number), Arg::Text(tail), Arg::Text(module)]);
        return;
    }
    let app = client_app(h);
    load_screen(h, app, entry);
    let n = h.read(entry.wrapping_add(0x1d4));
    let tail = h.text(entry.wrapping_add(0x1f4));
    if h.call(STAGE_LOAD, screen, &[Arg::Int(n), Arg::Text(tail), Arg::Int(entry)]) == 0 {
        return;
    }
    mark_closed(h, screen);
    pop_modals(h, screen.wrapping_add(0x1c));
    let gui = h.call(c::IN_GAME_GUI, app, &[]);
    h.call(c::HIDE_MENU, gui, &[Arg::Int(1)]);
    let server = server_app(h);
    h.call(c::SERVER_LOADING, server, &[Arg::Int(1)]);
    let a = client_app(h);
    h.call(c::CLIENT_LOADING, a, &[Arg::Int(1)]);
    let number = h.read(entry.wrapping_add(0x1d4));
    let a = client_app(h);
    let tail = h.text(entry.wrapping_add(0x1f4));
    let module = h.text(entry.wrapping_add(0x204));
    h.call(c::LOAD_GAME, a, &[Arg::Int(number), Arg::Text(tail), Arg::Text(module)]);
}

pub fn quick_load(h: &mut impl WorldHost, gui: u32) {
    h.call(c::LIST_NEW, LOCAL_LIST, &[Arg::Int(0)]);
    let base = h.read(g::EXO_BASE);
    h.call(c::LIST_FOLDERS, base, &[Arg::Local, Arg::text(SAVES), Arg::Int(0xffff), Arg::Int(1), Arg::Int(1)]);
    let rm = resman(h);
    if h.call(c::CREATE_DIRECTORY, rm, &[Arg::text(TEMP)]) == 0 {
        let rm = resman(h);
        h.call(c::CLEAN_DIRECTORY, rm, &[Arg::text(TEMP), Arg::Int(0), Arg::Int(0)]);
    }
    let mut i: i32 = 0;
    let entry = loop {
        if i >= h.read(LOCAL_LIST.wrapping_add(4)) as i32 {
            let rm = resman(h);
            h.call(c::REMOVE_RESOURCE_DIRECTORY, rm, &[Arg::text(TEMP)]);
            h.call(c::LIST_DELETE, LOCAL_LIST, &[]);
            return;
        }
        let block = h.call(c::NEW, 0, &[Arg::Int(0x270)]);
        let entry = if block == 0 { 0 } else { h.call(ENTRY_NEW, block, &[]) };
        let data = h.read(LOCAL_LIST);
        let folder = h.text(data.wrapping_add(8 * i as u32));
        h.call(c::LOAD_DATA, entry, &[Arg::Text(folder)]);
        if entry == 0 {
            // the engine reads of the null entry: it crashes; the standalone flow stops.
            return;
        }
        if h.read(entry.wrapping_add(0x1d4)) == 0 {
            break entry;
        }
        h.call(VIRTUAL, entry, &[Arg::Int(1)]);
        i += 1;
    };
    let sound = h.read(g::BEFORE_LOAD);
    let value = h.read(g::BEFORE_LOAD_ARG);
    h.call(c::BEFORE_LOAD, sound, &[Arg::Int(value), Arg::Int(0)]);
    let app = client_app(h);
    h.call(c::LOAD_IN_GAME, app, &[]);
    let app = client_app(h);
    h.call(c::BEFORE_STAGING, 0, &[]);
    let in_game = h.call(c::IN_GAME_GUI, app, &[]);
    h.call(c::SET_UNPAUSEABLE, in_game, &[Arg::Int(1)]);
    load_screen(h, app, entry);
    let number = h.read(entry.wrapping_add(0x1d4));
    let tail = h.text(entry.wrapping_add(0x1f4));
    if h.call(STAGE_QUICK, gui, &[Arg::Int(number), Arg::Text(tail)]) == 0 {
        h.call(c::LIST_DELETE, LOCAL_LIST, &[]);
        return;
    }
    pop_modals(h, gui.wrapping_add(0x38));
    let in_game = h.call(c::IN_GAME_GUI, app, &[]);
    h.call(c::HIDE_MENU, in_game, &[Arg::Int(1)]);
    let server = server_app(h);
    h.call(c::SERVER_LOADING, server, &[Arg::Int(1)]);
    let number = h.read(entry.wrapping_add(0x1d4));
    let a = client_app(h);
    let tail = h.text(entry.wrapping_add(0x1f4));
    let module = h.text(entry.wrapping_add(0x204));
    h.call(c::LOAD_GAME, a, &[Arg::Int(number), Arg::Text(tail), Arg::Text(module)]);
    h.call(VIRTUAL, entry, &[Arg::Int(1)]);
    h.call(c::LIST_DELETE, LOCAL_LIST, &[]);
}

/// The bar values sets, in its order: loadbar.rs `LOAD_VALUES` is the same list.
pub const AUTOSAVE_BAR: [u32; 9] = [5, 10, 0x19, 0x1e, 0x23, 0x28, 0x2d, 0x32, 10];
/// The load steps' weights it sets after.
pub const LOAD_STEPS: [(u32, u32); 5] = [(0, 10), (1, 0x14), (2, 0x17), (3, 0x17), (4, 0x17)];

pub fn autosave_load(h: &mut impl WorldHost, screen: u32, module: u32) {
    let server = server_app(h);
    h.call(c::SERVER_PREPARE, server, &[]);
    let server = server_app(h);
    h.call(c::SERVER_MODE, server, &[Arg::Int(1)]);
    bar(h, 5);
    let saves = cat(&[SAVES, &folder_name(1, AUTOSAVE_TAIL)]);
    let rm = resman(h);
    if h.call(c::CREATE_DIRECTORY, rm, &[Arg::text(IN_PROGRESS)]) == 0 {
        let rm = resman(h);
        h.call(c::CLEAN_DIRECTORY, rm, &[Arg::text(IN_PROGRESS), Arg::Int(0), Arg::Int(0)]);
    }
    let block = h.call(c::NEW, 0, &[Arg::Int(0xd0)]);
    let erf = if block == 0 { 0 } else { h.call(c::ERF_NEW, block, &[]) };
    let path = cat(&[&saves, SEPARATOR, SAVEGAME]);
    h.call(c::ERF_OPEN, erf, &[Arg::Text(path.clone())]);
    h.call(c::ERF_READ, erf, &[Arg::Text(path.clone())]);
    bar(h, 10);
    update_screen(h);
    h.call(
        c::ERF_UNPACK,
        erf,
        &[Arg::Text(path), Arg::text(IN_PROGRESS), Arg::Int(u32::MAX), Arg::Int(crate::saveload_flow::LOAD_PROGRESS), Arg::Int(10), Arg::Int(10)],
    );
    let rm = resman(h);
    h.call(c::CREATE_DIRECTORY, rm, &[Arg::text(TEMP)]);
    let pifo = cat(&[&saves, SEPARATOR, b"pifo"]);
    let rm = resman(h);
    h.call(c::FILE_COPY, rm, &[Arg::Text(pifo), Arg::text(b"TEMP:pifo"), Arg::Int(RES_IFO), Arg::Int(0xffff)]);
    let app = client_app(h);
    h.call(c::CLIENT_PIFO, app, &[Arg::Int(1)]);
    bar(h, 0x19);
    update_screen(h);
    let rm = resman(h);
    h.call(c::ADD_RESOURCE_DIRECTORY, rm, &[Arg::Text(saves.clone())]);
    let server = server_app(h);
    let table = h.call(c::PARTY_TABLE, server, &[]);
    h.call(c::LOAD_TABLE_INFO, table, &[]);
    bar(h, 0x1e);
    update_screen(h);
    let server = server_app(h);
    let part = h.call(c::SERVER_PART, server, &[]);
    h.call(c::SERVER_PART_LOAD, part, &[]);
    bar(h, 0x23);
    update_screen(h);
    let block = h.call(c::NEW, 0, &[Arg::Int(0xa0)]);
    let gff = if block == 0 {
        0
    } else {
        let mut savenfo = [0u8; 16];
        savenfo[..7].copy_from_slice(b"savenfo");
        h.call(c::GFF_NEW, block, &[Arg::Int(0), Arg::text(b"NFO "), Arg::ResRef(savenfo)])
    };
    h.call(c::GFF_TOP, gff, &[Arg::Local]);
    bar(h, 0x28);
    update_screen(h);
    h.call(c::PARAMS_NEW, LOCAL_PARAMS, &[]);
    if h.call(c::GFF_STRUCT, gff, &[Arg::Local, Arg::Local, Arg::text(b"AUTOSAVEPARAMS")]) != 0 {
        h.call(c::PARAMS_READ, LOCAL_PARAMS, &[Arg::Int(gff), Arg::Local]);
    }
    if gff != 0 {
        h.call(VIRTUAL, gff, &[Arg::Int(1)]);
    }
    bar(h, 0x2d);
    update_screen(h);
    let waypoint = h.text(LOCAL_PARAMS.wrapping_add(8));
    let server = server_app(h);
    // CExoString::operator!=("*"): a null buffer reads as "".
    let to = if waypoint.as_slice() != ANY_WAYPOINT { waypoint } else { Vec::new() };
    h.call(c::MOVE_TO_WAYPOINT, server, &[Arg::Text(to)]);
    let p = LOCAL_PARAMS;
    let time = [
        h.read(p + 0x40),
        u32::from(h.read_byte(p + 0x44)),
        u32::from(h.read_byte(p + 0x45)),
        u32::from(h.read_byte(p + 0x46)),
        u32::from(h.read_word(p + 0x48)),
        u32::from(h.read_word(p + 0x4a)),
        u32::from(h.read_word(p + 0x4c)),
    ];
    let server = server_app(h);
    h.call(c::MOVE_TO_TIME, server, &time.map(Arg::Int));
    let pause_time = h.read(p + 0x54);
    let server = server_app(h);
    h.call(c::PAUSED_TIME_OF_DAY, server, &[Arg::Int(pause_time)]);
    let pause_day = h.read(p + 0x50);
    let server = server_app(h);
    h.call(c::PAUSED_CALENDAR_DAY, server, &[Arg::Int(pause_day)]);
    for k in 0..6u32 {
        let movie = h.text(p + 0x10 + 8 * k);
        let app = client_app(h);
        h.call(c::QUEUE_MOVIE, app, &[Arg::Text(movie)]);
    }
    let app = client_app(h);
    let gui = h.call(c::IN_GAME_GUI, app, &[]);
    h.call(c::STATUS_SUMMARY, gui, &[Arg::Local]);
    let music = h.text(p);
    let app = client_app(h);
    h.call(c::LOAD_MUSIC, app, &[Arg::Text(music)]);
    let rm = resman(h);
    h.call(c::REMOVE_RESOURCE_DIRECTORY, rm, &[Arg::Text(saves)]);
    bar(h, 0x32);
    update_screen(h);
    mark_closed(h, screen);
    bar(h, 10);
    for (step, weight) in LOAD_STEPS {
        let app = client_app(h);
        h.call(c::LOAD_STEP_WEIGHT, app, &[Arg::Int(step), Arg::Int(weight)]);
    }
    let server = server_app(h);
    h.call(c::SERVER_LOAD_FLAG, server, &[Arg::Int(1)]);
    let target = h.text(module);
    let server = server_app(h);
    h.call(c::START_MODULE, server, &[Arg::Text(target)]);
    h.call(c::PARAMS_DELETE, LOCAL_PARAMS, &[]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_net::client::world_host::Recording;

    fn app(r: &mut Recording) -> (u32, u32) {
        r.poke(APP_MANAGER, 0x100);
        r.poke(0x104, 0x200);
        r.poke(0x108, 0x300);
        r.poke(g::RESMAN, 0x400);
        r.poke(g::EXO_BASE, 0x500);
        r.poke(0x50c, 0x600);
        (0x200, 0x300)
    }

    #[test]
    fn the_folder_matches_expected() {
        assert_eq!(folder_name(0, b"QUICKSAVE"), b"000000 - QUICKSAVE");
        assert_eq!(folder_name(18, b"Game17"), b"000018 - Game17");
        assert_eq!(folder_name(-1, b"000018 - Game17"), b"000018 - Game17");
        assert_eq!(folder_name(-2, b"x"), b"-00002 - x");
        assert_eq!(folder_name(1, AUTOSAVE_TAIL), b"000001 - AUTOSAVE");
    }

    #[test]
    fn the_unpack() {
        let mut r = Recording::new();
        app(&mut r);
        r.answer(c::NEW, &[0x7000]);
        r.answer(c::ERF_NEW, &[0x7000]);
        r.answer(c::GET_LOAD_STEP, &[0x1234_5617]);
        assert_eq!(stage_unpack(&mut r, 18, b"Game17"), 1);
        assert_eq!(
            r.called(),
            [c::CREATE_DIRECTORY, c::CLEAN_DIRECTORY, c::NEW, c::ERF_NEW, c::ERF_OPEN, c::ERF_READ, c::GET_LOAD_STEP, c::ERF_UNPACK, c::ERF_DELETE, c::DELETE]
        );
        let unpack = &r.calls[7];
        assert_eq!(unpack.2[0], Arg::Text(b"SAVES:000018 - Game17\\SAVEGAME".to_vec()));
        assert_eq!(unpack.2[3], Arg::Int(0x0085_2990));
        assert_eq!(unpack.2[5], Arg::Int(0x17), "the step's BYTE");
        // operator new failing: the null file's calls still made, nothing deleted.
        let mut r = Recording::new();
        app(&mut r);
        stage_unpack(&mut r, -1, b"x");
        assert!(!r.called().contains(&c::ERF_DELETE) && !r.called().contains(&c::ERF_NEW));
        assert_eq!(r.calls[3].1, 0, "on the null file");
    }

    /// The twins: the rename with each resolved alias's last character cut; void_return in the CORRUPT
    /// branch only.
    #[test]
    fn the_twins_stage_or_mark_corrupt() {
        let mut r = Recording::new();
        app(&mut r);
        r.answer(STAGE_UNPACK, &[1]);
        r.strings.insert(c::RESOLVE, b"C:\\saves\\gip\\".to_vec());
        assert_eq!(stage_quick(&mut r, 0x900, 0, b"QUICKSAVE"), 1);
        assert_eq!(r.called(), [STAGE_UNPACK, c::RESOLVE, c::RESOLVE, c::NUKE_DIRECTORY, c::RENAME]);
        assert_eq!(r.calls[4].2, [Arg::Text(b"C:\\saves\\gip".to_vec()), Arg::Text(b"C:\\saves\\gip".to_vec())]);
        for (list, extra) in [(true, 1usize), (false, 0)] {
            let mut r = Recording::new();
            app(&mut r);
            let got = if list { stage_load(&mut r, 0x900, 3, b"Game2") } else { stage_quick(&mut r, 0x900, 3, b"Game2") };
            assert_eq!(got, 0);
            assert_eq!(r.calls.len(), 6 + extra);
            assert_eq!(r.calls[2 + extra].2[0], Arg::Text(b"SAVES:000003 - Game2\\CORRUPT".to_vec()));
            assert!(r.calls[2 + extra..].iter().all(|c| c.1 == LOCAL_FILE));
        }
        assert_eq!(cut_last(b""), b"");
        assert_eq!(cut_last(b"a"), b"");
    }

    /// : the saves there (count 2): the option flipped and back, the other kind with none ticks nothing off
    /// but tells the box (0); none there: the option left flipped and copied into the box's bit 0.
    #[test]
    fn the_cloud_box() {
        let mut r = Recording::new();
        app(&mut r);
        r.poke(LOCAL_LIST + 4, 2);
        r.answer(VIRTUAL | 0x5c, &[0x5000]);
        r.memory.insert(crate::saveload_flow::CLOUD, 0);
        cloud_box_state(&mut r, 0x900);
        assert_eq!(r.read_byte(crate::saveload_flow::CLOUD), 0, "flipped and back");
        assert!(!r.called().contains(&(VIRTUAL | 0x5c)), "the other kind had saves (the count stays 2 here)");
        let mut r = Recording::new();
        app(&mut r);
        r.poke(0x5000 + 0x1d4, 0xffff_fffe);
        r.answer(VIRTUAL | 0x5c, &[0x5000]);
        cloud_box_state(&mut r, 0x900);
        assert_eq!(r.read_byte(crate::saveload_flow::CLOUD), 1, "left flipped");
        assert_eq!(r.read(0x5000 + 0x1d4), 0xffff_ffff);
        assert_eq!(*r.called().last().unwrap(), c::LIST_DELETE);
    }

    /// The copy constructor's extent: 0x24 times the scale, truncated (36 x 0.7 = 25.2 -> 25; x 1.5 = 54).
    #[test]
    fn the_copy_extent() {
        for (scale, height) in [(0.7f32, 25u32), (1.5, 54), (0.0, 0)] {
            let mut r = Recording::new();
            r.floats.insert(c::GUI_SCALE, scale);
            entry_copy(&mut r, 0x1000, 0x2000);
            let init = r.calls.iter().find(|c| c.0 == c::BUTTON_INIT).unwrap();
            assert_eq!(init.2[0], Arg::Floats(vec![0, 0, 0, height]));
        }
    }

    /// The Load button: the flags' branches.
    #[test]
    fn the_load_button_branches() {
        let run = |flags: u32, menu: bool| {
            let mut r = Recording::new();
            app(&mut r);
            r.poke(0x900 + 0x68, if menu { 2 } else { 0 });
            r.poke(0x900 + 0x1e40, 1);
            r.poke(0x800 + 0x1d0, flags);
            r.answer(STAGE_LOAD, &[1]);
            load_button(&mut r, 0x900, 0x800);
            r.called()
        };
        assert!(run(REBOOT_AUTOSAVE, false).ends_with(&[c::SET_UNPAUSEABLE]));
        assert!(run(PC_AUTOSAVE, false).contains(&AUTOSAVE_LOAD));
        assert!(run(PC_AUTOSAVE, false).contains(&c::DESTROY_SERVER));
        assert!(!run(PC_AUTOSAVE, true).contains(&c::DESTROY_SERVER));
        assert!(run(0, true).contains(&c::PLAYER_NAME));
        assert!(!run(0, false).contains(&c::PLAYER_NAME));
        // The gate shut: in game, the box's bit 0 clear and confirmation flag clear.
        let mut r = Recording::new();
        app(&mut r);
        load_button(&mut r, 0x900, 0x800);
        assert_eq!(r.called(), [c::IN_GAME_GUI]);
    }

    /// The autosave load's bar values and load steps, in the game's order.
    #[test]
    fn the_autosave_bar() {
        let mut r = Recording::new();
        app(&mut r);
        r.answer(c::NEW, &[0x7000]);
        autosave_load(&mut r, 0x900, 0x800);
        let bars: Vec<u32> = r.calls.iter().filter(|c| c.0 == c::LOAD_BAR).map(|c| if let Arg::Int(v) = c.2[0] { v } else { 0 }).collect();
        assert_eq!(bars, AUTOSAVE_BAR);
        assert_eq!(r.called().last(), Some(&c::PARAMS_DELETE));
        assert_eq!(r.read(0x900 + 0x48) & 0x380, 0x200);
    }
}
