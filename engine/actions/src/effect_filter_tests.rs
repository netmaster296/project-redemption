use super::*;

#[derive(Clone)]
struct Effect {
    kind: u16,
    ints: [i32; 6],
    duration: i32,
}

struct List {
    effects: Vec<Effect>,
    starts: [usize; 2],
    ranks: Vec<(i32, i32)>,
}

impl EffectList for List {
    fn count(&mut self) -> Checked<usize> {
        Ok(self.effects.len())
    }
    fn kind(&mut self, i: usize) -> Checked<u16> {
        Ok(self.effects[i].kind)
    }
    fn integer(&mut self, i: usize, n: usize) -> Checked<i32> {
        Ok(self.effects[i].ints[n])
    }
    fn duration(&mut self, i: usize) -> Checked<i32> {
        Ok(self.effects[i].duration)
    }
    fn group_start(&mut self, kind: u8) -> Checked<usize> {
        Ok(self.starts[kind as usize - 1])
    }
    fn rank(&mut self, row: i32) -> Checked<Option<i32>> {
        Ok(self.ranks.iter().find(|r| r.0 == row).map(|r| r.1))
    }
}

fn e(kind: u16, amount: i32, rest: [i32; 4], duration: i32) -> Effect {
    Effect { kind, ints: [amount, rest[0], rest[1], rest[2], rest[3], 0], duration }
}

fn list(effects: Vec<Effect>) -> List {
    List { effects, starts: [0, 0], ranks: vec![] }
}

#[test]
fn of_alike_attack_effects_the_strongest_is_kept_in_the_first_ones_place() {
    // 0 and 1 alike (a -1 duration matches any), 1 stronger; 2 another type; 3 another integer.
    let mut l = list(vec![e(10, 2, [1, 2, 3, 4], 6), e(10, 5, [1, 2, 3, 4], -1), e(11, 1, [1, 2, 3, 4], 6), e(10, 9, [1, 2, 3, 9], 6)]);
    assert_eq!(get_filtered_effect_list(&mut l, 1), Ok(vec![1, 2, 3]));
    // A weaker later effect leaves the first.
    let mut l = list(vec![e(10, 5, [1, 2, 3, 4], 6), e(10, 2, [1, 2, 3, 4], 6)]);
    assert_eq!(get_filtered_effect_list(&mut l, 1), Ok(vec![0]));
    // Equal amounts keep the first (the replacement needs a greater one).
    let mut l = list(vec![e(10, 5, [1, 2, 3, 4], 6), e(10, 5, [1, 2, 3, 4], 6)]);
    assert_eq!(get_filtered_effect_list(&mut l, 1), Ok(vec![0]));
}

#[test]
fn durations_must_match_unless_one_is_minus_one() {
    let mut l = list(vec![e(10, 2, [0; 4], 6), e(10, 5, [0; 4], 7)]);
    assert_eq!(get_filtered_effect_list(&mut l, 1), Ok(vec![0, 1]));
    let mut l = list(vec![e(10, 2, [0; 4], 6), e(10, 5, [0; 4], -1)]);
    assert_eq!(get_filtered_effect_list(&mut l, 1), Ok(vec![1]));
}

#[test]
fn the_group_runs_from_its_start_to_the_first_type_past_the_limit() {
    // Starts at 1; type 12 (past 11) ends the run; the type 10 after it is never seen.
    let mut l = list(vec![e(10, 9, [0; 4], 1), e(10, 1, [0; 4], 1), e(12, 0, [0; 4], 1), e(10, 3, [0; 4], 2)]);
    l.starts = [1, 0];
    assert_eq!(get_filtered_effect_list(&mut l, 1), Ok(vec![1]));
    // Other types inside the run (below 10) are skipped.
    let mut l = list(vec![e(3, 0, [0; 4], 1), e(10, 1, [0; 4], 1)]);
    assert_eq!(get_filtered_effect_list(&mut l, 1), Ok(vec![1]));
}

#[test]
fn damage_effects_are_ranked_by_the_rules_table_and_compare_five_integers() {
    let mut l = list(vec![e(13, 100, [1, 2, 3, 4], 5), e(13, 200, [1, 2, 3, 4], 5)]);
    // Integer 0 is the row: the rank of 100 is 1, of 200 is 4: the second wins.
    l.ranks = vec![(100, 1), (200, 4)];
    assert_eq!(get_filtered_effect_list(&mut l, 2), Ok(vec![1]));
    l.ranks = vec![(100, 4), (200, 4)];
    assert_eq!(get_filtered_effect_list(&mut l, 2), Ok(vec![0]));
    // No rank (the engine's uninitialized local): declined.
    l.ranks = vec![];
    assert_eq!(get_filtered_effect_list(&mut l, 2), Err(Decline));
    // Integer 5 differs: apart (kind 1 does not look at it).
    let mut a = e(13, 100, [1, 2, 3, 4], 5);
    let mut b = e(13, 200, [1, 2, 3, 4], 5);
    a.ints[5] = 1;
    b.ints[5] = 2;
    let mut l = list(vec![a.clone(), b.clone()]);
    assert_eq!(get_filtered_effect_list(&mut l, 2), Ok(vec![0, 1]));
    a.kind = 10;
    b.kind = 10;
    let mut l = list(vec![a, b]);
    assert_eq!(get_filtered_effect_list(&mut l, 1), Ok(vec![1]));
}

#[test]
fn other_kinds_and_empty_lists_answer_nothing() {
    let mut l = list(vec![e(10, 1, [0; 4], 1)]);
    assert_eq!(get_filtered_effect_list(&mut l, 0), Ok(vec![]));
    assert_eq!(get_filtered_effect_list(&mut l, 3), Ok(vec![]));
    assert_eq!(get_filtered_effect_list(&mut list(vec![]), 1), Ok(vec![]));
}
