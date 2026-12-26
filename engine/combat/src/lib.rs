//! KOTOR II's combat round without the game: the attack data (CSWSCombatAttackData's damage
//! per type), what happens once an attack has hit (ResolveDamage, the killing blows, the "can't
//! hurt it" check) and, as they are standalone, the rest of the round - as the game does it.
//!
//! The functions are written against traits that say what they read and write in the game's
//! terms, on top of tsl-rules' (whose handles, creatures, rounds and rules they share):
//! - [`Attacks`] and [`Rounds`]: the fields of CSWSCombatAttackData (0x17c bytes, five per
//! round) and CSWSCombatRound (0xb2c bytes) by name ([`AttackField`], [`RoundValue`]). Their
//! offsets and widths are the game's layout: the attack data is plain data whose damage
//! slots the game indexes by a computed number (a slot past the 15 shorts lands on the next
//! fields, and the game lives with that), so an implementation that keeps it as the game's
//! bytes gets every quirk for free.
//! - [`Objects`]: what the attack flow asks of the objects it hits (id, position, plot, the
//! virtual GetCurrentHitPoints, lookups by id).
//! - [`Out`]: what leaves the function besides its writes - messages for the clients
//! (CSWCCMessageData) and effects (CGameEffect) added to an attack's lists, which the round
//! delivers later.
//! - [`Lists`] and [`Events`]: the delivery's side - an attack's lists handed on as they are
//! AI events (CServerAIMaster::AddEventDeltaTime), effects applied, the combat feedback the
//! players get, the client's damage note.
//! - [`TwoDas`]: the rules' 2DA tables, read as C2DA::GetINTEntry reads them.
//! - [`Settings`]: the few globals (debug switches, the client GUI's flag, the float
//! environment) the code checks.
//! - [`Calls`]: the game functions these call that aren't standalone yet. legacy-hook answers each
//! with its own Rust (the damage roll) or, for the calls a function ends with (the on-hit
//! properties and visuals, the voice chat), does them after the Rust part with the game's
//! function. Each one moves into this crate as it is standalone.
//!
//! Two implementations: legacy-hook's (`combat/adapter.rs`) over the running game's memory
//! which records the writes and the outputs for its shadow and replace modes (that is how every
//! function here is checked against the game); and, to come, tsl-sim's over tsl-world.
//! `Answer<T>` is `Err(Left)` where the adapter or the function can't be sure (the game then
//! answers). is the map.

#![forbid(unsafe_code)]

pub mod animation;
pub mod hp;
pub mod attack;
pub mod combat_info;
pub mod cast;
pub mod state;
pub mod damage;
pub mod heads;
pub mod item_cast;
pub mod data;
pub mod death;
pub mod deliver;
pub mod effect_handlers;
pub mod onhit;
pub mod range;
pub mod ranged;
pub mod resolve;
pub mod roll;
pub mod round;
pub mod round_io;
pub mod saves;
pub mod special;

pub use tsl_rules::{Answer, Handles, Left, Need};

/// CSWSCombatAttackData's size; five of them from CSWSCombatRound +4.
pub const ATTACK_SIZE: usize = 0x17c;
pub const DAMAGE_SLOTS: i32 = 15;
pub const INVALID_OBJECT: u32 = 0x7f00_0000;

/// A field of CSWSCombatAttackData, by what it holds. `offset` and `width` are the game's
/// layout; values are passed zero-extended in a u32 (the callers sign-extend the signed ones).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttackField {
    /// (u32): the target's id.
    Target,
    /// + 2 × slot (i16): the damage of a slot ( number for a damage type
    /// flag), -1 none; slot 14 is the base damage's running total. Any slot whose
    /// short lies inside the attack data is one (`offset` is None otherwise).
    Damage(i32),
    /// (u8): the kind of attack (1 on-hand, 2 off-hand, 3-5 creature weapons, 6 extra
    /// 7-8 unarmed).
    Kind,
    /// (i32): a ranged attack.
    Ranged,
    /// (i32): a sneak attack.
    SneakAttack,
    /// (i32): the attack kills.
    KillingBlow,
    /// (i32): an automatic hit (coup de grace).
    Automatic,
    /// (u8): the result (1 hit, 2 critical hit, 3 automatic hit, 4 miss, 8 deflected, 9
    /// deflected back, 10 parried by a Force shield).
    Result,
    /// (u16): the special attack (feat or power).
    Special,
    /// (u8): the damage dice rolled (a note for the combat log).
    NoteDice,
    At(u16, u8),
}

impl AttackField {
    /// (offset, width in bytes); None for a damage slot outside the attack data.
    pub fn layout(self) -> Option<(usize, u8)> {
        Some(match self {
            AttackField::Target => (0x0c, 4),
            AttackField::Damage(slot) => {
                let offset = 0x1c + 2 * slot as i64;
                if !(0..ATTACK_SIZE as i64 - 1).contains(&offset) {
                    return None;
                }
                (offset as usize, 2)
            }
            AttackField::Kind => (0x3a, 1),
            AttackField::Ranged => (0x40, 4),
            AttackField::SneakAttack => (0x44, 4),
            AttackField::KillingBlow => (0x48, 4),
            AttackField::Automatic => (0x4c, 4),
            AttackField::Result => (0x5c, 1),
            AttackField::Special => (0x64, 2),
            AttackField::NoteDice => (0x110, 1),
            AttackField::At(offset, width) => {
                if !matches!(width, 1 | 2 | 4) || offset as usize + width as usize > ATTACK_SIZE {
                    return None;
                }
                (offset as usize, width)
            }
        })
    }
}

/// A field of CSWSCombatRound this crate reads or writes (tsl-rules' `RoundField` has the ones
/// the rules read), by what it holds; `layout` is the game's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoundValue {
    Paused,
    PausedBy,
    PauseTimer,
    PauseFixed,
    /// (u8): the current attack's index.
    CurrentAttack,
    /// (i32): the current attack is an off-hand one.
    Offhand,
    /// (i32): set when a round starts.
    RoundFlag,
    /// (i32): the "can't hurt it" message was sent this round.
    CantHurtSent,
    Attacks,
    ExtraThisRound,
    ExtraAttacks,
    MoreExtraAttacks,
    /// (i32): the round is active (StartCombatRound sets it, EndCombatRound clears it).
    Active,
    /// (i32): the round is a spell's (EndCombatRound's second target field, and the
    /// 0x590 copy); (i32); (i32): StartCombatRound's last argument (no new
    /// attack actions at the round's end when set).
    SpellRound,
    FlagA8c,
    NoNextRound,
    Timer,
    DebilitatedAtResolve,
    Length,
    LengthLost,
    LengthLostB,
    /// (i32): attacks started this round (AIActionCombat waits for it to be 0).
    AttacksStarted,
    /// (u8): the discharge counter a ranged attack bumps and notes in the attack's +0.
    DischargeCounter,
    FlagAd4,
    FlagAd8,
    /// (u32): the target to switch to after the attack (OBJECT_INVALID none).
    NextTarget,
    CounterAec,
    /// (u32): the round's target.
    Target,
    MasterFlag,
    SlaveFlag,
    Master,
    Slave,
    ActionKind,
    EngagedTarget,
    ByteB24,
}

impl RoundValue {
    pub fn layout(self) -> (usize, u8) {
        match self {
            RoundValue::Paused => (0xaa8, 4),
            RoundValue::PausedBy => (0xaac, 4),
            RoundValue::PauseTimer => (0xab0, 4),
            RoundValue::PauseFixed => (0xab4, 4),
            RoundValue::CurrentAttack => (0xabc, 1),
            RoundValue::Offhand => (0xac0, 4),
            RoundValue::RoundFlag => (0xac8, 4),
            RoundValue::CantHurtSent => (0xacc, 4),
            RoundValue::Attacks => (0xae0, 4),
            RoundValue::ExtraThisRound => (0xae4, 4),
            RoundValue::ExtraAttacks => (0xaf0, 4),
            RoundValue::MoreExtraAttacks => (0xaf4, 4),
            RoundValue::Active => (0xa84, 4),
            RoundValue::SpellRound => (0xa88, 4),
            RoundValue::FlagA8c => (0xa8c, 4),
            RoundValue::NoNextRound => (0xa90, 4),
            RoundValue::Timer => (0xa94, 4),
            RoundValue::DebilitatedAtResolve => (0xa98, 4),
            RoundValue::Length => (0xa9c, 4),
            RoundValue::LengthLost => (0xaa0, 4),
            RoundValue::LengthLostB => (0xaa4, 4),
            RoundValue::AttacksStarted => (0xab8, 4),
            RoundValue::DischargeCounter => (0xac4, 1),
            RoundValue::FlagAd4 => (0xad4, 4),
            RoundValue::FlagAd8 => (0xad8, 4),
            RoundValue::NextTarget => (0xadc, 4),
            RoundValue::CounterAec => (0xaec, 4),
            RoundValue::Target => (0xafc, 4),
            RoundValue::MasterFlag => (0xb08, 4),
            RoundValue::SlaveFlag => (0xb0c, 4),
            RoundValue::Master => (0xb10, 4),
            RoundValue::Slave => (0xb14, 4),
            RoundValue::ActionKind => (0xb1c, 1),
            RoundValue::EngagedTarget => (0xb20, 4),
            RoundValue::ByteB24 => (0xb24, 1),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttackList {
    Effects,
    SelfEvents,
    Messages,
    Other,
}

impl AttackList {
    pub fn offset(self) -> usize {
        match self {
            AttackList::Effects => 0x88,
            AttackList::SelfEvents => 0x94,
            AttackList::Messages => 0xa0,
            AttackList::Other => 0xac,
        }
    }
}

/// A CSWCCMessageData as the combat functions build it (`new`, the type byte, SetInteger,
/// SetObjectID and SetFloat from index 0 up; none set strings).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Message {
    pub kind: u8,
    pub ints: Vec<u32>,
    pub objects: Vec<u32>,
    pub floats: Vec<f32>,
}

impl Eq for Message {}

impl Message {
    pub fn new(kind: u8) -> Message {
        Message { kind, ..Message::default() }
    }

    /// SetInteger(i, v): the list grows to i + 1.
    pub fn int(mut self, i: usize, v: u32) -> Message {
        if self.ints.len() <= i {
            self.ints.resize(i + 1, 0);
        }
        self.ints[i] = v;
        self
    }

    pub fn object(mut self, i: usize, v: u32) -> Message {
        if self.objects.len() <= i {
            self.objects.resize(i + 1, 0);
        }
        self.objects[i] = v;
        self
    }

    pub fn float(mut self, i: usize, v: f32) -> Message {
        if self.floats.len() <= i {
            self.floats.resize(i + 1, 0.0);
        }
        self.floats[i] = v;
        self
    }
}

/// A CGameEffect as the combat functions build it: `new CGameEffect(1)` (it takes the next
/// effect id; 8 integers), its type written, its subtype's low three bits (the duration type)
/// replaced, SetCreator (which also takes the creator's GetEffectSpellId), SetNumIntegers when
/// `integers` isn't 8 (a new zeroed array), SetInteger for each (index, value) in order.
#[derive(Clone, Debug, PartialEq)]
pub struct NewEffect {
    pub kind: u16,
    /// OR-ed into the subtype after `& 0xfff8`.
    pub duration_type: u16,
    /// The subtype's bits 3-4 (OR-ed in after `& 0xffe7`): 0 none, 8, 0x10 or 0x18.
    pub flags: u16,
    /// : the duration in seconds (a temporary effect's).
    pub duration: f32,
    pub creator: u32,
    pub integers: u32,
    pub ints: Vec<(u32, i32)>,
    /// SetObjectID(index, id) in order.
    pub objects: Vec<(u32, u32)>,
    /// SetFloat(index, value) in order.
    pub floats: Vec<(u32, f32)>,
    /// CGameEffect::SetLinked(a, b): the two effects a type-40 link joins (each may link in
    /// turn); UpdateLinked carries the link's duration type, duration and flags down to them.
    pub linked: Vec<NewEffect>,
}

impl Eq for NewEffect {}

impl NewEffect {
    /// CGameEffect(1)'s integers.
    pub const INTEGERS: u32 = 8;

    /// CGameEffect(1) of a type with its creator: a permanent effect (duration type 0) of 8
    /// integers.
    pub fn new(kind: u16, creator: u32) -> NewEffect {
        NewEffect { kind, duration_type: 0, flags: 0, duration: 0.0, creator, integers: NewEffect::INTEGERS, ints: Vec::new(), objects: Vec::new(), floats: Vec::new(), linked: Vec::new() }
    }

    /// SetInteger(index, value).
    pub fn int(mut self, index: u32, value: i32) -> NewEffect {
        self.ints.push((index, value));
        self
    }

    /// SetObjectID(index, id).
    pub fn object(mut self, index: u32, id: u32) -> NewEffect {
        self.objects.push((index, id));
        self
    }

    /// `subtype = subtype & 0xfff8 | duration_type`, and the duration when temporary.
    pub fn temporary(mut self, duration: f32) -> NewEffect {
        self.duration_type = 1;
        self.duration = duration;
        self
    }

    /// `subtype = subtype & 0xffe7 | flags`.
    pub fn flagged(mut self, flags: u16) -> NewEffect {
        self.flags = flags;
        self
    }

    pub fn link(creator: u32, a: NewEffect, b: NewEffect) -> NewEffect {
        let mut link = NewEffect::new(effect_type::LINK, creator);
        link.linked = vec![a, b];
        link
    }
}

/// The combat feedback a creature sends the players of its faction nearby (each
/// CSWSCreature function builds a server-to-player message of its kind from the data; the
/// caller then deletes it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Feedback {
    /// : the attack roll (0x14).
    AttackRoll,
    /// : the critical hit (0x15).
    Critical,
    /// : the armor class (0x16).
    ArmorClass,
    /// : the damage (0x17).
    Damage,
    /// : the saving throw (0x19).
    Save,
    /// : the deflection (0x1a).
    Deflection,
    /// on one creature: the attack's summary.
    Summary,
}

/// What an AI event carries (CServerAIMaster::AddEventDeltaTime's data, which the event then
/// owns): a value, the attack data itself, an entry of an attack's list as it is, or an effect
/// built for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventData<A, E> {
    Value(u32),
    Attack(A),
    Entry(E),
    Effect(NewEffect),
    /// A CScriptEvent of this type (its first word), nothing else set.
    ScriptEvent(u16),
}

/// Effect types (the .rdata constants the code reads them from).
pub mod effect_type {
    /// A link of effects (SetLinked).
    pub const LINK: u16 = 40;
    pub const RESISTANCE: u16 = 2;
    pub const REDUCTION: u16 = 12;
    pub const DAMAGE_INCREASE: u16 = 13;
    pub const DAMAGE_DECREASE: u16 = 14;
    pub const TEMPORARY_HIT_POINTS: u16 = 15;
    /// Death.
    pub const DEATH: u16 = 19;
    /// A visual effect.
    pub const VISUAL: u16 = 30;
    /// Damage and heal.
    pub const DAMAGE: u16 = 38;
    pub const HEAL: u16 = 39;
    /// The deflection effects, lightsaber throw (100) and the Force shield.
    pub const DEFLECTION_UP: u16 = 92;
    pub const DEFLECTION_DOWN: u16 = 93;
    pub const LIGHTSABER_THROW: u16 = 100;
    pub const FORCE_SHIELD: u16 = 107;
}

pub mod immunity {
    pub const SNEAK_ATTACK: u8 = 30;
    pub const CRITICAL_HIT: u8 = 31;
    pub const SAVE_KINDS: [(u8, u8); 5] = [(10, 1), (12, 2), (5, 3), (8, 4), (14, 5)];
    pub const POWER_KIND: u8 = 4;
    pub const POWER: u8 = 32;
}

pub mod attack_kind {
    pub const ANY: i32 = 0;
    pub const MAIN: i32 = 1;
    pub const OTHER: i32 = 3;
    pub const UNARMED: i32 = 7;
}

/// The rules' 2DA tables the combat code reads, by what they
/// hold; `offset` is the table pointer's place in CTwoDimArrays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Table {
    /// : the damage cost table, iprp_damagecost (Rank, NumDice, Die).
    DamageCost,
    /// : ammunitiontypes (ShieldHit), by the weapon's AmmunitionType.
    AmmunitionTypes,
    /// : difficultyopt (MULTIPLIER), by the client's difficulty.
    DifficultyOpt,
    /// : monster weapons' damage, iprp_monstcost (NumDice, Die).
    MonsterDamage,
    /// : the on-hit properties by subtype, iprp_onhit (Param1ResRef).
    OnHit,
    /// : their parameter rows, iprp_onhitdur (EffectChance, DurationRounds).
    OnHitParams,
    /// : the damage types' hit visuals (VisualEffect, RangedEffect), by damage bit.
    DamageVisuals,
    /// : weapondischarge (Shots, Hits, SwitchMask, shotN), by the client's row label.
    WeaponDischarge,
    /// : combatanimations (hits, hitN), by the animation's row label.
    CombatAnimations,
    /// : appearance (DestroyObjectDelay), by the creature's appearance row.
    Appearance,
    /// : removefxondeath (EffectType: the effects a death leaves alone).
    RemoveFxOnDeath,
    /// : spells.2da (FORCEHOSTILE, read by AIActionCombat's item cast), by the spell row.
    Spells,
    /// CTwoDimArrays::GetIPRPCostTable(n): an item property cost table (0 past the
    /// count).
    Cost(u8),
    Ranges,
    /// : droiddischarge.2da, rows by race and columns by discharge row (GetWeaponDischargeRow).
    DroidDischarge,
}

impl Table {
    /// The table pointer's offset in CTwoDimArrays (None for a cost table, which is found by
    /// index).
    pub fn offset(self) -> Option<usize> {
        match self {
            Table::DamageCost => Some(0x44),
            Table::AmmunitionTypes => Some(0x68),
            Table::DifficultyOpt => Some(0x80),
            Table::MonsterDamage => Some(0xac),
            Table::OnHit => Some(0xc0),
            Table::OnHitParams => Some(0xc4),
            Table::DamageVisuals => Some(0xc8),
            Table::WeaponDischarge => Some(0xe0),
            Table::CombatAnimations => Some(0xec),
            Table::Appearance => Some(0x10),
            Table::RemoveFxOnDeath => Some(0x128),
            Table::Spells => Some(0xf8),
            Table::Ranges => Some(0xbc),
            Table::DroidDischarge => Some(0xe4),
            Table::Cost(_) => None,
        }
    }
}

/// CSWSCombatAttackData's fields.
pub trait Attacks: Handles {
    /// The field's value, zero-extended. Only called with a field whose `layout` is Some.
    fn attack_get(&self, a: Self::Attack, field: AttackField) -> u32;
    /// Writes the field (`value` cut to its width).
    fn attack_set(&mut self, a: Self::Attack, field: AttackField, value: u32);
}

/// CSWSCombatRound's fields.
pub trait Rounds: Handles {
    fn round_get(&self, r: Self::Round, field: RoundValue) -> u32;
    fn round_set(&mut self, r: Self::Round, field: RoundValue, value: u32);
    fn round_action_head(&self, _r: Self::Round) -> Answer<Option<RoundActionData>> {
        Err(Left)
    }
    fn round_action_push(&mut self, _r: Self::Round, _action: RoundActionData) -> Answer<()> {
        Err(Left)
    }
    fn round_action_pop(&mut self, _r: Self::Round) -> Answer<()> {
        Err(Left)
    }
    fn round_actions_clear(&mut self, _r: Self::Round) -> Answer<()> {
        Err(Left)
    }
    fn round_actions_retarget(&mut self, _r: Self::Round, _target: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCombatRound::RemoveSpellAction: every action of a kind (2) removed.
    fn round_actions_remove_kind(&mut self, _r: Self::Round, _kind: u8) -> Answer<()> {
        Err(Left)
    }
    /// The first action whatever its due time (EndCombatRound's and IncrementTimer's look).
    fn round_action_first(&self, _r: Self::Round) -> Answer<Option<RoundActionData>> {
        Err(Left)
    }
    /// DecrementRoundLength: every action's due time scaled to what is left of the round
    /// (`round::rescaled(due, length, left)`).
    fn round_actions_rescale(&mut self, _r: Self::Round, _length: i32, _left: i32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCombatRound::ClearAllAttacks: the five attacks reset.
    fn clear_all_attacks(&mut self, _r: Self::Round) -> Answer<()> {
        Err(Left)
    }
    /// The action put before the list's head (AddEquipAction's and AddUnequipAction's
    /// on GetHead, or AddTail into an empty list): no limit of four.
    fn round_action_push_front(&mut self, _r: Self::Round, _action: RoundActionData) -> Answer<()> {
        Err(Left)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RoundActionData {
    pub due: i32,
    pub animation: u16,
    pub duration: i32,
    pub flag_c: u32,
    pub kind: u8,
    pub target: u32,
    pub flag_18: u32,
    pub spell: u32,
    pub feat: u32,
    pub extra: Option<[u32; 3]>,
    pub param_84: u32,
    pub cast: Option<cast::CastParams>,
    pub raw: Option<Box<[u32; ROUND_ACTION_WORDS]>>,
}

/// A CSWSCombatRoundAction's size in words (0x88 bytes).
pub const ROUND_ACTION_WORDS: usize = 0x22;

/// CSWSCreature::AddAction(0xc, ...)'s parameters: the attack action AIActionPhysicalAttacks
/// reads back (forced, target, kind, animation, duration, flag, special, and with `forced`
/// the forced result's three more).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AttackActionParams {
    pub forced: u32,
    pub target: u32,
    pub kind: u32,
    pub animation: u32,
    pub duration: i32,
    pub flag: u32,
    pub special: u16,
    pub forced_a: u32,
    pub forced_result: u32,
    pub forced_b: u32,
}

/// A CSWSCreature field the round and the resolvers read or write, at its offset and width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CreatureField(pub u16, pub u8);

/// The creature fields (CSWSCreature offsets).
pub mod creature_field {
    use super::CreatureField;
    pub const FACING_OBJECT: CreatureField = CreatureField(0x88, 4);
    pub const NOT_PARTY: CreatureField = CreatureField(0x51c, 4);
    /// : in combat.
    pub const IN_COMBAT: CreatureField = CreatureField(0x520, 4);
    /// : the attack action's flag.
    pub const ATTACK_FLAG: CreatureField = CreatureField(0x52c, 4);
    /// : the attack target.
    pub const ATTACK_TARGET: CreatureField = CreatureField(0x548, 4);
    pub const LAST_ATTACK_TARGET: CreatureField = CreatureField(0x550, 4);
    pub const FIELD_554: CreatureField = CreatureField(0x554, 4);
    /// : the creature's attacker, when it is dying or the party leader.
    pub const ATTACKER_WHEN_DOWN: CreatureField = CreatureField(0x564, 4);
    /// : a second target.
    pub const SECOND_TARGET: CreatureField = CreatureField(0x568, 4);
    pub const FIELD_56C: CreatureField = CreatureField(0x56c, 4);
    /// : the last round's attack target.
    pub const LAST_ROUND_TARGET: CreatureField = CreatureField(0x580, 4);
    pub const ROUND_KIND: CreatureField = CreatureField(0x584, 4);
    pub const LAST_ROUND_KIND: CreatureField = CreatureField(0x588, 4);
    pub const SPELL_ROUND_FIELD: CreatureField = CreatureField(0x58c, 4);
    pub const LAST_SPELL_ROUND_FIELD: CreatureField = CreatureField(0x590, 4);
    pub const LAST_SPECIAL: CreatureField = CreatureField(0x594, 4);
    pub const LAST_ROUND_SPECIAL: CreatureField = CreatureField(0x598, 4);
    pub const FIELD_1068: CreatureField = CreatureField(0x1068, 4);
    /// : the last damager (the damage handler's), the poison flag, "dies
    /// only at -10".
    pub const LAST_DAMAGER: CreatureField = CreatureField(0x184, 4);
    pub const POISONED: CreatureField = CreatureField(0x10f4, 4);
    pub const DYING: CreatureField = CreatureField(0x10e8, 4);
    /// : Force points come back at the end of a round.
    pub const FORCE_REGEN: CreatureField = CreatureField(0x11c4, 4);
    /// : the creature's AI update delta (ms).
    pub const UPDATE_MS: CreatureField = CreatureField(0xd0, 4);
    pub const LOCKED_TARGET: CreatureField = CreatureField(0x1148, 4);
    /// (dword 0x445): the creature's state flags word.
    pub const STATE_FLAGS: CreatureField = CreatureField(0x1114, 2);
    pub const FIELD_FE8: CreatureField = CreatureField(0xfe8, 2);
    pub const NO_SPECIAL: CreatureField = CreatureField(0xfe8, 2);
    /// : IsDestroyable (a dword holding a byte).
    pub const IS_DESTROYABLE: CreatureField = CreatureField(0xf0, 4);
    /// : the last killer (the death effect's creator).
    pub const LAST_KILLER: CreatureField = CreatureField(0x178, 4);
    /// : a dword the death handler clears.
    pub const FIELD_1C0: CreatureField = CreatureField(0x1c0, 4);
    /// : the form byte, which the ambient animation state (SetAmbientAnimationState) is.
    pub const AMBIENT_STATE: CreatureField = CreatureField(0x504, 1);
    pub const LIGHTSABER_THROW: CreatureField = CreatureField(0x1128, 4);
    /// : the encounter the creature was spawned by (OBJECT_INVALID none); : set
    /// once it has left the encounter's active count.
    pub const ENCOUNTER: CreatureField = CreatureField(0x1148, 4);
    pub const ENCOUNTER_LEFT: CreatureField = CreatureField(0x114c, 4);
    pub const LIGHTSABER_THROW_SPEED: CreatureField = CreatureField(0x11dc, 4);
}

/// What the attack flow asks of the objects it hits (CGameObject / CSWSObject).
pub trait Objects: Handles {
    fn object_id(&self, o: Self::Object) -> u32;
    fn object_position(&self, o: Self::Object) -> [f32; 3];
    fn object_plot(&self, o: Self::Object) -> i32;
    /// The virtual GetCurrentHitPoints(0): current plus temporary.
    fn object_hit_points(&self, o: Self::Object) -> Answer<i16>;
    /// A creature as the object it is (the same object in the game: CSWSCreature is a
    /// CGameObject).
    fn creature_as_object(&self, c: Self::Creature) -> Self::Object;
    /// CServerExoApp::GetGameObject(id) then AsSWSObject: None for none.
    fn object_by_id(&self, id: u32) -> Answer<Option<Self::Object>>;
    /// A door's or placeable's effects: the count. 0
    /// where they aren't modelled.
    fn object_effect_count(&self, _o: Self::Object) -> i32 {
        0
    }
    /// Entry `i` of that list (below the count).
    fn object_effect(&self, _o: Self::Object, _i: usize) -> Answer<Self::Effect> {
        Err(Left)
    }
    /// The object's animation, for the damage handler's test of a door's.
    fn object_animation(&self, _o: Self::Object) -> Answer<u32> {
        Err(Left)
    }
    /// AddEventDeltaTime(0, 0, caller, object, `kind`, a CScriptEvent of type `script_type` with
    /// SetInteger(0, `integer`)).
    fn add_script_event_integer(&mut self, _caller: u32, _object: u32, _kind: u32, _script_type: u16, _integer: i32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSObject::SetAnimation(animation) on a door.
    fn set_object_animation(&mut self, _o: Self::Object, _animation: u32) -> Answer<()> {
        Err(Left)
    }
    /// The object's written (the plot flag the damage handler sets on a door it killed).
    fn set_object_plot(&mut self, _o: Self::Object, _plot: u32) -> Answer<()> {
        Err(Left)
    }
    fn door_unlock_open(&mut self, _door: Self::Object, _opener: u32) -> Answer<()> {
        Err(Left)
    }
    /// Whether a bashed placeable should unlock and open in place with an empty health bar
    /// (inventory containers like footlockers/cylinders) rather than destroying into a Remains bag.
    fn placeable_opens_on_bash(&self, _placeable: Self::Object) -> bool {
        false
    }
    /// Unlocks and opens a bashed container placeable in place (clamping HP to 0, clearing lock,
    /// setting open = 1 and open animation `0x275b`).
    fn placeable_bash_open(&mut self, _placeable: Self::Object, _opener: u32) -> Answer<()> {
        Err(Left)
    }
    /// Whether the world holds the doors an attack can be made on (the damage handler's door
    /// branch, from, is standalone over `Objects`/`Fields`/`Calls`): false by
    /// default, so an implementation that cannot answer for a door (the runtime adapter) leaves
    /// that handler to the game as before.
    fn objects_modelled(&self) -> bool {
        false
    }
}

/// An attack's lists, as the delivery hands their entries on (CGameEffect or CSWCCMessageData
/// pointers in the game).
pub trait Lists: Handles {
    type Entry: Copy + PartialEq + std::fmt::Debug;
    /// The list's count.
    fn list_len(&self, a: Self::Attack, list: AttackList) -> i32;
    /// Entry `i` (below the count).
    fn list_entry(&self, a: Self::Attack, list: AttackList, i: usize) -> Self::Entry;
    /// Entry `i` set to none (its owner is now whoever it was handed to).
    fn clear_list_entry(&mut self, a: Self::Attack, list: AttackList, i: usize);
    fn set_list_len(&mut self, a: Self::Attack, list: AttackList, len: i32);
    /// An effects list entry's type and first integer (the ranged delivery's look at a
    /// knockdown). Left where unknown.
    fn entry_effect_kind(&self, _e: Self::Entry) -> Answer<(u16, i32)> {
        Err(Left)
    }
}

/// What the delivery hands on: AI events, effects applied, feedback for the players, the
/// client's damage note.
pub trait Events: Handles + Lists {
    /// CServerAIMaster::AddEventDeltaTime(days, ms, caller, object, type, data).
    /// Left without an AI master (the game would call through null).
    #[allow(clippy::too_many_arguments)]
    fn add_event(&mut self, days: u32, ms: u32, caller: u32, object: u32, kind: u32, data: EventData<Self::Attack, Self::Entry>) -> Answer<()>;
    /// CSWSObject::ApplyEffect(effect, loading, remove siblings) on a creature, in
    /// the middle of the delivery. Left where the implementation can't apply one there (the
    /// DLL: the game's handler would run inside the plan, taking effect ids, writing the
    /// attacker's attack and sending); the delivery is then the game's.
    fn apply_effect(&mut self, c: Self::Creature, effect: Self::Entry, loading: u32, siblings: u32) -> Answer<()>;
    /// A creature's combat feedback (`target` for the kinds that take one).
    fn feedback(&mut self, from: Self::Creature, kind: Feedback, target: Option<u32>, message: Message);
    /// The client's note of what an attack did to the player's creature (the
    /// client id, a kind, the damage).
    fn client_note(&mut self, client_id: u32, kind: u8, damage: i32);
    /// Co-op: the same note for the guest who controls the creature `subject` (a server id), when
    /// there is one: the game's server calls the note only into the host's own client, for the
    /// host's player creature, so a guest's creature never gets one. `client_id`, `kind` and
    /// `damage` are the note's arguments (the client id of the creature the number floats over).
    /// The default has no guests: the simulation and single player.
    fn guest_note(&mut self, _subject: u32, _client_id: u32, _kind: u8, _damage: i32) {}
    /// CServerExoApp::GetPlayerCreatureId: the first player's creature's id.
    fn server_player_creature_id(&self) -> Answer<u32>;
    /// CClientExoApp::GetPlayerCreatureId: the client's player creature (a client
    /// id).
    fn client_player_creature_id(&self) -> Answer<u32>;
    /// difficultyopt.2da's MULTIPLIER for the client's difficulty (client options +4), as
    /// C2DA::GetFLOATEntry reads it: None where the cell isn't there.
    fn difficulty_multiplier(&self) -> Answer<Option<f32>>;
}

/// CClientExoAppInternal::ServerToClientObjectId: the high bit set (an invalid id
/// stays).
pub fn client_id(id: u32) -> u32 {
    if id == INVALID_OBJECT { id } else { id | 0x8000_0000 }
}

/// What leaves a function besides its writes: added to an attack's lists, delivered with it,
/// or sent to the players at once.
pub trait Out: Handles {
    fn add_message(&mut self, a: Self::Attack, list: AttackList, message: Message);
    /// Left where the adapter can't build it as the game would (an unknown creator class).
    fn add_effect(&mut self, a: Self::Attack, list: AttackList, effect: NewEffect) -> Answer<()>;
    /// CSWSCreature::SendFeedbackMessage(message, data): to the creature's player
    /// (the function takes the data).
    fn send_feedback(&mut self, c: Self::Creature, message: u16, data: Option<Message>);
    /// CSWSCreature::BroadcastSavingThrowData(data): to the creature's player and
    /// the players around (the caller deletes the data).
    fn broadcast_save(&mut self, c: Self::Creature, message: Message);
    /// on a creature: the damage's combat message (mode 0: type 3
    /// with the creator; 1: type 2, without) to the players of its faction within 30 m. Left
    /// where the adapter can't send one.
    fn broadcast_combat(&mut self, _c: Self::Creature, _message: Message, _mode: u32) -> Answer<()> {
        Err(Left)
    }
}

/// The rules' 2DA tables.
pub trait TwoDas {
    /// C2DA::GetINTEntry(row, column name): the value it stores in its out-value
    /// (None: left as it was) and its answer (the cell was found). Left without the table (the
    /// game would read through null) or where names may compare otherwise (a changed C
    /// locale).
    fn int_entry(&self, table: Table, row: i32, column: &'static std::ffi::CStr) -> Answer<(Option<i32>, bool)>;
    /// C2DA::GetINTEntry(row label, column index): the row whose label is `label`.
    fn int_entry_labelled(&self, table: Table, label: &[u8], column: i32) -> Answer<(Option<i32>, bool)>;
    /// C2DA::GetINTEntry(row label, column name).
    fn int_entry_labelled_named(&self, table: Table, label: &[u8], column: &'static std::ffi::CStr) -> Answer<(Option<i32>, bool)>;
    /// C2DA::GetCExoStringEntry(row label, column name): the text (empty when not found).
    fn string_entry_labelled(&self, table: Table, label: &[u8], column: &'static std::ffi::CStr) -> Answer<Vec<u8>>;
    /// C2DA::GetFLOATEntry(row, column): the value and whether the cell was found (a float the
    /// caller keeps the default of when it wasn't). Left until the adapter reads it.
    fn float_entry(&self, _table: Table, _row: i32, _column: &'static std::ffi::CStr) -> Answer<(f32, bool)> {
        Err(Left)
    }
    /// The table's row count.
    fn table_rows(&self, _table: Table) -> Answer<i32> {
        Err(Left)
    }
    /// C2DA::GetCExoStringEntry(row, column name): the text (empty when not found). Left until
    /// the adapter reads it.
    fn string_entry(&self, _table: Table, _row: i32, _column: &'static std::ffi::CStr) -> Answer<Vec<u8>> {
        Err(Left)
    }
    /// C2DA::GetCExoStringEntry(row label, column label): the text (empty when not
    /// found). Left until the adapter reads it.
    fn string_entry_by_labels(&self, _table: Table, _row_label: &[u8], _column: &[u8]) -> Answer<Vec<u8>> {
        Err(Left)
    }
}

/// The globals the combat code checks.
pub trait Settings {
    /// Float steps are reproduced exactly here (x87 at 53 bits, rounding to nearest: the C
    /// runtime's default, which the game keeps); otherwise the functions with float steps are
    /// left to the game.
    fn floats_exact(&self) -> bool;
    /// A handler is about to be left to the game in this step (for the adapter's tally of
    /// reasons; nothing to do by default).
    fn left_at(&mut self, _stage: &'static str) {}
    fn set_slot_global(&mut self, slot: i32);
    /// The debug switch : every attack does a fixed amount (ResolveDamage's first
    /// branch).
    fn debug_fixed_damage(&self) -> bool;
    /// CClientExoApp::GetInGameGui's (with a party member attacking, ResolveDamage
    /// takes its fixed branch). Left without a client.
    fn in_game_gui_flag(&self) -> Answer<bool>;
    /// The debug override of the attack roll's d20.
    fn forced_d20(&self) -> i32;
    /// The debug multiplier of damage to creatures outside the party.
    fn debug_damage_multiplier(&self) -> i32;
    /// The global the attack actions' duration adds to 3000 before halving.
    fn round_duration_base(&self) -> i32 {
        0
    }
}

/// The creature, object, effect and item fields the dice read beyond tsl-rules'.
pub trait Fields: Handles {
    /// A CSWSCreature field at its offset and width, zero-extended, and written.
    fn creature_field(&self, c: Self::Creature, field: CreatureField) -> u32;
    fn set_creature_field(&mut self, c: Self::Creature, field: CreatureField, value: u32);
    /// An item property's param1 value (+9).
    fn property_param1_value(&self, p: Self::Property) -> u8;
    /// A CSWSCreatureStats byte at its offset (the cached modifiers past the six abilities).
    fn stats_byte(&self, s: Self::Stats, offset: u16) -> u8;
    /// CSWSObject's virtual IsDead on any object; Left where unknown.
    fn object_dead(&self, _o: Self::Object) -> Answer<bool> {
        Err(Left)
    }
    /// A door that is open or a placeable with set: no target for a round.
    fn object_blocks_attacks(&self, _o: Self::Object) -> Answer<bool> {
        Err(Left)
    }
    /// A visible list entry's flags byte (+4).
    fn visible_flags(&self, _v: Self::Visible) -> Answer<u8> {
        Err(Left)
    }
    /// CSWSObject : the way the creature faces.
    fn orientation(&self, c: Self::Creature) -> [f32; 3];
    /// : assured hit (effect 101).
    fn assured_hit(&self, c: Self::Creature) -> i32;
    fn assured_deflection(&self, c: Self::Creature) -> (i32, i32);
    /// : a lightsaber being thrown.
    fn throwing_lightsaber(&self, c: Self::Creature) -> i32;
    /// : the Force power being cast (-1 none).
    fn casting_spell(&self, c: Self::Creature) -> i32;
    /// The client creature's facing, for a creature whose client object
    /// is there (None: none; Left where the game would look it up and attach it).
    fn client_facing(&self, c: Self::Creature) -> Answer<Option<[f32; 3]>>;
    /// A CGameEffect's integer count.
    fn effect_int_count(&self, e: Self::Effect) -> i32;
    /// CGameEffect::SetInteger(i, v) on an effect of a creature's list.
    fn set_effect_int(&mut self, e: Self::Effect, i: usize, value: i32);
    /// CSWSObject::RemoveEffectById(id) on an object (a limited resistance, reduction or
    /// temporary hit points used up). Left where the implementation can't (the runtime: the game's
    /// removal runs handlers).
    fn remove_effect_by_id(&mut self, o: Self::Object, id: u64) -> Answer<()>;
    /// A CGameEffect's id (+0).
    fn effect_id(&self, e: Self::Effect) -> u64;
    /// The object's GetDamageImmunityByFlags(flags): the lowest immunity among
    /// the flags' types (-100..=100). Left for a class whose virtual isn't CSWSObject's.
    fn damage_immunity_by_flags(&self, o: Self::Object, flags: u16) -> Answer<i8>;
    /// The object's GetMaxHitPoints(1): CSWSObject's (a door's or
    /// placeable's) or CSWSCreature's; Left otherwise.
    fn object_max_hit_points(&self, o: Self::Object) -> Answer<i16>;
    /// The object's GetCurrentHitPoints(1): as a short; Left for a class
    /// whose virtual isn't CSWSObject's.
    fn hit_points_alone(&self, o: Self::Object) -> Answer<i16>;
    fn set_hit_points_field(&mut self, o: Self::Object, value: i32);
    fn min_one_hp(&self, o: Self::Object) -> u32;
    /// CSWSObject (bonus hit points) read as a short and written.
    fn bonus_hit_points(&self, c: Self::Creature) -> i16;
    fn set_bonus_hit_points(&mut self, c: Self::Creature, value: i32);
    /// Whether the object is a door or placeable (AsSWSDoor / AsSWSPlaceable).
    fn object_breakable(&self, o: Self::Object) -> Answer<bool>;
    /// Whether the object is an item (AsSWSItem: the damage effects' creator test).
    fn object_is_item(&self, o: Self::Object) -> Answer<bool>;
    /// CSWSItem : a weapon that does a door's or placeable's maximum hit points.
    fn item_breaks_objects(&self, item: Self::Item) -> u32;
    /// CServerExoApp::GetClientObjectByObjectId(id) finds a player whose game object this is.
    fn is_player_creature(&self, id: u32) -> Answer<bool>;
    /// CSWSCreatureStats, the index the temporary hit points loop starts from (nothing
    /// writes it: 0).
    fn temporary_hit_points_start(&self, s: Self::Stats) -> u16;
    /// CSWSCreatureStats written (the resolvers count hits on a flat damage bonus).
    fn set_flat_damage_bonus(&mut self, s: Self::Stats, value: i8);
    fn set_last_special(&mut self, c: Self::Creature, value: u32);
    fn set_last_result_class(&mut self, c: Self::Creature, value: u32);
    fn last_result_class(&self, c: Self::Creature) -> i32;
    /// CSWSCreature (the attack animation kind the client's pick reads, a WORD).
    fn animation_kind(&self, c: Self::Creature) -> u32;
    /// CSWSCreatureStats : the cached STR modifier (the special attacks' DCs use it).
    fn strength_modifier(&self, s: Self::Stats) -> i8;
    /// CSWSCreature read as the dword the damage handler compares with the animation
    /// numbers (0x271f, 0x2720, 0x2af8, 10000, 0x2711).
    fn animation_dword(&self, c: Self::Creature) -> u32 {
        self.animation_kind(c)
    }
    /// CGameEffect : the duration type (bits 0-2) and kind (bits 3-4).
    fn effect_subtype(&self, _e: Self::Effect) -> Answer<u16> {
        Err(Left)
    }
    /// The array CSWSObject points at (the damage per slot the last damage effect
    /// carried): slot `i` (0-14) written. Left where the adapter can't.
    fn set_last_damage(&mut self, _c: Self::Creature, _slot: usize, _value: i32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreatureStats (the current Force points, a short) written.
    fn set_current_force_points(&mut self, _s: Self::Stats, _value: i16) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreatureStats : the faction.
    fn stats_faction(&self, _s: Self::Stats) -> Answer<u32> {
        Err(Left)
    }
    /// A game object's type byte (+8: 5 a creature, 0xb an area of effect) of any class.
    fn object_type_byte(&self, _o: Self::Object) -> Answer<u8> {
        Err(Left)
    }
    /// An area of effect's creator.
    fn area_of_effect_creator(&self, _o: Self::Object) -> Answer<u32> {
        Err(Left)
    }
    /// (a word): the creature's appearance.2da row.
    fn appearance_row(&self, _c: Self::Creature) -> Answer<u16> {
        Err(Left)
    }
    /// CGameEffect::GetObjectID(index) (`*(effect + 0x78 + index * 4)`).
    fn effect_object_id(&self, _e: Self::Effect, _index: usize) -> Answer<u32> {
        Err(Left)
    }
    /// CSWSpellArray::GetSpell(spell)-> (`CastTime`, ms). Left when the spell is missing.
    fn spell_cast_time(&self, _spell: i32) -> Answer<i32> {
        Err(Left)
    }
}

pub trait History: Handles {
    fn history_len(&self, a: Self::Attack) -> i32;
    /// The first entry's bytes (Left without one).
    fn history_first(&self, a: Self::Attack) -> Answer<Vec<u8>>;
    /// CExoArrayList::Add of an entry (Left where the implementation can't grow the list).
    fn history_push(&mut self, a: Self::Attack, entry: &[u8]) -> Answer<()>;
    /// : the first entry off, the rest moved up.
    fn history_pop_front(&mut self, a: Self::Attack) -> Answer<()>;
}

/// The game functions this crate calls that aren't standalone yet; the raw arguments are the
/// game's. Each moves into the crate as it is standalone. The methods with bodies are the
/// round's and the resolvers' calls into the rest of the server (the action queue, scripts
/// animations, the AI's target search): Left until an implementation answers them (the runtime
/// never runs those functions).
pub trait Calls: Handles {
    /// ResolveAttack starts for the creature against the target id: where a
    /// replay puts rand's seed at the game's for that attack (a recording's `A` line).
    /// Nothing by default.
    fn attack_resolving(&mut self, _c: Self::Creature, _target: u32) {}
    /// CSWSCreature::CanUnEquipWeapon(item) on the creature (AddUnequipAction's
    /// test): its answer, which is 1, or 2 when the item is in the right hand and the left holds
    /// a weapon (the client's two hand entries are cleared then). The game answers 0 never, so
    /// AddUnequipAction (which stops on 0) always goes on. Left by default.
    fn can_unequip_weapon(&mut self, _c: Self::Creature, _item: Self::Item) -> Answer<u8> {
        Err(Left)
    }
    /// CSWSObject's virtual SetAnimation.
    fn set_animation(&mut self, _c: Self::Creature, _animation: u16) -> Answer<()> {
        Err(Left)
    }
    /// The object the creature's orientation is locked on, INVALID none.
    fn orientation_lock(&self, _c: Self::Creature) -> Answer<u32> {
        Err(Left)
    }
    /// CSWSCreature::SetLockOrientationToObject(id, 0).
    fn lock_orientation(&mut self, _c: Self::Creature, _target: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::SetCombatMode(mode, 1).
    fn set_combat_mode(&mut self, _c: Self::Creature, _mode: u32) -> Answer<()> {
        Err(Left)
    }
    /// : the creature's script of a slot run (1: the combat
    /// round end; 3: attacked; 4: damaged).
    fn run_script(&mut self, _c: Self::Creature, _slot: u8) -> Answer<()> {
        Err(Left)
    }
    /// CClientExoApp::SetLastTarget(client id, 1).
    fn client_set_last_target(&mut self, _id: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWPartyTable::GetIsLeader(id).
    fn party_is_leader(&self, _id: u32) -> Answer<bool> {
        Err(Left)
    }
    /// on a creature: its combat state and faction aggro against the id.
    fn set_combat_state(&mut self, _c: Self::Creature, _id: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::BroadcastBattleCry: the whole call. It draws one rand when the server's
    /// player creature hears it (`round::battle_cry`, the standalone flow up to the voice chat it sends): an
    /// implementation that keeps rand's seed runs that lift (the runtime plans do).
    fn broadcast_battle_cry(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// CSWSObject::GetAIStateReputation(id) on a creature (a byte).
    fn ai_state_reputation(&self, _c: Self::Creature, _id: u32) -> Answer<u8> {
        Err(Left)
    }
    /// CSWSObject::GetReputation(id, 0).
    fn reputation(&self, _c: Self::Creature, _id: u32) -> Answer<i32> {
        Err(Left)
    }
    /// CServerExoApp::GetDoorByGameObjectID(id) as an object, None for no door.
    fn door_by_id(&self, _id: u32) -> Answer<Option<Self::Object>> {
        Err(Left)
    }
    /// on a creature: the AI's search for a new target
    /// within the range (OBJECT_INVALID for none).
    fn find_new_target(&mut self, _c: Self::Creature, _range: f32, _exclude: u32, _previous: u32) -> Answer<u32> {
        Err(Left)
    }
    /// on a creature: 4 clears activities 0xf, else sets 0x3f00; 1 clears
    /// 0xff.
    fn combat_activity(&mut self, _c: Self::Creature, _kind: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSObject::AddAction(0xc, ...) / AddActionToFront with the attack action's parameters.
    fn queue_attack_action(&mut self, _c: Self::Creature, _front: bool, _params: AttackActionParams) -> Answer<()> {
        Err(Left)
    }
    /// CSWSObject::ClearAllActions(flag).
    fn clear_all_actions(&mut self, _c: Self::Creature, _flag: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSObject::GetNodeById(0x3f) != 0: a combat action is queued.
    fn has_combat_node(&self, _c: Self::Creature) -> Answer<bool> {
        Err(Left)
    }
    /// The kind of the head of the creature's object action queue
    /// `None` if empty. Used by `EndCombatRound`
    /// (`kind == 1` `MOVE_TO_POINT`) and `IncrementTimer` (`kind == 0xf` `CAST_SPELL`).
    fn first_queued_action_kind(&self, _c: Self::Creature) -> Answer<Option<u32>> {
        Ok(None)
    }
    /// AddActionToFront(0x3f, ..., 1): the combat action at the front.
    fn add_combat_node_front(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::ActionManager(4) when the creature wasn't in combat.
    fn action_manager(&mut self, _c: Self::Creature, _kind: u32) -> Answer<()> {
        Err(Left)
    }
    /// CServerExoApp::GetPauseState(2) != 0.
    fn paused(&self) -> Answer<bool> {
        Err(Left)
    }
    /// CServerExoApp::GetCreatureByGameObjectID(id) (None for no creature).
    fn creature_by_object_id(&self, _id: u32) -> Answer<Option<Self::Creature>> {
        Err(Left)
    }
    /// CSWSObject::GetArea's id for the creature (0 none), and whether the creature's area
    /// is the one the attack started in.
    fn area_of(&self, _c: Self::Creature) -> Answer<u32> {
        Err(Left)
    }
    /// An area as `area_of` and `game_object` name it, as the id the game stores in nodes, events and
    /// creature fields: the game's `*(area + 0x124)` (the CSWSArea's object id) wherever it hands an
    /// area to AddMoveToPointAction*, a check node, AddEventDeltaTime or. `area_of` itself
    /// answers whatever the world compares areas by (the runtime: the CSWSArea pointer, the game's own
    /// `GetArea` compares; tsl-world: the id, for which this is the identity, the default).
    /// Nothing handed to the game may be an `area_of` answer that did not pass through here.
    fn area_id(&self, area: u32) -> Answer<u32> {
        Ok(area)
    }
    /// The player's creature's id (CSWParty::GetPlayerCharacter through the client, as an
    /// id on the server; OBJECT_INVALID for none).
    fn player_character_id(&self) -> Answer<u32> {
        Err(Left)
    }
    /// Whether `id` is a player's creature for the round's end: the player character, or (co-op)
    /// a creature another player drives. The default is the player character alone.
    fn is_player_character(&self, id: u32) -> Answer<bool> {
        Ok(self.player_character_id()? == id)
    }
    /// CClientExoApp::GetPausedByCombat / the client options' auto-pause on the round's end
    /// (bit 11) and the player's own flag: SetAutoPaused(1, 5) when they say
    /// so. Answers whether it paused.
    fn auto_pause_round_end(&mut self, _c: Self::Creature) -> Answer<bool> {
        Err(Left)
    }
    /// on the creature's client creature: appearance.2da's MODELTYPE starts with
    /// S or L.
    fn client_sized_model(&self, _c: Self::Creature) -> Answer<bool> {
        Err(Left)
    }
    /// The client creature's weapon class (CSWCCreature::UpdateWeaponClass's byte) and its
    /// last animation variants, read and written.
    fn client_weapon_class(&self, _c: Self::Creature) -> Answer<u8> {
        Err(Left)
    }
    fn client_variants(&self, _c: Self::Creature) -> Answer<(u32, u32)> {
        Err(Left)
    }
    fn set_client_variants(&mut self, _c: Self::Creature, _variants: (u32, u32)) -> Answer<()> {
        Err(Left)
    }
    /// on the client creature: its level as the client sums it.
    fn client_level(&self, _c: Self::Creature) -> Answer<u8> {
        Err(Left)
    }
    /// CSWSArea::ClearLineOfSight from the creature's position (plus 1.5 m up) to a point.
    fn clear_line_of_sight(&self, _c: Self::Creature, _from: [f32; 3], _to: [f32; 3], _target_id: u32) -> Answer<(bool, [f32; 3])> {
        Err(Left)
    }
    fn restore_force_points(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    fn end_of_round_cleanup(&mut self, _c: Self::Creature) -> Answer<()> {
        Ok(())
    }
    /// CSWSCreature::SetActivity(kind, 0, 0).
    fn set_activity(&mut self, _c: Self::Creature, _kind: u32) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::GetPauseReadyAnimation: the client creature's, else 0x2711 in combat
    /// and 10000 out of it.
    fn pause_ready_animation(&self, _c: Self::Creature) -> Answer<u16> {
        Err(Left)
    }
    fn stop_attacking_extra(&mut self, _c: Self::Creature) -> Answer<()> {
        Ok(())
    }
    /// CSWSCreature::MaxAttackRange(target, choreographed, flag).
    fn max_attack_range(&self, _c: Self::Creature, _target: u32, _choreographed: u32, _flag: u32) -> Answer<f32> {
        Err(Left)
    }
    /// A creature's hit radius.
    fn hit_radius(&self, _c: Self::Creature) -> Answer<f32> {
        Err(Left)
    }
    /// : the clients told of a bolt (the attacker, the target
    /// from the attacker's position to the landing point, the travel time, the result, the
    /// hand, the ammunition type, a Sniper Shot, the attack's ).
    #[allow(clippy::too_many_arguments)]
    fn client_shoot(&mut self, _c: Self::Creature, _target: u32, _point: [f32; 3], _travel: u32, _result: u8, _hand: u32, _ammunition: u8, _sniper: bool, _field_18: u32) -> Answer<()> {
        Err(Left)
    }
    /// : the weapon's on-hit properties. A call a
    /// function ends with: the adapter may do it after the rest.
    fn on_hit_properties(&mut self, c: Self::Creature, target: Self::Object, offhand: u32, critical: u32) -> Answer<()>;
    /// CSWSCreature::ResolveOnHitVisuals(target): likewise.
    fn on_hit_visuals(&mut self, c: Self::Creature, target: Self::Object) -> Answer<()>;
    /// CSWSCreature::BroadcastVoiceChat(kind): likewise.
    fn voice_chat(&mut self, c: Self::Creature, kind: u32) -> Answer<()>;
    /// : a ranged attack's delivery (its bolt's flight, deflections, the
    /// projectile). Likewise.
    fn ranged_delivery(&mut self, c: Self::Creature, target_id: u32) -> Answer<()>;
    fn attack_animation(&mut self, c: Self::Creature, target_id: u32, animation_kind: u32, special: u16, forced: u32, forced_animation: u32) -> Answer<Vec<u8>>;
    /// : the client's weapon discharge
    /// row label for a ranged attack. Likewise.
    fn weapon_discharge_row(&mut self, c: Self::Creature, special: u16) -> Answer<Vec<u8>>;
    /// CSWSObject::ApplyEffect(a new effect, loading, siblings) on a creature, in the middle
    /// of a resolver (a special attack's own penalty). Left where the implementation can't
    /// apply one there.
    fn apply_new_effect(&mut self, c: Self::Creature, effect: NewEffect, loading: u32, siblings: u32) -> Answer<()>;
    /// on the target's stats: whether an immunity covers the effect (by
    /// its type and first integer, through the immunity table), with the feedback it sends.
    /// Left until the table is standalone.
    fn immune_to_effect(&mut self, target: Self::Creature, kind: u16, first_integer: i32, creator: u32) -> Answer<bool>;
    fn concentration_level(&self, _c: Self::Creature) -> Answer<Option<i32>> {
        Err(Left)
    }
    /// A failed concentration check:, then (after SetAnimation(0x271e)) the cast
    /// cancelled,.
    fn drop_action_node(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    fn cancel_cast(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// Whether the client tracks the object (CClientExoApp::GetLastTarget is its client id, or
    /// the client's party holds it): a heal is noted to the client then.
    fn client_tracks(&self, _client_id: u32) -> Answer<bool> {
        Err(Left)
    }

    // --- what the death effect's handler calls -------------------

    /// SetLockOrientationToObject(OBJECT_INVALID, 1) on the creature's client creature (when it
    /// has one) and on the creature itself.
    fn release_orientation_lock(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// CClientExoApp::SetLastPartyMemberTempKilled(the creature's id).
    fn note_temp_killed(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// : the experience for killing it (a reputation test against the NPC
    /// factions, an experience 2DA row, the party table's share, messages and the client's note).
    fn award_kill_experience(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// CSWSFaction::AddMember(the creature's id, 0) on the faction manager's first faction (the
    /// player's, id 0): the creature's faction becomes that one.
    fn join_first_faction(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCreature::AutoCloseGUIPanels(0): the player's open panels closed.
    fn auto_close_panels(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// Project Redemption Tactical Savant (`PR_INT_COMBAT`): positive Intelligence modifier
    /// added to Attack Bonus & Damage (`+INT_mod`) and Defense (`+ceil(INT_mod / 2)`) for party
    /// members after unlocking the Mandalorian Wars Tactical Holoprojector plot beat.
    /// Defaults to `0` so vanilla KOTOR II parity tests remain untouched.
    fn int_combat_bonus(&self, _c: Self::Creature) -> i32 {
        0
    }
    /// CSWSCreature::UpdateActionQueue.
    fn update_action_queue(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// The module's object id (CServerExoApp::GetModule + 0x20).
    fn module_id(&self) -> Answer<u32> {
        Err(Left)
    }
    /// CServerExoApp::GetEncounterByGameObjectID(id) and, when it is there
    /// CSWSEncounter::RemoveFromActiveCreatureCount:
    /// whether the encounter was found.
    fn encounter_remove(&mut self, _c: Self::Creature, _encounter: u32) -> Answer<bool> {
        Err(Left)
    }
    /// The client's "pause when a party member dies": with its option bit 14 set (client options
    /// ) and the dead creature a party member, a character of the client's party that isn't
    /// a party member at 0 hit points or fewer: CClientExoApp::SetAutoPaused(1, 9).
    fn death_auto_pause(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// When CServerExoApp::GetPlayerCreatureId is the creature (the player's character died):
    /// CClientExoApp::ChangeCharacterToNextLivingPartyMember(1, 1, 1) and the in-game
    /// GUI's RemoveGUIPopUps; else nothing.
    fn player_death_gui(&mut self, _c: Self::Creature) -> Answer<()> {
        Err(Left)
    }
    /// CSWSCombatRound::EndCombatRound(flag) on the creature's round: the crate's
    /// own where the world is one (the simulation); the runtime calls the game's.
    fn end_combat_round(&mut self, c: Self::Creature, flag: u32) -> Answer<()>
    where
        Self: CombatWorld,
    {
        round::end_combat_round(self, c, flag)
    }
}

/// Everything the combat code reads and writes.
pub trait CombatWorld: tsl_rules::World + Attacks + Rounds + Objects + Out + Lists + Events + TwoDas + Settings + Calls + Fields + History {}

impl<T: tsl_rules::World + Attacks + Rounds + Objects + Out + Lists + Events + TwoDas + Settings + Calls + Fields + History> CombatWorld for T {}

/// rand as the game calls it (MSVC's, on the thread's seed): the value, the seed advanced.
#[track_caller]
pub fn rand<W: tsl_rules::Server + ?Sized>(w: &mut W) -> Answer<i32> {
    let seed = w.rand_seed()?;
    w.may_write_rand_seed();
    tsl_rules::dice::trace_rand(1);
    let (next, value) = tsl_rules::dice::rand_step(seed);
    w.set_rand_seed(next);
    Ok(value)
}

/// CSWRules::RollDice(count, sides) as the combat code calls it.
#[track_caller]
pub fn roll_dice<W: tsl_rules::Server + ?Sized>(w: &mut W, count: u8, sides: u8) -> Answer<u16> {
    tsl_rules::dice::roll_dice(w, count, sides)
}

/// The attack field, sign-extended from its width.
pub fn signed<W: Attacks + ?Sized>(w: &W, a: W::Attack, field: AttackField) -> i32 {
    let value = w.attack_get(a, field);
    match field.layout().map_or(4, |l| l.1) {
        1 => value as u8 as i8 as i32,
        2 => value as u16 as i16 as i32,
        _ => value as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_slots_stay_inside_the_attack() {
        assert_eq!(AttackField::Damage(0).layout(), Some((0x1c, 2)));
        assert_eq!(AttackField::Damage(14).layout(), Some((0x38, 2)));
        // The game's quirks: slot 15 is the kind of attack's byte and the one after it.
        assert_eq!(AttackField::Damage(15).layout(), Some((0x3a, 2)));
        assert_eq!(AttackField::Damage(-14).layout(), Some((0, 2)));
        assert_eq!(AttackField::Damage(-15).layout(), None);
        assert_eq!(AttackField::Damage(0xae).layout(), Some((0x178, 2)));
        assert_eq!(AttackField::Damage(0xaf).layout(), Some((0x17a, 2)));
        assert_eq!(AttackField::Damage(0xb0).layout(), None);
        assert_eq!(AttackField::At(0x178, 4).layout(), Some((0x178, 4)));
        assert_eq!(AttackField::At(0x17a, 4).layout(), None);
        assert_eq!(AttackField::At(0x10, 3).layout(), None);
    }

    #[test]
    fn messages_grow_to_the_index_set() {
        let m = Message::new(1).int(0, 5).int(2, 7).object(0, INVALID_OBJECT);
        assert_eq!(m.ints, vec![5, 0, 7]);
        assert_eq!(m.objects, vec![INVALID_OBJECT]);
    }
}
