use tsl_gui::fpu;
use tsl_gui::world::{Mem, Res, World};

pub use crate::hud_update::{APP_MANAGER, F_GET_PARTY_TABLE, F_GET_PLAYER_CHARACTER, F_GET_SERVER_CREATURE, F_GET_SW_PARTY};

/// The target menu's place in the HUD.
pub const MENU: u32 = 0xcc;
/// A list of the menu: the data pointer (+0), the count (+4), 0x3c-byte entries.
pub const LIST_STRIDE: u32 = 0xc;
pub const ENTRY: u32 = 0x3c;
/// An entry's id (+8), the name's CExoString (+0), the flags word, the count and
/// the flag byte.
pub const ENTRY_ID: u32 = 8;
/// A slot (four buttons, 0x750 bytes): + i * 0x750 in the menu, + i * 0x750 in the HUD.
pub const SLOT: u32 = 0x750;
pub const SLOTS: u32 = 0x54;

/// The menu's own fields.
pub const PARENT: u32 = 0x1644;
pub const VIEWPORT: u32 = 0x1648;
pub const NAME: u32 = 0x1668;
pub const NAME_BG: u32 = 0x17b0;
pub const HEALTH_BG: u32 = 0x18f8;
pub const HEALTH: u32 = 0x1a40;
pub const NAME_PARAMS: u32 = 0x1740;
pub const NAME_TEXT: u32 = 0x1758;
/// The remembered entry ids: + kind * 0xc + list * 4 (-1 none).
pub const REMEMBERED: u32 = 0x24;
pub const HOLD: u32 = 0x1ba0;
pub const NAME_GAP: u32 = 0x1ba8;
pub const SLOT_GAP: u32 = 0x1ba9;
pub const KIND: u32 = 0x1baa;
pub const FLAGS: u32 = 0x1bac;

// --- The functions called --------------------------------------------------------------------------------

pub const F_SLOT_DRAW: u32 = 0x0074_14d0;
pub const F_SLOT_HIT: u32 = 0x0074_1590;
pub const F_MENU_HIT: u32 = 0x0074_33b0;
pub const F_MENU_DRAW: u32 = 0x0074_3280;
pub const F_WHICH_PART: u32 = 0x0074_49f0;
pub const F_SCROLL_NEXT: u32 = 0x0074_4260;
pub const F_SCROLL_PREVIOUS: u32 = 0x0074_4410;
pub const F_RESET_FONTS: u32 = 0x0074_4ac0;
pub const F_HUD_RESET_FONTS: u32 = 0x0075_3010;
pub const F_NEW_TARGET: u32 = 0x0074_cfb0;
pub const F_PARTY_FIRST: u32 = 0x0075_0e60;
pub const F_SLOT_LEAVE: u32 = 0x0075_1b00;
pub const F_SET_NAME_LABEL: u32 = 0x0074_2750;
pub const F_TARGET_LISTS: u32 = 0x0074_3540;
pub const F_ACTION_NAME: u32 = 0x0074_cc90;
pub const F_POPULATE_MENUS: u32 = 0x0074_cfe0;
pub const F_PARTY_ITEM_PULSES: u32 = 0x0074_fa50;
pub const F_MAP_HIDER: u32 = 0x0075_1230;

/// CSWGuiPanel::virtual method: the panel's ResetFont.
pub const F_PANEL_RESET_FONTS: u32 = 0x0040_ffb0;
pub const F_PLAY_GUI_SOUND: u32 = 0x0041_22a0;
pub const F_GET_SW_GUI_MANAGER: u32 = 0x0073_fea0;
pub const F_START_LAYER: u32 = 0x0047_92c0;
pub const F_OPEN_VIEWPORT: u32 = 0x0047_9460;
pub const F_CLOSE_VIEWPORT: u32 = 0x0047_99c0;
pub const F_STOP_LAYER: u32 = 0x0047_93f0;
/// The viewport's colour.
pub const VIEWPORT_COLOUR: u32 = 0x00a1_ba3c;
pub const F_ENTRY_RESET: u32 = 0x007e_cfa0;
pub const F_FILL_TARGET_LIST: u32 = 0x0077_e370;
pub const F_FILL_ACTION_LIST: u32 = 0x0077_e650;
pub const F_TARGET_KIND: u32 = 0x0077_df90;
pub const F_SLOT_STATE: u32 = 0x0074_1660;
pub const F_SLOT_ENTRY: u32 = 0x0074_18a0;
pub const F_TARGET_NAME: u32 = 0x0074_2a00;
pub const F_TARGET_ENTRIES: u32 = 0x0074_3850;
pub const F_MOVE: u32 = 0x0074_ebc0;
pub const F_GET_TARGET: u32 = 0x0073_f4d0;
/// on the HUD (the party member changed).
pub const F_PARTY_CHANGED: u32 = 0x0074_da40;
pub const F_PAD_SLOT: u32 = 0x0074_69a0;
pub const F_PAD_FOCUS: u32 = 0x0074_6950;
/// The pad focus.
pub const PAD_FOCUS: u32 = 0x00a1_0340;
pub const F_PARSE_STR: u32 = 0x0071_ebd0;
pub const F_GET_OBJECT_GENDER: u32 = 0x007f_eec0;
pub const TLK_TABLE: u32 = 0x00a1_b4b4;
pub const F_EXO_COPY: u32 = 0x0073_35f0;
pub const F_EXO_FIND: u32 = 0x0073_4190;
pub const F_EXO_EMPTY: u32 = 0x0073_3540;
pub const F_EXO_DROP: u32 = 0x0073_3780;
pub const F_EXO_ASSIGN: u32 = 0x0073_37c0;
pub const F_EXO_CSTR: u32 = 0x0073_4010;
pub const F_FORMAT: u32 = 0x0073_4270;
pub const FORMAT_NAME_COUNT: u32 = 0x0099_d78c;
pub const F_SET_TEXT: u32 = 0x0041_6e30;
pub const F_GET_GUI_STRING: u32 = 0x0074_08f0;
pub const F_ACTION_TEXT: u32 = 0x0074_cf00;
pub const F_SET_PULSING_ALPHA: u32 = 0x0041_49f0;
pub const F_GET_PARTY_ITEMS: u32 = 0x005f_7a30;
pub const F_CLIENT_JOURNAL: u32 = 0x0073_f070;
pub const F_JOURNAL_CHANGED: u32 = 0x0084_c040;
pub const F_GET_MODULE: u32 = 0x0051_bd90;
pub const F_GET_MAP_DATA: u32 = 0x005f_7010;
pub const F_FLUSH: u32 = 0x0047_ea60;
/// is `fpu::ftol`.
const ONE: u32 = 0x3f80_0000;
const MINUS_ONE: u32 = 0xbf80_0000;

/// The HUD's members these functions read.
pub const HUD_TARGET_ID: u32 = 0x68;
pub const HUD_PARTY_MEMBER: u32 = 0x6c;
pub const HUD_BAR_TIMER: u32 = 0x70;
pub const HUD_BAR_MESSAGE: u32 = 0x74;
pub const HUD_ACTION_LISTS: u32 = 0x78;
pub const HUD_REMEMBERED: u32 = 0x1c7c;
pub const HUD_SELECTED: u32 = 0x1c98;
pub const HUD_ACTIONS: u32 = 0x733c;
pub const HUD_RETICLE_PULSE: u32 = 0x595c;
pub const HUD_BAR_ALPHA: u32 = 0xa784;
pub const HUD_ITEM_BORDER: u32 = 0xbca0;
pub const HUD_JOURNAL_BORDER: u32 = 0xc3e0;
pub const HUD_LEAVE_PENDING: u32 = 0x15414;

fn wrap(base: u32, i: i32, stride: u32) -> u32 {
    base.wrapping_add((i as u32).wrapping_mul(stride))
}

/// The client app (g_pAppManager + 4).
fn client_app(w: &mut dyn World) -> Res<u32> {
    let a = w.r32(APP_MANAGER)?;
    w.r32(a + 4)
}

/// The server app (g_pAppManager + 8).
fn server_app(w: &mut dyn World) -> Res<u32> {
    let a = w.r32(APP_MANAGER)?;
    w.r32(a + 8)
}

/// A float argument as the engine passes it on.
fn float_arg(bits: u32) -> u32 {
    fpu::x87_copy(bits)
}

pub fn slot_draw(w: &mut dyn World, slot: u32, alpha: u32) -> Res<()> {
    let alpha = float_arg(alpha);
    for off in [0u32, 0x3a0, 0x570, 0x1d0] {
        if (w.r32(slot + off + 0x48)? >> 1) & 1 != 0 {
            w.vcall(slot + off, 0x38, &[alpha])?;
        }
    }
    Ok(())
}

pub fn slot_hit(w: &mut dyn World, slot: u32, x: u32, y: u32) -> Res<u32> {
    for off in [0x3a0u32, 0x570, 0x1d0, 0] {
        if w.vcall(slot + off, 0x44, &[x, y])? != 0 {
            return Ok(slot + off);
        }
    }
    Ok(0)
}

pub fn menu_hit(w: &mut dyn World, menu: u32, x: u32, y: u32) -> Res<u32> {
    let mut hit = 0u32;
    if w.r32(menu + FLAGS)? & 1 != 0 {
        let x = x.wrapping_sub(w.r32(menu + VIEWPORT)?);
        let y = y.wrapping_sub(w.r32(menu + VIEWPORT + 4)?);
        if w.vcall(menu + NAME, 0x44, &[x, y])? != 0 {
            hit = menu + NAME;
        } else if w.vcall(menu + HEALTH, 0x44, &[x, y])? != 0 {
            hit = menu + HEALTH;
        } else {
            let mut any = false;
            let mut i = 0;
            while i < 3 && !any {
                if w.r32(menu + 4 + i * LIST_STRIDE)? != 0 {
                    any = true;
                }
                i += 1;
            }
            if any {
                let mut i = 0;
                while i < 3 && hit == 0 {
                    hit = w.tcall(F_SLOT_HIT, menu + SLOTS + i * SLOT, &[x, y])?;
                    i += 1;
                }
            }
        }
    }
    if (w.r32(menu + FLAGS)? >> 1) & 1 != 0 && hit == 0 {
        // The float constant at (0.5).
        w.wf32(menu + HOLD, 0.5)?;
    }
    let flags = w.r32(menu + FLAGS)?;
    w.w32(menu + FLAGS, (flags & !2) | (((hit != 0) as u32) << 1))?;
    Ok(hit)
}

pub fn menu_draw(w: &mut dyn World, menu: u32, alpha: u32) -> Res<()> {
    if w.r32(menu + FLAGS)? & 1 == 0 {
        return Ok(());
    }
    let alpha = float_arg(alpha);
    w.ccall(F_START_LAYER, &[])?;
    let (x, y) = (w.r32(menu + VIEWPORT)?, w.r32(menu + VIEWPORT + 4)?);
    let (vw, vh) = (w.r32(menu + VIEWPORT + 8)?, w.r32(menu + VIEWPORT + 12)?);
    if w.ccall(F_OPEN_VIEWPORT, &[x, y, vw, vh, VIEWPORT_COLOUR, 0, ONE])? != 0 {
        for off in [HEALTH_BG, NAME_BG, NAME, HEALTH] {
            w.vcall(menu + off, 0x38, &[alpha])?;
        }
        for i in 0..3 {
            w.tcall(F_SLOT_DRAW, menu + SLOTS + i * SLOT, &[alpha])?;
        }
        w.ccall(F_CLOSE_VIEWPORT, &[])?;
    }
    w.ccall(F_STOP_LAYER, &[])?;
    Ok(())
}

pub fn which_part(menu: u32, control: u32) -> u32 {
    if [NAME, HEALTH, NAME_BG, HEALTH_BG].iter().any(|&o| control == menu.wrapping_add(o)) {
        return 1;
    }
    for i in 0..3u32 {
        let base = menu.wrapping_add(i * SLOT);
        if [0x3f4u32, 0x5c4, 0x224, 0x54].iter().any(|&o| control == base.wrapping_add(o)) {
            return 2;
        }
    }
    0
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Next,
    Previous,
}

/// The remembered id's address of list `i`: + (the kind byte, signed) * 0xc + i * 4.
fn remembered(w: &mut dyn World, menu: u32, i: i32) -> Res<u32> {
    let kind = w.r8(menu + KIND)? as i8 as i32;
    Ok(wrap(wrap(menu + REMEMBERED, kind, 12), i, 4))
}

pub fn scroll_next(w: &mut dyn World, menu: u32, i: u32) -> Res<()> {
    scroll(w, menu, i, Way::Next)
}

/// : the same to the previous (the last before the first, or the last when none is remembered).
pub fn scroll_previous(w: &mut dyn World, menu: u32, i: u32) -> Res<()> {
    scroll(w, menu, i, Way::Previous)
}

fn scroll(w: &mut dyn World, menu: u32, i: u32, way: Way) -> Res<()> {
    let i = i as i32;
    if !(0..3).contains(&i) {
        return Ok(());
    }
    let count_at = wrap(menu + 4, i, LIST_STRIDE);
    let list_at = wrap(menu, i, LIST_STRIDE);
    if w.r32(count_at)? == 0 {
        return Ok(());
    }
    let app = client_app(w)?;
    let party = w.tcall(F_GET_SW_PARTY, app, &[])?;
    w.tcall(F_GET_PLAYER_CHARACTER, party, &[])?;
    let mut cursor = 0u32;
    let at = remembered(w, menu, i)?;
    if w.r32(at)? != u32::MAX {
        let mut j = 0i32;
        loop {
            let count = w.ri32(count_at)?;
            if j >= count {
                break;
            }
            let data = w.r32(list_at)?;
            let id = w.r32(wrap(data, j, ENTRY) + ENTRY_ID)?;
            let at = remembered(w, menu, i)?;
            if id == w.r32(at)? {
                let count = w.ri32(count_at)?;
                let data = w.r32(list_at)?;
                cursor = match way {
                    Way::Next if j + 1 < count => wrap(data, j + 1, ENTRY),
                    Way::Next => data,
                    Way::Previous if j > 0 => wrap(data, j - 1, ENTRY),
                    Way::Previous => wrap(data, count.wrapping_sub(1), ENTRY),
                };
                break;
            }
            j += 1;
        }
    }
    if w.ri32(count_at)? > 1 {
        if cursor == 0 {
            let data = w.r32(list_at)?;
            cursor = match way {
                Way::Next => data.wrapping_add(ENTRY),
                Way::Previous => {
                    let count = w.ri32(count_at)?;
                    wrap(data, count.wrapping_sub(1), ENTRY)
                }
            };
        }
        let id = w.r32(cursor + ENTRY_ID)?;
        let at = remembered(w, menu, i)?;
        w.w32(at, id)?;
        let app = client_app(w)?;
        let manager = w.tcall(F_GET_SW_GUI_MANAGER, app, &[])?;
        w.tcall(F_PLAY_GUI_SOUND, manager, &[7])?;
    }
    Ok(())
}

pub fn reset_fonts(w: &mut dyn World, menu: u32) -> Res<()> {
    for off in [NAME, NAME_BG, HEALTH_BG] {
        w.vcall(menu + off, 0x8c, &[])?;
    }
    Ok(())
}

pub fn hud_reset_fonts(w: &mut dyn World, hud: u32) -> Res<()> {
    w.tcall(F_PANEL_RESET_FONTS, hud, &[])?;
    w.tcall(F_RESET_FONTS, hud + MENU, &[])?;
    Ok(())
}

pub fn new_target(w: &mut dyn World, hud: u32, id: u32) -> Res<()> {
    if w.r32(hud + HUD_TARGET_ID)? != id {
        w.w32(hud + HUD_TARGET_ID, id)?;
        // The float constant at (-1.0).
        w.w32(hud + HUD_RETICLE_PULSE, MINUS_ONE)?;
    }
    Ok(())
}

/// : the party's first dword (GetSWParty, then its +0).
pub fn party_first(w: &mut dyn World) -> Res<u32> {
    let app = client_app(w)?;
    let party = w.tcall(F_GET_SW_PARTY, app, &[])?;
    w.r32(party)
}

pub fn slot_leave(w: &mut dyn World, hud: u32, control: u32) -> Res<()> {
    if w.r32(control + 0x50)? == 0 || w.r32(hud + HUD_LEAVE_PENDING)? == 0 {
        return Ok(());
    }
    let n = w.ri32(control + 0x5c)?;
    let mut entry = 0u32;
    let remembered = wrap(hud + HUD_REMEMBERED, n, 4);
    if w.r32(remembered)? != u32::MAX {
        let mut j = 0i32;
        loop {
            let count = w.ri32(wrap(hud + 0x7c, n, LIST_STRIDE))?;
            if j >= count {
                break;
            }
            let data = w.r32(wrap(hud + HUD_ACTION_LISTS, n, LIST_STRIDE))?;
            let id = w.r32(wrap(data, j, ENTRY) + ENTRY_ID)?;
            if id == w.r32(remembered)? {
                let data = w.r32(wrap(hud + HUD_ACTION_LISTS, n, LIST_STRIDE))?;
                entry = wrap(data, j, ENTRY);
                break;
            }
            j += 1;
        }
    }
    if entry != 0 && w.r8(entry + 0x38)? != 0 {
        w.tcall(F_PARTY_CHANGED, hud, &[])?;
    }
    w.w32(hud + HUD_LEAVE_PENDING, 0)
}

pub fn set_name_label(w: &mut dyn World, menu: u32, text: u32) -> Res<()> {
    let local = w.scratch(8)?;
    w.tcall(F_EXO_COPY, local, &[text])?;
    let lt = w.tcall(F_EXO_FIND, local, &[0x3c, 0])?;
    let brace = w.tcall(F_EXO_FIND, local, &[0x7b, 0])?;
    if lt != u32::MAX || brace != u32::MAX {
        let app = client_app(w)?;
        let party = w.tcall(F_GET_SW_PARTY, app, &[])?;
        let player = w.tcall(F_GET_PLAYER_CHARACTER, party, &[])?;
        let tlk = w.r32(TLK_TABLE)?;
        w.w32(tlk + 0x58, player)?;
        let gender = w.tcall(F_GET_OBJECT_GENDER, tlk, &[])?;
        w.w8(tlk + 0x3c, gender as u8)?;
        let bits = w.r32(tlk + 0x5c)?;
        w.w32(tlk + 0x5c, (bits & !1) | 1)?;
        w.tcall(F_PARSE_STR, tlk, &[local])?;
    }
    w.tcall(F_SET_TEXT, menu + NAME_TEXT, &[local])?;
    let e = w.scratch(16)?;
    for k in 0..4 {
        let v = w.r32(menu + 0x166c + 4 * k)?;
        w.w32(e + 4 * k, v)?;
    }
    let height = w.vcall(menu + NAME_PARAMS, 8, &[])?;
    w.w32(e + 12, height)?;
    w.vcall(menu + NAME, 4, &[e])?;
    w.vcall(menu + NAME_BG, 4, &[e])?;
    let below = w.r32(e + 4)?.wrapping_add(w.r32(e + 12)?);
    for k in 0..4 {
        let v = w.r32(menu + 0x1a44 + 4 * k)?;
        w.w32(e + 4 * k, v)?;
    }
    let gap = w.r8(menu + NAME_GAP)? as u32;
    w.w32(e + 4, gap.wrapping_add(below))?;
    w.vcall(menu + HEALTH, 4, &[e])?;
    w.vcall(menu + HEALTH_BG, 4, &[e])?;
    let slot_gap = w.r8(menu + SLOT_GAP)? as u32;
    let dy = slot_gap.wrapping_add(below).wrapping_sub(w.r32(menu + 0x5c)?);
    for i in 0..3 {
        for off in [0x224u32, 0x54, 0x3f4, 0x5c4] {
            let parent = w.r32(menu + PARENT)?;
            w.tcall(F_MOVE, parent, &[menu + off + i * SLOT, dy])?;
        }
    }
    w.tcall(F_EXO_DROP, local, &[])?;
    Ok(())
}

/// What a list's entry does to its slot:, then (name
/// entry, lit, 0) with lit set by the entry's flag bit 0 when the leader is able (`blocked` 0).
fn show_entry(w: &mut dyn World, slot: u32, list_at: u32, count_at: u32, j: i32, blocked: u32) -> Res<()> {
    let count = w.ri32(count_at)?;
    w.tcall(F_SLOT_STATE, slot, &[0, (count > 1) as u32])?;
    let data = w.r32(list_at)?;
    let flags = w.r32(wrap(data, j, ENTRY) + 0x30)?;
    let lit = (flags & 1 != 0 && blocked == 0) as u32;
    let data = w.r32(list_at)?;
    let entry = wrap(data, j, ENTRY);
    let data = w.r32(list_at)?;
    let name = wrap(data, j, ENTRY) + 0x20;
    w.tcall(F_SLOT_ENTRY, slot, &[name, entry, lit, 0])?;
    Ok(())
}

/// The slot's entry for list `i` of `lists`: the entry whose id is the
/// remembered one at `remembered`, else the first, else the slot hidden with.
fn show_slot(w: &mut dyn World, slot: u32, list_at: u32, count_at: u32, remembered: &mut dyn FnMut(&mut dyn World) -> Res<u32>, blocked: u32) -> Res<()> {
    let mut j = 0i32;
    loop {
        let count = w.ri32(count_at)?;
        if j >= count {
            break;
        }
        let data = w.r32(list_at)?;
        let id = w.r32(wrap(data, j, ENTRY) + ENTRY_ID)?;
        let want = remembered(w)?;
        if id == w.r32(want)? {
            return show_entry(w, slot, list_at, count_at, j, blocked);
        }
        j += 1;
    }
    let count = w.ri32(count_at)?;
    if count > 0 {
        let count = w.ri32(count_at)?;
        w.tcall(F_SLOT_STATE, slot, &[0, (count > 1) as u32])?;
        let data = w.r32(list_at)?;
        let flags = w.r32(data + 0x30)?;
        let lit = (flags & 1 != 0 && blocked == 0) as u32;
        let data = w.r32(list_at)?;
        let name = data.wrapping_add(0x20);
        let data = w.r32(list_at)?;
        w.tcall(F_SLOT_ENTRY, slot, &[name, data, lit, 0])?;
    } else {
        w.tcall(F_SLOT_STATE, slot, &[1, 0])?;
    }
    Ok(())
}

/// Empties list `list_at` / `count_at`: on each entry (the count read again each time), the count 0.
fn clear_list(w: &mut dyn World, list_at: u32, count_at: u32) -> Res<()> {
    let mut j = 0i32;
    loop {
        let count = w.ri32(count_at)?;
        if j >= count {
            break;
        }
        let data = w.r32(list_at)?;
        w.tcall(F_ENTRY_RESET, wrap(data, j, ENTRY), &[])?;
        j += 1;
    }
    w.w32(count_at, 0)
}

pub fn target_lists(w: &mut dyn World, menu: u32, player: u32, blocked: u32, target: u32) -> Res<()> {
    let kind = w.tcall(F_TARGET_KIND, player, &[target])?;
    w.w8(menu + KIND, kind as u8)?;
    for i in 0..3u32 {
        clear_list(w, menu + i * LIST_STRIDE, menu + 4 + i * LIST_STRIDE)?;
        w.tcall(F_FILL_TARGET_LIST, player, &[target, i, menu + i * LIST_STRIDE])?;
    }
    for i in 0..3u32 {
        let slot = menu + SLOTS + i * SLOT;
        let mut want = |w: &mut dyn World| remembered(w, menu, i as i32);
        show_slot(w, slot, menu + i * LIST_STRIDE, menu + 4 + i * LIST_STRIDE, &mut want, blocked)?;
    }
    w.tcall(F_TARGET_NAME, menu, &[target])?;
    w.tcall(F_TARGET_ENTRIES, menu, &[player, target])?;
    Ok(())
}

pub fn action_name(w: &mut dyn World, hud: u32) -> Res<()> {
    let text = w.scratch(8)?;
    w.tcall(F_EXO_EMPTY, text, &[])?;
    let mut alpha = 1.0f32;
    let timer = w.rf32(hud + HUD_BAR_TIMER)?;
    if f64::from(timer) > 0.0 {
        let q = fpu::div_f32(f64::from(timer), 5.0);
        if f64::from(q) < 0.5 {
            alpha = (f64::from(q) + f64::from(q)) as f32;
        }
        let app = client_app(w)?;
        let out = w.scratch(8)?;
        let strref = w.r32(hud + HUD_BAR_MESSAGE)?;
        let s = w.tcall(F_GET_GUI_STRING, app, &[out, strref])?;
        w.tcall(F_EXO_ASSIGN, text, &[s])?;
        w.tcall(F_EXO_DROP, out, &[])?;
    } else {
        let selected = w.ri32(hud + HUD_SELECTED)?;
        let slot = wrap(hud + HUD_ACTIONS, selected, SLOT);
        let mut lit = false;
        for off in [0x218u32, 0x3e8, 0x5b8, 0x48] {
            if w.r32(slot + off)? & 1 != 0 {
                lit = true;
                break;
            }
        }
        let mut n = -1i32;
        if lit {
            n = w.ri32(hud + HUD_SELECTED)?;
        }
        if n >= 0 && w.ri32(wrap(hud + 0x7c, n, LIST_STRIDE))? > 0 {
            let mut entry = 0u32;
            let remembered = wrap(hud + HUD_REMEMBERED, n, 4);
            if w.r32(remembered)? != u32::MAX {
                let mut j = 0i32;
                loop {
                    let count = w.ri32(wrap(hud + 0x7c, n, LIST_STRIDE))?;
                    if j >= count {
                        break;
                    }
                    let data = w.r32(wrap(hud + HUD_ACTION_LISTS, n, LIST_STRIDE))?;
                    let id = w.r32(wrap(data, j, ENTRY) + ENTRY_ID)?;
                    if id == w.r32(remembered)? {
                        let data = w.r32(wrap(hud + HUD_ACTION_LISTS, n, LIST_STRIDE))?;
                        entry = wrap(data, j, ENTRY);
                    }
                    j += 1;
                }
            }
            if entry == 0 {
                entry = w.r32(wrap(hud + HUD_ACTION_LISTS, n, LIST_STRIDE))?;
            }
            w.tcall(F_EXO_ASSIGN, text, &[entry])?;
            let count = w.ri32(entry + 0x34)?;
            if count > 1 {
                let count = w.r32(entry + 0x34)?;
                let c = w.tcall(F_EXO_CSTR, text, &[])?;
                w.ccall(F_FORMAT, &[text, FORMAT_NAME_COUNT, c, count])?;
            }
        }
    }
    w.tcall(F_ACTION_TEXT, hud, &[text])?;
    w.w32(hud + HUD_BAR_ALPHA, float_arg(alpha.to_bits()))?;
    w.tcall(F_EXO_DROP, text, &[])?;
    Ok(())
}

pub fn populate_menus(w: &mut dyn World, hud: u32) -> Res<()> {
    let app = client_app(w)?;
    let party = w.tcall(F_GET_SW_PARTY, app, &[])?;
    let player = w.tcall(F_GET_PLAYER_CHARACTER, party, &[])?;
    let server = if player != 0 { w.tcall(F_GET_SERVER_CREATURE, player, &[])? } else { 0 };
    let app = client_app(w)?;
    let id = w.r32(hud + HUD_TARGET_ID)?;
    let target = w.tcall(F_GET_TARGET, app, &[id])?;
    let mut object = 0u32;
    let mut blocked = 1u32;
    if player == 0 {
        return Ok(());
    }
    if server != 0 && w.vcall(server, 0x94, &[])? == 0 {
        let gate = if w.r32(server + 0x11ac)? != 0 {
            let hp = w.vcall(server, 0x9c, &[0])? as u16 as i16 as i32;
            hp <= 0
        } else {
            false
        };
        if !gate {
            blocked = 0;
        }
    }
    if w.r32(player + 4)? != w.r32(hud + HUD_PARTY_MEMBER)? {
        let member = w.r32(player + 4)?;
        w.w32(hud + HUD_PARTY_MEMBER, member)?;
        w.tcall(F_PARTY_CHANGED, hud, &[])?;
    }
    if target != 0 {
        object = w.vcall(target, 0xc, &[])?;
    }
    for i in 0..7u32 {
        clear_list(w, hud + HUD_ACTION_LISTS + i * LIST_STRIDE, hud + 0x7c + i * LIST_STRIDE)?;
        w.tcall(F_FILL_ACTION_LIST, player, &[i, hud + HUD_ACTION_LISTS + i * LIST_STRIDE])?;
    }
    w.tcall(F_TARGET_LISTS, hud + MENU, &[player, blocked, object])?;
    for i in 0..6u32 {
        let slot = hud + HUD_ACTIONS + i * SLOT;
        let mut want = |_: &mut dyn World| Ok(hud + HUD_REMEMBERED + 4 * i);
        show_slot(w, slot, hud + HUD_ACTION_LISTS + i * LIST_STRIDE, hud + 0x7c + i * LIST_STRIDE, &mut want, blocked)?;
    }
    w.tcall(F_ACTION_NAME, hud, &[])?;
    let focus = w.ri32(PAD_FOCUS)?;
    if focus >= 0 {
        let slot = w.tcall(F_PAD_SLOT, hud, &[focus as u32])?;
        if w.r8(slot + 0x74d)? != 0 {
            w.tcall(F_PAD_FOCUS, hud, &[])?;
        }
    }
    Ok(())
}

pub fn party_item_pulses(w: &mut dyn World, hud: u32) -> Res<()> {
    let server = server_app(w)?;
    let table = w.tcall(F_GET_PARTY_TABLE, server, &[])?;
    let items = w.tcall(F_GET_PARTY_ITEMS, table, &[])?;
    if w.r32(items + 4)? != 0 {
        if (w.r32(hud + HUD_ITEM_BORDER + 0x20)? >> 2) & 1 == 0 {
            w.tcall(F_SET_PULSING_ALPHA, hud + HUD_ITEM_BORDER, &[1, 0, 1])?;
        }
    } else {
        w.tcall(F_SET_PULSING_ALPHA, hud + HUD_ITEM_BORDER, &[0, 0, 0])?;
    }
    let app = client_app(w)?;
    let journal = w.tcall(F_CLIENT_JOURNAL, app, &[])?;
    if w.tcall(F_JOURNAL_CHANGED, journal, &[])? != 0 {
        if (w.r32(hud + HUD_JOURNAL_BORDER + 0x20)? >> 2) & 1 == 0 {
            w.tcall(F_SET_PULSING_ALPHA, hud + HUD_JOURNAL_BORDER, &[1, 0, 1])?;
        }
    } else {
        w.tcall(F_SET_PULSING_ALPHA, hud + HUD_JOURNAL_BORDER, &[0, 0, 0])?;
    }
    Ok(())
}

pub const HUD_HIDER_IMAGE: u32 = 0xd584;
pub const HUD_MAP_WIDTH: u32 = 0x5d4c;
pub const HUD_MAP_HEIGHT: u32 = 0x5d50;
pub const HUD_MAP_SCALE_X: u32 = 0x5d54;
pub const HUD_MAP_SCALE_Y: u32 = 0x5d58;

pub fn map_hider(w: &mut dyn World, hud: u32, point: u32) -> Res<()> {
    let server = server_app(w)?;
    let module = w.tcall(F_GET_MODULE, server, &[])?;
    let map = w.r32(module + 0x238)?;
    if map == 0 || w.r32(map + 4)? == 0 {
        return Ok(());
    }
    let out = w.scratch(4)?;
    let (width_at, height_at) = (w.scratch(4)?, w.scratch(4)?);
    let bits = w.tcall(F_GET_MAP_DATA, map, &[out, width_at, height_at])?;
    if bits == 0 {
        return Ok(());
    }
    let width = w.ri32(width_at)?;
    let height = w.ri32(height_at)?;
    let wide = |v: i32| f64::from(v);
    let sx = (wide(w.ri32(hud + HUD_MAP_SCALE_X)?) / wide(width)) as f32;
    let sy = (wide(w.ri32(hud + HUD_MAP_SCALE_Y)?) / wide(height)) as f32;
    let fx = (f64::from(sx) * 4.0) as f32;
    let fy = (f64::from(sy) * 4.0) as f32;
    // The left edge of the first cell and the right edge of the last, in cells.
    let px = w.ri32(point)?;
    let a = fpu::ftol(wide(px) / f64::from(sx));
    let b = fpu::ftol(f64::from(fx) * 0.5 / f64::from(sx));
    let mut x0 = a.wrapping_neg().wrapping_sub(b);
    let c = fpu::ftol(wide(w.ri32(hud + HUD_MAP_WIDTH)?) / f64::from(sx));
    let d = fpu::ftol(f64::from(fx) * 0.5 / f64::from(sx));
    let mut x1 = c.wrapping_add(x0).wrapping_add(d.wrapping_mul(2));
    let py = w.ri32(point + 4)?;
    let a = fpu::ftol(wide(py) / f64::from(sy));
    let b = fpu::ftol(f64::from(fy) * 0.5 / f64::from(sy));
    let mut y0 = a.wrapping_neg().wrapping_sub(b);
    let c = fpu::ftol(wide(w.ri32(hud + HUD_MAP_HEIGHT)?) / f64::from(sy));
    let d = fpu::ftol(f64::from(fy) * 0.5 / f64::from(sy));
    let mut y1 = c.wrapping_add(y0).wrapping_add(d.wrapping_mul(2));
    let py = w.ri32(point + 4)?;
    let mut ypos = (wide(y0) * f64::from(sy) + wide(py)) as f32;
    let mut row = width.wrapping_add(1).wrapping_mul(y0);
    if y0 < 0 {
        let up = y0.wrapping_neg();
        ypos = (wide(up) * f64::from(sy) + f64::from(ypos)) as f32;
        row = width.wrapping_add(1).wrapping_mul(up).wrapping_add(row);
        y0 = 0;
    }
    if y1 > height {
        y1 = height;
    }
    if x0 < 0 {
        x0 = 0;
    }
    if x1 > width {
        x1 = width;
    }
    let colour = w.scratch(12)?;
    let mut yy = y0;
    while yy <= y1 {
        let px = w.ri32(point)?;
        let mut xpos = (wide(x0) * f64::from(sx) + wide(px)) as f32;
        let mut xx = x0;
        while xx <= x1 {
            let k = row.wrapping_add(xx);
            let mut rem = (k as u32) & 0x8000_001f;
            if (rem as i32) < 0 {
                rem = ((rem.wrapping_sub(1)) | 0xffff_ffe0).wrapping_add(1);
            }
            let word = (k.wrapping_add(((k >> 31) as u32 & 0x1f) as i32)) >> 5;
            let bit = (1u32 << (rem & 31)) & w.r32(wrap(bits, word, 4))?;
            if bit == 0 {
                for i in 0..3 {
                    w.w32(colour + 4 * i, MINUS_ONE)?;
                }
                let (mw, mh) = (w.ri32(hud + HUD_MAP_WIDTH)?, w.ri32(hud + HUD_MAP_HEIGHT)?);
                let a3 = (f64::from(fy) / wide(mh)) as f32;
                let a2 = (f64::from(fx) / wide(mw)) as f32;
                let a1 = ((f64::from(ypos) - f64::from(fy) * 0.5) / wide(mh)) as f32;
                let a0 = ((f64::from(xpos) - f64::from(fx) * 0.5) / wide(mw)) as f32;
                let image = w.r32(hud + HUD_HIDER_IMAGE)?;
                w.vcall(image, 0x20, &[float_arg(a0.to_bits()), float_arg(a1.to_bits()), float_arg(a2.to_bits()), float_arg(a3.to_bits()), 0, 0, colour, ONE])?;
            }
            xpos = (f64::from(xpos) + f64::from(sx)) as f32;
            xx = xx.wrapping_add(1);
        }
        ypos = (f64::from(ypos) + f64::from(sy)) as f32;
        row = row.wrapping_add(width).wrapping_add(1);
        yy = yy.wrapping_add(1);
    }
    w.ccall(F_FLUSH, &[ONE])?;
    Ok(())
}
