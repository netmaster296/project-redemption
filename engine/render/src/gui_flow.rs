//! The feats and powers flow chart as the three screens keep it (the new game's feats screen, the level up's powers
//! screen, the in-game abilities screen's powers and feats panes): a CSWGuiSkillFlowChart of real CSWGuiSkillFlow
//! blocks (tsl-render's flow_chart.rs `Chart`, 0x324 bytes a row) beside the list's row items.

use tsl_gui::mem::{Draw, MemWorld};
use tsl_gui::obj::control;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res, World};
use tsl_render::flow_chart::{ARROW, ARROW_ALPHA, CELL, Chart, EXTENT, FEAT, FRAME_ALPHA, FRAME_COLOUR, FRAME_PARAMS, FlowItem, ICON_ALPHA, NO_FEAT, PARAMS_FLAGS, SIZE};
use tsl_render::flow_screens::{self as screens, On, fun};

use super::{F_LB_SET_ITEMS_ARRAY, V_SET_EXTENT, flow_cells, flow_size, gui_scale};
use crate::gui::ResHost;

/// One chart and its list's row items.
#[derive(Clone, Debug, Default)]
pub struct FlowList {
    /// The chart: the rows' blocks and the selected cell.
    pub chart: Chart,
    /// The list's items, one per row.
    pub items: Vec<u32>,
    /// What SetImage gave each cell's icon (the feat's icon; : the spell's IconResRef, or
    /// "ip_secret" for the abilities screen's secret rows), lower case.
    pub icons: Vec<[Vec<u8>; 3]>,
}

impl FlowList {
    /// The rows made as makes them (the block constructed, its cells emptied, the three ids stored, the
    /// icons set) with a Label item each of the flow's size, set as the list's items (SetItemsArray).
    pub fn new(w: &mut MemWorld<ResHost>, list: Option<u32>, rows: &[[u32; 3]], icon: &dyn Fn(u32) -> Vec<u8>) -> Res<FlowList> {
        let rows: Vec<([u32; 3], [Vec<u8>; 3])> = rows.iter().map(|r| (*r, r.map(|id| if id == NO_FEAT { Vec::new() } else { icon(id) }))).collect();
        FlowList::from_rows(w, list, &rows)
    }

    /// The rows made with the icons given for each cell.
    pub fn from_rows(w: &mut MemWorld<ResHost>, list: Option<u32>, rows: &[([u32; 3], [Vec<u8>; 3])]) -> Res<FlowList> {
        let gw = w.r16(w.manager + tsl_gui::obj::manager::WIDTH)? as i32;
        let (iw, ih) = flow_size(gw);
        let mut out = FlowList::default();
        for (row, icons) in rows {
            let item = w.new_control(Class::Label)?;
            let at = w.scratch(16)?;
            w.wext(at, tsl_gui::rect::Extent { left: 0, top: 0, width: iw, height: ih })?;
            w.vcall(item, V_SET_EXTENT, &[at])?;
            w.reset_scratch();
            out.items.push(item);
            let mut block = FlowItem([0; SIZE]);
            block.empty_cells();
            for (i, &id) in row.iter().enumerate() {
                block.set_word(FEAT + i * CELL, id);
            }
            out.chart.rows.push(block);
            out.icons.push(icons.clone());
        }
        if let Some(lb) = list
            && !out.items.is_empty()
        {
            let arr = w.scratch(4 * out.items.len() as u32)?;
            for (i, it) in out.items.iter().enumerate() {
                w.w32(arr + 4 * i as u32, *it)?;
            }
            w.tcall(F_LB_SET_ITEMS_ARRAY, lb, &[arr, out.items.len() as u32, 0, 0, 0])?;
            w.reset_scratch();
        }
        Ok(out)
    }

    /// The row whose item is `item`.
    pub fn row_of(&self, item: u32) -> Option<usize> {
        self.items.iter().position(|&i| i == item)
    }

    /// The ids of row `r`.
    pub fn ids(&self, r: usize) -> Option<[u32; 3]> {
        self.chart.rows.get(r).map(|b| [b.feat(0), b.feat(1), b.feat(2)])
    }

    /// CSWGuiSkillFlow::SetExtent's cells for each row from its item's place in the list (OrganizeControls moves the
    /// items as the list scrolls): the extents tests. The row's own extent (its left, top and the flow's
    /// size) for the hit test of the list.
    pub fn lay_out(&mut self, w: &mut MemWorld<ResHost>) {
        let gw = w.r16(w.manager + tsl_gui::obj::manager::WIDTH).unwrap_or(800) as i32;
        let (row_w, row_h) = flow_size(gw);
        for (block, &item) in self.chart.rows.iter_mut().zip(&self.items) {
            let Ok(e) = w.rext(item + control::EXTENT) else { continue };
            for (i, cell) in flow_cells(e.left, e.top, row_w, row_h).iter().enumerate() {
                for (k, v) in [cell.left, cell.top, cell.width, cell.height].into_iter().enumerate() {
                    block.set_word(EXTENT + i * CELL + 4 * k, v as u32);
                }
            }
        }
    }

    /// Row `r`'s own extent: its item's left and top, the flow's width and height (SetExtent keeps them whatever width
    /// the list hands it; HitCheckMouse tests it with both ends inclusive).
    pub fn row_extent(&self, w: &mut MemWorld<ResHost>, r: usize) -> Option<tsl_gui::rect::Extent> {
        let item = *self.items.get(r)?;
        let e = w.rext(item + control::EXTENT).ok()?;
        let gw = w.r16(w.manager + tsl_gui::obj::manager::WIDTH).unwrap_or(800) as i32;
        let (row_w, row_h) = flow_size(gw);
        Some(tsl_gui::rect::Extent { left: e.left, top: e.top, width: row_w, height: row_h })
    }

    /// The middle of cell `col` of row `row` in the window's GUI pixels (the panel's place, the list's item area, the
    /// cell's place in it): where a drive presses it. An error when the cell is empty or the row is scrolled out.
    pub fn cell_point(&mut self, w: &mut MemWorld<ResHost>, panel: u32, list: u32, row: usize, col: usize) -> Result<(i32, i32), String> {
        let stop = |e: tsl_gui::world::Stop| e.to_string();
        let ids = self.ids(row).ok_or_else(|| format!("the chart has {} rows", self.chart.rows.len()))?;
        if col > 2 || ids[col] == NO_FEAT {
            return Err(format!("row {} has nothing in column {}", row + 1, col + 1));
        }
        let (top, visible) = (w.ri16(list + tsl_gui::obj::listbox::TOP).map_err(stop)?, w.ri16(list + tsl_gui::obj::listbox::VISIBLE).map_err(stop)?);
        if (row as i32) < top as i32 || row as i32 >= top as i32 + visible.max(1) as i32 {
            return Err(format!("row {} is not shown (rows {} to {})", row + 1, top + 1, top + visible.max(1)));
        }
        let inner = w.rext(list + tsl_gui::obj::listbox::INNER).map_err(stop)?;
        let p = w.rext(panel + tsl_gui::obj::panel::EXTENT).map_err(stop)?;
        self.lay_out(w);
        let b = &self.chart.rows[row];
        let e = |k: usize| b.word(EXTENT + col * CELL + 4 * k) as i32;
        Ok((p.left + inner.left + e(0) + e(2) / 2, p.top + inner.top + e(1) + e(3) / 2))
    }

    /// CSWGuiSkillFlow::Draw for the rows the list shows: each cell holding an id (feat!= -1) draws its frame
    /// (UIBIT_ABI_BACK in the block's frame colour, at the block's frame alpha, or the pulsing alpha while the
    /// frame's params have the highlight bit copies: CSWGuiImage::Draw takes it for its own) and its icon
    /// (0.8 of the cell, centred, at the icon's alpha); then the two arrows (UIBIT_ABI_ARROW, 32 scaled, at the image's
    /// own size, centred) into the second and third cells when those hold an id, at the arrow's alpha (0 into a cell of
    /// state 3, a quarter into one of state 5).
    pub fn draw(&self, w: &mut MemWorld<ResHost>, list: u32) -> Vec<Draw> {
        self.draw_at(w, list, (0, 0))
    }

    /// `draw` with the list's place moved by `origin` (the panel's place, for the in-game menu's screens, whose overlays
    /// are drawn in the window's pixels: gui_screens.rs's map adds its panel's extent the same way).
    pub fn draw_at(&self, w: &mut MemWorld<ResHost>, list: u32, origin: (i32, i32)) -> Vec<Draw> {
        let mut out = Vec::new();
        let (Ok(top), Ok(visible), Ok(inner)) = (w.ri16(list + tsl_gui::obj::listbox::TOP), w.ri16(list + tsl_gui::obj::listbox::VISIBLE), w.rext(list + tsl_gui::obj::listbox::INNER)) else { return out };
        let gw = w.r16(w.manager + tsl_gui::obj::manager::WIDTH).unwrap_or(800) as i32;
        let (row_w, row_h) = flow_size(gw);
        let s16 = gui_scale(gw);
        let arrow = (32.0 * s16 as f64) as i32;
        let pulse = w.rf32(tsl_gui::addr::PULSE_ALPHA).unwrap_or(1.0);
        let f = |b: &FlowItem, at: usize| f32::from_bits(b.word(at));
        for (r, (block, &item)) in self.chart.rows.iter().zip(&self.items).enumerate() {
            let r = r as i32;
            if r < top as i32 || r >= top as i32 + visible.max(1) as i32 {
                continue;
            }
            let Ok(e) = w.rext(item + control::EXTENT) else { continue };
            let (x, y) = (origin.0 + inner.left + e.left, origin.1 + inner.top + e.top);
            let cell = row_h - 4;
            let xs = flow_cells(x, y, row_w, row_h).map(|c| c.left);
            let icon_size = (cell as f64 * 0.8f32 as f64) as i32;
            for i in 0..3 {
                if block.feat(i) == NO_FEAT {
                    continue;
                }
                let at = i * CELL;
                let colour = [f(block, FRAME_COLOUR + at), f(block, FRAME_COLOUR + at + 4), f(block, FRAME_COLOUR + at + 8)];
                let highlighted = block.word(FRAME_PARAMS + at + PARAMS_FLAGS) & 1 != 0;
                let alpha = if highlighted { pulse } else { f(block, FRAME_ALPHA + at) };
                out.push(Draw::Image { name: b"uibit_abi_back".to_vec(), x: xs[i], y: y + 2, w: cell, h: cell, flip: 0, angle: 0.0, color: colour, alpha });
                let icon = &self.icons[r as usize][i];
                if !icon.is_empty() {
                    let (ix, iy) = (xs[i] + (cell - icon_size) / 2, y + 2 + (cell - icon_size) / 2);
                    out.push(Draw::Image { name: icon.clone(), x: ix, y: iy, w: icon_size, h: icon_size, flip: 0, angle: 0.0, color: [1.0; 3], alpha: f(block, ICON_ALPHA + at) });
                }
            }
            let arrows = [((x + (row_h + row_w) / 4) as f64 - s16 as f64 * 16.0) as i32, x + (3 * row_w - row_h) / 4 - 16];
            let arrow_y = (y as f64 + (row_h as f64 - s16 as f64 * 32.0) / 2.0) as i32;
            for k in 0..2 {
                if block.feat(k + 1) == NO_FEAT {
                    continue;
                }
                let alpha = f(block, ARROW_ALPHA + k * ARROW);
                if alpha <= 0.0 {
                    continue;
                }
                let (tw, th) = tsl_gui::mem::Host::texture_size(&mut w.host, "uibit_abi_arrow").unwrap_or((arrow as u32, arrow as u32));
                let (tw, th) = (tw as i32, th as i32);
                out.push(Draw::Image { name: b"uibit_abi_arrow".to_vec(), x: arrows[k] + (arrow - tw) / 2, y: arrow_y + (arrow - th) / 2, w: tw, h: th, flip: 0, angle: 0.0, color: [1.0; 3], alpha });
            }
        }
        out
    }
}

pub struct Handlers<'a> {
    pub w: &'a mut MemWorld<ResHost>,
    /// The screen's charts, by the offset the standalone handlers name them by (flow_screens.rs `Layout::chart`).
    pub charts: Vec<(u32, &'a mut FlowList)>,
    /// The list control, and the offset the standalone handler names it by (flow_screens.rs `Layout::list`).
    pub list: u32,
    pub list_at: u32,
    /// The abilities screen's pane, whether it has a member
    /// the member's last class (GetClass's answer) and BTN_POWERS' flags word.
    pub pane: u8,
    pub member: bool,
    pub last_class: u8,
    pub powers_flags: u32,
    /// The item GetSelectedControl answers instead of the list's own selection: a double click's 0x1f9 runs before the
    /// press selects the row under it.
    pub selected_item: Option<u32>,
    /// The rows (with each cell's icon) the chart builder the handlers call makes.
    pub rows: Vec<([u32; 3], [Vec<u8>; 3])>,
    pub answers: Vec<(u32, u32)>,
    /// The screen's dwords the handlers read and write (its flags, the state bytes, BTN_SELECT's border colour).
    pub words: Vec<(u32, u32)>,
    /// answer (the shown power's state) and the spell's name and description strrefs.
    pub state: u8,
    pub spell: (u32, u32),
    /// What the handlers called that the screen runs, in order: (function, arguments); a dispatch table slot as
    /// `dispatch table | slot`.
    pub then: Vec<(u32, Vec<u32>)>,
}

/// A dispatch table call in `Handlers::then`.
pub const VTABLE: u32 = 0xf000_0000;
/// The description list's HandleInputEvent in `Handlers::then`.
pub const VTABLE_3C: u32 = VTABLE | 0x3c;

/// The tokens the abilities' handlers get for the in-game GUI, the server creature and the stats (their fields are
/// answered here).
const GUI_TOKEN: u32 = 0x1000;
const CREATURE_TOKEN: u32 = 0x2000;
/// The screen's address as the handlers name it (a callback's target, a member by its address).
pub const SCREEN_TOKEN: u32 = 0x4000_0000;
/// The rules and the spell GetSpell answers, as the handlers name them.
const RULES_TOKEN: u32 = 0x5000_0000;
const SPELL_TOKEN: u32 = 0x6000_0000;
/// The member the abilities screen's member set is handed.
pub const MEMBER: u32 = CREATURE_TOKEN;
const STATS_TOKEN: u32 = 0x3000;

impl<'a> Handlers<'a> {
    /// A host over one chart and its list.
    pub fn new(w: &'a mut MemWorld<ResHost>, chart_at: u32, flow: &'a mut FlowList, list: u32, list_at: u32) -> Handlers<'a> {
        Handlers { w, charts: vec![(chart_at, flow)], list, list_at, pane: 0, member: false, last_class: 0, powers_flags: 0, selected_item: None, rows: Vec::new(), answers: Vec::new(), words: Vec::new(), state: 0, spell: (0, 0), then: Vec::new() }
    }

    fn chart(&mut self, on: On) -> Option<&mut FlowList> {
        let at = match on {
            On::Member(at) => at,
            _ => return None,
        };
        self.charts.iter_mut().find(|c| c.0 == at).map(|c| &mut *c.1)
    }
}

impl screens::Host for Handlers<'_> {
    fn call(&mut self, function: u32, on: On, args: &[u32]) -> u32 {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        match function {
            fun::SELECTED_CONTROL => {
                if let Some(item) = self.selected_item {
                    return item;
                }
                let item = self.w.tcall(fun::SELECTED_CONTROL, self.list, &[]).unwrap_or(0);
                self.w.reset_scratch();
                item
            }
            fun::FEAT_AT => {
                let item = match on {
                    On::Object(item) => item,
                    _ => 0,
                };
                let w = &mut *self.w;
                for (_, flow) in self.charts.iter_mut() {
                    if let Some(r) = flow.row_of(item) {
                        flow.lay_out(w);
                        return flow.chart.rows[r].feat_at(a(0) as i32, a(1) as i32);
                    }
                }
                // GetSelectedControl answered no row of a chart (none selected): the engine reads through it; nothing here.
                NO_FEAT
            }
            fun::SELECT => {
                if let Some(f) = self.chart(on) {
                    f.chart.select(a(0));
                }
                0
            }
            fun::SELECTED => self.chart(on).map_or(NO_FEAT, |f| f.chart.selected()),
            fun::SET_STATES => {
                if let Some(f) = self.chart(on) {
                    f.chart.set_states(a(0) as u8);
                }
                0
            }
            fun::FIRST => self.chart(on).map_or(NO_FEAT, |f| f.chart.first()),
            // The chart's rows deleted, then made: the rows given.
            fun::FEAT_ROWS | fun::POWER_CHART => {
                let rows = std::mem::take(&mut self.rows);
                let at = match on {
                    On::Member(at) => at,
                    _ => 0,
                };
                let w = &mut *self.w;
                if let Some((_, f)) = self.charts.iter_mut().find(|c| c.0 == at)
                    && let Ok(made) = FlowList::from_rows(w, None, &rows)
                {
                    **f = made;
                }
                0
            }
            fun::ARROW => {
                let mut sounds = Vec::new();
                let feat = self.chart(on).map_or(NO_FEAT, |f| f.chart.arrow(a(0), &mut |id: u32| sounds.push(id)));
                for id in sounds {
                    self.then.push((fun::PLAY_GUI_SOUND, vec![id]));
                }
                feat
            }
            fun::IN_GAME_GUI => GUI_TOKEN,
            fun::SERVER_CREATURE => CREATURE_TOKEN,
            fun::GET_CLASS => u32::from(self.last_class),
            fun::IS_JEDI => u32::from(tsl_rules::tables::is_jedi(a(0) as i32)),
            // : the state into the screen's byte (its second argument names it).
            fun::POWER_STATE => {
                let at = a(1).wrapping_sub(SCREEN_TOKEN);
                let v = (screens::Host::word(self, at) & !0xff) | u32::from(self.state);
                screens::Host::store(self, at, v);
                0
            }
            fun::GET_SPELL => SPELL_TOKEN,
            f if self.answers.iter().any(|x| x.0 == f) => {
                self.then.push((function, args.to_vec()));
                self.answers.iter().find(|x| x.0 == f).map_or(0, |x| x.1)
            }
            _ => {
                self.then.push((function, args.to_vec()));
                0
            }
        }
    }

    fn word(&mut self, at: u32) -> u32 {
        if let Some(&(_, v)) = self.words.iter().find(|w| w.0 == at) {
            return v;
        }
        if at == self.list_at + screens::LOCAL_X {
            return self.w.r32(self.list + tsl_gui::obj::listbox::LOCAL_X).unwrap_or(0);
        }
        if at == self.list_at + screens::LOCAL_Y {
            return self.w.r32(self.list + tsl_gui::obj::listbox::LOCAL_Y).unwrap_or(0);
        }
        if at == screens::ABILITY_CREATURE {
            return if self.member { CREATURE_TOKEN } else { 0 };
        }
        if at == screens::BTN_POWERS_FLAGS {
            return self.powers_flags;
        }
        0
    }

    fn read(&mut self, address: u32) -> u32 {
        // The colour globals (gui_colours.rs's table: the values the start-up gives them), the rules and their spells,
        // the spell's name and description.
        for g in [screens::DARK_GLOBAL, screens::GREY_GLOBAL, screens::NORMAL_GLOBAL] {
            if (g..g + 12).contains(&address)
                && let Some(rgb) = tsl_render::gui_colours::by_global(g)
            {
                return rgb[((address - g) / 4) as usize].to_bits();
            }
        }
        if address == screens::RULES {
            return RULES_TOKEN;
        }
        if address == RULES_TOKEN + 0x104 {
            return RULES_TOKEN + 0x104;
        }
        if address == SPELL_TOKEN + 0xc {
            return self.spell.0;
        }
        if address == SPELL_TOKEN + 0x10 {
            return self.spell.1;
        }
        if address == CREATURE_TOKEN.wrapping_add(screens::STATS) || address == CREATURE_TOKEN.wrapping_add(0x310) { STATS_TOKEN } else { 0 }
    }

    fn byte(&mut self, address: u32) -> u8 {
        if address == GUI_TOKEN + screens::PANE {
            return self.pane;
        }
        // The stats' class count: GetClass is asked for the last slot, which `last_class` answers.
        if address == STATS_TOKEN + 0x32 {
            return 1;
        }
        0
    }

    fn vcall(&mut self, _on: On, slot: u32, args: &[u32]) -> u32 {
        self.then.push((VTABLE | slot, args.to_vec()));
        0
    }

    fn store(&mut self, at: u32, value: u32) {
        self.words.retain(|w| w.0 != at);
        self.words.push((at, value));
        if at == screens::ABILITY_CREATURE {
            self.member = value != 0;
        } else if at == screens::BTN_POWERS_FLAGS {
            self.powers_flags = value;
        }
    }

    fn write_byte(&mut self, address: u32, value: u8) {
        if address == GUI_TOKEN + screens::PANE {
            self.pane = value;
        }
    }

    fn screen(&mut self) -> u32 {
        SCREEN_TOKEN
    }
}

