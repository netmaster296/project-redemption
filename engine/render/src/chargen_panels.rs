//! - every panel: the manager, the flags (bit 7 and bits 8-9: [`mark_removed`])

use tsl_net::client::world_host::{APP_MANAGER, Arg, RULES, VIRTUAL, WorldHost};

/// The callees, by address.
pub mod callee {
    pub const SET_COLOR: u32 = 0x0041_7010;
    pub const SET_TEXT: u32 = 0x0041_6e30;
    pub const SET_STRREF: u32 = 0x0041_6ea0;
    pub const SET_FILL: u32 = 0x0041_4840;
    pub const POP_MODAL: u32 = 0x0041_09c0;
    pub const ADD_PANEL: u32 = 0x0041_0530;
    pub const REMOVE_PANEL: u32 = 0x0041_0670;
    pub const HAS_PANEL: u32 = 0x0041_0800;
    pub const PLAY_GUI_SOUND: u32 = 0x0041_22a0;
    /// allocator.
    pub const NEW: u32 = 0x0091_9723;
    /// CClientExoApp::GetInGameGui (on the client app).
    pub const IN_GAME_GUI: u32 = 0x0073_f750;
    pub const SET_ALLOW_CANCEL: u32 = 0x0075_bb00;
    pub const SET_CALLBACK: u32 = 0x0075_ca30;
    pub const MAIN_BACK: u32 = 0x0090_6110;
    pub const MAIN_SWITCH: u32 = 0x0090_6310;
    pub const MAIN_PORTRAIT: u32 = 0x0090_6570;
    pub const MAIN_NUMBERS: u32 = 0x0090_6910;
    pub const MAIN_CLEAR: u32 = 0x0090_6f40;
    pub const MAIN_NAME_TAKEN: u32 = 0x0091_51b0;
    pub const CUSTOM_STEPS: u32 = 0x0091_45e0;
    pub const QUICK_STEPS: u32 = 0x0091_59e0;
    pub const CUSTOM_FIRST_BACK: u32 = 0x0091_4b90;
    pub const QUICK_FIRST_BACK: u32 = 0x0091_59a0;
    pub const UNDO_ATTRIBUTES: u32 = 0x0091_5290;
    pub const PLAY_STEP: u32 = 0x0091_6500;
    pub const NAME_CTOR: u32 = 0x0091_8b10;
    pub const FEATS_CTOR: u32 = 0x0090_9e00;
    pub const SKILLS_CTOR: u32 = 0x0090_c6a0;
    pub const ABILITIES_CTOR: u32 = 0x0091_0490;
    pub const MAIN_CTOR: u32 = 0x0090_4a80;
    pub const NAME_LINK: u32 = 0x0091_92d0;
    pub const PORTRAIT_SHOW: u32 = 0x0091_8420;
    pub const INDEX_OF: u32 = 0x0041_42e0;
    pub const QUICK_PORTRAIT_BACK: u32 = 0x0091_60d0;
    pub const CUSTOM_PORTRAIT_BACK: u32 = 0x0091_50e0;
    pub const QUICK_PORTRAIT_DONE: u32 = 0x0091_6170;
    pub const CUSTOM_PORTRAIT_DONE: u32 = 0x0091_5160;
    pub const FETCH: u32 = 0x0071_df90;
    pub const SIMPLE_STRING: u32 = 0x0071_dee0;
    pub const LIST_CLEAR: u32 = 0x0041_d290;
    pub const LIST_SET_ITEMS: u32 = 0x0041_fd90;
    pub const LIST_SELECT: u32 = 0x0041_e9a0;
    pub const LINE_HEIGHT: u32 = 0x0041_78b0;
    pub const SET_FORT: u32 = 0x0084_6470;
    pub const SET_WILL: u32 = 0x0084_6520;
    pub const SET_REFLEX: u32 = 0x0084_65d0;
    pub const MODIFIER: u32 = 0x0084_4510;
    pub const GET_CLASS: u32 = 0x0084_4e40;
    pub const CLASS_LEVEL: u32 = 0x0084_4e80;
    pub const ARMOR_CLASS: u32 = 0x0084_4a70;
    pub const CLASSES_STRING: u32 = 0x0084_4ba0;
    pub const SET_STR: u32 = 0x0084_5e50;
    pub const SET_INT: u32 = 0x0084_60e0;
    pub const SET_WIS: u32 = 0x0084_6140;
    pub const SET_CON: u32 = 0x0084_5fd0;
    pub const SET_DEX: u32 = 0x0084_5eb0;
    pub const SET_CHA: u32 = 0x0084_61a0;
    pub const STATS_RESET: u32 = 0x0084_7f10;
    pub const CLASS_AC: u32 = 0x006f_2ed0;
    /// The class selection's Play (on the class selection).
    pub const CLASS_PLAY: u32 = 0x008f_aca0;
    pub const CLIENT_SET_MODEL_VIEW: u32 = 0x0073_fd90;
    pub const CLIENT_CLEAR_MODEL_VIEW: u32 = 0x0073_fdd0;
    pub const CLIENT_RESET_STATE: u32 = 0x0073_f230;
    pub const DESTROY_SERVER: u32 = 0x0040_1c70;
    pub const DRESS: u32 = 0x0076_d200;
    pub const NORMALIZE: u32 = 0x0051_4340;
    pub const PITCH: u32 = 0x0051_5dd0;
    pub const YAW: u32 = 0x0051_5d50;
    pub const YAW_PITCH_ROLL: u32 = 0x0051_5620;
    pub const CLIENT_PREPARE_NEW_GAME: u32 = 0x0074_0ee0;
    pub const SET_UNPAUSEABLE: u32 = 0x007d_0af0;
    pub const APP_INIT_STAGE: u32 = 0x0040_1bc0;
    pub const GLOBALS: u32 = 0x0051_c890;
    pub const SET_GLOBAL_NUMBER: u32 = 0x0065_4cc0;
    pub const CLIENT_OPTIONS: u32 = 0x0072_fb00;
    pub const CHARACTER_FILE: u32 = 0x0076_aed0;
    pub const CLIENT_START_GAME: u32 = 0x0073_f310;
    pub const NET_CONNECT_SESSION: u32 = 0x0070_45b0;
    pub const SEND_TO_PLAYER: u32 = 0x0070_4060;
    pub const SWC_MESSAGE: u32 = 0x0073_f810;
    pub const MESSAGE_SEND_CHARGEN: u32 = 0x0087_a530;
    pub const CLIENT_SET_PLAYER_NAME: u32 = 0x0073_ffc0;
    pub const SET_INPUT_CLASS: u32 = 0x0073_fee0;
    pub const CLIENT_SHOW_LOAD_A: u32 = 0x0074_0540;
    pub const CLIENT_SHOW_LOAD_B: u32 = 0x0074_0560;
    pub const CLIENT_UPDATE_LOAD_BAR: u32 = 0x0074_05a0;
    pub const HIDE_LOAD_SCREEN: u32 = 0x0073_ff20;
    pub const NEXT_HINT: u32 = 0x0074_0dc0;
    pub const SET_HINT: u32 = 0x0074_0980;
    pub const TIME_SEED: u32 = 0x005f_f000;
    pub const INI_CTOR: u32 = 0x0073_6240;
    pub const INI_DTOR: u32 = 0x0073_62c0;
    pub const CACHE_RESOURCE: u32 = 0x0071_6da0;
    pub const ADD_DIRECTORY: u32 = 0x0071_1690;
    pub const REMOVE_DIRECTORY: u32 = 0x0071_1710;
    pub const EXISTS: u32 = 0x0071_1ed0;
    pub const MODULES_ADD_FOLDERS: u32 = 0x0055_64b0;
    pub const MODULES_REMOVE_FOLDERS: u32 = 0x0055_6590;
    pub const CLASS_SELECTION_CTOR: u32 = 0x008f_92b0;
    pub const SOUND_PAUSE_STACK: u32 = 0x0070_bc60;
    pub const CLIENT_SET_NEW_GAME_FLAG: u32 = 0x0074_1360;
    pub const GUI_PREPARE_PANEL: u32 = 0x007d_21e0;
}
use callee as c;

/// The talk table.
pub const TLK: u32 = 0x00a1_b4b0;
/// The colour globals the panels set (static initializers): the light, the dark, the normal green, the grey.
pub const LIGHT: u32 = 0x00a7_fdac;
pub const DARK: u32 = 0x00a7_fde8;
pub const NORMAL: u32 = 0x00a7_fe24;
pub const GREY: u32 = 0x00a7_fd4c;
/// The empty C string the panels make empty CExoStrings from, and " ".
pub const EMPTY_TEXT: u32 = 0x0098_6925;
pub const SPACE_TEXT: u32 = 0x0098_6bfc;
pub const SLOTS: u32 = 0x00a8_0140;
pub const KIND_A: u32 = 0x0099_b19c;
pub const KIND_B: u32 = 0x0099_b19d;
pub const FETCH_GENDER: u32 = 0x0099_c4a2;
/// The 3D menu switch.
pub const MENU_3D: u32 = 0x009f_42b4;
pub const RES_MAN: u32 = 0x00a1_b490;
pub const SOUND: u32 = 0x00a1_b494;

/// The class selection's slots: the first, 0x26c bytes apart; the slot's creature of it.
pub const SLOT0: u32 = 0x70;
pub const SLOT_SIZE: u32 = 0x26c;

pub const RDATA_STRINGS: [(u32, &[u8]); 11] = [
    (EMPTY_TEXT, b""),
    (SPACE_TEXT, b" "),
    (PC_LEVEL_NAME, b"G_PC_LEVEL"),
    (ALIGN_NAME, b"G_PC_Align_Val"),
    (COMPLETE_NAME, b"GBL_GAME_COMPLETE"),
    (TEMP_TEXT, b"temp"),
    (MODULE_TEXT, b"Module"),
    (LOAD_TEXT, b"Load"),
    (FIRST_MODULE, b"001ebo"),
    (EFFECTS_ALIAS, b"HD0:effects"),
    (MODULES_ALIAS, b"MODULES:"),
];

/// The C string at one of RDATA_STRINGS' addresses.
fn cstr(_h: &mut impl WorldHost, at: u32) -> Vec<u8> {
    RDATA_STRINGS.iter().find(|s| s.0 == at).map(|s| s.1.to_vec()).unwrap_or_default()
}

pub const KIND_A_VALUE: u8 = 4;
pub const KIND_B_VALUE: u8 = 5;
pub const CAMERA_DISTANCE_VALUE: f32 = 2.5;
pub const NINETY_VALUE: f64 = 90.0;
pub const HALF_TURN_VALUE: f64 = 180.0;

/// A panel marked for removal, the two read-modify-writes the engine makes.
pub fn mark_removed(h: &mut impl WorldHost, p: u32) {
    let f = h.read(p.wrapping_add(0x48));
    h.write(p.wrapping_add(0x48), f & 0xffff_ff7f);
    let f = h.read(p.wrapping_add(0x48));
    h.write(p.wrapping_add(0x48), (f & 0xffff_fcff) | 0x200);
}

/// The three DWORDs of a colour global copied to `to`.
fn copy_colour(h: &mut impl WorldHost, to: u32, global: u32) {
    for i in 0..3 {
        let v = h.read(global + 4 * i);
        h.write(to.wrapping_add(4 * i), v);
    }
}

/// The pulsing bit (0x40) of a text params' flags set or cleared.
fn pulse(h: &mut impl WorldHost, params: u32, on: bool) {
    let at = params.wrapping_add(0x38);
    let f = h.read(at);
    h.write(at, (f & 0xffff_ffbf) | if on { 0x40 } else { 0 });
}

fn the_client_app(h: &mut impl WorldHost) -> u32 {
    let m = h.read(APP_MANAGER);
    h.read(m.wrapping_add(4))
}

// --- The step panels ---------------------------------------------------------------------------------------------

/// A step panel's members, as the step lists use them.
#[derive(Clone, Copy, Debug)]
pub struct Steps {
    /// The step counter's offset.
    pub step: u32,
    /// The steps.
    pub count: i32,
    /// BTN_BACK.
    pub back: u32,
    /// The colour BTN_BACK's text takes at the first step, and whether its border colour is set too (the
    /// custom panel's; the quick panel leaves it).
    pub back_first: u32,
    pub back_border: bool,
    /// LBL_n (CSWGuiLabelHilight, 0x1c0 apart), LBL_NUMn (labels, 0x148 apart), BTN_STEPNAMEn (buttons, 0x1d0 apart).
    pub hilights: u32,
    pub nums: u32,
    pub buttons: u32,
}

/// The custom panel (CSWGuiCustomPanel, CUSTPNL_p).
pub const CUSTOM: Steps = Steps { step: 0x2120, count: 6, back: 0x1d80, back_first: DARK, back_border: true, hilights: 0x70, nums: 0xaf0, buttons: 0x12a0 };
/// The quick panel (CSWGuiQuickPanel, QUICKPNL_p).
pub const QUICK: Steps = Steps { step: 0x1298, count: 3, back: 0xef8, back_first: GREY, back_border: false, hilights: 0x70, nums: 0x5b0, buttons: 0x988 };

const LABEL_TEXT: u32 = 0xf0;
const BUTTON_TEXT: u32 = 0x178;
const BUTTON_BORDER_COLOUR: u32 = 0x98;

pub fn steps(h: &mut impl WorldHost, this: u32, l: &Steps, step: i32) {
    h.write(this.wrapping_add(l.step), step as u32);
    let back = this.wrapping_add(l.back);
    if step == 0 {
        h.call(VIRTUAL | 0x88, back, &[Arg::Int(0)]);
        h.call(c::SET_COLOR, back.wrapping_add(BUTTON_TEXT), &[Arg::Int(l.back_first)]);
        if l.back_border {
            copy_colour(h, back.wrapping_add(BUTTON_BORDER_COLOUR), GREY);
        }
    } else {
        h.call(VIRTUAL | 0x88, back, &[Arg::Int(1)]);
        h.call(c::SET_COLOR, back.wrapping_add(BUTTON_TEXT), &[Arg::Int(NORMAL)]);
        if l.back_border {
            copy_colour(h, back.wrapping_add(BUTTON_BORDER_COLOUR), DARK);
        }
    }
    for i in 0..l.count {
        let k = i as u32;
        let hilight = this.wrapping_add(l.hilights + k * 0x1c0);
        let num = this.wrapping_add(l.nums + k * 0x148);
        let button = this.wrapping_add(l.buttons + k * 0x1d0);
        let current = h.read(this.wrapping_add(l.step)) as i32;
        if i == current {
            h.call(VIRTUAL | 0x40, hilight, &[Arg::Int(1)]);
            h.call(VIRTUAL | 0x88, num, &[Arg::Int(1)]);
            h.call(VIRTUAL | 0x88, button, &[Arg::Int(1)]);
            h.call(c::SET_COLOR, num.wrapping_add(LABEL_TEXT), &[Arg::Int(LIGHT)]);
            h.call(c::SET_COLOR, button.wrapping_add(BUTTON_TEXT), &[Arg::Int(LIGHT)]);
            copy_colour(h, button.wrapping_add(BUTTON_BORDER_COLOUR), LIGHT);
            pulse(h, num.wrapping_add(LABEL_TEXT), true);
            pulse(h, button.wrapping_add(BUTTON_TEXT), true);
        } else {
            h.call(VIRTUAL | 0x40, hilight, &[Arg::Int(0)]);
            pulse(h, num.wrapping_add(LABEL_TEXT), false);
            pulse(h, button.wrapping_add(BUTTON_TEXT), false);
            let current = h.read(this.wrapping_add(l.step)) as i32;
            let (text, border) = if i < current { (NORMAL, DARK) } else { (DARK, GREY) };
            h.call(c::SET_COLOR, num.wrapping_add(LABEL_TEXT), &[Arg::Int(text)]);
            h.call(c::SET_COLOR, button.wrapping_add(BUTTON_TEXT), &[Arg::Int(text)]);
            copy_colour(h, button.wrapping_add(BUTTON_BORDER_COLOUR), border);
            h.call(VIRTUAL | 0x88, num, &[Arg::Int(0)]);
            h.call(VIRTUAL | 0x88, button, &[Arg::Int(0)]);
        }
    }
    let current = h.read(this.wrapping_add(l.step));
    let active = this.wrapping_add(l.buttons).wrapping_add(current.wrapping_mul(0x1d0));
    h.call(VIRTUAL | 0x08, this, &[Arg::Int(active), Arg::Int(0)]);
}

pub fn first_back(h: &mut impl WorldHost, this: u32, quick: bool) {
    let main = h.read(this.wrapping_add(0x6c));
    if main != 0 {
        h.call(c::MAIN_SWITCH, main, &[Arg::Int(1)]);
        if quick {
            let main = h.read(this.wrapping_add(0x6c));
            h.call(c::MAIN_CLEAR, main, &[]);
        } else {
            h.call(c::UNDO_ATTRIBUTES, this, &[]);
        }
    }
    h.call(if quick { c::QUICK_STEPS } else { c::CUSTOM_STEPS }, this, &[Arg::Int(0)]);
}

pub fn play_button(h: &mut impl WorldHost, this: u32, quick: bool, control: u32) {
    let (step, from) = if quick { (QUICK.step, 2) } else { (CUSTOM.step, 5) };
    if (h.read(this.wrapping_add(step)) as i32) < from {
        return;
    }
    if h.read(control.wrapping_add(0x50)) == 0 {
        return;
    }
    h.call(c::PLAY_STEP, this, &[]);
}

pub fn name_button(h: &mut impl WorldHost, this: u32, quick: bool, control: u32) {
    let (step, from, kind) = if quick { (QUICK.step, 1, 1) } else { (CUSTOM.step, 4, 2) };
    if (h.read(this.wrapping_add(step)) as i32) < from {
        return;
    }
    if h.read(control.wrapping_add(0x50)) == 0 {
        return;
    }
    let block = h.call(c::NEW, 0, &[Arg::Int(0xa0c)]);
    let screen = if block != 0 {
        let manager = h.read(this.wrapping_add(0x1c));
        let creature = h.read(this.wrapping_add(0x68));
        h.call(c::NAME_CTOR, block, &[Arg::Int(manager), Arg::Int(creature)])
    } else {
        0
    };
    h.call(c::NAME_LINK, screen, &[Arg::Int(this), Arg::Int(kind)]);
    let manager = h.read(this.wrapping_add(0x1c));
    h.call(c::ADD_PANEL, manager, &[Arg::Int(screen), Arg::Int(1), Arg::Int(1)]);
}

/// The custom panel's three screen buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// : CSWGuiAbilitiesCharGen (0x4a14 bytes), from step 1.
    Abilities,
    /// : CSWGuiSkillsCharGen (0x4d00 bytes), from step 2.
    Skills,
    /// : CSWGuiFeatsCharGen (0x1c08 bytes), from step 3.
    Feats,
}

impl Screen {
    pub fn address(self) -> u32 {
        match self {
            Screen::Abilities => 0x0091_5010,
            Screen::Skills => 0x0091_4f40,
            Screen::Feats => 0x0091_4e70,
        }
    }
}

pub fn screen_button(h: &mut impl WorldHost, this: u32, which: Screen, control: u32) {
    let (from, size, ctor) = match which {
        Screen::Abilities => (1, 0x4a14, c::ABILITIES_CTOR),
        Screen::Skills => (2, 0x4d00, c::SKILLS_CTOR),
        Screen::Feats => (3, 0x1c08, c::FEATS_CTOR),
    };
    if (h.read(this.wrapping_add(CUSTOM.step)) as i32) < from {
        return;
    }
    if h.read(control.wrapping_add(0x50)) == 0 {
        return;
    }
    let block = h.call(c::NEW, 0, &[Arg::Int(size)]);
    let screen = if block != 0 {
        let creature = h.read(this.wrapping_add(0x68));
        let manager = h.read(this.wrapping_add(0x1c));
        let mut args = vec![Arg::Int(manager), Arg::Int(creature), Arg::Int(0)];
        if which == Screen::Feats {
            args.push(Arg::Int(0));
        }
        h.call(ctor, block, &args)
    } else {
        0
    };
    h.write(screen.wrapping_add(0x6c), this);
    let manager = h.read(this.wrapping_add(0x1c));
    h.call(c::ADD_PANEL, manager, &[Arg::Int(screen), Arg::Int(3), Arg::Int(1)]);
}

pub fn step_done(h: &mut impl WorldHost, this: u32, function: u32) {
    let (main, list, next) = match function {
        0x0091_5160 => (Some(c::MAIN_PORTRAIT), c::CUSTOM_STEPS, 1),
        0x0091_5230 => (Some(c::MAIN_NUMBERS), c::CUSTOM_STEPS, 2),
        0x0091_5250 => (None, c::CUSTOM_STEPS, 3),
        0x0091_5270 => (None, c::CUSTOM_STEPS, 4),
        0x0091_5180 => (Some(c::MAIN_NAME_TAKEN), c::CUSTOM_STEPS, 5),
        0x0091_6170 => (Some(c::MAIN_PORTRAIT), c::QUICK_STEPS, 1),
        0x0091_6190 => (Some(c::MAIN_NAME_TAKEN), c::QUICK_STEPS, 2),
        _ => return,
    };
    if let Some(f) = main {
        let m = h.read(this.wrapping_add(0x6c));
        h.call(f, m, &[]);
    }
    h.call(list, this, &[Arg::Int(next)]);
}

/// The step-done handlers [`step_done`] takes.
pub const STEP_DONE: [u32; 7] = [0x0091_5160, 0x0091_5230, 0x0091_5250, 0x0091_5270, 0x0091_5180, 0x0091_6170, 0x0091_6190];

/// : with a main panel, its numbers emptied; the stats' set to 30 (the attribute
/// points).
pub fn undo_attributes(h: &mut impl WorldHost, this: u32) {
    let main = h.read(this.wrapping_add(0x6c));
    if main != 0 {
        h.call(c::MAIN_CLEAR, main, &[]);
    }
    let creature = h.read(this.wrapping_add(0x68));
    let stats = h.read(creature.wrapping_add(0x310));
    h.write_byte(stats.wrapping_add(0xb4), 0x1e);
}

pub fn cancel(h: &mut impl WorldHost, this: u32, quick: bool) {
    let (step, answered, first) = if quick { (QUICK.step, 0x0091_65b0, c::QUICK_FIRST_BACK) } else { (CUSTOM.step, 0x0091_5380, c::CUSTOM_FIRST_BACK) };
    if h.read(this.wrapping_add(step)) == 0 {
        h.call(first, this, &[]);
        return;
    }
    let app = the_client_app(h);
    let gui = h.call(c::IN_GAME_GUI, app, &[]);
    let mb = h.read(gui.wrapping_add(0xa0));
    h.call(c::SET_ALLOW_CANCEL, mb, &[Arg::Int(1)]);
    h.call(VIRTUAL | 0x70, mb, &[Arg::Int(0x1ad27)]);
    h.call(c::SET_CALLBACK, mb, &[Arg::Int(this), Arg::Int(answered), Arg::Int(0)]);
    let manager = h.read(this.wrapping_add(0x1c));
    h.call(c::ADD_PANEL, manager, &[Arg::Int(mb), Arg::Int(1), Arg::Int(1)]);
}

pub fn cancel_answered(h: &mut impl WorldHost, this: u32, quick: bool) {
    let app = the_client_app(h);
    let gui = h.call(c::IN_GAME_GUI, app, &[]);
    let mb = h.read(gui.wrapping_add(0xa0));
    if h.read(mb.wrapping_add(0x68)) & 1 != 0 {
        h.call(if quick { c::QUICK_FIRST_BACK } else { c::CUSTOM_FIRST_BACK }, this, &[]);
    }
}

// --- The quick or custom panel -------------------------------------------------------------------------------------

pub fn qorc_choose(h: &mut impl WorldHost, this: u32, quick: bool, control: u32) {
    if h.read(control.wrapping_add(0x50)) == 0 {
        return;
    }
    let main = h.read(this.wrapping_add(0x6c));
    if main == 0 {
        return;
    }
    h.call(c::MAIN_SWITCH, main, &[Arg::Int(if quick { 2 } else { 3 })]);
}

pub fn qorc_describe(h: &mut impl WorldHost, this: u32, strref: u32) {
    let gender = h.read_byte(FETCH_GENDER);
    let tlk = h.read(TLK);
    let (_, text) = h.call_string(c::FETCH, tlk, &[Arg::Int(strref), Arg::Local, Arg::Int(u32::from(gender))]);
    h.call(c::SET_TEXT, this.wrapping_add(0x500), &[Arg::Text(text.clone())]);
    let list = this.wrapping_add(0x6a0);
    h.call(c::LIST_CLEAR, list, &[]);
    let mut extent = [0u32; 4];
    for (i, e) in extent.iter_mut().enumerate() {
        *e = h.read(this.wrapping_add(0x414 + 4 * i as u32));
    }
    extent[3] = if !text.is_empty() { h.call(VIRTUAL | 0x08, this.wrapping_add(0x4e8), &[]) } else { h.call(c::LINE_HEIGHT, this.wrapping_add(0x4e8), &[]) };
    let label = this.wrapping_add(0x410);
    h.call(VIRTUAL | 0x04, label, &[Arg::Floats(extent.to_vec())]);
    h.call(c::LIST_SET_ITEMS, list, &[Arg::Floats(vec![label]), Arg::Int(1), Arg::Int(0), Arg::Int(0), Arg::Int(0)]);
    h.call(c::LIST_SELECT, list, &[Arg::Int(label), Arg::Int(0)]);
    let shown = u32::from(h.read_byte(list.wrapping_add(0x2d0)));
    let first = h.read(list.wrapping_add(0x2c4));
    let scrolls = (h.read(list.wrapping_add(0x2a8)) as i32) < (shown.wrapping_add(first) as i32)
        && (h.read(list.wrapping_add(0x2b0)) as i32) > 0
        && (h.read(list.wrapping_add(0x2cc)) >> 8) & 1 == 0;
    let at = this.wrapping_add(0x558 + 0x48);
    let f = h.read(at);
    h.write(at, (f & 0xffff_fffd) | (u32::from(scrolls) << 1));
}

// --- The portrait screen -------------------------------------------------------------------------------------------

pub fn portrait_back(h: &mut impl WorldHost, this: u32) {
    if h.read(this.wrapping_add(0x6c)) == 0 {
        return;
    }
    let entry = h.read(this.wrapping_add(0x1cf0));
    let at = h.call(c::INDEX_OF, this.wrapping_add(0x1cc4), &[Arg::Int(entry)]);
    h.write(this.wrapping_add(0x1cec), at);
    h.call(c::PORTRAIT_SHOW, this, &[]);
    let manager = h.read(this.wrapping_add(0x1c));
    h.call(c::POP_MODAL, manager, &[]);
    mark_removed(h, this);
    portrait_tail(h, this, c::QUICK_PORTRAIT_BACK, c::CUSTOM_PORTRAIT_BACK);
}

fn portrait_tail(h: &mut impl WorldHost, this: u32, quick: u32, custom: u32) {
    match h.read_byte(this.wrapping_add(0x1cf4)) {
        1 => {
            let p = h.read(this.wrapping_add(0x6c));
            h.call(quick, p, &[]);
        }
        2 => {
            let p = h.read(this.wrapping_add(0x6c));
            h.call(custom, p, &[]);
        }
        _ => {}
    }
}

/// (`by` -1: the left arrow, wrapping to the last below 0) and (+1: the right arrow
/// wrapping to 0 from the count up), then the portrait shown.
pub fn portrait_step(h: &mut impl WorldHost, this: u32, by: i32) {
    let at = this.wrapping_add(0x1cec);
    let v = h.read(at).wrapping_add(by as u32);
    h.write(at, v);
    if by < 0 {
        if (h.read(at) as i32) < 0 {
            let n = h.read(this.wrapping_add(0x1cc8));
            h.write(at, n.wrapping_sub(1));
        }
    } else {
        let n = h.read(this.wrapping_add(0x1cc8)) as i32;
        if (h.read(at) as i32) >= n {
            h.write(at, 0);
        }
    }
    h.call(c::PORTRAIT_SHOW, this, &[]);
}

pub fn portrait_accept(h: &mut impl WorldHost, this: u32) {
    let empty = cstr(h, EMPTY_TEXT);
    let mut resref = [0u8; 16];
    for (o, b) in resref.iter_mut().zip(empty) {
        *o = b;
    }
    let creature = h.read(this.wrapping_add(0x68));
    h.call(VIRTUAL | 0xec, creature, &[Arg::ResRef(resref)]);
    let place = h.read(this.wrapping_add(0x1cec));
    let ids = h.read(this.wrapping_add(0x1cc4));
    let id = h.read_word(ids.wrapping_add(place.wrapping_mul(4)));
    let creature = h.read(this.wrapping_add(0x68));
    h.call(VIRTUAL | 0xf4, creature, &[Arg::Int(u32::from(id))]);
    let place = h.read(this.wrapping_add(0x1cec));
    let appearances = h.read(this.wrapping_add(0x1cd0));
    let at = appearances.wrapping_add(place.wrapping_mul(4));
    let creature = h.read(this.wrapping_add(0x68));
    let stats = h.read(creature.wrapping_add(0x310));
    let appearance = h.read_word(at);
    h.write_word(stats.wrapping_add(0x94), appearance);
    let manager = h.read(this.wrapping_add(0x1c));
    h.call(c::POP_MODAL, manager, &[]);
    mark_removed(h, this);
    portrait_tail(h, this, c::QUICK_PORTRAIT_DONE, c::CUSTOM_PORTRAIT_DONE);
}

// --- The main panel (CSWGuiMainCharGen) ----------------------------------------------------------------------------

pub fn main_back(h: &mut impl WorldHost, this: u32) {
    let manager = h.read(this.wrapping_add(0x1c));
    h.call(c::POP_MODAL, manager, &[]);
    for off in [0x78, 0x70, 0x74] {
        let p = h.read(this.wrapping_add(off));
        let manager = h.read(this.wrapping_add(0x1c));
        if h.call(c::HAS_PANEL, manager, &[Arg::Int(p)]) != 0 {
            let p = h.read(this.wrapping_add(off));
            mark_removed(h, p);
        } else {
            let p = h.read(this.wrapping_add(off));
            if p != 0 {
                h.call(VIRTUAL, p, &[Arg::Int(1)]);
            }
            h.write(this.wrapping_add(off), 0);
        }
    }
    let manager = h.read(this.wrapping_add(0x1c));
    h.call(c::POP_MODAL, manager, &[]);
    mark_removed(h, this);
}

pub fn main_switch(h: &mut impl WorldHost, this: u32, which: u32) {
    let mode = this.wrapping_add(0x2b58);
    if which == h.read(mode) {
        return;
    }
    let manager = h.read(this.wrapping_add(0x1c));
    h.call(c::POP_MODAL, manager, &[]);
    let panel_of = |k: u32| match k {
        1 => Some(0x70),
        2 => Some(0x74),
        3 => Some(0x78),
        _ => None,
    };
    let shown = h.read(mode);
    match panel_of(shown) {
        Some(off) => {
            let p = h.read(this.wrapping_add(off));
            let manager = h.read(this.wrapping_add(0x1c));
            h.call(c::REMOVE_PANEL, manager, &[Arg::Int(p)]);
        }
        None => h.write(mode, 4),
    }
    if h.read(mode) == 4 {
        return;
    }
    match panel_of(which) {
        Some(off) => {
            let p = h.read(this.wrapping_add(off));
            let manager = h.read(this.wrapping_add(0x1c));
            h.call(c::ADD_PANEL, manager, &[Arg::Int(p), Arg::Int(1), Arg::Int(1)]);
        }
        None => h.write(mode, 4),
    }
    if h.read(mode) == 4 {
        return;
    }
    h.write(mode, which);
}

/// CExoString::Find(c, 0) over `text`: the first `c`'s place, -1 without one (an empty or null text too).
pub fn exo_find(text: &[u8], c: u8) -> i32 {
    text.iter().position(|&b| b == c).map_or(-1, |i| i as i32)
}

/// CExoString::Left(n): the first `n` characters (all of a shorter text), "" for a negative `n`.
pub fn exo_left(text: &[u8], n: i32) -> Vec<u8> {
    if n < 0 || text.is_empty() {
        return Vec::new();
    }
    text[..(n as usize).min(text.len())].to_vec()
}

/// (on the main panel): = the stats' GetClassesString(' '), then its own Left of its Find('(').
pub fn main_class_text(h: &mut impl WorldHost, this: u32) {
    let creature = h.read(this.wrapping_add(0x68));
    let stats = h.read(creature.wrapping_add(0x310));
    let (_, text) = h.call_string(c::CLASSES_STRING, stats, &[Arg::Local, Arg::Int(0x20)]);
    let field = this.wrapping_add(0x2b5c);
    h.set_text(field, &text);
    let text = h.text(field);
    let left = exo_left(&text, exo_find(&text, b'('));
    h.set_text(field, &left);
}

pub const CAMERA_DISTANCE: u32 = 0x0099_1554;
pub const NINETY: u32 = 0x0098_bd90;
pub const HALF_TURN: u32 = 0x0098_c258;

pub fn main_portrait(h: &mut impl WorldHost, this: u32) {
    let creature = h.read(this.wrapping_add(0x68));
    let (_, portrait) = h.call_resref(VIRTUAL | 0x148, creature, &[Arg::Local, Arg::Int(0)]);
    h.call(c::SET_FILL, this.wrapping_add(0x1a90), &[Arg::ResRef(portrait), Arg::Int(0)]);
    let empty = cstr(h, EMPTY_TEXT);
    h.call(c::SET_TEXT, this.wrapping_add(0x1b0c), &[Arg::Text(empty)]);
    let camera = h.read(this.wrapping_add(0x2b3c));
    let creature = h.read(this.wrapping_add(0x68));
    let look = h.read(creature.wrapping_add(0x224));
    let mut record: Vec<u32> = (0..15).map(|i| h.read(look.wrapping_add(4 * i))).collect();
    let creature = h.read(this.wrapping_add(0x68));
    let stats = h.read(creature.wrapping_add(0x310));
    let word = u32::from(h.read_word(stats.wrapping_add(0x94)));
    record[6] = (record[6] & 0xffff_0000) | word;
    if h.read(MENU_3D) != 0 {
        let creature = h.read(this.wrapping_add(0x68));
        h.call(c::DRESS, creature, &[Arg::Floats(record), Arg::Int(3), Arg::Int(1), Arg::Int(0)]);
        let scene = h.read(this.wrapping_add(0x2b38));
        let creature = h.read(this.wrapping_add(0x68));
        h.call(VIRTUAL | 0x94, creature, &[Arg::Int(scene)]);
        let creature = h.read(this.wrapping_add(0x68));
        h.call(VIRTUAL | 0x8c, creature, &[Arg::Floats(vec![0, 0, 0])]);
        let part = h.call(VIRTUAL | 0x80, camera, &[Arg::Int(0x3ea)]);
        if part != 0 {
            h.write(part.wrapping_add(0x48), 1);
            let creature = h.read(this.wrapping_add(0x68));
            let height = h.call_float(VIRTUAL | 0xd8, creature, &[]);
            h.write(part.wrapping_add(0x3c), 0);
            h.write(part.wrapping_add(0x40), 0);
            h.write(part.wrapping_add(0x44), height.to_bits());
        }
    }
    let creature = h.read(this.wrapping_add(0x68));
    let height = h.call_float(VIRTUAL | 0xd8, creature, &[]);
    let distance = CAMERA_DISTANCE_VALUE;
    let v = [distance, 0.0f32, height];
    h.call(VIRTUAL | 0x18, camera, &[Arg::Local, Arg::float(v[0]), Arg::float(v[1]), Arg::float(v[2])]);
    // v - (0, 0, 1), each part stored as a float.
    let v = [v[0] - 0.0, v[1] - 0.0, v[2] - 1.0];
    let mut bits = v.map(f32::to_bits);
    h.call_floats(c::NORMALIZE, 0, &[Arg::Floats(bits.to_vec())], &mut bits);
    let pitch = h.call_float(c::PITCH, 0, &[Arg::Floats(bits.to_vec()), Arg::float(0.0)]);
    let ninety = NINETY_VALUE;
    let pitch_arg = (ninety - f64::from(pitch)) as f32;
    let yaw = h.call_float(c::YAW, 0, &[Arg::Floats(bits.to_vec()), Arg::float(pitch_arg)]);
    let half = HALF_TURN_VALUE;
    let yaw_arg = (f64::from(yaw) + half) as f32;
    let mut q = [0u32; 4];
    h.call_floats(c::YAW_PITCH_ROLL, 0, &[Arg::Local, Arg::float(yaw_arg), Arg::float(pitch_arg), Arg::float(0.0)], &mut q);
    h.call(VIRTUAL | 0x1c, camera, &[Arg::Local, Arg::Int(q[0]), Arg::Int(q[1]), Arg::Int(q[2]), Arg::Int(q[3])]);
}

pub fn main_name(h: &mut impl WorldHost, this: u32, name: &[u8]) {
    let field = this.wrapping_add(0x2b64);
    h.set_text(field, name);
    let text = h.text(field);
    h.call(c::SET_TEXT, this.wrapping_add(0x2b4), &[Arg::Text(text)]);
    let class = h.text(this.wrapping_add(0x2b5c));
    h.call(c::SET_TEXT, this.wrapping_add(0x3fc), &[Arg::Text(class)]);
}

pub const MAIN_ABILITIES: [(u32, u32); 6] = [(0x135c, 0x3f), (0xcf4, 0x3a), (0x10cc, 0x3d), (0x1214, 0x3e), (0xf84, 0x3c), (0xe3c, 0x3b)];
/// The other numbers' text params: the defense (LBL_DEF), the fortitude, the will, the vitality (LBL_VIT), the reflex.
pub const MAIN_DEFENSE: u32 = 0x15ec;
pub const MAIN_FORT: u32 = 0x19c4;
pub const MAIN_WILL: u32 = 0x187c;
pub const MAIN_VITALITY: u32 = 0x14a4;
pub const MAIN_REFLEX: u32 = 0x1734;

fn stats_of(h: &mut impl WorldHost, this: u32) -> u32 {
    let creature = h.read(this.wrapping_add(0x68));
    h.read(creature.wrapping_add(0x310))
}

pub fn main_numbers(h: &mut impl WorldHost, this: u32) {
    for f in [c::SET_FORT, c::SET_WILL, c::SET_REFLEX] {
        let stats = stats_of(h, this);
        h.call(f, stats, &[]);
    }
    for (params, field) in MAIN_ABILITIES {
        let stats = stats_of(h, this);
        let v = h.read_byte(stats.wrapping_add(field));
        h.call(c::SET_TEXT, this.wrapping_add(params), &[Arg::Text(v.to_string().into_bytes())]);
    }
    let stats = stats_of(h, this);
    let dex = h.read_byte(stats.wrapping_add(0x35));
    let bonus = h.read_byte(stats.wrapping_add(0x40)) as i8 as i32;
    let m = h.call(c::MODIFIER, stats, &[Arg::Int(u32::from(dex))]) as u8 as i8 as i32;
    let mut defense = (m + bonus) as i8 as i32 + 10;
    let mut row = 0u32;
    let mut i = 0u32;
    loop {
        let stats = stats_of(h, this);
        if i as i32 >= i32::from(h.read_byte(stats.wrapping_add(0x32))) {
            break;
        }
        let class = h.call(c::GET_CLASS, stats, &[Arg::Int(i & 0xff)]) as u8;
        let rules = h.read(RULES);
        row = u32::from(class).wrapping_mul(0x238).wrapping_add(h.read(rules.wrapping_add(0x124)));
        let stats = stats_of(h, this);
        let level = h.call(c::CLASS_LEVEL, stats, &[Arg::Int(i & 0xff)]) as u8;
        let ac = h.call(c::CLASS_AC, row, &[Arg::Int(u32::from(level))]) as u8 as i8 as i32;
        defense = defense.wrapping_add(ac);
        i += 1;
    }
    let stats = stats_of(h, this);
    h.write_word(stats.wrapping_add(0x50), defense as u16);
    let hit_die = i32::from(h.read_byte(row.wrapping_add(0x54)));
    let stats = stats_of(h, this);
    let hp = h.read_word(stats.wrapping_add(0x48)) as i16 as i32;
    let stats = stats_of(h, this);
    let con = h.read_byte(stats.wrapping_add(0x36));
    let m = h.call(c::MODIFIER, stats, &[Arg::Int(u32::from(con))]) as u8 as i8 as i32;
    let vitality = hit_die.wrapping_add(hp).wrapping_add(m);
    let stats = stats_of(h, this);
    let ac = h.call(c::ARMOR_CLASS, stats, &[Arg::Int(0)]) as u16 as i16 as i32;
    let text = |v: i32| Arg::Text(v.to_string().into_bytes());
    h.call(c::SET_TEXT, this.wrapping_add(MAIN_DEFENSE), &[text(ac)]);
    for (params, field) in [(MAIN_FORT, 0x5c), (MAIN_WILL, 0x5e)] {
        let stats = stats_of(h, this);
        let v = h.read_byte(stats.wrapping_add(field)) as i8 as i32;
        h.call(c::SET_TEXT, this.wrapping_add(params), &[text(v)]);
    }
    h.call(c::SET_TEXT, this.wrapping_add(MAIN_VITALITY), &[text(vitality)]);
    let stats = stats_of(h, this);
    let v = h.read_byte(stats.wrapping_add(0x5d)) as i8 as i32;
    h.call(c::SET_TEXT, this.wrapping_add(MAIN_REFLEX), &[text(v)]);
}

/// (on the main panel): the six ability labels emptied; the scores back to 8 through the setters (STR
/// INT, WIS, CON, DEX with 1, CHA); the three saves; the defense, fortitude, will, vitality and reflex labels emptied
/// the stats' reset.
pub fn main_clear(h: &mut impl WorldHost, this: u32) {
    let empty = cstr(h, EMPTY_TEXT);
    for (params, _) in MAIN_ABILITIES {
        h.call(c::SET_TEXT, this.wrapping_add(params), &[Arg::Text(empty.clone())]);
    }
    for (f, args) in [(c::SET_STR, vec![8]), (c::SET_INT, vec![8]), (c::SET_WIS, vec![8]), (c::SET_CON, vec![8]), (c::SET_DEX, vec![8, 1]), (c::SET_CHA, vec![8])] {
        let stats = stats_of(h, this);
        let args: Vec<Arg> = args.into_iter().map(Arg::Int).collect();
        h.call(f, stats, &args);
    }
    for f in [c::SET_FORT, c::SET_WILL, c::SET_REFLEX] {
        let stats = stats_of(h, this);
        h.call(f, stats, &[]);
    }
    for params in [MAIN_DEFENSE, MAIN_FORT, MAIN_WILL, MAIN_VITALITY, MAIN_REFLEX] {
        h.call(c::SET_TEXT, this.wrapping_add(params), &[Arg::Text(empty.clone())]);
    }
    let stats = stats_of(h, this);
    h.call(c::STATS_RESET, stats, &[]);
}

pub fn main_play(h: &mut impl WorldHost, this: u32) {
    h.call(c::MAIN_BACK, this, &[]);
    let class_selection = h.read(this.wrapping_add(0x6c));
    h.call(c::CLASS_PLAY, class_selection, &[]);
}

// --- The class selection (CSWGuiClassSelection) --------------------------------------------------------------------

/// The slot the control is (0 to 5), or 6 when it is none of them.
fn slot_of(this: u32, control: u32) -> u32 {
    (0..6).find(|&i| control == this.wrapping_add(SLOT0 + i * SLOT_SIZE)).unwrap_or(6)
}

pub fn class_back(h: &mut impl WorldHost, this: u32) {
    mark_removed(h, this);
    let app = the_client_app(h);
    h.call(c::CLIENT_SET_MODEL_VIEW, app, &[]);
    let app = the_client_app(h);
    h.call(c::CLIENT_CLEAR_MODEL_VIEW, app, &[Arg::Int(1)]);
    let app = the_client_app(h);
    h.call(c::CLIENT_RESET_STATE, app, &[Arg::Int(0)]);
    let manager = h.read(APP_MANAGER);
    h.call(c::DESTROY_SERVER, manager, &[]);
}

pub fn class_chosen(h: &mut impl WorldHost, this: u32, control: u32) {
    if h.read(control.wrapping_add(0x50)) == 0 {
        return;
    }
    if h.read(control.wrapping_add(0x4c)) == 0x2d {
        let sound = h.read_byte(control.wrapping_add(0x58));
        let manager = h.read(this.wrapping_add(0x1c));
        h.call(c::PLAY_GUI_SOUND, manager, &[Arg::Int(u32::from(sound))]);
    }
    let i = slot_of(this, control);
    let creature = h.read(this.wrapping_add(0x2d4 + i * SLOT_SIZE));
    h.write(this.wrapping_add(0x6c), creature);
    let block = h.call(c::NEW, 0, &[Arg::Int(0x2b6c)]);
    let main = if block != 0 {
        let creature = h.read(this.wrapping_add(0x6c));
        let manager = h.read(this.wrapping_add(0x1c));
        h.call(c::MAIN_CTOR, block, &[Arg::Int(manager), Arg::Int(creature), Arg::Int(this)])
    } else {
        0
    };
    let manager = h.read(this.wrapping_add(0x1c));
    h.call(c::ADD_PANEL, manager, &[Arg::Int(main), Arg::Int(3), Arg::Int(1)]);
}

pub fn class_highlight(h: &mut impl WorldHost, this: u32, control: u32) {
    if h.read(control.wrapping_add(0x50)) == 0 {
        return;
    }
    let i = slot_of(this, control);
    let gender = h.read_byte(SLOTS + 1 + i * 8);
    let tlk = h.read(TLK);
    let (_, mut text) = h.call_string(c::SIMPLE_STRING, tlk, &[Arg::Local, Arg::Int(if gender == 0 { 0x286 } else { 0x287 })]);
    let kind = h.read_byte(SLOTS + i * 8);
    let strref = if kind == KIND_A_VALUE {
        0x162
    } else if kind == KIND_B_VALUE {
        0x163
    } else {
        0x161
    };
    let space = cstr(h, SPACE_TEXT);
    let tlk = h.read(TLK);
    let (_, class) = h.call_string(c::SIMPLE_STRING, tlk, &[Arg::Local, Arg::Int(strref)]);
    text.extend_from_slice(&space);
    text.extend_from_slice(&class);
    let description = h.read(SLOTS + 4 + i * 8);
    h.call(c::SET_STRREF, this.wrapping_add(0x1278), &[Arg::Int(description)]);
    h.call(c::SET_TEXT, this.wrapping_add(0x13c0), &[Arg::Text(text)]);
}

pub const PC_LEVEL_NAME: u32 = 0x0099_58d4;
pub const ALIGN_NAME: u32 = 0x0099_5178;
pub const COMPLETE_NAME: u32 = 0x0099_d6ac;
pub const TEMP_TEXT: u32 = 0x0099_f034;
pub const MODULE_TEXT: u32 = 0x0099_2da0;
pub const LOAD_TEXT: u32 = 0x0099_3cdc;
pub const PLAYER: u32 = 0x0099_b6c0;
pub const SEND_FLAG: u32 = 0x0099_b6d8;

/// CExoString::Format("%c%s.%s %s", 's', "Module", "Load", the module's text) as the CRT's sprintf makes it (a null
/// text "(null)").
pub fn load_command(module_text: Option<&[u8]>, module: &[u8], load: &[u8]) -> Vec<u8> {
    let mut out = vec![b's'];
    out.extend_from_slice(module);
    out.push(b'.');
    out.extend_from_slice(load);
    out.push(b' ');
    out.extend_from_slice(module_text.unwrap_or(b"(null)"));
    out
}

pub fn class_play(h: &mut impl WorldHost, this: u32) {
    let app = the_client_app(h);
    h.call(c::CLIENT_PREPARE_NEW_GAME, app, &[]);
    let app = the_client_app(h);
    let gui = h.call(c::IN_GAME_GUI, app, &[]);
    h.call(c::SET_UNPAUSEABLE, gui, &[Arg::Int(1)]);
    let client = the_client_app(h);
    for off in [0x5c, 0x5e, 0x5d] {
        let creature = h.read(this.wrapping_add(0x6c));
        let stats = h.read(creature.wrapping_add(0x310));
        let b = h.read_byte(stats.wrapping_add(off));
        let creature = h.read(this.wrapping_add(0x6c));
        let stats = h.read(creature.wrapping_add(0x310));
        h.write_byte(stats.wrapping_add(off), b);
    }
    let creature = h.read(this.wrapping_add(0x6c));
    let stats = h.read(creature.wrapping_add(0x310));
    h.write_word(stats.wrapping_add(0x128), 0);
    let manager = h.read(APP_MANAGER);
    h.call(c::APP_INIT_STAGE, manager, &[Arg::Int(0)]);
    for name in [PC_LEVEL_NAME, ALIGN_NAME, COMPLETE_NAME] {
        let text = cstr(h, name);
        let value = match name {
            PC_LEVEL_NAME => 1,
            ALIGN_NAME => 0x32,
            _ => {
                let m = h.read(APP_MANAGER);
                let app = h.read(m.wrapping_add(4));
                let options = h.call(c::CLIENT_OPTIONS, app, &[]);
                u32::from(h.read_byte(options.wrapping_add(0x15)))
            }
        };
        let m = h.read(APP_MANAGER);
        let server = h.read(m.wrapping_add(8));
        let globals = h.call(c::GLOBALS, server, &[]);
        h.call(c::SET_GLOBAL_NUMBER, globals, &[Arg::Text(text), Arg::Int(value)]);
    }
    let creature = h.read(this.wrapping_add(0x6c));
    h.call(c::CHARACTER_FILE, creature, &[]);
    let empty = cstr(h, EMPTY_TEXT);
    let (_, name) = h.call_string(c::CLIENT_START_GAME, client, &[Arg::Local]);
    let flag = u32::from(h.read_byte(SEND_FLAG));
    let net = h.call(VIRTUAL | 0x10, client, &[]);
    h.call(c::NET_CONNECT_SESSION, net, &[Arg::Int(0), Arg::Text(name), Arg::Text(empty), Arg::Int(10), Arg::Int(flag)]);
    let message = h.call(c::SWC_MESSAGE, client, &[]);
    h.call(c::MESSAGE_SEND_CHARGEN, message, &[]);
    let module_ptr = h.read(this.wrapping_add(0x15e8));
    let module = h.text(this.wrapping_add(0x15e8));
    let (m, l) = (cstr(h, MODULE_TEXT), cstr(h, LOAD_TEXT));
    let command = load_command((module_ptr != 0).then_some(&module[..]), &m, &l);
    let length = command.len() as u32;
    let player = h.read(PLAYER);
    let net = h.call(VIRTUAL | 0x10, client, &[]);
    h.call(c::SEND_TO_PLAYER, net, &[Arg::Int(player), Arg::Text(command), Arg::Int(length), Arg::Int(0)]);
    let temp = cstr(h, TEMP_TEXT);
    h.call(c::CLIENT_SET_PLAYER_NAME, client, &[Arg::Text(temp)]);
    mark_removed(h, this);
    h.call(c::SET_INPUT_CLASS, client, &[Arg::Int(0), Arg::Int(1)]);
    h.call(c::CLIENT_SET_MODEL_VIEW, client, &[]);
    let module = h.text(this.wrapping_add(0x15e8));
    h.call(c::CLIENT_SHOW_LOAD_A, client, &[Arg::Text(module.clone())]);
    let (_, screen) = h.call_string(c::CLIENT_SHOW_LOAD_B, client, &[Arg::Local, Arg::Text(module.clone())]);
    h.call(c::CLIENT_UPDATE_LOAD_BAR, client, &[Arg::Text(screen)]);
    h.call(c::HIDE_LOAD_SCREEN, client, &[Arg::Int(1), Arg::Int(1), Arg::Int(0)]);
    let hint = h.call(c::NEXT_HINT, client, &[Arg::Text(module), Arg::Int(0)]);
    h.call(c::SET_HINT, client, &[Arg::Int(hint)]);
}

pub const FIRST_MODULE: u32 = 0x009a_5ab0;
pub const EFFECTS_ALIAS: u32 = 0x009a_5aa4;
pub const MODULES_ALIAS: u32 = 0x0099_3e50;
pub const NEW_GAME_SOUND: u32 = 0x0099_c2a8;

/// CResRef(const CExoString &): the first 16 characters lowercased, the rest zeros.
pub fn resref_of(text: &[u8]) -> [u8; 16] {
    let mut r = [0u8; 16];
    for (o, b) in r.iter_mut().zip(text) {
        *o = b.to_ascii_lowercase();
    }
    r
}

pub fn new_game(h: &mut impl WorldHost, this: u32, control: u32) {
    if (h.read(this.wrapping_add(0x48)) >> 8) & 3 == 2 || h.read(this.wrapping_add(0x1c98)) == 0 {
        return;
    }
    if h.read(control.wrapping_add(0x50)) != 0 {
        h.call(c::TIME_SEED, 0, &[]);
        let manager = h.read(APP_MANAGER);
        h.call(c::APP_INIT_STAGE, manager, &[Arg::Int(0)]);
        h.call(c::INI_CTOR, 0, &[]);
        let mut module = cstr(h, FIRST_MODULE);
        let alias = cstr(h, EFFECTS_ALIAS);
        let res = h.read(RES_MAN);
        h.call_string(c::CACHE_RESOURCE, res, &[Arg::Local, Arg::Text(alias), Arg::Int(0x270d)]);
        let modules = cstr(h, MODULES_ALIAS);
        let res = h.read(RES_MAN);
        h.call(c::ADD_DIRECTORY, res, &[Arg::Text(modules.clone())]);
        h.call(c::MODULES_ADD_FOLDERS, 0, &[]);
        let res = h.read(RES_MAN);
        if h.call(c::EXISTS, res, &[Arg::ResRef(resref_of(&module)), Arg::Int(0x7db), Arg::Int(0)]) == 0 {
            let res = h.read(RES_MAN);
            if h.call(c::EXISTS, res, &[Arg::ResRef(resref_of(&module)), Arg::Int(0xbba), Arg::Int(0)]) == 0 {
                module = cstr(h, FIRST_MODULE);
            }
        }
        let res = h.read(RES_MAN);
        h.call(c::REMOVE_DIRECTORY, res, &[Arg::Text(modules)]);
        h.call(c::MODULES_REMOVE_FOLDERS, 0, &[]);
        let block = h.call(c::NEW, 0, &[Arg::Int(0x15f0)]);
        let selection = if block != 0 {
            let manager = h.read(this.wrapping_add(0x1c));
            h.call(c::CLASS_SELECTION_CTOR, block, &[Arg::Int(manager), Arg::Text(module)])
        } else {
            0
        };
        let manager = h.read(this.wrapping_add(0x1c));
        h.call(c::ADD_PANEL, manager, &[Arg::Int(selection), Arg::Int(2), Arg::Int(1)]);
        let sound = h.read(NEW_GAME_SOUND);
        let device = h.read(SOUND);
        h.call(c::SOUND_PAUSE_STACK, device, &[Arg::Int(sound), Arg::Int(0)]);
        mark_removed(h, this);
        let app = the_client_app(h);
        h.call(c::CLIENT_SET_NEW_GAME_FLAG, app, &[]);
        h.call(c::INI_DTOR, 0, &[]);
    }
    let app = the_client_app(h);
    if h.call(c::IN_GAME_GUI, app, &[]) != 0 {
        let app = the_client_app(h);
        let gui = h.call(c::IN_GAME_GUI, app, &[]);
        h.call(c::GUI_PREPARE_PANEL, gui, &[]);
    }
}

// --- The constructors ----------------------------------------------------------------------------------------------

pub mod ctor {
    pub const PANEL: u32 = 0x0040_e5a0;
    pub const LABEL: u32 = 0x0041_9740;
    pub const LABEL_DTOR: u32 = 0x0074_ac30;
    pub const BUTTON: u32 = 0x0041_a510;
    pub const BUTTON_DTOR: u32 = 0x0041_a3d0;
    pub const LISTBOX: u32 = 0x0041_ce90;
    pub const CONTROL: u32 = 0x0041_8990;
    pub const LABEL_HILIGHT: u32 = 0x0075_8960;
    pub const LABEL_HILIGHT_DTOR: u32 = 0x0042_0450;
    pub const VECTOR_CTOR: u32 = 0x0091_d67e;
    pub const START_LOAD: u32 = 0x0040_ee40;
    pub const LOAD: u32 = 0x0040_f620;
    pub const STOP_LOAD: u32 = 0x0040_f5a0;
    pub const ADD_EVENT: u32 = 0x0041_8af0;
    pub const SET_ACTIVE: u32 = 0x0040_ec00;
    pub const SET_PULSING: u32 = 0x0041_49f0;
    pub const GLYPH: u32 = 0x0076_0ea0;
    pub const GUI_MANAGER: u32 = 0x0073_fea0;
    pub const SCENE_OBJECT: u32 = 0x0041_7f40;
    /// The 3D view slot's constructor, the vector constructor iterator's on the class
    /// selection.
    pub const SLOT: u32 = 0x008f_a1f0;
    pub const SLOT_DTOR: u32 = 0x008f_a270;
}

/// The vtables the constructors store: the quick or custom panel's, the quick panel's, the custom panel's, the 3D view
/// slot's scene control.
pub const QORC_VTABLE: u32 = 0x009a_aac4;
pub const QUICK_VTABLE: u32 = 0x009a_aa24;
pub const CUSTOM_VTABLE: u32 = 0x009a_a9a4;
pub const SLOT_SCENE_VTABLE: u32 = 0x009a_3d34;
/// The back buttons' event 0x27 handler.
pub const BACK_HANDLER: u32 = 0x0076_2e90;
/// The pad glyphs takes: 'b' (0x62) and 'x' (0x78).
pub const GLYPH_B: u32 = 0x62;
pub const GLYPH_X: u32 = 0x78;

fn resref_text(t: &[u8]) -> [u8; 16] {
    let mut r = [0u8; 16];
    for (o, b) in r.iter_mut().zip(t) {
        *o = b.to_ascii_lowercase();
    }
    r
}

fn load(h: &mut impl WorldHost, p: u32, at: u32, tag: &[u8]) {
    h.call(ctor::LOAD, p, &[Arg::Int(p.wrapping_add(at)), Arg::Text(tag.to_vec()), Arg::Int(1), Arg::Int(1)]);
}

fn event(h: &mut impl WorldHost, p: u32, at: u32, ev: u32, handler: u32) {
    h.call(ctor::ADD_EVENT, p.wrapping_add(at), &[Arg::Int(ev), Arg::Int(p), Arg::Int(handler)]);
}

fn no_highlight(h: &mut impl WorldHost, p: u32, at: u32) {
    let flags = h.read(p.wrapping_add(at).wrapping_add(0x48));
    h.write(p.wrapping_add(at).wrapping_add(0x48), flags & 0xffff_fffb);
}

fn glyph(h: &mut impl WorldHost, p: u32, at: u32, key: u32) {
    h.call(ctor::GLYPH, 0, &[Arg::Int(p.wrapping_add(at)), Arg::Int(key)]);
}

fn vector(h: &mut impl WorldHost, p: u32, at: u32, size: u32, n: u32, ctor_f: u32, dtor_f: u32) {
    h.call(ctor::VECTOR_CTOR, 0, &[Arg::Int(p.wrapping_add(at)), Arg::Int(size), Arg::Int(n), Arg::Int(ctor_f), Arg::Int(dtor_f)]);
}

pub fn slot_ctor(h: &mut impl WorldHost, p: u32) -> u32 {
    h.call(ctor::BUTTON, p, &[]);
    h.call(ctor::CONTROL, p.wrapping_add(0x1d0), &[]);
    h.write(p.wrapping_add(0x1d0), SLOT_SCENE_VTABLE);
    h.call(ctor::SCENE_OBJECT, p.wrapping_add(0x230), &[]);
    p
}

/// The quick or custom panel's members (QORCPNL_p) by offset and tag, in the loads' order.
pub const QORC_LOADS: [(u32, &[u8]); 5] = [(0x70, b"QUICK_CHAR_BTN"), (0x240, b"CUST_CHAR_BTN"), (0x6a0, b"LB_DESC"), (0x558, b"LBL_RANALOG"), (0x990, b"BTN_BACK")];
pub const QORC_HIGHLIGHTS: [u32; 2] = [0x0091_69a0, 0x0091_69c0];

pub fn qorc_ctor(h: &mut impl WorldHost, p: u32, manager: u32, creature: u32) -> u32 {
    h.call(ctor::PANEL, p, &[Arg::Int(manager)]);
    h.write(p, QORC_VTABLE);
    for (at, class) in [(0x70, ctor::BUTTON), (0x240, ctor::BUTTON), (0x410, ctor::LABEL), (0x558, ctor::LABEL), (0x6a0, ctor::LISTBOX), (0x990, ctor::BUTTON)] {
        h.call(class, p.wrapping_add(at), &[]);
    }
    h.write(p.wrapping_add(0x68), creature);
    h.call(ctor::START_LOAD, p, &[Arg::ResRef(resref_text(b"QORCPNL_p")), Arg::Int(0), Arg::Int(1)]);
    for (k, (at, tag)) in QORC_LOADS.into_iter().enumerate() {
        load(h, p, at, tag);
        if k == 2 {
            h.write_byte(p.wrapping_add(0x971), 1);
        }
    }
    h.call(ctor::STOP_LOAD, p, &[]);
    let proto = h.read(p.wrapping_add(0x6a0 + 0x2dc));
    h.call(VIRTUAL | 0x98, p.wrapping_add(0x410), &[Arg::Int(proto.wrapping_add(4)), Arg::Int(proto), Arg::float(1.0)]);
    event(h, p, 0x70, 0, QORC_HIGHLIGHTS[0]);
    event(h, p, 0x240, 0, QORC_HIGHLIGHTS[1]);
    event(h, p, 0x70, 0x27, 0x0091_6c70);
    event(h, p, 0x240, 0x27, 0x0091_6cb0);
    event(h, p, 0x70, 0x2d, 0x0091_6c70);
    event(h, p, 0x240, 0x2d, 0x0091_6cb0);
    h.call(ctor::SET_PULSING, p.wrapping_add(0x16c), &[Arg::Int(1), Arg::Int(1), Arg::Int(0)]);
    h.call(ctor::SET_PULSING, p.wrapping_add(0x33c), &[Arg::Int(1), Arg::Int(1), Arg::Int(0)]);
    no_highlight(h, p, 0x990);
    event(h, p, 0x990, 0x27, BACK_HANDLER);
    h.call(ctor::SET_ACTIVE, p, &[Arg::Int(p.wrapping_add(0x70)), Arg::Int(0)]);
    glyph(h, p, 0x990, GLYPH_B);
    p
}

/// The step panels' tags: LBL_n, BTN_STEPNAMEn, LBL_NUMn.
fn step_tags(i: u32) -> [Vec<u8>; 3] {
    [format!("LBL_{}", i + 1).into_bytes(), format!("BTN_STEPNAME{}", i + 1).into_bytes(), format!("LBL_NUM{}", i + 1).into_bytes()]
}

/// The quick panel's step buttons' handlers and the
/// custom panel's.
pub const QUICK_STEP_HANDLERS: [u32; 3] = [0x0091_5f60, 0x0091_5e90, 0x0091_5e50];
pub const CUSTOM_STEP_HANDLERS: [u32; 6] = [0x0091_4bf0, 0x0091_5010, 0x0091_4f40, 0x0091_4e70, 0x0091_4da0, 0x0091_4d60];

pub fn quick_ctor(h: &mut impl WorldHost, p: u32, manager: u32, creature: u32) -> u32 {
    h.call(ctor::PANEL, p, &[Arg::Int(manager)]);
    h.write(p, QUICK_VTABLE);
    vector(h, p, 0x70, 0x1c0, 3, ctor::LABEL_HILIGHT, ctor::LABEL_HILIGHT_DTOR);
    vector(h, p, 0x5b0, 0x148, 3, ctor::LABEL, ctor::LABEL_DTOR);
    vector(h, p, 0x988, 0x1d0, 3, ctor::BUTTON, ctor::BUTTON_DTOR);
    h.call(ctor::BUTTON, p.wrapping_add(0xef8), &[]);
    h.call(ctor::BUTTON, p.wrapping_add(0x10c8), &[]);
    h.write(p.wrapping_add(0x68), creature);
    h.call(ctor::START_LOAD, p, &[Arg::ResRef(resref_text(b"QUICKPNL_p")), Arg::Int(0), Arg::Int(1)]);
    for i in 0..3 {
        let [lbl, btn, num] = step_tags(i);
        load(h, p, 0x70 + i * 0x1c0, &lbl);
        h.call(ctor::SET_PULSING, p.wrapping_add(0x1cc + i * 0x1c0), &[Arg::Int(1), Arg::Int(0), Arg::Int(1)]);
        load(h, p, 0x988 + i * 0x1d0, &btn);
        load(h, p, 0x5b0 + i * 0x148, &num);
    }
    load(h, p, 0x10c8, b"BTN_CANCEL");
    load(h, p, 0xef8, b"BTN_BACK");
    h.call(ctor::STOP_LOAD, p, &[]);
    for (i, &handler) in QUICK_STEP_HANDLERS.iter().enumerate() {
        event(h, p, 0x988 + i as u32 * 0x1d0, 0x27, handler);
    }
    for (i, handler) in [QUICK_STEP_HANDLERS[0], QUICK_STEP_HANDLERS[1], 0x0091_6520].into_iter().enumerate() {
        event(h, p, 0x988 + i as u32 * 0x1d0, 0x2d, handler);
    }
    no_highlight(h, p, 0xef8);
    event(h, p, 0xef8, 0x27, BACK_HANDLER);
    no_highlight(h, p, 0x10c8);
    event(h, p, 0x10c8, 0x27, 0x0091_6520);
    h.call(c::QUICK_STEPS, p, &[Arg::Int(0)]);
    glyph(h, p, 0xef8, GLYPH_B);
    glyph(h, p, 0x10c8, GLYPH_X);
    p
}

pub fn custom_ctor(h: &mut impl WorldHost, p: u32, manager: u32, creature: u32) -> u32 {
    h.call(ctor::PANEL, p, &[Arg::Int(manager)]);
    h.write(p, CUSTOM_VTABLE);
    vector(h, p, 0x70, 0x1c0, 6, ctor::LABEL_HILIGHT, ctor::LABEL_HILIGHT_DTOR);
    vector(h, p, 0xaf0, 0x148, 6, ctor::LABEL, ctor::LABEL_DTOR);
    vector(h, p, 0x12a0, 0x1d0, 6, ctor::BUTTON, ctor::BUTTON_DTOR);
    h.call(ctor::BUTTON, p.wrapping_add(0x1d80), &[]);
    h.call(ctor::BUTTON, p.wrapping_add(0x1f50), &[]);
    let app = the_client_app(h);
    let gui = h.call(ctor::GUI_MANAGER, app, &[]);
    h.write(p.wrapping_add(0x1c), gui);
    h.write(p.wrapping_add(0x68), creature);
    h.call(ctor::START_LOAD, p, &[Arg::ResRef(resref_text(b"CUSTPNL_p")), Arg::Int(0), Arg::Int(1)]);
    for i in 0..6 {
        let [lbl, btn, num] = step_tags(i);
        load(h, p, 0x70 + i * 0x1c0, &lbl);
        h.call(ctor::SET_PULSING, p.wrapping_add(0x1cc + i * 0x1c0), &[Arg::Int(1), Arg::Int(0), Arg::Int(1)]);
        for params in [0xe4, 0x1cc] {
            let at = p.wrapping_add(params + i * 0x1c0 + 0x20);
            let f = h.read(at);
            h.write(at, (f & 0xffff_fffc) | 2);
        }
        load(h, p, 0x12a0 + i * 0x1d0, &btn);
        load(h, p, 0xaf0 + i * 0x148, &num);
    }
    load(h, p, 0x1d80, b"BTN_BACK");
    load(h, p, 0x1f50, b"BTN_CANCEL");
    h.call(ctor::STOP_LOAD, p, &[]);
    for ev in [0x27, 0x2d] {
        for (i, &handler) in CUSTOM_STEP_HANDLERS.iter().enumerate() {
            event(h, p, 0x12a0 + i as u32 * 0x1d0, ev, handler);
        }
    }
    no_highlight(h, p, 0x1d80);
    event(h, p, 0x1d80, 0x27, BACK_HANDLER);
    no_highlight(h, p, 0x1f50);
    event(h, p, 0x1f50, 0x27, 0x0091_52f0);
    h.call(c::CUSTOM_STEPS, p, &[Arg::Int(0)]);
    glyph(h, p, 0x1d80, GLYPH_B);
    glyph(h, p, 0x1f50, GLYPH_X);
    p
}

/// The portrait screen's (CSWGuiPortraitCharGen, PORTCUST_p) and the main panel's (CSWGuiMainCharGen, MAINCG_p) vtables.
pub const PORTRAIT_VTABLE: u32 = 0x009a_aba4;
pub const MAIN_VTABLE: u32 = 0x009a_a224;
/// The 3D views' camera field of view and the room and lights models.
pub const FOV_WIDE: u32 = 0x4282_0000;
pub const FOV_CHARGEN: u32 = 0x41b5_ced9;
pub mod scene {
    pub const ADD_MODEL: u32 = 0x0041_8360;
    pub const ARRAY_CTOR: u32 = 0x0084_a640;
    pub const LIST_ADD_ENTRY: u32 = 0x007a_1820;
    pub const PORTRAITS: u32 = 0x0091_8030;
    pub const SETUP_3D_SCENE: u32 = 0x0077_ec20;
    pub const CUSTOM_LINK: u32 = 0x0091_4bd0;
}

/// The constructors the main panel's calls and its own
/// (the class text) and (the name), on the main panel.
pub const QORC_CTOR: u32 = 0x0091_6640;
pub const QUICK_CTOR: u32 = 0x0091_53d0;
pub const CUSTOM_CTOR: u32 = 0x0091_4000;
pub const MAIN_CLASS_TEXT: u32 = 0x0090_6440;
pub const MAIN_NAME: u32 = 0x0090_6520;
/// The pad glyph 'a' (0x61).
pub const GLYPH_A: u32 = 0x61;

/// The portrait screen's loads (offset, tag) in its order.
pub const PORTRAIT_LOADS: [(u32, &[u8]); 21] = [
    (0x70, b"MAIN_TITLE_LBL"),
    (0x1b8, b"SUB_TITLE_LBL"),
    (0x300, b"LBL_PORTRAIT"),
    (0xab0, b"LBL_HEAD"),
    (0x448, b"LBL_BEVEL_L"),
    (0x590, b"LBL_BEVEL_M"),
    (0x6d8, b"LBL_BEVEL_R"),
    (0x820, b"LBL_BEVEL_T"),
    (0x968, b"LBL_BEVEL_B"),
    (0xd14, b"BTN_BACK"),
    (0xb44, b"BTN_ACCEPT"),
    (0x10b4, b"BTN_ARRL"),
    (0xee4, b"BTN_ARRR"),
    (0x1284, b"LBL_BAR1"),
    (0x13cc, b"LBL_BAR2"),
    (0x1514, b"LBL_BAR3"),
    (0x165c, b"LBL_BAR4"),
    (0x17a4, b"LBL_BAR5"),
    (0x18ec, b"LBL_BAR6"),
    (0x1a34, b"LBL_BAR7"),
    (0x1b7c, b"LBL_BAR8"),
];

/// The portrait screen's buttons' handlers (0x27): BTN_BACK the back handler, BTN_ACCEPT, BTN_ARRR
/// BTN_ARRL.
pub const PORTRAIT_EVENTS: [(u32, u32); 4] = [(0xd14, BACK_HANDLER), (0xb44, 0x0076_2e80), (0xee4, 0x0091_8af0), (0x10b4, 0x0091_0470)];

/// The scene's room ("gui3D_room") at the origin, unturned: the scene's dispatch table with the two locals.
fn room(h: &mut impl WorldHost, scene_ptr: u32) {
    let zero = 0f32.to_bits();
    h.call(VIRTUAL | 0x70, scene_ptr, &[Arg::Text(b"gui3D_room".to_vec()), Arg::Floats(vec![zero; 3]), Arg::Floats(vec![zero, zero, zero, 1f32.to_bits()])]);
}

pub fn portrait_ctor(h: &mut impl WorldHost, p: u32, manager: u32, creature: u32) -> u32 {
    h.call(ctor::PANEL, p, &[Arg::Int(manager)]);
    h.write(p, PORTRAIT_VTABLE);
    for at in [0x70, 0x1b8, 0x300] {
        h.call(ctor::LABEL, p.wrapping_add(at), &[]);
    }
    vector(h, p, 0x448, 0x148, 5, ctor::LABEL, ctor::LABEL_DTOR);
    h.call(ctor::CONTROL, p.wrapping_add(0xab0), &[]);
    h.write(p.wrapping_add(0xab0), SLOT_SCENE_VTABLE);
    h.call(ctor::SCENE_OBJECT, p.wrapping_add(0xb10), &[]);
    for at in [0xb44, 0xd14, 0xee4, 0x10b4] {
        h.call(ctor::BUTTON, p.wrapping_add(at), &[]);
    }
    vector(h, p, 0x1284, 0x148, 8, ctor::LABEL, ctor::LABEL_DTOR);
    h.call(scene::ARRAY_CTOR, p.wrapping_add(0x1cc4), &[Arg::Int(0)]);
    h.call(scene::ARRAY_CTOR, p.wrapping_add(0x1cd0), &[Arg::Int(0)]);
    h.call(scene::LIST_ADD_ENTRY, p.wrapping_add(0x1cdc), &[Arg::Int(0)]);
    h.write(p.wrapping_add(0x68), creature);
    h.call(ctor::START_LOAD, p, &[Arg::ResRef(resref_text(b"PORTCUST_p")), Arg::Int(1), Arg::Int(1)]);
    for (at, tag) in PORTRAIT_LOADS {
        load(h, p, at, tag);
    }
    h.call(ctor::STOP_LOAD, p, &[]);
    let stats = stats_of(h, p);
    let id = h.read_word(stats.wrapping_add(0x124));
    h.write(p.wrapping_add(0x1cf0), u32::from(id));
    h.write(p.wrapping_add(0x1cec), 0);
    let stats = stats_of(h, p);
    let gender = h.read_byte(stats.wrapping_add(0x31));
    h.call(scene::PORTRAITS, p, &[Arg::Int(u32::from(gender))]);
    let object = p.wrapping_add(0xb10);
    let scene_ptr = h.read(object.wrapping_add(0x14));
    let camera = h.read(object.wrapping_add(0x18));
    if camera != 0 {
        h.call(VIRTUAL | 0x44, camera, &[Arg::Int(FOV_WIDE)]);
    }
    if h.read(MENU_3D) != 0 {
        let stats = stats_of(h, p);
        let g = h.read_byte(stats.wrapping_add(0x31));
        let hook = format!("camerahook{}", if g != 0 { 'f' } else { 'm' }).into_bytes();
        room(h, scene_ptr);
        let model = h.call(scene::ADD_MODEL, object, &[Arg::Text(b"cghead_light".to_vec()), Arg::Int(u32::MAX)]);
        if model != 0 {
            h.call(VIRTUAL | 0x18, model, &[Arg::Text(b"default".to_vec()), Arg::float(1.0), Arg::Int(0), Arg::float(0.0)]);
            h.call(VIRTUAL | 0x74, camera, &[Arg::Int(model), Arg::Text(hook), Arg::Int(1)]);
            h.call(VIRTUAL | 0x44, camera, &[Arg::Int(FOV_CHARGEN)]);
        }
    }
    for (at, handler) in PORTRAIT_EVENTS {
        no_highlight(h, p, at);
        event(h, p, at, 0x27, handler);
    }
    h.call(c::PORTRAIT_SHOW, p, &[]);
    h.write(p.wrapping_add(0x1ce8), 0f32.to_bits());
    glyph(h, p, 0xd14, GLYPH_B);
    glyph(h, p, 0xb44, GLYPH_A);
    p
}

/// The main panel's loads (offset, tag) in its order (the labels are 33 CSWGuiLabels from, 0x148 apart, and
/// MODEL_LBL the 3D view's control ).
pub const MAIN_LOADS: [(u32, &[u8]); 34] = [
    (0x7c, b"MAIN_TITLE_LBL"),
    (0x1c4, b"LBL_NAME"),
    (0x30c, b"LBL_CLASS"),
    (0x454, b"STR_LBL"),
    (0x59c, b"DEX_LBL"),
    (0x6e4, b"CON_LBL"),
    (0x82c, b"INT_LBL"),
    (0x974, b"WIS_LBL"),
    (0xabc, b"CHA_LBL"),
    (0xc04, b"STR_AB_LBL"),
    (0xd4c, b"DEX_AB_LBL"),
    (0xe94, b"CON_AB_LBL"),
    (0xfdc, b"INT_AB_LBL"),
    (0x1124, b"WIS_AB_LBL"),
    (0x126c, b"CHA_AB_LBL"),
    (0x1644, b"NEW_WILL_LBL"),
    (0x178c, b"NEW_REFL_LBL"),
    (0x18d4, b"NEW_FORT_LBL"),
    (0x1b64, b"LBL_BEVEL_L"),
    (0x1cac, b"LBL_BEVEL_M"),
    (0x1df4, b"LBL_BEVEL_R"),
    (0x1f3c, b"LBL_FORTITUDE"),
    (0x2084, b"LBL_REFLEX"),
    (0x21cc, b"LBL_WILL"),
    (0x13b4, b"LBL_VIT"),
    (0x14fc, b"LBL_DEF"),
    (0x2ac4, b"MODEL_LBL"),
    (0x1a1c, b"PORTRAIT_LBL"),
    (0x2314, b"LBL_STATSBACK"),
    (0x245c, b"LBL_STATSBORDER"),
    (0x25a4, b"LBL_PORTBORDER"),
    (0x26ec, b"LBL_VIT_NAME"),
    (0x2834, b"LBL_DEF_NAME"),
    (0x297c, b"LBL_BAR1"),
];

pub fn main_ctor(h: &mut impl WorldHost, p: u32, manager: u32, creature: u32, class_selection: u32) -> u32 {
    h.call(ctor::PANEL, p, &[Arg::Int(manager)]);
    h.write(p, MAIN_VTABLE);
    for k in 0..33 {
        h.call(ctor::LABEL, p.wrapping_add(0x7c + k * 0x148), &[]);
    }
    h.call(ctor::CONTROL, p.wrapping_add(0x2ac4), &[]);
    h.write(p.wrapping_add(0x2ac4), SLOT_SCENE_VTABLE);
    h.call(ctor::SCENE_OBJECT, p.wrapping_add(0x2b24), &[]);
    h.empty_text(p.wrapping_add(0x2b5c));
    h.empty_text(p.wrapping_add(0x2b64));
    h.write(p.wrapping_add(0x6c), class_selection);
    let app = the_client_app(h);
    let gui = h.call(ctor::GUI_MANAGER, app, &[]);
    h.write(p.wrapping_add(0x1c), gui);
    h.write(p.wrapping_add(0x68), creature);
    h.call(MAIN_CLASS_TEXT, p, &[]);
    h.call(ctor::START_LOAD, p, &[Arg::ResRef(resref_text(b"MAINCG_p")), Arg::Int(1), Arg::Int(1)]);
    for (at, tag) in MAIN_LOADS {
        load(h, p, at, tag);
    }
    h.call(ctor::STOP_LOAD, p, &[]);
    for (size, at, f) in [(0xb60, 0x70, QORC_CTOR), (0x129c, 0x74, QUICK_CTOR), (0x2124, 0x78, CUSTOM_CTOR)] {
        let block = h.call(c::NEW, 0, &[Arg::Int(size)]);
        let panel = if block != 0 {
            let creature = h.read(p.wrapping_add(0x68));
            let manager = h.read(p.wrapping_add(0x1c));
            h.call(f, block, &[Arg::Int(manager), Arg::Int(creature)])
        } else {
            0
        };
        h.write(p.wrapping_add(at), panel);
        let panel = h.read(p.wrapping_add(at));
        if at == 0x78 {
            h.call(scene::CUSTOM_LINK, panel, &[Arg::Int(p)]);
        } else {
            h.write(panel.wrapping_add(0x6c), p);
        }
    }
    h.write(p.wrapping_add(0x2b58), 1);
    h.call(MAIN_NAME, p, &[Arg::Text(Vec::new())]);
    let creature = h.read(p.wrapping_add(0x68));
    let (_, portrait) = h.call_resref(VIRTUAL | 0x148, creature, &[Arg::Local, Arg::Int(0)]);
    h.call(c::SET_FILL, p.wrapping_add(0x1a90), &[Arg::ResRef(portrait), Arg::Int(0)]);
    let object = p.wrapping_add(0x2b24);
    let scene_ptr = h.read(object.wrapping_add(0x14));
    let camera = h.read(object.wrapping_add(0x18));
    if h.read(MENU_3D) != 0 {
        room(h, scene_ptr);
        h.call(scene::ADD_MODEL, object, &[Arg::Text(b"charrec_light".to_vec()), Arg::Int(u32::MAX)]);
        let creature = h.read(p.wrapping_add(0x68));
        h.call(scene::SETUP_3D_SCENE, creature, &[Arg::Int(p.wrapping_add(0x2ac4)), Arg::Int(0), Arg::Int(0), Arg::Int(0)]);
        let creature = h.read(p.wrapping_add(0x68));
        h.call(VIRTUAL | 0x94, creature, &[Arg::Int(scene_ptr)]);
        let creature = h.read(p.wrapping_add(0x68));
        h.call(VIRTUAL | 0x8c, creature, &[Arg::Floats(vec![0, 0, 0])]);
        let part = h.call(VIRTUAL | 0x80, camera, &[Arg::Int(0x3ea)]);
        if part != 0 {
            h.write(part.wrapping_add(0x48), 1);
            let creature = h.read(p.wrapping_add(0x68));
            let height = h.call_float(VIRTUAL | 0xd8, creature, &[]);
            h.write(part.wrapping_add(0x3c), 0);
            h.write(part.wrapping_add(0x40), 0);
            h.write(part.wrapping_add(0x44), height.to_bits());
        }
    }
    p
}

// --- The class selection's constructor ---------------------------------------------------------------------------

pub mod class_sel {
    pub const UPDATE_SCREEN: u32 = 0x0040_9ed0;
    pub const LOAD_BAR: u32 = 0x0074_05d0;
    pub const ADD_IMAGE_FILE: u32 = 0x0071_15e0;
    pub const C2DA_CTOR: u32 = 0x0071_ad40;
    pub const LOAD_2DA: u32 = 0x0071_c3d0;
    pub const GET_INT: u32 = 0x0071_bcf0;
    pub const CREATURE_CTOR: u32 = 0x0076_45f0;
    pub const SET_CLASS: u32 = 0x0084_4ec0;
    pub const SET_SOUND_SET: u32 = 0x0076_5940;
    pub const RAND: u32 = 0x0091_eb8b;
    /// The class selection's dispatch table, the slot's destructor, the load bar's steps (16) and UpdateScreen's
    /// time.
    pub const VTABLE: u32 = 0x009a_9b6c;
    pub const STEPS: f64 = 16.0;
    pub const FRAME: u32 = 0x3d08_8889;
}

/// The class selection's constructor's load bar: the step counted, (ftol(steps / 16 * 100), 1) on the client
/// app, UpdateScreen(1/30, 0, 0).
fn load_bar(h: &mut impl WorldHost, steps: &mut i32) {
    *steps += 1;
    let app = the_client_app(h);
    let percent = ftol(f64::from(*steps) / class_sel::STEPS * 100.0);
    h.call(class_sel::LOAD_BAR, app, &[Arg::Int(percent as u32), Arg::Int(1)]);
    h.call(class_sel::UPDATE_SCREEN, 0, &[Arg::Int(class_sel::FRAME), Arg::Int(0), Arg::Int(0)]);
}

/// C2DA::GetINTEntry(row, &column, &out) on the table: the out-value is the caller's local, which a cell the table
/// lacks leaves as it was (`value` is that local).
fn int_entry(h: &mut impl WorldHost, table: u32, row: u32, column: &[u8], value: &mut u32) {
    h.call_out(class_sel::GET_INT, table, &[Arg::Int(row), Arg::Text(column.to_vec()), Arg::Local], value);
}

pub fn class_selection_ctor(h: &mut impl WorldHost, p: u32, manager: u32, module: &[u8]) -> u32 {
    use class_sel as cs;
    h.call(ctor::PANEL, p, &[Arg::Int(manager)]);
    h.write(p, cs::VTABLE);
    vector(h, p, SLOT0, SLOT_SIZE, 6, ctor::SLOT, ctor::SLOT_DTOR);
    for at in [0xef8, 0x1040, 0x1188, 0x12d0] {
        h.call(ctor::LABEL, p.wrapping_add(at), &[]);
    }
    h.call(ctor::BUTTON, p.wrapping_add(0x1418), &[]);
    h.empty_text(p.wrapping_add(0x15e8));
    let mut steps = 0i32;
    let app = the_client_app(h);
    h.call(c::CLIENT_SHOW_LOAD_A, app, &[Arg::Text(b"classsel".to_vec())]);
    let app = the_client_app(h);
    let (_, screen) = h.call_string(c::CLIENT_SHOW_LOAD_B, app, &[Arg::Local, Arg::Text(b"classsel".to_vec())]);
    let app = the_client_app(h);
    h.call(c::CLIENT_UPDATE_LOAD_BAR, app, &[Arg::Text(screen)]);
    let app = the_client_app(h);
    h.call(c::SET_HINT, app, &[Arg::Int(0)]);
    let app = the_client_app(h);
    h.call(c::HIDE_LOAD_SCREEN, app, &[Arg::Int(1), Arg::Int(1), Arg::Int(0)]);
    h.call(cs::UPDATE_SCREEN, 0, &[Arg::Int(cs::FRAME), Arg::Int(0), Arg::Int(0)]);
    let res = h.read(RES_MAN);
    if h.call(c::EXISTS, res, &[Arg::ResRef(resref_text(b"CHARGEN")), Arg::Int(0xbba), Arg::Int(0)]) != 0 {
        let res = h.read(RES_MAN);
        h.call(cs::ADD_IMAGE_FILE, res, &[Arg::Text(b"RIMS:CHARGEN".to_vec())]);
    }
    load_bar(h, &mut steps);
    load_bar(h, &mut steps);
    h.call(ctor::START_LOAD, p, &[Arg::ResRef(resref_text(b"ClassSel_p")), Arg::Int(1), Arg::Int(1)]);
    let block = h.call(c::NEW, 0, &[Arg::Int(0x54)]);
    let table = if block != 0 {
        let name = resref_text(b"PORTRAITS");
        let mut args: Vec<Arg> = name.chunks(4).map(|b| Arg::Int(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))).collect();
        args.push(Arg::Int(0));
        h.call(cs::C2DA_CTOR, block, &args)
    } else {
        0
    };
    h.call(cs::LOAD_2DA, table, &[]);
    let rows = h.read(table.wrapping_add(0x24)) as i32;
    let mut lists: [Vec<u32>; 2] = [Vec::new(), Vec::new()];
    let (mut for_pc, mut sex) = (0u32, 0u32);
    for row in 0..rows.max(0) {
        int_entry(h, table, row as u32, b"ForPC", &mut for_pc);
        if for_pc == 0 {
            continue;
        }
        int_entry(h, table, row as u32, b"Sex", &mut sex);
        match sex {
            0 => lists[0].push(row as u32),
            1 => lists[1].push(row as u32),
            _ => {}
        }
    }
    load_bar(h, &mut steps);
    let (mut portrait, mut appearance) = (0u32, 0u32);
    for i in 0..6u32 {
        let slot = p.wrapping_add(i * SLOT_SIZE);
        load(h, p, SLOT0 + i * SLOT_SIZE, format!("BTN_SEL{}", i + 1).as_bytes());
        load(h, p, SLOT0 + i * SLOT_SIZE + 0x1d0, format!("3D_MODEL{}", i + 1).as_bytes());
        h.call(ctor::SET_PULSING, slot.wrapping_add(0x16c), &[Arg::Int(1), Arg::Int(1), Arg::Int(0)]);
        event(h, p, SLOT0 + i * SLOT_SIZE, 0, 0x008f_a7d0);
        event(h, p, SLOT0 + i * SLOT_SIZE, 0x27, 0x008f_a6a0);
        event(h, p, SLOT0 + i * SLOT_SIZE, 0x2d, 0x008f_a6a0);
        let object = slot.wrapping_add(0x2a0);
        let scene_ptr = h.read(object.wrapping_add(0x14));
        let camera = h.read(object.wrapping_add(0x18));
        if h.read(MENU_3D) != 0 {
            room(h, scene_ptr);
            let model = h.call(scene::ADD_MODEL, object, &[Arg::Text(b"cgbody_light".to_vec()), Arg::Int(u32::MAX)]);
            if model != 0 {
                h.call(VIRTUAL | 0x74, camera, &[Arg::Int(model), Arg::Text(b"camerahook".to_vec()), Arg::Int(0)]);
                h.call(VIRTUAL | 0x44, camera, &[Arg::Int(FOV_CHARGEN)]);
            }
        }
        load_bar(h, &mut steps);
        let block = h.call(c::NEW, 0, &[Arg::Int(0x470)]);
        let creature = if block != 0 { h.call(cs::CREATURE_CTOR, block, &[]) } else { 0 };
        let entry = SLOTS + 8 * i;
        let stats = h.read(creature.wrapping_add(0x310));
        let gender = h.read_byte(entry + 1);
        h.write_byte(stats.wrapping_add(0x31), gender);
        let stats = h.read(creature.wrapping_add(0x310));
        let class = h.read_byte(entry);
        h.call(cs::SET_CLASS, stats, &[Arg::Int(0), Arg::Int(u32::from(class))]);
        let set = h.read_byte(entry + 2);
        h.call(cs::SET_SOUND_SET, creature, &[Arg::Int(u32::from(set))]);
        let look = h.read(creature.wrapping_add(0x224));
        let mut record: Vec<u32> = (0..15).map(|k| h.read(look.wrapping_add(4 * k))).collect();
        // The gender into the record's byte 0x1b, then read from there.
        let stats = h.read(creature.wrapping_add(0x310));
        let gender = h.read_byte(stats.wrapping_add(0x31));
        record[6] = (record[6] & 0x00ff_ffff) | (u32::from(gender) << 24);
        // Another gender keeps the last slot's portrait.
        if let g @ (0 | 1) = gender {
            let list = &mut lists[usize::from(g)];
            let r = h.call(cs::RAND, 0, &[]) as i32;
            // idiv: rand is never negative, so the remainder is the index.
            let k = r.wrapping_rem(list.len() as i32) as usize;
            portrait = list.remove(k);
        }
        let kind = h.read_byte(entry);
        let (column, body): (&[u8], Option<u8>) = match kind {
            3 => (b"Appearance_L", Some(1)),
            4 => (b"Appearance_S", Some(3)),
            5 => (b"AppearanceNumber", Some(2)),
            _ => (b"AppearanceNumber", None),
        };
        int_entry(h, table, portrait, column, &mut appearance);
        if let Some(b) = body {
            record[0] = (record[0] & 0xffff_00ff) | (u32::from(b) << 8);
        }
        h.call(VIRTUAL | 0xf4, creature, &[Arg::Int(portrait & 0xffff)]);
        let stats = h.read(creature.wrapping_add(0x310));
        h.write_word(stats.wrapping_add(0x94), appearance as u16);
        record[6] = (record[6] & 0xffff_0000) | (appearance & 0xffff);
        record[5] = 1;
        record[0] = (record[0] & 0xffff_ff00) | 2;
        if h.read(MENU_3D) != 0 {
            h.call(c::DRESS, creature, &[Arg::Floats(record), Arg::Int(3), Arg::Int(1), Arg::Int(0)]);
            h.call(VIRTUAL | 0x94, creature, &[Arg::Int(scene_ptr)]);
            h.call(VIRTUAL | 0x8c, creature, &[Arg::Floats(vec![0, 0, 0])]);
            h.call(PAUSE_CYCLE, creature, &[Arg::Int(0), Arg::Int(1)]);
        }
        h.write(slot.wrapping_add(0x2d4), creature);
        h.write(slot.wrapping_add(0x2d8), (-1.0f32).to_bits());
        load_bar(h, &mut steps);
    }
    for (at, tag) in [(0x1040, &b"LBL_INSTRUCTION"[..]), (0xef8, b"LBL_CHAR_GEN"), (0x1188, b"LBL_DESC"), (0x12d0, b"LBL_CLASS"), (0x1418, b"BTN_BACK")] {
        load(h, p, at, tag);
    }
    h.call(ctor::STOP_LOAD, p, &[]);
    no_highlight(h, p, 0x1418);
    event(h, p, 0x1418, 0x27, BACK_HANDLER);
    h.call(ctor::SET_ACTIVE, p, &[Arg::Int(p.wrapping_add(SLOT0)), Arg::Int(0)]);
    h.call(ctor::SET_ACTIVE, p, &[Arg::Int(p.wrapping_add(SLOT0)), Arg::Int(0)]);
    h.set_text(p.wrapping_add(0x15e8), module);
    load_bar(h, &mut steps);
    if table != 0 {
        h.call(VIRTUAL, table, &[Arg::Int(1)]);
    }
    glyph(h, p, 0x1418, GLYPH_B);
    p
}

// --- The class selection's frame and the 3D views -----------------------------------------------------------------

pub const GET_PROPERTY_68: u32 = 0x007e_d830;
pub const PAUSE_CYCLE: u32 = 0x0077_d390;
pub const PANEL_DRAW: u32 = 0x0040_ec90;
pub const GET_SERVER_CREATURE: u32 = 0x0077_d800;
pub const GET_MODEL: u32 = 0x0041_84b0;
/// : the layout's height the GUI scales by (600, a DWORD read as an unsigned 64-bit `fild`).
pub const GUI_LINES: u32 = 0x009f_4394;
/// : an alignment Setup3DScene takes instead of the creature's unless -1 (it is -1 in the image).
pub const ALIGNMENT_OVERRIDE: u32 = 0x00a1_065c;

/// (`__ftol2_sse` once the start-up has set `__sse2_available`): return value truncated, 0x80000000 for a NaN
/// or anything out of range.
fn ftol(x: f64) -> i32 {
    tsl_gui::fpu::ftol(x)
}

pub fn class_frame(h: &mut impl WorldHost, this: u32, time: u32) {
    let mut scale = 1.0f32;
    let app = the_client_app(h);
    if h.call(ctor::GUI_MANAGER, app, &[]) != 0 {
        let app = the_client_app(h);
        let manager = h.call(ctor::GUI_MANAGER, app, &[]);
        let height = h.read_word(manager.wrapping_add(0x6e)) as i16;
        let lines = h.read(GUI_LINES);
        scale = (f64::from(height) / lines as f64) as f32;
    }
    let s = f64::from(scale);
    let (s157, s167) = (s * 157.0, s * 167.0);
    // The time as `fld dword; fstp dword` passes it on.
    let time_arg = tsl_gui::fpu::x87_copy(time);
    for i in 0..6u32 {
        let slot = this.wrapping_add(i * SLOT_SIZE);
        if h.read(MENU_3D) != 0 && (h.read(this.wrapping_add(0x48)) >> 6) & 1 != 0 {
            let scene = h.read(slot.wrapping_add(0x2b4));
            let creature = h.read(slot.wrapping_add(0x2d4));
            let holder = h.call(GET_PROPERTY_68, creature, &[]);
            let part = h.call(VIRTUAL | 0x08, holder, &[Arg::Int(0xff)]);
            if h.call(VIRTUAL | 0x104, part, &[]) != scene {
                let chosen = h.read(this.wrapping_add(0x6c));
                h.call(VIRTUAL | 0x94, chosen, &[Arg::Int(scene)]);
            }
            let creature = h.read(slot.wrapping_add(0x2d4));
            h.call(PAUSE_CYCLE, creature, &[Arg::Int(time_arg), Arg::Int(0)]);
        }
        let mut button: [i32; 4] = [0, 1, 2, 3].map(|k| h.read(slot.wrapping_add(0x74 + 4 * k)) as i32);
        let mut view: [i32; 4] = [0, 1, 2, 3].map(|k| h.read(slot.wrapping_add(0x244 + 4 * k)) as i32);
        let timer_at = slot.wrapping_add(0x2d8);
        let active = h.read(slot.wrapping_add(0xb8)) & 1 != 0;
        let top = button[1];
        let target = ftol(if active { s157 } else { s167 });
        let d = if active { top.wrapping_sub(target) } else { target.wrapping_sub(top) };
        if d == 0 {
            h.write(timer_at, (-1.0f32).to_bits());
            continue;
        }
        let timer = f32::from_bits(h.read(timer_at));
        if timer == -1.0 {
            h.write(timer_at, ((f64::from(d) / (s167 - s157) * 0.25) as f32).to_bits());
            continue;
        }
        let timer = (f64::from(timer) - f64::from(f32::from_bits(time))) as f32;
        h.write(timer_at, timer.to_bits());
        let timer = f32::from_bits(h.read(timer_at));
        let mut to = if timer <= 0.0 {
            target
        } else {
            let share = ftol((0.25 - f64::from(timer)) / 0.25 * (s167 - s157));
            if active { ftol(s167).wrapping_sub(share) } else { ftol(s157).wrapping_add(share) }
        };
        let past = if active { f64::from(to) <= s157 } else { s167 <= f64::from(to) };
        if past {
            h.write(timer_at, (-1.0f32).to_bits());
            to = ftol(if active { s157 } else { s167 });
        }
        let d = if active { top.wrapping_sub(to) } else { to.wrapping_sub(top) };
        if d == 0 {
            continue;
        }
        // The active button grows (top and left up by d, width and height by 2d); the other shrinks.
        let step = if active { d } else { d.wrapping_neg() };
        for r in [&mut button, &mut view] {
            r[1] = r[1].wrapping_sub(step);
            r[0] = r[0].wrapping_sub(step);
            r[2] = r[2].wrapping_add(step.wrapping_mul(2));
            r[3] = r[3].wrapping_add(step.wrapping_mul(2));
        }
        h.call(VIRTUAL | 0x04, slot.wrapping_add(0x70), &[Arg::Floats(button.map(|v| v as u32).to_vec())]);
        h.call(VIRTUAL | 0x04, slot.wrapping_add(0x240), &[Arg::Floats(view.map(|v| v as u32).to_vec())]);
    }
    h.call(PANEL_DRAW, this, &[Arg::Int(time_arg)]);
}

/// The pose by the alignment (Setup3DScene's threshold chains: `< 0x28` "evil", `< 0x3c` "neutral", else "good").
fn pose_of(alignment: i32) -> &'static [u8] {
    if alignment < 0x28 {
        b"evil"
    } else if alignment < 0x3c {
        b"neutral"
    } else {
        b"good"
    }
}

/// PlayAnimation(name, 1.0, 2, 0.0) on a model or a creature's part.
fn play(h: &mut impl WorldHost, model: u32, name: &[u8]) {
    h.call(VIRTUAL | 0x18, model, &[Arg::Text(name.to_vec()), Arg::float(1.0), Arg::Int(2), Arg::float(0.0)]);
}

pub fn setup_3d_scene(h: &mut impl WorldHost, this: u32, view: u32, other: u32, server: u32, play_body: u32) {
    let owner = if other != 0 { other } else { this };
    let stats = h.read(owner.wrapping_add(0x310));
    let mut alignment = i32::from(h.read_word(stats.wrapping_add(0x80)) as i16);
    let over = h.read(ALIGNMENT_OVERRIDE) as i32;
    if over != -1 {
        alignment = over;
    }
    let mut lights: Vec<u8> = match alignment {
        0 => b"evil".to_vec(),
        100 => b"good".to_vec(),
        a => format!("align{}", (a / 5).wrapping_add(1)).into_bytes(),
    };
    let mut server = server;
    if server == 0 {
        let m = h.read(APP_MANAGER);
        if h.read(m.wrapping_add(8)) != 0 {
            server = h.call(GET_SERVER_CREATURE, owner, &[]);
        }
    }
    let tag = if server != 0 { h.text(server.wrapping_add(0x18)) } else { Vec::new() };
    let is = |t: &[u8]| server != 0 && !t.is_empty() && tag == t;
    let pose: &[u8] = if is(b"t3m4") || is(b"hk47") || is(b"3cfd") { b"pause1" } else { pose_of(alignment) };
    for part in [0xff, 0xfe] {
        let holder = h.call(GET_PROPERTY_68, this, &[]);
        let model = h.call(VIRTUAL | 0x08, holder, &[Arg::Int(part)]);
        if model != 0 && play_body != 0 {
            play(h, model, pose);
        }
    }
    let model = h.call(GET_MODEL, view.wrapping_add(0x60), &[Arg::Int(0)]);
    if model == 0 {
        return;
    }
    let mut length = 0u32;
    h.call_out(VIRTUAL | 0x1c, model, &[Arg::Text(lights.clone()), Arg::Int(0), Arg::Local], &mut length);
    if f32::from_bits(length) != -1.0 {
        play(h, model, &lights);
    } else if pose.eq_ignore_ascii_case(b"pause1") {
        lights = pose_of(alignment).to_vec();
        play(h, model, &lights);
    } else {
        play(h, model, pose);
    }
    let mut hook: &[u8] = if server == 0 {
        b"camerahook"
    } else if is(b"t3m4") || is(b"3cfd") {
        b"camerahookt"
    } else if is(b"hk47") {
        b"camerahookh"
    } else if is(b"zaalbar") {
        b"camerahookz"
    } else {
        b"camerahook"
    };
    if h.call(VIRTUAL | 0x10c, model, &[Arg::Text(hook.to_vec())]) == 0 {
        hook = b"camerahook";
    }
    let camera = h.read(view.wrapping_add(0x78));
    h.call(VIRTUAL | 0x74, camera, &[Arg::Int(model), Arg::Text(hook.to_vec()), Arg::Int(1)]);
    let camera = h.read(view.wrapping_add(0x78));
    h.call(VIRTUAL | 0x44, camera, &[Arg::Int(FOV_CHARGEN)]);
    let camera = h.read(view.wrapping_add(0x78));
    let behaviour = h.call(VIRTUAL | 0x80, camera, &[Arg::Int(0x3ea)]);
    if behaviour != 0 {
        h.write(behaviour.wrapping_add(0x48), 1);
        let height = h.call_float(VIRTUAL | 0xd8, this, &[]);
        h.write(behaviour.wrapping_add(0x3c), 0);
        h.write(behaviour.wrapping_add(0x40), 0);
        h.write(behaviour.wrapping_add(0x44), tsl_gui::fpu::x87_copy(height.to_bits()));
    }
}

// --- The main menu -------------------------------------------------------------------------------------------------

pub fn main_menu_highlight(h: &mut impl WorldHost, control: u32) {
    h.call(c::SET_COLOR, control.wrapping_add(0x178), &[Arg::Int(LIGHT)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_net::client::world_host::Recording;


    #[test]
    fn find_and_left_match_expected() {
        assert_eq!(exo_find(b"Jedi Guardian (1)", b'('), 14);
        assert_eq!(exo_left(b"Jedi Guardian (1)", 14), b"Jedi Guardian ");
        // No '(': Find gives -1 and Left of a negative count is empty ( `(int)n < 0`).
        assert_eq!(exo_find(b"Soldier", b'('), -1);
        assert_eq!(exo_left(b"Soldier", -1), b"");
        assert_eq!(exo_left(b"", 3), b"");
        assert_eq!(exo_left(b"ab", 9), b"ab");
    }

    #[test]
    fn the_custom_step_list_at_step_two() {
        let mut r = Recording::new();
        let p = 0x1000_0000;
        steps(&mut r, p, &CUSTOM, 2);
        let calls: Vec<(u32, u32, Vec<Arg>)> = r.calls.clone();
        assert_eq!(calls[0], (VIRTUAL | 0x88, p + 0x1d80, vec![Arg::Int(1)]));
        assert_eq!(calls[1], (c::SET_COLOR, p + 0x1d80 + 0x178, vec![Arg::Int(NORMAL)]));
        // Step 0: the highlight off, the colours green, disabled.
        assert_eq!(calls[2], (VIRTUAL | 0x40, p + 0x70, vec![Arg::Int(0)]));
        assert_eq!(calls[3], (c::SET_COLOR, p + 0xaf0 + 0xf0, vec![Arg::Int(NORMAL)]));
        // Step 2's own: highlight on, enabled, light.
        let at = calls.iter().position(|x| *x == (VIRTUAL | 0x40, p + 0x70 + 2 * 0x1c0, vec![Arg::Int(1)])).unwrap();
        assert_eq!(calls[at + 3], (c::SET_COLOR, p + 0xaf0 + 2 * 0x148 + 0xf0, vec![Arg::Int(LIGHT)]));
        // Step 5: dark.
        let at = calls.iter().position(|x| *x == (VIRTUAL | 0x40, p + 0x70 + 5 * 0x1c0, vec![Arg::Int(0)])).unwrap();
        assert_eq!(calls[at + 1], (c::SET_COLOR, p + 0xaf0 + 5 * 0x148 + 0xf0, vec![Arg::Int(DARK)]));
        assert_eq!(calls.last().unwrap(), &(VIRTUAL | 0x08, p, vec![Arg::Int(p + 0x12a0 + 2 * 0x1d0), Arg::Int(0)]));
        // 2 for the back button, 6 steps of 5 calls each, the active control.
        assert_eq!(calls.len(), 2 + 6 * 5 + 1);
    }

    #[test]
    fn the_main_switch_leaves_the_shown_one() {
        let mut r = Recording::new();
        let p = 0x1000_0000;
        r.poke(p + 0x2b58, 2);
        main_switch(&mut r, p, 2);
        assert!(r.calls.is_empty());
        main_switch(&mut r, p, 3);
        assert_eq!(r.called(), vec![c::POP_MODAL, c::REMOVE_PANEL, c::ADD_PANEL]);
        assert_eq!(r.read(p + 0x2b58), 3);
    }
}
