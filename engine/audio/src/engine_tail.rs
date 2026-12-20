/// One 16-byte slot of a voice pool: +0 the source it holds (null: free), +8 the reserved flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Slot {
    /// The held source's priority group, None for a free slot.
    pub source_group: Option<u8>,
    pub reserved: bool,
}

/// What a pool's choice came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// gave no group record.
    None,
    /// The first free, unreserved slot (its address is returned at once).
    Free(usize),
    /// No free slot and no source of a lower priority to give way: the game's `local_d == 0` answer, 0.
    Nothing,
    /// The slot whose source has the largest priority number above the request's (the first of equals): the source is
    /// shut down or handed on (see `steal_ops`) and the slot returned.
    Steal(usize),
}

/// : the priority group record of `group`, 0x17 when `group` is at or past the table's count
/// the record's priority is its byte +6. `priority` answers by record index.
pub fn group_record(count: u8, group: u8) -> u8 {
    if count <= group { 0x17 } else { group }
}

pub fn pick_slot(slots: &[Slot], count: u8, group: u8, priority: impl Fn(u8) -> Option<u8>) -> Pick {
    let Some(mine) = priority(group_record(count, group)) else { return Pick::None };
    let mut best = 0u8;
    let mut best_slot = 0usize;
    for (i, slot) in slots.iter().enumerate() {
        if slot.reserved {
            continue;
        }
        let Some(held) = slot.source_group else { return Pick::Free(i) };
        if let Some(theirs) = priority(group_record(count, held))
            && mine < theirs
            && best < theirs
        {
            best = theirs;
            best_slot = i;
        }
    }
    if best == 0 { Pick::Nothing } else { Pick::Steal(best_slot) }
}

pub fn pool_a_len(byte_2c: u8) -> usize {
    usize::from(byte_2c) / 2
}

/// What is done to the source taken out of its slot (the code after the loop).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// CExoSoundSourceInternal::ShutDownSource(0) on the source's internal.
    ShutDownSource,
    /// when the source's field 9 is set.
    Finish,
    /// CExoLinkedListInternal::AddHead (a source still playing that the list does not hold).
    AddHead,
    /// The source's deleting destructor (stopped and not in the list).
    Delete,
}

/// The victim's handling: `internal_clear` is `source[10] == 0`, `has_hook` `source[9] != 0`, `playing` the answer of
/// CExoSoundSourceInternal::IsPlaying, `listed` that of CExoLinkedListInternal::Contains.
pub fn steal_ops(internal_clear: bool, has_hook: bool, playing: bool, listed: bool) -> Vec<Op> {
    let mut ops = Vec::new();
    if internal_clear {
        ops.push(Op::ShutDownSource);
        if has_hook {
            ops.push(Op::Finish);
        }
    } else if playing {
        if !listed {
            ops.push(Op::AddHead);
        }
    } else if !listed {
        ops.push(Op::Delete);
    }
    ops
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ListenerState {
    pub forward: [f32; 3],
    pub up: [f32; 3],
    pub position: [f32; 3],
}

/// operator== on two vectors: three `fucompp` tests, so a NaN is never equal.
fn same(a: [f32; 3], b: [f32; 3]) -> bool {
    a[0] == b[0] && a[1] == b[1] && a[2] == b[2]
}

/// The z the listener calls take: the f32 times -1.0.
#[allow(clippy::neg_multiply)]
fn negated(z: f32) -> f32 {
    z * -1.0
}

impl ListenerState {
    /// SetListenerOrientation: unless both vectors equal the stored ones, they are stored and Miles'
    /// `AIL_set_listener_3D_orientation(handle, f.x, f.y, f.z * -1.0, u.x, u.y, u.z * -1.0)` is returned.
    pub fn set_orientation(&mut self, forward: [f32; 3], up: [f32; 3]) -> Option<[f32; 6]> {
        if same(self.forward, forward) && same(self.up, up) {
            return None;
        }
        self.forward = forward;
        self.up = up;
        Some([forward[0], forward[1], negated(forward[2]), up[0], up[1], negated(up[2])])
    }

    /// : unless the position equals the stored one, it is stored and
    /// `AIL_set_listener_3D_position(handle, x, y, z * -1.0)` is returned.
    pub fn set_position(&mut self, position: [f32; 3]) -> Option<[f32; 3]> {
        if same(self.position, position) {
            return None;
        }
        self.position = position;
        Some([position[0], position[1], negated(position[2])])
    }
}

/// CExoSound::SetListenerOrientation and : the wrappers call the internal only when
/// the CExoSound has one (`*this!= 0`).
pub fn wrapper_calls_internal(has_internal: bool) -> bool {
    has_internal
}

pub fn rolloff_args(provider: u32, factor: f32) -> (u32, f32) {
    (provider, factor)
}

pub fn return_zero_getter(_has_internal: bool) -> u32 {
    0
}

pub fn internal_e0(internal: Option<u32>) -> u32 {
    internal.unwrap_or(0)
}

// --- the constructors (package cli-scr-dev-menus-engine-tail-3) -------------------------------------------------------

/// CExoSoundInternal's size: the block CExoSound's constructor asks operator new for (0x128 bytes).
pub const SIZE: usize = 0x128;

pub mod off {
    /// Float 1.0: the factor the sound's volume is multiplied by (the music duck, `SoundSystem::duck`).
    pub const DUCK: usize = 0x00;
    pub const LISTS: usize = 0x38;
    pub const LISTENER: usize = 0x84;
    pub const SIX_TENTHS: usize = 0x6c;
    /// The CExoArrayList (constructed with 0).
    pub const ARRAY_LIST: usize = 0xe4;
    pub const TIMER_MS: usize = 0xf0;
    pub const STATE: usize = 0xf4;
}

pub const SIX_TENTHS: u32 = 0x3f19_999a;

pub trait CtorHost {
    fn linked_list(&mut self, at: usize);
    fn array_list(&mut self, at: usize, arg: u32);
    fn load_priority_groups(&mut self);
    fn ail_set_preference(&mut self, index: u32, value: u32);
    /// CExoTimers::GetHighResolutionTimer: the 64 bit count.
    fn high_resolution_timer(&mut self) -> u64;
    /// The store (the pause flag `SoundSystem::paused`).
    fn clear_paused(&mut self);
    fn state_default(&mut self) -> u32;
}

fn put32(b: &mut [u8; SIZE], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

pub fn construct(b: &mut [u8; SIZE], h: &mut dyn CtorHost) {
    for at in [0x38, 0x3c, 0x40, 0x44, 0x48, 0x4c] {
        h.linked_list(at);
    }
    for at in (0x84..0xa8).step_by(4) {
        put32(b, at, 0);
    }
    h.array_list(off::ARRAY_LIST, 0);
    let one = 1.0f32.to_bits();
    put32(b, off::DUCK, one);
    for at in [0x34, 0x30, 0xd4, 0x0c, 0x50] {
        put32(b, at, 0);
    }
    b[0x2e] = 0;
    put32(b, 0x5c, 0);
    h.load_priority_groups();
    for at in [0x68, 0x80, 0x7c, 0x78, 0x74, 0x70] {
        put32(b, at, one);
    }
    for at in [0x60, 0x58, 0x54, 0x10] {
        put32(b, at, 0);
    }
    put32(b, 0x64, one);
    b[0x2d] = 0;
    b[0x2c] = 0;
    put32(b, off::SIX_TENTHS, SIX_TENTHS);
    put32(b, 0x04, 1);
    put32(b, 0x08, 1);
    b[0x14] = 0;
    h.ail_set_preference(3, 0x40);
    put32(b, 0xe0, 0);
    for at in [0x18, 0x1c, 0x20] {
        put32(b, at, one);
    }
    put32(b, 0x24, 0);
    put32(b, 0x28, one);
    let ms = (h.high_resolution_timer() / 1000) as u32;
    put32(b, off::TIMER_MS, ms);
    put32(b, 0xa8, 0);
    put32(b, 0xac, 1);
    put32(b, 0xc4, 3);
    for at in [0xb0, 0xb4, 0xb8, 0xbc, 0xc0, 0xc8, 0xcc, 0xd0] {
        put32(b, at, 0);
    }
    h.clear_paused();
    let state = h.state_default();
    put32(b, off::STATE, state);
    for at in [0x11c, 0x120, 0x124] {
        put32(b, at, 0);
    }
}

/// What CExoSound's constructor calls besides the internal's: the gate, allocator, the internal's constructor and Initialize.
pub trait SoundHost {
    /// The dword at.
    fn gate(&mut self) -> u32;
    /// : the block, None when the allocation fails.
    fn new_internal(&mut self) -> Option<u32>;
    /// CExoSoundInternal::CExoSoundInternal on the block.
    fn construct_internal(&mut self, internal: u32) -> u32;
    fn initialize(&mut self, internal: u32, a: u8, b: u8, c: u32, d: u32);
}

pub fn exo_sound_new(h: &mut dyn SoundHost, a: u8, b: u8, c: u32, d: u32) -> u32 {
    if h.gate() != 0 {
        return 0;
    }
    let internal = match h.new_internal() {
        Some(block) => h.construct_internal(block),
        None => 0,
    };
    if internal != 0 {
        h.initialize(internal, a, b, c, d);
    }
    internal
}
#[cfg(test)]
mod tests {
    use super::*;

    fn prio(table: &[u8]) -> impl Fn(u8) -> Option<u8> + '_ {
        move |g| table.get(usize::from(g)).copied()
    }

    #[test]
    fn a_group_past_the_count_is_record_0x17() {
        assert_eq!(group_record(24, 5), 5);
        assert_eq!(group_record(24, 23), 23);
        assert_eq!(group_record(24, 24), 0x17);
        assert_eq!(group_record(24, 255), 0x17);
        assert_eq!(group_record(0, 0), 0x17);
    }

    /// The loop of : a free slot is returned at once, in slot order, a reserved slot skipped even when it is
    /// free; busy slots are weighed only when their source's priority number is larger than the request's.
    #[test]
    fn a_free_slot_is_taken_in_order() {
        let table = [1u8, 5, 5, 9];
        let slots = [Slot { source_group: Some(3), reserved: false }, Slot { source_group: None, reserved: true }, Slot { source_group: None, reserved: false }];
        assert_eq!(pick_slot(&slots, 4, 0, prio(&table)), Pick::Free(2));
        // The request's record missing: the engine returns 0.
        assert_eq!(pick_slot(&slots, 4, 0, |_| None), Pick::None);
    }

    /// The victim has the largest priority number above the request's; of equal numbers the first slot wins (`local_d <
    /// bVar1` is strict); nothing above: 0 (and a request of the worst priority steals nothing).
    #[test]
    fn the_victim_is_the_first_of_the_largest_priority_numbers() {
        let table = [1u8, 5, 5, 9, 9];
        let busy = |g| Slot { source_group: Some(g), reserved: false };
        let slots = [busy(1), busy(3), busy(4), busy(2)];
        assert_eq!(pick_slot(&slots, 5, 0, prio(&table)), Pick::Steal(1), "9 and 9: the first");
        let slots = [busy(1), busy(2), busy(1)];
        assert_eq!(pick_slot(&slots, 5, 3, prio(&table)), Pick::Nothing, "nobody worse than a 9");
        assert_eq!(pick_slot(&slots, 5, 2, prio(&table)), Pick::Nothing, "equal is not worse");
        assert_eq!(pick_slot(&slots, 5, 0, prio(&table)), Pick::Steal(0), "three 5s under a 1: the first");
        // A reserved busy slot is never the victim.
        let slots = [Slot { source_group: Some(3), reserved: true }, busy(1)];
        assert_eq!(pick_slot(&slots, 5, 0, prio(&table)), Pick::Steal(1));
        // A source's group past the count counts as record 0x17: with that record's number.
        let mut table23 = vec![1u8; 24];
        table23[0x17] = 8;
        let slots = [Slot { source_group: Some(200), reserved: false }];
        assert_eq!(pick_slot(&slots, 24, 0, prio(&table23)), Pick::Steal(0));
        assert_eq!(pick_slot(&[], 24, 0, prio(&table23)), Pick::Nothing);
    }

    #[test]
    fn the_pool_sizes_and_the_victims_handling() {
        assert_eq!((pool_a_len(0), pool_a_len(1), pool_a_len(33), pool_a_len(255)), (0, 0, 16, 127));
        assert_eq!(steal_ops(true, false, false, false), [Op::ShutDownSource]);
        assert_eq!(steal_ops(true, true, true, true), [Op::ShutDownSource, Op::Finish]);
        assert_eq!(steal_ops(false, true, true, false), [Op::AddHead]);
        assert_eq!(steal_ops(false, true, true, true), []);
        assert_eq!(steal_ops(false, false, false, false), [Op::Delete]);
        assert_eq!(steal_ops(false, false, false, true), []);
    }

    /// and : a vector equal to the stored one sends nothing; the z of each goes to Miles times -1.0
    /// both vectors are stored when either differs; a NaN never equals itself.
    #[test]
    fn the_listener_is_set_only_when_it_changes() {
        let mut l = ListenerState::default();
        assert_eq!(l.set_orientation([0.0; 3], [0.0; 3]), None);
        assert_eq!(l.set_orientation([1.0, 2.0, 3.0], [0.0, 0.0, 1.0]), Some([1.0, 2.0, -3.0, 0.0, 0.0, -1.0]));
        assert_eq!(l.set_orientation([1.0, 2.0, 3.0], [0.0, 0.0, 1.0]), None);
        assert_eq!(l.set_orientation([1.0, 2.0, 3.0], [0.0, 1.0, 1.0]), Some([1.0, 2.0, -3.0, 0.0, 1.0, -1.0]), "the up vector alone");
        assert_eq!((l.forward, l.up), ([1.0, 2.0, 3.0], [0.0, 1.0, 1.0]));
        assert_eq!(l.set_position([4.0, 5.0, 0.0]), Some([4.0, 5.0, -0.0]));
        assert!(l.set_position([4.0, 5.0, 0.0]).is_none());
        assert!(l.set_position([4.0, 5.0, -0.0]).is_none(), "-0.0 equals 0.0");
        let nan = [f32::NAN, 0.0, 0.0];
        assert!(l.set_position(nan).is_some());
        assert!(l.set_position(nan).is_some(), "NaN is never equal");
        assert_eq!(l.set_position([0.0, 0.0, 2.5]).unwrap()[2], -2.5);
    }

    #[test]
    fn the_one_liners() {
        assert!(wrapper_calls_internal(true) && !wrapper_calls_internal(false));
        assert_eq!(rolloff_args(7, 1.0), (7, 1.0));
        assert_eq!((return_zero_getter(true), return_zero_getter(false)), (0, 0));
        assert_eq!((internal_e0(Some(0xe0)), internal_e0(None)), (0xe0, 0));
    }
}

#[cfg(test)]
mod ctor_tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        log: Vec<String>,
        gate: u32,
        alloc_ok: bool,
        timer: u64,
        state: u32,
    }

    impl CtorHost for Host {
        fn linked_list(&mut self, _at: usize) {
            self.log.push("list".into());
        }
        fn array_list(&mut self, _at: usize, arg: u32) {
            self.log.push(format!("array {arg}"));
        }
        fn load_priority_groups(&mut self) {
            self.log.push("groups".into());
        }
        fn ail_set_preference(&mut self, index: u32, value: u32) {
            self.log.push(format!("ail {index} {value:#x}"));
        }
        fn high_resolution_timer(&mut self) -> u64 {
            self.log.push("timer".into());
            self.timer
        }
        fn clear_paused(&mut self) {
            self.log.push("paused := 0".into());
        }
        fn state_default(&mut self) -> u32 {
            self.state
        }
    }

    impl SoundHost for Host {
        fn gate(&mut self) -> u32 {
            self.log.push("gate".into());
            self.gate
        }
        fn new_internal(&mut self) -> Option<u32> {
            self.log.push("new 0x128".into());
            self.alloc_ok.then_some(0x1000)
        }
        fn construct_internal(&mut self, internal: u32) -> u32 {
            self.log.push(format!("construct {internal:#x}"));
            internal
        }
        fn initialize(&mut self, internal: u32, a: u8, b: u8, c: u32, d: u32) {
            self.log.push(format!("initialize {internal:#x} {a} {b} {c} {d}"));
        }
    }

    fn dirty() -> [u8; SIZE] {
        std::array::from_fn(|i| (i as u8).wrapping_mul(37).wrapping_add(0xa5))
    }

    fn word(b: &[u8; SIZE], at: usize) -> u32 {
        u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
    }

    /// The calls in the game's order: the six lists, the array list (after the vectors, before the first fields), LoadPriorityGroups, Miles'
    /// preference, the timer.
    #[test]
    fn the_constructor_calls_in_order() {
        let mut b = dirty();
        let mut h = Host { timer: 12_345_678, ..Default::default() };
        construct(&mut b, &mut h);
        assert_eq!(h.log, ["list", "list", "list", "list", "list", "list", "array 0", "groups", "ail 3 0x40", "timer", "paused := 0"]);
    }

    #[test]
    fn the_constructor_writes_its_fields_and_leaves_the_rest() {
        let before = dirty();
        let mut b = before;
        let mut h = Host { timer: 12_345_678_901, state: 0x1234_5678, ..Default::default() };
        construct(&mut b, &mut h);
        let one = 0x3f80_0000u32;
        let mut want: Vec<(usize, u32)> = Vec::new();
        // The floats 1.0.
        for at in [0x00, 0x18, 0x1c, 0x20, 0x28, 0x64, 0x68, 0x70, 0x74, 0x78, 0x7c, 0x80] {
            want.push((at, one));
        }
        want.push((0x6c, 0x3f19_999a));
        want.push((0x04, 1));
        want.push((0x08, 1));
        want.push((0xac, 1));
        want.push((0xc4, 3));
        // The dwords 0.
        for at in [0x0c, 0x10, 0x24, 0x30, 0x34, 0x50, 0x54, 0x58, 0x5c, 0x60, 0xa8, 0xb0, 0xb4, 0xb8, 0xbc, 0xc0, 0xc8, 0xcc, 0xd0, 0xd4, 0xe0, 0x11c, 0x120, 0x124] {
            want.push((at, 0));
        }
        // The listener's three vectors.
        for at in (0x84..0xa8).step_by(4) {
            want.push((at, 0));
        }
        want.push((0xf0, (12_345_678_901u64 / 1000) as u32));
        want.push((0xf4, 0x1234_5678));
        let mut expected = before;
        for &(at, v) in &want {
            expected[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        for at in [0x14, 0x2c, 0x2d, 0x2e] {
            expected[at] = 0;
        }
        // A byte store leaves its dword's other bytes: the dirty ones stay.
        assert_eq!(b[..], expected[..]);
        // And the words in the gaps are untouched here.
        for at in [0x38, 0x3c, 0x40, 0x44, 0x48, 0x4c, 0xe4, 0xe8, 0xec, 0xf8, 0xfc, 0x100, 0x104, 0x108, 0x10c, 0x110, 0x114, 0x118] {
            assert_eq!(word(&b, at), word(&before, at), "+{at:#x}");
        }
    }

    /// The timer is the 64 bit count divided by 1000 (`__aulldiv`) and its low dword stored: a count past 2^42 loses its high bits.
    #[test]
    fn the_timer_is_stored_in_milliseconds_truncated_to_a_dword() {
        for (count, ms) in [(0u64, 0u32), (999, 0), (1000, 1), (4_294_967_296_000, 0), (4_294_967_297_999, 1), (u64::MAX, (u64::MAX / 1000) as u32)] {
            let mut b = dirty();
            construct(&mut b, &mut Host { timer: count, ..Default::default() });
            assert_eq!(word(&b, off::TIMER_MS), ms, "{count}");
        }
    }

    /// : a closed gate stores nothing; an open one allocates 0x128 bytes, constructs and Initializes with the
    /// arguments in the game's order (two bytes, two dwords); a failed allocation initializes nothing.
    #[test]
    fn the_sound_constructor_is_gated() {
        let mut h = Host { gate: 1, alloc_ok: true, ..Default::default() };
        assert_eq!(exo_sound_new(&mut h, 1, 2, 3, 4), 0);
        assert_eq!(h.log, ["gate"]);
        let mut h = Host { gate: 0, alloc_ok: true, ..Default::default() };
        assert_eq!(exo_sound_new(&mut h, 1, 2, 3, 4), 0x1000);
        assert_eq!(h.log, ["gate", "new 0x128", "construct 0x1000", "initialize 0x1000 1 2 3 4"]);
        let mut h = Host { gate: 0, alloc_ok: false, ..Default::default() };
        assert_eq!(exo_sound_new(&mut h, 1, 2, 3, 4), 0);
        assert_eq!(h.log, ["gate", "new 0x128"]);
        assert_eq!(SIZE, 0x128);
    }
}
