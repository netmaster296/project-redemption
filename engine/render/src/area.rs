//! An area as the renderer sees it: the rooms of its layout, its lighting and fog from the
//! .are, and the placeables, doors and creatures its .git puts in it, each resolved to the
//! models the game would draw.

use tsl_formats::gff::{Gff, Struct, Value};
use tsl_formats::lyt::Layout;
use tsl_formats::vis::Visibility;
use tsl_formats::{Error, Result};

use tsl_sim::Thing;
use tsl_world::git::{Git, Kind};
use tsl_world::gff::File;
use tsl_world::{Area as WorldArea, Creature, Door, INVALID, NoTalk, ObjectId, ObjectIds, Placeable, TableSet};

use crate::resources::Resources;

/// The simulation's area over the install's walkmesh.
pub type SimArea = tsl_sim::Area<tsl_walkmesh::Area>;

pub fn err(msg: impl Into<String>) -> Error {
    Error::Format(msg.into())
}

/// An ARE colour (0x00BBGGRR, as CSWCArea::LoadArea unpacks it) as 0..1 floats.
pub fn are_colour(packed: u32) -> [f32; 3] {
    [(packed & 0xff) as f32 / 255.0, ((packed >> 8) & 0xff) as f32 / 255.0, ((packed >> 16) & 0xff) as f32 / 255.0]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lighting {
    pub sun_ambient: [f32; 3],
    pub sun_diffuse: [f32; 3],
    pub sun_fog_on: bool,
    pub sun_fog_near: f32,
    pub sun_fog_far: f32,
    pub sun_fog_colour: [f32; 3],
    pub sun_shadows: bool,
    pub moon_ambient: [f32; 3],
    pub moon_diffuse: [f32; 3],
    pub moon_fog_on: bool,
    pub moon_fog_near: f32,
    pub moon_fog_far: f32,
    pub moon_fog_colour: [f32; 3],
    pub is_night: bool,
    pub dyn_ambient: [f32; 3],
    /// 0..255; divides by 100 for the shadow alpha.
    pub shadow_opacity: u8,
    /// The alpha test reference (0.2 by default).
    pub alpha_test: f32,
    pub camera_style: i32,
    pub default_env_map: Option<String>,
    pub grass: crate::grass::GrassSettings,
    /// WindPower 0..2 (none in an interior, Flags bit 0), CSWCArea's SetWind.
    pub wind_power: u8,
    /// Normalized world-space directional sun vector pointing TOWARD the sun (+Z up).
    pub sun_direction: [f32; 3],
    /// Scalar multiplier for directional sun key (0.0 in vanilla/GUI/sealed interiors).
    pub sun_intensity: f32,
    /// Upper hemisphere bounce tint.
    pub hemi_sky: [f32; 3],
    /// Lower hemisphere bounce tint.
    pub hemi_ground: [f32; 3],
    /// 0.0..=1.0 directional shadow darkening weight.
    pub shadow_strength: f32,
    /// Directional shadow depth bias.
    pub shadow_bias: f32,
    /// Half-extent (metres) of stabilized directional shadow orthographic frustum.
    pub shadow_ortho_half: f32,
    /// Optional sky dome preset name from `planetary_lighting.toml`.
    pub sky_dome: Option<String>,
    /// Non-character surface micro-detail modulation strength (`0.0..=0.5`).
    pub env_detail_strength: f32,
    /// Enables Pass 0 GPU directional sunlight shadow map & suppresses conflicting `gidy_sun_diff` disc.
    pub sun_map_enabled: bool,
    /// World-Z metres above focus where Pass 0 clips interior ceilings (`0.0` = outdoor mode).
    pub interior_ceiling_clip: f32,
    /// `0.0..=1.0` interior fixture throw / point-light range boost (`0.0` = outdoor/default mode).
    pub interior_light_boost: f32,
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting {
            sun_ambient: [0.0; 3],
            sun_diffuse: [0.0; 3],
            sun_fog_on: false,
            sun_fog_near: 10000.0,
            sun_fog_far: 10000.0,
            sun_fog_colour: [0.0; 3],
            sun_shadows: false,
            moon_ambient: [0.0; 3],
            moon_diffuse: [0.0; 3],
            moon_fog_on: false,
            moon_fog_near: 10000.0,
            moon_fog_far: 10000.0,
            moon_fog_colour: [0.0; 3],
            is_night: false,
            dyn_ambient: [0.0; 3],
            shadow_opacity: 0,
            alpha_test: 0.2,
            camera_style: 0,
            default_env_map: None,
            grass: crate::grass::GrassSettings {
                texture: String::new(),
                density: 0.0,
                quad_size: 0.0,
                ambient: [0.0; 3],
                diffuse: [0.0; 3],
                emissive: [0.0; 3],
                probabilities: [0.25; 4],
            },
            wind_power: 0,
            sun_direction: [0.45, -0.35, 0.82],
            sun_intensity: 0.0,
            hemi_sky: [0.0; 3],
            hemi_ground: [0.0; 3],
            shadow_strength: 0.0,
            shadow_bias: 0.0008,
            shadow_ortho_half: 85.0,
            sky_dome: None,
            env_detail_strength: 0.0,
            sun_map_enabled: false,
            interior_ceiling_clip: 0.0,
            interior_light_boost: 0.0,
        }
    }
}

/// The fog and lights in effect: the sun's unless the area is at night ( picks
/// the moon's when IsNight is set and the day/night cycle is off).
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveLighting {
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub fog_on: bool,
    pub fog_near: f32,
    pub fog_far: f32,
    pub fog_colour: [f32; 3],
    pub dyn_ambient: [f32; 3],
    pub sun_direction: [f32; 3],
    pub sun_intensity: f32,
    pub hemi_sky: [f32; 3],
    pub hemi_ground: [f32; 3],
    pub shadow_strength: f32,
    pub shadow_bias: f32,
    pub shadow_ortho_half: f32,
    pub sky_dome: Option<String>,
    pub env_detail_strength: f32,
    pub sun_map_enabled: bool,
    pub interior_ceiling_clip: f32,
    pub interior_light_boost: f32,
}

impl Lighting {
    pub fn from_are(are: &Struct) -> Lighting {
        let dword = |label: &str| are.get(label).and_then(Value::as_int).unwrap_or(0) as u32;
        let float = |label: &str, default: f32| match are.get(label) {
            Some(Value::Float(f)) => f.max(0.0),
            _ => default,
        };
        let flag = |label: &str| dword(label) != 0;
        Lighting {
            sun_ambient: are_colour(dword("SunAmbientColor")),
            sun_diffuse: are_colour(dword("SunDiffuseColor")),
            sun_fog_on: flag("SunFogOn"),
            sun_fog_near: float("SunFogNear", 10000.0),
            sun_fog_far: float("SunFogFar", 10000.0),
            sun_fog_colour: are_colour(dword("SunFogColor")),
            sun_shadows: flag("SunShadows"),
            moon_ambient: are_colour(dword("MoonAmbientColor")),
            moon_diffuse: are_colour(dword("MoonDiffuseColor")),
            moon_fog_on: flag("MoonFogOn"),
            moon_fog_near: float("MoonFogNear", 10000.0),
            moon_fog_far: float("MoonFogFar", 10000.0),
            moon_fog_colour: are_colour(dword("MoonFogColor")),
            is_night: flag("IsNight"),
            dyn_ambient: are_colour(dword("DynAmbientColor")),
            shadow_opacity: dword("ShadowOpacity") as u8,
            alpha_test: match are.get("AlphaTest") {
                Some(Value::Float(f)) => *f,
                _ => 0.2,
            },
            camera_style: are.get("CameraStyle").and_then(Value::as_int).unwrap_or(0) as i32,
            default_env_map: match are.get("DefaultEnvMap") {
                Some(Value::ResRef(r)) if !r.as_str().is_empty() => Some(r.as_str().to_string()),
                _ => None,
            },
            grass: {
                let probabilities = ["Grass_Prob_LL", "Grass_Prob_LR", "Grass_Prob_UL", "Grass_Prob_UR"].map(|l| float(l, 0.0));
                // AurGrassAddInfo divides by the sum when it isn't 1.
                let sum: f32 = probabilities.iter().sum();
                crate::grass::GrassSettings {
                    // CSWSArea::LoadAreaHeader: an invalid name means "grass".
                    texture: match are.get("Grass_TexName") {
                        Some(Value::ResRef(r)) if !r.as_str().is_empty() => r.as_str().to_string(),
                        _ => "grass".to_string(),
                    },
                    density: float("Grass_Density", 0.0),
                    quad_size: float("Grass_QuadSize", 0.0),
                    ambient: are_colour(dword("Grass_Ambient")),
                    diffuse: are_colour(dword("Grass_Diffuse")),
                    emissive: are_colour(dword("Grass_Emissive")),
                    probabilities: if sum != 1.0 && sum > 0.0 { probabilities.map(|p| p / sum) } else { probabilities },
                }
            },
            // CSWSArea::LoadAreaHeader: an interior (Flags bit 0) has no weather.
            wind_power: if dword("Flags") & 1 != 0 { 0 } else { dword("WindPower").min(2) as u8 },
            sun_direction: [0.45, -0.35, 0.82],
            sun_intensity: 0.0,
            hemi_sky: [0.0; 3],
            hemi_ground: [0.0; 3],
            shadow_strength: 0.0,
            shadow_bias: 0.0008,
            shadow_ortho_half: 85.0,
            sky_dome: None,
            env_detail_strength: 0.0,
            sun_map_enabled: false,
            interior_ceiling_clip: 0.0,
            interior_light_boost: 0.0,
        }
    }

    pub fn active(&self) -> ActiveLighting {
        if self.is_night {
            ActiveLighting {
                ambient: self.moon_ambient,
                diffuse: self.moon_diffuse,
                // CSWCArea::LoadArea hands the scene SunFogOn (message field
                // ) whatever the hour; (night) sets only the distances and
                // the colour, so MoonFogOn is never used by the client.
                fog_on: self.sun_fog_on,
                fog_near: self.moon_fog_near,
                fog_far: self.moon_fog_far,
                fog_colour: self.moon_fog_colour,
                dyn_ambient: self.dyn_ambient,
                sun_direction: self.sun_direction,
                sun_intensity: self.sun_intensity,
                hemi_sky: self.hemi_sky,
                hemi_ground: self.hemi_ground,
                shadow_strength: self.shadow_strength,
                shadow_bias: self.shadow_bias,
                shadow_ortho_half: self.shadow_ortho_half,
                sky_dome: self.sky_dome.clone(),
                env_detail_strength: self.env_detail_strength,
                sun_map_enabled: self.sun_map_enabled,
                interior_ceiling_clip: self.interior_ceiling_clip,
                interior_light_boost: self.interior_light_boost,
            }
        } else {
            ActiveLighting {
                ambient: self.sun_ambient,
                diffuse: self.sun_diffuse,
                fog_on: self.sun_fog_on,
                fog_near: self.sun_fog_near,
                fog_far: self.sun_fog_far,
                fog_colour: self.sun_fog_colour,
                dyn_ambient: self.dyn_ambient,
                sun_direction: self.sun_direction,
                sun_intensity: self.sun_intensity,
                hemi_sky: self.hemi_sky,
                hemi_ground: self.hemi_ground,
                shadow_strength: self.shadow_strength,
                shadow_bias: self.shadow_bias,
                shadow_ortho_half: self.shadow_ortho_half,
                sky_dome: self.sky_dome.clone(),
                env_detail_strength: self.env_detail_strength,
                sun_map_enabled: self.sun_map_enabled,
                interior_ceiling_clip: self.interior_ceiling_clip,
                interior_light_boost: self.interior_light_boost,
            }
        }
    }
}

/// What kind of object a model was placed for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    Room,
    Placeable,
    Door,
    Creature,
    /// An item's model in a creature's hand.
    Item,
}

/// An item a creature wields: its model, attached at the body's hook node
/// (CSWCAnimBaseWield::Wield; the creature's appearance update wields the right-hand
/// slot 0x10 on "rhand" and the left-hand slot 0x20 on "lhand").
#[derive(Clone, Debug, PartialEq)]
pub struct Wielded {
    /// The hook node: a hand ("rhand", "lhand") on the body, or dress::GOGGLE_HOOK on the head.
    pub hook: String,
    pub model: String,
    /// appearance.2da WEAPONSCALE (1 where it is blank).
    pub scale: f32,
}

/// A model to draw: a room, or an object resolved from its template.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub kind: ObjectKind,
    /// The object's id in tsl-world (none for a room).
    pub object: Option<ObjectId>,
    pub model: String,
    pub position: [f32; 3],
    /// Rotation about +Z, radians (models face +Y).
    pub facing: f32,
    /// Creatures: the head model to attach at the body's "headhook", and the body texture
    /// to use instead of the model's own.
    pub head: Option<String>,
    /// The head's texture in place of its model's (heads.2da ALTTEXTURE; dress.rs).
    pub head_texture: Option<String>,
    pub texture: Option<String>,
    /// Doors and placeables (KOTOR II): UseTweakColor's colour, the Gob's tint (src/tweak.rs).
    pub tweak_colour: Option<[f32; 3]>,
    /// An animation to hold instead of the default (an open door's "opened1").
    pub animation: Option<String>,
    /// The template, for messages.
    pub template: String,
    /// Creatures: the items in their hands.
    pub weapons: Vec<Wielded>,
    /// Creatures: what the client animates them by (client_anim.rs).
    pub client: Option<crate::client_anim::ClientSet>,
}

/// What `Area::leave_out_sent` left out of the scene's objects, and the placeables it kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    pub creatures: usize,
    pub doors: usize,
    pub placeables: usize,
    /// Static placeables: the server never visits them.
    pub static_kept: usize,
    /// Placeables the area's simulation does not hold (no walkmesh): whether they are static is not known.
    pub unknown_kept: usize,
}

impl LeftOut {
    /// The log line (main.rs, loadgame.rs).
    pub fn line(&self, module: &str) -> String {
        format!(
            "ui: client: the scene's load of {module} leaves out {} creatures, {} doors and {} placeables (a 5/1 carries them: the render client draws them from the server's 'A' records) and keeps {} static placeables (the server never visits them){}",
            self.creatures,
            self.doors,
            self.placeables,
            self.static_kept,
            if self.unknown_kept > 0 { format!(" and {} placeables the area's simulation does not hold (not known to be static)", self.unknown_kept) } else { String::new() }
        )
    }
}

pub struct Area {
    /// The simulation's area (its walkmesh and objects) when the .git's objects were placed.
    pub sim: Option<SimArea>,
    pub module: String,
    pub name: String,
    pub layout: Layout,
    pub visibility: Option<Visibility>,
    pub lighting: Lighting,
    pub rooms: Vec<Placed>,
    pub objects: Vec<Placed>,
    /// module.ifo's entry point and direction (x, y).
    pub entry: Option<([f32; 3], [f32; 2])>,
    pub warnings: Vec<String>,
    /// Each creature's head tracking by its tsl-world id (appearance.2da HEADTRACK and the
    /// arcs; src/head_turn.rs). Creatures with HEADTRACK 0 have none.
    pub head_tracks: std::collections::HashMap<u32, crate::head_turn::HeadTrack>,
    /// Each creature's sound-set row, appearance and equipped base items by tsl-world id (--sound).
    pub creature_audio: std::collections::HashMap<u32, crate::sound_calls::CreatureAudio>,
}

fn gff(res: &Resources, name: &str, ext: &str) -> Result<Option<Gff>> {
    res.read(name, ext)?.map(|d| Gff::parse(&d)).transpose()
}

fn float(s: &Struct, label: &str) -> f32 {
    match s.get(label) {
        Some(Value::Float(f)) => *f,
        Some(v) => v.as_int().unwrap_or(0) as f32,
        None => 0.0,
    }
}

fn resref(s: &Struct, label: &str) -> Option<String> {
    match s.get(label) {
        Some(Value::ResRef(r)) if !r.as_str().is_empty() => Some(r.as_str().to_string()),
        Some(Value::String(r)) if !r.is_empty() => Some(r.to_ascii_lowercase()),
        _ => None,
    }
}

impl Area {
    /// The area module.ifo enters, with its objects when `objects` is set.
    pub fn load(res: &mut Resources, module: &str, objects: bool) -> Result<Area> {
        let timing = crate::planetary_lighting::log_load_timing();
        let t_start = timing.then(std::time::Instant::now);
        let ifo = gff(res, "module", "ifo")?;
        let (name, mut entry) = match &ifo {
            Some(ifo) => {
                let name = resref(&ifo.root, "Mod_Entry_Area").ok_or_else(|| err("module.ifo has no Mod_Entry_Area"))?;
                let entry = (
                    [float(&ifo.root, "Mod_Entry_X"), float(&ifo.root, "Mod_Entry_Y"), float(&ifo.root, "Mod_Entry_Z")],
                    [float(&ifo.root, "Mod_Entry_Dir_X"), float(&ifo.root, "Mod_Entry_Dir_Y")],
                );
                (name, Some(entry))
            }
            None => (module.to_string(), None),
        };
        if let Some(paddock_entry) = tsl_sim::phase_d::swoop_paddock_entry(&name) {
            entry = Some(paddock_entry);
        }
        let layout_data = res.read(&name, "lyt")?.ok_or_else(|| err(format!("no {name}.lyt")))?;
        let layout = Layout::parse(&layout_data)?;
        let visibility = res.read(&name, "vis")?.map(|d| Visibility::parse(&d)).transpose()?;
        let mut lighting = gff(res, &name, "are")?.map(|g| Lighting::from_are(&g.root)).unwrap_or_default();
        let t_hdr = t_start.map(|t| t.elapsed());
        if !crate::planetary_lighting::vanilla_lighting_override_disabled() {
            let catalog = crate::planetary_lighting::PlanetaryLightingCatalog::load_default();
            if let Some(ov) = catalog.get(module).or_else(|| catalog.get(&name)) {
                crate::planetary_lighting::apply_override(&mut lighting, ov);
            }
        }
        let t_lit = t_start.map(|t| t.elapsed());
        let rooms = layout
            .rooms
            .iter()
            .map(|r| Placed {
                kind: ObjectKind::Room,
                object: None,
                model: r.model.as_str().to_string(),
                position: r.position,
                facing: 0.0,
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: None,
                animation: None,
                template: r.model.as_str().to_string(),
                weapons: Vec::new(),
                client: None,
            })
            .collect();
        let mut area = Area {
            sim: None,
            module: module.to_string(),
            name: name.clone(),
            layout,
            visibility,
            lighting,
            rooms,
            objects: Vec::new(),
            entry,
            warnings: Vec::new(),
            head_tracks: Default::default(),
            creature_audio: Default::default(),
        };
        if objects && let Some(git) = res.read(&name, "git")? {
            area.load_objects(res, &git, false, &mut ObjectIds::default());
        }
        if let (Some(t0), Some(hdr), Some(lit)) = (t_start, t_hdr, t_lit) {
            let total = t0.elapsed();
            eprintln!(
                "[load-timing] Area::load({module}): header={:.1}ms lighting={:.1}ms objects={:.1}ms total={:.1}ms",
                hdr.as_secs_f64() * 1000.0,
                (lit - hdr).as_secs_f64() * 1000.0,
                (total - lit).as_secs_f64() * 1000.0,
                total.as_secs_f64() * 1000.0,
            );
        }
        Ok(area)
    }

    /// The placeables, doors and creatures of a .git, as tsl-world's LoadGIT makes them (a
    /// module's .git names templates; a saved one holds each object whole), their ids taken
    /// from `ids` (the server's counters), placed by tsl-sim on the area's walkmesh as LoadGIT
    /// places them (creatures where ComputeSafeLocation finds room), the simulation's area
    /// kept in `sim`. When the walkmesh can't be loaded there is no simulation, and the objects
    /// stand where the .git says.
    pub fn load_objects(&mut self, res: &mut Resources, git: &[u8], from_save: bool, ids: &mut ObjectIds) {
        let Some(file) = File::new(git) else {
            self.warnings.push("the .git isn't a GFF".to_string());
            return;
        };
        let rules = world_rules(res);
        let mut loaded = WorldArea::new(INVALID).load_git(&file, from_save, ids, &res.resman, &NoTalk, &rules);
        if self.name.eq_ignore_ascii_case("207tel") && !tsl_sim::server::is_classic_vanilla_only() {
            tsl_sim::phase_a::ensure_telos_ring_door_in_git(&mut loaded, ids);
        }
        for c in loaded.constructed.iter().filter(|c| !c.kept && c.kind != Kind::Item) {
            self.warnings.push(format!("{:?} {:#x}: deleted (no template, or its load failed)", c.kind, c.id.0));
        }
        let mut walkmesh = match crate::walk::load(res, &self.layout) {
            Ok(w) => w,
            Err(e) => {
                self.warnings.push(format!("walkmesh: {e}; objects stand where the .git says"));
                self.add_loaded(res, &loaded);
                return;
            }
        };
        if self.name.eq_ignore_ascii_case("207tel") && !tsl_sim::server::is_classic_vanilla_only() {
            tsl_sim::phase_a::append_telos_ring_walkmesh(&mut walkmesh);
        }
        if !tsl_sim::server::is_classic_vanilla_only() {
            if self.name.eq_ignore_ascii_case("202tel") {
                tsl_sim::telos_tsf_dispatch::append_tsf_back_offices_walkmesh(&mut walkmesh);
            }
            if self.name.eq_ignore_ascii_case("201tel") || self.name.eq_ignore_ascii_case("202tel") {
                tsl_sim::citadel_hangar_shop::append_vehicle_yard_walkmesh(&mut walkmesh);
                tsl_sim::citadel_offgrid_rooms::append_offgrid_rooms_walkmesh(&mut walkmesh);
            }
        }
        if self.name.eq_ignore_ascii_case("261tel") {
            tsl_sim::polar_vision::append_polar_vision_walkmesh(&mut walkmesh);
        }
        if self.name.eq_ignore_ascii_case("003ebo") {
            tsl_sim::telos_ambush::append_exchange_cargo_walkmesh(&mut walkmesh);
        }
        tsl_sim::phase_d::append_swoop_paddock_walkmesh(&self.name, &mut walkmesh);
        let drawn: Vec<ObjectId> = loaded
            .placeables
            .iter()
            .map(|o| o.object.id)
            .chain(loaded.doors.iter().map(|o| o.object.id))
            .chain(loaded.creatures.iter().map(|o| o.object.id))
            .collect();
        let mut sim = SimArea::new(WorldArea::new(INVALID), walkmesh);
        let files = |name: &str, restype| res.resman.read(name, restype).ok().flatten();
        let declined = sim.place(&mut loaded, &rules, &files);
        if !tsl_sim::server::is_classic_vanilla_only() {
            if self.name.eq_ignore_ascii_case("207tel") {
                tsl_sim::phase_a::normalize_telos_ring_door_walkmeshes(&mut sim);
            }
            if self.name.eq_ignore_ascii_case("207tel")
                || self.name.eq_ignore_ascii_case("201tel")
                || self.name.eq_ignore_ascii_case("202tel")
            {
                strip_custom_room_carrier_collision(&mut sim);
            }
        }
        for d in declined {
            self.warnings.push(format!("{:#x}: not placed ({}), left where the .git says", d.id.0, d.what));
        }
        for id in drawn {
            match sim.get(id) {
                Some(Thing::Placeable(p)) => self.add_placeable(res, p),
                Some(Thing::Door(d)) => self.add_door(res, d),
                Some(Thing::Creature(c)) => self.add_creature(res, &c.data),
                _ => {}
            }
        }
        self.sim = Some(sim);
    }

    /// Placeables, doors and creatures where tsl-world's load left them.
    fn add_loaded(&mut self, res: &mut Resources, loaded: &Git) {
        for p in &loaded.placeables {
            self.add_placeable(res, p);
        }
        for d in &loaded.doors {
            self.add_door(res, d);
        }
        for c in &loaded.creatures {
            self.add_creature(res, c);
        }
    }

    /// A placeable: placeables.2da's model for its Appearance, turned by its bearing.
    pub fn add_placeable(&mut self, res: &mut Resources, p: &Placeable) {
        match placeable_placed(res, p) {
            Ok(placed) => self.objects.push(placed),
            Err(e) => self.warnings.push(e),
        }
    }

    /// A door: doortypes.2da's model when `appearance` (DoorType) is non-zero, else genericdoors.2da's
    /// model for its GenericType, turned by its bearing, held open when its OpenState says so.
    pub fn add_door(&mut self, res: &mut Resources, d: &Door) {
        let template = name(&[0; 16], &d.object.tag);
        match door_model(res, d.appearance, d.generic_type) {
            Ok(Some(model)) => self.objects.push(Placed {
                kind: ObjectKind::Door,
                object: Some(d.object.id),
                model,
                position: d.object.position(),
                facing: f32::from_bits(d.bearing),
                head: None,
                head_texture: None,
                texture: None,
                tweak_colour: crate::tweak::door_colour(d.use_tweak_color, d.tweak_color),
                // OpenState 1 and 2 are open one way or the other.
                animation: match d.open_state {
                    1 => Some("opened1".to_string()),
                    2 => Some("opened2".to_string()),
                    _ => None,
                },
                template,
                weapons: Vec::new(),
                client: None,
            }),
            Ok(None) => {}
            Err(e) => self.warnings.push(format!("door {template}: {e}")),
        }
    }

    /// `--client messages`: the objects a 5/1 can carry left out of
    /// what the scene draws, so that the render client draws them from the server's 'A' records instead. A
    /// creature, a door and a placeable that is not static are left out; a static placeable is
    /// kept, because the server never visits it ( gives it no category, 0xff: tsl-net's
    /// `schedule::visible::category`) and only the area's own load has it. Whether a
    /// placeable is static is read from the area's simulation (`sim`); a placeable it does not hold (no walkmesh) is
    /// kept and counted. The rooms, lights and sounds are not objects and stay; `sim` (the walking world) keeps every
    /// object. What was left out and kept.
    pub fn leave_out_sent(&mut self) -> LeftOut {
        let mut out = LeftOut::default();
        let sim = self.sim.as_ref();
        let mut gone = Vec::new();
        self.objects.retain(|p| {
            let keep = match p.kind {
                ObjectKind::Creature => {
                    out.creatures += 1;
                    false
                }
                ObjectKind::Door => {
                    out.doors += 1;
                    false
                }
                ObjectKind::Placeable => match p.object.and_then(|id| sim?.get(id)) {
                    Some(Thing::Placeable(pl)) if pl.is_static != 0 => {
                        out.static_kept += 1;
                        true
                    }
                    Some(_) => {
                        out.placeables += 1;
                        false
                    }
                    None => {
                        out.unknown_kept += 1;
                        true
                    }
                },
                _ => true,
            };
            if !keep && let Some(id) = p.object {
                gone.push(id.0);
            }
            keep
        });
        for id in gone {
            self.head_tracks.remove(&id);
            self.creature_audio.remove(&id);
        }
        out
    }

    /// A creature: its appearance's body and head, facing along its orientation.
    pub fn add_creature(&mut self, res: &mut Resources, c: &Creature) {
        crate::fragment_view::remember_creature(c);
        match creature_placed(res, c) {
            Ok(placed) => self.objects.push(placed),
            Err(e) => self.warnings.push(e),
        }
        if let Some(track) = head_track(res, c) {
            self.head_tracks.insert(c.object.id.0, track);
        }
        self.creature_audio.insert(c.object.id.0, creature_audio(c));
    }
}

/// A creature's scene object as the area's load makes it (`Area::add_creature`; also the one a
/// creature of the simulation gets later, src/control_follow.rs): its appearance's body and head
/// (dress.rs), the items in its hands, its client animation set, facing along its orientation.
/// The error is the load's warning line.
pub fn creature_placed(res: &mut Resources, c: &Creature) -> std::result::Result<Placed, String> {
    creature_placed_with_dress(res, c).map(|(placed, _)| placed)
}

/// [`creature_placed`], also returning the resolved [`crate::dress::Dress`] so callers don't run
/// `dress::dress` twice for the same creature.
pub fn creature_placed_with_dress(res: &mut Resources, c: &Creature) -> std::result::Result<(Placed, crate::dress::Dress), String> {
    let template = name(&[0; 16], &c.object.tag);
    let [ox, oy, _] = c.object.orientation();
    // Models face +Y: turn +Y onto the orientation.
    let facing = if ox == 0.0 && oy == 0.0 { 0.0 } else { oy.atan2(ox) - std::f32::consts::FRAC_PI_2 };
    match crate::dress::dress(res, c) {
        Ok(dress) => {
            let placed = Placed {
                kind: ObjectKind::Creature,
                object: Some(c.object.id),
                model: dress.model.clone(),
                position: c.object.position(),
                facing,
                head: dress.head.clone(),
                head_texture: dress.head_texture.clone(),
                texture: dress.texture.clone(),
                tweak_colour: None,
                animation: None,
                template,
                weapons: wielded(res, c).into_iter().chain(dress.headgear.clone()).collect(),
                client: Some(client_set(res, c)),
            };
            Ok((placed, dress))
        }
        Err(e) => Err(format!("creature {template}: {e}")),
    }
}

/// A creature's head tracking (appearance.2da HEADTRACK and the arcs; none for HEADTRACK 0).
pub fn head_track(res: &mut Resources, c: &Creature) -> Option<crate::head_turn::HeadTrack> {
    res.table("appearance").and_then(|t| crate::head_turn::HeadTrack::from_appearance(&t, c.stats.appearance_type as usize))
}

/// What a creature's sounds are chosen by (its sound set, appearance and the base items in its hands
/// and on its body).
pub fn creature_audio(c: &Creature) -> crate::sound_calls::CreatureAudio {
    let hand = |slot: u32| c.equipment.iter().find(|(s, _)| *s == slot).map(|(_, item)| item.base_item);
    crate::sound_calls::CreatureAudio { sound_set: c.sound_set as i16, appearance: c.stats.appearance_type, right: hand(0x10), left: hand(0x20), body: hand(2) }
}

/// The client's animation set for a creature (client_anim.rs): appearance.2da MODELTYPE and the
/// base items in its hands.
fn client_set(res: &mut Resources, c: &Creature) -> crate::client_anim::ClientSet {
    let model_type = res.table("appearance").and_then(|t| t.get(c.stats.appearance_type as usize, "modeltype").map(|m| m.trim().to_ascii_uppercase())).unwrap_or_default();
    let hand = |slot: u32| c.equipment.iter().find(|(s, _)| *s == slot).map(|(_, item)| item.base_item);
    let baseitems = res.table("baseitems");
    crate::client_anim::creature_set(&model_type, hand(0x10), hand(0x20), c.stats.rules.has_feat(207), baseitems.as_deref())
}

/// The models of the items in a creature's hands: baseitems.2da's itemclass and the item's
/// ModelVariation as "%s_%03d", or the base item's
/// defaultmodel when that model doesn't exist (CSWCMessage's item load); scaled by the
/// appearance's WEAPONSCALE.
fn wielded(res: &mut Resources, c: &Creature) -> Vec<Wielded> {
    let scale = res
        .table("appearance")
        .and_then(|t| t.get(c.stats.appearance_type as usize, "weaponscale").and_then(|v| v.trim().parse::<f32>().ok()))
        .unwrap_or(1.0);
    let mut out = Vec::new();
    for (slot, hook) in [(0x10, "rhand"), (0x20, "lhand")] {
        let Some((_, item)) = c.equipment.iter().find(|(s, _)| *s == slot) else { continue };
        let Some(model) = crate::dress::item_model(res, item.base_item, item.model_variation, c.stats.gender) else { continue };
        out.push(Wielded { hook: hook.to_string(), model, scale });
    }
    out
}

/// The rules' tables tsl-world's loaders read, from the resources (CClientOptions +4: 1 = Normal).
/// Reuses a single `ArchiveReader` across the ~20 `.2da` reads and caches immutable `.2da` byte
/// payloads keyed by exact `(path, offset, size)` so repeated `Area::load` / `play` calls avoid
/// reopening `2da.bif` dozens of times.
pub fn world_rules(res: &Resources) -> TableSet {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, OnceLock};

    static CACHE: OnceLock<Mutex<HashMap<(PathBuf, u64, Option<u32>), Arc<Vec<u8>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let rt = crate::resources::restype("2da");
    let mut reader = crate::resources::ArchiveReader::new();
    TableSet::load(1, |name| {
        let Some(loc) = res.resman.locate(name, rt) else {
            return res.read(name, "2da").ok().flatten();
        };
        let key = (loc.path.clone(), loc.offset, loc.size);
        if let Ok(guard) = cache.lock()
            && let Some(hit) = guard.get(&key)
        {
            return Some((**hit).clone());
        }
        let bytes = reader.read_location(&loc).ok()?;
        // Only cache packed archive entries (size = Some) so live loose override edits stay fresh.
        if loc.size.is_some()
            && let Ok(mut guard) = cache.lock()
        {
            if guard.len() > 256 {
                guard.clear();
            }
            guard.insert(key, Arc::new(bytes.clone()));
        }
        Some(bytes)
    })
}

/// An object's name for messages: its template, else its tag.
fn name(template: &[u8; 16], tag: &[u8]) -> String {
    let template = &template[..template.iter().position(|&b| b == 0).unwrap_or(16)];
    String::from_utf8_lossy(if template.is_empty() { tag } else { template }).into_owned()
}

fn eq_prefix_ignore_ascii_case(bytes: &[u8], prefix: &[u8]) -> bool {
    bytes.len() >= prefix.len() && bytes[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// Returns true when a placeable is a custom architectural room shell or parked showcase craft
/// mounted on a vanilla carrier (`PLC_Crate` / `PLC_CompPnl_b`) whose `.pwk` / `StaticBox` would
/// otherwise trap the player on save reload. Interactive terminals, airlock doors, and ordinary
/// props return `false`.
fn is_custom_room_carrier_placeable(p: &Placeable) -> bool {
    let tag = p.object.tag.as_slice();
    let tpl = p.template.split(|&b| b == 0).next().unwrap_or(&[]);

    // 207tel Fight Dojo room shell and sliding bookcase doorway carrier
    if tag.eq_ignore_ascii_case(b"pr_tel_ring_rm")
        || tpl.eq_ignore_ascii_case(b"pr_tel_ring_room")
        || tag.eq_ignore_ascii_case(b"pr_tel_dojo_bookcase")
        || tpl.eq_ignore_ascii_case(b"pr_tel_dojo_bookcase")
        || tag.eq_ignore_ascii_case(b"pr_dojo_bcase")
        || tpl.eq_ignore_ascii_case(b"pr_dojo_bcase")
    {
        return true;
    }
    // Module 074 Outer Trade Concourse / Vehicle Yard shell + 5 parked showcase craft
    if tag.eq_ignore_ascii_case(b"pr_m074_shell")
        || tpl.eq_ignore_ascii_case(b"pr_cit_yard")
        || eq_prefix_ignore_ascii_case(tag, b"pr_m074_ship")
        || tag.eq_ignore_ascii_case(b"pr_m074_ts40")
        || tag.eq_ignore_ascii_case(b"pr_m074_cx9")
        || tag.eq_ignore_ascii_case(b"pr_m074_aegis4")
        || tag.eq_ignore_ascii_case(b"pr_m074_viperk")
        || tag.eq_ignore_ascii_case(b"pr_m074_verd7")
        || tpl.eq_ignore_ascii_case(b"pr_cit_ts40")
        || tpl.eq_ignore_ascii_case(b"pr_cit_cx9")
        || tpl.eq_ignore_ascii_case(b"pr_cit_aegis4")
        || tpl.eq_ignore_ascii_case(b"pr_cit_viperk")
        || tpl.eq_ignore_ascii_case(b"pr_cit_verdant7")
    {
        return true;
    }
    // Citadel off-grid module shells (Mod 099, 118, 132, 063)
    if tag.eq_ignore_ascii_case(b"pr_cit_099_shl")
        || tag.eq_ignore_ascii_case(b"pr_cit_118_shl")
        || tag.eq_ignore_ascii_case(b"pr_cit_132_shl")
        || tag.eq_ignore_ascii_case(b"pr_cit_063_shl")
        || eq_prefix_ignore_ascii_case(tag, b"pr_cit_mod")
        || eq_prefix_ignore_ascii_case(tpl, b"pr_cit_mod")
        || eq_prefix_ignore_ascii_case(tag, b"pr_mod099")
        || eq_prefix_ignore_ascii_case(tpl, b"pr_mod099")
        || eq_prefix_ignore_ascii_case(tag, b"pr_mod118")
        || eq_prefix_ignore_ascii_case(tpl, b"pr_mod118")
        || eq_prefix_ignore_ascii_case(tag, b"pr_mod132")
        || eq_prefix_ignore_ascii_case(tpl, b"pr_mod132")
        || eq_prefix_ignore_ascii_case(tag, b"pr_mod063")
        || eq_prefix_ignore_ascii_case(tpl, b"pr_mod063")
    {
        return true;
    }
    false
}

/// Strips carrier `.pwk` walkmeshes and `StaticBox` collision off custom architectural room
/// shells and parked showcase craft in the client `World::Sim` area so save-reloaded `207tel`
/// Fight Dojo, `201tel`/`202tel` Module 074 Hangar, and off-grid Citadel rooms never trap the
/// party inside invisible carrier collision boxes.
pub(crate) fn strip_custom_room_carrier_collision<W>(sim: &mut tsl_sim::Area<W>) {
    let carrier_ids: Vec<ObjectId> = sim
        .list
        .iter()
        .copied()
        .filter(|&oid| {
            matches!(
                sim.objects.get(&oid),
                Some(Thing::Placeable(p)) if is_custom_room_carrier_placeable(p)
            )
        })
        .collect();
    for oid in carrier_ids {
        sim.remove_static_box(oid);
        sim.walkmeshes.remove(&oid);
    }
}

/// Backwards-compatible alias for [`strip_custom_room_carrier_collision`].
#[cfg(test)]
pub(crate) fn strip_telos_ring_room_collision<W>(sim: &mut tsl_sim::Area<W>) {
    strip_custom_room_carrier_collision(sim);
}

/// A simulation placeable (such as a dynamically spawned corpse / body bag) as a `Placed`
/// ready for `Scene::add_object`.
pub(crate) fn placeable_placed(res: &mut Resources, p: &Placeable) -> std::result::Result<Placed, String> {
    let template = name(&p.template, &p.object.tag);
    let model = placeable_model(res, p.appearance).map_err(|e| format!("placeable {template}: {e}"))?;
    Ok(Placed {
        kind: ObjectKind::Placeable,
        object: Some(p.object.id),
        model,
        position: p.object.position(),
        facing: f32::from_bits(p.bearing),
        head: None,
        head_texture: None,
        texture: None,
        tweak_colour: crate::tweak::placeable_colour(p.use_tweak_color, p.tweak_color, &crate::tweak::display_name(res, &p.loc_name)),
        animation: match p.object.animation {
            0x2758 => Some("dead".to_string()),
            0x2759 => Some("on".to_string()),
            0x275a => Some("off".to_string()),
            0x275b => Some("open".to_string()),
            0x275c => Some("close".to_string()),
            _ => None,
        },
        template,
        weapons: Vec::new(),
        client: None,
    })
}

/// placeables.2da "modelname" of an Appearance.
fn placeable_model(res: &mut Resources, appearance: u32) -> Result<String> {
    let table = res.table("placeables").ok_or_else(|| err("no placeables.2da"))?;
    let row = appearance as usize;
    table.get(row, "modelname").map(str::to_string).ok_or_else(|| err(format!("placeables.2da row {row} has no model")))
}

/// doortypes.2da "model" when `appearance` != 0 (None if VisibleModel == 0), else genericdoors.2da "modelname".
pub(crate) fn door_model(res: &mut Resources, appearance: u8, generic_type: u8) -> Result<Option<String>> {
    if appearance != 0 {
        if let Some(table) = res.table("doortypes") {
            let row = appearance as usize;
            if table.get(row, "visiblemodel").and_then(|v| v.trim().parse::<i32>().ok()) == Some(0) {
                return Ok(None);
            }
            if let Some(model) = table.get(row, "model").map(str::trim).filter(|s| !s.is_empty() && *s != "****") {
                return Ok(Some(model.to_string()));
            }
        }
    }
    let table = res.table("genericdoors").ok_or_else(|| err("no genericdoors.2da"))?;
    let row = generic_type as usize;
    table.get(row, "modelname").map(|s| Some(s.to_string())).ok_or_else(|| err(format!("genericdoors.2da row {row} has no model")))
}

#[cfg(test)]
mod custom_room_walkmesh_tests {
    use super::*;
    use std::path::PathBuf;

    fn retail_game_dir() -> Option<PathBuf> {
        let env_dir = std::env::var_os("TSL_GAME_DIR").map(PathBuf::from);
        [
            env_dir,
            Some(PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II",
            )),
            Some(PathBuf::from(
                r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II",
            )),
        ]
        .into_iter()
        .flatten()
        .find(|p| p.join("chitin.key").exists())
    }

    #[test]
    fn client_load_objects_attaches_tsf_back_offices_and_module_074_yard_walkmeshes() {
        let Some(game) = retail_game_dir() else {
            return;
        };
        let mut res_202 =
            Resources::new(&game, Some("202tel"), "swpc_tex_tpa.erf").expect("open 202tel");
        let area_202 = Area::load(&mut res_202, "202tel", true).expect("load 202tel area");
        let sim_202 = area_202.sim.as_ref().expect("202tel sim area built");
        for (lbl, pos, expected_z) in [
            (
                "TSF_WING_ENTRY_POS",
                tsl_sim::telos_tsf_dispatch::TSF_WING_ENTRY_POS,
                tsl_sim::telos_tsf_dispatch::TSF_WING_Z,
            ),
            (
                "TSF_HANGAR_TERM_POS",
                tsl_sim::telos_tsf_dispatch::TSF_HANGAR_TERM_POS,
                tsl_sim::telos_tsf_dispatch::TSF_WING_Z,
            ),
            (
                "YARD_ENTRY_POS_202",
                tsl_sim::citadel_hangar_shop::YARD_ENTRY_POS,
                tsl_sim::citadel_hangar_shop::YARD_Z,
            ),
        ] {
            let probe = [pos[0], pos[1], pos[2] + 0.3];
            assert!(
                sim_202.walkmesh.position_walkable(probe).unwrap_or(false),
                "client 202tel Area::load_objects must walk {lbl} {pos:?}"
            );
            let (wz, _) = sim_202
                .walkmesh
                .compute_height(probe, true, None)
                .unwrap_or_else(|e| panic!("client 202tel height missing at {lbl}: {e:?}"));
            assert!((wz - expected_z).abs() < 0.05, "{lbl} height {wz} != {expected_z}");
        }

        let mut res_201 =
            Resources::new(&game, Some("201tel"), "swpc_tex_tpa.erf").expect("open 201tel");
        let area_201 = Area::load(&mut res_201, "201tel", true).expect("load 201tel area");
        let sim_201 = area_201.sim.as_ref().expect("201tel sim area built");
        let yp = tsl_sim::citadel_hangar_shop::YARD_ENTRY_POS;
        let yprobe = [yp[0], yp[1], yp[2] + 0.3];
        assert!(
            sim_201.walkmesh.position_walkable(yprobe).unwrap_or(false),
            "client 201tel Area::load_objects must walk YARD_ENTRY_POS"
        );
        let (wz, _) = sim_201.walkmesh.compute_height(yprobe, true, None).unwrap();
        assert!((wz - tsl_sim::citadel_hangar_shop::YARD_Z).abs() < 0.05);
    }

    #[test]
    fn client_207tel_strips_carrier_crate_collision_from_pr_tel_ring_rm() {
        // 1. Unit check: strips StaticBox + .pwk off pr_tel_ring_rm and pr_tel_ring_room while
        //    leaving unrelated placeables' collision untouched.
        let mut sim = SimArea::new(WorldArea::new(INVALID), tsl_walkmesh::test_mesh::two_rooms());
        let rm_id = ObjectId(0x8000_0010);
        let tpl_id = ObjectId(0x8000_0011);
        let crate_id = ObjectId(0x8000_0012);

        let mut rm = Placeable::new(rm_id);
        rm.object.tag = b"pr_tel_ring_rm".to_vec();
        let mut tpl_rm = Placeable::new(tpl_id);
        tpl_rm.object.tag = b"custom_ring".to_vec();
        tpl_rm.template[..16].copy_from_slice(b"pr_tel_ring_room");
        let mut other = Placeable::new(crate_id);
        other.object.tag = b"plc_crate_keep".to_vec();

        for (oid, p) in [(rm_id, rm), (tpl_id, tpl_rm), (crate_id, other)] {
            sim.list.push(oid);
            sim.objects.insert(oid, Thing::Placeable(Box::new(p)));
            sim.statics.push(tsl_walkmesh::StaticBox {
                id: oid.0,
                min: [-0.5, -0.5, 0.0],
                max: [0.5, 0.5, 1.0],
            });
            sim.walkmeshes
                .insert(oid, tsl_sim::area::ObjectWalkmesh::Placeable(None));
        }

        strip_telos_ring_room_collision(&mut sim);

        assert!(!sim.statics.iter().any(|b| b.id == rm_id.0), "pr_tel_ring_rm StaticBox must be stripped");
        assert!(!sim.walkmeshes.contains_key(&rm_id), "pr_tel_ring_rm .pwk must be stripped");
        assert!(!sim.statics.iter().any(|b| b.id == tpl_id.0), "pr_tel_ring_room StaticBox must be stripped");
        assert!(!sim.walkmeshes.contains_key(&tpl_id), "pr_tel_ring_room .pwk must be stripped");
        assert!(sim.statics.iter().any(|b| b.id == crate_id.0), "unrelated placeable StaticBox must remain");
        assert!(sim.walkmeshes.contains_key(&crate_id), "unrelated placeable .pwk must remain");

        // 2. Retail 207tel check: placing a saved pr_tel_ring_rm carrier crate (PLC_Crate.pwk) at
        //    TEL_RING_CENTER registers StaticBox + .pwk, and strip_telos_ring_room_collision clears both.
        let Some(game) = retail_game_dir() else {
            return;
        };
        let mut res = Resources::new(&game, Some("207tel"), "swpc_tex_tpa.erf").expect("open 207tel");
        let area = Area::load(&mut res, "207tel", false).expect("load 207tel layout");
        let mut walkmesh = crate::walk::load(&mut res, &area.layout).expect("load 207tel walkmesh");
        tsl_sim::phase_a::append_telos_ring_walkmesh(&mut walkmesh);
        let rules = world_rules(&mut res);
        let mut ids = ObjectIds::default();
        let pid = ids.allocate(false);
        let mut saved_rm = Placeable::new(pid);
        saved_rm.object.tag = b"pr_tel_ring_rm".to_vec();
        saved_rm.template[..16].copy_from_slice(b"pr_tel_ring_room");
        saved_rm.appearance = 25; // PLC_APP_CRATE carrier appearance with real PLC_Crate.pwk
        saved_rm
            .object
            .set_position(tsl_sim::phase_a::TEL_RING_CENTER.map(f32::to_bits), true);
        let mut git = Git {
            placeables: vec![saved_rm],
            ..Default::default()
        };
        let mut sim_207 = SimArea::new(WorldArea::new(INVALID), walkmesh);
        let files = |name: &str, restype| res.resman.read(name, restype).ok().flatten();
        let _ = sim_207.place(&mut git, &rules, &files);
        assert!(
            sim_207.statics.iter().any(|b| b.id == pid.0) || sim_207.walkmeshes.contains_key(&pid),
            "sim.place must attach carrier crate collision before strip_telos_ring_room_collision runs"
        );
        strip_telos_ring_room_collision(&mut sim_207);
        assert!(
            !sim_207.statics.iter().any(|b| b.id == pid.0),
            "207tel client SimArea must strip carrier StaticBox from pr_tel_ring_rm"
        );
        assert!(
            !sim_207.walkmeshes.contains_key(&pid),
            "207tel client SimArea must strip carrier .pwk from pr_tel_ring_rm"
        );
    }

    #[test]
    fn client_m074_and_offgrid_strips_carrier_collision_on_reload() {
        let mut sim = SimArea::new(WorldArea::new(INVALID), tsl_walkmesh::test_mesh::two_rooms());
        let make_plc = |id: u32, tag: &[u8], tpl: &[u8]| -> (ObjectId, Placeable) {
            let oid = ObjectId(id);
            let mut p = Placeable::new(oid);
            p.object.tag = tag.to_vec();
            let n = tpl.len().min(16);
            p.template[..n].copy_from_slice(&tpl[..n]);
            (oid, p)
        };

        let should_strip = vec![
            make_plc(0x8001_0001, b"pr_m074_shell", b"pr_cit_yard"),
            make_plc(0x8001_0002, b"custom_yard_tag", b"pr_cit_yard"),
            make_plc(0x8001_0003, b"pr_m074_ship_01", b"plc_crate"),
            make_plc(0x8001_0004, b"pr_m074_ts40", b"pr_cit_ts40"),
            make_plc(0x8001_0005, b"pr_m074_cx9", b"pr_cit_cx9"),
            make_plc(0x8001_0006, b"pr_m074_aegis4", b"pr_cit_aegis4"),
            make_plc(0x8001_0007, b"pr_m074_viperk", b"pr_cit_viperk"),
            make_plc(0x8001_0008, b"pr_m074_verd7", b"pr_cit_verdant7"),
            make_plc(0x8001_0009, b"pr_cit_099_shl", b"pr_cit_mod099"),
            make_plc(0x8001_000a, b"pr_cit_118_shl", b"pr_cit_mod118"),
            make_plc(0x8001_000b, b"pr_cit_132_shl", b"pr_cit_mod132"),
            make_plc(0x8001_000c, b"pr_cit_063_shl", b"pr_cit_mod063"),
            make_plc(0x8001_000d, b"pr_mod132_shell", b"plc_comppnl"),
            make_plc(0x8001_000e, b"pr_dojo_bcase", b"pr_dojo_bcase"),
            make_plc(0x8001_000f, b"pr_tel_dojo_bookcase", b"pr_tel_dojo_bookcase"),
        ];
        let should_keep = vec![
            make_plc(0x8001_0101, b"pr_m074_term", b"plc_comppnl"),
            make_plc(0x8001_0102, b"pr_m074_exit", b"plc_comppnl"),
            make_plc(0x8001_0103, b"plc_crate_keep", b"plc_crate"),
        ];

        for (oid, p) in should_strip.iter().chain(should_keep.iter()) {
            sim.list.push(*oid);
            sim.objects.insert(*oid, Thing::Placeable(Box::new(p.clone())));
            sim.statics.push(tsl_walkmesh::StaticBox {
                id: oid.0,
                min: [-0.5, -0.5, 0.0],
                max: [0.5, 0.5, 1.0],
            });
            sim.walkmeshes
                .insert(*oid, tsl_sim::area::ObjectWalkmesh::Placeable(None));
        }

        strip_custom_room_carrier_collision(&mut sim);

        for (oid, p) in &should_strip {
            let tag = String::from_utf8_lossy(&p.object.tag);
            assert!(
                !sim.statics.iter().any(|b| b.id == oid.0),
                "{tag}: StaticBox must be stripped on reload"
            );
            assert!(
                !sim.walkmeshes.contains_key(oid),
                "{tag}: carrier .pwk must be stripped on reload"
            );
        }
        for (oid, p) in &should_keep {
            let tag = String::from_utf8_lossy(&p.object.tag);
            assert!(
                sim.statics.iter().any(|b| b.id == oid.0),
                "{tag}: interactive/regular StaticBox must stay intact"
            );
            assert!(
                sim.walkmeshes.contains_key(oid),
                "{tag}: interactive/regular .pwk must stay intact"
            );
        }

        // Verify real retail 201tel reload with carrier PLC_CompPnl_b (347) & PLC_Crate (25)
        let Some(game) = retail_game_dir() else {
            return;
        };
        let mut res = Resources::new(&game, Some("201tel"), "swpc_tex_tpa.erf").expect("open 201tel");
        let area = Area::load(&mut res, "201tel", false).expect("load 201tel layout");
        let mut walkmesh = crate::walk::load(&mut res, &area.layout).expect("load 201tel walkmesh");
        tsl_sim::citadel_hangar_shop::append_vehicle_yard_walkmesh(&mut walkmesh);
        let rules = world_rules(&mut res);
        let mut ids = ObjectIds::default();

        let shell_id = ids.allocate(false);
        let mut shell = Placeable::new(shell_id);
        shell.object.tag = b"pr_m074_shell".to_vec();
        shell.template[..11].copy_from_slice(b"pr_cit_yard");
        shell.appearance = 347; // PLC_CompPnl_b carrier
        shell.object.set_position(
            tsl_sim::citadel_hangar_shop::YARD_CENTER.map(f32::to_bits),
            true,
        );

        let ship_id = ids.allocate(false);
        let mut ship = Placeable::new(ship_id);
        ship.object.tag = b"pr_m074_ship_01".to_vec();
        ship.template[..11].copy_from_slice(b"pr_cit_ts40");
        ship.appearance = 25; // PLC_Crate carrier
        ship.object.set_position([206.0_f32, -124.5, 13.14].map(f32::to_bits), true);

        let mut git = Git {
            placeables: vec![shell, ship],
            ..Default::default()
        };
        let mut sim_201 = SimArea::new(WorldArea::new(INVALID), walkmesh);
        let files = |name: &str, restype| res.resman.read(name, restype).ok().flatten();
        let _ = sim_201.place(&mut git, &rules, &files);
        assert!(
            sim_201.statics.iter().any(|b| b.id == shell_id.0 || b.id == ship_id.0)
                || sim_201.walkmeshes.contains_key(&shell_id)
                || sim_201.walkmeshes.contains_key(&ship_id),
            "sim.place must attach carrier collision before strip runs"
        );
        strip_custom_room_carrier_collision(&mut sim_201);
        for (lbl, oid) in [("pr_m074_shell", shell_id), ("pr_m074_ship_01", ship_id)] {
            assert!(!sim_201.statics.iter().any(|b| b.id == oid.0), "{lbl} StaticBox not stripped");
            assert!(!sim_201.walkmeshes.contains_key(&oid), "{lbl} .pwk not stripped");
        }
    }
}
