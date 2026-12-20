#![allow(clippy::field_reassign_with_default)]

use super::*;
use crate::ingame_dialog_anim::*;
use std::collections::HashMap;
use tsl_formats::twoda::TwoDA;

#[derive(Clone, Debug, Default)]
struct Obj {
    client: bool,
    creature: bool,
    placeable: bool,
    vf14: bool,
    can_play: bool,
    injured: bool,
    current: u16,
    own: Option<u16>,
}

#[derive(Default)]
struct Fake {
    objects: HashMap<u32, Obj>,
    party: [Option<u32>; 3],
    log: Vec<String>,
    module: bool,
}

impl Fake {
    fn creature(&mut self, id: u32, current: u16) {
        self.objects.insert(id, Obj { client: true, creature: true, can_play: true, current, ..Obj::default() });
    }
    fn placeable(&mut self, id: u32, current: u16, own: u16) {
        self.objects.insert(id, Obj { client: true, placeable: true, current, own: Some(own), ..Obj::default() });
    }
    fn take(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }
}

impl DialogObjects for Fake {
    fn resolves(&self, id: u32) -> bool {
        self.objects.contains_key(&id)
    }
    fn is_client_object(&self, id: u32) -> bool {
        self.objects.get(&id).is_some_and(|o| o.client)
    }
    fn is_creature(&self, id: u32) -> bool {
        self.objects.get(&id).is_some_and(|o| o.creature)
    }
    fn is_placeable(&self, id: u32) -> bool {
        self.objects.get(&id).is_some_and(|o| o.placeable)
    }
    fn vf14(&self, id: u32) -> bool {
        self.objects.get(&id).is_some_and(|o| o.vf14)
    }
    fn can_play(&self, id: u32) -> bool {
        self.objects.get(&id).is_some_and(|o| o.can_play)
    }
    fn is_injured(&self, id: u32) -> bool {
        self.objects.get(&id).is_some_and(|o| o.injured)
    }
    fn current_animation(&self, id: u32) -> u16 {
        self.objects.get(&id).map_or(0, |o| o.current)
    }
    fn set_animation(&mut self, id: u32, animation: u16, keep: bool) {
        self.log.push(format!("set {id} {animation:#x} {}", u8::from(keep)));
    }
    fn add_fire_and_forget(&mut self, id: u32, animation: u16) {
        self.log.push(format!("add_ff {id} {animation:#x}"));
    }
    fn abort_fire_and_forget(&mut self, id: u32) {
        self.log.push(format!("abort_ff {id}"));
    }
    fn remove_all_fire_and_forget(&mut self, id: u32) {
        self.log.push(format!("remove_ff {id}"));
    }
    fn animate_fire_and_forget(&mut self, id: u32) {
        self.log.push(format!("animate_ff {id}"));
    }
    fn look_at_nothing(&mut self, id: u32) {
        self.log.push(format!("look_nothing {id}"));
    }
    fn clear_field_54(&mut self, id: u32) {
        self.log.push(format!("clear54 {id}"));
    }
    fn anim_base_flag(&mut self, id: u32, on: bool) {
        self.log.push(format!("flag {id} {}", u8::from(on)));
    }
    fn placeable_animation(&self, id: u32) -> Option<u16> {
        self.objects.get(&id).and_then(|o| o.own)
    }
    fn party_character(&self, index: usize) -> Option<u32> {
        self.party[index]
    }
}

impl CameraHost for Fake {
    fn module(&mut self) -> bool {
        self.module
    }
    fn prepare_camera(&mut self, arg: u32) {
        self.log.push(format!("prepare_camera {arg}"));
    }
    fn load_camera_model(&mut self, resref: &str) {
        self.log.push(format!("load_camera_model {resref}"));
    }
    fn owner_camera_started(&mut self, owner: u32) {
        self.log.push(format!("owner_camera_started {owner:#x}"));
    }
    fn camera_animation_length(&mut self, animation: u16, time: u32, speaker: u32) -> f32 {
        self.log.push(format!("camera_length {animation} {time} {speaker}"));
        2.5
    }
}

fn table(columns: &[&str], rows: &[&[&str]]) -> TwoDA {
    let mut t = TwoDA::new(columns.iter().map(|c| c.to_string()).collect());
    for (i, r) in rows.iter().enumerate() {
        t.push_row(i.to_string(), r.iter().map(|c| c.to_string()).collect());
    }
    t
}

/// animations.2da rows 0..=7 (Looping, Dialog, FireForget) and DialogAnimations.2da's two rows.
fn tables() -> DialogAnimTables {
    let animations = table(
        &["Looping", "Dialog", "FireForget"],
        &[
            &["0", "0", "0"], // 0
            &["1", "1", "0"], // 1: looping dialogue animation
            &["1", "0", "0"], // 2: looping, not for dialogues
            &["0", "1", "1"], // 3: fire-and-forget dialogue animation
            &["0", "0", "1"], // 4: fire-and-forget, not for dialogues
            &["1", "1", "1"], // 5: both
            &["", "1", ""],   // 6: empty cells
            &["1", "1", "0"], // 7
        ],
    );
    let dialog = table(
        &["Dialog", "FireForget", "Looping", "Overlay"],
        &[
            &["1", "1", "0", "1"], // 10000
            &["1", "0", "1", "0"], // 10001
            &["", "1", "1", "1"],  // 10002: no Dialog cell
        ],
    );
    DialogAnimTables::new(&animations, Some(&dialog))
}

#[test]
fn the_range_tests_are_expected() {
    // : param_1 < 1000 || 0x6bf < param_1 is 0.
    assert!(!camera_animation_range(999) && camera_animation_range(1000) && camera_animation_range(0x6bf) && !camera_animation_range(0x6c0));
    // : param_1 < 0x578 || 0x6bf < param_1 is 0.
    assert!(!camera_animation_loops(0x577) && camera_animation_loops(0x578) && camera_animation_loops(0x6bf) && !camera_animation_loops(0x6c0));
    // : param_1 < 1000 || 0x52f < param_1 is 0.
    assert!(!fire_and_forget_range(999) && fire_and_forget_range(1000) && fire_and_forget_range(0x52f) && !fire_and_forget_range(0x530));
}

#[test]
fn the_animations_2da_rows_answer_looping_and_fire_and_forget() {
    let t = tables();
    assert!(t.is_looping(1) && t.is_looping(5) && t.is_looping(7));
    assert!(!t.is_looping(2) && !t.is_looping(3) && !t.is_looping(0));
    // an empty cell fails GetINTEntry: the range test (row 6 is below 0x578).
    assert!(!t.is_looping(6));
    // a number past the table: the range test alone.
    assert!(t.is_looping(0x578) && t.is_looping(0x6bf) && !t.is_looping(0x577) && !t.is_looping(100));
    assert!(t.is_fire_and_forget(3) && t.is_fire_and_forget(5));
    assert!(!t.is_fire_and_forget(4) && !t.is_fire_and_forget(1) && !t.is_fire_and_forget(6));
    assert!(t.is_fire_and_forget(1000) && t.is_fire_and_forget(0x52f) && !t.is_fire_and_forget(0x530));
    // the animations table has no Overlay test: only DialogAnimations.2da's rows.
    assert!(!t.is_overlay(1) && !t.is_overlay(5) && !t.is_overlay(0x578));
}

#[test]
fn the_dialog_animations_2da_rows_answer_by_their_own_columns() {
    let t = tables();
    assert_eq!(t.dialog_rows(), 3);
    // 10000 .. 10000 + rows: DialogAnimations.2da at number - 10000, no fall back to the ranges.
    assert!(!t.is_looping(10000) && t.is_fire_and_forget(10000) && t.is_overlay(10000));
    assert!(t.is_looping(10001) && !t.is_fire_and_forget(10001) && !t.is_overlay(10001));
    // an empty Dialog cell fails: 0 for all three.
    assert!(!t.is_looping(10002) && !t.is_fire_and_forget(10002) && !t.is_overlay(10002));
    // 10003 is past the rows: animations.2da row 10003 (none), then the ranges (none).
    assert!(!t.is_looping(10003) && !t.is_fire_and_forget(10003) && !t.is_overlay(10003));
    // 9999 is below 10000: animations.2da.
    assert!(!t.is_looping(9999));
}

#[test]
fn can_play_dialog_animations_follows_0x7cf4e0() {
    let creature = |debilitated, vf94, f11ac, vf9c| move |_| ServerObject::Creature { debilitated, vf94, f11ac, vf9c };
    // the invalid object plays without a lookup.
    assert!(can_play_dialog_animations(INVALID, |_| unreachable!()));
    assert!(!can_play_dialog_animations(5, |_| ServerObject::Missing));
    assert!(can_play_dialog_animations(5, |_| ServerObject::NotCreature));
    assert!(can_play_dialog_animations(5, creature(false, false, false, 0)));
    assert!(!can_play_dialog_animations(5, creature(true, false, false, 0)));
    assert!(!can_play_dialog_animations(5, creature(false, true, false, 0)));
    // set: virtual method(0) below 1 (a short) blocks.
    assert!(!can_play_dialog_animations(5, creature(false, false, true, 0)));
    assert!(!can_play_dialog_animations(5, creature(false, false, true, -3)));
    assert!(can_play_dialog_animations(5, creature(false, false, true, 1)));
}

#[test]
fn the_animation_lists_move_the_current_one_to_the_previous() {
    let mut g = InGameDialog::default();
    // : copies the current (empty) to the previous, then makes 2 slots.
    assert!(g.alloc_anim_now(2));
    g.set_anim_now(0, 11, 5);
    g.set_anim_now(1, 12, 6);
    g.set_anim_now(2, 13, 7);
    assert_eq!(g.anim_now, vec![(11, 5), (12, 6)]);
    assert!(g.anim_before.is_empty());
    // the next node: the previous list is the one the first node had.
    assert!(g.alloc_anim_now(1));
    assert_eq!(g.anim_before, vec![(11, 5), (12, 6)]);
    assert_eq!(g.anim_now.len(), 1);
    // an empty node: the lists move, nothing is made (answers 0).
    assert!(!g.alloc_anim_now(0));
    assert_eq!(g.anim_before.len(), 1);
    assert!(g.anim_now.is_empty());
    // : 0 changes nothing; else the list is remade.
    assert!(g.alloc_non_dependent(2));
    g.set_non_dependent(1, 40, "w_bark");
    g.set_non_dependent(2, 41, "x");
    assert_eq!(g.non_dependent, vec![(0, String::new()), (40, "w_bark".to_string())]);
    assert!(!g.alloc_non_dependent(0));
    assert_eq!(g.non_dependent.len(), 2);
}

#[test]
fn the_reply_arrays_are_made_set_and_freed() {
    let mut g = InGameDialog::default();
    assert!(g.alloc_replies(2));
    let slot = ReplySlot { text: b"Yes.".to_vec(), word: 1000, byte: 4, participants: vec![(7, 5)], ..ReplySlot::default() };
    g.set_reply(1, slot.clone());
    g.set_reply(2, slot.clone());
    assert_eq!(g.replies.len(), 2);
    assert_eq!(g.replies[1], slot);
    assert_eq!(g.replies[0], ReplySlot::default());
    // frees the old arrays first.
    assert!(g.alloc_replies(1));
    assert_eq!(g.replies, vec![ReplySlot::default()]);
    g.free_replies();
    assert!(g.replies.is_empty());
}

#[test]
fn a_non_dependent_resref_is_kept_lowercased_and_16_long() {
    let mut g = InGameDialog::default();
    assert!(g.alloc_non_dependent(2));
    g.set_non_dependent(0, 7, "W_Bark01");
    g.set_non_dependent(1, 8, "ABCDEFGHIJKLMNOPQRS");
    assert_eq!(g.non_dependent, vec![(7, "w_bark01".to_string()), (8, "abcdefghijklmnop".to_string())]);
}

#[test]
fn a_reply_slot_stores_five_columns_through_the_x87() {
    let mut g = InGameDialog::default();
    assert!(g.alloc_replies(1));
    let s = 0x7f80_0001u32;
    let slot = ReplySlot { dwords_a: [s, s, s, s, s, s, s], dwords_b: [s, s], dwords_c: [s, 0xff80_0002], vector: [s, s, s], ..ReplySlot::default() };
    g.set_reply(0, slot);
    let r = &g.replies[0];
    assert_eq!(r.dwords_a, [s, s, s, s, 0x7fc0_0001, 0x7fc0_0001, s]);
    assert_eq!(r.dwords_b, [0x7fc0_0001, s]);
    assert_eq!(r.dwords_c, [0x7fc0_0001, 0xffc0_0002]);
    assert_eq!(r.vector, [s, s, s]);
}

#[test]
fn the_reply_text_loses_its_outer_spaces_only() {
    assert_eq!(trim_reply(b"  Hello there. "), b"Hello there.".to_vec());
    assert_eq!(trim_reply(b"a  b"), b"a  b".to_vec());
    assert_eq!(trim_reply(b"   "), Vec::<u8>::new());
    assert_eq!(trim_reply(b""), Vec::<u8>::new());
    assert_eq!(trim_reply(b"\tx\t"), b"\tx\t".to_vec());
}

#[test]
fn the_lock_lists_are_head_inserted_and_removed_by_value() {
    let mut w = Fake::default();
    w.creature(1, 10000);
    w.creature(2, 10000);
    w.objects.insert(3, Obj::default()); // resolves, not a client object
    let mut g = InGameDialog::default();
    // : the head.
    g.set_lock_orientation(&w, 1, 1);
    g.set_lock_orientation(&w, 2, 1);
    g.set_lock_orientation(&w, 2, 1);
    assert_eq!(g.lock_orientation, vec![2, 1]);
    // an object that isn't a client object, and one that doesn't resolve, are not added.
    g.set_lock_orientation(&w, 3, 1);
    g.set_lock_orientation(&w, 9, 1);
    assert_eq!(g.lock_orientation, vec![2, 1]);
    // : 0 for the invalid object and for a listed one.
    assert!(!g.may_turn(INVALID) && !g.may_turn(1) && !g.may_turn(2) && g.may_turn(3));
    // any argument but 1 removes.
    g.set_lock_orientation(&w, 2, 0);
    assert_eq!(g.lock_orientation, vec![1]);
    g.set_lock_orientation(&w, 5, 0);
    assert_eq!(g.lock_orientation, vec![1]);
    g.set_lock_head_follow(&mut w, 1, 1);
    assert_eq!(w.take(), vec!["look_nothing 1"]);
    g.set_lock_head_follow(&mut w, 1, 1);
    assert!(w.take().is_empty());
    assert!(!g.may_look(1) && g.may_look(2) && !g.may_look(INVALID));
    g.set_lock_head_follow(&mut w, 1, 2);
    assert!(g.may_look(1));
}

#[test]
fn the_camera_animation_test_takes_only_with_the_model_and_a_module() {
    let mut w = Fake { module: true, ..Fake::default() };
    let mut g = InGameDialog::default();
    g.talkers.speaker = 77;
    assert!(!g.start_camera_animation(1000, 0, &mut w));
    // : loaded once.
    g.load_camera_model("", &mut w);
    assert!(!g.camera_model);
    g.load_camera_model("cam_a", &mut w);
    g.load_camera_model("cam_b", &mut w);
    assert!(g.camera_model);
    assert_eq!(w.take(), vec!["load_camera_model cam_a"]);
    g.camera_ready = true;
    assert!(!g.start_camera_animation(999, 0, &mut w));
    assert!(!g.start_camera_animation(0x6c0, 0, &mut w));
    assert!(g.start_camera_animation(1727, 12, &mut w));
    assert_eq!(w.take(), vec!["owner_camera_started 0x7f000000", "camera_length 1727 12 77"]);
    assert!(g.camera_animation_on && !g.camera_ready && g.camera_animation == 1727 && g.camera_length == 2.5);
    // without a module nothing takes.
    w.module = false;
    assert!(!g.start_camera_animation(1000, 0, &mut w));
    let mut g = InGameDialog::default();
    assert!(g.ensure_camera(&mut w));
    assert!(w.take().is_empty());
    let mut g2 = InGameDialog::default();
    w.module = true;
    assert!(g2.ensure_camera(&mut w) && g2.ensure_camera(&mut w));
    assert_eq!(w.take(), vec!["prepare_camera 0"]);
    g.panel_3c = 0;
    g.panel_40 = 0;
    assert!(!g.is_camera_dialog());
    g.panel_3c = 4;
    assert!(!g.is_camera_dialog());
    g.panel_40 = 4;
    assert!(g.is_camera_dialog());
}

#[derive(Default)]
struct Sound(Vec<String>);

impl AmbientHost for Sound {
    fn destroy_ambient(&mut self) {
        self.0.push("destroy".into());
    }
    fn play_ambient(&mut self, resref: &str) {
        self.0.push(format!("play {resref}"));
    }
    fn fade_and_stop_ambient(&mut self, ms: u32) {
        self.0.push(format!("fade {ms}"));
    }
}

#[test]
fn the_ambient_track_replaces_and_fades_out_in_500_ms() {
    let mut s = Sound::default();
    let mut g = InGameDialog::default();
    g.load_ambient_track("mus_a", &mut s);
    g.load_ambient_track("mus_b", &mut s);
    g.load_ambient_track("", &mut s);
    assert_eq!(s.0, vec!["play mus_a", "destroy", "play mus_b", "destroy"]);
    assert!(g.ambient.is_none());
    s.0.clear();
    g.fade_and_stop_ambient(&mut s);
    assert!(s.0.is_empty());
    g.load_ambient_track("mus_c", &mut s);
    s.0.clear();
    g.fade_and_stop_ambient(&mut s);
    assert_eq!(s.0, vec!["fade 500", "destroy"]);
    assert!(g.ambient.is_none());
}

#[test]
fn a_node_that_changes_a_looping_animation_plays_it_after_the_pause() {
    // The previous node animated 10 (a creature in 7); the new one animates 11 (a creature in 9)
    // with animation 1 (Looping and Dialog) and a placeable 12 with 1 (looping). The talkers are
    // 1 and 2 (before: 3 and 4), none of them in either list.
    let t = tables();
    let mut w = Fake::default();
    for (id, cur) in [(10, 7), (11, 9), (1, 10000), (2, 10000), (3, 10000), (4, 10000)] {
        w.creature(id, cur);
    }
    w.placeable(12, 0x30, 0x20);
    let mut g = InGameDialog::default();
    g.talkers = Talkers { speaker: 1, listener: 2, speaker_before: 3, listener_before: 4, first_player: 99 };
    g.anim_before = vec![(10, 8)];
    g.anim_now = vec![(11, 1), (12, 1)];
    g.set_dialog_animations(&mut w, &t);
    let expected = [
        // the previous list: 10 is not in the new one: back to the pause (kept), flag off.
        "clear54 10", "set 10 0x2710 1", "flag 10 0",
        // the listener before (4), then the speaker before (3): in the pause already.
        "flag 4 0", "flag 3 0",
        // 11: animation 1 is looping: held, no look, the pause kept first, then the animation.
        "clear54 11", "flag 11 1", "look_nothing 11", "set 11 0x2710 1", "set 11 0x1 0",
        // 12, a placeable: animation 1 is looping: the pause (not kept), then the animation.
        "clear54 12", "flag 12 1", "set 12 0x2710 0", "set 12 0x1 0",
        // the listener (2) then the speaker (1) were not animated: their pauses.
        "flag 2 1", "set 2 0x272e 0", "flag 1 1", "set 1 0x2736 0",
    ];
    assert_eq!(w.take(), expected);
    assert_eq!(g.party_slots, [INVALID; 3]);
}

#[test]
fn an_unchanged_animation_is_left_alone_and_the_party_is_flagged() {
    let t = tables();
    let mut w = Fake::default();
    w.creature(11, 5);
    w.creature(1, 10000);
    w.creature(2, 10000);
    w.creature(20, 10000);
    w.creature(21, 10000);
    w.party = [Some(20), None, Some(21)];
    w.objects.get_mut(&1).unwrap().injured = true;
    let mut g = InGameDialog::default();
    g.talkers = Talkers { speaker: 1, listener: 11, ..Talkers::default() };
    g.anim_before = vec![(11, 5)];
    g.anim_now = vec![(11, 5)];
    g.set_dialog_animations(&mut w, &t);
    // 11 is the listener (in the list) and kept its animation; the speaker (1) is injured.
    assert_eq!(w.take(), vec!["flag 1 1", "set 1 0x27aa 0", "flag 20 1", "flag 21 1"]);
    assert_eq!(g.party_slots, [20, INVALID, 21]);
    // the next call clears the flag of the characters it remembers, in slot order.
    g.set_dialog_animations(&mut w, &t);
    assert_eq!(&w.take()[..2], &["flag 20 0".to_string(), "flag 21 0".to_string()]);
}

#[test]
fn a_fire_and_forget_in_the_cutscene_range_clears_the_queue_first() {
    let t = tables();
    let mut w = Fake::default();
    w.creature(11, 9);
    w.creature(12, 10000);
    let mut g = InGameDialog::default();
    g.talkers = Talkers { speaker: 11, listener: 12, ..Talkers::default() };
    // 3: Dialog and FireForget: queued (not in 1000..=0x52f); 1000: in the range.
    g.anim_now = vec![(11, 3), (12, 1000)];
    g.set_dialog_animations(&mut w, &t);
    assert_eq!(
        w.take(),
        [
            "clear54 11", "flag 11 1", "look_nothing 11", "set 11 0x2710 1", "add_ff 11 0x3",
            "clear54 12", "flag 12 1", "look_nothing 12", "abort_ff 12", "remove_ff 12", "add_ff 12 0x3e8", "animate_ff 12",
        ]
    );
}

#[test]
fn an_overlay_animation_aborts_the_fire_and_forget_before_the_pause() {
    let t = tables();
    let mut w = Fake::default();
    w.creature(11, 9);
    let mut g = InGameDialog::default();
    g.talkers = Talkers { speaker: 11, listener: 11, ..Talkers::default() };
    // 10001: Dialog and Looping in DialogAnimations.2da, Overlay 0; 10000 is Overlay, not looping.
    g.anim_now = vec![(11, 10001)];
    g.set_dialog_animations(&mut w, &t);
    assert_eq!(w.take(), ["clear54 11", "flag 11 1", "look_nothing 11", "set 11 0x2710 1", "set 11 0x2711 0"]);
    // a looping overlay row (10000 with Looping 1 and Overlay 1 in another table).
    let animations = table(&["Looping", "Dialog", "FireForget"], &[&["0", "0", "0"]]);
    let dialog = table(&["Dialog", "FireForget", "Looping", "Overlay"], &[&["1", "0", "1", "1"]]);
    let t = DialogAnimTables::new(&animations, Some(&dialog));
    let mut g = InGameDialog::default();
    g.talkers = Talkers { speaker: 11, listener: 11, ..Talkers::default() };
    g.anim_now = vec![(11, 10000)];
    g.set_dialog_animations(&mut w, &t);
    assert_eq!(w.take(), ["clear54 11", "flag 11 1", "look_nothing 11", "abort_ff 11", "set 11 0x2710 1", "set 11 0x2710 0"]);
}

#[test]
fn the_reset_functions_put_creatures_placeables_and_talkers_back() {
    let mut w = Fake::default();
    w.creature(10, 7);
    w.placeable(13, 0x30, 0x20);
    w.objects.get_mut(&13).unwrap().creature = false;
    // a talker that is no creature and answers virtual method: the pause is not set.
    w.objects.insert(5, Obj { client: true, vf14: true, current: 0x30, ..Obj::default() });
    // a talker that is no creature: the pause (kept).
    w.objects.insert(6, Obj { client: true, current: 0x30, ..Obj::default() });
    let mut g = InGameDialog::default();
    g.anim_before = vec![(10, 8), (13, 2), (99, 0)];
    g.reset_dialog_animations(&mut w);
    assert_eq!(w.take(), ["clear54 10", "set 10 0x2710 1", "flag 10 0", "clear54 13", "set 13 0x20 0", "flag 13 0"]);
    g.talkers.speaker_before = 5;
    g.talkers.listener_before = 6;
    g.reset_talk_animations(&mut w);
    // ResetTalkAnimations does the speaker before first.
    assert_eq!(w.take(), ["flag 5 0", "set 6 0x2710 1", "flag 6 0"]);
    // a creature talker that cannot play is left alone.
    w.creature(7, 0x30);
    w.objects.get_mut(&7).unwrap().can_play = false;
    g.talkers.speaker_before = 7;
    g.talkers.listener_before = INVALID;
    g.reset_talk_animations(&mut w);
    assert!(w.take().is_empty());
}

#[test]
fn the_non_dependent_objects_return_to_their_pause_and_the_list_is_freed() {
    let mut w = Fake::default();
    w.creature(10, 7);
    w.placeable(13, 0x30, 0x20);
    let mut g = InGameDialog::default();
    g.non_dependent = vec![(10, "a".into()), (99, "b".into()), (13, "c".into())];
    let mut seen = Vec::new();
    g.reset_non_dependent(&mut w, |_, id, animation| seen.push((id, animation)));
    assert_eq!(seen, vec![(10, 10000), (13, 0x20)]);
    assert_eq!(w.take(), ["set 10 0x2710 0", "set 13 0x20 0"]);
    assert!(g.non_dependent.is_empty());
}

#[test]
fn the_animation_dialog_test_stops_at_the_first_creature_that_refuses() {
    let mut g = InGameDialog::default();
    g.anim_now = vec![(1, 5), (2, 5), (3, 5)];
    let mut asked = Vec::new();
    assert!(!g.dialog_animations_ready(|id| {
        asked.push(id);
        Some(id != 2)
    }));
    assert_eq!(asked, vec![1, 2]);
    // objects that are no creature are skipped; an empty list is ready.
    assert!(g.dialog_animations_ready(|_| None));
    g.anim_now.clear();
    assert!(g.dialog_animations_ready(|_| Some(false)));
}

#[test]
fn the_installed_tables_answer_for_the_dialogue_animations() {
    let game = std::path::Path::new(match option_env!("REDEMPTION_GAME_DIR") { Some(s) => s, None => "" });
    if !game.join("chitin.key").is_file() {
        eprintln!("skipped: no install");
        return;
    }
    let mut res = tsl_resman::ResMan::new(game);
    if res.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).is_err() {
        return;
    }
    let _ = res.add("OVERRIDE:", tsl_resman::Kind::Directory, 0);
    let read = |res: &mut tsl_resman::ResMan, name: &str| {
        let bytes = res.read(name, tsl_formats::ResType::from_extension("2da").unwrap()).ok().flatten().unwrap_or_else(|| panic!("{name}.2da"));
        TwoDA::parse(&bytes).unwrap()
    };
    let animations = read(&mut res, "animations");
    let dialog = read(&mut res, "dialoganimations");
    let t = DialogAnimTables::new(&animations, Some(&dialog));
    assert_eq!(t.dialog_rows(), 512);
    assert!(t.is_looping(10006) && !t.is_fire_and_forget(10006) && !t.is_overlay(10006), "row 6, Dead");
    for id in [10124u16, 10413] {
        let row = (id - 10000) as usize;
        let cell = |c: &str| dialog.get(row, c).and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(0);
        let (d, l, f, o) = (cell("dialog") != 0, cell("looping") != 0, cell("fireforget") != 0, cell("overlay") != 0);
        eprintln!("{id}: dialog {d} looping {l} fireforget {f} overlay {o}");
        assert_eq!(t.is_looping(id), d && l);
        assert_eq!(t.is_fire_and_forget(id), d && f);
        assert_eq!(t.is_overlay(id), d && o);
    }
    // past the rows: animations.2da has no such row and the ranges don't reach 10512.
    assert!(!t.is_looping(10512) && !t.is_fire_and_forget(10512));
}
