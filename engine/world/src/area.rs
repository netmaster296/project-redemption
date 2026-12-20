//! CSWSArea (0x338 bytes): CSWSArea::LoadAreaHeader reads the area's own fields from
//! its ARE.
//!
//! Modelled: the header's fields. Not yet (flagged): the expansion list, the party's follow
//! state, the room arrays and their part sounds (InitializeRoomAudioParams), the module's map
//! from the Map struct.

use crate::gff::{Reader, Reads};
use crate::loc::{Loc, Talk};
use crate::object::{ObjectId, resref_of_text, resref_text};

/// A sun or moon's light and fog (ARE "Sun..." and "Moon..." fields).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Light {
    pub ambient: u32,
    pub diffuse: u32,
    pub fog_color: u32,
    /// Float bits.
    pub fog_near: u32,
    pub fog_far: u32,
    pub fog_on: u8,
    pub shadows: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grass {
    pub diffuse: u32,
    pub ambient: u32,
    pub emissive: u32,
    /// Float bits.
    pub density: u32,
    pub quad_size: u32,
    /// Lower left, lower right, upper left, upper right (float bits).
    pub probabilities: [u32; 4],
    /// Lowercased; "grass" when the ARE names none.
    pub texture: [u8; 16],
}

/// One of the three dirt layers (DirtyARGBOne...).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dirt {
    pub argb: u32,
    pub size: u32,
    pub formula: u32,
    pub func: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    pub id: ObjectId,
    /// ID, Creator_ID and Version.
    pub ids: [u32; 3],
    pub comments: Vec<u8>,
    /// OnHeartbeat, OnUserDefined, OnEnter, OnExit.
    pub scripts: [Vec<u8>; 4],
    pub name: Loc,
    /// Lowercased.
    pub tag: Vec<u8>,
    /// Bit 0: interior (no weather).
    pub flags: u32,
    pub camera_style: u32,
    /// Lowercased.
    pub default_env_map: [u8; 16],
    pub party_follows: u32,
    pub unescapable: u32,
    pub disable_transit: u32,
    pub restrict_mode: u32,
    pub chance_rain: u8,
    pub chance_snow: u8,
    pub chance_fog: u32,
    pub chance_lightning: u8,
    pub wind_power: u8,
    pub moon: Light,
    pub sun: Light,
    pub day_night_cycle: u32,
    pub is_night: u32,
    pub dyn_ambient: u32,
    pub no_rest: u32,
    pub shadow_opacity: u8,
    pub lighting_scheme: u8,
    pub mod_spot_check: u32,
    pub mod_listen_check: u32,
    pub has_mini_game: u32,
    pub load_screen_id: u16,
    pub grass: Grass,
    /// Float bits.
    pub alpha_test: u32,
    pub room_count: u32,
    pub stealth_xp_max: u32,
    pub stealth_xp_current: u32,
    pub stealth_xp_loss: u32,
    pub stealth_xp_enabled: u32,
    pub dirt: [Dirt; 3],
    pub trans_pending: u32,
    pub trans_pend_next: u8,
    pub trans_pend_current: u8,
    pub current_weather: u8,
    pub weather_started: u32,
    /// Not the game's: the ARE had an expansion list, which isn't modelled.
    pub expansion_pending: bool,
}

/// A fog distance: a negative one becomes 0 (a NaN stays).
fn fog(bits: u32) -> u32 {
    if f32::from_bits(bits) < 0.0 { 0 } else { bits }
}

impl Area {
    /// CSWSArea::CSWSArea and CSWArea::CSWArea: all zero but the day and
    /// night cycle (1) and the shadow opacity (0x32). (The header's IDs are a fresh 12-byte
    /// allocation the header always sets.)
    pub fn new(id: ObjectId) -> Area {
        Area {
            id,
            ids: [0; 3],
            comments: Vec::new(),
            scripts: Default::default(),
            name: Loc::default(),
            tag: Vec::new(),
            flags: 0,
            camera_style: 0,
            default_env_map: [0; 16],
            party_follows: 0,
            unescapable: 0,
            disable_transit: 0,
            restrict_mode: 0,
            chance_rain: 0,
            chance_snow: 0,
            chance_fog: 0,
            chance_lightning: 0,
            wind_power: 0,
            moon: Light::default(),
            sun: Light::default(),
            day_night_cycle: 1,
            is_night: 0,
            dyn_ambient: 0,
            no_rest: 0,
            shadow_opacity: 0x32,
            lighting_scheme: 0,
            mod_spot_check: 0,
            mod_listen_check: 0,
            has_mini_game: 0,
            load_screen_id: 0,
            grass: Grass::default(),
            alpha_test: 0,
            room_count: 0,
            stealth_xp_max: 0,
            stealth_xp_current: 0,
            stealth_xp_loss: 0,
            stealth_xp_enabled: 0,
            dirt: [Dirt::default(); 3],
            trans_pending: 0,
            trans_pend_next: 0,
            trans_pend_current: 0,
            current_weather: 0,
            weather_started: 0,
            expansion_pending: false,
        }
    }

    pub fn load_header<R: Reader + ?Sized>(&mut self, r: &R, s: u32, talk: &dyn Talk) -> u32 {
        self.ids = [r.int(s, "ID", 0).1, r.int(s, "Creator_ID", 0).1, r.dword(s, "Version", 0).1];
        self.comments = r.text(s, "Comments", b"").1;
        if r.list(s, b"Expansion_List").is_some_and(|l| r.list_count(&l) != 0) {
            self.expansion_pending = true;
        }
        for (i, label) in ["OnHeartbeat", "OnUserDefined", "OnEnter", "OnExit"].into_iter().enumerate() {
            self.scripts[i] = resref_text(&r.resref(s, label.as_bytes(), [0; 16]).1);
        }
        self.name = Loc::read(r, s, "Name", &Loc::default(), talk).1;
        self.tag = r.text(s, "Tag", b"").1.to_ascii_lowercase();
        self.flags = r.dword(s, "Flags", 0).1;
        self.camera_style = r.int(s, "CameraStyle", 0).1;
        self.default_env_map = r.resref(s, b"DefaultEnvMap", [0; 16]).1.map(|b| b.to_ascii_lowercase());
        // The party's follow state: not modelled.
        self.party_follows = 1;
        self.unescapable = r.byte(s, "Unescapable", self.unescapable as u8).1 as u32;
        self.disable_transit = r.byte(s, "DisableTransit", 0).1 as u32;
        // (which also unstealths the party when it changes to a restriction).
        self.restrict_mode = r.byte(s, "RestrictMode", self.restrict_mode as u8).1 as u32;
        // An interior has no weather.
        let weather = |v: u32| if self.flags & 1 != 0 { 0 } else { v };
        self.chance_rain = weather(r.int(s, "ChanceRain", 0).1) as u8;
        self.chance_snow = weather(r.int(s, "ChanceSnow", 0).1) as u8;
        self.chance_fog = weather(r.int(s, "ChanceFog", 0).1);
        self.chance_lightning = weather(r.int(s, "ChanceLightning", 0).1) as u8;
        self.wind_power = weather(r.int(s, "WindPower", 0).1) as u8;
        for (light, prefix) in [(&mut self.moon, "Moon"), (&mut self.sun, "Sun")] {
            light.ambient = r.dword(s, &format!("{prefix}AmbientColor"), 0).1;
            light.diffuse = r.dword(s, &format!("{prefix}DiffuseColor"), 0).1;
            light.fog_color = r.dword(s, &format!("{prefix}FogColor"), 0).1;
            light.fog_near = fog(r.float(s, &format!("{prefix}FogNear"), 10000f32.to_bits()).1);
            light.fog_far = fog(r.float(s, &format!("{prefix}FogFar"), 10000f32.to_bits()).1);
            light.fog_on = r.byte(s, &format!("{prefix}FogOn"), 0).1;
            if prefix == "Moon" {
                light.shadows = r.byte(s, "MoonShadows", 0).1 as u32;
            }
        }
        self.sun.shadows = r.byte(s, "SunShadows", 0).1 as u32;
        self.day_night_cycle = r.byte(s, "DayNightCycle", 0).1 as u32;
        self.is_night = r.byte(s, "IsNight", 0).1 as u32;
        self.dyn_ambient = r.dword(s, "DynAmbientColor", 0).1;
        self.no_rest = r.byte(s, "NoRest", self.no_rest as u8).1 as u32;
        self.shadow_opacity = r.byte(s, "ShadowOpacity", self.shadow_opacity).1;
        self.lighting_scheme = r.byte(s, "LightingScheme", 0).1;
        self.mod_spot_check = r.int(s, "ModSpotCheck", 0).1;
        self.mod_listen_check = r.int(s, "ModListenCheck", 0).1;
        self.has_mini_game = r.struct_from_struct(s, b"MiniGame").is_some() as u32;
        self.load_screen_id = r.word(s, "LoadScreenID", 0).1;
        let g = &mut self.grass;
        g.diffuse = r.dword(s, "Grass_Diffuse", 0).1;
        g.ambient = r.dword(s, "Grass_Ambient", 0).1;
        g.emissive = r.dword(s, "Grass_Emissive", 0).1;
        g.density = r.float(s, "Grass_Density", 0).1;
        g.quad_size = r.float(s, "Grass_QuadSize", 0).1;
        let texture = r.resref(s, b"Grass_TexName", [0; 16]).1.map(|b| b.to_ascii_lowercase());
        g.texture = if texture[0] == 0 { resref_of_text(b"grass") } else { texture };
        for (i, label) in ["Grass_Prob_LL", "Grass_Prob_LR", "Grass_Prob_UL", "Grass_Prob_UR"].into_iter().enumerate() {
            g.probabilities[i] = r.float(s, label, 0).1;
        }
        self.alpha_test = r.float(s, "AlphaTest", 0.2f32.to_bits()).1;
        self.room_count = r.list(s, b"Rooms").map_or(0, |l| r.list_count(&l));
        // (the maximum, lowering the current if above it) and (the
        // current, at most the maximum; its default is the maximum).
        self.stealth_xp_max = r.dword(s, "StealthXPMax", self.stealth_xp_max).1;
        self.stealth_xp_current = self.stealth_xp_current.min(self.stealth_xp_max);
        self.stealth_xp_current = r.dword(s, "StealthXPCurrent", self.stealth_xp_max).1.min(self.stealth_xp_max);
        self.stealth_xp_loss = r.dword(s, "StealthXPLoss", self.stealth_xp_loss).1;
        self.stealth_xp_enabled = r.byte(s, "StealthXPEnabled", self.stealth_xp_enabled as u8).1 as u32;
        for (i, n) in ["One", "Two", "Three"].into_iter().enumerate() {
            let d = &mut self.dirt[i];
            d.argb = r.int(s, &format!("DirtyARGB{n}"), 0).1;
            d.size = r.int(s, &format!("DirtySize{n}"), 0x10).1;
            // : 1 and 0 swap.
            d.formula = match r.int(s, &format!("DirtyFormula{n}"), 1).1 {
                1 => 0,
                0 => 1,
                v => v,
            };
            d.func = r.int(s, &format!("DirtyFunc{n}"), 0).1;
        }
        self.trans_pending = r.byte(s, "TransPending", self.trans_pending as u8).1 as u32;
        self.trans_pend_next = r.byte(s, "TransPendNextID", self.trans_pend_next).1;
        self.trans_pend_current = r.byte(s, "TransPendCurrID", self.trans_pend_current).1;
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff::File;
    use crate::loc::NoTalk;
    use tsl_formats::gff::{Field, Gff, Struct, Value};

    fn are(fields: Vec<(&str, Value)>) -> Vec<u8> {
        let fields = fields.into_iter().map(|(label, value)| Field { label: label.to_string(), value }).collect();
        Gff { file_type: "ARE ".to_string(), root: Struct { id: u32::MAX, fields } }.write()
    }

    #[test]
    fn loads_a_header() {
        let bytes = are(vec![
            ("Tag", Value::String("PER_Medical".into())),
            ("Flags", Value::Dword(1)),
            ("ChanceRain", Value::Int(40)),
            ("SunFogNear", Value::Float(-5.0)),
            ("DirtyFormulaTwo", Value::Int(0)),
            ("StealthXPMax", Value::Dword(10)),
            ("StealthXPCurrent", Value::Dword(25)),
        ]);
        let mut a = Area::new(ObjectId(2));
        assert_eq!(a.load_header(&File::new(&bytes).unwrap(), 0, &NoTalk), 1);
        assert_eq!(a.tag, b"per_medical");
        // An interior: no weather.
        assert_eq!((a.flags, a.chance_rain), (1, 0));
        assert_eq!((a.sun.fog_near, a.sun.fog_far, a.moon.fog_near), (0, 10000f32.to_bits(), 10000f32.to_bits()));
        assert_eq!(a.dirt.map(|d| d.formula), [0, 1, 0]);
        assert_eq!(a.grass.texture, resref_of_text(b"grass"));
        assert_eq!((a.stealth_xp_max, a.stealth_xp_current), (10, 10));
        assert_eq!((a.shadow_opacity, a.alpha_test, a.party_follows), (0x32, 0.2f32.to_bits(), 1));
    }
}
