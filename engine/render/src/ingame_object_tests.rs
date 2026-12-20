use super::*;

const DIRT: u8 = 0xa5;

#[derive(Default)]
struct Ctor {
    log: Vec<String>,
    compass: Option<Vec<u8>>,
    next: u32,
}

impl CtorHost for Ctor {
    fn new_linked_list(&mut self) -> u32 {
        self.next += 0x10;
        self.log.push(format!("list {:#x}", 0x5000 + self.next));
        0x5000 + self.next
    }
    fn set_camera_mode(&mut self, mode: u8) {
        self.log.push(format!("cameramode {mode}"));
    }
    fn new_message_array(&mut self, kind: MessageArray) -> u32 {
        self.next += 0x10;
        self.log.push(format!("array {kind:?} {:#x}", 0x6000 + self.next));
        0x6000 + self.next
    }
    fn read_compass(&mut self) -> Option<Vec<u8>> {
        self.log.push("ini".into());
        self.compass.clone()
    }
}

fn built(compass: Option<&[u8]>) -> (Vec<u8>, Vec<String>) {
    let mut b = vec![DIRT; OBJECT_SIZE];
    let mut h = Ctor { compass: compass.map(<[u8]>::to_vec), ..Ctor::default() };
    construct(&mut b, &mut h);
    (b, h.log)
}

fn d(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

#[test]
fn the_constructor_makes_its_calls_in_order() {
    let (_, log) = built(None);
    assert_eq!(
        log,
        ["list 0x5010", "list 0x5020", "list 0x5030", "cameramode 3", "array OneString 0x6040", "array TwoStrings 0x6050", "array OneString 0x6060", "ini"]
    );
}

#[test]
fn the_constructor_writes_what_expected() {
    let (b, _) = built(None);
    // The lists and the arrays.
    assert_eq!([d(&b, 0xf24), d(&b, 0xf28), d(&b, 0xf2c)], [0x5010, 0x5020, 0x5030]);
    assert_eq!([d(&b, 0x110), d(&b, 0x114), d(&b, 0x118)], [0x6040, 0x6050, 0x6060]);
    // is a word; the ids; the 0x7f000000s.
    assert_eq!(u16::from_le_bytes([b[0x184], b[0x185]]), 0x2772);
    assert_eq!([b[0x186], b[0x187]], [DIRT, DIRT]);
    assert_eq!(d(&b, 0x1a0), 0xffff_ffff);
    for at in [0x1a4, 0x190, 0x194, 0x198, 0x19c, 0xf84, 0xfdc, 0xff0, 0xff4, 0xff8, 0x1a8, 0x1018] {
        assert_eq!(d(&b, at), INVALID, "{at:#x}");
    }
    // The ones: the compass without an ini, the unpauseable count,.
    assert_eq!([d(&b, 0), d(&b, 0xf0), d(&b, 0x101c)], [1, 1, 1]);
    // Zeros.
    for at in [0x8, 0xc, 0x28, 0x2c, 0x30, 0x34, 0x38, 0x3c, 0x98, 0xc0, 0xc4, 0xc8, 0xcc, 0x128, 0x12c, 0x134, 0x138, 0x17c, 0x1d0, 0xef4, 0xef8, 0xf38, 0xf74, 0x1030, 0x1048, 0x1050, 0x102c] {
        assert_eq!(d(&b, at), 0, "{at:#x}");
    }
    assert!(b[0xf88..0xf88 + 0x21].iter().all(|x| *x == 0));
    assert_eq!(b[0xf88 + 0x21], DIRT);
    assert_eq!([b[0xfc0], b[0xfc1], b[0xfc2], b[0xfc8]], [0, 0, DIRT, 0]);
    assert_eq!(d(&b, 0xfc4), 0xa5a5_a5a4);
    for k in [0usize, 1, 0x45] {
        let r = 0x1d4 + 0x30 * k;
        assert_eq!([d(&b, r + 4), d(&b, r + 8), d(&b, r + 0xc)], [0; 3]);
        assert_eq!(d(&b, r + 0x10), 1.0f32.to_bits());
        assert_eq!([d(&b, r + 0x14), d(&b, r + 0x18), d(&b, r + 0x1c)], [0; 3]);
        assert_eq!([d(&b, r), d(&b, r + 0x20), d(&b, r + 0x2c)], [0xa5a5_a5a5; 3]);
    }
    for at in [4, 0xbc, 0xd0, 0xd4, 0x1020] {
        assert_eq!(d(&b, at), 0xa5a5_a5a5, "{at:#x}");
    }
}

#[test]
fn the_compass_follows_the_ini_as_atoi_reads_it() {
    for (value, want) in [(&b"0"[..], 0), (b"1", 1), (b"7", 1), (b"", 0), (b"  -3x", 1), (b"x1", 0)] {
        let (b, _) = built(Some(value));
        assert_eq!(d(&b, 0), want, "{value:?}");
    }
}

#[test]
fn the_constructed_object_reads_back() {
    let g = InGameGui::constructed(&mut Ctor::default());
    assert!(!g.created);
    assert_eq!((g.compass, g.unpauseable, g.transition_object, g.talkers), (1, 1, INVALID, [INVALID; 2]));
    assert_eq!(g.cameras[3].orientation[0], 1.0f32.to_bits());
    assert_eq!(g.message_arrays, [0x6040, 0x6050, 0x6060]);
}

#[test]
fn the_load_progress_is_the_three_steps_in_doubles() {
    // GetLoadStep(3) * ((pump + 1) / 5.0) + GetLoadStep(1) + GetLoadStep(0), truncated.
    assert_eq!(load_progress(0, 100, 0, 0), 20);
    assert_eq!(load_progress(4, 100, 0, 0), 100);
    assert_eq!(load_progress(2, 7, 1, 2), 7);
    // 3 * 0.2 = 0.6000000000000001: 0.
    assert_eq!(load_progress(0, 3, 0, 0), 0);
    assert_eq!(load_progress(1, 255, 255, 255), 612);
}

#[derive(Default)]
struct Fac {
    log: Vec<String>,
    keep: bool,
    next: u32,
}

impl FactoryHost for Fac {
    fn gui_manager(&mut self) -> u32 {
        self.log.push("guimanager".into());
        0x3800
    }
    fn new_panel(&mut self, class: Class, manager: Manager) -> u32 {
        self.next += 1;
        self.log.push(format!("{class:?} {manager:?}"));
        0x1_0000 + self.next
    }
    fn load_step(&mut self, step: u8) -> u8 {
        self.log.push(format!("step {step}"));
        10 * step
    }
    fn set_load_progress(&mut self, progress: i32) {
        self.log.push(format!("progress {progress}"));
    }
    fn update_screen(&mut self) {
        self.log.push("update".into());
    }
    fn keep_screens(&mut self) -> bool {
        self.keep
    }
    fn fade_held(&mut self, manager: u32, fade: u32) {
        self.log.push(format!("fadeheld {manager:#x} {fade:#x}"));
    }
    fn copy_summary(&mut self, summary: u32, pending: u32) {
        self.log.push(format!("copysummary {summary:#x} {pending:#x}"));
    }
    fn delete_panel(&mut self, panel: u32) {
        self.log.push(format!("delete {panel:#x}"));
    }
    fn center_panel(&mut self, panel: u32) {
        self.log.push(format!("center {panel:#x}"));
    }
    fn panel_vf6c(&mut self, panel: u32) {
        self.log.push(format!("vf6c {panel:#x}"));
    }
}

fn pump(k: i32) -> Vec<String> {
    // Steps 3, 1, 0 answer 30, 10, 0.
    vec!["step 3".into(), "step 1".into(), "step 0".into(), format!("progress {}", load_progress(k, 30, 10, 0)), "update".into()]
}

fn unbuilt() -> InGameGui {
    InGameGui { created: false, manager: 0x38, ..InGameGui::default() }
}

#[test]
fn the_factory_builds_in_order() {
    let classes = |names: &[&str]| -> Vec<String> { names.iter().map(|n| format!("{n} Held(56)")).collect() };
    for keep in [false, true] {
        let mut g = unbuilt();
        let mut h = Fac { keep, ..Fac::default() };
        assert!(g.build_panels(&mut h));
        let mut want = classes(&["CreateItemMenu", "LoadModuleDebugMenu", "PowersFeatsSkillsDebugMenu"]);
        want.extend(pump(0));
        want.extend(classes(&["CreateItemSubMenu", "Examine", "BarkBubble", "Container", "DialogCinematic"]));
        if keep {
            want.extend(classes(&["DialogComputer"]));
        }
        want.extend(classes(&["BlackenedLabel", "Letterbox", "MessageBox", "Datapad", "SkillInfoBox", "TutorialBox", "ControllerLossBox"]));
        want.extend(pump(1));
        want.extend(classes(&["Letterbox", "Letterbox", "Fade", "InGameMenu", "Pause", "SoloModeQuery", "AreaTransition"]));
        if keep {
            want.extend(classes(&["Messages", "Store", "Equip", "Inventory"]));
        }
        want.extend(pump(2));
        if keep {
            want.extend(classes(&["Character"]));
        }
        want.extend(classes(&["StatusSummary", "MainInterface"]));
        want.extend(pump(3));
        if keep {
            want.extend(classes(&["Map", "Abilities", "Journal", "Options", "PartySelection", "GalaxyMap"]));
        }
        want.extend(pump(4));
        assert_eq!(h.log, want, "keep {keep}");
        assert!(g.created);
        assert_eq!(g.dialog_panel, g.cinematic);
        assert_eq!([g.p58, g.p70, g.p74], [0x1_0001, 0x1_0002, 0x1_0003]);
        if keep {
            assert!([g.screens[6], g.screens[3], g.screens[5], g.screens[7], g.screens[4]].windows(2).all(|w| w[1] == w[0] + 1));
        } else {
            assert_eq!(g.screens, [0; 8]);
            assert_eq!((g.computer, g.messages, g.store, g.galaxy_map), (0, 0, 0, 0));
        }
    }
}

#[test]
fn the_factory_runs_once_and_keeps_what_is_there() {
    let mut g = InGameGui { manager: 0x38, ..InGameGui::default() };
    let mut h = Fac::default();
    assert!(g.build_panels(&mut h));
    assert!(h.log.is_empty());
    // No manager: fetched first. Pop-ups already there are kept; the fade held; the summary given its values.
    let mut g = InGameGui { created: false, popups: [0, 0, 0xa0, 0, 0xb0], pause_panel: 0xb4, fade_until_script: true, summary_pending: 0xc4, ..InGameGui::default() };
    let mut h = Fac::default();
    g.build_panels(&mut h);
    assert_eq!(h.log[0], "guimanager");
    assert_eq!(g.manager, 0x3800);
    let pos = |h: &Fac, s: &str| h.log.iter().position(|l| l.starts_with(s)).unwrap_or(usize::MAX);
    assert_eq!(pos(&h, "MessageBox"), usize::MAX);
    assert_eq!(pos(&h, "TutorialBox"), usize::MAX);
    assert_eq!(pos(&h, "ControllerLossBox"), usize::MAX);
    assert!(pos(&h, "Datapad") < pos(&h, "SkillInfoBox"));
    assert_eq!(pos(&h, "fadeheld"), pos(&h, "AreaTransition") + 1);
    assert_eq!(pos(&h, "copysummary"), pos(&h, "StatusSummary") + 1);
    assert_eq!((g.popups[2], g.popups[4], g.pause_panel), (0xa0, 0xb0, 0xb4));
    assert!(h.log.contains(&format!("fadeheld 0x3800 {:#x}", g.fade)));
    assert!(h.log.contains(&format!("copysummary {:#x} 0xc4", g.summary)));
}

#[test]
fn the_late_popups_are_made_every_time() {
    let mut g = InGameGui { popups: [0, 0, 0xa0, 0xa4, 0xb0], skill_info: 0xac, pause_panel: 0xb4, ..InGameGui::default() };
    let mut h = Fac::default();
    g.build_popups(&mut h);
    assert_eq!(h.log, ["guimanager", "MessageBox Held(14336)", "Datapad Held(14336)", "SkillInfoBox Held(14336)", "TutorialBox Held(14336)", "ControllerLossBox Held(14336)"]);
    assert_eq!([g.popups[2], g.popups[3], g.skill_info, g.popups[4], g.pause_panel], [0x1_0001, 0x1_0002, 0x1_0003, 0x1_0004, 0x1_0005]);
}

#[test]
fn the_display_change_remakes_and_centres_in_order() {
    let mut g = InGameGui {
        hud: 0x98,
        cinematic: 0x40,
        dialog_panel: 0x40,
        p58: 0x58,
        p70: 0,
        p74: 0x74,
        p5c: 0x5c,
        popups: [0x54, 0, 0xa0, 0, 0],
        skill_info: 0xac,
        p8c: 0x8c,
        p88: 0x88,
        ..InGameGui::default()
    };
    let mut h = Fac::default();
    g.rebuild_after_display_change(&mut h);
    assert_eq!(
        h.log,
        [
            "delete 0x98",
            "MainInterface Fetched",
            "delete 0x40",
            "DialogCinematic Fetched",
            "center 0x58",
            "center 0x74",
            "center 0x5c",
            "delete 0xa0",
            "MessageBox Fetched",
            "center 0x54",
            "delete 0xac",
            "SkillInfoBox Fetched",
            "delete 0x8c",
            "delete 0x88",
        ]
    );
    assert_eq!((g.hud, g.cinematic, g.popups[2], g.skill_info, g.p8c, g.p88), (0x1_0001, 0x1_0002, 0x1_0003, 0x1_0004, 0, 0));
    // keeps the old cinematic panel; no tutorial box was there, none is made.
    assert_eq!((g.dialog_panel, g.popups[4]), (0x40, 0));
}

#[test]
fn the_panels_vf6c_pass_takes_the_hud_then_the_screens() {
    let g = InGameGui { hud: 0x98, screens: [0xc, 0, 0x14, 0, 0, 0, 0, 0x28], ..InGameGui::default() };
    let mut h = Fac::default();
    g.panels_vf6c(&mut h);
    assert_eq!(h.log, ["vf6c 0x98", "vf6c 0xc", "vf6c 0x14", "vf6c 0x28"]);
}

#[test]
fn decode_and_encode_agree() {
    let (b, _) = built(Some(b"0"));
    let g = InGameGui::decode(&b);
    let mut c = vec![DIRT; OBJECT_SIZE];
    for (at, bytes) in g.encode() {
        let at = at as usize;
        c[at..at + bytes.len()].copy_from_slice(&bytes);
    }
    assert_eq!(InGameGui::decode(&c).encode(), g.encode());
    assert_eq!(g.compass, 0);
}
