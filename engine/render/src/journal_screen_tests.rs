use super::*;

#[test]
fn the_filter_steps_over_priority_in_both_directions() {
    // : +1, 2 becomes 3, above 3 is 0.
    assert_eq!([0, 1, 2, 3].map(next_filter), [1, 3, 3, 0]);
    // : -1, 2 becomes 1, below 0 is 3.
    assert_eq!([0, 1, 2, 3].map(previous_filter), [3, 0, 1, 1]);
    // A full turn forward visits date, name, planet.
    let mut m = 0;
    let mut seen = Vec::new();
    for _ in 0..4 {
        m = next_filter(m);
        seen.push(m);
    }
    assert_eq!(seen, [1, 3, 0, 1]);
}

#[test]
fn the_marked_button_is_the_filters_own() {
    assert_eq!([0, 1, 2, 3, 4].map(marked_filter_button), [Some(0), Some(1), None, Some(2), None]);
}

#[test]
fn swapping_lists_carries_the_mode_over_and_sets_the_label_of_the_list_shown_next() {
    let mut j = Journal { active_mode: 1, completed_mode: 3, ..Journal::default() };
    // The active list shown: the completed list takes the active list's mode, the label is strref 0xbffa.
    let ops = j.input(0x27);
    assert_eq!(ops, [Op::ClearNew, Op::SwapLabel(0xbffa), Op::Rebuild, Op::Sound(0)]);
    assert!(j.completed);
    assert_eq!((j.active_mode, j.completed_mode), (1, 1));
    // And back: the active list takes the completed list's mode, label 0xbff9.
    j.completed_mode = 3;
    let ops = j.input(0x27);
    assert_eq!(ops, [Op::ClearNew, Op::SwapLabel(0xbff9), Op::Rebuild, Op::Sound(0)]);
    assert!(!j.completed);
    assert_eq!((j.active_mode, j.completed_mode), (3, 3));
}

#[test]
fn the_other_events_ask_what_the_cases_of_vfunction16_do() {
    let mut j = Journal::default();
    for e in [0x28, 0x2d, 0x2e, 0xdf] {
        assert_eq!(j.input(e), [Op::CloseMenu]);
    }
    assert_eq!(j.input(0x29), [Op::Sound(0), Op::OpenMessages]);
    assert_eq!(j.input(0x2a), [Op::Sound(1), Op::NextMember]);
    assert_eq!(j.input(0x39), [Op::ScrollDescription(0x31)]);
    assert_eq!(j.input(0x3a), [Op::ScrollDescription(0x32)]);
    assert!(j.input(0x31).is_empty());
}

#[test]
fn the_filter_keys_step_the_shown_lists_own_mode() {
    let mut j = Journal { active_mode: 0, completed_mode: 3, ..Journal::default() };
    // 0x30 is the next filter: by date goes to by name; the global follows.
    assert_eq!(j.input(0x30), [Op::Recolor, Op::Rebuild]);
    assert_eq!((j.filter, j.active_mode, j.completed_mode), (1, 1, 3));
    // 0x2f is the previous one.
    j.input(0x2f);
    assert_eq!((j.filter, j.active_mode), (0, 0));
    j.input(0x2f);
    assert_eq!((j.filter, j.active_mode), (3, 3));
    // With the completed list shown it is that list's mode that is stepped.
    j.completed = true;
    j.input(0x30);
    assert_eq!((j.filter, j.completed_mode, j.active_mode), (0, 0, 3));
}

#[test]
fn a_filter_button_sets_the_shown_list_and_recolours() {
    let mut j = Journal::default();
    assert_eq!(j.filter_button(3), [Op::Recolor]);
    assert_eq!((j.filter, j.active_mode), (3, 3));
    // A value that is not a mode is ignored by the list setter, but the global takes it.
    j.filter_button(7);
    assert_eq!((j.filter, j.active_mode), (7, 3));
}

#[test]
fn opening_starts_by_date_once_after_a_notice() {
    let mut j = Journal { filter: 1, ..Journal::default() };
    assert_eq!(j.opened(), [Op::Rebuild]);
    assert_eq!(j.active_mode, 1);
    j.reset_on_open = true;
    j.opened();
    assert_eq!(j.active_mode, 0);
    assert!(!j.reset_on_open);
    assert_eq!(j.filter, 1, "the global filter itself is kept");
    j.opened();
    assert_eq!(j.active_mode, 1);
}

#[test]
fn the_list_is_built_again_when_the_shown_lists_changed_flag_is_set() {
    let mut j = Journal::default();
    assert_eq!(j.update(true, false), [Op::Rebuild]);
    assert!(j.update(false, true).is_empty());
    j.completed = true;
    assert_eq!(j.update(false, true), [Op::Rebuild]);
    assert!(j.update(true, false).is_empty());
}

fn key(date: u32, time: u32, priority: u32, planet: i32, name: &str) -> Key {
    Key { date, time, priority, planet, name: name.as_bytes().to_vec() }
}

#[test]
fn world_times_compare_as_0x51afe0() {
    let day = 86_400_000;
    assert_eq!(compare_world_times(day, (3, 10), (3, 5)), 1);
    assert_eq!(compare_world_times(day, (3, 5), (3, 10)), -1);
    assert_eq!(compare_world_times(day, (3, 5), (3, 5)), 0);
    assert_eq!(compare_world_times(day, (4, 0), (3, 99)), 1);
    assert_eq!(compare_world_times(day, (3, 99), (4, 0)), -1);
    assert_eq!(compare_world_times(day, (3, day), (3, 5)), -2);
    assert_eq!(compare_world_times(day, (3, 5), (3, day + 1)), -2);
}

#[test]
fn the_selection_sort_puts_the_comparators_first_entry_first() {
    let day = u32::MAX;
    let keys = [key(5, 0, 2, 4, "Mira"), key(9, 0, 1, 2, "Atris"), key(7, 0, 3, 2, "Zez"), key(1, 0, 1, 9, "Dantooine")];
    // SortList replaces the candidate `best` by `j` when the comparator answers a negative number for (best, j).
    // By date: SortItemsByDate answers 1 when `best` is later, so the latest date is first (newest quest on top).
    assert_eq!(sort_order(&keys, 0, day), [1, 2, 0, 3]);
    // By name: answers -1 when best's name is greater, so the smallest name is first.
    assert_eq!(sort_order(&keys, 1, day), [1, 3, 0, 2]);
    // By priority: answers -1 when best's number is higher, so the lowest number is first; equal
    // numbers fall to the date, the later first (idx 1 before idx 3).
    assert_eq!(sort_order(&keys, 2, day), [1, 3, 0, 2]);
    // By planet: answers -1 when best's planet is lower, so the highest planet is first, then the date.
    assert_eq!(sort_order(&keys, 3, day), [3, 0, 1, 2]);
}

#[test]
fn an_empty_or_single_list_sorts_to_itself() {
    assert!(sort_order(&[], 0, 1).is_empty());
    assert_eq!(sort_order(&[Key::default()], 1, 1), [0]);
}

fn mirror() -> crate::journal_client::Journal {
    let mut j = crate::journal_client::Journal::new();
    let e = |flags: u8| tsl_journal::Entry { flags, ..tsl_journal::Entry::default() };
    j.active.entries = vec![e(0), e(tsl_journal::flag::CHANGED), e(0)];
    j.active.index = vec![2, 0, 1];
    j.active.changed = 1;
    j.completed.entries = vec![e(tsl_journal::flag::END | tsl_journal::flag::CHANGED)];
    j.completed.index = vec![0];
    j.completed.changed = 1;
    j
}

#[test]
fn the_shown_list_is_walked_in_its_sorted_order() {
    let mut j = mirror();
    assert_eq!(nth(&j.active, -1), None);
    assert_eq!(nth(&j.active, 3), None);
    assert_eq!(shown_entry(&j, false, 0), Some((false, 2)));
    assert_eq!(list_rows(&mut j, false), [(2, false), (0, false), (1, true)]);
    // The active list's changed flag cleared, the completed one's left.
    assert_eq!((j.active.changed, j.completed.changed), (0, 1));
    assert_eq!(list_rows(&mut j, true), [(0, true)]);
    assert_eq!(j.completed.changed, 0);
}

#[test]
fn the_rows_seen_lose_their_new_bit_when_the_panel_goes() {
    let mut j = mirror();
    let mut seen = Vec::new();
    note_seen(&mut seen, 2);
    note_seen(&mut seen, 2);
    note_seen(&mut seen, 7);
    assert_eq!(seen, [2, 7]);
    clear_seen(&mut j, false, &mut seen);
    // Row 2 is entry 1 (index [2, 0, 1]); row 7 is past the list.
    assert_eq!(j.active.entries[1].flags & tsl_journal::flag::CHANGED, 0);
    assert!(seen.is_empty());
}
