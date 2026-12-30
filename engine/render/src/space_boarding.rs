//! Project Redemption -- Playable Custom Pirate Cargo Freighter Boarding Module (`space_boarding.rs`)
//!
//! 100% clean-room original 3951 BBY boarding module (`LEGAL.md` / `PR-SCL v1.0`) triggered when
//! the *Ebon Hawk* clamps its **Flexible Boarding Umbilical** directly onto a disabled pirate or
//! syndicate cargo freighter's cockpit hatch (`TelosExchangeAmbush` *Iron Ledger*, plus optional
//! `NarShaddaaConvoy` *Ledger-1* and `NalHuttaYachtHeist` *Gilded Tithe* variants).
//!
//! ## Upgraded KOTOR II Ship-Module Flow (`BoardingPhase`)
//! 1. `UmbilicalBreachIntro` -- Flexible ribbed umbilical clamps onto the pirate cockpit airlock.
//! 2. `PartySelect` -- Faithful vanilla KOTOR II `partyselect_p.gui` layout (left portrait grid,
//!    center live rotating sculpted 3D companion preview + tactical perk panel, right Available
//!    Slots & ADD/REMOVE/CLEAR/ACCEPT buttons). Automatically bypassed when full RPG mode passes
//!    companions chosen in vanilla `gui_party::PartySelection`!
//! 3. `CockpitWalk` -- True 3rd-person over-the-shoulder KOTOR II walkable ship module: sculpted
//!    Exile + 2 chosen companions walking in formation from the umbilical threshold across the
//!    4-seat soot-stained cockpit, slicing the scorched Flight Recorder, sliding open the aft
//!    blast door, and walking into the rusted Cargo Bay to trigger the alien leader confrontation!
//! 4. `CargoBayConfrontation` -- Full KOTOR II cinematic 2.33:1 letterbox shot-reverse-shot
//!    conversation with sculpted 3D alien leader (Trandoshan Capt. Skarrk Vess on *Iron Ledger*,
//!    Aqualish Capt. Vorko Drell on *Ledger-1*, Trandoshan Capt. Sssk-Mor on *Gilded Tithe*) +
//!    companion close-up interjections.
//! 5. `ForceSightLineup` -- Vivid Force Sight vision mode highlighting all 6 sculpted crew members
//!    in an unobstructed left-to-right arc (Crimson Guilty vs Smoke-Grey Accomplice vs Pale-Blue
//!    Innocents) so the Exile can execute ONLY the culpable, detain accomplices, and free innocents.
//! 6. `BoardingSkirmish` -- Crisp tactical confrontation for lethal slaughter or forced disarmament.
//! 7. `ResolutionSummary` -- Full verdict, alignment, credit, XP, item, and Galactic Economy report.

use std::collections::{HashMap, HashSet};
use std::f32::consts::{FRAC_PI_2, PI};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use glam::{Mat4, Quat, Vec3};
use tsl_sim::phase_d::StarfighterMission;
use winit::keyboard::KeyCode;

use crate::gamepad::{PadFrame, button as pad_btn};
use crate::phase_d_arcade::{
    BakedModelBatch, BakedTexturedModel, BlendKind, Hud2D, MatKey, MeshBuilder, RawTex, RawTexMip,
    TexTriVert, TexVert3D, Uniforms3D, Vert2D, Vert3D, kotor_to_bike_local,
};
use crate::space_voice::{Hk47Cue, play_hk47, stop_hk47, subtitle_for};

// =================================================================================================
// 1. Clean-Room Minimal RFC 8259 JSON Reader (Shared by `space_boarding.rs` & `space_quests.rs`)
// =================================================================================================

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub(crate) enum JsonVal {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(HashMap<String, JsonVal>),
}

impl JsonVal {
    pub(crate) fn get(&self, key: &str) -> Option<&JsonVal> {
        match self {
            Self::Obj(m) => m.get(key),
            _ => None,
        }
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub(crate) fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Num(n) if n.is_finite() => Some(*n as f32),
            _ => None,
        }
    }

    pub(crate) fn as_u32(&self) -> Option<u32> {
        match self {
            Self::Num(n) if n.is_finite() && *n >= 0.0 => Some(*n as u32),
            _ => None,
        }
    }

    pub(crate) fn as_arr(&self) -> Option<&[JsonVal]> {
        match self {
            Self::Arr(a) => Some(a.as_slice()),
            _ => None,
        }
    }

    pub(crate) fn as_vec3(&self) -> Option<[f32; 3]> {
        let arr = self.as_arr()?;
        if arr.len() < 3 {
            return None;
        }
        Some([arr[0].as_f32()?, arr[1].as_f32()?, arr[2].as_f32()?])
    }
}

pub(crate) struct JsonScan<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonScan<'a> {
    pub(crate) fn parse(src: &'a str) -> Option<JsonVal> {
        let mut s = Self {
            bytes: src.as_bytes(),
            pos: 0,
        };
        s.parse_value()
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Option<JsonVal> {
        self.skip_ws();
        match self.peek()? {
            b'{' => self.parse_obj(),
            b'[' => self.parse_arr(),
            b'"' => self.parse_str().map(JsonVal::Str),
            b't' => self.eat(b"true", JsonVal::Bool(true)),
            b'f' => self.eat(b"false", JsonVal::Bool(false)),
            b'n' => self.eat(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_num(),
            _ => None,
        }
    }

    fn eat(&mut self, lit: &[u8], val: JsonVal) -> Option<JsonVal> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Some(val)
        } else {
            None
        }
    }

    fn parse_obj(&mut self) -> Option<JsonVal> {
        self.pos += 1;
        self.skip_ws();
        let mut map = HashMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(JsonVal::Obj(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return None;
            }
            let k = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let v = self.parse_value()?;
            map.insert(k, v);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Some(JsonVal::Obj(map));
                }
                _ => return None,
            }
        }
    }

    fn parse_arr(&mut self) -> Option<JsonVal> {
        self.pos += 1;
        self.skip_ws();
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(JsonVal::Arr(out));
        }
        loop {
            out.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Some(JsonVal::Arr(out));
                }
                _ => return None,
            }
        }
    }

    fn parse_str(&mut self) -> Option<String> {
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Some(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        _ => out.push(esc as char),
                    }
                }
                _ => out.push(b as char),
            }
        }
        None
    }

    fn parse_num(&mut self) -> Option<JsonVal> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        let n = s.parse::<f64>().ok()?;
        Some(JsonVal::Num(n))
    }
}

// =================================================================================================
// 2. Sculpted 3D Character GLB Library (`assets/space_characters/`, shared with `space_quests.rs`)
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CharacterModelKey {
    TrandoshanCaptain,
    AqualishPirate,
    TwilekChemist,
    DurosPilot,
    IthorianDeckhand,
    HumanCrew,
    Exile,
    Hk47,
    TsfOfficer,
    Mandalorian,
    GotoDroid,
    CompanionScoundrel,
}

impl CharacterModelKey {
    pub const ALL: [CharacterModelKey; 12] = [
        Self::TrandoshanCaptain,
        Self::AqualishPirate,
        Self::TwilekChemist,
        Self::DurosPilot,
        Self::IthorianDeckhand,
        Self::HumanCrew,
        Self::Exile,
        Self::Hk47,
        Self::TsfOfficer,
        Self::Mandalorian,
        Self::GotoDroid,
        Self::CompanionScoundrel,
    ];

    pub fn stem(self) -> &'static str {
        match self {
            Self::TrandoshanCaptain => "char_trandoshan_captain",
            Self::AqualishPirate => "char_aqualish_pirate",
            Self::TwilekChemist => "char_twilek_chemist",
            Self::DurosPilot => "char_duros_pilot",
            Self::IthorianDeckhand => "char_ithorian_deckhand",
            Self::HumanCrew => "char_human_crew",
            Self::Exile => "char_exile",
            Self::Hk47 => "char_hk47",
            Self::TsfOfficer => "char_tsf_officer",
            Self::Mandalorian => "char_mandalorian",
            Self::GotoDroid => "char_goto_droid",
            Self::CompanionScoundrel => "char_companion_scoundrel",
        }
    }

    pub fn default_filename(self) -> &'static str {
        match self {
            Self::TrandoshanCaptain => "char_trandoshan_captain.glb",
            Self::AqualishPirate => "char_aqualish_pirate.glb",
            Self::TwilekChemist => "char_twilek_chemist.glb",
            Self::DurosPilot => "char_duros_pilot.glb",
            Self::IthorianDeckhand => "char_ithorian_deckhand.glb",
            Self::HumanCrew => "char_human_crew.glb",
            Self::Exile => "char_exile.glb",
            Self::Hk47 => "char_hk47.glb",
            Self::TsfOfficer => "char_tsf_officer.glb",
            Self::Mandalorian => "char_mandalorian.glb",
            Self::GotoDroid => "char_goto_droid.glb",
            Self::CompanionScoundrel => "char_companion_scoundrel.glb",
        }
    }

    pub fn default_eye_height(self) -> f32 {
        match self {
            Self::TrandoshanCaptain => 1.78,
            Self::IthorianDeckhand => 1.74,
            Self::Mandalorian => 1.68,
            Self::Hk47 => 1.66,
            Self::AqualishPirate => 1.64,
            Self::DurosPilot => 1.62,
            Self::TsfOfficer | Self::CompanionScoundrel => 1.62,
            Self::Exile => 1.60,
            Self::HumanCrew => 1.56,
            Self::TwilekChemist => 1.54,
            Self::GotoDroid => 1.42,
        }
    }

    pub fn for_species(species: SpeciesKind, is_leader: bool) -> Self {
        match species {
            SpeciesKind::Trandoshan => Self::TrandoshanCaptain,
            SpeciesKind::Aqualish => Self::AqualishPirate,
            SpeciesKind::Twilek => Self::TwilekChemist,
            SpeciesKind::Duros => Self::DurosPilot,
            SpeciesKind::Ithorian => Self::IthorianDeckhand,
            SpeciesKind::Human => Self::HumanCrew,
            SpeciesKind::Weequay | SpeciesKind::Nikto => {
                if is_leader {
                    Self::TrandoshanCaptain
                } else {
                    Self::AqualishPirate
                }
            }
            SpeciesKind::Rodian | SpeciesKind::Kubaz => Self::DurosPilot,
            SpeciesKind::Devaronian => Self::TwilekChemist,
        }
    }

    pub fn for_companion(cid: CompanionId) -> (Self, [f32; 3]) {
        match cid {
            CompanionId::Atton => (Self::CompanionScoundrel, [1.0, 1.0, 1.0]),
            CompanionId::Kreia => (Self::Exile, [0.58, 0.56, 0.66]),
            CompanionId::BaoDur => (Self::CompanionScoundrel, [0.88, 0.78, 0.68]),
            CompanionId::T3M4 => (Self::GotoDroid, [0.76, 0.86, 1.05]),
            CompanionId::Hk47 => (Self::Hk47, [1.0, 1.0, 1.0]),
            CompanionId::Visas => (Self::Exile, [0.92, 0.48, 0.58]),
            CompanionId::Handmaiden => (Self::Exile, [1.14, 1.14, 1.18]),
            CompanionId::Disciple => (Self::TsfOfficer, [0.95, 0.96, 1.0]),
            CompanionId::Mandalore => (Self::Mandalorian, [1.0, 1.0, 1.0]),
            CompanionId::G0T0 => (Self::GotoDroid, [1.0, 1.0, 1.0]),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct CharacterManifestEntry {
    pub filename: String,
    pub height: f32,
    pub eye_height: f32,
    /// Rotation around +Y (radians) needed to align model's native forward axis with `+Z`.
    pub forward_yaw_offset: f32,
}

#[derive(Clone)]
pub(crate) struct LoadedCharacterModel {
    pub model: BakedTexturedModel,
    pub meta: CharacterManifestEntry,
}

pub(crate) struct SpaceCharacterLib {
    pub models: HashMap<CharacterModelKey, LoadedCharacterModel>,
    pub textures: HashMap<String, RawTex>,
}

fn asset_subdir_candidates(env_var: &str, subdir: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(env_dir) = std::env::var(env_var)
        && !env_dir.trim().is_empty()
    {
        dirs.push(PathBuf::from(env_dir));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(ed) = exe.parent()
    {
        dirs.push(ed.join("assets").join(subdir));
        if let Some(p1) = ed.parent() {
            dirs.push(p1.join("assets").join(subdir));
            if let Some(p2) = p1.parent() {
                dirs.push(p2.join("assets").join(subdir));
                if let Some(p3) = p2.parent() {
                    dirs.push(p3.join("assets").join(subdir));
                }
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("assets").join(subdir));
        if let Some(p1) = cwd.parent() {
            dirs.push(p1.join("assets").join(subdir));
            if let Some(p2) = p1.parent() {
                dirs.push(p2.join("assets").join(subdir));
            }
        }
    }
    if let Some(repo_root) = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
    {
        dirs.push(repo_root.join("assets").join(subdir));
    }
    dirs
}

pub(crate) fn find_interior_file(filename: &str) -> Option<PathBuf> {
    asset_subdir_candidates("REDEMPTION_SPACE_INTERIORS_DIR", "space_interiors")
        .into_iter()
        .map(|d| d.join(filename))
        .find(|p| p.is_file())
}

pub(crate) fn find_character_file(filename: &str) -> Option<PathBuf> {
    asset_subdir_candidates("REDEMPTION_SPACE_CHARACTERS_DIR", "space_characters")
        .into_iter()
        .map(|d| d.join(filename))
        .find(|p| p.is_file())
}

fn parse_forward_yaw_offset(axis: Option<&str>) -> f32 {
    match axis.map(|s| s.trim().to_ascii_uppercase()).as_deref() {
        Some("-Z" | "NEG_Z" | "-Z_FORWARD") => PI,
        Some("+X" | "X") => -FRAC_PI_2,
        Some("-X" | "NEG_X") => FRAC_PI_2,
        _ => 0.0, // Default +Z forward
    }
}

fn parse_characters_manifest() -> HashMap<String, CharacterManifestEntry> {
    let mut map = HashMap::new();
    let Some(path) = find_character_file("characters_manifest.json") else {
        return map;
    };
    let Ok(raw) = fs::read_to_string(&path) else {
        return map;
    };
    let Some(root) = JsonScan::parse(&raw) else {
        return map;
    };
    let default_fwd = root
        .get("forward_axis")
        .and_then(JsonVal::as_str);

    // Support both `{ "characters": { "char_exile": {...} } }` and `{ "characters": [ {...} ] }`
    if let Some(chars) = root.get("characters") {
        match chars {
            JsonVal::Obj(obj) => {
                for (k, v) in obj {
                    let fname = v
                        .get("filename")
                        .or_else(|| v.get("glb_file"))
                        .or_else(|| v.get("file"))
                        .and_then(JsonVal::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("{k}.glb"));
                    let height = v.get("height").and_then(JsonVal::as_f32).unwrap_or(1.80);
                    let eye_height = v.get("eye_height").and_then(JsonVal::as_f32).unwrap_or(height * 0.89);
                    let fwd = parse_forward_yaw_offset(
                        v.get("forward_axis").and_then(JsonVal::as_str).or(default_fwd),
                    );
                    let stem = fname.trim_end_matches(".glb").to_ascii_lowercase();
                    map.insert(
                        stem,
                        CharacterManifestEntry {
                            filename: fname,
                            height,
                            eye_height,
                            forward_yaw_offset: fwd,
                        },
                    );
                }
            }
            JsonVal::Arr(arr) => {
                for v in arr {
                    let Some(fname) = v
                        .get("filename")
                        .or_else(|| v.get("glb_file"))
                        .or_else(|| v.get("file"))
                        .and_then(JsonVal::as_str)
                    else {
                        continue;
                    };
                    let height = v.get("height").and_then(JsonVal::as_f32).unwrap_or(1.80);
                    let eye_height = v.get("eye_height").and_then(JsonVal::as_f32).unwrap_or(height * 0.89);
                    let fwd = parse_forward_yaw_offset(
                        v.get("forward_axis").and_then(JsonVal::as_str).or(default_fwd),
                    );
                    let stem = fname.trim_end_matches(".glb").to_ascii_lowercase();
                    map.insert(
                        stem,
                        CharacterManifestEntry {
                            filename: fname.to_string(),
                            height,
                            eye_height,
                            forward_yaw_offset: fwd,
                        },
                    );
                }
            }
            _ => {}
        }
    }
    map
}

impl SpaceCharacterLib {
    /// Process-wide lazily cached sculpted 3D character GLB library (`assets/space_characters/`).
    pub(crate) fn global() -> &'static SpaceCharacterLib {
        static CACHE: OnceLock<SpaceCharacterLib> = OnceLock::new();
        CACHE.get_or_init(Self::load_from_disk)
    }

    fn load_from_disk() -> Self {
        let manifest_map = parse_characters_manifest();
        let mut models = HashMap::new();
        let mut textures = HashMap::new();

        for &key in &CharacterModelKey::ALL {
            let stem = key.stem();
            let meta = manifest_map.get(stem).cloned().unwrap_or_else(|| CharacterManifestEntry {
                filename: key.default_filename().to_string(),
                height: key.default_eye_height() / 0.89,
                eye_height: key.default_eye_height(),
                forward_yaw_offset: 0.0,
            });
            if let Some(path) = find_character_file(&meta.filename)
                && let Some((model, texs)) = load_glb_model_from_path(&path, stem)
            {
                textures.extend(texs);
                models.insert(key, LoadedCharacterModel { model, meta });
            }
        }
        Self { models, textures }
    }

    pub(crate) fn eye_height(&self, key: CharacterModelKey) -> f32 {
        self.models
            .get(&key)
            .map_or_else(|| key.default_eye_height(), |m| m.meta.eye_height)
    }

    pub(crate) fn height(&self, key: CharacterModelKey) -> f32 {
        self.models
            .get(&key)
            .map_or_else(|| key.default_eye_height() / 0.89, |m| m.meta.height)
    }

    pub(crate) fn loaded_count(&self) -> usize {
        self.models.len()
    }

    /// Emits a sculpted 3D Cycles PBR character GLB transformed to `(pos, yaw)` with subtle idle
    /// breathing sway and optional Force Sight alignment glow tint. Returns `true` if GLB existed!
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn emit_character(
        &self,
        key: CharacterModelKey,
        pos: Vec3,
        yaw: f32,
        tint_rgb: [f32; 3],
        force_sight_aura: Option<[f32; 3]>,
        elapsed: f32,
        idle_phase: f32,
        dst: &mut Vec<(MatKey, Vec<TexVert3D>)>,
    ) -> bool {
        let Some(loaded) = self.models.get(&key) else {
            return false;
        };
        let breath_y = if key == CharacterModelKey::GotoDroid {
            1.0
        } else {
            1.0 + 0.007 * (elapsed * 2.1 + idle_phase).sin()
        };
        let hover_y = if key == CharacterModelKey::GotoDroid {
            0.05 * (elapsed * 2.4 + idle_phase).sin()
        } else {
            0.0
        };
        let rot = Quat::from_rotation_y(yaw + loaded.meta.forward_yaw_offset);
        let xf = Mat4::from_scale_rotation_translation(
            Vec3::new(1.0, breath_y, 1.0),
            rot,
            pos + Vec3::new(0.0, hover_y, 0.0),
        );

        for b in &loaded.model.batches {
            let mut verts = Vec::with_capacity(b.verts.len());
            for v in &b.verts {
                let wp = xf.transform_point3(v.pos);
                let wn = xf.transform_vector3(v.norm).normalize_or_zero();
                let mut tint = v.tint;
                if let Some(aura) = force_sight_aura {
                    if tint[3] != 2.0 {
                        // Tint sculpted characters directly in Force Sight vision so their alignment radiates!
                        tint[0] = (tint[0] * 0.30 + aura[0] * 0.95).clamp(0.0, 2.0);
                        tint[1] = (tint[1] * 0.30 + aura[1] * 0.95).clamp(0.0, 2.0);
                        tint[2] = (tint[2] * 0.30 + aura[2] * 0.95).clamp(0.0, 2.0);
                    }
                } else if tint[3] != 2.0 {
                    tint[0] *= tint_rgb[0];
                    tint[1] *= tint_rgb[1];
                    tint[2] *= tint_rgb[2];
                }
                verts.push(TexVert3D {
                    pos: wp.to_array(),
                    norm: if wn.length_squared() > 1e-4 { wn.to_array() } else { [0.0, 1.0, 0.0] },
                    uv0: v.uv0,
                    uv1: v.uv1,
                    tint,
                });
            }
            dst.push((b.mat.clone(), verts));
        }
        true
    }
}

// =================================================================================================
// 3. Layout Manifest & Shared GLB Loader (`assets/space_interiors/`)
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb3 {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Aabb3 {
    pub fn contains_xz(self, x: f32, z: f32) -> bool {
        x >= self.min[0] && x <= self.max[0] && z >= self.min[2] && z <= self.max[2]
    }

    pub fn clamp_xz(self, x: f32, z: f32) -> (f32, f32) {
        (x.clamp(self.min[0], self.max[0]), z.clamp(self.min[2], self.max[2]))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WalkableZone {
    pub name: String,
    pub bounds: Aabb3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPreset {
    pub pos: [f32; 3],
    pub target: [f32; 3],
    pub fov_deg: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraPresets {
    pub umbilical_breach: CameraPreset,
    pub cockpit_overview: CameraPreset,
    pub cockpit_to_airlock: CameraPreset,
    pub cargo_bay_wide: CameraPreset,
    pub leader_closeup: CameraPreset,
    pub force_sight_lineup: CameraPreset,
}

/// Spatial coordinate manifest matching `assets/space_interiors/layout_manifest.json`
/// (or `pirate_freighter_manifest.json`) in right-handed Y-up glTF/wgpu coordinate space.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardingLayoutManifest {
    pub version: u32,
    pub coord_system: String,
    pub glb_file: String,
    pub blast_door_glb: Option<String>,
    pub umbilical_entry_pos: [f32; 3],
    pub party_select_pos: [f32; 3],
    pub player_spawn_pos: [f32; 3],
    pub party_spawn_positions: [[f32; 3]; 2],
    pub cockpit_bounds: Aabb3,
    pub cockpit_door_pos: [f32; 3],
    pub flight_recorder_pos: [f32; 3],
    pub cargo_bay_bounds: Aabb3,
    pub cargo_entry_player_pos: [f32; 3],
    pub cargo_entry_party_positions: [[f32; 3]; 2],
    pub leader_pos: [f32; 3],
    pub crew_lineup_positions: [[f32; 3]; 5],
    pub walkable_aabbs: Vec<WalkableZone>,
    pub camera_presets: CameraPresets,
}

impl Default for BoardingLayoutManifest {
    fn default() -> Self {
        Self {
            version: 1,
            coord_system: "right_handed_y_up_gltf".to_string(),
            glb_file: "pirate_freighter_interior.glb".to_string(),
            blast_door_glb: Some("pirate_blast_door.glb".to_string()),
            umbilical_entry_pos: [0.0, 0.0, -14.5],
            party_select_pos: [0.0, 0.0, -12.5],
            player_spawn_pos: [0.0, 0.0, -12.0],
            party_spawn_positions: [[-1.4, 0.0, -13.2], [1.4, 0.0, -13.2]],
            cockpit_bounds: Aabb3 {
                min: [-3.5, 0.0, -10.5],
                max: [3.5, 3.6, -3.5],
            },
            cockpit_door_pos: [0.0, 0.0, -3.5],
            flight_recorder_pos: [0.0, 0.0, -9.55],
            cargo_bay_bounds: Aabb3 {
                min: [-7.0, 0.0, 0.5],
                max: [7.0, 6.2, 16.5],
            },
            cargo_entry_player_pos: [0.0, 0.0, 5.6],
            cargo_entry_party_positions: [[-1.6, 0.0, 4.8], [1.6, 0.0, 4.8]],
            leader_pos: [0.0, 0.0, 9.2],
            crew_lineup_positions: [
                [-4.4, 0.0, 11.4],
                [-2.2, 0.0, 11.4],
                [0.0, 0.0, 11.8],
                [2.2, 0.0, 11.4],
                [4.4, 0.0, 11.4],
            ],
            walkable_aabbs: vec![
                WalkableZone {
                    name: "umbilical_tube".to_string(),
                    bounds: Aabb3 {
                        min: [-1.8, 0.0, -16.0],
                        max: [1.8, 2.8, -10.2],
                    },
                },
                WalkableZone {
                    name: "cockpit_deck".to_string(),
                    bounds: Aabb3 {
                        min: [-3.2, 0.0, -10.2],
                        max: [3.2, 3.4, -3.2],
                    },
                },
                WalkableZone {
                    name: "aft_corridor".to_string(),
                    bounds: Aabb3 {
                        min: [-1.8, 0.0, -3.2],
                        max: [1.8, 3.0, 0.8],
                    },
                },
                WalkableZone {
                    name: "cargo_bay_deck".to_string(),
                    bounds: Aabb3 {
                        min: [-6.4, 0.0, 0.8],
                        max: [6.4, 6.0, 15.8],
                    },
                },
            ],
            camera_presets: CameraPresets {
                umbilical_breach: CameraPreset {
                    pos: [0.0, 1.8, -15.6],
                    target: [0.0, 1.4, -8.0],
                    fov_deg: 62.0,
                },
                cockpit_overview: CameraPreset {
                    pos: [-2.6, 2.3, -4.4],
                    target: [0.0, 1.2, -9.8],
                    fov_deg: 60.0,
                },
                cockpit_to_airlock: CameraPreset {
                    pos: [0.0, 1.8, -8.2],
                    target: [0.0, 1.4, -2.0],
                    fov_deg: 60.0,
                },
                cargo_bay_wide: CameraPreset {
                    pos: [0.0, 3.2, 2.2],
                    target: [0.0, 1.5, 11.0],
                    fov_deg: 58.0,
                },
                leader_closeup: CameraPreset {
                    pos: [1.3, 1.75, 6.4],
                    target: [0.0, 1.55, 9.2],
                    fov_deg: 42.0,
                },
                force_sight_lineup: CameraPreset {
                    pos: [0.0, 2.4, 4.8],
                    target: [0.0, 1.4, 11.4],
                    fov_deg: 64.0,
                },
            },
        }
    }
}

impl BoardingLayoutManifest {
    pub fn from_json_str(json: &str) -> Option<Self> {
        let root = JsonScan::parse(json)?;
        let mut m = Self::default();
        if let Some(v) = root.get("version").and_then(JsonVal::as_u32) {
            m.version = v;
        }
        if let Some(s) = root
            .get("coordinate_system")
            .or_else(|| root.get("coord_system"))
            .and_then(JsonVal::as_str)
        {
            m.coord_system = s.to_string();
        }
        if let Some(s) = root.get("glb_file").and_then(JsonVal::as_str) {
            m.glb_file = s.to_string();
        }
        if let Some(gf) = root.get("glb_files") {
            if let Some(p) = gf.get("primary").and_then(JsonVal::as_str) {
                m.glb_file = p.to_string();
            }
            if let Some(d) = gf.get("blast_door_optional").and_then(JsonVal::as_str) {
                m.blast_door_glb = Some(d.to_string());
            }
        }
        if let Some(v) = root.get("umbilical_entry_pos").and_then(JsonVal::as_vec3) {
            m.umbilical_entry_pos = v;
        }
        if let Some(v) = root.get("party_select_pos").and_then(JsonVal::as_vec3) {
            m.party_select_pos = v;
        }
        if let Some(v) = root.get("player_spawn_pos").and_then(JsonVal::as_vec3) {
            m.player_spawn_pos = v;
        }
        if let Some(arr) = root.get("party_spawn_positions").and_then(JsonVal::as_arr) {
            for (i, item) in arr.iter().take(2).enumerate() {
                if let Some(p) = item.as_vec3() {
                    m.party_spawn_positions[i] = p;
                }
            }
        }
        if let Some(b) = parse_aabb(root.get("cockpit_bounds")) {
            m.cockpit_bounds = b;
        }
        if let Some(v) = root.get("cockpit_door_pos").and_then(JsonVal::as_vec3) {
            m.cockpit_door_pos = v;
        }
        if let Some(v) = root.get("flight_recorder_pos").and_then(JsonVal::as_vec3) {
            m.flight_recorder_pos = v;
        }
        if let Some(b) = parse_aabb(root.get("cargo_bay_bounds")) {
            m.cargo_bay_bounds = b;
        }
        if let Some(v) = root.get("cargo_entry_player_pos").and_then(JsonVal::as_vec3) {
            m.cargo_entry_player_pos = v;
        }
        if let Some(arr) = root.get("cargo_entry_party_positions").and_then(JsonVal::as_arr) {
            for (i, item) in arr.iter().take(2).enumerate() {
                if let Some(p) = item.as_vec3() {
                    m.cargo_entry_party_positions[i] = p;
                }
            }
        }
        if let Some(v) = root.get("leader_pos").and_then(JsonVal::as_vec3) {
            m.leader_pos = v;
            if root.get("cargo_entry_player_pos").is_none() {
                m.cargo_entry_player_pos = [v[0], v[1], v[2] - 3.6];
                m.cargo_entry_party_positions = [
                    [v[0] - 1.6, v[1], v[2] - 4.4],
                    [v[0] + 1.6, v[1], v[2] - 4.4],
                ];
            }
        }
        if let Some(arr) = root.get("crew_lineup_positions").and_then(JsonVal::as_arr) {
            for (i, item) in arr.iter().take(5).enumerate() {
                if let Some(p) = item.as_vec3() {
                    m.crew_lineup_positions[i] = p;
                }
            }
        }
        if let Some(arr) = root.get("walkable_aabbs").and_then(JsonVal::as_arr) {
            let mut zones = Vec::with_capacity(arr.len());
            for (idx, item) in arr.iter().enumerate() {
                if let Some(bounds) = parse_aabb(Some(item)) {
                    let name = item
                        .get("name")
                        .or_else(|| item.get("id"))
                        .and_then(JsonVal::as_str)
                        .map(str::to_string)
                        .unwrap_or_else(|| format!("zone_{idx}"));
                    zones.push(WalkableZone { name, bounds });
                }
            }
            if !zones.is_empty() {
                m.walkable_aabbs = zones;
            }
        }
        if let Some(cams) = root.get("camera_presets") {
            if let Some(c) = parse_cam(cams.get("umbilical_breach")) {
                m.camera_presets.umbilical_breach = c;
            }
            if let Some(c) = parse_cam(cams.get("cockpit_overview").or_else(|| cams.get("cockpit_bridge"))) {
                m.camera_presets.cockpit_overview = c;
            }
            if let Some(c) = parse_cam(cams.get("cockpit_to_airlock")) {
                m.camera_presets.cockpit_to_airlock = c;
            }
            if let Some(c) = parse_cam(cams.get("cargo_bay_wide").or_else(|| cams.get("cargo_bay_overview"))) {
                m.camera_presets.cargo_bay_wide = c;
            }
            if let Some(c) = parse_cam(cams.get("leader_closeup").or_else(|| cams.get("pirate_captain_dialogue"))) {
                m.camera_presets.leader_closeup = c;
            }
            if let Some(c) = parse_cam(cams.get("force_sight_lineup").or_else(|| cams.get("lineup_deck"))) {
                m.camera_presets.force_sight_lineup = c;
            }
        }
        Some(m)
    }

    pub fn is_walkable(&self, x: f32, z: f32) -> bool {
        self.walkable_aabbs.iter().any(|z_box| z_box.bounds.contains_xz(x, z))
    }

    pub fn clamp_walk_pos(&self, prev: Vec3, candidate: Vec3, door_locked: bool) -> Vec3 {
        let cx = candidate.x;
        let mut cz = candidate.z;
        if door_locked {
            let door_limit = self.cockpit_door_pos[2] - 0.55;
            if cz > door_limit {
                cz = door_limit;
            }
        }
        if self.is_walkable(cx, cz) {
            return Vec3::new(cx, prev.y, cz);
        }
        if self.is_walkable(cx, prev.z) {
            return Vec3::new(cx, prev.y, prev.z);
        }
        if self.is_walkable(prev.x, cz) {
            return Vec3::new(prev.x, prev.y, cz);
        }
        let mut best = (prev.x, prev.z);
        let mut best_d2 = f32::MAX;
        for zone in &self.walkable_aabbs {
            if door_locked && zone.bounds.min[2] >= self.cockpit_door_pos[2] - 0.25 {
                continue;
            }
            let (qx, qz) = zone.bounds.clamp_xz(cx, cz);
            let d2 = (qx - cx).powi(2) + (qz - cz).powi(2);
            if d2 < best_d2 {
                best_d2 = d2;
                best = (qx, qz);
            }
        }
        if door_locked {
            best.1 = best.1.min(self.cockpit_door_pos[2] - 0.55);
        }
        Vec3::new(best.0, prev.y, best.1)
    }

    /// Checks whether a 3rd-person camera eye sits cleanly inside the ship's interior room envelope
    /// (allowing the camera to float over cockpit chairs while never clipping outside bulkheads).
    fn is_inside_camera_envelope(&self, x: f32, z: f32, door_locked: bool) -> bool {
        if door_locked && z > self.cockpit_door_pos[2] - 0.30 {
            return false;
        }
        let cb = self.cockpit_bounds;
        if x >= cb.min[0] + 0.35
            && x <= cb.max[0] - 0.35
            && z >= cb.min[2] + 0.35
            && z <= cb.max[2] - 0.28
        {
            return true;
        }
        if !door_locked {
            let kb = self.cargo_bay_bounds;
            if x >= kb.min[0] + 0.45
                && x <= kb.max[0] - 0.45
                && z >= kb.min[2] + 0.30
                && z <= kb.max[2] - 0.45
            {
                return true;
            }
        }
        self.is_walkable(x, z)
    }

    /// Ray-clamps a 3rd-person follow camera from `anchor` toward `desired_eye` against the ship's
    /// room envelope so the camera never collapses onto the player's head or clips through walls.
    pub fn clamp_camera_pos(&self, anchor: Vec3, desired_eye: Vec3, door_locked: bool) -> Vec3 {
        if self.is_inside_camera_envelope(desired_eye.x, desired_eye.z, door_locked) {
            return desired_eye;
        }
        for step in (4..=16).rev() {
            let t = step as f32 / 16.0;
            let p = anchor.lerp(desired_eye, t);
            if self.is_inside_camera_envelope(p.x, p.z, door_locked) {
                return Vec3::new(p.x, desired_eye.y, p.z);
            }
        }
        desired_eye
    }
}

pub(crate) fn parse_aabb(v: Option<&JsonVal>) -> Option<Aabb3> {
    let v = v?;
    let min = v.get("min")?.as_vec3()?;
    let max = v.get("max")?.as_vec3()?;
    Some(Aabb3 { min, max })
}

pub(crate) fn parse_cam(v: Option<&JsonVal>) -> Option<CameraPreset> {
    let v = v?;
    let pos = v.get("pos").or_else(|| v.get("eye"))?.as_vec3()?;
    let target = v.get("target")?.as_vec3()?;
    let fov_deg = v.get("fov_deg").and_then(JsonVal::as_f32).unwrap_or(58.0);
    Some(CameraPreset { pos, target, fov_deg })
}

#[inline]
fn to_u8(x: f32) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn build_mip_chain_rgba(width: u32, height: u32, level0: Vec<u8>, renormalize_rg: bool) -> RawTex {
    let mut mips = Vec::with_capacity(10);
    mips.push(RawTexMip {
        width,
        height,
        rgba: level0,
    });
    while {
        let last = mips.last().unwrap();
        last.width > 1 || last.height > 1
    } {
        let prev = mips.last().unwrap();
        let nw = (prev.width / 2).max(1);
        let nh = (prev.height / 2).max(1);
        let mut dst = vec![0u8; (nw * nh * 4) as usize];
        let pw = prev.width as usize;
        let ph = prev.height as usize;
        for y in 0..nh as usize {
            let y0 = (y * 2).min(ph - 1);
            let y1 = (y * 2 + 1).min(ph - 1);
            for x in 0..nw as usize {
                let x0 = (x * 2).min(pw - 1);
                let x1 = (x * 2 + 1).min(pw - 1);
                let idx = [
                    (y0 * pw + x0) * 4,
                    (y0 * pw + x1) * 4,
                    (y1 * pw + x0) * 4,
                    (y1 * pw + x1) * 4,
                ];
                let o = (y * nw as usize + x) * 4;
                if renormalize_rg {
                    let mut nx = 0.0f32;
                    let mut ny = 0.0f32;
                    let mut nz = 0.0f32;
                    let mut r_sum = 0u32;
                    let mut m_sum = 0u32;
                    for &k in &idx {
                        let px = (prev.rgba[k] as f32 / 255.0) * 2.0 - 1.0;
                        let py = (prev.rgba[k + 1] as f32 / 255.0) * 2.0 - 1.0;
                        let pz = (1.0 - px * px - py * py).max(0.01).sqrt();
                        nx += px;
                        ny += py;
                        nz += pz;
                        r_sum += prev.rgba[k + 2] as u32;
                        m_sum += prev.rgba[k + 3] as u32;
                    }
                    let inv = 1.0 / (nx * nx + ny * ny + nz * nz).max(1e-6).sqrt();
                    dst[o] = to_u8(nx * inv * 0.5 + 0.5);
                    dst[o + 1] = to_u8(ny * inv * 0.5 + 0.5);
                    dst[o + 2] = (r_sum >> 2) as u8;
                    dst[o + 3] = (m_sum >> 2) as u8;
                } else {
                    for c in 0..4 {
                        let s = prev.rgba[idx[0] + c] as u32
                            + prev.rgba[idx[1] + c] as u32
                            + prev.rgba[idx[2] + c] as u32
                            + prev.rgba[idx[3] + c] as u32;
                        dst[o + c] = (s >> 2) as u8;
                    }
                }
            }
        }
        mips.push(RawTexMip {
            width: nw,
            height: nh,
            rgba: dst,
        });
    }
    RawTex { mips }
}

/// Decodes ANY glTF 2.0 `.glb` file (interior, blast door, debrief area, or sculpted character)
/// into `(BakedTexturedModel, HashMap<String, RawTex>)` in exact right-handed Y-up space.
pub(crate) fn load_glb_model_from_path(
    path: &Path,
    tex_prefix: &str,
) -> Option<(BakedTexturedModel, HashMap<String, RawTex>)> {
    let asset = crate::redeemed_glb::GlbAsset::load(path).ok()?;
    let mut tex_cache: HashMap<String, RawTex> = HashMap::new();

    #[inline]
    fn sample_img(
        img: &crate::redeemed_glb::GlbImage,
        x: usize,
        y: usize,
        tw: usize,
        th: usize,
        o: usize,
    ) -> [u8; 4] {
        if img.width as usize == tw && img.height as usize == th {
            [img.rgba[o], img.rgba[o + 1], img.rgba[o + 2], img.rgba[o + 3]]
        } else {
            let sx = ((x * img.width as usize) / tw.max(1)).min(img.width.saturating_sub(1) as usize);
            let sy = ((y * img.height as usize) / th.max(1)).min(img.height.saturating_sub(1) as usize);
            let so = (sy * img.width as usize + sx) * 4;
            [img.rgba[so], img.rgba[so + 1], img.rgba[so + 2], img.rgba[so + 3]]
        }
    }

    let mut mat_entries: Vec<(MatKey, [f32; 4], f32)> = Vec::with_capacity(asset.materials.len().max(1));
    for (mi, gm) in asset.materials.iter().enumerate() {
        let lname = gm.name.to_ascii_lowercase();
        let em_max = gm.emissive_factor[0].max(gm.emissive_factor[1]).max(gm.emissive_factor[2]);
        if (lname.contains("emissive") || lname.contains("glow") || lname.contains("beacon") || em_max > 0.55)
            && gm.base_color_image.is_none()
        {
            let ef = if em_max > 0.05 {
                gm.emissive_factor
            } else {
                [gm.base_color_factor[0], gm.base_color_factor[1], gm.base_color_factor[2]]
            };
            mat_entries.push((
                MatKey {
                    diffuse: String::new(),
                    lightmap: String::new(),
                    blend: BlendKind::Opaque,
                },
                [ef[0] * 1.9, ef[1] * 1.9, ef[2] * 1.9, 2.0],
                0.0,
            ));
            continue;
        }

        let surf = if lname.contains("glass") || lname.contains("viewport") {
            0.25
        } else if lname.contains("soot") || lname.contains("scorch") || lname.contains("grime") {
            0.75
        } else if lname.contains("steel") || lname.contains("chrome") || lname.contains("clamp") {
            0.50
        } else {
            0.0
        };

        let bc_img = gm.base_color_image.and_then(|i| asset.images.get(i));
        let nrm_img = gm.normal_image.and_then(|i| asset.images.get(i));
        let mr_img = gm.metallic_roughness_image.and_then(|i| asset.images.get(i));
        let ao_img = gm.occlusion_image.and_then(|i| asset.images.get(i));
        let em_img = gm.emissive_image.and_then(|i| asset.images.get(i));

        let (dw, dh) = bc_img
            .or(nrm_img)
            .or(mr_img)
            .or(ao_img)
            .map_or((4usize, 4usize), |i| (i.width.max(1) as usize, i.height.max(1) as usize));

        let mut diff_rgba = vec![0u8; dw * dh * 4];
        let mut nrm_rgba = vec![0u8; dw * dh * 4];
        let bcf = gm.base_color_factor;
        let ao_str = gm.occlusion_strength.clamp(0.0, 1.0);
        let f_r = bcf[0].max(0.0).powf(1.0 / 2.2) * (1.0 / 255.0);
        let f_g = bcf[1].max(0.0).powf(1.0 / 2.2) * (1.0 / 255.0);
        let f_b = bcf[2].max(0.0).powf(1.0 / 2.2) * (1.0 / 255.0);
        let rough_mul = gm.roughness_factor * (1.0 / 255.0);
        let metal_mul = gm.metallic_factor * (1.0 / 255.0);

        for y in 0..dh {
            let row_off = y * dw;
            for x in 0..dw {
                let o = (row_off + x) * 4;
                let bc = bc_img.map_or([255, 255, 255, 255], |im| sample_img(im, x, y, dw, dh, o));
                let ao_bake = if let Some(im) = ao_img {
                    let raw = sample_img(im, x, y, dw, dh, o)[0] as f32 * (1.0 / 255.0);
                    let ao_v = 1.0 + ao_str * (raw - 1.0);
                    (0.35 + 0.65 * ao_v).clamp(0.22, 1.0)
                } else {
                    1.0f32
                };
                let em_v = em_img.map_or(0u8, |im| {
                    let e = sample_img(im, x, y, dw, dh, o);
                    e[0].max(e[1]).max(e[2])
                });
                diff_rgba[o] = to_u8(bc[0] as f32 * f_r * ao_bake);
                diff_rgba[o + 1] = to_u8(bc[1] as f32 * f_g * ao_bake);
                diff_rgba[o + 2] = to_u8(bc[2] as f32 * f_b * ao_bake);
                diff_rgba[o + 3] = em_v;

                let n_px = nrm_img.map_or([128, 128, 255, 255], |im| sample_img(im, x, y, dw, dh, o));
                let mr_px = mr_img.map_or([255, 255, 255, 255], |im| sample_img(im, x, y, dw, dh, o));
                let r_val = (mr_px[1] as f32 * rough_mul).clamp(0.08, 0.96);
                let m_val = (mr_px[2] as f32 * metal_mul).clamp(0.0, 0.98);
                nrm_rgba[o] = n_px[0];
                nrm_rgba[o + 1] = 255u8.saturating_sub(n_px[1]);
                nrm_rgba[o + 2] = to_u8(r_val);
                nrm_rgba[o + 3] = to_u8(m_val);
            }
        }

        let diff_key = format!("glb_{tex_prefix}_m{mi}_diff");
        let nrm_key = format!("glb_{tex_prefix}_m{mi}_nrm");
        tex_cache.insert(
            diff_key.clone(),
            build_mip_chain_rgba(dw as u32, dh as u32, diff_rgba, false),
        );
        tex_cache.insert(
            nrm_key.clone(),
            build_mip_chain_rgba(dw as u32, dh as u32, nrm_rgba, true),
        );
        mat_entries.push((
            MatKey {
                diffuse: diff_key,
                lightmap: nrm_key,
                blend: BlendKind::Opaque,
            },
            [1.0, 1.0, 1.0, 7.0],
            surf,
        ));
    }

    let fallback_mat = (
        MatKey {
            diffuse: String::new(),
            lightmap: String::new(),
            blend: BlendKind::Opaque,
        },
        [0.42, 0.36, 0.31, 1.0],
        0.0f32,
    );
    let mut groups: HashMap<MatKey, Vec<TexTriVert>> = HashMap::new();
    for prim in &asset.primitives {
        let (mat_key, tint, surf) = prim
            .material_idx
            .and_then(|mi| mat_entries.get(mi))
            .unwrap_or(&fallback_mat);
        let xf = asset.rest_world.get(prim.node_idx).copied().unwrap_or(Mat4::IDENTITY);
        let dst = groups.entry(mat_key.clone()).or_default();
        for tri in prim.indices.chunks_exact(3) {
            let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if i0 >= prim.positions.len() || i1 >= prim.positions.len() || i2 >= prim.positions.len() {
                continue;
            }
            for &idx in &[i0, i1, i2] {
                let p_od = xf.transform_point3(prim.positions[idx]);
                let n_od = xf.transform_vector3(prim.normals[idx]).normalize_or_zero();
                let p_yup = kotor_to_bike_local(p_od);
                let n_yup = kotor_to_bike_local(n_od).normalize_or_zero();
                let uv = prim.uvs.get(idx).copied().unwrap_or([0.0, 0.0]);
                dst.push(TexTriVert {
                    pos: p_yup,
                    norm: if n_yup.length_squared() > 1e-4 { n_yup } else { Vec3::Y },
                    uv0: uv,
                    uv1: [1.0, *surf],
                    tint: *tint,
                });
            }
        }
    }
    if groups.is_empty() {
        return None;
    }
    let mut batches: Vec<BakedModelBatch> = groups
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(mat, verts)| BakedModelBatch { mat, verts })
        .collect();
    batches.sort_by_key(|b| match b.mat.blend {
        BlendKind::Opaque => 0u8,
        BlendKind::PunchThrough => 1,
        BlendKind::Alpha => 2,
        BlendKind::Additive => 3,
    });
    Some((
        BakedTexturedModel {
            batches,
            nozzles: Vec::new(),
        },
        tex_cache,
    ))
}

pub(crate) fn load_freighter_interior_glb(
    glb_filename: &str,
) -> Option<(BakedTexturedModel, HashMap<String, RawTex>)> {
    let path = find_interior_file(glb_filename)?;
    load_glb_model_from_path(&path, "freighter")
}

// =================================================================================================
// 4. Public Boarding Domain Types (Master Design Section 5.3 + Vanilla PartySelect + Shot-Reverse-Shot)
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardingPhase {
    UmbilicalBreachIntro,
    PartySelect,
    CockpitWalk,
    CargoBayConfrontation,
    ForceSightLineup,
    BoardingSkirmish,
    ResolutionSummary,
}

/// KOTOR II shot-reverse-shot cinematic dialogue camera angles during `CargoBayConfrontation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogueCameraShot {
    EstablishingWide,
    LeaderCloseup,
    ExileReverse,
    CompanionCloseup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CompanionId {
    Atton,
    Kreia,
    BaoDur,
    T3M4,
    Hk47,
    Visas,
    Handmaiden,
    Disciple,
    Mandalore,
    G0T0,
}

impl CompanionId {
    pub const ALL: [CompanionId; 10] = [
        Self::Atton,
        Self::Kreia,
        Self::BaoDur,
        Self::T3M4,
        Self::Hk47,
        Self::Visas,
        Self::Handmaiden,
        Self::Disciple,
        Self::Mandalore,
        Self::G0T0,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Atton => "ATTON RAND",
            Self::Kreia => "KREIA",
            Self::BaoDur => "BAO-DUR",
            Self::T3M4 => "T3-M4",
            Self::Hk47 => "HK-47",
            Self::Visas => "VISAS MARR",
            Self::Handmaiden => "HANDMAIDEN",
            Self::Disciple => "DISCIPLE",
            Self::Mandalore => "MANDALORE",
            Self::G0T0 => "G0-T0",
        }
    }

    pub fn class_level_tag(self) -> &'static str {
        match self {
            Self::Atton => "LVL 16 SCOUNDREL",
            Self::Kreia => "LVL 18 JEDI CONSULAR",
            Self::BaoDur => "LVL 16 TECH SPECIALIST",
            Self::T3M4 => "LVL 15 EXPERT DROID",
            Self::Hk47 => "LVL 17 ASSASSIN DROID",
            Self::Visas => "LVL 16 JEDI SENTINEL",
            Self::Handmaiden => "LVL 16 SOLDIER / ECHANI",
            Self::Disciple => "LVL 16 REPUBLIC SOLDIER",
            Self::Mandalore => "LVL 18 MANDALORIAN",
            Self::G0T0 => "LVL 16 EXPERT DROID",
        }
    }

    pub fn role_title(self) -> &'static str {
        match self {
            Self::Atton => "Scoundrel Instinct",
            Self::Kreia => "Master of Echoes",
            Self::BaoDur => "Tech Specialist",
            Self::T3M4 => "Slicer Utility",
            Self::Hk47 => "Assassination Protocols",
            Self::Visas => "Miraluka Sight",
            Self::Handmaiden => "Echani Tactical Discipline",
            Self::Disciple => "Republic Tactical Liaison",
            Self::Mandalore => "Neo-Crusader Shock Trooper",
            Self::G0T0 => "Syndicate Auditor",
        }
    }

    pub fn tactical_bonus(self) -> &'static str {
        match self {
            Self::Atton => "Spots hidden holdout weapons + snarky smuggler interjections",
            Self::Kreia => "Boosts Persuade / Force Persuade checks + Echo commentary",
            Self::BaoDur => "Fast blast-door override + recovers +350 CR cargo crane salvage",
            Self::T3M4 => "Decrypts cockpit flight recorder (+500 CR + crime log proof)",
            Self::Hk47 => "+25% skirmish firepower + voiced assassination commentary",
            Self::Visas => "Deepens Force Sight: reveals hidden motives on all 6 crew",
            Self::Handmaiden => "+20% skirmish defense + strengthens TSF Arrest intimidation",
            Self::Disciple => "+20% skirmish defense + reinforces Republic TSF warrant check",
            Self::Mandalore => "Intimidates pirate leader to stand down + +20% combat power",
            Self::G0T0 => "Identifies Exchange bearer-crates (+450 CR) + live stability audit",
        }
    }

    pub fn body_rgb(self) -> [f32; 3] {
        match self {
            Self::Atton => [0.58, 0.34, 0.20],
            Self::Kreia => [0.22, 0.21, 0.24],
            Self::BaoDur => [0.52, 0.42, 0.30],
            Self::T3M4 => [0.70, 0.74, 0.80],
            Self::Hk47 => [0.64, 0.22, 0.14],
            Self::Visas => [0.52, 0.12, 0.18],
            Self::Handmaiden => [0.84, 0.86, 0.90],
            Self::Disciple => [0.28, 0.44, 0.62],
            Self::Mandalore => [0.34, 0.38, 0.44],
            Self::G0T0 => [0.12, 0.14, 0.18],
        }
    }

    pub fn accent_rgb(self) -> [f32; 3] {
        match self {
            Self::Atton => [0.88, 0.70, 0.34],
            Self::Kreia => [0.64, 0.56, 0.82],
            Self::BaoDur => [0.24, 0.88, 1.00],
            Self::T3M4 => [0.20, 0.64, 0.98],
            Self::Hk47 => [1.00, 0.64, 0.18],
            Self::Visas => [0.88, 0.24, 0.38],
            Self::Handmaiden => [0.32, 0.76, 0.94],
            Self::Disciple => [0.84, 0.76, 0.36],
            Self::Mandalore => [0.96, 0.46, 0.16],
            Self::G0T0 => [0.24, 0.96, 0.66],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrewAura {
    CrimsonGuilty,
    GreyAccomplice,
    BlueInnocent,
}

impl CrewAura {
    pub fn label(self) -> &'static str {
        match self {
            Self::CrimsonGuilty => "CRIMSON AURA (DARK SIDE / CULPABLE KILLER)",
            Self::GreyAccomplice => "SMOKE-GREY AURA (NON-VIOLENT ACCOMPLICE)",
            Self::BlueInnocent => "PALE-BLUE AURA (COERCED / INNOCENT)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::CrimsonGuilty => "CRIMSON",
            Self::GreyAccomplice => "GREY",
            Self::BlueInnocent => "BLUE",
        }
    }

    pub fn rgb(self) -> [f32; 3] {
        match self {
            Self::CrimsonGuilty => [1.0, 0.16, 0.14],
            Self::GreyAccomplice => [0.78, 0.82, 0.86],
            Self::BlueInnocent => [0.26, 0.82, 1.0],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrewVerdict {
    Undecided,
    Execute,
    DetainForTsf,
    ReleaseInnocent,
}

impl CrewVerdict {
    pub fn label(self) -> &'static str {
        match self {
            Self::Undecided => "UNDECIDED",
            Self::Execute => "EXECUTE",
            Self::DetainForTsf => "DETAIN FOR TSF",
            Self::ReleaseInnocent => "RELEASE / SPARE",
        }
    }

    pub fn short_tag(self) -> &'static str {
        match self {
            Self::Undecided => "PENDING",
            Self::Execute => "EXECUTE",
            Self::DetainForTsf => "DETAIN",
            Self::ReleaseInnocent => "RELEASE",
        }
    }

    pub fn rgb(self) -> [f32; 4] {
        match self {
            Self::Undecided => [0.78, 0.84, 0.88, 0.90],
            Self::Execute => [1.0, 0.28, 0.24, 1.0],
            Self::DetainForTsf => [1.0, 0.82, 0.28, 1.0],
            Self::ReleaseInnocent => [0.28, 0.94, 0.64, 1.0],
        }
    }

    pub fn cycle_next(self) -> Self {
        match self {
            Self::Undecided => Self::Execute,
            Self::Execute => Self::DetainForTsf,
            Self::DetainForTsf => Self::ReleaseInnocent,
            Self::ReleaseInnocent => Self::Execute,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardingOutcome {
    KilledAllAndLooted,
    ArrestedAllForTsf,
    ForceSightLawgiver,
    ForceSightMerciful,
    ForceSightFlawed,
}

impl BoardingOutcome {
    pub fn headline(self) -> &'static str {
        match self {
            Self::KilledAllAndLooted => "FREIGHTER SLAUGHTERED & LOOTED [DARK SIDE]",
            Self::ArrestedAllForTsf => "CREW DISARMED & ARRESTED FOR TSF [LIGHT SIDE]",
            Self::ForceSightLawgiver => "FORCE SIGHT TRIBUNAL: UNDIVIDED LAWGIVER",
            Self::ForceSightMerciful => "FORCE SIGHT TRIBUNAL: MERCIFUL ARBITER [LIGHT SIDE]",
            Self::ForceSightFlawed => "FORCE SIGHT TRIBUNAL: FLAWED JUDGMENT [DARK SIDE]",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeciesKind {
    Trandoshan,
    Aqualish,
    Twilek,
    Duros,
    Human,
    Ithorian,
    Weequay,
    Rodian,
    Nikto,
    Devaronian,
    Kubaz,
}

#[derive(Clone, Debug)]
pub struct PirateCrewMember {
    pub slot: usize,
    pub name: &'static str,
    pub title: &'static str,
    pub species_label: &'static str,
    pub species: SpeciesKind,
    pub is_leader: bool,
    pub aura: CrewAura,
    pub good_evil: u8,
    pub spoken_alibi: &'static str,
    pub force_sight_truth: &'static str,
    pub visas_insight: &'static str,
    pub atton_warning: Option<&'static str>,
    pub verdict: CrewVerdict,
    pub position: Vec3,
    pub hp: f32,
    pub max_hp: f32,
    pub alive: bool,
}

#[derive(Clone, Debug)]
pub struct BoardingResult {
    pub mission: StarfighterMission,
    pub outcome: BoardingOutcome,
    pub selected_party: [CompanionId; 2],
    pub credits_delta: i32,
    pub xp_delta: i32,
    pub light_delta: i32,
    pub dark_delta: i32,
    pub undivided_points: u8,
    /// `(d_rep_stability, d_republic, d_exchange, d_hutt, d_mandalorian)`
    pub econ_shift: (i16, i16, i16, i16, i16),
    pub bonus_item: Option<&'static str>,
    pub kills_guilty: u8,
    pub kills_innocent: u8,
    pub detained_count: u8,
    pub released_count: u8,
    pub summary_headline: String,
    pub summary_lines: Vec<String>,
}

// =================================================================================================
// 5. Branching Dialogue Nodes & Cast Tables
// =================================================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfrontNode {
    Entry,
    ConfrontLie,
    ArrestCheck,
    SlaughterConfirm,
}

#[derive(Clone, Debug)]
pub struct BoardingDialogueReply {
    pub label: String,
    pub tag: &'static str,
    pub action: DialogueAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogueAction {
    EnterForceSightLineup,
    GoArrestCheck,
    GoConfrontLie,
    GoSlaughterConfirm,
    PersuadeSurrender,
    StartStunSkirmish,
    StartLethalSkirmish,
}

#[derive(Clone, Debug)]
struct SkirmishBolt {
    pos: Vec3,
    vel: Vec3,
    col: [f32; 3],
    ttl: f32,
}

fn freighter_name_for(mission: StarfighterMission) -> &'static str {
    match mission {
        StarfighterMission::NarShaddaaConvoy => "LEDGER-1",
        StarfighterMission::NalHuttaYachtHeist => "GILDED TITHE",
        _ => "IRON LEDGER",
    }
}

fn build_crew_cast(mission: StarfighterMission, m: &BoardingLayoutManifest) -> Vec<PirateCrewMember> {
    let lp = Vec3::from_array(m.leader_pos);
    let c = [
        Vec3::from_array(m.crew_lineup_positions[0]),
        Vec3::from_array(m.crew_lineup_positions[1]),
        Vec3::from_array(m.crew_lineup_positions[2]),
        Vec3::from_array(m.crew_lineup_positions[3]),
        Vec3::from_array(m.crew_lineup_positions[4]),
    ];
    match mission {
        StarfighterMission::NarShaddaaConvoy => vec![
            PirateCrewMember {
                slot: 0,
                name: "Capt. Vorko Drell",
                title: "Shell Convoy Captain",
                species_label: "Aqualish",
                species: SpeciesKind::Aqualish,
                is_leader: true,
                aura: CrewAura::CrimsonGuilty,
                good_evil: 11,
                spoken_alibi: "We are licensed IGBC haulers! You have no jurisdiction over Nar Shaddaa orbit!",
                force_sight_truth: "Cold murderous spite -- ordered two refugee freighters vented to steal their docking codes.",
                visas_insight: "He remembers the screams from the airlocks with pride, not regret.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: lp,
                hp: 135.0,
                max_hp: 135.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 1,
                name: "Rax Korr",
                title: "Exchange Boarding Enforcer",
                species_label: "Weequay",
                species: SpeciesKind::Weequay,
                is_leader: false,
                aura: CrewAura::CrimsonGuilty,
                good_evil: 14,
                spoken_alibi: "Just security detail, Jedi. Nobody gets paid to ask questions on the Smuggler's Moon.",
                force_sight_truth: "Burning crimson malice -- led the dockside massacre that silenced Auditor Sol's partner.",
                visas_insight: "His hand twitches toward a vibro-shiv taped inside his left boot.",
                atton_warning: Some("Atton: Watch the Weequay -- he has a boot-blade ready if you turn your back."),
                verdict: CrewVerdict::Undecided,
                position: c[0],
                hp: 105.0,
                max_hp: 105.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 2,
                name: "Syla Vane",
                title: "Turret & Sabotage Officer",
                species_label: "Twi'lek",
                species: SpeciesKind::Twilek,
                is_leader: false,
                aura: CrewAura::CrimsonGuilty,
                good_evil: 17,
                spoken_alibi: "I only calibrate shield harmonics! Vorko locks the gun triggers from the bridge!",
                force_sight_truth: "Sharp deceptive crimson -- planted thermal charges inside refugee med-crates to frame rivals.",
                visas_insight: "Every word she speaks is rehearsed; she enjoys the chaos she sells.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[1],
                hp: 95.0,
                max_hp: 95.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 3,
                name: "Pello Dax",
                title: "IGBC Ledger Clerk",
                species_label: "Duros",
                species: SpeciesKind::Duros,
                is_leader: false,
                aura: CrewAura::GreyAccomplice,
                good_evil: 49,
                spoken_alibi: "Fine -- I cooked the transponder books for a 10% cut! I never touched a blaster in my life.",
                force_sight_truth: "Muted smoke-grey anxiety -- telling the truth. Complicit in fraud, never spilled blood.",
                visas_insight: "He hid an unencrypted backup datacard inside his collar to bargain for leniency.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[2],
                hp: 75.0,
                max_hp: 75.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 4,
                name: "Mira-Ten",
                title: "Press-Ganged Cargo Tech",
                species_label: "Rodian",
                species: SpeciesKind::Rodian,
                is_leader: false,
                aura: CrewAura::BlueInnocent,
                good_evil: 83,
                spoken_alibi: "The Exchange seized my family's berth in the Refugee Quad! They forced me aboard at gunpoint!",
                force_sight_truth: "Clear pale-blue innocence -- intentionally jammed the port missile feed during your approach.",
                visas_insight: "Only fear and quiet hope for her family's survival live in her mind.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[3],
                hp: 65.0,
                max_hp: 65.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 5,
                name: "Orin Kess",
                title: "Indentured Deckhand",
                species_label: "Human",
                species: SpeciesKind::Human,
                is_leader: false,
                aura: CrewAura::BlueInnocent,
                good_evil: 88,
                spoken_alibi: "Please -- I was hired to unload grain on Pylon 3 and woke up locked in this hold!",
                force_sight_truth: "Pure pale-blue honesty -- an abducted dockworker with zero part in Exchange crimes.",
                visas_insight: "He shielded the Rodian technician when Vorko beat the loaders yesterday.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[4],
                hp: 65.0,
                max_hp: 65.0,
                alive: true,
            },
        ],
        StarfighterMission::NalHuttaYachtHeist => vec![
            PirateCrewMember {
                slot: 0,
                name: "Capt. Sssk-Mor",
                title: "Hutt Fuel Tender Captain",
                species_label: "Trandoshan",
                species: SpeciesKind::Trandoshan,
                is_leader: true,
                aura: CrewAura::CrimsonGuilty,
                good_evil: 9,
                spoken_alibi: "Hsssk! Grakkus owns this fuel run! Take one bearer-bond and the Cartel hunts you forever!",
                force_sight_truth: "Jagged predatory crimson -- executed three Republic fuel-inspectors to corner Telos supply.",
                visas_insight: "He counts kills as Jagannath points; mercy will only make him strike again.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: lp,
                hp: 140.0,
                max_hp: 140.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 1,
                name: "Krallik",
                title: "Cartel Heavy Gunner",
                species_label: "Nikto",
                species: SpeciesKind::Nikto,
                is_leader: false,
                aura: CrewAura::CrimsonGuilty,
                good_evil: 13,
                spoken_alibi: "Just guarding Grakkus's fuel tanks, Jedi. Nothing personal.",
                force_sight_truth: "Violent scarlet rage -- torched a disabled Telos tanker crew in their escape pods.",
                visas_insight: "He is palming a compact concussion charge behind his belt buckle.",
                atton_warning: Some("Atton: The Nikto gunner has a thumb-detonator tucked against his hip."),
                verdict: CrewVerdict::Undecided,
                position: c[0],
                hp: 110.0,
                max_hp: 110.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 2,
                name: "Zessa Orr",
                title: "Vault Security Chief",
                species_label: "Devaronian",
                species: SpeciesKind::Devaronian,
                is_leader: false,
                aura: CrewAura::CrimsonGuilty,
                good_evil: 16,
                spoken_alibi: "I merely sign manifest seals. Talk to Grakkus if you dislike Hutt prices.",
                force_sight_truth: "Venomous crimson cruelty -- tortured debtors inside the aft fuel locker for amusement.",
                visas_insight: "She is already planning which hostages to space the moment you leave.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[1],
                hp: 95.0,
                max_hp: 95.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 3,
                name: "Vornik",
                title: "Hutt Fuel Broker",
                species_label: "Kubaz",
                species: SpeciesKind::Kubaz,
                is_leader: false,
                aura: CrewAura::GreyAccomplice,
                good_evil: 47,
                spoken_alibi: "I am a commodities broker! Yes, I rigged the Nal Hutta tariff auctions, not murders!",
                force_sight_truth: "Smoke-grey self-interest -- honest about financial collusion, innocent of blood.",
                visas_insight: "He knows every Cartel tariff cipher needed to break Grakkus's monopoly.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[2],
                hp: 75.0,
                max_hp: 75.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 4,
                name: "Talia Ren",
                title: "Indentured Fuel Tech",
                species_label: "Human",
                species: SpeciesKind::Human,
                is_leader: false,
                aura: CrewAura::BlueInnocent,
                good_evil: 84,
                spoken_alibi: "Grakkus bought my indenture contract on Nal Hutta! I loosened the belly vault clamps for you!",
                force_sight_truth: "Radiant pale-blue sincerity -- risked her life weakening the yacht's vault locks.",
                visas_insight: "Her courage shines bright even inside this rusted cage.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[3],
                hp: 65.0,
                max_hp: 65.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 5,
                name: "Nolo-Besh",
                title: "Captive Hydro-Engineer",
                species_label: "Ithorian",
                species: SpeciesKind::Ithorian,
                is_leader: false,
                aura: CrewAura::BlueInnocent,
                good_evil: 91,
                spoken_alibi: "I was taken from a Telos fuel depot to maintain these stolen pumps. Please spare us.",
                force_sight_truth: "Serene pale-blue aura -- peaceful captive carrying repair logs for Telos Citadel.",
                visas_insight: "No deception, no malice -- only gratitude that rescue finally came.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[4],
                hp: 65.0,
                max_hp: 65.0,
                alive: true,
            },
        ],
        _ => vec![
            PirateCrewMember {
                slot: 0,
                name: "Capt. Skarrk Vess",
                title: "Pirate Captain",
                species_label: "Trandoshan",
                species: SpeciesKind::Trandoshan,
                is_leader: true,
                aura: CrewAura::CrimsonGuilty,
                good_evil: 10,
                spoken_alibi: "Hsssk... I am just a contracted freight runner hauling ore. My guns are slag -- take two crates and go.",
                force_sight_truth: "GUILTY (Capital Murder & Piracy). Cold predatory glee -- ordered a TSF customs cutter vented into vacuum and shot two Restoration med-techs himself.",
                visas_insight: "He wears deceit like armor; he is waiting for your guard to drop so he can kill the witnesses.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: lp,
                hp: 145.0,
                max_hp: 145.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 1,
                name: "Gorrak \"Tusk\" Bral",
                title: "Chief Gunner",
                species_label: "Aqualish",
                species: SpeciesKind::Aqualish,
                is_leader: false,
                aura: CrewAura::CrimsonGuilty,
                good_evil: 12,
                spoken_alibi: "I only followed turret telemetry! A gunner shoots the targets his captain paints!",
                force_sight_truth: "GUILTY (Mass Murder). Burns scarlet -- deliberately fired concussion salvos into a civilian Telos shuttle and is palming a concealed holdout disruptor.",
                visas_insight: "Bloodlust coils behind his eyes; his fingers are inches from a hidden disruptor.",
                atton_warning: Some("Atton: Watch the Aqualish on the left -- his thumb is hovering over a holdout disruptor under his belt!"),
                verdict: CrewVerdict::Undecided,
                position: c[0],
                hp: 115.0,
                max_hp: 115.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 2,
                name: "Vexla Ryn",
                title: "Quartermaster / Chemist",
                species_label: "Twi'lek",
                species: SpeciesKind::Twilek,
                is_leader: false,
                aura: CrewAura::CrimsonGuilty,
                good_evil: 18,
                spoken_alibi: "Please, I am only the ship's medic! I patch up deckhands after bad landings!",
                force_sight_truth: "GUILTY (Lethal Sabotage). Venomous malice -- she laced Telos Restoration kolto crates with lethal nerve-spice analogs to bleed Citadel clinics dry.",
                visas_insight: "A venomous lie. She feels zero remorse for the colonists poisoned by her crates.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[1],
                hp: 95.0,
                max_hp: 95.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 3,
                name: "Tarnis Krell",
                title: "Astrogator / Slicer",
                species_label: "Duros",
                species: SpeciesKind::Duros,
                is_leader: false,
                aura: CrewAura::GreyAccomplice,
                good_evil: 48,
                spoken_alibi: "I will not lie to a Jedi -- I forged Exchange transponder keys for a 12% cut. I never killed anyone, and I copied their shell accounts for TSF!",
                force_sight_truth: "NON-VIOLENT ACCOMPLICE. Anxious honesty -- greedy, not murderous; truly holds Exchange shell-account keys to bargain with TSF.",
                visas_insight: "Smoke-grey greed, yet no murder stains him. TSF investigators can use his testimony.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[2],
                hp: 75.0,
                max_hp: 75.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 4,
                name: "Jekka Noll",
                title: "Press-Ganged Mechanic",
                species_label: "Human",
                species: SpeciesKind::Human,
                is_leader: false,
                aura: CrewAura::BlueInnocent,
                good_evil: 82,
                spoken_alibi: "They grabbed me off Nar Shaddaa's Refugee Quad over my brother's med-debt! I cracked the port turret coolant line during the fight so you could disable us!",
                force_sight_truth: "INNOCENT (Coerced Debt-Laborer). Shines clear pale-blue -- she really sabotaged Iron Ledger's port turret coolant during the dogfight to help you.",
                visas_insight: "Pure pale light. She risked execution by Skarrk just to give your ship an opening.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[3],
                hp: 65.0,
                max_hp: 65.0,
                alive: true,
            },
            PirateCrewMember {
                slot: 5,
                name: "Boro-Lin",
                title: "Captive Hydroponics Loader",
                species_label: "Ithorian",
                species: SpeciesKind::Ithorian,
                is_leader: false,
                aura: CrewAura::BlueInnocent,
                good_evil: 90,
                spoken_alibi: "Skarrk took me from an Ithorian Restoration barge after I saw him shoot the TSF customs inspector. I hid the officer's shattered badge in my boot.",
                force_sight_truth: "INNOCENT (Abducted Witness). Radiates calm, fearful innocence -- carries the murdered TSF inspector's badge as proof.",
                visas_insight: "He trembles with grief for the fallen officer, carrying truth in silence.",
                atton_warning: None,
                verdict: CrewVerdict::Undecided,
                position: c[4],
                hp: 65.0,
                max_hp: 65.0,
                alive: true,
            },
        ],
    }
}

// =================================================================================================
// 6. Playable Boarding Module State Machine (`BoardingState`)
// =================================================================================================

pub struct BoardingState {
    pub mission: StarfighterMission,
    pub frigate_name: &'static str,
    pub manifest: BoardingLayoutManifest,
    pub phase: BoardingPhase,
    pub has_force_sight: bool,
    pub force_sight_active: bool,
    pub elapsed: f32,
    pub intro_timer: f32,

    // Vanilla KOTOR II Party Select (`partyselect_p.gui` layout or RPG pre-selected companions)
    pub party_cursor: usize,
    pub picked_party: Vec<CompanionId>,
    pub selected_party: [CompanionId; 2],
    pub skip_standalone_party_select: bool,

    // 3rd-person walkable ship module + companion follow formation
    pub player_pos: Vec3,
    pub player_yaw: f32,
    pub cam_yaw: f32,
    pub companion_positions: [Vec3; 2],
    pub flight_recorder_sliced: bool,
    pub door_open_amount: f32,
    pub door_opening: bool,
    pub walk_banner: Option<(String, f32)>,

    // Cargo bay shot-reverse-shot conversation & Force Sight lineup
    pub confront_node: ConfrontNode,
    pub dialogue_shot: DialogueCameraShot,
    pub reply_cursor: usize,
    pub crew: Vec<PirateCrewMember>,
    pub inspected_slot: usize,

    // Interactive tactical skirmish
    pub skirmish_lethal: bool,
    pub skirmish_timer: f32,
    pub skirmish_player_hp: f32,
    pub skirmish_player_max_hp: f32,
    pub skirmish_attack_cd: f32,
    pub skirmish_enemy_cd: f32,
    pub skirmish_wave_flash: f32,
    skirmish_bolts: Vec<SkirmishBolt>,

    // Final outcome & exit flag
    outcome_result: Option<BoardingResult>,
    finished: bool,

    // Loaded Cycles PBR interior, blast-door & character texture map
    interior_model: Option<BakedTexturedModel>,
    blast_door_model: Option<BakedTexturedModel>,
    interior_textures: HashMap<String, RawTex>,
    use_character_glbs: bool,
}

impl BoardingState {
    pub fn load_manifest_or_default() -> BoardingLayoutManifest {
        for fname in ["layout_manifest.json", "pirate_freighter_manifest.json"] {
            if let Some(path) = find_interior_file(fname)
                && let Ok(text) = fs::read_to_string(&path)
                && let Some(parsed) = BoardingLayoutManifest::from_json_str(&text)
            {
                return parsed;
            }
        }
        BoardingLayoutManifest::default()
    }

    pub fn new(mission: StarfighterMission, has_force_sight: bool) -> Self {
        let preselected = crate::space_quests::take_arcade_preselected_party();
        Self::new_with_party(mission, has_force_sight, preselected)
    }

    /// Launches the boarding module with optional pre-selected companions from vanilla KOTOR II's
    /// `gui_party::PartySelection` screen (skipping the standalone picker when `Some`).
    pub fn new_with_party(
        mission: StarfighterMission,
        has_force_sight: bool,
        preselected: Option<[CompanionId; 2]>,
    ) -> Self {
        let manifest = Self::load_manifest_or_default();
        let (interior_model, mut interior_textures) = match load_freighter_interior_glb(&manifest.glb_file) {
            Some((m, t)) => (Some(m), t),
            None => (None, HashMap::new()),
        };
        let blast_door_model = manifest
            .blast_door_glb
            .as_deref()
            .and_then(find_interior_file)
            .and_then(|p| load_glb_model_from_path(&p, "blastdoor"))
            .map(|(m, t)| {
                interior_textures.extend(t);
                m
            });
        // Merge all sculpted 3D character PBR textures into `interior_textures` so `GpuBoardingCache` uploads them once!
        let char_lib = SpaceCharacterLib::global();
        for (k, v) in &char_lib.textures {
            interior_textures.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Self::new_with_assets(
            mission,
            has_force_sight,
            preselected,
            manifest,
            interior_model,
            blast_door_model,
            interior_textures,
            true,
        )
    }

    /// Lightweight constructor for headless unit tests (skips disk GLB scan).
    #[cfg(test)]
    pub(crate) fn new_headless(mission: StarfighterMission, has_force_sight: bool) -> Self {
        let manifest = BoardingLayoutManifest::default();
        Self::new_with_assets(mission, has_force_sight, None, manifest, None, None, HashMap::new(), false)
    }

    #[allow(clippy::too_many_arguments)]
    fn new_with_assets(
        mission: StarfighterMission,
        has_force_sight: bool,
        preselected: Option<[CompanionId; 2]>,
        manifest: BoardingLayoutManifest,
        interior_model: Option<BakedTexturedModel>,
        blast_door_model: Option<BakedTexturedModel>,
        interior_textures: HashMap<String, RawTex>,
        use_character_glbs: bool,
    ) -> Self {
        let crew = build_crew_cast(mission, &manifest);
        let spawn = Vec3::from_array(manifest.player_spawn_pos);
        let default_pair = preselected.unwrap_or([CompanionId::Atton, CompanionId::Hk47]);
        let comp_spawn = [
            Vec3::from_array(manifest.party_spawn_positions[0]),
            Vec3::from_array(manifest.party_spawn_positions[1]),
        ];
        Self {
            mission,
            frigate_name: freighter_name_for(mission),
            manifest,
            phase: BoardingPhase::UmbilicalBreachIntro,
            has_force_sight,
            force_sight_active: false,
            elapsed: 0.0,
            intro_timer: 0.0,
            party_cursor: 0,
            picked_party: vec![default_pair[0], default_pair[1]],
            selected_party: default_pair,
            skip_standalone_party_select: preselected.is_some(),
            player_pos: spawn,
            player_yaw: 0.0,
            cam_yaw: 0.0,
            companion_positions: comp_spawn,
            flight_recorder_sliced: false,
            door_open_amount: 0.0,
            door_opening: false,
            walk_banner: None,
            confront_node: ConfrontNode::Entry,
            dialogue_shot: DialogueCameraShot::LeaderCloseup,
            reply_cursor: 0,
            crew,
            inspected_slot: 0,
            skirmish_lethal: true,
            skirmish_timer: 0.0,
            skirmish_player_hp: 160.0,
            skirmish_player_max_hp: 160.0,
            skirmish_attack_cd: 0.0,
            skirmish_enemy_cd: 0.45,
            skirmish_wave_flash: 0.0,
            skirmish_bolts: Vec::new(),
            outcome_result: None,
            finished: false,
            interior_model,
            blast_door_model,
            interior_textures,
            use_character_glbs,
        }
    }

    pub fn has_loaded_glb(&self) -> bool {
        self.interior_model.is_some()
    }

    #[allow(dead_code)]
    pub(crate) fn interior_model(&self) -> Option<&BakedTexturedModel> {
        self.interior_model.as_ref()
    }

    #[allow(dead_code)]
    pub(crate) fn interior_textures(&self) -> &HashMap<String, RawTex> {
        &self.interior_textures
    }

    pub fn has_companion(&self, id: CompanionId) -> bool {
        self.selected_party[0] == id || self.selected_party[1] == id
    }

    pub fn toggle_companion(&mut self, id: CompanionId) -> bool {
        if let Some(pos) = self.picked_party.iter().position(|&c| c == id) {
            self.picked_party.remove(pos);
            return false;
        }
        if self.picked_party.len() >= 2 {
            self.picked_party.remove(0);
        }
        self.picked_party.push(id);
        true
    }

    pub fn clear_party_selection(&mut self) {
        self.picked_party.clear();
    }

    pub fn confirm_party(&mut self) -> bool {
        if self.picked_party.len() != 2 {
            return false;
        }
        self.selected_party = [self.picked_party[0], self.picked_party[1]];
        self.enter_walkable_cockpit();
        true
    }

    fn enter_walkable_cockpit(&mut self) {
        self.phase = BoardingPhase::CockpitWalk;
        // Start Exile + 2 companions cleanly on the soot-stained cockpit deck facing aft (+Z)
        // toward the scorched flight recorder console and armored blast door, with 2.55m of open
        // cockpit aisle behind them for true 3rd-person over-the-shoulder KOTOR II framing!
        let ideal_z = self.manifest.cockpit_door_pos[2] - 1.95;
        let ideal = Vec3::new(0.0, self.manifest.player_spawn_pos[1], ideal_z);
        self.player_pos = self.manifest.clamp_walk_pos(ideal, ideal, true);
        self.player_yaw = 0.16;
        self.cam_yaw = 0.16;
        self.companion_positions = [
            self.manifest.clamp_walk_pos(
                self.player_pos,
                self.player_pos + Vec3::new(-1.18, 0.0, -0.45),
                true,
            ),
            self.manifest.clamp_walk_pos(
                self.player_pos,
                self.player_pos + Vec3::new(1.12, 0.0, -0.30),
                true,
            ),
        ];
        let msg = if self.has_companion(CompanionId::Hk47) {
            play_hk47(Hk47Cue::BoardingBreach);
            format!("HK-47: {}", subtitle_for(Hk47Cue::BoardingBreach))
        } else if self.has_companion(CompanionId::T3M4) {
            "T3-M4: Bweep-dwoo! (Cockpit flight recorder detected -- press [R] to slice!)".to_string()
        } else if self.has_companion(CompanionId::BaoDur) {
            "Bao-Dur: Umbilical sealed. Walk aft through the cargo blast door when ready, General.".to_string()
        } else {
            "Cockpit secured. Walk aft [WASD] through the blast door into the Cargo Bay, or press [R] to slice logs.".to_string()
        };
        self.walk_banner = Some((msg, 6.0));
    }

    fn advance_from_intro(&mut self) {
        if self.skip_standalone_party_select {
            self.enter_walkable_cockpit();
        } else {
            self.phase = BoardingPhase::PartySelect;
        }
    }

    pub fn toggle_force_sight(&mut self) {
        if !self.has_force_sight {
            return;
        }
        self.force_sight_active = !self.force_sight_active;
        if self.force_sight_active && self.phase == BoardingPhase::CargoBayConfrontation {
            self.phase = BoardingPhase::ForceSightLineup;
            self.inspected_slot = 0;
            if self.has_companion(CompanionId::Hk47) {
                play_hk47(Hk47Cue::ForceSightCrimson);
            }
        }
    }

    pub fn set_crew_verdict(&mut self, slot: usize, verdict: CrewVerdict) {
        if let Some(member) = self.crew.get_mut(slot) {
            member.verdict = verdict;
        }
    }

    pub fn apply_lawgiver_preset(&mut self) {
        for member in &mut self.crew {
            member.verdict = match member.aura {
                CrewAura::CrimsonGuilty => CrewVerdict::Execute,
                CrewAura::GreyAccomplice => CrewVerdict::DetainForTsf,
                CrewAura::BlueInnocent => CrewVerdict::ReleaseInnocent,
            };
        }
    }

    pub fn apply_merciful_preset(&mut self) {
        for member in &mut self.crew {
            member.verdict = match member.aura {
                CrewAura::CrimsonGuilty | CrewAura::GreyAccomplice => CrewVerdict::DetainForTsf,
                CrewAura::BlueInnocent => CrewVerdict::ReleaseInnocent,
            };
        }
    }

    pub fn commit_lineup_judgment(&mut self) -> Option<BoardingOutcome> {
        for member in &mut self.crew {
            if member.verdict == CrewVerdict::Undecided {
                member.verdict = match member.aura {
                    CrewAura::BlueInnocent => CrewVerdict::ReleaseInnocent,
                    _ => CrewVerdict::DetainForTsf,
                };
            }
        }
        let mut kills_guilty = 0u8;
        let mut kills_innocent = 0u8;
        let mut kills_grey = 0u8;
        let mut detained = 0u8;
        let mut released = 0u8;
        let mut guilty_released = 0u8;

        for member in &mut self.crew {
            match member.verdict {
                CrewVerdict::Execute => {
                    member.alive = false;
                    member.hp = 0.0;
                    match member.aura {
                        CrewAura::CrimsonGuilty => kills_guilty += 1,
                        CrewAura::GreyAccomplice => kills_grey += 1,
                        CrewAura::BlueInnocent => kills_innocent += 1,
                    }
                }
                CrewVerdict::DetainForTsf | CrewVerdict::Undecided => {
                    detained += 1;
                }
                CrewVerdict::ReleaseInnocent => {
                    released += 1;
                    if member.aura == CrewAura::CrimsonGuilty {
                        guilty_released += 1;
                    }
                }
            }
        }

        let outcome = if kills_innocent > 0 || kills_grey > 0 {
            BoardingOutcome::ForceSightFlawed
        } else if kills_guilty == 3 && guilty_released == 0 {
            BoardingOutcome::ForceSightLawgiver
        } else if kills_guilty == 0 && guilty_released == 0 {
            BoardingOutcome::ForceSightMerciful
        } else if kills_guilty >= 1 && guilty_released == 0 {
            BoardingOutcome::ForceSightLawgiver
        } else {
            BoardingOutcome::ForceSightFlawed
        };

        self.finalize_outcome(outcome, kills_guilty, kills_innocent, detained, released);
        Some(outcome)
    }

    pub fn slice_cockpit_flight_recorder(&mut self) -> bool {
        if self.flight_recorder_sliced {
            return false;
        }
        self.flight_recorder_sliced = true;
        let note = if self.has_companion(CompanionId::T3M4) {
            "T3-M4 decrypted full Exchange kill telemetry (+500 CR bonus + proof of piracy)!".to_string()
        } else if self.has_companion(CompanionId::BaoDur) {
            "Bao-Dur bypassed the burnt nav-bus -- TSF murder transponder logs recovered!".to_string()
        } else {
            "Flight recorder cracked: 3 Republic hulls logged as 'terminated' by this freighter!".to_string()
        };
        self.walk_banner = Some((note, 5.0));
        true
    }

    /// Slides the aft cargo blast door open (allowing the player to walk into the cargo bay) OR
    /// transitions immediately into the Cargo Bay Confrontation.
    pub fn breach_cargo_bay_door(&mut self) {
        if self.phase != BoardingPhase::CockpitWalk {
            return;
        }
        self.door_opening = true;
        self.door_open_amount = 1.0;
        self.enter_cargo_confrontation();
    }

    fn enter_cargo_confrontation(&mut self) {
        self.phase = BoardingPhase::CargoBayConfrontation;
        self.confront_node = ConfrontNode::Entry;
        self.dialogue_shot = DialogueCameraShot::LeaderCloseup;
        self.reply_cursor = 0;
        self.player_pos = Vec3::from_array(self.manifest.cargo_entry_player_pos);
        self.companion_positions = [
            Vec3::from_array(self.manifest.cargo_entry_party_positions[0]),
            Vec3::from_array(self.manifest.cargo_entry_party_positions[1]),
        ];
        if self.has_companion(CompanionId::Hk47) {
            play_hk47(Hk47Cue::BoardingCaptainMock);
        }
    }

    pub fn current_dialogue_speaker(&self) -> &'static str {
        self.crew.first().map_or("Pirate Captain", |c| c.name)
    }

    pub fn current_dialogue_text(&self) -> String {
        let cap = self.crew.first().map_or("Captain", |c| c.name);
        match self.confront_node {
            ConfrontNode::Entry => match self.mission {
                StarfighterMission::NarShaddaaConvoy => format!(
                    "({cap} sneers through twitching tusks as oil-smoke curls across the rusted bay.) \"An umbilical straight into my cockpit hatch! Bold stunt for Nar Shaddaa orbit. Take two bearer-crates and unclamp before the Exchange burns your hull.\""
                ),
                StarfighterMission::NalHuttaYachtHeist => format!(
                    "({cap} hisses low, scaled claws gripping a heavy carbine under blinking amber beacons.) \"Hsssk! Grakkus's fuel tender is off limits! Take a token bribe and leave before Cartel cruisers sweep this lane.\""
                ),
                _ => format!(
                    "({cap} racks his heavy scatter-blaster with a dry reptilian rasp as soot drifts from scorched overhead vents.) \"Hsssk... A flexible umbilical straight through my cockpit airlock. Bold boarding work, Jedi -- or mercenary. My guns are slag and my drives are cold. Name your price, take two crates of ore, and unclamp before the Exchange notices we are late.\""
                ),
            },
            ConfrontNode::ConfrontLie => format!(
                "({cap} snarls, tail slapping a rusted Exchange crate.) \"Hsssk! Those transponder pings are stale salvage ghosts! If someone on this deck shot a customs officer, blame my gunners -- not me!\""
            ),
            ConfrontNode::ArrestCheck => {
                "\"Arrest? In a TSF brig? Hsssk -- the Exchange pays better for dead witnesses than jailed ones, Jedi. Why should I hand my claws over to Citadel cuffs?\"".to_string()
            }
            ConfrontNode::SlaughterConfirm => {
                "\"Hsssk! A Jedi with a butcher's eyes! Gun decks are dead, boys -- grab the scatter-blasters and bleed them on the crates!\"".to_string()
            }
        }
    }

    pub fn companion_interjection(&self) -> Option<String> {
        if self.phase == BoardingPhase::CargoBayConfrontation && self.confront_node == ConfrontNode::Entry {
            if self.has_companion(CompanionId::Hk47) {
                return Some(format!("HK-47: {}", subtitle_for(Hk47Cue::BoardingCaptainMock)));
            }
            if self.has_companion(CompanionId::Atton) {
                if let Some(w) = self.crew.get(1).and_then(|c| c.atton_warning) {
                    return Some(w.to_string());
                }
            }
            if self.has_companion(CompanionId::T3M4) {
                return Some(
                    "T3-M4: Dwooo-bweep! (Cockpit logs decrypted: three Republic hulls logged as 'terminated' on this ship's flight recorder.)".to_string(),
                );
            }
            if self.has_companion(CompanionId::Kreia) {
                return Some(
                    "Kreia: Look past the pirate's bargain. Fear and blood-guilt do not smell the same on every soul in this hold.".to_string(),
                );
            }
            if self.has_companion(CompanionId::Visas) {
                return Some(
                    "Visas: Look through the Force, my friend. Three minds here drip with murder; two cry out in fear.".to_string(),
                );
            }
            if self.has_companion(CompanionId::G0T0) {
                return Some(
                    "G0-T0: Scanning cargo manifests. Two sealed Republic bearer-crates sit behind the starboard stanchion -- +450 CR recovery logged.".to_string(),
                );
            }
        }
        None
    }

    pub fn current_dialogue_replies(&self) -> Vec<BoardingDialogueReply> {
        match self.confront_node {
            ConfrontNode::Entry => {
                let mut r = Vec::with_capacity(4);
                if self.has_force_sight {
                    r.push(BoardingDialogueReply {
                        label: "Line your crew up across the deck. Every one of you. The Force will tell me who spilled blood.".to_string(),
                        tag: "[FORCE SIGHT]",
                        action: DialogueAction::EnterForceSightLineup,
                    });
                }
                r.push(BoardingDialogueReply {
                    label: "Drop your weapons. You and your crew are under arrest under Telos Security Force authority.".to_string(),
                    tag: "[LIGHT / TSF WARRANT]",
                    action: DialogueAction::GoArrestCheck,
                });
                r.push(BoardingDialogueReply {
                    label: "I do not take prisoners, and I am not leaving with two crates. Kill them all and strip the hold.".to_string(),
                    tag: "[DARK SIDE]",
                    action: DialogueAction::GoSlaughterConfirm,
                });
                let log_hint = if self.flight_recorder_sliced {
                    "[EVIDENCE] I sliced your cockpit flight recorder -- explain the TSF customs ship you vented."
                } else {
                    "Before I decide anything -- explain the TSF customs transponder ping coming from your own cockpit log."
                };
                r.push(BoardingDialogueReply {
                    label: log_hint.to_string(),
                    tag: "[INVESTIGATE]",
                    action: DialogueAction::GoConfrontLie,
                });
                r
            }
            ConfrontNode::ConfrontLie => {
                let mut r = Vec::with_capacity(3);
                if self.has_force_sight {
                    r.push(BoardingDialogueReply {
                        label: "Then line everyone up right now. Let the Force expose the murderers.".to_string(),
                        tag: "[FORCE SIGHT]",
                        action: DialogueAction::EnterForceSightLineup,
                    });
                }
                r.push(BoardingDialogueReply {
                    label: "Your own crew is terrified of you. Lay down arms and surrender to TSF custody.".to_string(),
                    tag: "[PERSUADE / ARREST]",
                    action: DialogueAction::PersuadeSurrender,
                });
                r.push(BoardingDialogueReply {
                    label: "Enough excuses. Wipe the hold clean and take everything.".to_string(),
                    tag: "[DARK SIDE]",
                    action: DialogueAction::GoSlaughterConfirm,
                });
                r
            }
            ConfrontNode::ArrestCheck => {
                let has_boost = self.has_companion(CompanionId::Kreia)
                    || self.has_companion(CompanionId::Mandalore)
                    || self.has_companion(CompanionId::Handmaiden)
                    || self.has_companion(CompanionId::Disciple)
                    || self.flight_recorder_sliced;
                let persuade_tag = if self.has_companion(CompanionId::Mandalore) {
                    "[MANDALORE INTIMIDATE]"
                } else if self.has_companion(CompanionId::Kreia) {
                    "[FORCE PERSUADE]"
                } else if has_boost {
                    "[PERSUADE BONUS]"
                } else {
                    "[PERSUADE]"
                };
                let mut r = vec![BoardingDialogueReply {
                    label: "Your escorts are ash, your hull is ours, and half your crew will not die for you. Stand down and live to see trial.".to_string(),
                    tag: persuade_tag,
                    action: DialogueAction::PersuadeSurrender,
                }];
                if self.has_force_sight {
                    r.push(BoardingDialogueReply {
                        label: "Then step aside and let me separate the killers from the hostages myself.".to_string(),
                        tag: "[FORCE SIGHT]",
                        action: DialogueAction::EnterForceSightLineup,
                    });
                }
                r.push(BoardingDialogueReply {
                    label: "Fine. We disarm you the hard way -- stun settings, take the survivors alive.".to_string(),
                    tag: "[NON-LETHAL COMBAT]",
                    action: DialogueAction::StartStunSkirmish,
                });
                r
            }
            ConfrontNode::SlaughterConfirm => vec![
                BoardingDialogueReply {
                    label: "Draw weapons! Leave no one standing and loot the cargo vault!".to_string(),
                    tag: "[COMBAT - SLAUGHTER]",
                    action: DialogueAction::StartLethalSkirmish,
                },
                BoardingDialogueReply {
                    label: "Hold fire -- line them up under Force Sight instead.".to_string(),
                    tag: "[FORCE SIGHT]",
                    action: DialogueAction::EnterForceSightLineup,
                },
            ],
        }
    }

    pub fn choose_dialogue_reply(&mut self, index: usize) {
        if self.phase != BoardingPhase::CargoBayConfrontation {
            return;
        }
        let replies = self.current_dialogue_replies();
        let Some(chosen) = replies.get(index) else {
            return;
        };
        match chosen.action {
            DialogueAction::EnterForceSightLineup => {
                if self.has_force_sight {
                    self.force_sight_active = true;
                    self.phase = BoardingPhase::ForceSightLineup;
                    self.inspected_slot = 0;
                    if self.has_companion(CompanionId::Hk47) {
                        play_hk47(Hk47Cue::ForceSightCrimson);
                    }
                }
            }
            DialogueAction::GoArrestCheck => {
                self.confront_node = ConfrontNode::ArrestCheck;
                self.dialogue_shot = DialogueCameraShot::LeaderCloseup;
                self.reply_cursor = 0;
            }
            DialogueAction::GoConfrontLie => {
                self.confront_node = ConfrontNode::ConfrontLie;
                self.dialogue_shot = DialogueCameraShot::ExileReverse;
                self.reply_cursor = 0;
            }
            DialogueAction::GoSlaughterConfirm => {
                self.confront_node = ConfrontNode::SlaughterConfirm;
                self.dialogue_shot = DialogueCameraShot::EstablishingWide;
                self.reply_cursor = 0;
            }
            DialogueAction::PersuadeSurrender => {
                for m in &mut self.crew {
                    m.verdict = match m.aura {
                        CrewAura::BlueInnocent => CrewVerdict::ReleaseInnocent,
                        _ => CrewVerdict::DetainForTsf,
                    };
                }
                self.finalize_outcome(BoardingOutcome::ArrestedAllForTsf, 0, 0, 4, 2);
            }
            DialogueAction::StartStunSkirmish => {
                self.begin_skirmish(false);
            }
            DialogueAction::StartLethalSkirmish => {
                self.begin_skirmish(true);
            }
        }
    }

    pub fn cycle_dialogue_shot(&mut self) {
        self.dialogue_shot = match self.dialogue_shot {
            DialogueCameraShot::LeaderCloseup => DialogueCameraShot::ExileReverse,
            DialogueCameraShot::ExileReverse => DialogueCameraShot::CompanionCloseup,
            DialogueCameraShot::CompanionCloseup => DialogueCameraShot::EstablishingWide,
            DialogueCameraShot::EstablishingWide => DialogueCameraShot::LeaderCloseup,
        };
    }

    fn begin_skirmish(&mut self, lethal: bool) {
        self.phase = BoardingPhase::BoardingSkirmish;
        self.force_sight_active = false;
        self.skirmish_lethal = lethal;
        if lethal && self.has_companion(CompanionId::Hk47) {
            play_hk47(Hk47Cue::BoardingSlaughter);
        }
        self.skirmish_timer = 0.0;
        let def_bonus = if self.has_companion(CompanionId::Handmaiden)
            || self.has_companion(CompanionId::Disciple)
        {
            35.0
        } else {
            0.0
        };
        self.skirmish_player_max_hp = 160.0 + def_bonus;
        self.skirmish_player_hp = self.skirmish_player_max_hp;
        self.skirmish_attack_cd = 0.0;
        self.skirmish_enemy_cd = 0.55;
        self.skirmish_bolts.clear();
        for m in &mut self.crew {
            m.alive = lethal || m.aura == CrewAura::CrimsonGuilty;
            m.hp = if m.alive { m.max_hp } else { 0.0 };
        }
    }

    pub fn skirmish_player_strike(&mut self, force_wave: bool) {
        if self.phase != BoardingPhase::BoardingSkirmish {
            return;
        }
        let dmg_mult = 1.0
            + if self.has_companion(CompanionId::Hk47) { 0.25 } else { 0.0 }
            + if self.has_companion(CompanionId::Mandalore) { 0.20 } else { 0.0 };
        if force_wave {
            self.skirmish_wave_flash = 0.65;
            for m in &mut self.crew {
                if m.alive {
                    m.hp = (m.hp - 58.0 * dmg_mult).max(0.0);
                    if m.hp <= 0.0 {
                        m.alive = false;
                    }
                }
            }
        } else if let Some(target) = self.crew.iter_mut().find(|m| m.alive) {
            let start = self.player_pos + Vec3::new(0.0, 1.35, 0.4);
            let dir = (target.position + Vec3::new(0.0, 1.25, 0.0) - start).normalize_or_zero();
            self.skirmish_bolts.push(SkirmishBolt {
                pos: start,
                vel: dir * 24.0,
                col: if self.skirmish_lethal { [1.0, 0.22, 0.18] } else { [0.24, 0.86, 1.0] },
                ttl: 0.45,
            });
            target.hp = (target.hp - 62.0 * dmg_mult).max(0.0);
            if target.hp <= 0.0 {
                target.alive = false;
            }
        }
        self.check_skirmish_victory();
    }

    fn check_skirmish_victory(&mut self) {
        if self.crew.iter().any(|m| m.alive) {
            return;
        }
        if self.skirmish_lethal {
            for m in &mut self.crew {
                m.verdict = CrewVerdict::Execute;
                m.alive = false;
            }
            self.finalize_outcome(BoardingOutcome::KilledAllAndLooted, 3, 2, 0, 0);
        } else {
            for m in &mut self.crew {
                m.alive = true;
                m.verdict = match m.aura {
                    CrewAura::BlueInnocent => CrewVerdict::ReleaseInnocent,
                    _ => CrewVerdict::DetainForTsf,
                };
            }
            self.finalize_outcome(BoardingOutcome::ArrestedAllForTsf, 0, 0, 4, 2);
        }
    }

    fn finalize_outcome(
        &mut self,
        outcome: BoardingOutcome,
        kills_guilty: u8,
        kills_innocent: u8,
        detained_count: u8,
        released_count: u8,
    ) {
        let mut comp_cr = 0i32;
        let mut comp_notes: Vec<String> = Vec::new();
        if self.has_companion(CompanionId::BaoDur) {
            comp_cr += 350;
            comp_notes.push("Bao-Dur salvaged +350 CR in military plating from the cargo crane.".to_string());
        }
        if self.has_companion(CompanionId::T3M4) && (self.flight_recorder_sliced || outcome != BoardingOutcome::KilledAllAndLooted) {
            comp_cr += 500;
            comp_notes.push("T3-M4 decrypted Exchange shell logs (+500 CR bounty ledger).".to_string());
        }
        if self.has_companion(CompanionId::G0T0) {
            comp_cr += 450;
            comp_notes.push("G0-T0 flagged two sealed Republic bearer-crates (+450 CR).".to_string());
        }
        if self.flight_recorder_sliced && !self.has_companion(CompanionId::T3M4) {
            comp_cr += 200;
            comp_notes.push("Cockpit flight recorder evidence recovered (+200 CR TSF bonus).".to_string());
        }

        let (base_cr, xp, ls, ds, undiv, econ, bonus_item) = match outcome {
            BoardingOutcome::ForceSightLawgiver => (
                2900,
                1500,
                0,
                0,
                1,
                (20, 20, -22, -4, 0),
                Some("Telos Magistrate's Focusing Lens"),
            ),
            BoardingOutcome::ForceSightMerciful => (
                2400,
                1200,
                14,
                0,
                0,
                (16, 18, -18, -4, 0),
                Some("TSF Commendation Medallion"),
            ),
            BoardingOutcome::ArrestedAllForTsf => (
                2400,
                1150,
                16,
                0,
                0,
                (16, 18, -18, -4, 0),
                Some("TSF Commendation Medallion"),
            ),
            BoardingOutcome::ForceSightFlawed => (1800, 800, 0, 12, 0, (4, 4, -10, 2, 0), None),
            BoardingOutcome::KilledAllAndLooted => (
                3800,
                1100,
                0,
                20,
                0,
                (-8, -8, -10, 8, 0),
                Some("Exchange Disruptor Carbine + Smuggler's Ion Capacitor"),
            ),
        };

        let mut lines = vec![
            format!("VESSEL BOARDED: {} ({})", self.frigate_name, self.mission.display_name()),
            format!(
                "PARTY: {} & {}",
                self.selected_party[0].display_name(),
                self.selected_party[1].display_name()
            ),
            format!(
                "VERDICTS: {} CULPABLE EXECUTED | {} INNOCENTS LOST | {} DETAINED | {} RELEASED",
                kills_guilty, kills_innocent, detained_count, released_count
            ),
            format!(
                "ECONOMY SHIFT: REP STABILITY {:+}% | REPUBLIC {:+} | EXCHANGE {:+} | HUTT {:+}",
                econ.0, econ.1, econ.2, econ.3
            ),
        ];
        if let Some(item) = bonus_item {
            lines.push(format!("RECOVERED GEAR: {item}"));
        }
        lines.extend(comp_notes);

        self.outcome_result = Some(BoardingResult {
            mission: self.mission,
            outcome,
            selected_party: self.selected_party,
            credits_delta: base_cr + comp_cr,
            xp_delta: xp,
            light_delta: ls,
            dark_delta: ds,
            undivided_points: undiv,
            econ_shift: econ,
            bonus_item,
            kills_guilty,
            kills_innocent,
            detained_count,
            released_count,
            summary_headline: outcome.headline().to_string(),
            summary_lines: lines,
        });
        if self.has_companion(CompanionId::Hk47) {
            match outcome {
                BoardingOutcome::KilledAllAndLooted | BoardingOutcome::ForceSightFlawed => {
                    play_hk47(Hk47Cue::BoardingSlaughter);
                }
                BoardingOutcome::ArrestedAllForTsf | BoardingOutcome::ForceSightMerciful => {
                    play_hk47(Hk47Cue::BoardingMercy);
                }
                BoardingOutcome::ForceSightLawgiver => {
                    if kills_guilty > 0 {
                        play_hk47(Hk47Cue::BoardingSlaughter);
                    } else {
                        play_hk47(Hk47Cue::BoardingMercy);
                    }
                }
            }
        }
        self.phase = BoardingPhase::ResolutionSummary;
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn result(&self) -> Option<&BoardingResult> {
        self.outcome_result.as_ref()
    }

    /// Jumps directly into any boarding phase/shot for `--screenshot` QA captures.
    pub fn setup_qa_shot(&mut self, mode: &str) {
        match mode.trim().to_ascii_lowercase().as_str() {
            "umbilical" | "intro" => {
                self.phase = BoardingPhase::UmbilicalBreachIntro;
                self.intro_timer = 1.1;
                self.force_sight_active = false;
            }
            "party" | "select" => {
                self.phase = BoardingPhase::PartySelect;
                self.party_cursor = 4; // Preview sculpted HK-47 in center 3D pedestal!
                self.force_sight_active = false;
            }
            "cockpit" | "walk" => {
                let _ = self.confirm_party();
                self.door_opening = false;
                self.door_open_amount = 0.0;
                self.force_sight_active = false;
            }
            "confront" | "dialogue" | "cargo" => {
                let _ = self.confirm_party();
                self.breach_cargo_bay_door();
                self.dialogue_shot = DialogueCameraShot::LeaderCloseup;
                self.force_sight_active = false;
            }
            "confront_wide" | "cargo_wide" => {
                let _ = self.confirm_party();
                self.breach_cargo_bay_door();
                self.dialogue_shot = DialogueCameraShot::EstablishingWide;
                self.force_sight_active = false;
            }
            "confront_reverse" | "exile" => {
                let _ = self.confirm_party();
                self.breach_cargo_bay_door();
                self.dialogue_shot = DialogueCameraShot::ExileReverse;
                self.force_sight_active = false;
            }
            "forcesight" | "sight" | "lineup" => {
                let _ = self.confirm_party();
                self.breach_cargo_bay_door();
                self.has_force_sight = true;
                self.force_sight_active = true;
                self.phase = BoardingPhase::ForceSightLineup;
                self.inspected_slot = 0;
                self.apply_lawgiver_preset();
            }
            "skirmish" | "combat" => {
                let _ = self.confirm_party();
                self.breach_cargo_bay_door();
                self.begin_skirmish(true);
                self.skirmish_player_strike(false);
            }
            "summary" | "done" => {
                let _ = self.confirm_party();
                self.breach_cargo_bay_door();
                self.has_force_sight = true;
                self.force_sight_active = true;
                self.phase = BoardingPhase::ForceSightLineup;
                self.apply_lawgiver_preset();
                let _ = self.commit_lineup_judgment();
            }
            _ => {
                let _ = self.confirm_party();
                self.breach_cargo_bay_door();
                self.has_force_sight = true;
                self.force_sight_active = true;
                self.phase = BoardingPhase::ForceSightLineup;
                self.inspected_slot = 0;
                self.apply_lawgiver_preset();
            }
        }
        stop_hk47();
    }

    pub fn step(&mut self, dt: f32, keys: &HashSet<KeyCode>) {
        let dt = dt.clamp(0.0, 0.05);
        self.elapsed += dt;
        if let Some((_, ref mut ttl)) = self.walk_banner {
            *ttl -= dt;
            if *ttl <= 0.0 {
                self.walk_banner = None;
            }
        }

        match self.phase {
            BoardingPhase::UmbilicalBreachIntro => {
                self.intro_timer += dt;
                if self.intro_timer >= 2.6 {
                    self.advance_from_intro();
                }
            }
            BoardingPhase::CockpitWalk => {
                // Smooth KOTOR II camera yaw orbit with Q / Z
                if keys.contains(&KeyCode::KeyQ) {
                    self.cam_yaw += 1.65 * dt;
                }
                if keys.contains(&KeyCode::KeyZ) {
                    self.cam_yaw -= 1.65 * dt;
                }
                let mut fwd_in = 0.0f32;
                let mut side_in = 0.0f32;
                if keys.contains(&KeyCode::KeyW) || keys.contains(&KeyCode::ArrowUp) {
                    fwd_in += 1.0;
                }
                if keys.contains(&KeyCode::KeyS) || keys.contains(&KeyCode::ArrowDown) {
                    fwd_in -= 1.0;
                }
                if keys.contains(&KeyCode::KeyA) || keys.contains(&KeyCode::ArrowLeft) {
                    side_in += 1.0;
                }
                if keys.contains(&KeyCode::KeyD) || keys.contains(&KeyCode::ArrowRight) {
                    side_in -= 1.0;
                }
                if fwd_in.abs() > 0.01 || side_in.abs() > 0.01 {
                    let fwd = Vec3::new(self.cam_yaw.sin(), 0.0, self.cam_yaw.cos());
                    let left = Vec3::new(self.cam_yaw.cos(), 0.0, -self.cam_yaw.sin());
                    let dir = (fwd * fwd_in + left * side_in).normalize_or_zero();
                    let cand = self.player_pos + dir * 4.4 * dt;
                    let door_locked = self.door_open_amount < 0.65;
                    self.player_pos = self.manifest.clamp_walk_pos(self.player_pos, cand, door_locked);
                    self.player_yaw = dir.x.atan2(dir.z);
                }

                // Auto-unseal aft blast door as player walks right up to it!
                let dist_to_door = (self.player_pos.z - self.manifest.cockpit_door_pos[2]).abs();
                if !self.door_opening && dist_to_door < 2.15 && self.player_pos.x.abs() < 2.1 {
                    self.door_opening = true;
                    self.walk_banner = Some((
                        "Aft cargo blast door unsealed! Walk into the Cargo Bay to confront the pirate leader!".to_string(),
                        4.5,
                    ));
                }
                if self.door_opening {
                    self.door_open_amount = (self.door_open_amount + dt * 1.9).min(1.0);
                }

                // Smooth KOTOR II companion follow formation behind the Exile!
                let back = Vec3::new(-self.player_yaw.sin(), 0.0, -self.player_yaw.cos());
                let right = Vec3::new(-self.player_yaw.cos(), 0.0, self.player_yaw.sin());
                let desired = [
                    self.player_pos + back * 1.35 - right * 0.85,
                    self.player_pos + back * 1.55 + right * 0.85,
                ];
                let door_locked = self.door_open_amount < 0.65;
                for i in 0..2 {
                    let cur = self.companion_positions[i];
                    let target = self.manifest.clamp_walk_pos(cur, desired[i], door_locked);
                    let delta = target - cur;
                    if delta.length() > 0.12 {
                        let step = delta.normalize() * (3.8 * dt).min(delta.length());
                        self.companion_positions[i] = self.manifest.clamp_walk_pos(cur, cur + step, door_locked);
                    }
                }

                // Walking physically past the airlock into the Cargo Bay triggers the KOTOR II confrontation!
                if self.door_open_amount >= 0.75 && self.player_pos.z >= self.manifest.cargo_bay_bounds.min[2] + 1.4 {
                    self.enter_cargo_confrontation();
                }
            }
            BoardingPhase::BoardingSkirmish => {
                self.skirmish_timer += dt;
                self.skirmish_attack_cd = (self.skirmish_attack_cd - dt).max(0.0);
                self.skirmish_enemy_cd -= dt;
                self.skirmish_wave_flash = (self.skirmish_wave_flash - dt).max(0.0);

                if self.skirmish_attack_cd <= 0.0 {
                    self.skirmish_attack_cd = 0.78;
                    if let Some(target) = self.crew.iter_mut().find(|m| m.alive) {
                        let comp_origin = self.companion_positions[0] + Vec3::new(0.0, 1.3, 0.2);
                        let dir = (target.position + Vec3::new(0.0, 1.2, 0.0) - comp_origin).normalize_or_zero();
                        self.skirmish_bolts.push(SkirmishBolt {
                            pos: comp_origin,
                            vel: dir * 22.0,
                            col: self.selected_party[0].accent_rgb(),
                            ttl: 0.42,
                        });
                        target.hp = (target.hp - 26.0).max(0.0);
                        if target.hp <= 0.0 {
                            target.alive = false;
                        }
                    }
                    self.check_skirmish_victory();
                }

                if self.skirmish_enemy_cd <= 0.0 && self.phase == BoardingPhase::BoardingSkirmish {
                    self.skirmish_enemy_cd = 0.92;
                    if let Some(shooter) = self.crew.iter().find(|m| m.alive) {
                        let start = shooter.position + Vec3::new(0.0, 1.25, -0.35);
                        let dir = (self.player_pos + Vec3::new(0.0, 1.25, 0.0) - start).normalize_or_zero();
                        self.skirmish_bolts.push(SkirmishBolt {
                            pos: start,
                            vel: dir * 20.0,
                            col: [1.0, 0.36, 0.14],
                            ttl: 0.45,
                        });
                        self.skirmish_player_hp = (self.skirmish_player_hp - 11.0).max(24.0);
                    }
                }

                for b in &mut self.skirmish_bolts {
                    b.pos += b.vel * dt;
                    b.ttl -= dt;
                }
                self.skirmish_bolts.retain(|b| b.ttl > 0.0);
            }
            _ => {}
        }
    }

    pub fn handle_key_pressed(&mut self, key: KeyCode) {
        match self.phase {
            BoardingPhase::UmbilicalBreachIntro => {
                if matches!(key, KeyCode::Enter | KeyCode::Space | KeyCode::Escape) {
                    self.advance_from_intro();
                }
            }
            BoardingPhase::PartySelect => match key {
                KeyCode::ArrowUp | KeyCode::KeyW => {
                    self.party_cursor = if self.party_cursor < 2 {
                        CompanionId::ALL.len() - (2 - self.party_cursor)
                    } else {
                        self.party_cursor - 2
                    };
                }
                KeyCode::ArrowDown | KeyCode::KeyS => {
                    self.party_cursor = (self.party_cursor + 2) % CompanionId::ALL.len();
                }
                KeyCode::ArrowLeft | KeyCode::KeyA => {
                    self.party_cursor = if self.party_cursor == 0 {
                        CompanionId::ALL.len() - 1
                    } else {
                        self.party_cursor - 1
                    };
                }
                KeyCode::ArrowRight | KeyCode::KeyD => {
                    self.party_cursor = (self.party_cursor + 1) % CompanionId::ALL.len();
                }
                KeyCode::Space | KeyCode::KeyE => {
                    let id = CompanionId::ALL[self.party_cursor];
                    self.toggle_companion(id);
                }
                KeyCode::KeyC => self.clear_party_selection(),
                KeyCode::Digit1 => { self.party_cursor = 0; self.toggle_companion(CompanionId::ALL[0]); }
                KeyCode::Digit2 => { self.party_cursor = 1; self.toggle_companion(CompanionId::ALL[1]); }
                KeyCode::Digit3 => { self.party_cursor = 2; self.toggle_companion(CompanionId::ALL[2]); }
                KeyCode::Digit4 => { self.party_cursor = 3; self.toggle_companion(CompanionId::ALL[3]); }
                KeyCode::Digit5 => { self.party_cursor = 4; self.toggle_companion(CompanionId::ALL[4]); }
                KeyCode::Digit6 => { self.party_cursor = 5; self.toggle_companion(CompanionId::ALL[5]); }
                KeyCode::Digit7 => { self.party_cursor = 6; self.toggle_companion(CompanionId::ALL[6]); }
                KeyCode::Digit8 => { self.party_cursor = 7; self.toggle_companion(CompanionId::ALL[7]); }
                KeyCode::Digit9 => { self.party_cursor = 8; self.toggle_companion(CompanionId::ALL[8]); }
                KeyCode::Digit0 => { self.party_cursor = 9; self.toggle_companion(CompanionId::ALL[9]); }
                KeyCode::Enter => {
                    let _ = self.confirm_party();
                }
                KeyCode::Escape => {
                    self.picked_party = vec![CompanionId::Atton, CompanionId::Hk47];
                    let _ = self.confirm_party();
                }
                _ => {}
            },
            BoardingPhase::CockpitWalk => match key {
                KeyCode::KeyR => {
                    let _ = self.slice_cockpit_flight_recorder();
                }
                KeyCode::KeyE => {
                    if !self.door_opening {
                        self.door_opening = true;
                        self.walk_banner = Some((
                            "Blast door cycling open! Walk aft [W] into Cargo Bay or press [ENTER] to step right in.".to_string(),
                            4.5,
                        ));
                    } else {
                        self.breach_cargo_bay_door();
                    }
                }
                KeyCode::Enter | KeyCode::Space | KeyCode::Tab => {
                    self.breach_cargo_bay_door();
                }
                KeyCode::KeyF => {
                    self.toggle_force_sight();
                }
                _ => {}
            },
            BoardingPhase::CargoBayConfrontation => {
                let count = self.current_dialogue_replies().len();
                match key {
                    KeyCode::ArrowUp | KeyCode::KeyW if count > 0 => {
                        self.reply_cursor = if self.reply_cursor == 0 { count - 1 } else { self.reply_cursor - 1 };
                    }
                    KeyCode::ArrowDown | KeyCode::KeyS if count > 0 => {
                        self.reply_cursor = (self.reply_cursor + 1) % count;
                    }
                    KeyCode::Enter | KeyCode::Space => {
                        let idx = self.reply_cursor;
                        self.choose_dialogue_reply(idx);
                    }
                    KeyCode::Digit1 => self.choose_dialogue_reply(0),
                    KeyCode::Digit2 => self.choose_dialogue_reply(1),
                    KeyCode::Digit3 => self.choose_dialogue_reply(2),
                    KeyCode::Digit4 => self.choose_dialogue_reply(3),
                    KeyCode::KeyC => self.cycle_dialogue_shot(),
                    KeyCode::KeyF => self.toggle_force_sight(),
                    _ => {}
                }
            }
            BoardingPhase::ForceSightLineup => match key {
                KeyCode::ArrowLeft | KeyCode::KeyA => {
                    self.inspected_slot = if self.inspected_slot == 0 {
                        self.crew.len().saturating_sub(1)
                    } else {
                        self.inspected_slot - 1
                    };
                }
                KeyCode::ArrowRight | KeyCode::KeyD => {
                    self.inspected_slot = (self.inspected_slot + 1) % self.crew.len().max(1);
                }
                KeyCode::Digit1 => self.inspected_slot = 0,
                KeyCode::Digit2 => self.inspected_slot = 1.min(self.crew.len() - 1),
                KeyCode::Digit3 => self.inspected_slot = 2.min(self.crew.len() - 1),
                KeyCode::Digit4 => self.inspected_slot = 3.min(self.crew.len() - 1),
                KeyCode::Digit5 => self.inspected_slot = 4.min(self.crew.len() - 1),
                KeyCode::Digit6 => self.inspected_slot = 5.min(self.crew.len() - 1),
                KeyCode::KeyE => self.set_crew_verdict(self.inspected_slot, CrewVerdict::Execute),
                KeyCode::KeyT => self.set_crew_verdict(self.inspected_slot, CrewVerdict::DetainForTsf),
                KeyCode::KeyS => self.set_crew_verdict(self.inspected_slot, CrewVerdict::ReleaseInnocent),
                KeyCode::Space => {
                    let cur = self.crew[self.inspected_slot].verdict;
                    self.set_crew_verdict(self.inspected_slot, cur.cycle_next());
                }
                KeyCode::KeyF => self.toggle_force_sight(),
                KeyCode::KeyL => self.apply_lawgiver_preset(),
                KeyCode::KeyM => self.apply_merciful_preset(),
                KeyCode::Enter => {
                    let _ = self.commit_lineup_judgment();
                }
                KeyCode::Escape => {
                    self.force_sight_active = false;
                    self.phase = BoardingPhase::CargoBayConfrontation;
                }
                _ => {}
            },
            BoardingPhase::BoardingSkirmish => match key {
                KeyCode::Space | KeyCode::Enter | KeyCode::KeyE => self.skirmish_player_strike(false),
                KeyCode::KeyF => self.skirmish_player_strike(true),
                KeyCode::KeyH => {
                    self.skirmish_player_hp = (self.skirmish_player_hp + 55.0).min(self.skirmish_player_max_hp);
                }
                _ => {}
            },
            BoardingPhase::ResolutionSummary => {
                if matches!(key, KeyCode::Enter | KeyCode::Space | KeyCode::Escape) {
                    stop_hk47();
                    self.finished = true;
                }
            }
        }
    }

    pub fn handle_pad(&mut self, frame: &PadFrame, prev_buttons: u32, prev_hat: Option<u16>) {
        let just = |bit: u32| {
            let mask = 1u32 << bit;
            (frame.buttons & mask) != 0 && (prev_buttons & mask) == 0
        };
        let hat_just = |deg: u16| frame.hat == Some(deg) && prev_hat != Some(deg);

        if hat_just(0) {
            self.handle_key_pressed(KeyCode::ArrowUp);
        } else if hat_just(180) {
            self.handle_key_pressed(KeyCode::ArrowDown);
        } else if hat_just(270) {
            self.handle_key_pressed(KeyCode::ArrowLeft);
        } else if hat_just(90) {
            self.handle_key_pressed(KeyCode::ArrowRight);
        }

        if just(pad_btn::A) {
            match self.phase {
                BoardingPhase::PartySelect | BoardingPhase::ForceSightLineup => {
                    self.handle_key_pressed(KeyCode::Space);
                }
                _ => self.handle_key_pressed(KeyCode::Enter),
            }
        }
        if just(pad_btn::START) {
            self.handle_key_pressed(KeyCode::Enter);
        }
        if just(pad_btn::Y) {
            match self.phase {
                BoardingPhase::ForceSightLineup => self.handle_key_pressed(KeyCode::KeyL),
                BoardingPhase::CockpitWalk => self.handle_key_pressed(KeyCode::KeyR),
                BoardingPhase::CargoBayConfrontation => self.cycle_dialogue_shot(),
                _ => self.handle_key_pressed(KeyCode::KeyF),
            }
        }
        if just(pad_btn::X) {
            match self.phase {
                BoardingPhase::ForceSightLineup => self.handle_key_pressed(KeyCode::KeyE),
                BoardingPhase::BoardingSkirmish => self.handle_key_pressed(KeyCode::KeyF),
                BoardingPhase::PartySelect => self.clear_party_selection(),
                _ => self.handle_key_pressed(KeyCode::KeyE),
            }
        }
        if just(pad_btn::B) {
            match self.phase {
                BoardingPhase::ForceSightLineup => self.handle_key_pressed(KeyCode::KeyS),
                BoardingPhase::ResolutionSummary => {
                    stop_hk47();
                    self.finished = true;
                }
                _ => self.handle_key_pressed(KeyCode::Escape),
            }
        }

        if self.phase == BoardingPhase::CockpitWalk {
            if frame.right.0.abs() > 0.20 {
                self.cam_yaw -= frame.right.0 * 0.045;
            }
            let lx = if frame.left.0.abs() > 0.22 { -frame.left.0 } else { 0.0 };
            let ly = if frame.left.1.abs() > 0.22 { -frame.left.1 } else { 0.0 };
            if lx.abs() > 0.01 || ly.abs() > 0.01 {
                let fwd = Vec3::new(self.cam_yaw.sin(), 0.0, self.cam_yaw.cos());
                let left = Vec3::new(self.cam_yaw.cos(), 0.0, -self.cam_yaw.sin());
                let dir = (fwd * ly + left * lx).normalize_or_zero();
                let cand = self.player_pos + dir * 0.11;
                self.player_pos = self.manifest.clamp_walk_pos(self.player_pos, cand, self.door_open_amount < 0.65);
                self.player_yaw = dir.x.atan2(dir.z);
            }
        }
    }

    // =============================================================================================
    // 7. KOTOR II Camera Rig (3rd-Person Follow + Shot-Reverse-Shot + Party Preview + Force Sight)
    // =============================================================================================

    pub fn active_camera_pose(&self) -> (Vec3, Vec3, f32) {
        let cams = &self.manifest.camera_presets;
        let sway = (self.elapsed * 0.55).sin() * 0.05;
        let char_lib = if self.use_character_glbs { Some(SpaceCharacterLib::global()) } else { None };
        match self.phase {
            BoardingPhase::UmbilicalBreachIntro => {
                let c = cams.umbilical_breach;
                let base_pos = Vec3::from_array(c.pos);
                let tgt = Vec3::from_array(c.target);
                let fwd = (tgt - base_pos).normalize_or_zero();
                let push = (self.intro_timer / 2.6).clamp(0.0, 1.0) * 1.1;
                (base_pos + fwd * push + Vec3::new(0.0, sway * 0.35, 0.0), tgt, c.fov_deg)
            }
            BoardingPhase::PartySelect => {
                // Frame the live sculpted 3D preview of the currently hovered companion in center stage!
                let p = Vec3::from_array(self.manifest.party_select_pos);
                let (ckey, _) = CharacterModelKey::for_companion(CompanionId::ALL[self.party_cursor]);
                let eye_h = char_lib.map_or(1.55, |l| l.eye_height(ckey));
                let cam_p = p + Vec3::new(-2.45, 1.38, 0.0);
                let tgt_p = p + Vec3::new(0.0, eye_h * 0.68, 0.0);
                (cam_p, tgt_p, 46.0)
            }
            BoardingPhase::CockpitWalk => {
                // True 3rd-person over-the-shoulder KOTOR II follow camera clamped against interior
                // room volumes (never collapses onto the player's head!).
                let fwd = Vec3::new(self.cam_yaw.sin(), 0.0, self.cam_yaw.cos());
                let anchor = self.player_pos + Vec3::new(0.0, 1.65, 0.0);
                let raw_eye = self.player_pos - fwd * 2.55 + Vec3::new(0.0, 1.98, 0.0);
                let door_locked = self.door_open_amount < 0.65;
                let eye = self.manifest.clamp_camera_pos(anchor, raw_eye, door_locked);
                let look = self.player_pos + fwd * 3.2 + Vec3::new(0.0, 1.28, 0.0);
                (eye, look, 62.0)
            }
            BoardingPhase::CargoBayConfrontation => {
                let leader_p = Vec3::from_array(self.manifest.leader_pos);
                let leader_key = self
                    .crew
                    .first()
                    .map_or(CharacterModelKey::TrandoshanCaptain, |m| {
                        CharacterModelKey::for_species(m.species, true)
                    });
                let leader_eye = char_lib.map_or(1.70, |l| l.eye_height(leader_key));
                let exile_p = Vec3::from_array(self.manifest.cargo_entry_player_pos);
                let exile_eye = char_lib.map_or(1.58, |l| l.eye_height(CharacterModelKey::Exile));

                match self.dialogue_shot {
                    DialogueCameraShot::LeaderCloseup => (
                        leader_p + Vec3::new(-1.15 + sway, leader_eye + 0.06, -2.55),
                        leader_p + Vec3::new(0.0, leader_eye - 0.10, 0.0),
                        40.0,
                    ),
                    DialogueCameraShot::ExileReverse => (
                        exile_p + Vec3::new(1.10 + sway, exile_eye + 0.08, 2.35),
                        exile_p + Vec3::new(0.0, exile_eye - 0.08, 0.0),
                        42.0,
                    ),
                    DialogueCameraShot::CompanionCloseup => {
                        let cp = Vec3::from_array(self.manifest.cargo_entry_party_positions[0]);
                        let (ckey, _) = CharacterModelKey::for_companion(self.selected_party[0]);
                        let ce = char_lib.map_or(1.56, |l| l.eye_height(ckey));
                        (
                            cp + Vec3::new(0.85 + sway, ce + 0.08, 2.25),
                            cp + Vec3::new(0.0, ce - 0.08, 0.0),
                            42.0,
                        )
                    }
                    DialogueCameraShot::EstablishingWide => {
                        let c = cams.cargo_bay_wide;
                        (
                            Vec3::from_array(c.pos) + Vec3::new(sway, 0.0, 0.0),
                            Vec3::from_array(c.target),
                            c.fov_deg,
                        )
                    }
                }
            }
            BoardingPhase::ForceSightLineup => {
                let c = cams.force_sight_lineup;
                let focus_x = self
                    .crew
                    .get(self.inspected_slot)
                    .map_or(0.0, |m| self.lineup_display_pos(m).x * 0.22);
                (
                    Vec3::from_array(c.pos) + Vec3::new(focus_x * 0.45, 0.0, 0.0),
                    Vec3::from_array(c.target) + Vec3::new(focus_x, 0.0, 0.0),
                    c.fov_deg,
                )
            }
            BoardingPhase::BoardingSkirmish => {
                let shake = (self.elapsed * 22.0).sin() * 0.06 * self.skirmish_wave_flash.max(0.25);
                let c = cams.cargo_bay_wide;
                (
                    Vec3::from_array(c.pos) + Vec3::new(shake, 0.2, 1.0),
                    Vec3::from_array(c.target),
                    60.0,
                )
            }
            BoardingPhase::ResolutionSummary => {
                let c = cams.cargo_bay_wide;
                (
                    Vec3::from_array(c.pos) + Vec3::new((self.elapsed * 0.3).sin() * 0.6, 0.4, 0.0),
                    Vec3::from_array(c.target),
                    56.0,
                )
            }
        }
    }

    pub fn lineup_display_pos(&self, member: &PirateCrewMember) -> Vec3 {
        if self.phase == BoardingPhase::ForceSightLineup {
            const XS: [f32; 6] = [4.10, 2.46, 0.82, -0.82, -2.46, -4.10];
            const DZ: [f32; 6] = [-0.65, -0.15, 0.15, 0.15, -0.15, -0.65];
            let base_z = (self.manifest.crew_lineup_positions[2][2] - 0.6)
                .max(self.manifest.leader_pos[2] + 1.2);
            let idx = member.slot.min(5);
            return Vec3::new(XS[idx], member.position.y, base_z + DZ[idx]);
        }
        let mut pos = member.position;
        if member.verdict == CrewVerdict::ReleaseInnocent
            && self.phase == BoardingPhase::ResolutionSummary
        {
            pos.z -= 2.2;
        }
        pos
    }

    pub(crate) fn build_scene(
        &self,
        aspect: f32,
        viewport: (u32, u32),
    ) -> (
        Uniforms3D,
        Vec<(MatKey, Vec<TexVert3D>)>,
        Vec<Vert3D>,
        Vec<Vert3D>,
        Vec<Vert2D>,
    ) {
        let (cam_pos, cam_target, fov_deg) = self.active_camera_pose();
        let proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect.max(0.5), 0.15, 220.0);
        let view = Mat4::look_at_rh(cam_pos, cam_target, Vec3::Y);
        let vp = proj * view;
        let inv_vp = vp.inverse();

        let fs_on = self.force_sight_active;
        let light_dir = Vec3::new(0.24, 0.88, -0.40).normalize();
        let zone_light_pos = match self.phase {
            BoardingPhase::UmbilicalBreachIntro | BoardingPhase::PartySelect => [
                self.manifest.party_select_pos[0] - 0.8,
                2.35,
                self.manifest.party_select_pos[2],
                8.5,
            ],
            BoardingPhase::CockpitWalk => [
                self.player_pos.x,
                2.95,
                self.player_pos.z + 0.8,
                10.5,
            ],
            _ => [0.0, 5.2, self.manifest.leader_pos[2] - 1.4, 14.5],
        };
        // Pack cool cyan rim-fill light position into (sky_top.w, sky_horizon.w, sky_accent.w)
        // and set bike_light_col[3] = 3.0 to activate close-up interior photoreal PBR shading!
        let cool_pos = match self.phase {
            BoardingPhase::PartySelect => [self.manifest.party_select_pos[0] - 1.2, 1.8, self.manifest.party_select_pos[2] + 1.4],
            BoardingPhase::CockpitWalk => [1.8, 1.8, self.manifest.cockpit_bounds.min[2] + 1.8],
            _ => [-3.8, 3.6, self.manifest.leader_pos[2] - 0.5],
        };
        let (sky_top, sky_hor, sky_acc, planet_col, bike_col, sun_col) = if fs_on {
            (
                [0.015, 0.012, 0.055, cool_pos[0]],
                [0.055, 0.028, 0.145, cool_pos[1]],
                [0.48, 0.26, 0.98, cool_pos[2]],
                [0.34, 0.24, 0.78, 3.2],
                [0.54, 0.30, 1.00, 3.0],
                [0.42, 0.36, 0.84, 0.0],
            )
        } else {
            (
                [0.012, 0.014, 0.020, cool_pos[0]],
                [0.055, 0.042, 0.032, cool_pos[1]],
                [0.95, 0.56, 0.20, cool_pos[2]],
                [0.86, 0.72, 0.58, 3.6],
                [1.00, 0.78, 0.48, 3.0],
                [0.98, 0.88, 0.74, 0.0],
            )
        };
        let uniforms = Uniforms3D {
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: inv_vp.to_cols_array_2d(),
            light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            cam_pos: [cam_pos.x, cam_pos.y, cam_pos.z, 1.0],
            light_dir: [light_dir.x, light_dir.y, light_dir.z, 0.0],
            sky_top,
            sky_horizon: sky_hor,
            sky_accent: sky_acc,
            params: [self.elapsed, 1.0, if fs_on { 0.85 } else { 0.0 }, 0.0],
            bike_light_pos: zone_light_pos,
            bike_light_col: bike_col,
            planet_light: planet_col,
            sun_color: sun_col,
        };

        // 1. Loaded Cycles PBR interior + sliding blast-door GLB batches
        let mut tex_batches: Vec<(MatKey, Vec<TexVert3D>)> = Vec::new();
        let append_glb = |model: &BakedTexturedModel, offset: Vec3, dst: &mut Vec<(MatKey, Vec<TexVert3D>)>| {
            for b in &model.batches {
                let mut verts = Vec::with_capacity(b.verts.len());
                for v in &b.verts {
                    let mut tint = v.tint;
                    if fs_on && tint[3] != 2.0 {
                        tint[0] *= 0.34;
                        tint[1] *= 0.36;
                        tint[2] *= 0.68;
                    }
                    let wp = v.pos + offset;
                    verts.push(TexVert3D {
                        pos: wp.to_array(),
                        norm: v.norm.to_array(),
                        uv0: v.uv0,
                        uv1: v.uv1,
                        tint,
                    });
                }
                dst.push((b.mat.clone(), verts));
            }
        };
        if let Some(model) = &self.interior_model {
            append_glb(model, Vec3::ZERO, &mut tex_batches);
        }
        if let Some(door_model) = &self.blast_door_model
            && self.door_open_amount < 0.98
        {
            let door_off = Vec3::from_array(self.manifest.cockpit_door_pos)
                + Vec3::new(0.0, self.door_open_amount * 2.55, 0.0);
            append_glb(door_model, door_off, &mut tex_batches);
        }

        // 2. Procedural fallback interior + sculpted 3D characters (GLB-first!) + Force Sight VFX
        let mut mesh = MeshBuilder::new();
        let mut add = MeshBuilder::new();
        if self.interior_model.is_none() {
            build_procedural_freighter_interior(&mut mesh, &mut add, &self.manifest, self.elapsed, fs_on);
        }
        build_dynamic_ship_fixtures(
            &mut mesh,
            &mut add,
            &self.manifest,
            self.door_open_amount,
            self.flight_recorder_sliced,
            self.blast_door_model.is_none(),
            self.elapsed,
            fs_on,
        );
        self.emit_characters_and_auras(&mut tex_batches, &mut mesh, &mut add);

        // 3. Authentic KOTOR II 2D Overlay
        let mut hud = Hud2D::new(viewport.0, viewport.1);
        self.render_2d_overlay(&mut hud, viewport.0 as f32, viewport.1 as f32);

        (uniforms, tex_batches, mesh.verts, add.verts, hud.verts)
    }

    fn emit_characters_and_auras(
        &self,
        tex_batches: &mut Vec<(MatKey, Vec<TexVert3D>)>,
        mesh: &mut MeshBuilder,
        add: &mut MeshBuilder,
    ) {
        let fs = self.force_sight_active;
        let pulse = 0.85 + 0.15 * (self.elapsed * 4.2).sin();
        let char_lib = if self.use_character_glbs { Some(SpaceCharacterLib::global()) } else { None };

        // 0. PartySelect Live Rotating 3D Companion Preview Pedestal!
        if self.phase == BoardingPhase::PartySelect {
            let preview_id = CompanionId::ALL[self.party_cursor];
            let p = Vec3::from_array(self.manifest.party_select_pos);
            let spin_yaw = -FRAC_PI_2 + (self.elapsed * 0.65).sin() * 0.55;
            let (ckey, ctint) = CharacterModelKey::for_companion(preview_id);
            let drew_glb = char_lib.is_some_and(|lib| {
                lib.emit_character(ckey, p, spin_yaw, ctint, None, self.elapsed, 0.0, tex_batches)
            });
            if !drew_glb {
                emit_companion_figure(mesh, add, preview_id, p, spin_yaw, false);
            }
            // Holographic KOTOR II blue pedestal ring underneath preview character
            let ring_xf = Mat4::from_translation(p + Vec3::new(0.0, 0.04, 0.0)) * Mat4::from_rotation_x(-FRAC_PI_2);
            add.push_frustum_z(ring_xf, 0.0, 0.72, 0.05, 0.62, 20, [0.22, 0.86, 1.0, 1.0]);
            return;
        }

        // 1. Exile + 2 Companions (hidden behind first-person breach & Force Sight cameras!)
        let show_squad_in_frame = !matches!(
            self.phase,
            BoardingPhase::UmbilicalBreachIntro | BoardingPhase::ForceSightLineup
        );
        let (exile_p, c0_p, c1_p, squad_yaw) = match self.phase {
            BoardingPhase::CockpitWalk => (
                self.player_pos,
                self.companion_positions[0],
                self.companion_positions[1],
                self.player_yaw,
            ),
            _ => (
                Vec3::from_array(self.manifest.cargo_entry_player_pos),
                Vec3::from_array(self.manifest.cargo_entry_party_positions[0]),
                Vec3::from_array(self.manifest.cargo_entry_party_positions[1]),
                0.0,
            ),
        };

        let ignited_saber = matches!(
            self.phase,
            BoardingPhase::BoardingSkirmish | BoardingPhase::ForceSightLineup
        );
        if show_squad_in_frame {
            let exile_glb = char_lib.is_some_and(|lib| {
                lib.emit_character(
                    CharacterModelKey::Exile,
                    exile_p,
                    squad_yaw,
                    [1.0, 1.0, 1.0],
                    fs.then_some([0.36, 0.86, 1.0]),
                    self.elapsed,
                    0.0,
                    tex_batches,
                )
            });
            if !exile_glb {
                emit_humanoid(
                    mesh,
                    add,
                    exile_p,
                    squad_yaw,
                    if fs { [0.35, 0.65, 0.92] } else { [0.22, 0.28, 0.34] },
                    [0.36, 0.86, 1.0],
                    SpeciesKind::Human,
                    ignited_saber,
                    true,
                );
            } else if ignited_saber {
                let base = Mat4::from_rotation_translation(Quat::from_rotation_y(squad_yaw), exile_p);
                add.push_box(
                    base * Mat4::from_translation(Vec3::new(0.36, 1.28, 0.48)) * Mat4::from_rotation_x(0.42),
                    Vec3::new(0.024, 0.52, 0.024),
                    [0.24, 0.94, 1.0, 1.0],
                );
            }

            for (idx, pos) in [(0usize, c0_p), (1usize, c1_p)] {
                let cid = self.selected_party[idx];
                let (ckey, ctint) = CharacterModelKey::for_companion(cid);
                let comp_glb = char_lib.is_some_and(|lib| {
                    lib.emit_character(
                        ckey,
                        pos,
                        squad_yaw,
                        ctint,
                        fs.then_some([0.32, 0.78, 0.98]),
                        self.elapsed,
                        1.4 + idx as f32 * 1.1,
                        tex_batches,
                    )
                });
                if !comp_glb {
                    emit_companion_figure(mesh, add, cid, pos, squad_yaw, fs);
                }
            }
        }

        // 2. Sculpted Alien Pirate Leader + 5 Lined-Up Crew Members + Force Sight Alignment Auras!
        // Skip transforming cargo-bay crew while the aft blast door is sealed shut in `CockpitWalk`.
        if self.phase == BoardingPhase::CockpitWalk && self.door_open_amount < 0.05 {
            return;
        }
        for member in &self.crew {
            let pos = self.lineup_display_pos(member);
            if !member.alive {
                mesh.push_box(
                    Mat4::from_translation(pos + Vec3::new(0.0, 0.14, 0.0)),
                    Vec3::new(0.45, 0.12, 0.72),
                    [0.24, 0.16, 0.14, 0.0],
                );
                add.push_frustum_z(
                    Mat4::from_rotation_x(FRAC_PI_2) * Mat4::from_translation(Vec3::new(pos.x, pos.z, -0.06)),
                    0.0,
                    0.55,
                    0.05,
                    0.40,
                    12,
                    [0.95, 0.18, 0.12, 1.0],
                );
                continue;
            }

            let mkey = CharacterModelKey::for_species(member.species, member.is_leader);
            let drew_glb = char_lib.is_some_and(|lib| {
                lib.emit_character(
                    mkey,
                    pos,
                    PI,
                    [1.0, 1.0, 1.0],
                    fs.then_some(member.aura.rgb()),
                    self.elapsed,
                    member.slot as f32 * 0.9,
                    tex_batches,
                )
            });
            if !drew_glb {
                let (body_c, acc_c) = if fs {
                    let a = member.aura.rgb();
                    ([a[0] * 0.55, a[1] * 0.55, a[2] * 0.55], a)
                } else {
                    match member.species {
                        SpeciesKind::Trandoshan => ([0.28, 0.40, 0.22], [0.76, 0.54, 0.18]),
                        SpeciesKind::Aqualish => ([0.26, 0.22, 0.24], [0.74, 0.24, 0.18]),
                        SpeciesKind::Twilek => ([0.48, 0.24, 0.36], [0.88, 0.62, 0.24]),
                        SpeciesKind::Duros => ([0.24, 0.38, 0.52], [0.78, 0.22, 0.22]),
                        SpeciesKind::Ithorian => ([0.48, 0.36, 0.26], [0.36, 0.68, 0.48]),
                        _ => ([0.36, 0.34, 0.30], [0.54, 0.64, 0.72]),
                    }
                };
                let armed = member.is_leader || self.phase == BoardingPhase::BoardingSkirmish;
                emit_humanoid(mesh, add, pos, PI, body_c, acc_c, member.species, armed, false);
            }

            if member.verdict == CrewVerdict::DetainForTsf {
                let xf = Mat4::from_translation(pos + Vec3::new(0.0, 1.05, -0.22));
                add.push_box(xf, Vec3::new(0.24, 0.05, 0.08), [1.0, 0.80, 0.22, 1.0]);
            }

            // VIVID 3D FORCE SIGHT ALIGNMENT AURA PILLAR + PULSING RINGS!
            if fs {
                let rgb = member.aura.rgb();
                let is_sel = self.phase == BoardingPhase::ForceSightLineup
                    && self.inspected_slot == member.slot;
                let r_scale = if is_sel { 1.24 } else { 0.94 };
                let bright = if is_sel { 1.25 * pulse } else { 0.86 * pulse };
                let aura_col = [rgb[0] * bright, rgb[1] * bright, rgb[2] * bright, 1.0];

                let ring_xf = Mat4::from_translation(pos + Vec3::new(0.0, 0.06, 0.0))
                    * Mat4::from_rotation_x(-FRAC_PI_2);
                add.push_frustum_z(ring_xf, 0.0, 0.72 * r_scale, 0.08, 0.64 * r_scale, 16, aura_col);
                let sheath_h = char_lib.map_or(2.05, |l| l.height(mkey) + 0.14);
                let sheath_xf = Mat4::from_translation(pos + Vec3::new(0.0, 0.10, 0.0))
                    * Mat4::from_rotation_x(-FRAC_PI_2);
                add.push_frustum_z(
                    sheath_xf,
                    0.0,
                    0.50 * r_scale,
                    sheath_h,
                    if member.aura == CrewAura::CrimsonGuilty { 0.22 } else { 0.44 * r_scale },
                    12,
                    [rgb[0] * 0.42 * pulse, rgb[1] * 0.42 * pulse, rgb[2] * 0.42 * pulse, 1.0],
                );
                if is_sel {
                    let spin = Mat4::from_translation(pos + Vec3::new(0.0, 2.38 + (self.elapsed * 4.0).sin() * 0.08, 0.0))
                        * Mat4::from_rotation_y(self.elapsed * 2.4);
                    add.push_cone_z(spin * Mat4::from_rotation_x(FRAC_PI_2), -0.18, 0.24, 0.18, 6, [1.0, 0.96, 0.62, 1.0]);
                }
            }
        }

        // 3. Skirmish bolts & Force Wave flash
        for bolt in &self.skirmish_bolts {
            let dir = bolt.vel.normalize_or_zero();
            let q = Quat::from_rotation_arc(Vec3::Z, if dir.length_squared() > 0.01 { dir } else { Vec3::Z });
            let xf = Mat4::from_rotation_translation(q, bolt.pos);
            add.push_box(xf, Vec3::new(0.05, 0.05, 0.42), [bolt.col[0], bolt.col[1], bolt.col[2], 1.0]);
        }
        if self.skirmish_wave_flash > 0.01 {
            let r = 1.2 + (0.65 - self.skirmish_wave_flash) * 9.5;
            let xf = Mat4::from_translation(self.player_pos + Vec3::new(0.0, 1.1, 1.0))
                * Mat4::from_rotation_x(-FRAC_PI_2);
            add.push_frustum_z(xf, 0.0, r, 0.22, r * 1.06, 20, [0.42, 0.88, 1.0, 1.0]);
        }
    }

    // =============================================================================================
    // 8. Authentic Vanilla KOTOR II 2D Overlays (`partyselect_p.gui` + 2.33:1 Cinematic Letterbox)
    // =============================================================================================

    pub(crate) fn render_2d_overlay(&self, hud: &mut Hud2D, width: f32, height: f32) {
        let sx = width / 1280.0;
        let sy = height / 720.0;
        let teal = [0.16, 0.82, 0.76, 0.94];
        let cyan = [0.28, 0.92, 1.0, 1.0];
        let violet = [0.68, 0.44, 1.0, 0.96];
        let amber = [1.0, 0.84, 0.28, 1.0];
        let green = [0.28, 0.96, 0.56, 1.0];
        let red = [1.0, 0.26, 0.24, 1.0];
        let white = [0.94, 0.98, 1.0, 1.0];
        let dim = [0.70, 0.82, 0.88, 0.90];

        if self.force_sight_active {
            hud.rect(0.0, 0.0, width, 6.0 * sy, [0.52, 0.24, 1.0, 0.78]);
            hud.rect(0.0, height - 6.0 * sy, width, 6.0 * sy, [0.52, 0.24, 1.0, 0.78]);
            hud.rect(0.0, 0.0, 6.0 * sx, height, [0.52, 0.24, 1.0, 0.65]);
            hud.rect(width - 6.0 * sx, 0.0, 6.0 * sx, height, [0.52, 0.24, 1.0, 0.65]);
        }

        // In CargoBayConfrontation, draw pure KOTOR II 2.33:1 black letterbox bars!
        if self.phase == BoardingPhase::CargoBayConfrontation {
            // Top letterbox bar dynamically sized to dialogue wrap + companion interjection (0 overlap!)
            let dlg_text = self.current_dialogue_text();
            let interj = self.companion_interjection();
            let dlg_scale = 1.20 * sy;
            let dlg_line_h = 21.0 * sy;
            let int_scale = 1.08 * sy;
            let int_line_h = 19.0 * sy;
            let dlg_y0 = 40.0 * sy;
            let dlg_lines = count_wrapped_lines(hud, 1196.0 * sx, dlg_scale, &dlg_text).max(1);
            let int_lines = interj
                .as_deref()
                .map_or(0, |s| count_wrapped_lines(hud, 1196.0 * sx, int_scale, s));
            let interj_y0 = dlg_y0 + (dlg_lines as f32) * dlg_line_h + 6.0 * sy;
            let top_bar_h = if int_lines > 0 {
                interj_y0 + (int_lines as f32) * int_line_h + 10.0 * sy
            } else {
                (dlg_y0 + (dlg_lines as f32) * dlg_line_h + 12.0 * sy).max(106.0 * sy)
            };

            hud.rect(0.0, 0.0, width, top_bar_h, [0.0, 0.0, 0.0, 0.94]);
            hud.line_px((0.0, top_bar_h), (width, top_bar_h), 1.2, teal);
            hud.text(
                42.0 * sx,
                12.0 * sy,
                1.32 * sy,
                amber,
                &format!(
                    "{} ({})  --  {}",
                    self.current_dialogue_speaker().to_ascii_uppercase(),
                    self.crew.first().map_or("Pirate", |c| c.species_label).to_ascii_uppercase(),
                    self.frigate_name
                ),
            );
            let after_dlg_y = draw_wrapped_text(
                hud,
                42.0 * sx,
                dlg_y0,
                1196.0 * sx,
                dlg_scale,
                dlg_line_h,
                [0.24, 0.88, 0.78, 1.0],
                &dlg_text,
            );
            if let Some(ref s) = interj {
                let _ = draw_wrapped_text(
                    hud,
                    42.0 * sx,
                    after_dlg_y + 6.0 * sy,
                    1196.0 * sx,
                    int_scale,
                    int_line_h,
                    cyan,
                    s,
                );
            }

            // Bottom letterbox bar (numbered KOTOR II replies)
            let replies = self.current_dialogue_replies();
            hud.rect(0.0, height - 186.0 * sy, width, 186.0 * sy, [0.0, 0.0, 0.0, 0.95]);
            hud.line_px((0.0, height - 186.0 * sy), (width, height - 186.0 * sy), 1.2, teal);
            for (i, rep) in replies.iter().enumerate() {
                let y = height - 172.0 * sy + (i as f32) * 38.0 * sy;
                let sel = i == self.reply_cursor;
                if sel {
                    hud.rect(34.0 * sx, y - 3.0 * sy, 1212.0 * sx, 34.0 * sy, [0.06, 0.18, 0.22, 0.86]);
                    hud.rect_outline(34.0 * sx, y - 3.0 * sy, 1212.0 * sx, 34.0 * sy, 1.2, amber);
                }
                let tag_col = if rep.tag.contains("FORCE SIGHT") {
                    violet
                } else if rep.tag.contains("DARK") || rep.tag.contains("SLAUGHTER") {
                    red
                } else if rep.tag.contains("LIGHT") || rep.tag.contains("PERSUADE") || rep.tag.contains("ARREST") {
                    cyan
                } else {
                    amber
                };
                hud.text(
                    44.0 * sx,
                    y + 4.0 * sy,
                    1.22 * sy,
                    if sel { amber } else { tag_col },
                    &format!("{}. {} {}", i + 1, rep.tag, rep.label),
                );
            }
            hud.text(
                44.0 * sx,
                height - 20.0 * sy,
                0.96 * sy,
                dim,
                "[1-4 / UP-DOWN + ENTER] REPLY   |   [F] FORCE SIGHT   |   [C] CYCLE CAMERA ANGLE",
            );
            return;
        }

        // Standard top HUD header bar for non-letterbox phases
        let hdr_col = if self.force_sight_active { violet } else { teal };
        draw_kotor_box(hud, 24.0 * sx, 14.0 * sy, 1232.0 * sx, 46.0 * sy, hdr_col);
        let phase_tag = match self.phase {
            BoardingPhase::UmbilicalBreachIntro => "FLEXIBLE BOARDING UMBILICAL // COCKPIT AIRLOCK BREACH",
            BoardingPhase::PartySelect => "PARTY SELECTION // SELECT 2 BOARDING COMPANIONS",
            BoardingPhase::CockpitWalk => "PIRATE FREIGHTER MODULE // WALK AFT THROUGH BLAST DOOR TO CARGO BAY",
            BoardingPhase::CargoBayConfrontation => "CARGO BAY CONFRONTATION",
            BoardingPhase::ForceSightLineup => "FORCE SIGHT VISION ACTIVE // ALIGNMENT TRIBUNAL LINEUP",
            BoardingPhase::BoardingSkirmish => "CARGO BAY SKIRMISH // CLOSE-QUARTERS BOARDING ACTION",
            BoardingPhase::ResolutionSummary => "BOARDING COMPLETE // FREIGHTER RESOLUTION REPORT",
        };
        hud.text(
            42.0 * sx,
            26.0 * sy,
            1.42 * sy,
            if self.force_sight_active { violet } else { amber },
            &format!("{}  //  {}", self.frigate_name, phase_tag),
        );
        let fs_badge = if self.force_sight_active {
            "[FORCE SIGHT: ON]"
        } else if self.has_force_sight {
            "[F] FORCE SIGHT"
        } else {
            "STANDARD OPTICS"
        };
        hud.text(
            1042.0 * sx,
            27.0 * sy,
            1.25 * sy,
            if self.force_sight_active { cyan } else { dim },
            fs_badge,
        );

        match self.phase {
            BoardingPhase::UmbilicalBreachIntro => {
                hud.rect(0.0, height - 122.0 * sy, width, 122.0 * sy, [0.0, 0.0, 0.0, 0.90]);
                draw_kotor_box(hud, 160.0 * sx, height - 112.0 * sy, 960.0 * sx, 98.0 * sy, violet);
                let pct = ((self.intro_timer / 2.2).clamp(0.0, 1.0) * 100.0) as u32;
                hud.text_centered(
                    640.0 * sx,
                    height - 96.0 * sy,
                    1.62 * sy,
                    amber,
                    &format!("MAGNETIC CLAMPS LOCKED TO {} COCKPIT HATCH -- PRESSURE {}%", self.frigate_name, pct),
                );
                hud.text_centered(
                    640.0 * sx,
                    height - 62.0 * sy,
                    1.30 * sy,
                    cyan,
                    "ATTON: \"FLEXIBLE UMBILICAL SEALED. PICK YOUR TWO-PERSON BREACH TEAM AND STEP INSIDE.\"",
                );
                hud.text_centered(
                    640.0 * sx,
                    height - 34.0 * sy,
                    1.14 * sy,
                    dim,
                    "[ENTER / SPACE / A] PROCEED TO PARTY SELECTION",
                );
            }
            BoardingPhase::PartySelect => {
                // FAITHFUL VANILLA KOTOR II `partyselect_p.gui` 3-COLUMN LAYOUT!
                // Left column: 2x5 Companion Portrait & Status Grid
                draw_kotor_box(hud, 24.0 * sx, 74.0 * sy, 412.0 * sx, 622.0 * sy, teal);
                hud.text(42.0 * sx, 88.0 * sy, 1.32 * sy, cyan, "AVAILABLE COMPANIONS");
                for (idx, &cid) in CompanionId::ALL.iter().enumerate() {
                    let col_i = idx % 2;
                    let row_i = idx / 2;
                    let x = (38.0 + col_i as f32 * 194.0) * sx;
                    let y = (122.0 + row_i as f32 * 110.0) * sy;
                    let w = 186.0 * sx;
                    let h = 100.0 * sy;
                    let is_picked = self.picked_party.contains(&cid);
                    let is_cur = self.party_cursor == idx;
                    let bg = if is_picked {
                        [0.05, 0.22, 0.26, 0.94]
                    } else if is_cur {
                        [0.08, 0.16, 0.24, 0.92]
                    } else {
                        [0.02, 0.06, 0.10, 0.88]
                    };
                    let border = if is_cur {
                        amber
                    } else if is_picked {
                        green
                    } else {
                        [0.18, 0.56, 0.64, 0.78]
                    };
                    hud.rect(x, y, w, h, bg);
                    hud.rect_outline(x, y, w, h, if is_cur || is_picked { 2.2 } else { 1.1 }, border);
                    let acc = cid.accent_rgb();
                    hud.rect(x + 6.0 * sx, y + 6.0 * sy, 8.0 * sx, h - 12.0 * sy, [acc[0], acc[1], acc[2], 0.95]);
                    let num_lbl = if idx == 9 { 0 } else { idx + 1 };
                    hud.text(
                        x + 20.0 * sx,
                        y + 10.0 * sy,
                        1.18 * sy,
                        if is_picked { green } else { white },
                        &format!("[{num_lbl}] {}", cid.display_name()),
                    );
                    hud.text(x + 20.0 * sx, y + 38.0 * sy, 0.94 * sy, cyan, cid.role_title());
                    hud.text(
                        x + 20.0 * sx,
                        y + 68.0 * sy,
                        0.98 * sy,
                        if is_picked { green } else { dim },
                        if is_picked { "[IN PARTY]" } else { "STANDBY" },
                    );
                }

                // Center stage: OPEN 3D Preview Window frame + Name/Class + Tactical Boarding Perk
                let hovered = CompanionId::ALL[self.party_cursor];
                hud.rect_outline(452.0 * sx, 74.0 * sy, 396.0 * sx, 434.0 * sy, 2.0, teal);
                hud.text_centered(650.0 * sx, 84.0 * sy, 1.10 * sy, cyan, "3D HOLOGRAPHIC PREVIEW");
                draw_kotor_box(hud, 452.0 * sx, 518.0 * sy, 396.0 * sx, 178.0 * sy, amber);
                hud.text_centered(650.0 * sx, 532.0 * sy, 1.48 * sy, amber, hovered.display_name());
                hud.text_centered(650.0 * sx, 560.0 * sy, 1.10 * sy, cyan, hovered.class_level_tag());
                hud.line_px((472.0 * sx, 586.0 * sy), (828.0 * sx, 586.0 * sy), 1.0, teal);
                hud.text(472.0 * sx, 596.0 * sy, 1.08 * sy, green, "BOARDING TACTICAL BONUS:");
                draw_wrapped_text(
                    hud,
                    472.0 * sx,
                    620.0 * sy,
                    356.0 * sx,
                    1.08 * sy,
                    20.0 * sy,
                    white,
                    hovered.tactical_bonus(),
                );

                // Right column: Available Slots + Selected Party + Vanilla Buttons (ADD/REMOVE, CLEAR, ACCEPT)
                draw_kotor_box(hud, 864.0 * sx, 74.0 * sy, 392.0 * sx, 622.0 * sy, teal);
                let slots_left = 2usize.saturating_sub(self.picked_party.len());
                hud.text_centered(
                    1060.0 * sx,
                    92.0 * sy,
                    1.44 * sy,
                    if slots_left == 0 { green } else { amber },
                    &format!("{slots_left} AVAILABLE SLOTS"),
                );
                hud.line_px((884.0 * sx, 126.0 * sy), (1236.0 * sx, 126.0 * sy), 1.0, teal);

                hud.text(884.0 * sx, 140.0 * sy, 1.18 * sy, cyan, "BREACH SQUAD ROSTER:");
                for s_i in 0..2 {
                    let sy_card = (172.0 + s_i as f32 * 96.0) * sy;
                    hud.rect(884.0 * sx, sy_card, 352.0 * sx, 84.0 * sy, [0.03, 0.08, 0.14, 0.92]);
                    if let Some(&cid) = self.picked_party.get(s_i) {
                        hud.rect_outline(884.0 * sx, sy_card, 352.0 * sx, 84.0 * sy, 1.6, green);
                        hud.text(900.0 * sx, sy_card + 12.0 * sy, 1.28 * sy, green, &format!("SLOT {}: {}", s_i + 1, cid.display_name()));
                        hud.text(900.0 * sx, sy_card + 44.0 * sy, 1.02 * sy, dim, cid.role_title());
                    } else {
                        hud.rect_outline(884.0 * sx, sy_card, 352.0 * sx, 84.0 * sy, 1.2, [0.24, 0.42, 0.48, 0.7]);
                        hud.text(900.0 * sx, sy_card + 28.0 * sy, 1.18 * sy, dim, &format!("SLOT {}: [OPEN]", s_i + 1));
                    }
                }

                // Vanilla KOTOR II action buttons
                let is_hovered_picked = self.picked_party.contains(&hovered);
                let add_lbl = if is_hovered_picked { "[SPACE] REMOVE" } else { "[SPACE] ADD TO PARTY" };
                let ready = self.picked_party.len() == 2;
                let btns = [
                    (add_lbl, cyan, 404.0),
                    ("[C] CLEAR PARTY", amber, 474.0),
                    (if ready { "[ENTER] ACCEPT & BREACH" } else { "[ENTER] NEED 2 COMPANIONS" }, if ready { green } else { dim }, 544.0),
                    ("[ESC] DEFAULT SQUAD", dim, 614.0),
                ];
                for (lbl, col, by) in btns {
                    hud.rect(884.0 * sx, by * sy, 352.0 * sx, 54.0 * sy, [0.04, 0.10, 0.16, 0.94]);
                    hud.rect_outline(884.0 * sx, by * sy, 352.0 * sx, 54.0 * sy, 1.6, col);
                    hud.text_centered(1060.0 * sx, (by + 16.0) * sy, 1.24 * sy, col, lbl);
                }
            }
            BoardingPhase::CockpitWalk => {
                draw_kotor_box(hud, 24.0 * sx, height - 134.0 * sy, 390.0 * sx, 114.0 * sy, teal);
                hud.text(40.0 * sx, height - 120.0 * sy, 1.24 * sy, amber, "BOARDING SQUAD (FOLLOWING)");
                hud.text(40.0 * sx, height - 92.0 * sy, 1.16 * sy, white, "1. EXILE (LEADER)");
                hud.text(
                    40.0 * sx,
                    height - 68.0 * sy,
                    1.14 * sy,
                    cyan,
                    &format!("2. {} ({})", self.selected_party[0].display_name(), self.selected_party[0].role_title()),
                );
                hud.text(
                    40.0 * sx,
                    height - 44.0 * sy,
                    1.14 * sy,
                    cyan,
                    &format!("3. {} ({})", self.selected_party[1].display_name(), self.selected_party[1].role_title()),
                );

                let dist_door = (self.manifest.cockpit_door_pos[2] - self.player_pos.z).max(0.0);
                draw_kotor_box(hud, 434.0 * sx, height - 134.0 * sy, 822.0 * sx, 114.0 * sy, amber);
                let rec_txt = if self.flight_recorder_sliced {
                    "FLIGHT RECORDER: DECRYPTED (MURDER LOGS SECURED)"
                } else {
                    "[R] SLICE SCORCHED COCKPIT FLIGHT RECORDER (EVIDENCE + CREDITS)"
                };
                hud.text(
                    454.0 * sx,
                    height - 118.0 * sy,
                    1.20 * sy,
                    if self.flight_recorder_sliced { green } else { cyan },
                    rec_txt,
                );
                let door_txt = if self.door_open_amount > 0.7 {
                    "[WASD] WALK THROUGH OPEN AIRLOCK INTO CARGO BAY  |  [Q/Z] TURN CAM  |  [ENTER] CONFRONT NOW".to_string()
                } else {
                    format!(
                        "[WASD] WALK COCKPIT  |  [Q/Z] TURN CAM  |  AFT DOOR: {:.1}M  |  [E] OPEN DOOR",
                        dist_door
                    )
                };
                hud.text(454.0 * sx, height - 86.0 * sy, 1.24 * sy, amber, &door_txt);
                if let Some((ref msg, _)) = self.walk_banner {
                    hud.text(454.0 * sx, height - 52.0 * sy, 1.12 * sy, white, msg);
                }
            }
            BoardingPhase::ForceSightLineup => {
                for (idx, member) in self.crew.iter().enumerate() {
                    let x = (28.0 + idx as f32 * 206.0) * sx;
                    let y = 70.0 * sy;
                    let w = 198.0 * sx;
                    let h = 68.0 * sy;
                    let sel = idx == self.inspected_slot;
                    let a_rgb = member.aura.rgb();
                    let a_col = [a_rgb[0], a_rgb[1], a_rgb[2], 1.0];
                    hud.rect(x, y, w, h, if sel { [0.12, 0.08, 0.26, 0.94] } else { [0.04, 0.04, 0.12, 0.88] });
                    hud.rect_outline(x, y, w, h, if sel { 2.4 } else { 1.2 }, if sel { amber } else { a_col });
                    hud.rect(x + 4.0 * sx, y + 4.0 * sy, w - 8.0 * sx, 4.0 * sy, a_col);
                    hud.text(x + 10.0 * sx, y + 14.0 * sy, 1.08 * sy, white, &format!("[{}] {}", idx + 1, member.name));
                    hud.text(x + 10.0 * sx, y + 34.0 * sy, 0.96 * sy, a_col, &format!("{} | {}", member.species_label, member.aura.short_label()));
                    hud.text(x + 10.0 * sx, y + 50.0 * sy, 0.98 * sy, member.verdict.rgb(), &format!("VERDICT: {}", member.verdict.short_tag()));
                }

                if let Some(m) = self.crew.get(self.inspected_slot) {
                    let a_rgb = m.aura.rgb();
                    let a_col = [a_rgb[0], a_rgb[1], a_rgb[2], 1.0];
                    draw_kotor_box(hud, 28.0 * sx, height - 252.0 * sy, 1224.0 * sx, 232.0 * sy, a_col);
                    hud.text(48.0 * sx, height - 238.0 * sy, 1.48 * sy, amber, &format!("{} -- {} ({})", m.name, m.title, m.species_label));
                    hud.text(720.0 * sx, height - 238.0 * sy, 1.32 * sy, a_col, m.aura.label());
                    draw_wrapped_text(hud, 48.0 * sx, height - 208.0 * sy, 1180.0 * sx, 1.18 * sy, 20.0 * sy, dim, &format!("SPOKEN PLEA: \"{}\"", m.spoken_alibi));
                    draw_wrapped_text(hud, 48.0 * sx, height - 162.0 * sy, 1180.0 * sx, 1.22 * sy, 20.0 * sy, a_col, &format!("FORCE SIGHT REVELATION: {}", m.force_sight_truth));
                    if self.has_companion(CompanionId::Visas) {
                        hud.text(48.0 * sx, height - 116.0 * sy, 1.14 * sy, violet, &format!("VISAS MARR (MIRALUKA SIGHT): \"{}\"", m.visas_insight));
                    } else if self.has_companion(CompanionId::Hk47) && m.aura == CrewAura::CrimsonGuilty {
                        hud.text(48.0 * sx, height - 116.0 * sy, 1.14 * sy, amber, &format!("HK-47: {}", subtitle_for(Hk47Cue::ForceSightCrimson)));
                    } else if self.has_companion(CompanionId::Atton)
                        && let Some(warn) = m.atton_warning
                    {
                        hud.text(48.0 * sx, height - 116.0 * sy, 1.14 * sy, cyan, warn);
                    }
                    hud.line_px((48.0 * sx, height - 88.0 * sy), (1232.0 * sx, height - 88.0 * sy), 1.0, [0.46, 0.34, 0.78, 0.6]);
                    hud.text(48.0 * sx, height - 76.0 * sy, 1.24 * sy, white, "[1-6 / LEFT-RIGHT] INSPECT   |   [E] EXECUTE   |   [T] DETAIN TSF   |   [S] RELEASE INNOCENT");
                    hud.text(48.0 * sx, height - 46.0 * sy, 1.26 * sy, green, "[L] LAWGIVER PRESET (EXECUTE 3 RED, DETAIN GREY, FREE 2 BLUE)   |   [M] MERCIFUL   |   [ENTER] CARRY OUT JUDGMENT");
                }
            }
            BoardingPhase::BoardingSkirmish => {
                draw_kotor_box(hud, 28.0 * sx, height - 148.0 * sy, 1224.0 * sx, 126.0 * sy, red);
                let hostiles_left = self.crew.iter().filter(|m| m.alive).count();
                let mode_str = if self.skirmish_lethal {
                    "LETHAL PURGE & VAULT PLUNDER"
                } else {
                    "NON-LETHAL STUN DISARMAMENT (TSF ARREST)"
                };
                hud.text(48.0 * sx, height - 134.0 * sy, 1.44 * sy, amber, &format!("{}  |  HOSTILES REMAINING: {}", mode_str, hostiles_left));
                let hp_frac = (self.skirmish_player_hp / self.skirmish_player_max_hp.max(1.0)).clamp(0.0, 1.0);
                hud.text(48.0 * sx, height - 98.0 * sy, 1.24 * sy, cyan, "EXILE VITALS:");
                hud.rect(210.0 * sx, height - 96.0 * sy, 320.0 * sx, 18.0 * sy, [0.06, 0.10, 0.16, 0.95]);
                hud.rect(210.0 * sx, height - 96.0 * sy, 320.0 * sx * hp_frac, 18.0 * sy, green);
                hud.rect_outline(210.0 * sx, height - 96.0 * sy, 320.0 * sx, 18.0 * sy, 1.2, teal);
                hud.text(48.0 * sx, height - 58.0 * sy, 1.32 * sy, white, "[SPACE / ENTER / A] SABER STRIKE   |   [F / X] FORCE WAVE (AOE)   |   [H] MEDPAC");
            }
            BoardingPhase::ResolutionSummary => {
                if let Some(res) = &self.outcome_result {
                    let accent = match res.outcome {
                        BoardingOutcome::KilledAllAndLooted | BoardingOutcome::ForceSightFlawed => red,
                        BoardingOutcome::ForceSightLawgiver => violet,
                        _ => green,
                    };
                    draw_kotor_box(hud, 110.0 * sx, 94.0 * sy, 1060.0 * sx, 540.0 * sy, accent);
                    hud.text_centered(640.0 * sx, 116.0 * sy, 1.85 * sy, amber, &res.summary_headline);
                    hud.line_px((146.0 * sx, 158.0 * sy), (1134.0 * sx, 158.0 * sy), 1.2, accent);
                    for (i, line) in res.summary_lines.iter().enumerate() {
                        hud.text(152.0 * sx, (176.0 + i as f32 * 34.0) * sy, 1.30 * sy, white, line);
                    }
                    let align_txt = if res.undivided_points > 0 {
                        format!("ALIGNMENT: +{} UNDIVIDED POINT (BALANCE OF LAW & MERCY)", res.undivided_points)
                    } else if res.light_delta > 0 {
                        format!("ALIGNMENT: +{} LIGHT SIDE", res.light_delta)
                    } else if res.dark_delta > 0 {
                        format!("ALIGNMENT: +{} DARK SIDE", res.dark_delta)
                    } else {
                        "ALIGNMENT: NEUTRAL".to_string()
                    };
                    hud.text(
                        152.0 * sx,
                        490.0 * sy,
                        1.42 * sy,
                        cyan,
                        &format!("REWARDS: +{} CR   |   +{} XP   |   {}", res.credits_delta, res.xp_delta, align_txt),
                    );
                    hud.text_centered(
                        640.0 * sx,
                        576.0 * sy,
                        1.46 * sy,
                        green,
                        "[ENTER / SPACE / A] UNCLAMP UMBILICAL -> PROCEED TO QUESTGIVER DEBRIEF",
                    );
                }
            }
            BoardingPhase::CargoBayConfrontation => {}
        }
    }
}

// =================================================================================================
// 9. Procedural Fallbacks & Shared HUD Helpers
// =================================================================================================

fn build_procedural_freighter_interior(
    mesh: &mut MeshBuilder,
    add: &mut MeshBuilder,
    m: &BoardingLayoutManifest,
    time: f32,
    fs: bool,
) {
    let rust = if fs { [0.16, 0.14, 0.28, 0.0] } else { [0.36, 0.24, 0.17, 0.0] };
    let grime_floor = if fs { [0.10, 0.10, 0.22, 0.0] } else { [0.22, 0.21, 0.19, 0.0] };
    let soot_wall = if fs { [0.14, 0.12, 0.26, 0.0] } else { [0.28, 0.25, 0.22, 0.0] };
    let rib_steel = if fs { [0.22, 0.20, 0.36, 0.0] } else { [0.32, 0.27, 0.24, 0.0] };
    let umbilical_ring = if fs { [0.28, 0.22, 0.44, 0.0] } else { [0.38, 0.36, 0.34, 0.0] };
    let amber_glow = if fs { [0.46, 0.26, 0.96, 1.0] } else { [1.0, 0.62, 0.16, 1.0] };
    let crt_green = if fs { [0.32, 0.56, 0.96, 1.0] } else { [0.24, 0.94, 0.52, 1.0] };
    let strobe = 0.55 + 0.45 * (time * 3.8).sin();

    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, -0.06, -13.75)), Vec3::new(1.85, 0.06, 3.25), grime_floor);
    for i in 0..8 {
        let z = -16.6 + i as f32 * 0.82;
        mesh.push_box(Mat4::from_translation(Vec3::new(-1.85, 1.4, z)), Vec3::new(0.16, 1.45, 0.24), umbilical_ring);
        mesh.push_box(Mat4::from_translation(Vec3::new(1.85, 1.4, z)), Vec3::new(0.16, 1.45, 0.24), umbilical_ring);
        mesh.push_box(Mat4::from_translation(Vec3::new(0.0, 2.82, z)), Vec3::new(1.95, 0.16, 0.24), umbilical_ring);
        if i % 2 == 0 {
            add.push_box(
                Mat4::from_translation(Vec3::new(0.0, 2.68, z)),
                Vec3::new(0.62, 0.04, 0.08),
                [0.48 * strobe, 0.34 * strobe, 1.0 * strobe, 1.0],
            );
        }
    }

    let cb = m.cockpit_bounds;
    let cw = (cb.max[0] - cb.min[0]) * 0.5;
    let ch = (cb.max[1] - cb.min[1]) * 0.5;
    let cz = (cb.min[2] + cb.max[2]) * 0.5;
    let cl = (cb.max[2] - cb.min[2]) * 0.5;
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, -0.06, cz)), Vec3::new(cw, 0.06, cl), grime_floor);
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, cb.max[1], cz)), Vec3::new(cw, 0.10, cl), soot_wall);
    mesh.push_box(Mat4::from_translation(Vec3::new(-cw, ch, cz)), Vec3::new(0.14, ch, cl), soot_wall);
    mesh.push_box(Mat4::from_translation(Vec3::new(cw, ch, cz)), Vec3::new(0.14, ch, cl), soot_wall);
    for &(sx, sz) in &[(-1.35, -8.8), (1.35, -8.8), (-1.85, -6.6), (1.85, -6.6)] {
        mesh.push_box(Mat4::from_translation(Vec3::new(sx, 0.48, sz)), Vec3::new(0.36, 0.42, 0.36), rust);
        mesh.push_box(Mat4::from_translation(Vec3::new(sx, 0.92, sz + 0.24)), Vec3::new(0.36, 0.48, 0.08), soot_wall);
    }
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, 0.72, -9.85)), Vec3::new(2.55, 0.55, 0.42), rib_steel);
    add.push_box(Mat4::from_translation(Vec3::new(-1.1, 1.08, -9.55)), Vec3::new(0.55, 0.16, 0.04), amber_glow);
    add.push_box(Mat4::from_translation(Vec3::new(1.1, 1.08, -9.55)), Vec3::new(0.55, 0.16, 0.04), crt_green);

    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, -0.06, -1.5)), Vec3::new(1.85, 0.06, 2.0), grime_floor);
    mesh.push_box(Mat4::from_translation(Vec3::new(-1.85, 1.5, -1.5)), Vec3::new(0.14, 1.5, 2.0), soot_wall);
    mesh.push_box(Mat4::from_translation(Vec3::new(1.85, 1.5, -1.5)), Vec3::new(0.14, 1.5, 2.0), soot_wall);
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, 3.0, -1.5)), Vec3::new(1.9, 0.12, 2.0), soot_wall);

    let kb = m.cargo_bay_bounds;
    let kw = (kb.max[0] - kb.min[0]) * 0.5;
    let kh = (kb.max[1] - kb.min[1]) * 0.5;
    let kz = (kb.min[2] + kb.max[2]) * 0.5;
    let kl = (kb.max[2] - kb.min[2]) * 0.5;
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, -0.06, kz)), Vec3::new(kw, 0.06, kl), grime_floor);
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, kb.max[1], kz)), Vec3::new(kw, 0.16, kl), soot_wall);
    mesh.push_box(Mat4::from_translation(Vec3::new(-kw, kh, kz)), Vec3::new(0.18, kh, kl), rust);
    mesh.push_box(Mat4::from_translation(Vec3::new(kw, kh, kz)), Vec3::new(0.18, kh, kl), rust);
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, kh, kb.max[2])), Vec3::new(kw, kh, 0.22), soot_wall);

    for i in 0..5 {
        let rz = kb.min[2] + 2.2 + i as f32 * 3.1;
        mesh.push_box(Mat4::from_translation(Vec3::new(-kw + 0.36, kh, rz)), Vec3::new(0.28, kh, 0.34), rib_steel);
        mesh.push_box(Mat4::from_translation(Vec3::new(kw - 0.36, kh, rz)), Vec3::new(0.28, kh, 0.34), rib_steel);
        mesh.push_box(Mat4::from_translation(Vec3::new(0.0, kb.max[1] - 0.35, rz)), Vec3::new(kw, 0.26, 0.34), rib_steel);
        add.push_box(
            Mat4::from_translation(Vec3::new(0.0, kb.max[1] - 0.65, rz)),
            Vec3::new(1.2, 0.06, 0.12),
            [amber_glow[0] * strobe, amber_glow[1] * strobe, amber_glow[2] * strobe, 1.0],
        );
    }
    mesh.push_box(Mat4::from_translation(Vec3::new(0.0, 4.9, 9.6)), Vec3::new(kw - 0.5, 0.22, 0.42), rib_steel);
}

#[allow(clippy::too_many_arguments)]
fn build_dynamic_ship_fixtures(
    mesh: &mut MeshBuilder,
    add: &mut MeshBuilder,
    m: &BoardingLayoutManifest,
    door_open: f32,
    recorder_sliced: bool,
    draw_proc_door_leaves: bool,
    time: f32,
    fs: bool,
) {
    let dp = Vec3::from_array(m.cockpit_door_pos);
    if draw_proc_door_leaves {
        let slide = door_open.clamp(0.0, 1.0) * 1.35;
        let leaf_col = if fs { [0.22, 0.20, 0.36, 0.0] } else { [0.34, 0.30, 0.28, 0.0] };
        mesh.push_box(
            Mat4::from_translation(dp + Vec3::new(-0.72 - slide, 1.38, 0.0)),
            Vec3::new(0.70, 1.36, 0.14),
            leaf_col,
        );
        mesh.push_box(
            Mat4::from_translation(dp + Vec3::new(0.72 + slide, 1.38, 0.0)),
            Vec3::new(0.70, 1.36, 0.14),
            leaf_col,
        );
    }
    let status_col = if door_open > 0.5 {
        [0.24, 1.0, 0.52, 1.0]
    } else {
        let p = 0.65 + 0.35 * (time * 4.5).sin();
        [1.0 * p, 0.54 * p, 0.16 * p, 1.0]
    };
    add.push_box(Mat4::from_translation(dp + Vec3::new(0.0, 2.86, -0.18)), Vec3::new(0.45, 0.08, 0.06), status_col);

    let rec_col = if recorder_sliced {
        [0.24, 1.0, 0.56, 1.0]
    } else {
        [0.26, 0.88, 1.0, 1.0]
    };
    add.push_box(
        Mat4::from_translation(Vec3::new(m.flight_recorder_pos[0], 1.12, m.flight_recorder_pos[2])),
        Vec3::new(0.24, 0.12, 0.06),
        rec_col,
    );
}

pub(crate) fn emit_companion_figure(
    mesh: &mut MeshBuilder,
    add: &mut MeshBuilder,
    cid: CompanionId,
    pos: Vec3,
    yaw: f32,
    fs: bool,
) {
    let body = if fs { [0.24, 0.52, 0.78] } else { cid.body_rgb() };
    let acc = cid.accent_rgb();
    let base = Mat4::from_rotation_translation(Quat::from_rotation_y(yaw), pos);
    match cid {
        CompanionId::T3M4 => {
            mesh.push_box(base * Mat4::from_translation(Vec3::new(0.0, 0.45, 0.0)), Vec3::new(0.30, 0.34, 0.26), [body[0], body[1], body[2], 0.0]);
            mesh.push_box(base * Mat4::from_translation(Vec3::new(0.0, 0.84, 0.0)), Vec3::new(0.22, 0.13, 0.22), [acc[0], acc[1], acc[2], 0.0]);
            add.push_box(base * Mat4::from_translation(Vec3::new(0.0, 0.86, 0.23)), Vec3::new(0.08, 0.05, 0.03), [0.26, 0.88, 1.0, 1.0]);
        }
        CompanionId::G0T0 => {
            mesh.push_frustum_z(
                base * Mat4::from_translation(Vec3::new(0.0, 1.38, 0.0)),
                -0.28,
                0.28,
                0.28,
                0.28,
                12,
                [body[0], body[1], body[2], 0.0],
            );
            add.push_box(base * Mat4::from_translation(Vec3::new(0.0, 1.38, 0.30)), Vec3::new(0.13, 0.05, 0.04), [acc[0], acc[1], acc[2], 1.0]);
        }
        _ => {
            emit_humanoid(mesh, add, pos, yaw, body, acc, SpeciesKind::Human, false, false);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_humanoid(
    mesh: &mut MeshBuilder,
    add: &mut MeshBuilder,
    pos: Vec3,
    yaw: f32,
    body_rgb: [f32; 3],
    acc_rgb: [f32; 3],
    species: SpeciesKind,
    weapon_drawn: bool,
    is_lightsaber: bool,
) {
    let base = Mat4::from_rotation_translation(Quat::from_rotation_y(yaw), pos);
    let bcol = [body_rgb[0], body_rgb[1], body_rgb[2], 0.0];
    let acol = [acc_rgb[0], acc_rgb[1], acc_rgb[2], 0.0];
    let scale_h = match species {
        SpeciesKind::Trandoshan | SpeciesKind::Ithorian => 1.12,
        _ => 1.0,
    };

    mesh.push_box(base * Mat4::from_translation(Vec3::new(-0.14, 0.42 * scale_h, 0.0)), Vec3::new(0.10, 0.42 * scale_h, 0.11), bcol);
    mesh.push_box(base * Mat4::from_translation(Vec3::new(0.14, 0.42 * scale_h, 0.0)), Vec3::new(0.10, 0.42 * scale_h, 0.11), bcol);
    mesh.push_box(base * Mat4::from_translation(Vec3::new(0.0, 1.12 * scale_h, 0.0)), Vec3::new(0.26, 0.34 * scale_h, 0.15), bcol);
    mesh.push_box(base * Mat4::from_translation(Vec3::new(0.0, 1.14 * scale_h, 0.16)), Vec3::new(0.17, 0.22 * scale_h, 0.03), acol);
    mesh.push_box(base * Mat4::from_translation(Vec3::new(-0.32, 1.06 * scale_h, 0.06)), Vec3::new(0.075, 0.28, 0.085), bcol);
    mesh.push_box(base * Mat4::from_translation(Vec3::new(0.32, 1.06 * scale_h, 0.08)), Vec3::new(0.075, 0.28, 0.085), bcol);

    let head_y = 1.60 * scale_h;
    match species {
        SpeciesKind::Trandoshan => {
            mesh.push_box(base * Mat4::from_translation(Vec3::new(0.0, head_y, 0.05)), Vec3::new(0.14, 0.14, 0.20), [0.34, 0.48, 0.24, 0.0]);
        }
        SpeciesKind::Aqualish => {
            mesh.push_box(base * Mat4::from_translation(Vec3::new(0.0, head_y, 0.02)), Vec3::new(0.15, 0.15, 0.15), [0.26, 0.20, 0.20, 0.0]);
            mesh.push_box(base * Mat4::from_translation(Vec3::new(-0.07, head_y - 0.11, 0.17)), Vec3::new(0.025, 0.08, 0.035), [0.88, 0.84, 0.72, 0.0]);
            mesh.push_box(base * Mat4::from_translation(Vec3::new(0.07, head_y - 0.11, 0.17)), Vec3::new(0.025, 0.08, 0.035), [0.88, 0.84, 0.72, 0.0]);
        }
        SpeciesKind::Twilek => {
            mesh.push_box(base * Mat4::from_translation(Vec3::new(0.0, head_y, 0.0)), Vec3::new(0.13, 0.14, 0.13), acol);
            mesh.push_box(base * Mat4::from_translation(Vec3::new(-0.11, head_y - 0.22, -0.13)), Vec3::new(0.045, 0.26, 0.05), acol);
            mesh.push_box(base * Mat4::from_translation(Vec3::new(0.11, head_y - 0.22, -0.13)), Vec3::new(0.045, 0.26, 0.05), acol);
        }
        SpeciesKind::Ithorian => {
            mesh.push_box(base * Mat4::from_translation(Vec3::new(0.0, head_y + 0.07, 0.12)), Vec3::new(0.11, 0.20, 0.18), [0.56, 0.42, 0.30, 0.0]);
        }
        SpeciesKind::Duros => {
            mesh.push_box(base * Mat4::from_translation(Vec3::new(0.0, head_y + 0.02, 0.0)), Vec3::new(0.14, 0.18, 0.15), [0.28, 0.48, 0.64, 0.0]);
        }
        _ => {
            mesh.push_box(base * Mat4::from_translation(Vec3::new(0.0, head_y, 0.0)), Vec3::new(0.13, 0.14, 0.13), [0.76, 0.62, 0.52, 0.0]);
        }
    }

    if weapon_drawn {
        if is_lightsaber {
            add.push_box(
                base * Mat4::from_translation(Vec3::new(0.36, 1.28, 0.44)) * Mat4::from_rotation_x(0.45),
                Vec3::new(0.026, 0.52, 0.026),
                [0.24, 0.94, 1.0, 1.0],
            );
        } else {
            mesh.push_box(
                base * Mat4::from_translation(Vec3::new(0.32, 1.08 * scale_h, 0.34)),
                Vec3::new(0.05, 0.07, 0.34),
                [0.18, 0.20, 0.24, 0.0],
            );
        }
    }
}

pub(crate) fn draw_kotor_box(hud: &mut Hud2D, x: f32, y: f32, w: f32, h: f32, border_col: [f32; 4]) {
    hud.rect(x, y, w, h, [0.02, 0.05, 0.09, 0.90]);
    hud.rect_outline(x, y, w, h, 1.8, border_col);
    hud.rect(x + 2.0, y + 2.0, w - 4.0, 3.0, [border_col[0], border_col[1], border_col[2], 0.65]);
}

fn count_wrapped_lines(hud: &Hud2D, max_w: f32, scale: f32, text: &str) -> usize {
    let mut lines = 0usize;
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let cand = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && hud.measure_text_px(scale, &cand) > max_w {
                lines += 1;
                line = word.to_string();
            } else {
                line = cand;
            }
        }
        if !line.is_empty() {
            lines += 1;
        }
    }
    lines
}

pub(crate) fn draw_wrapped_text(
    hud: &mut Hud2D,
    x: f32,
    y: f32,
    max_w: f32,
    scale: f32,
    line_h: f32,
    col: [f32; 4],
    text: &str,
) -> f32 {
    let mut cur_y = y;
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let cand = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && hud.measure_text_px(scale, &cand) > max_w {
                hud.text(x, cur_y, scale, col, &line);
                cur_y += line_h;
                line = word.to_string();
            } else {
                line = cand;
            }
        }
        if !line.is_empty() {
            hud.text(x, cur_y, scale, col, &line);
            cur_y += line_h;
        }
    }
    cur_y
}

// =================================================================================================
// 10. Unit Tests (`cargo test -p tsl-render --lib space_boarding`)
// =================================================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_json_parses_custom_coordinates_and_falls_back_cleanly() {
        let sample = r#"{
            "version": 2,
            "coord_system": "right_handed_y_up_gltf",
            "glb_file": "pirate_freighter_interior.glb",
            "umbilical_entry_pos": [0.5, 0.0, -15.0],
            "player_spawn_pos": [0.0, 0.0, -11.5],
            "party_spawn_positions": [[-1.2, 0.0, -12.8], [1.2, 0.0, -12.8]],
            "cockpit_door_pos": [0.0, 0.0, -3.2],
            "leader_pos": [0.0, 0.0, 9.6],
            "crew_lineup_positions": [
                [-4.0, 0.0, 11.2],
                [-2.0, 0.0, 11.2],
                [0.0, 0.0, 11.6],
                [2.0, 0.0, 11.2],
                [4.0, 0.0, 11.2]
            ],
            "camera_presets": {
                "force_sight_lineup": { "pos": [0.0, 2.5, 4.5], "target": [0.0, 1.4, 11.5], "fov_deg": 66.0 }
            }
        }"#;
        let parsed = BoardingLayoutManifest::from_json_str(sample).expect("valid JSON manifest");
        assert_eq!(parsed.version, 2);
        assert_eq!(parsed.leader_pos, [0.0, 0.0, 9.6]);
        assert_eq!(parsed.crew_lineup_positions[0], [-4.0, 0.0, 11.2]);
        assert_eq!(parsed.camera_presets.force_sight_lineup.fov_deg, 66.0);
        let clamped = parsed.clamp_walk_pos(Vec3::new(0.0, 0.0, -6.0), Vec3::new(0.0, 0.0, 5.0), true);
        assert!(clamped.z < parsed.cockpit_door_pos[2], "locked door must stop walk into cargo bay");
    }

    #[test]
    fn party_selection_cockpit_walk_and_force_sight_lawgiver_resolution() {
        let mut st = BoardingState::new_headless(StarfighterMission::TelosExchangeAmbush, true);
        assert_eq!(st.phase, BoardingPhase::UmbilicalBreachIntro);
        assert_eq!(st.frigate_name, "IRON LEDGER");

        st.handle_key_pressed(KeyCode::Enter);
        assert_eq!(st.phase, BoardingPhase::PartySelect);

        // Default pre-selection is [Atton, Hk47]; toggle T3M4 -> [Hk47, T3M4], then Visas -> [T3M4, Visas]
        assert!(st.toggle_companion(CompanionId::T3M4));
        assert!(st.toggle_companion(CompanionId::Visas));
        assert_eq!(st.picked_party, vec![CompanionId::T3M4, CompanionId::Visas]);
        // Toggle Visas off -> confirm_party must reject until 2 selected!
        assert!(!st.toggle_companion(CompanionId::Visas));
        assert!(!st.confirm_party());
        assert!(st.toggle_companion(CompanionId::Visas));
        assert!(st.confirm_party());
        assert_eq!(st.phase, BoardingPhase::CockpitWalk);
        assert!(st.has_companion(CompanionId::T3M4));
        assert!(st.has_companion(CompanionId::Visas));

        // 3rd-person walk aft toward blast door -> auto-unseals door -> walk into Cargo Bay triggers confrontation!
        let z0 = st.player_pos.z;
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyW);
        for _ in 0..95 {
            st.step(1.0 / 30.0, &keys);
            if st.phase == BoardingPhase::CargoBayConfrontation {
                break;
            }
        }
        assert!(st.player_pos.z > z0);
        assert_eq!(
            st.phase,
            BoardingPhase::CargoBayConfrontation,
            "walking through open airlock into Cargo Bay must automatically trigger pirate leader confrontation!"
        );
        assert_eq!(st.dialogue_shot, DialogueCameraShot::LeaderCloseup);
        st.cycle_dialogue_shot();
        assert_eq!(st.dialogue_shot, DialogueCameraShot::ExileReverse);

        assert!(st.slice_cockpit_flight_recorder());
        assert_eq!(st.crew[0].name, "Capt. Skarrk Vess");
        assert_eq!(st.crew[0].species_label, "Trandoshan");

        st.choose_dialogue_reply(0);
        assert_eq!(st.phase, BoardingPhase::ForceSightLineup);
        assert!(st.force_sight_active);

        let red_cnt = st.crew.iter().filter(|c| c.aura == CrewAura::CrimsonGuilty).count();
        let grey_cnt = st.crew.iter().filter(|c| c.aura == CrewAura::GreyAccomplice).count();
        let blue_cnt = st.crew.iter().filter(|c| c.aura == CrewAura::BlueInnocent).count();
        assert_eq!((red_cnt, grey_cnt, blue_cnt), (3, 1, 2));

        st.apply_lawgiver_preset();
        let out = st.commit_lineup_judgment().expect("must yield outcome");
        assert_eq!(out, BoardingOutcome::ForceSightLawgiver);
        assert_eq!(st.phase, BoardingPhase::ResolutionSummary);

        let res = st.result().expect("must build BoardingResult");
        assert_eq!(res.kills_guilty, 3);
        assert_eq!(res.kills_innocent, 0);
        assert_eq!(res.detained_count, 1);
        assert_eq!(res.released_count, 2);
        assert_eq!(res.undivided_points, 1);
        assert!(res.credits_delta >= 3400);
        st.handle_key_pressed(KeyCode::Enter);
        assert!(st.is_finished());
    }

    #[test]
    fn rpg_preselected_party_skips_standalone_party_picker() {
        let mut st = BoardingState::new_with_assets(
            StarfighterMission::TelosExchangeAmbush,
            true,
            Some([CompanionId::Hk47, CompanionId::Mandalore]),
            BoardingLayoutManifest::default(),
            None,
            None,
            HashMap::new(),
            false,
        );
        assert_eq!(st.phase, BoardingPhase::UmbilicalBreachIntro);
        st.handle_key_pressed(KeyCode::Enter);
        assert_eq!(
            st.phase,
            BoardingPhase::CockpitWalk,
            "when vanilla gui_party pre-selected companions, skip standalone PartySelect straight into 3rd-person CockpitWalk"
        );
        assert_eq!(st.selected_party, [CompanionId::Hk47, CompanionId::Mandalore]);
    }

    #[test]
    fn force_sight_merciful_and_flawed_verdicts_branch_accurately() {
        let mut st_m = BoardingState::new_headless(StarfighterMission::TelosExchangeAmbush, true);
        st_m.handle_key_pressed(KeyCode::Enter);
        assert!(st_m.confirm_party());
        st_m.breach_cargo_bay_door();
        st_m.choose_dialogue_reply(0);
        st_m.apply_merciful_preset();
        assert_eq!(st_m.commit_lineup_judgment(), Some(BoardingOutcome::ForceSightMerciful));
        let rm = st_m.result().unwrap();
        assert_eq!(rm.kills_guilty, 0);
        assert_eq!(rm.kills_innocent, 0);
        assert!(rm.light_delta >= 14);

        let mut st_f = BoardingState::new_headless(StarfighterMission::TelosExchangeAmbush, true);
        st_f.handle_key_pressed(KeyCode::Enter);
        assert!(st_f.confirm_party());
        st_f.breach_cargo_bay_door();
        st_f.choose_dialogue_reply(0);
        st_f.apply_lawgiver_preset();
        st_f.set_crew_verdict(4, CrewVerdict::Execute);
        assert_eq!(st_f.commit_lineup_judgment(), Some(BoardingOutcome::ForceSightFlawed));
        let rf = st_f.result().unwrap();
        assert_eq!(rf.kills_innocent, 1);
        assert!(rf.dark_delta >= 12);
    }

    #[test]
    fn arrest_persuade_and_dark_side_slaughter_skirmish_paths_and_secondary_casts() {
        let mut st_a = BoardingState::new_headless(StarfighterMission::TelosExchangeAmbush, true);
        st_a.handle_key_pressed(KeyCode::Enter);
        st_a.toggle_companion(CompanionId::Mandalore);
        st_a.toggle_companion(CompanionId::BaoDur);
        assert!(st_a.confirm_party());
        st_a.breach_cargo_bay_door();
        st_a.choose_dialogue_reply(1);
        assert_eq!(st_a.confront_node, ConfrontNode::ArrestCheck);
        st_a.choose_dialogue_reply(0);
        assert_eq!(st_a.result().unwrap().outcome, BoardingOutcome::ArrestedAllForTsf);
        assert!(st_a.result().unwrap().light_delta >= 16);

        let mut st_d = BoardingState::new_headless(StarfighterMission::NarShaddaaConvoy, true);
        assert_eq!(st_d.frigate_name, "LEDGER-1");
        assert_eq!(st_d.crew[0].name, "Capt. Vorko Drell");
        assert_eq!(st_d.crew[0].species_label, "Aqualish");
        st_d.handle_key_pressed(KeyCode::Enter);
        assert!(st_d.confirm_party());
        st_d.breach_cargo_bay_door();
        st_d.choose_dialogue_reply(2);
        st_d.choose_dialogue_reply(0);
        assert_eq!(st_d.phase, BoardingPhase::BoardingSkirmish);
        for _ in 0..8 {
            st_d.skirmish_player_strike(true);
            if st_d.phase == BoardingPhase::ResolutionSummary {
                break;
            }
        }
        assert_eq!(st_d.phase, BoardingPhase::ResolutionSummary);
        assert_eq!(st_d.result().unwrap().outcome, BoardingOutcome::KilledAllAndLooted);

        let st_h = BoardingState::new_headless(StarfighterMission::NalHuttaYachtHeist, true);
        assert_eq!(st_h.frigate_name, "GILDED TITHE");
        assert_eq!(st_h.crew[0].name, "Capt. Sssk-Mor");
    }

    #[test]
    fn all_phases_emit_valid_3d_2d_scenes_and_strict_ascii_text() {
        let mut st = BoardingState::new_headless(StarfighterMission::TelosExchangeAmbush, true);
        for c in &st.crew {
            assert!(c.name.is_ascii() && c.spoken_alibi.is_ascii() && c.force_sight_truth.is_ascii() && c.visas_insight.is_ascii());
        }
        for mode in ["umbilical", "party", "cockpit", "confront", "confront_reverse", "forcesight", "skirmish", "summary"] {
            st.setup_qa_shot(mode);
            let (cam, tgt, fov) = st.active_camera_pose();
            assert!(cam.is_finite() && tgt.is_finite() && fov > 20.0);
            let (_, _, v3, va, v2) = st.build_scene(16.0 / 9.0, (1280, 720));
            assert!(v3.len() > 200, "mode {mode} must emit rich 3D geometry");
            assert!(v2.len() > 100, "mode {mode} must emit 2D KOTOR II HUD");
            if mode == "forcesight" {
                assert!(va.len() > 600, "Force Sight mode must emit vibrant 3D alignment auras");
            }
        }
    }

    #[test]
    fn gamepad_controls_drive_full_boarding_flow_end_to_end() {
        let mut st = BoardingState::new_headless(StarfighterMission::TelosExchangeAmbush, true);
        let pad_a = PadFrame { buttons: 1 << pad_btn::A, ..Default::default() };
        let pad_start = PadFrame { buttons: 1 << pad_btn::START, ..Default::default() };
        let pad_y = PadFrame { buttons: 1 << pad_btn::Y, ..Default::default() };

        st.handle_pad(&pad_a, 0, None);
        assert_eq!(st.phase, BoardingPhase::PartySelect);
        st.handle_pad(&pad_start, 0, None);
        assert_eq!(st.phase, BoardingPhase::CockpitWalk);
        st.handle_pad(&pad_y, 0, None);
        assert!(st.flight_recorder_sliced);
        st.handle_pad(&pad_start, 0, None);
        assert_eq!(st.phase, BoardingPhase::CargoBayConfrontation);
        st.handle_pad(&pad_a, 0, None);
        assert_eq!(st.phase, BoardingPhase::ForceSightLineup);
        st.handle_pad(&pad_y, 0, None);
        st.handle_pad(&pad_start, 0, None);
        assert_eq!(st.phase, BoardingPhase::ResolutionSummary);
        assert_eq!(st.result().unwrap().outcome, BoardingOutcome::ForceSightLawgiver);
        st.handle_pad(&pad_a, 0, None);
        assert!(st.is_finished());
    }

    #[test]
    fn real_freighter_manifest_and_glb_load_with_exact_walkable_alignment() {
        let Some(manifest_path) = find_interior_file("layout_manifest.json")
            .or_else(|| find_interior_file("pirate_freighter_manifest.json"))
        else {
            panic!("layout_manifest.json should exist in assets/space_interiors/");
        };
        let raw = fs::read_to_string(&manifest_path).expect("read manifest json");
        let manifest = BoardingLayoutManifest::from_json_str(&raw).expect("parse manifest");
        assert_eq!(manifest.glb_file, "pirate_freighter_interior.glb");
        assert!(manifest.is_walkable(manifest.player_spawn_pos[0], manifest.player_spawn_pos[2]));
        assert!(manifest.is_walkable(manifest.leader_pos[0], manifest.leader_pos[2]));
        for (i, pos) in manifest.crew_lineup_positions.iter().enumerate() {
            assert!(manifest.is_walkable(pos[0], pos[2]), "crew lineup slot {i} must be walkable");
        }
        let st = BoardingState::new(StarfighterMission::TelosExchangeAmbush, true);
        assert!(st.has_loaded_glb());
        let tri_count: usize = st.interior_model().unwrap().batches.iter().map(|b| b.verts.len() / 3).sum();
        assert!(tri_count >= 40_000, "expected >=40k-tri freighter GLB, got {tri_count} tris");
        assert!(!st.interior_textures().is_empty());

        // Verify ALL 12 sculpted character GLBs in assets/space_characters/ load cleanly with Cycles PBR!
        let char_lib = SpaceCharacterLib::global();
        assert!(
            find_character_file("characters_manifest.json").is_some(),
            "characters_manifest.json must exist in assets/space_characters/"
        );
        assert_eq!(
            char_lib.loaded_count(),
            CharacterModelKey::ALL.len(),
            "all 12 sculpted character GLBs must load cleanly from assets/space_characters/"
        );
        for &ckey in &CharacterModelKey::ALL {
            let loaded = char_lib
                .models
                .get(&ckey)
                .unwrap_or_else(|| panic!("missing loaded character model for {ckey:?}"));
            let c_tris: usize = loaded.model.batches.iter().map(|b| b.verts.len() / 3).sum();
            assert!(
                c_tris >= 7_000,
                "character {ckey:?} expected >= 7000 sculpted tris, got {c_tris}"
            );
            assert!(loaded.meta.eye_height >= 1.2 && loaded.meta.eye_height <= 2.1);
            assert!(loaded.meta.height >= 1.2 && loaded.meta.height <= 2.3);
        }
        assert!(
            char_lib.textures.len() >= 24,
            "expected >= 24 decoded Cycles PBR textures across all 12 sculpted characters, got {}",
            char_lib.textures.len()
        );
    }

    #[test]
    fn force_sight_lineup_has_six_distinct_screen_ordered_positions_and_unobstructed_umbilical_camera() {
        let mut st = BoardingState::new(StarfighterMission::TelosExchangeAmbush, true);

        st.setup_qa_shot("forcesight");
        let (cam, tgt, fov_deg) = st.active_camera_pose();
        let vp = Mat4::perspective_rh(fov_deg.to_radians(), 16.0 / 9.0, 0.15, 220.0)
            * Mat4::look_at_rh(cam, tgt, Vec3::Y);
        let mut ndc_xs = Vec::with_capacity(6);
        for m in &st.crew {
            let p = st.lineup_display_pos(m);
            assert!(st.manifest.is_walkable(p.x, p.z));
            let clip = vp * (p + Vec3::new(0.0, 1.2, 0.0)).extend(1.0);
            assert!(clip.w > 1.0);
            let ndc_x = clip.x / clip.w;
            assert!(ndc_x.abs() < 0.92);
            ndc_xs.push(ndc_x);
        }
        for i in 0..5 {
            let gap = ndc_xs[i + 1] - ndc_xs[i];
            assert!(gap > 0.14, "slot {}..{} gap={gap:.3} ({ndc_xs:?})", i + 1, i + 2);
        }

        // UmbilicalBreachIntro must keep camera completely unobstructed!
        st.setup_qa_shot("umbilical");
        let (u_cam, _, _) = st.active_camera_pose();
        let (_, _, v3, _, _) = st.build_scene(16.0 / 9.0, (1920, 1080));
        for v in &v3 {
            let d = Vec3::from_array(v.pos).distance(u_cam);
            assert!(d > 1.5, "umbilical camera clipped by vertex at dist={d:.2}m");
        }

        // CockpitWalk 3rd-person follow camera must sit >=2.2m behind Exile with all 3 sculpted
        // party members (Exile + Atton + HK-47) cleanly projected inside the viewport!
        st.setup_qa_shot("cockpit");
        let (c_cam, c_tgt, c_fov) = st.active_camera_pose();
        let cam_dist = Vec3::new(c_cam.x, 0.0, c_cam.z).distance(Vec3::new(st.player_pos.x, 0.0, st.player_pos.z));
        assert!(
            cam_dist >= 2.2,
            "CockpitWalk 3rd-person camera collapsed too close to Exile: dist={cam_dist:.2}m (cam={c_cam:?}, player={:?})",
            st.player_pos
        );
        let c_vp = Mat4::perspective_rh(c_fov.to_radians(), 16.0 / 9.0, 0.15, 220.0)
            * Mat4::look_at_rh(c_cam, c_tgt, Vec3::Y);
        let squad_pts = [st.player_pos, st.companion_positions[0], st.companion_positions[1]];
        let mut squad_ndc_x = Vec::with_capacity(3);
        for (i, sp) in squad_pts.iter().enumerate() {
            let clip = c_vp * (*sp + Vec3::new(0.0, 1.0, 0.0)).extend(1.0);
            assert!(clip.w > 1.8, "CockpitWalk squad member {i} too close or behind camera (w={:.2})", clip.w);
            let nx = clip.x / clip.w;
            let ny = clip.y / clip.w;
            assert!(nx.abs() < 0.80 && ny.abs() < 0.85, "CockpitWalk squad member {i} out of frame ({nx:.2}, {ny:.2})");
            squad_ndc_x.push(nx);
        }
        squad_ndc_x.sort_by(|a, b| a.total_cmp(b));
        assert!(
            squad_ndc_x[1] - squad_ndc_x[0] > 0.25 && squad_ndc_x[2] - squad_ndc_x[1] > 0.25,
            "CockpitWalk 3rd-person squad members must be clearly separated on screen: {squad_ndc_x:?}"
        );
    }
}
