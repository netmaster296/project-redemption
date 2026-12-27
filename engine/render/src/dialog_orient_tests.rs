use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default)]
struct Obj {
    client: bool,
    creature: bool,
    own_id: u32,
    position: [f32; 3],
    facing: [f32; 3],
    speed: f32,
    arc: f32,
    looks: bool,
    server: Option<(u32, bool)>,
    appearance: Option<u16>,
}

#[derive(Default)]
struct Fake {
    objects: HashMap<u32, Obj>,
    animated_cut: bool,
    behaviour: bool,
    ff: Vec<u16>,
    looping: Vec<u16>,
    range: Option<f32>,
    f407380: bool,
    carth: bool,
    log: Vec<String>,
}

fn v(a: [f32; 3]) -> String {
    format!("{:?}", a.map(f32::to_bits))
}

impl LookHost for Fake {
    type Obj = u32;
    type Server = u32;
    fn object(&mut self, id: u32) -> Option<u32> {
        self.log.push(format!("object {id:#x}"));
        self.objects.contains_key(&id).then_some(id)
    }
    fn client_object(&mut self, o: u32) -> Option<u32> {
        self.objects[&o].client.then_some(o)
    }
    fn creature(&mut self, o: u32) -> Option<u32> {
        self.objects[&o].creature.then_some(o)
    }
    fn id(&self, o: u32) -> u32 {
        self.objects[&o].own_id
    }
    fn position(&self, o: u32) -> [f32; 3] {
        self.objects[&o].position
    }
    fn facing(&self, o: u32) -> [f32; 3] {
        self.objects[&o].facing
    }
    fn walk_speed(&self, c: u32) -> f32 {
        self.objects[&c].speed
    }
    fn look_at(&mut self, c: u32, id: u32, distance: f32) -> bool {
        self.log.push(format!("{c:#x} LookAt {id:#x} {distance}"));
        id != INVALID && self.objects[&c].looks
    }
    fn head_turn_horizontal(&mut self, c: u32) -> f32 {
        self.log.push(format!("{c:#x} arc"));
        self.objects[&c].arc
    }
    fn lock_orientation(&mut self, c: u32, id: u32, flag: u32) {
        self.log.push(format!("{c:#x} lock {id:#x} {flag}"));
    }
    fn client_to_server(&mut self, id: u32) -> u32 {
        self.log.push(format!("to server {id:#x}"));
        id | 0x8000
    }
    fn server_object(&mut self, id: u32) -> Option<u32> {
        self.log.push(format!("server {id:#x}"));
        self.objects.get(&(id & !0x8000)).and_then(|o| o.server).map(|s| s.0)
    }
    fn server_creature(&mut self, s: u32) -> Option<u32> {
        self.objects.values().find(|o| o.server.is_some_and(|x| x.0 == s)).and_then(|o| o.server).filter(|x| x.1).map(|x| x.0)
    }
    fn server_lock_orientation(&mut self, s: u32, id: u32, flag: u32) {
        self.log.push(format!("{s:#x} server lock {id:#x} {flag}"));
    }
    fn server_set_orientation(&mut self, s: u32, o: [f32; 3]) {
        self.log.push(format!("{s:#x} server orientation {}", v(o)));
    }
    fn set_standing_facing(&mut self, c: u32, o: [f32; 3]) {
        self.log.push(format!("{c:#x} {}", v(o)));
    }
    fn set_orientation(&mut self, c: u32, o: [f32; 3]) {
        self.log.push(format!("{c:#x} orientation {}", v(o)));
    }
    fn animated_cut(&mut self) -> bool {
        self.log.push("gui".into());
        self.animated_cut
    }
    fn dialog_camera(&mut self) -> bool {
        self.log.push("module camera 0x106d".into());
        self.behaviour
    }
    fn in_game_gui(&mut self) {
        self.log.push("gui".into());
    }
    fn is_fire_and_forget(&mut self, a: u16) -> bool {
        self.log.push(format!("ff {a:#x}"));
        self.ff.contains(&a)
    }
    fn is_looping(&mut self, a: u16) -> bool {
        self.log.push(format!("looping {a:#x}"));
        self.looping.contains(&a)
    }
    fn close_up_range(&mut self, row: i32) -> Option<f32> {
        self.log.push(format!("CU_PB_Range {row}"));
        self.range
    }
    fn appearance(&mut self, id: u32) -> Option<u16> {
        self.log.push(format!("creature {id:#x}"));
        self.objects.get(&id).and_then(|o| o.appearance)
    }
    fn is_dialog_camera_active(&mut self) -> bool {
        self.log.push("407380".into());
        self.f407380
    }
    fn carth(&self) -> bool {
        self.carth
    }
    fn set_carth_offsets(&mut self, o: [u32; 3]) {
        self.log.push(format!("carth {o:x?}"));
    }
    fn camera_setup(&mut self, s: u32, l: u32, angle: i32, ch: u32, th: u32, range: u32) {
        self.log.push(format!("setup {s:#x} {l:#x} {angle} {ch:#x} {th:#x} {}", f32::from_bits(range)));
    }
    fn place_camera(&mut self, angle: i32, p: [u32; 3], q: [u32; 4], fov: u32) {
        self.log.push(format!("place {angle} {:?} {:?} {}", p.map(f32::from_bits), q.map(f32::from_bits), f32::from_bits(fov)));
    }
    fn video_effect(&mut self, e: i32) {
        self.log.push(format!("effect {e}"));
    }
    fn disable_video_effect(&mut self) {
        self.log.push("no effect".into());
    }
}

fn creature(id: u32, position: [f32; 3], facing: [f32; 3]) -> Obj {
    Obj { client: true, creature: true, own_id: id, position, facing, speed: 1.75, arc: 30.0, looks: true, server: Some((id + 0x100, true)), appearance: Some(6) }
}

fn gui() -> InGameDialog {
    let mut g = InGameDialog::default();
    g.talkers.speaker = 0x10;
    g.talkers.listener = 0x20;
    g.panel_3c = 1;
    g.panel_44 = 2;
    g
}

fn fake() -> Fake {
    let mut f = Fake { behaviour: true, ..Fake::default() };
    f.objects.insert(0x10, creature(0x10, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
    f.objects.insert(0x20, creature(0x20, [3.0, 0.0, 0.0], [-1.0, 0.0, 0.0]));
    f
}

const LINE: LineCamera = LineCamera { angle: 2, camera_id: 0, camera_height: 7, target_height: 9, wait: 0x55, effect: -1 };

/// The pair before stops looking ( then, LookAt(0x7f000000, 0.0) on creatures only)
/// then the listener and the speaker, each: SetLockOrientationToObject(0x7f000000, 0) on the client
/// and the server creature, LookAt(the other, 10.0) and, as it took, the server's SetOrientation
/// and virtual method; angle 2's camera set-up and the effect -1 as -2 (DisableVideoEffect).
#[test]
fn the_listener_then_the_speaker_lock_look_and_turn() {
    let mut f = fake();
    f.objects.insert(0x30, Obj { creature: false, ..creature(0x30, [0.0; 3], [0.0; 3]) });
    f.objects.insert(0x40, creature(0x40, [0.0; 3], [0.0; 3]));
    let mut g = gui();
    g.talkers.speaker_before = 0x30;
    g.talkers.listener_before = 0x40;
    g.f18c = 9;
    g.looks(&mut f, LINE);
    let listener_facing = v([-1.0, 0.0, 0.0]);
    let speaker_facing = v([0.0, 1.0, 0.0]);
    let expected = [
        "object 0x30".to_string(),
        "object 0x40".into(),
        "0x40 LookAt 0x7f000000 0".into(),
        "gui".into(),
        "object 0x10".into(),
        "object 0x20".into(),
        // The listener: facing -X toward the speaker at the origin: the head reaches (0 < 30).
        "0x20 arc".into(),
        "0x20 lock 0x7f000000 0".into(),
        "to server 0x20".into(),
        "server 0x8020".into(),
        "0x120 server lock 0x7f000000 0".into(),
        "0x20 LookAt 0x10 10".into(),
        format!("0x120 server orientation {listener_facing}"),
        format!("0x20 {listener_facing}"),
        format!("0x20 orientation {listener_facing}"),
        // The speaker: facing +Y, the listener at +X: 90 degrees, past the arc: the body turns 59.
        "0x10 arc".into(),
        "0x10 lock 0x7f000000 0".into(),
        "to server 0x10".into(),
        "server 0x8010".into(),
        "0x110 server lock 0x7f000000 0".into(),
        "0x10 LookAt 0x20 10".into(),
    ];
    assert_eq!(f.log[..expected.len()], expected[..], "{:#?}", f.log);
    let turned = crate::dialog_look::turn([0.0, 1.0, 0.0], [0.0; 3], [3.0, 0.0, 0.0], 30.0);
    assert_ne!(v(turned), speaker_facing);
    let rest = &f.log[expected.len()..];
    assert_eq!(rest[0], format!("0x110 server orientation {}", v(turned)));
    assert_eq!(rest[1], format!("0x10 {}", v(normalize(turned))));
    assert_eq!(rest[2], format!("0x10 orientation {}", v(turned)));
    assert_eq!(rest[3..], ["module camera 0x106d".to_string(), "407380".into(), "setup 0x10 0x20 2 0x7 0x9 0".into(), "no effect".into()]);
    assert_eq!((g.wait_flags, g.f18c, g.close_up_range), (0x55, 0, 0));
}

/// Without the look the body faces the other: the listener
/// the normalized direction to the speaker, the speaker its negation; nothing asks for the arc.
/// On list, or with a walking speed of 0, a talker is left alone.
#[test]
fn without_the_look_the_body_faces_the_other() {
    let mut f = fake();
    f.objects.get_mut(&0x20).unwrap().looks = false;
    let mut g = gui();
    g.lock_head = vec![0x10];
    g.looks(&mut f, LINE);
    let d = v([-1.0, 0.0, 0.0]);
    // The speaker's is -d as fchs leaves it: the zeros negative.
    let back = v([1.0, -0.0, -0.0]);
    assert!(f.log.contains(&format!("0x20 orientation {d}")), "{:#?}", f.log);
    assert!(f.log.contains(&format!("0x10 orientation {back}")), "{:#?}", f.log);
    assert!(!f.log.contains(&"0x10 arc".to_string()) && !f.log.iter().any(|l| l.starts_with("0x10 LookAt")), "{:#?}", f.log);
    let mut f = fake();
    f.objects.get_mut(&0x20).unwrap().speed = 0.0;
    let mut g = gui();
    g.lock_orientation = vec![0x10];
    g.looks(&mut f, LINE);
    assert!(!f.log.iter().any(|l| l.starts_with("0x20 ") || l.starts_with("0x10 ")), "{:#?}", f.log);
}

/// Angle 5 takes the pair before as the pair (with a speaker before) and stops before the camera;
/// the animated cut and the computer panel skip the turns, not the camera.
#[test]
fn angle_five_and_the_skips() {
    let mut f = fake();
    let mut g = gui();
    g.talkers.speaker_before = 0x20;
    g.talkers.listener_before = 0x10;
    g.looks(&mut f, LineCamera { angle: 5, ..LINE });
    assert_eq!((g.talkers.speaker, g.talkers.listener), (0x20, 0x10));
    assert!(!f.log.iter().any(|l| l.starts_with("module")), "{:#?}", f.log);
    assert_eq!(g.wait_flags, 0x55);
    let mut f = Fake { animated_cut: true, behaviour: true, ..Fake::default() };
    let mut g = gui();
    g.looks(&mut f, LINE);
    assert_eq!(f.log, ["object 0x7f000000", "object 0x7f000000", "gui", "module camera 0x106d", "407380", "setup 0x10 0x20 2 0x7 0x9 0", "no effect"]);
    let mut f = Fake { behaviour: true, ..Fake::default() };
    let mut g = gui();
    g.panel_44 = g.panel_3c;
    g.effect_held = 1;
    g.looks(&mut f, LineCamera { effect: 4, ..LINE });
    assert_eq!(f.log[2..], ["gui", "module camera 0x106d", "407380", "setup 0x10 0x20 2 0x7 0x9 0", "effect 4"]);
    let mut f = Fake { behaviour: true, ..Fake::default() };
    g.looks(&mut f, LINE);
    assert_eq!(f.log.last().map(String::as_str), Some("setup 0x10 0x20 2 0x7 0x9 0"), "holds the effect: {:#?}", f.log);
}

/// A speaker the client can't find: the engine reads through null; the Rust stops
/// there.
#[test]
fn a_missing_talker_declines() {
    let mut f = fake();
    f.objects.remove(&0x20);
    let mut g = gui();
    g.looks(&mut f, LINE);
    assert_eq!(f.log.last().map(String::as_str), Some("object 0x20"));
    assert_eq!(g.wait_flags, 0);
}

#[test]
fn angle_six_places_the_listed_camera() {
    let mut f = fake();
    f.f407380 = true;
    let mut g = gui();
    g.cameras = vec![
        CameraSlot { id: 3, position: [9.0; 3], ..CameraSlot::default() },
        CameraSlot { id: 7, position: [1.0, 2.0, 3.0], orientation: [1.0, 0.0, 0.0, 0.0], pitch: 0.0, height: 0.5, fov: 40f32.to_bits(), f2c: 0x1234 },
    ];
    g.looks(&mut f, LineCamera { angle: 6, camera_id: 7, effect: 2, ..LINE });
    let tail = &f.log[f.log.len() - 4..];
    assert_eq!(tail[0], "module camera 0x106d");
    assert!(tail[2].starts_with("place 6 [1.0, 2.0, 3.5] [") && tail[2].ends_with("] 40"), "{tail:?}");
    assert_eq!(tail[3], "effect 2");
    assert_eq!(g.placed, PlacedCamera { on: 1, position: [1.0f32, 2.0, 3.5].map(f32::to_bits), f10c: 0x1234 });
    let mut f = Fake { animated_cut: true, behaviour: true, f407380: true, ..Fake::default() };
    let mut g = gui();
    g.looks(&mut f, LineCamera { angle: 6, camera_id: 1, ..LINE });
    assert!(f.log.contains(&"place 6 [0.0, 0.0, 0.0] [1.0, 0.0, 0.0, 0.0] 55".to_string()), "{:#?}", f.log);
    // No behaviour: nothing placed, no effect.
    let mut f = Fake { animated_cut: true, ..Fake::default() };
    let mut g = gui();
    g.looks(&mut f, LineCamera { angle: 6, ..LINE });
    assert_eq!(f.log[3..], ["module camera 0x106d"]);
    assert_eq!(g.placed, PlacedCamera::default());
}

/// Angle 1: the speaker's animation in the current list (0x2736 without one), a fire-and-forget or
/// looping one reads CU_PB_Range at its row less 10000; under a thousandth is 0, appearance 0x235
/// adds a quarter; a positive is used instead, else the range is kept there.
#[test]
fn angle_one_reads_the_close_up_range() {
    let mut f = Fake { animated_cut: true, behaviour: true, f407380: true, ff: vec![10_005], range: Some(0.5), ..Fake::default() };
    f.objects.insert(0x10, Obj { appearance: Some(RANGE_APPEARANCE), ..Obj::default() });
    let mut g = gui();
    g.anim_now = vec![(0x20, 10_001), (0x10, 10_005)];
    g.looks(&mut f, LineCamera { angle: 1, ..LINE });
    assert_eq!(f.log[3..], ["module camera 0x106d", "gui", "ff 0x2715", "CU_PB_Range 5", "creature 0x10", "407380", "setup 0x10 0x20 1 0x7 0x9 0.75", "no effect"]);
    assert_eq!(f32::from_bits(g.close_up_range), 0.75);
    // Held: the next line uses.
    let mut f = Fake { animated_cut: true, behaviour: true, f407380: true, looping: vec![SPEAKER_PAUSE], range: Some(0.0005), ..Fake::default() };
    let mut g2 = gui();
    g2.close_up_range = 2.0f32.to_bits();
    g2.looks(&mut f, LineCamera { angle: 1, ..LINE });
    assert_eq!(f.log[3..8], ["module camera 0x106d", "gui", "ff 0x2736", "looping 0x2736", "CU_PB_Range 38"]);
    assert!(f.log.contains(&"setup 0x10 0x20 1 0x7 0x9 0".to_string()), "a range of 0 clears first: {:#?}", f.log);
    assert_eq!(g2.close_up_range, 0);
    let mut f = Fake { animated_cut: true, behaviour: true, f407380: true, ff: vec![SPEAKER_PAUSE], range: Some(0.5), ..Fake::default() };
    let mut g3 = gui();
    g3.close_up_range = 2.0f32.to_bits();
    g3.looks(&mut f, LineCamera { angle: 1, ..LINE });
    assert!(f.log.contains(&"setup 0x10 0x20 1 0x7 0x9 2".to_string()), "{:#?}", f.log);
    assert_eq!(f32::from_bits(g3.close_up_range), 2.0);
    // Any other angle clears it.
    let mut f = Fake { animated_cut: true, behaviour: true, f407380: true, ..Fake::default() };
    g.looks(&mut f, LINE);
    assert_eq!(g.close_up_range, 0);
}

#[test]
fn the_carth_offsets() {
    let mut f = Fake { animated_cut: true, behaviour: true, carth: true, ..Fake::default() };
    f.objects.insert(0x10, Obj { appearance: Some(0x122), ..Obj::default() });
    f.objects.insert(0x20, Obj { appearance: Some(0x121), ..Obj::default() });
    let mut g = gui();
    g.looks(&mut f, LINE);
    assert!(f.log.contains(&format!("carth {:x?}", [0x3f4c_cccdu32, 0x3f19_999a, 0x42f0_0000])), "{:#?}", f.log);
    let mut f = Fake { animated_cut: true, behaviour: true, carth: true, ..Fake::default() };
    g.looks(&mut f, LineCamera { angle: 3, ..LINE });
    assert!(f.log.contains(&format!("carth {:x?}", [0u32; 3])), "{:#?}", f.log);
}

#[test]
fn the_fpu_copy_quiets_a_signalling_nan() {
    assert_eq!(fpu(0x7f80_0001), 0x7fc0_0001);
    assert_eq!(fpu(0xff80_0001), 0xffc0_0001);
    assert_eq!(fpu(0x7fc0_0000), 0x7fc0_0000);
    assert_eq!(fpu(0x7f80_0000), 0x7f80_0000);
    assert_eq!(fpu(1.5f32.to_bits()), 1.5f32.to_bits());
}

#[test]
fn telepathy_video_effect_applies_for_offscreen_speaker_and_angle_five() {
    // 1. Off-screen telepathic speaker (Kreia not present as a client object -> turn_talkers returns false):
    //    `VIDEO_EFFECT_CLAIRVOYANCE` (row 3) must still fire!
    let mut f = Fake::default();
    let mut g = gui();
    g.talkers.speaker = 0x9999; // missing from `f.objects`
    g.looks(&mut f, LineCamera { effect: 3, ..LINE });
    assert!(
        f.log.iter().any(|l| l == "effect 3"),
        "off-screen telepathic line must still apply CamVidEffect=3: {:#?}",
        f.log
    );

    // 2. Angle 5 (`kreia_kr.dlg` Korriban telepathy): must still apply CamVidEffect=3!
    let mut f2 = Fake { animated_cut: true, behaviour: true, ..Fake::default() };
    let mut g2 = gui();
    g2.looks(&mut f2, LineCamera { angle: 5, effect: 3, ..LINE });
    assert!(
        f2.log.iter().any(|l| l == "effect 3"),
        "angle=5 telepathic line must apply CamVidEffect=3: {:#?}",
        f2.log
    );
}
