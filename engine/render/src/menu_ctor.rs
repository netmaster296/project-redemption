//! The constructor runs CSWGuiMainInterfaceChar::Initialize on its one party cell as the HUD's constructor
//! does (hud_ctor.rs `char_initialize_in`): its loads go into the menu, the GUI scale it reads is the menu's and
//! (inside BTN_MSG: the HUD's fields at those offsets are its scale) and the events' target is the menu.
//!
//! Left out of the game's steps: the exception frame and the locals' destructors (their memory is the world's scratch).

use tsl_gui::fpu;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Conv, Mem, Res, World};

use crate::hud_ctor::{self, Load};

pub const SIZE: u32 = 0x4174;

// --- The vtables --------------------------------------------------------------------------------

/// CSWGuiInGameMenu.
pub const VTABLE: u32 = 0x0099_e454;
/// AspyrFloatingButtonIcon (the two pad prompts): CSWGuiButton's but for its destructor and its Draw.
pub const ICON_VTABLE: u32 = 0x0099_eb6c;
/// CSWGuiLabelHilight (the eight tab labels).
pub const LABEL_HILIGHT_VTABLE: u32 = 0x0098_7e2c;

pub static VTABLES: &[(u32, &[u32])] = &[
    (VTABLE, &[
        0x00756380, 0x0040e980, 0x0040ec00, 0x0040e770, 0x00681880, 0x00623320, 0x00623320, 0x00623320, 0x00623320, 0x00623320,
        0x00458940, 0x004558a0, 0x004558a0, 0x00756b70, 0x00756930, 0x00757bd0, 0x0040eae0, 0x0040e7b0, 0x00623320, 0x0040f4c0,
        0x0040e7d0, 0x0040e7e0, 0x008878d0, 0x0040e800, 0x0040e820, 0x0040e840, 0x0040fc50, 0x0040ffb0,
    ]),
    (ICON_VTABLE, &[
        0x00885ab0, 0x00419ed0, 0x0042a470, 0x00418750, 0x00681880, 0x00623320, 0x00419130, 0x00419190, 0x00623320, 0x004192a0,
        0x004558a0, 0x004558a0, 0x00458940, 0x00414ba0, 0x00761280, 0x0041a110, 0x0041a290, 0x00418d20, 0x00419f80, 0x00458940,
        0x004558a0, 0x004558a0, 0x00458940, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0,
        0x004558a0, 0x00418fe0, 0x004190a0, 0x00419240, 0x0041a210, 0x0041a270, 0x00419420, 0x0042a470, 0x00419e90, 0x00419dc0,
    ]),
];

/// The vtables the menu's members take that are the HUD's (the party cell's button, its two bars): hud_ctor's.
const HUD_VTABLES: [u32; 2] = [hud_ctor::CHAR_BUTTON_VTABLE, hud_ctor::REVEAL_VTABLE];

/// What the game's start-up leaves for the constructor that a world made from nothing lacks: the menu's two vtables and
/// the party cell's two (hud_ctor's).
pub fn prepare(w: &mut dyn World) -> Res<()> {
    let hud = hud_ctor::VTABLES.iter().filter(|v| HUD_VTABLES.contains(&v.0));
    for &(at, slots) in VTABLES.iter().chain(hud) {
        for (i, &f) in slots.iter().enumerate() {
            w.w32(at + 4 * i as u32, f)?;
        }
    }
    Ok(())
}

// --- The functions it calls ------------------------------------------------------------------------------------------

const F_PANEL_CTOR: u32 = 0x0040_e5a0;
const F_START_LOAD: u32 = 0x0040_ee40;
const F_STOP_LOAD: u32 = 0x0040_f5a0;
const F_LOAD_CONTROL: u32 = 0x0040_f620;
const F_SET_ACTIVE_CONTROL: u32 = 0x0040_ec00;
const F_ADD_CONTROL: u32 = 0x0040_fd80;
/// (the control to the end of the panel's list: drawn last, hit first).
const F_TO_FRONT: u32 = 0x0040_fdc0;
const F_BORDER_CTOR: u32 = 0x0041_4a50;
pub const F_SET_FILL: u32 = 0x0041_4840;
pub const F_SET_PULSING_ALPHA: u32 = 0x0041_49f0;
pub const F_SET_TEXT: u32 = 0x0041_6e30;
const F_ADD_EVENT: u32 = 0x0041_8af0;
const F_LABEL_CTOR: u32 = 0x0041_9740;
const F_BUTTON_CTOR: u32 = 0x0041_a510;
pub const F_PAD_IS_PLAYSTATION: u32 = 0x0078_0170;

/// The handlers the constructor binds (by address; their bodies are menu_bar.rs' models and other rows).
pub mod handler {
    /// : BTN_CHANGE2 and BTN_CHANGE3 (0x27).
    pub const PORTRAIT: u32 = 0x0076_0050;
    /// (0x35, the screen before) and (0x36, the one after) on the eight tab labels.
    pub const STEP_BACK: u32 = 0x0075_68b0;
    pub const STEP_ON: u32 = 0x0075_68f0;
    /// The eight tab buttons' thunks to (0x27), 0x30 bytes apart, in the members' order (menu_bar.rs
    /// TAB_HANDLERS has their screens).
    pub const TABS: [u32; 8] = [0x0075_7a50, 0x0075_7a80, 0x0075_7ab0, 0x0075_7ae0, 0x0075_7b10, 0x0075_7b40, 0x0075_7b70, 0x0075_7ba0];
}

// --- The members (offsets in the object) -------------------------------------------------------------------------------

/// The eight tab labels (CSWGuiLabelHilight, 0x1c0 apart) and their tags, in the members' (and the loads') order.
pub const LBLH: [u32; 8] = [0x68, 0x228, 0x3e8, 0x5a8, 0x768, 0x928, 0xae8, 0xca8];
pub const LBLH_TAGS: [&str; 8] = ["LBLH_EQU", "LBLH_INV", "LBLH_CHA", "LBLH_MAP", "LBLH_ABI", "LBLH_JOU", "LBLH_OPT", "LBLH_MSG"];
/// The eight tab buttons (0x1d0 apart) and their tags.
pub const TABS: [u32; 8] = [0xe68, 0x1038, 0x1208, 0x13d8, 0x15a8, 0x1778, 0x1948, 0x1b18];
pub const TAB_TAGS: [&str; 8] = ["BTN_EQU", "BTN_INV", "BTN_CHAR", "BTN_MAP", "BTN_ABI", "BTN_JOU", "BTN_OPT", "BTN_MSG"];
pub const TAB_TOOLTIPS: [(u32, u32); 8] = [(0x7a9b, 0xd1), (0xbded, 0xd2), (0xbe8e, 0xd3), (0x7db5, 0xd7), (0xbdef, 0xd4), (0xbdf3, 0xd6), (0x630, 0xd8), (0xbdf1, 0xd5)];
/// The classes, their levels and the name (labels, mouse transparent).
pub const CLASS1: u32 = 0x1ce8;
pub const CLASS2: u32 = 0x1e30;
pub const CLASS1_LEVEL: u32 = 0x1f78;
pub const CLASS2_LEVEL: u32 = 0x20c0;
pub const CHARNAME: u32 = 0x2208;
/// The member shown: a CSWGuiCharButton (0xde4 bytes), initialised as the HUD's cell 1.
pub const CHAR: u32 = 0x2350;
/// The two other members' slots: the portrait, the level-up mark, the back, the change button.
pub const CHAR2: u32 = 0x3134;
pub const LEVELUP2: u32 = 0x327c;
pub const BACK2: u32 = 0x33c4;
pub const CHANGE2: u32 = 0x350c;
pub const CHAR3: u32 = 0x36dc;
pub const LEVELUP3: u32 = 0x3824;
pub const BACK3: u32 = 0x396c;
pub const CHANGE3: u32 = 0x3ab4;
pub const SECTITLE: u32 = 0x3c84;
/// The portraits lock, the party table's NPC shown in place of the party's
/// member (-1: none) and the two pad prompts (AspyrFloatingButtonIcon, a button).
pub const LOCK: u32 = 0x3dcc;
pub const NPC: u32 = 0x3dd0;
pub const PROMPTS: [u32; 2] = [0x3dd4, 0x3fa4];

const LABEL_SIZE: u32 = 0x148;
#[cfg(test)]
const BUTTON_SIZE: u32 = 0x1d0;
const FLAGS: u32 = 0x48;
const VISIBLE: u32 = 2;
const HIGHLIGHTS: u32 = 4;
const MOUSE_TRANSPARENT: u32 = 0x20;

/// What [`construct`] built: every LoadControl (the menu's own and the party cell's), for the callers that find the
/// controls by tag.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub loads: Vec<Load>,
}

fn label(w: &mut dyn World, at: u32) -> Res<()> {
    w.tcall(F_LABEL_CTOR, at, &[])?;
    Ok(())
}

fn button(w: &mut dyn World, at: u32) -> Res<()> {
    w.tcall(F_BUTTON_CTOR, at, &[])?;
    Ok(())
}

/// CSWGuiLabelHilight's constructor as the menu's has it inlined: the label's, the dispatch table, the highlight border
fn label_hilight(w: &mut dyn World, at: u32) -> Res<()> {
    label(w, at)?;
    w.w32(at, LABEL_HILIGHT_VTABLE)?;
    w.tcall(F_BORDER_CTOR, at + LABEL_SIZE, &[])?;
    Ok(())
}

/// AspyrFloatingButtonIcon::AspyrFloatingButtonIcon: CSWGuiButton's constructor, then its own dispatch table.
pub fn icon_ctor(w: &mut dyn World, at: u32) -> Res<()> {
    button(w, at)?;
    w.w32(at, ICON_VTABLE)
}

#[allow(clippy::too_many_arguments)]
pub fn pad_prompt(w: &mut dyn World, icon: u32, panel: u32, letter: u8, rect: [i32; 4], dx: i32, dy: i32) -> Res<()> {
    let playstation = w.call(F_PAD_IS_PLAYSTATION, Conv::Cdecl, 0, &[])? & 0xff != 0;
    let r = w.scratch(16)?;
    match crate::gamepad_text::button_icon(letter, playstation) {
        Some(name) => w.write(r, &tsl_gui::funcs::draw::resref_of(name.as_bytes()))?,
        None => w.write(r, &[0u8; 16])?,
    }
    let e = w.scratch(16)?;
    for (i, v) in [rect[0].wrapping_add(dx), rect[1].wrapping_add(dy), 0x30, 0x30].iter().enumerate() {
        w.wi32(e + 4 * i as u32, *v)?;
    }
    w.vcall(icon, 4, &[e])?;
    let t = w.scratch(8)?;
    w.exo_init(t, b"")?;
    w.tcall(F_SET_TEXT, icon + 0x160 + 0x18, &[t])?;
    w.exo_drop(t)?;
    w.tcall(F_SET_FILL, icon + 0x70 + 0x14, &[r, 0])?;
    w.tcall(F_SET_FILL, icon + 0xe8 + 0x14, &[r, 0])?;
    w.wbits(icon + FLAGS, HIGHLIGHTS, 0)?;
    w.vcall(icon, 0x88, &[0])?;
    w.tcall(F_ADD_CONTROL, panel, &[icon])?;
    w.tcall(F_TO_FRONT, panel, &[icon])?;
    Ok(())
}

struct Ctor<'a> {
    w: &'a mut dyn World,
    menu: u32,
    built: Built,
}

impl Ctor<'_> {
    /// on the menu: a load of the member at `off`, added.
    fn load(&mut self, off: u32, tag: &str, class: Class) -> Res<()> {
        let t = self.w.scratch(8)?;
        self.w.exo_init(t, tag.as_bytes())?;
        let (m, c) = (self.menu, self.menu + off);
        self.w.tcall(F_LOAD_CONTROL, m, &[c, t, 1, 1])?;
        self.w.exo_drop(t)?;
        let anchor = self.w.r32(tsl_gui::addr::ANCHOR_MODE)?;
        self.built.loads.push(Load { tag: tag.to_string(), offset: Some(off), class, add: 1, anchor });
        Ok(())
    }

    fn bits(&mut self, off: u32, mask: u32, value: u32) -> Res<()> {
        let at = self.menu + off;
        self.w.wbits(at, mask, value)
    }

    fn add_event(&mut self, off: u32, event: u32, handler: u32) -> Res<()> {
        let (c, m) = (self.menu + off, self.menu);
        self.w.tcall(F_ADD_EVENT, c, &[event, m, handler])?;
        Ok(())
    }
}

pub fn construct(w: &mut dyn World, menu: u32, manager: u32) -> Res<Built> {
    let mut c = Ctor { w, menu, built: Built::default() };
    construct_in(&mut c, manager)?;
    Ok(c.built)
}

fn construct_in(c: &mut Ctor, manager: u32) -> Res<()> {
    let m = c.menu;
    // --- The members, in the order the engine constructs them -----------------------------------------------------------
    c.w.tcall(F_PANEL_CTOR, m, &[manager])?;
    c.w.w32(m, VTABLE)?;
    for off in LBLH {
        label_hilight(c.w, m + off)?;
    }
    for off in TABS {
        button(c.w, m + off)?;
    }
    for off in [CLASS1, CLASS2, CLASS1_LEVEL, CLASS2_LEVEL, CHARNAME] {
        label(c.w, m + off)?;
    }
    hud_ctor::char_button_ctor(c.w, m + CHAR)?;
    for off in [CHAR2, LEVELUP2, BACK2] {
        label(c.w, m + off)?;
    }
    button(c.w, m + CHANGE2)?;
    for off in [CHAR3, LEVELUP3, BACK3] {
        label(c.w, m + off)?;
    }
    button(c.w, m + CHANGE3)?;
    label(c.w, m + SECTITLE)?;
    for off in PROMPTS {
        icon_ctor(c.w, m + off)?;
    }

    // --- The loads -------------------------------------------------------------------------------------------------
    let r = c.w.scratch(16)?;
    c.w.write(r, &tsl_gui::funcs::draw::resref_of(b"top_p"))?;
    c.w.tcall(F_START_LOAD, m, &[r, 1, 1])?;
    for (off, tag) in LBLH.iter().zip(LBLH_TAGS) {
        c.load(*off, tag, Class::LabelHilight)?;
    }
    for (off, tag) in TABS.iter().zip(TAB_TAGS) {
        c.load(*off, tag, Class::Button)?;
    }
    for (off, tag) in [(CLASS1, "LBL_TOP_CLASS1"), (CLASS2, "LBL_TOP_CLASS2"), (CLASS1_LEVEL, "LBL_TOP_CLASS1LEVEL"), (CLASS2_LEVEL, "LBL_TOP_CLASS2LEVEL"), (CHARNAME, "LBL_CHARNAME")] {
        c.load(off, tag, Class::Label)?;
    }
    // The classes, levels and name don't take the mouse.
    for off in [CLASS1, CLASS2, CLASS1_LEVEL, CLASS2_LEVEL, CHARNAME] {
        c.bits(off + FLAGS, MOUSE_TRANSPARENT, MOUSE_TRANSPARENT)?;
    }
    // CSWGuiMainInterfaceChar::Initialize(this, 1) on the party cell.
    let anchor = c.w.r32(tsl_gui::addr::ANCHOR_MODE)?;
    let loads = hud_ctor::char_initialize_in(c.w, m, CHAR, 1, anchor)?;
    c.built.loads.extend(loads);
    for (off, tag, class) in [
        (CHAR2, "LBL_CHAR2", Class::Label),
        (LEVELUP2, "LBL_LEVELUP2", Class::Label),
        (BACK2, "LBL_BACK2", Class::Label),
        (CHANGE2, "BTN_CHANGE2", Class::Button),
        (CHAR3, "LBL_CHAR3", Class::Label),
        (LEVELUP3, "LBL_LEVELUP3", Class::Label),
        (BACK3, "LBL_BACK3", Class::Label),
        (CHANGE3, "BTN_CHANGE3", Class::Button),
        (SECTITLE, "LBL_SECTITLE", Class::Label),
    ] {
        c.load(off, tag, class)?;
    }
    c.w.tcall(F_STOP_LOAD, m, &[])?;

    // --- After the loads ---------------------------------------------------------------------------------------------
    // The change buttons: no highlight, on a click.
    c.bits(CHANGE2 + FLAGS, HIGHLIGHTS, 0)?;
    c.add_event(CHANGE2, 0x27, handler::PORTRAIT)?;
    c.bits(CHANGE3 + FLAGS, HIGHLIGHTS, 0)?;
    c.add_event(CHANGE3, 0x27, handler::PORTRAIT)?;
    c.w.w32(m + LOCK, 0)?;
    // The tab labels take 0x35 and 0x36, the buttons their screens' thunks.
    for off in LBLH {
        c.add_event(off, 0x35, handler::STEP_BACK)?;
    }
    for off in LBLH {
        c.add_event(off, 0x36, handler::STEP_ON)?;
    }
    for (off, h) in TABS.iter().zip(handler::TABS) {
        c.add_event(*off, 0x27, h)?;
    }
    for off in TABS {
        c.bits(off + FLAGS, HIGHLIGHTS, 0)?;
    }
    let first = m + TABS[0];
    c.w.tcall(F_SET_ACTIVE_CONTROL, m, &[first, 0])?;
    for (off, (strref, key)) in TABS.iter().zip(TAB_TOOLTIPS) {
        c.w.w32(m + off + 0x28, strref)?;
        c.w.w32(m + off + 0x34, key)?;
    }
    c.w.w32(m + NPC, u32::MAX)?;
    // The two pad prompts over LBL_CHAR2's extent, 50 and 100 pixels up, the Y button.
    for (icon, dy) in [(PROMPTS[0], -0x32), (PROMPTS[1], -0x64)] {
        let mut rect = [0i32; 4];
        for (i, v) in rect.iter_mut().enumerate() {
            *v = c.w.ri32(m + CHAR2 + 4 + 4 * i as u32)?;
        }
        pad_prompt(c.w, m + icon, m, b'y', rect, 0, dy)?;
    }
    Ok(())
}

// --- SetActiveControlID ------------------------------------------------------------------------------------------------

pub fn set_active_control_id(w: &mut dyn World, menu: u32, index: i32, flag: u32) -> Res<()> {
    if index < 0 {
        return Ok(());
    }
    let count = w.ri32(menu + 0x28)?;
    if index >= count {
        return Ok(());
    }
    let list = w.r32(menu + 0x24)?;
    let control = w.r32(list + 4 * index as u32)?;
    w.vcall(menu, 8, &[control, flag])?;
    Ok(())
}

// --- The per-frame virtuals --------------------------------------------------------------------------------------------

pub mod callee {
    pub const GET_PARTY_TABLE: u32 = 0x0051_c8d0;
    pub const GET_NPC_OBJECT: u32 = 0x005f_aaf0;
    pub const SERVER_TO_CLIENT_ID: u32 = 0x0073_fec0;
    pub const GET_CREATURE_BY_ID: u32 = 0x0073_f550;
    pub const GET_SW_PARTY: u32 = 0x0073_fb90;
    pub const GET_CHARACTER: u32 = 0x007e_5da0;
    pub const GET_SERVER_CREATURE: u32 = 0x0077_d800;
    pub const VITALITY_BAR: u32 = 0x0074_f940;
    pub const FORCE_BAR: u32 = 0x0074_f9d0;
    pub const GET_MAX_FORCE_POINTS: u32 = 0x0057_eca0;
    /// CSWSCreatureStats::CanLevelUp (on the stats), CSWSCreature::IsDebilitated(0).
    pub const CAN_LEVEL_UP: u32 = 0x006b_9790;
    pub const IS_DEBILITATED: u32 = 0x006d_aa00;
    pub const FIND: u32 = 0x0073_4190;
    pub const GET_OBJECT_GENDER: u32 = 0x007f_eec0;
    pub const PARSE_STR: u32 = 0x0071_ebd0;
    pub const GET_GUI_STRING: u32 = 0x0074_08f0;
    pub const CLASS_LEVEL: u32 = 0x006a_d2f0;
    pub const EXO_FROM_INT: u32 = 0x0073_3700;
    pub const MEMBER_FLAGS: u32 = 0x0074_4f00;
    pub const EFFECT_ICONS: u32 = 0x0074_5770;
    pub const PANEL_DRAW: u32 = 0x0040_ec90;
    // virtual method's.
    pub const MODULE_NAME: u32 = 0x0051_bdb0;
    pub const COMPARE_NO_CASE: u32 = 0x0073_4f60;
    pub const GET_IN_GAME_GUI: u32 = 0x0073_f750;
    pub const GET_PARTY_ITEMS: u32 = 0x005f_7a30;
    /// and on it (an active entry
    /// with its CHANGED flag).
    pub const CLIENT_JOURNAL: u32 = 0x0073_f070;
    pub const JOURNAL_CHANGED: u32 = 0x0084_c040;
}

/// g_pAppManager (+4 the client app, +8 the server app), the talk table and the rules (
/// the classes, 0x238 bytes a row, its name strref first).
pub const APP_MANAGER: u32 = 0x00a1_b4a4;
pub const TLK: u32 = 0x00a1_b4b4;
pub const RULES: u32 = 0x00a1_b4d0;
/// "003EBO".
pub const PROLOGUE_MODULE: &[u8] = b"003EBO";

fn client(w: &mut dyn World) -> Res<u32> {
    let a = w.r32(APP_MANAGER)?;
    w.r32(a + 4)
}

fn server(w: &mut dyn World) -> Res<u32> {
    let a = w.r32(APP_MANAGER)?;
    w.r32(a + 8)
}

fn party(w: &mut dyn World) -> Res<u32> {
    let c = client(w)?;
    w.tcall(callee::GET_SW_PARTY, c, &[])
}

fn visible(w: &mut dyn World, control: u32, on: bool) -> Res<()> {
    w.wbits(control + FLAGS, VISIBLE, if on { VISIBLE } else { 0 })
}

fn portrait(w: &mut dyn World, creature: u32, label: u32) -> Res<()> {
    let out = w.scratch(16)?;
    let resref = w.vcall(creature, 0x148, &[out, 1])?;
    w.tcall(F_SET_FILL, label + 0x74, &[resref, 0])?;
    Ok(())
}

/// A class's name strref: the rules' classes row (`index * 0x238`), its first word.
fn class_strref(w: &mut dyn World, index: u8) -> Res<u32> {
    let rules = w.r32(RULES)?;
    let table = w.r32(rules + 0x124)?;
    w.r32(table.wrapping_add(u32::from(index) * 0x238))
}

/// GetGUIString(strref) into a temporary, SetText on `params`, the temporary dropped.
fn gui_text(w: &mut dyn World, params: u32, strref: u32) -> Res<()> {
    let c = client(w)?;
    let out = w.scratch(8)?;
    let s = w.tcall(callee::GET_GUI_STRING, c, &[out, strref])?;
    w.tcall(F_SET_TEXT, params, &[s])?;
    w.exo_drop(out)
}

/// CExoString(level) ('s byte) into a temporary, SetText on `params`.
fn level_text(w: &mut dyn World, stats: u32, slot: u32, params: u32) -> Res<()> {
    let level = w.tcall(callee::CLASS_LEVEL, stats, &[slot, 0])? & 0xff;
    let out = w.scratch(8)?;
    w.tcall(callee::EXO_FROM_INT, out, &[level])?;
    w.tcall(F_SET_TEXT, params, &[out])?;
    w.exo_drop(out)
}

/// CExoString("") into a temporary, SetText on `params`.
fn empty_text(w: &mut dyn World, params: u32) -> Res<()> {
    let out = w.scratch(8)?;
    w.exo_init(out, b"")?;
    w.tcall(F_SET_TEXT, params, &[out])?;
    w.exo_drop(out)
}

/// A label's text params.
const fn text(label: u32) -> u32 {
    label + 0xf0
}

/// One of the two other members' slots shown, for party slot `slot` (1 or 2): the portrait, the back, the level-up
/// mark by CanLevelUp, the change button. (The labels: portrait, level up, back, button.)
fn other_slot(w: &mut dyn World, menu: u32, slot: u32, controls: [u32; 4]) -> Res<()> {
    let [ch, levelup, back, change] = controls;
    let p = party(w)?;
    let creature = w.tcall(callee::GET_CHARACTER, p, &[slot])?;
    let srv = w.tcall(callee::GET_SERVER_CREATURE, creature, &[])?;
    portrait(w, creature, menu + ch)?;
    visible(w, menu + ch, true)?;
    visible(w, menu + back, true)?;
    let stats = w.r32(srv + 0x1198)?;
    let up = w.tcall(callee::CAN_LEVEL_UP, stats, &[])? != 0;
    visible(w, menu + levelup, up)?;
    visible(w, menu + change, true)
}

pub fn update14(w: &mut dyn World, menu: u32, dt: f32) -> Res<()> {
    let creature = if w.ri32(menu + NPC)? != -1 {
        let srv_app = server(w)?;
        let (c1, c2) = (client(w)?, client(w)?);
        let npc = w.r32(menu + NPC)?;
        let table = w.tcall(callee::GET_PARTY_TABLE, srv_app, &[])?;
        let id = w.tcall(callee::GET_NPC_OBJECT, table, &[npc, 0, 1])?;
        let id = w.tcall(callee::SERVER_TO_CLIENT_ID, c1, &[id])?;
        let creature = w.tcall(callee::GET_CREATURE_BY_ID, c2, &[id])?;
        if creature == 0 {
            return Ok(());
        }
        creature
    } else {
        let p = party(w)?;
        w.tcall(callee::GET_CHARACTER, p, &[0])?
    };
    let srv = w.tcall(callee::GET_SERVER_CREATURE, creature, &[])?;
    let stats = w.r32(srv + 0x1198)?;
    portrait(w, creature, menu + CHAR + 0x548)?;
    // The vitality bar: the poison word is read first and stays on the stack for.
    let poison = w.r32(srv + 0x10f4)?;
    let max = w.vcall(srv, 0x98, &[1])? as u16 as i16 as i32;
    let cur = w.vcall(srv, 0x9c, &[0])? as u16 as i16 as i32;
    w.tcall(callee::VITALITY_BAR, menu + CHAR, &[cur as u32, max as u32, poison])?;
    // The Force: the stats' current and bonus summed, then as a short.
    let force = (w.ri16(stats + 0x130)? as i32).wrapping_add(i32::from(w.r16(stats + 0x132)?));
    let force_max = w.tcall(callee::GET_MAX_FORCE_POINTS, srv, &[])? as u16 as i16 as i32;
    w.tcall(callee::FORCE_BAR, menu + CHAR, &[force as i16 as i32 as u32, force_max as u32])?;
    // The status flags and the two icon counts.
    let (mut flags, mut set, mut clear) = (0u32, 0u32, 0u32);
    let disabled = if w.vcall(srv, 0x94, &[])? != 0 {
        true
    } else if w.r32(srv + 0x11ac)? != 0 {
        (w.vcall(srv, 0x9c, &[0])? as u16 as i16) <= 0
    } else {
        false
    };
    if disabled {
        flags |= 1;
    } else {
        let stats = w.r32(srv + 0x1198)?;
        if w.tcall(callee::CAN_LEVEL_UP, stats, &[])? != 0 {
            flags |= 4;
        } else if w.tcall(callee::IS_DEBILITATED, srv, &[0])? != 0 {
            flags |= 2;
        } else {
            let list = srv + 0xffc;
            let mut i = 0i32;
            while i < w.ri32(list + 4)? {
                let data = w.r32(list)?;
                let entry = w.r32(data.wrapping_add(4 * i as u32))?;
                if w.r32(entry + 0x14)? != 0 {
                    set = set.wrapping_add(1);
                } else {
                    clear = clear.wrapping_add(1);
                }
                i += 1;
            }
        }
    }
    // The name, parsed when it has a token.
    let name = w.scratch(8)?;
    w.vcall(creature, 0x70, &[name])?;
    let lt = w.tcall(callee::FIND, name, &[u32::from(b'<'), 0])? as i32;
    let brace = w.tcall(callee::FIND, name, &[u32::from(b'{'), 0])? as i32;
    if lt != -1 || brace != -1 {
        let tlk = w.r32(TLK)?;
        w.w32(tlk + 0x58, creature)?;
        let gender = w.tcall(callee::GET_OBJECT_GENDER, tlk, &[])? as u8;
        w.w8(tlk + 0x3c, gender)?;
        w.wbits(tlk + 0x5c, 1, 1)?;
        w.tcall(callee::PARSE_STR, tlk, &[name])?;
    }
    w.tcall(F_SET_TEXT, menu + text(CHARNAME), &[name])?;
    // The classes: their count, each one's class.
    let count = w.r8(stats + 0x8d)?;
    let class_at = |w: &mut dyn World, slot: u8| -> Res<u8> { if slot < w.r8(stats + 0x8d)? { w.r8(stats + 0xab + 0x28 * u32::from(slot)) } else { Ok(0xff) } };
    let first = class_at(w, 0)?;
    let strref = class_strref(w, first)?;
    gui_text(w, menu + text(CLASS1), strref)?;
    level_text(w, stats, 0, menu + text(CLASS1_LEVEL))?;
    if count == 1 {
        empty_text(w, menu + text(CLASS2))?;
        empty_text(w, menu + text(CLASS2_LEVEL))?;
    } else {
        let second = class_at(w, 1)?;
        let strref = class_strref(w, second)?;
        gui_text(w, menu + text(CLASS2), strref)?;
        level_text(w, stats, 1, menu + text(CLASS2_LEVEL))?;
    }
    w.tcall(callee::MEMBER_FLAGS, menu + CHAR, &[1, flags & 0xff, set & 0xff, clear & 0xff])?;
    let d = fpu::x87_copy(dt.to_bits());
    w.tcall(callee::PANEL_DRAW, menu, &[d])?;
    w.tcall(callee::EFFECT_ICONS, menu + CHAR, &[d, 1])?;
    // The other two members by the party's size.
    let p = party(w)?;
    match w.ri32(p)? {
        0 | 1 => {
            for off in [CHAR2, BACK2, LEVELUP2, CHANGE2, CHAR3, BACK3, LEVELUP3, CHANGE3] {
                visible(w, menu + off, false)?;
            }
        }
        2 => {
            other_slot(w, menu, 1, [CHAR2, LEVELUP2, BACK2, CHANGE2])?;
            for off in [CHAR3, BACK3, LEVELUP3, CHANGE3] {
                visible(w, menu + off, false)?;
            }
        }
        3 => {
            other_slot(w, menu, 1, [CHAR2, LEVELUP2, BACK2, CHANGE2])?;
            other_slot(w, menu, 2, [CHAR3, LEVELUP3, BACK3, CHANGE3])?;
        }
        _ => {}
    }
    w.exo_drop(name)
}

/// What virtual method decided, for the callers that log it (redemption menu log).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame15 {
    /// The two prompts' visible bits as written.
    pub prompts: (bool, bool),
    /// The inventory tab's and the journal tab's SetPulsingAlpha calls (None: the border pulses already).
    pub pulses: (Option<[u32; 3]>, Option<[u32; 3]>),
}

pub fn update15(w: &mut dyn World, menu: u32, _dt: f32) -> Res<Frame15> {
    let mut out = Frame15::default();
    let mut prologue = false;
    let mut second = false;
    let a = w.r32(APP_MANAGER)?;
    if a != 0 && w.r32(a + 8)? != 0 {
        let srv_app = server(w)?;
        let name = w.scratch(8)?;
        w.tcall(callee::MODULE_NAME, srv_app, &[name])?;
        let s = w.scratch(8)?;
        w.write(s, PROLOGUE_MODULE)?;
        w.w8(s + PROLOGUE_MODULE.len() as u32, 0)?;
        if w.tcall(callee::COMPARE_NO_CASE, name, &[s])? != 0 {
            prologue = true;
        }
        w.exo_drop(name)?;
    }
    let mut first = true;
    let a = w.r32(APP_MANAGER)?;
    if a != 0 && w.r32(a + 4)? != 0 && party(w)? != 0 {
        let p = party(w)?;
        first = w.ri32(p)? > 1;
    }
    let c = client(w)?;
    let gui = w.tcall(callee::GET_IN_GAME_GUI, c, &[])?;
    if w.r32(gui + 0x2c)? == 0 && prologue {
        first = false;
        second = true;
    }
    visible(w, menu + PROMPTS[0], first)?;
    visible(w, menu + PROMPTS[1], second)?;
    out.prompts = (first, second);
    let srv_app = server(w)?;
    let table = w.tcall(callee::GET_PARTY_TABLE, srv_app, &[])?;
    let items = w.tcall(callee::GET_PARTY_ITEMS, table, &[])?;
    let items = w.r32(items + 4)? != 0;
    out.pulses.0 = pulse(w, menu + LBLH[1] + 0x74, items)?;
    let c = client(w)?;
    let journal = w.tcall(callee::CLIENT_JOURNAL, c, &[])?;
    let changed = w.tcall(callee::JOURNAL_CHANGED, journal, &[])? != 0;
    out.pulses.1 = pulse(w, menu + LBLH[5] + 0x74, changed)?;
    Ok(out)
}

/// A tab border's pulse: stopped without a reason, started when it has one and its params' bit 2 is clear.
fn pulse(w: &mut dyn World, params: u32, on: bool) -> Res<Option<[u32; 3]>> {
    let args = if !on {
        [0, 0, 0]
    } else if (w.r32(params + 0x20)? >> 2) & 1 == 0 {
        [1, 0, 1]
    } else {
        return Ok(None);
    };
    w.tcall(F_SET_PULSING_ALPHA, params, &args)?;
    Ok(Some(args))
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- A world that records every call ------------------------------------------------------------------------

    use std::collections::HashMap;
    use tsl_gui::world::{GffList, Stop};

    /// Memory by byte, every call recorded (function, this, arguments) and answered by `answer`.
    struct Spy {
        mem: HashMap<u32, u8>,
        calls: Vec<(u32, u32, Vec<u32>)>,
        answer: fn(&mut Spy, u32, u32, &[u32]) -> u32,
        next: u32,
    }

    impl Spy {
        fn new(answer: fn(&mut Spy, u32, u32, &[u32]) -> u32) -> Spy {
            Spy { mem: HashMap::new(), calls: Vec::new(), answer, next: 0x1000_0000 }
        }
        fn block(&mut self, size: u32) -> u32 {
            let at = self.next;
            self.next += (size + 15) & !15;
            for i in 0..size {
                self.mem.insert(at + i, 0);
            }
            at
        }
        fn called(&self, f: u32) -> Vec<(u32, Vec<u32>)> {
            self.calls.iter().filter(|c| c.0 == f).map(|c| (c.1, c.2.clone())).collect()
        }
    }

    impl World for Spy {
        fn read(&mut self, at: u32, out: &mut [u8]) -> Res<()> {
            for (i, b) in out.iter_mut().enumerate() {
                *b = *self.mem.get(&(at.wrapping_add(i as u32))).ok_or(Stop::Fault(at))?;
            }
            Ok(())
        }
        fn write(&mut self, at: u32, data: &[u8]) -> Res<()> {
            for (i, b) in data.iter().enumerate() {
                self.mem.insert(at.wrapping_add(i as u32), *b);
            }
            Ok(())
        }
        fn call(&mut self, f: u32, _conv: Conv, this: u32, args: &[u32]) -> Res<u32> {
            self.calls.push((f, this, args.to_vec()));
            let answer = self.answer;
            Ok(answer(self, f, this, args))
        }
        fn gff_top(&mut self, _: u32) -> Res<Option<u32>> {
            Ok(None)
        }
        fn gff_struct(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<u32>> {
            Ok(None)
        }
        fn gff_list(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<GffList>> {
            Ok(None)
        }
        fn gff_list_count(&mut self, _: u32, _: &GffList) -> Res<u32> {
            Ok(0)
        }
        fn gff_list_element(&mut self, _: u32, _: &GffList, _: u32) -> Res<Option<u32>> {
            Ok(None)
        }
        fn gff_scalar(&mut self, _: u32, _: u32, _: &[u8], _: u32) -> Res<Option<u32>> {
            Ok(None)
        }
        fn gff_resref(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<[u8; 16]>> {
            Ok(None)
        }
        fn gff_string(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<Vec<u8>>> {
            Ok(None)
        }
        fn gff_vector(&mut self, _: u32, _: u32, _: &[u8]) -> Res<Option<[u32; 3]>> {
            Ok(None)
        }
        fn exo_set(&mut self, at: u32, text: Option<&[u8]>) -> Res<()> {
            match text {
                Some(t) => self.exo_init(at, t),
                None => self.write(at, &[0; 8]),
            }
        }
        fn exo_init(&mut self, at: u32, text: &[u8]) -> Res<()> {
            let p = self.block(text.len() as u32 + 1);
            self.write(p, text)?;
            self.w32(at, p)?;
            self.w32(at + 4, text.len() as u32 + 1)
        }
        fn exo_drop(&mut self, _: u32) -> Res<()> {
            Ok(())
        }
        fn tlk(&mut self, _: u32) -> Res<Vec<u8>> {
            Ok(Vec::new())
        }
        fn alloc(&mut self, size: u32) -> Res<u32> {
            Ok(self.block(size))
        }
        fn scratch(&mut self, size: u32) -> Res<u32> {
            Ok(self.block(size))
        }
    }

    /// The fake objects' addresses (each a block the answers below point at).
    const APPS: u32 = 0x2000_0000;
    const PARTY: u32 = 0x2000_1000;
    const GUI: u32 = 0x2000_2000;
    const ITEMS: u32 = 0x2000_3000;
    const MENU: u32 = 0x3000_0000;

    fn world(answer: fn(&mut Spy, u32, u32, &[u32]) -> u32) -> Spy {
        let mut w = Spy::new(answer);
        for (at, size) in [(APPS, 0x10u32), (PARTY, 4), (GUI, 0x30), (ITEMS, 8), (MENU, SIZE)] {
            for i in 0..size {
                w.mem.insert(at + i, 0);
            }
        }
        w.w32(APP_MANAGER, APPS).unwrap();
        w.w32(APPS + 4, 0x2000_0100).unwrap();
        w.w32(APPS + 8, 0x2000_0200).unwrap();
        w
    }

    /// The answers virtual method's callees give in the test below (the module's name from the menu's spare word at
    /// the journal's change from : set by each case).
    fn answer15(w: &mut Spy, f: u32, this: u32, args: &[u32]) -> u32 {
        match f {
            callee::MODULE_NAME => {
                let name: &[u8] = if w.r8(MENU + 0x4170).unwrap() != 0 { b"003ebo" } else { b"201TEL" };
                w.exo_init(args[0], name).unwrap();
                args[0]
            }
            // CExoString::CompareNoCase on the name (`this`) with the char* argument: 1 when equal.
            callee::COMPARE_NO_CASE => {
                let a = w.exo_get(this).unwrap();
                let mut b = Vec::new();
                while let Ok(c) = w.r8(args[0] + b.len() as u32) {
                    if c == 0 {
                        break;
                    }
                    b.push(c);
                }
                u32::from(a.eq_ignore_ascii_case(&b))
            }
            callee::GET_SW_PARTY => PARTY,
            callee::GET_IN_GAME_GUI => GUI,
            callee::GET_PARTY_ITEMS => ITEMS,
            callee::JOURNAL_CHANGED => u32::from(w.r8(MENU + 0x4171).unwrap() != 0),
            _ => 0,
        }
    }

    #[test]
    fn menu_update_is_menu_bars_prompts_and_pulses() {
        use crate::menu_bar::{self, Frame, Pulse};
        for prologue in [false, true] {
            for size in [0i32, 1, 2, 3, -1] {
                for screen in [0u32, 1, 6] {
                    for items in [false, true] {
                        for changed in [false, true] {
                            for (inv, jou) in [(false, false), (true, false), (false, true), (true, true)] {
                                let mut w = world(answer15);
                                w.w8(MENU + 0x4170, prologue as u8).unwrap();
                                w.w8(MENU + 0x4171, changed as u8).unwrap();
                                w.wi32(PARTY, size).unwrap();
                                w.w32(GUI + 0x2c, screen).unwrap();
                                w.w32(ITEMS + 4, items as u32).unwrap();
                                w.w32(MENU + LBLH[1] + 0x74 + 0x20, (inv as u32) << 2).unwrap();
                                w.w32(MENU + LBLH[5] + 0x74 + 0x20, (jou as u32) << 2).unwrap();
                                // Every other bit of the prompts' flag words set: only bit 1 may change.
                                for p in PROMPTS {
                                    w.w32(MENU + p + FLAGS, !VISIBLE).unwrap();
                                }
                                let out = update15(&mut w, MENU, 0.0).unwrap();
                                let f = Frame { prologue, party_size: Some(size), screen: screen as i32, has_party_items: items, journal_changed: changed };
                                let want = menu_bar::pad_prompts(&f);
                                let flags = (w.r32(MENU + PROMPTS[0] + FLAGS).unwrap(), w.r32(MENU + PROMPTS[1] + FLAGS).unwrap());
                                assert_eq!(flags, (!VISIBLE | (want.0 as u32) << 1, !VISIBLE | (want.1 as u32) << 1), "{f:?}");
                                assert_eq!(out.prompts, want);
                                let calls: Vec<(u32, Vec<u32>)> = w.called(F_SET_PULSING_ALPHA);
                                let mut expected = Vec::new();
                                for (pulse, label) in [(menu_bar::pulses(&f, inv, jou).0, LBLH[1]), (menu_bar::pulses(&f, inv, jou).1, LBLH[5])] {
                                    match pulse {
                                        Pulse::Start => expected.push((MENU + label + 0x74, vec![1, 0, 1])),
                                        Pulse::Stop => expected.push((MENU + label + 0x74, vec![0, 0, 0])),
                                        Pulse::Keep => {}
                                    }
                                }
                                assert_eq!(calls, expected, "{f:?} pulsing {inv} {jou}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// SetActiveControlID: only 0 <= index < count calls the panel's dispatch table +8, with the list's entry and the flag.
    #[test]
    fn set_active_control_id_takes_the_lists_entry() {
        let mut w = world(|_, _, _, _| 0);
        let list = w.block(0x20);
        for i in 0..8 {
            w.w32(list + 4 * i, 0x5000 + i).unwrap();
        }
        let vtable = w.block(0x10);
        w.w32(vtable + 8, F_SET_ACTIVE_CONTROL).unwrap();
        w.w32(MENU, vtable).unwrap();
        w.w32(MENU + 0x24, list).unwrap();
        w.wi32(MENU + 0x28, 8).unwrap();
        for index in [-1, 8, 9, i32::MIN] {
            set_active_control_id(&mut w, MENU, index, 1).unwrap();
        }
        assert!(w.calls.is_empty());
        set_active_control_id(&mut w, MENU, 3, 0).unwrap();
        set_active_control_id(&mut w, MENU, 7, 1).unwrap();
        assert_eq!(w.called(F_SET_ACTIVE_CONTROL), vec![(MENU, vec![0x5003, 0]), (MENU, vec![0x5007, 1])]);
    }

    #[test]
    fn a_pad_prompt_is_built_as_game_builds_it() {
        let mut w = world(|w, f, _, args| {
            if f == F_PAD_IS_PLAYSTATION {
                return 0x1234_5600;
            }
            if f == F_SET_FILL {
                // The picture's name, recorded in the menu's spare word for the check below.
                let name: [u8; 16] = w.rbytes(args[0]).unwrap();
                w.write(MENU + 0x4100, &name).unwrap();
            }
            0
        });
        let icon = MENU + PROMPTS[0];
        let vtable = w.block(0x100);
        for slot in [4u32, 0x88] {
            w.w32(vtable + slot, 0x00ab_0000 + slot).unwrap();
        }
        w.w32(icon, vtable).unwrap();
        w.w32(icon + FLAGS, 0xffff_ffff).unwrap();
        pad_prompt(&mut w, icon, MENU, b'y', [100, 200, 36, 36], 0, -50).unwrap();
        let order: Vec<u32> = w.calls.iter().map(|c| c.0).collect();
        assert_eq!(order, [F_PAD_IS_PLAYSTATION, 0x00ab_0004, F_SET_TEXT, F_SET_FILL, F_SET_FILL, 0x00ab_0088, F_ADD_CONTROL, F_TO_FRONT]);
        let name: [u8; 16] = w.rbytes(MENU + 0x4100).unwrap();
        assert_eq!(&name[..13], b"cus_button_y\0");
        let extent = w.calls[1].2[0];
        assert_eq!([w.ri32(extent).unwrap(), w.ri32(extent + 4).unwrap(), w.ri32(extent + 8).unwrap(), w.ri32(extent + 12).unwrap()], [100, 150, 48, 48]);
        assert_eq!(w.calls[5].2, [0]);
        assert_eq!(w.calls[6].2, [icon]);
        assert_eq!(w.calls[7].2, [icon]);
        assert_eq!(w.r32(icon + FLAGS).unwrap(), !HIGHLIGHTS);
    }


}
