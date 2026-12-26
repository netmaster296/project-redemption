use super::*;
use tsl_world::encounter::EncounterCreature;
use tsl_world::{Encounter, ObjectId};

#[derive(Default)]
struct Mock {
    rands: Vec<i32>,
    drawn: usize,
    now: (u32, u32),
    posted: Vec<u16>,
    area: Vec<(u32, [f32; 3], u8, bool)>,
    placed: Vec<(u32, [f32; 3])>,
    orient: Vec<[f32; 3]>,
    create_ok: bool,
    safe_ok: bool,
    non_visible: u32,
    non_visible_out: [f32; 3],
    created: Vec<[u8; 16]>,
    discarded: usize,
    players: i32,
    levels: Vec<u32>,
    party: Option<bool>,
    player: bool,
}

impl Env for Mock {
    fn rand(&mut self) -> i32 {
        self.drawn += 1;
        self.rands.remove(0)
    }
    fn world_time(&mut self) -> (u32, u32) {
        self.now
    }
    fn subtract(&mut self, a: (u32, u32), b: (u32, u32)) -> (u32, u32) {
        (a.0.wrapping_sub(b.0), a.1.wrapping_sub(b.1))
    }
    fn post_signal(&mut self, kind: u16) {
        self.posted.push(kind);
    }
    fn run_actions(&mut self, _: (u32, u32)) {}
    fn in_area(&mut self) -> bool {
        true
    }
    fn area_len(&mut self) -> usize {
        self.area.len()
    }
    fn area_object(&mut self, i: usize) -> u32 {
        self.area[i].0
    }
    fn first_by_x(&mut self, x: f32) -> Option<usize> {
        self.area.iter().position(|a| a.1[0] >= x)
    }
    fn area_players(&mut self) -> i32 {
        self.players
    }
    fn creature_position(&mut self, id: u32) -> Option<[f32; 3]> {
        self.area.iter().find(|a| a.0 == id).map(|a| a.1)
    }
    fn standing(&mut self, c: u32) -> u8 {
        self.area.iter().find(|a| a.0 == c).map_or(0, |a| a.2)
    }
    fn is_dead(&mut self, c: u32) -> bool {
        self.area.iter().find(|a| a.0 == c).is_some_and(|a| a.3)
    }
    fn is_player(&mut self, _: u32) -> bool {
        self.player
    }
    fn party_member(&mut self, _: u32) -> Option<bool> {
        self.party
    }
    fn create(&mut self, r: &[u8; 16]) -> Option<u32> {
        self.created.push(*r);
        self.create_ok.then_some(0x100)
    }
    fn bind(&mut self, _: u32) {}
    fn discard(&mut self, _: u32) {
        self.discarded += 1;
    }
    fn safe_location(&mut self, _: u32, p: [f32; 3], _: f32, out: &mut [f32; 3]) -> u32 {
        *out = p;
        u32::from(self.safe_ok)
    }
    fn non_visible_location(&mut self, _: u32, _: [f32; 3], _: f32, out: &mut [f32; 3]) -> u32 {
        *out = self.non_visible_out;
        self.non_visible
    }
    fn height(&mut self, p: [f32; 3]) -> f32 {
        p[2] + 1.0
    }
    fn add_to_area(&mut self, c: u32, at: [f32; 3]) {
        self.placed.push((c, at));
    }
    fn set_ai_level(&mut self, _: u32, l: u32) {
        self.levels.push(l);
    }
    fn set_orientation(&mut self, _: u32, d: [f32; 3]) {
        self.orient.push(d);
    }
}

fn name(s: &str) -> [u8; 16] {
    let mut r = [0; 16];
    r[..s.len()].copy_from_slice(s.as_bytes());
    r
}

fn creature(s: &str, single: u32, guaranteed: u32) -> EncounterCreature {
    EncounterCreature { resref: name(s), cr: 1.0f32.to_bits(), single_spawn: single, guaranteed }
}

fn square() -> Encounter {
    let mut e = Encounter::new(ObjectId(0x90), &tsl_world::NoRules);
    e.active = 1;
    let p = |x: f32, y: f32| [x.to_bits(), y.to_bits(), 0];
    e.points = vec![p(0.0, 0.0), p(10.0, 0.0), p(10.0, 10.0), p(0.0, 10.0)];
    e.indices = (0..4).map(Some).collect();
    e.bounds = [0.0f32, 10.0, 0.0, 10.0].map(f32::to_bits);
    e
}

#[test]
fn polygon() {
    let e = square();
    assert!(in_polygon(&e, 5.0, 5.0));
    assert!(!in_polygon(&e, 15.0, 5.0));
    assert!(!in_polygon(&e, -1.0, 5.0));
}

#[test]
fn choose_singles_then_guaranteed_then_random() {
    let mut e = square();
    e.rec_creatures = 2;
    e.max_creatures = 6;
    e.creatures = vec![creature("boss", 1, 0), creature("a", 0, 2), creature("b", 0, 0)];
    let rt = Runtime::new(&e);
    // rand 3 % 5 + 2 = 5: the boss, two of a, then two random picks among a and b (1, 0).
    let mut m = Mock { rands: vec![3, 1, 0], ..Mock::default() };
    let got = choose(&e, &rt, &mut m).unwrap();
    let names: Vec<_> = got.iter().map(|s| s.resref).collect();
    assert_eq!(names, [name("boss"), name("a"), name("a"), name("b"), name("a")]);
    assert_eq!(m.drawn, 3);
    // One chosen: the boss, drawing once.
    let mut m = Mock { rands: vec![0], ..Mock::default() };
    e.rec_creatures = 1;
    e.max_creatures = 1;
    assert_eq!(choose(&e, &Runtime::new(&e), &mut m).unwrap().len(), 1);
    assert_eq!(m.drawn, 1);
    // All single: no more draws.
    e.creatures = vec![creature("x", 1, 0), creature("y", 1, 0)];
    e.rec_creatures = 5;
    e.max_creatures = 5;
    let mut m = Mock { rands: vec![0], ..Mock::default() };
    assert_eq!(choose(&e, &Runtime::new(&e), &mut m).unwrap().len(), 2);
    // A zero span is the game's divide error.
    e.rec_creatures = 3;
    e.max_creatures = 2;
    assert!(choose(&e, &Runtime::new(&e), &mut Mock { rands: vec![0], ..Mock::default() }).is_err());
}

fn enemy(id: u32, x: f32, y: f32) -> (u32, [f32; 3], u8, bool) {
    (id, [x, y, 0.0], 2, false)
}

#[test]
fn entering_starts_and_fills() {
    let mut e = square();
    e.rec_creatures = 2;
    e.max_creatures = 2;
    e.creatures = vec![creature("g", 0, 0)];
    let mut rt = Runtime::new(&e);
    let mut m = Mock { rands: vec![0, 0, 0], area: vec![enemy(1, 5.0, 5.0), enemy(2, 50.0, 5.0)], ..Mock::default() };
    try_start(&mut e, &mut rt, &mut m, INVALID).unwrap();
    assert_eq!((e.started, rt.inside.clone(), rt.spawn_list.len()), (1, vec![1], 2));
    // Started encounters don't scan again.
    m.area.push(enemy(3, 6.0, 6.0));
    try_start(&mut e, &mut rt, &mut m, INVALID).unwrap();
    assert_eq!(rt.inside, vec![1]);
    // A friend or a dead one doesn't start it.
    let mut e = square();
    e.creatures = vec![creature("g", 0, 0)];
    let mut rt = Runtime::new(&e);
    let mut m = Mock { area: vec![(1, [5.0, 5.0, 0.0], 1, false), (2, [6.0, 6.0, 0.0], 2, true)], ..Mock::default() };
    try_start(&mut e, &mut rt, &mut m, INVALID).unwrap();
    assert_eq!((e.started, rt.inside.len()), (0, 0));
    // Player only: a non-player outside the party doesn't start it, a party member does.
    let mut e = square();
    e.player_only = 1;
    e.creatures = vec![creature("g", 0, 0)];
    let mut rt = Runtime::new(&e);
    let mut m = Mock { rands: vec![0, 0, 0], area: vec![enemy(1, 5.0, 5.0)], party: Some(false), ..Mock::default() };
    try_start(&mut e, &mut rt, &mut m, INVALID).unwrap();
    assert_eq!((e.started, rt.inside.clone()), (0, vec![1]));
    m.party = Some(true);
    try_start(&mut e, &mut rt, &mut m, INVALID).unwrap();
    assert_eq!(e.started, 1);
    // The prune: a creature that walked out comes off.
    m.area[0].1 = [50.0, 5.0, 0.0];
    scan(&mut e, &mut rt, &mut m, INVALID);
    assert!(rt.inside.is_empty());
}

#[test]
fn spawn_points_rotate_and_place() {
    let mut e = square();
    e.spawn_points = vec![[1.0f32, 2.0, 3.0, 0.0].map(f32::to_bits), [4.0f32, 5.0, 6.0, 1.0].map(f32::to_bits)];
    e.last_entered = 1;
    let mut rt = Runtime::new(&e);
    let slot = |n: &str| Slot { resref: name(n), cr: 0, pool: 0 };
    rt.spawn_list = vec![slot("a"), slot("b"), slot("c"), slot("d")];
    let mut m = Mock { create_ok: true, safe_ok: true, area: vec![enemy(1, 5.0, 5.0)], players: 1, ..Mock::default() };
    for _ in 0..4 {
        spawn_creature(&mut e, &mut rt, &mut m).unwrap();
    }
    // Four in the list over two points: two per point.
    let at: Vec<_> = m.placed.iter().map(|p| p.1).collect();
    assert_eq!(at, [[1.0, 2.0, 4.0], [1.0, 2.0, 4.0], [4.0, 5.0, 7.0], [4.0, 5.0, 7.0]]);
    assert_eq!((e.number_spawned, rt.spawn_list.len(), m.levels.clone()), (4, 0, vec![1; 4]));
    // Orientation 0: the angle is pi / 2, so (cos, sin) is about (0, 1).
    assert!((m.orient[0][1] - 1.0).abs() < 1e-6);
    assert_eq!(m.created[0], name("a"));
}

#[test]
fn spawn_failures_pop_bad_templates_and_keep_unplaced() {
    let mut e = square();
    let mut rt = Runtime::new(&e);
    rt.spawn_list = vec![Slot { resref: name("bad"), cr: 0, pool: 0 }];
    // A missing/invalid template is popped cleanly instead of head-of-line stalling the wave.
    let mut m = Mock::default();
    spawn_creature(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!((rt.spawn_list.len(), m.discarded), (0, 0));
    // No place anywhere (-1, -1, -1): deleted, still listed so the next tick retries.
    rt.spawn_list = vec![Slot { resref: name("a"), cr: 0, pool: 0 }];
    let mut m = Mock { create_ok: true, non_visible_out: [-1.0; 3], ..Mock::default() };
    spawn_creature(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!((rt.spawn_list.len(), m.discarded, e.number_spawned), (1, 1, 0));
    // A spot written without the search finding one: used.
    let mut m = Mock { create_ok: true, non_visible_out: [2.0, 3.0, 0.0], ..Mock::default() };
    spawn_creature(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!((rt.spawn_list.len(), e.number_spawned, m.placed[0].1), (0, 1, [2.0, 3.0, 1.0]));
    assert!(m.orient.is_empty());
}

#[test]
fn exhausting_and_resetting() {
    let mut e = square();
    e.reset = 1;
    e.spawn_option = 1;
    e.reset_time = 60;
    e.respawns = 2;
    e.number_spawned = 2;
    e.started = 1;
    e.creatures = vec![creature("g", 0, 0)];
    let mut rt = Runtime::new(&e);
    let mut m = Mock { now: (5, 1000), ..Mock::default() };
    remove_from_active(&mut e, &mut rt, &mut m, 0).unwrap();
    assert_eq!((e.number_spawned, m.posted.len()), (1, 0));
    remove_from_active(&mut e, &mut rt, &mut m, 0).unwrap();
    assert_eq!((e.number_spawned, m.posted.clone(), e.active, e.started, (e.last_spawn_day, e.last_spawn_time)), (0, vec![EVENT_EXHAUSTED], 0, 0, (5, 1000)));
    // Too soon: nothing. Past ResetTime: on again, a respawn used.
    m.now = (5, 30_000);
    ai_update(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!((e.active, e.current_spawns), (0, 0));
    m.now = (5, 61_000);
    m.area = vec![enemy(1, 5.0, 5.0)];
    m.rands = vec![0, 0, 0];
    m.create_ok = true;
    m.non_visible = 1;
    m.non_visible_out = [5.0, 5.0, 0.0];
    ai_update(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!((e.active, e.current_spawns, e.last_spawn_day, e.started), (1, 1, 0, 1));
    // The heartbeat: not the first time, then every 6 s.
    assert_eq!(m.posted.len(), 1);
    m.now = (5, 65_000);
    ai_update(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!(m.posted.len(), 1);
    m.now = (5, 77_000);
    ai_update(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!(m.posted, [EVENT_EXHAUSTED, EVENT_HEARTBEAT]);
    // keep == 1 only counts down.
    e.number_spawned = 1;
    remove_from_active(&mut e, &mut rt, &mut m, 1).unwrap();
    assert_eq!((e.number_spawned, m.posted.len()), (0, 2));
}

#[test]
fn normalize_unit() {
    assert_eq!(normalize([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    let v = normalize([3.0, 4.0, 0.0]);
    assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6);
}

#[test]
fn day_zero_respawn_triggers_after_reset_time() {
    let mut e = square();
    e.reset = 1;
    e.spawn_option = 1;
    e.reset_time = 30;
    e.respawns = 1;
    e.number_spawned = 1;
    e.started = 1;
    e.creatures = vec![creature("g", 0, 0)];
    let mut rt = Runtime::new(&e);
    // Exhaust on Day 0 (last_spawn_day == 0, last_spawn_time == 1000).
    let mut m = Mock { now: (0, 1000), ..Mock::default() };
    remove_from_active(&mut e, &mut rt, &mut m, 0).unwrap();
    assert_eq!((e.active, e.last_spawn_day, e.last_spawn_time), (0, 0, 1000));
    // After 31s on Day 0, encounter must reactivate.
    m.now = (0, 32_000);
    m.area = vec![enemy(1, 5.0, 5.0)];
    m.rands = vec![0, 0, 0];
    ai_update(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!((e.active, e.current_spawns, e.started), (1, 1, 1));
}

#[test]
fn multi_wave_does_not_exhaust_while_spawn_list_non_empty() {
    let mut e = square();
    e.started = 1;
    e.number_spawned = 1;
    let mut rt = Runtime::new(&e);
    rt.spawn_list = vec![Slot { resref: name("wave2"), cr: 0, pool: 0 }];
    let mut m = Mock { create_ok: true, non_visible: 1, non_visible_out: [4.0, 4.0, 0.0], ..Mock::default() };
    // Wave 1 dies while wave 2 is still queued: must NOT exhaust or deactivate.
    remove_from_active(&mut e, &mut rt, &mut m, 0).unwrap();
    assert_eq!((e.active, e.number_spawned, m.posted.len()), (1, 0, 0));
    // Wave 2 spawns and dies -> OnExhausted fires exactly once.
    spawn_creature(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!((e.number_spawned, rt.spawn_list.len()), (1, 0));
    remove_from_active(&mut e, &mut rt, &mut m, 0).unwrap();
    assert_eq!((e.active, m.posted), (0, vec![EVENT_EXHAUSTED]));
}

#[test]
fn spawn_uses_spawn_point_when_last_entered_invalid_and_rotates_below_point_count() {
    let mut e = square();
    e.last_entered = INVALID;
    e.spawn_points = vec![
        [10.0f32, 20.0, 0.0, 0.0].map(f32::to_bits),
        [30.0f32, 40.0, 0.0, 0.0].map(f32::to_bits),
        [50.0f32, 60.0, 0.0, 0.0].map(f32::to_bits),
    ];
    let mut rt = Runtime::new(&e);
    let slot = |n: &str| Slot { resref: name(n), cr: 0, pool: 0 };
    // 2 creatures across 3 points (integer div 2/3 == 0 -> clamped to 1 per point).
    rt.spawn_list = vec![slot("a"), slot("b")];
    let mut m = Mock { create_ok: true, safe_ok: true, ..Mock::default() };
    spawn_creature(&mut e, &mut rt, &mut m).unwrap();
    spawn_creature(&mut e, &mut rt, &mut m).unwrap();
    let at: Vec<_> = m.placed.iter().map(|p| p.1).collect();
    assert_eq!(at, [[10.0, 20.0, 1.0], [30.0, 40.0, 1.0]]);
}

#[test]
fn bad_template_is_popped_so_next_creature_spawns_and_inactive_never_spawns() {
    struct SelectiveMock {
        inner: Mock,
    }
    impl Env for SelectiveMock {
        fn rand(&mut self) -> i32 { self.inner.rand() }
        fn world_time(&mut self) -> (u32, u32) { self.inner.world_time() }
        fn subtract(&mut self, a: (u32, u32), b: (u32, u32)) -> (u32, u32) { self.inner.subtract(a, b) }
        fn post_signal(&mut self, kind: u16) { self.inner.post_signal(kind) }
        fn run_actions(&mut self, now: (u32, u32)) { self.inner.run_actions(now) }
        fn in_area(&mut self) -> bool { self.inner.in_area() }
        fn area_len(&mut self) -> usize { self.inner.area_len() }
        fn area_object(&mut self, i: usize) -> u32 { self.inner.area_object(i) }
        fn first_by_x(&mut self, x: f32) -> Option<usize> { self.inner.first_by_x(x) }
        fn area_players(&mut self) -> i32 { self.inner.area_players() }
        fn creature_position(&mut self, id: u32) -> Option<[f32; 3]> { self.inner.creature_position(id) }
        fn standing(&mut self, c: u32) -> u8 { self.inner.standing(c) }
        fn is_dead(&mut self, c: u32) -> bool { self.inner.is_dead(c) }
        fn is_player(&mut self, c: u32) -> bool { self.inner.is_player(c) }
        fn party_member(&mut self, id: u32) -> Option<bool> { self.inner.party_member(id) }
        fn create(&mut self, r: &[u8; 16]) -> Option<u32> {
            self.inner.created.push(*r);
            (*r == name("good")).then_some(0x200)
        }
        fn bind(&mut self, c: u32) { self.inner.bind(c) }
        fn discard(&mut self, c: u32) { self.inner.discard(c) }
        fn safe_location(&mut self, c: u32, p: [f32; 3], r: f32, out: &mut [f32; 3]) -> u32 { self.inner.safe_location(c, p, r, out) }
        fn non_visible_location(&mut self, _: u32, _: [f32; 3], _: f32, _: &mut [f32; 3]) -> u32 { 0 }
        fn height(&mut self, p: [f32; 3]) -> f32 { self.inner.height(p) }
        fn add_to_area(&mut self, c: u32, at: [f32; 3]) { self.inner.add_to_area(c, at) }
        fn set_ai_level(&mut self, c: u32, l: u32) { self.inner.set_ai_level(c, l) }
        fn set_orientation(&mut self, c: u32, d: [f32; 3]) { self.inner.set_orientation(c, d) }
    }
    let mut e = square();
    e.spawn_points = vec![[5.0f32, 5.0, 0.0, 0.0].map(f32::to_bits)];
    let mut rt = Runtime::new(&e);
    rt.spawn_list = vec![Slot { resref: name("missing"), cr: 0, pool: 0 }, Slot { resref: name("good"), cr: 0, pool: 0 }];
    let mut m = SelectiveMock { inner: Mock { safe_ok: true, ..Mock::default() } };
    spawn_creature(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!((e.number_spawned, rt.spawn_list.len(), m.inner.placed.len()), (1, 0, 1));
    // Inactive encounter does not spawn even if spawn_list is populated.
    e.active = 0;
    rt.spawn_list = vec![Slot { resref: name("good"), cr: 0, pool: 0 }];
    spawn_creature(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!((e.number_spawned, rt.spawn_list.len()), (1, 1));
    // Non-visible failure that leaves `out` untouched discards instead of placing at (0,0,0).
    e.active = 1;
    e.spawn_points.clear();
    spawn_creature(&mut e, &mut rt, &mut m).unwrap();
    assert_eq!((m.inner.discarded, m.inner.placed.len()), (1, 1));
}

#[test]
fn scan_prunes_consecutive_leavers_and_deleted_objects() {
    let mut e = square();
    let mut rt = Runtime::new(&e);
    rt.inside = vec![1, 2, 3, 4];
    // 1 and 2 walked outside, 3 was deleted (not in area), 4 stayed inside.
    let mut m = Mock {
        area: vec![enemy(1, 50.0, 5.0), enemy(2, 60.0, 5.0), enemy(4, 5.0, 5.0)],
        ..Mock::default()
    };
    scan(&mut e, &mut rt, &mut m, INVALID);
    assert_eq!(rt.inside, vec![4]);
}
