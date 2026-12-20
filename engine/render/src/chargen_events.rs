//! The new game's and the level up's panels, event by event: the screens'
//! HandleInputEvent handlers, their OnPanelAdded and the small helpers
//! the handlers call, each as the list of calls the engine makes out of itself, in the game's order, over the fields it reads.
//!
//! Every handler ends with the panel's own HandleInputEvent for the same event and press flag, pressed or
//! not (the key's release reaches it too); the switch before it runs for a press only. Event numbers are keymap.2da's
//! GUI events as the manager hands them to the front panel: 0x27 and 0x2d accept, 0x28 and 0x2e back, 0x29 and 0x2a the
//! pad's other face buttons (cancel, recommended), 0x2f and 0x30 left and right (0x3f, 0x40 the second pair, 0x35 and
//! 0x36 the shoulder buttons), 0x31 and 0x32 up and down, 0x39 and 0x3a the description list's scroll.

pub mod fun {
    pub const PLAY_GUI_SOUND: u32 = 0x0041_22a0;
    /// CSWGuiPanel::HandleInputEvent.
    pub const PANEL_INPUT: u32 = 0x0040_eaa0;
    /// CSWGuiPanel::virtual method (the base OnPanelAdded).
    pub const PANEL_ADDED: u32 = 0x0040_f3c0;
    /// CSWGuiManager::AddPanel(panel, layer, modal) on the manager.
    pub const ADD_PANEL: u32 = 0x0041_0530;
    /// CSWGuiManager::PopModalPanel on the manager.
    pub const POP_MODAL: u32 = 0x0041_09c0;
    /// SetColor.
    pub const SET_COLOR: u32 = 0x0041_7010;
    /// The CRT's rand.
    pub const RAND: u32 = 0x0091_eb8b;
    /// CExoResMan::CleanDirectory(alias, recursive, subfolders) on the resource manager.
    pub const CLEAN_DIRECTORY: u32 = 0x0071_56e0;
    pub const SET_REPEAT: u32 = 0x0072_f990;
    pub const HIDE_LOAD_SCREEN: u32 = 0x0073_ff50;
    pub const CLIENT_SOUND: u32 = 0x0074_0a20;

    pub const CLASS_BACK: u32 = 0x008f_a610;
    pub const ABILITIES_ACCEPT: u32 = 0x0091_35c0;
    pub const ABILITIES_BACK: u32 = 0x0091_2790;
    pub const ABILITIES_RECOMMENDED: u32 = 0x0091_3820;
    pub const ABILITIES_MINUS: u32 = 0x0091_2840;
    pub const ABILITIES_PLUS: u32 = 0x0091_2d40;
    pub const SKILLS_ACCEPT: u32 = 0x0090_fa70;
    pub const SKILLS_BACK: u32 = 0x0090_e990;
    pub const SKILLS_RECOMMENDED: u32 = 0x0090_fbd0;
    pub const SKILLS_MINUS: u32 = 0x0090_eac0;
    pub const SKILLS_PLUS: u32 = 0x0090_ede0;
    pub const CUSTOM_STEPS: u32 = 0x0091_45e0;
    /// The custom panel's back at the first step.
    pub const CUSTOM_FIRST_BACK: u32 = 0x0091_4b90;
    pub const CUSTOM_UNDO_ATTRIBUTES: u32 = 0x0091_5290;
    pub const CUSTOM_UNDO_LISTS: u32 = 0x0091_52d0;
    pub const CUSTOM_CANCEL: u32 = 0x0091_52f0;
    pub const QUICK_FIRST_BACK: u32 = 0x0091_59a0;
    pub const QUICK_STEPS: u32 = 0x0091_59e0;
    pub const QUICK_CANCEL: u32 = 0x0091_6520;
    pub const QORC_BACK: u32 = 0x0091_6c10;
    pub const QORC_DESCRIBE: u32 = 0x0091_6cf0;
    pub const PORTRAIT_ACCEPT: u32 = 0x0091_7f10;
    pub const PORTRAIT_BACK: u32 = 0x0091_7d60;
    pub const PORTRAIT_PREVIOUS: u32 = 0x0091_7e20;
    pub const PORTRAIT_NEXT: u32 = 0x0091_7e80;
    pub const LEVELUP_STEP: u32 = 0x0090_3f40;
    /// the level up's close (its two calls are below).
    pub const LEVELUP_CLOSE: u32 = 0x008f_6270;
    /// (the modal popped, both panels marked for removal).
    pub const LEVELUP_PANELS_DOWN: u32 = 0x008f_6290;
    /// on the character sheet (the view's head attached again).
    pub const SHEET_ATTACH_HEAD: u32 = 0x0084_fc00;
    pub const QUICK_CHARACTER: u32 = 0x0091_61c0;
    pub const MAIN_NUMBERS: u32 = 0x0090_6910;
    pub const LEVELUP_ALLOW_CANCEL: u32 = 0x0090_49b0;
    /// on the creature's level-up stats (the skill, feat and power lists popped).
    pub const POP_LISTS: u32 = 0x0084_4560;
    pub const MAIN_POP_LISTS: u32 = 0x0090_7310;
    pub const MAIN_CAMERA: u32 = 0x0090_6570;
    pub const MAIN_BACK: u32 = 0x0090_6110;
    pub const MAIN_NAME: u32 = 0x0090_6520;
    /// CExoString::~CExoString.
    pub const EXO_DESTRUCT: u32 = 0x0073_3780;

    // The main menu's (main_menu_events.rs).
    pub const GET_FREE_DISK_SPACE: u32 = 0x0071_4de0;
    pub const CREATE_DIRECTORY: u32 = 0x0071_4f30;
    pub const NUKE_DIRECTORY: u32 = 0x0071_5710;
    pub const REMOVE_FILE: u32 = 0x0071_58e0;
    /// CClientExoApp::GetInGameGui and GetSWGuiManager (no arguments) on the client's internal.
    pub const GET_IN_GAME_GUI: u32 = 0x0073_f750;
    pub const GET_SW_GUI_MANAGER: u32 = 0x0073_fea0;
    pub const SHOW_MOUSE: u32 = 0x0074_0fa0;
    pub const SET_CUSTOM_TOKEN: u32 = 0x0071_e910;
    pub const GET_SIMPLE_STRING: u32 = 0x0071_dee0;
    pub const PARSE_STR: u32 = 0x0071_ebd0;
    pub const SET_ALLOW_CANCEL: u32 = 0x0075_bb00;
    pub const SET_CALLBACK: u32 = 0x0075_ca30;
    pub const BOX_SET_TEXT: u32 = 0x74;
    pub const NEW: u32 = 0x0091_9723;
    pub const MESSAGE_BOX_NEW: u32 = 0x0075_ae40;
    pub const PAUSE_REQUEST: u32 = 0x0070_bc60;
    /// The main menu's callbacks: the low disk box's OK and the mods box's.
    pub const QUIT_CALLBACK: u32 = 0x0088_3cf0;
    pub const MODS_CALLBACK: u32 = 0x0088_3d90;
}

/// Where a call's `this` is, from the panel's address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    /// The panel itself.
    Panel,
    /// Its manager.
    Manager,
    /// The panel's link.
    Link,
    /// The dword at this + offset (a pointer held in a field).
    Held(u32),
    /// The address this + offset (a member object).
    Member(u32),
    /// The creature's level-up stats: the dword at ( + 0x310).
    Stats,
    /// The client's internal: the dword at.
    Client,
    Global(u32),
    /// The creature the panel edits: the dword.
    Creature,
    /// The message box the main menu raises: the block allocator gave, or the dword at the in-game GUI's.
    Box,
    /// A local the function makes on its stack (a CExoString out value): no address a check can know.
    Local,
}

/// An argument that is not a plain number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum With {
    Num(u32),
    /// A text (a CExoString * or a CExoString passed by value: the text it holds).
    Text(Vec<u8>),
    /// The panel itself (a callback's target).
    Panel,
    /// The panel's manager.
    Manager,
    /// The message box (`On::Box`).
    Box,
}

/// One thing a function does, in its order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// CSWGuiManager::PlayGuiSound(n) on the panel's manager.
    Sound(u32),
    /// A function called on `on`, with its stacked arguments.
    Call { function: u32, on: On, args: Vec<u32> },
    /// A with arguments that are texts or addresses (`With`).
    CallWith { function: u32, on: On, args: Vec<With> },
    /// A virtual call with such arguments.
    VirtualWith { on: On, slot: u32, args: Vec<With> },
    /// A virtual call through `on`'s dispatch table at `slot`, with its stacked arguments (the list's HandleInputEvent at 0x3c).
    Virtual { on: On, slot: u32, args: Vec<u32> },
    /// The dword at `on` + `at` ANDed with !clear and ORed with set.
    Flags { on: On, at: u32, clear: u32, set: u32 },
    /// The dword at this + `at` written.
    Store { at: u32, value: u32 },
    /// The dword at this + `to` written with the dword at this + `from`.
    Copy { from: u32, to: u32 },
    /// The CRT's rand called (its answer is the case's).
    Rand,
    /// CExoResMan::CleanDirectory(alias, 0, 0) on the resource manager.
    CleanDirectory(&'static str),
}

fn call(function: u32, on: On, args: &[u32]) -> Effect {
    Effect::Call { function, on, args: args.to_vec() }
}

fn list_event(on: On, event: u32) -> Effect {
    Effect::Virtual { on, slot: 0x3c, args: vec![event, 1] }
}

/// Every virtual method ends with this.
fn panel_input(event: u32, value: u32) -> Effect {
    call(fun::PANEL_INPUT, On::Panel, &[event, value])
}

// --- the handlers ------------------------------------------------------------------------------------------------

/// CSWGuiClassSelection::virtual method. The shoulder buttons 0x35 and 0x36 call the panel's own handler again
/// with 0x2f and 0x30: the whole of it, sound and panel input, comes before the outer panel input.
pub fn class_selection(event: u32, value: u32) -> Vec<Effect> {
    let mut out = Vec::new();
    if value != 0 {
        match event {
            0x28 | 0x2e => {
                out.push(Effect::Sound(0));
                out.push(call(fun::CLASS_BACK, On::Panel, &[]));
            }
            0x35 => out.extend(class_selection(0x2f, value)),
            0x36 => out.extend(class_selection(0x30, value)),
            _ => {}
        }
    }
    out.push(panel_input(event, value));
    out
}

pub fn abilities(event: u32, value: u32, points: i32, free: u32) -> Vec<Effect> {
    let mut out = Vec::new();
    if value != 0 {
        match event {
            0x27 | 0x2d => {
                out.push(Effect::Sound(0));
                out.push(call(fun::ABILITIES_ACCEPT, On::Panel, &[]));
            }
            0x28 | 0x2e => {
                out.push(Effect::Sound(0));
                out.push(call(fun::ABILITIES_BACK, On::Panel, &[]));
            }
            0x2a => {
                out.push(Effect::Sound(0));
                if points > 0 || free == 0 {
                    out.push(call(fun::ABILITIES_RECOMMENDED, On::Panel, &[]));
                }
            }
            0x2f | 0x3f => {
                out.push(Effect::Sound(1));
                out.push(call(fun::ABILITIES_MINUS, On::Panel, &[]));
            }
            0x30 | 0x40 => {
                out.push(Effect::Sound(1));
                out.push(call(fun::ABILITIES_PLUS, On::Panel, &[]));
            }
            0x39 => out.push(list_event(On::Member(0x70), 0x31)),
            0x3a => out.push(list_event(On::Member(0x70), 0x32)),
            _ => {}
        }
    }
    out.push(panel_input(event, value));
    out
}

pub fn skills(event: u32, value: u32) -> Vec<Effect> {
    let mut out = Vec::new();
    if value != 0 {
        match event {
            0x27 | 0x2d => {
                out.push(Effect::Sound(0));
                out.push(call(fun::SKILLS_ACCEPT, On::Panel, &[]));
            }
            0x28 | 0x2e => {
                out.push(Effect::Sound(0));
                out.push(call(fun::SKILLS_BACK, On::Panel, &[]));
            }
            0x2a => {
                out.push(Effect::Sound(0));
                out.push(call(fun::SKILLS_RECOMMENDED, On::Panel, &[]));
            }
            0x2f | 0x3f => {
                out.push(Effect::Sound(1));
                out.push(call(fun::SKILLS_MINUS, On::Panel, &[]));
            }
            0x30 | 0x40 => {
                out.push(Effect::Sound(1));
                out.push(call(fun::SKILLS_PLUS, On::Panel, &[]));
            }
            0x39 => out.push(list_event(On::Member(0x70), 0x31)),
            0x3a => out.push(list_event(On::Member(0x70), 0x32)),
            _ => {}
        }
    }
    out.push(panel_input(event, value));
    out
}

/// CSWGuiCustomPanel::virtual method. `step` is the panel's step, which back lowers before it
/// redraws the step list.
pub fn custom_panel(event: u32, value: u32, step: &mut i32) -> Vec<Effect> {
    let mut out = Vec::new();
    if value != 0 {
        match event {
            0x28 | 0x2e => {
                out.push(Effect::Sound(0));
                if *step == 0 {
                    out.push(call(fun::CUSTOM_FIRST_BACK, On::Panel, &[]));
                } else {
                    *step = step.wrapping_sub(1);
                    out.push(call(fun::CUSTOM_STEPS, On::Panel, &[*step as u32]));
                    match *step {
                        1 => out.push(call(fun::CUSTOM_UNDO_ATTRIBUTES, On::Panel, &[])),
                        2 => out.push(call(fun::CUSTOM_UNDO_LISTS, On::Panel, &[])),
                        _ => {}
                    }
                }
            }
            0x29 => out.push(call(fun::CUSTOM_CANCEL, On::Panel, &[0])),
            0x2d => out.push(Effect::Sound(0)),
            _ => {}
        }
    }
    out.push(panel_input(event, value));
    out
}

pub fn quick_panel(event: u32, value: u32, step: &mut i32) -> Vec<Effect> {
    let mut out = Vec::new();
    if value != 0 {
        match event {
            0x28 | 0x2e => {
                out.push(Effect::Sound(0));
                if *step == 0 {
                    out.push(call(fun::QUICK_FIRST_BACK, On::Panel, &[]));
                } else {
                    *step = step.wrapping_sub(1);
                    out.push(call(fun::QUICK_STEPS, On::Panel, &[*step as u32]));
                }
            }
            0x29 => out.push(call(fun::QUICK_CANCEL, On::Panel, &[0])),
            0x2d => out.push(Effect::Sound(0)),
            _ => {}
        }
    }
    out.push(panel_input(event, value));
    out
}

pub fn quick_or_custom(event: u32, value: u32) -> Vec<Effect> {
    let mut out = Vec::new();
    if value != 0 {
        match event {
            0x28 | 0x2e => {
                out.push(Effect::Sound(0));
                out.push(call(fun::QORC_BACK, On::Panel, &[]));
            }
            0x2d => out.push(Effect::Sound(0)),
            0x39 => out.push(list_event(On::Member(0x6a0), 0x31)),
            0x3a => out.push(list_event(On::Member(0x6a0), 0x32)),
            _ => {}
        }
    }
    out.push(panel_input(event, value));
    out
}

/// CSWGuiPortraitCharGen::virtual method.
pub fn portrait(event: u32, value: u32) -> Vec<Effect> {
    let mut out = Vec::new();
    if value != 0 {
        match event {
            0x27 | 0x2d => {
                out.push(Effect::Sound(0));
                out.push(call(fun::PORTRAIT_ACCEPT, On::Panel, &[]));
            }
            0x28 | 0x2e => {
                out.push(Effect::Sound(0));
                out.push(call(fun::PORTRAIT_BACK, On::Panel, &[]));
            }
            0x2f | 0x35 | 0x3f => {
                out.push(Effect::Sound(1));
                out.push(call(fun::PORTRAIT_PREVIOUS, On::Panel, &[]));
            }
            0x30 | 0x36 | 0x40 => {
                out.push(Effect::Sound(1));
                out.push(call(fun::PORTRAIT_NEXT, On::Panel, &[]));
            }
            _ => {}
        }
    }
    out.push(panel_input(event, value));
    out
}

/// CSWGuiLevelUpCharGen::virtual method: only the back keys.
pub fn levelup_main(event: u32, value: u32) -> Vec<Effect> {
    let mut out = Vec::new();
    if value != 0 && matches!(event, 0x28 | 0x2e) {
        out.push(Effect::Sound(0));
        out.push(call(fun::LEVELUP_CLOSE, On::Panel, &[]));
    }
    out.push(panel_input(event, value));
    out
}

pub fn levelup_panel(event: u32, value: u32) -> Vec<Effect> {
    let mut out = Vec::new();
    if value != 0 {
        match event {
            0x28 | 0x2e => {
                out.push(Effect::Sound(0));
                out.push(call(fun::LEVELUP_STEP, On::Panel, &[1]));
            }
            0x2d => out.push(Effect::Sound(0)),
            _ => {}
        }
    }
    out.push(panel_input(event, value));
    out
}

/// and : the quick or custom panel's two buttons' highlight put 0xf1 or 0xf2 (the strref of
/// the description) through. `right` is the second.
pub fn quick_or_custom_highlight(right: bool) -> Vec<Effect> {
    vec![call(fun::QORC_DESCRIBE, On::Panel, &[if right { 0xf2 } else { 0xf1 }])]
}

/// : the skills panel's row button sends its own control 0x2f with the press flag.
pub fn skills_row_left() -> Vec<Effect> {
    vec![list_event(On::Panel, 0x2f)]
}

// --- OnPanelAdded ----------------------------------------------------------------------------------------------------

pub fn main_panel_added(sub_panel: u32) -> Vec<Effect> {
    vec![call(fun::ADD_PANEL, On::Manager, &[sub_panel, 1, 1]), call(fun::PANEL_ADDED, On::Panel, &[])]
}

/// CSWGuiSkillsCharGen::virtual method.
pub fn skills_added() -> Vec<Effect> {
    vec![call(fun::PANEL_ADDED, On::Panel, &[]), call(fun::CLIENT_SOUND, On::Client, &[0x11, 0x7f00_0000, 0x7f00_0000, 0])]
}

/// CSWGuiAbilitiesCharGen::virtual method.
pub fn abilities_added() -> Vec<Effect> {
    vec![call(fun::PANEL_ADDED, On::Panel, &[]), call(fun::CLIENT_SOUND, On::Client, &[0x10, 0x7f00_0000, 0x7f00_0000, 0])]
}

/// CSWGuiQuickPanel::virtual method: the quick character, the main panel's numbers, the base.
pub fn quick_added() -> Vec<Effect> {
    vec![call(fun::QUICK_CHARACTER, On::Panel, &[]), call(fun::MAIN_NUMBERS, On::Link, &[]), call(fun::PANEL_ADDED, On::Panel, &[])]
}

/// CSWGuiLevelUpCharGen::virtual method: the step panel told whether cancel is allowed (the word at
/// as 0 or 1) and added, layer 1, modal 1.
pub fn levelup_main_added(cancel_allowed: u32, step_panel: u32) -> Vec<Effect> {
    vec![
        call(fun::LEVELUP_ALLOW_CANCEL, On::Held(0x70), &[u32::from(cancel_allowed != 0)]),
        call(fun::ADD_PANEL, On::Manager, &[step_panel, 1, 1]),
        call(fun::PANEL_ADDED, On::Panel, &[]),
    ]
}

pub fn levelup_panel_added_head(cancel_allowed: u32) -> Vec<Effect> {
    let mut out = vec![Effect::Store { at: 0x1c48, value: 0xffff_ffff }, call(fun::LEVELUP_STEP, On::Panel, &[0]), Effect::Copy { from: 0x1c48, to: 0x1c4c }];
    if cancel_allowed == 0 {
        out.push(Effect::Virtual { on: On::Member(0x18a8), slot: 0x88, args: vec![0] });
        out.push(call(fun::SET_COLOR, On::Member(0x1a20), &[0xa7_fd4c]));
        out.push(Effect::Flags { on: On::Panel, at: 0x1a78 + 0x48, clear: 2, set: 0 });
    }
    out.push(call(fun::PANEL_ADDED, On::Panel, &[]));
    out
}

/// CSWGuiPortraitCharGen::virtual method: the fidget's timer, `rand % 300 / 100 + 1` seconds,. The
/// exe divides in double (the process's x87 holds 53 bits) and stores the sum as a float.
pub fn portrait_added(rand: i32) -> Vec<Effect> {
    vec![Effect::Rand, Effect::Store { at: 0x1ce8, value: portrait_timer(rand).to_bits() }]
}

/// `rand % 300 / 100 + 1` as the game's x87 does it: fild of the remainder (C's, so negative for a negative rand)
/// fdiv by the double 100.0, fld1, faddp, fstp to a float.
pub fn portrait_timer(rand: i32) -> f32 {
    let remainder = rand.wrapping_rem(300);
    (f64::from(remainder) / 100.0 + 1.0) as f32
}

/// CSWGuiClassSelection::virtual method: GAMEINPROGRESS: emptied, the Back and Accept repeats (0x28 and 0x2e
/// every 500 ms), the load screen hidden (HideLoadScreen(1, 0, 1)), the base.
pub fn class_selection_added() -> Vec<Effect> {
    vec![
        Effect::CleanDirectory("GAMEINPROGRESS:"),
        call(fun::SET_REPEAT, On::Global(0x00a1_b48c), &[0x28, 500]),
        call(fun::SET_REPEAT, On::Global(0x00a1_b48c), &[0x2e, 500]),
        call(fun::HIDE_LOAD_SCREEN, On::Client, &[1, 0, 1]),
        call(fun::PANEL_ADDED, On::Panel, &[]),
    ]
}

// --- the helpers ----------------------------------------------------------------------------------------------------

/// : the creature's level-up stats' lists popped ( on the dword at ( + 0x310)).
pub fn main_pop_lists() -> Vec<Effect> {
    vec![call(fun::POP_LISTS, On::Stats, &[])]
}

/// : the same through the panel's link, when it has one.
pub fn custom_undo_lists(link: u32) -> Vec<Effect> {
    if link != 0 { vec![call(fun::MAIN_POP_LISTS, On::Link, &[])] } else { Vec::new() }
}

/// (the custom panel's current step button) and (the quick panel's): the step's text colour
/// the highlight and its bit 6. The quick one first draws the main panel's camera at step 0.
pub fn custom_step_button(step: u32) -> Vec<Effect> {
    let at = 0x1400u32.wrapping_add(step.wrapping_mul(0x1d0)).wrapping_add(0x18);
    vec![call(fun::SET_COLOR, On::Member(at), &[0xa7_fdac]), Effect::Flags { on: On::Panel, at: at.wrapping_add(0x38), clear: 0x40, set: 0x40 }]
}

pub fn quick_step_button(step: u32) -> Vec<Effect> {
    let mut out = Vec::new();
    if step == 0 {
        out.push(call(fun::MAIN_CAMERA, On::Link, &[]));
    }
    let at = 0xae8u32.wrapping_add(step.wrapping_mul(0x1d0)).wrapping_add(0x18);
    out.push(call(fun::SET_COLOR, On::Member(at), &[0xa7_fdac]));
    out.push(Effect::Flags { on: On::Panel, at: at.wrapping_add(0x38), clear: 0x40, set: 0x40 });
    out
}

pub fn custom_name_to_main(name: u32) -> Vec<Effect> {
    vec![Effect::Virtual { on: On::Creature, slot: 0x70, args: Vec::new() }, call(fun::MAIN_NAME, On::Panel, &[name]), call(fun::EXO_DESTRUCT, On::Local, &[])]
}

/// and : a row's label (the skills', the attributes', 0x148 each) and button
/// (0x1aa0 and 0x16c8, 0x1d0 each) lose bit 6 (the highlight) when the highlight leaves `row`.
pub fn skills_row_leaves(row: u32) -> Vec<Effect> {
    row_leaves(0xfd8, 0x1aa0, row)
}

pub fn abilities_row_leaves(row: u32) -> Vec<Effect> {
    row_leaves(0xe90, 0x16c8, row)
}

fn row_leaves(label: u32, button: u32, row: u32) -> Vec<Effect> {
    vec![
        Effect::Flags { on: On::Panel, at: label.wrapping_add(row.wrapping_mul(0x148)).wrapping_add(0x38), clear: 0x40, set: 0 },
        Effect::Flags { on: On::Panel, at: button.wrapping_add(row.wrapping_mul(0x1d0)).wrapping_add(0x38), clear: 0x40, set: 0 },
    ]
}

/// : the quick or custom panel's back: the main panel's when it has one, then the panel's
/// own bit 7 cleared and its bits 8 and 9 set to 2 (marked for removal).
pub fn qorc_back(link: u32) -> Vec<Effect> {
    let mut out = Vec::new();
    if link != 0 {
        out.push(call(fun::MAIN_BACK, On::Link, &[]));
    }
    out.push(Effect::Flags { on: On::Panel, at: 0x48, clear: 0x80, set: 0 });
    out.push(Effect::Flags { on: On::Panel, at: 0x48, clear: 0x300, set: 0x200 });
    out
}

/// : the manager's modal panel popped, then the step panel's and the panel's own flags: bit 7
/// cleared, bits 8 and 9 set to 2.
pub fn levelup_panels_down() -> Vec<Effect> {
    vec![
        call(fun::POP_MODAL, On::Manager, &[]),
        Effect::Flags { on: On::Held(0x70), at: 0x48, clear: 0x80, set: 0 },
        Effect::Flags { on: On::Held(0x70), at: 0x48, clear: 0x300, set: 0x200 },
        Effect::Flags { on: On::Panel, at: 0x48, clear: 0x80, set: 0 },
        Effect::Flags { on: On::Panel, at: 0x48, clear: 0x300, set: 0x200 },
    ]
}

pub fn levelup_close() -> Vec<Effect> {
    vec![call(fun::LEVELUP_PANELS_DOWN, On::Panel, &[]), call(fun::SHEET_ATTACH_HEAD, On::Link, &[])]
}

// --- the main panel's frame and the portrait screens' pose -------------------------------------------------------------

/// A step of CSWGuiMainCharGen::virtual method, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    /// The creature added to the view's scene again.
    AttachCreature,
    /// The camera's attach behaviour: = 1 and the translation (0, 0, the creature's
    /// head height) written.
    HeadOffset,
    /// CSWCCreature::CGPauseCycle(creature, dt, 0): the idle's fidgets.
    PauseCycle,
    /// CSWGuiPanel::Draw(dt).
    Draw,
}

pub fn main_panel_frame(has_creature: bool, menu_3d: bool, drawn: bool, model_changed: bool, has_behaviour: bool) -> Vec<Frame> {
    let mut out = Vec::new();
    if has_creature && menu_3d && drawn {
        if model_changed {
            out.push(Frame::AttachCreature);
            if has_behaviour {
                out.push(Frame::HeadOffset);
            }
        }
        out.push(Frame::PauseCycle);
    }
    out.push(Frame::Draw);
    out
}

/// The animation and play on the main panel's creature (its body 0xff and head 0xfe) as the
/// portrait screen is added: "pause2", speed 1.0, flags 0, start 0.
pub const PORTRAIT_POSE: (&str, f32, u32, u32) = ("pause2", 1.0, 0, 0);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_portrait_timer_is_expected_double_division_stored_as_a_float() {
        assert_eq!(portrait_timer(0), 1.0);
        assert_eq!(portrait_timer(299), (2.99f64 + 1.0) as f32);
        assert_eq!(portrait_timer(300), 1.0);
        assert_eq!(portrait_timer(-7), (-0.07f64 + 1.0) as f32);
        assert_eq!(portrait_timer(i32::MIN), (-248.0f64 / 100.0 + 1.0) as f32);
    }

    #[test]
    fn the_main_panels_frame_runs_the_pause_cycle_when_drawn() {
        assert_eq!(main_panel_frame(true, true, true, false, true), [Frame::PauseCycle, Frame::Draw]);
        assert_eq!(main_panel_frame(true, true, true, true, true), [Frame::AttachCreature, Frame::HeadOffset, Frame::PauseCycle, Frame::Draw]);
        assert_eq!(main_panel_frame(true, true, true, true, false), [Frame::AttachCreature, Frame::PauseCycle, Frame::Draw]);
        // Without a creature, the 3D menu or the drawn bit: Draw alone.
        for (c, m, d) in [(false, true, true), (true, false, true), (true, true, false)] {
            assert_eq!(main_panel_frame(c, m, d, true, true), [Frame::Draw]);
        }
        assert_eq!(PORTRAIT_POSE, ("pause2", 1.0, 0, 0));
    }

    #[test]
    fn a_release_reaches_only_the_panel() {
        for f in [class_selection, skills, portrait, levelup_main, levelup_panel, quick_or_custom] {
            assert_eq!(f(0x28, 0), vec![panel_input(0x28, 0)]);
        }
        assert_eq!(abilities(0x28, 0, 5, 0), vec![panel_input(0x28, 0)]);
    }
}
