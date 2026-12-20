use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{border, button, control, listbox};
use tsl_gui::world::{Mem, Res, World};

use crate::gui::ResHost;
use crate::gui_menu::{self, NO_ITEM};

/// SetExtent and Draw, as the game's list box calls them through the entry's dispatch table.
pub const ENTRY_SET_EXTENT: u32 = 0x008d_0110;
pub const ENTRY_DRAW: u32 = 0x008d_0380;
pub const ENTRY_SIZE: u32 = 0x3bc;
pub const ITEM: u32 = 0x1d0;
const ARG1: u32 = 0x1d4;
const ARG2: u32 = 0x1d8;
pub const FLAGS: u32 = 0x1dc;
pub const ROW: u32 = 0x1e0;
const FRAME: u32 = 0x1e4;
const FRAME_HILIGHT: u32 = 0x25c;
const ICON: u32 = 0x2d4;
const COUNT: u32 = 0x34c;
const V_PART_DRAW: u32 = 0x0c;

pub const BLUE_DARK: [f32; 3] = [0.0, 0.33, 0.5];
pub const BLUE: [f32; 3] = [0.0, 0.66, 0.98];
pub const GREY: [f32; 3] = [0.4, 0.4, 0.3];
pub const LIGHT: [f32; 3] = [0.7, 0.7, 0.6];

/// Initialize's four border colours by its last argument: (the button's border, its highlight, the icon
/// frame, the frame's highlight).
pub fn palette(disabled: bool) -> [[f32; 3]; 4] {
    if disabled { [GREY, LIGHT, GREY, LIGHT] } else { [BLUE_DARK, BLUE, BLUE_DARK, BLUE] }
}

/// The count box's width by the length of its text (SetExtent: more than two characters 0x2a, else 0x15).
pub fn count_width(len: usize) -> i32 {
    if len > 2 { 0x2a } else { 0x15 }
}

/// What the entry's setter shows: the item, whether it is equipped, the row it stands for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpgradeRow {
    pub id: u32,
    pub name: Vec<u8>,
    pub icon: String,
    pub stack: u32,
    pub equipped: bool,
    pub disabled: bool,
    pub row: i32,
}

impl UpgradeRow {
    /// The "None" entry (an item id the game has no item for).
    pub fn none(row: i32, disabled: bool) -> UpgradeRow {
        UpgradeRow { id: NO_ITEM, row, disabled, ..UpgradeRow::default() }
    }
}

/// CSWUpgradeItemEntry::SetExtent: the extent kept when wider than 36, the 36 x 36 (scaled) icon box at its left
/// for the frames and the icon, the count in its bottom right (0x15 or 0x2a wide by the text's length, 0x13
/// high, each plus one), the button's border and highlight to the right of the box, its text inside both
/// borders' inner extents. The count's alignment is left as Initialize and the setter made it.
fn entry_set_extent(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let e = gui_menu::extent_of(w, args.first().copied().unwrap_or(0))?;
    if e[2] <= 0x24 {
        return Ok(0);
    }
    for (i, v) in e.iter().enumerate() {
        w.wi32(this + 4 + 4 * i as u32, *v)?;
    }
    let s = gui_menu::scale_of(w)? as f64;
    let side = gui_menu::ftol(36.0 * s);
    let boxed = [e[0], e[1], side, side];
    for part in [FRAME, FRAME_HILIGHT, ICON] {
        let at = gui_menu::put_extent(w, boxed)?;
        w.vcall(this + part, gui_menu::V_SET_EXTENT, &[at])?;
    }
    let text = w.r32(this + COUNT + 0x18)?;
    let len = if text == 0 { 0 } else { gui_menu::c_len(w, text)? };
    let tw = count_width(len);
    let count = [
        gui_menu::ftol(s * 36.0 - tw as f64 * s + e[0] as f64),
        gui_menu::ftol(s * 36.0 - s * 19.0 + e[1] as f64),
        gui_menu::ftol(tw as f64 * s + 1.0),
        gui_menu::ftol(0x13 as f64 * s + 1.0),
    ];
    let at = gui_menu::put_extent(w, count)?;
    w.vcall(this + COUNT, gui_menu::V_SET_EXTENT, &[at])?;
    let width = w.ri32(this + 0xc)?;
    let rest = [gui_menu::ftol(s * 36.0 + e[0] as f64), e[1], gui_menu::ftol(width as f64 - s * 36.0), side];
    for part in [button::BORDER, button::HILIGHT] {
        let at = gui_menu::put_extent(w, rest)?;
        w.vcall(this + part, gui_menu::V_SET_EXTENT, &[at])?;
    }
    let a = w.scratch(16)?;
    let b = w.scratch(16)?;
    let out = w.scratch(16)?;
    let ia = w.tcall(gui_menu::F_BORDER_INNER, this + button::HILIGHT, &[a])?;
    let ib = w.tcall(gui_menu::F_BORDER_INNER, this + button::BORDER, &[b])?;
    let ix = w.ccall(gui_menu::F_INTERSECTION, &[out, ib, ia])?;
    w.vcall(this + button::TEXT, gui_menu::V_SET_EXTENT, &[ix])?;
    Ok(0)
}

/// CSWUpgradeItemEntry::Draw: the border and the box's frame, or their highlighted pair while the entry is
/// active; the icon, the text and the count.
fn entry_draw(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let alpha = args.first().copied().unwrap_or(1f32.to_bits());
    let active = w.r32(this + control::FLAGS)? & control::ACTIVE != 0;
    let (b, f) = if active { (button::HILIGHT, FRAME_HILIGHT) } else { (button::BORDER, FRAME) };
    w.vcall(this + b, V_PART_DRAW, &[alpha])?;
    w.vcall(this + f, V_PART_DRAW, &[alpha])?;
    for part in [ICON, button::TEXT, COUNT] {
        w.vcall(this + part, V_PART_DRAW, &[alpha])?;
    }
    Ok(0)
}

/// The entry class's dispatch table: CSWGuiButton's with SetExtent (slot 1) and Draw (slot 14) of this class, both
/// registered as host functions at their addresses.
pub fn entry_vtable(w: &mut MemWorld<ResHost>) -> Res<u32> {
    w.extra.insert(ENTRY_SET_EXTENT, entry_set_extent);
    w.extra.insert(ENTRY_DRAW, entry_draw);
    let slots = tsl_gui::vtables::VTABLES.iter().find(|v| v.0 == tsl_gui::funcs::controls::BUTTON_VTABLE).map(|v| v.1).unwrap_or(&[]);
    let n = slots.len().max(42) as u32;
    let vt = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[4 * n])?;
    for i in 0..n {
        let f = match i {
            1 => ENTRY_SET_EXTENT,
            14 => ENTRY_DRAW,
            _ => slots.get(i as usize).copied().unwrap_or(0x0045_58a0),
        };
        w.w32(vt + 4 * i, f)?;
    }
    Ok(vt)
}

/// CSWUpgradeItemEntry::CSWUpgradeItemEntry: the button, three borders and the count text; no item
/// (0x7f000000), row -1, equipped clear.
pub fn new_entry(w: &mut MemWorld<ResHost>, vtable: u32) -> Res<u32> {
    let e = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[ENTRY_SIZE])?;
    w.tcall(gui_menu::F_BUTTON_CTOR, e, &[])?;
    w.w32(e, vtable)?;
    for part in [FRAME, FRAME_HILIGHT, ICON] {
        w.tcall(gui_menu::F_BORDER_CTOR, e + part, &[])?;
    }
    w.tcall(gui_menu::F_TEXT_CTOR, e + COUNT, &[])?;
    w.w32(e + ITEM, NO_ITEM)?;
    w.w32(e + ROW, u32::MAX)?;
    w.wbits(e + FLAGS, 1, 0)?;
    Ok(e)
}

fn put_colour(w: &mut MemWorld<ResHost>, params: u32, c: [f32; 3]) -> Res<()> {
    for (i, v) in c.iter().enumerate() {
        w.wf32(params + border::COLOR + 4 * i as u32, *v)?;
    }
    Ok(())
}

/// CSWUpgradeItemEntry::Initialize like the list's PROTOITEM: its text, border and highlight
/// parameters, the border and the highlight in the palette's pair (pulsing alpha on the highlight), the box's
/// two frames, `width` wide and 36 high (scaled). `disabled` is the last argument (a refused entry's grey).
pub fn init_entry(w: &mut MemWorld<ResHost>, e: u32, proto: u32, width: i32, disabled: bool) -> Res<()> {
    let pal = palette(disabled);
    if proto != 0 {
        w.tcall(gui_menu::F_TEXT_PARAMS_ASSIGN, e + button::TEXT + 0x18, &[proto + button::TEXT + 0x18])?;
        w.tcall(gui_menu::F_BORDER_PARAMS_ASSIGN, e + button::BORDER + border::PARAMS, &[proto + button::BORDER + border::PARAMS])?;
        w.tcall(gui_menu::F_BORDER_PARAMS_ASSIGN, e + button::HILIGHT + border::PARAMS, &[proto + button::HILIGHT + border::PARAMS])?;
    }
    put_colour(w, e + button::BORDER, pal[0])?;
    put_colour(w, e + button::HILIGHT, pal[1])?;
    w.tcall(gui_menu::F_BORDER_SET_PULSING, e + button::HILIGHT + border::PARAMS, &[1, 1, 0])?;
    gui_menu::frame_params(w, e + FRAME + border::PARAMS, pal[2])?;
    gui_menu::frame_params(w, e + FRAME_HILIGHT + border::PARAMS, pal[3])?;
    w.tcall(gui_menu::F_BORDER_SET_PULSING, e + FRAME_HILIGHT + border::PARAMS, &[1, 0, 1])?;
    let s = gui_menu::scale_of(w)? as f64;
    let at = gui_menu::put_extent(w, [0, 0, width, gui_menu::ftol(36.0 * s)])?;
    w.vcall(e, gui_menu::V_SET_EXTENT, &[at])?;
    w.reset_scratch();
    Ok(())
}

fn vector(w: &mut MemWorld<ResHost>, v: [f32; 3]) -> Res<u32> {
    let at = w.scratch(12)?;
    for (i, c) in v.iter().enumerate() {
        w.wf32(at + 4 * i as u32, *c)?;
    }
    Ok(at)
}

/// The count text's parameters: TextParams(text, "fnt_d16x16", the blue, alignment 0x22, 1.0).
fn set_count(w: &mut MemWorld<ResHost>, e: u32, text: &[u8]) -> Res<()> {
    let s = w.scratch(8)?;
    w.exo_init(s, text)?;
    let font = w.scratch(16)?;
    w.write(font, &tsl_gui::funcs::draw::resref_of(b"fnt_d16x16"))?;
    let colour = vector(w, BLUE)?;
    let params = w.scratch(0x54)?;
    w.tcall(gui_menu::F_TEXT_PARAMS_CTOR, params, &[s, font, colour, 0x22, 1f32.to_bits()])?;
    w.tcall(gui_menu::F_TEXT_PARAMS_ASSIGN, e + COUNT + 0x18, &[params])?;
    w.reset_scratch();
    Ok(())
}

/// : the entry shows an item (or "None": GUI string 363 and the icon "inone_blue" for no item
/// and for an item the game has no object for). An item: its name (" (", GUI string 0x7e5a, ")" after it when
/// equipped), the frame by the stack size (UIBIT_EQP_ITM1 below two, ITM2 under 100 with the count as "%d"
/// ITM3 beyond), the count in fnt_d16x16, the icon in its box. The item id, the flags' bit 0, the two
/// arguments and the row are kept.
pub fn set_entry(w: &mut MemWorld<ResHost>, e: u32, item: &UpgradeRow) -> Res<()> {
    w.w32(e + ITEM, item.id)?;
    w.wbits(e + FLAGS, 3, u32::from(item.equipped) | (u32::from(item.disabled) << 1))?;
    w.w32(e + ARG1, NO_ITEM)?;
    w.w32(e + ARG2, 0)?;
    w.w32(e + ROW, item.row as u32)?;
    let (name, count, frame, icon) = if item.id == NO_ITEM {
        (crate::menu_data::gui_string(&w.host, 0x16b), Vec::new(), "UIBIT_EQP_ITM1", "inone_blue".to_string())
    } else {
        let mut name = item.name.clone();
        if item.equipped {
            name.extend_from_slice(b" (");
            name.extend_from_slice(&crate::menu_data::gui_string(&w.host, 0x7e5a));
            name.extend_from_slice(b")");
        }
        let (count, frame) = match item.stack {
            0 | 1 => (Vec::new(), "UIBIT_EQP_ITM1"),
            2..=99 => (item.stack.to_string().into_bytes(), "UIBIT_EQP_ITM2"),
            _ => (item.stack.to_string().into_bytes(), "UIBIT_EQP_ITM3"),
        };
        (name, count, frame, item.icon.clone())
    };
    gui_menu::set_fill_at(w, e + FRAME + border::PARAMS, frame)?;
    gui_menu::set_fill_at(w, e + FRAME_HILIGHT + border::PARAMS, frame)?;
    gui_menu::set_text_at(w, e + button::TEXT + 0x18, &name)?;
    set_count(w, e, &count)?;
    if item.disabled {
        // : a refused entry's text goes grey (SetDefaultColor).
        let v = vector(w, GREY)?;
        w.tcall(gui_menu::F_SET_DEFAULT_COLOR, e + button::TEXT + 0x18, &[v])?;
        w.reset_scratch();
    }
    // The setter ends with the icon box shown and its fill the icon.
    let at = w.scratch(16)?;
    let ext = gui_menu::extent_of(w, e + 4)?;
    for (i, v) in ext.iter().enumerate() {
        w.wi32(at + 4 * i as u32, *v)?;
    }
    w.vcall(e, gui_menu::V_SET_EXTENT, &[at])?;
    w.reset_scratch();
    w.wbits(e + ICON + border::PARAMS + 0x20, 3, 2)?;
    gui_menu::set_fill_at(w, e + ICON + border::PARAMS, &icon)?;
    Ok(())
}

/// A pool of upgrade entries for one list box (the screens' array of entries: the n-th made and initialized like
/// the list's PROTOITEM when there are fewer; one palette per entry as makes them).
pub struct UpgradeEntries {
    pub list: u32,
    pub entries: Vec<u32>,
    /// What each entry shows.
    pub shown: Vec<UpgradeRow>,
    vtable: u32,
}

impl UpgradeEntries {
    pub fn new(list: u32, vtable: u32) -> UpgradeEntries {
        UpgradeEntries { list, entries: Vec::new(), shown: Vec::new(), vtable }
    }

    /// The entries showing `rows`, set as the list's items. The pool is rebuilt
    /// when a row's palette (disabled) differs from the entry's, since Initialize fixes it.
    pub fn set(&mut self, w: &mut MemWorld<ResHost>, rows: &[UpgradeRow]) -> Res<()> {
        let proto = w.r32(self.list + listbox::PROTO)?;
        let width = w.ri32(self.list + listbox::INNER_WIDTH)? - 2 * i32::from(w.r8(self.list + listbox::PADDING)?);
        w.tcall(gui_menu::F_LB_CLEAR, self.list, &[])?;
        // An entry is made for each row and initialized for it (the engine makes one per row, in or
        // ); the pool of the previous rows is dropped from the list but kept for reuse by palette.
        let old = std::mem::take(&mut self.entries);
        let old_shown = std::mem::take(&mut self.shown);
        let mut spare: Vec<(u32, bool)> = old.into_iter().zip(old_shown.iter().map(|r| r.disabled)).collect();
        for row in rows {
            let at = spare.iter().position(|(_, d)| *d == row.disabled);
            let e = match at {
                Some(i) => spare.remove(i).0,
                None => {
                    let e = new_entry(w, self.vtable)?;
                    init_entry(w, e, proto, width, row.disabled)?;
                    e
                }
            };
            set_entry(w, e, row)?;
            self.entries.push(e);
        }
        // Entries not used stay allocated (the game frees its own when the list is cleared; here they are kept
        // out of the list and are reused by the next call).
        self.entries.extend(spare.into_iter().map(|(e, _)| e));
        self.shown = rows.to_vec();
        let list: Vec<u32> = self.entries[..rows.len()].to_vec();
        gui_menu::set_items(w, self.list, &list)
    }

    pub fn index_of(&self, c: u32) -> Option<usize> {
        self.entries.iter().position(|&e| e == c).filter(|&i| i < self.shown.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_is_the_blue_pair_and_the_greys_of_a_refused_entry() {
        assert_eq!(palette(false), [BLUE_DARK, BLUE, BLUE_DARK, BLUE]);
        assert_eq!(palette(true), [GREY, LIGHT, GREY, LIGHT]);
        assert_eq!(BLUE, [0.0, 0.66, 0.98]);
        assert_eq!(BLUE_DARK, [0.0, 0.33, 0.5]);
    }

    #[test]
    fn the_count_box_is_21_wide_up_to_two_characters_and_42_beyond() {
        // SetExtent: strlen > 2 gives 0x2a, else 0x15 (CSWGuiInGameItemEntry's is 0x37).
        assert_eq!([0, 1, 2, 3, 4].map(count_width), [0x15, 0x15, 0x15, 0x2a, 0x2a]);
    }

    #[test]
    fn the_entry_layout_follows_the_constructor() {
        // : the item id first (0x1d0), the flags, the row, then the three borders
        // (0x78 apart) and the count text; 0x3bc in all.
        assert_eq!(FLAGS, ITEM + 0xc);
        assert_eq!(ROW, ITEM + 0x10);
        assert_eq!([FRAME, FRAME_HILIGHT, ICON, COUNT], [0x1e4, 0x25c, 0x2d4, 0x34c]);
        assert_eq!(FRAME_HILIGHT - FRAME, 0x78);
        assert_eq!(ICON - FRAME_HILIGHT, 0x78);
        assert_eq!(COUNT - ICON, 0x78);
        assert_eq!(ENTRY_SIZE, 0x3bc);
    }
}
