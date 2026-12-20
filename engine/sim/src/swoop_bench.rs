//! The swoop bike bench's server side: CSWGuiSwoopUpgrade as the single-player client
//! drives the server's items, over swoopupgrade.2da (`group`, `template`, `level`, `desc_strref`) and the party
//! table's three swoop words (PT_SWOOP1-3: the 2DA row fitted in each slot; tsl-formats names them
//! `swoop_times`, which is what SWMG_GetSwoopUpgrade's callers read them as). The screen is
//! render/src/gui_swoop_upgrade.rs; this file is its state and rules, offset for offset with the engine:
//!
//! - `Session::open` is virtual method: each row with a level takes the first empty slot of its group; a
//! slot whose party word is that row gets an item made from the row's template (`installed`), the others are
//! bright when the party holds the row's template item, dim when not
//! - `candidates` is list for a slot (the category is always 0: the constructor stores 0 at
//! and nothing writes it, so the lightsaber layout's branches are never reached)
//! - `choose` is : the occupant back to the repository, the chosen item out of it (one of a stack)
//! the row the item's tag names kept as the slot's `installed` row. the engine leaves `installed` alone when
//! "none" is chosen, so assembling never clears a slot's party word
//! - `assemble` is and `cancel` (what was taken out is added again, what was added
//! is taken out: a stack's count less one, else removed).

use tsl_items::{INVALID, World};
use tsl_world::Item;

use crate::items::SimItems;
use crate::script::Runner;
use crate::workbench::{add_to_party, find_in_party, template_item};

/// One slot: the 2DA group it takes, the icon its empty button shows
/// (the table's resref) and the strref of its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub group: i32,
    pub icon: &'static str,
    pub name: u32,
}

/// The bench's three slots: group 0 the engine, 1 the acceleration, 2 the frame.
pub const SLOTS: [Slot; 3] = [Slot { group: 0, icon: "i_powerc", name: 0xbda9 }, Slot { group: 1, icon: "i_colorc", name: 0xbdaa }, Slot { group: 2, icon: "i_powerc", name: 0xbdab }];

/// One row of swoopupgrade.2da.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub group: i32,
    pub template: Vec<u8>,
    pub level: i32,
    pub desc_strref: i32,
}

#[derive(Clone, Debug, Default)]
pub struct Tables {
    pub rows: Vec<Row>,
}

impl Tables {
    /// swoopupgrade.2da from the server's resources.
    pub fn load(server: &crate::server::Server) -> Tables {
        use tsl_formats::ResType;
        use tsl_world::c2da::C2da;
        let Some(t) = server.resman.read("swoopupgrade", ResType(2017)).ok().flatten().and_then(|b| C2da::load(&b).ok()) else { return Tables::default() };
        let int = |row, col: &[u8]| t.int_entry(row, col).0.unwrap_or(0);
        Tables { rows: (0..t.rows()).map(|row| Row { group: int(row, b"group"), template: t.string_entry(row, b"template").0, level: int(row, b"level"), desc_strref: int(row, b"desc_strref") }).collect() }
    }

    /// The row whose template is `tag` (compared without case), 0 when none is.
    pub fn row_of(&self, tag: &[u8]) -> usize {
        self.rows.iter().position(|r| r.template.eq_ignore_ascii_case(tag)).unwrap_or(0)
    }
}

/// An entry of a slot's list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// The item that goes in: INVALID for "none".
    pub item: u32,
    /// The 2DA row, -1 for "none" and for the item already in the slot.
    pub row: i32,
}

/// The bench's state.
pub struct Session {
    /// : the item fitted in each slot.
    pub items: [Option<Item>; 3],
    /// : the row each slot's entry was last given (virtual method leaves the last row of its group, the
    /// install the chosen entry's).
    pub rows: [i32; 3],
    /// : the row fitted in each slot (0 for none), what assembling writes to the party table.
    pub installed: [u32; 3],
    /// A slot's button alpha: 1.0 bright, 0.25 dim (the GUI's own until a row of its group says).
    pub alpha: [f32; 3],
    /// + 8 * slot: the lower-case template of the last row of the slot's group virtual method visited (the
    /// tag counts the party's stock by).
    pub tags: [Vec<u8>; 3],
    /// : items the session added to the repository (an occupant put back): Back removes them.
    returned: Vec<u32>,
    /// : items the session took out of the repository: Back adds them again.
    taken: Vec<Item>,
}

impl Session {
    /// CSWGuiSwoopUpgrade::virtual method.
    pub fn open(r: &mut Runner, tables: &Tables) -> Session {
        let mut s = Session { items: Default::default(), rows: [0; 3], installed: [0; 3], alpha: [1.0; 3], tags: Default::default(), returned: Vec::new(), taken: Vec::new() };
        let fitted: [u32; 3] = std::array::from_fn(|i| r.server.party.table.as_ref().map_or(0, |t| t.swoop_times[i] as u32));
        for (idx, row) in tables.rows.iter().enumerate() {
            let slot = (0..SLOTS.len()).find(|&i| row.level != 0 && s.items[i].is_none() && row.group == SLOTS[i].group);
            let Some(slot) = slot else { continue };
            let tag = row.template.to_ascii_lowercase();
            s.alpha[slot] = 1.0;
            s.tags[slot] = tag.clone();
            s.rows[slot] = idx as i32;
            if fitted[slot] == idx as u32 {
                let mut w = SimItems::new(r);
                s.items[slot] = template_item(&mut w, &row.template);
                s.installed[slot] = idx as u32;
            } else if find_in_party(r, &tag).is_none() {
                s.alpha[slot] = 0.25;
            }
        }
        for i in 0..SLOTS.len() {
            if s.items[i].is_some() {
                s.alpha[i] = 1.0;
            }
        }
        s
    }

    /// (category 0) for `slot`: "none", the fitted item (row -1), then each row of the slot's
    /// group whose template item the party holds, unless that row is the fitted row of the slot or of the
    /// slot the engine pairs it with (0 for slots 1 and 2, 2 for slot 0) while that slot holds an item.
    pub fn candidates(&self, r: &Runner, slot: usize, tables: &Tables) -> Vec<Candidate> {
        let mut out = vec![Candidate { item: INVALID, row: -1 }];
        if let Some(have) = &self.items[slot] {
            out.push(Candidate { item: have.object.id.0, row: -1 });
        }
        let pair = if slot != 0 { 0 } else { 2 };
        for (idx, row) in tables.rows.iter().enumerate() {
            if row.group != slot as i32 {
                continue;
            }
            let Some(id) = find_in_party(r, &row.template.to_ascii_lowercase()) else { continue };
            let idx = idx as i32;
            if (self.items[pair].is_none() || idx != self.rows[pair]) && (self.items[slot].is_none() || idx != self.rows[slot]) {
                out.push(Candidate { item: id, row: idx });
            }
        }
        out
    }

    /// on an entry of `slot`'s list. False for the entry of the item already in the slot.
    pub fn choose(&mut self, r: &mut Runner, slot: usize, cand: &Candidate, tables: &Tables) -> bool {
        if cand.row == -1 && cand.item != INVALID {
            return false;
        }
        let mut w = SimItems::new(r);
        if let Some(old) = self.items[slot].take() {
            let id = old.object.id.0;
            let known = self.taken.iter().position(|t| t.object.id.0 == id);
            w.adopt(old);
            add_to_party(&mut w, id);
            match known {
                None => self.returned.push(id),
                Some(at) => {
                    self.taken.remove(at);
                }
            }
        }
        if cand.item != INVALID
            && let Some(picked) = w.release_party_item(cand.item)
        {
            let id = picked.object.id.0;
            match self.returned.iter().position(|t| *t == id) {
                None => self.taken.push(picked.clone()),
                Some(at) => {
                    self.returned.remove(at);
                }
            }
            self.installed[slot] = tables.row_of(&picked.object.tag) as u32;
            self.items[slot] = Some(picked);
            self.rows[slot] = cand.row;
        }
        true
    }

    /// : each slot's non-zero `installed` row goes to the party table's word. The items stay as the
    /// session left them.
    pub fn assemble(self, r: &mut Runner) {
        if let Some(t) = r.server.party.table.as_mut() {
            for (i, row) in self.installed.iter().enumerate() {
                if *row != 0 {
                    t.swoop_times[i] = i64::from(*row);
                }
            }
        }
    }

    /// (Back from the slot view): what was taken out is added again, what was added is taken out.
    pub fn cancel(mut self, r: &mut Runner) {
        let mut w = SimItems::new(r);
        for item in std::mem::take(&mut self.taken) {
            let id = item.object.id.0;
            // An item the session fitted is added again, and the slot that held it forgets it.
            for slot in self.items.iter_mut() {
                if slot.as_ref().is_some_and(|i| i.object.id.0 == id) {
                    *slot = None;
                }
            }
            w.adopt(item);
            add_to_party(&mut w, id);
        }
        for id in std::mem::take(&mut self.returned) {
            let Ok(repo) = w.party_repo() else { continue };
            if w.item_stack(id) < 2 {
                if tsl_items::acquire::remove_from_repository(&mut w, repo, id).unwrap_or(false) {
                    w.delete_item(id);
                }
            } else {
                let stack = w.item_stack(id);
                w.set_item_stack(id, (stack - 1) as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Tables {
        // swoopupgrade.2da's first rows: the base row has no level, then the engines (group 0), the
        // accelerations (group 1) and the frames (group 2).
        let row = |group, template: &str, level| Row { group, template: template.as_bytes().to_vec(), level, desc_strref: 0 };
        Tables { rows: vec![row(0, "g_a_class8001", 0), row(0, "s_e_rlift", 1), row(0, "s_e_incom", 2), row(1, "s_a_sorosub", 1), row(2, "s_f_reinforce", 1)] }
    }

    #[test]
    fn the_slots_are_the_three_groups_of_expected_table() {
        // : (group, icon resref, strref) three times.
        assert_eq!(SLOTS.map(|s| (s.group, s.icon, s.name)), [(0, "i_powerc", 48553), (1, "i_colorc", 48554), (2, "i_powerc", 48555)]);
    }

    #[test]
    fn a_template_is_found_by_its_tag_without_case_and_defaults_to_row_0() {
        let t = rows();
        assert_eq!(t.row_of(b"S_E_INCOM"), 2);
        assert_eq!(t.row_of(b"s_f_reinforce"), 4);
        assert_eq!(t.row_of(b"nothing"), 0);
    }
}
