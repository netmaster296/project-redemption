//! The Key Mapping screen standalone: CSWGuiInGameOptKeyMappings (OPTKeyMapping_p, constructor
//! opened by the Gameplay screen's Key Mapping button) and its rows
//! CSWGuiKeyMapButton: "Options screens, the rest".
//!
//! What the engine does, as built here:
//! - **The list**: the three filter buttons (movement, game, mini-game) pick
//! a `Page` 0, 1 or 2; its buttons are listed by `SortPos`, a new one inserted before the first
//! with a greater `SortPos`. Left and right (0x2f, 0x30) step the filter.
//! - **Default** puts every unlocked row back to keymap.2da's `Language0`; **Accept**
//! commits each marked row (the event's key, and swkotor2.ini's
//! [Keymapping] `Action280A=73`), **Cancel** and the back keys leave the keys as they were.
//!
//! - **The key's name** is SetDescription's: GetDisplayCharacterForKey (keymap_lifted::display_character_with), the
//! talk table's 0xbe54 for no key, else for the key the code is bound to: the game's labels from
//! override/custom.txt for Escape, Space and Caps Lock (strings 8, 7, 9), any other the OS's name of the key
//! (exo_backend::os_key_name: the game's DirectInput DIPROP_KEYNAME, inferred to be GetKeyNameTextW; "N/A" when the OS
//! has none). bindablekeys.2da still says which keys may be bound and gives `code_of`.
//!
//! Not here: the gamepad glyphs, the sounds.

use tsl_formats::twoda::TwoDA;
use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{button, control, listbox};
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res};
use winit::keyboard::KeyCode;

use crate::gui::ResHost;
use crate::gui_menu::{self, Act, EV_BACK, Panel};
use crate::gui_options::{OCtx, OptScreen};
use tsl_render::gui_colours;

/// The first CExoInput key code (bindablekeys.2da's key0 is code 6).
pub const FIRST_CODE: u32 = 6;
/// One past the last.
pub const END_CODE: u32 = 0x6e;
/// Escape's code (the wait for a key ends on it).
pub const ESCAPE_CODE: u32 = 0x1f;
/// CClientExoAppInternal::GetDisplayCharacterForKey's text for no key (0xbe54).
pub const NO_KEY_STRREF: u32 = 0xbe54;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub event: u32,
    pub kind: u32,
    pub changed: bool,
    pub new_key: u32,
    pub original: u32,
    pub locked: bool,
    pub mask: u32,
    pub page: i32,
    pub sort: i32,
    /// ActionStrRef: the name shown.
    pub name: u32,
    pub desc: u32,
}

impl Action {
    /// CSWGuiKeyMapButton::GetActionId: "Action280A", "Action280B", "Action200".
    pub fn id(&self) -> String {
        match self.kind {
            1 => format!("Action{}B", self.event),
            2 => format!("Action{}A", self.event),
            _ => format!("Action{}", self.event),
        }
    }

    /// The key it shows: the new one once changed.
    pub fn key(&self) -> u32 {
        if self.changed { self.new_key } else { self.original }
    }
}

/// An int cell of keymap.2da's row (None: no such row or cell, or `****`).
fn cell(t: &TwoDA, row: usize, column: &str) -> Option<i64> {
    t.get(row, column).and_then(|v| v.trim().parse::<i64>().ok())
}

/// FillListWithEvents + CreateOption + SetDescription over keymap.2da and the ini's [Keymapping]
/// (`mapping`: key as spelled, code): the actions in creation order. A row the table lacks has no
/// button (CreateOption would read a row that isn't there: ReMappable and ForceDisplay stay
/// unset).
pub fn actions(keymap: &TwoDA, mapping: &[(String, u32)]) -> Vec<Action> {
    let mut out = Vec::new();
    let mut make = |event: u32, kind: u32| {
        let probe = Action { event, kind, changed: false, new_key: 0, original: 0, locked: false, mask: 0, page: 0, sort: -1, name: 0, desc: 0 };
        let id = probe.id();
        let Some(row) = (0..keymap.rows()).find(|&r| keymap.row_labels[r].eq_ignore_ascii_case(&id)) else { return };
        let remappable = cell(keymap, row, "remappable").unwrap_or(0);
        let force = cell(keymap, row, "forcedisplay").unwrap_or(0);
        let disabled = cell(keymap, row, "disabled").unwrap_or(0);
        if (remappable == 0 && force == 0) || disabled == 1 {
            return;
        }
        let mut mask = 0;
        for (bit, column) in [(1, "icpc"), (2, "icminigame"), (4, "icpcgui"), (8, "icdialog"), (0x10, "icfreelook"), (0x20, "icmovie")] {
            if cell(keymap, row, column) == Some(1) {
                mask |= bit;
            }
        }
        // The key it starts with: Language0, the ini's line over it (the event's key as loaded).
        let base = cell(keymap, row, "language0").unwrap_or(0) as u32;
        let original = mapping.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(&id)).map_or(base, |m| m.1);
        out.push(Action {
            locked: force != 0,
            original,
            mask,
            page: cell(keymap, row, "page").unwrap_or(0) as i32,
            sort: cell(keymap, row, "sortpos").map_or(-1, |v| v as i32),
            name: cell(keymap, row, "actionstrref").unwrap_or(0) as u32,
            desc: cell(keymap, row, "descstrref").unwrap_or(0) as u32,
            ..probe
        });
    };
    for n in 0..7 {
        make(0x118 + n, 2);
        make(0x118 + n, 1);
    }
    for n in 0..0x46 {
        make(200 + n, 0);
    }
    out
}

/// FillListBox: the actions of a page, by `sort`, a new one before the first with a greater sort
/// (equal ones stay in creation order). Indices into `all`.
pub fn page_order(all: &[Action], page: i32) -> Vec<usize> {
    let mut list: Vec<usize> = Vec::new();
    for (i, a) in all.iter().enumerate() {
        if a.page != page {
            continue;
        }
        let at = list.iter().position(|&j| a.sort < all[j].sort).unwrap_or(list.len());
        list.insert(at, i);
    }
    list
}

/// : the other unlocked actions that had `key` in an overlapping input class lose it (changed
/// new key 0). Returns the indices touched.
pub fn unbind_others(all: &mut [Action], me: usize, key: u32) -> Vec<usize> {
    let (event, kind, mask) = (all[me].event, all[me].kind, all[me].mask);
    let mut touched = Vec::new();
    for (i, a) in all.iter_mut().enumerate() {
        if !a.locked && (a.event != event || a.kind != kind) && a.mask & mask != 0 && a.key() == key {
            a.changed = true;
            a.new_key = 0;
            touched.push(i);
        }
    }
    touched
}

/// bindablekeys.2da: the key names by code (row = code - 6), whether a key may be bound, and the
/// winit key for each.
pub struct Keys {
    table: TwoDA,
}

impl Keys {
    pub fn new(table: TwoDA) -> Keys {
        Keys { table }
    }

    /// `Bindable` of the code's row (UpdateEvent's "KEY%d" with the code - 6).
    pub fn bindable(&self, code: u32) -> bool {
        code >= FIRST_CODE && cell(&self.table, (code - FIRST_CODE) as usize, "bindable").is_some_and(|v| v != 0)
    }

    /// The talk-table string naming the key, or a name made of the table's `KeyName`: the game's own names, which the
    /// screen showed before it took the game's (the OS's, `KeyMap::key_text`); kept for the plan's open question.
    #[allow(dead_code)]
    pub fn name(&self, code: u32, talk: &dyn Fn(u32) -> Vec<u8>) -> Vec<u8> {
        if !(FIRST_CODE..END_CODE).contains(&code) {
            return talk(NO_KEY_STRREF);
        }
        let row = (code - FIRST_CODE) as usize;
        match cell(&self.table, row, "keynamestrref") {
            Some(s) if s > 0 => talk(s as u32),
            _ => match self.table.get(row, "keyname") {
                Some(n) => {
                    let n = n.trim_start_matches("KEYBOARD_").to_ascii_lowercase();
                    let mut c = n.chars();
                    c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default().into_bytes()
                }
                None => talk(NO_KEY_STRREF),
            },
        }
    }

    /// The code of a key named as bindablekeys.2da's `KeyName` (KEYBOARD_Q).
    pub fn code_of(&self, name: &str) -> Option<u32> {
        (0..self.table.rows()).find(|&r| self.table.get(r, "keyname").is_some_and(|n| n.eq_ignore_ascii_case(name))).map(|r| r as u32 + FIRST_CODE)
    }
}

/// bindablekeys.2da's `KeyName` for a winit key.
pub fn key_name(key: KeyCode) -> Option<&'static str> {
    use KeyCode::*;
    Some(match key {
        Enter => "KEYBOARD_RETURN",
        ArrowLeft => "KEYBOARD_LEFT_ARROW",
        ArrowRight => "KEYBOARD_RIGHT_ARROW",
        ArrowUp => "KEYBOARD_UP_ARROW",
        ArrowDown => "KEYBOARD_DOWN_ARROW",
        Numpad1 => "KEYBOARD_NUMPAD1",
        Numpad2 => "KEYBOARD_NUMPAD2",
        Numpad3 => "KEYBOARD_NUMPAD3",
        Numpad4 => "KEYBOARD_NUMPAD4",
        Numpad5 => "KEYBOARD_NUMPAD5",
        Numpad6 => "KEYBOARD_NUMPAD6",
        Numpad7 => "KEYBOARD_NUMPAD7",
        Numpad8 => "KEYBOARD_NUMPAD8",
        Numpad9 => "KEYBOARD_NUMPAD9",
        Numpad0 => "KEYBOARD_NUMPAD0",
        NumpadDecimal => "KEYBOARD_NUMPADDECIMAL",
        NumpadSubtract => "KEYBOARD_NUMPADMINUS",
        NumpadAdd => "KEYBOARD_NUMPADPLUS",
        ShiftLeft => "KEYBOARD_LEFTSHIFT",
        ShiftRight => "KEYBOARD_RIGHTSHIFT",
        AltLeft => "KEYBOARD_LEFTALT",
        AltRight => "KEYBOARD_RIGHTALT",
        ControlLeft => "KEYBOARD_LEFTCTRL",
        ControlRight => "KEYBOARD_RIGHTCTRL",
        Tab => "KEYBOARD_TAB",
        Escape => "KEYBOARD_ESC",
        Home => "KEYBOARD_HOME",
        End => "KEYBOARD_END",
        PageUp => "KEYBOARD_PAGEUP",
        PageDown => "KEYBOARD_PAGEDOWN",
        Insert => "KEYBOARD_INSERT",
        Delete => "KEYBOARD_DELETE",
        PrintScreen => "KEYBOARD_PRINTSCREEN",
        F1 => "KEYBOARD_F1",
        F2 => "KEYBOARD_F2",
        F3 => "KEYBOARD_F3",
        F4 => "KEYBOARD_F4",
        F5 => "KEYBOARD_F5",
        F6 => "KEYBOARD_F6",
        F7 => "KEYBOARD_F7",
        F8 => "KEYBOARD_F8",
        F9 => "KEYBOARD_F9",
        F10 => "KEYBOARD_F10",
        F11 => "KEYBOARD_F11",
        F12 => "KEYBOARD_F12",
        KeyA => "KEYBOARD_A",
        KeyB => "KEYBOARD_B",
        KeyC => "KEYBOARD_C",
        KeyD => "KEYBOARD_D",
        KeyE => "KEYBOARD_E",
        KeyF => "KEYBOARD_F",
        KeyG => "KEYBOARD_G",
        KeyH => "KEYBOARD_H",
        KeyI => "KEYBOARD_I",
        KeyJ => "KEYBOARD_J",
        KeyK => "KEYBOARD_K",
        KeyL => "KEYBOARD_L",
        KeyM => "KEYBOARD_M",
        KeyN => "KEYBOARD_N",
        KeyO => "KEYBOARD_O",
        KeyP => "KEYBOARD_P",
        KeyQ => "KEYBOARD_Q",
        KeyR => "KEYBOARD_R",
        KeyS => "KEYBOARD_S",
        KeyT => "KEYBOARD_T",
        KeyU => "KEYBOARD_U",
        KeyV => "KEYBOARD_V",
        KeyW => "KEYBOARD_W",
        KeyX => "KEYBOARD_X",
        KeyY => "KEYBOARD_Y",
        KeyZ => "KEYBOARD_Z",
        Digit1 => "KEYBOARD_1",
        Digit2 => "KEYBOARD_2",
        Digit3 => "KEYBOARD_3",
        Digit4 => "KEYBOARD_4",
        Digit5 => "KEYBOARD_5",
        Digit6 => "KEYBOARD_6",
        Digit7 => "KEYBOARD_7",
        Digit8 => "KEYBOARD_8",
        Digit9 => "KEYBOARD_9",
        Digit0 => "KEYBOARD_0",
        Space => "KEYBOARD_SPACE",
        NumpadEnter => "KEYBOARD_NUMPADENTER",
        CapsLock => "KEYBOARD_CAPSLOCK",
        Pause => "KEYBOARD_PAUSE",
        F13 => "KEYBOARD_F13",
        F14 => "KEYBOARD_F14",
        F15 => "KEYBOARD_F15",
        Minus => "KEYBOARD_MINUS",
        Equal => "KEYBOARD_EQUALS",
        Backspace => "KEYBOARD_BACK",
        BracketLeft => "KEYBOARD_LBRACKET",
        BracketRight => "KEYBOARD_RBRACKET",
        Semicolon => "KEYBOARD_SEMICOLON",
        Quote => "KEYBOARD_APOSTROPHE",
        Backquote => "KEYBOARD_GRAVE",
        Backslash => "KEYBOARD_BACKSLASH",
        Comma => "KEYBOARD_COMMA",
        Period => "KEYBOARD_PERIOD",
        Slash => "KEYBOARD_SLASH",
        NumpadMultiply => "KEYBOARD_MULTIPLY",
        NumpadComma => "KEYBOARD_NUMPADCOMMA",
        NumpadDivide => "KEYBOARD_DIVIDE",
        _ => return None,
    })
}

// --- CSWGuiKeyMapButton ----------------------------------------------------------------------------------

/// CSWGuiKeyMapButton::SetExtent / Draw (the game's addresses; the list calls them through the
/// entry's dispatch table).
const ENTRY_SET_EXTENT: u32 = 0x0090_2990;
const ENTRY_DRAW: u32 = 0x0090_2ab0;
/// The button part (the action's name) and the child button at its right (the key's name).
const CHILD: u32 = tsl_gui::obj::button::SIZE;
const ENTRY_SIZE: u32 = 2 * tsl_gui::obj::button::SIZE;
/// SetExtent: the name part is 0xc5 narrower than the row, the key part 0xc3 wide at its right.
const KEY_WIDTH: i32 = 0xc3;
const KEY_ROOM: i32 = 0xc5;

fn button_slot(slot: usize) -> u32 {
    tsl_gui::vtables::VTABLES.iter().find(|v| v.0 == tsl_gui::funcs::controls::BUTTON_VTABLE).and_then(|v| v.1.get(slot).copied()).unwrap_or(0x0045_58a0)
}

fn entry_set_extent(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let at = args.first().copied().unwrap_or(0);
    let e = gui_menu::extent_of(w, at)?;
    let narrow = [e[0], e[1], e[2] - KEY_ROOM, e[3]];
    let n = gui_menu::put_extent(w, narrow)?;
    w.tcall(button_slot(1), this, &[n])?;
    let child = [e[0] + 2 + narrow[2], e[1], KEY_WIDTH, e[3]];
    let c = gui_menu::put_extent(w, child)?;
    w.tcall(button_slot(1), this + CHILD, &[c])?;
    // The row keeps the narrow extent; the key box answers the mouse through the row's HitCheckMouse.
    Ok(0)
}

/// The row's border colour and its key box's: the dark green until the key changed, then the orange.
pub fn row_border(changed: bool) -> [f32; 3] {
    if changed { gui_colours::ORANGE } else { gui_colours::DARK }
}

/// (with 0: every filter set): the text colours of BTN_Filter_Move, _Game and _Mini for the page
/// listed (the listed one's the highlight, the others the normal green).
pub fn filter_colours(page: i32) -> [[f32; 3]; 3] {
    let mut out = [gui_colours::NORMAL; 3];
    if let Some(c) = out.get_mut(page as usize) {
        *c = gui_colours::HIGHLIGHT;
    }
    out
}

const BORDER_COLOR: u32 = tsl_gui::obj::border::COLOR;
const BORDER_PARAMS: u32 = tsl_gui::obj::border::PARAMS;

fn set_border_colour(w: &mut MemWorld<ResHost>, at: u32, colour: [f32; 3]) -> Res<()> {
    for (i, c) in colour.iter().enumerate() {
        w.wf32(at + BORDER_COLOR + 4 * i as u32, *c)?;
    }
    Ok(())
}

/// on a row: its border and its key box's border by whether its key changed.
fn colour_row(w: &mut MemWorld<ResHost>, row: u32, changed: bool) -> Res<()> {
    set_border_colour(w, row + button::BORDER, row_border(changed))?;
    set_border_colour(w, row + CHILD + button::BORDER, row_border(changed))
}

/// : a locked row: its border and highlight the 0.35 grey, its name the GUI grey.
fn lock_row(w: &mut MemWorld<ResHost>, row: u32) -> Res<()> {
    set_border_colour(w, row + button::BORDER, gui_colours::GREY_35)?;
    gui_menu::set_color_at(w, gui_menu::text_params(Class::Button, row), gui_colours::GREY)?;
    set_border_colour(w, row + button::HILIGHT, gui_colours::GREY_35)
}

/// : the key box of the row that waits for a key (the highlight, pulsing) or no longer does
fn mark_waiting(w: &mut MemWorld<ResHost>, row: u32, waiting: bool, changed: bool) -> Res<()> {
    let params = row + CHILD + button::BORDER + BORDER_PARAMS;
    if waiting {
        set_border_colour(w, row + CHILD + button::BORDER, gui_colours::HIGHLIGHT)?;
        w.tcall(gui_menu::F_BORDER_SET_PULSING, params, &[1, 1, 1])?;
    } else {
        colour_row(w, row, changed)?;
        w.tcall(gui_menu::F_BORDER_SET_PULSING, params, &[0, 0, 0])?;
    }
    w.reset_scratch();
    Ok(())
}

/// CSWGuiControl::HitCheckMouse, and CSWGuiKeyMapButton's own.
const F_CONTROL_HIT_CHECK: u32 = 0x0041_8d20;
const ENTRY_HIT_CHECK: u32 = 0x0090_2b60;

fn entry_hit_check(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let own = w.tcall(F_CONTROL_HIT_CHECK, this, args)?;
    if own != 0 {
        return Ok(own);
    }
    w.vcall(this + CHILD, 0x44, args)
}

fn entry_draw(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let alpha = args.first().copied().unwrap_or(1f32.to_bits());
    w.tcall(button_slot(14), this, &[alpha])?;
    w.tcall(button_slot(14), this + CHILD, &[alpha])?;
    Ok(0)
}

/// The key row class: CSWGuiButton's dispatch table with SetExtent and Draw of CSWGuiKeyMapButton.
fn entry_vtable(w: &mut MemWorld<ResHost>) -> Res<u32> {
    w.extra.insert(ENTRY_SET_EXTENT, entry_set_extent);
    w.extra.insert(ENTRY_DRAW, entry_draw);
    w.extra.insert(ENTRY_HIT_CHECK, entry_hit_check);
    let slots = tsl_gui::vtables::VTABLES.iter().find(|v| v.0 == tsl_gui::funcs::controls::BUTTON_VTABLE).map(|v| v.1).unwrap_or(&[]);
    let n = slots.len().max(42) as u32;
    let vt = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[4 * n])?;
    for i in 0..n {
        let f = match i {
            1 => ENTRY_SET_EXTENT,
            14 => ENTRY_DRAW,
            17 => ENTRY_HIT_CHECK,
            _ => slots.get(i as usize).copied().unwrap_or(0x0045_58a0),
        };
        w.w32(vt + 4 * i, f)?;
    }
    Ok(vt)
}

// --- the screen -----------------------------------------------------------------------------------------

pub struct KeyMap {
    p: Panel,
    /// Every action, the rows made for them (the same order) and the page listed.
    all: Vec<Action>,
    rows: Vec<u32>,
    page: i32,
    waiting: Option<usize>,
    /// The rows whose waiting colours `paint_waiting` sets next.
    repaint: Vec<usize>,
    /// The filters' colours set once (the constructor's first one).
    filters_set: bool,
    keys: Keys,
    vtable: u32,
    /// override/custom.txt.
    custom: tsl_render::gamepad_text::Strings,
}

impl KeyMap {
    /// The constructor, : the loads, the rows made for every action, the first page listed.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<KeyMap> {
        let loads: Vec<(&str, u32)> = ["LBL_Title", "BTN_Default", "BTN_Accept", "BTN_Cancel", "BTN_Filter_Move", "BTN_Filter_Game", "BTN_Filter_Mini", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LST_EventList"].iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "OPTKeyMapping_p", &loads)?;
        let table = |w: &mut MemWorld<ResHost>, name: &str| w.host.res.read(name, "2da").ok().flatten().and_then(|b| TwoDA::parse(&b).ok());
        let keys = Keys::new(table(w, "bindablekeys").unwrap_or_else(|| TwoDA::new(Vec::new())));
        let vtable = entry_vtable(w)?;
        // The three filters take no highlight of their own.
        for tag in ["BTN_Filter_Move", "BTN_Filter_Game", "BTN_Filter_Mini"] {
            if let Some(b) = p.get(tag) {
                w.wbits(b + control::FLAGS, control::HIGHLIGHTS, 0)?;
            }
        }
        let list = p.get("LST_EventList").unwrap_or(0);
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[list, 0])?;
        w.reset_scratch();
        // The actions need keymap.2da and the ini lines: made in `opened`, which has the options.
        let _ = table;
        let custom = w.host.res.read("custom", "txt").ok().flatten();
        let custom = tsl_render::gamepad_text::Strings::load(custom.as_deref(), tsl_render::gamepad_text::CUSTOM_STRIDE);
        Ok(KeyMap { p, all: Vec::new(), rows: Vec::new(), page: 0, waiting: None, repaint: Vec::new(), filters_set: false, keys, vtable, custom })
    }

    fn list(&self) -> u32 {
        self.p.get("LST_EventList").unwrap_or(0)
    }

    /// A row made like the list's PROTOITEM (the name button and the key button at its right).
    fn make_row(&self, w: &mut MemWorld<ResHost>) -> Res<u32> {
        let list = self.list();
        let proto = w.r32(list + listbox::PROTO)?;
        let width = w.ri32(list + listbox::INNER_WIDTH)? - 2 * i32::from(w.r8(list + listbox::PADDING)?);
        let height = if proto != 0 { w.ri32(proto + 0x10)? } else { 20 };
        let e = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[ENTRY_SIZE])?;
        w.tcall(gui_menu::F_BUTTON_CTOR, e, &[])?;
        w.tcall(gui_menu::F_BUTTON_CTOR, e + CHILD, &[])?;
        w.w32(e, self.vtable)?;
        for part in [e, e + CHILD] {
            let at = gui_menu::put_extent(w, [0, 0, width.max(1), height.max(1)])?;
            if proto != 0 {
                w.vcall(part, gui_menu::V_INITIALIZE_LIKE, &[at, proto, 1f32.to_bits()])?;
            }
            w.reset_scratch();
        }
        let at = gui_menu::put_extent(w, [0, 0, width.max(1), height.max(1)])?;
        w.vcall(e, gui_menu::V_SET_EXTENT, &[at])?;
        w.reset_scratch();
        Ok(e)
    }

    fn talk(w: &MemWorld<ResHost>) -> impl Fn(u32) -> Vec<u8> + '_ {
        move |s| w.host.talk(s)
    }

    /// Resolves the display label for a key binding code.
    fn key_text(&self, w: &MemWorld<ResHost>, code: u32) -> Vec<u8> {
        let code = code as i32;
        if !(6..=0x6d).contains(&code) {
            return w.host.talk(0xbe54);
        }
        let dik = tsl_input::bindings::CONTROL_CODES.get(code as usize).copied().unwrap_or(0);
        let label = |id: u32| {
            let t = self.custom.text("english", id);
            (!t.is_empty()).then(|| t.to_vec())
        };
        tsl_input::keyname::key_name_from(dik, tsl_render::exo_backend::os_key_name(dik), &label)
    }

    /// Computes a key-mapping row height from border, highlight, and text heights.
    fn fit_height(&self, w: &mut MemWorld<ResHost>, row: u32) -> Res<()> {
        let border = w.tcall(tsl_gui::funcs::draw::F_BORDER_DIM, row + button::BORDER + tsl_gui::obj::border::PARAMS, &[])? as i32;
        let hilight = w.tcall(tsl_gui::funcs::draw::F_BORDER_DIM, row + button::HILIGHT + tsl_gui::obj::border::PARAMS, &[])? as i32;
        let text = w.vcall(row + button::TEXT, 8, &[])? as i32;
        let dim = border.max(hilight);
        let height = dim.wrapping_mul(2).wrapping_add(text.wrapping_mul(2));
        let e = w.rext(row + control::EXTENT)?;
        let width = e.width + KEY_ROOM;
        let at = gui_menu::put_extent(w, [e.left, e.top, width, height.max(1)])?;
        w.vcall(row, gui_menu::V_SET_EXTENT, &[at])?;
        w.reset_scratch();
        Ok(())
    }

    /// The row's two texts: the action's name and its key (SetDescription), and both buttons' tooltip, DescStrRef.
    fn show(&self, w: &mut MemWorld<ResHost>, i: usize) -> Res<()> {
        let a = &self.all[i];
        let name = w.host.talk(a.name);
        let key = self.key_text(w, a.key());
        let (row, changed, locked) = (self.rows[i], a.changed, a.locked);
        gui_menu::set_text_at(w, gui_menu::text_params(Class::Button, row), &name)?;
        gui_menu::set_text_at(w, gui_menu::text_params(Class::Button, row + CHILD), &key)?;
        w.w32(row + control::TOOLTIP_STRREF, a.desc)?;
        w.w32(row + CHILD + control::TOOLTIP_STRREF, a.desc)?;
        if !locked && self.waiting != Some(i) {
            colour_row(w, row, changed)?;
        }
        Ok(())
    }

    /// FillListBox: the page's rows as the list's items, and the filters' colours; the rows
    /// whose wait began or ended repainted.
    fn fill_list(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        // The constructor sets the first filter's text alone (SetColor after the load); a page chosen
        // later is / 430 / 470's over the three.
        let first = !self.filters_set;
        self.filters_set = true;
        for (tag, colour) in ["BTN_Filter_Move", "BTN_Filter_Game", "BTN_Filter_Mini"].iter().zip(filter_colours(self.page)) {
            if let Some(b) = self.p.get(tag)
                && (!first || *tag == "BTN_Filter_Move")
            {
                gui_menu::set_color_at(w, gui_menu::text_params(Class::Button, b), colour)?;
            }
        }
        self.paint_waiting(w)?;
        let order = page_order(&self.all, self.page);
        let items: Vec<u32> = order.iter().map(|&i| self.rows[i]).collect();
        gui_menu::set_items(w, self.list(), &items)
    }

    /// The action behind a control (a row, or the list's selected row).
    fn action_of(&self, w: &mut MemWorld<ResHost>, c: u32) -> Res<Option<usize>> {
        if let Some(i) = self.rows.iter().position(|&r| r == c || r + CHILD == c) {
            return Ok(Some(i));
        }
        if c == self.list() {
            return Ok(gui_menu::selected(w, c)?.and_then(|(_, row)| self.rows.iter().position(|&r| r == row)));
        }
        Ok(None)
    }

    /// : the wait for a key moves to `row` (None: ends): on the row that waited and on the
    /// new one (painted by `paint_waiting`, which has the world).
    fn wait_for(&mut self, row: Option<usize>) {
        self.repaint.extend(self.waiting);
        self.repaint.extend(row);
        self.waiting = row;
    }

    /// for the rows `wait_for` changed.
    fn paint_waiting(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        for i in std::mem::take(&mut self.repaint) {
            if let (Some(&row), Some(a)) = (self.rows.get(i), self.all.get(i))
                && !a.locked
            {
                mark_waiting(w, row, self.waiting == Some(i), a.changed)?;
            }
        }
        Ok(())
    }

    /// / UpdateEvent for the waiting row: 2 for a key that can't be bound (the wait
    /// goes on), else the row has the key and the others lose it.
    fn update_event(&mut self, w: &mut MemWorld<ResHost>, row: usize, key: u32) -> Res<u32> {
        if !self.keys.bindable(key) {
            return Ok(2);
        }
        // Do not allow binding over a locked action in an overlapping input class.
        let (event, kind, mask) = (self.all[row].event, self.all[row].kind, self.all[row].mask);
        if self.all.iter().any(|a| a.locked && (a.event != event || a.kind != kind) && a.mask & mask != 0 && a.key() == key) {
            return Ok(2);
        }
        for i in unbind_others(&mut self.all, row, key) {
            self.show(w, i)?;
        }
        let a = &mut self.all[row];
        a.changed = a.original != key;
        a.new_key = key;
        self.show(w, row)?;
        Ok(0)
    }
}

impl OptScreen for KeyMap {
    fn panel(&self) -> &Panel {
        &self.p
    }

    /// The page's rows as ROW0, ROW1 .. (for the steps and the clicks).
    fn controls(&self) -> crate::gui::Controls {
        let mut c = self.p.controls.clone();
        c.extend(page_order(&self.all, self.page).into_iter().enumerate().map(|(n, i)| (format!("ROW{n}"), Class::Button, self.rows[i])));
        c
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx) -> Res<()> {
        let keymap = w.host.res.read("keymap", "2da").ok().flatten().and_then(|b| TwoDA::parse(&b).ok()).unwrap_or_else(|| TwoDA::new(Vec::new()));
        self.all = actions(&keymap, &cx.options.keymapping);
        self.rows.clear();
        for i in 0..self.all.len() {
            let row = self.make_row(w)?;
            self.rows.push(row);
            self.show(w, i)?;
            self.fit_height(w, row)?;
            if self.all[i].locked {
                // : shown, not rebindable, greyed.
                w.wbits(row + control::FLAGS, control::ENABLED, 0)?;
                lock_row(w, row)?;
            }
        }
        self.page = 0;
        self.fill_list(w)?;
        cx.log.push(format!("options key mapping up ({} actions)", self.all.len()));
        Ok(())
    }

    /// virtual method: Back and the back key leave the keys as they were; 0x2a is Default; left and
    /// right step the filter.
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, event: u32) -> Res<Act> {
        match event {
            EV_BACK | 0x2e | gui_menu::EV_ESCAPE => {
                if self.waiting.is_some() {
                    self.wait_for(None);
                    self.paint_waiting(w)?;
                    return Ok(Act::Done);
                }
                self.wait_for(None);
                Ok(Act::Close)
            }
            0x2a => {
                self.default_all(w)?;
                Ok(Act::Done)
            }
            0x2f | 0x30 | gui_menu::EV_LEFT | gui_menu::EV_RIGHT => {
                let left = event == 0x2f || event == gui_menu::EV_LEFT;
                self.page = (self.page + if left { 2 } else { 4 }) % 3;
                self.wait_for(None);
                self.fill_list(w)?;
                cx.log.push(format!("options key mapping: page {}", self.page));
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, c: u32) -> Res<Act> {
        match self.p.tag(c).unwrap_or("") {
            "BTN_Cancel" => {
                self.wait_for(None);
                Ok(Act::Close)
            }
            "BTN_Default" => {
                self.default_all(w)?;
                Ok(Act::Done)
            }
            "BTN_Accept" => {
                self.accept(cx);
                Ok(Act::Close)
            }
            tag @ ("BTN_Filter_Move" | "BTN_Filter_Game" | "BTN_Filter_Mini") => {
                self.page = match tag {
                    "BTN_Filter_Move" => 0,
                    "BTN_Filter_Game" => 1,
                    _ => 2,
                };
                self.wait_for(None);
                self.fill_list(w)?;
                cx.log.push(format!("options key mapping: page {}", self.page));
                Ok(Act::Done)
            }
            _ => {
                // A row:, a wait for its key unless it is locked.
                if let Some(i) = self.action_of(w, c)?
                    && !self.all[i].locked
                {
                    self.wait_for(Some(i));
                    self.paint_waiting(w)?;
                    cx.log.push(format!("options key mapping: waiting for {}", self.all[i].id()));
                }
                Ok(Act::Done)
            }
        }
    }

    /// The hover moving to a row ends the wait.
    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut OCtx, c: u32) -> Res<()> {
        if self.rows.iter().any(|&r| r == c || r + CHILD == c) && self.waiting.is_some_and(|i| self.rows[i] != c && self.rows[i] + CHILD != c) {
            self.wait_for(None);
        }
        self.paint_waiting(w)?;
        Ok(())
    }

    /// virtual method's capture: a key while a row waits.
    fn key(&mut self, w: &mut MemWorld<ResHost>, cx: &mut OCtx, name: &str) -> Res<bool> {
        let Some(row) = self.waiting else { return Ok(false) };
        if name.eq_ignore_ascii_case("KEYBOARD_ESC") {
            self.wait_for(None);
            self.paint_waiting(w)?;
            return Ok(true);
        }
        let Some(code) = self.keys.code_of(name) else { return Ok(true) };
        if code == ESCAPE_CODE {
            self.wait_for(None);
            self.paint_waiting(w)?;
            return Ok(true);
        }
        if self.update_event(w, row, code)? == 0 {
            cx.log.push(format!("options key mapping: {} -> {}", self.all[row].id(), String::from_utf8_lossy(&self.key_text(w, code))));
            self.wait_for(None);
            self.paint_waiting(w)?;
        }
        Ok(true)
    }
}

impl KeyMap {
    /// : every unlocked row back to Language0 (ResetToDefault): changed when that
    /// differs from the key it started with.
    fn default_all(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.wait_for(None);
        self.paint_waiting(w)?;
        let keymap = w.host.res.read("keymap", "2da").ok().flatten().and_then(|b| TwoDA::parse(&b).ok());
        let Some(keymap) = keymap else { return Ok(()) };
        for i in 0..self.all.len() {
            if self.all[i].locked {
                continue;
            }
            let id = self.all[i].id();
            let Some(row) = (0..keymap.rows()).find(|&r| keymap.row_labels[r].eq_ignore_ascii_case(&id)) else { continue };
            let Some(default) = cell(&keymap, row, "language0") else { continue };
            let a = &mut self.all[i];
            a.changed = a.original != default as u32;
            a.new_key = default as u32;
            self.show(w, i)?;
        }
        Ok(())
    }

    /// / : every unlocked, changed row's key committed: the option's
    /// [Keymapping] line, written to the ini at once.
    fn accept(&mut self, cx: &mut OCtx) {
        self.wait_for(None);
        let mut done = 0;
        for a in self.all.iter().filter(|a| !a.locked && a.changed) {
            let id = a.id();
            match cx.options.keymapping.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&id)) {
                Some(entry) => entry.1 = a.new_key,
                None => cx.options.keymapping.push((id.clone(), a.new_key)),
            }
            cx.requests.push(crate::gui_menu::Request::WriteKey { section: crate::client_options::KEYMAPPING.into(), key: id, value: a.new_key.to_string() });
            done += 1;
        }
        cx.requests.push(crate::gui_menu::Request::Options(Box::new(cx.options.clone())));
        cx.log.push(format!("options key mapping: {done} keys written"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unbind_others_skips_locked_rows() {
        let mut all = vec![
            Action { event: 200, kind: 0, changed: false, new_key: 0, original: 30, locked: false, mask: 1, page: 0, sort: 0, name: 0, desc: 0 },
            Action { event: 201, kind: 0, changed: false, new_key: 0, original: 42, locked: false, mask: 1, page: 0, sort: 1, name: 0, desc: 0 },
            Action { event: 202, kind: 0, changed: false, new_key: 0, original: 42, locked: true, mask: 1, page: 0, sort: 2, name: 0, desc: 0 },
        ];
        let touched = unbind_others(&mut all, 0, 42);
        assert_eq!(touched, vec![1], "only unlocked conflicting row should be unbound");
        assert!(all[1].changed && all[1].new_key == 0);
        assert!(!all[2].changed && all[2].key() == 42, "locked row must never be unbound");
    }
}
