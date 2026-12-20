//! Two of the effect starts UpdateEffectPtrs keeps
//! are not written: a new stats block holds the heap's leftovers there until UpdateEffectPtrs
//! first runs ([`NOT_WRITTEN`]); `RulesStats::new` answers 0.

use crate::creature::CreatureStats;
use crate::effects::EFFECT_PTRS;
use crate::stats::ClassSlot;

/// The stats' size (CSWSCreature's constructor allocates it).
pub const SIZE: usize = 0x1c8;
/// The class slots: two of 0x28 bytes from.
pub const CLASS_SLOTS: u16 = 0x90;
pub const CLASS_SLOT_SIZE: u16 = 0x28;
/// The constructor's `ret`.
pub const RET: u32 = 0x006a_49c3;

/// Every store of the constructor's own instructions into the stats: (the instruction, offset
/// width), in its order. is stored twice (0, then the creature) and the class count
/// three times (1, 2 around the second slot's setters, 1).
#[rustfmt::skip]
pub const STORES: [(u32, u16, u8); 112] = [
    (0x6a42be, 0x0024, 4), (0x6a43ae, 0x008d, 1), (0x6a43b8, 0x008c, 1), (0x6a43d6, 0x0054, 4), (0x6a43e0, 0x006c, 4), (0x6a43ea, 0x0070, 4),
    (0x6a43f4, 0x0074, 4), (0x6a43fe, 0x0064, 1), (0x6a4405, 0x0060, 4), (0x6a4415, 0x00e0, 2), (0x6a4432, 0x00ec, 1), (0x6a4454, 0x008d, 1),
    (0x6a4499, 0x008d, 1), (0x6a44a5, 0x0170, 2), (0x6a44af, 0x0178, 1), (0x6a44b9, 0x0179, 1), (0x6a44c3, 0x0118, 1), (0x6a44cd, 0x0068, 4),
    (0x6a44d9, 0x018a, 2), (0x6a44e6, 0x018c, 2), (0x6a44f3, 0x0024, 4), (0x6a44f9, 0x010c, 4), (0x6a4506, 0x0110, 4), (0x6a4513, 0x0114, 4),
    (0x6a4520, 0x0120, 1), (0x6a452a, 0x0124, 4), (0x6a4537, 0x00fc, 1), (0x6a4541, 0x00fd, 1), (0x6a454b, 0x0100, 1), (0x6a4555, 0x0101, 1),
    (0x6a455f, 0x0104, 1), (0x6a4569, 0x0105, 1), (0x6a4573, 0x00fe, 1), (0x6a457d, 0x00ff, 1), (0x6a4587, 0x0102, 1), (0x6a4591, 0x0103, 1),
    (0x6a459b, 0x00f9, 1), (0x6a45a5, 0x00fa, 1), (0x6a45af, 0x00fb, 1), (0x6a45b9, 0x0107, 1), (0x6a45c5, 0x013a, 2), (0x6a45d1, 0x013c, 2),
    (0x6a45dd, 0x013e, 2), (0x6a45e9, 0x0140, 2), (0x6a45f5, 0x0142, 2), (0x6a4601, 0x0144, 2), (0x6a460d, 0x0138, 2), (0x6a4619, 0x0148, 2),
    (0x6a4625, 0x014a, 2), (0x6a4631, 0x014c, 2), (0x6a463d, 0x0150, 2), (0x6a4649, 0x014e, 2), (0x6a4655, 0x0152, 2), (0x6a4661, 0x0154, 2),
    (0x6a466d, 0x0156, 2), (0x6a4679, 0x0158, 2), (0x6a4685, 0x015a, 2), (0x6a4691, 0x015c, 2), (0x6a469d, 0x015e, 2), (0x6a46a9, 0x0160, 2),
    (0x6a46b5, 0x0162, 2), (0x6a46c1, 0x0164, 2), (0x6a46cd, 0x0166, 2), (0x6a46d9, 0x0168, 2), (0x6a46e5, 0x016a, 2), (0x6a46ef, 0x0106, 1),
    (0x6a4731, 0x011c, 4), (0x6a473c, 0x0146, 2), (0x6a4746, 0x01a4, 4), (0x6a4755, 0x01ac, 4), (0x6a4760, 0x01a8, 4), (0x6a478b, 0x0174, 4),
    (0x6a47bb, 0x0128, 1), (0x6a47c5, 0x012a, 1), (0x6a47cf, 0x0129, 1), (0x6a47d9, 0x012b, 1), (0x6a47e3, 0x012c, 1), (0x6a47ed, 0x00ed, 1),
    (0x6a47f7, 0x00ee, 1), (0x6a4801, 0x00ef, 1), (0x6a480b, 0x00f0, 1), (0x6a4815, 0x00f1, 1), (0x6a481f, 0x00f2, 1), (0x6a4829, 0x00f3, 1),
    (0x6a4833, 0x00f4, 1), (0x6a483d, 0x00f5, 1), (0x6a4847, 0x00f6, 1), (0x6a4851, 0x00f7, 1), (0x6a485b, 0x00f8, 1), (0x6a4865, 0x01b0, 1),
    (0x6a486f, 0x01b1, 1), (0x6a4879, 0x01b2, 1), (0x6a489a, 0x0190, 1), (0x6a48a4, 0x0191, 1), (0x6a48ae, 0x0192, 1), (0x6a48b8, 0x0193, 1),
    (0x6a48c4, 0x0194, 2), (0x6a48ce, 0x0196, 1), (0x6a48d8, 0x0197, 1), (0x6a48e2, 0x019c, 4), (0x6a48ef, 0x0198, 1), (0x6a48f9, 0x01a0, 1),
    (0x6a4903, 0x01a1, 1), (0x6a490d, 0x0078, 4), (0x6a491d, 0x0084, 4), (0x6a4928, 0x0088, 4), (0x6a496b, 0x0134, 4), (0x6a4976, 0x012e, 2),
    (0x6a4982, 0x0130, 2), (0x6a498e, 0x0132, 2), (0x6a499a, 0x01bc, 4), (0x6a49a5, 0x01c0, 4),
];

pub const POINTERS: [u16; 4] = [0x24, 0x11c, 0x134, 0x174];

pub const CONSTRUCTED: [(u16, u8, u32); 9] = [(0x70, 4, 0), (0x74, 4, 0), (0x10c, 4, 0), (0x110, 4, 0x14), (0x114, 4, 0), (0x118, 1, 0), (0x138, 2, 0), (0x1bc, 4, 0), (0x1c0, 4, 0)];

pub const SLOT_CONSTRUCTED: [(u8, u8, u32); 5] = [(0x18, 1, 0), (0x1e, 1, 0), (0x1f, 1, 0), (0x20, 1, 1), (0x24, 4, 0)];

/// The effect starts (EFFECT_PTRS') the constructor doesn't write.
pub const NOT_WRITTEN: [u16; 2] = [0x16c, 0x16e];

/// The ability scores' offsets in `CreatureStats::abilities`' order (Str, Dex, Int, Wis, Con, Cha);
/// each one's modifier is the next byte.
pub const ABILITY_SCORES: [u16; 6] = [0xed, 0xef, 0xf3, 0xf5, 0xf1, 0xf7];
/// The modifiers' offsets in `RulesStats::ability_modifiers`' order (STR, DEX, CON, INT, WIS, CHA).
pub const ABILITY_MODIFIERS: [u16; 6] = [0xee, 0xf0, 0xf2, 0xf4, 0xf6, 0xf8];

/// A value cut to a store's width.
fn cut(v: u32, width: u8) -> u32 {
    match width {
        1 => v & 0xff,
        2 => v & 0xffff,
        _ => v,
    }
}

impl CreatureStats {
    /// The value tsl-world holds at a stats offset one of the constructor's stores writes (but the
    /// pointers): its named field's (cut to `width`), else CONSTRUCTED's. None for any other
    /// offset.
    pub fn field(&self, offset: u16, width: u8) -> Option<u32> {
        self.named_field(offset).or_else(|| CONSTRUCTED.iter().find(|c| c.0 == offset).map(|c| c.2)).map(|v| cut(v, width))
    }

    /// The named field at a stored offset (None: CONSTRUCTED's, a pointer's, or not stored).
    pub fn named_field(&self, offset: u16) -> Option<u32> {
        let r = &self.rules;
        if let Some(i) = ABILITY_SCORES.iter().position(|&a| a == offset) {
            return Some(self.abilities[i] as u32);
        }
        if let Some(i) = ABILITY_MODIFIERS.iter().position(|&a| a == offset) {
            return Some(r.ability_modifiers[i] as u8 as u32);
        }
        if let Some(i) = EFFECT_PTRS.iter().position(|p| p.1 == offset as usize) {
            return Some(r.effect_ptrs[i] as u32);
        }
        let speeds = self.speeds.unwrap_or_default();
        Some(match offset {
            0x54 => self.interruptable,
            0x60 => self.age,
            0x64 => self.gender as u32,
            0x68 => self.experience,
            0x6c => self.is_pc,
            0x78 => self.faction,
            0x84 => self.blind_spot,
            0x88 => self.challenge_rating,
            0x8c => self.starting_package as u32,
            0x8d => r.class_count as u32,
            0xe0 => self.race as u32,
            0xec => self.subrace_index as u32,
            0xf9 => self.natural_ac as u32,
            0xfa..=0x105 => r.ac_parts[(offset - 0xfa) as usize] as u8 as u32,
            0x106 => r.fixed_attack_bonus as u32,
            0x107 => r.enemy_attack_bonus as u8 as u32,
            0x120 => self.fury_damage_bonus as u32,
            0x124 => r.fury_rank,
            0x128..=0x12c => r.combat_info[(offset - 0x128) as usize] as u32,
            0x12e => self.force_points as u32,
            0x130 => r.current_force_points as u16 as u32,
            0x132 => r.force_points_bonus as u32,
            0x146 => self.ai_state as u32,
            0x170 => r.skill_points as u32,
            0x178 | 0x179 => r.armor_check[(offset - 0x178) as usize] as u8 as u32,
            0x18a => self.good_evil as u32,
            0x18c => self.base_alignment as u32,
            0x190..=0x193 => self.colors[(offset - 0x190) as usize] as u32,
            0x194 => self.appearance_type as u32,
            0x196 => self.phenotype as u32,
            0x197 => self.head as u32,
            0x198 => self.duplicating_head as u32,
            0x19c => self.use_backup_head,
            0x1a0 | 0x1a1 => self.head_extra[(offset - 0x1a0) as usize] as u32,
            // The creaturespeed.2da row (SetMovementRate's; the rate as read until it's worked
            // out) and its two speeds (0 until then).
            0x1a4 => self.speeds.map_or(self.movement_rate, |s| s.row as u32),
            0x1a8 => speeds.run,
            0x1ac => speeds.walk,
            0x1b0 => self.fort_bonus as u32,
            0x1b1 => self.will_bonus as u32,
            0x1b2 => self.ref_bonus as u32,
            _ => return None,
        })
    }
}

pub fn slot_field(slot: &ClassSlot, offset: u8) -> Option<u32> {
    Some(match offset {
        0x04 => slot.known[0].len() as u32,
        0x10 => slot.known[1].len() as u32,
        0x19 => slot.spell_uses as u32,
        0x1a => slot.spell_slots as u32,
        0x1b => slot.class as u32,
        0x1c => slot.level as u32,
        0x1d => slot.drained as u32,
        _ => return SLOT_CONSTRUCTED.iter().find(|c| c.0 == offset).map(|c| c.2),
    })
}
