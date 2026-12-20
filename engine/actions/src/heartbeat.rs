//! Each is generic over a small trait in the game's terms: the fields through `get`/`set` (the
//! game's widths), every call the function makes a query or a [`Call`] in the game's order. The
//! float steps are the x87's at 53-bit precision (each fadd/fmul/fdiv an f64 operation, each
//! an f32 rounding), compared by bits in the tests.
//!
//! legacy-hook's `heartbeat` module shadows the two regenerations over the game's creature
//! (`heartbeat = shadow`); tsl-sim runs them from AIUpdate (sim/src/ai_update.rs).

use std::ffi::CStr;

use crate::field::{Base, Field};

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The fields these functions read and write.
pub mod field {
    use crate::field::{Base, Field};

    const fn stats_word(offset: u16) -> Field {
        Field { base: Base::Stats, offset, width: 2 }
    }
    const fn stats_byte(offset: u16) -> Field {
        Field { base: Base::Stats, offset, width: 1 }
    }
    const fn creature_word(offset: u16) -> Field {
        Field { base: Base::Creature, offset, width: 2 }
    }

    /// CGameObject +4: the id.
    pub const ID: Field = Field::creature(0x04);
    /// CSWSObject : the AI level.
    pub const AI_LEVEL: Field = Field::creature(0x78);
    pub const UPDATE_TIME_AC: Field = Field::creature(0xac);
    pub const UPDATE_TIME_B0: Field = Field::creature(0xb0);
    /// CSWSObject : the milliseconds since the last AI update.
    pub const ELAPSED: Field = Field::creature(0xd0);
    /// : the base maximum hit points.
    pub const BASE_MAX_HIT_POINTS: Field = Field::creature(0xe4);
    pub const BASE_MAX_HIT_POINTS_WORD: Field = creature_word(0xe4);
    /// : commandable.
    pub const COMMANDABLE: Field = Field::creature(0xec);
    pub const MULTIPLIER_SET: Field = Field::creature_byte(0x250);
    pub const PC_LEVEL_AT_SPAWN: Field = Field::creature_byte(0x251);
    /// : the spawn script has run (SpawnInHeartbeatPerception sets it).
    pub const SPAWNED: Field = Field::creature(0x38c);
    pub const HEARTBEAT_DAY: Field = Field::creature(0x390);
    pub const HEARTBEAT_MS: Field = Field::creature(0x394);
    pub const HEARTBEAT_INTERVAL: Field = Field::creature(0x398);
    /// : the party perception's interval (300 + rand % 400); / the time it
    /// is counted from (nothing writes them).
    pub const PARTY_PERCEPTION_INTERVAL: Field = Field::creature(0x39c);
    pub const PARTY_PERCEPTION_DAY: Field = Field::creature(0x3a0);
    pub const PARTY_PERCEPTION_MS: Field = Field::creature(0x3a4);
    /// : the excited state's countdown (ms).
    pub const EXCITED: Field = Field::creature(0x3c4);
    pub const PERCEPTION_DAY: Field = Field::creature(0x3c8);
    pub const PERCEPTION_MS: Field = Field::creature(0x3cc);
    pub const PERCEPTION_COUNT: Field = Field::creature(0x3d0);
    pub const HEARTBEAT_COUNT: Field = Field::creature(0x3d4);
    pub const IN_COMBAT: Field = Field::creature(0x520);
    pub const COMBAT_KIND: Field = Field::creature_byte(0x11e8);
    /// (a byte): the held state the effects leave (1 and 0x10 paralysed, 2, 0xb).
    pub const HELD: Field = Field::creature_byte(0xff5);
    pub const PERCEIVED: Field = Field::creature(0x1028);
    pub const PERCEIVED_COUNT: Field = Field::creature(0x102c);
    /// : the stats' IsPC as the creature copied it.
    pub const PC: Field = Field::creature(0x10e8);
    /// : the current Force form (0x107, 0x109, 0x10b change the Force regained).
    pub const CURRENT_FORM: Field = Field::creature(0x1110);
    /// : a party member.
    pub const PARTY_MEMBER: Field = Field::creature(0x11ac);
    /// CSWSCreatureStats (a word): the race (5: a droid, which repairs).
    pub const RACE: Field = stats_word(0xe0);
    pub const CON_MODIFIER: Field = stats_byte(0xf2);
    pub const WIS_MODIFIER: Field = stats_byte(0xf6);
    pub const FORCE_POINTS: Field = stats_word(0x130);
    pub const FORCE_BONUS: Field = stats_word(0x132);
    /// (a short): GoodEvil.
    pub const ALIGNMENT: Field = stats_word(0x18a);
    /// (a float's bits): the hit points regained short of a whole one.
    pub const HIT_POINT_FRACTION: Field = Field::stats(0x1bc);
    pub const AREA_PLAYERS: Field = Field::area(0x12c);
    pub const AREA_MUSIC: Field = Field::area(0x22c);
}

/// The race whose hit points come back by Repair rather than Treat Injury.
pub const DROID_RACE: u32 = 5;
/// The skills (Repair, Treat Injury) and feats regeneration reads.
pub const SKILL_REPAIR: u8 = 5;
pub const SKILL_TREAT_INJURY: u8 = 7;
/// HasFeat(0xc4): +0.5 hit point base; HasFeat(0x8f): +0.25 Force base.
pub const FEAT_HIT_POINT_REGENERATION: u16 = 0xc4;
pub const FEAT_FORCE_REGENERATION: u16 = 0x8f;
/// The effect types: 113 doubles the hit point base for each one, 112 adds
/// its integer 0 per cent to the Force base.
pub const EFFECT_REGENERATE_HIT_POINTS: u16 = 113;
pub const EFFECT_REGENERATE_FORCE: u16 = 112;
/// The Force forms: 0x107 and 0x10b take the out-of-combat base in combat
/// times 0.3 or 0.6; 0x109 adds 0.5.
pub const FORM_0X107: u32 = 0x107;
pub const FORM_0X109: u32 = 0x109;
pub const FORM_0X10B: u32 = 0x10b;
/// regeneration.2da's rows (by label) and its one column VALUE (C2DA::GetFLOATEntry(row name
/// column name), : the label is pushed last, the first argument). "SkillRankBons" is the
/// game's spelling: the row is never found and the 2DA's default is read.
pub const COLUMN: &CStr = c"VALUE";
pub const TIME_PER_HP: &CStr = c"TimePerHP";
pub const OUT_OF_COMBAT_HP_BASE: &CStr = c"OutOfCombatHPBase";
pub const IN_COMBAT_HP_BASE: &CStr = c"InCombatHPBase";
pub const CON_MOD_BONUS: &CStr = c"ConModBonus";
pub const SKILL_RANK_BONUS: &CStr = c"SkillRankBons";
pub const FP_REGEN_TIME: &CStr = c"FPRegenTime";
pub const OUT_OF_COMBAT_FP_BASE: &CStr = c"OutOfCombatFPBase";
pub const IN_COMBAT_FP_BASE: &CStr = c"InCombatFPBase";
pub const WIS_MOD_BONUS: &CStr = c"WisModBonus";
const MIN_TIME: f32 = 1.0e-4;
/// The double (0.001 as a float, widened).
const MS_TO_S: f64 = 0.001_000_000_047_497_451_3;

pub fn ftol(x: f64) -> i32 {
    tsl_rules::ftol(x)
}

/// `fcomp qword 1e-4; test ah, 5; jp`: kept when at least 1e-4 or unordered.
fn at_least_min(v: f64) -> bool {
    v >= MIN_TIME as f64 || v.is_nan()
}

/// A side effect one of these functions has, in the game's order.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    SetCurrentHitPoints(i32),
    BattleMusic(u32),
    /// on the creature (SpawnInHeartbeatPerception's, before OnSpawn).
    ScaleAtSpawn,
    RunScript(usize),
    /// RunScript of a named script (the held state's SCRIPTNAME), its id, 1.
    RunNamedScript(Vec<u8>),
    /// CSWSCreature::CleanInvitationLists.
    CleanInvitationLists,
    UpdateVisibleList(u32),
    SetAiLevel(i32),
}

// --- regeneration --------------------------------------------------------------------------

/// What the regenerations ask of the creature and the game.
pub trait Regeneration {
    /// A field (an area field only after `has_area` answered yes).
    fn get(&mut self, f: Field) -> u32;
    fn set(&mut self, f: Field, value: u32);
    /// The virtual GetMaxHitPoints(1).
    fn max_hit_points(&mut self) -> i16;
    /// The virtual GetCurrentHitPoints(1).
    fn current_hit_points(&mut self) -> i16;
    fn party_table_hold(&mut self) -> u32;
    /// C2DA::GetFLOATEntry(row, "VALUE") on regeneration.2da, the row by its
    /// label: the value it stores (the 2DA's default for a cell it doesn't find).
    fn regeneration(&mut self, row: &'static CStr) -> f32;
    fn skill_rank(&mut self, skill: u8) -> i8;
    fn has_feat(&mut self, feat: u16) -> bool;
    fn effect_types(&mut self) -> Vec<u16>;
    fn effect_integer(&mut self, index: usize) -> i32;
    /// CSWSObject::GetArea: the creature is in an area.
    fn has_area(&mut self) -> bool;
    /// CSWSCreature::GetMaxForcePoints, as the short it answers.
    fn max_force_points(&mut self) -> i16;
    /// on its area: the Force rating there.
    fn force_rating_here(&mut self) -> i32;
    fn form_weapon(&mut self) -> u32;
    fn add_force_fraction(&mut self, amount: f32) -> i16;
    fn call(&mut self, call: Call);
}

/// on the stats' fraction `acc`: `acc + amount` stored as a float
/// its floor (floor's double stored as a float) through `_ftol2` cut to a short, and the
/// fraction left (`fild; fsubr dword`). Answers (the new fraction, the whole hit points).
pub fn add_hit_point_fraction(acc: f32, amount: f32) -> (f32, i16) {
    let acc = (acc as f64 + amount as f64) as f32;
    let floor = (acc as f64).floor() as f32;
    let whole = ftol(floor as f64) as i16;
    let left = (acc as f64 - whole as i32 as f64) as f32;
    (left, whole)
}

/// : the hit points a creature regains over the time
/// since its last AI update.
///
/// Nothing when it is at its maximum or the party table's is set. The rate:
/// regeneration.2da's TimePerHP (at least 1e-4), its base OutOfCombatHPBase (out of combat, or
/// combat kind 2) or InCombatHPBase, plus ConModBonus x the CON modifier, plus SkillRankBons
/// (never found) x the rank of Repair (a droid) or Treat Injury, plus 0.5 with feat 0xc4
/// doubled for every effect 113. The amount is elapsed / 1000 x (1 / time, at least 1e-4) x
/// base; 0.0 does nothing, anything else goes into the stats' fraction and the
/// whole points onto the current hit points, no more than the maximum and at least 1.
pub fn regenerate_hit_points<W: Regeneration + ?Sized>(w: &mut W) {
    use field::*;
    let max = w.max_hit_points();
    let current = w.current_hit_points();
    if max as i32 == current as i32 {
        return;
    }
    if w.party_table_hold() != 0 {
        return;
    }
    let time = w.regeneration(TIME_PER_HP);
    let calm = w.get(IN_COMBAT) == 0 || w.get(COMBAT_KIND) == 2;
    let mut base = w.regeneration(if calm { OUT_OF_COMBAT_HP_BASE } else { IN_COMBAT_HP_BASE });
    let con = w.regeneration(CON_MOD_BONUS);
    let skill = w.regeneration(SKILL_RANK_BONUS);
    // `fild; fmul dword; fstp dword` then `fld; fadd dword; fstp dword`.
    let modifier = w.get(CON_MODIFIER) as u8 as i8;
    base = ((modifier as f64 * con as f64) as f32 as f64 + base as f64) as f32;
    let skill_kind = if w.get(RACE) == DROID_RACE { SKILL_REPAIR } else { SKILL_TREAT_INJURY };
    let rank = w.skill_rank(skill_kind);
    base = ((rank as f64 * skill as f64) as f32 as f64 + base as f64) as f32;
    if w.has_feat(FEAT_HIT_POINT_REGENERATION) {
        base = (base as f64 + 0.5) as f32;
    }
    // The flag that would stop a second doubling is cleared at the top of every turn.
    for (i, kind) in w.effect_types().into_iter().enumerate() {
        if kind == EFFECT_REGENERATE_HIT_POINTS {
            w.effect_integer(i);
            base = (base as f64 + base as f64) as f32;
        }
    }
    let time = if at_least_min(time as f64) { time } else { MIN_TIME };
    let inverse = 1.0 / time as f64;
    let rate = (if at_least_min(inverse) { inverse } else { MIN_TIME as f64 }) as f32;
    let elapsed = w.get(ELAPSED);
    let step = ((elapsed as f64 / 1000.0) * rate as f64) as f32;
    let amount = (step as f64 * base as f64) as f32;
    // `fcomp 0.0; test ah, 0x44; jp`: only equal (either zero) stops here.
    if amount == 0.0 {
        return;
    }
    let current = w.current_hit_points() as i32;
    let fraction = f32::from_bits(w.get(HIT_POINT_FRACTION));
    let (left, whole) = add_hit_point_fraction(fraction, amount);
    w.set(HIT_POINT_FRACTION, left.to_bits());
    let total = current.wrapping_add(whole as i32) as f32;
    let max = w.max_hit_points() as i32 as f32;
    // `fild max; fld total; fcompp; test ah, 0x41; jne`: total when below, equal or unordered.
    let value = if total > max { w.max_hit_points() as i32 as f32 } else { total };
    let hp = ftol(value as f64).max(1);
    w.call(Call::SetCurrentHitPoints(hp));
}

pub fn regenerate_force<W: Regeneration + ?Sized>(w: &mut W) {
    use field::*;
    if !w.has_area() {
        return;
    }
    let maximum = w.max_force_points() as i32;
    if maximum <= 0 {
        return;
    }
    let cap = (w.get(FORCE_BONUS) as u16 as i16 as i32).wrapping_add(maximum);
    let rating = w.force_rating_here();
    let time = w.regeneration(FP_REGEN_TIME);
    let calm = w.get(IN_COMBAT) == 0 || w.get(COMBAT_KIND) == 2;
    let form = w.get(CURRENT_FORM);
    let mut base = if calm {
        w.regeneration(OUT_OF_COMBAT_FP_BASE)
    } else if form == FORM_0X107 && w.form_weapon() != 0 {
        let b = w.regeneration(OUT_OF_COMBAT_FP_BASE);
        (b as f64 * 0.300_000_011_920_928_96) as f32
    } else if w.get(CURRENT_FORM) == FORM_0X10B {
        let b = w.regeneration(OUT_OF_COMBAT_FP_BASE);
        (b as f64 * 0.600_000_023_841_857_9) as f32
    } else {
        w.regeneration(IN_COMBAT_FP_BASE)
    };
    let wis = w.regeneration(WIS_MOD_BONUS);
    let alignment = w.get(ALIGNMENT) as u16 as i16;
    let group = tsl_rules::alignment_group(alignment);
    let modifier = w.get(WIS_MODIFIER) as u8 as i8;
    base = ((modifier as f64 * wis as f64) as f32 as f64 + base as f64) as f32;
    if w.has_feat(FEAT_FORCE_REGENERATION) {
        base = (base as f64 + 0.25) as f32;
    }
    for (i, kind) in w.effect_types().into_iter().enumerate() {
        if kind == EFFECT_REGENERATE_FORCE {
            let percent = w.effect_integer(i);
            let share = (percent as f64 / 100.0) as f32;
            base = (base as f64 + share as f64) as f32;
        }
    }
    if w.get(CURRENT_FORM) == FORM_0X109 {
        base = (base as f64 + 0.5) as f32;
    }
    let bonus = (((rating as f64 * base as f64) as f32) as f64 / 100.0) as f32;
    if group == 2 {
        base = (base as f64 + bonus as f64) as f32;
    } else if group == 3 {
        base = (base as f64 - bonus as f64) as f32;
    }
    let time = if at_least_min(time as f64) { time } else { MIN_TIME };
    // `fild cap; fld base; fdiv dword time; fmulp; fstp dword`.
    let per = ((base as f64 / time as f64) * cap as f64) as f32;
    let elapsed = w.get(ELAPSED);
    let amount = ((elapsed as f64 * MS_TO_S) * per as f64) as f32;
    if amount == 0.0 {
        return;
    }
    let points = (w.get(FORCE_POINTS) as u16 as i16 as i32 + w.get(FORCE_BONUS) as u16 as i32) as i16 as i32;
    let whole = w.add_force_fraction(amount) as i32;
    let mut value = points.wrapping_add(whole);
    if value < 0 {
        value = 0;
    }
    let value = if cap < value { cap } else { value };
    w.set(FORCE_POINTS, value as u32 & 0xffff);
}

// --- the timers ----------------------------------------------------------------------------

/// What the timers and the excitement ask.
pub trait Timers {
    fn get(&mut self, f: Field) -> u32;
    fn set(&mut self, f: Field, value: u32);
    /// CServerExoApp::GetClientObjectByObjectId(the creature's id): there is one.
    fn client_object(&mut self) -> bool;
    /// CSWSObject::GetArea: the creature is in an area.
    fn has_area(&mut self) -> bool;
    fn duration(&mut self, row: u8) -> Option<u32>;
    /// (tsl-ai's target search): the target found.
    fn target_within_30(&mut self) -> u32;
    fn call(&mut self, call: Call);
}

pub fn reset_update_times<W: Timers + ?Sized>(w: &mut W, day: u32, ms: u32) {
    use field::*;
    for (d, m) in [(HEARTBEAT_DAY, HEARTBEAT_MS), (PERCEPTION_DAY, PERCEPTION_MS), (UPDATE_TIME_AC, UPDATE_TIME_B0)] {
        w.set(d, day);
        w.set(m, ms);
    }
}

/// The battle music's switch: with a client
/// object, an area and the area's music object, the music's virtual.
fn battle_music<W: Timers + ?Sized>(w: &mut W, on: u32, ask_target: bool) {
    let client = w.client_object();
    if !w.has_area() || !client {
        return;
    }
    if w.get(field::AREA_MUSIC) == 0 {
        return;
    }
    if ask_target && w.target_within_30() == INVALID {
        return;
    }
    w.call(Call::BattleMusic(on));
}

pub fn update_excited_state_timer<W: Timers + ?Sized>(w: &mut W) {
    use field::*;
    let excited = w.get(EXCITED);
    if excited == 0 {
        return;
    }
    let elapsed = w.get(ELAPSED);
    if excited > elapsed {
        w.set(EXCITED, excited - elapsed);
        return;
    }
    w.set(EXCITED, 0);
    battle_music(w, 0, false);
}

pub fn excite<W: Timers + ?Sized>(w: &mut W, row: u8) {
    let Some(duration) = w.duration(row) else { return };
    if duration <= w.get(field::EXCITED) {
        return;
    }
    w.set(field::EXCITED, duration);
    battle_music(w, 1, true);
}

// --- SpawnInHeartbeatPerception --------------------------------------------------------------

/// What SpawnInHeartbeatPerception asks.
pub trait SpawnIn {
    fn get(&mut self, f: Field) -> u32;
    fn set(&mut self, f: Field, value: u32);
    /// CServerExoApp::GetActiveTimer(id), then GetWorldTime.
    fn world_time(&mut self) -> (u32, u32);
    fn subtract_world_times(&mut self, a: (u32, u32), b: (u32, u32), out: &mut (u32, u32));
    /// The virtual GetDead.
    fn dead(&mut self) -> bool;
    fn held_script(&mut self, row: u8) -> Vec<u8>;
    /// _rand.
    fn rand(&mut self) -> i32;
    /// CSWSObject::GetArea.
    fn has_area(&mut self) -> bool;
    fn call(&mut self, call: Call);
    /// The creature is gone after a call (only tsl-sim's objects can be).
    fn gone(&mut self) -> bool {
        false
    }
}

/// The SCRIPTNAME row for a held state: 1 and 0x10 row 3, 2 row 2
/// 0xb row 1, else none.
pub fn held_row(held: u8) -> u8 {
    match held {
        1 | 0x10 => 3,
        2 => 2,
        0xb => 1,
        _ => 0,
    }
}

/// The milliseconds compared are the outs' low words; a refused subtraction leaves the last
/// ones (the first two share their outs, which start at 0).
pub fn spawn_in_heartbeat_perception<W: SpawnIn + ?Sized>(w: &mut W, flag: u32) {
    use field::*;
    let now = w.world_time();
    let mut since = (0u32, 0u32);
    let last = (w.get(HEARTBEAT_DAY), w.get(HEARTBEAT_MS));
    w.subtract_world_times(now, last, &mut since);
    if w.get(SPAWNED) == 0 {
        w.call(Call::ScaleAtSpawn);
        w.call(Call::RunScript(8));
        if w.gone() {
            return;
        }
    }
    let due = (flag == 1 && since.1 >= w.get(HEARTBEAT_INTERVAL)) || w.get(SPAWNED) == 0;
    if due {
        let count = w.get(HEARTBEAT_COUNT).wrapping_add(1);
        w.set(HEARTBEAT_COUNT, count);
        let go = w.get(AI_LEVEL) != 0 || w.get(HEARTBEAT_COUNT) >= w.get(HEARTBEAT_INTERVAL) >> 6 || w.get(SPAWNED) == 0;
        if go {
            w.set(HEARTBEAT_COUNT, 0);
            if (w.get(SPAWNED) == 0 || w.get(HEARTBEAT_MS) != 0) && !w.dead() {
                let held = w.get(HELD) as u8;
                if held == 1 || held == 0x10 {
                    w.set(COMMANDABLE, 0);
                }
                w.call(Call::RunScript(0));
                if w.gone() {
                    return;
                }
                let row = held_row(w.get(HELD) as u8);
                if row != 0 {
                    let script = w.held_script(row);
                    w.call(Call::RunNamedScript(script));
                    if w.gone() {
                        return;
                    }
                    w.set(COMMANDABLE, 0);
                }
                w.call(Call::CleanInvitationLists);
            }
            w.set(HEARTBEAT_DAY, now.0);
            w.set(HEARTBEAT_MS, now.1);
            let r = w.rand();
            w.set(HEARTBEAT_INTERVAL, (r % 0x4b0 + 3000) as u32);
        }
    }
    // : the party perception, from a fresh world time.
    let now = w.world_time();
    let last = (w.get(PARTY_PERCEPTION_DAY), w.get(PARTY_PERCEPTION_MS));
    w.subtract_world_times(now, last, &mut since);
    let party = if w.get(SPAWNED) == 0 {
        true
    } else if w.get(PARTY_MEMBER) != 0 {
        false
    } else if w.get(PC) != 0 {
        flag == 1 && since.1 >= w.get(PARTY_PERCEPTION_INTERVAL)
    } else {
        flag == 1 && since.1 >= 4000
    };
    if party {
        w.call(Call::UpdateVisibleList(1));
        let r = w.rand();
        w.set(PARTY_PERCEPTION_INTERVAL, (r % 400 + 300) as u32);
    }
    // : the full perception.
    let mut since = (0u32, 0u32);
    let last = (w.get(PERCEPTION_DAY), w.get(PERCEPTION_MS));
    w.subtract_world_times(now, last, &mut since);
    let due = w.get(SPAWNED) == 0 || if w.get(PC) != 0 { flag == 1 && since.1 >= 200 } else { flag == 1 && since.1 >= 4000 };
    if due {
        let count = w.get(PERCEPTION_COUNT).wrapping_add(1);
        w.set(PERCEPTION_COUNT, count);
        if w.get(AI_LEVEL) != 0 || w.get(PERCEPTION_COUNT) as i32 >= 0x96 || w.get(SPAWNED) == 0 {
            let r = w.rand();
            w.set(PERCEPTION_COUNT, (r % 0x32) as u32);
            if w.get(PERCEPTION_MS) != 0 || w.get(SPAWNED) == 0 {
                let mode = if w.get(PARTY_MEMBER) != 0 { 0 } else { 2 };
                w.call(Call::UpdateVisibleList(mode));
            }
            w.set(PERCEPTION_DAY, now.0);
            w.set(PERCEPTION_MS, now.1);
            if w.has_area() && w.get(AREA_PLAYERS) == 0 && w.get(AI_LEVEL) != 0 {
                w.call(Call::SetAiLevel(0));
            }
        }
    }
    if w.get(SPAWNED) == 0 {
        w.set(SPAWNED, 1);
    }
}

pub fn restart_heartbeat<W: SpawnIn + ?Sized>(w: &mut W) {
    let now = w.world_time();
    w.set(field::HEARTBEAT_DAY, now.0);
    w.set(field::HEARTBEAT_MS, now.1);
}


/// What asks.
pub trait SpawnScale {
    fn get(&mut self, f: Field) -> u32;
    fn set(&mut self, f: Field, value: u32);
    /// The global number G_PC_LEVEL as the byte leaves (None: the game's byte is a
    /// stack leftover, which no implementation can answer).
    fn pc_level(&mut self) -> Option<u8>;
    fn vp_mult(&mut self, row: u8) -> f32;
    /// The virtual GetMaxHitPoints(1).
    fn max_hit_points(&mut self) -> i16;
    fn call(&mut self, call: Call);
}

pub fn scale_at_spawn<W: SpawnScale + ?Sized>(w: &mut W) -> bool {
    use field::*;
    let row = w.get(MULTIPLIER_SET) as u8;
    if row == 0 || w.get(PARTY_MEMBER) != 0 {
        return true;
    }
    let Some(level) = w.pc_level() else { return false };
    w.set(PC_LEVEL_AT_SPAWN, level as u32);
    let base = w.get(BASE_MAX_HIT_POINTS_WORD) as u16 as i16;
    let vp = w.vp_mult(row);
    let scaled = tsl_rules::tables::vp_scaled_hit_points(base, level as i8, vp);
    w.set(BASE_MAX_HIT_POINTS, scaled as u32);
    let max = w.max_hit_points();
    w.call(Call::SetCurrentHitPoints(max as i32));
    true
}


pub fn party_member_listed(entries: &[(u32, u8)], count: i32, mut party: impl FnMut(u32) -> Option<bool>) -> u32 {
    for &(id, flags) in entries.iter().take(count.max(0) as usize) {
        if flags & 1 != 0 && party(id) == Some(true) {
            return 1;
        }
    }
    0
}

// --- the actions and messages around the heartbeat --------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Errand {
    /// CSWSObject::AddAction(kind, group, then 26 zeros).
    AddAction { kind: u32, group: u32 },
    Fun53fba0(u16, u32),
    /// CServerAIMaster::AddEventDeltaTime(0 days, ms, caller, object, event, data).
    AddEventDeltaTime { ms: u32, caller: u32, object: u32, event: u32, data: u32 },
    /// The creature's virtual SetAnimation with the animation.
    SetAnimation(u32),
    SendFeedbackMessage(u16),
    SetActivity(u32, u32),
    /// A CScriptEvent (0x34 bytes) of kind `script_event` with integer 0 = `integer`, given to
    /// CServerAIMaster::AddEventAbsoluteTime(0, 0, caller, object, event, it).
    ScriptEventAbsolute { script_event: u16, integer: i32, caller: u32, object: u32, event: u32 },
    /// CSWSCreature::StopGuiTimingBar.
    StopGuiTimingBar,
    /// A CSWCCMessageData with object 0 = `object`, integer 9 = 0x5d and integer 0 = `value`
    /// sent with CSWSMessage::SendServerToPlayerCCMessage(player, 0xb, data, 0) and
    /// destroyed.
    FloatyData { player: u32, object: u32, value: u32 },
}

/// What those three ask.
pub trait Errands {
    fn get(&mut self, f: Field) -> u32;
    fn module_id(&mut self) -> u32;
    /// CServerExoApp::GetClientObjectByObjectId(the creature's id): the client object's +4 (its
    /// player), None for no client object.
    fn client_player(&mut self) -> Option<u32>;
    fn call(&mut self, e: Errand);
}

/// The action queues (0x35) and the events it sends: CServerAIMaster's event 11
/// (no data) or 4 (with the data) 2000 ms on.
pub const ACTION_0X35: u32 = 0x35;
pub const EVENT_11: u32 = 11;
pub const EVENT_4: u32 = 4;
/// The script event sends (0x23 with integer 0 = 3) through event 10.
pub const SCRIPT_EVENT_0X23: u16 = 0x23;
pub const EVENT_10: u32 = 10;
pub const FIELD_16: Field = Field { base: Base::Creature, offset: 0x16, width: 2 };

pub fn queue_0x35<W: Errands + ?Sized>(w: &mut W, data: u32) -> u32 {
    if w.get(field::COMMANDABLE) == 0 {
        return 0;
    }
    w.call(Errand::AddAction { kind: ACTION_0X35, group: 0xffff });
    let group = w.get(FIELD_16) as u16;
    w.call(Errand::Fun53fba0(group, 0));
    let id = w.get(field::ID);
    let (event, data) = if data == 0 { (EVENT_11, 0) } else { (EVENT_4, data) };
    w.call(Errand::AddEventDeltaTime { ms: 2000, caller: id, object: id, event, data });
    1
}

pub fn rest_broken_off<W: Errands + ?Sized>(w: &mut W, message: u16) {
    w.call(Errand::SetAnimation(10000));
    w.call(Errand::SendFeedbackMessage(message));
    w.call(Errand::SetActivity(8, 0));
    if w.get(field::PC) == 0 {
        return;
    }
    let module = w.module_id();
    let id = w.get(field::ID);
    w.call(Errand::ScriptEventAbsolute { script_event: SCRIPT_EVENT_0X23, integer: 3, caller: id, object: module, event: EVENT_10 });
    w.call(Errand::StopGuiTimingBar);
}

pub fn display_floaty_data_to_self<W: Errands + ?Sized>(w: &mut W, value: u32) {
    let id = w.get(field::ID);
    let Some(player) = w.client_player() else { return };
    w.call(Errand::FloatyData { player, object: id, value });
}

/// ( on a client party slot, CSWParty + 0x88 i; ClearAction's
/// `ResetPartySlot`): the slot's follow state as it writes it, (offset, dword) in its order.
pub const FOLLOW_SLOT_RESET: [(u16, u32); 20] = [
    (0x04, 0xffff_ffff),
    (0x34, 0),
    (0x44, 0),
    (0x48, 0),
    (0x68, 0),
    (0x0c, 0),
    (0x10, 0),
    (0x14, 0),
    (0x18, 0),
    (0x1c, 0),
    (0x20, 0),
    (0x28, 0),
    (0x2c, 0),
    (0x30, 0),
    (0x4c, 0),
    (0x50, 0x3f80_0000),
    (0x54, 0),
    (0x58, 0x3f80_0000),
    (0x80, INVALID),
    (0x84, 0x1b2c7),
];

/// on a slot: each of [`FOLLOW_SLOT_RESET`]'s writes through `write(offset, dword)`.
pub fn reset_follow_slot(mut write: impl FnMut(u16, u32)) {
    for (offset, value) in FOLLOW_SLOT_RESET {
        write(offset, value);
    }
}

/// A field on `base` (for the implementations' tables of what each lift reads).
pub const fn at(base: Base, offset: u16, width: u8) -> Field {
    Field { base, offset, width }
}

#[cfg(test)]
#[path = "heartbeat_tests.rs"]
mod tests;
