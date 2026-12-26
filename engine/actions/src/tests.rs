//! The heal and drop handlers over a mock world: each branch's calls in the engine's order.

use std::collections::HashMap;

use crate::drop_item::{self, DropWorld};
use crate::heal::{self, Effect, HealWorld, effect_kind};
use crate::interact::{Call, Checked, Creature, Decline, Flag, INVALID, InteractWorld, Lock, MoveToPoint, Node, Object, Outcome, Param, kind};
use crate::lock::LockWorld;

const ME: u32 = 0x10;
/// What the jump and animation worlds answer (jump_tests.rs, animation_tests.rs).
#[derive(Default)]
struct JumpState {
    no_pathing: bool,
    space: f32,
    areas: HashMap<u32, u32>,
    area_objects: HashMap<u32, u32>,
    limbo: bool,
    raw: HashMap<u32, [f32; 3]>,
    use_point: [f32; 3],
    last: Option<(u32, [f32; 3])>,
    safe: Option<[f32; 3]>,
    asked: Vec<(u32, [f32; 3], f32, u32)>,
    leads: bool,
}
#[derive(Default)]
struct AnimState {
    now: (u32, u32),
    start: (u32, u32),
    client: Option<(f32, i32)>,
    queued: Vec<(u32, u32, u32)>,
    creature: bool,
    dead: bool,
    /// Someone else is the player's creature (the first player_creature impl, the interact mock's).
    other_player: bool,
}
const TARGET: u32 = 0x20;
const ITEM: u32 = 0x30;

#[derive(Default)]
struct Mock {
    objects: HashMap<u32, Object>,
    creatures: HashMap<u32, Creature>,
    hp: HashMap<u32, (i16, i16)>,
    flags: HashMap<Flag, u32>,
    in_range: bool,
    use_point: ([f32; 3], f32),
    rank: i32,
    dice: Vec<u16>,
    effects: Vec<Effect>,
    dc: i32,
    stack: i32,
    in_repository: bool,
    possessors: HashMap<u32, u32>,
    client: Option<u32>,
    calls: Vec<Call>,
    safe: Option<[f32; 3]>,
    acquired: Vec<(u32, crate::item_actions::Acquire, u32, u32)>,
    acquire_answer: u32,
    item_type: u8,
    container: bool,
    split: Option<(u32, u32)>,
    jump: JumpState,
    anim: AnimState,
}

fn object(id: u32, kind: u8, position: [f32; 3]) -> Object {
    Object { id, kind, area: 0x7, position, facing: [1.0, 0.0, 0.0], creature: kind == 5, door: false, placeable: false, item: kind == 6, commandable: true }
}

impl Mock {
    fn new() -> Mock {
        let mut m = Mock::default();
        m.objects.insert(ME, object(ME, 5, [0.0; 3]));
        m.objects.insert(TARGET, object(TARGET, 5, [1.0, 0.0, 0.0]));
        m.objects.insert(ITEM, object(ITEM, 6, [0.0; 3]));
        m.creatures.insert(ME, Creature::default());
        m.creatures.insert(TARGET, Creature::default());
        m.hp.insert(ME, (10, 10));
        m.hp.insert(TARGET, (5, 10));
        m.in_range = true;
        m.use_point = ([0.5, 0.0, 0.0], 1.25);
        m.stack = 3;
        m.in_repository = true;
        m.possessors.insert(ITEM, ME);
        m.client = Some(0x99);
        m
    }
}

impl InteractWorld for Mock {
    fn actor(&self) -> u32 {
        ME
    }
    fn object(&mut self, id: u32) -> Checked<Option<Object>> {
        Ok(self.objects.get(&id).copied())
    }
    fn dead(&mut self, _id: u32) -> Checked<bool> {
        Ok(self.anim.dead)
    }
    fn creature(&mut self, id: u32) -> Checked<Option<Creature>> {
        Ok(self.creatures.get(&id).copied())
    }
    fn current_hit_points(&mut self, id: u32) -> Checked<i16> {
        self.hp.get(&id).map(|h| h.0).ok_or(Decline)
    }
    fn flag(&mut self, _id: u32, flag: Flag) -> Checked<u32> {
        Ok(self.flags.get(&flag).copied().unwrap_or(0))
    }
    fn in_use_range(&mut self, _id: u32, _target: u32, _range: f32) -> Checked<bool> {
        Ok(self.in_range)
    }
    fn use_range(&mut self, _id: u32, _target: u32) -> Checked<([f32; 3], f32)> {
        Ok(self.use_point)
    }
    fn rand(&mut self) -> Checked<i32> {
        Ok(0)
    }
    fn player_creature(&mut self) -> Checked<Option<u32>> {
        Ok(Some(if self.anim.other_player { TARGET } else { ME }))
    }
    fn has_client_object(&mut self, _id: u32) -> Checked<bool> {
        Ok(self.client.is_some())
    }
    fn call(&mut self, call: Call) -> Checked<()> {
        if let Call::SetFlag { flag, value, .. } = &call {
            self.flags.insert(*flag, *value);
        }
        self.calls.push(call);
        Ok(())
    }
}

impl LockWorld for Mock {
    fn lock(&mut self, _id: u32) -> Checked<Option<Lock>> {
        Ok(None)
    }
    fn reputation(&mut self, _of: u32, _towards: u32) -> Checked<i32> {
        Ok(100)
    }
    fn try_key(&mut self, _id: u32, _target: u32, _want: u32) -> Checked<bool> {
        Ok(false)
    }
    fn skill_rank(&mut self, _id: u32, _skill: u8) -> Checked<i32> {
        Ok(self.rank)
    }
    fn security_item(&mut self, _item: u32, _property: u32) -> Checked<(bool, u32)> {
        Ok((false, 0))
    }
    fn unlock_dc(&mut self, _id: u32, _door: bool) -> Checked<u8> {
        Ok(0)
    }
    fn is_leader(&mut self, _id: u32) -> Checked<bool> {
        Ok(true)
    }
    fn level(&mut self, _id: u32) -> Checked<u8> {
        Ok(1)
    }
    fn item_in_repository(&mut self, _id: u32, _item: u32) -> Checked<bool> {
        Ok(self.in_repository)
    }
    fn stack_size(&mut self, _item: u32) -> Checked<i32> {
        Ok(self.stack)
    }
    fn remove_item(&mut self, _id: u32, item: u32) -> Checked<bool> {
        Ok(self.possessors.remove(&item).is_some())
    }
}

impl HealWorld for Mock {
    fn skill_rank_versus(&mut self, _id: u32, skill: u8, versus: u32) -> Checked<i32> {
        assert_eq!((skill, versus), (heal::TREAT_INJURY, TARGET));
        Ok(self.rank)
    }
    fn roll_dice(&mut self, count: u8, sides: u8) -> Checked<u16> {
        assert_eq!((count, sides), (1, 20));
        Ok(self.dice.pop().unwrap_or(1))
    }
    fn effects(&mut self, _id: u32) -> Checked<Vec<Effect>> {
        Ok(self.effects.clone())
    }
    fn max_hit_points(&mut self, id: u32) -> Checked<i16> {
        self.hp.get(&id).map(|h| h.1).ok_or(Decline)
    }
    fn ailment_dc(&mut self, _disease: bool, _row: i32) -> Checked<i32> {
        Ok(self.dc)
    }
}

impl DropWorld for Mock {
    fn drop_client(&mut self, _id: u32) -> Checked<Option<u32>> {
        Ok(self.client)
    }
    fn item_possessor(&mut self, item: u32) -> Checked<Option<u32>> {
        Ok(self.objects.contains_key(&item).then(|| self.possessors.get(&item).copied().unwrap_or(INVALID)))
    }
    fn has_repository(&mut self, _id: u32) -> Checked<bool> {
        Ok(true)
    }
    fn item_has_repository(&mut self, _item: u32) -> Checked<bool> {
        Ok(false)
    }
    fn open_container(&mut self, _id: u32) -> Checked<Option<u32>> {
        Ok(None)
    }
}

fn heal_node(walk: i32) -> Vec<Param> {
    vec![Param::Object(TARGET), Param::Object(ITEM), Param::Int(0), Param::Int(walk)]
}

fn run_heal(m: &mut Mock, params: &[Param]) -> Outcome {
    heal::ai_action_heal(m, &Node { group: 3, params }).expect("runs")
}

#[test]
fn the_heal_walks_to_a_target_out_of_range_then_animates() {
    let mut m = Mock::new();
    m.in_range = false;
    let outcome = run_heal(&mut m, &heal_node(1));
    assert_eq!(outcome, Outcome::Complete);
    let mv = MoveToPoint::run_to(3, [0.5, 0.0, 0.0], 0x7, TARGET, 1.25);
    assert_eq!(
        m.calls,
        vec![
            Call::ResetActivity { id: ME, n: 2 },
            Call::AddActionToFront { object: ME, kind: kind::HEAL, group: 3, params: heal_node(0) },
            Call::AddActionToFront { object: ME, kind: kind::CHANGE_FACING_OBJECT, group: 3, params: vec![Param::Object(TARGET)] },
            Call::AddActionToFront {
                object: ME,
                kind: kind::CHECK_MOVE_TO_OBJECT_RADIUS,
                group: 3,
                params: vec![Param::Object(TARGET), Param::Int(1), Param::Float(1.25), Param::Float(1.25), Param::Int(1)]
            },
            Call::AddMoveToFront { object: ME, mv },
        ]
    );
    // Out of range without the walk the heal goes on where it is: the animation.
    let mut m = Mock::new();
    m.in_range = false;
    run_heal(&mut m, &heal_node(0));
    assert!(m.calls.contains(&Call::SetFlag { id: ME, flag: Flag::Healing, value: 1 }));
    assert!(matches!(m.calls.last(), Some(Call::AddActionToFront { kind: kind::PLAY_ANIMATION, .. })));
}

#[test]
fn the_heal_takes_twenty_out_of_combat_and_uses_the_medpac_up() {
    let mut m = Mock::new();
    m.flags.insert(Flag::Healing, 1);
    m.rank = 4;
    m.dice = vec![7];
    assert_eq!(run_heal(&mut m, &heal_node(1)), Outcome::Complete);
    assert_eq!(
        m.calls,
        vec![
            Call::ResetActivity { id: ME, n: 2 },
            Call::Feedback { id: ME, message: 0x37, object: None },
            Call::SkillData { id: ME, objects: vec![ME], integers: [0x14a, 20, 4, 0, 1, 1, 0x14a].map(Some).to_vec() },
            Call::SetStackSize { item: ITEM, size: 2 },
            Call::ApplyEffect { id: TARGET, kind: effect_kind::HEAL, creator: ME, value: 24 },
            Call::ApplyEffect { id: TARGET, kind: effect_kind::VISUAL, creator: ME, value: 1001 },
            Call::SetFlag { id: ME, flag: Flag::Healing, value: 0 },
        ]
    );
    // The die was rolled all the same.
    assert!(m.dice.is_empty());
}

#[test]
fn the_heal_fails_on_an_unhurt_target_with_nothing_to_cure() {
    let mut m = Mock::new();
    m.flags.insert(Flag::Healing, 1);
    m.hp.insert(TARGET, (10, 10));
    assert_eq!(run_heal(&mut m, &heal_node(1)), Outcome::Failed);
    assert_eq!(
        m.calls,
        vec![
            Call::ResetActivity { id: ME, n: 2 },
            Call::Feedback { id: ME, message: 0x37, object: None },
            Call::Feedback { id: ME, message: 0x38, object: None },
        ]
    );
    // The flag stays set.
    assert_eq!(m.flags.get(&Flag::Healing), Some(&1));
}

#[test]
fn the_heal_cures_the_first_poison_or_disease_it_beats() {
    // In combat: the roll counts. A disease (5) before the poison (35) is the one.
    let mut m = Mock::new();
    m.flags.insert(Flag::Healing, 1);
    m.creatures.insert(ME, Creature { in_combat: true, ..Creature::default() });
    m.rank = 5;
    m.dice = vec![12];
    m.dc = 15;
    m.effects = vec![
        Effect { kind: 2, id: (1, 0), integer: 0 },
        Effect { kind: effect_kind::DISEASE, id: (2, 0), integer: 3 },
        Effect { kind: effect_kind::POISON, id: (3, 0), integer: 4 },
    ];
    run_heal(&mut m, &heal_node(1));
    assert!(m.calls.contains(&Call::RemoveEffect { id: TARGET, effect: (2, 0) }));
    assert!(m.calls.contains(&Call::SkillData { id: ME, objects: vec![ME], integers: [0x14a, 12, 5, 15, 0, 1, 0x14a].map(Some).to_vec() }));
    // A miss keeps it: 0 rolled, 3 taken.
    for (in_combat, result) in [(true, 0), (false, 3)] {
        let mut m = Mock::new();
        m.flags.insert(Flag::Healing, 1);
        m.creatures.insert(ME, Creature { in_combat, ..Creature::default() });
        m.dice = vec![2];
        m.dc = 30;
        m.effects = vec![Effect { kind: effect_kind::POISON, id: (3, 0), integer: 4 }];
        run_heal(&mut m, &heal_node(1));
        assert!(!m.calls.iter().any(|c| matches!(c, Call::RemoveEffect { .. })));
        let Some(Call::SkillData { integers, .. }) = m.calls.iter().find(|c| matches!(c, Call::SkillData { .. })) else { panic!() };
        assert_eq!(integers[5], Some(result));
    }
    // Past poison's type the search stops; a DC below 1 is 1.
    let mut m = Mock::new();
    m.flags.insert(Flag::Healing, 1);
    m.effects = vec![Effect { kind: 36, id: (4, 0), integer: 0 }, Effect { kind: effect_kind::POISON, id: (5, 0), integer: 0 }];
    run_heal(&mut m, &heal_node(1));
    assert!(m.calls.contains(&Call::Feedback { id: ME, message: 0x37, object: None }));
    let mut m = Mock::new();
    m.flags.insert(Flag::Healing, 1);
    m.effects = vec![Effect { kind: effect_kind::POISON, id: (5, 0), integer: 0 }];
    run_heal(&mut m, &heal_node(1));
    let Some(Call::SkillData { integers, .. }) = m.calls.iter().find(|c| matches!(c, Call::SkillData { .. })) else { panic!() };
    assert_eq!(integers[3], Some(1));
}

fn drop_node(point: [f32; 3]) -> Vec<Param> {
    vec![Param::Object(ITEM), Param::Float(point[0]), Param::Float(point[1]), Param::Float(point[2]), Param::Int(0)]
}

fn run_drop(m: &mut Mock, params: &[Param]) -> Checked<Outcome> {
    drop_item::ai_action_drop_item(m, &Node { group: 2, params })
}

#[test]
fn the_drop_runs_to_a_metre_short_of_a_far_point() {
    let mut m = Mock::new();
    let point = [3.0, 0.0, 0.0];
    assert_eq!(run_drop(&mut m, &drop_node(point)), Ok(Outcome::Complete));
    let mv = MoveToPoint::run_to(2, [2.0, 0.0, 0.0], 0x7, INVALID, 0.0);
    assert_eq!(
        m.calls,
        vec![
            Call::ResetActivity { id: ME, n: 2 },
            Call::AddActionToFront { object: ME, kind: kind::DROP_ITEM, group: 2, params: drop_node(point) },
            Call::AddActionToFront { object: ME, kind: kind::CHANGE_FACING_POINT, group: 2, params: vec![Param::Float(3.0), Param::Float(0.0), Param::Float(0.0)] },
            Call::AddMoveToFront { object: ME, mv },
        ]
    );
    // Between 1.1 m and 2 m walks (`run == 0`) to a metre short of the point instead of declining.
    let mut m = Mock::new();
    assert_eq!(run_drop(&mut m, &drop_node([1.5, 0.0, 0.0])), Ok(Outcome::Complete));
    assert!(m.calls.iter().any(|c| matches!(c, Call::AddMoveToFront { mv, .. } if mv.run == 0)));
}

#[test]
fn the_drop_animates_then_puts_the_item_down() {
    let mut m = Mock::new();
    let point = [0.5, 0.0, 0.0];
    assert_eq!(run_drop(&mut m, &drop_node(point)), Ok(Outcome::Complete));
    assert_eq!(
        m.calls[1..],
        [
            Call::AddActionToFront { object: ME, kind: kind::DROP_ITEM, group: 2, params: drop_node(point) },
            Call::AddActionToFront {
                object: ME,
                kind: kind::PLAY_ANIMATION,
                group: 2,
                params: vec![Param::Int(drop_item::LOW_ANIMATION), Param::Float(1.0), Param::Float(1.5), Param::Int(1)]
            },
            Call::AddActionToFront { object: ME, kind: kind::CHANGE_FACING_POINT, group: 2, params: vec![Param::Float(0.5), Param::Float(0.0), Param::Float(0.0)] },
            Call::SetFlag { id: ME, flag: Flag::Faced, value: 1 },
        ]
    );
    m.calls.clear();
    assert_eq!(run_drop(&mut m, &drop_node(point)), Ok(Outcome::Complete));
    assert_eq!(
        m.calls,
        vec![
            Call::ResetActivity { id: ME, n: 2 },
            Call::SetFlag { id: ME, flag: Flag::Faced, value: 0 },
            Call::AddItemToArea { item: ITEM, position: point },
            Call::ItemDroppedMessage { id: 0x99, item: ITEM },
        ]
    );
}

#[test]
fn the_drop_cancels_an_item_held_by_someone_else() {
    let mut m = Mock::new();
    m.possessors.insert(ITEM, TARGET);
    assert_eq!(run_drop(&mut m, &drop_node([0.0; 3])), Ok(Outcome::Failed));
    assert_eq!(
        m.calls,
        vec![Call::ResetActivity { id: ME, n: 2 }, Call::DropCancel { id: 0x99, item: ITEM }, Call::SetFlag { id: ME, flag: Flag::Faced, value: 0 }]
    );
    // Gold: the stack taken off the creature, the item let go and put down.
    let mut m = Mock::new();
    m.flags.insert(Flag::Faced, 1);
    let mut params = drop_node([0.0; 3]);
    params[4] = Param::Int(1);
    assert_eq!(run_drop(&mut m, &params), Ok(Outcome::Complete));
    assert_eq!(
        m.calls[2..],
        [
            Call::TakeGold { id: ME, amount: 3 },
            Call::ReleaseItem { item: ITEM },
            Call::AddItemToArea { item: ITEM, position: [0.0; 3] },
            Call::ItemDroppedMessage { id: 0x99, item: ITEM },
        ]
    );
}

// --- AIActionItemCastSpell -----------------------------------------------------------------

use crate::interact::RoundCall;
use crate::item_cast::{self, CastWorld, ChargeUsed, Property, Spell, charge_used, item_type};

/// The cast's mock: the time now, the item's type, the creature's and round's fields.
struct CastMock {
    m: Mock,
    now: (u32, u32),
    kind: u8,
    fields: HashMap<(usize, bool), u32>,
    model: Vec<u8>,
    uses: u16,
    cost_value: u16,
    party_index: Option<i32>,
}

impl CastMock {
    fn new(kind: u8) -> CastMock {
        CastMock { m: Mock::new(), now: (3, 5000), kind, fields: HashMap::new(), model: b"B".to_vec(), uses: 1, cost_value: 3, party_index: None }
    }
}

impl InteractWorld for CastMock {
    fn actor(&self) -> u32 {
        ME
    }
    fn object(&mut self, id: u32) -> Checked<Option<Object>> {
        self.m.object(id)
    }
    fn dead(&mut self, id: u32) -> Checked<bool> {
        self.m.dead(id)
    }
    fn creature(&mut self, id: u32) -> Checked<Option<Creature>> {
        self.m.creature(id)
    }
    fn current_hit_points(&mut self, id: u32) -> Checked<i16> {
        self.m.current_hit_points(id)
    }
    fn flag(&mut self, id: u32, flag: Flag) -> Checked<u32> {
        self.m.flag(id, flag)
    }
    fn in_use_range(&mut self, id: u32, target: u32, range: f32) -> Checked<bool> {
        self.m.in_use_range(id, target, range)
    }
    fn use_range(&mut self, id: u32, target: u32) -> Checked<([f32; 3], f32)> {
        self.m.use_range(id, target)
    }
    fn rand(&mut self) -> Checked<i32> {
        Ok(0)
    }
    fn player_creature(&mut self) -> Checked<Option<u32>> {
        Ok(Some(ME))
    }
    fn has_client_object(&mut self, _id: u32) -> Checked<bool> {
        Ok(true)
    }
    fn call(&mut self, call: Call) -> Checked<()> {
        if let Call::SetField { offset, value, round, .. } = &call {
            self.fields.insert((*offset, *round), *value);
        }
        self.m.calls.push(call);
        Ok(())
    }
}

/// A day of 2 hours of game time.
const MS_PER_DAY: u32 = 7_200_000;

impl CastWorld for CastMock {
    fn world_time(&mut self, _id: u32) -> Checked<(u32, u32)> {
        Ok(self.now)
    }
    fn subtract_world_times(&mut self, (d1, t1): (u32, u32), (d2, t2): (u32, u32)) -> Checked<Option<(u32, u32)>> {
        if (d1, t1) < (d2, t2) {
            return Ok(None);
        }
        let (mut day, mut time) = (d1.wrapping_sub(d2), t1.wrapping_sub(t2));
        if MS_PER_DAY <= time {
            day = day.wrapping_sub(1);
            time = time.wrapping_add(MS_PER_DAY);
        }
        Ok(Some((day, time)))
    }
    fn client_party_index(&mut self, _id: u32) -> Checked<Option<i32>> {
        Ok(self.party_index)
    }
    fn field(&mut self, _id: u32, offset: usize, round: bool) -> Checked<u32> {
        Ok(self.fields.get(&(offset, round)).copied().unwrap_or(0))
    }
    fn property(&mut self, _item: u32, index: u32) -> Checked<Option<Property>> {
        Ok((index == 0).then_some(Property { subtype: 0x50, cost_value: self.cost_value }))
    }
    fn launcher_spell(&mut self, _id: u32, row: u32) -> Checked<u32> {
        Ok(row)
    }
    fn spell(&mut self, _id: u32) -> Checked<Option<Spell>> {
        Ok(Some(Spell { hostile: 0, cast_time: 1000 }))
    }
    fn model_type(&mut self, _id: u32) -> Checked<Vec<u8>> {
        Ok(self.model.clone())
    }
    fn item_type(&mut self, _item: u32) -> Checked<u8> {
        Ok(self.kind)
    }
    fn launcher_equipped(&mut self, _id: u32) -> Checked<bool> {
        Ok(false)
    }
    fn creature_animation_length(&mut self, _id: u32, _animation: u32) -> Checked<Option<f64>> {
        Ok(Some(1234.9))
    }
    fn engaged_state(&mut self, _id: u32, _target: u32) -> Checked<u32> {
        Ok(0)
    }
    fn master_state(&mut self, _id: u32, _target: u32, engaged: u32) -> Checked<(u32, u32)> {
        Ok((2, engaged + 1))
    }
    fn uses_left(&mut self, _item: u32, _index: u8) -> Checked<u16> {
        Ok(self.uses)
    }
    fn pause_ready_animation(&mut self, _id: u32) -> Checked<u32> {
        Ok(0x2717)
    }
    fn last_class_level(&mut self, _id: u32) -> Checked<u8> {
        Ok(9)
    }
    fn spell_action_pending(&mut self, _id: u32) -> Checked<bool> {
        Ok(false)
    }
    fn client_option_94(&mut self) -> Checked<u32> {
        Ok(0)
    }
}

fn cast_node(started: Option<(u32, u32)>) -> Vec<Param> {
    let mut p = vec![Param::Object(ITEM), Param::Int(0), Param::Int(0), Param::Object(ME), Param::Float(0.0), Param::Float(0.0), Param::Float(0.0)];
    if let Some((day, time)) = started {
        p.push(Param::Int(day as i32));
        p.push(Param::Int(time as i32));
    }
    p
}

fn run_cast(c: &mut CastMock, params: &[Param]) -> Checked<Outcome> {
    item_cast::ai_action_item_cast_spell(c, &Node { group: 1, params })
}

#[test]
fn the_cast_notes_its_start_and_animates_in_its_window() {
    let mut c = CastMock::new(item_type::MEDICAL);
    c.m.creatures.insert(ME, Creature { party: true, ..Creature::default() });
    c.party_index = Some(0);
    assert_eq!(run_cast(&mut c, &cast_node(None)), Ok(Outcome::InProgress));
    let calls = &c.m.calls;
    assert_eq!(
        calls[..5],
        [
            Call::NodeWrite { offset: 0x54, value: 3, bytes: 4 },
            Call::NodeWrite { offset: 0x58, value: 5000, bytes: 4 },
            Call::NodeWrite { offset: 0x6e, value: 9, bytes: 2 },
            Call::PartyCombatMessage { id: ME, message: item_cast::COMBAT_MESSAGE },
            Call::SetField { id: ME, offset: 0x570, value: 3000, round: false },
        ]
    );
    // The round starts against the target with its own answers (master, then engaged).
    assert!(calls.contains(&Call::Round { id: ME, call: RoundCall::Start { target: ME, engaged: 1, master: 2 } }));
    assert!(calls.contains(&Call::Round { id: ME, call: RoundCall::SetPauseTimer(1500) }));
    // Injected into itself, a B model: 0x2756 on the creature.
    assert_eq!(calls.last(), Some(&Call::SetAnimation { id: ME, animation: 0x2756 }));
    assert!(calls.contains(&Call::SetField { id: ME, offset: item_cast::FIELD_AFTER_WINDOW, value: 0, round: false }));
    assert!(calls.contains(&Call::SetField { id: ME, offset: item_cast::FIELD_LEVEL, value: 9, round: false }));
    assert!(!calls.iter().any(|c| matches!(c, Call::ItemCast { .. })));
}

#[test]
fn the_cast_goes_off_once_after_its_window_and_ends_after_its_length() {
    let mut c = CastMock::new(item_type::STIM);
    c.fields.insert((item_cast::ROUND_STARTED, true), 1);
    c.fields.insert((item_cast::FIELD_CASTING, false), 1);
    let params = cast_node(Some((3, 4200)));
    assert_eq!(run_cast(&mut c, &params), Ok(Outcome::InProgress));
    let calls = std::mem::take(&mut c.m.calls);
    assert!(!calls.iter().any(|c| matches!(c, Call::Round { .. })));
    assert!(calls.contains(&Call::ItemCast { id: ME, spell: 0x50, point: [0.0; 3], target: ME, item: ITEM }));
    assert!(calls.contains(&Call::UseCharge { item: ITEM, property: 0, user: ME }));
    assert!(calls.contains(&Call::SetField { id: ME, offset: item_cast::ROUND_CASTS, value: 1, round: true }));
    // A stim animates its user, injected into itself.
    assert!(calls.contains(&Call::SetAnimation { id: ME, animation: 0x2756 }));
    // Gone off: past the length the cast ends.
    c.fields.insert((item_cast::FIELD_CAST_DONE, false), 1);
    c.now = (3, 5800);
    assert_eq!(run_cast(&mut c, &params), Ok(Outcome::Complete));
    assert_eq!(
        c.m.calls[c.m.calls.len() - 4..],
        [
            Call::SetAnimation { id: ME, animation: 0x2717 },
            Call::SetField { id: ME, offset: item_cast::FIELD_CASTING, value: 0, round: false },
            Call::RemoveSpellFromRound { id: ME },
            Call::ProcessPendingCombat { id: ME },
        ]
    );
}

#[test]
fn the_cast_times_by_item_type_and_ends_without_uses() {
    // A grenade thrown at a point 12 m off: the far throw; engaged and master 1.
    let mut c = CastMock::new(item_type::GRENADE);
    let mut params = cast_node(Some((3, 5000)));
    params[3] = Param::Object(INVALID);
    params[4] = Param::Float(12.0);
    run_cast(&mut c, &params).expect("runs");
    assert!(c.m.calls.contains(&Call::Round { id: ME, call: RoundCall::Start { target: INVALID, engaged: 1, master: 1 } }));
    assert!(c.m.calls.contains(&Call::SetAnimation { id: ME, animation: 0x2791 }));
    assert!(c.m.calls.contains(&Call::SetField { id: ME, offset: item_cast::FIELD_TARGET_OR_AREA, value: 0x7, round: false }));
    // A shield past its window (the client animation's length truncated, less 50: 1184 ms):
    // its wait goes into the node.
    let mut c = CastMock::new(item_type::SHIELD);
    c.fields.insert((item_cast::ROUND_STARTED, true), 1);
    let params = cast_node(Some((3, 5000 - 1190)));
    run_cast(&mut c, &params).expect("runs");
    assert!(c.m.calls.contains(&Call::SetAnimation { id: ME, animation: 0x2afa }));
    assert!(c.m.calls.contains(&Call::NodeWrite { offset: 0x60, value: 0x2afa, bytes: 2 }));
    assert!(c.m.calls.contains(&Call::NodeWrite { offset: 0x6e, value: 0xc, bytes: 2 }));
    // No uses left: the cast ends, then the feedback.
    let mut c = CastMock::new(item_type::MEDICAL);
    c.uses = 0;
    assert_eq!(run_cast(&mut c, &cast_node(Some((3, 5000)))), Ok(Outcome::Failed));
    assert_eq!(c.m.calls.last(), Some(&Call::Feedback { id: ME, message: 0x17, object: None }));
    // A dying party member.
    let mut c = CastMock::new(item_type::MEDICAL);
    c.m.creatures.insert(ME, Creature { party: true, ..Creature::default() });
    c.m.hp.insert(ME, (0, 10));
    assert_eq!(run_cast(&mut c, &cast_node(Some((3, 5000)))), Ok(Outcome::Failed));
    assert!(c.m.calls.contains(&Call::SetAnimation { id: ME, animation: 10000 }));
}

#[test]
fn the_uses_left_follow_the_cost_value() {
    use crate::item_cast::{PropertyUses, uses_left};
    let p = |cost_value: u16| Some(PropertyUses { kind: 10, cost_value, useable: 1, uses_per_day: 3 });
    assert_eq!(uses_left(p(1), 0x105, 0), 5);
    assert_eq!(uses_left(p(2), 1, 12), 2);
    assert_eq!(uses_left(p(3), 1, 9), 2);
    assert_eq!(uses_left(p(6), 1, 7), 7);
    assert_eq!(uses_left(p(2), 1, -3), 0);
    assert_eq!(uses_left(p(9), 1, 0), 3);
    assert_eq!(uses_left(p(0xe), 1, 0), 1);
    assert_eq!(uses_left(p(0xd), 1, 0), 0);
    assert_eq!(uses_left(Some(PropertyUses { kind: 10, cost_value: 1, useable: 0, uses_per_day: 0 }), 3, 0), 0);
    assert_eq!(uses_left(Some(PropertyUses { kind: 11, cost_value: 1, useable: 1, uses_per_day: 0 }), 3, 0), 0);
}

fn stack_after(calls: &[Call], cost_value: u16, mut stack: i32) -> i32 {
    for c in calls {
        if let Call::UseCharge { .. } = c {
            stack = charge_used(cost_value, stack).stack(stack);
        }
    }
    stack
}

/// A single-use medpac cast on its user, run past its window (the cast goes off, one charge
/// used) and on to its length (the cast ends).
fn use_medpac(stack: i32) -> (Vec<Call>, i32) {
    let mut c = CastMock::new(item_type::MEDICAL);
    c.cost_value = 1;
    c.fields.insert((item_cast::ROUND_STARTED, true), 1);
    c.fields.insert((item_cast::FIELD_CASTING, false), 1);
    let params = cast_node(Some((3, 4200)));
    assert_eq!(run_cast(&mut c, &params), Ok(Outcome::InProgress));
    // Gone off: past the length the cast ends, with no second charge.
    c.fields.insert((item_cast::FIELD_CAST_DONE, false), 1);
    c.now = (3, 5800);
    assert_eq!(run_cast(&mut c, &params), Ok(Outcome::Complete));
    let calls = std::mem::take(&mut c.m.calls);
    let left = stack_after(&calls, 1, stack);
    (calls, left)
}

#[test]
fn a_medpac_stack_of_ten_is_nine_after_one_cast() {
    // The live run's case (301NAR-party, item 0xce0): the game left 9 where the comparison
    // expected the primed 10.
    let (calls, left) = use_medpac(10);
    assert_eq!(calls.iter().filter(|c| matches!(c, Call::UseCharge { .. })).count(), 1, "one charge per cast");
    assert_eq!(left, 9);
    assert_eq!(charge_used(1, 10), ChargeUsed::Stack(9));
    assert_eq!(charge_used(1, 2), ChargeUsed::Stack(1));
}

#[test]
fn the_last_medpac_is_used_up_and_leaves_its_stack() {
    // A stack of 1 (or less, signed): the property is spent and the item destroyed; the game's
    // stack field stays as it was.
    let (_, left) = use_medpac(1);
    assert_eq!(left, 1);
    assert_eq!(charge_used(1, 1), ChargeUsed::LastUse);
    assert_eq!(charge_used(1, 0), ChargeUsed::LastUse);
    assert_eq!(charge_used(1, -3), ChargeUsed::LastUse);
    assert_eq!(charge_used(1, 1).stack(1), 1);
}

#[test]
fn the_other_cost_values_leave_the_stack() {
    // Charges (2-6), uses per day (8-0xc), recharge times (0xe-0x12) and the unlimited ones.
    for cost_value in [0, 2, 3, 4, 5, 6, 7, 8, 9, 0xc, 0xd, 0xe, 0x12, 0x40] {
        assert_eq!(charge_used(cost_value, 10), ChargeUsed::Untouched, "{cost_value:#x}");
        assert_eq!(charge_used(cost_value, 10).stack(10), 10);
    }
    // The mock's default property (cost value 3, a grenade's charges): the cast leaves the stack.
    let mut c = CastMock::new(item_type::GRENADE);
    c.fields.insert((item_cast::ROUND_STARTED, true), 1);
    run_cast(&mut c, &cast_node(Some((3, 4000)))).expect("runs");
    assert!(c.m.calls.iter().any(|c| matches!(c, Call::UseCharge { .. })));
    assert_eq!(stack_after(&c.m.calls, 3, 10), 10);
}

// --- AIActionUseObject ---------------------------------------------------------------------

use crate::interact::{Placeable, ScriptEvent, object_kind};
use crate::use_object::{self, UseWorld};

const PLACEABLE: u32 = 0xc1;

/// The use's mock: one placeable (its fields, its lock), whether the key opens it, and the keys
/// the run asked for.
struct UseMock {
    m: Mock,
    placeable: Placeable,
    lock: Lock,
    key: bool,
    keys_asked: Vec<(u32, u32, u32)>,
}

impl UseMock {
    /// The first live run's two placeables (001EBO, steps 1 and 2): useable, unlocked, no inventory.
    fn new() -> UseMock {
        let mut m = Mock::new();
        let mut at = object(PLACEABLE, object_kind::PLACEABLE, [0.5, 0.5, 0.0]);
        at.placeable = true;
        m.objects.insert(PLACEABLE, at);
        UseMock {
            m,
            placeable: Placeable { useable: 1, has_inventory: 0, inventory_open: 0, opening: 0, appearance: 0, trap: 0, faction: 1 },
            lock: Lock { door: false, locked: 0, key_required: 0, trap: 0, faction: 1, close_dc: 0 },
            key: false,
            keys_asked: Vec::new(),
        }
    }

    fn container(locked: bool) -> UseMock {
        let mut u = UseMock::new();
        u.placeable.has_inventory = 1;
        u.lock.locked = locked as u32;
        u
    }
}

impl InteractWorld for UseMock {
    fn actor(&self) -> u32 {
        ME
    }
    fn object(&mut self, id: u32) -> Checked<Option<Object>> {
        self.m.object(id)
    }
    fn dead(&mut self, id: u32) -> Checked<bool> {
        self.m.dead(id)
    }
    fn creature(&mut self, id: u32) -> Checked<Option<Creature>> {
        self.m.creature(id)
    }
    fn current_hit_points(&mut self, id: u32) -> Checked<i16> {
        self.m.current_hit_points(id)
    }
    fn flag(&mut self, id: u32, flag: Flag) -> Checked<u32> {
        self.m.flag(id, flag)
    }
    fn in_use_range(&mut self, id: u32, target: u32, range: f32) -> Checked<bool> {
        self.m.in_use_range(id, target, range)
    }
    fn use_range(&mut self, id: u32, target: u32) -> Checked<([f32; 3], f32)> {
        self.m.use_range(id, target)
    }
    fn rand(&mut self) -> Checked<i32> {
        Ok(0)
    }
    fn player_creature(&mut self) -> Checked<Option<u32>> {
        Ok(Some(ME))
    }
    fn has_client_object(&mut self, id: u32) -> Checked<bool> {
        self.m.has_client_object(id)
    }
    fn call(&mut self, call: Call) -> Checked<()> {
        self.m.call(call)
    }
}

impl LockWorld for UseMock {
    fn lock(&mut self, id: u32) -> Checked<Option<Lock>> {
        Ok((id == PLACEABLE).then_some(self.lock))
    }
    fn reputation(&mut self, of: u32, towards: u32) -> Checked<i32> {
        self.m.reputation(of, towards)
    }
    fn try_key(&mut self, id: u32, target: u32, want: u32) -> Checked<bool> {
        self.keys_asked.push((id, target, want));
        Ok(self.key)
    }
    fn skill_rank(&mut self, id: u32, skill: u8) -> Checked<i32> {
        self.m.skill_rank(id, skill)
    }
    fn security_item(&mut self, item: u32, property: u32) -> Checked<(bool, u32)> {
        self.m.security_item(item, property)
    }
    fn unlock_dc(&mut self, id: u32, door: bool) -> Checked<u8> {
        self.m.unlock_dc(id, door)
    }
    fn is_leader(&mut self, id: u32) -> Checked<bool> {
        self.m.is_leader(id)
    }
    fn level(&mut self, id: u32) -> Checked<u8> {
        self.m.level(id)
    }
    fn item_in_repository(&mut self, id: u32, item: u32) -> Checked<bool> {
        self.m.item_in_repository(id, item)
    }
    fn stack_size(&mut self, item: u32) -> Checked<i32> {
        self.m.stack_size(item)
    }
    fn remove_item(&mut self, id: u32, item: u32) -> Checked<bool> {
        self.m.remove_item(id, item)
    }
}

impl UseWorld for UseMock {
    fn gui_panel(&mut self) -> Checked<u32> {
        Ok(0)
    }
    fn in_area(&mut self, _id: u32) -> Checked<bool> {
        Ok(true)
    }
    fn placeable(&mut self, id: u32) -> Checked<Option<Placeable>> {
        Ok((id == PLACEABLE).then_some(self.placeable))
    }
    fn opened_sound(&mut self, _appearance: u32) -> Checked<Vec<u8>> {
        Ok(b"gui_chestopen".to_vec())
    }
    fn animation_length(&mut self, _placeable: u32) -> Checked<Option<f64>> {
        Ok(None)
    }
    fn play_sound(&mut self, _sound: &[u8], _position: [f32; 3]) -> Checked<u32> {
        Ok(0)
    }
    fn item_container(&mut self, _item: u32) -> Checked<bool> {
        Ok(false)
    }
    fn client_open_item(&mut self, _id: u32) -> Checked<Option<u32>> {
        Ok(None)
    }
}

fn use_node() -> Vec<Param> {
    vec![Param::Object(PLACEABLE)]
}

fn run_use(u: &mut UseMock) -> Checked<Outcome> {
    use_object::ai_action_use_object(u, &Node { group: 2, params: &use_node() })
}

/// The calls the recorders see (the facing hook and the memory writes aren't recorded).
fn recorded_calls(u: &UseMock) -> Vec<Call> {
    u.m.calls.iter().filter(|c| !matches!(c, Call::FacingHook(_) | Call::SetAnimation { .. } | Call::SetOpening { .. })).cloned().collect()
}

fn on_used(by: u32, placeable: u32) -> Call {
    Call::Event { caller: by, object: placeable, kind: 10, script: Some(ScriptEvent::new(0x19)), absolute: false }
}

#[test]
fn a_placeable_without_an_inventory_goes_straight_to_its_on_used() {
    // The live run's game (001EBO placeables 0xc1 and 0x8d, answer 2): ResetActivity, SetActivity,
    // OnUsed; no key asked for, no opening.
    let mut u = UseMock::new();
    assert_eq!(run_use(&mut u), Ok(Outcome::Complete));
    assert_eq!(
        recorded_calls(&u),
        [Call::ResetActivity { id: ME, n: 2 }, Call::SetActivity { id: ME, flags: 4, on: 0, extra: 0 }, on_used(ME, PLACEABLE)]
    );
    assert!(u.keys_asked.is_empty(), "{:?}", u.keys_asked);
    assert!(!u.m.calls.iter().any(|c| matches!(c, Call::SetAnimation { .. } | Call::SetOpening { .. })));
    // Locked, with a key it could try, the same: the lock only counts for a container.
    let mut u = UseMock::new();
    u.lock.locked = 1;
    assert_eq!(run_use(&mut u), Ok(Outcome::Complete));
    assert!(u.keys_asked.is_empty());
    assert_eq!(recorded_calls(&u).last(), Some(&on_used(ME, PLACEABLE)));
}

#[test]
fn an_unlocked_container_opens_without_asking_for_a_key() {
    // With a player: the first run starts the opening and goes back behind a wait.
    let mut u = UseMock::container(false);
    assert_eq!(run_use(&mut u), Ok(Outcome::Complete));
    assert!(u.keys_asked.is_empty());
    assert!(u.m.calls.contains(&Call::SetOpening { placeable: PLACEABLE, opening: 1 }));
    assert!(u.m.calls.contains(&Call::SetAnimation { id: PLACEABLE, animation: use_object::OPEN_ANIMATION }));
    assert!(!recorded_calls(&u).contains(&on_used(ME, PLACEABLE)), "OnUsed comes with the second run");
    // Second run (the opening under way): the inventory opens, then OnUsed.
    u.placeable.opening = 1;
    u.m.calls.clear();
    assert_eq!(run_use(&mut u), Ok(Outcome::Complete));
    assert!(u.keys_asked.is_empty());
    assert!(u.m.calls.contains(&Call::OpenPlaceableInventory { placeable: PLACEABLE, opener: ME }));
    assert_eq!(recorded_calls(&u).last(), Some(&on_used(ME, PLACEABLE)));
}

#[test]
fn a_locked_container_asks_for_the_key_and_stays_shut_without_it() {
    let mut u = UseMock::container(true);
    assert_eq!(run_use(&mut u), Ok(Outcome::Complete));
    assert_eq!(u.keys_asked, [(ME, PLACEABLE, 0)]);
    assert_eq!(
        recorded_calls(&u),
        [
            Call::ResetActivity { id: ME, n: 2 },
            Call::SetActivity { id: ME, flags: 4, on: 0, extra: 0 },
            Call::Feedback { id: ME, message: 0xd, object: Some(PLACEABLE) },
            on_used(ME, PLACEABLE),
        ]
    );
    assert!(!u.m.calls.iter().any(|c| matches!(c, Call::SetOpening { .. })), "it didn't open");
    // With the key it opens as an unlocked one does.
    let mut u = UseMock::container(true);
    u.key = true;
    assert_eq!(run_use(&mut u), Ok(Outcome::Complete));
    assert_eq!(u.keys_asked, [(ME, PLACEABLE, 0)]);
    assert!(u.m.calls.contains(&Call::SetOpening { placeable: PLACEABLE, opening: 1 }));
    assert!(!u.m.calls.iter().any(|c| matches!(c, Call::Feedback { .. })));
    // A user with no creature part (no key to try) opens it.
    let mut u = UseMock::container(true);
    u.m.creatures.remove(&ME);
    run_use(&mut u).expect("runs");
    assert!(u.keys_asked.is_empty());
}

// --- AIActionLockObject --------------------------------------------------------------------

use crate::lock as lock_lift;

/// The first 151HAR run's lock (door 0x3, step 4): an unlocked door that needs no key, the
/// actor (a party member with a Security rank of 25, not in combat) 1.9 m from it, the lock
/// animation already played (the flag set by the run before).
fn door_lock_mock() -> UseMock {
    let mut u = UseMock::new();
    let mut door = object(PLACEABLE, object_kind::DOOR, [0.0, 1.9, 0.0]);
    door.door = true;
    door.placeable = false;
    u.m.objects.insert(PLACEABLE, door);
    u.lock = Lock { door: true, locked: 0, key_required: 0, trap: 0, faction: 1, close_dc: 0 };
    u.m.rank = 25;
    u.m.flags.insert(Flag::LockAnimated, 1);
    u.m.creatures.insert(ME, Creature { party: true, ..Creature::default() });
    u
}

fn lock_calls(u: &UseMock) -> Vec<Call> {
    u.m.calls.iter().filter(|c| !matches!(c, Call::SetFlag { .. } | Call::SetLocked { .. })).cloned().collect()
}

#[test]
fn a_door_in_range_is_locked_and_the_run_ends_with_the_skill_message() {
    // What the game recorded (calls game [ResetActivity, Event 13, Event 10 / OnLock, SkillData,
    // StopTimingBar], the key answer 0 taken between): the lock set, the DC 1 beaten by the 20
    // that was taken plus the rank of 25.
    let mut u = door_lock_mock();
    assert_eq!(lock_lift::ai_action_lock_object(&mut u, &Node { group: 7, params: &use_node() }), Ok(Outcome::Complete));
    assert_eq!(u.keys_asked, [(ME, PLACEABLE, 1)]);
    assert_eq!(
        lock_calls(&u),
        [
            Call::ResetActivity { id: ME, n: 2 },
            Call::Event { caller: ME, object: PLACEABLE, kind: 13, script: None, absolute: false },
            Call::Event { caller: ME, object: PLACEABLE, kind: 10, script: Some(ScriptEvent::new(28)), absolute: false },
            Call::SkillData { id: ME, objects: vec![ME], integers: [329, 20, 25, 1, 1, 1, 329].map(Some).to_vec() },
            Call::StopTimingBar { id: ME },
        ]
    );
    assert!(u.m.calls.contains(&Call::SetLocked { target: PLACEABLE, door: true, locked: 1 }));
    assert!(u.m.calls.contains(&Call::SetFlag { id: ME, flag: Flag::LockAnimated, value: 0 }));
}

#[test]
fn a_door_out_of_range_sends_the_actor_walking_instead() {
    // What Rust did in the shadow run: it asked for the range after the game's run had locked
    // the door (a locked door's range is 0.1, not the radius), so the actor 1.9 m away had to walk
    // and no lock was made. The adapter now keeps the range as it was before the run.
    let mut u = door_lock_mock();
    u.m.in_range = false;
    assert_eq!(lock_lift::ai_action_lock_object(&mut u, &Node { group: 7, params: &use_node() }), Ok(Outcome::Complete));
    let calls = lock_calls(&u);
    assert_eq!(calls[0], Call::ResetActivity { id: ME, n: 2 });
    assert!(matches!(calls[1], Call::AddActionToFront { kind: 39, group: 7, .. }), "{calls:?}");
    assert!(matches!(calls[2], Call::AddActionToFront { kind: 19, group: 7, .. }));
    assert!(matches!(calls[3], Call::AddMoveToFront { .. }));
    assert_eq!(calls.len(), 4);
    assert!(u.keys_asked.is_empty());
}

#[test]
fn unlock_trap_trigger_stops_timing_bar() {
    use crate::objects_tests::{ME as OME, TARGET as OTARGET, World as ObjWorld};
    let mut w = ObjWorld::new().door(0, 0, Lock { door: true, locked: 1, key_required: 0, trap: 1, faction: 1, close_dc: 0 });
    w.in_range = true;
    w.reputation = 5; // hostile trap triggers!
    w.flags.insert(Flag::Faced, 1);
    w.flags.insert(Flag::UnlockAnimated, 1);
    let params = [Param::Object(OTARGET), Param::Object(INVALID), Param::Int(0)];
    assert_eq!(lock_lift::ai_action_unlock_object(&mut w, &Node { group: 7, params: &params }), Ok(Outcome::Failed));
    assert!(w.calls.contains(&Call::StopTimingBar { id: OME }), "trap interruption must dismiss HUD timing bar");
}

#[test]
fn item_cast_with_zero_charges_fails_even_after_window_elapsed() {
    // Regression: lag spike skips `elapsed < window`, entering `elapsed >= window` with `CAST_DONE == 0`.
    let mut c = CastMock::new(item_type::STIM);
    c.fields.insert((item_cast::ROUND_STARTED, true), 1);
    c.fields.insert((item_cast::FIELD_CASTING, false), 1);
    c.fields.insert((item_cast::FIELD_CAST_DONE, false), 0);
    c.uses = 0; // 0 uses left!
    let params = cast_node(Some((3, 4200))); // elapsed 800ms >= window
    assert_eq!(run_cast(&mut c, &params), Ok(Outcome::Failed));
    assert!(!c.m.calls.iter().any(|call| matches!(call, Call::ItemCast { .. })), "0-charge item must never fire ItemCast");
}

#[test]
fn door_saber_requires_saber_blocks_key_and_plot_and_posts_on_unlock() {
    use crate::door_actions::{ai_action_door_saber, field as door_field};
    use crate::interact::script_event;
    use crate::objects_tests::{ME as OME, TARGET as OTARGET, World as ObjWorld};
    let make = |has_saber: bool, key_req: u32, plot: bool| {
        let mut w = ObjWorld::new().door(0, 0, Lock { door: true, locked: 1, key_required: key_req, trap: 0, faction: 1, close_dc: 0 });
        w.in_range_flag = true;
        w.flags.insert(Flag::Faced, 1);
        w.set(OME, door_field::SABER_STARTED, 1);
        if has_saber {
            w.powered.insert(0x10, ITEM);
        }
        if plot {
            w.plot.insert(OTARGET);
        }
        w
    };
    let node = Node { group: 1, params: &[Param::Object(OTARGET)] };
    assert_eq!(ai_action_door_saber(&mut make(false, 0, false), &node), Ok(Outcome::Failed), "no lightsaber");
    assert_eq!(ai_action_door_saber(&mut make(true, 1, false), &node), Ok(Outcome::Failed), "key_required blocked");
    assert_eq!(ai_action_door_saber(&mut make(true, 0, true), &node), Ok(Outcome::Failed), "plot door blocked");
    let mut ok = make(true, 0, false);
    assert_eq!(ai_action_door_saber(&mut ok, &node), Ok(Outcome::Complete));
    assert!(ok.calls.iter().any(|c| matches!(c, Call::Event { script: Some(s), .. } if s.kind == script_event::UNLOCKED)), "OnUnlock fired");
}

#[test]
fn dialog_object_restores_input_active_on_swap_failure_and_yields_on_fade_or_pause() {
    use crate::dialog_object::{DialogWorld, PartyCharacter, ai_action_dialog_object};
    struct DlgMock {
        m: Mock,
        fading: bool,
        paused: bool,
        speaker_dead: bool,
    }
    impl InteractWorld for DlgMock {
        fn actor(&self) -> u32 { self.m.actor() }
        fn object(&mut self, id: u32) -> Checked<Option<Object>> { self.m.object(id) }
        fn dead(&mut self, id: u32) -> Checked<bool> { Ok(id == ME && self.speaker_dead) }
        fn creature(&mut self, id: u32) -> Checked<Option<Creature>> { self.m.creature(id) }
        fn current_hit_points(&mut self, id: u32) -> Checked<i16> { self.m.current_hit_points(id) }
        fn flag(&mut self, id: u32, flag: Flag) -> Checked<u32> { self.m.flag(id, flag) }
        fn in_use_range(&mut self, me: u32, target: u32, slack: f32) -> Checked<bool> { self.m.in_use_range(me, target, slack) }
        fn use_range(&mut self, me: u32, target: u32) -> Checked<([f32; 3], f32)> { self.m.use_range(me, target) }
        fn rand(&mut self) -> Checked<i32> { Ok(0) }
        fn player_creature(&mut self) -> Checked<Option<u32>> { Ok(Some(ME)) }
        fn has_client_object(&mut self, id: u32) -> Checked<bool> { self.m.has_client_object(id) }
        fn call(&mut self, call: Call) -> Checked<()> { self.m.call(call) }
    }
    impl DialogWorld for DlgMock {
        fn party_count(&mut self) -> Checked<i32> { Ok(0) }
        fn party_server_creature(&mut self, _: i32) -> Checked<Option<u32>> { Ok(None) }
        fn party_character(&mut self, _: u32) -> Checked<Option<PartyCharacter>> { Ok(None) }
        fn global_fading(&mut self) -> Checked<bool> { Ok(self.fading) }
        fn client_player_ready(&mut self, _: u32) -> Checked<bool> { Ok(true) }
        fn client_paused(&mut self) -> Checked<bool> { Ok(self.paused) }
        fn player_object(&mut self) -> Checked<Option<u32>> { Ok(Some(ME)) }
        fn client_creature_3bc(&mut self, _: u32) -> Checked<Option<u32>> { Ok(None) }
        fn has_client_creature(&mut self, _: u32) -> Checked<bool> { Ok(false) }
        fn conversation(&mut self, _: u32) -> Checked<(u32, bool)> { Ok((0, false)) }
        fn creature_11e8(&mut self, _: u32) -> Checked<u8> { Ok(0) }
    }
    let swap_params = [Param::Object(TARGET), Param::String(b"dlg".to_vec()), Param::Int(0), Param::Int(0), Param::Int(1), Param::Object(0x55)];
    let node = Node { group: 1, params: &swap_params };
    // 1. Dead speaker during swap must restore InputActive(1).
    let mut d = DlgMock { m: Mock::new(), fading: false, paused: false, speaker_dead: true };
    assert_eq!(ai_action_dialog_object(&mut d, &node), Ok(Outcome::Failed));
    assert!(d.m.calls.contains(&Call::InputActive(1)));
    // 2. Global fading returns InProgress cleanly (no tight-spin requeue).
    let mut d = DlgMock { m: Mock::new(), fading: true, paused: false, speaker_dead: false };
    assert_eq!(ai_action_dialog_object(&mut d, &node), Ok(Outcome::InProgress));
    assert!(d.m.calls.is_empty());
    // 3. Target vanished during fade still restores InputActive(1).
    let mut d = DlgMock { m: Mock::new(), fading: false, paused: false, speaker_dead: false };
    d.m.objects.remove(&TARGET);
    assert_eq!(ai_action_dialog_object(&mut d, &node), Ok(Outcome::Failed));
    assert!(d.m.calls.contains(&Call::InputActive(1)));
    // 4. Client paused yields InProgress cleanly.
    let plain_params = [Param::Object(TARGET), Param::String(b"dlg".to_vec()), Param::Int(0), Param::Int(0), Param::Int(1), Param::Object(INVALID)];
    let mut d = DlgMock { m: Mock::new(), fading: false, paused: true, speaker_dead: false };
    assert_eq!(ai_action_dialog_object(&mut d, &Node { group: 1, params: &plain_params }), Ok(Outcome::InProgress));
}

#[test]
fn check_move_to_point_runs_standalone_without_memory_word_and_caps_retries() {
    use crate::move_checks::{CheckNode, COMPLETE, FAILED, MOVE_RETRY_CAP, MoveCall, MoveCheckWorld, check_move_to_point};
    struct MoveMock;
    impl MoveCheckWorld for MoveMock {
        fn id(&self) -> u32 { ME }
        fn dead(&mut self) -> Checked<u32> { Ok(0) }
        fn party_member(&mut self) -> Checked<bool> { Ok(false) }
        fn current_hit_points(&mut self) -> Checked<i16> { Ok(10) }
        fn word_500(&mut self) -> Checked<u32> { Ok(0) }
        fn has_owner(&mut self) -> Checked<bool> { Ok(false) }
        fn movement_flags(&mut self) -> Checked<u16> { Ok(2) }
        fn has_request(&mut self) -> Checked<bool> { Ok(true) }
        fn request_word(&mut self, _: usize) -> Checked<u32> { Ok(0.5f32.to_bits()) }
        fn inter_area_entry(&mut self, _: usize) -> Checked<u32> { Ok(0) }
        fn position(&mut self) -> Checked<[f32; 3]> { Ok([0.0, 0.0, 0.0]) }
        fn area(&mut self) -> Checked<u32> { Ok(0x7) }
        fn area_object_id(&mut self, area: u32) -> Checked<u32> { Ok(area) }
        fn game_object(&mut self, id: u32) -> Checked<Option<crate::move_checks::GameObject>> {
            Ok((id == 0x7).then_some(crate::move_checks::GameObject { null: false, kind: 4, as_object: true, as_creature: false }))
        }
        fn object_area(&mut self, _: u32, _: bool) -> Checked<u32> { Ok(0x7) }
        fn object_position(&mut self, _: u32, _: bool) -> Checked<[f32; 3]> { Ok([0.0; 3]) }
        fn creature_bound_at(&mut self, _: u32) -> Checked<[f32; 3]> { Ok([0.0; 3]) }
        fn module_area(&mut self) -> Checked<u32> { Ok(0x7) }
        fn use_range(&mut self, _: u32) -> Checked<([f32; 3], f32)> { Ok(([0.0; 3], 1.0)) }
        fn in_use_range(&mut self, _: u32, _: f32, _: u32, _: u32) -> Checked<bool> { Ok(false) }
        fn point_away(&mut self, _: u32, _: [f32; 3], _: [f32; 3], _: f32) -> Checked<[f32; 3]> { Ok([0.0; 3]) }
        fn queue(&mut self) -> Checked<Vec<crate::move_checks::QueuedNode>> { Ok(vec![]) }
        fn client_party_index(&mut self) -> Checked<Option<usize>> { Ok(None) }
        fn client_leader(&mut self) -> Checked<u32> { Ok(INVALID) }
        fn owner(&mut self) -> Checked<Option<crate::move_checks::Owner>> { Ok(None) }
        fn memory_word(&mut self, _: u32) -> Checked<u32> { Err(Decline) } // must NOT be called!
        fn call(&mut self, _: MoveCall) -> Checked<()> { Ok(()) }
    }
    let mut node = CheckNode { group: 1, words: [0; 13] };
    node.words[0] = 10.0f32.to_bits(); // far away x=10
    node.words[3] = 0x7; // area_id
    node.words[4] = INVALID; // target
    node.words[5] = 1; // run = 1
    node.words[6] = 0; // retries = 0
    assert_eq!(check_move_to_point(&mut MoveMock, &node), Ok(COMPLETE), "must succeed without calling memory_word");
    node.words[6] = MOVE_RETRY_CAP;
    assert_eq!(check_move_to_point(&mut MoveMock, &node), Ok(FAILED), "must stop retrying at MOVE_RETRY_CAP");
}
