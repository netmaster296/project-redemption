//! The workbench's upgrade screens standalone, over tsl-sim's items ("Workbench and
//! upgrade screens"): CSWGuiUpgradeSelection (upgradesel_p: the party's upgradable items by
//! category) and CSWGuiUpgrade (upgrade_p: the slots of one item, the list of what fits a slot
//! assemble and back). The item select panel between them (CSWGuiUpgradeItemSelect
//! upgradeitems_p) only takes the chosen item aside and opens the upgrade screen when it is
//! given an item, which the selection always does; its own list is reachable from nowhere in the
//! game's screens, so it is not built (the item handling is tsl-sim's `workbench::take_aside`
//! and `put_back`).

use tsl_gui::mem::MemWorld;
use tsl_gui::world::{Mem, Res};
use tsl_items::INVALID;
use tsl_items::upgrade::{self, SLOTS};
use tsl_sim::workbench::{self, Aside, Candidate, Listed, Session, UpgradeOpen, UpgradeTables};

use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Ctx, Message, Panel, Screen, TextBox};
use crate::gui_upgrade_entry::{self, UpgradeEntries, UpgradeRow};
use crate::menu_data;

fn play(w: &mut MemWorld<ResHost>, row: u32) {
    let m = w.manager;
    let _ = w.tcall(0x0041_22a0, m, &[row]);
    w.reset_scratch();
}

/// upgradesel_p's controls in the constructor's order.
const SEL_LOADS: [&str; 11] = ["LBL_TITLE", "LBL_TITLE2", "BTN_ALL", "BTN_LIGHTSABER", "BTN_RANGED", "BTN_MELEE", "BTN_ARMOR", "LB_UPGRADELIST", "LB_DESCRIPTION", "BTN_BACK", "BTN_UPGRADEITEMS"];
const SEL_LOADS_LAST: &str = "BTN_CREATEITEMS";

/// The tab buttons by the id the constructor gives them: all, lightsaber, ranged, melee, armour.
const TABS: [&str; 5] = ["BTN_ALL", "BTN_LIGHTSABER", "BTN_RANGED", "BTN_MELEE", "BTN_ARMOR"];

/// upgradeitems_p's controls in CSWGuiUpgradeItemSelect's constructor's order.
const ITEM_SELECT_LOADS: [&str; 5] = ["LBL_TITLE", "LB_ITEMS", "LB_DESCRIPTION", "BTN_UPGRADEITEM", "BTN_BACK"];

/// upgrade_p's controls in the constructor's order.
pub fn up_loads() -> Vec<String> {
    let mut v: Vec<String> = ["LBL_TITLE", "LBL_TITLE2", "LB_ITEMS", "LB_DESC", "LBL_DESCBG", "LBL_DESCBG_LS", "3D_MODEL", "3D_MODEL_LS", "LBL_SLOTNAME", "LBL_PROPERTY", "BTN_ASSEMBLE", "BTN_OK", "BTN_BACK"].iter().map(|s| s.to_string()).collect();
    for i in 1..=3 {
        v.push(format!("LBL_UPGRADE3{i}"));
        v.push(format!("BTN_UPGRADE3{i}"));
    }
    for i in 1..=6 {
        v.push(format!("LBL_UPGRADE3{i}_LS"));
        v.push(format!("BTN_UPGRADE3{i}_LS"));
    }
    v
}

const UP_KEY_HINTS: [(&str, u8); 3] = [("BTN_BACK", 0x62), ("BTN_ASSEMBLE", 0x78), ("BTN_OK", 0x61)];

/// GetArmorModelAndTextureResRef's row of appearance.2da (its first argument, 0x89).
const ARMOUR_ROW: i32 = 0x89;

/// CSWGuiUpgrade::GetArmorModelAndTextureResRef: the model is appearance.2da row 0x89's `Model<L>`
/// cell ("" when there is none) and the texture its `TEX<L>` cell followed by the texture variation as "%02d"
/// (0 as 1), `L` being the letter of the base item's BodyVar (1..14, 0 as 1: 'A' + n - 1). When no TGA or TPC
/// of that name exists the texture becomes the MODEL's cell with "01" (the engine formats it from the model
/// string, not the texture cell: the cell was overwritten by the first format); a missing `TEX<L>` cell leaves
/// the texture empty. `cell` answers a column's text when the cell exists.
pub fn armour_model_and_texture(cell: &dyn Fn(&str) -> Option<Vec<u8>>, body: u8, texture: u8, exists: &dyn Fn(&str) -> bool) -> (Vec<u8>, Vec<u8>) {
    let letter = (body.clamp(1, 14) + 0x40) as char;
    let n = texture.max(1);
    let text = |c: Vec<u8>| c.iter().take_while(|&&b| b != 0).copied().collect::<Vec<u8>>();
    let model = cell(&format!("Model{letter}")).map(text).unwrap_or_default();
    let texture = match cell(&format!("TEX{letter}")).map(text) {
        None => Vec::new(),
        Some(mut t) => {
            t.extend_from_slice(format!("{n:02}").as_bytes());
            // CResRef keeps 16 characters.
            let name: String = String::from_utf8_lossy(&t).chars().take(16).collect();
            if exists(&name) {
                t
            } else {
                let mut m = model.clone();
                m.extend_from_slice(b"01");
                m
            }
        }
    };
    (model, texture)
}

/// CSWBaseItem::GetModelResRef(variation, 'm'): "%s_%03d" of the ItemClass, "%s_m_%03d" for a
/// GenderSpecific base item, lower case and 16 characters at most.
fn item_model_name(res: &mut tsl_render::resources::Resources, base_item: u32, variation: u8) -> String {
    let Some(items) = res.table("baseitems") else { return String::new() };
    let row = base_item as usize;
    let Some(class) = items.get(row, "itemclass") else { return String::new() };
    let generic = items.get(row, "genderspecific").is_some_and(|g| g.trim().parse::<i32>().unwrap_or(0) != 0);
    tsl_render::dress::item_model_name(class, generic, 0, variation)
}

/// virtual method's turn of the model: YawPitchRoll(-dt * 70) degrees.
pub fn spin_degrees(dt: f32) -> f32 {
    -dt * 70.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Selection,
    Upgrade,
}

/// What the screens' modal stack holds.
pub struct Bench {
    sel: Panel,
    up: Panel,
    sel_list: UpgradeEntries,
    up_list: UpgradeEntries,
    /// CSWGuiUpgradeItemSelect, the panel the selection adds with the item it was told: built as the
    /// game's constructor builds it; its list is never shown.
    #[allow(dead_code)]
    pub item_select: Panel,
    sel_desc: TextBox,
    up_desc: TextBox,
    pub stage: Stage,
    tab: u8,
    /// arguments.
    open: Option<UpgradeOpen>,
    creatures: Vec<u32>,
    sel_rows: Vec<Listed>,
    aside: Option<Aside>,
    session: Option<Session>,
    tables: UpgradeTables,
    /// The upgrade screen shows the list of candidates and for which slot.
    list_view: bool,
    slot: usize,
    cands: Vec<Candidate>,
    /// The message box the last call asked for
    /// taken by the host.
    message: Option<Message>,
    /// Whether the item model hangs on the lights model's rotate hook (CSWGuiUpgrade::virtual method turns it
    /// otherwise).
    hooked: bool,
    /// The view the model is in (3D_MODEL or 3D_MODEL_LS) and what it shows, while the slot view is up.
    shot: Option<(&'static str, crate::gui_scene::ItemShot)>,
    /// The item the upgrade screen was opened from the forced start (ShowUpgradeScreen's oItem).
    forced: bool,
    logged_list: String,
    /// BTN_CREATEITEMS (or a skipped upgrade list) asked for the creation bench; the host adds it.
    create_wanted: bool,
    blue_box: bool,
    /// Last row clicked in the item selection list (single click selects+describes; double click opens).
    last_sel_click: Option<(usize, std::time::Instant)>,
    /// Last row clicked in the mod candidate list (single click selects+describes; double click installs).
    last_up_click: Option<(usize, std::time::Instant)>,
    /// Locked item selection index (persists across mouse movement toward BTN_UPGRADEITEMS).
    sel_locked: Option<usize>,
    /// Locked upgrade mod candidate index (persists across mouse movement toward BTN_OK).
    up_locked: Option<usize>,
}

pub fn slot_links(category: u8) -> Vec<(String, u32, String)> {
    let b = |ls: bool, i: u32| format!("BTN_UPGRADE3{i}{}", if ls { "_LS" } else { "" });
    let l = |ls: bool, from: u32, dir: u32, to: u32| (b(ls, from), dir, b(ls, to));
    match category {
        1 => vec![
            l(true, 1, 3, 4),
            l(true, 4, 1, 1),
            l(true, 2, 3, 5),
            l(true, 5, 1, 2),
            l(true, 3, 3, 6),
            l(true, 6, 1, 3),
            l(true, 1, 2, 2),
            l(true, 2, 0, 1),
            l(true, 2, 2, 3),
            l(true, 3, 0, 2),
            l(true, 4, 2, 5),
            l(true, 5, 0, 4),
            l(true, 5, 2, 6),
            l(true, 6, 0, 5),
            l(false, 2, 1, 3),
            l(false, 1, 3, 3),
            l(false, 3, 3, 2),
            l(false, 3, 1, 1),
        ],
        4 => vec![l(false, 1, 3, 2), l(false, 2, 1, 1)],
        _ => vec![l(false, 2, 1, 3), l(false, 1, 3, 3), l(false, 3, 3, 2), l(false, 3, 1, 1)],
    }
}

/// Visual 2D slot navigation matching the exact screen coordinates of `upgrade_p.gui`:
/// - Standard 3-slot weapons (`cat = 2 | 3`): `slot 0` (`BTN_UPGRADE31`, X=115) — `slot 2`
///   (`BTN_UPGRADE33`, X=220) — `slot 1` (`BTN_UPGRADE32`, X=325). Left/Right move strictly
///   along visual X order `[0, 2, 1]` and stop at the ends rather than wrapping backwards.
/// - 2-slot armor (`cat = 4`): `slot 0` (`BTN_UPGRADE31`, X=115) — `slot 1` (`BTN_UPGRADE32`, X=325).
/// - 6-slot lightsaber (`cat = 1`): left column `0, 1, 2` (X=100, Y=127/201/275) and right column
///   `3, 4, 5` (X=340, Y=127/201/275). Left/Right move horizontally between columns on the same row;
///   Up/Down move vertically within the current column.
pub fn next_upgrade_slot(category: u8, cur: usize, event: u32) -> usize {
    let dir: Option<u32> = match event {
        0x31 | 0x3d => Some(0), // UP (`EV_UP == 0x31`)
        0x2f | 0x3f | gui_menu::EV_LEFT => Some(1), // LEFT
        0x32 | 0x3e => Some(2), // DOWN (`EV_DOWN == 0x32`)
        0x30 | 0x40 | gui_menu::EV_RIGHT => Some(3), // RIGHT
        _ => None,
    };
    let Some(dir) = dir else {
        return cur;
    };
    match category {
        1 => {
            // 6-slot lightsaber: left col (0,1,2), right col (3,4,5)
            let c = cur.min(5);
            match dir {
                0 => if c % 3 > 0 { c - 1 } else { c },        // UP
                2 => if c % 3 < 2 { c + 1 } else { c },        // DOWN
                1 => if c >= 3 { c - 3 } else { c },           // LEFT (right col -> left col)
                3 => if c < 3 { c + 3 } else { c },            // RIGHT (left col -> right col)
                _ => c,
            }
        }
        4 => {
            // 2-slot armor: slot 0 (LEFT=115), slot 1 (LEFT=325)
            let c = cur.min(1);
            match dir {
                1 => 0, // LEFT
                3 => 1, // RIGHT
                _ => c,
            }
        }
        _ => {
            // 3-slot weapons (ranged / melee): visual L->R order is [0 (31), 2 (33), 1 (32)]
            let order = [0usize, 2, 1];
            let pos = order.iter().position(|&s| s == cur).unwrap_or(0);
            match dir {
                1 => order[pos.saturating_sub(1)],           // LEFT
                3 => order[(pos + 1).min(order.len() - 1)],  // RIGHT
                _ => cur.min(2),
            }
        }
    }
}

impl Bench {
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Bench> {
        let entry_vtable = gui_upgrade_entry::entry_vtable(w)?;
        let mut loads: Vec<(&str, u32)> = SEL_LOADS.iter().map(|t| (*t, 1)).collect();
        loads.push((SEL_LOADS_LAST, 1));
        let sel = gui_menu::build(w, "upgradesel_p", &loads)?;
        let names = up_loads();
        let loads: Vec<(&str, u32)> = names.iter().map(|t| (t.as_str(), 1)).collect();
        let up = gui_menu::build(w, "upgrade_p", &loads)?;
        for (tag, key) in UP_KEY_HINTS {
            crate::gui_options::hint(w, &up, tag, key)?;
        }
        let item_select = Self::build_item_select(w)?;
        let sel_list_c = sel.get("LB_UPGRADELIST").unwrap_or(0);
        let up_list_c = up.get("LB_ITEMS").unwrap_or(0);
        let sel_desc = TextBox::new(w, sel.get("LB_DESCRIPTION").unwrap_or(0))?;
        let up_desc = TextBox::new(w, up.get("LB_DESC").unwrap_or(0))?;
        if sel_list_c != 0 {
            // The constructor sets bit 5 of the list's flags (0xa4 virtual with 1), and we set
            // SELECT_ON_LEFT_CLICK (bit 0) so passive hover never steals the selected item row.
            let bits = 0x20 | tsl_gui::obj::listbox::SELECT_ON_LEFT_CLICK;
            w.wbits(sel_list_c + tsl_gui::obj::listbox::FLAGS, bits, bits)?;
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, sel.panel, &[sel_list_c, 0])?;
        }
        if up_list_c != 0 {
            w.wbits(up_list_c + tsl_gui::obj::listbox::FLAGS, tsl_gui::obj::listbox::SELECT_ON_LEFT_CLICK, tsl_gui::obj::listbox::SELECT_ON_LEFT_CLICK)?;
        }
        w.reset_scratch();
        Ok(Bench {
            sel_list: UpgradeEntries::new(sel_list_c, entry_vtable),
            up_list: UpgradeEntries::new(up_list_c, entry_vtable),
            sel,
            up,
            item_select,
            sel_desc,
            up_desc,
            stage: Stage::Selection,
            tab: 0,
            open: None,
            creatures: Vec::new(),
            sel_rows: Vec::new(),
            aside: None,
            session: None,
            tables: UpgradeTables::default(),
            list_view: false,
            slot: 0,
            cands: Vec::new(),
            message: None,
            hooked: false,
            shot: None,
            forced: false,
            logged_list: String::new(),
            create_wanted: false,
            blue_box: false,
            last_sel_click: None,
            last_up_click: None,
            sel_locked: None,
            up_locked: None,
        })
    }

    /// CSWGuiUpgradeItemSelect::CSWGuiUpgradeItemSelect: upgradeitems_p with its five controls in the
    /// constructor's order; the description list gets its flag ( = 1: the same bit 5 of the flags the
    /// other description lists have), the two buttons lose the highlight bit (flags &= ~4: 0x27 events only), and
    /// the item list is the active control. (The constructor also makes the CSWGuiUpgrade the panel opens: that is
    /// `up`.)
    fn build_item_select(w: &mut MemWorld<ResHost>) -> Res<Panel> {
        let loads: Vec<(&str, u32)> = ITEM_SELECT_LOADS.iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "upgradeitems_p", &loads)?;
        if let Some(desc) = p.get("LB_DESCRIPTION") {
            w.wbits(desc + tsl_gui::obj::listbox::FLAGS, 0x20, 0x20)?;
        }
        for t in ["BTN_UPGRADEITEM", "BTN_BACK"] {
            if let Some(b) = p.get(t) {
                w.wbits(b + tsl_gui::obj::control::FLAGS, tsl_gui::obj::control::HIGHLIGHTS, 0)?;
            }
        }
        if let Some(list) = p.get("LB_ITEMS") {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[list, 0])?;
        }
        w.reset_scratch();
        Ok(p)
    }

    /// arguments for the screen about to be added.
    pub fn target(&mut self, open: UpgradeOpen) {
        self.open = Some(open);
    }

    /// The creation bench was asked for since the last call.
    pub fn take_create_request(&mut self) -> bool {
        std::mem::take(&mut self.create_wanted)
    }

    /// ShowUpgradeScreen's arguments for the selection that is up.
    pub fn opened_for(&self) -> Option<&UpgradeOpen> {
        self.open.as_ref()
    }

    /// ShowUpgradeScreen's nDisableUpgrade: the upgrade list is skipped.
    pub fn no_upgrade(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.no_upgrade)
    }

    pub fn current(&self) -> &Panel {
        match self.stage {
            Stage::Selection => &self.sel,
            Stage::Upgrade => &self.up,
        }
    }

    /// The creatures whose equipment the lists walk.
    fn party(cx: &Ctx) -> Vec<u32> {
        menu_data::party(cx.runner)
    }

    /// entry for a listed item: the item's name, icon and
    /// stack; "None" for an item the game has no object for.
    fn entry_of(w: &mut MemWorld<ResHost>, cx: &mut Ctx, l: &Listed) -> UpgradeRow {
        match workbench::find_listed(cx.runner, l.item) {
            Some(item) => UpgradeRow { id: l.item, name: menu_data::item_name(&mut w.host, &item, cx.player), icon: menu_data::item_icon(cx.runner, &item), stack: item.stack_size, equipped: l.worn(), disabled: false, row: -1 },
            None => UpgradeRow::none(-1, false),
        }
    }

    fn set_tab_colours(&self, w: &mut MemWorld<ResHost>) -> Res<()> {
        for (i, t) in TABS.iter().enumerate() {
            gui_menu::set_default_color(w, &self.sel, t, if i == self.tab as usize { gui_menu::HIGHLIGHT } else { gui_menu::NORMAL })?;
            gui_menu::set_color(w, &self.sel, t, if i == self.tab as usize { gui_menu::HIGHLIGHT } else { gui_menu::NORMAL })?;
        }
        Ok(())
    }

    /// : the selection's list for the tab.
    pub(crate) fn fill_selection(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let rows = workbench::listed(cx.runner, &self.creatures, self.tab);
        let entries: Vec<UpgradeRow> = rows.iter().map(|l| Self::entry_of(w, cx, l)).collect();
        self.sel_list.set(w, &entries)?;
        self.sel_rows = rows;
        let btn = self.sel.get("BTN_UPGRADEITEMS").unwrap_or(0);
        if self.sel_rows.is_empty() {
            self.sel_locked = None;
            gui_menu::select(w, self.sel_list.list, -1)?;
            self.sel_desc.set(w, b"")?;
            if btn != 0 {
                w.vcall(btn, gui_menu::V_SET_ENABLED, &[0])?;
            }
        } else {
            self.sel_locked = None;
            gui_menu::select(w, self.sel_list.list, 0)?;
            self.sync_locked_highlight(w, &self.sel_list, Some(0))?;
            if btn != 0 {
                w.vcall(btn, gui_menu::V_SET_ENABLED, &[1])?;
            }
            self.describe_selection(w, cx, 0)?;
        }
        if self.sel_list.list != 0 {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.sel.panel, &[self.sel_list.list, 0])?;
        }
        w.reset_scratch();
        let names = entries.iter().take(8).map(|e| String::from_utf8_lossy(&e.name).into_owned()).collect::<Vec<_>>().join(" | ");
        let line = format!("upgrade: list, tab {}, {} items: {}{}", self.tab, entries.len(), names, if entries.len() > 8 { " | ..." } else { "" });
        if line != self.logged_list {
            cx.log.push(line.clone());
            self.logged_list = line;
        }
        Ok(())
    }

    /// Active selection-list row: locked click selection first, else listbox selection.
    fn active_sel_index(&self, w: &mut MemWorld<ResHost>) -> Option<usize> {
        self.sel_locked
            .filter(|&i| i < self.sel_rows.len())
            .or_else(|| gui_menu::selected(w, self.sel_list.list).ok().flatten().map(|(i, _)| i))
    }

    /// Active upgrade-candidate row: locked click selection first, else listbox selection.
    fn active_up_index(&self, w: &mut MemWorld<ResHost>) -> Option<usize> {
        self.up_locked
            .filter(|&i| i < self.cands.len())
            .or_else(|| gui_menu::selected(w, self.up_list.list).ok().flatten().map(|(i, _)| i))
    }

    /// Keeps the locked row visually highlighted even when the mouse moves over to action buttons.
    fn sync_locked_highlight(&self, w: &mut MemWorld<ResHost>, entries: &UpgradeEntries, locked: Option<usize>) -> Res<()> {
        for (idx, &ctrl) in entries.entries.iter().enumerate() {
            let bit = if locked == Some(idx) { tsl_gui::obj::control::ACTIVE } else { 0 };
            w.wbits(ctrl + tsl_gui::obj::control::FLAGS, tsl_gui::obj::control::ACTIVE, bit)?;
        }
        Ok(())
    }

    /// : the examine text of the entry in LB_DESCRIPTION (GUI string 0x7dac when empty).
    fn describe_selection(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        let Some(l) = self.sel_rows.get(index).copied() else { return Ok(()) };
        let text = self.examine_text(w, cx, l.item);
        self.sel_desc.set(w, &text)
    }

    /// Populates `LB_DESC` with a hovered or selected upgrade mod's exact slot bonuses + examine text
    /// so the player sees what every mod does BEFORE installing it into the slot!
    fn describe_candidate(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        let Some(cand) = self.cands.get(index).cloned() else {
            return self.up_desc.set(w, b"");
        };
        if cand.item == INVALID {
            return self.up_desc.set(w, b"Empty Slot (remove installed upgrade)");
        }
        let found = workbench::find_listed(cx.runner, cand.item)
            .or_else(|| self.session.as_ref().and_then(|s| s.slots.iter().flatten().find(|i| i.object.id.0 == cand.item).cloned()));
        let mut out = Vec::new();
        if let Some(it) = found {
            let name = menu_data::item_name(&mut w.host, &it, cx.player);
            let slot_fx = menu_data::slot_text(&mut w.host, cx.tables, &it);
            let exam = menu_data::examine(&mut w.host, cx.tables, cx.runner, &it, cx.player);
            if !slot_fx.is_empty() {
                if !name.is_empty() {
                    out.extend_from_slice(&name);
                    out.extend_from_slice(b"\n");
                }
                out.extend_from_slice(&slot_fx);
                if !exam.is_empty() {
                    out.extend_from_slice(b"\n\n");
                    out.extend_from_slice(&exam);
                }
            } else if !exam.is_empty() {
                out = exam;
            } else if !name.is_empty() {
                out = name;
            }
        }
        if out.is_empty() {
            out = menu_data::gui_string(&w.host, 0x7dac);
        }
        self.up_desc.set(w, &out)
    }

    fn examine_text(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, item: u32) -> Vec<u8> {
        if item == INVALID {
            return Vec::new();
        }
        let found = workbench::find_listed(cx.runner, item).or_else(|| self.session.as_ref().and_then(|s| s.slots.iter().flatten().find(|i| i.object.id.0 == item).cloned()));
        let Some(it) = found else { return Vec::new() };
        let text = menu_data::examine(&mut w.host, cx.tables, cx.runner, &it, cx.player);
        if text.is_empty() { menu_data::gui_string(&w.host, 0x7dac) } else { text }
    }

    /// screen: the selection panel added, filled, and the forced item opened.
    fn selection_opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.stage = Stage::Selection;
        self.last_sel_click = None;
        self.last_up_click = None;
        self.tab = 0;
        self.message = None;
        self.tables = UpgradeTables::load(&cx.runner.server);
        self.creatures = Self::party(cx);
        let open = self.open.clone().unwrap_or(UpgradeOpen { item: INVALID, character: INVALID, no_creation: false, no_upgrade: false, background: String::new() });
        // virtual method: the creation button hidden by oDisableItemCreation.
        gui_menu::set_visible(w, &self.sel, "BTN_CREATEITEMS", !open.no_creation)?;
        self.set_tab_colours(w)?;
        self.fill_selection(w, cx)?;
        cx.log.push(format!("upgrade: workbench open (item {:#x}, creation {}, upgrades {})", open.item, if open.no_creation { "off" } else { "on" }, if open.no_upgrade { "off" } else { "on" }));
        if open.no_upgrade {
            // The selection's virtual method adds the creation bench at once.
            self.create_wanted = true;
        }
        if open.item != INVALID
            && let Some(l) = workbench::listed_item(cx.runner, &self.creatures, open.item)
        {
            self.forced = true;
            self.open_upgrade(w, cx, l)?;
        }
        Ok(())
    }

    /// and ItemSelect::virtual method: the item taken aside, the upgrade panel added.
    fn open_upgrade(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, l: Listed) -> Res<()> {
        let Some(aside) = workbench::take_aside(cx.runner, l) else { return Ok(()) };
        let tables = self.tables.clone();
        let Some(session) = Session::open(cx.runner, aside.item.clone(), &tables) else {
            workbench::put_back(cx.runner, aside);
            cx.log.push("upgrade: that item has no slots".into());
            return Ok(());
        };
        let name = String::from_utf8_lossy(&menu_data::item_name(&mut w.host, &session.item, cx.player)).into_owned();
        cx.log.push(format!("upgrade: {name} on the bench (category {}, {} slots, worn {})", session.category, upgrade::slot_count(session.category), l.worn()));
        self.aside = Some(aside);
        self.session = Some(session);
        let m = w.manager;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[self.up.panel, 3, 1])?;
        w.reset_scratch();
        self.stage = Stage::Upgrade;
        self.upgrade_opened(w, cx)
    }

    /// : the slot view (`list` false) or the list view. Each control's visibility is one flag
    /// write; what the function leaves alone stays as it was (the description's background and, for a
    /// lightsaber, the description list). The slot buttons' keyboard links are set with the
    /// slot view.
    fn layout(&self, w: &mut MemWorld<ResHost>, list: bool) -> Res<()> {
        let cat = self.session.as_ref().map_or(0, |s| s.category);
        let ls = cat == 1;
        let p = &self.up;
        let v = |w: &mut MemWorld<ResHost>, t: &str, on: bool| gui_menu::set_visible(w, p, t, on);
        if list {
            for t in ["3D_MODEL", "3D_MODEL_LS", "LBL_SLOTNAME", "LBL_PROPERTY", "BTN_ASSEMBLE"] {
                v(w, t, false)?;
            }
            v(w, "BTN_OK", true)?;
            v(w, "LB_ITEMS", true)?;
            v(w, "LB_DESC", true)?;
            v(w, "LBL_DESCBG", !ls)?;
            v(w, "LBL_DESCBG_LS", ls)?;
            for i in 1..=6 {
                v(w, &format!("LBL_UPGRADE3{i}_LS"), false)?;
                v(w, &format!("BTN_UPGRADE3{i}_LS"), false)?;
            }
            for i in 1..=3 {
                v(w, &format!("LBL_UPGRADE3{i}"), false)?;
                v(w, &format!("BTN_UPGRADE3{i}"), false)?;
            }
            return Ok(());
        }
        v(w, "3D_MODEL", !ls)?;
        v(w, "3D_MODEL_LS", ls)?;
        v(w, "LBL_SLOTNAME", true)?;
        v(w, "LBL_PROPERTY", true)?;
        v(w, "BTN_ASSEMBLE", true)?;
        v(w, "BTN_OK", false)?;
        v(w, "LB_ITEMS", false)?;
        v(w, "LBL_DESCBG", !ls)?;
        v(w, "LBL_DESCBG_LS", ls)?;
        if !ls {
            v(w, "LB_DESC", true)?;
        }
        for i in 1..=6 {
            v(w, &format!("LBL_UPGRADE3{i}_LS"), ls)?;
            v(w, &format!("BTN_UPGRADE3{i}_LS"), ls)?;
        }
        let standard = (2..=4).contains(&cat);
        for i in 1..=3 {
            // An armour has two slots: the third one is hidden after the three are shown.
            let on = standard && !(cat == 4 && i == 3);
            v(w, &format!("LBL_UPGRADE3{i}"), on)?;
            v(w, &format!("BTN_UPGRADE3{i}"), on)?;
        }
        for (from, dir, to) in slot_links(cat) {
            if let (Some(a), Some(b)) = (self.up.get(&from), self.up.get(&to)) {
                w.w32(a + tsl_gui::obj::navigable::MOVE + 4 * dir, b)?;
            }
        }
        Ok(())
    }

    fn slot_tags(&self) -> (Vec<String>, Vec<String>) {
        let ls = self.session.as_ref().is_some_and(|s| s.category == 1);
        let n = self.session.as_ref().map_or(0, |s| upgrade::slot_count(s.category));
        let suffix = if ls { "_LS" } else { "" };
        ((1..=n).map(|i| format!("LBL_UPGRADE3{i}{suffix}")).collect(), (1..=n).map(|i| format!("BTN_UPGRADE3{i}{suffix}")).collect())
    }

    /// : each slot's icon (the empty slot's from the table, a filled one the item's)
    /// and the working item's text in LB_DESC.
    fn show_slots(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let Some(s) = self.session.as_ref() else { return Ok(()) };
        let (labels, _) = self.slot_tags();
        let kinds = SLOTS[s.category as usize - 1];
        let icons: Vec<(String, f32)> = (0..labels.len())
            .map(|i| match &s.slots[i] {
                Some(it) => (menu_data::item_icon(cx.runner, it), 1.0),
                None => (kinds[i].icon.to_string(), if s.available[i] { 1.0 } else { 0.25 }),
            })
            .collect();
        let item = s.item.clone();
        for (tag, (icon, alpha)) in labels.iter().zip(&icons) {
            gui_menu::set_fill(w, &self.up, tag, icon)?;
            if let Some(c) = self.up.get(tag) {
                w.wf32(c + tsl_gui::obj::label::BORDER + tsl_gui::obj::border::ALPHA, *alpha)?;
            }
        }
        let text = menu_data::examine(&mut w.host, cx.tables, cx.runner, &item, cx.player);
        self.up_desc.set(w, &text)?;
        self.update_3d(w, cx)?;
        w.reset_scratch();
        Ok(())
    }

    /// CSWGuiUpgrade::Update3DView: the working item's model in its own small scene (gui_scene.rs
    /// `show_item`), in 3D_MODEL_LS for a lightsaber. An armour's model and texture are
    /// GetArmorModelAndTextureResRef's, any other item's the base item's
    /// GetModelResRef for the item's model variation ('m'); the item plays "powered" when its base item's
    /// PoweredItem is set and an armour "neutral".
    fn update_3d(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.shot = None;
        let Some(s) = self.session.as_ref() else { return Ok(()) };
        let item = s.item.clone();
        let (ls, armour) = (s.category == 1, s.category == 4);
        let item_type = workbench::item_type(cx.runner, &item);
        let hooks = crate::gui_scene::item_hooks(item_type, item.base_item);
        let (model, texture) = if armour {
            let body = menu_data::body_variation(cx.runner, item.base_item);
            let host = &mut w.host;
            // The two cells are read before the resource manager is asked about the texture.
            let (model_cell, texture_cell) = {
                let letter = (body.clamp(1, 14) + 0x40) as char;
                let t = cx.tables.get(host, "appearance");
                let get = |column: String| t.and_then(|t| match t.string_entry(ARMOUR_ROW, column.as_bytes()) {
                    (c, true) => Some(c),
                    _ => None,
                });
                (get(format!("Model{letter}")), get(format!("TEX{letter}")))
            };
            let cell = |column: &str| if column.starts_with("Model") { model_cell.clone() } else { texture_cell.clone() };
            let exists = |name: &str| tsl_render::dress::exists(&host.res, name, "tga") || tsl_render::dress::exists(&host.res, name, "tpc");
            let (m, t) = armour_model_and_texture(&cell, body, item.texture_variation, &exists);
            (String::from_utf8_lossy(&m).into_owned(), (!t.is_empty()).then(|| String::from_utf8_lossy(&t).into_owned()))
        } else {
            (item_model_name(&mut w.host.res, item.base_item, item.model_variation), None)
        };
        let model = model.to_ascii_lowercase();
        let exists = !model.is_empty() && tsl_render::dress::exists(&w.host.res, &model, "mdl");
        if !exists {
            cx.log.push(format!("upgrade: no model {model:?} for base item {}", item.base_item));
            return Ok(());
        }
        let shot = crate::gui_scene::ItemShot {
            model,
            texture,
            hooks,
            powered: menu_data::base_int(cx.runner, item.base_item, "PoweredItem") != 0,
            neutral: armour,
        };
        let tag = if ls { "3D_MODEL_LS" } else { "3D_MODEL" };
        self.hooked = if cx.tables.views_off { false } else { crate::gui_scene::show_item(w, &self.up, tag, &shot)?.unwrap_or(false) };
        cx.log.push(format!("upgrade: 3D view of {}{} on {}{}", shot.model, shot.texture.as_ref().map_or(String::new(), |t| format!(" ({t})")), shot.hooks.0, if self.hooked { " (rotating on its hook)" } else { "" }));
        self.shot = Some((tag, shot));
        Ok(())
    }

    pub fn spin(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, dt: f32) -> Res<()> {
        if self.stage != Stage::Upgrade || self.list_view || !crate::gui_scene::item_spins(self.hooked) {
            return Ok(());
        }
        let Some((tag, shot)) = self.shot.as_ref() else { return Ok(()) };
        if let Some(label) = self.up.get(tag) {
            crate::gui_scene::turn_item(w, label, &shot.model, spin_degrees(dt));
        }
        Ok(())
    }

    /// CSWGuiUpgrade::virtual method after the session is made.
    fn upgrade_opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.list_view = false;
        self.message = None;
        self.layout(w, false)?;
        self.show_slots(w, cx)?;
        if let Some(s) = &self.session {
            let name = menu_data::item_name(&mut w.host, &s.item, cx.player);
            gui_menu::set_text(w, &self.up, "LBL_TITLE", &name)?;
        }
        self.slot = 0;
        let (_, buttons) = self.slot_tags();
        if let Some(c) = buttons.first().and_then(|b| self.up.get(b)) {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.up.panel, &[c, 0])?;
        }
        self.show_slot_name(w, cx, 0)?;
        if let Some(s) = &self.session {
            cx.log.push(format!(
                "upgrade: slots {}",
                (0..upgrade::slot_count(s.category))
                    .map(|i| format!("{}:{}", i, s.slots[i].as_ref().map_or("empty".to_string(), |it| String::from_utf8_lossy(&it.object.tag).into_owned())))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
        w.reset_scratch();
        Ok(())
    }

    /// : LBL_SLOTNAME and LBL_PROPERTY for a slot. A fitted upgrade gives its name (tokens
    /// substituted) and its property text; an empty lightsaber slot its name (GUI string of the
    /// slot's table row) and no property text; an empty slot of the other categories its name and
    /// text of the working item for the upgrade-type byte the slot's row was last given (-1, 0xff
    /// until something was fitted).
    fn show_slot_name(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, slot: usize) -> Res<()> {
        let Some(s) = self.session.as_ref() else { return Ok(()) };
        let kind = SLOTS[s.category as usize - 1][slot];
        match &s.slots[slot] {
            None => {
                let text = if s.category == 1 { Vec::new() } else { menu_data::upgrade_text(&mut w.host, cx.tables, &s.item, s.rows[slot] as u8) };
                gui_menu::set_text(w, &self.up, "LBL_PROPERTY", &text)?;
                gui_menu::set_strref(w, &self.up, "LBL_SLOTNAME", kind.name)?;
            }
            Some(it) => {
                let name = menu_data::item_name(&mut w.host, it, cx.player);
                let text = menu_data::slot_text(&mut w.host, cx.tables, it);
                gui_menu::set_text(w, &self.up, "LBL_SLOTNAME", &name)?;
                gui_menu::set_text(w, &self.up, "LBL_PROPERTY", &text)?;
            }
        }
        Ok(())
    }

    fn slot_of(&self, c: u32) -> Option<usize> {
        let tag = self.up.tag(c)?;
        let (_, buttons) = self.slot_tags();
        buttons.iter().position(|b| b.eq_ignore_ascii_case(tag))
    }

    /// : the candidates of a slot in the list view.
    fn show_candidates(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, slot: usize) -> Res<()> {
        let Some(s) = self.session.as_ref() else { return Ok(()) };
        let cands = s.candidates(cx.runner, slot, &self.tables);
        let mut entries = Vec::new();
        for c in &cands {
            // : an entry for the item (or none), the row, the 4th argument the refused flag.
            let e = if c.item == INVALID {
                UpgradeRow::none(c.row, c.disabled)
            } else {
                let found = workbench::find_listed(cx.runner, c.item).or_else(|| s.slots.iter().flatten().find(|i| i.object.id.0 == c.item).cloned());
                match found {
                    Some(it) => UpgradeRow { id: c.item, name: menu_data::item_name(&mut w.host, &it, cx.player), icon: menu_data::item_icon(cx.runner, &it), stack: it.stack_size, equipped: false, disabled: c.disabled, row: c.row },
                    None => continue,
                }
            };
            entries.push(e);
        }
        self.up_list.set(w, &entries)?;
        self.up_locked = None;
        gui_menu::select(w, self.up_list.list, 0)?;
        self.sync_locked_highlight(w, &self.up_list, (!entries.is_empty()).then_some(0))?;
        self.slot = slot;
        self.cands = cands;
        self.list_view = true;
        self.layout(w, true)?;
        if self.up_list.list != 0 {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.up.panel, &[self.up_list.list, 0])?;
        }
        self.describe_candidate(w, cx, 0)?;
        let names = entries.iter().map(|e| if e.id == gui_menu::NO_ITEM { "none".to_string() } else { String::from_utf8_lossy(&e.name).into_owned() }).collect::<Vec<_>>().join(" | ");
        cx.log.push(format!("upgrade: slot {slot} offers {} entries: {names}", entries.len()));
        w.reset_scratch();
        Ok(())
    }

    /// : back to the slots.
    fn show_slot_view(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.list_view = false;
        self.layout(w, false)?;
        self.show_slots(w, cx)?;
        let slot = self.slot;
        let (_, buttons) = self.slot_tags();
        if let Some(c) = buttons.get(slot).and_then(|b| self.up.get(b)) {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.up.panel, &[c, 0])?;
            w.reset_scratch();
        }
        self.show_slot_name(w, cx, slot)
    }

    /// on an entry of the list.
    fn choose(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, index: usize) -> Res<()> {
        let Some(cand) = self.cands.get(index).cloned() else { return Ok(()) };
        if cand.disabled {
            // : CSWGuiMessageBox with SetAllowCancel(0), the text 0x1c7e9 and no callback.
            let text = menu_data::gui_string(&w.host, 0x1c7e9);
            cx.log.push(format!("upgrade: message: {}", String::from_utf8_lossy(&text)));
            self.message = Some(Message { text, cancel: false, token: 0 });
            self.blue_box = true;
            return Ok(());
        }
        let slot = self.slot;
        let tables = self.tables.clone();
        let Some(mut session) = self.session.take() else { return Ok(()) };
        let done = session.choose(cx.runner, slot, &cand, &tables);
        let props = session.item.properties[1].len();
        cx.log.push(format!("upgrade: slot {slot} <- {:#x} (row {}): {}; the item has {props} extra properties", cand.item, cand.row, if done { "done" } else { "no change" }));
        self.session = Some(session);
        if done {
            // The slot's availability follows what it holds.
            if let Some(s) = self.session.as_mut() {
                s.available[slot] = s.slots[slot].is_some() || s.available[slot];
            }
        }
        self.show_slot_view(w, cx)
    }

    /// and the pops: the item goes back; the upgrade panel and the selection's refresh.
    fn finish(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, item: tsl_world::Item, committed: bool) -> Res<Act> {
        if let Some(mut aside) = self.aside.take() {
            aside.item = item;
            workbench::put_back(cx.runner, aside);
        }
        self.session = None;
        let m = w.manager;
        w.tcall(gui_menu::F_REMOVE_PANEL, m, &[self.up.panel])?;
        w.reset_scratch();
        self.stage = Stage::Selection;
        cx.log.push(format!("upgrade: {}", if committed { "assembled and put back" } else { "left as it was" }));
        if self.forced {
            self.forced = false;
            return Ok(Act::Close);
        }
        self.fill_selection(w, cx)?;
        Ok(Act::Done)
    }

    fn assemble(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<Act> {
        let Some(s) = self.session.take() else { return Ok(Act::Done) };
        // Vanilla KOTOR II `guisounds.2da` row 16 (`gui_upgrade`: ticking/beeping workbench assemble SFX)!
        play(w, 16);
        let item = s.commit();
        self.finish(w, cx, item, true)
    }

    fn back(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<Act> {
        if self.list_view {
            self.show_slot_view(w, cx)?;
            return Ok(Act::Done);
        }
        let Some(s) = self.session.take() else { return Ok(Act::Done) };
        let item = s.cancel(cx.runner);
        self.finish(w, cx, item, false)
    }

    fn set_tab(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, tab: u8) -> Res<()> {
        self.tab = tab;
        self.set_tab_colours(w)?;
        self.fill_selection(w, cx)
    }

    fn selection_input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            0x28 | 0x2e | gui_menu::EV_ESCAPE => {
                if self.open.as_ref().is_none_or(|o| !o.no_upgrade) {
                    play(w, 0);
                }
                Ok(Act::Close)
            }
            gui_menu::EV_ACCEPT => {
                let chosen = self
                    .sel_locked
                    .filter(|&i| i < self.sel_rows.len())
                    .or_else(|| gui_menu::selected(w, self.sel_list.list).ok().flatten().map(|(i, _)| i))
                    .or_else(|| (!self.sel_rows.is_empty()).then_some(0));
                if let Some(l) = chosen.and_then(|i| self.sel_rows.get(i).copied()) {
                    self.last_sel_click = None;
                    self.open_upgrade(w, cx, l)?;
                }
                Ok(Act::Done)
            }
            0x29 => {
                if self.open.as_ref().is_none_or(|o| !o.no_creation) {
                    play(w, 0);
                    self.create_wanted = true;
                }
                Ok(Act::Done)
            }
            0x2f | 0x30 | gui_menu::EV_LEFT | gui_menu::EV_RIGHT => {
                let right = event == 0x30 || event == gui_menu::EV_RIGHT;
                let t = ((self.tab as u32 + 4 + u32::from(right) * 2) % 5) as u8;
                self.set_tab(w, cx, t)?;
                Ok(Act::Done)
            }
            gui_menu::EV_UP | gui_menu::EV_DOWN => {
                w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.sel.panel, &[event, 1])?;
                w.reset_scratch();
                if let Some((i, _)) = gui_menu::selected(w, self.sel_list.list)? {
                    self.sel_locked = Some(i);
                    self.sync_locked_highlight(w, &self.sel_list, Some(i))?;
                    self.describe_selection(w, cx, i)?;
                }
                Ok(Act::Done)
            }
            gui_menu::EV_WHEEL_UP | gui_menu::EV_WHEEL_DOWN => {
                let hover = w.r32(w.manager + tsl_gui::obj::manager::HOVER).unwrap_or(0);
                let target = if hover == self.sel_desc.list || hover == self.sel_desc.label {
                    self.sel_desc.list
                } else {
                    self.sel_list.list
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

    fn upgrade_input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            0x28 | 0x2e | gui_menu::EV_ESCAPE => {
                play(w, 0);
                self.back(w, cx)
            }
            0x29 => self.assemble(w, cx),
            gui_menu::EV_ACCEPT => {
                if self.list_view {
                    let chosen = self
                        .up_locked
                        .filter(|&i| i < self.cands.len())
                        .or_else(|| gui_menu::selected(w, self.up_list.list).ok().flatten().map(|(i, _)| i))
                        .or_else(|| (!self.cands.is_empty()).then_some(0));
                    if let Some(i) = chosen {
                        self.last_up_click = None;
                        self.choose(w, cx, i)?;
                    }
                } else {
                    let slot = self.slot;
                    play(w, 0);
                    self.last_up_click = None;
                    self.show_candidates(w, cx, slot)?;
                }
                Ok(Act::Done)
            }
            0x2f | 0x30 | 0x3f | 0x40 | 0x3d | 0x3e | gui_menu::EV_LEFT | gui_menu::EV_RIGHT | gui_menu::EV_UP | gui_menu::EV_DOWN if !self.list_view => {
                let (_, buttons) = self.slot_tags();
                let n = buttons.len();
                if n > 0 {
                    let cat = self.session.as_ref().map_or(0, |s| s.category);
                    let cur = self.slot.min(n - 1);
                    let next = next_upgrade_slot(cat, cur, event).min(n - 1);
                    if next != cur {
                        self.slot = next;
                        if let Some(c) = buttons.get(next).and_then(|b| self.up.get(b)) {
                            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.up.panel, &[c, 0])?;
                            w.reset_scratch();
                        }
                        play(w, 1);
                        self.show_slot_name(w, cx, next)?;
                    }
                }
                Ok(Act::Done)
            }
            0x39 | 0x3a => {
                w.vcall(self.up_desc.list, 0x3c, &[if event == 0x39 { gui_menu::EV_UP } else { gui_menu::EV_DOWN }, 1]).ok();
                w.reset_scratch();
                Ok(Act::Done)
            }
            gui_menu::EV_UP | gui_menu::EV_DOWN if self.list_view => {
                w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.up.panel, &[event, 1])?;
                w.reset_scratch();
                if let Some((i, _)) = gui_menu::selected(w, self.up_list.list)? {
                    self.up_locked = Some(i);
                    self.sync_locked_highlight(w, &self.up_list, Some(i))?;
                    self.describe_candidate(w, cx, i)?;
                }
                Ok(Act::Done)
            }
            gui_menu::EV_WHEEL_UP | gui_menu::EV_WHEEL_DOWN => {
                let hover = w.r32(w.manager + tsl_gui::obj::manager::HOVER).unwrap_or(0);
                let target = if !self.list_view || hover == self.up_desc.list || hover == self.up_desc.label {
                    self.up_desc.list
                } else {
                    self.up_list.list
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
}

impl Screen for Bench {
    fn panel(&self) -> &Panel {
        self.current()
    }

    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.selection_opened(w, cx)
    }

    fn take_message(&mut self) -> Option<Message> {
        self.message.take()
    }

    fn message_colours(&mut self) -> Option<([f32; 3], [f32; 3])> {
        std::mem::take(&mut self.blue_box).then_some((tsl_render::gui_colours::DARK_BLUE, tsl_render::gui_colours::HIGHLIGHT))
    }

    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match self.stage {
            Stage::Selection => self.selection_input(w, cx, event),
            Stage::Upgrade => self.upgrade_input(w, cx, event),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        match self.stage {
            Stage::Selection => {
                let tag = self.sel.tag(c).unwrap_or("").to_string();
                if let Some(i) = TABS.iter().position(|t| *t == tag) {
                    self.last_sel_click = None;
                    self.set_tab(w, cx, i as u8)?;
                    return Ok(Act::Done);
                }
                match tag.as_str() {
                    "BTN_BACK" => {
                        play(w, 0);
                        Ok(Act::Close)
                    }
                    "BTN_CREATEITEMS" => {
                        play(w, 0);
                        self.create_wanted = true;
                        Ok(Act::Done)
                    }
                    "BTN_UPGRADEITEMS" => {
                        let chosen = self.active_sel_index(w);
                        if let Some(l) = chosen.and_then(|i| self.sel_rows.get(i).copied()) {
                            self.last_sel_click = None;
                            self.open_upgrade(w, cx, l)?;
                        }
                        Ok(Act::Done)
                    }
                    "LB_UPGRADELIST" => Ok(Act::Done),
                    _ => {
                        if let Some(i) = self.sel_list.index_of(c) {
                            let now = std::time::Instant::now();
                            let double_click = self
                                .last_sel_click
                                .is_some_and(|(prev, at)| prev == i && now.duration_since(at) <= std::time::Duration::from_millis(450));
                            self.sel_locked = Some(i);
                            gui_menu::select(w, self.sel_list.list, i as i32)?;
                            self.sync_locked_highlight(w, &self.sel_list, Some(i))?;
                            self.describe_selection(w, cx, i)?;
                            if double_click {
                                self.last_sel_click = None;
                                if let Some(l) = self.sel_rows.get(i).copied() {
                                    self.open_upgrade(w, cx, l)?;
                                }
                            } else {
                                self.last_sel_click = Some((i, now));
                                play(w, 0);
                            }
                        }
                        Ok(Act::Done)
                    }
                }
            }
            Stage::Upgrade => {
                let tag = self.up.tag(c).unwrap_or("").to_string();
                match tag.as_str() {
                    "BTN_ASSEMBLE" => self.assemble(w, cx),
                    "BTN_BACK" => {
                        play(w, 0);
                        self.last_up_click = None;
                        self.back(w, cx)
                    }
                    "BTN_OK" => {
                        let chosen = self.active_up_index(w);
                        if let Some(i) = chosen {
                            self.last_up_click = None;
                            self.choose(w, cx, i)?;
                        }
                        Ok(Act::Done)
                    }
                    "LB_ITEMS" => Ok(Act::Done),
                    _ => {
                        if let Some(slot) = self.slot_of(c) {
                            play(w, 0);
                            self.last_up_click = None;
                            self.show_candidates(w, cx, slot)?;
                        } else if let Some(i) = self.up_list.index_of(c) {
                            let now = std::time::Instant::now();
                            let double_click = self
                                .last_up_click
                                .is_some_and(|(prev, at)| prev == i && now.duration_since(at) <= std::time::Duration::from_millis(450));
                            self.up_locked = Some(i);
                            gui_menu::select(w, self.up_list.list, i as i32)?;
                            self.sync_locked_highlight(w, &self.up_list, Some(i))?;
                            self.describe_candidate(w, cx, i)?;
                            if double_click {
                                self.last_up_click = None;
                                self.choose(w, cx, i)?;
                            } else {
                                self.last_up_click = Some((i, now));
                                play(w, 0);
                            }
                        }
                        Ok(Act::Done)
                    }
                }
            }
        }
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        match self.stage {
            Stage::Selection => {
                // Click-to-select only: passive hover never switches the selected item or description.
                let keep = self.active_sel_index(w);
                self.sync_locked_highlight(w, &self.sel_list, keep)?;
            }
            Stage::Upgrade => {
                if self.list_view {
                    // Click-to-select only: passive hover never switches the selected mod candidate or description.
                    let keep = self.active_up_index(w);
                    self.sync_locked_highlight(w, &self.up_list, keep)?;
                } else if let Some(slot) = self.slot_of(c) {
                    self.slot = slot;
                    self.show_slot_name(w, cx, slot)?;
                }
            }
        }
        Ok(())
    }

    fn left(&mut self, w: &mut MemWorld<ResHost>, _cx: &mut Ctx, _c: u32) -> Res<()> {
        match self.stage {
            Stage::Selection => {
                if let Some(i) = self.active_sel_index(w) {
                    gui_menu::select(w, self.sel_list.list, i as i32)?;
                    self.sync_locked_highlight(w, &self.sel_list, Some(i))?;
                }
            }
            Stage::Upgrade => {
                if self.list_view
                    && let Some(i) = self.active_up_index(w)
                {
                    gui_menu::select(w, self.up_list.list, i as i32)?;
                    self.sync_locked_highlight(w, &self.up_list, Some(i))?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_wraps_through_five_buttons() {
        // : (tab + (key!= 0x2f) * 2 + 4) % 5.
        let step = |tab: u32, right: bool| (tab + 4 + u32::from(right) * 2) % 5;
        assert_eq!((0..5).map(|t| step(t, true)).collect::<Vec<_>>(), [1, 2, 3, 4, 0]);
        assert_eq!((0..5).map(|t| step(t, false)).collect::<Vec<_>>(), [4, 0, 1, 2, 3]);
    }

    #[test]
    fn the_upgrade_panel_loads_in_the_constructors_order() {
        let l = up_loads();
        assert_eq!(l.len(), 13 + 6 + 12);
        assert_eq!(l[2], "LB_ITEMS");
        assert_eq!(l[13], "LBL_UPGRADE31");
        assert_eq!(l[14], "BTN_UPGRADE31");
        assert_eq!(l.last().unwrap(), "BTN_UPGRADE36_LS");
    }

    fn cells(model: Option<&'static str>, tex: Option<&'static str>) -> impl Fn(&str) -> Option<Vec<u8>> {
        move |c: &str| if c.starts_with("Model") { model.map(|m| m.as_bytes().to_vec()) } else { tex.map(|t| t.as_bytes().to_vec()) }
    }

    #[test]
    fn the_armour_model_and_texture_follow_0x8cd060() {
        // Model<L> and TEX<L> by the body letter ('A' + clamp(BodyVar, 1, 14) - 1), the texture variation "%02d".
        let asked = std::cell::RefCell::new(Vec::new());
        let cell = |c: &str| {
            asked.borrow_mut().push(c.to_string());
            Some(if c.starts_with("Model") { b"PMBAM".to_vec() } else { b"PMBAMA".to_vec() })
        };
        let (m, t) = armour_model_and_texture(&cell, 3, 7, &|n| n == "PMBAMA07");
        assert_eq!((m.as_slice(), t.as_slice()), (&b"PMBAM"[..], &b"PMBAMA07"[..]));
        assert_eq!(*asked.borrow(), ["ModelC", "TEXC"]);
        // 0 is 1 for both, a body variation past 14 is 14.
        asked.borrow_mut().clear();
        let (_, t) = armour_model_and_texture(&cell, 0, 0, &|n| n == "PMBAMA01");
        assert_eq!(t, b"PMBAMA01");
        armour_model_and_texture(&cell, 200, 1, &|_| true);
        assert_eq!(*asked.borrow(), ["ModelA", "TEXA", "ModelN", "TEXN"]);
    }

    #[test]
    fn a_texture_that_is_not_there_becomes_the_model_and_01() {
        // The first "%s%02d" overwrites the texture string, so the second one is formatted from the model.
        let (m, t) = armour_model_and_texture(&cells(Some("PMBAM"), Some("PMBAMA")), 1, 5, &|_| false);
        assert_eq!((m, t), (b"PMBAM".to_vec(), b"PMBAM01".to_vec()));
        // The name asked about is cut to 16 characters as a CResRef is.
        let asked = std::cell::RefCell::new(String::new());
        armour_model_and_texture(&cells(Some("M"), Some("ABCDEFGHIJKLMNOP")), 1, 12, &|n| {
            *asked.borrow_mut() = n.to_string();
            true
        });
        assert_eq!(*asked.borrow(), "ABCDEFGHIJKLMNOP");
    }

    #[test]
    fn missing_cells_leave_the_names_empty() {
        let (m, t) = armour_model_and_texture(&cells(None, None), 1, 1, &|_| true);
        assert!(m.is_empty() && t.is_empty());
        let (m, t) = armour_model_and_texture(&cells(Some("X"), None), 1, 1, &|_| true);
        assert_eq!((m, t.len()), (b"X".to_vec(), 0));
        // A model cell that is missing still lets the texture fall back, to "01".
        let (m, t) = armour_model_and_texture(&cells(None, Some("T")), 1, 1, &|_| false);
        assert_eq!((m.len(), t), (0, b"01".to_vec()));
    }

    #[test]
    fn the_item_hooks_follow_update3dview() {
        use crate::gui_scene::item_hooks;
        let h = |t, b| item_hooks(t, b);
        assert_eq!(h(39, 12), ("camerahook39".to_string(), "rotatehook39".to_string()));
        // Types 0 of base item 1 and 4 of base item 0x14 take an "a" after the digits.
        assert_eq!(h(0, 1).0, "camerahook0a");
        assert_eq!(h(0, 2).0, "camerahook0");
        assert_eq!(h(4, 0x14), ("camerahook4a".to_string(), "rotatehook4a".to_string()));
        assert_eq!(h(4, 0x15).1, "rotatehook4");
        // 0x24-0x26 are all "31".
        for t in 0x24..=0x26 {
            assert_eq!(h(t, 5), ("camerahook31".to_string(), "rotatehook31".to_string()));
        }
        assert_eq!(h(0x27, 5).0, "camerahook39");
    }

    #[test]
    fn the_item_select_panel_loads_in_the_constructors_order() {
        assert_eq!(ITEM_SELECT_LOADS, ["LBL_TITLE", "LB_ITEMS", "LB_DESCRIPTION", "BTN_UPGRADEITEM", "BTN_BACK"]);
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("the GUI's world");
        let p = Bench::build_item_select(&mut w).expect("upgradeitems_p");
        for t in ITEM_SELECT_LOADS {
            assert!(p.get(t).is_some(), "{t}");
        }
        // The buttons lost the highlight bit; the item list is active.
        let flags = |w: &mut MemWorld<ResHost>, t: &str| w.r32(p.get(t).unwrap() + tsl_gui::obj::control::FLAGS).unwrap();
        assert_eq!(flags(&mut w, "BTN_BACK") & tsl_gui::obj::control::HIGHLIGHTS, 0);
        assert_eq!(flags(&mut w, "BTN_UPGRADEITEM") & tsl_gui::obj::control::HIGHLIGHTS, 0);
        assert_eq!(w.r32(p.panel + tsl_gui::obj::panel::ACTIVE).unwrap(), p.get("LB_ITEMS").unwrap());
    }


    #[test]
    fn the_model_turns_seventy_degrees_a_second() {
        // virtual method: YawPitchRoll(-dt * 70, 0, 0).
        assert_eq!(spin_degrees(0.5), -35.0);
        assert_eq!(spin_degrees(0.0), 0.0);
    }

    /// : BTN_CREATEITEMS plays GUI sound 0 and adds the creation bench (AddPanel(3, 1)); no sound 4 (the
    /// benches' openers call, the sound engine's pause stack, not PlayGuiSound(4)).
    #[test]
    fn create_items_plays_sound_0_and_adds_the_bench() {
        let Some(game) = tsl_render::steam_install() else { return };
        let save = std::path::Path::new("__REDEMPTION_TEST_SAVES__/301NAR-party");
        if !save.is_dir() {
            return;
        }
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("the GUI's world");
        w.load_gui_sounds(&[true; 12]).expect("sounds");
        let mut runner = menu_data::runner_for_save(&game, save).expect("the save's simulation");
        let player = menu_data::player_of(&mut runner);
        let mut trade = crate::gui_trade::Trade::new(&mut w).expect("the host");
        let open = UpgradeOpen { item: INVALID, character: INVALID, no_creation: false, no_upgrade: false, background: String::new() };
        trade.open_bench(&mut w, &mut runner, &player, open).expect("opened");
        assert!(!w.take_gui_sounds().contains(&4), "no GUI sound 4 for the bench");
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_CREATEITEMS").unwrap());
        assert_eq!(w.take_gui_sounds(), vec![0]);
        assert_eq!(trade.current, Some(crate::gui_trade::Which::Create));
        let _ = trade.take_log();
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_Cancel").unwrap());
        assert_eq!(trade.current, Some(crate::gui_trade::Which::Bench));
        trade.frame(&mut w, &mut runner, &player).expect("frame");
        let log = trade.take_log().join("
");
        assert!(log.contains("workbench: the selection's list again"), "{log}");
    }

    #[test]
    fn the_slot_links_are_the_calls_in_order() {
        let key = |c| slot_links(c).into_iter().map(|(a, d, b)| format!("{a}.{d}={b}")).collect::<Vec<_>>();
        assert_eq!(key(1).len(), 18);
        assert_eq!(key(1)[0], "BTN_UPGRADE31_LS.3=BTN_UPGRADE34_LS");
        assert_eq!(key(1)[13], "BTN_UPGRADE36_LS.0=BTN_UPGRADE35_LS");
        // The ring of the standard buttons follows for a lightsaber too.
        assert_eq!(key(1)[14..], key(2)[..]);
        assert_eq!(key(1).len() + key(4).len(), 20, "is called 20 times in the function");
        assert_eq!(key(4), ["BTN_UPGRADE31.3=BTN_UPGRADE32", "BTN_UPGRADE32.1=BTN_UPGRADE31"]);
        assert_eq!(key(2), ["BTN_UPGRADE32.1=BTN_UPGRADE33", "BTN_UPGRADE31.3=BTN_UPGRADE33", "BTN_UPGRADE33.3=BTN_UPGRADE32", "BTN_UPGRADE33.1=BTN_UPGRADE31"]);
        assert_eq!(key(3), key(2));
    }

    /// The upgrade screen over 301NAR-party (skipped without the install and the save): the slot view's controls
    /// and links, the list view's (it leaves the description's background alone), the slots' name
    /// and property text and the blue entries.
    #[test]
    fn the_slot_view_and_the_list_view_follow_rules() {
        let Some(game) = tsl_render::steam_install() else { return };
        let save = std::path::Path::new("__REDEMPTION_TEST_SAVES__/301NAR-party");
        if !save.is_dir() {
            return;
        }
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("the GUI's world");
        let mut runner = menu_data::runner_for_save(&game, save).expect("the save's simulation");
        let player = menu_data::player_of(&mut runner);
        let mut trade = crate::gui_trade::Trade::new(&mut w).expect("the host");
        let open = UpgradeOpen { item: INVALID, character: INVALID, no_creation: false, no_upgrade: false, background: String::new() };
        trade.open_bench(&mut w, &mut runner, &player, open).expect("opened");
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_LIGHTSABER").unwrap());
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_UPGRADEITEMS").unwrap());
        let visible = |w: &mut MemWorld<ResHost>, b: &Bench, tag: &str| w.r32(b.up.get(tag).unwrap() + tsl_gui::obj::control::FLAGS).unwrap() & tsl_gui::obj::control::VISIBLE != 0;
        {
            let b = trade.bench();
            // A lightsaber's slot view: the 3D view and the background of its own, six slots, the links.
            assert!(visible(&mut w, b, "3D_MODEL_LS") && !visible(&mut w, b, "3D_MODEL"));
            assert!(visible(&mut w, b, "BTN_UPGRADE36_LS") && !visible(&mut w, b, "BTN_UPGRADE31"));
            assert!(!visible(&mut w, b, "LB_ITEMS") && !visible(&mut w, b, "BTN_OK"));
            let (a, c) = (b.up.get("BTN_UPGRADE31_LS").unwrap(), b.up.get("BTN_UPGRADE34_LS").unwrap());
            assert_eq!(w.r32(a + tsl_gui::obj::navigable::RIGHT).unwrap(), c);
            assert_eq!(w.r32(c + tsl_gui::obj::navigable::LEFT).unwrap(), a);
            // A fitted slot's property text is shown with its name.
            let property = gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, b.up.get("LBL_PROPERTY").unwrap());
            assert!(!property.is_empty(), "the crystal's properties");
        }
        // The list view keeps the background it had and shows the list and OK.
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_UPGRADE31_LS").unwrap());
        {
            let b = trade.bench();
            assert!(visible(&mut w, b, "LB_ITEMS") && visible(&mut w, b, "BTN_OK"));
            assert!(!visible(&mut w, b, "BTN_UPGRADE31_LS") && !visible(&mut w, b, "BTN_ASSEMBLE"));
            // The entries are CSWUpgradeItemEntry's: blue, with the item and the refused flag kept.
            let first = b.up_list.entries[0];
            assert_eq!(w.r32(first + gui_upgrade_entry::ITEM).unwrap(), gui_menu::NO_ITEM);
            let colour = |w: &mut MemWorld<ResHost>, e: u32| (0..3).map(|i| w.rf32(e + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR + 4 * i).unwrap()).collect::<Vec<f32>>();
            let normal = b.up_list.shown.iter().position(|r| !r.disabled).unwrap();
            assert_eq!(colour(&mut w, b.up_list.entries[normal]), gui_upgrade_entry::BLUE_DARK.to_vec());
            if let Some(refused) = b.up_list.shown.iter().position(|r| r.disabled) {
                let e = b.up_list.entries[refused];
                assert_eq!(colour(&mut w, e), gui_upgrade_entry::GREY.to_vec());
                assert_eq!(w.r32(e + gui_upgrade_entry::FLAGS).unwrap() & 2, 2);
            }
        }
        // Back to the slots and out (the item is put back).
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_BACK").unwrap());
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_BACK").unwrap());
        assert!(!trade.has_modal());
    }

    /// An armour's slot view and its refused entry's box: the armour's view is a body, and choosing an entry the
    /// item's level refuses puts up the message box 0x1c7e9 (no Cancel) which OK takes down.
    #[test]
    fn an_armour_shows_its_body_and_a_refused_entry_puts_up_the_message_box() {
        let Some(game) = tsl_render::steam_install() else { return };
        let save = std::path::Path::new("__REDEMPTION_TEST_SAVES__/301NAR-party");
        if !save.is_dir() {
            return;
        }
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("the GUI's world");
        let mut runner = menu_data::runner_for_save(&game, save).expect("the save's simulation");
        let player = menu_data::player_of(&mut runner);
        let mut trade = crate::gui_trade::Trade::new(&mut w).expect("the host");
        let open = UpgradeOpen { item: INVALID, character: INVALID, no_creation: false, no_upgrade: false, background: String::new() };
        trade.open_bench(&mut w, &mut runner, &player, open).expect("opened");
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_ARMOR").unwrap());
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_UPGRADEITEMS").unwrap());
        let log = trade.take_log().join("\n");
        assert!(log.contains("category 4, 2 slots"), "{log}");
        assert!(log.contains("upgrade: 3D view of "), "{log}");
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_UPGRADE31").unwrap());
        let Some(refused) = trade.bench().up_list.shown.iter().position(|r| r.disabled) else { return };
        let list = trade.bench().up_list.list;
        gui_menu::select(&mut w, list, refused as i32).unwrap();
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_OK").unwrap());
        let log = trade.take_log().join("\n");
        assert!(log.contains("upgrade: message:"), "{log}");
        assert!(trade.has_modal());
        // : the box's border and OK's border the dark blue, OK's text the
        // highlight.
        assert!(log.contains("message box: recoloured"), "{log}");
        let ok = trade.controls().iter().find(|c| c.0 == "BTN_OK").map(|c| c.2).expect("the box's OK");
        let colour = |w: &mut MemWorld<ResHost>, at: u32| [0, 4, 8].map(|k| w.rf32(at + k).unwrap());
        assert_eq!(colour(&mut w, ok + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR), tsl_render::gui_colours::DARK_BLUE);
        assert_eq!(colour(&mut w, gui_menu::text_params(tsl_gui::snapshot::Class::Button, ok) + 0x2c), tsl_render::gui_colours::HIGHLIGHT);
        // The message's own text (the label LB_MESSAGE holds) SetColor'd to the highlight.
        let panel = w.r32(ok + tsl_gui::obj::control::PARENT).unwrap();
        let (controls, count) = (w.r32(panel + tsl_gui::obj::panel::CONTROLS).unwrap(), w.ri32(panel + tsl_gui::obj::panel::CONTROL_COUNT).unwrap());
        let all: Vec<u32> = (0..count as u32).map(|i| w.r32(controls + 4 * i).unwrap()).collect();
        let lb = all.into_iter().find(|&c| c != 0 && tsl_gui::snapshot::Class::of(&mut w, c).unwrap() == tsl_gui::snapshot::Class::ListBox).expect("LB_MESSAGE");
        let items = w.r32(lb + tsl_gui::obj::listbox::ITEMS).unwrap();
        let label = w.r32(items).unwrap();
        assert_eq!(colour(&mut w, gui_menu::text_params(tsl_gui::snapshot::Class::Label, label) + 0x1c), tsl_render::gui_colours::HIGHLIGHT);
        let controls = trade.controls();
        assert!(controls.iter().any(|c| c.0 == "BTN_OK") && !controls.iter().any(|c| c.0 == "BTN_CANCEL"));
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_OK").unwrap());
        assert!(!trade.has_modal());
    }

    /// The screens over the 301NAR-party save (skipped without the install and the save): the list
    /// by tab, the upgrade panel on an item and the way back leave the party's items where they were.
    #[test]
    fn the_bench_opens_lists_and_cancels_without_changing_the_party() {
        let Some(game) = tsl_render::steam_install() else { return };
        let save = std::path::Path::new("__REDEMPTION_TEST_SAVES__/301NAR-party");
        if !save.is_dir() {
            return;
        }
        let mut w = crate::gui::Gui::world(&game, Some("301nar"), 1280, 720).expect("the GUI's world");
        let mut runner = menu_data::runner_for_save(&game, save).expect("the save's simulation");
        let player = menu_data::player_of(&mut runner);
        let mut trade = crate::gui_trade::Trade::new(&mut w).expect("the host");
        let held = |r: &tsl_sim::script::Runner| (r.server.party.items.len(), r.server.party.creatures.iter().map(|&c| r.creature_of(c).map_or(0, |c| c.data.equipment.len())).sum::<usize>());
        let before = held(&runner);
        let open = UpgradeOpen { item: INVALID, character: INVALID, no_creation: false, no_upgrade: false, background: String::new() };
        trade.open_bench(&mut w, &mut runner, &player, open).expect("opened");
        assert!(trade.is_open());
        let all = workbench::listed(&runner, &menu_data::party(&runner), 0).len();
        assert!(all > 0);
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_LIGHTSABER").unwrap());
        let sabers = workbench::listed(&runner, &menu_data::party(&runner), 1).len();
        assert!(sabers > 0 && sabers < all);
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_UPGRADEITEMS").unwrap());
        let log = trade.take_log().join("
");
        assert!(log.contains("category 1, 6 slots"), "{log}");
        // The item is aside while the panel is up.
        assert_ne!(before, held(&runner));
        assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_BACK").unwrap());
        assert_eq!(before, held(&runner), "{}", trade.take_log().join("
"));
        assert!(trade.is_open(), "back from the upgrade panel returns to the list");
        trade.input(&mut w, &mut runner, &player, gui_menu::EV_ESCAPE).unwrap();
        assert!(!trade.is_open());
    }

    #[test]
    fn controller_can_navigate_workbench_upgrade_slots_and_create_screen() {
        let Some(game) = tsl_render::steam_install() else { return };
        let Ok(mut w) = crate::gui::Gui::world(&game, Some("102per"), 1280, 720) else { return };
        let bic = {
            let res = tsl_render::resources::Resources::new(&game, None, "").expect("res");
            let tables = tsl_world::chargen::Tables::load(|name| res.read(name, "2da").ok().flatten()).expect("tables");
            let mut rand = tsl_world::chargen::Rand(1);
            let mut ch = tsl_world::chargen::Character::class_selection(&tables, &mut rand).remove(0);
            ch.quick(&tables);
            ch.set_name(b"Exile");
            ch.bic(&tables)
        };
        let server = tsl_sim::server::Server::new_game(&game, "102per", &bic, 0).expect("new_game");
        let defs = tsl_sim::script::definitions(&game).expect("defs");
        let mut runner = tsl_sim::script::Runner::new(server, defs);
        let mut lenient = tsl_sim::script::Lenient::new(&runner.scripts.defs);
        tsl_sim::load::run_load(&mut runner, 0, &mut lenient);
        let player = menu_data::player_of(&mut runner);
        // Ensure party has two upgradeable weapons (`upgrade_level >= 1`) so Selection D-Pad navigation + Upgrade both run!
        for (idx, tag, base_item) in [
            (0x9881u32, b"w_blstrpstl_001".as_slice(), 12u32),
            (0x9882u32, b"w_blstrrfl_001".as_slice(), 20u32),
        ] {
            let mut item = tsl_world::Item::new(tsl_world::ObjectId(idx));
            item.object.tag = tag.to_vec();
            item.base_item = base_item;
            item.upgrade_level = 1;
            runner.server.party.items.push(item);
        }

        let mut trade = crate::gui_trade::Trade::new(&mut w).expect("host");
        let open = UpgradeOpen { item: INVALID, character: INVALID, no_creation: false, no_upgrade: false, background: String::new() };
        trade.open_bench(&mut w, &mut runner, &player, open).expect("bench opened");
        assert!(trade.is_open());
        assert!(trade.bench().sel_rows.len() >= 2, "expected at least 2 upgradeable items in Workbench selection");

        // 0. Controller D-Pad Down moves selection through the item list cleanly!
        let sel_before = gui_menu::selected(&mut w, trade.bench().sel_list.list).unwrap().map(|(i, _)| i);
        trade.input(&mut w, &mut runner, &player, gui_menu::EV_DOWN).expect("Down moves item selection");
        let sel_after = gui_menu::selected(&mut w, trade.bench().sel_list.list).unwrap().map(|(i, _)| i);
        assert_ne!(sel_before, sel_after, "Controller D-Pad Down must advance Workbench item list selection!");

        // 1. Controller A (EV_ACCEPT) on Selection opens Upgrade screen cleanly!
        trade.input(&mut w, &mut runner, &player, gui_menu::EV_ACCEPT).expect("A opens upgrade");
        assert_eq!(trade.bench().stage, Stage::Upgrade, "Controller A must open Upgrade screen on selected item!");
        assert!(!trade.bench().list_view);

        // 2. Controller D-Pad Right cycles upgrade slots, A opens mod list, B returns to slots, X assembles!
        let slot0 = trade.bench().slot;
        trade.input(&mut w, &mut runner, &player, 0x30).expect("Right cycles slot");
        let slot1 = trade.bench().slot;
        assert!(trade.bench().slot_tags().1.len() > 1);
        assert_ne!(slot0, slot1, "Controller D-Pad Right must cycle between upgrade slots!");
        trade.input(&mut w, &mut runner, &player, gui_menu::EV_ACCEPT).expect("A opens mod list");
        assert!(trade.bench().list_view, "Controller A on slot must open upgrade candidate list!");
        trade.input(&mut w, &mut runner, &player, gui_menu::EV_DOWN).expect("Down browses mod list");
        trade.input(&mut w, &mut runner, &player, 0x28).expect("B returns to slot view");
        assert!(!trade.bench().list_view);
        trade.input(&mut w, &mut runner, &player, 0x29).expect("X assembles item and returns to Selection");
        assert_eq!(trade.bench().stage, Stage::Selection);

        // 3. Controller X (0x29) on Selection opens Create / Break Down bench!
        trade.input(&mut w, &mut runner, &player, 0x29).expect("X opens create bench");
        assert!(trade.is_open());
        trade.input(&mut w, &mut runner, &player, gui_menu::EV_DOWN).expect("Down browses create recipes");
        trade.input(&mut w, &mut runner, &player, 0x29).expect("X toggles Create <-> Break Down");
        trade.input(&mut w, &mut runner, &player, 0x28).expect("B exits create bench");
    }

    /// Live playtest regression test (Bug #3): Workbench item selection and mod candidate lists
    /// MUST require clicking to select — passive mouse hover over other rows on the way to
    /// `BTN_UPGRADEITEMS` / `BTN_OK` must NEVER steal the selection!
    #[test]
    fn workbench_click_to_select_never_hover_steals_for_item_and_mod_lists() {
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
        trade.tables_views_off_for_test();
        let open = UpgradeOpen { item: INVALID, character: INVALID, no_creation: false, no_upgrade: false, background: String::new() };
        trade.open_bench(&mut w, &mut runner, &player, open).expect("open bench");
        assert!(trade.bench().sel_rows.len() >= 3, "need at least 3 upgradable items to test hover isolation");

        let extent = |w: &mut MemWorld<ResHost>, at: u32| [0, 1, 2, 3].map(|i| w.ri32(at + 4 + 4 * i).expect("extent"));
        let row_center = |w: &mut MemWorld<ResHost>, panel: u32, list: u32, entry: u32| -> (i32, i32) {
            let pe = extent(w, panel);
            let ie = [0, 1, 2, 3].map(|i| w.ri32(list + tsl_gui::obj::listbox::INNER + 4 * i).expect("inner"));
            let ee = extent(w, entry);
            (pe[0] + ie[0] + ee[0] + ee[2] / 2, pe[1] + ie[1] + ee[1] + ee[3] / 2)
        };
        let ctrl_center = |w: &mut MemWorld<ResHost>, panel: u32, ctrl: u32| -> (i32, i32) {
            let pe = extent(w, panel);
            let ce = extent(w, ctrl);
            (pe[0] + ce[0] + ce[2] / 2, pe[1] + ce[1] + ce[3] / 2)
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

        let sel_panel = trade.bench().sel.panel;
        let sel_list = trade.bench().sel_list.list;
        let r0 = row_center(&mut w, sel_panel, sel_list, trade.bench().sel_list.entries[0]);
        let r1 = row_center(&mut w, sel_panel, sel_list, trade.bench().sel_list.entries[1]);
        let r2 = row_center(&mut w, sel_panel, sel_list, trade.bench().sel_list.entries[2]);
        let upgrade_btn = ctrl_center(&mut w, sel_panel, trade.bench().sel.get("BTN_UPGRADEITEMS").unwrap());
        let target_item_id = trade.bench().sel_rows[2].item;

        // 1. Passive hover across rows 2 and 1 WITHOUT clicking must NOT select them (stays on row 0).
        move_to(&mut w, &mut runner, &mut trade, r2);
        move_to(&mut w, &mut runner, &mut trade, r1);
        assert_eq!(gui_menu::selected(&mut w, sel_list).unwrap().map(|(i, _)| i), Some(0), "hover must NOT select row 1 or 2");
        assert_eq!(trade.bench().sel_locked, None);

        // 2. Click row 2 -> locks selection to row 2 and highlights ONLY row 2!
        click_at(&mut w, &mut runner, &mut trade, r2);
        assert_eq!(trade.bench().sel_locked, Some(2), "clicking row 2 must lock selection to row 2");
        assert_eq!(gui_menu::selected(&mut w, sel_list).unwrap().map(|(i, _)| i), Some(2));
        let active_bit = |w: &mut MemWorld<ResHost>, ctrl: u32| w.r32(ctrl + tsl_gui::obj::control::FLAGS).unwrap() & tsl_gui::obj::control::ACTIVE != 0;
        assert!(active_bit(&mut w, trade.bench().sel_list.entries[2]));
        assert!(!active_bit(&mut w, trade.bench().sel_list.entries[0]));
        assert!(!active_bit(&mut w, trade.bench().sel_list.entries[1]));

        // 3. Sweep mouse across rows 1 and 0 on the way to BTN_UPGRADEITEMS -> MUST stay locked on row 2!
        move_to(&mut w, &mut runner, &mut trade, r1);
        move_to(&mut w, &mut runner, &mut trade, r0);
        assert_eq!(trade.bench().sel_locked, Some(2), "hovering rows 1/0 must NOT steal selection from row 2");
        assert_eq!(gui_menu::selected(&mut w, sel_list).unwrap().map(|(i, _)| i), Some(2));
        assert!(active_bit(&mut w, trade.bench().sel_list.entries[2]));
        assert!(!active_bit(&mut w, trade.bench().sel_list.entries[0]));

        // 4. Click BTN_UPGRADEITEMS -> MUST open the Upgrade screen for item #2 specifically!
        click_at(&mut w, &mut runner, &mut trade, upgrade_btn);
        assert_eq!(trade.bench().stage, Stage::Upgrade);
        assert_eq!(
            trade.bench().aside.as_ref().map(|a| a.item.object.id.0),
            Some(target_item_id),
            "BTN_UPGRADEITEMS must open the exact item clicked (row 2), never a hovered row!"
        );

        // 5. Open a slot with >= 2 candidates and verify the mod candidate list (`LB_ITEMS`) ALSO click-locks!
        let (_, slot_buttons) = trade.bench().slot_tags();
        for tag in slot_buttons {
            assert!(trade.click_tag(&mut w, &mut runner, &player, &tag).unwrap());
            if trade.bench().up_list.entries.len() >= 2 {
                let up_panel = trade.bench().up.panel;
                let up_list = trade.bench().up_list.list;
                let m0 = row_center(&mut w, up_panel, up_list, trade.bench().up_list.entries[0]);
                let m1 = row_center(&mut w, up_panel, up_list, trade.bench().up_list.entries[1]);
                // Hover m1 without clicking -> must stay at 0
                move_to(&mut w, &mut runner, &mut trade, m1);
                assert_eq!(gui_menu::selected(&mut w, up_list).unwrap().map(|(i, _)| i), Some(0));
                // Click m1 -> locks to 1; hover back over m0 -> MUST stay locked on 1!
                click_at(&mut w, &mut runner, &mut trade, m1);
                assert_eq!(trade.bench().up_locked, Some(1));
                move_to(&mut w, &mut runner, &mut trade, m0);
                assert_eq!(trade.bench().up_locked, Some(1), "hovering row 0 in mod list must NOT steal row 1");
                assert_eq!(gui_menu::selected(&mut w, up_list).unwrap().map(|(i, _)| i), Some(1));
                break;
            }
            assert!(trade.click_tag(&mut w, &mut runner, &player, "BTN_BACK").unwrap());
        }
    }

    /// Round 5 regression test (#93): Workbench weapon/armor/lightsaber upgrade slot navigation
    /// must match actual `upgrade_p.gui` visual X/Y coordinates so Left ALWAYS goes left and Right
    /// ALWAYS goes right (never inverted `[0 -> 1 -> 2]` where Center->Left went Right!).
    #[test]
    fn workbench_upgrade_slots_left_right_match_visual_coordinates() {
        // 1. Pure coordinate-order checks (run even without retail install):
        // 3-slot weapons (cat 2 ranged, cat 3 melee): visual L->R is [0 (31), 2 (33), 1 (32)]
        for cat in [2u8, 3u8] {
            for right in [gui_menu::EV_RIGHT, 0x30, 0x40] {
                assert_eq!(next_upgrade_slot(cat, 0, right), 2, "cat={cat} Right from Left(0) must go to Center(2)");
                assert_eq!(next_upgrade_slot(cat, 2, right), 1, "cat={cat} Right from Center(2) must go to Right(1)");
                assert_eq!(next_upgrade_slot(cat, 1, right), 1, "cat={cat} Right from Right(1) must stop at Right(1)");
            }
            for left in [gui_menu::EV_LEFT, 0x2f, 0x3f] {
                assert_eq!(next_upgrade_slot(cat, 1, left), 2, "cat={cat} Left from Right(1) must go to Center(2)");
                assert_eq!(next_upgrade_slot(cat, 2, left), 0, "cat={cat} Left from Center(2) must go to Left(0)");
                assert_eq!(next_upgrade_slot(cat, 0, left), 0, "cat={cat} Left from Left(0) must stop at Left(0)");
            }
        }
        // 2-slot armor (cat 4): visual L->R is [0 (31), 1 (32)]
        assert_eq!(next_upgrade_slot(4, 0, gui_menu::EV_RIGHT), 1);
        assert_eq!(next_upgrade_slot(4, 1, gui_menu::EV_RIGHT), 1);
        assert_eq!(next_upgrade_slot(4, 1, gui_menu::EV_LEFT), 0);
        assert_eq!(next_upgrade_slot(4, 0, gui_menu::EV_LEFT), 0);
        // 6-slot lightsaber (cat 1): left col [0,1,2], right col [3,4,5]
        for row in 0..3 {
            assert_eq!(next_upgrade_slot(1, row, gui_menu::EV_RIGHT), row + 3);
            assert_eq!(next_upgrade_slot(1, row + 3, gui_menu::EV_LEFT), row);
        }
        assert_eq!(next_upgrade_slot(1, 0, gui_menu::EV_DOWN), 1);
        assert_eq!(next_upgrade_slot(1, 1, gui_menu::EV_DOWN), 2);
        assert_eq!(next_upgrade_slot(1, 2, gui_menu::EV_UP), 1);
        assert_eq!(next_upgrade_slot(1, 3, gui_menu::EV_DOWN), 4);
        assert_eq!(next_upgrade_slot(1, 5, gui_menu::EV_UP), 4);

        // 2. Verify against REAL retail `upgrade_p.gui` visual X/Y extents!
        let Some(game) = tsl_render::steam_install() else { return };
        let mut w = crate::gui::Gui::world(&game, None, 1280, 720).expect("gui world");
        let bench = Bench::new(&mut w).expect("bench");
        let pos = |w: &mut MemWorld<ResHost>, tag: &str| -> (i32, i32) {
            let c = bench.up.get(tag).unwrap_or_else(|| panic!("missing {tag} in upgrade_p.gui"));
            (w.ri32(c + 4).unwrap(), w.ri32(c + 8).unwrap())
        };

        // 3-slot weapon buttons: BTN_UPGRADE31 (slot 0), BTN_UPGRADE32 (slot 1), BTN_UPGRADE33 (slot 2)
        let std_pos = [pos(&mut w, "BTN_UPGRADE31"), pos(&mut w, "BTN_UPGRADE32"), pos(&mut w, "BTN_UPGRADE33")];
        let mut cur = 0usize;
        for _ in 0..2 {
            let nxt = next_upgrade_slot(3, cur, gui_menu::EV_RIGHT);
            assert!(
                std_pos[nxt].0 > std_pos[cur].0,
                "Right from slot {cur} (X={}) must move strictly right, got slot {nxt} (X={})",
                std_pos[cur].0,
                std_pos[nxt].0
            );
            cur = nxt;
        }
        for _ in 0..2 {
            let nxt = next_upgrade_slot(3, cur, gui_menu::EV_LEFT);
            assert!(
                std_pos[nxt].0 < std_pos[cur].0,
                "Left from slot {cur} (X={}) must move strictly left, got slot {nxt} (X={})",
                std_pos[cur].0,
                std_pos[nxt].0
            );
            cur = nxt;
        }

        // 6-slot lightsaber buttons: BTN_UPGRADE31_LS..BTN_UPGRADE36_LS
        let ls_pos: Vec<(i32, i32)> = (1..=6).map(|i| pos(&mut w, &format!("BTN_UPGRADE3{i}_LS"))).collect();
        for row in 0..3 {
            let r = next_upgrade_slot(1, row, gui_menu::EV_RIGHT);
            assert!(ls_pos[r].0 > ls_pos[row].0 && ls_pos[r].1 == ls_pos[row].1, "LS Right from {row} -> {r}");
            let l = next_upgrade_slot(1, r, gui_menu::EV_LEFT);
            assert_eq!(l, row);
            assert!(ls_pos[l].0 < ls_pos[r].0 && ls_pos[l].1 == ls_pos[r].1, "LS Left from {r} -> {l}");
            if row < 2 {
                let d = next_upgrade_slot(1, row, gui_menu::EV_DOWN);
                assert!(ls_pos[d].1 > ls_pos[row].1 && ls_pos[d].0 == ls_pos[row].0, "LS Down from {row} -> {d}");
                assert_eq!(next_upgrade_slot(1, d, gui_menu::EV_UP), row);
            }
        }
    }
}
