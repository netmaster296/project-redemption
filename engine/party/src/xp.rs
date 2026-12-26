//! The float steps are the game's x87 code at 53-bit precision: each fmul/fdiv
//! rounds as an f64 operation, each to f32.

use crate::table::{member, member_count, npc_object, npc_of};
use crate::{Answer, Row, TwoDa, World, at, int, set_dword};

/// The feat whose holder among the members gives the party a bonus (its level: 3%, 5% from 7,
/// 7% from 13).
pub const FEAT_XP_BONUS: u16 = 0xca;
/// Feedback messages: the party's experience (with the amount), a level up is available, the
/// experience lost.
pub const MESSAGE_XP: u32 = 0x8f;
pub const MESSAGE_LEVEL_UP: u32 = 0xb;
pub const MESSAGE_XP_LOST: u32 = 0xb7;
/// The in-game GUI's experience notice.
pub const NOTICE_XP: u32 = 2;
/// npc.2da's row that applies to everyone.
pub const NPC_ROW_ALL: i32 = 0xd;
/// Tags that get no experience (CompareNoCase).
pub const NO_XP_TAGS: [&[u8]; 2] = [b"204_b4d4", b"remote"];
/// The global the player's level goes to, and the level-up dialog's.
pub const GLOBAL_PC_LEVEL: &str = "G_PC_LEVEL";
pub const GLOBAL_LEVEL_DIALOG: &str = "000_Level_Dlg_Fired";
pub const SCRIPT_LEVEL_DIALOG: &str = "k_level_dlg";
/// SetExperience's level-up loop runs while a level can be taken; a creature whose list has an
/// empty entry there would loop for ever in the game. Rust gives up (Left) after this many.
const LEVEL_LOOP_CAP: u32 = 64;

pub fn ftol(x: f64) -> i32 {
    if x.is_nan() || x >= 2147483648.0 || x <= -2147483649.0 { i32::MIN } else { x.trunc() as i32 }
}

/// `fistp qword` with the rounding control at truncation: the low dword (the integer indefinite
/// 0x8000000000000000 for NaN or out of range, whose low dword is 0).
pub fn fistp_trunc_low(x: f64) -> u32 {
    if x.is_nan() || x >= 9_223_372_036_854_775_808.0 || x < -9_223_372_036_854_775_808.0 { 0 } else { x.trunc() as i64 as u32 }
}

/// : ceil.
pub fn ceil(x: f64) -> f64 {
    x.ceil()
}

/// `fild percent; fdiv qword 100.0; fstp dword`.
fn percent_f32(percent: i32) -> f32 {
    (percent as f64 / 100.0) as f32
}

pub fn bonus_share(level: i32) -> f32 {
    if level <= 0 {
        0.0
    } else if level >= 0xd {
        0.07
    } else if level >= 7 {
        0.05
    } else {
        0.03
    }
}

pub fn bonus(share: f32, xp: i32) -> i32 {
    // `fcomp 0.0; test ah, 0x41; jne`: skipped for less, equal or unordered (NaN).
    if (share as f64).partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return 0;
    }
    let product = (share as f64 * xp as f64) as f32;
    let up = ceil(product as f64) as f32;
    ftol(up as f64)
}

pub fn plot_amount(value: i32, percent: i32) -> i32 {
    let scaled = (value.wrapping_mul(percent) as f64 / 100.0) as f32;
    let up = ceil(scaled as f64) as f32;
    ftol(up as f64)
}

/// One of AddExperience's scale steps: fild percent; fdiv qword 100.0
/// fstp dword; fld; fmul dword scale; fstp dword scale.
pub fn scale_by(scale: f32, percent: i32) -> f32 {
    (percent_f32(percent) as f64 * scale as f64) as f32
}

/// AddExperience's amount: `fild xp; fmul dword scale; fstp dword`, ceil
/// then `fistp qword` with the rounding control at
/// truncation: its low dword.
pub fn scaled_xp(xp: i32, scale: f32) -> u32 {
    let scaled = (xp as f64 * scale as f64) as f32;
    let up = ceil(scaled as f64) as f32;
    fistp_trunc_low(up as f64)
}

/// The multiclass penalty's amount: fild qword xp (zero-extended), fld
/// qword 0.2; fmul qword penalty; fld1; fsubrp; fmulp in registers, fistp qword truncating:
/// the low dword.
pub fn multiclass_xp(xp: u32, penalty: f64) -> u32 {
    let factor = 1.0 - 0.2 * penalty;
    fistp_trunc_low(xp as f64 * factor)
}

/// : the party's experience. Nothing for 0 or less. The pool grows by
/// `xp`; the first member with feat 0xca adds its level's share (rounded up); each member gets it
/// (AddExperience, then the automatic level up the client option asks for), then the first
/// player's game object, with the feedback message when asked.
pub fn give_party_xp<W: World + ?Sized>(w: &mut W, xp: i32, feedback: u32) -> Answer<()> {
    if xp <= 0 {
        return Ok(());
    }
    let pool = int(w, at::XP_POOL).wrapping_add(xp);
    set_dword(w, at::XP_POOL, pool as u32);
    let mut level = 0i32;
    let mut i = 0;
    while i < member_count(w) {
        let id = npc_object(w, member(w, i));
        if w.creature_exists(id) && w.has_feat(id, FEAT_XP_BONUS)? {
            level = w.level(id)? as i32;
            break;
        }
        i += 1;
    }
    let mut xp = xp;
    if level > 0 {
        let share = bonus_share(level);
        if share as f64 > 0.0 {
            xp = bonus(share, xp).wrapping_add(xp);
        }
    }
    let mut awarded: Vec<u32> = Vec::new();
    let mut i = 0;
    while i < member_count(w) {
        let id = npc_object(w, member(w, i));
        if w.creature_exists(id) && !awarded.contains(&id) {
            awarded.push(id);
            add_experience(w, id, xp)?;
            if w.auto_level_option() && w.can_level_up(id)? {
                w.auto_level_up(id)?;
            }
        }
        i += 1;
    }
    let player = w.first_player_object()?;
    if w.creature_exists(player) {
        if !awarded.contains(&player) {
            awarded.push(player);
            add_experience(w, player, xp)?;
        } else {
            // If `first_player_object()` returned a Tab-controlled companion already in MEMBERS,
            // avoid awarding them 200% XP and ensure the Exile / non-member party PC in the
            // client party slots still receives their 100% XP share.
            for slot in 0..w.party_count() {
                if let crate::Character::Server(id) = w.party_character(slot)
                    && w.creature_exists(id)
                    && !awarded.contains(&id)
                {
                    awarded.push(id);
                    add_experience(w, id, xp)?;
                }
            }
        }
        if feedback != 0 {
            w.feedback(player, MESSAGE_XP, Some(xp));
        }
    }
    Ok(())
}

/// (GivePlotXP, a plot.2da label) and (dialogue's, a row): the row's XP
/// times `percent` / 100, rounded up, given to the party with the feedback, and the GUI's notice.
/// Nothing without plot.2da or for 0 or less.
pub fn plot_xp<W: World + ?Sized>(w: &mut W, row: Row, percent: i32) -> Answer<()> {
    if !w.twoda_present(TwoDa::Plot) {
        return Ok(());
    }
    let mut value = 0i32;
    w.twoda_int(TwoDa::Plot, row, "XP", &mut value)?;
    let xp = plot_amount(value, percent);
    if xp > 0 {
        give_party_xp(w, xp, 1)?;
        w.gui_notify(NOTICE_XP, xp);
    }
    Ok(())
}

/// (CSWSCreature::AddExperience(xp)): nothing for Bao-Dur's remote or the 204 droid
/// (by tag); else the NPC's PercentXP (npc.2da, when the creature is an NPC's) and row 13's scale
/// the amount, rounded up, and the stats take it (the multiclass penalty, SetExperience); a
/// player-made character's reachable level goes to G_PC_LEVEL.
pub fn add_experience<W: World + ?Sized>(w: &mut W, id: u32, xp: i32) -> Answer<()> {
    let tag = w.tag(id);
    if NO_XP_TAGS.iter().any(|t| tag.eq_ignore_ascii_case(t)) {
        return Ok(());
    }
    let mut npc_percent = 100i32;
    let mut all_percent = 100i32;
    let mut scale = 1.0f32;
    let npc = npc_of(w, id);
    if npc != -1 && w.twoda_present(TwoDa::Npc) {
        w.twoda_int(TwoDa::Npc, Row::Index(npc), "PercentXP", &mut npc_percent)?;
        scale = scale_by(scale, npc_percent);
    }
    w.twoda_int(TwoDa::Npc, Row::Index(NPC_ROW_ALL), "PercentXP", &mut all_percent)?;
    scale = scale_by(scale, all_percent);
    add_experience_stats(w, id, scaled_xp(xp, scale))?;
    if w.player_created(id) != 0 {
        let level = w.experience_level(id)?;
        w.set_global_number(GLOBAL_PC_LEVEL, level);
    }
    Ok(())
}

/// (on the creature's stats, xp unsigned): with two or more classes, each class other
/// than the favoured one (the race's, else the highest of the first three slots) two or more
/// levels below the highest of those costs 20% of the experience; then SetExperience( + xp
/// 1).
pub fn add_experience_stats<W: World + ?Sized>(w: &mut W, id: u32, xp: u32) -> Answer<()> {
    let mut xp = xp;
    let count = w.class_count(id);
    if count > 1 {
        let mut highest = 0u8;
        let mut penalty = 0.0f64;
        let mut favoured = w.favoured_class(id)?;
        if favoured == 0xff {
            let mut slot = (w.class_level(id, 0) < w.class_level(id, 1)) as u8;
            if w.class_level(id, slot) < w.class_level(id, 2) {
                slot = 2;
            }
            favoured = if slot < w.class_count(id) { w.class_at(id, slot) } else { 0xff };
        }
        let class_of = |w: &W, slot: u8| if slot < w.class_count(id) { w.class_at(id, slot) } else { 0xff };
        let mut slot = 0u8;
        while slot < w.class_count(id) {
            if favoured != class_of(w, slot) {
                let level = w.class_level(id, slot);
                highest = if highest > level { highest } else { level };
            }
            slot = slot.wrapping_add(1);
        }
        let mut slot = 0u8;
        while slot < w.class_count(id) {
            if favoured != class_of(w, slot) && highest as i32 - w.class_level(id, slot) as i32 >= 2 {
                penalty += 1.0;
            }
            slot = slot.wrapping_add(1);
        }
        xp = multiclass_xp(xp, penalty);
    }
    let total = w.experience(id).wrapping_add(xp);
    set_experience(w, id, total, 1)
}

/// `CSWSCreatureStats::SetExperience(xp, check)`: less than the creature has is
/// refused (the game logs it). Otherwise = xp and, with `check`: a fall of more than 2^31
/// loses levels down to the server's floor, a rise takes the levels the stats' list holds while
/// one can be taken; then a player's creature that can level up hears so (when it just crossed
/// the line) and a player-made one, with the GUI free, runs k_level_dlg once
/// (000_Level_Dlg_Fired).
pub fn set_experience<W: World + ?Sized>(w: &mut W, id: u32, xp: u32, check: u32) -> Answer<()> {
    let player = w.player_of(id).is_some();
    let old = w.experience(id);
    let diff = xp.wrapping_sub(old) as i32;
    if xp < old {
        return Ok(());
    }
    if check != 0 && player && xp < w.experience(id) {
        w.feedback(id, MESSAGE_XP_LOST, Some(diff.wrapping_neg()));
    }
    w.set_experience_field(id, xp);
    if check == 0 {
        return Ok(());
    }
    if diff < 0 {
        let mut level = w.level(id)?;
        loop {
            let floor = w.level_floor()?;
            if level as i32 <= floor || level == 0 || w.experience_for_level(level - 1)? <= w.experience(id) {
                break;
            }
            level -= 1;
            w.level_down(id, level)?;
        }
    } else if diff > 0 {
        let mut taken = 0;
        while w.can_level_up(id)? {
            let count = w.level_stats_count(id);
            if count.wrapping_sub(1) < w.level(id)? as i32 {
                break;
            }
            let index = w.level(id)? as i32;
            if w.level_stats_present(id, index)? {
                w.level_up_from_list(id, index)?;
            }
            taken += 1;
            if taken > LEVEL_LOOP_CAP {
                return Err(crate::Left);
            }
        }
    }
    if player && w.can_level_up(id)? {
        let level = w.level(id)?;
        if xp.wrapping_sub(diff as u32) < w.experience_for_level(level)? {
            w.feedback(id, MESSAGE_LEVEL_UP, None);
        }
        if w.player_created(id) != 0 && !w.gui_busy()? && w.global_number(GLOBAL_LEVEL_DIALOG) as i8 == 0 {
            w.set_global_number(GLOBAL_LEVEL_DIALOG, 1);
            w.run_script(SCRIPT_LEVEL_DIALOG)?;
        }
    }
    Ok(())
}
