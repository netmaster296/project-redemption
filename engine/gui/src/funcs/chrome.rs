use crate::addr;
use crate::fpu::{ftol, x87_copy};
use crate::obj::{control, manager};
use crate::world::{Conv, Mem, Res, World};

use super::a;
use super::controls::F_LISTBOX_HIT_LOCAL;
use super::core::F_LIST_INSERT;
use super::dispatch::{F_GET_INPUT_CLASS, F_PTR_LIST_CTOR};
use super::manager::{F_MANAGER_MODAL_POS, GET_CLIENT_OPTIONS};
use super::panel::{AUR_CLOSE_VIEWPORT, AUR_OPEN_VIEWPORT, AUR_START_LAYER, AUR_STOP_LAYER};

// --- The functions of this module (their table entries are in funcs/mod.rs) ------------------------

pub const F_MANAGER_CTOR: u32 = 0x0041_00c0;
pub const F_NEW_TOOLTIP_PANEL: u32 = 0x0041_4090;
pub const F_LOAD_GUI_SOUNDS: u32 = 0x0041_1f50;
pub const F_MANAGER_DRAW: u32 = 0x0041_13a0;
pub const F_MANAGER_DISPLAY_TOOLTIP: u32 = 0x0041_3e90;
pub const F_MANAGER_CHANGE_TOOLTIP_TEXT: u32 = 0x0041_3f60;
pub const F_CONTROL_DISPLAY_TOOLTIP: u32 = 0x0041_9420;
pub const F_LISTBOX_DISPLAY_TOOLTIP: u32 = 0x0042_0f10;
pub const F_ACTIVATE_SOFTWARE_MOUSE: u32 = 0x0041_3650;
pub const F_FREE_SOFTWARE_MOUSE: u32 = 0x0041_39d0;
pub const F_HIDE_SOFTWARE_MOUSE: u32 = 0x0041_3a40;
pub const F_SHOW_SOFTWARE_MOUSE: u32 = 0x0041_3a60;
pub const F_SET_SOFTWARE_MOUSE_CURSOR: u32 = 0x0041_3a80;
pub const F_SCENE_CTOR: u32 = 0x0041_7f40;
pub const F_SCENE_ADD_NAMED: u32 = 0x0041_8360;
pub const F_SCENE_ADD_MODEL: u32 = 0x0041_83b0;
pub const F_SCENE_REMOVE_MODEL: u32 = 0x0041_8430;
pub const F_SCENE_GET_MODEL: u32 = 0x0041_84b0;
pub const F_SCENE_DRAW: u32 = 0x0041_84f0;

// --- What they call outside the GUI's code -----------------------------------------------------------

pub const CRESREF_CTOR: u32 = 0x0071_07f0;
pub const CRESREF_FROM_TEXT: u32 = 0x0071_0840;
pub const CRESREF_FROM_STRING: u32 = 0x0071_0810;
pub const CRESREF_ASSIGN_TEXT: u32 = 0x0071_0eb0;
pub const CRESREF_GET_STR: u32 = 0x0071_09b0;
pub const EXO_CTOR: u32 = 0x0073_3540;
pub const EXO_FROM_TEXT: u32 = 0x0073_3570;
pub const EXO_ASSIGN_TEXT: u32 = 0x0073_38d0;
pub const EXO_ASSIGN: u32 = 0x0073_37c0;
pub const EXO_PLUS: u32 = 0x0073_3df0;
pub const EXO_DTOR: u32 = 0x0073_3780;
pub const EXO_CSTR: u32 = 0x0073_4010;
pub const TOOLTIP_PANEL_CTOR: u32 = 0x0075_fda0;
pub const TOOLTIP_SET_TEXT: u32 = 0x0075_ff30;
pub const TOOLTIP_POSITION: u32 = 0x0075_ff50;
/// The tooltip panel's size (operator new 0x1b0).
pub const TOOLTIP_PANEL_SIZE: u32 = 0x1b0;
pub const C2DA_CTOR: u32 = 0x0071_ad40;
pub const C2DA_LOAD: u32 = 0x0071_c3d0;
pub const C2DA_GET_STRING: u32 = 0x0071_b1d0;
pub const C2DA_GET_INT: u32 = 0x0071_bcf0;
/// C2DA's size and its row count.
pub const C2DA_SIZE: u32 = 0x54;
pub const C2DA_ROWS: u32 = 0x24;
pub const SOUND_SOURCE_CTOR: u32 = 0x0070_ab90;
pub const SOUND_SET_PRIORITY_GROUP: u32 = 0x0070_acc0;
/// The priority group of the GUI's sounds.
pub const GUI_SOUND_GROUP: u32 = 0xb;
pub const INPUT_GET_EVENT: u32 = 0x0072_f9b0;
pub const INPUT: u32 = 0x00a1_b48c;
pub const KEY_ROW_BASE: u32 = 0x0099_c894;
pub const TWO_DAS: u32 = 0x00a1_b4d0;
pub const NEW_AUR_OBJECT: u32 = 0x0046_2320;
pub const CREATE_SCENE: u32 = 0x0046_d3c0;
pub const CREATE_CAMERA: u32 = 0x0048_1ac0;
pub const ANIMATE_EXTERNAL: u32 = 0x0045_1e60;
pub const AREA_DISPLAY_MODE: u32 = 0x007a_b800;
pub const LOAD_SCREEN_EXISTS: u32 = 0x0073_ffa0;
pub const TOOLTIPS_HELD: u32 = 0x0074_1290;
pub const DRAW_SAFE_REGION: u32 = 0x0041_1b20;
pub const SAFE_REGION_ON: u32 = 0x00a1_b9f4;
/// The GL functions the pillarbox clears call, through the import table.
pub const GL_ENABLE: u32 = 0x0098_6268;
pub const GL_CLEAR_COLOR: u32 = 0x0098_6298;
pub const GL_SCISSOR: u32 = 0x0098_62b0;
pub const GL_CLEAR: u32 = 0x0098_6274;
pub const GL_DISABLE: u32 = 0x0098_62a0;
pub const GL_SCISSOR_TEST: u32 = 0xc11;
pub const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
/// the game's static texts these functions pass: "", "800x600", "guisounds", "SoundResRef"
/// "KeyNameStrRef", " : ", "gui_mouse", "center", "default", "scene", "camera".
pub const S_EMPTY: u32 = 0x0098_6925;
pub const S_800X600: u32 = 0x0098_74d8;
pub const S_GUISOUNDS: u32 = 0x0098_7528;
pub const S_SOUND_RES_REF: u32 = 0x0098_751c;
pub const S_KEY_NAME_STRREF: u32 = 0x0098_78a4;
pub const S_KEY_SEPARATOR: u32 = 0x0098_78a0;
pub const S_GUI_MOUSE: u32 = 0x0098_7558;
pub const S_CENTER: u32 = 0x0098_7540;
pub const S_DEFAULT: u32 = 0x0098_7564;
pub const S_SCENE: u32 = 0x0098_7710;
pub const S_CAMERA: u32 = 0x0098_7708;
/// The statics' texts, for a world whose image range holds none (MemWorld writes them).
pub const STATIC_TEXTS: [(u32, &[u8]); 11] = [
    (S_EMPTY, b""),
    (S_800X600, b"800x600"),
    (S_GUISOUNDS, b"guisounds"),
    (S_SOUND_RES_REF, b"SoundResRef"),
    (S_KEY_NAME_STRREF, b"KeyNameStrRef"),
    (S_KEY_SEPARATOR, b" : "),
    (S_GUI_MOUSE, b"gui_mouse"),
    (S_CENTER, b"center"),
    (S_DEFAULT, b"default"),
    (S_SCENE, b"scene"),
    (S_CAMERA, b"camera"),
];
/// The resolution suffixes: the constructor appends the first.
pub const RESOLUTION_SUFFIXES: u32 = 0x00a1_b9f8;
/// The software cursors' model names, by cursor id.
pub const CURSOR_NAMES: u32 = 0x009f_4398;
/// CSWGuiDrawable's and CSWGuiScene's vtables.
pub const DRAWABLE_VTABLE: u32 = 0x0098_75d4;
pub const SCENE_VTABLE: u32 = 0x0098_771c;
/// The colour (-1, -1, -1) fills at start-up: the scene's viewport colour.
pub const NO_FILL: u32 = 0x00a1_ba3c;
pub const F_ARROW_PULSE: u32 = 0x0042_04f0;
pub const F_PULSE: u32 = 0x0041_4330;

pub mod scene {
    pub const EXTENT: u32 = 0x04;
    pub const SCENE: u32 = 0x14;
    pub const CAMERA: u32 = 0x18;
    pub const MODELS: u32 = 0x1c;
    pub const MODEL_COUNT: u32 = 0x20;
    pub const COLOR: u32 = 0x28;
    pub const SIZE: u32 = 0x34;
}

/// The manager's fields the constructor alone names: the cursor model's CResRef, the
/// resolution name and the bytes.
pub const CURSOR_RESREF: u32 = 0x28;
pub const RESOLUTION_NAME: u32 = 0x74;

/// The CExoString at `at`'s text, or None for an empty one (CExoString::operator== with "").
fn text_or_none(w: &mut dyn World, at: u32) -> Res<Option<Vec<u8>>> {
    let t = w.exo_get(at)?;
    Ok((!t.is_empty()).then_some(t))
}

/// The CClientExoApp.
fn app(w: &mut dyn World) -> Res<u32> {
    let m = w.r32(addr::APP_MANAGER)?;
    w.r32(m.wrapping_add(4))
}

/// An indirect call through the import table (the callee pops; the world restores the
/// stack whatever it pops).
fn import(w: &mut dyn World, slot: u32, args: &[u32]) -> Res<u32> {
    let f = w.r32(slot)?;
    w.call(f, Conv::Cdecl, 0, args)
}

// --- The manager -----------------------------------------------------------------------------------

/// CSWGuiManager::CSWGuiManager.
pub fn manager_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(CRESREF_CTOR, this + CURSOR_RESREF, &[])?;
    w.tcall(EXO_CTOR, this + RESOLUTION_NAME, &[])?;
    w.tcall(F_PTR_LIST_CTOR, this + manager::PANELS, &[0])?;
    w.tcall(F_PTR_LIST_CTOR, this + manager::MODAL, &[0])?;
    w.w16(this + manager::WIDTH, 0)?;
    w.w16(this + manager::HEIGHT, 0)?;
    w.w8(this + manager::FULL_SCREEN_COUNT, 0)?;
    w.w8(this + 0x71, 0)?;
    w.w32(this + manager::LAST_KEY_TIME, 0)?;
    w.w8(this + manager::LAST_DIRECTION, 0)?;
    w.w32(this + manager::SAFE_PANEL, 0)?;
    w.w32(this + manager::SAFE_LABEL, 0)?;
    w.w32(this + 0x7c, 0)?;
    w.tcall(EXO_ASSIGN_TEXT, this + RESOLUTION_NAME, &[S_800X600])?;
    let sum = w.scratch(8)?;
    w.tcall(EXO_PLUS, this + RESOLUTION_NAME, &[sum, RESOLUTION_SUFFIXES])?;
    w.tcall(EXO_ASSIGN, this + RESOLUTION_NAME, &[sum])?;
    w.tcall(EXO_DTOR, sum, &[])?;
    w.w32(this + manager::HOVER, 0)?;
    w.wbits(this + manager::FLAGS, 2, 0)?;
    w.w32(this + manager::CAPTURE, 0)?;
    w.w32(this + manager::CAPTURE_KIND, 0)?;
    w.wbits(this + manager::FLAGS, 1, 0)?;
    w.w32(this + manager::LAST_HOVER, 0)?;
    w.w32(this + manager::EDIT_FOCUS, 0)?;
    w.w32(this + manager::MOUSE_MODEL, 0)?;
    w.w32(this + manager::MOUSE_SCENE, 0)?;
    let copy = w.scratch(16)?;
    w.tcall(CRESREF_ASSIGN_TEXT, this + CURSOR_RESREF, &[copy, S_EMPTY])?;
    w.wbits(this + manager::FLAGS, 4, 0)?;
    w.w32(this + manager::CURSOR, 1)?;
    let block = w.ccall(addr::OPERATOR_NEW, &[TOOLTIP_PANEL_SIZE])?;
    let tooltip = if block != 0 { w.tcall(TOOLTIP_PANEL_CTOR, block, &[this])? } else { 0 };
    w.w32(this + manager::TOOLTIP_PANEL, tooltip)?;
    w.wf32(this + manager::TOOLTIP_TIMER, 0.0)?;
    w.wbits(this + manager::FLAGS, 8, 0)?;
    w.w32(this + manager::TOOLTIP_OWNER, 0)?;
    w.w32(this + manager::TOOLTIP_DISABLED, 0)?;
    w.w32(this + manager::TOOLTIP_CONTROL, 0)?;
    w.w32(this + manager::DRAGGED, 0)?;
    w.w32(this + manager::SOUNDS, 0)?;
    w.w8(this + manager::SOUND_COUNT, 0)?;
    w.w32(addr::MANAGER, this)?;
    w.w32(this + manager::LAST_EVENT, 0)?;
    let app = app(w)?;
    if w.tcall(GET_CLIENT_OPTIONS, app, &[])? != 0 {
        let app = self::app(w)?;
        let options = w.tcall(GET_CLIENT_OPTIONS, app, &[])?;
        // fld dword [options + 0xc]; fstp to a local; fld; fstp into : two x87 copies.
        let delay = x87_copy(x87_copy(w.r32(options + 0xc)?));
        w.w32(this + manager::TOOLTIP_DELAY, delay)?;
    }
    w.w32(this + manager::STORED_X, u32::MAX)?;
    w.w32(this + manager::STORED_Y, u32::MAX)?;
    Ok(this)
}

/// : the tooltip panel deleted and made again for
/// this manager.
pub fn new_tooltip_panel(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let old = w.r32(this + manager::TOOLTIP_PANEL)?;
    if old != 0 {
        w.vcall(old, 0x00, &[1])?;
    }
    let block = w.ccall(addr::OPERATOR_NEW, &[TOOLTIP_PANEL_SIZE])?;
    let tooltip = if block != 0 { w.tcall(TOOLTIP_PANEL_CTOR, block, &[this])? } else { 0 };
    w.w32(this + manager::TOOLTIP_PANEL, tooltip)?;
    Ok(0)
}

/// CSWGuiManager::LoadGuiSounds: guisounds.2da's rows, one CExoSoundSource each for a
/// row whose SoundResRef is there (priority group 0xb), in a table (a signed
/// byte) entries. A row without one leaves its entry as allocator left it. 0 when the table
/// can't be made or loaded.
pub fn load_gui_sounds(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let block = w.ccall(addr::OPERATOR_NEW, &[C2DA_SIZE])?;
    let table = if block != 0 {
        let name = w.scratch(16)?;
        w.tcall(CRESREF_FROM_TEXT, name, &[S_GUISOUNDS])?;
        let r: [u32; 4] = [w.r32(name)?, w.r32(name + 4)?, w.r32(name + 8)?, w.r32(name + 12)?];
        w.tcall(C2DA_CTOR, block, &[r[0], r[1], r[2], r[3], 0])?
    } else {
        0
    };
    if table == 0 {
        return Ok(0);
    }
    if w.tcall(C2DA_LOAD, table, &[])? == 0 {
        w.vcall(table, 0x00, &[1])?;
        return Ok(0);
    }
    if w.ri32(table + C2DA_ROWS)? > 0 {
        let entry = w.scratch(8)?;
        w.tcall(EXO_CTOR, entry, &[])?;
        let rows = w.r32(table + C2DA_ROWS)?;
        w.w8(this + manager::SOUND_COUNT, rows as u8)?;
        let count = i32::from(w.r8(this + manager::SOUND_COUNT)? as i8);
        // movsx; mul 4; seto: a negative count's product overflows and asks for 0xffffffff.
        let bytes = if count < 0 { u32::MAX } else { count as u32 * 4 };
        let sources = w.ccall(addr::OPERATOR_NEW, &[bytes])?;
        w.w32(this + manager::SOUNDS, sources)?;
        if w.r32(this + manager::SOUNDS)? != 0 {
            let mut i = 0i32;
            while i < i32::from(w.r8(this + manager::SOUND_COUNT)? as i8) {
                let column = w.scratch(8)?;
                w.tcall(EXO_FROM_TEXT, column, &[S_SOUND_RES_REF])?;
                let found = w.tcall(C2DA_GET_STRING, table, &[i as u32, column, entry])?;
                w.tcall(EXO_DTOR, column, &[])?;
                if found != 0 {
                    let block = w.ccall(addr::OPERATOR_NEW, &[8])?;
                    let source = if block != 0 {
                        let resref = w.scratch(16)?;
                        w.tcall(CRESREF_FROM_STRING, resref, &[entry])?;
                        w.tcall(SOUND_SOURCE_CTOR, block, &[resref])?
                    } else {
                        0
                    };
                    let at = w.r32(this + manager::SOUNDS)?.wrapping_add(4 * i as u32);
                    w.w32(at, source)?;
                    let at = w.r32(this + manager::SOUNDS)?.wrapping_add(4 * i as u32);
                    let source = w.r32(at)?;
                    if source != 0 {
                        w.tcall(SOUND_SET_PRIORITY_GROUP, source, &[GUI_SOUND_GROUP])?;
                    }
                }
                i += 1;
            }
        }
        w.tcall(EXO_DTOR, entry, &[])?;
    }
    w.vcall(table, 0x00, &[1])?;
    Ok(1)
}

/// 4/3 as the engine stores it.
const FOUR_THIRDS: f32 = 1.3333;

/// The pillarbox's width: fld 1.3333; fdiv ratio; fld1; fsubrp
/// fimul width; fdiv 2.0, truncated by _ftol2.
pub fn pillar_width(width: i32, ratio: f32) -> i32 {
    ftol(((1.0 - f64::from(FOUR_THIRDS) / f64::from(ratio)) * f64::from(width)) / 2.0)
}

/// The window's aspect as the draw loop rounds it (`fild width; fidiv height; fstp dword`).
pub fn aspect(width: i32, height: i32) -> f32 {
    (f64::from(width) / f64::from(height)) as f32
}

pub fn manager_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let dt = x87_copy(a(args, 0));
    let count = w.ri32(this + manager::PANELS + 4)?;
    w.ccall(addr::AUR_MAKE_CURRENT, &[])?;
    w.ccall(F_ARROW_PULSE, &[dt])?;
    w.ccall(F_PULSE, &[dt])?;
    let mode = w.ccall(AREA_DISPLAY_MODE, &[])?;
    let width = w.ri32(addr::SCREEN_WIDTH)?;
    let height = w.ri32(addr::SCREEN_HEIGHT)?;
    if mode != 0 {
        w.ccall(AUR_START_LAYER, &[])?;
        let app = app(w)?;
        let loading = w.tcall(LOAD_SCREEN_EXISTS, app, &[])?;
        let ratio = aspect(width, height);
        // fld ratio; fld 1.3333; fcompp; test ah, 5; jp: wider only when 1.3333 < ratio (ordered).
        let wider = FOUR_THIRDS < ratio;
        if loading == 0 && wider && mode == 2 {
            let bar = pillar_width(width, ratio) as u32;
            import(w, GL_ENABLE, &[GL_SCISSOR_TEST])?;
            import(w, GL_CLEAR_COLOR, &[0, 0, 0, 0])?;
            import(w, GL_SCISSOR, &[0, 0, bar, height as u32])?;
            import(w, GL_CLEAR, &[GL_COLOR_BUFFER_BIT])?;
            import(w, GL_SCISSOR, &[(width as u32).wrapping_sub(bar), 0, bar, height as u32])?;
            import(w, GL_CLEAR, &[GL_COLOR_BUFFER_BIT])?;
            import(w, GL_SCISSOR, &[0, 0, width as u32, height as u32])?;
            import(w, GL_DISABLE, &[GL_SCISSOR_TEST])?;
        }
        w.ccall(AUR_STOP_LAYER, &[])?;
    }
    let mut i = 0i32;
    while i < count {
        let p = w.elem(this + manager::PANELS, i)?;
        if p == 0 {
            w.tcall(addr::PTR_LIST_DEL_INDEX, this + manager::PANELS, &[i as u32])?;
            i -= 1;
        } else if (w.r32(p + crate::obj::panel::FLAGS)? >> 2) & 1 != 0 && w.tcall(F_MANAGER_MODAL_POS, this, &[p])? as i32 == -1 {
            w.vcall(p, 0x34, &[dt])?;
        }
        i += 1;
    }
    let count = w.ri32(this + manager::MODAL + 4)?;
    let mut i = 0i32;
    while i < count {
        let p = w.elem(this + manager::MODAL, i)?;
        if p == 0 {
            w.tcall(addr::PTR_LIST_DEL_INDEX, this + manager::MODAL, &[i as u32])?;
            i -= 1;
        } else if (w.r32(p + crate::obj::panel::FLAGS)? >> 2) & 1 != 0 {
            w.vcall(p, 0x34, &[dt])?;
        }
        i += 1;
    }
    if w.r32(this + manager::DRAGGED)? != 0 {
        w.ccall(AUR_START_LAYER, &[])?;
        let colour = w.scratch(12)?;
        for k in 0..3 {
            w.wf32(colour + 4 * k, -1.0)?;
        }
        let (gw, gh) = (i32::from(w.ri16(this + manager::WIDTH)?), i32::from(w.ri16(this + manager::HEIGHT)?));
        let open = w.ccall(AUR_OPEN_VIEWPORT, &[0, 0, gw as u32, gh as u32, colour, 0, 1f32.to_bits()])?;
        if open != 0 {
            let (x, y) = (w.r32(this + manager::MOUSE_X)?, w.r32(this + manager::MOUSE_Y)?);
            let dragged = w.r32(this + manager::DRAGGED)?;
            w.vcall(dragged, 0x94, &[x, y])?;
            w.ccall(AUR_CLOSE_VIEWPORT, &[])?;
        }
        w.ccall(AUR_STOP_LAYER, &[])?;
    }
    let app = app(w)?;
    if w.tcall(TOOLTIPS_HELD, app, &[])? == 0 {
        if (w.r32(this + manager::FLAGS)? >> 3) & 1 != 0 {
            let panel = w.r32(this + manager::TOOLTIP_PANEL)?;
            w.vcall(panel, 0x34, &[dt])?;
        }
        let timer = w.rf32(this + manager::TOOLTIP_TIMER)?;
        if f64::from(timer) >= 0.0 {
            let t = (f64::from(timer) + f64::from(f32::from_bits(a(args, 0)))) as f32;
            w.wf32(this + manager::TOOLTIP_TIMER, t)?;
            let (t, delay) = (w.rf32(this + manager::TOOLTIP_TIMER)?, w.rf32(this + manager::TOOLTIP_DELAY)?);
            // fld timer; fld delay; fcompp; test ah, 5; jp: on when delay < timer (ordered).
            if delay < t {
                let hover = w.r32(this + manager::HOVER)?;
                if hover != 0 && w.vcall(hover, 0x90, &[])? != 0 {
                    let hover = w.r32(this + manager::HOVER)?;
                    w.w32(this + manager::TOOLTIP_OWNER, hover)?;
                }
                w.wf32(this + manager::TOOLTIP_TIMER, -1.0)?;
            }
        }
    }
    let scene = w.r32(this + manager::MOUSE_SCENE)?;
    if scene != 0 {
        w.ccall(AUR_START_LAYER, &[])?;
        let scene = w.r32(this + manager::MOUSE_SCENE)?;
        w.vcall(scene, 0x0c, &[dt])?;
        w.ccall(AUR_STOP_LAYER, &[])?;
    }
    super::manager::sweep(w, this, false)?;
    if w.r32(SAFE_REGION_ON)? != 0 {
        w.tcall(DRAW_SAFE_REGION, this, &[dt])?;
    }
    Ok(0)
}

// --- Tooltips --------------------------------------------------------------------------------------

/// Whether the client option "Enable Tooltips" is on.
fn tooltips_enabled(w: &mut dyn World) -> Res<(u32, bool)> {
    let app = app(w)?;
    let options = w.tcall(GET_CLIENT_OPTIONS, app, &[])?;
    Ok((options, (w.r32(options + 0x1c)? >> 10) & 1 != 0))
}

/// CSWGuiManager::DisplayToolTip: unless tooltips are held off
/// with "Enable Tooltips" on: the tooltip flag set, the text handed to
/// the tooltip panel and the panel placed at the mouse.
pub fn manager_display_tooltip(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    if w.r32(this + manager::TOOLTIP_DISABLED)? == 0 {
        let (_, on) = tooltips_enabled(w)?;
        if on {
            w.wbits(this + manager::FLAGS, 8, 8)?;
            let panel = w.r32(this + manager::TOOLTIP_PANEL)?;
            w.tcall(TOOLTIP_SET_TEXT, panel, &[a(args, 0)])?;
            let panel = w.r32(this + manager::TOOLTIP_PANEL)?;
            w.tcall(TOOLTIP_POSITION, panel, &[])?;
        }
    }
    Ok(0)
}

/// CSWGuiManager::ChangeToolTipText: the panel's text, if it has one.
pub fn manager_change_tooltip_text(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let panel = w.r32(this + manager::TOOLTIP_PANEL)?;
    if panel != 0 {
        w.tcall(TOOLTIP_SET_TEXT, panel, &[a(args, 0)])?;
    }
    Ok(0)
}

/// The tooltip's text a control shows: its strref's text or else its
/// own text; with a key event that the input class has, " : " and the key's
/// name (KeyNameStrRef of the key's row) after it. None when the control has neither a strref
/// nor a text (its parent's tooltip answers then).
pub fn control_tooltip_text(w: &mut dyn World, c: u32) -> Res<Option<Vec<u8>>> {
    // The text is read only without a strref (`cmp, 0; jne` skips operator==).
    let strref = w.r32(c + control::TOOLTIP_STRREF)?;
    let mut text = if strref != 0 {
        w.tlk(strref)?
    } else {
        match text_or_none(w, c + control::TOOLTIP_TEXT)? {
            Some(t) => t,
            None => return Ok(None),
        }
    };
    let key = w.r32(c + control::TOOLTIP_KEY)?;
    if key != 0 {
        let app = app(w)?;
        let class = w.tcall(F_GET_INPUT_CLASS, app, &[])?;
        let input = w.r32(INPUT)?;
        let event = w.tcall(INPUT_GET_EVENT, input, &[key, class])?;
        if event != 0 {
            let column = w.scratch(8)?;
            w.exo_init(column, b"KeyNameStrRef")?;
            let row = w.r32(event + 0x1c)?.wrapping_sub(w.r32(KEY_ROW_BASE)?);
            let rules = w.r32(TWO_DAS)?;
            let holder = w.r32(rules.wrapping_add(0x130))?;
            let names = w.r32(holder.wrapping_add(0x70))?;
            let out = w.scratch(4)?;
            let found = w.tcall(C2DA_GET_INT, names, &[row, column, out])?;
            w.exo_drop(column)?;
            if found != 0 {
                let strref = w.r32(out)?;
                let name = w.tlk(strref)?;
                text.extend_from_slice(b" : ");
                text.extend_from_slice(&name);
            }
        }
    }
    Ok(Some(text))
}

/// CSWGuiControl::DisplayToolTip, every control class's slot : with neither a
/// strref nor a text, its parent control's (or 0 without one); else `control_tooltip_text` goes
/// to the GUI manager's DisplayToolTip (the global one), the control's bit 6 (its tooltip is up)
/// is set and the answer is 1.
pub fn control_display_tooltip(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let Some(text) = control_tooltip_text(w, this)? else {
        let parent = w.r32(this + control::PARENT_CONTROL)?;
        if parent == 0 {
            return Ok(0);
        }
        let parent = w.r32(this + control::PARENT_CONTROL)?;
        return w.vcall(parent, 0x90, &[]);
    };
    let s = w.scratch(8)?;
    w.exo_init(s, &text)?;
    let m = w.r32(addr::MANAGER)?;
    w.tcall(F_MANAGER_DISPLAY_TOOLTIP, m, &[s])?;
    w.wbits(this + control::FLAGS, control::TOOLTIP_SHOWN, control::TOOLTIP_SHOWN)?;
    w.exo_drop(s)?;
    Ok(1)
}

/// CSWGuiListBox::DisplayToolTip: the item under the mouse (HitCheckMouseLocal(0))
/// shows its tooltip; 0 without one.
pub fn listbox_display_tooltip(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let item = w.tcall(F_LISTBOX_HIT_LOCAL, this, &[0])?;
    if item == 0 {
        return Ok(0);
    }
    w.vcall(item, 0x90, &[])
}

// --- The software cursor ---------------------------------------------------------------------------

/// The cursor scene's camera (scale and place): x and y the GUI's half size in hundredths, z
/// 5.8 x width / 640 (`fild; fdiv 2.0; fmul 0.01f`, `fild; fmul 5.8f; fdiv 640.0`).
pub fn cursor_camera(width: i32, height: i32) -> [f32; 3] {
    let hundredth = f64::from(0.01f32);
    [
        (f64::from(width) / 2.0 * hundredth) as f32,
        (f64::from(height) / 2.0 * hundredth) as f32,
        (f64::from(width) * f64::from(5.8f32) / 640.0) as f32,
    ]
}

/// The cursor model's place for the mouse at (x, y) in a GUI `height` high: x and the height
/// less y, in hundredths (`fild; fmul 0.01f`; the subtraction a 32-bit one).
pub fn cursor_position(x: i32, y: i32, height: i32) -> [f32; 2] {
    let hundredth = f64::from(0.01f32);
    [(f64::from(x) * hundredth) as f32, (f64::from(height.wrapping_sub(y)) * hundredth) as f32]
}

/// The cursor model's two animation calls (dispatch table with the name, then AnimateExternal(1)
/// then with "" to stop it): ActivateSoftwareMouse's and SetSoftwareMouseCursor's.
fn cursor_animation(w: &mut dyn World, this: u32, name: u32) -> Res<()> {
    let model = w.r32(this + manager::MOUSE_MODEL)?;
    w.vcall(model, 0x18, &[name, 1f32.to_bits(), 0, 0f32.to_bits()])?;
    let model = w.r32(this + manager::MOUSE_MODEL)?;
    w.tcall(ANIMATE_EXTERNAL, model, &[1f32.to_bits()])?;
    let model = w.r32(this + manager::MOUSE_MODEL)?;
    w.vcall(model, 0x18, &[S_EMPTY, 0f32.to_bits(), 0x80, 0f32.to_bits()])?;
    Ok(())
}

pub fn activate_software_mouse(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    let block = w.ccall(addr::OPERATOR_NEW, &[scene::SIZE])?;
    let s = if block != 0 { w.tcall(F_SCENE_CTOR, block, &[])? } else { 0 };
    w.w32(this + manager::MOUSE_SCENE, s)?;
    if w.r32(this + manager::MOUSE_SCENE)? == 0 {
        return Ok(0);
    }
    let height = i32::from(w.ri16(this + manager::HEIGHT)?);
    let width = i32::from(w.ri16(this + manager::WIDTH)?);
    let extent = w.scratch(16)?;
    w.wext(extent, crate::rect::Extent::new(0, 0, width, height))?;
    let s = w.r32(this + manager::MOUSE_SCENE)?;
    w.vcall(s, 0x04, &[extent])?;
    let name = w.scratch(8)?;
    w.tcall(EXO_FROM_TEXT, name, &[S_GUI_MOUSE])?;
    let s = w.r32(this + manager::MOUSE_SCENE)?;
    let model = w.tcall(F_SCENE_ADD_NAMED, s, &[name, u32::MAX])?;
    w.w32(this + manager::MOUSE_MODEL, model)?;
    w.tcall(EXO_DTOR, name, &[])?;
    if w.r32(this + manager::MOUSE_MODEL)? == 0 {
        return Ok(0);
    }
    let resref = w.tcall(CRESREF_GET_STR, this + CURSOR_RESREF, &[])?;
    let model = w.r32(this + manager::MOUSE_MODEL)?;
    w.vcall(model, 0x34, &[S_EMPTY, resref])?;
    let s = w.r32(this + manager::MOUSE_SCENE)?;
    let camera = w.r32(s + scene::CAMERA)?;
    let (width, height) = (i32::from(w.ri16(this + manager::WIDTH)?), i32::from(w.ri16(this + manager::HEIGHT)?));
    let [x, y, z] = cursor_camera(width, height);
    let out = w.scratch(12)?;
    w.vcall(camera, 0x18, &[out, x.to_bits(), y.to_bits(), z.to_bits()])?;
    let height = i32::from(w.ri16(this + manager::HEIGHT)?);
    let [mx, my] = cursor_position(w.ri32(this + manager::MOUSE_X)?, w.ri32(this + manager::MOUSE_Y)?, height);
    let out = w.scratch(12)?;
    let model = w.r32(this + manager::MOUSE_MODEL)?;
    w.vcall(model, 0x5c, &[out, mx.to_bits(), my.to_bits(), 0])?;
    if (w.r32(this + manager::FLAGS)? >> 2) & 1 != 0 {
        cursor_animation(w, this, S_CENTER)?;
    }
    let model = w.r32(this + manager::MOUSE_MODEL)?;
    let one = 1f32.to_bits();
    w.vcall(model, 0xb8, &[one, one, one, 1])?;
    Ok(1)
}

/// : the cursor's scene deleted (its deleting destructor) and both pointers cleared.
pub fn free_software_mouse(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if w.r32(this + manager::MOUSE_SCENE)? != 0 {
        let s = w.r32(this + manager::MOUSE_SCENE)?;
        if s != 0 {
            w.vcall(s, 0x00, &[1])?;
        }
        w.w32(this + manager::MOUSE_SCENE, 0)?;
    }
    if w.r32(this + manager::MOUSE_MODEL)? != 0 {
        w.w32(this + manager::MOUSE_MODEL, 0)?;
    }
    Ok(0)
}

pub fn hide_software_mouse(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.tcall(F_FREE_SOFTWARE_MOUSE, this, &[])?;
    Ok(0)
}

/// CSWGuiManager::ShowSoftwareMouse: made again unless the model is there.
pub fn show_software_mouse(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    if w.r32(this + manager::MOUSE_MODEL)? == 0 {
        w.tcall(F_ACTIVATE_SOFTWARE_MOUSE, this, &[])?;
    }
    Ok(0)
}

/// The cursor table's index SetSoftwareMouseCursor reads for `cursor` (with `pressed`, the odd
/// neighbour: the id plus its signed remainder by 2).
pub fn cursor_index(cursor: u32, pressed: bool) -> u32 {
    if pressed { cursor.wrapping_add(((cursor as i32) % 2) as u32) } else { cursor }
}

pub fn set_software_mouse_cursor(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (cursor, center, pressed) = (a(args, 0), a(args, 1), a(args, 2));
    w.w32(this + manager::CURSOR, cursor)?;
    let index = cursor_index(cursor, pressed != 0);
    let name = w.r32(CURSOR_NAMES.wrapping_add(index.wrapping_mul(4)))?;
    let copy = w.scratch(16)?;
    w.tcall(CRESREF_ASSIGN_TEXT, this + CURSOR_RESREF, &[copy, name])?;
    if w.r32(this + manager::MOUSE_MODEL)? != 0 {
        let resref = w.tcall(CRESREF_GET_STR, this + CURSOR_RESREF, &[])?;
        let model = w.r32(this + manager::MOUSE_MODEL)?;
        w.vcall(model, 0x34, &[S_EMPTY, resref])?;
        if center != (w.r32(this + manager::FLAGS)? >> 2) & 1 {
            cursor_animation(w, this, if center != 0 { S_CENTER } else { S_DEFAULT })?;
        }
    }
    let flags = w.r32(this + manager::FLAGS)?;
    w.w32(this + manager::FLAGS, (flags & !4) | ((center & 1) << 2))?;
    Ok(0)
}

// --- CSWGuiScene -----------------------------------------------------------------------------------

pub fn scene_ctor(w: &mut dyn World, this: u32, _: &[u32]) -> Res<u32> {
    w.w32(this, DRAWABLE_VTABLE)?;
    w.w32(this + 0x10, 0)?;
    w.w32(this + 0x0c, 0)?;
    w.w32(this + 0x08, 0)?;
    w.w32(this + 0x04, 0)?;
    w.w32(this, SCENE_VTABLE)?;
    w.tcall(F_PTR_LIST_CTOR, this + scene::MODELS, &[0])?;
    for k in 0..3 {
        w.wf32(this + scene::COLOR + 4 * k, 0.0)?;
    }
    let s = w.ccall(CREATE_SCENE, &[S_SCENE])?;
    w.w32(this + scene::SCENE, s)?;
    let c = w.ccall(CREATE_CAMERA, &[S_CAMERA])?;
    w.w32(this + scene::CAMERA, c)?;
    if w.r32(this + scene::SCENE)? != 0 && w.r32(this + scene::CAMERA)? != 0 {
        let s = w.r32(this + scene::SCENE)?;
        w.vcall(s, 0x20, &[10, 10, 5, 1, 10f32.to_bits()])?;
        let s = w.r32(this + scene::SCENE)?;
        w.vcall(s, 0x8c, &[])?;
        let s = w.r32(this + scene::SCENE)?;
        w.vcall(s, 0x04, &[0])?;
        let c = w.r32(this + scene::CAMERA)?;
        w.vcall(c, 0x40, &[0.1f32.to_bits(), 10000f32.to_bits()])?;
        let (s, c) = (w.r32(this + scene::SCENE)?, w.r32(this + scene::CAMERA)?);
        w.vcall(c, 0x14, &[s])?;
        for k in 0..3 {
            let v = w.r32(NO_FILL + 4 * k)?;
            w.w32(this + scene::COLOR + 4 * k, v)?;
        }
    }
    Ok(this)
}

/// CSWGuiScene::AddModel: NewCAurObject(name, "", 0, 0) added
/// (and put in the scene); the object, or 0 when it isn't.
pub fn scene_add_named(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (name, index) = (a(args, 0), a(args, 1));
    let text = w.tcall(EXO_CSTR, name, &[])?;
    let object = w.ccall(NEW_AUR_OBJECT, &[text, S_EMPTY, 0, 0])?;
    let added = w.tcall(F_SCENE_ADD_MODEL, this, &[object, index, 1])?;
    Ok(if added != 0 { object } else { 0 })
}

/// CSWGuiScene::AddModel: onto the list (inserted at `index`
/// when it's inside it, else at the end) and, with `attach`, into the renderer's scene (the
/// object's dispatch table ); 0 for no object.
pub fn scene_add_model(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (object, index, attach) = (a(args, 0), a(args, 1) as i32, a(args, 2));
    if object == 0 {
        return Ok(0);
    }
    if index < 0 || index >= w.ri32(this + scene::MODEL_COUNT)? {
        w.tcall(addr::PTR_LIST_ADD, this + scene::MODELS, &[object])?;
    } else {
        w.tcall(F_LIST_INSERT, this + scene::MODELS, &[object, index as u32])?;
    }
    if attach != 0 {
        let s = w.r32(this + scene::SCENE)?;
        w.vcall(object, 0x4c, &[s])?;
    }
    Ok(1)
}

/// CSWGuiScene::RemoveModel: off the list, deleted (its deleting
/// destructor) when asked; 0 for an index outside the list.
pub fn scene_remove_model(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let (index, delete) = (a(args, 0) as i32, a(args, 1));
    if index < 0 || index >= w.ri32(this + scene::MODEL_COUNT)? {
        return Ok(0);
    }
    let model = w.elem(this + scene::MODELS, index)?;
    w.tcall(addr::PTR_LIST_DEL_INDEX, this + scene::MODELS, &[index as u32])?;
    if delete != 0 && model != 0 {
        w.vcall(model, 0x00, &[1])?;
    }
    Ok(1)
}

/// CSWGuiScene::GetModel: the model, 0 outside the list.
pub fn scene_get_model(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let index = a(args, 0) as i32;
    if index < 0 || index >= w.ri32(this + scene::MODEL_COUNT)? {
        return Ok(0);
    }
    w.elem(this + scene::MODELS, index)
}

/// CSWGuiScene::Draw: the renderer's scene stepped, then in a
/// viewport of the drawable's extent the camera renders (+8).
pub fn scene_draw(w: &mut dyn World, this: u32, args: &[u32]) -> Res<u32> {
    let s = w.r32(this + scene::SCENE)?;
    w.vcall(s, 0x1c, &[x87_copy(a(args, 0))])?;
    let e = [w.r32(this + 4)?, w.r32(this + 8)?, w.r32(this + 0xc)?, w.r32(this + 0x10)?];
    let open = w.ccall(AUR_OPEN_VIEWPORT, &[e[0], e[1], e[2], e[3], this + scene::COLOR, 1, 1f32.to_bits()])?;
    if open != 0 {
        let c = w.r32(this + scene::CAMERA)?;
        w.vcall(c, 0x08, &[])?;
        w.ccall(AUR_CLOSE_VIEWPORT, &[])?;
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pillarbox_is_the_share_beyond_four_thirds_halved() {
        let r = aspect(2560, 1080);
        assert_eq!(r.to_bits(), ((2560f64 / 1080f64) as f32).to_bits());
        let expected = ((1.0 - f64::from(1.3333f32) / f64::from(r)) * 2560.0 / 2.0).trunc() as i32;
        assert_eq!(pillar_width(2560, r), expected);
        assert_eq!(pillar_width(2560, r), 560);
        // 4:3 itself and narrower: the draw loop asks only for wider (1.3333 < ratio).
        assert!(FOUR_THIRDS < aspect(1024, 768));
        assert!(!(FOUR_THIRDS < aspect(800, 800)));
    }

    /// ActivateSoftwareMouse's camera for 1280 x 720: (6.4, 3.6) times 0.01f's widening, z
    /// 1280 x 5.8f / 640, each rounded to f32 once (fstp dword).
    #[test]
    fn the_cursor_camera_and_place_round_as_the_x87_code() {
        let [x, y, z] = cursor_camera(1280, 720);
        assert_eq!(x.to_bits(), ((640.0 * 0.009999999776482582f64) as f32).to_bits());
        assert_eq!(y.to_bits(), ((360.0 * 0.009999999776482582f64) as f32).to_bits());
        assert_eq!(z.to_bits(), ((1280.0 * 5.800000190734863f64 / 640.0) as f32).to_bits());
        let [mx, my] = cursor_position(100, 20, 720);
        assert_eq!(mx.to_bits(), ((100.0 * 0.009999999776482582f64) as f32).to_bits());
        assert_eq!(my.to_bits(), ((700.0 * 0.009999999776482582f64) as f32).to_bits());
        // A mouse below the GUI: the 32-bit subtraction goes negative.
        assert!(cursor_position(0, 1000, 720)[1] < 0.0);
    }

    /// SetSoftwareMouseCursor's index with the pressed flag: the id plus
    /// its signed remainder by two, so an odd id moves to the next even one and a negative odd
    /// one to the one below.
    #[test]
    fn a_pressed_cursor_takes_its_neighbour() {
        assert_eq!(cursor_index(3, false), 3);
        assert_eq!(cursor_index(3, true), 4);
        assert_eq!(cursor_index(4, true), 4);
        assert_eq!(cursor_index((-3i32) as u32, true), (-4i32) as u32);
        assert_eq!(cursor_index((-4i32) as u32, true), (-4i32) as u32);
        assert_eq!(cursor_index(i32::MIN as u32, true), i32::MIN as u32);
    }

    /// `fld dword; fstp dword` quiets a signalling NaN and leaves every other value alone.
    #[test]
    fn an_x87_copy_quiets_a_signalling_nan() {
        assert_eq!(x87_copy(0x7f80_0001), 0x7fc0_0001);
        assert_eq!(x87_copy(0xff80_0001), 0xffc0_0001);
        assert_eq!(x87_copy(0x7fc0_0000), 0x7fc0_0000);
        assert_eq!(x87_copy(0x7f80_0000), 0x7f80_0000);
        assert_eq!(x87_copy(1.5f32.to_bits()), 1.5f32.to_bits());
    }
}
