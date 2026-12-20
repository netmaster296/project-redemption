//! The x87 comparisons are spelled out where their unordered (NaN) case differs from Rust's
//! operators: `test ah, 0x41; jne` goes on only for `v > c`; `test ah, 0x41; jp` only for `v <= c`
//! ordered; `test ah, 0x44; jnp` goes on unless `v == c` (NaN goes on).

use tsl_gui::world::{Conv, Mem, Res, World};


pub const F_GET_SW_PARTY: u32 = 0x0073_fb90;
pub const F_GET_PLAYER_CHARACTER: u32 = 0x007e_5d80;
pub const F_PARTY_SLOTS: u32 = 0x0074_ee90;
pub const F_PARTY_ITEM_PULSES: u32 = 0x0074_fa50;
pub const F_UPDATE_INDICATOR: u32 = 0x0074_fb20;
pub const F_MENU_TIMERS: u32 = 0x0074_31d0;
pub const F_POPULATE_MENUS: u32 = 0x0074_cfe0;
pub const F_GET_SERVER_CREATURE: u32 = 0x0077_d800;
pub const F_IS_DEBILITATED: u32 = 0x006d_aa00;
pub const F_GET_GUI_STRING: u32 = 0x0074_08f0;
pub const F_GET_CHARACTER: u32 = 0x007e_5da0;
pub const F_CLIENT_TO_SERVER_ID: u32 = 0x0051_c8b0;
pub const F_GET_ITEM_BY_ID: u32 = 0x0051_c0e0;
/// on the server creature: may it use the item.
pub const F_CAN_USE_ITEM: u32 = 0x005d_2f80;
pub const F_SET_TEXT: u32 = 0x0041_6e30;
pub const F_SET_DEFAULT_COLOR: u32 = 0x0041_7140;
pub const F_INDICATOR_STEP: u32 = 0x0074_5d90;
pub const F_SLIDE: u32 = 0x0074_5560;
pub const F_MEMBER_FLAGS: u32 = 0x0074_4f00;
pub const F_GET_COMBAT_MODE: u32 = 0x0074_0860;
pub const F_SHOW_ACTION_QUEUE: u32 = 0x0074_e910;
pub const F_FLASH_STEP: u32 = 0x0074_17d0;
pub const F_QUEUE_ICONS: u32 = 0x0074_dc80;
pub const F_MINIMAP: u32 = 0x0075_0790;
pub const F_PANEL_DRAW: u32 = 0x0040_ec90;
pub const F_MENU_DRAW: u32 = 0x0074_3280;
/// : AurGUIStartLayer, (the viewport: x, y, w, h, colour *, 0, alpha)
/// AurGUICloseViewport, AurGUIStopLayer.
pub const F_START_LAYER: u32 = 0x0047_92c0;
pub const F_OPEN_VIEWPORT: u32 = 0x0047_9460;
pub const F_CLOSE_VIEWPORT: u32 = 0x0047_99c0;
pub const F_STOP_LAYER: u32 = 0x0047_93f0;
pub const F_EFFECT_ICONS: u32 = 0x0074_5770;
// virtual method's.
pub const F_HELP_OPEN: u32 = 0x0074_6670;
pub const F_HELP_CLOSE: u32 = 0x0074_67c0;
pub const F_GET_IN_GAME_GUI: u32 = 0x0073_f750;
pub const F_MANAGER_HAS_PANEL: u32 = 0x0041_0800;
pub const F_ACTION_MENU_ENTRY: u32 = 0x0074_6f40;
pub const F_ACTION_MENU_STEP: u32 = 0x0074_7010;
pub const F_ACTION_MENU_CLOSE: u32 = 0x0074_d8f0;
pub const F_SHOW_IN_GAME_GUI: u32 = 0x007c_9df0;
pub const F_SET_INPUT_CLASS: u32 = 0x0073_fee0;
pub const F_GET_PLAYER_CREATURE_ID: u32 = 0x0073_f470;
pub const F_PARTY_INDEX: u32 = 0x007e_6be0;
pub const F_SET_COMBAT_MESSAGE: u32 = 0x007e_5120;
pub const F_GET_PLAYER_CREATURE: u32 = 0x0073_f450;
pub const F_GET_PARTY_TABLE: u32 = 0x0051_c8d0;
/// on the player creature: can it go into stealth (TB_STEALTH shown).
pub const F_CAN_STEALTH: u32 = 0x0077_fe50;
/// return_true on the player creature: BTN_SWAPWEAPONS shown.
pub const F_RETURN_TRUE: u32 = 0x0078_cf90;
pub const F_GET_PAUSED_BY_COMBAT: u32 = 0x0074_0330;
pub const F_GET_CLIENT_OPTIONS: u32 = 0x0072_fb00;

// --- The globals they read --------------------------------------------------------------------------

/// g_pAppManager: +4 the client app, +8 the server app.
pub const APP_MANAGER: u32 = 0x00a1_b4a4;
/// The GUI manager.
pub const GUI_MANAGER: u32 = 0x00a1_b49c;
/// : the HUD draws (the client's GUI is on).
pub const DRAW_ON: u32 = 0x00a1_06dc;
pub const HELP_REQUEST: u32 = 0x00a1_031c;
pub const HELP_DELAY: u32 = 0x00a7_eae4;
pub const HELP_FLAG: u32 = 0x00a7_eae0;
pub const HELP_TIMER: u32 = 0x00a1_0320;
pub const PAD_FOCUS: u32 = 0x00a1_0340;
pub const PAD_ACTIVE: u32 = 0x00a7_fcc0;
pub const MENUS_REQUEST: u32 = 0x00a7_ead0;
/// The highlight colour SetDefaultColor is given.
pub const HIGHLIGHT_COLOR: u32 = 0x00a7_fdac;

// --- The members -------------------------------------------------------------------------------------

pub const PROMPT_UP: u32 = 0x15230;
pub const PROMPT_SLOT: u32 = 0x15234;
pub const PROMPT_ITEM: u32 = 0x15238;
pub const PROMPT_TIMER: u32 = 0x1540c;
pub const PROMPT_MESSAGE: u32 = 0x15410;
pub const PROMPT_BUTTON: u32 = 0x1523c;
pub const PROMPT_TEXT: u32 = 0x153b4;

const FLAGS: u32 = 0x48;
const VISIBLE: u32 = 2;
/// A toggle's lit bit.
const LIT: u32 = 0x1d4;

/// The x87 comparisons (see the module's notes).
fn above(v: f32, c: f32) -> bool {
    v > c
}
fn at_most(v: f32, c: f32) -> bool {
    v <= c
}

fn app(w: &mut dyn World) -> Res<u32> {
    let a = w.r32(APP_MANAGER)?;
    w.r32(a + 4)
}

fn server_app(w: &mut dyn World) -> Res<u32> {
    let a = w.r32(APP_MANAGER)?;
    w.r32(a + 8)
}

fn ccall(w: &mut dyn World, f: u32, args: &[u32]) -> Res<u32> {
    w.call(f, Conv::Cdecl, 0, args)
}

/// CClientExoApp::GetGUIString(strref)'s text (into a CExoString of the world's scratch).
fn gui_string(w: &mut dyn World, strref: u32) -> Res<Vec<u8>> {
    let a = app(w)?;
    let out = w.scratch(8)?;
    w.tcall(F_GET_GUI_STRING, a, &[out, strref])?;
    let text = w.exo_get(out)?;
    w.exo_drop(out)?;
    Ok(text)
}

/// CSWGuiTextParams::SetText(text) then SetDefaultColor on the prompt's text.
fn prompt_text(w: &mut dyn World, hud: u32, text: &[u8]) -> Res<()> {
    let t = w.scratch(8)?;
    w.exo_init(t, text)?;
    w.tcall(F_SET_TEXT, hud + PROMPT_TEXT, &[t])?;
    w.exo_drop(t)?;
    w.tcall(F_SET_DEFAULT_COLOR, hud + PROMPT_TEXT, &[HIGHLIGHT_COLOR])?;
    Ok(())
}

fn prompt_show(w: &mut dyn World, hud: u32, on: u32, dt: f32) -> Res<()> {
    let b = hud + PROMPT_BUTTON;
    w.vcall(b, 0x88, &[on])?;
    w.wbits(b + FLAGS, VISIBLE, VISIBLE)?;
    w.vcall(b, 0x38, &[dt.to_bits()])?;
    Ok(())
}

pub fn update14(w: &mut dyn World, hud: u32, dt: f32) -> Res<()> {
    if (w.r32(hud + FLAGS)? >> 6) & 1 == 0 {
        return Ok(());
    }
    let a = app(w)?;
    let party = w.tcall(F_GET_SW_PARTY, a, &[])?;
    let pc = w.tcall(F_GET_PLAYER_CHARACTER, party, &[])?;
    let id = if pc == 0 { 0x7f00_0000 } else { w.r32(pc + 4)? };
    if id == 0x7f00_0000 {
        return Ok(());
    }
    // The action bar's message timer.
    let t = w.rf32(hud + 0x70)?;
    if t != -1.0 {
        let t = t - dt;
        w.wf32(hud + 0x70, t)?;
        if at_most(t, 0.0) {
            w.wf32(hud + 0x70, -1.0)?;
        }
    }
    w.tcall(F_PARTY_SLOTS, hud, &[])?;
    w.tcall(F_PARTY_ITEM_PULSES, hud, &[])?;
    let m = w.r32(hud + 0x1c)?;
    let frame = w.r32(m + 0x60)?;
    w.tcall(F_UPDATE_INDICATOR, hud, &[frame])?;
    w.tcall(F_MENU_TIMERS, hud + 0xcc, &[dt.to_bits()])?;
    w.tcall(F_POPULATE_MENUS, hud, &[1])?;
    // The prompt drops when the leader can't act: debilitated, dead, or, with
    // set, at 0 hit points or fewer (dispatch table (0), a short).
    if w.r32(hud + PROMPT_UP)? != 0 {
        let srv = w.tcall(F_GET_SERVER_CREATURE, pc, &[])?;
        if srv != 0 {
            let mut drop = w.tcall(F_IS_DEBILITATED, srv, &[0])? != 0;
            if !drop {
                drop = w.vcall(srv, 0x94, &[])? != 0;
            }
            if !drop && w.r32(srv + 0x11ac)? != 0 {
                drop = (w.vcall(srv, 0x9c, &[0])? as u16 as i16) < 1;
            }
            if drop {
                w.w32(hud + PROMPT_UP, 0)?;
            }
        }
    }
    if w.r32(hud + PROMPT_UP)? != 0 {
        w.wf32(hud + PROMPT_TIMER, 0.0)?;
        w.w32(hud + PROMPT_MESSAGE, 0)?;
        let slot = w.ri32(hud + PROMPT_SLOT)?;
        let mut text;
        if slot == -1 {
            // "Choose a party member" + "\n" + the cancel line (GUI 0x1e61e, 0x1e621).
            text = gui_string(w, 0x1e61e)?;
            text.extend_from_slice(b"\n");
            text.extend(gui_string(w, 0x1e621)?);
        } else {
            // Slot 2 in a party of other than three is the second character.
            let mut s = slot;
            if s == 2 {
                let a = app(w)?;
                let party = w.tcall(F_GET_SW_PARTY, a, &[])?;
                if w.r32(party)? != 3 {
                    s = 1;
                }
            }
            let a = app(w)?;
            let party = w.tcall(F_GET_SW_PARTY, a, &[])?;
            let ch = w.tcall(F_GET_CHARACTER, party, &[s as u32])?;
            let item_id = w.r32(hud + PROMPT_ITEM)?;
            let sa = server_app(w)?;
            let sid = w.tcall(F_CLIENT_TO_SERVER_ID, sa, &[item_id])?;
            let sa = server_app(w)?;
            let item = w.tcall(F_GET_ITEM_BY_ID, sa, &[sid])?;
            let srv = w.tcall(F_GET_SERVER_CREATURE, ch, &[])?;
            let usable = w.tcall(F_CAN_USE_ITEM, srv, &[item, 0, 1])?;
            // "Use on" / "Can't use on" (GUI 0x1e61f / 0x1e620) + " " + the name +
            // "\n" + the cancel line.
            text = gui_string(w, if usable != 0 { 0x1e61f } else { 0x1e620 })?;
            text.extend_from_slice(b" ");
            let out = w.scratch(8)?;
            w.vcall(ch, 0x70, &[out])?;
            text.extend(w.exo_get(out)?);
            w.exo_drop(out)?;
            text.extend_from_slice(b"\n");
            text.extend(gui_string(w, 0x1e621)?);
        }
        prompt_text(w, hud, &text)?;
        prompt_show(w, hud, 1, dt)?;
    } else if above(w.rf32(hud + PROMPT_TIMER)?, 0.0) {
        let t = w.rf32(hud + PROMPT_TIMER)? - dt;
        w.wf32(hud + PROMPT_TIMER, t)?;
        if at_most(t, 0.0) {
            w.wf32(hud + PROMPT_TIMER, 0.0)?;
        } else {
            // A timed message.
            let strref = w.r32(hud + PROMPT_MESSAGE)?;
            let a = app(w)?;
            let out = w.scratch(8)?;
            w.tcall(F_GET_GUI_STRING, a, &[out, strref])?;
            w.tcall(F_SET_TEXT, hud + PROMPT_TEXT, &[out])?;
            w.exo_drop(out)?;
            w.tcall(F_SET_DEFAULT_COLOR, hud + PROMPT_TEXT, &[HIGHLIGHT_COLOR])?;
            prompt_show(w, hud, 0, dt)?;
        }
    } else {
        w.wbits(hud + PROMPT_BUTTON + FLAGS, VISIBLE, 0)?;
    }
    // The 13 indicators, by the manager's frame time.
    for i in 0..13 {
        let m = w.r32(hud + 0x1c)?;
        let frame = w.r32(m + 0x60)?;
        w.tcall(F_INDICATOR_STEP, hud + 0xa908 + i * 0x154, &[frame])?;
    }
    // The slots' slide.
    if above(w.rf32(hud + 0x56c4)?, 0.0) {
        let t = w.rf32(hud + 0x56c4)? - dt;
        w.wf32(hud + 0x56c4, t)?;
        if above(t, 0.0) {
            for i in 0..3 {
                let t = w.r32(hud + 0x56c4)?;
                w.tcall(F_SLIDE, hud + 0x1f34 + i * 0xde4, &[t])?;
            }
            let t = w.r32(hud + 0x56c4)?;
            w.tcall(F_SLIDE, hud + 0x48e0, &[t])?;
        } else {
            for i in 0..3 {
                w.tcall(F_SLIDE, hud + 0x1f34 + i * 0xde4, &[0.25f32.to_bits()])?;
            }
            w.tcall(F_SLIDE, hud + 0x48e0, &[0.25f32.to_bits()])?;
            w.tcall(F_MEMBER_FLAGS, hud + 0x48e0, &[0, 0, 0, 0])?;
            w.wf32(hud + 0x56c4, 0.0)?;
        }
    }
    let a = app(w)?;
    let combat = w.tcall(F_GET_COMBAT_MODE, a, &[])?;
    w.tcall(F_SHOW_ACTION_QUEUE, hud, &[combat])?;
    for i in 0..7 {
        w.tcall(F_FLASH_STEP, hud + 0x733c + i * 0x750, &[dt.to_bits()])?;
    }
    if (w.r32(hud + 0xa904)? >> 1) & 1 != 0 {
        w.tcall(F_QUEUE_ICONS, hud, &[])?;
    }
    if w.r32(DRAW_ON)? == 0 {
        return Ok(());
    }
    let d = dt.to_bits();
    w.tcall(F_MINIMAP, hud, &[d])?;
    w.tcall(F_PANEL_DRAW, hud, &[d])?;
    w.tcall(F_MENU_DRAW, hud + 0xcc, &[d])?;
    ccall(w, F_START_LAYER, &[])?;
    let (x, y, ww, hh) = (w.r32(hud + 4)?, w.r32(hud + 8)?, w.r32(hud + 0xc)?, w.r32(hud + 0x10)?);
    let alpha = w.r32(hud + 0x50)?;
    if ccall(w, F_OPEN_VIEWPORT, &[x, y, ww, hh, hud + 0x54, 0, alpha])? != 0 {
        // The floating texts, newest first.
        let n = w.ri32(hud + 0x5960 + 4)?;
        let mut i = n - 1;
        while i >= 0 {
            let list = w.r32(hud + 0x5960)?;
            if w.r32(list + 4 * i as u32)? != 0 {
                let list = w.r32(hud + 0x5960)?;
                let f = w.r32(list + 4 * i as u32)?;
                w.vcall(f, 0x38, &[d])?;
            }
            i -= 1;
        }
        ccall(w, F_CLOSE_VIEWPORT, &[])?;
    }
    for i in 0..3 {
        w.tcall(F_EFFECT_ICONS, hud + 0x1f34 + i * 0xde4, &[d, (i == 0) as u32])?;
    }
    w.tcall(F_EFFECT_ICONS, hud + 0x48e0, &[d, 0])?;
    ccall(w, F_STOP_LAYER, &[])?;
    Ok(())
}

/// The controls virtual method's pad check compares the hovered control with: the seven action
/// slots' four controls and the target menu's three slots' four.
fn slot_controls() -> impl Iterator<Item = u32> {
    let actions = (0..7u32).flat_map(|i| [0x733c, 0x750c, 0x76dc, 0x78ac].map(|o| o + i * 0x750));
    let targets = (0..3u32).flat_map(|i| [0x120, 0x2f0, 0x4c0, 0x690].map(|o| o + i * 0x750));
    actions.chain(targets)
}

pub fn update15(w: &mut dyn World, hud: u32, dt: f32) -> Res<()> {
    // The help overlay's request, when no modal panel is up.
    let m = w.r32(hud + 0x1c)?;
    if w.r32(m + 0x98)? == 0 && w.ri32(HELP_REQUEST)? >= 0 {
        if w.ri32(HELP_DELAY)? <= 0 {
            let flag = (w.r32(HELP_FLAG)? != 0) as u32;
            let page = w.r32(HELP_REQUEST)?;
            ccall(w, F_HELP_OPEN, &[page, flag])?;
            w.w32(HELP_REQUEST, u32::MAX)?;
        }
        let d = w.ri32(HELP_DELAY)?;
        w.wi32(HELP_DELAY, d.wrapping_sub(1))?;
    }
    // The help overlay's timer.
    if above(w.rf32(HELP_TIMER)?, 0.0) {
        let t = w.rf32(HELP_TIMER)? - dt;
        w.wf32(HELP_TIMER, t)?;
        if at_most(t, 0.0) {
            w.tcall(F_HELP_CLOSE, hud, &[0])?;
        }
    }
    // The pad's action menu: stepped while it is the manager's, closed when an in-game screen
    // is up or the pad left its slots.
    let a = app(w)?;
    let gui = w.tcall(F_GET_IN_GAME_GUI, a, &[])?;
    let screens = w.r32(gui + 0xcc)?;
    let a = app(w)?;
    let gui = w.tcall(F_GET_IN_GAME_GUI, a, &[])?;
    let _ = w.r32(gui + 0x30)?;
    let mgr = w.r32(GUI_MANAGER)?;
    if w.tcall(F_MANAGER_HAS_PANEL, mgr, &[hud + 0xffb8])? != 0 {
        if w.ri32(hud + 0x146dc)? > 0 {
            let n = w.ri32(hud + 0x146dc)?;
            w.wi32(hud + 0x146dc, n - 1)?;
            let focus = w.r32(PAD_FOCUS)?;
            let e = w.tcall(F_ACTION_MENU_ENTRY, hud, &[focus])?;
            w.tcall(F_ACTION_MENU_STEP, hud, &[e])?;
        }
        let mut on_menu = false;
        let mgr = w.r32(GUI_MANAGER)?;
        let obj = w.r32(mgr + 0x10)?;
        if obj != 0 {
            let c = w.vcall(obj, 0x30, &[])?;
            if c != 0 {
                if w.r32(c + 0x38)? == hud + 0xffb8 {
                    on_menu = true;
                } else {
                    on_menu = slot_controls().any(|o| hud + o == c);
                }
            }
        }
        let away = w.r32(PAD_ACTIVE)? != 0 && !on_menu;
        if screens != 0 || away {
            w.w8(hud + 0x146e0, 1)?;
            w.tcall(F_ACTION_MENU_CLOSE, hud, &[0])?;
        }
    }
    // The menus request: at 0 the in-game menu (screen 6) opens.
    let r = w.r32(MENUS_REQUEST)?;
    if r != 0 {
        let r = r.wrapping_sub(1);
        w.w32(MENUS_REQUEST, r)?;
        if r == 0 {
            let a = app(w)?;
            let gui = w.tcall(F_GET_IN_GAME_GUI, a, &[])?;
            if w.tcall(F_SHOW_IN_GAME_GUI, gui, &[6])? != 0 {
                let a = app(w)?;
                w.tcall(F_SET_INPUT_CLASS, a, &[2, 1])?;
            }
        }
    }
    // The floating texts' Update, newest first.
    let n = w.ri32(hud + 0x5960 + 4)?;
    let mut i = n - 1;
    while i >= 0 {
        let list = w.r32(hud + 0x5960)?;
        if w.r32(list + 4 * i as u32)? != 0 {
            let list = w.r32(hud + 0x5960)?;
            let f = w.r32(list + 4 * i as u32)?;
            w.vcall(f, 0xa0, &[dt.to_bits()])?;
        }
        i -= 1;
    }
    // The combat message's fade ( the seconds left; LBL_CMBTMODEMSG's alpha
    // ), and at its end "Combat mode engaged." to the leader's party data.
    let left = w.rf32(hud + 0x7334)?;
    if left != -1.0 {
        let t = left - dt;
        w.wf32(hud + 0x7334, t)?;
        if at_most(t, 0.0) {
            w.wf32(hud + 0x7334, -1.0)?;
            let a = app(w)?;
            let id = w.tcall(F_GET_PLAYER_CREATURE_ID, a, &[])?;
            let party = w.tcall(F_GET_SW_PARTY, a, &[])?;
            let index = w.tcall(F_PARTY_INDEX, party, &[id])? as i32;
            if index >= 0 {
                let party = w.tcall(F_GET_SW_PARTY, a, &[])?;
                w.tcall(F_SET_COMBAT_MESSAGE, party + 0x24 + index as u32 * 0x88, &[0x1b2c7])?;
            }
        } else {
            let mut alpha = 1.0f32;
            let r = t / w.rf32(hud + 0x7330)?;
            if r < 0.5 {
                alpha = r + r;
            }
            w.wf32(hud + 0x706c, alpha)?;
        }
    }
    // The toggles: TB_SOLO shown with a party, lit in solo mode; TB_STEALTH shown when the player
    // creature can go into stealth, lit in it; BTN_SWAPWEAPONS shown with a player
    // creature; TB_PAUSE lit while paused by combat.
    let a = app(w)?;
    let pc = w.tcall(F_GET_PLAYER_CREATURE, a, &[])?;
    let sa = server_app(w)?;
    let table = w.tcall(F_GET_PARTY_TABLE, sa, &[])?;
    let count = w.ri32(table)?;
    w.wbits(hud + 0xce24 + FLAGS, VISIBLE, if count > 0 { VISIBLE } else { 0 })?;
    let sa = server_app(w)?;
    let table = w.tcall(F_GET_PARTY_TABLE, sa, &[])?;
    let solo = w.r32(table + 0x238)?;
    w.wbits(hud + 0xce24 + LIT, 1, solo & 1)?;
    let stealthy = if pc != 0 { w.tcall(F_CAN_STEALTH, pc, &[])? } else { 0 };
    w.wbits(hud + 0xd0ec + FLAGS, VISIBLE, (stealthy & 1) << 1)?;
    let stealth = if pc != 0 { w.r32(pc + 0x19c)? } else { 0 };
    w.wbits(hud + 0xd0ec + LIT, 1, stealth & 1)?;
    let swap = if pc != 0 { w.tcall(F_RETURN_TRUE, pc, &[])? } else { 0 };
    w.wbits(hud + 0xd3b4 + FLAGS, VISIBLE, (swap & 1) << 1)?;
    let a = app(w)?;
    let paused = w.tcall(F_GET_PAUSED_BY_COMBAT, a, &[])?;
    w.wbits(hud + 0xcb5c + LIT, 1, paused & 1)?;
    // The menu bar and LBL_MENUBG shown unless the options hide them.
    let a = app(w)?;
    let options = w.tcall(F_GET_CLIENT_OPTIONS, a, &[])?;
    let shown = if options == 0 { 1 } else { ((w.r32(options + 0x1c)? >> 9) & 1 == 0) as u32 };
    for off in [0xba4c, 0xbc1c, 0xbdec, 0xbfbc, 0xc18c, 0xc35c, 0xc52c, 0xc6fc, 0xc8cc] {
        w.wbits(hud + off + FLAGS, VISIBLE, (shown & 1) << 1)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The x87 comparisons as the jumps read them ( `test ah, 0x41; jne` and
    /// `jp`): NaN takes neither.
    #[test]
    fn the_comparisons_with_nan() {
        assert!(above(0.5, 0.0) && !above(0.0, 0.0) && !above(f32::NAN, 0.0));
        assert!(at_most(0.0, 0.0) && at_most(-1.0, 0.0) && !at_most(f32::NAN, 0.0) && !at_most(0.5, 0.0));
    }
}
