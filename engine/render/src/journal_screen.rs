//! The in-game journal screen's logic without the panel: the sort
//! filter the three buttons and two keys step, the active/completed swap, which list the screen shows and what
//! each input event asks, in the game's order. gui_journal.rs builds the panel and carries the asks out.

/// The sort modes the filter walks: 0 by date, 1 by name, 3 by planet (2, by priority, is the mirror's but no
/// button or key reaches it: and step over it).
pub const BY_DATE: i32 = 0;
pub const BY_NAME: i32 = 1;
pub const BY_PRIORITY: i32 = 2;
pub const BY_PLANET: i32 = 3;

/// (the next filter):, 2 skipped to 3, past 3 back to 0.
pub fn next_filter(mode: i32) -> i32 {
    let mut n = mode + 1;
    if n == 2 {
        n = 3;
    }
    if n > 3 {
        n = 0;
    }
    n
}

/// (the previous filter):, 2 skipped to 1, below 0 to 3.
pub fn previous_filter(mode: i32) -> i32 {
    let mut n = mode - 1;
    if n == 2 {
        n = 1;
    }
    if n < 0 {
        n = 3;
    }
    n
}

/// : which of BTN_FILTER_TIME, BTN_FILTER_NAME and BTN_FILTER_PLANET the text colour marks (the
/// highlight colour; the others get ): the one of the mode, if the mode is 0, 1 or 3.
pub fn marked_filter_button(mode: i32) -> Option<usize> {
    match mode {
        0 => Some(0),
        1 => Some(1),
        3 => Some(2),
        _ => None,
    }
}

/// What the screen asks the host to do, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// : the entries the screen has seen lose their new bit, and the notice flag is reset.
    ClearNew,
    /// : the list box is built again from the shown list.
    Rebuild,
    /// : the filter buttons recoloured.
    Recolor,
    /// The swap button's label: 0xbffa when the completed list is now shown, 0xbff9 for the active one.
    SwapLabel(u32),
    /// CSWGuiManager::PlayGuiSound.
    Sound(u32),
    /// then, if it hid the menu, CClientExoApp::SetInputClass(0, 1).
    CloseMenu,
    /// AddPanel(messages, 2, 1), SendPanelToBack(messages), SendPanelToBack(journal).
    OpenMessages,
    /// CClientExoApp::ChangeCharacterToNextLivingPartyMember(0, 0, 1).
    NextMember,
    /// The description list box's dispatch table (HandleInputEvent) with this event and 1.
    ScrollDescription(u32),
}

/// The screen's state: bit 0 of the in-game GUI (the completed list is shown) and the filter, with the
/// modes of the two lists of the client's journal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Journal {
    /// CGuiInGame bit 0.
    pub completed: bool,
    /// the filter the buttons and keys step.
    pub filter: i32,
    /// set when a quest notice was shown: the next opening starts by date again.
    pub reset_on_open: bool,
    pub active_mode: i32,
    pub completed_mode: i32,
}

impl Journal {
    /// The mode of the list that is shown.
    pub fn shown_mode(&self) -> i32 {
        if self.completed { self.completed_mode } else { self.active_mode }
    }

    /// / : the shown list's mode set when it is one of 0..=3 (anything else is ignored).
    /// The caller sorts when the journal sorts.
    pub fn set_shown_mode(&mut self, mode: i32) -> bool {
        if !(0..=3).contains(&mode) {
            return false;
        }
        if self.completed {
            self.completed_mode = mode;
        } else {
            self.active_mode = mode;
        }
        true
    }

    /// virtual method: the filter taken from the global, or reset to by date when a notice
    /// asked (the flag cleared); the shown list set to it; called (its answer unused); the list built
    /// then the exit button's dispatch table called with 0 (the host's concern).
    pub fn opened(&mut self) -> Vec<Op> {
        let mut mode = self.filter;
        if self.reset_on_open {
            mode = 0;
            self.reset_on_open = false;
        }
        self.set_shown_mode(mode);
        vec![Op::Rebuild]
    }

    /// virtual method: the list is built again when the shown list's changed flag is set
    pub fn update(&mut self, active_changed: bool, completed_changed: bool) -> Vec<Op> {
        let changed = if self.completed { completed_changed } else { active_changed };
        if changed { vec![Op::Rebuild] } else { Vec::new() }
    }

    /// One of the filter buttons' 0x27: the filter is the button's value (0 time, 1 name, 3 planet)
    /// the shown list takes it, the buttons are recoloured.
    pub fn filter_button(&mut self, value: i32) -> Vec<Op> {
        self.filter = value;
        self.set_shown_mode(self.filter);
        vec![Op::Recolor]
    }

    /// virtual method for a key or button event pressed (`param_2` non-zero). The messages panel being up
    /// in the manager ends it at once (the host checks); the cases are the game's:
    /// * 0x27 (BTN_SWAPTEXT):, the other list shown with the old one's mode, its label, a rebuild, sound 0
    /// * 0x28, 0x2d, 0x2e, 0xdf: the menu hidden
    /// * 0x29 (BTN_MESSAGES): sound 0, the messages up
    /// * 0x2a: sound 1, the next party member
    /// * 0x2f: the previous filter, 0x30: the next, each on the shown list's own mode, then the recolour and the rebuild
    /// * 0x39, 0x3a: the description list box scrolls (0x31, 0x32).
    pub fn input(&mut self, event: u32) -> Vec<Op> {
        match event {
            0x27 => {
                let mut ops = vec![Op::ClearNew];
                // The mode read is the list leaving's (the active list's when the completed bit was clear, the
                // completed list's otherwise): it is set on the list that comes.
                let was_completed = self.completed;
                let mode = if was_completed { self.completed_mode } else { self.active_mode };
                self.completed = !was_completed;
                self.set_shown_mode(mode);
                ops.push(Op::SwapLabel(if was_completed { 0xbff9 } else { 0xbffa }));
                ops.push(Op::Rebuild);
                ops.push(Op::Sound(0));
                ops
            }
            0x28 | 0x2d | 0x2e | 0xdf => vec![Op::CloseMenu],
            0x29 => vec![Op::Sound(0), Op::OpenMessages],
            0x2a => vec![Op::Sound(1), Op::NextMember],
            0x2f | 0x30 => {
                let shown = self.shown_mode();
                self.filter = shown;
                self.filter = if event == 0x2f { previous_filter(self.filter) } else { next_filter(self.filter) };
                self.set_shown_mode(self.filter);
                vec![Op::Recolor, Op::Rebuild]
            }
            0x39 => vec![Op::ScrollDescription(0x31)],
            0x3a => vec![Op::ScrollDescription(0x32)],
            _ => Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Key {
    pub date: u32,
    pub time: u32,
    pub priority: u32,
    pub planet: i32,
    pub name: Vec<u8>,
}

/// CWorldTimer::CompareWorldTimes: 1, 0 or -1 as `(da, ta)` is later
/// the same or earlier than `(db, tb)`, -2 when either time of day is at or past the day's length.
pub fn compare_world_times(day_length: u32, a: (u32, u32), b: (u32, u32)) -> i32 {
    if a.1 < day_length && b.1 < day_length {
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
    } else {
        -2
    }
}

pub fn compare(mode: i32, day_length: u32, a: &Key, b: &Key) -> i32 {
    let date = || compare_world_times(day_length, (a.date, a.time), (b.date, b.time));
    match mode {
        0 => date(),
        1 => match a.name.cmp(&b.name) {
            std::cmp::Ordering::Less => 1,
            std::cmp::Ordering::Greater => -1,
            std::cmp::Ordering::Equal => 0,
        },
        2 => {
            if b.priority < a.priority {
                -1
            } else if a.priority < b.priority {
                1
            } else {
                date()
            }
        }
        _ => {
            if b.planet < a.planet {
                1
            } else if a.planet < b.planet {
                -1
            } else {
                date()
            }
        }
    }
}

/// SortList's selection sort over the index array (as many positions as entries): for each position the entry the
/// comparator puts first among those from there on (a negative answer for the pair makes the later one the
/// candidate) is swapped in. Returns the indices into `keys` in the order the screen shows them.
pub fn sort_order(keys: &[Key], mode: i32, day_length: u32) -> Vec<usize> {
    let mut index: Vec<usize> = (0..keys.len()).collect();
    for c in 0..index.len() {
        let mut best = c;
        for j in c + 1..index.len() {
            if compare(mode, day_length, &keys[index[best]], &keys[index[j]]) < 0 {
                best = j;
            }
        }
        index.swap(c, best);
    }
    index
}

/// : the list's `i`-th entry in its
/// sorted order (`entries[index[i]]`), none for an index below 0 or at or past the list's count.
pub fn nth(list: &crate::journal_client::SortedList, i: i32) -> Option<usize> {
    if i < 0 || list.entries.len() as i32 <= i {
        return None;
    }
    list.index.get(i as usize).map(|k| *k as usize)
}

/// CSWGuiInGameJournal::virtual method: the shown list's `i`-th entry (the in-game GUI's bit 0 says
/// the completed list; else the active one), none past its count: (completed?, the entry's index in that list).
pub fn shown_entry(mirror: &crate::journal_client::Journal, completed: bool, i: i32) -> Option<(bool, usize)> {
    let list = if completed { &mirror.completed } else { &mirror.active };
    nth(list, i).map(|k| (completed, k))
}

pub fn list_rows(mirror: &mut crate::journal_client::Journal, completed: bool) -> Vec<(usize, bool)> {
    let mut rows = Vec::new();
    let mut i = 0;
    while let Some((done, k)) = shown_entry(mirror, completed, i) {
        let list = if done { &mirror.completed } else { &mirror.active };
        rows.push((k, list.entries[k].flags & tsl_journal::flag::CHANGED != 0));
        i += 1;
    }
    if completed {
        mirror.completed.changed = 0;
    } else {
        mirror.active.changed = 0;
    }
    rows
}

pub fn clear_seen(mirror: &mut crate::journal_client::Journal, completed: bool, seen: &mut Vec<i32>) {
    for &row in seen.iter() {
        if let Some((done, k)) = shown_entry(mirror, completed, row) {
            let list = if done { &mut mirror.completed } else { &mut mirror.active };
            list.entries[k].flags &= !tsl_journal::flag::CHANGED;
        }
    }
    seen.clear();
}

/// AddUnique: the described row kept once in `seen`.
pub fn note_seen(seen: &mut Vec<i32>, row: i32) {
    if !seen.contains(&row) {
        seen.push(row);
    }
}

#[cfg(test)]
#[path = "journal_screen_tests.rs"]
mod tests;
