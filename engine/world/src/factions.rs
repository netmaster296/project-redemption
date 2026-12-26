//! The matrix's getter and setter are tsl-nwscript's `commands::factions` (GetNPCFactionReputation
//! ), which the builtins already run; this module holds the rest of the
//! manager over the same rules. A faction pointer is its index in the list here (`Option<usize>`
//! None for null). What a CSWSFaction's constructor does to the
//! manager is modelled in `register`: the faction is appended, takes its index, and counts as an
//! NPC faction when that index is above 0.
//!
//! Checked by tests/factions.rs: the load CSWSModule::LoadModuleStart makes from every saved
//! REPUTE.fac in <test-saves> (with repute.2da from the install), saved again with
//! two savers, gives the stored FactionList and RepList field for field; the
//! default load (no save) over repute.2da against the 2DA's own cells.

use tsl_nwscript::commands::factions::{self as resolved, Matrix};

use crate::c2da::C2da;
use crate::gff::{Reader, Reads, ResList};
use crate::save::gff::{F, Out, string_data};

/// A CSWSFaction (0x24 bytes) as the manager sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Faction {
    /// : the members (a CExoArrayList of object ids; CSWSFaction's own functions fill it).
    pub members: Vec<u32>,
    /// : its index in the manager's list.
    pub index: i32,
    /// : where GetNextFactionMember goes on from (faction.rs `next_member`).
    pub next: i32,
    /// : the parent faction id (the loaders store -1 or the saved one; the constructor leaves
    /// the allocation's leftovers, 0 here).
    pub parent: u32,
    /// : the name.
    pub name: Vec<u8>,
    /// : "global" (a DWORD; the loaders store 1 or the saved WORD).
    pub global: u32,
}

pub const SLOTS: [&str; 7] = ["neutral", "insane", "friendly_2", "friendly_1", "hostile_1", "hostile_2", "player"];

/// The CFactionManager.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manager {
    pub slots: [Option<usize>; 7],
    /// : the NPC faction count.
    pub count: i32,
    /// : the matrix (None: a null pointer).
    pub reputations: Option<Vec<i32>>,
    /// : the factions (None: a null list pointer; an entry None: a null faction).
    pub factions: Option<Vec<Option<Faction>>>,
}

impl Matrix for Manager {
    fn count(&self) -> i32 {
        self.count
    }

    fn entry(&self, index: i32) -> Option<Option<i32>> {
        let values = self.reputations.as_ref()?;
        Some(usize::try_from(index).ok().and_then(|i| values.get(i)).copied())
    }
}

/// CExoString::CompareNoCase's equality.
fn same(a: &[u8], b: &str) -> bool {
    a.eq_ignore_ascii_case(b.as_bytes())
}

/// The text up to the first NUL.
fn c_text(t: &[u8]) -> Vec<u8> {
    t[..t.iter().position(|&b| b == 0).unwrap_or(t.len())].to_vec()
}

impl Manager {
    /// CFactionManager::CFactionManager: the named slots, count and matrix null, an
    /// empty faction list.
    pub fn new() -> Manager {
        Manager { factions: Some(Vec::new()), ..Manager::default() }
    }

    /// What CSWSFaction's constructor does with the manager: reuses a deleted `None` slot if
    /// present, else appends a new faction and increments the NPC count when index > 0.
    pub fn register(&mut self, mut f: Faction) -> Option<usize> {
        let list = self.factions.as_mut()?;
        if let Some(index) = list.iter().position(Option::is_none) {
            f.index = index as i32;
            list[index] = Some(f);
            return Some(index);
        }
        list.push(None);
        let index = list.len() - 1;
        f.index = index as i32;
        list[index] = Some(f);
        if index > 0 {
            self.count = self.count.wrapping_add(1);
        }
        Some(index)
    }

    /// CFactionManager::GetFaction: the faction at `i` (None: a null one, or `i`
    /// outside the list); outer None where the list pointer is null (the game reads through it).
    pub fn faction(&self, i: i32) -> Option<Option<&Faction>> {
        let list = self.factions.as_ref()?;
        Some(if i < 0 || i as usize >= list.len() { None } else { list[i as usize].as_ref() })
    }

    /// CFactionManager::GetIsNPCFaction: 1..=count.
    pub fn is_npc_faction(&self, f: i32) -> bool {
        f >= 1 && f <= self.count
    }

    /// GetNPCFactionReputation: tsl-nwscript's lift over this matrix.
    pub fn npc_reputation(&self, a: i32, b: i32) -> Option<i32> {
        resolved::npc_reputation(self, a, b)
    }

    /// (the matrix's setter): (a, b) at a * count + b - 1 for 0 < b <= count and
    /// 0 <= a <= count, the value clamped to 0..=100, within the list only.
    pub fn set_reputation(&mut self, a: i32, b: i32, value: i32) {
        let count = self.count;
        if !(0 < b && b <= count && -1 < a && a <= count) {
            return;
        }
        let value = value.clamp(0, 100);
        let index = a.wrapping_mul(count).wrapping_sub(1).wrapping_add(b);
        if let Some(values) = self.reputations.as_mut()
            && index < values.len() as i32
            && index >= 0
        {
            values[index as usize] = value;
        }
    }

    /// ResolveFactionName: a faction named player, hostile_1, friendly_1, hostile_2
    /// friendly_2, neutral or insane (ignoring case, tested in that order) fills that slot.
    pub fn resolve_name(&mut self, name: &[u8], faction: Option<usize>) {
        for slot in ["player", "hostile_1", "friendly_1", "hostile_2", "friendly_2", "neutral", "insane"] {
            if same(name, slot) {
                let at = SLOTS.iter().position(|&s| s == slot).expect("a slot");
                self.slots[at] = faction;
                return;
            }
        }
    }

    pub fn load_factions(&mut self, append: bool, repute: &C2da) -> i32 {
        let rows = repute.rows();
        let mut row = if append { self.factions.as_ref().map_or(0, |l| l.len() as i32) } else { 0 };
        while row < rows {
            let (label, _) = repute.string_entry(row, b"LABEL");
            let f = Faction { name: c_text(&label), global: 1, parent: 0xffff_ffff, ..Faction::default() };
            let at = self.register(f);
            self.resolve_name(&label, at);
            row += 1;
        }
        1
    }

    /// CFactionManager::LoadReputations: a new matrix of (count + 1) * count 100s
    /// (the old one freed), sized exactly; then repute.2da's cells (row 0..=rows, column
    /// 0..columns by index) each read with GetINTEntry and set at (row, column) with the
    /// setter, the cell that isn't found included, after which the load stops. Answers whether
    /// the last read found its cell.
    pub fn load_reputations(&mut self, repute: &C2da) -> i32 {
        let n = (self.count.wrapping_add(1)).wrapping_mul(self.count);
        self.reputations = Some(vec![100; n.max(0) as usize]);
        let (rows, columns) = (repute.rows(), repute.columns());
        let mut ok = true;
        let mut value = 0i32;
        let mut row = 0;
        while ok && row <= rows {
            let mut column = 0;
            while ok && column < columns {
                let (v, found) = repute.int_entry_at(row, column);
                if let Some(v) = v {
                    value = v;
                }
                ok = found;
                self.set_reputation(row, column, value);
                column += 1;
            }
            row += 1;
        }
        ok as i32
    }

    /// CFactionManager::CreateDefaultFactions: seven new factions, into the player
    /// hostile_1, hostile_2, friendly_1, friendly_2, neutral and insane slots in that order (their
    /// names left empty), then a new matrix: 0, then 100 up to (count + 1) * count entries.
    pub fn create_default_factions(&mut self) {
        for slot in ["player", "hostile_1", "hostile_2", "friendly_1", "friendly_2", "neutral", "insane"] {
            let at = self.register(Faction::default());
            self.slots[SLOTS.iter().position(|&s| s == slot).expect("a slot")] = at;
        }
        let n = (self.count.wrapping_add(1)).wrapping_mul(self.count).max(1);
        let mut values = vec![100; n as usize];
        values[0] = 0;
        self.reputations = Some(values);
    }

    pub fn delete_faction(&mut self, i: i32) -> Option<()> {
        let list = self.factions.as_mut()?;
        let slot = list.get_mut(usize::try_from(i).ok()?)?;
        *slot = None;
        Some(())
    }

    pub fn load_factions_from_save<R: Reader>(&mut self, r: &R, list: &ResList, repute: &C2da) -> i32 {
        let n = r.list_count(list) as i32;
        let mut i = 0;
        while i < n {
            let e = r.list_element(list, i as u32);
            let name = e.map_or_else(Vec::new, |e| r.text(e, "FactionName", b"").1);
            let parent = e.map_or(0, |e| r.dword(e, "FactionParentID", 0).1);
            let (found, global) = e.map_or((false, 0), |e| r.word(e, "FactionGlobal", 0));
            let global = if found { global as u32 } else { 1 };
            let at = self.register(Faction { name: c_text(&name), parent, global, ..Faction::default() });
            self.resolve_name(&name, at);
            i += 1;
        }
        let loaded = self.load_factions(true, repute);
        (loaded != 0) as i32
    }

    pub fn load_reputation_list<R: Reader>(&mut self, r: &R, list: &ResList, repute: &C2da) -> i32 {
        self.load_reputations(repute);
        let n = r.list_count(list);
        let mut found = true;
        let mut i = 0u32;
        while found && i <= n {
            let e = r.list_element(list, i);
            let read = |label: &str| e.map_or((false, 0), |e| r.dword(e, label, 0));
            let (_, a) = read("FactionID1");
            let (_, b) = read("FactionID2");
            let (f, v) = read("FactionRep");
            found = f;
            self.set_reputation(a as i32, b as i32, v as i32);
            i += 1;
        }
        found as i32
    }

    pub fn save_factions(&self) -> Option<Vec<Out>> {
        let mut out = Vec::new();
        for i in 0..self.count.wrapping_add(1) {
            let f = self.faction(i)??;
            let mut e = Out::new(i as u32);
            e.push("FactionName", F::Data(crate::gff::STRING, string_data(&f.name)));
            e.push("FactionParentID", F::Value(crate::gff::DWORD, f.parent));
            e.push("FactionGlobal", F::Value(crate::gff::WORD, f.global & 0xffff));
            out.push(e);
        }
        Some(out)
    }

    pub fn save_reputation_list(&self) -> Option<Vec<Out>> {
        let mut out = Vec::new();
        for b in 0..=self.count {
            for a in 0..=self.count {
                let v = self.npc_reputation(a, b)?;
                if v != 100 {
                    let mut e = Out::new(out.len() as u32);
                    e.push("FactionID1", F::Value(crate::gff::DWORD, b as u32));
                    e.push("FactionID2", F::Value(crate::gff::DWORD, a as u32));
                    e.push("FactionRep", F::Value(crate::gff::DWORD, v as u32));
                    out.push(e);
                }
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn default_factions_fill_the_slots_in_game_order() {
        let mut m = Manager::new();
        m.create_default_factions();
        assert_eq!(m.count, 6);
        // player 0, hostile_1 1, hostile_2 2, friendly_1 3, friendly_2 4, neutral 5, insane 6.
        assert_eq!(m.slots, [Some(5), Some(6), Some(4), Some(3), Some(1), Some(2), Some(0)]);
        let r = m.reputations.as_ref().unwrap();
        assert_eq!((r.len(), r[0], r[1], r[41]), (42, 0, 100, 100));
        assert!(m.factions.as_ref().unwrap().iter().all(|f| f.as_ref().unwrap().name.is_empty()));
    }

    #[test]
    fn the_setter_clamps_and_checks_its_range() {
        let mut m = Manager::new();
        m.create_default_factions();
        m.set_reputation(2, 3, 250);
        assert_eq!(m.reputations.as_ref().unwrap()[2 * 6 + 3 - 1], 100);
        m.set_reputation(2, 3, -5);
        assert_eq!(m.npc_reputation(3, 2), Some(0));
        let before = m.reputations.clone();
        m.set_reputation(2, 0, 7);
        m.set_reputation(7, 1, 7);
        assert_eq!(m.reputations, before);
        assert!(!m.is_npc_faction(0) && m.is_npc_faction(6) && !m.is_npc_faction(7));
    }

    #[test]
    fn names_resolve_ignoring_case_and_deletes_clear() {
        let mut m = Manager::new();
        let at = m.register(Faction { name: b"Hostile_1".to_vec(), ..Faction::default() });
        m.resolve_name(b"HOSTILE_1", at);
        assert_eq!(m.slots[4], Some(0));
        assert_eq!(m.count, 0, "faction 0 isn't an NPC faction");
        m.register(Faction::default());
        assert_eq!(m.count, 1);
        m.delete_faction(1);
        assert_eq!(m.faction(1), Some(None));
        assert_eq!(m.faction(-1), Some(None));
    }
}
