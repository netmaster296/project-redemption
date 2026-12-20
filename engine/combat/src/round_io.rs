use crate::item_cast::cleared_round_action;
use crate::{ROUND_ACTION_WORDS, RoundActionData};

/// A field's GFF type as the writers and readers take it (tsl-world's `gff` numbers).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Byte,
    Word,
    Short,
    Dword,
    Int,
    Float,
}

impl Kind {
    /// The GFF field type number (CResGFF's: BYTE 0, WORD 2, SHORT 3, DWORD 4, INT 5, FLOAT 8).
    pub fn number(self) -> u32 {
        match self {
            Kind::Byte => 0,
            Kind::Word => 2,
            Kind::Short => 3,
            Kind::Dword => 4,
            Kind::Int => 5,
            Kind::Float => 8,
        }
    }

    pub fn width(self) -> u8 {
        match self {
            Kind::Byte => 1,
            Kind::Word | Kind::Short => 2,
            _ => 4,
        }
    }
}

/// What the loader passes as the reader's default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Initial {
    /// The field as it is (read at the type's width: a byte field's low byte).
    Held,
    /// A constant.
    Value(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    pub label: &'static str,
    pub offset: usize,
    pub kind: Kind,
    pub stored: u8,
    pub default: Initial,
}

const fn f(label: &'static str, offset: usize, kind: Kind, stored: u8, default: Initial) -> Field {
    Field { label, offset, kind, stored, default }
}

use Initial::{Held, Value};
use Kind::*;

/// A step of the round's loader: a field read, or a store of 0 the loader makes after a read
/// (`mov dword ptr [..], 0`: InfinitePause after PauseTimer, EffectAttacks after its own read).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Read(Field),
    Zero(usize),
}

pub const ROUND_SAVED: &[Field] = &[
    f("RoundStarted", 0xa84, Byte, 4, Held),
    f("SpellCastRound", 0xa88, Byte, 4, Held),
    f("DeflectArrow", 0xac8, Byte, 4, Held),
    f("WeaponSucks", 0xacc, Byte, 4, Held),
    f("DodgeTarget", 0xafc, Dword, 4, Held),
    f("NewAttackTarget", 0xadc, Dword, 4, Held),
    f("Engaged", 0xb08, Int, 4, Value(0)),
    f("Master", 0xb0c, Int, 4, Value(0)),
    f("MasterID", 0xb10, Dword, 4, Value(0x7f00_0000)),
    f("RoundPaused", 0xaa8, Byte, 4, Held),
    f("RoundPausedBy", 0xaac, Dword, 4, Held),
    f("InfinitePause", 0xab4, Byte, 4, Held),
    f("PauseTimer", 0xab0, Int, 4, Held),
    f("Timer", 0xa94, Int, 4, Held),
    f("RoundLength", 0xa9c, Int, 4, Held),
    f("OverlapAmount", 0xaa0, Int, 4, Held),
    f("BleedTimer", 0xaa4, Int, 4, Held),
    f("CurrentAttack", 0xabc, Byte, 1, Held),
    f("AttackID", 0xa80, Word, 2, Held),
    f("AttackGroup", 0xac4, Byte, 1, Held),
    f("ParryIndex", 0xad0, Int, 4, Held),
    f("NumAOOs", 0xad4, Int, 4, Held),
    f("NumCleaves", 0xad8, Int, 4, Held),
    f("OnHandAttacks", 0xae0, Int, 4, Held),
    f("OffHandAttacks", 0xae4, Int, 4, Held),
    f("AdditAttacks", 0xaf0, Int, 4, Held),
    f("EffectAttacks", 0xaf4, Int, 4, Held),
    f("ParryActions", 0xaf8, Byte, 1, Held),
    f("OffHandTaken", 0xae8, Int, 4, Held),
    f("ExtraTaken", 0xaec, Int, 4, Held),
];

/// The field the loader reads first; it reads the rest (and the lists) only when that leaves a
/// value other than 0.
pub const ROUND_STARTED: Field = ROUND_SAVED[0];

/// The labels of the round's lists, in the saver's and loader's order: the five attacks (element
/// id 0xaaee), the special attacks (0xdaee, WORD SpecialAttack each), their ids (0xdaae, WORD
/// SpecialAttackId) and the queued actions (0xdaea).
pub const ATTACK_LIST: &str = "AttackList";
pub const SPEC_ATTACK_LIST: &str = "SpecAttackList";
pub const SPEC_ATTACK_ID_LIST: &str = "SpecAttackIdList";
pub const SCHED_ACTION_LIST: &str = "SchedActionList";
pub const ATTACK_ELEMENT: u32 = 0xaaee;
pub const SPEC_ATTACK_ELEMENT: u32 = 0xdaee;
pub const SPEC_ATTACK_ID_ELEMENT: u32 = 0xdaae;
pub const ACTION_ELEMENT: u32 = 0xdaea;
pub const SPECIAL_ATTACK: &str = "SpecialAttack";
pub const SPECIAL_ATTACK_ID: &str = "SpecialAttackId";
/// The saver always writes five attacks (`cmp, 5`); the loader reads as many as the
/// list holds, into attack i at +4 + i * 0x17c, unchecked.
pub const SAVED_ATTACKS: usize = 5;
/// SaveCreature's CombatRoundData struct (id 0xcada), written by the round's saver only when the
/// round's is 1.
pub const ROUND_STRUCT: &str = "CombatRoundData";
pub const ROUND_STRUCT_ID: u32 = 0xcada;

pub const ROUND_LOADED: &[Step] = &[
    Step::Read(f("SpellCastRound", 0xa88, Byte, 4, Held)),
    Step::Read(f("DeflectArrow", 0xac8, Byte, 4, Held)),
    Step::Read(f("WeaponSucks", 0xacc, Byte, 4, Held)),
    Step::Read(f("DodgeTarget", 0xafc, Dword, 4, Held)),
    Step::Read(f("NewAttackTarget", 0xadc, Dword, 4, Held)),
    Step::Read(f("RoundPaused", 0xaa8, Byte, 4, Held)),
    Step::Read(f("RoundPausedBy", 0xaac, Dword, 4, Held)),
    Step::Read(f("InfinitePause", 0xab4, Byte, 4, Held)),
    Step::Read(f("PauseTimer", 0xab0, Int, 4, Held)),
    Step::Zero(0xab4),
    Step::Read(f("Engaged", 0xb08, Int, 4, Value(0))),
    Step::Read(f("Master", 0xb0c, Int, 4, Value(0))),
    Step::Read(f("MasterID", 0xb10, Dword, 4, Value(0x7f00_0000))),
    Step::Read(f("Timer", 0xa94, Int, 4, Held)),
    Step::Read(f("RoundLength", 0xa9c, Int, 4, Held)),
    Step::Read(f("OverlapAmount", 0xaa0, Int, 4, Held)),
    Step::Read(f("BleedTimer", 0xaa4, Int, 4, Held)),
    Step::Read(f("CurrentAttack", 0xabc, Byte, 1, Held)),
    Step::Read(f("AttackID", 0xa80, Word, 2, Held)),
    Step::Read(f("AttackGroup", 0xac4, Byte, 1, Held)),
    Step::Read(f("ParryIndex", 0xad0, Int, 4, Held)),
    Step::Read(f("NumAOOs", 0xad4, Int, 4, Held)),
    Step::Read(f("NumCleaves", 0xad8, Int, 4, Held)),
    Step::Read(f("OnHandAttacks", 0xae0, Int, 4, Held)),
    Step::Read(f("OffHandAttacks", 0xae4, Int, 4, Held)),
    Step::Read(f("AdditAttacks", 0xaf0, Int, 4, Held)),
    Step::Read(f("EffectAttacks", 0xaf4, Int, 4, Held)),
    Step::Zero(0xaf4),
    Step::Read(f("ParryActions", 0xaf8, Byte, 1, Held)),
    Step::Read(f("OffHandTaken", 0xae8, Int, 4, Held)),
    Step::Read(f("ExtraTaken", 0xaec, Int, 4, Held)),
];

pub const ATTACK_HEAD: &[Field] = &[
    f("AttackGroup", 0, Byte, 1, Value(0)),
    f("AnimationLength", 8, Word, 2, Value(0)),
    f("MissedBy", 0x18, Dword, 4, Value(0)),
    f("AttackResult", 0x5c, Byte, 1, Value(0)),
    f("ReactObject", 0xc, Dword, 4, Value(0)),
    f("ReaxnDelay", 0x10, Word, 2, Value(0)),
    f("ReaxnAnimation", 0x12, Word, 2, Value(0)),
    f("ReaxnAnimLength", 0x14, Word, 2, Value(0)),
    f("Concealment", 0x3c, Byte, 1, Value(0)),
    f("AttackType", 0x64, Word, 2, Value(0)),
    f("AttackMode", 0x3b, Byte, 1, Value(0)),
    f("RangedAttack", 0x40, Int, 4, Value(0)),
    f("SneakAttack", 0x44, Int, 4, Value(0)),
    f("WeaponAttackType", 0x3a, Byte, 1, Value(0)),
    f("RangedTargetX", 0x68, Float, 4, Value(0)),
    f("RangedTargetY", 0x6c, Float, 4, Value(0)),
    f("RangedTargetZ", 0x70, Float, 4, Value(0)),
];

/// The DamageList: the saver writes the fifteen shorts (element id 0xdaee, SHORT
/// DamageValue); the loader reads every element the list has into + 2 i, unchecked (a
/// sixteenth lands on ).
pub const DAMAGE_LIST: &str = "DamageList";
pub const DAMAGE_VALUE: &str = "DamageValue";
pub const DAMAGE_ELEMENT: u32 = 0xdaee;
pub const DAMAGE_AT: usize = 0x1c;
pub const DAMAGE_SLOTS: usize = 15;

/// After the DamageList: four flags read as BYTEs into dwords, and the ammunition.
pub const ATTACK_TAIL: &[Field] = &[
    f("KillingBlow", 0x48, Byte, 4, Value(0)),
    f("CoupDeGrace", 0x4c, Byte, 4, Value(0)),
    f("CriticalThreat", 0x50, Byte, 4, Value(0)),
    f("AttackDeflected", 0x58, Byte, 4, Value(0)),
    f("AmmoItem", 0x74, Dword, 4, Value(0)),
];

pub const ATTACK_DEBUG_TEXT: &str = "AttackDebugText";
pub const DAMAGE_DEBUG_TEXT: &str = "DamageDebugText";

pub const ACTION_FIELDS: &[Field] = &[
    f("ActionTimer", 0, Int, 4, Value(0)),
    f("Animation", 4, Word, 2, Value(0)),
    f("AnimationTime", 8, Int, 4, Value(0)),
    f("NumAttacks", 0xc, Int, 4, Value(0)),
    f("ActionType", 0x10, Byte, 1, Value(0)),
    f("Target", 0x14, Dword, 4, Value(0)),
    f("Retargettable", 0x18, Byte, 4, Value(0)),
    f("InventorySlot", 0x1c, Dword, 4, Value(0)),
    f("TargetRepository", 0x20, Dword, 4, Value(0)),
];

impl RoundActionData {
    pub fn cleared() -> RoundActionData {
        RoundActionData::from_words(cleared_round_action())
    }

    /// An action from its 0x88 bytes as words (kept whole in `raw`).
    pub fn from_words(words: [u32; ROUND_ACTION_WORDS]) -> RoundActionData {
        RoundActionData {
            due: words[0] as i32,
            animation: words[1] as u16,
            duration: words[2] as i32,
            flag_c: words[3],
            kind: words[4] as u8,
            target: words[5],
            flag_18: words[6],
            spell: words[9],
            feat: words[0x5c / 4],
            extra: (words[0x74 / 4] != 0).then(|| [words[0x78 / 4], words[0x7c / 4], words[0x80 / 4]]),
            param_84: words[0x84 / 4],
            cast: None,
            raw: Some(Box::new(words)),
        }
    }

    pub fn words(&self) -> [u32; ROUND_ACTION_WORDS] {
        if let Some(raw) = &self.raw {
            return **raw;
        }
        let mut w = cleared_round_action();
        w[0] = self.due as u32;
        w[1] = (w[1] & !0xffff) | self.animation as u32;
        w[2] = self.duration as u32;
        w[3] = self.flag_c;
        w[4] = (w[4] & !0xff) | self.kind as u32;
        w[5] = self.target;
        w[6] = self.flag_18;
        w[9] = self.spell;
        w[0x5c / 4] = self.feat;
        if let Some(extra) = self.extra {
            w[0x74 / 4] = 1;
            w[0x78 / 4] = extra[0];
            w[0x7c / 4] = extra[1];
            w[0x80 / 4] = extra[2];
        }
        w[0x84 / 4] = self.param_84;
        w
    }

    /// A field of the action at its offset and width (`words`).
    pub fn field(&self, offset: usize, width: u8) -> u32 {
        let w = self.words();
        let word = w.get(offset / 4).copied().unwrap_or(0) >> (8 * (offset % 4));
        match width {
            1 => word & 0xff,
            2 => word & 0xffff,
            _ => word,
        }
    }

    /// CSWSCombatRoundAction::LoadData's store of `value` at the offset, `stored` bytes wide (the
    /// rest of the word kept).
    pub fn set_field(&mut self, offset: usize, stored: u8, value: u32) {
        let mut w = self.words();
        let i = offset / 4;
        let shift = 8 * (offset % 4);
        let mask: u32 = match stored {
            1 => 0xff,
            2 => 0xffff,
            _ => u32::MAX,
        };
        if let Some(word) = w.get_mut(i) {
            *word = (*word & !(mask << shift)) | ((value & mask) << shift);
        }
        let cast = self.cast.take();
        *self = RoundActionData::from_words(w);
        self.cast = cast;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SpellImpact {
    pub spell: u32,
    pub caster: u32,
    pub target: u32,
    pub item: u32,
    /// The target point's float bits.
    pub position: [u32; 3],
    pub script: Vec<u8>,
    pub area: u32,
    /// : not saved.
    pub field_28: u32,
    pub force_cost: u32,
}

impl SpellImpact {
    /// The record's fields but the script, in the saver's order, with their offsets.
    pub const FIELDS: [Field; 9] = [
        f("SpellId", 0, Int, 4, Value(0)),
        f("CasterId", 4, Dword, 4, Value(0)),
        f("TargetId", 8, Dword, 4, Value(0)),
        f("AreaId", 0x24, Dword, 4, Value(0)),
        f("ItemId", 0xc, Dword, 4, Value(0)),
        f("TargetPosX", 0x10, Float, 4, Value(0)),
        f("TargetPosY", 0x14, Float, 4, Value(0)),
        f("TargetPosZ", 0x18, Float, 4, Value(0)),
        f("FinalForceCost", 0x2c, Int, 4, Value(0)),
    ];
    /// The script string comes after ItemId (the saver's sixth write).
    pub const SCRIPT: &'static str = "Script";
    pub const SCRIPT_AFTER: usize = 5;

    pub fn get(&self, offset: usize) -> u32 {
        match offset {
            0 => self.spell,
            4 => self.caster,
            8 => self.target,
            0xc => self.item,
            0x10 => self.position[0],
            0x14 => self.position[1],
            0x18 => self.position[2],
            0x24 => self.area,
            0x28 => self.field_28,
            0x2c => self.force_cost,
            _ => 0,
        }
    }

    pub fn set(&mut self, offset: usize, value: u32) {
        match offset {
            0 => self.spell = value,
            4 => self.caster = value,
            8 => self.target = value,
            0xc => self.item = value,
            0x10 => self.position[0] = value,
            0x14 => self.position[1] = value,
            0x18 => self.position[2] = value,
            0x24 => self.area = value,
            0x28 => self.field_28 = value,
            0x2c => self.force_cost = value,
            _ => {}
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saver_and_loader_cover_the_same_round_fields() {
        // Every field the saver writes the loader reads, at the same offset and type; the
        // loader's order differs (the pause before Engaged/Master/MasterID).
        let loaded: Vec<Field> = ROUND_LOADED.iter().filter_map(|s| if let Step::Read(f) = s { Some(*f) } else { None }).collect();
        assert_eq!(loaded.len() + 1, ROUND_SAVED.len());
        for saved in &ROUND_SAVED[1..] {
            let l = loaded.iter().find(|l| l.label == saved.label).unwrap_or_else(|| panic!("{} not loaded", saved.label));
            assert_eq!((l.offset, l.kind, l.stored), (saved.offset, saved.kind, saved.stored), "{}", saved.label);
        }
        let zero_at = |o: usize| ROUND_LOADED.iter().position(|s| *s == Step::Zero(o)).unwrap();
        let read_at = |l: &str| ROUND_LOADED.iter().position(|s| matches!(s, Step::Read(f) if f.label == l)).unwrap();
        assert_eq!(zero_at(0xab4), read_at("PauseTimer") + 1);
        assert_eq!(zero_at(0xaf4), read_at("EffectAttacks") + 1);
        // `push 0x7f000000`: MasterID's default.
        assert_eq!(loaded.iter().find(|l| l.label == "MasterID").unwrap().default, Value(0x7f00_0000));
        for (label, stored) in [("CurrentAttack", 1), ("AttackGroup", 1), ("ParryActions", 1), ("AttackID", 2), ("RoundPaused", 4)] {
            assert_eq!(loaded.iter().find(|l| l.label == label).unwrap().stored, stored, "{label}");
        }
    }

    #[test]
    fn the_attack_record_is_expected() {
        let labels: Vec<&str> = ATTACK_HEAD.iter().chain(ATTACK_TAIL).map(|f| f.label).collect();
        assert_eq!(labels.len(), 22);
        assert_eq!(ATTACK_HEAD.iter().filter(|f| f.kind == Float).count(), 3);
        assert!(ATTACK_TAIL[..4].iter().all(|f| f.kind == Byte && f.stored == 4));
        assert_eq!(DAMAGE_AT + 2 * DAMAGE_SLOTS, 0x3a, "a sixteenth damage value lands on WeaponAttackType");
    }

    #[test]
    fn a_cleared_action_is_cleardatas() {
        let a = RoundActionData::cleared();
        assert_eq!((a.target, a.flag_18, a.field(0x20, 4), a.field(0x7c, 4)), (0x7f00_0000, 1, 0x7f00_0000, 4));
        assert_eq!(a.field(0x44, 4), 0x7f00_0000);
        let mut b = a.clone();
        b.set_field(0x10, 1, 6);
        b.set_field(4, 2, 0x12719);
        assert_eq!((b.kind, b.animation, b.field(4, 4)), (6, 0x2719, 0x2719));
        // The named fields of an action made without words come back in place.
        let c = RoundActionData { due: 3, kind: 1, target: 9, flag_18: 1, extra: Some([5, 6, 7]), ..RoundActionData::default() };
        let w = c.words();
        assert_eq!((w[0], w[4], w[5], w[6], w[0x1d], w[0x1e], w[0x20]), (3, 1, 9, 1, 1, 5, 7));
        assert_eq!(w[8], 0x7f00_0000, "TargetRepository is ClearData's");
    }

    #[test]
    fn the_spell_impact_record_is_in_the_savers_order() {
        let labels: Vec<&str> = SpellImpact::FIELDS.iter().map(|f| f.label).collect();
        assert_eq!(labels, ["SpellId", "CasterId", "TargetId", "AreaId", "ItemId", "TargetPosX", "TargetPosY", "TargetPosZ", "FinalForceCost"]);
        let mut s = SpellImpact::default();
        for f in SpellImpact::FIELDS {
            s.set(f.offset, f.offset as u32 + 1);
            assert_eq!(s.get(f.offset), f.offset as u32 + 1);
        }
    }
}
