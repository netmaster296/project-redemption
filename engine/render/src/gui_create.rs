use tsl_gui::mem::MemWorld;
use tsl_gui::obj::button;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res};
use tsl_items::create::{self, Bench};
use tsl_sim::bench::{self, Recipe, Sheet};
use tsl_render::workbench_flow as flow;
use tsl_world::Item;

use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Ctx, EntryItem, Entries, Message, Panel, Screen, TextBox};
use crate::menu_data;

fn play(w: &mut MemWorld<ResHost>, row: u32) {
    let m = w.manager;
    let _ = w.tcall(0x0041_22a0, m, &[row]);
    w.reset_scratch();
}

fn layout_of(bench: Bench) -> &'static flow::Layout {
    match bench {
        Bench::Components => &flow::WORKBENCH,
        Bench::Chemicals => &flow::LAB,
    }
}

/// on a list box: bit 0, its contents overflow it.
const F_LB_OVERFLOWS: u32 = 0x0041_e790;

/// (0, 0.66, 0.98): the colour of a category button that is not chosen, a recipe's skill
/// line the rank reaches and a craftable entry's text.
pub const ACCENT: [f32; 3] = [0.0, f32::from_bits(0x3f28_f5c3), f32::from_bits(0x3f7a_e148)];
/// (0, 0.33, 0.5): an entry's border and frame.
pub const ACCENT_DARK: [f32; 3] = [0.0, f32::from_bits(0x3ea8_f5c3), 0.5];
/// (0.4, 0.4, 0.3): a locked recipe's border and text.
pub const LOCKED: [f32; 3] = [f32::from_bits(0x3ecc_cccd), f32::from_bits(0x3ecc_cccd), f32::from_bits(0x3e99_999a)];
/// (0.74, 0.11, 0): the skill line of a recipe the rank does not reach.
pub use crate::gui_menu::RED as TOO_LOW;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntryColours {
    pub border: [f32; 3],
    pub text: [f32; 3],
    pub highlight: [f32; 3],
}

pub fn recipe_colours(craftable: bool) -> EntryColours {
    if craftable {
        EntryColours { border: ACCENT_DARK, text: ACCENT, highlight: ACCENT }
    } else {
        EntryColours { border: LOCKED, text: LOCKED, highlight: gui_menu::HIGHLIGHT }
    }
}

pub fn break_colours() -> EntryColours {
    EntryColours { border: ACCENT_DARK, text: ACCENT, highlight: gui_menu::HIGHLIGHT }
}

/// What a question's OK does (the callback / and their lab station twins, with
/// the entry the question was asked of).
#[derive(Clone, Debug)]
enum Action {
    Break(u32),
    Create(usize),
}

/// The token of the question callback (a notice's SetCallback(0, 0) has none).
const TOKEN_QUESTION: u32 = 1;

/// What Accept on a recipe leads to (CreateScreen::decide).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    /// A notice (SetAllowCancel(0), no callback).
    Notice(u32),
    /// The question with the limit as custom token 0 (SetAllowCancel(1), the callback).
    Ask { strref: u32, limit: u32 },
    Create,
}

pub struct CreateScreen {
    pub bench: Bench,
    p: Panel,
    create_list: Entries,
    pub(crate) break_list: Entries,
    create_desc: TextBox,
    break_desc: TextBox,
    /// : the create view (true) or the break down view.
    create_view: bool,
    category: i32,
    filter: u32,
    ratio: f32,
    character: u32,
    sheet: Option<Sheet>,
    recipes: Vec<Recipe>,
    items: Vec<Item>,
    /// The message box the last call asked for, and what its OK does.
    message: Option<Message>,
    action: Option<Action>,
    /// Opened from the upgrade selection with its upgrade list skipped: Back closes both.
    pub exits_both: bool,
    /// The upgrade selection under it (Back returns there).
    pub from_selection: bool,
    /// The constructor's creature argument (the upgrade selection's character; 0x7f000000: the player list's head).
    pub character_arg: u32,
    /// : the 2da the upgrade selection named (ShowUpgradeScreen's sOverride2DA).
    pub override_2da: String,
    logged: String,
    last_row_click: Option<(usize, std::time::Instant)>,
    /// Locked recipe/item row index (persists across mouse movement toward Create / Break Down).
    locked: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartView {
    Create { shown: bool },
    Break,
}

pub fn start_view(buy_sell: Option<u8>) -> Option<StartView> {
    match buy_sell? {
        1 => Some(StartView::Create { shown: false }),
        2 => Some(StartView::Break),
        3 => Some(StartView::Create { shown: true }),
        _ => None,
    }
}

/// on a control: the key's hint before the text it shows now.
fn hint(w: &mut MemWorld<ResHost>, p: &Panel, tag: &str, key: u8) -> Res<()> {
    let Some(c) = p.get(tag) else { return Ok(()) };
    let class = p.class(c).unwrap_or(Class::Button);
    let t = match class {
        Class::Button | Class::Toggle => c + button::TEXT,
        _ => c + tsl_gui::obj::label::TEXT,
    };
    let s = w.r32(t + tsl_gui::obj::text::GUI_STRING)?;
    let now = w.string(s).map(|g| g.text).unwrap_or_default();
    gui_menu::set_text(w, p, tag, &create::hinted(key, &now))
}

/// The entry's name text colour, border and frame, and highlight borders (which the engine
/// runs before fills the entry; the count's own colours come from that fill).
fn paint(w: &mut MemWorld<ResHost>, e: u32, c: EntryColours) -> Res<()> {
    const FRAME: u32 = 0x1d4;
    const FRAME_HILIGHT: u32 = 0x24c;
    let colour = tsl_gui::obj::border::COLOR;
    for (part, rgb) in [(button::BORDER, c.border), (FRAME, c.border), (button::HILIGHT, c.highlight), (FRAME_HILIGHT, c.highlight)] {
        for (i, v) in rgb.iter().enumerate() {
            w.wf32(e + part + colour + 4 * i as u32, *v)?;
        }
    }
    gui_menu::set_default_color_at(w, e + button::TEXT + 0x18, c.text)
}

impl CreateScreen {
    pub fn new(w: &mut MemWorld<ResHost>, entry_vtable: u32, bench: Bench) -> Res<CreateScreen> {
        let gui = match bench {
            Bench::Components => "component_p",
            Bench::Chemicals => "chemical_p",
        };
        // The constructor's loads (workbench_lifted::loads: chemical_p's second LB_DESCRIPTIONINV load fills the same
        // control's slot again, so it is loaded once here).
        let loads: Vec<(&str, u32)> = flow::loads(layout_of(bench)).into_iter().map(|t| (t, 1)).collect();
        let p = gui_menu::build(w, gui, &loads)?;
        let shop = p.get("LB_SHOPITEMS").unwrap_or(0);
        let inv = p.get("LB_INVITEMS").unwrap_or(0);
        let create_desc = TextBox::like_proto(w, p.get("LB_DESCRIPTION").unwrap_or(0), None)?;
        let break_desc = TextBox { list: p.get("LB_DESCRIPTIONINV").unwrap_or(0), label: create_desc.label };
        for list in [shop, inv] {
            if list != 0 {
                // The constructor sets bit 5 of both lists' flags (the 0xa4 virtual with 1), and we set
                // SELECT_ON_LEFT_CLICK (bit 0) so passive hover never steals the selected row.
                let bits = 0x20 | tsl_gui::obj::listbox::SELECT_ON_LEFT_CLICK;
                w.wbits(list + tsl_gui::obj::listbox::FLAGS, bits, bits)?;
            }
        }
        if shop != 0 {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[shop, 0])?;
        }
        w.reset_scratch();
        // LB_DESCRIPTION's sound byte, and the highlight bit ( bit 2: the hover
        // no longer takes the panel's active control) cleared on Accept, Examine, Cancel and every category and filter
        // button (workbench_lifted's constructors).
        if let Some(d) = p.get("LB_DESCRIPTION") {
            w.w8(d + tsl_gui::obj::listbox::SOUND, 1)?;
        }
        let mut plain = vec!["BTN_Accept", "BTN_Examine", "BTN_Cancel"];
        plain.extend(flow::category_tags(layout_of(bench)));
        if bench == Bench::Components {
            plain.extend(flow::filter_tags());
        }
        for tag in plain {
            if let Some(c) = p.get(tag) {
                w.wbits(c + tsl_gui::obj::control::FLAGS, tsl_gui::obj::control::HIGHLIGHTS, 0)?;
            }
        }
        if bench == Bench::Chemicals {
            // CSWGuiCreateMedicalItem's constructor ends with (workbench_lifted::lab_ctor)
            // the workbench's Cancel gets its hint in virtual method (`opened`).
            hint(w, &p, "BTN_Cancel", create::HINT_CANCEL)?;
        }
        Ok(CreateScreen {
            bench,
            create_list: Entries::new(shop, entry_vtable),
            break_list: Entries::new(inv, entry_vtable),
            p,
            create_desc,
            break_desc,
            create_view: true,
            category: if bench == Bench::Components { 4 } else { 0 },
            filter: 0,
            ratio: 0.0,
            character: tsl_items::INVALID,
            sheet: None,
            recipes: Vec::new(),
            items: Vec::new(),
            message: None,
            action: None,
            exits_both: false,
            from_selection: false,
            character_arg: tsl_items::INVALID,
            override_2da: String::new(),
            logged: String::new(),
            last_row_click: None,
            locked: None,
        })
    }

    /// The category buttons by the category each chooses.
    fn category_tags(&self) -> Vec<&'static str> {
        flow::category_tags(layout_of(self.bench))
    }

    /// / : the description into the shown view's box, then LBL_RANALOG shown when the box
    /// overflows.
    fn description_box(&self, w: &mut MemWorld<ResHost>, text: &[u8]) -> Res<()> {
        let d = if self.create_view { &self.create_desc } else { &self.break_desc };
        d.set(w, text)?;
        let asked = if self.bench == Bench::Chemicals { self.create_desc.list } else { d.list };
        if asked != 0 {
            let over = w.tcall(F_LB_OVERFLOWS, asked, &[])? & 1 != 0;
            w.reset_scratch();
            gui_menu::set_visible(w, &self.p, "LBL_RANALOG", over)?;
        }
        Ok(())
    }

    /// / keys 0x2f and 0x30 (`right`): the create category steps (mod 5, the lab station's
    /// mod 4 in either view), the workbench's break down view steps the filter. C's signed remainder, as the game's
    /// `idiv` and the lab station's `and 0x80000003` with its fix-up (workbench_lifted::input).
    fn stepped(bench: Bench, create_view: bool, category: i32, filter: u32, right: bool) -> (i32, u32) {
        let d = if right { 1 } else { -1 };
        if bench == Bench::Components && !create_view {
            (category, (filter as i32).wrapping_add(d).wrapping_add(5).wrapping_rem(5) as u32)
        } else {
            let n = if bench == Bench::Components { 5 } else { 4 };
            (category.wrapping_add(d).wrapping_add(n).wrapping_rem(n), filter)
        }
    }

    fn who(&self) -> u32 {
        self.character
    }

    /// sound: GUI sound 0, unless the upgrade selection under it is skipped, when its own
    /// Back handler takes over; the lab station's plays none.
    fn cancel_sound(&self, w: &mut MemWorld<ResHost>) {
        if self.bench == Bench::Components && !(self.from_selection && self.exits_both) {
            play(w, 0);
        }
    }

    /// The create view's recipe list box (tests).
    #[cfg(test)]
    pub fn create_list_control(&self) -> u32 {
        self.create_list.list
    }

    /// The create view's description box text (tests).
    #[cfg(test)]
    pub fn create_description(&self, w: &mut MemWorld<ResHost>) -> Vec<u8> {
        let s = w.r32(self.create_desc.label + tsl_gui::obj::label::TEXT + tsl_gui::obj::text::GUI_STRING).unwrap_or(0);
        w.string(s).map(|g| g.text).unwrap_or_default()
    }

    fn colour_buttons(&self, w: &mut MemWorld<ResHost>) -> Res<()> {
        for (i, t) in self.category_tags().iter().enumerate() {
            let c = if i as i32 == self.category { gui_menu::HIGHLIGHT } else { ACCENT };
            gui_menu::set_default_color(w, &self.p, t, c)?;
        }
        if self.bench == Bench::Components {
            for (i, t) in create::BREAK_MODES.iter().enumerate() {
                let c = if i as u32 == self.filter { gui_menu::HIGHLIGHT } else { ACCENT };
                gui_menu::set_default_color(w, &self.p, t, c)?;
            }
        }
        Ok(())
    }

    fn show_stock(&self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let n = bench::stock(cx.runner, self.bench, self.who());
        gui_menu::set_text(w, &self.p, "LBL_CREDITS_VALUE", n.to_string().as_bytes())
    }

    fn entry(w: &mut MemWorld<ResHost>, cx: &mut Ctx, item: &Item) -> EntryItem {
        EntryItem { id: item.object.id.0, name: menu_data::item_name(&mut w.host, item, cx.player), icon: menu_data::item_icon(cx.runner, item), stack: item.stack_size, equipped: false, new: false, mark: 0 }
    }

    fn fill_create(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let Some(sheet) = self.sheet.take() else { return Ok(()) };
        let (recipes, aborted) = bench::recipes(cx.runner, self.bench, &sheet, self.category, self.who());
        self.sheet = Some(sheet);
        if aborted {
            // the engine returns at once: the list is not rebuilt.
            cx.log.push("create: a recipe cell is missing; the list stays as it was".into());
            return Ok(());
        }
        let entries: Vec<EntryItem> = recipes.iter().map(|r| Self::entry(w, cx, &r.item)).collect();
        self.create_list.set(w, &entries)?;
        for (e, r) in self.create_list.entries.clone().into_iter().zip(&recipes) {
            paint(w, e, recipe_colours(r.craftable))?;
        }
        self.recipes = recipes;
        self.select_first(w, true, entries.len())?;
        self.log_list(cx, "create", &entries);
        Ok(())
    }

    fn fill_break(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let who = self.who();
        let items = if self.bench == Bench::Components {
            let hp = bench::hit_points(cx.runner, who);
            let all: Vec<Item> = cx.runner.server.party.items.clone();
            let usable: std::collections::HashMap<u32, bool> = match hp {
                Some(hp) => all.iter().map(|i| (i.object.id.0, crate::gui_inventory::Inventory::activatable_for(w, cx, who, i, hp))).collect(),
                None => Default::default(),
            };
            let override_2da = self.override_2da.clone();
            bench::break_list_with(cx.runner, self.bench, self.filter, who, &override_2da, &|i| hp.map(|_| usable.get(&i.object.id.0).copied().unwrap_or(false)))
        } else {
            bench::break_list(cx.runner, self.bench, self.filter, who)
        };
        let entries: Vec<EntryItem> = items.iter().map(|i| Self::entry(w, cx, i)).collect();
        self.break_list.set(w, &entries)?;
        for e in self.break_list.entries.clone() {
            paint(w, e, break_colours())?;
        }
        self.items = items;
        self.select_first(w, false, entries.len())?;
        self.log_list(cx, "break", &entries);
        Ok(())
    }

    fn log_list(&mut self, cx: &mut Ctx, what: &str, entries: &[EntryItem]) {
        let names = entries.iter().take(6).map(|e| String::from_utf8_lossy(&e.name).into_owned()).collect::<Vec<_>>().join(" | ");
        let line = format!("create: {what} list, {} entries{}{}", entries.len(), if entries.is_empty() { "" } else { ": " }, names);
        if line != self.logged {
            cx.log.push(line.clone());
            self.logged = line;
        }
    }

    /// The end of (and of the break down lists): the list's first entry selected when the list shows
    /// else -1 and the texts of LBL_COST_VALUE, LBL_STOCK_VALUE and the description label emptied
    /// (workbench_lifted::list_done: LBL_RELATEDSKILL keeps its line, the box keeps the label and LBL_RANALOG stays).
    fn select_first(&mut self, w: &mut MemWorld<ResHost>, create: bool, count: usize) -> Res<()> {
        let list = if create { self.create_list.list } else { self.break_list.list };
        let showing = self.create_view == create;
        if !showing {
            return Ok(());
        }
        self.locked = None;
        if count == 0 {
            gui_menu::select(w, list, -1)?;
            self.sync_locked_highlight(w, None)?;
            for t in ["LBL_COST_VALUE", "LBL_STOCK_VALUE"] {
                gui_menu::set_text(w, &self.p, t, b"")?;
            }
            if self.create_desc.label != 0 {
                gui_menu::set_text_at(w, gui_menu::text_params(Class::Label, self.create_desc.label), b"")?;
            }
        } else {
            gui_menu::select(w, list, 0)?;
            self.sync_locked_highlight(w, Some(0))?;
        }
        Ok(())
    }

    fn active_index(&self, w: &mut MemWorld<ResHost>) -> Res<Option<usize>> {
        let len = if self.create_view { self.recipes.len() } else { self.items.len() };
        if let Some(i) = self.locked.filter(|&i| i < len) {
            return Ok(Some(i));
        }
        self.selected_index(w)
    }

    fn sync_locked_highlight(&self, w: &mut MemWorld<ResHost>, locked: Option<usize>) -> Res<()> {
        let entries = if self.create_view { &self.create_list.entries } else { &self.break_list.entries };
        for (idx, &ctrl) in entries.iter().enumerate() {
            let bit = if locked == Some(idx) { tsl_gui::obj::control::ACTIVE } else { 0 };
            w.wbits(ctrl + tsl_gui::obj::control::FLAGS, tsl_gui::obj::control::ACTIVE, bit)?;
        }
        Ok(())
    }

    fn layout(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let create_view = self.create_view;
        let p = &self.p;
        let v = |w: &mut MemWorld<ResHost>, t: &str, on: bool| gui_menu::set_visible(w, p, t, on);
        v(w, "LB_SHOPITEMS", create_view)?;
        v(w, "LB_INVITEMS", !create_view)?;
        v(w, "LB_DESCRIPTION", create_view)?;
        v(w, "LB_DESCRIPTIONINV", !create_view)?;
        v(w, "LBL_RELATEDSKILL", create_view)?;
        v(w, "LBL_BAR2", create_view)?;
        v(w, "LBL_BAR3", create_view)?;
        for t in self.category_tags() {
            v(w, t, create_view)?;
        }
        if self.bench == Bench::Components {
            for t in create::BREAK_MODES {
                v(w, t, !create_view)?;
            }
        }
        let s = create::view_strings(self.bench, create_view);
        gui_menu::set_strref(w, p, "LBL_TITLE", s.title)?;
        gui_menu::set_strref(w, p, "BTN_Accept", s.accept)?;
        gui_menu::set_strref(w, p, "BTN_Examine", s.examine)?;
        gui_menu::set_strref(w, p, "LBL_COST", s.cost)?;
        if create_view && self.bench == Bench::Components {
            gui_menu::set_text(w, p, "LBL_RELATEDSKILL", b"")?;
        }
        self.colour_buttons(w)?;
        let active_list = if create_view { self.create_list.list } else { self.break_list.list };
        if active_list != 0 {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[active_list, 0])?;
            w.reset_scratch();
        }
        hint(w, &self.p, "BTN_Accept", create::HINT_ACCEPT)?;
        hint(w, &self.p, "BTN_Examine", create::HINT_EXAMINE)
    }

    fn switch_view(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, create: bool) -> Res<()> {
        self.create_view = create;
        self.layout(w)?;
        if create { self.fill_create(w, cx)? } else { self.fill_break(w, cx)? }
        if let Some(i) = self.selected_index(w)? {
            self.describe(w, cx, i)?;
        }
        cx.log.push(format!("create: {} view", if create { "create" } else { "break down" }));
        w.reset_scratch();
        Ok(())
    }

    fn selected_index(&self, w: &mut MemWorld<ResHost>) -> Res<Option<usize>> {
        let list = if self.create_view { self.create_list.list } else { self.break_list.list };
        Ok(gui_menu::selected(w, list)?.map(|x| x.0))
    }

    /// : what the labels and the description say of the focused entry.
    fn describe(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        if self.create_view {
            let Some(r) = self.recipes.get(index).cloned() else { return Ok(()) };
            let value = self.bench.value(r.item.cost(1.0));
            gui_menu::set_text(w, &self.p, "LBL_COST_VALUE", value.to_string().as_bytes())?;
            // The entry's row: a missing GetINTEntry cell ends the function after the cost, leaving the
            // other labels as they were (workbench_lifted::describe). An entry no row matched keeps whatever
            // held in the engine; here it ends the same way.
            if r.row.is_none() {
                return Ok(());
            }
            // "<skill name> (<rank>)": the player creature's GetSkillRank(base_skill, 0, 0), -1 without one.
            let skill_name = {
                let strref = cx.tables.int(&w.host, "skills", i32::from(r.skill), "name").unwrap_or(0) as u32;
                menu_data::gui_string(&w.host, strref)
            };
            let rank = if cx.runner.creature_of(self.who()).is_some() { i32::from(bench::skill_rank(cx.runner, self.who(), r.skill)) } else { -1 };
            gui_menu::set_text(w, &self.p, "LBL_RELATEDSKILL", &create::skill_line(&skill_name, rank))?;
            gui_menu::set_color(w, &self.p, "LBL_RELATEDSKILL", if r.craftable { ACCENT } else { TOO_LOW })?;
            self.show_stock_label(w, cx, &r.item)?;
            let description = self.description(w, cx, &r.item);
            let label = menu_data::gui_string(&w.host, create::REQUIREMENT_LABEL);
            let text = create::requirement_text(&label, &skill_name, r.need, &description);
            self.description_box(w, &text)?;
        } else {
            let Some(item) = self.items.get(index).cloned() else { return Ok(()) };
            let q = bench::quote_break(cx.runner, self.bench, self.who(), &item);
            gui_menu::set_text(w, &self.p, "LBL_COST_VALUE", q.pays.to_string().as_bytes())?;
            self.show_stock_label(w, cx, &item)?;
            let text = self.description(w, cx, &item);
            self.description_box(w, &text)?;
        }
        w.reset_scratch();
        Ok(())
    }

    /// text of the entry's item: the workbench's with the talk table's tokens parsed (
    /// ParseStr), the lab station's as the item gives it.
    fn description(&self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, item: &Item) -> Vec<u8> {
        match self.bench {
            Bench::Components => menu_data::examine(&mut w.host, cx.tables, cx.runner, item, cx.player),
            Bench::Chemicals => menu_data::examine_unparsed(&mut w.host, cx.tables, cx.runner, item),
        }
    }

    fn show_stock_label(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, item: &Item) -> Res<()> {
        let held = bench::held_in_repository(cx.runner, item);
        let worn = bench::worn_copies(cx.runner, item);
        let label = create::stock_label(self.create_view, true, item.flags & 4 != 0, item.stack_size, held, worn);
        match label {
            create::StockLabel::Strref(s) => gui_menu::set_strref(w, &self.p, "LBL_STOCK_VALUE", s),
            create::StockLabel::Number(n) => gui_menu::set_text(w, &self.p, "LBL_STOCK_VALUE", n.to_string().as_bytes()),
        }
    }

    /// A message box over the screen (SetAllowCancel, the text, SetCallback, AddPanel(box, 1, 1)); the
    /// host puts it up and tells `answered`.
    fn ask(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, strref: u32, limit: Option<u32>, action: Option<Action>) {
        let mut text = menu_data::gui_string(&w.host, strref);
        if let Some(n) = limit {
            text = create::with_token(&text, n);
        }
        cx.log.push(format!("create: message: {}", String::from_utf8_lossy(&text)));
        self.message = Some(Message { text, cancel: limit.is_some(), token: if action.is_some() { TOKEN_QUESTION } else { 0 } });
        self.action = action;
    }

    fn break_clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        // / first: GUI sound 0 when the entry's last event is 0x2d.
        if let Some(&e) = self.break_list.entries.get(index)
            && w.r32(e + tsl_gui::obj::control::LAST_EVENT)? == 0x2d
        {
            play(w, 0);
        }
        let Some(item) = self.items.get(index).cloned() else { return Ok(()) };
        if self.bench == Bench::Components && item.upgrade_slots.iter().any(|&s| (s as i32) >= 0) {
            self.ask(w, cx, create::message::HAS_UPGRADES, None, None);
            return Ok(());
        }
        let q = bench::quote_break(cx.runner, self.bench, self.who(), &item);
        if q.at_once {
            return self.do_break(w, cx, item.object.id.0);
        }
        let limit = self.bench.break_limit(bench::level(cx.runner, self.who()));
        self.ask(w, cx, self.bench.confirm_break_message(), Some(limit), Some(Action::Break(item.object.id.0)));
        Ok(())
    }

    fn do_break(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, id: u32) -> Res<()> {
        let was = self.active_index(w)?.unwrap_or(0);
        play(w, 0xb);
        let Some(pays) = bench::break_down(cx.runner, self.bench, self.who(), id) else { return Ok(()) };
        cx.log.push(format!("create: broke an item down for {pays}; {} now {}", if self.bench == Bench::Components { "components" } else { "chemicals" }, bench::stock(cx.runner, self.bench, self.who())));
        self.fill_break(w, cx)?;
        let last = self.items.len().saturating_sub(1);
        if !self.items.is_empty() {
            let next = was.min(last);
            gui_menu::select(w, self.break_list.list, next as i32)?;
            self.sync_locked_highlight(w, Some(next))?;
        }
        self.show_stock(w, cx)?;
        if let Some(i) = self.active_index(w)? {
            self.describe(w, cx, i)?;
        }
        Ok(())
    }

    fn create_clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        let Some(r) = self.recipes.get(index).cloned() else { return Ok(()) };
        play(w, 0);
        let value = self.bench.value(r.item.cost(1.0));
        let stock = bench::stock(cx.runner, self.bench, self.who());
        match Self::decide(self.bench, r.craftable, stock, value, bench::level(cx.runner, self.who())) {
            Decision::Notice(strref) => self.ask(w, cx, strref, None, None),
            Decision::Ask { strref, limit } => self.ask(w, cx, strref, Some(limit), Some(Action::Create(index))),
            Decision::Create => return self.do_create(w, cx, index),
        }
        Ok(())
    }

    /// What / decide for a recipe (workbench_lifted::create_accept): a recipe the rank does
    /// not reach the notice 0x1c644; a stock below the value (an unsigned compare, `jb`) the short notice; a value above
    /// the limit (the player creature's GetLevel(0) times 50, 50 without one) the question with the limit; else the
    /// creation.
    fn decide(bench: Bench, craftable: bool, stock: i32, value: u32, level: Option<u8>) -> Decision {
        if !craftable {
            return Decision::Notice(create::message::SKILL_TOO_LOW);
        }
        if (stock as u32) < value {
            return Decision::Notice(bench.short_message());
        }
        let limit = bench.create_limit(level);
        if value <= limit { Decision::Create } else { Decision::Ask { strref: bench.confirm_create_message(), limit } }
    }

    fn do_create(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        let Some(r) = self.recipes.get(index).cloned() else { return Ok(()) };
        play(w, 9);
        let made = bench::create_item(cx.runner, self.bench, self.who(), &r);
        cx.log.push(format!("create: made {} ({}); stock now {}", String::from_utf8_lossy(&r.template), if made.is_some() { "in the inventory" } else { "failed" }, bench::stock(cx.runner, self.bench, self.who())));
        self.show_stock(w, cx)?;
        if let Some(i) = self.selected_index(w)? {
            self.describe(w, cx, i)?;
        }
        Ok(())
    }

    fn accept(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<Act> {
        if let Some(i) = self.active_index(w)? {
            if self.create_view { self.create_clicked(w, cx, i)? } else { self.break_clicked(w, cx, i)? }
        }
        Ok(Act::Done)
    }

    fn step(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, right: bool) -> Res<()> {
        (self.category, self.filter) = Self::stepped(self.bench, self.create_view, self.category, self.filter, right);
        if self.bench == Bench::Components && !self.create_view {
            self.colour_buttons(w)?;
            self.fill_break(w, cx)?;
        } else {
            self.colour_buttons(w)?;
            self.fill_create(w, cx)?;
        }
        if let Some(i) = self.selected_index(w)? {
            self.describe(w, cx, i)?;
        }
        Ok(())
    }
}

impl Screen for CreateScreen {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn take_message(&mut self) -> Option<Message> {
        self.message.take()
    }

    /// The message box's callback: the break
    /// down or the creation the question was about. A Cancel, or a notice's OK, does nothing.
    fn answered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, token: u32, ok: bool) -> Res<Act> {
        let action = self.action.take();
        if token == TOKEN_QUESTION
            && ok
            && let Some(action) = action
        {
            match action {
                Action::Break(id) => self.do_break(w, cx, id)?,
                Action::Create(i) => self.do_create(w, cx, i)?,
            }
        }
        Ok(Act::Done)
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        // The constructor's creature: the argument, or (0x7f000000) the player list's head.
        let chosen = self.character_arg;
        self.character = if chosen != tsl_items::INVALID && cx.runner.creature_of(chosen).is_some() { chosen } else { cx.runner.server.party.controlled_creature() };
        self.ratio = create::skill_ratio(bench::skill_rank(cx.runner, self.character, self.bench.skill()));
        self.sheet = bench::recipe_sheet(cx.runner, self.bench, &self.override_2da);
        self.create_view = true;
        self.message = None;
        self.action = None;
        self.last_row_click = None;
        self.locked = None;
        // virtual method: with the category 4 (the workbench) or 0.
        self.category = if self.bench == Bench::Components { 4 } else { 0 };
        self.filter = 0;
        // virtual method: a negative stock is set to 0.
        if bench::stock(cx.runner, self.bench, self.character) < 0 {
            bench::set_stock(cx.runner, self.bench, self.character, 0);
        }
        // The Back button's label: the cancel label when the upgrade selection under it is skipped (0x62e), and its
        // key hint, which only the workbench's virtual method sets.
        if self.bench == Bench::Components {
            gui_menu::set_strref(w, &self.p, "BTN_Cancel", if self.exits_both { 0x62e } else { 0xdb })?;
            hint(w, &self.p, "BTN_Cancel", create::HINT_CANCEL)?;
        }
        self.colour_buttons(w)?;
        // / : the start view of the store the never-written field names (none: nothing).
        match start_view(None) {
            Some(StartView::Break) => self.create_view = false,
            Some(StartView::Create { .. }) => self.create_view = true,
            None => {}
        }
        self.show_stock(w, cx)?;
        self.create_view = true;
        self.fill_create(w, cx)?;
        self.layout(w)?;
        if let Some(i) = self.selected_index(w)? {
            self.describe(w, cx, i)?;
        }
        let name = if self.bench == Bench::Components { "workbench" } else { "lab station" };
        cx.log.push(format!("create: the {name} open (ratio {:.2}, stock {})", self.ratio, bench::stock(cx.runner, self.bench, self.character)));
        w.reset_scratch();
        Ok(())
    }

    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            0x28 | 0x2e | gui_menu::EV_ESCAPE => {
                // : GUI sound 0 and the panel popped, the upgrade selection under it closed too
                // (its virtual method with (0x28, 1)) when its upgrade list was skipped. is only
                // (the gate), with no sound.
                self.cancel_sound(w);
                Ok(Act::Close)
            }
            gui_menu::EV_ACCEPT => {
                self.last_row_click = None;
                self.accept(w, cx)
            }
            0x29 => {
                play(w, 0);
                let create = !self.create_view;
                self.switch_view(w, cx, create)?;
                Ok(Act::Done)
            }
            0x2f | 0x30 | gui_menu::EV_LEFT | gui_menu::EV_RIGHT => {
                let right = event == 0x30 || event == gui_menu::EV_RIGHT;
                self.step(w, cx, right)?;
                Ok(Act::Done)
            }
            0x39 | 0x3a => {
                let up_or_down = create::list_key(event).unwrap_or(event);
                let desc = if self.create_view { self.create_desc.list } else { self.break_desc.list };
                if desc != 0 {
                    w.vcall(desc, 0x3c, &[up_or_down, 1])?;
                    w.reset_scratch();
                }
                Ok(Act::Done)
            }
            gui_menu::EV_UP | gui_menu::EV_DOWN => {
                w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.p.panel, &[event, 1])?;
                w.reset_scratch();
                if let Some(i) = self.selected_index(w)? {
                    self.locked = Some(i);
                    self.sync_locked_highlight(w, Some(i))?;
                    self.describe(w, cx, i)?;
                }
                Ok(Act::Done)
            }
            gui_menu::EV_WHEEL_UP | gui_menu::EV_WHEEL_DOWN => {
                let hover = w.r32(w.manager + tsl_gui::obj::manager::HOVER).unwrap_or(0);
                let (list, desc_box) = if self.create_view {
                    (self.create_list.list, &self.create_desc)
                } else {
                    (self.break_list.list, &self.break_desc)
                };
                let target = if hover == desc_box.list || hover == desc_box.label {
                    desc_box.list
                } else {
                    list
                };
                if target != 0 {
                    let _ = w.vcall(target, 0x3c, &[event, 1]);
                    w.reset_scratch();
                }
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        match tag.as_str() {
            "BTN_Cancel" => {
                self.cancel_sound(w);
                return Ok(Act::Close);
            }
            "BTN_Examine" => {
                play(w, 0);
                self.last_row_click = None;
                let create = !self.create_view;
                self.switch_view(w, cx, create)?;
                return Ok(Act::Done);
            }
            "BTN_Accept" => {
                self.last_row_click = None;
                return self.accept(w, cx);
            }
            "LB_SHOPITEMS" | "LB_INVITEMS" => return Ok(Act::Done),
            _ => {}
        }
        if let Some(i) = self.category_tags().iter().position(|t| *t == tag) {
            // : only in the create view.
            if self.create_view {
                self.category = i as i32;
                self.colour_buttons(w)?;
                self.fill_create(w, cx)?;
                if let Some(i) = self.selected_index(w)? {
                    self.describe(w, cx, i)?;
                }
            }
            return Ok(Act::Done);
        }
        if self.bench == Bench::Components
            && let Some(i) = create::BREAK_MODES.iter().position(|t| *t == tag)
        {
            // : only in the break down view.
            if !self.create_view {
                self.filter = i as u32;
                self.colour_buttons(w)?;
                self.fill_break(w, cx)?;
                if let Some(i) = self.selected_index(w)? {
                    self.describe(w, cx, i)?;
                }
            }
            return Ok(Act::Done);
        }
        let (list, create) = if self.create_view { (self.create_list.list, true) } else { (self.break_list.list, false) };
        let index = if create { self.create_list.index_of(c) } else { self.break_list.index_of(c) };
        if let Some(i) = index {
            let now = std::time::Instant::now();
            let double_click = self
                .last_row_click
                .is_some_and(|(prev, at)| prev == i && now.duration_since(at) <= std::time::Duration::from_millis(450));
            self.locked = Some(i);
            gui_menu::select(w, list, i as i32)?;
            self.sync_locked_highlight(w, Some(i))?;
            self.describe(w, cx, i)?;
            if double_click {
                self.last_row_click = None;
                return if create { self.create_clicked(w, cx, i).map(|_| Act::Done) } else { self.break_clicked(w, cx, i).map(|_| Act::Done) };
            }
            self.last_row_click = Some((i, now));
            play(w, 0);
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _c: u32) -> Res<()> {
        // Click-to-select only: passive hover never switches the selected recipe/item or description.
        let keep = self.active_index(w)?;
        self.sync_locked_highlight(w, keep)?;
        Ok(())
    }

    fn left(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _c: u32) -> Res<()> {
        if let Some(i) = self.active_index(w)? {
            let list = if self.create_view { self.create_list.list } else { self.break_list.list };
            gui_menu::select(w, list, i as i32)?;
            self.sync_locked_highlight(w, Some(i))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_items::create::Cells;
    use tsl_net::client::world_host::WorldHost;

    #[test]
    fn the_panels_load_in_the_constructors_order() {
        let comp = flow::loads(&flow::WORKBENCH);
        assert_eq!((comp[0], comp[7], comp[12], comp[28]), ("LB_SHOPITEMS", "BTN_CREATE_ARMOR", "BTN_BREAK_ALL", "LBL_STOCK_VALUE"));
        assert_eq!(comp.last(), Some(&"LBL_RANALOG"));
        let chem = flow::loads(&flow::LAB);
        assert_eq!(chem[14], "BTN_CREATE_HEALTH");
        assert_eq!(chem.last(), Some(&"LBL_RANALOG"));
        assert_eq!(flow::category_tags(&flow::WORKBENCH).len(), 5);
        assert_eq!(flow::category_tags(&flow::LAB).len(), 4);
        assert_eq!(flow::filter_tags(), create::BREAK_MODES);
    }

    #[test]
    fn the_colours_match_flow_globals() {
        let rgb = |g: u32| tsl_render::gui_colours::by_global(g).unwrap_or_else(|| panic!("{g:#x}"));
        for (c, globals) in [(recipe_colours(false), flow::LOCKED_COLOURS), (recipe_colours(true), flow::CRAFTABLE_COLOURS), (break_colours(), flow::BREAK_COLOURS)] {
            assert_eq!([c.border, c.text, c.highlight], [rgb(globals[0]), rgb(globals[1]), rgb(globals[2])], "{globals:x?}");
        }
        assert_eq!((gui_menu::HIGHLIGHT, ACCENT, ACCENT_DARK, LOCKED, TOO_LOW), (rgb(flow::CHOSEN), rgb(flow::ACCENT), rgb(flow::ACCENT_DARK), rgb(flow::LOCKED), rgb(flow::RED)));
    }

    /// / (workbench_lifted::create_accept over a recording) against `decide`, for both
    /// benches over craftable or not, stocks and values about the limit (the stock's unsigned compare included)
    /// levels and no player creature.
    #[test]
    fn accept_on_a_recipe_decides_as_the_flow() {
        use tsl_net::client::world_host::{APP_MANAGER, Arg, Recording, VIRTUAL};
        let (p, e, item, creature) = (0x10_0000u32, 0x51_0000u32, 0x88_0000u32, 0x30_0000u32);
        let mut compared = 0;
        for (l, bench) in [(&flow::WORKBENCH, Bench::Components), (&flow::LAB, Bench::Chemicals)] {
            for craftable in [false, true] {
                for stock in [0u32, 49, 50, 51, 150, 151, 1000, 0xffff_ffff] {
                    for value in [1u32, 49, 50, 51, 150, 151, 1000] {
                        for level in [None, Some(1u32), Some(3), Some(0x105)] {
                            let mut r = Recording::new();
                            r.poke(APP_MANAGER, 0x1000);
                            r.poke(0x1004, 0x1100);
                            r.poke(0x1008, 0x1200);
                            r.poke(e + 0x50, 1);
                            r.poke(e + 0x4c, 0x27);
                            r.poke(e + 0x3b4, u32::from(craftable));
                            r.answer(flow::callee::IN_GAME_GUI, &[0x2000]);
                            r.poke(0x2000 + 0xa0, 0x3000);
                            r.answer(flow::callee::ITEM_BY_ID, &[item]);
                            r.answer(l.value, &[value]);
                            r.poke(p + l.stock, stock);
                            match level {
                                Some(lv) => {
                                    r.answer(flow::callee::CREATURE_BY_ID, &[creature]);
                                    r.poke(creature + 0x1198, 0x31_0000);
                                    r.answer(flow::callee::LEVEL, &[lv]);
                                }
                                None => r.answer(flow::callee::CREATURE_BY_ID, &[0]),
                            }
                            flow::create_accept(&mut r, l, p, e);
                            let int = |a: &Arg| if let Arg::Int(v) = a { *v } else { panic!("{a:?}") };
                            let call = |f: u32| r.calls.iter().find(|c| c.0 == f).map(|c| c.2.clone());
                            let got = if call(l.create_f).is_some() {
                                Decision::Create
                            } else if let Some(a) = call(VIRTUAL | 0x70) {
                                Decision::Notice(int(&a[0]))
                            } else {
                                let token = call(flow::callee::CUSTOM_TOKEN).expect("the question's token");
                                let limit = if let Arg::Text(t) = &token[1] { String::from_utf8_lossy(t).parse().unwrap() } else { panic!() };
                                Decision::Ask { strref: int(&call(flow::callee::TOKEN_STRING).expect("the question")[1]), limit }
                            };
                            let want = CreateScreen::decide(bench, craftable, stock as i32, value, level.map(|v| v as u8));
                            assert_eq!(got, want, "{bench:?} craftable {craftable}, stock {stock:#x}, value {value}, level {level:?}");
                            compared += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(compared, 2 * 2 * 8 * 7 * 4);
    }

    /// The keys 0x2f and 0x30 (workbench_lifted::input over a recording) against `stepped`, both views, categories and
    /// filters in and out of range.
    #[test]
    fn the_keys_step_as_the_flow() {
        use tsl_net::client::world_host::Recording;
        let p = 0x10_0000u32;
        for (l, bench) in [(&flow::WORKBENCH, Bench::Components), (&flow::LAB, Bench::Chemicals)] {
            for create_view in [false, true] {
                for value in [-7i32, -5, -1, 0, 1, 3, 4, 5, 9, i32::MIN, i32::MAX] {
                    for right in [false, true] {
                        let mut r = Recording::new();
                        r.poke(p + l.view, u32::from(create_view));
                        r.poke(p + l.category, value as u32);
                        r.poke(p + 0x3ee8, value as u32);
                        flow::input(&mut r, l, p, if right { 0x30 } else { 0x2f }, 1);
                        let (category, filter) = CreateScreen::stepped(bench, create_view, value, value as u32, right);
                        let what = format!("{bench:?} create {create_view}, {value}, right {right}");
                        assert_eq!(r.read(p + l.category) as i32, category, "{what}");
                        if !l.lab {
                            assert_eq!(r.read(p + 0x3ee8), filter, "{what}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_category_and_filter_wrap() {
        // : (v + 5 + (key!= 0x2f) * 2 - 1) % 5, and the lab station's mask-3 arithmetic
        // (v + 3 + (key!= 0x2f) * 2) mod 4.
        let comp = |v: i32, right: bool| (v + 5 + if right { 1 } else { -1 }) % 5;
        assert_eq!((0..5).map(|v| comp(v, true)).collect::<Vec<_>>(), [1, 2, 3, 4, 0]);
        assert_eq!((0..5).map(|v| comp(v, false)).collect::<Vec<_>>(), [4, 0, 1, 2, 3]);
        let chem = |v: i32, right: bool| (v + 4 + if right { 1 } else { -1 }) % 4;
        assert_eq!((0..4).map(|v| chem(v, true)).collect::<Vec<_>>(), [1, 2, 3, 0]);
        assert_eq!((0..4).map(|v| chem(v, false)).collect::<Vec<_>>(), [3, 0, 1, 2]);
    }

    #[test]
    fn the_colours_are_expected_globals() {
        // The static initializers: = (0, 0x3f28f5c3, 0x3f7ae148), = (0, 0x3ea8f5c3, 0x3f000000)
        // = (0x3ecccccd, 0x3ecccccd, 0x3e99999a) (engine reference notes).
        assert_eq!(ACCENT.map(f32::to_bits), [0, 0x3f28_f5c3, 0x3f7a_e148]);
        assert_eq!(ACCENT_DARK.map(f32::to_bits), [0, 0x3ea8_f5c3, 0x3f00_0000]);
        assert_eq!(LOCKED.map(f32::to_bits), [0x3ecc_cccd, 0x3ecc_cccd, 0x3e99_999a]);
        let locked = recipe_colours(false);
        assert_eq!((locked.border, locked.text, locked.highlight), (LOCKED, LOCKED, gui_menu::HIGHLIGHT));
        let open = recipe_colours(true);
        assert_eq!((open.border, open.text, open.highlight), (ACCENT_DARK, ACCENT, ACCENT));
        let brk = break_colours();
        assert_eq!((brk.border, brk.text, brk.highlight), (ACCENT_DARK, ACCENT, gui_menu::HIGHLIGHT));
        // The skill line: where the rank reaches the recipe, (the red) where it does not.
        assert_eq!(TOO_LOW, [0.74, 0.11, 0.0]);
    }

    type Bed = (MemWorld<ResHost>, tsl_sim::script::Runner, crate::gui_dialog::Player, crate::gui_trade::Trade);

    fn bed() -> Option<Bed> {
        let game = tsl_render::steam_install()?;
        let save = std::path::Path::new("__REDEMPTION_TEST_SAVES__/301NAR-party");
        if !save.is_dir() {
            return None;
        }
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("the GUI's world");
        let mut runner = menu_data::runner_for_save(&game, save).expect("the save's simulation");
        let player = menu_data::player_of(&mut runner);
        let trade = crate::gui_trade::Trade::new(&mut w).expect("the host");
        Some((w, runner, player, trade))
    }

    fn set_level(runner: &mut tsl_sim::script::Runner, who: u32, level: u8) {
        if let Some(tsl_sim::area::Thing::Creature(c)) = runner.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(who))) {
            c.data.stats.rules.classes[0].level = level;
            c.data.stats.rules.class_count = 1;
        }
    }

    /// The text a control shows now (a button's or a label's CSWGuiTextParams string).
    fn shown(w: &mut MemWorld<ResHost>, trade: &crate::gui_trade::Trade, tag: &str) -> Vec<u8> {
        let (class, c) = trade.controls().iter().find(|t| t.0.eq_ignore_ascii_case(tag)).map(|t| (t.1, t.2)).expect("the control");
        let base = match class {
            Class::Button | Class::Toggle => c + button::TEXT,
            _ => c + tsl_gui::obj::label::TEXT,
        };
        let s = w.r32(base + tsl_gui::obj::text::GUI_STRING).unwrap();
        w.string(s).map(|g| g.text).unwrap_or_default()
    }

    /// / : a store's BuySellFlag 1 the create view with the two controls hidden, 2 the break
    /// down view, 3 the create view with them shown, else nothing.
    #[test]
    fn the_start_view_follows_the_stores_flag() {
        assert_eq!(super::start_view(Some(1)), Some(super::StartView::Create { shown: false }));
        assert_eq!(super::start_view(Some(2)), Some(super::StartView::Break));
        assert_eq!(super::start_view(Some(3)), Some(super::StartView::Create { shown: true }));
        assert_eq!(super::start_view(Some(0)), None);
        assert_eq!(super::start_view(None), None);
    }


    #[test]
    fn the_lab_station_views_show_expected_bytes() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        trade.open_medical(&mut w, &mut runner, &player).expect("opened");
        let check = |w: &mut MemWorld<ResHost>, trade: &crate::gui_trade::Trade, create: bool| {
            let p = &trade.medical_screen().p;
            let on = |w: &mut MemWorld<ResHost>, t: &str| w.r32(p.get(t).unwrap_or_else(|| panic!("{t}")) + tsl_gui::obj::control::FLAGS).unwrap() & tsl_gui::obj::control::VISIBLE != 0;
            for (t, in_create) in [("LB_INVITEMS", false), ("LB_SHOPITEMS", true), ("LBL_RELATEDSKILL", true), ("LB_DESCRIPTION", true), ("LB_DESCRIPTIONINV", false), ("BTN_CREATE_HEALTH", true), ("BTN_CREATE_STIMS", true), ("BTN_CREATE_MINES", true), ("BTN_CREATE_GRENADES", true), ("LBL_BAR2", true), ("LBL_BAR3", true)] {
                assert_eq!(on(w, t), in_create == create, "{t} in the {} view", if create { "create" } else { "break down" });
            }
        };
        check(&mut w, &trade, true);
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_Examine").unwrap());
        check(&mut w, &trade, false);
    }

    /// The screens against what the standalone constructors build (the 301NAR-party save): the controls are the loads in
    /// their order (a tag the.gui lacks is not made); both views' boxes hold the one description label, made like
    /// LB_DESCRIPTION's proto item (its x, y and width); the lab station's Cancel carries the constructor's 'b' hint
    /// its category buttons choose the group of their slot (BTN_CREATE_GRENADES chemicalcreate.2da's group 3, the
    /// grenades; BTN_CREATE_MINES group 2, the trap kits) and the chosen one takes the highlight.
    #[test]
    fn the_screens_carry_what_flow_build() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        for bench in [Bench::Components, Bench::Chemicals] {
            let s = CreateScreen::new(&mut w, 0, bench).expect("built");
            let loads = flow::loads(layout_of(bench));
            let tags: Vec<&str> = s.p.controls.iter().map(|c| c.0.as_str()).collect();
            let present: Vec<&str> = loads.iter().copied().filter(|t| tags.contains(t)).collect();
            assert_eq!(tags, present, "{bench:?}: the controls are the constructor's loads in order");
            assert!(tags.len() + 2 >= loads.len(), "{bench:?}: {tags:?}");
            assert_eq!(s.break_desc.label, s.create_desc.label, "{bench:?}: one description label");
            // InitializeLike with the proto's own extent: the label's extent is the proto's until the box places it.
            let proto = w.r32(s.create_desc.list + tsl_gui::obj::listbox::PROTO).unwrap();
            for i in 0..4 {
                assert_eq!(w.r32(s.create_desc.label + 4 + 4 * i).unwrap(), w.r32(proto + 4 + 4 * i).unwrap(), "{bench:?}: the label's extent {i} is the proto's");
            }
            // The standalone constructor over a recording whose loaded controls' flags start all set: the controls whose
            // highlight bit it clears, and the list whose sound byte it sets, are so in the viewer's screen.
            let mut r = tsl_net::client::world_host::Recording::new();
            let at = 0x10_0000u32;
            let offsets: Vec<(u32, &str)> = (if bench == Bench::Components { &flow::COMPONENT_LOADS[..] } else { &flow::CHEMICAL_LOADS[..] }).to_vec();
            for &(o, _) in &offsets {
                r.poke(at + o + tsl_gui::obj::control::FLAGS, u32::MAX);
            }
            r.answer(flow::callee::CREATURE_BY_ID, &[0x30_0000]);
            if bench == Bench::Components { flow::workbench_ctor(&mut r, at, 0x5000, 0x22) } else { flow::lab_ctor(&mut r, at, 0x5000, tsl_items::INVALID) };
            let mut cleared = 0;
            for &(o, tag) in &offsets {
                let flags = r.read(at + o + tsl_gui::obj::control::FLAGS);
                if flags & tsl_gui::obj::control::HIGHLIGHTS == 0 {
                    let c = s.p.get(tag).unwrap_or_else(|| panic!("{tag}"));
                    assert_eq!(w.r32(c + tsl_gui::obj::control::FLAGS).unwrap() & tsl_gui::obj::control::HIGHLIGHTS, 0, "{bench:?}: {tag}'s highlight bit");
                    cleared += 1;
                }
                if r.stores.iter().any(|&(a, v, n)| a == at + o + tsl_gui::obj::listbox::SOUND && n == 1 && v == 1) {
                    assert_eq!(w.r8(s.p.get(tag).unwrap() + tsl_gui::obj::listbox::SOUND).unwrap(), 1, "{bench:?}: {tag}'s sound byte");
                }
            }
            assert_eq!(cleared, if bench == Bench::Components { 13 } else { 7 }, "{bench:?}: Accept, Examine, Cancel and the buttons");
        }
        trade.open_medical(&mut w, &mut runner, &player).expect("the lab station");
        assert!(shown(&mut w, &trade, "BTN_Cancel").starts_with(create::key_hint(create::HINT_CANCEL)), "{:?}", String::from_utf8_lossy(&shown(&mut w, &trade, "BTN_Cancel")));
        let sheet = tsl_sim::bench::load_sheet(&runner, Bench::Chemicals).expect("chemicalcreate.2da");
        let bits = |c: [f32; 3]| c.map(f32::to_bits);
        for (tag, group) in [("BTN_CREATE_GRENADES", 3), ("BTN_CREATE_MINES", 2), ("BTN_CREATE_STIMS", 1), ("BTN_CREATE_HEALTH", 0)] {
            assert!(trade.click_tag(&mut w, &mut runner, &player, tag).unwrap());
            assert_eq!(default_colour(&mut w, &trade, tag), bits(gui_menu::HIGHLIGHT), "{tag} chosen");
            let recipes = &trade.medical_screen().recipes;
            assert!(!recipes.is_empty(), "{tag}: the party's Treat Injury lists something");
            for r in recipes {
                let row = (0..sheet.rows()).find(|&row| sheet.assigned(row, "label") == r.template).expect("the template's row");
                assert_eq!(sheet.int_out(row, "group", -1), group, "{tag}: {}", String::from_utf8_lossy(&r.template));
            }
        }
    }

    #[test]
    fn an_entry_accepted_by_0x2d_plays_sound_0() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        w.load_gui_sounds(&[true; 12]).expect("sounds");
        trade.open_create(&mut w, &mut runner, &player).expect("opened");
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_Examine").unwrap());
        let screen = trade.create_screen();
        let Some(&e) = screen.break_list.entries.first() else { return };
        w.w32(e + tsl_gui::obj::control::LAST_EVENT, 0x2d).unwrap();
        w.take_gui_sounds();
        trade.with_screen(&mut w, &mut runner, &player, |s, w, cx| s.clicked(w, cx, e)).expect("accept");
        assert_eq!(w.take_gui_sounds().first(), Some(&0));
    }

    /// The benches over the 301NAR-party save (skipped without the install and the save): the lists
    /// and the stock follow tsl-sim's bench.rs, a break down pays the yield and a creation costs the
    /// recipe's value; the lab station opens too.
    #[test]
    fn the_benches_break_down_and_create_over_the_party() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        let who = runner.server.party.controlled_creature();
        trade.open_create(&mut w, &mut runner, &player).expect("opened");
        assert_eq!(trade.current, Some(crate::gui_trade::Which::Create));
        let log = trade.take_log().join("\n");
        assert!(log.contains("create list") && log.contains("the workbench open"), "{log}");
        // Break down view, the weapons filter: the first weapon pays its yield.
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_Examine").unwrap());
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_BREAK_WEAPONS").unwrap());
        let weapons = tsl_sim::bench::break_list(&mut runner, Bench::Components, 1, who);
        assert!(!weapons.is_empty());
        let first = weapons[0].clone();
        let before = tsl_sim::bench::stock(&runner, Bench::Components, who);
        let q = tsl_sim::bench::quote_break(&mut runner, Bench::Components, who, &first);
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_Accept").unwrap());
        let log = trade.take_log().join("\n");
        if q.at_once && first.upgrade_slots.iter().all(|&s| (s as i32) < 0) {
            assert_eq!(tsl_sim::bench::stock(&runner, Bench::Components, who), before + q.pays, "{log}");
        } else {
            // A question (or the upgrades message) instead: nothing paid until it is answered.
            assert_eq!(tsl_sim::bench::stock(&runner, Bench::Components, who), before, "{log}");
            assert!(log.contains("message"), "{log}");
            assert!(trade.modal_up(), "the game's CSWGuiMessageBox is up over the screen");
            trade.input(&mut w, &mut runner, &player, 0x28).unwrap();
        }
        // Back to the create view, then out.
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_Examine").unwrap());
        trade.input(&mut w, &mut runner, &player, gui_menu::EV_ESCAPE).unwrap();
        assert!(!trade.is_open());
        trade.open_medical(&mut w, &mut runner, &player).expect("the lab station");
        assert_eq!(trade.current, Some(crate::gui_trade::Which::Medical));
        let log = trade.take_log().join("\n");
        assert!(log.contains("the lab station open"), "{log}");
        trade.input(&mut w, &mut runner, &player, gui_menu::EV_ESCAPE).unwrap();
        assert!(!trade.is_open());
    }

    #[test]
    fn the_buttons_carry_the_key_hints() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        trade.open_create(&mut w, &mut runner, &player).expect("opened");
        let accept = shown(&mut w, &trade, "BTN_Accept");
        let cancel = shown(&mut w, &trade, "BTN_Cancel");
        let examine = shown(&mut w, &trade, "BTN_Examine");
        let s = create::view_strings(Bench::Components, true);
        assert_eq!(accept, create::hinted(create::HINT_ACCEPT, &menu_data::gui_string(&w.host, s.accept)));
        assert_eq!(examine, create::hinted(create::HINT_EXAMINE, &menu_data::gui_string(&w.host, s.examine)));
        assert_eq!(cancel, create::hinted(create::HINT_CANCEL, &menu_data::gui_string(&w.host, 0xdb)));
        assert!(accept.starts_with(b"\x10 ") && cancel.starts_with(b"\x11 ") && examine.starts_with(b"\x12 "));
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_Examine").unwrap());
        let s = create::view_strings(Bench::Components, false);
        let accept = shown(&mut w, &trade, "BTN_Accept");
        assert_eq!(accept, create::hinted(create::HINT_ACCEPT, &menu_data::gui_string(&w.host, s.accept)));
        assert_eq!(shown(&mut w, &trade, "LBL_TITLE"), menu_data::gui_string(&w.host, s.title));
    }

    /// : a recipe the rank does not reach raises the notice 0x1c644 (no Cancel, no callback); a
    /// short stock the notice 0x1c649; a cost above the level's limit asks first (0x1e4d1 with the limit
    /// SetAllowCancel(1)): Cancel pays nothing, OK pays and adds the item.
    #[test]
    fn the_notices_and_the_question_are_the_hosts_message_boxes() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        let who = runner.server.party.controlled_creature();
        tsl_sim::bench::set_stock(&mut runner, Bench::Components, who, 0);
        set_level(&mut runner, who, 1);
        trade.open_create(&mut w, &mut runner, &player).expect("opened");
        // Every category: the first craftable recipe worth more than 50 (level 1's limit), and a locked one.
        let sheet = tsl_sim::bench::load_sheet(&runner, Bench::Components).unwrap();
        let mut costly = None;
        let mut locked = None;
        for category in 0..5 {
            let (list, _) = tsl_sim::bench::recipes(&mut runner, Bench::Components, &sheet, category, who);
            for (i, r) in list.iter().enumerate() {
                if r.craftable && costly.is_none() && Bench::Components.value(r.item.cost(1.0)) > 50 {
                    costly = Some((category, i, r.clone()));
                }
                if !r.craftable && locked.is_none() {
                    locked = Some((category, i));
                }
            }
        }
        let tags = ["BTN_CREATE_ARMOR", "BTN_CREATE_RANGED", "BTN_CREATE_MELEE", "BTN_CREATE_LIGHTSABER", "BTN_CREATE_MISC"];
        let message = |w: &MemWorld<ResHost>, strref: u32| format!("create: message: {}", String::from_utf8_lossy(&menu_data::gui_string(&w.host, strref)));
        if let Some((category, index)) = locked {
            assert!(trade.click_tag(&mut w, &mut runner, &player, tags[category as usize]).unwrap());
            for _ in 0..index {
                trade.input(&mut w, &mut runner, &player, gui_menu::EV_DOWN).unwrap();
            }
            trade.take_log();
            trade.click_tag(&mut w, &mut runner, &player, "BTN_Accept").unwrap();
            let log = trade.take_log().join("\n");
            assert!(log.contains(&message(&w, create::message::SKILL_TOO_LOW)), "{log}");
            assert!(trade.modal_up());
            assert!(!trade.modal_can_cancel(), "a notice has no Cancel");
            trade.input(&mut w, &mut runner, &player, 0x27).unwrap();
            assert!(!trade.modal_up());
        } else {
            eprintln!("no locked recipe in the save's lists; skipped");
        }
        let Some((category, index, recipe)) = costly else {
            eprintln!("no craftable recipe above 50; skipped");
            return;
        };
        assert!(trade.click_tag(&mut w, &mut runner, &player, tags[category as usize]).unwrap());
        for _ in 0..index {
            trade.input(&mut w, &mut runner, &player, gui_menu::EV_DOWN).unwrap();
        }
        // Short stock first.
        trade.take_log();
        trade.click_tag(&mut w, &mut runner, &player, "BTN_Accept").unwrap();
        let log = trade.take_log().join("\n");
        assert!(log.contains(&message(&w, create::message::NO_COMPONENTS)), "{log}");
        trade.input(&mut w, &mut runner, &player, 0x27).unwrap();
        // Enough stock, over the limit: a question with the limit in it.
        let value = Bench::Components.value(recipe.item.cost(1.0));
        tsl_sim::bench::set_stock(&mut runner, Bench::Components, who, value as i32 + 10);
        trade.click_tag(&mut w, &mut runner, &player, "BTN_Accept").unwrap();
        let log = trade.take_log().join("\n");
        assert!(log.contains("create: message:") && log.contains("50"), "the limit (level 1 * 50) is the question's token: {log}");
        assert!(trade.modal_up() && trade.modal_can_cancel());
        // Cancel: nothing paid.
        trade.input(&mut w, &mut runner, &player, 0x28).unwrap();
        assert!(!trade.modal_up());
        assert_eq!(tsl_sim::bench::stock(&runner, Bench::Components, who), value as i32 + 10);
        // OK: the stock pays and the item is made.
        trade.click_tag(&mut w, &mut runner, &player, "BTN_Accept").unwrap();
        trade.input(&mut w, &mut runner, &player, 0x27).unwrap();
        assert_eq!(tsl_sim::bench::stock(&runner, Bench::Components, who), 10);
        assert!(trade.take_log().join("\n").contains("create: made"));
    }

    /// in the create view: the description starts with GUI string 0x1c2e5, the skill line
    /// and the rank the recipe asks; LBL_RELATEDSKILL is "<skill> (<rank>)"; LBL_COST_VALUE the value
    /// LBL_STOCK_VALUE what the repository and the worn slots hold.
    #[test]
    fn a_recipes_description_starts_with_its_requirement() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        trade.open_create(&mut w, &mut runner, &player).expect("opened");
        let who = runner.server.party.controlled_creature();
        let sheet = tsl_sim::bench::load_sheet(&runner, Bench::Components).unwrap();
        let (list, _) = tsl_sim::bench::recipes(&mut runner, Bench::Components, &sheet, 4, who);
        let Some(first) = list.first().cloned() else {
            eprintln!("no misc recipe listed; skipped");
            return;
        };
        let strref = menu_data::Tables::default().int(&w.host, "skills", i32::from(first.skill), "name").unwrap_or(0) as u32;
        let skill_name = menu_data::gui_string(&w.host, strref);
        let rank = tsl_sim::bench::skill_rank(&mut runner, who, first.skill);
        assert_eq!(shown(&mut w, &trade, "LBL_RELATEDSKILL"), create::skill_line(&skill_name, i32::from(rank)));
        let cost = shown(&mut w, &trade, "LBL_COST_VALUE");
        assert_eq!(cost, Bench::Components.value(first.item.cost(1.0)).to_string().into_bytes());
        let stock = shown(&mut w, &trade, "LBL_STOCK_VALUE");
        let held = tsl_sim::bench::held_in_repository(&runner, &first.item);
        let worn = tsl_sim::bench::worn_copies(&runner, &first.item);
        if let create::StockLabel::Number(n) = create::stock_label(true, true, first.item.flags & 4 != 0, first.item.stack_size, held, worn) {
            assert_eq!(stock, n.to_string().into_bytes());
        }
        let log = trade.take_log().join("\n");
        assert!(log.contains("create list"), "{log}");
        // The description box: its first line is the requirement label.
        let label = String::from_utf8_lossy(&menu_data::gui_string(&w.host, create::REQUIREMENT_LABEL)).into_owned();
        let text = String::from_utf8_lossy(&trade.create_screen().create_description(&mut w)).into_owned();
        assert!(text.starts_with(&label), "{text:?} should start with {label:?}");
        assert!(text.contains(&format!("({})", first.need)), "{text:?}");
    }

    #[test]
    fn the_benches_pause_and_take_the_input_class() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        let missing = tsl_sim::workbench::UpgradeOpen { item: 0x7ffe_fff0, character: tsl_items::INVALID, no_creation: false, no_upgrade: false, background: String::new() };
        trade.open_bench(&mut w, &mut runner, &player, missing).unwrap();
        assert!(!trade.is_open(), "finds no item");
        assert_eq!(trade.gate(), crate::gui_trade::Gate::default());
        let open = tsl_sim::workbench::UpgradeOpen { item: tsl_items::INVALID, character: tsl_items::INVALID, no_creation: false, no_upgrade: true, background: String::new() };
        trade.open_bench(&mut w, &mut runner, &player, open).unwrap();
        assert!(trade.is_open());
        let g = trade.gate();
        assert_eq!((g.input_class, g.pause_requests), (2, 1));
        // nDisableUpgrade: the bench opened at once; Back closes both.
        assert_eq!(trade.current, Some(crate::gui_trade::Which::Create));
        trade.input(&mut w, &mut runner, &player, gui_menu::EV_ESCAPE).unwrap();
        assert!(!trade.is_open());
        let g = trade.gate();
        assert_eq!((g.input_class, g.pause_requests), (0, 2));
        // The lab station: the same pair; a player who paused the game is not asked again.
        trade.gate_mut().paused_by_player = true;
        trade.open_medical(&mut w, &mut runner, &player).unwrap();
        assert_eq!(trade.gate().input_class, 2);
        assert_eq!(trade.gate().pause_requests, 2);
        trade.input(&mut w, &mut runner, &player, gui_menu::EV_ESCAPE).unwrap();
        assert_eq!((trade.gate().input_class, trade.gate().pause_requests), (0, 2));
    }

    /// The default colour (bits) of a button's text parameters.
    fn default_colour(w: &mut MemWorld<ResHost>, trade: &crate::gui_trade::Trade, tag: &str) -> [u32; 3] {
        let c = trade.controls().iter().find(|t| t.0.eq_ignore_ascii_case(tag)).map(|t| t.2).expect("the control");
        let at = c + button::TEXT + tsl_gui::obj::text::PARAMS + tsl_gui::obj::text::P_DEFAULT_COLOR;
        [w.r32(at).unwrap(), w.r32(at + 4).unwrap(), w.r32(at + 8).unwrap()]
    }

    #[test]
    fn the_keys_and_buttons_choose_the_category_and_the_filter() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        trade.open_create(&mut w, &mut runner, &player).expect("opened");
        let bits = |c: [f32; 3]| c.map(f32::to_bits);
        // virtual method: category 4 (Other) chosen.
        assert_eq!(default_colour(&mut w, &trade, "BTN_CREATE_MISC"), bits(gui_menu::HIGHLIGHT));
        assert_eq!(default_colour(&mut w, &trade, "BTN_CREATE_ARMOR"), bits(ACCENT));
        // Key 0x30 steps (4 + 5 + 1) % 5 = 0, 0x2f back to 4.
        trade.input(&mut w, &mut runner, &player, 0x30).unwrap();
        assert_eq!(default_colour(&mut w, &trade, "BTN_CREATE_ARMOR"), bits(gui_menu::HIGHLIGHT));
        assert_eq!(default_colour(&mut w, &trade, "BTN_CREATE_MISC"), bits(ACCENT));
        trade.input(&mut w, &mut runner, &player, 0x2f).unwrap();
        trade.input(&mut w, &mut runner, &player, 0x2f).unwrap();
        assert_eq!(default_colour(&mut w, &trade, "BTN_CREATE_LIGHTSABER"), bits(gui_menu::HIGHLIGHT));
        // The filter buttons do nothing in the create view; the category buttons choose.
        trade.click_tag(&mut w, &mut runner, &player, "BTN_BREAK_ARMOR").unwrap();
        assert_eq!(default_colour(&mut w, &trade, "BTN_BREAK_ARMOR"), bits(ACCENT));
        trade.click_tag(&mut w, &mut runner, &player, "BTN_CREATE_MELEE").unwrap();
        assert_eq!(default_colour(&mut w, &trade, "BTN_CREATE_MELEE"), bits(gui_menu::HIGHLIGHT));
        // The break down view: the filter steps with the same keys, the category buttons do nothing.
        trade.click_tag(&mut w, &mut runner, &player, "BTN_Examine").unwrap();
        assert_eq!(default_colour(&mut w, &trade, "BTN_BREAK_ALL"), bits(gui_menu::HIGHLIGHT));
        trade.input(&mut w, &mut runner, &player, 0x30).unwrap();
        assert_eq!(default_colour(&mut w, &trade, "BTN_BREAK_WEAPONS"), bits(gui_menu::HIGHLIGHT));
        assert_eq!(default_colour(&mut w, &trade, "BTN_BREAK_ALL"), bits(ACCENT));
        trade.input(&mut w, &mut runner, &player, 0x2f).unwrap();
        trade.input(&mut w, &mut runner, &player, 0x2f).unwrap();
        assert_eq!(default_colour(&mut w, &trade, "BTN_BREAK_MISC"), bits(gui_menu::HIGHLIGHT));
        trade.click_tag(&mut w, &mut runner, &player, "BTN_CREATE_ARMOR").unwrap();
        assert_eq!(default_colour(&mut w, &trade, "BTN_CREATE_ARMOR"), bits(ACCENT));
        // The stock in LBL_CREDITS_VALUE.
        let who = runner.server.party.controlled_creature();
        assert_eq!(shown(&mut w, &trade, "LBL_CREDITS_VALUE"), tsl_sim::bench::stock(&runner, Bench::Components, who).to_string().into_bytes());
    }

    /// at : an item with an upgrade fitted raises the notice 0x1e4d7 (SetAllowCancel(0), no
    /// callback) whatever its worth, and nothing is paid.
    #[test]
    fn an_item_with_upgrades_is_refused_by_a_notice() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        let who = runner.server.party.controlled_creature();
        trade.open_create(&mut w, &mut runner, &player).expect("opened");
        let items = tsl_sim::bench::break_list(&mut runner, Bench::Components, 0, who);
        let Some(first) = items.first().cloned() else {
            eprintln!("nothing to break down; skipped");
            return;
        };
        // The item at the top of the list gets an upgrade fitted.
        if let Some(i) = runner.server.party.items.iter_mut().find(|i| i.object.id == first.object.id) {
            i.upgrade_slots[0] = 0;
        }
        trade.click_tag(&mut w, &mut runner, &player, "BTN_Examine").unwrap();
        let before = tsl_sim::bench::stock(&runner, Bench::Components, who);
        trade.take_log();
        trade.click_tag(&mut w, &mut runner, &player, "BTN_Accept").unwrap();
        let log = trade.take_log().join("\n");
        let want = String::from_utf8_lossy(&menu_data::gui_string(&w.host, create::message::HAS_UPGRADES)).into_owned();
        assert!(log.contains(&format!("create: message: {want}")), "{log}");
        assert!(trade.modal_up() && !trade.modal_can_cancel());
        trade.input(&mut w, &mut runner, &player, 0x27).unwrap();
        assert_eq!(tsl_sim::bench::stock(&runner, Bench::Components, who), before);
    }

    #[test]
    fn keys_39_and_3a_scroll_the_description_not_the_list() {
        let Some((mut w, mut runner, player, mut trade)) = bed() else { return };
        trade.open_create(&mut w, &mut runner, &player).expect("opened");
        let first = trade.create_screen().create_description(&mut w);
        let list = trade.create_screen().create_list_control();
        let at = gui_menu::selected(&mut w, list).unwrap();
        trade.input(&mut w, &mut runner, &player, 0x3a).unwrap();
        assert_eq!(gui_menu::selected(&mut w, list).unwrap(), at, "0x3a leaves the selection");
        trade.input(&mut w, &mut runner, &player, 0x39).unwrap();
        assert_eq!(gui_menu::selected(&mut w, list).unwrap(), at, "0x39 leaves the selection");
        assert_eq!(first, trade.create_screen().create_description(&mut w));
    }

    /// Live playtest regression test (Bug #3): Workbench Create AND Break Down lists MUST require
    /// clicking to select — moving the mouse across other rows toward `BTN_Accept` never steals selection!
    #[test]
    fn create_and_breakdown_lists_click_to_select_never_hover_steal() {
        let Some(game) = tsl_render::steam_install() else { return };
        let game100 = game.join("saves").join("000101 - Game100");
        let save = if game100.is_dir() {
            game100
        } else {
            let fallback = std::path::PathBuf::from("__REDEMPTION_TEST_SAVES__/301NAR-party");
            if !fallback.is_dir() {
                return;
            }
            fallback
        };
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("gui world");
        let mut runner = menu_data::runner_for_save(&game, &save).expect("runner");
        let player = menu_data::player_of(&mut runner);
        let mut trade = crate::gui_trade::Trade::new(&mut w).expect("trade");
        trade.open_create(&mut w, &mut runner, &player).expect("open create");

        let extent = |w: &mut MemWorld<ResHost>, at: u32| [0, 1, 2, 3].map(|i| w.ri32(at + 4 + 4 * i).expect("extent"));
        let row_center = |w: &mut MemWorld<ResHost>, panel: u32, list: u32, entry: u32| -> (i32, i32) {
            let pe = extent(w, panel);
            let ie = [0, 1, 2, 3].map(|i| w.ri32(list + tsl_gui::obj::listbox::INNER + 4 * i).expect("inner"));
            let ee = extent(w, entry);
            (pe[0] + ie[0] + ee[0] + ee[2] / 2, pe[1] + ie[1] + ee[1] + ee[3] / 2)
        };
        let move_to = |w: &mut MemWorld<ResHost>, r: &mut tsl_sim::script::Runner, tr: &mut crate::gui_trade::Trade, (x, y): (i32, i32)| {
            let m = w.manager;
            w.take_events();
            w.tcall(crate::gui::F_MOUSE_MOVE, m, &[x as u32, y as u32]).expect("mouse move");
            w.reset_scratch();
            let ev = w.take_events();
            tr.mouse_moved_with(w, r, &player, ev).expect("mouse_moved_with");
        };
        let click_at = |w: &mut MemWorld<ResHost>, r: &mut tsl_sim::script::Runner, tr: &mut crate::gui_trade::Trade, pt: (i32, i32)| {
            move_to(w, r, tr, pt);
            tr.click(w, r, &player, true).expect("down");
            tr.click(w, r, &player, false).expect("up");
        };

        // 1. Create view: click row 1, then hover over row 0 -> selection MUST stay locked on row 1!
        assert!(trade.create_screen().create_list.entries.len() >= 2, "need >= 2 recipes");
        let panel = trade.create_screen().p.panel;
        let shop_list = trade.create_screen().create_list.list;
        let c0 = row_center(&mut w, panel, shop_list, trade.create_screen().create_list.entries[0]);
        let c1 = row_center(&mut w, panel, shop_list, trade.create_screen().create_list.entries[1]);
        move_to(&mut w, &mut runner, &mut trade, c1);
        assert_eq!(gui_menu::selected(&mut w, shop_list).unwrap().map(|(i, _)| i), Some(0), "hover must NOT select recipe 1");
        click_at(&mut w, &mut runner, &mut trade, c1);
        assert_eq!(trade.create_screen().locked, Some(1));
        assert_eq!(gui_menu::selected(&mut w, shop_list).unwrap().map(|(i, _)| i), Some(1));
        let desc1 = trade.create_screen().create_description(&mut w);
        move_to(&mut w, &mut runner, &mut trade, c0);
        assert_eq!(trade.create_screen().locked, Some(1), "hovering recipe 0 must NOT steal selection from recipe 1");
        assert_eq!(gui_menu::selected(&mut w, shop_list).unwrap().map(|(i, _)| i), Some(1));
        assert_eq!(trade.create_screen().create_description(&mut w), desc1, "hovering recipe 0 must NOT overwrite description");

        // 2. Break Down view: click row 1, then hover over row 0 -> selection MUST stay locked on row 1!
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_Examine").unwrap());
        if trade.create_screen().break_list.entries.len() >= 2 {
            let inv_list = trade.create_screen().break_list.list;
            let b0 = row_center(&mut w, panel, inv_list, trade.create_screen().break_list.entries[0]);
            let b1 = row_center(&mut w, panel, inv_list, trade.create_screen().break_list.entries[1]);
            move_to(&mut w, &mut runner, &mut trade, b1);
            assert_eq!(gui_menu::selected(&mut w, inv_list).unwrap().map(|(i, _)| i), Some(0), "hover must NOT select breakdown item 1");
            click_at(&mut w, &mut runner, &mut trade, b1);
            assert_eq!(trade.create_screen().locked, Some(1));
            move_to(&mut w, &mut runner, &mut trade, b0);
            assert_eq!(trade.create_screen().locked, Some(1), "hovering breakdown item 0 must NOT steal selection from item 1");
            assert_eq!(gui_menu::selected(&mut w, inv_list).unwrap().map(|(i, _)| i), Some(1));
        }
    }
}
