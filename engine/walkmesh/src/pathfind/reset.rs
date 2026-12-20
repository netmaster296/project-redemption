use crate::mesh::{Bad, Checked};

/// The record's words.
pub const WORDS: usize = super::INFO_SIZE / 4;

/// OBJECT_INVALID.
const INVALID: u32 = 0x7f00_0000;
/// 0.6, 0.5, 1.0, 700.0, 100000.0 and FLT_MAX as the engine stores them.
const F0_6: u32 = 0x3f19_999a;
const F0_5: u32 = 0x3f00_0000;
const F1: u32 = 0x3f80_0000;
const F700: u32 = 0x442f_0000;
const F100000: u32 = 0x47c3_5000;
const FLT_MAX: u32 = 0x7f7f_ffff;

/// The game's heap as the resets use it.
pub trait Heap {
    /// allocator on the word a field held.
    fn free(&mut self, at: u32);
    /// Word `index` of the block at `at`; None where it can't be
    /// read (the standalone flow declines).
    fn word(&self, at: u32, index: u32) -> Option<u32>;
    /// Word `index` of the block at `at` set (the node list's entries nulled).
    fn set_word(&mut self, at: u32, index: u32, value: u32) -> Option<()>;
}

fn get(w: &[u32], offset: usize) -> u32 {
    w[offset / 4]
}

fn set(w: &mut [u32], offset: usize, value: u32) {
    w[offset / 4] = value;
}

fn zero(w: &mut [u32], offsets: &[usize]) {
    for &o in offsets {
        set(w, o, 0);
    }
}

/// `if (field != 0) operator delete(field)`.
fn free_if(w: &[u32], heap: &mut dyn Heap, offset: usize) {
    let at = get(w, offset);
    if at != 0 {
        heap.free(at);
    }
}

/// `if (field != 0) { operator delete(field); field = 0; }`.
fn free_null(w: &mut [u32], heap: &mut dyn Heap, offset: usize) {
    let at = get(w, offset);
    if at != 0 {
        heap.free(at);
        set(w, offset, 0);
    }
}

fn check(w: &[u32]) -> Checked<()> {
    if w.len() < WORDS { Err(Bad) } else { Ok(()) }
}

/// CPathfindInformation's constructor.
pub fn construct(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    // Vector constructors (fldz / fstp), the pointer and count fields.
    zero(w, &[0x108, 0x10c, 0x110, 0x114, 0x118, 0x11c, 0x12c, 0x130, 0x134, 0x138, 0x13c, 0x140, 0x144, 0x148, 0x14c, 0x150, 0x154, 0x158]);
    zero(w, &[0x170, 0x174, 0x178, 0x17c, 0x180, 0x184, 0x1b8, 0x1bc, 0x1c0, 0x1c4, 0x1c8, 0x1cc, 0x1e4, 0x1e8, 0x1ec, 0x1f0, 0x1f4, 0x1f8]);
    zero(w, &[0x248, 0x24c, 0x250, 0x258, 0x25c, 0x260, 0x18c]);
    set(w, 0x34, INVALID);
    initialize(w, heap)
}

/// : the record's defaults.
pub fn initialize(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    let mut put = |index: usize, value: u32| w[index] = value;
    put(0, 0);
    put(1, F0_6);
    put(2, F0_6);
    put(4, F0_6);
    put(5, F0_5);
    for i in [7, 8, 9, 0x65] {
        put(i, 0);
    }
    put(0xb, INVALID);
    put(0xc, INVALID);
    for i in (0x10..=0x13).chain(0x15..=0x21) {
        put(i, 0);
    }
    put(0x22, 1);
    for i in (0x23..=0x2e).chain(0x30..=0x39).chain([0x3c, 0x3d, 0x3a, 0x3b, 10, 0x3e]) {
        put(i, 0);
    }
    // `mov byte ptr, 0`: the low byte only.
    w[0x40] &= !0xff;
    let mut put = |index: usize, value: u32| w[index] = value;
    for i in 0x41..=0x44 {
        put(i, 0);
    }
    put(0x45, F1);
    put(0x46, 0);
    put(0x47, 0);
    put(0x59, F700);
    for i in 0x5a..=0x62 {
        put(i, 0);
    }
    if w[99] != 0 {
        heap.free(w[99]);
    }
    let mut put = |index: usize, value: u32| w[index] = value;
    put(99, 0);
    put(100, 700);
    put(0x75, F100000);
    put(0x2f, INVALID);
    put(0x69, u32::MAX);
    put(0x6a, u32::MAX);
    for i in [0x6b, 0x6c, 0x6d, 0x74, 0x77, 0x76] {
        put(i, 0);
    }
    put(0x78, 1);
    put(0x65, 0);
    put(0x66, 0);
    // `mov byte ptr, 0`.
    w[0x68] &= !0xff;
    let mut put = |index: usize, value: u32| w[index] = value;
    for i in [0x84, 0x8e, 0x80, 0x82, 0x8f, 0x90, 0x91] {
        put(i, 0);
    }
    put(0x95, INVALID);
    for i in [0x96, 0x97, 0x98] {
        put(i, 0);
    }
    put(0x99, INVALID);
    for i in [0x86, 0x87, 0x88, 0x89, 0x8a, 0x8b, 3] {
        put(i, 0);
    }
    put(0xe, INVALID);
    for i in [0x9b, 0x9c, 0x9d] {
        put(i, 0);
    }
    Ok(())
}

pub fn release_all(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    for o in [0x90, 0x98, 0xac, 0xb0, 0xb8, 0xc4, 0xc8, 0xd0, 0xd4] {
        free_if(w, heap, o);
    }
    if get(w, 0xf0) != 0 {
        free_tile_nodes(w, heap)?;
    }
    for o in [0xe8, 0xec, 0x16c, 0x238, 0x1ac] {
        free_null(w, heap, o);
    }
    set(w, 0x1ac, 0);
    set_smooth_pass_1(w, heap, 0)?;
    set_smooth_pass_2(w, heap, 0)?;
    set_smooth_pass_3(w, heap, 0)?;
    Ok(())
}

fn set_smooth_pass(w: &mut [u32], heap: &mut dyn Heap, count_offset: usize, ptr_offset: usize, new_ptr: u32) -> Checked<()> {
    check(w)?;
    let old = get(w, ptr_offset);
    if old != 0 && old != new_ptr {
        set(w, count_offset, 0);
        let current = get(w, ptr_offset);
        heap.free(current);
        set(w, ptr_offset, 0);
    }
    set(w, ptr_offset, new_ptr);
    Ok(())
}

pub fn set_smooth_pass_1(w: &mut [u32], heap: &mut dyn Heap, new_ptr: u32) -> Checked<()> {
    set_smooth_pass(w, heap, 0x218, 0x21c, new_ptr)
}

pub fn set_smooth_pass_2(w: &mut [u32], heap: &mut dyn Heap, new_ptr: u32) -> Checked<()> {
    set_smooth_pass(w, heap, 0x220, 0x228, new_ptr)
}

pub fn set_smooth_pass_3(w: &mut [u32], heap: &mut dyn Heap, new_ptr: u32) -> Checked<()> {
    set_smooth_pass(w, heap, 0x224, 0x22c, new_ptr)
}

/// CPathfindInformation::ResetAtEndOfPath.
pub fn reset_at_end_of_path(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    zero(w, &[0x194, 0x40, 0x44, 0x48, 0x4c, 0x54, 0x58, 0x5c, 0x60, 0x64, 0x68, 0x70, 0x74, 0x78, 0x7c, 0x80]);
    reset_inter_area_search_data(w, heap)
}

/// CPathfindInformation::ResetInterAreaSearchData.
pub fn reset_inter_area_search_data(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    free_if(w, heap, 0xb8);
    set(w, 0x84, 0);
    set(w, 0x88, 1);
    zero(w, &[0x1c, 0x20, 0x24, 0xb4, 0xb8]);
    reset_searches(w, heap)
}

/// : the searches' state reset (inter-area lists, grid, waypoints, inter-tile, graph).
pub fn reset_searches(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    free_if(w, heap, 0xac);
    free_if(w, heap, 0xb0);
    zero(w, &[0xa0, 0xa4, 0xa8, 0xac, 0xb0]);
    reset_grid_search_data(w, heap)?;
    reset_way_point_data(w, heap)?;
    reset_inter_tile_search_data(w, heap)?;
    reset_graph_search(w, heap)
}

/// CPathfindInformation::ResetGridSearchData.
pub fn reset_grid_search_data(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    set(w, 0x164, F700);
    zero(w, &[0x168, 0x170, 0x174, 0x178, 0x17c, 0x180, 0x184, 0x188]);
    free_if(w, heap, 0x18c);
    set(w, 0x18c, 0);
    set(w, 0x190, 700);
    set(w, 0x1d4, F100000);
    Ok(())
}

/// CPathfindInformation::ResetWayPointData.
pub fn reset_way_point_data(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    free_if(w, heap, 0x90);
    free_if(w, heap, 0x98);
    zero(w, &[0x8c, 0x90, 0x94, 0x98, 0x9c, 0xf8, 0x104, 0x108, 0x10c, 0x110]);
    set(w, 0x114, F1);
    zero(w, &[0x118, 0x11c]);
    Ok(())
}

/// CPathfindInformation::ResetInterTileSearchData.
pub fn reset_inter_tile_search_data(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    for o in [0xc4, 0xc8, 0xd0, 0xd4] {
        free_if(w, heap, o);
    }
    zero(w, &[0xc0, 0xc4, 0xc8, 0xcc, 0xd0, 0xd4]);
    reset_tile_path(w, heap)
}

pub fn reset_tile_path(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    if get(w, 0xf0) != 0 {
        free_tile_nodes(w, heap)?;
    }
    zero(w, &[0xd8, 0xdc, 0xe0]);
    free_if(w, heap, 0xf4);
    set(w, 0xf4, 0);
    Ok(())
}

/// : the path-point graph search's saved state.
pub fn reset_graph_search(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    zero(w, &[0x1d0, 0x1b8, 0x1bc, 0x1c0, 0x1c4, 0x1c8, 0x1cc, 0x1dc]);
    free_if(w, heap, 0x1d8);
    set(w, 0x1d8, 0);
    set(w, 0x20c, F700);
    set(w, 0x1d4, FLT_MAX);
    Ok(())
}

/// : the inter-tile search's node list and its two blocks.
/// Bad where an entry of the list can't be read.
pub fn free_tile_nodes(w: &mut [u32], heap: &mut dyn Heap) -> Checked<()> {
    check(w)?;
    let list = get(w, 0xf0);
    if list == 0 {
        return Ok(());
    }
    let mut i: i32 = 0;
    while i < get(w, 0xe4) as i32 {
        let node = heap.word(list, i as u32).ok_or(Bad)?;
        if node != 0 {
            heap.free(node);
            heap.set_word(list, i as u32, 0).ok_or(Bad)?;
        }
        i += 1;
    }
    free_null(w, heap, 0xe8);
    free_null(w, heap, 0xec);
    set(w, 0xe4, 0);
    heap.free(list);
    set(w, 0xf0, 0);
    Ok(())
}

/// CPathfindInformation::ComputeStepTolerance's value: _ftol of stop short / radius (the
/// quotient never stored), or of the stop-short distance itself for a radius of 0 (test ah, 0x44
/// jp: a NaN radius divides).
pub fn step_tolerance(stop_short: f32, radius: f32) -> u32 {
    let tolerance = if radius == 0.0 { super::ftol(stop_short as f64) } else { super::ftol(stop_short as f64 / radius as f64) };
    tolerance as u32
}

pub fn compute_step_tolerance(w: &mut [u32]) -> Checked<()> {
    check(w)?;
    let (stop, radius) = (f32::from_bits(get(w, 0x68)), f32::from_bits(get(w, 0x04)));
    set(w, 0x6c, step_tolerance(stop, radius));
    Ok(())
}

/// A float word through / : a signalling NaN comes out quiet (the invalid
/// operation is masked), everything else as it was (denormals too: the x87 keeps them).
fn through_x87(bits: u32) -> u32 {
    if f32::from_bits(bits).is_nan() { bits | 0x0040_0000 } else { bits }
}

pub fn swap_ends(w: &mut [u32]) -> Checked<()> {
    check(w)?;
    for (a, b) in [(0x5c, 0x44), (0x60, 0x48), (0x64, 0x4c), (0x68, 0x50)] {
        let held = through_x87(get(w, a));
        set(w, a, through_x87(get(w, b)));
        set(w, b, held);
    }
    w.swap(0x70 / 4, 0x54 / 4);
    Ok(())
}

/// A [`Heap`] over plain memory for tests and tsl-sim: blocks by address, frees recorded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blocks {
    pub blocks: std::collections::BTreeMap<u32, Vec<u32>>,
    pub freed: Vec<u32>,
}

impl Heap for Blocks {
    fn free(&mut self, at: u32) {
        self.freed.push(at);
    }

    fn word(&self, at: u32, index: u32) -> Option<u32> {
        self.blocks.get(&at)?.get(index as usize).copied()
    }

    fn set_word(&mut self, at: u32, index: u32, value: u32) -> Option<()> {
        *self.blocks.get_mut(&at)?.get_mut(index as usize)? = value;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dirty(seed: u32) -> Vec<u32> {
        let mut x = seed | 1;
        (0..WORDS)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x
            })
            .collect()
    }

    #[test]
    fn the_constructor_leaves_the_records_defaults() {
        let mut w = dirty(7);
        w[0x100 / 4] = 0xaabb_ccdd;
        w[0x1a0 / 4] = 0x1122_3344;
        let mut heap = Blocks::default();
        construct(&mut w, &mut heap).unwrap();
        assert!(heap.freed.is_empty(), "is zeroed before the reset tests it");
        for (offset, value) in [
            (0x34, INVALID),
            (0x04, F0_6),
            (0x08, F0_6),
            (0x10, F0_6),
            (0x14, F0_5),
            (0x2c, INVALID),
            (0x30, INVALID),
            (0x88, 1),
            (0xbc, INVALID),
            (0x114, F1),
            (0x164, F700),
            (0x190, 700),
            (0x1d4, F100000),
            (0x1a4, u32::MAX),
            (0x1a8, u32::MAX),
            (0x1e0, 1),
            (0x254, INVALID),
            (0x264, INVALID),
            (0x38, INVALID),
            (0x18c, 0),
        ] {
            assert_eq!(get(&w, offset), value, "+{offset:#x}");
        }
        assert_eq!(w[0x100 / 4], 0xaabb_cc00);
        assert_eq!(w[0x1a0 / 4], 0x1122_3300);
        assert_eq!(w[0x18 / 4], dirty(7)[0x18 / 4]);
        assert_eq!(w[0x15c / 4], dirty(7)[0x15c / 4]);
    }

    #[test]
    fn the_reset_frees_a_set_grid_path() {
        let mut w = dirty(3);
        w[99] = 0x1234_5678;
        let mut heap = Blocks::default();
        initialize(&mut w, &mut heap).unwrap();
        assert_eq!(heap.freed, [0x1234_5678]);
        assert_eq!(w[99], 0);
    }

    #[test]
    fn the_end_of_a_path_frees_in_order() {
        let mut w = vec![0u32; WORDS];
        let mut heap = Blocks::default();
        let mut next = 0x1000u32;
        let mut fill = |w: &mut Vec<u32>, offset: usize| {
            next += 0x100;
            w[offset / 4] = next;
            next
        };
        let fields = [0xb8, 0xac, 0xb0, 0x18c, 0x90, 0x98, 0xc4, 0xc8, 0xd0, 0xd4, 0xe8, 0xec, 0xf4, 0x1d8];
        let addresses: Vec<u32> = fields.iter().map(|&f| fill(&mut w, f)).collect();
        let list = 0x9000;
        w[0xf0 / 4] = list;
        w[0xe4 / 4] = 3;
        heap.blocks.insert(list, vec![0x8000, 0, 0x8100]);
        w[0x84 / 4] = 1;
        w[0x1d4 / 4] = 0x1234;
        reset_at_end_of_path(&mut w, &mut heap).unwrap();
        let a = |f: usize| addresses[fields.iter().position(|&x| x == f).unwrap()];
        let want = vec![a(0xb8), a(0xac), a(0xb0), a(0x18c), a(0x90), a(0x98), a(0xc4), a(0xc8), a(0xd0), a(0xd4), 0x8000, 0x8100, a(0xe8), a(0xec), list, a(0xf4), a(0x1d8)];
        assert_eq!(heap.freed, want);
        assert_eq!(heap.blocks[&list], [0, 0, 0], "the list's entries are nulled before it is freed");
        for f in fields.iter().copied().chain([0xf0, 0xe4, 0x84]) {
            assert_eq!(get(&w, f), 0, "+{f:#x}");
        }
        assert_eq!(get(&w, 0x88), 1);
        // The grid reset's 100000.0 is overwritten by the graph reset's FLT_MAX.
        assert_eq!(get(&w, 0x1d4), FLT_MAX);
        assert_eq!(get(&w, 0x20c), F700);
        assert_eq!(get(&w, 0x114), F1);
    }

    /// frees the first nine fields without nulling them (the record is going away).
    #[test]
    fn release_all_leaves_the_first_nine_fields() {
        let mut w = vec![0u32; WORDS];
        for (k, f) in [0x90, 0x98, 0xac, 0xb0, 0xb8, 0xc4, 0xc8, 0xd0, 0xd4, 0xe8, 0xec, 0x16c, 0x238, 0x1ac, 0x21c, 0x228, 0x22c].into_iter().enumerate() {
            w[f / 4] = 0x100 * (k as u32 + 1);
        }
        w[0x218 / 4] = 5;
        let mut heap = Blocks::default();
        release_all(&mut w, &mut heap).unwrap();
        assert_eq!(heap.freed.len(), 17);
        assert_eq!(get(&w, 0x90), 0x100);
        assert_eq!(get(&w, 0xd4), 0x900);
        for f in [0xe8, 0xec, 0x16c, 0x238, 0x1ac, 0x21c, 0x228, 0x22c, 0x218] {
            assert_eq!(get(&w, f), 0, "+{f:#x}");
        }
    }

    #[test]
    fn a_negative_node_count_frees_no_node() {
        let mut w = vec![0u32; WORDS];
        w[0xf0 / 4] = 0x40;
        w[0xe4 / 4] = u32::MAX;
        let mut heap = Blocks::default();
        free_tile_nodes(&mut w, &mut heap).unwrap();
        assert_eq!(heap.freed, [0x40]);
        // An unreadable list declines.
        let mut w = vec![0u32; WORDS];
        w[0xf0 / 4] = 0x40;
        w[0xe4 / 4] = 1;
        assert_eq!(free_tile_nodes(&mut w, &mut Blocks::default()), Err(Bad));
    }

    #[test]
    fn swap_ends_exchanges_the_goal_and_the_start() {
        let mut w: Vec<u32> = (0..WORDS as u32).collect();
        swap_ends(&mut w).unwrap();
        for (a, b) in [(0x5c, 0x44), (0x60, 0x48), (0x64, 0x4c), (0x68, 0x50), (0x70, 0x54)] {
            assert_eq!((get(&w, a), get(&w, b)), ((b / 4) as u32, (a / 4) as u32));
        }
        assert_eq!(get(&w, 0x6c), 0x6c / 4);
    }

    #[test]
    fn swap_ends_quiets_a_signalling_nan_in_the_floats_only() {
        let mut w = vec![0u32; WORDS];
        set(&mut w, 0x44, 0x7f88_8cc3);
        set(&mut w, 0x5c, 0xff80_0001);
        set(&mut w, 0x60, 0x0000_0001);
        set(&mut w, 0x54, 0x7f80_0001);
        swap_ends(&mut w).unwrap();
        assert_eq!(get(&w, 0x5c), 0x7fc8_8cc3);
        assert_eq!(get(&w, 0x44), 0xffc0_0001);
        assert_eq!(get(&w, 0x48), 1);
        assert_eq!(get(&w, 0x70), 0x7f80_0001);
    }


}
