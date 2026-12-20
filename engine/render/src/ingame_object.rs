//! The constructor writes the object's bytes ([`OBJECT_SIZE`] of them) through a [`Block`] in the game's order
//! (the sub-objects' constructors as the bytes they write) and asks a [`CtorHost`] for what lies outside the
//! object: the three linked lists' internal blocks, CClientOptions::SetCameraMode(3), the three message arrays
//! (allocator(0x404), the count 0x40 first, 0x40 records of 0x10 bytes) and the ini's [Display Options]
//! Compass. [InGameGui::decode] reads the fields ingame_gui.rs holds back out of those bytes, so the
//! standalone's object starts from the constructor's values.
//!
//! The factory asks a [`FactoryHost`] for each panel (allocator of the class's size and its constructor
//! with the GUI manager, [`Class`]) in the game's order, with the loading screen's progress pumped between the
//! groups ([`load_progress`]); the branches build the screens only when they are kept built.
//! The standalone host builds no panel for the four debug menus (the developer menus wait on the user
//! docs/data/sweep-plan-2.json's decisions) and none for the classes the viewer does not build (Examine
//! Container, BlackenedLabel): their handles stay 0, the calls and slots are the game's.

use crate::ingame_gui::InGameGui;

/// The bytes the constructor writes: up to the CExoArrayList (12 bytes).
pub const OBJECT_SIZE: usize = 0x1054;
/// The invalid object id.
pub const INVALID: u32 = 0x7f00_0000;
/// How many camera records the constructor lays out.
pub const CAMERA_RECORDS: usize = 0x46;
/// The ini the constructor reads, and where.
pub const INI_FILE: &str = ".\\swkotor2.ini";
pub const INI_SECTION: &str = "Display Options";
pub const INI_KEY: &str = "Compass";
/// CSWGuiControllerLossBox's dispatch table, written over the message box's after its constructor.
pub const CONTROLLER_LOSS_VTABLE: u32 = 0x009a_04dc;
/// UpdateScreen's first argument in the factory's pump.
pub const PUMP_FRAME: f32 = 0.033_333_335;

/// Where the constructor's writes go.
pub trait Block {
    fn put(&mut self, at: u32, bytes: &[u8]);
    fn get(&self, at: u32) -> u32;
}

impl Block for Vec<u8> {
    fn put(&mut self, at: u32, bytes: &[u8]) {
        let at = at as usize;
        self[at..at + bytes.len()].copy_from_slice(bytes);
    }
    fn get(&self, at: u32) -> u32 {
        let at = at as usize;
        u32::from_le_bytes(self[at..at + 4].try_into().unwrap())
    }
}

fn put32(b: &mut dyn Block, at: u32, v: u32) {
    b.put(at, &v.to_le_bytes());
}

fn putf(b: &mut dyn Block, at: u32, v: f32) {
    b.put(at, &v.to_bits().to_le_bytes());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageArray {
    OneString,
    TwoStrings,
}

/// What the constructor asks outside the object.
pub trait CtorHost {
    /// CExoLinkedList's constructor: allocator(0xc) and CExoLinkedListInternal's constructor on
    /// it (+4, +0, +8 zeroed); the pointer it stores (0 when the allocation fails).
    fn new_linked_list(&mut self) -> u32;
    /// `CClientExoApp::GetClientOptions` then `CClientOptions::SetCameraMode(mode)`.
    fn set_camera_mode(&mut self, mode: u8);
    /// operator new(0x404); when it answers, the count 0x40 at its start and the records built by `kind`'s
    /// constructor: the first record's address (the block + 4), or 0.
    fn new_message_array(&mut self, kind: MessageArray) -> u32;
    /// A fresh CExoIni's entry reader on [`INI_FILE`], [`INI_SECTION`], [`INI_KEY`]:
    /// None when it answers 0, else the value (empty when the CExoString it fills has no text).
    fn read_compass(&mut self) -> Option<Vec<u8>>;
}

pub fn construct(b: &mut dyn Block, host: &mut dyn CtorHost) {
    for at in [0x100, 0x104, 0x108] {
        putf(b, at, 0.0);
    }
    for k in 0..CAMERA_RECORDS as u32 {
        let r = 0x1d4 + 0x30 * k;
        for at in [4, 8, 0xc] {
            putf(b, r + at, 0.0);
        }
        for at in [0x1c, 0x18, 0x14] {
            putf(b, r + at, 0.0);
        }
        putf(b, r + 0x10, 1.0);
    }
    // CExoString; the three linked lists.
    b.put(0xef8, &[0; 8]);
    for at in [0xf24, 0xf28, 0xf2c] {
        let list = host.new_linked_list();
        put32(b, at, list);
    }
    b.put(0xf38, &[0; 0x40]);
    b.put(0xfe0, &[0; 0x10]);
    for at in [0x100c, 0x1010, 0x1014] {
        putf(b, at, 0.0);
    }
    for at in [0x1030, 0x103c, 0x1048] {
        put32(b, at + 4, 0);
        put32(b, at + 8, 0);
        put32(b, at, 0);
    }
    host.set_camera_mode(3);
    for (at, kind) in [(0x110, MessageArray::OneString), (0x114, MessageArray::TwoStrings), (0x118, MessageArray::OneString)] {
        let array = host.new_message_array(kind);
        put32(b, at, array);
    }
    b.put(0xfc0, &[0]);
    let flags = b.get(0xfc4) & 0xffff_fffe;
    put32(b, 0xfc4, flags);
    b.put(0xfc1, &[0]);
    b.put(0xfc8, &[0]);
    for at in [
        0xc8, 0x3c, 0x11c, 0x120, 0x124, 0x128, 0x130, 0x12c, 0x2c, 0x34, 0x30, 0x60, 0x64, 0x68, 0x6c, 0x80, 0x4c, 0x50, 0x54, 0x70, 0x58, 0x74, 0x5c, 0x40, 0x44, 0x48, 0x78, 0x84, 0x88, 0x8c, 0x90, 0x98,
        0x9c, 0xa0, 0xa4, 0xa8, 0xac, 0xb4, 0xb8, 0xc4, 0x8,
    ] {
        put32(b, at, 0);
    }
    for i in 0..8 {
        put32(b, 0xc + 4 * i, 0);
    }
    for at in (0x138..=0x17c).step_by(4) {
        put32(b, at, 0);
    }
    put32(b, 0x134, 0);
    put32(b, 0xf14, 0);
    put32(b, 0xf00, 0);
    put32(b, 0xf04, 0);
    putf(b, 0xf0c, 0.0);
    put32(b, 0xf08, 0);
    for at in [0x188, 0x180, 0x1b8, 0x1bc] {
        put32(b, at, 0);
    }
    b.put(0x184, &0x2772u16.to_le_bytes());
    for at in [0x1ac, 0x1b0, 0x1b4, 0x1c0, 0x1c4, 0x1c8, 0x1cc, 0x38] {
        put32(b, at, 0);
    }
    put32(b, 0x1a0, 0xffff_ffff);
    for at in [0x1a4, 0x190, 0x194, 0x198, 0x19c] {
        put32(b, at, INVALID);
    }
    put32(b, 0xef4, 0);
    // CExoString::operator=("") on : the string is empty already (no text), it stays so.
    for at in [0xcc, 0xd8, 0xdc] {
        put32(b, at, 0);
    }
    put32(b, 0, 1);
    if let Some(value) = host.read_compass() {
        put32(b, 0, u32::from(crate::event_table::as_int(&value) != 0));
    }
    for at in [0x1d0, 0xfc] {
        put32(b, at, 0);
    }
    putf(b, 0x10c, 0.0);
    for at in [0xf20, 0x18c, 0xe0, 0xe4, 0xe8, 0xec, 0xf18, 0xf1c, 0xf30, 0xf34, 0xf78] {
        put32(b, at, 0);
    }
    put32(b, 0xf84, INVALID);
    b.put(0xf88, &[0; 0x21]);
    put32(b, 0xf0, 1);
    for at in [0xf4, 0xf8, 0xfb0, 0xfb4, 0xfbc] {
        put32(b, at, 0);
    }
    putf(b, 0xfb8, 0.0);
    for at in [0xfcc, 0xfd0, 0xfd4, 0xfd8] {
        put32(b, at, 0);
    }
    put32(b, 0xfdc, INVALID);
    // CResRef::operator=("") on.
    b.put(0xfe0, &[0; 0x10]);
    for i in 0..3 {
        put32(b, 0xff0 + 4 * i, INVALID);
    }
    put32(b, 0x1a8, INVALID);
    put32(b, 0xffc, 0);
    putf(b, 0x1000, 0.0);
    put32(b, 0x1004, 0);
    put32(b, 0x1008, 0);
    for at in [0x100c, 0x1010, 0x1014] {
        putf(b, at, 0.0);
    }
    put32(b, 0x1018, INVALID);
    put32(b, 0x101c, 1);
    for at in [0x1024, 0x1028, 0x102c, 0xc0] {
        put32(b, at, 0);
    }
}

/// A panel class the factory and the members build: the constructor's address and the size operator new is
/// asked for (each constructor takes the GUI manager; [`Class::Datapad`]'s takes 1 after it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    CreateItemMenu,
    LoadModuleDebugMenu,
    PowersFeatsSkillsDebugMenu,
    CreateItemSubMenu,
    Examine,
    BarkBubble,
    Container,
    DialogCinematic,
    DialogComputer,
    BlackenedLabel,
    Letterbox,
    MessageBox,
    /// CSWGuiMessageBox's second constructor with 1.
    Datapad,
    SkillInfoBox,
    TutorialBox,
    /// A message box whose dispatch table is then CSWGuiControllerLossBox's ([`CONTROLLER_LOSS_VTABLE`]).
    ControllerLossBox,
    Fade,
    InGameMenu,
    Pause,
    SoloModeQuery,
    AreaTransition,
    Messages,
    Store,
    Equip,
    Inventory,
    Character,
    StatusSummary,
    MainInterface,
    Map,
    Abilities,
    Journal,
    Options,
    PartySelection,
    GalaxyMap,
    MedicalItem(u32),
    Panel90,
    DemoScreen([u32; 4]),
}

impl Class {
    /// (constructor address, operator new's size).
    pub fn ctor(self) -> (u32, u32) {
        match self {
            Class::CreateItemMenu => (0x008c_19f0, 0x4a4),
            Class::LoadModuleDebugMenu => (0x008c_0cb0, 0x4a8),
            Class::PowersFeatsSkillsDebugMenu => (0x008b_fb60, 0x4ac),
            Class::CreateItemSubMenu => (0x008b_ee10, 0x4d8),
            Class::Examine => (0x008b_ecf0, 0x9cc),
            Class::BarkBubble => (0x008b_dc90, 0x1e0),
            Class::Container => (0x008b_1ea0, 0x1084),
            Class::DialogCinematic => (0x008b_ba80, 0x2bc0),
            Class::DialogComputer => (0x008b_c620, 0x45c0),
            Class::BlackenedLabel => (0x008b_d910, 0x2e50),
            Class::Letterbox => (0x008b_a980, 0xa8),
            Class::MessageBox | Class::ControllerLossBox => (0x0075_ae40, 0x9c8),
            Class::Datapad => (0x0075_b370, 0x9c8),
            Class::SkillInfoBox => (0x0089_c5f0, 0x4598),
            Class::TutorialBox => (0x0089_8ca0, 0x9dc),
            Class::Fade => (0x007b_c600, 0x1c4),
            Class::InGameMenu => (0x0075_4ed0, 0x4174),
            Class::Pause => (0x008b_91f0, 0x4d0),
            Class::SoloModeQuery => (0x008b_8c40, 0x1034),
            Class::AreaTransition => (0x008b_82e0, 0x478),
            Class::Messages => (0x0075_7c40, 0x2508),
            Class::Store => (0x008b_4270, 0x34dc),
            Class::Equip => (0x008a_92d0, 0x5490),
            Class::Inventory => (0x008a_6170, 0x24d4),
            Class::Character => (0x0084_c3a0, 0x4b7c),
            Class::StatusSummary => (0x0075_cec0, 0x2648),
            Class::MainInterface => (0x0074_7210, 0x15418),
            Class::Map => (0x0089_3950, 0x1414),
            Class::Abilities => (0x008a_25c0, 0x4894),
            Class::Journal => (0x007f_ae60, 0x1a34),
            Class::Options => (0x008a_1170, 0x24d8),
            Class::PartySelection => (0x0089_cf30, 0x50b4),
            Class::GalaxyMap => (0x0089_73d0, 0x28d8),
            Class::MedicalItem(_) => (0x008d_6b90, 0x3410),
            Class::Panel90 => (0x008d_b630, 0x43f8),
            Class::DemoScreen(_) => (0x0088_0150, 0x1c0),
        }
    }

    /// The developer menus and the classes the standalone does not build: their handle stays 0 there.
    pub fn standalone_builds(self) -> bool {
        !matches!(
            self,
            Class::CreateItemMenu | Class::LoadModuleDebugMenu | Class::PowersFeatsSkillsDebugMenu | Class::CreateItemSubMenu | Class::Examine | Class::Container | Class::BlackenedLabel
        )
    }
}

/// Where a new panel's GUI manager comes from: the object's, or
/// `CClientExoApp::GetSWGuiManager` asked after allocator answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Held(u32),
    Fetched,
}

/// The loading screen's progress the factory's pump sets: GetLoadStep(3) times (pump + 1) / 5.0, plus
/// GetLoadStep(1), plus GetLoadStep(0), each step a double (the x87 at double precision: every product and sum
/// stored as a qword), `_ftol`.
pub fn load_progress(pump: i32, step3: u8, step1: u8, step0: u8) -> i32 {
    let v = f64::from(step3) * (f64::from(pump + 1) / 5.0);
    let v = f64::from(step1) + v;
    let v = f64::from(step0) + v;
    v as i32
}

/// What the factory and the rebuild ask outside the object.
pub trait FactoryHost {
    /// `CClientExoApp::GetSWGuiManager`.
    fn gui_manager(&mut self) -> u32;
    /// allocator(class's size); when it answers, the class's constructor on it with the manager (for
    /// [`Manager::Fetched`] GetSWGuiManager first) and, for [`Class::ControllerLossBox`], the dispatch table written
    /// over; the stored handle (0 when the allocation fails, or the standalone builds no such panel).
    fn new_panel(&mut self, class: Class, manager: Manager) -> u32;
    /// `CClientExoApp::GetLoadStep(step)`.
    fn load_step(&mut self, step: u8) -> u8;
    /// on the client app (the loading screen's bar).
    fn set_load_progress(&mut self, progress: i32);
    /// `UpdateScreen(1/30, 0, 0)`.
    fn update_screen(&mut self);
    /// : the screens are kept built.
    fn keep_screens(&mut self) -> bool;
    /// `CSWGuiManager::AddPanel(fade, 0, 1)` on the object's manager, `CSWGuiPanel::SetVisible(1)` on the fade and
    /// `CSWGuiFade::SetFade(0, 0.0, 0.1, black)` (SetFadeUntilScript's fade held across the factory).
    fn fade_held(&mut self, manager: u32, fade: u32);
    /// The ten dwords at `pending` copied to the status summary's (`rep movsd`).
    fn copy_summary(&mut self, summary: u32, pending: u32);
    /// The panel's dispatch table +0 (the deleting destructor) with 1.
    fn delete_panel(&mut self, panel: u32);
    /// `CSWGuiPanel::CenterPanel` on the panel.
    fn center_panel(&mut self, panel: u32);
    fn panel_vf6c(&mut self, panel: u32);
}

/// One field of the object as bytes at its offset ([`InGameGui::encode`]).
pub type Field = (u32, Vec<u8>);

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

impl InGameGui {
    /// The object the constructor leaves (not built: the factory sets `created`).
    pub fn constructed(host: &mut dyn CtorHost) -> InGameGui {
        let mut b = vec![0u8; OBJECT_SIZE];
        construct(&mut b, host);
        InGameGui::decode(&b)
    }

    /// The fields this struct holds, read from the object's bytes (at least [`OBJECT_SIZE`] of them; a flag is
    /// set when its dword is not 0).
    pub fn decode(b: &[u8]) -> InGameGui {
        let d = |at: usize| u32_at(b, at);
        let three = |at: usize| [d(at), d(at + 4), d(at + 8)];
        let cameras = (0..CAMERA_RECORDS)
            .map(|k| {
                let r = 0x1d4 + 0x30 * k;
                crate::ingame_gui::PlaceableCamera {
                    id: d(r),
                    position: three(r + 4),
                    orientation: [d(r + 0x10), d(r + 0x14), d(r + 0x18), d(r + 0x1c)],
                    rest: [d(r + 0x20), d(r + 0x24), d(r + 0x28), d(r + 0x2c)],
                }
            })
            .chain(std::iter::once(crate::ingame_gui::PlaceableCamera::default()))
            .collect();
        let mut seen = [0u8; 0x21];
        seen.copy_from_slice(&b[0xf88..0xf88 + 0x21]);
        InGameGui {
            compass: d(0),
            created: d(0x128) != 0,
            menu: d(0x8),
            screens: std::array::from_fn(|i| d(0xc + 4 * i)),
            screen: d(0x2c) as i32,
            open: d(0x30) != 0,
            status: d(0x34) as i32,
            manager: d(0x38),
            dialog_panel: d(0x3c),
            cinematic: d(0x40),
            computer: d(0x44),
            blackened: d(0x48),
            bark: d(0x4c),
            p50: d(0x50),
            p58: d(0x58),
            p5c: d(0x5c),
            p70: d(0x70),
            p74: d(0x74),
            popups: [d(0x54), d(0x94), d(0xa0), d(0xa4), d(0xb0)],
            letterbox: three(0x60),
            fade: d(0x6c),
            messages: d(0x78),
            store: d(0x84),
            timing: d(0x7c),
            galaxy_map: d(0x80),
            p88: d(0x88),
            p8c: d(0x8c),
            p90: d(0x90),
            hud: d(0x98),
            area_transition: d(0x9c),
            death: d(0xa8),
            skill_info: d(0xac),
            pause_panel: d(0xb4),
            summary: d(0xb8),
            demo: d(0xc0),
            summary_pending: d(0xc4),
            dialog_state: d(0xcc),
            unpauseable: d(0xf0) as i32,
            input_held: d(0xf4),
            paused_before: d(0xf8) != 0,
            message_arrays: three(0x110),
            message_counts: three(0x11c),
            f12c: d(0x12c),
            talkers: [d(0x190), d(0x194)],
            camera_flags: [d(0xf00), d(0xf04)],
            timing_on: d(0xf18),
            timing_shown: d(0xf1c) != 0,
            tutorial_seen: seen,
            camera_animation_pending: d(0xffc),
            camera_animation_start: d(0x1000),
            input_before: d(0x1008),
            transition_position: three(0x100c).map(f32::from_bits),
            transition_object: d(0x1018),
            fade_until_script: d(0x1024) != 0,
            camera_count: d(0x1d0) as i32,
            cameras,
        }
    }

    pub fn encode(&self) -> Vec<Field> {
        let mut v: Vec<Field> = Vec::new();
        let mut d = |at: u32, x: u32| v.push((at, x.to_le_bytes().to_vec()));
        d(0, self.compass);
        d(0x128, u32::from(self.created));
        d(0x8, self.menu);
        for (i, p) in self.screens.iter().enumerate() {
            d(0xc + 4 * i as u32, *p);
        }
        d(0x2c, self.screen as u32);
        d(0x30, u32::from(self.open));
        d(0x34, self.status as u32);
        for (at, x) in [
            (0x38, self.manager),
            (0x3c, self.dialog_panel),
            (0x40, self.cinematic),
            (0x44, self.computer),
            (0x48, self.blackened),
            (0x4c, self.bark),
            (0x50, self.p50),
            (0x58, self.p58),
            (0x5c, self.p5c),
            (0x70, self.p70),
            (0x74, self.p74),
            (0x54, self.popups[0]),
            (0x94, self.popups[1]),
            (0xa0, self.popups[2]),
            (0xa4, self.popups[3]),
            (0xb0, self.popups[4]),
            (0x60, self.letterbox[0]),
            (0x64, self.letterbox[1]),
            (0x68, self.letterbox[2]),
            (0x6c, self.fade),
            (0x78, self.messages),
            (0x84, self.store),
            (0x7c, self.timing),
            (0x80, self.galaxy_map),
            (0x88, self.p88),
            (0x8c, self.p8c),
            (0x90, self.p90),
            (0x98, self.hud),
            (0x9c, self.area_transition),
            (0xa8, self.death),
            (0xac, self.skill_info),
            (0xb4, self.pause_panel),
            (0xb8, self.summary),
            (0xc0, self.demo),
            (0xc4, self.summary_pending),
            (0xcc, self.dialog_state),
            (0xf0, self.unpauseable as u32),
            (0xf4, self.input_held),
            (0xf8, u32::from(self.paused_before)),
            (0x110, self.message_arrays[0]),
            (0x114, self.message_arrays[1]),
            (0x118, self.message_arrays[2]),
            (0x11c, self.message_counts[0]),
            (0x120, self.message_counts[1]),
            (0x124, self.message_counts[2]),
            (0x12c, self.f12c),
            (0x190, self.talkers[0]),
            (0x194, self.talkers[1]),
            (0xf00, self.camera_flags[0]),
            (0xf04, self.camera_flags[1]),
            (0xf18, self.timing_on),
            (0xf1c, u32::from(self.timing_shown)),
            (0xffc, self.camera_animation_pending),
            (0x1000, self.camera_animation_start),
            (0x1008, self.input_before),
            (0x100c, self.transition_position[0].to_bits()),
            (0x1010, self.transition_position[1].to_bits()),
            (0x1014, self.transition_position[2].to_bits()),
            (0x1018, self.transition_object),
            (0x1024, u32::from(self.fade_until_script)),
            (0x1d0, self.camera_count as u32),
        ] {
            d(at, x);
        }
        for (k, c) in self.cameras.iter().take(CAMERA_RECORDS).enumerate() {
            let r = 0x1d4 + 0x30 * k as u32;
            let words = [c.id, c.position[0], c.position[1], c.position[2], c.orientation[0], c.orientation[1], c.orientation[2], c.orientation[3], c.rest[0], c.rest[1], c.rest[2], c.rest[3]];
            for (i, x) in words.iter().enumerate() {
                d(r + 4 * i as u32, *x);
            }
        }
        v.push((0xf88, self.tutorial_seen.to_vec()));
        v
    }

    /// The factory's pump: the progress from the three steps (3, 1, 0 asked in that order), set, the screen
    /// drawn.
    fn pump(host: &mut dyn FactoryHost, pump: &mut i32) {
        let s3 = host.load_step(3);
        let s1 = host.load_step(1);
        let s0 = host.load_step(0);
        host.set_load_progress(load_progress(*pump, s3, s1, s0));
        host.update_screen();
        *pump += 1;
    }

    pub fn build_panels(&mut self, host: &mut dyn FactoryHost) -> bool {
        if self.created {
            return true;
        }
        if self.manager == 0 {
            self.manager = host.gui_manager();
        }
        let held = Manager::Held(self.manager);
        let mut pump = 0;
        self.p58 = host.new_panel(Class::CreateItemMenu, held);
        self.p70 = host.new_panel(Class::LoadModuleDebugMenu, held);
        self.p74 = host.new_panel(Class::PowersFeatsSkillsDebugMenu, held);
        Self::pump(host, &mut pump);
        self.p5c = host.new_panel(Class::CreateItemSubMenu, held);
        self.p50 = host.new_panel(Class::Examine, held);
        self.bark = host.new_panel(Class::BarkBubble, held);
        self.popups[0] = host.new_panel(Class::Container, held);
        self.cinematic = host.new_panel(Class::DialogCinematic, held);
        if host.keep_screens() {
            self.computer = host.new_panel(Class::DialogComputer, held);
        }
        self.blackened = host.new_panel(Class::BlackenedLabel, held);
        self.letterbox[0] = host.new_panel(Class::Letterbox, held);
        self.late_popups(host, held, true);
        Self::pump(host, &mut pump);
        self.letterbox[1] = host.new_panel(Class::Letterbox, held);
        self.letterbox[2] = host.new_panel(Class::Letterbox, held);
        self.fade = host.new_panel(Class::Fade, held);
        self.menu = host.new_panel(Class::InGameMenu, held);
        self.timing = host.new_panel(Class::Pause, held);
        self.popups[1] = host.new_panel(Class::SoloModeQuery, held);
        self.area_transition = host.new_panel(Class::AreaTransition, held);
        if self.fade_until_script {
            host.fade_held(self.manager, self.fade);
        }
        if host.keep_screens() {
            self.messages = host.new_panel(Class::Messages, held);
            self.store = host.new_panel(Class::Store, held);
            self.screens[0] = host.new_panel(Class::Equip, held);
            self.screens[1] = host.new_panel(Class::Inventory, held);
        }
        Self::pump(host, &mut pump);
        if host.keep_screens() {
            self.screens[2] = host.new_panel(Class::Character, held);
        }
        self.summary = host.new_panel(Class::StatusSummary, held);
        if self.summary_pending != 0 {
            host.copy_summary(self.summary, self.summary_pending);
        }
        self.hud = host.new_panel(Class::MainInterface, held);
        Self::pump(host, &mut pump);
        if host.keep_screens() {
            self.screens[6] = host.new_panel(Class::Map, held);
            self.screens[3] = host.new_panel(Class::Abilities, held);
            self.screens[5] = host.new_panel(Class::Journal, held);
            self.screens[7] = host.new_panel(Class::Options, held);
            self.screens[4] = host.new_panel(Class::PartySelection, held);
            self.galaxy_map = host.new_panel(Class::GalaxyMap, held);
        }
        Self::pump(host, &mut pump);
        self.dialog_panel = self.cinematic;
        self.created = true;
        true
    }

    fn late_popups(&mut self, host: &mut dyn FactoryHost, manager: Manager, guarded: bool) {
        if !guarded || self.popups[2] == 0 {
            self.popups[2] = host.new_panel(Class::MessageBox, manager);
        }
        if !guarded || self.popups[3] == 0 {
            self.popups[3] = host.new_panel(Class::Datapad, manager);
        }
        if !guarded || self.skill_info == 0 {
            self.skill_info = host.new_panel(Class::SkillInfoBox, manager);
        }
        if !guarded || self.popups[4] == 0 {
            self.popups[4] = host.new_panel(Class::TutorialBox, manager);
        }
        if !guarded || self.pause_panel == 0 {
            self.pause_panel = host.new_panel(Class::ControllerLossBox, manager);
        }
    }

    /// : the manager fetched if has none, then the five pop-ups made again, whatever
    /// was there (the old ones are not freed).
    pub fn build_popups(&mut self, host: &mut dyn FactoryHost) {
        if self.manager == 0 {
            self.manager = host.gui_manager();
        }
        let held = Manager::Held(self.manager);
        self.late_popups(host, held, false);
    }

    pub fn rebuild_after_display_change(&mut self, host: &mut dyn FactoryHost) {
        let remake = |host: &mut dyn FactoryHost, slot: &mut u32, class: Class| {
            if *slot != 0 {
                host.delete_panel(*slot);
                *slot = host.new_panel(class, Manager::Fetched);
            }
        };
        remake(host, &mut self.hud, Class::MainInterface);
        remake(host, &mut self.cinematic, Class::DialogCinematic);
        for p in [self.p58, self.p70, self.p74, self.p5c] {
            if p != 0 {
                host.center_panel(p);
            }
        }
        remake(host, &mut self.popups[2], Class::MessageBox);
        if self.popups[0] != 0 {
            host.center_panel(self.popups[0]);
        }
        remake(host, &mut self.skill_info, Class::SkillInfoBox);
        remake(host, &mut self.popups[4], Class::TutorialBox);
        for slot in [&mut self.p8c, &mut self.p88] {
            if *slot != 0 {
                host.delete_panel(*slot);
                *slot = 0;
            }
        }
    }

    /// : the main interface's virtual method, then each of the eight screens' that exists.
    pub fn panels_vf6c(&self, host: &mut dyn FactoryHost) {
        if self.hud != 0 {
            host.panel_vf6c(self.hud);
        }
        for p in self.screens {
            if p != 0 {
                host.panel_vf6c(p);
            }
        }
    }
}

#[cfg(test)]
#[path = "ingame_object_tests.rs"]
mod tests;
