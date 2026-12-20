//! The bench is always in category 0, so only the three
//! standard slots are shown and the lightsaber layout's controls (the six-slot grid) are hidden. The upgrades
//! the 2DA names have no templates in the TSL install: with no such item in the party every slot is dim, empty
//! and offers only "none".

use tsl_gui::mem::MemWorld;
use tsl_gui::world::{Mem, Res};
use tsl_sim::swoop_bench::{Candidate, SLOTS, Session, Tables};

use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Ctx, Panel, Screen, TextBox};
use crate::gui_upgrade_entry::{UpgradeEntries, UpgradeRow};
use crate::menu_data;

/// swoopup_p's controls in the constructor's order: the singles, then the six labels and buttons of
/// the loop ("LBL_UPGRADE3%d" and "BTN_UPGRADE3%d" for 1 to 6). The constructor loads LB_DESC and LBL_SLOTNAME
/// twice (the same strings are pushed both times).
pub fn loads() -> Vec<String> {
    let mut v: Vec<String> = [
        "LBL_TITLE",
        "LB_ITEMS",
        "LB_DESC",
        "LB_DESC",
        "LBL_DESCBG",
        "LBL_DESCBG_LS",
        "3D_MODEL",
        "3D_MODEL_LS",
        "LBL_SLOTNAME",
        "LBL_SLOTNAME",
        "LBL_UPGRADES",
        "LBL_UPGRADE_COUNT",
        "LBL_A",
        "LBL_B",
        "LBL_A_ACTION",
        "LBL_BACK",
        "LBL_PROPERTY",
        "LBL_RANALOG",
        "LBL_RANALOG_LS",
        "BTN_ASSEMBLE",
        "BTN_BACK",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for i in 1..=6 {
        v.push(format!("LBL_UPGRADE3{i}"));
        v.push(format!("BTN_UPGRADE3{i}"));
    }
    v
}

fn gui_dialog_flag(w: &mut MemWorld<ResHost>, c: u32, on: bool) -> Res<()> {
    crate::gui_dialog::flag(w, c, tsl_gui::obj::control::VISIBLE, on)
}

/// visibility in category 0: (the slot view's shown controls, its hidden ones), the list view's
/// (shown, hidden). A control the function doesn't name keeps its state (LB_DESC in the list view).
pub const SLOT_VIEW_SHOWN: [&str; 7] = ["3D_MODEL", "LBL_SLOTNAME", "LBL_PROPERTY", "BTN_ASSEMBLE", "LBL_DESCBG", "LB_DESC", "LBL_RANALOG"];
pub const SLOT_VIEW_HIDDEN: [&str; 6] = ["LBL_UPGRADE_COUNT", "LBL_UPGRADES", "3D_MODEL_LS", "LBL_DESCBG_LS", "LBL_RANALOG_LS", "LB_ITEMS"];
pub const LIST_VIEW_SHOWN: [&str; 1] = ["LB_ITEMS"];
pub const LIST_VIEW_HIDDEN: [&str; 7] = ["3D_MODEL", "3D_MODEL_LS", "LBL_SLOTNAME", "LBL_UPGRADE_COUNT", "LBL_UPGRADES", "LBL_PROPERTY", "BTN_ASSEMBLE"];
/// The controls loaded twice (LB_DESC, LBL_SLOTNAME): the second of each is hidden in both views (
/// hides 0x2538 and 0x3120 and shows the first).
pub const SECOND_COPIES: [&str; 2] = ["LB_DESC", "LBL_SLOTNAME"];

/// The buttons links: the assemble button leads up and down to the
/// second slot; virtual method makes each slot button's up link itself.
pub fn links() -> Vec<(String, u32, String)> {
    let mut v = vec![("BTN_ASSEMBLE".to_string(), 0, "BTN_UPGRADE32".to_string()), ("BTN_ASSEMBLE".to_string(), 2, "BTN_UPGRADE32".to_string())];
    for i in 1..=3 {
        v.push((format!("BTN_UPGRADE3{i}"), 0, format!("BTN_UPGRADE3{i}")));
    }
    v
}

/// last strrefs: the action caption by whether the slot holds something and the party's stock of
/// its template (0x7a9b alone, or plus 0x154d for a fitted slot) and whether it is grey.
pub fn action_caption(stock: u32, fitted: bool) -> (u32, bool) {
    if stock == 0 && !fitted { (0x7a9b, true) } else { (if fitted { 0x7a9b + 0x154d } else { 0x7a9b }, false) }
}

pub struct SwoopBench {
    panel: Panel,
    list: UpgradeEntries,
    desc: TextBox,
    session: Option<Session>,
    tables: Tables,
    list_view: bool,
    slot: usize,
    cands: Vec<Candidate>,
    last_row_click: Option<(usize, std::time::Instant)>,
}

impl SwoopBench {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<SwoopBench> {
        let names = loads();
        let loads: Vec<(&str, u32)> = names.iter().map(|t| (t.as_str(), 1)).collect();
        let panel = gui_menu::build(w, "swoopup_p", &loads)?;
        let vt = crate::gui_upgrade_entry::entry_vtable(w)?;
        let list_c = panel.get("LB_ITEMS").unwrap_or(0);
        let desc = TextBox::new(w, panel.get("LB_DESC").unwrap_or(0))?;
        w.reset_scratch();
        Ok(SwoopBench { list: UpgradeEntries::new(list_c, vt), panel, desc, session: None, tables: Tables::default(), list_view: false, slot: 0, cands: Vec::new(), last_row_click: None })
    }

    /// The n-th control loaded under a tag (the constructor loads LB_DESC and LBL_SLOTNAME twice).
    fn nth(&self, tag: &str, n: usize) -> Option<u32> {
        self.panel.controls.iter().filter(|c| c.0.eq_ignore_ascii_case(tag)).nth(n).map(|c| c.2)
    }

    /// : the slot view or the list view. The slot view shows the three standard slots, hides the other
    /// three and the list.
    fn layout(&self, w: &mut MemWorld<ResHost>, list: bool) -> Res<()> {
        let (shown, hidden): (&[&str], &[&str]) = if list { (&LIST_VIEW_SHOWN, &LIST_VIEW_HIDDEN) } else { (&SLOT_VIEW_SHOWN, &SLOT_VIEW_HIDDEN) };
        for t in shown {
            gui_menu::set_visible(w, &self.panel, t, true)?;
        }
        for t in hidden {
            gui_menu::set_visible(w, &self.panel, t, false)?;
        }
        for tag in SECOND_COPIES {
            if (tag == "LBL_SLOTNAME" || !list)
                && let Some(c) = self.nth(tag, 1)
            {
                gui_dialog_flag(w, c, false)?;
            }
        }
        for i in 1..=6 {
            let on = !list && i <= 3;
            gui_menu::set_visible(w, &self.panel, &format!("LBL_UPGRADE3{i}"), on)?;
            gui_menu::set_visible(w, &self.panel, &format!("BTN_UPGRADE3{i}"), on)?;
        }
        if !list {
            for (from, dir, to) in links() {
                if let (Some(a), Some(b)) = (self.panel.get(&from), self.panel.get(&to)) {
                    w.w32(a + tsl_gui::obj::navigable::MOVE + 4 * dir, b)?;
                }
            }
        }
        Ok(())
    }

    /// : each slot's icon (the empty slot's from the table, a fitted one the item's) and the label's
    /// alpha virtual method left.
    fn show_icons(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let Some(s) = self.session.as_ref() else { return Ok(()) };
        for (i, slot) in SLOTS.iter().enumerate() {
            let icon = s.items[i].as_ref().map_or_else(|| slot.icon.to_string(), |it| menu_data::item_icon(cx.runner, it));
            let tag = format!("LBL_UPGRADE3{}", i + 1);
            gui_menu::set_fill(w, &self.panel, &tag, &icon)?;
            if let Some(c) = self.panel.get(&tag) {
                w.wf32(c + tsl_gui::obj::label::BORDER + tsl_gui::obj::border::ALPHA, s.alpha[i])?;
            }
        }
        Ok(())
    }

    /// (a slot's hover, the click's too): the slot's name or the fitted item's, the fitted upgrade's
    /// level and description, the stock of the slot's template and the action caption.
    fn show_slot(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, slot: usize) -> Res<()> {
        let Some(s) = self.session.as_ref() else { return Ok(()) };
        let stock = menu_data::find_party_stack(cx.runner, &s.tags[slot]);
        let fitted = s.items[slot].is_some();
        // The first LBL_SLOTNAME load and LBL_PROPERTY: the game's two targets, in its order.
        let first = self.nth("LBL_SLOTNAME", 0);
        let property = self.panel.get("LBL_PROPERTY");
        let params = |c: u32| gui_menu::text_params(tsl_gui::snapshot::Class::Label, c);
        match &s.items[slot] {
            None => {
                for c in [property, first].into_iter().flatten() {
                    w.tcall(gui_menu::F_SET_STRREF, params(c), &[SLOTS[slot].name])?;
                }
            }
            Some(item) => {
                let name = menu_data::item_name(&mut w.host, item, cx.player);
                for c in [first, property].into_iter().flatten() {
                    gui_menu::set_text_at(w, params(c), &name)?;
                }
                // The row whose template is the item's tag: "<level> <desc_strref's text>".
                if let Some(row) = self.tables.rows.iter().find(|r| r.template.eq_ignore_ascii_case(&item.object.tag)) {
                    let mut text = row.level.to_string().into_bytes();
                    text.push(b' ');
                    text.extend_from_slice(&menu_data::gui_string(&w.host, row.desc_strref as u32));
                    gui_menu::set_text(w, &self.panel, "LBL_PROPERTY", &text)?;
                }
            }
        }
        gui_menu::set_text(w, &self.panel, "LBL_UPGRADE_COUNT", stock.to_string().as_bytes())?;
        gui_menu::set_strref(w, &self.panel, "LBL_UPGRADES", 0xa42a)?;
        let (strref, grey) = action_caption(stock, fitted);
        gui_menu::set_color(w, &self.panel, "LBL_A_ACTION", if grey { gui_menu::GREY } else { crate::gui_upgrade_entry::BLUE })?;
        gui_menu::set_strref(w, &self.panel, "LBL_A_ACTION", strref)?;
        w.reset_scratch();
        Ok(())
    }

    fn slot_of(&self, c: u32) -> Option<usize> {
        let tag = self.panel.tag(c)?;
        (0..3).find(|i| tag.eq_ignore_ascii_case(&format!("BTN_UPGRADE3{}", i + 1)))
    }

    /// : the list for a slot.
    fn show_list(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, slot: usize) -> Res<()> {
        let Some(s) = self.session.as_ref() else { return Ok(()) };
        let cands = s.candidates(cx.runner, slot, &self.tables);
        let mut rows = Vec::new();
        for c in &cands {
            rows.push(if c.item == tsl_items::INVALID {
                UpgradeRow::none(c.row, false)
            } else {
                match tsl_sim::workbench::find_listed(cx.runner, c.item).or_else(|| s.items.iter().flatten().find(|i| i.object.id.0 == c.item).cloned()) {
                    Some(it) => UpgradeRow { id: c.item, name: menu_data::item_name(&mut w.host, &it, cx.player), icon: menu_data::item_icon(cx.runner, &it), stack: it.stack_size, equipped: false, disabled: false, row: c.row },
                    None => UpgradeRow::none(c.row, false),
                }
            });
        }
        self.list.set(w, &rows)?;
        gui_menu::select(w, self.list.list, 0)?;
        self.slot = slot;
        self.cands = cands;
        self.list_view = true;
        self.layout(w, true)?;
        cx.log.push(format!("swoop: slot {slot} offers {} entries", rows.len()));
        w.reset_scratch();
        Ok(())
    }

    /// : back to the slot view, the icons and the slot's texts again.
    fn show_slot_view(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.list_view = false;
        self.layout(w, false)?;
        self.show_icons(w, cx)?;
        let slot = self.slot;
        self.show_slot(w, cx, slot)
    }

    /// on entry `index` of the list.
    fn choose(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        let Some(cand) = self.cands.get(index).cloned() else { return Ok(()) };
        let slot = self.slot;
        if let Some(mut s) = self.session.take() {
            let done = s.choose(cx.runner, slot, &cand, &self.tables);
            cx.log.push(format!("swoop: slot {slot} <- {:#x} (row {}): {}; fitted row {}", cand.item, cand.row, if done { "done" } else { "no change" }, s.installed[slot]));
            self.session = Some(s);
        }
        self.show_slot_view(w, cx)
    }

    /// (the back button): from the slot view the items are restored and the screen closes; from the
    /// list, back to the slots.
    fn back(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<Act> {
        if self.list_view {
            self.show_slot_view(w, cx)?;
            return Ok(Act::Done);
        }
        if let Some(s) = self.session.take() {
            s.cancel(cx.runner);
        }
        cx.log.push("swoop: left as it was".into());
        Ok(Act::Close)
    }

    /// : the fitted rows go to the party table and the screen closes.
    fn assemble(&mut self, cx: &mut Ctx) -> Act {
        if let Some(s) = self.session.take() {
            s.assemble(cx.runner);
        }
        cx.log.push("swoop: assembled".into());
        Act::Close
    }
}

impl Screen for SwoopBench {
    fn panel(&self) -> &Panel {
        &self.panel
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.tables = Tables::load(&cx.runner.server);
        self.session = Some(Session::open(cx.runner, &self.tables));
        self.list_view = false;
        self.slot = 0;
        self.layout(w, false)?;
        self.show_icons(w, cx)?;
        if let Some(b) = self.panel.get("BTN_UPGRADE31") {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.panel.panel, &[b, 0])?;
        }
        self.show_slot(w, cx, 0)?;
        self.desc.set(w, b"")?;
        cx.log.push(format!("swoop: bench open ({} rows)", self.tables.rows.len()));
        w.reset_scratch();
        Ok(())
    }

    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            0x28 | 0x2e | gui_menu::EV_ESCAPE => {
                let m = w.manager;
                let _ = w.tcall(0x0041_22a0, m, &[0]);
                w.reset_scratch();
                self.back(w, cx)
            }
            // virtual method: the description's scroll keys.
            0x39 | 0x3a => {
                w.vcall(self.desc.list, 0x3c, &[if event == 0x39 { gui_menu::EV_UP } else { gui_menu::EV_DOWN }, 1]).ok();
                w.reset_scratch();
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        let tag = self.panel.tag(c).unwrap_or("").to_string();
        match tag.as_str() {
            "BTN_ASSEMBLE" => return Ok(self.assemble(cx)),
            "BTN_BACK" => {
                let m = w.manager;
                let _ = w.tcall(0x0041_22a0, m, &[0]);
                w.reset_scratch();
                return self.back(w, cx);
            }
            "LB_ITEMS" => {
                if let Some((i, _)) = gui_menu::selected(w, self.list.list)? {
                    self.choose(w, cx, i)?;
                }
                return Ok(Act::Done);
            }
            _ => {}
        }
        if let Some(slot) = self.slot_of(c) {
            self.last_row_click = None;
            self.show_list(w, cx, slot)?;
        } else if let Some(i) = self.list.index_of(c) {
            let now = std::time::Instant::now();
            let double_click = self
                .last_row_click
                .is_some_and(|(prev, at)| prev == i && now.duration_since(at) <= std::time::Duration::from_millis(450));
            gui_menu::select(w, self.list.list, i as i32)?;
            if let Some(cand) = self.cands.get(i) {
                let text = if cand.item == tsl_items::INVALID {
                    Vec::new()
                } else {
                    let item = tsl_sim::workbench::find_listed(cx.runner, cand.item).or_else(|| self.session.as_ref().and_then(|s| s.items.iter().flatten().find(|x| x.object.id.0 == cand.item).cloned()));
                    match item {
                        Some(it) => {
                            let d = menu_data::loc_text(&w.host, &it.desc_identified);
                            if d.is_empty() { menu_data::gui_string(&w.host, 0x7dac) } else { d }
                        }
                        None => menu_data::gui_string(&w.host, 0x7dac),
                    }
                };
                self.desc.set(w, &text)?;
            }
            if double_click {
                self.last_row_click = None;
                self.choose(w, cx, i)?;
            } else {
                self.last_row_click = Some((i, now));
            }
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        if self.list_view {
            // : the entry's item description (GUI string 0x7dac when empty), nothing for "none".
            if let Some(i) = self.list.index_of(c)
                && let Some(cand) = self.cands.get(i)
            {
                let text = if cand.item == tsl_items::INVALID {
                    Vec::new()
                } else {
                    let item = tsl_sim::workbench::find_listed(cx.runner, cand.item).or_else(|| self.session.as_ref().and_then(|s| s.items.iter().flatten().find(|x| x.object.id.0 == cand.item).cloned()));
                    match item {
                        Some(it) => {
                            let d = menu_data::loc_text(&w.host, &it.desc_identified);
                            if d.is_empty() { menu_data::gui_string(&w.host, 0x7dac) } else { d }
                        }
                        None => menu_data::gui_string(&w.host, 0x7dac),
                    }
                };
                self.desc.set(w, &text)?;
            }
        } else if let Some(slot) = self.slot_of(c) {
            self.slot = slot;
            self.show_slot(w, cx, slot)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constructor_loads_in_order_with_the_two_doubled_tags() {
        let l = loads();
        assert_eq!(l.len(), 21 + 12);
        assert_eq!(&l[..4], ["LBL_TITLE", "LB_ITEMS", "LB_DESC", "LB_DESC"]);
        assert_eq!(l.iter().filter(|t| *t == "LBL_SLOTNAME").count(), 2);
        assert_eq!(&l[19..23], ["BTN_ASSEMBLE", "BTN_BACK", "LBL_UPGRADE31", "BTN_UPGRADE31"]);
        assert_eq!(l.last().unwrap(), "BTN_UPGRADE36");
    }

    #[test]
    fn the_action_caption_follows() {
        // Nothing in stock and nothing fitted: 0x7a9b in grey; otherwise blue, 0x154d further on for a fitted slot.
        assert_eq!(action_caption(0, false), (0x7a9b, true));
        assert_eq!(action_caption(3, false), (0x7a9b, false));
        assert_eq!(action_caption(0, true), (0x7a9b + 0x154d, false));
    }

    #[test]
    fn the_links_make_each_slot_its_own_up_and_the_assemble_button_lead_to_the_second() {
        let l = links();
        assert!(l.contains(&("BTN_ASSEMBLE".to_string(), 0, "BTN_UPGRADE32".to_string())));
        assert!(l.contains(&("BTN_ASSEMBLE".to_string(), 2, "BTN_UPGRADE32".to_string())));
        assert_eq!(l.iter().filter(|(a, d, b)| a == b && *d == 0).count(), 3);
    }

    /// The bench over 301NAR-party (skipped without the install and the save): its controls are built, the slot
    /// view shows three slots and no list, the list view the list, and backing out leaves the party as it was.
    #[test]
    fn the_bench_opens_lists_and_backs_out() {
        let Some(game) = tsl_render::steam_install() else { return };
        let save = std::path::Path::new("__REDEMPTION_TEST_SAVES__/301NAR-party");
        if !save.is_dir() {
            return;
        }
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("the GUI's world");
        let mut runner = menu_data::runner_for_save(&game, save).expect("the save's simulation");
        let player = menu_data::player_of(&mut runner);
        let mut trade = crate::gui_trade::Trade::new(&mut w).expect("the host");
        let items = runner.server.party.items.len();
        trade.open_swoop(&mut w, &mut runner, &player).expect("opened");
        assert!(trade.is_open());
        let visible = |w: &mut MemWorld<ResHost>, b: &SwoopBench, tag: &str| w.r32(b.panel.get(tag).unwrap() + tsl_gui::obj::control::FLAGS).unwrap() & tsl_gui::obj::control::VISIBLE != 0;
        {
            let b = trade.swoop();
            for t in ["BTN_UPGRADE31", "BTN_UPGRADE33", "BTN_ASSEMBLE", "3D_MODEL"] {
                assert!(visible(&mut w, b, t), "{t}");
            }
            for t in ["BTN_UPGRADE34", "BTN_UPGRADE36", "LB_ITEMS", "LBL_UPGRADE_COUNT"] {
                assert!(!visible(&mut w, b, t), "{t}");
            }
            // Each slot button's up link is itself; the assemble button leads to the second slot.
            let s1 = b.panel.get("BTN_UPGRADE31").unwrap();
            assert_eq!(w.r32(s1 + tsl_gui::obj::navigable::UP).unwrap(), s1);
            assert_eq!(w.r32(b.panel.get("BTN_ASSEMBLE").unwrap() + tsl_gui::obj::navigable::UP).unwrap(), b.panel.get("BTN_UPGRADE32").unwrap());
        }
        // with nothing fitted: the slot's name strref in LBL_PROPERTY and the first LBL_SLOTNAME; the
        // second copy is never written.
        {
            let b = trade.swoop();
            let strref = |w: &mut MemWorld<ResHost>, c: u32| w.r32(gui_menu::text_params(tsl_gui::snapshot::Class::Label, c) + tsl_gui::obj::text::P_STRREF).unwrap();
            let (first, second) = (b.nth("LBL_SLOTNAME", 0).unwrap(), b.nth("LBL_SLOTNAME", 1).unwrap());
            let slot = SLOTS[b.slot].name;
            assert_eq!(strref(&mut w, first), slot);
            assert_eq!(strref(&mut w, b.panel.get("LBL_PROPERTY").unwrap()), slot);
            assert_ne!(strref(&mut w, second), slot);
        }
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_UPGRADE32").unwrap());
        {
            let b = trade.swoop();
            assert!(visible(&mut w, b, "LB_ITEMS") && !visible(&mut w, b, "BTN_UPGRADE31") && !visible(&mut w, b, "BTN_ASSEMBLE"));
            // "None" is always offered (the install has no swoop upgrade items to add).
            assert!(!b.list.shown.is_empty() && b.list.shown[0].id == gui_menu::NO_ITEM);
        }
        // Back from the list to the slots, then out: the repository is as it was.
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_BACK").unwrap());
        assert!(trade.is_open());
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_BACK").unwrap());
        assert!(!trade.is_open());
        assert_eq!(runner.server.party.items.len(), items);
    }
}
