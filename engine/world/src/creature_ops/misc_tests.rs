use std::collections::HashMap;

use super::*;
use crate::creature_ops::Left;

const ME: u32 = 0x10;

#[test]
fn the_ambient_state_of_three_animations() {
    // : 4 or 3 with 0x279b, 0x2785 or 0x28a0 is 0xe; anything else as given.
    assert_eq!(ambient_animation_state(4, 0x279b), 0xe);
    assert_eq!(ambient_animation_state(3, 0x28a0), 0xe);
    assert_eq!(ambient_animation_state(3, 0x2785), 0xe);
    assert_eq!(ambient_animation_state(5, 0x279b), 5);
    assert_eq!(ambient_animation_state(4, 0x2710), 4);
}

#[test]
fn injured_is_below_a_fifth_of_the_maximum() {
    // : 0: a fifth exactly isn't injured (the ratio
    // 0.2 as a float is the constant); set never is; 0/0 (NaN) isn't; -1/0 (-inf) is.
    assert!(is_injured(0, 19, 100));
    assert!(!is_injured(0, 20, 100));
    assert!(!is_injured(1, 1, 100));
    assert!(!is_injured(0, 0, 0));
    assert!(is_injured(0, -1, 0));
    assert!(!is_injured(0, 1, 0));
    assert!(is_injured(0, -5, 10));
}

#[test]
fn cutting_the_waypoint_path() {
    let c = cut_waypoint_path(0xff, 3, 10, [1, 2, 3], [4, 5, 6]);
    assert_eq!(c, WaypointCut { cut: 1, counter: 0, word_fc: 0, half: -4, position: [1, 2, 3], orientation: [4, 5, 6] });
}

#[derive(Default)]
struct Panel {
    open: Option<u32>,
    types: HashMap<u32, u8>,
    items: Vec<u32>,
    placeables: Vec<u32>,
    calls: Vec<String>,
}

impl Panels for Panel {
    fn id(&mut self) -> Answer<u32> {
        Ok(ME)
    }
    fn open_container(&mut self) -> Answer<Option<u32>> {
        Ok(self.open)
    }
    fn object_type(&mut self, id: u32) -> Answer<Option<u8>> {
        Ok(self.types.get(&id).copied())
    }
    fn is_item(&mut self, id: u32) -> Answer<bool> {
        Ok(self.items.contains(&id))
    }
    fn is_placeable(&mut self, id: u32) -> Answer<bool> {
        Ok(self.placeables.contains(&id))
    }
    fn close_item(&mut self, id: u32, closer: u32) -> Answer<()> {
        self.calls.push(format!("CSWSItem::CloseInventory {id:#x} {closer:#x} 1"));
        Ok(())
    }
    fn close_placeable(&mut self, id: u32, closer: u32) -> Answer<()> {
        self.calls.push(format!("CSWSPlaceable::CloseInventory {id:#x} {closer:#x} 1"));
        Ok(())
    }
}

#[test]
fn auto_close_gui_panels_closes_the_open_container() {
    let mut p = Panel { open: Some(0x40), types: HashMap::from([(0x40, 9), (0x41, 6), (0x42, 4)]), items: vec![0x41], placeables: vec![0x40], ..Panel::default() };
    auto_close_gui_panels(&mut p).unwrap();
    p.open = Some(0x41);
    auto_close_gui_panels(&mut p).unwrap();
    for open in [Some(0x42), Some(0x7f00_0000), None, Some(0x99)] {
        p.open = open;
        auto_close_gui_panels(&mut p).unwrap();
    }
    assert_eq!(p.calls, ["CSWSPlaceable::CloseInventory 0x40 0x10 1", "CSWSItem::CloseInventory 0x41 0x10 1"]);
}

#[test]
fn force_move_to_point_builds_the_jumps_node() {
    let r = MoveRequest { group: 7, word_8: 0x55, point: [1, 2, 3], object: INVALID };
    let n = force_move_node(&r);
    assert_eq!(
        n,
        JumpNode { action: 5, group: 7, word_70: 1, params: vec![(2, 1), (2, 2), (2, 3), (3, 0x55), (1, 1), (2, 0x3f80_0000), (2, 0)] }
    );
    let r = MoveRequest { object: 0x66, ..r };
    assert_eq!(force_move_node(&r), JumpNode { action: 0x30, group: 7, word_70: 1, params: vec![(3, 0x66), (1, 1)] });
    let mut ran = Vec::new();
    assert_eq!(
        force_move_to_point(&r, |n| {
            ran.push(n.action);
            Ok(())
        }),
        Ok(1)
    );
    assert_eq!(ran, [0x30]);
    assert_eq!(force_move_to_point(&r, |_| Err(Left("no jump"))), Err(Left("no jump")));
}

#[test]
fn the_request_reset_and_the_float_list() {
    assert_eq!(REQUEST_RESET, RequestReset { words: [0xffff; 3], point: [0; 3], object: 0x7f00_0000, word_8: 0xffff_ffff });
    // : size == capacity grows to 16, then doubles; fld/fstp quiets a signalling NaN.
    let mut l = FloatList::default();
    l.add(1f32.to_bits());
    assert_eq!(l.capacity, 16);
    for _ in 0..15 {
        l.add(0);
    }
    assert_eq!(l.capacity, 16);
    l.add(0x7f80_0001);
    assert_eq!((l.capacity, l.data.len(), l.data[16]), (32, 17, 0x7fc0_0001));
    assert_eq!(x87_float(0x7fc0_0000), 0x7fc0_0000);
    assert_eq!(x87_float(0x7f80_0000), 0x7f80_0000, "infinity stays");
}

#[derive(Default)]
struct Fx {
    effects: Vec<EffectView>,
    starts: HashMap<u16, u16>,
    stats: bool,
    good_evil: i16,
    byte_511: u8,
    feat: bool,
    calls: Vec<String>,
}

impl Effects for Fx {
    fn id(&mut self) -> Answer<u32> {
        Ok(ME)
    }
    fn effects(&mut self) -> Answer<Vec<EffectView>> {
        Ok(self.effects.clone())
    }
    fn effect_start(&mut self, offset: u16) -> Answer<u16> {
        Ok(self.starts.get(&offset).copied().unwrap_or(0))
    }
    fn remove_effect_by_id(&mut self, id: u64) -> Answer<()> {
        self.effects.retain(|e| e.id != id);
        self.calls.push(format!("remove {id}"));
        Ok(())
    }
    fn apply_effect(&mut self, effect: MadeEffect) -> Answer<()> {
        let e = &effect.effect;
        self.calls.push(format!("apply {:#x} duration {} creator {:#x} ints {:?} {:?} {:?}", e.kind, e.duration_type, e.creator, e.ints, effect.with_id, effect.spell));
        Ok(())
    }
    fn has_stats(&mut self) -> Answer<bool> {
        Ok(self.stats)
    }
    fn good_evil(&mut self) -> Answer<i16> {
        Ok(self.good_evil)
    }
    fn byte_511(&mut self) -> Answer<u8> {
        Ok(self.byte_511)
    }
    fn has_feat(&mut self, feat: u16) -> Answer<bool> {
        self.calls.push(format!("HasFeat {feat:#x}"));
        Ok(self.feat)
    }
}

fn fx(id: u64, kind: u16) -> EffectView {
    EffectView { id, kind, ..EffectView::default() }
}

#[test]
fn the_alignments_effects() {
    let mut f = Fx { stats: true, effects: vec![fx(1, 0x6c), fx(2, 0x6c), fx(3, 0x6d)], ..Fx::default() };
    update_alignment_effects(&mut f).unwrap();
    assert_eq!(f.calls, ["remove 1", "remove 3", "apply 0x6d duration 4 creator 0x10 ints None Some(-1)"]);
    let mut f = Fx { stats: true, good_evil: 100, effects: vec![fx(1, 0x6c)], ..Fx::default() };
    update_alignment_effects(&mut f).unwrap();
    assert_eq!(f.calls, ["remove 1", "apply 0x6c duration 4 creator 0x10 ints None Some(-1)"]);
    let mut f = Fx { stats: true, good_evil: 50, effects: vec![fx(1, 0x6c), fx(3, 0x6d)], ..Fx::default() };
    update_alignment_effects(&mut f).unwrap();
    assert_eq!(f.calls, ["remove 1", "remove 3"]);
    let mut f = Fx { good_evil: 0, effects: vec![fx(1, 0x6c)], ..Fx::default() };
    update_alignment_effects(&mut f).unwrap();
    assert!(f.calls.is_empty(), "no stats");
}

#[test]
fn the_concealments_lost() {
    // from : type 0x2f with integer 0 of 1 and every 0x3f removed (the index
    // stays), others stepped over, the walk ends past type 0x3f.
    let mut f = Fx { starts: HashMap::from([(0x14c, 1)]), ..Fx::default() };
    f.effects = vec![
        fx(1, 0x2f),
        EffectView { int0: 1, ..fx(2, 0x2f) },
        EffectView { int0: 2, ..fx(3, 0x2f) },
        fx(4, 0x3f),
        fx(5, 0x3f),
        fx(6, 0x40),
        fx(7, 0x3f),
    ];
    remove_concealment(&mut f).unwrap();
    assert_eq!(f.calls, ["remove 2", "remove 4", "remove 5"]);
}

#[test]
fn the_stealth_refresh() {
    // : 1 and no feat 0xc5 adds a new 0x3b (duration 4, 0, integer 0
    // one) after both walks; the walks restart at their start index after each removal.
    let mut f = Fx { byte_511: 1, starts: HashMap::from([(0x16c, 0), (0x16e, 0)]), ..Fx::default() };
    f.effects = vec![
        EffectView { subtype: 4, creator: ME, ..fx(1, 0x1d) },
        EffectView { subtype: 4, creator: 0x99, ..fx(2, 0x1d) },
        EffectView { subtype: 4, int0: 1, ..fx(3, 0x3b) },
        EffectView { subtype: 1, int0: 1, ..fx(4, 0x3b) },
        EffectView { subtype: 4, int0: 1, ..fx(5, 0x3b) },
    ];
    refresh_stealth(&mut f).unwrap();
    assert_eq!(
        f.calls,
        ["HasFeat 0xc5", "remove 3", "remove 5", "remove 1", "apply 0x3b duration 4 creator 0x10 ints [(0, 1)] Some(0) None"]
    );
    // The feat: no new effect; not 1: HasFeat isn't asked.
    let mut f = Fx { byte_511: 1, feat: true, ..Fx::default() };
    refresh_stealth(&mut f).unwrap();
    assert_eq!(f.calls, ["HasFeat 0xc5"]);
    let mut f = Fx::default();
    refresh_stealth(&mut f).unwrap();
    assert!(f.calls.is_empty());
}
