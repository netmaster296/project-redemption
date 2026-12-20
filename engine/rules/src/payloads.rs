//! The ticks UpdateEffectList hands to CSWSCreature - poison (type 35: ApplyPoisonDamage
//! ) and disease - and CSWSArea::ApplyEffect
//! over traits.

use crate::effect_ticks::{ObjectTicks, TYPE_DISEASE, TickWorld};
use crate::game_effect::{DURATION_BITS, DURATION_INSTANT, DURATION_TEMPORARY, KIND_BITS, TYPE_LINK, TYPE_VISUAL};
use crate::{Answer, AreaEffects, EffectPayloads, Need, dice, ftol};

pub const TYPE_SUMMON: u16 = 6;
pub const TYPE_AREA_OF_EFFECT: u16 = 0x1f;
pub const TYPE_ABILITY_DECREASE: u16 = 0x25;
pub const TYPE_DAMAGE: u16 = 0x26;
pub const TYPE_DAMAGE_FORCE_POINTS: u16 = 0x5f;
/// CServerAIMaster::AddEventDeltaTime's kinds: apply the effect it carries; remove it.
pub const EVENT_APPLY_EFFECT: u32 = 5;
pub const EVENT_REMOVE_EFFECT: u32 = 0xe;
/// The visual a disease tick applies.
pub const DISEASE_VISUAL: i32 = 0x54;
pub const DAMAGE_FLAG_HP: i32 = 0x2000;
pub const DAMAGE_SLOT_HP: usize = 14;
pub const DAMAGE_INTEGERS: i32 = 0x16;
/// poison.2da's damage columns, in the order ApplyPoisonDamage reads them (hit points, Force
/// points, then STR, DEX, CON, INT, WIS, CHA).
pub const POISON_COLUMNS: [&[u8]; 8] = [b"DAM_HP", b"DAM_FP", b"DAM_STR", b"DAM_DEX", b"DAM_CON", b"DAM_INT", b"DAM_WIS", b"DAM_CHR"];
/// The saving throw a disease asks (fortitude, of the disease kind).
pub const SAVE_FORTITUDE: u8 = 1;
pub const SAVE_KIND_DISEASE: u8 = 5;

/// An effect a tick makes, as the game sets it up: a copy of the ticking effect (operator new,
/// CGameEffect(const CGameEffect *): its id, subtype, timing, creator and spell, as many
/// integers zeroed, no type) or a new one made with an id (CGameEffect(1)), then the fields in
/// this order: SetCreator, the duration, the kind and duration bits of the subtype, the spell,
/// the type, SetNumIntegers, the integers, the "made with an id" flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub copied: bool,
    pub kind: u16,
    pub creator: Option<u32>,
    /// The duration's bits.
    pub duration: Option<u32>,
    pub kind_type: Option<u16>,
    pub duration_type: Option<u16>,
    pub spell: Option<i32>,
    pub num_integers: Option<i32>,
    pub ints: Vec<(usize, i32)>,
    pub with_id: Option<u32>,
}

impl Made {
    /// A copy of the ticking effect of this type, nothing else set yet.
    pub fn copy_of(kind: u16) -> Made {
        Made { copied: true, kind, creator: None, duration: None, kind_type: None, duration_type: None, spell: None, num_integers: None, ints: Vec::new(), with_id: None }
    }
}

/// What the poison and disease ticks need of one object besides its list.
pub trait PayloadWorld: TickWorld {
    /// The object's id.
    fn object_id(&self) -> u32;
    fn creator(&self, e: Self::Effect) -> u32;
    fn spell(&self, e: Self::Effect) -> i32;
    /// an f32's bits.
    fn duration(&self, e: Self::Effect) -> u32;
    /// GetFloat(i) / SetFloat(i) (an f32's bits).
    fn float(&self, e: Self::Effect, i: usize) -> u32;
    fn set_float(&mut self, e: Self::Effect, i: usize, bits: u32);
    fn table_loaded(&self, poison: bool) -> Answer<bool>;
    /// C2DA::GetINTEntry(row, column) on it: what it writes to the caller's local (None: the
    /// local is left as it was) and whether the cell was found.
    fn table_int(&self, poison: bool, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)>;
    /// GetCExoStringEntry(row, column): the text when found.
    fn table_string(&self, poison: bool, row: i32, column: &[u8]) -> Answer<Option<Vec<u8>>>;
    /// The in-game GUI's (a conversation is active): the poison doesn't tick meanwhile.
    fn gui_busy(&self) -> Answer<bool>;
    /// CServerAIMaster::AddEventDeltaTime(0, 0, creator, this object, kind, effect): with
    /// `made`, a new effect made from `from` (kind 5: to be applied); without, `from` itself
    /// (kind 0xe: to be removed).
    fn queue_event(&mut self, creator: u32, kind: u32, from: Self::Effect, made: Option<&Made>) -> Answer<()>;
    /// A new effect made from `from`, applied to this object: ApplyEffect(it, loading, 0).
    fn apply_made(&mut self, from: Self::Effect, made: &Made, loading: u32) -> Answer<()>;
    /// This object's RemoveEffectByType(spell, type, integer 0).
    fn remove_by_type(&mut self, spell: i32, kind: u32, first: i32) -> Answer<()>;
    /// CSWSCreature::SavingThrowRoll(save, DC, kind, versus, 1, 0, 0) on this creature: made.
    fn saving_throw(&mut self, save: u8, dc: u16, kind: u8, versus: u32) -> Answer<bool>;
    /// CSWRules::RollDice(count, sides).
    fn roll_dice(&mut self, count: u8, sides: u8) -> Answer<u16>;
    /// : the script run on this object.
    fn run_script(&mut self, name: &[u8]) -> Answer<()>;
    /// CSWSCreature::DisplayFloatyDataToSelf(data).
    fn floaty(&mut self, data: u32) -> Answer<()>;
    /// When the disease ticks next: AddWorldTimes(now, (0, the module's minutes per hour x
    /// 0x15f900 ms)) - a whole day, which AddWorldTimes refuses (a time of a day or more), so
    /// the game stores the two locals the call was to fill, never set. The DLL can't know them
    /// (Left); tsl-world ticks a day on.
    fn disease_next_tick(&self, now: (u32, u32)) -> Answer<(u32, u32)>;
}

/// UpdateEffectList's poison branch on `e` at `now`: integers 1-2 are when
/// the poison started, 5 its duration (seconds), 3-4 the last tick, 6 the period (seconds), 7
/// the "loading" ApplyPoisonDamage passes on, 0 the poison.2da row; float 0 the ticks so far.
/// Past the duration: a remove-effect event (0xe) from the object itself. Else past the period
/// since the last tick: while no conversation is active, ApplyPoisonDamage and float 0 one
/// more; else the duration grows by a period; then the tick time is now. A start or a last tick
/// later than now (SubtractWorldTimes refuses: the game compares a local it never set) is
/// Left. The walk doesn't start over after a poison tick.
pub fn poison_tick<T: PayloadWorld + ?Sized>(t: &mut T, e: T::Effect, now: (u32, u32)) -> Answer<()> {
    let timer = t.timer()?;
    let start = (t.int(e, 1)? as u32, t.int(e, 2)? as u32);
    let duration = t.int(e, 5)?;
    let since_start = timer.subtract_world_times(now, start).need()?;
    if (duration.wrapping_mul(1000) as u32) < since_start.1 {
        let me = t.object_id();
        return t.queue_event(me, EVENT_REMOVE_EFFECT, e, None);
    }
    let last = (t.int(e, 3)? as u32, t.int(e, 4)? as u32);
    let period = t.int(e, 6)?;
    let since_last = timer.subtract_world_times(now, last).need()?;
    if (period.wrapping_mul(1000) as u32) < since_last.1 {
        if !t.gui_busy()? {
            let ticks = t.float(e, 0);
            let loading = t.int(e, 7)? as u32;
            let row = t.int(e, 0)?;
            apply_poison_damage(t, e, row, loading, ticks)?;
            // GetFloat(0) + 1.0 on the x87, stored as a float (exact in a double for any count
            // of ticks).
            let after = (f32::from_bits(t.float(e, 0)) as f64 + 1.0) as f32;
            t.set_float(e, 0, after.to_bits());
        } else {
            t.set_int(e, 5, duration.wrapping_add(period));
        }
        t.set_int(e, 3, now.0 as i32);
        t.set_int(e, 4, now.1 as i32);
    }
    Ok(())
}

/// - DAM_HP above 0: a copy of the effect as a damage effect (type 38, instant, 22 integers:
/// the first 15 -1, the hit point flag's slot (14) and integer 14 the amount (one integer, set twice), 16 = 1000, 17 =
/// 0x2000, 18 = 0, 21 = 1), queued as an apply-effect event from the poison's creator
/// - DAM_FP above 0: a copy as a Force point damage (95: integer 0 the amount, instant)
/// applied (ApplyEffect(it, loading, 0))
/// - each ability (STR 0.. CHA 5) whose damage is above 0 while the ability duration is: a
/// copy as an ability decrease (37: integers 0 the ability, 1 the damage x the ticks
/// temporary for the ability duration; not "made with an id"), after RemoveEffectByType(the
/// poison's spell, 37, the ability), applied the same.
///
/// Answers 1.
pub fn apply_poison_damage<T: PayloadWorld + ?Sized>(t: &mut T, e: T::Effect, row: i32, loading: u32, ticks: u32) -> Answer<u32> {
    let ticks = ftol(f32::from_bits(ticks) as f64);
    let spell = t.spell(e);
    if !t.table_loaded(true)? {
        return Ok(0);
    }
    let mut amounts = [None; 8];
    for (slot, column) in amounts.iter_mut().zip(POISON_COLUMNS) {
        *slot = t.table_int(true, row, column)?.0;
    }
    let amount = |i: usize| amounts[i].need();
    let (hp, fp) = (amount(0)?, amount(1)?);
    let abilities = [amount(2)?, amount(3)?, amount(4)?, amount(5)?, amount(6)?, amount(7)?];
    let mut ability_duration = 0i32;
    if abilities.iter().any(|&a| a > 0) {
        let duration = t.table_int(true, row, b"DURATION")?.0.unwrap_or(0);
        let period = t.table_int(true, row, b"PERIOD")?.0.unwrap_or(0);
        ability_duration = duration.wrapping_sub(ticks.wrapping_sub(1).wrapping_mul(period));
    }
    if hp > 0 {
        let mut ints: Vec<(usize, i32)> = (0..15).map(|i| (i, -1)).collect();
        ints.extend([(DAMAGE_SLOT_HP, hp), (14, hp), (16, 1000), (17, DAMAGE_FLAG_HP), (18, 0), (21, 1)]);
        let made = Made { duration_type: Some(DURATION_INSTANT), num_integers: Some(DAMAGE_INTEGERS), ints, ..Made::copy_of(TYPE_DAMAGE) };
        let creator = t.creator(e);
        t.queue_event(creator, EVENT_APPLY_EFFECT, e, Some(&made))?;
    }
    if fp > 0 {
        let made = Made { duration_type: Some(DURATION_INSTANT), ints: vec![(0, fp)], ..Made::copy_of(TYPE_DAMAGE_FORCE_POINTS) };
        t.apply_made(e, &made, loading)?;
    }
    for (ability, &damage) in abilities.iter().enumerate() {
        if damage > 0 && ability_duration > 0 {
            let made = Made {
                duration_type: Some(DURATION_TEMPORARY),
                duration: Some((ability_duration as f32).to_bits()),
                ints: vec![(0, ability as i32), (1, damage.wrapping_mul(ticks))],
                with_id: Some(0),
                ..Made::copy_of(TYPE_ABILITY_DECREASE)
            };
            t.remove_by_type(spell, TYPE_ABILITY_DECREASE as u32, ability as i32)?;
            t.apply_made(e, &made, loading)?;
        }
    }
    Ok(1)
}

pub fn disease_tick<T: PayloadWorld + ?Sized>(t: &mut T, e: T::Effect, now: (u32, u32)) -> Answer<u32> {
    if t.kind(e) != TYPE_DISEASE {
        return Ok(0);
    }
    if !t.table_loaded(false)? {
        return Err(crate::Left);
    }
    let row = t.int(e, 0)?;
    let dc = t.table_int(false, row, b"Subs_Save")?.0.need()? as u16;
    let creator = t.creator(e);
    let me = t.object_id();
    let answer = if !t.saving_throw(SAVE_FORTITUDE, dc, SAVE_KIND_DISEASE, creator)? {
        for i in 1..4 {
            let (dice, found) = t.table_int(false, row, format!("Dice_{i}").as_bytes())?;
            if !found {
                continue;
            }
            let (num, found) = t.table_int(false, row, format!("Dam_{i}").as_bytes())?;
            if !found {
                continue;
            }
            let (ability, found) = t.table_int(false, row, format!("Type_{i}").as_bytes())?;
            if !found {
                continue;
            }
            let roll = t.roll_dice(num.need()? as u8, dice.need()? as u8)?;
            let made = Made {
                copied: false,
                creator: Some(creator),
                duration: Some(t.duration(e)),
                kind_type: Some(t.subtype(e) & KIND_BITS),
                duration_type: Some(t.subtype(e) & DURATION_BITS),
                spell: Some(t.spell(e)),
                ints: vec![(0, ability.need()?), (1, roll as i32)],
                ..Made::copy_of(TYPE_ABILITY_DECREASE)
            };
            t.queue_event(me, EVENT_APPLY_EFFECT, e, Some(&made))?;
        }
        let visual = Made { ints: vec![(0, DISEASE_VISUAL)], ..Made::copy_of(TYPE_VISUAL) };
        t.apply_made(e, &visual, 0)?;
        let incubating = t.int(e, 2)? == 0;
        let script: &[u8] = if incubating { b"End_Incu_Script" } else { b"24_Hour_Script" };
        if let Some(name) = t.table_string(false, row, script)? {
            t.run_script(&name)?;
        }
        if incubating {
            t.set_int(e, 2, 1);
        }
        t.floaty(0)?;
        1
    } else {
        if t.int(e, 1)? == 1 {
            t.floaty(0)?;
            t.queue_event(me, EVENT_REMOVE_EFFECT, e, None)?;
        } else {
            t.floaty(0)?;
            t.set_int(e, 1, 1);
        }
        if t.int(e, 2)? == 0 {
            t.set_int(e, 2, 1);
        }
        0
    };
    let next = t.disease_next_tick(now)?;
    t.set_int(e, 3, next.0 as i32);
    t.set_int(e, 4, next.1 as i32);
    Ok(answer)
}

/// The effect a `Made` describes, built on the full traits from `from`.
pub fn build<W: EffectPayloads + ?Sized>(w: &mut W, from: W::Effect, m: &Made) -> Answer<W::Effect> {
    let n = if m.copied { w.copy_effect(from)? } else { w.new_effect_with_id()? };
    if let Some(c) = m.creator {
        w.set_effect_creator(n, c)?;
    }
    if let Some(d) = m.duration {
        w.set_effect_duration(n, d);
    }
    let mut subtype = w.effect_subtype(n);
    if let Some(k) = m.kind_type {
        subtype = subtype & !KIND_BITS | k;
    }
    if let Some(d) = m.duration_type {
        subtype = subtype & !DURATION_BITS | d;
    }
    w.set_effect_subtype(n, subtype);
    if let Some(s) = m.spell {
        w.set_effect_spell(n, s);
    }
    w.set_effect_type(n, m.kind);
    if let Some(count) = m.num_integers {
        w.set_effect_num_integers(n, count)?;
    }
    for &(i, v) in &m.ints {
        // SetInteger doesn't check the index: an integer the effect hasn't is left.
        w.effect_integer(n, i)?;
        w.set_effect_integer(n, i, v);
    }
    if let Some(v) = m.with_id {
        w.set_effect_with_id(n, v);
    }
    Ok(n)
}

impl<W: EffectPayloads + ?Sized> PayloadWorld for ObjectTicks<'_, W> {
    fn object_id(&self) -> u32 {
        self.w.object_id(self.o)
    }
    fn creator(&self, e: W::Effect) -> u32 {
        self.w.effect_creator(e)
    }
    fn spell(&self, e: W::Effect) -> i32 {
        self.w.effect_spell(e)
    }
    fn duration(&self, e: W::Effect) -> u32 {
        self.w.effect_duration(e)
    }
    fn float(&self, e: W::Effect, i: usize) -> u32 {
        self.w.effect_float(e, i)
    }
    fn set_float(&mut self, e: W::Effect, i: usize, bits: u32) {
        self.w.set_effect_float(e, i, bits);
    }
    fn table_loaded(&self, poison: bool) -> Answer<bool> {
        self.w.table_loaded(poison)
    }
    fn table_int(&self, poison: bool, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)> {
        self.w.table_int(poison, row, column)
    }
    fn table_string(&self, poison: bool, row: i32, column: &[u8]) -> Answer<Option<Vec<u8>>> {
        self.w.table_string(poison, row, column)
    }
    fn gui_busy(&self) -> Answer<bool> {
        self.w.gui_busy()
    }
    fn queue_event(&mut self, creator: u32, kind: u32, from: W::Effect, made: Option<&Made>) -> Answer<()> {
        let target = self.w.object_id(self.o);
        let e = match made {
            Some(m) => build(self.w, from, m)?,
            None => from,
        };
        self.w.queue_effect_event(creator, target, kind, e)
    }
    fn apply_made(&mut self, from: W::Effect, made: &Made, loading: u32) -> Answer<()> {
        let e = build(self.w, from, made)?;
        self.w.apply_effect_nested(self.o, e, loading, 0)
    }
    fn remove_by_type(&mut self, spell: i32, kind: u32, first: i32) -> Answer<()> {
        self.w.remove_effect_by_type_nested(self.o, spell, kind, first)
    }
    fn saving_throw(&mut self, save: u8, dc: u16, kind: u8, versus: u32) -> Answer<bool> {
        let c = self.w.object_creature(self.o)?.need()?;
        self.w.saving_throw(c, save, dc, kind, versus)
    }
    fn roll_dice(&mut self, count: u8, sides: u8) -> Answer<u16> {
        dice::roll_dice(self.w, count, sides)
    }
    fn run_script(&mut self, name: &[u8]) -> Answer<()> {
        self.w.run_script(name, self.o)
    }
    fn floaty(&mut self, data: u32) -> Answer<()> {
        let c = self.w.object_creature(self.o)?.need()?;
        self.w.floaty_to_self(c, data)
    }
    fn disease_next_tick(&self, now: (u32, u32)) -> Answer<(u32, u32)> {
        self.w.disease_next_tick(self.o, now)
    }
}

/// The poison tick on an object over the full traits (`EffectTicks::tick_poison`).
pub fn tick_poison<W: EffectPayloads + ?Sized>(w: &mut W, o: W::Object, e: W::Effect, now: (u32, u32)) -> Answer<()> {
    poison_tick(&mut ObjectTicks { w, o }, e, now)
}

/// The disease tick on an object over the full traits (`EffectTicks::tick_disease`).
pub fn tick_disease<W: EffectPayloads + ?Sized>(w: &mut W, o: W::Object, e: W::Effect, now: (u32, u32)) -> Answer<()> {
    disease_tick(&mut ObjectTicks { w, o }, e, now).map(|_| ())
}

pub fn area_apply_effect<W: AreaEffects + ?Sized>(w: &mut W, a: W::Area, e: W::Effect, position: [u32; 3], orientation: u32) -> Answer<()> {
    match w.effect_type(e) {
        TYPE_AREA_OF_EFFECT => w.create_area_of_effect(a, e, position, orientation)?,
        TYPE_SUMMON => {
            if let Some(c) = w.creature_by_id(w.effect_creator(e))? {
                let id = w.area_id(a);
                w.set_effect_object(e, 0, id);
                for (i, &p) in position.iter().enumerate() {
                    w.set_effect_float(e, i, p);
                }
                let o = w.object_of(c);
                return w.apply_effect_nested(o, e, 0, 0);
            }
        }
        TYPE_VISUAL => {
            let visual = w.effect_integer(e, 0)?;
            w.play_visual_effect(a, visual, position)?;
        }
        TYPE_LINK => {
            w.update_linked(e)?;
            for i in 0..2 {
                if let Some(link) = w.take_link(e, i) {
                    w.area_apply_effect_nested(a, link, position, orientation)?;
                }
            }
            w.clear_links(e);
        }
        _ => {}
    }
    w.destroy_effect(e)
}

#[cfg(test)]
mod tests {
    /// arithmetic for the hit point flag (as nwscript's damage_slot does it):
    /// log10 as a float, x 3.321928 + 0.5 in double, as a float, rounded to even.
    #[test]
    fn the_hit_point_slot_is_fun_00581fc0s() {
        let l = (super::DAMAGE_FLAG_HP as f64).log10() as f32;
        let slot = ((l as f64 * 3.321_928_024_291_992 + 0.5) as f32).round_ties_even() as usize;
        assert_eq!(slot, super::DAMAGE_SLOT_HP);
    }

    use super::*;
    use crate::world_timer::WorldTimer;
    use crate::{Answer, Left};

    const TIMER: WorldTimer = WorldTimer { ms_per_day: 2_880_000, seconds_per_day: 2880 };

    #[derive(Clone, Debug)]
    struct Entry {
        kind: u16,
        subtype: u16,
        id: u64,
        ints: Vec<i32>,
        floats: [u32; 4],
        creator: u32,
        spell: i32,
        duration: u32,
    }

    /// One creature's list, poison.2da row 1 and disease.2da row 2 as cells, the calls made.
    struct Model {
        entries: Vec<Entry>,
        poison: Vec<(&'static [u8], i32)>,
        disease: Vec<(&'static [u8], i32)>,
        disease_strings: Vec<(&'static [u8], &'static [u8])>,
        busy: bool,
        saved: bool,
        rolls: Vec<u16>,
        calls: Vec<String>,
    }

    impl TickWorld for Model {
        type Effect = u64;
        fn timer(&self) -> Answer<WorldTimer> {
            Ok(TIMER)
        }
        fn list(&self) -> Answer<Vec<u64>> {
            Ok(self.entries.iter().map(|e| e.id).collect())
        }
        fn kind(&self, e: u64) -> u16 {
            self.entry(e).kind
        }
        fn subtype(&self, e: u64) -> u16 {
            self.entry(e).subtype
        }
        fn id(&self, e: u64) -> u64 {
            e
        }
        fn int(&self, e: u64, i: usize) -> Answer<i32> {
            self.entry(e).ints.get(i).copied().ok_or(Left)
        }
        fn set_int(&mut self, e: u64, i: usize, value: i32) {
            self.entries.iter_mut().find(|x| x.id == e).unwrap().ints[i] = value;
        }
        fn expiry(&self, _e: u64) -> [u32; 2] {
            [0; 2]
        }
        fn is_creature(&self) -> bool {
            true
        }
        fn dead(&self) -> Answer<bool> {
            Ok(false)
        }
        fn party_down(&self) -> Answer<bool> {
            Ok(false)
        }
        fn hurt(&self) -> Answer<bool> {
            Ok(false)
        }
        fn force_hurt(&self) -> Answer<bool> {
            Ok(false)
        }
        fn object_hurt_alive(&self) -> Answer<bool> {
            Err(Left)
        }
        fn heal(&mut self, _regen: u64) -> Answer<()> {
            Err(Left)
        }
        fn poison(&mut self, e: u64, now: (u32, u32)) -> Answer<()> {
            poison_tick(self, e, now)
        }
        fn disease(&mut self, e: u64, now: (u32, u32)) -> Answer<()> {
            disease_tick(self, e, now).map(|_| ())
        }
        fn remove_by_id(&mut self, id: u64) -> Answer<()> {
            self.calls.push(format!("remove {id}"));
            self.entries.retain(|x| x.id != id);
            Ok(())
        }
    }

    impl Model {
        fn entry(&self, e: u64) -> &Entry {
            self.entries.iter().find(|x| x.id == e).unwrap()
        }
    }

    impl PayloadWorld for Model {
        fn object_id(&self) -> u32 {
            0x20
        }
        fn creator(&self, e: u64) -> u32 {
            self.entry(e).creator
        }
        fn spell(&self, e: u64) -> i32 {
            self.entry(e).spell
        }
        fn duration(&self, e: u64) -> u32 {
            self.entry(e).duration
        }
        fn float(&self, e: u64, i: usize) -> u32 {
            self.entry(e).floats[i]
        }
        fn set_float(&mut self, e: u64, i: usize, bits: u32) {
            self.entries.iter_mut().find(|x| x.id == e).unwrap().floats[i] = bits;
        }
        fn table_loaded(&self, poison: bool) -> Answer<bool> {
            Ok(if poison { !self.poison.is_empty() } else { !self.disease.is_empty() })
        }
        /// Row 1 of poison.2da and row 2 of disease.2da have the cells; any other row has
        /// none (the default 0 written); a column missing altogether writes 0 too.
        fn table_int(&self, poison: bool, row: i32, column: &[u8]) -> Answer<(Option<i32>, bool)> {
            let (cells, the_row) = if poison { (&self.poison, 1) } else { (&self.disease, 2) };
            if row != the_row {
                return Ok((Some(0), false));
            }
            Ok(match cells.iter().find(|c| c.0 == column) {
                Some(&(_, v)) => (Some(v), true),
                None => (Some(0), false),
            })
        }
        fn table_string(&self, poison: bool, row: i32, column: &[u8]) -> Answer<Option<Vec<u8>>> {
            if poison || row != 2 {
                return Ok(None);
            }
            Ok(self.disease_strings.iter().find(|c| c.0 == column).map(|c| c.1.to_vec()))
        }
        fn gui_busy(&self) -> Answer<bool> {
            Ok(self.busy)
        }
        fn queue_event(&mut self, creator: u32, kind: u32, from: u64, made: Option<&Made>) -> Answer<()> {
            self.calls.push(format!("event {kind} from {creator:#x} of {from}: {made:?}"));
            Ok(())
        }
        fn apply_made(&mut self, from: u64, made: &Made, loading: u32) -> Answer<()> {
            self.calls.push(format!("apply of {from} loading {loading}: {made:?}"));
            Ok(())
        }
        fn remove_by_type(&mut self, spell: i32, kind: u32, first: i32) -> Answer<()> {
            self.calls.push(format!("remove by type {spell} {kind} {first}"));
            Ok(())
        }
        fn saving_throw(&mut self, save: u8, dc: u16, kind: u8, versus: u32) -> Answer<bool> {
            self.calls.push(format!("save {save} dc {dc} kind {kind} versus {versus:#x}"));
            Ok(self.saved)
        }
        fn roll_dice(&mut self, count: u8, sides: u8) -> Answer<u16> {
            self.calls.push(format!("roll {count}d{sides}"));
            Ok(self.rolls.remove(0))
        }
        fn run_script(&mut self, name: &[u8]) -> Answer<()> {
            self.calls.push(format!("script {}", String::from_utf8_lossy(name)));
            Ok(())
        }
        fn floaty(&mut self, data: u32) -> Answer<()> {
            self.calls.push(format!("floaty {data}"));
            Ok(())
        }
        fn disease_next_tick(&self, now: (u32, u32)) -> Answer<(u32, u32)> {
            Ok((now.0 + 1, now.1))
        }
    }

    fn poison(ints: &[i32], ticks: f32) -> Entry {
        Entry { kind: 35, subtype: 2, id: 7, ints: ints.to_vec(), floats: [ticks.to_bits(), 0, 0, 0], creator: 0x11, spell: 164, duration: 0 }
    }

    fn model(entries: Vec<Entry>) -> Model {
        Model {
            entries,
            poison: vec![(b"DAM_HP", 3), (b"DAM_FP", 0), (b"DAM_STR", 2), (b"DAM_DEX", 0), (b"DAM_CON", 1), (b"DAM_INT", 0), (b"DAM_WIS", 0), (b"DAM_CHR", 0), (b"DURATION", 30), (b"PERIOD", 6)],
            disease: vec![(b"Subs_Save", 15), (b"Dice_1", 4), (b"Dam_1", 1), (b"Type_1", 2), (b"Dice_2", 6), (b"Dam_2", 2), (b"Type_2", 0), (b"Dice_3", 8)],
            disease_strings: vec![(b"End_Incu_Script", b"k_inc_end"), (b"24_Hour_Script", b"k_daily")],
            busy: false,
            saved: false,
            rolls: vec![3, 9],
            calls: Vec::new(),
        }
    }

    #[test]
    fn poison_damages_each_period_and_goes_when_its_duration_is_over() {
        // Row 1, started at (5, 1000) for 30 s, last ticked at (5, 1000), a 6 s period, loading
        // flag 0; 7 s later, after 2 ticks.
        let now = (5, 8000);
        let mut m = model(vec![poison(&[1, 5, 1000, 5, 1000, 30, 6, 0], 2.0)]);
        crate::effect_ticks::tick_list(&mut m, now).unwrap();
        let hp = Made {
            duration_type: Some(0),
            num_integers: Some(22),
            ints: (0..15).map(|i| (i, -1)).chain([(14, 3), (14, 3), (16, 1000), (17, 0x2000), (18, 0), (21, 1)]).collect(),
            ..Made::copy_of(38)
        };
        // Ability damage lasts 30 - (2 - 1) * 6 = 24 s and is 2 x 2 (STR), 1 x 2 (CON).
        let decrease = |ability: i32, amount: i32| Made {
            duration_type: Some(1),
            duration: Some(24.0f32.to_bits()),
            ints: vec![(0, ability), (1, amount)],
            with_id: Some(0),
            ..Made::copy_of(37)
        };
        assert_eq!(
            m.calls,
            [
                format!("event 5 from 0x11 of 7: Some({hp:?})"),
                "remove by type 164 37 0".to_string(),
                format!("apply of 7 loading 0: {:?}", decrease(0, 4)),
                "remove by type 164 37 2".to_string(),
                format!("apply of 7 loading 0: {:?}", decrease(2, 2)),
            ]
        );
        // The tick time is now, the ticks 3.
        assert_eq!(&m.entries[0].ints[3..5], [5, 8000]);
        assert_eq!(m.entries[0].floats[0], 3.0f32.to_bits());
        // 5 s later: nothing (the period hasn't passed).
        m.calls.clear();
        crate::effect_ticks::tick_list(&mut m, (5, 13_000)).unwrap();
        assert!(m.calls.is_empty());
        // In a conversation: the duration grows by a period and the tick time moves on.
        m.busy = true;
        crate::effect_ticks::tick_list(&mut m, (5, 15_000)).unwrap();
        assert!(m.calls.is_empty());
        assert_eq!(&m.entries[0].ints[3..6], [5, 15_000, 36]);
        // Past the duration (36 s from the start at (5, 1000)): a remove-effect event.
        m.busy = false;
        crate::effect_ticks::tick_list(&mut m, (5, 37_001)).unwrap();
        assert_eq!(m.calls, ["event 14 from 0x20 of 7: None"]);
        // A row without cells: nothing but the tick time and count.
        let mut m = model(vec![poison(&[9, 5, 1000, 5, 1000, 30, 6, 1], 0.0)]);
        crate::effect_ticks::tick_list(&mut m, now).unwrap();
        assert!(m.calls.is_empty());
        assert_eq!(m.entries[0].floats[0], 1.0f32.to_bits());
        // Started in the future: left.
        let mut m = model(vec![poison(&[1, 6, 0, 5, 1000, 30, 6, 0], 0.0)]);
        assert_eq!(crate::effect_ticks::tick_list(&mut m, now), Err(Left));
        // Force point damage alone, with the loading flag passed on.
        let mut m = model(vec![poison(&[1, 5, 1000, 5, 1000, 30, 6, 1], 1.0)]);
        m.poison = vec![(b"DAM_HP", 0), (b"DAM_FP", 5), (b"DAM_STR", 0), (b"DAM_DEX", 0), (b"DAM_CON", 0), (b"DAM_INT", 0), (b"DAM_WIS", 0), (b"DAM_CHR", 0)];
        crate::effect_ticks::tick_list(&mut m, now).unwrap();
        let fp = Made { duration_type: Some(0), ints: vec![(0, 5)], ..Made::copy_of(95) };
        assert_eq!(m.calls, [format!("apply of 7 loading 1: {fp:?}")]);
    }

    #[test]
    fn disease_rolls_its_damage_on_a_failed_save_and_counts_down_on_a_made_one() {
        let now = (5, 8000);
        let disease = |ints: &[i32]| Entry { kind: 5, subtype: 0x0a, id: 3, ints: ints.to_vec(), floats: [0; 4], creator: 0x11, spell: 7, duration: 60.0f32.to_bits() };
        // Due at (5, 8000); incubating (integer 2 = 0); the save fails: two ability decreases
        // (the third set lacks Dam_3 and Type_3), the visual, the incubation's end script.
        let mut m = model(vec![disease(&[2, 0, 0, 5, 8000, 0, 0, 0])]);
        crate::effect_ticks::tick_list(&mut m, now).unwrap();
        let decrease = |ability: i32, roll: i32| Made {
            copied: false,
            creator: Some(0x11),
            duration: Some(60.0f32.to_bits()),
            kind_type: Some(8),
            duration_type: Some(2),
            spell: Some(7),
            ints: vec![(0, ability), (1, roll)],
            ..Made::copy_of(37)
        };
        let visual = Made { ints: vec![(0, 0x54)], ..Made::copy_of(30) };
        assert_eq!(
            m.calls,
            [
                "save 1 dc 15 kind 5 versus 0x11".to_string(),
                "roll 1d4".to_string(),
                format!("event 5 from 0x20 of 3: Some({:?})", decrease(2, 3)),
                "roll 2d6".to_string(),
                format!("event 5 from 0x20 of 3: Some({:?})", decrease(0, 9)),
                format!("apply of 3 loading 0: {visual:?}"),
                "script k_inc_end".to_string(),
                "floaty 0".to_string(),
            ]
        );
        assert_eq!(&m.entries[0].ints[1..5], [0, 1, 6, 8000]);
        // Made, not yet warned: floaty text and integer 1 set; then made again: the removal.
        let mut m = model(vec![disease(&[2, 0, 1, 5, 8000, 0, 0, 0])]);
        m.saved = true;
        crate::effect_ticks::tick_list(&mut m, now).unwrap();
        assert_eq!(m.calls, ["save 1 dc 15 kind 5 versus 0x11", "floaty 0"]);
        assert_eq!(&m.entries[0].ints[1..5], [1, 1, 6, 8000]);
        m.calls.clear();
        crate::effect_ticks::tick_list(&mut m, (6, 8000)).unwrap();
        assert_eq!(m.calls, ["save 1 dc 15 kind 5 versus 0x11", "floaty 0", "event 14 from 0x20 of 3: None"]);
        // Not due yet: nothing.
        let mut m = model(vec![disease(&[2, 0, 0, 5, 8001, 0, 0, 0])]);
        crate::effect_ticks::tick_list(&mut m, now).unwrap();
        assert!(m.calls.is_empty());
    }
}
