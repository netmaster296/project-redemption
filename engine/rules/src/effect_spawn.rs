//! - type 87: the item in the right hand (inventory slot 0x10) taken away, into the
//! effect creator's hands (CItemRepository::AddItem) when it asks so and has none, else dropped at
//! a point scattered by four rand calls
//! - type 102, force jump: the jumper turned to its target, a type 103 copy applied
//! 300 ms on through the AI master's event 5, and the visual 0x3ea
//! - type 103: the jump itself: the jumper's path to the target at its desired
//! attack range (CServerExoApp::TestSafeLocation there), or, where that isn't safe, onto the
//! target's own place with the target walked away along the same line and set in state 0xd
//! - types 6 and 89, the summon and the party creature (their removal
//! is round 11's): a creature made from the template the effect names (a new
//! CSWSCreature, LoadFromTemplate), placed at a safe location near the effect's point, and either
//! announced to the AI master (event 0x18 after the effect's delay, with a visual) or added to the
//! area at once as a party member with its OnSpawn script run.
//!
//! What the plan can't do through StateWorld's other methods is a `SpawnCall`: the runtime carries it
//! out through `SpawnWorld` over the game's functions at their addresses, tsl-world records it and
//! tsl-sim carries it out through `SpawnWorld` over its own objects. The made creature and the
//! effect of AddItem are known only once they happen, so the summons and the disarm into the
//! creator's hands are whole calls (`perform_call`), the same code on both sides.

use crate::effect_state::{Copied, DURATION_TEMPORARY, Plan, StateWorld, Step};
use crate::game_effect::{DURATION_INSTANT, INVALID};
use crate::{Answer, Need};

// --- the types and constants -------------------------------------------------------------------

pub const TYPE_SUMMON: u16 = 6;
pub const TYPE_SET_STATE: u16 = 8;
pub const TYPE_VISUAL: u16 = 0x1e;
pub const TYPE_MOVE: u16 = 79;
pub const TYPE_DISARM: u16 = 87;
pub const TYPE_PARTY_CREATURE: u16 = 89;
pub const TYPE_FORCE_JUMP: u16 = 102;
pub const TYPE_FORCE_JUMP_LAND: u16 = 103;

pub const OBJECT_CREATURE: u8 = 5;
pub const OBJECT_PLACEABLE: u8 = 9;

/// Type 79 on a placeable: AddEventDeltaTime(0, 2000, the effect's creator, the placeable, 4 (the
/// dword at ), 0).
pub const MOVE_PLACEABLE_DELAY: u32 = 2000;
pub const MOVE_PLACEABLE_EVENT: u32 = 4;
pub const MOVE_REMOVAL_PAUSE: u32 = 2000;
/// ComputeSafeLocation's range in 79's removal, 87 and the summon, and in
/// the party creature.
pub const SAFE_RANGE: f32 = 20.0;
pub const PARTY_SAFE_RANGE: f32 = 10.0;

/// Type 87: the creature's must be set; the inventory slot it empties (the right hand
/// GetItemInSlot(0x10)); the item's bit 3 (it can be dropped) and.
pub const DISARM_SLOT: u32 = 0x10;
/// The scatter: rand % 2 picks the sign, rand % 25 / 10.0 the amount.
pub const SCATTER_STEPS: i32 = 25;
pub const SCATTER_DIVISOR: f64 = 10.0;
/// The heights added: 0.2 to the ground's and 0.1 over the creator's feet
/// both are the floats widened.
pub const DROP_LIFT: f64 = 0.200_000_002_980_232_24;
pub const HAND_LIFT: f64 = 0.100_000_001_490_116_12;
/// The event an item that can't be dropped is given.
pub const ITEM_EVENT: u32 = 11;

/// Force jump: the copy applied after 300 ms (AddEventDeltaTime's apply kind 5) is a temporary
/// type 103 aimed at the target (object 0), and the visual is 0x3ea (instant).
pub const JUMP_DELAY: u32 = 300;
pub const EVENT_APPLY_EFFECT: u32 = 5;
pub const JUMP_VISUAL: i32 = 0x3ea;
/// The jump's movement states: the jumper 5, the target walked away 6; the target's
/// set state (a temporary type 8 copy, integer 0).
pub const JUMPER_STATE: u32 = 5;
pub const PUSHED_STATE: u32 = 6;
pub const JUMP_SET_STATE: i32 = 0xd;

/// The summon's event to the AI master and its delay's unit.
pub const SUMMON_EVENT: u32 = 0x18;
pub const MS_PER_SECOND: i32 = 1000;
/// The party creature's script: the creature's script slot 8, run with
/// and = 1.
pub const PARTY_SCRIPT: u8 = 8;
pub const PARTY_LIMIT: i32 = 3;

/// A spawn's last part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpawnEnd {
    /// The summon (6): the visual (unless the effect's integer 0 is -1) applied to the area at the
    /// point with the summoner's orientation (a new CGameEffect(1), type 0x1e, instant, integer 0;
    /// CSWSArea::ApplyEffect(it, &point, &orientation)), then AddEventDeltaTime(0, delay, summoner,
    /// summoner, 0x18, {floats 0-2 = the point, object 0 = the made creature}).
    Summon { visual: Option<i32>, orientation: [u32; 3], delay_ms: u32, summoner: u32 },
    /// The party creature (89): on it, = 1, its script
    /// slot 8 run.
    Party,
}

/// The summon's and the party creature's creature: `new CSWSCreature(OBJECT_INVALID, 0)`, for 89
/// SetInParty(1, 1), LoadFromTemplate(CResRef(the effect's string 0), 0) (for 6 only when the area
/// is there), then the area: none destroys it again (its virtual destructor); else
/// ComputeSafeLocation(&point, range, its path, 0, &out): found, the point is out's x and y at
/// ComputeHeight(&out, flag, 0, 0); not found, the point as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spawn {
    pub template: Vec<u8>,
    pub party: bool,
    pub area: Option<u32>,
    pub at: [u32; 3],
    pub range: u32,
    pub height_flag: u32,
    pub end: SpawnEnd,
}

/// The game functions round 13 calls that the plan can't do itself (object ids throughout).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpawnCall {
    /// on the creature : the creatures attacking it in its area let go.
    LetGo(u32),
    LastPlace { c: u32, area: u32, at: [u32; 3] },
    AddToArea { c: u32, area: u32, at: [u32; 3] },
    PlaceableAddToArea { p: u32, area: u32, at: [u32; 3] },
    RemoveItem { from: u32, item: u32 },
    ItemPossessor { item: u32, owner: u32 },
    ItemToArea { item: u32, area: u32, at: [u32; 3] },
    /// AddEventDeltaTime(0, 0, creator, item, 11, 0).
    ItemEvent { creator: u32, item: u32 },
    /// 87 into the creator's hands: on the creator (its repository) and
    /// AddItem(&item, 1, 0, 1); refused with the item still there, CSWSItem::AddToArea(area, the
    /// creator's x, y and z + 0.1, 1); the item still there (AddItem may take it), its possessor the
    /// creator.
    ToHands { to: u32, item: u32, area: u32, at: [u32; 3] },
    MoveToFront { c: u32, to: [u32; 3], area: u32 },
    Jump { c: u32, points: [u32; 4], state: u32 },
    /// The summon or the party creature (`perform_spawn`).
    Spawn(Spawn),
}

/// One thing a round-13 handler does (`Step::Spawn`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpawnStep<C> {
    Call(SpawnCall),
    /// SetObjectID(i, id) on the handler's own effect.
    OwnObject(usize, u32),
    /// A copy of the effect (the copy constructor) with object 0 set, queued:
    /// AddEventDeltaTime(0, delay, caller, target, 5, copy).
    QueueCopy { copy: Copied, object0: u32, delay_ms: u32, caller: u32, target: u32 },
    /// A copy of the effect applied to another creature: ApplyEffect(copy, 0, 0) on it.
    CopyOn { target: C, copy: Copied },
}

fn plan<O, C>(ret: u32, o: Option<O>, c: Option<C>, steps: Vec<Step<C>>) -> Plan<O, C> {
    Plan { ret, object: o, creature: c, steps }
}

fn done<O, C>(ret: u32) -> Plan<O, C> {
    plan(ret, None, None, Vec::new())
}

fn spawn<C>(s: SpawnStep<C>) -> Step<C> {
    Step::Spawn(s)
}

fn call<C>(c: SpawnCall) -> Step<C> {
    Step::Spawn(SpawnStep::Call(c))
}

fn bits(p: [f32; 3]) -> [u32; 3] {
    p.map(f32::to_bits)
}

/// `fld dword; fmul dword; fstp dword`: each product a float.
pub fn scaled(r: f32, n: [f32; 3]) -> [f32; 3] {
    n.map(|x| (r as f64 * x as f64) as f32)
}

/// operator*: b + a, each sum a float.
pub fn sum(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (b[i] as f64 + a[i] as f64) as f32)
}

/// The effect's floats 0-2.
fn floats<W: StateWorld + ?Sized>(w: &W, e: W::Effect) -> [f32; 3] {
    std::array::from_fn(|i| f32::from_bits(w.effect_float(e, i)))
}

// --- type 79 -----------------------------------------------------------------------------------

pub fn plan_move<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let e = e.need()?;
    let area = w.effect_object(e, 0);
    if !w.area_exists(area)? {
        return Ok(done(1));
    }
    let o = o.need()?;
    match w.object_type_byte(o) {
        OBJECT_CREATURE => {
            let c = w.object_creature(o)?.need()?;
            // The round is used without a check.
            w.round_paused(c)?;
            let id = w.object_id(o);
            let steps = vec![
                Step::ClearAllActions,
                call(SpawnCall::LetGo(id)),
                call(SpawnCall::LastPlace { c: id, area, at: bits(w.position(c)) }),
                Step::RoundPauseTimer { ms: 0, fixed: 1 },
                Step::RoundPaused { paused: 1, by: id },
                Step::Rest(crate::effect_rest::RestCall::Action35(c, 1)),
            ];
            Ok(plan(0, Some(o), Some(c), steps))
        }
        OBJECT_PLACEABLE => {
            let call = crate::effect_rest::RestCall::QueueEvent { delay_ms: MOVE_PLACEABLE_DELAY, creator: w.effect_creator(e), target: w.object_id(o), kind: MOVE_PLACEABLE_EVENT };
            Ok(plan(0, Some(o), None, vec![Step::Rest(call)]))
        }
        _ => Ok(done(1)),
    }
}

pub fn plan_move_removal<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let e = e.need()?;
    let point = floats(w, e);
    let area = w.effect_object(e, 0);
    let there = w.area_exists(area)?;
    let o = o.need()?;
    match w.object_type_byte(o) {
        OBJECT_CREATURE => {
            let c = w.object_creature(o)?.need()?;
            if !there {
                return Err(crate::Left);
            }
            w.round_paused(c)?;
            let id = w.object_id(o);
            let mut steps = vec![
                Step::ClearAllActions,
                Step::RoundPaused { paused: 0, by: INVALID },
                Step::RoundPauseTimer { ms: MOVE_REMOVAL_PAUSE, fixed: 0 },
                Step::RoundPaused { paused: 1, by: INVALID },
                Step::Rest(crate::effect_rest::RestCall::Action34(c)),
            ];
            let at = match w.safe_location(area, point, SAFE_RANGE, c, 0)? {
                Some(out) => [out[0], out[1], w.area_height(area, out, 0)?],
                None => {
                    let h = w.area_height(area, point, 0)?;
                    steps.push(Step::OwnFloat(2, h.to_bits()));
                    [point[0], point[1], h]
                }
            };
            steps.push(call(SpawnCall::AddToArea { c: id, area, at: bits(at) }));
            Ok(plan(1, Some(o), Some(c), steps))
        }
        OBJECT_PLACEABLE => {
            if !there {
                return Err(crate::Left);
            }
            let p = w.object_id(o);
            Ok(plan(1, Some(o), None, vec![call(SpawnCall::PlaceableAddToArea { p, area, at: bits(point) })]))
        }
        _ => Ok(done(1)),
    }
}

// --- type 87 -----------------------------------------------------------------------------------

/// rand % 2 as the handler takes it and rand %
/// 25 / 10.0 stored as a float: one coordinate moved by the amount, up for an odd first draw, down
/// for an even one (`fadd` / `fsubr`, each a float). The seed after the two draws.
pub fn scatter(seed: u32, x: f32) -> (u32, f32) {
    let (seed, side) = crate::dice::rand_step(seed);
    let (seed, step) = crate::dice::rand_step(seed);
    let side = if side as u32 & 0x8000_0001 == 0 { 0 } else { 1 };
    let amount = ((step % SCATTER_STEPS) as f64 / SCATTER_DIVISOR) as f32;
    let moved = if side != 0 { (amount as f64 + x as f64) as f32 } else { (x as f64 - amount as f64) as f32 };
    (seed, moved)
}

pub fn plan_disarm<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(1)) };
    if w.disarmable(c)? == 0 {
        return Ok(plan(1, Some(o), Some(c), Vec::new()));
    }
    let e = e.need()?;
    let creator = w.creature_by_id(w.effect_creator(e))?;
    let from = w.object_id(o);
    let own_item = |w: &W| w.slot_item_id(c, DISARM_SLOT);
    if w.effect_integer(e, 0)? == 1
        && let Some(maker) = creator
        && w.slot_item_id(maker, DISARM_SLOT)?.is_none()
        && let Some(item) = own_item(w)?
    {
        let (droppable, field_100) = w.item_drop_flags(item)?;
        let to = w.object_id(w.object_of(maker));
        let mut steps = vec![call(SpawnCall::RemoveItem { from, item })];
        if droppable {
            let mut at = w.position(maker);
            at[2] = (at[2] as f64 + HAND_LIFT) as f32;
            steps.push(call(SpawnCall::ToHands { to, item, area: w.object_area_id(o)?, at: bits(at) }));
        } else if field_100 == 1 {
            steps.push(call(SpawnCall::ItemEvent { creator: to, item }));
        }
        return Ok(plan(1, Some(o), Some(c), steps));
    }
    let Some(item) = own_item(w)? else { return Ok(plan(1, Some(o), Some(c), Vec::new())) };
    let (droppable, field_100) = w.item_drop_flags(item)?;
    let mut steps = vec![call(SpawnCall::RemoveItem { from, item })];
    if droppable {
        let position = w.position(c);
        let seed = w.rand_seed()?;
        let (seed, x) = scatter(seed, position[0]);
        let (seed, y) = scatter(seed, position[1]);
        let scattered = [x, y, position[2]];
        let area = w.object_area_id(o)?;
        let mut out = w.safe_location(area, scattered, SAFE_RANGE, c, 1)?.unwrap_or(scattered);
        out[2] = (w.area_height(area, out, 0)? as f64 + DROP_LIFT) as f32;
        steps.push(Step::Seed(seed));
        steps.push(call(SpawnCall::ItemPossessor { item, owner: INVALID }));
        steps.push(call(SpawnCall::ItemToArea { item, area, at: bits(out) }));
    } else if field_100 == 1 {
        let maker = creator.need()?;
        steps.push(call(SpawnCall::ItemEvent { creator: w.object_id(w.object_of(maker)), item }));
    }
    Ok(plan(1, Some(o), Some(c), steps))
}

// --- types 102 and 103 -------------------------------------------------------------------------

pub fn plan_force_jump<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(0)) };
    let e = e.need()?;
    let Some(t) = w.creature_by_id(w.effect_object(e, 0))? else { return Ok(plan(0, Some(o), Some(c), Vec::new())) };
    let target = w.object_id(w.object_of(t));
    let id = w.object_id(o);
    // The visual copy's SetInteger(0) must find one.
    w.effect_integer(e, 0)?;
    let steps = vec![
        Step::LockOrientation { target, flag: 0 },
        spawn(SpawnStep::QueueCopy { copy: Copied { duration_type: Some(DURATION_TEMPORARY), ..Copied::of(TYPE_FORCE_JUMP_LAND, &[]) }, object0: target, delay_ms: JUMP_DELAY, caller: id, target: id }),
        Step::Copy { copy: Copied { duration_type: Some(DURATION_INSTANT), ..Copied::of(TYPE_VISUAL, &[(0, JUMP_VISUAL)]) }, loading: 0 },
    ];
    Ok(plan(0, Some(o), Some(c), steps))
}

/// Where the jump lands and, where that isn't safe, where the target goes: from the jumper at `own`
/// to the target at `theirs`, the way (theirs - own, normalized) at the desired attack range `r`
/// short of the target; the target
/// pushed `r2` along the way.
pub fn jump_points(own: [f32; 3], theirs: [f32; 3], r: f32) -> ([f32; 3], [f32; 3]) {
    let way = crate::effect_state::normalize(crate::effect_state::difference(theirs, own));
    (crate::effect_state::difference(theirs, scaled(r, way)), way)
}

pub fn plan_force_jump_land<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    let o = o.need()?;
    let Some(c) = w.object_creature(o)? else { return Ok(done(0)) };
    let e = e.need()?;
    let Some(t) = w.creature_by_id(w.effect_object(e, 0))? else { return Ok(plan(0, Some(o), Some(c), Vec::new())) };
    let to = w.object_of(t);
    let target = w.object_id(to);
    let id = w.object_id(o);
    let own = w.position(c);
    let theirs = w.position(t);
    let r = w.desired_attack_range(c, target, 1)?;
    let (mut landing, way) = jump_points(own, theirs, r);
    // Both paths are read without a check.
    w.push_has_path(c)?;
    let mut steps = vec![Step::LockOrientation { target, flag: 0 }];
    if !w.test_safe_location(target, landing)? {
        w.push_has_path(t)?;
        let flag = w.round_master_flag(c)?;
        let r2 = w.desired_attack_range(c, target, flag)?;
        let away = sum(theirs, scaled(r2, way));
        landing = theirs;
        // The set state copy's SetInteger(0) must find one.
        w.effect_integer(e, 0)?;
        steps.extend([
            call(SpawnCall::MoveToFront { c: target, to: bits(away), area: w.object_area_id(to)? }),
            call(SpawnCall::Jump { c: target, points: [theirs[0], theirs[1], away[0], away[1]].map(f32::to_bits), state: PUSHED_STATE }),
            spawn(SpawnStep::CopyOn { target: t, copy: Copied { duration_type: Some(DURATION_TEMPORARY), ..Copied::of(TYPE_SET_STATE, &[(0, JUMP_SET_STATE)]) } }),
        ]);
    }
    steps.push(call(SpawnCall::Jump { c: id, points: [own[0], own[1], landing[0], landing[1]].map(f32::to_bits), state: JUMPER_STATE }));
    Ok(plan(0, Some(o), Some(c), steps))
}

// --- types 6 and 89 ----------------------------------------------------------------------------

/// What both spawns do with the effect first: object 0 at OBJECT_INVALID becomes the object's area
/// and floats 0-2 its position. Returns the area's id and the point.
fn spawn_place<W: StateWorld + ?Sized>(w: &W, o: W::Object, c: W::Creature, e: W::Effect, steps: &mut Vec<Step<W::Creature>>) -> Answer<(u32, [f32; 3])> {
    let mut area = w.effect_object(e, 0);
    let mut at = floats(w, e);
    if area == INVALID {
        area = w.object_area_id(o)?;
        at = w.position(c);
        steps.push(spawn(SpawnStep::OwnObject(0, area)));
        for (i, v) in at.iter().enumerate() {
            steps.push(Step::OwnFloat(i, v.to_bits()));
        }
    }
    Ok((area, at))
}

/// The template's name: the effect's string 0 (CopyStringFromList(0); an empty string where there
/// is none).
fn template<W: StateWorld + ?Sized>(w: &W, e: W::Effect) -> Answer<Vec<u8>> {
    Ok(w.effect_string(e, 0)?.unwrap_or_default())
}

/// The summon's delay: float 3 when above 0.0 (`fcomp; test ah, 0x41; jne`: NaN, 0 and below give
/// 0.0), truncated (fistp with the rounding control at 0xc00) to a 64-bit integer whose low dword
/// times 1000 (`imul`, wrapping) is the milliseconds.
pub fn summon_delay(float3: f32) -> u32 {
    let delay = if float3 as f64 > 0.0 { float3 } else { 0.0 };
    let whole = delay as f64;
    // fistp's integer indefinite (low dword 0) for what an i64 can't hold (2^63 and beyond).
    const TWO_63: f64 = 9_223_372_036_854_775_808.0;
    let low = if whole.is_finite() && whole.abs() < TWO_63 { whole.trunc() as i64 as u32 } else { 0 };
    (low as i32).wrapping_mul(MS_PER_SECOND) as u32
}

pub fn plan_summon<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>, loading: u32) -> Answer<Plan<W::Object, W::Creature>> {
    if loading == 1 {
        return Ok(done(0));
    }
    let o = o.need()?;
    let c = w.object_creature(o)?;
    let (Some(e), Some(c)) = (e, c) else { return Ok(done(0)) };
    let mut steps = Vec::new();
    let (area, at) = spawn_place(w, o, c, e, &mut steps)?;
    let there = w.area_exists(area)?;
    let visual = if there { w.effect_integer(e, 0)? } else { -1 };
    let end = SpawnEnd::Summon {
        visual: (visual != -1).then_some(visual),
        orientation: bits(w.orientation(c)),
        delay_ms: summon_delay(f32::from_bits(w.effect_float(e, 3))),
        summoner: w.object_id(o),
    };
    let s = Spawn { template: template(w, e)?, party: false, area: there.then_some(area), at: bits(at), range: SAFE_RANGE.to_bits(), height_flag: 0, end };
    steps.push(call(SpawnCall::Spawn(s)));
    Ok(plan(0, Some(o), Some(c), steps))
}

pub fn plan_party_creature<W: StateWorld + ?Sized>(w: &W, o: Option<W::Object>, e: Option<W::Effect>) -> Answer<Plan<W::Object, W::Creature>> {
    if w.client_party_count()? >= w.party_limit()? {
        return Ok(done(1));
    }
    let o = o.need()?;
    let c = w.object_creature(o)?;
    let (Some(e), Some(c)) = (e, c) else { return Ok(done(0)) };
    let mut steps = Vec::new();
    let template = template(w, e)?;
    let (area, at) = spawn_place(w, o, c, e, &mut steps)?;
    let there = w.area_exists(area)?;
    let s = Spawn { template, party: true, area: there.then_some(area), at: bits(at), range: PARTY_SAFE_RANGE.to_bits(), height_flag: 1, end: SpawnEnd::Party };
    steps.push(call(SpawnCall::Spawn(s)));
    Ok(plan(0, Some(o), Some(c), steps))
}

// --- performing --------------------------------------------------------------------------------

/// What `SpawnCall`s need of the world: the game's functions (the runtime) or the simulation's own
/// objects (tsl-sim). Ids throughout; a made creature is its new id.
pub trait SpawnWorld {
    fn let_go(&mut self, c: u32) -> Answer<()>;
    fn set_last_place(&mut self, c: u32, area: u32, at: [f32; 3]) -> Answer<()>;
    fn add_to_area(&mut self, c: u32, area: u32, at: [f32; 3]) -> Answer<()>;
    fn placeable_add_to_area(&mut self, p: u32, area: u32, at: [f32; 3]) -> Answer<()>;
    fn remove_item(&mut self, from: u32, item: u32) -> Answer<()>;
    fn item_possessor(&mut self, item: u32, owner: u32) -> Answer<()>;
    fn item_to_area(&mut self, item: u32, area: u32, at: [f32; 3]) -> Answer<()>;
    fn item_event(&mut self, creator: u32, item: u32) -> Answer<()>;
    /// on `to` and AddItem(&item, 1, 0, 1): (AddItem's answer, whether the item
    /// pointer it was handed is still set).
    fn repository_add(&mut self, to: u32, item: u32) -> Answer<(bool, bool)>;
    fn move_to_front(&mut self, c: u32, to: [f32; 3], area: u32) -> Answer<()>;
    /// The path block and movement state (`SpawnCall::Jump`), then WalkUpdateLocation_QuickWalk(1).
    fn jump(&mut self, c: u32, points: [f32; 4], state: u32) -> Answer<()>;
    /// `new CSWSCreature(OBJECT_INVALID, 0)` (it takes the next id), then with `party`
    /// SetInParty(1, 1) and with a template LoadFromTemplate(CResRef(template), 0): the made
    /// creature's id.
    fn make_creature(&mut self, template: Option<&[u8]>, party: bool) -> Answer<u32>;
    /// The made creature destroyed (its virtual destructor, 1).
    fn destroy_made(&mut self, made: u32) -> Answer<()>;
    /// ComputeSafeLocation(&point, range, the made creature's path, 0, &out) on the area: Some(out)
    /// when it answers 1.
    fn made_safe_location(&mut self, area: u32, point: [f32; 3], range: f32, made: u32) -> Answer<Option<[f32; 3]>>;
    /// CSWSArea::ComputeHeight(&point, flag, 0, 0).
    fn height(&mut self, area: u32, point: [f32; 3], flag: u32) -> Answer<f32>;
    /// A new CGameEffect(1), type 0x1e, instant, integer 0 = visual; CSWSArea::ApplyEffect(it, &at,
    /// &orientation).
    fn area_visual(&mut self, area: u32, visual: i32, at: [f32; 3], orientation: [f32; 3]) -> Answer<()>;
    /// AddEventDeltaTime(0, delay, summoner, summoner, 0x18, {floats 0-2 = at, object 0 = made}).
    fn queue_summon(&mut self, delay_ms: u32, summoner: u32, at: [f32; 3], made: u32) -> Answer<()>;
    /// = 1 on the made creature.
    fn set_made_joined(&mut self, made: u32) -> Answer<()>;
    fn run_made_script(&mut self, made: u32, slot: u8) -> Answer<()>;
}

fn floats_of<const N: usize>(b: [u32; N]) -> [f32; N] {
    b.map(f32::from_bits)
}

/// The summon or the party creature, in the game's order: the made creature's id (None: destroyed
/// for want of an area).
pub fn perform_spawn<W: SpawnWorld + ?Sized>(w: &mut W, s: &Spawn) -> Answer<Option<u32>> {
    let template = (s.party || s.area.is_some()).then_some(&s.template[..]);
    let made = w.make_creature(template, s.party)?;
    let Some(area) = s.area else {
        w.destroy_made(made)?;
        return Ok(None);
    };
    let want = floats_of(s.at);
    let at = match w.made_safe_location(area, want, f32::from_bits(s.range), made)? {
        Some(out) => [out[0], out[1], w.height(area, out, s.height_flag)?],
        None => want,
    };
    match &s.end {
        SpawnEnd::Summon { visual, orientation, delay_ms, summoner } => {
            if let Some(v) = visual {
                w.area_visual(area, *v, at, floats_of(*orientation))?;
            }
            w.queue_summon(*delay_ms, *summoner, at, made)?;
        }
        SpawnEnd::Party => {
            w.add_to_area(made, area, at)?;
            w.set_made_joined(made)?;
            w.run_made_script(made, PARTY_SCRIPT)?;
        }
    }
    Ok(Some(made))
}

/// A `SpawnCall` carried out: the made creature's id for a spawn that kept one.
pub fn perform_call<W: SpawnWorld + ?Sized>(w: &mut W, call: &SpawnCall) -> Answer<Option<u32>> {
    match call {
        SpawnCall::LetGo(c) => w.let_go(*c)?,
        SpawnCall::LastPlace { c, area, at } => w.set_last_place(*c, *area, floats_of(*at))?,
        SpawnCall::AddToArea { c, area, at } => w.add_to_area(*c, *area, floats_of(*at))?,
        SpawnCall::PlaceableAddToArea { p, area, at } => w.placeable_add_to_area(*p, *area, floats_of(*at))?,
        SpawnCall::RemoveItem { from, item } => w.remove_item(*from, *item)?,
        SpawnCall::ItemPossessor { item, owner } => w.item_possessor(*item, *owner)?,
        SpawnCall::ItemToArea { item, area, at } => w.item_to_area(*item, *area, floats_of(*at))?,
        SpawnCall::ItemEvent { creator, item } => w.item_event(*creator, *item)?,
        SpawnCall::ToHands { to, item, area, at } => {
            let (added, still) = w.repository_add(*to, *item)?;
            if !added && still {
                w.item_to_area(*item, *area, floats_of(*at))?;
            }
            if still {
                w.item_possessor(*item, *to)?;
            }
        }
        SpawnCall::MoveToFront { c, to, area } => w.move_to_front(*c, floats_of(*to), *area)?,
        SpawnCall::Jump { c, points, state } => w.jump(*c, floats_of(*points), *state)?,
        SpawnCall::Spawn(s) => return perform_spawn(w, s),
    }
    Ok(None)
}

/// One round-13 step on the handler's object (and its creature, where it is one).
pub fn perform_spawn_step<W: StateWorld + ?Sized>(w: &mut W, o: W::Object, e: Option<W::Effect>, step: &SpawnStep<W::Creature>) -> Answer<()> {
    match step {
        SpawnStep::Call(c) => w.spawn_call(o, e, c.clone()),
        SpawnStep::OwnObject(i, id) => {
            w.set_effect_object(e.need()?, *i, *id);
            Ok(())
        }
        SpawnStep::QueueCopy { copy, object0, delay_ms, caller, target } => {
            let x = copied(w, e.need()?, copy)?;
            w.set_effect_object(x, 0, *object0);
            w.queue_effect_event_after(*delay_ms, *caller, *target, EVENT_APPLY_EFFECT, x)
        }
        SpawnStep::CopyOn { target, copy } => {
            let x = copied(w, e.need()?, copy)?;
            let to = w.object_of(*target);
            w.apply_effect_nested(to, x, 0, 0)
        }
    }
}

/// The copy a step describes (the copy constructor, then the type, the duration type and the
/// integers), made, not applied.
fn copied<W: StateWorld + ?Sized>(w: &mut W, e: W::Effect, copy: &Copied) -> Answer<W::Effect> {
    let x = w.copy_effect(e)?;
    w.set_effect_type(x, copy.kind);
    if let Some(d) = copy.duration_type {
        let subtype = w.effect_subtype(x) & !crate::game_effect::DURATION_BITS | d;
        w.set_effect_subtype(x, subtype);
    }
    for &(i, v) in &copy.ints {
        w.set_effect_integer(x, i, v);
    }
    Ok(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect_state::Handler;

    #[test]
    fn round_13_is_the_tables_entries() {
        let (apply, remove) = crate::effect_small::handler_tables();
        for h in Handler::ALL.into_iter().filter(|h| h.round13()) {
            let (types, is_apply) = h.types();
            for &k in types {
                let table = if is_apply { apply } else { remove };
                assert_eq!(table[k as usize], h.address(), "{h:?} type {k}");
            }
        }
        // 87, 102 and 103 share the do-nothing removal; 6's and 89's is round 11's.
        for k in [TYPE_DISARM, TYPE_FORCE_JUMP, TYPE_FORCE_JUMP_LAND] {
            assert_eq!(remove[k as usize], 0x0059_f6f0);
        }
        assert_eq!(remove[TYPE_SUMMON as usize], 0x0059_9d90);
        assert_eq!(remove[TYPE_PARTY_CREATURE as usize], 0x0059_9d90);
    }

    #[test]
    fn the_scatter_is_two_draws_a_coordinate() {
        // From seed 0: the first draw 0x26 (even: down), the second 0x1e (30 % 25 = 5: 0.5).
        let (s1, a) = crate::dice::rand_step(0);
        let (s2, b) = crate::dice::rand_step(s1);
        let (seed, x) = scatter(0, 10.0);
        assert_eq!(seed, s2);
        let amount = ((b % 25) as f64 / 10.0) as f32;
        let want = if a & 1 == 1 { 10.0 + amount } else { 10.0 - amount };
        assert_eq!(x.to_bits(), want.to_bits());
        // The amount is a float before the add: 0.3 is 0.3f, then 1.0 + 0.3f rounds once.
        assert_eq!(((3.0f64 / 10.0) as f32 as f64 + 1.0) as f32, 1.3f32);
    }

    #[test]
    fn the_summon_delay_truncates_to_whole_seconds() {
        assert_eq!(summon_delay(2.9), 2000);
        assert_eq!(summon_delay(0.5), 0);
        assert_eq!(summon_delay(0.0), 0);
        assert_eq!(summon_delay(-3.0), 0);
        assert_eq!(summon_delay(f32::NAN), 0);
        assert_eq!(summon_delay(3.0), 3000);
        // imul wraps: 5,000,000 s is 5e9 ms, past 32 bits.
        assert_eq!(summon_delay(5_000_000.0), 5_000_000i32.wrapping_mul(1000) as u32);
        // Past an i64: the integer indefinite's low dword (0).
        assert_eq!(summon_delay(f32::INFINITY), 0);
    }

    #[test]
    fn the_jump_lands_short_of_the_target() {
        // Along +x from (0, 0, 0) to (10, 0, 0) at 2.0: (8, 0, 0).
        let (landing, way) = jump_points([0.0; 3], [10.0, 0.0, 0.0], 2.0);
        assert_eq!(landing, [8.0, 0.0, 0.0]);
        assert_eq!(way, [1.0, 0.0, 0.0]);
        // The target on the jumper: normalize's (1, 0, 0).
        let (landing, _) = jump_points([3.0, 4.0, 0.0], [3.0, 4.0, 0.0], 1.0);
        assert_eq!(landing, [2.0, 4.0, 0.0]);
        // Pushed away: theirs + r2 x way.
        assert_eq!(sum([10.0, 0.0, 0.0], scaled(1.5, [1.0, 0.0, 0.0])), [11.5, 0.0, 0.0]);
        // Each product is a float: 0.1f x 3.0f.
        assert_eq!(scaled(3.0, [0.1, 0.0, 0.0])[0].to_bits(), ((3.0f64 * 0.1f32 as f64) as f32).to_bits());
    }
}
