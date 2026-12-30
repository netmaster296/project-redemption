//! The store screen (CSWGuiStore, store_p.gui) and the container loot window (CSWGuiContainer
//! container_p.gui) standalone, over tsl-sim's items.
//!
//! Where the engine puts up a CSWGuiMessageBox (not built standalone) the text goes to the log
//! and into the description box, and accept answers yes, anything else no.

use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, listbox};
use tsl_gui::world::{Mem, Res};
use tsl_items::World as ItemsWorld;
use tsl_sim::items::SimItems;
use tsl_sim::Thing;
use tsl_sim::script::Runner;
use tsl_world::item::flags as item_flags;

use crate::gui::ResHost;
use crate::gui_dialog::Player;
use crate::gui_menu::{self, Act, Ctx, EntryItem, Entries, Panel, Screen, TextBox};
use crate::menu_data;

fn recolour_box(w: &mut MemWorld<ResHost>, panel: u32, ok: u32, cancel: u32, edge: [f32; 3], text: [f32; 3]) -> Res<()> {
    let border = w.r32(panel + tsl_gui::obj::panel::BORDER)?;
    let put = |w: &mut MemWorld<ResHost>, at: u32, c: [f32; 3]| -> Res<()> {
        for (k, v) in c.iter().enumerate() {
            w.wf32(at + 4 * k as u32, *v)?;
        }
        Ok(())
    };
    if border != 0 {
        put(w, border + tsl_gui::obj::border::COLOR, edge)?;
    }
    for b in [ok, cancel] {
        put(w, b + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR, edge)?;
        gui_menu::set_default_color_at(w, gui_menu::text_params(tsl_gui::snapshot::Class::Button, b), text)?;
    }
    // The message label: LB_MESSAGE's first item (the box's only list box).
    let (controls, count) = (w.r32(panel + tsl_gui::obj::panel::CONTROLS)?, w.ri32(panel + tsl_gui::obj::panel::CONTROL_COUNT)?);
    for i in 0..count.clamp(0, 64) as u32 {
        let c = w.r32(controls + 4 * i)?;
        if c != 0 && tsl_gui::snapshot::Class::of(w, c)? == tsl_gui::snapshot::Class::ListBox && w.ri32(c + listbox::ITEM_COUNT)? > 0 {
            let items = w.r32(c + listbox::ITEMS)?;
            let label = w.r32(items)?;
            gui_menu::set_color_at(w, gui_menu::text_params(tsl_gui::snapshot::Class::Label, label), text)?;
            break;
        }
    }
    Ok(())
}

/// CSWGuiManager::PlayGuiSound(row): recorded for the host to play.
fn play(w: &mut MemWorld<ResHost>, row: u32) {
    let m = w.manager;
    let _ = w.tcall(0x0041_22a0, m, &[row]);
    w.reset_scratch();
}

// --- the store ---------------------------------------------------------------------------------------

/// The constructor's loads, in its order (all added to the panel).
const STORE_LOADS: [&str; 28] = [
    "LBL_BUYSELL", "LB_SHOPITEMS", "LB_INVITEMS", "LBL_CREDITS", "LBL_CREDITS_VALUE", "LB_DESCRIPTION", "LBL_COST", "LBL_COST_VALUE", "LBL_STOCK",
    "LBL_STOCK_VALUE", "BTN_Cancel", "BTN_Examine", "BTN_Accept", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4", "LBL_BAR5", "LBL_FILTER", "LBL_ONHAND",
    "LBL_ONHAND_VALUE", "BTN_ALL", "BTN_WEAPONS", "BTN_ARMOR", "BTN_MISC", "", "", "",
];

/// The four filter buttons, by the id the constructor gives them.
const TABS: [&str; 4] = ["BTN_ALL", "BTN_WEAPONS", "BTN_ARMOR", "BTN_MISC"];

/// The invalid party slot an entry holds when its item is not worn.
const LOOSE: i32 = -1;

/// A row of one of the two lists: the item and the party member who wears it (-1: nobody).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub item: u32,
    pub wearer: i32,
}

/// What a message box the engine would put up holds, answered by accept (yes) or anything else (no).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    /// The buy confirmation.
    Buy(u32),
    /// The sell confirmation: the item and its wearer.
    Sell(u32, i32),
    /// A message with only an OK.
    Notice,
}

/// : whether an item with these EquipableSlots shows on the filter tab (0 all, 1
/// weapons: slot bits 0x30, 2 armour: 0x78b, 3 miscellaneous: no slot at all).
pub fn tab_passes(tab: u8, slots: u32) -> bool {
    match tab {
        0 => true,
        1 => slots & 0x30 != 0,
        2 => slots & 0x78b != 0,
        3 => slots == 0,
        _ => false,
    }
}

/// The order and list items in: ascending by the base item's
/// StorePanelSort byte, the repository's order within one value (each pass takes every item whose
/// value is the current one, then moves to the smallest value above it). The indexes of `keys` in
/// list order.
pub fn panel_order(keys: &[u8]) -> Vec<usize> {
    let mut out = Vec::with_capacity(keys.len());
    let mut current = 0i32;
    let mut next = 0i32;
    while out.len() < keys.len() {
        for (i, &k) in keys.iter().enumerate() {
            let k = i32::from(k);
            if k == current {
                out.push(i);
            } else if current < k && (next == current || k < next) {
                next = k;
            }
        }
        if next == current {
            break;
        }
        current = next;
    }
    out
}

/// The credits the buy handler lets the party spend without asking: fifty a level
/// of the creature the player controls, fifty when there is none.
pub fn buy_limit(level: Option<i32>) -> u32 {
    match level {
        Some(l) => (l as u32 & 0xff) * 50,
        None => 50,
    }
}

/// The same for a sale: fifty a level up to 250, 250 when there is no creature.
pub fn sell_limit(level: Option<i32>) -> u32 {
    match level {
        Some(l) => {
            let v = (l as u32 & 0xff) * 50;
            if v < 0xfb { v } else { 0xfa }
        }
        None => 0xfa,
    }
}

/// `<CUSTOM0>` replaced by a number, as SetCustomToken then ParseStr leave it.
fn with_custom0(text: &[u8], n: u32) -> Vec<u8> {
    let pat = b"<CUSTOM0>";
    let mut out = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with(pat) {
            out.extend_from_slice(n.to_string().as_bytes());
            i += pat.len();
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

/// Callback token for the store's confirmation / notice modal dialog (`confirm_p`).
const STORE_CONFIRM_CALLBACK: u32 = 0x0085_0020;

/// Previous row click recorded for vanilla KOTOR II double-click-to-buy / double-click-to-sell.
#[derive(Clone, Copy, Debug)]
struct RowClick {
    selling: bool,
    index: usize,
    item_id: u32,
    pos: (i32, i32),
    at: std::time::Instant,
}

/// Selection and scroll offset preserved across buy/sell list rebuilds so buying or selling
/// never jumps the merchant list back to row 0.
#[derive(Clone, Copy, Debug)]
struct PreserveListState {
    item_id: u32,
    index: usize,
    top: i32,
}

pub struct Store {
    p: Panel,
    shop: Entries,
    sell: Entries,
    desc: TextBox,
    store: u32,
    pc: u32,
    /// The credits the screen holds.
    credits: i32,
    /// The filter.
    tab: u8,
    kind: u8,
    /// The sell list is the one showing.
    selling: bool,
    shop_rows: Vec<Row>,
    sell_rows: Vec<Row>,
    /// Authoritative selected row index in the currently visible list (never stolen by hover).
    locked: Option<usize>,
    /// Last single click on an item row, for double-click-to-buy / double-click-to-sell.
    last_row_click: Option<RowClick>,
    /// System/Windows double-click timing & slop rule.
    double_rule: crate::double_click::Rule,
    /// : the sell list is to be rebuilt at the next update (an equipped item was sold).
    rebuild_sell: bool,
    /// Preserved sell selection & scroll top carried into `update()` when `rebuild_sell` is set.
    pending_sell_preserve: Option<PreserveListState>,
    pending: Option<Pending>,
    /// Confirmation/notice modal box queued for `Trade::pump` (real clickable OK / Cancel popup).
    modal_msg: Option<gui_menu::Message>,
    /// The last list lines logged (a list built again unchanged isn't logged again).
    logged: [String; 2],
}

impl Store {
    pub fn new(w: &mut MemWorld<ResHost>, entry_vtable: u32) -> Res<Store> {
        let loads: Vec<(&str, u32)> = STORE_LOADS.iter().filter(|t| !t.is_empty()).map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "store_p", &loads)?;
        for tag in ["BTN_Cancel", "BTN_Examine", "BTN_Accept", "BTN_ALL", "BTN_WEAPONS", "BTN_ARMOR", "BTN_MISC"] {
            if let Some(btn) = p.get(tag) {
                w.wbits(btn + control::FLAGS, control::HIGHLIGHTS, 0)?;
            }
        }
        let shop_list = p.get("LB_SHOPITEMS").unwrap_or(0);
        let sell_list = p.get("LB_INVITEMS").unwrap_or(0);
        let desc = TextBox::new(w, p.get("LB_DESCRIPTION").unwrap_or(0))?;
        for l in [shop_list, sell_list] {
            if l != 0 {
                // DRAW_SCROLLBAR (0x20) + SELECT_ON_LEFT_CLICK (0x01): explicit vanilla KOTOR II
                // store behavior so moving the mouse across rows toward BTN_Accept never steals selection.
                let bits = listbox::DRAW_SCROLLBAR | listbox::SELECT_ON_LEFT_CLICK;
                w.wbits(l + listbox::FLAGS, bits, bits)?;
            }
        }
        if shop_list != 0 {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[shop_list, 0])?;
        }
        // The sell list starts hidden (its visible bit cleared).
        gui_menu::set_visible(w, &p, "LB_INVITEMS", false)?;
        w.reset_scratch();
        Ok(Store {
            shop: Entries::new(shop_list, entry_vtable),
            sell: Entries::new(sell_list, entry_vtable),
            desc,
            p,
            store: 0,
            pc: 0,
            credits: 0,
            tab: 0,
            kind: 3,
            selling: false,
            shop_rows: Vec::new(),
            sell_rows: Vec::new(),
            locked: None,
            last_row_click: None,
            double_rule: crate::double_click::system_rule(),
            rebuild_sell: false,
            pending_sell_preserve: None,
            pending: None,
            modal_msg: None,
            logged: Default::default(),
        })
    }

    /// The store and the pc the screen is opened for.
    pub fn target(&mut self, store: u32, pc: u32) {
        self.store = store;
        self.pc = pc;
    }

    fn thing_store<'a>(&self, r: &'a Runner) -> Option<&'a tsl_world::Store> {
        match r.thing(self.store) {
            Some(Thing::Store(st)) => Some(st),
            _ => None,
        }
    }

    /// The creature whose items the sell list shows: party slot 0 (CSWParty::GetCharacter(0)).
    fn leader(&self, r: &Runner) -> u32 {
        menu_data::party(r).first().copied().unwrap_or(self.pc)
    }

    fn level(&self, r: &Runner) -> Option<i32> {
        let id = r.server.party.controlled_creature();
        menu_data::creature(r, id).map(menu_data::level)
    }

    fn sort_key(r: &Runner, item: &tsl_world::Item) -> u8 {
        menu_data::base_int(r, item.base_item, "storepanelsort") as u8
    }

    fn entry_of(w: &mut MemWorld<ResHost>, cx: &mut Ctx, item: &tsl_world::Item, wearer: i32) -> EntryItem {
        let mut name = menu_data::item_name(&mut w.host, item, cx.player);
        if wearer != LOOSE {
            // : " (" + the GUI string 0x7e5a + ")" after the name of a worn item.
            name.extend_from_slice(b" (");
            name.extend_from_slice(&menu_data::gui_string(&w.host, 0x7e5a));
            name.extend_from_slice(b")");
        }
        EntryItem { id: item.object.id.0, name, icon: menu_data::item_icon(cx.runner, item), stack: item.stack_size, equipped: false, new: false, mark: 0 }
    }

    /// : the credits (the creature's gold; the party's for a member) in LBL_CREDITS_VALUE.
    fn show_credits(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let pc = self.pc;
        let world = SimItems::new(cx.runner);
        if let Ok(g) = world.gold(pc) {
            self.credits = g;
            gui_menu::set_text(w, &self.p, "LBL_CREDITS_VALUE", g.to_string().as_bytes())?;
        }
        Ok(())
    }

    fn clear_texts(&self, w: &mut MemWorld<ResHost>) -> Res<()> {
        for t in ["LBL_COST_VALUE", "LBL_STOCK_VALUE", "LBL_ONHAND_VALUE"] {
            gui_menu::set_text(w, &self.p, t, b"")?;
        }
        self.desc.set(w, b"")
    }

    fn clear_double_click(&mut self) {
        self.last_row_click = None;
    }

    fn read_scroll_top(w: &mut MemWorld<ResHost>, list: u32) -> Res<i32> {
        if list == 0 {
            return Ok(0);
        }
        Ok(i32::from(w.ri16(list + listbox::TOP)?))
    }

    fn active_list(&self) -> u32 {
        if self.selling { self.sell.list } else { self.shop.list }
    }

    fn sync_locked_highlight(&self, w: &mut MemWorld<ResHost>, locked: Option<usize>) -> Res<()> {
        let entries = if self.selling { &self.sell.entries } else { &self.shop.entries };
        for (idx, &ctrl) in entries.iter().enumerate() {
            let bit = if locked == Some(idx) { control::ACTIVE } else { 0 };
            w.wbits(ctrl + control::FLAGS, control::ACTIVE, bit)?;
        }
        Ok(())
    }

    /// Re-synchronizes `listbox::SELECTED` and visual `control::ACTIVE` to `locked` without
    /// altering `listbox::TOP` (so passive hover or an aborted drag never scrolls or steals selection).
    fn restore_locked_without_scrolling(&self, w: &mut MemWorld<ResHost>, locked: Option<usize>) -> Res<()> {
        let list = self.active_list();
        if list != 0 {
            let sel = locked.map_or(-1i16, |i| i as i16);
            w.w16(list + listbox::SELECTED, sel as u16)?;
        }
        self.sync_locked_highlight(w, locked)
    }

    fn selected_index(&self, w: &mut MemWorld<ResHost>) -> Res<Option<usize>> {
        let rows = self.current_rows();
        if let Some(i) = self.locked.filter(|&i| i < rows.len()) {
            return Ok(Some(i));
        }
        Ok(gui_menu::selected(w, self.active_list())?.map(|(i, _)| i).filter(|&i| i < rows.len()))
    }

    fn is_double_click(&self, index: usize, item_id: u32, pos: (i32, i32), now: std::time::Instant) -> bool {
        let Some(prev) = self.last_row_click else { return false };
        if prev.selling != self.selling || prev.index != index || prev.item_id != item_id {
            return false;
        }
        let elapsed_ms = now.saturating_duration_since(prev.at).as_millis();
        let dx = pos.0.wrapping_sub(prev.pos.0);
        let dy = pos.1.wrapping_sub(prev.pos.1);
        let rule = crate::double_click::Rule {
            time_ms: self.double_rule.time_ms.max(200),
            width: self.double_rule.width.max(12),
            height: self.double_rule.height.max(12),
        };
        crate::double_click::is_double(elapsed_ms, dx, dy, rule)
    }

    fn apply_list_selection_and_scroll(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, is_sell: bool, preserve: Option<PreserveListState>) -> Res<()> {
        if self.selling != is_sell {
            return Ok(());
        }
        let list = if is_sell { self.sell.list } else { self.shop.list };
        let rows = if is_sell { &self.sell_rows } else { &self.shop_rows };
        if rows.is_empty() {
            self.locked = None;
            gui_menu::select(w, list, -1)?;
            self.sync_locked_highlight(w, None)?;
            self.clear_texts(w)?;
            return Ok(());
        }
        let target_idx = match preserve {
            Some(p) => rows
                .iter()
                .position(|r| r.item == p.item_id)
                .unwrap_or_else(|| p.index.min(rows.len() - 1)),
            None => 0,
        };
        gui_menu::select(w, list, target_idx as i32)?;
        if let Some(p) = preserve
            && list != 0
        {
            let visible = i32::from(w.ri16(list + listbox::VISIBLE)?).max(1);
            let count = w.ri32(list + listbox::ITEM_COUNT)?;
            let max_top = (count - visible).max(0);
            let mut top = p.top.clamp(0, max_top);
            let sel = target_idx as i32;
            if sel < top {
                top = sel;
            } else if sel >= top + visible {
                top = (sel - visible + 1).clamp(0, max_top);
            }
            w.w16(list + listbox::TOP, top as i16 as u16)?;
            w.tcall(tsl_gui::funcs::controls::F_LISTBOX_ORGANIZE, list, &[])?;
            w.reset_scratch();
        }
        self.locked = Some(target_idx);
        self.sync_locked_highlight(w, Some(target_idx))?;
        self.describe(w, cx, target_idx)
    }

    /// : the shop's list.
    fn fill_shop(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.fill_shop_preserving(w, cx, None)
    }

    fn fill_shop_preserving(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, preserve: Option<PreserveListState>) -> Res<()> {
        let items: Vec<tsl_world::Item> = self.thing_store(cx.runner).map(|s| s.inventory.iter().filter(|i| i.flags & item_flags::DELETING == 0).cloned().collect()).unwrap_or_default();
        let keys: Vec<u8> = items.iter().map(|i| Self::sort_key(cx.runner, i)).collect();
        let mut rows = Vec::new();
        let mut entries = Vec::new();
        for i in panel_order(&keys) {
            let it = &items[i];
            if !tab_passes(self.tab, menu_data::equipable_slots(cx.runner, it.base_item)) {
                continue;
            }
            rows.push(Row { item: it.object.id.0, wearer: LOOSE });
            entries.push(Self::entry_of(w, cx, it, LOOSE));
        }
        self.shop.set(w, &entries)?;
        self.shop_rows = rows;
        self.apply_list_selection_and_scroll(w, cx, false, preserve)?;
        let line = format!("store: shop list, tab {}, {} items: {}", self.tab, entries.len(), Self::names(&entries));
        if self.logged[0] != line {
            cx.log.push(line.clone());
            self.logged[0] = line;
        }
        Ok(())
    }

    /// : the party's list: what the leader wears (slot bits 0-19 but the creature's
    /// own weapons and hide), then the party's repository by StorePanelSort.
    fn fill_sell(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.fill_sell_preserving(w, cx, None)
    }

    fn fill_sell_preserving(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, preserve: Option<PreserveListState>) -> Res<()> {
        let leader = self.leader(cx.runner);
        let mut rows: Vec<(tsl_world::Item, i32)> = Vec::new();
        for bit in 0..20u32 {
            let slot = 1u32 << bit;
            if matches!(slot, 0x4000 | 0x8000 | 0x1_0000 | 0x2_0000) {
                continue;
            }
            if let Some(it) = menu_data::equipped(cx.runner, leader, slot)
                && it.flags & item_flags::DELETING == 0
                && it.object.plot == 0
                && tab_passes(self.tab, menu_data::equipable_slots(cx.runner, it.base_item))
            {
                rows.push((it.clone(), 0));
            }
        }
        let loose: Vec<tsl_world::Item> = menu_data::loose_items(cx.runner, leader)
            .into_iter()
            .filter(|i| i.flags & item_flags::DELETING == 0 && i.object.plot == 0)
            .cloned()
            .collect();
        let keys: Vec<u8> = loose.iter().map(|i| Self::sort_key(cx.runner, i)).collect();
        for i in panel_order(&keys) {
            let it = &loose[i];
            if tab_passes(self.tab, menu_data::equipable_slots(cx.runner, it.base_item)) {
                rows.push((it.clone(), LOOSE));
            }
        }
        let entries: Vec<EntryItem> = rows.iter().map(|(it, wearer)| Self::entry_of(w, cx, it, *wearer)).collect();
        self.sell.set(w, &entries)?;
        self.sell_rows = rows.iter().map(|(it, wearer)| Row { item: it.object.id.0, wearer: *wearer }).collect();
        self.apply_list_selection_and_scroll(w, cx, true, preserve)?;
        let line = format!("store: sell list, tab {}, {} items: {}", self.tab, entries.len(), Self::names(&entries));
        if self.logged[1] != line {
            cx.log.push(line.clone());
            self.logged[1] = line;
        }
        Ok(())
    }

    /// The first rows' names for the log (the party's list runs to hundreds).
    fn names(entries: &[EntryItem]) -> String {
        let mut text = entries.iter().take(8).map(|e| format!("{}{}", String::from_utf8_lossy(&e.name), if e.stack > 1 { format!(" x{}", e.stack) } else { String::new() })).collect::<Vec<_>>().join(" | ");
        if entries.len() > 8 {
            text.push_str(&format!(" | ... {} more", entries.len() - 8));
        }
        text
    }

    /// : the tab buttons coloured (the chosen one in the highlight colour), both lists rebuilt.
    fn show_tab(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        for (i, t) in TABS.iter().enumerate() {
            let c = if i as u8 == self.tab { gui_menu::HIGHLIGHT } else { gui_menu::NORMAL };
            gui_menu::set_default_color(w, &self.p, t, c)?;
        }
        self.fill_sell(w, cx)?;
        self.fill_shop(w, cx)
    }

    /// : the buying view.
    fn buy_view(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.selling = false;
        self.last_row_click = None;
        self.locked = None;
        gui_menu::set_visible(w, &self.p, "LB_INVITEMS", false)?;
        gui_menu::set_visible(w, &self.p, "LB_SHOPITEMS", true)?;
        gui_menu::set_strref(w, &self.p, "BTN_Accept", 0x1ea70)?;
        gui_menu::set_strref(w, &self.p, "LBL_BUYSELL", 0x7d84)?;
        gui_menu::set_strref(w, &self.p, "BTN_Examine", 0xa3d2)?;
        gui_menu::set_strref(w, &self.p, "LBL_COST", 0xa3d7)?;
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[self.shop.list, 0])?;
        w.reset_scratch();
        self.fill_shop(w, cx)
    }

    /// : the selling view.
    fn sell_view(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.selling = true;
        self.last_row_click = None;
        self.locked = None;
        gui_menu::set_visible(w, &self.p, "LB_INVITEMS", true)?;
        gui_menu::set_visible(w, &self.p, "LB_SHOPITEMS", false)?;
        gui_menu::set_strref(w, &self.p, "BTN_Accept", 0x1ea71)?;
        gui_menu::set_strref(w, &self.p, "LBL_BUYSELL", 0x7d82)?;
        gui_menu::set_strref(w, &self.p, "BTN_Examine", 0xa3d1)?;
        gui_menu::set_strref(w, &self.p, "LBL_COST", 0xa3d9)?;
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[self.sell.list, 0])?;
        w.reset_scratch();
        self.fill_sell(w, cx)
    }

    /// : the toggle button by the store's BuySellFlag (shown for 3, hidden for 1 and 2)
    /// and the view the flag names.
    fn kind_view(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let Some(kind) = self.thing_store(cx.runner).map(|s| s.buy_sell_flag) else { return Ok(()) };
        self.kind = kind;
        if !(1..=3).contains(&kind) {
            return Ok(());
        }
        gui_menu::set_visible(w, &self.p, "BTN_Examine", kind == 3)?;
        if kind == 2 { self.sell_view(w, cx) } else { self.buy_view(w, cx) }
    }

    /// : Show Sell List / Show Buy List, for a store that does both.
    fn toggle(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        if self.thing_store(cx.runner).map(|s| s.buy_sell_flag) != Some(3) {
            return Ok(());
        }
        if self.selling { self.buy_view(w, cx) } else { self.sell_view(w, cx) }
    }

    fn current_rows(&self) -> &[Row] {
        if self.selling { &self.sell_rows } else { &self.shop_rows }
    }

    fn find(&self, r: &Runner, row: Row) -> Option<tsl_world::Item> {
        if self.selling {
            menu_data::find_item(r, self.leader(r), row.item).cloned()
        } else {
            self.thing_store(r)?.inventory.iter().find(|i| i.object.id.0 == row.item).cloned()
        }
    }

    /// The prices and counts the hover shows for the row.
    fn describe(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        let Some(row) = self.current_rows().get(index).copied() else { return Ok(()) };
        let Some(item) = self.find(cx.runner, row) else { return Ok(()) };
        let id = item.object.id.0;
        let infinite = item.flags & item_flags::INFINITE != 0;
        let infinite_text = menu_data::gui_string(&w.host, 0xa3df);
        let store = self.store;
        let party: Vec<u32> = menu_data::party(cx.runner).into_iter().take(3).collect();
        let (price, stock, onhand) = {
            let mut world = SimItems::new(cx.runner);
            world.pin_possessor(id);
            let price = if self.selling { tsl_items::store::sell_price(&world, store, id) } else { tsl_items::store::buy_price(&world, store, id) }.unwrap_or(0);
            let party_repo = world.party_repo();
            let store_repo = world.store_repo(store);
            let worn: i32 = party.iter().map(|&m| tsl_items::store::equipped_count(&mut world, m, id).unwrap_or(0)).sum();
            let held = |world: &mut SimItems, repo: Result<_, _>| repo.ok().and_then(|r| tsl_items::store::stack_count(world, r, id).ok()).unwrap_or(0);
            if !self.selling {
                let stock = if infinite { None } else { Some(item.stack_size as i32) };
                let held = held(&mut world, party_repo);
                (price, stock, if held == -1 { None } else { Some(held + worn) })
            } else {
                let held_here = held(&mut world, store_repo);
                let stock = if held_here == -1 { None } else { Some(held_here) };
                let onhand = if infinite {
                    None
                } else {
                    let mut n = worn;
                    if row.wearer != LOOSE {
                        n += -1 + held(&mut world, party_repo);
                    }
                    Some(n + item.stack_size as i32)
                };
                (price, stock, onhand)
            }
        };
        gui_menu::set_text(w, &self.p, "LBL_COST_VALUE", price.to_string().as_bytes())?;
        let show = |v: Option<i32>| v.map_or_else(|| infinite_text.clone(), |n| n.to_string().into_bytes());
        gui_menu::set_text(w, &self.p, "LBL_STOCK_VALUE", &show(stock))?;
        gui_menu::set_text(w, &self.p, "LBL_ONHAND_VALUE", &show(onhand))?;
        let text = menu_data::examine(&mut w.host, cx.tables, cx.runner, &item, cx.player);
        self.desc.set(w, &text)?;
        cx.log.push(format!(
            "store: {} {}: price {price}, stock {}, held {}",
            if self.selling { "sell" } else { "buy" },
            String::from_utf8_lossy(&menu_data::item_name(&mut w.host, &item, cx.player)),
            String::from_utf8_lossy(&show(stock)),
            String::from_utf8_lossy(&show(onhand))
        ));
        Ok(())
    }

    /// A confirmation or notice dialog shown as a real clickable `confirm_p` popup over the store.
    fn message(&mut self, _w: &mut MemWorld<ResHost>, cx: &mut Ctx, text: Vec<u8>, pending: Pending) -> Res<()> {
        cx.log.push(format!("store: message: {}", String::from_utf8_lossy(&text)));
        let cancel = !matches!(pending, Pending::Notice);
        self.modal_msg = Some(gui_menu::Message { text, cancel, token: STORE_CONFIRM_CALLBACK });
        self.pending = Some(pending);
        Ok(())
    }

    fn selected_row(&self, w: &mut MemWorld<ResHost>) -> Res<Option<(usize, Row)>> {
        Ok(self.selected_index(w)?.and_then(|i| self.current_rows().get(i).map(|r| (i, *r))))
    }

    /// : the buy handler (the Buy Item button acts on the selected row).
    fn buy(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, row: Row) -> Res<()> {
        let Some(item) = self.find(cx.runner, row) else { return Ok(()) };
        let id = item.object.id.0;
        let price = {
            let world = SimItems::new(cx.runner);
            tsl_items::store::buy_price(&world, self.store, id).unwrap_or(0)
        };
        if (self.credits as u32) < price {
            let text = menu_data::gui_string(&w.host, 0xa3de);
            return self.message(w, cx, text, Pending::Notice);
        }
        let limit = buy_limit(self.level(cx.runner));
        if limit < price {
            let text = with_custom0(&menu_data::gui_string(&w.host, 0xa424), limit);
            return self.message(w, cx, text, Pending::Buy(id));
        }
        self.do_buy(w, cx, id)
    }

    /// : the gold paid, the item bought, the shop's list built again (preserving selected item &
    /// scroll position), the credits shown.
    fn do_buy(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, item: u32) -> Res<()> {
        self.last_row_click = None;
        let prev_idx = self
            .shop_rows
            .iter()
            .position(|r| r.item == item)
            .or_else(|| self.selected_index(w).ok().flatten())
            .unwrap_or(0);
        let prev_top = Self::read_scroll_top(w, self.shop.list)?;
        let buyer = cx.runner.server.party.controlled_creature();
        let price = {
            let world = SimItems::new(cx.runner);
            tsl_items::store::buy_price(&world, self.store, item).unwrap_or(0)
        };
        let answer = tsl_sim::items::buy_from_store(cx.runner, self.store, item, buyer);
        if answer.is_some() {
            play(w, 9);
        }
        self.show_credits(w, cx)?;
        cx.log.push(format!("store: bought {item:#x} for {price}: answer {answer:?}, credits {}", self.credits));
        self.fill_shop_preserving(
            w,
            cx,
            Some(PreserveListState { item_id: item, index: prev_idx, top: prev_top }),
        )
    }

    /// : the sell handler.
    fn sell(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, row: Row) -> Res<()> {
        let Some(item) = self.find(cx.runner, row) else { return Ok(()) };
        if item.object.plot != 0 {
            return Ok(());
        }
        let id = item.object.id.0;
        let limit = sell_limit(self.level(cx.runner));
        if row.wearer == LOOSE {
            let price = {
                let world = SimItems::new(cx.runner);
                tsl_items::store::sell_price(&world, self.store, id).unwrap_or(0)
            };
            if limit < price {
                let text = with_custom0(&menu_data::gui_string(&w.host, 0xa401), limit);
                return self.message(w, cx, text, Pending::Sell(id, LOOSE));
            }
            return self.do_sell(w, cx, id, LOOSE);
        }
        // A worn item: the appearance's EquipSlotsLocked bits (appearances.2da) refuse the slot.
        let leader = self.leader(cx.runner);
        let appearance = menu_data::creature(cx.runner, leader).map_or(0, |c| c.appearance.appearance_type as i32);
        let locked = cx.tables.int(&w.host, "appearance", appearance, "equipslotslocked").unwrap_or(0) as u32;
        let slot = menu_data::creature(cx.runner, leader).and_then(|c| c.equipment.iter().find(|(_, i)| i.object.id.0 == id).map(|(b, _)| *b)).unwrap_or(0);
        if locked != 0 && slot & locked != 0 {
            let text = menu_data::gui_string(&w.host, 0x1eabc);
            return self.message(w, cx, text, Pending::Notice);
        }
        let text = menu_data::gui_string(&w.host, 0x19da8);
        self.message(w, cx, text, Pending::Sell(id, row.wearer))
    }

    fn do_sell(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, item: u32, wearer: i32) -> Res<()> {
        self.last_row_click = None;
        let leader = self.leader(cx.runner);
        // Never allow selling quest/plot items (which `store_acquire_item` drops without returning!).
        if menu_data::find_item(cx.runner, leader, item).is_some_and(|it| it.object.plot != 0) {
            return Ok(());
        }
        let prev_idx = self
            .sell_rows
            .iter()
            .position(|r| r.item == item)
            .or_else(|| self.selected_index(w).ok().flatten())
            .unwrap_or(0);
        let prev_top = Self::read_scroll_top(w, self.sell.list)?;
        let preserve = PreserveListState { item_id: item, index: prev_idx, top: prev_top };
        if wearer != LOOSE {
            let ok = cx.runner.run_unequip(leader, item, tsl_items::INVALID, 0, 1, 1);
            cx.log.push(format!("store: unequip {item:#x}: {}", if ok { "done" } else { "refused" }));
            self.rebuild_sell = true;
            self.pending_sell_preserve = Some(preserve);
        }
        let price = {
            let world = SimItems::new(cx.runner);
            tsl_items::store::sell_price(&world, self.store, item).unwrap_or(0)
        };
        let sold = tsl_sim::items::sell_to_store(cx.runner, self.store, item);
        if sold.is_some() {
            play(w, 0xb);
        }
        self.show_credits(w, cx)?;
        cx.log.push(format!("store: sold {item:#x} for {price}: to the store {sold:?}, credits {}", self.credits));
        if !self.rebuild_sell {
            self.fill_sell_preserving(w, cx, Some(preserve))?;
        }
        Ok(())
    }

    fn accept_pending(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, yes: bool) -> Res<()> {
        let Some(p) = self.pending.take() else { return Ok(()) };
        self.last_row_click = None;
        // The description box shows the selected row again.
        if let Some((i, _)) = self.selected_row(w)? {
            self.describe(w, cx, i)?;
        } else {
            self.desc.set(w, b"")?;
        }
        if !yes {
            return Ok(());
        }
        match p {
            Pending::Buy(item) => self.do_buy(w, cx, item),
            Pending::Sell(item, wearer) => self.do_sell(w, cx, item, wearer),
            Pending::Notice => Ok(()),
        }
    }

    fn act_on(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, row: Row) -> Res<()> {
        play(w, 0);
        if self.selling { self.sell(w, cx, row) } else { self.buy(w, cx, row) }
    }

    fn set_tab(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, tab: u8) -> Res<()> {
        self.tab = tab;
        self.last_row_click = None;
        self.locked = None;
        self.show_tab(w, cx)
    }

    #[cfg(test)]
    /// The text in LBL_CREDITS_VALUE, for tests.
    pub fn credits(&self) -> i32 {
        self.credits
    }

    #[cfg(test)]
    pub fn rows(&self) -> (&[Row], &[Row]) {
        (&self.shop_rows, &self.sell_rows)
    }

    #[cfg(test)]
    pub fn is_selling(&self) -> bool {
        self.selling
    }

    #[cfg(test)]
    pub fn active_list_control(&self) -> u32 {
        self.active_list()
    }

    #[cfg(test)]
    pub fn active_entries(&self) -> &[u32] {
        if self.selling { &self.sell.entries } else { &self.shop.entries }
    }

    #[cfg(test)]
    pub fn locked_row(&self) -> Option<usize> {
        self.locked
    }

    #[cfg(test)]
    pub fn set_double_rule_for_test(&mut self, rule: crate::double_click::Rule) {
        self.double_rule = rule;
    }

    #[cfg(test)]
    pub fn backdate_last_click_for_test(&mut self, elapsed: std::time::Duration) {
        if let Some(click) = self.last_row_click.as_mut() {
            click.at = std::time::Instant::now() - elapsed;
        }
    }
}

impl Screen for Store {
    fn panel(&self) -> &Panel {
        &self.p
    }

    /// virtual method: the toggle by the store's kind, the filter 0, both lists, the
    /// credits, and the buying view.
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.pending = None;
        self.modal_msg = None;
        self.locked = None;
        self.last_row_click = None;
        self.pending_sell_preserve = None;
        self.logged = Default::default();
        self.kind_view(w, cx)?;
        self.tab = 0;
        self.show_tab(w, cx)?;
        self.show_credits(w, cx)?;
        // Keep sell-only merchants (`buy_sell_flag == 2`) in Sell view rather than locking them in Buy.
        if self.kind == 2 {
            self.sell_view(w, cx)?;
        } else {
            self.buy_view(w, cx)?;
        }
        self.rebuild_sell = false;
        let name = self.thing_store(cx.runner).map(|s| menu_data::loc_text(&w.host, &s.loc_name)).unwrap_or_default();
        cx.log.push(format!("store: {} (kind {}) open for {:#x}: credits {}", String::from_utf8_lossy(&name), self.kind, self.pc, self.credits));
        Ok(())
    }

    /// virtual method: a sell list marked for a rebuild is built (once) before the draw.
    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        if self.rebuild_sell {
            let preserve = self.pending_sell_preserve.take();
            self.fill_sell_preserving(w, cx, preserve)?;
            self.rebuild_sell = false;
        }
        Ok(())
    }

    /// virtual method.
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        if self.pending.is_some() {
            self.accept_pending(w, cx, event == gui_menu::EV_ACCEPT)?;
            return Ok(Act::Done);
        }
        match event {
            0x28 | 0x2d | 0x2e | gui_menu::EV_ESCAPE => {
                self.last_row_click = None;
                play(w, 0);
                Ok(Act::Close)
            }
            0x29 => {
                self.last_row_click = None;
                play(w, 0);
                self.toggle(w, cx)?;
                Ok(Act::Done)
            }
            0x2a => {
                self.set_tab(w, cx, (self.tab + 1) & 3)?;
                Ok(Act::Done)
            }
            0x2f | gui_menu::EV_LEFT => {
                let t = self.tab.saturating_sub(1);
                self.set_tab(w, cx, t)?;
                Ok(Act::Done)
            }
            0x30 | gui_menu::EV_RIGHT => {
                let t = (self.tab + 1).min(3);
                self.set_tab(w, cx, t)?;
                Ok(Act::Done)
            }
            0x39 | 0x3a => {
                // The description list scrolls: its virtual is handed
                // events 0x31 / 0x32 (not the panel, which would move the item list's selection).
                w.vcall(self.desc.list, 0x3c, &[if event == 0x39 { gui_menu::EV_UP } else { gui_menu::EV_DOWN }, 1]).ok();
                w.reset_scratch();
                Ok(Act::Done)
            }
            gui_menu::EV_ACCEPT => {
                self.last_row_click = None;
                if let Some((_, row)) = self.selected_row(w)? {
                    self.act_on(w, cx, row)?;
                }
                Ok(Act::Done)
            }
            gui_menu::EV_WHEEL_UP | gui_menu::EV_WHEEL_DOWN => {
                self.last_row_click = None;
                let hover = w.r32(w.manager + tsl_gui::obj::manager::HOVER).unwrap_or(0);
                let target = if hover == self.desc.list || hover == self.desc.label {
                    self.desc.list
                } else if self.selling {
                    self.sell.list
                } else {
                    self.shop.list
                };
                if target != 0 {
                    let _ = w.vcall(target, 0x3c, &[event, 1]);
                    w.reset_scratch();
                }
                Ok(Act::Done)
            }
            gui_menu::EV_UP | gui_menu::EV_DOWN => {
                self.last_row_click = None;
                w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.p.panel, &[event, 1])?;
                w.reset_scratch();
                let list = self.active_list();
                if let Some((i, _)) = gui_menu::selected(w, list)? {
                    self.locked = Some(i);
                    self.sync_locked_highlight(w, Some(i))?;
                    self.describe(w, cx, i)?;
                }
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        if self.pending.is_some() {
            self.accept_pending(w, cx, false)?;
            return Ok(Act::Done);
        }
        let tag = self.p.tag(c).unwrap_or("").to_string();
        if let Some(i) = TABS.iter().position(|t| *t == tag) {
            play(w, 0);
            self.set_tab(w, cx, i as u8)?;
            return Ok(Act::Done);
        }
        match tag.as_str() {
            "BTN_Cancel" => {
                self.last_row_click = None;
                play(w, 0);
                Ok(Act::Close)
            }
            "BTN_Examine" => {
                self.last_row_click = None;
                self.toggle(w, cx)?;
                Ok(Act::Done)
            }
            "BTN_Accept" => {
                self.last_row_click = None;
                if let Some((_, row)) = self.selected_row(w)? {
                    self.act_on(w, cx, row)?;
                }
                Ok(Act::Done)
            }
            "LB_SHOPITEMS" | "LB_INVITEMS" => {
                // Clicking empty listbox border/padding outside an item row never buys or steals selection.
                self.last_row_click = None;
                let keep = self.selected_index(w)?;
                self.restore_locked_without_scrolling(w, keep)?;
                Ok(Act::Done)
            }
            _ => {
                let entries = if self.selling { &self.sell } else { &self.shop };
                if let Some(i) = entries.index_of(c)
                    && let Some(row) = self.current_rows().get(i).copied()
                {
                    let m = w.manager;
                    let mx = w.ri32(m + tsl_gui::obj::manager::MOUSE_X).unwrap_or(0);
                    let my = w.ri32(m + tsl_gui::obj::manager::MOUSE_Y).unwrap_or(0);
                    let now = std::time::Instant::now();
                    let double_click = self.is_double_click(i, row.item, (mx, my), now);
                    let list = self.active_list();
                    self.locked = Some(i);
                    gui_menu::select(w, list, i as i32)?;
                    self.sync_locked_highlight(w, Some(i))?;
                    self.describe(w, cx, i)?;
                    if double_click {
                        self.last_row_click = None;
                        self.act_on(w, cx, row)?;
                    } else {
                        self.last_row_click = Some(RowClick {
                            selling: self.selling,
                            index: i,
                            item_id: row.item,
                            pos: (mx, my),
                            at: now,
                        });
                        play(w, 0);
                    }
                }
                Ok(Act::Done)
            }
        }
    }

    fn take_message(&mut self) -> Option<gui_menu::Message> {
        self.modal_msg.take()
    }

    fn answered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, token: u32, ok: bool) -> Res<Act> {
        if token == STORE_CONFIRM_CALLBACK {
            self.accept_pending(w, cx, ok)?;
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _c: u32) -> Res<()> {
        if self.pending.is_some() {
            return Ok(());
        }
        // Vanilla KOTOR II store behavior: passive mouse hover NEVER changes the selected item or
        // swaps Cost / Stock / On-Hand / Description away from the clicked row.
        let keep = self.selected_index(w)?;
        self.restore_locked_without_scrolling(w, keep)
    }

    fn left(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _c: u32) -> Res<()> {
        if self.pending.is_some() {
            return Ok(());
        }
        let keep = self.selected_index(w)?;
        self.restore_locked_without_scrolling(w, keep)
    }
}

// --- the container window ---------------------------------------------------------------------------------

const CONTAINER_LOADS: [&str; 10] = ["LBL_MESSAGE", "LBL_BUTTON", "LBL_OK", "LB_ITEMS", "LBL_B", "LBL_X", "LBL_CANCEL", "BTN_OK", "BTN_GIVEITEMS", "BTN_CANCEL"];

pub struct Container {
    p: Panel,
    items: Entries,
    placeable: u32,
    opener: u32,
    /// The BOOL the open message carried: the container held items.
    has_items: bool,
    /// bit 0: the container's items are showing (else the party's).
    taking: bool,
    /// bits 1 and 2: the party's list is rebuilt by virtual method a frame after an
    /// item was given (bit 2 is cleared first, then bit 1 rebuilds).
    refresh_give: bool,
    give_wait: bool,
    shown: Vec<u32>,
    /// (Shift held, 0xdd / 0xde): a give takes the entry's count instead of one.
    pub alternate: bool,
    /// Where virtual method put the mouse, for the
    /// host to move the system cursor.
    pub mouse_warp: Option<(i32, i32)>,
}

const ENTRY_COUNT_TEXT: u32 = 0x178;

/// : the entry's count text as CExoString::AsINT
/// reads it (atoi: leading blanks and a sign, the digits, 0 for none), 1 when the text is empty.
pub fn entry_count(text: &[u8]) -> i32 {
    if text.is_empty() || text[0] == 0 {
        return 1;
    }
    let mut i = text.iter().position(|&c| !matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')).unwrap_or(text.len());
    let negative = text.get(i) == Some(&b'-');
    if matches!(text.get(i), Some(b'-' | b'+')) {
        i += 1;
    }
    let mut v: i32 = 0;
    while let Some(&c) = text.get(i).filter(|c| c.is_ascii_digit()) {
        v = v.wrapping_mul(10).wrapping_add(i32::from(c - b'0'));
        i += 1;
    }
    if negative { v.wrapping_neg() } else { v }
}

impl Container {
    pub fn new(w: &mut MemWorld<ResHost>, entry_vtable: u32) -> Res<Container> {
        let loads: Vec<(&str, u32)> = CONTAINER_LOADS.iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "container_p", &loads)?;
        for tag in ["BTN_OK", "BTN_GIVEITEMS", "BTN_CANCEL"] {
            if let Some(btn) = p.get(tag) {
                w.wbits(btn + control::FLAGS, control::HIGHLIGHTS, 0)?;
            }
        }
        let list = p.get("LB_ITEMS").unwrap_or(0);
        // The constructor: list flags bit 9, its item-only flag, then CenterPanel.
        if list != 0 {
            w.wbits(list + listbox::FLAGS, 0x200, 0x200)?;
        }
        w.tcall(0x0040_ea00, p.panel, &[])?;
        w.reset_scratch();
        Ok(Container { items: Entries::with_label_proto(list, entry_vtable), p, placeable: 0, opener: 0, has_items: false, taking: true, refresh_give: false, give_wait: false, shown: Vec::new(), alternate: false, mouse_warp: None })
    }

    /// The window's open message (CSWCMessage::HandleServerToPlayerGuiInfoPopupMessage ->
    /// -> ): the placeable, who opened it, whether it holds items.
    pub fn target(&mut self, placeable: u32, opener: u32, has_items: bool) {
        self.placeable = placeable;
        self.opener = opener;
        self.has_items = has_items;
    }

    fn text(w: &mut MemWorld<ResHost>, a: u32, b: u32) -> Vec<u8> {
        // "Switch To" + " " + the other view's name (GUI strings 0xbb0c and a or b).
        let mut t = menu_data::gui_string(&w.host, 0xbb0c);
        t.push(b' ');
        t.extend_from_slice(&menu_data::gui_string(&w.host, if a < b { a } else { b }));
        t
    }

    /// : the container's items.
    fn show_take(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.taking = true;
        // The take view's entries don't pulse.
        self.items.pulsing = false;
        self.items.entries.clear();
        let (items, appearance): (Vec<tsl_world::Item>, i32) = match cx.runner.thing(self.placeable) {
            Some(Thing::Placeable(p)) => (p.inventory.clone(), p.appearance as i32),
            _ => (Vec::new(), 0),
        };
        let entries: Vec<EntryItem> = items
            .iter()
            .map(|it| EntryItem { id: it.object.id.0, name: menu_data::item_name(&mut w.host, it, cx.player), icon: menu_data::item_icon(cx.runner, it), stack: it.stack_size, equipped: false, new: false, mark: 0 })
            .collect();
        self.items.set(w, &entries)?;
        self.shown = entries.iter().map(|e| e.id).collect();
        let use_search = cx.tables.int(&w.host, "placeables", appearance, "usesearch").unwrap_or(0) != 0;
        let title = tsl_items::container::title_strref(self.has_items, use_search);
        gui_menu::set_strref(w, &self.p, "LBL_MESSAGE", title)?;
        gui_menu::set_strref(w, &self.p, "BTN_OK", 0x968e)?;
        gui_menu::set_strref(w, &self.p, "LBL_OK", 0x968e)?;
        let switch = Self::text(w, 0x968e, 0x968f);
        let mut t = menu_data::gui_string(&w.host, 0xbb0c);
        t.push(b' ');
        t.extend_from_slice(&menu_data::gui_string(&w.host, 0x968f));
        let _ = switch;
        gui_menu::set_text(w, &self.p, "BTN_GIVEITEMS", &t)?;
        if self.items.list != 0 {
            w.wbits(self.items.list + listbox::FLAGS, 0x200, 0x200)?;
            w.vcall(self.items.list, gui_menu::V_SET_ENABLED, &[0])?;
        }
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[0, 0])?;
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[self.items.list, 0])?;
        w.reset_scratch();
        let tag = match cx.runner.thing(self.placeable) {
            Some(Thing::Placeable(p)) => String::from_utf8_lossy(&p.object.tag).into_owned(),
            _ => String::new(),
        };
        cx.log.push(format!("container: {:#x} ({tag}) holds {} items: {}", self.placeable, entries.len(), entries.iter().map(|e| String::from_utf8_lossy(&e.name).into_owned()).collect::<Vec<_>>().join(" | ")));
        Ok(())
    }

    /// : the party's items (what can be placed in the container); `keep` keeps the
    /// selected row.
    fn show_give(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, keep: bool) -> Res<()> {
        self.taking = false;
        self.items.pulsing = true;
        self.items.entries.clear();
        let before = gui_menu::selected(w, self.items.list)?.map_or(0, |(i, _)| i as i32);
        let items: Vec<tsl_world::Item> = menu_data::party(cx.runner).first().map(|&m| menu_data::loose_items(cx.runner, m).into_iter().filter(|i| i.flags & item_flags::DELETING == 0).cloned().collect()).unwrap_or_default();
        let entries: Vec<EntryItem> = items
            .iter()
            .map(|it| EntryItem { id: it.object.id.0, name: menu_data::item_name(&mut w.host, it, cx.player), icon: menu_data::item_icon(cx.runner, it), stack: it.stack_size, equipped: false, new: false, mark: 0 })
            .collect();
        if self.items.list != 0 {
            w.wbits(self.items.list + listbox::FLAGS, 0x200, 0)?;
            w.vcall(self.items.list, gui_menu::V_SET_ENABLED, &[1])?;
        }
        self.items.set(w, &entries)?;
        self.shown = entries.iter().map(|e| e.id).collect();
        gui_menu::set_strref(w, &self.p, "LBL_MESSAGE", 0x188)?;
        gui_menu::set_strref(w, &self.p, "BTN_OK", 0x968f)?;
        gui_menu::set_strref(w, &self.p, "LBL_OK", 0x968f)?;
        let mut t = menu_data::gui_string(&w.host, 0xbb0c);
        t.push(b' ');
        t.extend_from_slice(&menu_data::gui_string(&w.host, 0x968e));
        gui_menu::set_text(w, &self.p, "BTN_GIVEITEMS", &t)?;
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[0, 0])?;
        w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[self.items.list, 0])?;
        if !entries.is_empty() {
            let at = if keep { before.min(entries.len() as i32 - 1) } else { 0 };
            gui_menu::select(w, self.items.list, at)?;
        }
        w.reset_scratch();
        cx.log.push(format!("container: give view, {} items: {}", entries.len(), entries.iter().map(|e| String::from_utf8_lossy(&e.name).into_owned()).collect::<Vec<_>>().join(" | ")));
        Ok(())
    }

    /// 25/2 and the server's CloseInventory, then the window away. The server's
    /// handler closes it for the player's game object, the creature controlled now.
    fn close(&mut self, cx: &mut Ctx, take_all: bool) -> Act {
        let ok = tsl_sim::items::close_container_from_player(cx.runner, self.placeable, take_all);
        cx.log.push(format!("container: closed {:#x} (take all {take_all}): {} (opened by {:#x})", self.placeable, if ok { "done" } else { "refused" }, self.opener));
        Act::Close
    }

    fn give(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, entry: u32, item: u32) -> Res<()> {
        if entry != 0 && w.r32(entry + tsl_gui::obj::control::LAST_EVENT)? != 0 {
            let sound = w.r8(entry + tsl_gui::obj::control::CLICK_SOUND)?;
            play(w, u32::from(sound));
        }
        let count = if self.alternate && entry != 0 {
            let text = tsl_gui::world::World::exo_get(w, entry + ENTRY_COUNT_TEXT)?;
            entry_count(&text)
        } else {
            1
        };
        let ok = tsl_sim::items::give_items_to(cx.runner, item, self.placeable, count);
        cx.log.push(format!("container: gave {item:#x} x{count}: {}", if ok { "done" } else { "refused" }));
        self.refresh_give = true;
        self.give_wait = true;
        Ok(())
    }

    fn warp_to_ok(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let Some(ok) = self.p.get("BTN_OK") else { return Ok(()) };
        let panel: Vec<i32> = (0..4).map(|i| w.ri32(self.p.panel + 4 + 4 * i)).collect::<Res<_>>()?;
        let button: Vec<i32> = (0..4).map(|i| w.ri32(ok + 4 + 4 * i)).collect::<Res<_>>()?;
        let x = panel[0] + button[0] + (button[0].wrapping_add(button[2]).wrapping_sub(button[0])) / 2;
        let y = panel[1] + button[1] + (button[1].wrapping_add(button[3]).wrapping_sub(button[1])) / 2;
        let m = w.manager;
        w.tcall(0x0041_4150, m, &[])?;
        w.wi32(m + tsl_gui::obj::manager::MOUSE_X, x)?;
        w.wi32(m + tsl_gui::obj::manager::MOUSE_Y, y)?;
        let height = w.ri32(tsl_gui::addr::SCREEN_HEIGHT)?;
        self.mouse_warp = Some((x, height - y - 1));
        w.tcall(0x0041_2c00, m, &[x as u32, y as u32])?;
        w.reset_scratch();
        cx.log.push(format!("container: mouse to BTN_OK ({x}, {y})"));
        Ok(())
    }

    #[cfg(test)]
    pub fn is_taking(&self) -> bool {
        self.taking
    }

    #[cfg(test)]
    pub fn shown(&self) -> &[u32] {
        &self.shown
    }
}

impl Screen for Container {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.refresh_give = false;
        self.show_take(w, cx)
    }

    /// virtual method: after an item was given the party's list is built again, a frame later (bit 2 first
    /// cleared, then bit 1 rebuilds while the give view is up).
    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        if self.give_wait {
            self.give_wait = false;
        } else if self.refresh_give && !self.taking {
            self.refresh_give = false;
            self.show_give(w, cx, true)?;
        }
        Ok(())
    }

    /// virtual method.
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            0x28 | 0x2e | gui_menu::EV_ESCAPE => {
                play(w, 0);
                Ok(self.close(cx, false))
            }
            0x29 => {
                play(w, 0);
                if self.taking { self.show_give(w, cx, false)? } else { self.show_take(w, cx)? }
                Ok(Act::Done)
            }
            // Event 0x2d falls through to accept's take in the take view.
            0x27 | 0x2d if self.taking => {
                play(w, 0);
                Ok(self.close(cx, self.has_items))
            }
            // Case 6 in the give view: PlayGuiSound(0) and nothing else of the switch; the panel's own
            // HandleInputEvent follows, as after every case.
            0x2d => {
                play(w, 0);
                cx.log.push("container: 0x2d in the give view: GUI sound 0, nothing else".into());
                Ok(Act::Pass)
            }
            gui_menu::EV_UP | gui_menu::EV_DOWN => {
                w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.p.panel, &[event, 1])?;
                w.reset_scratch();
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        let tag = self.p.tag(c).unwrap_or("").to_string();
        match tag.as_str() {
            "BTN_OK" => self.input(w, cx, 0x27),
            "BTN_CANCEL" => self.input(w, cx, 0x28),
            "BTN_GIVEITEMS" => self.input(w, cx, 0x29),
            "LB_ITEMS" => {
                if !self.taking
                    && !crate::gui_dialog::over_listbox_scrollbar(w, self.items.list)
                    && let Some((i, entry)) = gui_menu::selected(w, self.items.list)?
                    && let Some(&id) = self.shown.get(i)
                {
                    self.give(w, cx, entry, id)?;
                }
                Ok(Act::Done)
            }
            _ => {
                if !self.taking
                    && let Some(i) = self.items.index_of(c)
                    && let Some(&id) = self.shown.get(i)
                {
                    self.give(w, cx, c, id)?;
                }
                Ok(Act::Done)
            }
        }
    }
}

// --- the host ---------------------------------------------------------------------------------------------

/// Which of the two is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Store,
    Container,
    Bench,
    /// CSWGuiCreateItem (the workbench's creation bench, over the upgrade selection).
    Create,
    /// CSWGuiCreateMedicalItem (the lab station).
    Medical,
    /// CSWGuiSwoopUpgrade (the swoop bike bench).
    Swoop,
    Galaxy,
    Party,
}

/// A message box up over a screen.
#[derive(Clone, Copy, Debug)]
struct Modal {
    panel: u32,
    ok: u32,
    cancel: u32,
    allow_cancel: bool,
    token: u32,
}

/// The modal host the two screens sit in (CGuiInGame's AddPanel(panel, 1, 1) for both): one panel at a
/// time over the scene, taking the input until it closes.
pub struct Trade {
    store: Store,
    container: Container,
    bench: crate::gui_upgrade::Bench,
    create: crate::gui_create::CreateScreen,
    medical: crate::gui_create::CreateScreen,
    swoop: crate::gui_swoop_upgrade::SwoopBench,
    galaxy: crate::gui_galaxy::Galaxy,
    party: crate::gui_party::PartySelection,
    /// The message box up over the screen: its panel, OK, Cancel, the callback's token.
    modal: Option<Modal>,
    pub current: Option<Which>,
    tables: menu_data::Tables,
    log: Vec<String>,
    requests: Vec<gui_menu::Request>,
    /// The options the screens' context carries (the store doesn't read them).
    options: crate::client_options::ClientOptions,
    hover: u32,
    gate: Gate,
    /// CSWGuiCreateItem::virtual method from the selection:, the selection's list built again
    /// (what was made or broken down shows); done by the next frame, which has the simulation.
    refill_selection: bool,
    /// True while a mouse press started on a listbox scrollbar (suppresses click-action on release).
    scrollbar_drag: bool,
    /// True while a mouse press started over a Galaxy Map Space Contract beacon (prevents press/release asymmetry).
    galaxy_beacon_down: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    /// CClientExoApp's input class now.
    pub input_class: i32,
    /// The TogglePauseRequests sent so far.
    pub pause_requests: u32,
    /// The player paused the game himself: no request is sent.
    pub paused_by_player: bool,
}

impl Trade {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Trade> {
        let vt = gui_menu::entry_vtable(w)?;
        let store = Store::new(w, vt)?;
        let container = Container::new(w, vt)?;
        let bench = crate::gui_upgrade::Bench::new(w)?;
        let create = crate::gui_create::CreateScreen::new(w, vt, tsl_items::create::Bench::Components)?;
        let medical = crate::gui_create::CreateScreen::new(w, vt, tsl_items::create::Bench::Chemicals)?;
        let swoop = crate::gui_swoop_upgrade::SwoopBench::new(w)?;
        let galaxy = crate::gui_galaxy::Galaxy::new(w)?;
        let party = crate::gui_party::PartySelection::new(w)?;
        w.reset_scratch();
        Ok(Trade { store, container, bench, create, medical, swoop, galaxy, party, modal: None, current: None, tables: menu_data::Tables::default(), log: Vec::new(), requests: Vec::new(), options: Default::default(), hover: 0, gate: Gate::default(), refill_selection: false, scrollbar_drag: false, galaxy_beacon_down: false })
    }

    #[cfg(test)]
    pub fn create_screen(&self) -> &crate::gui_create::CreateScreen {
        &self.create
    }

    #[cfg(test)]
    pub fn medical_screen(&self) -> &crate::gui_create::CreateScreen {
        &self.medical
    }

    #[cfg(test)]
    pub fn modal_up(&self) -> bool {
        self.modal.is_some()
    }

    #[cfg(test)]
    pub fn modal_can_cancel(&self) -> bool {
        self.modal.is_some_and(|m| m.allow_cancel)
    }

    /// The pause and input class the benches hold now (the tests read it; the log lines carry the changes).
    #[allow(dead_code)]
    pub fn gate(&self) -> Gate {
        self.gate
    }

    #[cfg(test)]
    pub fn gate_mut(&mut self) -> &mut Gate {
        &mut self.gate
    }

    fn gate_open(&mut self) {
        if !self.gate.paused_by_player {
            self.gate.pause_requests += 1;
        }
        self.gate.input_class = 2;
        self.log.push(format!("bench: input class 2{}, sound stack (4, 0)", if self.gate.paused_by_player { "" } else { ", pause requested" }));
    }

    fn gate_close(&mut self) {
        if !self.gate.paused_by_player {
            self.gate.pause_requests += 1;
        }
        self.gate.input_class = 0;
        self.log.push(format!("bench: input class 0{}", if self.gate.paused_by_player { "" } else { ", pause requested" }));
    }

    pub fn is_open(&self) -> bool {
        self.current.is_some()
    }

    /// Shift held or let go: the container's give takes the entry's count.
    pub fn set_alternate(&mut self, on: bool) {
        self.container.alternate = on;
    }

    /// Where the container window put the system cursor (window pixels, y from the bottom), once: --play hands it to
    /// the window (Overlay::screen_cursor_warp), which moves the system cursor when it has the focus.
    pub fn take_mouse_warp(&mut self) -> Option<(i32, i32)> {
        self.container.mouse_warp.take()
    }

    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    #[cfg(test)]
    pub fn bench(&mut self) -> &mut crate::gui_upgrade::Bench {
        &mut self.bench
    }

    #[cfg(test)]
    pub fn swoop(&self) -> &crate::gui_swoop_upgrade::SwoopBench {
        &self.swoop
    }

    #[cfg(test)]
    pub fn has_modal(&self) -> bool {
        self.modal.is_some()
    }

    #[cfg(test)]
    pub fn store_mut(&mut self) -> &mut Store {
        &mut self.store
    }

    #[cfg(test)]
    pub fn store(&self) -> &Store {
        &self.store
    }

    #[cfg(test)]
    pub fn container(&self) -> &Container {
        &self.container
    }

    fn screen(&mut self) -> Option<&mut dyn Screen> {
        match self.current? {
            Which::Store => Some(&mut self.store),
            Which::Container => Some(&mut self.container),
            Which::Bench => Some(&mut self.bench),
            Which::Create => Some(&mut self.create),
            Which::Medical => Some(&mut self.medical),
            Which::Swoop => Some(&mut self.swoop),
            Which::Galaxy => Some(&mut self.galaxy),
            Which::Party => Some(&mut self.party),
        }
    }

    pub(crate) fn with_screen<R>(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, f: impl FnOnce(&mut dyn Screen, &mut MemWorld<ResHost>, &mut Ctx) -> Res<R>) -> Res<Option<R>> {
        let member = menu_data::party(runner).first().copied().unwrap_or(0);
        let Some(which) = self.current else { return Ok(None) };
        let screen: &mut dyn Screen = match which {
            Which::Store => &mut self.store,
            Which::Container => &mut self.container,
            Which::Bench => &mut self.bench,
            Which::Create => &mut self.create,
            Which::Medical => &mut self.medical,
            Which::Swoop => &mut self.swoop,
            Which::Galaxy => &mut self.galaxy,
            Which::Party => &mut self.party,
        };
        let mut cx = Ctx { runner, tables: &mut self.tables, player, member, log: &mut self.log, requests: &mut self.requests, options: &mut self.options };
        f(screen, w, &mut cx).map(Some)
    }

    fn add(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let panel = self.screen().map_or(0, |s| s.panel().panel);
        let m = w.manager;
        // adds the store as AddPanel(panel, 3, 1) and plays GUI sound 4
        // adds the container as AddPanel(panel, 1, 1).
        let kind = if matches!(self.current, Some(Which::Store | Which::Bench | Which::Create | Which::Medical | Which::Swoop | Which::Galaxy | Which::Party)) { 3 } else { 1 };
        w.tcall(gui_menu::F_ADD_PANEL, m, &[panel, kind, 1])?;
        if matches!(self.current, Some(Which::Store | Which::Galaxy | Which::Party)) {
            play(w, 4);
        }
        w.reset_scratch();
        self.hover = 0;
        self.scrollbar_drag = false;
        self.galaxy_beacon_down = false;
        Ok(())
    }

    /// OpenStore's client side: the screen made the target's, added and filled.
    pub fn open_store(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, store: u32, pc: u32) -> Res<()> {
        if self.current.is_some() {
            return Ok(());
        }
        self.store.target(store, pc);
        self.current = Some(Which::Store);
        self.add(w)?;
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        Ok(())
    }

    /// ShowUpgradeScreen's client side: the upgrade selection added and filled; an
    /// item the script named opens the upgrade screen on it at once.
    pub fn open_bench(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, open: tsl_sim::workbench::UpgradeOpen) -> Res<()> {
        if self.current.is_some() {
            return Ok(());
        }
        // : an item the script named (not 0x7f000000) has to exist, else nothing opens.
        if open.item != tsl_items::INVALID && !menu_data::item_exists(runner, open.item) {
            self.log.push(format!("bench: item {:#x} is not there; nothing opens", open.item));
            return Ok(());
        }
        self.bench.target(open);
        self.current = Some(Which::Bench);
        self.add(w)?;
        self.gate_open();
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        self.follow_bench(w, runner, player)
    }

    /// The upgrade selection asked for the creation bench (BTN_CREATEITEMS, : AddPanel of
    /// its member CSWGuiCreateItem; the selection opens it at once when its upgrade list is skipped).
    fn follow_bench(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        if self.current == Some(Which::Bench) && self.bench.take_create_request() {
            self.create.from_selection = true;
            self.create.exits_both = self.bench.no_upgrade();
            // CSWGuiUpgradeSelection's constructor passes the character; virtual method copies sOverride2DA to.
            self.create.character_arg = self.bench.opened_for().map_or(tsl_items::INVALID, |o| o.character);
            self.create.override_2da = self.bench.opened_for().map(|o| o.background.clone()).unwrap_or_default();
            self.current = Some(Which::Create);
            self.add(w)?;
            self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        }
        Ok(())
    }

    /// ShowSwoopUpgradeScreen's client side: the bench added (AddPanel(panel, 3, 1)), the pause requested and
    /// input class 2 set as for the other benches, and filled.
    pub fn open_swoop(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        if self.current.is_some() {
            return Ok(());
        }
        self.current = Some(Which::Swoop);
        self.add(w)?;
        self.gate_open();
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        Ok(())
    }

    /// ShowChemicalUpgradeScreen's client side: the lab station's screen added and filled.
    pub fn open_medical(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        self.open_medical_for(w, runner, player, tsl_items::INVALID)
    }

    /// The same for the character the script named (the constructor's creature argument; OBJECT_INVALID: the player's).
    pub fn open_medical_for(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, who: u32) -> Res<()> {
        if self.current.is_some() {
            return Ok(());
        }
        self.medical.from_selection = false;
        self.medical.character_arg = who;
        self.current = Some(Which::Medical);
        self.add(w)?;
        self.gate_open();
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        Ok(())
    }

    /// The creation bench opened by itself (`--gui createitem`).
    pub fn open_create(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        if self.current.is_some() {
            return Ok(());
        }
        self.create.from_selection = false;
        self.create.exits_both = false;
        self.current = Some(Which::Create);
        self.add(w)?;
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        Ok(())
    }

    /// ShowGalaxyMap's client side: the planet selected if it is available, the panel
    /// added (GUI sound 4) and filled.
    pub fn open_galaxy(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, planet: i32) -> Res<()> {
        if self.current.is_some() {
            return Ok(());
        }
        tsl_sim::galaxy::select_planet(runner, planet);
        self.galaxy.request_initial_planet(planet);
        self.current = Some(Which::Galaxy);
        self.add(w)?;
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        self.pump(w, runner, player)
    }

    /// Consumes a pending Malachor V Force Echo event triggered from the Force Sight Galaxy Map.
    pub fn take_malachor_echo_event(&mut self) -> bool {
        self.galaxy.take_malachor_echo_event()
    }

    /// ShowPartySelectionGUI's client side: only while the player plays their own character
    /// does the screen open; the exit script, the forced NPCs and the cancel flag are set, the panel added (GUI sound 4) and filled.
    pub fn open_party(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, open: &tsl_sim::galaxy::PartySelectionOpen) -> Res<bool> {
        if self.current.is_some() || runner.server.party.table.as_ref().is_some_and(|t| t.controlled_npc != -1) {
            return Ok(false);
        }
        self.party.target(open);
        self.current = Some(Which::Party);
        // for a script's screen: a TogglePauseRequest unless the player paused, GUI sound 4 (the
        // add's), AddPanel(3, 1), SetInputClass(2, 1).
        self.party.paused_by_combat = !self.gate.paused_by_player;
        if !self.gate.paused_by_player {
            self.gate.pause_requests += 1;
        }
        self.add(w)?;
        self.gate.input_class = 2;
        self.log.push(format!("party selection: input class 2{}, sound stack (4, 0)", if self.gate.paused_by_player { "" } else { ", pause requested" }));
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        self.pump(w, runner, player)?;
        Ok(true)
    }

    #[cfg(test)]
    pub fn party(&self) -> &crate::gui_party::PartySelection {
        &self.party
    }

    #[cfg(test)]
    pub fn tables_views_off_for_test(&mut self) {
        self.tables.views_off = true;
    }

    /// A message box the screen asked for, put up over it (AddPanel(box, 1, 1)).
    fn pump(&mut self, w: &mut MemWorld<ResHost>, _runner: &mut Runner, _player: &Player) -> Res<()> {
        if self.modal.is_some() {
            return Ok(());
        }
        let Some(msg) = self.screen().and_then(|s| s.take_message()) else { return Ok(()) };
        let colours = self.screen().and_then(|s| s.message_colours());
        let (panel, ok, cancel) = crate::gui_chargen::build_message_box(w, &msg.text, msg.cancel)?;
        if let Some((edge, text)) = colours {
            recolour_box(w, panel, ok, cancel, edge, text)?;
            self.log.push("message box: recoloured".into());
        }
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[panel, 1, 1])?;
        w.reset_scratch();
        self.modal = Some(Modal { panel, ok, cancel, allow_cancel: msg.cancel, token: msg.token });
        self.hover = 0;
        Ok(())
    }

    /// The box's button: it comes down and the screen's callback hears the answer.
    fn answer(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, ok: bool) -> Res<()> {
        let Some(m) = self.modal.take() else { return Ok(()) };
        let mg = w.manager;
        w.tcall(gui_menu::F_REMOVE_PANEL, mg, &[m.panel])?;
        w.reset_scratch();
        self.hover = 0;
        let act = self.with_screen(w, runner, player, |s, w, cx| s.answered(w, cx, m.token, ok))?.unwrap_or(Act::Done);
        self.act(w, act)?;
        self.pump(w, runner, player)
    }

    /// The container window's open message.
    pub fn open_container(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, placeable: u32, opener: u32, has_items: bool) -> Res<()> {
        if self.current.is_some() {
            return Ok(());
        }
        self.container.target(placeable, opener, has_items);
        self.current = Some(Which::Container);
        self.with_screen(w, runner, player, |s, w, cx| s.opened(w, cx))?;
        self.add(w)?;
        // AddPanel runs the panel's virtual method: the mouse to BTN_OK (no controller in the viewer).
        let mut cx = Ctx { runner, tables: &mut self.tables, player, member: 0, log: &mut self.log, requests: &mut self.requests, options: &mut self.options };
        self.container.warp_to_ok(w, &mut cx)?;
        Ok(())
    }

    /// Transactional close with simulation runner: cancels any active Workbench upgrade session
    /// (returning the item held aside and all installed/removed upgrades via `Session::cancel` +
    /// `workbench::put_back` and removing `upgrade_p`) and closes any open container server-side
    /// before tearing down the screen's remaining panels.
    pub fn close_with(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        if let Some(m) = self.modal.take() {
            let mg = w.manager;
            w.tcall(gui_menu::F_REMOVE_PANEL, mg, &[m.panel])?;
            w.reset_scratch();
        }
        if self.current == Some(Which::Create) && self.create.from_selection {
            self.close(w)?;
        }
        if self.current == Some(Which::Bench) {
            // Cancel out of candidate list_view (if open) and Stage::Upgrade so `Bench::back`
            // runs `Session::cancel` + `workbench::put_back` and pops `upgrade_p`.
            for _ in 0..3 {
                if self.bench.stage != crate::gui_upgrade::Stage::Upgrade {
                    break;
                }
                let act = self.with_screen(w, runner, player, |s, w, cx| s.input(w, cx, gui_menu::EV_BACK))?.unwrap_or(Act::Done);
                if act == Act::Close {
                    break;
                }
            }
        }
        if self.current == Some(Which::Container) {
            let _ = self.with_screen(w, runner, player, |s, w, cx| s.input(w, cx, gui_menu::EV_BACK))?;
        }
        self.close(w)
    }

    pub fn close(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let Some(which) = self.current.take() else { return Ok(()) };
        self.scrollbar_drag = false;
        self.galaxy_beacon_down = false;
        if let Some(m) = self.modal.take() {
            let mg = w.manager;
            w.tcall(gui_menu::F_REMOVE_PANEL, mg, &[m.panel])?;
            w.reset_scratch();
        }
        if matches!(which, Which::Create | Which::Medical) {
            // CancelButton: the panel popped; from the selection, Back returns to it
            // unless the selection's list was skipped, which closes it too.
            let (panel, back) = if which == Which::Create { (self.create.panel().panel, self.create.from_selection && !self.create.exits_both) } else { (self.medical.panel().panel, false) };
            let m = w.manager;
            w.tcall(gui_menu::F_REMOVE_PANEL, m, &[panel])?;
            w.reset_scratch();
            self.log.push(format!("{} closed", if which == Which::Create { "creation bench" } else { "lab station" }));
            self.hover = 0;
            // The lab station closes; the bench with its selection skipped closes it as well.
            if which == Which::Medical || (self.create.from_selection && self.create.exits_both) {
                self.gate_close();
            }
            if back {
                self.current = Some(Which::Bench);
                self.refill_selection = true;
            } else if self.create.from_selection && which == Which::Create {
                let panel = self.bench.panel().panel;
                w.tcall(gui_menu::F_REMOVE_PANEL, m, &[panel])?;
                w.reset_scratch();
                self.log.push("workbench closed".into());
            }
            return Ok(());
        }
        if which == Which::Swoop {
            // : the bench's panel popped, the pause request and input class 0 as the other benches close.
            let panel = self.swoop.panel().panel;
            let m = w.manager;
            w.tcall(gui_menu::F_REMOVE_PANEL, m, &[panel])?;
            w.reset_scratch();
            self.log.push("swoop bench closed".into());
            self.gate_close();
            self.hover = 0;
            return Ok(());
        }
        if which == Which::Bench {
            let panel = self.bench.panel().panel;
            let m = w.manager;
            w.tcall(gui_menu::F_REMOVE_PANEL, m, &[panel])?;
            w.reset_scratch();
            self.log.push("workbench closed".into());
            self.hover = 0;
            self.gate_close();
            return Ok(());
        }
        let panel = match which {
            Which::Store => self.store.panel().panel,
            Which::Container => self.container.panel().panel,
            Which::Galaxy => self.galaxy.panel().panel,
            Which::Party => self.party.panel().panel,
            Which::Bench | Which::Create | Which::Medical | Which::Swoop => unreachable!(),
        };
        let m = w.manager;
        w.tcall(gui_menu::F_REMOVE_PANEL, m, &[panel])?;
        w.reset_scratch();
        if matches!(which, Which::Store | Which::Galaxy | Which::Party) {
            play(w, 5);
        }
        if which == Which::Galaxy {
            crate::gui_scene::set_galaxy_echo(w, None);
        }
        if which == Which::Party {
            // The rest of tail for a script's screen: the pause request and the input class.
            for c in self.party.take_calls() {
                match c {
                    crate::gui_party::ClientCall::TogglePause => self.gate.pause_requests += 1,
                    crate::gui_party::ClientCall::InputClass(n) => self.gate.input_class = n,
                    _ => {}
                }
            }
        }
        self.log.push(format!("{} closed", match which { Which::Store => "store", Which::Galaxy => "galaxy map", Which::Party => "party selection", _ => "container" }));
        self.hover = 0;
        Ok(())
    }

    pub fn panels(&self) -> Vec<u32> {
        let mut v = self.screen_panels();
        v.extend(self.modal.map(|m| m.panel));
        v
    }

    /// Screen-specific holographic overlays drawn right after `panels()` (currently Galaxy Map
    /// Galactic Economy telemetry strip & discovered Space Contract sector beacons).
    pub fn overlay_draws(&self, w: &mut MemWorld<ResHost>) -> Vec<tsl_gui::mem::Draw> {
        if self.modal.is_some() {
            return Vec::new();
        }
        match self.current {
            Some(Which::Galaxy) => self.galaxy.overlay_draws(w),
            _ => Vec::new(),
        }
    }

    fn screen_panels(&self) -> Vec<u32> {
        match self.current {
            Some(Which::Store) => vec![self.store.panel().panel],
            Some(Which::Container) => vec![self.container.panel().panel],
            Some(Which::Bench) => vec![self.bench.panel().panel],
            Some(Which::Create) => vec![self.create.panel().panel],
            Some(Which::Medical) => vec![self.medical.panel().panel],
            Some(Which::Swoop) => vec![self.swoop.panel().panel],
            Some(Which::Galaxy) => vec![self.galaxy.panel().panel],
            Some(Which::Party) => vec![self.party.panel().panel],
            None => Vec::new(),
        }
    }

    pub fn controls(&self) -> crate::gui::Controls {
        if let Some(m) = self.modal {
            let mut v = vec![("BTN_OK".to_string(), tsl_gui::snapshot::Class::Button, m.ok)];
            if m.allow_cancel {
                v.push(("BTN_CANCEL".to_string(), tsl_gui::snapshot::Class::Button, m.cancel));
            }
            return v;
        }
        match self.current {
            Some(Which::Store) => self.store.panel().controls.clone(),
            Some(Which::Container) => self.container.panel().controls.clone(),
            Some(Which::Bench) => self.bench.panel().controls.clone(),
            Some(Which::Create) => self.create.panel().controls.clone(),
            Some(Which::Medical) => self.medical.panel().controls.clone(),
            Some(Which::Swoop) => self.swoop.panel().controls.clone(),
            Some(Which::Galaxy) => self.galaxy.panel().controls.clone(),
            Some(Which::Party) => self.party.panel().controls.clone(),
            None => Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn frame(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        self.frame_dt(w, runner, player, 0.0)
    }

    /// The update before the panel is drawn, with the frame's seconds: the upgrade screen's item
    /// model turns by them.
    pub fn frame_dt(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, dt: f32) -> Res<()> {
        if std::mem::take(&mut self.refill_selection) && self.current == Some(Which::Bench) {
            let member = menu_data::party(runner).first().copied().unwrap_or(0);
            let mut cx = Ctx { runner, tables: &mut self.tables, player, member, log: &mut self.log, requests: &mut self.requests, options: &mut self.options };
            self.bench.fill_selection(w, &mut cx)?;
            self.log.push("workbench: the selection's list again".into());
        }
        self.with_screen(w, runner, player, |s, w, cx| s.update(w, cx))?;
        if self.current == Some(Which::Bench) && dt > 0.0 {
            let member = menu_data::party(runner).first().copied().unwrap_or(0);
            let mut cx = Ctx { runner, tables: &mut self.tables, player, member, log: &mut self.log, requests: &mut self.requests, options: &mut self.options };
            self.bench.spin(w, &mut cx, dt)?;
        }
        Ok(())
    }

    fn act(&mut self, w: &mut MemWorld<ResHost>, act: Act) -> Res<()> {
        if act == Act::Close {
            self.close(w)?;
        }
        Ok(())
    }

    pub fn input(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, event: u32) -> Res<()> {
        if self.current.is_none() {
            return Ok(());
        }
        if let Some(m) = self.modal {
            match event {
                0x27 | 0x2d => self.answer(w, runner, player, true)?,
                0x28 | 0x2e | 0xdf => self.answer(w, runner, player, !m.allow_cancel)?,
                _ => {}
            }
            return Ok(());
        }
        let act = self.with_screen(w, runner, player, |s, w, cx| s.input(w, cx, event))?.unwrap_or(Act::Pass);
        self.pump(w, runner, player)?;
        if act == Act::Pass
            && let Some(p) = self.screen().map(|s| s.panel().panel)
        {
            w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, p, &[event, 1])?;
            w.reset_scratch();
            if event == gui_menu::EV_ACCEPT {
                let active = w.r32(p + tsl_gui::obj::panel::ACTIVE)?;
                if active != 0 {
                    let act = self.with_screen(w, runner, player, |s, w, cx| s.clicked(w, cx, active))?.unwrap_or(Act::Done);
                    self.act(w, act)?;
                }
            }
            self.follow_bench(w, runner, player)?;
            self.refresh_hover(w, runner, player)?;
            self.pump(w, runner, player)?;
            return Ok(());
        }
        self.act(w, act)?;
        self.follow_bench(w, runner, player)
    }

    pub fn mouse_moved(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        self.mouse_moved_with(w, runner, player, Vec::new())
    }

    /// The same, with the events delivered to list-box items during `F_MOUSE_MOVE` (`MemWorld::take_events`).
    pub fn mouse_moved_with(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, events: Vec<(u32, u32, u32)>) -> Res<()> {
        if self.current == Some(Which::Galaxy) && self.modal.is_none() {
            let m = w.manager;
            if let (Ok(mx), Ok(my)) = (
                w.ri32(m + tsl_gui::obj::manager::MOUSE_X),
                w.ri32(m + tsl_gui::obj::manager::MOUSE_Y),
            ) {
                self.galaxy.update_hover_pos(w, mx, my);
            }
        }
        self.refresh_hover(w, runner, player)?;
        let _ = self.item_events(w, runner, player, events)?;
        Ok(())
    }

    /// Forwards events that a ListBox delivered to its child row items (hover 0, leave 1, click 0x27)
    /// to the active modal screen. Returns `true` when at least one item click (`0x27`) was handled.
    fn item_events(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, events: Vec<(u32, u32, u32)>) -> Res<bool> {
        if events.is_empty() || self.modal.is_some() || self.current.is_none() {
            return Ok(false);
        }
        let controls = self.controls();
        let named: Vec<u32> = controls.iter().map(|t| t.2).collect();
        let listboxes: Vec<u32> = controls
            .iter()
            .filter(|t| t.1 == tsl_gui::snapshot::Class::ListBox)
            .map(|t| t.2)
            .collect();
        let mut clicked_item = false;
        for (c, event, _flag) in events {
            let parent = w.r32(c + control::PARENT)?;
            let is_list_item = parent != 0 && listboxes.contains(&parent);
            if (!is_list_item && named.contains(&c)) || parent == 0 || !named.contains(&parent) {
                continue;
            }
            match event {
                0 => {
                    self.with_screen(w, runner, player, |s, w, cx| s.hovered(w, cx, c))?;
                }
                1 => {
                    self.with_screen(w, runner, player, |s, w, cx| s.left(w, cx, c))?;
                }
                0x27 => {
                    clicked_item = true;
                    let act = self.with_screen(w, runner, player, |s, w, cx| s.clicked(w, cx, c))?.unwrap_or(Act::Done);
                    self.act(w, act)?;
                    self.follow_bench(w, runner, player)?;
                    self.pump(w, runner, player)?;
                }
                _ => {}
            }
        }
        Ok(clicked_item)
    }

    fn refresh_hover(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player) -> Res<()> {
        let m = w.manager;
        let c = w.r32(m + tsl_gui::obj::manager::HOVER)?;
        if c != self.hover {
            let prev = self.hover;
            self.hover = c;
            if self.modal.is_none() {
                if prev != 0 {
                    self.with_screen(w, runner, player, |s, w, cx| s.left(w, cx, prev))?;
                }
                if c != 0 {
                    self.with_screen(w, runner, player, |s, w, cx| s.hovered(w, cx, c))?;
                }
            }
        }
        Ok(())
    }

    /// A click on a control by tag (headless drives, tests).
    pub fn click_tag(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, tag: &str) -> Res<bool> {
        if self.current == Some(Which::Galaxy)
            && (tag.eq_ignore_ascii_case("FORCE_SIGHT") || tag.eq_ignore_ascii_case("BTN_FORCE_SIGHT"))
        {
            let member = menu_data::party(runner).first().copied().unwrap_or(0);
            let mut cx = Ctx { runner, tables: &mut self.tables, player, member, log: &mut self.log, requests: &mut self.requests, options: &mut self.options };
            return self.galaxy.toggle_force_sight(w, &mut cx);
        }
        let Some(c) = self.controls().iter().find(|t| t.0.eq_ignore_ascii_case(tag)).map(|t| t.2) else { return Ok(false) };
        if let Some(m) = self.modal {
            self.answer(w, runner, player, c == m.ok)?;
            return Ok(true);
        }
        let act = self.with_screen(w, runner, player, |s, w, cx| s.clicked(w, cx, c))?.unwrap_or(Act::Done);
        self.act(w, act)?;
        self.follow_bench(w, runner, player)?;
        self.pump(w, runner, player)?;
        Ok(true)
    }

    /// True while the Galaxy Map screen is the currently active modal screen.
    pub fn is_galaxy_open(&self) -> bool {
        self.current == Some(Which::Galaxy)
    }

    /// Hit-tests discovered Galaxy Map Space Contract beacons symmetrically for mouse down & up.
    fn galaxy_beacon_hit(&self, w: &mut MemWorld<ResHost>, runner: &Runner, gx: i32, gy: i32) -> bool {
        tsl_sim::phase_d::StarfighterMission::ALL.into_iter().any(|m| {
            if !tsl_sim::phase_d::is_mission_discovered(runner, m) {
                return false;
            }
            let (bx, by) = self.galaxy.beacon_screen_pos(w, m);
            let dx = gx - bx;
            let dy = gy - by;
            (dx.abs() <= 16 && dy.abs() <= 16) || (dx.abs() <= 46 && (10..=28).contains(&dy))
        })
    }

    fn is_over_scrollbar(w: &mut MemWorld<ResHost>, c: u32) -> bool {
        if c == 0 {
            return false;
        }
        match tsl_gui::snapshot::Class::of(w, c) {
            Ok(tsl_gui::snapshot::Class::ScrollBar) => true,
            Ok(tsl_gui::snapshot::Class::ListBox) => crate::gui_dialog::over_listbox_scrollbar(w, c),
            _ => false,
        }
    }

    /// The left button on the control under the mouse.
    pub fn click(&mut self, w: &mut MemWorld<ResHost>, runner: &mut Runner, player: &Player, down: bool) -> Res<Option<String>> {
        let m = w.manager;
        let c = w.r32(m + tsl_gui::obj::manager::HOVER)?;
        let cap = if !down { w.r32(m + tsl_gui::obj::manager::CAPTURE)? } else { 0 };
        if !down && cap != 0 && cap != c {
            let _ = w.vcall(cap, crate::gui::V_LMOUSE_UP, &[]);
            w.reset_scratch();
            crate::gui_dialog::clear_capture(w)?;
        }
        // Interactive Galaxy Map Force Sight pill & Space Contract sector beacons sit over `3D_PlanetDisplay`
        // (and open starfield): intercept cleanly so pressing a beacon or pill never leaks capture to an underlying planet button.
        if self.current == Some(Which::Galaxy) && self.modal.is_none() {
            if let (Ok(mx), Ok(my)) = (
                w.ri32(m + tsl_gui::obj::manager::MOUSE_X),
                w.ri32(m + tsl_gui::obj::manager::MOUSE_Y),
            ) {
                if !down && self.galaxy.hit_force_sight_pill(w, mx, my) {
                    let member = menu_data::party(runner).first().copied().unwrap_or(0);
                    let mut cx = Ctx { runner, tables: &mut self.tables, player, member, log: &mut self.log, requests: &mut self.requests, options: &mut self.options };
                    if self.galaxy.toggle_force_sight(w, &mut cx)? {
                        crate::gui_dialog::clear_capture(w)?;
                        return Ok(Some("FORCE_SIGHT_TOGGLE".into()));
                    }
                }
                self.galaxy.update_hover_pos(w, mx, my);
                if down {
                    if self.galaxy_beacon_hit(w, runner, mx, my) {
                        self.galaxy_beacon_down = true;
                        return Ok(Some("PR_SPACE_CONTRACT".into()));
                    }
                    self.galaxy_beacon_down = false;
                } else {
                    let was_beacon = std::mem::take(&mut self.galaxy_beacon_down);
                    if was_beacon || (cap == 0 && self.galaxy_beacon_hit(w, runner, mx, my)) {
                        let member = menu_data::party(runner).first().copied().unwrap_or(0);
                        let mut cx = Ctx { runner, tables: &mut self.tables, player, member, log: &mut self.log, requests: &mut self.requests, options: &mut self.options };
                        if let Some(act) = self.galaxy.click_pos(w, &mut cx, mx, my)? {
                            crate::gui_dialog::clear_capture(w)?;
                            self.act(w, act)?;
                            self.pump(w, runner, player)?;
                            return Ok(Some("PR_SPACE_CONTRACT".into()));
                        }
                        if was_beacon {
                            crate::gui_dialog::clear_capture(w)?;
                            return Ok(None);
                        }
                    }
                }
            }
        }
        if c == 0 {
            if !down {
                w.wbits(m + tsl_gui::obj::manager::FLAGS, 1, 0)?;
                self.scrollbar_drag = false;
                crate::gui_dialog::clear_capture(w)?;
            }
            return Ok(None);
        }
        let on_scrollbar = Self::is_over_scrollbar(w, c);
        if down {
            self.scrollbar_drag = on_scrollbar;
            // Note the left button held (manager::FLAGS bit 0) so SELECT_ON_LEFT_CLICK listboxes
            // emit EV_CLICKED (0x27) on release via listbox_lmouse_up::button_held().
            w.wbits(m + tsl_gui::obj::manager::FLAGS, 1, 1)?;
        }
        let slot = if down { crate::gui::V_LMOUSE_DOWN } else { crate::gui::V_LMOUSE_UP };
        w.take_events();
        w.vcall(c, slot, &[])?;
        w.reset_scratch();
        if !down {
            w.wbits(m + tsl_gui::obj::manager::FLAGS, 1, 0)?;
            crate::gui_dialog::clear_capture(w)?;
        }
        let events = w.take_events();
        let tag = self.controls().iter().find(|t| t.2 == c).map(|t| t.0.clone()).unwrap_or_else(|| "?".into());
        if down {
            return Ok(Some(tag));
        }
        let was_scrollbar = std::mem::take(&mut self.scrollbar_drag);
        if was_scrollbar || on_scrollbar {
            if self.current == Some(Which::Store) {
                self.store.clear_double_click();
            }
            // Scrollbar clicks/drags must only scroll the listbox, never invoke item click actions
            // (e.g. giving away items in Container Give mode or buying in Store mode).
            return Ok(Some(tag));
        }
        if let Some(m) = self.modal {
            if c == m.ok || c == m.cancel {
                self.answer(w, runner, player, c == m.ok)?;
            }
            return Ok(Some(tag));
        }
        let item_clicked = self.item_events(w, runner, player, events)?;
        if !item_clicked {
            let act = self.with_screen(w, runner, player, |s, w, cx| s.clicked(w, cx, c))?.unwrap_or(Act::Done);
            self.act(w, act)?;
            self.follow_bench(w, runner, player)?;
            self.pump(w, runner, player)?;
        }
        self.refresh_hover(w, runner, player)?;
        Ok(Some(tag))
    }
}

fn text_of_planet(w: &MemWorld<ResHost>, row: i32) -> String {
    let mut t = menu_data::Tables::default();
    String::from_utf8_lossy(&t.string(&w.host, "planetary", row, "guitag")).into_owned()
}

/// The object ids of an area's stores, and of its placeables that hold an inventory, in id order, with their tags.
pub type Targets = Vec<(u32, String)>;

pub fn area_targets(r: &Runner) -> (Targets, Targets) {
    let mut stores = Vec::new();
    let mut containers = Vec::new();
    if let Some(a) = r.server.area.as_ref() {
        let mut ids: Vec<_> = a.objects.keys().copied().collect();
        ids.sort();
        for id in ids {
            match a.objects.get(&id) {
                Some(Thing::Store(st)) => stores.push((id.0, String::from_utf8_lossy(&st.object.tag).into_owned())),
                Some(Thing::Placeable(p)) if p.has_inventory != 0 => containers.push((id.0, String::from_utf8_lossy(&p.object.tag).into_owned())),
                _ => {}
            }
        }
    }
    (stores, containers)
}

/// `--gui store[:TAG]` and `--gui container[:TAG]` over a save's simulation: the screen open on the
/// area's store (or the one tagged) or container.
pub struct TradeStandalone {
    pub trade: Trade,
    pub runner: Runner,
    pub player: Player,
}

impl TradeStandalone {
    pub fn open(w: &mut MemWorld<ResHost>, game: &std::path::Path, save: &std::path::Path, kind: &str, tag: Option<&str>) -> Result<TradeStandalone, String> {
        let container = kind == "container";
        let stop = |e: tsl_gui::world::Stop| e.to_string();
        let mut runner = menu_data::runner_for_save(game, save)?;
        let player = menu_data::player_of(&mut runner);
        let mut trade = Trade::new(w).map_err(stop)?;
        let (stores, containers) = area_targets(&runner);
        let pick = |list: &[(u32, String)]| match tag {
            Some(t) => list.iter().find(|(_, x)| x.eq_ignore_ascii_case(t)).map(|x| x.0),
            None => list.first().map(|x| x.0),
        };
        let pc = runner.server.party.controlled_creature();
        if kind == "scriptparty" {
            // `--gui scriptparty[:EXIT,NPC1,NPC2,CANCEL]`: ShowPartySelectionGUI(EXIT, NPC1, NPC2, CANCEL).
            let mut parts = tag.unwrap_or("").split(',');
            let exit = parts.next().unwrap_or("").to_string();
            let mut n = |d: i32| parts.next().and_then(|v| v.trim().parse().ok()).unwrap_or(d);
            let open = tsl_sim::galaxy::PartySelectionOpen { exit_script: exit, forced: [n(-1), n(-1)], can_cancel: n(0) != 0 };
            trade.open_party(w, &mut runner, &player, &open).map_err(stop)?;
        } else if kind == "galaxy" {
            // Optional standalone preview switch (`PR_FORCE_SIGHT=1`): grants Force Sight on the in-memory runner.
            if std::env::var("PR_FORCE_SIGHT").is_ok_and(|v| v == "1") {
                tsl_sim::disturbances::grant_force_sight(&mut runner);
            }
            // Optional QA preview env var to display discovered contracts + active G0-T0 telemetry in `--gui galaxy`.
            if std::env::var_os("PR_GALAXY_PREVIEW_CONTRACTS").is_some() {
                for m in tsl_sim::phase_d::StarfighterMission::ALL {
                    tsl_sim::phase_d::discover_space_mission(&mut runner, m);
                }
            }
            // `--gui galaxy[:PLANET]`: ShowGalaxyMap(PLANET), by number or a word of its GUITag; without one the save's selected planet.
            let planet = match tag {
                Some(t) => t.parse::<i32>().ok().or_else(|| (0..16).find(|&i| text_of_planet(w, i).to_ascii_lowercase().contains(&t.to_ascii_lowercase()))).ok_or_else(|| format!("no planet {t}"))?,
                None => tsl_sim::galaxy::selected_planet(&mut runner),
            };
            trade.open_galaxy(w, &mut runner, &player, planet).map_err(stop)?;
        } else if kind == "createitem" {
            trade.open_create(w, &mut runner, &player).map_err(stop)?;
        } else if kind == "swoopupgrade" {
            // `--gui swoopupgrade`: ShowSwoopUpgradeScreen's client side.
            trade.open_swoop(w, &mut runner, &player).map_err(stop)?;
        } else if kind == "chemical" {
            trade.open_medical(w, &mut runner, &player).map_err(stop)?;
        } else if kind == "upgrade" {
            // `--gui upgrade[:ITEMTAG]`: ShowUpgradeScreen(the item tagged, the player), the screen opened as the client does.
            let item = match tag {
                Some(t) => tsl_sim::workbench::find_by_tag(&runner, t).ok_or_else(|| format!("no item tagged {t} in the party"))?,
                None => tsl_items::INVALID,
            };
            let open = tsl_sim::workbench::UpgradeOpen { item, character: pc, no_creation: false, no_upgrade: false, background: String::new() };
            trade.open_bench(w, &mut runner, &player, open).map_err(stop)?;
        } else if container {
            // Without a tag, the first that holds something.
            let holds = |id: u32| matches!(runner.thing(id), Some(Thing::Placeable(p)) if !p.inventory.is_empty());
            let id = match tag {
                None => containers.iter().map(|c| c.0).find(|&id| holds(id)).or_else(|| pick(&containers)),
                Some(_) => pick(&containers),
            }
            .ok_or("no container in the area")?;
            tsl_sim::items::open_container(&mut runner, id, pc);
            let has = tsl_sim::items::take_container_opens(&mut runner).into_iter().next().is_some_and(|c| c.2);
            trade.open_container(w, &mut runner, &player, id, pc, has).map_err(stop)?;
        } else {
            let id = pick(&stores).ok_or("no store in the area")?;
            trade.open_store(w, &mut runner, &player, id, pc).map_err(stop)?;
        }
        let mut s = TradeStandalone { trade, runner, player };
        s.print_log();
        Ok(s)
    }

    fn print_log(&mut self) {
        for line in self.trade.take_log() {
            println!("{line}");
        }
    }

    pub fn input(&mut self, w: &mut MemWorld<ResHost>, event: u32) -> Res<()> {
        let r = self.trade.input(w, &mut self.runner, &self.player, event);
        self.print_log();
        r
    }

    pub fn mouse_moved(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let r = self.trade.mouse_moved(w, &mut self.runner, &self.player);
        self.print_log();
        r
    }

    pub fn click(&mut self, w: &mut MemWorld<ResHost>, down: bool) -> Res<Option<String>> {
        let r = self.trade.click(w, &mut self.runner, &self.player, down);
        self.print_log();
        r
    }

    pub fn frame(&mut self, w: &mut MemWorld<ResHost>, dt: f32) -> Res<()> {
        let r = self.trade.frame_dt(w, &mut self.runner, &self.player, dt);
        self.print_log();
        r
    }
}

#[allow(dead_code)]
const _FLAGS: u32 = control::VISIBLE;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panels_order_is_ascending_by_key_and_stable() {
        // : each pass takes the items whose key is the current one, then the smallest above.
        assert_eq!(panel_order(&[5, 0, 5, 2, 0]), [1, 4, 3, 0, 2]);
        assert_eq!(panel_order(&[]), Vec::<usize>::new());
        // No item with key 0: the first pass finds none and moves on.
        assert_eq!(panel_order(&[3, 1, 3]), [1, 0, 2]);
        assert_eq!(panel_order(&[255, 0]), [1, 0]);
    }

    #[test]
    fn the_tabs_filter_by_the_equipable_slot_bits() {
        // : weapons 0x30, armour 0x78b, miscellaneous: no slots.
        assert!(tab_passes(0, 0) && tab_passes(0, 0xffff));
        assert!(tab_passes(1, 0x10) && tab_passes(1, 0x20) && !tab_passes(1, 0x2));
        assert!(tab_passes(2, 0x1) && tab_passes(2, 0x2) && tab_passes(2, 0x8) && tab_passes(2, 0x80) && tab_passes(2, 0x100) && tab_passes(2, 0x200) && tab_passes(2, 0x400));
        assert!(!tab_passes(2, 0x10) && !tab_passes(2, 0x4));
        assert!(tab_passes(3, 0) && !tab_passes(3, 0x4));
    }

    #[test]
    fn the_confirmation_limits_are_fifty_a_level() {
        // : level * 0x32, 0x32 with no creature. : level * 0x32 below 0xfb, else 0xfa; 0xfa with none.
        assert_eq!(buy_limit(Some(1)), 50);
        assert_eq!(buy_limit(Some(8)), 400);
        assert_eq!(buy_limit(None), 50);
        assert_eq!(sell_limit(Some(1)), 50);
        assert_eq!(sell_limit(Some(4)), 200);
        assert_eq!(sell_limit(Some(5)), 250);
        assert_eq!(sell_limit(Some(8)), 250);
        assert_eq!(sell_limit(None), 250);
    }

    #[test]
    fn custom_token_zero_is_replaced_where_it_stands() {
        assert_eq!(with_custom0(b"costs more than <CUSTOM0> credits", 150), b"costs more than 150 credits".to_vec());
        assert_eq!(with_custom0(b"none", 1), b"none".to_vec());
    }

    const SAVE: &str = "__REDEMPTION_TEST_SAVES__/301NAR-party";

    /// The GUI's world over the 301NAR-party save's simulation, with a Trade (None without the
    /// install or the save).
    fn setup() -> Option<(MemWorld<ResHost>, Runner, Player, Trade)> {
        let game = tsl_render::steam_install()?;
        let save = std::path::Path::new(SAVE);
        if !save.is_dir() {
            return None;
        }
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("the GUI's world");
        let mut runner = menu_data::runner_for_save(&game, save).expect("the save's simulation");
        let player = menu_data::player_of(&mut runner);
        let mut trade = Trade::new(&mut w).expect("the trade host");
        // The galaxy map's two 3D views each take a GPU device: in parallel tests the 32-bit process runs out of memory.
        trade.tables.views_off = true;
        Some((w, runner, player, trade))
    }

    fn texts(w: &mut MemWorld<ResHost>, trade: &Trade) -> Vec<String> {
        let m = w.manager;
        w.tcall(crate::gui::F_DETERMINE_NEED_TO_DRAW, m, &[]).expect("need to draw");
        for p in trade.panels() {
            w.tcall(crate::gui::F_PANEL_DRAW, p, &[1f32.to_bits()]).expect("draw");
            w.reset_scratch();
        }
        crate::gui_dialog::texts(&w.take_draws())
    }

    fn store_named(r: &Runner, tag: &str) -> u32 {
        area_targets(r).0.into_iter().find(|(_, t)| t.eq_ignore_ascii_case(tag)).expect("the store").0
    }

    fn stock(r: &Runner, store: u32) -> Vec<(u32, u32)> {
        match r.thing(store) {
            Some(Thing::Store(st)) => st.inventory.iter().map(|i| (i.object.id.0, i.stack_size)).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn the_store_opens_on_its_stock_in_panel_order_with_the_partys_credits() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let store = store_named(&r, "kodinstore");
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        let log = trade.take_log().join("\n");
        assert!(log.contains("kind 3"), "{log}");
        let (shop, sell) = trade.store().rows();
        let want: Vec<u32> = match r.thing(store) {
            Some(Thing::Store(st)) => {
                let items: Vec<&tsl_world::Item> = st.inventory.iter().filter(|i| i.flags & item_flags::DELETING == 0).collect();
                let keys: Vec<u8> = items.iter().map(|i| Store::sort_key(&r, i)).collect();
                panel_order(&keys).into_iter().map(|i| items[i].object.id.0).collect()
            }
            _ => panic!("no store"),
        };
        assert_eq!(shop.iter().map(|x| x.item).collect::<Vec<_>>(), want);
        assert!(!trade.store().is_selling());
        // The party's credits, as the table holds them.
        let credits = r.server.party.table.as_ref().map(|t| t.credits).unwrap_or(0);
        assert_eq!(i64::from(trade.store().credits()), credits);
        // The sell list begins with what the leader wears.
        assert!(sell.first().is_some_and(|row| row.wearer == 0));
        let drawn = texts(&mut w, &trade);
        assert!(drawn.iter().any(|t| t.contains(&credits.to_string())), "{drawn:?}");
    }

    #[test]
    fn the_filter_buttons_rebuild_both_lists() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let store = store_named(&r, "kodinstore");
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        let all = trade.store().rows().0.len();
        for (tag, tab) in [("BTN_WEAPONS", 1u8), ("BTN_ARMOR", 2), ("BTN_MISC", 3), ("BTN_ALL", 0)] {
            assert!(trade.click_tag(&mut w, &mut r, &player, tag).expect("click"));
            let shop = trade.store().rows().0.to_vec();
            for row in &shop {
                let base = match r.thing(store) {
                    Some(Thing::Store(st)) => st.inventory.iter().find(|i| i.object.id.0 == row.item).map(|i| i.base_item).unwrap(),
                    _ => 0,
                };
                assert!(tab_passes(tab, menu_data::equipable_slots(&r, base)), "{tag}");
            }
            if tab == 0 {
                assert_eq!(shop.len(), all);
            }
        }
    }

    /// Down moves the selection and the hover text follows it.
    #[test]
    fn down_moves_the_selection_and_the_prices_follow() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let store = store_named(&r, "kodinstore");
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        trade.take_log();
        trade.input(&mut w, &mut r, &player, gui_menu::EV_DOWN).expect("down");
        let log = trade.take_log().join("\n");
        let second = trade.store().rows().0[1].item;
        let name = match r.thing(store) {
            Some(Thing::Store(st)) => st.inventory.iter().find(|i| i.object.id.0 == second).map(|i| menu_data::item_name(&mut w.host, i, &player)).unwrap(),
            _ => panic!(),
        };
        assert!(log.contains(&format!("buy {}:", String::from_utf8_lossy(&name))), "{log}");
    }

    /// and : a purchase takes the price from the party's credits (the
    /// store's mark-up over GetCost), the item leaves the store and joins the party's repository.
    #[test]
    fn buying_pays_the_price_and_moves_the_item() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let store = store_named(&r, "kodinstore");
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        let before = trade.store().credits();
        let (item, _) = (trade.store().rows().0[0].item, 0);
        let price = {
            let world = SimItems::new(&mut r);
            tsl_items::store::buy_price(&world, store, item).unwrap() as i32
        };
        assert!(price > 0 && price < 400, "the first item is one the party buys without a question");
        let stock_before = stock(&r, store);
        let party_before = r.server.party.items.len();
        assert!(trade.click_tag(&mut w, &mut r, &player, "BTN_Accept").expect("click"));
        assert_eq!(trade.store().credits(), before - price);
        assert_eq!(r.server.party.table.as_ref().map(|t| t.credits), Some(i64::from(before - price)));
        let stock_after = stock(&r, store);
        assert_eq!(stock_after.len() + 1, stock_before.len());
        assert!(!stock_after.iter().any(|(i, _)| *i == item));
        assert_eq!(r.server.party.items.len(), party_before + 1);
        assert!(texts(&mut w, &trade).iter().any(|t| *t == (before - price).to_string()));
    }

    /// : an item that costs more than the party holds is refused with 0xa3de and
    /// nothing moves.
    #[test]
    fn an_item_the_party_cannot_afford_is_refused() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let store = store_named(&r, "kodinstore");
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        // The party's credits are cut to nothing before the screen's count is read again.
        r.server.party.table.as_mut().unwrap().credits = 10;
        trade.close(&mut w).unwrap();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        trade.take_log();
        // Pick the dearest row.
        let dear = {
            let world = SimItems::new(&mut r);
            let rows = trade.store().rows().0.to_vec();
            rows.iter().enumerate().max_by_key(|(_, x)| tsl_items::store::buy_price(&world, store, x.item).unwrap_or(0)).map(|(i, _)| i).unwrap()
        };
        for _ in 0..dear {
            trade.input(&mut w, &mut r, &player, gui_menu::EV_DOWN).unwrap();
        }
        let before = stock(&r, store);
        trade.click_tag(&mut w, &mut r, &player, "BTN_Accept").unwrap();
        let log = trade.take_log().join("\n");
        assert!(log.contains("You do not have enough credits"), "{log}");
        assert_eq!(stock(&r, store), before);
        assert_eq!(trade.store().credits(), 10);
    }

    /// : a sale adds the sell price (MarkDown over GetCost) to the credits and the
    /// store takes the item (a stack gives one).
    #[test]
    fn selling_a_loose_item_pays_the_markdown_and_gives_the_store_the_item() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let store = store_named(&r, "kodinstore");
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        trade.click_tag(&mut w, &mut r, &player, "BTN_Examine").unwrap();
        assert!(trade.store().is_selling());
        // The first loose row whose price the party takes without a question.
        let rows = trade.store().rows().1.to_vec();
        let limit = sell_limit(menu_data::creature(&r, r.server.party.controlled_creature()).map(menu_data::level));
        let (index, row, price) = rows
            .iter()
            .enumerate()
            .filter(|(_, x)| x.wearer == LOOSE)
            .find_map(|(i, x)| {
                let world = SimItems::new(&mut r);
                let p = tsl_items::store::sell_price(&world, store, x.item).ok()?;
                (p > 0 && p <= limit).then_some((i, *x, p))
            })
            .expect("a cheap item");
        for _ in 0..index {
            trade.input(&mut w, &mut r, &player, gui_menu::EV_DOWN).unwrap();
        }
        let before = trade.store().credits();
        let party_before = r.server.party.items.len();
        let stock_before = stock(&r, store).len();
        trade.click_tag(&mut w, &mut r, &player, "BTN_Accept").unwrap();
        assert_eq!(trade.store().credits(), before + price as i32, "{row:?}");
        assert_eq!(r.server.party.table.as_ref().map(|t| t.credits), Some(i64::from(before + price as i32)));
        // A stack gives one unit; a single item leaves the party's list.
        assert!(r.server.party.items.len() <= party_before);
        assert!(stock(&r, store).len() >= stock_before);
    }

    /// : a worn item asks first (0x19da8); a no leaves it worn, a yes takes it off
    /// (RunUnequip) and sells it, the list built again at the next update.
    #[test]
    fn a_worn_item_asks_first_and_is_taken_off_when_sold() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let store = store_named(&r, "kodinstore");
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        trade.click_tag(&mut w, &mut r, &player, "BTN_Examine").unwrap();
        let first = trade.store().rows().1[0];
        assert_eq!(first.wearer, 0);
        trade.take_log();
        trade.click_tag(&mut w, &mut r, &player, "BTN_Accept").unwrap();
        let log = trade.take_log().join("\n");
        assert!(log.contains("currently equipped"), "{log}");
        // No: it stays worn.
        trade.input(&mut w, &mut r, &player, gui_menu::EV_BACK).unwrap();
        let leader = menu_data::party(&r)[0];
        let worn = |r: &Runner| menu_data::creature(r, leader).unwrap().equipment.iter().any(|(_, i)| i.object.id.0 == first.item);
        assert!(worn(&r));
        // Yes: off, sold.
        trade.click_tag(&mut w, &mut r, &player, "BTN_Accept").unwrap();
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        trade.frame(&mut w, &mut r, &player).unwrap();
        assert!(!worn(&r));
        assert!(!trade.store().rows().1.iter().any(|x| x.item == first.item));
    }

    fn galaxy_setup() -> Option<(MemWorld<ResHost>, Runner, Player, Trade)> {
        let (mut w, mut r, player, mut trade) = setup()?;
        trade.open_galaxy(&mut w, &mut r, &player, 0).expect("open the map");
        Some((w, r, player, trade))
    }

    fn selectable(r: &mut Runner) -> Vec<i32> {
        (0..16).filter(|&i| tsl_sim::galaxy::planet_selectable(r, i) != 0).collect()
    }

    #[test]
    fn the_galaxy_map_shows_the_available_planets_and_the_selected_ones_text() {
        let Some((mut w, mut r, _player, trade)) = galaxy_setup() else { return };
        let available: Vec<i32> = (0..16).filter(|&i| tsl_sim::galaxy::planet_available(&mut r, i) != 0).collect();
        assert_eq!(available, [0, 1, 3, 4, 6, 7, 8, 10]);
        assert_eq!((trade.galaxy.here(), trade.galaxy.shown()), (0, 0));
        // virtual method: a button is shown exactly when its planet is available.
        for (i, row) in trade.galaxy.rows().iter().enumerate() {
            if row.button != 0 {
                let flags = w.r32(row.button + control::FLAGS).unwrap();
                assert_eq!(flags & control::VISIBLE != 0, available.contains(&(i as i32)), "planet {i} {}", row.guitag);
            }
        }
        let name = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.galaxy.panel().get("LBL_PLANETNAME").unwrap());
        assert_eq!(name, "Dantooine");
        let desc = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.galaxy.panel().get("LBL_DESC").unwrap());
        assert!(desc.contains("Khoonda"), "{desc}");
    }

    #[test]
    fn next_and_previous_planet_go_round_the_available_ones() {
        let Some((mut w, mut r, player, mut trade)) = galaxy_setup() else { return };
        // Right/down: 0x30, 0x32; left/up: 0x2f, 0x31. NextPlanet from 0 and on round the sixteen.
        let mut seen = Vec::new();
        for _ in 0..9 {
            trade.input(&mut w, &mut r, &player, 0x30).unwrap();
            seen.push(tsl_sim::galaxy::selected_planet(&mut r));
        }
        assert_eq!(seen, [1, 3, 4, 6, 7, 8, 10, 0, 1]);
        // PrevPlanet from 1: 0, then below 0 wraps to 15 and walks down to 10.
        trade.input(&mut w, &mut r, &player, 0x31).unwrap();
        assert_eq!(tsl_sim::galaxy::selected_planet(&mut r), 0);
        trade.input(&mut w, &mut r, &player, 0x2f).unwrap();
        assert_eq!(tsl_sim::galaxy::selected_planet(&mut r), 10);
        assert_eq!(trade.galaxy.shown(), 10);
        let name = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.galaxy.panel().get("LBL_PLANETNAME").unwrap());
        assert!(name.contains("Citadel"), "{name}");
    }

    #[test]
    fn accept_here_and_on_a_locked_planet_raise_a_message_box() {
        let Some((mut w, mut r, player, mut trade)) = galaxy_setup() else { return };
        // At the planet the ship is at: 0x1eabd, the map stays up with the box over it.
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        assert!(trade.is_open() && trade.controls().iter().any(|c| c.0 == "BTN_OK"));
        assert!(trade.take_log().iter().any(|l| l.starts_with("galaxy: message:")));
        // OK takes it down (the callback is none).
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        assert!(trade.is_open() && !trade.controls().iter().any(|c| c.0 == "BTN_OK"));
        // Onderon: available, not selectable, with a LockedOutReason (136291).
        assert!(!selectable(&mut r).contains(&7));
        trade.click_tag(&mut w, &mut r, &player, "LBL_Planet_Onderon").unwrap();
        assert_eq!(tsl_sim::galaxy::selected_planet(&mut r), 7);
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        let log = trade.take_log().join("
");
        let reason = String::from_utf8_lossy(&w.host.talk(136291)).into_owned();
        assert!(log.contains(&format!("galaxy: message: {reason}")), "{log}");
        // Dxun: not selectable and no reason: nothing happens, no box.
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        trade.click_tag(&mut w, &mut r, &player, "LBL_Planet_Dxun").unwrap();
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        assert!(!trade.controls().iter().any(|c| c.0 == "BTN_OK") && trade.is_open());
    }

    #[test]
    fn accept_on_a_selectable_planet_runs_the_travel_script_and_closes() {
        let Some((mut w, mut r, player, mut trade)) = galaxy_setup() else { return };
        assert!(selectable(&mut r).contains(&3));
        trade.click_tag(&mut w, &mut r, &player, "LBL_Planet_Korriban").unwrap();
        assert_eq!(tsl_sim::galaxy::selected_planet(&mut r), 3);
        trade.take_log();
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        assert!(!trade.is_open());
        let log = trade.take_log().join("
");
        assert!(log.contains("galaxy: k_sup_galaxymap for planet 3") && log.contains("galaxy map closed"), "{log}");
        // Back leaves it alone.
        trade.open_galaxy(&mut w, &mut r, &player, 3).unwrap();
        trade.input(&mut w, &mut r, &player, gui_menu::EV_BACK).unwrap();
        assert!(!trade.is_open());
    }

    #[test]
    fn show_galaxy_map_selects_only_an_available_planet() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        // Planet 2 (the Ebon Hawk's own row) isn't available: leaves the selection.
        trade.open_galaxy(&mut w, &mut r, &player, 2).unwrap();
        assert_eq!(tsl_sim::galaxy::selected_planet(&mut r), 0);
        assert_eq!(trade.galaxy.here(), 0);
    }

    #[test]
    fn post_peragus_galaxy_map_hides_economy_and_unknown_rim() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        r.server.module.name = "003ebo".to_string();
        r.server.module.entry_area = "003ebo".to_string();
        // Even if an earlier save had a stale premature UnknownRegionsVanguard bit set,
        // the post-Peragus Galaxy Map MUST stay 100% pure spoiler-free vanilla!
        let bit = tsl_sim::phase_d::StarfighterMission::UnknownRegionsVanguard.bit();
        tsl_sim::phase_d::set_global(&mut r, tsl_sim::phase_d::GLOBAL_SPACE_DISCOVERED, (bit & 0xff) as u8);
        tsl_sim::phase_d::set_global(&mut r, tsl_sim::phase_d::GLOBAL_SPACE_DISCOVERED_HI, ((bit >> 8) & 0xff) as u8);

        trade.open_galaxy(&mut w, &mut r, &player, 0).expect("open galaxy");
        assert!(!trade.galaxy.econ_unlocked(), "G0-T0 economy must be locked right after Peragus");
        assert!(trade.galaxy.discovered_missions().is_empty(), "post-Peragus Galaxy Map must have zero contracts");
        let overlays = trade.overlay_draws(&mut w);
        assert!(
            overlays.is_empty(),
            "post-Peragus Galaxy Map must emit zero economy/beacon overlays (got {} draws)",
            overlays.len()
        );
    }

    #[test]
    fn discovered_space_sidequests_appear_and_launch_from_galaxy_map() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        // Unlock G0-T0 Galactic Economy & Mandalorian Space Trials first (lore-progression gates).
        tsl_sim::phase_d::unlock_galactic_economy(&mut r);
        tsl_sim::phase_d::unlock_mandalorian_space_trials(&mut r);
        // Discover planetary Space Contracts (as if explored on Telos, Nar Shaddaa, Onderon, Dxun).
        assert!(tsl_sim::phase_d::discover_space_mission(&mut r, tsl_sim::phase_d::StarfighterMission::RepublicConvoyEscort));
        assert!(tsl_sim::phase_d::discover_space_mission(&mut r, tsl_sim::phase_d::StarfighterMission::NalHuttaYachtHeist));
        assert!(tsl_sim::phase_d::discover_space_mission(&mut r, tsl_sim::phase_d::StarfighterMission::DxunMandalorianRaid));
        let _ = tsl_sim::phase_d::take_pending_arcade_launch();

        trade.open_galaxy(&mut w, &mut r, &player, 0).expect("open galaxy");
        assert!(trade.galaxy.econ_unlocked());
        assert_eq!(trade.galaxy.discovered_missions().len(), 3);
        assert_eq!(trade.galaxy.selected_mission(), None);

        // Overlay draws emit the Galactic Economy strip, G0-T0 stability meter, and all 3 contract tags!
        let overlays = trade.overlay_draws(&mut w);
        let ov_texts = crate::gui_dialog::texts(&overlays);
        assert!(ov_texts.iter().any(|t| t.contains("GALACTIC ECONOMY")), "{ov_texts:?}");
        assert!(ov_texts.iter().any(|t| t.contains("CONTRACTS: 3/9")), "{ov_texts:?}");
        assert!(ov_texts.iter().any(|t| t.contains("HUTT YACHT")), "{ov_texts:?}");

        // Pressing EV_NEXT_MENU (RB) jumps directly onto the first Space Contract and updates panel text.
        trade.input(&mut w, &mut r, &player, gui_menu::EV_NEXT_MENU).unwrap();
        let chosen = trade.galaxy.selected_mission().expect("contract selected");
        assert_eq!(chosen, tsl_sim::phase_d::StarfighterMission::RepublicConvoyEscort);
        let name = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.galaxy.panel().get("LBL_PLANETNAME").unwrap());
        assert!(name.contains("[SPACE CONTRACT]"), "{name}");
        let desc = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.galaxy.panel().get("LBL_DESC").unwrap());
        assert!(desc.contains("G0-T0 TELEMETRY"), "{desc}");

        // Pressing Accept closes the Galaxy Map and queues the Space Combat launch for that contract!
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        assert!(!trade.is_open());
        let queued = tsl_sim::phase_d::take_pending_arcade_launch();
        assert!(matches!(
            queued,
            Some(tsl_sim::phase_d::ArcadeLaunch::Starfighter {
                mission: tsl_sim::phase_d::StarfighterMission::RepublicConvoyEscort,
                campaign_segment: None,
                ..
            })
        ), "{queued:?}");
    }

    fn script_party(forced: [i32; 2], can_cancel: bool) -> tsl_sim::galaxy::PartySelectionOpen {
        tsl_sim::galaxy::PartySelectionOpen { exit_script: "k_no_such_exit".into(), forced, can_cancel }
    }

    #[test]
    fn the_scripted_party_selection_forces_asks_and_applies() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        assert!(trade.open_party(&mut w, &mut r, &player, &script_party([0, 99], false)).unwrap());
        // Only 0..12 is forced; the NPC forced is picked and not toggleable.
        assert_eq!(trade.party().forced(), [0]);
        assert_eq!(trade.party().picked(), [0]);
        // Back without a cancel flag: 0xa5a5 in a box (OK only), the screen stays.
        trade.input(&mut w, &mut r, &player, gui_menu::EV_BACK).unwrap();
        assert!(trade.is_open() && trade.controls().iter().any(|c| c.0 == "BTN_OK") && !trade.controls().iter().any(|c| c.0 == "BTN_CANCEL"));
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        // The forced one can't be dropped (0xa5a6) when selected and toggled via BTN_ACCEPT.
        trade.click_tag(&mut w, &mut r, &player, "BTN_NPC0").unwrap();
        trade.click_tag(&mut w, &mut r, &player, "BTN_ACCEPT").unwrap();
        assert!(trade.take_log().iter().any(|l| l.starts_with("party: message:")));
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        assert_eq!(trade.party().picked(), [0]);
        // Pick a second one (Bao-Dur, 1) by clicking portrait then Add, then Done: the confirmation with Cancel.
        trade.click_tag(&mut w, &mut r, &player, "BTN_NPC1").unwrap();
        trade.click_tag(&mut w, &mut r, &player, "BTN_ACCEPT").unwrap();
        assert_eq!(trade.party().picked(), [0, 1]);
        trade.click_tag(&mut w, &mut r, &player, "BTN_DONE").unwrap();
        assert!(trade.controls().iter().any(|c| c.0 == "BTN_CANCEL"));
        trade.click_tag(&mut w, &mut r, &player, "BTN_CANCEL").unwrap();
        assert!(trade.is_open());
        let members = |r: &Runner| r.server.party.npcs.clone();
        assert!(members(&r).contains(&7), "Mira is still a member");
        // OK: Mira leaves, Bao-Dur joins, the exit script is looked for and the screen closes.
        trade.click_tag(&mut w, &mut r, &player, "BTN_DONE").unwrap();
        trade.click_tag(&mut w, &mut r, &player, "BTN_OK").unwrap();
        assert!(!trade.is_open());
        let log = trade.take_log().join("
");
        assert!(log.contains("Mira") && log.contains("leaves") && log.contains("joins"), "{log}");
        assert!(log.contains("party: exit script k_no_such_exit is not in the install"), "{log}");
        assert_eq!(r.server.run_script_var, 1, "sets to 1 for GetRunScriptVar");
        let now = members(&r);
        assert!(now.contains(&0) && now.contains(&1) && !now.contains(&7), "{now:?}");
    }

    /// and tail for a script's screen: the opening asks for the pause (the player has not
    /// paused) and input class 2; Back (allowed) ends with the pause request again (GetPausedByCombat), GUI sound 5
    /// and input class 0, in that order.
    #[test]
    fn the_scripted_party_selection_takes_and_gives_back_the_pause_and_the_input_class() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        assert!(trade.open_party(&mut w, &mut r, &player, &script_party([-1, -1], true)).unwrap());
        assert_eq!((trade.gate().input_class, trade.gate().pause_requests), (2, 1));
        let _ = trade.take_log();
        trade.input(&mut w, &mut r, &player, gui_menu::EV_BACK).unwrap();
        assert!(!trade.is_open());
        assert_eq!((trade.gate().input_class, trade.gate().pause_requests), (0, 2));
        let log = trade.take_log();
        let order: Vec<&str> = log.iter().filter_map(|l| l.strip_prefix("party: client: ")).collect();
        assert_eq!(order, ["UpdateClientObjects", "CloseMenu", "TogglePause", "GuiSound(5)", "SoundStack(0, 0)", "InputClass(0)"], "{log:?}");
    }

    #[test]
    fn the_scripted_party_selection_may_be_cancelled_when_the_script_says_so_and_is_not_opened_for_a_controlled_npc() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        assert!(trade.open_party(&mut w, &mut r, &player, &script_party([-1, -1], true)).unwrap());
        trade.input(&mut w, &mut r, &player, gui_menu::EV_BACK).unwrap();
        assert!(!trade.is_open(), "back is allowed");
        assert!(trade.take_log().iter().any(|l| l.contains("exit script k_no_such_exit")), "the exit script still runs on Back");
        assert_eq!(r.server.run_script_var, 0, "Back calls : 0");
        // not -1: another character is played: nothing opens.
        r.server.party.table.as_mut().unwrap().controlled_npc = 7;
        assert!(!trade.open_party(&mut w, &mut r, &player, &script_party([-1, -1], true)).unwrap());
        assert!(!trade.is_open());
    }

    /// Esc and the Close button leave; Tab steps the filter.
    #[test]
    fn close_and_the_tab_key() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let store = store_named(&r, "kodinstore");
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        trade.input(&mut w, &mut r, &player, 0x2a).unwrap();
        assert!(trade.take_log().iter().any(|l| l.contains("tab 1")));
        trade.click_tag(&mut w, &mut r, &player, "BTN_Cancel").unwrap();
        assert!(!trade.is_open());
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open again");
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ESCAPE).unwrap();
        assert!(!trade.is_open());
    }

    /// virtual method: the window lists the container's items, accept takes them all
    /// into the party's repository (25/2 with BOOL 1), the placeable closed.
    #[test]
    fn the_container_window_lists_and_accept_takes_everything() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let pc = r.server.party.controlled_creature();
        let (_, containers) = area_targets(&r);
        let Some(&(id, _)) = containers.iter().find(|(id, _)| matches!(r.thing(*id), Some(Thing::Placeable(p)) if !p.inventory.is_empty())) else {
            eprintln!("no container with items in {SAVE}'s area: skipped");
            return;
        };
        eprintln!("container {id:#x} holds items");
        let held: Vec<u32> = match r.thing(id) {
            Some(Thing::Placeable(p)) => p.inventory.iter().map(|i| i.object.id.0).collect(),
            _ => Vec::new(),
        };
        let opened = tsl_sim::items::open_container(&mut r, id, pc);
        assert_eq!(opened, Some(tsl_items::container::Opened::Window { has_items: true }));
        assert_eq!(tsl_sim::items::take_container_opens(&mut r), vec![(id, pc, true)]);
        trade.open_container(&mut w, &mut r, &player, id, pc, true).expect("open");
        assert_eq!(trade.container().shown(), held.as_slice());
        let pieces = |items: &[tsl_world::Item]| items.iter().map(|i| i.stack_size.max(1)).sum::<u32>();
        let party_pieces = pieces(&r.server.party.items);
        let held_pieces = match r.thing(id) {
            Some(Thing::Placeable(p)) => pieces(&p.inventory),
            _ => 0,
        };
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        assert!(!trade.is_open());
        if let Some(Thing::Placeable(p)) = r.thing(id) {
            assert!(p.inventory.is_empty());
        }
        // Everything the container held is in the party's repository now (stacks merge, so count
        // the pieces, not the rows).
        assert_eq!(pieces(&r.server.party.items), party_pieces + held_pieces, "the party holds what the container held");
        assert!(!r.server.open_containers.contains(&id));
    }

    /// Cancel closes without taking; the switch key shows the party's items and a click gives one.
    /// : the entry's text as CExoString::AsINT reads it (atoi), 1 when it is empty.
    #[test]
    fn the_entry_count_is_atoi_of_its_text_or_one() {
        assert_eq!(super::entry_count(b""), 1);
        assert_eq!(super::entry_count(b"5"), 5);
        assert_eq!(super::entry_count(b"  12 Medpacs"), 12);
        assert_eq!(super::entry_count(b"Medpac"), 0);
        assert_eq!(super::entry_count(b"-3"), -3);
        assert_eq!(super::entry_count(b"+7x"), 7);
    }

    /// CSWGuiContainer::virtual method: the panel added, the mouse goes to BTN_OK's middle (the panel's x and y
    /// plus the button's, plus half its size): the manager's mouse, the system cursor's (y from the bottom) for the host.
    #[test]
    fn the_container_window_puts_the_mouse_on_ok() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let pc = r.server.party.controlled_creature();
        let (_, containers) = area_targets(&r);
        let Some(&(id, _)) = containers.first() else { return };
        tsl_sim::items::open_container(&mut r, id, pc);
        let has = tsl_sim::items::take_container_opens(&mut r).first().is_some_and(|c| c.2);
        trade.open_container(&mut w, &mut r, &player, id, pc, has).expect("open");
        let p = trade.container().p.panel;
        let ok = trade.container().p.get("BTN_OK").expect("BTN_OK");
        let e = |w: &mut MemWorld<ResHost>, at: u32| (0..4).map(|i| w.ri32(at + 4 + 4 * i).expect("extent")).collect::<Vec<i32>>();
        let (pe, oe) = (e(&mut w, p), e(&mut w, ok));
        let (x, y) = (pe[0] + oe[0] + oe[2] / 2, pe[1] + oe[1] + oe[3] / 2);
        let m = w.manager;
        assert_eq!((w.ri32(m + tsl_gui::obj::manager::MOUSE_X).unwrap(), w.ri32(m + tsl_gui::obj::manager::MOUSE_Y).unwrap()), (x, y));
        let height = w.ri32(tsl_gui::addr::SCREEN_HEIGHT).unwrap();
        assert_eq!(trade.take_mouse_warp(), Some((x, height - y - 1)));
        assert!(trade.take_log().iter().any(|l| l == &format!("container: mouse to BTN_OK ({x}, {y})")));
    }

    /// and virtual method: a give sets bits 2 and 1; the first update only clears bit 2, the second
    /// builds the party's list again.
    #[test]
    fn the_give_list_is_rebuilt_a_frame_later() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let pc = r.server.party.controlled_creature();
        let (_, containers) = area_targets(&r);
        let Some(&(id, _)) = containers.first() else { return };
        tsl_sim::items::open_container(&mut r, id, pc);
        let has = tsl_sim::items::take_container_opens(&mut r).first().is_some_and(|c| c.2);
        trade.open_container(&mut w, &mut r, &player, id, pc, has).expect("open");
        trade.input(&mut w, &mut r, &player, 0x29).unwrap();
        let first = trade.container().shown().first().copied().expect("a party item");
        let entry = trade.container().items.entries[0];
        let _ = trade.take_log();
        trade.with_screen(&mut w, &mut r, &player, |s, w, cx| s.clicked(w, cx, entry)).expect("give");
        let l = trade.take_log();
        assert!(l.iter().any(|x| x.starts_with(&format!("container: gave {first:#x} x1"))), "{l:?}");
        trade.frame(&mut w, &mut r, &player).expect("frame");
        assert!(!trade.take_log().iter().any(|x| x.starts_with("container: give view")), "bit 2: not this frame");
        trade.frame(&mut w, &mut r, &player).expect("frame");
        assert!(trade.take_log().iter().any(|x| x.starts_with("container: give view")), "bit 1: the list again");
    }

    /// CSWGuiContainer::virtual method case 6 (event 0x2d) in the give view plays GUI sound 0 and does nothing
    /// else (in the take view it falls through to accept's take). The viewer played nothing.
    #[test]
    fn event_0x2d_in_the_give_view_plays_the_gui_sound() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        w.load_gui_sounds(&[true; 8]).unwrap();
        let pc = r.server.party.controlled_creature();
        let (_, containers) = area_targets(&r);
        let Some(&(id, _)) = containers.first() else { return };
        tsl_sim::items::open_container(&mut r, id, pc);
        let has = tsl_sim::items::take_container_opens(&mut r).first().is_some_and(|c| c.2);
        trade.open_container(&mut w, &mut r, &player, id, pc, has).expect("open");
        trade.input(&mut w, &mut r, &player, 0x29).unwrap();
        assert!(!trade.container().is_taking(), "the give view");
        let _ = w.take_gui_sounds();
        trade.input(&mut w, &mut r, &player, 0x2d).unwrap();
        assert_eq!(w.take_gui_sounds(), [0], "PlayGuiSound(0)");
        assert!(trade.is_open() && !trade.container().is_taking(), "nothing else: still open, still the give view");
    }

    #[test]
    fn cancel_leaves_the_items_and_the_other_view_gives_one() {
        let Some((mut w, mut r, player, mut trade)) = setup() else { return };
        let pc = r.server.party.controlled_creature();
        let (_, containers) = area_targets(&r);
        let Some(&(id, _)) = containers.first() else { return };
        let count = |r: &Runner| match r.thing(id) {
            Some(Thing::Placeable(p)) => p.inventory.len(),
            _ => 0,
        };
        tsl_sim::items::open_container(&mut r, id, pc);
        let has = tsl_sim::items::take_container_opens(&mut r).first().is_some_and(|c| c.2);
        trade.open_container(&mut w, &mut r, &player, id, pc, has).expect("open");
        let before = count(&r);
        let pieces = |r: &Runner| r.server.party.items.iter().map(|i| i.stack_size.max(1)).sum::<u32>();
        let party_pieces = pieces(&r);
        // The switch key: the party's items.
        trade.input(&mut w, &mut r, &player, 0x29).unwrap();
        assert!(!trade.container().is_taking());
        let given = trade.container().shown()[0];
        trade.click_tag(&mut w, &mut r, &player, "LB_ITEMS").unwrap();
        trade.frame(&mut w, &mut r, &player).unwrap();
        assert_eq!(count(&r), before + 1);
        // A click gives one piece: a stack keeps the rest.
        assert_eq!(pieces(&r), party_pieces - 1, "one piece left the party");
        let _ = given;
        trade.input(&mut w, &mut r, &player, 0x29).unwrap();
        assert!(trade.container().is_taking());
        trade.click_tag(&mut w, &mut r, &player, "BTN_CANCEL").unwrap();
        assert!(!trade.is_open());
        assert_eq!(count(&r), before + 1, "Cancel takes nothing");
    }

    #[test]
    fn force_sight_reveals_malachor_v_echo_map_and_triggers_event() {
        let Some((mut w, mut r, player, mut trade)) = setup().or_else(|| {
            let game = tsl_render::steam_install()?;
            let save = std::env::var_os("TSL_TEST_SAVE")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_dir())
                .or_else(|| {
                    let cand = game.join("saves").join("000101 - Game100");
                    cand.is_dir().then_some(cand)
                })?;
            let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).ok()?;
            let mut runner = menu_data::runner_for_save(&game, &save).ok()?;
            let player = menu_data::player_of(&mut runner);
            let mut trade = Trade::new(&mut w).ok()?;
            trade.tables.views_off = true;
            Some((w, runner, player, trade))
        }) else {
            return;
        };
        // Keep test hermetic if the shell exported `PR_MAL_UNLOCK=1` from play_malachor.ps1.
        unsafe { std::env::remove_var("PR_MAL_UNLOCK") };
        // Confirm Malachor V (5) is NOT available in the vanilla save before Force Sight.
        assert_eq!(tsl_sim::galaxy::planet_available(&mut r, tsl_sim::disturbances::PLANET_MALACHOR_V), 0);
        assert!(w.host.live.galaxy_echo.is_none());

        // Acquire Force Sight (spells.2da row 176 + PR_FORCE_SIGHT global).
        tsl_sim::disturbances::grant_force_sight(&mut r);
        assert!(tsl_sim::disturbances::has_force_sight(&r));

        // Reset Malachor unlock gates on the loaded save so the pre-training lock assertion is deterministic.
        tsl_sim::disturbances::set_global(&mut r, tsl_sim::disturbances::GLOBAL_KREIA_SIGHT, 0);
        tsl_sim::disturbances::set_global(&mut r, tsl_sim::disturbances::GLOBAL_MAL_ECHO_UNLOCK, 0);
        tsl_sim::disturbances::set_global(&mut r, tsl_sim::disturbances::GLOBAL_DISTURB_MALACHOR, 0);

        // Before Kreia's 2nd Ebon Hawk sensing training (`000_Kreia_Sight >= 2`) + Level 20,
        // Malachor V stays hidden on the Galaxy Map even with Force Sight!
        assert!(!tsl_sim::disturbances::has_malachor_echo_unlocked(&r));
        trade.open_galaxy(&mut w, &mut r, &player, 0).unwrap();
        let mal_btn = trade.galaxy.rows()[tsl_sim::disturbances::PLANET_MALACHOR_V as usize].button;
        assert_ne!(mal_btn, 0);
        assert_eq!(w.r32(mal_btn + control::FLAGS).unwrap() & control::VISIBLE, 0);
        trade.input(&mut w, &mut r, &player, gui_menu::EV_BACK).unwrap();

        // Completing Kreia's 2nd Ebon Hawk Force-listening training + reaching Level 20 awakens Malachor V!
        tsl_sim::disturbances::set_global(&mut r, tsl_sim::disturbances::GLOBAL_KREIA_SIGHT, tsl_sim::disturbances::KREIA_SIGHT_SECOND_TRAINING);
        tsl_sim::disturbances::set_global(&mut r, "G_PC_LEVEL", tsl_sim::disturbances::MALACHOR_ECHO_MIN_LEVEL as u8);
        assert!(tsl_sim::disturbances::has_malachor_echo_unlocked(&r));

        // Open Galaxy Map on Dantooine (0).
        trade.open_galaxy(&mut w, &mut r, &player, 0).unwrap();
        // Echo overlay is attached to 3D_PlanetDisplay with Malachor V & Korriban nodes.
        let echo = w.host.live.galaxy_echo.as_ref().expect("Force Sight Echo overlay must attach");
        assert!(echo.nodes.iter().any(|n| n.planet == tsl_sim::disturbances::PLANET_MALACHOR_V));
        assert!(echo.nodes.iter().any(|n| n.planet == tsl_sim::disturbances::PLANET_KORRIBAN));

        // Malachor V's button is now visible even though vanilla planet_available(5) remains 0!
        assert_ne!(w.r32(mal_btn + control::FLAGS).unwrap() & control::VISIBLE, 0);
        assert_eq!(tsl_sim::galaxy::planet_available(&mut r, tsl_sim::disturbances::PLANET_MALACHOR_V), 0);

        // Click Malachor V and inspect Echo telemetry + button label.
        trade.click_tag(&mut w, &mut r, &player, "LBL_Planet_MalachorV").unwrap();
        assert_eq!(trade.galaxy.shown(), tsl_sim::disturbances::PLANET_MALACHOR_V);
        let name = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.galaxy.panel().get("LBL_PLANETNAME").unwrap());
        assert!(name.contains("Malachor V") && name.contains("RIFT-ZERO"), "{name}");
        let desc = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.galaxy.panel().get("LBL_DESC").unwrap());
        assert!(desc.contains("FORCE SIGHT") && desc.contains("ENTER FORCE ECHO"), "{desc}");
        let accept = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Button, trade.galaxy.panel().get("BTN_ACCEPT").unwrap());
        assert_eq!(accept, "ENTER FORCE ECHO");
        assert_eq!(w.host.live.galaxy_echo.as_ref().unwrap().selected_planet, tsl_sim::disturbances::PLANET_MALACHOR_V);

        // Accept starts the Malachor V Force Echo event instead of running k_sup_galaxymap.
        trade.take_log();
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ACCEPT).unwrap();
        assert!(!trade.is_open());
        assert!(trade.take_malachor_echo_event());
        assert!(w.host.live.galaxy_echo.is_none());
        let log = trade.take_log().join("\n");
        assert!(log.contains("entering Malachor V Force Echo event"), "{log}");
        assert!(!log.contains("k_sup_galaxymap"), "{log}");
    }

    fn make_test_store_item(id: u32, base_item: u32, possessor: u32, name: &str, add_cost: u32, stack_size: u32, variation: u8) -> tsl_world::Item {
        let mut item = tsl_world::Item::new(tsl_world::ObjectId(id));
        item.base_item = base_item;
        item.possessor = tsl_world::ObjectId(possessor);
        item.flags = item_flags::IDENTIFIED | item_flags::DROPABLE;
        item.add_cost = add_cost;
        item.stack_size = stack_size;
        item.model_variation = variation;
        item.object.tag = name.as_bytes().to_vec();
        item.localized_name = tsl_world::loc::Loc { strref: u32::MAX, strings: vec![(0, name.as_bytes().to_vec())], fetched: false };
        item.desc_identified = tsl_world::loc::Loc { strref: u32::MAX, strings: vec![(0, format!("DESC::{name}").into_bytes())], fetched: false };
        item
    }

    /// Hermetic 24-item merchant test setup over real `store_p.gui` (works with either the repo
    /// test save or retail `000101 - Game100`), stocked with normal items at the top and Pazaak
    /// cards deep in the scrollable bottom half of `LB_SHOPITEMS`.
    fn store_test_setup() -> Option<(MemWorld<ResHost>, Runner, Player, Trade, u32)> {
        let (w, mut r, player, trade) = setup().or_else(|| {
            let game = tsl_render::steam_install()?;
            let save = std::env::var_os("TSL_TEST_SAVE")
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_dir())
                .or_else(|| {
                    let cand = game.join("saves").join("000101 - Game100");
                    cand.is_dir().then_some(cand)
                })?;
            let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).ok()?;
            let mut runner = menu_data::runner_for_save(&game, &save).ok()?;
            let player = menu_data::player_of(&mut runner);
            let mut trade = Trade::new(&mut w).ok()?;
            trade.tables.views_off = true;
            Some((w, runner, player, trade))
        })?;
        // Find a real Pazaak card base item (ItemType == 42) and a low-sort weapon/medpac base item.
        let pazaak_base = (0..120u32)
            .find(|&b| tsl_world::Rules::base_item(&r.server.rules, b).is_some_and(|bi| bi.item_type == 42))
            .unwrap_or(66);
        let weapon_base = 2u32; // Long Sword (low storepanelsort -> sorts above Pazaak cards).
        let misc_base = (0..120u32)
            .find(|&b| {
                menu_data::equipable_slots(&r, b) == 0
                    && tsl_world::Rules::base_item(&r.server.rules, b).is_some_and(|bi| !matches!(bi.item_type, 23 | 42 | 43 | 50 | 51))
            })
            .unwrap_or(57);

        let store_id = 0x0077_0001;
        let mut st = tsl_world::Store::new(tsl_world::ObjectId(store_id));
        st.object.tag = b"pr_pazaak_store".to_vec();
        st.mark_up = 100;
        st.mark_down = 50;
        st.buy_sell_flag = 3;
        for i in 0..15u32 {
            st.inventory.push(make_test_store_item(
                0x0077_1000 + i,
                weapon_base,
                store_id,
                &format!("Merchant Blade #{i}"),
                20 + i * 5,
                1,
                1,
            ));
        }
        for k in 0..8u32 {
            let stack = if k == 3 { 3 } else { 1 };
            st.inventory.push(make_test_store_item(
                0x0077_2000 + k,
                pazaak_base,
                store_id,
                &format!("Pazaak Card +{}", k + 1),
                35 + k * 5,
                stack,
                (k + 1) as u8,
            ));
        }
        // High-price Pazaak card (> buy_limit) to verify confirmation modal on double-click.
        st.inventory.push(make_test_store_item(
            0x0077_2099,
            pazaak_base,
            store_id,
            "Pazaak Card Rare +/-6",
            3000,
            1,
            12,
        ));
        if let Some(area) = r.server.area.as_mut() {
            area.objects.insert(tsl_world::ObjectId(store_id), Thing::Store(Box::new(st)));
        }
        if let Some(t) = r.server.party.table.as_mut() {
            t.credits = 5000;
            t.pazaak_cards = vec![0; 32];
        }
        // Ensure plenty of cheap loose party items for scrollable Sell view testing too.
        let pc = r.server.party.controlled_creature();
        for i in 0..16u32 {
            r.server.party.items.push(make_test_store_item(
                0x0077_3000 + i,
                misc_base,
                pc,
                &format!("Party Scrap #{i}"),
                40 + i * 4,
                if i == 12 { 3 } else { 1 },
                1,
            ));
        }
        Some((w, r, player, trade, store_id))
    }

    fn move_mouse_to(w: &mut MemWorld<ResHost>, r: &mut Runner, player: &Player, trade: &mut Trade, gx: i32, gy: i32) {
        let m = w.manager;
        w.take_events();
        w.tcall(crate::gui::F_MOUSE_MOVE, m, &[gx as u32, gy as u32]).expect("mouse move");
        w.reset_scratch();
        let events = w.take_events();
        trade.mouse_moved_with(w, r, player, events).expect("trade mouse_moved_with");
    }

    fn click_mouse_at(w: &mut MemWorld<ResHost>, r: &mut Runner, player: &Player, trade: &mut Trade, gx: i32, gy: i32) {
        move_mouse_to(w, r, player, trade, gx, gy);
        trade.click(w, r, player, true).expect("mouse down");
        trade.click(w, r, player, false).expect("mouse up");
    }

    fn row_screen_center(w: &mut MemWorld<ResHost>, panel: u32, list: u32, entry: u32) -> (i32, i32) {
        let px = w.ri32(panel + 4).unwrap();
        let py = w.ri32(panel + 8).unwrap();
        let ix = w.ri32(list + listbox::INNER).unwrap();
        let iy = w.ri32(list + listbox::INNER + 4).unwrap();
        let ex = w.ri32(entry + 4).unwrap();
        let ey = w.ri32(entry + 8).unwrap();
        let ew = w.ri32(entry + 12).unwrap();
        let eh = w.ri32(entry + 16).unwrap();
        (px + ix + ex + ew / 2, py + iy + ey + eh / 2)
    }

    fn control_screen_center(w: &mut MemWorld<ResHost>, panel: u32, ctrl: u32) -> (i32, i32) {
        let px = w.ri32(panel + 4).unwrap();
        let py = w.ri32(panel + 8).unwrap();
        let cx = w.ri32(ctrl + 4).unwrap();
        let cy = w.ri32(ctrl + 8).unwrap();
        let cw = w.ri32(ctrl + 12).unwrap();
        let ch = w.ri32(ctrl + 16).unwrap();
        (px + cx + cw / 2, py + cy + ch / 2)
    }

    #[test]
    fn store_hover_never_steals_selection_or_overwrites_displayed_price_and_description() {
        let Some((mut w, mut r, player, mut trade, store)) = store_test_setup() else { return };
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");

        let panel = trade.store().panel().panel;
        let shop_list = trade.store().active_list_control();
        let flags = w.r32(shop_list + listbox::FLAGS).unwrap();
        assert_ne!(flags & listbox::SELECT_ON_LEFT_CLICK, 0, "LB_SHOPITEMS must use SELECT_ON_LEFT_CLICK");

        // Click row 3 cleanly.
        let entry3 = trade.store().active_entries()[3];
        let (x3, y3) = row_screen_center(&mut w, panel, shop_list, entry3);
        click_mouse_at(&mut w, &mut r, &player, &mut trade, x3, y3);
        assert_eq!(trade.store().locked_row(), Some(3));
        assert_eq!(gui_menu::selected(&mut w, shop_list).unwrap().map(|(i, _)| i), Some(3));
        let cost_before = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.store().panel().get("LBL_COST_VALUE").unwrap());
        let desc_before = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.store().desc.label);
        assert!(!cost_before.is_empty() && desc_before.contains("Merchant Blade #3"), "{cost_before} / {desc_before}");

        // Sweep mouse across rows 0, 1, 2, 4 and onto BTN_Accept: selection, cost, description & highlight MUST NOT change!
        for hover_idx in [0usize, 1, 2, 4] {
            let entry = trade.store().active_entries()[hover_idx];
            let (hx, hy) = row_screen_center(&mut w, panel, shop_list, entry);
            move_mouse_to(&mut w, &mut r, &player, &mut trade, hx, hy);
            // Also directly feed hovered(entry) as if an item hover event fired.
            trade.with_screen(&mut w, &mut r, &player, |s, w, cx| s.hovered(w, cx, entry)).unwrap();
        }
        let accept_btn = trade.store().panel().get("BTN_Accept").unwrap();
        let (ax, ay) = control_screen_center(&mut w, panel, accept_btn);
        move_mouse_to(&mut w, &mut r, &player, &mut trade, ax, ay);

        assert_eq!(trade.store().locked_row(), Some(3), "Hover must never steal selected row");
        assert_eq!(gui_menu::selected(&mut w, shop_list).unwrap().map(|(i, _)| i), Some(3));
        assert_eq!(gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.store().panel().get("LBL_COST_VALUE").unwrap()), cost_before);
        assert_eq!(gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, trade.store().desc.label), desc_before);
        // Exclusively row 3 has visual ACTIVE highlight.
        for (idx, &ctrl) in trade.store().active_entries().iter().enumerate() {
            let active = w.r32(ctrl + control::FLAGS).unwrap() & control::ACTIVE != 0;
            assert_eq!(active, idx == 3, "Only row 3 may remain highlighted (idx={idx}, active={active})");
        }
    }

    #[test]
    fn store_scrolled_pazaak_card_click_buys_exact_card_and_preserves_selection_and_scroll() {
        let Some((mut w, mut r, player, mut trade, store)) = store_test_setup() else { return };
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");

        let panel = trade.store().panel().panel;
        let shop_list = trade.store().active_list_control();
        let visible = i32::from(w.ri16(shop_list + listbox::VISIBLE).unwrap());
        let rows = trade.store().rows().0.to_vec();
        assert!(rows.len() as i32 > visible + 4, "Need a genuinely scrollable store (len={}, visible={})", rows.len(), visible);

        // Locate our stacked Pazaak Card +4 (id 0x0077_2003, stack 3) deep below the first page.
        let stacked_id = 0x0077_2003u32;
        let stacked_idx = rows.iter().position(|row| row.item == stacked_id).expect("stacked Pazaak card");
        assert!(stacked_idx as i32 >= visible, "Pazaak card must sit below first page (idx={stacked_idx}, visible={visible})");
        let row0_id = rows[0].item;

        // Scroll down with mouse wheel until the stacked Pazaak card is comfortably in view.
        let target_top = (stacked_idx as i32 - (visible / 2).max(1)).max(1);
        for _ in 0..target_top {
            trade.input(&mut w, &mut r, &player, gui_menu::EV_WHEEL_DOWN).unwrap();
        }
        let scroll_before = i32::from(w.ri16(shop_list + listbox::TOP).unwrap());
        assert!(scroll_before >= 1, "List must be scrolled down (top={scroll_before})");

        // Click the stacked Pazaak card at its real scrolled screen coordinates.
        let entry = trade.store().active_entries()[stacked_idx];
        let (rx, ry) = row_screen_center(&mut w, panel, shop_list, entry);
        click_mouse_at(&mut w, &mut r, &player, &mut trade, rx, ry);
        assert_eq!(trade.store().locked_row(), Some(stacked_idx));
        assert_eq!(gui_menu::selected(&mut w, shop_list).unwrap().map(|(i, _)| i), Some(stacked_idx));

        // Move cursor over an upper visible row on the way to BTN_Accept, then click BTN_Accept!
        let upper_entry = trade.store().active_entries()[scroll_before as usize];
        let (ux, uy) = row_screen_center(&mut w, panel, shop_list, upper_entry);
        move_mouse_to(&mut w, &mut r, &player, &mut trade, ux, uy);
        let accept_btn = trade.store().panel().get("BTN_Accept").unwrap();
        let (ax, ay) = control_screen_center(&mut w, panel, accept_btn);
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ax, ay);

        // Verify ONLY the Pazaak Card +4 was bought (stack 3 -> 2), row 0 untouched, selection & scroll preserved!
        let after_stock = stock(&r, store);
        assert!(after_stock.iter().any(|&(id, _)| id == row0_id), "Row 0 must NEVER be bought!");
        assert_eq!(after_stock.iter().find(|&&(id, _)| id == stacked_id).map(|&(_, s)| s), Some(2));
        assert_eq!(trade.store().locked_row(), Some(stacked_idx), "Stacked item must stay selected after buying 1 copy");
        assert_eq!(gui_menu::selected(&mut w, shop_list).unwrap().map(|(i, _)| i), Some(stacked_idx));
        assert_eq!(i32::from(w.ri16(shop_list + listbox::TOP).unwrap()), scroll_before, "Scroll position must stay preserved");

        // Buying a 2nd copy via BTN_Accept again buys the SAME Pazaak card (stack 2 -> 1)!
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ax, ay);
        assert_eq!(stock(&r, store).iter().find(|&&(id, _)| id == stacked_id).map(|&(_, s)| s), Some(1));
        assert_eq!(i32::from(w.ri16(shop_list + listbox::TOP).unwrap()), scroll_before);

        // Buying the 3rd (last) copy removes it and keeps selection at `before.min(len - 1)` without jumping to 0!
        let len_before_last = trade.store().rows().0.len();
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ax, ay);
        assert!(!stock(&r, store).iter().any(|&(id, _)| id == stacked_id), "Last copy should leave store");
        let expected_after = stacked_idx.min(len_before_last - 2);
        assert_eq!(trade.store().locked_row(), Some(expected_after));
        assert_eq!(gui_menu::selected(&mut w, shop_list).unwrap().map(|(i, _)| i), Some(expected_after));
        assert!(i32::from(w.ri16(shop_list + listbox::TOP).unwrap()) > 0, "Scroll must NOT snap back to top (0)");
    }

    #[test]
    fn store_double_click_buys_and_sells_exact_row_while_slow_or_mismatched_clicks_only_select() {
        let Some((mut w, mut r, player, mut trade, store)) = store_test_setup() else { return };
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        trade.store_mut().set_double_rule_for_test(crate::double_click::DEFAULT);

        let panel = trade.store().panel().panel;
        let shop_list = trade.store().active_list_control();
        let rows = trade.store().rows().0.to_vec();
        let card_a_id = 0x0077_2003u32; // stack 3
        let card_b_id = 0x0077_2004u32; // stack 1
        let idx_a = rows.iter().position(|row| row.item == card_a_id).expect("card A");
        let idx_b = rows.iter().position(|row| row.item == card_b_id).expect("card B");

        // Scroll down so both cards are visible.
        for _ in 0..idx_a {
            trade.input(&mut w, &mut r, &player, gui_menu::EV_WHEEL_DOWN).unwrap();
        }
        let scroll_top = i32::from(w.ri16(shop_list + listbox::TOP).unwrap());
        let (ax, ay) = row_screen_center(&mut w, panel, shop_list, trade.store().active_entries()[idx_a]);
        let (bx, by) = row_screen_center(&mut w, panel, shop_list, trade.store().active_entries()[idx_b]);
        let credits_start = trade.store().credits();

        // 1. Two slow clicks on the same row (> 500 ms apart) ONLY select, never buy!
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ax, ay);
        trade.store_mut().backdate_last_click_for_test(std::time::Duration::from_millis(700));
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ax, ay);
        assert_eq!(trade.store().credits(), credits_start, "Slow two clicks must not buy");

        // 2. Rapid clicks on two different rows ONLY select the 2nd row, never buy!
        click_mouse_at(&mut w, &mut r, &player, &mut trade, bx, by);
        assert_eq!(trade.store().credits(), credits_start, "Clicks on two different rows must not buy");
        assert_eq!(trade.store().locked_row(), Some(idx_b));

        // 3. Rapid clicks > slop px apart on the same row ONLY select, never buy!
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ax, ay);
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ax + 40, ay);
        assert_eq!(trade.store().credits(), credits_start, "Far-apart clicks on same row must not buy");

        // 4. True double-click on Card A immediately buys Card A (stack 3 -> 2) & preserves selection + scroll!
        //    (Previous click at ax+40 recorded a fresh click at ax+40; clicking ax+40 again completes a double-click!)
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ax + 40, ay);
        assert!(trade.store().credits() < credits_start, "Double-click MUST immediately buy Card A");
        assert_eq!(stock(&r, store).iter().find(|&&(id, _)| id == card_a_id).map(|&(_, s)| s), Some(2));
        assert_eq!(trade.store().locked_row(), Some(idx_a));
        assert_eq!(i32::from(w.ri16(shop_list + listbox::TOP).unwrap()), scroll_top);

        // 5. Third rapid click starts a new pair (no buy); fourth buys a 2nd copy (stack 2 -> 1)!
        let credits_after_one = trade.store().credits();
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ax, ay);
        assert_eq!(trade.store().credits(), credits_after_one, "3rd click after double-click must start a new pair");
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ax, ay);
        assert!(trade.store().credits() < credits_after_one, "4th click completes 2nd double-click buy");
        assert_eq!(stock(&r, store).iter().find(|&&(id, _)| id == card_a_id).map(|&(_, s)| s), Some(1));

        // 6. Double-clicking an expensive card (> buy_limit) opens the confirmation modal instead of bypassing it!
        let exp_id = 0x0077_2099u32;
        let exp_idx = trade.store().rows().0.iter().position(|row| row.item == exp_id).expect("expensive card");
        for _ in 0..10 {
            trade.input(&mut w, &mut r, &player, gui_menu::EV_WHEEL_DOWN).unwrap();
        }
        let (ex, ey) = row_screen_center(&mut w, panel, shop_list, trade.store().active_entries()[exp_idx]);
        let credits_before_exp = trade.store().credits();
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ex, ey);
        click_mouse_at(&mut w, &mut r, &player, &mut trade, ex, ey);
        assert!(trade.modal_up(), "Double-clicking an item above buy_limit must open the confirm popup");
        assert_eq!(trade.store().credits(), credits_before_exp);
        // Cancel the modal cleanly.
        trade.input(&mut w, &mut r, &player, gui_menu::EV_ESCAPE).unwrap();
        assert!(!trade.modal_up());
        assert_eq!(trade.store().credits(), credits_before_exp);

        // 7. Double-clicking in Sell view immediately sells that exact scrolled item and preserves selection & scroll!
        trade.click_tag(&mut w, &mut r, &player, "BTN_Examine").unwrap();
        assert!(trade.store().is_selling());
        let sell_list = trade.store().active_list_control();
        let sell_rows = trade.store().rows().1.to_vec();
        let sell_id = 0x0077_3000 + 12; // stacked x3 cheap scrap deep in sell list
        let sell_idx = sell_rows.iter().position(|row| row.item == sell_id).expect("stacked scrap in sell list");
        for _ in 0..sell_idx {
            trade.input(&mut w, &mut r, &player, gui_menu::EV_WHEEL_DOWN).unwrap();
        }
        let sell_top = i32::from(w.ri16(sell_list + listbox::TOP).unwrap());
        let (sx, sy) = row_screen_center(&mut w, panel, sell_list, trade.store().active_entries()[sell_idx]);
        let credits_before_sell = trade.store().credits();
        click_mouse_at(&mut w, &mut r, &player, &mut trade, sx, sy);
        assert_eq!(trade.store().credits(), credits_before_sell, "Single click in sell view only selects");
        click_mouse_at(&mut w, &mut r, &player, &mut trade, sx, sy);
        assert!(trade.store().credits() > credits_before_sell, "Double-click in sell view immediately sells exact row");
        assert_eq!(trade.store().locked_row(), Some(sell_idx));
        assert_eq!(i32::from(w.ri16(sell_list + listbox::TOP).unwrap()), sell_top);
    }

    #[test]
    fn store_scrollbar_clicks_never_trigger_double_click_buy() {
        let Some((mut w, mut r, player, mut trade, store)) = store_test_setup() else { return };
        let pc = r.server.party.controlled_creature();
        trade.open_store(&mut w, &mut r, &player, store, pc).expect("open");
        let panel = trade.store().panel().panel;
        let shop_list = trade.store().active_list_control();
        let credits_before = trade.store().credits();

        // Click row 0 once, then rapidly click the scrollbar down arrow twice: must scroll only, never buy!
        let (rx, ry) = row_screen_center(&mut w, panel, shop_list, trade.store().active_entries()[0]);
        click_mouse_at(&mut w, &mut r, &player, &mut trade, rx, ry);
        let px = w.ri32(panel + 4).unwrap();
        let py = w.ri32(panel + 8).unwrap();
        let sb_x = px + w.ri32(shop_list + listbox::SCROLLBAR + 4).unwrap() + w.ri32(shop_list + listbox::SCROLLBAR + 12).unwrap() / 2;
        let sb_bottom_y = py + w.ri32(shop_list + listbox::SCROLLBAR + 8).unwrap() + w.ri32(shop_list + listbox::SCROLLBAR + 16).unwrap() - 4;
        click_mouse_at(&mut w, &mut r, &player, &mut trade, sb_x, sb_bottom_y);
        click_mouse_at(&mut w, &mut r, &player, &mut trade, sb_x, sb_bottom_y);
        assert_eq!(trade.store().credits(), credits_before, "Scrollbar clicks must NEVER buy an item");
    }
}
