//! The viewer's screen (redemption gui_create.rs, over the GUI framework's memory and tsl-sim's server) does the
//! same things screen by screen. It takes its loads and its category and filter buttons from here ([`loads`]
//! [`category_tags`], [`filter_tags`]); its tests hold it to these lifts (the constructors' calls, the keys, Accept's
//! decisions), and this module's tests (workbench_lifted_tests.rs) hold the rules it shares with tsl-sim (tsl-items'
//! create.rs: the recipe scans, the entries' rows, the break down lists and filter, the values, ratios and yields
//! the views' strrefs, the focused entry's texts) to them.

use tsl_formats::exo::string::ExoString;
use tsl_net::client::world_host::{APP_MANAGER, Arg, RULES, VIRTUAL, WorldHost};

pub mod callee {
    pub const PANEL: u32 = 0x0040_e5a0;
    pub const HANDLE_INPUT: u32 = 0x0040_eaa0;
    pub const SET_ACTIVE: u32 = 0x0040_ec00;
    pub const START_LOAD: u32 = 0x0040_ee40;
    pub const LOAD: u32 = 0x0040_f620;
    pub const STOP_LOAD: u32 = 0x0040_f5a0;
    pub const ADD_PANEL: u32 = 0x0041_0530;
    pub const POP_MODAL: u32 = 0x0041_09c0;
    pub const PLAY_SOUND: u32 = 0x0041_22a0;
    pub const SET_TEXT: u32 = 0x0041_6e30;
    pub const SET_STRREF: u32 = 0x0041_6ea0;
    pub const SET_COLOR: u32 = 0x0041_7010;
    pub const SET_DEFAULT_COLOR: u32 = 0x0041_7140;
    /// (a text's height with no text, on the label's CSWGuiText).
    pub const TEXT_HEIGHT_EMPTY: u32 = 0x0041_78b0;
    pub const ADD_EVENT: u32 = 0x0041_8af0;
    /// The member controls' constructors (no argument).
    pub const LABEL: u32 = 0x0041_9740;
    pub const BUTTON: u32 = 0x0041_a510;
    pub const LISTBOX: u32 = 0x0041_ce90;
    /// The destructors the vector constructor is given.
    pub const LABEL_DTOR: u32 = 0x0074_ac30;
    pub const BUTTON_DTOR: u32 = 0x0041_a3d0;
    pub const VECTOR_CTOR: u32 = 0x0091_d67e;
    pub const LIST_CLEAR: u32 = 0x0041_d290;
    pub const LIST_OVERFLOWS: u32 = 0x0041_e790;
    pub const LIST_SELECT: u32 = 0x0041_e870;
    pub const LIST_SELECT_CONTROL: u32 = 0x0041_e9a0;
    pub const LIST_ITEMS: u32 = 0x0041_fc30;
    pub const LIST_ADD: u32 = 0x0041_fd90;
    pub const LIST_SELECTED: u32 = 0x0041_ffb0;
    pub const ITEM_BY_ID: u32 = 0x0051_c0e0;
    pub const CREATURE_BY_ID: u32 = 0x0051_c100;
    pub const PLAYER_LIST: u32 = 0x0051_c2a0;
    pub const CLIENT_TO_SERVER: u32 = 0x0051_c8b0;
    pub const PLAYER_CREATURE_ID: u32 = 0x0051_c8f0;
    /// CExoLinkedList::GetAtHead (on the player list).
    pub const LIST_HEAD: u32 = 0x0052_1060;
    pub const COMPONENTS: u32 = 0x0058_1580;
    pub const SET_COMPONENTS: u32 = 0x0058_15d0;
    pub const CHEMICALS: u32 = 0x0058_17f0;
    pub const SET_CHEMICALS: u32 = 0x0058_1840;
    pub const REPOSITORY: u32 = 0x0058_a2c0;
    pub const CLIENT_CREATURE: u32 = 0x0058_ae90;
    pub const ACQUIRE: u32 = 0x005b_db60;
    pub const USABLE_NOW: u32 = 0x005d_2f80;
    pub const ITEM: u32 = 0x005f_fd60;
    pub const LOAD_TEMPLATE: u32 = 0x0060_1610;
    pub const SPLIT: u32 = 0x0060_4ec0;
    pub const COPY_ITEM: u32 = 0x0060_6600;
    pub const COST: u32 = 0x0060_6a80;
    pub const DESCRIPTION: u32 = 0x0060_7790;
    pub const REMOVE_ITEM: u32 = 0x0060_5e80;
    pub const HELD: u32 = 0x0060_5ff0;
    pub const ITEM_AT: u32 = 0x0060_6100;
    pub const REPOSITORY_CLEAR: u32 = 0x0060_6200;
    pub const TOKEN_STRING: u32 = 0x0061_9c90;
    pub const STORE: u32 = 0x0062_ab10;
    pub const STORE_ADD: u32 = 0x0062_ba40;
    pub const ARRAY_FREE: u32 = 0x0064_ddb0;
    pub const ARRAY_CTOR: u32 = 0x0084_a640;
    pub const ARRAY_ADD: u32 = 0x0083_ea60;
    pub const LEVEL: u32 = 0x006a_4e00;
    pub const SKILL_RANK: u32 = 0x006b_7bb0;
    pub const BASE_ITEM: u32 = 0x006d_6e30;
    pub const NAME_TEXT: u32 = 0x006f_9150;
    pub const C2DA_CTOR: u32 = 0x0071_ad40;
    pub const STRING_ENTRY: u32 = 0x0071_b1d0;
    pub const INT_ENTRY: u32 = 0x0071_bcf0;
    pub const C2DA_LOAD: u32 = 0x0071_c3d0;
    pub const C2DA_UNLOAD: u32 = 0x0071_d0a0;
    pub const SIMPLE_STRING: u32 = 0x0071_dee0;
    pub const CUSTOM_TOKEN: u32 = 0x0071_e910;
    pub const PARSE: u32 = 0x0071_ebd0;
    /// CClientExoApp::GetInGameGui, GetSWParty, GetSWGuiManager.
    pub const IN_GAME_GUI: u32 = 0x0073_f750;
    pub const SW_PARTY: u32 = 0x0073_fb90;
    pub const GUI_MANAGER: u32 = 0x0073_fea0;
    pub const TO_DESTROY: u32 = 0x0075_baa0;
    pub const ALLOW_CANCEL: u32 = 0x0075_bb00;
    pub const BOX_COLOURS: u32 = 0x0075_bbe0;
    pub const SET_CALLBACK: u32 = 0x0075_ca30;
    pub const GLYPH: u32 = 0x0076_0ea0;
    pub const CLIENT_USABLE: u32 = 0x0077_b670;
    pub const WORN: u32 = 0x0078_0050;
    /// (the in-game GUI's store panel closed).
    pub const CLOSE_STORE: u32 = 0x007c_dcc0;
    pub const PLAYER_CHARACTER: u32 = 0x007e_5d80;
    pub const CHARACTER: u32 = 0x007e_5da0;
    pub const GENDER: u32 = 0x007f_eec0;
    pub const STORE_ENTRY: u32 = 0x008b_3750;
    pub const ENTRY_COLOURS: u32 = 0x008b_3b50;
    pub const ENTRY_FILL: u32 = 0x008b_3c00;
    /// allocator.
    pub const NEW: u32 = 0x0091_9723;
}
use callee as c;

/// The screens' own functions, by address (the lifts call each other through these: each is a callee of the others).
pub mod f {
    pub const ACCEPT: u32 = 0x008d_2150;
    pub const RECIPES: u32 = 0x008d_26b0;
    pub const SHOW_STOCK: u32 = 0x008d_2e70;
    pub const BREAK_LIST: u32 = 0x008d_2ff0;
    pub const FILTER: u32 = 0x008d_34e0;
    pub const FILL_CREATE: u32 = 0x008d_36d0;
    pub const ENTRY: u32 = 0x008d_3900;
    pub const INPUT: u32 = 0x008d_4260;
    pub const BACK: u32 = 0x008d_4420;
    pub const CATEGORY_CLICKED: u32 = 0x008d_44c0;
    pub const FILTER_CLICKED: u32 = 0x008d_4510;
    pub const COLOUR_FILTERS: u32 = 0x008d_4560;
    pub const COLOUR_CATEGORIES: u32 = 0x008d_45f0;
    pub const BREAK_ACCEPT: u32 = 0x008d_4680;
    pub const CREATE_ACCEPT: u32 = 0x008d_4ac0;
    pub const SWAP_VIEW: u32 = 0x008d_4f60;
    pub const DESCRIBE: u32 = 0x008d_50e0;
    pub const CREATE: u32 = 0x008d_5e20;
    pub const CREATE_ANSWERED: u32 = 0x008d_5ff0;
    pub const BREAK_DOWN: u32 = 0x008d_6090;
    pub const BREAK_ANSWERED: u32 = 0x008d_6280;
    pub const DESCRIPTION_BOX: u32 = 0x008d_6320;
    pub const BREAK_VIEW: u32 = 0x008d_65d0;
    pub const CREATE_VIEW: u32 = 0x008d_6850;
    pub const VALUE: u32 = 0x008d_6b40;
    pub const LAB_ACCEPT: u32 = 0x008d_7a80;
    pub const CHEM_RECIPES: u32 = 0x008d_7fb0;
    pub const LAB_SHOW_STOCK: u32 = 0x008d_83d0;
    pub const CHEM_BREAK_LIST: u32 = 0x008d_8530;
    pub const LAB_FILL_CREATE: u32 = 0x008d_8a20;
    pub const CHEM_ENTRY: u32 = 0x008d_8c50;
    pub const LAB_INPUT: u32 = 0x008d_9350;
    pub const LAB_BACK: u32 = 0x008d_94d0;
    pub const LAB_CATEGORY_CLICKED: u32 = 0x008d_9500;
    pub const LAB_COLOUR_CATEGORIES: u32 = 0x008d_9550;
    pub const LAB_BREAK_ACCEPT: u32 = 0x008d_95e0;
    pub const LAB_CREATE_ACCEPT: u32 = 0x008d_98f0;
    pub const LAB_SWAP_VIEW: u32 = 0x008d_9d60;
    pub const LAB_DESCRIBE: u32 = 0x008d_9ee0;
    pub const LAB_CREATE: u32 = 0x008d_a9b0;
    pub const LAB_CREATE_ANSWERED: u32 = 0x008d_ab80;
    pub const LAB_BREAK_DOWN: u32 = 0x008d_ac20;
    pub const LAB_BREAK_ANSWERED: u32 = 0x008d_ae10;
    pub const LAB_DESCRIPTION_BOX: u32 = 0x008d_aeb0;
    pub const LAB_BREAK_VIEW: u32 = 0x008d_b170;
    pub const LAB_CREATE_VIEW: u32 = 0x008d_b3a0;
    pub const LAB_VALUE: u32 = 0x008d_b5e0;
}

pub const CHOSEN: u32 = 0x00a7_fdac;
pub const ACCENT: u32 = 0x00a7_fd64;
pub const ACCENT_DARK: u32 = 0x00a7_fe3c;
pub const LOCKED: u32 = 0x00a7_fd4c;
pub const RED: u32 = 0x00a7_fdd0;
pub const TLK: u32 = 0x00a1_b4b0;
pub const SW_TLK: u32 = 0x00a1_b4b4;

/// The panels' vtables (the first store after CSWGuiPanel's constructor).
pub const VT_WORKBENCH: u32 = 0x009a_8b4c;
pub const VT_LAB: u32 = 0x009a_8cbc;
pub const SIZE_WORKBENCH: u32 = 0x3ef8;
pub const SIZE_LAB: u32 = 0x3410;
/// The temporary store (operator new before CSWSStore's constructor), a C2DA, a CSWSItem, a CSWGuiStoreItemEntry.
pub const SIZE_STORE: u32 = 0x298;
pub const SIZE_C2DA: u32 = 0x54;
pub const SIZE_ITEM: u32 = 0x30c;
pub const SIZE_ENTRY: u32 = 0x3b8;
/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The strrefs: the notices (skill too low 0x1c644, not enough components 0x1c649 / chemicals 0x1c64a), the
/// questions above level*50 (0x1e4d1 / 0x1e4d2), the requirement label 0x1c2e5, the infinite stack 0xa3df.
pub const SKILL_TOO_LOW: u32 = 0x1c644;
pub const SHORT_COMPONENTS: u32 = 0x1c649;
pub const SHORT_CHEMICALS: u32 = 0x1c64a;
pub const ASK_COMPONENTS: u32 = 0x1e4d1;
pub const ASK_CHEMICALS: u32 = 0x1e4d2;
pub const REQUIREMENT: u32 = 0x1c2e5;
pub const INFINITE: u32 = 0xa3df;

/// What differs between the two screens' twins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub lab: bool,
    pub size: u32,
    /// LB_SHOPITEMS (the recipes), LB_INVITEMS (the party's items), LB_DESCRIPTION, LB_DESCRIPTIONINV.
    pub create_list: u32,
    pub break_list: u32,
    pub desc: u32,
    pub desc_inv: u32,
    /// LBL_CREDITS_VALUE's text params.
    pub credits_text: u32,
    pub stock: u32,
    pub creature: u32,
    pub ratio: u32,
    pub flip: u32,
    pub store: u32,
    pub category: u32,
    pub view: u32,
    /// The category buttons (an array of `categories` CSWGuiButtons of 0x1d0 bytes).
    pub categories: u32,
    pub category_count: u32,
    /// The value's divisor: an item's cost / 20 components, / 2 chemicals.
    pub value: u32,
    pub show_stock: u32,
    pub set_stock: u32,
    pub get_stock: u32,
    pub recipes: u32,
    pub break_list_f: u32,
    pub colour_categories: u32,
    pub create_f: u32,
    pub break_down_f: u32,
    pub break_view: u32,
    pub create_view: u32,
    pub create_answered: u32,
    pub break_answered: u32,
    pub create_accept: u32,
    pub break_accept: u32,
    pub entry_f: u32,
    pub back: u32,
    pub swap: u32,
    pub short: u32,
    pub ask: u32,
}

pub const WORKBENCH: Layout = Layout {
    lab: false,
    size: SIZE_WORKBENCH,
    create_list: 0x35ec,
    break_list: 0x38dc,
    desc: 0x3bcc,
    desc_inv: 0x2f24,
    credits_text: 0x3594,
    stock: 0x3ec4,
    creature: 0x3ed0,
    ratio: 0x3ed4,
    flip: 0x3ed8,
    store: 0x3edc,
    category: 0x3ee0,
    view: 0x3ee4,
    categories: 0x1554,
    category_count: 5,
    value: f::VALUE,
    show_stock: f::SHOW_STOCK,
    set_stock: c::SET_COMPONENTS,
    get_stock: c::COMPONENTS,
    recipes: f::RECIPES,
    break_list_f: f::BREAK_LIST,
    colour_categories: f::COLOUR_CATEGORIES,
    create_f: f::CREATE,
    break_down_f: f::BREAK_DOWN,
    break_view: f::BREAK_VIEW,
    create_view: f::CREATE_VIEW,
    create_answered: f::CREATE_ANSWERED,
    break_answered: f::BREAK_ANSWERED,
    create_accept: f::CREATE_ACCEPT,
    break_accept: f::BREAK_ACCEPT,
    entry_f: f::ENTRY,
    back: f::BACK,
    swap: f::SWAP_VIEW,
    short: SHORT_COMPONENTS,
    ask: ASK_COMPONENTS,
};

pub const LAB: Layout = Layout {
    lab: true,
    size: SIZE_LAB,
    create_list: 0x2b0c,
    break_list: 0x2dfc,
    desc: 0x30ec,
    desc_inv: 0xe9c,
    credits_text: 0x2ab4,
    stock: 0x33e4,
    creature: 0x33f0,
    ratio: 0x33f4,
    flip: 0x33f8,
    store: 0x3400,
    category: 0x3404,
    view: 0x3408,
    categories: 0x1ad4,
    category_count: 4,
    value: f::LAB_VALUE,
    show_stock: f::LAB_SHOW_STOCK,
    set_stock: c::SET_CHEMICALS,
    get_stock: c::CHEMICALS,
    recipes: f::CHEM_RECIPES,
    break_list_f: f::CHEM_BREAK_LIST,
    colour_categories: f::LAB_COLOUR_CATEGORIES,
    create_f: f::LAB_CREATE,
    break_down_f: f::LAB_BREAK_DOWN,
    break_view: f::LAB_BREAK_VIEW,
    create_view: f::LAB_CREATE_VIEW,
    create_answered: f::LAB_CREATE_ANSWERED,
    break_answered: f::LAB_BREAK_ANSWERED,
    create_accept: f::LAB_CREATE_ACCEPT,
    break_accept: f::LAB_BREAK_ACCEPT,
    entry_f: f::CHEM_ENTRY,
    back: f::LAB_BACK,
    swap: f::LAB_SWAP_VIEW,
    short: SHORT_CHEMICALS,
    ask: ASK_CHEMICALS,
};

// --- Helpers: the game's idioms ------------------------------------------------------------------------------------

/// A control's flags with bit 1 (shown) set or cleared, as the game's `and ~2 | on << 1`.
fn show(h: &mut impl WorldHost, control: u32, on: bool) {
    let at = control.wrapping_add(0x48);
    let flags = h.read(at);
    h.write(at, flags & 0xffff_fffd | (u32::from(on) << 1));
}

/// Whether a control shows.
fn shown(h: &mut impl WorldHost, control: u32) -> bool {
    (h.read(control.wrapping_add(0x48)) >> 1) & 1 != 0
}

/// A control's flags without bit 2 (no highlight).
fn no_highlight(h: &mut impl WorldHost, control: u32) {
    let at = control.wrapping_add(0x48);
    let flags = h.read(at);
    h.write(at, flags & 0xffff_fffb);
}

fn server(h: &mut impl WorldHost) -> u32 {
    let m = h.read(APP_MANAGER);
    h.read(m.wrapping_add(8))
}

fn client(h: &mut impl WorldHost) -> u32 {
    let m = h.read(APP_MANAGER);
    h.read(m.wrapping_add(4))
}

/// The player's creature: GetPlayerCreatureId then GetCreatureByGameObjectID, both on the server app (read once).
fn player_creature(h: &mut impl WorldHost) -> u32 {
    let s = server(h);
    let id = h.call(c::PLAYER_CREATURE_ID, s, &[]);
    h.call(c::CREATURE_BY_ID, s, &[Arg::Int(id)])
}

/// The game sound `id` on the panel's manager.
fn sound(h: &mut impl WorldHost, p: u32, id: u32) {
    let m = h.read(p.wrapping_add(0x1c));
    h.call(c::PLAY_SOUND, m, &[Arg::Int(id)]);
}

/// A number's text as `CExoString(int)` makes it (`sprintf("%i")`).
pub fn int_text(v: u32) -> Vec<u8> {
    (v as i32).to_string().into_bytes()
}

/// `SetText(CExoString(n))` on text params.
fn set_number(h: &mut impl WorldHost, params: u32, n: u32) {
    h.call(c::SET_TEXT, params, &[Arg::Text(int_text(n))]);
}

/// `SetText(CExoString(""))` on text params.
fn set_empty(h: &mut impl WorldHost, params: u32) {
    h.call(c::SET_TEXT, params, &[Arg::Text(Vec::new())]);
}

/// Whether the screen's 2DA name is empty: a null buffer or a NUL first.
fn named_2da(h: &mut impl WorldHost, p: u32) -> bool {
    let text = h.read(p.wrapping_add(0x3ef0));
    text != 0 && h.read_byte(text) != 0
}

/// (`_ftol2_sse`) where the CRT found SSE2, as on every machine the game runs on
/// today: the x87 value stored as a double and `cvttsd2si`, a 32-bit truncation toward zero, 0x80000000 (the integer
/// indefinite) for NaN and out of range.
pub fn ftol2(x: f64) -> u32 {
    if x.is_nan() || x >= 2_147_483_648.0 || x <= -2_147_483_649.0 {
        return 0x8000_0000;
    }
    x.trunc() as i32 as u32
}

/// `fild qword [value:0]; fmul dword [ratio]` then `__ftol2`: the value times the ratio, truncated.
pub fn scaled(value: u32, ratio: u32) -> u32 {
    ftol2(f64::from(value) * f64::from(f32::from_bits(ratio)))
}

/// The message box of the in-game GUI (`GetInGameGui` + 0xa0).
fn message_box(h: &mut impl WorldHost) -> u32 {
    let app = client(h);
    let gui = h.call(c::IN_GAME_GUI, app, &[]);
    h.read(gui.wrapping_add(0xa0))
}

/// The box added on the GUI manager: AddPanel(box, 1, 1) on `GetSWGuiManager`.
fn add_box(h: &mut impl WorldHost, message_box: u32) {
    let app = client(h);
    let m = h.call(c::GUI_MANAGER, app, &[]);
    h.call(c::ADD_PANEL, m, &[Arg::Int(message_box), Arg::Int(1), Arg::Int(1)]);
}

/// : the two colours' twelve bytes each, from their globals (the first argument the one
/// pushed last).
fn box_colours(h: &mut impl WorldHost, message_box: u32, first: u32, second: u32) {
    let mut args = Vec::new();
    for g in [first, second] {
        for i in 0..3 {
            args.push(Arg::Int(h.read(g + 4 * i)));
        }
    }
    h.call(c::BOX_COLOURS, message_box, &args);
}

// --- The small handlers -------------------------------------------------------------------------------------------

pub fn accept(h: &mut impl WorldHost, l: &Layout, p: u32) {
    if h.read(p.wrapping_add(l.view)) != 0 {
        let e = h.call(c::LIST_SELECTED, p.wrapping_add(l.create_list), &[]);
        if e != 0 {
            h.call(l.create_accept, p, &[Arg::Int(e)]);
        }
    } else {
        let e = h.call(c::LIST_SELECTED, p.wrapping_add(l.break_list), &[]);
        if e != 0 {
            h.call(l.break_accept, p, &[Arg::Int(e)]);
        }
    }
}

pub fn show_stock(h: &mut impl WorldHost, l: &Layout, p: u32) {
    let s = server(h);
    let id = h.read(p.wrapping_add(l.creature));
    let creature = h.call(c::CREATURE_BY_ID, s, &[Arg::Int(id)]);
    if creature != 0 {
        let n = h.call(l.get_stock, creature, &[]);
        h.write(p.wrapping_add(l.stock), n);
        let n = h.read(p.wrapping_add(l.stock));
        set_number(h, p.wrapping_add(l.credits_text), n);
    }
}

pub fn back(h: &mut impl WorldHost, p: u32) {
    let selection = h.read(p.wrapping_add(0x3eec));
    if selection != 0 {
        if h.read(selection.wrapping_add(0x18cc)) != 0 {
            h.call(VIRTUAL | 0x3c, selection, &[Arg::Int(0x28), Arg::Int(1)]);
        } else {
            sound(h, p, 0);
        }
    } else {
        sound(h, p, 0);
    }
    h.call(c::TO_DESTROY, p, &[Arg::Int(0)]);
    let m = h.read(p.wrapping_add(0x1c));
    h.call(c::POP_MODAL, m, &[]);
}

pub fn lab_back(h: &mut impl WorldHost) {
    let app = client(h);
    let gui = h.call(c::IN_GAME_GUI, app, &[]);
    h.call(c::CLOSE_STORE, gui, &[]);
}

pub fn category_clicked(h: &mut impl WorldHost, l: &Layout, p: u32, control: u32) {
    if h.read(p.wrapping_add(l.view)) == 0 || control == 0 {
        return;
    }
    let v = h.read(control.wrapping_add(0x5c));
    h.write(p.wrapping_add(l.category), v);
    h.call(l.colour_categories, p, &[]);
    h.call(l.recipes, p, &[]);
}

pub fn filter_clicked(h: &mut impl WorldHost, p: u32, control: u32) {
    if h.read(p.wrapping_add(WORKBENCH.view)) != 0 || control == 0 {
        return;
    }
    let v = h.read(control.wrapping_add(0x5c));
    h.write(p.wrapping_add(0x3ee8), v);
    h.call(f::COLOUR_FILTERS, p, &[]);
    h.call(f::BREAK_LIST, p, &[]);
}

pub fn colour_filters(h: &mut impl WorldHost, p: u32) {
    for i in 0..5u32 {
        let b = p.wrapping_add(0x1e64 + i * 0x1d0);
        let colour = if h.read(b.wrapping_add(0x5c)) == h.read(p.wrapping_add(0x3ee8)) { CHOSEN } else { ACCENT };
        h.call(c::SET_DEFAULT_COLOR, b.wrapping_add(0x178), &[Arg::Int(colour)]);
    }
}

pub fn colour_categories(h: &mut impl WorldHost, l: &Layout, p: u32) {
    for i in 0..l.category_count {
        let b = p.wrapping_add(l.categories + i * 0x1d0);
        let colour = if h.read(b.wrapping_add(0x5c)) == h.read(p.wrapping_add(l.category)) { CHOSEN } else { ACCENT };
        h.call(c::SET_DEFAULT_COLOR, b.wrapping_add(0x178), &[Arg::Int(colour)]);
    }
}

pub fn swap_view(h: &mut impl WorldHost, l: &Layout, p: u32) {
    let v = u32::from(h.read(p.wrapping_add(l.flip)) == 0);
    h.write(p.wrapping_add(l.flip), v);
    sound(h, p, 0);
    if shown(h, p.wrapping_add(l.create_list)) {
        h.call(l.break_view, p, &[]);
    } else {
        h.call(l.create_view, p, &[]);
    }
}

pub fn answered(h: &mut impl WorldHost, p: u32, entry: u32, then: u32) {
    let app = client(h);
    let gui = h.call(c::IN_GAME_GUI, app, &[]);
    let message_box = h.read(gui.wrapping_add(0xa0));
    if h.read(message_box.wrapping_add(0x68)) & 1 == 0 {
        return;
    }
    let s = server(h);
    let id = h.read(entry.wrapping_add(0x1d0));
    let id = h.call(c::CLIENT_TO_SERVER, s, &[Arg::Int(id)]);
    let s = server(h);
    let item = h.call(c::ITEM_BY_ID, s, &[Arg::Int(id)]);
    if item != 0 {
        h.call(then, p, &[Arg::Int(item)]);
    }
}

pub fn create_answered(h: &mut impl WorldHost, l: &Layout, p: u32, entry: u32) {
    answered(h, p, entry, l.create_f);
}

pub fn break_answered(h: &mut impl WorldHost, l: &Layout, p: u32, entry: u32) {
    answered(h, p, entry, l.break_down_f);
}

pub fn value(h: &mut impl WorldHost, l: &Layout, item: u32) -> u32 {
    if item == 0 {
        return 0;
    }
    let div = |v: u32| if l.lab { v >> 1 } else { v / 0x14 };
    if div(h.call(c::COST, item, &[])) == 0 {
        return 1;
    }
    div(h.call(c::COST, item, &[]))
}

// --- The views, the keys, the creation and the break down ---------------------------------------------------------

const TITLE_TEXT: u32 = 0x2c3c;
const RELATEDSKILL: u32 = 0x2ddc;
const RELATEDSKILL_TEXT: u32 = 0x2ecc;
const ACCEPT_TEXT: u32 = 0x115c;
const EXAMINE_TEXT: u32 = 0x14fc;
const COST_TEXT: u32 = 0xbb4;
const COST_VALUE_TEXT: u32 = 0xcfc;
const STOCK_VALUE_TEXT: u32 = 0xf8c;
const BAR2: u32 = 0x28bc;
const BAR3: u32 = 0x2a04;
const FILTERS: u32 = 0x1e64;
const BTN_ACCEPT: u32 = 0xfe4;
const BTN_CANCEL: u32 = 0x11b4;
const BTN_EXAMINE: u32 = 0x1384;

pub const BREAK_STRREFS: [u32; 7] = [0x1c2e1, 0x1c2e2, 0xbcf7, 0x1c2e3, 0xbcfc, 0xbcf7, 0x1c2e3];
pub const CREATE_STRREFS: [u32; 7] = [0x1b3d6, 0xbcfb, 0xbcf5, 0xbcf8, 0xbcfb, 0xbcf5, 0xbcf8];
/// The key glyphs both views put on Accept ('a') and Examine ('x'), and the lab station's Cancel ('b').
pub const KEY_ACCEPT: u32 = 0x61;
pub const KEY_EXAMINE: u32 = 0x78;
pub const KEY_CANCEL: u32 = 0x62;

pub fn view(h: &mut impl WorldHost, p: u32, create: bool) {
    let at = |o: u32| p.wrapping_add(o);
    let s = if create { CREATE_STRREFS } else { BREAK_STRREFS };
    h.write(at(WORKBENCH.view), u32::from(create));
    show(h, at(WORKBENCH.break_list), !create);
    show(h, at(WORKBENCH.create_list), create);
    show(h, at(RELATEDSKILL), create);
    if create {
        set_empty(h, at(RELATEDSKILL_TEXT));
    }
    h.call(c::SET_STRREF, at(TITLE_TEXT), &[Arg::Int(s[0])]);
    show(h, at(WORKBENCH.desc_inv), !create);
    show(h, at(WORKBENCH.desc), create);
    for i in 0..5 {
        show(h, at(WORKBENCH.categories + i * 0x1d0), create);
    }
    for i in 0..5 {
        show(h, at(FILTERS + i * 0x1d0), !create);
    }
    h.call(c::SET_STRREF, at(ACCEPT_TEXT), &[Arg::Int(s[1])]);
    h.call(c::SET_STRREF, at(EXAMINE_TEXT), &[Arg::Int(s[2])]);
    show(h, at(BAR2), create);
    show(h, at(BAR3), create);
    h.call(c::SET_STRREF, at(COST_TEXT), &[Arg::Int(s[3])]);
    h.call(c::SET_STRREF, at(0x2bc), &[Arg::Int(s[4])]);
    h.call(c::SET_STRREF, at(0x7dc), &[Arg::Int(s[5])]);
    h.call(c::SET_STRREF, at(COST_TEXT), &[Arg::Int(s[6])]);
    let list = if create { WORKBENCH.create_list } else { WORKBENCH.break_list };
    h.call(VIRTUAL | 8, p, &[Arg::Int(at(list)), Arg::Int(0)]);
    h.call(if create { f::FILL_CREATE } else { f::BREAK_LIST }, p, &[]);
    h.call(c::GLYPH, 0, &[Arg::Int(at(BTN_ACCEPT)), Arg::Int(KEY_ACCEPT)]);
    h.call(c::GLYPH, 0, &[Arg::Int(at(BTN_EXAMINE)), Arg::Int(KEY_EXAMINE)]);
}

pub fn break_view(h: &mut impl WorldHost, p: u32) {
    view(h, p, false);
}

pub fn create_view(h: &mut impl WorldHost, p: u32) {
    view(h, p, true);
}

pub fn input(h: &mut impl WorldHost, l: &Layout, p: u32, event: u32, down: u32) {
    h.call(c::HANDLE_INPUT, p, &[Arg::Int(event), Arg::Int(down)]);
    if down == 0 {
        return;
    }
    match event {
        0x28 | 0x2e => {
            h.call(l.back, p, &[Arg::Int(0)]);
        }
        0x29 => {
            h.call(l.swap, p, &[Arg::Int(0)]);
        }
        0x2f | 0x30 => {
            let d: i32 = if event != 0x2f { 1 } else { -1 };
            if l.lab || h.read(p.wrapping_add(l.view)) != 0 {
                let v = h.read(p.wrapping_add(l.category)) as i32;
                let n = if l.lab { v.wrapping_add(d).wrapping_add(4).wrapping_rem(4) } else { v.wrapping_add(d).wrapping_add(5).wrapping_rem(5) };
                h.write(p.wrapping_add(l.category), n as u32);
                h.call(l.colour_categories, p, &[]);
                h.call(l.recipes, p, &[]);
            } else {
                let v = h.read(p.wrapping_add(0x3ee8)) as i32;
                h.write(p.wrapping_add(0x3ee8), v.wrapping_add(d).wrapping_add(5).wrapping_rem(5) as u32);
                h.call(f::COLOUR_FILTERS, p, &[]);
                h.call(f::BREAK_LIST, p, &[]);
            }
        }
        0x39 | 0x3a => {
            let list = if h.read(p.wrapping_add(l.view)) != 0 { l.desc } else { l.desc_inv };
            let key = if event == 0x39 { 0x31 } else { 0x32 };
            h.call(VIRTUAL | 0x3c, p.wrapping_add(list), &[Arg::Int(key), Arg::Int(1)]);
        }
        _ => {}
    }
}

/// The list's selection after a change: the selected index kept, or the last entry when it
/// is past the count, as SetSelectedControl(index, 0).
fn keep_selection(h: &mut impl WorldHost, list: u32, index: i32) {
    let count = h.read(list.wrapping_add(0x2b0)) as i32;
    let index = if index >= count { count.wrapping_sub(1) } else { index };
    h.call(c::LIST_SELECT, list, &[Arg::Int(index as u32), Arg::Int(0)]);
}

pub fn create(h: &mut impl WorldHost, l: &Layout, p: u32, item: u32) {
    let creature = player_creature(h);
    if creature == 0 {
        return;
    }
    let repository = h.call(c::REPOSITORY, creature, &[Arg::Int(1)]);
    if repository == 0 || item == 0 {
        return;
    }
    sound(h, p, 9);
    let v = h.call(l.value, p, &[Arg::Int(item)]);
    let stock = h.read(p.wrapping_add(l.stock)).wrapping_sub(v);
    h.write(p.wrapping_add(l.stock), stock);
    let stock = h.read(p.wrapping_add(l.stock));
    h.call(l.set_stock, creature, &[Arg::Int(stock)]);
    let block = h.call(c::NEW, 0, &[Arg::Int(SIZE_ITEM)]);
    let made = if block != 0 { h.call(c::ITEM, block, &[Arg::Int(INVALID)]) } else { 0 };
    h.call(c::COPY_ITEM, made, &[Arg::Int(item)]);
    let store = h.read(p.wrapping_add(l.store));
    let store_id = h.read(store.wrapping_add(4));
    h.call(c::ACQUIRE, creature, &[Arg::Int(made), Arg::Int(store_id), Arg::Int(INVALID), Arg::Int(1)]);
    let list = p.wrapping_add(l.create_list);
    let index = h.read_word(list.wrapping_add(0x2d6)) as i16 as i32;
    keep_selection(h, list, index);
    let stock = h.read(p.wrapping_add(l.stock));
    set_number(h, p.wrapping_add(l.credits_text), stock);
}

pub fn break_down(h: &mut impl WorldHost, l: &Layout, p: u32, item: u32) {
    let creature = player_creature(h);
    if item == 0 || creature == 0 {
        return;
    }
    let repository = h.call(c::REPOSITORY, creature, &[Arg::Int(1)]);
    if repository == 0 || item == 0 {
        return;
    }
    sound(h, p, 0xb);
    let v = h.call(l.value, p, &[Arg::Int(item)]);
    let ratio = h.read(p.wrapping_add(l.ratio));
    let pays = if (scaled(v, ratio) as i32) < 1 {
        1
    } else {
        let v = h.call(l.value, p, &[Arg::Int(item)]);
        let ratio = h.read(p.wrapping_add(l.ratio));
        scaled(v, ratio)
    };
    let stock = h.read(p.wrapping_add(l.stock)).wrapping_add(pays);
    h.write(p.wrapping_add(l.stock), stock);
    let stock = h.read(p.wrapping_add(l.stock));
    h.call(l.set_stock, creature, &[Arg::Int(stock)]);
    if (h.read(item.wrapping_add(0x2cc)) as i32) > 1 {
        h.call(c::SPLIT, item, &[Arg::Int(1)]);
    } else {
        h.call(c::REMOVE_ITEM, repository, &[Arg::Int(item)]);
    }
    let list = p.wrapping_add(l.break_list);
    let index = h.read_word(list.wrapping_add(0x2d6)) as i16 as i32;
    h.call(l.break_list_f, p, &[]);
    keep_selection(h, list, index);
    let stock = h.read(p.wrapping_add(l.stock));
    set_number(h, p.wrapping_add(l.credits_text), stock);
}

const DESC_LABEL: u32 = 0x97c;
const RANALOG_WORKBENCH: u32 = 0x3214;
const RANALOG_LAB: u32 = 0x2734;

pub fn description_box(h: &mut impl WorldHost, l: &Layout, p: u32, text: &[u8]) {
    let at = |o: u32| p.wrapping_add(o);
    let create = if l.lab { shown(h, at(l.create_list)) } else { h.read(at(l.view)) != 0 };
    let list = at(if create { l.desc } else { l.desc_inv });
    h.call(c::SET_TEXT, at(DESC_LABEL + 0xf0), &[Arg::Text(text.to_vec())]);
    h.call(c::LIST_CLEAR, list, &[]);
    let mut rect = [0u32; 4];
    for (i, r) in rect.iter_mut().enumerate() {
        *r = h.read(at(DESC_LABEL + 4 + 4 * i as u32));
    }
    rect[3] = if !text.is_empty() { h.call(VIRTUAL | 8, at(DESC_LABEL + 0xd8), &[]) } else { h.call(c::TEXT_HEIGHT_EMPTY, at(DESC_LABEL + 0xd8), &[]) };
    h.call(VIRTUAL | 4, at(DESC_LABEL), &[Arg::Floats(rect.to_vec())]);
    h.call(c::LIST_ADD, list, &[Arg::Int(at(DESC_LABEL)), Arg::Int(1), Arg::Int(0), Arg::Int(0), Arg::Int(0)]);
    h.call(c::LIST_SELECT_CONTROL, list, &[Arg::Int(at(DESC_LABEL)), Arg::Int(0)]);
    let overflows = h.call(c::LIST_OVERFLOWS, if l.lab { at(l.desc) } else { list }, &[]);
    show(h, at(if l.lab { RANALOG_LAB } else { RANALOG_WORKBENCH }), overflows & 1 != 0);
}

pub fn create_accept(h: &mut impl WorldHost, l: &Layout, p: u32, entry: u32) {
    if h.read(entry.wrapping_add(0x50)) == 0 {
        return;
    }
    if h.read(entry.wrapping_add(0x4c)) != 0 {
        sound(h, p, 0);
    }
    if h.read(entry.wrapping_add(0x3b4)) == 0 {
        let b = message_box(h);
        h.call(c::ALLOW_CANCEL, b, &[Arg::Int(0)]);
        h.call(c::SET_CALLBACK, b, &[Arg::Int(0), Arg::Int(0), Arg::Int(0)]);
        box_colours(h, b, ACCENT_DARK, CHOSEN);
        h.call(VIRTUAL | 0x70, b, &[Arg::Int(SKILL_TOO_LOW)]);
        add_box(h, b);
        return;
    }
    let id = h.read(entry.wrapping_add(0x1d0));
    let s = server(h);
    let s2 = server(h);
    let id = h.call(c::CLIENT_TO_SERVER, s, &[Arg::Int(id)]);
    let item = h.call(c::ITEM_BY_ID, s2, &[Arg::Int(id)]);
    if item == 0 {
        return;
    }
    let v = h.call(l.value, p, &[Arg::Int(item)]);
    if h.read(p.wrapping_add(l.stock)) < v {
        let b = message_box(h);
        h.call(c::ALLOW_CANCEL, b, &[Arg::Int(0)]);
        if l.lab {
            h.call(c::SET_CALLBACK, b, &[Arg::Int(0), Arg::Int(0), Arg::Int(0)]);
            h.call(VIRTUAL | 0x70, b, &[Arg::Int(l.short)]);
            box_colours(h, b, ACCENT_DARK, CHOSEN);
        } else {
            h.call(VIRTUAL | 0x70, b, &[Arg::Int(l.short)]);
            box_colours(h, b, ACCENT_DARK, CHOSEN);
            h.call(c::SET_CALLBACK, b, &[Arg::Int(0), Arg::Int(0), Arg::Int(0)]);
        }
        add_box(h, b);
        return;
    }
    let creature = player_creature(h);
    let limit = if creature != 0 {
        let stats = h.read(creature.wrapping_add(0x1198));
        (h.call(c::LEVEL, stats, &[Arg::Int(0)]) & 0xff).wrapping_mul(0x32)
    } else {
        0x32
    };
    let v = h.call(l.value, p, &[Arg::Int(item)]);
    if v <= limit {
        h.call(l.create_f, p, &[Arg::Int(item)]);
        return;
    }
    let b = message_box(h);
    let tlk = h.read(TLK);
    h.call(c::CUSTOM_TOKEN, tlk, &[Arg::Int(0), Arg::Text(int_text(limit))]);
    let sw_tlk = h.read(SW_TLK);
    let (_, question) = h.call_string(c::TOKEN_STRING, sw_tlk, &[Arg::Local, Arg::Int(l.ask), Arg::Int(0), Arg::Int(0), Arg::Int(0)]);
    h.call(c::ALLOW_CANCEL, b, &[Arg::Int(1)]);
    h.call(VIRTUAL | 0x74, b, &[Arg::Text(question)]);
    if l.lab {
        h.call(c::SET_CALLBACK, b, &[Arg::Int(p), Arg::Int(l.create_answered), Arg::Int(entry)]);
        box_colours(h, b, ACCENT_DARK, CHOSEN);
    } else {
        box_colours(h, b, ACCENT_DARK, CHOSEN);
        h.call(c::SET_CALLBACK, b, &[Arg::Int(p), Arg::Int(l.create_answered), Arg::Int(entry)]);
    }
    add_box(h, b);
}

// --- The lists ----------------------------------------------------------------------------------------------------

/// The C2DA a list or an entry reads: the screen's own (`global`, CSWRules' CTwoDimArrays itemcreate.2da
/// for the break down list,...) when the screen names no 2da, else a C2DA made for `name` (allocator(0x54)
/// C2DA::C2DA(resref, 0), Load2DArray, which the caller unloads and deletes). Returns (the C2DA, made here).
fn table(h: &mut impl WorldHost, p: u32, global: u32, name: Option<&[u8]>) -> (u32, bool) {
    if !named_2da(h, p) {
        let rules = h.read(RULES);
        let two_das = h.read(rules.wrapping_add(0x130));
        return (h.read(two_das.wrapping_add(global)), false);
    }
    let block = h.call(c::NEW, 0, &[Arg::Int(SIZE_C2DA)]);
    let c2da = if block != 0 {
        let name = match name {
            Some(n) => n.to_vec(),
            None => h.text(p.wrapping_add(0x3ef0)),
        };
        h.call(c::C2DA_CTOR, block, &[Arg::ResRef(resref(&name)), Arg::Int(0)])
    } else {
        0
    };
    h.call(c::C2DA_LOAD, c2da, &[]);
    (c2da, true)
}

/// A made C2DA unloaded and deleted, when the screen names a 2da.
fn drop_table(h: &mut impl WorldHost, p: u32, c2da: u32) {
    if !named_2da(h, p) {
        return;
    }
    h.call(c::C2DA_UNLOAD, c2da, &[]);
    if c2da != 0 {
        h.call(VIRTUAL, c2da, &[Arg::Int(1)]);
    }
}

/// A CResRef made from a text: up to 16 bytes, lowercased (the CRT's
/// `tolower` in the C locale: A to Z), zero padded.
pub fn resref(text: &[u8]) -> [u8; 16] {
    let mut r = [0u8; 16];
    for (o, &b) in r.iter_mut().zip(text.iter().take_while(|&&b| b != 0)) {
        *o = b.to_ascii_lowercase();
    }
    r
}

/// C2DA::GetINTEntry(row, &column, &out) by name: (found, the out int after the call; `out` is what it was before).
fn int_entry(h: &mut impl WorldHost, c2da: u32, row: u32, column: &[u8], out: u32) -> (bool, u32) {
    let mut v = out;
    let found = h.call_out(c::INT_ENTRY, c2da, &[Arg::Int(row), Arg::Text(column.to_vec()), Arg::Local], &mut v);
    (found & 0xff != 0, v)
}

/// C2DA::GetCExoStringEntry(row, &column, &out) by name, into `out` (the callee assigns the cell, `****` as "", or the
/// table's default outside it): whether it found a cell with text.
fn string_entry(h: &mut impl WorldHost, c2da: u32, row: u32, column: &[u8], out: &mut ExoString) -> bool {
    let (found, text) = h.call_string(c::STRING_ENTRY, c2da, &[Arg::Int(row), Arg::Text(column.to_vec()), Arg::Local]);
    out.assign_cstr(Some(&text));
    found & 0xff != 0
}

fn add_entry(h: &mut impl WorldHost, l: &Layout, p: u32, list: &mut Vec<u32>, id: u32, flag: u32, tag: &[u8]) {
    let mut added = 0;
    h.call_out(l.entry_f, p, &[Arg::Local, Arg::Local, Arg::Int(id), Arg::Int(flag), Arg::Text(tag.to_vec())], &mut added);
    if added != 0 {
        list.push(added);
    }
}

/// A list builder's end: on the list box, then while it shows, its first entry selected or
/// for an empty list, -1 and the cost and stock values and the description label's text emptied.
fn list_done(h: &mut impl WorldHost, l: &Layout, p: u32, list_box: u32, list: &[u32]) {
    let at = |o: u32| p.wrapping_add(o);
    h.call(c::LIST_ITEMS, at(list_box), &[Arg::Floats(list.to_vec()), Arg::Int(0), Arg::Int(1), Arg::Int(0)]);
    if !shown(h, at(list_box)) {
        return;
    }
    if !list.is_empty() {
        h.call(c::LIST_SELECT, at(list_box), &[Arg::Int(0), Arg::Int(0)]);
        return;
    }
    h.call(c::LIST_SELECT, at(list_box), &[Arg::Int(0xffff_ffff), Arg::Int(0)]);
    let (cost, stock) = if l.lab { (0x244c, 0x26dc) } else { (COST_VALUE_TEXT, STOCK_VALUE_TEXT) };
    set_empty(h, at(cost));
    set_empty(h, at(stock));
    set_empty(h, at(DESC_LABEL + 0xf0));
}

fn listed(l: &Layout) -> u32 {
    if l.lab { 0x33e8 } else { 0x3ec8 }
}

pub fn fill_create(h: &mut impl WorldHost, l: &Layout, p: u32) {
    let store = h.read(p.wrapping_add(l.store));
    let repository = h.read(store.wrapping_add(0x270));
    let mut list = Vec::new();
    let n = h.read(repository.wrapping_add(0x10));
    let mut i = n.wrapping_sub(1);
    while i != 0xffff_ffff {
        let item = h.call(c::ITEM_AT, repository, &[Arg::Int(i)]);
        if item != 0 && h.read(item.wrapping_add(0x10c)) == 0 {
            let tag = h.text(item.wrapping_add(0x28));
            let id = h.read(item.wrapping_add(0x14));
            add_entry(h, l, p, &mut list, id, 0, &tag);
        }
        i = i.wrapping_sub(1);
    }
    list_done(h, l, p, l.create_list, &list);
    h.write(p.wrapping_add(listed(l)), 0);
}

/// The filter's usable test: the client creature's, then the creature's (item
/// 0, 1).
fn usable(h: &mut impl WorldHost, creature: u32, item: u32, n: u32) -> bool {
    let cc = h.call(c::CLIENT_CREATURE, creature, &[]);
    h.call(c::CLIENT_USABLE, cc, &[Arg::Int(item), Arg::Int(n), Arg::Int(0xff)]) != 0 && h.call(c::USABLE_NOW, creature, &[Arg::Int(item), Arg::Int(0), Arg::Int(1)]) != 0
}

pub fn filter(h: &mut impl WorldHost, p: u32, item: u32, creature: u32, n: u32) -> u32 {
    if item == 0 || creature == 0 {
        return 0;
    }
    let mut keep = 0;
    match h.read(p.wrapping_add(0x3ee8)) {
        0 => keep = 1,
        mode @ (1 | 2) => {
            if h.call(c::BASE_ITEM, item, &[]) != 0 {
                let mask = if mode == 1 { 0x30 } else { 0x78b };
                let base = h.call(c::BASE_ITEM, item, &[]);
                keep = u32::from(h.read(base.wrapping_add(4)) & mask != 0);
            }
        }
        3 => {
            if h.call(c::CLIENT_CREATURE, creature, &[]) != 0 {
                keep = u32::from(usable(h, creature, item, n));
            }
        }
        4 => {
            keep = 1;
            if h.call(c::BASE_ITEM, item, &[]) != 0 {
                let base = h.call(c::BASE_ITEM, item, &[]);
                if h.read_byte(base.wrapping_add(0xac)) == 0x18 {
                    keep = 0;
                }
                let base = h.call(c::BASE_ITEM, item, &[]);
                if h.read(base.wrapping_add(4)) != 0 {
                    keep = 0;
                }
            }
            if h.call(c::CLIENT_CREATURE, creature, &[]) != 0 && usable(h, creature, item, n) {
                keep = 0;
            }
        }
        _ => keep = 0,
    }
    if h.call(c::COST, item, &[]) == 0 {
        keep = 0;
    }
    keep
}

pub fn break_list(h: &mut impl WorldHost, p: u32) {
    let l = &WORKBENCH;
    let s = server(h);
    let id = h.read(p.wrapping_add(l.creature));
    let creature = h.call(c::CREATURE_BY_ID, s, &[Arg::Int(id)]);
    let (c2da, _) = table(h, p, 0x140, Some(b"tutchemcreate"));
    if c2da == 0 {
        return;
    }
    let repository = if creature != 0 { h.call(c::REPOSITORY, creature, &[Arg::Int(1)]) } else { 0 };
    let mut list = Vec::new();
    let mut label = ExoString::new();
    let mut i = 0u32;
    while i < h.read(repository.wrapping_add(0x10)) {
        let item = h.call(c::ITEM_AT, repository, &[Arg::Int(i)]);
        let mut excluded = false;
        let mut r = 0i32;
        while r < h.read(c2da.wrapping_add(0x24)) as i32 {
            string_entry(h, c2da, r as u32, b"label", &mut label);
            let tag = h.text(item.wrapping_add(0x28));
            let mut t = ExoString::new();
            t.assign_cstr(Some(&tag));
            if t.eq_exo(&label) {
                excluded = true;
            }
            r += 1;
        }
        if item != 0 && h.read(item.wrapping_add(0x10c)) == 0 && !excluded && h.call(f::FILTER, p, &[Arg::Int(item), Arg::Int(creature), Arg::Int(0)]) != 0 {
            let id = h.read(item.wrapping_add(0x14));
            add_entry(h, l, p, &mut list, id, 1, b"");
        }
        i += 1;
    }
    list_done(h, l, p, l.break_list, &list);
    drop_table(h, p, c2da);
    h.write(p.wrapping_add(listed(l)), 0);
}

pub fn recipes(h: &mut impl WorldHost, p: u32) {
    let l = &WORKBENCH;
    let store = h.read(p.wrapping_add(l.store));
    let repository = h.read(store.wrapping_add(0x270));
    let creature = player_creature(h);
    let (c2da, named) = table(h, p, 0x13c, None);
    if named {
        h.call(f::COLOUR_CATEGORIES, p, &[]);
    }
    if c2da == 0 {
        return;
    }
    let mut i = 0i32;
    while i < h.read(repository.wrapping_add(0x10)) as i32 {
        let item = h.call(c::ITEM_AT, repository, &[Arg::Int(i as u32)]);
        if item != 0 {
            h.call(VIRTUAL, item, &[Arg::Int(1)]);
        }
        i += 1;
    }
    h.call(c::REPOSITORY_CLEAR, repository, &[]);
    let mut label = ExoString::new();
    let stats = h.read(creature.wrapping_add(0x1198));
    let level = h.call(c::LEVEL, stats, &[Arg::Int(0)]) & 0xff;
    let stats = h.read(creature.wrapping_add(0x1198));
    let alignment = h.read_word(stats.wrapping_add(0x18a)) as i16;
    let class: u32 = if alignment <= 0x28 {
        3
    } else if alignment >= 0x3c {
        2
    } else {
        1
    };
    let mut row = 0i32;
    let (mut group, mut skill, mut min_level, mut align, mut base_skill) = (0u32, 0u32, 0u32, 0u32, 0u32);
    while row < h.read(c2da.wrapping_add(0x24)) as i32 {
        let r = row as u32;
        let (found, v) = int_entry(h, c2da, r, b"group", group);
        group = v;
        if !found {
            return;
        }
        let (found, v) = int_entry(h, c2da, r, b"skill", skill);
        skill = v;
        if !found {
            return;
        }
        let (found, v) = int_entry(h, c2da, r, b"level", min_level);
        min_level = v;
        if !found {
            return;
        }
        let (found, v) = int_entry(h, c2da, r, b"align", align);
        align = v;
        if !found {
            return;
        }
        let (found, v) = int_entry(h, c2da, r, b"base_skill", base_skill);
        base_skill = v;
        if !found {
            return;
        }
        let stats = h.read(creature.wrapping_add(0x1198));
        let rank = h.call(c::SKILL_RANK, stats, &[Arg::Int(base_skill & 0xff), Arg::Int(0), Arg::Int(0)]) as u8 as i8 as i32;
        let kept = (skill as i32) <= rank + 8
            && group == h.read(p.wrapping_add(l.category))
            && (min_level == 0 || (level as i32) >= min_level as i32)
            && (align == 0 || class == align);
        if kept {
            let block = h.call(c::NEW, 0, &[Arg::Int(SIZE_ITEM)]);
            let item = if block != 0 { h.call(c::ITEM, block, &[Arg::Int(INVALID)]) } else { 0 };
            string_entry(h, c2da, r, b"label", &mut label);
            let name = resref(label.cstr());
            if h.call(c::LOAD_TEMPLATE, item, &[Arg::ResRef(name)]) != 0 {
                let store = h.read(p.wrapping_add(l.store));
                h.call(c::STORE_ADD, store, &[Arg::Int(item), Arg::Int(1)]);
            }
        }
        row += 1;
    }
    drop_table(h, p, c2da);
    h.call(f::FILL_CREATE, p, &[]);
}

/// The entries' colours for (four colours by value: the borders, the text, the highlight borders...), as
/// globals in argument order: a locked recipe, a craftable one, a break down entry.
pub const LOCKED_COLOURS: [u32; 4] = [LOCKED, LOCKED, CHOSEN, CHOSEN];
pub const CRAFTABLE_COLOURS: [u32; 4] = [ACCENT_DARK, ACCENT, ACCENT, CHOSEN];
pub const BREAK_COLOURS: [u32; 4] = [ACCENT_DARK, ACCENT, CHOSEN, CHOSEN];

/// on an entry with four colours read from their globals (twelve DWORDs).
fn entry_colours(h: &mut impl WorldHost, e: u32, colours: [u32; 4]) {
    let mut args = Vec::new();
    for g in colours {
        for i in 0..3 {
            args.push(Arg::Int(h.read(g + 4 * i)));
        }
    }
    h.call(c::ENTRY_COLOURS, e, &args);
}

fn pooled_entry(h: &mut impl WorldHost, l: &Layout, p: u32, index: u32, flag: u32) -> u32 {
    let pool = p.wrapping_add(if flag != 0 { 0x78 } else { 0x6c });
    if (index as i32) < h.read(pool.wrapping_add(4)) as i32 {
        let data = h.read(pool);
        return h.read(data.wrapping_add(index.wrapping_mul(4)));
    }
    let block = h.call(c::NEW, 0, &[Arg::Int(SIZE_ENTRY)]);
    let e = if block != 0 { h.call(c::STORE_ENTRY, block, &[]) } else { 0 };
    h.call(c::ARRAY_ADD, pool, &[Arg::Int(e)]);
    h.write_byte(e.wrapping_add(0x58), 0xff);
    let list = if flag != 0 { l.break_list } else { l.create_list };
    let proto = h.read(p.wrapping_add(list + 0x2dc));
    let x = h.call(VIRTUAL | 0x58, proto, &[]);
    let list = p.wrapping_add(list);
    let width = h.read(list.wrapping_add(0x2a4)).wrapping_sub(u32::from(h.read_byte(list.wrapping_add(0x2d0))) << 1);
    h.call(VIRTUAL | 0xa0, e, &[Arg::Int(x.wrapping_add(0x160)), Arg::Int(x.wrapping_add(0x70)), Arg::Int(x.wrapping_add(0xe8)), Arg::Int(width)]);
    if l.lab {
        if flag != 0 {
            h.call(c::ADD_EVENT, e, &[Arg::Int(0x27), Arg::Int(p), Arg::Int(l.break_accept)]);
            h.call(c::ADD_EVENT, e, &[Arg::Int(0x2d), Arg::Int(p), Arg::Int(l.break_accept)]);
        } else {
            h.call(c::ADD_EVENT, e, &[Arg::Int(0x27), Arg::Int(p), Arg::Int(l.create_accept)]);
            h.call(c::ADD_EVENT, e, &[Arg::Int(0x2d), Arg::Int(p), Arg::Int(l.create_accept)]);
        }
        h.call(c::ADD_EVENT, e, &[Arg::Int(0), Arg::Int(p), Arg::Int(f::LAB_DESCRIBE)]);
    } else {
        h.call(c::ADD_EVENT, e, &[Arg::Int(0x27), Arg::Int(p), Arg::Int(if flag != 0 { l.break_accept } else { l.create_accept })]);
        h.call(c::ADD_EVENT, e, &[Arg::Int(0), Arg::Int(p), Arg::Int(f::DESCRIBE)]);
    }
    e
}

pub fn entry(h: &mut impl WorldHost, p: u32, index_at: u32, list_at: u32, id: u32, flag: u32, tag: &[u8]) -> u32 {
    let l = &WORKBENCH;
    let index = h.read(index_at);
    let e = pooled_entry(h, l, p, index, flag);
    if flag == 0 {
        let (c2da, _) = table(h, p, 0x13c, None);
        if c2da == 0 {
            return 0;
        }
        let tag = ExoString::from_cstr(Some(tag));
        let mut text = ExoString::new();
        let mut row: u32 = 0xffff_ffff;
        let mut r = 0i32;
        while r < h.read(c2da.wrapping_add(0x24)) as i32 {
            if !string_entry(h, c2da, r as u32, b"OverrideTag", &mut text) {
                text.assign_cstr(Some(b""));
            }
            if text.is_empty() && !string_entry(h, c2da, r as u32, b"label", &mut text) {
                return 0;
            }
            if text.compare_no_case(&tag) {
                row = r as u32;
                break;
            }
            r += 1;
        }
        if row != 0xffff_ffff {
            h.write(e.wrapping_add(0x3b0), row);
            let (found, base_skill) = int_entry(h, c2da, row, b"base_skill", 0xffff_ffff);
            if !found {
                return 0;
            }
            let (found, need) = int_entry(h, c2da, row, b"skill", 0xffff_ffff);
            if !found {
                return 0;
            }
            let creature = player_creature(h);
            let stats = h.read(creature.wrapping_add(0x1198));
            let rank = h.call(c::SKILL_RANK, stats, &[Arg::Int(base_skill & 0xff), Arg::Int(0), Arg::Int(0)]) as u8 as i8 as i32;
            if need as i32 > rank {
                entry_colours(h, e, LOCKED_COLOURS);
                h.write(e.wrapping_add(0x3b4), 0);
            } else {
                entry_colours(h, e, CRAFTABLE_COLOURS);
                h.write(e.wrapping_add(0x3b4), 1);
            }
        }
        drop_table(h, p, c2da);
    } else {
        entry_colours(h, e, BREAK_COLOURS);
    }
    h.call(c::ENTRY_FILL, e, &[Arg::Int(id), Arg::Int(0), Arg::Int(0xffff_ffff)]);
    h.call(VIRTUAL | 0x40, e, &[Arg::Int(0)]);
    h.call(c::ARRAY_ADD, list_at, &[Arg::Int(e)]);
    let index = h.read(index_at);
    h.write(index_at, index.wrapping_add(1));
    0
}

// --- The focused entry --------------------------------------------------------------------------------------------

/// A skills.2da row's name: CSWClass::GetNameText(&out) on CSWRules' skill array at the
/// skill's low word.
fn skill_name(h: &mut impl WorldHost, skill: u32) -> ExoString {
    let rules = h.read(RULES);
    let row = (skill & 0xffff).wrapping_shl(5).wrapping_add(h.read(rules.wrapping_add(0x12c)));
    let (_, text) = h.call_string(c::NAME_TEXT, row, &[Arg::Local]);
    ExoString::from_cstr(Some(&text))
}

/// `a + b` for each piece in turn (CExoString's `operator+`).
fn concat(parts: &[&ExoString]) -> ExoString {
    let mut out = parts[0].concat(parts[1]);
    for p in &parts[2..] {
        out = out.concat(p);
    }
    out
}

fn stock_label(h: &mut impl WorldHost, l: &Layout, p: u32, repository: u32, item: u32) {
    let text = p.wrapping_add(if l.lab { 0x26dc } else { STOCK_VALUE_TEXT });
    if shown(h, p.wrapping_add(l.create_list)) && repository != 0 {
        let held = h.call(c::HELD, repository, &[Arg::Int(item)]);
        let mut worn = 0u32;
        for i in 0..3 {
            let app = client(h);
            let party = h.call(c::SW_PARTY, app, &[]);
            let character = h.call(c::CHARACTER, party, &[Arg::Int(i)]);
            if character != 0 {
                worn = h.call(c::WORN, character, &[Arg::Int(item)]).wrapping_add(worn);
            }
        }
        if held == 0xffff_ffff {
            set_number(h, text, INFINITE);
        } else {
            set_number(h, text, held.wrapping_add(worn));
        }
    } else if (h.read(item.wrapping_add(0x2c8)) >> 2) & 1 != 0 {
        h.call(c::SET_STRREF, text, &[Arg::Int(INFINITE)]);
    } else {
        let n = h.read(item.wrapping_add(0x2cc));
        set_number(h, text, n);
    }
}

fn parsed_description(h: &mut impl WorldHost, item: u32) -> ExoString {
    let (_, text) = h.call_string(c::DESCRIPTION, item, &[Arg::Local]);
    let mut desc = ExoString::from_cstr(Some(&text));
    let lt = desc.find_char(b'<', 0);
    let brace = desc.find_char(b'{', 0);
    if lt != -1 || brace != -2 {
        let app = client(h);
        let party = h.call(c::SW_PARTY, app, &[]);
        let pc = h.call(c::PLAYER_CHARACTER, party, &[]);
        let tlk = h.read(SW_TLK);
        h.write(tlk.wrapping_add(0x58), pc);
        let gender = h.call(c::GENDER, tlk, &[]);
        h.write_byte(tlk.wrapping_add(0x3c), gender as u8);
        let flags = h.read(tlk.wrapping_add(0x5c));
        h.write(tlk.wrapping_add(0x5c), flags & 0xffff_fffe | 1);
        let (_, parsed) = h.call_string(c::PARSE, tlk, &[Arg::Text(desc.text().to_vec())]);
        desc.assign_cstr(Some(&parsed));
    }
    desc
}

/// The requirement line before a recipe's description: the talk table's 0x1c2e5 (GetSimpleString), a newline, the skill's
/// name with " (" the skill needed ")", a newline, then the description.
fn with_requirement(h: &mut impl WorldHost, base_skill: u32, need: u32, desc: &ExoString) -> ExoString {
    let tlk = h.read(TLK);
    let (_, label) = h.call_string(c::SIMPLE_STRING, tlk, &[Arg::Local, Arg::Int(REQUIREMENT)]);
    let label = ExoString::from_cstr(Some(&label));
    let need = ExoString::from_int(need as i32);
    let close = ExoString::from_cstr(Some(b")"));
    let open = ExoString::from_cstr(Some(b" ("));
    let name = skill_name(h, base_skill);
    let line = concat(&[&name, &open, &need, &close]);
    let newline = ExoString::from_cstr(Some(b"\n"));
    concat(&[&label, &newline, &line, &newline, desc])
}

pub fn describe(h: &mut impl WorldHost, p: u32, entry: u32) {
    describe_in(h, &WORKBENCH, p, entry);
}

pub fn lab_describe(h: &mut impl WorldHost, p: u32, entry: u32) {
    describe_in(h, &LAB, p, entry);
}

fn describe_in(h: &mut impl WorldHost, l: &Layout, p: u32, entry: u32) {
    let at = |o: u32| p.wrapping_add(o);
    let (skill_text, cost_text, need_column) = if l.lab { (0xe44, 0x244c, &b"skillLevel"[..]) } else { (RELATEDSKILL_TEXT, COST_VALUE_TEXT, &b"skill"[..]) };
    let c2da = if l.lab {
        let rules = h.read(RULES);
        let two_das = h.read(rules.wrapping_add(0x130));
        h.read(two_das.wrapping_add(0x140))
    } else {
        table(h, p, 0x13c, None).0
    };
    let creature = player_creature(h);
    let repository = if creature != 0 { h.call(c::REPOSITORY, creature, &[Arg::Int(1)]) } else { 0 };
    if h.read(entry.wrapping_add(0x50)) != 0 {
        let id = h.read(entry.wrapping_add(0x1d0));
        let s = server(h);
        let s2 = server(h);
        let id = h.call(c::CLIENT_TO_SERVER, s, &[Arg::Int(id)]);
        let item = h.call(c::ITEM_BY_ID, s2, &[Arg::Int(id)]);
        if item != 0 {
            if shown(h, at(l.create_list)) {
                let v = h.call(l.value, p, &[Arg::Int(item)]);
                set_number(h, at(cost_text), v);
                let row = h.read(entry.wrapping_add(0x3b0));
                let (found, base_skill) = int_entry(h, c2da, row, b"base_skill", 0xffff_ffff);
                if !found {
                    return;
                }
                let creature = player_creature(h);
                let mut rank = -1i32;
                if creature != 0 {
                    let stats = h.read(creature.wrapping_add(0x1198));
                    rank = h.call(c::SKILL_RANK, stats, &[Arg::Int(base_skill & 0xff), Arg::Int(0), Arg::Int(0)]) as u8 as i8 as i32;
                }
                let name = skill_name(h, base_skill);
                let rank = ExoString::from_cstr(Some(&int_text(rank as u32)));
                let line = concat(&[&name, &ExoString::from_cstr(Some(b" (")), &rank, &ExoString::from_cstr(Some(b")"))]);
                h.call(c::SET_TEXT, at(skill_text), &[Arg::Text(line.text().to_vec())]);
                let colour = if h.read(entry.wrapping_add(0x3b4)) != 0 { ACCENT } else { RED };
                h.call(c::SET_COLOR, at(skill_text), &[Arg::Int(colour)]);
            } else {
                let ratio = h.read(at(l.ratio));
                let v = h.call(l.value, p, &[Arg::Int(item)]);
                let mut pays = scaled(v, ratio);
                if (pays as i32) <= 0 {
                    pays = 1;
                }
                set_number(h, at(cost_text), pays);
            }
            stock_label(h, l, p, repository, item);
            let mut desc = if l.lab {
                let (_, text) = h.call_string(c::DESCRIPTION, item, &[Arg::Local]);
                ExoString::from_cstr(Some(&text))
            } else {
                parsed_description(h, item)
            };
            if shown(h, at(l.create_list)) {
                let row = h.read(entry.wrapping_add(0x3b0));
                let (found, base_skill) = int_entry(h, c2da, row, b"base_skill", 0xffff_ffff);
                if !found {
                    return;
                }
                let (found, need) = int_entry(h, c2da, row, need_column, 0xffff_ffff);
                if !found {
                    return;
                }
                desc = with_requirement(h, base_skill, need, &desc);
            }
            h.call(if l.lab { f::LAB_DESCRIPTION_BOX } else { f::DESCRIPTION_BOX }, p, &[Arg::Text(desc.text().to_vec())]);
        }
    }
    if !l.lab {
        drop_table(h, p, c2da);
    }
}

// --- The lab station's own lists ----------------------------------------------------------------------------------

/// chemicalcreate.2da: CSWRules' CTwoDimArrays.
fn chemical_table(h: &mut impl WorldHost) -> u32 {
    let rules = h.read(RULES);
    let two_das = h.read(rules.wrapping_add(0x130));
    h.read(two_das.wrapping_add(0x140))
}

pub fn chem_recipes(h: &mut impl WorldHost, p: u32) {
    let l = &LAB;
    let store = h.read(p.wrapping_add(l.store));
    let repository = h.read(store.wrapping_add(0x270));
    let creature = player_creature(h);
    let c2da = chemical_table(h);
    let mut i = 0i32;
    while i < h.read(repository.wrapping_add(0x10)) as i32 {
        let item = h.call(c::ITEM_AT, repository, &[Arg::Int(i as u32)]);
        if item != 0 {
            h.call(VIRTUAL, item, &[Arg::Int(1)]);
        }
        i += 1;
    }
    h.call(c::REPOSITORY_CLEAR, repository, &[]);
    if c2da == 0 {
        return;
    }
    let mut label = ExoString::new();
    let (mut group, mut need, mut base_skill) = (0u32, 0u32, 0u32);
    let mut row = 0i32;
    while row < h.read(c2da.wrapping_add(0x24)) as i32 {
        let r = row as u32;
        let (found, v) = int_entry(h, c2da, r, b"group", group);
        group = v;
        if !found {
            return;
        }
        let (found, v) = int_entry(h, c2da, r, b"skillLevel", need);
        need = v;
        if !found {
            return;
        }
        let (found, v) = int_entry(h, c2da, r, b"base_skill", base_skill);
        base_skill = v;
        if !found {
            return;
        }
        let stats = h.read(creature.wrapping_add(0x1198));
        let rank = h.call(c::SKILL_RANK, stats, &[Arg::Int(base_skill & 0xff), Arg::Int(0), Arg::Int(0)]) as u8 as i8 as i32;
        if (need as i32) <= rank + 8 && group == h.read(p.wrapping_add(l.category)) {
            let block = h.call(c::NEW, 0, &[Arg::Int(SIZE_ITEM)]);
            let item = if block != 0 { h.call(c::ITEM, block, &[Arg::Int(INVALID)]) } else { 0 };
            string_entry(h, c2da, r, b"label", &mut label);
            let name = resref(label.cstr());
            h.call(c::LOAD_TEMPLATE, item, &[Arg::ResRef(name)]);
            let store = h.read(p.wrapping_add(l.store));
            h.call(c::STORE_ADD, store, &[Arg::Int(item), Arg::Int(1)]);
        }
        row += 1;
    }
    h.call(f::LAB_FILL_CREATE, p, &[]);
}

/// : the lab station's break down list, by the items' StorePanelSort: the
/// repository's items that are no plot items counted, then pass after pass over the repository, each pass listing the
/// items of the current sort (from 0) and finding the next larger one. An item is listed when it is no plot item, of
/// the pass's sort, costs something and its tag equals (CExoString's `==`) the `label` of a chemicalcreate.2da row
/// whose `group` is not 5: the first matching row decides, and the label is the one the callee left, kept across rows
/// and items. Each item of the sort counts toward the total whether listed or not. (break down flag 1, an
/// empty tag) makes the entries; then [`list_done`].
pub fn chem_break_list(h: &mut impl WorldHost, p: u32) {
    let l = &LAB;
    let s = server(h);
    let id = h.read(p.wrapping_add(l.creature));
    let creature = h.call(c::CREATURE_BY_ID, s, &[Arg::Int(id)]);
    let c2da = chemical_table(h);
    if c2da == 0 {
        return;
    }
    let repository = if creature != 0 { h.call(c::REPOSITORY, creature, &[Arg::Int(1)]) } else { 0 };
    let mut list = Vec::new();
    let mut label = ExoString::new();
    let mut count = 0u32;
    let mut i = 0u32;
    while i < h.read(repository.wrapping_add(0x10)) {
        let item = h.call(c::ITEM_AT, repository, &[Arg::Int(i)]);
        if item != 0 && h.read(item.wrapping_add(0x10c)) == 0 {
            count += 1;
        }
        i += 1;
    }
    let (mut seen, mut sort, mut next) = (0u32, 0u32, 0u32);
    // the game's loop ends when the entries' answers stop it and every counted item was seen.
    while seen < count {
        let mut i = 0u32;
        let mut stop = 0u32;
        while i < h.read(repository.wrapping_add(0x10)) && stop == 0 {
            let item = h.call(c::ITEM_AT, repository, &[Arg::Int(i)]);
            let mut matched = false;
            let mut r = 0i32;
            while r < h.read(c2da.wrapping_add(0x24)) as i32 {
                string_entry(h, c2da, r as u32, b"label", &mut label);
                let tag = h.text(item.wrapping_add(0x28));
                let mut t = ExoString::new();
                t.assign_cstr(Some(&tag));
                if t.eq_exo(&label) {
                    matched = true;
                }
                if matched {
                    let (_, group) = int_entry(h, c2da, r as u32, b"group", 0);
                    if group == 5 {
                        matched = false;
                    }
                    break;
                }
                r += 1;
            }
            if item != 0 && h.read(item.wrapping_add(0x10c)) == 0 {
                let base = h.call(c::BASE_ITEM, item, &[]);
                let kind = u32::from(h.read_byte(base.wrapping_add(0x30)));
                if kind == sort {
                    if matched && h.call(c::COST, item, &[]) != 0 {
                        let id = h.read(item.wrapping_add(0x14));
                        let mut added = 0;
                        stop = h.call_out(l.entry_f, p, &[Arg::Local, Arg::Local, Arg::Int(id), Arg::Int(1), Arg::Text(Vec::new())], &mut added);
                        if added != 0 {
                            list.push(added);
                        }
                    }
                    seen += 1;
                } else if (kind as i32) > sort as i32 && (next == sort || (kind as i32) < next as i32) {
                    next = kind;
                }
            }
            i += 1;
        }
        sort = next;
        if stop != 0 {
            // the engine would spin here for ever; nothing it calls answers so.
            break;
        }
    }
    list_done(h, l, p, l.break_list, &list);
    h.write(p.wrapping_add(listed(l)), 0);
}

// --- The constructors ---------------------------------------------------------------------------------------------

/// component_p's loads in the constructor's order: (member offset, tag). The two key events of Cancel and Examine come
/// after BTN_Examine's load; LB_DESCRIPTION's sound index is set right after its load.
pub const COMPONENT_LOADS: [(u32, &str); 30] = [
    (0x35ec, "LB_SHOPITEMS"),
    (0x38dc, "LB_INVITEMS"),
    (0x335c, "LBL_CREDITS"),
    (0x34a4, "LBL_CREDITS_VALUE"),
    (0xfe4, "BTN_Accept"),
    (0x11b4, "BTN_Cancel"),
    (0x1384, "BTN_Examine"),
    (0x1554, "BTN_CREATE_ARMOR"),
    (0x1724, "BTN_CREATE_RANGED"),
    (0x18f4, "BTN_CREATE_MELEE"),
    (0x1ac4, "BTN_CREATE_LIGHTSABER"),
    (0x1c94, "BTN_CREATE_MISC"),
    (0x1e64, "BTN_BREAK_ALL"),
    (0x2034, "BTN_BREAK_WEAPONS"),
    (0x2204, "BTN_BREAK_ARMOR"),
    (0x23d4, "BTN_BREAK_USEABLE"),
    (0x25a4, "BTN_BREAK_MISC"),
    (0x2774, "LBL_BAR1"),
    (0x28bc, "LBL_BAR2"),
    (0x2a04, "LBL_BAR3"),
    (0x2b4c, "LBL_TITLE"),
    (0x2c94, "LBL_TITLE2"),
    (0x2ddc, "LBL_RELATEDSKILL"),
    (0x2f24, "LB_DESCRIPTIONINV"),
    (0x3bcc, "LB_DESCRIPTION"),
    (0xac4, "LBL_COST"),
    (0xc0c, "LBL_COST_VALUE"),
    (0xd54, "LBL_STOCK"),
    (0xe9c, "LBL_STOCK_VALUE"),
    (0x3214, "LBL_RANALOG"),
];

/// chemical_p's loads in the constructor's order (LB_DESCRIPTIONINV twice; BTN_CREATE_GRENADES into the fourth category
/// button, and BTN_CREATE_MINES into the third, : the buttons' categories are 0 health, 1 stims
/// 2 mines, 3 grenades).
pub const CHEMICAL_LOADS: [(u32, &str); 25] = [
    (0x2b0c, "LB_SHOPITEMS"),
    (0x2dfc, "LB_INVITEMS"),
    (0x287c, "LBL_CREDITS"),
    (0x29c4, "LBL_CREDITS_VALUE"),
    (0xac4, "LBL_TITLE"),
    (0xc0c, "LBL_TITLE2"),
    (0xd54, "LBL_RELATEDSKILL"),
    (0xe9c, "LB_DESCRIPTIONINV"),
    (0x118c, "BTN_Accept"),
    (0x135c, "BTN_Cancel"),
    (0x152c, "BTN_Examine"),
    (0x16fc, "LBL_BAR1"),
    (0x1844, "LBL_BAR2"),
    (0x198c, "LBL_BAR3"),
    (0xe9c, "LB_DESCRIPTIONINV"),
    (0x1ad4, "BTN_CREATE_HEALTH"),
    (0x1ca4, "BTN_CREATE_STIMS"),
    (0x2044, "BTN_CREATE_GRENADES"),
    (0x1e74, "BTN_CREATE_MINES"),
    (0x30ec, "LB_DESCRIPTION"),
    (0x2214, "LBL_COST"),
    (0x235c, "LBL_COST_VALUE"),
    (0x24a4, "LBL_STOCK"),
    (0x25ec, "LBL_STOCK_VALUE"),
    (0x2734, "LBL_RANALOG"),
];

fn load(h: &mut impl WorldHost, p: u32, at: u32, tag: &str) {
    h.call(c::LOAD, p, &[Arg::Int(p.wrapping_add(at)), Arg::Text(tag.as_bytes().to_vec()), Arg::Int(1), Arg::Int(1)]);
}

/// The constructors' creature: the argument's on the server app, or for 0x7f000000 the player list's head's object's
/// its id (+4) kept, and the skill ratio of `skill` (GetSkillRank / 20.0 as a float
/// 1.0 from 1.0 up) answered.
fn constructor_creature(h: &mut impl WorldHost, p: u32, l: &Layout, arg: u32, skill: u32) -> u32 {
    let s = server(h);
    let creature = if arg != INVALID {
        h.call(c::CREATURE_BY_ID, s, &[Arg::Int(arg)])
    } else {
        let list = h.call(c::PLAYER_LIST, s, &[]);
        let head = h.call(c::LIST_HEAD, list, &[]);
        let object = h.call(VIRTUAL | 4, head, &[]);
        let id = h.read(object.wrapping_add(0x38));
        h.call(c::CREATURE_BY_ID, s, &[Arg::Int(id)])
    };
    let id = h.read(creature.wrapping_add(4));
    h.write(p.wrapping_add(l.creature), id);
    let stats = h.read(creature.wrapping_add(0x1198));
    let rank = h.call(c::SKILL_RANK, stats, &[Arg::Int(skill), Arg::Int(0), Arg::Int(0)]) as u8 as i8 as i32;
    let ratio = (f64::from(rank) / 20.0) as f32;
    if f64::from(ratio) < 1.0 { ratio.to_bits() } else { 1.0f32.to_bits() }
}

/// The temporary store: operator new(0x298) and CSWSStore's constructor with 0x7f000000.
fn new_store(h: &mut impl WorldHost) -> u32 {
    let block = h.call(c::NEW, 0, &[Arg::Int(SIZE_STORE)]);
    if block != 0 { h.call(c::STORE, block, &[Arg::Int(INVALID)]) } else { 0 }
}

/// A category or filter button's set-up: its events 0x27 and 0x2d with `handler`, no highlight, its index.
fn choice_button(h: &mut impl WorldHost, p: u32, b: u32, index: u32, handler: u32) {
    h.call(c::ADD_EVENT, b, &[Arg::Int(0x27), Arg::Int(p), Arg::Int(handler)]);
    h.call(c::ADD_EVENT, b, &[Arg::Int(0x2d), Arg::Int(p), Arg::Int(handler)]);
    no_highlight(h, b);
    h.write(b.wrapping_add(0x5c), index);
}

/// A list's flags given bit 5.
fn list_flag(h: &mut impl WorldHost, list: u32) {
    let at = list.wrapping_add(0x2cc);
    let v = h.read(at);
    h.write(at, v & 0xffff_ffdf | 0x20);
}

/// The description label made like LB_DESCRIPTION's proto item (`x = [list + 0x2dc]`): the label's dispatch table with
/// (x + 4, x, 1.0).
fn like_proto(h: &mut impl WorldHost, p: u32, desc: u32) {
    let x = h.read(p.wrapping_add(desc + 0x2dc));
    h.call(VIRTUAL | 0x98, p.wrapping_add(DESC_LABEL), &[Arg::Int(x.wrapping_add(4)), Arg::Int(x), Arg::float(1.0)]);
}

pub fn workbench_ctor(h: &mut impl WorldHost, p: u32, manager: u32, creature: u32) -> u32 {
    let l = &WORKBENCH;
    let at = |o: u32| p.wrapping_add(o);
    h.call(c::PANEL, p, &[Arg::Int(manager)]);
    h.write(p, VT_WORKBENCH);
    h.call(c::ARRAY_CTOR, at(0x6c), &[Arg::Int(0)]);
    h.call(c::ARRAY_CTOR, at(0x78), &[Arg::Int(0)]);
    for o in [0x84, 0x1cc, 0x314, 0x45c, 0x5a4, 0x6ec, 0x834, 0x97c, 0xac4, 0xc0c, 0xd54, 0xe9c] {
        h.call(c::LABEL, at(o), &[]);
    }
    for o in [BTN_ACCEPT, BTN_CANCEL, BTN_EXAMINE] {
        h.call(c::BUTTON, at(o), &[]);
    }
    for (o, size, n, ctor, dtor) in [(0x1554, 0x1d0, 5, c::BUTTON, c::BUTTON_DTOR), (FILTERS, 0x1d0, 5, c::BUTTON, c::BUTTON_DTOR), (0x2774, 0x148, 3, c::LABEL, c::LABEL_DTOR)] {
        h.call(c::VECTOR_CTOR, 0, &[Arg::Int(at(o)), Arg::Int(size), Arg::Int(n), Arg::Int(ctor), Arg::Int(dtor)]);
    }
    for o in [0x2b4c, 0x2c94, 0x2ddc] {
        h.call(c::LABEL, at(o), &[]);
    }
    h.call(c::LISTBOX, at(0x2f24), &[]);
    for o in [0x3214, 0x335c, 0x34a4] {
        h.call(c::LABEL, at(o), &[]);
    }
    for o in [0x35ec, 0x38dc, 0x3bcc] {
        h.call(c::LISTBOX, at(o), &[]);
    }
    h.empty_text(at(0x3ef0));
    h.write(at(0x3ebc), 0);
    h.call(c::START_LOAD, p, &[Arg::ResRef(resref(b"component_p")), Arg::Int(1), Arg::Int(1)]);
    for &(o, tag) in &COMPONENT_LOADS {
        load(h, p, o, tag);
        if tag == "BTN_Examine" {
            h.call(c::ADD_EVENT, at(BTN_CANCEL), &[Arg::Int(0x27), Arg::Int(p), Arg::Int(f::BACK)]);
            h.call(c::ADD_EVENT, at(BTN_EXAMINE), &[Arg::Int(0x27), Arg::Int(p), Arg::Int(f::SWAP_VIEW)]);
        }
        if tag == "LB_DESCRIPTION" {
            h.write_byte(at(l.desc + 0x2d1), 1);
        }
    }
    h.call(c::STOP_LOAD, p, &[]);
    h.call(VIRTUAL | 0xa4, at(l.create_list), &[Arg::Int(1)]);
    h.call(VIRTUAL | 0xa4, at(l.break_list), &[Arg::Int(1)]);
    like_proto(h, p, l.desc);
    list_flag(h, at(l.create_list));
    list_flag(h, at(l.break_list));
    h.call(c::SET_ACTIVE, p, &[Arg::Int(at(l.create_list)), Arg::Int(0)]);
    show(h, at(l.break_list), false);
    for o in [0x68, 0x3ec8, 0x3ec0, l.stock] {
        h.write(at(o), 0);
    }
    let store = new_store(h);
    h.write(at(l.store), store);
    h.write(at(l.category), 0);
    let ratio = constructor_creature(h, p, l, creature, 5);
    h.write(at(l.ratio), ratio);
    h.write(at(l.flip), 0);
    h.write_byte(at(0x4c), 1);
    for i in 0..5 {
        choice_button(h, p, at(l.categories + i * 0x1d0), i, f::CATEGORY_CLICKED);
    }
    h.call(f::COLOUR_CATEGORIES, p, &[]);
    for i in 0..5 {
        choice_button(h, p, at(FILTERS + i * 0x1d0), i, f::FILTER_CLICKED);
    }
    h.call(c::ADD_EVENT, at(BTN_ACCEPT), &[Arg::Int(0x27), Arg::Int(p), Arg::Int(f::ACCEPT)]);
    for o in [BTN_ACCEPT, BTN_EXAMINE, BTN_CANCEL] {
        no_highlight(h, at(o));
    }
    h.write(at(0x3ee8), 0);
    h.call(f::COLOUR_FILTERS, p, &[]);
    p
}

pub fn lab_ctor(h: &mut impl WorldHost, p: u32, manager: u32, creature: u32) -> u32 {
    let l = &LAB;
    let at = |o: u32| p.wrapping_add(o);
    let (accept, cancel, examine) = (0x118c, 0x135c, 0x152c);
    h.call(c::PANEL, p, &[Arg::Int(manager)]);
    h.write(p, VT_LAB);
    h.call(c::ARRAY_CTOR, at(0x6c), &[Arg::Int(0)]);
    h.call(c::ARRAY_CTOR, at(0x78), &[Arg::Int(0)]);
    for o in [0x84, 0x1cc, 0x314, 0x45c, 0x5a4, 0x6ec, 0x834, 0x97c, 0xac4, 0xc0c, 0xd54] {
        h.call(c::LABEL, at(o), &[]);
    }
    h.call(c::LISTBOX, at(0xe9c), &[]);
    for o in [accept, cancel, examine] {
        h.call(c::BUTTON, at(o), &[]);
    }
    for (o, size, n, ctor, dtor) in [(0x16fc, 0x148, 3, c::LABEL, c::LABEL_DTOR), (l.categories, 0x1d0, 4, c::BUTTON, c::BUTTON_DTOR)] {
        h.call(c::VECTOR_CTOR, 0, &[Arg::Int(at(o)), Arg::Int(size), Arg::Int(n), Arg::Int(ctor), Arg::Int(dtor)]);
    }
    for o in [0x2214, 0x235c, 0x24a4, 0x25ec, 0x2734, 0x287c, 0x29c4] {
        h.call(c::LABEL, at(o), &[]);
    }
    for o in [0x2b0c, 0x2dfc, 0x30ec] {
        h.call(c::LISTBOX, at(o), &[]);
    }
    h.write(at(0x33dc), 0);
    h.call(c::START_LOAD, p, &[Arg::ResRef(resref(b"chemical_p")), Arg::Int(1), Arg::Int(1)]);
    for &(o, tag) in &CHEMICAL_LOADS {
        load(h, p, o, tag);
        if tag == "BTN_Examine" {
            h.call(c::ADD_EVENT, at(cancel), &[Arg::Int(0x27), Arg::Int(p), Arg::Int(f::LAB_BACK)]);
            h.call(c::ADD_EVENT, at(examine), &[Arg::Int(0x27), Arg::Int(p), Arg::Int(f::LAB_SWAP_VIEW)]);
        }
        if tag == "LB_DESCRIPTION" {
            h.write_byte(at(l.desc + 0x2d1), 1);
        }
    }
    h.call(c::STOP_LOAD, p, &[]);
    like_proto(h, p, l.desc);
    list_flag(h, at(l.create_list));
    list_flag(h, at(l.break_list));
    h.call(VIRTUAL | 0xa4, at(l.create_list), &[Arg::Int(1)]);
    h.call(VIRTUAL | 0xa4, at(l.break_list), &[Arg::Int(1)]);
    h.call(c::SET_ACTIVE, p, &[Arg::Int(at(l.create_list)), Arg::Int(0)]);
    show(h, at(l.break_list), false);
    for o in [0x68, 0x33e8, 0x33e0, l.stock] {
        h.write(at(o), 0);
    }
    let store = new_store(h);
    h.write(at(l.store), store);
    h.write(at(l.category), 0);
    h.call(f::CHEM_RECIPES, p, &[]);
    h.write(at(0x33fc), creature);
    let arg = h.read(at(0x33fc));
    let ratio = constructor_creature(h, p, l, arg, 7);
    h.write(at(l.ratio), ratio);
    h.write(at(l.flip), 0);
    for i in 0..4 {
        choice_button(h, p, at(l.categories + i * 0x1d0), i, f::LAB_CATEGORY_CLICKED);
    }
    h.write(at(l.category), 0);
    h.call(f::LAB_COLOUR_CATEGORIES, p, &[]);
    h.call(c::ADD_EVENT, at(accept), &[Arg::Int(0x27), Arg::Int(p), Arg::Int(f::LAB_ACCEPT)]);
    for o in [accept, examine, cancel] {
        no_highlight(h, at(o));
    }
    h.write_byte(at(0x4c), 1);
    h.call(c::GLYPH, 0, &[Arg::Int(at(cancel)), Arg::Int(KEY_CANCEL)]);
    p
}

pub fn chem_entry(h: &mut impl WorldHost, p: u32, index_at: u32, list_at: u32, id: u32, flag: u32, tag: &[u8]) -> u32 {
    let l = &LAB;
    let index = h.read(index_at);
    let e = pooled_entry(h, l, p, index, flag);
    if flag == 0 {
        let c2da = chemical_table(h);
        let tag = ExoString::from_cstr(Some(tag));
        let mut text = ExoString::new();
        let mut row: u32 = 0xffff_ffff;
        let mut r = 0i32;
        while r < h.read(c2da.wrapping_add(0x24)) as i32 {
            if !string_entry(h, c2da, r as u32, b"label", &mut text) {
                return 0;
            }
            if text.compare_no_case(&tag) {
                row = r as u32;
                break;
            }
            r += 1;
        }
        if row != 0xffff_ffff {
            h.write(e.wrapping_add(0x3b0), row);
            let (found, base_skill) = int_entry(h, c2da, row, b"base_skill", 0xffff_ffff);
            if !found {
                return 0;
            }
            let (found, need) = int_entry(h, c2da, row, b"skillLevel", 0xffff_ffff);
            if !found {
                return 0;
            }
            let creature = player_creature(h);
            let stats = h.read(creature.wrapping_add(0x1198));
            let rank = h.call(c::SKILL_RANK, stats, &[Arg::Int(base_skill & 0xff), Arg::Int(0), Arg::Int(0)]) as u8 as i8 as i32;
            if need as i32 > rank {
                entry_colours(h, e, LOCKED_COLOURS);
                h.write(e.wrapping_add(0x3b4), 0);
            } else {
                entry_colours(h, e, CRAFTABLE_COLOURS);
                h.write(e.wrapping_add(0x3b4), 1);
            }
        }
    } else {
        entry_colours(h, e, BREAK_COLOURS);
    }
    h.call(c::ENTRY_FILL, e, &[Arg::Int(id), Arg::Int(0), Arg::Int(0xffff_ffff)]);
    h.call(VIRTUAL | 0x40, e, &[Arg::Int(0)]);
    h.call(c::ARRAY_ADD, list_at, &[Arg::Int(e)]);
    let index = h.read(index_at);
    h.write(index_at, index.wrapping_add(1));
    0
}

/// The constructor facts the viewer builds its screens from (redemption gui_create.rs), read off the standalone flow rather
/// than kept twice: the tags in load order (a tag loaded twice once: puts a control in its id's slot of
/// the panel's list, so chemical_p's second LB_DESCRIPTIONINV load lands where the first did), and the tags of the
/// category buttons (and the workbench's filter buttons) by slot, the slot being the button's, the category it
/// chooses (chemical_p's BTN_CREATE_MINES is loaded into the third slot, BTN_CREATE_GRENADES into the fourth).
pub fn loads(l: &Layout) -> Vec<&'static str> {
    let list: &[(u32, &'static str)] = if l.lab { &CHEMICAL_LOADS } else { &COMPONENT_LOADS };
    let mut out: Vec<&'static str> = Vec::new();
    for &(_, tag) in list {
        if !out.contains(&tag) {
            out.push(tag);
        }
    }
    out
}

/// The tags loaded into `count` buttons of 0x1d0 bytes from `first`, slot by slot.
fn slots(l: &Layout, first: u32, count: u32) -> Vec<&'static str> {
    let list: &[(u32, &'static str)] = if l.lab { &CHEMICAL_LOADS } else { &COMPONENT_LOADS };
    (0..count).filter_map(|i| list.iter().find(|(o, _)| *o == first + i * 0x1d0).map(|(_, t)| *t)).collect()
}

/// The category buttons by slot.
pub fn category_tags(l: &Layout) -> Vec<&'static str> {
    slots(l, l.categories, l.category_count)
}

/// The workbench's break down filter buttons by slot.
pub fn filter_tags() -> Vec<&'static str> {
    slots(&WORKBENCH, FILTERS, 5)
}

#[cfg(test)]
#[path = "workbench_flow_tests.rs"]
mod tests;
