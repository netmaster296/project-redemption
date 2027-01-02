use tsl_gui::mem::MemWorld;
use tsl_gui::obj::{control, label, listbox};
use tsl_gui::world::{Mem, Res};
use tsl_nwscript::commands::actions::{GROUP_NEW, kind};
use tsl_nwscript::commands::INVALID;
use tsl_sim::actions::Param;
use tsl_sim::script::{Quiet, Runner};

use crate::gui::ResHost;
use crate::gui_menu::{self, Act, Ctx, EntryItem, Entries, NO_ITEM, Panel, Screen, TextBox, by_difference, signed};
use crate::menu_data;

/// The slot table at (20 bytes a row): the slot's bit, the controls' suffix
/// ("BTN_" / "LBL_" + it), the empty slot's icon ("i" + "d" for a droid + it), the slot's name
/// and a droid's.
pub const SLOTS: [(u32, &str, &str, u32, u32); 11] = [
    (0x20, "INV_WEAP_L", "weap_l", 0x7a92, 0x7a92),
    (0x10, "INV_WEAP_R", "weap_r", 0x7a93, 0x7a93),
    (0x1, "INV_HEAD", "head", 0x7a8f, 0xa352),
    (0x80, "INV_ARM_L", "forearm_l", 0x7a90, 0xa356),
    (0x100, "INV_ARM_R", "forearm_r", 0x7a91, 0xa356),
    (0x2, "INV_BODY", "armor", 0x7a94, 0xa355),
    (0x8, "INV_HANDS", "hands", 0x7a97, 0xa353),
    (0x200, "INV_IMPLANT", "implant", 0x7a9c, 0xa353),
    (0x400, "INV_BELT", "belt", 0x7a96, 0xa354),
    (0x80000, "INV_WEAP_L2", "weap_l", 0x7a92, 0x7a92),
    (0x40000, "INV_WEAP_R2", "weap_r", 0x7a93, 0x7a93),
];
/// racialtypes.2da: a droid and a human.
const RACE_DROID: u16 = 5;
const RACE_HUMAN: u16 = 6;
/// The labels the slots' view shows and the choosing view hides.
const SLOT_VIEW: [&str; 17] = [
    "LBL_SLOTNAME", "LBL_ATKL", "LBL_ATKR", "LBL_ATKL2", "LBL_ATKR2", "LBL_TOHITL", "LBL_TOHITR", "LBL_TOHITL2", "LBL_TOHITR2", "LBL_TOHIT", "LBL_DAMAGE", "LBL_BACK1", "LBL_ATTACKMOD", "LBL_DAMTEXT", "LBL_DEF",
    "LBL_DEF_TEXT", "LBL_DEF_BACK",
];

/// The constructor's loads after the slots, in order (the ATKL2 group and LBL_DEF_INFO aren't
/// in equip_p.gui).
const LOADS: [&str; 34] = [
    "LBL_ATKL2", "LBL_TOHITL2", "LBL_ATKR2", "LBL_TOHITR2", "LBL_ATKL", "LBL_TOHITL", "LBL_ATKR", "LBL_TOHITR", "LB_DESC", "LBL_ATTACK_INFO", "LBL_DEF_INFO", "LBL_DEF_TEXT", "LBL_TOHIT",
    "LBL_DAMAGE", "LBL_SLOTNAME", "LBL_TITLE", "BTN_EQUIP", "BTN_BACK", "LBL_CANTEQUIP", "LB_ITEMS", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4", "LBL_BAR5", "LBL_BACK1", "LBL_ATTACKMOD",
    "LBL_DAMTEXT", "LBL_DEF", "LBL_DEF_BACK", "BTN_SWAPWEAPONS", "BTN_PREVNPC", "BTN_NEXTNPC", "LBL_TITLE",
];

pub struct Equip {
    pub(crate) p: Panel,
    items: Entries,
    pub(crate) desc: TextBox,
    /// The slot with the focus (its index in SLOTS).
    pub(crate) slot: usize,
    /// Selection mode: LB_ITEMS has the keys and a pick equips.
    pub(crate) selecting: bool,
    party_buttons: bool,
    /// What the update last showed (the member and its equipment), to log a change.
    shown: Option<(u32, Vec<(u32, u32)>)>,
    /// : the item each slot (in SLOTS order) showed in the last update, NO_ITEM for none.
    stored: [u32; 11],
    /// : the slots the member's appearance locks (appearance.2da's EquipSlotsLocked).
    pub(crate) locked: [bool; 11],
    /// The numbers UpdateInventory put in the four weapon label pairs (left, right, left 2, right 2):
    /// the damage range and the attack bonus. The second set's labels are not in equip_p.gui, so
    /// its numbers are kept here and drawn nowhere.
    numbers: [(Vec<u8>, Vec<u8>); 4],
    pending: Option<Pending>,
    last_preview: Option<(u32, u32)>,
    /// : the NPC the member arrows are on (-1: the player character).
    npc: i32,
    /// The item entry the hover is on.
    hot: Option<usize>,
    /// : the seconds BTN_SWAPWEAPONS stays disabled after the swap key (0x29); virtual method counts it down.
    swap_delay: f32,
    /// argument the last view switch asked for (the menu bar's BTN_CHANGE2 / BTN_CHANGE3 shown and
    /// enabled, or hidden and disabled), taken by the menu (`Screen::take_member_buttons`).
    member_buttons: Option<bool>,
    /// Last item row clicked in `LB_ITEMS` for single-click select/inspect vs double-click equip.
    last_row_click: Option<(usize, std::time::Instant)>,
    /// Fingerprint of the member + equipment + effects last rendered by `update_slots`, so
    /// per-frame `Equip::update` skips redundant stat queries and VM calls when nothing changed.
    slots_key: Option<u64>,
    /// Counter of `update_slots` executions (for regression tests verifying dirty-checking).
    #[cfg(test)]
    slot_updates: u32,
}

/// CSWGuiManager::PlayGuiSound's rows the screen plays: a hover in the choosing view and the cancel (0), None put on
/// (0xb), an item put on (10), the member arrows and the next-member key (1).
const SND_HOVER: u32 = 0;
const SND_NONE: u32 = 0xb;
const SND_EQUIP: u32 = 10;
const SND_MEMBER: u32 = 1;
/// tutorial the choosing view asks for (0xb).
const TUTORIAL_CHOOSING: u32 = 0xb;
/// The swap key's delay.
const SWAP_DELAY: f32 = 1.0;

/// CSWGuiManager::PlayGuiSound(row) on the GUI manager.
fn play(w: &mut MemWorld<ResHost>, row: u32) -> Res<()> {
    let m = w.manager;
    w.tcall(0x0041_22a0, m, &[row])?;
    w.reset_scratch();
    Ok(())
}

/// The server's item as the screen remembers it (a new CSWSItem(OBJECT_INVALID) and CopyItem of the
/// server item, tsl-world's `Item::copy_from`: the plot flag and the stolen and new bits are not copied), to find an
/// equal item in the party's repository when the id is gone.
#[derive(Clone, Debug)]
struct Snap {
    copy: tsl_world::Item,
}

#[derive(Clone, Debug)]
struct Pending {
    original: u32,
    copy: Option<Snap>,
    stash: Option<(u32, Option<Snap>)>,
}

/// The four weapon label pairs of equip_p.gui (the second set's are not in the file).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pair {
    Left,
    Right,
    Left2,
    Right2,
}

impl Pair {
    fn tags(self) -> (&'static str, &'static str) {
        match self {
            Pair::Left => ("LBL_ATKL", "LBL_TOHITL"),
            Pair::Right => ("LBL_ATKR", "LBL_TOHITR"),
            Pair::Left2 => ("LBL_ATKL2", "LBL_TOHITL2"),
            Pair::Right2 => ("LBL_ATKR2", "LBL_TOHITR2"),
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// the item entries' event 1 (the entry stops being the active one): an item flagged
/// new loses the flag, and the entry (its flag bit 2) shows the item
/// again.
pub(crate) fn entry_left(w: &mut MemWorld<ResHost>, runner: &mut Runner, items: &mut Entries, index: usize) -> Res<()> {
    let Some(shown) = items.shown.get(index).cloned() else { return Ok(()) };
    if shown.id == NO_ITEM || !shown.new {
        return Ok(());
    }
    if menu_data::clear_new_flag(runner, shown.id) {
        items.shown[index].new = false;
        if let Some(&e) = items.entries.get(index) {
            gui_menu::set_entry(w, e, &items.shown[index].clone())?;
        }
    }
    Ok(())
}

/// (back) and (forward), the member arrows: `npc` the index the screen is
/// on (-1 the player character, then 0 to 11), `present(n)` whether the NPC is available and its
/// creature exists. At most twelve steps: forward goes up, past 11 to the player (-1); back goes
/// down, below 0 to the player (-1), below that to 11. Answers the index the screen ends on and
/// whether a member was found (when none is, the index stays where the steps left it).
pub fn cycle(npc: i32, forward: bool, present: &dyn Fn(i32) -> bool) -> (i32, bool) {
    let mut npc = npc;
    for _ in 0..12 {
        if forward {
            npc += 1;
            if npc == 12 {
                return (-1, true);
            }
        } else {
            npc -= 1;
            if npc == -1 {
                return (-1, true);
            }
            if npc == -2 {
                npc = 11;
            }
        }
        if present(npc) {
            return (npc, true);
        }
    }
    (npc, false)
}

/// creature for an NPC: the one the party table made, when it is in the area.
fn npc_in_area(r: &Runner, npc: i32) -> Option<u32> {
    let p = &r.server.party;
    let id = p.creature_of_npc(npc).or_else(|| p.npc_objects.get(&npc).copied())?;
    menu_data::creature(r, id).map(|_| id)
}

/// table: the bits of EquipSlotsLocked per slot (SLOTS order), a locked left hand
/// locking the second set's left hand and a locked right hand the second set's right.
fn locks_from(mask: u32) -> [bool; 11] {
    let mut locked = [false; 11];
    for (i, s) in SLOTS.iter().enumerate() {
        locked[i] = mask & s.0 != 0;
    }
    locked[S_LEFT2] |= locked[S_LEFT];
    locked[S_RIGHT2] |= locked[S_RIGHT];
    locked
}

/// SLOTS' indices of the weapon slots.
const S_LEFT: usize = 0;
const S_RIGHT: usize = 1;
const S_LEFT2: usize = 9;
const S_RIGHT2: usize = 10;

/// The empty slot's icon: "i" + ("d" for a droid) +
/// the slot's suffix.
fn empty_icon(slot: usize, droid: bool) -> String {
    format!("i{}{}", if droid { "d" } else { "" }, SLOTS[slot].2)
}

impl Equip {
    pub fn new(w: &mut MemWorld<ResHost>, entry_vtable: u32) -> Res<Equip> {
        let mut loads: Vec<(String, u32)> = Vec::new();
        for (_, suffix, ..) in SLOTS {
            loads.push((format!("BTN_{suffix}"), 1));
            loads.push((format!("LBL_{suffix}"), 1));
        }
        loads.extend(LOADS[..LOADS.len() - 1].iter().map(|t| (t.to_string(), 1)));
        let loads: Vec<(&str, u32)> = loads.iter().map(|(t, a)| (t.as_str(), *a)).collect();
        let p = gui_menu::build(w, "equip_p", &loads)?;
        // The slots' buttons know their index; the stat labels start empty.
        for (i, (_, suffix, ..)) in SLOTS.iter().enumerate() {
            if let Some(b) = p.get(&format!("BTN_{suffix}")) {
                w.wi32(b + control::CUSTOM, i as i32)?;
            }
        }
        for t in ["LBL_ATKL", "LBL_TOHITL", "LBL_ATKR", "LBL_TOHITR", "LBL_DEF", "LBL_SLOTNAME"] {
            gui_menu::set_text(w, &p, t, b"")?;
        }
        // The constructor: BTN_SWAPWEAPONS' pad glyph 'x' right after its load; the
        // highlight bit cleared on BTN_EQUIP, BTN_BACK, BTN_SWAPWEAPONS and the member arrows.
        crate::gui_options::hint(w, &p, "BTN_SWAPWEAPONS", 0x78)?;
        crate::gui_options::clear_highlight(w, &p, &["BTN_EQUIP", "BTN_BACK", "BTN_SWAPWEAPONS", "BTN_PREVNPC", "BTN_NEXTNPC"])?;
        // LB_ITEMS disabled until a slot is picked, LBL_CANTEQUIP hidden; the body slot first
        let list = p.get("LB_ITEMS").unwrap_or(0);
        let desc_list = p.get("LB_DESC").unwrap_or(0);
        if list != 0 {
            w.vcall(list, gui_menu::V_SET_ENABLED, &[0])?;
        }
        gui_menu::set_visible(w, &p, "LBL_CANTEQUIP", false)?;
        if let Some(b) = p.get("BTN_INV_BODY") {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, p.panel, &[b, 0])?;
        }
        let desc = TextBox::new(w, desc_list)?;
        w.reset_scratch();
        let mut e = Equip { items: Entries::new(list, entry_vtable), desc, p, slot: 5, selecting: false, shown: None, party_buttons: true, stored: [NO_ITEM; 11], locked: [false; 11], numbers: Default::default(), pending: None, last_preview: None, npc: -1, hot: None, swap_delay: 0.0, member_buttons: None, last_row_click: None, slots_key: None, #[cfg(test)] slot_updates: 0 };
        e.mode(w, false)?;
        Ok(e)
    }

    /// : the slots' view or the choosing view. Choosing hides the slots, their
    /// labels and the numbers (and the weapon swap or the member arrows) and shows the
    /// description and BTN_EQUIP; BTN_BACK reads Cancel then, Close else (GUI strings 0x62d
    /// 0x62e); the item entries' borders get alpha 1 or 0 (the list's next fill
    /// sets theirs again). LBL_CANTEQUIP hidden and BTN_EQUIP enabled first.
    fn mode(&mut self, w: &mut MemWorld<ResHost>, selecting: bool) -> Res<()> {
        self.cant_equip(w, None)?;
        // : the menu bar's member buttons off in the choosing view.
        self.member_buttons = Some(!selecting);
        let back = menu_data::gui_string(&w.host, if selecting { 0x62d } else { 0x62e });
        gui_menu::set_text(w, &self.p, "BTN_BACK", &back)?;
        // after the text (equip_lifted::show_list).
        crate::gui_options::hint(w, &self.p, "BTN_BACK", 0x62)?;
        for (_, suffix, ..) in SLOTS {
            gui_menu::set_visible(w, &self.p, &format!("BTN_{suffix}"), !selecting)?;
            gui_menu::set_visible(w, &self.p, &format!("LBL_{suffix}"), !selecting)?;
        }
        for t in SLOT_VIEW {
            gui_menu::set_visible(w, &self.p, t, !selecting)?;
        }
        if self.party_buttons {
            gui_menu::set_visible(w, &self.p, "BTN_PREVNPC", !selecting)?;
            gui_menu::set_visible(w, &self.p, "BTN_NEXTNPC", !selecting)?;
        } else {
            gui_menu::set_visible(w, &self.p, "BTN_SWAPWEAPONS", !selecting)?;
        }
        gui_menu::set_visible(w, &self.p, "LB_DESC", selecting)?;
        gui_menu::set_visible(w, &self.p, "BTN_EQUIP", selecting)?;
        for &e in self.items.entries.iter().take(self.items.shown.len()) {
            w.wf32(e + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::ALPHA, if selecting { 1.0 } else { 0.0 })?;
        }
        Ok(())
    }

    /// : LBL_CANTEQUIP shown with the GUI string (or hidden), BTN_EQUIP
    /// enabled when it isn't, its text normal or dark and its border dark or grey.
    fn cant_equip(&mut self, w: &mut MemWorld<ResHost>, why: Option<u32>) -> Res<()> {
        if let Some(s) = why {
            let text = menu_data::gui_string(&w.host, s);
            gui_menu::set_text(w, &self.p, "LBL_CANTEQUIP", &text)?;
        }
        gui_menu::set_visible(w, &self.p, "LBL_CANTEQUIP", why.is_some())?;
        if let Some(b) = self.p.get("BTN_EQUIP") {
            w.vcall(b, gui_menu::V_SET_ENABLED, &[u32::from(why.is_none())])?;
            let (text, edge) = if why.is_none() { (gui_menu::NORMAL, gui_menu::DARK) } else { (gui_menu::DARK, gui_menu::GREY) };
            gui_menu::set_color(w, &self.p, "BTN_EQUIP", text)?;
            for (i, c) in edge.iter().enumerate() {
                w.wf32(b + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR + 4 * i as u32, *c)?;
            }
        }
        w.reset_scratch();
        Ok(())
    }

    fn droid(cx: &Ctx) -> bool {
        menu_data::creature(cx.runner, cx.member).is_some_and(|c| c.stats.race == RACE_DROID)
    }

    /// The entry for an item of the creature's.
    fn entry(w: &mut MemWorld<ResHost>, cx: &Ctx, item: &tsl_world::Item, equipped: bool) -> EntryItem {
        let name = menu_data::item_name(&mut w.host, item, cx.player);
        EntryItem { id: item.object.id.0, name, icon: menu_data::item_icon(cx.runner, item), stack: item.stack_size, equipped, new: item.flags & 0x80 != 0, mark: 0 }
    }

    /// Writes a weapon label pair's numbers (SetText with the normal colour) and keeps them.
    fn set_numbers(&mut self, w: &mut MemWorld<ResHost>, pair: Pair, atk: &[u8], tohit: &[u8]) -> Res<()> {
        self.numbers[pair.index()] = (atk.to_vec(), tohit.to_vec());
        let (a, t) = pair.tags();
        gui_menu::set_text(w, &self.p, a, atk)?;
        gui_menu::set_text(w, &self.p, t, tohit)?;
        gui_menu::set_color(w, &self.p, a, gui_menu::NORMAL)?;
        gui_menu::set_color(w, &self.p, t, gui_menu::NORMAL)?;
        Ok(())
    }

    /// A slot label's alpha.
    fn slot_alpha(&self, w: &mut MemWorld<ResHost>, slot: usize, alpha: f32) -> Res<()> {
        if let Some(l) = self.p.get(&format!("LBL_{}", SLOTS[slot].1)) {
            w.wf32(l + label::BORDER + tsl_gui::obj::border::ALPHA, alpha)?;
        }
        Ok(())
    }

    /// "%d-%d" of answer (its text stays empty when the low end is 0).
    fn damage_text(range: Option<(i32, i32)>) -> Vec<u8> {
        match range {
            Some((lo, hi)) if lo != 0 => format!("{lo}-{hi}").into_bytes(),
            _ => Vec::new(),
        }
    }

    /// Cheap fingerprint of all inputs `update_slots` reads so `Equip::update` can skip
    /// recomputing weapon stats and x86 GUI labels when nothing changed between frames.
    fn slots_fingerprint(&self, cx: &Ctx) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        cx.member.hash(&mut h);
        self.last_preview.hash(&mut h);
        self.slot.hash(&mut h);
        self.selecting.hash(&mut h);
        for (bit, ..) in SLOTS {
            menu_data::equipped(cx.runner, cx.member, bit).map_or(NO_ITEM, |it| it.object.id.0).hash(&mut h);
        }
        if let Some(c) = menu_data::creature(cx.runner, cx.member) {
            c.stats.abilities.hash(&mut h);
            c.stats.rules.feats.len().hash(&mut h);
            c.stats.experience.hash(&mut h);
            c.effects.len().hash(&mut h);
            for ef in &c.effects {
                ef.kind.hash(&mut h);
                ef.subtype.hash(&mut h);
                ef.ints.hash(&mut h);
            }
        }
        h.finish()
    }

    /// UpdateInventory: the loop over the eleven slots as the engine runs it. The left hand's
    /// and the second left hand's icons and alphas start fresh; an item's icon goes in its slot's label
    /// (a two-handed weapon in the right hand shows dimmed in the left slot: alpha 0.25); the weapons'
    /// damage range and attack bonus go in the label pair the case
    /// chain picks (the left pair with the off hand set for a two-handed weapon, the right pair a
    /// second time, which is why the loop steps back one); an empty right hand (slot 1) or second
    /// right hand (slot 10) shows the fists' numbers; an empty slot is cleared when it held something
    /// before or when neither the two-handed repeat nor the fists' numbers are in play. The numbers
    /// are blanked while a head, hands, arm, implant or belt item is being previewed (`preview_tail`).
    fn update_slots(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let id = cx.member;
        let droid = Self::droid(cx);
        self.slot_alpha(w, S_LEFT, 1.0)?;
        self.slot_alpha(w, S_LEFT2, 1.0)?;
        gui_menu::set_fill(w, &self.p, &format!("LBL_{}", SLOTS[S_LEFT].1), &empty_icon(S_LEFT, droid))?;
        gui_menu::set_fill(w, &self.p, &format!("LBL_{}", SLOTS[S_LEFT2].1), &empty_icon(S_LEFT2, droid))?;
        let mut worn = Vec::new();
        let mut second = false;
        let mut changed_focus = false;
        let mut i: i32 = 0;
        while i < 11 {
            let ix = i as usize;
            let bit = SLOTS[ix].0;
            let mut changed = false;
            let mut fists = false;
            let item = menu_data::equipped(cx.runner, id, bit).cloned();
            let mut empty = true;
            match &item {
                None => {
                    if ix == S_RIGHT || ix == S_RIGHT2 {
                        fists = true;
                        changed = true;
                        let pair = if ix == S_RIGHT { Pair::Right } else { Pair::Right2 };
                        let range = crate::equip_damage::for_creature(cx.runner, id, None, false, true);
                        let bonus = crate::equip_damage::attack_bonus_for_creature(cx.runner, id, false, false, false).map(signed).unwrap_or_default();
                        self.set_numbers(w, pair, &Self::damage_text(range), &bonus)?;
                    }
                }
                Some(it) => {
                    empty = false;
                    changed = true;
                    worn.push((bit, it.object.id.0));
                    self.stored[ix] = it.object.id.0;
                    let base = it.base_item;
                    let two = menu_data::base_int(cx.runner, base, "weaponwield") == 3;
                    let large = menu_data::base_int(cx.runner, base, "weaponsize") == 4;
                    let ranged = menu_data::base_int(cx.runner, base, "rangedweapon") > 0;
                    let icon = menu_data::item_icon(cx.runner, it);
                    let mut repeated = false;
                    if matches!(ix, S_LEFT | S_RIGHT | S_LEFT2 | S_RIGHT2) {
                        // The case chain 9 -> 10 -> 0 -> 1: each case falls into the next.
                        let (mut pair, mut off, mut done) = (None, false, false);
                        if ix == S_LEFT2 {
                            (pair, off, done) = (Some(Pair::Left2), true, true);
                        }
                        if ix == S_LEFT2 || ix == S_RIGHT2 {
                            if two && !second {
                                (pair, off, done) = (Some(Pair::Left2), true, true);
                                i -= 1;
                                second = true;
                                repeated = true;
                            }
                            if pair.is_none() {
                                (pair, off, done) = (Some(Pair::Right2), false, true);
                            }
                        }
                        if matches!(ix, S_LEFT | S_LEFT2 | S_RIGHT2) && !done {
                            (pair, off) = (Some(Pair::Left), true);
                        }
                        if two && !second && !done {
                            (pair, off) = (Some(Pair::Left), true);
                            i -= 1;
                            second = true;
                            repeated = true;
                        }
                        let off = pair.is_some() && off;
                        let pair = pair.unwrap_or(Pair::Right);
                        let range = crate::equip_damage::for_creature(cx.runner, id, Some(it.object.id.0), off, true);
                        // A large or two-handed weapon in the right hand shows dimmed in the left slot.
                        if ix == S_RIGHT && (large || two) {
                            gui_menu::set_fill(w, &self.p, &format!("LBL_{}", SLOTS[S_LEFT].1), &icon)?;
                            self.slot_alpha(w, S_LEFT, 0.25)?;
                        }
                        if ix == S_RIGHT2 && (large || two) {
                            gui_menu::set_fill(w, &self.p, &format!("LBL_{}", SLOTS[S_LEFT2].1), &icon)?;
                            self.slot_alpha(w, S_LEFT2, 0.25)?;
                        }
                        let bonus = if ranged { crate::equip_damage::attack_bonus_for_creature(cx.runner, id, off, true, false) } else { crate::equip_damage::attack_bonus_for_creature(cx.runner, id, off, false, two) };
                        self.set_numbers(w, pair, &Self::damage_text(range), &bonus.map(signed).unwrap_or_default())?;
                    }
                    // The default end: the icon, but a two-handed weapon's only on the repeat.
                    let now = i as usize;
                    if !two || now == S_RIGHT || now == S_RIGHT2 {
                        gui_menu::set_fill(w, &self.p, &format!("LBL_{}", SLOTS[now].1), &icon)?;
                    }
                    if !repeated {
                        second = false;
                    }
                }
            }
            if empty {
                if self.stored[ix] != NO_ITEM || !fists {
                    changed = true;
                }
                self.stored[ix] = NO_ITEM;
                if !fists {
                    match ix {
                        S_LEFT => self.set_numbers(w, Pair::Left, b"", b"")?,
                        S_RIGHT => self.set_numbers(w, Pair::Right, b"", b"")?,
                        S_LEFT2 => self.set_numbers(w, Pair::Left2, b"", b"")?,
                        S_RIGHT2 => self.set_numbers(w, Pair::Right2, b"", b"")?,
                        _ => {}
                    }
                }
                gui_menu::set_fill(w, &self.p, &format!("LBL_{}", SLOTS[ix].1), &empty_icon(ix, droid))?;
            }
            if changed && self.slot == i as usize {
                changed_focus = true;
            }
            i += 1;
        }
        let defense = menu_data::defense_shown(cx.runner, id).map(|d| d.to_string().into_bytes()).unwrap_or_default();
        gui_menu::set_text(w, &self.p, "LBL_DEF", &defense)?;
        self.preview_tail(w, cx)?;
        let key = (id, worn);
        if self.shown.as_ref() != Some(&key) {
            let listed: Vec<String> = key
                .1
                .iter()
                .filter_map(|&(bit, item)| {
                    let slot = SLOTS.iter().find(|s| s.0 == bit)?.1;
                    let it = menu_data::find_item(cx.runner, id, item)?;
                    Some(format!("{slot} {}", String::from_utf8_lossy(&menu_data::loc_text(&w.host, &it.localized_name))))
                })
                .collect();
            let name = gui_menu::member_name(cx.runner, id);
            let r = gui_menu::text_of(w, tsl_gui::snapshot::Class::Label, self.p.get("LBL_ATKR").unwrap_or(0));
            let h = gui_menu::text_of(w, tsl_gui::snapshot::Class::Label, self.p.get("LBL_TOHITR").unwrap_or(0));
            // Where tsl-combat declines the damage effects the numbers leave them out: said here.
            let declined = if crate::equip_damage::effects_declined(cx.runner, id, false) { " (damage effects declined by tsl-combat: left out)" } else { "" };
            cx.log.push(format!("equip: {name} wears {}; right hand {r} {h}, defense {}{declined}", listed.join(", "), String::from_utf8_lossy(&defense)));
            self.shown = Some(key);
            if changed_focus && !self.selecting {
                let slot = self.slot;
                self.focus_slot(w, cx, slot)?;
            }
        }
        self.slots_key = Some(self.slots_fingerprint(cx));
        #[cfg(test)]
        {
            self.slot_updates += 1;
        }
        Ok(())
    }

    /// The end of UpdateInventory (0x8aea..): while the slot of the last preview holds a
    /// different item than the one previewed, a
    /// head, hands, arm, implant or belt item blanks the right hand's numbers and, when the left
    /// hand's are not empty, the left's too; once the slot holds what was previewed (or the
    /// previewed item is gone) the marker is cleared.
    fn preview_tail(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let Some((slot, previewed)) = self.last_preview else { return Ok(()) };
        let held = menu_data::equipped(cx.runner, cx.member, slot).map_or(NO_ITEM, |i| i.object.id.0);
        let mut differs = previewed != held;
        if differs {
            let theirs = if previewed == NO_ITEM { None } else { menu_data::find_item(cx.runner, cx.member, previewed) };
            let ours = menu_data::equipped(cx.runner, cx.member, slot);
            match (theirs, ours) {
                (Some(a), Some(b)) => differs = !(a.object.tag == b.object.tag && a.base_item == b.base_item),
                (None, _) => differs = false,
                _ => {}
            }
        }
        if !differs {
            self.last_preview = None;
            return Ok(());
        }
        if matches!(slot, 0x1 | 0x8 | 0x80 | 0x100 | 0x200 | 0x400) {
            self.set_numbers(w, Pair::Right, b"", b"")?;
            if !self.numbers[Pair::Left.index()].0.is_empty() {
                self.set_numbers(w, Pair::Left, b"", b"")?;
            }
        }
        Ok(())
    }

    /// The party's items lists for a slot, each with its mark: 0, or 2
    /// where CanEquipItem refuses it, or 3
    /// where the other hand's weapon doesn't go with it (two one-handed weapons of a kind that
    /// dual wields, or the right hand's large weapon: the first set's hands by the left and
    /// right hands, the second set's likewise). The weapon sets' second slots take the first
    /// set's items (0x80000 | 0x20, 0x40000 | 0x10), and CanEquipItem is asked with that
    /// widened slot, as the game does. Nothing is listed for the left hand while the right holds
    /// a weapon of size 4. With the client option "Hide Unequippable" (swkotor2.ini's Game
    /// Options) an item the creature isn't proficient with or can't equip is left out.
    fn candidates(cx: &Ctx, bit: u32) -> Vec<(tsl_world::Item, u8)> {
        let r = &*cx.runner;
        let id = cx.member;
        let race = menu_data::creature(r, id).map_or(0, |c| c.stats.race);
        let size = |it: &tsl_world::Item| menu_data::base_int(r, it.base_item, "weaponsize");
        let wield = |it: &tsl_world::Item| menu_data::base_int(r, it.base_item, "weaponwield");
        if bit == 0x20 && menu_data::equipped(r, id, 0x10).is_some_and(|right| size(right) == 4) {
            return Vec::new();
        }
        let mask = match bit {
            0x80000 => bit | 0x20,
            0x40000 => bit | 0x10,
            b => b,
        };
        let hide = menu_data::hide_unequippable();
        let mut out = Vec::new();
        for it in menu_data::loose_items(r, id) {
            if menu_data::equipable_slots(r, it.base_item) & mask == 0 {
                continue;
            }
            match menu_data::base_int(r, it.base_item, "droidorhuman") {
                1 if race != RACE_HUMAN => continue,
                2 if race != RACE_DROID => continue,
                _ => {}
            }
            let item = it.object.id.0;
            let mut mark = 0u8;
            let cannot_equip = menu_data::can_equip(r, id, item, mask) == Some(0);
            if cannot_equip {
                mark = 2;
            }
            if hide && (cannot_equip || menu_data::proficient(r, id, item) == Some(false)) {
                continue;
            }
            // The other hand: the pair goes together when either is empty, when the right hand's
            // is the candidate and large, or when both are one kind that dual wields (wield 2 or 4).
            let pair_fits = |right: Option<&tsl_world::Item>, left: Option<&tsl_world::Item>, candidate_is_right: bool| match (right, left) {
                (Some(right), Some(left)) => (candidate_is_right && size(right) == 4) || (wield(right) == wield(left) && matches!(wield(right), 2 | 4)),
                _ => true,
            };
            if bit == 0x10 || bit == 0x20 {
                let (right, left) = if bit == 0x10 { (Some(it), menu_data::equipped(r, id, 0x20)) } else { (menu_data::equipped(r, id, 0x10), Some(it)) };
                if !pair_fits(right, left, bit == 0x10) {
                    mark = 3;
                }
            } else if mask & 0xc_0000 != 0 {
                let (right, left) = if mask & 0x4_0000 != 0 { (Some(it), menu_data::equipped(r, id, 0x8_0000)) } else { (menu_data::equipped(r, id, 0x4_0000), Some(it)) };
                if !pair_fits(right, left, mask & 0x4_0000 != 0) {
                    mark = 3;
                }
            }
            out.push((it.clone(), mark));
        }
        out
    }

    /// a slot taking the focus: the slot's name, the item list (None first, then
    /// the item worn there, then each of the party's items that can go in the slot: its base
    /// item's EquipableSlots has the slot's bit, its DroidOrHuman lets the creature use it), the
    /// worn item's description.
    fn focus_slot(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, slot: usize) -> Res<()> {
        self.slot = slot;
        self.hot = None;
        let id = cx.member;
        let (bit, _, _, strref, droid_strref) = SLOTS[slot];
        let droid = Self::droid(cx);
        let name = menu_data::gui_string(&w.host, if droid { droid_strref } else { strref });
        gui_menu::set_text(w, &self.p, "LBL_SLOTNAME", &name)?;
        let mut entries = vec![EntryItem { id: NO_ITEM, ..EntryItem::default() }];
        let worn = menu_data::equipped(cx.runner, id, bit).cloned();
        if let Some(it) = &worn {
            entries.push(Self::entry(w, cx, it, true));
        }
        for (it, mark) in Self::candidates(cx, bit) {
            let mut entry = Self::entry(w, cx, &it, false);
            entry.mark = mark;
            entries.push(entry);
        }
        self.items.set(w, &entries)?;
        let mut text = match &worn {
            Some(it) => {
                let mut t = menu_data::examine(&mut w.host, cx.tables, cx.runner, it, cx.player);
                crate::equip_damage::append_weapon_int_combat_note(cx.runner, id, it, &mut t);
                t
            }
            None => Vec::new(),
        };
        let _ = &mut text;
        self.desc.set(w, &text)?;
        // (A red entry is marked: [no] where CanEquipItem refuses it, [hands] where the other hand's weapon doesn't go with it.)
        let names: Vec<String> = entries
            .iter()
            .map(|e| {
                let name = if e.id == NO_ITEM { "None".to_string() } else { String::from_utf8_lossy(&e.name).into_owned() };
                match e.mark {
                    2 => format!("{name} [no]"),
                    3 => format!("{name} [hands]"),
                    _ => name,
                }
            })
            .collect();
        cx.log.push(format!("equip: slot {} ({}): {}", SLOTS[slot].1, String::from_utf8_lossy(&name), names.join(" | ")));
        Ok(())
    }

    /// The member arrows: the next available NPC whose creature is
    /// in the area, or the player character after the last; the screen shows that creature.
    fn step_member(&mut self, cx: &mut Ctx, forward: bool) -> Act {
        let runner: &Runner = cx.runner;
        let (npc, found) = cycle(self.npc, forward, &|n| menu_data::npc_flags(runner, n).0 && npc_in_area(runner, n).is_some());
        self.npc = npc;
        if !found {
            return Act::Done;
        }
        let id = if npc == -1 { runner.server.party.controlled.or_else(|| runner.server.party.creatures.first().copied()) } else { npc_in_area(runner, npc) };
        id.map_or(Act::Done, Act::Member)
    }

    /// The slot buttons' index, for a control.
    fn slot_of(&self, c: u32) -> Option<usize> {
        SLOTS.iter().position(|s| self.p.get(&format!("BTN_{}", s.1)) == Some(c))
    }

    /// A message box the game would put up, logged like the party screen's.
    fn message(&self, w: &MemWorld<ResHost>, cx: &mut Ctx, strref: u32) {
        let text = w.host.talk(strref);
        cx.log.push(format!("equip: message: {}", String::from_utf8_lossy(&text)));
    }

    /// : the slots the member's appearance locks
    /// (appearance.2da's EquipSlotsLocked, 0 where the row has none): the main hand locks its
    /// second set's hand too. A locked slot's button border is red, the others' dark.
    fn set_locks(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let appearance = menu_data::creature(cx.runner, cx.member).map_or(0, |c| c.appearance.appearance_type as i32);
        let mask = cx.tables.int(&w.host, "appearance", appearance, "equipslotslocked").unwrap_or(0) as u32;
        self.locked = locks_from(mask);
        for (i, s) in SLOTS.iter().enumerate() {
            if let Some(b) = self.p.get(&format!("BTN_{}", s.1)) {
                let c = if self.locked[i] { gui_menu::RED } else { gui_menu::DARK };
                for (k, v) in c.iter().enumerate() {
                    w.wf32(b + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR + 4 * k as u32, *v)?;
                }
            }
        }
        Ok(())
    }

    /// An item's copy for the choosing view: None for no item, an id that is no item, or a container
    /// with items (CopyItem copies nothing and the engine keeps the blank item: answered as None here, nothing equal to it
    /// is ever found).
    fn snap_of(cx: &Ctx, item: u32) -> Option<Snap> {
        if item == NO_ITEM {
            return None;
        }
        let source = menu_data::find_item(cx.runner, cx.member, item)?;
        let mut copy = tsl_world::Item::new(tsl_world::ObjectId(INVALID));
        copy.copy_from(source).then_some(Snap { copy })
    }

    /// : the first item of the party's repository (in its order) that
    /// CompareItem calls equal to the copy (`Item::compare`; a name it would ask the talk table about counts as
    /// unequal), equipped as does; false when none is.
    fn equip_copy(cx: &mut Ctx, copy: &Snap, slot: u32, clear: bool) -> bool {
        let found = cx.runner.server.party.items.iter().find(|i| copy.copy.compare(i) == Some(true)).map(|i| i.object.id.0);
        match found {
            Some(item) => equip_with(cx.runner, cx.member, item, slot, clear),
            None => false,
        }
    }

    /// An item of the weapon size 4 (a large weapon: the other hand can't hold one).
    fn large(cx: &Ctx, item: u32) -> bool {
        menu_data::find_item(cx.runner, cx.member, item).is_some_and(|i| menu_data::base_int(cx.runner, i.base_item, "weaponsize") == 4)
    }

    fn start_selecting(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let slot = self.slot;
        if cx.runner.server.area_header.restrict_mode != 0 {
            self.message(w, cx, 0xa56a);
            return Ok(());
        }
        if self.locked[slot] {
            play(w, SND_HOVER)?;
            self.message(w, cx, 0x1ea72);
            return Ok(());
        }
        let bit = SLOTS[slot].0;
        if bit == 0x2
            && tsl_sim::combat::field(cx.runner, cx.member, tsl_combat::creature_field::IN_COMBAT) == 1
            && tsl_sim::combat::field(cx.runner, cx.member, tsl_sim::combat::COMBAT_STATE_BYTE) & 0xff == 1
        {
            self.message(w, cx, 0x5e2);
            return Ok(());
        }
        if bit == 0x20 && self.stored[S_RIGHT] != NO_ITEM && Self::large(cx, self.stored[S_RIGHT]) {
            self.message(w, cx, 0xa568);
            return Ok(());
        }
        if self.items.shown.len() == 1 {
            self.message(w, cx, 0xa569);
            return Ok(());
        }
        // :, its answer not read: the
        // tutorial window (play_ui/presentation.rs) shows the row once over the screen.
        crate::tutorial_window::queue_ask(TUTORIAL_CHOOSING as u8, [crate::tutorial_window::INVALID, crate::tutorial_window::INVALID, 0], "the equip screen's slot");
        cx.log.push(format!("equip: tutorial {TUTORIAL_CHOOSING:#x} asked: to the tutorial window"));
        self.selecting = true;
        self.last_row_click = None;
        self.mode(w, true)?;
        let list = self.items.list;
        if list != 0 {
            w.vcall(list, gui_menu::V_SET_ENABLED, &[1])?;
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[list, 0])?;
            let first = if self.items.shown.get(1).is_some_and(|e| e.equipped) { 1 } else { 0 };
            gui_menu::select(w, list, first)?;
            self.hot = Some(first as usize);
            if let Some(e) = self.items.shown.get(first as usize).cloned() {
                let _ = self.inspect_entry(w, cx, &e)?;
            }
        }
        w.reset_scratch();
        cx.log.push(format!("equip: choosing for {}", SLOTS[self.slot].1));
        Ok(())
    }

    /// : the choosing view off, the keys back on the slot. (The pending choice is not
    /// cleared here: only the Equip button and the cancel do that.)
    fn stop_selecting(&mut self, w: &mut MemWorld<ResHost>) -> Res<()> {
        self.selecting = false;
        self.last_row_click = None;
        self.mode(w, false)?;
        if self.items.list != 0 {
            w.vcall(self.items.list, gui_menu::V_SET_ENABLED, &[0])?;
        }
        if let Some(b) = self.p.get(&format!("BTN_{}", SLOTS[self.slot].1)) {
            w.tcall(gui_menu::F_PANEL_SET_ACTIVE_CONTROL, self.p.panel, &[b, 0])?;
        }
        w.reset_scratch();
        Ok(())
    }

    /// Displays `entry`'s examine description in `LB_DESC` and updates `LBL_CANTEQUIP` / `BTN_EQUIP`
    /// without mutating server equipment. Returns `true` when `entry` can be equipped in `self.slot`.
    fn inspect_entry(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, entry: &EntryItem) -> Res<bool> {
        if !self.selecting {
            return Ok(false);
        }
        let id = cx.member;
        let slot = self.slot;
        let bit = SLOTS[slot].0;
        let hovered = entry.id;
        let found = if hovered == NO_ITEM { None } else { menu_data::find_item(cx.runner, id, hovered).cloned() };
        let text = match (&found, hovered) {
            (_, NO_ITEM) => Vec::new(),
            (Some(it), _) => {
                let mut t = menu_data::examine(&mut w.host, cx.tables, cx.runner, it, cx.player);
                crate::equip_damage::append_weapon_int_combat_note(cx.runner, id, it, &mut t);
                if t.is_empty() { menu_data::gui_string(&w.host, 0x7dac) } else { t }
            }
            (None, _) => match self.pending.as_ref().filter(|p| p.original == hovered).and_then(|p| p.copy.clone()) {
                Some(snap) => {
                    let mut t = menu_data::examine(&mut w.host, cx.tables, cx.runner, &snap.copy, cx.player);
                    crate::equip_damage::append_weapon_int_combat_note(cx.runner, id, &snap.copy, &mut t);
                    if t.is_empty() { menu_data::gui_string(&w.host, 0x7dac) } else { t }
                }
                None => menu_data::gui_string(&w.host, 0x7dac),
            },
        };
        let width = w.r16(w.manager + tsl_gui::obj::manager::WIDTH)? as i16;
        self.desc.set_with(w, &text, Some(tsl_render::gui_areatrans::scale(i32::from(width))))?;
        let mut mark = entry.mark;
        let other = match bit {
            0x10 => Some(S_LEFT),
            0x40000 => Some(S_LEFT2),
            _ => None,
        };
        if let Some(o) = other
            && self.locked[o]
            && hovered != NO_ITEM
            && Self::large(cx, hovered)
        {
            mark = 4;
        }
        match mark {
            2 | 3 => {
                self.cant_equip(w, Some(if mark == 2 { 0x9632 } else { 0xa51f }))?;
                Ok(false)
            }
            4 => {
                self.cant_equip(w, Some(0x1ea81))?;
                Ok(false)
            }
            _ => {
                self.cant_equip(w, None)?;
                Ok(true)
            }
        }
    }

    /// Equips the currently selected item row (when equipable) and commits the choosing view.
    fn equip_selected_and_commit(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        if !self.selecting {
            return Ok(());
        }
        let selected = gui_menu::selected(w, self.items.list)?.map(|(i, _)| i).or(self.hot);
        if let Some(e) = selected.and_then(|i| self.items.shown.get(i).cloned()) {
            if !self.inspect_entry(w, cx, &e)? {
                return Ok(());
            }
            self.preview(w, cx, &e)?;
        }
        self.commit(w, cx)
    }

    /// the event 0 of an item entry in the choosing view: the item's description
    /// (the "no description" string when it has none), then the item is put on at once, for real, on
    /// the server, the slot's original item and the other hand's
    /// remembered for the cancel: None takes the worn item off (and, from a main hand, the
    /// other hand's weapon first); a large weapon in a main hand takes the other hand's item off
    /// (RunEquip does) and a smaller one puts it back. An entry marked 2 or 3 is refused with its
    /// reason (0x9632, 0xa51f) and Equip is greyed; a large weapon while the other hand is locked, 4
    /// (0x1ea81). Hovering the item already worn does nothing.
    pub(crate) fn preview(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, entry: &EntryItem) -> Res<()> {
        if !self.selecting {
            return Ok(());
        }
        let id = cx.member;
        let slot = self.slot;
        let bit = SLOTS[slot].0;
        let current = menu_data::equipped(cx.runner, id, bit).map_or(NO_ITEM, |i| i.object.id.0);
        let hovered = entry.id;
        let found = if hovered == NO_ITEM { None } else { menu_data::find_item(cx.runner, id, hovered).cloned() };
        let text = match (&found, hovered) {
            (_, NO_ITEM) => Vec::new(),
            (Some(it), _) => {
                let mut t = menu_data::examine(&mut w.host, cx.tables, cx.runner, it, cx.player);
                crate::equip_damage::append_weapon_int_combat_note(cx.runner, id, it, &mut t);
                if t.is_empty() { menu_data::gui_string(&w.host, 0x7dac) } else { t }
            }
            // An id the server lost that is the slot's original: the copy's description.
            (None, _) => match self.pending.as_ref().filter(|p| p.original == hovered).and_then(|p| p.copy.clone()) {
                Some(snap) => {
                    let mut t = menu_data::examine(&mut w.host, cx.tables, cx.runner, &snap.copy, cx.player);
                    crate::equip_damage::append_weapon_int_combat_note(cx.runner, id, &snap.copy, &mut t);
                    if t.is_empty() { menu_data::gui_string(&w.host, 0x7dac) } else { t }
                }
                None => menu_data::gui_string(&w.host, 0x7dac),
            },
        };
        let width = w.r16(w.manager + tsl_gui::obj::manager::WIDTH)? as i16;
        self.desc.set_with(w, &text, Some(tsl_render::gui_areatrans::scale(i32::from(width))))?;
        // Native list-item hover tick (`HOVER_SOUND = 1`) handles hover feedback; equip/unequip
        // sound plays only on actual commit (`Equip::commit`).
        let mut mark = entry.mark;
        let other = match bit {
            0x10 => Some(S_LEFT),
            0x40000 => Some(S_LEFT2),
            _ => None,
        };
        if let Some(o) = other
            && self.locked[o]
            && hovered != NO_ITEM
            && Self::large(cx, hovered)
        {
            mark = 4;
        }
        match mark {
            2 | 3 => {
                self.cant_equip(w, Some(if mark == 2 { 0x9632 } else { 0xa51f }))?;
                return Ok(());
            }
            4 => {
                self.cant_equip(w, Some(0x1ea81))?;
                return Ok(());
            }
            _ => self.cant_equip(w, None)?,
        }
        if hovered == current {
            return Ok(());
        }
        if self.pending.is_none() {
            let original = self.stored[slot];
            self.pending = Some(Pending { original, copy: Self::snap_of(cx, original), stash: None });
        }
        let other_hand = match bit {
            0x10 => Some((S_LEFT, 0x20u32)),
            0x40000 => Some((S_LEFT2, 0x80000u32)),
            _ => None,
        };
        if hovered == NO_ITEM {
            let mut clear = true;
            if let Some((o, _)) = other_hand
                && self.stored[o] != NO_ITEM
            {
                let held = self.stored[o];
                let copy = Self::snap_of(cx, held);
                if let Some(p) = self.pending.as_mut() {
                    p.stash = Some((held, copy));
                }
                unequip_with(cx.runner, id, held, true);
                clear = false;
            }
            unequip_with(cx.runner, id, current, clear);
        } else {
            let large = found.is_some() && Self::large(cx, hovered);
            if let Some((o, _)) = other_hand
                && large
                && self.stored[o] != NO_ITEM
            {
                let held = self.stored[o];
                let copy = Self::snap_of(cx, held);
                if let Some(p) = self.pending.as_mut() {
                    p.stash = Some((held, copy));
                }
            }
            // CSWCItem::PowerItem(0, 0, 0, 0) on the item the slot holds now (a lightsaber's blade goes down before
            // the swap; the viewer's creature model is dressed again when the menu closes).
            if current != NO_ITEM {
                cx.log.push(format!("equip: power item {current:#x} off (PowerItem 0)"));
            }
            if found.is_some() {
                equip_with(cx.runner, id, hovered, bit, true);
            } else if let Some(copy) = self.pending.as_ref().filter(|p| p.original == hovered).and_then(|p| p.copy.clone()) {
                Self::equip_copy(cx, &copy, bit, true);
            }
            if let Some((_, hand)) = other_hand
                && found.is_some()
                && !large
                && let Some((held, copy)) = self.pending.as_mut().and_then(|p| p.stash.take())
            {
                if menu_data::item_exists(cx.runner, held) {
                    equip_with(cx.runner, id, held, hand, false);
                } else if let Some(copy) = copy {
                    Self::equip_copy(cx, &copy, hand, false);
                }
            }
        }
        self.last_preview = Some((bit, hovered));
        self.update_slots(w, cx)?;
        cx.log.push(format!("equip: preview {} in {}", if hovered == NO_ITEM { "None".to_string() } else { String::from_utf8_lossy(&entry.name).into_owned() }, SLOTS[slot].1));
        Ok(())
    }

    /// the Equip button in the choosing view: what the previews put on stays; the
    /// remembered original and the other hand's item are let go, the choosing view ends.
    fn commit(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        if !self.selecting {
            return Ok(());
        }
        let slot = self.slot;
        let bit = SLOTS[slot].0;
        let equipped_now = menu_data::equipped(cx.runner, cx.member, bit).map_or(NO_ITEM, |i| i.object.id.0);
        play(w, if equipped_now == NO_ITEM { SND_NONE } else { SND_EQUIP })?;
        self.pending = None;
        if let Some(old) = self.hot.take() {
            entry_left(w, cx.runner, &mut self.items, old)?;
        }
        self.stop_selecting(w)?;
        self.update_slots(w, cx)?;
        self.focus_slot(w, cx, slot)?;
        cx.log.push(format!("equip: kept in {}", SLOTS[slot].1));
        Ok(())
    }

    /// virtual method's 0x28, 0x2e and 0xdf in the choosing view: when the slot no longer holds its
    /// original item, that goes back (None: the worn item comes off; an item the server lost is
    /// found by its copy) and so does the other hand's item a large weapon took off; the remembered
    /// items are let go and the choosing view ends.
    fn cancel(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        play(w, SND_HOVER)?;
        let id = cx.member;
        let slot = self.slot;
        let bit = SLOTS[slot].0;
        let held = menu_data::equipped(cx.runner, id, bit).map_or(NO_ITEM, |i| i.object.id.0);
        if let Some(p) = self.pending.clone()
            && p.original != held
        {
            if p.original == NO_ITEM {
                unequip_with(cx.runner, id, self.stored[slot], true);
            } else if menu_data::item_exists(cx.runner, p.original) {
                equip_with(cx.runner, id, p.original, bit, true);
            } else if let Some(copy) = &p.copy {
                Self::equip_copy(cx, copy, bit, true);
            }
            let hand = match bit {
                0x10 => Some(0x20u32),
                0x40000 => Some(0x80000),
                _ => None,
            };
            if let (Some(hand), Some((item, copy))) = (hand, p.stash.clone()) {
                if menu_data::item_exists(cx.runner, item) {
                    equip_with(cx.runner, id, item, hand, false);
                } else if let Some(copy) = copy {
                    Self::equip_copy(cx, &copy, hand, false);
                }
            }
            cx.log.push(format!("equip: put back in {}", SLOTS[slot].1));
        }
        self.pending = None;
        self.last_preview = None;
        if let Some(old) = self.hot.take() {
            entry_left(w, cx.runner, &mut self.items, old)?;
        }
        self.stop_selecting(w)?;
        self.update_slots(w, cx)?;
        self.focus_slot(w, cx, slot)
    }

}

/// on tsl-sim: the creature's actions cleared first when `clear`, then
/// AddEquipItemActions(item, slot, instant) (EQUIP_ITEM at the front of the queue), run by the
/// creature's action queue. (The game then resumes the attack of a creature in combat: tsl-sim's
/// round does that itself.)
pub fn equip_with(runner: &mut Runner, creature: u32, item: u32, slot: u32, clear: bool) -> bool {
    if runner.creature_of(creature).is_none() {
        return false;
    }
    if clear {
        runner.clear_all_actions(creature, true);
    }
    runner.queue_mut(creature).add_to_front(kind::EQUIP_ITEM, GROUP_NEW, vec![Param::Object(item), Param::Int(slot as i32), Param::Int(1)]);
    resume_attack(runner, creature);
    runner.run_actions(creature, &mut Quiet);
    menu_data::equipped(runner, creature, slot).is_some_and(|i| i.object.id.0 == item || i.object.tag == menu_data::find_item(runner, creature, item).map(|x| x.object.tag.clone()).unwrap_or_default())
}

/// with the actions cleared first.
#[cfg(test)]
pub fn equip(runner: &mut Runner, creature: u32, item: u32, slot: u32) -> bool {
    equip_with(runner, creature, item, slot, true)
}

/// on tsl-sim: the actions cleared first when `clear`, then AddUnequipActions(item
/// invalid, instant) (UNEQUIP_ITEM at the front), run by the action queue.
/// Repairs any stale `possessor` on a legitimately worn item (e.g. from saves or module
/// transitions) so `tsl_items::equip::run_unequip` never falsely cancels unequipping to "None",
/// and falls back directly to `Runner::run_unequip` if a paused/held queue blocked `run_actions`.
pub fn unequip_with(runner: &mut Runner, creature: u32, item: u32, clear: bool) -> bool {
    if runner.creature_of(creature).is_none() {
        return false;
    }
    if let Some(tsl_sim::area::Thing::Creature(c)) = runner
        .server
        .area
        .as_mut()
        .and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(creature)))
        && let Some((_, worn)) = c.data.equipment.iter_mut().find(|(_, i)| i.object.id.0 == item)
        && worn.possessor.0 != creature
    {
        worn.possessor = tsl_world::ObjectId(creature);
    }
    if clear {
        runner.clear_all_actions(creature, true);
    }
    runner.queue_mut(creature).add_to_front(kind::UNEQUIP_ITEM, GROUP_NEW, vec![Param::Object(item), Param::Object(INVALID), Param::Int(1), Param::Int(0), Param::Int(0)]);
    resume_attack(runner, creature);
    runner.run_actions(creature, &mut Quiet);
    let still_worn = menu_data::creature(runner, creature).is_some_and(|c| c.equipment.iter().any(|(_, i)| i.object.id.0 == item));
    if still_worn {
        let _ = runner.run_unequip(creature, item, INVALID, 0, 1, 0);
    }
    menu_data::creature(runner, creature).is_some_and(|c| !c.equipment.iter().any(|(_, i)| i.object.id.0 == item))
}

pub fn resume_attack(runner: &mut Runner, creature: u32) -> Option<u32> {
    if tsl_sim::combat::field(runner, creature, tsl_combat::creature_field::IN_COMBAT) == 0 {
        return None;
    }
    let target = tsl_sim::combat::with_view(runner, &mut Quiet, |v| {
        use tsl_combat::Rounds;
        let r = tsl_combat::round::round_of(v, tsl_world::ObjectId(creature)).ok()?;
        Some(v.round_get(r, tsl_combat::RoundValue::EngagedTarget))
    })
    .flatten()?;
    if target == INVALID {
        return None;
    }
    tsl_sim::combat::add_attack_actions(runner, creature, target, &[0, 0, 0, 0, 0, 1, 1, 0x2719, 0x5dc, 1, 0, 0, 4, 0]);
    Some(target)
}

/// The weapon set swap on tsl-sim: the creature's
/// actions cleared, the swap at the front of the queue, run by the action queue.
pub fn swap_weapons(runner: &mut Runner, creature: u32) {
    if runner.creature_of(creature).is_none() {
        return;
    }
    runner.clear_all_actions(creature, true);
    runner.queue_mut(creature).add_to_front(kind::SWITCH_WEAPONS, GROUP_NEW, Vec::new());
    runner.run_actions(creature, &mut Quiet);
}

impl Screen for Equip {
    fn panel(&self) -> &Panel {
        &self.p
    }

    /// virtual method: the member set (the empty slots' icons, the locked
    /// slots), the list refreshed, the focused slot's list. Leaving the screen in the choosing view
    /// ends it as virtual method does: nothing is put back.
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.party_buttons = cx.runner.server.module.name.eq_ignore_ascii_case("003EBO");
        gui_menu::set_visible(w, &self.p, "BTN_PREVNPC", self.party_buttons)?;
        gui_menu::set_visible(w, &self.p, "BTN_NEXTNPC", self.party_buttons)?;
        gui_menu::set_visible(w, &self.p, "BTN_SWAPWEAPONS", !self.party_buttons)?;
        self.selecting = false;
        self.shown = None;
        self.slots_key = None;
        self.stored = [NO_ITEM; 11];
        // follows the member shown (the engine resets it to -1 when the screen opens; here the menu's
        // own member changes reach this too).
        self.npc = (0..12).find(|&n| npc_in_area(cx.runner, n) == Some(cx.member)).unwrap_or(-1);
        self.set_locks(w, cx)?;
        self.stop_selecting(w)?;
        self.update_slots(w, cx)?;
        let slot = self.slot;
        self.focus_slot(w, cx, slot)
    }

    /// virtual method: UpdateInventory, then BTN_SWAPWEAPONS enabled once the swap key's delay (
    /// counted down by `tick`) is out. (Its first step, with the player character while the screen has no
    /// member arrows, is the menu's: the member shown is the menu's.)
    fn update(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let fp = self.slots_fingerprint(cx);
        if self.slots_key != Some(fp) {
            self.update_slots(w, cx)?;
        }
        if let Some(b) = self.p.get("BTN_SWAPWEAPONS") {
            w.vcall(b, gui_menu::V_SET_ENABLED, &[u32::from(self.swap_delay <= 0.0)])?;
            w.reset_scratch();
        }
        Ok(())
    }

    /// virtual method's countdown: less the frame's seconds while above 0 (an f32 subtraction).
    fn tick(&mut self, dt: f32) {
        if self.swap_delay > 0.0 {
            self.swap_delay -= dt;
        }
    }

    fn take_member_buttons(&mut self) -> Option<bool> {
        self.member_buttons.take()
    }

    fn closed(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        if let Some(old) = self.hot.take() {
            entry_left(w, cx.runner, &mut self.items, old)?;
        }
        if self.selecting {
            self.stop_selecting(w)?;
        }
        self.last_preview = None;
        Ok(())
    }

    /// virtual method: 0x28, 0x2e and 0xdf cancel the choosing view (the screen closes
    /// outside it), 0x2d only closes it; the arrows move through the list, and the entry they land
    /// on is previewed as a hover would.
    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        match event {
            gui_menu::EV_BACK | 0x2e | gui_menu::EV_ESCAPE if self.selecting => {
                self.cancel(w, cx)?;
                Ok(Act::Done)
            }
            0x2d if self.selecting => Ok(Act::Done),
            // 0x29 outside the choosing view where the swap button is up (every module but 003EBO): on the
            // creature (its delay is not kept here: the swap goes through, as message 6/0x26 asks the server's
            // ActionSwitchWeapons) and = 1.0, which keeps BTN_SWAPWEAPONS disabled for a second.
            0x29 if !self.selecting && !self.party_buttons => {
                if cx.runner.server.area_header.restrict_mode == 0 {
                    swap_weapons(cx.runner, cx.member);
                    cx.log.push("equip: swap key: weapons switched".into());
                    self.update_slots(w, cx)?;
                }
                self.swap_delay = SWAP_DELAY;
                Ok(Act::Done)
            }
            0x29 if !self.selecting => Ok(Act::Done),
            // 0x39 / 0x3a in the choosing view: LB_DESC's own input with 0x31 / 0x32 (its text scrolls).
            0x39 | 0x3a if self.selecting => {
                let list = self.desc.list;
                if list != 0 {
                    w.vcall(list, 0x3c, &[if event == 0x39 { 0x31 } else { 0x32 }, 1])?;
                    w.reset_scratch();
                }
                Ok(Act::Done)
            }
            // Tab: GUI sound 1, then the member arrows' forward step where there are arrows (003EBO),
            // else the game's ChangeCharacterToNextLivingPartyMember.
            gui_menu::EV_NEXT_MEMBER | 0xce if self.party_buttons && !self.selecting => {
                play(w, SND_MEMBER)?;
                Ok(self.step_member(cx, true))
            }
            // Without arrows (every module but 003EBO) the sound is the same and the menu's own member change follows (Pass).
            gui_menu::EV_NEXT_MEMBER if !self.party_buttons && !self.selecting => {
                play(w, SND_MEMBER)?;
                Ok(Act::Pass)
            }
            gui_menu::EV_ACCEPT if self.selecting => {
                self.equip_selected_and_commit(w, cx)?;
                Ok(Act::Done)
            }
            gui_menu::EV_UP | gui_menu::EV_DOWN if self.selecting => {
                let prev = gui_menu::selected(w, self.items.list)?.map(|(i, _)| i).or(self.hot);
                w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.p.panel, &[event, 1])?;
                w.reset_scratch();
                let mut cur = gui_menu::selected(w, self.items.list)?.map(|(i, _)| i);
                // Guarantee D-Pad / Left-Stick Up & Down step cleanly onto row 0 ("None") and
                // every candidate row even when the panel's own handler leaves selection unchanged.
                if cur == prev && !self.items.shown.is_empty() {
                    let max_idx = self.items.shown.len() - 1;
                    let from = prev.unwrap_or(0);
                    let next = if event == gui_menu::EV_UP {
                        from.saturating_sub(1)
                    } else {
                        (from + 1).min(max_idx)
                    };
                    if next != from {
                        gui_menu::select(w, self.items.list, next as i32)?;
                        cur = Some(next);
                    }
                }
                if let Some(i) = cur {
                    if prev != Some(i)
                        && let Some(old) = prev
                    {
                        entry_left(w, cx.runner, &mut self.items, old)?;
                    }
                    self.hot = Some(i);
                    self.last_row_click = None;
                    if let Some(e) = self.items.shown.get(i).cloned() {
                        let _ = self.inspect_entry(w, cx, &e)?;
                    }
                }
                Ok(Act::Done)
            }
            _ => Ok(Act::Pass),
        }
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        if let Some(slot) = self.slot_of(c) {
            if self.slot != slot {
                self.focus_slot(w, cx, slot)?;
            }
            self.start_selecting(w, cx)?;
            return Ok(Act::Done);
        }
        if let Some(i) = self.items.index_of(c) {
            if !self.selecting {
                cx.log.push(format!("equip: a click on entry {i} outside the choosing view: nothing"));
                return Ok(Act::Done);
            }
            let now = std::time::Instant::now();
            let double_click = self
                .last_row_click
                .is_some_and(|(prev, at)| prev == i && now.duration_since(at) <= std::time::Duration::from_millis(450));
            if let Some(old) = self.hot
                && old != i
            {
                entry_left(w, cx.runner, &mut self.items, old)?;
            }
            self.hot = Some(i);
            gui_menu::select(w, self.items.list, i as i32)?;
            if double_click {
                self.last_row_click = None;
                self.equip_selected_and_commit(w, cx)?;
            } else {
                self.last_row_click = Some((i, now));
                if let Some(e) = self.items.shown.get(i).cloned() {
                    let _ = self.inspect_entry(w, cx, &e)?;
                }
                play(w, SND_HOVER)?;
            }
            return Ok(Act::Done);
        }
        let tag = self.p.tag(c).unwrap_or("").to_string();
        match tag.as_str() {
            "BTN_EQUIP" => {
                self.equip_selected_and_commit(w, cx)?;
                Ok(Act::Done)
            }
            "BTN_BACK" => {
                if self.selecting {
                    self.cancel(w, cx)?;
                    Ok(Act::Done)
                } else {
                    Ok(Act::Close)
                }
            }
            "BTN_PREVNPC" => Ok(self.step_member(cx, false)),
            "BTN_NEXTNPC" => Ok(self.step_member(cx, true)),
            "BTN_SWAPWEAPONS" => {
                let before: Vec<String> = [0x10, 0x20, 0x4_0000, 0x8_0000].iter().map(|&b| menu_data::equipped(cx.runner, cx.member, b).map_or("-".to_string(), |i| String::from_utf8_lossy(&menu_data::loc_text(&w.host, &i.localized_name)).into_owned())).collect();
                swap_weapons(cx.runner, cx.member);
                let after: Vec<String> = [0x10, 0x20, 0x4_0000, 0x8_0000].iter().map(|&b| menu_data::equipped(cx.runner, cx.member, b).map_or("-".to_string(), |i| String::from_utf8_lossy(&menu_data::loc_text(&w.host, &i.localized_name)).into_owned())).collect();
                cx.log.push(format!("equip: swap weapons: right/left/right2/left2 {} -> {}", before.join(" / "), after.join(" / ")));
                self.update_slots(w, cx)?;
                let slot = self.slot;
                self.focus_slot(w, cx, slot)?;
                Ok(Act::Done)
            }
            _ => Ok(Act::Done),
        }
    }

    /// Event 0 on a slot button or on an item entry (shows its
    /// examine description without auto-equipping; single click selects, double click or Equip commits).
    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        if let Some(slot) = self.slot_of(c) {
            if !self.selecting && slot != self.slot {
                self.focus_slot(w, cx, slot)?;
            }
            return Ok(());
        }
        if let Some(i) = self.items.index_of(c) {
            if self.hot != Some(i) {
                if let Some(old) = self.hot.replace(i) {
                    entry_left(w, cx.runner, &mut self.items, old)?;
                }
            }
            if self.selecting
                && let Some(e) = self.items.shown.get(i).cloned()
            {
                let _ = self.inspect_entry(w, cx, &e)?;
            }
        } else if c == self.items.list && self.selecting && self.hot.is_none() {
            self.hot = gui_menu::selected(w, self.items.list)?.map(|(i, _)| i);
            if let Some(e) = self.hot.and_then(|i| self.items.shown.get(i).cloned()) {
                let _ = self.inspect_entry(w, cx, &e)?;
            }
        }
        let _ = (label::TEXT, listbox::PROTO, by_difference(0));
        Ok(())
    }

    fn left(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        let mut cleared = false;
        if let Some(i) = self.items.index_of(c) {
            entry_left(w, cx.runner, &mut self.items, i)?;
            if self.hot == Some(i) {
                self.hot = None;
                cleared = true;
            }
        } else if c == self.items.list
            && let Some(old) = self.hot.take()
        {
            entry_left(w, cx.runner, &mut self.items, old)?;
            cleared = true;
        }
        if cleared
            && self.selecting
            && let Some((i, _)) = gui_menu::selected(w, self.items.list)?
            && let Some(e) = self.items.shown.get(i).cloned()
        {
            let _ = self.inspect_entry(w, cx, &e)?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::gui_menu::tests::{log, setup_at};
    use crate::gui_menu::{EV_BACK, EV_DOWN, ScreenId};

    /// Slot bitmask store order: left, right, head, arm left, arm right, body, hands, implant
    /// belt (0x400), second left (0x80000), second right (0x40000), then the two copies: a locked
    /// left hand locks the second left and a locked right the second right.
    #[test]
    fn the_locked_slots_follow_the_masks_bits_and_the_hands_lock_their_second_set() {
        assert_eq!(locks_from(0), [false; 11]);
        let l = locks_from(0x20);
        assert!(l[0] && l[9] && !l[1] && !l[10]);
        let r = locks_from(0x10);
        assert!(r[1] && r[10] && !r[0] && !r[9]);
        let body = locks_from(0x2);
        assert_eq!(body.iter().filter(|&&b| b).count(), 1);
        assert!(body[5]);
        let all = locks_from(0x20 | 0x10 | 1 | 0x80 | 0x100 | 2 | 8 | 0x200 | 0x400 | 0x80000 | 0x40000);
        assert!(all.iter().all(|&b| b));
        // Bits that name no slot lock nothing.
        assert_eq!(locks_from(0x4 | 0x40 | 0x800), [false; 11]);
    }

    /// The slot table is the game's, whose index is also :
    /// 0x20 -> 0, 0x10 -> 1, 1 -> 2, 0x80 -> 3, 0x100 -> 4, 2 -> 5, 8 -> 6, 0x200 -> 7, 0x400 -> 8
    /// 0x80000 -> 9, 0x40000 -> 10.
    #[test]
    fn the_slot_indices_match_expected() {
        let from_exe = [(0x20, 0), (0x10, 1), (1, 2), (0x80, 3), (0x100, 4), (2, 5), (8, 6), (0x200, 7), (0x400, 8), (0x80000, 9), (0x40000, 10)];
        for (bit, index) in from_exe {
            assert_eq!(SLOTS[index].0, bit);
        }
    }

    /// The right hand's item on the server.
    fn right(r: &Runner, me: u32) -> Option<u32> {
        menu_data::equipped(r, me, 0x10).map(|i| i.object.id.0)
    }

    /// and the keys of virtual method over 301NAR-party: the slot picked, the arrow keys
    /// put each entry on at once (the right hand's item changes on the server while the choosing view
    /// is up), the cancel (0x28) puts the original back, Equip keeps it.
    #[test]
    fn previewing_puts_the_item_on_and_cancel_puts_it_back() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        let me = menu_data::party(&r)[0];
        let original = right(&r, me).expect("a weapon in the right hand");
        let _ = log(&mut menu);
        assert!(menu.hover_control(&mut w, &mut r, &player, "BTN_INV_WEAP_R").expect("hover"));
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_INV_WEAP_R").expect("click"));
        let l = log(&mut menu);
        assert!(l.contains("equip: choosing for INV_WEAP_R"), "{l}");
        // The arrow keys step down the list: the first entry past the worn one the server takes.
        let mut changed = None;
        for _ in 0..12 {
            menu.input(&mut w, &mut r, &player, EV_DOWN).expect("down");
            if right(&r, me) != Some(original) {
                changed = right(&r, me);
                break;
            }
        }
        let l = log(&mut menu);
        assert!(l.contains("equip: preview "), "{l}");
        let changed = changed.unwrap_or_else(|| panic!("no entry went on: {l}"));
        assert_ne!(changed, original);
        // Cancel: the original is back and the choosing view is over (a second back would close the menu).
        menu.input(&mut w, &mut r, &player, EV_BACK).expect("cancel");
        let l = log(&mut menu);
        assert!(l.contains("equip: put back in INV_WEAP_R"), "{l}");
        assert_eq!(right(&r, me), Some(original), "{l}");
        assert!(menu.is_open(), "the first back only left the choosing view");
        // Again, and this time Equip keeps what was previewed.
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_INV_WEAP_R").expect("click"));
        for _ in 0..12 {
            menu.input(&mut w, &mut r, &player, EV_DOWN).expect("down");
            if right(&r, me) != Some(original) {
                break;
            }
        }
        let kept = right(&r, me);
        assert_ne!(kept, Some(original));
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_EQUIP").expect("equip"));
        let l = log(&mut menu);
        assert!(l.contains("equip: kept in INV_WEAP_R"), "{l}");
        assert_eq!(right(&r, me), kept, "{l}");
    }

    /// : a restricted area refuses every slot with 0xa56a and the
    /// choosing view does not start.
    #[test]
    fn a_restricted_area_refuses_the_choosing_view() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        r.server.area_header.restrict_mode = 1;
        let _ = log(&mut menu);
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_INV_WEAP_R").expect("click"));
        let l = log(&mut menu);
        assert!(l.contains("equip: message: "), "{l}");
        assert!(!l.contains("choosing for"), "{l}");
    }

    /// A creature field the combat code keeps beside its round (tsl-sim's own setter is the crate's).
    fn set_field(r: &mut Runner, id: u32, key: tsl_combat::CreatureField, value: u32) {
        if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(id))) {
            let fields = &mut c.data.combat_round.creature_fields;
            match fields.iter_mut().find(|f| f.0 == key.0) {
                Some(f) => f.1 = value,
                None => fields.push((key.0, value)),
            }
        }
    }

    /// The screen with its own context, over a save, opened for the leader (tests that set state a save can't).
    pub(crate) fn screen_at(save: &str) -> Option<(MemWorld<ResHost>, Runner, crate::gui_dialog::Player, Equip, menu_data::Tables)> {
        let (mut w, r, player, _menu) = setup_at(save, "301nar")?;
        let vt = gui_menu::entry_vtable(&mut w).expect("the entry class");
        let e = Equip::new(&mut w, vt).expect("the screen");
        Some((w, r, player, e, menu_data::Tables::default()))
    }

    pub(crate) fn with_cx<R>(r: &mut Runner, player: &crate::gui_dialog::Player, tables: &mut menu_data::Tables, log: &mut Vec<String>, f: impl FnOnce(&mut Ctx) -> R) -> R {
        let member = menu_data::party(r)[0];
        let (mut requests, mut options) = (Vec::new(), crate::client_options::ClientOptions::default());
        let mut cx = Ctx { runner: r, tables, player, member, log, requests: &mut requests, options: &mut options };
        f(&mut cx)
    }

    #[test]
    fn each_refusal_of_the_slot_pick_matches_expected() {
        let Some((mut w, mut r, player, mut e, mut tables)) = screen_at("__REDEMPTION_TEST_SAVES__/301NAR-party") else { return };
        let mut log = Vec::new();
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.opened(&mut w, cx)).expect("open");
        w.load_gui_sounds(&[true; 12]).expect("sounds");
        let me = menu_data::party(&r)[0];
        let said = |w: &MemWorld<ResHost>, log: &[String], strref: u32| log.iter().any(|l| l == &format!("equip: message: {}", String::from_utf8_lossy(&w.host.talk(strref))));
        // A locked slot (the head, index 2).
        e.slot = 2;
        e.locked[2] = true;
        log.clear();
        w.take_gui_sounds();
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.start_selecting(&mut w, cx)).expect("pick");
        assert!(said(&w, &log, 0x1ea72), "{log:?}");
        assert_eq!(w.take_gui_sounds(), vec![0]);
        assert!(!e.selecting);
        e.locked[2] = false;
        // The body slot (index 5) in a fight: == 1 and == 1.
        e.slot = 5;
        set_field(&mut r, me, tsl_combat::creature_field::IN_COMBAT, 1);
        set_field(&mut r, me, tsl_sim::combat::COMBAT_STATE_BYTE, 1);
        log.clear();
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.start_selecting(&mut w, cx)).expect("pick");
        assert!(said(&w, &log, 0x5e2), "{log:?}");
        assert!(!e.selecting);
        // = 2: the engine compares with 1, so this is no refusal (the list decides).
        set_field(&mut r, me, tsl_combat::creature_field::IN_COMBAT, 2);
        log.clear();
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.start_selecting(&mut w, cx)).expect("pick");
        assert!(!said(&w, &log, 0x5e2), "{log:?}");
        if e.selecting {
            e.stop_selecting(&mut w).expect("stop");
        }
        set_field(&mut r, me, tsl_combat::creature_field::IN_COMBAT, 0);
        // The left hand (index 0) while the right holds a weapon of WeaponSize 4.
        let mut all: Vec<(u32, u32)> = r.server.party.items.iter().map(|i| (i.object.id.0, i.base_item)).collect();
        all.extend(menu_data::creature(&r, me).map(|c| c.equipment.iter().map(|(_, i)| (i.object.id.0, i.base_item)).collect::<Vec<_>>()).unwrap_or_default());
        let large = all.into_iter().find(|&(_, b)| menu_data::base_int(&r, b, "weaponsize") == 4);
        match large {
            Some((id, _)) => {
                e.slot = 0;
                e.stored[S_RIGHT] = id;
                log.clear();
                with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.start_selecting(&mut w, cx)).expect("pick");
                assert!(said(&w, &log, 0xa568), "{log:?}");
                assert!(!e.selecting);
            }
            None => eprintln!("no item of WeaponSize 4 in the party: 0xa568 not reached"),
        }
        // Only None in the list.
        e.slot = 7;
        e.stored[S_RIGHT] = NO_ITEM;
        e.items.set(&mut w, &[EntryItem { id: NO_ITEM, ..EntryItem::default() }]).expect("the list");
        log.clear();
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.start_selecting(&mut w, cx)).expect("pick");
        assert!(said(&w, &log, 0xa569), "{log:?}");
        assert!(!e.selecting);
        // A list with something in it: the view starts, the tutorial is asked for, the member buttons go off.
        e.items.set(&mut w, &[EntryItem { id: NO_ITEM, ..EntryItem::default() }, EntryItem { id: 1, name: b"x".to_vec(), icon: "inone".into(), stack: 1, equipped: false, new: false, mark: 0 }]).expect("the list");
        e.member_buttons = None;
        log.clear();
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.start_selecting(&mut w, cx)).expect("pick");
        assert!(e.selecting, "{log:?}");
        assert!(log.iter().any(|l| l.contains("tutorial 0xb asked")), "{log:?}");
        assert_eq!(e.take_member_buttons(), Some(false));
    }

    /// virtual method's 0x29 where the swap button is up (no member arrows: every module but 003EBO, so 301NAR): the weapons
    /// switched on the server and = 1.0; virtual method keeps BTN_SWAPWEAPONS disabled until the frames' seconds take
    /// it to 0 or below. With member arrows (003EBO) the key does nothing.
    #[test]
    fn the_swap_key_disables_the_swap_button_for_a_second() {
        let Some((mut w, mut r, player, mut e, mut tables)) = screen_at("__REDEMPTION_TEST_SAVES__/301NAR-party") else { return };
        let mut log = Vec::new();
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.opened(&mut w, cx)).expect("open");
        assert!(!e.party_buttons, "301NAR is not 003EBO: the swap button, no member arrows");
        let visible = |w: &mut MemWorld<ResHost>, e: &Equip, tag: &str| w.r32(e.p.get(tag).expect(tag) + control::FLAGS).expect("flags") & control::VISIBLE != 0;
        assert!(visible(&mut w, &e, "BTN_SWAPWEAPONS") && !visible(&mut w, &e, "BTN_NEXTNPC") && !visible(&mut w, &e, "BTN_PREVNPC"));
        e.party_buttons = true;
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.input(&mut w, cx, 0x29)).expect("0x29");
        assert_eq!(e.swap_delay, 0.0, "with member arrows the key does nothing");
        e.party_buttons = false;
        log.clear();
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.input(&mut w, cx, 0x29)).expect("0x29");
        assert!(log.iter().any(|l| l.contains("swap key")), "{log:?}");
        assert_eq!(e.swap_delay, 1.0);
        let swap = e.p.get("BTN_SWAPWEAPONS").expect("BTN_SWAPWEAPONS");
        let enabled = |w: &mut MemWorld<ResHost>| w.r32(swap + control::FLAGS).expect("flags") & control::ENABLED != 0;
        for (dt, on) in [(0.4f32, false), (0.4, false), (0.25, true)] {
            e.tick(dt);
            with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.update(&mut w, cx)).expect("update");
            assert_eq!(enabled(&mut w), on, "after {dt}: delay {}", e.swap_delay);
        }
    }

    /// virtual method's 0x2a outside the choosing view: GUI sound 1 whether or not the screen has member arrows (every module
    /// but 003EBO has none: the menu's own change follows, so the event is passed on there); in the choosing view nothing
    /// plays.
    #[test]
    fn the_member_key_plays_sound_1_with_or_without_arrows() {
        let Some((mut w, mut r, player, mut e, mut tables)) = screen_at("__REDEMPTION_TEST_SAVES__/301NAR-party") else { return };
        let mut log = Vec::new();
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.opened(&mut w, cx)).expect("open");
        w.load_gui_sounds(&[true; 12]).expect("sounds");
        e.party_buttons = false;
        w.take_gui_sounds();
        let act = with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.input(&mut w, cx, gui_menu::EV_NEXT_MEMBER)).expect("0x2a");
        assert_eq!(act, Act::Pass);
        assert_eq!(w.take_gui_sounds(), vec![1]);
        e.selecting = true;
        let act = with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.input(&mut w, cx, gui_menu::EV_NEXT_MEMBER)).expect("0x2a");
        assert_eq!(act, Act::Pass);
        assert!(w.take_gui_sounds().is_empty());
    }

    /// sounds over the save: a hover in the choosing view plays 0, an item put on 10, None put on 0xb
    /// the item the slot held is powered off first (logged). The cancel plays 0.
    #[test]
    fn previews_play_expected_sounds() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        w.load_gui_sounds(&[true; 12]).expect("sounds");
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        let me = menu_data::party(&r)[0];
        let original = right(&r, me).expect("a weapon in the right hand");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_INV_WEAP_R").expect("click"));
        w.take_gui_sounds();
        let _ = log(&mut menu);
        let mut heard = Vec::new();
        for _ in 0..12 {
            menu.input(&mut w, &mut r, &player, EV_DOWN).expect("down");
            heard = w.take_gui_sounds();
            if right(&r, me) != Some(original) {
                break;
            }
        }
        // Hovering in the choosing view must NOT fire equip (10) or unequip (0xb); only commit does.
        assert!(!heard.contains(&10) && !heard.contains(&0xb), "hovering must not play equip sound: {heard:?}");
        let l = log(&mut menu);
        assert!(l.contains(&format!("equip: power item {original:#x} off")), "{l}");
        // Up to None at the top: also silent for equip/unequip until committed.
        let mut none_heard = Vec::new();
        for _ in 0..14 {
            menu.input(&mut w, &mut r, &player, crate::gui_menu::EV_UP).expect("up");
            let s = w.take_gui_sounds();
            if right(&r, me).is_none() {
                none_heard = s;
                break;
            }
        }
        assert!(!none_heard.contains(&10) && !none_heard.contains(&0xb), "hovering None must not play unequip sound: {none_heard:?}");
        menu.input(&mut w, &mut r, &player, EV_BACK).expect("cancel");
        assert_eq!(w.take_gui_sounds().first(), Some(&0));
        assert_eq!(right(&r, me), Some(original));
    }

    /// and : the copy is CopyItem's (the plot flag not copied), and the repository item
    /// CompareItem calls equal to it is equipped; a repository item whose plot flag is set is not equal to its own
    /// copy, so nothing is equipped from it.
    #[test]
    fn a_lost_item_is_found_again_by_compare_item() {
        let Some((mut w, mut r, player, mut e, mut tables)) = screen_at("__REDEMPTION_TEST_SAVES__/301NAR-party") else { return };
        let mut log = Vec::new();
        with_cx(&mut r, &player, &mut tables, &mut log, |cx| e.opened(&mut w, cx)).expect("open");
        let me = menu_data::party(&r)[0];
        // A loose implant (slot 0x200) the leader can wear.
        let implant = r.server.party.items.iter().find(|i| menu_data::equipable_slots(&r, i.base_item) & 0x200 != 0 && menu_data::can_equip(&r, me, i.object.id.0, 0x200).is_some_and(|v| v != 0)).map(|i| i.object.id.0);
        let Some(implant) = implant else {
            eprintln!("no implant the leader can wear: nothing checked");
            return;
        };
        let snap = with_cx(&mut r, &player, &mut tables, &mut log, |cx| Equip::snap_of(cx, implant)).expect("a copy");
        assert_eq!(snap.copy.object.id.0, INVALID);
        // The plot flag set on the original: the copy (plot 0) is not equal to it, nothing goes on.
        let set_plot = |r: &mut Runner, plot: u32| {
            if let Some(i) = r.server.party.items.iter_mut().find(|i| i.object.id.0 == implant) {
                i.object.plot = plot;
            }
        };
        set_plot(&mut r, 1);
        let other_equal = r.server.party.items.iter().any(|i| i.object.id.0 != implant && snap.copy.compare(i) == Some(true));
        let put = with_cx(&mut r, &player, &mut tables, &mut log, |cx| Equip::equip_copy(cx, &snap, 0x200, true));
        assert_eq!(put, other_equal);
        set_plot(&mut r, 0);
        let put = with_cx(&mut r, &player, &mut tables, &mut log, |cx| Equip::equip_copy(cx, &snap, 0x200, true));
        assert!(put);
        assert!(menu_data::equipped(&r, me, 0x200).is_some_and(|i| snap.copy.compare(i) == Some(true)));
    }

    /// UpdateInventory's numbers over the save: the log line says when tsl-combat declines the damage effects (the
    /// range then leaves them out), and says nothing when it answers.
    #[test]
    fn a_declined_damage_effect_is_said() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        let me = menu_data::party(&r)[0];
        let declined = crate::equip_damage::effects_declined(&mut r, me, false);
        let l = log(&mut menu);
        let line = l.lines().find(|x| x.contains(" wears ")).unwrap_or_else(|| panic!("{l}"));
        assert_eq!(line.contains("damage effects declined by tsl-combat"), declined, "{line}");
    }

    /// : the description label's height is the text's times GUI scale, truncated (`fild`
    /// `fmul`, `_ftol`): 1.0 up to a 2045-pixel-wide GUI, 1.5 from 2046.
    #[test]
    fn the_preview_description_height_takes_the_gui_scale() {
        let Some((mut w, _r, _player, e, _tables)) = screen_at("__REDEMPTION_TEST_SAVES__/301NAR-party") else { return };
        let height = |w: &mut MemWorld<ResHost>| w.ri32(e.desc.label + 0x10).expect("height");
        e.desc.set_with(&mut w, b"Three words here", None).expect("set");
        let plain = height(&mut w);
        e.desc.set_with(&mut w, b"Three words here", Some(1.5)).expect("set");
        assert_eq!(height(&mut w), (f64::from(plain) * 1.5) as i32);
        assert_eq!((tsl_render::gui_areatrans::scale(1280), tsl_render::gui_areatrans::scale(2045), tsl_render::gui_areatrans::scale(2046)), (1.0, 1.0, 1.5));
    }

    /// and tail: a creature not in combat, or one in combat whose round has no
    /// engaged target, gets no attack actions.
    #[test]
    fn the_attack_is_resumed_only_in_a_fight_with_a_target() {
        let Some((_w, mut r, _player, _menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        let me = menu_data::party(&r)[0];
        assert_eq!(resume_attack(&mut r, me), None);
        set_field(&mut r, me, tsl_combat::creature_field::IN_COMBAT, 1);
        assert_eq!(resume_attack(&mut r, me), None, "no round target");
    }

    /// : LBL_DEF is GetArmorClass, plus the WIS modifier for a creature that knows power 0xb3 and wears
    /// no body armour (or armour of BaseAC 0).
    #[test]
    fn the_defense_adds_wis_for_power_0xb3_without_armour() {
        let Some((_w, mut r, _player, _menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        let me = menu_data::party(&r)[0];
        let ac = menu_data::defense(&mut r, me).expect("the armour class");
        let wis = menu_data::sheet(&mut r, me).expect("the sheet").abilities[4].0;
        let bonus = (wis / 2 - 5).max(0);
        let body = menu_data::equipped(&r, me, 0x2).map(|i| menu_data::base_int(&r, i.base_item, "baseac"));
        let set = |r: &mut Runner, on: bool| {
            if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(me))) {
                c.data.stats.rules.classes[0].known[0].retain(|&s| s != 0xb3);
                if on {
                    c.data.stats.rules.classes[0].known[0].push(0xb3);
                }
            }
        };
        set(&mut r, false);
        assert_eq!(menu_data::defense_shown(&mut r, me), Some(ac), "no power 0xb3: the armour class alone");
        set(&mut r, true);
        let expected = if body.is_none_or(|b| b == 0) { ac + bonus } else { ac };
        assert_eq!(menu_data::defense_shown(&mut r, me), Some(expected), "WIS {wis}, body {body:?}");
    }

    /// UpdateInventory's case chain: a two-handed weapon in the right hand fills the right pair
    /// with the off hand clear and the left pair computed with the off hand set (the loop steps back
    /// and runs the slot twice).
    #[test]
    fn a_two_handed_weapon_fills_both_pairs() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        let me = menu_data::party(&r)[0];
        let two = menu_data::loose_items(&r, me).into_iter().find(|i| menu_data::base_int(&r, i.base_item, "weaponwield") == 3 && menu_data::can_equip(&r, me, i.object.id.0, 0x10).is_some_and(|v| v != 0)).map(|i| i.object.id.0);
        let Some(two) = two else {
            for it in menu_data::loose_items(&r, me) {
                eprintln!("item base {} wield {} can_equip {:?}", it.base_item, menu_data::base_int(&r, it.base_item, "weaponwield"), menu_data::can_equip(&r, me, it.object.id.0, 0x10));
            }
            eprintln!("no two-handed weapon Meetra can equip in this save: nothing checked");
            return;
        };
        assert!(equip(&mut r, me, two, 0x10));
        menu.frame(&mut w, &mut r, &player).expect("frame");
        let text = |range: Option<(i32, i32)>| range.map(|(lo, hi)| format!("{lo}-{hi}")).unwrap_or_default();
        let main = text(crate::equip_damage::for_creature(&mut r, me, Some(two), false, true));
        let off = text(crate::equip_damage::for_creature(&mut r, me, Some(two), true, true));
        let mut label = |tag: &str| {
            let c = menu.controls().iter().find(|t| t.0 == tag).map(|t| t.2).expect(tag);
            crate::gui_menu::text_of(&mut w, tsl_gui::snapshot::Class::Label, c)
        };
        assert_eq!(label("LBL_ATKR"), main, "right pair");
        assert_eq!(label("LBL_ATKL"), off, "left pair");
    }

    /// / : the steps over the NPCs, twelve at most; forward ends at the player
    /// character past 11, back goes from the player to 11 and down; an absent NPC is skipped; with none
    /// present the index stays where the twelve steps left it.
    #[test]
    fn the_member_arrows_step_over_the_present_npcs() {
        let present = |set: &'static [i32]| move |n: i32| set.contains(&n);
        let p = present(&[0, 4, 7]);
        assert_eq!(cycle(-1, true, &p), (0, true));
        assert_eq!(cycle(0, true, &p), (4, true));
        assert_eq!(cycle(4, true, &p), (7, true));
        assert_eq!(cycle(7, true, &p), (-1, true), "past 11 the player character");
        assert_eq!(cycle(-1, false, &p), (7, true), "back from the player: 11 downward");
        assert_eq!(cycle(7, false, &p), (4, true));
        assert_eq!(cycle(0, false, &p), (-1, true));
        let none = present(&[]);
        assert_eq!(cycle(-1, true, &none), (11, false), "twelve steps: 0..11 and no one: the index stays at 11");
        assert_eq!(cycle(-1, false, &none), (0, false), "back: -2 becomes 11, then 11 steps down to 0 in the twelve");
    }

    /// The member arrows on 301NAR-party: BTN_NEXTNPC walks the present NPCs of the party in NPC order
    /// and back to the player character, as `cycle` says.
    #[test]
    fn the_next_arrow_walks_the_party_in_npc_order() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        let leader = menu_data::party(&r)[0];
        let mut expected = vec![gui_menu::member_name(&mut r, leader)];
        let mut npc = -1;
        loop {
            let (n, found) = cycle(npc, true, &|n| menu_data::npc_flags(&r, n).0 && npc_in_area(&r, n).is_some());
            assert!(found);
            npc = n;
            let id = if n == -1 { leader } else { npc_in_area(&r, n).expect("present") };
            expected.push(gui_menu::member_name(&mut r, id));
            if n == -1 {
                break;
            }
        }
        assert!(expected.len() >= 3, "{expected:?}");
        let mut seen = vec![menu_member_name(&mut menu, &mut r)];
        for _ in 1..expected.len() {
            assert!(menu.click_control(&mut w, &mut r, &player, "BTN_NEXTNPC").expect("click"));
            seen.push(menu_member_name(&mut menu, &mut r));
        }
        assert_eq!(seen, expected);
    }

    fn menu_member_name(menu: &mut crate::gui_menu::InGameMenu, r: &mut Runner) -> String {
        let id = menu.member_id(r);
        gui_menu::member_name(r, id)
    }

    /// (the item entries' event 1, the entry stops being active): an item flagged new
    /// loses the flag on the server and the entry shows it again, not new.
    #[test]
    fn leaving_a_new_items_entry_clears_its_flag() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        let _ = (&player, &mut menu);
        let vt = gui_menu::entry_vtable(&mut w).expect("the entry class");
        let mut e = Equip::new(&mut w, vt).expect("the screen");
        let item = r.server.party.items.first_mut().expect("a party item");
        item.flags |= tsl_world::item::flags::NEW;
        let id = item.object.id.0;
        let shown = [EntryItem { id: NO_ITEM, ..EntryItem::default() }, EntryItem { id, name: b"thing".to_vec(), icon: "inone".into(), stack: 1, equipped: false, new: true, mark: 0 }];
        e.items.set(&mut w, &shown).expect("entries");
        entry_left(&mut w, &mut r, &mut e.items, 0).expect("the None entry");
        assert!(e.items.shown[1].new, "None has no flag to clear");
        entry_left(&mut w, &mut r, &mut e.items, 1).expect("the item's entry");
        assert!(!e.items.shown[1].new);
        assert_eq!(r.server.party.items.iter().find(|i| i.object.id.0 == id).map(|i| i.flags & tsl_world::item::flags::NEW), Some(0));
        let entry_ctrl = e.items.entries[1];
        let colour = |w: &mut MemWorld<ResHost>, at: u32| [0, 4, 8].map(|k| w.rf32(at + k).expect("colour"));
        assert_eq!(colour(&mut w, entry_ctrl + tsl_gui::obj::button::BORDER + tsl_gui::obj::border::COLOR), gui_menu::DARK);
        assert_eq!(colour(&mut w, entry_ctrl + tsl_gui::obj::button::HILIGHT + tsl_gui::obj::border::COLOR), gui_menu::HIGHLIGHT);
    }

    /// Hovering an item row in the choosing view updates LB_DESC without equipping; a single click
    /// selects it without equipping; a double click equips and commits the choosing view.
    #[test]
    fn hover_shows_info_and_double_click_equips() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        let me = menu_data::party(&r)[0];
        let original = right(&r, me).expect("a weapon in the right hand");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_INV_WEAP_R").expect("click"));
        let l = log(&mut menu);
        assert!(l.contains("equip: choosing for INV_WEAP_R"), "{l}");
        let list = menu.controls().iter().find(|t| t.0 == "LB_ITEMS").map(|t| t.2).expect("LB_ITEMS");
        let desc = menu.controls().iter().find(|t| t.0 == "LB_DESC").map(|t| t.2).expect("LB_DESC");
        let desc_text = |w: &mut MemWorld<ResHost>| -> String {
            let proto = w.r32(desc + listbox::PROTO).expect("proto");
            if proto == 0 {
                return String::new();
            }
            gui_menu::text_of(w, tsl_gui::snapshot::Class::Label, proto)
        };
        let initial_desc = desc_text(&mut w);
        let (top, count) = (w.ri16(list + listbox::TOP).expect("top") as i32, w.ri32(list + listbox::ITEM_COUNT).expect("count"));
        let visible = w.ri16(list + listbox::VISIBLE).expect("visible") as i32;
        let inner = w.rext(list + listbox::INNER).expect("inner");
        let items = w.r32(list + listbox::ITEMS).expect("items");
        let mut hovered_desc_changed = false;
        let mut target_point = None;
        for i in top..(top + visible).min(count) {
            let entry = w.r32(items + 4 * i as u32).expect("entry");
            let e = w.rext(entry + control::EXTENT).expect("extent");
            let x = inner.left + e.left + e.width / 2;
            let y = inner.top + e.top + e.height / 2;
            let m = w.manager;
            w.take_events();
            w.tcall(crate::gui::F_MOUSE_MOVE, m, &[x as u32, y as u32]).expect("mouse");
            w.reset_scratch();
            let events = w.take_events();
            menu.mouse_moved_with(&mut w, &mut r, &player, events).expect("hover");
            assert_eq!(right(&r, me), Some(original), "hovering must not auto-equip");
            let d = desc_text(&mut w);
            if d != initial_desc {
                hovered_desc_changed = true;
                target_point = Some((x, y));
                break;
            }
        }
        assert!(hovered_desc_changed && target_point.is_some(), "hovering another row must update LB_DESC");
        // Single click selects without equipping.
        menu.click(&mut w, &mut r, &player, true).expect("down 1");
        menu.click(&mut w, &mut r, &player, false).expect("up 1");
        assert_eq!(right(&r, me), Some(original), "single click must not equip yet");
        // Double click equips and commits the choosing view.
        menu.click(&mut w, &mut r, &player, true).expect("down 2");
        menu.click(&mut w, &mut r, &player, false).expect("up 2");
        let l = log(&mut menu);
        assert!(l.contains("equip: kept in INV_WEAP_R"), "double click equips and commits: {l}");
        assert_ne!(right(&r, me), Some(original), "double click must equip the selected row");
        // The choosing view is over: the back key now closes the menu instead of putting the original back.
        let worn = right(&r, me);
        menu.input(&mut w, &mut r, &player, EV_BACK).expect("back");
        let l = log(&mut menu);
        assert!(!l.contains("equip: put back"), "{l}");
        assert_eq!(right(&r, me), worn);
    }

    #[test]
    fn equip_update_skips_unchanged_frames_and_refreshes_on_weapon_change() {
        let Some((mut w, mut r, player, _menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        let vt = gui_menu::entry_vtable(&mut w).expect("the entry class");
        let mut e = Equip::new(&mut w, vt).expect("the screen");
        let me = menu_data::party(&r)[0];
        let mut tables = crate::menu_data::Tables::default();
        let mut log = Vec::new();
        let mut requests = Vec::new();
        let mut options = crate::client_options::ClientOptions::default();
        {
            let mut cx = Ctx { runner: &mut r, tables: &mut tables, player: &player, member: me, log: &mut log, requests: &mut requests, options: &mut options };
            e.opened(&mut w, &mut cx).expect("open");
            assert_eq!(e.slot_updates, 1);
            for _ in 0..10 {
                e.update(&mut w, &mut cx).expect("idle update");
            }
            assert_eq!(e.slot_updates, 1, "unchanged frames must skip redundant update_slots");
        }
        if let Some(worn) = menu_data::equipped(&r, me, 0x10).map(|i| i.object.id.0) {
            unequip_with(&mut r, me, worn, true);
            let mut cx = Ctx { runner: &mut r, tables: &mut tables, player: &player, member: me, log: &mut log, requests: &mut requests, options: &mut options };
            e.update(&mut w, &mut cx).expect("changed update");
            assert_eq!(e.slot_updates, 2, "equipment change must immediately refresh update_slots");
        }
    }

    /// Regression for `#166`: equipping a Bowcaster (e.g. `1d10 + 1` = `2-11` via Bowcaster
    /// `DAMAGE_INCREASE` item property) in Weapon Set 1 (`0x10`) MUST NEVER bleed its damage
    /// bonus onto bare fists (`None` / Weapon Set 2 `0x40000`) or linger after swapping/unequipping!
    #[test]
    fn bowcaster_damage_never_leaks_onto_bare_fists() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        let me = menu_data::party(&r)[0];

        // Clear both weapon sets first so we measure baseline authentic bare-fist damage.
        for bit in [0x10u32, 0x20, 0x4_0000, 0x8_0000] {
            if let Some(worn) = menu_data::equipped(&r, me, bit).map(|i| i.object.id.0) {
                unequip_with(&mut r, me, worn, true);
            }
        }
        // Clear any stray weapon-slot effects & set STR=10 (+0) with zero unarmed feats so bare fists = 1-4.
        if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(me))) {
            c.data.stats.abilities[0] = 10;
            c.data.stats.rules.ability_modifiers[0] = 0;
            c.data.stats.rules.feats.retain(|f| !(0xd1..=0xdb).contains(f));
            c.data.stats.rules.bonus_feats.retain(|f| !(0xd1..=0xdb).contains(f));
            c.data.effects.retain(|e| !matches!(e.kind, 13 | 14));
        }
        let baseline_fists = crate::equip_damage::for_creature(&mut r, me, None, false, true).expect("baseline fists");
        assert_eq!(baseline_fists, (1, 4), "bare fists at STR 10 with no unarmed feats must be 1-4");

        // Find the Bowcaster base item row (`baseitems.2da` row with `NumDice=1, DieToRoll=10, RangedWeapon>0`,
        // typically row 19 = Wookiee_Bowcaster).
        let bowcaster_base = (0..120u32)
            .find(|&b| {
                menu_data::base_int(&r, b, "rangedweapon") > 0
                    && menu_data::base_int(&r, b, "numdice") == 1
                    && menu_data::base_int(&r, b, "dietoroll") == 10
            })
            .unwrap_or(19);
        let bow_id = 0x7f00_b0c1u32;
        let mut bow = tsl_world::Item::new(tsl_world::ObjectId(bow_id));
        bow.base_item = bowcaster_base;
        bow.object.tag = b"w_bowcst_001".to_vec();
        // Put the Bowcaster in SLOT_RIGHT (0x10) AND attach its +1 physical DAMAGE_INCREASE effect
        // (`kind = 13`, `ints = [1 (+1), 1 (bludgeoning/physical), 6 (any race), 0, 0, 1 (attack_kind::MAIN)]`)
        // so the Bowcaster does `2-11` (`1d10 + 1`).
        let mut bow_data = tsl_world::effects::GameEffect::new(990_001, 1);
        bow_data.kind = 13;
        bow_data.subtype = 3; // DURATION_EQUIPPED
        bow_data.creator = bow_id;
        bow_data.ints = Some(vec![1, 1, 6, 0, 0, 1, 0, 0]);
        let bow_eff = tsl_world::effects::Effect { key: tsl_world::effects::new_key(), data: bow_data };
        // Also attach a +2 Unarmed Gloves effect (`int[5] = 7`, `attack_kind::UNARMED`) from another creator
        // to prove bare fists STILL receive authentic unarmed glove bonuses while rejecting Bowcaster bonuses!
        let mut glove_data = tsl_world::effects::GameEffect::new(990_002, 1);
        glove_data.kind = 13;
        glove_data.subtype = 3;
        glove_data.creator = 0x7f00_9999;
        glove_data.ints = Some(vec![2, 1, 6, 0, 0, 7, 0, 0]);
        let glove_eff = tsl_world::effects::Effect { key: tsl_world::effects::new_key(), data: glove_data };
        if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(me))) {
            c.data.equipment.push((0x10, bow));
            c.data.effects.push(bow_eff);
            c.data.effects.push(glove_eff);
            c.data.effects.sort_by_key(|e| e.kind);
            let first_dmg = c.data.effects.iter().position(|e| e.kind >= 13).unwrap_or(c.data.effects.len()) as u16;
            c.data.stats.rules.effect_ptrs[1] = first_dmg;
        }

        // 1. Bowcaster itself computes `2-11` (`1d10 + 1`), NOT pulling in unarmed gloves!
        let bow_dmg = crate::equip_damage::for_creature(&mut r, me, Some(bow_id), false, true).expect("bowcaster dmg");
        assert_eq!(bow_dmg, (2, 11), "Bowcaster (1d10 + 1) must compute 2-11");

        // 2. Bare fists (`None`, e.g. Weapon Set 2 right hand) while Bowcaster sits in Set 1
        // MUST compute authentic unarmed damage (`1-4 + 2` gloves = `3-6`), NEVER Bowcaster's `2-11`!
        let fist_dmg = crate::equip_damage::for_creature(&mut r, me, None, false, true).expect("fist dmg");
        assert_eq!(fist_dmg, (3, 6), "bare fists must be 1d4 + unarmed gloves (3-6), NEVER Bowcaster's 2-11");
        assert_ne!(fist_dmg, bow_dmg);

        // 3. Open Equip screen -> Weapon Set 1 shows `2-11`, then swap weapons (`BTN_SWAPWEAPONS`)
        // to empty Weapon Set 2 -> `LBL_ATKR` immediately switches to authentic bare-fist damage `3-6`!
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open equip");
        let read_lbl = |w: &mut MemWorld<ResHost>, menu: &crate::gui_menu::InGameMenu, tag: &str| {
            let c = menu.controls().iter().find(|t| t.0 == tag).map(|t| t.2).expect(tag);
            crate::gui_menu::text_of(w, tsl_gui::snapshot::Class::Label, c)
        };
        assert_eq!(read_lbl(&mut w, &menu, "LBL_ATKR"), "2-11");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_SWAPWEAPONS").expect("swap"));
        assert_eq!(
            read_lbl(&mut w, &menu, "LBL_ATKR"),
            "3-6",
            "swapping from Bowcaster to bare fists must display authentic unarmed damage (3-6), never 2-11"
        );
    }

    /// Regression for Entry #103 #1 (Cannot Unequip Gear):
    /// 1. A worn item carrying a stale `possessor` (from saves or cross-module transfers) must
    ///    still unequip cleanly via `unequip_with` and return to party inventory.
    /// 2. In the Equip choosing view, stepping Up to row 0 ("None") and pressing Gamepad `A`
    ///    (`EV_ACCEPT`) or clicking `BTN_EQUIP` must unequip the worn item cleanly.
    #[test]
    fn unequip_to_none_works_with_stale_possessor_via_pad_and_button() {
        let Some((mut w, mut r, player, mut menu)) = setup_at("__REDEMPTION_TEST_SAVES__/301NAR-party", "301nar") else { return };
        menu.open(&mut w, &mut r, &player, Some(ScreenId::Equip)).expect("open");
        let me = menu_data::party(&r)[0];
        let worn_id = right(&r, me).expect("right-hand weapon equipped");

        // Corrupt the worn item's possessor to a stale pre-transition ObjectId (not INVALID and not `me`),
        // which previously caused `tsl_items::equip::run_unequip` to silently cancel unequipping!
        if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(me)))
            && let Some((_, it)) = c.data.equipment.iter_mut().find(|(_, i)| i.object.id.0 == worn_id)
        {
            it.possessor = tsl_world::ObjectId(0x0000_9999);
        }

        // Open right-hand slot choosing view -> starts on row 1 (worn item), step Up to row 0 ("None"),
        // then press EV_ACCEPT (Gamepad A / Enter) to unequip!
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_INV_WEAP_R").expect("click slot"));
        menu.input(&mut w, &mut r, &player, crate::gui_menu::EV_UP).expect("up to None");
        menu.input(&mut w, &mut r, &player, crate::gui_menu::EV_ACCEPT).expect("accept None");
        assert_eq!(
            right(&r, me),
            None,
            "selecting None and pressing EV_ACCEPT must unequip worn gear even with stale possessor"
        );
        assert!(
            r.server.party.items.iter().any(|i| i.object.id.0 == worn_id),
            "unequipped item must return to party inventory"
        );

        // Re-equip the weapon, corrupt possessor again, and verify clicking row 0 + BTN_EQUIP also unequips!
        assert!(equip(&mut r, me, worn_id, 0x10));
        if let Some(tsl_sim::area::Thing::Creature(c)) = r.server.area.as_mut().and_then(|a| a.objects.get_mut(&tsl_world::ObjectId(me)))
            && let Some((_, it)) = c.data.equipment.iter_mut().find(|(_, i)| i.object.id.0 == worn_id)
        {
            it.possessor = tsl_world::ObjectId(0);
        }
        menu.frame(&mut w, &mut r, &player).expect("refresh");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_INV_WEAP_R").expect("click slot 2"));
        menu.input(&mut w, &mut r, &player, crate::gui_menu::EV_UP).expect("up to None 2");
        assert!(menu.click_control(&mut w, &mut r, &player, "BTN_EQUIP").expect("click BTN_EQUIP"));
        assert_eq!(right(&r, me), None, "clicking BTN_EQUIP on None must unequip worn gear");
    }
}
