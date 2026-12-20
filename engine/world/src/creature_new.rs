//! What it stores that no named field of `Creature` holds is in [`CONSTRUCTED`] (the constants)
//! and [`Construction`] (what it took from the server: the `rand` draws, the world time, where
//! SetFadeOutTime put the fade). Those fields are read and written with [`Creature::field`] and
//! [`Creature::set_field`] over the store the combat code already keeps them in (the round's
//! `creature_fields`, offset-keyed): a field nothing has written answers the constructor's value.
//! The DLL's `creature_new = shadow` compares every one of them with a creature the game has just
//! built (legacy-hook/src/creature_new.rs).

use crate::creature::{AppearanceBlock, Creature, CreatureStats, Perceived};
use crate::loc::{Loc, Talk};
use crate::object::{Object, ObjectId};
use crate::round::CombatRound;
use crate::tables::RuleTables;

/// CSWSCreatureStats' constructor: what `CreatureStats::new` holds at each offset
/// it stores.
pub mod stats;
/// CSWSCreature's destructor: `Creature::destruct` over a `Destruct` world.
pub mod destruct;

/// CSWSCreature's size (the constructor's callers allocate it).
pub const SIZE: usize = 0x1220;
/// The dispatch table the constructor stores at +0.
pub const VTABLE: u32 = 0x0099_4f5c;
/// What the constructor sets every script to.
pub const DEFAULT_SCRIPT: &[u8] = b"default";
/// SetAnimation's READY (10000), what the constructor's SetAnimation(PAUSE) stores.
pub const READY: u32 = 10000;
/// OBJECT_INVALID.
const INVALID: u32 = 0x7f00_0000;

/// The activity word and the held activities (SetActivity leaves an activity
/// whose bits are all held, ClearActivities skips one held).
pub const ACTIVITIES: u16 = 0x1120;
pub const HELD_ACTIVITIES: u16 = 0x1124;
pub const DETECT_MODE: u16 = 0x510;
pub const STEALTH_MODE: u16 = 0x511;
pub const STEALTH_EXTRA: u16 = 0x11e4;
/// The activities: stealth, detect, talking (bit 2:
/// StopDialog when it ends), and the two groups SetActivity clears before it sets one of theirs.
pub const STEALTH: u32 = 1;
pub const DETECT: u32 = 2;
pub const TALKING: u32 = 4;
pub const GROUP_F8: u32 = 0xf8;
pub const GROUP_3F00: u32 = 0x3f00;
/// The bits ClearActivities walks, in its order (bit 1, the detect mode, is not one of them).
pub const CLEARED: [u32; 13] = [1, 4, 8, 0x10, 0x20, 0x40, 0x80, 0x100, 0x200, 0x400, 0x800, 0x1000, 0x2000];
/// : the object the creature keeps facing (GetLockOrientationToObject).
pub const LOCK_ORIENTATION: u16 = 0x104c;
pub const SPEED_FACTOR: u16 = 0x112c;
pub const ACTION_BYTE: u16 = 0x1116;

#[rustfmt::skip]
pub const CONSTRUCTED: &[(u32, u16, u8, u32)] = &[
    (0x561f86, 0x0000, 4, VTABLE), // the vtable
    (0x561fe7, 0x0354, 4, 0), // a vector, 0.0
    (0x561fee, 0x0358, 4, 0),
    (0x561ff6, 0x035c, 4, 0),
    (0x562074, 0x0558, 4, 0), // a vector, 0.0
    (0x56207b, 0x055c, 4, 0),
    (0x562083, 0x0560, 4, 0),
    (0x5620de, 0x1208, 4, 0), // a vector, 0.0
    (0x5620e5, 0x120c, 4, 0),
    (0x5620ed, 0x1210, 4, 0),
    (0x562104, 0x1214, 4, 0), // a vector, 0.0
    (0x56210b, 0x1218, 4, 0),
    (0x562113, 0x121c, 4, 0),
    (0x56211c, 0x11c0, 4, 0xffff_ffff),
    (0x56213c, 0x11fc, 4, 0), // a puppet in the party
    (0x5622d3, 0x0520, 4, 0), // in combat
    (0x562366, 0x03a0, 4, 0),
    (0x562376, 0x03a4, 4, 0),
    (0x562463, 0x1174, 4, INVALID), // the appearance block's four object ids (after its memset)
    (0x562473, 0x1178, 4, INVALID),
    (0x562483, 0x117c, 4, INVALID),
    (0x562493, 0x1180, 4, INVALID),
    (0x5624d2, 0x104c, 4, INVALID), // the object it keeps facing
    (0x5624de, 0x01ec, 4, 0),
    (0x5624f0, 0x0268, 2, 0),
    (0x5624ff, 0x1158, 2, 0),
    (0x56250e, 0x115a, 2, 0),
    (0x562520, 0x115c, 4, INVALID),
    (0x56252c, 0x1120, 4, 0), // the activities
    (0x56253c, 0x1124, 4, 0), // the held activities
    (0x56254c, 0x113c, 4, 0),
    (0x56256c, 0x1138, 4, 0),
    (0x56257e, 0x1130, 4, 0x3f80_0000), // 1.0
    (0x5625ba, 0x03b4, 4, 0),
    (0x5625ca, 0x03b8, 4, 0),
    (0x5625da, 0x03a8, 4, 0),
    (0x5625ea, 0x03ac, 4, 0),
    (0x56260a, 0x0510, 1, 0), // the detect mode (SetActivity(2, 1, 0) then turns it on)
    (0x562617, 0x0511, 1, 0), // the stealth mode
    (0x562624, 0x0518, 1, 0),
    (0x562631, 0x0512, 1, 0),
    (0x56263e, 0x0513, 1, 0),
    (0x56264b, 0x0524, 4, 0),
    (0x56265b, 0x0528, 4, 0),
    (0x56266b, 0x03e0, 4, 0),
    (0x56267b, 0x03e4, 4, 0),
    (0x56268b, 0x0519, 1, 0),
    (0x562698, 0x051c, 4, 1), // not in the party (tsl-combat's NOT_PARTY)
    (0x5626a8, 0x0350, 4, INVALID),
    (0x5626cf, 0x0354, 4, 0), // again
    (0x5626d4, 0x0358, 4, 0), // again
    (0x5626da, 0x035c, 4, 0), // again
    (0x5626e3, 0x0360, 4, 1),
    (0x562703, 0x111c, 1, 0),
    (0x562710, 0x1116, 1, 0), // ActionManager's byte
    (0x56271d, 0x1118, 4, INVALID),
    (0x562732, 0x0084, 2, 0xffff),
    (0x56273f, 0x0088, 4, INVALID), // the object it faces (tsl-combat's FACING_OBJECT)
    (0x562796, 0x1144, 4, 0),
    (0x5627a6, 0x1148, 4, INVALID), // the encounter that spawned it
    (0x5627ef, 0x03c8, 4, 0),
    (0x5627ff, 0x03cc, 4, 0),
    (0x56280f, 0x0570, 4, 0xbb8), // the combat script timer (3000)
    (0x56281f, 0x0574, 4, 0x3e8), // 1000
    (0x56282f, 0x0578, 4, 0),
    (0x56283f, 0x057c, 4, 0),
    (0x56284f, 0x0174, 4, 0xffff_ffff),
    (0x56289e, 0x0fe8, 2, 0),
    (0x562925, 0x110c, 1, 0xff),
    (0x562942, 0x0534, 4, 1),
    (0x562952, 0x0530, 4, 1),
    (0x56298a, 0x0544, 4, 0), // 0.0
    (0x562998, 0x0540, 4, 0), // 0.0
    (0x5629a4, 0x0514, 4, INVALID),
    (0x5629b4, 0x1078, 4, 0),
    (0x5629c4, 0x107c, 4, 0),
    (0x5629d4, 0x1080, 4, 0),
    (0x5629e4, 0x1084, 4, 0),
    (0x5629f4, 0x108c, 4, 0),
    (0x562a04, 0x1088, 4, 0),
    (0x562a14, 0x1090, 4, 0),
    (0x562a24, 0x1094, 4, 0),
    (0x562a34, 0x1098, 4, 0),
    (0x562a44, 0x10b0, 4, 0),
    (0x562a54, 0x03bc, 4, 0),
    (0x562a64, 0x03c0, 4, 0),
    (0x562b12, 0x03c4, 4, 0),
    (0x562b22, 0x03d8, 4, 0),
    (0x562b32, 0x109c, 4, 0),
    (0x562b42, 0x10a0, 4, 0),
    (0x562b52, 0x10a4, 4, 0),
    (0x562b62, 0x10a8, 4, 0),
    (0x562b72, 0x0548, 4, INVALID), // the attack target
    (0x562b82, 0x054c, 4, INVALID),
    (0x562b92, 0x0550, 4, INVALID), // the last attack target
    (0x562ba2, 0x0554, 4, INVALID),
    (0x562bca, 0x0558, 4, 0), // again
    (0x562bcf, 0x055c, 4, 0), // again
    (0x562bd5, 0x0560, 4, 0), // again
    (0x562bde, 0x0568, 4, INVALID),
    (0x562bee, 0x056c, 4, INVALID),
    (0x562bfe, 0x0564, 4, INVALID),
    (0x562c0e, 0x0580, 4, INVALID),
    (0x562c1e, 0x0584, 4, 0xffff_ffff),
    (0x562c2e, 0x0588, 4, 0xffff_ffff),
    (0x562c3e, 0x058c, 4, 0xffff_ffff),
    (0x562c4e, 0x0590, 4, 0xffff_ffff),
    (0x562c5e, 0x0594, 4, 0),
    (0x562c6e, 0x0598, 4, 0),
    (0x562c7e, 0x05a4, 4, 0),
    (0x562c8e, 0x05a8, 4, 0xffff_ffff),
    (0x562c9e, 0x05ac, 4, INVALID),
    (0x562ccb, 0x1038, 4, 0),
    (0x562cdb, 0x1034, 4, INVALID),
    (0x562ceb, 0x052c, 4, 0),
    (0x562cfb, 0x1068, 4, 0),
    (0x562d0b, 0x10e0, 4, 0),
    (0x562d5d, 0x1044, 4, 0),
    (0x562d6d, 0x1048, 4, 0),
    (0x562d7d, 0x10e8, 4, 0), // the PC flag ("dies at -10")
    (0x562d8d, 0x1050, 4, 0xffff_ffff),
    (0x562d9d, 0x1054, 1, 0xff),
    (0x562daa, 0x1055, 1, 0),
    (0x562db7, 0x114c, 4, 0),
    (0x562dc7, 0x1070, 4, 0xffff_ffff),
    (0x562dd7, 0x106c, 4, 0),
    (0x562de7, 0x1064, 4, INVALID),
    (0x562df7, 0x03b0, 4, INVALID),
    (0x562e07, 0x1074, 4, 0),
    (0x562e33, 0x1160, 4, 0),
    (0x562e43, 0x1168, 4, 0),
    (0x562e53, 0x1164, 4, 1),
    (0x562e95, 0x10f0, 4, 0),
    (0x562ec4, 0x03dc, 4, 0),
    (0x562ee4, 0x0388, 4, 0),
    (0x562f01, 0x10ac, 4, 0),
    (0x562f11, 0x119c, 4, 0),
    (0x562f21, 0x11a0, 4, 0),
    (0x562f41, 0x11b0, 4, 0xffff_ffff),
    (0x562f51, 0x11a8, 4, 0),
    (0x562f61, 0x11a4, 4, 0),
    (0x562f93, 0x11b4, 4, 0), // 0.0
    (0x562fa1, 0x11b8, 4, 0), // 0.0
    (0x562fbd, 0x11bc, 4, 0),
    (0x562fcd, 0x11c8, 4, 0),
    (0x562fdd, 0x11cc, 4, 0),
    (0x56300e, 0x11d0, 4, 0),
    (0x56301e, 0x11d4, 4, 0),
    (0x56302e, 0x11d8, 4, 0),
    (0x563044, 0x11dc, 4, 0x4214_0000), // 37.0
    (0x563050, 0x11e0, 4, 0), // ReadItemsFromGff's misfit flag
    (0x563060, 0x11e4, 4, 0), // the stealth mode's argument
    (0x563070, 0x11e8, 1, 0), // the combat state byte
    (0x56307d, 0x11ec, 4, 0), // appearance.2da's DisableInjuredAnim
    (0x56308d, 0x11f0, 4, 0),
    (0x5630ad, 0x10b4, 4, 0),
    (0x5630bd, 0x10b8, 4, 0),
    (0x5630dd, 0x1204, 4, 0),
    (0x563105, 0x1208, 4, 0), // again
    (0x56310a, 0x120c, 4, 0), // again
    (0x563110, 0x1210, 4, 0), // again
    (0x563131, 0x1214, 4, 0), // again
    (0x563136, 0x1218, 4, 0), // again
    (0x56313c, 0x121c, 4, 0), // again
];

#[rustfmt::skip]
pub const BY_CALLS: &[(u32, u16, u8, u32)] = &[
    (0x561fcb, 0x02e0, 4, 0), (0x561fcb, 0x02e4, 4, 0), (0x561fcb, 0x02e8, 4, 0), (0x561fcb, 0x02ec, 4, 0),
    (0x561fcb, 0x02f0, 4, 0), (0x561fcb, 0x02f4, 4, 0), (0x561fcb, 0x02f8, 4, 0), (0x561fcb, 0x02fc, 4, 0),
    (0x561fcb, 0x0300, 4, 0), (0x561fcb, 0x0304, 4, 0), (0x561fcb, 0x0308, 4, 0), (0x561fcb, 0x030c, 4, 0),
    (0x561fcb, 0x0310, 4, 0), (0x561fcb, 0x0314, 4, 0), (0x561fcb, 0x0318, 4, 0), (0x561fcb, 0x031c, 4, 0),
    (0x561fcb, 0x0320, 4, 0), (0x561fcb, 0x0324, 4, 0), (0x561fcb, 0x0328, 4, 0), (0x561fcb, 0x032c, 4, 0),
    (0x561fcb, 0x0330, 4, 0), (0x561fcb, 0x0334, 4, 0), (0x561fcb, 0x0338, 4, 0), (0x561fcb, 0x033c, 4, 0),
    (0x561fcb, 0x0340, 4, 0), (0x561fcb, 0x0344, 4, 0), (0x561fcb, 0x0348, 4, 0), (0x561fcb, 0x034c, 4, 0),
    (0x562007, 0x0364, 4, 0), (0x562007, 0x0368, 4, 0), (0x562007, 0x036c, 4, 0),
    (0x56201e, 0x0370, 4, 0), (0x56201e, 0x0374, 4, 0), (0x56201e, 0x0378, 4, 0),
    (0x562057, 0x0508, 4, 0), (0x562057, 0x050c, 4, 0),
    (0x562094, 0x0ffc, 4, 0), (0x562094, 0x1000, 4, 0), (0x562094, 0x1004, 4, 0),
    (0x5620c2, 0x1058, 4, 0), (0x5620c2, 0x105c, 4, 0), (0x5620c2, 0x1060, 4, 0),
    (0x562455, 0x118f, 1, 0), (0x562455, 0x1195, 1, 0), (0x562455, 0x1196, 1, 0), (0x562455, 0x1197, 1, 0),
    (0x562aff, 0x10bc, 4, 0), (0x562aff, 0x10c0, 4, 0), (0x562aff, 0x10c4, 4, 0), (0x562aff, 0x10c8, 4, 0),
    (0x562aff, 0x10cc, 4, 0), (0x562aff, 0x10d0, 4, 0), (0x562aff, 0x10d4, 4, 0), (0x562aff, 0x10d8, 4, 0),
];

pub const RECORDS: usize = 0x3e8;
pub const RECORD_SIZE: usize = 0x1c;
pub const RECORD: [(u8, u8, u32); 8] = [(0, 2, 0xffff), (2, 2, 0xffff), (4, 2, 0xffff), (8, 4, 0xffff_ffff), (0xc, 4, 0), (0x10, 4, 0), (0x14, 4, 0), (0x18, 4, INVALID)];

/// The constructor's stores into fields `Creature` names, or into memory it doesn't hold:
/// (offset, width, where). The DLL's check reads these through `live`'s fields.
pub const NAMED: &[(u16, u16, &str)] = &[
    (0x0110, 4, "the creature itself (a pointer)"),
    (0x0270, 0x70, "scripts"),
    (0x0380, 4, "the CPathfindInformation"),
    (0x0384, 4, "effect_fields.combat_dirty"),
    (0x038c, 4, "creation_script_fired"),
    (0x0390, 8, "effect_fields.state_flags"),
    (0x03e8, 0x118, "RECORDS"),
    (0x0500, 4, "follow_info"),
    (0x0504, 1, "ambient_animation"),
    (0x0538, 4, "disarmable"),
    (0x053c, 4, "creature_size"),
    (0x0fd0, 0x18, "effect_fields.silenced, hasted, slowed, assured_hit, deflection_has_amount, assured_deflection"),
    (0x0fec, 8, "effect_fields.flag_53, flag_59"),
    (0x0ff4, 2, "effect_fields.vision, held"),
    (0x0ff8, 4, "effect_fields.effect_spell_id"),
    (0x101c, 8, "primary_range, secondary_range"),
    (0x1028, 0xc, "perception"),
    (0x10dc, 4, "combat_round (a pointer)"),
    (0x10e4, 4, "gold"),
    (0x10ec, 3, "sound_set, body_bag"),
    (0x10f4, 0x10, "effect_fields.poisoned, diseased, poison_effect"),
    (0x1104, 8, "item_component, chemicals"),
    (0x1110, 4, "current_form"),
    (0x1114, 2, "effect_fields.ai_state"),
    (0x1128, 8, "effect_fields.lightsaber_throw, movement_rate"),
    (0x1134, 1, "effect_fields.byte_58"),
    (0x1150, 8, "equipment, inventory (pointers)"),
    (0x116c, 6, "is_disguised, disguise_appearance"),
    (0x1184, 0xb, "appearance: type, phenotype, gender, colors, head, head_extra"),
    (0x1190, 5, "appearance.use_backup_head, duplicating_head"),
    (0x1198, 4, "stats (a pointer)"),
    (0x11ac, 4, "party_member"),
    (0x11c4, 4, "effect_fields.flag_98"),
    (0x11f4, 8, "bonus_force_points, assigned_pup"),
    (0x1200, 4, "player_created"),
    (0x026a, 1, "ignore_cre_path"),
    (0x026c, 4, "joining_xp"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Construction {
    pub timers: [u32; 2],
    pub bytes: [u8; 4],
    pub percents: [u32; 2],
    pub created: [u32; 2],
    /// CSWSObject.
    pub fade_out: u32,
}

impl Construction {
    /// The constructor's value of a field it drew or read: None for one it didn't.
    pub fn field(&self, offset: u16) -> Option<u32> {
        Some(match offset {
            0x398 => self.timers[0],
            0x39c => self.timers[1],
            0x1024..=0x1027 => self.bytes[(offset - 0x1024) as usize] as u32,
            0x3d0 => self.percents[0],
            0x3d4 => self.percents[1],
            0xac => self.created[0],
            0xb0 => self.created[1],
            0x238 => self.fade_out,
            _ => return None,
        })
    }
}

/// The constant the constructor leaves at `offset` (a field starting there or inside one, cut
/// to `width`): its stores, its calls', the ten records'; None for an offset it doesn't write
/// itself (or one a named field holds).
pub fn constructed(offset: u16, width: u8) -> Option<u32> {
    if let Some(d) = (offset as usize).checked_sub(RECORDS).filter(|d| *d < 10 * RECORD_SIZE) {
        let r = (d % RECORD_SIZE) as u16;
        return RECORD.iter().find_map(|&(at, w, v)| cut(at as u16, w, v, r, width));
    }
    CONSTRUCTED.iter().chain(BY_CALLS).rev().find_map(|&(_, at, w, v)| cut(at, w, v, offset, width))
}

/// The part of a stored field (at `at`, `w` bytes, value `v`) at `pos`, cut to `width`: None
/// when `pos` isn't in it.
fn cut(at: u16, w: u8, v: u32, pos: u16, width: u8) -> Option<u32> {
    if pos < at || pos as u32 >= at as u32 + w as u32 {
        return None;
    }
    let shift = 8 * (pos - at) as u32;
    let v = if shift >= 32 { 0 } else { v >> shift };
    Some(match width.min(w - (pos - at) as u8) {
        1 => v & 0xff,
        2 => v & 0xffff,
        _ => v,
    })
}

/// The game functions SetActivity calls (none of them this file's).
pub trait ActivityCalls {
    fn stealth_mode(&mut self, c: &mut Creature, on: u8, extra: u32);
    fn detect_mode(&mut self, c: &mut Creature, on: u8);
    /// CSWSObject::StopDialog.
    fn stop_dialog(&mut self, c: &mut Creature);
}

/// and own stores (the byte when it changes, the stealth mode's
/// argument) without what they call then: removes and applies the stealth effects
/// (srv-cre-creature-area's; nothing on a creature with no effects and the stealth mode off, as
/// the constructor's is). StopDialog isn't run either. Each call it would have made is counted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModeFields {
    /// runs (one per mode that changed).
    pub effect_updates: u32,
    /// StopDialog's.
    pub dialogs_stopped: u32,
}

impl ActivityCalls for ModeFields {
    fn stealth_mode(&mut self, c: &mut Creature, on: u8, extra: u32) {
        if on as u32 != c.field(STEALTH_MODE, 1) {
            c.set_field(STEALTH_MODE, 1, on as u32);
            c.set_field(STEALTH_EXTRA, 4, extra);
            self.effect_updates += 1;
        }
    }
    fn detect_mode(&mut self, c: &mut Creature, on: u8) {
        if on as u32 != c.field(DETECT_MODE, 1) {
            c.set_field(DETECT_MODE, 1, on as u32);
            self.effect_updates += 1;
        }
    }
    fn stop_dialog(&mut self, _: &mut Creature) {
        self.dialogs_stopped += 1;
    }
}

/// What the constructor asks of the server, and SetActivity's calls.
pub trait Construct: ActivityCalls {
    /// `_rand`: 0 to 0x7fff.
    fn rand(&mut self) -> i32;
    /// GetWorldTimer->GetWorldTime(&day, &time).
    fn world_time(&mut self) -> (u32, u32);
    /// CServerAIMaster::AddObject(creature, 0).
    fn add_object(&mut self, id: ObjectId);
    /// SetFadeOutTime's lookup: the player's client (GetClientObjectByObjectId of the player's
    /// creature) has an entry whose is the object, which takes the fade instead.
    fn client_holds_fade(&mut self, id: ObjectId) -> bool;
}

/// A creature built without a server (the loaders' tests, the viewer's own character): `rand`
/// answers 0, the clock is at day 0, time 0, no player's client holds a fade, and SetActivity's
/// calls are `ModeFields`' stores. tsl-sim's server builds with its own rand seed and clock.
#[derive(Clone, Debug, Default)]
pub struct NoServer {
    pub modes: ModeFields,
}

impl ActivityCalls for NoServer {
    fn stealth_mode(&mut self, c: &mut Creature, on: u8, extra: u32) {
        self.modes.stealth_mode(c, on, extra);
    }
    fn detect_mode(&mut self, c: &mut Creature, on: u8) {
        self.modes.detect_mode(c, on);
    }
    fn stop_dialog(&mut self, c: &mut Creature) {
        self.modes.stop_dialog(c);
    }
}

impl Construct for NoServer {
    fn rand(&mut self) -> i32 {
        0
    }
    fn world_time(&mut self) -> (u32, u32) {
        (0, 0)
    }
    fn add_object(&mut self, _: ObjectId) {}
    fn client_holds_fade(&mut self, _: ObjectId) -> bool {
        false
    }
}

/// The calls ActionManager makes (none of them this file's).
pub trait ActionManagerCalls {
    /// CServerExoApp::GetClientObjectByObjectId(id) isn't null (a player plays the creature).
    fn played(&mut self, id: ObjectId) -> bool;
    /// CSWSCreature::ComputeAIState.
    fn compute_ai_state(&mut self, c: &mut Creature);
    /// CSWSObject::ClearAllActions(1).
    fn clear_all_actions(&mut self, c: &mut Creature);
}

/// The calls SetId makes.
pub trait VisibleList {
    /// CSWSCreature::AddToVisibleList(id, 1, 1, 0, 0): an entry for an id not listed
    /// (seen and heard), appended.
    fn add_to_visible_list(&mut self, c: &mut Creature, id: u32);
    /// CSWSCreature::RemoveFromVisibleList(id): every entry for the id, from the last.
    fn remove_from_visible_list(&mut self, c: &mut Creature, id: u32);
}

/// AddToVisibleList's and RemoveFromVisibleList's own work on the list (CheckVisibleList by id;
/// the flags' bits 5-7, the heap's in the game, are 0 here).
pub struct VisibleListFields;

impl VisibleList for VisibleListFields {
    fn add_to_visible_list(&mut self, c: &mut Creature, id: u32) {
        if !c.perception.iter().any(|p| p.id == id) {
            c.perception.push(Perceived { id, flags: 3 });
        }
    }
    fn remove_from_visible_list(&mut self, c: &mut Creature, id: u32) {
        for i in (0..c.perception.len()).rev() {
            if c.perception[i].id == id {
                c.perception.remove(i);
            }
        }
    }
}

impl Creature {
    pub fn construct(id: ObjectId, s: &mut dyn Construct) -> Creature {
        // CSWSObject::CSWSObject(5, id, 0): `Object::new` and the flags it sets (commandable,
        // destroyable, raiseable, reorienting, MultiplierSet 3).
        let mut c = Creature {
            object: Object::new(id),
            stats: CreatureStats::new(),
            appearance: AppearanceBlock::default(),
            commandable: 1,
            is_destroyable: 1,
            is_raiseable: 1,
            dead_selectable: 0,
            listening: 0,
            expressions: Vec::new(),
            party_interact: 0,
            not_reorienting: 1,
            hologram: 0,
            multiplier_set: 3,
            pc_level_at_spawn: 0,
            will_not_render: 0,
            stealth_mode: 0,
            confused: 0,
            force_always_update: 0,
            ignore_cre_path: 0,
            scripts: Default::default(),
            creation_script_fired: 0,
            disarmable: 0,
            creature_size: 0,
            primary_range: 0,
            secondary_range: 0,
            gold: 0,
            sound_set: 0,
            body_bag: 0,
            item_component: 0,
            chemicals: 0,
            current_form: 0,
            is_disguised: 0,
            disguise_appearance: 0,
            party_member: 0,
            bonus_force_points: 0,
            current_hit_points_read: 0,
            assigned_pup: 0,
            player_created: 0,
            joining_xp: 0,
            equipment: Vec::new(),
            inventory: Vec::new(),
            ranges_pending: false,
            stats_error: 0,
            effects: Vec::new(),
            effect_fields: crate::effects::EffectFields::default(),
            combat_round: CombatRound::default(),
            perception: Vec::new(),
            ambient_animation: 0,
            rules_pending: false,
            construction: Construction { timers: [0; 2], bytes: [0; 4], percents: [0; 2], created: [0; 2], fade_out: 0 },
            follow_info: None,
        };
        c.assigned_pup = u32::MAX;
        c.party_member = 0;
        c.sound_set = 0xffff;
        s.add_object(id);
        c.ambient_animation = 0;
        // SetAnimation(PAUSE): READY for an ambient state of 0 out of combat; no client creature
        // yet, so the dirty flag 0 (CSWSObject::SetDirtyFlag) before the animation.
        c.object.set_animation(READY);
        for script in &mut c.scripts {
            *script = DEFAULT_SCRIPT.to_vec();
        }
        c.construction.timers[0] = (s.rand() % 0x4b0 + 3000) as u32;
        c.construction.timers[1] = (s.rand() % 400 + 300) as u32;
        // The CSWInventory (`equipment`) and CItemRepository (`inventory`, owned by the id); the
        // appearance block's 0x24 bytes cleared, then its head 1, UseBackupHead 0 and
        // DuplicatingHead 0xff.
        c.appearance = AppearanceBlock { head: 1, use_backup_head: 0, duplicating_head: 0xff, ..AppearanceBlock::default() };
        // : `effect_fields.movement_rate` (EffectFields' default, 1.0).
        c.disarmable = 1;
        c.creation_script_fired = 0;
        let (day, time) = s.world_time();
        c.construction.created = [day, time];
        // AddToVisibleList(id, 1, 1, 0, 0) on its own empty list.
        c.perception.push(Perceived { id: id.0, flags: 3 });
        c.current_form = 0;
        c.creature_size = 0;
        for i in [1, 0, 2, 3] {
            c.construction.bytes[i] = (s.rand() % 10 + 1) as u8;
        }
        c.gold = 0;
        c.item_component = 0;
        c.chemicals = 0;
        c.secondary_range = 0;
        c.primary_range = 0;
        c.construction.percents[0] = (s.rand() % 100) as u32;
        c.construction.percents[1] = (s.rand() % 100) as u32;
        c.is_disguised = 0;
        c.disguise_appearance = 0;
        c.body_bag = 0;
        c.follow_info = None;
        // SetFadeOutTime(8000).
        c.construction.fade_out = if s.client_holds_fade(id) { 0 } else { 8000 };
        c.set_activity(s, DETECT, 1, 0);
        c.joining_xp = 0;
        c.bonus_force_points = 0;
        c.player_created = 0;
        c.ignore_cre_path = 0;
        c
    }

    /// A field of the creature no named field holds (`CONSTRUCTED`'s, `Construction`'s or one
    /// the combat code keeps): what was last written, else the constructor's value (0 for an
    /// offset it doesn't write). `width` 1, 2 or 4.
    pub fn field(&self, offset: u16, width: u8) -> u32 {
        let v = match self.combat_round.creature_fields.iter().find(|f| f.0 == offset) {
            Some(f) => f.1,
            None => self.construction.field(offset).or_else(|| constructed(offset, width)).unwrap_or(0),
        };
        match width {
            1 => v & 0xff,
            2 => v & 0xffff,
            _ => v,
        }
    }

    /// Writes such a field (cut to its width).
    pub fn set_field(&mut self, offset: u16, width: u8, value: u32) {
        let value = match width {
            1 => value & 0xff,
            2 => value & 0xffff,
            _ => value,
        };
        let fields = &mut self.combat_round.creature_fields;
        match fields.iter_mut().find(|f| f.0 == offset) {
            Some(f) => f.1 = value,
            None => fields.push((offset, value)),
        }
    }

    pub fn has_activity(&self, activity: u32) -> bool {
        self.field(ACTIVITIES, 4) & activity != 0
    }

    pub fn set_activity(&mut self, calls: &mut dyn ActivityCalls, activity: u32, on: u32, extra: u32) {
        if activity & self.field(HELD_ACTIVITIES, 4) == activity {
            return;
        }
        if (activity & GROUP_F8 != 0 && on == 1) || (activity == GROUP_F8 && on == 0) {
            self.clear_activities(calls, GROUP_F8);
        }
        if (activity & GROUP_3F00 != 0 && on == 1) || (activity == GROUP_3F00 && on == 0) {
            self.clear_activities(calls, GROUP_3F00);
        }
        let current = self.field(ACTIVITIES, 4);
        let changed = if on == 1 {
            self.set_field(ACTIVITIES, 4, current | activity);
            (current & activity == 0) as u32
        } else {
            self.set_field(ACTIVITIES, 4, !activity & current);
            current & activity
        };
        if changed != 0 && activity & STEALTH != 0 {
            let now = self.field(ACTIVITIES, 4);
            if on == 1 && now & 4 == 0 && now & 8 == 0 {
                calls.stealth_mode(self, 1, extra);
            } else if on == 0 {
                calls.stealth_mode(self, 0, extra);
            } else {
                self.set_field(ACTIVITIES, 4, !activity & now);
            }
        }
        if changed != 0 && activity & DETECT != 0 {
            calls.detect_mode(self, (on != 0) as u8);
        }
        if changed != 0 && activity & TALKING != 0 && on == 0 {
            calls.stop_dialog(self);
        }
    }

    pub fn clear_activities(&mut self, calls: &mut dyn ActivityCalls, mask: u32) {
        for bit in CLEARED {
            if mask & bit != 0 && self.has_activity(bit) && self.field(HELD_ACTIVITIES, 4) & bit != bit {
                self.set_activity(calls, bit, 0, 0);
            }
        }
    }

    pub fn end_activities(&mut self, calls: &mut dyn ActivityCalls, n: i32) {
        if n != 4 {
            self.set_activity(calls, GROUP_3F00, 0, 0);
        }
        if n == 4 {
            self.clear_activities(calls, 0xf);
        }
        if n == 1 {
            self.clear_activities(calls, 0xff);
        }
    }

    pub fn action_manager(&mut self, calls: &mut dyn ActionManagerCalls, event: i32) {
        if !calls.played(self.object.id) {
            return;
        }
        calls.compute_ai_state(self);
        if (event == 1 || event == 2) && self.field(ACTION_BYTE, 1) < 10 {
            calls.clear_all_actions(self);
        }
        if event == 8 || event == 4 {
            calls.clear_all_actions(self);
        }
    }

    pub fn set_id(&mut self, list: &mut dyn VisibleList, id: ObjectId) {
        let old = self.object.id;
        list.add_to_visible_list(self, id.0);
        self.object.id = id;
        list.remove_from_visible_list(self, old.0);
    }

    /// CSWSCreature::GetLockOrientationToObject.
    pub fn lock_orientation_to_object(&self) -> u32 {
        self.field(LOCK_ORIENTATION, 4)
    }

    pub fn dialog_resref(&self) -> [u8; 16] {
        self.stats.conversation
    }

    /// CSWSCreature::GetDialogInterruptable: the stats' Interruptable.
    pub fn dialog_interruptable(&self) -> u32 {
        self.stats.interruptable
    }

    /// CSWSCreature::GetGender: the stats' Gender (CSWSObject::GetGender without
    /// stats).
    pub fn gender(&self) -> u8 {
        self.stats.gender
    }

    pub fn first_name(&self) -> &Loc {
        &self.stats.first_name
    }
    pub fn last_name(&self) -> &Loc {
        &self.stats.last_name
    }

    pub fn effect_spell_id(&self) -> i32 {
        self.effect_fields.effect_spell_id
    }
    pub fn set_effect_spell_id(&mut self, spell: i32) {
        self.effect_fields.effect_spell_id = spell;
    }

    pub fn portrait(&self) -> [u8; 16] {
        self.stats.portrait
    }

    pub fn set_portrait(&mut self, name: [u8; 16]) {
        self.stats.portrait = name.map(|b| b.to_ascii_lowercase());
    }

    /// CSWSCreature::GetDead: never for a party member; otherwise CSWSObject::GetDead
    /// whose answer for a creature is `object_dead`'s: below 1 hit point, or below
    /// -9 with the PC flag.
    pub fn dead(&self, object_dead: impl FnOnce(&Creature) -> bool) -> bool {
        if self.party_member != 0 { false } else { object_dead(self) }
    }

    pub fn set_speed_factor(&mut self, factor: f32) {
        let f = factor as f64;
        let v = if f < 0.125 {
            0.125f32
        } else if f > 1.5 {
            1.5
        } else {
            factor
        };
        self.effect_fields.movement_rate = v.to_bits();
    }

    /// : 0. (Behind a local it sets to 0 is a test of the armor slot's
    /// item, CSWSItem::ComputeArmorClass above 0 giving 0 and anything else 1, never reached.)
    pub fn creature_init_helper(&self) -> u32 {
        0
    }

    pub fn full_name(&mut self, names: &mut dyn FnMut(&mut Loc, &mut Loc) -> Vec<u8>) -> Vec<u8> {
        let st = &mut self.stats;
        names(&mut st.first_name, &mut st.last_name)
    }
}

/// CSWSMessage::GetLocStringServer's text from two names at a language (gender 0): "first last",
/// or whichever one isn't empty (the two joined) - GetString on each, which caches a talk-table
/// text. What GetFullName's `names` answers without a server to ask for the language.
pub fn loc_string_server(first: &mut Loc, last: &mut Loc, language: i32, talk: &dyn Talk) -> Vec<u8> {
    let a = first.get_string(language, 0, talk);
    let b = last.get_string(language, 0, talk);
    if !b.is_empty() && !a.is_empty() { [a.as_slice(), b" ", b.as_slice()].concat() } else { [a, b].concat() }
}

pub fn spells_per_day_at(tables: &RuleTables, st: &crate::stats::RulesStats, slot: u8, level: u8) -> u8 {
    let class = st.slot_class(slot);
    let cha = if tsl_rules::tables::is_jedi(class as i32) { st.ability_modifiers[tsl_rules::Ability::Cha.index() as usize] } else { 0 };
    let mut bonus = 0u8;
    if level > 0 && cha > 0 && cha as i32 >= level as i32 {
        let x = (cha as i32 + 4 - level as i32).max(0);
        bonus = (x / 4) as u8;
    }
    let class_level = if slot < st.class_count { st.classes.get(slot as usize).map_or(0, |c| c.level) } else { 0 };
    let known = if class_level == 0 || class_level > 50 {
        0xff
    } else {
        match tables.classes.get(class as usize) {
            Some(c) if level < c.spell_gain[class_level as usize] => c.spell_known[class_level as usize],
            Some(_) => 0xff,
            // A class past the rules' (a corrupt slot): the game reads past its array.
            None => 0xff,
        }
    };
    if known == 0xff { 0 } else { known.wrapping_add(bonus) }
}
