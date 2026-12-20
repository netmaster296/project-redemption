use tsl_journal::Entry;

/// CWorldTimer::CompareWorldTimes: 1, 0 or -1 as `a` is later, the same or earlier
/// than `b`; -2 when either time of day is at or past the day's length.
pub fn compare_world_times(day_length: u32, a: (u32, u32), b: (u32, u32)) -> i32 {
    if a.1 >= day_length || b.1 >= day_length {
        return -2;
    }
    if a.0 == b.0 {
        if b.1 < a.1 {
            1
        } else if a.1 < b.1 {
            -1
        } else {
            0
        }
    } else if b.0 < a.0 {
        1
    } else {
        -1
    }
}

/// What the comparators read from outside the list: the world clock and an entry's name in the
/// player's language (CExoLocString::GetString(language, gender 0)).
pub trait Reads {
    fn compare_times(&self, a: (u32, u32), b: (u32, u32)) -> i32;
    fn name(&self, e: &Entry) -> Vec<u8>;
}

/// CExoString::operator< and > on the texts (a missing string is empty: the same
/// answers).
fn text_order(a: &[u8], b: &[u8]) -> i32 {
    if a < b {
        1
    } else if a > b {
        -1
    } else {
        0
    }
}

/// CSWCSortedJournalArrayList (0x20 bytes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SortedList {
    pub entries: Vec<Entry>,
    pub index: Vec<i32>,
    /// : the sort (0 date, 1 name, 2 priority, any other planet).
    pub mode: i32,
    /// : set by a sort or a removal.
    pub changed: u32,
}

impl SortedList {
    /// SortItemsByDate.
    pub fn by_date(&self, r: &dyn Reads, a: usize, b: usize) -> i32 {
        let (x, y) = (&self.entries[a], &self.entries[b]);
        r.compare_times((x.date, x.time), (y.date, y.time))
    }

    /// : the names (1 when `a`'s is less, -1 greater, 0 the same).
    pub fn by_name(&self, r: &dyn Reads, a: usize, b: usize) -> i32 {
        text_order(&r.name(&self.entries[a]), &r.name(&self.entries[b]))
    }

    /// : the lower priority (unsigned) first, then the date.
    pub fn by_priority(&self, r: &dyn Reads, a: usize, b: usize) -> i32 {
        let (pa, pb) = (self.entries[a].priority, self.entries[b].priority);
        if pb < pa {
            -1
        } else if pa < pb {
            1
        } else {
            self.by_date(r, a, b)
        }
    }

    /// : the higher planet first, then the date.
    pub fn by_planet(&self, r: &dyn Reads, a: usize, b: usize) -> i32 {
        let (pa, pb) = (self.entries[a].planet, self.entries[b].planet);
        if pb < pa {
            1
        } else if pa < pb {
            -1
        } else {
            self.by_date(r, a, b)
        }
    }

    /// SortList: the selection sort of the index array (as many positions as entries)
    /// by the mode's comparator; then `changed`.
    pub fn sort(&mut self, r: &dyn Reads) {
        let n = self.entries.len();
        for c in 0..n {
            let mut best = c;
            for j in c + 1..n {
                let (a, b) = (self.index[best] as usize, self.index[j] as usize);
                let v = match self.mode {
                    0 => self.by_date(r, a, b),
                    1 => self.by_name(r, a, b),
                    2 => self.by_priority(r, a, b),
                    _ => self.by_planet(r, a, b),
                };
                if v < 0 {
                    best = j;
                }
            }
            self.index.swap(c, best);
        }
        self.changed = 1;
    }

    fn find(&self, plot: &tsl_journal::Exo) -> Option<usize> {
        self.entries.iter().position(|e| exo_same(&e.plot, plot))
    }

    /// Remove's work on one list: the entry at `at` out, its index out and those
    /// after it one less; `changed`.
    fn remove_at(&mut self, at: usize) {
        let mut n = self.entries.len();
        self.entries.remove(at);
        let mut k = 0;
        while k < n {
            if k < self.index.len() && self.index[k] == at as i32 {
                self.index.remove(k);
                n = self.index.len();
            }
            if k != n && k < self.index.len() && (at as i32) < self.index[k] {
                self.index[k] -= 1;
            }
            k += 1;
        }
        self.changed = 1;
    }
}

/// TypeMatch on two CExoStrings: both set and equal (strcmp), or both unset or empty... as the
/// plots compare.
fn exo_same(a: &tsl_journal::Exo, b: &tsl_journal::Exo) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => x == y,
        (None, None) => true,
        (Some(x), None) | (None, Some(x)) => x.is_empty(),
    }
}

/// What does with a quest's notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The app is busy and the caller allows it: queued on the journal's
    Queued { text: Vec<u8>, flag: i32 },
    /// The feedback message 0xb8 with the text (CSWCCMessageData's string 0, AddFeedbackMessage)
    /// the in-game GUI's on panels 0 and then 0x66 (a flag) or 0x65, and the global
    /// set.
    Shown { text: Vec<u8>, panel: u32 },
}

/// CSWCJournal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Journal {
    pub completed: SortedList,
    pub active: SortedList,
    /// bit 0: sort after every change (the constructor sets it).
    pub flags: u32,
    /// : the notices queued while the app was busy.
    pub queued: Vec<(Vec<u8>, i32)>,
    /// Add's "Journal Crash!" lines (a partial update of an entry it doesn't have).
    pub log: Vec<String>,
}

impl Default for Journal {
    fn default() -> Journal {
        Journal::new()
    }
}

impl Journal {
    pub fn new() -> Journal {
        Journal { completed: SortedList::default(), active: SortedList::default(), flags: 1, queued: Vec::new(), log: Vec::new() }
    }

    fn sorting(&self) -> bool {
        self.flags & 1 != 0
    }

    /// CSWCJournal::Add(entry, what): an entry with End belongs in the completed
    /// list, any other in the active one. Found in the other list it is taken out of it (Remove)
    /// and merged (the old one updated from the new by `what`, SJournalEntry::Update), and the
    /// merge goes on; found in its own list it is updated there and the list sorted, and that is
    /// all; not found anywhere without the NEW bit (0x8000) the game logs "Journal Crash!". The
    /// entry then goes at the end of its list, its index after the others, and the list is
    /// sorted.
    pub fn add(&mut self, entry: Entry, what: u16, r: &dyn Reads) {
        let ended = entry.flags & 1 != 0;
        let mut e = entry;
        let mut found = false;
        let from = if ended { &self.active } else { &self.completed };
        if let Some(i) = from.find(&e.plot) {
            let mut old = from.entries[i].clone();
            self.remove(&e.plot);
            old.update(&e, what);
            e = old;
            found = true;
        }
        let sorting = self.sorting();
        let to = if ended { &mut self.completed } else { &mut self.active };
        if let Some(i) = to.find(&e.plot) {
            to.entries[i].update(&e, what);
            if sorting {
                to.sort(r);
            }
            return;
        }
        if !found && what & 0x8000 == 0 {
            self.log.push(format!(
                "Journal Crash! Partial Update on non-existant entry; plot:{} flags:{}",
                String::from_utf8_lossy(e.plot.as_deref().unwrap_or_default()),
                what
            ));
        }
        let to = if ended { &mut self.completed } else { &mut self.active };
        let n = to.entries.len() as i32;
        to.entries.push(e);
        to.index.push(n);
        if sorting {
            to.sort(r);
        }
    }

    /// CSWCJournal::Remove(plot): from the active list if it is there, else the
    /// completed one.
    pub fn remove(&mut self, plot: &tsl_journal::Exo) {
        if let Some(i) = self.active.find(plot) {
            self.active.remove_at(i);
            return;
        }
        if let Some(i) = self.completed.find(plot) {
            self.completed.remove_at(i);
        }
    }

    /// : the entry's picture and its CHANGED flag (4), the completed
    /// list first; that list's `changed`.
    pub fn set_picture(&mut self, plot: &tsl_journal::Exo, picture: u16) {
        for list in [&mut self.completed, &mut self.active] {
            if let Some(i) = list.find(plot) {
                list.entries[i].picture = picture;
                list.entries[i].flags |= 4;
                list.changed = 1;
                return;
            }
        }
    }

    /// : both lists emptied.
    pub fn clear(&mut self) {
        for list in [&mut self.completed, &mut self.active] {
            list.entries.clear();
            list.index.clear();
        }
    }

    pub fn set_sorting(&mut self, on: bool) {
        if on {
            self.flags |= 1;
        } else {
            self.flags &= !1;
        }
    }

    /// : both lists sorted.
    pub fn sort_both(&mut self, r: &dyn Reads) {
        self.completed.sort(r);
        self.active.sort(r);
    }

    /// GetProperty0x24: the active count.
    pub fn active_count(&self) -> usize {
        self.active.entries.len()
    }

    pub fn set_mode(&mut self, active: bool, mode: i32, r: &dyn Reads) {
        if !(0..=3).contains(&mode) {
            return;
        }
        let sorting = self.sorting();
        let list = if active { &mut self.active } else { &mut self.completed };
        list.mode = mode;
        if sorting {
            list.sort(r);
        }
    }

    /// : an active entry has its CHANGED flag (4).
    pub fn has_changed_active(&self) -> bool {
        self.active.entries.iter().any(|e| e.flags & 4 != 0)
    }

    pub fn notice(&mut self, busy: bool, may_queue: bool, flag: i32, text: &[u8]) -> Notice {
        if busy && may_queue {
            self.queued.push((text.to_vec(), flag));
            Notice::Queued { text: text.to_vec(), flag }
        } else {
            Notice::Shown { text: text.to_vec(), panel: if flag != 0 { 0x66 } else { 0x65 } }
        }
    }
}

/// A CWorldJournalEntry (0x24 bytes).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldEntry {
    pub title: Vec<u8>,
    pub text: Vec<u8>,
    pub day: u32,
    pub time: u32,
    /// : the id (the first strref for a TLK entry).
    pub id: i32,
    pub from_tlk: bool,
}

/// The world journal list (0x20 bytes: the entries, the index, the order, a byte:
/// 0 by date, else by name; bit 0 changed).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldList {
    pub entries: Vec<WorldEntry>,
    pub index: Vec<i32>,
    pub by_name: bool,
    pub changed: u32,
}

impl WorldList {
    /// : the times; the same time without `guard`: the names.
    pub fn by_date(&self, r: &dyn Reads, a: usize, b: usize, guard: bool) -> i32 {
        let (x, y) = (&self.entries[a], &self.entries[b]);
        let v = r.compare_times((x.day, x.time), (y.day, y.time));
        if v == 0 && !guard { self.by_text(r, a, b, true) } else { v }
    }

    /// : the second texts; the same without `guard`: the times.
    pub fn by_text(&self, r: &dyn Reads, a: usize, b: usize, guard: bool) -> i32 {
        match text_order(&self.entries[a].text, &self.entries[b].text) {
            0 if !guard => self.by_date(r, a, b, true),
            v => v,
        }
    }

    /// : the selection sort of the index array (as many positions as indices).
    pub fn sort(&mut self, r: &dyn Reads) {
        let n = self.index.len();
        for c in 0..n {
            let mut best = c;
            for j in c + 1..n {
                let (a, b) = (self.index[best] as usize, self.index[j] as usize);
                let v = if self.by_name { self.by_text(r, a, b, false) } else { self.by_date(r, a, b, false) };
                if v < 0 {
                    best = j;
                }
            }
            self.index.swap(c, best);
        }
    }

    fn push(&mut self, e: WorldEntry, r: &dyn Reads) {
        let n = self.entries.len() as i32;
        self.entries.push(e);
        self.index.push(n);
        self.sort(r);
        self.changed |= 1;
    }

    /// : the two texts from the talk table (an empty one
    /// for a strref it lacks), the id the first strref.
    pub fn add_strrefs(&mut self, strref: i32, strref2: i32, day: u32, time: u32, tlk: &dyn Fn(i32) -> Option<Vec<u8>>, r: &dyn Reads) {
        let e = WorldEntry { title: tlk(strref).unwrap_or_default(), text: tlk(strref2).unwrap_or_default(), day, time, id: strref, from_tlk: true };
        self.push(e, r);
    }

    pub fn add_texts(&mut self, id: i32, title: &[u8], text: &[u8], day: u32, time: u32, r: &dyn Reads) {
        let e = WorldEntry { title: title.to_vec(), text: text.to_vec(), day, time, id, from_tlk: false };
        self.push(e, r);
    }

    /// : the strref entries of `id` out, walking the entries (each removal's
    /// index out and those after it one less, at the same position); `changed`.
    pub fn remove_strrefs(&mut self, id: i32) {
        let mut n = self.entries.len();
        let mut c = 0;
        while c < n {
            if c < self.entries.len() && self.entries[c].from_tlk && self.entries[c].id == id {
                self.entries.remove(c);
                let mut k = 0;
                while k < n {
                    if k < self.index.len() && self.index[k] == c as i32 {
                        self.index.remove(k);
                        n = self.index.len();
                    }
                    if k != n && k < self.index.len() && (c as i32) < self.index[k] {
                        self.index[k] -= 1;
                    }
                    k += 1;
                }
            }
            c += 1;
        }
        self.changed |= 1;
    }

    /// : the string entries of `id` out, walking the index array.
    pub fn remove_texts(&mut self, id: i32) {
        let mut n = self.entries.len();
        let mut c = 0;
        while c < n {
            let Some(&at) = self.index.get(c) else { break };
            let e = &self.entries[at as usize];
            if !e.from_tlk && e.id == id {
                self.entries.remove(at as usize);
                self.index.remove(c);
                n = self.index.len();
                for v in self.index.iter_mut() {
                    if at < *v {
                        *v -= 1;
                    }
                }
            }
            c += 1;
        }
        self.changed |= 1;
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
        self.changed |= 1;
    }
}
