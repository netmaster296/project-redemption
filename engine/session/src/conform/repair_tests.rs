use super::*;

fn l(id: u32) -> Listing {
    Listing { id, mask: 0b11_1111, position: false, repairable: true }
}

fn mark(seq: u32, now_ms: u64, listed: &[u32], differing: &[(u32, Kind)]) -> Judgment {
    Judgment { seq, now_ms, listed: listed.iter().map(|&i| l(i)).collect(), differing: differing.to_vec() }
}

/// Scenes where everything differs would trip the group breaker first; these tests are about the ladder.
fn no_breaker() -> Params {
    Params { breaker_ratio_percent: 100, ..Params::default() }
}

fn vitals() -> Kind {
    Kind::Group(1)
}

fn forgets(events: &[Event]) -> Vec<(Vec<u32>, Level)> {
    events.iter().filter_map(|e| if let Event::Forget { ids, level } = e { Some((ids.clone(), *level)) } else { None }).collect()
}

fn run(c: &mut Controller, seq: u32, t: u64, listed: &[u32], differing: &[(u32, Kind)]) -> Vec<Event> {
    c.judge(&mark(seq, t, listed, differing))
}

// --- the table --------------------------------------------------------------------------------------------------------

#[test]
fn the_safe_type_table_is_the_four_handlers_and_the_creature() {
    assert_eq!(add_safety(TYPE_CREATURE), Add::Safe);
    // : the item path unequips and adds to the AI list again.
    assert_eq!(add_safety(TYPE_ITEM), Add::Unsafe);
    // : no look-up; a second object under the id.
    assert_eq!(add_safety(TYPE_AREA_OF_EFFECT), Add::Unsafe);
    assert_eq!(add_safety(TYPE_PLACEABLE), Add::ReadSafe);
    assert_eq!(add_safety(TYPE_DOOR), Add::ReadSafe);
    assert_eq!(add_safety(TYPE_TRIGGER), Add::Unread);
    assert_eq!(add_safety(0), Add::Unread);
    assert_eq!(add_safety(200), Add::Unread);
    let allowed: Vec<u8> = (0..=255u8).filter(|&t| may_forget(t)).collect();
    assert_eq!(allowed, [TYPE_CREATURE], "only a type whose repeated 'A' is Safe may be forgotten");
    // Every type a Mark may list has a row, and the rows are unique.
    for t in 0..=255u8 {
        if crate::conform::sync::known_type(t) {
            assert!(ADD_TABLE.iter().any(|f| f.object_type == t), "type {t}");
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    assert!(ADD_TABLE.iter().all(|f| seen.insert(f.object_type) && !f.why.is_empty()));
}

// --- hysteresis -------------------------------------------------------------------------------------------------------

#[test]
fn one_listing_is_not_enough_and_two_in_a_row_are() {
    let mut c = Controller::new(Params::default());
    assert!(run(&mut c, 1, 1000, &[7, 8], &[(7, vitals())]).is_empty());
    assert_eq!(c.streak_of(7, vitals()), 1);
    let e = run(&mut c, 2, 2000, &[7, 8], &[(7, vitals())]);
    assert_eq!(forgets(&e), vec![(vec![7], Level::L2)]);
    // The forget starts the count over.
    assert_eq!(c.streak_of(7, vitals()), 0);
}

#[test]
fn a_clean_listing_between_resets_the_count() {
    let mut c = Controller::new(Params::default());
    assert!(run(&mut c, 1, 1000, &[7], &[(7, vitals())]).is_empty());
    assert!(run(&mut c, 2, 2000, &[7], &[]).is_empty());
    assert!(run(&mut c, 3, 3000, &[7], &[(7, vitals())]).is_empty());
    assert_eq!(c.streak_of(7, vitals()), 1);
}

#[test]
fn a_mark_that_did_not_list_the_object_neither_counts_nor_resets() {
    let mut c = Controller::new(Params::default());
    run(&mut c, 1, 1000, &[7], &[(7, vitals())]);
    // A far object, in another part of the sweep: not listed.
    assert!(run(&mut c, 2, 2000, &[8], &[]).is_empty());
    assert_eq!(c.streak_of(7, vitals()), 1);
    let e = run(&mut c, 3, 3000, &[7], &[(7, vitals())]);
    assert_eq!(forgets(&e).len(), 1);
}

#[test]
fn another_group_does_not_continue_a_streak() {
    let mut c = Controller::new(Params::default());
    run(&mut c, 1, 1000, &[7], &[(7, Kind::Group(1))]);
    assert!(run(&mut c, 2, 2000, &[7], &[(7, Kind::Group(2))]).is_empty());
    assert_eq!(c.streak_of(7, Kind::Group(1)), 0);
    assert_eq!(c.streak_of(7, Kind::Group(2)), 1);
}

#[test]
fn a_difference_the_report_names_on_an_unlisted_id_is_ignored() {
    let mut c = Controller::new(Params::default());
    run(&mut c, 1, 1000, &[7], &[(99, vitals())]);
    run(&mut c, 2, 2000, &[7], &[(99, vitals())]);
    assert_eq!(c.streak_of(99, vitals()), 0);
}

#[test]
fn an_object_that_cannot_be_forgotten_never_ripens() {
    let mut c = Controller::new(Params::default());
    let mut j = mark(1, 1000, &[7], &[(7, vitals())]);
    j.listed[0].repairable = false;
    assert!(c.judge(&j).is_empty());
    j.seq = 2;
    j.now_ms = 2000;
    assert!(c.judge(&j).is_empty());
    assert_eq!(c.streak_of(7, vitals()), 2);
}

#[test]
fn old_streaks_are_forgotten() {
    let mut c = Controller::new(Params::default());
    run(&mut c, 1, 1000, &[7], &[(7, vitals())]);
    // 3 minutes pass with nothing about 7 (it was not listed), then it differs once.
    run(&mut c, 2, 181_000, &[8], &[]);
    assert_eq!(c.streak_of(7, vitals()), 0);
}

// --- the ladder -------------------------------------------------------------------------------------------------------

#[test]
fn two_to_eight_ripe_objects_are_one_set() {
    let mut c = Controller::new(Params::default());
    let ids: Vec<u32> = (1..=5).collect();
    let d: Vec<(u32, Kind)> = ids.iter().map(|&i| (i, vitals())).collect();
    run(&mut c, 1, 1000, &ids, &d);
    let e = run(&mut c, 2, 2000, &ids, &d);
    assert_eq!(forgets(&e), vec![(ids, Level::L3)]);
}

#[test]
fn more_than_eight_ripe_objects_forget_the_view() {
    let mut c = Controller::new(Params::default());
    let ids: Vec<u32> = (1..=9).collect();
    let d: Vec<(u32, Kind)> = ids.iter().map(|&i| (i, vitals())).collect();
    run(&mut c, 1, 1000, &ids, &d);
    let e = run(&mut c, 2, 2000, &ids, &d);
    assert_eq!(e, vec![Event::ForgetView { candidates: ids }]);
}

#[test]
fn a_set_that_still_differs_three_marks_later_forgets_the_view() {
    let mut c = Controller::new(Params::default());
    let ids = [1, 2, 3];
    let d: Vec<(u32, Kind)> = ids.iter().map(|&i| (i, vitals())).collect();
    run(&mut c, 1, 1000, &ids, &d);
    let e = run(&mut c, 2, 2000, &ids, &d);
    assert_eq!(forgets(&e).len(), 1);
    // Marks 3 and 4 do not list them (the skip window); 5 and 6 do, and they differ still.
    assert!(run(&mut c, 3, 3000, &[], &[]).is_empty());
    assert!(run(&mut c, 4, 4000, &[], &[]).is_empty());
    assert!(run(&mut c, 5, 5000, &ids, &d).is_empty());
    let e = run(&mut c, 6, 6000, &ids, &d);
    assert_eq!(e, vec![Event::ForgetView { candidates: vec![1, 2, 3] }]);
}

#[test]
fn a_set_that_mended_does_not_escalate() {
    let mut c = Controller::new(Params::default());
    let ids = [1, 2];
    let d: Vec<(u32, Kind)> = ids.iter().map(|&i| (i, vitals())).collect();
    run(&mut c, 1, 1000, &ids, &d);
    run(&mut c, 2, 2000, &ids, &d);
    run(&mut c, 3, 3000, &[], &[]);
    run(&mut c, 4, 4000, &[], &[]);
    let e = run(&mut c, 5, 5000, &ids, &[]);
    assert_eq!(e.iter().filter(|e| matches!(e, Event::Repaired { .. })).count(), 2);
    assert!(run(&mut c, 6, 6000, &ids, &[]).is_empty());
}

#[test]
fn a_repair_is_reported_with_its_time() {
    let mut c = Controller::new(Params::default());
    run(&mut c, 1, 1000, &[7], &[(7, vitals())]);
    run(&mut c, 2, 2000, &[7], &[(7, vitals())]);
    let e = run(&mut c, 5, 5400, &[7], &[]);
    assert_eq!(e, vec![Event::Repaired { id: 7, after_ms: 3400 }]);
    // Once.
    assert!(run(&mut c, 6, 6400, &[7], &[]).is_empty());
}

#[test]
fn the_view_is_forgotten_at_most_once_in_two_minutes() {
    let mut c = Controller::new(no_breaker());
    let ids: Vec<u32> = (1..=9).collect();
    let d: Vec<(u32, Kind)> = ids.iter().map(|&i| (i, vitals())).collect();
    run(&mut c, 1, 1000, &ids, &d);
    assert!(matches!(run(&mut c, 2, 2000, &ids, &d)[0], Event::ForgetView { .. }));
    run(&mut c, 3, 3000, &ids, &d);
    let e = run(&mut c, 4, 4000, &ids, &d);
    assert!(!e.iter().any(|e| matches!(e, Event::ForgetView { .. })));
    assert!(e.iter().any(|e| matches!(e, Event::Throttled { why, .. } if why.contains("L4"))));
    // The set of eight that goes instead.
    assert_eq!(forgets(&e)[0].0.len(), 8);
    // Two minutes on it may.
    run(&mut c, 50, 121_000, &ids, &d);
    assert!(run(&mut c, 51, 122_500, &ids, &d).iter().any(|e| matches!(e, Event::ForgetView { .. })));
}

#[test]
fn the_view_is_the_ladders_top_and_its_own_failure_is_only_evidence() {
    let mut c = Controller::new(Params::default());
    let ids: Vec<u32> = (1..=9).collect();
    let d: Vec<(u32, Kind)> = ids.iter().map(|&i| (i, vitals())).collect();
    run(&mut c, 1, 1000, &ids, &d);
    run(&mut c, 2, 2000, &ids, &d);
    // Three Marks after the L4 (seq 2), a third of them still differ.
    let some: Vec<(u32, Kind)> = d.iter().copied().take(3).collect();
    let e = run(&mut c, 5, 5000, &ids, &some);
    assert!(e.contains(&Event::Structural { differ: 3, listed: 9 }));
    // Once.
    assert!(!run(&mut c, 6, 6000, &ids, &some).iter().any(|e| matches!(e, Event::Structural { .. })));
}

#[test]
fn few_differing_after_the_view_is_not_structural() {
    let mut c = Controller::new(Params::default());
    let ids: Vec<u32> = (1..=9).collect();
    let d: Vec<(u32, Kind)> = ids.iter().map(|&i| (i, vitals())).collect();
    run(&mut c, 1, 1000, &ids, &d);
    run(&mut c, 2, 2000, &ids, &d);
    let e = run(&mut c, 5, 5000, &ids, &[(1, vitals())]);
    assert!(!e.iter().any(|e| matches!(e, Event::Structural { .. })));
}

// --- budgets ----------------------------------------------------------------------------------------------------------

#[test]
fn the_fourth_forget_of_one_object_in_a_minute_makes_it_stubborn() {
    let mut c = Controller::new(Params::default());
    let mut t = 0;
    let mut seq = 0;
    let mut forgot = 0;
    let mut stubborn = None;
    for _ in 0..6 {
        for _ in 0..2 {
            seq += 1;
            t += 1000;
            for e in run(&mut c, seq, t, &[7], &[(7, vitals())]) {
                match e {
                    Event::Forget { .. } => forgot += 1,
                    Event::Stubborn { id, repairs, until_ms } => stubborn = Some((id, repairs, until_ms, t)),
                    _ => {}
                }
            }
        }
    }
    assert_eq!(forgot, 3);
    let (id, repairs, until, at) = stubborn.expect("stubborn");
    assert_eq!((id, repairs), (7, 3));
    assert_eq!(until, at + 300_000);
    assert!(c.is_stubborn(7, at + 1000));
    // Left alone: another two differing listings do nothing.
    run(&mut c, 90, at + 2000, &[7], &[(7, vitals())]);
    assert!(run(&mut c, 91, at + 3000, &[7], &[(7, vitals())]).is_empty());
    // After five minutes it is eligible again.
    assert!(!c.is_stubborn(7, until + 1));
}

#[test]
fn forgets_spread_over_a_minute_do_not_make_an_object_stubborn() {
    let mut c = Controller::new(Params::default());
    let mut t = 0u64;
    let mut seq = 0;
    for _ in 0..6 {
        seq += 1;
        run(&mut c, seq, t, &[7], &[(7, vitals())]);
        seq += 1;
        let e = run(&mut c, seq, t + 1000, &[7], &[(7, vitals())]);
        assert_eq!(forgets(&e).len(), 1);
        t += 25_000;
    }
}

#[test]
fn the_per_second_budget_caps_a_burst() {
    let mut c = Controller::new(Params { per_second: 2, l3_max: 8, ..Params::default() });
    let ids: Vec<u32> = (1..=5).collect();
    let d: Vec<(u32, Kind)> = ids.iter().map(|&i| (i, vitals())).collect();
    run(&mut c, 1, 1000, &ids, &d);
    let e = run(&mut c, 2, 2000, &ids, &d);
    assert_eq!(forgets(&e), vec![(vec![1, 2], Level::L3)]);
    assert!(e.contains(&Event::Throttled { count: 3, why: "per second" }));
    // The ones left over are still ripe at the next Mark, and the next second has room.
    let e = run(&mut c, 3, 3200, &ids[2..], &d[2..]);
    assert_eq!(forgets(&e), vec![(vec![3, 4], Level::L3)]);
}

#[test]
fn the_per_minute_budget_caps_a_guest() {
    let mut c = Controller::new(Params { per_second: 8, per_minute: 4, l3_max: 8, ..Params::default() });
    let mut seq = 0;
    let mut total = 0;
    let mut throttled = false;
    // Ten different objects, each differing once and then twice, one pair every 2 s.
    for id in 1..=10u32 {
        seq += 1;
        run(&mut c, seq, u64::from(seq) * 2000, &[id], &[(id, vitals())]);
        seq += 1;
        for e in run(&mut c, seq, u64::from(seq) * 2000, &[id], &[(id, vitals())]) {
            match e {
                Event::Forget { ids, .. } => total += ids.len(),
                Event::Throttled { why, .. } => throttled = why == "per minute",
                _ => {}
            }
        }
    }
    assert_eq!(total, 4);
    assert!(throttled);
}

#[test]
fn a_forget_that_did_not_happen_is_not_charged() {
    let mut c = Controller::new(Params { per_minute: 1, ..Params::default() });
    run(&mut c, 1, 1000, &[7], &[(7, vitals())]);
    assert_eq!(forgets(&run(&mut c, 2, 2000, &[7], &[(7, vitals())])).len(), 1);
    c.unforgotten(7);
    run(&mut c, 3, 3000, &[7], &[(7, vitals())]);
    assert_eq!(forgets(&run(&mut c, 4, 4000, &[7], &[(7, vitals())])).len(), 1);
}

// --- the breakers -----------------------------------------------------------------------------------------------------

#[test]
fn a_group_that_differs_for_a_third_of_its_comparisons_is_log_only_for_the_session() {
    let mut c = Controller::new(Params::default());
    let ids: Vec<u32> = (1..=10).collect();
    // 4 of 10 differ in vitals on each of three Marks: 12 of 30 = 40 %.
    let d: Vec<(u32, Kind)> = (1..=4).map(|i| (i, vitals())).collect();
    let mut opened = None;
    let mut forgot = 0;
    for seq in 1..=3u32 {
        for e in run(&mut c, seq, u64::from(seq) * 1000, &ids, &d) {
            match e {
                Event::BreakerOpen { slot, differ, compared } => opened = Some((seq, slot, differ, compared)),
                Event::Forget { .. } | Event::ForgetView { .. } => forgot += 1,
                _ => {}
            }
        }
    }
    // 20 comparisons are needed: two Marks (20 compared, 8 differ = 40 %) open it on the second.
    assert_eq!(opened, Some((2, 1, 8, 20)));
    assert!(c.breaker_open(1));
    assert!(!c.breaker_open(2));
    // The streaks were two long at the second Mark, and the same judgment opened the breaker first.
    assert_eq!(forgot, 0);
    // It stays open: no repair for vitals however long it differs; another group still repairs.
    for seq in 4..=8u32 {
        assert!(forgets(&run(&mut c, seq, u64::from(seq) * 1000, &ids, &d)).is_empty());
    }
    let g = [(9u32, Kind::Group(2))];
    run(&mut c, 20, 20_000, &ids, &g);
    assert_eq!(forgets(&run(&mut c, 21, 21_000, &ids, &g)), vec![(vec![9], Level::L2)]);
}

#[test]
fn a_small_scene_cannot_trip_a_breaker() {
    let mut c = Controller::new(Params::default());
    // 2 of 3 differ on every Mark, but there are never 20 comparisons in the window... until many Marks
    // pass; the window is 10 Marks of 3 objects = 30 comparisons, so it does trip. Fewer Marks do not.
    let d = [(1, vitals()), (2, vitals())];
    let mut opened = false;
    for seq in 1..=6u32 {
        opened |= run(&mut c, seq, u64::from(seq) * 1000, &[1, 2, 3], &d).iter().any(|e| matches!(e, Event::BreakerOpen { .. }));
    }
    assert!(!opened, "18 comparisons is below the 20 the breaker needs");
    assert!(!c.breaker_open(1));
}

#[test]
fn the_breaker_counts_only_the_window() {
    let mut c = Controller::new(Params { window_marks: 3, ..Params::default() });
    let ids: Vec<u32> = (1..=10).collect();
    let d: Vec<(u32, Kind)> = (1..=4).map(|i| (i, vitals())).collect();
    // One bad Mark (4 of 10), then many clean ones: the window forgets it.
    run(&mut c, 1, 1000, &ids, &d);
    for seq in 2..=12u32 {
        run(&mut c, seq, u64::from(seq) * 1000, &ids, &[]);
    }
    assert!(!c.breaker_open(1));
}

#[test]
fn the_guest_that_turns_many_objects_stubborn_is_left_alone() {
    let mut c = Controller::new(Params { breaker_ratio_percent: 100, stubborn_trip: 3, per_object_per_minute: 1, l3_max: 8, per_second: 100, per_minute: 100, ..Params::default() });
    let ids: Vec<u32> = (1..=8).collect();
    let d: Vec<(u32, Kind)> = ids.iter().map(|&i| (i, Kind::Group(2))).collect();
    let mut paused = None;
    let mut t = 0u64;
    for seq in 1..=12u32 {
        t += 1000;
        // The skip window keeps them out of two Marks after a forget; list them anyway: the point is the count.
        for e in run(&mut c, seq, t, &ids, &d) {
            if let Event::GuestPaused { until_ms, .. } = e {
                paused = Some(until_ms);
            }
        }
        if paused.is_some() {
            break;
        }
    }
    let until = paused.expect("paused");
    assert!(c.paused(t + 1));
    assert!(!c.paused(until));
    // While paused nothing is forgotten.
    let e = run(&mut c, 40, t + 5000, &[200], &[(200, Kind::Group(2))]);
    let e2 = run(&mut c, 41, t + 6000, &[200], &[(200, Kind::Group(2))]);
    assert!(forgets(&e).is_empty() && forgets(&e2).is_empty());
}

#[test]
fn three_views_in_ten_minutes_pause_the_guest() {
    let mut c = Controller::new(Params { breaker_ratio_percent: 100, l4_every_ms: 1000, ..Params::default() });
    let ids: Vec<u32> = (1..=9).collect();
    let d: Vec<(u32, Kind)> = ids.iter().map(|&i| (i, vitals())).collect();
    let mut views = 0;
    let mut paused = false;
    let mut seq = 0;
    for round in 0..4u64 {
        for _ in 0..2 {
            seq += 1;
            for e in run(&mut c, seq, 10_000 + round * 100_000 + u64::from(seq), &ids, &d) {
                match e {
                    Event::ForgetView { .. } => views += 1,
                    Event::GuestPaused { .. } => paused = true,
                    _ => {}
                }
            }
        }
    }
    assert!(paused);
    assert_eq!(views, 3, "the third pauses the guest; the fourth never happens");
}

#[test]
fn a_quiet_window_voids_the_counts_but_not_the_budgets() {
    let mut c = Controller::new(Params::default());
    run(&mut c, 1, 1000, &[7], &[(7, vitals())]);
    run(&mut c, 2, 2000, &[7], &[(7, vitals())]);
    c.quiet();
    assert_eq!(c.streak_of(7, vitals()), 0);
    // A new load: the first listing counts one again.
    assert!(run(&mut c, 3, 9000, &[7], &[(7, vitals())]).is_empty());
    // The forget at 2 s still counts toward the object's three a minute.
    run(&mut c, 4, 10_000, &[7], &[(7, vitals())]);
    assert_eq!(c.history.get(&7).map(Vec::len), Some(2));
}

#[test]
fn position_and_missing_client_are_repaired_like_a_group() {
    let mut c = Controller::new(Params::default());
    run(&mut c, 1, 1000, &[7, 8], &[(7, Kind::Position), (8, Kind::MissingClient)]);
    let e = run(&mut c, 2, 2000, &[7, 8], &[(7, Kind::Position), (8, Kind::MissingClient)]);
    assert_eq!(forgets(&e), vec![(vec![7, 8], Level::L3)]);
    assert_eq!(Kind::Position.slot(), 7);
    assert_eq!(Kind::MissingClient.slot(), 8);
    assert_eq!(slot_name(Kind::Group(1).slot()), "vitals");
}

#[test]
fn garbage_judgments_never_panic() {
    let mut c = Controller::new(Params::default());
    let mut x = 0x1234_5678u32;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x
    };
    let mut t = 0u64;
    for seq in 0..3000u32 {
        t += u64::from(next() % 3000);
        let n = (next() % 14) as usize;
        let listed: Vec<Listing> = (0..n).map(|_| Listing { id: next() % 20, mask: next() as u8, position: next() % 2 == 0, repairable: next() % 4 != 0 }).collect();
        let differing: Vec<(u32, Kind)> = (0..next() % 10).map(|_| (next() % 24, [Kind::Group((next() % 9) as u8), Kind::Position, Kind::MissingClient][(next() % 3) as usize])).collect();
        let events = c.judge(&Judgment { seq, now_ms: t, listed, differing });
        for e in &events {
            if let Event::Forget { ids, .. } = e {
                assert!(ids.len() <= 8 && ids.windows(2).all(|w| w[0] < w[1]));
            }
        }
        if next() % 40 == 0 {
            c.quiet();
        }
        if next() % 25 == 0 {
            c.unforgotten(next() % 20);
        }
    }
}
