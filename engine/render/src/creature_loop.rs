//! The client creature's looping sound and the small
//! queries beside it, offset for offset with the engine:
//!
//! - : a, b or c for kind 2, 3 or 4, else 0.
//! - `CSWCCreature::GetForceShield`: the first Force shield effect's integer 0 (the server creature's effect
//! list is sorted by type; the search ends past type 0x6b).
//! - `CSWCCreature::GetFreeLookVideoEffect`: appearance.2da's "FreeLookEffect" column, -1 without.

use crate::creature_equip::Block;

pub const SOURCE: usize = 0x448;
pub const VOLUME: usize = 0x44c;
pub const PLAYING: usize = 0x450;
pub const MODE: usize = 0x454;
pub const POSITION: usize = 0x24;
pub const APPEARANCE: usize = 0x224;
pub const OBJECT_ID: usize = 4;
pub const CURRENT_ANIMATION: usize = 0x48;
pub const SECOND_SOURCE: usize = 0x184;
/// The type of the Force shield effect.
pub const FORCE_SHIELD: u32 = 0x6b;

/// What the looping sound functions ask outside themselves.
pub trait LoopHost: Block {
    /// The creature's own address.
    fn address(&self) -> u32;
    /// The word of the appearance block (appearance.2da's row); a read, not a call.
    fn appearance_row(&mut self) -> u16;
    /// The source's deleting destructor.
    fn destroy_source(&mut self, source: u32);
    /// C2DA::GetINTEntry on appearance.2da `(row, column global's value)`: None when the cell is missing.
    fn appearance_int(&mut self, row: u16, column: u32) -> Option<i32>;
    /// C2DA::GetCExoStringEntry on the sound table `(row, column)`: the resref, None when the cell is missing.
    fn sound_string(&mut self, row: i32, column: u32) -> Option<[u8; 16]>;
    /// C2DA::GetFLOATEntry on the sound table `(row, column)`: the float's bits, None when the cell is missing.
    fn sound_float(&mut self, row: i32, column: u32) -> Option<u32>;
    fn alloc(&mut self, size: u32) -> u32;
    /// CExoSoundSource::CExoSoundSource `(&resref)` on the block: the source.
    fn construct_source(&mut self, block: u32, resref: &[u8; 16]) -> u32;
    fn set_3d(&mut self, source: u32, flag: u32);
    fn set_priority_group(&mut self, source: u32, group: u32);
    fn set_looping(&mut self, source: u32, flag: u32);
    /// CExoSoundSource::SetPosition `(&creature + 0x24, seconds)`.
    fn set_position(&mut self, source: u32, seconds: f32);
    /// `(gain)`.
    fn set_gain(&mut self, source: u32, gain: f32);
    /// CExoSoundSource::Play.
    fn play(&mut self, source: u32);
    /// Decref.
    fn decref(&mut self, source: u32);
    fn player_creature_id(&mut self) -> u32;
    fn player_creature(&mut self) -> u32;
}

/// `1.5`: the position's seconds.
pub const SET_UP_SECONDS: f32 = 1.5;

pub fn set_up_looping_sound<H: LoopHost + ?Sized>(h: &mut H, columns: [u32; 4]) -> bool {
    let old = h.dword(SOURCE);
    if old != 0 {
        h.destroy_source(old);
        h.set_dword(SOURCE, 0);
    }
    let row = h.appearance_row();
    let Some(sound_row) = h.appearance_int(row, columns[0]) else { return false };
    let Some(resref) = h.sound_string(sound_row, columns[1]) else { return false };
    let block = h.alloc(8);
    let source = if block != 0 { h.construct_source(block, &resref) } else { 0 };
    h.set_dword(SOURCE, source);
    h.set_3d(source, 1);
    let me = h.dword(OBJECT_ID);
    let group = if me == h.player_creature_id() {
        0x13
    } else {
        let row = h.appearance_row();
        match h.appearance_int(row, columns[2]) {
            Some(1..=3) => 0x14,
            _ => 0x12,
        }
    };
    h.set_priority_group(source, group);
    h.set_looping(source, 1);
    h.set_position(source, SET_UP_SECONDS);
    if let Some(bits) = h.sound_float(sound_row, columns[3]) {
        h.set_dword(VOLUME, bits);
    }
    h.set_dword(PLAYING, 0);
    h.set_dword(MODE, 0);
    h.dword(SOURCE) != 0
}

pub fn start_looping_sound<H: LoopHost + ?Sized>(h: &mut H, mode: u32) {
    let source = h.dword(SOURCE);
    if source == 0 {
        return;
    }
    h.set_position(source, 0.0);
    if h.dword(PLAYING) != 0 && h.dword(MODE) == mode {
        return;
    }
    let source = h.dword(SOURCE);
    if mode != 0 {
        let gain = f32::from_bits(h.dword(VOLUME)) + 1.0;
        h.set_gain(source, gain);
    } else {
        h.set_gain(source, 1.0);
    }
    let source = h.dword(SOURCE);
    h.play(source);
    h.set_dword(PLAYING, 1);
    h.set_dword(MODE, mode);
}

pub fn stop_looping_sound<H: LoopHost + ?Sized>(h: &mut H) {
    let source = h.dword(SOURCE);
    if source != 0 && h.dword(PLAYING) != 0 {
        h.decref(source);
        h.set_dword(PLAYING, 0);
        h.set_dword(MODE, 0);
    }
}

/// The mode an animation starts the loop in: Some(0), Some(1), or None to stop.
pub fn loop_mode(animation: u16) -> Option<u32> {
    match animation {
        0x2712 | 0x2713 | 0x276d | 0x2795 => Some(0),
        0x2714 | 0x276e => Some(1),
        _ => None,
    }
}

pub fn looping_sound_for_animation<H: LoopHost + ?Sized>(h: &mut H) {
    if h.dword(SOURCE) == 0 {
        return;
    }
    let animation = (h.dword(CURRENT_ANIMATION) & 0xffff) as u16;
    match loop_mode(animation) {
        Some(mode) => start_looping_sound(h, mode),
        None => stop_looping_sound(h),
    }
}

/// SetNewLoopingCreatureSound. `this` is the creature's address (compared with the player's creature).
pub fn set_new_looping_creature_sound<H: LoopHost + ?Sized>(h: &mut H, resref: &[u8; 16]) {
    let block = h.alloc(8);
    let source = if block != 0 { h.construct_source(block, resref) } else { 0 };
    h.set_dword(SECOND_SOURCE, source);
    let me = h.address();
    let group = if h.player_creature() == me { 6 } else { 7 };
    let source = h.dword(SECOND_SOURCE);
    h.set_priority_group(source, group);
    let source = h.dword(SECOND_SOURCE);
    h.set_looping(source, 1);
}

pub fn attack_data_follow_up(kind: i32, a: u32, b: u32, c: u32) -> u32 {
    match kind {
        2 => a,
        3 => b,
        4 => c,
        _ => 0,
    }
}

/// What GetForceShield asks.
pub trait ShieldHost {
    /// CSWCCreature::GetServerCreature: None for none.
    fn server_creature(&mut self) -> Option<u32>;
    /// The server creature's effect list: its count and the type (a word at +8) of the effect at an index.
    fn effect_count(&mut self, server: u32) -> i32;
    fn effect_type(&mut self, server: u32, index: i32) -> u16;
    /// CGameEffect::GetInteger `(0)` on the effect at that index.
    fn effect_integer(&mut self, server: u32, index: usize) -> u32;
}

/// GetForceShield.
pub fn get_force_shield<H: ShieldHost + ?Sized>(h: &mut H) -> u32 {
    let Some(server) = h.server_creature() else { return 0 };
    let mut i = 0;
    while i < h.effect_count(server) {
        let t = u32::from(h.effect_type(server, i));
        if t == FORCE_SHIELD {
            return h.effect_integer(server, i as usize);
        }
        if t > FORCE_SHIELD {
            return 0;
        }
        i += 1;
    }
    0
}

/// What GetFreeLookVideoEffect asks.
pub trait FreeLookHost: Block {
    /// The appearance block's row, None without a block.
    fn appearance_row_checked(&mut self) -> Option<u16>;
    /// C2DA::GetINTEntry on appearance.2da `(row, "FreeLookEffect")`: None for a missing cell.
    fn free_look_entry(&mut self, row: u16) -> Option<i32>;
}

/// GetFreeLookVideoEffect: -1 without an appearance or a cell.
pub fn get_free_look_video_effect<H: FreeLookHost + ?Sized>(h: &mut H) -> i32 {
    let Some(row) = h.appearance_row_checked() else { return -1 };
    h.free_look_entry(row).unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_animations_that_start_the_loop() {
        assert_eq!(loop_mode(0x2712), Some(0));
        assert_eq!(loop_mode(0x2795), Some(0));
        assert_eq!(loop_mode(0x2714), Some(1));
        assert_eq!(loop_mode(0x276e), Some(1));
        assert_eq!(loop_mode(0x2715), None);
        assert_eq!(loop_mode(0), None);
    }

    #[test]
    fn the_follow_up_is_the_kinds_argument() {
        assert_eq!(attack_data_follow_up(2, 7, 8, 9), 7);
        assert_eq!(attack_data_follow_up(3, 7, 8, 9), 8);
        assert_eq!(attack_data_follow_up(4, 7, 8, 9), 9);
        assert_eq!(attack_data_follow_up(1, 7, 8, 9), 0);
        assert_eq!(attack_data_follow_up(-2, 7, 8, 9), 0);
    }
}
