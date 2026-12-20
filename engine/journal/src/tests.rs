//! SetState and the rest pinned to the game's rules (each test names the instructions it pins).

use super::*;
use tsl_world::gff::File;
use tsl_world::save::gff::{Out, write_gff};

/// A host with a player (or none) whose plot.2da XP is `xp[row]`.
struct Fake {
    player: Option<Updates>,
    no_state: bool,
    xp: Vec<i32>,
    sent: Vec<Sent>,
    xp_rows: Vec<i32>,
}

impl Fake {
    fn new() -> Fake {
        Fake { player: Some(Updates::default()), no_state: false, xp: vec![0, 100, 250, 1000], sent: Vec::new(), xp_rows: Vec::new() }
    }
    fn pending(&self) -> &[Update] {
        &self.player.as_ref().unwrap().pending
    }
}

impl Host for Fake {
    fn player(&mut self) -> Player<'_> {
        if self.no_state {
            return Player::NoState;
        }
        match self.player.as_mut() {
            Some(u) => Player::Present(u),
            None => Player::Absent,
        }
    }
    fn plot_xp(&mut self, row: i32) -> Answer<i32> {
        self.xp_rows.push(row);
        Ok(usize::try_from(row).ok().and_then(|r| self.xp.get(r).copied()).unwrap_or(0))
    }
    fn send(&mut self, m: Sent) {
        self.sent.push(m);
    }
}

fn loc(strref: u32) -> Loc {
    Loc { strref, strings: Vec::new(), fetched: false }
}

/// One EntryList entry: ID, End, Text, XP_Percentage (None: no field).
fn entry(id: u32, end: u32, text: u32, percent: Option<f32>) -> Out {
    let mut e = Out::new(0);
    e.dword("ID", id);
    e.word("End", end);
    e.loc("Text", &loc(text));
    if let Some(p) = percent {
        e.float("XP_Percentage", p.to_bits());
    }
    e
}

/// A global.jrl: "Tutorial_Garage" (row 1, priority 4, planet -1) with states 10, 20 (5%), 90
/// (end, 10%); "dxn_quest" (row 3, planet 6) with 30 (end, 0.333...); an empty Tag first.
fn jrl() -> Vec<u8> {
    let mut empty = Out::new(0);
    empty.loc("Name", &loc(1));
    empty.string("Tag", b"");
    let mut garage = Out::new(0);
    garage.loc("Name", &loc(132187));
    garage.dword("Priority", 4);
    garage.string("Comment", b"");
    garage.string("Tag", b"Tutorial_Garage");
    garage.int("PlotIndex", 1);
    garage.int("PlanetID", u32::MAX);
    garage.list("EntryList", vec![entry(10, 0, 136016, Some(0.0)), entry(20, 0, 132189, Some(0.05)), entry(90, 1, 126006, Some(0.1))]);
    let mut dxn = Out::new(0);
    dxn.loc("Name", &loc(5000));
    dxn.dword("Priority", 2);
    dxn.string("Tag", b"dxn_quest");
    dxn.int("PlotIndex", 3);
    dxn.int("PlanetID", 6);
    dxn.list("EntryList", vec![entry(30, 1, 5001, Some(1.0 / 3.0)), entry(40, 0, 5002, None)]);
    let mut top = Out::new(u32::MAX);
    top.list("Categories", vec![empty, garage, dxn]);
    write_gff(b"JRL ", &top)
}

fn plot(s: &str) -> Exo {
    Some(s.as_bytes().to_vec())
}

#[test]
fn a_new_plot_gets_an_entry_filled_from_global_jrl() {
    let bytes = jrl();
    let r = File::new(&bytes).unwrap();
    let (mut j, mut h) = (Journal::default(), Fake::new());
    set_state(&mut j, &mut h, Some(&r), &plot("TUTORIAL_garage"), 20, false).unwrap();
    assert_eq!(j.entries.len(), 1);
    let e = &j.entries[0];
    // : the plot lowered; the constructor's day and time (-1).
    assert_eq!(e.plot.as_deref(), Some(&b"tutorial_garage"[..]));
    assert_eq!((e.date, e.time), (u32::MAX, u32::MAX));
    assert_eq!((e.name.strref, e.text.strref, e.priority, e.state, e.plot_index, e.planet), (132187, 132189, 4, 20, 1, -1));
    // Picture isn't there: ReadFieldWORD's default 0 replaces the constructor's 0xffff.
    assert_eq!(e.picture, 0);
    // plot.2da row 1's 100 * 0.05f + 0.5 = 5.5000000745..., truncated.
    assert_eq!(e.xp, 5);
    assert_eq!(h.xp_rows, [1]);
    assert_eq!(e.flags, flag::CHANGED);
    // A new entry's first update: an unwritten WORD | 0x8000.
    assert_eq!(h.pending(), [Update { flags: changed::NEW, plot: plot("tutorial_garage"), unknown_low: true }]);
    assert_eq!(h.sent, [Sent::Updated { end: false, name: loc(132187) }]);
}

#[test]
fn an_entry_made_by_the_day_is_not_new_to_set_state() {
    // AddJournalQuestEntry's order: the day, the time, then SetState.
    let bytes = jrl();
    let r = File::new(&bytes).unwrap();
    let (mut j, mut h) = (Journal::default(), Fake::new());
    set_date(&mut j, &mut h, &plot("dxn_quest"), 7, false).unwrap();
    assert_eq!(h.pending(), [Update { flags: changed::NEW, plot: plot("dxn_quest"), unknown_low: false }]);
    set_time(&mut j, &mut h, &plot("DXN_QUEST"), 99, false).unwrap();
    // Found: REMOVED cleared, TIME added to the 0x8000.
    assert_eq!(h.pending()[0].flags, changed::NEW | changed::TIME);
    assert_eq!((j.entries[0].date, j.entries[0].time, j.entries[0].state), (7, 99, -1));
    set_state(&mut j, &mut h, Some(&r), &plot("dxn_quest"), 30, false).unwrap();
    let e = &j.entries[0];
    // 1000 * (float)(1/3) + 0.5 = 333.8333...: 333.
    assert_eq!((e.state, e.xp, e.end(), e.planet, e.plot_index), (30, 333, true, 6, 3));
    let what = changed::NAME | changed::TEXT | changed::STATE | changed::PRIORITY | changed::PICTURE | changed::ENTRY | changed::PLOT_INDEX | changed::PLANET | changed::XP;
    assert_eq!(h.pending()[0].flags, changed::NEW | changed::TIME | what);
    assert_eq!(h.sent, [Sent::Updated { end: true, name: loc(5000) }]);
}

#[test]
fn setting_the_same_state_again_changes_nothing_but_the_flags_word() {
    let bytes = jrl();
    let r = File::new(&bytes).unwrap();
    let (mut j, mut h) = (Journal::default(), Fake::new());
    set_state(&mut j, &mut h, Some(&r), &plot("tutorial_garage"), 90, false).unwrap();
    h.player.as_mut().unwrap().pending.clear();
    set_state(&mut j, &mut h, Some(&r), &plot("tutorial_garage"), 90, false).unwrap();
    // Only ENTRY (the EntryList entry was found): nothing differed.
    assert_eq!(h.pending(), [Update { flags: changed::ENTRY, plot: plot("tutorial_garage"), unknown_low: false }]);
    // Row 1's 100 * 0.1f (0.100000001490116) + 0.5 = 10.50000001...: 10.
    assert_eq!(j.entries[0].xp, 10);
}

#[test]
fn the_journal_screen_open_sends_the_quest_at_once() {
    let bytes = jrl();
    let r = File::new(&bytes).unwrap();
    let (mut j, mut h) = (Journal::default(), Fake::new());
    h.player.as_mut().unwrap().immediate = 1;
    set_state(&mut j, &mut h, Some(&r), &plot("Tutorial_Garage"), 90, false).unwrap();
    let e = j.entries[0].clone();
    let quest = AddQuest {
        plot: plot("tutorial_garage"),
        state: 90,
        priority: 4,
        picture: 0,
        end: true,
        date: u32::MAX,
        time: u32::MAX,
        name: loc(132187),
        text: loc(126006),
        plot_index: 1,
        planet: -1,
        xp: e.xp,
    };
    assert_eq!(h.sent, [Sent::AddQuest(quest), Sent::Updated { end: true, name: loc(132187) }]);
    assert!(h.pending().is_empty());
}

#[test]
fn loading_sends_nothing_and_leaves_the_changed_flag_clear() {
    let bytes = jrl();
    let r = File::new(&bytes).unwrap();
    let (mut j, mut h) = (Journal::default(), Fake::new());
    set_state(&mut j, &mut h, Some(&r), &plot("tutorial_garage"), 10, true).unwrap();
    assert!(h.sent.is_empty());
    assert_eq!(j.entries[0].flags, 0);
    assert_eq!(h.pending()[0].flags, changed::NEW);
    set_date(&mut j, &mut h, &plot("tutorial_garage"), 3, true).unwrap();
    // Found, the entry there before: REMOVED cleared, DATE, LOADING.
    assert_eq!(h.pending()[0].flags, changed::NEW | changed::DATE | changed::LOADING);
}

#[test]
fn suppressed_updates_still_send_journal_updated() {
    let bytes = jrl();
    let r = File::new(&bytes).unwrap();
    let (mut j, mut h) = (Journal::default(), Fake::new());
    h.player.as_mut().unwrap().suppressed = 1;
    set_state(&mut j, &mut h, Some(&r), &plot("tutorial_garage"), 20, false).unwrap();
    assert!(h.pending().is_empty());
    assert_eq!(h.sent, [Sent::Updated { end: false, name: loc(132187) }]);
    set_date(&mut j, &mut h, &plot("tutorial_garage"), 1, false).unwrap();
    assert!(h.pending().is_empty());
}

#[test]
fn without_a_player_nothing_is_sent() {
    let bytes = jrl();
    let r = File::new(&bytes).unwrap();
    let (mut j, mut h) = (Journal::default(), Fake::new());
    h.player = None;
    set_state(&mut j, &mut h, Some(&r), &plot("tutorial_garage"), 20, false).unwrap();
    assert!(h.sent.is_empty());
    assert_eq!(j.entries[0].state, 20);
}

#[test]
fn a_player_without_journal_state_is_where_the_game_would_crash() {
    let bytes = jrl();
    let r = File::new(&bytes).unwrap();
    let (mut j, mut h) = (Journal::default(), Fake::new());
    h.no_state = true;
    assert_eq!(set_state(&mut j, &mut h, Some(&r), &plot("tutorial_garage"), 20, false), Err(Left));
    assert_eq!(set_date(&mut j, &mut h, &plot("x"), 1, false), Err(Left));
    assert_eq!(set_state(&mut j, &mut h, Some(&r), &plot("unknown"), 1, false), Ok(()));
}

#[test]
fn a_plot_global_jrl_lacks_keeps_its_old_state() {
    let bytes = jrl();
    let r = File::new(&bytes).unwrap();
    let (mut j, mut h) = (Journal::default(), Fake::new());
    // A new entry takes the state from the constructor's copy...
    set_state(&mut j, &mut h, Some(&r), &plot("NoSuchPlot"), 5, false).unwrap();
    assert_eq!((j.entries[0].state, j.entries[0].flags), (5, 0));
    // ...but an existing one is only changed inside a matching category.
    set_state(&mut j, &mut h, Some(&r), &plot("nosuchplot"), 9, false).unwrap();
    assert_eq!(j.entries[0].state, 5);
    assert!(h.sent.is_empty(), "no category: nothing unless the journal screen is open");
    assert!(h.pending().is_empty());
    h.player.as_mut().unwrap().immediate = 1;
    set_state(&mut j, &mut h, Some(&r), &plot("nosuchplot"), 9, false).unwrap();
    assert!(matches!(&h.sent[..], [Sent::AddQuest(q)] if q.state == 9 && q.plot == plot("nosuchplot")));
    // global.jrl not loaded: SetState returns before anything is sent.
    set_state(&mut j, &mut h, None, &plot("other"), 3, false).unwrap();
    assert_eq!(h.sent.len(), 1);
    assert_eq!(j.entries.len(), 2);
}

#[test]
fn an_id_global_jrl_lacks_leaves_text_xp_and_end_alone() {
    let bytes = jrl();
    let r = File::new(&bytes).unwrap();
    let (mut j, mut h) = (Journal::default(), Fake::new());
    set_state(&mut j, &mut h, Some(&r), &plot("dxn_quest"), 30, false).unwrap();
    h.player.as_mut().unwrap().pending.clear();
    set_state(&mut j, &mut h, Some(&r), &plot("dxn_quest"), 31, false).unwrap();
    let e = &j.entries[0];
    assert_eq!((e.state, e.text.strref, e.xp, e.end()), (31, 5001, 333, true));
    assert_eq!(h.pending()[0].flags, changed::STATE);
    // ID 40 has no XP_Percentage: the experience isn't read and stays.
    h.xp_rows.clear();
    set_state(&mut j, &mut h, Some(&r), &plot("dxn_quest"), 40, false).unwrap();
    assert!(h.xp_rows.is_empty());
    assert_eq!((j.entries[0].xp, j.entries[0].end(), j.entries[0].text.strref), (333, false, 5002));
}

#[test]
fn remove_takes_the_last_match_and_tells_the_player() {
    let (mut j, mut h) = (Journal::default(), Fake::new());
    for (p, s) in [("a", 1), ("b", 2), ("A", 3)] {
        j.add(Entry { plot: plot(p), state: s, name: loc(s as u32), flags: if s == 3 { flag::END } else { 0 }, ..Entry::default() });
    }
    remove(&mut j, &mut h, &plot("a")).unwrap();
    // Searched from the end.
    assert_eq!(j.entries.iter().map(|e| e.state).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(h.pending(), [Update { flags: changed::REMOVED, plot: plot("a"), unknown_low: false }]);
    assert_eq!(h.sent, [Sent::Updated { end: true, name: loc(3) }]);
    h.player.as_mut().unwrap().immediate = 1;
    remove(&mut j, &mut h, &plot("B")).unwrap();
    assert_eq!(h.sent[1], Sent::RemoveQuest { plot: plot("b") });
    assert_eq!(h.sent.len(), 2, "the journal screen open: no 'updated'");
    remove(&mut j, &mut h, &plot("zzz")).unwrap();
    assert_eq!(h.sent.len(), 2);
}

#[test]
fn the_array_grows_as_allocate_does() {
    let mut j = Journal::default();
    j.add(Entry::default());
    assert_eq!(j.capacity, 16);
    for _ in 0..16 {
        j.add(Entry::default());
    }
    assert_eq!((j.entries.len(), j.capacity), (17, 32));
    let mut u = Updates::default();
    u.add(Update { flags: 0, plot: None, unknown_low: false });
    assert_eq!(u.capacity, 16);
}

#[test]
fn the_constructor_and_the_lookups() {
    let e = Entry::default();
    assert_eq!((e.date, e.time, e.state, e.priority, e.picture, e.flags, e.plot_index, e.planet, e.xp), (u32::MAX, u32::MAX, -1, u32::MAX, 0xffff, 0, 0, -1, 0));
    assert_eq!((e.name.strref, e.plot.clone()), (u32::MAX, None));
    let mut j = Journal::default();
    j.add(Entry { plot: plot("q"), state: 7, xp: 40, ..Entry::default() });
    assert_eq!((j.state_of(&plot("Q")), j.xp_of(&plot("q")), j.state_of(&plot("r")), j.xp_of(&None)), (7, 40, 0, 0));
}

#[test]
fn compare_no_case_tells_null_from_empty() {
    assert!(same_nocase(&None, &None));
    assert!(!same_nocase(&None, &Some(Vec::new())));
    assert!(same_nocase(&Some(Vec::new()), &Some(Vec::new())));
    assert!(same_nocase(&plot("AbC_1"), &plot("aBc_1")));
    assert!(!same_nocase(&plot("ab"), &plot("abc")));
    assert!(!same_nocase(&plot("a@"), &plot("a`")), "'@' + 0x20 is '`' but '@' isn't a capital");
    assert_eq!(lower(&None), None);
    assert_eq!(lower(&plot("A[Z]")), plot("a[z]"));
}

#[test]
fn update_applies_the_flagged_fields_and_marks_the_entry() {
    let from = Entry { plot: plot("p"), name: loc(1), text: loc(2), date: 3, time: 4, state: 5, priority: 6, flags: flag::END, plot_index: 7, planet: 8, xp: 9, ..Entry::default() };
    let mut e = Entry::default();
    e.update(&from, changed::STATE | changed::XP);
    assert_eq!((e.plot.clone(), e.state, e.xp, e.name.strref, e.date, e.flags), (plot("p"), 5, 9, u32::MAX, u32::MAX, flag::CHANGED));
    let mut all = Entry::default();
    all.update(&from, changed::NEW);
    // Picture isn't one of Update's fields.
    assert_eq!(all, Entry { picture: 0xffff, flags: flag::END | flag::CHANGED, ..from });
}
