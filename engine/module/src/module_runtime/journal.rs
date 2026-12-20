//! - CSWSModule::GetWorldJournalIndexUnique: 1, raised past every index entry's
//! (bit 0 clear), the search starting over after each raise.

use super::Unknown;

/// An entry (the strings as text).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub name: Vec<u8>,
    pub text: Vec<u8>,
    pub d10: u32,
    pub d14: u32,
    /// None: the stack's (AddWorldJournalEntry leaves it).
    pub d18: Option<u32>,
    pub d1c: u32,
    /// Bit 0 : the entry names a string ref.
    pub strref: bool,
}

/// The journal and the players, as these functions use them.
pub trait Journal {
    fn count(&self) -> i32;
    /// Entry i (None where it can't be known: the slot past the last, for a host that doesn't
    /// hold the array's memory).
    fn entry(&self, i: i32) -> Option<Entry>;
    /// CExoArrayList<CWorldJournalEntry>::Add of the entry's copy.
    fn add(&mut self, e: Entry);
    /// : the entry removed.
    fn remove_at(&mut self, i: i32);
    /// : every entry gone.
    fn clear(&mut self);
    /// CServerExoApp::GetSWSMessage answering a message object.
    fn has_message(&self) -> bool;
    /// The players of GetPlayerList with a game object.
    fn players(&mut self) -> Vec<u32>;
    /// The journal messages: added (an index entry), added (a strref entry), removed (by index),
    /// removed (by strref), cleared.
    fn send(&mut self, player: u32, message: Message);
}

/// What the players are sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Added { index: u32, name: Vec<u8>, text: Vec<u8>, a: u32, b: u32 },
    AddedStrref { strref: u32, b: u32, a: u32, c: u32 },
    Removed(u32),
    RemovedStrref(u32),
    Cleared,
}

/// CSWSModule::AddWorldJournalEntry(index, name, text, a, b).
pub fn add_world_journal_entry<H: Journal + ?Sized>(h: &mut H, index: u32, name: &[u8], text: &[u8], a: u32, b: u32) {
    let message = h.has_message();
    h.add(Entry { name: name.to_vec(), text: text.to_vec(), d10: a, d14: b, d18: None, d1c: index, strref: false });
    if message {
        for p in h.players() {
            h.send(p, Message::Added { index, name: name.to_vec(), text: text.to_vec(), a, b });
        }
    }
}

pub fn add_world_journal_entry_strref<H: Journal + ?Sized>(h: &mut H, strref: u32, b: u32, a: u32, c: u32) {
    let message = h.has_message();
    h.add(Entry { name: Vec::new(), text: Vec::new(), d10: a, d14: c, d18: Some(b), d1c: strref, strref: true });
    if message {
        for p in h.players() {
            h.send(p, Message::AddedStrref { strref, b, a, c });
        }
    }
}

/// (`strref` false) / (true): the entry with the argument removed
/// searched from the count down; the players told.
pub fn remove_world_journal_entry<H: Journal + ?Sized>(h: &mut H, value: u32, strref: bool) -> Result<(), Unknown> {
    let message = h.has_message();
    let mut i = h.count();
    while i >= 0 {
        let e = h.entry(i).ok_or(Unknown("the world journal's slot past its last entry"))?;
        if e.strref == strref && e.d1c == value {
            h.remove_at(i);
            break;
        }
        i -= 1;
    }
    if message {
        for p in h.players() {
            h.send(p, if strref { Message::RemovedStrref(value) } else { Message::Removed(value) });
        }
    }
    Ok(())
}

pub fn clear_world_journal<H: Journal + ?Sized>(h: &mut H) {
    let message = h.has_message();
    h.clear();
    if message {
        for p in h.players() {
            h.send(p, Message::Cleared);
        }
    }
}

/// CSWSModule::GetWorldJournalIndexUnique.
pub fn world_journal_index_unique<H: Journal + ?Sized>(h: &H) -> Result<u32, Unknown> {
    let mut index = 1u32;
    let mut i = 0;
    while i < h.count() {
        let e = h.entry(i).ok_or(Unknown("a world journal entry that can't be read"))?;
        if !e.strref && e.d1c == index {
            index = index.wrapping_add(1);
            i = 0;
            continue;
        }
        i += 1;
    }
    Ok(index)
}

/// What the entry's copy constructor and destructor and the array's release do to their
/// strings and blocks.
pub trait EntryLife {
    /// CExoString(CExoString const &) of each of the two strings, in order.
    fn copy_string(&mut self, which: usize, text: &[u8]);
    /// CExoString::~CExoString of string `which` (+0 or +8).
    fn destroy_string(&mut self, which: usize);
    /// on the array (its `vector deleting destructor`: every entry's destructor
    /// and the block freed).
    fn delete_entries(&mut self);
}

pub fn copy_entry<H: EntryLife + ?Sized>(h: &mut H, e: &Entry) -> Entry {
    h.copy_string(0, &e.name);
    h.copy_string(8, &e.text);
    e.clone()
}

/// : the entry's destructor, the second string (+8) first.
pub fn destroy_entry<H: EntryLife + ?Sized>(h: &mut H) {
    h.destroy_string(8);
    h.destroy_string(0);
}

/// : the array's `vector deleting destructor` when
/// there is one; answers the pointer's new value, 0.
pub fn release_entries<H: EntryLife + ?Sized>(h: &mut H, data: u32) -> u32 {
    if data != 0 {
        h.delete_entries();
    }
    0
}

/// CExoArrayList<CWorldJournalEntry>::Add's first block (slots) when the array has none; a full
/// one doubles.
pub const FIRST_CAPACITY: usize = 0x10;

pub fn assign(source: &Option<Entry>) -> Option<Entry> {
    source.clone()
}

#[derive(Clone, Debug, Default)]
pub struct Entries {
    pub slots: Vec<Option<Entry>>,
    pub count: i32,
    /// A write the game makes outside the block (a count below 0, a block smaller than the count):
    /// heap corruption the game carries on with, not modelled further.
    pub corrupted: bool,
    pub players: Vec<u32>,
    pub message: bool,
    pub sent: Vec<(u32, Message)>,
}

impl Entries {
    /// The entries below the count, as far as known (empty for a count below 0).
    pub fn entries(&self) -> Vec<Option<Entry>> {
        (0..self.count.max(0)).map(|i| self.entry(i)).collect()
    }

    /// The array's capacity: its block's slots.
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// A slot written: outside the block, a corruption.
    fn write(&mut self, i: i32, value: Option<Entry>) {
        match usize::try_from(i) {
            Ok(i) if i < self.slots.len() => self.slots[i] = value,
            _ => self.corrupted = true,
        }
    }

    pub fn reallocate(&mut self, n: i32) {
        let Ok(n) = usize::try_from(n) else {
            self.corrupted = true;
            return;
        };
        let old = std::mem::replace(&mut self.slots, vec![None; n]);
        for i in 0..self.count.max(0) {
            let source = old.get(i as usize).cloned().flatten();
            self.write(i, assign(&source));
        }
    }

    pub fn set_size(&mut self, n: i32) {
        if n == 0 {
            self.slots.clear();
        } else {
            self.reallocate(n);
        }
        self.count = n;
    }
}

impl Journal for Entries {
    fn count(&self) -> i32 {
        self.count
    }
    /// The slot's entry; None where it isn't known or lies outside the block (with no block at
    /// all, the game reads near address 0 and faults).
    fn entry(&self, i: i32) -> Option<Entry> {
        self.slots.get(usize::try_from(i).ok()?).cloned().flatten()
    }
    /// CExoArrayList<CWorldJournalEntry>::Add: a count equal to
    /// the capacity first reallocates to FIRST_CAPACITY when it is 0, else to
    /// twice it; then the slot at the count is assigned the entry and the count
    /// goes up one (the argument's two strings destroyed after).
    fn add(&mut self, e: Entry) {
        let capacity = self.slots.len();
        if self.count == capacity as i32 {
            self.reallocate(if capacity == 0 { FIRST_CAPACITY } else { capacity * 2 } as i32);
        }
        let at = self.count;
        self.count = at.wrapping_add(1);
        self.write(at, assign(&Some(e)));
    }
    fn remove_at(&mut self, i: i32) {
        self.count = self.count.wrapping_sub(1);
        let mut p = i;
        while p < self.count {
            let source = self.entry(p.wrapping_add(1));
            self.write(p, assign(&source));
            p += 1;
        }
    }
    /// : the block freed (its pointer 0: a read of a slot would fault).
    fn clear(&mut self) {
        self.set_size(0);
    }
    fn has_message(&self) -> bool {
        self.message
    }
    fn players(&mut self) -> Vec<u32> {
        self.players.clone()
    }
    fn send(&mut self, player: u32, m: Message) {
        self.sent.push((player, m));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(i: u32) -> Entry {
        Entry { d1c: i, ..Entry::default() }
    }

    #[test]
    fn entries_go_in_and_come_out_from_the_end_with_the_slot_past_it_read_first() {
        let mut j = Entries { message: true, players: vec![9], ..Entries::default() };
        assert_eq!(world_journal_index_unique(&j), Ok(1));
        add_world_journal_entry(&mut j, 1, b"Kreia", b"...", 4, 5);
        // The first Add makes the block: FIRST_CAPACITY slots, the rest as the allocation left them.
        assert_eq!((j.count, j.capacity()), (1, FIRST_CAPACITY));
        add_world_journal_entry_strref(&mut j, 1, 2, 3, 4);
        add_world_journal_entry(&mut j, 2, b"", b"", 0, 0);
        // 1 and 2 are index entries' (the strref entry's 1 doesn't count).
        assert_eq!(world_journal_index_unique(&j), Ok(3));
        let entries: Vec<Entry> = j.entries().into_iter().flatten().collect();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].d18, None);
        assert_eq!(entries[1].d18, Some(2));
        // The first read is the slot past the last: a slot the allocation made, never assigned.
        assert!(remove_world_journal_entry(&mut j, 1, false).is_err());
        // As if the heap had held zeroes there.
        j.slots[3] = Some(Entry::default());
        assert_eq!(remove_world_journal_entry(&mut j, 1, false), Ok(()));
        assert_eq!(j.count, 2);
        assert!(j.entry(0).unwrap().strref);
        // A removal leaves the old last entry in the slot past the end: removing index 2 finds
        // that copy first, and only lowers the count - the real entry 2
        // drops past the end: the same journal.
        assert_eq!(j.entry(2), Some(index(2)));
        j.sent.clear();
        assert_eq!(remove_world_journal_entry(&mut j, 2, false), Ok(()));
        assert_eq!(j.sent, [(9, Message::Removed(2))]);
        assert_eq!(j.count, 1);
        assert!(j.entry(0).unwrap().strref);
        clear_world_journal(&mut j);
        assert_eq!((j.count, j.capacity()), (0, 0));
        assert_eq!(j.sent.last(), Some(&(9, Message::Cleared)));
        // With the block freed, a removal's first read faults in the game.
        assert!(remove_world_journal_entry(&mut j, 1, false).is_err());
    }

    /// through Add: a full block doubles, the entries below the count carried over
    /// and the slots past them unknown again.
    #[test]
    fn a_full_block_doubles_and_leaves_its_new_slots_unknown() {
        let mut j = Entries::default();
        for i in 1..=FIRST_CAPACITY as u32 {
            j.add(index(i));
        }
        assert_eq!((j.count, j.capacity()), (16, 16));
        // The slot past the last is past the block: the heap's.
        assert_eq!(j.entry(16), None);
        j.remove_at(15);
        assert_eq!(j.entry(15), Some(index(16)));
        // The 16th slot is assigned again, then a 17th entry grows the block.
        j.add(index(17));
        j.add(index(18));
        assert_eq!((j.count, j.capacity()), (17, 32));
        assert_eq!(j.entry(15), Some(index(17)));
        assert_eq!(j.entry(16), Some(index(18)));
        assert_eq!(j.entry(17), None);
        assert!(!j.corrupted);
        // : the block reallocated to n and the count n; slots the count now takes
        // in are the allocation's.
        j.set_size(20);
        assert_eq!((j.count, j.capacity()), (20, 20));
        assert_eq!(j.entry(16), Some(index(18)));
        assert_eq!(j.entry(17), None);
        // A block smaller than the count: the copy runs past it.
        j.set_size(2);
        assert!(j.corrupted);
    }

    /// Removing an entry twice: the second search finds the copy the first left past the end
    /// and takes the count of 0 to -1; the next Add writes before the block.
    #[test]
    fn a_second_removal_of_the_last_entry_takes_the_count_below_zero() {
        let mut j = Entries::default();
        j.add(index(5));
        j.slots[1] = Some(Entry::default());
        assert_eq!(remove_world_journal_entry(&mut j, 5, false), Ok(()));
        assert_eq!((j.count, j.entry(0)), (0, Some(index(5))));
        assert_eq!(remove_world_journal_entry(&mut j, 5, false), Ok(()));
        assert_eq!(j.count, -1);
        assert_eq!(world_journal_index_unique(&j), Ok(1));
        assert!(j.entries().is_empty());
        j.add(index(6));
        assert_eq!(j.count, 0);
        assert!(j.corrupted);
    }

    #[derive(Default)]
    struct Life(Vec<String>);

    impl EntryLife for Life {
        fn copy_string(&mut self, _which: usize, text: &[u8]) {
            self.0.push(format!("copy {}", String::from_utf8_lossy(text)));
        }
        fn destroy_string(&mut self, _which: usize) {
            self.0.push("~".into());
        }
        fn delete_entries(&mut self) {
            self.0.push("delete[]".into());
        }
    }

    #[test]
    fn the_entry_copies_its_strings_in_order_and_dies_the_other_way() {
        let mut l = Life::default();
        let e = Entry { name: b"Kreia".to_vec(), text: b"t".to_vec(), d1c: 4, strref: true, ..Entry::default() };
        assert_eq!(copy_entry(&mut l, &e), e);
        destroy_entry(&mut l);
        assert_eq!(release_entries(&mut l, 0x500), 0);
        assert_eq!(release_entries(&mut l, 0), 0);
        assert_eq!(l.0, ["copy Kreia", "copy t", "~", "~", "delete[]"]);
    }
}
