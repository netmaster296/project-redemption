//! - **EventActivateItem**: a CScriptEvent (new, 0x34) of type 0x12 with objects
//! (the item, OBJECT_SELF, the item's dword - OBJECT_INVALID when GetItemByGameObjectID
//! finds none - and the target) and floats the location's position; pops the item, the location
//! and the target (-2001 for a failed pop), then pushes the event (a failed push is -2000).
//! - **ApplyEffectAtLocation**: pops the duration type, the effect, the location
//! and the duration. The effect's duration bits: 0 instant, 1 temporary with the
//! duration, anything else 2 permanent. The player's creature
//! (GetPlayerCreatureId -> GetCreatureByGameObjectID) and its area: CSWSArea::ApplyEffect(effect
//! the position, the orientation); without either the effect is destroyed.

use super::INVALID;
use super::presentation::{Done, POP_FAILED, PUSH_FAILED, Stack};
use super::script_routines::{Handler, Obj};
use crate::vm::Value;

/// The routines.
pub mod routine {
    pub const ACTION_FORCE_FOLLOW_OBJECT: u16 = 167;
    pub const APPLY_EFFECT_AT_LOCATION: u16 = 216;
    pub const ACTION_MOVE_AWAY_FROM_LOCATION: u16 = 360;
    pub const EVENT_ACTIVATE_ITEM: u16 = 424;
    pub const CREATURE_FLOURISH_WEAPON: u16 = 847;
}

pub const HANDLERS: &[Handler] = &[
    Handler { address: 0x0066a590, size: 955, routines: &[360], pop_codes: 3, push_codes: 0, name: "ActionMoveAwayFromLocation" },
    Handler { address: 0x00669c80, size: 826, routines: &[167], pop_codes: 2, push_codes: 0, name: "ActionForceFollowObject" },
    Handler { address: 0x00678890, size: 690, routines: &[424], pop_codes: 1, push_codes: 1, name: "EventActivateItem" },
    Handler { address: 0x0066b8a0, size: 688, routines: &[847], pop_codes: 1, push_codes: 0, name: "CreatureFlourishWeapon" },
    Handler { address: 0x0066d4d0, size: 681, routines: &[216], pop_codes: 4, push_codes: 0, name: "ApplyEffectAtLocation" },
];

/// The move-away distance's default, the actions' kinds and the integer 0x2c carries.
pub const MOVE_AWAY_DEFAULT: f32 = 40.0;
pub const MOVE_AWAY_CHECK: u32 = 0x2c;
pub const MOVE_AWAY_TRIES: i32 = 10;
pub const FORCE_FOLLOW: u32 = 0x37;
pub const FORCE_FOLLOW_CHECK: u32 = 0x3a;
pub const GROUP_NEW: u16 = 0xffff;
pub const GROUP_CURRENT: u16 = 0xfffe;
/// EventActivateItem's event type.
pub const ACTIVATE_ITEM: u16 = 0x12;
/// The flourish: the client's animation states that end it, the two equipment slots, the
/// animations, the fire-and-forget's milliseconds and the client timer it sets.
pub const FLOURISH_SLOTS: [u32; 2] = [0x10, 0x20];
pub const FLOURISH_ANIMATION: u16 = 0x27ad;
pub const FLOURISH_FIRE_FORGET: u16 = 0x27ae;
pub const FLOURISH_FIRE_FORGET_MS: u32 = 0x5dc;
pub const FLOURISH_TIMER: i32 = 1000;

/// An action parameter as AddAction takes it (type 1 int, 2 float, 3 object).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Param {
    Int(i32),
    Float(f32),
    Object(u32),
}

/// A script event as the handler fills it (CSWCCMessageData's lists).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub kind: u16,
    pub objects: Vec<u32>,
    pub floats: Vec<f32>,
}

/// What the handlers do, in the game's order.
#[derive(Clone, Debug, PartialEq)]
pub enum ActionCall {
    /// CSWSCreature::AddMoveToPointAction(new group, point, area id, OBJECT_INVALID, run, 0.0, 0.0,
    /// 0, 0, 0, 0, 1, 0, (0, 0, 0), 0, 0, 0).
    MoveToPoint { creature: u32, point: [f32; 3], area: u32, run: i32 },
    /// CSWSObject::AddAction(kind, group, params...).
    AddAction { object: u32, kind: u32, group: u16, params: Vec<Param> },
    /// CSWCCreature::ComputeWeaponOverlays(0, 1) on the creature's client creature.
    WeaponOverlays { creature: u32 },
    /// CSWCItem::PowerItem(1, 0, 1, 0) on the client's item in the slot.
    PowerItem { creature: u32, slot: u32 },
    /// CSWSCreature::SetCombatState(1, 2, 0).
    SetCombatState { creature: u32, state: i32, kind: i32, hold: i32 },
    /// The flourish's animation on the client creature: `queued` the animation object's
    /// (0x27ad, 1) and, else InsertFireForgetAnimation(0x27ae, 1500
    /// 1.0, 0, 0).
    FlourishAnimation { creature: u32, queued: bool },
    /// The client creature's = 1000.
    FlourishTimer { creature: u32 },
    /// The effect's duration bits.
    EffectDuration { effect: u32, bits: u16, duration: Option<f32> },
    /// CSWSArea::ApplyEffect(effect, position, orientation) on the area.
    AreaApplyEffect { area: u32, effect: u32, position: [f32; 3], orientation: [f32; 3] },
    /// The effect destroyed (no player creature or no area).
    DestroyEffect { effect: u32 },
}

/// Why a handler's lift leaves the call to the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declined {
    /// the engine reads through a lookup it never checks ( of a missing object, the
    /// caller's creature when there is none).
    Unchecked,
}

pub trait ActionEnv {
    /// The commands' +8: OBJECT_SELF.
    fn caller(&self) -> u32;
    /// The commands' +4 is 1.
    fn self_valid(&self) -> bool;
    /// GetGameObject / : the object and its casts, None when there is none.
    fn object(&mut self, id: u32) -> Option<Obj>;
    /// The object's CSWSObject (exactly as stored).
    fn commandable_word(&mut self, id: u32) -> i32;
    /// CSWSObject::GetArea's id, None for no area.
    fn area_of(&mut self, id: u32) -> Option<u32>;
    fn position(&mut self, id: u32) -> [f32; 3];
    fn orientation(&mut self, id: u32) -> [f32; 3];
    /// A location engine structure: its position and orientation.
    fn location(&mut self, handle: u32) -> Option<([f32; 3], [f32; 3])>;
    fn point_away(&mut self, creature: u32, from: [f32; 3], of: [f32; 3], distance: f32) -> [f32; 3];
    fn client_party_slot(&mut self, creature: u32) -> Option<([f32; 3], f32)>;
    /// CServerExoApp::GetItemByGameObjectID(item)'s dword; None for no item.
    fn item_word_a0(&mut self, item: u32) -> Option<u32>;
    /// The event pushed as an engine structure (type 1): the value, None for a failed push.
    fn push_event(&mut self, event: Event) -> Option<Value>;
    /// CSWSCreature::GetClientCreature is not null.
    fn has_client_creature(&mut self, creature: u32) -> bool;
    /// The client creature's (signed).
    fn client_flourish_timer(&mut self, creature: u32) -> i32;
    /// The creature's dispatch table (dead) is not 0.
    fn dead(&mut self, creature: u32) -> bool;
    /// is not 0.
    fn party_member(&mut self, creature: u32) -> bool;
    /// The dispatch table (0): the current hit points.
    fn current_hit_points(&mut self, creature: u32) -> i16;
    /// The client creature's animation state.
    fn client_animation_state(&mut self, creature: u32) -> u8;
    /// The client creature's equipped item in the slot is found and has a weapon part.
    fn client_weapon(&mut self, creature: u32, slot: u32) -> bool;
    /// on the client app is not 0.
    fn client_queues_animation(&mut self) -> bool;
    /// GetPlayerCreatureId -> GetCreatureByGameObjectID: the player's creature.
    fn player_creature(&mut self) -> Option<u32>;
    fn call(&mut self, call: ActionCall);
}

type R = Result<Result<Done, Declined>, Done>;

fn pop<T>(v: Option<T>) -> Result<T, Done> {
    v.ok_or(Done { code: POP_FAILED, push: None })
}

fn done() -> R {
    Ok(Ok(Done { code: 0, push: None }))
}

/// Run the handler of `routine`: None for a routine this module doesn't hold; Some(Err) where the
/// lift leaves the call to the game.
pub fn run(routine: u16, argc: i32, stack: &mut dyn Stack, env: &mut dyn ActionEnv) -> Option<Result<Done, Declined>> {
    let r = match routine {
        routine::ACTION_MOVE_AWAY_FROM_LOCATION => move_away(argc, stack, env),
        routine::ACTION_FORCE_FOLLOW_OBJECT => force_follow(stack, env),
        routine::EVENT_ACTIVATE_ITEM => activate_item(stack, env),
        routine::CREATURE_FLOURISH_WEAPON => flourish(stack, env),
        routine::APPLY_EFFECT_AT_LOCATION => apply_at_location(stack, env),
        _ => return None,
    };
    Some(match r {
        Ok(r) => r,
        Err(d) => Ok(d),
    })
}

/// Vector::operator-=: `a - b`, each stored.
pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

pub fn dot(a: [f32; 3]) -> f32 {
    (a[0] as f64 * a[0] as f64 + a[1] as f64 * a[1] as f64 + a[2] as f64 * a[2] as f64) as f32
}

/// `fld d2; fcompp; test ah, 1; jne`: within when dotProd(d, d) is at most `distance * distance`
/// (stored as a float); NaN on either side is not.
pub fn within(d: [f32; 3], distance: f32) -> bool {
    let d2 = (distance as f64 * distance as f64) as f32;
    dot(d) <= d2
}

fn move_away(argc: i32, stack: &mut dyn Stack, env: &mut dyn ActionEnv) -> R {
    let handle = pop(stack.engine(2))?;
    let run = if argc >= 2 { pop(stack.int())? } else { 0 };
    let distance = if argc >= 3 { pop(stack.float())? } else { MOVE_AWAY_DEFAULT };
    if !env.self_valid() {
        return done();
    }
    let me = env.caller();
    if !env.object(me).is_some_and(|o| o.creature) || env.commandable_word(me) != 1 {
        return done();
    }
    let Some(location) = env.location(handle) else { return done() };
    let Some(area) = env.area_of(me) else { return done() };
    let position = env.position(me);
    if within(sub(position, location.0), distance) {
        // The distance goes to through fld; fstp (a signalling NaN comes out quiet).
        let quiet = f32::from_bits(super::effect_constructors::x87_float(distance.to_bits()));
        let point = env.point_away(me, position, location.0, quiet);
        env.call(ActionCall::MoveToPoint { creature: me, point, area, run });
        let [x, y, z] = location.0;
        let params = vec![Param::Float(x), Param::Float(y), Param::Float(z), Param::Int(run), Param::Float(distance), Param::Int(MOVE_AWAY_TRIES)];
        env.call(ActionCall::AddAction { object: me, kind: MOVE_AWAY_CHECK, group: GROUP_CURRENT, params });
    }
    done()
}

fn force_follow(stack: &mut dyn Stack, env: &mut dyn ActionEnv) -> R {
    let target = pop(stack.object())?;
    let distance = pop(stack.float())?;
    if target == INVALID {
        return done();
    }
    let me = env.caller();
    let creature = env.object(me).filter(|o| o.creature).map(|_| me);
    // and its AsSWSObject, read unchecked.
    if !env.object(target).is_some_and(|o| o.sws) {
        return Ok(Err(Declined::Unchecked));
    }
    let (at, facing) = (env.position(target), env.orientation(target));
    let ahead: [f32; 3] = std::array::from_fn(|i| distance * facing[i]);
    let mut point: [f32; 3] = std::array::from_fn(|i| ahead[i] + at[i]);
    if let Some(c) = creature
        && let Some((slot, back)) = env.client_party_slot(c)
    {
        point = [slot[0] + 0.0, slot[1] + -back, slot[2] + 0.0];
    }
    // The creature's is read before its null test.
    let Some(c) = creature else { return Ok(Err(Declined::Unchecked)) };
    let mine = env.position(c);
    let follow = vec![Param::Object(target), Param::Int(1), Param::Float(point[0]), Param::Float(point[1]), Param::Int(0), Param::Float(mine[0]), Param::Float(mine[1])];
    env.call(ActionCall::AddAction { object: c, kind: FORCE_FOLLOW, group: GROUP_NEW, params: follow });
    let check = vec![Param::Object(target), Param::Int(1), Param::Float(point[0]), Param::Float(point[1])];
    env.call(ActionCall::AddAction { object: c, kind: FORCE_FOLLOW_CHECK, group: GROUP_NEW, params: check });
    done()
}

fn activate_item(stack: &mut dyn Stack, env: &mut dyn ActionEnv) -> R {
    let item = pop(stack.object())?;
    let handle = pop(stack.engine(2))?;
    let target = pop(stack.object())?;
    let other = env.item_word_a0(item).unwrap_or(INVALID);
    let position = env.location(handle).map_or([0.0; 3], |l| l.0);
    let event = Event { kind: ACTIVATE_ITEM, objects: vec![item, env.caller(), other, target], floats: position.to_vec() };
    match env.push_event(event) {
        Some(v) => Ok(Ok(Done { code: 0, push: Some(v) })),
        None => Ok(Ok(Done { code: PUSH_FAILED, push: None })),
    }
}

fn flourish(stack: &mut dyn Stack, env: &mut dyn ActionEnv) -> R {
    let id = pop(stack.object())?;
    let Some(o) = env.object(id) else { return done() };
    if o.kind != super::kind::CREATURE || !o.creature || !env.has_client_creature(id) {
        return done();
    }
    env.call(ActionCall::WeaponOverlays { creature: id });
    if env.client_flourish_timer(id) > 0 {
        return done();
    }
    if !env.dead(id) {
        let dying = env.party_member(id) && env.current_hit_points(id) <= 0;
        if !dying {
            if matches!(env.client_animation_state(id), 1 | 8) {
                return done();
            }
            for slot in FLOURISH_SLOTS {
                if env.client_weapon(id, slot) {
                    env.call(ActionCall::PowerItem { creature: id, slot });
                }
            }
            env.call(ActionCall::SetCombatState { creature: id, state: 1, kind: 2, hold: 0 });
        }
    }
    let queued = env.client_queues_animation();
    env.call(ActionCall::FlourishAnimation { creature: id, queued });
    env.call(ActionCall::FlourishTimer { creature: id });
    done()
}

fn apply_at_location(stack: &mut dyn Stack, env: &mut dyn ActionEnv) -> R {
    let kind = pop(stack.int())?;
    let effect = pop(stack.engine(0))?;
    let handle = pop(stack.engine(2))?;
    let seconds = pop(stack.float())?;
    let (bits, duration) = match kind {
        0 => (0, None),
        // fld; fstp twice: a signalling NaN comes out quiet.
        1 => (1, Some(f32::from_bits(super::effect_constructors::x87_float(seconds.to_bits())))),
        _ => (2, None),
    };
    env.call(ActionCall::EffectDuration { effect, bits, duration });
    let area = env.player_creature().and_then(|c| env.area_of(c));
    match area {
        Some(area) => {
            let (position, orientation) = env.location(handle).unwrap_or(([0.0; 3], [0.0; 3]));
            env.call(ActionCall::AreaApplyEffect { area, effect, position, orientation });
        }
        None => env.call(ActionCall::DestroyEffect { effect }),
    }
    done()
}

#[cfg(test)]
mod tests;
