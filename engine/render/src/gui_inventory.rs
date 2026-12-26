use tsl_gui::mem::MemWorld;
use tsl_gui::world::{Mem, Res, World};

use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Ctx, EntryItem, Entries, Panel, Screen, TextBox};
use crate::menu_data;

const LOADS: [&str; 21] = [
    "LB_DESCRIPTION", "LB_ITEMS", "LBL_INV", "LBL_CREDITS", "LBL_CREDITS_VALUE", "BTN_EXIT", "BTN_USEITEM", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4", "LBL_BAR5", "LBL_BAR6", "LBL_FILTER",
    "BTN_ALL", "BTN_DATAPADS", "BTN_WEAPONS", "BTN_ARMOR", "BTN_USEABLE", "BTN_MISC", "BTN_QUESTS",
];
/// The filter buttons and the filter each sets (the constructor's AddEvent loop: 0, 6..11).
const FILTERS: [(&str, u8); 7] = [("BTN_ALL", 0), ("BTN_DATAPADS", 6), ("BTN_WEAPONS", 7), ("BTN_ARMOR", 8), ("BTN_USEABLE", 9), ("BTN_QUESTS", 10), ("BTN_MISC", 11)];
/// The slots the list leaves out (14-17: the creature's own weapons and hide).
const SKIPPED_SLOTS: [u32; 4] = [0x4000, 0x8000, 0x10000, 0x20000];
use tsl_render::inventory_list::{self, KEEP, REBUILD, USABLE};

/// What an accept on an item entry does.
enum Use {
    Cast,
    Message(u32),
}

pub struct Inventory {
    p: Panel,
    items: Entries,
    desc: TextBox,
    /// The in-game GUI's filter.
    filter: u8,
    shown: Option<(u32, u8, Vec<u32>)>,
    /// The entry the hover is on: leaving it runs (an item flagged new loses the flag).
    hot: Option<usize>,
    flags: u32,
    keep_item: u32,
    keep_top: i16,
    keep_row: i16,
    usable: Vec<bool>,
    /// The new items described since the screen opened, cleared by virtual method.
    seen_new: Vec<u32>,
    /// Last inventory row clicked (single click selects+describes; double click or BTN_USEITEM uses).
    last_row_click: Option<(usize, std::time::Instant)>,
}

/// A colour's three floats at `at` (a border's colour).
fn put_colour(w: &mut MemWorld<ResHost>, at: u32, c: [f32; 3]) -> Res<()> {
    for (k, v) in c.iter().enumerate() {
        w.wf32(at + 4 * k as u32, *v)?;
    }
    Ok(())
}

/// CSWSCreature : the item-use delay (ms; 3000 after a use in combat), which greys BTN_USEITEM.
const ITEM_USE_DELAY: tsl_combat::CreatureField = tsl_combat::CreatureField(0x11d8, 4);

const GREY_35: [f32; 3] = tsl_render::gui_colours::GREY_35;

/// calls on the standalone screen: the tab kept, SetDefaultColor run on the button's text params.
struct FilterCalls<'a> {
    w: &'a mut MemWorld<ResHost>,
    p: &'a Panel,
    tab: Option<u8>,
    error: Option<tsl_gui::world::Stop>,
}

impl inventory_list::FilterHost for FilterCalls<'_> {
    fn set_tab(&mut self, tab: u8) {
        self.tab = Some(tab);
    }
    fn set_default_color(&mut self, offset: u32, colour: u32) {
        let Some(i) = inventory_list::FILTER_TEXT.iter().position(|&o| o == offset) else { return };
        let Some(rgb) = tsl_render::gui_colours::by_global(colour) else { return };
        if let Err(e) = gui_menu::set_default_color(self.w, self.p, inventory_list::FILTER_TAGS[i], rgb) {
            self.error.get_or_insert(e);
        }
    }
}

impl Inventory {
    pub fn new(w: &mut MemWorld<ResHost>, entry_vtable: u32) -> Res<Inventory> {
        let loads: Vec<(&str, u32)> = LOADS.iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "inventory_p", &loads)?;
        // The constructor: BTN_USEITEM's pad glyph 'a' right after its load, each
        // filter button's tab in its and its highlight bit cleared, then BTN_EXIT's and BTN_USEITEM's
        // highlight bits and BTN_EXIT's glyph 'b'.
        crate::gui_options::hint(w, &p, "BTN_USEITEM", 0x61)?;
        for (tag, f) in FILTERS {
            if let Some(c) = p.get(tag) {
                w.wi32(c + tsl_gui::obj::control::CUSTOM, i32::from(f))?;
            }
        }
        let filter_tags = FILTERS.map(|(tag, _)| tag);
        crate::gui_options::clear_highlight(w, &p, &filter_tags)?;
        crate::gui_options::clear_highlight(w, &p, &["BTN_EXIT", "BTN_USEITEM"])?;
        crate::gui_options::hint(w, &p, "BTN_EXIT", 0x62)?;
        let list = p.get("LB_ITEMS").unwrap_or(0);
        let desc = TextBox::new(w, p.get("LB_DESCRIPTION").unwrap_or(0))?;
        if list != 0 {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[list, 0])?;
        }
        w.reset_scratch();
        Ok(Inventory { items: Entries::new(list, entry_vtable), desc, p, filter: 0, shown: None, hot: None, flags: 0, keep_item: tsl_items::INVALID, keep_top: 0, keep_row: 0, usable: Vec::new(), seen_new: Vec::new(), last_row_click: None })
    }

    fn passes(&self, w: &MemWorld<ResHost>, cx: &mut Ctx, item: &tsl_world::Item) -> bool {
        let r = &*cx.runner;
        let slots = menu_data::equipable_slots(r, item.base_item);
        let droid_only = menu_data::base_int(r, item.base_item, "droidorhuman") == 2;
        let item_type = menu_data::base_int(r, item.base_item, "itemtype");
        let usable = (0x35..=0x38).contains(&(item.base_item as i32));
        match self.filter {
            0 => true,
            1 => item.flags & tsl_world::item::flags::NEW != 0,
            2 | 10 => item.object.plot != 0,
            3 => slots != 0,
            4 => item.object.plot == 0 && slots == 0,
            5 => {
                let id = cx.member;
                let vitality = menu_data::sheet(cx.runner, id).map_or((1, 1), |s| s.vitality);
                Self::activatable_for(w, cx, id, item, (vitality.0 as i16, vitality.1 as i16))
            }
            6 => item_type == 0x18,
            7 => slots & 0x30 != 0 || (slots & 0x180 != 0 && droid_only),
            8 => slots & 0x78b != 0 && !(slots & 0x180 != 0 && droid_only),
            9 => usable,
            11 => item_type != 0x18 && slots == 0 && !usable,
            _ => false,
        }
    }

    /// : the credits and the list.
    fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.hot = None;
        let id = cx.member;
        let credits = cx.runner.server.party.table.as_ref().map(|t| t.credits).unwrap_or_else(|| menu_data::creature(cx.runner, id).map_or(0, |c| c.gold as i64));
        gui_menu::set_text(w, &self.p, "LBL_CREDITS_VALUE", credits.to_string().as_bytes())?;
        let mut rows: Vec<(tsl_world::Item, bool)> = Vec::new();
        for i in 0..20u32 {
            let bit = 1u32 << i;
            if SKIPPED_SLOTS.contains(&bit) {
                continue;
            }
            if let Some(it) = menu_data::equipped(cx.runner, id, bit).cloned()
                && it.flags & tsl_world::item::flags::DELETING == 0
                && self.passes(w, cx, &it)
            {
                rows.push((it, true));
            }
        }
        let loose: Vec<tsl_world::Item> = menu_data::loose_items(cx.runner, id).into_iter().cloned().collect();
        for it in loose {
            if it.flags & tsl_world::item::flags::DELETING == 0 && self.passes(w, cx, &it) {
                rows.push((it, false));
            }
        }
        let entries: Vec<EntryItem> = rows
            .iter()
            .map(|(it, equipped)| EntryItem {
                id: it.object.id.0,
                name: menu_data::item_name(&mut w.host, it, cx.player),
                icon: menu_data::item_icon(cx.runner, it),
                stack: it.stack_size,
                equipped: *equipped,
                new: it.flags & tsl_world::item::flags::NEW != 0,
                mark: 0,
            })
            .collect();
        self.log_list(cx, credits, &entries);
        self.usable = rows.iter().map(|(it, _)| matches!(self.use_kind(w, cx, it), Some(Use::Cast))).collect();
        self.items.set(w, &entries)?;
        // The row of the item a use remembered.
        let remembered = entries.iter().position(|e| e.id == self.keep_item);
        if remembered.is_some() {
            self.keep_item = tsl_items::INVALID;
        }
        let list = self.items.list;
        if entries.is_empty() {
            // BTN_USEITEM greyed (the next update colours it again), nothing selected, the description empty.
            gui_menu::set_color(w, &self.p, "BTN_USEITEM", gui_menu::GREY)?;
            if let Some(b) = self.p.get("BTN_USEITEM") {
                put_colour(w, b + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR, GREY_35)?;
            }
            gui_menu::select(w, list, -1)?;
            self.desc.set(w, b"")?;
        } else if self.flags & KEEP == 0 {
            let row = remembered.unwrap_or(0);
            gui_menu::select(w, list, row as i32)?;
            self.hot = Some(row);
            self.describe(w, cx, row)?;
        } else {
            // with the top row the use remembered, then the selection it had (at most the last row).
            let count = w.ri32(list + tsl_gui::obj::listbox::ITEM_COUNT)?;
            let visible = w.r16(list + tsl_gui::obj::listbox::VISIBLE)? as i16;
            w.w16(list + tsl_gui::obj::listbox::TOP, inventory_list::clamp_top(count, visible, self.keep_top) as u16)?;
            let row = i32::from(self.keep_row).min(entries.len() as i32 - 1);
            gui_menu::select(w, list, row)?;
            if row >= 0 {
                self.hot = Some(row as usize);
                self.describe(w, cx, row as usize)?;
            }
            self.flags &= !KEEP;
        }
        self.flags &= !REBUILD;
        Ok(())
    }

    /// The filter buttons' colours as last left them (the chosen tab in the highlight colour): what
    /// the in-game GUI's shows when the screen opens.
    fn colour_filters(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        for (tag, f) in FILTERS {
            let colour = if f == self.filter { gui_menu::HIGHLIGHT } else { gui_menu::NORMAL };
            if let Some(c) = self.p.get(tag) {
                let v = w.scratch(12)?;
                for (i, x) in colour.iter().enumerate() {
                    w.wf32(v + 4 * i as u32, *x)?;
                }
                w.tcall(gui_menu::F_SET_DEFAULT_COLOR, gui_menu::text_params(tsl_gui::snapshot::Class::Button, c), &[v])?;
                w.reset_scratch();
                gui_menu::set_color(w, &self.p, tag, colour)?;
            }
        }
        Ok(())
    }

    /// The list's log line, once per change.
    fn log_list(&mut self, cx: &mut Ctx, credits: i64, entries: &[EntryItem]) {
        let id = cx.member;
        let key = (id, self.filter, entries.iter().map(|e| e.id).collect::<Vec<_>>());
        if self.shown.as_ref() != Some(&key) {
            let names: Vec<String> = entries.iter().map(|e| format!("{}{}", String::from_utf8_lossy(&e.name), if e.stack > 1 { format!(" x{}", e.stack) } else { String::new() })).collect();
            cx.log.push(format!("inventory: credits {credits}, filter {}, {} items: {}", self.filter, entries.len(), names.join(" | ")));
            self.shown = Some(key);
        }
    }

    pub(crate) fn activatable_for(w: &MemWorld<ResHost>, cx: &mut Ctx, who: u32, it: &tsl_world::Item, hp: (i16, i16)) -> bool {
        let saved = std::mem::replace(&mut cx.member, who);
        let ok = Self::activatable(w, cx, it) && tsl_sim::equip_rules::can_use(&cx.runner.server, who, it.object.id.0, hp).unwrap_or(false);
        cx.member = saved;
        ok
    }

    fn activatable(w: &MemWorld<ResHost>, cx: &mut Ctx, it: &tsl_world::Item) -> bool {
        let id = cx.member;
        let vitality = menu_data::sheet(cx.runner, id).map_or((1, 1), |s| s.vitality);
        let hp = (vitality.0 as i16, vitality.1 as i16);
        let limits = |cx: &Ctx| tsl_sim::equip_rules::can_use(&cx.runner.server, id, it.object.id.0, hp).unwrap_or(false);
        let itemtype = menu_data::base_int(cx.runner, it.base_item, "itemtype");
        let prop = |kind: u16| it.properties.iter().flatten().find(|p| p.kind == kind && (p.upgrade_type == 0xff || (1u32.wrapping_shl(p.upgrade_type as u32) & it.upgrades) != 0));
        let usable = |p: &tsl_world::properties::ItemProperty| p.useable & 0xff != 0;
        let plot = it.object.plot != 0;
        if !plot && cx.runner.server.area_header.restrict_mode != 0 {
            return false;
        }
        if itemtype == 0x1c {
            let trained = menu_data::skill_ranks(cx.runner, id, 2).get(1).is_some_and(|r| r.0 > 0);
            if prop(0x2e).is_some_and(|p| !usable(p) || !trained) {
                return false;
            }
            return limits(cx);
        }
        if !plot && matches!(itemtype, 0x19 | 0x2d | 0x2f | 0x1a) {
            if prop(10).is_some_and(|p| !usable(p)) {
                return false;
            }
            let race = if itemtype == 0x1a { 5 } else { 6 };
            return menu_data::party(cx.runner).iter().any(|&m| menu_data::creature(cx.runner, m).is_some_and(|c| c.stats.race == race));
        }
        let Some(p) = prop(10) else { return false };
        if !plot && !usable(p) {
            return false;
        }
        let worn = menu_data::creature(cx.runner, id).is_some_and(|c| c.equipment.iter().any(|(_, i)| i.object.id == it.object.id));
        if matches!(itemtype, 0xc | 0xd | 0x14) && !worn {
            return false;
        }
        if cx.tables.int(&w.host, "spells", p.subtype as i32, "itemtargeting") == Some(1) {
            return limits(cx);
        }
        false
    }

    /// choice of the entry's accept handler: what using the item does (None: the
    /// accept does nothing), or the message box it puts up.
    fn use_kind(&self, w: &MemWorld<ResHost>, cx: &mut Ctx, it: &tsl_world::Item) -> Option<Use> {
        let id = cx.member;
        if !Self::activatable(w, cx, it) {
            return Some(Use::Message(if menu_data::equipable_slots(cx.runner, it.base_item) == 0 { 0xa5f6 } else { 0xa5f5 }));
        }
        let itemtype = menu_data::base_int(cx.runner, it.base_item, "itemtype");
        let droid = menu_data::creature(cx.runner, id).is_some_and(|c| c.stats.race == 5);
        let hurt = |cx: &mut Ctx, m: u32| menu_data::sheet(cx.runner, m).is_some_and(|s| s.vitality.0 < s.vitality.1);
        let full = menu_data::sheet(cx.runner, id).is_some_and(|s| s.vitality.1 <= s.vitality.0);
        if matches!(itemtype, 0x2d | 0x1a) && full {
            return Some(Use::Message(0xa603));
        }
        if itemtype == 0x2f && !droid {
            let party = menu_data::party(cx.runner);
            let mut anyone = hurt(cx, id);
            for slot in [1, 2] {
                if let Some(&m) = party.get(slot) {
                    anyone |= hurt(cx, m);
                }
            }
            return if anyone { Some(Use::Cast) } else { Some(Use::Message(0xbe5b)) };
        }
        if (itemtype == 0x2d && droid) || (itemtype == 0x1a && !droid) {
            return Some(Use::Message(0xa5f6));
        }
        Some(Use::Cast)
    }

    /// The accept on the entry at `index`: the item's spell is
    /// cast and the list shown again with the
    /// stack one lower; or the message box.
    fn use_item(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        let Some(e) = self.items.shown.get(index).cloned() else { return Ok(()) };
        let Some(it) = menu_data::find_item(cx.runner, cx.member, e.id).cloned() else { return Ok(()) };
        let name = String::from_utf8_lossy(&e.name).into_owned();
        match self.use_kind(w, cx, &it) {
            Some(Use::Message(strref)) => {
                cx.log.push(format!("inventory: message: {}", String::from_utf8_lossy(&w.host.talk(strref))));
            }
            Some(Use::Cast) => {
                let delay = tsl_sim::combat::field(cx.runner, cx.member, ITEM_USE_DELAY);
                if delay != 0 {
                    // Vanilla : one usable inventory item per combat round.
                    cx.log.push(format!("inventory: message: {}", String::from_utf8_lossy(&w.host.talk(0xa5a9))));
                    return Ok(());
                }
                let before = it.stack_size;
                let mut lenient = tsl_sim::script::Lenient::new(&cx.runner.scripts.defs);
                let cast = cx.runner.use_item_from_inventory(cx.member, e.id, &mut lenient);
                let after = menu_data::find_item(cx.runner, cx.member, e.id).map_or(0, |i| i.stack_size);
                cx.log.push(format!("inventory: use {name}: {} (stack {before} -> {after})", if cast { "spell cast" } else { "nothing cast" }));
                let list = self.items.list;
                self.flags |= REBUILD | KEEP;
                self.keep_item = e.id;
                self.keep_top = w.r16(list + tsl_gui::obj::listbox::TOP)? as i16;
                self.keep_row = w.r16(list + tsl_gui::obj::listbox::SELECTED)? as i16;
                self.shown = None;
            }
            None => {}
        }
        Ok(())
    }

    /// : the item's examine text in LB_DESCRIPTION.
    /// The flags' bit 1 follows the entry (its accept is the use or not); a new item goes on the list virtual method
    /// clears.
    fn describe(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        let Some(e) = self.items.shown.get(index).cloned() else { return Ok(()) };
        let text = match menu_data::find_item(cx.runner, cx.member, e.id).cloned() {
            Some(it) => {
                let usable = self.usable.get(index).copied().unwrap_or(false);
                self.flags = (self.flags & !USABLE) | (u32::from(usable) << 1);
                if it.flags & tsl_world::item::flags::NEW != 0 && !self.seen_new.contains(&e.id) {
                    self.seen_new.push(e.id);
                }
                menu_data::examine(&mut w.host, cx.tables, cx.runner, &it, cx.player)
            }
            None => {
                self.flags &= !USABLE;
                b"Error: Invalid item".to_vec()
            }
        };
        self.desc.set(w, &text)
    }

    /// The keys' filter: the tab and the buttons' colours at once, the list at the next update.
    fn step_filter(&mut self, w: &mut MemWorld<ResHost>, tab: u8) -> Res<()> {
        let mut calls = FilterCalls { w, p: &self.p, tab: None, error: None };
        self.flags = inventory_list::set_filter(&mut calls, self.flags, i32::from(tab));
        if let Some(e) = calls.error {
            return Err(e);
        }
        if let Some(t) = calls.tab {
            self.filter = t;
        }
        Ok(())
    }

    /// BTN_USEITEM's colours, as virtual method sets them each frame: greyed (text DARK, border GREY) unless the entry
    /// described can be used and the player's item-use delay is over; lit, the text HIGHLIGHT while the
    /// button is active, else NORMAL, the border DARK.
    fn colour_use_button(&self, w: &mut MemWorld<ResHost>, cx: &Ctx) -> Res<()> {
        let Some(b) = self.p.get("BTN_USEITEM") else { return Ok(()) };
        let delay = tsl_sim::combat::field(cx.runner, cx.member, ITEM_USE_DELAY);
        let (text, edge) = if self.flags & USABLE == 0 || delay != 0 {
            (gui_menu::DARK, gui_menu::GREY)
        } else if w.r32(b + tsl_gui::obj::control::FLAGS)? & tsl_gui::obj::control::ACTIVE != 0 {
            (gui_menu::HIGHLIGHT, gui_menu::DARK)
        } else {
            (gui_menu::NORMAL, gui_menu::DARK)
        };
        gui_menu::set_color(w, &self.p, "BTN_USEITEM", text)?;
        put_colour(w, b + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR, edge)
    }


    /// A filter button.
    fn set_filter(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, filter: u8) -> Res<()> {
        self.step_filter(w, filter)
    }
}

impl Screen for Inventory {
    fn panel(&self) -> &Panel {
        &self.p
    }

    /// virtual method: the list built, then (0x14, OBJECT_INVALID
    /// OBJECT_INVALID, 0) at, its answer not read: the tutorial window's row 0x14 (Enter_Inventory_Screen).
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.shown = None;
        self.colour_filters(w)?;
        self.fill(w, cx)?;
        crate::tutorial_window::queue_ask(0x14, [crate::tutorial_window::INVALID, crate::tutorial_window::INVALID, 0], "the inventory screen (CSWGuiInGameInventory::virtual method)");
        cx.log.push("inventory: tutorial 0x14 asked: to the tutorial window".to_string());
        Ok(())
    }

    /// virtual method: the list built when bit 2 asks, then BTN_USEITEM's colours.
    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        if self.flags & REBUILD != 0 {
            self.fill(w, cx)?;
        }
        self.colour_use_button(w, cx)
    }

    /// virtual method: the entries go (Rust ownership: the list is rebuilt at the next opening) and every new
    /// item described while the screen was up loses its new flag, from the end of the list.
    fn closed(&mut self, _w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let mut cleared = 0;
        for id in self.seen_new.drain(..).rev() {
            if menu_data::clear_new_flag(cx.runner, id) {
                cleared += 1;
            }
        }
        if cleared > 0 {
            cx.log.push(format!("inventory: closed, {cleared} new items seen"));
        }
        self.hot = None;
        Ok(())
    }

    /// virtual method: left and right (0x2f, 0x30) step the filter through 0, 6..11.
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            0x2f | gui_menu::EV_LEFT => {
                let f = if self.filter == 6 { 0 } else if self.filter == 0 { 11 } else { self.filter - 1 };
                self.step_filter(w, f)?;
                Ok(Act::Done)
            }
            0x30 | gui_menu::EV_RIGHT => {
                let f = if self.filter == 0 { 6 } else if self.filter >= 11 { 0 } else { self.filter + 1 };
                self.step_filter(w, f)?;
                Ok(Act::Done)
            }
            gui_menu::EV_ACCEPT => {
                if let Some((i, _)) = gui_menu::selected(w, self.items.list)? {
                    self.use_item(w, cx, i)?;
                }
                Ok(Act::Done)
            }
            gui_menu::EV_UP | gui_menu::EV_DOWN => {
                let prev = self.hot.or_else(|| gui_menu::selected(w, self.items.list).ok().flatten().map(|(i, _)| i));
                w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.p.panel, &[event, 1])?;
                w.reset_scratch();
                if let Some((i, _)) = gui_menu::selected(w, self.items.list)? {
                    if prev != Some(i)
                        && let Some(old) = prev
                    {
                        crate::gui_equip::entry_left(w, cx.runner, &mut self.items, old)?;
                    }
                    self.hot = Some(i);
                    self.describe(w, cx, i)?;
                }
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        if let Some(&(_, f)) = FILTERS.iter().find(|x| x.0 == tag) {
            self.last_row_click = None;
            self.set_filter(w, cx, f)?;
            return Ok(Act::Done);
        }
        match tag.as_str() {
            "BTN_EXIT" => Ok(Act::Close),
            "BTN_USEITEM" => {
                if let Some((i, _)) = gui_menu::selected(w, self.items.list)? {
                    self.last_row_click = None;
                    self.describe(w, cx, i)?;
                    self.use_item(w, cx, i)?;
                }
                Ok(Act::Done)
            }
            _ => {
                if let Some(i) = self.items.index_of(c) {
                    let now = std::time::Instant::now();
                    let double_click = self
                        .last_row_click
                        .is_some_and(|(prev, at)| prev == i && now.duration_since(at) <= std::time::Duration::from_millis(450));
                    gui_menu::select(w, self.items.list, i as i32)?;
                    self.describe(w, cx, i)?;
                    if double_click {
                        self.last_row_click = None;
                        self.use_item(w, cx, i)?;
                    } else {
                        self.last_row_click = Some((i, now));
                    }
                }
                Ok(Act::Done)
            }
        }
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        if let Some(i) = self.items.index_of(c) {
            if self.hot != Some(i)
                && let Some(old) = self.hot.replace(i)
            {
                crate::gui_equip::entry_left(w, cx.runner, &mut self.items, old)?;
            }
            self.describe(w, cx, i)?;
        } else if c == self.items.list && self.hot.is_none() {
            self.hot = gui_menu::selected(w, self.items.list)?.map(|(i, _)| i);
        }
        Ok(())
    }

    fn left(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        if let Some(i) = self.items.index_of(c) {
            crate::gui_equip::entry_left(w, cx.runner, &mut self.items, i)?;
            if self.hot == Some(i) {
                self.hot = None;
            }
        } else if c == self.items.list
            && let Some(old) = self.hot.take()
        {
            crate::gui_equip::entry_left(w, cx.runner, &mut self.items, old)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_gui::obj::control;


}
