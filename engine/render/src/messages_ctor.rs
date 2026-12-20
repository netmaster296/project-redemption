use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};

use crate::hud_ctor::Load;

/// The object's size (the allocator(0x2508) of and of the journal's constructor before their calls).
pub const SIZE: u32 = 0x2508;

/// CSWGuiInGameMessages' dispatch table.
pub const VTABLE: u32 = 0x0099_e5ec;
/// CSWGuiLabelHilight's (the pools' and the effects lists' rows).
pub const LABEL_HILIGHT_VTABLE: u32 = 0x0098_7e2c;

pub static VTABLE_SLOTS: &[u32] = &[
    0x007589d0, 0x0040e980, 0x0040ec00, 0x0040e770, 0x00681880, 0x00623320, 0x00623320, 0x00623320, 0x00623320, 0x00623320,
    0x00458940, 0x004558a0, 0x004558a0, 0x0040ec90, 0x0040e770, 0x00759e20, 0x0040eae0, 0x0040e7b0, 0x0075a1f0, 0x0040f4c0,
    0x0040e7d0, 0x0040e7e0, 0x008878d0, 0x0040e800, 0x0040e820, 0x0040e840, 0x0040fc50, 0x0040ffb0,
];

/// The screen's own slots in the dispatch table: the destructor (+0), virtual method (HandleInputEvent: messages_screen.rs
/// `input`) and virtual method.
pub const DESTRUCTOR: u32 = 0x0075_89d0;
pub const SLOT_HANDLE_INPUT: u32 = 0x0075_9e20;
pub const SLOT_PANEL_ADDED: u32 = 0x0075_a1f0;

/// What the game's start-up leaves for the constructor that a world made from nothing lacks: the screen's dispatch table.
pub fn prepare(w: &mut dyn World) -> Res<()> {
    for (i, &f) in VTABLE_SLOTS.iter().enumerate() {
        w.w32(VTABLE + 4 * i as u32, f)?;
    }
    Ok(())
}

// --- The functions it calls ------------------------------------------------------------------------------------------

const F_PANEL_CTOR: u32 = 0x0040_e5a0;
const F_START_LOAD: u32 = 0x0040_ee40;
const F_STOP_LOAD: u32 = 0x0040_f5a0;
const F_LOAD_CONTROL: u32 = 0x0040_f620;
const F_SET_ACTIVE_CONTROL: u32 = 0x0040_ec00;
const F_BORDER_CTOR: u32 = 0x0041_4a50;
pub const F_SET_PULSING_ALPHA: u32 = 0x0041_49f0;
const F_ADD_EVENT: u32 = 0x0041_8af0;
const F_LABEL_CTOR: u32 = 0x0041_9740;
const F_BUTTON_CTOR: u32 = 0x0041_a510;
const F_LISTBOX_CTOR: u32 = 0x0041_ce90;
/// allocator: the pools' blocks.
pub const F_OPERATOR_NEW_ARRAY: u32 = 0x0091_d288;
/// allocator: the effects lists' rows.
pub const F_OPERATOR_NEW: u32 = 0x0091_9723;
/// : the glyph put before the button's text (gamepad_text::with_glyph).
pub const F_GLYPH: u32 = 0x0076_0ea0;

/// The handlers the constructor binds (their bodies are other rows: redemption Messages runs their work).
pub mod handler {
    /// on BTN_EXIT (0x27): the screen closed.
    pub const EXIT: u32 = 0x0076_2e90;
    pub const MODE: u32 = 0x0075_a2b0;
}

pub mod callee {
    /// CSWGuiPanel::virtual method (OnPanelAdded).
    pub const PANEL_ADDED: u32 = 0x0040_f3c0;
    /// CClientExoApp::GetInGameGui.
    pub const GET_IN_GAME_GUI: u32 = 0x0073_f750;
    pub const REFRESH_LISTS: u32 = 0x007c_d040;
    /// The four modes' builders ( dialogue, feedback, combat; the effects one is
    /// [`super::effects`]).
    pub const BUILD_DIALOG: u32 = 0x0075_a310;
    pub const BUILD_FEEDBACK: u32 = 0x0075_a4a0;
    pub const BUILD_COMBAT: u32 = 0x0075_a630;
    pub const BUILD_EFFECTS: u32 = 0x0075_a7c0;
    pub const TUTORIAL: u32 = 0x0074_0a20;
    // The effects mode's.
    pub const SET_DEFAULT_COLOR: u32 = 0x0041_7140;
    /// (the list's items let go, freed when the list owns them).
    pub const LISTBOX_CLEAR: u32 = 0x0041_d290;
    pub const GET_SW_PARTY: u32 = 0x0073_fb90;
    pub const GET_CHARACTER: u32 = 0x007e_5da0;
    pub const GET_SERVER_CREATURE: u32 = 0x0077_d800;
    pub const ARRAY_CTOR: u32 = 0x0084_a640;
    pub const ARRAY_FREE: u32 = 0x0064_ddb0;
    pub const ARRAY_ADD: u32 = 0x0083_ea60;
    pub const EXO_CTOR: u32 = 0x0073_3540;
    pub const EXO_ASSIGN: u32 = 0x0073_37c0;
    pub const EXO_DTOR: u32 = 0x0073_3780;
    pub const GET_SIMPLE_STRING: u32 = 0x0071_dee0;
    pub const SET_TEXT: u32 = 0x0041_6e30;
    pub const SET_COLOR: u32 = 0x0041_7010;
    pub const GET_BORDER_DIM: u32 = 0x0041_4980;
    pub const LISTBOX_SET_ITEMS: u32 = 0x0041_fc30;
    pub const SET_SELECTED_CONTROL: u32 = 0x0041_e870;
}

/// g_pAppManager (+4 the client app) and the talk table the GUI asks.
pub const APP_MANAGER: u32 = 0x00a1_b4a4;
pub const TLK_TABLE: u32 = 0x00a1_b4b0;
/// (the highlight colour: the chosen mode's button, the pools' prototypes) and (the normal one).
pub const HIGHLIGHT_COLOR: u32 = 0x00a7_fdac;
pub const NORMAL_COLOR: u32 = 0x00a7_fe24;
/// The in-game GUI's mode byte (0 dialogue, 1 feedback, 2 combat, 3 effects).
pub const GUI_MODE: u32 = 0xfc8;
/// row for this screen and its two ids (OBJECT_INVALID).
pub const TUTORIAL_ROW: u32 = 0xc;
pub const INVALID: u32 = 0x7f00_0000;

// --- The members (offsets in the object) -------------------------------------------------------------------------------

/// The five list boxes (0x2f0 bytes each).
pub const LB_MESSAGES: u32 = 0x68;
pub const LB_DIALOG: u32 = 0x358;
pub const LB_COMBAT: u32 = 0x648;
pub const LB_EFFECTS_GOOD: u32 = 0x938;
pub const LB_EFFECTS_BAD: u32 = 0xc28;
pub const LBL_MESSAGES: u32 = 0xf18;
/// The three pools' blocks (operator new[]: the count 0x40, then 64 CSWGuiLabelHilight of 0x1c0): the feedback log's
/// (copied from LB_MESSAGES' PROTOITEM), the dialogue log's and the combat log's (both from LB_DIALOG's: the constructor
/// does not read LB_COMBAT's).
pub const POOLS: [u32; 3] = [0x1060, 0x1064, 0x1068];
pub const POOL_ROWS: u32 = 0x40;
pub const ROW_SIZE: u32 = 0x1c0;
pub const LBL_EFFECTS_GOOD: u32 = 0x106c;
pub const LBL_EFFECTS_BAD: u32 = 0x11b4;
pub const BTN_EXIT: u32 = 0x12fc;
/// LBL_BAR1 .. LBL_BAR6 (an array of six labels).
pub const BARS: u32 = 0x14cc;
pub const BTN_DIALOG: u32 = 0x1c7c;
pub const BTN_FEEDBACK: u32 = 0x1e4c;
pub const BTN_COMBAT: u32 = 0x201c;
pub const BTN_EFFECTS: u32 = 0x21ec;
pub const LBL_FILTER: u32 = 0x23bc;
/// The screen's own mode word.
pub const MODE: u32 = 0x2504;

/// The loads in the constructor's order: the tag, the member's offset, its class.
pub const LOADS: [(&str, u32, Class); 20] = [
    ("LB_MESSAGES", LB_MESSAGES, Class::ListBox),
    ("LBL_MESSAGES", LBL_MESSAGES, Class::Label),
    ("LB_DIALOG", LB_DIALOG, Class::ListBox),
    ("LB_COMBAT", LB_COMBAT, Class::ListBox),
    ("LB_EFFECTS_GOOD", LB_EFFECTS_GOOD, Class::ListBox),
    ("LB_EFFECTS_BAD", LB_EFFECTS_BAD, Class::ListBox),
    ("LBL_EFFECTS_GOOD", LBL_EFFECTS_GOOD, Class::Label),
    ("LBL_EFFECTS_BAD", LBL_EFFECTS_BAD, Class::Label),
    ("BTN_EXIT", BTN_EXIT, Class::Button),
    ("LBL_BAR1", BARS, Class::Label),
    ("LBL_BAR2", BARS + LABEL_SIZE, Class::Label),
    ("LBL_BAR3", BARS + 2 * LABEL_SIZE, Class::Label),
    ("LBL_BAR4", BARS + 3 * LABEL_SIZE, Class::Label),
    ("LBL_BAR5", BARS + 4 * LABEL_SIZE, Class::Label),
    ("LBL_BAR6", BARS + 5 * LABEL_SIZE, Class::Label),
    ("BTN_DIALOG", BTN_DIALOG, Class::Button),
    ("BTN_FEEDBACK", BTN_FEEDBACK, Class::Button),
    ("BTN_COMBAT", BTN_COMBAT, Class::Button),
    ("BTN_EFFECTS", BTN_EFFECTS, Class::Button),
    ("LBL_FILTER", LBL_FILTER, Class::Label),
];

/// The four mode buttons in the modes' order, each with the mode the constructor writes in its.
pub const MODE_BUTTONS: [u32; 4] = [BTN_DIALOG, BTN_FEEDBACK, BTN_COMBAT, BTN_EFFECTS];

const LABEL_SIZE: u32 = 0x148;
#[cfg(test)]
const BUTTON_SIZE: u32 = 0x1d0;
#[cfg(test)]
const LISTBOX_SIZE: u32 = 0x2f0;
const FLAGS: u32 = 0x48;
const VISIBLE: u32 = 2;
const HIGHLIGHTS: u32 = 4;
/// A list box's PROTOITEM, item area width and padding (tsl-gui obj.rs listbox).
const PROTO: u32 = 0x2dc;
const INNER_WIDTH: u32 = 0x2a4;
const PADDING: u32 = 0x2d0;
const BUTTON_TEXT_PARAMS: u32 = 0x178;
const LABEL_TEXT: u32 = 0xd8;
const LABEL_TEXT_PARAMS: u32 = 0xf0;
/// A label hilight's highlight border's params.
const HILIGHT_PARAMS: u32 = 0x15c;
/// The prototype's colour the constructor sets and its pulsing.
const PROTO_COLOR: u32 = 0x170;

/// What [`construct`] built: every LoadControl, for the callers that find the controls by tag, and the pools' blocks.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub loads: Vec<Load>,
    /// The three pools' first rows (the blocks operator new[] handed out, plus 4), 0 for one it could not make.
    pub pools: [u32; 3],
}

impl Built {
    /// The `i`th row of pool `p` (0 feedback, 1 dialogue, 2 combat).
    pub fn row(&self, p: usize, i: u32) -> u32 {
        self.pools[p] + i * ROW_SIZE
    }
}

pub fn row_ctor(w: &mut dyn World, at: u32) -> Res<u32> {
    w.tcall(F_LABEL_CTOR, at, &[])?;
    w.w32(at, LABEL_HILIGHT_VTABLE)?;
    w.tcall(F_BORDER_CTOR, at + LABEL_SIZE, &[])?;
    Ok(at)
}

/// The pool's block: operator new[](0x7004), the count 0x40 in its first word, the 64 rows constructed after it in
/// order (the iterator's loop); the rows' address (the block + 4), or 0 when the allocation failed.
fn pool(w: &mut dyn World) -> Res<u32> {
    let block = w.ccall(F_OPERATOR_NEW_ARRAY, &[4 + POOL_ROWS * ROW_SIZE])?;
    if block == 0 {
        return Ok(0);
    }
    w.w32(block, POOL_ROWS)?;
    for i in 0..POOL_ROWS {
        row_ctor(w, block + 4 + i * ROW_SIZE)?;
    }
    Ok(block + 4)
}

/// The prototype the constructor reads (`list`'s PROTOITEM), coloured with the highlight colour (its
/// three words as they are at the call) and pulsing (SetPulsingAlpha(1, 1, 0) on its highlight border's params).
fn colour_proto(w: &mut dyn World, proto: u32) -> Res<()> {
    for i in 0..3 {
        let c = w.r32(HIGHLIGHT_COLOR + 4 * i)?;
        w.w32(proto + PROTO_COLOR + 4 * i, c)?;
    }
    w.tcall(F_SET_PULSING_ALPHA, proto + HILIGHT_PARAMS, &[1, 1, 0])?;
    Ok(())
}

/// The 64 rows of the pool at `this + slot` each initialized like `proto` (the row's dispatch table : the extent, a local
/// the constructor zeroed, and the prototype).
fn init_pool(w: &mut dyn World, this: u32, slot: u32, rect: u32, proto: u32) -> Res<()> {
    for i in 0..POOL_ROWS {
        let rows = w.r32(this + slot)?;
        let row = rows.wrapping_add(i * ROW_SIZE);
        w.vcall(row, 0xa0, &[rect, proto])?;
    }
    Ok(())
}

pub fn construct(w: &mut dyn World, this: u32, manager: u32) -> Res<Built> {
    let mut built = Built::default();
    // --- The members, in the order the engine constructs them -----------------------------------------------------------
    w.tcall(F_PANEL_CTOR, this, &[manager])?;
    w.w32(this, VTABLE)?;
    for off in [LB_MESSAGES, LB_DIALOG, LB_COMBAT, LB_EFFECTS_GOOD, LB_EFFECTS_BAD] {
        w.tcall(F_LISTBOX_CTOR, this + off, &[])?;
    }
    for off in [LBL_MESSAGES, LBL_EFFECTS_GOOD, LBL_EFFECTS_BAD] {
        w.tcall(F_LABEL_CTOR, this + off, &[])?;
    }
    w.tcall(F_BUTTON_CTOR, this + BTN_EXIT, &[])?;
    for i in 0..6 {
        w.tcall(F_LABEL_CTOR, this + BARS + i * LABEL_SIZE, &[])?;
    }
    for off in MODE_BUTTONS {
        w.tcall(F_BUTTON_CTOR, this + off, &[])?;
    }
    w.tcall(F_LABEL_CTOR, this + LBL_FILTER, &[])?;
    // The extent the pools' rows are initialized with: a local of four zeros.
    let rect = w.scratch(16)?;
    w.write(rect, &[0; 16])?;

    // --- The loads -------------------------------------------------------------------------------------------------
    let r = w.scratch(16)?;
    w.write(r, &tsl_gui::funcs::draw::resref_of(b"messages_p"))?;
    w.tcall(F_START_LOAD, this, &[r, 1, 1])?;
    for (tag, off, class) in LOADS {
        let t = w.scratch(8)?;
        w.exo_init(t, tag.as_bytes())?;
        w.tcall(F_LOAD_CONTROL, this, &[this + off, t, 1, 1])?;
        w.exo_drop(t)?;
        let anchor = w.r32(tsl_gui::addr::ANCHOR_MODE)?;
        built.loads.push(Load { tag: tag.to_string(), offset: Some(off), class, add: 1, anchor });
        if off == BTN_EXIT {
            // : the pad's B glyph before its text.
            w.ccall(F_GLYPH, &[this + BTN_EXIT, u32::from(b'b')])?;
        }
    }
    w.tcall(F_STOP_LOAD, this, &[])?;

    // --- The pools -------------------------------------------------------------------------------------------------
    // The feedback log's from LB_MESSAGES' PROTOITEM; the dialogue log's and the combat log's from LB_DIALOG's (the
    // constructor reads that one once and colours it twice).
    let proto = w.r32(this + LB_MESSAGES + PROTO)?;
    colour_proto(w, proto)?;
    let rows = pool(w)?;
    w.w32(this + POOLS[0], rows)?;
    built.pools[0] = rows;
    init_pool(w, this, POOLS[0], rect, proto)?;
    let proto = w.r32(this + LB_DIALOG + PROTO)?;
    for (k, &slot) in POOLS.iter().enumerate().skip(1) {
        colour_proto(w, proto)?;
        let rows = pool(w)?;
        w.w32(this + slot, rows)?;
        built.pools[k] = rows;
        init_pool(w, this, slot, rect, proto)?;
    }

    // --- The buttons ---------------------------------------------------------------------------------------------------
    w.tcall(F_ADD_EVENT, this + BTN_EXIT, &[0x27, this, handler::EXIT])?;
    w.wbits(this + BTN_EXIT + FLAGS, HIGHLIGHTS, 0)?;
    for (mode, off) in MODE_BUTTONS.iter().enumerate() {
        w.tcall(F_ADD_EVENT, this + off, &[0x27, this, handler::MODE])?;
        w.w32(this + off + 0x5c, mode as u32)?;
        w.wbits(this + off + FLAGS, HIGHLIGHTS, 0)?;
    }
    w.w32(this + MODE, 0)?;
    // The three logs select on a left click (CSWGuiListBox's dispatch table, SetSelectOnLeftClick(1)).
    for off in [LB_MESSAGES, LB_DIALOG, LB_COMBAT] {
        w.vcall(this + off, 0xa4, &[1])?;
    }
    w.tcall(F_SET_ACTIVE_CONTROL, this, &[this + LB_MESSAGES, 0])?;
    w.w32(this + MODE, 0)?;
    Ok(built)
}

// --- virtual method and the effects mode ------------------------------------------------------------------------------

fn client(w: &mut dyn World) -> Res<u32> {
    let a = w.r32(APP_MANAGER)?;
    w.r32(a + 4)
}

fn in_game_gui(w: &mut dyn World) -> Res<u32> {
    let c = client(w)?;
    w.tcall(callee::GET_IN_GAME_GUI, c, &[])
}

pub fn panel_added(w: &mut dyn World, this: u32) -> Res<()> {
    w.tcall(callee::PANEL_ADDED, this, &[])?;
    let gui = in_game_gui(w)?;
    w.tcall(callee::REFRESH_LISTS, gui, &[this])?;
    let gui = in_game_gui(w)?;
    match w.r8(gui + GUI_MODE)? {
        0 => {
            w.tcall(callee::BUILD_DIALOG, this, &[])?;
        }
        1 => {
            w.tcall(callee::BUILD_FEEDBACK, this, &[])?;
        }
        2 => {
            w.tcall(callee::BUILD_COMBAT, this, &[])?;
        }
        3 => effects(w, this)?,
        _ => {}
    }
    let c = client(w)?;
    w.tcall(callee::TUTORIAL, c, &[TUTORIAL_ROW, INVALID, INVALID, 0])?;
    Ok(())
}

fn visible(w: &mut dyn World, control: u32, on: bool) -> Res<()> {
    w.wbits(control + FLAGS, VISIBLE, if on { VISIBLE } else { 0 })
}

/// One effects list's state in the builder: its PROTOITEM, the extent its rows are initialized with and set to (a local:
/// (0, 0, the item area's width less twice the padding, 10), the height then each row's), the array of its rows.
struct Side {
    list: u32,
    proto: u32,
    rect: u32,
    array: u32,
}

fn side(w: &mut dyn World, this: u32, list: u32, array: u32) -> Res<Side> {
    let proto = w.r32(this + list + PROTO)?;
    let padding = i32::from(w.r8(this + list + PADDING)?);
    let width = w.ri32(this + list + INNER_WIDTH)?.wrapping_sub(padding.wrapping_mul(2));
    let rect = w.scratch(16)?;
    for (i, v) in [0, 0, width, 10].iter().enumerate() {
        w.wi32(rect + 4 * i as u32, *v)?;
    }
    Ok(Side { list: this + list, proto, rect, array })
}

pub fn effects(w: &mut dyn World, this: u32) -> Res<()> {
    for (off, on) in [
        (LB_MESSAGES, false),
        (LB_DIALOG, false),
        (LB_EFFECTS_GOOD, true),
        (LB_EFFECTS_BAD, true),
        (LB_COMBAT, false),
        (LBL_EFFECTS_GOOD, true),
        (LBL_EFFECTS_BAD, true),
    ] {
        visible(w, this + off, on)?;
    }
    for (off, colour) in [(BTN_DIALOG, NORMAL_COLOR), (BTN_FEEDBACK, NORMAL_COLOR), (BTN_COMBAT, NORMAL_COLOR), (BTN_EFFECTS, HIGHLIGHT_COLOR)] {
        w.tcall(callee::SET_DEFAULT_COLOR, this + off + BUTTON_TEXT_PARAMS, &[colour])?;
    }
    w.tcall(callee::LISTBOX_CLEAR, this + LB_EFFECTS_GOOD, &[])?;
    w.tcall(callee::LISTBOX_CLEAR, this + LB_EFFECTS_BAD, &[])?;
    let c = client(w)?;
    let party = w.tcall(callee::GET_SW_PARTY, c, &[])?;
    let character = w.tcall(callee::GET_CHARACTER, party, &[0])?;
    if character == 0 {
        return Ok(());
    }
    let server = w.tcall(callee::GET_SERVER_CREATURE, character, &[])?;
    if server == 0 {
        return Ok(());
    }
    let icons = server + 0xffc;
    let good_array = w.scratch(12)?;
    w.tcall(callee::ARRAY_CTOR, good_array, &[0])?;
    let bad_array = w.scratch(12)?;
    w.tcall(callee::ARRAY_CTOR, bad_array, &[0])?;
    let good = side(w, this, LB_EFFECTS_GOOD, good_array)?;
    let bad = side(w, this, LB_EFFECTS_BAD, bad_array)?;
    let text = w.scratch(8)?;
    w.tcall(callee::EXO_CTOR, text, &[])?;
    let mut i = 0i32;
    while i < w.ri32(icons + 4)? {
        let data = w.r32(icons)?;
        let entry = w.r32(data.wrapping_add(4 * i as u32))?;
        let name = w.r32(entry + 0x20)?;
        if name != 0 {
            let tmp = w.scratch(8)?;
            let tlk = w.r32(TLK_TABLE)?;
            let got = w.tcall(callee::GET_SIMPLE_STRING, tlk, &[tmp, name])?;
            w.tcall(callee::EXO_ASSIGN, text, &[got])?;
            w.tcall(callee::EXO_DTOR, tmp, &[])?;
            let block = w.ccall(F_OPERATOR_NEW, &[ROW_SIZE])?;
            let row = if block == 0 { 0 } else { row_ctor(w, block)? };
            let s = if w.r32(entry + 0x14)? != 0 { &good } else { &bad };
            w.vcall(row, 0xa0, &[s.rect, s.proto])?;
            w.tcall(callee::SET_TEXT, row + LABEL_TEXT_PARAMS, &[text])?;
            w.tcall(callee::SET_COLOR, row + LABEL_TEXT_PARAMS, &[NORMAL_COLOR])?;
            let height = w.vcall(row + LABEL_TEXT, 8, &[])?;
            let dim = w.tcall(callee::GET_BORDER_DIM, row + HILIGHT_PARAMS, &[])?;
            w.w32(s.rect + 12, height.wrapping_add(dim.wrapping_mul(2)))?;
            w.vcall(row, 4, &[s.rect])?;
            w.vcall(row, 0x40, &[0])?;
            w.tcall(callee::ARRAY_ADD, s.array, &[row])?;
        }
        i += 1;
    }
    for s in [&good, &bad] {
        if w.ri32(s.array + 4)? > 0 {
            w.tcall(callee::LISTBOX_SET_ITEMS, s.list, &[s.array, 1, 1, 1])?;
            w.tcall(callee::SET_SELECTED_CONTROL, s.list, &[0, 0])?;
        }
    }
    let gui = in_game_gui(w)?;
    w.w8(gui + GUI_MODE, 3)?;
    w.tcall(callee::EXO_DTOR, text, &[])?;
    w.tcall(callee::ARRAY_FREE, bad_array, &[])?;
    w.tcall(callee::ARRAY_FREE, good_array, &[])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_gui::world::Conv;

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
                self.mem.insert(at + i, 0xcd);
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
            self.w8(p + text.len() as u32, 0)?;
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

    const APPS: u32 = 0x2000_0000;
    const CLIENT: u32 = 0x2000_0100;
    const GUI: u32 = 0x2000_2000;
    const PARTY: u32 = 0x2000_3000;
    const CHARACTER: u32 = 0x2000_4000;
    const SERVER: u32 = 0x2000_5000;
    const SCREEN: u32 = 0x3000_0000;
    const ROW_VTABLE: u32 = 0x2000_6000;
    const TEXT_VTABLE: u32 = 0x2000_6100;
    /// The pseudo-addresses the rows' vtables answer under.
    const V_INIT: u32 = 0xf000_00a0;
    const V_EXTENT: u32 = 0xf000_0004;
    const V_ACTIVE: u32 = 0xf000_0040;
    const V_HEIGHT: u32 = 0xf001_0008;

    fn world(answer: fn(&mut Spy, u32, u32, &[u32]) -> u32) -> Spy {
        let mut w = Spy::new(answer);
        for (at, size) in [(APPS, 0x10u32), (CLIENT, 0x10), (GUI, 0x1000), (PARTY, 4), (CHARACTER, 4), (SERVER, 0x1100), (SCREEN, SIZE), (ROW_VTABLE, 0x100), (TEXT_VTABLE, 0x10)] {
            for i in 0..size {
                w.mem.insert(at + i, 0);
            }
        }
        w.w32(APP_MANAGER, APPS).unwrap();
        w.w32(APPS + 4, CLIENT).unwrap();
        w.w32(TLK_TABLE, 0x2000_7000).unwrap();
        w.w32(tsl_gui::addr::ANCHOR_MODE, 0).unwrap();
        for vt in [ROW_VTABLE, LABEL_HILIGHT_VTABLE] {
            for i in 0..0x100 {
                w.mem.insert(vt + i, 0);
            }
            for (slot, f) in [(0xa0u32, V_INIT), (4, V_EXTENT), (0x40, V_ACTIVE)] {
                w.w32(vt + slot, f).unwrap();
            }
        }
        w.w32(TEXT_VTABLE + 8, V_HEIGHT).unwrap();
        w
    }

    /// The effects mode's answers: the party's character and its server creature, a new block for each allocator
    /// a row constructed with the test's vtables, the text's height 17, the border dimension 2, the array's Add.
    fn answer_effects(w: &mut Spy, f: u32, this: u32, args: &[u32]) -> u32 {
        match f {
            callee::GET_IN_GAME_GUI => GUI,
            callee::GET_SW_PARTY => PARTY,
            callee::GET_CHARACTER => CHARACTER,
            callee::GET_SERVER_CREATURE => SERVER,
            callee::GET_SIMPLE_STRING => args[0],
            F_OPERATOR_NEW => w.block(args[0]),
            F_LABEL_CTOR => {
                w.w32(this, ROW_VTABLE).unwrap();
                w.w32(this + LABEL_TEXT, TEXT_VTABLE).unwrap();
                this
            }
            V_HEIGHT => 17,
            callee::GET_BORDER_DIM => 2,
            callee::ARRAY_CTOR => {
                w.write(this, &[0; 12]).unwrap();
                this
            }
            callee::ARRAY_ADD => {
                let n = w.r32(this + 4).unwrap();
                w.w32(this + 4, n + 1).unwrap();
                0
            }
            _ => 0,
        }
    }

    /// : an entry with no name makes no row; a good one goes to LB_EFFECTS_GOOD's side and the
    /// rest to LB_EFFECTS_BAD's, each initialized like its list's PROTOITEM with the side's extent; the extent keeps the
    /// last row's height (17 + 2 * 2); the sides with rows go to their lists with (1, 1, 1) and the first selected; the
    /// mode ends at 3.
    #[test]
    fn the_effects_rows_are_new_and_owned_by_their_lists() {
        let mut w = world(answer_effects);
        // The good list's PROTOITEM, item width 300 and padding 5; the bad list's 0x777 and 200, 0.
        w.w32(SCREEN + LB_EFFECTS_GOOD + PROTO, 0x666).unwrap();
        w.wi32(SCREEN + LB_EFFECTS_GOOD + INNER_WIDTH, 300).unwrap();
        w.w8(SCREEN + LB_EFFECTS_GOOD + PADDING, 5).unwrap();
        w.w32(SCREEN + LB_EFFECTS_BAD + PROTO, 0x777).unwrap();
        w.wi32(SCREEN + LB_EFFECTS_BAD + INNER_WIDTH, 200).unwrap();
        // Four entries: good named, bad named, unnamed, good named.
        let entries: Vec<u32> = (0..4).map(|_| w.block(0x24)).collect();
        for (e, (good, name)) in entries.iter().zip([(1u32, 100u32), (0, 200), (1, 0), (5, 300)]) {
            w.w32(e + 0x14, good).unwrap();
            w.w32(e + 0x20, name).unwrap();
        }
        let data = w.block(16);
        for (i, e) in entries.iter().enumerate() {
            w.w32(data + 4 * i as u32, *e).unwrap();
        }
        w.w32(SERVER + 0xffc, data).unwrap();
        w.w32(SERVER + 0x1000, 4).unwrap();
        w.w8(GUI + GUI_MODE, 1).unwrap();
        effects(&mut w, SCREEN).unwrap();
        let names: Vec<u32> = w.called(callee::GET_SIMPLE_STRING).iter().map(|c| c.1[1]).collect();
        assert_eq!(names, [100, 200, 300]);
        let inits = w.called(V_INIT);
        assert_eq!(inits.len(), 3);
        assert_eq!(inits.iter().map(|c| c.1[1]).collect::<Vec<_>>(), [0x666, 0x777, 0x666], "each row like its side's PROTOITEM");
        let good_rect = inits[0].1[0];
        assert_eq!(w.ri32(good_rect + 8).unwrap(), 290, "the good side's width less twice its padding");
        assert_eq!(w.ri32(good_rect + 12).unwrap(), 21, "the last row's height kept");
        let sets = w.called(callee::LISTBOX_SET_ITEMS);
        assert_eq!(sets.iter().map(|c| (c.0, c.1[1..].to_vec())).collect::<Vec<_>>(), [(SCREEN + LB_EFFECTS_GOOD, vec![1, 1, 1]), (SCREEN + LB_EFFECTS_BAD, vec![1, 1, 1])]);
        assert_eq!(w.called(callee::SET_SELECTED_CONTROL).len(), 2);
        assert_eq!(w.r8(GUI + GUI_MODE).unwrap(), 3);
        // The visible bits: the logs down, the effects lists and labels up.
        for (off, on) in [(LB_MESSAGES, 0), (LB_DIALOG, 0), (LB_COMBAT, 0), (LB_EFFECTS_GOOD, 2), (LB_EFFECTS_BAD, 2), (LBL_EFFECTS_GOOD, 2), (LBL_EFFECTS_BAD, 2)] {
            assert_eq!(w.r32(SCREEN + off + FLAGS).unwrap() & 2, on, "{off:#x}");
        }
        let colours: Vec<(u32, Vec<u32>)> = w.called(callee::SET_DEFAULT_COLOR);
        assert_eq!(colours.iter().map(|c| c.1[0]).collect::<Vec<_>>(), [NORMAL_COLOR, NORMAL_COLOR, NORMAL_COLOR, HIGHLIGHT_COLOR]);
        // No character: the clears, then nothing (the mode stays).
        let mut w = world(|w, f, this, args| if f == callee::GET_CHARACTER { 0 } else { answer_effects(w, f, this, args) });
        w.w8(GUI + GUI_MODE, 1).unwrap();
        effects(&mut w, SCREEN).unwrap();
        assert_eq!(w.called(callee::LISTBOX_CLEAR).len(), 2);
        assert!(w.called(callee::GET_SERVER_CREATURE).is_empty());
        assert_eq!(w.r8(GUI + GUI_MODE).unwrap(), 1);
        // A side with no rows does not touch its list.
        let mut w = world(answer_effects);
        w.w32(SERVER + 0x1000, 0).unwrap();
        effects(&mut w, SCREEN).unwrap();
        assert!(w.called(callee::LISTBOX_SET_ITEMS).is_empty());
        assert_eq!(w.r8(GUI + GUI_MODE).unwrap(), 3);
    }

    /// virtual method: the panel's own, the logs rebuilt with the screen, the mode's builder by address (another byte
    /// builds nothing), the tutorial 0xc asked last.
    #[test]
    fn panel_added_runs_the_modes_builder_and_asks_the_tutorial() {
        for (mode, builder) in [(0u8, Some(callee::BUILD_DIALOG)), (1, Some(callee::BUILD_FEEDBACK)), (2, Some(callee::BUILD_COMBAT)), (9, None)] {
            let mut w = world(answer_effects);
            w.w8(GUI + GUI_MODE, mode).unwrap();
            panel_added(&mut w, SCREEN).unwrap();
            let order: Vec<u32> = w.calls.iter().map(|c| c.0).collect();
            let mut want = vec![callee::PANEL_ADDED, callee::GET_IN_GAME_GUI, callee::REFRESH_LISTS, callee::GET_IN_GAME_GUI];
            want.extend(builder);
            want.push(callee::TUTORIAL);
            assert_eq!(order, want, "mode {mode}");
            assert_eq!(w.called(callee::REFRESH_LISTS), [(GUI, vec![SCREEN])]);
            assert_eq!(w.called(callee::TUTORIAL), [(CLIENT, vec![0xc, INVALID, INVALID, 0])]);
        }
        let mut w = world(answer_effects);
        w.w8(GUI + GUI_MODE, 3).unwrap();
        panel_added(&mut w, SCREEN).unwrap();
        assert_eq!(w.called(callee::LISTBOX_CLEAR).len(), 2, "the effects mode is the port's own");
    }

    /// The constructor's steps after the loads: each prototype coloured and pulsing before its pool is made, the pools'
    /// rows initialized like the prototype (the third pool like LB_DIALOG's), the buttons' events, modes and highlight
    /// bits, the three logs' SetSelectOnLeftClick(1), LB_MESSAGES active.
    #[test]
    fn the_constructor_makes_three_pools_of_64_rows() {
        let mut w = world(|w, f, this, args| match f {
            F_OPERATOR_NEW_ARRAY => w.block(args[0]),
            F_LABEL_CTOR => {
                w.w32(this, ROW_VTABLE).unwrap();
                this
            }
            F_LISTBOX_CTOR | F_BUTTON_CTOR => {
                w.w32(this, ROW_VTABLE).unwrap();
                this
            }
            F_LOAD_CONTROL => {
                // A list box's PROTOITEM, by its offset.
                let c = args[0];
                if [LB_MESSAGES, LB_DIALOG, LB_COMBAT, LB_EFFECTS_GOOD, LB_EFFECTS_BAD].contains(&(c - SCREEN)) {
                    let p = w.block(ROW_SIZE);
                    w.w32(c + PROTO, p).unwrap();
                }
                0
            }
            _ => 0,
        });
        for i in 0..3 {
            w.w32(HIGHLIGHT_COLOR + 4 * i, 0x3f00_0000 + i).unwrap();
        }
        let built = construct(&mut w, SCREEN, 0x4444).unwrap();
        assert_eq!(built.loads.iter().map(|l| l.tag.as_str()).collect::<Vec<_>>(), LOADS.iter().map(|l| l.0).collect::<Vec<_>>());
        assert_eq!(w.called(F_GLYPH), [(0, vec![SCREEN + BTN_EXIT, 0x62])]);
        let news = w.called(F_OPERATOR_NEW_ARRAY);
        assert_eq!(news, vec![(0, vec![0x7004]); 3]);
        let protos = [w.r32(SCREEN + LB_MESSAGES + PROTO).unwrap(), w.r32(SCREEN + LB_DIALOG + PROTO).unwrap()];
        let pulses = w.called(F_SET_PULSING_ALPHA);
        assert_eq!(pulses, [(protos[0] + HILIGHT_PARAMS, vec![1, 1, 0]), (protos[1] + HILIGHT_PARAMS, vec![1, 1, 0]), (protos[1] + HILIGHT_PARAMS, vec![1, 1, 0])]);
        assert_eq!(w.r32(protos[0] + PROTO_COLOR + 8).unwrap(), 0x3f00_0002);
        for (p, &slot) in POOLS.iter().enumerate() {
            let rows = w.r32(SCREEN + slot).unwrap();
            assert_eq!(rows, built.pools[p]);
            assert_eq!(w.r32(rows - 4).unwrap(), 0x40, "the count before the rows");
            assert_eq!(w.r32(built.row(p, 63)).unwrap(), LABEL_HILIGHT_VTABLE);
        }
        let inits = w.called(V_INIT);
        assert_eq!(inits.len(), 192);
        assert!(inits[..64].iter().all(|c| c.1[1] == protos[0]));
        assert!(inits[64..].iter().all(|c| c.1[1] == protos[1]), "the combat pool is copied from LB_DIALOG's PROTOITEM");
        assert_eq!(inits[5].0, built.row(0, 5));
        let rect = inits[0].1[0];
        assert_eq!((w.r32(rect).unwrap(), w.r32(rect + 12).unwrap()), (0, 0));
        let events = w.called(F_ADD_EVENT);
        assert_eq!(events.len(), 5);
        assert_eq!(events[0], (SCREEN + BTN_EXIT, vec![0x27, SCREEN, handler::EXIT]));
        for (k, off) in MODE_BUTTONS.iter().enumerate() {
            assert_eq!(events[k + 1], (SCREEN + off, vec![0x27, SCREEN, handler::MODE]));
            assert_eq!(w.r32(SCREEN + off + 0x5c).unwrap(), k as u32);
        }
        assert_eq!(w.called(F_SET_ACTIVE_CONTROL), [(SCREEN, vec![SCREEN + LB_MESSAGES, 0])]);
        assert_eq!(w.r32(SCREEN + MODE).unwrap(), 0);
    }
}
