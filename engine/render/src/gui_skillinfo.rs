//! The entry's SetExtent, Draw and Initialize are registered in
//! the GUI's world at their addresses (`MemWorld::extra`), as gui_menu.rs does for the item entries.

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{label, listbox};
use tsl_gui::world::{Mem, Res, World};

use crate::gui::ResHost;
use crate::gui_menu::{self, Panel, ftol};

pub const SET_EXTENT: u32 = 0x008a_58e0;
pub const DRAW: u32 = 0x008a_5ad0;
pub const INITIALIZE: u32 = 0x008a_5ba0;
/// CSWGuiInGameSkillEntry's size, its frame, the frame's highlight and the icon's border.
pub const ENTRY_SIZE: u32 = 0x328;
const FRAME: u32 = 0x1c0;
const FRAME_HILIGHT: u32 = 0x238;
const ICON: u32 = 0x2b0;
pub const ENTRIES: usize = 0x14;
/// The icon box's side in GUI pixels and the share of it the icon fills (the
/// float at ).
const SIDE: f64 = 42.0;
const ICON_SHARE: f32 = 0.8;

/// What an entry shows: icon (the "inone" icon when the id isn't in its table) and name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub icon: String,
    pub strref: u32,
}

impl Row {
    /// The entry of an id the table doesn't have: the "inone" icon and strref 0.
    pub fn none() -> Row {
        Row { icon: "inone".to_string(), strref: 0 }
    }
}

/// The rectangles SetExtent gives the entry's parts for an extent and the GUI's scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The frame and its highlight: the square at the entry's left.
    pub frame: [i32; 4],
    /// The icon, 0.8 of the square, centred in it.
    pub icon: [i32; 4],
    /// The text's border and its highlight: right of the square.
    pub border: [i32; 4],
}

/// : every product goes through `_ftol` (truncation), the halving is the signed
/// `cdq; sub; sar` (toward zero), and 0.8 is the float multiplied after the integer is loaded.
pub fn layout(extent: [i32; 4], scale: f32) -> Layout {
    let side = ftol(scale as f64 * SIDE);
    let frame = [extent[0], extent[1], side, side];
    let w = ftol(side as f64 * ICON_SHARE as f64);
    let h = ftol(side as f64 * ICON_SHARE as f64);
    let icon = [extent[0] + (side - w) / 2, extent[1] + (side - h) / 2, w, h];
    let border = [ftol(scale as f64 * SIDE + extent[0] as f64), extent[1], ftol(extent[2] as f64 - scale as f64 * SIDE), side];
    Layout { frame, icon, border }
}

/// CSWGuiInGameSkillEntry::SetExtent: nothing for an extent 42 or less wide.
fn set_extent(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let e = gui_menu::extent_of(w, args.first().copied().unwrap_or(0))?;
    if e[2] <= 0x2a {
        return Ok(0);
    }
    for (i, v) in e.iter().enumerate() {
        w.wi32(this + 4 + 4 * i as u32, *v)?;
    }
    let l = layout(e, gui_menu::scale_of(w)?);
    for part in [FRAME, FRAME_HILIGHT] {
        let at = gui_menu::put_extent(w, l.frame)?;
        w.vcall(this + part, gui_menu::V_SET_EXTENT, &[at])?;
    }
    let at = gui_menu::put_extent(w, l.icon)?;
    w.vcall(this + ICON, gui_menu::V_SET_EXTENT, &[at])?;
    for part in [label::BORDER, label::HILIGHT] {
        let at = gui_menu::put_extent(w, l.border)?;
        w.vcall(this + part, gui_menu::V_SET_EXTENT, &[at])?;
    }
    let a = w.scratch(16)?;
    let b = w.scratch(16)?;
    let out = w.scratch(16)?;
    let ia = w.tcall(gui_menu::F_BORDER_INNER, this + label::HILIGHT, &[a])?;
    let ib = w.tcall(gui_menu::F_BORDER_INNER, this + label::BORDER, &[b])?;
    let ix = w.ccall(gui_menu::F_INTERSECTION, &[out, ib, ia])?;
    w.vcall(this + label::TEXT, gui_menu::V_SET_EXTENT, &[ix])?;
    Ok(0)
}

/// tsl-render's skill_entry.rs over the GUI's world: the framework's
/// functions run at their addresses (MemWorld's), the game's strings and the rules' records are answered here: the
/// resrefs CResRef(char *) makes ("UIBIT_EQP_ITM1", "", "inone"), and the row's icon and name for the record
/// reads (the callers' Row, from skills.2da, feat.2da or spells.2da, is the record).
struct EntryHost<'a> {
    w: &'a mut MemWorld<ResHost>,
    row: Option<&'a Row>,
}

/// The token the row's record is answered under (GetFeat's answer).
const RECORD: u32 = 0x5000_0000;

impl tsl_render::skill_entry::Host for EntryHost<'_> {
    fn call(&mut self, function: u32, this: u32, args: &[u32]) -> u32 {
        use tsl_render::skill_entry::{INONE, ITM1, fun};
        match function {
            fun::RESREF_NEW => {
                let text: &[u8] = match args.first().copied() {
                    Some(ITM1) => b"UIBIT_EQP_ITM1",
                    Some(INONE) => b"inone",
                    _ => b"",
                };
                let _ = self.w.write(this, &tsl_gui::funcs::draw::resref_of(text));
                this
            }
            // The record's icon (operator= lower-cases the resref) into the entry's resref.
            fun::RESREF_FROM_TEXT | fun::RESREF_FROM_EXO => {
                if let Some(row) = self.row {
                    let _ = self.w.write(this, &tsl_gui::funcs::draw::resref_of(row.icon.as_bytes()));
                }
                this
            }
            fun::GET_FEAT => {
                if self.row.is_some_and(|r| *r != Row::none()) {
                    RECORD
                } else {
                    0
                }
            }
            _ => self.w.tcall(function, this, args).unwrap_or(0),
        }
    }
    fn vcall(&mut self, this: u32, slot: u32, args: &[u32]) -> u32 {
        self.w.vcall(this, slot, args).unwrap_or(0)
    }
    fn scale(&mut self) -> f32 {
        gui_menu::scale_of(self.w).unwrap_or(1.0)
    }
    fn local(&mut self, len: u32) -> u32 {
        self.w.scratch(len).unwrap_or(0)
    }
    fn read32(&mut self, at: u32) -> u32 {
        // The dark green's global; the row's name (the record's +8).
        if (tsl_render::skill_entry::DARK_GLOBAL..tsl_render::skill_entry::DARK_GLOBAL + 12).contains(&at) {
            return gui_menu::DARK[((at - tsl_render::skill_entry::DARK_GLOBAL) / 4) as usize].to_bits();
        }
        if at == RECORD + 8 {
            return self.row.map_or(0, |r| r.strref);
        }
        if at == tsl_render::skill_entry::RULES {
            return 0;
        }
        self.w.r32(at).unwrap_or(0)
    }
    fn write32(&mut self, at: u32, v: u32) {
        let _ = self.w.w32(at, v);
    }
}

/// CSWGuiInGameSkillEntry::Draw (skill_entry.rs `draw`): the highlight and its frame's highlight while the entry is
/// active, else the border and the frame; then the icon and the text.
fn draw(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let alpha = args.first().copied().unwrap_or(1f32.to_bits());
    tsl_render::skill_entry::draw(&mut EntryHost { w, row: None }, this, alpha);
    Ok(0)
}

fn initialize(w: &mut MemWorld<ResHost>, this: u32, args: &[u32]) -> Res<u32> {
    let a = |i: usize| args.get(i).copied().unwrap_or(0);
    tsl_render::skill_entry::initialize(&mut EntryHost { w, row: None }, this, a(0), a(1), a(2), a(3));
    w.reset_scratch();
    Ok(0)
}

/// The skill entry class: CSWGuiLabelHilight's dispatch table with the entry's SetExtent, Draw and
/// Initialize (slots 1, 14 and 42), those registered as host functions.
pub fn entry_vtable(w: &mut MemWorld<ResHost>) -> Res<u32> {
    w.extra.insert(SET_EXTENT, set_extent);
    w.extra.insert(DRAW, draw);
    w.extra.insert(INITIALIZE, initialize);
    let slots = tsl_gui::vtables::VTABLES.iter().find(|v| v.0 == tsl_gui::funcs::controls::LABEL_HILIGHT_VTABLE).map(|v| v.1).unwrap_or(&[]);
    let n = 43u32;
    let vt = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[4 * n])?;
    for i in 0..n {
        let f = match i {
            1 => SET_EXTENT,
            14 => DRAW,
            42 => INITIALIZE,
            _ => slots.get(i as usize).copied().unwrap_or(0x0045_58a0),
        };
        w.w32(vt + 4 * i, f)?;
    }
    Ok(vt)
}

/// A new entry: a label with a highlight and its three extra borders.
pub fn new_entry(w: &mut MemWorld<ResHost>, vtable: u32) -> Res<u32> {
    let e = w.ccall(tsl_gui::addr::OPERATOR_NEW, &[ENTRY_SIZE])?;
    tsl_gui::funcs::controls::label_hilight_ctor(w, e)?;
    w.w32(e, vtable)?;
    for part in [FRAME, FRAME_HILIGHT, ICON] {
        w.tcall(gui_menu::F_BORDER_CTOR, e + part, &[])?;
    }
    Ok(e)
}

/// (skill_entry.rs `fill`, the entry's fill): the icon's fill style stretched (bits 0-1 of the border's
/// flags = 2) with the icon ("inone" for an id its table doesn't have), the name by its strref; the row is the record
pub fn fill(w: &mut MemWorld<ResHost>, e: u32, row: &Row) -> Res<()> {
    tsl_render::skill_entry::fill(&mut EntryHost { w, row: Some(row) }, e, 0, 1);
    w.reset_scratch();
    Ok(())
}

/// The pop-up.
pub struct SkillInfo {
    pub p: Panel,
    entries: Vec<u32>,
    /// What each shown entry holds.
    pub shown: Vec<Row>,
}

impl SkillInfo {
    /// The constructor: skillinfo_p loaded (LB_SKILLS, LBL_MESSAGE, BTN_OK), the list's
    /// flag 0x200 set and its sound 1, the twenty entries initialized from the PROTOITEM at the
    /// list's width less its padding twice, the panel centred.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<SkillInfo> {
        let p = gui_menu::build(w, "skillinfo_p", &[("LB_SKILLS", 1), ("LBL_MESSAGE", 1), ("BTN_OK", 1)])?;
        let list = p.get("LB_SKILLS").unwrap_or(0);
        let mut entries = Vec::new();
        if list != 0 {
            w.wbits(list + listbox::FLAGS, 0x200, 0x200)?;
            w.w8(list + listbox::SOUND, 1)?;
            let proto = w.r32(list + listbox::PROTO)?;
            let width = w.ri32(list + listbox::INNER_WIDTH)? - 2 * i32::from(w.r8(list + listbox::PADDING)?);
            let vt = entry_vtable(w)?;
            for _ in 0..ENTRIES {
                let e = new_entry(w, vt)?;
                w.vcall(e, 0xa8, &[proto + label::TEXT, proto + label::BORDER, proto + label::HILIGHT, width as u32])?;
                entries.push(e);
            }
        }
        w.tcall(0x0040_ea00, p.panel, &[])?;
        w.reset_scratch();
        Ok(SkillInfo { p, entries, shown: Vec::new() })
    }

    /// and the title: LBL_MESSAGE reads `title` (a talk-table string), each row fills an
    /// entry, the entries are the list's items and the list takes the keys. At most twenty rows.
    pub fn show(&mut self, w: &mut MemWorld<ResHost>, title: u32, rows: &[Row]) -> Res<()> {
        gui_menu::set_strref(w, &self.p, "LBL_MESSAGE", title)?;
        let rows = &rows[..rows.len().min(ENTRIES)];
        let list = self.p.get("LB_SKILLS").unwrap_or(0);
        if list != 0 {
            w.tcall(gui_menu::F_LB_CLEAR, list, &[])?;
            for (e, row) in self.entries.iter().zip(rows) {
                fill(w, *e, row)?;
            }
            gui_menu::set_items(w, list, &self.entries[..rows.len()])?;
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[list, 0])?;
        }
        self.shown = rows.to_vec();
        w.reset_scratch();
        Ok(())
    }

    /// virtual method: 0x27, 0x2d and 0x2e close it.
    pub fn closes(event: u32) -> bool {
        event == 0x27 || (0x2c < event && event < 0x2f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ..: at scale 1 the frame is 42 square, the icon ftol(42 * 0.8) = 33 square at
    /// (42 - 33) / 2 = 4 in it, the text's border starts 42 right and is 42 narrower.
    #[test]
    fn the_entry_is_a_square_an_icon_and_the_text() {
        let l = layout([30, 71, 258, 56], 1.0);
        assert_eq!(l.frame, [30, 71, 42, 42]);
        assert_eq!(l.icon, [30 + 4, 71 + 4, 33, 33]);
        assert_eq!(l.border, [30 + 42, 71, 258 - 42, 42]);
    }

    /// The same at 1.5: 63 square, ftol(63 * 0.8f) = 50, (63 - 50) / 2 = 6; the floats go through
    /// `_ftol` (truncation) and the 0.8 is a float: 63 * 0.800000011920929 = 50.4.
    #[test]
    fn the_scale_goes_through_ftol() {
        let l = layout([0, 0, 300, 63], 1.5);
        assert_eq!(l.frame, [0, 0, 63, 63]);
        assert_eq!(l.icon, [6, 6, 50, 50]);
        assert_eq!(l.border, [63, 0, 300 - 63, 63]);
        // A scale that doesn't make a whole product: 1.25 * 42 = 52.5 -> 52; ftol(52 * 0.8) = 41; 11 / 2 = 5.
        let l = layout([10, 20, 100, 52], 1.25);
        assert_eq!(l.frame, [10, 20, 52, 52]);
        assert_eq!(l.icon, [15, 25, 41, 41]);
        assert_eq!(l.border, [ftol(52.5 + 10.0), 20, ftol(100.0 - 52.5), 52]);
        assert_eq!(l.border[0], 62);
        assert_eq!(l.border[2], 47);
    }

    /// virtual method: the keys 0x27, 0x2d and 0x2e only.
    #[test]
    fn the_box_closes_on_accept_and_the_back_keys() {
        for e in 0..0x400u32 {
            assert_eq!(SkillInfo::closes(e), matches!(e, 0x27 | 0x2d | 0x2e), "{e:#x}");
        }
    }

    /// The dispatch table the game's constructor stores: its slots 1, 14 and 42 are the entry's
    /// SetExtent, Draw and Initialize; the rest are CSWGuiLabelHilight's.
    #[test]
    fn the_entry_vtable_replaces_three_slots() {
        let Some(game) = tsl_render::steam_install() else { return };
        let Some(mut w) = crate::gui::Gui::world(&game, None, 1280, 720).ok() else { return };
        let vt = entry_vtable(&mut w).expect("the vtable");
        let slot = |w: &mut MemWorld<ResHost>, i: u32| w.r32(vt + 4 * i).expect("slot");
        assert_eq!([slot(&mut w, 1), slot(&mut w, 14), slot(&mut w, 42)], [0x8a58e0, 0x8a5ad0, 0x8a5ba0]);
        let base = tsl_gui::vtables::VTABLES.iter().find(|v| v.0 == 0x987e2c).map(|v| v.1).expect("label hilight");
        for i in [2u32, 3, 15, 30] {
            assert_eq!(slot(&mut w, i), base[i as usize], "slot {i}");
        }
    }
}
