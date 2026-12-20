//! Left out of the game's steps: the destructors of the local LBL_MAPVIEW label and CExoString
//! at the end (their memory is the world's scratch), and the exception frame.

use tsl_gui::addr;
use tsl_gui::fpu;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};

pub const SIZE: u32 = 0x15418;

// --- The vtables the constructor writes -------------------------------------------

/// CSWGuiMainInterface.
pub const VTABLE: u32 = 0x0099_dcc4;
/// CSWGuiMainInterface::CSWGuiActionMenuIos.
pub const ACTION_MENU_VTABLE: u32 = 0x0099_dc4c;
/// CSWGuiMainInterface::CSWGuiHelpPanel.
pub const HELP_PANEL_VTABLE: u32 = 0x0099_dbd4;
/// CSWGuiMainInterface::CSWGamepadMenuIos.
pub const PAD_MENU_VTABLE: u32 = 0x0099_dd3c;
/// CSWGuiCharButton's button.
pub const CHAR_BUTTON_VTABLE: u32 = 0x0099_ddb4;
/// CSWGuiProgressBarReveal (PB_VITn, PB_FORCEn).
pub const REVEAL_VTABLE: u32 = 0x0099_de5c;
/// CSWGuiLabelHilight.
pub const LABEL_HILIGHT_VTABLE: u32 = 0x0098_7e2c;

pub static VTABLES: &[(u32, &[u32])] = &[
    (VTABLE, &[
        0x0074a750, 0x0040e980, 0x0040ec00, 0x0040e770, 0x00681880, 0x00623320, 0x00623320, 0x00623320, 0x00623320, 0x00623320,
        0x00458940, 0x004558a0, 0x004558a0, 0x0074b3f0, 0x0074c320, 0x007469f0, 0x0074b3a0, 0x0040e7b0, 0x0040f3c0, 0x00753720,
        0x0040e7d0, 0x0040e7e0, 0x008878d0, 0x0040e800, 0x0040e820, 0x0040e840, 0x0040fc50, 0x00753010,
    ]),
    (ACTION_MENU_VTABLE, &[
        0x0087fdf0, 0x0040e980, 0x0040ec00, 0x0040e770, 0x00681880, 0x00623320, 0x00623320, 0x00623320, 0x00623320, 0x00623320,
        0x00458940, 0x004558a0, 0x004558a0, 0x0040ec90, 0x0040e770, 0x00747130, 0x0040eae0, 0x0040e7b0, 0x0040f3c0, 0x0040f4c0,
        0x0040e7d0, 0x0040e7e0, 0x008878d0, 0x0040e800, 0x0040e820, 0x0040e840, 0x0040fc50, 0x0040ffb0,
    ]),
    (HELP_PANEL_VTABLE, &[
        0x0087fdf0, 0x0040e980, 0x0040ec00, 0x0040e770, 0x00681880, 0x00623320, 0x00623320, 0x00623320, 0x00623320, 0x00623320,
        0x00458940, 0x004558a0, 0x004558a0, 0x0040ec90, 0x0040e770, 0x00746630, 0x0040eae0, 0x0040e7b0, 0x0040f3c0, 0x0040f4c0,
        0x0040e7d0, 0x0040e7e0, 0x008878d0, 0x0040e800, 0x0040e820, 0x0040e840, 0x0040fc50, 0x0040ffb0,
    ]),
    (PAD_MENU_VTABLE, &[
        0x0074a620, 0x0040e980, 0x0040ec00, 0x0040e770, 0x00681880, 0x00623320, 0x00623320, 0x00623320, 0x00623320, 0x00623320,
        0x00458940, 0x004558a0, 0x004558a0, 0x0040ec90, 0x00754930, 0x00754950, 0x0040eae0, 0x0040e7b0, 0x0040f3c0, 0x0040f4c0,
        0x0040e7d0, 0x0040e7e0, 0x008878d0, 0x0040e800, 0x0040e820, 0x0040e840, 0x0040fc50, 0x0040ffb0,
    ]),
    (CHAR_BUTTON_VTABLE, &[
        0x0074ad10, 0x00419ed0, 0x0042a470, 0x00418750, 0x00681880, 0x00623320, 0x00419130, 0x00419190, 0x00623320, 0x004192a0,
        0x004558a0, 0x004558a0, 0x00458940, 0x00414ba0, 0x00744b90, 0x0041a110, 0x0041a290, 0x00418d20, 0x00419f80, 0x00458940,
        0x004558a0, 0x004558a0, 0x00458940, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0,
        0x004558a0, 0x00418fe0, 0x004190a0, 0x00419240, 0x0041a210, 0x0041a270, 0x00744b40, 0x0042a470, 0x00419e90, 0x00419dc0,
    ]),
    (REVEAL_VTABLE, &[
        0x0074aa90, 0x0041bda0, 0x0042a470, 0x00419060, 0x00681880, 0x00623320, 0x00419130, 0x00419190, 0x00623320, 0x004192a0,
        0x004558a0, 0x004558a0, 0x00458940, 0x00414ba0, 0x0041bf40, 0x00418c50, 0x004185d0, 0x00418d20, 0x0041bb70, 0x004558a0,
        0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x004558a0, 0x00458940, 0x004558a0, 0x004558a0, 0x004558a0,
        0x004558a0, 0x00418fe0, 0x004190a0, 0x00419240, 0x004193f0, 0x00623320, 0x00419420, 0x0042a470, 0x0041b9a0, 0x0041b930,
    ]),
];

// --- The functions it calls ------------------------------------------------------------------------

const F_PANEL_CTOR: u32 = 0x0040_e5a0;
const F_PANEL_SET_EXTENT: u32 = 0x0040_e980;
const F_START_LOAD: u32 = 0x0040_ee40;
const F_STOP_LOAD: u32 = 0x0040_f5a0;
const F_LOAD_CONTROL: u32 = 0x0040_f620;
const F_ADD_CONTROL: u32 = 0x0040_fd80;
/// (the panel's control to the back of its list).
const F_TO_BACK: u32 = 0x0040_fe10;
const F_GET_SAFE_MARGIN: u32 = 0x0041_1f30;
const F_SET_CORNER: u32 = 0x0041_4680;
const F_SET_EDGE: u32 = 0x0041_4760;
const F_SET_FILL: u32 = 0x0041_4840;
const F_SET_PULSING_ALPHA: u32 = 0x0041_49f0;
const F_BORDER_CTOR: u32 = 0x0041_4a50;
const F_SET_TEXT: u32 = 0x0041_6e30;
const F_ADD_EVENT: u32 = 0x0041_8af0;
const F_ADD_CHILD: u32 = 0x0041_9330;
const F_LABEL_CTOR: u32 = 0x0041_9740;
const F_TOGGLE_CTOR: u32 = 0x0041_a330;
const F_BUTTON_CTOR: u32 = 0x0041_a510;
const F_PROGRESS_CTOR: u32 = 0x0041_b7f0;
/// CExoArrayList<T*>::CExoArrayList(0).
const F_PTR_LIST_CTOR: u32 = 0x0084_a640;
/// CClientExoApp::GetSWGuiManager.
const F_GET_SW_GUI_MANAGER: u32 = 0x0073_fea0;

pub const F_SHOW_ACTION_QUEUE: u32 = 0x0074_e910;
pub const F_SET_NAME_LABEL: u32 = 0x0074_2750;
pub const F_ACTION_NAME: u32 = 0x0074_cf00;
pub const F_ACTION_NAME_LAYOUT: u32 = 0x0074_cc90;
pub const F_PAD_LAYOUT: u32 = 0x0075_3d60;

/// The handlers the constructor binds (their bodies are other packages'; by address).
pub mod handler {
    /// A menu bar button or BTN_MINIMAP: (the screen it opens).
    pub const MENU_BUTTON: u32 = 0x0075_1580;
    /// BTN_CLEARONE / BTN_CLEARONE2 and BTN_CLEARALL.
    pub const CLEAR_ONE: u32 = 0x0075_2330;
    pub const CLEAR_ALL: u32 = 0x0075_23b0;
    /// TB_PAUSE, TB_SOLO, TB_STEALTH.
    pub const PAUSE: u32 = 0x0075_1ef0;
    pub const SOLO: u32 = 0x0075_1fa0;
    pub const STEALTH: u32 = 0x0075_1fe0;
    /// BTN_SWAPWEAPONS.
    pub const SWAP_WEAPONS: u32 = 0x0075_4db0;
    /// The pad action menu's 32 buttons.
    pub const ACTION_MENU_PICK: u32 = 0x0074_da00;
    /// The help panel's buttons (events 0x2e, 0x27, 0x28).
    pub const HELP_CLOSE: u32 = 0x0074_67c0;
    /// The button.
    pub const TIP_BUTTON: u32 = 0x0075_4df0;
    /// The party buttons (CSWGuiMainInterfaceChar::Initialize): click, 0x44, enter, leave.
    pub const CHAR_CLICK: u32 = 0x0075_2050;
    pub const VOID_RETURN: u32 = 0x0040_e770;
    pub const CHAR_HOVER: u32 = 0x0075_22c0;
    pub const CHAR_LEAVE: u32 = 0x0075_2300;
    /// The action slots (CSWGuiMainInterfaceAction::Initialize): LBL_ACTIONn's click, the
    /// button's leave; the enter, wheel up and wheel down by kind (action, target).
    pub const SLOT_CLICK: u32 = 0x0075_16b0;
    pub const SLOT_LEAVE: u32 = 0x0075_1b00;
    pub const ACTION_ENTER: u32 = 0x0075_1ab0;
    pub const ACTION_UP: u32 = 0x0075_1c30;
    pub const ACTION_DOWN: u32 = 0x0075_1ce0;
    pub const TARGET_ENTER: u32 = 0x0075_1bf0;
    pub const TARGET_UP: u32 = 0x0075_1d90;
    pub const TARGET_DOWN: u32 = 0x0075_1e40;
}

// --- The members (offsets in the object) -------------------------------------------------------------

/// The target menu (CSWGuiTargetActionMenu).
pub const TARGET_MENU: u32 = 0xcc;
/// The three party cells (CSWGuiCharButton, 0xde4 apart) and the fourth.
pub const CHARS: u32 = 0x1f34;
pub const CHAR_STRIDE: u32 = 0xde4;
pub const CHAR4: u32 = 0x48e0;
/// The reticle and the sticky reticle labels.
pub const RETICLE: u32 = 0x56c8;
pub const STICKY: u32 = 0x5810;
/// The floating texts' list.
pub const FLOATIES: u32 = 0x5960;
pub const MAPBORDER: u32 = 0x596c;
pub const MAP: u32 = 0x5ab4;
pub const ARROW: u32 = 0x5bfc;
/// LBL_MAPVIEW's extent (the label itself is the constructor's local).
pub const MAPVIEW_EXTENT: u32 = 0x5d44;
pub const MINIMAP: u32 = 0x5d5c;
pub const QUEUE: u32 = 0x5f2c;
pub const COMBAT_BG: u32 = 0x644c;
pub const COMBAT_HILIGHT: u32 = 0x66dc;
pub const CLEAR_ONE: u32 = 0x689c;
pub const CLEAR_ONE2: u32 = 0x6a6c;
pub const CLEAR_ALL: u32 = 0x6c3c;
pub const CMBTMODEMSG: u32 = 0x6f54;
pub const CMBTMSGBG: u32 = 0x709c;
/// The label CSWGuiLabel::Initialize copies from LBL_CMBTMODEMSG (the combat message's second
/// line, "48972").
pub const CMBTMSG2: u32 = 0x71e4;
/// The seven action slots (CSWGuiMainInterfaceAction, 0x750 apart; six are initialised).
pub const ACTIONS: u32 = 0x733c;
pub const ACTION_STRIDE: u32 = 0x750;
pub const ACTIONDESC: u32 = 0xa66c;
pub const ACTIONDESCBG: u32 = 0xa7b4;
/// The 13 indicators.
pub const INDICATORS: u32 = 0xa908;
pub const INDICATOR_STRIDE: u32 = 0x154;
/// BTN_EQU, BTN_INV, BTN_CHAR, BTN_ABI, BTN_MSG, BTN_JOU, BTN_MAP, BTN_OPT.
pub const MENU_BUTTONS: [u32; 8] = [0xba4c, 0xbc1c, 0xbdec, 0xbfbc, 0xc18c, 0xc35c, 0xc52c, 0xc6fc];
pub const MENUBG: u32 = 0xc8cc;
pub const ARROW_MARGIN: u32 = 0xca14;
pub const TB_PAUSE: u32 = 0xcb5c;
pub const TB_SOLO: u32 = 0xce24;
pub const TB_STEALTH: u32 = 0xd0ec;
pub const SWAPWEAPONS: u32 = 0xd3b4;
/// The minimap's hider picture.
pub const BLACKDOT: u32 = 0xd584;
pub const PAD_MENU: u32 = 0xd588;
pub const ACTION_MENU: u32 = 0xffb8;
pub const ACTION_MENU_BUTTONS: u32 = 0x1002c;
pub const ACTION_MENU_TABS: u32 = 0x13a2c;
pub const HELP_PANEL: u32 = 0x148b4;
pub const HELP_BUTTONS: [u32; 6] = [0x14920, 0x14af0, 0x14cc0, 0x14e90, 0x15060, 0x1523c];
pub const BUTTON_STRIDE: u32 = 0x1d0;

/// The anchor mode global the loads read.
const ANCHOR: u32 = addr::ANCHOR_MODE;
/// : the HUD.
pub const HUD_GLOBAL: u32 = 0x00a7_eaf0;
const FOCUS_OFF: u32 = 0x00a7_fd4c;
const FOCUS_ON: u32 = 0x00a7_fe18;
/// The help panel's border colour.
const TIP_COLOR: u32 = 0x00a7_fde8;

pub const STATIC_COLOURS: [(u32, [u32; 3]); 3] = [
    (FOCUS_OFF, [0x3ecc_cccd, 0x3ecc_cccd, 0x3e99_999a]),
    (FOCUS_ON, [0x3f80_0000; 3]),
    (TIP_COLOR, [0x3d4c_cccd, 0x3eb3_3333, 0x3e8a_3d71]),
];

/// What the game's start-up leaves for the constructor that a world made from nothing lacks: the
/// static initializers' colours and, with `vtables`, the six vtables of [`VTABLES`].
pub fn prepare(w: &mut dyn World, vtables: bool) -> Res<()> {
    for (at, c) in STATIC_COLOURS {
        for (i, v) in c.iter().enumerate() {
            w.w32(at + 4 * i as u32, *v)?;
        }
    }
    if vtables {
        for &(at, slots) in VTABLES {
            for (i, &f) in slots.iter().enumerate() {
                w.w32(at + 4 * i as u32, f)?;
            }
        }
    }
    Ok(())
}

/// A call the constructor makes into code that is not this package's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside {
    /// ShowActionQueue(0) on the HUD.
    ShowActionQueue,
    /// CSWGuiTargetActionMenu::SetNameLabel(CExoString at `text`) on the target menu.
    SetNameLabel { text: u32 },
    /// on the HUD: the action bar's name.
    ActionName { text: u32 },
    /// on the HUD: the name label's place.
    ActionNameLayout,
    PadLayout,
}

/// The [`Outside`] calls as the engine makes them (its functions at their addresses).
pub fn by_address(w: &mut dyn World, hud: u32, call: Outside) -> Res<()> {
    match call {
        Outside::ShowActionQueue => w.tcall(F_SHOW_ACTION_QUEUE, hud, &[0])?,
        Outside::SetNameLabel { text } => w.tcall(F_SET_NAME_LABEL, hud + TARGET_MENU, &[text])?,
        Outside::ActionName { text } => w.tcall(F_ACTION_NAME, hud, &[text])?,
        Outside::ActionNameLayout => w.tcall(F_ACTION_NAME_LAYOUT, hud, &[])?,
        Outside::PadLayout => w.tcall(F_PAD_LAYOUT, hud + PAD_MENU, &[1])?,
    };
    Ok(())
}

/// One LoadControl the constructor made: the tag, the control (its offset in the HUD; a load into
/// the local LBL_MAPVIEW label has none), the class built there, the add-to-panel flag and the
/// anchor mode in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Load {
    pub tag: String,
    pub offset: Option<u32>,
    pub class: Class,
    pub add: u32,
    pub anchor: u32,
}

/// What [`construct`] built, for the callers that find controls by tag.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub loads: Vec<Load>,
}

struct Ctor<'a> {
    w: &'a mut dyn World,
    hud: u32,
    anchor: u32,
    built: Built,
}

impl Ctor<'_> {
    fn at(&self, off: u32) -> u32 {
        self.hud + off
    }

    fn set_anchor(&mut self, mode: u32) -> Res<()> {
        self.anchor = mode;
        self.w.w32(ANCHOR, mode)
    }

    /// `CExoString(text)` in scratch.
    fn exo(&mut self, text: &[u8]) -> Res<u32> {
        let t = self.w.scratch(8)?;
        self.w.exo_init(t, text)?;
        Ok(t)
    }

    /// on `panel`.
    fn load(&mut self, panel: u32, control: u32, offset: Option<u32>, tag: &str, class: Class, add: u32) -> Res<()> {
        let t = self.exo(tag.as_bytes())?;
        self.load_exo(panel, control, offset, t, tag, class, add)
    }

    /// The same with the tag's CExoString already made (`t`, dropped after).
    #[allow(clippy::too_many_arguments)]
    fn load_exo(&mut self, panel: u32, control: u32, offset: Option<u32>, t: u32, tag: &str, class: Class, add: u32) -> Res<()> {
        self.w.tcall(F_LOAD_CONTROL, panel, &[control, t, add, 1])?;
        self.w.exo_drop(t)?;
        self.built.loads.push(Load { tag: tag.to_string(), offset, class, add, anchor: self.anchor });
        Ok(())
    }

    /// A load into the HUD panel of the member at `off`.
    fn load_member(&mut self, off: u32, tag: &str, class: Class, add: u32) -> Res<()> {
        let (panel, c) = (self.hud, self.at(off));
        self.load(panel, c, Some(off), tag, class, add)
    }

    /// `(word & !mask) | value` at the member's `off`.
    fn bits(&mut self, off: u32, mask: u32, value: u32) -> Res<()> {
        let at = self.at(off);
        self.w.wbits(at, mask, value)
    }

    /// A control's flag bit set to `on`.
    fn flag(&mut self, control: u32, bit: u32, on: bool) -> Res<()> {
        self.bits(control + 0x48, bit, if on { bit } else { 0 })
    }

    fn add_event(&mut self, control: u32, event: u32, handler: u32) -> Res<()> {
        let (c, hud) = (self.at(control), self.hud);
        self.w.tcall(F_ADD_EVENT, c, &[event, hud, handler])?;
        Ok(())
    }

    fn add_control(&mut self, panel: u32, control: u32) -> Res<()> {
        let (p, c) = (self.at(panel), self.at(control));
        self.w.tcall(F_ADD_CONTROL, p, &[c])?;
        Ok(())
    }

    /// The control's SetExtent with (x, y, w, h).
    fn set_extent(&mut self, control: u32, e: [i32; 4]) -> Res<()> {
        let r = self.w.scratch(16)?;
        for (i, v) in e.iter().enumerate() {
            self.w.wi32(r + 4 * i as u32, *v)?;
        }
        let c = self.at(control);
        self.w.vcall(c, 4, &[r])?;
        Ok(())
    }

    /// CSWGuiTextParams::SetText(CExoString("")) on the text params at `params`.
    fn clear_text(&mut self, params: u32) -> Res<()> {
        let t = self.exo(b"")?;
        let p = self.at(params);
        self.w.tcall(F_SET_TEXT, p, &[t])?;
        self.w.exo_drop(t)
    }

    /// CSWGuiBorderParams::Set{Corner,Edge,Fill}Image(CResRef(name), 0) on the params at `params`.
    fn image(&mut self, f: u32, params: u32, name: &[u8]) -> Res<()> {
        let r = self.w.scratch(16)?;
        self.w.write(r, &tsl_gui::funcs::draw::resref_of(name))?;
        let p = self.at(params);
        self.w.tcall(f, p, &[r, 0])?;
        Ok(())
    }

    fn tooltip(&mut self, control: u32, strref: u32, key: u32) -> Res<()> {
        let (a, b) = (self.at(control + 0x28), self.at(control + 0x34));
        self.w.w32(a, strref)?;
        self.w.w32(b, key)
    }

    /// The GUI manager (CClientExoApp::GetSWGuiManager on g_pAppManager's client app).
    fn manager(&mut self) -> Res<u32> {
        let apps = self.w.r32(addr::APP_MANAGER)?;
        let app = self.w.r32(apps + 4)?;
        self.w.tcall(F_GET_SW_GUI_MANAGER, app, &[])
    }

    fn screen(&mut self) -> Res<(i32, i32)> {
        let m = self.manager()?;
        let h = self.w.ri16(m + 0x6e)? as i32;
        let m = self.manager()?;
        let w = self.w.ri16(m + 0x6c)? as i32;
        Ok((w, h))
    }
}

fn each(w: &mut dyn World, at: u32, size: u32, count: u32, ctor: &mut dyn FnMut(&mut dyn World, u32) -> Res<()>) -> Res<()> {
    for i in 0..count {
        ctor(w, at + i * size)?;
    }
    Ok(())
}

fn label(w: &mut dyn World, at: u32) -> Res<()> {
    w.tcall(F_LABEL_CTOR, at, &[])?;
    Ok(())
}

fn button(w: &mut dyn World, at: u32) -> Res<()> {
    w.tcall(F_BUTTON_CTOR, at, &[])?;
    Ok(())
}

fn list(w: &mut dyn World, at: u32) -> Res<()> {
    w.w32(at + 4, 0)?;
    w.w32(at + 8, 0)?;
    w.w32(at, 0)
}

/// CExoString::CExoString: null text, length 0.
fn exo_empty(w: &mut dyn World, at: u32) -> Res<()> {
    w.w32(at, 0)?;
    w.w32(at + 4, 0)
}

fn action_ctor(w: &mut dyn World, at: u32) -> Res<()> {
    for off in [0, 0x1d0, 0x3a0, 0x570] {
        button(w, at + off)?;
    }
    w.w8(at + 0x744, 0)?;
    w.w32(at + 0x748, 0)?;
    w.w8(at + 0x74d, 1)?;
    w.w8(at + 0x74c, 0)
}

/// CSWGuiProgressBarReveal::CSWGuiProgressBarReveal.
fn reveal_ctor(w: &mut dyn World, at: u32) -> Res<()> {
    w.tcall(F_PROGRESS_CTOR, at, &[])?;
    w.w32(at, REVEAL_VTABLE)?;
    for off in [0x168, 0x164, 0x160, 0x15c] {
        w.w32(at + off, 0)?;
    }
    Ok(())
}

/// CSWGuiCharButton::CSWGuiCharButton: the party cell (the in-game menu bar's constructor builds one too:
/// menu_ctor.rs).
pub fn char_button_ctor(w: &mut dyn World, at: u32) -> Res<()> {
    exo_empty(w, at + 0x18)?;
    exo_empty(w, at + 0x20)?;
    each(w, at + 0x28, 0x148, 5, &mut label)?;
    each(w, at + 0x690, 0x16c, 2, &mut reveal_ctor)?;
    label(w, at + 0x968)?;
    label(w, at + 0xab0)?;
    button(w, at + 0xbf8)?;
    w.w32(at + 0xbf8, CHAR_BUTTON_VTABLE)?;
    exo_empty(w, at + 0xdcc)
}

/// CSWGuiTargetActionMenu::CSWGuiTargetActionMenu.
fn target_menu_ctor(w: &mut dyn World, at: u32) -> Res<()> {
    each(w, at, 0xc, 3, &mut list)?;
    each(w, at + 0x54, 0x750, 3, &mut action_ctor)?;
    for off in [0x1654, 0x1650, 0x164c, 0x1648, 0x1664, 0x1660, 0x165c, 0x1658] {
        w.w32(at + off, 0)?;
    }
    label(w, at + 0x1668)?;
    label(w, at + 0x17b0)?;
    label(w, at + 0x18f8)?;
    w.tcall(F_PROGRESS_CTOR, at + 0x1a40, &[])?;
    for kind in 0..4 {
        for i in 0..3 {
            w.w32(at + 0x24 + kind * 0xc + i * 4, u32::MAX)?;
        }
    }
    w.w8(at + 0x1baa, 0xff)?;
    w.w8(at + 0x1bab, 0)?;
    w.wbits(at + 0x1bac, 2, 0)?;
    w.wbits(at + 0x1bac, 1, 0)?;
    w.wf32(at + 0x1b9c, -1.0)?;
    w.wf32(at + 0x1ba0, -1.0)
}

fn pad_menu_ctor(w: &mut dyn World, at: u32, manager: u32, hud: u32) -> Res<()> {
    w.tcall(F_PANEL_CTOR, at, &[manager])?;
    w.w32(at, PAD_MENU_VTABLE)?;
    w.w32(at + 0x78, hud)?;
    button(w, at + 0x80)?;
    each(w, at + 0x250, 0x1d0, 8, &mut button)?;
    each(w, at + 0x10d0, 0x1d0, 8, &mut button)?;
    each(w, at + 0x1f50, 0x1d0, 3, &mut button)?;
    each(w, at + 0x24c0, 0x1d0, 3, &mut button)?;
    w.w32(at + 0x68, u32::MAX)?;
    w.w32(at + 0x74, 0)
}

pub fn focus_colour(w: &mut dyn World, slot: u32, on: bool) -> Res<()> {
    w.w8(slot + 0x74c, on as u8)?;
    let from = if on { FOCUS_ON } else { FOCUS_OFF };
    for i in 0..3 {
        let v = w.r32(from + 4 * i)?;
        w.w32(slot + 0x98 + 4 * i, v)?;
    }
    Ok(())
}

/// The tooltip strref and key of an action slot's LBL by its number ( jump table
/// 4 and 5 have no key, 9 and above nothing).
pub fn slot_tooltip(n: u32) -> Option<(u32, Option<u32>)> {
    Some(match n {
        0 => (0xbea3, Some(0xe8)),
        1 => (0xbea4, Some(0xea)),
        2 => (0xbea5, Some(0xee)),
        3 => (0xbea6, Some(0xec)),
        4 => (0x1e849, None),
        5 => (0x1e84a, None),
        6 => (0xbe98, Some(0xe2)),
        7 => (0xbea7, Some(0xe4)),
        8 => (0xbea8, Some(0xe6)),
        _ => return None,
    })
}

impl Ctor<'_> {
    fn action_initialize(&mut self, slot: u32, n: u32, target: bool) -> Res<()> {
        let at = self.at(slot);
        self.w.w32(at + 0x748, target as u32)?;
        let kind = if target { "TARGET" } else { "ACTION" };
        let add = (!target) as u32;
        let hud = self.hud;
        for (off, fmt) in [(0u32, "BTN_{}{}"), (0x1d0, "LBL_{}{}"), (0x3a0, "BTN_{}UP{}"), (0x570, "BTN_{}DOWN{}")] {
            let tag = fmt.replacen("{}", kind, 1).replacen("{}", &n.to_string(), 1);
            self.load(hud, at + off, Some(slot + off), &tag, Class::Button, add)?;
        }
        let mut n = n;
        if target {
            for off in [0x1d0, 0x3a0, 0x570] {
                self.w.tcall(F_ADD_CHILD, at, &[at + off])?;
                self.w.w32(at + off + 0x18, at)?;
            }
            n += 6;
        }
        let (enter, up, down) = if target {
            (handler::TARGET_ENTER, handler::TARGET_UP, handler::TARGET_DOWN)
        } else {
            (handler::ACTION_ENTER, handler::ACTION_UP, handler::ACTION_DOWN)
        };
        // LBL_.
        self.flag(slot + 0x1d0, 4, false)?;
        self.add_event(slot + 0x1d0, 0x27, handler::SLOT_CLICK)?;
        self.add_event(slot + 0x1d0, 0, enter)?;
        self.add_event(slot + 0x1d0, 0x1f4, up)?;
        self.add_event(slot + 0x1d0, 0x1f5, down)?;
        self.w.w32(at + 0x22c, n)?;
        // BTN_ (+0).
        self.flag(slot, 4, false)?;
        self.add_event(slot, 0, enter)?;
        self.add_event(slot, 0x1f4, up)?;
        self.add_event(slot, 0x1f5, down)?;
        self.add_event(slot, 1, handler::SLOT_LEAVE)?;
        self.w.w32(at + 0x5c, n)?;
        // BTN_UP.
        self.flag(slot + 0x3a0, 4, false)?;
        self.add_event(slot + 0x3a0, 0x27, up)?;
        self.add_event(slot + 0x3a0, 0, enter)?;
        self.add_event(slot + 0x3a0, 0x1f4, up)?;
        self.add_event(slot + 0x3a0, 0x1f5, down)?;
        self.w.w32(at + 0x3fc, n)?;
        // BTN_DOWN.
        self.flag(slot + 0x570, 4, false)?;
        self.add_event(slot + 0x570, 0x27, down)?;
        self.add_event(slot + 0x570, 0, enter)?;
        self.add_event(slot + 0x570, 0x1f4, up)?;
        self.add_event(slot + 0x570, 0x1f5, down)?;
        // The arrows' fill angle (180.0: the down arrow is the up arrow turned).
        self.w.wf32(at + 0x600, 180.0)?;
        self.w.wf32(at + 0x678, 180.0)?;
        self.w.w32(at + 0x5cc, n)?;
        self.w.w32(at + 0x3c8, 0xbe90)?;
        self.w.w32(at + 0x3d4, 0xf8)?;
        self.w.w32(at + 0x598, 0xbea2)?;
        self.w.w32(at + 0x5a4, 0xf9)?;
        if let Some((strref, key)) = slot_tooltip(n) {
            self.w.w32(at + 0x1f8, strref)?;
            if let Some(k) = key {
                self.w.w32(at + 0x204, k)?;
            }
        }
        Ok(())
    }

    fn char_initialize(&mut self, cell: u32, n: u32) -> Res<()> {
        let at = self.at(cell);
        for (off, tag, class, add) in [
            (0x548, "LBL_CHAR", Class::Label, 1),
            (0x690, "PB_VIT", Class::Progress, 1),
            (0x7fc, "PB_FORCE", Class::Progress, 1),
            (0x400, "LBL_LEVELUP", Class::Label, 1),
            (0x28, "LBL_BACK", Class::Label, 1),
            (0x170, "LBL_DEBILATATED", Class::Label, 1),
            (0x2b8, "LBL_DISABLED", Class::Label, 1),
            (0x968, "LBL_CMBTEFCTINC", Class::Label, 0),
            (0xab0, "LBL_CMBTEFCTRED", Class::Label, 0),
            (0xbf8, "BTN_CHAR", Class::Button, 1),
        ] {
            let hud = self.hud;
            self.load(hud, at + off, Some(cell + off), &format!("{tag}{n}"), class, add)?;
        }
        // LBL_LEVELUP's border params.
        self.w.tcall(F_SET_PULSING_ALPHA, at + 0x474, &[1, 0, 1])?;
        let back = self.w.rext(at + 0x54c)?;
        for icon in [0x968u32, 0xab0] {
            let e = self.w.rext(at + icon + 4)?;
            let r = [e.left - back.left, e.top - back.top, e.width, e.height];
            self.set_extent(cell + icon, r)?;
        }
        let vit = self.w.rext(at + 0x694)?;
        let (sx, sy) = (self.w.rf32(self.hud + 0x1c9c)?, self.w.rf32(self.hud + 0x1ca0)?);
        self.w.w16(at + 0xdd6, fpu::ftol(vit.left as f64 * sx as f64) as u16)?;
        self.w.w16(at + 0xdd4, fpu::ftol(vit.top as f64 * sy as f64) as u16)?;
        self.w.w32(at + 0xc54, n)?;
        self.flag(cell + 0xbf8, 4, false)?;
        self.add_event(cell + 0xbf8, 0x27, handler::CHAR_CLICK)?;
        self.add_event(cell + 0xbf8, 0x44, handler::VOID_RETURN)?;
        self.add_event(cell + 0xbf8, 0, handler::CHAR_HOVER)?;
        self.add_event(cell + 0xbf8, 1, handler::CHAR_LEAVE)?;
        self.w.w32(at + 0xbf8 + 0x1d0, at)?;
        for off in [0, 4, 8, 0xc, 0x10, 0x14, 0xde0] {
            self.w.w32(at + off, 0)?;
        }
        Ok(())
    }

    fn indicator_initialize(&mut self, ind: u32, kind: u8) -> Res<()> {
        let at = self.at(ind);
        self.w.w8(at + 0x150, kind)?;
        let tag = match kind {
            0 => "LBL_JOURNAL",
            1 => "LBL_CASH",
            2 => "LBL_PLOTXP",
            3 => "LBL_STEALTHXP",
            4 => "LBL_DARKSHIFT",
            5 => "LBL_LIGHTSHIFT",
            6 => {
                self.flag(ind, 2, false)?;
                return Ok(());
            }
            7 => "LBL_ITEMRCVD",
            8 => "LBL_ITEMLOST",
            _ => "",
        };
        let hud = self.hud;
        // Kinds 9 and above load with the string as the function's start made it (CExoString:
        // no text), the others after its operator=.
        let t = self.w.scratch(8)?;
        if tag.is_empty() {
            exo_empty(self.w, t)?;
        } else {
            self.w.exo_init(t, tag.as_bytes())?;
        }
        self.load_exo(hud, at, Some(ind), t, tag, Class::Label, 1)?;
        self.flag(ind, 2, false)?;
        self.w.tcall(F_SET_PULSING_ALPHA, at + 0x74, &[1, 0, 1])?;
        Ok(())
    }

    fn target_menu_initialize(&mut self) -> Res<()> {
        let m = self.at(TARGET_MENU);
        let hud = self.hud;
        self.w.w32(m + 0x1644, hud)?;
        for i in 0..3 {
            let slot = TARGET_MENU + 0x54 + i * ACTION_STRIDE;
            self.action_initialize(slot, i, true)?;
            let s = self.at(slot);
            focus_colour(self.w, s, false)?;
        }
        for (off, tag, class) in [(0x1668, "LBL_NAME", Class::Label), (0x17b0, "LBL_NAMEBG", Class::Label), (0x18f8, "LBL_HEALTHBG", Class::Label), (0x1a40, "PB_HEALTH", Class::Progress)] {
            self.load(hud, m + off, Some(TARGET_MENU + off), tag, class, 0)?;
        }
        let v = self.w.r32(m + 0x1674)?;
        self.w.w32(m + 0x1650, v)?;
        // LBL_NAME's top plus height, as a byte; then PB_HEALTH's top and the first slot
        // button's top less it.
        let name = (self.w.r32(m + 0x1670)? as u8).wrapping_add(self.w.r32(m + 0x1678)? as u8);
        let health = self.w.r32(m + 0x1a48)? as u8;
        self.w.w8(m + 0x1ba8, health.wrapping_sub(name))?;
        let first = self.w.r32(m + 0x5c)? as u8;
        self.w.w8(m + 0x1ba9, first.wrapping_sub(name))?;
        Ok(())
    }
}

pub fn char_initialize_in(w: &mut dyn World, panel: u32, cell: u32, n: u32, anchor: u32) -> Res<Vec<Load>> {
    let mut c = Ctor { w, hud: panel, anchor, built: Built::default() };
    c.char_initialize(cell, n)?;
    Ok(c.built.loads)
}

/// CSWGuiMainInterface's constructor on the block at `hud` (uninitialised memory, as from the
/// game's operator new), for the GUI manager `manager`. `outside` runs the [`Outside`] calls.
pub fn construct(w: &mut dyn World, hud: u32, manager: u32, outside: &mut dyn FnMut(&mut dyn World, Outside) -> Res<()>) -> Res<Built> {
    let mut c = Ctor { w, hud, anchor: 0, built: Built::default() };
    construct_in(&mut c, manager, outside)?;
    Ok(c.built)
}

fn construct_in(c: &mut Ctor, manager: u32, outside: &mut dyn FnMut(&mut dyn World, Outside) -> Res<()>) -> Res<()> {
    let hud = c.hud;
    // --- The members, in the order the engine constructs them ---------------------------------------------
    c.w.tcall(F_PANEL_CTOR, hud, &[manager])?;
    c.w.w32(hud, VTABLE)?;
    each(c.w, hud + 0x78, 0xc, 7, &mut list)?;
    target_menu_ctor(c.w, hud + TARGET_MENU)?;
    each(c.w, hud + 0x1ca4, 0x148, 2, &mut label)?;
    each(c.w, hud + CHARS, CHAR_STRIDE, 3, &mut char_button_ctor)?;
    char_button_ctor(c.w, hud + CHAR4)?;
    label(c.w, hud + RETICLE)?;
    label(c.w, hud + STICKY)?;
    c.w.tcall(F_PTR_LIST_CTOR, hud + FLOATIES, &[0])?;
    label(c.w, hud + MAPBORDER)?;
    label(c.w, hud + MAP)?;
    label(c.w, hud + ARROW)?;
    for off in [0xc, 8, 4, 0] {
        c.w.w32(hud + MAPVIEW_EXTENT + off, 0)?;
    }
    button(c.w, hud + MINIMAP)?;
    each(c.w, hud + QUEUE, 0x148, 4, &mut label)?;
    each(c.w, hud + COMBAT_BG, 0x148, 2, &mut label)?;
    label(c.w, hud + COMBAT_HILIGHT)?;
    c.w.w32(hud + COMBAT_HILIGHT, LABEL_HILIGHT_VTABLE)?;
    c.w.tcall(F_BORDER_CTOR, hud + COMBAT_HILIGHT + 0x148, &[])?;
    for off in [CLEAR_ONE, CLEAR_ONE2, CLEAR_ALL] {
        button(c.w, hud + off)?;
    }
    for off in [0x6e0c, CMBTMODEMSG, CMBTMSGBG, CMBTMSG2] {
        label(c.w, hud + off)?;
    }
    each(c.w, hud + ACTIONS, ACTION_STRIDE, 7, &mut action_ctor)?;
    label(c.w, hud + ACTIONDESC)?;
    label(c.w, hud + ACTIONDESCBG)?;
    each(c.w, hud + INDICATORS, INDICATOR_STRIDE, 13, &mut label)?;
    for off in MENU_BUTTONS {
        button(c.w, hud + off)?;
    }
    label(c.w, hud + MENUBG)?;
    label(c.w, hud + ARROW_MARGIN)?;
    for off in [TB_PAUSE, TB_SOLO, TB_STEALTH] {
        c.w.tcall(F_TOGGLE_CTOR, hud + off, &[])?;
    }
    button(c.w, hud + SWAPWEAPONS)?;
    pad_menu_ctor(c.w, hud + PAD_MENU, manager, hud)?;
    // CSWGuiActionMenuIos.
    let am = hud + ACTION_MENU;
    c.w.tcall(F_PANEL_CTOR, am, &[manager])?;
    c.w.w32(am, ACTION_MENU_VTABLE)?;
    c.w.w32(am + 0x70, hud)?;
    c.w.w32(am + 0x68, u32::MAX)?;
    c.w.w32(am + 0x6c, 0)?;
    each(c.w, hud + ACTION_MENU_BUTTONS, BUTTON_STRIDE, 0x20, &mut button)?;
    each(c.w, hud + ACTION_MENU_TABS, BUTTON_STRIDE, 2, &mut button)?;
    each(c.w, hud + 0x13dcc, BUTTON_STRIDE, 2, &mut button)?;
    button(c.w, hud + 0x1416c)?;
    each(c.w, hud + 0x1433c, BUTTON_STRIDE, 2, &mut button)?;
    button(c.w, hud + 0x146e4)?;
    // CSWGuiHelpPanel.
    let hp = hud + HELP_PANEL;
    c.w.tcall(F_PANEL_CTOR, hp, &[manager])?;
    c.w.w32(hp, HELP_PANEL_VTABLE)?;
    c.w.w32(hp + 0x68, hud)?;
    for off in HELP_BUTTONS {
        button(c.w, hud + off)?;
    }
    // The locals: a CExoString and the label LBL_MAPVIEW is loaded into.
    let local_string = c.w.scratch(8)?;
    exo_empty(c.w, local_string)?;
    let mapview = c.w.scratch(tsl_gui::obj::label::SIZE)?;
    label(c.w, mapview)?;
    c.w.w32(HUD_GLOBAL, hud)?;
    c.w.wf32(hud + 0x1c9c, 1.0)?;
    c.w.wf32(hud + 0x1ca0, 1.0)?;
    let (mw, mh) = (c.w.ri16(manager + 0x6c)? as f64, c.w.ri16(manager + 0x6e)? as f64);
    let (dw, dh) = (c.w.r32(addr::DESIGN_WIDTH)? as f64, c.w.r32(addr::DESIGN_HEIGHT)? as f64);
    let (sx, sy) = (fpu::div_f32(mw, dw), fpu::div_f32(mh, dh));
    c.w.wf32(hud + 0x1c9c, sx)?;
    c.w.wf32(hud + 0x1ca0, sy)?;

    // --- The loads -----------------------------------------------------------------------------------
    c.set_anchor(1)?;
    let r = c.w.scratch(16)?;
    c.w.write(r, &tsl_gui::funcs::draw::resref_of(b"mipc28x6_p"))?;
    c.w.tcall(F_START_LOAD, hud, &[r, 1, 1])?;
    c.bits(0x48, 1, 1)?;
    for i in 0..6 {
        let slot = ACTIONS + i * ACTION_STRIDE;
        c.action_initialize(slot, i, false)?;
        let s = c.at(slot);
        focus_colour(c.w, s, false)?;
    }
    for i in 0..3 {
        c.char_initialize(CHARS + i * CHAR_STRIDE, i + 1)?;
    }
    c.set_anchor(4)?;
    c.char_initialize(CHAR4, 4)?;
    for i in 0..4 {
        c.load_member(QUEUE + i * 0x148, &format!("LBL_QUEUE{i}"), Class::Label, 1)?;
    }
    c.set_anchor(1)?;
    for i in 0..13u32 {
        c.indicator_initialize(INDICATORS + i * INDICATOR_STRIDE, i as u8)?;
    }
    c.target_menu_initialize()?;
    let text = c.exo(b"")?;
    outside(c.w, Outside::SetNameLabel { text })?;
    c.w.exo_drop(text)?;
    c.load_member(0x1ca4, "LBL_MOULDING1", Class::Label, 1)?;
    c.load_member(0x1dec, "LBL_MOULDING3", Class::Label, 1)?;
    c.set_anchor(4)?;
    for (off, tag, class) in [
        (COMBAT_BG, "LBL_COMBATBG2", Class::Label),
        (COMBAT_BG + 0x148, "LBL_COMBATBG3", Class::Label),
        (CLEAR_ONE, "BTN_CLEARONE", Class::Button),
        (CLEAR_ONE2, "BTN_CLEARONE2", Class::Button),
        (CLEAR_ALL, "BTN_CLEARALL", Class::Button),
        (ACTIONDESC, "LBL_ACTIONDESC", Class::Label),
        (ACTIONDESCBG, "LBL_ACTIONDESCBG", Class::Label),
    ] {
        c.load_member(off, tag, class, 1)?;
    }
    c.set_anchor(1)?;
    c.load_member(MAPBORDER, "LBL_MAPBORDER", Class::Label, 1)?;
    c.load_member(ARROW, "LBL_ARROW", Class::Label, 0)?;
    c.load_member(MAP, "LBL_MAP", Class::Label, 0)?;
    c.load(hud, mapview, None, "LBL_MAPVIEW", Class::Label, 0)?;
    c.load_member(MINIMAP, "BTN_MINIMAP", Class::Button, 1)?;
    c.load_member(CMBTMODEMSG, "LBL_CMBTMODEMSG", Class::Label, 1)?;
    c.w.vcall(hud + CMBTMSG2, 0x98, &[hud + CMBTMODEMSG + 4, hud + CMBTMODEMSG, 1.0f32.to_bits()])?;
    c.load_member(CMBTMSGBG, "LBL_CMBTMSGBG", Class::Label, 1)?;
    for off in [CMBTMODEMSG, CMBTMSGBG, CMBTMSG2] {
        c.flag(off, 2, false)?;
    }
    // CTlkTable::GetSimpleString(48972) into the second line's text.
    let line = c.w.tlk(0xbf4c)?;
    let t = c.exo(&line)?;
    c.w.tcall(F_SET_TEXT, hud + CMBTMSG2 + 0xd8 + 0x18, &[t])?;
    c.w.exo_drop(t)?;
    for (off, tag) in [
        (MENU_BUTTONS[0], "BTN_EQU"),
        (MENU_BUTTONS[1], "BTN_INV"),
        (MENU_BUTTONS[2], "BTN_CHAR"),
        (MENU_BUTTONS[3], "BTN_ABI"),
        (MENU_BUTTONS[4], "BTN_MSG"),
        (MENU_BUTTONS[5], "BTN_JOU"),
        (MENU_BUTTONS[6], "BTN_MAP"),
        (MENU_BUTTONS[7], "BTN_OPT"),
    ] {
        c.load_member(off, tag, Class::Button, 1)?;
    }
    c.load_member(MENUBG, "LBL_MENUBG", Class::Label, 1)?;
    c.load_member(ARROW_MARGIN, "LBL_ARROW_MARGIN", Class::Label, 1)?;
    c.load_member(TB_PAUSE, "TB_PAUSE", Class::Toggle, 1)?;
    c.load_member(TB_SOLO, "TB_SOLO", Class::Toggle, 1)?;
    c.load_member(TB_STEALTH, "TB_STEALTH", Class::Toggle, 1)?;
    c.load_member(SWAPWEAPONS, "BTN_SWAPWEAPONS", Class::Button, 1)?;
    c.w.tcall(F_STOP_LOAD, hud, &[])?;
    c.set_anchor(0)?;

    // --- After the loads ---------------------------------------------------------------------------------
    // The reticle's margins: LBL_ARROW_MARGIN's x; LBL_MENUBG's bottom; the panel's
    // manager's width less twice the x; TB_PAUSE's top less that bottom.
    let x = c.w.ri32(hud + ARROW_MARGIN + 4)?;
    let y = c.w.ri32(hud + MENUBG + 8)?.wrapping_add(c.w.ri32(hud + MENUBG + 0x10)?);
    let h = c.w.ri32(hud + TB_PAUSE + 8)?.wrapping_sub(y);
    let pm = c.w.r32(hud + 0x1c)?;
    let w = (c.w.ri16(pm + 0x6c)? as i32).wrapping_sub(x.wrapping_shl(1));
    for (i, v) in [x, y, w, h].iter().enumerate() {
        c.w.wi32(hud + 0x1724 + 4 * i as u32, *v)?;
    }
    c.add_control(0, CMBTMSG2)?;
    if c.w.ri16(manager + 0x6c)? >= 0x400 {
        let r = c.w.scratch(16)?;
        let (px, py) = (c.w.ri32(hud + 4)?, c.w.ri32(hud + 8)?);
        let (sw, sh) = (c.w.r32(addr::SCREEN_WIDTH)?, c.w.r32(addr::SCREEN_HEIGHT)?);
        for (i, v) in [px as u32, py as u32, sw, sh].iter().enumerate() {
            c.w.w32(r + 4 * i as u32, *v)?;
        }
        c.w.tcall(F_PANEL_SET_EXTENT, hud, &[r])?;
    }
    let pm = c.w.r32(hud + 0x1c)?;
    let (m1, m2) = (c.w.scratch(16)?, c.w.scratch(16)?);
    c.w.tcall(F_GET_SAFE_MARGIN, pm, &[m1, m2])?;
    c.w.w8(hud + 0xa900, 0)?;
    c.w.wf32(hud + 0x7334, -1.0)?;
    // LBL_MAP's .gui size and LBL_MAPVIEW's extent.
    let v = c.w.r32(hud + MAP + 0x10)?;
    c.w.w32(hud + 0x5d58, v)?;
    let v = c.w.r32(hud + MAP + 0xc)?;
    c.w.w32(hud + 0x5d54, v)?;
    for i in 0..4 {
        let v = c.w.r32(mapview + 4 + 4 * i)?;
        c.w.w32(hud + MAPVIEW_EXTENT + 4 * i, v)?;
    }
    // LBL_ARROW centred in the view (C division by two).
    let a = c.w.rext(hud + ARROW + 4)?;
    let ax = c.w.ri32(hud + MAPVIEW_EXTENT + 8)?.wrapping_sub(a.width) / 2;
    let ay = c.w.ri32(hud + MAPVIEW_EXTENT + 0xc)?.wrapping_sub(a.height) / 2;
    c.set_extent(ARROW, [ax, ay, a.width, a.height])?;
    // The reticle: fill stretched, mouse transparent, added.
    c.bits(RETICLE + 0x60 + 0x14 + 0x20, 3, 2)?;
    c.flag(RETICLE, 0x20, true)?;
    c.add_control(0, RETICLE)?;
    // The sticky reticle: 16 x 16, stretched, mouse transparent, hidden, added.
    c.set_extent(STICKY, [0, 0, 0x10, 0x10])?;
    c.bits(STICKY + 0x60 + 0x14 + 0x20, 3, 2)?;
    c.flag(STICKY, 0x20, true)?;
    c.flag(STICKY, 2, false)?;
    c.add_control(0, STICKY)?;
    c.w.w32(hud + 0x5958, 0x7f00_0000)?;
    c.w.w32(hud + 0x68, 0x7f00_0000)?;
    c.w.w32(hud + 0x6c, 0x7f00_0000)?;
    c.w.wf32(hud + 0x595c, -1.0)?;
    c.w.wf32(hud + 0x70, -1.0)?;
    for i in 0..7 {
        c.w.w32(hud + 0x1c7c + 4 * i, u32::MAX)?;
    }
    c.bits(0xa904, 2, 2)?;
    c.w.wf32(hud + 0x56c4, 0.0)?;
    outside(c.w, Outside::ShowActionQueue)?;
    c.w.w32(hud + 0x7338, 0x1b2c7)?;
    c.w.w32(hud + 0x732c, 0)?;
    // The menu bar's buttons and the minimap's: (BTN_JOU before BTN_MSG), then each
    // one's flag bit 2 cleared in the same order.
    let menu = [MENU_BUTTONS[0], MENU_BUTTONS[1], MENU_BUTTONS[2], MENU_BUTTONS[3], MENU_BUTTONS[5], MENU_BUTTONS[4], MENU_BUTTONS[6], MENU_BUTTONS[7], MINIMAP];
    for off in menu {
        c.add_event(off, 0x27, handler::MENU_BUTTON)?;
    }
    for off in menu {
        c.flag(off, 4, false)?;
    }
    c.add_event(CLEAR_ONE, 0x27, handler::CLEAR_ONE)?;
    c.add_event(CLEAR_ONE2, 0x27, handler::CLEAR_ONE)?;
    c.add_event(CLEAR_ALL, 0x27, handler::CLEAR_ALL)?;
    for off in [CLEAR_ONE, CLEAR_ONE2, CLEAR_ALL] {
        c.flag(off, 4, false)?;
    }
    c.flag(ARROW_MARGIN, 2, false)?;
    c.flag(ARROW_MARGIN, 4, false)?;
    c.add_event(TB_PAUSE, 0x27, handler::PAUSE)?;
    c.add_event(TB_SOLO, 0x27, handler::SOLO)?;
    c.add_event(TB_STEALTH, 0x27, handler::STEALTH)?;
    for off in [TB_PAUSE, TB_SOLO, TB_STEALTH] {
        c.flag(off, 4, false)?;
    }
    c.add_event(SWAPWEAPONS, 0x27, handler::SWAP_WEAPONS)?;
    c.flag(SWAPWEAPONS, 4, false)?;
    let name = c.w.scratch(16)?;
    c.w.write(name, b"blackdot\0")?;
    let dot = c.w.ccall(addr::NEW_GUI_IMAGE, &[name])?;
    c.w.w32(hud + BLACKDOT, dot)?;
    c.w.w32(hud + 0x1c98, 0)?;
    c.clear_text(CMBTMODEMSG + 0xd8 + 0x18)?;
    let v = c.w.ri32(hud + ACTIONDESC + 8)?.wrapping_add(c.w.ri32(hud + ACTIONDESC + 0x10)?);
    c.w.wi32(hud + 0xa8fc, v)?;
    let text = c.exo(b"")?;
    outside(c.w, Outside::ActionName { text })?;
    c.w.exo_drop(text)?;
    outside(c.w, Outside::ActionNameLayout)?;
    // The tooltips (strref, key) of the menu bar, the minimap, the toggles and the combat panel.
    for (off, strref, key) in [
        (MENU_BUTTONS[0], 0x7a9b, 0xd1),
        (MENU_BUTTONS[1], 0xbded, 0xd2),
        (MENU_BUTTONS[2], 0xbe8e, 0xd3),
        (MENU_BUTTONS[6], 0x7db5, 0xd7),
        (MINIMAP, 0x7db5, 0xd7),
        (MENU_BUTTONS[3], 0xbdef, 0xd4),
        (MENU_BUTTONS[5], 0xbdf3, 0xd6),
        (MENU_BUTTONS[7], 0x630, 0xd8),
        (MENU_BUTTONS[4], 0x1e581, 0xd5),
        (TB_PAUSE, 0xbe9e, 0xf1),
        (TB_SOLO, 0xbe9f, 0xcf),
        (TB_STEALTH, 0xf7, 0x108),
        (CLEAR_ONE, 0xbea0, 0xf5),
        (CLEAR_ONE2, 0xbea0, 0xf5),
        (CLEAR_ALL, 0x1ad28, 0xf0),
        (SWAPWEAPONS, 0xbfe7, 0x109),
    ] {
        c.tooltip(off, strref, key)?;
    }
    // The pad's action menu: the whole screen, shown, its colour -1.
    let (sw, sh) = c.screen()?;
    c.set_extent(ACTION_MENU, [0, 0, sw, sh])?;
    c.bits(ACTION_MENU + 0x48, 1, 1)?;
    for i in 0..3 {
        c.w.wf32(hud + ACTION_MENU + 0x54 + 4 * i, -1.0)?;
    }
    let mgr = c.manager()?;
    let gw = c.w.ri16(mgr + 0x6c)? as i32;
    let mgr = c.manager()?;
    let gh = c.w.ri16(mgr + 0x6e)? as i32;
    let third = gw / 3;
    let tabs = [[0, 0, third, gh], [third << 1, 0, third, gh]];
    for (t, rect) in tabs.iter().enumerate() {
        let b = ACTION_MENU_TABS + t as u32 * BUTTON_STRIDE;
        let picture: &[u8] = if t == 0 { b"ios_action_bg" } else { b"ios_action_bg2" };
        c.image(F_SET_FILL, b + 0x70 + 0x14, picture)?;
        c.image(F_SET_FILL, b + 0xe8 + 0x14, picture)?;
        c.bits(b + 0xe8 + 0x14 + 0x20, 3, 2)?;
        c.bits(b + 0x70 + 0x14 + 0x20, 3, 2)?;
        c.set_extent(b, *rect)?;
        c.clear_text(b + 0x160 + 0x18)?;
        c.flag(b, 4, false)?;
        c.add_control(ACTION_MENU, b)?;
        let bb = c.at(b);
        c.w.tcall(F_TO_BACK, hud, &[bb])?;
    }
    for i in 0..0x20 {
        let b = ACTION_MENU_BUTTONS + i * BUTTON_STRIDE;
        c.clear_text(b + 0x160 + 0x18)?;
        let id = c.at(b + 0x5c);
        c.w.w32(id, i)?;
        c.add_control(ACTION_MENU, b)?;
        c.add_event(b, 0x27, handler::ACTION_MENU_PICK)?;
    }
    // The pad menu: the whole screen, shown, its colour -2; its custom buttons.
    let (sw, sh) = c.screen()?;
    c.set_extent(PAD_MENU, [0, 0, sw, sh])?;
    c.bits(PAD_MENU + 0x48, 1, 1)?;
    for i in 0..3 {
        c.w.wf32(hud + PAD_MENU + 0x54 + 4 * i, -2.0)?;
    }
    outside(c.w, Outside::PadLayout)?;
    // The help panel: its two whole-screen buttons, the third (no extent; its events go to the
    // second's again, as the engine binds them), then the panel's colour -2, shown.
    let (sw, sh) = c.screen()?;
    let full = [0, 0, sw, sh];
    for b in [HELP_BUTTONS[3], HELP_BUTTONS[1]] {
        c.set_extent(b, full)?;
        c.clear_text(b + 0x160 + 0x18)?;
        c.image(F_SET_FILL, b + 0x70 + 0x14, b"")?;
        c.image(F_SET_FILL, b + 0xe8 + 0x14, b"")?;
        c.flag(b, 4, false)?;
        for event in [0x2e, 0x27, 0x28] {
            c.add_event(b, event, handler::HELP_CLOSE)?;
        }
    }
    c.set_extent(HELP_PANEL, full)?;
    c.add_control(HELP_PANEL, HELP_BUTTONS[1])?;
    let third_button = HELP_BUTTONS[2];
    c.flag(third_button, 4, false)?;
    c.clear_text(third_button + 0x160 + 0x18)?;
    c.image(F_SET_FILL, third_button + 0x70 + 0x14, b"")?;
    c.image(F_SET_FILL, third_button + 0xe8 + 0x14, b"")?;
    c.flag(third_button, 4, false)?;
    c.add_control(HELP_PANEL, third_button)?;
    for event in [0x2e, 0x27, 0x28] {
        c.add_event(HELP_BUTTONS[1], event, handler::HELP_CLOSE)?;
    }
    c.add_control(HELP_PANEL, HELP_BUTTONS[3])?;
    for i in 0..3 {
        c.w.wf32(hud + HELP_PANEL + 0x54 + 4 * i, -2.0)?;
    }
    c.bits(HELP_PANEL + 0x48, 1, 1)?;
    // : hidden, bit 2 clear, its two fills stretched, added to the HUD.
    let b = HELP_BUTTONS[4];
    c.flag(b, 2, false)?;
    c.flag(b, 4, false)?;
    c.bits(b + 0x70 + 0x14 + 0x20, 3, 2)?;
    c.bits(b + 0xe8 + 0x14 + 0x20, 3, 2)?;
    c.add_control(0, b)?;
    // The "use this item on a party member" prompt, and two more.
    c.w.w32(hud + 0x15230, 0)?;
    c.w.w32(hud + 0x15234, 0)?;
    c.w.w32(hud + 0x15238, 0x7f00_0000)?;
    c.w.wf32(hud + 0x1540c, 0.0)?;
    c.w.w32(hud + 0x15410, 0)?;
    // : a button 252 x 96 at (4, 398) in 800 x 600 design units, bordered.
    let (mut sx, mut sy) = (1.0f32, 1.0f32);
    if c.manager()? != 0 {
        let m = c.manager()?;
        sx = fpu::div_f32(c.w.ri16(m + 0x6c)? as f64, c.w.r32(addr::DESIGN_WIDTH)? as f64);
        let m = c.manager()?;
        sy = fpu::div_f32(c.w.ri16(m + 0x6e)? as f64, c.w.r32(addr::DESIGN_HEIGHT)? as f64);
    }
    let tip = [fpu::ftol(sx as f64 * 4.0), fpu::ftol(sy as f64 * 398.0), fpu::ftol(sx as f64 * 252.0), fpu::ftol(sy as f64 * 96.0)];
    let b = HELP_BUTTONS[5];
    for params in [b + 0x70 + 0x14, b + 0xe8 + 0x14] {
        c.image(F_SET_CORNER, params, b"uibit_brdr_16bct")?;
        c.image(F_SET_EDGE, params, b"uibit_brdr_16bet")?;
        c.image(F_SET_FILL, params, b"uibit_fill_2bt")?;
        let p = c.at(params);
        c.w.w32(p, 0x10)?;
        for i in 0..3 {
            let v = c.w.r32(TIP_COLOR + 4 * i)?;
            c.w.w32(p + 0x14 + 4 * i, v)?;
        }
        c.w.w32(p + 4, 0xa)?;
        c.w.w32(p + 8, 0xc)?;
    }
    c.add_event(b, 0x27, handler::TIP_BUTTON)?;
    c.flag(b, 4, false)?;
    c.set_extent(b, tip)?;
    c.add_control(0, b)?;
    c.w.w32(hud + 0x15414, 0)?;
    let _ = local_string;
    Ok(())
}

pub const F_MENU_HIT: u32 = 0x0074_33b0;
/// CSWGuiPanel::virtual method: the panel's own HitCheckMouse.
pub const F_PANEL_HIT: u32 = 0x0040_eae0;

pub fn hit_check(w: &mut dyn World, hud: u32, x: u32, y: u32) -> Res<u32> {
    let hit = w.tcall(F_MENU_HIT, hud + TARGET_MENU, &[x, y])?;
    if hit != 0 {
        return Ok(hit);
    }
    w.tcall(F_PANEL_HIT, hud, &[x, y])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_members_fit_the_object() {
        assert_eq!(HELP_BUTTONS[4] + BUTTON_STRIDE, 0x15230);
        assert_eq!(HELP_BUTTONS[5] + BUTTON_STRIDE, 0x1540c);
        const { assert!(0x15414 + 4 <= SIZE) };
        assert_eq!(INDICATORS + 13 * INDICATOR_STRIDE, 0xba4c);
        assert_eq!(ACTIONS + 7 * ACTION_STRIDE, ACTIONDESC);
        assert_eq!(CHARS + 3 * CHAR_STRIDE, 0x48e0);
        assert_eq!(ACTION_MENU_BUTTONS + 0x20 * BUTTON_STRIDE, ACTION_MENU_TABS);
    }

    #[test]
    fn slot_tooltips_from_the_jump_table() {
        assert_eq!(slot_tooltip(0), Some((0xbea3, Some(0xe8))));
        assert_eq!(slot_tooltip(4), Some((0x1e849, None)));
        assert_eq!(slot_tooltip(5), Some((0x1e84a, None)));
        assert_eq!(slot_tooltip(6), Some((0xbe98, Some(0xe2))));
        assert_eq!(slot_tooltip(8), Some((0xbea8, Some(0xe6))));
        assert_eq!(slot_tooltip(9), None);
    }
}
