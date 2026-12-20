use std::collections::{HashMap, VecDeque};

use super::*;
use crate::creature_equip::Block;

const THIS: u32 = 0x1000;
const BASE: u32 = 0x2000;
const APPEARANCE: u32 = 0x2100;
const SERVER: u32 = 0x3000;
const GUI: u32 = 0x4000;
const OPTIONS: u32 = 0x4100;
const PARTY: u32 = 0x4200;
const MANAGER: u32 = 0x6000;
const CLIENT: u32 = 0x6100;
const SERVER_APP: u32 = 0x6200;
const EXO: u32 = 0x6300;
const TIMERS: u32 = 0x6400;

#[derive(Default)]
struct Fake {
    mem: HashMap<u32, u32>,
    globals: HashMap<u32, u32>,
    log: Vec<String>,
    rands: VecDeque<i32>,
    now: u32,
    world: (u32, u32),
    frame_ms: u32,
    player: u32,
    server: u32,
    dead: u32,
    hit_points: i16,
    corpse: u32,
    talker: u32,
    following: u32,
    pitch: f32,
    fade: u32,
    delete: (u8, u32),
}

impl Fake {
    /// A humanoid creature showing the pause, its fidget not due, nothing else going on.
    fn new() -> Fake {
        let mut f = Fake { world: (1, 5000), frame_ms: 40, player: 0x99, hit_points: 10, ..Fake::default() };
        f.globals.insert(crate::creature_state::APP_MANAGER, MANAGER);
        f.globals.insert(EXO_BASE, EXO);
        f.globals.insert(UP + 8, 1.0f32.to_bits());
        f.globals.insert(ATTACK_GUARD, 1);
        f.globals.insert(ATTACK_ZEROED, 1);
        f.poke(MANAGER, 4, CLIENT);
        f.poke(MANAGER, 8, SERVER_APP);
        f.poke(EXO, 4, TIMERS);
        f.poke(THIS, 4, 0x11);
        f.poke(THIS, 0x48, u32::from(PAUSE));
        f.poke(THIS, 0x68, BASE);
        f.poke(THIS, 0x224, APPEARANCE);
        f.poke(THIS, 0x3ac, 60_000);
        f.poke(THIS, 0x45c, 0xffff);
        f.poke(THIS, 0x464, u32::MAX);
        f.poke(THIS, 0x15c, 6000);
        f.poke(THIS, 0x160, 2000);
        f.poke(BASE, 0xc4, 1 << 16);
        f
    }

    fn calls(&self, name: &str) -> usize {
        self.log.iter().filter(|l| l.split(' ').next() == Some(name)).count()
    }

    fn note(&mut self, s: impl Into<String>) {
        self.log.push(s.into());
    }
}

impl Block for Fake {
    fn dword(&self, o: usize) -> u32 {
        self.peek(THIS, o as u32)
    }
    fn set_dword(&mut self, o: usize, v: u32) {
        self.poke(THIS, o as u32, v);
    }
}

impl Mem for Fake {
    fn this(&self) -> u32 {
        THIS
    }
    fn peek(&self, object: u32, offset: u32) -> u32 {
        self.mem.get(&object.wrapping_add(offset)).copied().unwrap_or(0)
    }
    fn poke(&mut self, object: u32, offset: u32, value: u32) {
        self.mem.insert(object.wrapping_add(offset), value);
    }
    fn global(&self, address: u32) -> u32 {
        self.globals.get(&address).copied().unwrap_or(0)
    }
    fn exo_text(&self, _: u32) -> String {
        String::new()
    }
}

impl AiHost for Fake {
    fn low_resolution_timer(&mut self, timers: u32) -> u32 {
        assert_eq!(timers, TIMERS);
        self.now
    }
    fn object_world_timer(&mut self, app: u32, id: u32) -> u32 {
        assert_eq!((app, id), (CLIENT, 0x11));
        0x7000
    }
    fn world_time(&mut self, timer: u32) -> (u32, u32) {
        assert_eq!(timer, 0x7000);
        self.world
    }
    fn world_timer(&mut self, _: u32) -> u32 {
        0x7100
    }
    fn subtract_world_times(&mut self, _: u32, _: u32, _: u32, _: u32, _: u32) -> (u32, u32) {
        (0, self.frame_ms)
    }
    fn paused_by_combat(&mut self, _: u32) -> u32 {
        0
    }
    fn in_game_gui(&mut self, _: u32) -> u32 {
        GUI
    }
    fn player_creature_id(&mut self, _: u32) -> u32 {
        self.player
    }
    fn party(&mut self, _: u32) -> u32 {
        PARTY
    }
    fn party_index(&mut self, _: u32, _: u32) -> u32 {
        1
    }
    fn module(&mut self, _: u32) -> u32 {
        0x7200
    }
    fn client_options(&mut self, _: u32) -> u32 {
        OPTIONS
    }
    fn client_ai_master(&mut self, _: u32) -> u32 {
        0x7300
    }
    fn game_object_array(&mut self, _: u32) -> u32 {
        0x7400
    }
    fn gui_talker(&mut self, _: u32, _: u32) -> u32 {
        self.talker
    }
    fn rand(&mut self) -> i32 {
        self.note("rand");
        self.rands.pop_front().expect("a rand the test scripted")
    }
    fn attack_data_ctor(&mut self, _at: u32) {
        self.note("CSWCCombatAttackData");
    }
    fn atexit(&mut self, _function: u32) {
        self.note("_atexit");
    }
    fn set_global(&mut self, address: u32, value: u32) {
        self.globals.insert(address, value);
    }
    fn play_draw_animation(&mut self, id: u32) {
        self.note(format!("PlayDrawAnimation {id:#x}"));
    }
    fn add_fire_forget_animation(&mut self, id: u32, data: u32) {
        assert_eq!(data, ATTACK_DATA);
        self.note(format!("AddFireForgetAnimation {id:#x}"));
    }
    fn update_pop_up_bubble(&mut self) {
        self.note("UpdatePopUpBubble");
    }
    fn drive_animation_blocked(&mut self) -> u32 {
        self.note("IsDriveAnimationBlocked");
        0
    }
    fn server_moved_frame(&mut self) {
        self.note("server_moved_frame");
    }
    fn animate_fire_and_forget(&mut self) {
        self.note("AnimateFireAndForget");
    }
    fn drive_animation(&mut self) {
        self.note("drive_animation");
    }
    fn follow_animation_update(&mut self) {
        self.note("FollowAnimationUpdate");
    }
    fn move_creature_to_position(&mut self, _: Bits3) {
        self.note("MoveCreatureToPosition");
    }
    fn server_creature(&mut self) -> u32 {
        self.server
    }
    fn following(&mut self, _: u32) -> u32 {
        self.following
    }
    fn server_dead(&mut self, _: u32) -> u32 {
        self.dead
    }
    fn server_hit_points(&mut self, _: u32) -> i16 {
        self.hit_points
    }
    fn is_object_corpse(&mut self, _: u32, _: u32) -> u32 {
        self.corpse
    }
    fn ground_normal(&mut self, app: u32, _: Bits3) -> Bits3 {
        assert_eq!(app, SERVER_APP);
        [0.0f32, 0.5, 0.866].map(f32::to_bits)
    }
    fn pitch(&mut self, _: Bits3) -> f32 {
        self.pitch
    }
    fn anim_base_tilt(&mut self, base: u32, direction: Bits3, _: Bits3) {
        // GetProperty0x68's answer, 0 without an anim base.
        assert_eq!(base, self.peek(THIS, 0x68));
        self.note(format!("tilt {:?}", direction.map(f32::from_bits)));
    }
    fn combat_frame(&mut self) {
        self.note("combat_frame");
    }
    fn update_visual_effects(&mut self) {
        self.note("UpdateVisualEffectsList");
    }
    fn void_return(&mut self) {
        self.note("void_return");
    }
    fn item_in_slot(&mut self, _: u32, slot: u32) -> u32 {
        slot << 8
    }
    fn power_server_item(&mut self, item: u32, a: u32, b: u32, c: u32) {
        self.note(format!("power_item {item:#x} {a} {b} {c}"));
    }
    fn sound_set_position(&mut self, _: u32, _: Bits3, distance: f32) {
        assert_eq!(distance, 1.5);
        self.note("SetPosition");
    }
    fn sound_set_3d(&mut self, _: u32, on: u32) {
        assert_eq!(on, 1);
        self.note("Set3D");
    }
    fn sound_play(&mut self, _: u32) {
        self.note("Play");
    }
    fn compute_weapon_overlays(&mut self, a: u32, b: u32) {
        assert_eq!((a, b), (1, 1));
        self.note("ComputeWeaponOverlays");
    }
    fn appearance_back(&mut self) {
        self.note("appearance_back");
    }
    fn re_attach_camera(&mut self) {
        self.note("ReAttachCamera");
    }
    fn fade_object(&mut self) -> u32 {
        self.fade
    }
    fn ai_list_remove(&mut self, list: u32, object: u32) {
        assert_eq!((list, object), (0x7304, THIS));
        self.note("RemoveObject");
    }
    fn array_delete(&mut self, array: u32, id: u32) -> (u8, u32) {
        assert_eq!((array, id), (0x7400, 0x11));
        self.note("Delete");
        self.delete
    }
    fn delete_self(&mut self, flag: u32) {
        assert_eq!(flag, 1);
        self.note("delete");
    }
    fn highlight(&mut self, on: u32, value: f32) {
        self.note(format!("{on} {value}"));
    }
    fn anim_base_d4(&mut self, _: u32) {
        self.note("anim base");
    }
    fn anim_base_c4(&mut self, _: u32, player: u32) {
        self.note(format!("anim base {player}"));
    }
    fn walk_sound(&mut self) {
        self.note("walk_sound");
    }
}

#[test]
fn the_fidget_comes_when_due_with_two_draws() {
    let mut f = Fake::new();
    f.poke(THIS, 0x3a8, 59_990);
    f.poke(BASE, 0xc4, 1 << 16); // : a humanoid
    // 30 % 7 = 2: scratch head; then (13 % 4) x 5000 + 15000.
    f.rands.extend([30, 13]);
    ai_update(&mut f);
    assert_eq!(f.calls("rand"), 2);
    assert!(f.log.contains(&"AddFireForgetAnimation 0x2747".to_string()));
    assert_eq!((f.peek(THIS, 0x3a8), f.peek(THIS, 0x3ac)), (0, 20_000));
    // Not a humanoid: 6 % 5 = 1, the right head turn; the next due (3 % 4) x 5000 + 15000.
    let mut f = Fake::new();
    f.poke(THIS, 0x3a8, 60_000);
    f.poke(BASE, 0xc4, 0);
    f.rands.extend([6, 3]);
    ai_update(&mut f);
    assert!(f.log.contains(&"AddFireForgetAnimation 0x2746".to_string()));
    assert_eq!(f.peek(THIS, 0x3ac), 30_000);
    // The humanoid's rand % 7 of 4, 5 or 6 is pause2.
    let mut f = Fake::new();
    f.poke(THIS, 0x3a8, 60_000);
    f.rands.extend([6, 0]);
    ai_update(&mut f);
    assert!(f.log.contains(&"AddFireForgetAnimation 0x27a3".to_string()));
}

#[test]
fn the_fidget_timer_runs_only_on_the_pause_and_waits_for_a_conversation() {
    let mut f = Fake::new();
    f.poke(THIS, 0x3a8, 1000);
    ai_update(&mut f);
    assert_eq!(f.peek(THIS, 0x3a8), 1040);
    assert_eq!(f.calls("rand"), 0);
    // Anything else showing: back to 0.
    f.poke(THIS, 0x48, 0x2711);
    ai_update(&mut f);
    assert_eq!(f.peek(THIS, 0x3a8), 0);
    // Due, but a conversation is up: it keeps counting, no fidget.
    let mut f = Fake::new();
    f.poke(THIS, 0x3a8, 60_000);
    f.poke(GUI, 0xcc, 1);
    ai_update(&mut f);
    assert_eq!((f.peek(THIS, 0x3a8), f.calls("rand")), (60_040, 0));
    // Without an anim base the timer is left alone.
    let mut f = Fake::new();
    f.poke(THIS, 0x68, 0);
    f.poke(THIS, 0x3a8, 7);
    f.poke(THIS, 0x48, 0x2711);
    ai_update(&mut f);
    assert_eq!(f.peek(THIS, 0x3a8), 7);
}

#[test]
fn the_static_is_built_and_zeroed_once() {
    let mut f = Fake::new();
    f.globals.insert(ATTACK_GUARD, 0x10);
    f.globals.insert(ATTACK_ZEROED, 0x5500);
    f.globals.insert(ATTACK_DATA + 8, 0xdead);
    f.poke(THIS, 0x3a8, 60_000);
    f.rands.extend([0, 0]);
    ai_update(&mut f);
    let built: Vec<&String> = f.log.iter().filter(|l| l.starts_with("CSWCCombatAttackData") || l.starts_with("_atexit")).collect();
    assert_eq!(built, ["CSWCCombatAttackData", "_atexit"]);
    assert_eq!((f.globals[&ATTACK_GUARD], f.globals[&ATTACK_ZEROED], f.globals[&(ATTACK_DATA + 8)]), (0x11, 0x5501, 0));
    // Again: neither the constructor nor the zeroing.
    f.globals.insert(ATTACK_DATA + 8, 0xbeef);
    f.poke(THIS, 0x3a8, 60_000);
    f.poke(THIS, 0x3ac, 0);
    f.log.clear();
    f.rands.extend([0, 0]);
    ai_update(&mut f);
    assert!(!f.log.iter().any(|l| l.starts_with("CSWCCombatAttackData")));
    assert_eq!(f.globals[&(ATTACK_DATA + 8)], 0xbeef);
}

#[test]
fn the_three_frames() {
    // Driven, the player not talking: AnimateFireAndForget then.
    let mut f = Fake::new();
    f.poke(THIS, 0x3c0, 1);
    ai_update(&mut f);
    let at = f.log.iter().position(|l| l == "IsDriveAnimationBlocked").unwrap();
    assert_eq!(&f.log[at + 1..at + 3], ["AnimateFireAndForget", "drive_animation"]);
    // Driven but the player is a talker: the server moves it.
    let mut f = Fake::new();
    f.poke(THIS, 0x3c0, 1);
    f.talker = 1;
    ai_update(&mut f);
    assert_eq!(f.calls("server_moved_frame"), 1);
    // The GUI's set: not driven; a follower whose server creature follows.
    let mut f = Fake::new();
    f.poke(THIS, 0x3c0, 1);
    f.poke(GUI, 0xf00, 1);
    f.poke(THIS, 0x3bc, 1);
    f.server = SERVER;
    f.following = 1;
    ai_update(&mut f);
    assert_eq!(f.calls("IsDriveAnimationBlocked"), 0);
    let at = f.log.iter().position(|l| l == "AnimateFireAndForget").unwrap();
    assert_eq!(&f.log[at..at + 3], ["AnimateFireAndForget", "FollowAnimationUpdate", "MoveCreatureToPosition"]);
    // A follower without the follow action, or anyone else:.
    for following in [0, 1] {
        let mut f = Fake::new();
        f.poke(THIS, 0x3bc, following);
        f.server = SERVER;
        ai_update(&mut f);
        assert_eq!((f.calls("server_moved_frame"), f.calls("AnimateFireAndForget")), (1, 0));
    }
}

#[test]
fn the_death_gate_tilts_to_the_ground_from_65_to_80_degrees() {
    for (pitch, to_ground) in [(90.0, false), (80.0, true), (80.01, false), (65.0, true), (64.99, false), (f32::NAN, false)] {
        let mut f = Fake::new();
        f.server = SERVER;
        f.dead = 1;
        f.pitch = pitch;
        let (_, gate) = ai_update(&mut f);
        assert_eq!(gate.map(|g| (g.dead, g.to_ground)), Some((true, to_ground)), "{pitch}");
        let tilt = f.log.iter().find(|l| l.starts_with("tilt ")).unwrap();
        assert_eq!(tilt.ends_with("[0.0, 0.5, 0.866]"), to_ground, "{pitch}");
    }
    // A party member at 0 hit points is down; one with hit points left is not, and without GROUNDTILT it stands up.
    let mut f = Fake::new();
    f.server = SERVER;
    f.poke(SERVER, 0x11ac, 1);
    f.hit_points = 0;
    f.pitch = 70.0;
    assert_eq!(ai_update(&mut f).1.map(|g| g.dead), Some(true));
    let mut f = Fake::new();
    f.server = SERVER;
    f.poke(SERVER, 0x11ac, 1);
    let (_, gate) = ai_update(&mut f);
    assert_eq!(gate, Some(Gate { dead: false, pitch: None, to_ground: false }));
    // A corpse in its area's ring is dead without asking the server.
    let mut f = Fake::new();
    f.poke(THIS, 0x20, 0x8000);
    f.corpse = 1;
    f.pitch = 70.0;
    assert!(ai_update(&mut f).1.unwrap().dead);
    // GROUNDTILT: a living creature tilts above 40 degrees.
    for (pitch, to_ground) in [(40.0, false), (40.01, true), (90.0, true)] {
        let mut f = Fake::new();
        f.poke(APPEARANCE, 0x38, 1);
        f.pitch = pitch;
        assert_eq!(ai_update(&mut f).1.unwrap().to_ground, to_ground, "{pitch}");
    }
    // Out of place: no gate at all.
    let mut f = Fake::new();
    f.poke(THIS, 0x50, 1);
    assert_eq!(ai_update(&mut f).1, None);
    assert!(!f.log.iter().any(|l| l.starts_with("tilt ")));
}

#[test]
fn the_timers() {
    let mut f = Fake::new();
    f.now = 1000;
    f.poke(THIS, 0x464, 300);
    f.poke(THIS, 0x468, 900);
    f.poke(THIS, 0xf0, 30);
    f.poke(THIS, 0x15c, 40);
    f.poke(THIS, 0x160, 41);
    ai_update(&mut f);
    assert_eq!((f.peek(THIS, 0x464), f.peek(THIS, 0x468)), (200, 1000));
    assert_eq!(f.peek(THIS, 0x44), 40);
    assert_eq!(f.peek(THIS, 0xf0), 0);
    assert_eq!((f.peek(THIS, 0x15c), f.peek(THIS, 0x160)), (TIMER_15C, 1));
    assert_eq!((f.calls("ComputeWeaponOverlays"), f.peek(THIS, 0x3c), f.peek(THIS, 0x40)), (0, 1, 5000));
    // The low-resolution countdown holds at 0; -1 is left.
    let mut f = Fake::new();
    f.now = 1000;
    f.poke(THIS, 0x464, 50);
    ai_update(&mut f);
    assert_eq!(f.peek(THIS, 0x464), 0);
    // The appearance timer, with its switch.
    let mut f = Fake::new();
    f.globals.insert(APPEARANCE_SWITCH, 1);
    f.poke(THIS, 0x328, 1);
    ai_update(&mut f);
    assert_eq!((f.calls("appearance_back"), f.calls("ReAttachCamera"), f.peek(THIS, 0x328)), (1, 1, 0));
}

#[test]
fn a_creature_done_fading_deletes_itself_and_nothing_after_touches_it() {
    let mut f = Fake::new();
    f.fade = 1;
    f.delete = (0, 0x1234);
    let (ended, _) = ai_update(&mut f);
    assert_eq!(ended, Ended::Deleted);
    assert_eq!(&f.log[f.log.len() - 3..], ["RemoveObject", "Delete", "delete"]);
    // The array kept it (a byte other than the image's 0, or no object): AIUpdate goes on.
    for delete in [(1, 0x1234), (0, 0)] {
        let mut f = Fake::new();
        f.fade = 1;
        f.delete = delete;
        assert_eq!(ai_update(&mut f).0, Ended::Kept);
        assert_eq!(f.log.last().unwrap(), "walk_sound");
    }
}

#[test]
fn the_highlight_and_the_items() {
    let mut f = Fake::new();
    f.globals.insert(HIGHLIGHT, 0.75f32.to_bits());
    f.poke(THIS, 0x90, 1);
    f.poke(OPTIONS, 0x78, 2 << 8);
    ai_update(&mut f);
    assert!(f.log.contains(&"1 0.75".to_string()));
    let mut f = Fake::new();
    f.poke(OPTIONS, 0x78, 1 << 8);
    ai_update(&mut f);
    assert!(f.log.contains(&"0 0".to_string()));
    f.player = 0x11;
    f.log.clear();
    ai_update(&mut f);
    assert!(f.log.contains(&"1 0".to_string()));
    assert!(f.log.contains(&"anim base 1".to_string()));
    // Combat state 1, alive, an inventory: both hands' items powered.
    let mut f = Fake::new();
    f.server = SERVER;
    f.poke(THIS, 0x138, 1);
    f.poke(SERVER, 0x1150, 0x9000);
    ai_update(&mut f);
    let powered: Vec<&String> = f.log.iter().filter(|l| l.starts_with("power_item ")).collect();
    assert_eq!(powered, ["power_item 0x1000 1 0 1", "power_item 0x2000 1 0 1"]);
}
