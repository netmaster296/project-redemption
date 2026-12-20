//! KOTOR II's server quest journal without the game: CSWSJournal (the party's journal
//! CSWPartyTable, a `CExoArrayList<SJournalEntry>`), its entries and the functions that
//! change them, as the game does them.
//!
//! - [`set_state`]: `CSWSJournal::SetState(plot, state, loading)`: the entry for the
//! plot (made when missing), then global.jrl's category with that tag and its entry with that
//! ID fill the entry's name, priority, picture, plot index, planet, text, experience and end
//! flag; the player's pending journal updates are marked, or the quest is
//! sent to the player at once, and a call that isn't a load sends "journal updated".
//! - [`remove`]:, RemoveJournalQuestEntry's.
//! - [`Entry::update`]: `SJournalEntry::Update` (the client's CSWCJournal::Add applies
//! a quest message with it).
//! - [`load_party_journal`]: entries (PARTYTABLE.res's JNL_Entries through
//! SetState, the day and the time, each with `loading` set).
//!
//! What the functions read besides the journal goes through [`Host`]: the player's pending
//! updates, plot.2da's XP column, and the three messages. global.jrl is passed as a
//! `tsl_world::gff::Reader` (`None`: the resource isn't loaded), read with the game's own
//! field lookups, so a field of another type or a missing one reads as the game reads it.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

pub use tsl_rules::{Answer, Left};
use tsl_world::gff::{Reader, Reads};
pub use tsl_world::loc::Loc;

/// A CExoString's text up to its NUL; `None` for a null buffer (the default constructor's).
/// CompareNoCase tells the two apart: a null string matches only another null one.
pub type Exo = Option<Vec<u8>>;

/// `CExoString::CompareNoCase`: both null, or both non-null with the same length and
/// the same letters, 'A'-'Z' matching their lower case.
pub fn same_nocase(a: &Exo, b: &Exo) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => a.len() == b.len() && a.eq_ignore_ascii_case(b),
        _ => false,
    }
}

/// `CExoString::LowerCase`: 'A'-'Z' lowered, a null string stays null (a non-null
/// empty one gets its own empty buffer).
pub fn lower(a: &Exo) -> Exo {
    a.as_ref().map(|t| t.to_ascii_lowercase())
}

/// `CExoLocString::Compare` for two that
/// GetString hasn't fetched from the talk table: the same strref and the same strings.
/// (Fetched ones compare by strref only; the server's journal never fetches.)
pub fn loc_same(a: &Loc, b: &Loc) -> bool {
    if a.fetched || b.fetched {
        return a.strref == b.strref;
    }
    a.strref == b.strref && a.strings == b.strings
}

/// SJournalEntry's flags: the quest ended (End), bit 1 (copied, never set here) and
/// "changed while playing" (set by a SetState that isn't a load, and by Update).
pub mod flag {
    pub const END: u8 = 1;
    pub const BIT1: u8 = 2;
    pub const CHANGED: u8 = 4;
}

/// What SetState found different (the pending update's flags and SetState's own word): the
/// name, text, day, time, state, priority, (none), the entry found in EntryList, the call a
/// load, plot index, planet, experience; 0x4000 removed, 0x8000 a new entry.
pub mod changed {
    pub const NAME: u16 = 0x1;
    pub const TEXT: u16 = 0x2;
    pub const DATE: u16 = 0x4;
    pub const TIME: u16 = 0x8;
    pub const STATE: u16 = 0x10;
    pub const PRIORITY: u16 = 0x20;
    pub const PICTURE: u16 = 0x40;
    pub const ENTRY: u16 = 0x80;
    pub const LOADING: u16 = 0x100;
    pub const PLOT_INDEX: u16 = 0x200;
    pub const PLANET: u16 = 0x400;
    pub const XP: u16 = 0x800;
    pub const REMOVED: u16 = 0x4000;
    pub const NEW: u16 = 0x8000;
}

/// An SJournalEntry (0x3c bytes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// : the category's Name.
    pub name: Loc,
    /// : the EntryList entry's Text.
    pub text: Loc,
    pub date: u32,
    pub time: u32,
    /// : the plot (JNL_PlotID, the category's Tag in lower case).
    pub plot: Exo,
    /// : the state (JNL_State, the EntryList ID).
    pub state: i32,
    /// : Priority.
    pub priority: u32,
    /// : Picture (a WORD).
    pub picture: u16,
    /// bits 0-2 ([`flag`]; the constructor clears only these, the rest is never read).
    pub flags: u8,
    /// : PlotIndex (plot.2da's row).
    pub plot_index: i32,
    /// : PlanetID.
    pub planet: i32,
    /// : the experience the state gives.
    pub xp: i32,
}

impl Default for Entry {
    /// `SJournalEntry::SJournalEntry`.
    fn default() -> Entry {
        Entry {
            name: Loc::default(),
            text: Loc::default(),
            date: u32::MAX,
            time: u32::MAX,
            plot: None,
            state: -1,
            priority: u32::MAX,
            picture: 0xffff,
            flags: 0,
            plot_index: 0,
            planet: -1,
            xp: 0,
        }
    }
}

impl Entry {
    pub fn end(&self) -> bool {
        self.flags & flag::END != 0
    }

    pub fn update(&mut self, from: &Entry, what: u16) {
        let all = what & changed::NEW != 0;
        let on = |bit: u16| all || what & bit != 0;
        self.plot = from.plot.clone();
        if on(changed::NAME) {
            self.name = from.name.clone();
        }
        if on(changed::TEXT) {
            self.text = from.text.clone();
        }
        if on(changed::DATE) {
            self.date = from.date;
        }
        if on(changed::TIME) {
            self.time = from.time;
        }
        if on(changed::STATE) {
            self.state = from.state;
        }
        if on(changed::PRIORITY) {
            self.priority = from.priority;
        }
        if on(changed::ENTRY) {
            self.flags = (self.flags & !flag::END) | (from.flags & flag::END);
        }
        if on(changed::PLOT_INDEX) {
            self.plot_index = from.plot_index;
        }
        if on(changed::PLANET) {
            self.planet = from.planet;
        }
        if on(changed::XP) {
            self.xp = from.xp;
        }
        self.flags |= flag::CHANGED;
    }
}

/// The journal: CExoArrayList<SJournalEntry> { data, count, capacity }.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Journal {
    pub entries: Vec<Entry>,
    /// The array's capacity (Allocate's growth: 16, then doubled).
    pub capacity: u32,
}

/// The growth of a CExoArrayList that is full: 16 for an empty one, else twice its capacity.
pub fn grown(capacity: u32) -> u32 {
    if capacity == 0 { 0x10 } else { capacity.wrapping_shl(1) }
}

impl Journal {
    /// `CExoArrayList<SJournalEntry>::AddAndDispose(SJournalEntry)`: grown first when
    /// full, the entry assigned
    /// to the next slot.
    pub fn add(&mut self, e: Entry) {
        if self.entries.len() as u32 == self.capacity {
            self.capacity = grown(self.capacity);
        }
        self.entries.push(e);
    }

    /// : the entries after `at` moved down one (`operator=`), the count one less.
    pub fn remove_at(&mut self, at: usize) {
        if at < self.entries.len() {
            self.entries.remove(at);
        }
    }

    /// The first entry whose plot matches (CompareNoCase).
    pub fn find(&self, plot: &Exo) -> Option<usize> {
        self.entries.iter().position(|e| same_nocase(&e.plot, plot))
    }

    pub fn state_of(&self, plot: &Exo) -> i32 {
        self.find(plot).map_or(0, |i| self.entries[i].state)
    }

    pub fn xp_of(&self, plot: &Exo) -> i32 {
        self.find(plot).map_or(0, |i| self.entries[i].xp)
    }
}

/// A CSWSPlayerJournalQuestUpdates (0xc bytes): what changed (a WORD, [`changed`]) and the plot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub flags: u16,
    pub plot: Exo,
    /// The flags were made from a WORD of SetState's stack that nothing wrote (a new entry's
    /// first update: `uninitialised | 0x8000`): only 0x8000 and the bits set later are known.
    pub unknown_low: bool,
}

/// CSWSPlayer : the player's journal state. +0 the journal screen is open (quests go to
/// the client at once), +4 the pending updates (a CExoArrayList of [`Update`]), updates
/// suppressed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Updates {
    pub immediate: u32,
    pub pending: Vec<Update>,
    pub capacity: u32,
    pub suppressed: u32,
}

impl Updates {
    /// `CExoArrayList<CSWSPlayerJournalQuestUpdates>::Add`: the same growth.
    pub fn add(&mut self, u: Update) {
        if self.pending.len() as u32 == self.capacity {
            self.capacity = grown(self.capacity);
        }
        self.pending.push(u);
    }

    fn find(&self, plot: &Exo) -> Option<usize> {
        self.pending.iter().position(|u| same_nocase(&u.plot, plot))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddQuest {
    pub plot: Exo,
    pub state: i32,
    pub priority: u32,
    pub picture: u16,
    pub end: bool,
    pub date: u32,
    pub time: u32,
    pub name: Loc,
    pub text: Loc,
    pub plot_index: i32,
    pub planet: i32,
    pub xp: i32,
}

/// A message the journal sends to the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    AddQuest(AddQuest),
    Updated { end: bool, name: Loc },
    RemoveQuest { plot: Exo },
}

/// The player as the journal functions find it: GetClientObjectByObjectId(
/// GetPlayerCreatureId), then its.
pub enum Player<'a> {
    /// No client object.
    Absent,
    /// A client object whose is null (SetState's first branch and the day/time/remove
    /// functions dereference it without a check: the game would crash).
    NoState,
    Present(&'a mut Updates),
}

/// What the journal functions read and call besides the journal.
pub trait Host {
    /// The player and its journal state.
    fn player(&mut self) -> Player<'_>;
    /// `C2DA::GetINTEntry(row, "XP", &value)` on plot.2da
    /// with value 0 before the call: what it holds after.
    fn plot_xp(&mut self, row: i32) -> Answer<i32>;
    /// A message to the player (the CSWSMessage, CServerExoApp::GetSWSMessage).
    fn send(&mut self, message: Sent);
}

/// SetState's message for the entry at `at`.
fn add_quest(j: &Journal, at: usize, plot: &Exo, state: i32) -> Sent {
    let e = &j.entries[at];
    Sent::AddQuest(AddQuest {
        plot: lower(plot),
        state,
        priority: e.priority,
        picture: e.picture,
        end: e.end(),
        date: e.date,
        time: e.time,
        name: e.name.clone(),
        text: e.text.clone(),
        plot_index: e.plot_index,
        planet: e.planet,
        xp: e.xp,
    })
}

/// The entry for the plot (the first that matches; else a new one, the plot in lower case, the
/// state given, added at the end: NEW). global.jrl (`jrl`; `None`: CResGFF found no resource
/// and SetState returns there) is read category by category until one has a non-empty Tag that
/// matches the plot: its Name (NAME when its strref or strings differ), Priority (DWORD), the
/// state (STATE), Picture (WORD), PlotIndex and PlanetID (INTs) go into the entry, each flagged
/// when it changes; in its EntryList the first entry whose ID (DWORD) is the state gives the
/// Text (TEXT), the experience when XP_Percentage (FLOAT) is there - ftol(plot.2da XP at the
/// plot index * XP_Percentage + 0.5) (XP) - and End (its low bit; ENTRY is set). Then the
/// entry's CHANGED flag is set unless loading, and with a player: its journal screen open, the
/// quest goes out at once (AddQuest); else, unless suppressed, the player's pending update for
/// the plot is set (0x8000 for an entry that wasn't there before the call; else its REMOVED bit
/// cleared and SetState's flags added) or added (the flags, lower-case plot); not loading
/// "journal updated" goes out. No category matched: with a player whose journal screen is open
/// AddQuest goes out all the same.
///
/// Err(Left) where the game would dereference a null player state.
pub fn set_state<H: Host + ?Sized>(j: &mut Journal, h: &mut H, jrl: Option<&dyn Reader>, plot: &Exo, state: i32, loading: bool) -> Answer<()> {
    let mut what: u16 = if loading { changed::LOADING } else { 0 };
    let mut no_category = true;
    let (at, existed) = match j.find(plot) {
        Some(i) => (i, true),
        None => {
            j.add(Entry { plot: lower(plot), state, ..Entry::default() });
            what |= changed::NEW;
            (j.entries.len() - 1, false)
        }
    };
    let Some(r) = jrl else { return Ok(()) };
    let top = r.top_level().unwrap_or(0);
    let categories = r.list(top, b"Categories");
    let count = categories.as_ref().map_or(0, |l| r.list_count(l));
    for c in 0..count {
        let Some(cat) = categories.as_ref().and_then(|l| r.list_element(l, c)) else { continue };
        let (found, tag) = r.text(cat, "Tag", b"");
        if !found || tag.is_empty() || !same_nocase(plot, &Some(tag)) {
            continue;
        }
        no_category = false;
        let e = &mut j.entries[at];
        let name = read_loc(r, cat, b"Name");
        if !loc_same(&name, &e.name) {
            what |= changed::NAME;
            e.name = name;
        }
        let priority = r.dword(cat, "Priority", 0).1;
        if priority != e.priority {
            what |= changed::PRIORITY;
            e.priority = priority;
        }
        if e.state != state {
            what |= changed::STATE;
            e.state = state;
        }
        let picture = r.word(cat, "Picture", 0).1;
        if picture != e.picture {
            what |= changed::PICTURE;
            e.picture = picture;
        }
        let index = r.int(cat, "PlotIndex", 0).1 as i32;
        if index != e.plot_index {
            what |= changed::PLOT_INDEX;
            e.plot_index = index;
        }
        let planet = r.int(cat, "PlanetID", 0).1 as i32;
        if planet != e.planet {
            what |= changed::PLANET;
            e.planet = planet;
        }
        let entries = r.list(cat, b"EntryList");
        let n = entries.as_ref().map_or(0, |l| r.list_count(l));
        for k in 0..n {
            let Some(el) = entries.as_ref().and_then(|l| r.list_element(l, k)) else { continue };
            if r.dword(el, "ID", 0).1 != state as u32 {
                continue;
            }
            let text = read_loc(r, el, b"Text");
            let e = &mut j.entries[at];
            if !loc_same(&text, &e.text) {
                what |= changed::TEXT;
                e.text = text;
            }
            let (found, percent) = r.float(el, "XP_Percentage", 0);
            if found {
                let row = j.entries[at].plot_index;
                let value = h.plot_xp(row)?;
                // fild value; fmul dword XP_Percentage; fadd qword 0.5; ftol.
                let xp = tsl_rules::ftol(value as f64 * f32::from_bits(percent) as f64 + 0.5);
                let e = &mut j.entries[at];
                if xp != e.xp {
                    what |= changed::XP;
                    e.xp = xp;
                }
            }
            let end = r.word(el, "End", 0).1;
            let e = &mut j.entries[at];
            if u32::from(end) != u32::from(e.flags & flag::END) {
                e.flags = (e.flags & !flag::END) | (end as u8 & flag::END);
            }
            what |= changed::ENTRY;
            break;
        }
        let e = &mut j.entries[at];
        e.flags = (e.flags & !flag::CHANGED) | if loading { 0 } else { flag::CHANGED };
        let (end, name) = (e.end(), e.name.clone());
        let mut message = None;
        match h.player() {
            Player::Absent => break,
            Player::NoState => return Err(Left),
            Player::Present(u) => {
                if u.immediate != 0 {
                    message = Some(add_quest(j, at, plot, state));
                } else if u.suppressed == 0 {
                    match u.find(plot) {
                        Some(i) => {
                            let p = &mut u.pending[i];
                            p.flags = if existed { (p.flags & !changed::REMOVED) | what } else { changed::NEW };
                            if !existed {
                                p.unknown_low = false;
                            }
                        }
                        None => {
                            let (flags, unknown_low) = if existed { (what, false) } else { (changed::NEW, true) };
                            u.add(Update { flags, plot: lower(plot), unknown_low });
                        }
                    }
                }
            }
        }
        if let Some(m) = message {
            h.send(m);
        }
        if !loading {
            h.send(Sent::Updated { end, name });
        }
        break;
    }
    if no_category {
        let open = matches!(h.player(), Player::Present(u) if u.immediate != 0);
        if open {
            let m = add_quest(j, at, plot, state);
            h.send(m);
        }
    }
    Ok(())
}

/// ReadFieldCExoLocString(struct, label, &found, CExoLocString): the field's strref and
/// strings, or the empty default.
fn read_loc(r: &dyn Reader, s: u32, label: &[u8]) -> Loc {
    let (found, strref, strings) = r.loc_string(s, label);
    if found == 0 { Loc::default() } else { Loc { strref, strings, fetched: false } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// update bit 4.
    Date,
    /// update bit 8.
    Time,
}

pub fn set_date<H: Host + ?Sized>(j: &mut Journal, h: &mut H, plot: &Exo, value: u32, loading: bool) -> Answer<()> {
    set_when(j, h, When::Date, plot, value, loading)
}

pub fn set_time<H: Host + ?Sized>(j: &mut Journal, h: &mut H, plot: &Exo, value: u32, loading: bool) -> Answer<()> {
    set_when(j, h, When::Time, plot, value, loading)
}

/// / : the first entry for the plot gets the value; without one a new
/// entry (lower-case plot, the value, the rest the constructor's) is added. With a player
/// and updates not suppressed - the journal screen being
/// open doesn't matter here - its pending update for the plot becomes 0x8000 when the entry was
/// new, else loses REMOVED and gains the field's bit; with `loading` it gains LOADING too; one
/// not there is added (0x8000 or the field's bit, LOADING when loading). No message.
pub fn set_when<H: Host + ?Sized>(j: &mut Journal, h: &mut H, when: When, plot: &Exo, value: u32, loading: bool) -> Answer<()> {
    let existed = match j.find(plot) {
        Some(i) => {
            match when {
                When::Date => j.entries[i].date = value,
                When::Time => j.entries[i].time = value,
            }
            true
        }
        None => {
            let mut e = Entry { plot: lower(plot), ..Entry::default() };
            match when {
                When::Date => e.date = value,
                When::Time => e.time = value,
            }
            j.add(e);
            false
        }
    };
    let bit = match when {
        When::Date => changed::DATE,
        When::Time => changed::TIME,
    };
    let u = match h.player() {
        Player::Absent => return Ok(()),
        Player::NoState => return Err(Left),
        Player::Present(u) => u,
    };
    if u.suppressed != 0 {
        return Ok(());
    }
    match u.find(plot) {
        Some(i) => {
            let p = &mut u.pending[i];
            if existed {
                p.flags = (p.flags & !changed::REMOVED) | bit;
            } else {
                p.flags = changed::NEW;
                p.unknown_low = false;
            }
            if loading {
                p.flags |= changed::LOADING;
            }
        }
        None => {
            let mut flags = if existed { bit } else { changed::NEW };
            if loading {
                flags |= changed::LOADING;
            }
            u.add(Update { flags, plot: lower(plot), unknown_low: false });
        }
    }
    Ok(())
}

pub fn remove<H: Host + ?Sized>(j: &mut Journal, h: &mut H, plot: &Exo) -> Answer<()> {
    let Some(at) = j.entries.iter().rposition(|e| same_nocase(&e.plot, plot)) else { return Ok(()) };
    let (end, name) = (j.entries[at].end(), j.entries[at].name.clone());
    j.remove_at(at);
    let open = match h.player() {
        Player::Absent => return Ok(()),
        Player::NoState => return Err(Left),
        Player::Present(u) => {
            if u.immediate != 0 {
                true
            } else {
                if u.suppressed == 0 {
                    match u.find(plot) {
                        Some(i) => {
                            u.pending[i].flags = changed::REMOVED;
                            u.pending[i].unknown_low = false;
                        }
                        None => u.add(Update { flags: changed::REMOVED, plot: lower(plot), unknown_low: false }),
                    }
                }
                false
            }
        }
    };
    if open {
        h.send(Sent::RemoveQuest { plot: lower(plot) });
    } else {
        h.send(Sent::Updated { end, name });
    }
    Ok(())
}

/// A PARTYTABLE.res journal entry as reads it (JNL_PlotID, JNL_State, JNL_Date
/// JNL_Time).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub plot: Vec<u8>,
    pub state: u32,
    pub date: u32,
    pub time: u32,
}

/// loop over JNL_Entries: for each entry SetState(plot, state, 1), then the day
/// and the time, each with `loading`, on the party's journal.
pub fn load_party_journal<H: Host + ?Sized>(j: &mut Journal, h: &mut H, jrl: Option<&dyn Reader>, saved: &[Saved]) -> Answer<()> {
    for s in saved {
        let plot = Some(s.plot.clone());
        set_state(j, h, jrl, &plot, s.state as i32, true)?;
        set_date(j, h, &plot, s.date, true)?;
        set_time(j, h, &plot, s.time, true)?;
    }
    Ok(())
}

/// SaveJournal's view of the journal (JNL_PlotID, JNL_State, JNL_Date, JNL_Time of
/// each entry in order).
pub fn saved(j: &Journal) -> Vec<Saved> {
    j.entries
        .iter()
        .map(|e| Saved { plot: e.plot.clone().unwrap_or_default(), state: e.state as u32, date: e.date, time: e.time })
        .collect()
}

/// A Host with no player: what a journal loaded or changed without anyone to tell needs.
pub struct NoPlayer<'a> {
    /// plot.2da (None: GetINTEntry finds nothing, so 0).
    pub plot: Option<&'a tsl_world::c2da::C2da>,
}

impl Host for NoPlayer<'_> {
    fn player(&mut self) -> Player<'_> {
        Player::Absent
    }
    fn plot_xp(&mut self, row: i32) -> Answer<i32> {
        Ok(plot_xp(self.plot, row))
    }
    fn send(&mut self, _: Sent) {}
}

/// `C2DA::GetINTEntry(row, "XP", &value)` with value 0 first, over tsl-world's C2DA.
pub fn plot_xp(plot: Option<&tsl_world::c2da::C2da>, row: i32) -> i32 {
    plot.and_then(|t| t.int_entry(row, b"XP").0).unwrap_or(0)
}

/// GetJournalQuestExperience's lookup: the first category whose Tag is the plot
/// (`operator==`: case sensitive) gives its "XP" DWORD (0 when missing - TSL's global.jrl has
/// no such field, so 0 for every plot); 0 without a match or global.jrl.
pub fn quest_experience(jrl: Option<&dyn Reader>, plot: &[u8]) -> i32 {
    let Some(r) = jrl else { return 0 };
    let top = r.top_level().unwrap_or(0);
    let Some(list) = r.list(top, b"Categories") else { return 0 };
    for c in 0..r.list_count(&list) {
        let Some(cat) = r.list_element(&list, c) else { continue };
        let tag = r.text(cat, "Tag", b"").1;
        if tag == plot {
            return r.dword(cat, "XP", 0).1 as i32;
        }
    }
    0
}
