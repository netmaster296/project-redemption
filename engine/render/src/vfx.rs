//! Visual effects on objects (visualeffects.2da), as the client plays them:
//! "Visual effects".
//!
//! [`Effect`] is that object's state, field for field, over a [`Host`] (the models, the
//! programmatic effect, the sounds); the scene's side is [`Scene::add_visual_effect`]
//! [`Scene::delete_visual_effect`] and the frame step `Scene::vfx_frame`.

use std::path::PathBuf;
use std::rc::Rc;

use glam::{Mat4, Quat, Vec3, Vec4Swizzles};
use tsl_formats::twoda::TwoDA;

use crate::area::{ObjectKind, Placed};
use crate::resources::{LoadedTexture, Resources};
use crate::scene::Scene;

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// The three model slots of an effect: Imp_Root_*_Node's model
/// ("fxground"), Imp_Impact_Node's ("fximpact"), Imp_HeadCon_Node's ("fxhead").
pub const ROOT: usize = 0;
pub const IMPACT: usize = 1;
pub const HEAD: usize = 2;

/// visualeffects.2da's row as LoadVisualEffect and StartVisualEffect read it: the row whose
/// label is the visual's decimal text (`CExoString(param_2)`); a missing row or an empty cell
/// reads as nothing (C2DA::GetCExoStringEntry answers "found" only for a non-empty
/// text).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub visual: u16,
    pub type_fd: String,
    /// OrientationOff: attached by position only.
    pub orientation_off: bool,
    pub headcon: String,
    pub impact: String,
    pub root_m: String,
    pub root_l: String,
    pub root_h: String,
    pub progfx_impact: Option<u16>,
    pub progfx_duration: Option<u16>,
    pub progfx_cessation: Option<u16>,
    pub sound_impact: String,
    pub sound_duration: String,
    pub sound_cessation: String,
    pub shake_type: i32,
    pub shake_delay: f32,
    pub shake_duration: f32,
    /// LowQuality / LowViolence: another row's label used in their place by the client options
    /// (every cell of the install's table is empty; not applied).
    pub low_quality: String,
    pub low_violence: String,
}

impl Row {
    /// The row labelled `visual` (Row::default with the visual when there is none).
    pub fn read(table: &TwoDA, visual: u16) -> Row {
        let label = visual.to_string();
        let Some(r) = table.row_labels.iter().position(|l| l.trim() == label) else { return Row { visual, ..Row::default() } };
        let s = |c: &str| table.get(r, c).map(|v| v.trim().to_string()).unwrap_or_default();
        // C2DA::GetINTEntry: found only for a non-empty cell; the value as atoi reads it.
        let i = |c: &str| table.get(r, c).map(|v| atoi(v.trim()));
        let f = |c: &str| table.get(r, c).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
        Row {
            visual,
            type_fd: s("Type_FD"),
            orientation_off: i("OrientationOff").unwrap_or(0) != 0,
            headcon: s("Imp_HeadCon_Node"),
            impact: s("Imp_Impact_Node"),
            root_m: s("Imp_Root_M_Node"),
            root_l: s("Imp_Root_L_Node"),
            root_h: s("Imp_Root_H_Node"),
            progfx_impact: i("ProgFX_Impact").map(|v| v as u16),
            progfx_duration: i("ProgFX_Duration").map(|v| v as u16),
            progfx_cessation: i("ProgFX_Cessation").map(|v| v as u16),
            sound_impact: s("SoundImpact"),
            sound_duration: s("SoundDuration"),
            // The column is spelled "soundcessastion" in the install's table; the engine asks
            // for "SoundCessation", which C2DA's case-blind compare does not find there.
            sound_cessation: s("SoundCessation"),
            shake_type: i("ShakeType").unwrap_or(0),
            shake_delay: f("ShakeDelay"),
            shake_duration: f("ShakeDuration"),
            low_quality: s("LowQuality"),
            low_violence: s("LowViolence"),
        }
    }
}

/// atoi: leading digits with a sign, 0 for none.
fn atoi(text: &str) -> i32 {
    let t = text.trim_start();
    let (sign, digits) = match t.as_bytes().first() {
        Some(b'-') => (-1i64, &t[1..]),
        Some(b'+') => (1, &t[1..]),
        _ => (1, t),
    };
    let n = digits.bytes().take_while(u8::is_ascii_digit).fold(0i64, |n, d| (n * 10 + i64::from(d - b'0')).min(i64::from(u32::MAX)));
    (sign * n) as i32
}

/// What LoadVisualEffect makes of a row for an object: the three models and the programmatic
/// effects.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    pub models: [String; 3],
    pub progfx: [Option<u16>; 3],
}

/// LoadVisualEffect's choices. The root model by the object's appearance.2da
/// SIZECATEGORY (`size`; 3 for an object that isn't a creature or a cell that can't be read):
/// above 4 Imp_Root_H_Node, then (still empty) above 3 Imp_Root_L_Node, then above 0
/// Imp_Root_M_Node (Imp_Root_S_Node is never read). The ProgFX columns are read only when the
/// root model is empty, the duration and cessation ones only for a kept effect (`once` false:
/// AddVisualEffect's second argument 0).
pub fn load(row: &Row, size: Option<i32>, once: bool) -> Loaded {
    let size = size.unwrap_or(3);
    let mut root = String::new();
    if size > 4 {
        root = row.root_h.clone();
    }
    if size > 3 && root.is_empty() {
        root = row.root_l.clone();
    }
    if size > 0 && root.is_empty() {
        root = row.root_m.clone();
    }
    let (mut impact, mut duration, mut cessation) = (None, None, None);
    if root.is_empty() {
        impact = row.progfx_impact;
        duration = row.progfx_duration;
        cessation = row.progfx_cessation;
    }
    let progfx = [impact, if once { None } else { duration }, if once { None } else { cessation }];
    Loaded { models: [root, row.impact.clone(), row.headcon.clone()], progfx }
}

pub fn slot_node(kind: ObjectKind, prefix: &str, slot: usize) -> String {
    let (plain, placeable, door) = match slot {
        ROOT => ("root", "_ground", "grnd"),
        IMPACT => ("impact", "_impact", "impc"),
        _ => ("talkdummy", "_head_hit", "hhit"),
    };
    match kind {
        ObjectKind::Placeable => format!("{prefix}{placeable}"),
        ObjectKind::Door => format!("{prefix}{door}"),
        _ => plain.to_string(),
    }
}

pub fn beam_source_node(kind: ObjectKind, prefix: &str, flag: u8) -> String {
    let (plain, placeable, door) = match flag {
        0 => ("handconjure", "_hand", "impc"),
        1 => ("impact", "_impact", "impc"),
        2 => ("headconjure", "_head", "impc"),
        3 => ("lhand", "_ground", "grnd"),
        4 => ("rhand", "_ground", "grnd"),
        _ => ("root", "_ground", "grnd"),
    };
    match kind {
        ObjectKind::Placeable => format!("{prefix}{placeable}"),
        ObjectKind::Door => format!("{prefix}{door}"),
        _ => plain.to_string(),
    }
}

/// LoadVisualEffect's beam target: the node on the object
/// itself by the sixth argument: 0 and 1 "impact" (placeable "_impact", door "impc"), else
/// "root" (placeable "_ground", door "grnd").
pub fn beam_target_node(kind: ObjectKind, prefix: &str, flag: u8) -> String {
    let (plain, placeable, door) = if flag <= 1 { ("impact", "_impact", "impc") } else { ("root", "_ground", "grnd") };
    match kind {
        ObjectKind::Placeable => format!("{prefix}{placeable}"),
        ObjectKind::Door => format!("{prefix}{door}"),
        _ => plain.to_string(),
    }
}

/// : a programmatic effect's hard-coded class, by its hundreds. the engine
/// compares with 0x72 and 0x74 where 0x578 and 0x6a4 were meant, so 1300-1599 are class 0xf
/// 1600 and up 0, and class 0xe and 0x10 are never given.
pub fn progfx_class(code: u16) -> u8 {
    match code {
        0..200 => 2,
        200..300 => 0xd,
        300..400 => 4,
        400..600 => 0xd,
        600..700 => 7,
        700..800 => 8,
        800..900 => 9,
        900..1000 => 10,
        1000..1100 => 1,
        1100..1200 => 0xb,
        1200..1300 => 0xc,
        1300..1600 => 0xf,
        _ => 0,
    }
}

/// ApplyBumpedOutShell's priority and bump (0x3ca3d70a: 0.02).
pub const SHELL_PRIORITY: u8 = 20;
pub const SHELL_BUMP: f32 = 0.02;

pub fn is_shell(code: u16) -> bool {
    (0x578..=0x5db).contains(&code)
}

/// The ms of an impact programmatic effect: 1000, or for 1201 with its model
/// loaded the model's "impact" length; 0 for none.
pub fn progfx_impact_ms(code: Option<u16>, impact_length: Option<f32>) -> u32 {
    match (code, impact_length) {
        (None, _) => 0,
        (Some(0x4b1), Some(len)) => round_ms(len),
        _ => 1000,
    }
}

pub fn round_ms(seconds: f32) -> u32 {
    crate::vfx_object::ms_of(seconds.to_bits())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgFx {
    /// 100-199 ApplyEnvironmentMap.
    EnvironmentMap,
    /// 200-299.
    Range200,
    /// 300-399 the light.
    Light,
    Colour,
    /// 500-599.
    Range500,
    /// 600-699 a beam: its model.
    Beam(&'static str),
    /// 700-799.
    Range700,
    /// 800-899 ApplyChunk, 900-999 ApplyMirv, 1000-1099 ApplyTextureReplace, 1100-1199 ApplyCheat.
    Chunk,
    Mirv,
    TextureReplace,
    Cheat,
    SpellVisual(&'static str, &'static str),
    /// 1300-1399.
    Range1300,
    /// 1400-1499 ApplyBumpedOutShell : the shell texture.
    Shell(&'static str),
    Range1500,
    Range1600,
    Attachment(&'static str, &'static str),
    /// 1800-1899.
    Range1800,
    /// Anything else: answers 1 and nothing applies.
    None,
}

/// LoadBeam's models (600 + n).
pub fn beam_model(code: u16) -> Option<&'static str> {
    Some(match code {
        608 => "v_lightns_dur",
        609 => "v_lightnx_dur",
        610 => "v_drddisab_dur",
        611 => "v_drdkill_dur",
        612 => "v_deathfld_dur",
        613 => "v_drain_dur",
        614 => "v_flame_dur",
        615 => "v_stunray_dur",
        616 => "v_coldray_dur",
        617 => "v_ionray01_dur",
        618 => "v_ionray02_dur",
        619 => "v_fstorm_dur",
        620 => "v_drdstun_dur",
        621 => "v_fshock_dur",
        622 => "v_flamep_dur",
        623 => "v_flamepl_dur",
        _ => return None,
    })
}

/// ApplyBumpedOutShell's textures (1401-1426; 1413 is fx_tex_14: there is no fx_tex_13).
pub fn shell_texture(code: u16) -> Option<&'static str> {
    const T: [&str; 26] = [
        "fx_tex_01", "fx_tex_02", "fx_tex_03", "fx_tex_04", "fx_tex_05", "fx_tex_06", "fx_tex_07", "fx_tex_08", "fx_tex_09", "fx_tex_10", "fx_tex_11", "fx_tex_12", "fx_tex_14",
        "fx_tex_15", "fx_tex_16", "fx_tex_17", "fx_tex_18", "fx_tex_19", "fx_tex_20", "fx_tex_21", "fx_tex_22", "fx_tex_23", "fx_tex_24", "fx_tex_25", "fx_tex_26", "fx_tex_stealth",
    ];
    // `(ushort)(code - 0x578) - 1` as the switch's index.
    let k = code.wrapping_sub(0x578).wrapping_sub(1) as usize;
    T.get(k).copied()
}

pub fn progfx(code: u16) -> ProgFx {
    match code {
        100..200 => ProgFx::EnvironmentMap,
        200..300 => ProgFx::Range200,
        300..400 => ProgFx::Light,
        400..500 => ProgFx::Colour,
        500..600 => ProgFx::Range500,
        600..700 => beam_model(code).map_or(ProgFx::None, ProgFx::Beam),
        700..800 => ProgFx::Range700,
        800..900 => ProgFx::Chunk,
        900..1000 => ProgFx::Mirv,
        1000..1100 => ProgFx::TextureReplace,
        1100..1200 => ProgFx::Cheat,
        // LoadSpellVisual: 1200 and 1201 v_fizzle_imp, 1202 v_fresist_imp; nodes.
        1200 => ProgFx::SpellVisual("v_fizzle_imp", "headconjure"),
        1201 => ProgFx::SpellVisual("v_fizzle_imp", "handconjure"),
        1202 => ProgFx::SpellVisual("v_fresist_imp", "impact"),
        1203..1300 => ProgFx::None,
        1300..1400 => ProgFx::Range1300,
        1400..1500 => shell_texture(code).map_or(ProgFx::None, ProgFx::Shell),
        1500..1600 => ProgFx::Range1500,
        1600..1700 => ProgFx::Range1600,
        1700 => ProgFx::Attachment("v_medal_dur", "medalhook"),
        1701 => ProgFx::Attachment("v_revmask1_dur", "revmask1hook"),
        1702 => ProgFx::Attachment("v_revmask2_dur", "revmask2hook"),
        1703 => ProgFx::Attachment("v_MthMst", "maskhook"),
        1800..1900 => ProgFx::Range1800,
        _ => ProgFx::None,
    }
}

/// What an effect asks of the world around it: its models, its programmatic effect, sound.
/// The calls are the game's, in its order.
pub trait Host {
    fn play(&mut self, slot: usize, name: &str, flags: u32) -> Option<f32>;
    /// Gob dispatch table alone: the animation's length.
    fn length(&mut self, slot: usize, name: &str) -> Option<f32>;
    fn prog_load(&mut self, code: u16);
    /// per-range apply.
    fn prog_apply(&mut self, code: u16);
    /// per-range removal.
    fn prog_remove(&mut self, code: u16);
    /// : the frame's update of a running programmatic effect.
    fn prog_update(&mut self, code: u16, ms: u32);
    /// The priority a range's apply leaves on the effect (vfx_ranges.rs: 0x14 for the
    /// 200 range, 1 for the 400 range), None for the ranges that set none here.
    fn prog_priority(&mut self, code: u16) -> Option<u8> {
        let _ = code;
        None
    }
    /// direct re-apply of the running programmatic effect (the shell's
    /// ApplyBumpedOutShell,...), after `attach`.
    fn reattach_prog(&mut self, code: u16) {
        let _ = code;
    }
    /// : the programmatic effect's model detached and freed.
    fn prog_free(&mut self);
    fn prog_impact_length(&mut self) -> Option<f32>;
    fn attach(&mut self);
    fn detach(&mut self);
    /// CExoSound::Play3DOneShotSound at the object (priority group 13, volume 1.5), a looping
    /// 3D source (SetLooping, Play) and its end.
    fn sound_once(&mut self, name: &str);
    fn sound_loop(&mut self, name: &str);
    fn sound_stop(&mut self);
    /// ShakeType 1 or 2 (CSWCModule::ShakeCamera), with the row's times.
    fn shake(&mut self, kind: i32, delay_ms: u32, duration_ms: u32);
}

/// A CSWCVisualEffectOnObject: the fields its functions keep (offsets from the object).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub visual: u16,
    /// : kept (AddVisualEffect's second argument 0), as against played once.
    pub kept: bool,
    pub present: [bool; 3],
    /// : each model's phase (1 impact, 2 duration, 3 cessation).
    pub state: [u16; 3],
    /// : each model's phase timer, ms.
    pub timer: [u32; 3],
    pub gone: [bool; 3],
    pub linger: [u32; 3],
    pub progfx: [Option<u16>; 3],
    /// : the programmatic effect running (1 impact, 2 duration, 3 cessation, 0 none).
    pub phase: u8,
    /// : its timer, ms.
    pub prog_ms: u32,
    /// : not started (set again by the stop).
    pub fresh: bool,
    /// : stopped.
    pub stopped: bool,
    /// : the models' last phase is over (the lingering counts down).
    pub done: bool,
    pub shown: bool,
    pub attached: bool,
    pub applied: bool,
    pub priority: u8,
    pub class: u8,
    /// : StartVisualEffect has run once.
    pub started_once: bool,
}

impl Effect {
    /// The end of LoadVisualEffect: the slots and the programmatic effects set, the timer of
    /// the first programmatic effect.
    pub fn new(visual: u16, loaded: &Loaded, present: [bool; 3], once: bool) -> Effect {
        let progfx = loaded.progfx;
        let prog_ms = if progfx[0].is_some() {
            progfx_impact_ms(progfx[0], None)
        } else if progfx[1].is_none() && progfx[2].is_some() {
            1000
        } else {
            0
        };
        Effect {
            visual,
            kept: !once,
            present,
            state: [0; 3],
            timer: [0; 3],
            gone: present.map(|p| !p),
            linger: [0; 3],
            progfx,
            phase: 0,
            prog_ms,
            fresh: true,
            stopped: false,
            done: false,
            shown: false,
            attached: false,
            applied: false,
            priority: 0,
            class: 0,
            started_once: false,
        }
    }

    /// : applied once while shown. ApplyBumpedOutShell (1400-1499) sets the
    /// effect's priority to 20 first, whatever the code and whether or not the
    /// object is there.
    fn apply(&mut self, host: &mut dyn Host, code: Option<u16>) {
        if self.shown && !self.applied {
            if let Some(c) = code {
                if is_shell(c) {
                    self.priority = SHELL_PRIORITY;
                }
                host.prog_apply(c);
                if let Some(p) = host.prog_priority(c) {
                    self.priority = p;
                }
            }
            self.applied = true;
        }
    }

    pub fn running_code(&self) -> Option<u16> {
        match self.phase {
            1 => self.progfx[0],
            2 => self.progfx[1],
            3 => self.progfx[2],
            _ => None,
        }
    }

    fn remove(&mut self, host: &mut dyn Host, code: Option<u16>) {
        if self.shown && self.applied {
            if let Some(c) = code {
                host.prog_remove(c);
            }
            self.applied = false;
        }
    }

    /// (a code of -1 loads nothing and answers 1).
    fn load_prog(host: &mut dyn Host, code: Option<u16>) {
        if let Some(c) = code {
            host.prog_load(c);
        }
    }

    /// StartVisualEffect.
    pub fn start(&mut self, host: &mut dyn Host, row: &Row) {
        if !self.fresh || self.stopped {
            return;
        }
        let mut nothing = true;
        for i in 0..3 {
            self.timer[i] = 0;
            if !self.present[i] {
                continue;
            }
            nothing = false;
            match host.play(i, "impact", 1) {
                Some(length) => {
                    self.state[i] = 1;
                    self.timer[i] = round_ms(length);
                }
                None if self.kept => {
                    self.state[i] = 2;
                    host.play(i, "duration", 0);
                }
                None => {
                    self.state[i] = 1;
                    self.timer[i] = 1000;
                }
            }
        }
        self.phase = 0;
        let [a0, a2, a4] = self.progfx;
        if let Some(code) = a0 {
            host.prog_free();
            Self::load_prog(host, a0);
            self.apply(host, a0);
            self.phase = 1;
            self.class = progfx_class(code);
            let length = host.prog_impact_length();
            self.prog_ms = progfx_impact_ms(a0, length);
            nothing = false;
        } else if let Some(code) = a2 {
            host.prog_free();
            Self::load_prog(host, a2);
            self.apply(host, a2);
            self.phase = 2;
            self.class = progfx_class(code);
            nothing = false;
        } else if let Some(code) = a4 {
            host.prog_free();
            Self::load_prog(host, a4);
            self.apply(host, a4);
            self.phase = 3;
            self.class = progfx_class(code);
            self.prog_ms = 1000;
            nothing = false;
        }
        if self.priority == 0 && matches!(row.shake_type, 1 | 2) {
            host.shake(row.shake_type, round_ms(row.shake_delay), round_ms(row.shake_duration));
        }
        if !row.sound_impact.is_empty() {
            host.sound_once(&row.sound_impact);
        }
        if !row.sound_duration.is_empty() {
            host.sound_loop(&row.sound_duration);
        }
        self.fresh = false;
        if nothing {
            self.stopped = true;
        }
        self.started_once = true;
    }

    /// ShowVisualEffect(0): the models attached, then the running programmatic
    /// effect applied.
    pub fn show(&mut self, host: &mut dyn Host) {
        if self.shown {
            return;
        }
        host.attach();
        self.shown = true;
        self.attached = true;
        match self.phase {
            1 if self.progfx[0].is_some() => self.apply(host, self.progfx[0]),
            2 if self.progfx[1].is_some() => self.apply(host, self.progfx[1]),
            3 if self.progfx[2].is_some() => self.apply(host, self.progfx[2]),
            _ => {}
        }
    }

    pub fn detach(&mut self, host: &mut dyn Host) {
        self.attached = false;
        host.detach();
    }

    pub fn reattach(&mut self, host: &mut dyn Host) {
        self.attached = true;
        host.attach();
        if let Some(c) = self.running_code() {
            if is_shell(c) {
                self.priority = SHELL_PRIORITY;
            }
            host.reattach_prog(c);
        }
    }

    pub fn frame(&mut self, host: &mut dyn Host, ms: u32) {
        let [a0, a2, a4] = self.progfx;
        if self.phase == 1 || self.phase == 3 {
            if ms < self.prog_ms {
                self.prog_ms -= ms;
                if self.shown && self.attached {
                    if !self.stopped && self.phase == 1 {
                        if let Some(c) = a0 {
                            host.prog_update(c, ms);
                        }
                    } else if self.phase == 3
                        && let Some(c) = a4
                    {
                        host.prog_update(c, ms);
                    }
                }
            } else {
                self.prog_ms = 0;
                if self.phase == 1 {
                    self.remove(host, a0);
                    host.prog_free();
                    if !self.kept {
                        self.phase = 0;
                        self.stopped = true;
                    } else if !self.stopped {
                        self.phase = 2;
                        self.class = a2.map_or(0, progfx_class);
                        Self::load_prog(host, a2);
                        self.apply(host, a2);
                        if !self.attached {
                            self.detach(host);
                        }
                    } else {
                        self.phase = 0;
                    }
                } else {
                    if self.attached {
                        self.remove(host, a4);
                    }
                    host.prog_free();
                    self.phase = 0;
                }
            }
        } else if self.phase == 2
            && self.shown
            && self.attached
            && !self.stopped
            && let Some(c) = a2
        {
            host.prog_update(c, ms);
        }
        for i in 0..3 {
            if self.timer[i] == 0 {
                continue;
            }
            if ms < self.timer[i] {
                self.timer[i] -= ms;
                continue;
            }
            self.timer[i] = 0;
            match self.state[i] {
                1 if !self.kept => {
                    // : the model lingers 3 s.
                    self.linger[i] = 3000;
                    self.done = true;
                    self.stopped = true;
                }
                1 => {
                    self.state[i] = 2;
                    host.play(i, "duration", 0);
                }
                3 => {
                    self.linger[i] = 3000;
                    self.done = true;
                    self.stopped = true;
                }
                _ => {}
            }
        }
        if self.done {
            for i in 0..3 {
                if !self.gone[i] {
                    if ms < self.linger[i] {
                        self.linger[i] -= ms;
                    } else {
                        self.gone[i] = true;
                    }
                }
            }
        }
    }

    /// StopVisualEffect(stop). Its quirks are the game's: a model with a cessation
    /// sets the root model's linger whatever its slot, and one without sets the root
    /// model gone.
    pub fn stop(&mut self, host: &mut dyn Host, row: &Row, stop: bool) {
        if self.fresh {
            self.stopped = stop;
            return;
        }
        self.fresh = true;
        self.stopped = stop;
        let mut cessation = false;
        for i in 0..3 {
            self.timer[i] = 0;
            if !self.present[i] {
                continue;
            }
            let length = host.length(i, "cessation");
            if host.play(i, "cessation", 1).is_none() {
                self.gone[ROOT] = true;
            } else {
                let ms = round_ms(length.unwrap_or(0.0));
                if ms == 0 {
                    self.gone[i] = true;
                } else {
                    self.state[i] = 3;
                    self.timer[i] = ms;
                    self.linger[ROOT] = ms.wrapping_add(3000);
                    cessation = true;
                }
            }
        }
        if stop && !cessation {
            self.done = true;
        }
        let [a0, a2, a4] = self.progfx;
        let lights = |c: Option<u16>| c.is_some_and(|c| (300..400).contains(&c));
        let both_lights = lights(a2) && lights(a4);
        if self.phase == 2 {
            if !both_lights {
                self.remove(host, a2);
                host.prog_free();
            }
            match a4 {
                None => self.phase = 0,
                Some(c) => {
                    self.phase = 3;
                    self.class = progfx_class(c);
                    self.prog_ms = 1000;
                }
            }
        } else if self.phase == 1 {
            self.remove(host, a0);
            host.prog_free();
            match a4 {
                None => self.phase = 0,
                Some(c) => {
                    self.phase = 3;
                    self.class = progfx_class(c);
                    self.prog_ms = 1000;
                }
            }
        }
        if a4.is_some() {
            if !both_lights {
                Self::load_prog(host, a4);
            }
            self.apply(host, a4);
        }
        if !row.sound_cessation.is_empty() {
            host.sound_once(&row.sound_cessation);
        }
        host.sound_stop();
        if !self.attached {
            self.detach(host);
        }
    }

    /// IsDone.
    pub fn is_done(&self) -> bool {
        self.gone.iter().all(|&g| g) && self.stopped && self.phase == 0
    }
}

/// Where an effect is applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum On {
    /// An object's scene instance (its body).
    Instance(usize),
    /// A point: the client's dummy creature at it ( makes one, "c_dummy" with
    /// appearance 201, for an effect whose object is OBJECT_INVALID).
    Point(Vec3),
}

/// A visual effect to apply: AddVisualEffect's arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub visual: u16,
    /// 1 from the one-shot message (5/3), 0 from the looping list.
    pub once: bool,
    pub on: On,
    /// The other object: a beam's source.
    pub other: Option<usize>,
    /// The beam's body-part bytes (the effect's integer 1, and 0).
    pub source_flag: u8,
    pub target_flag: u8,
    /// The object's appearance.2da SIZECATEGORY (None: 3).
    pub size: Option<i32>,
}

impl Request {
    pub fn new(visual: u16, on: On, once: bool) -> Request {
        Request { visual, once, on, other: None, source_flag: 0, target_flag: 0, size: None }
    }
}

/// Where the viewer's models and tables come from (a second resource manager the effects load
/// through, made at the first effect).
#[derive(Clone, Debug)]
pub struct Source {
    pub game: PathBuf,
    pub module: Option<String>,
    pub pack: String,
    pub anim_packs: Option<tsl_anim::ClipPackRegistry>,
}

/// An effect on an object, with its models in the scene.
struct Live {
    on: On,
    other: Option<usize>,
    row: Row,
    effect: Effect,
    /// The slots' instances.
    models: [Option<usize>; 3],
    /// The programmatic effect's model and what it is.
    prog: Option<(usize, u16)>,
    /// The beam's node names as LoadVisualEffect leaves them: on the other object and
    /// on this one, "root" where the model lacks the node.
    source_node: String,
    target_node: String,
    /// Removed from the list (IsDone): waiting to be unloaded.
    removed: bool,
    /// The looping 3D source of SoundDuration: its id in `Vfx::sounds`.
    sound_loop: Option<u32>,
    /// The colour ranges' fields (200-599: src/vfx_ranges.rs).
    fx: crate::vfx_ranges::Fx,
}

/// A spell's cast visual: spells.2da's
/// castheadvisual, casthandvisual and castgrndvisual on "headconjure", "handconjure" and
/// "root", each playing "cast01" once.
struct CastVisual {
    instance: usize,
    left: f32,
}

/// The scene's visual effects.
#[derive(Default)]
pub struct Vfx {
    pub source: Option<Source>,
    pub(crate) res: Option<Resources>,
    table: Option<std::rc::Rc<TwoDA>>,
    live: Vec<Live>,
    casts: Vec<CastVisual>,
    /// Detached models kept for the next effect that wants the same model.
    pool: Vec<(String, usize)>,
    /// The frame's milliseconds not yet given to the effects (the object counts whole ms).
    carry: f32,
    /// What the effects asked for that redemption doesn't draw or play, and the sounds, as text
    /// lines (TSL_VFX_TRACE=1 prints them as they happen).
    pub log: Vec<String>,
    /// The bumped-out shells by scene instance (each Gob's, the shell material's texture
    /// and blend).
    pub shells: std::collections::HashMap<usize, Shell>,
    /// The module's camera shake (ShakeType 1 and 2; follow.rs runs its frame).
    pub shake: crate::follow::ModuleShake,
    /// The effects' sounds, in the order they were asked for (redemption --sound plays them
    /// through tsl-audio: src/sound.rs). `sounds_dropped` counts the ones taken off the front.
    pub sounds: Vec<SoundEvent>,
    pub sounds_dropped: usize,
    next_loop: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SoundEvent {
    /// SoundImpact (and SoundCessation, which the install's misspelt column never gives):
    /// CExoSound::Play3DOneShotSound at the object's position with the
    /// wrapper's height 1.5 added to z, priority group 13, no volume (127), no variance.
    Once { name: String, at: [f32; 3] },
    /// SoundDuration: a CExoSoundSource, Set3D(1), SetPriorityGroup(13)
    /// SetLooping(1), Play; moves it to the object's position each frame.
    Loop { id: u32, name: String },
    /// The source deleted (StopVisualEffect, or the effect unloaded).
    Stop { id: u32 },
}

/// A Gob's bumped-out shell (Gob::virtual method enables it, virtual method
/// disables it; PartSkin::Draw draws it on each skin part while the bump isn't 0).
#[derive(Clone, Debug)]
pub struct Shell {
    /// Gob : set by every enable (first thing, even when the texture has no TXI), cleared
    /// by the disable.
    pub on: bool,
    pub texture: Option<Rc<LoadedTexture>>,
    /// The material's stage-1 blend from the texture's TXI "blending" (Material::SetBlendingMode(1)):
    /// normal (SRC_ALPHA, ONE_MINUS_SRC_ALPHA, depth writes), additive (SRC_ALPHA, ONE, no depth
    /// writes) or punch-through (ONE, ZERO, alpha test).
    pub blending: tsl_formats::txi::Blending,
    /// Gob : the vertex program's env[12].x, how far each skinned vertex moves along its
    /// skinned (unnormalized) normal.
    pub bump: f32,
}

impl Shell {
    /// Drawn.
    pub fn drawn(&self) -> Option<(&Rc<LoadedTexture>, f32, tsl_formats::txi::Blending)> {
        if self.bump != 0.0 { self.texture.as_ref().map(|t| (t, self.bump, self.blending)) } else { None }
    }
}

/// Gob::virtual method's TXI reading: every line whose first word is "blending" (any case) sets
/// the value; after each line a value that is exactly (strcmp) "additive" or "punchthrough"
/// sets the blend, anything else leaves the last one (normal to start with).
pub fn shell_blending(txi: &tsl_formats::txi::Txi) -> tsl_formats::txi::Blending {
    use tsl_formats::txi::Blending;
    let mut blend = Blending::Normal;
    for (key, value) in &txi.fields {
        if key.eq_ignore_ascii_case("blending") {
            match value.split_whitespace().next().unwrap_or("") {
                "additive" => blend = Blending::Additive,
                "punchthrough" => blend = Blending::PunchThrough,
                _ => {}
            }
        }
    }
    blend
}

fn trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("TSL_VFX_TRACE").is_ok_and(|v| v == "1"))
}

impl Vfx {
    /// An instance's shell as PartSkin::Draw sees it.
    pub fn shell_of(&self, instance: usize) -> Option<(&Rc<LoadedTexture>, f32, tsl_formats::txi::Blending)> {
        self.shells.get(&instance).and_then(Shell::drawn)
    }

    /// Clears any active bumped-out shell on `instance` (e.g. when a scripted forcefield
    /// deactivates cleanly on `101per`'s holding cell door).
    pub fn clear_shell(&mut self, instance: usize) {
        self.shells.remove(&instance);
    }

    /// Loads a texture through the VFX resource manager (used by runtime overlays such as
    /// dynamic hologram toggling to fetch retail `holotex`).
    pub(crate) fn load_texture(&mut self, name: &str) -> Option<Rc<LoadedTexture>> {
        self.res()?.texture(name)
    }

    /// The sounds asked for since `seen` (an index counted from the first ever).
    pub fn sounds_since(&self, seen: usize) -> &[SoundEvent] {
        let start = seen.saturating_sub(self.sounds_dropped).min(self.sounds.len());
        &self.sounds[start..]
    }

    /// The count of sounds ever asked for.
    pub fn sounds_total(&self) -> usize {
        self.sounds_dropped + self.sounds.len()
    }

    fn push_sound(&mut self, event: SoundEvent) {
        self.sounds.push(event);
        if self.sounds.len() > 4096 {
            self.sounds.drain(..2048);
            self.sounds_dropped += 2048;
        }
    }

    /// The effects' resources (made from `source` at first use).
    fn res(&mut self) -> Option<&mut Resources> {
        if self.res.is_none() {
            let s = self.source.as_ref()?;
            self.res = Resources::new(&s.game, s.module.as_deref(), &s.pack).ok();
        }
        self.res.as_mut()
    }

    fn note(&mut self, line: String) {
        if trace() {
            println!("vfx: {line}");
        }
        self.log.push(line);
        if self.log.len() > 4096 {
            self.log.drain(..2048);
        }
    }

    /// visualeffects.2da.
    pub fn table(&mut self) -> Option<std::rc::Rc<TwoDA>> {
        if self.table.is_none() {
            self.table = self.res()?.table("visualeffects");
        }
        self.table.clone()
    }

    /// The effects running (each object's, in the order they were added): the visual, the
    /// object (None for a point), and whether it is stopping.
    pub fn running(&self) -> Vec<(u16, Option<usize>, bool)> {
        self.live
            .iter()
            .filter(|l| !l.removed)
            .map(|l| (l.effect.visual, if let On::Instance(i) = l.on { Some(i) } else { None }, l.effect.stopped))
            .collect()
    }
}

/// The effect's world as the scene has it, for one call.
struct SceneHost<'a> {
    scene: &'a mut Scene,
    live: usize,
}

impl SceneHost<'_> {
    fn live(&mut self) -> &mut Live {
        &mut self.scene.vfx.live[self.live]
    }

    fn model(&self, slot: usize) -> Option<usize> {
        self.scene.vfx.live[self.live].models[slot]
    }
}

/// The object a colour range is on, as the ranges' `Target`: the anim base's Hilite, UnHilite and
/// SetAlpha on its scene instance (animbase.rs).
struct SceneTarget<'a> {
    scene: &'a mut Scene,
    instance: usize,
}

impl crate::vfx_ranges::Target for SceneTarget<'_> {
    fn hilite(&mut self, colour: [f32; 3], slot: u8, flag: u32) {
        self.scene.hilite(self.instance, colour, slot, flag);
    }

    fn unhilite(&mut self, slot: u8) {
        self.scene.unhilite(self.instance, slot);
    }

    fn set_alpha(&mut self, alpha: f32) {
        self.scene.set_alpha(self.instance, alpha);
    }

    fn set_env_map(&mut self, name: &str) {
        self.scene.with_anim_base(self.instance, |b, g| b.set_env_map(Some(g), true, false, name));
    }

    fn restore_env_map(&mut self) {
        self.scene.with_anim_base(self.instance, |b, g| b.restore_env_map(Some(g)));
    }

    fn set_distortion(&mut self, on: bool) {
        self.scene.with_anim_base(self.instance, |b, g| b.set_distortion(Some(g), on));
        let alpha = if on { 0.35 } else { 1.0 };
        self.scene.set_alpha(self.instance, alpha);
        let children: Vec<usize> = (0..self.scene.instances.len())
            .filter(|&k| self.scene.instances[k].attach.is_some_and(|(b, _)| b == self.instance))
            .collect();
        for child in children {
            self.scene.set_alpha(child, alpha);
        }
    }

    // RestoreTexture: the scene keeps no replaced texture for these objects (dress.rs's swap is
    // the creature's own), so there is nothing to restore here.
}

impl SceneHost<'_> {
    /// Runs one of the colour ranges' functions with the effect's fields and its target (the
    /// object the effect is on; none for an effect at a point: answers 0).
    fn with_range<R>(&mut self, f: impl FnOnce(&mut crate::vfx_ranges::Fx, Option<&mut dyn crate::vfx_ranges::Target>) -> R) -> R {
        let mut fx = std::mem::take(&mut self.live().fx);
        let on = self.live().on;
        let r = match on {
            On::Instance(i) if i < self.scene.instances.len() => f(&mut fx, Some(&mut SceneTarget { scene: self.scene, instance: i })),
            _ => f(&mut fx, None),
        };
        self.live().fx = fx;
        r
    }
}

impl Host for SceneHost<'_> {
    fn play(&mut self, slot: usize, name: &str, flags: u32) -> Option<f32> {
        let i = self.model(slot)?;
        let length = crate::anim::find_animation(&self.scene.instances[i].chain, name)?.length;
        self.scene.play_channel(i, name, 1.0, flags, 0.0);
        Some(length)
    }

    fn length(&mut self, slot: usize, name: &str) -> Option<f32> {
        let i = self.model(slot)?;
        crate::anim::find_animation(&self.scene.instances[i].chain, name).map(|a| a.length)
    }

    fn prog_load(&mut self, code: u16) {
        let model = match progfx(code) {
            ProgFx::Beam(m) | ProgFx::SpellVisual(m, _) | ProgFx::Attachment(m, _) => m,
            ProgFx::Light => "fx_light_clr",
            // loads nothing for the shells: ApplyBumpedOutShell does the work.
            ProgFx::Shell(_) => return,
            // The colour ranges have no model.
            ProgFx::Range200 | ProgFx::Colour | ProgFx::Range500 | ProgFx::EnvironmentMap | ProgFx::Range1800 => {
                self.live().fx = crate::vfx_ranges::Fx::default();
                if (400..500).contains(&code) && crate::vfx_ranges::starts_dimmed_400(code) {
                    self.live().fx.base_alpha = 0.5;
                }
                return;
            }
            other => {
                let v = self.live().effect.visual;
                self.scene.vfx.note(format!("{v}: programmatic effect {code} ({other:?}) is not drawn"));
                return;
            }
        };
        match spawn(self.scene, model) {
            Some(i) => self.live().prog = Some((i, code)),
            None => {
                let v = self.live().effect.visual;
                self.scene.vfx.note(format!("{v}: programmatic effect {code}: no model {model}"));
            }
        }
    }

    fn prog_apply(&mut self, code: u16) {
        if is_shell(code) {
            self.apply_shell(code);
            return;
        }
        match progfx(code) {
            ProgFx::Range200 => return self.with_range(|fx, t| fx.apply_200(code, t)),
            ProgFx::Colour => return self.with_range(|fx, t| fx.apply_400(code, t)),
            ProgFx::Range500 => return self.with_range(|fx, _| fx.apply_500(code)),
            ProgFx::EnvironmentMap => return self.with_range(|_, t| crate::vfx_ranges::apply_env_map(code, t)),
            ProgFx::Range1800 => return self.with_range(|_, t| crate::vfx_ranges::apply_1800(code, t)),
            _ => {}
        }
        let Some((model, _)) = self.live().prog else { return };
        let (on, other, source_node, target_node) = {
            let l = self.live();
            (l.on, l.other, l.source_node.clone(), l.target_node.clone())
        };
        match progfx(code) {
            ProgFx::Beam(_) => {
                let at = match other {
                    Some(source) => node_on(self.scene, On::Instance(source), &source_node),
                    None => None,
                };
                if at.is_none() {
                    let v = self.live().effect.visual;
                    self.scene.vfx.note(format!("{v}: beam {code}: no other object (or no {source_node} on it): not attached"));
                }
                place(self.scene, model, at, 0);
                if let Some(target) = at.and_then(|_| node_on(self.scene, on, &target_node)) {
                    let refs: Vec<usize> = self.scene.instances[model]
                        .model
                        .nodes
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| matches!(n.part, tsl_formats::mdl::Part::Reference(_)))
                        .map(|(k, _)| k)
                        .collect();
                    self.scene.instances[model].pins = refs.into_iter().map(|k| (k, target.0, target.1)).collect();
                } else if let (Some(_), On::Point(p)) = (at, on) {
                    let refs: Vec<usize> = self.scene.instances[model]
                        .model
                        .nodes
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| matches!(n.part, tsl_formats::mdl::Part::Reference(_)))
                        .map(|(k, _)| k)
                        .collect();
                    self.scene.instances[model].pin_points = refs.into_iter().map(|k| (k, p)).collect();
                }
                self.scene.play_channel(model, "cast01", 1.0, 0, 0.0);
            }
            // : on its node ("impact" by position only for 1202), "impact" once.
            ProgFx::SpellVisual(_, node) => {
                let at = node_on(self.scene, on, node);
                place(self.scene, model, at, if code == 1202 { 3 } else { 0 });
                self.scene.play_channel(model, "impact", 1.0, 1, 0.0);
            }
            // ApplyModelAttachment: on its hook (1703 on the head, "impact" with flags 4).
            ProgFx::Attachment(_, hook) => {
                let head = if code == 1703 { if let On::Instance(b) = on { self.scene.head_of(b).map(On::Instance) } else { None } } else { None };
                let at = node_on(self.scene, head.unwrap_or(on), hook);
                place(self.scene, model, at, 0);
                if code == 1703 {
                    self.scene.play_channel(model, "impact", 1.0, 4, 0.0);
                }
            }
            _ => {}
        }
    }

    fn prog_remove(&mut self, code: u16) {
        // : the shell off on the object (CSWCObject's anim base : the head's
        // Gob first for a head-and-body creature, then the body's).
        if is_shell(code) {
            let on = self.live().on;
            for i in shell_gobs(self.scene, on) {
                disable_shell(self.scene, i);
            }
            return;
        }
        match progfx(code) {
            ProgFx::Range200 | ProgFx::Range500 => return self.with_range(|_, t| crate::vfx_ranges::remove_unhilite(t)),
            ProgFx::Colour => return self.with_range(|_, t| crate::vfx_ranges::remove_400(code, t)),
            ProgFx::EnvironmentMap => return self.with_range(|_, t| crate::vfx_ranges::remove_env_map(t)),
            ProgFx::Range1800 => return self.with_range(|_, t| crate::vfx_ranges::remove_1800(code, t)),
            _ => {}
        }
        // The beam's and the attachment's removals detach the model; the spell visual has none.
        if matches!(progfx(code), ProgFx::Beam(_) | ProgFx::Attachment(..))
            && let Some((model, _)) = self.live().prog
        {
            self.scene.instances[model].hidden = true;
        }
    }

    fn prog_update(&mut self, code: u16, ms: u32) {
        match progfx(code) {
            // reads the duration code itself: the running code is it in the
            // duration phase, the only phase these ranges are used in (the timer is the
            // effect's own there; in the impact and cessation phases the frame counts it down as
            // well, which this copy does not).
            ProgFx::Colour => {
                let duration = self.live().effect.progfx[1].unwrap_or(0xffff);
                self.with_range(|fx, t| fx.update_400(duration, t, ms));
            }
            ProgFx::Range500 => self.with_range(|fx, t| fx.update_500(t, ms)),
            _ => {}
        }
    }

    fn prog_priority(&mut self, code: u16) -> Option<u8> {
        match progfx(code) {
            ProgFx::Range200 | ProgFx::Colour if self.live().fx.priority != 0 => Some(self.live().fx.priority),
            _ => None,
        }
    }

    fn reattach_prog(&mut self, code: u16) {
        if is_shell(code) {
            self.apply_shell(code);
        }
    }

    fn prog_free(&mut self) {
        if let Some((model, _)) = self.live().prog.take() {
            release(self.scene, model);
        }
    }

    fn prog_impact_length(&mut self) -> Option<f32> {
        let (model, _) = self.live().prog?;
        crate::anim::find_animation(&self.scene.instances[model].chain, "impact").map(|a| a.length)
    }

    fn attach(&mut self) {
        let (on, models, orientation_off) = {
            let l = self.live();
            (l.on, l.models, l.row.orientation_off)
        };
        for (slot, model) in models.iter().enumerate() {
            let Some(model) = *model else { continue };
            // The head slot on the head's model when the creature has one (GetProperty0x68's
            // == 3: the body-and-head anim base).
            let target = match (slot, on) {
                (HEAD, On::Instance(b)) => self.scene.head_of(b).map(On::Instance).unwrap_or(on),
                _ => on,
            };
            let (kind, prefix) = match target {
                On::Instance(t) => (self.scene.instances[t].placed.kind, self.scene.instances[t].placed.model.clone()),
                On::Point(_) => (ObjectKind::Creature, String::new()),
            };
            // An effect at a point: its models stand there (the dummy creature's nodes, taken as
            // its origin; `add_visual_effect` set their base).
            if let On::Point(_) = target {
                self.scene.instances[model].hidden = false;
                continue;
            }
            let at = node_on(self.scene, target, &slot_node(kind, &prefix, slot));
            if at.is_none() {
                let v = self.live().effect.visual;
                self.scene.vfx.note(format!("{v}: slot {slot}: the object has no {} node: not attached", slot_node(kind, &prefix, slot)));
            }
            place(self.scene, model, at, if orientation_off { 3 } else { 0 });
        }
        // A programmatic model its apply never hung on a node stays out of the scene.
        if let Some((model, _)) = self.live().prog
            && self.scene.instances[model].attach.is_some()
        {
            self.scene.instances[model].hidden = false;
        }
    }

    fn detach(&mut self) {
        let models = self.live().models;
        for model in models.into_iter().flatten() {
            self.scene.instances[model].hidden = true;
        }
        if let Some((model, _)) = self.live().prog {
            self.scene.instances[model].hidden = true;
        }
    }

    // StartVisualEffect plays both sounds only when the object is there; here it
    // always is (a point's is the dummy creature).
    fn sound_once(&mut self, name: &str) {
        let v = self.live().effect.visual;
        let on = self.live().on;
        let [x, y, z] = self.scene.vfx_object_position(on);
        // CExoSound::Play3DOneShotSound adds its fifth argument (1.5) to z.
        let at = [x, y, z + 1.5];
        self.scene.vfx.note(format!("{v}: sound {name} (once) at {at:?}"));
        self.scene.vfx.push_sound(SoundEvent::Once { name: name.to_string(), at });
    }

    fn sound_loop(&mut self, name: &str) {
        let v = self.live().effect.visual;
        let id = self.scene.vfx.next_loop;
        self.scene.vfx.next_loop = id.wrapping_add(1);
        if let Some(old) = self.live().sound_loop.replace(id) {
            self.scene.vfx.push_sound(SoundEvent::Stop { id: old });
        }
        self.scene.vfx.note(format!("{v}: sound {name} (looping, source {id})"));
        self.scene.vfx.push_sound(SoundEvent::Loop { id, name: name.to_string() });
    }

    fn sound_stop(&mut self) {
        if let Some(id) = self.live().sound_loop.take() {
            self.scene.vfx.push_sound(SoundEvent::Stop { id });
        }
    }

    fn shake(&mut self, kind: i32, delay_ms: u32, duration_ms: u32) {
        let v = self.live().effect.visual;
        // The module's (type 1) or ShakeCamera (type 2): follow.rs ModuleShake.
        match kind {
            1 => self.scene.vfx.shake.shake_type1(delay_ms as i32),
            _ => self.scene.vfx.shake.shake_camera(delay_ms as i32, duration_ms as i32),
        }
        self.scene.vfx.note(format!("{v}: camera shake {kind} ({delay_ms} ms delay, {duration_ms} ms)"));
    }
}

impl SceneHost<'_> {
    fn apply_shell(&mut self, code: u16) {
        let Some(texture) = shell_texture(code) else { return };
        let on = self.live().on;
        let v = self.live().effect.visual;
        let gobs = shell_gobs(self.scene, on);
        for &i in &gobs {
            enable_shell(self.scene, i, &texture.to_ascii_lowercase(), SHELL_BUMP);
        }
        self.scene.vfx.note(format!("{v}: shell {code} {texture} on instances {gobs:?}"));
    }
}

/// The Gobs CSWCObject::EnableBumpedOutShell reaches for an effect's object: a head-and-body
/// creature's head Gob and then its body's; none for a point.
fn shell_gobs(scene: &Scene, on: On) -> Vec<usize> {
    let On::Instance(b) = on else { return Vec::new() };
    scene.head_of(b).into_iter().chain(std::iter::once(b)).collect()
}

pub fn enable_shell(scene: &mut Scene, instance: usize, name: &str, bump: f32) {
    scene.vfx.shells.entry(instance).or_insert(Shell { on: false, texture: None, blending: tsl_formats::txi::Blending::Normal, bump: 0.0 }).on = true;
    let Some(res) = scene.vfx.res() else { return };
    let Some(texture) = res.texture(name) else { return };
    let has_txi = texture.texture.txi.is_some() || res.read(name, "txi").ok().flatten().is_some();
    if !has_txi {
        return;
    }
    let blending = shell_blending(&texture.txi);
    if let Some(shell) = scene.vfx.shells.get_mut(&instance) {
        shell.texture = Some(texture);
        shell.blending = blending;
        shell.bump = bump;
    }
}

/// Gob::virtual method: when is set, cleared, every part's shell texture released
/// (0) and = 0.
pub fn disable_shell(scene: &mut Scene, instance: usize) {
    if let Some(shell) = scene.vfx.shells.get_mut(&instance)
        && shell.on
    {
        shell.on = false;
        shell.texture = None;
        shell.bump = 0.0;
    }
}

/// Where a node of an object stands: (instance, node). "root" is the model's root part
/// a point has no instance.
fn node_on(scene: &Scene, on: On, name: &str) -> Option<(usize, usize)> {
    let On::Instance(i) = on else { return None };
    let model = &scene.instances.get(i)?.model;
    if name.eq_ignore_ascii_case("root") {
        return model.nodes.iter().position(|n| n.parent.is_none()).map(|n| (i, n));
    }
    model.find(name).map(|n| (i, n))
}

fn beam_node_or_root(scene: &Scene, on: Option<On>, name: String) -> String {
    match on {
        Some(On::Instance(i)) if scene.instances.get(i).is_some() && node_on(scene, On::Instance(i), &name).is_none() => "root".to_string(),
        _ => name,
    }
}

/// An object's kind and the text the beam's placeable and door names start with (the /
/// text, taken as the model's name as for [`slot_node`]).
fn kind_and_prefix(scene: &Scene, on: Option<On>) -> (ObjectKind, String) {
    match on {
        Some(On::Instance(i)) if i < scene.instances.len() => (scene.instances[i].placed.kind, scene.instances[i].placed.model.clone()),
        _ => (ObjectKind::Creature, String::new()),
    }
}

/// A model of the effects' resources in the scene, out of sight: a pooled one of the same
/// name, else a new instance (NewCAurObject).
fn spawn(scene: &mut Scene, model: &str) -> Option<usize> {
    if let Some(k) = scene.vfx.pool.iter().position(|(m, _)| m.eq_ignore_ascii_case(model)) {
        let (_, i) = scene.vfx.pool.remove(k);
        reset(scene, i);
        return Some(i);
    }
    let placed = Placed {
        kind: ObjectKind::Placeable,
        object: None,
        model: model.to_string(),
        position: [0.0; 3],
        facing: 0.0,
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: None,
        animation: None,
        template: model.to_string(),
        weapons: Vec::new(),
        client: None,
    };
    let mut res = scene.vfx.res.take()?;
    let i = scene.add(&mut res, placed, None);
    scene.vfx.res = Some(res);
    let i = i?;
    // A new Gob plays nothing until the effect asks.
    reset(scene, i);
    Some(i)
}

/// A pooled or new model as NewCAurObject leaves it: no animation, the rest pose, its emitters
/// new, out of the scene.
fn reset(scene: &mut Scene, i: usize) {
    let time = scene.time;
    let inst = &mut scene.instances[i];
    inst.animations.clear();
    inst.then = None;
    inst.overlay = None;
    inst.once = false;
    inst.clock = 0.0;
    inst.rate = 1.0;
    inst.weight = 1.0;
    inst.transition = 0.0;
    inst.started = time;
    inst.pose = None;
    inst.attach = None;
    inst.attach_mode = 0;
    inst.pins.clear();
    inst.pin_points.clear();
    inst.hidden = true;
    for e in scene.emitters.iter_mut().filter(|e| e.instance == i) {
        e.emitter = crate::particles::Emitter::new(e.emitter.def.clone(), e.emitter.base.clone());
        e.anim_time = None;
    }
}

/// Into the pool.
fn release(scene: &mut Scene, i: usize) {
    scene.instances[i].hidden = true;
    scene.instances[i].attach = None;
    scene.clear_instance_emitters(i);
    let name = scene.instances[i].placed.model.clone();
    scene.vfx.pool.push((name, i));
}

/// A model attached at a node (Gob::virtual method: mode 0 the node's transform, 3 its position
/// only) or, with no node, left out of the scene (virtual method finds no part: no behaviour, no
/// scene).
fn place(scene: &mut Scene, model: usize, at: Option<(usize, usize)>, mode: u8) {
    let inst = &mut scene.instances[model];
    match at {
        Some(node) => {
            inst.attach = Some(node);
            inst.attach_mode = mode;
            inst.hidden = false;
        }
        None => inst.hidden = true,
    }
}

impl Scene {
    /// The viewer's resources for effects (main.rs sets them when it builds the scene).
    pub fn set_vfx_source(&mut self, game: PathBuf, module: Option<String>, pack: String) {
        self.vfx.source = Some(Source { game, module, pack, anim_packs: None });
        self.vfx.res = None;
        self.vfx.table = None;
    }

    /// Propagates a mounted Redeemed animation pack registry onto `self.vfx.source` so dynamically
    /// rebuilt creatures (armor swaps, party additions) inherit the spliced clip-pack supermodels.
    pub fn set_vfx_anim_packs(&mut self, packs: Option<tsl_anim::ClipPackRegistry>) {
        if let Some(s) = self.vfx.source.as_mut() {
            s.anim_packs = packs.clone();
        }
        if let (Some(res), Some(p)) = (self.vfx.res.as_mut(), packs) {
            res.set_anim_packs(p);
        }
    }

    /// CSWCObject::AddVisualEffect (0x7f0790): load, start, show; then the object's effects of
    /// its class shown by priority (DetachVisualEffect and ActivateHardCodedVisualWithHighestPriority).
    pub fn add_visual_effect(&mut self, request: &Request) -> Result<(), String> {
        // Visual 1020 (VFX_IMP_SPEED_KNIGHT) once only.
        if request.visual == 0x3fc && self.vfx.live.iter().any(|l| !l.removed && l.on == request.on && l.effect.visual == 0x3fc) {
            return Ok(());
        }
        let table = self.vfx.table().ok_or("no visualeffects.2da (no resources for effects)")?;
        let row = Row::read(&table, request.visual);
        let point = match request.on {
            On::Point(p) => Some(p),
            On::Instance(_) => None,
        };
        let loaded = load(&row, if point.is_some() { Some(3) } else { request.size }, request.once);
        let mut models = [None; 3];
        for (slot, name) in loaded.models.iter().enumerate() {
            if !name.is_empty() {
                models[slot] = spawn(self, name);
                if models[slot].is_none() {
                    self.vfx.note(format!("{}: no model {name}", request.visual));
                }
            }
        }
        // An effect at a point: its models stand there (the dummy creature's nodes, taken as
        // its origin).
        if let Some(p) = point {
            for m in models.into_iter().flatten() {
                self.instances[m].base = Mat4::from_translation(p);
            }
        }
        let present = models.map(|m| m.is_some());
        let effect = Effect::new(request.visual, &loaded, present, request.once);
        let other = request.other.map(On::Instance);
        let (kind, prefix) = kind_and_prefix(self, other);
        let source_node = beam_node_or_root(self, other, beam_source_node(kind, &prefix, request.source_flag));
        let (kind, prefix) = kind_and_prefix(self, Some(request.on));
        let target_node = beam_node_or_root(self, Some(request.on), beam_target_node(kind, &prefix, request.target_flag));
        self.vfx.live.push(Live {
            on: request.on,
            other: request.other,
            row: row.clone(),
            effect,
            models,
            prog: None,
            source_node,
            target_node,
            removed: false,
            sound_loop: None,
            fx: crate::vfx_ranges::Fx::default(),
        });
        let index = self.vfx.live.len() - 1;
        let mut effect = self.vfx.live[index].effect.clone();
        {
            // AddTail, StartVisualEffect, ShowVisualEffect(0), DetachVisualEffect, then the
            // class's ActivateHardCodedVisualWithHighestPriority attaches it again.
            let mut host = SceneHost { scene: self, live: index };
            effect.start(&mut host, &row);
            effect.show(&mut host);
            effect.detach(&mut host);
        }
        self.vfx.live[index].effect = effect;
        self.activate(index);
        let names: Vec<&str> = loaded.models.iter().map(String::as_str).filter(|m| !m.is_empty()).collect();
        self.vfx.note(format!(
            "{} {}: models [{}], programmatic {:?}, {}",
            request.visual,
            row.type_fd,
            names.join(", "),
            loaded.progfx,
            if request.once { "once" } else { "kept" }
        ));
        Ok(())
    }

    /// CSWCObject::DeleteVisualEffect: the object's first effect with the visual that
    /// isn't stopped is stopped (its cessation): DetachVisualEffectsMatchingHardCodedClass
    /// StopVisualEffect(1), then the class's priority. The detach matters when the
    /// stopped effect was detached: its stop still takes the object's shell off, and the sibling
    /// detached first is re-attached (its shell re-applied). False when there is none.
    pub fn delete_visual_effect(&mut self, on: On, visual: u16) -> bool {
        let Some(index) = self.vfx.live.iter().position(|l| !l.removed && l.on == on && l.effect.visual == visual && !l.effect.stopped) else { return false };
        self.detach_matching(index);
        let mut effect = self.vfx.live[index].effect.clone();
        let row = self.vfx.live[index].row.clone();
        effect.stop(&mut SceneHost { scene: self, live: index }, &row, true);
        self.vfx.live[index].effect = effect;
        self.activate(index);
        true
    }

    /// The object's effects of the effect's class (ActivateHardCodedVisualWithHighestPriority
    /// 0x7f0ca0, without the dark-area test, which no effect here sets): those without a
    /// priority attached; of those with one, the lowest priority attached (the last of equals)
    /// the rest detached.
    fn activate(&mut self, index: usize) {
        let (on, class) = (self.vfx.live[index].on, self.vfx.live[index].effect.class);
        let mine: Vec<usize> = (0..self.vfx.live.len()).filter(|&k| {
            let l = &self.vfx.live[k];
            !l.removed && l.on == on && !l.effect.stopped && l.effect.class == class
        }).collect();
        let mut best: Option<(u8, usize)> = None;
        for &k in &mine {
            let p = self.vfx.live[k].effect.priority;
            if p != 0 && best.is_none_or(|(b, _)| p <= b) {
                best = Some((p, k));
            }
        }
        for k in mine {
            let mut effect = self.vfx.live[k].effect.clone();
            {
                let mut host = SceneHost { scene: self, live: k };
                if effect.priority == 0 || best.is_some_and(|(_, b)| b == k) {
                    if !effect.attached {
                        effect.reattach(&mut host);
                    }
                } else if effect.attached {
                    effect.detach(&mut host);
                }
            }
            self.vfx.live[k].effect = effect;
        }
    }

    /// CSWCObject::DetachVisualEffectsMatchingHardCodedClass (0x7f0f70) for the effect `index`
    /// (a done one-shot, or one DeleteVisualEffect stops): the object's first other effect of the same class (not a beam's, class 7) with a
    /// priority that isn't stopped is detached if attached; the walk ends at it either way.
    fn detach_matching(&mut self, index: usize) {
        let (on, class) = (self.vfx.live[index].on, self.vfx.live[index].effect.class);
        if class == 7 {
            return;
        }
        let Some(k) = (0..self.vfx.live.len()).find(|&k| {
            let l = &self.vfx.live[k];
            k != index && !l.removed && l.on == on && l.effect.class == class && l.effect.priority != 0 && !l.effect.stopped
        }) else {
            return;
        };
        if self.vfx.live[k].effect.attached {
            let mut effect = self.vfx.live[k].effect.clone();
            effect.detach(&mut SceneHost { scene: self, live: k });
            self.vfx.live[k].effect = effect;
        }
    }

    /// Where an effect's object stands: an instance's position, or the
    /// point (the dummy creature's).
    pub fn vfx_object_position(&self, on: On) -> [f32; 3] {
        match on {
            On::Instance(i) => self.instances.get(i).map_or([0.0; 3], |inst| inst.base.w_axis.xyz().to_array()),
            On::Point(p) => p.to_array(),
        }
    }

    /// The effects' looping sources playing and where their objects stand now (
    /// SetPosition each frame): (source, position).
    pub fn vfx_sound_loops(&self) -> Vec<(u32, [f32; 3])> {
        self.vfx.live.iter().filter(|l| !l.removed).filter_map(|l| l.sound_loop.map(|id| (id, self.vfx_object_position(l.on)))).collect()
    }

    /// A spell's cast visuals on the caster: CSWCSpellCastVisual::LoadCastVisual and its timers
    /// (cast_visual.rs, through combat_fx.rs `load_cast_visual`).
    pub fn add_cast_visual(&mut self, caster: usize, spell: u32) -> usize {
        self.load_cast_visual(caster, spell)
    }

    /// Immediately unloads and releases every live VFX and cast visual whose target (`on`) or
    /// beam source (`other`) is in `instances`. Called by `Scene::remove_object` so beams keyed
    /// on a removed target (e.g. Force Shock / Lightning attached to the caster's `handconjure`)
    /// never linger on the caster after the target fades out or is destroyed.
    pub(crate) fn clear_vfx_for_instances(&mut self, instances: &[usize]) {
        if instances.is_empty() {
            return;
        }
        for k in (0..self.vfx.casts.len()).rev() {
            let inst = self.vfx.casts[k].instance;
            let attached_to_removed = self.instances.get(inst).and_then(|i| i.attach).is_some_and(|(p, _)| instances.contains(&p));
            if instances.contains(&inst) || attached_to_removed {
                let c = self.vfx.casts.remove(k);
                release(self, c.instance);
            }
        }
        for index in 0..self.vfx.live.len() {
            if self.vfx.live[index].removed {
                continue;
            }
            let hits_on = matches!(self.vfx.live[index].on, On::Instance(i) if instances.contains(&i));
            let hits_other = self.vfx.live[index].other.is_some_and(|o| instances.contains(&o));
            if hits_on || hits_other {
                self.unload_live_vfx(index);
            }
        }
        self.vfx.live.retain(|l| !l.removed);
    }

    /// Unloads a single live VFX entry (`prog_free`, `sound_stop`, releases all model instances,
    /// and marks `removed = true`).
    fn unload_live_vfx(&mut self, index: usize) {
        let mut host = SceneHost { scene: self, live: index };
        host.prog_free();
        host.sound_stop();
        let models = host.live().models;
        for m in models.into_iter().flatten() {
            release(self, m);
        }
        self.vfx.live[index].removed = true;
    }

    /// UpdateVisualEffectsList for every object: each effect's frame, its class's
    /// priority, and the effects done removed and unloaded. `dt` in seconds, given to the
    /// effects in whole milliseconds as the object's holds them.
    pub(crate) fn vfx_frame(&mut self, dt: f32) {
        if dt > 0.0 {
            for k in (0..self.vfx.casts.len()).rev() {
                self.vfx.casts[k].left -= dt;
                if self.vfx.casts[k].left <= 0.0 {
                    let c = self.vfx.casts.remove(k);
                    release(self, c.instance);
                }
            }
        }
        if self.vfx.live.is_empty() {
            return;
        }
        if dt > 0.0 {
            self.vfx.carry += dt * 1000.0;
        }
        let ms = self.vfx.carry as u32;
        self.vfx.carry -= ms as f32;
        for index in 0..self.vfx.live.len() {
            if self.vfx.live[index].removed {
                continue;
            }
            // A beam (other.is_some) whose target or caster instance is hidden or gone must
            // stop immediately so lightning/drain rays never remain stuck on the caster's hand.
            let orphan_beam = self.vfx.live[index].other.is_some_and(|o| {
                self.instances.get(o).is_none_or(|inst| inst.hidden)
                    || matches!(self.vfx.live[index].on, On::Instance(i) if self.instances.get(i).is_none_or(|inst| inst.hidden))
            });
            if orphan_beam {
                self.unload_live_vfx(index);
                continue;
            }
            let mut effect = self.vfx.live[index].effect.clone();
            effect.frame(&mut SceneHost { scene: self, live: index }, ms);
            self.vfx.live[index].effect = effect;
            self.activate(index);
            if self.vfx.live[index].effect.is_done() {
                // A one-shot effect: DetachVisualEffectsMatchingHardCodedClass, then
                // the class's priority again (the effect is stopped: it takes no part).
                if !self.vfx.live[index].effect.kept {
                    self.detach_matching(index);
                    self.activate(index);
                }
                // UnloadVisualEffect: the programmatic effect freed, the models deleted; the
                // destructor deletes the looping sound source.
                self.unload_live_vfx(index);
            }
        }
        self.vfx.live.retain(|l| !l.removed);
        // The attached models' Gob transform (their emitters' "inherit" and draw order read it).
        for l in &self.vfx.live {
            for m in l.models.iter().flatten().copied().chain(l.prog.map(|p| p.0)) {
                if let Some((parent, node)) = self.instances[m].attach
                    && let Some(w) = self.instances.get(parent).and_then(|p| p.world.get(node)).copied()
                {
                    self.instances[m].base = if self.instances[m].attach_mode == 3 { Mat4::from_translation(w.w_axis.xyz()) } else { w };
                }
            }
        }
    }
}

/// A spec of the debug switch (`--vfx`, `--drive vfx=`): `ROW` on the default object,
/// `ROW@TAG` on the object tagged TAG, `ROW@TAG<FROM` a beam from FROM to TAG, `ROW@X;Y;Z` at a
/// point, a `:once` or `:kept` suffix for the way it is sent (by default as the server sends the
/// row: Type_FD "F" once, else kept), `cast:SPELL[@TAG]` a spell's cast visuals.
#[derive(Clone, Debug, PartialEq)]
pub enum Spec {
    Visual { visual: u16, on: Option<String>, from: Option<String>, point: Option<Vec3>, once: Option<bool> },
    Cast { spell: u32, on: Option<String> },
}

impl Spec {
    pub fn parse(text: &str) -> Result<Spec, String> {
        let text = text.trim();
        if let Some(rest) = text.strip_prefix("cast:") {
            let (spell, on) = match rest.split_once('@') {
                Some((s, t)) => (s, Some(t.to_string())),
                None => (rest, None),
            };
            return Ok(Spec::Cast { spell: spell.parse().map_err(|_| format!("vfx: cast:{spell}: not a spells.2da row"))?, on });
        }
        let (body, once) = match text.rsplit_once(':') {
            Some((b, "once")) => (b, Some(true)),
            Some((b, "kept")) => (b, Some(false)),
            // --drive's vfx=ROW:TAG.
            Some((b, t)) if !b.contains('@') => return Spec::parse(&format!("{b}@{t}")),
            _ => (text, None),
        };
        let (row, target) = match body.split_once('@') {
            Some((r, t)) => (r, Some(t)),
            None => (body, None),
        };
        let visual: u16 = row.parse().map_err(|_| format!("vfx: {row}: not a visualeffects.2da row"))?;
        let (mut on, mut from, mut point) = (None, None, None);
        if let Some(t) = target {
            let (to, src) = match t.split_once('<') {
                Some((a, b)) => (a, Some(b.to_string())),
                None => (t, None),
            };
            from = src;
            let xyz: Vec<f32> = to.split(';').filter_map(|v| v.trim().parse().ok()).collect();
            if let [x, y, z] = xyz[..] {
                point = Some(Vec3::new(x, y, z));
            } else if !to.is_empty() {
                on = Some(to.to_string());
            }
        }
        Ok(Spec::Visual { visual, on, from, point, once })
    }
}

/// A tag's object: its scene instance and appearance row.
pub type Tagged = Option<(usize, Option<u32>)>;

impl Scene {
    /// appearance.2da SIZECATEGORY of an appearance (C2DA::GetINTEntry: None for an empty
    /// cell, which LoadVisualEffect takes as 3).
    pub fn vfx_size_category(&mut self, appearance: u32) -> Option<i32> {
        let table = self.vfx.res()?.table("appearance")?;
        table.get(appearance as usize, "sizecategory").map(|v| atoi(v.trim()))
    }

    /// Applies a debug spec. `find` answers a tag with its scene instance and appearance;
    /// `default` is the object a spec without a tag goes on.
    pub fn apply_vfx_spec(&mut self, spec: &Spec, find: &dyn Fn(&str) -> Tagged, default: Tagged) -> Result<String, String> {
        let object = |tag: &Option<String>| -> Result<(usize, Option<u32>), String> {
            match tag {
                Some(t) => find(t).ok_or_else(|| format!("vfx: no object tagged {t}")),
                None => default.ok_or_else(|| "vfx: no object to put it on (give @TAG)".to_string()),
            }
        };
        match spec {
            Spec::Cast { spell, on } => {
                let (i, _) = object(on)?;
                let n = self.add_cast_visual(i, *spell);
                Ok(format!("vfx: spell {spell}'s cast visuals on instance {i}: {n} model(s)"))
            }
            Spec::Visual { visual, on, from, point, once } => {
                let table = self.vfx.table().ok_or("vfx: no visualeffects.2da")?;
                let row = Row::read(&table, *visual);
                let once = once.unwrap_or(row.type_fd.eq_ignore_ascii_case("F"));
                let (target, size) = match point {
                    Some(p) => (On::Point(*p), None),
                    None => {
                        let (i, appearance) = object(on)?;
                        (On::Instance(i), appearance.and_then(|a| self.vfx_size_category(a)))
                    }
                };
                let other = match from {
                    Some(f) => Some(find(f).ok_or_else(|| format!("vfx: no object tagged {f}"))?.0),
                    None => None,
                };
                let request = Request { visual: *visual, once, on: target, other, source_flag: 0, target_flag: 0, size };
                self.add_visual_effect(&request)?;
                let at = |i: usize| self.instances[i].placed.position;
                let place = match target {
                    On::Instance(i) => format!("instance {i} ({}) at {:?}", self.instances[i].placed.template, at(i)),
                    On::Point(p) => format!("the point {p}"),
                };
                Ok(format!("vfx: {visual} ({}) {} on {place}{}", row.type_fd, if once { "once" } else { "kept" }, other.map(|o| format!(" from instance {o} at {:?}", at(o))).unwrap_or_default()))
            }
        }
    }

    /// A tsl-sim request (tsl_sim::vfx::Request) on the scene: `instance_of` an object's scene
    /// instance, `appearance_of` its appearance row.
    pub fn apply_sim_vfx(&mut self, request: &tsl_sim::vfx::Request, instance_of: &dyn Fn(u32) -> Option<usize>, appearance_of: &dyn Fn(u32) -> Option<u32>) {
        use tsl_sim::vfx::Request as R;
        let size = |s: &mut Scene, id: u32| appearance_of(id).and_then(|a| s.vfx_size_category(a));
        let result = match *request {
            R::Once { visual, on, point, other, flag } => {
                let target = if on == INVALID { Some(On::Point(Vec3::from(point))) } else { instance_of(on).map(On::Instance) };
                match target {
                    Some(t) => {
                        let size = if on == INVALID { None } else { size(self, on) };
                        let other = if other == INVALID { None } else { instance_of(other) };
                        self.add_visual_effect(&Request { visual, once: true, on: t, other, source_flag: flag, target_flag: 0, size })
                    }
                    None => Err(format!("{visual}: object {on:#x} isn't in the scene")),
                }
            }
            R::Add { visual, on, target, flag } => match instance_of(on) {
                Some(i) => {
                    let size = size(self, on);
                    let other = if target == INVALID { None } else { instance_of(target) };
                    self.add_visual_effect(&Request { visual, once: false, on: On::Instance(i), other, source_flag: flag, target_flag: 0, size })
                }
                None => Err(format!("{visual}: object {on:#x} isn't in the scene")),
            },
            R::Delete { visual, on } => {
                if let Some(i) = instance_of(on) {
                    self.delete_visual_effect(On::Instance(i), visual);
                }
                Ok(())
            }
            R::Cast { caster, spell, target, point, travel_ms } => {
                if let Some(i) = instance_of(caster) {
                    self.add_cast_visual(i, spell);
                    // Launch spell/grenade projectiles both for object-targeted casts and
                    // point-targeted throws (grenades pass target == INVALID + world `point`).
                    let target_inst = instance_of(target);
                    let end = target_inst
                        .map(|t| self.instances[t].base.w_axis.truncate().to_array())
                        .unwrap_or(point);
                    if target_inst.is_some() || point != [0.0; 3] {
                        self.launch_spell_projectile(i, spell, target_inst, end, travel_ms);
                    }
                }
                Ok(())
            }
        };
        if let Err(e) = result {
            self.vfx.note(e);
        }
    }

    /// Applies or removes the stealth cloak visual:
    /// adds visual 8002 (`fx_tex_stealth` + alpha) on `0 -> 1`, removes 8002/8000 and plays
    /// one-shot 8001 de-stealth burst when `!on && flash`, and updates alpha on body & children.
    pub fn set_stealth_visual(&mut self, instance: usize, on: bool, flash: bool, size: Option<i32>) {
        if on {
            let _ = self.add_visual_effect(&Request {
                visual: 8002,
                once: false,
                on: On::Instance(instance),
                other: None,
                source_flag: 0,
                target_flag: 0,
                size,
            });
        } else {
            self.delete_visual_effect(On::Instance(instance), 8002);
            self.delete_visual_effect(On::Instance(instance), 8000);
            if flash {
                let _ = self.add_visual_effect(&Request {
                    visual: 8001,
                    once: true,
                    on: On::Instance(instance),
                    other: None,
                    source_flag: 0,
                    target_flag: 0,
                    size,
                });
            }
        }
        let alpha = if on { 0.35 } else { 1.0 };
        self.set_alpha(instance, alpha);
        let descendants: Vec<usize> = (0..self.instances.len())
            .filter(|&k| k != instance && self.instances[k].attach.is_some() && self.top_instance(k) == instance)
            .collect();
        for child in descendants {
            self.set_alpha(child, alpha);
        }
    }
}

/// The yaw quaternion facing from `from` toward `to` in the ground plane (
/// YawPitchRoll(Yaw(normalize(to - from)))): (0,0,0) under a squared length of 1e-4.
pub fn facing_quat(from: Vec3, to: Vec3) -> Quat {
    let d = to - from;
    if d.length_squared() <= 1e-4 {
        return Quat::IDENTITY;
    }
    let d = d.normalize();
    Quat::from_rotation_z(d.y.atan2(d.x))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recording host: what the engine would have been asked, in order.
    #[derive(Default)]
    struct Rec {
        anims: [Vec<(&'static str, f32)>; 3],
        calls: Vec<String>,
        prog_len: Option<f32>,
    }

    impl Host for Rec {
        fn play(&mut self, slot: usize, name: &str, flags: u32) -> Option<f32> {
            let len = self.anims[slot].iter().find(|(n, _)| *n == name).map(|a| a.1);
            if len.is_some() {
                self.calls.push(format!("play {slot} {name} {flags}"));
            }
            len
        }
        fn length(&mut self, slot: usize, name: &str) -> Option<f32> {
            self.anims[slot].iter().find(|(n, _)| *n == name).map(|a| a.1)
        }
        fn prog_load(&mut self, code: u16) {
            self.calls.push(format!("load {code}"));
        }
        fn prog_apply(&mut self, code: u16) {
            self.calls.push(format!("apply {code}"));
        }
        fn prog_remove(&mut self, code: u16) {
            self.calls.push(format!("remove {code}"));
        }
        fn prog_update(&mut self, _code: u16, _ms: u32) {}
        fn reattach_prog(&mut self, code: u16) {
            self.calls.push(format!("reattach {code}"));
        }
        fn prog_free(&mut self) {
            self.calls.push("free".into());
        }
        fn prog_impact_length(&mut self) -> Option<f32> {
            self.prog_len
        }
        fn attach(&mut self) {
            self.calls.push("attach".into());
        }
        fn detach(&mut self) {
            self.calls.push("detach".into());
        }
        fn sound_once(&mut self, name: &str) {
            self.calls.push(format!("sound {name}"));
        }
        fn sound_loop(&mut self, name: &str) {
            self.calls.push(format!("loop {name}"));
        }
        fn sound_stop(&mut self) {}
        fn shake(&mut self, kind: i32, delay: u32, duration: u32) {
            self.calls.push(format!("shake {kind} {delay} {duration}"));
        }
    }

    fn install() -> Option<std::path::PathBuf> {
        let game = crate::steam_install()?;
        game.join("chitin.key").is_file().then_some(game)
    }

    fn table() -> Option<std::rc::Rc<TwoDA>> {
        let game = install()?;
        Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK).ok()?.table("visualeffects")
    }

    /// Runs frames of `ms` until done (or `limit` frames): the frame it was done at.
    fn run(e: &mut Effect, host: &mut Rec, ms: u32, limit: u32) -> Option<u32> {
        (1..=limit).find(|_| {
            e.frame(host, ms);
            e.is_done()
        })
    }

    #[test]
    fn rows_by_label_and_the_root_by_size() {
        let Some(t) = table() else { return };
        // VFX_IMP_HEAL 1019: Imp_Root_M_Node v_heal_imp; a size 0 creature gets no root model.
        let heal = Row::read(&t, 1019);
        assert_eq!(heal.type_fd, "F");
        assert_eq!(load(&heal, Some(3), true).models, ["v_heal_imp".to_string(), String::new(), String::new()]);
        assert_eq!(load(&heal, Some(5), true).models[ROOT], "v_heal_imp", "H and L empty: M");
        assert_eq!(load(&heal, Some(0), true).models[ROOT], "");
        assert_eq!(load(&heal, None, true).models[ROOT], "v_heal_imp", "no creature: size 3");
        // VFX_IMP_FORCE_PUSH 1014: a head and an impact model.
        let push = Row::read(&t, 1014);
        assert_eq!(load(&push, None, true).models, [String::new(), "v_fpush_imp".to_string(), "v_fpush2_imp".to_string()]);
        assert_eq!(push.sound_impact, "v_imp_frcpush");
        // VFX_PRO_DEATH_FIELD 1006: no root model, so its ProgFX_Impact 1402 is read.
        let field = Row::read(&t, 1006);
        assert_eq!(load(&field, None, true).progfx, [Some(1402), None, None]);
        // VFX_DUR_SPEED 2004: a kept effect reads the duration (1601); once, it doesn't.
        let speed = Row::read(&t, 2004);
        assert_eq!(load(&speed, None, false).progfx, [None, Some(1601), None]);
        assert_eq!(load(&speed, None, true).progfx, [None, None, None]);
        // A row that doesn't exist is an empty effect.
        assert_eq!(Row::read(&t, 1013), Row { visual: 1013, ..Row::default() });
        // The install's column is "soundcessastion": the game's "SoundCessation" finds nothing.
        assert_eq!(Row::read(&t, 2040).sound_cessation, "");
        assert_eq!(Row::read(&t, 6002).shake_type, 2);
    }

    #[test]
    fn root_models_win_over_progfx() {
        let row = Row { root_m: "a".into(), progfx_impact: Some(1405), ..Row::default() };
        assert_eq!(load(&row, None, true).progfx, [None; 3]);
        let row = Row { root_l: "l".into(), root_m: "m".into(), root_h: "h".into(), ..Row::default() };
        assert_eq!(load(&row, Some(5), true).models[ROOT], "h");
        assert_eq!(load(&row, Some(4), true).models[ROOT], "l");
        assert_eq!(load(&row, Some(1), true).models[ROOT], "m");
        let row = Row { root_m: "m".into(), ..Row::default() };
        assert_eq!(load(&row, Some(4), true).models[ROOT], "m", "L empty: M");
    }

    #[test]
    fn progfx_classes_as_game_compares() {
        assert_eq!(progfx_class(150), 2);
        assert_eq!(progfx_class(301), 4);
        assert_eq!(progfx_class(609), 7);
        assert_eq!(progfx_class(1202), 0xc);
        assert_eq!(progfx_class(1405), 0xf);
        // 0x72 / 0x74 where 0x578 / 0x6a4 were meant.
        assert_eq!(progfx_class(1300), 0xf);
        assert_eq!(progfx_class(1599), 0xf);
        assert_eq!(progfx_class(1600), 0);
        assert_eq!(progfx_class(1700), 0);
        assert_eq!(progfx_class(0xffff), 0);
    }

    #[test]
    fn programmatic_effects_by_range() {
        assert_eq!(progfx(609), ProgFx::Beam("v_lightnx_dur"));
        assert_eq!(progfx(600), ProgFx::None, "LoadBeam has no model below 608");
        assert_eq!(progfx(1201), ProgFx::SpellVisual("v_fizzle_imp", "handconjure"));
        assert_eq!(progfx(1202), ProgFx::SpellVisual("v_fresist_imp", "impact"));
        assert_eq!(progfx(1401), ProgFx::Shell("fx_tex_01"));
        assert_eq!(progfx(1413), ProgFx::Shell("fx_tex_14"));
        assert_eq!(progfx(1426), ProgFx::Shell("fx_tex_stealth"));
        assert_eq!(progfx(1400), ProgFx::None);
        assert_eq!(progfx(1703), ProgFx::Attachment("v_MthMst", "maskhook"));
        assert_eq!(progfx(2000), ProgFx::None, "stops at 1900");
        assert_eq!(progfx_impact_ms(Some(1201), Some(1.3)), 1299);
        assert_eq!(progfx_impact_ms(Some(1202), Some(1.3)), 1000);
        assert_eq!(progfx_impact_ms(None, Some(1.3)), 0);
    }

    /// fistp under RC = chop:
    /// 0.7f32 is 0.69999998..., so 699 ms, where rounding to nearest gave 700.
    #[test]
    fn milliseconds_are_truncated() {
        assert_eq!(round_ms(0.7), 699);
        assert_eq!(round_ms(1.633), 1633, "1.633f32 is a hair above");
        assert_eq!(round_ms(0.0005), 0);
        assert_eq!(round_ms(0.0015), 1);
        assert_eq!(round_ms(0.0025), 2);
        assert_eq!(round_ms(1.0 / 3.0), 333);
        assert_eq!(round_ms(1.9999), 1999);
        assert_eq!(round_ms(-0.5), (-500i64) as u32, "the low 32 bits of the qword");
        // fistp's integer indefinite past the 64-bit range and for a NaN: low dword 0, not a saturated i64.
        assert_eq!(round_ms(1e16), 0);
        assert_eq!(round_ms(f32::NAN), 0);
        // 4e12 as a float is 3,999,999,983,616 s: the product 3,999,999,983,616,000, its low dword 2,451,570,688.
        assert_eq!(round_ms(4e12), 2_451_570_688);
    }

    #[test]
    fn nodes() {
        assert_eq!(slot_node(ObjectKind::Creature, "x", ROOT), "root");
        assert_eq!(slot_node(ObjectKind::Creature, "x", IMPACT), "impact");
        assert_eq!(slot_node(ObjectKind::Creature, "x", HEAD), "talkdummy");
        assert_eq!(slot_node(ObjectKind::Placeable, "plc", IMPACT), "plc_impact");
        assert_eq!(slot_node(ObjectKind::Door, "dor", HEAD), "dorhhit");
        let c = ObjectKind::Creature;
        let (p, d) = (ObjectKind::Placeable, ObjectKind::Door);
        let src: Vec<String> = (0..6).map(|f| beam_source_node(c, "x", f)).collect();
        assert_eq!(src, ["handconjure", "impact", "headconjure", "lhand", "rhand", "root"]);
        let src: Vec<String> = (0..6).map(|f| beam_source_node(p, "plc", f)).collect();
        assert_eq!(src, ["plc_hand", "plc_impact", "plc_head", "plc_ground", "plc_ground", "plc_ground"]);
        let src: Vec<String> = (0..6).map(|f| beam_source_node(d, "dor", f)).collect();
        assert_eq!(src, ["dorimpc", "dorimpc", "dorimpc", "dorgrnd", "dorgrnd", "dorgrnd"]);
        let dst: Vec<String> = (0..3).map(|f| beam_target_node(c, "x", f)).collect();
        assert_eq!(dst, ["impact", "impact", "root"]);
        let dst: Vec<String> = (0..3).map(|f| beam_target_node(p, "plc", f)).collect();
        assert_eq!(dst, ["plc_impact", "plc_impact", "plc_ground"]);
        let dst: Vec<String> = (0..3).map(|f| beam_target_node(d, "dor", f)).collect();
        assert_eq!(dst, ["dorimpc", "dorimpc", "dorgrnd"]);
    }

    /// A scene of creatures (install-gated): their instances by model.
    fn creature_scene(models: &[&str]) -> Option<(Scene, Vec<usize>)> {
        let game = install()?;
        let mut res = Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK).ok()?;
        let objects = models
            .iter()
            .enumerate()
            .map(|(k, m)| Placed {
                kind: ObjectKind::Creature,
                object: None,
                model: m.to_string(),
                position: [k as f32 * 4.0, 0.0, 0.0],
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: m.to_string(),
                weapons: Vec::new(),
                client: None,
            })
            .collect();
        let area = crate::area::Area {
            sim: None,
            module: String::new(),
            name: "vfx test".into(),
            layout: Default::default(),
            visibility: None,
            lighting: Default::default(),
            rooms: Vec::new(),
            objects,
            entry: None,
            warnings: Vec::new(),
            head_tracks: Default::default(),
            creature_audio: Default::default(),
        };
        let scene = Scene::build(&mut res, &area, 0.0);
        let found = models.iter().map(|m| scene.instances.iter().position(|i| i.placed.model == *m)).collect::<Option<Vec<_>>>()?;
        Some((scene, found))
    }

    fn beam_request(on: usize, other: Option<usize>) -> Request {
        // 2038 VFX_BEAM_LIGHTNING_DARK_L: ProgFX_Duration 609 (v_lightnx_dur).
        Request { visual: 2038, once: false, on: On::Instance(on), other, source_flag: 0, target_flag: 0, size: None }
    }

    fn root_of(scene: &Scene, i: usize) -> usize {
        scene.instances[i].model.nodes.iter().position(|n| n.parent.is_none()).unwrap()
    }

    /// LoadVisualEffect : a beam end the model lacks is "root". c_rancor has
    /// no handconjure, c_kath no impact; c_drdprot has both.
    #[test]
    fn beam_ends_fall_back_to_root() {
        let Some((mut scene, ids)) = creature_scene(&["c_rancor", "c_kath", "c_drdprot"]) else { return };
        let (rancor, kath, prot) = (ids[0], ids[1], ids[2]);
        // From c_rancor (no handconjure: its root) to c_drdprot's impact.
        scene.add_visual_effect(&beam_request(prot, Some(rancor))).unwrap();
        let (beam, _) = scene.vfx.live.last().unwrap().prog.unwrap();
        assert_eq!(scene.instances[beam].attach, Some((rancor, root_of(&scene, rancor))));
        assert!(!scene.instances[beam].hidden);
        let impact = scene.instances[prot].model.find("impact").unwrap();
        assert!(!scene.instances[beam].pins.is_empty());
        assert!(scene.instances[beam].pins.iter().all(|&(_, i, n)| (i, n) == (prot, impact)));
        // From c_drdprot's handconjure to c_kath (no impact: its root).
        scene.add_visual_effect(&beam_request(kath, Some(prot))).unwrap();
        let (beam, _) = scene.vfx.live.last().unwrap().prog.unwrap();
        let hand = scene.instances[prot].model.find("handconjure").unwrap();
        assert_eq!(scene.instances[beam].attach, Some((prot, hand)));
        let root = root_of(&scene, kath);
        assert!(!scene.instances[beam].pins.is_empty());
        assert!(scene.instances[beam].pins.iter().all(|&(_, i, n)| (i, n) == (kath, root)));
    }

    /// : the beam is attached only when both objects are there; with no other object
    /// it is not hung on the target, and showing it doesn't put it in the scene.
    #[test]
    fn beam_without_its_other_object_is_not_drawn() {
        let Some((mut scene, ids)) = creature_scene(&["c_drdprot"]) else { return };
        scene.add_visual_effect(&beam_request(ids[0], None)).unwrap();
        let (beam, _) = scene.vfx.live.last().unwrap().prog.unwrap();
        assert_eq!(scene.instances[beam].attach, None);
        assert!(scene.instances[beam].pins.is_empty());
        assert!(scene.instances[beam].hidden);
    }

    /// Removing or hiding a beam's target must immediately unload and detach the beam from the
    /// caster's hand so lightning VFX can never remain stuck after an enemy dies or fades out.
    #[test]
    fn removing_or_hiding_beam_target_clears_caster_lightning() {
        let Some((mut scene, ids)) = creature_scene(&["c_drdprot", "c_kath"]) else { return };
        let (caster, target) = (ids[0], ids[1]);
        scene.add_visual_effect(&beam_request(target, Some(caster))).unwrap();
        let (beam, _) = scene.vfx.live.last().unwrap().prog.unwrap();
        assert!(!scene.instances[beam].hidden);
        scene.remove_object(target, None);
        assert!(scene.vfx.live.is_empty(), "removing target must unload beam attached to caster");
        assert!(scene.instances[beam].hidden && scene.instances[beam].attach.is_none());

        // Also test hiding target without remove_object (e.g. fade-out / cutscene hide):
        let Some((mut scene2, ids2)) = creature_scene(&["c_drdprot", "c_kath"]) else { return };
        let (caster2, target2) = (ids2[0], ids2[1]);
        scene2.add_visual_effect(&beam_request(target2, Some(caster2))).unwrap();
        let (beam2, _) = scene2.vfx.live.last().unwrap().prog.unwrap();
        scene2.instances[target2].hidden = true;
        scene2.vfx_frame(0.016);
        assert!(scene2.vfx.live.is_empty(), "hiding target must unload orphaned beam on next vfx_frame");
        assert!(scene2.instances[beam2].hidden);
    }

    /// A one-shot impact model (VFX_IMP_HEAL): "impact" once, done at its end, gone 3 s later.
    #[test]
    fn one_shot_model_lingers_three_seconds() {
        let loaded = Loaded { models: ["v_heal_imp".into(), String::new(), String::new()], progfx: [None; 3] };
        let mut e = Effect::new(1019, &loaded, [true, false, false], true);
        let mut h = Rec::default();
        h.anims[ROOT] = vec![("impact", 1.5)];
        let row = Row { sound_impact: "v_imp_heal".into(), ..Row::default() };
        e.start(&mut h, &row);
        e.show(&mut h);
        assert_eq!(h.calls, ["play 0 impact 1", "sound v_imp_heal", "attach"]);
        assert_eq!((e.state[ROOT], e.timer[ROOT]), (1, 1500));
        assert!(!e.stopped);
        // 1500 ms of impact, then 3000 of lingering: done at the frame where 4500 ms have passed.
        assert_eq!(run(&mut e, &mut h, 100, 100), Some(44));
        assert!(e.done && e.stopped);
    }

    /// A one-shot model without "impact" stays 1 s; kept, it plays "duration" at once.
    #[test]
    fn no_impact_animation() {
        let loaded = Loaded { models: [String::new(), "m".into(), String::new()], progfx: [None; 3] };
        let mut once = Effect::new(4003, &loaded, [false, true, false], true);
        let mut h = Rec::default();
        once.start(&mut h, &Row::default());
        assert_eq!((once.state[IMPACT], once.timer[IMPACT]), (1, 1000));
        assert_eq!(run(&mut once, &mut h, 50, 200), Some(79));
        let mut kept = Effect::new(2002, &loaded, [false, true, false], false);
        let mut h = Rec::default();
        h.anims[IMPACT] = vec![("duration", 1.3), ("cessation", 1.667)];
        kept.start(&mut h, &Row::default());
        assert_eq!(h.calls, ["play 1 duration 0"]);
        assert_eq!((kept.state[IMPACT], kept.timer[IMPACT]), (2, 0));
        assert_eq!(run(&mut kept, &mut h, 100, 50), None, "kept until stopped");
        // The stop: "cessation" once, its length plus 3 s on the root's linger.
        kept.stop(&mut h, &Row::default(), true);
        assert_eq!((kept.state[IMPACT], kept.timer[IMPACT]), (3, 1667));
        assert_eq!(kept.linger[ROOT], 4667);
        assert!(!kept.done);
        // 1667 ms of cessation (17 frames of 100), then this slot's 3000 ms.
        assert_eq!(run(&mut kept, &mut h, 100, 100), Some(46));
    }

    /// A kept model with "impact": the impact, then "duration" loops.
    #[test]
    fn impact_then_duration() {
        let loaded = Loaded { models: ["m".into(), String::new(), String::new()], progfx: [None; 3] };
        let mut e = Effect::new(2032, &loaded, [true, false, false], false);
        let mut h = Rec::default();
        h.anims[ROOT] = vec![("impact", 0.5), ("duration", 2.0)];
        e.start(&mut h, &Row::default());
        e.frame(&mut h, 499);
        assert_eq!(e.state[ROOT], 1);
        e.frame(&mut h, 1);
        assert_eq!(e.state[ROOT], 2);
        assert_eq!(h.calls.last().map(String::as_str), Some("play 0 duration 0"));
        // Stopped without a cessation: done at once, the root gone at the next frame.
        e.stop(&mut h, &Row::default(), true);
        assert!(e.done && e.gone[ROOT]);
        e.frame(&mut h, 16);
        assert!(e.is_done());
    }

    /// A one-shot programmatic effect (VFX_COM_JEDI_FORCE_FIZZLE, 1201): loaded and applied once
    /// shown, removed and freed when its impact length is over.
    #[test]
    fn spell_visual_progfx() {
        let loaded = Loaded { models: Default::default(), progfx: [Some(1201), None, None] };
        let mut e = Effect::new(4036, &loaded, [false; 3], true);
        assert_eq!(e.prog_ms, 1000, "LoadVisualEffect's timer, before the model");
        let mut h = Rec { prog_len: Some(1.2), ..Rec::default() };
        e.start(&mut h, &Row::default());
        // Not shown yet: does nothing until ShowVisualEffect.
        assert_eq!(h.calls, ["free", "load 1201"]);
        assert_eq!((e.phase, e.prog_ms, e.class), (1, 1200, 0xc));
        e.show(&mut h);
        assert_eq!(h.calls[2..], ["attach", "apply 1201"]);
        assert_eq!(run(&mut e, &mut h, 100, 100), Some(12));
        assert_eq!(h.calls[4..], ["remove 1201", "free"]);
    }

    /// A kept beam (progfx_duration): applied at the start, removed at the stop.
    #[test]
    fn beam_duration_progfx() {
        let loaded = Loaded { models: Default::default(), progfx: [None, Some(609), None] };
        let mut e = Effect::new(2038, &loaded, [false; 3], false);
        assert_eq!(e.prog_ms, 0);
        let mut h = Rec::default();
        e.start(&mut h, &Row { sound_impact: "v_pro_lightning".into(), ..Row::default() });
        e.show(&mut h);
        assert_eq!(h.calls, ["free", "load 609", "sound v_pro_lightning", "attach", "apply 609"]);
        assert_eq!(e.phase, 2);
        assert_eq!(run(&mut e, &mut h, 100, 30), None);
        e.stop(&mut h, &Row::default(), true);
        assert_eq!(h.calls[5..], ["remove 609", "free"]);
        assert_eq!(e.phase, 0);
        assert!(e.is_done());
    }

    /// An effect with nothing to show (VFX_IMP_OVERKILL: a shake only) is stopped at its start.
    #[test]
    fn nothing_is_done_at_once() {
        let mut e = Effect::new(6003, &Loaded::default(), [false; 3], true);
        let mut h = Rec::default();
        e.start(&mut h, &Row { shake_type: 1, ..Row::default() });
        assert!(e.is_done());
        assert_eq!(h.calls, ["shake 1 0 0"]);
    }

    /// A kept effect stopped during its impact programmatic effect finishes cleanly (fixing the
    /// vanilla game's phase-1 leak that left electrical/shock VFX permanently attached to the PC).
    #[test]
    fn stopped_in_the_impact_phase_finishes_cleanly() {
        let loaded = Loaded { models: Default::default(), progfx: [Some(1405), Some(1405), None] };
        let mut e = Effect::new(1015, &loaded, [false; 3], false);
        let mut h = Rec::default();
        e.start(&mut h, &Row::default());
        e.show(&mut h);
        e.stop(&mut h, &Row::default(), true);
        assert_eq!(e.phase, 0);
        assert!(e.is_done());
    }

    #[test]
    fn force_shield_is_a_shell_for_a_second() {
        let loaded = Loaded { models: Default::default(), progfx: [Some(1405), None, None] };
        let mut e = Effect::new(1015, &loaded, [false; 3], true);
        let mut h = Rec::default();
        e.start(&mut h, &Row { sound_impact: "v_pro_frcshield".into(), ..Row::default() });
        assert_eq!((e.phase, e.prog_ms, e.class, e.priority), (1, 1000, 0xf, 0), "the priority comes with the apply");
        e.show(&mut h);
        assert_eq!(e.priority, SHELL_PRIORITY);
        // AddVisualEffect's DetachVisualEffect, then applies the shell again.
        e.detach(&mut h);
        e.reattach(&mut h);
        assert_eq!(h.calls, ["free", "load 1405", "sound v_pro_frcshield", "attach", "apply 1405", "detach", "attach", "reattach 1405"]);
        assert_eq!(run(&mut e, &mut h, 100, 20), Some(10));
        assert_eq!(h.calls[8..], ["remove 1405", "free"]);
    }

    /// Gob::virtual method's blend: the key in any case, the value by strcmp, the last that matches.
    #[test]
    fn shell_blending_reads_the_txi_as_the_game() {
        use tsl_formats::txi::{Blending, Txi};
        assert_eq!(shell_blending(&Txi::parse("proceduretype cycle\r\nnumx 1\r\nblending additive\r\n")), Blending::Additive);
        assert_eq!(shell_blending(&Txi::parse("BLENDING punchthrough\n")), Blending::PunchThrough);
        assert_eq!(shell_blending(&Txi::parse("blending Additive\n")), Blending::Normal, "strcmp: case matters in the value");
        assert_eq!(shell_blending(&Txi::parse("blending additive\nblending normal\n")), Blending::Additive, "an unknown value keeps the last");
        assert_eq!(shell_blending(&Txi::parse("numx 2\n")), Blending::Normal);
    }

    fn row_request(scene: &mut Scene, visual: u16, on: On) -> Request {
        let table = scene.vfx.table().unwrap();
        let row = Row::read(&table, visual);
        Request { visual, once: row.type_fd.eq_ignore_ascii_case("F"), on, other: None, source_flag: 0, target_flag: 0, size: None }
    }

    fn shell_name(scene: &Scene, i: usize) -> Option<(String, f32, tsl_formats::txi::Blending)> {
        scene.vfx.shell_of(i).map(|(t, b, bl)| (t.name.to_ascii_lowercase(), b, bl))
    }

    fn effects_scene(models: &[&str]) -> Option<(Scene, Vec<usize>)> {
        let (mut scene, ids) = creature_scene(models)?;
        scene.set_vfx_source(install()?, None, crate::resources::DEFAULT_TEXTURE_PACK.to_string());
        Some((scene, ids))
    }

    /// The shells on a creature as the engine runs them: 1015's fx_tex_05 for a second; a kept
    /// energy shield (2040, ProgFX_Duration 1413: fx_tex_14) under it comes back when it ends
    /// the carbonite (2054, 1422: fx_tex_23 has no TXI) never draws.
    #[test]
    fn shells_on_a_creature() {
        use tsl_formats::txi::Blending::Additive;
        let Some((mut scene, ids)) = effects_scene(&["N_JediCounF"]) else { return };
        let c = ids[0];
        let shield = row_request(&mut scene, 2040, On::Instance(c));
        assert!(!shield.once);
        scene.add_visual_effect(&shield).unwrap();
        assert_eq!(shell_name(&scene, c), Some(("fx_tex_14".into(), SHELL_BUMP, Additive)));
        let force = row_request(&mut scene, 1015, On::Instance(c));
        assert!(force.once);
        scene.add_visual_effect(&force).unwrap();
        assert_eq!(shell_name(&scene, c), Some(("fx_tex_05".into(), SHELL_BUMP, Additive)), "the last of equal priorities");
        let attached: Vec<(u16, bool, u8)> = scene.vfx.live.iter().map(|l| (l.effect.visual, l.effect.attached, l.effect.priority)).collect();
        assert_eq!(attached, [(2040, false, 20), (1015, true, 20)]);
        // 500 ms: still on. The next 500 end 1015's impact phase.
        scene.vfx_frame(0.5);
        assert_eq!(shell_name(&scene, c).map(|s| s.0), Some("fx_tex_05".into()));
        scene.vfx_frame(0.5);
        // 1015's impact model (v_faura_imp) lingers on, stopped; its shell is gone.
        assert_eq!(scene.vfx.running(), [(2040, Some(c), false), (1015, Some(c), true)]);
        assert_eq!(shell_name(&scene, c), Some(("fx_tex_14".into(), SHELL_BUMP, Additive)), "the shield's shell back");
        // The shield's removal takes the shell off.
        assert!(scene.delete_visual_effect(On::Instance(c), 2040));
        assert_eq!(shell_name(&scene, c), None);
        // fx_tex_23 has no TXI: virtual method sets and returns.
        let carbonite = row_request(&mut scene, 2054, On::Instance(c));
        scene.add_visual_effect(&carbonite).unwrap();
        assert!(scene.vfx.shells[&c].on);
        assert_eq!(shell_name(&scene, c), None);
    }

    #[test]
    fn deleting_a_detached_shell_keeps_the_attached_ones() {
        use tsl_formats::txi::Blending::Additive;
        let Some((mut scene, ids)) = effects_scene(&["N_JediCounF"]) else { return };
        let c = ids[0];
        let shield = row_request(&mut scene, 2040, On::Instance(c));
        scene.add_visual_effect(&shield).unwrap();
        let force = row_request(&mut scene, 1015, On::Instance(c));
        scene.add_visual_effect(&force).unwrap();
        let attached: Vec<(u16, bool)> = scene.vfx.live.iter().map(|l| (l.effect.visual, l.effect.attached)).collect();
        assert_eq!(attached, [(2040, false), (1015, true)]);
        assert!(scene.delete_visual_effect(On::Instance(c), 2040));
        let attached: Vec<(u16, bool, bool)> = scene.vfx.live.iter().map(|l| (l.effect.visual, l.effect.attached, l.effect.stopped)).collect();
        assert_eq!(attached, [(2040, false, true), (1015, true, false)]);
        assert_eq!(shell_name(&scene, c), Some(("fx_tex_05".into(), SHELL_BUMP, Additive)), "1015's shell re-applied");
    }

    /// The shell's vertices: the skinned ones moved by the bump along the summed bone normals.
    #[test]
    fn shell_vertices_are_bumped_out() {
        let Some((scene, ids)) = effects_scene(&["N_JediCounF"]) else { return };
        let item = scene.items.iter().find(|it| it.instance == ids[0] && it.skin.is_some()).expect("a skin part");
        let (skinned, normals) = scene.skinned(item).unwrap();
        let shell = scene.shell_positions(item, 0.02).unwrap();
        assert_eq!(shell.len(), skinned.len());
        for v in 0..shell.len() {
            let moved = Vec3::from(shell[v]) - Vec3::from(skinned[v]);
            let n = Vec3::from(normals[v]);
            if n.length() > 0.5 {
                assert!((moved.length() - 0.02).abs() < 2e-3 && moved.normalize().dot(n) > 0.99, "vertex {v}: {moved:?} along {n:?}");
            }
        }
    }


    /// The sounds (StartVisualEffect, StopVisualEffect): 2040's SoundImpact once at the object
    /// raised 1.5, its SoundDuration looping until the stop.
    #[test]
    fn effect_sounds() {
        let Some((mut scene, ids)) = effects_scene(&["N_JediCounF"]) else { return };
        let c = ids[0];
        let shield = row_request(&mut scene, 2040, On::Instance(c));
        scene.add_visual_effect(&shield).unwrap();
        let [x, y, z] = scene.vfx_object_position(On::Instance(c));
        assert_eq!(
            scene.vfx.sounds_since(0),
            [SoundEvent::Once { name: "gen_shieldbluon".into(), at: [x, y, z + 1.5] }, SoundEvent::Loop { id: 0, name: "v_dur_shldblue".into() }]
        );
        assert_eq!(scene.vfx_sound_loops(), [(0, [x, y, z])]);
        scene.delete_visual_effect(On::Instance(c), 2040);
        // SoundCessation is "soundcessastion" in the install: no shield-off sound.
        assert_eq!(scene.vfx.sounds_since(2), [SoundEvent::Stop { id: 0 }]);
        assert!(scene.vfx_sound_loops().is_empty());
    }

    /// ShakeType 2 (6002 VFX_IMP_SCREEN_SHAKE: no delay, 1 s) starts the module's shake; type 1
    /// (6003 VFX_IMP_OVERKILL, the death's) only sets the fields nothing reads.
    #[test]
    fn shakes_reach_the_module() {
        let Some((mut scene, ids)) = effects_scene(&["N_JediCounF"]) else { return };
        let c = ids[0];
        let shake = row_request(&mut scene, 6002, On::Instance(c));
        scene.add_visual_effect(&shake).unwrap();
        assert_eq!((scene.vfx.shake.left, scene.vfx.shake.total, scene.vfx.shake.delay, scene.vfx.shake.e0), (1000, 1000, 0, 0x46));
        let overkill = row_request(&mut scene, 6003, On::Instance(c));
        scene.add_visual_effect(&overkill).unwrap();
        assert_eq!(scene.vfx.shake.type1, [0x32, 0, 1]);
        assert_eq!(scene.vfx.shake.left, 1000, "type 1 leaves the shake alone");
    }

    /// A beam at a point (the dummy creature's): hung on the source's node, its reference nodes
    /// at the point.
    #[test]
    fn beam_to_a_point() {
        let Some((mut scene, ids)) = creature_scene(&["c_drdprot"]) else { return };
        let p = Vec3::new(3.0, 4.0, 0.5);
        let mut request = beam_request(ids[0], Some(ids[0]));
        request.on = On::Point(p);
        scene.add_visual_effect(&request).unwrap();
        let (beam, _) = scene.vfx.live.last().unwrap().prog.unwrap();
        let hand = scene.instances[ids[0]].model.find("handconjure").unwrap();
        assert_eq!(scene.instances[beam].attach, Some((ids[0], hand)));
        assert!(!scene.instances[beam].hidden);
        assert!(!scene.instances[beam].pin_points.is_empty());
        assert!(scene.instances[beam].pin_points.iter().all(|&(_, at)| at == p));
    }

    #[test]
    fn specs() {
        let v = |visual, on: Option<&str>, from: Option<&str>, point, once| Spec::Visual { visual, on: on.map(str::to_string), from: from.map(str::to_string), point, once };
        assert_eq!(Spec::parse("1019"), Ok(v(1019, None, None, None, None)));
        assert_eq!(Spec::parse("1019@p_kreia"), Ok(v(1019, Some("p_kreia"), None, None, None)));
        assert_eq!(Spec::parse("1019:p_kreia"), Ok(v(1019, Some("p_kreia"), None, None, None)), "--drive's vfx=ROW:TAG");
        assert_eq!(Spec::parse("2038@t<c:kept"), Ok(v(2038, Some("t"), Some("c"), None, Some(false))));
        assert_eq!(Spec::parse("3003@1;2;3"), Ok(v(3003, None, None, Some(Vec3::new(1.0, 2.0, 3.0)), None)));
        assert_eq!(Spec::parse("cast:28@x"), Ok(Spec::Cast { spell: 28, on: Some("x".into()) }));
        assert!(Spec::parse("heal").is_err());
    }

    #[test]
    fn atoi_reads_leading_digits() {
        assert_eq!(atoi("1405"), 1405);
        assert_eq!(atoi("-1"), -1);
        assert_eq!(atoi("12abc"), 12);
        assert_eq!(atoi("x"), 0);
    }
}

#[cfg(test)]
mod probe {
    #[test]
    #[ignore]
    fn print_emitters() {
        let game = crate::steam_install().unwrap();
        let mut res = crate::resources::Resources::new(&game, None, crate::resources::DEFAULT_TEXTURE_PACK).unwrap();
        let name = std::env::var("VFX_MODEL").unwrap_or("v_fpush_imp".into());
        let m = res.model(&name).unwrap();
        for n in &m.nodes {
            if let tsl_formats::mdl::Part::Emitter(e) = &n.part {
                println!("{} {:?}", n.name, crate::particles::EmitterDef::new(e));
                let v = crate::particles::Values::from_node(n);
                for k in [80, 84, 88, 120, 144, 148, 160, 168, 172, 176, 216, 232, 392, 284, 380] { println!("  {k} {:?}", v.get(k)); }
            }
        }
        for a in &m.animations { for an in &a.nodes { for c in &an.controllers { println!("anim {} {} kind {} times {:?} values {:?}", a.name, an.name, c.kind, c.times, &c.values[..c.values.len().min(12)]); } } }
        if let Some(t) = res.texture("fx_Ring") { println!("tex fx_Ring alpha_mean {} {}x{}", t.alpha_mean, t.texture.width, t.texture.height); }
    }
}
