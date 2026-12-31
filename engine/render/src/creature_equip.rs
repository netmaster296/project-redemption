//! - `GetAttackingWeapon`: the attack kind's item (1 and 6 the right hand, 2 the left, 3 to 5 the creature
//! weapons).
//! - `ComputeWeaponOverlays`: the game's version only reads (the overlay animations it once started are
//! gone from this build); what it reads, in its order, is here so a check can pin the calls.

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The slot bits in the order the game's switch lists them, with the offset of the id and of the last
/// instant each reads (the inventory slot's bit: head 1, body 2, hands 4, right arm 8, right hand 0x10, left
/// hand 0x20, left arm 0x40, belt 0x80, implant 0x100, then the slots up).
pub const SLOTS: [(u32, usize, usize); 17] = [
    (0x1, 0x228, 0x280),
    (0x2, 0x22c, 0x284),
    (0x4, 0x230, 0x288),
    (0x8, 0x234, 0x28c),
    (0x10, 0x238, 0x290),
    (0x20, 0x23c, 0x294),
    (0x40, 0x240, 0x298),
    (0x80, 0x244, 0x29c),
    (0x100, 0x248, 0x2a0),
    (0x200, 0x24c, 0x2a4),
    (0x400, 0x250, 0x2a8),
    (0x4000, 0x254, 0x2ac),
    (0x8000, 0x258, 0x2b0),
    (0x10000, 0x25c, 0x2b4),
    (0x20000, 0x260, 0x2b8),
    (0x40000, 0x264, 0x2bc),
    (0x80000, 0x268, 0x2c0),
];

/// Where the id of a slot lives, None for a slot the switch does not name.
pub fn item_offset(slot: u32) -> Option<usize> {
    SLOTS.iter().find(|s| s.0 == slot).map(|s| s.1)
}

/// Where the last instant of a slot lives, None for a slot the switch does not name.
pub fn instant_offset(slot: u32) -> Option<usize> {
    SLOTS.iter().find(|s| s.0 == slot).map(|s| s.2)
}

/// A creature's block as these functions read and write it.
pub trait Block {
    fn dword(&self, offset: usize) -> u32;
    fn set_dword(&mut self, offset: usize, value: u32);
}

pub fn get_equipped_item_id<B: Block + ?Sized>(c: &B, slot: u32) -> u32 {
    item_offset(slot).map_or(INVALID, |o| c.dword(o))
}

pub fn set_equipped_item_id<B: Block + ?Sized>(c: &mut B, slot: u32, id: u32) {
    if let Some(o) = item_offset(slot) {
        c.set_dword(o, id);
    }
}

/// Swaps the right-hand equipped item slot (`0x10`) with a backup weapon slot (typically weapon set 2
/// right hand, `0x40000`) on a client creature block, returning `(new_right_id, stowed_id)`.
pub fn swap_right_hand_with_backup<B: Block + ?Sized>(c: &mut B, backup_slot: u32) -> (u32, u32) {
    let right = get_equipped_item_id(c, 0x10);
    let backup = get_equipped_item_id(c, backup_slot);
    if item_offset(backup_slot).is_none() || backup == INVALID {
        return (right, backup);
    }
    set_equipped_item_id(c, 0x10, backup);
    set_equipped_item_id(c, backup_slot, right);
    (backup, right)
}

pub fn get_last_instant<B: Block + ?Sized>(c: &B, slot: u32) -> u32 {
    if slot == 0x40000 || slot == 0x80000 {
        return 0;
    }
    instant_offset(slot).map_or(0, |o| c.dword(o))
}

pub fn set_last_instant<B: Block + ?Sized>(c: &mut B, slot: u32, value: u32) {
    if let Some(o) = instant_offset(slot) {
        c.set_dword(o, value);
    }
}

pub fn get_attacking_weapon<B: Block + ?Sized>(c: &B, kind: u32) -> u32 {
    let slot = match kind {
        1 | 6 => 0x10,
        2 => 0x20,
        3 => 0x4000,
        4 => 0x8000,
        5 => 0x10000,
        _ => return INVALID,
    };
    get_equipped_item_id(c, slot)
}

/// The client creature as the hide, show and overlay functions use it: the anim base and what it is asked.
pub trait EquipHost: Block {
    /// GetProperty0x68: the anim base, 0 without one.
    fn anim_base(&mut self) -> u32;
    /// The anim base's dispatch table : whether it is showing that animation (the overlay tests).
    fn anim_base_has(&mut self, base: u32, animation: u32) -> u32;
    /// The anim base's dispatch table (`HideEquippedItems`'s `(a, b)`).
    fn anim_base_hide_items(&mut self, base: u32, a: u32, b: u32);
    /// The anim base's dispatch table.
    fn anim_base_show_items(&mut self, base: u32);
    /// The anim base's dispatch table.
    fn anim_base_hide_head(&mut self, base: u32);
    /// The anim base's dispatch table.
    fn anim_base_show_head(&mut self, base: u32);
    /// CClientExoApp::GetItemByGameObjectID.
    fn item_by_id(&mut self, id: u32) -> u32;
    /// CClientExoApp::GetProjectileByGameObjectID: the projectile (0 for none).
    fn projectile_by_id(&mut self, id: u32) -> u32;
    /// The projectile's dispatch table `(0)`.
    fn projectile_release(&mut self, projectile: u32);
}

/// The overlay animations ComputeWeaponOverlays asks the anim base about, in order.
pub const OVERLAY_ANIMATIONS: [u32; 8] = [0x272e, 0x27ab, 0x2736, 0x27aa, 0x2737, 0x2738, 0x2739, 0x273a];

/// The fields of the creature these read.
pub const OVERLAY_BUSY: usize = 0x3b0;
pub const WEAPON_SET: usize = 0x2e8;
pub const COMBAT: usize = 0x138;
pub const ITEMS_HIDDEN: usize = 0x3e4;
pub const HEAD_HIDDEN: usize = 0x3e8;
pub const HELD_PROJECTILE: usize = 0x3e0;
/// The anim base pointer the hide and show functions read straight from (no call).
pub const ANIM_BASE: usize = 0x68;

pub fn compute_weapon_overlays<H: EquipHost + ?Sized>(h: &mut H, mode: u32) -> u32 {
    if h.anim_base() == 0 {
        return 0;
    }
    if mode != 1 {
        return 1;
    }
    for animation in OVERLAY_ANIMATIONS {
        let base = h.anim_base();
        if h.anim_base_has(base, animation) == 1 {
            return 1;
        }
    }
    if h.dword(OVERLAY_BUSY) != 0 || h.dword(WEAPON_SET) & 0xffff == 0 {
        return 1;
    }
    let left = get_equipped_item_id(h, 0x20);
    h.item_by_id(left);
    if h.dword(COMBAT) == 1 {
        return 1;
    }
    h.anim_base();
    let right = get_equipped_item_id(h, 0x10);
    h.item_by_id(right);
    1
}

pub fn hide_equipped_items<H: EquipHost + ?Sized>(h: &mut H, a: u32, b: u32) {
    let base = h.dword(ANIM_BASE);
    if base != 0 {
        compute_weapon_overlays(h, 0);
        h.anim_base_hide_items(base, a, b);
        h.set_dword(ITEMS_HIDDEN, 1);
    }
}

pub fn hide_equipped_head_item<H: EquipHost + ?Sized>(h: &mut H) {
    let base = h.dword(ANIM_BASE);
    if base != 0 {
        h.anim_base_hide_head(base);
        h.set_dword(HEAD_HIDDEN, 1);
    }
}

pub fn show_equipped_head_item<H: EquipHost + ?Sized>(h: &mut H) {
    let base = h.dword(ANIM_BASE);
    if base != 0 {
        h.anim_base_show_head(base);
        h.set_dword(HEAD_HIDDEN, 0);
    }
}

pub fn show_equipped_items<H: EquipHost + ?Sized>(h: &mut H) {
    let base = h.dword(ANIM_BASE);
    if base != 0 {
        compute_weapon_overlays(h, 1);
        h.anim_base_show_items(base);
        h.set_dword(ITEMS_HIDDEN, 0);
        let held = h.dword(HELD_PROJECTILE);
        if held != INVALID {
            let p = h.projectile_by_id(held);
            if p != 0 {
                h.projectile_release(p);
            }
            h.set_dword(HELD_PROJECTILE, INVALID);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mem(Vec<u32>);
    impl Block for Mem {
        fn dword(&self, o: usize) -> u32 {
            self.0[o / 4]
        }
        fn set_dword(&mut self, o: usize, v: u32) {
            self.0[o / 4] = v;
        }
    }

    #[test]
    fn the_slots_are_the_switch_of_expected() {
        let want = [
            (0x1, 0x228),
            (0x2, 0x22c),
            (0x4, 0x230),
            (0x8, 0x234),
            (0x10, 0x238),
            (0x20, 0x23c),
            (0x40, 0x240),
            (0x80, 0x244),
            (0x100, 0x248),
            (0x200, 0x24c),
            (0x400, 0x250),
            (0x4000, 0x254),
            (0x8000, 0x258),
            (0x10000, 0x25c),
            (0x20000, 0x260),
            (0x40000, 0x264),
            (0x80000, 0x268),
        ];
        for (slot, offset) in want {
            assert_eq!(item_offset(slot), Some(offset), "slot {slot:#x}");
            assert_eq!(instant_offset(slot), Some(offset + 0x58), "instant of slot {slot:#x}");
        }
        for slot in [0u32, 3, 0x1000, 0x2000, 0x100000, u32::MAX] {
            assert_eq!(item_offset(slot), None);
        }
    }

    #[test]
    fn a_slot_nobody_names_reads_invalid_and_writes_nothing() {
        let mut m = Mem(vec![7; 0x300 / 4]);
        assert_eq!(get_equipped_item_id(&m, 3), INVALID);
        assert_eq!(get_last_instant(&m, 3), 0);
        set_equipped_item_id(&mut m, 3, 9);
        set_last_instant(&mut m, 3, 9);
        assert!(m.0.iter().all(|&v| v == 7));
        set_equipped_item_id(&mut m, 0x10, 0x1234);
        assert_eq!(m.0[0x238 / 4], 0x1234);
        assert_eq!(get_attacking_weapon(&m, 6), 0x1234);
        assert_eq!(get_attacking_weapon(&m, 7), INVALID);
        assert_eq!(get_attacking_weapon(&m, 0), INVALID);
    }

    #[test]
    fn swap_right_hand_with_backup_exchanges_slot_10_and_weapon_set_2() {
        let mut m = Mem(vec![INVALID; 0x300 / 4]);
        set_equipped_item_id(&mut m, 0x10, 0x1111);
        set_equipped_item_id(&mut m, 0x40000, 0x2222);
        assert_eq!(swap_right_hand_with_backup(&mut m, 0x40000), (0x2222, 0x1111));
        assert_eq!(get_equipped_item_id(&mut m, 0x10), 0x2222);
        assert_eq!(get_equipped_item_id(&mut m, 0x40000), 0x1111);
        // Invalid backup slot leaves hands untouched.
        assert_eq!(swap_right_hand_with_backup(&mut m, 0x9999), (0x2222, INVALID));
        assert_eq!(get_equipped_item_id(&mut m, 0x10), 0x2222);
    }
}
