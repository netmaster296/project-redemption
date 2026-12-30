//! Project Redemption â€” Ace Combat 8 Ã— KOTOR II (3951 BBY) 3D Space Flight & Swiveling Turret Combat
//!
//! Pure-Rust, 60 FPS `wgpu` space-combat engine flying the **Ebon Hawk** (heavily modified
//! Core Galaxy Systems *Dynamic*-class light freighter) with:
//! - Real read-in-place retail KOTOR II textured 3D models (`v_ehawk`, `mgg_turret`, `505ond_fghtr`,
//!   `plc_shutdark`, `plc_gwing`, `fx_mrock`, `planet_01/03/04/05/09`) + 3D world-space galactic sky dome
//! - True unit-quaternion 6-DOF flight with exact **Ace Combat 8: Wings of Theve** controls,
//!   **High-G Turns**, **Post-Stall Maneuvers (PSM)**, and **Elite Dangerousâ€“style toggleable
//!   Flight Assist (`FA ON` / `FA OFF` Newtonian drift)** with 3D RCS attitude thruster air bursts
//! - Animated 3D **Swiveling Dorsal & Ventral Blaster Turrets** (`mgg_turret`) with mouse/right-stick
//!   free-aim gimbal, ballistic lead snap, and Crew Gunner orders (`[F1]` Focus Target / `[F2]` Point-Defense)
//! - Lore-accurate 3951 BBY guided munitions with **Ace Combat 8 Dual Special Weapons** & **Proportional
//!   Navigation** homing + plasma contrail ribbons:
//!   - `MSL`  : **CM-3 Homing Concussion Missiles** (dual independent launch bays, agile anti-fighter)
//!   - `SP.W1`: **Heavy Proton Torpedoes** (iconic blue-white anti-capital / shield-crushing torpedoes)
//!   - `SP.W2`: **S-4 Quad-Lock Cluster Concussion Pods** (simultaneous 4-target multi-lock salvo)
//! - **Chaff & Sensor Decoy Flares** (`[C]` / `L3+R3`), **Tactical Nebula Sensor-Occlusion Clouds**,
//!   **Multi-Subsystem Capital Warships**, **Deadly Flying Wreckage Debris Physics**, **Allied Wingman
//!   Commands** (`[F3]`/`[F4]`), **3 Camera Modes** (`[V]`) + **Target-Tracking Camera** (`Hold [T]` / `Y`),
//!   and **KOTOR II LucasArts Space Audio**
//! - **Interactive Post-Engagement Debrief & Credit Ordnance Restock Screen** synced back into
//!   `tsl-sim` (`GLOBALVARS.res` + PC Republic credits).

use std::collections::{HashMap, HashSet};
use std::f32::consts::{PI, TAU};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use glam::{Mat4, Quat, Vec3};
use tsl_sim::phase_d::{
    COST_SPW_ION_PULSE, COST_SPW_QAAM, SpaceLoadout, SpaceTurretSegment, StarfighterMission,
};
use tsl_sim::telos_ambush::AmbushResolution;
use winit::keyboard::KeyCode;

use crate::phase_d_arcade::{
    BakedModelBatch, BakedTexturedModel, BlendKind, Hud2D, MatKey, MeshBuilder, RawTex,
    TexTriVert, Uniforms3D, Vert2D, Vert3D, classify_blend, compute_mdl_node_world,
    decode_texture_into_cache, find_kotor_dir_for_arcade, kotor_to_bike_local, node_alpha,
    node_self_illum,
};

// --- KOTOR II LucasArts Space Audio Channels (`Call::Loop2d` / `Call::OneShot2d`) -------------------

const SPC_CH_ENGINE: u32 = 0x5100_0001;
const SPC_CH_BOOST: u32 = 0x5100_0002;
const SPC_CH_ALERT: u32 = 0x5100_0003;
const SPC_CH_LOCK: u32 = 0x5100_0004;
const SPC_SFX_GROUP: u8 = 12;

fn space_mission_music(mission: StarfighterMission) -> &'static str {
    // Plays curated orchestral *Star Wars: Jedi Starfighter* space-combat scores read-in-place
    // from the user's local ISO (`STREAMS.PAK`), automatically falling back to epic KOTOR II
    // `StreamMusic` tracks when no local JSF ISO is present.
    match mission {
        StarfighterMission::PeragusDebris => "jsf:b05_xvt.scx|mus_bat_230",
        StarfighterMission::TelosExchangeAmbush => "jsf:03_prisoners.scx|mus_bat_800",
        StarfighterMission::RepublicConvoyEscort => "jsf:12_jediescortb.scx|mus_bat_800",
        StarfighterMission::OnderonBlockade => "jsf:08_blockade.scx|mus_bat_500",
        StarfighterMission::NarShaddaaConvoy
        | StarfighterMission::NalHuttaYachtHeist
        | StarfighterMission::ExchangeShadowFleet => "jsf:13_moonb.scx|mus_bat_700",
        StarfighterMission::DxunMandalorianRaid => "jsf:16_fleet.scx|mus_bat_400",
        StarfighterMission::UnknownRegionsVanguard => "jsf:16_fleetc.scx|mus_bat_final",
    }
}

pub(crate) fn start_space_music(mission: StarfighterMission) {
    crate::sound_calls::push(crate::sound_calls::Call::Area(
        crate::sound_calls::AreaCall::Music(false),
    ));
    crate::sound_calls::push(crate::sound_calls::Call::MinigameMusic(Some(
        space_mission_music(mission).to_string(),
    )));
}

pub(crate) fn stop_space_music() {
    crate::sound_calls::push(crate::sound_calls::Call::MinigameMusic(None));
    crate::sound_calls::push(crate::sound_calls::Call::Area(
        crate::sound_calls::AreaCall::Music(true),
    ));
}

pub(crate) fn stop_all_space_loops() {
    crate::space_voice::stop_hk47();
    for ch in [SPC_CH_ENGINE, SPC_CH_BOOST, SPC_CH_ALERT, SPC_CH_LOCK] {
        crate::sound_calls::push(crate::sound_calls::Call::Loop2d {
            channel: ch,
            sound: None,
            group: SPC_SFX_GROUP,
            volume: 0,
            pitch_scale: 1.0,
        });
    }
}

fn play_space_sfx(name: &str, volume: u8) {
    crate::sound_calls::push(crate::sound_calls::Call::OneShot2d {
        sound: name.to_string(),
        group: SPC_SFX_GROUP,
        volume,
    });
}

fn set_space_loop(channel: u32, sound: Option<&str>, volume: u8, pitch_scale: f32) {
    crate::sound_calls::push(crate::sound_calls::Call::Loop2d {
        channel,
        sound: sound.map(str::to_string),
        group: SPC_SFX_GROUP,
        volume,
        pitch_scale,
    });
}

// --- Read-in-Place Retail KOTOR II Space Models & Textures (`SpaceAssetBundle`) ---------------------

/// Maps KOTOR II `v_ehawk` coordinates (`-X` front nose & cockpit viewport, `+X` twin circular
/// stern sublight engine bells, `+Y` starboard/right, `+Z` dorsal up) into our strictly
/// right-handed (`det == +1`) Ship Local Frame (`-Z` forward, `+X` right, `+Y` up).
#[inline]
pub(crate) fn kotor_ehawk_to_ship(v: Vec3) -> Vec3 {
    Vec3::new(v.y, v.z, v.x)
}

/// Static GPU-Instanced Model ID covering ALL 28 Cycles-Baked 3951 BBY Multi-Faction Starships
/// plus turrets, asteroids, wreckage chunks, and orbital planets (uploaded ONCE to VRAM -> 120+ FPS!).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SpaceModelId {
    EbonHawk,
    EbonHawkCockpit,
    EbonHawkYoke,
    PilotArmRight,
    PilotArmLeft,
    Turret,
    S100Stinger,
    S250ChelaAce,
    SithInterceptor,
    HeraldGunship,
    AurekStrikefighter,
    ForayCruiser,
    InexpugnableCarrier,
    HammerheadCruiser,
    InterdictorCruiser,
    CenturionDreadnought,
    RepublicBattleship,
    MandoDavaab,
    MandoBasilisk,
    MandoJehaveyir,
    MandoKandosii,
    HuttFighter,
    HuttYacht,
    HuttCruiser,
    ExchangeFighter,
    ExchangeYacht,
    DynamicMerchant,
    ClassViHauler,
    LethiskFreighter,
    MinistryShuttle,
    HoloNetComms,
    Kt400Carrier,
    TibannaTanker,
    MissileConcussion,
    MissileProton,
    MissileCluster,
    MissileIon,
    Asteroid,
    Wreckage0,
    Wreckage1,
    Wreckage2,
    Wreckage3,
    Planet0,
    Planet1,
    Planet2,
    Planet3,
    Planet4,
    Planet5,
}

impl SpaceModelId {
    #[allow(dead_code)]
    pub(crate) const ALL: &'static [Self] = &[
        Self::EbonHawk,
        Self::EbonHawkCockpit,
        Self::EbonHawkYoke,
        Self::PilotArmRight,
        Self::PilotArmLeft,
        Self::Turret,
        Self::S100Stinger,
        Self::S250ChelaAce,
        Self::SithInterceptor,
        Self::HeraldGunship,
        Self::AurekStrikefighter,
        Self::ForayCruiser,
        Self::InexpugnableCarrier,
        Self::HammerheadCruiser,
        Self::InterdictorCruiser,
        Self::CenturionDreadnought,
        Self::RepublicBattleship,
        Self::MandoDavaab,
        Self::MandoBasilisk,
        Self::MandoJehaveyir,
        Self::MandoKandosii,
        Self::HuttFighter,
        Self::HuttYacht,
        Self::HuttCruiser,
        Self::ExchangeFighter,
        Self::ExchangeYacht,
        Self::DynamicMerchant,
        Self::ClassViHauler,
        Self::LethiskFreighter,
        Self::MinistryShuttle,
        Self::HoloNetComms,
        Self::Kt400Carrier,
        Self::TibannaTanker,
        Self::MissileConcussion,
        Self::MissileProton,
        Self::MissileCluster,
        Self::MissileIon,
        Self::Asteroid,
        Self::Wreckage0,
        Self::Wreckage1,
        Self::Wreckage2,
        Self::Wreckage3,
        Self::Planet0,
        Self::Planet1,
        Self::Planet2,
        Self::Planet3,
        Self::Planet4,
        Self::Planet5,
    ];

    pub(crate) fn is_planet(self) -> bool {
        matches!(
            self,
            Self::Planet0 | Self::Planet1 | Self::Planet2 | Self::Planet3 | Self::Planet4 | Self::Planet5
        )
    }

    pub(crate) fn planet(idx: usize) -> Self {
        match idx {
            0 => Self::Planet0,
            1 => Self::Planet1,
            2 => Self::Planet2,
            3 => Self::Planet3,
            4 => Self::Planet4,
            _ => Self::Planet5,
        }
    }

    pub(crate) fn wreckage(idx: usize) -> Self {
        match idx % 4 {
            0 => Self::Wreckage0,
            1 => Self::Wreckage1,
            2 => Self::Wreckage2,
            _ => Self::Wreckage3,
        }
    }

    /// Maps every Blender Cycles-baked `.glb` starship & physical ordnance model to its file stem
    /// and clean-room procedural fallback sculptor.
    pub(crate) fn glb_spec(self) -> Option<(&'static str, fn() -> BakedTexturedModel)> {
        Some(match self {
            Self::S100Stinger => ("s100_stinger", crate::space_models::sculpt_s100_stinger),
            Self::S250ChelaAce => ("s250_chela_ace", crate::space_models::sculpt_s250_chela_ace),
            Self::SithInterceptor => ("sith_interceptor", crate::space_models::sculpt_sith_interceptor),
            Self::HeraldGunship => ("herald_gunship", crate::space_models::sculpt_herald_gunship),
            Self::AurekStrikefighter => ("aurek_strikefighter", crate::space_models::sculpt_aurek_strikefighter),
            Self::ForayCruiser => ("foray_cruiser", crate::space_models::sculpt_foray_blockade_runner),
            Self::InexpugnableCarrier => ("inexpugnable_carrier", crate::space_models::sculpt_inexpugnable_carrier),
            Self::HammerheadCruiser => ("hammerhead_cruiser", crate::space_models::sculpt_hammerhead_cruiser),
            Self::InterdictorCruiser => ("interdictor_cruiser", crate::space_models::sculpt_interdictor_cruiser),
            Self::CenturionDreadnought => ("centurion_dreadnought", crate::space_models::sculpt_centurion_dreadnought),
            Self::RepublicBattleship => ("republic_battleship", crate::space_models::sculpt_hammerhead_cruiser),
            Self::MandoDavaab => ("mando_davaab", crate::space_models::sculpt_s100_stinger),
            Self::MandoBasilisk => ("mando_basilisk", crate::space_models::sculpt_herald_gunship),
            Self::MandoJehaveyir => ("mando_jehaveyir", crate::space_models::sculpt_foray_blockade_runner),
            Self::MandoKandosii => ("mando_kandosii", crate::space_models::sculpt_centurion_dreadnought),
            Self::HuttFighter => ("hutt_fighter", crate::space_models::sculpt_s100_stinger),
            Self::HuttYacht => ("hutt_yacht", crate::space_models::sculpt_ministry_shuttle),
            Self::HuttCruiser => ("hutt_cruiser", crate::space_models::sculpt_interdictor_cruiser),
            Self::ExchangeFighter => ("exchange_fighter", crate::space_models::sculpt_s250_chela_ace),
            Self::ExchangeYacht => ("exchange_yacht", crate::space_models::sculpt_foray_blockade_runner),
            Self::DynamicMerchant => ("dynamic_merchant", crate::space_models::sculpt_dynamic_merchant),
            Self::ClassViHauler => ("class_vi_hauler", crate::space_models::sculpt_class_vi_bulk_freighter),
            Self::LethiskFreighter => ("lethisk_freighter", crate::space_models::sculpt_lethisk_freighter),
            Self::MinistryShuttle => ("ministry_shuttle", crate::space_models::sculpt_ministry_shuttle),
            Self::HoloNetComms => ("holonet_comms", crate::space_models::sculpt_holonet_comms_ship),
            Self::Kt400Carrier => ("kt400_carrier", crate::space_models::sculpt_kt400_droid_carrier),
            Self::TibannaTanker => ("tibanna_tanker", crate::space_models::sculpt_tibanna_tanker),
            Self::EbonHawkYoke => ("ebon_hawk_yoke", BakedTexturedModel::default),
            Self::PilotArmRight => ("pilot_arm_r", BakedTexturedModel::default),
            Self::PilotArmLeft => ("pilot_arm_l", BakedTexturedModel::default),
            Self::MissileConcussion => ("ordnance_concussion", BakedTexturedModel::default),
            Self::MissileProton => ("ordnance_proton", BakedTexturedModel::default),
            Self::MissileCluster => ("ordnance_cluster", BakedTexturedModel::default),
            Self::MissileIon => ("ordnance_ion_bomb", BakedTexturedModel::default),
            _ => return None,
        })
    }
}

/// Incremental, multi-threaded space asset load result returned for ONLY the models requested by
/// the active mission or turntable — slashing startup latency by 15x-30x!
pub(crate) struct SpaceAssetSubset {
    pub textures: HashMap<String, RawTex>,
    pub models: HashMap<SpaceModelId, BakedTexturedModel>,
    pub elapsed_ms: u64,
}

#[allow(dead_code)]
#[derive(Clone, Copy)]
enum ModelOrient {
    /// `+Y` forward, `+X` right, `+Z` up -> `-Z` forward, `+X` right, `+Y` up (`det == +1`).
    YFwdCentered,
    /// `-X` nose/cockpit forward, `+X` stern engines, `+Y` starboard, `+Z` dorsal up (`v_ehawk`, `det == +1`).
    NegXFwdCentered,
    /// `+Y` barrel forward, pivot at breech `min_y` (`mgg_turret`).
    TurretBreechPivot,
    /// Centered unit-radius sphere/rock (`planet_*`, `fx_mrock`).
    UnitRadiusCentered,
}

fn bake_space_model(
    res: &mut crate::resources::Resources,
    tex_cache: &mut HashMap<String, RawTex>,
    model_name: &str,
    target_size: f32,
    orient: ModelOrient,
    force_emissive_substr: Option<&str>,
) -> BakedTexturedModel {
    let Some(mdl) = res.model(model_name) else {
        return BakedTexturedModel::default();
    };
    let world = compute_mdl_node_world(&mdl);
    let mut groups: HashMap<MatKey, Vec<TexTriVert>> = HashMap::new();
    let mut bmin = Vec3::splat(f32::MAX);
    let mut bmax = Vec3::splat(f32::MIN);
    let mut solid_bmin = Vec3::splat(f32::MAX);
    let mut solid_bmax = Vec3::splat(f32::MIN);

    let map_pt = |v: Vec3| -> Vec3 {
        match orient {
            ModelOrient::NegXFwdCentered => kotor_ehawk_to_ship(v),
            ModelOrient::YFwdCentered
            | ModelOrient::TurretBreechPivot
            | ModelOrient::UnitRadiusCentered => kotor_to_bike_local(v),
        }
    };

    for (ni, node) in mdl.nodes.iter().enumerate() {
        let Some(mesh) = node.mesh() else { continue };
        let nm = node.name.to_ascii_lowercase();
        if !mesh.render || mesh.shadow || mesh.background_geometry {
            continue;
        }
        let lower_tex = mesh.textures[0].trim().to_ascii_lowercase();
        if lower_tex.is_empty() || lower_tex == "null" {
            continue;
        }
        if nm.contains("hitbullet")
            || nm.contains("hitbump")
            || nm.contains("emitter")
            || nm.contains("shadow")
            || nm.contains("walkmesh")
            || nm.contains("lookathook")
            || nm.contains("thruster")
            || lower_tex.contains("lmg_jet")
        {
            continue;
        }
        let tex_info = decode_texture_into_cache(res, tex_cache, &lower_tex);
        let mut blend = classify_blend(node, mesh, tex_info, &lower_tex);
        let is_planet = matches!(orient, ModelOrient::UnitRadiusCentered)
            && model_name.starts_with("planet_");
        let is_atmo = is_planet
            && (nm.contains("atmo") || nm.contains("cylinder") || lower_tex.contains("atmo"));
        // Strip flat 2D KOTOR galaxy-map cylinder/atmosphere billboards from planets (we render a
        // true 3D spherical radial limb halo instead â€” zero vertical seam lines or oval rings!).
        if is_atmo {
            continue;
        }
        let is_lightning = is_planet && (nm.contains("light") || lower_tex.contains("light"));
        let is_forced_emissive = force_emissive_substr
            .is_some_and(|s| lower_tex.contains(s) || nm.contains(s));
        if is_lightning {
            blend = BlendKind::Additive;
        } else if is_forced_emissive {
            blend = BlendKind::Opaque;
        }

        let lm_raw = mesh.textures[1].trim().to_ascii_lowercase();
        let lm_tex = if !lm_raw.is_empty() && lm_raw != "null" && mesh.lightmapped && !is_forced_emissive {
            let _ = decode_texture_into_cache(res, tex_cache, &lm_raw);
            lm_raw
        } else {
            String::new()
        };

        let si = node_self_illum(node);
        let self_illum = is_forced_emissive
            || is_lightning
            || blend == BlendKind::Additive
            || si[0] > 0.35
            || si[1] > 0.35
            || si[2] > 0.35;

        let is_hero_ship = !is_planet
            && !matches!(orient, ModelOrient::UnitRadiusCentered);
        let mode_flag = if is_planet && !is_lightning {
            4.0 // Dedicated Cinema Orbital Planet Shader (solar terminator + Rayleigh rim + lava/city lights!)
        } else if self_illum {
            2.0
        } else if blend == BlendKind::PunchThrough {
            3.0
        } else if is_hero_ship {
            6.0 // ILM Hero Starship / Fighter Photoreal Micro-Bump + Brushed Titanium + Glass PBR!
        } else if !lm_tex.is_empty() {
            0.0
        } else {
            1.0
        };
        let tint = if is_forced_emissive {
            [0.65, 1.45, 1.85, 2.0]
        } else if is_lightning {
            [1.65, 0.72, 2.15, 2.0]
        } else if blend == BlendKind::Alpha {
            let a = node_alpha(node).clamp(0.35, 0.88);
            [a, a, a, mode_flag]
        } else {
            [1.0, 1.0, 1.0, mode_flag]
        };

        let mat = MatKey {
            diffuse: lower_tex,
            lightmap: lm_tex,
            blend,
        };
        let xf = world[ni];
        let verts = if !mesh.vertex_data.positions.is_empty() {
            &mesh.vertex_data.positions
        } else {
            &mesh.vertices
        };
        let norms = &mesh.vertex_data.normals;
        let uvs0 = &mesh.vertex_data.uvs[0];
        let uvs1 = &mesh.vertex_data.uvs[1];
        let is_solid = blend == BlendKind::Opaque && !is_lightning;
        let entry = groups.entry(mat).or_default();

        for face in &mesh.faces {
            let [i0, i1, i2] = [
                face.vertices[0] as usize,
                face.vertices[1] as usize,
                face.vertices[2] as usize,
            ];
            if i0 >= verts.len() || i1 >= verts.len() || i2 >= verts.len() {
                continue;
            }
            let p0 = map_pt(xf.transform_point3(Vec3::from_array(verts[i0])));
            let p1 = map_pt(xf.transform_point3(Vec3::from_array(verts[i1])));
            let p2 = map_pt(xf.transform_point3(Vec3::from_array(verts[i2])));
            let face_n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
            let get_n = |vi: usize| -> Vec3 {
                if let Some(&vn) = norms.get(vi) {
                    let n = map_pt(xf.transform_vector3(Vec3::from_array(vn))).normalize_or_zero();
                    if n.length_squared() > 0.1 {
                        return n;
                    }
                }
                if face_n.length_squared() > 0.1 {
                    face_n
                } else {
                    Vec3::Y
                }
            };
            let uv0_of = |vi: usize| uvs0.get(vi).copied().unwrap_or([0.0, 0.0]);
            let uv1_of = |vi: usize| uvs1.get(vi).copied().unwrap_or_else(|| uv0_of(vi));
            for &(p, vi) in &[(p0, i0), (p1, i1), (p2, i2)] {
                bmin = bmin.min(p);
                bmax = bmax.max(p);
                if is_solid {
                    solid_bmin = solid_bmin.min(p);
                    solid_bmax = solid_bmax.max(p);
                }
                entry.push(TexTriVert {
                    pos: p,
                    norm: get_n(vi),
                    uv0: uv0_of(vi),
                    uv1: uv1_of(vi),
                    tint,
                });
            }
        }
    }

    if groups.is_empty() {
        return BakedTexturedModel::default();
    }
    let use_min = if solid_bmin.x < 1e20 { solid_bmin } else { bmin };
    let use_max = if solid_bmax.x > -1e20 { solid_bmax } else { bmax };
    let center = match orient {
        ModelOrient::TurretBreechPivot => Vec3::new(
            (use_min.x + use_max.x) * 0.5,
            (use_min.y + use_max.y) * 0.5,
            use_max.z, // Breech sits at max Z (+Z rear), barrel projects toward -Z!
        ),
        _ => (use_min + use_max) * 0.5,
    };
    let span = use_max - use_min;
    let scale = match orient {
        ModelOrient::UnitRadiusCentered => {
            let max_r = (span.x.max(span.y).max(span.z) * 0.5).max(0.05);
            target_size / max_r
        }
        _ => target_size / span.z.max(0.25),
    };

    let mut batches: Vec<BakedModelBatch> = groups
        .into_iter()
        .map(|(mat, mut verts)| {
            for v in &mut verts {
                v.pos = (v.pos - center) * scale;
            }
            // Crease-preserving curved hull normal smoothing (<= 48 deg) on starship hulls:
            // eliminates 2004 flat polygon facets on circular saucers & fuselages while preserving crisp armor bevels!
            if !matches!(orient, ModelOrient::UnitRadiusCentered) && mat.blend == BlendKind::Opaque {
                let mut accum: HashMap<(i32, i32, i32), Vec<Vec3>> = HashMap::new();
                for v in &verts {
                    let key = (
                        (v.pos.x * 200.0).round() as i32,
                        (v.pos.y * 200.0).round() as i32,
                        (v.pos.z * 200.0).round() as i32,
                    );
                    accum.entry(key).or_default().push(v.norm);
                }
                for v in &mut verts {
                    let key = (
                        (v.pos.x * 200.0).round() as i32,
                        (v.pos.y * 200.0).round() as i32,
                        (v.pos.z * 200.0).round() as i32,
                    );
                    if let Some(ns) = accum.get(&key) {
                        let mut sum = Vec3::ZERO;
                        for &on in ns {
                            if on.dot(v.norm) > 0.66 {
                                sum += on;
                            }
                        }
                        if sum.length_squared() > 1e-4 {
                            v.norm = sum.normalize();
                        }
                    }
                }
            }
            BakedModelBatch { mat, verts }
        })
        .collect();
    batches.sort_by_key(|b| match b.mat.blend {
        BlendKind::Opaque => 0u8,
        BlendKind::PunchThrough => 1,
        BlendKind::Alpha => 2,
        BlendKind::Additive => 3,
    });

    BakedTexturedModel {
        batches,
        nozzles: Vec::new(),
    }
}

/// Builds a razor-smooth 64x32 high-poly UV planet sphere wrapped in the REAL retail KOTOR II
/// planet surface `.tpc` texture extracted from `model_name` (`planet_01/03/04/05/09`), completely
/// eliminating low-poly 2004 16-segment silhouette jaggies and stray flat atmosphere cards!
fn bake_smooth_planet_sphere(
    res: &mut crate::resources::Resources,
    tex_cache: &mut HashMap<String, RawTex>,
    model_name: &str,
    is_primary_world: bool,
) -> BakedTexturedModel {
    let mut diffuse = String::new();
    if let Some(mdl) = res.model(model_name) {
        for node in &mdl.nodes {
            let Some(mesh) = node.mesh() else { continue };
            let nm = node.name.to_ascii_lowercase();
            let t0 = mesh.textures[0].trim().to_ascii_lowercase();
            if t0.is_empty()
                || t0 == "null"
                || nm.contains("atmo")
                || nm.contains("cylinder")
                || nm.contains("light")
                || t0.contains("atmo")
                || t0.contains("light")
                || t0.contains("flare")
            {
                continue;
            }
            if decode_texture_into_cache(res, tex_cache, &t0).is_some() {
                diffuse = t0;
                break;
            }
        }
    }
    if diffuse.is_empty() {
        return BakedTexturedModel::default();
    }

    let stacks = 32usize;
    let slices = 64usize;
    let tint = [1.0, 1.0, if is_primary_world { 1.0 } else { 0.0 }, 4.0]; // Mode 4 = Cinema Planet Shader!
    let mut verts = Vec::with_capacity(stacks * slices * 6);
    let pt = |st: usize, sl: usize| -> TexTriVert {
        let v = st as f32 / stacks as f32;
        let u = sl as f32 / slices as f32;
        let theta = v * PI;
        let phi = u * TAU;
        let n = Vec3::new(theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin()).normalize();
        TexTriVert {
            pos: n,
            norm: n,
            uv0: [u, v],
            uv1: [u, v],
            tint,
        }
    };
    for st in 0..stacks {
        for sl in 0..slices {
            let v00 = pt(st, sl);
            let v10 = pt(st + 1, sl);
            let v11 = pt(st + 1, sl + 1);
            let v01 = pt(st, sl + 1);
            verts.push(v00);
            verts.push(v10);
            verts.push(v11);
            verts.push(v00);
            verts.push(v11);
            verts.push(v01);
        }
    }
    BakedTexturedModel {
        batches: vec![BakedModelBatch {
            mat: MatKey {
                diffuse,
                lightmap: String::new(),
                blend: BlendKind::Opaque,
            },
            verts,
        }],
        nozzles: Vec::new(),
    }
}

/// Loads ONLY the requested `SpaceModelId`s in parallel across CPU threads via `std::thread::scope`,
/// decoding Cycles-baked 2K `.glb` ships and retail KOTOR II models simultaneously with zero idle stalls!
pub(crate) fn load_space_models_subset(needed: &[SpaceModelId]) -> SpaceAssetSubset {
    let t0 = Instant::now();
    let mut unique: Vec<SpaceModelId> = Vec::with_capacity(needed.len());
    for &id in needed {
        if !unique.contains(&id) {
            unique.push(id);
        }
    }

    let glb_ids: Vec<SpaceModelId> = unique.iter().copied().filter(|id| id.glb_spec().is_some()).collect();
    let need_asteroid = unique.contains(&SpaceModelId::Asteroid);
    let need_cockpit = unique.contains(&SpaceModelId::EbonHawkCockpit);
    let retail_ids: Vec<SpaceModelId> = unique
        .iter()
        .copied()
        .filter(|id| id.glb_spec().is_none() && !matches!(id, SpaceModelId::Asteroid | SpaceModelId::EbonHawkCockpit))
        .collect();

    let mut textures: HashMap<String, RawTex> = HashMap::new();
    let mut models: HashMap<SpaceModelId, BakedTexturedModel> = HashMap::with_capacity(unique.len());
    let mut any_procedural_fallback = false;

    std::thread::scope(|scope| {
        // 1. Decode every needed Cycles-baked `.glb` starship / ordnance simultaneously on worker threads!
        let glb_handles: Vec<_> = glb_ids
            .iter()
            .copied()
            .map(|id| {
                let (stem, fallback) = id.glb_spec().unwrap();
                scope.spawn(move || {
                    let mut local_tex = HashMap::new();
                    if let Some(m) = crate::space_models::load_space_glb_model(stem, &mut local_tex) {
                        (id, m, local_tex, false)
                    } else {
                        let m = fallback();
                        let used_fb = !m.batches.is_empty();
                        (id, m, local_tex, used_fb)
                    }
                })
            })
            .collect();

        // 2. Sculpt procedural cratered basalt asteroid in parallel if this mission has asteroids!
        let asteroid_handle = need_asteroid.then(|| {
            scope.spawn(|| {
                let mut local_tex = HashMap::new();
                let m = crate::space_models::sculpt_photoreal_asteroid(&mut local_tex);
                (m, local_tex)
            })
        });

        // 2b. Load Cycles-baked 2K PBR 2-seat Ebon Hawk Cockpit GLB in parallel (falling back cleanly to procedural)!
        let cockpit_handle = need_cockpit.then(|| {
            scope.spawn(|| {
                let mut local_tex = HashMap::new();
                let m = crate::space_models::load_space_glb_model("ebon_hawk_cockpit", &mut local_tex)
                    .unwrap_or_else(|| crate::space_models::sculpt_ebon_hawk_cockpit(&mut local_tex));
                (m, local_tex)
            })
        });

        // 3. Load ONLY the needed retail KOTOR II models (Ebon Hawk, Turret, Wreckage, 1-2 Planets) on one thread!
        let retail_handle = (!retail_ids.is_empty()).then(|| {
            let rids = retail_ids.clone();
            scope.spawn(move || {
                let mut local_tex: HashMap<String, RawTex> = HashMap::new();
                let mut local_models: HashMap<SpaceModelId, BakedTexturedModel> = HashMap::new();
                let mut used_fb = false;
                if let Some(game) = find_kotor_dir_for_arcade()
                    && let Ok(mut res) = crate::resources::Resources::new(
                        &game,
                        None,
                        crate::resources::DEFAULT_TEXTURE_PACK,
                    )
                {
                    for &id in &rids {
                        let m = match id {
                            SpaceModelId::EbonHawk => {
                                let mut eh = bake_space_model(
                                    &mut res,
                                    &mut local_tex,
                                    "v_ehawk",
                                    14.6,
                                    ModelOrient::NegXFwdCentered,
                                    None,
                                );
                                if !eh.batches.is_empty() {
                                    crate::space_models::upgrade_retail_ehawk_to_photoreal_pbr(&mut eh, &mut local_tex);
                                }
                                eh
                            }
                            SpaceModelId::Turret => bake_space_model(
                                &mut res,
                                &mut local_tex,
                                "mgg_turret",
                                3.15,
                                ModelOrient::TurretBreechPivot,
                                None,
                            ),
                            SpaceModelId::Wreckage0 => bake_space_model(&mut res, &mut local_tex, "plc_spchunk1", 1.0, ModelOrient::UnitRadiusCentered, None),
                            SpaceModelId::Wreckage1 => bake_space_model(&mut res, &mut local_tex, "plc_spchunk2", 1.0, ModelOrient::UnitRadiusCentered, None),
                            SpaceModelId::Wreckage2 => bake_space_model(&mut res, &mut local_tex, "plc_spchunk3", 1.0, ModelOrient::UnitRadiusCentered, None),
                            SpaceModelId::Wreckage3 => bake_space_model(&mut res, &mut local_tex, "plc_spchunk4", 1.0, ModelOrient::UnitRadiusCentered, None),
                            SpaceModelId::Planet0 => bake_smooth_planet_sphere(&mut res, &mut local_tex, "planet_01", true),
                            SpaceModelId::Planet1 => bake_smooth_planet_sphere(&mut res, &mut local_tex, "planet_03", true),
                            SpaceModelId::Planet2 => bake_smooth_planet_sphere(&mut res, &mut local_tex, "planet_05", true),
                            SpaceModelId::Planet3 => bake_smooth_planet_sphere(&mut res, &mut local_tex, "planet_04", false),
                            SpaceModelId::Planet4 => bake_smooth_planet_sphere(&mut res, &mut local_tex, "planet_09", true),
                            SpaceModelId::Planet5 => bake_smooth_planet_sphere(&mut res, &mut local_tex, "planet_02", true),
                            _ => BakedTexturedModel::default(),
                        };
                        local_models.insert(id, m);
                    }
                }
                if rids.contains(&SpaceModelId::EbonHawk)
                    && local_models.get(&SpaceModelId::EbonHawk).is_none_or(|m| m.batches.is_empty())
                {
                    let eh = crate::space_models::load_space_glb_model("ebon_hawk", &mut local_tex)
                        .unwrap_or_else(|| {
                            used_fb = true;
                            crate::space_models::sculpt_ebon_hawk_hero()
                        });
                    local_models.insert(SpaceModelId::EbonHawk, eh);
                }
                (local_models, local_tex, used_fb)
            })
        });

        for h in glb_handles {
            if let Ok((id, m, local_tex, used_fb)) = h.join() {
                any_procedural_fallback |= used_fb;
                textures.extend(local_tex);
                models.insert(id, m);
            }
        }
        if let Some(h) = asteroid_handle
            && let Ok((m, local_tex)) = h.join()
        {
            textures.extend(local_tex);
            models.insert(SpaceModelId::Asteroid, m);
        }
        if let Some(h) = cockpit_handle
            && let Ok((m, local_tex)) = h.join()
        {
            textures.extend(local_tex);
            models.insert(SpaceModelId::EbonHawkCockpit, m);
        }
        if let Some(h) = retail_handle
            && let Ok((local_models, local_tex, used_fb)) = h.join()
        {
            any_procedural_fallback |= used_fb;
            textures.extend(local_tex);
            models.extend(local_models);
        }
    });

    // Only synthesize procedural fallback hull atlases if a `.glb` was missing on disk!
    if any_procedural_fallback {
        crate::space_models::populate_ilm_ship_textures(&mut textures);
    }

    let elapsed_ms = t0.elapsed().as_millis() as u64;
    println!(
        "space_assets: parallel-loaded {} models ({} textures) in {} ms",
        models.len(),
        textures.len(),
        elapsed_ms
    );
    SpaceAssetSubset {
        textures,
        models,
        elapsed_ms,
    }
}

// --- Ace Combat 8 Ã— KOTOR II Combat Data Types ------------------------------------------------------

/// Full analog + digital controller input frame for 6-DOF *Ebon Hawk* flight.
/// Kept completely separate from keyboard `HashSet<KeyCode>` so smooth analog sticks/triggers
/// never wipe out simultaneous keyboard controls when an idle pad is connected.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlightPadInput {
    pub active: bool,
    /// Left Stick X axis (`-1..+1`, right positive -> roll right).
    pub roll: f32,
    /// Left Stick Y axis mapped to pitch (`+1` pull back = pitch up, `-1` push forward = pitch down).
    pub pitch: f32,
    /// Trigger rudder yaw (`+1` LT = yaw left, `-1` RT = yaw right).
    pub yaw: f32,
    /// Right Stick manual turret aim slew (`-1..+1`).
    pub turret_x: f32,
    pub turret_y: f32,
    /// `RB` held = throttle / afterburner.
    pub throttle: bool,
    /// `LB` held = brake / retro-thrusters (`RB + LB` together = SHARP HIGH-G TURN!).
    pub brake: bool,
    /// `A` held = blasters (swiveling dorsal/ventral turrets + wingtip heavy lasers).
    pub fire_blasters: bool,
    /// `B` edge press = special weapon / guided ordnance launch.
    pub launch_spw: bool,
    /// `X` edge press = switch active ordnance (`CM-3` -> `Proton Torp` -> `4x Cluster`).
    pub switch_weapon: bool,
    /// `L3 + R3` edge press = deploy chaff & sensor decoy flares.
    pub deploy_flares: bool,
    /// `Y` short tap = switch target.
    pub switch_target: bool,
    /// `Y` held >= 0.28s = target-tracking camera.
    pub track_cam: bool,
    /// `D-Pad Up` = toggle Flight Assist (`FA ON/OFF`).
    pub toggle_fa: bool,
    /// `R3` alone release = cycle camera view.
    pub switch_cam: bool,
    /// `Select` / `View` (`BACK` on Razer Wolverine / Xbox) = cycle 3-level Tactical Radar (`NEAR` / `MID` / `FULL MAP`).
    pub cycle_radar: bool,
    /// Force Pilot Powers (`L3` alone or `D-Pad Left` = Slow-Mo Reflex, `D-Pad Down` = Force Barrier Shield, `D-Pad Right` = Force Repulse Wave).
    pub force_reflex: bool,
    pub force_shield: bool,
    pub force_shockwave: bool,
    /// `D-Pad Down` (when undetected / cloaked) or Keyboard `[H]` = Toggle Ebon Hawk Sensor-Masking Stealth Baffles!
    pub toggle_stealth: bool,
    /// Optional tactical crew orders (keyboard F1-F4).
    pub turret_focus: bool,
    pub turret_pd: bool,
    pub wing_attack: bool,
    pub wing_cover: bool,
}

/// 4-Color Tactical IFF Classification:
/// - `Hostile`: GREEN bracket & radar blip (switches to RED when locked on!)
/// - `Neutral`: YELLOW bracket & radar blip (attackable for heavy loot + Dark Side Points!)
/// - `Friendly`: BLUE bracket & radar blip
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShipIff {
    Hostile,
    Neutral,
    Friendly,
}

/// 3-Level Ace Combat Tactical Sensor Radar Scale (toggled by Controller `Select`/`View` or `[M]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadarZoom {
    /// Close-quarters dogfight radar (`340 m` radius).
    Nearby,
    /// Balanced tactical engagement radar (`720 m` radius, default).
    Middle,
    /// Expanded full orbital theater map (`1,500 m` radius â€” shows Dxun Escape Vector & full fleet!).
    FullMap,
}

impl RadarZoom {
    pub fn next(self) -> Self {
        match self {
            Self::Middle => Self::FullMap,
            Self::FullMap => Self::Nearby,
            Self::Nearby => Self::Middle,
        }
    }

    pub fn range_m(self) -> f32 {
        match self {
            Self::Nearby => 550.0,
            Self::Middle => 1400.0,
            Self::FullMap => 3200.0,
        }
    }

    pub fn screen_radius_px(self) -> f32 {
        match self {
            Self::Nearby => 74.0,
            Self::Middle => 80.0,
            Self::FullMap => 96.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nearby => "RADAR: NEAR 550M",
            Self::Middle => "RADAR: MID 1400M",
            Self::FullMap => "RADAR: FULL 3.2KM",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlightControlMode {
    /// Intuitive Ace Combat coordinated bank-turn (`A/D` carves banked turns, `Q/E` rolls).
    HybridAce,
    /// Classic Ace Combat Expert controls (`A/D` pure roll, `Q/E` rudder yaw).
    ExpertRoll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceCameraMode {
    Chase,
    Cockpit,
    HudOnly,
}

impl SpaceCameraMode {
    pub fn next(self) -> Self {
        match self {
            Self::Chase => Self::Cockpit,
            Self::Cockpit => Self::HudOnly,
            Self::HudOnly => Self::Chase,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Chase => "CHASE CAM",
            Self::Cockpit => "COCKPIT",
            Self::HudOnly => "HUD NOSE",
        }
    }
}

/// Lore-accurate 3951 BBY guided munitions (Ace Combat 8 Dual/Unlockable Special Weapons architecture).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrdnanceKind {
    /// Standard fast anti-starfighter homing warheads (2 independent reload tubes).
    Concussion,
    /// Heavy anti-capital / shield-piercing glowing blue-white Proton Torpedoes.
    ProtonTorpedo,
    /// S-4 Quad-Lock Cluster Concussion Pods (locks up to 4 targets at once!).
    ClusterConcussion,
    /// Unlockable AC8 SP.W3: High-Maneuverability Anti-Ace Homing Missiles (QAAM!).
    Qaam,
    /// Unlockable AC8 SP.W4: Heavy Ion Pulse Disruptor Cannon (instant shield-shredder!).
    IonPulse,
}

impl OrdnanceKind {
    pub fn next_unlocked(self, loadout: SpaceLoadout) -> Self {
        let order = [
            Self::Concussion,
            Self::ProtonTorpedo,
            Self::ClusterConcussion,
            Self::Qaam,
            Self::IonPulse,
        ];
        let start = order.iter().position(|&k| k == self).unwrap_or(0);
        for step in 1..=order.len() {
            let cand = order[(start + step) % order.len()];
            let ok = match cand {
                Self::Qaam => loadout.has_qaam(),
                Self::IonPulse => loadout.has_ion_pulse(),
                _ => true,
            };
            if ok {
                return cand;
            }
        }
        Self::Concussion
    }
    pub fn short_tag(self) -> &'static str {
        match self {
            Self::Concussion => "MSL  CM-3 CONCUSSION",
            Self::ProtonTorpedo => "SPW1 PROTON TORPEDO",
            Self::ClusterConcussion => "SPW2 4X CLUSTER POD",
            Self::Qaam => "SPW3 QAAM ANTI-ACE",
            Self::IonPulse => "SPW4 HEAVY ION PULSE",
        }
    }
    /// Snappy lore-accurate 3951 BBY Old Republic targeting-computer tone-lock durations.
    /// Locks are non-instant (authentic Star Wars targeting lock!) and tighten further with
    /// Quick-Lock Avionics upgrades (`avionics_tier` 0..=3).
    pub fn lock_duration_s(self, avionics_tier: u8) -> f32 {
        let tier = avionics_tier.min(3) as f32;
        match self {
            Self::IonPulse => (0.44 - tier * 0.05).max(0.28),
            Self::Qaam => (0.46 - tier * 0.05).max(0.30),
            Self::ClusterConcussion => (0.48 - tier * 0.06).max(0.30),
            Self::Concussion => (0.62 - tier * 0.08).max(0.38),
            Self::ProtonTorpedo => (1.05 - tier * 0.13).max(0.65),
        }
    }
    pub fn max_range(self) -> f32 {
        match self {
            Self::Concussion => 820.0,
            Self::ProtonTorpedo => 1150.0,
            Self::ClusterConcussion => 860.0,
            Self::Qaam => 920.0,
            Self::IonPulse => 780.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurretOrder {
    /// Both dorsal & ventral swiveling turrets follow Mouse/RS aim (or auto-lead locked target when centered).
    PlayerAndFocus,
    /// Dorsal turret obeys pilot aim; crew gunner uses ventral turret for auto anti-missile & tail defense!
    PointDefense,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WingmanOrder {
    AttackTarget,
    CoverPlayer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetId {
    Fighter(usize),
    Subsystem(usize),
    /// Targetable weapon hardpoint (`DefenseTurret` or `MissileLauncher`) on an Exchange Supply Frigate.
    FrigateHardpoint(usize, usize),
    /// Direct hull target of an Exchange Supply Frigate (Dark Side destruction / contraband plunder!).
    FrigateHull(usize),
    /// Targetable bespoke mission setpiece node (Fuel Pocket, Gravity-Well Pylon, Capital Torpedo,
    /// Kandosii Heat Vent, Hutt Sensor Buoy, Yacht Vault Clamp, EMP Cloak Relay, Stasis Mine,
    /// Sith Resonance Obelisk, Repair Drone, or Exposed Reactor Core).
    MissionNode(usize),
}

/// Identifies the bespoke gameplay mechanic active for each of the 9 missions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionObjectiveKind {
    TelosUmbilicalAmbush,       // Disarm frigates + flexible cockpit umbilical dock / arrest / flee / plunder
    OnderonBlockadeBreak,       // Civil war IFF crossfire + Dxun atmospheric escape corridor
    PeragusFuelChainSalvage,    // 6 Volatile Peragian fuel pockets + 3 Republic salvage barges
    RepublicInterdictorBreak,   // 3 Gravity-well pylons + RNS Resolute jump charge + torpedo intercepts
    DxunBasiliskTrenchTrial,    // Basilisk atmospheric drop-floor honor + Kandosii ventral trench run
    NarShaddaaTransponderScan,  // Close-range freighter ID-scan + IGBC shell runner ledger heist
    NalHuttaVaultHeist,         // 4 Hutt sensor buoys + 3 yacht belly vault clamps + extraction ring
    ExchangeStealthCloakHunt,   // Cloaking Vision flagship + 3 EMP de-cloak relays + stasis web mines
    UnknownRegionsBossSiege,    // 4-phase Centurion: obelisks -> beam sweep -> repair drones -> exposed core
}

impl MissionObjectiveKind {
    pub fn for_mission(mission: StarfighterMission) -> Self {
        match mission {
            StarfighterMission::TelosExchangeAmbush => Self::TelosUmbilicalAmbush,
            StarfighterMission::OnderonBlockade => Self::OnderonBlockadeBreak,
            StarfighterMission::PeragusDebris => Self::PeragusFuelChainSalvage,
            StarfighterMission::RepublicConvoyEscort => Self::RepublicInterdictorBreak,
            StarfighterMission::DxunMandalorianRaid => Self::DxunBasiliskTrenchTrial,
            StarfighterMission::NarShaddaaConvoy => Self::NarShaddaaTransponderScan,
            StarfighterMission::NalHuttaYachtHeist => Self::NalHuttaVaultHeist,
            StarfighterMission::ExchangeShadowFleet => Self::ExchangeStealthCloakHunt,
            StarfighterMission::UnknownRegionsVanguard => Self::UnknownRegionsBossSiege,
        }
    }

    pub fn hud_title(self) -> &'static str {
        match self {
            Self::TelosUmbilicalAmbush => "TSF TELOS AMBUSH",
            Self::OnderonBlockadeBreak => "ONDERON BLOCKADE",
            Self::PeragusFuelChainSalvage => "PERAGUS FUEL SALVAGE",
            Self::RepublicInterdictorBreak => "INTERDICTOR BREAKOUT",
            Self::DxunBasiliskTrenchTrial => "DXUN WAR TRIAL",
            Self::NarShaddaaTransponderScan => "IGBC TRANSPONDER SCAN",
            Self::NalHuttaVaultHeist => "HUTT YACHT VAULT HEIST",
            Self::ExchangeStealthCloakHunt => "VISION CLOAK HUNT",
            Self::UnknownRegionsBossSiege => "CENTURION BOSS SIEGE",
        }
    }
}

/// Compact deterministic summary emitted when a space sortie concludes, consumed by
/// `space_boarding.rs`, `space_quests.rs`, `phase_d_arcade.rs`, and `playsim.rs`.
#[derive(Clone, Debug)]
pub struct SortieOutcomeSummary {
    pub mission: StarfighterMission,
    pub won: bool,
    pub score: u32,
    pub bounty_credits: u32,
    pub loot_credits: u32,
    pub dark_side_points: u16,
    pub ace_killed: bool,
    pub escaped_to_dxun: bool,
    pub ambush_resolution: AmbushResolution,
    pub umbilical_docked: bool,
    /// Mission-specific primary counter (e.g. barges tagged, transports saved, honor score,
    /// freighters scanned, vault pods collected, relays shattered, boss phase reached).
    pub objective_metric: u32,
    pub objective_metric_max: u32,
    pub objective_grade_note: String,
}

/// Tells `phase_d_arcade.rs` and `playsim.rs` what interactive scene follows space combat.
#[derive(Clone, Debug)]
pub enum PostSortieHandoff {
    /// Player defeated or aborted; show standard debrief/retry.
    DebriefOnly,
    /// Flexible Boarding Umbilical locked onto hostile cockpit -> launch `space_boarding.rs`!
    BoardingModule {
        mission: StarfighterMission,
        frigate_name: &'static str,
        sortie: SortieOutcomeSummary,
    },
    /// Mission resolved in space -> launch questgiver ending dialogue / aftermath scene in `space_quests.rs`!
    QuestgiverEnding {
        mission: StarfighterMission,
        sortie: SortieOutcomeSummary,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MissionNodeKind {
    FuelPocket,
    GravityWellPylon,
    CapitalTorpedo,
    KandosiiHeatVent,
    HuttSensorBuoy,
    YachtVaultClamp,
    CloakRelay,
    StasisMine,
    ResonanceObelisk,
    SithRepairDrone,
    ExposedReactorCore,
}

impl MissionNodeKind {
    pub fn class_and_role(self) -> (&'static str, &'static str) {
        match self {
            Self::FuelPocket => ("VOLATILE PERAGIAN POCKET", "CHAIN-BLAST HAZARD"),
            Self::GravityWellPylon => ("INTERDICTOR WELL PYLON", "GRAVITY PROJECTOR"),
            Self::CapitalTorpedo => ("HEAVY PROTON TORPEDO", "INTERCEPT THREAT"),
            Self::KandosiiHeatVent => ("KANDOSII VENTRAL VENT", "TRENCH CAPACITOR"),
            Self::HuttSensorBuoy => ("HUTT CUSTOMS SENSOR BUOY", "RADAR SWEEP NODE"),
            Self::YachtVaultClamp => ("YACHT BELLY VAULT CLAMP", "BOND LOCK CLAMP"),
            Self::CloakRelay => ("EXCHANGE CLOAK SATELLITE", "EMP DE-CLOAK RELAY"),
            Self::StasisMine => ("STASIS WEB TRACTOR MINE", "DRAG HAZARD"),
            Self::ResonanceObelisk => ("SITH RESONANCE OBELISK", "PHASE-LOCK NODE"),
            Self::SithRepairDrone => ("SITH HULL REPAIR DRONE", "DREADNOUGHT REPAIR"),
            Self::ExposedReactorCore => ("HYPERMATTER REACTOR CORE", "CRITICAL WEAKPOINT"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MissionNode {
    pub id: usize,
    pub kind: MissionNodeKind,
    pub label: &'static str,
    pub pos: Vec3,
    pub vel: Vec3,
    pub anchor_enemy: Option<usize>,
    pub anchor_capital: bool,
    pub local_offset: Vec3,
    pub orbit_angle: f32,
    pub orbit_radius: f32,
    pub orbit_speed: f32,
    pub radius: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub shield: f32,
    pub max_shield: f32,
    pub alive: bool,
    /// For CapitalTorpedo: None = RNS Resolute flagship, Some(i) = friendly relief transport enemy index.
    pub target_ship: Option<usize>,
    /// For HuttSensorBuoy: sweep alert accumulation (0.0..=1.0).
    pub sweep_progress: f32,
}

/// Mission 3 (PeragusDebris): Drifting Republic Fuel Barge waiting for a Telos Jump Beacon lock!
#[derive(Clone, Debug)]
pub struct SalvageBarge {
    pub id: usize,
    pub name: &'static str,
    pub(crate) model: SpaceModelId,
    pub pos: Vec3,
    pub vel: Vec3,
    pub orient: Quat,
    pub hull: f32,
    pub max_hull: f32,
    pub tag_progress: f32,
    pub tagged: bool,
    pub jumped_safe: bool,
    pub destroyed: bool,
}

/// Mission 6 (NarShaddaaConvoy): Disguised orbital freighter requiring close-range Transponder Scan!
#[derive(Clone, Debug)]
pub struct TransponderScanEntry {
    pub enemy_idx: usize,
    pub is_shell_runner: bool,
    pub scan_progress: f32,
    pub scanned: bool,
    pub disabled_for_boarding: bool,
}

/// Collectible mission cargo pod (Encrypted IGBC Ledger Pod / Telos Fuel Bearer-Bond Pod).
#[derive(Clone, Debug)]
pub struct MissionCargoPod {
    pub label: &'static str,
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot: f32,
    pub value_cr: u32,
    pub collected: bool,
    pub color: [f32; 3],
}

/// Per-mission interactive setpiece & objective state backing all 9 `MissionObjectiveKind`s.
#[derive(Clone, Debug, Default)]
pub struct MissionObjectiveState {
    pub nodes: Vec<MissionNode>,
    // Flexible Boarding Umbilical (Telos flagship + Nar Shaddaa Ledger-1 / Nal Hutta Gilded Tithe optional)
    pub umbilical_installed: bool,
    pub umbilical_docked: bool,
    pub boarded_frigate_name: Option<&'static str>,
    pub optional_board_target_enemy: Option<usize>,
    pub optional_board_progress: f32,
    pub optional_board_frigate_name: Option<&'static str>,

    // Mission 2 (OnderonBlockade): Orbital IFF Jammer cleared when Capt. Tarkan Vex falls
    pub onderon_jammer_cleared: bool,

    // Mission 3 (PeragusDebris): Fuel Pockets & Republic Fuel Barges
    pub salvage_barges: Vec<SalvageBarge>,
    pub fuel_pockets_detonated: u32,
    pub fuel_chain_kills: u32,

    // Mission 4 (RepublicConvoyEscort): RNS Resolute Jump Charge & Shootable Capital Torpedoes
    pub jump_charge_pct: f32,
    pub torpedoes_intercepted: u32,
    pub torpedo_spawn_cd: f32,
    pub transports_initial: u32,

    // Mission 5 (DxunMandalorianRaid): Basilisk Drop-Floor Honor & Kandosii Ventral Trench
    pub drop_floor_y: f32,
    pub honor_score: u32,
    pub basilisks_intercepted: u32,
    pub basilisks_landed: u32,
    pub kandosii_vents_tagged: u32,
    pub kandosii_dorsal_armored: bool,

    // Mission 6 (NarShaddaaConvoy): Transponder ID-Scan & IGBC Ledger
    pub scan_targets: Vec<TransponderScanEntry>,
    pub refugees_harmed: u32,
    pub ledger_pod_spawned: bool,
    pub ledger_extracted: bool,

    // Mission 7 (NalHuttaYachtHeist): Sensor Buoys, Belly Vault Clamps, Extraction Ring
    pub buoys_silenced: u32,
    pub buoy_alarm_triggered: bool,
    pub clamps_popped: u32,
    pub bonds_collected: u32,
    pub extraction_ring: Option<(Vec3, f32)>,
    pub extraction_progress: f32,
    pub extracted_clean: bool,

    // Mission 8 (ExchangeShadowFleet): Stygium Cloaking Vision + EMP Relays + Stasis Web Mines
    pub vision_cloaked: bool,
    pub vision_cloak_cycle_t: f32,
    pub vision_exposed_timer: f32,
    pub relays_destroyed: u32,
    pub stasis_drag_timer: f32,
    pub stasis_mine_spawn_cd: f32,

    // Mission 9 (UnknownRegionsVanguard): 4-Phase Centurion Siege
    pub obelisks_shattered: u32,
    pub beam_cycle_t: f32,
    pub beam_charging: bool,
    pub beam_firing: bool,
    pub beam_dir: Vec3,
    pub repair_drones_spawned: bool,
    pub repair_drones_killed: u32,
    pub boss_core_exposed: bool,

    // Shared collectible mission pods (IGBC Ledger / Telos Fuel Bearer-Bonds)
    pub cargo_pods: Vec<MissionCargoPod>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HardpointKind {
    DefenseTurret,
    MissileLauncher,
}

#[derive(Clone, Debug)]
pub struct FrigateHardpoint {
    pub id: usize,
    pub kind: HardpointKind,
    pub label: &'static str,
    pub local_offset: Vec3,
    pub radius: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub fire_cd: f32,
    pub missile_cd: f32,
    pub alive: bool,
}

/// Armed Exchange Supply Frigate carrying targetable Defense Turrets & Missile Launchers plus
/// independent hull integrity so the Ebon Hawk can cleanly disarm it for TSF arrest or boarding,
/// OR obliterate it for Dark Side contraband plunder!
#[derive(Clone, Debug)]
pub struct SupplyFrigate {
    pub id: usize,
    pub name: &'static str,
    pub(crate) model: SpaceModelId,
    pub pos: Vec3,
    pub vel: Vec3,
    pub orient: Quat,
    pub collision_radius: f32,
    pub hull: f32,
    pub max_hull: f32,
    pub shield: f32,
    pub max_shield: f32,
    pub hardpoints: Vec<FrigateHardpoint>,
    pub disarmed: bool,
    pub destroyed: bool,
    pub dying: bool,
    pub dying_timer: f32,
    pub dying_blast_cd: f32,
    pub fleeing: bool,
    pub escaped: bool,
    pub escorted_safe: bool,
}

impl SupplyFrigate {
    pub fn hardpoint_world_pos(&self, hp_idx: usize) -> Vec3 {
        self.pos + self.orient * self.hardpoints[hp_idx].local_offset
    }

    pub fn alive_hardpoints(&self) -> usize {
        self.hardpoints.iter().filter(|h| h.alive).count()
    }
}

/// Floating illegal Exchange contraband pod jettisoned when a supply frigate hull is destroyed.
#[derive(Clone, Debug)]
pub struct ContrabandPod {
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot: f32,
    pub collected: bool,
    pub value_cr: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbushPhase {
    Engage,
    EscortToTelos,
    Resolved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyClass {
    SithInterceptor,
    SithAce,
    HeavyGunship,
    /// Mandalorian *Davaab*-type Neo-Crusader Starfighter (`mando_davaab.glb`).
    MandoDavaab,
    /// Mandalorian *Basilisk* Space-Capable War Droid (`mando_basilisk.glb`).
    MandoBasilisk,
    /// Mandalorian *Jehavey'ir*-type Assault Frigate (`mando_jehaveyir.glb`).
    MandoJehaveyir,
    /// Hutt Cartel *Vaksai* / *Kossak*-era Bronze-Jade Interceptor (`hutt_fighter.glb`).
    HuttFighter,
    /// Hutt Cartel *Minstrel*-class Gilded Luxury Space Yacht (`hutt_yacht.glb`).
    HuttYacht,
    /// Exchange Syndicate Obsidian-Gold Enforcer Starfighter (`exchange_fighter.glb`).
    ExchangeFighter,
    /// Exchange *G0-T0's Vision*-class Stealth Command Yacht (`exchange_yacht.glb`).
    ExchangeYacht,
    /// 3951 BBY Republic *Foray*-class Blockade Runner (`foray_cruiser.glb` — 92 m escort frigate!).
    ForayBlockadeRunner,
    /// 3951 BBY Republic *Inexpugnable*-class Tactical Command Carrier (`inexpugnable_carrier.glb` — 178 m!).
    InexpugnableCarrier,
    /// Civilian / Merchant *Dynamic*-class Light Freighter (`dynamic_merchant.glb`).
    DynamicFreighter,
    /// Corellian / Czerka *Class VI* Modular Bulk Cargo Hauler (`class_vi_hauler.glb`).
    BulkCargoHauler,
    /// *Lethisk*-class Armed Freighter (`lethisk_freighter.glb`).
    LethiskFreighter,
    /// *Ministry*-class Orbital Passenger Shuttle (`ministry_shuttle.glb`).
    MinisterLiner,
    /// Republic *HoloNet* Deep-Space Comms & Telemetry Relay Ship (`holonet_comms.glb`).
    HoloNetCommsShip,
    /// *KT-400* Military Droid & Heavy Cargo Carrier (`kt400_carrier.glb`).
    Kt400Carrier,
    /// Corellian *Tibanna-IX* Pressurized Orbital Fuel Tanker Barge (`tibanna_tanker.glb`).
    TibannaTanker,
}

impl EnemyClass {
    pub fn is_orbital_fleet(self) -> bool {
        matches!(
            self,
            Self::ForayBlockadeRunner
                | Self::InexpugnableCarrier
                | Self::MandoJehaveyir
                | Self::HuttYacht
                | Self::ExchangeYacht
                | Self::DynamicFreighter
                | Self::BulkCargoHauler
                | Self::LethiskFreighter
                | Self::MinisterLiner
                | Self::HoloNetCommsShip
                | Self::Kt400Carrier
                | Self::TibannaTanker
        )
    }

    pub fn collision_radius(self) -> f32 {
        match self {
            Self::InexpugnableCarrier => 48.0,
            Self::ForayBlockadeRunner | Self::MandoJehaveyir | Self::ExchangeYacht => 28.0,
            Self::HuttYacht | Self::BulkCargoHauler | Self::TibannaTanker => 22.0,
            Self::Kt400Carrier => 18.0,
            Self::HoloNetCommsShip => 16.0,
            Self::LethiskFreighter => 14.5,
            Self::MinisterLiner => 12.5,
            Self::DynamicFreighter => 11.5,
            Self::HeavyGunship => 9.8,
            Self::MandoBasilisk => 8.2,
            Self::SithInterceptor
            | Self::SithAce
            | Self::MandoDavaab
            | Self::HuttFighter
            | Self::ExchangeFighter => 6.6,
        }
    }

    /// Canonical Star Wars 3951 BBY ship class / model name shown on the targeting reticle & Target ID datapad.
    pub fn model_name(self, mission: StarfighterMission) -> &'static str {
        match self {
            Self::SithInterceptor => {
                if mission == StarfighterMission::OnderonBlockade {
                    "S-100 STINGER STARFIGHTER"
                } else {
                    "SITH MK-VI INTERCEPTOR"
                }
            }
            Self::SithAce => {
                if mission == StarfighterMission::OnderonBlockade {
                    "S-250 CHELA-CLASS ACE"
                } else {
                    "SITH ELITE INTERCEPTOR"
                }
            }
            Self::HeavyGunship => "HERALD-CLASS GUNSHIP",
            Self::MandoDavaab => "DAVAAB-TYPE STARFIGHTER",
            Self::MandoBasilisk => "BASILISK WAR DROID",
            Self::MandoJehaveyir => "JEHAVEY'IR ASSAULT FRIGATE",
            Self::HuttFighter => "VAKSAI CARTEL FIGHTER",
            Self::HuttYacht => "MINSTREL LUXURY YACHT",
            Self::ExchangeFighter => "EXCHANGE ENFORCER FIGHTER",
            Self::ExchangeYacht => "VISION STEALTH YACHT",
            Self::ForayBlockadeRunner => "FORAY BLOCKADE RUNNER",
            Self::InexpugnableCarrier => "INEXPUGNABLE CARRIER",
            Self::DynamicFreighter => "DYNAMIC-CLASS FREIGHTER",
            Self::BulkCargoHauler => "CLASS-VI BULK HAULER",
            Self::LethiskFreighter => "LETHISK ARMED FREIGHTER",
            Self::MinisterLiner => "MINISTRY ORBITAL SHUTTLE",
            Self::HoloNetCommsShip => "HOLONET COMMS RELAY",
            Self::Kt400Carrier => "KT-400 MILITARY CARRIER",
            Self::TibannaTanker => "TIBANNA-IX FUEL TANKER",
        }
    }

    /// Concise tactical role tag for instant reticle threat identification.
    pub fn role_tag(self) -> &'static str {
        match self {
            Self::SithInterceptor | Self::MandoDavaab | Self::HuttFighter | Self::ExchangeFighter => "INTERCEPTOR",
            Self::SithAce => "ELITE ACE",
            Self::HeavyGunship => "HEAVY GUNSHIP",
            Self::MandoBasilisk => "WAR DROID",
            Self::MandoJehaveyir | Self::ForayBlockadeRunner => "ASSAULT FRIGATE",
            Self::InexpugnableCarrier => "COMMAND CARRIER",
            Self::HuttYacht => "LUXURY YACHT",
            Self::ExchangeYacht => "STEALTH YACHT",
            Self::LethiskFreighter => "ARMED FREIGHTER",
            Self::DynamicFreighter | Self::BulkCargoHauler => "CARGO FREIGHTER",
            Self::Kt400Carrier => "DROID CARRIER",
            Self::TibannaTanker => "FUEL TANKER",
            Self::HoloNetCommsShip => "COMMS RELAY",
            Self::MinisterLiner => "PASSENGER SHUTTLE",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AiBehavior {
    /// Undetected orbital patrol loop before the Ebon Hawk breaks stealth or enters sensor sweep range.
    Patrol,
    Intercept,
    AttackRun,
    HighGBreak,
    CloudEvade,
    OrbitalCrossfire,
    /// Ace Combat 8 Named-Ace reactive perpendicular High-G missile jink + chaff deployment!
    AceMissileJink,
    /// Ace Combat 8 Named-Ace climbing Immelmann / rolling vertical Yo-Yo reversal!
    AceVerticalYoYo,
    /// Ace Combat 8 Named-Ace high-energy boom-and-zoom lead pursuit!
    AceLeadPursuit,
    /// Retreating Exchange escort breaking off toward the outer asteroid perimeter!
    FleeToEdge,
}

#[derive(Clone, Debug)]
pub struct EnemyCraft {
    pub id: usize,
    pub callsign: &'static str,
    pub class: EnemyClass,
    pub iff: ShipIff,
    /// True for the single Named ACE Pilot per sortie (higher maneuverability, reactive jinks, special Ace loot!).
    pub is_named_ace: bool,
    pub fleeing: bool,
    pub escaped: bool,
    pub ace_flare_cd: f32,
    pub ace_taunt_done: bool,
    pub attacked_by_player: bool,
    pub crossfire_target: Option<usize>,
    pub pos: Vec3,
    pub vel: Vec3,
    pub orient: Quat,
    pub hp: f32,
    pub max_hp: f32,
    pub shield: f32,
    pub max_shield: f32,
    pub fire_cd: f32,
    pub missile_cd: f32,
    pub phase: f32,
    behavior: AiBehavior,
    behavior_timer: f32,
    flyby_cd: f32,
    smoke_timer: f32,
    pub alive: bool,
    /// Ace Combat 8 flaming corkscrew death-spiral ("screaming through space on fire as they burn out!").
    pub dying: bool,
    pub dying_timer: f32,
    pub dying_spin: Vec3,
    pub death_trail: Vec<(Vec3, f32)>,
    pub fire_emit_cd: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubsystemKind {
    ShieldGenerator,
    PortTurbolaser,
    StarboardTurbolaser,
    IonEngines,
    BridgeTower,
    HangarDeck,
    SensorArray,
}

impl SubsystemKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::ShieldGenerator => "SHIELD GEN",
            Self::PortTurbolaser => "PORT TURBOLASER",
            Self::StarboardTurbolaser => "STBD TURBOLASER",
            Self::IonEngines => "ION ENGINES",
            Self::BridgeTower => "BRIDGE TOWER",
            Self::HangarDeck => "HANGAR BAY",
            Self::SensorArray => "SENSOR ARRAY",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CapitalSubsystem {
    pub id: usize,
    pub kind: SubsystemKind,
    pub local_offset: Vec3,
    pub radius: f32,
    pub hp: f32,
    pub max_hp: f32,
    pub fire_cd: f32,
    pub missile_cd: f32,
    pub alive: bool,
}

/// 1 regular CM-3 Concussion Missile deals 95 dmg (2 hits down standard 170-188 EHP fighters).
pub const CM3_MISSILE_DAMAGE: f32 = 95.0;
/// 1 S-4 Quad-Lock Cluster Concussion sub-munition deals 195 dmg (1-shots standard 170-188 EHP
/// fighters while Heavy Gunships, Basilisks, Named Aces, and Capitals still require multiple hits!).
pub const CLUSTER_MISSILE_DAMAGE: f32 = 195.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapitalHullShape {
    /// Standard multi-volume prow-tapered cruiser / dreadnought fuselage + bridge + stern.
    Standard,
    /// *Inexpugnable*-class Tactical Command Carrier (`inexpugnable_carrier.glb`): huge circular
    /// hollow ring (`r_in=54m, r_out=74m`), central command sphere (`r=18.5m`), cross-spoke & aft
    /// spine — leaving 3 colossal open fly-through holes!
    InexpugnableRing,
    /// *Swiftsure*-class Republic Battleship (`republic_battleship.glb`): twin forward hangar
    /// prongs flanking an open central starfighter launch canyon (`|x|<10.5m, y>1.0m, z in -114..-42`)!
    TwinProngCanyon,
}

#[inline]
fn obb_local_collision(loc: Vec3, bc: Vec3, bh: Vec3, radius: f32) -> Option<(Vec3, f32)> {
    let rel = loc - bc;
    let clamped = rel.clamp(-bh, bh);
    let diff = rel - clamped;
    let dist_sq = diff.length_squared();
    if dist_sq >= radius * radius {
        return None;
    }
    if dist_sq > 1e-6 {
        let d = dist_sq.sqrt();
        Some((diff / d, radius - d))
    } else {
        let dx = bh.x - rel.x.abs();
        let dy = bh.y - rel.y.abs();
        let dz = bh.z - rel.z.abs();
        if dx <= dy && dx <= dz {
            Some((Vec3::new(if rel.x >= 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0), radius + dx))
        } else if dy <= dz {
            Some((Vec3::new(0.0, if rel.y >= 0.0 { 1.0 } else { -1.0 }, 0.0), radius + dy))
        } else {
            Some((Vec3::new(0.0, 0.0, if rel.z >= 0.0 { 1.0 } else { -1.0 }), radius + dz))
        }
    }
}

/// Exact hollow-ring + central sphere + spokes local-space collision matching `inexpugnable_carrier.glb`!
/// Leaves the giant forward semicircular hole (`r_xz < 54m, z < -9m`) AND both aft quarter holes
/// (`r_xz < 54m, z > +9m, |x| > 11.5m`) 100% open to fly cleanly through!
fn inexpugnable_ring_local_collision(loc: Vec3, radius: f32) -> Option<(Vec3, f32)> {
    let mut best: Option<(Vec3, f32)> = None;
    let mut consider = |hit: Option<(Vec3, f32)>| {
        if let Some((n, pen)) = hit
            && best.is_none_or(|(_, bp)| pen > bp)
        {
            best = Some((n, pen));
        }
    };

    // 1. Hollow Annular Command Ring (`r_in = 54.0 m`, `r_out = 74.0 m`, `hy ~ 8.4..9.8 m`)
    let r_xz = (loc.x * loc.x + loc.z * loc.z).sqrt();
    let hy = 8.4 + (loc.z / 74.0).clamp(0.0, 1.0) * 1.4;
    if r_xz >= 54.0 - radius && r_xz <= 74.0 + radius && loc.y.abs() <= hy + radius {
        let rad_dir = if r_xz > 1e-4 {
            Vec3::new(loc.x / r_xz, 0.0, loc.z / r_xz)
        } else {
            Vec3::X
        };
        if r_xz >= 54.0 && r_xz <= 74.0 && loc.y.abs() <= hy {
            // Strictly inside solid ring wall: push out along nearest face (inner wall, outer wall, or top/bottom)
            let d_in = r_xz - 54.0;
            let d_out = 74.0 - r_xz;
            let d_y = hy - loc.y.abs();
            if d_in <= d_out && d_in <= d_y {
                consider(Some((-rad_dir, radius + d_in)));
            } else if d_out <= d_y {
                consider(Some((rad_dir, radius + d_out)));
            } else {
                consider(Some((Vec3::new(0.0, if loc.y >= 0.0 { 1.0 } else { -1.0 }, 0.0), radius + d_y)));
            }
        } else {
            let r_c = r_xz.clamp(54.0, 74.0);
            let p_ring = Vec3::new(rad_dir.x * r_c, loc.y.clamp(-hy, hy), rad_dir.z * r_c);
            let diff = loc - p_ring;
            let dsq = diff.length_squared();
            if dsq < radius * radius {
                let d = dsq.sqrt();
                let n = if d > 1e-4 { diff / d } else { Vec3::Y };
                consider(Some((n, radius - d)));
            }
        }
    }

    // 2. Central Spherical Tactical Command Core (`(0, 2, 0)`, `r = 18.5 m`)
    let s_diff = loc - Vec3::new(0.0, 2.0, 0.0);
    let s_min = 18.5 + radius;
    let s_dsq = s_diff.length_squared();
    if s_dsq < s_min * s_min {
        let d = s_dsq.sqrt();
        let n = if d > 1e-4 { s_diff / d } else { Vec3::Y };
        consider(Some((n, s_min - d)));
    }

    // 3. Internal Structural Spokes, Prow Bumper, Aft Command Tower & Stern Engine Block
    let boxes: [(Vec3, Vec3); 5] = [
        // Transverse cross-spoke (`X = -54..+54`, leaves forward `z < -8.8` & aft `z > +8.8` wide open!)
        (Vec3::new(0.0, 0.0, 0.0), Vec3::new(54.0, 5.2, 8.8)),
        // Aft fore-aft spine ONLY (`z = +18..+66`; forward `-Z` crescent stays 100% open!)
        (Vec3::new(0.0, 0.0, 38.0), Vec3::new(11.5, 6.2, 28.0)),
        // Aft elevated command tower
        (Vec3::new(0.0, 14.5, 64.0), Vec3::new(16.5, 6.8, 11.5)),
        // Forward armored prow bumper
        (Vec3::new(0.0, 0.0, -68.0), Vec3::new(22.0, 8.8, 9.5)),
        // Stern quad engine manifold
        (Vec3::new(0.0, 0.0, 81.0), Vec3::new(22.0, 9.5, 8.0)),
    ];
    for (bc, bh) in boxes {
        consider(obb_local_collision(loc, bc, bh, radius));
    }
    best
}

/// Returns true when local point `loc` sits cleanly inside one of the *Inexpugnable* carrier's
/// open circular ring holes (without touching the ring wall, central sphere, or spokes)!
#[inline]
fn is_inside_inexpugnable_hole(loc: Vec3, radius: f32) -> bool {
    let r_xz = (loc.x * loc.x + loc.z * loc.z).sqrt();
    r_xz < 52.0 && loc.y.abs() < 15.0 && inexpugnable_ring_local_collision(loc, radius).is_none()
}

/// Exact multi-volume collision for *Swiftsure*-class Republic Battleship (`republic_battleship.glb`),
/// keeping the open central starfighter launch canyon between its twin forward bow prongs flyable!
fn twin_prong_canyon_local_collision(loc: Vec3, radius: f32) -> Option<(Vec3, f32)> {
    let boxes: [(Vec3, Vec3); 5] = [
        // Aft armored main battle-hull (`z = -42..+98`)
        (Vec3::new(0.0, 0.5, 28.0), Vec3::new(42.0, 15.5, 70.0)),
        // Port forward hangar prong (`x = -31.5..-8.5, z = -114..-38`)
        (Vec3::new(-20.0, 0.0, -76.0), Vec3::new(11.5, 11.5, 38.0)),
        // Starboard forward hangar prong (`x = +8.5..+31.5, z = -114..-38`)
        (Vec3::new(20.0, 0.0, -76.0), Vec3::new(11.5, 11.5, 38.0)),
        // Recessed central launch canyon floor (`y <= -1.2`, leaving the open `y >= +5.8` canyon flyable!)
        (Vec3::new(0.0, -5.2, -72.0), Vec3::new(10.5, 4.0, 34.0)),
        // Dorsal bridge citadel & tower
        (Vec3::new(0.0, 27.0, 44.0), Vec3::new(19.0, 14.0, 28.0)),
    ];
    let mut best: Option<(Vec3, f32)> = None;
    for (bc, bh) in boxes {
        if let Some((n, pen)) = obb_local_collision(loc, bc, bh, radius)
            && best.is_none_or(|(_, bp)| pen > bp)
        {
            best = Some((n, pen));
        }
    }
    best
}

#[derive(Clone, Debug)]
pub struct CapitalWarship {
    pub name: &'static str,
    pub hull_shape: CapitalHullShape,
    pub iff: ShipIff,
    pub attacked_by_player: bool,
    pub pos: Vec3,
    pub orient: Quat,
    pub length: f32,
    pub width: f32,
    pub height: f32,
    pub shield: f32,
    pub max_shield: f32,
    pub hull: f32,
    pub max_hull: f32,
    pub subsystems: Vec<CapitalSubsystem>,
    pub destroyed: bool,
    /// Cascading secondary-explosion death collapse before final reactor core breach!
    pub dying: bool,
    pub dying_timer: f32,
    pub dying_blast_cd: f32,
    pub dying_roll: f32,
}

impl CapitalWarship {
    pub fn class_name(&self) -> &'static str {
        if self.name.contains("CENTURION") {
            "CENTURION-CLASS DREADNOUGHT"
        } else if self.name.contains("KANDOSII") {
            "KANDOSII-TYPE DREADNOUGHT"
        } else if self.name.contains("HAMMERHEAD") {
            "HAMMERHEAD-CLASS CRUISER"
        } else if self.name.contains("CHELANDION") {
            "CHELANDION-CLASS CRUISER"
        } else if self.name.contains("SWIFTSURE") {
            "SWIFTSURE-CLASS BATTLESHIP"
        } else if self.name.contains("VISION") {
            "STEALTH COMMAND YACHT"
        } else if self.name.contains("CARRIER") {
            "INEXPUGNABLE HEAVY CARRIER"
        } else {
            "INTERDICTOR SALVAGE CRUISER"
        }
    }

    pub fn subsystem_world_pos(&self, idx: usize) -> Vec3 {
        self.pos + self.orient * self.subsystems[idx].local_offset
    }

    pub fn shield_gen_alive(&self) -> bool {
        self.subsystems
            .iter()
            .any(|s| s.alive && s.kind == SubsystemKind::ShieldGenerator)
    }

    /// Exact multi-volume oriented hull collision test against the Capital Warship's armored fuselage,
    /// hollow circular command ring (`InexpugnableRing`), twin-prong canyon (`TwinProngCanyon`), or
    /// dorsal command bridge superstructure. Returns `Some((world_outward_normal, penetration_depth))`
    /// whenever a sphere at `world_pt` with `radius` contacts or penetrates solid armor — returning
    /// `None` inside open fly-through ring holes and bow launch canyons!
    pub fn closest_hull_collision(&self, world_pt: Vec3, radius: f32) -> Option<(Vec3, f32)> {
        if self.destroyed {
            return None;
        }
        let inv_q = self.orient.inverse();
        let loc = inv_q * (world_pt - self.pos);

        let local_hit = match self.hull_shape {
            CapitalHullShape::InexpugnableRing => inexpugnable_ring_local_collision(loc, radius),
            CapitalHullShape::TwinProngCanyon => twin_prong_canyon_local_collision(loc, radius),
            CapitalHullShape::Standard => {
                let hl = self.length * 0.5;
                let hw = self.width * 0.5;
                let hh = self.height * 0.5;
                // Tapered prow check: narrow half-width smoothly toward the forward tip (-hl) so near-misses past
                // the sharp spearhead bow never collide with empty air!
                let prow_t = ((loc.z + hl) / (self.length * 0.48)).clamp(0.22, 1.0);
                let boxes: [(Vec3, Vec3); 3] = [
                    // 1. Primary sculpted armored fuselage (prow-tapered)
                    (Vec3::new(0.0, 0.0, 0.0), Vec3::new(hw * prow_t, hh * 0.62, hl * 0.92)),
                    // 2. Dorsal stepped superstructure & command bridge tower
                    (Vec3::new(0.0, hh * 0.85, hl * 0.20), Vec3::new(hw * 0.44, hh * 0.55, hl * 0.24)),
                    // 3. Stern engine manifold & aft engineering block
                    (Vec3::new(0.0, 0.0, hl * 0.68), Vec3::new(hw * 0.68, hh * 0.46, hl * 0.22)),
                ];
                let mut best: Option<(Vec3, f32)> = None;
                for (bc, bh) in boxes {
                    if let Some((n, pen)) = obb_local_collision(loc, bc, bh, radius)
                        && best.is_none_or(|(_, bp)| pen > bp)
                    {
                        best = Some((n, pen));
                    }
                }
                best
            }
        };
        local_hit.map(|(loc_n, pen)| ((self.orient * loc_n).normalize_or_zero(), pen))
    }
}

#[derive(Clone, Debug)]
pub struct WingmanAgent {
    pub callsign: &'static str,
    pub pos: Vec3,
    pub vel: Vec3,
    pub orient: Quat,
    pub fire_cd: f32,
    pub missile_cd: f32,
    pub formation_side: f32,
}

#[derive(Clone, Debug)]
pub struct TurretUnit {
    pub local_mount: Vec3,
    pub is_dorsal: bool,
    pub yaw: f32,
    pub pitch: f32,
    pub recoil: f32,
    pub muzzle_flash: f32,
    pub fire_cd: f32,
    pub alt_barrel: bool,
    pub world_aim_dir: Vec3,
}

impl TurretUnit {
    fn new(local_mount: Vec3, is_dorsal: bool) -> Self {
        Self {
            local_mount,
            is_dorsal,
            yaw: 0.0,
            pitch: if is_dorsal { 0.08 } else { -0.08 },
            recoil: 0.0,
            muzzle_flash: 0.0,
            fire_cd: 0.0,
            alt_barrel: false,
            world_aim_dir: Vec3::NEG_Z,
        }
    }

    /// Computes desired local `(yaw, pitch)` to point along `local_dir` (where `-Z` is forward)
    /// and slews smoothly at `slew_rate` rad/s while enforcing dorsal/ventral hemisphere stops.
    fn slew_toward_local(&mut self, local_dir: Vec3, slew_rate: f32, dt: f32) -> f32 {
        let d = local_dir.normalize_or_zero();
        if d.length_squared() < 1e-4 {
            return PI;
        }
        let horiz = (d.x * d.x + d.z * d.z).sqrt();
        let target_yaw = if horiz < 1e-3 { self.yaw } else { (-d.x).atan2(-d.z) };
        let raw_pitch = d.y.atan2(horiz.max(1e-4));
        let target_pitch = if self.is_dorsal {
            raw_pitch.clamp(-0.18, 1.38)
        } else {
            raw_pitch.clamp(-1.38, 0.18)
        };
        if !self.yaw.is_finite() {
            self.yaw = 0.0;
        }
        let dyaw = (target_yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        let max_step = slew_rate * dt;
        self.yaw = (self.yaw + dyaw.clamp(-max_step, max_step) + PI).rem_euclid(TAU) - PI;
        let dpitch = target_pitch - self.pitch;
        self.pitch += dpitch.clamp(-max_step, max_step);

        let cur_dir = self.local_barrel_dir();
        cur_dir.dot(d).clamp(-1.0, 1.0).acos()
    }

    pub fn local_barrel_dir(&self) -> Vec3 {
        let q = Quat::from_euler(glam::EulerRot::YXZ, self.yaw, self.pitch, 0.0);
        (q * Vec3::NEG_Z).normalize()
    }
}

#[derive(Clone, Debug)]
pub struct SpaceBolt {
    pub pos: Vec3,
    pub vel: Vec3,
    pub ttl: f32,
    pub from_player: bool,
    pub from_wingman: bool,
    pub from_neutral: bool,
    pub damage: f32,
    pub color: [f32; 3],
    pub length: f32,
}

#[derive(Clone, Debug)]
pub struct GuidedMissile {
    pub pos: Vec3,
    pub vel: Vec3,
    pub ttl: f32,
    pub age: f32,
    pub from_player: bool,
    pub from_neutral: bool,
    pub kind: OrdnanceKind,
    pub target: Option<TargetId>,
    pub target_player: bool,
    pub decoyed: bool,
    pub was_close_threat: bool,
    pub speed: f32,
    pub max_turn_accel: f32,
    pub damage: f32,
    pub splash_radius: f32,
    pub trail: Vec<Vec3>,
}

#[derive(Clone, Debug)]
pub struct FlareParticle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub ttl: f32,
    pub max_ttl: f32,
}

/// Ace Combat 8 dynamic structural debris chunk â€” tumbles through space and damages nearby craft!
#[derive(Clone, Debug)]
pub struct DebrisChunk {
    pub pos: Vec3,
    pub vel: Vec3,
    pub rot: Vec3,
    pub ang_vel: Vec3,
    pub size: Vec3,
    pub color: [f32; 3],
    pub ttl: f32,
    pub hot: f32,
    pub lethal_timer: f32,
}

#[derive(Clone, Debug)]
pub struct ExplosionFx {
    pub pos: Vec3,
    pub age: f32,
    pub max_age: f32,
    pub max_radius: f32,
    pub color: [f32; 3],
}

/// Expanding tilted 3D Star Wars / Ace Combat 8 detonation plasma shockwave ring!
#[derive(Clone, Debug)]
pub struct ShockRingFx {
    pub pos: Vec3,
    pub axis: Vec3,
    pub age: f32,
    pub max_age: f32,
    pub max_radius: f32,
    pub color: [f32; 3],
}

/// Volumetric burning fireballs, embers & dark charcoal smoke puffs streaming off dying ships!
#[derive(Clone, Debug)]
pub struct FireSmokePuff {
    pub pos: Vec3,
    pub vel: Vec3,
    pub age: f32,
    pub max_age: f32,
    pub radius: f32,
    pub color: [f32; 3],
    pub dark_smoke: bool,
}

#[derive(Clone, Debug)]
pub struct SpaceCloud {
    pub pos: Vec3,
    pub radius: f32,
    pub color: [f32; 3],
    pub has_lightning: bool,
    pub seed: f32,
}

/// Pressurized cold-gas RCS attitude thruster air burst puff venting from hull vernier nozzles.
#[derive(Clone, Debug)]
pub struct RcsPuff {
    pub pos: Vec3,
    pub vel: Vec3,
    pub age: f32,
    pub max_age: f32,
    pub size: f32,
}

#[derive(Clone, Debug)]
struct RadioLine {
    speaker: &'static str,
    text: String,
    color: [f32; 3],
    ttl: f32,
}

#[derive(Clone, Debug)]
struct PendingClusterShot {
    delay: f32,
    target: Option<TargetId>,
    side: f32,
}

/// Singularity-free horizon-stabilized orientation along forward direction `fwd` (`-Z` forward).
/// Unlike `Quat::from_rotation_arc(Vec3::NEG_Z, fwd)` — which violently flips 180° around its roll
/// axis whenever a ship heads near `+Z` — this builds a smooth orthonormal basis with pole protection
/// and positive-hemisphere shortest-arc slerp so ships NEVER jiggle or twitch in combat!
fn orient_along_stable(prev: Quat, fwd: Vec3, bank_rad: f32) -> Quat {
    let f = fwd.normalize_or_zero();
    if f.length_squared() < 1e-5 {
        return prev;
    }
    let pole_t = ((f.y.abs() - 0.72) / 0.24).clamp(0.0, 1.0);
    let pole_s = pole_t * pole_t * (3.0 - 2.0 * pole_t);
    let prev_up = (prev * Vec3::Y).normalize_or_zero();
    let blended_up = Vec3::Y.lerp(prev_up, pole_s);
    let ref_up = if blended_up.cross(f).length_squared() > 1e-4 {
        blended_up.normalize_or_zero()
    } else if prev_up.cross(f).length_squared() > 1e-4 {
        prev_up
    } else {
        let prev_r = (prev * Vec3::X).normalize_or_zero();
        if prev_r.cross(f).length_squared() > 1e-4 { prev_r } else { Vec3::X }
    };
    let right = f.cross(ref_up).normalize_or_zero();
    let up = right.cross(f).normalize_or_zero();
    let effective_bank = bank_rad * (1.0 - pole_s);
    let mut target = (Quat::from_mat3(&glam::Mat3::from_cols(right, up, -f))
        * Quat::from_rotation_z(effective_bank))
    .normalize();
    if prev.dot(target) < 0.0 {
        target = -target;
    }
    target
}

fn smooth_orient_along(prev: Quat, fwd: Vec3, bank_rad: f32, rate: f32, dt: f32) -> Quat {
    let target = orient_along_stable(prev, fwd, bank_rad);
    prev.slerp(target, (rate * dt).min(1.0)).normalize()
}

fn closest_point_on_segment(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq <= 1e-6 {
        return a;
    }
    let t = (p - a).dot(ab) / len_sq;
    a + ab * t.clamp(0.0, 1.0)
}

/// Draws an authentic KOTOR II / *Star Wars: Jedi Starfighter* chamfered octagonal obsidian-sapphire
/// translucent holo-datapad with subtle horizontal CRT scanlines, double beveled borders, and bright
/// Old Republic corner reinforcement caps.
fn draw_kotor_panel(hud: &mut Hud2D, x: f32, y: f32, w: f32, h: f32, border: [f32; 4]) {
    let c = 10.0f32.min(w * 0.16).min(h * 0.28);
    let oct = [
        (x + c, y),
        (x + w - c, y),
        (x + w, y + c),
        (x + w, y + h - c),
        (x + w - c, y + h),
        (x + c, y + h),
        (x, y + h - c),
        (x, y + c),
    ];
    // Smooth top-to-bottom sapphire-obsidian translucent glass fill
    hud.poly_grad(
        &oct,
        y,
        y + h,
        [0.012, 0.056, 0.088, 0.84],
        [0.005, 0.020, 0.036, 0.89],
    );
    // Whisper-subtle Star Wars holographic scanlines across the glass
    let mut sy = y + 4.0;
    while sy < y + h - 3.0 {
        let inset = if sy < y + c {
            c - (sy - y)
        } else if sy > y + h - c {
            c - (y + h - sy)
        } else {
            1.0
        };
        hud.line_px((x + inset + 2.0, sy), (x + w - inset - 2.0, sy), 0.45, [border[0], border[1], border[2], 0.038]);
        sy += 4.0;
    }
    // Outer chamfered bevel + recessed inner hairline
    hud.poly_outline(&oct, 0.95, border);
    let ic = (c - 1.8).max(2.0);
    let ix = x + 3.0;
    let iy = y + 3.0;
    let iw = (w - 6.0).max(4.0);
    let ih = (h - 6.0).max(4.0);
    let inner_oct = [
        (ix + ic, iy),
        (ix + iw - ic, iy),
        (ix + iw, iy + ic),
        (ix + iw, iy + ih - ic),
        (ix + iw - ic, iy + ih),
        (ix + ic, iy + ih),
        (ix, iy + ih - ic),
        (ix, iy + ic),
    ];
    hud.poly_outline(&inner_oct, 0.55, [border[0], border[1], border[2], border[3] * 0.28]);

    // Bright Old Republic / Jedi Starfighter corner chamfer reinforcement brackets!
    let brt = [
        (border[0] * 1.25 + 0.10).min(1.0),
        (border[1] * 1.18 + 0.06).min(1.0),
        (border[2] * 1.12 + 0.04).min(1.0),
        (border[3] * 1.12).min(1.0),
    ];
    let arm = 9.0f32.min(w * 0.16);
    // Top-left & bottom-right chamfer accent highlights
    hud.line_px((x, y + c + arm), (x, y + c), 1.45, brt);
    hud.line_px((x, y + c), (x + c, y), 1.55, brt);
    hud.line_px((x + c, y), (x + c + arm, y), 1.45, brt);
    hud.line_px((x + w - c - arm, y + h), (x + w - c, y + h), 1.45, brt);
    hud.line_px((x + w - c, y + h), (x + w, y + h - c), 1.55, brt);
    hud.line_px((x + w, y + h - c), (x + w, y + h - c - arm), 1.45, brt);
    // Secondary crisp corner diagonal pips on top-right & bottom-left
    hud.line_px((x + w - c, y), (x + w, y + c), 1.35, [0.98, 0.80, 0.30, border[3] * 0.90]);
    hud.line_px((x, y + h - c), (x + c, y + h), 1.35, [0.98, 0.80, 0.30, border[3] * 0.90]);
}

/// Draws a KOTOR II / *Jedi Starfighter* chamfered datapad with an angled top header ribbon,
/// glowing diamond status pip, gold accent rule, and decorative Aurebesh micro-sigils.
fn draw_kotor_header_panel(
    hud: &mut Hud2D,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    border: [f32; 4],
    title: &str,
    title_col: [f32; 4],
    aurebesh_seed: usize,
) {
    draw_kotor_panel(hud, x, y, w, h, border);
    let c = 10.0f32.min(w * 0.16).min(h * 0.28);
    let hdr_h = 21.0f32.min(h * 0.42);
    let hdr_poly = [
        (x + c, y + 1.0),
        (x + w - c, y + 1.0),
        (x + w - 1.0, y + c),
        (x + w - 1.0, y + hdr_h),
        (x + 1.0, y + hdr_h),
        (x + 1.0, y + c),
    ];
    hud.poly_grad(
        &hdr_poly,
        y,
        y + hdr_h,
        [border[0] * 0.26, border[1] * 0.30, border[2] * 0.34, 0.56],
        [border[0] * 0.10, border[1] * 0.14, border[2] * 0.18, 0.32],
    );
    // Tapered gold-to-teal divider rule under header bar
    hud.line_px((x + 4.0, y + hdr_h), (x + w * 0.36, y + hdr_h), 0.95, [0.98, 0.80, 0.30, 0.85]);
    hud.line_px((x + w * 0.36, y + hdr_h), (x + w - 4.0, y + hdr_h), 0.70, [border[0], border[1], border[2], 0.52]);
    // Glowing status diamond pip left of title
    let dx = x + 13.0;
    let dy = y + hdr_h * 0.52;
    let d_col = [0.98, 0.82, 0.32, 0.96];
    hud.line_px((dx, dy - 3.5), (dx + 3.5, dy), 1.1, d_col);
    hud.line_px((dx + 3.5, dy), (dx, dy + 3.5), 1.1, d_col);
    hud.line_px((dx, dy + 3.5), (dx - 3.5, dy), 1.1, d_col);
    hud.line_px((dx - 3.5, dy), (dx, dy - 3.5), 1.1, d_col);
    hud.text(x + 22.0, y + 6.5, 1.12, title_col, title);
    // Subtle decorative Aurebesh micro-sigil strip on top-right of header!
    if w >= 210.0 {
        hud.aurebesh_strip(x + w - 42.0, y + 7.0, 6.0, [border[0], border[1], border[2], 0.44], 4, aurebesh_seed);
    }
}

/// Draws a miniature *Star Wars: Jedi Starfighter* overhead *Ebon Hawk* saucer & twin-mandible vector
/// silhouette wrapped inside 4 independent directional deflector shield arcs (`FORE / STBD / AFT / PORT`)!
fn draw_ebon_hawk_shield_wireframe(
    hud: &mut Hud2D,
    cx: f32,
    cy: f32,
    r: f32,
    quad_fracs: [f32; 4],
    quad_flashes: [f32; 4],
    hull_frac: f32,
) {
    let hu = hull_frac.clamp(0.0, 1.0);
    let hull_col = if hu < 0.30 {
        [1.0, 0.24, 0.20, 0.96]
    } else if hu < 0.62 {
        [1.0, 0.78, 0.24, 0.95]
    } else {
        [0.24, 0.96, 0.74, 0.94]
    };

    // 4 independent directional deflector shield quadrants: 0=Fore, 1=Stbd, 2=Aft, 3=Port!
    let sr = r * 1.15;
    let quad_spans: [(f32, f32); 4] = [
        (-PI * 0.72, -PI * 0.28), // 0: Fore shield arc (-Z)
        (-PI * 0.22,  PI * 0.22), // 1: Starboard shield arc (+X)
        ( PI * 0.28,  PI * 0.72), // 2: Aft shield arc (+Z)
        ( PI * 0.78,  PI * 1.22), // 3: Port shield arc (-X)
    ];
    for (qi, &(a0, a1)) in quad_spans.iter().enumerate() {
        let qf = quad_fracs[qi].clamp(0.0, 1.0);
        let fl = quad_flashes[qi].clamp(0.0, 1.0);
        let base_c = if qf <= 0.01 {
            [0.52, 0.14, 0.14, 0.36]
        } else if qf < 0.30 {
            [1.0, 0.26, 0.18, 0.88 + qf * 0.35]
        } else if qf < 0.60 {
            [1.0, 0.74, 0.18, 0.86 + qf * 0.18]
        } else {
            [0.24, 0.86, 1.0, 0.56 + qf * 0.42]
        };
        let c = if fl > 0.04 {
            let f = fl * 0.65;
            [
                (base_c[0] + (1.0 - base_c[0]) * f).min(1.0),
                (base_c[1] + (0.92 - base_c[1]) * f).min(1.0),
                (base_c[2] + (0.85 - base_c[2]) * f).min(1.0),
                (base_c[3] + fl * 0.35).min(1.0),
            ]
        } else {
            base_c
        };
        let w = if qf <= 0.01 {
            0.95 + fl * 1.1
        } else {
            1.35 + qf * 1.25 + fl * 0.85
        };
        hud.arc_px(cx, cy, sr, sr, a0, a1, 10, w, c);
        if qf > 0.50 {
            hud.arc_px(
                cx,
                cy,
                sr + 3.4,
                sr + 3.4,
                a0 + 0.08,
                a1 - 0.08,
                8,
                0.75,
                [0.44, 0.94, 1.0, (qf - 0.35).clamp(0.15, 0.62)],
            );
        } else if fl > 0.08 {
            hud.arc_px(
                cx,
                cy,
                sr + 3.8,
                sr + 3.8,
                a0 + 0.04,
                a1 - 0.04,
                8,
                1.05,
                [1.0, 0.42, 0.22, fl * 0.78],
            );
        }
    }

    // Crisp overhead *Ebon Hawk* asymmetric saucer + twin forward mandibles vector silhouette!
    let s = r * 0.76;
    // Main Corellian circular saucer body
    hud.arc_px(cx, cy + s * 0.16, s * 0.78, s * 0.62, -PI * 0.18, PI * 1.18, 16, 1.15, hull_col);
    // Twin forward bow mandibles + central cockpit canopy dome
    hud.line_px((cx - s * 0.58, cy - s * 0.10), (cx - s * 0.34, cy - s * 0.96), 1.15, hull_col);
    hud.line_px((cx - s * 0.34, cy - s * 0.96), (cx - s * 0.12, cy - s * 0.96), 1.15, hull_col);
    hud.line_px((cx - s * 0.12, cy - s * 0.96), (cx - s * 0.12, cy - s * 0.32), 1.0, hull_col);
    hud.line_px((cx + s * 0.58, cy - s * 0.10), (cx + s * 0.34, cy - s * 0.96), 1.15, hull_col);
    hud.line_px((cx + s * 0.34, cy - s * 0.96), (cx + s * 0.12, cy - s * 0.96), 1.15, hull_col);
    hud.line_px((cx + s * 0.12, cy - s * 0.96), (cx + s * 0.12, cy - s * 0.32), 1.0, hull_col);
    // Center dorsal turret ring & warm twin sublight engine bar
    hud.arc_px(cx, cy + s * 0.14, s * 0.22, s * 0.22, 0.0, TAU, 10, 0.9, [0.98, 0.84, 0.34, 0.88]);
    hud.line_px((cx - s * 0.34, cy + s * 0.78), (cx + s * 0.34, cy + s * 0.78), 1.5, [1.0, 0.72, 0.24, 0.92]);
}

/// Draws a sleek centered Star Wars HoloNet / KOTOR II chamfered transmission ribbon whenever a crew
/// member or enemy commander speaks (never blocks the left/right cockpit overhead switches!).
fn draw_kotor_top_dialogue(hud: &mut Hud2D, speaker: &str, text: &str, speaker_rgb: [f32; 3], alpha: f32, elapsed: f32) {
    if alpha <= 0.02 {
        return;
    }
    let max_w = 1140.0f32;
    let base_scale = 1.08f32;
    let raw_text_w = hud.measure_text_px(base_scale, text).max(1.0);
    let text_scale = if raw_text_w > max_w - 68.0 {
        (base_scale * (max_w - 68.0) / raw_text_w).clamp(0.76, base_scale)
    } else {
        base_scale
    };
    let fitted_w = hud.measure_text_px(text_scale, text);
    let w = (fitted_w + 84.0).clamp(480.0, max_w);
    let x = 640.0 - w * 0.5;
    let y = 6.0;
    let h = 44.0;
    let c = 12.0;
    let pts = [
        (x + c * 0.5, y),
        (x + w - c * 0.5, y),
        (x + w, y + c * 0.5),
        (x + w - c, y + h),
        (x + c, y + h),
        (x, y + c * 0.5),
    ];
    hud.poly_grad(
        &pts,
        y,
        y + h,
        [0.010, 0.044, 0.070, 0.86 * alpha],
        [0.004, 0.016, 0.028, 0.92 * alpha],
    );
    let rim = [0.18, 0.84, 0.78, 0.80 * alpha];
    let gold = [0.98, 0.80, 0.30, 0.86 * alpha];
    hud.poly_outline(&pts, 0.95, rim);
    // Top Old Republic gold header accent ticks
    hud.line_px((x + w * 0.5 - 92.0, y), (x + w * 0.5 + 92.0, y), 1.4, gold);
    hud.line_px((x + c + 12.0, y + h), (x + w - c - 12.0, y + h), 1.2, [0.22, 0.90, 0.84, 0.65 * alpha]);

    // Animated 5-bar Star Wars HoloNet voice-link waveform on the left of the speaker nameplate!
    let spk_w = hud.measure_text_px(1.12, speaker);
    let eq_x = 640.0 - spk_w * 0.5 - 32.0;
    for bi in 0..5 {
        let ph = elapsed * 14.0 + bi as f32 * 1.3;
        let bh = 2.5 + (ph.sin() * 0.5 + 0.5) * 6.5;
        hud.rect(
            eq_x + bi as f32 * 4.2,
            y + 13.5 - bh * 0.5,
            2.2,
            bh,
            [speaker_rgb[0], speaker_rgb[1], speaker_rgb[2], 0.90 * alpha],
        );
    }
    // Decorative Aurebesh comm channel sigil on the right of speaker nameplate!
    hud.aurebesh_strip(640.0 + spk_w * 0.5 + 14.0, y + 7.5, 6.5, [0.98, 0.80, 0.30, 0.55 * alpha], 3, speaker.len());

    hud.text_centered(
        640.0,
        y + 7.0,
        1.12,
        [speaker_rgb[0], speaker_rgb[1], speaker_rgb[2], 0.98 * alpha],
        speaker,
    );
    hud.text_centered(
        640.0,
        y + 25.0,
        text_scale,
        [0.90, 0.97, 1.0, 0.98 * alpha],
        text,
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CombatPhase {
    Active,
    /// Smooth Ace Combat-style live 3D cinematic fly-out after final kill / Dxun escape / defeat
    /// (explosions & debris finish in slow-mo, Ebon Hawk banks onto escape/approach vector with
    /// twin afterburners, letterbox & Atton radio play before cross-fading cleanly into Debrief).
    Outro,
    Debrief,
    /// Smooth 0.85 s cinema fade-to-black curtain + audio fade-out leading cleanly into retail
    /// cinematics (`OndScn03` + `OndMov03` for Onderon -> Dxun) or back onto the Ebon Hawk deck.
    FadeOut,
}

const OUTRO_DURATION_S: f32 = 3.4;
const OUTRO_SKIP_AFTER_S: f32 = 1.1;
const FADE_OUT_DURATION_S: f32 = 0.85;

const BOLT_SPEED_PLAYER: f32 = 840.0;
const BOLT_SPEED_ENEMY: f32 = 310.0;

/// Automatic per-sortie playtest telemetry writer (`logs/space_<mission>_<unix_ts>.log`).
/// Captures asset load time, controller/keyboard target & weapon events, ordnance hits/evades,
/// radio lines, 5-second FPS/flight heartbeats, and final sortie outcome so every playtest can
/// be audited and tuned quantitatively.
struct SpacePlaytestLogInner {
    path: std::path::PathBuf,
    writer: BufWriter<File>,
    heartbeat_accum: f32,
    heartbeat_frames: u32,
    heartbeat_max_dt_ms: f32,
    pad_logged: bool,
    summary_written: bool,
}

impl Drop for SpacePlaytestLogInner {
    fn drop(&mut self) {
        let _ = self.writer.flush();
    }
}

#[derive(Clone)]
struct SpacePlaytestLog(std::sync::Arc<std::sync::Mutex<SpacePlaytestLogInner>>);

impl std::fmt::Debug for SpacePlaytestLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SpacePlaytestLog(..)")
    }
}

impl SpacePlaytestLog {
    fn open(mission: StarfighterMission, loadout: &SpaceLoadout, segment: Option<SpaceTurretSegment>) -> Option<Self> {
        let slug = match mission {
            StarfighterMission::PeragusDebris => "peragus_salvage",
            StarfighterMission::TelosExchangeAmbush => "telos_ambush",
            StarfighterMission::RepublicConvoyEscort => "republic_convoy",
            StarfighterMission::OnderonBlockade => "onderon_blockade",
            StarfighterMission::DxunMandalorianRaid => "dxun_mandalorians",
            StarfighterMission::NarShaddaaConvoy => "nar_shaddaa_convoy",
            StarfighterMission::NalHuttaYachtHeist => "nal_hutta_heist",
            StarfighterMission::ExchangeShadowFleet => "exchange_shadow",
            StarfighterMission::UnknownRegionsVanguard => "unknown_regions",
        };
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        if dir.ends_with("release") || dir.ends_with("debug") {
            if let Some(p1) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
                if p1.join("assets").is_dir() {
                    dir = p1.to_path_buf();
                }
            }
        }
        let log_dir = dir.join("logs");
        let _ = fs::create_dir_all(&log_dir);
        let path = log_dir.join(format!("space_{slug}_{ts}.log"));
        let file = File::create(&path).ok()?;
        let mut writer = BufWriter::new(file);
        let _ = writeln!(
            writer,
            "=== PROJECT REDEMPTION SPACE COMBAT TELEMETRY ===\nmission={:?} ({})\nsegment={:?}\nmusic={}\nloadout=eng:T{} wep:T{} shd:T{} avi:T{} hk47_assembled={} credits={}\nconcussion={} proton={} cluster={} qaam={} ion={} flares={}",
            mission,
            mission.display_name(),
            segment,
            space_mission_music(mission),
            loadout.engine_tier,
            loadout.turret_tier,
            loadout.shield_tier,
            loadout.avionics_tier,
            loadout.hk47_assembled,
            loadout.credits,
            loadout.concussion,
            loadout.proton_torps,
            loadout.cluster_pods,
            loadout.qaam_missiles,
            loadout.ion_bursts,
            loadout.flares,
        );
        let _ = writer.flush();
        println!("space_log: recording sortie telemetry -> {}", path.display());
        Some(Self(std::sync::Arc::new(std::sync::Mutex::new(SpacePlaytestLogInner {
            path,
            writer,
            heartbeat_accum: 0.0,
            heartbeat_frames: 0,
            heartbeat_max_dt_ms: 0.0,
            pad_logged: false,
            summary_written: false,
        }))))
    }

    fn event(&self, elapsed: f32, tag: &str, msg: impl std::fmt::Display) {
        if let Ok(mut g) = self.0.lock() {
            let _ = writeln!(g.writer, "[T+{elapsed:07.2}s] [{tag}] {msg}");
            let _ = g.writer.flush();
        }
    }

    fn flush(&self) {
        if let Ok(mut g) = self.0.lock() {
            let _ = g.writer.flush();
        }
    }
}

#[derive(Clone, Debug)]
pub struct StarfighterState {
    pub mission: StarfighterMission,
    pub campaign_segment: Option<SpaceTurretSegment>,
    pub loadout: SpaceLoadout,
    pub restock_spent: u32,
    pub phase: CombatPhase,
    pub outro_timer: f32,
    pub debrief_timer: f32,
    pub fade_out_timer: f32,
    pub paused: bool,
    pub finished: bool,
    pub won: bool,
    pub want_redeploy: bool,
    pub elapsed: f32,

    // 6-DOF Quaternion Ebon Hawk flight state
    pub player_pos: Vec3,
    pub player_orient: Quat,
    pub player_vel: Vec3,
    pub ang_vel: Vec3,
    pub throttle: f32,
    pub speed: f32,
    pub g_load: f32,
    pub aoa_rad: f32,
    pub high_g_active: bool,
    pub psm_active: bool,
    pub afterburner_active: bool,
    /// Elite Dangerousâ€“style Flight Assist (`true` = regular drag & inertial damping; `false` = pure Newtonian drift).
    pub flight_assist: bool,
    pub fa_reengage_timer: f32,
    pub fa_slip_deg: f32,
    pub engine_burn: f32,
    /// Live RCS attitude thruster intensities (`-1..+1` pitch/yaw/roll, `0..1` forward retro brake).
    pub rcs_pitch: f32,
    pub rcs_yaw: f32,
    pub rcs_roll: f32,
    pub rcs_brake: f32,
    pub rcs_puffs: Vec<RcsPuff>,
    pub control_mode: FlightControlMode,
    pub camera_mode: SpaceCameraMode,
    pub track_cam_held: bool,
    pub cam_pos: Vec3,
    pub cam_look: Vec3,
    pub cam_up: Vec3,
    pub cam_fov_deg: f32,
    pub cockpit_head_off: Vec3,
    pub cockpit_head_rot: Vec3,
    /// Pilot head freelook `(yaw_rad [+left/-right], pitch_rad [+up/-down])` to inspect the 2-seat cabin!
    pub cockpit_freelook: glam::Vec2,
    pub cockpit_yoke_pitch: f32,
    pub cockpit_yoke_roll: f32,
    pub cockpit_throttle_reach: f32,
    cockpit_throttle_hold_s: f32,
    prev_throttle: f32,
    pub cockpit_cannon_flash: f32,
    pub shake_trauma: f32,
    pub shield_hit_flash: f32,
    pub gun_hit_marker: f32,
    pub kill_flash: f32,

    // Vitals & Force Exile Powers (Directional 4-Quadrant Deflector Shields: 0=Fore, 1=Stbd, 2=Aft, 3=Port)
    pub hull: f32,
    pub max_hull: f32,
    pub shield: f32,
    pub max_shield: f32,
    pub max_quad_shield: f32,
    pub shield_quads: [f32; 4],
    pub shield_quad_flash: [f32; 4],
    pub shield_regen_delay: f32,
    /// Brief 0.42s shield-collapse shock buffer so a simultaneous burst never insta-deletes hull in 1 frame!
    pub hull_grace_timer: f32,
    /// Global enemy missile launch stagger (3.4s) & volley slot budget so the player always has a fair dodge window!
    pub enemy_missile_stagger_cd: f32,
    pub enemy_volley_cd: f32,
    pub incoming_lock_warning_s: f32,
    pub force: f32,
    pub reflex_timer: f32,
    pub shield_boost_timer: f32,
    pub shockwave_radius: f32,

    // Swiveling Dorsal & Ventral Blaster Turrets + Crew Gunner Tracking Lock + Mouse/Stick Aim
    pub dorsal_turret: TurretUnit,
    pub ventral_turret: TurretUnit,
    pub turret_order: TurretOrder,
    pub turret_heat: f32,
    pub turret_overheated: bool,
    pub cursor_ndc: (f32, f32),
    pub cursor_idle_s: f32,
    pub turret_aim_world: Vec3,
    pub turret_lead_locked: bool,
    /// Crew gunner optical rangefinder tracking lock (`0.0..=1.0`) as turrets slew onto the locked target!
    pub turret_track_lock: f32,
    pub turret_gunner_slewing: bool,
    pub forward_fire_cd: f32,

    // Guided Ordnance, AC8 Dual Special Weapons & Lore-Accurate 3951 BBY Lock-On
    pub active_ordnance: OrdnanceKind,
    pub locked_target: Option<TargetId>,
    pub lock_progress: f32,
    pub shoot_cue: bool,
    pub multi_targets: Vec<TargetId>,
    pub multi_lock_progress: Vec<(TargetId, f32)>,
    pub concussion_tube_cd: [f32; 2],
    pub spw_cd: f32,
    pub flare_cd: f32,
    pub incoming_missile_alert: bool,
    pub missiles_evaded: u32,
    pub evade_banner_timer: f32,
    /// Count of clean Ace Combat "THREADED THE NEEDLE!" fly-throughs through capital ring holes / canyons!
    pub needle_threads: u16,
    needle_thread_cd: f32,
    needle_prev_inside: bool,
    pub in_cloud_cover: bool,
    pub cloud_lightning_flash: f32,
    pending_cluster: Vec<PendingClusterShot>,
    /// Frozen Ace Combat-style snapshot ring so rapid `Y` / `Tab` target cycling smoothly visits
    /// every single fighter and hardpoint in the sky without ever bouncing or getting stuck!
    target_cycle_snapshot: Vec<TargetId>,
    target_cycle_age: f32,

    // Live Analog Controller Frame & Haptic Rumble
    pub pad_input: FlightPadInput,
    pub pending_rumble: Option<(f32, f32, u32)>,
    /// Live viewport aspect ratio (`width / height`) for accurate non-16:9 mouse turret aiming.
    pub viewport_aspect: f32,
    /// Snapshot of loadout at sortie launch so Pause -> Restart cannot launder loot/bounty credits.
    initial_loadout: SpaceLoadout,

    // Canonical Onderon Orbital Chaos, Named Ace Loot, Dxun Escape Vector & 3-Level Radar
    pub radar_zoom: RadarZoom,
    pub onderon_chaos_triggered: bool,
    pub onderon_chaos_banner_timer: f32,
    pub loot_credits: u32,
    pub fighter_loot_drops: u8,
    pub neutral_loot_drops: u8,
    pub kills_neutral: u32,
    /// Optional HUD-free studio lighting turntable mode (`Some(1..=5)`) for close-up RX 7900 XTX model QA.
    pub studio_showcase: Option<u8>,
    pub ace_name: &'static str,
    pub ace_killed: bool,
    pub ace_loot_banner: Option<(String, f32)>,
    pub dark_side_points: u16,
    pub dark_side_banner: Option<(String, f32)>,
    pub loot_banner: Option<(String, f32)>,
    pub landing_approach: bool,
    /// Optional escape corridor toward Dxun moon on Onderon (`Some((world_pos, radius))`).
    pub dxun_escape_zone: Option<(Vec3, f32)>,
    pub dxun_escape_progress: f32,
    pub escaped_to_dxun: bool,

    // Telos Asteroid Belt TSF Exchange Ambush State (Supply Frigates, Escort, Contraband, Force-Sight Boarding!)
    pub ambush_phase: AmbushPhase,
    pub ambush_resolution: AmbushResolution,
    pub supply_frigates: Vec<SupplyFrigate>,
    pub contraband_pods: Vec<ContrabandPod>,
    pub contraband_collected: u8,
    pub fighters_fled: u32,
    pub telos_arrest_zone: Option<(Vec3, f32)>,
    pub escort_progress: f32,
    pub escort_wave_spawned: bool,
    pub boarding_lock_progress: f32,
    pub convoy_morale_broken: bool,

    // Multi-Wave Mission Pacing & Multi-Phase Boss Siege Director
    pub wave_index: u8,
    pub total_waves: u8,
    pub wave_spawn_delay: f32,
    pub boss_phase: u8,
    pub total_boss_phases: u8,

    // Per-Mission Unique Objective & Setpiece State (all 9 missions!)
    pub mission_obj: MissionObjectiveState,

    // Ebon Hawk Smuggler Sensor-Masking Stealth Baffles (High Risk / High Reward!)
    pub stealth_active: bool,
    pub player_detected: bool,
    pub detection_meter: f32,
    pub stealth_ambush_timer: f32,
    pub ambush_strike_ready: bool,
    pub stealth_toggle_cd: f32,

    // Entities & Environment
    pub enemies: Vec<EnemyCraft>,
    pub capital: CapitalWarship,
    pub wingmen: Vec<WingmanAgent>,
    pub wingman_order: WingmanOrder,
    pub bolts: Vec<SpaceBolt>,
    pub missiles: Vec<GuidedMissile>,
    pub flares: Vec<FlareParticle>,
    pub debris: Vec<DebrisChunk>,
    pub explosions: Vec<ExplosionFx>,
    pub shock_rings: Vec<ShockRingFx>,
    pub fire_puffs: Vec<FireSmokePuff>,
    pub clouds: Vec<SpaceCloud>,
    pub asteroids: Vec<(Vec3, f32, f32)>,
    pub wingtip_trails: [Vec<(Vec3, f32)>; 2],

    // Debrief Telemetry & Live Comlink Radio
    pub score: u32,
    pub kills_fighters: u32,
    pub kills_subsystems: u32,
    pub kills_debris: u32,
    pub shots_fired: u32,
    pub shots_hit: u32,
    pub bounty_awarded: u32,
    pub restock_banner: Option<(String, f32)>,
    radio: Option<RadioLine>,

    // Edge-trigger key state
    prev_keys: HashSet<KeyCode>,
    prev_rmb: bool,
    live_audio: bool,
    pub gauntlet_progress: Option<(usize, usize)>,
    playtest_log: Option<SpacePlaytestLog>,
}

impl Drop for StarfighterState {
    fn drop(&mut self) {
        if let Some(log) = &self.playtest_log
            && let Ok(mut g) = log.0.lock()
            && !g.summary_written
        {
            g.summary_written = true;
            let acc = if self.shots_fired > 0 {
                (self.shots_hit as f32 / self.shots_fired as f32) * 100.0
            } else {
                0.0
            };
            let _ = writeln!(
                g.writer,
                "[T+{:07.2}s] [EXIT] outcome={} phase={:?} ambush_phase={:?} ambush_resolution={:?} score={} loot_cr={} kills_fighters={} kills_subsystems={} kills_neutral={} accuracy={:.1}% ({}/{}) missiles_evaded={} dark_side={} hostiles_left={} frig_wep_left={} hull_left={:.0}",
                self.elapsed,
                if self.finished {
                    if self.won { "VICTORY" } else { "DEFEAT" }
                } else {
                    "EXITED_EARLY"
                },
                self.phase,
                self.ambush_phase,
                self.ambush_resolution,
                self.score,
                self.loot_credits,
                self.kills_fighters,
                self.kills_subsystems,
                self.kills_neutral,
                acc,
                self.shots_hit,
                self.shots_fired,
                self.missiles_evaded,
                self.dark_side_points,
                self.alive_hostile_fighters_count(),
                self.total_frigate_weapons_alive(),
                self.hull,
            );
            let _ = g.writer.flush();
            println!("space_log: flushed sortie telemetry -> {}", g.path.display());
        }
    }
}

impl StarfighterState {
    pub fn new(mission: StarfighterMission) -> Self {
        Self::new_with_loadout(mission, SpaceLoadout::default(), None, false)
    }

    pub fn new_live(
        mission: StarfighterMission,
        loadout: SpaceLoadout,
        campaign_segment: Option<SpaceTurretSegment>,
    ) -> Self {
        let sf = Self::new_with_loadout(mission, loadout, campaign_segment, true);
        if sf.loadout.hk47_assembled {
            crate::space_voice::play_hk47(crate::space_voice::Hk47Cue::TurretOnline);
        }
        sf
    }

    pub fn new_with_loadout(
        mission: StarfighterMission,
        mut loadout: SpaceLoadout,
        campaign_segment: Option<SpaceTurretSegment>,
        live_audio: bool,
    ) -> Self {
        // Munitions & countermeasures ALWAYS reset to 100% full for FREE at the start of every sortie!
        loadout.reset_magazines();
        let max_shield = loadout.max_shield();
        let max_quad_shield = (max_shield * 0.50).max(25.0);
        let max_hull = loadout.max_hull();
        let init_spd = loadout.cruise_speed_mps() * 0.88;
        let capital = Self::build_capital(mission);
        let supply_frigates = Self::spawn_supply_frigates(mission);
        let mut enemies = Self::spawn_enemies(mission);
        let mission_obj = Self::build_mission_objectives(mission, &capital, &mut enemies);
        // On Onderon & Telos TSF Ambush, the Ebon Hawk operates solo without extra Republic wingmen!
        let wingmen = if matches!(
            mission,
            StarfighterMission::OnderonBlockade | StarfighterMission::TelosExchangeAmbush
        ) {
            Vec::new()
        } else {
            vec![
                WingmanAgent {
                    callsign: "REPUBLIC-2",
                    pos: Vec3::new(-28.0, 4.0, 16.0),
                    vel: Vec3::new(0.0, 0.0, -95.0),
                    orient: Quat::IDENTITY,
                    fire_cd: 0.4,
                    missile_cd: 5.5,
                    formation_side: -1.0,
                },
                WingmanAgent {
                    callsign: "REPUBLIC-3",
                    pos: Vec3::new(28.0, -3.0, 18.0),
                    vel: Vec3::new(0.0, 0.0, -95.0),
                    orient: Quat::IDENTITY,
                    fire_cd: 0.7,
                    missile_cd: 7.0,
                    formation_side: 1.0,
                },
            ]
        };
        let clouds = Self::spawn_clouds(mission);
        let asteroids = Self::spawn_asteroids(mission, &capital);
        let initial_target = enemies
            .iter()
            .position(|e| e.alive && e.iff == ShipIff::Hostile)
            .map(TargetId::Fighter)
            .or_else(|| (!supply_frigates.is_empty()).then_some(TargetId::FrigateHardpoint(0, 0)))
            .or(Some(TargetId::Subsystem(0)));

        let mut st = Self {
            mission,
            campaign_segment,
            loadout,
            restock_spent: 0,
            phase: CombatPhase::Active,
            outro_timer: 0.0,
            debrief_timer: 0.0,
            fade_out_timer: 0.0,
            paused: false,
            finished: false,
            won: false,
            want_redeploy: false,
            elapsed: 0.0,
            player_pos: Vec3::ZERO,
            player_orient: Quat::IDENTITY,
            player_vel: Vec3::new(0.0, 0.0, -init_spd),
            ang_vel: Vec3::ZERO,
            throttle: 0.56,
            speed: init_spd,
            g_load: 1.0,
            aoa_rad: 0.0,
            high_g_active: false,
            psm_active: false,
            afterburner_active: false,
            flight_assist: true,
            fa_reengage_timer: 0.0,
            fa_slip_deg: 0.0,
            engine_burn: 0.56,
            rcs_pitch: 0.0,
            rcs_yaw: 0.0,
            rcs_roll: 0.0,
            rcs_brake: 0.0,
            rcs_puffs: Vec::with_capacity(64),
            control_mode: FlightControlMode::ExpertRoll,
            camera_mode: if std::env::var("REDEMPTION_START_COCKPIT").ok().as_deref() == Some("1") {
                SpaceCameraMode::Cockpit
            } else {
                SpaceCameraMode::Chase
            },
            track_cam_held: false,
            cam_pos: Vec3::new(0.0, 6.2, 21.5),
            cam_look: Vec3::new(0.0, 0.0, -60.0),
            cam_up: Vec3::Y,
            cam_fov_deg: 64.0,
            cockpit_head_off: Vec3::ZERO,
            cockpit_head_rot: Vec3::ZERO,
            cockpit_freelook: glam::Vec2::ZERO,
            cockpit_yoke_pitch: 0.0,
            cockpit_yoke_roll: 0.0,
            cockpit_throttle_reach: 0.0,
            cockpit_throttle_hold_s: 0.0,
            prev_throttle: 0.65,
            cockpit_cannon_flash: 0.0,
            shake_trauma: 0.0,
            shield_hit_flash: 0.0,
            gun_hit_marker: 0.0,
            kill_flash: 0.0,
            hull: max_hull,
            max_hull,
            shield: max_shield,
            max_shield,
            max_quad_shield,
            shield_quads: [max_quad_shield; 4],
            shield_quad_flash: [0.0; 4],
            shield_regen_delay: 0.0,
            hull_grace_timer: 0.0,
            enemy_missile_stagger_cd: 2.5,
            enemy_volley_cd: 0.0,
            incoming_lock_warning_s: 0.0,
            force: 100.0,
            reflex_timer: 0.0,
            shield_boost_timer: 0.0,
            shockwave_radius: 0.0,
            dorsal_turret: TurretUnit::new(Vec3::new(0.0, 1.44, -0.08), true),
            ventral_turret: TurretUnit::new(Vec3::new(0.0, -1.16, -0.08), false),
            turret_order: TurretOrder::PlayerAndFocus,
            turret_heat: 0.0,
            turret_overheated: false,
            cursor_ndc: (0.0, 0.0),
            cursor_idle_s: 10.0,
            turret_aim_world: Vec3::new(0.0, 0.0, -240.0),
            turret_lead_locked: false,
            turret_track_lock: 0.0,
            turret_gunner_slewing: false,
            forward_fire_cd: 0.0,
            active_ordnance: OrdnanceKind::Concussion,
            locked_target: initial_target,
            lock_progress: 0.0,
            shoot_cue: false,
            multi_targets: Vec::new(),
            multi_lock_progress: Vec::new(),
            concussion_tube_cd: [0.0, 0.0],
            spw_cd: 0.0,
            flare_cd: 0.0,
            incoming_missile_alert: false,
            missiles_evaded: 0,
            evade_banner_timer: 0.0,
            needle_threads: 0,
            needle_thread_cd: 0.0,
            needle_prev_inside: false,
            in_cloud_cover: false,
            cloud_lightning_flash: 0.0,
            pending_cluster: Vec::new(),
            target_cycle_snapshot: Vec::new(),
            target_cycle_age: 99.0,
            pad_input: FlightPadInput::default(),
            pending_rumble: None,
            viewport_aspect: 16.0 / 9.0,
            initial_loadout: loadout,
            radar_zoom: RadarZoom::Middle,
            onderon_chaos_triggered: false,
            onderon_chaos_banner_timer: 0.0,
            loot_credits: 0,
            fighter_loot_drops: 0,
            neutral_loot_drops: 0,
            kills_neutral: 0,
            studio_showcase: None,
            ace_name: match mission {
                StarfighterMission::OnderonBlockade => "CAPT. TARKAN VEX [ACE]",
                StarfighterMission::PeragusDebris => "CMDR. KESTREL [ACE]",
                StarfighterMission::NarShaddaaConvoy => "RED KRAYT [ACE]",
                StarfighterMission::UnknownRegionsVanguard => "LORD MALAKOR [ACE]",
                StarfighterMission::DxunMandalorianRaid => "MANDALORE'S VANGUARD [ACE]",
                StarfighterMission::NalHuttaYachtHeist => "VOGGA'S ENFORCER [ACE]",
                StarfighterMission::ExchangeShadowFleet => "TWIN SUNS PRIME [ACE]",
                StarfighterMission::RepublicConvoyEscort => "DARTH VEXIS [ACE]",
                StarfighterMission::TelosExchangeAmbush => "KRAAL VEX [EXCHANGE ACE]",
            },
            ace_killed: false,
            ace_loot_banner: None,
            dark_side_points: 0,
            dark_side_banner: None,
            loot_banner: None,
            landing_approach: false,
            // Dxun moon sits in the starboard-upper sky of Onderon orbit; flying into this corridor
            // lets Atton break orbit toward Dxun's atmosphere and flee cleanly!
            // Suppress during `505ond` (Iziz assault) so fleeing doesn't warp into Iziz with Dxun lines.
            dxun_escape_zone: (mission == StarfighterMission::OnderonBlockade
                && campaign_segment != Some(tsl_sim::phase_d::SpaceTurretSegment::OnderonSkies505))
                .then_some((Vec3::new(1180.0, 210.0, -1420.0), 165.0)),
            dxun_escape_progress: 0.0,
            escaped_to_dxun: false,
            ambush_phase: AmbushPhase::Engage,
            ambush_resolution: AmbushResolution::None,
            supply_frigates,
            contraband_pods: Vec::new(),
            contraband_collected: 0,
            fighters_fled: 0,
            telos_arrest_zone: (mission == StarfighterMission::TelosExchangeAmbush)
                .then_some((Vec3::new(-240.0, 145.0, -1920.0), 180.0)),
            escort_progress: 0.0,
            escort_wave_spawned: false,
            boarding_lock_progress: 0.0,
            convoy_morale_broken: false,
            wave_index: 1,
            total_waves: Self::mission_total_waves(mission),
            wave_spawn_delay: 0.0,
            boss_phase: 1,
            total_boss_phases: if mission == StarfighterMission::UnknownRegionsVanguard { 4 } else { 1 },
            mission_obj,
            stealth_active: false,
            player_detected: false,
            detection_meter: 0.0,
            stealth_ambush_timer: 0.0,
            ambush_strike_ready: false,
            stealth_toggle_cd: 0.0,
            enemies,
            capital,
            wingmen,
            wingman_order: WingmanOrder::AttackTarget,
            bolts: Vec::new(),
            missiles: Vec::new(),
            flares: Vec::new(),
            debris: Vec::new(),
            explosions: Vec::new(),
            shock_rings: Vec::new(),
            fire_puffs: Vec::new(),
            clouds,
            asteroids,
            wingtip_trails: [Vec::new(), Vec::new()],
            score: 0,
            kills_fighters: 0,
            kills_subsystems: 0,
            kills_debris: 0,
            shots_fired: 0,
            shots_hit: 0,
            bounty_awarded: 0,
            restock_banner: None,
            radio: None,
            prev_keys: HashSet::new(),
            prev_rmb: false,
            live_audio,
            gauntlet_progress: None,
            playtest_log: if live_audio || std::env::var("REDEMPTION_SPACE_LOG").is_ok_and(|v| v == "1") {
                SpacePlaytestLog::open(mission, &loadout, campaign_segment)
            } else {
                None
            },
        };
        match mission {
            StarfighterMission::OnderonBlockade => {
                let msg = if campaign_segment == Some(SpaceTurretSegment::OnderonSkies505) {
                    "ONDERON BLOCKADE AHEAD! SHATTER VAKLU'S SCREEN & CAPT. TARKAN VEX'S IFF JAMMER TO CLEAR IZIZ APPROACH!"
                } else {
                    "ONDERON BLOCKADE AHEAD! FIGHTERS SWEEPING IN -- BREAK BLOCKADE OR HIT THE DXUN ESCAPE CORRIDOR! [R] FOR STEALTH!"
                };
                st.say("ATTON", msg, [0.24, 1.0, 0.56], 6.0);
            }
            StarfighterMission::TelosExchangeAmbush => {
                st.say(
                    "ATTON",
                    "EXCHANGE FRIGATES AT 1.1KM! STRIP THEIR TURRETS & CLEAR ESCORTS TO EXTEND THE FLEXIBLE BOARDING UMBILICAL ONTO IRON LEDGER!",
                    [0.42, 0.92, 1.0],
                    6.4,
                );
            }
            StarfighterMission::PeragusDebris => {
                st.say(
                    "BAO-DUR",
                    "PERAGUS DEBRIS FIELD! SHOOT VOLATILE FUEL POCKETS TO CHAIN-BLAST SCAVENGERS -- KEEP BLASTS OFF THE 3 REPUBLIC FUEL BARGES AND TAG JUMP BEACONS!",
                    [1.0, 0.66, 0.24],
                    6.8,
                );
            }
            StarfighterMission::RepublicConvoyEscort => {
                st.say(
                    "RNS RESOLUTE",
                    "EBON HAWK, WE ARE PINNED BY 3 INTERDICTOR GRAVITY-WELL PYLONS! SMASH THOSE PYLONS SO OUR HYPERDRIVE CHARGES AND INTERCEPT HEAVY TORPEDOES!",
                    [0.28, 0.88, 1.0],
                    6.8,
                );
            }
            StarfighterMission::DxunMandalorianRaid => {
                st.say(
                    "MANDALORE",
                    "LIVE-FIRE WAR TRIAL OVER DXUN! INTERCEPT BASILISKS ABOVE THE -260M DROP FLOOR, THEN FLY THE KANDOSII VENTRAL TRENCH TO TAG ALL 3 HEAT VENTS!",
                    [1.0, 0.54, 0.20],
                    6.8,
                );
            }
            StarfighterMission::NarShaddaaConvoy => {
                st.say(
                    "ATTON",
                    "BUSY ORBITAL LANES! FLY WITHIN 155M OF YELLOW FREIGHTERS TO SCAN TRANSPONDERS -- EXPOSE THE 3 IGBC SHELL RUNNERS, SPARE REFUGEES, SEIZE THE LEDGER!",
                    [0.26, 0.96, 0.72],
                    6.8,
                );
            }
            StarfighterMission::NalHuttaYachtHeist => {
                st.say(
                    "ATTON",
                    "HUTT SENSOR BUOYS SWEEPING THE YACHT! SILENCE THE 4 BUOYS OR USE STEALTH [R], SNIPE THE 3 BELLY VAULT CLAMPS FOR BONDS, THEN HIT EXTRACTION!",
                    [1.0, 0.84, 0.26],
                    6.8,
                );
            }
            StarfighterMission::ExchangeShadowFleet => {
                st.say(
                    "G0-T0",
                    "MY HIJACKED VISION YACHT RUNS ACTIVE STYGIUM CLOAKING! SHATTER THE 3 EMP CLOAK RELAYS TO EXPOSE HER CORE AND AVOID STASIS WEB MINES!",
                    [0.34, 0.94, 0.82],
                    6.8,
                );
            }
            StarfighterMission::UnknownRegionsVanguard => {
                st.say(
                    "ATTON",
                    "TRUE SITH CENTURION DREADNOUGHT AT 2.5KM! SHATTER THE 3 RESONANCE OBELISKS TO BREAK PHASE-1 SHIELD LOCK -- ENGAGE STEALTH [R] FOR AMBUSH!",
                    [0.88, 0.48, 1.0],
                    6.8,
                );
            }
        }
        if live_audio {
            start_space_music(mission);
        }
        st
    }

    pub(crate) fn record_asset_load(&mut self, load_ms: u64, model_count: usize, tex_count: usize) {
        if let Some(log) = &self.playtest_log {
            log.event(
                self.elapsed,
                "ASSETS",
                format!("parallel_loaded models={model_count} textures={tex_count} elapsed_ms={load_ms}"),
            );
            log.flush();
        }
    }

    fn log_event(&self, tag: &str, msg: impl std::fmt::Display) {
        if let Some(log) = &self.playtest_log {
            log.event(self.elapsed, tag, msg);
        }
    }

    fn log_sortie_finish(&self) {
        let Some(log) = &self.playtest_log else { return };
        let Ok(mut g) = log.0.lock() else { return };
        if g.summary_written {
            return;
        }
        g.summary_written = true;
        let acc = if self.shots_fired > 0 {
            (self.shots_hit as f32 / self.shots_fired as f32) * 100.0
        } else {
            0.0
        };
        let _ = writeln!(
            g.writer,
            "[T+{:07.2}s] [FINISH] outcome={} ambush_resolution={:?} score={} bounty_cr={} loot_cr={} kills_fighters={} kills_subsystems={} kills_neutral={} accuracy={:.1}% ({}/{}) missiles_evaded={} dark_side={} hull_left={:.0}",
            self.elapsed,
            if self.won { "VICTORY" } else { "DEFEAT" },
            self.ambush_resolution,
            self.score,
            self.bounty_awarded,
            self.loot_credits,
            self.kills_fighters,
            self.kills_subsystems,
            self.kills_neutral,
            acc,
            self.shots_hit,
            self.shots_fired,
            self.missiles_evaded,
            self.dark_side_points,
            self.hull,
        );
        let _ = g.writer.flush();
        println!("space_log: flushed sortie summary -> {}", g.path.display());
    }

    /// Mission pacing wave tiers:
    /// - Required story sections (`OnderonBlockade`, `TelosExchangeAmbush`): <= 2 min (`1` main wave)
    /// - Optional sidequests (`Peragus`, `Nar Shaddaa`, `Nal Hutta`, `Dxun`): ~5 min (`3` waves + flagship)
    /// - Big fleet engagements (`RepublicConvoyEscort`, `ExchangeShadowFleet`): ~7-10 min (`5` waves + heavy flagship)
    /// - Big Boss (`UnknownRegionsVanguard`): ~15-20 min (`8` waves across `4` Centurion Dreadnought Boss Phases!)
    fn mission_total_waves(mission: StarfighterMission) -> u8 {
        match mission {
            StarfighterMission::OnderonBlockade | StarfighterMission::TelosExchangeAmbush => 1,
            StarfighterMission::PeragusDebris
            | StarfighterMission::NarShaddaaConvoy
            | StarfighterMission::NalHuttaYachtHeist
            | StarfighterMission::DxunMandalorianRaid => 3,
            StarfighterMission::RepublicConvoyEscort | StarfighterMission::ExchangeShadowFleet => 5,
            StarfighterMission::UnknownRegionsVanguard => 8,
        }
    }

    fn build_capital(mission: StarfighterMission) -> CapitalWarship {
        let (name, iff, pos, len, wid, hgt, shield, hull, subs) = match mission {
            StarfighterMission::PeragusDebris => (
                "EXCHANGE FUEL SALVAGE CRUISER",
                ShipIff::Hostile,
                Vec3::new(65.0, 32.0, -1880.0),
                132.0,
                36.0,
                22.0,
                560.0,
                1480.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 10.5, -10.0), 12.0, 340.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-16.0, 4.5, -24.0), 10.5, 290.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(16.0, 4.5, -24.0), 10.5, 290.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 46.0), 13.5, 330.0),
                ],
            ),
            StarfighterMission::NarShaddaaConvoy => (
                "EXCHANGE HEAVY CARRIER",
                ShipIff::Hostile,
                Vec3::new(-95.0, 44.0, -1980.0),
                168.0,
                52.0,
                28.0,
                680.0,
                1720.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 13.5, -14.0), 13.0, 380.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-23.0, 5.5, -30.0), 11.5, 320.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(23.0, 5.5, -30.0), 11.5, 320.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 19.0, 18.0), 13.0, 360.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 56.0), 15.0, 370.0),
                ],
            ),
            StarfighterMission::OnderonBlockade => (
                "TALIA HAMMERHEAD CRUISER",
                ShipIff::Friendly, // Republic/Royal Hammerhead holding Iziz blockade gate BLUE initially; turns YELLOW in chaos!
                Vec3::new(48.0, 42.0, -1580.0),
                210.0,
                64.0,
                34.0,
                720.0,
                1650.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 16.5, -16.0), 14.5, 340.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-28.0, 7.0, -40.0), 12.5, 280.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(28.0, 7.0, -40.0), 12.5, 280.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 23.0, 22.0), 14.5, 320.0),
                    (SubsystemKind::SensorArray, Vec3::new(0.0, 14.0, -76.0), 12.5, 270.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 68.0), 16.5, 320.0),
                ],
            ),
            StarfighterMission::UnknownRegionsVanguard => (
                "TRUE SITH CENTURION DREADNOUGHT",
                ShipIff::Hostile,
                Vec3::new(-45.0, 64.0, -2550.0),
                258.0,
                76.0,
                40.0,
                1650.0,
                4800.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 19.0, -28.0), 15.5, 820.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-33.0, 8.0, -48.0), 13.5, 680.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(33.0, 8.0, -48.0), 13.5, 680.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 27.5, 26.0), 16.0, 840.0),
                    (SubsystemKind::HangarDeck, Vec3::new(0.0, -10.0, -16.0), 15.0, 740.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 84.0), 18.0, 780.0),
                ],
            ),
            StarfighterMission::DxunMandalorianRaid => (
                "KANDOSII MANDALORIAN DREADNOUGHT",
                ShipIff::Hostile,
                Vec3::new(-68.0, 48.0, -2120.0),
                238.0,
                82.0,
                44.0,
                820.0,
                2050.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 20.0, -22.0), 15.0, 440.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-34.0, 10.0, -30.0), 13.5, 380.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(30.0, 10.0, -30.0), 13.5, 380.0),
                    (SubsystemKind::BridgeTower, Vec3::new(18.0, 44.0, 36.0), 16.0, 430.0),
                    (SubsystemKind::HangarDeck, Vec3::new(-10.0, -8.0, -8.0), 14.5, 380.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 96.0), 18.5, 420.0),
                ],
            ),
            StarfighterMission::NalHuttaYachtHeist => (
                "CHELANDION HUTT HEAVY CRUISER",
                ShipIff::Hostile,
                Vec3::new(82.0, 38.0, -2020.0),
                172.0,
                66.0,
                36.0,
                740.0,
                1820.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 18.0, -14.0), 14.0, 400.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-24.0, 12.0, -22.0), 12.5, 340.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(24.0, 12.0, -22.0), 12.5, 340.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 26.0, 18.0), 14.5, 390.0),
                    (SubsystemKind::SensorArray, Vec3::new(0.0, 14.0, -54.0), 12.5, 320.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 70.0), 16.0, 370.0),
                ],
            ),
            StarfighterMission::ExchangeShadowFleet => (
                "G0-T0'S VISION STEALTH YACHT",
                ShipIff::Hostile,
                Vec3::new(-88.0, 48.0, -2320.0),
                148.0,
                72.0,
                26.0,
                1120.0,
                2550.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 14.0, -10.0), 13.5, 520.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-22.0, 8.0, -22.0), 12.0, 440.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(22.0, 8.0, -22.0), 12.0, 440.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 16.0, 8.0), 13.5, 490.0),
                    (SubsystemKind::SensorArray, Vec3::new(0.0, 10.0, -44.0), 12.0, 430.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 56.0), 14.5, 480.0),
                ],
            ),
            StarfighterMission::RepublicConvoyEscort | StarfighterMission::TelosExchangeAmbush => (
                "REPUBLIC SWIFTSURE BATTLESHIP",
                ShipIff::Friendly,
                Vec3::new(96.0, 46.0, -2220.0),
                228.0,
                84.0,
                40.0,
                1250.0,
                2800.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 22.0, 6.0), 15.0, 520.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-26.0, 14.0, -52.0), 13.5, 440.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(26.0, 14.0, -52.0), 13.5, 440.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 36.0, 48.0), 16.0, 500.0),
                    (SubsystemKind::HangarDeck, Vec3::new(0.0, -10.0, -12.0), 15.0, 460.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 96.0), 18.0, 480.0),
                ],
            ),
        };
        let subsystems = subs
            .into_iter()
            .enumerate()
            .map(|(i, (kind, local_offset, radius, max_hp))| CapitalSubsystem {
                id: i,
                kind,
                local_offset,
                radius,
                hp: max_hp,
                max_hp,
                fire_cd: 1.5 + (i as f32) * 0.65,
                missile_cd: 6.5 + (i as f32) * 2.2,
                alive: true,
            })
            .collect();
        let hide_capital = mission == StarfighterMission::TelosExchangeAmbush;
        let hull_shape = match mission {
            StarfighterMission::NarShaddaaConvoy => CapitalHullShape::InexpugnableRing,
            StarfighterMission::RepublicConvoyEscort | StarfighterMission::TelosExchangeAmbush => {
                CapitalHullShape::TwinProngCanyon
            }
            _ => CapitalHullShape::Standard,
        };
        CapitalWarship {
            name,
            hull_shape,
            iff,
            attacked_by_player: false,
            pos,
            orient: Quat::from_rotation_y(0.28),
            length: len,
            width: wid,
            height: hgt,
            shield,
            max_shield: shield,
            hull: if hide_capital { 0.0 } else { hull },
            max_hull: hull,
            destroyed: hide_capital,
            dying: false,
            dying_timer: 0.0,
            dying_blast_cd: 0.0,
            dying_roll: 0.0,
            subsystems,
        }
    }

    fn spawn_supply_frigates(mission: StarfighterMission) -> Vec<SupplyFrigate> {
        if mission != StarfighterMission::TelosExchangeAmbush {
            return Vec::new();
        }
        let make_hardpoints = |scale: f32, base_hp: f32| -> Vec<FrigateHardpoint> {
            vec![
                FrigateHardpoint {
                    id: 0,
                    kind: HardpointKind::DefenseTurret,
                    label: "DORSAL DEFENSE TURRET",
                    local_offset: Vec3::new(0.0, 9.8 * scale, -9.2 * scale),
                    radius: 10.5,
                    hp: base_hp,
                    max_hp: base_hp,
                    fire_cd: 1.4,
                    missile_cd: 99.0,
                    alive: true,
                },
                FrigateHardpoint {
                    id: 1,
                    kind: HardpointKind::DefenseTurret,
                    label: "VENTRAL DEFENSE TURRET",
                    local_offset: Vec3::new(0.0, -8.8 * scale, 6.2 * scale),
                    radius: 10.5,
                    hp: base_hp,
                    max_hp: base_hp,
                    fire_cd: 2.1,
                    missile_cd: 99.0,
                    alive: true,
                },
                FrigateHardpoint {
                    id: 2,
                    kind: HardpointKind::MissileLauncher,
                    label: "PORT MISSILE LAUNCHER",
                    local_offset: Vec3::new(-16.0 * scale, 2.8 * scale, -3.5 * scale),
                    radius: 11.0,
                    hp: base_hp * 1.10,
                    max_hp: base_hp * 1.10,
                    fire_cd: 99.0,
                    missile_cd: 7.2,
                    alive: true,
                },
                FrigateHardpoint {
                    id: 3,
                    kind: HardpointKind::MissileLauncher,
                    label: "STBD MISSILE LAUNCHER",
                    local_offset: Vec3::new(16.0 * scale, 2.8 * scale, -3.5 * scale),
                    radius: 11.0,
                    hp: base_hp * 1.10,
                    max_hp: base_hp * 1.10,
                    fire_cd: 99.0,
                    missile_cd: 10.4,
                    alive: true,
                },
            ]
        };
        // Heavy armored Exchange Supply Frigates (inspired by Jedi Starfighter `CArmedSuperFreighter`):
        // Hull armor is massive (1,650 / 1,450 HP) while each turret/launcher pops cleanly in 1 missile
        // or a short laser burst (82-88 HP), so players NEVER accidentally destroy a frigate while
        // disarming it for the Undivided Force-Sight Tribunal or TSF Escort!
        vec![
            SupplyFrigate {
                id: 0,
                name: "IRON LEDGER [DS HULL - LOCK TO DESTROY]",
                model: SpaceModelId::Kt400Carrier,
                pos: Vec3::new(-115.0, 22.0, -1060.0),
                vel: Vec3::new(10.0, 0.0, -22.0),
                orient: Quat::from_rotation_y(-0.32),
                collision_radius: 26.0,
                hull: 1850.0,
                max_hull: 1850.0,
                shield: 460.0,
                max_shield: 460.0,
                hardpoints: make_hardpoints(1.38, 88.0),
                disarmed: false,
                destroyed: false,
                dying: false,
                dying_timer: 0.0,
                dying_blast_cd: 0.0,
                fleeing: false,
                escaped: false,
                escorted_safe: false,
            },
            SupplyFrigate {
                id: 1,
                name: "VELVET TARIFF [DS HULL - LOCK TO DESTROY]",
                model: SpaceModelId::LethiskFreighter,
                pos: Vec3::new(138.0, -16.0, -1190.0),
                vel: Vec3::new(-8.0, 2.0, -22.0),
                orient: Quat::from_rotation_y(0.28),
                collision_radius: 23.0,
                hull: 1650.0,
                max_hull: 1650.0,
                shield: 420.0,
                max_shield: 420.0,
                hardpoints: make_hardpoints(1.22, 82.0),
                disarmed: false,
                destroyed: false,
                dying: false,
                dying_timer: 0.0,
                dying_blast_cd: 0.0,
                fleeing: false,
                escaped: false,
                escorted_safe: false,
            },
        ]
    }

    fn spawn_enemies(mission: StarfighterMission) -> Vec<EnemyCraft> {
        // Wave 1 initial patrol sizes calibrated per mission tier:
        // - Required (Onderon/Telos): single crisp ~2 min battle (8-9 ships + Ace)
        // - Optional (3 waves ~5 min): 8 ships in Wave 1 outer patrol (Ace arrives in Wave 3!)
        // - Big Fleet (5 waves ~7-10 min): 9 ships in Wave 1 picket (Ace arrives in Wave 5!)
        // - Big Boss (8 waves / 4 phases ~15-20 min): 10 ships in Wave 1 outer picket (Lord Malakor in Phase 3!)
        let hostile_count = match mission {
            StarfighterMission::OnderonBlockade => 9,
            StarfighterMission::TelosExchangeAmbush => 8,
            StarfighterMission::PeragusDebris
            | StarfighterMission::NarShaddaaConvoy
            | StarfighterMission::NalHuttaYachtHeist
            | StarfighterMission::DxunMandalorianRaid => 8,
            StarfighterMission::RepublicConvoyEscort | StarfighterMission::ExchangeShadowFleet => 9,
            StarfighterMission::UnknownRegionsVanguard => 10,
        };
        let ace_in_wave1 = matches!(
            mission,
            StarfighterMission::OnderonBlockade | StarfighterMission::TelosExchangeAmbush
        );
        let base_z = match mission {
            StarfighterMission::OnderonBlockade => -980.0,
            StarfighterMission::TelosExchangeAmbush => -920.0,
            StarfighterMission::PeragusDebris
            | StarfighterMission::NarShaddaaConvoy
            | StarfighterMission::NalHuttaYachtHeist
            | StarfighterMission::DxunMandalorianRaid => -1420.0,
            StarfighterMission::RepublicConvoyEscort | StarfighterMission::ExchangeShadowFleet => -1580.0,
            StarfighterMission::UnknownRegionsVanguard => -1680.0,
        };
        let mut out = Vec::with_capacity(hostile_count + 14);
        for i in 0..hostile_count {
            let a = (i as f32 / hostile_count as f32) * TAU;
            let ring_r = 220.0 + (i % 4) as f32 * 92.0;
            let z = base_z - (i as f32) * 46.0;
            // Named Ace deploys in Wave 1 for single-wave story sorties, or in the dramatic climactic wave for multi-wave sorties!
            let is_named_ace = ace_in_wave1 && i == 0;
            let class = match mission {
                StarfighterMission::DxunMandalorianRaid => {
                    if is_named_ace {
                        EnemyClass::MandoBasilisk
                    } else if i % 4 == 2 {
                        EnemyClass::MandoBasilisk
                    } else {
                        EnemyClass::MandoDavaab
                    }
                }
                StarfighterMission::NalHuttaYachtHeist => {
                    if is_named_ace {
                        EnemyClass::HuttFighter
                    } else if i % 5 == 3 {
                        EnemyClass::HeavyGunship
                    } else {
                        EnemyClass::HuttFighter
                    }
                }
                StarfighterMission::ExchangeShadowFleet | StarfighterMission::TelosExchangeAmbush => {
                    if is_named_ace {
                        EnemyClass::ExchangeFighter
                    } else if i % 4 == 3 {
                        EnemyClass::HeavyGunship
                    } else {
                        EnemyClass::ExchangeFighter
                    }
                }
                StarfighterMission::NarShaddaaConvoy => {
                    if is_named_ace {
                        EnemyClass::ExchangeFighter
                    } else if i % 5 == 3 {
                        EnemyClass::HeavyGunship
                    } else if i % 3 == 1 {
                        EnemyClass::HuttFighter
                    } else {
                        EnemyClass::ExchangeFighter
                    }
                }
                _ => {
                    if is_named_ace {
                        EnemyClass::SithAce
                    } else if i % 5 == 3 {
                        EnemyClass::HeavyGunship
                    } else {
                        EnemyClass::SithInterceptor
                    }
                }
            };
            // Durability calibrated so standard fighters require TWO regular CM-3 missiles (2x 95 = 190 > 168-188 EHP)
            // instead of shredding instantly, heavy gunships/Basilisks require 3-4 missiles, and Named Aces are formidable bosses!
            let (callsign, max_hp, max_sh) = match (mission, class, is_named_ace) {
                (StarfighterMission::OnderonBlockade, EnemyClass::HeavyGunship, _) => ("ONDERON GUNSHIP", 215.0, 115.0),
                (StarfighterMission::OnderonBlockade, _, true) => ("CAPT. TARKAN VEX [ACE]", 295.0, 165.0),
                (StarfighterMission::OnderonBlockade, _, false) => ("ONDERON STINGER", 122.0, 48.0),
                (StarfighterMission::DxunMandalorianRaid, _, true) => ("MANDALORE'S VANGUARD [ACE]", 330.0, 190.0),
                (StarfighterMission::DxunMandalorianRaid, EnemyClass::MandoBasilisk, false) => ("BASILISK WAR DROID", 225.0, 120.0),
                (StarfighterMission::DxunMandalorianRaid, _, false) => ("MANDO DAVAAB FIGHTER", 130.0, 56.0),
                (StarfighterMission::NalHuttaYachtHeist, _, true) => ("VOGGA'S ENFORCER [ACE]", 310.0, 175.0),
                (StarfighterMission::NalHuttaYachtHeist, EnemyClass::HeavyGunship, false) => ("CARTEL ASSAULT GUNSHIP", 220.0, 118.0),
                (StarfighterMission::NalHuttaYachtHeist, _, false) => ("HUTT CARTEL FIGHTER", 124.0, 50.0),
                (StarfighterMission::ExchangeShadowFleet, _, true) => ("TWIN SUNS PRIME [ACE]", 325.0, 185.0),
                (StarfighterMission::ExchangeShadowFleet, EnemyClass::HeavyGunship, false) => ("EXCHANGE GUNBOAT", 230.0, 124.0),
                (StarfighterMission::ExchangeShadowFleet, _, false) => ("EXCHANGE ENFORCER", 128.0, 54.0),
                (StarfighterMission::TelosExchangeAmbush, _, true) => ("KRAAL VEX [EXCHANGE ACE]", 290.0, 165.0),
                (StarfighterMission::TelosExchangeAmbush, EnemyClass::HeavyGunship, false) => ("EXCHANGE ESCORT GUNBOAT", 215.0, 115.0),
                (StarfighterMission::TelosExchangeAmbush, _, false) => ("EXCHANGE ESCORT FIGHTER", 122.0, 50.0),
                (StarfighterMission::RepublicConvoyEscort, _, true) => ("DARTH VEXIS [ACE]", 335.0, 195.0),
                (StarfighterMission::PeragusDebris, _, true) => ("CMDR. KESTREL [ACE]", 295.0, 165.0),
                (StarfighterMission::NarShaddaaConvoy, _, true) => ("RED KRAYT [ACE]", 305.0, 172.0),
                (StarfighterMission::NarShaddaaConvoy, EnemyClass::HuttFighter, false) => ("HUTT CARTEL ESCORT", 124.0, 50.0),
                (StarfighterMission::NarShaddaaConvoy, EnemyClass::ExchangeFighter, false) => ("EXCHANGE ENFORCER", 126.0, 52.0),
                (StarfighterMission::UnknownRegionsVanguard, _, true) => ("LORD MALAKOR [ACE]", 360.0, 220.0),
                (_, EnemyClass::HeavyGunship, _) => ("SITH ASSAULT GUNSHIP", 235.0, 128.0),
                _ => ("SITH INTERCEPTOR", 124.0, 50.0),
            };
            let pos = if mission == StarfighterMission::OnderonBlockade {
                // Wide twin Onderonian attack wedges sweeping across orbital space at 1.0-1.3 km!
                let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                let row = (i / 2) as f32;
                Vec3::new(
                    side * (120.0 + row * 78.0),
                    28.0 + ((i % 3) as f32 - 1.0) * 56.0,
                    base_z - row * 95.0,
                )
            } else {
                Vec3::new(a.cos() * ring_r, a.sin() * 110.0 + 18.0, z)
            };
            let vel = if mission == StarfighterMission::OnderonBlockade {
                Vec3::new(-pos.x * 0.08, -pos.y * 0.05, 86.0)
            } else {
                Vec3::new(-a.sin() * 72.0, 0.0, 32.0)
            };
            let orient = orient_along_stable(Quat::IDENTITY, vel, 0.0);
            out.push(EnemyCraft {
                id: i,
                callsign,
                class,
                iff: ShipIff::Hostile,
                is_named_ace,
                fleeing: false,
                escaped: false,
                ace_flare_cd: 0.0,
                ace_taunt_done: false,
                attacked_by_player: false,
                crossfire_target: None,
                pos,
                vel,
                orient,
                hp: max_hp,
                max_hp,
                shield: max_sh,
                max_shield: max_sh,
                fire_cd: 1.0 + (i % 5) as f32 * 0.35,
                missile_cd: if is_named_ace { 5.2 } else { 9.5 + (i % 5) as f32 * 2.2 },
                phase: a,
                behavior: AiBehavior::Patrol,
                behavior_timer: 3.0 + (i % 4) as f32 * 1.4,
                flyby_cd: 0.0,
                smoke_timer: 0.0,
                alive: true,
                dying: false,
                dying_timer: 0.0,
                dying_spin: Vec3::ZERO,
                death_trail: Vec::new(),
                fire_emit_cd: 0.0,
            });
        }

        // Extra faction frigates, luxury yachts & escort convoys for our multi-faction Sidequest Contracts!
        let extra_fleet: Vec<(&'static str, EnemyClass, ShipIff, Vec3, Vec3, f32, f32)> = match mission {
            StarfighterMission::DxunMandalorianRaid => vec![
                ("JEHAVEY'IR ASSAULT-1", EnemyClass::MandoJehaveyir, ShipIff::Hostile, Vec3::new(-380.0, 48.0, -1820.0), Vec3::new(14.0, 0.0, 12.0), 620.0, 290.0),
                ("JEHAVEY'IR ASSAULT-2", EnemyClass::MandoJehaveyir, ShipIff::Hostile, Vec3::new(395.0, -34.0, -1910.0), Vec3::new(-14.0, 0.0, 12.0), 620.0, 290.0),
            ],
            StarfighterMission::NalHuttaYachtHeist => vec![
                ("MINSTREL GILDED YACHT", EnemyClass::HuttYacht, ShipIff::Hostile, Vec3::new(-260.0, 42.0, -1720.0), Vec3::new(18.0, 2.0, -18.0), 580.0, 310.0),
                ("NAL HUTTA BARGE-2", EnemyClass::HuttYacht, ShipIff::Neutral, Vec3::new(340.0, -28.0, -1840.0), Vec3::new(-16.0, 1.0, -18.0), 420.0, 220.0),
                ("SPICE LETHISK RUNNER", EnemyClass::LethiskFreighter, ShipIff::Neutral, Vec3::new(-340.0, -30.0, -1480.0), Vec3::new(16.0, 0.0, -22.0), 280.0, 130.0),
            ],
            StarfighterMission::ExchangeShadowFleet => vec![
                ("SHADOW YACHT ESCORT", EnemyClass::ExchangeYacht, ShipIff::Hostile, Vec3::new(360.0, 38.0, -1960.0), Vec3::new(-16.0, 0.0, 10.0), 680.0, 340.0),
                ("EXCHANGE LETHISK-1", EnemyClass::LethiskFreighter, ShipIff::Hostile, Vec3::new(-340.0, -26.0, -1720.0), Vec3::new(18.0, 0.0, 14.0), 380.0, 180.0),
                ("SMUGGLER DYNAMIC", EnemyClass::DynamicFreighter, ShipIff::Neutral, Vec3::new(280.0, -42.0, -1420.0), Vec3::new(-18.0, 1.0, -20.0), 220.0, 110.0),
            ],
            StarfighterMission::RepublicConvoyEscort => vec![
                ("REPUBLIC FORAY ESCORT", EnemyClass::ForayBlockadeRunner, ShipIff::Friendly, Vec3::new(-320.0, 44.0, -1920.0), Vec3::new(12.0, 0.0, -14.0), 580.0, 290.0),
                ("CZERKA CLASS-VI CONVOY", EnemyClass::BulkCargoHauler, ShipIff::Friendly, Vec3::new(-210.0, -24.0, -1680.0), Vec3::new(8.0, 0.0, -18.0), 420.0, 200.0),
                ("TIBANNA-IX TANKER", EnemyClass::TibannaTanker, ShipIff::Friendly, Vec3::new(220.0, -18.0, -1760.0), Vec3::new(-8.0, 0.0, -18.0), 400.0, 190.0),
                ("HOLONET COMMS RELAY", EnemyClass::HoloNetCommsShip, ShipIff::Friendly, Vec3::new(330.0, 36.0, -1880.0), Vec3::new(-10.0, 0.0, -16.0), 340.0, 170.0),
            ],
            _ => Vec::new(),
        };
        for (k, (callsign, class, iff, pos, vel, max_hp, max_sh)) in extra_fleet.into_iter().enumerate() {
            let id = out.len();
            let orient = orient_along_stable(Quat::IDENTITY, vel, 0.0);
            out.push(EnemyCraft {
                id,
                callsign,
                class,
                iff,
                is_named_ace: false,
                fleeing: false,
                escaped: false,
                ace_flare_cd: 0.0,
                ace_taunt_done: false,
                attacked_by_player: false,
                crossfire_target: None,
                pos,
                vel,
                orient,
                hp: max_hp,
                max_hp,
                shield: max_sh,
                max_shield: max_sh,
                fire_cd: 1.0 + (k as f32) * 0.4,
                missile_cd: 6.5 + (k as f32) * 1.6,
                phase: k as f32 * 0.9,
                behavior: AiBehavior::OrbitalCrossfire,
                behavior_timer: 4.0,
                flyby_cd: 0.0,
                smoke_timer: 0.0,
                alive: true,
                dying: false,
                dying_timer: 0.0,
                dying_spin: Vec3::ZERO,
                death_trail: Vec::new(),
                fire_emit_cd: 0.0,
            });
        }

        // Canonical Onderon Orbital Blockade Fleet & Customs Traffic Queue:
        // Republic *Inexpugnable*-class Command Carrier & *Foray*-class Blockade Runners (start BLUE)
        // guarding the orbital checkpoint gate, plus 10 DISTINCT 3951 BBY lore-accurate civilian freighters,
        // comms relay ships, orbital passenger shuttles, KT-400 droid carriers & Tibanna fuel tankers LINED UP
        // in a sweeping curved orbital customs queue waiting to enter Onderon!
        // When shooting starts, ALL of them flip YELLOW (Neutral) and erupt into chaotic crossfire!
        if mission == StarfighterMission::OnderonBlockade {
            let orbital_specs: [(&'static str, EnemyClass, ShipIff, Vec3, Vec3, f32, f32); 13] = [
                // Republic Orbital Blockade Capital Escorts flanking Queen Talia's Hammerhead Flagship (start BLUE!)
                ("REPUBLIC FORAY-1", EnemyClass::ForayBlockadeRunner, ShipIff::Friendly, Vec3::new(-320.0, 56.0, -1380.0), Vec3::new(14.0, 0.0, -10.0), 360.0, 180.0),
                ("TALIA FORAY-2", EnemyClass::ForayBlockadeRunner, ShipIff::Friendly, Vec3::new(340.0, -26.0, -1430.0), Vec3::new(-14.0, 0.0, -10.0), 360.0, 180.0),
                ("TALIA INEXPUGNABLE", EnemyClass::InexpugnableCarrier, ShipIff::Friendly, Vec3::new(-480.0, 118.0, -1720.0), Vec3::new(10.0, 0.0, -6.0), 680.0, 320.0),
                // Sweeping curved Iziz Orbital Customs Approach Queue (10 distinct 3951 BBY traffic vessels!)
                ("CZERKA CLASS-VI HAULER", EnemyClass::BulkCargoHauler, ShipIff::Neutral, Vec3::new(-360.0, 26.0, -980.0), Vec3::new(18.0, 1.5, -24.0), 260.0, 115.0),
                ("HOLONET RELAY-04", EnemyClass::HoloNetCommsShip, ShipIff::Friendly, Vec3::new(-285.0, 42.0, -1095.0), Vec3::new(19.0, 1.2, -25.0), 210.0, 105.0),
                ("CORELLIAN DYNAMIC TRADER", EnemyClass::DynamicFreighter, ShipIff::Neutral, Vec3::new(-205.0, 30.0, -1205.0), Vec3::new(20.0, 1.5, -26.0), 190.0, 90.0),
                ("LETHISK ARMED FREIGHTER", EnemyClass::LethiskFreighter, ShipIff::Neutral, Vec3::new(-130.0, 38.0, -1315.0), Vec3::new(19.0, 1.4, -26.0), 220.0, 100.0),
                ("IZIZ MINISTRY SHUTTLE", EnemyClass::MinisterLiner, ShipIff::Friendly, Vec3::new(-58.0, 44.0, -1425.0), Vec3::new(16.0, 1.0, -25.0), 195.0, 100.0),
                ("KT-400 DROID CARRIER", EnemyClass::Kt400Carrier, ShipIff::Neutral, Vec3::new(360.0, -24.0, -1010.0), Vec3::new(-18.0, 2.0, -24.0), 270.0, 125.0),
                ("TIBANNA-IX FUEL TANKER", EnemyClass::TibannaTanker, ShipIff::Neutral, Vec3::new(288.0, -10.0, -1125.0), Vec3::new(-19.0, 1.8, -25.0), 250.0, 105.0),
                ("HOLONET TELEMETRY-09", EnemyClass::HoloNetCommsShip, ShipIff::Neutral, Vec3::new(212.0, 10.0, -1235.0), Vec3::new(-18.0, 1.6, -26.0), 210.0, 105.0),
                ("DUROS SPICE LETHISK", EnemyClass::LethiskFreighter, ShipIff::Neutral, Vec3::new(136.0, 22.0, -1350.0), Vec3::new(-16.0, 1.5, -25.0), 220.0, 100.0),
                ("RIM MINISTRY SHUTTLE", EnemyClass::MinisterLiner, ShipIff::Neutral, Vec3::new(66.0, 32.0, -1460.0), Vec3::new(-12.0, 1.2, -24.0), 195.0, 95.0),
            ];
            let orbital_n = orbital_specs.len();
            for (k, (callsign, class, iff, pos, vel, max_hp, max_sh)) in orbital_specs.into_iter().enumerate() {
                let id = out.len();
                let orient = orient_along_stable(Quat::IDENTITY, vel, 0.0);
                out.push(EnemyCraft {
                    id,
                    callsign,
                    class,
                    iff,
                    is_named_ace: false,
                    fleeing: false,
                    escaped: false,
                    ace_flare_cd: 0.0,
                    ace_taunt_done: false,
                    attacked_by_player: false,
                    crossfire_target: Some(hostile_count + ((k + 5) % orbital_n)),
                    pos,
                    vel,
                    orient,
                    hp: max_hp,
                    max_hp,
                    shield: max_sh,
                    max_shield: max_sh,
                    fire_cd: 0.65 + (k as f32) * 0.22,
                    missile_cd: 5.5 + (k as f32) * 1.1,
                    phase: k as f32 * 0.78,
                    behavior: AiBehavior::OrbitalCrossfire,
                    behavior_timer: 4.0,
                    flyby_cd: 0.0,
                    smoke_timer: 0.0,
                    alive: true,
                    dying: false,
                    dying_timer: 0.0,
                    dying_spin: Vec3::ZERO,
                    death_trail: Vec::new(),
                    fire_emit_cd: 0.0,
                });
            }
        }
        out
    }

    fn spawn_clouds(mission: StarfighterMission) -> Vec<SpaceCloud> {
        let (col, lightning) = match mission {
            StarfighterMission::PeragusDebris => ([0.95, 0.46, 0.14], false),
            StarfighterMission::NarShaddaaConvoy | StarfighterMission::ExchangeShadowFleet => ([0.24, 0.78, 0.62], false),
            StarfighterMission::OnderonBlockade
            | StarfighterMission::RepublicConvoyEscort
            | StarfighterMission::TelosExchangeAmbush => ([0.36, 0.64, 0.98], true),
            StarfighterMission::DxunMandalorianRaid => ([0.32, 0.76, 0.42], true),
            StarfighterMission::NalHuttaYachtHeist => ([0.78, 0.68, 0.24], false),
            StarfighterMission::UnknownRegionsVanguard => ([0.72, 0.24, 0.96], true),
        };
        // Wide tactical Ion-Cloud stealth corridors stretching across the long-range approach lanes!
        vec![
            SpaceCloud { pos: Vec3::new(-240.0, 55.0, -580.0), radius: 118.0, color: col, has_lightning: lightning, seed: 1.1 },
            SpaceCloud { pos: Vec3::new(295.0, -45.0, -960.0), radius: 132.0, color: col, has_lightning: lightning, seed: 2.7 },
            SpaceCloud { pos: Vec3::new(-310.0, -68.0, -1420.0), radius: 128.0, color: col, has_lightning: lightning, seed: 4.3 },
            SpaceCloud { pos: Vec3::new(260.0, 95.0, -1820.0), radius: 120.0, color: col, has_lightning: lightning, seed: 6.1 },
            SpaceCloud { pos: Vec3::new(-180.0, 84.0, -2180.0), radius: 112.0, color: col, has_lightning: lightning, seed: 8.4 },
        ]
    }

    fn spawn_asteroids(mission: StarfighterMission, capital: &CapitalWarship) -> Vec<(Vec3, f32, f32)> {
        let count = match mission {
            StarfighterMission::TelosExchangeAmbush => 62,
            StarfighterMission::PeragusDebris => 56,
            StarfighterMission::UnknownRegionsVanguard => 48,
            _ => 38,
        };
        let mut out: Vec<(Vec3, f32, f32)> = Vec::with_capacity(count);
        for i in 0..count {
            let fi = i as f32;
            let ax = (fi * 73.1).sin() * 780.0;
            let ay = (fi * 41.7).cos() * 290.0;
            let az = -190.0 - fi * 38.0;
            let rad = 7.0 + (i % 5) as f32 * 4.4;
            let pos = Vec3::new(ax, ay, az);
            // Keep initial launch lane clear
            if ax.abs() < 68.0 && ay.abs() < 48.0 && az > -340.0 {
                continue;
            }
            // Never spawn an asteroid intersecting or grazing the Capital Warship hull!
            if capital.closest_hull_collision(pos, rad + 48.0).is_some() {
                continue;
            }
            // Never spawn overlapping asteroids!
            if out.iter().any(|&(op, orad, _)| op.distance(pos) < rad + orad + 18.0) {
                continue;
            }
            out.push((pos, rad, fi * 0.63));
        }
        out
    }

    fn build_mission_objectives(
        mission: StarfighterMission,
        capital: &CapitalWarship,
        enemies: &mut Vec<EnemyCraft>,
    ) -> MissionObjectiveState {
        let mut obj = MissionObjectiveState {
            // Standalone CLI / arcade defaults Flexible Boarding Umbilical armed (`true`);
            // campaign launches override via `set_umbilical_installed(...)`!
            umbilical_installed: true,
            drop_floor_y: -260.0,
            torpedo_spawn_cd: 9.0,
            stasis_mine_spawn_cd: 10.0,
            beam_dir: Vec3::Z,
            ..Default::default()
        };

        match mission {
            StarfighterMission::TelosExchangeAmbush | StarfighterMission::OnderonBlockade => {}
            StarfighterMission::PeragusDebris => {
                // 3 Drifting Republic Fuel Barges awaiting close-range Telos Jump Beacon locks!
                let barge_specs = [
                    ("BARGE AUREK-1", SpaceModelId::TibannaTanker, Vec3::new(-285.0, 26.0, -1180.0)),
                    ("BARGE BESH-2", SpaceModelId::ClassViHauler, Vec3::new(295.0, -34.0, -1340.0)),
                    ("BARGE CRESH-3", SpaceModelId::TibannaTanker, Vec3::new(-180.0, 62.0, -1520.0)),
                ];
                for (id, (name, model, pos)) in barge_specs.into_iter().enumerate() {
                    obj.salvage_barges.push(SalvageBarge {
                        id,
                        name,
                        model,
                        pos,
                        vel: Vec3::new(0.0, 0.0, 4.5),
                        orient: Quat::from_rotation_y((id as f32) * 0.7 - 0.5),
                        hull: 320.0,
                        max_hull: 320.0,
                        tag_progress: 0.0,
                        tagged: false,
                        jumped_safe: false,
                        destroyed: false,
                    });
                }
                // 6 Volatile Peragian Fuel Pockets (>170m clear of barges so smart pilots lure raiders into them!)
                let pocket_positions = [
                    Vec3::new(-95.0, 18.0, -1240.0),
                    Vec3::new(115.0, 48.0, -1290.0),
                    Vec3::new(-220.0, -58.0, -1410.0),
                    Vec3::new(165.0, -18.0, -1560.0),
                    Vec3::new(18.0, 36.0, -1720.0),
                    Vec3::new(148.0, 56.0, -1840.0),
                ];
                for (i, pos) in pocket_positions.into_iter().enumerate() {
                    let id = obj.nodes.len();
                    obj.nodes.push(MissionNode {
                        id,
                        kind: MissionNodeKind::FuelPocket,
                        label: "VOLATILE FUEL POCKET",
                        pos,
                        vel: Vec3::ZERO,
                        anchor_enemy: None,
                        anchor_capital: false,
                        local_offset: Vec3::ZERO,
                        orbit_angle: i as f32 * 1.05,
                        orbit_radius: 0.0,
                        orbit_speed: 0.0,
                        radius: 17.0,
                        hp: 35.0,
                        max_hp: 35.0,
                        shield: 0.0,
                        max_shield: 0.0,
                        alive: true,
                        target_ship: None,
                        sweep_progress: 0.0,
                    });
                }
            }
            StarfighterMission::RepublicConvoyEscort => {
                // Count initial friendly relief transports (`BulkCargoHauler`, `TibannaTanker`, `HoloNetCommsShip`)
                let trans_n = enemies
                    .iter()
                    .filter(|e| {
                        e.alive
                            && e.iff == ShipIff::Friendly
                            && matches!(
                                e.class,
                                EnemyClass::BulkCargoHauler
                                    | EnemyClass::TibannaTanker
                                    | EnemyClass::HoloNetCommsShip
                            )
                    })
                    .count() as u32;
                obj.transports_initial = trans_n.max(3);
                // 3 Armored Interdictor Gravity-Well Pylons suppressing RNS Resolute's hyperdrive!
                let pylon_specs = [
                    ("GRAVITY-WELL PYLON ALPHA", 0.0f32, 740.0f32, 55.0f32),
                    ("GRAVITY-WELL PYLON BETA", 2.094, 860.0, -45.0),
                    ("GRAVITY-WELL PYLON GAMMA", 4.188, 920.0, 70.0),
                ];
                for (label, ang, rad, dy) in pylon_specs {
                    let id = obj.nodes.len();
                    let pos = capital.pos + Vec3::new(ang.cos() * rad, dy, ang.sin() * rad);
                    obj.nodes.push(MissionNode {
                        id,
                        kind: MissionNodeKind::GravityWellPylon,
                        label,
                        pos,
                        vel: Vec3::ZERO,
                        anchor_enemy: None,
                        anchor_capital: true,
                        local_offset: Vec3::new(0.0, dy, 0.0),
                        orbit_angle: ang,
                        orbit_radius: rad,
                        orbit_speed: 0.055,
                        radius: 19.0,
                        hp: 260.0,
                        max_hp: 260.0,
                        shield: 140.0,
                        max_shield: 140.0,
                        alive: true,
                        target_ship: None,
                        sweep_progress: 0.0,
                    });
                }
            }
            StarfighterMission::DxunMandalorianRaid => {
                obj.kandosii_dorsal_armored = true;
                // 3 Ventral Reactor Heat Vent Capacitors recessed along Kandosii's armored belly trench!
                let vent_specs = [
                    ("VENTRAL HEAT VENT FORE", Vec3::new(0.0, -24.0, -48.0)),
                    ("VENTRAL HEAT VENT MID", Vec3::new(0.0, -25.0, 0.0)),
                    ("VENTRAL HEAT VENT AFT", Vec3::new(0.0, -24.0, 48.0)),
                ];
                for (label, local_offset) in vent_specs {
                    let id = obj.nodes.len();
                    let wp = capital.pos + capital.orient * local_offset;
                    obj.nodes.push(MissionNode {
                        id,
                        kind: MissionNodeKind::KandosiiHeatVent,
                        label,
                        pos: wp,
                        vel: Vec3::ZERO,
                        anchor_enemy: None,
                        anchor_capital: true,
                        local_offset,
                        orbit_angle: 0.0,
                        orbit_radius: 0.0,
                        orbit_speed: 0.0,
                        radius: 16.0,
                        hp: 120.0,
                        max_hp: 120.0,
                        shield: 0.0,
                        max_shield: 0.0,
                        alive: true,
                        target_ship: None,
                        sweep_progress: 0.0,
                    });
                }
            }
            StarfighterMission::NarShaddaaConvoy => {
                // 5 Disguised Orbital Freighters: 3 IGBC/Exchange Shell Runners + 2 Innocent Refugee Transports!
                let traffic_specs: [(&'static str, EnemyClass, bool, Vec3, Vec3, f32, f32); 5] = [
                    ("LEDGER-1 [SHELL RUNNER]", EnemyClass::LethiskFreighter, true, Vec3::new(-280.0, 32.0, -1180.0), Vec3::new(14.0, 0.0, -16.0), 340.0, 140.0),
                    ("REFUGEE HAULER-A", EnemyClass::DynamicFreighter, false, Vec3::new(260.0, 46.0, -1260.0), Vec3::new(-12.0, 0.0, -18.0), 220.0, 95.0),
                    ("LEDGER-2 [SHELL RUNNER]", EnemyClass::BulkCargoHauler, true, Vec3::new(-120.0, -34.0, -1420.0), Vec3::new(10.0, 1.0, -16.0), 360.0, 150.0),
                    ("REFUGEE HAULER-B", EnemyClass::MinisterLiner, false, Vec3::new(295.0, -22.0, -1520.0), Vec3::new(-14.0, 1.0, -16.0), 210.0, 95.0),
                    ("LEDGER-3 [SHELL RUNNER]", EnemyClass::LethiskFreighter, true, Vec3::new(85.0, 52.0, -1640.0), Vec3::new(-10.0, 0.0, -15.0), 340.0, 140.0),
                ];
                for (k, (callsign, class, is_shell_runner, pos, vel, max_hp, max_sh)) in traffic_specs.into_iter().enumerate() {
                    let enemy_idx = enemies.len();
                    let orient = orient_along_stable(Quat::IDENTITY, vel, 0.0);
                    enemies.push(EnemyCraft {
                        id: enemy_idx,
                        callsign,
                        class,
                        iff: ShipIff::Neutral, // Disguised YELLOW until close-range Transponder Scan completes!
                        is_named_ace: false,
                        fleeing: false,
                        escaped: false,
                        ace_flare_cd: 0.0,
                        ace_taunt_done: false,
                        attacked_by_player: false,
                        crossfire_target: None,
                        pos,
                        vel,
                        orient,
                        hp: max_hp,
                        max_hp,
                        shield: max_sh,
                        max_shield: max_sh,
                        fire_cd: 1.6 + k as f32 * 0.3,
                        missile_cd: 9.0,
                        phase: k as f32 * 1.1,
                        behavior: AiBehavior::OrbitalCrossfire,
                        behavior_timer: 4.0,
                        flyby_cd: 0.0,
                        smoke_timer: 0.0,
                        alive: true,
                        dying: false,
                        dying_timer: 0.0,
                        dying_spin: Vec3::ZERO,
                        death_trail: Vec::new(),
                        fire_emit_cd: 0.0,
                    });
                    if k == 0 {
                        obj.optional_board_target_enemy = Some(enemy_idx);
                        obj.optional_board_frigate_name = Some("LEDGER-1");
                    }
                    obj.scan_targets.push(TransponderScanEntry {
                        enemy_idx,
                        is_shell_runner,
                        scan_progress: 0.0,
                        scanned: false,
                        disabled_for_boarding: false,
                    });
                }
            }
            StarfighterMission::NalHuttaYachtHeist => {
                // 4 Sweeping Hutt Customs Sensor Buoys guarding the approach!
                let buoy_positions = [
                    Vec3::new(-240.0, 35.0, -1060.0),
                    Vec3::new(240.0, -25.0, -1120.0),
                    Vec3::new(-310.0, -42.0, -1380.0),
                    Vec3::new(295.0, 52.0, -1440.0),
                ];
                for (i, pos) in buoy_positions.into_iter().enumerate() {
                    let id = obj.nodes.len();
                    obj.nodes.push(MissionNode {
                        id,
                        kind: MissionNodeKind::HuttSensorBuoy,
                        label: "HUTT SENSOR BUOY",
                        pos,
                        vel: Vec3::ZERO,
                        anchor_enemy: None,
                        anchor_capital: false,
                        local_offset: Vec3::ZERO,
                        orbit_angle: i as f32 * 1.57,
                        orbit_radius: 0.0,
                        orbit_speed: 0.0,
                        radius: 13.0,
                        hp: 65.0,
                        max_hp: 65.0,
                        shield: 25.0,
                        max_shield: 25.0,
                        alive: true,
                        target_ship: None,
                        sweep_progress: 0.0,
                    });
                }
                // 3 Glowing Gold Belly Vault Clamps bolted onto the gilded Hutt Minstrel Yacht!
                let yacht_idx = enemies
                    .iter()
                    .position(|e| e.class == EnemyClass::HuttYacht && e.iff == ShipIff::Hostile);
                let tender_idx = enemies
                    .iter()
                    .position(|e| e.class == EnemyClass::HuttYacht && e.iff == ShipIff::Neutral);
                obj.optional_board_target_enemy = tender_idx;
                obj.optional_board_frigate_name = Some("GILDED TITHE");
                if let Some(yi) = yacht_idx {
                    let ypos = enemies[yi].pos;
                    let yq = enemies[yi].orient;
                    let clamp_specs = [
                        ("VAULT CLAMP PORT", Vec3::new(-11.0, -8.5, -5.0)),
                        ("VAULT CLAMP CENTER", Vec3::new(0.0, -9.5, 5.0)),
                        ("VAULT CLAMP STBD", Vec3::new(11.0, -8.5, -5.0)),
                    ];
                    for (label, off) in clamp_specs {
                        let id = obj.nodes.len();
                        obj.nodes.push(MissionNode {
                            id,
                            kind: MissionNodeKind::YachtVaultClamp,
                            label,
                            pos: ypos + yq * off,
                            vel: enemies[yi].vel,
                            anchor_enemy: Some(yi),
                            anchor_capital: false,
                            local_offset: off,
                            orbit_angle: 0.0,
                            orbit_radius: 0.0,
                            orbit_speed: 0.0,
                            radius: 11.5,
                            hp: 115.0,
                            max_hp: 115.0,
                            shield: 0.0,
                            max_shield: 0.0,
                            alive: true,
                            target_ship: None,
                            sweep_progress: 0.0,
                        });
                    }
                }
            }
            StarfighterMission::ExchangeShadowFleet => {
                // 3 Orbiting Exchange Stygium Cloak Relay Satellites (shattering triggers 450m EMP De-Cloak + 1.5x dmg!)
                let relay_specs = [
                    ("CLOAK RELAY ALPHA", 0.4f32, 290.0f32, 48.0f32),
                    ("CLOAK RELAY BETA", 2.5, 320.0, -36.0),
                    ("CLOAK RELAY GAMMA", 4.6, 305.0, 56.0),
                ];
                for (label, ang, rad, dy) in relay_specs {
                    let id = obj.nodes.len();
                    let pos = capital.pos + Vec3::new(ang.cos() * rad, dy, ang.sin() * rad);
                    obj.nodes.push(MissionNode {
                        id,
                        kind: MissionNodeKind::CloakRelay,
                        label,
                        pos,
                        vel: Vec3::ZERO,
                        anchor_enemy: None,
                        anchor_capital: true,
                        local_offset: Vec3::new(0.0, dy, 0.0),
                        orbit_angle: ang,
                        orbit_radius: rad,
                        orbit_speed: 0.22,
                        radius: 16.0,
                        hp: 190.0,
                        max_hp: 190.0,
                        shield: 90.0,
                        max_shield: 90.0,
                        alive: true,
                        target_ship: None,
                        sweep_progress: 0.0,
                    });
                }
                // 4 Initial Emerald Stasis Web Mines scattered along the approach lanes!
                let mine_positions = [
                    Vec3::new(-185.0, 22.0, -1380.0),
                    Vec3::new(195.0, -18.0, -1480.0),
                    Vec3::new(-90.0, -45.0, -1720.0),
                    Vec3::new(145.0, 42.0, -1890.0),
                ];
                for pos in mine_positions {
                    let id = obj.nodes.len();
                    obj.nodes.push(MissionNode {
                        id,
                        kind: MissionNodeKind::StasisMine,
                        label: "STASIS WEB MINE",
                        pos,
                        vel: Vec3::ZERO,
                        anchor_enemy: None,
                        anchor_capital: false,
                        local_offset: Vec3::ZERO,
                        orbit_angle: 0.0,
                        orbit_radius: 0.0,
                        orbit_speed: 0.0,
                        radius: 11.5,
                        hp: 30.0,
                        max_hp: 30.0,
                        shield: 0.0,
                        max_shield: 0.0,
                        alive: true,
                        target_ship: None,
                        sweep_progress: 0.0,
                    });
                }
            }
            StarfighterMission::UnknownRegionsVanguard => {
                // Phase 1: 3 Orbiting Dark-Side Resonance Obelisks projecting the Battle-Meditation Phase Lock!
                let obelisk_specs = [
                    ("RESONANCE OBELISK I", 0.0f32, 310.0f32, 62.0f32),
                    ("RESONANCE OBELISK II", 2.094, 310.0, -44.0),
                    ("RESONANCE OBELISK III", 4.188, 310.0, 52.0),
                ];
                for (label, ang, rad, dy) in obelisk_specs {
                    let id = obj.nodes.len();
                    let pos = capital.pos + Vec3::new(ang.cos() * rad, dy, ang.sin() * rad);
                    obj.nodes.push(MissionNode {
                        id,
                        kind: MissionNodeKind::ResonanceObelisk,
                        label,
                        pos,
                        vel: Vec3::ZERO,
                        anchor_enemy: None,
                        anchor_capital: true,
                        local_offset: Vec3::new(0.0, dy, 0.0),
                        orbit_angle: ang,
                        orbit_radius: rad,
                        orbit_speed: 0.16,
                        radius: 17.5,
                        hp: 240.0,
                        max_hp: 240.0,
                        shield: 120.0,
                        max_shield: 120.0,
                        alive: true,
                        target_ship: None,
                        sweep_progress: 0.0,
                    });
                }
            }
        }
        obj
    }

    pub fn objective_kind(&self) -> MissionObjectiveKind {
        MissionObjectiveKind::for_mission(self.mission)
    }

    pub fn set_umbilical_installed(&mut self, installed: bool) {
        self.mission_obj.umbilical_installed = installed;
    }

    pub fn umbilical_installed(&self) -> bool {
        self.mission_obj.umbilical_installed
    }

    /// World position of the pulsing Amethyst-Cyan Flexible Boarding Umbilical docking cone right ahead
    /// of *Iron Ledger*'s reinforced cockpit airlock!
    pub fn telos_cockpit_dock_pos(&self) -> Option<Vec3> {
        self.supply_frigates
            .iter()
            .find(|f| !f.destroyed && !f.escaped && f.disarmed)
            .map(|lead| lead.pos + lead.orient * Vec3::new(0.0, 4.0, -34.0))
    }

    /// True when an optional secondary boarding vessel (`LEDGER-1` on Nar Shaddaa or `GILDED TITHE`
    /// on Nal Hutta) is ready for a Flexible Boarding Umbilical cockpit clamp!
    pub fn can_trigger_optional_board(&self) -> bool {
        if self.phase != CombatPhase::Active || !self.mission_obj.umbilical_installed {
            return false;
        }
        let Some(ei) = self.mission_obj.optional_board_target_enemy else {
            return false;
        };
        let Some(e) = self.enemies.get(ei) else {
            return false;
        };
        if !e.alive || e.escaped {
            return false;
        }
        match self.mission {
            StarfighterMission::NarShaddaaConvoy => self
                .mission_obj
                .scan_targets
                .iter()
                .find(|s| s.enemy_idx == ei)
                .is_some_and(|s| s.scanned && (s.disabled_for_boarding || e.hp <= e.max_hp * 0.50)),
            StarfighterMission::NalHuttaYachtHeist => {
                self.mission_obj.clamps_popped >= 3 && self.alive_hostile_fighters_count() == 0
            }
            _ => false,
        }
    }

    pub fn optional_board_dock_pos(&self) -> Option<Vec3> {
        let ei = self.mission_obj.optional_board_target_enemy?;
        let e = self.enemies.get(ei)?;
        if !e.alive || e.escaped {
            return None;
        }
        Some(e.pos + e.orient * Vec3::new(0.0, 3.0, -28.0))
    }

    /// Clamps the Flexible Boarding Umbilical onto an optional boarding vessel (`LEDGER-1` / `GILDED TITHE`)!
    pub fn trigger_optional_board(&mut self) -> bool {
        if !self.can_trigger_optional_board() {
            return false;
        }
        let fname = self.mission_obj.optional_board_frigate_name.unwrap_or("PIRATE FREIGHTER");
        self.mission_obj.umbilical_docked = true;
        self.mission_obj.boarded_frigate_name = Some(fname);
        self.won = true;
        self.finished = true;
        self.phase = CombatPhase::Outro;
        self.outro_timer = 0.0;
        self.debrief_timer = 0.0;
        self.fade_out_timer = 0.0;
        self.score += 1800;
        self.bounty_awarded = self.mission.reward_credits();
        self.loadout.credits = self.loadout.credits.saturating_add(self.bounty_awarded);
        self.say(
            "ATTON",
            format!("COCKPIT HATCH LOCKED! FLEXIBLE UMBILICAL PRESSURIZED -- PICK YOUR TEAM AND BREACH {fname}!"),
            [0.74, 0.44, 1.0],
            8.0,
        );
        self.trigger_rumble(0.32, 0.56, 280);
        if self.live_audio {
            play_space_sfx("mgs_winmatch", 118);
        }
        true
    }

    pub fn sortie_outcome_summary(&self) -> SortieOutcomeSummary {
        let (metric, metric_max, note) = match self.mission {
            StarfighterMission::TelosExchangeAmbush => {
                let disarmed = self.disarmed_frigates_count() as u32;
                let note = if self.mission_obj.umbilical_docked {
                    "FLEXIBLE UMBILICAL COCKPIT BREACH ON IRON LEDGER".to_string()
                } else {
                    format!("RESOLUTION: {:?} | FRIGATES DISARMED: {disarmed}/2", self.ambush_resolution)
                };
                (disarmed, 2, note)
            }
            StarfighterMission::OnderonBlockade => {
                let m = if self.escaped_to_dxun { 1 } else if self.mission_obj.onderon_jammer_cleared { 2 } else { 1 };
                let note = if self.escaped_to_dxun {
                    "ESCAPED BLOCKADE VIA DXUN CORRIDOR".to_string()
                } else if self.mission_obj.onderon_jammer_cleared {
                    "VAKLU BLOCKADE & VEX JAMMER SHATTERED".to_string()
                } else {
                    "VAKLU FIGHTER SCREEN CLEARED".to_string()
                };
                (m, 2, note)
            }
            StarfighterMission::PeragusDebris => {
                let tagged = self.mission_obj.salvage_barges.iter().filter(|b| b.tagged).count() as u32;
                let note = format!(
                    "FUEL BARGES SAVED: {tagged}/3 | POCKETS DETONATED: {} (CHAIN KILLS: {})",
                    self.mission_obj.fuel_pockets_detonated, self.mission_obj.fuel_chain_kills
                );
                (tagged, 3, note)
            }
            StarfighterMission::RepublicConvoyEscort => {
                let alive_trans = self
                    .enemies
                    .iter()
                    .filter(|e| {
                        e.alive
                            && e.iff == ShipIff::Friendly
                            && matches!(
                                e.class,
                                EnemyClass::BulkCargoHauler
                                    | EnemyClass::TibannaTanker
                                    | EnemyClass::HoloNetCommsShip
                            )
                    })
                    .count() as u32;
                let note = format!(
                    "TRANSPORTS SAVED: {alive_trans}/3 | JUMP: {:.0}% | TORPEDOES INTERCEPTED: {}",
                    self.mission_obj.jump_charge_pct, self.mission_obj.torpedoes_intercepted
                );
                (alive_trans, 3, note)
            }
            StarfighterMission::DxunMandalorianRaid => {
                let note = format!(
                    "HONOR: {} | BASILISKS INTERCEPTED: {} (LANDED: {}) | KANDOSII VENTS: {}/3",
                    self.mission_obj.honor_score,
                    self.mission_obj.basilisks_intercepted,
                    self.mission_obj.basilisks_landed,
                    self.mission_obj.kandosii_vents_tagged
                );
                (self.mission_obj.honor_score, 1200, note)
            }
            StarfighterMission::NarShaddaaConvoy => {
                let scanned = self.mission_obj.scan_targets.iter().filter(|s| s.scanned).count() as u32;
                let note = format!(
                    "SCANNED: {scanned}/5 | LEDGER: {} | REFUGEES HARMED: {}",
                    if self.mission_obj.ledger_extracted { "EXTRACTED" } else { "CAPTURED" },
                    self.mission_obj.refugees_harmed
                );
                (scanned, 5, note)
            }
            StarfighterMission::NalHuttaYachtHeist => {
                let note = format!(
                    "BUOYS SILENCED: {}/4 | VAULT CLAMPS: {}/3 | BONDS SCOOPED: {}/3",
                    self.mission_obj.buoys_silenced,
                    self.mission_obj.clamps_popped,
                    self.mission_obj.bonds_collected
                );
                (self.mission_obj.bonds_collected.max(self.mission_obj.clamps_popped), 3, note)
            }
            StarfighterMission::ExchangeShadowFleet => {
                let note = format!(
                    "EMP CLOAK RELAYS SHATTERED: {}/3 | VISION FLAGSHIP NEUTRALIZED",
                    self.mission_obj.relays_destroyed
                );
                (self.mission_obj.relays_destroyed, 3, note)
            }
            StarfighterMission::UnknownRegionsVanguard => {
                let note = format!(
                    "BOSS PHASE: {}/4 | OBELISKS: {}/3 | REPAIR DRONES: {}",
                    self.boss_phase, self.mission_obj.obelisks_shattered, self.mission_obj.repair_drones_killed
                );
                (self.boss_phase as u32, 4, note)
            }
        };

        SortieOutcomeSummary {
            mission: self.mission,
            won: self.won,
            score: self.score,
            bounty_credits: self.bounty_awarded,
            loot_credits: self.loot_credits,
            dark_side_points: self.dark_side_points,
            ace_killed: self.ace_killed,
            escaped_to_dxun: self.escaped_to_dxun,
            ambush_resolution: self.ambush_resolution,
            umbilical_docked: self.mission_obj.umbilical_docked,
            objective_metric: metric,
            objective_metric_max: metric_max,
            objective_grade_note: note,
        }
    }

    pub fn post_sortie_handoff(&self) -> PostSortieHandoff {
        if !self.won {
            return PostSortieHandoff::DebriefOnly;
        }
        let sortie = self.sortie_outcome_summary();
        if self.mission_obj.umbilical_docked
            || (self.mission == StarfighterMission::TelosExchangeAmbush
                && self.ambush_resolution == AmbushResolution::UndividedBoard)
        {
            let frigate_name = self.mission_obj.boarded_frigate_name.unwrap_or(match self.mission {
                StarfighterMission::NarShaddaaConvoy => "LEDGER-1",
                StarfighterMission::NalHuttaYachtHeist => "GILDED TITHE",
                _ => "IRON LEDGER",
            });
            PostSortieHandoff::BoardingModule {
                mission: self.mission,
                frigate_name,
                sortie,
            }
        } else {
            PostSortieHandoff::QuestgiverEnding {
                mission: self.mission,
                sortie,
            }
        }
    }

    fn say(&mut self, speaker: &'static str, text: impl Into<String>, color: [f32; 3], ttl: f32) {
        let text = text.into();
        self.log_event("RADIO", format!("{speaker}: {text}"));
        self.radio = Some(RadioLine {
            speaker,
            text,
            color,
            ttl,
        });
    }

    pub fn forward(&self) -> Vec3 {
        (self.player_orient * Vec3::NEG_Z).normalize()
    }

    pub fn right(&self) -> Vec3 {
        (self.player_orient * Vec3::X).normalize()
    }

    pub fn up(&self) -> Vec3 {
        (self.player_orient * Vec3::Y).normalize()
    }

    pub fn set_cursor_ndc(&mut self, nx: f32, ny: f32) {
        self.cursor_ndc = (nx.clamp(-0.92, 0.92), ny.clamp(-0.88, 0.88));
        self.cursor_idle_s = 0.0;
    }

    pub fn set_viewport_aspect(&mut self, aspect: f32) {
        if aspect.is_finite() && aspect > 0.25 && aspect < 6.0 {
            self.viewport_aspect = aspect;
        }
    }

    pub fn nudge_cursor_ndc(&mut self, dx: f32, dy: f32) {
        if dx.abs() > 0.01 || dy.abs() > 0.01 {
            self.cursor_ndc.0 = (self.cursor_ndc.0 + dx).clamp(-0.90, 0.90);
            self.cursor_ndc.1 = (self.cursor_ndc.1 + dy).clamp(-0.85, 0.85);
            self.cursor_idle_s = 0.0;
        }
    }

    pub fn toggle_flight_assist(&mut self) {
        self.flight_assist = !self.flight_assist;
        if self.flight_assist {
            self.fa_reengage_timer = 1.15;
            if self.live_audio {
                play_space_sfx("as_el_medbeep_04", 96);
            }
            self.say(
                "T3-M4",
                "BWOOP-DOO! [FLIGHT ASSIST ON -- INERTIAL DAMPERS & RCS STABILIZERS ENGAGED!]",
                [0.28, 0.98, 0.68],
                3.0,
            );
        } else {
            self.fa_reengage_timer = 0.0;
            if self.live_audio {
                play_space_sfx("as_el_cnsbeep_03", 96);
            }
            self.say(
                "ATTON",
                "FLIGHT ASSIST OFF! FULL NEWTONIAN DRIFT -- SPIN HER AROUND AND LIGHT 'EM UP!",
                [1.0, 0.78, 0.24],
                3.4,
            );
        }
    }

    pub fn trigger_force_reflex(&mut self) -> bool {
        if self.force >= 35.0 && self.reflex_timer <= 0.1 {
            self.force -= 35.0;
            self.reflex_timer = 5.5;
            let cleared_stasis = self.mission_obj.stasis_drag_timer > 0.0;
            self.mission_obj.stasis_drag_timer = 0.0;
            if self.live_audio {
                play_space_sfx("mgs_pwrup", 108);
            }
            self.say(
                "ATTON",
                if cleared_stasis {
                    "FORCE BATTLE PRECOGNITION ENGAGED -- STASIS WEB DRAG SHATTERED!"
                } else {
                    "FORCE BATTLE PRECOGNITION ENGAGED -- TIME DILATION ACTIVE!"
                },
                [0.42, 0.95, 1.0],
                3.4,
            );
            return true;
        }
        false
    }

    pub fn trigger_force_shield(&mut self) -> bool {
        if self.force >= 30.0 && self.shield_boost_timer <= 0.1 {
            self.force -= 30.0;
            for qi in 0..4 {
                self.shield_quads[qi] = (self.shield_quads[qi] + self.max_quad_shield * 0.65).min(self.max_quad_shield);
                self.shield_quad_flash[qi] = self.shield_quad_flash[qi].max(0.45);
            }
            self.sync_aggregate_shield();
            self.shield_boost_timer = 4.5;
            if self.live_audio {
                play_space_sfx("gen_shieldbluon", 112);
            }
            self.say(
                "BAO-DUR",
                "ALL FOUR DEFLECTOR QUADRANTS OVERCHARGED -- HOLDING FULL INTEGRITY!",
                [0.30, 0.86, 1.0],
                3.4,
            );
            return true;
        }
        false
    }

    /// Equalizes remaining deflector shield energy across all 4 directional faces (`FORE / STBD / AFT / PORT`).
    pub fn rebalance_shields(&mut self) -> bool {
        let min_q = self.shield_quads.iter().copied().fold(f32::INFINITY, f32::min);
        let max_q = self.shield_quads.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        if (max_q - min_q) < 1.0 {
            return false;
        }
        let avg = (self.shield_quads.iter().sum::<f32>() * 0.25).clamp(0.0, self.max_quad_shield);
        self.shield_quads = [avg; 4];
        self.shield_quad_flash = [0.38; 4];
        self.sync_aggregate_shield();
        if self.live_audio {
            play_space_sfx("gen_shieldbluon", 96);
        }
        self.say(
            "BAO-DUR",
            "DEFLECTOR SHIELDS EQUALIZED ACROSS FORE, AFT, PORT & STARBOARD!",
            [0.28, 0.88, 1.0],
            2.6,
        );
        true
    }

    pub fn trigger_force_shockwave(&mut self) -> bool {
        if self.force >= 45.0 && self.shockwave_radius <= 0.1 {
            self.force -= 45.0;
            self.shockwave_radius = 1.5;
            let ppos = self.player_pos;
            // Route shockwave damage through `damage_fighter` ONLY for nearby Hostile craft so
            // shields absorb first, lethal hits trigger proper death-spirals/score/loot instead of
            // immortal 0-HP zombies, and Friendly/Neutral vessels are never silently harmed.
            let hit_indices: Vec<usize> = self
                .enemies
                .iter()
                .enumerate()
                .filter(|(_, e)| e.alive && e.iff == ShipIff::Hostile && e.pos.distance(ppos) < 145.0)
                .map(|(i, _)| i)
                .collect();
            for ei in hit_indices {
                self.damage_fighter(ei, 85.0, false, true);
                if let Some(e) = self.enemies.get_mut(ei)
                    && e.alive
                {
                    let away = (e.pos - ppos).normalize_or_zero();
                    e.vel += away * 45.0;
                }
            }
            // Also blasts away enemy missiles & bolts!
            self.bolts.retain(|b| b.from_player || b.from_wingman || b.pos.distance(ppos) > 135.0);
            for m in &mut self.missiles {
                if !m.from_player && m.pos.distance(ppos) < 145.0 {
                    m.ttl = 0.0;
                }
            }
            if self.live_audio {
                play_space_sfx("cs_orbitallaser", 115);
            }
            self.say(
                "BAO-DUR",
                "FORCE REPULSE WAVE -- HOSTILE ORDNANCE AND INTERCEPTORS SCATTERED!",
                [0.72, 0.52, 1.0],
                3.6,
            );
            return true;
        }
        false
    }

    pub fn deploy_flares(&mut self) -> bool {
        if self.loadout.flares == 0 || self.flare_cd > 0.0 {
            return false;
        }
        self.loadout.flares -= 1;
        self.flare_cd = 2.4;
        let fwd = self.forward();
        let right = self.right();
        let up = self.up();
        for i in 0..14 {
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            let spread_x = side * (16.0 + (i as f32) * 2.2);
            let spread_y = ((i as f32 * 2.1).sin()) * 14.0 - 6.0;
            self.flares.push(FlareParticle {
                pos: self.player_pos - fwd * 6.5 + right * (side * 2.6) - up * 1.1,
                vel: self.player_vel * 0.32 - fwd * 28.0 + right * spread_x + up * spread_y,
                ttl: 2.2 + (i % 3) as f32 * 0.35,
                max_ttl: 2.55,
            });
        }
        let mut broke = 0u32;
        for m in &mut self.missiles {
            if !m.from_player && m.target_player && m.pos.distance(self.player_pos) < 210.0 {
                m.decoyed = true;
                m.target_player = false;
                m.vel = (m.vel + right * 75.0 - up * 48.0).normalize_or_zero() * m.speed;
                broke += 1;
            }
        }
        let cleared_stasis = self.mission_obj.stasis_drag_timer > 0.0;
        self.mission_obj.stasis_drag_timer = 0.0;
        if self.live_audio {
            play_space_sfx("mgs_shift_04", 110);
        }
        let msg = if cleared_stasis {
            "BWOOP-DOO! [CHAFF BURST SEVERED STASIS WEB TRACTOR DRAG!]".to_string()
        } else if broke > 0 {
            format!("BWOOP-DOO! [CHAFF & SENSOR DECOYS DEPLOYED -- {broke} MISSILE LOCK BROKEN!]")
        } else {
            "BWOOP-WEEP! [CHAFF & SENSOR DECOY FLARES DEPLOYED!]".to_string()
        };
        self.say("T3-M4", msg, [1.0, 0.86, 0.32], 3.2);
        true
    }

    pub fn set_pad_input(&mut self, pad: FlightPadInput) {
        self.pad_input = pad;
    }

    pub fn trigger_rumble(&mut self, left: f32, right: f32, ms: u32) {
        let replace = match self.pending_rumble {
            None => true,
            Some((pl, pr, _)) => (left + right) >= (pl + pr),
        };
        if replace {
            self.pending_rumble = Some((left.clamp(0.0, 1.0), right.clamp(0.0, 1.0), ms));
        }
    }

    pub fn take_rumble(&mut self) -> Option<(f32, f32, u32)> {
        self.pending_rumble.take()
    }

    /// Triggers the canonical KOTOR II Onderon Orbital Blockade Chaos event!
    /// Once shooting starts, all surrounding Republic/Talia patrol ships, blockade corvettes,
    /// supply transports, and the orbital blockade cruiser flip YELLOW (Neutral) and erupt
    /// into total ship-vs-ship crossfire chaos while Vaklu's fighters stay GREEN (Hostile)!
    pub fn trigger_onderon_chaos(&mut self) {
        if self.mission != StarfighterMission::OnderonBlockade || self.onderon_chaos_triggered {
            return;
        }
        self.onderon_chaos_triggered = true;
        self.onderon_chaos_banner_timer = 6.5;
        if self.capital.iff != ShipIff::Hostile {
            self.capital.iff = ShipIff::Neutral;
        }
        for e in &mut self.enemies {
            if e.iff == ShipIff::Friendly {
                e.iff = ShipIff::Neutral;
            }
            if e.class.is_orbital_fleet() {
                e.iff = ShipIff::Neutral;
                e.behavior = AiBehavior::OrbitalCrossfire;
                e.fire_cd = e.fire_cd.min(0.45);
            }
        }
        self.trigger_rumble(0.45, 0.35, 220);
        if self.live_audio {
            play_space_sfx("cs_orbitallaser", 98);
        }
        self.say(
            "ATTON",
            "SITH SPIT! THE WHOLE BLOCKADE JUST OPENED FIRE ON EACH OTHER! SCOPES GOING YELLOW -- STAY ON THE FIGHTERS!",
            [1.0, 0.88, 0.16],
            6.0,
        );
    }

    pub fn target_iff(&self, tid: TargetId) -> ShipIff {
        match tid {
            TargetId::Fighter(i) => self.enemies.get(i).map_or(ShipIff::Hostile, |e| e.iff),
            TargetId::Subsystem(_) => self.capital.iff,
            TargetId::FrigateHardpoint(fi, _) => self
                .supply_frigates
                .get(fi)
                .map_or(ShipIff::Hostile, |f| if f.fleeing || f.disarmed { ShipIff::Friendly } else { ShipIff::Hostile }),
            TargetId::FrigateHull(fi) => self
                .supply_frigates
                .get(fi)
                .map_or(ShipIff::Neutral, |f| if f.disarmed { ShipIff::Friendly } else { ShipIff::Neutral }),
            TargetId::MissionNode(_) => ShipIff::Hostile,
        }
    }

    pub fn is_telos_ambush(&self) -> bool {
        self.mission == StarfighterMission::TelosExchangeAmbush
    }

    pub fn disarmed_frigates_count(&self) -> u8 {
        self.supply_frigates
            .iter()
            .filter(|f| !f.destroyed && f.disarmed)
            .count() as u8
    }

    pub fn intact_frigates_count(&self) -> usize {
        self.supply_frigates
            .iter()
            .filter(|f| !f.destroyed && !f.escaped)
            .count()
    }

    pub fn total_frigate_weapons_alive(&self) -> usize {
        self.supply_frigates
            .iter()
            .filter(|f| !f.destroyed && !f.escaped)
            .map(SupplyFrigate::alive_hardpoints)
            .sum()
    }

    /// True once convoy morale is cracked enough to stand down and let the enemies flee (Light Side).
    pub fn can_trigger_light_flee(&self) -> bool {
        if !self.is_telos_ambush() || self.phase != CombatPhase::Active {
            return false;
        }
        let any_frigate_disarmed = self.disarmed_frigates_count() >= 1;
        let enough_damage = self.kills_fighters >= 3
            || self.total_frigate_weapons_alive() <= 4
            || self.convoy_morale_broken;
        let still_living_enemies = self.alive_hostile_fighters_count() > 0 || self.intact_frigates_count() > 0;
        still_living_enemies && (any_frigate_disarmed || enough_damage)
    }

    /// True once all intact cargo frigates (>= 1) are disarmed, all hostile escort fighters are
    /// eliminated, AND the Flexible Boarding Umbilical is installed so the Exile can breach
    /// *"Iron Ledger"*'s cockpit airlock unimpeded!
    pub fn can_trigger_undivided_board(&self) -> bool {
        if !self.is_telos_ambush() || self.phase != CombatPhase::Active {
            return false;
        }
        self.mission_obj.umbilical_installed
            && self.intact_frigates_count() >= 1
            && self.total_frigate_weapons_alive() == 0
            && self.alive_hostile_fighters_count() == 0
    }

    /// Light Side Action (`[J]` / `[F7]`): Stand down, spare retreating fighters & cargo crews, let them flee!
    pub fn trigger_light_side_flee(&mut self) -> bool {
        if !self.can_trigger_light_flee() {
            return false;
        }
        for e in &mut self.enemies {
            if e.alive && e.iff == ShipIff::Hostile {
                e.fleeing = true;
                e.behavior = AiBehavior::FleeToEdge;
            }
        }
        for f in &mut self.supply_frigates {
            if !f.destroyed {
                f.fleeing = true;
            }
        }
        self.finish_telos_ambush(AmbushResolution::LightSideMercy);
        true
    }

    /// Undivided Action (`[K]` / `[F6]` or flying into the purple Docking Lock beside Iron Ledger):
    /// Spare the fleeing escort fighters and clamp onto the disarmed cargo frigate for Force-Sight justice!
    pub fn trigger_undivided_board(&mut self) -> bool {
        if !self.can_trigger_undivided_board() {
            return false;
        }
        // Wave off all remaining escort fighters to flee unharmed while Ebon Hawk clamps onto Iron Ledger!
        for e in &mut self.enemies {
            if e.alive && e.iff == ShipIff::Hostile {
                e.fleeing = true;
                e.behavior = AiBehavior::FleeToEdge;
                self.fighters_fled += 1;
            }
        }
        self.finish_telos_ambush(AmbushResolution::UndividedBoard);
        true
    }

    fn finish_telos_ambush(&mut self, resolution: AmbushResolution) {
        if self.phase != CombatPhase::Active {
            return;
        }
        self.ambush_phase = AmbushPhase::Resolved;
        self.ambush_resolution = resolution;
        self.won = true;
        self.finished = true;
        self.phase = CombatPhase::Outro;
        self.outro_timer = 0.0;
        self.debrief_timer = 0.0;
        self.fade_out_timer = 0.0;
        self.log_event("TELOS_RESOLVE", format!("resolution={resolution:?}"));
        match resolution {
            AmbushResolution::StandardTsfEscort => {
                self.score += 1800;
                self.bounty_awarded = 2400;
                self.say(
                    "TSF CONTROL",
                    "EXCHANGE SUPPLY FRIGATES IN TSF ARREST CORRIDOR! TRACTOR BEAMS LOCKED -- TEXTBOOK WORK, EBON HAWK!",
                    [0.24, 0.92, 1.0],
                    8.0,
                );
            }
            AmbushResolution::DarkSidePlunder => {
                // Auto-tractor any remaining floating contraband pods during final victory sweep!
                for pod in &mut self.contraband_pods {
                    if !pod.collected {
                        pod.collected = true;
                        self.contraband_collected = self.contraband_collected.saturating_add(1);
                        self.loot_credits = self.loot_credits.saturating_add(pod.value_cr);
                        self.loadout.credits = self.loadout.credits.saturating_add(pod.value_cr);
                    }
                }
                self.score += 1500;
                self.bounty_awarded = 0;
                self.dark_side_points = self.dark_side_points.max(18);
                self.say(
                    "KREIA",
                    "EVERY VESSEL SILENCED, EVERY CRATE CLAIMED. TSF WILL CALL IT A MASSACRE -- YOU CALL IT SPOILS.",
                    [1.0, 0.24, 0.22],
                    8.0,
                );
            }
            AmbushResolution::LightSideMercy => {
                self.score += 1200;
                self.bounty_awarded = 1000;
                self.say(
                    "ATTON",
                    "HOLDING FIRE -- LETTING THEM RUN! THEY JETTISONED THEIR SMUGGLING BUOYS ON THE WAY OUT. NO MORE BLOODSHED TODAY.",
                    [0.34, 0.92, 1.0],
                    8.0,
                );
            }
            AmbushResolution::UndividedBoard => {
                self.mission_obj.umbilical_docked = true;
                self.mission_obj.boarded_frigate_name = Some("IRON LEDGER");
                self.score += 2000;
                self.bounty_awarded = 0;
                self.say(
                    "ATTON",
                    "COCKPIT HATCH LOCKED! FLEXIBLE UMBILICAL PRESSURIZED -- PICK YOUR TEAM AND BREACH IRON LEDGER!",
                    [0.74, 0.44, 1.0],
                    8.0,
                );
            }
            AmbushResolution::None => {}
        }
        self.loadout.credits = self.loadout.credits.saturating_add(self.bounty_awarded);
        self.trigger_rumble(0.32, 0.56, 280);
        if self.live_audio {
            play_space_sfx("mgs_winmatch", 118);
        }
    }

    pub fn alive_hostile_fighters_count(&self) -> usize {
        self.enemies
            .iter()
            .filter(|e| e.alive && e.iff == ShipIff::Hostile)
            .count()
    }

    pub fn alive_neutral_count(&self) -> usize {
        let ships = self
            .enemies
            .iter()
            .filter(|e| e.alive && e.iff == ShipIff::Neutral)
            .count();
        let cap = if !self.capital.destroyed && self.capital.iff == ShipIff::Neutral { 1 } else { 0 };
        ships + cap
    }

    pub fn alive_hostile_count(&self) -> usize {
        let f = self.alive_hostile_fighters_count();
        let s = if self.capital.destroyed || self.capital.iff != ShipIff::Hostile {
            0
        } else {
            self.capital.subsystems.iter().filter(|s| s.alive).count().max(1)
        };
        f + s + self.total_frigate_weapons_alive()
    }

    pub fn mission_grade(&self) -> &'static str {
        if !self.won {
            return "C";
        }
        if self.hull >= 75.0 && self.elapsed < 165.0 && self.score >= 3500 {
            "S"
        } else if self.hull >= 45.0 && self.score >= 2200 {
            "A"
        } else {
            "B"
        }
    }

    pub fn accuracy_pct(&self) -> u32 {
        if self.shots_fired == 0 {
            100
        } else {
            ((self.shots_hit * 100) / self.shots_fired).min(100)
        }
    }

    /// Handles Post-Engagement Debrief & AC8 Ship Parts / Special Weapons Bay hotkeys (`1..6 / N`).
    /// Munitions reset FREE every combat; credits buy permanent AC8 parts & SP.W unlocks!
    pub fn handle_debrief_key(&mut self, key: KeyCode) -> bool {
        if self.phase != CombatPhase::Debrief {
            return false;
        }
        let buy_msg: Option<(String, u32)>;
        match key {
            KeyCode::Digit1 => {
                let s = self.loadout.buy_engine_upgrade();
                buy_msg = Some((
                    if s > 0 {
                        format!("ION DRIVES UPGRADED TO TIER {}/3 (-{s} CR)", self.loadout.engine_tier)
                    } else if self.loadout.engine_tier >= 3 {
                        "ION DRIVES ALREADY AT MAX TIER 3/3".to_string()
                    } else {
                        "INSUFFICIENT REPUBLIC CREDITS".to_string()
                    },
                    s,
                ));
            }
            KeyCode::Digit2 => {
                let s = self.loadout.buy_turret_upgrade();
                buy_msg = Some((
                    if s > 0 {
                        format!("LASER COILS & TURRETS UPGRADED TO TIER {}/3 (-{s} CR)", self.loadout.turret_tier)
                    } else if self.loadout.turret_tier >= 3 {
                        "LASER COILS ALREADY AT MAX TIER 3/3".to_string()
                    } else {
                        "INSUFFICIENT REPUBLIC CREDITS".to_string()
                    },
                    s,
                ));
            }
            KeyCode::Digit3 => {
                let s = self.loadout.buy_shield_upgrade();
                buy_msg = Some((
                    if s > 0 {
                        format!("DEFLECTOR SHIELDS UPGRADED TO TIER {}/3 (-{s} CR)", self.loadout.shield_tier)
                    } else if self.loadout.shield_tier >= 3 {
                        "DEFLECTOR SHIELDS ALREADY AT MAX TIER 3/3".to_string()
                    } else {
                        "INSUFFICIENT REPUBLIC CREDITS".to_string()
                    },
                    s,
                ));
            }
            KeyCode::Digit4 => {
                let s = self.loadout.buy_avionics_upgrade();
                buy_msg = Some((
                    if s > 0 {
                        format!("QUICK-LOCK AVIONICS UPGRADED TO TIER {}/3 (-{s} CR)", self.loadout.avionics_tier)
                    } else if self.loadout.avionics_tier >= 3 {
                        "QUICK-LOCK AVIONICS ALREADY AT MAX TIER 3/3".to_string()
                    } else {
                        "INSUFFICIENT REPUBLIC CREDITS".to_string()
                    },
                    s,
                ));
            }
            KeyCode::Digit5 => {
                let s = self.loadout.buy_qaam_unlock();
                buy_msg = Some((
                    if s > 0 {
                        format!("UNLOCKED SPW3: QAAM ANTI-ACE MISSILES (-{s} CR)")
                    } else if self.loadout.has_qaam() {
                        "SPW3 QAAM MISSILES ALREADY UNLOCKED".to_string()
                    } else {
                        "INSUFFICIENT REPUBLIC CREDITS (900 CR)".to_string()
                    },
                    s,
                ));
            }
            KeyCode::Digit6 => {
                let s = self.loadout.buy_ion_unlock();
                buy_msg = Some((
                    if s > 0 {
                        format!("UNLOCKED SPW4: HEAVY ION PULSE CANNON (-{s} CR)")
                    } else if self.loadout.has_ion_pulse() {
                        "SPW4 HEAVY ION PULSE ALREADY UNLOCKED".to_string()
                    } else {
                        "INSUFFICIENT REPUBLIC CREDITS (1100 CR)".to_string()
                    },
                    s,
                ));
            }
            KeyCode::KeyR => {
                self.loadout.reset_magazines();
                buy_msg = Some(("ALL MUNITIONS & FLARES AUTO-REARMED FREE!".to_string(), 0));
            }
            KeyCode::KeyN => {
                self.want_redeploy = true;
                return true;
            }
            _ => return false,
        }
        if let Some((msg, spent)) = buy_msg {
            self.restock_spent = self.restock_spent.saturating_add(spent);
            self.restock_banner = Some((msg, 3.2));
            if self.live_audio {
                play_space_sfx(if spent > 0 { "as_el_medbeep_04" } else { "as_el_cnsbeep_06" }, 108);
            }
            return true;
        }
        false
    }

    /// Lets the player press `A` / `Enter` after the initial dramatic beat to jump straight from
    /// the live 3D `Outro` fly-out into `Debrief` (never accidentally skips past Debrief).
    pub fn skip_outro_to_debrief(&mut self) -> bool {
        if self.phase == CombatPhase::Outro && self.outro_timer >= OUTRO_SKIP_AFTER_S {
            self.phase = CombatPhase::Debrief;
            self.debrief_timer = 0.0;
            return true;
        }
        false
    }

    /// Starts the smooth cinema fade-to-black exit curtain (`FadeOut`) so exiting Debrief (or
    /// Pause->Abort) never hard-cuts or flashes stale module geometry before the next cinematic!
    pub fn begin_exit_fade(&mut self) {
        if self.phase == CombatPhase::FadeOut {
            return;
        }
        self.phase = CombatPhase::FadeOut;
        self.paused = false;
        self.fade_out_timer = 0.0;
        if self.live_audio {
            set_space_loop(SPC_CH_ALERT, None, 0, 1.0);
            set_space_loop(SPC_CH_LOCK, None, 0, 1.0);
        }
    }

    /// True once the `FadeOut` black curtain has completely closed (`alpha == 1.0`) and all audio
    /// has faded down, signaling `PhaseDArcadeHost` to complete & hand off seamlessly.
    pub fn ready_to_exit(&self) -> bool {
        self.phase == CombatPhase::FadeOut && self.fade_out_timer >= FADE_OUT_DURATION_S
    }

    pub fn redeploy_with_current_loadout(&mut self) {
        let mission = self.mission;
        let seg = self.campaign_segment;
        let loadout = self.loadout;
        let spent = self.restock_spent;
        let live_audio = self.live_audio;
        let control_mode = self.control_mode;
        let camera_mode = self.camera_mode;
        let radar_zoom = self.radar_zoom;
        let flight_assist = self.flight_assist;
        let aspect = self.viewport_aspect;
        let umbilical = self.mission_obj.umbilical_installed;
        let prev_keys = self.prev_keys.clone();
        let prev_rmb = self.prev_rmb;
        if live_audio {
            stop_all_space_loops();
        }
        *self = Self::new_with_loadout(mission, loadout, seg, live_audio);
        self.mission_obj.umbilical_installed = umbilical;
        self.restock_spent = spent;
        self.control_mode = control_mode;
        self.camera_mode = camera_mode;
        self.radar_zoom = radar_zoom;
        self.flight_assist = flight_assist;
        self.viewport_aspect = aspect;
        self.prev_keys = prev_keys;
        self.prev_rmb = prev_rmb;
    }

    /// Mid-sortie Pause -> Restart (`[R]`): resets back to the pre-sortie `initial_loadout`
    /// snapshot so players cannot plunder mid-sortie credits/loot and restart with zero DS penalty.
    pub fn restart_from_initial_loadout(&mut self) {
        self.loadout = self.initial_loadout;
        self.redeploy_with_current_loadout();
    }

    fn target_pos_vel(&self, tid: TargetId) -> Option<(Vec3, Vec3, &'static str, f32, f32)> {
        match tid {
            TargetId::Fighter(i) => self.enemies.get(i).filter(|e| e.alive).map(|e| {
                let hp_frac = (e.hp / e.max_hp).clamp(0.0, 1.0);
                let lbl = if self.mission == StarfighterMission::NarShaddaaConvoy
                    && self
                        .mission_obj
                        .scan_targets
                        .iter()
                        .any(|s| s.enemy_idx == i && !s.scanned)
                {
                    "UNKNOWN FREIGHTER [SCAN <=155M]"
                } else {
                    e.callsign
                };
                (e.pos, e.vel, lbl, hp_frac, e.shield / e.max_shield.max(1.0))
            }),
            TargetId::Subsystem(i) => {
                if self.capital.destroyed {
                    return None;
                }
                self.capital.subsystems.get(i).filter(|s| s.alive).map(|s| {
                    let wp = self.capital.subsystem_world_pos(i);
                    let hp_frac = (s.hp / s.max_hp).clamp(0.0, 1.0);
                    (
                        wp,
                        Vec3::ZERO,
                        s.kind.label(),
                        hp_frac,
                        (self.capital.shield / self.capital.max_shield.max(1.0)).clamp(0.0, 1.0),
                    )
                })
            }
            TargetId::FrigateHardpoint(fi, hi) => self
                .supply_frigates
                .get(fi)
                .filter(|f| !f.destroyed && !f.escaped)
                .and_then(|f| {
                    f.hardpoints.get(hi).filter(|h| h.alive).map(|h| {
                        (
                            f.hardpoint_world_pos(hi),
                            f.vel,
                            h.label,
                            (h.hp / h.max_hp).clamp(0.0, 1.0),
                            (f.shield / f.max_shield.max(1.0)).clamp(0.0, 1.0),
                        )
                    })
                }),
            TargetId::FrigateHull(fi) => self
                .supply_frigates
                .get(fi)
                .filter(|f| !f.destroyed && !f.escaped)
                .map(|f| {
                    (
                        f.pos,
                        f.vel,
                        f.name,
                        (f.hull / f.max_hull.max(1.0)).clamp(0.0, 1.0),
                        (f.shield / f.max_shield.max(1.0)).clamp(0.0, 1.0),
                    )
                }),
            TargetId::MissionNode(ni) => self.mission_obj.nodes.get(ni).filter(|n| n.alive).map(|n| {
                (
                    n.pos,
                    n.vel,
                    n.label,
                    (n.hp / n.max_hp.max(1.0)).clamp(0.0, 1.0),
                    if n.max_shield > 0.0 {
                        (n.shield / n.max_shield).clamp(0.0, 1.0)
                    } else {
                        0.0
                    },
                )
            }),
        }
    }

    /// Returns canonical `(ship_class_name, tactical_role_tag)` for any locked TargetId so the reticle
    /// and top-right Target ID datapad always clearly identify WHAT ship you're fighting!
    pub(crate) fn target_class_and_role(&self, tid: TargetId) -> (&'static str, &'static str) {
        match tid {
            TargetId::Fighter(i) => self
                .enemies
                .get(i)
                .map(|e| {
                    if self.mission == StarfighterMission::NarShaddaaConvoy
                        && self
                            .mission_obj
                            .scan_targets
                            .iter()
                            .any(|s| s.enemy_idx == i && !s.scanned)
                    {
                        return ("UNIDENTIFIED CARGO HAULER", "CLOSE SCAN <=155M");
                    }
                    let role = if e.is_named_ace {
                        "ACE BOSS"
                    } else {
                        e.class.role_tag()
                    };
                    (e.class.model_name(self.mission), role)
                })
                .unwrap_or(("UNKNOWN CRAFT", "TARGET")),
            TargetId::Subsystem(_) => (self.capital.class_name(), "WARSHIP SUBSYSTEM"),
            TargetId::FrigateHardpoint(fi, _) => {
                let cls = if fi == 0 { "KT-400 ARMED FRIGATE" } else { "LETHISK ARMED FRIGATE" };
                (cls, "WEAPON HARDPOINT")
            }
            TargetId::FrigateHull(fi) => {
                let cls = if fi == 0 { "KT-400 ARMED FRIGATE" } else { "LETHISK ARMED FRIGATE" };
                (cls, "SUPPLY FRIGATE")
            }
            TargetId::MissionNode(ni) => self
                .mission_obj
                .nodes
                .get(ni)
                .map(|n| n.kind.class_and_role())
                .unwrap_or(("OBJECTIVE NODE", "MISSION TARGET")),
        }
    }

    /// Returns the shortest distance (meters) from the Ebon Hawk to any alive Hostile ship or warship.
    pub fn nearest_hostile_dist(&self) -> f32 {
        let mut best = f32::MAX;
        for e in &self.enemies {
            if e.alive && e.iff == ShipIff::Hostile {
                best = best.min(e.pos.distance(self.player_pos));
            }
        }
        if !self.capital.destroyed && self.capital.iff == ShipIff::Hostile {
            best = best.min((self.capital.pos.distance(self.player_pos) - self.capital.length * 0.45).max(0.0));
        }
        for f in &self.supply_frigates {
            if !f.destroyed && !f.escaped && !f.disarmed {
                best = best.min(f.pos.distance(self.player_pos));
            }
        }
        best
    }

    /// True if the Ebon Hawk can currently engage its Smuggler Sensor-Masking Stealth Baffles
    /// (either undetected, inside an Ion Cloud pocket, or > 1,150 m outside hostile sensor sweeps!).
    pub fn can_engage_stealth(&self) -> bool {
        if self.stealth_active {
            return true;
        }
        !self.player_detected || self.in_cloud_cover || self.nearest_hostile_dist() >= 1150.0
    }

    /// High-risk / high-reward Smuggler Sensor-Masking Stealth Baffles toggle:
    /// - Engaging Stealth drops ALL deflector shields to 0 (no regen!) and increases weapon heat 2.35x,
    ///   shrinking enemy detection radius from 1,350m down to 340m (210m at low throttle) and arming a
    ///   +45% Surprise Ambush First-Strike + 2.4s enemy scramble window!
    /// - Dropping Stealth restores normal cooling and begins shield capacitor spool-up from 0!
    pub fn toggle_stealth(&mut self) -> bool {
        if self.stealth_toggle_cd > 0.0 {
            return false;
        }
        self.stealth_toggle_cd = 0.45;
        if self.stealth_active {
            self.break_stealth(false, "STEALTH BAFFLES DISENGAGED -- RE-ROUTING POWER TO DEFLECTOR SHIELDS!");
            return true;
        }
        if !self.can_engage_stealth() {
            self.say(
                "BAO-DUR",
                "ENEMY SENSORS HAVE A SOLID LOCK -- BREAK BEYOND 1.1KM OR DUCK INTO AN ION CLOUD TO RE-ENGAGE STEALTH!",
                [1.0, 0.62, 0.24],
                3.4,
            );
            return false;
        }
        self.stealth_active = true;
        self.player_detected = false;
        self.detection_meter = 0.0;
        self.ambush_strike_ready = true;
        // High-risk trade-off: diverting all reactor output into sensor baffles drops ALL 4 shield quadrants to ZERO!
        self.shield_quads = [0.0; 4];
        self.shield = 0.0;
        self.shield_regen_delay = 3.2;
        self.log_event("STEALTH", "engaged=true shields_offline=true");
        if self.live_audio {
            play_space_sfx("as_el_cnsbeep_04", 98);
        }
        self.say(
            "BAO-DUR",
            "SENSOR BAFFLES ENGAGED -- DEFLECTORS OFFLINE & WEAPON HEAT SPIKING! CLOSE IN QUIETLY FOR THE AMBUSH!",
            [0.64, 0.46, 1.0],
            4.2,
        );
        true
    }

    /// Immediately drops Stealth Baffles (on detection, weapons fire, afterburner flare, or manual drop).
    /// Shields remain at 0 and must regenerate back up after the capacitor spool-up delay!
    fn break_stealth(&mut self, detected_by_enemy: bool, radio_msg: &str) {
        let was_stealth = self.stealth_active;
        self.stealth_active = false;
        if detected_by_enemy {
            self.player_detected = true;
            self.detection_meter = 1.0;
        }
        if was_stealth {
            self.shield_regen_delay = 2.8;
            self.log_event("STEALTH", format!("engaged=false detected={detected_by_enemy}"));
            if self.live_audio {
                play_space_sfx("as_el_cnsbeep_06", 104);
            }
            self.say(
                "BAO-DUR",
                radio_msg,
                if detected_by_enemy { [1.0, 0.36, 0.24] } else { [0.34, 0.92, 1.0] },
                3.8,
            );
        }
    }

    /// Steps hostile long-range sensor detection & stealth exposure every frame.
    fn step_stealth_and_detection(&mut self, dt: f32) {
        self.stealth_toggle_cd = (self.stealth_toggle_cd - dt).max(0.0);
        self.stealth_ambush_timer = (self.stealth_ambush_timer - dt).max(0.0);

        let nearest = self.nearest_hostile_dist();
        // Breaking way out of sensor range (> 1,350m) or slipping deep into an Ion Cloud shakes enemy locks!
        if self.player_detected && !self.stealth_active && (self.in_cloud_cover || nearest > 1450.0) {
            self.detection_meter = (self.detection_meter - dt * 0.45).max(0.0);
            if self.detection_meter <= 0.05 {
                self.player_detected = false;
            }
        }

        if self.stealth_active {
            // Keep shields pinned at 0 while stealth baffles drain deflector capacitors!
            self.shield_quads = [0.0; 4];
            self.shield = 0.0;
            self.shield_regen_delay = 2.8;

            // Afterburners within 950m flare huge thermal plumes and instantly blow stealth!
            if self.afterburner_active && nearest < 950.0 {
                self.ambush_strike_ready = false;
                self.break_stealth(
                    true,
                    "AFTERBURNER PLUME TRIPPED HOSTILE SENSORS! STEALTH BLOWN -- EVADE WHILE SHIELDS SPOOL UP!",
                );
                return;
            }

            // Quiet low-throttle (<55%) creeps all the way inside 210m; cruising throttle gets spotted inside 340m!
            let detect_r = if self.in_cloud_cover {
                145.0
            } else if self.throttle < 0.56 {
                215.0
            } else {
                345.0
            };
            if nearest < detect_r {
                let rate = (1.0 + (detect_r - nearest) / 90.0).clamp(0.85, 2.8);
                self.detection_meter = (self.detection_meter + dt * rate).min(1.0);
                if self.detection_meter >= 1.0 {
                    self.ambush_strike_ready = false;
                    self.break_stealth(
                        true,
                        "STEALTH BAFFLES BLOWN -- VISUAL CONTACT! ALL HOSTILES SCRAMBLING, EVADE WHILE DEFLECTORS RECHARGE!",
                    );
                }
            } else {
                self.detection_meter = (self.detection_meter - dt * 0.55).max(0.0);
            }
        } else if !self.player_detected {
            // Give a 2.5s opening sensor grace on spawn so the player can read the formation and choose Stealth!
            if self.elapsed < 2.5 {
                self.detection_meter = 0.0;
                return;
            }
            // Unstealthed Ebon Hawk is detected by enemy long-range radar at ~760m on tight story maps
            // (~1,080m on huge multi-wave maps), or 380m inside an Ion Cloud.
            let base_r = match self.mission {
                StarfighterMission::TelosExchangeAmbush | StarfighterMission::OnderonBlockade => 760.0,
                _ => 1080.0,
            };
            let detect_r = if self.in_cloud_cover { 380.0 } else { base_r };
            if nearest < detect_r {
                let rate = if nearest < detect_r * 0.68 { 1.6 } else { 0.65 };
                self.detection_meter = (self.detection_meter + dt * rate).min(1.0);
                if self.detection_meter >= 1.0 {
                    self.player_detected = true;
                    self.say(
                        "ATTON",
                        "WE'RE ON THEIR SCOPES -- HOSTILE SQUADRONS BREAKING PATROL TO INTERCEPT!",
                        [1.0, 0.68, 0.24],
                        3.6,
                    );
                }
            } else {
                self.detection_meter = (self.detection_meter - dt * 0.35).max(0.0);
            }
        }
    }

    /// True when the Unknown Regions Centurion Dreadnought's Phase-1 outer screen shields lock out
    /// direct warship attacks until the 3 Resonance Obelisks are shattered or outer picket waves fall!
    pub fn capital_phase_locked(&self) -> bool {
        self.mission == StarfighterMission::UnknownRegionsVanguard
            && self.boss_phase <= 1
            && self.mission_obj.obelisks_shattered < 3
    }

    /// T3-M4 Automated Cargo-Rack Munitions Resupply between waves (keeps 5-20 min multi-wave sorties fun!).
    fn resupply_wave_ordnance(&mut self) {
        use tsl_sim::phase_d::{
            MAX_CLUSTER_PODS, MAX_CONCUSSION_MISSILES, MAX_COUNTERMEASURE_FLARES, MAX_ION_BURSTS,
            MAX_PROTON_TORPEDOES, MAX_QAAM_MISSILES,
        };
        self.loadout.concussion = (self.loadout.concussion + 10).min(MAX_CONCUSSION_MISSILES);
        self.loadout.proton_torps = (self.loadout.proton_torps + 3).min(MAX_PROTON_TORPEDOES);
        self.loadout.cluster_pods = (self.loadout.cluster_pods + 4).min(MAX_CLUSTER_PODS);
        self.loadout.flares = (self.loadout.flares + 2).min(MAX_COUNTERMEASURE_FLARES);
        if self.loadout.has_qaam() {
            self.loadout.qaam_missiles = (self.loadout.qaam_missiles + 3).min(MAX_QAAM_MISSILES);
        }
        if self.loadout.has_ion_pulse() {
            self.loadout.ion_bursts = (self.loadout.ion_bursts + 2).min(MAX_ION_BURSTS);
        }
    }

    /// Spawns the next escalating reinforcement wave (and drives the 4-Phase Unknown Regions Boss Siege!).
    fn spawn_reinforcement_wave(&mut self) {
        self.wave_index = (self.wave_index + 1).min(self.total_waves);
        self.resupply_wave_ordnance();
        let w = self.wave_index;
        let anchor = if !self.capital.destroyed && self.capital.iff == ShipIff::Hostile {
            self.capital.pos
        } else {
            self.player_pos + self.forward() * 1150.0
        };

        // Determine wave composition, Named Ace arrival, and Escort Frigate spawns!
        let is_boss = self.mission == StarfighterMission::UnknownRegionsVanguard;
        let is_final_wave = w == self.total_waves;
        let spawn_ace_now = if is_boss {
            w == 5 || w == 8
        } else {
            is_final_wave && !self.ace_killed
        };
        let count: usize = match self.mission {
            StarfighterMission::UnknownRegionsVanguard => match w {
                2 => 10,
                3 | 4 => 11,
                5 | 6 => 11,
                _ => 12,
            },
            StarfighterMission::RepublicConvoyEscort | StarfighterMission::ExchangeShadowFleet => 10,
            _ => 9,
        };

        for k in 0..count {
            let id = self.enemies.len();
            let a = (k as f32 / count as f32) * TAU + (w as f32) * 0.7;
            let flank_r = 460.0 + (k % 3) as f32 * 135.0;
            let spawn_pos = anchor + Vec3::new(a.cos() * flank_r, ((k % 5) as f32 - 2.0) * 85.0, a.sin() * flank_r * 0.65);
            let is_named_ace = spawn_ace_now && k == 0;
            let class = match self.mission {
                StarfighterMission::DxunMandalorianRaid => {
                    if is_named_ace {
                        EnemyClass::MandoBasilisk
                    } else if k % 3 == 2 {
                        EnemyClass::MandoBasilisk
                    } else {
                        EnemyClass::MandoDavaab
                    }
                }
                StarfighterMission::NalHuttaYachtHeist => {
                    if is_named_ace {
                        EnemyClass::HuttFighter
                    } else if k % 3 == 2 {
                        EnemyClass::HeavyGunship
                    } else {
                        EnemyClass::HuttFighter
                    }
                }
                StarfighterMission::ExchangeShadowFleet => {
                    if is_named_ace {
                        EnemyClass::ExchangeFighter
                    } else if k % 3 == 2 {
                        EnemyClass::HeavyGunship
                    } else {
                        EnemyClass::ExchangeFighter
                    }
                }
                StarfighterMission::NarShaddaaConvoy => {
                    if is_named_ace {
                        EnemyClass::ExchangeFighter
                    } else if k % 3 == 2 {
                        EnemyClass::HeavyGunship
                    } else if k % 2 == 1 {
                        EnemyClass::HuttFighter
                    } else {
                        EnemyClass::ExchangeFighter
                    }
                }
                _ => {
                    if is_named_ace {
                        EnemyClass::SithAce
                    } else if k % 3 == 2 {
                        EnemyClass::HeavyGunship
                    } else {
                        EnemyClass::SithInterceptor
                    }
                }
            };
            let (callsign, max_hp, max_sh) = if is_named_ace {
                if is_boss && w == 8 {
                    ("DARTH KAELEN [ROYAL ACE]", 375.0, 235.0)
                } else {
                    (self.ace_name, if is_boss { 360.0 } else { 325.0 }, if is_boss { 220.0 } else { 185.0 })
                }
            } else {
                match class {
                    EnemyClass::MandoBasilisk => ("BASILISK WAR DROID", 230.0, 125.0),
                    EnemyClass::MandoDavaab => ("MANDO DAVAAB FIGHTER", 132.0, 56.0),
                    EnemyClass::HuttFighter => ("HUTT CARTEL FIGHTER", 126.0, 52.0),
                    EnemyClass::ExchangeFighter => ("EXCHANGE ENFORCER", 128.0, 54.0),
                    EnemyClass::HeavyGunship => ("ASSAULT GUNSHIP", 235.0, 128.0),
                    _ => ("SITH INTERCEPTOR", 126.0, 52.0),
                }
            };
            let to_p = (self.player_pos - spawn_pos).normalize_or_zero();
            let vel = to_p * 95.0;
            self.enemies.push(EnemyCraft {
                id,
                callsign,
                class,
                iff: ShipIff::Hostile,
                is_named_ace,
                fleeing: false,
                escaped: false,
                ace_flare_cd: 0.0,
                ace_taunt_done: false,
                attacked_by_player: false,
                crossfire_target: None,
                pos: spawn_pos,
                vel,
                orient: orient_along_stable(Quat::IDENTITY, vel, 0.0),
                hp: max_hp,
                max_hp,
                shield: max_sh,
                max_shield: max_sh,
                fire_cd: 0.8 + (k % 4) as f32 * 0.32,
                missile_cd: if is_named_ace { 5.0 } else { 8.5 + (k % 5) as f32 * 2.0 },
                phase: a,
                behavior: if is_named_ace { AiBehavior::AceLeadPursuit } else { AiBehavior::Intercept },
                behavior_timer: 3.0,
                flyby_cd: 0.0,
                smoke_timer: 0.0,
                alive: true,
                dying: false,
                dying_timer: 0.0,
                dying_spin: Vec3::ZERO,
                death_trail: Vec::new(),
                fire_emit_cd: 0.0,
            });
        }

        // Spawn heavy Escort Frigate / Assault Ship on mid/late fleet & boss waves!
        let spawn_frigate = (is_boss && matches!(w, 2 | 4 | 6))
            || (matches!(self.mission, StarfighterMission::RepublicConvoyEscort | StarfighterMission::ExchangeShadowFleet) && w == 3);
        if spawn_frigate {
            let fid = self.enemies.len();
            let fpos = anchor + Vec3::new(if w % 2 == 0 { -420.0 } else { 420.0 }, 55.0, 260.0);
            let fvel = (self.player_pos - fpos).normalize_or_zero() * 30.0;
            let (fname, fclass, fhp, fsh) = match self.mission {
                StarfighterMission::ExchangeShadowFleet => ("EXCHANGE STEALTH CORVETTE", EnemyClass::ExchangeYacht, 640.0, 320.0),
                _ => ("SITH ESCORT BLOCKADE RUNNER", EnemyClass::ForayBlockadeRunner, 660.0, 330.0),
            };
            self.enemies.push(EnemyCraft {
                id: fid,
                callsign: fname,
                class: fclass,
                iff: ShipIff::Hostile,
                is_named_ace: false,
                fleeing: false,
                escaped: false,
                ace_flare_cd: 0.0,
                ace_taunt_done: false,
                attacked_by_player: false,
                crossfire_target: None,
                pos: fpos,
                vel: fvel,
                orient: orient_along_stable(Quat::IDENTITY, fvel, 0.0),
                hp: fhp,
                max_hp: fhp,
                shield: fsh,
                max_shield: fsh,
                fire_cd: 0.9,
                missile_cd: 5.5,
                phase: w as f32,
                behavior: AiBehavior::OrbitalCrossfire,
                behavior_timer: 4.0,
                flyby_cd: 0.0,
                smoke_timer: 0.0,
                alive: true,
                dying: false,
                dying_timer: 0.0,
                dying_spin: Vec3::ZERO,
                death_trail: Vec::new(),
                fire_emit_cd: 0.0,
            });
        }

        // Boss Phase Transitions on Unknown Regions Centurion Dreadnought!
        if is_boss {
            let new_phase = match w {
                1 | 2 => 1,
                3 | 4 => 2,
                5 | 6 => 3,
                _ => 4,
            };
            if new_phase > self.boss_phase {
                self.boss_phase = new_phase;
                if new_phase == 3 && !self.mission_obj.repair_drones_spawned && !self.capital.destroyed {
                    self.spawn_boss_repair_drones();
                }
                if new_phase == 4 && !self.capital.destroyed {
                    // Emergency Phase 4 Overdrive Shield Surge + Ventral Hypermatter Reactor Core Exposure!
                    self.capital.shield = (self.capital.shield + 900.0).min(self.capital.max_shield);
                    self.expose_boss_reactor_core();
                }
            }
            let msg = match (self.boss_phase, w) {
                (1, 2) => "WAVE 2/8 -- SITH ESCORT FRIGATE & INTERCEPTORS! SHATTER THE 3 RESONANCE OBELISKS OR OUTER PICKET TO DROP PHASE LOCK!",
                (2, 3) => "BOSS PHASE 2/4 -- PHASE LOCK DOWN! WATCH FOR SWEEPING AXIAL PROTON BEAMS & STRIP SHIELD GEN + TURBOLASERS!",
                (2, 4) => "WAVE 4/8 -- HEAVY SITH ASSAULT GUNSHIPS & FRIGATE FLANKING THE DREADNOUGHT! EVADE AXIAL PROTON BEAMS!",
                (3, 5) => "BOSS PHASE 3/4 -- HANGARS OPEN! LORD MALAKOR [ACE] & 4 SITH REPAIR DRONES LAUNCHING -- DESTROY DRONES TO STOP HULL REPAIR!",
                (3, 6) => "WAVE 6/8 -- SECOND HANGAR SCRAMBLE + SITH FRIGATE INBOUND! CLEAR REPAIR DRONES AND POP FLARES!",
                (4, 7) => "BOSS PHASE 4/4 -- VENTRAL TRENCH CRACKED! HYPERMATTER REACTOR CORE EXPOSED (2X TORP/ION DMG) -- SHATTER HER CORE!",
                _ => "FINAL WAVE 8/8 -- DARTH KAELEN [ROYAL ACE] & DESPERATE ESCORT WING! DESTROY THE EXPOSED HYPERMATTER CORE!",
            };
            self.say("ATTON", msg, [1.0, 0.56, 0.22], 6.4);
        } else {
            self.say(
                "ATTON",
                format!(
                    "HYPERSPACE REVERSION -- HOSTILE WAVE {}/{} INBOUND! T3-M4 LOADED FRESH WARHEADS FROM CARGO HOLD!",
                    self.wave_index, self.total_waves
                ),
                [1.0, 0.72, 0.24],
                5.2,
            );
        }
        self.log_event(
            "WAVE",
            format!("wave={}/{} boss_phase={}/{} hostiles={}", self.wave_index, self.total_waves, self.boss_phase, self.total_boss_phases, self.alive_hostile_fighters_count()),
        );
        if self.live_audio {
            play_space_sfx("mgs_godsthrst", 112);
        }
    }

    /// Drives multi-wave reinforcement spawns between engagements.
    fn step_wave_director(&mut self, dt: f32) {
        if self.total_waves <= 1 || self.wave_index >= self.total_waves {
            return;
        }
        // Trigger next wave when current hostile fighters/frigates are cleared (or <= 1 straggler on huge waves)
        let alive_now = self.alive_hostile_fighters_count();
        if alive_now == 0 {
            if self.wave_spawn_delay <= 0.0 {
                self.wave_spawn_delay = 2.8;
            } else {
                self.wave_spawn_delay -= dt;
                if self.wave_spawn_delay <= 0.0 {
                    self.spawn_reinforcement_wave();
                }
            }
        }
    }

    fn all_alive_targets(&self) -> Vec<(TargetId, Vec3, Vec3)> {
        let mut list = Vec::new();
        for (i, e) in self.enemies.iter().enumerate() {
            if e.alive {
                list.push((TargetId::Fighter(i), e.pos, e.vel));
            }
        }
        if !self.capital.destroyed {
            for (i, s) in self.capital.subsystems.iter().enumerate() {
                if s.alive {
                    list.push((TargetId::Subsystem(i), self.capital.subsystem_world_pos(i), Vec3::ZERO));
                }
            }
        }
        for (fi, f) in self.supply_frigates.iter().enumerate() {
            if f.destroyed || f.escaped {
                continue;
            }
            for (hi, h) in f.hardpoints.iter().enumerate() {
                if h.alive {
                    list.push((TargetId::FrigateHardpoint(fi, hi), f.hardpoint_world_pos(hi), f.vel));
                }
            }
            // Expose the frigate's hull target (YELLOW [DS]) so Dark Side players can target & blow up cargo ships!
            list.push((TargetId::FrigateHull(fi), f.pos, f.vel));
        }
        for (ni, n) in self.mission_obj.nodes.iter().enumerate() {
            if n.alive {
                list.push((TargetId::MissionNode(ni), n.pos, n.vel));
            }
        }
        list
    }

    /// Evaluates whether a target position lies in clear forward line of sight (inside the forward
    /// ~65 deg view cone and not occluded behind a massive asteroid), returning `(in_los, dist_m, dot)`.
    fn target_los_info(&self, pos: Vec3) -> (bool, f32, f32) {
        let to_t = pos - self.player_pos;
        let dist = to_t.length().max(1.0);
        let dir = to_t / dist;
        let dot = dir.dot(self.forward());
        if dot < 0.42 {
            return (false, dist, dot);
        }
        for &(apos, rad, _) in &self.asteroids {
            let rel = apos - self.player_pos;
            let t_proj = rel.dot(dir);
            if t_proj > rad && t_proj < dist - rad {
                let perp_sq = (rel - dir * t_proj).length_squared();
                let occ_r = rad * 0.85;
                if perp_sq < occ_r * occ_r {
                    return (false, dist, dot);
                }
            }
        }
        (true, dist, dot)
    }

    /// Priority key for strict Line-of-Sight Nearest-to-Furthest targeting:
    /// - Tier 0: Hostile IN forward line of sight, nearest -> furthest
    /// - Tier 1: Hostile OUT of line of sight, nearest -> furthest
    /// - Tier 2: Neutral IN forward line of sight, nearest -> furthest
    /// - Tier 3: Neutral OUT of line of sight, nearest -> furthest
    fn target_sort_key(&self, tid: TargetId, pos: Vec3) -> (u8, f32, bool, f32) {
        let (in_los, dist, dot) = self.target_los_info(pos);
        let is_hostile = self.target_iff(tid) == ShipIff::Hostile;
        let tier = match (is_hostile, in_los) {
            (true, true) => 0,
            (true, false) => 1,
            (false, true) => 2,
            (false, false) => 3,
        };
        (tier, dist, in_los, dot)
    }

    fn cycle_target(&mut self) {
        // Strict Line-of-Sight Nearest-to-Furthest Snapshot-Ring Target Cycling:
        // - Fresh tap (>1.8s since last tap, or empty/invalid ring): rebuilds a fresh ring strictly
        //   ordered by (Hostile-in-LOS nearest->furthest, Hostile-out-of-LOS nearest->furthest,
        //   Neutral-in-LOS nearest->furthest, Neutral-out-of-LOS nearest->furthest).
        //   If currently locked outside Tier 0 while Tier 0 exists, snaps directly to index 0
        //   (the nearest enemy in forward line of sight)!
        // - Rapid taps (<=1.8s): walk strictly 0 -> 1 -> 2 -> ... through the frozen LOS nearest->furthest
        //   snapshot so pitching/turning never reshuffles or drops targets!
        let cur_in_snapshot = self
            .locked_target
            .is_some_and(|cur| self.target_cycle_snapshot.contains(&cur));
        let fresh_snapshot = self.target_cycle_age > 1.8 || self.target_cycle_snapshot.is_empty() || !cur_in_snapshot;
        let mut snap_has_los_hostile = false;
        let mut cur_is_los_hostile = false;
        if fresh_snapshot {
            let mut cands: Vec<(TargetId, u8, f32)> = self
                .all_alive_targets()
                .into_iter()
                .filter(|(tid, _, _)| self.target_iff(*tid) != ShipIff::Friendly)
                .map(|(tid, pos, _)| {
                    let (tier, dist, _, _) = self.target_sort_key(tid, pos);
                    if tier == 0 {
                        snap_has_los_hostile = true;
                        if self.locked_target == Some(tid) {
                            cur_is_los_hostile = true;
                        }
                    }
                    (tid, tier, dist)
                })
                .collect();
            cands.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)));
            self.target_cycle_snapshot = cands.into_iter().map(|(tid, _, _)| tid).collect();
        }
        let snapshot: Vec<TargetId> = self
            .target_cycle_snapshot
            .iter()
            .copied()
            .filter(|&tid| self.target_pos_vel(tid).is_some() && self.target_iff(tid) != ShipIff::Friendly)
            .collect();
        self.target_cycle_snapshot = snapshot;
        if self.target_cycle_snapshot.is_empty() {
            self.locked_target = None;
            return;
        }
        let next_idx = if fresh_snapshot && snap_has_los_hostile && !cur_is_los_hostile {
            0
        } else {
            self.locked_target
                .and_then(|cur| self.target_cycle_snapshot.iter().position(|&t| t == cur))
                .map_or(0, |i| (i + 1) % self.target_cycle_snapshot.len())
        };
        let picked = self.target_cycle_snapshot[next_idx];
        self.locked_target = Some(picked);
        self.target_cycle_age = 0.0;
        self.lock_progress = 0.0;
        self.turret_track_lock = 0.0;
        if let Some((pos, _, label, _, _)) = self.target_pos_vel(picked) {
            let (in_los, dist, dot) = self.target_los_info(pos);
            let iff = self.target_iff(picked);
            self.log_event(
                "TARGET",
                format!("picked={picked:?} label=\"{label}\" iff={iff:?} dist_m={dist:.0} in_los={in_los} dot={dot:.2}"),
            );
        }
        if self.live_audio {
            play_space_sfx("as_el_cnsbeep_01", 86);
        }
    }

    fn ensure_valid_target(&mut self) {
        if self
            .locked_target
            .is_some_and(|tid| self.target_pos_vel(tid).is_some())
        {
            return;
        }
        self.locked_target = None;
        let best_hostile = self
            .all_alive_targets()
            .into_iter()
            .filter(|(tid, _, _)| self.target_iff(*tid) == ShipIff::Hostile)
            .min_by(|(ta, pa, _), (tb, pb, _)| {
                let (ka, da, _, _) = self.target_sort_key(*ta, *pa);
                let (kb, db, _, _) = self.target_sort_key(*tb, *pb);
                ka.cmp(&kb).then_with(|| da.total_cmp(&db))
            })
            .map(|(tid, _, _)| tid);
        if best_hostile.is_some() {
            self.locked_target = best_hostile;
            self.lock_progress = 0.0;
            self.turret_track_lock = 0.0;
        } else {
            self.cycle_target();
        }
    }

    fn is_in_any_cloud(&self, p: Vec3) -> bool {
        self.clouds
            .iter()
            .any(|c| p.distance_squared(c.pos) <= c.radius * c.radius)
    }

    fn launch_player_ordnance(&mut self) {
        let prev_missiles = self.missiles.len();
        let prev_pending = self.pending_cluster.len();
        let ambush_mult = if self.stealth_active || self.ambush_strike_ready { 1.45 } else { 1.0 };
        let fwd = self.forward();
        let right = self.right();
        let up = self.up();
        let fwd_spd = self.player_vel.dot(fwd).max(0.0);
        let pvel = self.player_vel;
        let launch_vel = |impulse: f32| pvel * 0.35 + fwd * (fwd_spd * 0.65 + impulse);
        match self.active_ordnance {
            OrdnanceKind::Concussion => {
                if self.loadout.concussion == 0 {
                    if self.live_audio {
                        play_space_sfx("as_el_cnsbeep_06", 92);
                    }
                    self.say("T3-M4", "BWOOP-BRRZT! [CM-3 CONCUSSION BAY EMPTY -- RESTOCK AFTER SORTIE!]", [1.0, 0.38, 0.28], 3.0);
                    return;
                }
                let tube = if self.concussion_tube_cd[0] <= 0.0 {
                    Some(0)
                } else if self.concussion_tube_cd[1] <= 0.0 {
                    Some(1)
                } else {
                    None
                };
                let Some(ti) = tube else { return };
                self.trigger_onderon_chaos();
                self.loadout.concussion -= 1;
                self.concussion_tube_cd[ti] = 2.4;
                let side = if ti == 0 { -2.8 } else { 2.8 };
                let target = (self.lock_progress >= 0.99).then_some(self.locked_target).flatten();
                self.missiles.push(GuidedMissile {
                    pos: self.player_pos + right * side - up * 1.1 + fwd * 3.0,
                    vel: launch_vel(185.0),
                    ttl: 7.4,
                    age: 0.0,
                    from_player: true,
                    from_neutral: false,
                    kind: OrdnanceKind::Concussion,
                    target,
                    target_player: false,
                    decoyed: false,
                    was_close_threat: false,
                    speed: 445.0,
                    max_turn_accel: 540.0, // Agile Ace Combat dogfight seeker (~71 deg/s turn authority!)
                    damage: CM3_MISSILE_DAMAGE * ambush_mult, // 2 regular CM-3 missiles = 190 dmg -> downs standard fighters (170-188 EHP)!
                    splash_radius: 15.0,
                    trail: Vec::with_capacity(28),
                });
                self.trigger_rumble(0.42, 0.58, 130);
                if self.live_audio {
                    play_space_sfx("as_ot_shipatk_02", 112);
                }
                if target.is_some() {
                    self.say("ATTON", "FOX TWO! CM-3 CONCUSSION LOCKED AND AWAY!", [1.0, 0.84, 0.30], 2.2);
                } else {
                    self.say("ATTON", "DUMBFIRE! CM-3 LAUNCHED WITHOUT SEEKER LOCK!", [1.0, 0.62, 0.24], 2.2);
                }
            }
            OrdnanceKind::ProtonTorpedo => {
                if self.loadout.proton_torps == 0 || self.spw_cd > 0.0 {
                    if self.loadout.proton_torps == 0 && self.live_audio {
                        play_space_sfx("as_el_cnsbeep_06", 92);
                    }
                    return;
                }
                self.trigger_onderon_chaos();
                self.loadout.proton_torps -= 1;
                self.spw_cd = 2.8;
                let target = (self.lock_progress >= 0.99).then_some(self.locked_target).flatten();
                self.missiles.push(GuidedMissile {
                    pos: self.player_pos - up * 1.4 + fwd * 4.2,
                    vel: launch_vel(160.0),
                    ttl: 10.0,
                    age: 0.0,
                    from_player: true,
                    from_neutral: false,
                    kind: OrdnanceKind::ProtonTorpedo,
                    target,
                    target_player: false,
                    decoyed: false,
                    was_close_threat: false,
                    speed: 385.0,
                    max_turn_accel: 360.0, // Heavy guided torpedo (~55 deg/s turn authority + huge blast!)
                    damage: 285.0 * ambush_mult,
                    splash_radius: 36.0,
                    trail: Vec::with_capacity(34),
                });
                self.shake_trauma = (self.shake_trauma + 0.25).min(1.0);
                self.trigger_rumble(0.75, 0.45, 220);
                if self.live_audio {
                    play_space_sfx("cs_orbitallaser", 116);
                }
                if target.is_some() {
                    self.say("BAO-DUR", "PROTON TORPEDO LOCKED AND AWAY -- BRACE FOR SHIELD IMPACT!", [0.36, 0.92, 1.0], 2.6);
                } else {
                    self.say("BAO-DUR", "TORPEDO DUMBFIRE -- GRAVITIC LOCK WAS INCOMPLETE!", [1.0, 0.62, 0.24], 2.4);
                }
            }
            OrdnanceKind::ClusterConcussion => {
                if self.loadout.cluster_pods == 0 || self.spw_cd > 0.0 {
                    if self.loadout.cluster_pods == 0 && self.live_audio {
                        play_space_sfx("as_el_cnsbeep_06", 92);
                    }
                    return;
                }
                // Only fully-locked targets receive guided seeker tracks; firing early launches 1 dumbfire!
                let locked_multi: Vec<Option<TargetId>> = self
                    .multi_lock_progress
                    .iter()
                    .filter(|(_, p)| *p >= 0.99)
                    .map(|(tid, _)| Some(*tid))
                    .collect();
                let targets: Vec<Option<TargetId>> = if !locked_multi.is_empty() {
                    locked_multi
                } else {
                    vec![None]
                };
                let salvo_n = targets.len().min(4).min(self.loadout.cluster_pods as usize);
                if salvo_n == 0 {
                    return;
                }
                self.trigger_onderon_chaos();
                self.loadout.cluster_pods -= salvo_n as u8;
                self.spw_cd = 3.2;
                let sides = [-3.6f32, 3.6, -2.0, 2.0];
                for k in 0..salvo_n {
                    self.pending_cluster.push(PendingClusterShot {
                        delay: (k as f32) * 0.09,
                        target: targets[k],
                        side: sides[k % 4],
                    });
                }
                self.trigger_rumble(0.55, 0.65, 180);
                if self.live_audio {
                    play_space_sfx("mgs_godsthrst", 114);
                }
                if targets[0].is_some() {
                    if self.live_audio && self.loadout.hk47_assembled {
                        crate::space_voice::play_hk47(crate::space_voice::Hk47Cue::ClusterSalvo);
                    }
                    self.say(
                        "ATTON",
                        format!("S-4 QUAD-LOCK SALVO! {salvo_n} CONCUSSION BIRDS LOCKED ON!"),
                        [1.0, 0.72, 0.24],
                        2.6,
                    );
                } else {
                    self.say("ATTON", "S-4 POD FIRED UNGUIDED -- HOLD TARGETS IN CONE FOR LOCK!", [1.0, 0.62, 0.24], 2.4);
                }
            }
            OrdnanceKind::Qaam => {
                if self.loadout.qaam_missiles == 0 || self.spw_cd > 0.0 {
                    if self.loadout.qaam_missiles == 0 && self.live_audio {
                        play_space_sfx("as_el_cnsbeep_06", 92);
                    }
                    return;
                }
                self.trigger_onderon_chaos();
                self.loadout.qaam_missiles -= 1;
                self.spw_cd = 1.9;
                let target = (self.lock_progress >= 0.99).then_some(self.locked_target).flatten();
                self.missiles.push(GuidedMissile {
                    pos: self.player_pos + right * 2.4 - up * 1.0 + fwd * 3.0,
                    vel: launch_vel(210.0),
                    ttl: 9.2,
                    age: 0.0,
                    from_player: true,
                    from_neutral: false,
                    kind: OrdnanceKind::Qaam,
                    target,
                    target_player: false,
                    decoyed: false,
                    was_close_threat: false,
                    speed: 495.0,
                    max_turn_accel: 1250.0, // Extreme AC8 QAAM high-G loop-back agility (~148 deg/s)!
                    damage: 145.0 * ambush_mult,
                    splash_radius: 18.0,
                    trail: Vec::with_capacity(36),
                });
                self.trigger_rumble(0.48, 0.62, 150);
                if self.live_audio {
                    play_space_sfx("as_ot_shipatk_02", 116);
                }
                if target.is_some() {
                    self.say("ATTON", "FOX TWO! QAAM HIGH-AGILITY SEEKER ON THEIR TAIL!", [1.0, 0.45, 0.85], 2.2);
                }
            }
            OrdnanceKind::IonPulse => {
                if self.loadout.ion_bursts == 0 || self.spw_cd > 0.0 {
                    if self.loadout.ion_bursts == 0 && self.live_audio {
                        play_space_sfx("as_el_cnsbeep_06", 92);
                    }
                    return;
                }
                self.trigger_onderon_chaos();
                self.loadout.ion_bursts -= 1;
                self.spw_cd = 2.1;
                let target = (self.lock_progress >= 0.99).then_some(self.locked_target).flatten();
                self.missiles.push(GuidedMissile {
                    pos: self.player_pos + fwd * 4.8 - up * 0.4,
                    vel: launch_vel(340.0),
                    ttl: 5.8,
                    age: 0.0,
                    from_player: true,
                    from_neutral: false,
                    kind: OrdnanceKind::IonPulse,
                    target,
                    target_player: false,
                    decoyed: false,
                    was_close_threat: false,
                    speed: 565.0,
                    max_turn_accel: 640.0,
                    damage: 135.0 * ambush_mult,
                    splash_radius: 30.0,
                    trail: Vec::with_capacity(28),
                });
                self.shake_trauma = (self.shake_trauma + 0.22).min(1.0);
                self.trigger_rumble(0.65, 0.55, 190);
                if self.live_audio {
                    play_space_sfx("cs_orbitallaser", 116);
                }
                self.say("BAO-DUR", "HEAVY ION PULSE AWAY -- SHREDDING THEIR DEFLECTORS!", [0.28, 0.94, 1.0], 2.2);
            }
        }
        if self.missiles.len() > prev_missiles || self.pending_cluster.len() > prev_pending {
            if self.stealth_active {
                self.stealth_ambush_timer = 2.4;
                self.ambush_strike_ready = false;
                self.break_stealth(
                    true,
                    "AMBUSH SALVO AWAY! STEALTH BLOWN -- EVADE WHILE DEFLECTORS SPOOL BACK UP!",
                );
            } else {
                self.player_detected = true;
                self.detection_meter = 1.0;
            }
            let launched = self.missiles.len().saturating_sub(prev_missiles)
                + self.pending_cluster.len().saturating_sub(prev_pending);
            let locked = self.lock_progress >= 0.99;
            self.log_event(
                "LAUNCH",
                format!(
                    "kind={:?} count={} locked={} target={:?} ammo_left(cm3={} pt={} cl={} qaam={} ion={})",
                    self.active_ordnance,
                    launched,
                    locked,
                    self.locked_target,
                    self.loadout.concussion,
                    self.loadout.proton_torps,
                    self.loadout.cluster_pods,
                    self.loadout.qaam_missiles,
                    self.loadout.ion_bursts,
                ),
            );
        }
    }

    /// Advances dying fighter corkscrew spirals and capital-ship cascading detonations
    /// (shared between active combat, `Outro` fly-out, and `Debrief` so kills never freeze).
    fn step_dying_ships_and_capital(&mut self, dt: f32) {
        let mut final_detonations: Vec<(Vec3, Vec3, f32, usize, [f32; 3])> = Vec::new();
        for idx in 0..self.enemies.len() {
            if !self.enemies[idx].dying {
                continue;
            }
            let e = &mut self.enemies[idx];
            e.dying_timer -= dt;
            e.fire_emit_cd -= dt;
            let dq = Quat::from_euler(
                glam::EulerRot::YXZ,
                e.dying_spin.y * dt,
                e.dying_spin.x * dt,
                e.dying_spin.z * dt,
            );
            e.orient = (e.orient * dq).normalize();
            let side_push = (e.orient * Vec3::X) * 42.0 + (e.orient * Vec3::Y) * 24.0;
            e.vel = (e.vel * (1.0 - 0.14 * dt) + side_push * dt).clamp_length_max(165.0);
            e.pos += e.vel * dt;
            e.death_trail.push((e.pos, 1.0));
            for p in &mut e.death_trail {
                p.1 = (p.1 - dt * 0.72).max(0.0);
            }
            if e.death_trail.len() > 34 {
                e.death_trail.remove(0);
            }
            if e.fire_emit_cd <= 0.0 {
                e.fire_emit_cd = 0.045;
                let r_base = e.class.collision_radius();
                let jitter = Vec3::new(
                    (e.phase * 17.3 + e.dying_timer * 21.0).sin(),
                    (e.phase * 11.7 + e.dying_timer * 15.0).cos(),
                    (e.phase * 23.1 - e.dying_timer * 18.0).sin(),
                );
                self.fire_puffs.push(FireSmokePuff {
                    pos: e.pos + jitter * (r_base * 0.28),
                    vel: e.vel * 0.14 + jitter * 9.0,
                    age: 0.0,
                    max_age: 0.95,
                    radius: (r_base * 0.52).clamp(2.8, 12.0),
                    color: [1.55, 0.56, 0.12],
                    dark_smoke: false,
                });
            }
            e.phase += dt * 4.5;
            if e.dying_timer <= 0.0 {
                e.dying = false;
                let is_big = e.class.collision_radius() >= 9.5;
                let rad = if is_big { 36.0 } else { 22.0 };
                let chunks = if is_big { 16 } else { 11 };
                let col = if e.is_named_ace { [1.0, 0.42, 0.18] } else { [1.0, 0.54, 0.14] };
                final_detonations.push((e.pos, e.vel, rad, chunks, col));
            }
        }
        if self.capital.dying {
            self.capital.dying_timer -= dt;
            self.capital.dying_blast_cd -= dt;
            self.capital.dying_roll += dt * 0.24;
            self.capital.orient = (self.capital.orient * Quat::from_rotation_z(dt * 0.22)).normalize();
            if self.capital.dying_blast_cd <= 0.0 {
                self.capital.dying_blast_cd = 0.26;
                let t = self.elapsed * 7.3;
                let local_off = Vec3::new(
                    (t * 2.1).sin() * self.capital.width * 0.34,
                    (t * 3.3).cos() * self.capital.height * 0.30,
                    (t * 1.7).sin() * self.capital.length * 0.38,
                );
                let bpos = self.capital.pos + self.capital.orient * local_off;
                final_detonations.push((bpos, Vec3::ZERO, 34.0, 6, [1.0, 0.56, 0.16]));
            }
            if self.capital.dying_timer <= 0.0 {
                self.capital.dying = false;
                final_detonations.push((self.capital.pos, Vec3::ZERO, 96.0, 26, [0.48, 0.92, 1.0]));
            }
        }
        for (dpos, dvel, drad, dchunks, dcol) in final_detonations {
            self.spawn_explosion_and_debris(dpos, dvel, drad, dchunks, dcol);
            if self.live_audio {
                play_space_sfx("cs_conduitexpl", 116);
            }
        }
    }

    fn safe_lerp_cam_up(&mut self, target_up: Vec3, alpha: f32) {
        let tgt = if target_up.length_squared() > 1e-4 {
            target_up.normalize()
        } else {
            Vec3::Y
        };
        let blended = self.cam_up.lerp(tgt, alpha).normalize_or_zero();
        self.cam_up = if blended.length_squared() > 1e-4 { blended } else { tgt };
    }

    pub fn step(&mut self, dt: f32, keys: &HashSet<KeyCode>, lmb: bool, rmb: bool) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.05) } else { 0.0 };
        let prev_keys = self.prev_keys.clone();
        let just_pressed = |k: KeyCode| keys.contains(&k) && !prev_keys.contains(&k);
        let rmb_just = rmb && !self.prev_rmb;

        if let Some((_, ref mut t)) = self.restock_banner {
            *t -= dt;
            if *t <= 0.0 {
                self.restock_banner = None;
            }
        }
        if let Some((_, ref mut t)) = self.dark_side_banner {
            *t -= dt;
            if *t <= 0.0 {
                self.dark_side_banner = None;
            }
        }
        if let Some((_, ref mut t)) = self.loot_banner {
            *t -= dt;
            if *t <= 0.0 {
                self.loot_banner = None;
            }
        }
        if let Some((_, ref mut t)) = self.ace_loot_banner {
            *t -= dt;
            if *t <= 0.0 {
                self.ace_loot_banner = None;
            }
        }
        self.evade_banner_timer = (self.evade_banner_timer - dt).max(0.0);
        self.onderon_chaos_banner_timer = (self.onderon_chaos_banner_timer - dt).max(0.0);
        self.target_cycle_age = (self.target_cycle_age + dt).min(99.0);

        // Consume one-shot controller edge pulses for this frame while preserving continuous analog state!
        let pad = self.pad_input;
        self.pad_input.launch_spw = false;
        self.pad_input.switch_weapon = false;
        self.pad_input.deploy_flares = false;
        self.pad_input.switch_target = false;
        self.pad_input.toggle_fa = false;
        self.pad_input.switch_cam = false;
        self.pad_input.cycle_radar = false;
        self.pad_input.turret_focus = false;
        self.pad_input.turret_pd = false;
        self.pad_input.wing_attack = false;
        self.pad_input.wing_cover = false;
        self.pad_input.force_reflex = false;
        self.pad_input.force_shield = false;
        self.pad_input.force_shockwave = false;

        // Pause overlay: freeze flight simulation cleanly without exiting or losing sortie progress!
        if self.paused && self.phase == CombatPhase::Active {
            if self.live_audio {
                set_space_loop(SPC_CH_ENGINE, Some("mgs_engine_03l"), 32, 0.75);
                set_space_loop(SPC_CH_BOOST, None, 0, 1.0);
                set_space_loop(SPC_CH_ALERT, None, 0, 1.0);
                set_space_loop(SPC_CH_LOCK, None, 0, 1.0);
            }
            self.prev_keys = keys.clone();
            self.prev_rmb = rmb;
            return;
        }

        // Smooth Ace Combat-style live 3D cinematic fly-out (`CombatPhase::Outro`)!
        // Explosions, shockwaves, and burning wreckage finish unfolding in slow-mo while the Ebon Hawk
        // automatically banks onto a heroic escape/approach vector toward Dxun's emerald horizon.
        if self.phase == CombatPhase::Outro {
            self.elapsed += dt;
            self.outro_timer += dt;
            let slow_scale = if self.outro_timer < 0.85 {
                0.42 + (self.outro_timer / 0.85) * 0.58
            } else {
                1.0
            };
            let sim_dt = dt * slow_scale;

            // Target escape/approach vector: on Onderon, gracefully bank straight toward Dxun moon!
            let aim_dir = if let Some((esc_pos, _)) = self.dxun_escape_zone {
                let to_dxun = esc_pos - self.player_pos;
                if to_dxun.length_squared() > 400.0 {
                    to_dxun.normalize()
                } else {
                    Vec3::new(0.42, 0.24, -0.87).normalize()
                }
            } else {
                (self.forward() * 0.88 + Vec3::new(0.18, 0.16, -0.20)).normalize_or_zero()
            };
            let bank_roll = if self.won { -0.26 * (1.0 - (self.outro_timer / OUTRO_DURATION_S).min(1.0)) } else { 0.42 };
            self.player_orient = smooth_orient_along(self.player_orient, aim_dir, bank_roll, 2.2, dt);

            let cruise_spd = if self.won {
                (self.loadout.afterburner_speed_mps() * 0.78).max(240.0)
            } else {
                165.0
            };
            self.speed += (cruise_spd - self.speed) * (2.6 * dt).min(1.0);
            self.player_vel = self.forward() * self.speed;
            self.player_pos += self.player_vel * sim_dt;
            self.afterburner_active = self.won;
            self.throttle = if self.won { 1.0 } else { 0.45 };
            self.engine_burn = if self.won { 1.32 } else { 0.48 };
            self.rcs_pitch = 0.0;
            self.rcs_yaw = 0.0;
            self.rcs_roll = 0.0;
            self.rcs_brake = 0.0;

            // Keep live explosions, dying ship spirals, capital collapse, debris, shockwaves, and radio running!
            self.step_dying_ships_and_capital(sim_dt);
            self.step_projectiles_and_debris(sim_dt, sim_dt);
            self.step_rcs_puffs(sim_dt);
            if let Some(ref mut r) = self.radio {
                r.ttl -= dt;
                if r.ttl <= 0.0 {
                    self.radio = None;
                }
            }

            // Sweeping heroic 3/4 fly-out camera tracking the accelerating Ebon Hawk!
            let t_norm = (self.outro_timer / OUTRO_DURATION_S).clamp(0.0, 1.0);
            let fwd = self.forward();
            let right = self.right();
            let up = self.up();
            let sweep_side = 8.0 + t_norm * 16.0;
            let sweep_back = 21.0 + t_norm * 9.0;
            let sweep_up = 5.4 + t_norm * 2.4;
            let target_cam = self.player_pos - fwd * sweep_back + right * sweep_side + up * sweep_up;
            self.cam_pos = self.cam_pos.lerp(target_cam, (3.2 * dt).min(1.0));
            self.cam_look = self.cam_look.lerp(self.player_pos + fwd * 14.0, (5.5 * dt).min(1.0));
            let desired_up = Vec3::Y.lerp(up, 0.35).normalize_or_zero();
            self.safe_lerp_cam_up(if desired_up.length_squared() > 1e-4 { desired_up } else { up }, (3.0 * dt).min(1.0));
            self.cam_fov_deg += (68.0 - self.cam_fov_deg) * (3.0 * dt).min(1.0);

            if self.live_audio {
                set_space_loop(SPC_CH_ENGINE, Some("mgs_engine_03l"), 72, 1.18);
                if self.won {
                    set_space_loop(SPC_CH_BOOST, Some("mgs_thrustloop01"), 62, 1.06);
                } else {
                    set_space_loop(SPC_CH_BOOST, None, 0, 1.0);
                }
                set_space_loop(SPC_CH_ALERT, None, 0, 1.0);
                set_space_loop(SPC_CH_LOCK, None, 0, 1.0);
            }

            if self.outro_timer >= OUTRO_DURATION_S {
                self.phase = CombatPhase::Debrief;
                self.debrief_timer = 0.0;
            }
            self.prev_keys = keys.clone();
            self.prev_rmb = rmb;
            return;
        }

        // Cinema fade-to-black handoff (`CombatPhase::FadeOut`) straight into Dxun movie / Hawk deck!
        if self.phase == CombatPhase::FadeOut {
            self.elapsed += dt;
            self.fade_out_timer = (self.fade_out_timer + dt).min(FADE_OUT_DURATION_S + 0.05);
            let t = (self.fade_out_timer / FADE_OUT_DURATION_S).clamp(0.0, 1.0);
            // Ebon Hawk punches twin afterburners forward as the camera holds & cinema curtain closes!
            self.afterburner_active = true;
            self.engine_burn = 1.42;
            self.speed += ((self.loadout.afterburner_speed_mps() * 0.92).max(290.0) - self.speed) * (4.0 * dt).min(1.0);
            self.player_vel = self.forward() * self.speed;
            self.player_pos += self.player_vel * dt;
            self.step_projectiles_and_debris(dt, dt);
            self.cam_look = self.cam_look.lerp(self.player_pos + self.forward() * 16.0, (5.0 * dt).min(1.0));
            if self.live_audio {
                let vol = ((1.0 - t) * 58.0).round() as u8;
                if vol > 2 {
                    set_space_loop(SPC_CH_ENGINE, Some("mgs_engine_03l"), vol, 1.24);
                    set_space_loop(SPC_CH_BOOST, Some("mgs_thrustloop01"), (vol / 2).max(1), 1.12);
                } else {
                    set_space_loop(SPC_CH_ENGINE, None, 0, 1.0);
                    set_space_loop(SPC_CH_BOOST, None, 0, 1.0);
                }
                set_space_loop(SPC_CH_ALERT, None, 0, 1.0);
                set_space_loop(SPC_CH_LOCK, None, 0, 1.0);
            }
            self.prev_keys = keys.clone();
            self.prev_rmb = rmb;
            return;
        }

        // Debrief mode: smooth orbital camera around cruising Ebon Hawk + live credit restock keys!
        if self.phase == CombatPhase::Debrief {
            self.elapsed += dt;
            self.debrief_timer += dt;
            for k in [
                KeyCode::Digit1,
                KeyCode::Digit2,
                KeyCode::Digit3,
                KeyCode::Digit4,
                KeyCode::Digit5,
                KeyCode::Digit6,
                KeyCode::KeyR,
                KeyCode::KeyN,
            ] {
                if just_pressed(k) {
                    self.handle_debrief_key(k);
                }
            }
            if self.want_redeploy {
                self.prev_keys = keys.clone();
                self.prev_rmb = rmb;
                self.redeploy_with_current_loadout();
                return;
            }
            if let Some(ref mut r) = self.radio {
                r.ttl -= dt;
                if r.ttl <= 0.0 {
                    self.radio = None;
                }
            }
            // Gently cruise the Ebon Hawk through space behind the Debrief panel (never frozen dead!)
            self.speed += (92.0 - self.speed) * (2.0 * dt).min(1.0);
            self.player_vel = self.forward() * self.speed;
            self.player_pos += self.player_vel * dt;
            self.afterburner_active = false;
            self.engine_burn = 0.66;
            self.step_dying_ships_and_capital(dt);
            self.step_projectiles_and_debris(dt, dt);
            let orb_a = self.elapsed * 0.24;
            let fwd = self.forward();
            let up = self.up();
            let right = self.right();
            let target_cam = self.player_pos
                + (right * orb_a.sin() - fwd * orb_a.cos()) * 24.0
                + up * 7.5;
            self.cam_pos = self.cam_pos.lerp(target_cam, (3.0 * dt).min(1.0));
            self.cam_look = self.cam_look.lerp(self.player_pos, (5.0 * dt).min(1.0));
            self.safe_lerp_cam_up(up, (4.0 * dt).min(1.0));
            if self.live_audio {
                set_space_loop(SPC_CH_ENGINE, Some("mgs_engine_03l"), 42, 0.78);
                set_space_loop(SPC_CH_BOOST, None, 0, 1.0);
                set_space_loop(SPC_CH_ALERT, None, 0, 1.0);
                set_space_loop(SPC_CH_LOCK, None, 0, 1.0);
            }
            self.prev_keys = keys.clone();
            self.prev_rmb = rmb;
            return;
        }

        self.elapsed += dt;
        self.cursor_idle_s += dt;
        self.cockpit_cannon_flash = (self.cockpit_cannon_flash - dt * 5.8).max(0.0);
        if pad.turret_x.abs() > 0.16 || pad.turret_y.abs() > 0.16 {
            self.nudge_cursor_ndc(pad.turret_x * 1.45 * dt, -pad.turret_y * 1.45 * dt);
        }
        if self.cursor_idle_s > 2.2 {
            self.cursor_ndc.0 *= (1.0 - 3.2 * dt).max(0.0);
            self.cursor_ndc.1 *= (1.0 - 3.2 * dt).max(0.0);
        }

        // Edge-triggered Ace Combat 8 + Controller + Elite Dangerous FA-Off tactical toggles & orders
        if just_pressed(KeyCode::Tab) || pad.switch_target {
            self.cycle_target();
        }
        // Switch Weapon: [F] / Controller [X] (cycles through all unlocked AC8 weapons!)
        if just_pressed(KeyCode::KeyF) || pad.switch_weapon {
            self.active_ordnance = self.active_ordnance.next_unlocked(self.loadout);
            self.lock_progress = 0.0;
            self.multi_lock_progress.clear();
            let ord = self.active_ordnance;
            self.log_event("WEAPON", format!("switched_to={ord:?}"));
            if self.live_audio {
                play_space_sfx("as_el_cnsbeep_03", 92);
            }
        }
        if just_pressed(KeyCode::KeyV) || pad.switch_cam {
            self.camera_mode = self.camera_mode.next();
            if self.live_audio {
                play_space_sfx("as_el_cnsbeep_01", 84);
            }
        }
        // 3-Level Tactical Radar Zoom (`Select` / `View` on Razer Wolverine / Xbox, or `[M]` on Keyboard!)
        if just_pressed(KeyCode::KeyM) || pad.cycle_radar {
            self.radar_zoom = self.radar_zoom.next();
            if self.live_audio {
                play_space_sfx("as_el_cnsbeep_01", 84);
            }
        }
        // Flares: [C] / Controller [L3 + R3]
        if just_pressed(KeyCode::KeyC) || pad.deploy_flares {
            if self.deploy_flares() {
                self.log_event("FLARE", format!("flares_left={}", self.loadout.flares));
                self.trigger_rumble(0.35, 0.55, 160);
            }
        }
        if just_pressed(KeyCode::KeyZ) || pad.toggle_fa {
            self.toggle_flight_assist();
        }
        if just_pressed(KeyCode::F1) || pad.turret_focus {
            self.turret_order = TurretOrder::PlayerAndFocus;
            if self.loadout.hk47_assembled {
                self.say("BAO-DUR", "DORSAL & VENTRAL TURRETS TRACKING YOUR LOCKED TARGET!", [0.30, 0.94, 0.72], 2.8);
            } else {
                self.say("BAO-DUR", "DORSAL TURRET TRACKING YOUR LOCKED TARGET!", [0.30, 0.94, 0.72], 2.8);
            }
        }
        if just_pressed(KeyCode::F2) || pad.turret_pd {
            if !self.loadout.hk47_assembled {
                self.turret_order = TurretOrder::PlayerAndFocus;
                self.say(
                    "BAO-DUR",
                    "VENTRAL TURRET IS OFFLINE -- HK-47 IS STILL IN PIECES IN THE CARGO BAY.",
                    [0.98, 0.78, 0.28],
                    3.4,
                );
            } else if pad.turret_pd && self.turret_order == TurretOrder::PointDefense {
                self.turret_order = TurretOrder::PlayerAndFocus;
                self.say("BAO-DUR", "DORSAL & VENTRAL TURRETS BACK ON TARGET TRACK LOCK!", [0.30, 0.94, 0.72], 2.8);
            } else {
                self.turret_order = TurretOrder::PointDefense;
                self.say("HK-47", "STATEMENT: VENTRAL TURRET ON POINT-DEFENSE. MEATBAG MISSILES WILL BE VAPORIZED.", [1.0, 0.56, 0.24], 3.2);
            }
        }
        if just_pressed(KeyCode::F3) || pad.wing_attack {
            self.wingman_order = WingmanOrder::AttackTarget;
            self.say("ATTON", "COPY THAT -- ALL TURRETS CONCENTRATING FIRE ON PRIMARY TARGET!", [0.32, 0.88, 1.0], 2.8);
        }
        if just_pressed(KeyCode::F4) || pad.wing_cover {
            self.wingman_order = WingmanOrder::CoverPlayer;
            self.say("BAO-DUR", "SHIFTING DEFENSIVE TRACKING TO COVER OUR SIX!", [0.32, 0.88, 1.0], 2.8);
        }
        if just_pressed(KeyCode::F5) {
            self.control_mode = match self.control_mode {
                FlightControlMode::HybridAce => FlightControlMode::ExpertRoll,
                FlightControlMode::ExpertRoll => FlightControlMode::HybridAce,
            };
        }
        if just_pressed(KeyCode::Digit1) || pad.force_reflex {
            if self.trigger_force_reflex() {
                self.log_event("FORCE", format!("power=REFLEX force_left={:.0}", self.force));
            }
        }
        if just_pressed(KeyCode::Digit2) || pad.force_shield {
            if self.trigger_force_shield() {
                self.log_event("FORCE", format!("power=SHIELD force_left={:.0}", self.force));
            }
        }
        if just_pressed(KeyCode::Digit3) || pad.force_shockwave {
            if self.trigger_force_shockwave() {
                self.log_event("FORCE", format!("power=SHOCKWAVE force_left={:.0}", self.force));
            }
        }
        if self.is_telos_ambush() {
            if just_pressed(KeyCode::KeyJ) || just_pressed(KeyCode::F7) {
                let _ = self.trigger_light_side_flee();
            } else if just_pressed(KeyCode::KeyK) || just_pressed(KeyCode::F6) {
                let _ = self.trigger_undivided_board();
            }
        } else if (just_pressed(KeyCode::KeyK) || just_pressed(KeyCode::F6)) && self.can_trigger_optional_board() {
            let _ = self.trigger_optional_board();
        }
        if just_pressed(KeyCode::KeyB) {
            let _ = self.rebalance_shields();
        }
        // Smuggler Sensor-Masking Stealth Baffles (`[R]` or `[4]` on Keyboard / `D-Pad Down` when undetected on Controller!)
        if just_pressed(KeyCode::KeyR) || just_pressed(KeyCode::Digit4) || pad.toggle_stealth {
            let _ = self.toggle_stealth();
        }
        self.track_cam_held = keys.contains(&KeyCode::KeyT) || pad.track_cam;

        // Timers & regen
        self.reflex_timer = (self.reflex_timer - dt).max(0.0);
        self.shield_boost_timer = (self.shield_boost_timer - dt).max(0.0);
        self.fa_reengage_timer = (self.fa_reengage_timer - dt).max(0.0);
        self.shake_trauma = (self.shake_trauma - dt * 1.9).max(0.0);
        self.shield_hit_flash = (self.shield_hit_flash - dt * 2.6).max(0.0);
        for qf in &mut self.shield_quad_flash {
            *qf = (*qf - dt * 2.4).max(0.0);
        }
        self.gun_hit_marker = (self.gun_hit_marker - dt * 4.5).max(0.0);
        self.kill_flash = (self.kill_flash - dt * 1.8).max(0.0);
        self.cloud_lightning_flash = (self.cloud_lightning_flash - dt * 4.2).max(0.0);
        self.flare_cd = (self.flare_cd - dt).max(0.0);
        self.spw_cd = (self.spw_cd - dt).max(0.0);
        self.concussion_tube_cd[0] = (self.concussion_tube_cd[0] - dt).max(0.0);
        self.concussion_tube_cd[1] = (self.concussion_tube_cd[1] - dt).max(0.0);
        self.forward_fire_cd = (self.forward_fire_cd - dt).max(0.0);
        self.dorsal_turret.fire_cd = (self.dorsal_turret.fire_cd - dt).max(0.0);
        self.ventral_turret.fire_cd = (self.ventral_turret.fire_cd - dt).max(0.0);
        self.dorsal_turret.recoil = (self.dorsal_turret.recoil - dt * 6.5).max(0.0);
        self.ventral_turret.recoil = (self.ventral_turret.recoil - dt * 6.5).max(0.0);
        self.dorsal_turret.muzzle_flash = (self.dorsal_turret.muzzle_flash - dt * 14.0).max(0.0);
        self.ventral_turret.muzzle_flash = (self.ventral_turret.muzzle_flash - dt * 14.0).max(0.0);
        if let Some(ref mut r) = self.radio {
            r.ttl -= dt;
            if r.ttl <= 0.0 {
                self.radio = None;
            }
        }
        if self.shockwave_radius > 0.0 {
            self.shockwave_radius += 230.0 * dt;
            if self.shockwave_radius > 165.0 {
                self.shockwave_radius = 0.0;
            }
        }
        self.force = (self.force + 7.5 * dt).min(100.0);
        self.shield_regen_delay = (self.shield_regen_delay - dt).max(0.0);
        self.hull_grace_timer = (self.hull_grace_timer - dt).max(0.0);
        self.enemy_missile_stagger_cd = (self.enemy_missile_stagger_cd - dt).max(0.0);
        self.enemy_volley_cd = (self.enemy_volley_cd - dt).max(0.0);
        self.incoming_lock_warning_s = (self.incoming_lock_warning_s - dt).max(0.0);
        // Stealth Baffles cut deflector shield regeneration completely; shields spool back up from 0 once stealth drops!
        if !self.stealth_active && self.shield_regen_delay <= 0.0 {
            let regen = (5.0 + (self.loadout.shield_tier as f32) * 1.5) * 0.55;
            for q in &mut self.shield_quads {
                *q = (*q + regen * dt).min(self.max_quad_shield);
            }
            self.sync_aggregate_shield();
        }

        let enemy_dt = if self.reflex_timer > 0.0 { dt * 0.34 } else { dt };

        // --- 1. Exact Ace Combat 8 + Smooth Analog Controller Flight (`LS Roll/Pitch`, `LT/RT Yaw`, `RB/LB Throttle/Brake/Sharp Turn`) ---
        // Authentic flight-stick pitch polarity: S / Down (or Pull Left Stick Back) = Pitch UP (+1.0),
        // W / Up (or Push Left Stick Forward) = Pitch DOWN (-1.0)!
        let kb_pitch: f32 = (if keys.contains(&KeyCode::KeyS) || keys.contains(&KeyCode::ArrowDown) { 1.0 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyW) || keys.contains(&KeyCode::ArrowUp) { 1.0 } else { 0.0 });
        let kb_lat: f32 = (if keys.contains(&KeyCode::KeyD) || keys.contains(&KeyCode::ArrowRight) { 1.0 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyA) || keys.contains(&KeyCode::ArrowLeft) { 1.0 } else { 0.0 });
        let kb_qe: f32 = (if keys.contains(&KeyCode::KeyQ) { 1.0 } else { 0.0 })
            - (if keys.contains(&KeyCode::KeyE) { 1.0 } else { 0.0 });

        let pitch_in = (kb_pitch + pad.pitch).clamp(-1.0, 1.0);
        let lat_in = (kb_lat + pad.roll).clamp(-1.0, 1.0);
        let qe_in = (kb_qe + pad.yaw).clamp(-1.0, 1.0);

        let boost_key = keys.contains(&KeyCode::ShiftLeft) || keys.contains(&KeyCode::ShiftRight) || pad.throttle;
        let brake_key = keys.contains(&KeyCode::ControlLeft) || keys.contains(&KeyCode::ControlRight) || pad.brake;
        let alt_high_g = keys.contains(&KeyCode::AltLeft) || keys.contains(&KeyCode::AltRight);
        let turning_hard = pitch_in.abs() > 0.10 || lat_in.abs() > 0.10 || qe_in.abs() > 0.10;
        let max_spd = self.loadout.afterburner_speed_mps();
        let prev_ang_vel = self.ang_vel;

        if self.flight_assist {
            // === FLIGHT ASSIST ON (Default): Braking during Throttle (`RB + LB` or `Shift + Ctrl`) = SHARP HIGH-G TURN! ===
            let min_spd = 52.0;
            let cruise_spd = self.loadout.cruise_speed_mps();
            self.high_g_active = ((boost_key && brake_key) || alt_high_g) && turning_hard;
            self.afterburner_active = boost_key && !brake_key && !self.high_g_active;
            // Scale PSM entry envelope with `cruise_spd` so Tier-0 through Tier-3 Ion Drives can
            // all bleed speed via High-G turns cleanly into the Post-Stall Maneuver zone.
            self.psm_active = self.high_g_active && self.speed < cruise_spd * 0.54 && pitch_in.abs() > 0.10;

            let target_throttle = if self.high_g_active {
                0.10
            } else if boost_key && brake_key {
                0.24
            } else if boost_key {
                1.0
            } else if brake_key {
                0.10
            } else {
                0.56
            };
            self.throttle += (target_throttle - self.throttle) * (4.8 * dt).min(1.0);
            // Fastest ship in the galaxy: snappy 195+ m/s cruise, blazing 340..430 m/s afterburner!
            let target_spd = if self.throttle <= 0.56 {
                min_spd + (self.throttle / 0.56) * (cruise_spd - min_spd)
            } else {
                cruise_spd + ((self.throttle - 0.56) / 0.44) * (max_spd - cruise_spd)
            };
            let accel_rate = if self.high_g_active {
                88.0
            } else if self.afterburner_active {
                175.0 + (self.loadout.engine_tier as f32) * 20.0
            } else if brake_key {
                145.0
            } else {
                92.0
            };
            let dv = target_spd - self.speed;
            self.speed += dv.clamp(-accel_rate * dt, accel_rate * dt);

            let turn_mult = self.loadout.turn_rate_mult()
                * if self.psm_active {
                    2.35
                } else if self.high_g_active {
                    2.05
                } else if self.fa_reengage_timer > 0.0 {
                    1.35
                } else {
                    1.0
                };

            let (want_pitch, want_yaw, want_roll) = match self.control_mode {
                FlightControlMode::HybridAce => {
                    let p = pitch_in * 1.48 * turn_mult;
                    let y = -lat_in * 1.32 * turn_mult;
                    let r = -lat_in * 1.45 + qe_in * 2.45;
                    (p, y, r)
                }
                FlightControlMode::ExpertRoll => {
                    let p = pitch_in * 1.68 * turn_mult;
                    let y = qe_in * 1.05 * turn_mult;
                    let r = -lat_in * 2.75;
                    (p, y, r)
                }
            };

            let resp = if self.high_g_active { 7.8 } else { 6.4 };
            let target_ang = Vec3::new(want_pitch, want_yaw, want_roll);
            self.ang_vel = self.ang_vel.lerp(target_ang, (resp * dt).min(1.0));

            let dq = Quat::from_rotation_x(self.ang_vel.x * dt)
                * Quat::from_rotation_y(self.ang_vel.y * dt)
                * Quat::from_rotation_z(self.ang_vel.z * dt);
            self.player_orient = (self.player_orient * dq).normalize();

            // Subtle horizon self-leveling ONLY in Novice/HybridAce mode when player isn't rolling
            if self.control_mode == FlightControlMode::HybridAce
                && lat_in.abs() < 0.05
                && qe_in.abs() < 0.05
                && self.forward().y.abs() < 0.85
            {
                let fwd = self.forward();
                let ideal_right = fwd.cross(Vec3::Y).normalize_or_zero();
                if ideal_right.length_squared() > 0.1 {
                    let ideal_up = ideal_right.cross(fwd).normalize();
                    let level_q = Quat::from_mat3(&glam::Mat3::from_cols(ideal_right, ideal_up, -fwd));
                    self.player_orient = self.player_orient.slerp(level_q, (1.15 * dt).min(1.0));
                }
            }

            let fwd = self.forward();
            let desired_vel = fwd * self.speed;
            // Re-engaging FA ON from a sideways/backwards drift applies crisp drag & RCS realignment!
            let vel_align = if self.psm_active {
                0.75
            } else if self.fa_reengage_timer > 0.0 {
                6.8
            } else if self.high_g_active {
                2.4
            } else {
                4.8
            };
            self.player_vel = self.player_vel.lerp(desired_vel, (vel_align * dt).min(1.0));
            self.speed = self.player_vel.length().max(24.0);
            self.engine_burn = if self.afterburner_active {
                1.28
            } else if self.fa_reengage_timer > 0.0 {
                (0.75 + self.throttle * 0.45).min(1.25)
            } else if brake_key && !self.high_g_active {
                0.24
            } else {
                (0.32 + self.throttle * 0.78).clamp(0.25, 1.15)
            };
        } else {
            // === FLIGHT ASSIST OFF (Elite Dangerous Pure Newtonian Drift!) ===
            // Zero automatic velocity drag, zero automatic angular damping: spin 180 deg to fire
            // backwards or orbit sideways around targets while preserving full momentum!
            self.high_g_active = false;
            self.psm_active = false;
            self.afterburner_active = boost_key && !brake_key;

            let turn_mult = self.loadout.turn_rate_mult() * 1.18;
            let (torq_p, torq_y, torq_r) = match self.control_mode {
                FlightControlMode::HybridAce => (
                    pitch_in * 4.4 * turn_mult,
                    -lat_in * 3.8 * turn_mult,
                    (-lat_in * 3.2 + qe_in * 5.8) * turn_mult,
                ),
                FlightControlMode::ExpertRoll => (
                    pitch_in * 4.8 * turn_mult,
                    qe_in * 3.6 * turn_mult,
                    -lat_in * 6.4 * turn_mult,
                ),
            };
            self.ang_vel.x = (self.ang_vel.x + torq_p * dt).clamp(-2.85, 2.85);
            self.ang_vel.y = (self.ang_vel.y + torq_y * dt).clamp(-2.65, 2.65);
            self.ang_vel.z = (self.ang_vel.z + torq_r * dt).clamp(-3.35, 3.35);

            let dq = Quat::from_rotation_x(self.ang_vel.x * dt)
                * Quat::from_rotation_y(self.ang_vel.y * dt)
                * Quat::from_rotation_z(self.ang_vel.z * dt);
            self.player_orient = (self.player_orient * dq).normalize();

            let fwd = self.forward();
            if boost_key && !brake_key {
                // Main twin stern sublight engines fire blazing Corellian Newtonian delta-V!
                self.player_vel += fwd * ((235.0 + (self.loadout.engine_tier as f32) * 24.0) * dt);
                self.throttle = (self.throttle + 3.2 * dt).min(1.0);
                self.engine_burn = 1.32;
            } else if brake_key && !boost_key {
                // Bow retro-thruster RCS burns reverse Newtonian delta-V!
                self.player_vel -= fwd * (175.0 * dt);
                self.throttle = (self.throttle - 3.0 * dt).max(0.0);
                self.engine_burn = 0.06;
            } else {
                // Pure inertial coasting: zero velocity drag, main stern engines idle at low ember!
                self.throttle = (self.throttle - 1.6 * dt).max(0.0);
                self.engine_burn = 0.08;
            }
            let max_newt = max_spd * 1.15;
            let cur_spd = self.player_vel.length();
            if cur_spd > max_newt {
                self.player_vel = self.player_vel * (max_newt / cur_spd);
            }
            self.speed = self.player_vel.length();
        }

        let fwd = self.forward();
        let right = self.right();
        let up = self.up();
        // Exchange Shadow Fleet Stasis Web Mine tractor drag (`speed * 0.45` until expired or Flare/Reflex purge!)
        if self.mission_obj.stasis_drag_timer > 0.0 {
            let stasis_cap = (self.loadout.cruise_speed_mps() * 0.45).max(48.0);
            if self.speed > stasis_cap {
                self.speed += (stasis_cap - self.speed) * (6.5 * dt).min(1.0);
                let vdir = self.player_vel.normalize_or_zero();
                if vdir.length_squared() > 0.01 {
                    self.player_vel = vdir * self.speed;
                }
            }
        }
        self.player_pos += self.player_vel * dt;

        // Smooth animated Cockpit Yoke, Pilot Hands (left-hand throttle reach), & Freelook (look left at co-pilot seat!)
        let target_yoke_pitch = (pitch_in * 0.22 + self.ang_vel.x * 0.12).clamp(-0.30, 0.30);
        let target_yoke_roll = (-lat_in * 0.34 + self.ang_vel.z * 0.14).clamp(-0.56, 0.56);
        let yoke_blend = (12.0 * dt).min(1.0);
        self.cockpit_yoke_pitch += (target_yoke_pitch - self.cockpit_yoke_pitch) * yoke_blend;
        self.cockpit_yoke_roll += (target_yoke_roll - self.cockpit_yoke_roll) * yoke_blend;

        if (self.throttle - self.prev_throttle).abs() > 0.004 || boost_key || brake_key {
            self.cockpit_throttle_hold_s = 1.55;
        } else {
            self.cockpit_throttle_hold_s = (self.cockpit_throttle_hold_s - dt).max(0.0);
        }
        self.prev_throttle = self.throttle;
        let reach_target = if self.cockpit_throttle_hold_s > 0.0 { 1.0 } else { 0.0 };
        self.cockpit_throttle_reach += (reach_target - self.cockpit_throttle_reach) * (5.8 * dt).min(1.0);

        if self.camera_mode == SpaceCameraMode::Cockpit {
            let mut look_target = glam::Vec2::ZERO;
            if keys.contains(&KeyCode::KeyH) {
                // Hold H + Mouse for smooth TrackIR-style full-cabin freelook (look right up to -88° at co-pilot seat!)
                look_target.x = (-self.cursor_ndc.0 * 1.50).clamp(-1.54, 1.05);
                look_target.y = (-self.cursor_ndc.1 * 0.62).clamp(-0.42, 0.56);
            } else if keys.contains(&KeyCode::BracketRight) || keys.contains(&KeyCode::Numpad6) {
                look_target = glam::Vec2::new(-1.12, -0.06); // Glance RIGHT across cabin onto right co-pilot seat & cyan navicomputer!
            } else if keys.contains(&KeyCode::BracketLeft) || keys.contains(&KeyCode::Numpad4) {
                look_target = glam::Vec2::new(0.72, -0.10); // Glance LEFT onto port throttle quadrant, OT targeting CRT & port canopy!
            } else if keys.contains(&KeyCode::Backslash) || keys.contains(&KeyCode::Numpad8) {
                look_target = glam::Vec2::new(0.0, 0.48); // Glance UP at overhead Corellian toggle switches & breaker bank!
            } else if keys.contains(&KeyCode::Numpad2) {
                look_target = glam::Vec2::new(0.0, -0.34); // Glance DOWN at Atton's hands on yoke & port throttle!
            } else if pad.active && (pad.turret_x.abs() > 0.05 || pad.turret_y.abs() > 0.05) {
                // Gamepad Right Stick looks smoothly around the 2-seat flight deck!
                look_target.x = (-pad.turret_x * 1.42).clamp(-1.50, 1.02);
                look_target.y = (pad.turret_y * 0.55).clamp(-0.40, 0.54);
            }
            self.cockpit_freelook = self.cockpit_freelook.lerp(look_target, (7.5 * dt).min(1.0));
        } else {
            self.cockpit_freelook = glam::Vec2::ZERO;
        }

        // Compute live 3D RCS attitude thruster channels from pilot torque + FA damping counter-torque!
        let ang_accel = if dt > 1e-4 { (self.ang_vel - prev_ang_vel) / dt } else { Vec3::ZERO };
        let (cmd_p, cmd_y, cmd_r) = match self.control_mode {
            FlightControlMode::HybridAce => (pitch_in, -lat_in, (-lat_in * 0.65 + qe_in).clamp(-1.0, 1.0)),
            FlightControlMode::ExpertRoll => (pitch_in, qe_in, -lat_in),
        };
        let target_rcs_p = (cmd_p * 0.85 + (ang_accel.x * 0.16)).clamp(-1.0, 1.0);
        let target_rcs_y = (cmd_y * 0.85 + (ang_accel.y * 0.16)).clamp(-1.0, 1.0);
        let target_rcs_r = (cmd_r * 0.85 + (ang_accel.z * 0.14)).clamp(-1.0, 1.0);
        let slip_brake = if self.flight_assist && self.fa_reengage_timer > 0.0 && self.fa_slip_deg > 22.0 {
            (self.fa_slip_deg / 120.0).clamp(0.25, 1.0)
        } else {
            0.0
        };
        let target_rcs_brake = if brake_key && !self.afterburner_active {
            1.0
        } else {
            slip_brake
        };
        let rcs_blend = (18.0 * dt).min(1.0);
        self.rcs_pitch += (target_rcs_p - self.rcs_pitch) * rcs_blend;
        self.rcs_yaw += (target_rcs_y - self.rcs_yaw) * rcs_blend;
        self.rcs_roll += (target_rcs_r - self.rcs_roll) * rcs_blend;
        self.rcs_brake += (target_rcs_brake - self.rcs_brake) * rcs_blend;

        // Emit pressurized cold-gas RCS air burst puffs from every actively firing attitude vent!
        self.step_rcs_puffs(dt);

        // Vast 6.8 km operational orbital theater sphere around battle center `(0, 0, -1350)`
        let theater_center = Vec3::new(0.0, 0.0, -1350.0);
        let rel_center = self.player_pos - theater_center;
        if rel_center.length() > 3400.0 {
            self.player_pos = theater_center + rel_center.normalize() * 3400.0;
        }

        // Compute AoA / Slip angle & G-load for HUD & wingtip plasma vortices
        let vel_dir = self.player_vel.normalize_or_zero();
        self.aoa_rad = if self.speed > 2.0 {
            fwd.dot(vel_dir).clamp(-1.0, 1.0).acos()
        } else {
            0.0
        };
        self.fa_slip_deg = self.aoa_rad.to_degrees();
        let turn_mag = (self.ang_vel.x.hypot(self.ang_vel.y)) * (self.speed / 72.0);
        self.g_load = if self.flight_assist {
            (1.0 + turn_mag * 2.9).clamp(1.0, 9.8)
        } else {
            (1.0 + if boost_key { 2.4 } else if brake_key { 1.8 } else { 0.0 } + self.ang_vel.length() * 0.65).clamp(0.4, 7.5)
        };
        if self.high_g_active {
            self.shake_trauma = self.shake_trauma.max(0.14);
        }

        // Wingtip vortex trails ONLY during hard High-G pulls & Post-Stall Maneuvers (never during cruise/FA-Off!)
        if self.g_load > 5.2 || self.high_g_active || self.psm_active {
            for (side_i, sx) in [-5.8f32, 5.8].into_iter().enumerate() {
                let tip = self.player_pos + right * sx + fwd * 0.4;
                self.wingtip_trails[side_i].push((tip, 0.55));
                if self.wingtip_trails[side_i].len() > 26 {
                    self.wingtip_trails[side_i].remove(0);
                }
            }
        }
        for tr in &mut self.wingtip_trails {
            for (_, life) in tr.iter_mut() {
                *life -= dt;
            }
            tr.retain(|(_, life)| *life > 0.0);
        }

        // Tactical Cloud Cover & Smuggler Sensor-Masking Stealth Sweep!
        let was_in_cloud = self.in_cloud_cover;
        self.in_cloud_cover = self.is_in_any_cloud(self.player_pos);
        if self.in_cloud_cover && !was_in_cloud {
            self.say(
                "BAO-DUR",
                "ENTERING ION-CLOUD POCKET -- HOSTILE SENSORS & MISSILE LOCKS MASKED!",
                [0.44, 0.90, 1.0],
                2.8,
            );
        }
        self.step_stealth_and_detection(dt);
        if self.in_cloud_cover {
            for c in &self.clouds {
                if c.has_lightning
                    && self.player_pos.distance(c.pos) <= c.radius
                    && ((self.elapsed * 9.0 + c.seed).sin() > 0.96)
                {
                    self.cloud_lightning_flash = 0.75;
                    self.shake_trauma = self.shake_trauma.max(0.22);
                }
            }
        }

        // --- 2. Lore-Accurate 3951 BBY Non-Instant Target Lock, Quad-Lock & AC8 `SHOOT` Kill Envelope ---
        self.ensure_valid_target();
        self.shoot_cue = false;
        self.multi_targets.clear();

        let lock_dur = self.active_ordnance.lock_duration_s(self.loadout.avionics_tier);
        let force_lock_mult = (if self.reflex_timer > 0.0 { 1.65 } else { 1.0 })
            * (if self.stealth_active { 1.45 } else { 1.0 });
        let cone_cos = (0.76 - (self.loadout.avionics_tier.min(3) as f32) * 0.03).max(0.66);

        if let Some(tid) = self.locked_target
            && let Some((tpos, tvel, _, _, _)) = self.target_pos_vel(tid)
        {
            let to_t = tpos - self.player_pos;
            let dist = to_t.length();
            let dir = to_t.normalize_or_zero();
            let dot = dir.dot(fwd);
            let vision_cloak_masked = self.mission == StarfighterMission::ExchangeShadowFleet
                && self.mission_obj.vision_cloaked
                && matches!(tid, TargetId::Subsystem(_));
            let target_masked = (self.is_in_any_cloud(tpos) && dist > 110.0) || vision_cloak_masked;
            let in_cone = dot > cone_cos && dist < self.active_ordnance.max_range() && !target_masked;
            if in_cone {
                let prev_locked = self.lock_progress >= 0.99;
                // Huge capital warship reactors paint 1.30x faster than nimble starfighters
                let sig_mult = if matches!(tid, TargetId::Subsystem(_)) { 1.30 } else { 1.0 };
                self.lock_progress =
                    (self.lock_progress + (dt * force_lock_mult * sig_mult) / lock_dur).min(1.0);
                if self.lock_progress >= 0.99 && !prev_locked {
                    self.trigger_rumble(0.18, 0.28, 70);
                    if self.live_audio {
                        play_space_sfx("cs_grenbeep", 96);
                        if self.loadout.hk47_assembled {
                            crate::space_voice::play_hk47(crate::space_voice::Hk47Cue::TargetLocked);
                        }
                    }
                }
                // Classic AC8 "SHOOT" cue: solid 100% seeker lock + favorable aspect / closing vector
                let tdir = tvel.normalize_or_zero();
                let aspect_ok = tvel.length() < 8.0 || tdir.dot(dir).abs() > 0.35 || dist < 240.0;
                self.shoot_cue = self.lock_progress >= 0.99 && aspect_ok && dist > 45.0;
            } else {
                // Smooth Old Republic sensor bleed (doesn't wipe instantaneously on a 0.1s wobble!)
                self.lock_progress = (self.lock_progress - dt * 0.85).max(0.0);
            }
        } else {
            self.lock_progress = 0.0;
        }

        // Quad-Lock Cluster Concussion (4AAM): paint up to 4 targets in forward HUD cone with realistic 1.25s lock!
        // On Telos Ambush, prioritize armed Frigate Hardpoints + Hostile Fighters and NEVER accidentally
        // auto-paint a Supply Frigate's cargo hull (so one 4x Cluster salvo cleanly disarms a frigate!).
        if self.active_ordnance == OrdnanceKind::ClusterConcussion {
            let has_hostile_in_cone = self.all_alive_targets().into_iter().any(|(tid, pos, _)| {
                self.target_iff(tid) == ShipIff::Hostile
                    && (pos - self.player_pos).length() < 620.0
                    && (pos - self.player_pos).normalize_or_zero().dot(fwd) > 0.74
            });
            let mut in_cone: Vec<(TargetId, f32)> = self
                .all_alive_targets()
                .into_iter()
                .filter_map(|(tid, pos, _)| {
                    // Never auto-paint Friendly ships, and never auto-paint FrigateHull while armed hardpoints/fighters exist!
                    if self.target_iff(tid) == ShipIff::Friendly {
                        return None;
                    }
                    if matches!(tid, TargetId::FrigateHull(_)) && (has_hostile_in_cone || self.total_frigate_weapons_alive() > 0) {
                        return None;
                    }
                    let d = pos - self.player_pos;
                    let dist = d.length();
                    let dot = d.normalize_or_zero().dot(fwd);
                    let masked = self.is_in_any_cloud(pos) && dist > 110.0;
                    let iff_bias = if matches!(tid, TargetId::FrigateHardpoint(_, _)) {
                        -60.0
                    } else if self.target_iff(tid) == ShipIff::Hostile {
                        0.0
                    } else {
                        600.0
                    };
                    (dot > 0.74 && dist < 620.0 && !masked).then_some((tid, dist + iff_bias))
                })
                .collect();
            in_cone.sort_by(|a, b| a.1.total_cmp(&b.1));
            let prev_multi = std::mem::take(&mut self.multi_lock_progress);
            let cluster_dur = OrdnanceKind::ClusterConcussion.lock_duration_s(self.loadout.avionics_tier);
            for (tid, _) in in_cone.into_iter().take(4) {
                let prev_p = prev_multi
                    .iter()
                    .find(|(t, _)| *t == tid)
                    .map_or(0.0, |(_, p)| *p);
                let next_p = (prev_p + (dt * force_lock_mult) / cluster_dur).min(1.0);
                self.multi_targets.push(tid);
                self.multi_lock_progress.push((tid, next_p));
            }
        } else {
            self.multi_lock_progress.clear();
        }

        // --- 3. Update Dynamic Camera (Chase / Cockpit / HUD / Target-Tracking) ---
        self.update_camera(dt);

        // --- 4. Crew-Manned Swiveling Dorsal & Ventral Blaster Turrets + Pilot Heavy Lasers ---
        self.update_turrets_and_fire(dt, keys, lmb || pad.fire_blasters);

        // --- 5. Guided Ordnance Launch + Ripple Cluster Salvo (`Space` / `RMB` / Controller `B`!) ---
        if just_pressed(KeyCode::Space) || just_pressed(KeyCode::KeyX) || rmb_just || pad.launch_spw {
            self.launch_player_ordnance();
        }
        let mut fire_cluster_now = Vec::new();
        for p in &mut self.pending_cluster {
            p.delay -= dt;
        }
        let mut i = 0;
        while i < self.pending_cluster.len() {
            if self.pending_cluster[i].delay <= 0.0 {
                fire_cluster_now.push(self.pending_cluster.remove(i));
            } else {
                i += 1;
            }
        }
        for shot in fire_cluster_now {
            self.missiles.push(GuidedMissile {
                pos: self.player_pos + right * shot.side - up * 1.1 + fwd * 2.4,
                vel: self.player_vel * 0.48 + fwd * 165.0 + right * (shot.side * 7.5) + up * 10.0,
                ttl: 6.8,
                age: 0.0,
                from_player: true,
                from_neutral: false,
                kind: OrdnanceKind::ClusterConcussion,
                target: shot.target,
                target_player: false,
                decoyed: false,
                was_close_threat: false,
                speed: 435.0,
                max_turn_accel: 580.0, // Agile quad-lock micro-concussion seekers (~78 deg/s)!
                damage: CLUSTER_MISSILE_DAMAGE, // 195 dmg: 1-shots standard fighters (170-188 EHP); Gunships/Aces/Capitals survive 1 hit!
                splash_radius: 13.0,
                trail: Vec::with_capacity(28),
            });
            if self.live_audio {
                play_space_sfx("as_ot_shipatk_01", 92);
            }
        }

        // --- 6. Update Allied Wingmen, Enemy Fighters, Capital Warship, Wave Director & Mission Objectives ---
        self.step_wingmen(dt);
        self.step_enemies_and_capital(enemy_dt);
        self.step_wave_director(dt);
        if self.is_telos_ambush() {
            self.step_telos_ambush(dt, enemy_dt);
        }
        self.step_mission_objectives(dt, enemy_dt);

        // --- 6.5. Full 3D Physical Collision Detection & Response (Ship <-> Warship / Ring Holes / Asteroids / Ships!) ---
        self.needle_thread_cd = (self.needle_thread_cd - dt).max(0.0);
        self.step_collisions();

        // --- 7. Step Bolts, Proportional-Navigation Missiles, Flares, Debris & Explosions ---
        self.step_projectiles_and_debris(dt, enemy_dt);

        // --- 8. Audio Loop Sync & Victory / Retreat Transition into Debrief ---
        let prev_missile_alert = self.incoming_missile_alert;
        self.incoming_missile_alert = self
            .missiles
            .iter()
            .any(|m| !m.from_player && m.target_player && !m.decoyed);
        if self.incoming_missile_alert && !prev_missile_alert && self.live_audio && self.loadout.hk47_assembled {
            crate::space_voice::play_hk47(crate::space_voice::Hk47Cue::IncomingMissile);
        }

        if self.live_audio {
            let eng_pitch = (0.82 + self.throttle * 0.78 + if self.high_g_active { 0.14 } else { 0.0 }).clamp(0.75, 1.75);
            let eng_vol = (66.0 + self.throttle * 34.0) as u8;
            set_space_loop(SPC_CH_ENGINE, Some("mgs_engine_03l"), eng_vol, eng_pitch);
            if self.afterburner_active || self.high_g_active {
                set_space_loop(SPC_CH_BOOST, Some("mgs_thrustloop01"), 88, if self.high_g_active { 1.25 } else { 1.05 });
            } else {
                set_space_loop(SPC_CH_BOOST, None, 0, 1.0);
            }
            if self.incoming_missile_alert {
                set_space_loop(SPC_CH_ALERT, Some("amb_alarmebo_01"), 102, 1.15);
            } else {
                set_space_loop(SPC_CH_ALERT, None, 0, 1.0);
            }
            if self.lock_progress > 0.12 && self.lock_progress < 0.99 {
                set_space_loop(SPC_CH_LOCK, Some("as_el_cnsbeep_02"), 76, 0.9 + self.lock_progress * 0.55);
            } else {
                set_space_loop(SPC_CH_LOCK, None, 0, 1.0);
            }
        }

        // Check Dxun Moon Escape Corridor on Onderon (player can flee successfully toward Dxun!)
        let mut escaped_now = false;
        if let Some((esc_pos, esc_rad)) = self.dxun_escape_zone {
            let d = self.player_pos.distance(esc_pos);
            if d <= esc_rad {
                let rate = if d <= esc_rad * 0.55 { 1.4 } else { 0.72 };
                self.dxun_escape_progress = (self.dxun_escape_progress + dt * rate).min(1.0);
                if self.dxun_escape_progress >= 1.0 {
                    escaped_now = true;
                }
            } else {
                self.dxun_escape_progress = (self.dxun_escape_progress - dt * 0.45).max(0.0);
            }
        }

        let all_hostile_fighters_down = self.alive_hostile_fighters_count() == 0;
        let all_waves_done = self.wave_index >= self.total_waves;
        let mission_cleared = if self.phase != CombatPhase::Active {
            false
        } else {
            match self.mission {
                StarfighterMission::TelosExchangeAmbush => {
                    // Resolves through its 4 dedicated tactical paths inside `step_telos_ambush`.
                    false
                }
                StarfighterMission::OnderonBlockade => {
                    (all_hostile_fighters_down && all_waves_done) || escaped_now
                }
                StarfighterMission::PeragusDebris => {
                    let all_barges_tagged = !self.mission_obj.salvage_barges.is_empty()
                        && self.mission_obj.salvage_barges.iter().all(|b| b.tagged);
                    (all_hostile_fighters_down && all_waves_done && self.capital.destroyed)
                        || (all_barges_tagged && self.ace_killed)
                }
                StarfighterMission::RepublicConvoyEscort => {
                    let pylons_alive = self
                        .mission_obj
                        .nodes
                        .iter()
                        .filter(|n| n.alive && n.kind == MissionNodeKind::GravityWellPylon)
                        .count();
                    !self.capital.destroyed
                        && pylons_alive == 0
                        && ((self.mission_obj.jump_charge_pct >= 100.0 && (self.ace_killed || all_waves_done))
                            || (all_hostile_fighters_down && all_waves_done))
                }
                StarfighterMission::DxunMandalorianRaid => {
                    (self.mission_obj.kandosii_vents_tagged >= 3 && self.ace_killed)
                        || (all_hostile_fighters_down && all_waves_done && self.capital.destroyed)
                }
                StarfighterMission::NarShaddaaConvoy => {
                    let shells_alive = self
                        .mission_obj
                        .scan_targets
                        .iter()
                        .filter(|s| s.is_shell_runner && self.enemies.get(s.enemy_idx).is_some_and(|e| e.alive))
                        .count();
                    (self.mission_obj.ledger_extracted && shells_alive == 0 && self.ace_killed)
                        || (all_hostile_fighters_down && all_waves_done && self.capital.destroyed)
                }
                StarfighterMission::NalHuttaYachtHeist => {
                    self.mission_obj.extracted_clean
                        || (all_hostile_fighters_down && all_waves_done && self.capital.destroyed)
                }
                StarfighterMission::ExchangeShadowFleet => {
                    let relays_alive = self
                        .mission_obj
                        .nodes
                        .iter()
                        .filter(|n| n.alive && n.kind == MissionNodeKind::CloakRelay)
                        .count();
                    all_hostile_fighters_down && all_waves_done && self.capital.destroyed && relays_alive == 0
                }
                StarfighterMission::UnknownRegionsVanguard => {
                    all_hostile_fighters_down && all_waves_done && self.capital.destroyed
                }
            }
        };
        if mission_cleared {
            self.won = true;
            self.finished = true;
            self.phase = CombatPhase::Outro;
            self.outro_timer = 0.0;
            self.debrief_timer = 0.0;
            self.fade_out_timer = 0.0;
            self.escaped_to_dxun = escaped_now && !all_hostile_fighters_down;
            self.landing_approach = self.mission == StarfighterMission::OnderonBlockade;
            self.score += if self.escaped_to_dxun { 650 } else { 1200 };
            self.bounty_awarded = if self.escaped_to_dxun {
                self.mission.reward_credits() / 2
            } else {
                self.mission.reward_credits()
            };
            self.loadout.credits = self.loadout.credits.saturating_add(self.bounty_awarded);
            self.trigger_rumble(0.30, 0.55, 280);
            if self.live_audio {
                play_space_sfx("mgs_winmatch", 118);
            }
            if self.escaped_to_dxun {
                self.say(
                    "ATTON",
                    "WE MADE THE DXUN CORRIDOR! BREAKING ORBIT INTO DXUN'S ATMOSPHERE -- HOLD ONTO YOUR SEATS!",
                    [0.26, 0.96, 1.0],
                    8.0,
                );
            } else if self.campaign_segment == Some(SpaceTurretSegment::DxunApproach421) {
                self.say(
                    "ATTON",
                    "THAT'S THE LAST OF THE ONDERONIAN FIGHTERS! BLOCKADE'S TOO HOT -- PUNCHING FOR DXUN'S JUNGLE MOON!",
                    [0.24, 1.0, 0.56],
                    8.0,
                );
            } else if self.landing_approach {
                self.say(
                    "ATTON",
                    "THAT'S THE LAST OF THE ONDERONIAN FIGHTERS! PUNCHING THROUGH THE BLOCKADE -- BRINGING US IN TO LAND!",
                    [0.24, 1.0, 0.56],
                    8.0,
                );
            } else {
                self.say(
                    "ATTON",
                    "SECTOR CLEARED! ALL HOSTILES NEUTRALIZED -- ORDNANCE RESTOCK BAY STANDING BY!",
                    [0.32, 1.0, 0.58],
                    8.0,
                );
            }
        } else if self.hull <= 0.0 {
            self.won = false;
            self.finished = true;
            self.phase = CombatPhase::Outro;
            self.outro_timer = 0.0;
            self.debrief_timer = 0.0;
            self.fade_out_timer = 0.0;
            if self.live_audio {
                play_space_sfx("mgs_losematch", 116);
            }
            self.say(
                "ATTON",
                "HULL CRITICAL! BREAKING OFF AND DIVING FOR COVER -- HOLD TOGETHER, HAWK!",
                [1.0, 0.34, 0.28],
                8.0,
            );
        }

        if self.phase == CombatPhase::Active {
            if let Some(log) = &self.playtest_log
                && let Ok(mut g) = log.0.lock()
            {
                if pad.active && !g.pad_logged {
                    g.pad_logged = true;
                    let _ = writeln!(g.writer, "[T+{:07.2}s] [CONTROLLER] active=true", self.elapsed);
                    let _ = g.writer.flush();
                }
                g.heartbeat_accum += dt;
                g.heartbeat_frames += 1;
                g.heartbeat_max_dt_ms = g.heartbeat_max_dt_ms.max(dt * 1000.0);
                if g.heartbeat_accum >= 5.0 {
                    let avg_fps = g.heartbeat_frames as f32 / g.heartbeat_accum.max(0.001);
                    let max_ms = g.heartbeat_max_dt_ms;
                    let _ = writeln!(
                        g.writer,
                        "[T+{:07.2}s] [HEARTBEAT] fps={avg_fps:.1} max_frame_ms={max_ms:.1} spd={:.0} g={:.1} hull={:.0}/{:.0} shd={:.0}/{:.0} force={:.0} hostiles={} frig_wep={} locked={:?}",
                        self.elapsed,
                        self.speed,
                        self.g_load,
                        self.hull,
                        self.max_hull,
                        self.shield,
                        self.max_shield,
                        self.force,
                        self.alive_hostile_fighters_count(),
                        self.total_frigate_weapons_alive(),
                        self.locked_target,
                    );
                    let _ = g.writer.flush();
                    g.heartbeat_accum = 0.0;
                    g.heartbeat_frames = 0;
                    g.heartbeat_max_dt_ms = 0.0;
                }
            }
        } else if self.finished {
            self.log_sortie_finish();
        }

        self.prev_keys = keys.clone();
        self.prev_rmb = rmb;
    }

    fn update_camera(&mut self, dt: f32) {
        let fwd = self.forward();
        let right = self.right();
        let up = self.up();

        let target_fov = match self.camera_mode {
            SpaceCameraMode::Chase => {
                if self.afterburner_active {
                    80.0
                } else if self.high_g_active {
                    71.0
                } else {
                    65.0
                }
            }
            SpaceCameraMode::Cockpit => if self.afterburner_active { 81.0 } else { 70.0 },
            SpaceCameraMode::HudOnly => if self.afterburner_active { 78.0 } else { 67.0 },
        };
        self.cam_fov_deg += (target_fov - self.cam_fov_deg) * (5.5 * dt).min(1.0);

        let shake = if self.shake_trauma > 0.01 {
            let s = self.shake_trauma * self.shake_trauma * 0.85;
            right * (self.elapsed * 47.0).sin() * s + up * (self.elapsed * 53.0).cos() * s
        } else {
            Vec3::ZERO
        };

        // AC8 Target-Tracking Camera (`Hold T`) with smooth anti-disorientation blend!
        if self.track_cam_held
            && let Some(tid) = self.locked_target
            && let Some((tpos, _, _, _, _)) = self.target_pos_vel(tid)
        {
            let to_t = (tpos - self.player_pos).normalize_or_zero();
            let desired_pos = match self.camera_mode {
                SpaceCameraMode::Chase => self.player_pos - to_t * 21.0 + up * 6.5 + shake,
                _ => self.player_pos + fwd * 4.5 + up * 1.4 + shake * 0.4,
            };
            self.cam_pos = self.cam_pos.lerp(desired_pos, (7.5 * dt).min(1.0));
            self.cam_look = self.cam_look.lerp(tpos, (8.5 * dt).min(1.0));
            self.safe_lerp_cam_up(up, (5.5 * dt).min(1.0));
            return;
        }

        match self.camera_mode {
            SpaceCameraMode::Chase => {
                let lag_right = -self.ang_vel.y * 2.2 + self.ang_vel.z * 0.9;
                let lag_up = -self.ang_vel.x * 1.8;
                let desired_pos = self.player_pos
                    - fwd * (20.5 + self.throttle * 3.8)
                    + up * (6.0 + lag_up)
                    + right * lag_right
                    + shake;
                let desired_look = self.player_pos + fwd * 85.0 + right * (self.cursor_ndc.0 * 14.0) - up * (self.cursor_ndc.1 * 10.0);
                self.cam_pos = self.cam_pos.lerp(desired_pos, (10.5 * dt).min(1.0));
                self.cam_look = self.cam_look.lerp(desired_look, (12.0 * dt).min(1.0));
                self.safe_lerp_cam_up(up, (8.0 * dt).min(1.0));
            }
            SpaceCameraMode::Cockpit => {
                // Seated inside the Ebon Hawk's sculpted 3D Corellian cockpit dome with live
                // spring-damped G-force head inertia, afterburner seat-press, & look-into-turn parallax!
                let target_off = Vec3::new(
                    (-self.ang_vel.y * 0.022 + self.ang_vel.z * 0.018).clamp(-0.044, 0.044),
                    (-self.ang_vel.x * 0.018 - ((self.g_load - 1.0) * 0.0055).clamp(0.0, 0.030))
                        .clamp(-0.038, 0.032),
                    (if self.afterburner_active {
                        0.052
                    } else {
                        (self.throttle - 0.5) * 0.020
                    } - self.rcs_brake * 0.032)
                        .clamp(-0.034, 0.058),
                );
                let target_rot = Vec3::new(
                    (self.ang_vel.x * 0.028).clamp(-0.052, 0.052),
                    (self.ang_vel.y * 0.044 - self.ang_vel.z * 0.022).clamp(-0.080, 0.080),
                    (-self.ang_vel.z * 0.030).clamp(-0.062, 0.062),
                );
                let blend = (8.5 * dt).min(1.0);
                self.cockpit_head_off = self.cockpit_head_off.lerp(target_off, blend);
                self.cockpit_head_rot = self.cockpit_head_rot.lerp(target_rot, blend);
                let cockpit_xf = self.cockpit_world_xf();
                // Combine G-force head inertia with smooth player freelook (Atton sits in LEFT seat x=-0.55;
                // looking right `-yaw` reveals the sculpted right co-pilot seat & glowing cyan navicomputer!).
                let fl_yaw = self.cockpit_freelook.x;
                let fl_pitch = self.cockpit_freelook.y;
                // Natural subtle neck-pivot lean when glancing right/left across the wide 2-seat Corellian cabin
                let neck_off = Vec3::new(
                    (-fl_yaw.sin() * 0.045).clamp(-0.055, 0.055),
                    (fl_pitch * 0.025).clamp(-0.02, 0.02),
                    (-fl_yaw.abs() * 0.028).clamp(-0.05, 0.0),
                );
                let head_q = self.player_orient
                    * Quat::from_euler(
                        glam::EulerRot::YXZ,
                        self.cockpit_head_rot.y + fl_yaw,
                        self.cockpit_head_rot.x + fl_pitch,
                        self.cockpit_head_rot.z,
                    );
                self.cam_pos = cockpit_xf.transform_point3(Self::COCKPIT_EYE_LOCAL + self.cockpit_head_off + neck_off)
                    + shake * 0.14;
                self.cam_look = self.cam_pos + (head_q * Vec3::NEG_Z) * 120.0;
                self.cam_up = head_q * Vec3::Y;
            }
            SpaceCameraMode::HudOnly => {
                self.cam_pos = self.player_pos + fwd * 7.6 + up * 0.35 + shake * 0.2;
                self.cam_look = self.cam_pos + fwd * 120.0;
                self.cam_up = up;
            }
        }
    }

    /// Returns active physically-accurate `(local_port, local_exhaust_dir, intensity)` RCS jets on `v_ehawk`.
    fn active_rcs_nozzles(&self) -> Vec<(Vec3, Vec3, f32)> {
        let mut jets = Vec::with_capacity(14);
        let p = self.rcs_pitch;
        if p > 0.14 {
            // Pitch UP: bow ventral vents push nose UP (-Y exhaust), stern dorsal vents push tail DOWN (+Y exhaust)
            let m = p.abs().min(1.0);
            jets.push((Vec3::new(-1.60, -0.72, -4.55), Vec3::NEG_Y, m));
            jets.push((Vec3::new(1.60, -0.72, -4.55), Vec3::NEG_Y, m));
            jets.push((Vec3::new(-3.25, 0.72, 4.30), Vec3::Y, m));
            jets.push((Vec3::new(3.25, 0.72, 4.30), Vec3::Y, m));
        } else if p < -0.14 {
            // Pitch DOWN: bow dorsal vents push nose DOWN (+Y exhaust), stern ventral vents push tail UP (-Y exhaust)
            let m = p.abs().min(1.0);
            jets.push((Vec3::new(-1.60, 0.76, -4.55), Vec3::Y, m));
            jets.push((Vec3::new(1.60, 0.76, -4.55), Vec3::Y, m));
            jets.push((Vec3::new(-3.25, -0.72, 4.30), Vec3::NEG_Y, m));
            jets.push((Vec3::new(3.25, -0.72, 4.30), Vec3::NEG_Y, m));
        }
        let y = self.rcs_yaw;
        if y > 0.14 {
            // Yaw LEFT: bow starboard vent pushes bow LEFT (+X exhaust), stern port vent pushes stern RIGHT (-X exhaust)
            let m = y.abs().min(1.0);
            jets.push((Vec3::new(3.65, 0.12, -4.35), Vec3::X, m));
            jets.push((Vec3::new(-5.15, 0.14, 3.35), Vec3::NEG_X, m));
        } else if y < -0.14 {
            // Yaw RIGHT: bow port vent pushes bow RIGHT (-X exhaust), stern starboard vent pushes stern LEFT (+X exhaust)
            let m = y.abs().min(1.0);
            jets.push((Vec3::new(-3.65, 0.12, -4.35), Vec3::NEG_X, m));
            jets.push((Vec3::new(5.15, 0.14, 3.35), Vec3::X, m));
        }
        let r = self.rcs_roll;
        if r > 0.14 {
            // Roll LEFT (CCW): port wingtip dorsal fires UP (+Y), starboard wingtip ventral fires DOWN (-Y)
            let m = r.abs().min(1.0);
            jets.push((Vec3::new(-5.85, 0.30, -0.30), Vec3::Y, m));
            jets.push((Vec3::new(5.85, -0.28, -0.30), Vec3::NEG_Y, m));
        } else if r < -0.14 {
            // Roll RIGHT (CW): port wingtip ventral fires DOWN (-Y), starboard wingtip dorsal fires UP (+Y)
            let m = r.abs().min(1.0);
            jets.push((Vec3::new(-5.85, -0.28, -0.30), Vec3::NEG_Y, m));
            jets.push((Vec3::new(5.85, 0.30, -0.30), Vec3::Y, m));
        }
        if self.rcs_brake > 0.15 {
            // Retro-braking: twin bow mandible ports blast compressed gas straight forward (-Z exhaust)
            let m = self.rcs_brake.min(1.0);
            jets.push((Vec3::new(-3.10, 0.08, -5.35), Vec3::NEG_Z, m));
            jets.push((Vec3::new(3.10, 0.08, -5.35), Vec3::NEG_Z, m));
        }
        jets
    }

    fn step_rcs_puffs(&mut self, dt: f32) {
        for pf in &mut self.rcs_puffs {
            pf.pos += pf.vel * dt;
            pf.age += dt;
        }
        self.rcs_puffs.retain(|pf| pf.age < pf.max_age);

        let jets = self.active_rcs_nozzles();
        if jets.is_empty() {
            return;
        }
        for (loc_p, loc_dir, mag) in jets {
            if self.rcs_puffs.len() >= 110 {
                break;
            }
            let wp = self.player_pos + self.player_orient * loc_p;
            let wdir = (self.player_orient * loc_dir).normalize_or_zero();
            self.rcs_puffs.push(RcsPuff {
                pos: wp + wdir * 0.35,
                vel: self.player_vel * 0.92 + wdir * (9.0 + mag * 10.0),
                age: 0.0,
                max_age: 0.12 + mag * 0.06,
                size: 0.24 + mag * 0.22,
            });
        }
    }

    fn update_turrets_and_fire(&mut self, dt: f32, keys: &HashSet<KeyCode>, lmb: bool) {
        let fwd = self.forward();
        let right = self.right();
        let up = self.up();
        let inv_orient = self.player_orient.inverse();

        // Compute world ray through mouse/right-stick swiveling turret cursor
        let cam_fwd = (self.cam_look - self.cam_pos).normalize_or_zero();
        let cam_right = cam_fwd.cross(self.cam_up).normalize_or_zero();
        let cam_up = cam_right.cross(cam_fwd).normalize_or_zero();
        let half_tan = (self.cam_fov_deg * 0.5).to_radians().tan();
        let aspect = self.viewport_aspect;
        let ray_dir = (cam_fwd
            + cam_right * (self.cursor_ndc.0 * half_tan * aspect)
            - cam_up * (self.cursor_ndc.1 * half_tan))
            .normalize_or_zero();

        // Crew-manned swiveling turret tracking (Bao-Dur dorsal + HK-47 ventral):
        // When the player isn't actively overriding aim with Mouse / Right Stick, our gunners
        // physically slew the turrets onto the locked target's 3D ballistic lead solution and
        // acquire a smooth ~0.65 s optical tracking lock (`turret_track_lock`)!
        let mut best_lead: Option<(Vec3, f32)> = None;
        let manual_override = self.cursor_idle_s < 2.0 && self.cursor_ndc.0.hypot(self.cursor_ndc.1) >= 0.08;
        if !manual_override
            && self.turret_order == TurretOrder::PlayerAndFocus
            && let Some(tid) = self.locked_target
            && let Some((tpos, tvel, _, _, _)) = self.target_pos_vel(tid)
        {
            let dist = tpos.distance(self.player_pos);
            if dist < 560.0 {
                let t_hit = (dist / BOLT_SPEED_PLAYER).min(1.6);
                best_lead = Some((tpos + tvel * t_hit, 0.0));
            }
        }
        if best_lead.is_none() {
            for (tid, pos, vel) in self.all_alive_targets() {
                if self.target_iff(tid) == ShipIff::Friendly || matches!(tid, TargetId::FrigateHull(_)) {
                    continue;
                }
                let dist = pos.distance(self.player_pos);
                if dist > 540.0 {
                    continue;
                }
                let t_hit = (dist / BOLT_SPEED_PLAYER).min(1.6);
                let lead = pos + vel * t_hit;
                let to_lead = (lead - self.cam_pos).normalize_or_zero();
                let ang = to_lead.dot(ray_dir).clamp(-1.0, 1.0).acos();
                if ang < 0.17 && best_lead.is_none_or(|(_, ba)| ang < ba) {
                    best_lead = Some((lead, ang));
                }
            }
        }
        let has_valid_lead = best_lead.is_some();
        if let Some((lead, _)) = best_lead {
            self.turret_aim_world = lead;
        } else {
            self.turret_aim_world = self.cam_pos + ray_dir * 300.0;
        }

        let slew_rate = self.loadout.turret_slew_rad_s();
        let dorsal_origin = self.player_pos + self.player_orient * self.dorsal_turret.local_mount;
        let dorsal_local = inv_orient * (self.turret_aim_world - dorsal_origin).normalize_or_zero();
        let dorsal_err = self.dorsal_turret.slew_toward_local(dorsal_local, slew_rate, dt);
        self.dorsal_turret.world_aim_dir =
            (self.player_orient * self.dorsal_turret.local_barrel_dir()).normalize();

        // Ventral turret: manned by HK-47 ONLY once he is assembled aboard the Ebon Hawk!
        // While HK-47 is still unassembled, ONLY Bao-Dur's dorsal turret tracks & fires.
        let hk47_online = self.loadout.hk47_assembled;
        let ventral_origin = self.player_pos + self.player_orient * self.ventral_turret.local_mount;
        let mut pd_shoot = false;
        let ventral_target_world = if !hk47_online {
            ventral_origin + fwd * 100.0
        } else if self.turret_order == TurretOrder::PointDefense {
            // Priority 1: intercept incoming hostile missiles!
            let incoming = self
                .missiles
                .iter()
                .filter(|m| !m.from_player && m.target_player && m.pos.distance(self.player_pos) < 260.0)
                .min_by(|a, b| a.pos.distance(self.player_pos).total_cmp(&b.pos.distance(self.player_pos)))
                .map(|m| m.pos + m.vel * (m.pos.distance(ventral_origin) / BOLT_SPEED_PLAYER).min(0.6));
            if let Some(mp) = incoming {
                pd_shoot = true;
                mp
            } else {
                // Priority 2: closest hostile fighter harassing our flanks/tail!
                let closest = self
                    .enemies
                    .iter()
                    .filter(|e| e.alive && e.iff == ShipIff::Hostile && e.pos.distance(self.player_pos) < 340.0)
                    .min_by(|a, b| a.pos.distance(self.player_pos).total_cmp(&b.pos.distance(self.player_pos)));
                if let Some(e) = closest {
                    pd_shoot = true;
                    e.pos + e.vel * (e.pos.distance(ventral_origin) / BOLT_SPEED_PLAYER).min(1.2)
                } else {
                    self.turret_aim_world
                }
            }
        } else {
            self.turret_aim_world
        };
        let ventral_local = inv_orient * (ventral_target_world - ventral_origin).normalize_or_zero();
        let ventral_err = if hk47_online {
            self.ventral_turret.slew_toward_local(ventral_local, slew_rate, dt)
        } else {
            // Keep ventral turret cleanly stowed forward while HK-47 is unassembled!
            let _ = self.ventral_turret.slew_toward_local(Vec3::NEG_Z, slew_rate * 0.4, dt);
            std::f32::consts::PI
        };
        self.ventral_turret.world_aim_dir =
            (self.player_orient * self.ventral_turret.local_barrel_dir()).normalize();

        // Update crew gunner physical tracking lock: barrels must slew onto target lead before optical lock settles!
        let best_barrel_err = if hk47_online { dorsal_err.min(ventral_err) } else { dorsal_err };
        let track_acq_s = (0.38 - (self.loadout.avionics_tier.min(3) as f32) * 0.05).max(0.22);
        if has_valid_lead && best_barrel_err < 0.16 {
            self.turret_gunner_slewing = false;
            self.turret_track_lock = (self.turret_track_lock + dt / track_acq_s).min(1.0);
        } else if has_valid_lead {
            self.turret_gunner_slewing = true;
            self.turret_track_lock = (self.turret_track_lock - dt * 0.90).max(0.0);
        } else {
            self.turret_gunner_slewing = false;
            self.turret_track_lock = (self.turret_track_lock - dt * 2.2).max(0.0);
        }
        self.turret_lead_locked = has_valid_lead && self.turret_track_lock >= 0.85;

        // Weapon cooling (`LMB` / `KeyG` / Controller `A` fires Swiveling Turrets & Forward Heavy Lasers!)
        // While Stealth Baffles are active, trapped thermal baffles cause weapons to overheat 2.35x faster!
        let firing_now = lmb || keys.contains(&KeyCode::KeyG);
        let heat_mult = if self.stealth_active { 2.35 } else { 1.0 };
        let cool_mult = if self.stealth_active { 0.55 } else { 1.0 };
        let ambush_mult = if self.stealth_active || self.ambush_strike_ready { 1.45 } else { 1.0 };
        if firing_now {
            self.trigger_onderon_chaos();
        }
        let cool_rate = (if self.turret_overheated { 36.0 } else if firing_now { 8.0 } else { 32.0 }) * cool_mult;
        self.turret_heat = (self.turret_heat - cool_rate * dt).max(0.0);
        if self.turret_overheated && self.turret_heat < 24.0 {
            self.turret_overheated = false;
        }

        let fire_cd = self.loadout.turret_fire_cd_s() * if self.reflex_timer > 0.0 { 0.72 } else { 1.0 };

        // Fire Forward Fixed Twin Wingtip Heavy Laser Cannons (ALWAYS shoot straight forward!)
        // PLUS Bao-Dur (dorsal) & HK-47 (ventral) crew-manned auto-locking swiveling turrets!
        if firing_now && !self.turret_overheated {
            let mut fired_any_blaster = false;

            // 1. Pilot-Aimed Forward Wingtip Dual Heavy Laser Cannons: ALWAYS fire strictly straight ahead (`fwd`)!
            if self.forward_fire_cd <= 0.0 {
                self.forward_fire_cd = fire_cd * 1.15;
                self.cockpit_cannon_flash = 1.0;
                self.turret_heat = (self.turret_heat + 2.8 * heat_mult).min(100.0);
                if self.turret_heat >= 99.5 {
                    self.turret_overheated = true;
                }
                let converge_pt = self.player_pos + fwd * 440.0;
                let fwd_dmg = (26.0 + (self.loadout.turret_tier as f32) * 3.5) * ambush_mult;
                for sx in [-4.8f32, 4.8] {
                    let origin = self.player_pos + right * sx + fwd * 3.8 - up * 0.15;
                    let dir = (converge_pt - origin).normalize_or_zero();
                    self.bolts.push(SpaceBolt {
                        pos: origin,
                        vel: dir * (BOLT_SPEED_PLAYER * 1.06) + self.player_vel * 0.20,
                        ttl: 1.95,
                        from_player: true,
                        from_wingman: false,
                        from_neutral: false,
                        damage: fwd_dmg,
                        color: [1.0, 0.78, 0.22], // Iconic Ebon Hawk heavy gold-amber forward wing lasers!
                        length: 6.5,
                    });
                    self.shots_fired += 1;
                }
                fired_any_blaster = true;
            }

            // 2. Bao-Dur's Dorsal Swiveling Auto-Locking Blaster Turret (supportive upper-hemisphere tracking)
            if self.dorsal_turret.fire_cd <= 0.0 && dorsal_local.y > -0.28 {
                self.dorsal_turret.fire_cd = fire_cd * 1.68;
                self.dorsal_turret.recoil = 1.0;
                self.dorsal_turret.muzzle_flash = 1.0;
                self.dorsal_turret.alt_barrel = !self.dorsal_turret.alt_barrel;
                self.turret_heat = (self.turret_heat + 2.6 * heat_mult).min(100.0);
                if self.turret_heat >= 99.5 {
                    self.turret_overheated = true;
                }
                let tdir = self.dorsal_turret.world_aim_dir;
                let tright = tdir.cross(up).normalize_or_zero();
                let barrel_off = if self.dorsal_turret.alt_barrel { 0.42 } else { -0.42 };
                let muzzle = dorsal_origin + tdir * 2.5 + tright * barrel_off;
                let base_dir = if dorsal_err < 0.22 && self.turret_track_lock >= 0.55 {
                    (self.turret_aim_world - muzzle).normalize_or_zero()
                } else {
                    tdir
                };
                // Subtle realistic crew-gunner dispersion on rapid off-boresight tracking
                let sp_a = (self.elapsed * 29.3 + self.shots_fired as f32 * 1.7).sin() * 0.020;
                let sp_b = (self.elapsed * 23.1 + self.shots_fired as f32 * 2.3).cos() * 0.020;
                let bolt_dir = (base_dir + tright * sp_a + up * sp_b).normalize_or_zero();
                self.bolts.push(SpaceBolt {
                    pos: muzzle,
                    vel: bolt_dir * BOLT_SPEED_PLAYER + self.player_vel * 0.25,
                    ttl: 1.85,
                    from_player: true,
                    from_wingman: false,
                    from_neutral: false,
                    damage: (7.5 + (self.loadout.turret_tier as f32) * 1.4) * ambush_mult,
                    color: [0.22, 1.0, 0.56],
                    length: 5.0,
                });
                self.shots_fired += 1;
                fired_any_blaster = true;
            }

            // 3. HK-47's Ventral Swiveling Turret (ONLINE ONLY once HK-47 is assembled aboard the Ebon Hawk!)
            if hk47_online
                && self.turret_order == TurretOrder::PlayerAndFocus
                && self.ventral_turret.fire_cd <= 0.0
                && ventral_err < 0.36
                && ventral_local.y < 0.30
            {
                self.ventral_turret.fire_cd = fire_cd * 1.78;
                self.ventral_turret.recoil = 1.0;
                self.ventral_turret.muzzle_flash = 1.0;
                self.ventral_turret.alt_barrel = !self.ventral_turret.alt_barrel;
                self.turret_heat = (self.turret_heat + 2.4 * heat_mult).min(100.0);
                if self.turret_heat >= 99.5 {
                    self.turret_overheated = true;
                }
                let tdir = self.ventral_turret.world_aim_dir;
                let tright = tdir.cross(up).normalize_or_zero();
                let muzzle = ventral_origin + tdir * 2.4;
                let base_dir = if ventral_err < 0.22 && self.turret_track_lock >= 0.55 {
                    (self.turret_aim_world - muzzle).normalize_or_zero()
                } else {
                    tdir
                };
                let sp_a = (self.elapsed * 31.7 + self.shots_fired as f32 * 2.1).cos() * 0.022;
                let sp_b = (self.elapsed * 19.9 + self.shots_fired as f32 * 1.3).sin() * 0.022;
                let bolt_dir = (base_dir + tright * sp_a + up * sp_b).normalize_or_zero();
                self.bolts.push(SpaceBolt {
                    pos: muzzle,
                    vel: bolt_dir * BOLT_SPEED_PLAYER + self.player_vel * 0.25,
                    ttl: 1.85,
                    from_player: true,
                    from_wingman: false,
                    from_neutral: false,
                    damage: (6.5 + (self.loadout.turret_tier as f32) * 1.2) * ambush_mult,
                    color: [0.32, 0.96, 0.84],
                    length: 4.6,
                });
                self.shots_fired += 1;
                fired_any_blaster = true;
            }

            if fired_any_blaster {
                if self.stealth_active {
                    self.stealth_ambush_timer = 2.4;
                    self.ambush_strike_ready = false;
                    self.break_stealth(
                        true,
                        "AMBUSH VOLLEY FIRED! STEALTH BLOWN -- EVADE WHILE SHIELDS RECHARGE!",
                    );
                } else {
                    self.player_detected = true;
                    self.detection_meter = 1.0;
                }
                self.trigger_rumble(0.11, 0.22, 55);
                if self.live_audio {
                    play_space_sfx("mgs_ebon_fire", 88);
                }
            }
        }

        // Autonomous Point-Defense Ventral Turret fire (ONLY while HK-47 is assembled!)
        if hk47_online
            && self.turret_order == TurretOrder::PointDefense
            && pd_shoot
            && self.ventral_turret.fire_cd <= 0.0
            && ventral_err < 0.34
        {
            self.ventral_turret.fire_cd = fire_cd * 1.35;
            self.ventral_turret.recoil = 1.0;
            self.ventral_turret.muzzle_flash = 1.0;
            let muzzle = ventral_origin + self.ventral_turret.world_aim_dir * 2.4;
            let dir = (ventral_target_world - muzzle).normalize_or_zero();
            self.bolts.push(SpaceBolt {
                pos: muzzle,
                vel: dir * BOLT_SPEED_PLAYER,
                ttl: 1.4,
                from_player: true,
                from_wingman: false,
                from_neutral: false,
                damage: 16.0,
                color: [0.24, 0.96, 1.0],
                length: 4.5,
            });
            // Point-defense laser instantly shoots down incoming hostile missiles close to its line!
            for m in &mut self.missiles {
                if !m.from_player && m.target_player && m.pos.distance(self.player_pos) < 165.0 {
                    let to_m = (m.pos - muzzle).normalize_or_zero();
                    if to_m.dot(dir) > 0.96 {
                        m.ttl = 0.0;
                        self.explosions.push(ExplosionFx {
                            pos: m.pos,
                            age: 0.0,
                            max_age: 0.45,
                            max_radius: 8.5,
                            color: [0.35, 0.96, 1.0],
                        });
                        break;
                    }
                }
            }
        }
    }

    /// Computes smooth tangential avoidance offset around the Capital Warship and Asteroids for AI craft.
    fn compute_obstacle_avoidance(&self, pos: Vec3, radius: f32) -> Vec3 {
        let mut push = Vec3::ZERO;
        if let Some((n, pen)) = self.capital.closest_hull_collision(pos, radius + 34.0) {
            push += n * (pen * 4.5 + 45.0);
        }
        for &(apos, rad, _) in &self.asteroids {
            let d = pos - apos;
            let safe = rad * 0.90 + radius + 22.0;
            let dist_sq = d.length_squared();
            if dist_sq < safe * safe && dist_sq > 1e-4 {
                let dist = dist_sq.sqrt();
                push += (d / dist) * ((safe - dist) * 5.0 + 25.0);
            }
        }
        push
    }

    fn spawn_impact_sparks(&mut self, pos: Vec3, normal: Vec3, col: [f32; 3], radius: f32) {
        self.explosions.push(ExplosionFx {
            pos,
            age: 0.0,
            max_age: 0.36,
            max_radius: radius,
            color: col,
        });
        for k in 0..4 {
            let fk = k as f32 + self.elapsed * 7.3;
            let tang = Vec3::new((fk * 3.1).sin(), (fk * 2.3).cos(), (fk * 1.7).sin()).normalize_or_zero();
            let dir = (normal * 0.75 + tang * 0.55).normalize_or_zero();
            self.debris.push(DebrisChunk {
                pos: pos + normal * 1.2,
                vel: dir * (38.0 + (k as f32) * 12.0),
                rot: Vec3::ZERO,
                ang_vel: Vec3::new(6.0, -5.0, 4.0),
                size: Vec3::splat(0.65),
                color: col,
                ttl: 0.55,
                hot: 1.0,
                lethal_timer: 0.0,
            });
        }
    }

    /// Full 3D rigid-body ship collision detection & response:
    /// - Player *Ebon Hawk* (`r = 6.8 m`) â†” Capital Warship OBB hull, Asteroids, Enemy Fighters, Wingmen
    /// - Enemy Fighters & Allied Wingmen â†” Capital Warship OBB hull & Asteroids (zero ghosting/clipping!)
    fn step_collisions(&mut self) {
        const PLAYER_R: f32 = 6.8;
        let mut player_impacts: Vec<(f32, Vec3)> = Vec::new();
        let mut hit_sfx = false;
        let mut spark_events: Vec<(Vec3, Vec3, [f32; 3], f32)> = Vec::new();
        let mut ram_enemy_dmg: Vec<(usize, f32)> = Vec::new();

        // 1. Player Ebon Hawk â†” Capital Warship Armored Hull (multi-iteration exact OBB pushout across all 3 hull volumes!)
        let mut cap_hit_reported = false;
        for _ in 0..4 {
            let Some((normal, pen)) = self.capital.closest_hull_collision(self.player_pos, PLAYER_R) else {
                break;
            };
            let hit_pt = self.player_pos - normal * (PLAYER_R - pen * 0.5);
            self.player_pos += normal * (pen + 0.6);
            let vn = self.player_vel.dot(normal);
            if vn < 0.0 {
                let impact_spd = -vn;
                // Reflect inward normal component with crisp scrape restitution, keeping tangential speed!
                self.player_vel -= normal * (vn * 1.48);
                self.player_vel += normal * 18.0;
                self.speed = self.player_vel.length().max(24.0);
                if !cap_hit_reported {
                    cap_hit_reported = true;
                    player_impacts.push(((impact_spd * 0.34).clamp(8.0, 46.0), hit_pt));
                    self.shake_trauma = (self.shake_trauma + 0.65).min(1.0);
                    hit_sfx = true;
                    spark_events.push((hit_pt, normal, [1.0, 0.58, 0.18], 11.5));
                }
            }
        }

        // 2. Player Ebon Hawk â†” Asteroids (`fx_mrock`)
        for &(apos, rad, _) in &self.asteroids {
            let ast_r = rad * 0.88;
            let min_d = PLAYER_R + ast_r;
            let diff = self.player_pos - apos;
            let dist_sq = diff.length_squared();
            if dist_sq < min_d * min_d {
                let dist = dist_sq.sqrt();
                let normal = if dist > 1e-4 { diff / dist } else { Vec3::Y };
                let pen = min_d - dist;
                let hit_pt = apos + normal * ast_r;
                self.player_pos += normal * (pen + 0.5);
                let vn = self.player_vel.dot(normal);
                if vn < 0.0 {
                    let impact_spd = -vn;
                    self.player_vel -= normal * (vn * 1.55);
                    self.player_vel += normal * 14.0;
                    self.speed = self.player_vel.length().max(24.0);
                    player_impacts.push(((impact_spd * 0.28).clamp(6.0, 38.0), hit_pt));
                    self.shake_trauma = (self.shake_trauma + 0.52).min(1.0);
                    hit_sfx = true;
                    spark_events.push((hit_pt, normal, [1.0, 0.68, 0.26], 9.5));
                }
            }
        }

        // 3. Player Ebon Hawk <-> Enemy Fighters, Gunships & Orbital Freighters (hollow ring for InexpugnableCarrier!)
        let mut inside_any_hole = !self.capital.destroyed
            && match self.capital.hull_shape {
                CapitalHullShape::InexpugnableRing => {
                    let loc = self.capital.orient.inverse() * (self.player_pos - self.capital.pos);
                    is_inside_inexpugnable_hole(loc, PLAYER_R)
                }
                CapitalHullShape::TwinProngCanyon => {
                    let loc = self.capital.orient.inverse() * (self.player_pos - self.capital.pos);
                    loc.x.abs() < 9.5
                        && loc.y > 0.5
                        && loc.y < 14.0
                        && loc.z > -110.0
                        && loc.z < -44.0
                        && twin_prong_canyon_local_collision(loc, PLAYER_R).is_none()
                }
                CapitalHullShape::Standard => false,
            };

        for ei in 0..self.enemies.len() {
            if !self.enemies[ei].alive {
                continue;
            }
            if self.enemies[ei].class == EnemyClass::InexpugnableCarrier {
                // Exact hollow-ring collision for orbital Inexpugnable carriers so players can fly straight through the ring hole!
                let inv_q = self.enemies[ei].orient.inverse();
                let loc = inv_q * (self.player_pos - self.enemies[ei].pos);
                if is_inside_inexpugnable_hole(loc, PLAYER_R) {
                    inside_any_hole = true;
                }
                if let Some((loc_n, pen)) = inexpugnable_ring_local_collision(loc, PLAYER_R) {
                    let normal = (self.enemies[ei].orient * loc_n).normalize_or_zero();
                    let hit_pt = self.player_pos - normal * (PLAYER_R - pen * 0.5);
                    self.player_pos += normal * (pen + 0.6);
                    let vn = (self.player_vel - self.enemies[ei].vel).dot(normal);
                    if vn < 0.0 {
                        let closing = -vn;
                        self.player_vel -= normal * (vn * 1.45);
                        self.player_vel += normal * 16.0;
                        self.speed = self.player_vel.length().max(24.0);
                        player_impacts.push(((closing * 0.30).clamp(8.0, 42.0), hit_pt));
                        self.shake_trauma = (self.shake_trauma + 0.60).min(1.0);
                        hit_sfx = true;
                        spark_events.push((hit_pt, normal, [1.0, 0.56, 0.18], 12.0));
                    }
                }
                continue;
            }
            let er = self.enemies[ei].class.collision_radius();
            let min_d = PLAYER_R + er;
            let diff = self.player_pos - self.enemies[ei].pos;
            let dist_sq = diff.length_squared();
            if dist_sq < min_d * min_d {
                let dist = dist_sq.sqrt();
                let normal = if dist > 1e-4 { diff / dist } else { Vec3::Y };
                let pen = min_d - dist;
                let hit_pt = self.enemies[ei].pos + normal * er;
                self.player_pos += normal * (pen * 0.45 + 0.4);
                self.enemies[ei].pos -= normal * (pen * 0.55 + 0.5);
                let rel_v = self.player_vel - self.enemies[ei].vel;
                let vn = rel_v.dot(normal);
                if vn < 0.0 {
                    let closing = -vn;
                    self.player_vel -= normal * (vn * 0.65);
                    self.enemies[ei].vel += normal * (vn * 1.25);
                    let e_dmg = (closing * 1.35).clamp(42.0, 145.0);
                    ram_enemy_dmg.push((ei, e_dmg));
                    player_impacts.push(((closing * 0.22).clamp(6.0, 32.0), hit_pt));
                    self.shake_trauma = (self.shake_trauma + 0.58).min(1.0);
                    hit_sfx = true;
                    spark_events.push((hit_pt, normal, [1.0, 0.46, 0.16], 13.0));
                }
            }
        }

        // Ace Combat "THREADED THE NEEDLE!" reward when flying cleanly through a hollow carrier ring or bow canyon!
        if inside_any_hole && !self.needle_prev_inside && self.needle_thread_cd <= 0.0 {
            self.needle_threads = self.needle_threads.saturating_add(1);
            self.needle_thread_cd = 4.5;
            self.score = self.score.saturating_add(400);
            self.force = (self.force + 25.0).min(100.0);
            for q in &mut self.shield_quads {
                *q = (*q + 15.0).min(self.max_quad_shield);
            }
            self.sync_aggregate_shield();
            self.loot_banner = Some((
                "THREADED THE NEEDLE! (+400 PTS | +25 FORCE)".to_string(),
                3.4,
            ));
            if self.loadout.hk47_assembled {
                if self.live_audio {
                    crate::space_voice::play_hk47(crate::space_voice::Hk47Cue::ThreadTheNeedle);
                }
                self.say(
                    "HK-47",
                    crate::space_voice::subtitle_for(crate::space_voice::Hk47Cue::ThreadTheNeedle)
                        .to_ascii_uppercase(),
                    [1.0, 0.42, 0.24],
                    4.4,
                );
            } else {
                self.say(
                    "ATTON",
                    "WHOA!! THREADED THE NEEDLE STRAIGHT THROUGH THE HULL OPENING! DO NOT TELL BAO-DUR HOW CLOSE THAT WAS!",
                    [0.30, 0.96, 1.0],
                    4.2,
                );
            }
            self.trigger_rumble(0.24, 0.44, 160);
            if self.live_audio {
                play_space_sfx("as_el_medbeep_04", 112);
            }
        }
        self.needle_prev_inside = inside_any_hole;

        // 4. Player Ebon Hawk â†” Allied Wingmen (clean non-damaging formation separation!)
        for wm in &mut self.wingmen {
            let min_d = PLAYER_R + 5.4;
            let diff = wm.pos - self.player_pos;
            let dist_sq = diff.length_squared();
            if dist_sq < min_d * min_d {
                let dist = dist_sq.sqrt();
                let n = if dist > 1e-4 { diff / dist } else { Vec3::X };
                wm.pos = self.player_pos + n * (min_d + 0.6);
                let vn = (wm.vel - self.player_vel).dot(n);
                if vn < 0.0 {
                    wm.vel -= n * vn;
                }
            }
        }

        // 5. Enemy Fighters & Wingmen â†” Capital Warship Hull & Asteroids (zero AI clipping!)
        for e in &mut self.enemies {
            if !e.alive {
                continue;
            }
            let er = e.class.collision_radius();
            if let Some((n, pen)) = self.capital.closest_hull_collision(e.pos, er + 2.0) {
                e.pos += n * (pen + 1.0);
                let vn = e.vel.dot(n);
                if vn < 0.0 {
                    e.vel -= n * (vn * 1.08);
                }
            }
            for &(apos, rad, _) in &self.asteroids {
                let min_d = er + rad * 0.88 + 1.5;
                let diff = e.pos - apos;
                let dsq = diff.length_squared();
                if dsq < min_d * min_d {
                    let d = dsq.sqrt();
                    let n = if d > 1e-4 { diff / d } else { Vec3::Y };
                    e.pos = apos + n * (min_d + 0.5);
                    let vn = e.vel.dot(n);
                    if vn < 0.0 {
                        e.vel -= n * (vn * 1.08);
                    }
                }
            }
        }
        for wm in &mut self.wingmen {
            if let Some((n, pen)) = self.capital.closest_hull_collision(wm.pos, 7.5) {
                wm.pos += n * (pen + 1.2);
                let vn = wm.vel.dot(n);
                if vn < 0.0 {
                    wm.vel -= n * (vn * 1.35);
                }
            }
            for &(apos, rad, _) in &self.asteroids {
                let min_d = 6.2 + rad * 0.88 + 1.5;
                let diff = wm.pos - apos;
                let dsq = diff.length_squared();
                if dsq < min_d * min_d {
                    let d = dsq.sqrt();
                    let n = if d > 1e-4 { diff / d } else { Vec3::Y };
                    wm.pos = apos + n * (min_d + 0.5);
                    let vn = wm.vel.dot(n);
                    if vn < 0.0 {
                        wm.vel -= n * (vn * 1.35);
                    }
                }
            }
        }

        for (pt, n, col, r) in spark_events {
            self.spawn_impact_sparks(pt, n, col, r);
        }
        for (ei, dmg) in ram_enemy_dmg {
            self.damage_fighter(ei, dmg, false, true);
        }
        if !player_impacts.is_empty() {
            for (dmg, hit_pt) in player_impacts {
                self.apply_player_damage_from(dmg, hit_pt);
            }
        } else if hit_sfx && self.live_audio {
            play_space_sfx("mgs_ebon_hit", 96);
        }
    }

    fn step_wingmen(&mut self, dt: f32) {
        let ppos = self.player_pos;
        let pfwd = self.forward();
        let pright = self.right();
        let pup = self.up();
        let locked = self.locked_target;
        let order = self.wingman_order;

        let mut new_bolts = Vec::new();
        let mut new_missiles = Vec::new();

        for wi in 0..self.wingmen.len() {
            let wm_pos = self.wingmen[wi].pos;
            let side = self.wingmen[wi].formation_side;

            // Choose target according to player's Wingman Order (`[F3]` Attack / `[F4]` Cover).
            // Wingmen strictly engage Hostile targets so they never shoot Friendly/Neutral ships.
            let chosen_target: Option<(TargetId, Vec3, Vec3)> = match order {
                WingmanOrder::AttackTarget => locked
                    .filter(|&tid| self.target_iff(tid) == ShipIff::Hostile)
                    .and_then(|tid| self.target_pos_vel(tid).map(|(p, v, _, _, _)| (tid, p, v)))
                    .or_else(|| {
                        self.enemies
                            .iter()
                            .enumerate()
                            .filter(|(_, e)| e.alive && e.iff == ShipIff::Hostile)
                            .min_by(|(_, a), (_, b)| a.pos.distance(wm_pos).total_cmp(&b.pos.distance(wm_pos)))
                            .map(|(i, e)| (TargetId::Fighter(i), e.pos, e.vel))
                    }),
                WingmanOrder::CoverPlayer => self
                    .enemies
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.alive && e.iff == ShipIff::Hostile)
                    .min_by(|(_, a), (_, b)| a.pos.distance(ppos).total_cmp(&b.pos.distance(ppos)))
                    .map(|(i, e)| (TargetId::Fighter(i), e.pos, e.vel)),
            };

            let avoid = self.compute_obstacle_avoidance(wm_pos, 6.2);
            let wm = &mut self.wingmen[wi];
            wm.fire_cd = (wm.fire_cd - dt).max(0.0);
            wm.missile_cd = (wm.missile_cd - dt).max(0.0);

            let desired_pos = if let Some((_, tpos, _)) = chosen_target {
                let to_t = tpos - wm.pos;
                if to_t.length() > 140.0 {
                    tpos - to_t.normalize_or_zero() * 75.0 + Vec3::Y * (14.0 * side)
                } else {
                    ppos + pright * (36.0 * side) - pfwd * 22.0 + pup * (8.0 * side)
                }
            } else {
                ppos + pright * (32.0 * side) - pfwd * 18.0 + pup * 5.0
            };

            let steer = ((desired_pos - wm.pos).normalize_or_zero() * 116.0 + avoid).normalize_or_zero() * 116.0;
            wm.vel = wm.vel.lerp(steer, (2.2 * dt).min(1.0));
            wm.pos += wm.vel * dt;
            let vdir = wm.vel.normalize_or_zero();
            if vdir.length_squared() > 0.01 {
                let prev_fwd = (wm.orient * Vec3::NEG_Z).normalize_or_zero();
                let bank = (-prev_fwd.cross(vdir).y * 2.8).clamp(-0.65, 0.65);
                wm.orient = smooth_orient_along(wm.orient, vdir, bank, 4.2, dt);
            }

            if let Some((tid, tpos, tvel)) = chosen_target {
                let d = tpos - wm.pos;
                let dist = d.length();
                if dist < 290.0 && d.normalize_or_zero().dot(vdir) > 0.78 {
                    if wm.fire_cd <= 0.0 {
                        wm.fire_cd = 0.42;
                        let lead = tpos + tvel * (dist / 360.0).min(1.0);
                        let dir = (lead - wm.pos).normalize_or_zero();
                        new_bolts.push(SpaceBolt {
                            pos: wm.pos + dir * 4.5,
                            vel: dir * 360.0,
                            ttl: 1.5,
                            from_player: false,
                            from_wingman: true,
                            from_neutral: false,
                            damage: 12.0,
                            color: [0.22, 0.86, 1.0],
                            length: 4.4,
                        });
                    }
                    if wm.missile_cd <= 0.0 && dist > 95.0 {
                        wm.missile_cd = 11.5;
                        new_missiles.push(GuidedMissile {
                            pos: wm.pos + vdir * 4.0,
                            vel: wm.vel + vdir * 95.0,
                            ttl: 5.5,
                            age: 0.0,
                            from_player: false,
                            from_neutral: false,
                            kind: OrdnanceKind::Concussion,
                            target: Some(tid),
                            target_player: false,
                            decoyed: false,
                            was_close_threat: false,
                            speed: 330.0,
                            max_turn_accel: 42.0,
                            damage: 55.0,
                            splash_radius: 10.0,
                            trail: Vec::with_capacity(24),
                        });
                    }
                }
            }
        }
        self.bolts.extend(new_bolts);
        self.missiles.extend(new_missiles);
    }

    fn step_enemies_and_capital(&mut self, dt: f32) {
        let ppos = self.player_pos;
        let pvel = self.player_vel;
        let p_in_cloud = self.in_cloud_cover;
        let clouds = self.clouds.clone();
        let chaos_active = self.onderon_chaos_triggered;
        let patrol_anchor = if !self.capital.destroyed {
            self.capital.pos
        } else if let Some(f) = self.supply_frigates.first() {
            f.pos
        } else {
            Vec3::new(0.0, 20.0, -1350.0)
        };
        let mut active_enemy_missiles = self
            .missiles
            .iter()
            .filter(|m| !m.from_player && m.target_player && !m.decoyed)
            .count();
        let ambush_stunned = self.stealth_ambush_timer > 0.0;
        let enemy_positions: Vec<(usize, Vec3, bool, bool)> = self
            .enemies
            .iter()
            .enumerate()
            .map(|(i, e)| (i, e.pos, e.alive, e.class.is_orbital_fleet()))
            .collect();

        let mut new_bolts = Vec::new();
        let mut new_missiles = Vec::new();
        let mut new_ace_flares: Vec<FlareParticle> = Vec::new();
        let mut ace_radio: Option<(&'static str, String, [f32; 3], f32)> = None;
        let mut play_flyby = false;
        let mut play_sith_fire = false;
        let mut trigger_chaos_now = false;

        let mut final_detonations: Vec<(Vec3, Vec3, f32, usize, [f32; 3])> = Vec::new();
        for idx in 0..self.enemies.len() {
            // === ACE COMBAT 8 "SCREAMING THROUGH SPACE ON FIRE" FLAMING DEATH-SPIRAL ===
            if self.enemies[idx].dying {
                let e = &mut self.enemies[idx];
                e.dying_timer -= dt;
                e.fire_emit_cd -= dt;
                let dq = Quat::from_euler(
                    glam::EulerRot::YXZ,
                    e.dying_spin.y * dt,
                    e.dying_spin.x * dt,
                    e.dying_spin.z * dt,
                );
                e.orient = (e.orient * dq).normalize();
                // Corkscrew lateral spiral drift as dying thruster vents asymmetrically!
                let side_push = (e.orient * Vec3::X) * 42.0 + (e.orient * Vec3::Y) * 24.0;
                e.vel = (e.vel * (1.0 - 0.14 * dt) + side_push * dt).clamp_length_max(165.0);
                e.pos += e.vel * dt;
                e.death_trail.push((e.pos, 1.0));
                for p in &mut e.death_trail {
                    p.1 = (p.1 - dt * 0.72).max(0.0);
                }
                if e.death_trail.len() > 34 {
                    e.death_trail.remove(0);
                }
                if e.fire_emit_cd <= 0.0 {
                    e.fire_emit_cd = 0.045;
                    let r_base = e.class.collision_radius();
                    let jitter = Vec3::new(
                        (e.phase * 17.3 + e.dying_timer * 21.0).sin(),
                        (e.phase * 11.7 + e.dying_timer * 15.0).cos(),
                        (e.phase * 23.1 - e.dying_timer * 18.0).sin(),
                    );
                    // Blazing fireballs + billowing dark charcoal soot puffs trailing behind!
                    self.fire_puffs.push(FireSmokePuff {
                        pos: e.pos + jitter * (r_base * 0.28),
                        vel: e.vel * 0.14 + jitter * 9.0,
                        age: 0.0,
                        max_age: 0.95,
                        radius: (r_base * 0.52).clamp(2.8, 12.0),
                        color: [1.55, 0.56, 0.12],
                        dark_smoke: false,
                    });
                    self.fire_puffs.push(FireSmokePuff {
                        pos: e.pos - e.vel.normalize_or_zero() * (r_base * 0.45) + jitter * 1.4,
                        vel: e.vel * 0.06 + jitter * 5.0,
                        age: 0.0,
                        max_age: 1.55,
                        radius: (r_base * 0.74).clamp(4.0, 16.0),
                        color: [0.16, 0.14, 0.13],
                        dark_smoke: true,
                    });
                    // Peeling white-hot hull plate fragments flying off the burning fuselage!
                    if (e.dying_timer * 20.0) as i32 % 3 == 0 {
                        self.debris.push(DebrisChunk {
                            pos: e.pos + jitter * 1.6,
                            vel: e.vel * 0.55 + jitter * 28.0,
                            rot: jitter * 3.0,
                            ang_vel: Vec3::new(6.5, -5.2, 4.8),
                            size: Vec3::splat((r_base * 0.14).clamp(0.75, 2.4)),
                            color: [1.0, 0.46, 0.12],
                            ttl: 2.2,
                            hot: 1.0,
                            lethal_timer: 0.8,
                        });
                    }
                }
                e.phase += dt * 4.5;
                if e.dying_timer <= 0.0 {
                    e.dying = false;
                    let is_big = e.class.collision_radius() >= 9.5;
                    let rad = if is_big { 36.0 } else { 22.0 };
                    let chunks = if is_big { 16 } else { 11 };
                    let col = if e.is_named_ace { [1.0, 0.42, 0.18] } else { [1.0, 0.54, 0.14] };
                    final_detonations.push((e.pos, e.vel, rad, chunks, col));
                }
                continue;
            }
            if !self.enemies[idx].alive {
                continue;
            }
            let e = &mut self.enemies[idx];
            e.phase += 0.65 * dt;
            e.behavior_timer -= dt;
            e.flyby_cd = (e.flyby_cd - dt).max(0.0);
            e.fire_cd -= dt;
            e.missile_cd -= dt;
            if e.shield < e.max_shield {
                e.shield = (e.shield + 1.8 * dt).min(e.max_shield);
            }

            // === LORE-ACCURATE ONDERON ORBITAL BLOCKADE FLEET & CUSTOMS QUEUE ===
            // Before shooting starts: freighters & Republic cruisers cruise calmly in the curved orbital
            // customs queue waiting for clearance into Onderon.
            // Once chaos erupts: EVERY ship breaks queue, turns YELLOW, and opens fire on EACH OTHER!
            if e.class.is_orbital_fleet() {
                let orbit_center = Vec3::new(0.0, 12.0, -455.0);
                let base_spd = match e.class {
                    EnemyClass::InexpugnableCarrier => 14.0,
                    EnemyClass::ForayBlockadeRunner | EnemyClass::MandoJehaveyir => 28.0,
                    EnemyClass::HuttYacht | EnemyClass::ExchangeYacht => 34.0,
                    EnemyClass::BulkCargoHauler | EnemyClass::TibannaTanker => 22.0,
                    EnemyClass::Kt400Carrier => 25.0,
                    EnemyClass::HoloNetCommsShip => 28.0,
                    EnemyClass::LethiskFreighter => 32.0,
                    EnemyClass::MinisterLiner => 36.0,
                    EnemyClass::DynamicFreighter => 38.0,
                    _ => 30.0,
                };
                let desired_dir = if !chaos_active {
                    // Calm curved orbital approach queue streaming gently toward Onderon's customs gate!
                    let to_gate = (Vec3::new(e.pos.x * 0.25, 16.0, -590.0) - e.pos).normalize_or_zero();
                    let gentle_drift = Vec3::new((e.phase * 0.4).sin() * 0.08, (e.phase * 0.3).cos() * 0.04, 0.0);
                    (to_gate + gentle_drift).normalize_or_zero()
                } else {
                    // Chaotic wide orbital battle circle around the blockade lane!
                    let rel = e.pos - orbit_center;
                    let tang = Vec3::new(-rel.z, (e.phase * 0.9).sin() * 28.0, rel.x).normalize_or_zero();
                    let r = rel.length();
                    let r_dir = if r > 1e-3 { rel / r } else { Vec3::X };
                    let outer_t = ((r - 295.0) / 55.0).clamp(0.0, 1.0);
                    let inner_t = ((170.0 - r) / 45.0).clamp(0.0, 1.0);
                    let radial = -r_dir * (outer_t * 0.72) + r_dir * (inner_t * 0.62);
                    (tang + radial).normalize_or_zero()
                };
                let er = e.class.collision_radius();
                let mut avoid = Vec3::ZERO;
                if let Some((n, pen)) = self.capital.closest_hull_collision(e.pos, er + 44.0) {
                    let t = (pen / (er + 44.0).max(1.0)).clamp(0.0, 1.0);
                    avoid += n * (t * t * 120.0);
                }
                for &(apos, rad, _) in &self.asteroids {
                    let d = e.pos - apos;
                    let safe = rad * 0.92 + er + 28.0;
                    let dsq = d.length_squared();
                    if dsq < safe * safe && dsq > 1e-4 {
                        let dist = dsq.sqrt();
                        let t = ((safe - dist) / safe.max(1.0)).clamp(0.0, 1.0);
                        avoid += (d / dist) * (t * t * 95.0);
                    }
                }
                let target_vel = (desired_dir * base_spd + avoid).normalize_or_zero() * base_spd;
                e.vel = e.vel.lerp(target_vel, (1.15 * dt).min(1.0));
                e.pos += e.vel * dt;
                let vdir = e.vel.normalize_or_zero();
                if vdir.length_squared() > 0.01 {
                    let prev_fwd = (e.orient * Vec3::NEG_Z).normalize_or_zero();
                    let bank = if chaos_active {
                        (-prev_fwd.cross(vdir).y * 1.1).clamp(-0.16, 0.16)
                    } else {
                        0.0
                    };
                    e.orient = smooth_orient_along(e.orient, vdir, bank, 1.8, dt);
                }

                // Once chaos starts (or for hostile faction frigates/yachts), orbital vessels fire heavy turbolasers!
                let hostile_frigate = e.iff == ShipIff::Hostile;
                if (chaos_active || hostile_frigate) && e.fire_cd <= 0.0 {
                    e.fire_cd = match e.class {
                        EnemyClass::ForayBlockadeRunner
                        | EnemyClass::InexpugnableCarrier
                        | EnemyClass::MandoJehaveyir
                        | EnemyClass::ExchangeYacht => 0.48,
                        EnemyClass::HuttYacht
                        | EnemyClass::LethiskFreighter
                        | EnemyClass::DynamicFreighter
                        | EnemyClass::Kt400Carrier => 0.78,
                        _ => 0.95,
                    };
                    // Pick another alive orbital ship (or fire at player if hostile frigate or attacked by player!)
                    let target_pt = if (hostile_frigate || e.attacked_by_player) && e.pos.distance(ppos) < 420.0 {
                        Some((ppos + pvel * 0.45, false))
                    } else {
                        let pick = e
                            .crossfire_target
                            .and_then(|ti| enemy_positions.get(ti).filter(|(_, _, al, _)| *al))
                            .or_else(|| {
                                enemy_positions
                                    .iter()
                                    .find(|&&(oi, _, al, is_orb)| al && is_orb && oi != idx)
                            });
                        pick.map(|&(_, opos, _, _)| (opos, true))
                    };
                    if let Some((tpos, is_neutral_crossfire)) = target_pt {
                        let dir = (tpos - e.pos).normalize_or_zero();
                        let col = match idx % 4 {
                            0 => [1.0, 0.24, 0.20], // Crimson Republic/Vaklu turbolaser
                            1 => [0.22, 0.88, 1.0], // Ion-blue Republic cannon
                            2 => [1.0, 0.82, 0.22], // Corellian amber freighter blaster
                            _ => [0.30, 1.0, 0.46], // Emerald blockade laser
                        };
                        new_bolts.push(SpaceBolt {
                            pos: e.pos + dir * (er + 3.0),
                            vel: dir * 230.0,
                            ttl: 2.6,
                            from_player: false,
                            from_wingman: false,
                            from_neutral: is_neutral_crossfire,
                            damage: if e.class == EnemyClass::ForayBlockadeRunner { 12.0 } else { 7.0 },
                            color: col,
                            length: if e.class == EnemyClass::ForayBlockadeRunner { 7.0 } else { 5.0 },
                        });
                        // Occasional arcing chaos missile between warring orbital ships!
                        if is_neutral_crossfire && e.missile_cd <= 0.0 && e.class == EnemyClass::ForayBlockadeRunner {
                            e.missile_cd = 6.5;
                            new_missiles.push(GuidedMissile {
                                pos: e.pos + Vec3::Y * 5.0 + dir * 12.0,
                                vel: dir * 185.0 + Vec3::Y * 18.0,
                                ttl: 4.5,
                                age: 0.0,
                                from_player: false,
                                from_neutral: true,
                                kind: OrdnanceKind::Concussion,
                                target: e.crossfire_target.map(TargetId::Fighter),
                                target_player: false,
                                decoyed: false,
                                was_close_threat: false,
                                speed: 245.0,
                                max_turn_accel: 28.0,
                                damage: 18.0,
                                splash_radius: 10.0,
                                trail: Vec::with_capacity(20),
                            });
                        }
                    }
                }
                continue;
            }

            let dist = e.pos.distance(ppos);
            e.ace_flare_cd = (e.ace_flare_cd - dt).max(0.0);
            if dist < 44.0 && e.flyby_cd <= 0.0 {
                e.flyby_cd = 4.5;
                play_flyby = true;
            }

            if e.fleeing {
                e.behavior = AiBehavior::FleeToEdge;
                let away = (e.pos - Vec3::new(0.0, 0.0, -380.0)).normalize_or_zero();
                let flee_dir = if away.length_squared() > 0.05 { away } else { Vec3::new(0.85, 0.25, 0.45).normalize() };
                let flee_spd = if e.is_named_ace { 155.0 } else { 132.0 };
                e.vel = e.vel.lerp(flee_dir * flee_spd, (2.6 * dt).min(1.0));
                e.pos += e.vel * dt;
                let vdir = e.vel.normalize_or_zero();
                if vdir.length_squared() > 0.01 {
                    e.orient = smooth_orient_along(e.orient, vdir, 0.0, 4.0, dt);
                }
                if e.pos.distance(Vec3::new(0.0, 0.0, -380.0)) > 960.0 {
                    e.alive = false;
                    e.escaped = true;
                    self.fighters_fled += 1;
                }
                continue;
            }

            // === CLEAN-ROOM ACE COMBAT 8 NAMED-ACE AI vs. AVERAGE SQUADRON PILOT AI ===
            // If player has not yet been detected (Stealth Approach / Long-Range Standoff!), enemy ships fly
            // calm 3D Patrol Orbits around their convoy/warship UNLESS an incoming player missile closes in!
            let incoming_player_missile_near = self.missiles.iter().any(|m| {
                m.from_player && !m.decoyed && m.target == Some(TargetId::Fighter(e.id)) && m.pos.distance(e.pos) < 220.0
            });
            if incoming_player_missile_near {
                self.player_detected = true;
            }
            if !self.player_detected {
                e.behavior = AiBehavior::Patrol;
                e.behavior_timer = 1.0;
            } else if ambush_stunned {
                // Startled by a Stealth Ambush! Squadrons scramble & peel off without firing for ~2.4s!
                e.behavior = AiBehavior::HighGBreak;
                e.behavior_timer = 1.4;
            } else if e.is_named_ace {
                let efwd = (e.orient * Vec3::NEG_Z).normalize_or_zero();
                let to_p = (ppos - e.pos).normalize_or_zero();
                if !e.ace_taunt_done && dist < 300.0 {
                    e.ace_taunt_done = true;
                    ace_radio = Some((
                        e.callsign,
                        "AN OLD CORELLIAN FREIGHTER? LET'S SEE IF YOU CAN STAY ON MY WING!".to_string(),
                        [1.0, 0.52, 0.24],
                        4.2,
                    ));
                }
                // 1. Reactive Missile Threat Detection: Ace detects incoming player missile within 175m!
                let mut incoming_threat = false;
                for m in &mut self.missiles {
                    if m.from_player
                        && !m.decoyed
                        && m.target == Some(TargetId::Fighter(e.id))
                        && m.pos.distance(e.pos) < 175.0
                    {
                        incoming_threat = true;
                        // Pop Ace Countermeasure Chaff once every 11.5s to spoof one missile and jink hard!
                        if e.ace_flare_cd <= 0.0 && m.pos.distance(e.pos) < 115.0 {
                            e.ace_flare_cd = 11.5;
                            m.decoyed = true;
                            m.target = None;
                            let eright = (e.orient * Vec3::X).normalize_or_zero();
                            for k in 0..6 {
                                let side = if k % 2 == 0 { -1.0 } else { 1.0 };
                                new_ace_flares.push(FlareParticle {
                                    pos: e.pos - efwd * 4.0 + eright * (side * 2.0),
                                    vel: e.vel * 0.25 + eright * (side * (24.0 + k as f32 * 4.0)) - Vec3::Y * 14.0,
                                    ttl: 1.8,
                                    max_ttl: 1.8,
                                });
                            }
                            ace_radio = Some((
                                e.callsign,
                                "NICE TRY, SMUGGLER -- CHAFF DEPLOYED, BREAKING HIGH-G!".to_string(),
                                [1.0, 0.72, 0.24],
                                3.2,
                            ));
                        }
                    }
                }
                if incoming_threat {
                    e.behavior = AiBehavior::AceMissileJink;
                    e.behavior_timer = 1.9;
                } else if dist < 82.0 && e.behavior != AiBehavior::AceVerticalYoYo {
                    // Close pass -> snap straight into climbing Immelmann / rolling vertical Yo-Yo reversal!
                    e.behavior = AiBehavior::AceVerticalYoYo;
                    e.behavior_timer = 2.4;
                } else if dist < 175.0 && to_p.dot(efwd) < -0.35 && e.behavior_timer <= 0.4 {
                    // Player is sitting on the Ace's six -> climbing vertical Yo-Yo scissors to force overshoot!
                    e.behavior = AiBehavior::AceVerticalYoYo;
                    e.behavior_timer = 2.6;
                } else if e.behavior == AiBehavior::Patrol || e.behavior_timer <= 0.0 {
                    e.behavior = if e.hp < e.max_hp * 0.38 && !clouds.is_empty() {
                        AiBehavior::CloudEvade
                    } else if dist < 140.0 {
                        AiBehavior::AceVerticalYoYo
                    } else {
                        AiBehavior::AceLeadPursuit
                    };
                    e.behavior_timer = match e.behavior {
                        AiBehavior::AceVerticalYoYo => 2.5,
                        AiBehavior::CloudEvade => 3.2,
                        _ => 3.6,
                    };
                }
            } else if dist < 78.0 && e.behavior != AiBehavior::HighGBreak {
                // Immediate Ace Combat peel-off so average fighters roar past the cockpit instead of kamikaze-ramming!
                e.behavior = AiBehavior::HighGBreak;
                e.behavior_timer = 2.4;
            } else if e.behavior == AiBehavior::Patrol || e.behavior_timer <= 0.0 {
                e.behavior = if e.hp < e.max_hp * 0.45 && !clouds.is_empty() {
                    AiBehavior::CloudEvade
                } else if dist < 95.0 {
                    AiBehavior::HighGBreak
                } else if dist < 340.0 {
                    AiBehavior::AttackRun
                } else {
                    AiBehavior::Intercept
                };
                e.behavior_timer = match e.behavior {
                    AiBehavior::HighGBreak => 2.6,
                    AiBehavior::CloudEvade => 3.8,
                    AiBehavior::AttackRun => 4.2,
                    _ => 3.2,
                };
            }

            let base_spd = if e.is_named_ace {
                match e.behavior {
                    AiBehavior::AceMissileJink => 138.0,
                    AiBehavior::AceVerticalYoYo => 114.0,
                    _ => 126.0,
                }
            } else {
                match e.class {
                    EnemyClass::SithAce | EnemyClass::ExchangeFighter => 112.0,
                    EnemyClass::MandoDavaab | EnemyClass::HuttFighter => 104.0,
                    EnemyClass::MandoBasilisk => 96.0,
                    EnemyClass::SithInterceptor => 90.0,
                    EnemyClass::HeavyGunship => 62.0,
                    _ => 34.0,
                }
            } * if e.hp < e.max_hp * 0.45 { 0.86 } else { 1.0 };

            let desired_dir = match e.behavior {
                AiBehavior::Patrol => {
                    // Wide calm 3D perimeter patrol around the convoy / flagship until Ebon Hawk is detected!
                    let rel = e.pos - patrol_anchor;
                    let tang = Vec3::new(-rel.z, (e.phase * 1.1).sin() * 48.0, rel.x).normalize_or_zero();
                    let r = rel.length();
                    let r_dir = if r > 1e-3 { rel / r } else { Vec3::X };
                    let outer = ((r - 580.0) / 140.0).clamp(0.0, 1.0);
                    let inner = ((240.0 - r) / 120.0).clamp(0.0, 1.0);
                    (tang - r_dir * (outer * 0.72) + r_dir * (inner * 0.65)).normalize_or_zero()
                }
                AiBehavior::AceMissileJink => {
                    // Hard perpendicular corkscrew barrel-roll jink across the threat axis!
                    let away = (e.pos - ppos).normalize_or_zero();
                    let tang = away.cross(Vec3::Y).normalize_or_zero();
                    let vert = (e.phase * 4.2).sin() * 0.72;
                    (tang * (e.phase * 2.8).cos().signum() * 0.92 + Vec3::Y * vert + away * 0.35).normalize_or_zero()
                }
                AiBehavior::AceVerticalYoYo => {
                    // Steep climbing Immelmann / rolling scissors reversal above the Ebon Hawk to snap onto your six!
                    let to_p = (ppos - e.pos).normalize_or_zero();
                    let tang = to_p.cross(Vec3::Y).normalize_or_zero();
                    let climb = if e.behavior_timer > 1.2 { 0.95 } else { -0.55 };
                    (to_p * 0.55 + tang * (e.phase * 3.1).sin() * 0.85 + Vec3::Y * climb).normalize_or_zero()
                }
                AiBehavior::AceLeadPursuit => {
                    // High-energy snap lead pursuit with tight dynamic jink weave
                    let lead = ppos + pvel * (dist / 260.0).min(0.85);
                    let weave = Vec3::new(
                        (e.phase * 2.4).cos() * 18.0,
                        (e.phase * 2.9).sin() * 16.0,
                        (e.phase * 2.1).sin() * 18.0,
                    );
                    (lead + weave - e.pos).normalize_or_zero()
                }
                AiBehavior::Intercept | AiBehavior::AttackRun | AiBehavior::OrbitalCrossfire => {
                    let lead = ppos + pvel * (dist / 220.0).min(0.8);
                    let weave = Vec3::new(
                        (e.phase * 1.3).cos() * 24.0,
                        (e.phase * 1.9).sin() * 18.0,
                        (e.phase * 1.1).sin() * 24.0,
                    );
                    (lead + weave - e.pos).normalize_or_zero()
                }
                AiBehavior::HighGBreak => {
                    let away = (e.pos - ppos).normalize_or_zero();
                    let tang = away.cross(Vec3::Y).normalize_or_zero();
                    (away * 0.65 + tang * (if e.id % 2 == 0 { 0.85 } else { -0.85 }) + Vec3::Y * 0.32)
                        .normalize_or_zero()
                }
                AiBehavior::CloudEvade => {
                    let cpos = clouds
                        .iter()
                        .min_by(|a, b| a.pos.distance(e.pos).total_cmp(&b.pos.distance(e.pos)))
                        .map_or(ppos + Vec3::new(140.0, 40.0, -140.0), |c| c.pos);
                    (cpos - e.pos).normalize_or_zero()
                }
                AiBehavior::FleeToEdge => {
                    (e.pos - Vec3::new(0.0, 0.0, -1150.0)).normalize_or_zero()
                }
            };

            let turn_agility = if e.is_named_ace {
                match e.behavior {
                    AiBehavior::AceMissileJink => 5.4,
                    AiBehavior::AceVerticalYoYo => 4.9,
                    _ => 4.2,
                }
            } else {
                match e.class {
                    EnemyClass::SithAce | EnemyClass::ExchangeFighter => 3.4,
                    EnemyClass::MandoDavaab | EnemyClass::HuttFighter => 2.9,
                    EnemyClass::MandoBasilisk => 2.5,
                    EnemyClass::SithInterceptor => 2.35,
                    EnemyClass::HeavyGunship => 1.35,
                    _ => 1.2,
                }
            };
            let er = e.class.collision_radius();
            let mut avoid = Vec3::ZERO;
            if let Some((n, pen)) = self.capital.closest_hull_collision(e.pos, er + 42.0) {
                let t = (pen / (er + 42.0).max(1.0)).clamp(0.0, 1.0);
                avoid += n * (t * t * 145.0);
            }
            for &(apos, rad, _) in &self.asteroids {
                let d = e.pos - apos;
                let safe = rad * 0.92 + er + 26.0;
                let dsq = d.length_squared();
                if dsq < safe * safe && dsq > 1e-4 {
                    let dist = dsq.sqrt();
                    let t = ((safe - dist) / safe.max(1.0)).clamp(0.0, 1.0);
                    avoid += (d / dist) * (t * t * 115.0);
                }
            }
            let target_vel = (desired_dir * base_spd + avoid).normalize_or_zero() * base_spd;
            e.vel = e.vel.lerp(target_vel, (turn_agility * dt).min(1.0));
            e.pos += e.vel * dt;

            let vdir = e.vel.normalize_or_zero();
            if vdir.length_squared() > 0.01 {
                let prev_fwd = (e.orient * Vec3::NEG_Z).normalize_or_zero();
                let bank_lim = if e.behavior == AiBehavior::HighGBreak || e.behavior == AiBehavior::AceMissileJink {
                    0.95
                } else {
                    0.58
                };
                let bank = (-prev_fwd.cross(vdir).y * 4.2).clamp(-bank_lim, bank_lim);
                e.orient = smooth_orient_along(e.orient, vdir, bank, 4.6, dt);
            }

            // Damaged fighters trail burning debris sparks!
            if e.hp < e.max_hp * 0.50 {
                e.smoke_timer -= dt;
                if e.smoke_timer <= 0.0 {
                    e.smoke_timer = 0.24;
                    self.debris.push(DebrisChunk {
                        pos: e.pos - vdir * 4.0,
                        vel: e.vel * 0.15 + Vec3::new(0.0, 2.0, 0.0),
                        rot: Vec3::ZERO,
                        ang_vel: Vec3::new(3.0, 4.0, 2.0),
                        size: Vec3::splat(0.75),
                        color: [1.0, 0.42, 0.12],
                        ttl: 0.75,
                        hot: 1.0,
                        lethal_timer: 0.0,
                    });
                }
            }

            // Hostile fighter staggered, dodgeable laser bursts (Ace Combat attacker-slot discipline!):
            // Visible 310 m/s bolts with 0.55x imperfect lead + scatter so rolling/jinking dodges cleanly while flying straight gets tagged!
            let to_p = (ppos - e.pos).normalize_or_zero();
            if self.player_detected
                && !ambush_stunned
                && self.enemy_volley_cd <= 0.0
                && e.fire_cd <= 0.0
                && dist < 500.0
                && to_p.dot(vdir) > 0.68
            {
                self.enemy_volley_cd = 0.24; // Prevents 8 fighters from firing a simultaneous wall-of-death!
                e.fire_cd = if e.is_named_ace {
                    1.05
                } else {
                    match e.class {
                        EnemyClass::SithAce => 1.15,
                        EnemyClass::HeavyGunship | EnemyClass::MandoBasilisk => 1.05,
                        EnemyClass::SithInterceptor
                        | EnemyClass::MandoDavaab
                        | EnemyClass::HuttFighter
                        | EnemyClass::ExchangeFighter => 1.48,
                        _ => 1.65,
                    }
                } * if p_in_cloud { 2.4 } else { 1.0 };
                // Imperfect 0.55x velocity lead + realistic spread so active jinking/rolling makes bolts miss cleanly!
                let lead_t = (dist / BOLT_SPEED_ENEMY).min(0.85) * 0.55;
                let lead_pt = ppos + pvel * lead_t;
                let to_lead = (lead_pt - e.pos).normalize_or_zero();
                let jitter = if p_in_cloud {
                    0.24
                } else if e.is_named_ace {
                    0.048
                } else {
                    0.078
                };
                let bolt_dmg = if e.is_named_ace {
                    10.5
                } else if matches!(e.class, EnemyClass::HeavyGunship | EnemyClass::MandoBasilisk) {
                    10.0
                } else {
                    7.5
                };
                let aim = (to_lead
                    + Vec3::new(
                        (e.phase * 13.7 + self.elapsed * 2.1).sin() * jitter,
                        (e.phase * 9.3 - self.elapsed * 1.7).cos() * jitter,
                        0.0,
                    ))
                    .normalize_or_zero();
                new_bolts.push(SpaceBolt {
                    pos: e.pos + aim * 5.2,
                    vel: aim * BOLT_SPEED_ENEMY,
                    ttl: 2.35,
                    from_player: false,
                    from_wingman: false,
                    from_neutral: false,
                    damage: bolt_dmg,
                    color: [1.0, 0.16, 0.20],
                    length: 5.8,
                });
                play_sith_fire = true;
                trigger_chaos_now = true;
            }

            // Telegraphed, Staggered Hostile Homing Missiles (max 2 live at once, 3.4s global launch stagger!):
            // Pre-launch 0.85s lock warning blocks ALL launches via enemy_missile_stagger_cd so no second fighter
            // can bypass the warning; breaking out of their nose cone during those 0.85s cancels the launch!
            if self.player_detected
                && !ambush_stunned
                && !p_in_cloud
                && active_enemy_missiles < 2
                && self.enemy_missile_stagger_cd <= 0.0
                && e.missile_cd <= 0.0
                && dist > 165.0
                && dist < 600.0
                && to_p.dot(vdir) > 0.72
            {
                if self.incoming_lock_warning_s <= 0.0 {
                    // Telegraph radar lock tone 0.85s BEFORE launching (+0.40s fire window before lock expires)!
                    self.incoming_lock_warning_s = 1.25;
                    self.enemy_missile_stagger_cd = 0.85;
                    if self.live_audio {
                        play_space_sfx("as_el_cnsbeep_06", 96);
                    }
                } else {
                    e.missile_cd = if e.is_named_ace {
                        9.5
                    } else if matches!(e.class, EnemyClass::HeavyGunship | EnemyClass::MandoBasilisk) {
                        11.5
                    } else {
                        16.0
                    };
                    self.enemy_missile_stagger_cd = 3.4;
                    self.incoming_lock_warning_s = 0.0;
                    active_enemy_missiles += 1;
                    new_missiles.push(GuidedMissile {
                        pos: e.pos + vdir * 5.5,
                        vel: vdir * 175.0,
                        ttl: 6.8,
                        age: 0.0,
                        from_player: false,
                        from_neutral: false,
                        kind: OrdnanceKind::Concussion,
                        target: None,
                        target_player: true,
                        decoyed: false,
                        was_close_threat: false,
                        speed: 248.0,
                        max_turn_accel: 32.0,
                        damage: if e.is_named_ace { 28.0 } else { 22.0 },
                        splash_radius: 12.0,
                        trail: Vec::with_capacity(24),
                    });
                    trigger_chaos_now = true;
                }
            }
        }

        // Capital Warship heavy turbolaser broadsides & missile batteries
        if !self.capital.destroyed {
            if self.capital.shield_gen_alive() && self.capital.shield < self.capital.max_shield {
                self.capital.shield = (self.capital.shield + 6.5 * dt).min(self.capital.max_shield);
            }
            let cap_hostile_to_player =
                (self.capital.iff == ShipIff::Hostile || self.capital.attacked_by_player)
                    && self.player_detected
                    && !ambush_stunned;
            let cap_in_chaos = self.capital.iff == ShipIff::Neutral && chaos_active;
            let boss_overdrive = self.mission == StarfighterMission::UnknownRegionsVanguard && self.boss_phase >= 4;
            let sensors_alive = self.capital.subsystems.iter().any(|s| s.alive && matches!(s.kind, SubsystemKind::BridgeTower | SubsystemKind::SensorArray));
            for i in 0..self.capital.subsystems.len() {
                if !self.capital.subsystems[i].alive {
                    // Destroyed warship pieces continuously vent burning hull-breach embers & soot plumes!
                    self.capital.subsystems[i].fire_cd -= dt;
                    if self.capital.subsystems[i].fire_cd <= 0.0 {
                        self.capital.subsystems[i].fire_cd = 0.22;
                        let wp = self.capital.subsystem_world_pos(i);
                        let t = self.elapsed * 5.7 + i as f32 * 2.1;
                        let drift = Vec3::new(t.sin() * 7.0, 8.0 + t.cos().abs() * 6.0, (t * 1.4).cos() * 7.0);
                        self.fire_puffs.push(FireSmokePuff {
                            pos: wp,
                            vel: drift,
                            age: 0.0,
                            max_age: 1.45,
                            radius: 6.5,
                            color: [1.0, 0.44, 0.10],
                            dark_smoke: (i + (self.elapsed * 4.0) as usize).is_multiple_of(2),
                        });
                    }
                    continue;
                }
                let kind = self.capital.subsystems[i].kind;
                let wp = self.capital.subsystem_world_pos(i);
                let dist = wp.distance(ppos);
                let sub = &mut self.capital.subsystems[i];
                sub.fire_cd -= dt;
                sub.missile_cd -= dt;
                if matches!(kind, SubsystemKind::PortTurbolaser | SubsystemKind::StarboardTurbolaser | SubsystemKind::BridgeTower)
                    && sub.fire_cd <= 0.0
                {
                    if cap_hostile_to_player && dist < 940.0 {
                        let sensor_pen = if sensors_alive { 1.0 } else { 1.65 };
                        let base_cd = if boss_overdrive { 0.85 } else { 1.25 };
                        sub.fire_cd = (if p_in_cloud { base_cd * 2.4 } else { base_cd }) * sensor_pen;
                        let lead = ppos + pvel * ((dist / 305.0).min(0.95) * 0.60);
                        let dir = (lead - wp).normalize_or_zero();
                        new_bolts.push(SpaceBolt {
                            pos: wp + dir * 10.0,
                            vel: dir * 305.0,
                            ttl: 3.1,
                            from_player: false,
                            from_wingman: false,
                            from_neutral: false,
                            damage: if boss_overdrive { 18.0 } else { 15.0 },
                            color: [1.0, 0.24, 0.14],
                            length: 8.8,
                        });
                    } else if cap_in_chaos {
                        // Neutral Hammerhead cruiser blasts dramatic turbolaser broadsides into the orbital chaos!
                        sub.fire_cd = 0.65;
                        if let Some(&(_, opos, _, _)) = enemy_positions
                            .iter()
                            .filter(|&&(_, _, al, is_orb)| al && is_orb)
                            .nth((i + (self.elapsed as usize)) % 10)
                        {
                            let dir = (opos - wp).normalize_or_zero();
                            new_bolts.push(SpaceBolt {
                                pos: wp + dir * 12.0,
                                vel: dir * 265.0,
                                ttl: 3.0,
                                from_player: false,
                                from_wingman: false,
                                from_neutral: true,
                                damage: 14.0,
                                color: if i % 2 == 0 { [0.24, 0.82, 1.0] } else { [1.0, 0.26, 0.18] },
                                length: 9.2,
                            });
                        }
                    }
                }
                if cap_hostile_to_player
                    && !p_in_cloud
                    && active_enemy_missiles < 2
                    && self.enemy_missile_stagger_cd <= 0.0
                    && kind == SubsystemKind::BridgeTower
                    && sub.missile_cd <= 0.0
                    && dist < 1020.0
                    && dist > 170.0
                {
                    if self.incoming_lock_warning_s <= 0.0 {
                        self.incoming_lock_warning_s = 1.25;
                        self.enemy_missile_stagger_cd = 0.85;
                        if self.live_audio {
                            play_space_sfx("as_el_cnsbeep_06", 96);
                        }
                    } else {
                        sub.missile_cd = if boss_overdrive { 7.5 } else { 10.5 };
                        self.enemy_missile_stagger_cd = 3.6;
                        self.incoming_lock_warning_s = 0.0;
                        active_enemy_missiles += 1;
                        let dir = (ppos - wp).normalize_or_zero();
                        new_missiles.push(GuidedMissile {
                            pos: wp + Vec3::Y * 8.0,
                            vel: dir * 170.0,
                            ttl: 7.4,
                            age: 0.0,
                            from_player: false,
                            from_neutral: false,
                            kind: OrdnanceKind::Concussion,
                            target: None,
                            target_player: true,
                            decoyed: false,
                            was_close_threat: false,
                            speed: 245.0,
                            max_turn_accel: 30.0,
                            damage: 28.0,
                            splash_radius: 14.0,
                            trail: Vec::with_capacity(24),
                        });
                    }
                }
            }
        }

        // Capital Warship Cascading Secondary-Explosion Death Sequence!
        if self.capital.dying {
            self.capital.dying_timer -= dt;
            self.capital.dying_blast_cd -= dt;
            self.capital.dying_roll += dt * 0.24;
            self.capital.orient = (self.capital.orient * Quat::from_rotation_z(dt * 0.22)).normalize();
            if self.capital.dying_blast_cd <= 0.0 {
                self.capital.dying_blast_cd = 0.26;
                let t = self.elapsed * 7.3;
                let local_off = Vec3::new(
                    (t * 2.1).sin() * self.capital.width * 0.34,
                    (t * 3.3).cos() * self.capital.height * 0.30,
                    (t * 1.7).sin() * self.capital.length * 0.38,
                );
                let bpos = self.capital.pos + self.capital.orient * local_off;
                final_detonations.push((bpos, Vec3::ZERO, 34.0, 6, [1.0, 0.56, 0.16]));
            }
            if self.capital.dying_timer <= 0.0 {
                self.capital.dying = false;
                final_detonations.push((self.capital.pos, Vec3::ZERO, 96.0, 26, [0.48, 0.92, 1.0]));
            }
        }

        // Trigger all completed death-spiral & capital-collapse detonations (with 3D Shockwave Rings!)
        for (dpos, dvel, drad, dchunks, dcol) in final_detonations {
            self.spawn_explosion_and_debris(dpos, dvel, drad, dchunks, dcol);
            if self.live_audio {
                play_space_sfx("cs_conduitexpl", 116);
            }
        }

        self.bolts.extend(new_bolts);
        self.missiles.extend(new_missiles);
        self.flares.extend(new_ace_flares);
        if let Some((sp, tx, col, ttl)) = ace_radio {
            self.say(sp, tx, col, ttl);
        }
        if trigger_chaos_now {
            self.trigger_onderon_chaos();
        }
        if self.live_audio {
            if play_flyby {
                let s = match (self.elapsed as usize) % 4 {
                    0 => "mgs_sithfly1",
                    1 => "mgs_sithfly2",
                    2 => "mgs_sithfly3",
                    _ => "mgs_sithfly4",
                };
                play_space_sfx(s, 108);
            }
            if play_sith_fire {
                play_space_sfx("mgs_sith_fire", 62);
            }
        }
    }

    /// Drives the Telos Asteroid Belt TSF Ambush convoy AI:
    /// - Armed Exchange Supply Frigates cruise through the belt firing defense turrets & concussion missiles
    /// - Precision weapon hits disarm frigates without destroying hulls; morale breaks & fighters flee!
    /// - Escort phase guides disarmed frigates into Telos TSF Arrest Corridor against a late Exchange cleanup wing
    /// - Purple Undivided Docking Clamp lets the Exile spare fleeing fighters & board *"Iron Ledger"*!
    /// - Dark Side hull destruction spawns glowing 3D Contraband Pods to scoop!
    fn step_telos_ambush(&mut self, dt: f32, enemy_dt: f32) {
        if self.phase != CombatPhase::Active {
            return;
        }
        let ppos = self.player_pos;
        let pvel = self.player_vel;
        let p_in_cloud = self.in_cloud_cover;
        let mut new_bolts = Vec::new();
        let mut new_missiles = Vec::new();
        let mut final_blasts: Vec<(Vec3, f32, usize, [f32; 3])> = Vec::new();

        // 1. Step each Supply Frigate's flight path, defense turrets, missile launchers & death collapse
        let arrest_pos = self
            .telos_arrest_zone
            .map_or(Vec3::new(-180.0, 125.0, -780.0), |(p, _)| p);

        for fi in 0..self.supply_frigates.len() {
            if self.supply_frigates[fi].dying {
                let f = &mut self.supply_frigates[fi];
                f.dying_timer -= enemy_dt;
                f.dying_blast_cd -= enemy_dt;
                f.orient = (f.orient * Quat::from_rotation_z(enemy_dt * 0.42)).normalize();
                if f.dying_blast_cd <= 0.0 {
                    f.dying_blast_cd = 0.25;
                    let t = self.elapsed * 6.9 + fi as f32 * 2.4;
                    let off = Vec3::new(t.sin() * 14.0, (t * 1.4).cos() * 9.0, (t * 0.8).cos() * 16.0);
                    final_blasts.push((f.pos + off, 24.0, 6, [1.0, 0.52, 0.14]));
                }
                if f.dying_timer <= 0.0 {
                    f.dying = false;
                    final_blasts.push((f.pos, 52.0, 16, [1.0, 0.44, 0.14]));
                }
                continue;
            }
            if self.supply_frigates[fi].destroyed || self.supply_frigates[fi].escaped {
                continue;
            }
            let f = &mut self.supply_frigates[fi];
            if !f.disarmed && f.shield < f.max_shield {
                f.shield = (f.shield + 2.2 * enemy_dt).min(f.max_shield);
            }

            // Frigate steering: Escort -> Telos TSF Arrest Corridor; Flee -> outer belt; Engage -> slow smuggling cruise!
            let (desired_dir, base_spd) = if self.ambush_phase == AmbushPhase::EscortToTelos && f.disarmed {
                let slot_off = Vec3::new(if fi == 0 { -28.0 } else { 28.0 }, 0.0, 0.0);
                ((arrest_pos + slot_off - f.pos).normalize_or_zero(), 68.0)
            } else if f.fleeing {
                ((f.pos - Vec3::new(0.0, 0.0, -360.0)).normalize_or_zero(), 72.0)
            } else if f.disarmed {
                // Disarmed & surrendered: holding slow station keeping awaiting escort or boarding!
                let drift = Vec3::new(((self.elapsed * 0.15) + fi as f32).sin() * 0.15, 0.0, -0.98).normalize();
                (drift, 14.0)
            } else {
                // Slow convoy weave through the Telos asteroid lane (centered around standoff spawn at -1,120m!)
                let lane_center = Vec3::new(if fi == 0 { -115.0 } else { 138.0 }, if fi == 0 { 22.0 } else { -16.0 }, -1120.0);
                let rel = f.pos - lane_center;
                let tang = Vec3::new(-rel.z, 0.0, rel.x).normalize_or_zero();
                let rad_pull = if rel.length() > 160.0 { -rel.normalize_or_zero() * 0.65 } else { Vec3::ZERO };
                ((tang + rad_pull).normalize_or_zero(), 26.0)
            };
            f.vel = f.vel.lerp(desired_dir * base_spd, (1.1 * enemy_dt).min(1.0));
            f.pos += f.vel * enemy_dt;
            let vdir = f.vel.normalize_or_zero();
            if vdir.length_squared() > 0.01 {
                f.orient = smooth_orient_along(f.orient, vdir, 0.0, 1.4, enemy_dt);
            }

            if f.fleeing && f.pos.distance(Vec3::new(0.0, 0.0, -1120.0)) > 1150.0 {
                f.escaped = true;
                continue;
            }
            if self.ambush_phase == AmbushPhase::EscortToTelos
                && f.disarmed
                && f.pos.distance(arrest_pos) < 155.0
            {
                f.escorted_safe = true;
            }

            // Active Defense Turrets & Missile Launchers on armed supply frigates (respect Stealth & global stagger!)
            let live_enemy_msls = self
                .missiles
                .iter()
                .filter(|m| !m.from_player && m.target_player && !m.decoyed)
                .count()
                + new_missiles.len();
            if !f.disarmed && !f.fleeing && self.player_detected && self.stealth_ambush_timer <= 0.0 {
                for hi in 0..f.hardpoints.len() {
                    let wp = f.hardpoint_world_pos(hi);
                    let hp = &mut f.hardpoints[hi];
                    if !hp.alive {
                        continue;
                    }
                    let dist = wp.distance(ppos);
                    match hp.kind {
                        HardpointKind::DefenseTurret => {
                            hp.fire_cd -= enemy_dt;
                            if hp.fire_cd <= 0.0 && dist < 460.0 {
                                hp.fire_cd = if p_in_cloud { 3.0 } else { 1.75 };
                                let lead = ppos + pvel * ((dist / 250.0).min(0.8) * 0.55);
                                let dir = (lead - wp).normalize_or_zero();
                                new_bolts.push(SpaceBolt {
                                    pos: wp + dir * 4.5,
                                    vel: dir * 250.0,
                                    ttl: 2.5,
                                    from_player: false,
                                    from_wingman: false,
                                    from_neutral: false,
                                    damage: 7.5,
                                    color: [1.0, 0.28, 0.16],
                                    length: 5.8,
                                });
                            }
                        }
                        HardpointKind::MissileLauncher => {
                            hp.missile_cd -= enemy_dt;
                            if !p_in_cloud
                                && live_enemy_msls < 2
                                && self.enemy_missile_stagger_cd <= 0.0
                                && hp.missile_cd <= 0.0
                                && dist > 155.0
                                && dist < 540.0
                            {
                                if self.incoming_lock_warning_s <= 0.0 {
                                    self.incoming_lock_warning_s = 1.25;
                                    self.enemy_missile_stagger_cd = 0.85;
                                    if self.live_audio {
                                        play_space_sfx("as_el_cnsbeep_06", 96);
                                    }
                                } else {
                                    hp.missile_cd = 13.5;
                                    self.enemy_missile_stagger_cd = 3.4;
                                    self.incoming_lock_warning_s = 0.0;
                                    let dir = (ppos - wp).normalize_or_zero();
                                    new_missiles.push(GuidedMissile {
                                        pos: wp + Vec3::Y * 4.0 + dir * 5.0,
                                        vel: dir * 160.0,
                                        ttl: 6.4,
                                        age: 0.0,
                                        from_player: false,
                                        from_neutral: false,
                                        kind: OrdnanceKind::Concussion,
                                        target: None,
                                        target_player: true,
                                        decoyed: false,
                                        was_close_threat: false,
                                        speed: 235.0,
                                        max_turn_accel: 26.0,
                                        damage: 20.0,
                                        splash_radius: 12.0,
                                        trail: Vec::with_capacity(24),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        self.bolts.extend(new_bolts);
        self.missiles.extend(new_missiles);
        for (bpos, rad, chunks, col) in final_blasts {
            self.spawn_explosion_and_debris(bpos, Vec3::ZERO, rad, chunks, col);
            if self.live_audio {
                play_space_sfx("cs_conduitexpl", 114);
            }
        }

        // 2. Step Floating Contraband Pods (Dark Side Plunder tractor pickup within 95 m!)
        for pod in &mut self.contraband_pods {
            if pod.collected {
                continue;
            }
            pod.pos += pod.vel * dt;
            pod.vel *= (1.0 - 0.55 * dt).max(0.0);
            pod.rot += dt * 1.4;
            if pod.pos.distance(ppos) < 95.0 {
                pod.collected = true;
                self.contraband_collected = self.contraband_collected.saturating_add(1);
                self.loot_credits = self.loot_credits.saturating_add(pod.value_cr);
                self.loadout.credits = self.loadout.credits.saturating_add(pod.value_cr);
                self.score += 350;
                self.loot_banner = Some((
                    format!("ILLEGAL EXCHANGE CONTRABAND COLLECTED (+{} CR)", pod.value_cr),
                    3.2,
                ));
                if self.live_audio {
                    play_space_sfx("as_el_medbeep_04", 104);
                }
            }
        }

        // 3. Disarm Milestone Alert: once all intact frigates are disarmed while escort fighters remain,
        //    remind the player to clear all escort fighters to board Iron Ledger unimpeded!
        let intact_frigates = self.intact_frigates_count();
        let weapons_left = self.total_frigate_weapons_alive();
        let fighters_alive = self.alive_hostile_fighters_count();

        if !self.convoy_morale_broken
            && self.ambush_phase == AmbushPhase::Engage
            && ((intact_frigates > 0 && weapons_left == 0)
                || (self.disarmed_frigates_count() >= 1 && fighters_alive <= 4 && fighters_alive > 0))
        {
            self.convoy_morale_broken = true;
            self.say(
                "ATTON",
                "CARGO FRIGATES DISARMED! CLEAR OUT ALL ESCORT FIGHTERS TO BOARD IRON LEDGER UNIMPEDED -- OR HIT [J] TO LET THEM FLEE!",
                [1.0, 0.80, 0.24],
                6.5,
            );
        }

        // 4. Unimpeded Flexible Boarding Umbilical Cockpit Docking Cone beside lead disarmed frigate ("IRON LEDGER"!)
        // Active in BOTH Engage & EscortToTelos as soon as all escort fighters & Scuttle Wing are eliminated!
        if self.can_trigger_undivided_board() {
            if let Some(lead_pos) = self
                .supply_frigates
                .iter()
                .find(|f| !f.destroyed && !f.escaped && f.disarmed)
                .map(|f| f.pos)
            {
                let dock_pt = self.telos_cockpit_dock_pos().unwrap_or(lead_pos);
                let d_dock = self.player_pos.distance(dock_pt).min(self.player_pos.distance(lead_pos));
                if d_dock < 125.0 {
                    self.boarding_lock_progress = (self.boarding_lock_progress + dt * 0.90).min(1.0);
                    if self.boarding_lock_progress >= 1.0 {
                        let _ = self.trigger_undivided_board();
                        return;
                    }
                } else {
                    self.boarding_lock_progress = (self.boarding_lock_progress - dt * 0.30).max(0.0);
                }
            }
        } else {
            self.boarding_lock_progress = 0.0;
        }

        // 5. Resolution & Phase Transitions!
        // Path 2 (Dark Side): ALL supply frigates destroyed AND all fighters eliminated!
        if intact_frigates == 0 && fighters_alive == 0 {
            self.finish_telos_ambush(AmbushResolution::DarkSidePlunder);
            return;
        }

        // Path 1 (Standard TSF Escort / Boarding Window): All intact frigates (>= 1) disarmed AND initial fighters cleared!
        if self.ambush_phase == AmbushPhase::Engage
            && intact_frigates >= 1
            && weapons_left == 0
            && fighters_alive == 0
        {
            self.ambush_phase = AmbushPhase::EscortToTelos;
            if !self.escort_wave_spawned {
                self.escort_wave_spawned = true;
                // Spawn a 3-fighter Exchange Scuttle Wing trying to silence the captured crew before you board!
                for k in 0..3 {
                    let id = self.enemies.len();
                    let pos = Vec3::new(-120.0 + k as f32 * 120.0, 58.0 - k as f32 * 24.0, -640.0);
                    self.enemies.push(EnemyCraft {
                        id,
                        callsign: "EXCHANGE SCUTTLE WING",
                        class: EnemyClass::ExchangeFighter,
                        iff: ShipIff::Hostile,
                        is_named_ace: false,
                        fleeing: false,
                        escaped: false,
                        ace_flare_cd: 0.0,
                        ace_taunt_done: false,
                        attacked_by_player: false,
                        crossfire_target: None,
                        pos,
                        vel: Vec3::new(0.0, -10.0, 92.0),
                        orient: Quat::IDENTITY,
                        hp: 76.0,
                        max_hp: 76.0,
                        shield: 32.0,
                        max_shield: 32.0,
                        fire_cd: 1.4 + k as f32 * 0.5,
                        missile_cd: 9.0,
                        phase: k as f32 * 1.4,
                        behavior: AiBehavior::Intercept,
                        behavior_timer: 3.0,
                        flyby_cd: 0.0,
                        smoke_timer: 0.0,
                        alive: true,
                        dying: false,
                        dying_timer: 0.0,
                        dying_spin: Vec3::ZERO,
                        death_trail: Vec::new(),
                        fire_emit_cd: 0.0,
                    });
                }
            }
            self.say(
                "TSF CONTROL",
                "INCOMING EXCHANGE SCUTTLE WING! CLEAR THOSE LAST 3 FIGHTERS TO BOARD IRON LEDGER UNIMPEDED OR ESCORT THE CONVOY TO TELOS TSF!",
                [0.24, 0.96, 1.0],
                6.5,
            );
        }

        if self.ambush_phase == AmbushPhase::EscortToTelos {
            let lead_pos = self
                .supply_frigates
                .iter()
                .find(|f| !f.destroyed && !f.escaped)
                .map_or(arrest_pos, |f| f.pos);
            let near_convoy = self.player_pos.distance(lead_pos) < 320.0;
            let rate = if near_convoy { 0.048 } else { 0.025 };
            let any_reached = self.supply_frigates.iter().any(|f| !f.destroyed && f.escorted_safe);
            // Don't prematurely end in TSF Escort while the Exile is actively locking boarding clamps onto Iron Ledger,
            // and cap escort progress at 45% while Scuttle Wing fighters are still alive so clearing the final fighter
            // ALWAYS leaves a clean ~12-20s window to fly into Iron Ledger's purple boarding ring (or hit [K]/Start+LB)!
            let fighters_now = self.alive_hostile_fighters_count();
            let max_escort = if fighters_now > 0 { 0.45 } else { 1.0 };
            if self.boarding_lock_progress <= 0.02 {
                self.escort_progress = (self.escort_progress + dt * rate).min(max_escort);
                if (self.escort_progress >= 1.0 || (any_reached && self.escort_progress >= 0.85))
                    && fighters_now == 0
                {
                    self.finish_telos_ambush(AmbushResolution::StandardTsfEscort);
                }
            }
        }
    }

    fn spawn_boss_repair_drones(&mut self) {
        self.mission_obj.repair_drones_spawned = true;
        let cpos = self.capital.pos;
        let drone_specs = [
            ("SITH REPAIR DRONE-1", 0.3f32, 165.0f32, 26.0f32),
            ("SITH REPAIR DRONE-2", 1.85, 175.0, -24.0),
            ("SITH REPAIR DRONE-3", 3.45, 165.0, 22.0),
            ("SITH REPAIR DRONE-4", 5.02, 175.0, -28.0),
        ];
        for (label, ang, rad, dy) in drone_specs {
            let id = self.mission_obj.nodes.len();
            self.mission_obj.nodes.push(MissionNode {
                id,
                kind: MissionNodeKind::SithRepairDrone,
                label,
                pos: cpos + Vec3::new(ang.cos() * rad, dy, ang.sin() * rad),
                vel: Vec3::ZERO,
                anchor_enemy: None,
                anchor_capital: true,
                local_offset: Vec3::new(0.0, dy, 0.0),
                orbit_angle: ang,
                orbit_radius: rad,
                orbit_speed: 0.42,
                radius: 13.5,
                hp: 95.0,
                max_hp: 95.0,
                shield: 40.0,
                max_shield: 40.0,
                alive: true,
                target_ship: None,
                sweep_progress: 0.0,
            });
        }
    }

    fn expose_boss_reactor_core(&mut self) {
        if self.mission_obj.boss_core_exposed {
            return;
        }
        self.mission_obj.boss_core_exposed = true;
        let id = self.mission_obj.nodes.len();
        let off = Vec3::new(0.0, -22.0, 10.0);
        self.mission_obj.nodes.push(MissionNode {
            id,
            kind: MissionNodeKind::ExposedReactorCore,
            label: "HYPERMATTER REACTOR CORE",
            pos: self.capital.pos + self.capital.orient * off,
            vel: Vec3::ZERO,
            anchor_enemy: None,
            anchor_capital: true,
            local_offset: off,
            orbit_angle: 0.0,
            orbit_radius: 0.0,
            orbit_speed: 0.0,
            radius: 22.0,
            hp: 950.0,
            max_hp: 950.0,
            shield: 0.0,
            max_shield: 0.0,
            alive: true,
            target_ship: None,
            sweep_progress: 0.0,
        });
    }

    /// Applies weapon damage to any bespoke interactive mission setpiece node (Fuel Pocket,
    /// Gravity-Well Pylon, Capital Torpedo, Kandosii Heat Vent, Hutt Sensor Buoy, Yacht Vault Clamp,
    /// EMP Cloak Relay, Stasis Mine, Sith Resonance Obelisk, Repair Drone, or Exposed Reactor Core).
    pub fn damage_mission_node(&mut self, idx: usize, dmg: f32, is_heavy_ord: bool, from_player: bool) {
        let Some(node) = self.mission_obj.nodes.get(idx) else { return };
        if !node.alive {
            return;
        }
        let kind = node.kind;
        let npos = node.pos;

        // Dxun Kandosii Ventral Trench Run: require close ventral trench approach (<= 165m or below belly)!
        if kind == MissionNodeKind::KandosiiHeatVent && from_player {
            let dist = self.player_pos.distance(npos);
            let below_belly = self.player_pos.y < self.capital.pos.y + 12.0;
            if dist > 240.0 && !below_belly {
                self.explosions.push(ExplosionFx {
                    pos: npos,
                    age: 0.0,
                    max_age: 0.25,
                    max_radius: 8.5,
                    color: [1.0, 0.65, 0.20],
                });
                self.say(
                    "BAO-DUR",
                    "STANDOFF FIRE GLANCED OFF THE TRENCH BAFFLES -- DIVE UNDER THE KANDOSII WITHIN 165M TO TAG HER VENTS!",
                    [1.0, 0.66, 0.24],
                    3.2,
                );
                return;
            }
        }

        // Exchange Shadow Fleet: hitting an alive Cloak Relay with Heavy Ion Pulse immediately triggers an EMP De-Cloak!
        let ion_relay_bonus = kind == MissionNodeKind::CloakRelay && is_heavy_ord;
        let eff_dmg = if kind == MissionNodeKind::ExposedReactorCore && is_heavy_ord {
            dmg * 2.0
        } else if ion_relay_bonus {
            dmg * 1.65
        } else {
            dmg
        };

        let killed = {
            let n = &mut self.mission_obj.nodes[idx];
            let sh_abs = n.shield.min(eff_dmg);
            n.shield -= sh_abs;
            n.hp = (n.hp - (eff_dmg - sh_abs)).max(0.0);
            if n.hp <= 0.0 {
                n.alive = false;
                true
            } else {
                false
            }
        };

        if from_player {
            self.gun_hit_marker = 1.0;
            self.shots_hit += 1;
        }
        if !killed {
            if ion_relay_bonus && self.mission_obj.vision_cloaked {
                self.mission_obj.vision_cloaked = false;
                self.mission_obj.vision_exposed_timer = 18.0;
                self.say(
                    "BAO-DUR",
                    "ION PULSE DISRUPTED CLOAK RELAY! VISION DE-CLOAKED -- 1.5X CORE EXPOSURE ACTIVE!",
                    [0.24, 0.96, 1.0],
                    3.6,
                );
            }
            return;
        }

        self.kill_flash = 1.0;
        self.shake_trauma = (self.shake_trauma + 0.30).min(1.0);
        self.trigger_rumble(0.65, 0.80, 200);

        match kind {
            MissionNodeKind::FuelPocket => {
                self.mission_obj.fuel_pockets_detonated += 1;
                self.score += 300;
                self.spawn_explosion_and_debris(npos, Vec3::ZERO, 62.0, 10, [1.0, 0.72, 0.16]);
                self.shock_rings.push(ShockRingFx {
                    pos: npos,
                    axis: Vec3::Y,
                    age: 0.0,
                    max_age: 1.35,
                    max_radius: 185.0,
                    color: [0.55, 1.0, 0.28],
                });
                // 185m Chain-Reaction Blast: wipes nearby hostiles + blasts Exchange Salvage Cruiser!
                let hit_enemies: Vec<usize> = self
                    .enemies
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.alive && e.iff == ShipIff::Hostile && e.pos.distance(npos) <= 185.0)
                    .map(|(i, _)| i)
                    .collect();
                for ei in hit_enemies {
                    let was_alive = self.enemies[ei].alive;
                    self.damage_fighter(ei, 420.0, false, true);
                    if was_alive && !self.enemies[ei].alive {
                        self.mission_obj.fuel_chain_kills += 1;
                    }
                }
                if !self.capital.destroyed && self.capital.pos.distance(npos) <= 220.0 {
                    self.capital.shield = (self.capital.shield - 240.0).max(0.0);
                    self.capital.hull = (self.capital.hull - 420.0).max(0.0);
                    if self.capital.hull <= 0.0 {
                        self.capital.destroyed = true;
                        self.capital.dying = true;
                        self.capital.dying_timer = 3.2;
                        self.score += 1500;
                    }
                }
                // Hazard tension: untagged Republic Fuel Barges within 140m take 65% hull damage!
                let mut barge_warn = false;
                for b in &mut self.mission_obj.salvage_barges {
                    if !b.destroyed && !b.jumped_safe && b.pos.distance(npos) <= 140.0 {
                        b.hull = (b.hull - b.max_hull * 0.65).max(0.0);
                        barge_warn = true;
                        if b.hull <= 0.0 {
                            b.destroyed = true;
                        }
                    }
                }
                // Chain-detonate neighboring Fuel Pockets within 185m!
                let chain_pockets: Vec<usize> = self
                    .mission_obj
                    .nodes
                    .iter()
                    .enumerate()
                    .filter(|(ni, n)| *ni != idx && n.alive && n.kind == MissionNodeKind::FuelPocket && n.pos.distance(npos) <= 185.0)
                    .map(|(ni, _)| ni)
                    .collect();
                for ni in chain_pockets {
                    self.damage_mission_node(ni, 999.0, false, true);
                }
                if barge_warn {
                    self.say(
                        "BAO-DUR",
                        "CAREFUL! THAT FUEL POCKET BLAST SCORCHED A REPUBLIC SALVAGE BARGE -- LURE RAIDERS CLEAR OF THE BARGES!",
                        [1.0, 0.36, 0.22],
                        4.2,
                    );
                } else {
                    self.say(
                        "ATTON",
                        "BOOM!! PERAGIAN FUEL POCKET CHAIN-BLAST -- THAT COOKED EVERYTHING WITHIN 185 METERS!",
                        [1.0, 0.78, 0.22],
                        3.6,
                    );
                }
                if self.live_audio {
                    play_space_sfx("cs_conduitexpl", 118);
                }
            }
            MissionNodeKind::GravityWellPylon => {
                self.kills_subsystems += 1;
                self.score += 650;
                self.spawn_explosion_and_debris(npos, Vec3::ZERO, 34.0, 12, [0.58, 0.44, 1.0]);
                let left = self
                    .mission_obj
                    .nodes
                    .iter()
                    .filter(|n| n.alive && n.kind == MissionNodeKind::GravityWellPylon)
                    .count();
                if left == 0 {
                    self.say(
                        "RNS RESOLUTE",
                        "ALL 3 GRAVITY-WELL PYLONS SHATTERED! HYPERDRIVE CHARGING AT FULL RATE -- COVER US FOR JUMP!",
                        [0.26, 0.96, 1.0],
                        5.2,
                    );
                } else {
                    self.say(
                        "RNS RESOLUTE",
                        format!("INTERDICTOR PYLON DOWN -- {left} LEFT! HYPERDRIVE CAPACITORS SPINNING UP!"),
                        [0.32, 0.92, 1.0],
                        4.0,
                    );
                }
                if self.live_audio {
                    play_space_sfx("cs_conduitexpl", 116);
                }
            }
            MissionNodeKind::CapitalTorpedo => {
                self.mission_obj.torpedoes_intercepted += 1;
                self.score += 250;
                self.spawn_explosion_and_debris(npos, Vec3::ZERO, 18.0, 5, [1.0, 0.42, 0.16]);
                self.say(
                    "ATTON",
                    "TORPEDO INTERCEPTED! (+250 PTS) -- RNS RESOLUTE SHIELDS HOLDING!",
                    [0.28, 1.0, 0.68],
                    2.8,
                );
                if self.live_audio {
                    play_space_sfx("mgs_sith_expl1", 108);
                }
            }
            MissionNodeKind::KandosiiHeatVent => {
                self.mission_obj.kandosii_vents_tagged += 1;
                self.mission_obj.honor_score += 250;
                self.kills_subsystems += 1;
                self.score += 650;
                self.spawn_explosion_and_debris(npos, Vec3::ZERO, 26.0, 10, [1.0, 0.56, 0.16]);
                let tagged = self.mission_obj.kandosii_vents_tagged;
                if tagged >= 3 {
                    self.mission_obj.kandosii_dorsal_armored = false;
                    self.say(
                        "MANDALORE",
                        "ALL 3 KANDOSII VENTRAL HEAT VENTS TAGGED! BESKAR PLATING OVERHEATED -- FINE TRENCH FLYING, JETII!",
                        [1.0, 0.76, 0.24],
                        5.2,
                    );
                } else {
                    self.say(
                        "MANDALORE",
                        format!("VENTRAL HEAT VENT {tagged}/3 TAGGED! (+250 HONOR) -- KEEP LOW IN THE TRENCH!"),
                        [1.0, 0.58, 0.22],
                        3.6,
                    );
                }
                if self.live_audio {
                    play_space_sfx("cs_conduitexpl", 114);
                }
            }
            MissionNodeKind::HuttSensorBuoy => {
                self.mission_obj.buoys_silenced += 1;
                self.score += 150;
                self.spawn_explosion_and_debris(npos, Vec3::ZERO, 16.0, 6, [1.0, 0.82, 0.24]);
                let done = self.mission_obj.buoys_silenced;
                self.say(
                    "ATTON",
                    format!("HUTT SENSOR BUOY SILENCED ({done}/4) -- GRAB THOSE YACHT VAULT CLAMPS!"),
                    [1.0, 0.84, 0.28],
                    3.0,
                );
                if self.live_audio {
                    play_space_sfx("mgs_sith_expl2", 104);
                }
            }
            MissionNodeKind::YachtVaultClamp => {
                self.mission_obj.clamps_popped += 1;
                self.kills_subsystems += 1;
                self.score += 500;
                self.spawn_explosion_and_debris(npos, Vec3::ZERO, 18.0, 6, [1.0, 0.84, 0.22]);
                // Eject a shimmering Telos Fuel Bearer-Bond Pod (+600 CR) from the yacht belly!
                let eject_vel = Vec3::new(
                    ((idx as f32) - 1.0) * 14.0,
                    -22.0,
                    12.0,
                );
                self.mission_obj.cargo_pods.push(MissionCargoPod {
                    label: "TELOS FUEL BEARER-BOND",
                    pos: npos + Vec3::new(0.0, -8.0, 0.0),
                    vel: eject_vel,
                    rot: idx as f32,
                    value_cr: 600,
                    collected: false,
                    color: [1.0, 0.84, 0.22],
                });
                let popped = self.mission_obj.clamps_popped;
                if popped >= 3 {
                    self.mission_obj.extraction_ring = Some((Vec3::new(850.0, 95.0, -1550.0), 160.0));
                    self.say(
                        "ATTON",
                        "ALL 3 VAULT CLAMPS SEVERED! SCOOP THE BEARER-BONDS AND SPRINT FOR THE GOLD HYPERSPACE EXTRACTION RING!",
                        [1.0, 0.88, 0.24],
                        5.6,
                    );
                } else {
                    self.say(
                        "ATTON",
                        format!("VAULT CLAMP {popped}/3 SNAPPED! FUEL BEARER-BOND POD DROPPING -- TRACTOR IT IN!"),
                        [1.0, 0.84, 0.26],
                        3.6,
                    );
                }
                if self.live_audio {
                    play_space_sfx("cs_conduitexpl", 112);
                }
            }
            MissionNodeKind::CloakRelay => {
                self.mission_obj.relays_destroyed += 1;
                self.mission_obj.vision_cloaked = false;
                self.mission_obj.vision_exposed_timer = 30.0;
                self.kills_subsystems += 1;
                self.score += 650;
                self.spawn_explosion_and_debris(npos, Vec3::ZERO, 32.0, 10, [0.24, 0.94, 1.0]);
                self.shock_rings.push(ShockRingFx {
                    pos: npos,
                    axis: Vec3::Y,
                    age: 0.0,
                    max_age: 1.25,
                    max_radius: 450.0,
                    color: [0.24, 0.94, 1.0],
                });
                let done = self.mission_obj.relays_destroyed;
                if done >= 3 {
                    self.say(
                        "G0-T0",
                        "ALL 3 CLOAK RELAYS SHATTERED! VISION'S STYGIUM MATRIX IS PERMANENTLY DEAD -- FINISH THE FLAGSHIP (1.5X CORE DMG)!",
                        [0.26, 0.98, 0.84],
                        5.4,
                    );
                } else {
                    self.say(
                        "BAO-DUR",
                        format!("EMP DE-CLOAK BURST ({done}/3 RELAYS)! VISION EXPOSED FOR 30S AT 1.5X DAMAGE -- HIT HER HARD!"),
                        [0.24, 0.96, 1.0],
                        4.6,
                    );
                }
                if self.live_audio {
                    play_space_sfx("cs_orbitallaser", 116);
                }
            }
            MissionNodeKind::StasisMine => {
                self.score += 100;
                self.spawn_explosion_and_debris(npos, Vec3::ZERO, 15.0, 5, [0.24, 1.0, 0.56]);
                if self.live_audio {
                    play_space_sfx("mgs_sith_expl3", 98);
                }
            }
            MissionNodeKind::ResonanceObelisk => {
                self.mission_obj.obelisks_shattered += 1;
                self.kills_subsystems += 1;
                self.score += 550;
                self.spawn_explosion_and_debris(npos, Vec3::ZERO, 34.0, 12, [0.86, 0.28, 1.0]);
                let done = self.mission_obj.obelisks_shattered;
                if done >= 3 {
                    self.score += 900;
                    if self.boss_phase < 2 {
                        self.boss_phase = 2;
                    }
                    self.say(
                        "BAO-DUR",
                        "ALL 3 SITH RESONANCE OBELISKS SHATTERED! BATTLE-MEDITATION PHASE LOCK DOWN -- CENTURION VULNERABLE!",
                        [0.82, 0.44, 1.0],
                        5.4,
                    );
                } else {
                    self.say(
                        "BAO-DUR",
                        format!("SITH RESONANCE OBELISK {done}/3 SHATTERED! PHASE-LOCK FIELD WEAKENING!"),
                        [0.84, 0.42, 1.0],
                        3.6,
                    );
                }
                if self.live_audio {
                    play_space_sfx("cs_conduitexpl", 116);
                }
            }
            MissionNodeKind::SithRepairDrone => {
                self.mission_obj.repair_drones_killed += 1;
                self.score += 300;
                self.spawn_explosion_and_debris(npos, Vec3::ZERO, 16.0, 6, [0.44, 1.0, 0.52]);
                let left = self
                    .mission_obj
                    .nodes
                    .iter()
                    .filter(|n| n.alive && n.kind == MissionNodeKind::SithRepairDrone)
                    .count();
                if left == 0 {
                    self.say(
                        "ATTON",
                        "ALL SITH REPAIR DRONES SCRAPPED! CENTURION HULL REGENERATION STOPPED!",
                        [0.34, 1.0, 0.64],
                        3.8,
                    );
                }
                if self.live_audio {
                    play_space_sfx("mgs_sith_expl1", 104);
                }
            }
            MissionNodeKind::ExposedReactorCore => {
                self.kills_subsystems += 1;
                self.score += 2500;
                self.capital.hull = 0.0;
                self.capital.shield = 0.0;
                self.capital.destroyed = true;
                self.capital.dying = true;
                self.capital.dying_timer = 3.8;
                self.capital.dying_blast_cd = 0.0;
                for s in &mut self.capital.subsystems {
                    s.alive = false;
                }
                let cpos = self.capital.pos;
                self.spawn_explosion_and_debris(cpos, Vec3::ZERO, 88.0, 22, [0.46, 0.92, 1.0]);
                self.say(
                    "ATTON",
                    "DIRECT HIT INTO THE HYPERMATTER CORE!! CENTURION DREADNOUGHT GOING CRITICAL -- BREAK AWAY!!",
                    [0.36, 1.0, 0.72],
                    5.6,
                );
                if self.live_audio {
                    play_space_sfx("cs_conduitexpl", 120);
                }
            }
        }
    }

    /// Drives ALL mission-unique interactive mechanics for Missions 2-9 every active frame!
    fn step_mission_objectives(&mut self, dt: f32, enemy_dt: f32) {
        if self.phase != CombatPhase::Active {
            return;
        }
        let ppos = self.player_pos;
        let cap_pos = self.capital.pos;
        let cap_q = self.capital.orient;

        // 1. Update positions of attached / orbiting MissionNodes (Kandosii Vents, Vault Clamps, Obelisks, Relays, Pylons, Repair Drones, Reactor Core)
        for i in 0..self.mission_obj.nodes.len() {
            if !self.mission_obj.nodes[i].alive {
                continue;
            }
            let kind = self.mission_obj.nodes[i].kind;
            if kind == MissionNodeKind::CapitalTorpedo {
                let tgt = match self.mission_obj.nodes[i].target_ship {
                    Some(ei) => self.enemies.get(ei).filter(|e| e.alive).map(|e| e.pos),
                    None => (!self.capital.destroyed).then_some(cap_pos),
                };
                if let Some(tp) = tgt {
                    let cur = self.mission_obj.nodes[i].pos;
                    let dir = (tp - cur).normalize_or_zero();
                    self.mission_obj.nodes[i].vel = dir * 110.0;
                    self.mission_obj.nodes[i].pos += dir * (110.0 * enemy_dt);
                    if self.mission_obj.nodes[i].pos.distance(tp) < 38.0 {
                        let impact_pos = self.mission_obj.nodes[i].pos;
                        let target_ship = self.mission_obj.nodes[i].target_ship;
                        self.mission_obj.nodes[i].alive = false;
                        self.spawn_explosion_and_debris(impact_pos, Vec3::ZERO, 28.0, 8, [1.0, 0.30, 0.14]);
                        if let Some(ei) = target_ship {
                            self.damage_fighter(ei, 160.0, false, false);
                        } else if !self.capital.destroyed {
                            let sh = self.capital.shield.min(180.0);
                            self.capital.shield -= sh;
                            self.capital.hull = (self.capital.hull - (180.0 - sh)).max(0.0);
                            if self.capital.hull <= 0.0 {
                                self.capital.destroyed = true;
                                self.capital.dying = true;
                                self.capital.dying_timer = 3.2;
                                self.won = false;
                                self.finished = true;
                                self.phase = CombatPhase::Outro;
                                self.outro_timer = 0.0;
                                self.say("ATTON", "RNS RESOLUTE TOOK TOO MANY TORPEDOES -- SHE'S GOING DOWN! ESCORT FAILED!", [1.0, 0.24, 0.22], 6.0);
                                return;
                            }
                        }
                    }
                } else {
                    self.mission_obj.nodes[i].alive = false;
                }
            } else if let Some(ei) = self.mission_obj.nodes[i].anchor_enemy {
                if let Some(e) = self.enemies.get(ei) && e.alive {
                    let off = self.mission_obj.nodes[i].local_offset;
                    self.mission_obj.nodes[i].pos = e.pos + e.orient * off;
                    self.mission_obj.nodes[i].vel = e.vel;
                } else {
                    self.mission_obj.nodes[i].alive = false;
                }
            } else if self.mission_obj.nodes[i].anchor_capital {
                if self.capital.destroyed {
                    self.mission_obj.nodes[i].alive = false;
                } else if self.mission_obj.nodes[i].orbit_radius > 1.0 {
                    let n = &mut self.mission_obj.nodes[i];
                    n.orbit_angle = (n.orbit_angle + n.orbit_speed * enemy_dt) % TAU;
                    let r = n.orbit_radius;
                    let dy = n.local_offset.y;
                    let next_p = cap_pos + Vec3::new(n.orbit_angle.cos() * r, dy, n.orbit_angle.sin() * r);
                    if enemy_dt > 1e-4 {
                        n.vel = (next_p - n.pos) / enemy_dt;
                    }
                    n.pos = next_p;
                } else {
                    let off = self.mission_obj.nodes[i].local_offset;
                    self.mission_obj.nodes[i].pos = cap_pos + cap_q * off;
                    self.mission_obj.nodes[i].vel = Vec3::ZERO;
                }
            }
        }

        // 2. Step collectible MissionCargoPods (IGBC Encrypted Ledger / Telos Fuel Bearer-Bonds)
        for pi in 0..self.mission_obj.cargo_pods.len() {
            if self.mission_obj.cargo_pods[pi].collected {
                continue;
            }
            let (label, val, picked) = {
                let pod = &mut self.mission_obj.cargo_pods[pi];
                pod.pos += pod.vel * dt;
                pod.vel *= (1.0 - 0.55 * dt).max(0.0);
                pod.rot += dt * 1.6;
                let hit = pod.pos.distance(ppos) < 105.0;
                if hit {
                    pod.collected = true;
                }
                (pod.label, pod.value_cr, hit)
            };
            if picked {
                self.loot_credits = self.loot_credits.saturating_add(val);
                self.loadout.credits = self.loadout.credits.saturating_add(val);
                self.score += 450;
                if self.mission == StarfighterMission::NarShaddaaConvoy {
                    self.mission_obj.ledger_extracted = true;
                } else if self.mission == StarfighterMission::NalHuttaYachtHeist {
                    self.mission_obj.bonds_collected += 1;
                }
                self.loot_banner = Some((format!("{label} EXTRACTED (+{val} CR)"), 3.6));
                self.say("T3-M4", format!("BWOOP-DOO! [{label} LOCKED IN CARGO HOLD (+{val} CR)!]"), [0.32, 0.98, 0.78], 3.4);
                if self.live_audio {
                    play_space_sfx("as_el_medbeep_04", 108);
                }
            }
        }

        // 3. Per-Mission Bespoke Step Logic!
        match self.mission {
            StarfighterMission::PeragusDebris => {
                // Close-range Telos Jump Beacon Tagging (`<= 115 m` for `3.5 s`) on the 3 Republic Fuel Barges!
                let mut newly_tagged: Option<&'static str> = None;
                for b in &mut self.mission_obj.salvage_barges {
                    if b.destroyed || b.jumped_safe {
                        continue;
                    }
                    b.pos += b.vel * dt;
                    if b.pos.distance(ppos) <= 115.0 {
                        b.tag_progress = (b.tag_progress + dt / 3.5).min(1.0);
                        if b.tag_progress >= 1.0 && !b.tagged {
                            b.tagged = true;
                            b.jumped_safe = true;
                            newly_tagged = Some(b.name);
                        }
                    } else if !b.tagged {
                        b.tag_progress = (b.tag_progress - dt * 0.15).max(0.0);
                    }
                }
                if let Some(bname) = newly_tagged {
                    self.loot_credits = self.loot_credits.saturating_add(400);
                    self.loadout.credits = self.loadout.credits.saturating_add(400);
                    self.score += 550;
                    self.say(
                        "ATTON",
                        format!("TELOS JUMP BEACON LOCKED! {bname} HYPERSPACED TO CITADEL STATION (+400 CR)!"),
                        [0.24, 0.96, 1.0],
                        4.2,
                    );
                    if self.live_audio {
                        play_space_sfx("mgs_godsthrst", 106);
                    }
                }
            }
            StarfighterMission::RepublicConvoyEscort => {
                // Interdictor Gravity-Well Jump Charge + Shootable Anti-Capital Heavy Torpedo Launches!
                let pylons_alive = self
                    .mission_obj
                    .nodes
                    .iter()
                    .filter(|n| n.alive && n.kind == MissionNodeKind::GravityWellPylon)
                    .count();
                let charge_rate = match pylons_alive {
                    3 => 0.0,
                    2 => 1.2,
                    1 => 2.6,
                    _ => if self.ace_killed { 12.0 } else { 5.5 },
                };
                self.mission_obj.jump_charge_pct = (self.mission_obj.jump_charge_pct + charge_rate * dt).min(100.0);

                // Periodic slow shootable Anti-Capital Heavy Torpedoes fired from hostile gunships/interceptors!
                let live_torps = self
                    .mission_obj
                    .nodes
                    .iter()
                    .filter(|n| n.alive && n.kind == MissionNodeKind::CapitalTorpedo)
                    .count();
                if self.player_detected && live_torps < 2 && self.alive_hostile_fighters_count() > 0 {
                    self.mission_obj.torpedo_spawn_cd -= enemy_dt;
                    if self.mission_obj.torpedo_spawn_cd <= 0.0 {
                        self.mission_obj.torpedo_spawn_cd = 12.0;
                        if let Some(shooter) = self
                            .enemies
                            .iter()
                            .find(|e| e.alive && e.iff == ShipIff::Hostile && e.class == EnemyClass::HeavyGunship)
                            .or_else(|| self.enemies.iter().find(|e| e.alive && e.iff == ShipIff::Hostile))
                        {
                            let spos = shooter.pos;
                            let target_ship = if (self.mission_obj.torpedoes_intercepted % 2) == 1 {
                                self.enemies.iter().position(|e| {
                                    e.alive
                                        && e.iff == ShipIff::Friendly
                                        && matches!(e.class, EnemyClass::BulkCargoHauler | EnemyClass::TibannaTanker | EnemyClass::HoloNetCommsShip)
                                })
                            } else {
                                None
                            };
                            let tp = target_ship
                                .and_then(|ei| self.enemies.get(ei).map(|e| e.pos))
                                .unwrap_or(cap_pos);
                            let dir = (tp - spos).normalize_or_zero();
                            let id = self.mission_obj.nodes.len();
                            self.mission_obj.nodes.push(MissionNode {
                                id,
                                kind: MissionNodeKind::CapitalTorpedo,
                                label: "HEAVY CAPITAL TORPEDO",
                                pos: spos + dir * 16.0,
                                vel: dir * 110.0,
                                anchor_enemy: None,
                                anchor_capital: false,
                                local_offset: Vec3::ZERO,
                                orbit_angle: 0.0,
                                orbit_radius: 0.0,
                                orbit_speed: 0.0,
                                radius: 22.0,
                                hp: 24.0,
                                max_hp: 24.0,
                                shield: 0.0,
                                max_shield: 0.0,
                                alive: true,
                                target_ship,
                                sweep_progress: 0.0,
                            });
                            self.say(
                                "RNS RESOLUTE",
                                "INCOMING ANTI-CAPITAL HEAVY TORPEDO! INTERCEPT IT BEFORE IT IMPACTS THE CONVOY!",
                                [1.0, 0.34, 0.20],
                                3.8,
                            );
                        }
                    }
                }
            }
            StarfighterMission::DxunMandalorianRaid => {
                // Non-Ace Basilisk War Droids dive toward Dxun's orange Atmospheric Drop Floor (`Y = -260 m`)!
                let floor_y = self.mission_obj.drop_floor_y;
                let mut landed_now = false;
                if self.player_detected {
                    for e in &mut self.enemies {
                        if e.alive && !e.is_named_ace && e.class == EnemyClass::MandoBasilisk {
                            // Apply steady downward orbital dive pull toward Dxun canopy!
                            e.vel.y = (e.vel.y - 16.5 * enemy_dt).max(-58.0);
                            if e.pos.y <= floor_y {
                                e.alive = false;
                                e.escaped = true;
                                self.mission_obj.basilisks_landed += 1;
                                landed_now = true;
                            }
                        }
                    }
                }
                if landed_now {
                    self.say(
                        "MANDALORE",
                        "A BASILISK BROKE THROUGH THE DROP FLOOR INTO DXUN'S CANOPY! INTERCEPT THEM HIGHER, JETII!",
                        [1.0, 0.48, 0.18],
                        3.8,
                    );
                }
            }
            StarfighterMission::NarShaddaaConvoy => {
                // Close-range Transponder ID-Scanning (`<= 155 m` for `2.5 s`) on disguised orbital freighters!
                let mut reveal_radio: Option<(&'static str, String, [f32; 3])> = None;
                for si in 0..self.mission_obj.scan_targets.len() {
                    let (ei, is_shell, already_scanned) = {
                        let s = &self.mission_obj.scan_targets[si];
                        (s.enemy_idx, s.is_shell_runner, s.scanned)
                    };
                    if already_scanned {
                        continue;
                    }
                    let Some(epos) = self.enemies.get(ei).filter(|e| e.alive).map(|e| e.pos) else {
                        continue;
                    };
                    if epos.distance(ppos) <= 155.0 {
                        self.mission_obj.scan_targets[si].scan_progress =
                            (self.mission_obj.scan_targets[si].scan_progress + dt / 2.5).min(1.0);
                        if self.mission_obj.scan_targets[si].scan_progress >= 1.0 {
                            self.mission_obj.scan_targets[si].scanned = true;
                            if is_shell {
                                self.enemies[ei].iff = ShipIff::Hostile;
                                self.score += 200;
                                reveal_radio = Some((
                                    "T3-M4",
                                    format!("BWOOP-DOO! [SPOOFED TRANSPONDER EXPOSED: {} IS AN IGBC SHELL RUNNER!]", self.enemies[ei].callsign),
                                    [1.0, 0.42, 0.22],
                                ));
                            } else {
                                self.enemies[ei].iff = ShipIff::Friendly;
                                self.score += 150;
                                reveal_radio = Some((
                                    "ATTON",
                                    format!("CLEAN TRANSPONDER -- {} IS A REFUGEE RELIEF HAULER. HOLD FIRE!", self.enemies[ei].callsign),
                                    [0.24, 0.94, 1.0],
                                ));
                            }
                            if self.live_audio {
                                play_space_sfx("as_el_medbeep_04", 104);
                            }
                        }
                    } else {
                        self.mission_obj.scan_targets[si].scan_progress =
                            (self.mission_obj.scan_targets[si].scan_progress - dt * 0.25).max(0.0);
                    }
                }
                if let Some((sp, tx, col)) = reveal_radio {
                    self.say(sp, tx, col, 4.0);
                }
                // Optional Flexible Umbilical Boarding onto Ledger-1 when exposed & crippled!
                if let Some(ei) = self.mission_obj.optional_board_target_enemy
                    && let Some(e) = self.enemies.get(ei)
                    && e.alive
                    && e.hp <= e.max_hp * 0.50
                    && let Some(st) = self.mission_obj.scan_targets.iter_mut().find(|s| s.enemy_idx == ei && s.scanned)
                {
                    st.disabled_for_boarding = true;
                }
                if self.can_trigger_optional_board()
                    && let Some(dpos) = self.optional_board_dock_pos()
                {
                    if ppos.distance(dpos) < 110.0 {
                        self.mission_obj.optional_board_progress =
                            (self.mission_obj.optional_board_progress + dt * 0.85).min(1.0);
                        if self.mission_obj.optional_board_progress >= 1.0 {
                            let _ = self.trigger_optional_board();
                            return;
                        }
                    } else {
                        self.mission_obj.optional_board_progress =
                            (self.mission_obj.optional_board_progress - dt * 0.25).max(0.0);
                    }
                }
            }
            StarfighterMission::NalHuttaYachtHeist => {
                // Sweeping Hutt Sensor Buoys (`280 m` cone; unstealthed dwell `2.5 s` summons extra Cartel Bounty Wing!)
                if !self.mission_obj.buoy_alarm_triggered && !self.stealth_active {
                    let mut tripped = false;
                    for n in &mut self.mission_obj.nodes {
                        if n.alive && n.kind == MissionNodeKind::HuttSensorBuoy {
                            if n.pos.distance(ppos) <= 280.0 {
                                n.sweep_progress = (n.sweep_progress + dt / 2.5).min(1.0);
                                if n.sweep_progress >= 1.0 {
                                    tripped = true;
                                    break;
                                }
                            } else {
                                n.sweep_progress = (n.sweep_progress - dt * 0.35).max(0.0);
                            }
                        }
                    }
                    if tripped {
                        self.mission_obj.buoy_alarm_triggered = true;
                        self.player_detected = true;
                        for k in 0..3 {
                            let id = self.enemies.len();
                            let pos = cap_pos + Vec3::new(-180.0 + k as f32 * 180.0, 65.0, 260.0);
                            let vel = (ppos - pos).normalize_or_zero() * 105.0;
                            self.enemies.push(EnemyCraft {
                                id,
                                callsign: "CARTEL BOUNTY WING",
                                class: EnemyClass::HuttFighter,
                                iff: ShipIff::Hostile,
                                is_named_ace: false,
                                fleeing: false,
                                escaped: false,
                                ace_flare_cd: 0.0,
                                ace_taunt_done: false,
                                attacked_by_player: false,
                                crossfire_target: None,
                                pos,
                                vel,
                                orient: orient_along_stable(Quat::IDENTITY, vel, 0.0),
                                hp: 120.0,
                                max_hp: 120.0,
                                shield: 48.0,
                                max_shield: 48.0,
                                fire_cd: 1.0,
                                missile_cd: 8.5,
                                phase: k as f32,
                                behavior: AiBehavior::Intercept,
                                behavior_timer: 3.0,
                                flyby_cd: 0.0,
                                smoke_timer: 0.0,
                                alive: true,
                                dying: false,
                                dying_timer: 0.0,
                                dying_spin: Vec3::ZERO,
                                death_trail: Vec::new(),
                                fire_emit_cd: 0.0,
                            });
                        }
                        self.say(
                            "ATTON",
                            "HUTT SENSOR BUOY TRIPPED! EXTRA CARTEL BOUNTY WING SCRAMBLING -- SILENCE THE REMAINING BUOYS!",
                            [1.0, 0.34, 0.22],
                            4.6,
                        );
                    }
                }
                // Open Gold Hyperspace Extraction Ring once all 3 Vault Clamps popped OR Cruiser + Ace cleared!
                if self.mission_obj.extraction_ring.is_none()
                    && (self.mission_obj.clamps_popped >= 3 || (self.capital.destroyed && self.ace_killed))
                {
                    self.mission_obj.extraction_ring = Some((Vec3::new(850.0, 95.0, -1550.0), 160.0));
                }
                if let Some((ex_pos, ex_rad)) = self.mission_obj.extraction_ring {
                    if ppos.distance(ex_pos) <= ex_rad {
                        self.mission_obj.extraction_progress =
                            (self.mission_obj.extraction_progress + dt * 0.78).min(1.0);
                        if self.mission_obj.extraction_progress >= 1.0 {
                            // Auto-tractor remaining bearer-bond pods on clean extraction!
                            for pod in &mut self.mission_obj.cargo_pods {
                                if !pod.collected {
                                    pod.collected = true;
                                    self.mission_obj.bonds_collected += 1;
                                    self.loot_credits = self.loot_credits.saturating_add(pod.value_cr);
                                    self.loadout.credits = self.loadout.credits.saturating_add(pod.value_cr);
                                }
                            }
                            self.mission_obj.extracted_clean = true;
                        }
                    } else {
                        self.mission_obj.extraction_progress =
                            (self.mission_obj.extraction_progress - dt * 0.35).max(0.0);
                    }
                }
                if self.can_trigger_optional_board()
                    && let Some(dpos) = self.optional_board_dock_pos()
                {
                    if ppos.distance(dpos) < 110.0 {
                        self.mission_obj.optional_board_progress =
                            (self.mission_obj.optional_board_progress + dt * 0.85).min(1.0);
                        if self.mission_obj.optional_board_progress >= 1.0 {
                            let _ = self.trigger_optional_board();
                            return;
                        }
                    } else {
                        self.mission_obj.optional_board_progress =
                            (self.mission_obj.optional_board_progress - dt * 0.25).max(0.0);
                    }
                }
            }
            StarfighterMission::ExchangeShadowFleet => {
                // Active Stygium Cloaking Flagship (every 22s while any Cloak Relay survives!) + Stasis Web Mines!
                self.mission_obj.vision_exposed_timer = (self.mission_obj.vision_exposed_timer - dt).max(0.0);
                self.mission_obj.stasis_drag_timer = (self.mission_obj.stasis_drag_timer - dt).max(0.0);
                let relays_alive = self
                    .mission_obj
                    .nodes
                    .iter()
                    .filter(|n| n.alive && n.kind == MissionNodeKind::CloakRelay)
                    .count();
                if relays_alive == 0 {
                    self.mission_obj.vision_cloaked = false;
                } else if self.mission_obj.vision_exposed_timer <= 0.0 && !self.capital.destroyed {
                    self.mission_obj.vision_cloak_cycle_t += enemy_dt;
                    if !self.mission_obj.vision_cloaked && self.mission_obj.vision_cloak_cycle_t >= 22.0 {
                        self.mission_obj.vision_cloaked = true;
                        self.mission_obj.vision_cloak_cycle_t = 0.0;
                        // Drop seeker lock on capital subsystems & gently shift flank position!
                        if matches!(self.locked_target, Some(TargetId::Subsystem(_))) {
                            self.lock_progress = 0.0;
                        }
                        self.say(
                            "BAO-DUR",
                            "VISION ENGAGED STYGIUM CLOAK! SEEKER LOCK LOST -- DESTROY A CLOAK RELAY FOR EMP DE-CLOAK!",
                            [0.44, 0.86, 1.0],
                            4.5,
                        );
                    } else if self.mission_obj.vision_cloaked {
                        let flank_x = (self.elapsed * 0.35).sin() * 26.0 * enemy_dt;
                        self.capital.pos.x += flank_x;
                        if self.mission_obj.vision_cloak_cycle_t >= 10.0 {
                            self.mission_obj.vision_cloaked = false;
                            self.mission_obj.vision_cloak_cycle_t = 0.0;
                            self.say("ATTON", "VISION DROPPED CLOAK TO RECHARGE -- HIT HER RELAYS NOW!", [1.0, 0.80, 0.24], 3.4);
                        }
                    }
                }
                // Check Stasis Web Mine proximity (`75 m` -> `3.5 s` tractor drag!)
                let mut clipped_mine = false;
                for n in &mut self.mission_obj.nodes {
                    if n.alive && n.kind == MissionNodeKind::StasisMine && n.pos.distance(ppos) <= 75.0 {
                        n.alive = false;
                        self.mission_obj.stasis_drag_timer = 3.5;
                        clipped_mine = true;
                        break;
                    }
                }
                if clipped_mine {
                    self.shake_trauma = (self.shake_trauma + 0.35).min(1.0);
                    self.say(
                        "ATTON",
                        "STASIS WEB MINE!! ENGINES DRAGGING AT 45% -- POP FLARES [C] OR FORCE REFLEX [1] TO BREAK FREE!",
                        [0.24, 1.0, 0.56],
                        4.0,
                    );
                }
            }
            StarfighterMission::UnknownRegionsVanguard => {
                // Phase 2+: Telegraphed Axial Proton Beam Sweeps every 18s (3s crimson charge -> 4s lethal sweep!)
                if self.boss_phase >= 2 && !self.capital.destroyed {
                    self.mission_obj.beam_cycle_t += enemy_dt;
                    if !self.mission_obj.beam_charging && !self.mission_obj.beam_firing {
                        if self.mission_obj.beam_cycle_t >= 18.0 {
                            self.mission_obj.beam_charging = true;
                            self.mission_obj.beam_cycle_t = 0.0;
                            self.mission_obj.beam_dir = (ppos - cap_pos).normalize_or_zero();
                            self.say(
                                "BAO-DUR",
                                "WARNING: CENTURION AXIAL PROTON BEAM CHARGING (3S) -- BREAK VECTOR OR DUCK INTO ION CLOUD!",
                                [1.0, 0.24, 0.28],
                                3.4,
                            );
                            if self.live_audio {
                                play_space_sfx("as_el_cnsbeep_06", 112);
                            }
                        }
                    } else if self.mission_obj.beam_charging {
                        // Gentle tracking during charge so player breaks sideways to dodge!
                        let to_p = (ppos - cap_pos).normalize_or_zero();
                        self.mission_obj.beam_dir = self.mission_obj.beam_dir.lerp(to_p, (0.55 * enemy_dt).min(1.0)).normalize_or_zero();
                        if self.mission_obj.beam_cycle_t >= 3.0 {
                            self.mission_obj.beam_charging = false;
                            self.mission_obj.beam_firing = true;
                            self.mission_obj.beam_cycle_t = 0.0;
                            if self.live_audio {
                                play_space_sfx("cs_orbitallaser", 118);
                            }
                        }
                    } else if self.mission_obj.beam_firing {
                        let b_start = cap_pos + self.mission_obj.beam_dir * 95.0;
                        let b_end = b_start + self.mission_obj.beam_dir * 1800.0;
                        let closest = closest_point_on_segment(b_start, b_end, ppos);
                        if !self.in_cloud_cover && closest.distance(ppos) <= 38.0 {
                            self.apply_player_damage_from(65.0 * dt, b_start);
                        }
                        if self.mission_obj.beam_cycle_t >= 4.0 {
                            self.mission_obj.beam_firing = false;
                            self.mission_obj.beam_cycle_t = 0.0;
                        }
                    }
                }
                // Phase 3+: Active Sith Hull Repair Drones regenerate `+22 hull/s` each on the Centurion!
                if self.boss_phase >= 3 && !self.capital.destroyed {
                    if !self.mission_obj.repair_drones_spawned {
                        self.spawn_boss_repair_drones();
                    }
                    let alive_drones = self
                        .mission_obj
                        .nodes
                        .iter()
                        .filter(|n| n.alive && n.kind == MissionNodeKind::SithRepairDrone)
                        .count();
                    if alive_drones > 0 {
                        self.capital.hull = (self.capital.hull + (alive_drones as f32) * 22.0 * enemy_dt)
                            .min(self.capital.max_hull);
                    }
                }
                // Phase 4: Ensure Exposed Ventral Hypermatter Reactor Core is active!
                if self.boss_phase >= 4 && !self.capital.destroyed && !self.mission_obj.boss_core_exposed {
                    self.expose_boss_reactor_core();
                }
            }
            _ => {}
        }
    }

    fn damage_frigate_hardpoint(&mut self, fi: usize, hi: usize, dmg: f32, from_player: bool) {
        let Some(f) = self.supply_frigates.get_mut(fi) else { return };
        if f.destroyed || f.escaped {
            return;
        }
        let Some(hp) = f.hardpoints.get_mut(hi) else { return };
        if !hp.alive {
            return;
        }
        if f.shield > 0.0 {
            let sh = f.shield.min(dmg * 0.40);
            f.shield -= sh;
        }
        hp.hp -= dmg;
        if from_player {
            self.gun_hit_marker = 1.0;
            self.shots_hit += 1;
        }
        if hp.hp <= 0.0 {
            hp.alive = false;
            let label = hp.label;
            let fname = f.name;
            let fvel = f.vel;
            let wp = f.hardpoint_world_pos(hi);
            // Controlled localized hardpoint scorch — NEVER accidentally kills the cargo ship hull!
            f.hull = (f.hull - 14.0).max(f.max_hull * 0.25);
            let now_disarmed = f.alive_hardpoints() == 0;
            if now_disarmed {
                f.disarmed = true;
                f.shield = 0.0;
            }
            self.kills_subsystems += 1;
            self.score += if now_disarmed { 850 } else { 420 };
            self.kill_flash = 1.0;
            self.shake_trauma = (self.shake_trauma + 0.28).min(1.0);
            self.trigger_rumble(0.65, 0.80, 200);
            self.spawn_explosion_and_debris(wp, fvel, 18.0, 8, [1.0, 0.58, 0.16]);
            if self.live_audio {
                play_space_sfx("cs_conduitexpl", 112);
            }
            if now_disarmed {
                self.say(
                    "BAO-DUR",
                    format!("{fname} COMPLETELY DISARMED -- HULL INTACT! WEAPONS OFFLINE!"),
                    [0.24, 1.0, 0.72],
                    4.4,
                );
            } else {
                self.say(
                    "ATTON",
                    format!("BLOWN CLEAN OFF! {label} DESTROYED -- KEEP HER HULL INTACT FOR TSF!"),
                    [1.0, 0.84, 0.28],
                    3.2,
                );
            }
        }
    }

    fn damage_frigate_hull(&mut self, fi: usize, dmg: f32, from_player: bool) {
        let Some(f) = self.supply_frigates.get_mut(fi) else { return };
        if f.destroyed || f.escaped {
            return;
        }
        let abs = f.shield.min(dmg);
        f.shield -= abs;
        f.hull = (f.hull - (dmg - abs)).max(0.0);
        if from_player {
            self.gun_hit_marker = 1.0;
            self.shots_hit += 1;
        }
        if f.hull <= 0.0 {
            f.destroyed = true;
            f.dying = true;
            f.dying_timer = 2.4;
            f.dying_blast_cd = 0.0;
            for hp in &mut f.hardpoints {
                hp.alive = false;
            }
            let pos = f.pos;
            let vel = f.vel;
            let fname = f.name;
            self.kills_neutral += 1;
            self.dark_side_points = self.dark_side_points.saturating_add(9);
            self.score += 650;
            self.kill_flash = 1.0;
            self.shake_trauma = (self.shake_trauma + 0.55).min(1.0);
            self.trigger_rumble(0.85, 0.90, 280);
            self.spawn_explosion_and_debris(pos, vel, 46.0, 14, [1.0, 0.36, 0.12]);
            // Scatter 3 glowing collectible Exchange Contraband Pods from the shattered cargo hold!
            for k in 0..3 {
                let ang = (k as f32 / 3.0) * TAU + (fi as f32 * 0.9);
                let dir = Vec3::new(ang.cos(), 0.25 * (k as f32 - 1.0), ang.sin()).normalize();
                self.contraband_pods.push(ContrabandPod {
                    pos: pos + dir * 24.0,
                    vel: dir * 24.0,
                    rot: ang,
                    collected: false,
                    value_cr: 350,
                });
            }
            self.dark_side_banner = Some((
                format!("DARK SIDE (+9) // {fname} DESTROYED -- COLLECT CONTRABAND PODS!"),
                5.0,
            ));
            self.say(
                "TSF CONTROL",
                format!("EBON HAWK, YOU BLEW {fname} APART WITH ALL HANDS! CONTRABAND PODS SCATTERING ACROSS THE BELT!"),
                [1.0, 0.24, 0.20],
                5.2,
            );
            if self.live_audio {
                play_space_sfx("cs_conduitexpl", 118);
            }
        }
    }

    fn sync_aggregate_shield(&mut self) {
        let total_max = (4.0 * self.max_quad_shield).max(1.0);
        let sum: f32 = self.shield_quads.iter().sum();
        self.shield = ((sum / total_max) * self.max_shield).clamp(0.0, self.max_shield);
    }

    /// Returns the normalized `[0.0..=1.0]` deflector shield integrity of each side (`[Fore, Stbd, Aft, Port]`).
    pub fn shield_quad_fracs(&self) -> [f32; 4] {
        let m = self.max_quad_shield.max(1.0);
        [
            (self.shield_quads[0] / m).clamp(0.0, 1.0),
            (self.shield_quads[1] / m).clamp(0.0, 1.0),
            (self.shield_quads[2] / m).clamp(0.0, 1.0),
            (self.shield_quads[3] / m).clamp(0.0, 1.0),
        ]
    }

    /// Resolves which directional deflector shield face (`0=Fore(-Z), 1=Stbd(+X), 2=Aft(+Z), 3=Port(-X)`)
    /// intercepts an incoming strike originating from `hit_world_pos`.
    pub fn shield_quad_for_world_pos(&self, hit_world_pos: Vec3) -> usize {
        let loc = self.player_orient.inverse() * (hit_world_pos - self.player_pos);
        if loc.z.abs() >= loc.x.abs() {
            if loc.z <= 0.0 { 0 } else { 2 }
        } else if loc.x >= 0.0 {
            1
        } else {
            3
        }
    }

    /// Routes incoming combat/collision damage to ONLY the struck directional deflector shield quadrant
    /// (so rear hits drain Aft while Fore stays strong!), spilling overflow into Hull integrity.
    pub fn apply_player_damage_from(&mut self, dmg: f32, hit_world_pos: Vec3) {
        let quad = self.shield_quad_for_world_pos(hit_world_pos);
        self.apply_player_damage_quad(dmg, quad);
    }

    fn apply_player_damage_quad(&mut self, dmg: f32, quad: usize) {
        if self.shield_boost_timer > 0.0 || dmg <= 0.0 {
            return;
        }
        let qi = quad.min(3);
        self.shield_regen_delay = 3.2;
        self.shield_hit_flash = 1.0;
        self.shield_quad_flash[qi] = 1.0;
        self.shake_trauma = (self.shake_trauma + (dmg / 34.0).clamp(0.16, 0.65)).min(1.0);
        self.trigger_rumble(0.70, 0.80, 175);
        let prev_q = self.shield_quads[qi];
        let abs = prev_q.min(dmg);
        self.shield_quads[qi] -= abs;
        self.sync_aggregate_shield();
        let overflow = dmg - abs;
        if overflow > 0.0 {
            if prev_q > 0.0 {
                // Shield-collapse shock gate: breaking a live deflector face absorbs 55% of spillover
                // and grants a 0.42s buffer so multi-bolt bursts cannot insta-delete hull in one frame!
                self.hull = (self.hull - overflow * 0.45).max(0.0);
                self.hull_grace_timer = 0.42;
            } else if self.hull_grace_timer <= 0.0 {
                self.hull = (self.hull - overflow).max(0.0);
                self.hull_grace_timer = 0.14;
            }
        }
        if self.live_audio {
            play_space_sfx("mgs_ebon_hit", 104);
        }
    }

    #[allow(dead_code)]
    fn apply_player_damage(&mut self, dmg: f32) {
        self.apply_player_damage_quad(dmg, 0);
    }

    fn damage_fighter(&mut self, idx: usize, dmg: f32, is_debris: bool, from_player: bool) {
        let Some(e) = self.enemies.get_mut(idx) else { return };
        if !e.alive {
            return;
        }
        let was_neutral_or_friendly = e.iff != ShipIff::Hostile;
        // Only intentional player weapons fire (NEVER collateral wreckage/debris!) incurs Dark Side shifts!
        let intentional_neutral = from_player && !is_debris && was_neutral_or_friendly;
        let first_player_attack_on_neutral = intentional_neutral && !e.attacked_by_player;
        if intentional_neutral {
            e.attacked_by_player = true;
        }
        let abs = e.shield.min(dmg);
        e.shield -= abs;
        e.hp -= dmg - abs;
        if from_player {
            self.gun_hit_marker = 1.0;
            self.shots_hit += 1;
        }
        if e.hp <= 0.0 {
            e.alive = false;
            let pos = e.pos;
            let vel = e.vel;
            let callsign = e.callsign;
            let class = e.class;
            let is_named_ace = e.is_named_ace;
            let is_big = class.collision_radius() >= 9.5;
            // Launch Ace Combat 8 "Screaming Through Space on Fire" Corkscrew Death-Spiral!
            e.dying = true;
            e.dying_timer = if is_big {
                2.55
            } else if is_named_ace {
                2.25
            } else {
                1.45 + (e.id % 4) as f32 * 0.22
            };
            let spin_sign = if e.id % 2 == 0 { 1.0 } else { -1.0 };
            e.dying_spin = if is_big {
                Vec3::new(0.45 * spin_sign, 0.38, 0.95 * spin_sign)
            } else {
                Vec3::new(2.4 * spin_sign, 1.8, 7.6 * spin_sign)
            };
            e.fire_emit_cd = 0.0;
            e.death_trail.clear();
            e.death_trail.push((pos, 1.0));
            self.kill_flash = 1.0;
            self.trigger_rumble(0.65, 0.85, 220);

            if was_neutral_or_friendly {
                // Attacking & destroying YELLOW neutral ships intentionally yields HEAVY cargo loot + REAL DARK SIDE POINTS!
                if intentional_neutral {
                    self.kills_neutral += 1;
                    let (cr, ds_pts): (u32, u16) = match class {
                        EnemyClass::InexpugnableCarrier => (650, 18),
                        EnemyClass::ForayBlockadeRunner | EnemyClass::MandoJehaveyir | EnemyClass::ExchangeYacht => (420, 12),
                        EnemyClass::HuttYacht => (540, 12),
                        EnemyClass::BulkCargoHauler | EnemyClass::TibannaTanker => (360, 10),
                        EnemyClass::Kt400Carrier | EnemyClass::HoloNetCommsShip => (340, 10),
                        EnemyClass::MinisterLiner => (320, 12),
                        _ => (260, 8),
                    };
                    self.loot_credits = self.loot_credits.saturating_add(cr);
                    self.loadout.credits = self.loadout.credits.saturating_add(cr);
                    self.neutral_loot_drops = self.neutral_loot_drops.saturating_add(1);
                    self.dark_side_points = self.dark_side_points.saturating_add(ds_pts);
                    self.score += 300;
                    self.dark_side_banner = Some((
                        format!("DARK SIDE POINTS GAINED (+{ds_pts})  //  CARGO PLUNDERED (+{cr} CR)"),
                        4.8,
                    ));
                    self.say(
                        "KREIA",
                        format!("SUCH RUTHLESS OPPORTUNISM... {callsign} DESTROYED FOR ITS CARGO. DARK SIDE SHIFTED."),
                        [1.0, 0.24, 0.24],
                        4.4,
                    );
                    if self.mission == StarfighterMission::NarShaddaaConvoy
                        && self
                            .mission_obj
                            .scan_targets
                            .iter()
                            .any(|s| s.enemy_idx == idx && !s.is_shell_runner)
                    {
                        self.mission_obj.refugees_harmed += 1;
                        self.score = self.score.saturating_sub(500);
                        self.dark_side_points = self.dark_side_points.saturating_add(8);
                        self.say(
                            "ATTON",
                            "THAT WAS AN INNOCENT REFUGEE HAULER!! SCAN TRANSPONDERS BEFORE FIRING!",
                            [1.0, 0.24, 0.22],
                            4.4,
                        );
                    }
                }
            } else {
                // Destroying GREEN hostile fighters yields clean salvage loot & credits — ZERO alignment shift!
                self.kills_fighters += 1;
                if is_debris {
                    self.kills_debris += 1;
                }
                // Mission 5 (Dxun): Intercepting Basilisk War Droids above the -260m Drop Floor awards +150 HONOR!
                if self.mission == StarfighterMission::DxunMandalorianRaid
                    && class == EnemyClass::MandoBasilisk
                    && pos.y > self.mission_obj.drop_floor_y
                {
                    self.mission_obj.basilisks_intercepted += 1;
                    self.mission_obj.honor_score += 150;
                }
                // Mission 7 (Nal Hutta): Destroying the gilded Hutt Yacht directly burns remaining Vault Clamps (only 1 bond pod drops)!
                if self.mission == StarfighterMission::NalHuttaYachtHeist && class == EnemyClass::HuttYacht {
                    let mut burned = 0u32;
                    for n in &mut self.mission_obj.nodes {
                        if n.alive && n.kind == MissionNodeKind::YachtVaultClamp && n.anchor_enemy == Some(idx) {
                            n.alive = false;
                            burned += 1;
                        }
                    }
                    if burned > 0 {
                        self.mission_obj.cargo_pods.push(MissionCargoPod {
                            label: "SCORCHED BEARER-BOND",
                            pos: pos + Vec3::new(0.0, -6.0, 0.0),
                            vel: Vec3::new(0.0, -10.0, 0.0),
                            rot: 0.0,
                            value_cr: 600,
                            collected: false,
                            color: [1.0, 0.72, 0.22],
                        });
                    }
                }
                if is_named_ace {
                    self.ace_killed = true;
                    // Mission 2 (Onderon): Killing Capt. Tarkan Vex clears Vaklu's orbital IFF jammer,
                    // restoring Queen Talia's Hammerhead Cruiser to Friendly fire support!
                    if self.mission == StarfighterMission::OnderonBlockade && !self.mission_obj.onderon_jammer_cleared {
                        self.mission_obj.onderon_jammer_cleared = true;
                        if !self.capital.destroyed && !self.capital.attacked_by_player {
                            self.capital.iff = ShipIff::Friendly;
                        }
                    }
                    let ace_cr = 450u32;
                    self.loot_credits = self.loot_credits.saturating_add(ace_cr);
                    self.loadout.credits = self.loadout.credits.saturating_add(ace_cr);
                    self.fighter_loot_drops = self.fighter_loot_drops.saturating_add(2);
                    self.score += 1250;
                    self.ace_loot_banner = Some((
                        format!("ACE DOWN!! {callsign} GOING DOWN IN FLAMES -- SPECIAL ACE LOOT (+{ace_cr} CR)"),
                        5.5,
                    ));
                    if self.live_audio && self.loadout.hk47_assembled {
                        crate::space_voice::play_hk47(crate::space_voice::Hk47Cue::AceKill);
                    }
                    self.say(
                        "ATTON",
                        if self.mission == StarfighterMission::OnderonBlockade {
                            "VEX'S IFF JAMMER IS DEAD! TALIA'S HAMMERHEAD IS BACK ON ROYALIST CHANNELS -- SPECIAL ACE GEAR LOGGED!".to_string()
                        } else {
                            format!("WHOA!! {callsign} IS SPIRALING OUT ON FIRE!! SPECIAL ACE GEAR LOGGED!")
                        },
                        [1.0, 0.88, 0.24],
                        5.0,
                    );
                } else {
                    if self.live_audio && self.loadout.hk47_assembled {
                        crate::space_voice::play_hk47(crate::space_voice::Hk47Cue::FighterKill);
                    }
                    let salvage_cr: u32 = match class {
                        EnemyClass::SithAce | EnemyClass::ExchangeFighter => 145,
                        EnemyClass::HuttYacht | EnemyClass::ExchangeYacht | EnemyClass::MandoJehaveyir => 280,
                        EnemyClass::HeavyGunship | EnemyClass::MandoBasilisk => 140,
                        _ => 105,
                    };
                    self.loot_credits = self.loot_credits.saturating_add(salvage_cr);
                    self.loadout.credits = self.loadout.credits.saturating_add(salvage_cr);
                    self.fighter_loot_drops = self.fighter_loot_drops.saturating_add(1);
                    self.loot_banner = Some((
                        format!("HOSTILE SALVAGE RECOVERED: +{salvage_cr} CR + STARFIGHTER LOOT (NO ALIGNMENT SHIFT)"),
                        3.0,
                    ));
                    if is_debris {
                        self.score += 350;
                        self.say(
                            "ATTON",
                            format!("DEBRIS KILL!! WRECKAGE JUST CLIPPED {callsign}!"),
                            [1.0, 0.88, 0.24],
                            3.6,
                        );
                    } else {
                        self.score += if is_big { 420 } else { 250 };
                        let scream = match self.kills_fighters % 4 {
                            0 => format!("{callsign}: ENGINE HIT!! I'M SPINNING OUT-- AAAAAGH!!"),
                            1 => format!("ATTON: WATCH {callsign} BURN ACROSS THE VOID!!"),
                            2 => format!("{callsign}: REACTOR BREACH! CAN'T HOLD HER--!!"),
                            _ => format!("ATTON: SPLASH ONE! {callsign} SCREAMING DOWN IN FLAMES!"),
                        };
                        self.say("COMLINK", scream, [1.0, 0.64, 0.24], 2.8);
                    }
                }
            }
            // Initial blinding hull-breach detonation + shock ring + armor plates while ship begins flaming spiral!
            self.spawn_explosion_and_debris(pos, vel, if is_big { 22.0 } else { 12.5 }, if is_big { 8 } else { 5 }, [1.0, 0.56, 0.14]);
            if self.live_audio {
                let s = match (self.kills_fighters + self.kills_neutral) % 3 {
                    0 => "mgs_sith_expl1",
                    1 => "mgs_sith_expl2",
                    _ => "mgs_sith_expl3",
                };
                play_space_sfx(s, 114);
            }
        } else {
            if first_player_attack_on_neutral {
                self.dark_side_points = self.dark_side_points.saturating_add(2);
                self.dark_side_banner = Some(("DARK SIDE POINTS GAINED (+2)  //  FIRING ON NEUTRAL VESSEL!".to_string(), 3.6));
                self.say(
                    "ATTON",
                    "HEY!! THAT SHIP'S NEUTRAL -- THEY'RE NOT EVEN SHOOTING AT US!",
                    [1.0, 0.34, 0.28],
                    3.6,
                );
            }
            if from_player && self.live_audio {
                play_space_sfx("mgs_sith_hit1", 78);
            }
        }
    }

    fn damage_subsystem(&mut self, idx: usize, dmg: f32, is_proton: bool, from_player: bool) {
        if self.capital.destroyed {
            return;
        }
        // Phase-1 Dreadnought Shield Lock on Unknown Regions Boss: deflects hits until outer picket waves are cleared!
        if self.capital_phase_locked() {
            if let Some(sub) = self.capital.subsystems.get(idx)
                && sub.alive
            {
                let wp = self.capital.subsystem_world_pos(idx);
                self.explosions.push(ExplosionFx { pos: wp, age: 0.0, max_age: 0.35, max_radius: 14.0, color: [0.36, 0.78, 1.0] });
            }
            if from_player && self.radio.is_none() {
                self.say(
                    "BAO-DUR",
                    "CENTURION PHASE SHIELDS HOLDING -- CLEAR THE OUTER PICKET WAVES TO DROP HER DEFLECTOR LOCK!",
                    [0.36, 0.88, 1.0],
                    3.6,
                );
            }
            return;
        }
        let was_neutral = self.capital.iff != ShipIff::Hostile;
        if from_player && was_neutral && !self.capital.attacked_by_player {
            self.capital.attacked_by_player = true;
            self.dark_side_points = self.dark_side_points.saturating_add(4);
            self.dark_side_banner = Some(("DARK SIDE POINTS GAINED (+4)  //  ATTACKING NEUTRAL CRUISER!".to_string(), 4.2));
            self.say("ATTON", "ARE YOU CRAZY?! YOU'RE OPENING FIRE ON THE BLOCKADE CRUISER!", [1.0, 0.28, 0.24], 4.0);
        }
        if !self.capital.subsystems.get(idx).is_some_and(|s| s.alive) {
            return;
        }
        let mut eff_dmg = if is_proton { dmg * 2.35 } else { dmg };
        // Mission 5 (Dxun): Kandosii Beskar dorsal plating shrugs off distant standoff fire (15% chip) until ventral vents are tagged!
        if self.mission == StarfighterMission::DxunMandalorianRaid
            && self.mission_obj.kandosii_dorsal_armored
            && from_player
            && self.player_pos.distance(self.capital.pos) > 220.0
        {
            eff_dmg *= 0.15;
        }
        // Mission 8 (Exchange Shadow Fleet): EMP De-Cloak exposes Vision's core to 1.5x damage!
        if self.mission == StarfighterMission::ExchangeShadowFleet && self.mission_obj.vision_exposed_timer > 0.0 {
            eff_dmg *= 1.50;
        }
        let mut shield_hit = 0.0f32;
        if self.capital.shield > 0.0 && self.capital.shield_gen_alive() {
            shield_hit = self.capital.shield.min(eff_dmg * 0.72);
            self.capital.shield -= shield_hit;
        }
        let Some(sub) = self.capital.subsystems.get_mut(idx) else { return };
        sub.hp -= (eff_dmg - shield_hit).max(eff_dmg * 0.28);
        if from_player {
            self.gun_hit_marker = 1.0;
            self.shots_hit += 1;
        }
        if sub.hp <= 0.0 {
            sub.alive = false;
            let kind = sub.kind;
            let wp = self.capital.subsystem_world_pos(idx);
            self.kills_subsystems += 1;
            self.score += 550;
            self.kill_flash = 1.0;
            self.shake_trauma = (self.shake_trauma + 0.35).min(1.0);
            self.trigger_rumble(0.75, 0.90, 260);
            if was_neutral && from_player {
                let cr = 420u32;
                self.loot_credits = self.loot_credits.saturating_add(cr);
                self.loadout.credits = self.loadout.credits.saturating_add(cr);
                self.neutral_loot_drops = self.neutral_loot_drops.saturating_add(1);
                self.dark_side_points = self.dark_side_points.saturating_add(12);
                self.dark_side_banner = Some((
                    format!("DARK SIDE POINTS GAINED (+12)  //  CRUISER SUBSYSTEM PLUNDERED (+{cr} CR)"),
                    5.0,
                ));
            }
            if kind == SubsystemKind::ShieldGenerator {
                self.capital.shield = 0.0;
                self.say(
                    "BAO-DUR",
                    "CRUISER SHIELD GENERATOR SHATTERED! DEFLECTORS DOWN!",
                    [0.32, 0.96, 1.0],
                    3.8,
                );
            } else if kind == SubsystemKind::HangarDeck {
                self.capital.hull = (self.capital.hull - 160.0).max(0.0);
                self.say(
                    "ATTON",
                    "DIRECT HIT ON THE HANGAR BAY! SECONDARY FUEL DETONATIONS RIPPING THROUGH THE HULL!",
                    [1.0, 0.72, 0.22],
                    3.8,
                );
            } else if kind == SubsystemKind::SensorArray || kind == SubsystemKind::BridgeTower {
                self.say(
                    "BAO-DUR",
                    format!("{} VAPORIZED! WARSHIP TARGETING GRID DISRUPTED!", kind.label()),
                    [0.38, 0.94, 0.88],
                    3.6,
                );
            } else if kind == SubsystemKind::IonEngines
                && self.mission == StarfighterMission::NarShaddaaConvoy
                && !self.mission_obj.ledger_pod_spawned
            {
                self.mission_obj.ledger_pod_spawned = true;
                self.mission_obj.cargo_pods.push(MissionCargoPod {
                    label: "ENCRYPTED IGBC LEDGER",
                    pos: wp + Vec3::new(0.0, -10.0, 18.0),
                    vel: Vec3::new(0.0, -6.0, 16.0),
                    rot: 0.0,
                    value_cr: 500,
                    collected: false,
                    color: [0.24, 0.96, 0.84],
                });
                self.say(
                    "ATTON",
                    "CARRIER ION DRIVES CRIPPLED! ENCRYPTED IGBC LEDGER POD JETTISONED -- FLY WITHIN 105M TO TRACTOR IT IN!",
                    [0.24, 0.98, 0.78],
                    4.8,
                );
            } else {
                self.say(
                    "ATTON",
                    format!("SUBSYSTEM DESTROYED: {} OFFLINE!", kind.label()),
                    [1.0, 0.76, 0.24],
                    3.0,
                );
            }
            self.spawn_explosion_and_debris(wp, Vec3::ZERO, 28.0, 12, [1.0, 0.58, 0.18]);
            self.capital.hull = (self.capital.hull - eff_dmg.clamp(140.0, 260.0)).max(0.0);
            if self.live_audio {
                play_space_sfx("cs_conduitexpl", 118);
            }
            // Only destroy a capital ship when hull hits 0 OR (all subsystems dead AND boss is in final phase)!
            let allow_sub_kill = self.mission != StarfighterMission::UnknownRegionsVanguard || self.boss_phase >= self.total_boss_phases;
            if (self.capital.subsystems.iter().all(|s| !s.alive) && allow_sub_kill) || self.capital.hull <= 0.0 {
                self.capital.destroyed = true;
                self.capital.dying = true;
                self.capital.dying_timer = 3.6;
                self.capital.dying_blast_cd = 0.0;
                self.capital.hull = 0.0;
                self.score += 1500;
                let cpos = self.capital.pos;
                let cname = self.capital.name;
                self.spawn_explosion_and_debris(cpos, Vec3::ZERO, 68.0, 18, [0.45, 0.90, 1.0]);
                if self.mission == StarfighterMission::NarShaddaaConvoy && !self.mission_obj.ledger_pod_spawned {
                    self.mission_obj.ledger_pod_spawned = true;
                    self.mission_obj.cargo_pods.push(MissionCargoPod {
                        label: "ENCRYPTED IGBC LEDGER",
                        pos: cpos + Vec3::new(0.0, 8.0, 24.0),
                        vel: Vec3::new(0.0, 4.0, 14.0),
                        rot: 0.0,
                        value_cr: 500,
                        collected: false,
                        color: [0.24, 0.96, 0.84],
                    });
                }
                self.say("ATTON", format!("BOOM!! {cname} REACTOR BREACH -- WATCH HER BREAK APART!!"), [0.36, 1.0, 0.65], 4.5);
            }
        }
    }

    fn spawn_explosion_and_debris(
        &mut self,
        pos: Vec3,
        base_vel: Vec3,
        max_radius: f32,
        chunks: usize,
        color: [f32; 3],
    ) {
        self.explosions.push(ExplosionFx {
            pos,
            age: 0.0,
            max_age: 1.25,
            max_radius,
            color,
        });
        // Iconic tilted Star Wars / Ace Combat 8 3D expanding plasma shockwave ring!
        let ax = Vec3::new(
            (self.elapsed * 3.7 + pos.x * 0.05).sin() * 0.55,
            1.0,
            (self.elapsed * 2.9 + pos.z * 0.05).cos() * 0.55,
        )
        .normalize_or_zero();
        self.shock_rings.push(ShockRingFx {
            pos,
            axis: ax,
            age: 0.0,
            max_age: if max_radius > 45.0 { 1.45 } else { 0.88 },
            max_radius: max_radius * 2.15,
            color,
        });
        // Billowing fireballs & dark soot puffs expanding outward from the blast core!
        for k in 0..chunks.min(8) {
            let fk = k as f32 + self.elapsed * 4.3;
            let dir = Vec3::new((fk * 3.1).sin(), (fk * 2.3).cos(), (fk * 1.7).cos()).normalize_or_zero();
            self.fire_puffs.push(FireSmokePuff {
                pos: pos + dir * (max_radius * 0.16),
                vel: base_vel * 0.25 + dir * (14.0 + (k % 3) as f32 * 8.0),
                age: 0.0,
                max_age: 1.25 + (k % 3) as f32 * 0.35,
                radius: max_radius * (0.28 + (k % 2) as f32 * 0.14),
                color: if k % 2 == 0 { [1.5, 0.54, 0.12] } else { [0.16, 0.14, 0.14] },
                dark_smoke: k % 2 == 1,
            });
        }
        for k in 0..chunks {
            let fk = k as f32 + self.elapsed * 3.1;
            let dir = Vec3::new((fk * 2.3).sin(), (fk * 3.7).cos() * 0.75, (fk * 1.9).cos()).normalize_or_zero();
            let spd = 28.0 + (k % 5) as f32 * 14.0;
            self.debris.push(DebrisChunk {
                pos: pos + dir * 2.5,
                vel: base_vel * 0.45 + dir * spd,
                rot: Vec3::new(fk, fk * 1.3, fk * 0.7),
                ang_vel: Vec3::new(3.2, -4.1, 2.7) * (0.6 + (k % 3) as f32 * 0.4),
                size: Vec3::new(1.6 + (k % 3) as f32 * 0.8, 0.55, 2.1 + (k % 2) as f32 * 1.1),
                color: if k % 2 == 0 { [0.22, 0.24, 0.28] } else { [0.95, 0.44, 0.14] },
                ttl: 4.5 + (k % 3) as f32 * 1.1,
                hot: 1.0,
                lethal_timer: 0.85,
            });
        }
    }

    fn step_projectiles_and_debris(&mut self, dt: f32, enemy_dt: f32) {
        let ppos = self.player_pos;
        let p_in_cloud = self.in_cloud_cover;

        // 1. Step laser bolts (including solid Asteroid cover & Capital Warship armor hull impacts!)
        let mut hit_fighters: Vec<(usize, f32, bool)> = Vec::new();
        let mut hit_subs: Vec<(usize, f32, bool, bool)> = Vec::new();
        let mut hit_cap_hull: Vec<(Vec3, f32, bool)> = Vec::new();
        let mut hit_frigate_hps: Vec<(usize, usize, f32, bool)> = Vec::new();
        let mut hit_frigate_hulls: Vec<(usize, f32, bool)> = Vec::new();
        let mut hit_mission_nodes: Vec<(usize, f32, bool, bool)> = Vec::new();
        let mut rock_impacts: Vec<(Vec3, [f32; 3], f32)> = Vec::new();
        let mut player_hits: Vec<(f32, Vec3)> = Vec::new();

        for b in &mut self.bolts {
            let step_dt = if b.from_player || b.from_wingman { dt } else { enemy_dt };
            let prev_pos = b.pos;
            b.pos += b.vel * step_dt;
            b.ttl -= dt;
            if b.ttl <= 0.0 {
                continue;
            }
            // Swept segment check prevents high-speed bolts (720+ m/s) from tunneling through rocks or fighters!
            if self.asteroids.iter().any(|&(ap, ar, _)| closest_point_on_segment(prev_pos, b.pos, ap).distance(ap) < ar * 0.88 + 0.8) {
                rock_impacts.push((b.pos, b.color, 3.8));
                b.ttl = 0.0;
                continue;
            }
            if b.from_player || b.from_wingman {
                let mut hit = false;
                for (ei, e) in self.enemies.iter().enumerate() {
                    let hr = e.class.collision_radius() + 1.8;
                    if e.alive && closest_point_on_segment(prev_pos, b.pos, e.pos).distance(e.pos) < hr {
                        hit_fighters.push((ei, b.damage, b.from_player));
                        b.ttl = 0.0;
                        hit = true;
                        break;
                    }
                }
                if !hit && !self.mission_obj.nodes.is_empty() {
                    for (ni, n) in self.mission_obj.nodes.iter().enumerate() {
                        if n.alive && closest_point_on_segment(prev_pos, b.pos, n.pos).distance(n.pos) < n.radius + 2.5 {
                            hit_mission_nodes.push((ni, b.damage, false, b.from_player));
                            b.ttl = 0.0;
                            hit = true;
                            break;
                        }
                    }
                }
                if !hit && !self.capital.destroyed {
                    for (si, sub) in self.capital.subsystems.iter().enumerate() {
                        if sub.alive {
                            let wp = self.capital.subsystem_world_pos(si);
                            if closest_point_on_segment(prev_pos, b.pos, wp).distance(wp) < sub.radius + 3.0 {
                                hit_subs.push((si, b.damage, false, b.from_player));
                                b.ttl = 0.0;
                                hit = true;
                                break;
                            }
                        }
                    }
                    // Bolts striking the main armored warship hull outside subsystems detonate on armor!
                    if !hit && self.capital.closest_hull_collision(b.pos, 1.4).is_some() {
                        hit_cap_hull.push((b.pos, b.damage * 0.35, b.from_player));
                        b.ttl = 0.0;
                    }
                }
                if !hit && !self.supply_frigates.is_empty() {
                    // Check Supply Frigate weapon hardpoints FIRST with generous proximity so disarming shots
                    // cleanly strip turrets & missile launchers without accidentally wrecking the cargo hull!
                    for (fi, f) in self.supply_frigates.iter().enumerate() {
                        if f.destroyed || f.escaped {
                            continue;
                        }
                        for (hi, hp) in f.hardpoints.iter().enumerate() {
                            if hp.alive {
                                let wp = f.hardpoint_world_pos(hi);
                                if closest_point_on_segment(prev_pos, b.pos, wp).distance(wp) < hp.radius + 1.5 {
                                    hit_frigate_hps.push((fi, hi, b.damage, b.from_player));
                                    b.ttl = 0.0;
                                    hit = true;
                                    break;
                                }
                            }
                        }
                        if !hit && closest_point_on_segment(prev_pos, b.pos, f.pos).distance(f.pos) < f.collision_radius + 1.5 {
                            // Jedi Starfighter-style hull safety lock: ONLY full lethal hull damage when the pilot
                            // explicitly locks `FrigateHull(fi)` for Dark Side destruction! Stray fire while
                            // disarming turrets or fighting escorts ricochets harmlessly off heavy armor!
                            let deliberate_hull_lock = self.locked_target == Some(TargetId::FrigateHull(fi));
                            if deliberate_hull_lock {
                                hit_frigate_hulls.push((fi, b.damage, b.from_player));
                            } else {
                                rock_impacts.push((b.pos, [0.24, 0.88, 1.0], 5.5));
                            }
                            b.ttl = 0.0;
                            hit = true;
                        }
                        if hit {
                            break;
                        }
                    }
                }
            } else if b.from_neutral {
                // Chaotic Onderon orbital crossfire bolts splash dramatically on neighboring orbital vessels & cruiser shields!
                let mut hit_orb = false;
                for e in &self.enemies {
                    if e.alive && e.class.is_orbital_fleet() && closest_point_on_segment(prev_pos, b.pos, e.pos).distance(e.pos) < e.class.collision_radius() + 1.5 {
                        rock_impacts.push((b.pos, b.color, 6.5));
                        b.ttl = 0.0;
                        hit_orb = true;
                        break;
                    }
                }
                if !hit_orb && !self.capital.destroyed && self.capital.closest_hull_collision(b.pos, 2.0).is_some() {
                    rock_impacts.push((b.pos, [0.28, 0.86, 1.0], 8.0));
                    b.ttl = 0.0;
                }
            } else if closest_point_on_segment(prev_pos, b.pos, ppos).distance(ppos) < 7.2 {
                player_hits.push((b.damage, prev_pos));
                b.ttl = 0.0;
            } else if !self.capital.destroyed && self.capital.closest_hull_collision(b.pos, 1.0).is_some() {
                b.ttl = 0.0;
            }
        }
        self.bolts.retain(|b| b.ttl > 0.0);

        // 2. Step Proportional-Navigation Guided Missiles & Proton Torpedoes (+ Physical Pitch/High-G Evasion!)
        let mut missile_blasts: Vec<(Vec3, f32, f32, bool, bool, Option<usize>, [f32; 3])> = Vec::new();
        let mut evaded_now = 0u32;
        let player_pulling_hard = self.g_load >= 3.4 || self.high_g_active || self.ang_vel.length() >= 1.30;
        for m in &mut self.missiles {
            let is_wingman_missile = !m.from_player && !m.from_neutral && !m.target_player && m.target.is_some();
            let is_allied_missile = m.from_player || is_wingman_missile;
            let step_dt = if is_allied_missile { dt } else { enemy_dt };
            m.age += step_dt;
            m.ttl -= dt;
            if m.ttl <= 0.0 {
                continue;
            }
            // Motor ignition phase: fast 0.06s rail ignition for player seekers (0.16s for dodgeable enemy missiles)
            let prev_pos = m.pos;
            let cur_dir = m.vel.normalize_or_zero();
            let accel_boost = if is_allied_missile { 265.0 } else { 185.0 };
            let cur_spd = (m.vel.length() + accel_boost * step_dt).min(m.speed);
            let mut desired_vel = cur_dir * cur_spd;

            let guide_delay = if is_allied_missile { 0.06 } else { 0.16 };
            if m.age > guide_delay && !m.decoyed {
                let target_pv: Option<(Vec3, Vec3)> = if m.target_player {
                    let dist_p = m.pos.distance(ppos);
                    if dist_p < 120.0 {
                        m.was_close_threat = true;
                    }
                    let to_p = (ppos - m.pos).normalize_or_zero();
                    let los_dot = cur_dir.dot(to_p);
                    if p_in_cloud && dist_p > 70.0 {
                        m.decoyed = true;
                        m.target_player = false;
                        None
                    } else if los_dot < 0.42 || (m.was_close_threat && dist_p < 92.0 && player_pulling_hard && los_dot < 0.70) {
                        // Physical High-G / Hard Pitch Break defeated the missile's seeker cone!
                        m.decoyed = true;
                        m.target_player = false;
                        evaded_now += 1;
                        None
                    } else {
                        Some((ppos, self.player_vel))
                    }
                } else if let Some(tid) = m.target {
                    match tid {
                        TargetId::Fighter(i) => self.enemies.get(i).filter(|e| e.alive).map(|e| (e.pos, e.vel)),
                        TargetId::Subsystem(i) => (!self.capital.destroyed)
                            .then(|| self.capital.subsystems.get(i).filter(|s| s.alive).map(|_| (self.capital.subsystem_world_pos(i), Vec3::ZERO)))
                            .flatten(),
                        TargetId::FrigateHardpoint(fi, hi) => self
                            .supply_frigates
                            .get(fi)
                            .filter(|f| !f.destroyed && !f.escaped)
                            .and_then(|f| f.hardpoints.get(hi).filter(|h| h.alive).map(|_| (f.hardpoint_world_pos(hi), f.vel))),
                        TargetId::FrigateHull(fi) => self
                            .supply_frigates
                            .get(fi)
                            .filter(|f| !f.destroyed && !f.escaped)
                            .map(|f| (f.pos, f.vel)),
                        TargetId::MissionNode(ni) => self
                            .mission_obj
                            .nodes
                            .get(ni)
                            .filter(|n| n.alive)
                            .map(|n| (n.pos, n.vel)),
                    }
                } else {
                    None
                };

                if let Some((tpos, tvel)) = target_pv {
                    let r = tpos - m.pos;
                    let dist = r.length().max(1.0);
                    let u_los = r / dist;
                    let v_rel = tvel - m.vel;
                    let omega = r.cross(v_rel) / (dist * dist);
                    let closing = (-v_rel.dot(u_los)).max(if m.from_player { cur_spd * 0.70 } else { 45.0 });
                    let (pn_gain, lead_gain) = if m.from_player {
                        match m.kind {
                            OrdnanceKind::ProtonTorpedo => (4.6, 3.4),
                            OrdnanceKind::Qaam => (7.2, 5.8),
                            OrdnanceKind::IonPulse => (5.4, 4.0),
                            OrdnanceKind::ClusterConcussion => (5.4, 4.0),
                            OrdnanceKind::Concussion => (5.2, 3.8),
                        }
                    } else {
                        (3.6, 0.0)
                    };
                    // Augmented 3D Proportional Navigation + Direct Predictive Lead-Intercept Pursuit!
                    let a_pn = omega.cross(u_los) * (pn_gain * closing);
                    let mut accel = if lead_gain > 0.0 {
                        let t_go = (dist / cur_spd.max(80.0)).min(2.0);
                        let lead_dir = (tpos + tvel * t_go - m.pos).normalize_or_zero();
                        let a_lead = (lead_dir - cur_dir) * (cur_spd * lead_gain);
                        a_pn + a_lead
                    } else {
                        a_pn + u_los * 24.0
                    };
                    let amag = accel.length();
                    if amag > m.max_turn_accel {
                        accel = accel * (m.max_turn_accel / amag);
                    }
                    desired_vel = (m.vel + accel * step_dt).normalize_or_zero() * cur_spd;
                }
            }

            m.vel = desired_vel;
            m.pos += m.vel * step_dt;
            m.trail.push(m.pos);
            if m.trail.len() > 36 {
                m.trail.remove(0);
            }
            // BF2 / Empire at War / Ace Combat 8 physical rocket-motor ignition & curling smoke plumes!
            if self.fire_puffs.len() < 160 && (m.age <= 0.08 || (m.trail.len() % 2 == 0)) {
                let exhaust_back = -m.vel.normalize_or_zero();
                let is_ignition = m.age <= 0.08;
                let (pcol, dark, prad, pmax) = if !m.from_player {
                    ([1.15, 0.34, 0.16], !is_ignition, if is_ignition { 2.8 } else { 1.45 }, 0.62)
                } else if matches!(m.kind, OrdnanceKind::ProtonTorpedo | OrdnanceKind::IonPulse) {
                    ([0.38, 0.90, 1.0], false, if is_ignition { 3.6 } else { 1.95 }, 0.72)
                } else if m.kind == OrdnanceKind::Qaam {
                    ([1.0, 0.44, 0.88], false, if is_ignition { 2.9 } else { 1.55 }, 0.68)
                } else {
                    // Iconic bright ignition flash -> billowing warm white-amber solid-fuel smoke trail!
                    if is_ignition {
                        ([1.55, 0.92, 0.38], false, 3.4, 0.55)
                    } else {
                        ([0.92, 0.78, 0.58], false, 1.45, 0.85)
                    }
                };
                self.fire_puffs.push(FireSmokePuff {
                    pos: m.pos + exhaust_back * 2.2,
                    vel: exhaust_back * (12.0 + if is_ignition { 18.0 } else { 0.0 }),
                    age: 0.0,
                    max_age: pmax,
                    radius: prad,
                    color: pcol,
                    dark_smoke: dark,
                });
            }

            // Proximity & Solid Obstacle Detonation Check (Asteroids + Fighters + Capital Subsystems + Armored Hull!)
            if self.asteroids.iter().any(|&(ap, ar, _)| closest_point_on_segment(prev_pos, m.pos, ap).distance(ap) < ar * 0.88 + 2.2) {
                let heavy_shld = matches!(m.kind, OrdnanceKind::ProtonTorpedo | OrdnanceKind::IonPulse);
                let col = if heavy_shld {
                    [0.32, 0.90, 1.0]
                } else if m.kind == OrdnanceKind::Qaam {
                    [1.0, 0.36, 0.86]
                } else {
                    [1.0, 0.62, 0.18]
                };
                missile_blasts.push((m.pos, m.splash_radius * 0.85, m.damage * 0.35, heavy_shld, m.from_player, None, col));
                m.ttl = 0.0;
                continue;
            }
            if is_allied_missile {
                let mut detonated = false;
                let mut direct_fighter: Option<usize> = None;
                let prox_pad = if matches!(m.kind, OrdnanceKind::ProtonTorpedo | OrdnanceKind::IonPulse) {
                    10.5
                } else {
                    7.5
                };
                for (ei, e) in self.enemies.iter().enumerate() {
                    if !e.alive {
                        continue;
                    }
                    let hr = e.class.collision_radius() + prox_pad;
                    // Swept segment closest-point prevents high-speed missiles tunneling past small fighters!
                    let closest = closest_point_on_segment(prev_pos, m.pos, e.pos);
                    if closest.distance(e.pos) < hr {
                        // Heavy Ion Pulse deals 2.6x bonus against shields to strip Aces & Gunships fast!
                        let eff = if m.kind == OrdnanceKind::IonPulse && e.shield > 0.0 {
                            m.damage + e.shield.min(m.damage * 1.6)
                        } else {
                            m.damage
                        };
                        hit_fighters.push((ei, eff, m.from_player));
                        direct_fighter = Some(ei);
                        detonated = true;
                        break;
                    }
                }
                if !detonated && !self.mission_obj.nodes.is_empty() {
                    let heavy_ord = matches!(m.kind, OrdnanceKind::ProtonTorpedo | OrdnanceKind::IonPulse);
                    for (ni, n) in self.mission_obj.nodes.iter().enumerate() {
                        if n.alive {
                            let closest = closest_point_on_segment(prev_pos, m.pos, n.pos);
                            if closest.distance(n.pos) < n.radius + 10.5 {
                                hit_mission_nodes.push((ni, m.damage, heavy_ord, m.from_player));
                                detonated = true;
                                break;
                            }
                        }
                    }
                }
                if !detonated && !self.capital.destroyed {
                    let heavy_shld = matches!(m.kind, OrdnanceKind::ProtonTorpedo | OrdnanceKind::IonPulse);
                    for (si, sub) in self.capital.subsystems.iter().enumerate() {
                        if sub.alive {
                            let wp = self.capital.subsystem_world_pos(si);
                            let closest = closest_point_on_segment(prev_pos, m.pos, wp);
                            if closest.distance(wp) < sub.radius + 9.0 {
                                hit_subs.push((si, m.damage, heavy_shld, m.from_player));
                                detonated = true;
                                break;
                            }
                        }
                    }
                    if !detonated && self.capital.closest_hull_collision(m.pos, 3.6).is_some() {
                        let hull_dmg = if heavy_shld { m.damage * 1.15 } else { m.damage * 0.45 };
                        hit_cap_hull.push((m.pos, hull_dmg, m.from_player));
                        detonated = true;
                    }
                }
                if !detonated && !self.supply_frigates.is_empty() {
                    let heavy_shld = matches!(m.kind, OrdnanceKind::ProtonTorpedo | OrdnanceKind::IonPulse);
                    for (fi, f) in self.supply_frigates.iter().enumerate() {
                        if f.destroyed || f.escaped {
                            continue;
                        }
                        let targeting_this_hardpoint = matches!(m.target, Some(TargetId::FrigateHardpoint(tfi, _)) if tfi == fi);
                        let targeting_this_hull = m.target == Some(TargetId::FrigateHull(fi))
                            || self.locked_target == Some(TargetId::FrigateHull(fi));
                        for (hi, hp) in f.hardpoints.iter().enumerate() {
                            if hp.alive {
                                let wp = f.hardpoint_world_pos(hi);
                                let closest = closest_point_on_segment(prev_pos, m.pos, wp);
                                if closest.distance(wp) < hp.radius + 11.5 {
                                    let hdmg = if heavy_shld { m.damage * 1.45 } else { m.damage };
                                    hit_frigate_hps.push((fi, hi, hdmg, m.from_player));
                                    detonated = true;
                                    break;
                                }
                            }
                        }
                        // NEVER detonate a hardpoint-locked seeker prematurely on the frigate's hull sphere!
                        // And only apply lethal hull damage if the player deliberately locked the frigate hull!
                        if !detonated && !targeting_this_hardpoint {
                            let closest = closest_point_on_segment(prev_pos, m.pos, f.pos);
                            if closest.distance(f.pos) < f.collision_radius + 7.5 {
                                if targeting_this_hull {
                                    let hdmg = if heavy_shld { m.damage * 1.45 } else { m.damage };
                                    hit_frigate_hulls.push((fi, hdmg, m.from_player));
                                } else {
                                    rock_impacts.push((m.pos, [0.24, 0.90, 1.0], 9.0));
                                }
                                detonated = true;
                            }
                        }
                        if detonated {
                            break;
                        }
                    }
                }
                if detonated {
                    let heavy_shld = matches!(m.kind, OrdnanceKind::ProtonTorpedo | OrdnanceKind::IonPulse);
                    let col = if heavy_shld {
                        [0.32, 0.92, 1.0]
                    } else if m.kind == OrdnanceKind::Qaam {
                        [1.0, 0.36, 0.88]
                    } else {
                        [1.0, 0.62, 0.18]
                    };
                    missile_blasts.push((m.pos, m.splash_radius, m.damage * 0.45, heavy_shld, m.from_player, direct_fighter, col));
                    m.ttl = 0.0;
                }
            } else if m.from_neutral {
                // Neutral crossfire missiles detonate in vivid sparks against rival orbital ships
                if let Some(TargetId::Fighter(ti)) = m.target
                    && let Some(te) = self.enemies.get(ti)
                    && te.alive
                    && m.pos.distance(te.pos) < te.class.collision_radius() + 4.0
                {
                    missile_blasts.push((m.pos, 15.0, 0.0, false, false, None, [1.0, 0.68, 0.22]));
                    m.ttl = 0.0;
                }
            } else if closest_point_on_segment(prev_pos, m.pos, ppos).distance(ppos) < 7.8 {
                player_hits.push((m.damage, prev_pos));
                missile_blasts.push((m.pos, 16.0, 0.0, false, false, None, [1.0, 0.28, 0.18]));
                m.ttl = 0.0;
            }
        }
        self.missiles.retain(|m| m.ttl > 0.0);
        if evaded_now > 0 {
            self.missiles_evaded += evaded_now;
            self.score += evaded_now * 150;
            self.evade_banner_timer = 2.6;
            self.trigger_rumble(0.24, 0.42, 120);
            if self.live_audio {
                play_space_sfx("mgs_sithfly1", 112);
            }
            self.say(
                "ATTON",
                "WOOHOO! MISSILE EVADED -- BLEW RIGHT PAST OUR STERN! NICE PULL!",
                [0.24, 1.0, 0.68],
                3.0,
            );
        }

        // Apply bolt, rock-cover, capital hull armor, and missile splash effects
        for (rpos, rcol, rrad) in rock_impacts {
            self.explosions.push(ExplosionFx { pos: rpos, age: 0.0, max_age: 0.28, max_radius: rrad, color: rcol });
        }
        for (hpos, hdmg, fp) in hit_cap_hull {
            if !self.capital.destroyed {
                if self.capital_phase_locked() {
                    self.explosions.push(ExplosionFx { pos: hpos, age: 0.0, max_age: 0.34, max_radius: 10.5, color: [0.36, 0.80, 1.0] });
                    continue;
                }
                let was_neutral = self.capital.iff != ShipIff::Hostile;
                if fp && was_neutral && !self.capital.attacked_by_player {
                    self.capital.attacked_by_player = true;
                    self.dark_side_points = self.dark_side_points.saturating_add(4);
                    self.dark_side_banner = Some(("DARK SIDE POINTS GAINED (+4)  //  ATTACKING NON-HOSTILE WARSHIP!".to_string(), 4.2));
                    self.say("ATTON", "ARE YOU CRAZY?! YOU'RE FIRING ON A NON-HOSTILE CAPITAL SHIP!", [1.0, 0.28, 0.24], 4.0);
                }
                if self.capital.shield > 0.0 && self.capital.shield_gen_alive() {
                    let sh = self.capital.shield.min(hdmg * 0.85);
                    self.capital.shield -= sh;
                    self.capital.hull = (self.capital.hull - (hdmg - sh)).max(0.0);
                    self.explosions.push(ExplosionFx { pos: hpos, age: 0.0, max_age: 0.34, max_radius: 7.5, color: [0.30, 0.88, 1.0] });
                } else {
                    self.capital.hull = (self.capital.hull - hdmg).max(0.0);
                    self.explosions.push(ExplosionFx { pos: hpos, age: 0.0, max_age: 0.38, max_radius: 8.5, color: [1.0, 0.56, 0.18] });
                }
                if fp {
                    self.gun_hit_marker = 1.0;
                    self.shots_hit += 1;
                }
                if self.capital.hull <= 0.0 {
                    self.capital.destroyed = true;
                    self.capital.dying = true;
                    self.capital.dying_timer = 3.6;
                    self.capital.dying_blast_cd = 0.0;
                    let cpos = self.capital.pos;
                    let cname = self.capital.name;
                    self.spawn_explosion_and_debris(cpos, Vec3::ZERO, 68.0, 18, [0.45, 0.90, 1.0]);
                    if was_neutral {
                        if fp {
                            self.dark_side_points = self.dark_side_points.saturating_add(16);
                            self.dark_side_banner = Some((
                                format!("DARK SIDE POINTS GAINED (+16)  //  {cname} DESTROYED!"),
                                5.5,
                            ));
                        }
                        if self.capital.iff == ShipIff::Friendly && self.mission == StarfighterMission::RepublicConvoyEscort {
                            self.finished = true;
                            self.won = false;
                            self.phase = CombatPhase::Outro;
                            self.outro_timer = 0.0;
                            self.say("ATTON", format!("WE BLEW UP THE {cname}!! ESCORT MISSION FAILED!"), [1.0, 0.24, 0.22], 5.0);
                        } else {
                            self.say("KREIA", format!("{cname} SHATTERED -- AN ECHO OF NEEDLESS DESTRUCTION."), [1.0, 0.34, 0.24], 4.5);
                        }
                    } else {
                        self.score += 1500;
                        self.say("ATTON", format!("BOOM!! {cname} REACTOR BREACH -- WATCH HER BREAK APART!!"), [0.36, 1.0, 0.65], 4.5);
                    }
                }
            }
        }

        // Apply bolt & missile damage + splash waves
        for (ei, d, fp) in hit_fighters {
            self.damage_fighter(ei, d, false, fp);
        }
        for (si, d, is_p, fp) in hit_subs {
            self.damage_subsystem(si, d, is_p, fp);
        }
        for (fi, hi, d, fp) in hit_frigate_hps {
            self.damage_frigate_hardpoint(fi, hi, d, fp);
        }
        for (fi, d, fp) in hit_frigate_hulls {
            self.damage_frigate_hull(fi, d, fp);
        }
        for (ni, d, is_heavy, fp) in hit_mission_nodes {
            self.damage_mission_node(ni, d, is_heavy, fp);
        }
        for (bpos, brad, splash_d, is_p, fp, direct_fighter, col) in missile_blasts {
            self.explosions.push(ExplosionFx {
                pos: bpos,
                age: 0.0,
                max_age: if is_p { 1.15 } else { 0.72 },
                max_radius: brad,
                color: col,
            });
            if splash_d > 1.0 && fp {
                for ei in 0..self.enemies.len() {
                    if Some(ei) == direct_fighter {
                        continue;
                    }
                    if self.enemies[ei].alive
                        && self.enemies[ei].iff == ShipIff::Hostile
                        && self.enemies[ei].pos.distance(bpos) < brad
                    {
                        self.damage_fighter(ei, splash_d, false, true);
                    }
                }
            }
        }

        // 3. Step Flares
        for f in &mut self.flares {
            f.pos += f.vel * dt;
            f.vel *= (1.0 - 0.85 * dt).max(0.0);
            f.ttl -= dt;
        }
        self.flares.retain(|f| f.ttl > 0.0);

        // 4. Step AC8 Dynamic Wreckage Debris Physics (can smash & kill nearby fighters!)
        let mut debris_hits: Vec<(usize, f32)> = Vec::new();
        for d in &mut self.debris {
            d.pos += d.vel * dt;
            d.rot += d.ang_vel * dt;
            d.ttl -= dt;
            d.hot = (d.hot - dt * 0.45).max(0.0);
            if d.lethal_timer > 0.0 {
                d.lethal_timer -= dt;
                for (ei, e) in self.enemies.iter().enumerate() {
                    if e.alive && e.iff == ShipIff::Hostile && d.pos.distance(e.pos) < 5.8 && d.vel.length() > 18.0 {
                        debris_hits.push((ei, 36.0));
                        d.lethal_timer = 0.0;
                        break;
                    }
                }
                if d.pos.distance(ppos) < 7.5 && d.vel.length() > 24.0 && d.lethal_timer < 0.70 {
                    player_hits.push((8.0, d.pos));
                    d.lethal_timer = 0.0;
                }
            }
        }
        self.debris.retain(|d| d.ttl > 0.0);
        for (ei, dmg) in debris_hits {
            self.damage_fighter(ei, dmg, true, true);
        }

        // 5. Step Explosions, 3D Shockwave Rings, Billowing Fire/Smoke Puffs & Player Damage
        for ex in &mut self.explosions {
            ex.age += dt;
        }
        self.explosions.retain(|ex| ex.age < ex.max_age);
        for sr in &mut self.shock_rings {
            sr.age += dt;
        }
        self.shock_rings.retain(|sr| sr.age < sr.max_age);
        for fp in &mut self.fire_puffs {
            fp.age += dt;
            fp.pos += fp.vel * dt;
            fp.vel *= (1.0 - 0.55 * dt).max(0.0);
        }
        self.fire_puffs.retain(|fp| fp.age < fp.max_age);
        for (dmg, hit_pt) in player_hits {
            self.apply_player_damage_from(dmg, hit_pt);
        }
    }

    /// Returns the exact set of GPU-instanced 3D models required for the active mission / showcase
    /// (preloaded in parallel on frame 1 so there is ZERO mid-fight stutter and ZERO wasted VRAM!).
    pub(crate) fn required_model_ids(&self) -> Vec<SpaceModelId> {
        let mut req = Vec::with_capacity(20);
        if self.studio_showcase.is_some() {
            // Studio showcase instances themselves carry the exact models for the requested turntable page!
            return req;
        }
        req.extend_from_slice(&[
            SpaceModelId::EbonHawk,
            SpaceModelId::EbonHawkCockpit,
            SpaceModelId::EbonHawkYoke,
            SpaceModelId::PilotArmRight,
            SpaceModelId::PilotArmLeft,
            SpaceModelId::Turret,
            SpaceModelId::MissileConcussion,
            SpaceModelId::MissileProton,
            SpaceModelId::MissileCluster,
            SpaceModelId::MissileIon,
            SpaceModelId::Wreckage0,
            SpaceModelId::Wreckage1,
            SpaceModelId::Wreckage2,
            SpaceModelId::Wreckage3,
        ]);
        if !self.asteroids.is_empty() {
            req.push(SpaceModelId::Asteroid);
        }
        if !self.wingmen.is_empty() {
            req.push(SpaceModelId::AurekStrikefighter);
        }
        // Always include mission-specific planets & potential mid-mission spawns (e.g. Telos Scuttle Wing)
        match self.mission {
            StarfighterMission::PeragusDebris => {
                req.push(SpaceModelId::Planet0);
                req.push(SpaceModelId::InterdictorCruiser);
                req.push(SpaceModelId::S250ChelaAce);
                req.push(SpaceModelId::HeraldGunship);
                req.push(SpaceModelId::TibannaTanker);
                req.push(SpaceModelId::ClassViHauler);
            }
            StarfighterMission::NarShaddaaConvoy => {
                req.push(SpaceModelId::Planet1);
                req.push(SpaceModelId::InexpugnableCarrier);
                req.push(SpaceModelId::HuttFighter);
                req.push(SpaceModelId::ExchangeFighter);
                req.push(SpaceModelId::HeraldGunship);
            }
            StarfighterMission::NalHuttaYachtHeist => {
                req.push(SpaceModelId::Planet1);
                req.push(SpaceModelId::Planet3);
                req.push(SpaceModelId::HuttCruiser);
                req.push(SpaceModelId::HeraldGunship);
            }
            StarfighterMission::ExchangeShadowFleet => {
                req.push(SpaceModelId::Planet1);
                req.push(SpaceModelId::ExchangeYacht);
                req.push(SpaceModelId::HeraldGunship);
            }
            StarfighterMission::DxunMandalorianRaid => {
                req.push(SpaceModelId::Planet3);
                req.push(SpaceModelId::Planet2);
                req.push(SpaceModelId::MandoKandosii);
                req.push(SpaceModelId::MandoBasilisk);
            }
            StarfighterMission::OnderonBlockade => {
                req.push(SpaceModelId::Planet2);
                req.push(SpaceModelId::Planet3);
                req.push(SpaceModelId::HammerheadCruiser);
            }
            StarfighterMission::RepublicConvoyEscort => {
                req.push(SpaceModelId::Planet2);
                req.push(SpaceModelId::Planet3);
                req.push(SpaceModelId::RepublicBattleship);
                req.push(SpaceModelId::ForayCruiser);
                req.push(SpaceModelId::S250ChelaAce);
                req.push(SpaceModelId::HeraldGunship);
            }
            StarfighterMission::TelosExchangeAmbush => {
                req.push(SpaceModelId::Planet5);
                req.push(SpaceModelId::RepublicBattleship);
                req.push(SpaceModelId::ExchangeFighter); // Scuttle Wing reinforcement!
                req.push(SpaceModelId::LethiskFreighter);
                req.push(SpaceModelId::Kt400Carrier);
            }
            StarfighterMission::UnknownRegionsVanguard => {
                req.push(SpaceModelId::Planet4);
                req.push(SpaceModelId::CenturionDreadnought);
                req.push(SpaceModelId::ForayCruiser);
                req.push(SpaceModelId::S250ChelaAce);
                req.push(SpaceModelId::HeraldGunship);
            }
        }
        for e in &self.enemies {
            let mid = match e.class {
                EnemyClass::ForayBlockadeRunner => SpaceModelId::ForayCruiser,
                EnemyClass::InexpugnableCarrier => SpaceModelId::InexpugnableCarrier,
                EnemyClass::MandoDavaab => SpaceModelId::MandoDavaab,
                EnemyClass::MandoBasilisk => SpaceModelId::MandoBasilisk,
                EnemyClass::MandoJehaveyir => SpaceModelId::MandoJehaveyir,
                EnemyClass::HuttFighter => SpaceModelId::HuttFighter,
                EnemyClass::HuttYacht => SpaceModelId::HuttYacht,
                EnemyClass::ExchangeFighter => SpaceModelId::ExchangeFighter,
                EnemyClass::ExchangeYacht => SpaceModelId::ExchangeYacht,
                EnemyClass::DynamicFreighter => SpaceModelId::DynamicMerchant,
                EnemyClass::BulkCargoHauler => SpaceModelId::ClassViHauler,
                EnemyClass::LethiskFreighter => SpaceModelId::LethiskFreighter,
                EnemyClass::MinisterLiner => SpaceModelId::MinistryShuttle,
                EnemyClass::HoloNetCommsShip => SpaceModelId::HoloNetComms,
                EnemyClass::Kt400Carrier => SpaceModelId::Kt400Carrier,
                EnemyClass::TibannaTanker => SpaceModelId::TibannaTanker,
                EnemyClass::HeavyGunship => SpaceModelId::HeraldGunship,
                EnemyClass::SithAce => SpaceModelId::S250ChelaAce,
                EnemyClass::SithInterceptor => {
                    if self.mission == StarfighterMission::OnderonBlockade {
                        SpaceModelId::S100Stinger
                    } else {
                        SpaceModelId::SithInterceptor
                    }
                }
            };
            if !req.contains(&mid) {
                req.push(mid);
            }
        }
        req
    }

    // --- 3D Scene + Retail KOTOR II Models + Volumetric Additive VFX + Ace Combat 8 HUD -------------

    pub(crate) fn build_scene(
        &self,
        aspect: f32,
    ) -> (
        Uniforms3D,
        Vec<(SpaceModelId, Mat4)>,
        Vec<Vert3D>,
        Vec<Vert3D>,
        Vec<Vert2D>,
        (u32, u32),
    ) {
        let mut instances: Vec<(SpaceModelId, Mat4)> = Vec::with_capacity(96);
        let mut mb = MeshBuilder::new();
        let mut add_fx = MeshBuilder::new();

        let near = if self.camera_mode == SpaceCameraMode::Cockpit { 0.08 } else { 0.5 };
        let proj = Mat4::perspective_rh(self.cam_fov_deg.to_radians(), aspect, near, 6800.0);
        let safe_up = if self.cam_up.is_finite() && self.cam_up.length_squared() > 1e-4 {
            self.cam_up.normalize()
        } else {
            Vec3::Y
        };
        let view = Mat4::look_at_rh(self.cam_pos, self.cam_look, safe_up);
        let vp = proj * view;

        // Clean HUD-Free Close-Up Studio Turntable QA Mode (`REDEMPTION_SPACE_SHOT_MODE=turntable_*`)!
        if let Some(page) = self.studio_showcase {
            return self.build_studio_showcase(page, aspect);
        }

        let (sky_top, sky_hor, sky_acc, planet_idx, moon_idx, sun_dir, sun_rgb, theme_id, planet_fill) = match self.mission {
            StarfighterMission::PeragusDebris => (
                [0.012, 0.008, 0.018, 1.0],
                [0.085, 0.032, 0.014, 1.0],
                [1.0, 0.46, 0.14, 1.0],
                0usize, // planet_01 Peragus II (molten shattered mining world!)
                None,
                Vec3::new(0.36, 0.26, -0.89).normalize(), // Dying Peragus Crimson-Amber Star!
                [1.0, 0.72, 0.44],
                0.0f32,
                [1.0, 0.42, 0.14, 0.65],
            ),
            StarfighterMission::NarShaddaaConvoy | StarfighterMission::ExchangeShadowFleet => (
                [0.006, 0.014, 0.026, 1.0],
                [0.024, 0.068, 0.058, 1.0],
                [0.24, 0.92, 0.68, 1.0],
                1usize, // planet_03 Nar Shaddaa (ecumenopolis smuggler moon!)
                None,
                Vec3::new(-0.34, 0.30, -0.89).normalize(), // Y'Toub Golden Star!
                [1.0, 0.88, 0.64],
                1.0f32,
                [0.26, 0.84, 0.64, 0.58],
            ),
            StarfighterMission::NalHuttaYachtHeist => (
                [0.010, 0.012, 0.016, 1.0],
                [0.068, 0.056, 0.022, 1.0],
                [0.98, 0.78, 0.28, 1.0],
                1usize, // Nal Hutta / Nar Shaddaa golden Hutt Space backdrop!
                Some(3usize),
                Vec3::new(0.28, 0.36, -0.89).normalize(), // Y'Toub Amber-Gold Star!
                [1.0, 0.86, 0.52],
                1.0f32,
                [0.94, 0.72, 0.26, 0.62],
            ),
            StarfighterMission::DxunMandalorianRaid => (
                [0.006, 0.014, 0.022, 1.0],
                [0.022, 0.064, 0.052, 1.0],
                [0.36, 0.86, 0.54, 1.0],
                3usize, // Dxun Jungle Demon Moon foreground!
                Some(2usize), // Onderon rising in background!
                Vec3::new(0.26, 0.40, -0.88).normalize(), // Japrael Star over Dxun!
                [1.0, 0.92, 0.76],
                2.0f32,
                [0.32, 0.76, 0.48, 0.58],
            ),
            StarfighterMission::OnderonBlockade | StarfighterMission::RepublicConvoyEscort => (
                [0.005, 0.012, 0.032, 1.0],
                [0.028, 0.072, 0.165, 1.0],
                [0.28, 0.76, 1.0, 1.0],
                2usize, // planet_05 Onderon
                Some(3usize), // planet_04 Dxun moon!
                Vec3::new(0.22, 0.42, -0.88).normalize(), // Japrael (Canon Onderon G-Type Star!)
                [1.0, 0.94, 0.80],
                2.0f32,
                [0.28, 0.68, 0.96, 0.58],
            ),
            StarfighterMission::TelosExchangeAmbush => (
                [0.005, 0.014, 0.028, 1.0],
                [0.024, 0.078, 0.145, 1.0],
                [0.42, 0.84, 1.0, 1.0],
                5usize, // planet_02 Telos IV!
                None,
                Vec3::new(-0.26, 0.38, -0.88).normalize(), // Telos System Star!
                [0.94, 0.96, 1.0],
                2.0f32,
                [0.36, 0.78, 0.98, 0.60],
            ),
            StarfighterMission::UnknownRegionsVanguard => (
                [0.012, 0.005, 0.030, 1.0],
                [0.088, 0.018, 0.145, 1.0],
                [0.84, 0.28, 1.0, 1.0],
                4usize, // planet_09 Malachor V
                None,
                Vec3::new(0.30, 0.34, -0.89).normalize(), // Malachor Dying Blue-White Star!
                [0.78, 0.88, 1.0],
                3.0f32,
                [0.74, 0.26, 0.95, 0.62],
            ),
        };

        // 1. Heroic Real Retail KOTOR II 3D Orbital Planets (GPU-Instanced!)
        let planet_pos = self.cam_pos + Vec3::new(-640.0, 210.0, -1180.0);
        let planet_xf = Mat4::from_translation(planet_pos)
            * Mat4::from_rotation_y(self.elapsed * 0.014 + 0.6)
            * Mat4::from_scale(Vec3::splat(465.0));
        instances.push((SpaceModelId::planet(planet_idx), planet_xf));
        if let Some(mi) = moon_idx {
            let moon_pos = self.cam_pos + Vec3::new(560.0, 285.0, -1020.0);
            let moon_xf = Mat4::from_translation(moon_pos)
                * Mat4::from_rotation_y(-self.elapsed * 0.022)
                * Mat4::from_scale(Vec3::splat(168.0));
            instances.push((SpaceModelId::planet(mi), moon_xf));
        }

        // 2. Player Craft — Cycles-Baked 2K PBR *Ebon Hawk* (Chase/Cinema) OR Sculpted 3D PBR Cockpit!
        let player_xf = Mat4::from_translation(self.player_pos) * Mat4::from_quat(self.player_orient);
        let show_cockpit_interior = self.camera_mode == SpaceCameraMode::Cockpit
            && !matches!(self.phase, CombatPhase::Outro | CombatPhase::Debrief | CombatPhase::FadeOut);
        if show_cockpit_interior {
            let cockpit_xf = self.cockpit_world_xf();
            instances.push((SpaceModelId::EbonHawkCockpit, cockpit_xf));
            self.emit_cockpit_interior(cockpit_xf, &mut instances, &mut mb, &mut add_fx);
        }
        if self.camera_mode == SpaceCameraMode::Chase
            || matches!(self.phase, CombatPhase::Outro | CombatPhase::Debrief | CombatPhase::FadeOut)
        {
            instances.push((SpaceModelId::EbonHawk, player_xf));

            for turr in [&self.dorsal_turret, &self.ventral_turret] {
                let tq = Quat::from_euler(glam::EulerRot::YXZ, turr.yaw, turr.pitch, 0.0);
                let mount_xf = player_xf * Mat4::from_translation(turr.local_mount);
                let ring_xf = mount_xf * Mat4::from_rotation_x(PI * 0.5);
                mb.push_frustum_z(ring_xf, -0.18, 0.96, 0.16, 0.78, 12, [0.46, 0.44, 0.42, 0.0]);
                let recoil_z = turr.recoil * 0.45;
                let barrel_xf = mount_xf * Mat4::from_quat(tq) * Mat4::from_translation(Vec3::new(0.0, 0.0, recoil_z));
                instances.push((SpaceModelId::Turret, barrel_xf));
                // Sleek 10-sided cylindrical machined heavy twin laser barrels + cooling jackets + glowing emerald emitters
                for bx in [-0.34f32, 0.34] {
                    let b_xf = barrel_xf * Mat4::from_translation(Vec3::new(bx, 0.08, 0.0));
                    mb.push_frustum_z(b_xf, -0.25, 0.17, -1.05, 0.14, 10, [0.38, 0.40, 0.44, 0.0]);
                    mb.push_frustum_z(b_xf, -1.05, 0.11, -3.28, 0.085, 10, [0.58, 0.60, 0.65, 0.0]);
                    mb.push_frustum_z(b_xf, -3.25, 0.115, -3.52, 0.095, 10, [0.24, 1.0, 0.62, 1.0]);
                }
                if turr.muzzle_flash > 0.05 {
                    let tip = barrel_xf.transform_point3(Vec3::new(0.0, 0.08, -3.62));
                    Self::emit_billboard_glow(
                        &mut add_fx,
                        tip,
                        self.cam_pos,
                        1.55 * turr.muzzle_flash,
                        [0.45, 1.0, 0.72],
                    );
                }
            }

            // Canonical KOTOR II *Ebon Hawk* Twin Circular Sublight Turbine Bells ONLY!
            // Empirically aligned to `v_ehawk` raw stern circular engine nozzles (`PerMov07`/`NarMov01`/`OndMov03`
            // rich incandescent amber-orange):
            //   - Port circular turbine bell:      (-1.83, +0.30, +6.80), rad 0.74
            //   - Starboard circular turbine bell: (+1.83, +0.30, +6.80), rad 0.74
            let burn = self.engine_burn.clamp(0.04, 1.35);
            let (outer_col, core_col) = if self.afterburner_active {
                ([0.92, 0.42, 0.09], [1.0, 0.72, 0.28]) // Crisp KOTOR II full-thrust amber-orange ion blaze!
            } else if burn < 0.16 {
                ([0.42, 0.16, 0.03], [0.75, 0.34, 0.08]) // Warm idling ember inside circular bells in FA OFF!
            } else {
                ([0.82, 0.34, 0.07], [0.96, 0.62, 0.20]) // Canonical KOTOR II warm incandescent amber-orange!
            };
            let plume_len = if burn < 0.16 {
                0.35 + burn * 1.8
            } else {
                1.25 + burn * 1.95 + if self.afterburner_active { 0.85 } else { 0.0 }
            };
            for ex in [-1.83f32, 1.83] {
                let bell_core = player_xf.transform_point3(Vec3::new(ex, 0.30, 6.76));
                let nozzle_lip = player_xf.transform_point3(Vec3::new(ex, 0.30, 6.82));
                // Focused glowing circular turbine core seated flush inside each stern engine bell!
                Self::emit_billboard_glow(
                    &mut add_fx,
                    bell_core,
                    self.cam_pos,
                    0.58 + burn * 0.11,
                    [core_col[0] * 0.78, core_col[1] * 0.78, core_col[2] * 0.78],
                );
                Self::emit_billboard_glow(
                    &mut add_fx,
                    bell_core,
                    self.cam_pos,
                    0.86 + burn * 0.18,
                    [outer_col[0] * 0.32, outer_col[1] * 0.32, outer_col[2] * 0.32],
                );
                Self::emit_afterburner_plume(
                    &mut add_fx,
                    nozzle_lip,
                    -self.forward(),
                    self.right(),
                    self.up(),
                    0.40,
                    plume_len,
                    [outer_col[0] * 0.72, outer_col[1] * 0.72, outer_col[2] * 0.72],
                );
            }

            // 3D Pressurized Cold-Gas RCS Attitude Thruster Air Bursts (Pitch / Yaw / Roll / Retro-Brake!)
            for (loc_p, loc_dir, mag) in self.active_rcs_nozzles() {
                let wp = player_xf.transform_point3(loc_p);
                let wdir = (self.player_orient * loc_dir).normalize_or_zero();
                Self::emit_rcs_burst(&mut add_fx, wp, wdir, self.cam_pos, mag);
            }
            for pf in &self.rcs_puffs {
                let t = (pf.age / pf.max_age).clamp(0.0, 1.0);
                let fade = (1.0 - t).powf(1.8) * 0.16;
                let r = pf.size * (0.55 + t * 0.85);
                Self::emit_billboard_glow(
                    &mut add_fx,
                    pf.pos,
                    self.cam_pos,
                    r,
                    [0.84 * fade, 0.91 * fade, 0.98 * fade],
                );
            }

            if self.shield_boost_timer > 0.0 || self.shield_hit_flash > 0.05 {
                let glow = (self.shield_hit_flash * 0.65).max(if self.shield_boost_timer > 0.0 { 0.35 } else { 0.0 });
                Self::emit_billboard_glow(&mut add_fx, self.player_pos, self.cam_pos, 9.2, [0.18 * glow, 0.78 * glow, 1.0 * glow]);
            }
        }

        // Delicate translucent High-G Wingtip Vortex Wisps (never solid white rails!)
        for tr in &self.wingtip_trails {
            Self::emit_ribbon(&mut add_fx, tr, self.cam_pos, 0.13, [0.22, 0.42, 0.56]);
        }

        // Force Repulse Shockwave Ring
        if self.shockwave_radius > 0.5 {
            let r = self.shockwave_radius;
            for k in 0..32 {
                let a0 = TAU * k as f32 / 32.0;
                let a1 = TAU * (k + 1) as f32 / 32.0;
                let v0 = self.player_pos + Vec3::new(a0.cos() * r, 0.0, a0.sin() * r);
                let v1 = self.player_pos + Vec3::new(a1.cos() * r, 0.0, a1.sin() * r);
                add_fx.push_quad(v0, v1, v1 + Vec3::Y * 3.8, v0 + Vec3::Y * 3.8, [0.36, 0.94, 1.0, 1.0]);
            }
        }

        // 4. Allied Republic *Aurek*-class Tactical Strikefighter Wingmen (GPU-Instanced!)
        for wm in &self.wingmen {
            let wxf = Mat4::from_translation(wm.pos) * Mat4::from_quat(wm.orient);
            instances.push((SpaceModelId::AurekStrikefighter, wxf));
            let wfwd = (wm.orient * Vec3::NEG_Z).normalize();
            let wright = (wm.orient * Vec3::X).normalize();
            let wup = (wm.orient * Vec3::Y).normalize();
            for ex in [-0.72f32, 0.72] {
                let ep = wxf.transform_point3(Vec3::new(ex, 0.02, 5.55));
                Self::emit_afterburner_plume(&mut add_fx, ep, -wfwd, wright, wup, 0.48, 5.4, [0.28, 0.86, 1.0]);
            }
        }

        // 5. High-Poly Cycles-Baked 2K PBR Multi-Faction Fleet + AC8 Fiery Death-Spiral Trails!
        for e in &self.enemies {
            if !e.alive && !e.dying {
                continue;
            }
            let exf = Mat4::from_translation(e.pos) * Mat4::from_quat(e.orient);
            let efwd = (e.orient * Vec3::NEG_Z).normalize();
            let eright = (e.orient * Vec3::X).normalize();
            let eup = (e.orient * Vec3::Y).normalize();
            let model_id = match e.class {
                EnemyClass::ForayBlockadeRunner => SpaceModelId::ForayCruiser,
                EnemyClass::InexpugnableCarrier => SpaceModelId::InexpugnableCarrier,
                EnemyClass::MandoDavaab => SpaceModelId::MandoDavaab,
                EnemyClass::MandoBasilisk => SpaceModelId::MandoBasilisk,
                EnemyClass::MandoJehaveyir => SpaceModelId::MandoJehaveyir,
                EnemyClass::HuttFighter => SpaceModelId::HuttFighter,
                EnemyClass::HuttYacht => SpaceModelId::HuttYacht,
                EnemyClass::ExchangeFighter => SpaceModelId::ExchangeFighter,
                EnemyClass::ExchangeYacht => SpaceModelId::ExchangeYacht,
                EnemyClass::DynamicFreighter => SpaceModelId::DynamicMerchant,
                EnemyClass::BulkCargoHauler => SpaceModelId::ClassViHauler,
                EnemyClass::LethiskFreighter => SpaceModelId::LethiskFreighter,
                EnemyClass::MinisterLiner => SpaceModelId::MinistryShuttle,
                EnemyClass::HoloNetCommsShip => SpaceModelId::HoloNetComms,
                EnemyClass::Kt400Carrier => SpaceModelId::Kt400Carrier,
                EnemyClass::TibannaTanker => SpaceModelId::TibannaTanker,
                EnemyClass::HeavyGunship => SpaceModelId::HeraldGunship,
                EnemyClass::SithAce => SpaceModelId::S250ChelaAce,
                EnemyClass::SithInterceptor => {
                    if self.mission == StarfighterMission::OnderonBlockade {
                        SpaceModelId::S100Stinger
                    } else {
                        SpaceModelId::SithInterceptor
                    }
                }
            };
            instances.push((model_id, exf));

            if e.dying {
                // === ACE COMBAT 8 FLAMING DEATH-SPIRAL VISUALS (Blazing Hull Fire + Thick Fire/Smoke Ribbon!) ===
                let rad = e.class.collision_radius();
                let flicker = 0.78 + 0.34 * (self.elapsed * 26.0 + e.phase * 5.0).sin();
                // Intense burning hull breach fireballs clinging to the spinning doomed fuselage!
                Self::emit_billboard_glow(&mut add_fx, e.pos, self.cam_pos, rad * 0.92 * flicker, [1.65, 0.54, 0.10]);
                Self::emit_billboard_glow(&mut add_fx, e.pos + eright * (rad * 0.25), self.cam_pos, rad * 0.56 * flicker, [1.85, 1.38, 0.45]);
                // Thick flaming orange-gold corkscrew fire contrail ribbon + incandescent white-hot inner core!
                if e.death_trail.len() >= 2 {
                    Self::emit_ribbon(&mut add_fx, &e.death_trail, self.cam_pos, (rad * 0.32).clamp(1.6, 5.2), [1.55, 0.46, 0.08]);
                    Self::emit_ribbon(&mut add_fx, &e.death_trail, self.cam_pos, (rad * 0.14).clamp(0.75, 2.4), [1.85, 1.25, 0.42]);
                }
            } else {
                match e.class {
                    EnemyClass::ForayBlockadeRunner => {
                        for &(ex, ey, ez, er) in &[(0.0f32, 2.8, 46.5, 3.2), (-5.2, -0.6, 46.5, 2.9), (5.2, -0.6, 46.5, 2.9)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, ez));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, er * 0.78, er * 3.8, [1.0, 0.56, 0.18]);
                        }
                    }
                    EnemyClass::InexpugnableCarrier => {
                        for &(ex, ey, ez, er) in &[(-18.0f32, 3.8, 86.0, 5.2), (18.0, 3.8, 86.0, 5.2), (-9.5, -4.6, 86.0, 4.6), (9.5, -4.6, 86.0, 4.6)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, ez));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, er * 0.80, er * 3.6, [0.32, 0.82, 1.0]);
                        }
                    }
                    EnemyClass::MandoJehaveyir => {
                        for &(ex, ey, ez, er) in &[(-9.2f32, 2.2, 56.0, 3.6), (9.2, 2.2, 56.0, 3.6), (-6.4, -3.4, 56.0, 3.0), (6.4, -3.4, 56.0, 3.0)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, ez));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, er * 0.8, er * 3.8, [1.0, 0.42, 0.10]);
                        }
                    }
                    EnemyClass::HuttYacht => {
                        for &(ex, ey, ez, er) in &[(-6.4f32, 0.4, 37.0, 2.6), (6.4, 0.4, 37.0, 2.6), (0.0, 1.6, 37.0, 3.0)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, ez));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, er * 0.8, er * 3.6, [0.30, 1.0, 0.48]);
                        }
                    }
                    EnemyClass::ExchangeYacht => {
                        for &(ex, ey, ez, er) in &[(-9.8f32, 1.8, 58.0, 3.6), (9.8, 1.8, 58.0, 3.6), (-5.2, -2.4, 58.0, 2.9), (5.2, -2.4, 58.0, 2.9)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, ez));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, er * 0.8, er * 3.6, [0.24, 0.88, 1.0]);
                        }
                    }
                    EnemyClass::MandoDavaab => {
                        for ex in [-0.85f32, 0.85] {
                            let ep = exf.transform_point3(Vec3::new(ex, 0.02, 5.4));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 0.56, 6.8, [1.0, 0.46, 0.10]);
                        }
                    }
                    EnemyClass::MandoBasilisk => {
                        for ex in [-1.12f32, 1.12] {
                            let ep = exf.transform_point3(Vec3::new(ex, -0.12, 6.0));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 0.72, 8.2, [1.0, 0.42, 0.08]);
                        }
                    }
                    EnemyClass::HuttFighter => {
                        for &(ex, ey, ez, er) in &[(-0.72f32, 0.04, 5.4, 0.52), (0.72, 0.04, 5.4, 0.52), (-4.95, -0.35, 3.9, 0.42), (4.95, -0.35, 3.9, 0.42)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, ez));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, er, 6.2, [0.28, 1.0, 0.42]);
                        }
                    }
                    EnemyClass::ExchangeFighter => {
                        for ex in [-0.72f32, 0.72] {
                            let ep = exf.transform_point3(Vec3::new(ex, 0.04, 5.0));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 0.52, 6.8, [1.0, 0.72, 0.18]);
                        }
                    }
                    EnemyClass::DynamicFreighter => {
                        for ex in [-2.55f32, 2.55] {
                            let ep = exf.transform_point3(Vec3::new(ex, 0.25, 9.6));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 1.05, 6.8, [1.0, 0.52, 0.16]);
                        }
                    }
                    EnemyClass::BulkCargoHauler => {
                        for &(ex, ey) in &[(-6.2f32, 2.6f32), (6.2, 2.6), (-6.2, -2.6), (6.2, -2.6)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, 35.0));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 1.9, 8.2, [1.0, 0.48, 0.14]);
                        }
                    }
                    EnemyClass::LethiskFreighter => {
                        for &(ex, ey, ez) in &[(-5.2f32, -0.6, 19.6), (1.2, 0.8, 19.6)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, ez));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 1.6, 8.4, [1.0, 0.46, 0.14]);
                        }
                    }
                    EnemyClass::MinisterLiner => {
                        for ex in [-1.65f32, 1.65] {
                            let ep = exf.transform_point3(Vec3::new(ex, 0.20, 9.6));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 0.92, 7.2, [0.32, 0.88, 1.0]);
                        }
                    }
                    EnemyClass::HoloNetCommsShip => {
                        for ex in [-3.2f32, 3.2] {
                            let ep = exf.transform_point3(Vec3::new(ex, 0.0, 20.6));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 1.35, 8.4, [0.28, 0.86, 1.0]);
                        }
                    }
                    EnemyClass::Kt400Carrier => {
                        for &(ex, ey, ez) in &[(0.0f32, 2.2, 17.6), (-12.2, -0.4, 23.2), (12.2, -0.4, 23.2)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, ez));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 1.85, 8.8, [1.0, 0.50, 0.16]);
                        }
                    }
                    EnemyClass::TibannaTanker => {
                        for &(ex, ey) in &[(-5.6f32, 2.4f32), (5.6, 2.4), (-5.6, -2.4), (5.6, -2.4)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, 30.2));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 1.85, 8.6, [1.0, 0.44, 0.14]);
                        }
                    }
                    EnemyClass::HeavyGunship => {
                        for ex in [-1.55f32, 1.55] {
                            let ep = exf.transform_point3(Vec3::new(ex, 0.22, 8.6));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 0.78, 7.6, [1.0, 0.36, 0.14]);
                        }
                    }
                    EnemyClass::SithAce => {
                        for &(ex, ey, ez) in &[(-1.02f32, 0.48, 5.85), (1.02, 0.48, 5.85), (-0.92, -0.62, 5.75), (0.92, -0.62, 5.75)] {
                            let ep = exf.transform_point3(Vec3::new(ex, ey, ez));
                            Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 0.56, 7.2, [1.0, 0.24, 0.36]);
                        }
                    }
                    EnemyClass::SithInterceptor => {
                        if self.mission == StarfighterMission::OnderonBlockade {
                            for ex in [-3.75f32, 3.75] {
                                let ep = exf.transform_point3(Vec3::new(ex, 0.04, 4.85));
                                Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 0.56, 6.4, [1.0, 0.42, 0.14]);
                            }
                        } else {
                            for ex in [-0.62f32, 0.62] {
                                let ep = exf.transform_point3(Vec3::new(ex, 0.04, 5.45));
                                Self::emit_afterburner_plume(&mut add_fx, ep, -efwd, eright, eup, 0.48, 6.2, [1.0, 0.24, 0.56]);
                            }
                        }
                    }
                }
            }
        }

        // 6. Sculpted Multi-Deck Cycles-Baked Capital Warship (GPU-Instanced!) + Live Subsystem & Collapse FX!
        self.emit_capital_warship(&mut instances, &mut add_fx);

        // 6.5. Telos Asteroid Belt Armed Exchange Supply Frigates, Contraband Pods, TSF Arrest & Purple Boarding Rings!
        for f in &self.supply_frigates {
            if (f.destroyed && !f.dying) || f.escaped {
                continue;
            }
            // Prominent 1.45x heavy-freighter visual presence so both Exchange Supply Frigates stand out unmistakably!
            let fxf = Mat4::from_translation(f.pos) * Mat4::from_quat(f.orient) * Mat4::from_scale(Vec3::splat(1.45));
            instances.push((f.model, fxf));
            let ffwd = (f.orient * Vec3::NEG_Z).normalize();
            let fright = (f.orient * Vec3::X).normalize();
            let fup = (f.orient * Vec3::Y).normalize();
            if !f.dying {
                let eng_col = if f.disarmed { [0.24, 0.86, 1.0] } else { [1.0, 0.52, 0.16] };
                for ex in [-5.4f32, 5.4] {
                    let ep = fxf.transform_point3(Vec3::new(ex, 0.2, 20.5));
                    Self::emit_afterburner_plume(&mut add_fx, ep, -ffwd, fright, fup, 2.2, 10.5, eng_col);
                }
            }
            for (hi, hp) in f.hardpoints.iter().enumerate() {
                let wp = f.hardpoint_world_pos(hi);
                if hp.alive {
                    // Distinct physical 3D turret/launcher pod housing + vivid pulsing targetable beacon!
                    let hxf = Mat4::from_translation(wp) * Mat4::from_quat(f.orient);
                    let pod_col = match hp.kind {
                        HardpointKind::DefenseTurret => [0.58, 0.20, 0.16, 0.0],
                        HardpointKind::MissileLauncher => [0.68, 0.44, 0.14, 0.0],
                    };
                    mb.push_box(hxf, Vec3::new(2.2, 1.7, 2.6), pod_col);
                    let pulse = 0.78 + 0.28 * (self.elapsed * 5.8 + hi as f32).sin();
                    let col = match hp.kind {
                        HardpointKind::DefenseTurret => [1.35 * pulse, 0.32 * pulse, 0.14 * pulse],
                        HardpointKind::MissileLauncher => [1.35 * pulse, 0.82 * pulse, 0.18 * pulse],
                    };
                    Self::emit_billboard_glow(&mut add_fx, wp, self.cam_pos, 6.2, col);
                } else {
                    let flicker = 0.60 + 0.40 * (self.elapsed * 9.0 + hi as f32).sin();
                    Self::emit_billboard_glow(&mut add_fx, wp, self.cam_pos, 4.8, [1.2 * flicker, 0.42 * flicker, 0.10 * flicker]);
                }
            }
        }
        // Glowing floating Exchange Contraband Pods (Dark Side plunder!)
        for pod in &self.contraband_pods {
            if pod.collected {
                continue;
            }
            let pxf = Mat4::from_translation(pod.pos)
                * Mat4::from_rotation_y(pod.rot)
                * Mat4::from_rotation_x(pod.rot * 0.6);
            mb.push_frustum_z(pxf, -2.4, 1.4, 2.4, 1.4, 8, [0.92, 0.62, 0.16, 0.0]);
            let pulse = 0.75 + 0.25 * (self.elapsed * 5.5 + pod.rot).sin();
            Self::emit_billboard_glow(&mut add_fx, pod.pos, self.cam_pos, 7.2 * pulse, [1.35 * pulse, 0.74 * pulse, 0.18 * pulse]);
        }
        // Glowing Cyan-Blue Telos TSF Arrest Corridor during EscortToTelos
        if self.ambush_phase == AmbushPhase::EscortToTelos
            && let Some((arr_pos, arr_rad)) = self.telos_arrest_zone
        {
            let dir = (arr_pos - Vec3::new(0.0, 0.0, -360.0)).normalize_or_zero();
            let r_ax = dir.cross(Vec3::Y).normalize_or_zero();
            let u_ax = r_ax.cross(dir).normalize_or_zero();
            for ring_i in 0..3 {
                let rc = arr_pos - dir * ((ring_i as f32) * 36.0);
                let rr = arr_rad * (0.48 + (ring_i as f32) * 0.14);
                let pulse = 0.60 + 0.40 * (self.elapsed * 3.8 - (ring_i as f32) * 1.1).sin();
                let col = [0.22 * pulse, 0.92 * pulse, 1.20 * pulse, 1.0];
                for k in 0..24 {
                    let a0 = TAU * k as f32 / 24.0;
                    let a1 = TAU * (k + 1) as f32 / 24.0;
                    let p0 = rc + (r_ax * a0.cos() + u_ax * a0.sin()) * rr;
                    let p1 = rc + (r_ax * a1.cos() + u_ax * a1.sin()) * rr;
                    add_fx.push_quad(p0, p1, p1 + dir * 2.6, p0 + dir * 2.6, col);
                }
            }
        }
        // Pulsing Amethyst-Cyan Cockpit Docking Cone + 3D Ribbed Flexible Boarding Umbilical Tether!
        if self.can_trigger_undivided_board()
            && let Some(lead) = self.supply_frigates.iter().find(|f| !f.destroyed && !f.escaped && f.disarmed)
        {
            let dock_pt = self.telos_cockpit_dock_pos().unwrap_or(lead.pos);
            let ffwd = (lead.orient * Vec3::NEG_Z).normalize_or_zero();
            let fright = (lead.orient * Vec3::X).normalize_or_zero();
            let fup = (lead.orient * Vec3::Y).normalize_or_zero();
            for ring_i in 0..3 {
                let rc = dock_pt + ffwd * ((ring_i as f32) * 14.0);
                let rr = 22.0 + (ring_i as f32) * 14.0;
                let pulse = 0.68 + 0.34 * (self.elapsed * 4.4 - ring_i as f32 * 0.9).sin();
                let col = [0.78 * pulse, 0.42 * pulse, 1.35 * pulse, 1.0];
                for k in 0..24 {
                    let a0 = TAU * k as f32 / 24.0;
                    let a1 = TAU * (k + 1) as f32 / 24.0;
                    let p0 = rc + (fright * a0.cos() + fup * a0.sin()) * rr;
                    let p1 = rc + (fright * a1.cos() + fup * a1.sin()) * rr;
                    add_fx.push_quad(p0, p1, p1 + ffwd * 2.2, p0 + ffwd * 2.2, col);
                }
            }
            if self.boarding_lock_progress > 0.02 {
                self.emit_flexible_umbilical_tether(&mut mb, &mut add_fx, dock_pt, self.boarding_lock_progress);
            }
        } else if self.mission_obj.umbilical_docked
            && let Some(dock_pt) = self.telos_cockpit_dock_pos().or_else(|| self.optional_board_dock_pos())
        {
            self.emit_flexible_umbilical_tether(&mut mb, &mut add_fx, dock_pt, 1.0);
        }

        // 6.75. Bespoke 3D Setpieces for Missions 2-9 (Fuel Pockets, Barges, Gravity Pylons, Torpedoes,
        // Drop Floor, Kandosii Vents, Scan Beams, Sensor Buoys, Vault Clamps, Extraction Ring,
        // EMP Cloak Relays, Stasis Mines, Resonance Obelisks, Axial Proton Beam, Repair Drones, Reactor Core!)
        self.emit_mission_setpieces(&mut instances, &mut mb, &mut add_fx);

        // 7. Real Retail KOTOR II Textured Asteroids (`fx_mrock`, GPU-Instanced!)
        for &(apos, rad, seed) in &self.asteroids {
            let axf = Mat4::from_translation(apos)
                * Mat4::from_rotation_y(self.elapsed * 0.08 + seed)
                * Mat4::from_rotation_x(seed * 0.7)
                * Mat4::from_scale(Vec3::splat(rad));
            instances.push((SpaceModelId::Asteroid, axf));
        }

        // 8. Volumetric Tactical Space Sensor Clouds (Ace Combat 8 "Cloudy" Cover!)
        for c in &self.clouds {
            for k in 0..5 {
                let fk = k as f32;
                let off = Vec3::new(
                    (c.seed + fk * 2.1).sin() * c.radius * 0.42,
                    (c.seed + fk * 1.7).cos() * c.radius * 0.28,
                    (c.seed + fk * 2.9).cos() * c.radius * 0.42,
                );
                let sz = c.radius * (0.72 + (k % 2) as f32 * 0.22);
                Self::emit_billboard_glow(
                    &mut add_fx,
                    c.pos + off,
                    self.cam_pos,
                    sz,
                    [c.color[0] * 0.08, c.color[1] * 0.08, c.color[2] * 0.08],
                );
            }
        }

        // 8.5. Dxun Orbital Escape Corridor Beacon Rings (Onderon escape route flying toward Dxun moon!)
        if let Some((esc_pos, esc_rad)) = self.dxun_escape_zone {
            let esc_dir = (esc_pos - Vec3::new(0.0, 0.0, -320.0)).normalize_or_zero();
            let esc_r = esc_dir.cross(Vec3::Y).normalize_or_zero();
            let esc_u = esc_r.cross(esc_dir).normalize_or_zero();
            for ring_i in 0..3 {
                let r_center = esc_pos - esc_dir * ((ring_i as f32) * 34.0);
                let ring_rad = esc_rad * (0.48 + (ring_i as f32) * 0.14);
                let pulse = 0.55 + 0.45 * (self.elapsed * 3.8 - (ring_i as f32) * 1.1).sin();
                let col = [0.22 * pulse, 0.96 * pulse, 1.15 * pulse, 1.0];
                for k in 0..24 {
                    let a0 = TAU * k as f32 / 24.0;
                    let a1 = TAU * (k + 1) as f32 / 24.0;
                    let p0 = r_center + (esc_r * a0.cos() + esc_u * a0.sin()) * ring_rad;
                    let p1 = r_center + (esc_r * a1.cos() + esc_u * a1.sin()) * ring_rad;
                    let p2 = p1 + esc_dir * 2.4;
                    let p3 = p0 + esc_dir * 2.4;
                    add_fx.push_quad(p0, p1, p2, p3, col);
                }
            }
        }

        // 9. Sleek Cylindrical Laser Bolts, Aerodynamic Ogive Missiles, Flares, Retail `plc_spchunk` Debris & Explosions!
        for b in &self.bolts {
            if self.camera_mode != SpaceCameraMode::Chase && b.pos.distance(self.cam_pos) < 18.0 {
                continue;
            }
            let bdir = b.vel.normalize_or_zero();
            if bdir.length_squared() < 1e-6 {
                continue;
            }
            let ref_up = if bdir.y.abs() > 0.96 { Vec3::X } else { Vec3::Y };
            let rot = Mat4::look_to_rh(Vec3::ZERO, bdir, ref_up).inverse();
            let bxf = Mat4::from_translation(b.pos) * rot;
            // Smooth cylindrical HDR plasma bolt (white-hot core + glowing colored sheath!)
            add_fx.push_frustum_z(bxf, -b.length, 0.11, b.length, 0.11, 6, [1.2, 1.2, 1.2, 1.0]);
            add_fx.push_frustum_z(bxf, -b.length * 1.12, 0.26, b.length * 1.12, 0.22, 6, [b.color[0], b.color[1], b.color[2], 1.0]);
        }

        for m in &self.missiles {
            let mdir = m.vel.normalize_or_zero();
            if mdir.length_squared() < 1e-6 {
                continue;
            }
            let ref_up = if mdir.y.abs() > 0.96 { Vec3::X } else { Vec3::Y };
            let base_rot = Mat4::look_to_rh(Vec3::ZERO, mdir, ref_up).inverse();
            // Aerodynamic fin-stabilized spin around missile nose axis (-Z) + physical Cycles 2K PBR `.glb`!
            let (model_id, scale, spin_rate, nozzle_back, core_col, trail_col, plume_r, plume_l, glow_sz) = if !m.from_player {
                (SpaceModelId::MissileConcussion, 0.95, 7.5, 2.15, [1.0, 0.24, 0.16], [1.0, 0.34, 0.14], 0.42, 4.6, 2.5)
            } else {
                match m.kind {
                    OrdnanceKind::ProtonTorpedo => (
                        SpaceModelId::MissileProton, 1.15, 4.2, 2.95,
                        [0.48, 0.94, 1.0], [0.22, 0.78, 1.0], 0.66, 7.6, 4.4,
                    ),
                    OrdnanceKind::IonPulse => (
                        SpaceModelId::MissileIon, 1.18, 3.0, 2.65,
                        [0.32, 0.96, 1.0], [0.16, 0.70, 1.0], 0.70, 6.8, 4.8,
                    ),
                    OrdnanceKind::ClusterConcussion => (
                        SpaceModelId::MissileCluster, 0.96, 11.5, 1.72,
                        [1.0, 0.84, 0.30], [1.0, 0.62, 0.22], 0.38, 4.4, 2.4,
                    ),
                    OrdnanceKind::Qaam => (
                        SpaceModelId::MissileCluster, 1.05, 13.0, 1.88,
                        [1.0, 0.42, 0.88], [0.95, 0.28, 0.82], 0.44, 5.4, 3.0,
                    ),
                    OrdnanceKind::Concussion => (
                        SpaceModelId::MissileConcussion, 1.05, 8.5, 2.32,
                        [1.0, 0.82, 0.34], [1.0, 0.60, 0.24], 0.46, 5.4, 2.9,
                    ),
                }
            };
            let mxf = Mat4::from_translation(m.pos)
                * base_rot
                * Mat4::from_rotation_z(m.age * spin_rate)
                * Mat4::from_scale(Vec3::splat(scale));
            instances.push((model_id, mxf));

            // Mach Shock-Diamond Rocket Exhaust Plume + HDR Ignition Bloom right out the stern nozzle!
            let mright = (base_rot.transform_vector3(Vec3::X)).normalize_or_zero();
            let mup = (base_rot.transform_vector3(Vec3::Y)).normalize_or_zero();
            let nozzle_pos = m.pos - mdir * nozzle_back;
            let ign_boost = if m.age < 0.14 { 1.65 } else { 1.0 };
            Self::emit_afterburner_plume(
                &mut add_fx,
                nozzle_pos,
                -mdir,
                mright,
                mup,
                plume_r * ign_boost,
                plume_l * ign_boost,
                core_col,
            );
            Self::emit_billboard_glow(&mut add_fx, nozzle_pos, self.cam_pos, glow_sz * ign_boost, core_col);
            // Iconic BF2 / Empire at War Proton Torpedo aura halo wrapping the midbody coils!
            if matches!(m.kind, OrdnanceKind::ProtonTorpedo | OrdnanceKind::IonPulse) && m.from_player {
                Self::emit_billboard_glow(&mut add_fx, m.pos, self.cam_pos, 3.1, [0.34, 0.86, 1.0]);
            }

            // Dual-layer Ace Combat 8 x Empire at War contrail ribbon (white-hot core + wide colored wake!)
            let pts: Vec<(Vec3, f32)> = m
                .trail
                .iter()
                .enumerate()
                .filter(|(_, p)| p.distance(self.cam_pos) > 12.0)
                .map(|(i, &p)| (p, (i as f32 + 1.0) / (m.trail.len().max(1) as f32)))
                .collect();
            let outer_w = if matches!(m.kind, OrdnanceKind::ProtonTorpedo | OrdnanceKind::IonPulse) { 0.68 } else { 0.44 };
            Self::emit_ribbon(&mut add_fx, &pts, self.cam_pos, outer_w, trail_col);
            Self::emit_ribbon(&mut add_fx, &pts, self.cam_pos, outer_w * 0.36, [1.25, 1.25, 1.25]);
        }

        for f in &self.flares {
            let life = (f.ttl / f.max_ttl).clamp(0.0, 1.0);
            Self::emit_billboard_glow(&mut add_fx, f.pos, self.cam_pos, 3.6 * life + 0.8, [1.2 * life, 0.95 * life, 0.45 * life]);
        }

        for (di, d) in self.debris.iter().enumerate() {
            let dxf = Mat4::from_translation(d.pos)
                * Mat4::from_euler(glam::EulerRot::YXZ, d.rot.y, d.rot.x, d.rot.z)
                * Mat4::from_scale(Vec3::splat(d.size.x.max(0.8)));
            instances.push((SpaceModelId::wreckage(di), dxf));
            if d.hot > 0.2 {
                Self::emit_billboard_glow(&mut add_fx, d.pos, self.cam_pos, d.size.x * 1.45 * d.hot, [1.35 * d.hot, 0.52 * d.hot, 0.14 * d.hot]);
            }
        }

        // Volumetric Fireballs, Billowing Charcoal Soot Smoke & Hot Embers from Burning Ships!
        for fp in &self.fire_puffs {
            let t = (fp.age / fp.max_age).clamp(0.0, 1.0);
            let r = fp.radius * (0.45 + 1.15 * t.powf(0.6));
            if fp.dark_smoke {
                // Smoldering ember-lit soot plumes (pure soft radial glow + hot sparks — ZERO rigid smoke cylinders!)
                let fade = (1.0 - t).powf(1.35);
                Self::emit_billboard_glow(&mut add_fx, fp.pos, self.cam_pos, r * 0.78, [0.58 * fade, 0.22 * fade, 0.06 * fade]);
                Self::emit_billboard_glow(&mut add_fx, fp.pos, self.cam_pos, r * 0.34, [1.25 * fade, 0.56 * fade, 0.14 * fade]);
            } else {
                let fade = (1.0 - t).powf(1.55);
                Self::emit_billboard_glow(
                    &mut add_fx,
                    fp.pos,
                    self.cam_pos,
                    r,
                    [fp.color[0] * fade, fp.color[1] * fade, fp.color[2] * fade],
                );
            }
        }

        // Expanding Razor-Thin Tilted 3D Star Wars Praxis-Style Detonation Blast Waves!
        for sr in &self.shock_rings {
            let t = (sr.age / sr.max_age).clamp(0.0, 1.0);
            let fade = (1.0 - t).powf(1.85);
            let r_out = sr.max_radius * (0.14 + 0.86 * t.powf(0.42));
            let r_in = r_out * (0.91 + 0.06 * t);
            let ref_u = if sr.axis.y.abs() > 0.90 { Vec3::X } else { Vec3::Y };
            let b1 = ref_u.cross(sr.axis).normalize_or_zero();
            let b2 = sr.axis.cross(b1).normalize_or_zero();
            let col_outer = [sr.color[0] * fade * 0.52, sr.color[1] * fade * 0.44, sr.color[2] * fade * 0.34, 1.0];
            let col_core = [0.95 * fade, 0.72 * fade, 0.44 * fade, 1.0];
            let segs = 36;
            for k in 0..segs {
                let a0 = TAU * k as f32 / segs as f32;
                let a1 = TAU * (k + 1) as f32 / segs as f32;
                let d0 = b1 * a0.cos() + b2 * a0.sin();
                let d1 = b1 * a1.cos() + b2 * a1.sin();
                add_fx.push_quad(
                    sr.pos + d0 * r_in,
                    sr.pos + d1 * r_in,
                    sr.pos + d1 * r_out,
                    sr.pos + d0 * r_out,
                    col_outer,
                );
                let r_mid0 = r_in + (r_out - r_in) * 0.42;
                let r_mid1 = r_in + (r_out - r_in) * 0.62;
                add_fx.push_quad(
                    sr.pos + d0 * r_mid0,
                    sr.pos + d1 * r_mid0,
                    sr.pos + d1 * r_mid1,
                    sr.pos + d0 * r_mid1,
                    col_core,
                );
            }
        }

        for ex in &self.explosions {
            let t = (ex.age / ex.max_age).clamp(0.0, 1.0);
            let fade = (1.0 - t).powf(1.65);
            let r = ex.max_radius * (0.16 + 0.84 * t.powf(0.45));
            Self::emit_billboard_glow(&mut add_fx, ex.pos, self.cam_pos, r * 1.15, [ex.color[0] * fade * 0.85, ex.color[1] * fade * 0.68, ex.color[2] * fade * 0.48]);
            Self::emit_billboard_glow(&mut add_fx, ex.pos, self.cam_pos, r * 0.42, [1.45 * fade, 1.10 * fade, 0.72 * fade]);
        }

        // 10. 3D Space Dust Speed-Streaks around the Ebon Hawk (vivid high-speed spatial sensation!)
        self.emit_space_dust_streaks(&mut add_fx);

        let shadow_vp = Self::compute_shadow_vp(
            self.player_pos + self.forward() * 14.0,
            sun_dir,
            48.0,
            180.0,
        );
        let mut sky_top = sky_top;
        let mut sky_hor = sky_hor;
        let mut sky_acc = sky_acc;
        let (bike_light_pos, bike_light_col) = if show_cockpit_interior {
            // Photoreal Multi-Source Corellian Cockpit Lighting:
            //  1) Primary warm Corellian cabin overhead/dash bounce (`bike_light_pos`, `bike_light_col.w = 2.0` signals closeup PBR!)
            //  2) Secondary cool cyan right co-pilot navicomputer & 3D holo console bounce packed into `(sky_top.w, sky_hor.w, sky_acc.w)`
            let cxf = self.cockpit_world_xf();
            let lamp_world = cxf.transform_point3(Vec3::new(-0.18, 0.34, -0.52));
            let holo_lamp_world = cxf.transform_point3(Vec3::new(0.32, -0.14, -0.78));
            sky_top[3] = holo_lamp_world.x;
            sky_hor[3] = holo_lamp_world.y;
            sky_acc[3] = holo_lamp_world.z;
            let red_alert = self.incoming_missile_alert || (self.hull / self.max_hull.max(1.0) < 0.28);
            let alert_pulse = 0.5 + 0.5 * (self.elapsed * 12.0).sin();
            if self.shield_hit_flash > 0.08 {
                let f = self.shield_hit_flash;
                (lamp_world.extend(1.50 + f * 1.4), [0.42 + f * 0.58, 0.78 - f * 0.28, 1.0 - f * 0.56, 2.0])
            } else if red_alert && alert_pulse > 0.45 {
                (lamp_world.extend(1.30 + alert_pulse * 0.95), [1.0, 0.18, 0.12, 2.0])
            } else if self.cockpit_cannon_flash > 0.08 {
                let f = self.cockpit_cannon_flash;
                (lamp_world.extend(1.38 + f * 1.25), [1.0, 0.78, 0.34, 2.0])
            } else if self.afterburner_active {
                (lamp_world.extend(1.48), [0.58, 0.88, 1.0, 2.0])
            } else {
                (lamp_world.extend(1.32), [1.0, 0.84, 0.64, 2.0])
            }
        } else {
            (
                (self.player_pos - self.forward() * 7.0)
                    .extend((0.45 + self.engine_burn * 1.45).clamp(0.35, 2.35)),
                [1.0, 0.58, 0.22, 1.0],
            )
        };
        let uniforms = Uniforms3D {
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            light_view_proj: shadow_vp.to_cols_array_2d(),
            cam_pos: self.cam_pos.extend(1.0).to_array(),
            light_dir: sun_dir.extend(0.0).to_array(),
            sky_top,
            sky_horizon: sky_hor,
            sky_accent: sky_acc,
            params: [self.elapsed, 1.0, if self.reflex_timer > 0.0 { 0.85 } else { 0.0 }, theme_id],
            bike_light_pos: bike_light_pos.to_array(),
            bike_light_col,
            planet_light: planet_fill,
            sun_color: [sun_rgb[0], sun_rgb[1], sun_rgb[2], 0.055],
        };

        // 11. Build Ace Combat 8 Ã— KOTOR II Vector HUD (skipped cleanly during HUD-free studio turntable QA!)
        let hud = if self.studio_showcase.is_some() {
            Hud2D::new(1280, 720)
        } else {
            self.build_hud(vp)
        };

        (
            uniforms,
            instances,
            mb.verts,
            add_fx.verts,
            hud.verts,
            (1280, 720),
        )
    }

    /// Canonical left-seat (`x = -0.55 < 0`) pilot eye anchor inside `ebon_hawk_cockpit.glb`
    /// (flight deck centerline `CX = 0.00`; right co-pilot seat & cyan navicomputer at `x = +0.55`).
    pub const COCKPIT_EYE_LOCAL: Vec3 = Vec3::new(-0.55, 0.00, 0.00);

    /// World-space transform of the *Ebon Hawk* forward cockpit dome centerline (`CX = 0.00`).
    #[inline]
    fn cockpit_world_xf(&self) -> Mat4 {
        let player_xf = Mat4::from_translation(self.player_pos) * Mat4::from_quat(self.player_orient);
        player_xf * Mat4::from_translation(Vec3::new(0.0, 0.55, -5.8))
    }

    /// Emits all live-animated 3D cockpit controls (Cycles-baked PBR yoke + articulated gloved Atton hands
    /// seated in the canonical LEFT pilot seat `x = -0.55`), Star Wars x Elite: Dangerous 3D X-Y-Z holographic
    /// radar, OT targeting computer CRT, and inboard 3D Planet & Moon(s) System Map!
    fn emit_cockpit_interior(
        &self,
        cockpit_xf: Mat4,
        instances: &mut Vec<(SpaceModelId, Mat4)>,
        mb: &mut MeshBuilder,
        add_fx: &mut MeshBuilder,
    ) {
        let p_w = |v: Vec3| cockpit_xf.transform_point3(v);

        // Helper: emits a crisp 3D luminous ribbon segment in additive HDR space facing the camera.
        let emit_holo_seg = |fx: &mut MeshBuilder, a_loc: Vec3, b_loc: Vec3, half_w: f32, col: [f32; 3]| {
            let a = p_w(a_loc);
            let b = p_w(b_loc);
            let dir = b - a;
            if dir.length_squared() < 1e-8 {
                return;
            }
            let view = (self.cam_pos - (a + b) * 0.5).normalize_or_zero();
            let side = dir.normalize().cross(view).normalize_or_zero() * half_w;
            let c4 = [col[0], col[1], col[2], 1.0];
            fx.push_quad(a - side, a + side, b + side, b - side, c4);
        };

        // Helper: emits a crisp glowing 3D quad panel on an instrument bezel in cockpit local space.
        let emit_dash_quad = |fx: &mut MeshBuilder, center: Vec3, rot: glam::Mat3, hw: f32, hh: f32, col: [f32; 3]| {
            let c4 = [col[0], col[1], col[2], 1.0];
            let p0 = p_w(center + rot * Vec3::new(-hw, -hh, 0.0));
            let p1 = p_w(center + rot * Vec3::new( hw, -hh, 0.0));
            let p2 = p_w(center + rot * Vec3::new( hw,  hh, 0.0));
            let p3 = p_w(center + rot * Vec3::new(-hw,  hh, 0.0));
            fx.push_quad(p0, p1, p2, p3, c4);
        };

        // --- A. CYCLES-BAKED PBR CORELLIAN FLIGHT YOKE + ATTON'S ARTICULATED HANDS (LEFT SEAT `x = -0.55`)! ---
        let vib = if self.afterburner_active || self.high_g_active {
            (self.elapsed * 68.0).sin() * 0.0024
        } else {
            0.0
        };
        let yoke_local_xf = Mat4::from_translation(Vec3::new(-0.55 + vib, -0.535 + vib * 0.5, -0.70))
            * Mat4::from_rotation_x(self.cockpit_yoke_pitch)
            * Mat4::from_rotation_z(self.cockpit_yoke_roll);
        instances.push((SpaceModelId::EbonHawkYoke, cockpit_xf * yoke_local_xf));

        // Port Side Sliding Throttle Quadrant (`x = -0.98`, right under Atton's left hand!)
        let ped_rot = glam::Mat3::from_rotation_x(-0.14);
        let thr_base = Vec3::new(-0.98, -0.445, -0.66);
        let thr_z_off = 0.082 - self.throttle.clamp(0.0, 1.0) * 0.168;
        let thr_pivot = thr_base + ped_rot * Vec3::new(0.0, 0.015, thr_z_off);
        let thr_xf = cockpit_xf * Mat4::from_translation(thr_pivot) * Mat4::from_rotation_x(-0.14);
        mb.push_box(
            thr_xf * Mat4::from_translation(Vec3::new(0.0, 0.042, 0.0)) * Mat4::from_rotation_x(-0.18),
            Vec3::new(0.010, 0.044, 0.012),
            [0.62, 0.66, 0.72, 0.0],
        );
        mb.push_frustum_z(
            thr_xf * Mat4::from_translation(Vec3::new(0.0, 0.084, -0.006)) * Mat4::from_rotation_y(PI * 0.5),
            -0.056,
            0.016,
            0.056,
            0.016,
            12,
            [0.18, 0.20, 0.23, 0.0],
        );
        // Backlit port throttle quadrant track + amber afterburner detent glow
        let ab_glow = if self.afterburner_active { [1.35, 0.84, 0.22] } else { [0.16, 0.78, 0.92] };
        emit_dash_quad(
            add_fx,
            thr_base + Vec3::new(0.0, 0.004, 0.0) + ped_rot * Vec3::new(0.042, 0.010, 0.0),
            ped_rot * glam::Mat3::from_rotation_x(-PI * 0.5),
            0.007,
            0.105,
            [ab_glow[0] * 0.52, ab_glow[1] * 0.52, ab_glow[2] * 0.52],
        );
        if self.afterburner_active {
            emit_dash_quad(
                add_fx,
                thr_base + Vec3::new(0.0, 0.006, 0.0) + ped_rot * Vec3::new(0.0, 0.012, -0.095),
                ped_rot * glam::Mat3::from_rotation_x(-PI * 0.5),
                0.036,
                0.018,
                [1.35, 0.76, 0.18],
            );
        }

        // Helper: computes natural shoulder-anchored forearm matrix placing grip center `(0,0,0)` on `hand_pos`!
        // Atton's sculpted arm (`pilot_arm_r/l.glb`) runs straight along local `+Z`, so aligning `z_ax`
        // toward the shoulder keeps his forearm anatomically straight on BOTH vertical yoke & pronated throttle!
        let build_arm_local = |hand_pos: Vec3, shoulder_pos: Vec3, up_hint: Vec3, wrist_roll: f32| -> Mat4 {
            let z_ax = (shoulder_pos - hand_pos).normalize_or_zero();
            let mut x_ax = up_hint.cross(z_ax).normalize_or_zero();
            if x_ax.length_squared() < 1e-5 {
                x_ax = Vec3::X;
            }
            let y_ax = z_ax.cross(x_ax).normalize_or_zero();
            let rot = glam::Mat3::from_cols(x_ax, y_ax, z_ax) * glam::Mat3::from_rotation_z(wrist_roll);
            Mat4::from_translation(hand_pos) * Mat4::from_mat3(rot)
        };

        // Atton's Right Hand & Forearm — firmly grips starboard yoke handle (pitches, rolls & kicks slightly on fire!)
        let trig_kick = self.cockpit_cannon_flash * 0.005;
        let r_grip = yoke_local_xf.transform_point3(Vec3::new(0.145, 0.115, 0.055 + trig_kick));
        let r_up = (yoke_local_xf.transform_vector3(Vec3::new(0.10, 0.99, 0.0))).normalize_or_zero();
        let r_arm = build_arm_local(r_grip, Vec3::new(-0.27, -0.52, -0.08), r_up, -0.08);
        instances.push((SpaceModelId::PilotArmRight, cockpit_xf * r_arm));

        // Atton's Left Hand & Forearm — smoothly pronates between Port Yoke Grip (thumb up) & Port Side Throttle T-Bar (palm down)!
        let reach_t = self.cockpit_throttle_reach.clamp(0.0, 1.0);
        let reach_s = reach_t * reach_t * (3.0 - 2.0 * reach_t);
        let l_yoke_grip = yoke_local_xf.transform_point3(Vec3::new(-0.145, 0.115, 0.055));
        let l_yoke_up = (yoke_local_xf.transform_vector3(Vec3::new(-0.10, 0.99, 0.0))).normalize_or_zero();
        let l_thr_grip = thr_pivot + ped_rot * Vec3::new(0.0, 0.084, -0.006);
        // For left hand (`side = -1`), back-of-hand is `-x_ax` and thumb is `+y_ax`.
        // Setting `up_hint` inward (`+X`) yields `x_ax = (+X) x (+Z) = -Y` (so back-of-hand `-x_ax = +Y` UP!)
        // and `y_ax = (+Z) x (-Y) = +X` (thumb pointing INWARD toward Atton's torso, bare fingers curling DOWN over T-bar!).
        let l_thr_up = Vec3::new(0.98, 0.18, 0.0).normalize();
        // Slight graceful arc upward as the hand glides between port yoke handle and port throttle T-bar!
        let arc_y = (reach_s * PI).sin() * 0.036;
        let l_hand_pos = l_yoke_grip.lerp(l_thr_grip, reach_s) + Vec3::Y * arc_y;
        let l_up = l_yoke_up.lerp(l_thr_up, reach_s).normalize_or_zero();
        let l_roll = 0.08 * (1.0 - reach_s) - 0.06 * reach_s;
        let l_shoulder = Vec3::new(-0.83, -0.52, -0.08).lerp(Vec3::new(-0.85, -0.43, -0.02), reach_s);
        let l_arm = build_arm_local(l_hand_pos, l_shoulder, l_up, l_roll);
        instances.push((SpaceModelId::PilotArmLeft, cockpit_xf * l_arm));

        // --- B. CENTER PEDESTAL TWIN *EBON HAWK* CHROME HYPERDRIVE LEVERS (`x = -0.032` & `+0.032`) ---
        let hyp_z = if self.afterburner_active || self.landing_approach { -0.068 } else { 0.052 };
        for sx in [-0.032f32, 0.032] {
            let hb = Vec3::new(sx, -0.440, -0.68) + ped_rot * Vec3::new(0.0, 0.015, hyp_z);
            let hxf = cockpit_xf * Mat4::from_translation(hb) * Mat4::from_rotation_x(-0.14);
            mb.push_box(
                hxf * Mat4::from_translation(Vec3::new(0.0, 0.038, 0.0)) * Mat4::from_rotation_x(-0.16),
                Vec3::new(0.007, 0.040, 0.009),
                [0.74, 0.78, 0.84, 0.0],
            );
            mb.push_box(
                hxf * Mat4::from_translation(Vec3::new(0.0, 0.076, -0.006)),
                Vec3::new(0.020, 0.009, 0.015),
                [0.90, 0.92, 0.96, 0.0],
            );
        }

        // --- C. OVERHEAD LIVE MASTER ALERT / RED ALERT KLAXON STRIP (`x = -0.55`) ---
        let oh_rot = glam::Mat3::from_rotation_x(0.24);
        let red_alert = self.incoming_missile_alert || (self.hull / self.max_hull.max(1.0) < 0.28);
        let blink = ((self.elapsed * 9.0) as u32).is_multiple_of(2);
        let klaxon_col = if red_alert {
            if blink { [1.85, 0.18, 0.12] } else { [0.45, 0.05, 0.04] }
        } else if self.turret_overheated || (self.shield / self.max_shield.max(1.0) < 0.25) {
            [1.45, 0.82, 0.14]
        } else if self.lock_progress >= 0.99 {
            [1.35, 0.34, 0.16]
        } else {
            [0.16, 0.76, 0.78]
        };
        emit_dash_quad(
            add_fx,
            Vec3::new(-0.55, 0.630, -1.04),
            oh_rot * glam::Mat3::from_rotation_x(PI * 0.5),
            0.095,
            0.010,
            klaxon_col,
        );

        // --- D. RECESSED OT *X-WING / FALCON* AMBER-GOLD TARGETING COMPUTER CRT (`x = -0.92, y = -0.366, z = -0.960`) ---
        let tc_center = Vec3::new(-0.92, -0.366, -0.960);
        let tc_rot = glam::Mat3::from_rotation_y(0.24) * glam::Mat3::from_rotation_x(-0.32);
        let tc_face = |lx: f32, ly: f32| tc_center + tc_rot * Vec3::new(lx, ly, 0.014);
        let amber_dim = [0.68, 0.38, 0.06];
        let amber_hi = [1.42, 0.86, 0.18];
        let lock_red = [1.65, 0.24, 0.16];
        let sw = 0.114f32;
        let sh = 0.076f32;
        emit_holo_seg(add_fx, tc_face(-sw, -sh), tc_face( sw, -sh), 0.0015, amber_hi);
        emit_holo_seg(add_fx, tc_face( sw, -sh), tc_face( sw,  sh), 0.0015, amber_hi);
        emit_holo_seg(add_fx, tc_face( sw,  sh), tc_face(-sw,  sh), 0.0015, amber_hi);
        emit_holo_seg(add_fx, tc_face(-sw,  sh), tc_face(-sw, -sh), 0.0015, amber_hi);
        for &rx in &[-0.098f32, -0.049, 0.0, 0.049, 0.098] {
            emit_holo_seg(add_fx, tc_face(rx * 0.42, sh * 0.85), tc_face(rx, -sh * 0.88), 0.0010, amber_dim);
        }
        let scroll = (self.elapsed * 0.85).fract();
        for k in 0..4 {
            let f = ((k as f32 + scroll) / 4.0).powf(1.45);
            let gy = sh * 0.78 - f * (sh * 1.62);
            let gx = sw * (0.42 + 0.52 * f);
            emit_holo_seg(add_fx, tc_face(-gx, gy), tc_face(gx, gy), 0.0010, amber_dim);
        }
        if let Some(tid) = self.locked_target {
            let spin = self.elapsed * 1.45;
            let cs = spin.cos();
            let sn = spin.sin();
            let sil_col = if self.lock_progress >= 0.99 { lock_red } else { [1.55, 1.02, 0.26] };
            let is_big = matches!(tid, TargetId::Subsystem(_) | TargetId::FrigateHull(_) | TargetId::FrigateHardpoint(_, _));
            let s = if is_big { 0.042 } else { 0.032 };
            let pts_3d: &[(f32, f32, f32)] = if is_big {
                &[
                    (0.0, 0.0, -1.2), (-0.7, 0.25, -0.3), (0.7, 0.25, -0.3),
                    (-0.85, 0.0, 0.9), (0.85, 0.0, 0.9), (0.0, 0.55, 0.1),
                ]
            } else {
                &[
                    (0.0, 0.0, -1.1), (-1.0, -0.15, 0.65), (1.0, -0.15, 0.65),
                    (0.0, 0.35, 0.25), (0.0, -0.20, 0.65),
                ]
            };
            let proj_sil = |p: (f32, f32, f32)| -> Vec3 {
                let rx = p.0 * cs - p.2 * sn;
                let rz = p.0 * sn + p.2 * cs;
                tc_face(rx * s, (p.1 * 0.85 - rz * 0.28) * s)
            };
            let edges: &[(usize, usize)] = if is_big {
                &[(0, 1), (0, 2), (1, 2), (1, 3), (2, 4), (3, 4), (0, 5), (1, 5), (2, 5), (3, 5), (4, 5)]
            } else {
                &[(0, 1), (0, 2), (1, 2), (0, 3), (1, 3), (2, 3), (3, 4), (1, 4), (2, 4)]
            };
            for &(i0, i1) in edges {
                emit_holo_seg(add_fx, proj_sil(pts_3d[i0]), proj_sil(pts_3d[i1]), 0.0014, sil_col);
            }
            let br = (0.064 - self.lock_progress.clamp(0.0, 1.0) * 0.022).max(0.036);
            let arm = 0.017;
            let bc = if self.lock_progress >= 0.99 { lock_red } else { amber_hi };
            for &(sx, sy) in &[(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                emit_holo_seg(add_fx, tc_face(sx * br, sy * br), tc_face(sx * (br - arm), sy * br), 0.0018, bc);
                emit_holo_seg(add_fx, tc_face(sx * br, sy * br), tc_face(sx * br, sy * (br - arm)), 0.0018, bc);
            }
        }

        // --- E. STAR WARS MOVIE-STYLE x *ELITE: DANGEROUS* 3D X-Y-Z HOLOGRAPHIC SENSOR DISC (`x = -0.55`) ---
        // Tilted UPWARD (+0.38 rad around +X -> front `-Z` rises up!) toward Atton's left seat for a crisp ~40°
        // Elite: Dangerous viewing perspective above the brass emitter dish; every target draws a vertical
        // elevation drop-stem straight from the horizontal X-Z disc UP or DOWN to its 3D altitude!
        let rad_emitter = Vec3::new(-0.55, -0.372, -0.904);
        let rad_center = Vec3::new(-0.55, -0.296, -0.892);
        let rad_rot = glam::Mat3::from_rotation_x(0.38);
        let rad_r = 0.144f32;
        let rad_h = 0.092f32;
        let to_disc = |lx: f32, ly: f32, lz: f32| rad_center + rad_rot * Vec3::new(lx, ly, lz);

        let sw_amber = [1.28, 0.72, 0.16];
        let sw_amber_dim = [0.52, 0.28, 0.06];
        let sw_cyan = [0.18, 0.92, 1.12];
        let sw_cyan_dim = [0.08, 0.42, 0.56];

        // Subtle holographic projector cone rays rising from circular brass dish into the X-Z sensor plane
        for k in 0..8 {
            let a = (k as f32 / 8.0) * TAU + self.elapsed * 0.24;
            let b0 = rad_emitter + Vec3::new(a.cos() * 0.085, 0.0, a.sin() * 0.085);
            let b1 = to_disc(a.cos() * rad_r * 0.94, -0.004, a.sin() * rad_r * 0.94);
            emit_holo_seg(add_fx, b0, b1, 0.0016, [0.06, 0.22, 0.28]);
        }
        // Concentric Star Wars tactical range rings (outer amber-gold rim + inner cyan range rings)
        let r_segs = 36;
        for i in 0..r_segs {
            let a0 = (i as f32 / r_segs as f32) * TAU;
            let a1 = ((i + 1) as f32 / r_segs as f32) * TAU;
            // Outer rim (classic Star Wars segmented amber/cyan compass band!)
            let rim_col = if i % 3 == 0 { sw_amber } else { sw_cyan };
            emit_holo_seg(add_fx, to_disc(a0.cos() * rad_r, 0.0, a0.sin() * rad_r), to_disc(a1.cos() * rad_r, 0.0, a1.sin() * rad_r), 0.0018, rim_col);
            // Mid ring (66%)
            emit_holo_seg(add_fx, to_disc(a0.cos() * rad_r * 0.66, 0.0, a0.sin() * rad_r * 0.66), to_disc(a1.cos() * rad_r * 0.66, 0.0, a1.sin() * rad_r * 0.66), 0.0011, sw_cyan_dim);
            // Inner ring (33%)
            emit_holo_seg(add_fx, to_disc(a0.cos() * rad_r * 0.33, 0.0, a0.sin() * rad_r * 0.33), to_disc(a1.cos() * rad_r * 0.33, 0.0, a1.sin() * rad_r * 0.33), 0.0010, sw_amber_dim);
        }
        // 8 radial X/Z reference plane sector spokes + Star Wars outer degree tick marks
        for k in 0..8 {
            let a = (k as f32 / 8.0) * TAU;
            let inner = if k % 2 == 0 { 0.14 } else { 0.66 };
            emit_holo_seg(
                add_fx,
                to_disc(a.cos() * rad_r * inner, 0.0, a.sin() * rad_r * inner),
                to_disc(a.cos() * rad_r, 0.0, a.sin() * rad_r),
                0.0009,
                sw_cyan_dim,
            );
            emit_holo_seg(
                add_fx,
                to_disc(a.cos() * rad_r, 0.0, a.sin() * rad_r),
                to_disc(a.cos() * (rad_r + 0.010), 0.0, a.sin() * (rad_r + 0.010)),
                0.0014,
                sw_amber,
            );
        }
        // Forward Sensor FOV Wedge (`-Z` forward arc, classic Elite: Dangerous + Star Wars clarity!)
        for sx in [-1.0f32, 1.0] {
            let fa = sx * 0.54;
            emit_holo_seg(
                add_fx,
                to_disc(0.0, 0.0, 0.0),
                to_disc(fa.sin() * rad_r, 0.0, -fa.cos() * rad_r),
                0.0015,
                [0.24, 1.05, 0.88],
            );
        }
        // Center Miniature *Ebon Hawk* Saucer Chevron at `(0, 0, 0)` on the reference plane
        emit_holo_seg(add_fx, to_disc(0.0, 0.0, -0.020), to_disc(-0.012, 0.0, 0.012), 0.0019, [0.40, 1.30, 0.72]);
        emit_holo_seg(add_fx, to_disc(0.0, 0.0, -0.020), to_disc( 0.012, 0.0, 0.012), 0.0019, [0.40, 1.30, 0.72]);
        emit_holo_seg(add_fx, to_disc(-0.010, 0.0, 0.008), to_disc(0.010, 0.0, 0.008), 0.0014, [0.40, 1.30, 0.72]);

        // REAL 3D X-Y-Z CONTACTS WITH VERTICAL ELEVATION DROP-STEMS TO THE HORIZONTAL PLANE!
        let inv_o = self.player_orient.inverse();
        let max_range = self.radar_zoom.range_m().max(260.0);
        let emit_radar_3d = |fx: &mut MeshBuilder, world_pos: Vec3, col: [f32; 3], sz: f32, is_locked: bool, is_large: bool| {
            let loc = inv_o * (world_pos - self.player_pos);
            let mut h_v = glam::Vec2::new(loc.x / max_range, loc.z / max_range);
            let h_len = h_v.length();
            if h_len > 0.94 {
                h_v = h_v * (0.94 / h_len);
            }
            // Perceptual nonlinear altitude boost so close-to-mid off-plane dogfighters show crisp drop-stems!
            let ny_raw = (loc.y.abs() / (max_range * 0.42)).clamp(0.0, 1.0);
            let elev = loc.y.signum() * ny_raw.powf(0.72) * rad_h;
            let p_plane = to_disc(h_v.x * rad_r, 0.0, h_v.y * rad_r);
            let p_tip = to_disc(h_v.x * rad_r, elev, h_v.y * rad_r);

            // 1. Base anchor foot on the horizontal reference plane (X-Z disc)
            let b_col = if elev >= 0.0 {
                [col[0] * 0.72, col[1] * 0.72, col[2] * 0.72]
            } else {
                [col[0] * 0.50, col[1] * 0.62, col[2] * 0.92]
            };
            Self::emit_billboard_glow(fx, p_w(p_plane), self.cam_pos, sz * 0.50, b_col);
            // 2. Vertical elevation stalk connecting plane `(x, 0, z)` straight to target `(x, y, z)`!
            if elev.abs() > 0.0025 {
                let stem_col = if elev > 0.0 {
                    [col[0] * 0.92, col[1] * 0.92, col[2] * 0.92]
                } else {
                    [col[0] * 0.62, col[1] * 0.76, (col[2] + 0.42).min(1.5)]
                };
                emit_holo_seg(fx, p_plane, p_tip, if is_locked { 0.0020 } else { 0.0015 }, stem_col);
            }
            // 3. Target IFF contact icon at 3D relative position `(x, y, z)`!
            if is_large {
                let w = sz * 1.45;
                emit_holo_seg(fx, p_tip + rad_rot * Vec3::new(-w, 0.0, 0.0), p_tip + rad_rot * Vec3::new(w, 0.0, 0.0), 0.0028, col);
                Self::emit_billboard_glow(fx, p_w(p_tip), self.cam_pos, sz * 0.95, col);
            } else {
                Self::emit_billboard_glow(fx, p_w(p_tip), self.cam_pos, sz, col);
            }
            if is_locked {
                let r = sz * 1.85;
                emit_holo_seg(fx, p_tip + Vec3::new(-r, 0.0, 0.0), p_tip + Vec3::new(0.0, r, 0.0), 0.0016, [1.65, 0.28, 0.20]);
                emit_holo_seg(fx, p_tip + Vec3::new(0.0, r, 0.0), p_tip + Vec3::new(r, 0.0, 0.0), 0.0016, [1.65, 0.28, 0.20]);
                emit_holo_seg(fx, p_tip + Vec3::new(r, 0.0, 0.0), p_tip + Vec3::new(0.0, -r, 0.0), 0.0016, [1.65, 0.28, 0.20]);
                emit_holo_seg(fx, p_tip + Vec3::new(0.0, -r, 0.0), p_tip + Vec3::new(-r, 0.0, 0.0), 0.0016, [1.65, 0.28, 0.20]);
            }
        };

        for (i, e) in self.enemies.iter().enumerate() {
            if !e.alive || e.escaped {
                continue;
            }
            let locked = self.locked_target == Some(TargetId::Fighter(i));
            let col = if locked {
                [1.70, 0.24, 0.18]
            } else if e.is_named_ace {
                [1.60, 1.18, 0.22]
            } else if e.iff == ShipIff::Neutral {
                [1.35, 1.05, 0.24]
            } else {
                [1.45, 0.34, 0.22]
            };
            emit_radar_3d(add_fx, e.pos, col, if locked || e.is_named_ace { 0.011 } else { 0.0075 }, locked, e.class.is_orbital_fleet());
        }
        for (fi, f) in self.supply_frigates.iter().enumerate() {
            if f.destroyed || f.escaped {
                continue;
            }
            let locked = matches!(self.locked_target, Some(TargetId::FrigateHull(x) | TargetId::FrigateHardpoint(x, _)) if x == fi);
            let col = if f.disarmed { [0.98, 0.56, 1.60] } else { [1.58, 0.88, 0.20] };
            emit_radar_3d(add_fx, f.pos, col, 0.012, locked, true);
        }
        if !self.capital.destroyed && !self.is_telos_ambush() {
            let locked = matches!(self.locked_target, Some(TargetId::Subsystem(_)));
            emit_radar_3d(add_fx, self.capital.pos, [1.60, 0.54, 0.18], 0.014, locked, true);
        }
        for wm in &self.wingmen {
            emit_radar_3d(add_fx, wm.pos, [0.24, 0.96, 1.55], 0.0075, false, false);
        }
        for m in &self.missiles {
            if !m.from_player && m.target_player && !m.decoyed && blink {
                emit_radar_3d(add_fx, m.pos, [1.85, 1.65, 1.10], 0.010, false, false);
            }
        }
        if let Some((esc_pos, _)) = self.dxun_escape_zone {
            emit_radar_3d(add_fx, esc_pos, [0.22, 1.35, 1.45], 0.012, false, true);
        }
        if self.ambush_phase == AmbushPhase::EscortToTelos
            && let Some((arr_pos, _)) = self.telos_arrest_zone
        {
            emit_radar_3d(add_fx, arr_pos, [0.22, 1.35, 1.45], 0.012, false, true);
        }
        for (ni, n) in self.mission_obj.nodes.iter().enumerate() {
            if !n.alive {
                continue;
            }
            let locked = self.locked_target == Some(TargetId::MissionNode(ni));
            let col = if locked {
                [1.70, 0.24, 0.18]
            } else {
                match n.kind {
                    MissionNodeKind::FuelPocket => [1.45, 0.96, 0.20],
                    MissionNodeKind::GravityWellPylon | MissionNodeKind::ResonanceObelisk => [1.18, 0.44, 1.55],
                    MissionNodeKind::CapitalTorpedo => [1.80, 0.30, 0.16],
                    MissionNodeKind::KandosiiHeatVent | MissionNodeKind::HuttSensorBuoy | MissionNodeKind::YachtVaultClamp => [1.55, 0.94, 0.22],
                    MissionNodeKind::CloakRelay | MissionNodeKind::ExposedReactorCore => [0.24, 1.40, 1.65],
                    MissionNodeKind::StasisMine | MissionNodeKind::SithRepairDrone => [0.28, 1.48, 0.62],
                }
            };
            emit_radar_3d(add_fx, n.pos, col, if locked { 0.011 } else { 0.0085 }, locked, false);
        }
        for b in &self.mission_obj.salvage_barges {
            if !b.destroyed && !b.jumped_safe {
                emit_radar_3d(add_fx, b.pos, [0.24, 1.15, 1.55], 0.011, false, true);
            }
        }
        if let Some((ex_pos, _)) = self.mission_obj.extraction_ring {
            emit_radar_3d(add_fx, ex_pos, [1.55, 1.18, 0.24], 0.012, false, true);
        }

        // --- F. INBOARD CENTER-RIGHT 3D HOLOGRAPHIC SYSTEM MAP: PLANET & ORBITING MOON(S)! (`x = -0.11`) ---
        let sys_emit = Vec3::new(-0.11, -0.364, -0.835);
        let sys_c = Vec3::new(-0.11, -0.256, -0.830);
        let sys_tilt = glam::Mat3::from_rotation_y(-0.24) * glam::Mat3::from_rotation_x(0.36);

        // Per-mission canon Star Wars system palette, planet radius, moon orbits & asteroid/debris ring!
        let (p_col, p_rad, moons, has_belt): (
            [f32; 3],
            f32,
            &[(f32, f32, f32, f32, [f32; 3])], // (orbit_r, moon_r, speed, phase, color)
            bool,
        ) = match self.mission {
            StarfighterMission::TelosExchangeAmbush | StarfighterMission::RepublicConvoyEscort => (
                [0.20, 0.96, 1.24],
                0.048,
                &[
                    (0.088, 0.011, 0.55, 0.8, [0.95, 0.86, 0.42]), // Citadel Station orbital node
                    (0.124, 0.014, 0.28, 3.6, [0.46, 0.84, 1.12]), // Outer Telos moon
                ],
                true, // Telos Asteroid Belt!
            ),
            StarfighterMission::OnderonBlockade => (
                [0.24, 1.18, 0.78],
                0.052,
                &[
                    (0.098, 0.022, 0.48, 0.9, [0.42, 1.24, 0.54]), // Dxun — huge close jungle moon!
                    (0.130, 0.010, 0.22, 4.1, [0.68, 0.92, 1.08]), // Outer Onderon moon
                ],
                false,
            ),
            StarfighterMission::DxunMandalorianRaid => (
                [0.34, 1.16, 0.56],
                0.044,
                &[
                    (0.106, 0.032, 0.34, 1.2, [0.24, 0.96, 1.18]), // Parent Onderon in tight orbit!
                ],
                false,
            ),
            StarfighterMission::PeragusDebris => (
                [1.42, 0.58, 0.18],
                0.046,
                &[
                    (0.096, 0.012, 0.44, 2.1, [1.18, 0.74, 0.28]), // Drifting Peragus fragment moonlet
                ],
                true, // Shattered Peragus Asteroid Field!
            ),
            StarfighterMission::NarShaddaaConvoy | StarfighterMission::ExchangeShadowFleet => (
                [0.78, 1.05, 0.36],
                0.054,
                &[
                    (0.098, 0.020, 0.52, 0.7, [1.32, 0.82, 0.28]), // Nar Shaddaa — the Smuggler's Moon!
                    (0.130, 0.011, 0.24, 3.8, [0.58, 0.86, 0.78]), // Outer Hutt Space moon
                ],
                false,
            ),
            StarfighterMission::NalHuttaYachtHeist => (
                [0.86, 1.02, 0.32],
                0.054,
                &[
                    (0.094, 0.020, 0.54, 1.4, [1.36, 0.86, 0.26]), // Nar Shaddaa
                    (0.128, 0.013, 0.26, 4.3, [0.92, 0.72, 0.34]), // Outer moon
                ],
                false,
            ),
            StarfighterMission::UnknownRegionsVanguard => (
                [0.86, 0.36, 1.38],
                0.048,
                &[
                    (0.092, 0.015, 0.42, 1.0, [1.28, 0.34, 0.62]), // Shattered Malachor inner moon
                    (0.128, 0.012, 0.25, 4.0, [0.46, 0.62, 1.32]), // Outer Unknown Regions moon
                ],
                true,
            ),
        };

        // Volumetric emitter beams rising from 4-claw brass holo-projector into the system orrery!
        for k in 0..4 {
            let a = (k as f32 / 4.0) * TAU + PI * 0.25;
            let p0 = sys_emit + Vec3::new(a.cos() * 0.072, 0.0, a.sin() * 0.072);
            let p1 = sys_c + sys_tilt * Vec3::new(a.cos() * 0.115, -0.016, a.sin() * 0.115);
            emit_holo_seg(add_fx, p0, p1, 0.0016, [0.06, 0.24, 0.34]);
        }

        // Helper: draws a rotating 3D holographic wireframe planet/moon sphere!
        let draw_holo_body = |fx: &mut MeshBuilder, center: Vec3, r: f32, spin_rad: f32, col: [f32; 3], meridians: usize| {
            let dim = [col[0] * 0.52, col[1] * 0.52, col[2] * 0.52];
            // Soft translucent holographic core glow
            Self::emit_billboard_glow(fx, p_w(center), self.cam_pos, r * 1.15, [col[0] * 0.26, col[1] * 0.26, col[2] * 0.26]);
            // Latitude bands (-38°, 0° equator, +38°)
            let lat_segs = 20;
            for &(lat_deg, is_eq) in &[(-38.0f32, false), (0.0, true), (38.0, false)] {
                let lat = lat_deg.to_radians();
                let rr = r * lat.cos();
                let yy = r * lat.sin();
                let c = if is_eq { col } else { dim };
                let hw = if is_eq { 0.0014 } else { 0.0009 };
                for i in 0..lat_segs {
                    let a0 = (i as f32 / lat_segs as f32) * TAU + spin_rad;
                    let a1 = ((i + 1) as f32 / lat_segs as f32) * TAU + spin_rad;
                    emit_holo_seg(
                        fx,
                        center + sys_tilt * Vec3::new(a0.cos() * rr, yy, a0.sin() * rr),
                        center + sys_tilt * Vec3::new(a1.cos() * rr, yy, a1.sin() * rr),
                        hw,
                        c,
                    );
                }
            }
            // Longitude meridians spinning smoothly
            for m in 0..meridians {
                let phi = spin_rad + (m as f32 / meridians as f32) * PI;
                let cp = phi.cos();
                let sp = phi.sin();
                for i in 0..16 {
                    let t0 = (i as f32 / 16.0) * TAU;
                    let t1 = ((i + 1) as f32 / 16.0) * TAU;
                    let q0 = Vec3::new(t0.cos() * cp * r, t0.sin() * r, t0.cos() * sp * r);
                    let q1 = Vec3::new(t1.cos() * cp * r, t1.sin() * r, t1.cos() * sp * r);
                    emit_holo_seg(fx, center + sys_tilt * q0, center + sys_tilt * q1, 0.0009, dim);
                }
            }
        };

        // 1. Central Rotating Holographic Planet + subtle polar axis needle!
        draw_holo_body(add_fx, sys_c, p_rad, self.elapsed * 0.42, p_col, 4);
        emit_holo_seg(
            add_fx,
            sys_c + sys_tilt * Vec3::new(0.0, -p_rad * 1.28, 0.0),
            sys_c + sys_tilt * Vec3::new(0.0, p_rad * 1.28, 0.0),
            0.0009,
            [p_col[0] * 0.45, p_col[1] * 0.45, p_col[2] * 0.45],
        );

        // 2. Orbiting Moon(s) + Glowing Elliptical Orbital Track Rings!
        for &(orb_r, moon_r, spd, phase, m_col) in moons {
            let o_segs = 32;
            let track_col = [m_col[0] * 0.42, m_col[1] * 0.42, m_col[2] * 0.42];
            for i in 0..o_segs {
                let a0 = (i as f32 / o_segs as f32) * TAU;
                let a1 = ((i + 1) as f32 / o_segs as f32) * TAU;
                emit_holo_seg(
                    add_fx,
                    sys_c + sys_tilt * Vec3::new(a0.cos() * orb_r, 0.0, a0.sin() * orb_r),
                    sys_c + sys_tilt * Vec3::new(a1.cos() * orb_r, 0.0, a1.sin() * orb_r),
                    0.0010,
                    track_col,
                );
            }
            let ma = phase + self.elapsed * spd;
            let moon_pos = sys_c + sys_tilt * Vec3::new(ma.cos() * orb_r, 0.0, ma.sin() * orb_r);
            draw_holo_body(add_fx, moon_pos, moon_r, -self.elapsed * 0.75, m_col, 2);
        }

        // 3. Asteroid / Debris Belt Torus (for Telos, Peragus, Malachor!)
        if has_belt {
            let belt_r = 0.112f32;
            for k in 0..22 {
                let a = (k as f32 / 22.0) * TAU + self.elapsed * 0.12;
                let dr = ((k as f32 * 2.3).sin()) * 0.011;
                let dy = ((k as f32 * 3.7).cos()) * 0.006;
                let bp = sys_c + sys_tilt * Vec3::new(a.cos() * (belt_r + dr), dy, a.sin() * (belt_r + dr));
                Self::emit_billboard_glow(add_fx, p_w(bp), self.cam_pos, 0.0038, [1.28, 0.84, 0.34]);
            }
        }
        // Pulsing *Ebon Hawk* live fleet-position marker on the orbital plane!
        let eh_a = -0.75 + (self.elapsed * 0.18).sin() * 0.15;
        let eh_p = sys_c + sys_tilt * Vec3::new(eh_a.cos() * 0.076, 0.014, eh_a.sin() * 0.076);
        let eh_base = sys_c + sys_tilt * Vec3::new(eh_a.cos() * 0.076, 0.0, eh_a.sin() * 0.076);
        emit_holo_seg(add_fx, eh_base, eh_p, 0.0011, [0.32, 1.35, 0.76]);
        Self::emit_billboard_glow(add_fx, p_w(eh_p), self.cam_pos, 0.0068, [0.35, 1.45, 0.85]);

        // --- G. VISIBLE EXTERIOR CANNON MUZZLE FLASHES & LOW-HULL CABIN SPARKS ---
        if self.cockpit_cannon_flash > 0.05 {
            let f = self.cockpit_cannon_flash;
            // Exact symmetric barrel tip coords matching `ebon_hawk_cockpit.glb` (`CX = 0.00 ± 0.82`)!
            for tip_loc in [Vec3::new(-0.82, -0.66, -6.85), Vec3::new(0.82, -0.66, -6.85)] {
                let tip = p_w(tip_loc);
                Self::emit_billboard_glow(add_fx, tip, self.cam_pos, 1.25 * f, [1.55 * f, 1.05 * f, 0.28 * f]);
                Self::emit_billboard_glow(add_fx, tip, self.cam_pos, 0.48 * f, [1.80 * f, 1.55 * f, 1.05 * f]);
            }
        }
        let hu_frac = (self.hull / self.max_hull.max(1.0)).clamp(0.0, 1.0);
        if hu_frac < 0.38 {
            let sp_cycle = (self.elapsed * 3.7).fract();
            if sp_cycle < 0.18 {
                let s_t = sp_cycle / 0.18;
                let base = Vec3::new(0.05, -0.34, -0.82);
                for k in 0..5 {
                    let fk = k as f32;
                    let v = Vec3::new(0.18 + (fk * 1.9).sin() * 0.14, 0.14 - s_t * 0.36 + (fk * 2.7).cos() * 0.08, 0.10) * s_t;
                    let pt = base + v;
                    emit_holo_seg(add_fx, pt, pt - v * 0.28, 0.0026, [1.85 * (1.0 - s_t), 1.05 * (1.0 - s_t), 0.28 * (1.0 - s_t)]);
                }
            }
        }
    }

    fn emit_space_dust_streaks(&self, add_fx: &mut MeshBuilder) {
        let vel_dir = self.player_vel.normalize_or_zero();
        if vel_dir.length_squared() < 0.01 {
            return;
        }
        let streak_len = (1.6 + (self.speed / 55.0) * 2.4).clamp(1.5, 11.0);
        let cell = 90.0f32;
        let base = (self.player_pos / cell).floor();
        for ix in -1..=1 {
            for iy in -1..=1 {
                for iz in -1..=1 {
                    let gx = base.x + ix as f32;
                    let gy = base.y + iy as f32;
                    let gz = base.z + iz as f32;
                    for k in 0..3 {
                        let h1 = ((gx * 12.9898 + gy * 78.233 + gz * 37.719 + k as f32 * 19.1).sin() * 43758.5453).fract();
                        let h2 = ((gx * 39.346 + gy * 11.135 + gz * 83.155 + k as f32 * 7.7).sin() * 24634.6345).fract();
                        let h3 = ((gx * 73.156 + gy * 52.235 + gz * 9.151 + k as f32 * 31.3).sin() * 19283.4821).fract();
                        let p = Vec3::new((gx + h1) * cell, (gy + h2) * cell, (gz + h3) * cell);
                        let dist = p.distance(self.cam_pos);
                        if !(12.0..125.0).contains(&dist) {
                            continue;
                        }
                        let side = (p - self.cam_pos).cross(vel_dir).normalize_or_zero() * 0.07;
                        let tail = p - vel_dir * streak_len;
                        let alpha = ((1.0 - dist / 125.0) * 0.34).clamp(0.04, 0.34);
                        add_fx.push_quad(
                            p - side,
                            p + side,
                            tail + side,
                            tail - side,
                            [0.72 * alpha, 0.90 * alpha, 1.0 * alpha, 1.0],
                        );
                    }
                }
            }
        }
    }

    fn emit_flexible_umbilical_tether(
        &self,
        mb: &mut MeshBuilder,
        add_fx: &mut MeshBuilder,
        dock_target: Vec3,
        progress: f32,
    ) {
        let p = progress.clamp(0.05, 1.0);
        let start = self.player_pos - self.right() * 4.2 + self.forward() * 1.4;
        let end = start.lerp(dock_target, p);
        let segs = 10usize;
        let dir = (end - start).normalize_or_zero();
        if dir.length_squared() < 1e-4 {
            return;
        }
        let ref_u = if dir.y.abs() > 0.92 { Vec3::X } else { Vec3::Y };
        let rot = Mat4::look_to_rh(Vec3::ZERO, dir, ref_u).inverse();
        let seg_len = start.distance(end) / segs as f32;
        for i in 0..segs {
            let t0 = i as f32 / segs as f32;
            let t1 = (i + 1) as f32 / segs as f32;
            let mid = start.lerp(end, (t0 + t1) * 0.5);
            let r_outer = if i % 2 == 0 { 1.45 } else { 1.12 };
            let mxf = Mat4::from_translation(mid) * rot;
            mb.push_frustum_z(mxf, -seg_len * 0.52, r_outer, seg_len * 0.52, r_outer, 10, [0.34, 0.36, 0.42, 0.0]);
            if i % 2 == 0 {
                Self::emit_billboard_glow(add_fx, mid, self.cam_pos, 2.4, [0.74, 0.42, 1.25]);
            }
        }
        Self::emit_billboard_glow(add_fx, end, self.cam_pos, 6.2, [0.42, 0.96, 1.25]);
    }

    fn emit_mission_setpieces(
        &self,
        instances: &mut Vec<(SpaceModelId, Mat4)>,
        mb: &mut MeshBuilder,
        add_fx: &mut MeshBuilder,
    ) {
        // Helper: luminous 3D beam segment between two world points
        let emit_world_beam = |fx: &mut MeshBuilder, a: Vec3, b: Vec3, half_w: f32, col: [f32; 3]| {
            let dir = b - a;
            if dir.length_squared() < 1e-4 {
                return;
            }
            let view = (self.cam_pos - (a + b) * 0.5).normalize_or_zero();
            let side = dir.normalize().cross(view).normalize_or_zero() * half_w;
            fx.push_quad(a - side, a + side, b + side, b - side, [col[0], col[1], col[2], 1.0]);
        };

        // 1. Peragus Republic Fuel Barges + Cyan Jump Beacon Lock Beam!
        for b in &self.mission_obj.salvage_barges {
            if b.destroyed || b.jumped_safe {
                continue;
            }
            let bxf = Mat4::from_translation(b.pos) * Mat4::from_quat(b.orient);
            instances.push((b.model, bxf));
            let pulse = 0.70 + 0.30 * (self.elapsed * 4.2 + b.id as f32).sin();
            Self::emit_billboard_glow(add_fx, b.pos + Vec3::Y * 14.0, self.cam_pos, 9.5 * pulse, [0.22, 0.92, 1.20]);
            if b.tag_progress > 0.02 {
                emit_world_beam(add_fx, self.player_pos, b.pos, 1.8, [0.24, 0.98, 1.25]);
            }
        }

        // 2. Dxun Orange Atmospheric Drop Floor Grid Ring at `Y = -260 m`!
        if self.mission == StarfighterMission::DxunMandalorianRaid {
            let fy = self.mission_obj.drop_floor_y;
            let fc = Vec3::new(self.player_pos.x * 0.4, fy, self.capital.pos.z * 0.65);
            for &(rad, alpha) in &[(420.0f32, 0.55f32), (760.0, 0.42), (1120.0, 0.32)] {
                let pulse = alpha * (0.78 + 0.22 * (self.elapsed * 2.5).sin());
                let col = [1.25 * pulse, 0.48 * pulse, 0.12 * pulse, 1.0];
                for k in 0..32 {
                    let a0 = TAU * k as f32 / 32.0;
                    let a1 = TAU * (k + 1) as f32 / 32.0;
                    let p0 = fc + Vec3::new(a0.cos() * rad, 0.0, a0.sin() * rad);
                    let p1 = fc + Vec3::new(a1.cos() * rad, 0.0, a1.sin() * rad);
                    add_fx.push_quad(p0, p1, p1 + Vec3::Y * 5.0, p0 + Vec3::Y * 5.0, col);
                }
            }
        }

        // 3. Nar Shaddaa Active Transponder Scanner Beam!
        if self.mission == StarfighterMission::NarShaddaaConvoy {
            for s in &self.mission_obj.scan_targets {
                if !s.scanned && s.scan_progress > 0.02
                    && let Some(e) = self.enemies.get(s.enemy_idx)
                    && e.alive
                {
                    emit_world_beam(add_fx, self.player_pos, e.pos, 1.9, [0.22, 0.98, 0.88]);
                }
            }
        }

        // 4. Optional Amethyst Cockpit Docking Cone + Umbilical Tether (Nar Shaddaa Ledger-1 / Nal Hutta Gilded Tithe)!
        if self.can_trigger_optional_board()
            && let Some(dpos) = self.optional_board_dock_pos()
        {
            let pulse = 0.70 + 0.30 * (self.elapsed * 4.5).sin();
            let col = [0.78 * pulse, 0.42 * pulse, 1.35 * pulse, 1.0];
            for k in 0..24 {
                let a0 = TAU * k as f32 / 24.0;
                let a1 = TAU * (k + 1) as f32 / 24.0;
                let p0 = dpos + Vec3::new(a0.cos() * 34.0, 0.0, a0.sin() * 34.0);
                let p1 = dpos + Vec3::new(a1.cos() * 34.0, 0.0, a1.sin() * 34.0);
                add_fx.push_quad(p0, p1, p1 + Vec3::Y * 2.8, p0 + Vec3::Y * 2.8, col);
            }
            if self.mission_obj.optional_board_progress > 0.02 {
                self.emit_flexible_umbilical_tether(mb, add_fx, dpos, self.mission_obj.optional_board_progress);
            }
        }

        // 5. Nal Hutta Gold Hyperspace Extraction Ring!
        if let Some((ex_pos, ex_rad)) = self.mission_obj.extraction_ring {
            for ring_i in 0..3 {
                let rr = ex_rad * (0.48 + ring_i as f32 * 0.16);
                let pulse = 0.65 + 0.35 * (self.elapsed * 4.2 - ring_i as f32 * 0.9).sin();
                let col = [1.35 * pulse, 0.98 * pulse, 0.22 * pulse, 1.0];
                let rc = ex_pos + Vec3::new(0.0, 0.0, (ring_i as f32) * 28.0);
                for k in 0..28 {
                    let a0 = TAU * k as f32 / 28.0;
                    let a1 = TAU * (k + 1) as f32 / 28.0;
                    let p0 = rc + Vec3::new(a0.cos() * rr, a0.sin() * rr, 0.0);
                    let p1 = rc + Vec3::new(a1.cos() * rr, a1.sin() * rr, 0.0);
                    add_fx.push_quad(p0, p1, p1 + Vec3::Z * 3.0, p0 + Vec3::Z * 3.0, col);
                }
            }
        }

        // 6. Exchange Shadow Fleet: Vision Stygium Cloak Shimmer Aura!
        if self.mission == StarfighterMission::ExchangeShadowFleet && !self.capital.destroyed {
            if self.mission_obj.vision_cloaked {
                let p = 0.55 + 0.35 * (self.elapsed * 6.5).sin();
                Self::emit_billboard_glow(add_fx, self.capital.pos, self.cam_pos, 95.0, [0.16 * p, 0.72 * p, 1.15 * p]);
            } else if self.mission_obj.vision_exposed_timer > 0.0 {
                let p = 0.70 + 0.30 * (self.elapsed * 8.0).sin();
                Self::emit_billboard_glow(add_fx, self.capital.pos, self.cam_pos, 64.0, [0.35 * p, 1.15 * p, 1.45 * p]);
            }
        }

        // 7. Unknown Regions Boss Phase 2+: Telegraphed Crimson Axial Proton Beam!
        if self.mission == StarfighterMission::UnknownRegionsVanguard
            && !self.capital.destroyed
            && (self.mission_obj.beam_charging || self.mission_obj.beam_firing)
        {
            let b_start = self.capital.pos + self.mission_obj.beam_dir * 95.0;
            let b_end = b_start + self.mission_obj.beam_dir * 1800.0;
            if self.mission_obj.beam_charging {
                let p = 0.65 + 0.35 * (self.elapsed * 16.0).sin();
                emit_world_beam(add_fx, b_start, b_end, 2.2, [1.55 * p, 0.16 * p, 0.22 * p]);
                Self::emit_billboard_glow(add_fx, b_start, self.cam_pos, 32.0 * p, [1.65, 0.22, 0.28]);
            } else {
                emit_world_beam(add_fx, b_start, b_end, 28.0, [1.45, 0.18, 0.26]);
                emit_world_beam(add_fx, b_start, b_end, 10.5, [1.85, 1.35, 1.45]);
                Self::emit_billboard_glow(add_fx, b_start, self.cam_pos, 52.0, [1.75, 0.32, 0.36]);
            }
        }

        // 8. All Bespoke Targetable `MissionNode`s (3D housings, glow cores, and projector tether beams!)
        for n in &self.mission_obj.nodes {
            if !n.alive {
                continue;
            }
            let pulse = 0.75 + 0.25 * (self.elapsed * 5.2 + n.id as f32).sin();
            let nxf = Mat4::from_translation(n.pos) * Mat4::from_rotation_y(self.elapsed * 0.9 + n.id as f32);
            match n.kind {
                MissionNodeKind::FuelPocket => {
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 22.0 * pulse, [1.35 * pulse, 0.86 * pulse, 0.18 * pulse]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 11.5, [0.46, 1.35, 0.34]);
                }
                MissionNodeKind::GravityWellPylon => {
                    mb.push_box(nxf, Vec3::new(6.0, 14.0, 6.0), [0.34, 0.28, 0.56, 0.0]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 18.0 * pulse, [0.68, 0.42, 1.45]);
                    if !self.capital.destroyed {
                        emit_world_beam(add_fx, n.pos, self.capital.pos, 2.2, [0.56, 0.36, 1.15]);
                    }
                }
                MissionNodeKind::CapitalTorpedo => {
                    mb.push_box(nxf, Vec3::new(2.4, 2.4, 7.2), [0.82, 0.20, 0.14, 0.0]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 16.0 * pulse, [1.75, 0.34, 0.16]);
                }
                MissionNodeKind::KandosiiHeatVent => {
                    mb.push_box(nxf, Vec3::new(6.5, 4.0, 8.5), [0.52, 0.28, 0.14, 0.0]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 15.0 * pulse, [1.55, 0.62, 0.16]);
                }
                MissionNodeKind::HuttSensorBuoy => {
                    mb.push_box(nxf, Vec3::new(4.2, 8.2, 4.2), [0.76, 0.60, 0.20, 0.0]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 14.0 * pulse, [1.45, 0.98, 0.22]);
                }
                MissionNodeKind::YachtVaultClamp => {
                    mb.push_box(nxf, Vec3::new(3.8, 3.0, 4.6), [0.88, 0.70, 0.18, 0.0]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 11.5 * pulse, [1.55, 1.05, 0.20]);
                }
                MissionNodeKind::CloakRelay => {
                    mb.push_box(nxf, Vec3::new(5.5, 9.0, 5.5), [0.22, 0.44, 0.56, 0.0]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 16.5 * pulse, [0.26, 1.25, 1.55]);
                    if !self.capital.destroyed {
                        emit_world_beam(add_fx, n.pos, self.capital.pos, 1.8, [0.22, 0.82, 1.15]);
                    }
                }
                MissionNodeKind::StasisMine => {
                    mb.push_box(nxf, Vec3::new(4.0, 4.0, 4.0), [0.16, 0.58, 0.34, 0.0]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 13.5 * pulse, [0.22, 1.45, 0.56]);
                }
                MissionNodeKind::ResonanceObelisk => {
                    mb.push_box(nxf, Vec3::new(5.5, 16.0, 5.5), [0.24, 0.10, 0.32, 0.0]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 19.0 * pulse, [1.35, 0.24, 1.45]);
                    if !self.capital.destroyed {
                        emit_world_beam(add_fx, n.pos, self.capital.pos, 2.4, [1.15, 0.22, 1.25]);
                    }
                }
                MissionNodeKind::SithRepairDrone => {
                    mb.push_box(nxf, Vec3::new(3.8, 3.2, 4.8), [0.28, 0.32, 0.36, 0.0]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 11.0 * pulse, [0.32, 1.35, 0.52]);
                    if !self.capital.destroyed {
                        emit_world_beam(add_fx, n.pos, self.capital.pos, 1.4, [0.30, 1.25, 0.50]);
                    }
                }
                MissionNodeKind::ExposedReactorCore => {
                    mb.push_box(nxf, Vec3::new(10.0, 10.0, 10.0), [0.38, 0.78, 1.0, 0.0]);
                    Self::emit_billboard_glow(add_fx, n.pos, self.cam_pos, 32.0 * pulse, [0.42, 1.35, 1.85]);
                }
            }
        }

        // 9. Collectible Mission Cargo Pods (IGBC Encrypted Ledger / Telos Fuel Bearer-Bonds)
        for pod in &self.mission_obj.cargo_pods {
            if pod.collected {
                continue;
            }
            let pxf = Mat4::from_translation(pod.pos)
                * Mat4::from_rotation_y(pod.rot)
                * Mat4::from_rotation_x(pod.rot * 0.6);
            mb.push_frustum_z(pxf, -2.4, 1.4, 2.4, 1.4, 8, [pod.color[0], pod.color[1], pod.color[2], 0.0]);
            let pulse = 0.75 + 0.25 * (self.elapsed * 5.5 + pod.rot).sin();
            Self::emit_billboard_glow(
                add_fx,
                pod.pos,
                self.cam_pos,
                8.2 * pulse,
                [pod.color[0] * 1.35 * pulse, pod.color[1] * 1.35 * pulse, pod.color[2] * 1.35 * pulse],
            );
        }
    }

    fn emit_capital_warship(
        &self,
        instances: &mut Vec<(SpaceModelId, Mat4)>,
        add_fx: &mut MeshBuilder,
    ) {
        if self.capital.destroyed && !self.capital.dying {
            return;
        }
        let c = &self.capital;
        let cxf = Mat4::from_translation(c.pos) * Mat4::from_quat(c.orient);
        let cap_model = match self.mission {
            StarfighterMission::PeragusDebris => SpaceModelId::InterdictorCruiser,
            StarfighterMission::NarShaddaaConvoy => SpaceModelId::InexpugnableCarrier,
            StarfighterMission::OnderonBlockade => SpaceModelId::HammerheadCruiser,
            StarfighterMission::UnknownRegionsVanguard => SpaceModelId::CenturionDreadnought,
            StarfighterMission::DxunMandalorianRaid => SpaceModelId::MandoKandosii,
            StarfighterMission::NalHuttaYachtHeist => SpaceModelId::HuttCruiser,
            StarfighterMission::ExchangeShadowFleet => SpaceModelId::ExchangeYacht,
            StarfighterMission::RepublicConvoyEscort | StarfighterMission::TelosExchangeAmbush => SpaceModelId::RepublicBattleship,
        };
        instances.push((cap_model, cxf));

        // Volumetric HDR ion turbine exhaust plumes streaming cleanly from the sculpted circular stern bells!
        let engines_alive = c.subsystems.iter().any(|s| s.alive && s.kind == SubsystemKind::IonEngines) && !c.dying;
        let cfwd = (c.orient * Vec3::NEG_Z).normalize();
        let cright = (c.orient * Vec3::X).normalize();
        let cup = (c.orient * Vec3::Y).normalize();
        if engines_alive {
            let (eng_col, bells): ([f32; 3], &[(f32, f32, f32, f32)]) = match cap_model {
                SpaceModelId::InterdictorCruiser => ([1.0, 0.44, 0.14], &[(-11.5, 1.8, 68.5, 4.4), (11.5, 1.8, 68.5, 4.4), (-5.8, -3.2, 68.5, 3.8), (5.8, -3.2, 68.5, 3.8)]),
                SpaceModelId::InexpugnableCarrier => ([0.34, 0.82, 1.0], &[(-18.0, 3.8, 86.5, 5.2), (18.0, 3.8, 86.5, 5.2), (-9.5, -4.6, 86.5, 4.6), (9.5, -4.6, 86.5, 4.6)]),
                SpaceModelId::HammerheadCruiser => ([1.0, 0.46, 0.14], &[(0.0, 6.8, 82.0, 6.6), (-14.8, -2.4, 80.0, 6.0), (14.8, -2.4, 80.0, 6.0)]),
                SpaceModelId::MandoKandosii => ([1.0, 0.40, 0.08], &[(0.0, 6.0, 105.0, 7.2), (-22.5, 4.5, 105.0, 6.6), (22.5, 4.5, 105.0, 6.6), (-12.0, -6.5, 105.0, 5.8), (12.0, -6.5, 105.0, 5.8)]),
                SpaceModelId::HuttCruiser => ([0.32, 1.0, 0.42], &[(-16.5, 3.8, 78.0, 5.4), (16.5, 3.8, 78.0, 5.4), (-9.5, -5.2, 78.0, 4.8), (9.5, -5.2, 78.0, 4.8)]),
                SpaceModelId::ExchangeYacht => ([0.24, 0.88, 1.0], &[(-9.8, 1.8, 58.0, 3.8), (9.8, 1.8, 58.0, 3.8), (-5.2, -2.4, 58.0, 3.1), (5.2, -2.4, 58.0, 3.1)]),
                SpaceModelId::RepublicBattleship => ([0.34, 0.82, 1.0], &[(0.0, 4.5, 104.0, 6.2), (0.0, -4.5, 104.0, 5.4), (-21.0, 4.2, 104.0, 5.8), (21.0, 4.2, 104.0, 5.8)]),
                _ => ([0.95, 0.28, 0.85], &[(-19.5, 3.8, 106.0, 5.8), (19.5, 3.8, 106.0, 5.8), (-12.5, -4.8, 106.0, 5.2), (12.5, -4.8, 106.0, 5.2), (0.0, 4.6, 106.0, 6.2), (0.0, -4.6, 106.0, 5.6)]),
            };
            for &(ex, ey, ez, er) in bells {
                let ep = cxf.transform_point3(Vec3::new(ex, ey, ez));
                Self::emit_billboard_glow(add_fx, ep, self.cam_pos, er * 1.45, [eng_col[0] * 1.25, eng_col[1] * 1.15, eng_col[2] * 1.0]);
                Self::emit_afterburner_plume(add_fx, ep, -cfwd, cright, cup, er * 0.82, er * 3.6, eng_col);
            }
        }

        // Subtle live subsystem energy pulses (or burning plasma craters when destroyed!) â€” ZERO blocky squares!
        for (i, sub) in c.subsystems.iter().enumerate() {
            let wp = c.subsystem_world_pos(i);
            if sub.alive {
                if sub.kind == SubsystemKind::ShieldGenerator && c.shield > 1.0 {
                    let pulse = 0.72 + 0.28 * (self.elapsed * 3.4).sin();
                    Self::emit_billboard_glow(
                        add_fx,
                        wp + cup * 2.5,
                        self.cam_pos,
                        sub.radius * 0.85,
                        [0.16 * pulse, 0.68 * pulse, 1.15 * pulse],
                    );
                }
            } else {
                let pulse = 0.65 + 0.35 * (self.elapsed * 9.0 + i as f32).sin();
                Self::emit_billboard_glow(add_fx, wp, self.cam_pos, sub.radius * 1.05, [1.45 * pulse, 0.44 * pulse, 0.10 * pulse]);
                Self::emit_billboard_glow(add_fx, wp, self.cam_pos, sub.radius * 0.45, [1.6 * pulse, 1.25 * pulse, 0.65 * pulse]);
            }
        }
    }

    fn emit_afterburner_plume(
        add_fx: &mut MeshBuilder,
        nozzle: Vec3,
        back_dir: Vec3,
        right: Vec3,
        up: Vec3,
        rad: f32,
        len: f32,
        col: [f32; 3],
    ) {
        let tip = nozzle + back_dir * len;
        let c4 = [col[0], col[1], col[2], 9.0]; // Mat 9 = Volumetric Mach Shock-Diamond Plume!
        for axis in [right, up, (right + up).normalize(), (right - up).normalize()] {
            let a = nozzle - axis * rad;
            let b = nozzle + axis * rad;
            let c = tip + axis * (rad * 0.14);
            let d = tip - axis * (rad * 0.14);
            add_fx.push_quad_uv(a, b, c, d, [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], c4);
        }
    }

    /// Emits a sleek translucent pressurized cold-gas RCS micro-thruster jet from a hull vernier vent.
    fn emit_rcs_burst(
        add_fx: &mut MeshBuilder,
        nozzle: Vec3,
        exhaust_dir: Vec3,
        cam_pos: Vec3,
        intensity: f32,
    ) {
        let dir = exhaust_dir.normalize_or_zero();
        if dir.length_squared() < 0.01 {
            return;
        }
        let mag = intensity.clamp(0.15, 1.0);
        let len = 0.44 + mag * 0.62;
        let throat_r = 0.06 + mag * 0.03;
        let flare_r = 0.19 + mag * 0.16;
        let ref_u = if dir.y.abs() > 0.90 { Vec3::X } else { Vec3::Y };
        let t1 = ref_u.cross(dir).normalize_or_zero();
        let t2 = dir.cross(t1).normalize_or_zero();
        let tip = nozzle + dir * len;
        let b = 0.14 + 0.15 * mag;
        let col = [0.78 * b, 0.89 * b, 0.98 * b, 10.0];
        for axis in [t1, t2, (t1 + t2).normalize(), (t1 - t2).normalize()] {
            let a = nozzle - axis * throat_r;
            let b_pt = nozzle + axis * throat_r;
            let c = tip + axis * flare_r;
            let d = tip - axis * flare_r;
            add_fx.push_quad_uv(a, b_pt, c, d, [0.0, 0.42], [1.0, 0.42], [1.0, 0.98], [0.0, 0.98], col);
        }
        Self::emit_billboard_glow(
            add_fx,
            nozzle + dir * 0.10,
            cam_pos,
            0.16 + mag * 0.10,
            [0.32 * mag, 0.38 * mag, 0.44 * mag],
        );
    }

    fn emit_billboard_glow(add_fx: &mut MeshBuilder, pos: Vec3, cam_pos: Vec3, rad: f32, col: [f32; 3]) {
        let to_c = (cam_pos - pos).normalize_or_zero();
        let ref_u = if to_c.y.abs() > 0.94 { Vec3::X } else { Vec3::Y };
        let r = ref_u.cross(to_c).normalize_or_zero() * rad;
        let u = to_c.cross(r).normalize_or_zero() * rad;
        add_fx.push_quad_uv(
            pos - r - u,
            pos + r - u,
            pos + r + u,
            pos - r + u,
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
            [col[0], col[1], col[2], 10.0], // Mat 10 = Radial Additive Glow Disc!
        );
    }

    fn emit_ribbon(add_fx: &mut MeshBuilder, pts: &[(Vec3, f32)], cam_pos: Vec3, half_w: f32, col: [f32; 3]) {
        if pts.len() < 2 {
            return;
        }
        for w in pts.windows(2) {
            let (p0, f0) = w[0];
            let (p1, f1) = w[1];
            let seg = (p1 - p0).normalize_or_zero();
            if seg.length_squared() < 0.01 {
                continue;
            }
            let side = (p0 - cam_pos).cross(seg).normalize_or_zero();
            let w0 = half_w * f0.clamp(0.1, 1.0);
            let w1 = half_w * f1.clamp(0.1, 1.0);
            let a = (f1 * 0.85).clamp(0.05, 0.95);
            add_fx.push_quad(
                p0 - side * w0,
                p0 + side * w0,
                p1 + side * w1,
                p1 - side * w1,
                [col[0] * a, col[1] * a, col[2] * a, 1.0],
            );
        }
    }

    // --- Ace Combat 8 Ã— KOTOR II Vector HUD + Post-Engagement Credit Restock Screen -----------------

    fn build_hud(&self, vp: Mat4) -> Hud2D {
        let mut hud = Hud2D::new(1280, 720);
        let project = |p: Vec3| -> Option<(f32, f32, bool)> {
            let clip = vp * p.extend(1.0);
            if clip.w <= 0.1 {
                return None;
            }
            let nx = clip.x / clip.w;
            let ny = clip.y / clip.w;
            let on_screen = nx.abs() < 0.96 && ny.abs() < 0.96;
            Some(((nx * 0.5 + 0.5) * 1280.0, (0.5 - ny * 0.5) * 720.0, on_screen))
        };

        // Diegetic *Ebon Hawk* Cockpit Transparisteel Canopy Sheen, Shield-Hit Hex Ripple & Projected MFD Text!
        let in_cockpit = self.camera_mode == SpaceCameraMode::Cockpit;
        if in_cockpit {
            // Whisper-subtle diagonal transparisteel glass glint streaks along upper canopy panes
            let glint = [0.58, 0.88, 1.0, 0.075];
            hud.line_px((235.0, 74.0), (285.0, 124.0), 1.4, glint);
            hud.line_px((252.0, 68.0), (288.0, 104.0), 0.8, glint);
            hud.line_px((1045.0, 74.0), (995.0, 124.0), 1.4, glint);
            hud.line_px((1028.0, 68.0), (992.0, 104.0), 0.8, glint);

            // Directional hexagonal deflector shield ripples across canopy glass on the struck quadrant!
            let quad_hexes: [(usize, f32, f32, f32, [f32; 3]); 5] = [
                (0, 640.0, 140.0, 52.0, [0.24, 0.88, 1.0]), // Fore hit -> upper center brow
                (3, 220.0, 220.0, 46.0, [0.24, 0.88, 1.0]), // Port hit -> left canopy pane
                (3, 298.0, 265.0, 46.0, [0.24, 0.88, 1.0]),
                (1, 1060.0, 220.0, 46.0, [0.24, 0.88, 1.0]), // Stbd hit -> right canopy pane
                (1, 982.0, 265.0, 46.0, [0.24, 0.88, 1.0]),
            ];
            for &(qi, cx, cy, r, rgb) in &quad_hexes {
                let fl = self.shield_quad_flash[qi];
                if fl > 0.04 {
                    let hc = [rgb[0], rgb[1], rgb[2], fl * 0.44];
                    for s in 0..6 {
                        let a0 = (s as f32 / 6.0) * TAU;
                        let a1 = ((s + 1) as f32 / 6.0) * TAU;
                        hud.line_px(
                            (cx + a0.cos() * r, cy + a0.sin() * r),
                            (cx + a1.cos() * r, cy + a1.sin() * r),
                            1.3,
                            hc,
                        );
                    }
                }
            }
            if self.shield_quad_flash[2] > 0.04 && self.shield_hit_flash > 0.03 {
                // Aft hit -> warm amber-crimson rear-arc rim warning glow along bottom canopy rail!
                let a = self.shield_quad_flash[2] * 0.36;
                hud.line_px((220.0, 712.0), (1060.0, 712.0), 5.0, [1.0, 0.44, 0.18, a]);
            }
        }

        // Screen edge feedback overlays (G-load vignette, Shield Hit flash, Stealth Baffle Visor, Cloud Lightning, Speed lines!)
        if self.stealth_active {
            let pulse = 0.20 + 0.08 * (self.elapsed * 3.4).sin();
            hud.rect_outline(0.0, 0.0, 1280.0, 720.0, 14.0, [0.46, 0.24, 0.96, pulse]);
        }
        if self.shield_hit_flash > 0.02 {
            let a = self.shield_hit_flash * 0.34;
            hud.rect_outline(0.0, 0.0, 1280.0, 720.0, 18.0, [1.0, 0.22, 0.16, a]);
        }
        if self.cloud_lightning_flash > 0.02 {
            hud.rect(0.0, 0.0, 1280.0, 720.0, [0.72, 0.86, 1.0, self.cloud_lightning_flash * 0.20]);
        }
        if self.afterburner_active || self.high_g_active {
            let intensity = if self.afterburner_active { 0.42 } else { 0.34 };
            let col = if self.high_g_active { [0.95, 0.64, 1.0, intensity] } else { [0.45, 0.92, 1.0, intensity] };
            for i in 0..20 {
                let ang = (i as f32 / 20.0) * TAU + (self.elapsed * 0.9);
                let r0 = 510.0 + ((i * 37) % 60) as f32;
                let r1 = 685.0;
                let p0 = (640.0 + ang.cos() * r0, 360.0 + ang.sin() * (r0 * 0.62));
                let p1 = (640.0 + ang.cos() * r1, 360.0 + ang.sin() * (r1 * 0.62));
                hud.line_px(p0, p1, 1.2, col);
            }
        }

        // Live 3D Cinematic Fly-Out (`CombatPhase::Outro`): clean cinema letterbox bars, crisp
        // Ace Combat victory/escape banner, and Atton's live radio callout — ZERO combat clutter!
        if self.phase == CombatPhase::Outro {
            self.draw_outro_cinema_hud(&mut hud);
            return hud;
        }
        // Smooth Cinema Fade-to-Black Curtain (`CombatPhase::FadeOut`) into Dxun movie / Hawk deck!
        if self.phase == CombatPhase::FadeOut {
            self.draw_fade_out_hud(&mut hud);
            return hud;
        }
        // Post-Engagement Debrief & Parts Bay Screen (with smooth 0.40s alpha cross-fade in!)
        if self.phase == CombatPhase::Debrief {
            self.draw_debrief_and_restock_hud(&mut hud);
            return hud;
        }
        // Tactical Pause Menu (`START` on Controller or `ESC` on Keyboard) â€” NEVER insta-crashes/exits!
        if self.paused {
            self.draw_pause_menu_hud(&mut hud);
            return hud;
        }

        let hud_green = [0.22, 0.98, 0.68, 0.88];
        let hud_cyan = [0.24, 0.90, 1.0, 0.92];
        let hud_amber = [1.0, 0.82, 0.24, 0.95];
        let hud_red = [1.0, 0.22, 0.22, 0.96];

        // --- 1. Star Wars: Jedi Starfighter x Trilogy Arcade Optical Combat Visor ---
        let fwd = self.forward();
        let right = self.right();
        let roll_ang = right.y.atan2(self.up().y);
        let pitch_deg = fwd.y.clamp(-1.0, 1.0).asin().to_degrees();
        let (cr, sr) = (roll_ang.cos(), roll_ang.sin());
        let rot_hud = |lx: f32, ly: f32| -> (f32, f32) {
            (640.0 + lx * cr - ly * sr, 360.0 + lx * sr + ly * cr)
        };
        // Subtle Star Wars holographic artificial horizon ticks (ultra-clean, never noisy!)
        for deg in (-20..=20).step_by(10) {
            let dy = (pitch_deg - deg as f32) * 4.5;
            if dy.abs() > 110.0 {
                continue;
            }
            let half_gap = if deg == 0 { 64.0 } else { 48.0 };
            let span = if deg == 0 { 104.0 } else { 68.0 };
            let col = if deg == 0 { [0.22, 0.90, 0.82, 0.44] } else { [0.22, 0.90, 0.82, 0.22] };
            hud.line_px(rot_hud(-span, dy), rot_hud(-half_gap, dy), 0.9, col);
            hud.line_px(rot_hud(half_gap, dy), rot_hud(span, dy), 0.9, col);
        }

        // Prograde (+vel) & Retrograde (-vel) 3D Velocity Vector Markers (sleek circular Star Wars pips!)
        if self.speed > 4.0 {
            let vdir = self.player_vel.normalize_or_zero();
            if let Some((vx, vy, true)) = project(self.player_pos + vdir * 260.0) {
                hud.arc_px(vx, vy, 7.0, 7.0, 0.0, TAU, 14, 1.1, [0.24, 0.96, 0.78, 0.78]);
                hud.line_px((vx - 14.0, vy), (vx - 7.0, vy), 0.95, [0.24, 0.96, 0.78, 0.78]);
                hud.line_px((vx + 7.0, vy), (vx + 14.0, vy), 0.95, [0.24, 0.96, 0.78, 0.78]);
                hud.line_px((vx, vy - 12.0), (vx, vy - 7.0), 0.95, [0.24, 0.96, 0.78, 0.78]);
                if !self.flight_assist {
                    hud.text_centered(vx, vy + 11.0, 0.96, hud_green, "PRO");
                }
            }
            if !self.flight_assist || self.fa_slip_deg > 40.0 {
                if let Some((rx, ry, true)) = project(self.player_pos - vdir * 260.0) {
                    hud.arc_px(rx, ry, 8.0, 8.0, 0.0, TAU, 14, 1.2, hud_amber);
                    hud.line_px((rx - 6.0, ry - 6.0), (rx + 6.0, ry + 6.0), 1.1, hud_amber);
                    hud.line_px((rx + 6.0, ry - 6.0), (rx - 6.0, ry + 6.0), 1.1, hud_amber);
                    hud.text_centered(rx, ry + 12.0, 1.0, hud_amber, "RETRO");
                }
            }
        }

        // Classic *Star Wars Trilogy Arcade* x *Jedi Starfighter* Circular Optical Gunsight!
        let (bx, by) = project(self.player_pos + fwd * 360.0)
            .filter(|&(_, _, ok)| ok)
            .map(|(x, y, _)| (x.clamp(120.0, 1160.0), y.clamp(80.0, 640.0)))
            .unwrap_or((640.0, 360.0));
        let sight_gold = [1.0, 0.84, 0.28, 0.88];
        let sight_teal = [0.22, 0.92, 0.86, 0.68];
        // 4 subtle curved optical ring quadrants + 4 converging crosshair needles + center pip
        for q in 0..4 {
            let qa = q as f32 * (PI * 0.5) + PI * 0.25;
            hud.arc_px(bx, by, 17.0, 17.0, qa - 0.34, qa + 0.34, 6, 1.05, sight_teal);
        }
        hud.line_px((bx - 24.0, by), (bx - 9.0, by), 1.25, sight_gold);
        hud.line_px((bx + 9.0, by), (bx + 24.0, by), 1.25, sight_gold);
        hud.line_px((bx, by - 20.0), (bx, by - 8.0), 1.15, sight_gold);
        hud.line_px((bx, by + 8.0), (bx, by + 16.0), 0.95, sight_teal);
        hud.rect(bx - 1.5, by - 1.5, 3.0, 3.0, sight_gold);

        // *Star Wars: Jedi Starfighter* Curved Left Velocity/Throttle Arc & Right G-Load/Thermal Arc!
        // Hidden cleanly when glancing far left/right in cockpit freelook so side views stay pure cinema!
        let show_center_arcs = !in_cockpit || self.cockpit_freelook.length() < 0.32;
        if show_center_arcs {
            let arc_cx = 640.0f32;
            let arc_cy = if in_cockpit { 338.0 } else { 360.0 };
            let arc_rx = 236.0f32;
            let arc_ry = if in_cockpit { 150.0 } else { 184.0 };
            let span_rad = if in_cockpit { 0.46 } else { 0.54 };
            let seg_n = 10usize;

            // Left Curved Arc: Sublight Velocity / Throttle (`angle PI - span .. PI + span`, bottom -> top!)
            hud.arc_px(arc_cx, arc_cy, arc_rx + 7.5, arc_ry + 7.5, PI - span_rad - 0.04, PI + span_rad + 0.04, 18, 0.75, [0.20, 0.86, 0.84, 0.38]);
            let thr_frac = self.throttle.clamp(0.0, 1.0);
            let thr_col = if self.afterburner_active {
                [1.0, 0.82, 0.24, 0.94]
            } else if self.high_g_active {
                [0.86, 0.46, 1.0, 0.94]
            } else {
                [0.20, 0.94, 0.82, 0.88]
            };
            let thr_lit = (thr_frac * seg_n as f32).ceil() as usize;
            for i in 0..seg_n {
                // Bottom (PI - span) up to Top (PI + span)
                let a0 = (PI - span_rad) + (2.0 * span_rad) * (i as f32 / seg_n as f32) + 0.014;
                let a1 = (PI - span_rad) + (2.0 * span_rad) * ((i + 1) as f32 / seg_n as f32) - 0.014;
                let col = if i < thr_lit { thr_col } else { [0.10, 0.24, 0.30, 0.36] };
                hud.arc_px(arc_cx, arc_cy, arc_rx, arc_ry, a0, a1, 3, if i < thr_lit { 2.4 } else { 1.4 }, col);
            }
            // Chamfered *Jedi Starfighter* Speed Readout Tab cleanly anchored left of the arc
            let spx = arc_cx - arc_rx - 86.0;
            let spy = arc_cy - 18.0;
            let sp_pts = [(spx + 7.0, spy), (spx + 70.0, spy), (spx + 76.0, spy + 18.0), (spx + 70.0, spy + 34.0), (spx + 7.0, spy + 34.0), (spx, spy + 27.0), (spx, spy + 7.0)];
            hud.poly_grad(&sp_pts, spy, spy + 34.0, [0.010, 0.044, 0.068, 0.72], [0.005, 0.020, 0.034, 0.78]);
            hud.poly_outline(&sp_pts, 0.85, [thr_col[0], thr_col[1], thr_col[2], 0.72]);
            hud.text(spx + 10.0, spy + 4.0, 0.82, [0.60, 0.92, 0.92, 0.86], if self.afterburner_active { "AB // MGLT" } else { "MGLT" });
            hud.text(spx + 10.0, spy + 14.5, 1.62, thr_col, &format!("{:03}", self.speed.round() as u32));
            if !self.flight_assist {
                hud.text(spx + 12.0, spy + 39.0, 0.96, hud_amber, "FA:OFF");
            }

            // Right Curved Arc: G-Load / Force Focus (`angle +span .. -span`, bottom -> top!)
            hud.arc_px(arc_cx, arc_cy, arc_rx + 7.5, arc_ry + 7.5, -span_rad - 0.04, span_rad + 0.04, 18, 0.75, [0.20, 0.86, 0.84, 0.38]);
            let g_frac = ((self.g_load - 1.0) / 7.5).clamp(0.08, 1.0);
            let g_col = if self.g_load > 5.5 { [1.0, 0.76, 0.22, 0.94] } else if self.high_g_active { [0.88, 0.48, 1.0, 0.94] } else { [0.22, 0.92, 0.86, 0.88] };
            let g_lit = (g_frac * seg_n as f32).ceil() as usize;
            for i in 0..seg_n {
                // Bottom (+span) up to Top (-span)
                let a0 = span_rad - (2.0 * span_rad) * (i as f32 / seg_n as f32) - 0.014;
                let a1 = span_rad - (2.0 * span_rad) * ((i + 1) as f32 / seg_n as f32) + 0.014;
                let col = if i < g_lit { g_col } else { [0.10, 0.24, 0.30, 0.36] };
                hud.arc_px(arc_cx, arc_cy, arc_rx, arc_ry, a1, a0, 3, if i < g_lit { 2.4 } else { 1.4 }, col);
            }
            // Chamfered Right G-Load / Mode Readout Tab
            let gpx = arc_cx + arc_rx + 10.0;
            let gpy = arc_cy - 18.0;
            let gp_pts = [(gpx + 6.0, gpy), (gpx + 69.0, gpy), (gpx + 76.0, gpy + 7.0), (gpx + 76.0, gpy + 27.0), (gpx + 69.0, gpy + 34.0), (gpx + 6.0, gpy + 34.0), (gpx, gpy + 18.0)];
            hud.poly_grad(&gp_pts, gpy, gpy + 34.0, [0.010, 0.044, 0.068, 0.72], [0.005, 0.020, 0.034, 0.78]);
            hud.poly_outline(&gp_pts, 0.85, [g_col[0], g_col[1], g_col[2], 0.72]);
            let g_lbl = if self.psm_active { "PSM" } else if self.high_g_active { "HIGH-G" } else { "G-LOAD" };
            hud.text(gpx + 12.0, gpy + 4.0, 0.82, [0.60, 0.92, 0.92, 0.86], g_lbl);
            hud.text(gpx + 12.0, gpy + 14.5, 1.56, g_col, &format!("{:.1}G", self.g_load));
        }

        // --- 2. Crew-Manned Swiveling Blaster Turret Optical Reticle + Curved Heat Arc + Hitmarker ---
        let (tx, ty) = project(self.turret_aim_world)
            .map(|(x, y, _)| (x.clamp(40.0, 1240.0), y.clamp(40.0, 680.0)))
            .unwrap_or((640.0, 360.0));
        let tcol = if self.turret_overheated {
            hud_red
        } else if self.turret_lead_locked {
            [0.24, 1.0, 0.56, 0.92]
        } else {
            [1.0, 0.82, 0.26, 0.74]
        };
        hud.arc_px(tx, ty, 9.5, 9.5, 0.0, TAU, 16, 1.1, tcol);
        hud.line_px((tx - 13.0, ty), (tx - 7.0, ty), 1.0, tcol);
        hud.line_px((tx + 7.0, ty), (tx + 13.0, ty), 1.0, tcol);
        hud.line_px((tx, ty - 13.0), (tx, ty - 7.0), 1.0, tcol);
        hud.line_px((tx, ty + 7.0), (tx, ty + 13.0), 1.0, tcol);
        hud.rect(tx - 1.5, ty - 1.5, 3.0, 3.0, [1.0, 0.92, 0.34, 0.95]);
        if self.turret_heat > 18.0 {
            let h_frac = (self.turret_heat / 100.0).clamp(0.0, 1.0);
            let h_col = if self.turret_overheated || self.turret_heat > 78.0 { hud_red } else { hud_amber };
            hud.arc_px(tx, ty, 14.5, 14.5, PI * 0.22, PI * 0.78, 10, 1.1, [0.10, 0.16, 0.22, 0.60]);
            hud.arc_px(tx, ty, 14.5, 14.5, PI * 0.78 - (PI * 0.56 * h_frac), PI * 0.78, 10, 1.7, h_col);
        }
        if self.gun_hit_marker > 0.05 {
            let a = self.gun_hit_marker;
            let hc = [1.0, 0.92, 0.30, a];
            hud.line_px((tx - 14.0, ty - 14.0), (tx - 6.0, ty - 6.0), 1.6, hc);
            hud.line_px((tx + 14.0, ty - 14.0), (tx + 6.0, ty - 6.0), 1.6, hc);
            hud.line_px((tx - 14.0, ty + 14.0), (tx - 6.0, ty + 6.0), 1.6, hc);
            hud.line_px((tx + 14.0, ty + 14.0), (tx + 6.0, ty + 6.0), 1.6, hc);
        }

        // --- 3. Clean Ace Combat 7/8 De-Cluttered 4-Color Tactical IFF Brackets ---
        // Primary & multi-locked targets pop vividly; unselected hostiles stay sleek & low-profile,
        // and unselected neutrals use tiny muted yellow corner ticks so big battles read effortlessly!
        let iff_hostile_green = [0.18, 1.0, 0.36, 0.92];
        let iff_hostile_muted = [0.18, 0.96, 0.36, 0.56];
        let iff_locked_red = [1.0, 0.16, 0.16, 0.98];
        let iff_neutral_yellow = [1.0, 0.88, 0.14, 0.90];
        let iff_neutral_muted = [0.96, 0.84, 0.18, 0.28];
        let iff_friendly_blue = [0.20, 0.68, 1.0, 0.72];

        // Allied Wingmen subtle BLUE Friendly ticks (no bulky full squares crowding the view)
        for wm in &self.wingmen {
            if let Some((wx, wy, true)) = project(wm.pos) {
                let hs = 6.0;
                hud.rect_outline(wx - hs, wy - hs, hs * 2.0, hs * 2.0, 1.0, [0.20, 0.68, 1.0, 0.52]);
            }
        }

        for (tid, pos, vel) in self.all_alive_targets() {
            let is_primary = self.locked_target == Some(tid);
            let iff = self.target_iff(tid);
            let multi_slot = self.multi_lock_progress.iter().position(|(t, _)| *t == tid);
            let multi_prog = multi_slot.map_or(0.0, |i| self.multi_lock_progress[i].1);
            let is_multi_active = multi_slot.is_some();
            let dist = pos.distance(self.player_pos);
            let (_, _, label, hp_frac, sh_frac) = self
                .target_pos_vel(tid)
                .unwrap_or((pos, vel, "TARGET", 1.0, 0.0));

            if let Some((sx, sy, true)) = project(pos) {
                let is_frigate_hp = matches!(tid, TargetId::FrigateHardpoint(_, _));
                let bsz: f32 = if is_primary {
                    if matches!(tid, TargetId::FrigateHull(_)) { 34.0 } else { 28.0 }
                } else if is_multi_active {
                    20.0
                } else if is_frigate_hp {
                    16.0
                } else if matches!(tid, TargetId::Subsystem(_)) {
                    18.0
                } else if iff == ShipIff::Neutral {
                    10.0
                } else {
                    14.0
                };
                // Exact 4-color IFF with clean visual hierarchy: RED locked, crisp muted GREEN unselected hostiles,
                // whisper-subtle YELLOW unselected neutrals!
                let bcol = if is_primary || (is_multi_active && multi_prog >= 0.99) {
                    iff_locked_red
                } else if is_multi_active {
                    iff_hostile_green
                } else if is_frigate_hp {
                    [0.18, 1.0, 0.36, 0.78]
                } else {
                    match iff {
                        ShipIff::Hostile => iff_hostile_muted,
                        ShipIff::Neutral => iff_neutral_muted,
                        ShipIff::Friendly => iff_friendly_blue,
                    }
                };
                let hs = bsz * 0.5;
                let arm = if is_primary { (bsz * 0.28).max(5.5) } else { (bsz * 0.30).max(3.0) };
                let thick = if is_primary { 2.2 } else if is_multi_active || is_frigate_hp { 1.3 } else { 1.0 };
                hud.rect(sx - hs, sy - hs, arm, thick, bcol);
                hud.rect(sx - hs, sy - hs, thick, arm, bcol);
                hud.rect(sx + hs - arm, sy - hs, arm, thick, bcol);
                hud.rect(sx + hs - thick, sy - hs, thick, arm, bcol);
                hud.rect(sx - hs, sy + hs - thick, arm, thick, bcol);
                hud.rect(sx - hs, sy + hs - arm, thick, arm, bcol);
                hud.rect(sx + hs - arm, sy + hs - thick, arm, thick, bcol);
                hud.rect(sx + hs - thick, sy + hs - arm, thick, arm, bcol);

                if is_primary {
                    // *Star Wars Trilogy Arcade* x *Jedi Starfighter* Rotating 4-Arc Seeker Lock Ring!
                    let lock_r = if self.lock_progress > 0.02 {
                        hs * (1.85 - self.lock_progress.clamp(0.0, 1.0) * 0.62)
                    } else {
                        hs + 5.5
                    };
                    let lock_col = if self.lock_progress >= 0.99 { iff_locked_red } else { [1.0, 0.72, 0.20, 0.94] };
                    let spin = self.elapsed * if self.lock_progress >= 0.99 { 2.8 } else { 1.4 };
                    for q in 0..4 {
                        let qa = spin + q as f32 * (PI * 0.5);
                        hud.arc_px(sx, sy, lock_r, lock_r, qa - 0.36, qa + 0.36, 5, 1.45, lock_col);
                    }
                }

                // Subtle Gold Outer Diamond around the Named ACE Pilot so you spot the boss without HUD noise!
                let is_ace_target = matches!(tid, TargetId::Fighter(fi) if self.enemies.get(fi).is_some_and(|e| e.is_named_ace));
                if is_ace_target && !is_primary {
                    let ar = hs + 4.5;
                    let gold = [1.0, 0.84, 0.20, 0.72];
                    hud.line_px((sx, sy - ar), (sx + ar, sy), 1.15, gold);
                    hud.line_px((sx + ar, sy), (sx, sy + ar), 1.15, gold);
                    hud.line_px((sx, sy + ar), (sx - ar, sy), 1.15, gold);
                    hud.line_px((sx - ar, sy), (sx, sy - ar), 1.15, gold);
                    if dist < 480.0 {
                        hud.text_centered(sx, sy - ar - 11.0, 0.92, gold, "ACE");
                    }
                }

                // Quad-Lock Cluster `M1..M4` progress indicator!
                if let Some(slot) = multi_slot {
                    let mlbl = if multi_prog >= 0.99 {
                        format!("M{} LOCK", slot + 1)
                    } else {
                        format!("M{} {}%", slot + 1, (multi_prog * 100.0).round() as u32)
                    };
                    hud.text(sx + hs + 6.0, sy - 14.0, 1.08, if multi_prog >= 0.99 { iff_locked_red } else { hud_amber }, &mlbl);
                }

                // High-Legibility *Star Wars* 3-Row Target Reticle Callout Flag:
                // Displays Callsign + Canonical Ship Class/Model + Hull/Shield Bars + Range right on the reticle!
                if is_primary {
                    let clean_lbl = label
                        .replace("[EXCHANGE ACE]", "[ACE]")
                        .replace("[DS HULL - LOCK TO DESTROY]", "[HULL]")
                        .replace("CAPT. ", "");
                    let short_lbl: String = clean_lbl.chars().take(24).collect();
                    let (ship_cls, ship_role) = self.target_class_and_role(tid);
                    let cls_line = if ship_cls.eq_ignore_ascii_case(&short_lbl) {
                        format!("ROLE: {ship_role}")
                    } else {
                        ship_cls.to_string()
                    };
                    let short_cls: String = cls_line.chars().take(28).collect();
                    let dist_str = format!("{}M", dist.round() as u32);
                    let status_str = if self.stealth_active && self.ambush_strike_ready && self.lock_progress >= 0.99 {
                        "AMBSH"
                    } else if self.shoot_cue && ((self.elapsed * 9.0) as u32).is_multiple_of(2) {
                        "FIRE"
                    } else if self.lock_progress >= 0.99 {
                        "LOCK"
                    } else if self.lock_progress > 0.02 {
                        "ACQ"
                    } else {
                        match iff {
                            ShipIff::Hostile => "TGT",
                            ShipIff::Neutral => "NEUT",
                            ShipIff::Friendly => "ALLY",
                        }
                    };
                    let tag_accent = if self.stealth_active && self.ambush_strike_ready {
                        [0.78, 0.48, 1.0, 0.98]
                    } else if self.lock_progress >= 0.99 || self.shoot_cue {
                        iff_locked_red
                    } else if is_ace_target {
                        [1.0, 0.84, 0.22, 0.96]
                    } else {
                        match iff {
                            ShipIff::Hostile => [1.0, 0.56, 0.22, 0.94],
                            ShipIff::Neutral => iff_neutral_yellow,
                            ShipIff::Friendly => iff_friendly_blue,
                        }
                    };

                    // Diagonal Star Wars callout leader stem from upper-right bracket corner to crisp scaled 3-row flag!
                    let lbl_px = hud.measure_text_px(1.12, &short_lbl);
                    let cls_px = hud.measure_text_px(1.00, &short_cls);
                    let dist_px = hud.measure_text_px(1.02, &dist_str);
                    let fw = (lbl_px + 58.0).max(cls_px + 18.0).clamp(205.0, 316.0);
                    let fh = 45.0;
                    let fx = (sx + hs + 20.0).min(1264.0 - fw);
                    let fy = (sy - hs - fh - 6.0).max(64.0);
                    hud.line_px((sx + hs + 2.0, sy - hs - 2.0), (fx, fy + fh), 1.2, [tag_accent[0], tag_accent[1], tag_accent[2], 0.78]);
                    let f_pts = [(fx + 6.0, fy), (fx + fw - 5.0, fy), (fx + fw, fy + 5.0), (fx + fw, fy + fh), (fx, fy + fh), (fx, fy + 6.0)];
                    hud.poly_grad(&f_pts, fy, fy + fh, [0.010, 0.036, 0.058, 0.86], [0.005, 0.016, 0.028, 0.92]);
                    hud.poly_outline(&f_pts, 0.95, [tag_accent[0], tag_accent[1], tag_accent[2], 0.88]);
                    // Row 1: Vivid Status Badge + Target Callsign (`1.12` scale!)
                    hud.rect(fx + 4.0, fy + 4.0, 42.0, 13.0, [tag_accent[0] * 0.44, tag_accent[1] * 0.22, tag_accent[2] * 0.18, 0.94]);
                    hud.text_centered(fx + 25.0, fy + 6.2, 0.96, [1.0, 0.96, 0.92, 1.0], status_str);
                    hud.text(fx + 50.0, fy + 5.5, 1.12, if is_ace_target { [1.0, 0.86, 0.30, 1.0] } else { [0.97, 0.95, 0.90, 1.0] }, &short_lbl);
                    // Row 2: Canonical Ship Class & Role (`1.00` scale in crisp ice-cyan!)
                    hud.text(fx + 6.0, fy + 20.0, 1.00, [0.52, 0.92, 1.0, 0.96], &short_cls);
                    // Row 3: Thick Hull & Shield bars + crisp right-aligned Distance readout!
                    let bar_w = (fw - dist_px - 18.0).max(58.0);
                    hud.rect(fx + 6.0, fy + 33.0, bar_w, 4.0, [0.08, 0.12, 0.16, 0.88]);
                    hud.rect(fx + 6.0, fy + 33.0, bar_w * hp_frac.clamp(0.0, 1.0), 4.0, iff_locked_red);
                    if sh_frac > 0.01 {
                        hud.rect(fx + 6.0, fy + 38.5, bar_w * sh_frac.clamp(0.0, 1.0), 3.0, hud_cyan);
                    }
                    hud.text(fx + fw - dist_px - 6.0, fy + 32.5, 1.02, [0.76, 0.96, 1.0, 0.98], &dist_str);

                    // Sleek Circular *Jedi Starfighter* Ballistic Gun Lead Pipper!
                    let t_hit = (dist / BOLT_SPEED_PLAYER).min(1.6);
                    if let Some((lx, ly, true)) = project(pos + vel * t_hit) {
                        hud.line_px((sx, sy), (lx, ly), 0.75, [0.24, 0.96, 0.74, 0.38]);
                        hud.arc_px(lx, ly, 7.5, 7.5, 0.0, TAU, 14, 1.25, [0.26, 1.0, 0.62, 0.92]);
                        hud.rect(lx - 1.5, ly - 1.5, 3.0, 3.0, [1.0, 0.90, 0.28, 1.0]);
                    }
                }
            } else if is_primary {
                // Off-screen primary locked target directional edge arrow (RED!)
                let cam_fwd = (self.cam_look - self.cam_pos).normalize_or_zero();
                let cam_r = cam_fwd.cross(self.cam_up).normalize_or_zero();
                let cam_u = cam_r.cross(cam_fwd).normalize_or_zero();
                let to_t = (pos - self.cam_pos).normalize_or_zero();
                let dx = to_t.dot(cam_r);
                let dy = -to_t.dot(cam_u);
                let ang = dy.atan2(dx);
                let ax = 640.0 + ang.cos() * 270.0;
                let ay = 360.0 + ang.sin() * 205.0;
                let tip = (ax + ang.cos() * 16.0, ay + ang.sin() * 16.0);
                let left_p = (ax + (ang + 2.45).cos() * 11.0, ay + (ang + 2.45).sin() * 11.0);
                let right_p = (ax + (ang - 2.45).cos() * 11.0, ay + (ang - 2.45).sin() * 11.0);
                hud.line_px(tip, left_p, 2.2, iff_locked_red);
                hud.line_px(tip, right_p, 2.2, iff_locked_red);
                hud.text_centered(ax, ay + 14.0, 1.2, iff_locked_red, &format!("TGT {}M", dist.round() as u32));
            }
        }

        // Dxun Escape Corridor HUD Waypoint (Onderon: fly toward Dxun moon to flee successfully!)
        if let Some((esc_pos, esc_rad)) = self.dxun_escape_zone {
            let esc_dist = self.player_pos.distance(esc_pos);
            let esc_col = [0.22, 0.96, 1.0, 0.94];
            if let Some((ex, ey, true)) = project(esc_pos) {
                hud.line_px((ex, ey - 15.0), (ex + 15.0, ey), 1.8, esc_col);
                hud.line_px((ex + 15.0, ey), (ex, ey + 15.0), 1.8, esc_col);
                hud.line_px((ex, ey + 15.0), (ex - 15.0, ey), 1.8, esc_col);
                hud.line_px((ex - 15.0, ey), (ex, ey - 15.0), 1.8, esc_col);
                hud.text_centered(
                    ex,
                    ey - 27.0,
                    1.15,
                    esc_col,
                    &format!("DXUN ESCAPE {}M", esc_dist.round() as u32),
                );
            } else {
                let cam_fwd = (self.cam_look - self.cam_pos).normalize_or_zero();
                let cam_r = cam_fwd.cross(self.cam_up).normalize_or_zero();
                let cam_u = cam_r.cross(cam_fwd).normalize_or_zero();
                let to_e = (esc_pos - self.cam_pos).normalize_or_zero();
                let ang = (-to_e.dot(cam_u)).atan2(to_e.dot(cam_r));
                let ax = 640.0 + ang.cos() * 310.0;
                let ay = 360.0 + ang.sin() * 225.0;
                let tip = (ax + ang.cos() * 14.0, ay + ang.sin() * 14.0);
                let lp = (ax + (ang + 2.45).cos() * 9.0, ay + (ang + 2.45).sin() * 9.0);
                let rp = (ax + (ang - 2.45).cos() * 9.0, ay + (ang - 2.45).sin() * 9.0);
                hud.line_px(tip, lp, 1.8, esc_col);
                hud.line_px(tip, rp, 1.8, esc_col);
                hud.text_centered(ax, ay + 13.0, 1.0, esc_col, &format!("DXUN {}M", esc_dist.round() as u32));
            }
            if esc_dist <= esc_rad || self.dxun_escape_progress > 0.02 {
                let pct = (self.dxun_escape_progress * 100.0).round() as u32;
                hud.rect(470.0, 520.0, 340.0, 32.0, [0.02, 0.14, 0.22, 0.90]);
                hud.rect_outline(470.0, 520.0, 340.0, 32.0, 1.8, esc_col);
                hud.rect(476.0, 540.0, 328.0 * self.dxun_escape_progress.clamp(0.0, 1.0), 7.0, esc_col);
                hud.text_centered(640.0, 525.0, 1.32, esc_col, &format!("BREAKING TO DXUN CORRIDOR... {pct}%"));
            }
        }

        // Telos Asteroid Belt 3D World Beacons (Contraband Pods, TSF Arrest Corridor & Purple Undivided Boarding Clamp!)
        if self.is_telos_ambush() {
            for pod in &self.contraband_pods {
                if !pod.collected && let Some((px, py, true)) = project(pod.pos) {
                    let g = [1.0, 0.80, 0.20, 0.96];
                    hud.rect_outline(px - 8.0, py - 8.0, 16.0, 16.0, 1.5, g);
                    hud.text_centered(px, py - 20.0, 1.0, g, "CONTRABAND");
                }
            }
            if self.ambush_phase == AmbushPhase::EscortToTelos
                && let Some((arr_pos, _)) = self.telos_arrest_zone
            {
                let d = self.player_pos.distance(arr_pos).round() as u32;
                let c = [0.24, 0.96, 1.0, 0.96];
                if let Some((ax, ay, true)) = project(arr_pos) {
                    hud.rect_outline(ax - 16.0, ay - 16.0, 32.0, 32.0, 2.0, c);
                    hud.text_centered(ax, ay - 30.0, 1.18, c, &format!("TELOS TSF ARREST {d}M"));
                }
                let pct = (self.escort_progress * 100.0).round() as u32;
                hud.rect(445.0, 520.0, 390.0, 34.0, [0.02, 0.12, 0.20, 0.90]);
                hud.rect_outline(445.0, 520.0, 390.0, 34.0, 1.8, c);
                hud.rect(451.0, 542.0, 378.0 * self.escort_progress.clamp(0.0, 1.0), 7.0, c);
                hud.text_centered(640.0, 526.0, 1.26, c, &format!("ESCORTING DISARMED FRIGATES TO TELOS... {pct}%"));
            }
            if self.can_trigger_undivided_board()
                && let Some(dock_pt) = self.telos_cockpit_dock_pos()
            {
                let d = self.player_pos.distance(dock_pt).round() as u32;
                let purp = [0.78, 0.44, 1.0, 0.98];
                if let Some((bx, by, true)) = project(dock_pt + Vec3::Y * 14.0) {
                    hud.line_px((bx, by - 14.0), (bx + 14.0, by), 2.2, purp);
                    hud.line_px((bx + 14.0, by), (bx, by + 14.0), 2.2, purp);
                    hud.line_px((bx, by + 14.0), (bx - 14.0, by), 2.2, purp);
                    hud.line_px((bx - 14.0, by), (bx, by - 14.0), 2.2, purp);
                    hud.text_centered(bx, by - 26.0, 1.16, purp, &format!("COCKPIT UMBILICAL DOCK {d}M"));
                }
                if self.boarding_lock_progress > 0.02 {
                    let pct = (self.boarding_lock_progress * 100.0).round() as u32;
                    hud.rect(420.0, 562.0, 440.0, 32.0, [0.10, 0.04, 0.18, 0.92]);
                    hud.rect_outline(420.0, 562.0, 440.0, 32.0, 1.8, purp);
                    hud.rect(426.0, 582.0, 428.0 * self.boarding_lock_progress.clamp(0.0, 1.0), 7.0, purp);
                    hud.text_centered(640.0, 567.0, 1.22, purp, &format!("EXTENDING FLEXIBLE UMBILICAL TO COCKPIT... {pct}%"));
                }
            }
            // Live Tactical Choice Prompt Bar cleanly positioned above the 3D cockpit dash (or bottom center in Chase)!
            if self.can_trigger_light_flee() || self.can_trigger_undivided_board() {
                let mut opts = Vec::new();
                if self.can_trigger_light_flee() {
                    opts.push("[J / START+RB] LIGHT: FLEE");
                }
                if self.can_trigger_undivided_board() {
                    opts.push("[K / START+LB / CONE] EXTEND FLEXIBLE UMBILICAL -> IRON LEDGER COCKPIT");
                }
                let prompt = opts.join("  |  ");
                let py = if in_cockpit { 482.0 } else { 672.0 };
                let px = if in_cockpit { 224.0 } else { 180.0 };
                draw_kotor_panel(&mut hud, px, py, 840.0, 30.0, [0.72, 0.44, 1.0, 0.92]);
                hud.text_centered(px + 420.0, py + 9.0, 1.02, [0.94, 0.90, 1.0, 1.0], &prompt);
            }
        }

        // World Beacons & Live Progress Bars for Missions 3-9!
        for pod in &self.mission_obj.cargo_pods {
            if !pod.collected && let Some((px, py, true)) = project(pod.pos) {
                let c = [pod.color[0], pod.color[1], pod.color[2], 0.96];
                hud.rect_outline(px - 9.0, py - 9.0, 18.0, 18.0, 1.6, c);
                hud.text_centered(px, py - 22.0, 1.0, c, pod.label);
            }
        }
        for b in &self.mission_obj.salvage_barges {
            if !b.destroyed && !b.jumped_safe {
                let c = [0.24, 0.94, 1.0, 0.96];
                let d = self.player_pos.distance(b.pos).round() as u32;
                if let Some((bx, by, true)) = project(b.pos + Vec3::Y * 24.0) {
                    hud.rect_outline(bx - 12.0, by - 12.0, 24.0, 24.0, 1.6, c);
                    hud.text_centered(bx, by - 25.0, 1.02, c, &format!("{} [TAG <=115M] {}M", b.name, d));
                }
                if b.tag_progress > 0.02 {
                    let pct = (b.tag_progress * 100.0).round() as u32;
                    hud.rect(445.0, 520.0, 390.0, 32.0, [0.02, 0.12, 0.20, 0.90]);
                    hud.rect_outline(445.0, 520.0, 390.0, 32.0, 1.8, c);
                    hud.rect(451.0, 540.0, 378.0 * b.tag_progress.clamp(0.0, 1.0), 7.0, c);
                    hud.text_centered(640.0, 525.0, 1.20, c, &format!("LOCKING TELOS JUMP BEACON ({})... {pct}%", b.name));
                }
            }
        }
        if self.mission == StarfighterMission::NarShaddaaConvoy {
            for s in &self.mission_obj.scan_targets {
                if !s.scanned && s.scan_progress > 0.02 {
                    let pct = (s.scan_progress * 100.0).round() as u32;
                    let c = [0.24, 0.98, 0.86, 0.96];
                    hud.rect(445.0, 520.0, 390.0, 32.0, [0.02, 0.14, 0.18, 0.90]);
                    hud.rect_outline(445.0, 520.0, 390.0, 32.0, 1.8, c);
                    hud.rect(451.0, 540.0, 378.0 * s.scan_progress.clamp(0.0, 1.0), 7.0, c);
                    hud.text_centered(640.0, 525.0, 1.20, c, &format!("SLICING TRANSPONDER ID... {pct}%"));
                }
            }
        }
        if let Some((ex_pos, _)) = self.mission_obj.extraction_ring {
            let d = self.player_pos.distance(ex_pos).round() as u32;
            let g = [1.0, 0.84, 0.22, 0.98];
            if let Some((ex, ey, true)) = project(ex_pos) {
                hud.rect_outline(ex - 16.0, ey - 16.0, 32.0, 32.0, 2.0, g);
                hud.text_centered(ex, ey - 28.0, 1.15, g, &format!("HYPERSPACE EXTRACTION {d}M"));
            }
            if self.mission_obj.extraction_progress > 0.02 {
                let pct = (self.mission_obj.extraction_progress * 100.0).round() as u32;
                hud.rect(445.0, 520.0, 390.0, 32.0, [0.14, 0.10, 0.02, 0.90]);
                hud.rect_outline(445.0, 520.0, 390.0, 32.0, 1.8, g);
                hud.rect(451.0, 540.0, 378.0 * self.mission_obj.extraction_progress.clamp(0.0, 1.0), 7.0, g);
                hud.text_centered(640.0, 525.0, 1.20, g, &format!("ENGAGING EXTRACTION JUMP... {pct}%"));
            }
        }
        if self.can_trigger_optional_board()
            && let Some(dpos) = self.optional_board_dock_pos()
        {
            let fname = self.mission_obj.optional_board_frigate_name.unwrap_or("FREIGHTER");
            let d = self.player_pos.distance(dpos).round() as u32;
            let purp = [0.78, 0.44, 1.0, 0.98];
            if let Some((bx, by, true)) = project(dpos + Vec3::Y * 14.0) {
                hud.text_centered(bx, by - 24.0, 1.12, purp, &format!("UMBILICAL BREACH {fname} {d}M"));
            }
            let py = if in_cockpit { 482.0 } else { 672.0 };
            draw_kotor_panel(&mut hud, 290.0, py, 700.0, 30.0, purp);
            hud.text_centered(640.0, py + 9.0, 1.05, [0.94, 0.90, 1.0, 1.0], &format!("[K / RING] EXTEND FLEXIBLE UMBILICAL -> BOARD {fname}"));
        }

        // Incoming Hostile Missile Directional Warning Chevron (so player knows WHICH WAY to pitch-break!)
        if let Some(im) = self
            .missiles
            .iter()
            .filter(|m| !m.from_player && m.target_player && !m.decoyed)
            .min_by(|a, b| a.pos.distance(self.player_pos).total_cmp(&b.pos.distance(self.player_pos)))
        {
            let mdist = im.pos.distance(self.player_pos);
            let cam_fwd = (self.cam_look - self.cam_pos).normalize_or_zero();
            let cam_r = cam_fwd.cross(self.cam_up).normalize_or_zero();
            let cam_u = cam_r.cross(cam_fwd).normalize_or_zero();
            let to_m = (im.pos - self.cam_pos).normalize_or_zero();
            let ang = (-to_m.dot(cam_u)).atan2(to_m.dot(cam_r));
            let ax = 640.0 + ang.cos() * 225.0;
            let ay = 360.0 + ang.sin() * 165.0;
            let tip = (ax + ang.cos() * 18.0, ay + ang.sin() * 18.0);
            let lp = (ax + (ang + 2.4).cos() * 12.0, ay + (ang + 2.4).sin() * 12.0);
            let rp = (ax + (ang - 2.4).cos() * 12.0, ay + (ang - 2.4).sin() * 12.0);
            hud.line_px(tip, lp, 2.4, iff_locked_red);
            hud.line_px(tip, rp, 2.4, iff_locked_red);
            hud.text_centered(ax, ay + 15.0, 1.25, iff_locked_red, &format!("MSL {}M", mdist.round() as u32));
        }

        // --- 4. Authentic Star Wars HoloNet / KOTOR II Chamfered Top Crew Comms Ribbon ---
        if let Some(ref r) = self.radio {
            draw_kotor_top_dialogue(&mut hud, r.speaker, &r.text, r.color, 1.0, self.elapsed);
        }

        // KOTOR II / *Jedi Starfighter* Chamfered Tactical Objectives Datapad (top-left!)
        let kotor_teal = [0.18, 0.84, 0.78, 0.90];
        let kotor_ice = [0.72, 0.94, 0.98, 0.96];
        let kotor_gold = [0.98, 0.82, 0.32, 0.96];
        let has_cap_pct = self.mission != StarfighterMission::OnderonBlockade
            && !self.is_telos_ambush()
            && !self.capital.destroyed;
        if self.is_telos_ambush() {
            draw_kotor_header_panel(&mut hud, 18.0, 62.0, 304.0, 122.0, kotor_teal, "TSF TELOS AMBUSH", kotor_gold, 11);
            let flee_tag = if self.convoy_morale_broken { " [FLEEING]" } else { "" };
            hud.text(
                30.0,
                91.0,
                1.04,
                kotor_ice,
                &format!("ESCORTS {:02}{flee_tag}  //  FLED {}", self.alive_hostile_fighters_count(), self.fighters_fled),
            );
            // Visual Frigate Weapon-Hardpoint Pips + Mini Hull Bars!
            for (fi, f) in self.supply_frigates.iter().enumerate() {
                let y = 109.0 + fi as f32 * 22.0;
                let short = if fi == 0 { "IRON LEDGER" } else { "VELVET TARIFF" };
                let name_col = if f.destroyed { iff_locked_red } else if f.disarmed { kotor_teal } else { kotor_gold };
                hud.text(30.0, y + 1.0, 0.96, name_col, short);
                if f.destroyed {
                    hud.text(142.0, y + 1.0, 0.94, iff_locked_red, "DESTROYED [DS]");
                } else {
                    // 4 physical weapon-turret pips (`amber` armed -> dark slot stripped!)
                    let alive_hp = f.alive_hardpoints();
                    for pi in 0..4 {
                        let px = 142.0 + pi as f32 * 11.0;
                        let pcol = if pi < alive_hp { kotor_gold } else { [0.12, 0.24, 0.28, 0.50] };
                        hud.rect(px, y + 1.5, 7.5, 6.5, pcol);
                    }
                    if f.disarmed {
                        hud.text(192.0, y + 1.0, 0.92, kotor_teal, "DISARMED");
                    } else {
                        // Sleek mini Hull Integrity gauge beside the weapon pips
                        let hf = (f.hull / f.max_hull.max(1.0)).clamp(0.0, 1.0);
                        hud.rect(192.0, y + 2.5, 66.0, 5.0, [0.06, 0.14, 0.18, 0.78]);
                        hud.rect(192.0, y + 2.5, 66.0 * hf, 5.0, [0.22, 0.90, 0.72, 0.92]);
                        hud.text(264.0, y + 1.0, 0.88, kotor_ice, &format!("{}%", (hf * 100.0).round() as u32));
                    }
                }
            }
            hud.line_px((28.0, 155.0), (310.0, 155.0), 0.7, [0.18, 0.80, 0.74, 0.36]);
            let mode_hint = if self.can_trigger_undivided_board() {
                "EXTEND UMBILICAL -> IRON LEDGER COCKPIT"
            } else if self.ambush_phase == AmbushPhase::EscortToTelos {
                "ESCORT DISARMED SHIPS OR CLEAR SCUTTLE"
            } else if !self.mission_obj.umbilical_installed {
                "NO UMBILICAL: ESCORT / FLEE / PLUNDER"
            } else if !self.contraband_pods.is_empty() {
                "DARK: DESTROY ALL & SCOOP PODS"
            } else {
                "STRIP TURRETS -> BOARD COCKPIT [K]"
            };
            hud.text(30.0, 162.0, 0.92, [0.76, 0.92, 0.96, 0.92], mode_hint);
        } else {
            let show_waves = self.total_waves > 1;
            let show_boss = self.total_boss_phases > 1;
            let (obj_line1, obj_line2) = self.mission_hud_objective_lines();
            let mut tally_h = 84.0;
            if show_waves { tally_h += 18.0; }
            if show_boss { tally_h += 18.0; }
            if has_cap_pct { tally_h += 20.0; }
            if !obj_line1.is_empty() { tally_h += 18.0; }
            if !obj_line2.is_empty() { tally_h += 18.0; }
            draw_kotor_header_panel(&mut hud, 18.0, 62.0, 314.0, tally_h, kotor_teal, self.objective_kind().hud_title(), kotor_gold, 5);
            let mut ty = 90.0;
            if show_boss {
                let p_lbl = if self.capital_phase_locked() {
                    format!("BOSS PHASE {}/{}  [SHLD LOCK]", self.boss_phase, self.total_boss_phases)
                } else {
                    format!("BOSS PHASE {}/{}", self.boss_phase, self.total_boss_phases)
                };
                hud.text(30.0, ty, 1.06, [1.0, 0.54, 0.26, 0.98], &p_lbl);
                ty += 18.0;
            }
            if show_waves {
                hud.text(30.0, ty, 1.08, kotor_gold, &format!("WAVE       {}/{}", self.wave_index, self.total_waves));
                ty += 18.0;
            }
            hud.text(30.0, ty, 1.12, kotor_ice, &format!("HOSTILES   {:02}   //   {:05}", self.alive_hostile_fighters_count(), self.score));
            ty += 19.0;
            if has_cap_pct {
                let hf = (self.capital.hull / self.capital.max_hull.max(1.0)).clamp(0.0, 1.0);
                let w_col = if self.capital_phase_locked() { kotor_teal } else { iff_locked_red };
                hud.text(30.0, ty, 1.00, kotor_ice, "WARSHIP");
                hud.rect(104.0, ty + 2.0, 150.0, 6.5, [0.06, 0.14, 0.18, 0.82]);
                hud.rect(104.0, ty + 2.0, 150.0 * hf, 6.5, w_col);
                hud.text(260.0, ty, 0.98, kotor_gold, &format!("{}%", (hf * 100.0).round() as u32));
                ty += 20.0;
            }
            if !obj_line1.is_empty() {
                hud.text(30.0, ty, 0.94, kotor_gold, &obj_line1);
                ty += 18.0;
            }
            if !obj_line2.is_empty() {
                hud.text(30.0, ty, 0.92, [0.52, 0.96, 1.0, 0.96], &obj_line2);
                ty += 18.0;
            }
            // Live Stealth / Sensor Status row
            let (st_lbl, st_col) = if self.stealth_active {
                ("STEALTH ON [R] // SHLD:0", [0.76, 0.50, 1.0, 0.98])
            } else if !self.player_detected {
                ("UNDETECTED  [R/DN] CLOAK", [0.34, 0.96, 0.86, 0.96])
            } else if self.can_engage_stealth() {
                ("OUT OF RANGE [R] RE-CLOAK", [0.44, 0.88, 1.0, 0.94])
            } else {
                ("SENSORS: DETECTED", [1.0, 0.54, 0.24, 0.94])
            };
            hud.text(30.0, ty + 1.0, 0.96, st_col, st_lbl);
        }

        // Top-Right High-Legibility KOTOR II `TARGET ID` Datapad (always clearly shows WHAT ship class you're locked onto!)
        if (!in_cockpit || self.cockpit_freelook.length() < 0.30)
            && let Some(tid) = self.locked_target
            && let Some((tpos, tvel, tlbl, thp, tsh)) = self.target_pos_vel(tid)
        {
            let iff = self.target_iff(tid);
            let is_ace = matches!(tid, TargetId::Fighter(fi) if self.enemies.get(fi).is_some_and(|e| e.is_named_ace));
            let (ship_cls, ship_role) = self.target_class_and_role(tid);
            let dist = tpos.distance(self.player_pos);
            let to_t = (tpos - self.player_pos).normalize_or_zero();
            let close_mps = (self.player_vel - tvel).dot(to_t).round() as i32;
            let accent = if is_ace {
                kotor_gold
            } else {
                match iff {
                    ShipIff::Hostile => iff_locked_red,
                    ShipIff::Neutral => iff_neutral_yellow,
                    ShipIff::Friendly => iff_friendly_blue,
                }
            };
            let iff_tag = if is_ace {
                "ACE BOSS"
            } else {
                match iff {
                    ShipIff::Hostile => "HOSTILE",
                    ShipIff::Neutral => "NEUTRAL [DS]",
                    ShipIff::Friendly => "FRIENDLY",
                }
            };
            let px = 950.0;
            let py = 62.0;
            draw_kotor_header_panel(&mut hud, px, py, 312.0, 114.0, accent, &format!("TARGET ID // {iff_tag}"), accent, 7);
            let clean_name = tlbl
                .replace("[EXCHANGE ACE]", "[ACE]")
                .replace("[DS HULL - LOCK TO DESTROY]", "[HULL]");
            let short_name: String = clean_name.chars().take(25).collect();
            hud.text(px + 12.0, py + 29.0, 1.18, if is_ace { kotor_gold } else { [0.98, 0.96, 0.92, 1.0] }, &short_name);
            hud.text(px + 12.0, py + 48.0, 1.04, [0.48, 0.94, 1.0, 0.98], &format!("CLASS: {ship_cls}"));
            hud.text(
                px + 12.0,
                py + 65.0,
                0.98,
                kotor_ice,
                &format!("ROLE: {ship_role}   |   RNG {}M ({close_mps:+} M/S)", dist.round() as u32),
            );
            // Crisp labeled Hull & Shield percentage bars
            hud.text(px + 12.0, py + 83.0, 0.94, [1.0, 0.56, 0.52, 0.96], "HULL");
            hud.rect(px + 60.0, py + 85.0, 192.0, 6.5, [0.08, 0.12, 0.16, 0.86]);
            hud.rect(px + 60.0, py + 85.0, 192.0 * thp.clamp(0.0, 1.0), 6.5, iff_locked_red);
            hud.text(px + 260.0, py + 83.0, 0.94, kotor_ice, &format!("{}%", (thp * 100.0).round() as u32));

            hud.text(px + 12.0, py + 97.0, 0.94, [0.42, 0.90, 1.0, 0.96], "SHLD");
            hud.rect(px + 60.0, py + 99.0, 192.0, 6.0, [0.08, 0.12, 0.16, 0.86]);
            hud.rect(px + 60.0, py + 99.0, 192.0 * tsh.clamp(0.0, 1.0), 6.0, hud_cyan);
            hud.text(px + 260.0, py + 97.0, 0.94, kotor_ice, &format!("{}%", (tsh * 100.0).round() as u32));
        }

        // Essential high-stakes flight alerts (positioned cleanly below top HoloNet comm ribbon!)
        let mut alert_y = 62.0;
        if self.incoming_missile_alert && ((self.elapsed * 11.0) as u32).is_multiple_of(2) {
            draw_kotor_panel(&mut hud, 444.0, alert_y, 392.0, 26.0, iff_locked_red);
            hud.text_centered(640.0, alert_y + 8.0, 1.24, [1.0, 0.92, 0.92, 1.0], "MISSILE ALERT! [BREAK HIGH-G / L3+R3]");
            alert_y += 32.0;
        } else if self.incoming_lock_warning_s > 0.0 {
            draw_kotor_panel(&mut hud, 470.0, alert_y, 340.0, 24.0, kotor_gold);
            hud.text_centered(640.0, alert_y + 7.0, 1.14, [1.0, 0.94, 0.72, 1.0], "HOSTILE MISSILE LOCK -- PREPARE TO EVADE!");
            alert_y += 28.0;
        } else if self.stealth_active {
            let st_col = [0.76, 0.48, 1.0, 0.96];
            draw_kotor_panel(&mut hud, 412.0, alert_y, 456.0, 26.0, st_col);
            let txt = if self.ambush_strike_ready {
                "STEALTH BAFFLES ACTIVE  //  +45% AMBUSH READY  //  SHLD: 0"
            } else {
                "STEALTH BAFFLES ACTIVE  //  SHIELDS OFFLINE  //  HEAT 2.3X"
            };
            hud.text_centered(640.0, alert_y + 8.0, 1.02, [0.94, 0.88, 1.0, 1.0], txt);
            alert_y += 30.0;
            if self.detection_meter > 0.04 {
                let pct = (self.detection_meter * 100.0).round() as u32;
                let bar_c = if pct > 65 { iff_locked_red } else { kotor_gold };
                hud.rect(520.0, alert_y, 240.0, 14.0, [0.04, 0.08, 0.14, 0.86]);
                hud.rect(522.0, alert_y + 2.0, 236.0 * self.detection_meter.clamp(0.0, 1.0), 10.0, bar_c);
                hud.text_centered(640.0, alert_y + 3.0, 0.92, [1.0, 0.96, 0.92, 1.0], &format!("SENSOR EXPOSURE {pct}%"));
                alert_y += 18.0;
            }
        } else if self.ace_loot_banner.is_some() {
            hud.text_centered(640.0, alert_y + 4.0, 1.38, kotor_gold, "ACE DOWN!");
            alert_y += 26.0;
        }
        if self.mission_obj.beam_charging || self.mission_obj.beam_firing {
            draw_kotor_panel(&mut hud, 360.0, alert_y, 560.0, 26.0, iff_locked_red);
            let btxt = if self.mission_obj.beam_charging {
                "WARNING: AXIAL PROTON BEAM CHARGING -- BREAK VECTOR!"
            } else {
                "AXIAL PROTON BEAM ACTIVE -- EVADE BEAM CYLINDER!"
            };
            hud.text_centered(640.0, alert_y + 8.0, 1.18, [1.0, 0.92, 0.92, 1.0], btxt);
            alert_y += 30.0;
        } else if self.mission_obj.stasis_drag_timer > 0.0 {
            draw_kotor_panel(&mut hud, 380.0, alert_y, 520.0, 26.0, [0.24, 1.0, 0.56, 0.96]);
            hud.text_centered(640.0, alert_y + 8.0, 1.14, [0.92, 1.0, 0.94, 1.0], "STASIS WEB DRAG (45% SPD) -- POP FLARES [C] OR REFLEX [1]!");
            alert_y += 30.0;
        }
        if self.in_cloud_cover {
            hud.text_centered(640.0, alert_y + 2.0, 1.12, kotor_teal, "ION CLOUD");
        } else if self.reflex_timer > 0.0 {
            hud.text_centered(640.0, alert_y + 2.0, 1.12, kotor_teal, "FORCE PRECOGNITION");
        }

        if in_cockpit {
            // --- 5-6 (COCKPIT MODE): CHAMFERED STAR WARS DIEGETIC CONSOLE TAGS + JEDI STARFIGHTER MINI STATUS CARD! ---
            let cockpit_xf = self.cockpit_world_xf();
            let p_mfd = |v: Vec3| project(cockpit_xf.transform_point3(v));
            let draw_holo_tag = |hud: &mut Hud2D, cx: f32, cy: f32, min_w: f32, accent: [f32; 4], top: &str, top_col: [f32; 4], bot: &str, bot_col: [f32; 4]| {
                let w = min_w
                    .max(hud.measure_text_px(0.88, top) + 22.0)
                    .max(hud.measure_text_px(0.82, bot) + 22.0);
                let x = cx - w * 0.5;
                let y = cy - 23.0;
                let h = 25.0;
                let pts = [(x + 6.0, y), (x + w - 6.0, y), (x + w, y + 6.0), (x + w, y + h), (x, y + h), (x, y + 6.0)];
                hud.poly_grad(&pts, y, y + h, [0.010, 0.036, 0.056, 0.80], [0.005, 0.016, 0.028, 0.86]);
                hud.poly_outline(&pts, 0.75, [accent[0], accent[1], accent[2], 0.65]);
                hud.line_px((x + 6.0, y + h), (x + w - 6.0, y + h), 1.35, [accent[0], accent[1], accent[2], 0.88]);
                hud.text_centered(cx, y + 3.5, 0.88, top_col, top);
                hud.text_centered(cx, y + 14.5, 0.82, bot_col, bot);
            };
            let draw_holo_pill = |hud: &mut Hud2D, cx: f32, cy: f32, min_w: f32, accent: [f32; 4], lbl: &str, col: [f32; 4]| {
                let w = min_w.max(hud.measure_text_px(0.84, lbl) + 20.0);
                let x = cx - w * 0.5;
                let y = cy - 5.0;
                let h = 15.0;
                let pts = [(x + 5.0, y), (x + w - 5.0, y), (x + w, y + 5.0), (x + w - 5.0, y + h), (x + 5.0, y + h), (x, y + 5.0)];
                hud.poly_grad(&pts, y, y + h, [0.010, 0.036, 0.056, 0.80], [0.005, 0.018, 0.030, 0.86]);
                hud.poly_outline(&pts, 0.75, [accent[0], accent[1], accent[2], 0.70]);
                hud.text_centered(cx, y + 4.0, 0.84, col, lbl);
            };

            // 1. Port OT Targeting Computer Header (chamfered Star Wars tag above beveled CRT visor at x=-0.92!)
            if let Some((tx, ty, true)) = p_mfd(Vec3::new(-0.92, -0.262, -0.960))
                && tx > 60.0 && tx < 1220.0 && ty > 80.0 && ty < 680.0
            {
                if let Some(tid) = self.locked_target
                    && let Some((tpos, _, tlbl, _, _)) = self.target_pos_vel(tid)
                {
                    let d = tpos.distance(self.player_pos).round() as u32;
                    let (ship_cls, _) = self.target_class_and_role(tid);
                    let clean_t = tlbl.replace("[EXCHANGE ACE]", "[ACE]").replace("CAPT. ", "");
                    let short: String = clean_t.chars().take(20).collect();
                    let short_c: String = ship_cls.chars().take(26).collect();
                    let col = if self.lock_progress >= 0.99 { iff_locked_red } else { kotor_gold };
                    draw_holo_tag(
                        &mut hud,
                        tx,
                        ty - 4.0,
                        198.0,
                        kotor_gold,
                        &format!("TGT {short}"),
                        col,
                        &format!("{short_c} // {d}M"),
                        [0.52, 0.94, 1.0, 0.96],
                    );
                } else {
                    draw_holo_tag(
                        &mut hud,
                        tx,
                        ty - 4.0,
                        148.0,
                        kotor_gold,
                        "TARGET COMPUTER",
                        kotor_gold,
                        "STANDBY  [T] LOCK",
                        [0.96, 0.72, 0.28, 0.92],
                    );
                }
            }
            // 2. Center Star Wars x Elite: Dangerous 3D X-Y-Z Sensor Disc Caption (left pilot seat x=-0.55!)
            if let Some((hx, hy, true)) = p_mfd(Vec3::new(-0.55, -0.398, -0.916))
                && hx > 80.0 && hx < 1200.0 && hy > 80.0 && hy < 705.0
            {
                draw_holo_pill(
                    &mut hud,
                    hx,
                    hy,
                    140.0,
                    kotor_teal,
                    &format!("3D RADAR {}M [M]", self.radar_zoom.range_m().round() as u32),
                    kotor_ice,
                );
            }
            // 3. Inboard 3D Planet & Moon(s) System Map Caption (`x = -0.11`!)
            if let Some((sx, sy, true)) = p_mfd(Vec3::new(-0.11, -0.398, -0.840))
                && sx > 80.0 && sx < 1200.0 && sy > 80.0 && sy < 705.0
            {
                let sys_lbl = match self.mission {
                    StarfighterMission::TelosExchangeAmbush | StarfighterMission::RepublicConvoyEscort => "SYS // TELOS IV + BELT",
                    StarfighterMission::OnderonBlockade => "SYS // ONDERON + DXUN",
                    StarfighterMission::DxunMandalorianRaid => "SYS // DXUN + ONDERON",
                    StarfighterMission::PeragusDebris => "SYS // PERAGUS II + BELT",
                    StarfighterMission::NarShaddaaConvoy | StarfighterMission::ExchangeShadowFleet => "SYS // NAL HUTTA + MOON",
                    StarfighterMission::NalHuttaYachtHeist => "SYS // NAL HUTTA SYS",
                    StarfighterMission::UnknownRegionsVanguard => "SYS // MALACHOR V SYS",
                };
                draw_holo_pill(&mut hud, sx, sy, 158.0, kotor_teal, sys_lbl, kotor_teal);
            }
            // Sleek *Jedi Starfighter* Bottom-Right Ship-Status Mini-Datapad with Wireframe Shield Halo!
            if self.cockpit_freelook.length() < 0.25 {
                let sh_f = (self.shield / self.max_shield.max(1.0)).clamp(0.0, 1.0);
                let hu_f = (self.hull / self.max_hull.max(1.0)).clamp(0.0, 1.0);
                let fo_f = (self.force / 100.0).clamp(0.0, 1.0);
                let (ord_short, ord_cnt) = match self.active_ordnance {
                    OrdnanceKind::Concussion => ("CM-3", self.loadout.concussion),
                    OrdnanceKind::ProtonTorpedo => ("TORP", self.loadout.proton_torps),
                    OrdnanceKind::ClusterConcussion => ("CLST", self.loadout.cluster_pods),
                    OrdnanceKind::Qaam => ("QAAM", self.loadout.qaam_missiles),
                    OrdnanceKind::IonPulse => ("ION", self.loadout.ion_bursts),
                };
                draw_kotor_panel(&mut hud, 982.0, 616.0, 280.0, 88.0, kotor_teal);
                // Live *Jedi Starfighter* miniature Ebon Hawk silhouette + 4 independent directional shield arcs!
                draw_ebon_hawk_shield_wireframe(
                    &mut hud,
                    1024.0,
                    658.0,
                    25.0,
                    self.shield_quad_fracs(),
                    self.shield_quad_flash,
                    hu_f,
                );
                // Active Ordnance & Flare Pill
                hud.text(1066.0, 626.0, 1.02, kotor_gold, &format!("{ord_short} [{ord_cnt:02}]  FLR:{:02}", self.loadout.flares));
                hud.text(1214.0, 626.0, 0.88, if self.flight_assist { kotor_teal } else { kotor_gold }, if self.flight_assist { "FA:ON" } else { "FA:OFF" });
                // Compact segmented SHLD / HULL / FRCE bars
                for &(lbl, frac, col, by) in &[
                    ("SHLD", sh_f, [0.24, 0.82, 1.0, 0.94], 644.0f32),
                    ("HULL", hu_f, [0.22, 0.92, 0.72, 0.94], 658.0f32),
                    ("FRCE", fo_f, [0.64, 0.48, 1.0, 0.94], 672.0f32),
                ] {
                    hud.text(1066.0, by, 0.86, kotor_ice, lbl);
                    let filled = (frac * 10.0).ceil() as usize;
                    for si in 0..10 {
                        let c = if si < filled { col } else { [0.08, 0.16, 0.22, 0.62] };
                        hud.rect(1108.0 + si as f32 * 14.0, by + 1.0, 11.0, 5.0, c);
                    }
                }
                hud.text(1066.0, 688.0, 0.78, [0.58, 0.86, 0.90, 0.84], "[B] BAL SHLD  //  [ ] LOOK");
            }
        } else {
            // --- 5. Bottom-Left Star Wars x Elite: Dangerous 3D X-Y-Z Radar with Optical Calipers ---
            self.draw_tactical_radar(&mut hud);

            // --- 6. Full *Jedi Starfighter* x KOTOR II Tactical Systems, Shield Wireframe & Ordnance Console ---
            let (active_lbl, active_cnt) = match self.active_ordnance {
                OrdnanceKind::Concussion => ("CM-3 CONCUSSION", self.loadout.concussion),
                OrdnanceKind::ProtonTorpedo => ("SPW1 PROTON TORP", self.loadout.proton_torps),
                OrdnanceKind::ClusterConcussion => ("SPW2 4X CLUSTER", self.loadout.cluster_pods),
                OrdnanceKind::Qaam => ("SPW3 QAAM SEEKER", self.loadout.qaam_missiles),
                OrdnanceKind::IonPulse => ("SPW4 ION PULSE", self.loadout.ion_bursts),
            };
            draw_kotor_header_panel(
                &mut hud,
                918.0,
                536.0,
                344.0,
                168.0,
                kotor_teal,
                &format!("{active_lbl}  [{active_cnt:02}]"),
                kotor_gold,
                19,
            );

            // Left sub-bay: Live *Jedi Starfighter* overhead Ebon Hawk wireframe + 4 independent directional shield arcs!
            let sh_f = (self.shield / self.max_shield.max(1.0)).clamp(0.0, 1.0);
            let hu_f = (self.hull / self.max_hull.max(1.0)).clamp(0.0, 1.0);
            let fo_f = (self.force / 100.0).clamp(0.0, 1.0);
            draw_ebon_hawk_shield_wireframe(
                &mut hud,
                968.0,
                604.0,
                31.0,
                self.shield_quad_fracs(),
                self.shield_quad_flash,
                hu_f,
            );
            hud.text_centered(
                968.0,
                651.0,
                0.80,
                kotor_ice,
                if self.flight_assist { "[B] BAL  FA:ON" } else { "[B] BAL  FA:OFF" },
            );

            // Dual Concussion Tube Ready Chevrons + Compact Reserve Ammo
            for ti in 0..2 {
                let ready = 1.0 - (self.concussion_tube_cd[ti] / 2.4).clamp(0.0, 1.0);
                let bx = 1022.0 + (ti as f32) * 38.0;
                hud.rect(bx, 567.0, 32.0, 4.5, [0.06, 0.14, 0.19, 0.85]);
                hud.rect(bx, 567.0, 32.0 * ready, 4.5, if ready >= 0.99 { kotor_teal } else { kotor_gold });
            }
            hud.text(
                1104.0,
                565.0,
                0.94,
                kotor_ice,
                &format!("M{:02} T{:02} C{:02} F{:02}", self.loadout.concussion, self.loadout.proton_torps, self.loadout.cluster_pods, self.loadout.flares),
            );

            // KOTOR II Segmented Vitality (HULL), Deflector (SHLD) & Force (FRCE) Bars!
            for &(lbl, frac, col, y) in &[
                ("HULL", hu_f, [0.20, 0.92, 0.70, 0.94], 584.0f32),
                ("SHLD", sh_f, [0.24, 0.82, 1.0, 0.94], 602.0f32),
                ("FRCE", fo_f, [0.62, 0.46, 1.0, 0.94], 620.0f32),
            ] {
                hud.text(1022.0, y, 0.96, kotor_ice, lbl);
                let segs = 12usize;
                let filled = (frac * segs as f32).ceil() as usize;
                for si in 0..segs {
                    let sx = 1072.0 + (si as f32) * 14.5;
                    let c = if si < filled { col } else { [0.08, 0.14, 0.20, 0.64] };
                    hud.rect(sx, y + 1.0, 11.5, 6.0, c);
                }
            }

            // Chamfered *Jedi Starfighter* Force Power Chips (`[1] SLOW` `[2] SHLD` `[3] WAVE`)!
            for (ci, &(chip_lbl, cost, active)) in [
                ("1:SLOW", 35.0f32, self.reflex_timer > 0.0),
                ("2:SHLD", 30.0f32, self.shield_boost_timer > 0.0),
                ("3:WAVE", 45.0f32, self.shockwave_radius > 0.0),
            ]
            .iter()
            .enumerate()
            {
                let cx = 1022.0 + ci as f32 * 76.0;
                let cy = 642.0;
                let ready = self.force >= cost;
                let c_border = if active {
                    [0.34, 1.0, 0.88, 0.98]
                } else if ready {
                    [0.64, 0.48, 1.0, 0.88]
                } else {
                    [0.24, 0.34, 0.42, 0.55]
                };
                let c_pts = [(cx + 4.0, cy), (cx + 66.0, cy), (cx + 70.0, cy + 4.0), (cx + 70.0, cy + 18.0), (cx + 66.0, cy + 22.0), (cx + 4.0, cy + 22.0), (cx, cy + 18.0), (cx, cy + 4.0)];
                hud.poly_grad(&c_pts, cy, cy + 22.0, [c_border[0] * 0.20, c_border[1] * 0.20, c_border[2] * 0.28, 0.72], [0.008, 0.018, 0.030, 0.82]);
                hud.poly_outline(&c_pts, 0.80, c_border);
                hud.text_centered(cx + 35.0, cy + 7.0, 0.88, if ready || active { [0.88, 0.86, 1.0, 0.98] } else { [0.46, 0.54, 0.62, 0.72] }, chip_lbl);
            }

            // Live Crew Turret Status Row
            hud.line_px((932.0, 675.0), (1248.0, 675.0), 0.75, [0.18, 0.80, 0.74, 0.44]);
            if self.loadout.hk47_assembled {
                hud.text(936.0, 683.0, 0.94, kotor_teal, "TURRETS // BAO-DUR + HK-47");
            } else {
                hud.text(936.0, 683.0, 0.92, kotor_gold, "TURRET // BAO-DUR (HK-47 OFFLINE)");
            }
        }

        hud
    }

    fn draw_pause_menu_hud(&self, hud: &mut Hud2D) {
        let cyan = [0.26, 0.92, 1.0, 1.0];
        let amber = [1.0, 0.86, 0.28, 1.0];
        let green = [0.24, 1.0, 0.48, 1.0];
        let red = [1.0, 0.30, 0.26, 1.0];
        let white = [0.92, 0.97, 1.0, 1.0];

        hud.rect(0.0, 0.0, 1280.0, 720.0, [0.008, 0.020, 0.036, 0.66]);
        draw_kotor_panel(hud, 200.0, 92.0, 880.0, 530.0, [0.16, 0.80, 0.74, 0.94]);

        hud.text_centered(640.0, 114.0, 2.5, amber, "FLIGHT PAUSED");
        hud.text_centered(
            640.0,
            148.0,
            1.45,
            [0.22, 0.86, 0.80, 1.0],
            &format!("{}  //  PILOT: ATTON RAND", self.mission.display_name()),
        );
        hud.line_px((236.0, 174.0), (1044.0, 174.0), 1.0, [0.16, 0.78, 0.72, 0.68]);

        // Left Column: Action Commands
        draw_kotor_panel(hud, 236.0, 194.0, 344.0, 340.0, [0.16, 0.78, 0.72, 0.82]);
        hud.text(258.0, 212.0, 1.65, [0.22, 0.86, 0.80, 1.0], "PAUSE OPTIONS");
        let actions = [
            ("[A / START / ESC]", "RESUME FLIGHT", green),
            ("[Y / R]", "RESTART SORTIE", amber),
            ("[DPAD-UP / Z]", if self.flight_assist { "FLIGHT ASSIST: ON" } else { "FLIGHT ASSIST: OFF" }, cyan),
            ("[X / V]", &format!("CAMERA: {}", self.camera_mode.label()), white),
            ("[SEL / M]", self.radar_zoom.label(), white),
            ("[B / Q]", "ABORT & EXIT SORTIE", red),
        ];
        for (i, (key_lbl, desc, col)) in actions.iter().enumerate() {
            let y = 252.0 + (i as f32) * 44.0;
            hud.text(258.0, y, 1.32, *col, key_lbl);
            hud.text(258.0, y + 17.0, 1.24, white, desc);
        }
        if self.is_telos_ambush() {
            let mut ty = 516.0;
            if self.can_trigger_light_flee() {
                hud.text(258.0, ty, 1.12, cyan, "[J / RB] LIGHT SIDE: LET ENEMIES FLEE");
                ty += 16.0;
            }
            if self.can_trigger_undivided_board() {
                hud.text(258.0, ty, 1.12, [0.78, 0.44, 1.0, 1.0], "[K / LB] EXTEND UMBILICAL -> BOARD IRON LEDGER");
            }
        } else if self.can_trigger_optional_board() {
            let fname = self.mission_obj.optional_board_frigate_name.unwrap_or("FREIGHTER");
            hud.text(258.0, 516.0, 1.12, [0.78, 0.44, 1.0, 1.0], &format!("[K / LB] EXTEND UMBILICAL -> BOARD {fname}"));
        }

        // Right Column: Full Razer Wolverine / Xbox Controller Reference Card
        draw_kotor_panel(hud, 604.0, 194.0, 440.0, 340.0, amber);
        hud.text(626.0, 212.0, 1.65, amber, "CONTROLLER FLIGHT MANUAL");
        let binds = [
            ("LEFT STICK X / Y", "ROLL / PITCH"),
            ("LT / RT TRIGGERS", "YAW LEFT / YAW RIGHT"),
            ("RB / LB BUMPERS", "THROTTLE / BRAKE"),
            ("RB + LB TOGETHER", "SHARP HIGH-G TURN"),
            ("A BUTTON", "FIRE BLASTERS & TURRETS"),
            ("B BUTTON", "LAUNCH SPECIAL WEAPON"),
            ("X BUTTON", "SWITCH WEAPON"),
            ("Y BUTTON", "TAP: TARGET / HOLD: TRACK CAM"),
            ("L3 + R3 TOGETHER", "DEPLOY CHAFF FLARES"),
            ("L3 / DPAD-L / 1", "FORCE SLOW-MO REFLEX (35)"),
            ("DPAD-DN / 2", "FORCE BARRIER SHIELD (30)"),
            ("DPAD-RT / 3", "FORCE REPULSE WAVE (45)"),
            ("DPAD-UP / SEL", "FLIGHT ASSIST / RADAR ZOOM"),
            ("[B] KEY", "EQUALIZE 4-SIDE SHIELDS"),
        ];
        for (i, (btn, act)) in binds.iter().enumerate() {
            let y = 244.0 + (i as f32) * 21.5;
            hud.text(626.0, y, 1.08, cyan, btn);
            hud.text(786.0, y, 1.08, white, act);
        }

        hud.text_centered(
            640.0,
            566.0,
            1.6,
            green,
            "PRESS [START / A / ESC] TO RESUME FLIGHT   |   [B / Q] TO ABORT SORTIE",
        );
    }

    /// Star Wars Movie-Style x *Elite: Dangerous* 3D X-Y-Z Perspective Sensor Disc (used in Chase & HUD-Only modes!):
    /// Draws a tilted horizontal X-Z reference disc with concentric Star Wars range rings, forward sensor wedge,
    /// and vertical elevation drop-stems connecting every off-plane target's horizontal shadow straight UP or DOWN
    /// to its true 3D relative altitude!
    fn draw_tactical_radar(&self, hud: &mut Hud2D) {
        let rad = self.radar_zoom.screen_radius_px() * 1.18;
        let tilt_y = 0.50f32; // Tilted ~30° Elite: Dangerous holographic disc perspective!
        let max_elev_px = rad * 0.56;
        let cx = 28.0 + rad;
        let cy = 690.0 - rad * tilt_y - 24.0;
        let range = self.radar_zoom.range_m();

        // Translucent dark obsidian tilted elliptical sensor base disc
        for k in 0..36 {
            let a0 = TAU * k as f32 / 36.0;
            let a1 = TAU * (k + 1) as f32 / 36.0;
            let p0 = (cx + a0.cos() * (rad + 4.0), cy + a0.sin() * (rad + 4.0) * tilt_y);
            let p1 = (cx + a1.cos() * (rad + 4.0), cy + a1.sin() * (rad + 4.0) * tilt_y);
            hud.quad_px((cx, cy), p0, p1, (cx, cy), [0.015, 0.036, 0.062, 0.86], [0.010, 0.024, 0.044, 0.78]);
        }

        // Star Wars concentric elliptical range rings (outer segmented amber/cyan rim + inner tactical rings!)
        let amber_rim = [0.96, 0.62, 0.16, 0.88];
        let cyan_rim = [0.18, 0.86, 0.92, 0.86];
        for k in 0..36 {
            let a0 = TAU * k as f32 / 36.0;
            let a1 = TAU * (k + 1) as f32 / 36.0;
            let outer_col = if k % 3 == 0 { amber_rim } else { cyan_rim };
            hud.line_px(
                (cx + a0.cos() * rad, cy + a0.sin() * rad * tilt_y),
                (cx + a1.cos() * rad, cy + a1.sin() * rad * tilt_y),
                1.6,
                outer_col,
            );
            for &(scale, col) in &[
                (0.66f32, [0.16, 0.78, 0.84, 0.36]),
                (0.33f32, [0.88, 0.56, 0.16, 0.28]),
            ] {
                hud.line_px(
                    (cx + a0.cos() * rad * scale, cy + a0.sin() * rad * scale * tilt_y),
                    (cx + a1.cos() * rad * scale, cy + a1.sin() * rad * scale * tilt_y),
                    1.0,
                    col,
                );
            }
        }
        // 8 radial X-Z sector spokes + outer degree compass ticks
        for k in 0..8 {
            let a = TAU * k as f32 / 8.0;
            let inner = if k % 2 == 0 { 0.15 } else { 0.66 };
            hud.line_px(
                (cx + a.cos() * rad * inner, cy + a.sin() * rad * inner * tilt_y),
                (cx + a.cos() * rad, cy + a.sin() * rad * tilt_y),
                0.9,
                [0.16, 0.74, 0.82, 0.24],
            );
            hud.line_px(
                (cx + a.cos() * rad, cy + a.sin() * rad * tilt_y),
                (cx + a.cos() * (rad + 5.0), cy + a.sin() * (rad + 5.0) * tilt_y),
                1.3,
                amber_rim,
            );
        }
        // Glowing Forward Sensor FOV Cone Wedge (`-Z` forward -> top of tilted ellipse!)
        for sx in [-1.0f32, 1.0] {
            let fa = sx * 0.54;
            hud.line_px(
                (cx, cy),
                (cx + fa.sin() * rad, cy - fa.cos() * rad * tilt_y),
                1.1,
                [0.24, 0.96, 0.78, 0.52],
            );
        }

        let inv_q = self.player_orient.inverse();
        // Returns `(base_x, base_y, tip_y, elev_px)` where `(base_x, base_y)` lies on the horizontal X-Z disc
        // and `(base_x, tip_y)` is offset straight UP (`-Y` screen) or DOWN (`+Y` screen) by target altitude!
        let to_radar_3d = |wp: Vec3| -> (f32, f32, f32, f32) {
            let loc = inv_q * (wp - self.player_pos);
            let mut h_v = glam::Vec2::new(loc.x / range, loc.z / range);
            let h_len = h_v.length();
            if h_len > 0.94 {
                h_v = h_v * (0.94 / h_len);
            }
            let bx = cx + h_v.x * rad;
            let by = cy + h_v.y * rad * tilt_y;
            let ny_raw = (loc.y.abs() / (range * 0.42)).clamp(0.0, 1.0);
            let elev_px = loc.y.signum() * ny_raw.powf(0.72) * max_elev_px;
            (bx, by, by - elev_px, elev_px)
        };

        // Helper: draws base plane shadow foot + vertical elevation drop-stem line + target IFF pip!
        let draw_3d_blip = |hud: &mut Hud2D, wp: Vec3, col: [f32; 4], sz: f32, outline: bool, ace_ring: bool, wide_bar: bool| {
            let (bx, by, ty, elev_px) = to_radar_3d(wp);
            // 1. Horizontal reference plane foot anchor dot at `(bx, by)`
            let foot_col = [col[0], col[1], col[2], (col[3] * 0.72).min(0.90)];
            hud.rect(bx - 2.0, by - 1.2, 4.0, 2.4, foot_col);
            // 2. Vertical elevation drop-stem connecting ship's X-Z plane `(bx, by)` straight to target `(bx, ty)`!
            if elev_px.abs() > 2.0 {
                let stem_col = if elev_px > 0.0 {
                    [col[0], col[1], col[2], (col[3] * 0.90).min(0.95)]
                } else {
                    [col[0] * 0.70, col[1] * 0.84, (col[2] + 0.34).min(1.0), (col[3] * 0.86).min(0.92)]
                };
                hud.line_px((bx, by), (bx, ty), 1.6, stem_col);
            }
            // 3. Target IFF contact icon at 3D relative altitude `(bx, ty)`
            if wide_bar {
                hud.rect_outline(bx - sz * 0.85, ty - sz * 0.45, sz * 1.70, sz * 0.90, 1.8, col);
                hud.rect(bx - sz * 0.55, ty - sz * 0.22, sz * 1.10, sz * 0.44, [col[0], col[1], col[2], col[3] * 0.45]);
            } else if outline {
                hud.rect_outline(bx - sz * 0.5, ty - sz * 0.5, sz, sz, 1.8, col);
            } else {
                hud.rect(bx - sz * 0.5, ty - sz * 0.5, sz, sz, col);
            }
            if ace_ring {
                hud.rect_outline(bx - 5.5, ty - 5.5, 11.0, 11.0, 1.4, [1.0, 0.86, 0.18, 1.0]);
            }
        };

        let col_hostile = [1.0, 0.30, 0.22, 0.94];
        let col_locked = [1.0, 0.14, 0.14, 1.0];
        let col_neutral = [0.96, 0.82, 0.20, 0.58];
        let col_friendly = [0.22, 0.78, 1.0, 0.88];
        let col_ace_gold = [1.0, 0.86, 0.18, 1.0];

        // Space clouds projected softly on reference plane
        for c in &self.clouds {
            let (bx, by, _, _) = to_radar_3d(c.pos);
            hud.rect(bx - 5.0, by - 3.0, 10.0, 6.0, [c.color[0], c.color[1], c.color[2], 0.20]);
        }
        // Dxun Escape Corridor pulsing cyan extraction beacon with 3D vertical stem!
        if let Some((esc_pos, _)) = self.dxun_escape_zone {
            let (bx, by, ty, elev_px) = to_radar_3d(esc_pos);
            let esc_c = [0.22, 0.98, 1.0, 0.96];
            if elev_px.abs() > 2.2 {
                hud.line_px((bx, by), (bx, ty), 1.3, [0.22, 0.98, 1.0, 0.70]);
            }
            hud.rect_outline(bx - 6.0, ty - 6.0, 12.0, 12.0, 1.8, esc_c);
            hud.text_centered(bx, ty - 14.0, 0.88, esc_c, "DXUN");
        }
        // Capital warship on 3D radar (elongated tactical hull bar + vertical stem!)
        if !self.capital.destroyed && !self.is_telos_ambush() {
            let cap_locked = matches!(self.locked_target, Some(TargetId::Subsystem(_)));
            let ccol = if cap_locked {
                col_locked
            } else {
                match self.capital.iff {
                    ShipIff::Hostile => [1.0, 0.50, 0.18, 0.96],
                    ShipIff::Neutral => col_neutral,
                    ShipIff::Friendly => col_friendly,
                }
            };
            draw_3d_blip(hud, self.capital.pos, ccol, 9.0, false, false, true);
        }
        // Telos Ambush Supply Frigates, Contraband Pods & TSF Arrest Corridor on 3D Radar!
        for (fi, f) in self.supply_frigates.iter().enumerate() {
            if f.destroyed || f.escaped {
                continue;
            }
            let locked = matches!(
                self.locked_target,
                Some(TargetId::FrigateHardpoint(lfi, _) | TargetId::FrigateHull(lfi)) if lfi == fi
            );
            let col = if locked {
                col_locked
            } else if f.disarmed {
                [0.74, 0.42, 1.0, 0.98]
            } else {
                [1.0, 0.64, 0.18, 0.96]
            };
            draw_3d_blip(hud, f.pos, col, 8.2, false, false, true);
        }
        for pod in &self.contraband_pods {
            if !pod.collected {
                draw_3d_blip(hud, pod.pos, col_ace_gold, 4.4, false, false, false);
            }
        }
        if self.ambush_phase == AmbushPhase::EscortToTelos
            && let Some((arr_pos, _)) = self.telos_arrest_zone
        {
            let (bx, by, ty, elev_px) = to_radar_3d(arr_pos);
            let c = [0.22, 0.96, 1.0, 0.98];
            if elev_px.abs() > 2.2 {
                hud.line_px((bx, by), (bx, ty), 1.3, [0.22, 0.96, 1.0, 0.72]);
            }
            hud.rect_outline(bx - 6.0, ty - 6.0, 12.0, 12.0, 1.8, c);
            hud.text_centered(bx, ty - 14.0, 0.88, c, "TSF");
        }
        // Allied wingmen on 3D radar (Cyan Friendly + elevation stem!)
        for wm in &self.wingmen {
            draw_3d_blip(hud, wm.pos, col_friendly, 4.5, false, false, false);
        }
        // All fighters, Named Ace (gold-rimmed!), blockade runners & orbital freighters with 3D vertical stems!
        for (i, e) in self.enemies.iter().enumerate() {
            if !e.alive || e.escaped {
                continue;
            }
            let locked = self.locked_target == Some(TargetId::Fighter(i));
            let col = if locked {
                col_locked
            } else {
                match e.iff {
                    ShipIff::Hostile => col_hostile,
                    ShipIff::Neutral => col_neutral,
                    ShipIff::Friendly => col_friendly,
                }
            };
            let sz = if locked {
                6.4
            } else if e.is_named_ace {
                5.6
            } else if e.iff == ShipIff::Neutral {
                3.2
            } else if e.class.is_orbital_fleet() {
                5.0
            } else {
                4.2
            };
            draw_3d_blip(hud, e.pos, col, sz, locked, e.is_named_ace, e.class.is_orbital_fleet());
        }
        // Bespoke Mission Setpieces (Fuel Pockets, Barges, Pylons, Torpedoes, Vents, Buoys, Clamps, Relays, Mines, Obelisks, Drones, Core, Extraction!)
        for (ni, n) in self.mission_obj.nodes.iter().enumerate() {
            if !n.alive {
                continue;
            }
            let locked = self.locked_target == Some(TargetId::MissionNode(ni));
            let col = if locked {
                col_locked
            } else {
                match n.kind {
                    MissionNodeKind::FuelPocket => [1.0, 0.78, 0.20, 0.96],
                    MissionNodeKind::GravityWellPylon | MissionNodeKind::ResonanceObelisk => [0.76, 0.40, 1.0, 0.96],
                    MissionNodeKind::CapitalTorpedo => [1.0, 0.24, 0.16, 1.0],
                    MissionNodeKind::KandosiiHeatVent | MissionNodeKind::HuttSensorBuoy | MissionNodeKind::YachtVaultClamp => [1.0, 0.76, 0.20, 0.96],
                    MissionNodeKind::CloakRelay | MissionNodeKind::ExposedReactorCore => [0.22, 0.94, 1.0, 0.98],
                    MissionNodeKind::StasisMine | MissionNodeKind::SithRepairDrone => [0.24, 1.0, 0.54, 0.96],
                }
            };
            draw_3d_blip(hud, n.pos, col, if locked { 6.2 } else { 4.8 }, locked, false, false);
        }
        for b in &self.mission_obj.salvage_barges {
            if !b.destroyed && !b.jumped_safe {
                draw_3d_blip(hud, b.pos, col_friendly, 6.2, false, false, true);
            }
        }
        for pod in &self.mission_obj.cargo_pods {
            if !pod.collected {
                draw_3d_blip(hud, pod.pos, [pod.color[0], pod.color[1], pod.color[2], 0.98], 4.6, false, false, false);
            }
        }
        if let Some((ex_pos, _)) = self.mission_obj.extraction_ring {
            let (bx, by, ty, elev_px) = to_radar_3d(ex_pos);
            let g = [1.0, 0.86, 0.22, 0.98];
            if elev_px.abs() > 2.2 {
                hud.line_px((bx, by), (bx, ty), 1.3, [1.0, 0.86, 0.22, 0.72]);
            }
            hud.rect_outline(bx - 6.0, ty - 6.0, 12.0, 12.0, 1.8, g);
            hud.text_centered(bx, ty - 14.0, 0.88, g, "EXTR");
        }
        // Incoming hostile missiles blinking white-gold with 3D vertical stems!
        for m in &self.missiles {
            if !m.from_player && m.target_player && !m.decoyed {
                draw_3d_blip(hud, m.pos, [1.0, 0.96, 0.82, 0.98], 4.8, false, false, false);
            }
        }
        // Miniature *Ebon Hawk* center chevron on horizontal X-Z plane + *Jedi Starfighter* optical caliper arcs!
        hud.line_px((cx, cy - 6.0), (cx - 5.0, cy + 4.0), 1.8, [0.40, 1.0, 0.72, 1.0]);
        hud.line_px((cx, cy - 6.0), (cx + 5.0, cy + 4.0), 1.8, [0.40, 1.0, 0.72, 1.0]);
        hud.line_px((cx - 4.0, cy + 2.5), (cx + 4.0, cy + 2.5), 1.4, [0.40, 1.0, 0.72, 0.90]);
        // Curved *Jedi Starfighter* / *Trilogy Arcade* sensor housing calipers framing left & right of 3D disc!
        let cal_col = [0.22, 0.86, 0.84, 0.72];
        hud.arc_px(cx, cy, rad + 11.0, rad * tilt_y + 11.0, PI - 0.58, PI + 0.58, 12, 1.5, cal_col);
        hud.arc_px(cx, cy, rad + 11.0, rad * tilt_y + 11.0, -0.58, 0.58, 12, 1.5, cal_col);
        // Chamfered Star Wars sensor mode pill cleanly perched above the 3D disc
        let rx = cx - 76.0;
        let ry = cy - rad * tilt_y - 26.0;
        let rp = [(rx + 5.0, ry), (rx + 147.0, ry), (rx + 152.0, ry + 5.0), (rx + 147.0, ry + 15.0), (rx + 5.0, ry + 15.0), (rx, ry + 5.0)];
        hud.poly_grad(&rp, ry, ry + 15.0, [0.010, 0.044, 0.068, 0.82], [0.005, 0.018, 0.032, 0.86]);
        hud.poly_outline(&rp, 0.80, [0.20, 0.84, 0.80, 0.78]);
        hud.text_centered(cx, ry + 4.0, 0.88, [0.70, 0.95, 0.98, 0.96], &format!("3D {}", self.radar_zoom.label()));
    }

    fn draw_outro_cinema_hud(&self, hud: &mut Hud2D) {
        let t_in = (self.outro_timer / 0.55).clamp(0.0, 1.0);
        let smooth_in = t_in * t_in * (3.0 - 2.0 * t_in);
        let bar_h = 56.0 * smooth_in;
        // Cinema letterbox bars gliding smoothly in from top & bottom
        hud.rect(0.0, 0.0, 1280.0, bar_h, [0.0, 0.0, 0.0, 0.96]);
        hud.rect(0.0, 720.0 - bar_h, 1280.0, bar_h, [0.0, 0.0, 0.0, 0.96]);

        let banner_a = ((self.outro_timer - 0.25) / 0.45).clamp(0.0, 1.0);
        if banner_a > 0.01 {
            let (headline, sub, accent) = if self.won && self.ambush_resolution == AmbushResolution::StandardTsfEscort {
                (
                    "TSF CONVOY ARREST COMPLETE",
                    "DISARMED EXCHANGE FRIGATES HANDED TO TELOS SECURITY",
                    [0.24, 0.96, 1.0, banner_a],
                )
            } else if self.won && self.ambush_resolution == AmbushResolution::DarkSidePlunder {
                (
                    "CONVOY OBLITERATED // CONTRABAND SEIZED",
                    "DARK SIDE // ALL EXCHANGE CREWS DESTROYED",
                    [1.0, 0.26, 0.22, banner_a],
                )
            } else if self.won && self.ambush_resolution == AmbushResolution::LightSideMercy {
                (
                    "ENEMIES ALLOWED TO FLEE",
                    "LIGHT SIDE // BLOODSHED HALTS IN THE TELOS BELT",
                    [0.34, 0.94, 1.0, banner_a],
                )
            } else if self.won && self.mission_obj.umbilical_docked {
                (
                    "FLEXIBLE BOARDING UMBILICAL LOCKED",
                    "COCKPIT HATCH PRESSURIZED // PREPARE BREACH TEAM",
                    [0.74, 0.44, 1.0, banner_a],
                )
            } else if self.won && self.ambush_resolution == AmbushResolution::UndividedBoard {
                (
                    "DOCKING CLAMPS LOCKED // IRON LEDGER",
                    "UNDIVIDED // ENTERING CARGO DECK WITH FORCE SIGHT",
                    [0.74, 0.44, 1.0, banner_a],
                )
            } else if self.won && self.escaped_to_dxun {
                (
                    "DXUN ESCAPE CORRIDOR REACHED",
                    "BREAKING ONDERON ORBIT // DIVING FOR DXUN",
                    [0.24, 0.96, 1.0, banner_a],
                )
            } else if self.won && self.campaign_segment == Some(SpaceTurretSegment::DxunApproach421) {
                (
                    "BLOCKADE BREACHED",
                    "EBON HAWK BREAKING FOR DXUN APPROACH",
                    [0.28, 1.0, 0.62, banner_a],
                )
            } else if self.won {
                (
                    "MISSION ACCOMPLISHED",
                    "ALL HOSTILE FORCES NEUTRALIZED",
                    [1.0, 0.86, 0.28, banner_a],
                )
            } else {
                (
                    "EMERGENCY BREAKOFF",
                    "HULL CRITICAL // DISENGAGING FROM ORBIT",
                    [1.0, 0.30, 0.24, banner_a],
                )
            };
            draw_kotor_panel(hud, 310.0, 76.0, 660.0, 62.0, accent);
            hud.text_centered(640.0, 86.0, 2.25, accent, headline);
            hud.text_centered(640.0, 118.0, 1.24, [0.88, 0.95, 1.0, 0.92 * banner_a], sub);
        }

        // KOTOR II HoloNet Dialogue Ribbon during Outro too (100% consistent!)
        if let Some(ref r) = self.radio {
            draw_kotor_top_dialogue(hud, r.speaker, &r.text, r.color, smooth_in, self.elapsed);
        }
        if self.outro_timer >= OUTRO_SKIP_AFTER_S {
            let skip_a = ((self.outro_timer - OUTRO_SKIP_AFTER_S) / 0.35).clamp(0.0, 1.0) * 0.80;
            hud.text(1048.0, 684.0, 1.05, [0.56, 0.90, 0.88, skip_a], "[A / ENTER] DEBRIEF");
        }
    }

    fn draw_fade_out_hud(&self, hud: &mut Hud2D) {
        let t = (self.fade_out_timer / FADE_OUT_DURATION_S).clamp(0.0, 1.0);
        let smooth = t * t * (3.0 - 2.0 * t);
        // Subtle letterbox bars stay locked while full-screen cinema curtain fades smoothly to black!
        hud.rect(0.0, 0.0, 1280.0, 56.0, [0.0, 0.0, 0.0, 0.96]);
        hud.rect(0.0, 664.0, 1280.0, 56.0, [0.0, 0.0, 0.0, 0.96]);
        hud.rect(0.0, 0.0, 1280.0, 720.0, [0.0, 0.0, 0.0, smooth]);
    }

    fn draw_debrief_and_restock_hud(&self, hud: &mut Hud2D) {
        let cyan = [0.26, 0.92, 1.0, 1.0];
        let amber = [1.0, 0.86, 0.28, 1.0];
        let green = [0.24, 1.0, 0.48, 1.0];
        let red = [1.0, 0.24, 0.22, 1.0];
        let white = [0.92, 0.97, 1.0, 1.0];

        // KOTOR II Obsidian-Teal Framed Debrief Backdrop Panel
        let kotor_teal = [0.16, 0.80, 0.74, 0.94];
        draw_kotor_panel(hud, 96.0, 54.0, 1088.0, 608.0, if self.won { kotor_teal } else { red });

        let title = if self.won && self.ambush_resolution == AmbushResolution::StandardTsfEscort {
            "TSF ESCORT COMPLETE // EXCHANGE FRIGATES ARRESTED"
        } else if self.won && self.ambush_resolution == AmbushResolution::DarkSidePlunder {
            "DARK SIDE PLUNDER // CONVOY DESTROYED & CONTRABAND LOOTED"
        } else if self.won && self.ambush_resolution == AmbushResolution::LightSideMercy {
            "LIGHT SIDE MERCY // EXCHANGE CREWS ALLOWED TO FLEE"
        } else if self.won && self.ambush_resolution == AmbushResolution::UndividedBoard {
            "UNDIVIDED BOARDING // PREPARE FORCE-SIGHT TRIBUNAL"
        } else if self.won && self.escaped_to_dxun {
            "DXUN ESCAPE VECTOR REACHED // BREAKING INTO ATMOSPHERE"
        } else if self.won && self.landing_approach {
            "BLOCKADE BREACHED // LANDING APPROACH INITIATED"
        } else if self.won {
            "ENGAGEMENT COMPLETE // SECTOR CLEARED"
        } else {
            "ENGAGEMENT ABORTED // HULL CRITICAL RETREAT"
        };
        hud.text_centered(640.0, 72.0, 2.20, if self.won { amber } else { red }, title);
        hud.text_centered(
            640.0,
            104.0,
            1.5,
            cyan,
            &format!("{}  //  PILOT: ATTON RAND", self.mission.display_name()),
        );
        hud.line_px((126.0, 128.0), (1154.0, 128.0), 1.0, [0.24, 0.72, 0.92, 0.65]);

        // Left Column: Ace Combat Sortie Debrief + Named Ace Special Loot + Salvage + Dark Side Alignment!
        hud.rect(126.0, 144.0, 466.0, 404.0, [0.03, 0.07, 0.13, 0.88]);
        hud.rect_outline(126.0, 144.0, 466.0, 404.0, 1.5, [0.22, 0.72, 0.90, 0.80]);
        hud.text(146.0, 160.0, 1.75, cyan, "SORTIE DEBRIEF & SALVAGE LOG");

        let mins = (self.elapsed / 60.0).floor() as u32;
        let secs = (self.elapsed % 60.0).floor() as u32;
        let ace_row = if self.ace_killed {
            ("NAMED ACE", "SPLASHED [SPECIAL LOOT]".to_string(), amber)
        } else {
            ("NAMED ACE", "AT LARGE".to_string(), [0.72, 0.82, 0.90, 0.85])
        };
        let align_row = if self.dark_side_points > 0 {
            (
                "ALIGNMENT SHIFT",
                format!("DARK SIDE +{}", self.dark_side_points),
                red,
            )
        } else {
            ("ALIGNMENT SHIFT", "CLEAN (NO SHIFT)".to_string(), green)
        };
        let rows = [
            ("COMBAT GRADE", self.mission_grade().to_string(), amber),
            ("TOTAL SCORE", format!("{:06}", self.score), white),
            ("HOSTILE FIGHTERS", format!("{} (+{} DROPS)", self.kills_fighters, self.fighter_loot_drops), green),
            ace_row,
            ("NEUTRAL SHIPS HIT", format!("{} (+{} PLUNDER)", self.kills_neutral, self.neutral_loot_drops), if self.kills_neutral > 0 { red } else { white }),
            ("MISSILES EVADED", format!("{}", self.missiles_evaded), cyan),
            ("SORTIE TIME", format!("{mins:02}:{secs:02}"), white),
            ("SALVAGE + BOUNTY", format!("+{} CR", self.loot_credits + self.bounty_awarded), amber),
            align_row,
        ];
        for (idx, (k, v, col)) in rows.iter().enumerate() {
            let y = 198.0 + (idx as f32) * 37.0;
            hud.text(146.0, y, 1.38, [0.72, 0.84, 0.94, 0.95], k);
            hud.text(358.0, y, 1.44, *col, v);
        }

        // Right Column: Ace Combat 8–Inspired Ebon Hawk Parts & Special Weapons Bay (Ammo Resets FREE!)
        hud.rect(612.0, 144.0, 542.0, 404.0, [0.03, 0.07, 0.13, 0.88]);
        hud.rect_outline(612.0, 144.0, 542.0, 404.0, 1.5, amber);
        hud.text(634.0, 158.0, 1.65, amber, "EBON HAWK PARTS & WEAPONS BAY");
        hud.text(
            634.0,
            184.0,
            1.42,
            green,
            &format!("CREDITS: {} CR  |  AMMO AUTO-REARMS FREE", self.loadout.credits),
        );

        let part_rows: [(&str, u8, Option<u32>, &str); 4] = [
            ("[1/UP] HYPER ION DRIVES", self.loadout.engine_tier, self.loadout.engine_upgrade_cost(), "TOP SPD & HIGH-G"),
            ("[2/RT] LASER COILS & TURRETS", self.loadout.turret_tier, self.loadout.turret_upgrade_cost(), "GUN DPS & SLEW"),
            ("[3/DN] DEFLECTOR SHIELDS", self.loadout.shield_tier, self.loadout.shield_upgrade_cost(), "SHLD/HULL/+FLR"),
            ("[4/LT] QUICK-LOCK AVIONICS", self.loadout.avionics_tier, self.loadout.avionics_upgrade_cost(), "FAST SEEKER LOCK"),
        ];
        for (idx, (lbl, tier, cost, desc)) in part_rows.iter().enumerate() {
            let y = 212.0 + (idx as f32) * 52.0;
            let maxed = *tier >= 3;
            let can_buy = cost.is_some_and(|c| self.loadout.credits >= c);
            hud.rect(632.0, y, 502.0, 44.0, [0.05, 0.09, 0.16, 0.88]);
            hud.rect_outline(
                632.0,
                y,
                502.0,
                44.0,
                1.2,
                if maxed { [0.24, 0.72, 0.48, 0.8] } else if can_buy { cyan } else { [0.35, 0.40, 0.48, 0.6] },
            );
            hud.text(644.0, y + 6.0, 1.24, white, lbl);
            let status = match cost {
                None => "MAX LV 3/3".to_string(),
                Some(c) => format!("LV {tier}/3 -> {c} CR  ({desc})"),
            };
            hud.text(644.0, y + 24.0, 1.12, if maxed { green } else if can_buy { amber } else { red }, &status);
            for t_i in 0..3u8 {
                let bx = 1044.0 + (t_i as f32) * 26.0;
                hud.rect(bx, y + 16.0, 20.0, 11.0, if t_i < *tier { green } else { [0.10, 0.14, 0.20, 0.95] });
            }
        }

        // Unlockable AC8 Special Weapons Row (`[5/RB]` QAAM & `[6/LB]` Heavy Ion Pulse!)
        let spw_cards = [
            (
                "[5/RB] SPW3: QAAM",
                self.loadout.has_qaam(),
                COST_SPW_QAAM,
                "ANTI-ACE SEEKER",
                632.0f32,
            ),
            (
                "[6/LB] SPW4: ION",
                self.loadout.has_ion_pulse(),
                COST_SPW_ION_PULSE,
                "SHIELD BREAKER",
                888.0f32,
            ),
        ];
        for (lbl, owned, cost, desc, x0) in spw_cards {
            let can_buy = !owned && self.loadout.credits >= cost;
            hud.rect(x0, 428.0, 246.0, 56.0, [0.06, 0.10, 0.18, 0.92]);
            hud.rect_outline(
                x0,
                428.0,
                246.0,
                56.0,
                1.6,
                if owned { green } else if can_buy { amber } else { [0.38, 0.42, 0.50, 0.7] },
            );
            hud.text(x0 + 10.0, 436.0, 1.20, white, lbl);
            hud.text(
                x0 + 10.0,
                454.0,
                1.10,
                if owned { green } else if can_buy { amber } else { red },
                &if owned { format!("OWNED ({desc})") } else { format!("{cost} CR - {desc}") },
            );
        }

        hud.rect(632.0, 494.0, 502.0, 38.0, [0.04, 0.14, 0.10, 0.88]);
        hud.rect_outline(632.0, 494.0, 502.0, 38.0, 1.4, green);
        hud.text_centered(
            883.0,
            508.0,
            1.28,
            green,
            "ALL MISSILES, TORPEDOES & FLARES RESET FREE EVERY SORTIE",
        );

        if let Some((ref msg, _)) = self.restock_banner {
            hud.text_centered(640.0, 562.0, 1.62, green, msg);
        }

        // Bottom Landing / Exit / Re-Deploy Footer
        let gauntlet_footer;
        let handoff = self.post_sortie_handoff();
        let exit_lbl = if let Some((idx, total)) = self.gauntlet_progress {
            gauntlet_footer = match handoff {
                PostSortieHandoff::BoardingModule { frigate_name, .. } => format!(
                    "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [ENTER / A / START] BREACH {frigate_name} VIA UMBILICAL ({idx}/{total})"
                ),
                PostSortieHandoff::QuestgiverEnding { .. } => format!(
                    "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [ENTER / A / START] QUESTGIVER DEBRIEF -> NEXT ({idx}/{total})"
                ),
                PostSortieHandoff::DebriefOnly => if idx < total {
                    format!(
                        "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] FLY AGAIN  |  [ENTER / A / START] NEXT MISSION ({}/{total})",
                        idx + 1
                    )
                } else {
                    format!(
                        "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] FLY AGAIN  |  [ENTER / A / START] FINISH GAUNTLET ({idx}/{total})"
                    )
                },
            };
            gauntlet_footer.as_str()
        } else {
            match (self.campaign_segment, &handoff) {
                (Some(SpaceTurretSegment::DxunApproach421), _) => {
                    "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] FLY AGAIN  |  [ENTER / A / START] ESCAPE -> LAND ON DXUN"
                }
                (Some(SpaceTurretSegment::OnderonSkies505), _) => {
                    "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] FLY AGAIN  |  [ENTER / A / START] DESCEND TO IZIZ"
                }
                (None, PostSortieHandoff::BoardingModule { frigate_name, .. }) => {
                    gauntlet_footer = format!(
                        "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] RE-DEPLOY  |  [ENTER / A / START] BREACH {frigate_name} VIA UMBILICAL"
                    );
                    gauntlet_footer.as_str()
                }
                (None, PostSortieHandoff::QuestgiverEnding { .. }) => {
                    "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] RE-DEPLOY  |  [ENTER / A / START] QUESTGIVER DEBRIEF"
                }
                (None, PostSortieHandoff::DebriefOnly) => {
                    "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] RE-DEPLOY  |  [ENTER / A / START] RETURN TO HAWK"
                }
            }
        };
        hud.text_centered(640.0, 608.0, 1.44, white, exit_lbl);
    }

    fn mission_hud_objective_lines(&self) -> (String, String) {
        match self.mission {
            StarfighterMission::OnderonBlockade => {
                let jam = if self.mission_obj.onderon_jammer_cleared { "CLEARED" } else { "ACTIVE (VEX)" };
                let goal = if self.dxun_escape_zone.is_some() {
                    "BREAK BLOCKADE OR DXUN CORRIDOR".to_string()
                } else {
                    "CLEAR VAKLU SCREEN FOR IZIZ".to_string()
                };
                (goal, format!("IFF JAMMER: {jam}"))
            }
            StarfighterMission::PeragusDebris => {
                let tagged = self.mission_obj.salvage_barges.iter().filter(|b| b.tagged).count();
                let alive = self.mission_obj.salvage_barges.iter().filter(|b| !b.destroyed).count();
                let pockets = self.mission_obj.nodes.iter().filter(|n| n.alive && n.kind == MissionNodeKind::FuelPocket).count();
                (
                    format!("FUEL BARGES TAGGED: {tagged}/3 (ALIVE: {alive}/3)"),
                    format!("FUEL POCKETS: {pockets} [SHOOT TO CHAIN-BLAST]"),
                )
            }
            StarfighterMission::RepublicConvoyEscort => {
                let pylons = self.mission_obj.nodes.iter().filter(|n| n.alive && n.kind == MissionNodeKind::GravityWellPylon).count();
                let torps = self.mission_obj.nodes.iter().filter(|n| n.alive && n.kind == MissionNodeKind::CapitalTorpedo).count();
                let trans = self.enemies.iter().filter(|e| e.alive && e.iff == ShipIff::Friendly && matches!(e.class, EnemyClass::BulkCargoHauler | EnemyClass::TibannaTanker | EnemyClass::HoloNetCommsShip)).count();
                let l2 = if torps > 0 {
                    format!("INCOMING TORPEDOES: {torps} [INTERCEPT!]")
                } else {
                    format!("JUMP CHARGE: {:.0}% | TRANSPORTS: {trans}/3", self.mission_obj.jump_charge_pct)
                };
                (format!("GRAVITY-WELL PYLONS: {pylons}/3 LEFT"), l2)
            }
            StarfighterMission::DxunMandalorianRaid => (
                format!("HONOR: {} | BASILISKS: {} (LANDED:{})", self.mission_obj.honor_score, self.mission_obj.basilisks_intercepted, self.mission_obj.basilisks_landed),
                format!("FLOOR -260M | KANDOSII VENTS: {}/3", self.mission_obj.kandosii_vents_tagged),
            ),
            StarfighterMission::NarShaddaaConvoy => {
                let scanned = self.mission_obj.scan_targets.iter().filter(|s| s.scanned).count();
                let shells = self.mission_obj.scan_targets.iter().filter(|s| s.scanned && s.is_shell_runner).count();
                let led = if self.mission_obj.ledger_extracted { "EXTRACTED" } else if self.mission_obj.ledger_pod_spawned { "POD DROPPED" } else { "LOCKED" };
                (
                    format!("SCANNED: {scanned}/5 | SHELL RUNNERS: {shells}/3"),
                    format!("IGBC LEDGER: {led} | REFUGEES: {}/2", 2u32.saturating_sub(self.mission_obj.refugees_harmed)),
                )
            }
            StarfighterMission::NalHuttaYachtHeist => {
                let ex = if let Some((ep, _)) = self.mission_obj.extraction_ring {
                    format!("OPEN ({}M)", self.player_pos.distance(ep).round() as u32)
                } else {
                    "LOCKED".to_string()
                };
                (
                    format!("BUOYS: {}/4 | VAULT CLAMPS: {}/3", self.mission_obj.buoys_silenced, self.mission_obj.clamps_popped),
                    format!("BONDS: {}/3 | EXTRACTION: {ex}", self.mission_obj.bonds_collected),
                )
            }
            StarfighterMission::ExchangeShadowFleet => {
                let relays = self.mission_obj.nodes.iter().filter(|n| n.alive && n.kind == MissionNodeKind::CloakRelay).count();
                let mines = self.mission_obj.nodes.iter().filter(|n| n.alive && n.kind == MissionNodeKind::StasisMine).count();
                let vis = if self.mission_obj.vision_cloaked {
                    "VISION: [CLOAKED - BREAK RELAYS!]".to_string()
                } else if self.mission_obj.vision_exposed_timer > 0.0 {
                    format!("VISION: [EXPOSED 1.5X: {:.0}S]", self.mission_obj.vision_exposed_timer)
                } else {
                    "VISION: VISIBLE".to_string()
                };
                (vis, format!("CLOAK RELAYS: {relays}/3 | STASIS MINES: {mines}"))
            }
            StarfighterMission::UnknownRegionsVanguard => {
                let l1 = match self.boss_phase {
                    1 => format!("P1 OBELISKS SHATTERED: {}/3", self.mission_obj.obelisks_shattered),
                    2 => if self.mission_obj.beam_charging || self.mission_obj.beam_firing {
                        "P2 AXIAL PROTON BEAM ACTIVE!".to_string()
                    } else {
                        "P2 EVADE BEAMS & STRIP BATTERIES".to_string()
                    },
                    3 => {
                        let d = self.mission_obj.nodes.iter().filter(|n| n.alive && n.kind == MissionNodeKind::SithRepairDrone).count();
                        format!("P3 REPAIR DRONES: {d}/4 + MALAKOR")
                    }
                    _ => "P4 VENTRAL REACTOR CORE EXPOSED!".to_string(),
                };
                (l1, "2X PROTON/ION DMG ON EXPOSED CORE".to_string())
            }
            StarfighterMission::TelosExchangeAmbush => (String::new(), String::new()),
        }
    }

    /// Configures a deterministic high-octane action pose for offline RX 7900 XTX QA screenshots!
    pub fn setup_qa_shot(&mut self, shot_mode: &str) {
        self.live_audio = false;
        self.player_detected = shot_mode != "stealth";
        self.player_pos = Vec3::new(0.0, 12.0, -90.0);
        self.player_orient = Quat::from_euler(glam::EulerRot::YXZ, -0.14, 0.08, -0.24);
        self.player_vel = self.forward() * 145.0;
        self.speed = 145.0;
        self.throttle = 0.88;
        self.engine_burn = 1.24;
        self.afterburner_active = true;
        self.high_g_active = shot_mode == "highg";
        self.g_load = if self.high_g_active { 7.4 } else { 3.8 };
        // Keep Ebon Hawk hull silhouette pristine in standard chase / capital / queue beauty shots;
        // fire visible cold-gas RCS attitude jets only on high-G and FA-Off maneuver showcases!
        if shot_mode == "highg" || shot_mode == "fa_off" {
            self.rcs_pitch = 0.75;
            self.rcs_yaw = 0.45;
            self.rcs_roll = -0.72;
            self.rcs_brake = 0.0;
            self.rcs_puffs.clear();
            for _ in 0..4 {
                self.step_rcs_puffs(0.035);
            }
        } else {
            self.rcs_pitch = 0.0;
            self.rcs_yaw = 0.0;
            self.rcs_roll = 0.0;
            self.rcs_brake = 0.0;
            self.rcs_puffs.clear();
        }

        // Position heroic enemies, Hammerhead cruiser, lore-accurate freighter customs queue, swiveling turret bolts, and arcing missiles cleanly in frame!
        self.capital.pos = Vec3::new(98.0, 28.0, -405.0);
        self.capital.orient = Quat::from_euler(glam::EulerRot::YXZ, 0.58, 0.08, -0.05);
        if let Some(e0) = self.enemies.get_mut(0) {
            e0.pos = Vec3::new(-38.0, 48.0, -205.0);
            e0.vel = Vec3::new(34.0, -6.0, -52.0);
            e0.orient = Quat::from_rotation_arc(Vec3::NEG_Z, e0.vel.normalize());
            e0.hp = e0.max_hp * 0.62;
        }
        if let Some(e1) = self.enemies.get_mut(1) {
            e1.pos = Vec3::new(42.0, -28.0, -238.0);
            e1.vel = Vec3::new(-28.0, 12.0, -45.0);
            e1.orient = Quat::from_rotation_arc(Vec3::NEG_Z, e1.vel.normalize());
        }
        if let Some(e2) = self.enemies.get_mut(2) {
            e2.pos = Vec3::new(12.0, 42.0, -265.0);
            e2.vel = Vec3::new(-18.0, -14.0, -60.0);
            e2.orient = Quat::from_rotation_arc(Vec3::NEG_Z, e2.vel.normalize());
        }
        // On Onderon, stage the sweeping customs queue of lore-accurate 3951 BBY freighters & Foray cruisers right in hero view!
        if self.mission == StarfighterMission::OnderonBlockade && self.enemies.len() >= 18 {
            let queue_poses: [(usize, Vec3, Vec3); 8] = [
                (10, Vec3::new(-145.0, 24.0, -355.0), Vec3::new(18.0, 0.0, -18.0)), // Republic Foray-1
                (11, Vec3::new(178.0, -8.0, -365.0), Vec3::new(-18.0, 2.0, -14.0)), // Talia Foray-2
                (12, Vec3::new(-98.0, 6.0, -245.0), Vec3::new(22.0, 2.0, -26.0)),   // Czerka Bulk Hauler (6 colorful cargo pods!)
                (13, Vec3::new(-64.0, -10.0, -285.0), Vec3::new(20.0, 2.0, -26.0)), // Corellian Dynamic Trader
                (14, Vec3::new(-24.0, -16.0, -328.0), Vec3::new(18.0, 3.0, -28.0)), // Lethisk Armed Freighter
                (15, Vec3::new(28.0, -8.0, -312.0), Vec3::new(14.0, 4.0, -26.0)),   // Iziz Minister Diplomatic Liner
                (16, Vec3::new(112.0, -14.0, -270.0), Vec3::new(-22.0, 3.0, -24.0)),// Telos Relief Cargo Hauler
                (17, Vec3::new(72.0, 4.0, -295.0), Vec3::new(-18.0, 2.0, -26.0)),   // Duros Spice Runner
            ];
            for (idx, pos, vel) in queue_poses {
                if let Some(ship) = self.enemies.get_mut(idx) {
                    ship.pos = pos;
                    ship.vel = vel;
                    ship.orient = Quat::from_rotation_arc(Vec3::NEG_Z, vel.normalize());
                }
            }
            if shot_mode != "onderon_queue" {
                // Trigger orbital chaos so all blockade ships flip YELLOW and blaze crossfire across space!
                self.trigger_onderon_chaos();
                for &(a_i, b_i, col) in &[
                    (10usize, 16usize, [0.22f32, 0.88, 1.0]),
                    (11, 12, [1.0, 0.24, 0.18]),
                    (14, 17, [1.0, 0.82, 0.22]),
                    (12, 15, [0.30, 1.0, 0.46]),
                ] {
                    if let (Some(a), Some(b)) = (self.enemies.get(a_i), self.enemies.get(b_i)) {
                        let d = (b.pos - a.pos).normalize_or_zero();
                        for step in [0.22f32, 0.52, 0.78] {
                            self.bolts.push(SpaceBolt {
                                pos: a.pos.lerp(b.pos, step),
                                vel: d * 240.0,
                                ttl: 2.0,
                                from_player: false,
                                from_wingman: false,
                                from_neutral: true,
                                damage: 10.0,
                                color: col,
                                length: 7.5,
                            });
                        }
                    }
                }
            }
        }
        if let Some(w0) = self.wingmen.get_mut(0) {
            w0.pos = Vec3::new(-28.0, 18.0, -125.0);
            w0.orient = self.player_orient;
        }
        if let Some(w1) = self.wingmen.get_mut(1) {
            w1.pos = Vec3::new(32.0, 8.0, -138.0);
            w1.orient = self.player_orient;
        }

        // Elite Dangerous FA-Off showcase: ship rotated ~135 deg backwards off its momentum vector,
        // main engines idled to low amber embers while bright RCS attitude & retro jets stabilize the spin!
        if shot_mode == "fa_off" {
            self.flight_assist = false;
            self.afterburner_active = false;
            self.throttle = 0.0;
            self.engine_burn = 0.08;
            let drift_dir = Vec3::new(-0.22, 0.12, 0.97).normalize();
            self.player_vel = drift_dir * 138.0;
            self.speed = 138.0;
            self.aoa_rad = self.forward().dot(drift_dir).clamp(-1.0, 1.0).acos();
            self.fa_slip_deg = self.aoa_rad.to_degrees();
            self.rcs_pitch = 0.90;
            self.rcs_yaw = -0.95;
            self.rcs_roll = 0.85;
            self.rcs_brake = 0.72;
            self.rcs_puffs.clear();
            for _ in 0..5 {
                self.step_rcs_puffs(0.032);
            }
            self.say(
                "ATTON",
                "FLIGHT ASSIST OFF! FULL NEWTONIAN DRIFT -- SPIN HER AROUND AND LIGHT 'EM UP!",
                [1.0, 0.78, 0.24],
                4.0,
            );
        }

        self.locked_target = Some(TargetId::Fighter(0));
        self.lock_progress = 1.0;
        self.shoot_cue = true;
        self.set_cursor_ndc(-0.18, -0.10);
        self.turret_track_lock = 1.0;
        self.turret_lead_locked = true;
        self.turret_aim_world = self.enemies[0].pos + self.enemies[0].vel * 0.32;

        // Swivel dorsal & ventral turrets hard off-boresight toward target 0 so you SEE them swiveling!
        let inv_q = self.player_orient.inverse();
        let d_loc = inv_q * (self.turret_aim_world - (self.player_pos + self.player_orient * self.dorsal_turret.local_mount));
        let _ = self.dorsal_turret.slew_toward_local(d_loc, 100.0, 1.0);
        self.dorsal_turret.world_aim_dir = (self.player_orient * self.dorsal_turret.local_barrel_dir()).normalize();
        self.dorsal_turret.muzzle_flash = 0.9;

        // Emit BOTH twin always-forward heavy gold-amber wingtip bolts straight ahead AND swiveling emerald dorsal turret bolts!
        let fwd_n = self.forward();
        let right_n = self.right();
        let up_n = self.up();
        for sx in [-4.8f32, 4.8] {
            let origin = self.player_pos + right_n * sx + fwd_n * 3.8 - up_n * 0.15;
            for k in 0..3 {
                let dist = 12.0 + (k as f32) * 30.0;
                self.bolts.push(SpaceBolt {
                    pos: origin + fwd_n * dist,
                    vel: fwd_n * (BOLT_SPEED_PLAYER * 1.08),
                    ttl: 1.4,
                    from_player: true,
                    from_wingman: false,
                    from_neutral: false,
                    damage: 24.0,
                    color: [1.0, 0.78, 0.22],
                    length: 6.0,
                });
            }
        }
        let dorsal_o = self.player_pos + self.player_orient * self.dorsal_turret.local_mount;
        let bdir = (self.turret_aim_world - dorsal_o).normalize();
        for k in 0..4 {
            let dist = 16.0 + (k as f32) * 26.0;
            self.bolts.push(SpaceBolt {
                pos: dorsal_o + bdir * dist,
                vel: bdir * BOLT_SPEED_PLAYER,
                ttl: 1.4,
                from_player: true,
                from_wingman: false,
                from_neutral: false,
                damage: 11.0,
                color: [0.22, 1.0, 0.56],
                length: 5.2,
            });
        }
        // Curving CM-3 Concussion Missile with gorgeous contrail ribbon
        let mut cmsl_trail = Vec::new();
        for k in 0..16 {
            let t = k as f32 / 15.0;
            let p = self.player_pos.lerp(self.enemies[0].pos, t * 0.72)
                + Vec3::new(-(t * PI).sin() * 14.0, -(t * PI).sin() * 6.0, 0.0);
            cmsl_trail.push(p);
        }
        let cmsl_pos = *cmsl_trail.last().unwrap();
        self.missiles.push(GuidedMissile {
            pos: cmsl_pos,
            vel: (self.enemies[0].pos - cmsl_pos).normalize() * 340.0,
            ttl: 4.0,
            age: 0.6,
            from_player: true,
            from_neutral: false,
            kind: OrdnanceKind::Concussion,
            target: Some(TargetId::Fighter(0)),
            target_player: false,
            decoyed: false,
            was_close_threat: false,
            speed: 375.0,
            max_turn_accel: 54.0,
            damage: 92.0,
            splash_radius: 14.0,
            trail: cmsl_trail,
        });
        // Curving Glowing Blue-White Proton Torpedo streaking toward the Capital Cruiser!
        let mut torp_trail = Vec::new();
        let sub_pos = self.capital.subsystem_world_pos(0);
        for k in 0..18 {
            let t = k as f32 / 17.0;
            let p = self.player_pos.lerp(sub_pos, t * 0.66)
                + Vec3::new((t * PI).sin() * 20.0, (t * PI).sin() * 11.0, 0.0);
            torp_trail.push(p);
        }
        let torp_pos = *torp_trail.last().unwrap();
        self.missiles.push(GuidedMissile {
            pos: torp_pos,
            vel: (sub_pos - torp_pos).normalize() * 290.0,
            ttl: 5.0,
            age: 0.9,
            from_player: true,
            from_neutral: false,
            kind: OrdnanceKind::ProtonTorpedo,
            target: Some(TargetId::Subsystem(0)),
            target_player: false,
            decoyed: false,
            was_close_threat: false,
            speed: 295.0,
            max_turn_accel: 34.0,
            damage: 235.0,
            splash_radius: 34.0,
            trail: torp_trail,
        });
        // Mid-air fireball + flying wreckage debris off the starboard bow!
        self.spawn_explosion_and_debris(Vec3::new(34.0, 26.0, -215.0), Vec3::new(-12.0, 4.0, -20.0), 22.0, 8, [1.0, 0.56, 0.16]);

        // Subtle wingtip vortices ONLY for High-G shots (clean unobstructed hull in standard chase & FA-Off!)
        for tr in &mut self.wingtip_trails {
            tr.clear();
        }
        if shot_mode == "highg" {
            for (si, sx) in [-5.8f32, 5.8].into_iter().enumerate() {
                for k in 0..14 {
                    let t = k as f32 / 13.0;
                    let p = self.player_pos + self.right() * sx - self.forward() * ((1.0 - t) * 24.0) - self.up() * ((1.0 - t) * 3.5);
                    self.wingtip_trails[si].push((p, t * 0.45));
                }
            }
        }

        match shot_mode {
            "capital" => {
                // Heroic movie close-up flyby past our sculpted, retail-armored Capital Warship!
                self.camera_mode = SpaceCameraMode::Chase;
                self.capital.pos = Vec3::new(18.0, 6.0, -185.0);
                self.capital.orient = Quat::from_euler(glam::EulerRot::YXZ, 0.72, 0.10, -0.06);
                self.player_pos = Vec3::new(-48.0, 26.0, -76.0);
                self.player_orient = Quat::from_euler(glam::EulerRot::YXZ, -0.42, -0.10, -0.28);
                self.player_vel = self.forward() * 142.0;
                self.cam_pos = self.player_pos - self.forward() * 20.0 + self.up() * 5.2 + self.right() * 2.5;
                self.cam_look = self.capital.pos + Vec3::new(0.0, 8.0, 0.0);
                self.cam_up = Vec3::Y;
                self.locked_target = Some(TargetId::Subsystem(0));
            }
            "cockpit" => {
                self.camera_mode = SpaceCameraMode::Cockpit;
                self.ang_vel = Vec3::new(0.22, -0.18, 0.48);
                self.cockpit_yoke_pitch = 0.14;
                self.cockpit_yoke_roll = -0.26;
                self.cockpit_throttle_reach = 0.0; // Both gloved hands gripping yoke in tight combat bank!
                self.cockpit_freelook = glam::Vec2::ZERO;
                self.throttle = 0.84;
                self.turret_heat = 36.0;
                self.lock_progress = 0.76;
                self.cockpit_cannon_flash = 0.62;
                // Showcase directional 4-quadrant shields live: rear quadrant strained amber after tail fire while Fore/Sides stay strong!
                self.shield_quads = [
                    self.max_quad_shield,
                    self.max_quad_shield * 0.92,
                    self.max_quad_shield * 0.34,
                    self.max_quad_shield * 0.96,
                ];
                self.shield_quad_flash = [0.0, 0.0, 0.62, 0.0];
                self.shield_hit_flash = 0.0;
                self.sync_aggregate_shield();
                // Stage clear above-plane & below-plane fighters so 3D radar vertical drop-stems shine!
                if let Some(e0) = self.enemies.get_mut(0) {
                    e0.pos = Vec3::new(-36.0, 52.0, -210.0); // High ABOVE plane (+40m)!
                }
                if let Some(e1) = self.enemies.get_mut(1) {
                    e1.pos = Vec3::new(48.0, -34.0, -225.0); // Deep BELOW plane (-46m)!
                }
                self.say(
                    "ATTON",
                    "WEAPONS HOT! LOCKING ONTO EXCHANGE CONVOY ESCORTS -- HOLD ON!",
                    [0.32, 0.94, 0.76],
                    4.0,
                );
                self.update_camera(1.0);
            }
            "cockpit_right" => {
                // Atton glancing RIGHT (`-64°`) from the left pilot seat across the wide 2-seat cabin into the
                // sculpted right co-pilot leather seat (`x=+0.55`), glowing cyan navicomputer & center walkway!
                self.camera_mode = SpaceCameraMode::Cockpit;
                self.ang_vel = Vec3::new(0.06, -0.04, 0.12);
                self.cockpit_yoke_pitch = 0.06;
                self.cockpit_yoke_roll = -0.10;
                self.cockpit_throttle_reach = 0.0;
                self.cockpit_freelook = glam::Vec2::new(-1.12, -0.06);
                self.throttle = 0.86;
                self.lock_progress = 0.76;
                self.cockpit_cannon_flash = 0.0;
                self.radio = None;
                self.update_camera(1.0);
            }
            "cockpit_left" => {
                // Atton glancing LEFT (`+42°`) toward the port side throttle quadrant & OT targeting CRT!
                self.camera_mode = SpaceCameraMode::Cockpit;
                self.ang_vel = Vec3::new(0.06, -0.04, 0.12);
                self.cockpit_yoke_pitch = 0.06;
                self.cockpit_yoke_roll = -0.10;
                self.cockpit_throttle_reach = 1.0; // Left hand resting palm-down on port side throttle lever!
                self.cockpit_freelook = glam::Vec2::new(0.72, -0.14);
                self.throttle = 0.86;
                self.lock_progress = 0.76;
                self.cockpit_cannon_flash = 0.0;
                self.radio = None;
                self.update_camera(1.0);
            }
            "cockpit_throttle" => {
                // Close-up cockpit QA view showing Atton's bare-fingered oxblood-gauntlet left hand palm-down
                // on the port side sliding throttle T-bar (`x=-0.98`) AND his right hand gripping the Corellian flight yoke!
                self.camera_mode = SpaceCameraMode::Cockpit;
                self.ang_vel = Vec3::new(0.06, -0.04, 0.12);
                self.cockpit_yoke_pitch = 0.06;
                self.cockpit_yoke_roll = -0.14;
                self.cockpit_throttle_reach = 1.0;
                self.cockpit_freelook = glam::Vec2::new(0.32, -0.34);
                self.throttle = 0.82;
                self.lock_progress = 0.76;
                self.cockpit_cannon_flash = 0.0;
                self.radio = None;
                self.update_camera(1.0);
            }
            "stealth" => {
                // Long-range Stealth Approach QA view: Stealth Baffles active (shields 0, +45% ambush ready,
                // violet visor edge, Target ID datapad + 3-row reticle showing exact canonical ship class!).
                self.camera_mode = SpaceCameraMode::Cockpit;
                self.player_detected = false;
                self.stealth_active = true;
                self.ambush_strike_ready = true;
                self.detection_meter = 0.38;
                self.shield_quads = [0.0; 4];
                self.shield = 0.0;
                self.throttle = 0.48;
                self.afterburner_active = false;
                self.lock_progress = 1.0;
                self.shoot_cue = true;
                self.cockpit_throttle_reach = 0.0;
                self.cockpit_freelook = glam::Vec2::ZERO;
                self.say(
                    "BAO-DUR",
                    "SENSOR BAFFLES ENGAGED -- DEFLECTORS OFFLINE & WEAPON HEAT SPIKING! CLOSE IN QUIETLY FOR THE AMBUSH!",
                    [0.64, 0.46, 1.0],
                    4.2,
                );
                self.update_camera(1.0);
            }
            "debrief" => {
                self.loadout.concussion = 14;
                self.loadout.proton_torps = 4;
                self.loadout.cluster_pods = 6;
                self.loadout.flares = 3;
                self.kills_fighters = 10;
                self.fighter_loot_drops = 11;
                self.ace_killed = true;
                self.kills_neutral = 2;
                self.neutral_loot_drops = 2;
                self.loot_credits = 2140;
                self.dark_side_points = 18;
                self.missiles_evaded = 3;
                self.kills_subsystems = 0;
                self.kills_debris = 1;
                self.shots_fired = 148;
                self.shots_hit = 112;
                self.elapsed = 118.4;
                self.score = 8100;
                self.won = true;
                self.landing_approach = true;
                self.finished = true;
                self.bounty_awarded = self.mission.reward_credits();
                self.loadout.credits = 2450 + self.bounty_awarded + self.loot_credits;
                self.phase = CombatPhase::Debrief;
                self.debrief_timer = 1.0;
                self.cam_pos = self.player_pos + Vec3::new(17.0, 7.0, 18.0);
                self.cam_look = self.player_pos;
                self.cam_up = Vec3::Y;
            }
            "outro" => {
                self.campaign_segment = Some(SpaceTurretSegment::DxunApproach421);
                self.won = true;
                self.finished = true;
                self.landing_approach = true;
                self.phase = CombatPhase::Outro;
                self.outro_timer = 1.5;
                self.afterburner_active = true;
                self.engine_burn = 1.35;
                self.say(
                    "ATTON",
                    "THAT'S THE LAST OF THE ONDERONIAN FIGHTERS! BLOCKADE'S TOO HOT -- PUNCHING FOR DXUN'S JUNGLE MOON!",
                    [0.24, 1.0, 0.56],
                    8.0,
                );
                let fwd = self.forward();
                let right = self.right();
                let up = self.up();
                self.cam_pos = self.player_pos - fwd * 24.5 + right * 14.5 + up * 6.2;
                self.cam_look = self.player_pos + fwd * 14.0;
                self.cam_up = Vec3::Y;
            }
            "full_map" => {
                self.radar_zoom = RadarZoom::FullMap;
                self.camera_mode = SpaceCameraMode::Chase;
                self.cam_pos = self.player_pos - self.forward() * 21.0 + self.up() * 5.4 + self.right() * 2.2;
                self.cam_look = self.player_pos + self.forward() * 88.0;
                self.cam_up = self.up();
            }
            "ehawk_hero" => {
                // Close-up ILM hero beauty shot of the photoreal remastered Ebon Hawk + orbital freighters!
                self.camera_mode = SpaceCameraMode::Chase;
                self.cam_pos = self.player_pos + self.right() * 11.0 + self.up() * 4.2 - self.forward() * 14.5;
                self.cam_look = self.player_pos + self.forward() * 6.0;
                self.cam_up = Vec3::Y;
            }
            "mihaly_sun" => {
                // Ace Combat 7 Mihaly Sun-Climb: Ebon Hawk pitches steeply up directly into Onderon's star Japrael!
                self.camera_mode = SpaceCameraMode::Chase;
                self.player_pos = Vec3::new(0.0, 42.0, -60.0);
                self.player_orient = Quat::from_euler(glam::EulerRot::YXZ, -0.22, 0.44, -0.20);
                self.player_vel = self.forward() * 165.0;
                self.speed = 165.0;
                self.afterburner_active = true;
                self.engine_burn = 1.35;
                self.cam_pos = self.player_pos - self.forward() * 20.5 + self.up() * 4.4 + self.right() * 2.0;
                self.cam_look = self.player_pos + self.forward() * 95.0;
                self.cam_up = self.up();
            }
            "death_spiral" => {
                // Dedicated Ace Combat 8 "Screaming Through Space on Fire" Death-Spiral + 3D Shockwave QA Shot!
                self.camera_mode = SpaceCameraMode::Chase;
                self.player_pos = Vec3::new(0.0, 0.0, 0.0);
                self.player_orient = Quat::from_euler(glam::EulerRot::YXZ, 0.05, 0.04, -0.14);
                self.player_vel = self.forward() * 195.0;
                self.speed = 195.0;
                self.afterburner_active = true;
                self.engine_burn = 1.15;
                if let Some(e0) = self.enemies.get_mut(0) {
                    e0.pos = Vec3::new(-18.0, 8.0, -96.0);
                    e0.vel = Vec3::new(34.0, -14.0, -52.0);
                    e0.hp = 1.0;
                    e0.shield = 0.0;
                }
                self.damage_fighter(0, 50.0, false, true);
                if let Some(e1) = self.enemies.get_mut(1) {
                    e1.pos = Vec3::new(28.0, 14.0, -130.0);
                    e1.vel = Vec3::new(-28.0, -18.0, -42.0);
                    e1.hp = 1.0;
                    e1.shield = 0.0;
                }
                self.damage_fighter(1, 50.0, false, true);
                // Advance 0.70s so the doomed fighter streaks diagonally across the sky trailing fire/smoke + shock-ring!
                let keys = HashSet::new();
                for _ in 0..22 {
                    self.step(1.0 / 30.0, &keys, false, false);
                }
                // Spawn one crisp mid-stage expanding 3D plasma shockwave detonation right on the starboard horizon!
                self.spawn_explosion_and_debris(
                    self.player_pos + self.forward() * 108.0 + self.right() * 26.0 + self.up() * 8.0,
                    Vec3::ZERO,
                    22.0,
                    12,
                    [1.0, 0.56, 0.14],
                );
                for _ in 0..7 {
                    self.step(1.0 / 30.0, &keys, false, false);
                }
                self.cam_pos = self.player_pos - self.forward() * 20.5 + self.up() * 5.2 + self.right() * 2.2;
                self.cam_look = self.player_pos + self.forward() * 92.0;
                self.cam_up = self.up();
            }
            "telos_ambush" | "telos_board" => {
                // Dedicated Telos Asteroid Belt QA Shot showcasing Jedi Starfighter Objective Trackers,
                // curved radial Hull/Shield arcs, weapon hardpoint sub-markers & purple Undivided boarding ring!
                self.camera_mode = SpaceCameraMode::Chase;
                self.player_pos = Vec3::new(0.0, 14.0, -110.0);
                self.player_orient = Quat::from_euler(glam::EulerRot::YXZ, 0.08, 0.02, -0.10);
                self.player_vel = self.forward() * 140.0;
                self.speed = 140.0;
                self.afterburner_active = true;
                self.engine_burn = 1.15;
                if let Some(f0) = self.supply_frigates.get_mut(0) {
                    f0.pos = Vec3::new(-46.0, 18.0, -295.0);
                    f0.orient = Quat::from_rotation_y(-0.48);
                    f0.shield = f0.max_shield * 0.72;
                    f0.hull = f0.max_hull * 0.92;
                }
                if let Some(f1) = self.supply_frigates.get_mut(1) {
                    if shot_mode == "telos_board" {
                        f1.pos = Vec3::new(92.0, -8.0, -340.0);
                    } else {
                        // Stage Velvet Tariff off-screen to the starboard rear so the Jedi Starfighter
                        // off-screen objective arrow with mini Hull/Shield arcs is verified live too!
                        f1.pos = Vec3::new(280.0, 42.0, -20.0);
                    }
                    f1.orient = Quat::from_rotation_y(0.35);
                }
                if shot_mode == "telos_board" {
                    for fi in 0..self.supply_frigates.len() {
                        for hi in 0..4 {
                            self.damage_frigate_hardpoint(fi, hi, 300.0, true);
                        }
                    }
                    self.convoy_morale_broken = true;
                    self.boarding_lock_progress = 0.68;
                    self.say(
                        "BAO-DUR",
                        "BOTH FRIGATES DISARMED! FLY INTO THE PURPLE DOCKING RING AROUND IRON LEDGER (OR PRESS [K]) TO BOARD WITH FORCE SIGHT!",
                        [0.78, 0.48, 1.0],
                        8.0,
                    );
                } else {
                    self.locked_target = Some(TargetId::FrigateHardpoint(0, 0));
                    self.lock_progress = 1.0;
                    self.shoot_cue = true;
                    self.say(
                        "ATTON",
                        "STRIP THEIR TURRETS & MISSILE LAUNCHERS -- HULLS ARE ARMORED AGAINST STRAY FIRE UNLESS YOU LOCK THE HULL FOR DARK SIDE!",
                        [0.20, 0.92, 1.0],
                        8.0,
                    );
                }
                self.shield_quads = [
                    self.max_quad_shield,
                    self.max_quad_shield * 0.92,
                    self.max_quad_shield * 0.34,
                    self.max_quad_shield * 0.96,
                ];
                self.shield_quad_flash = [0.0, 0.0, 0.62, 0.0];
                self.shield_hit_flash = 0.0;
                self.sync_aggregate_shield();
                self.cam_pos = self.player_pos - self.forward() * 21.0 + self.up() * 5.2 + self.right() * 2.0;
                self.cam_look = self.player_pos + self.forward() * 96.0;
                self.cam_up = self.up();
            }
            "turntable_ehawk" => {
                self.studio_showcase = Some(1);
            }
            "turntable_fighters" => {
                self.studio_showcase = Some(2);
            }
            "turntable_capitals" => {
                self.studio_showcase = Some(3);
            }
            "turntable_queue_a" => {
                self.studio_showcase = Some(4);
            }
            "turntable_queue_b" => {
                self.studio_showcase = Some(5);
            }
            "turntable_mando" => {
                self.studio_showcase = Some(6);
            }
            "turntable_hutt_exchange" => {
                self.studio_showcase = Some(7);
            }
            "turntable_ordnance" => {
                self.studio_showcase = Some(8);
            }
            _ => {
                self.camera_mode = SpaceCameraMode::Chase;
                self.cam_pos = self.player_pos - self.forward() * 21.0 + self.up() * 5.4 + self.right() * 2.2;
                self.cam_look = self.player_pos + self.forward() * 88.0;
                self.cam_up = self.up();
            }
        }
    }

    /// Clean, uncluttered, HUD-free studio turntable renderer framing EVERY 3951 BBY ship class
    /// up close on the RX 7900 XTX so silhouettes, bevels, canopies, dishes & normal maps are
    /// inspected ruthlessly at 1920x1080!
    fn build_studio_showcase(
        &self,
        page: u8,
        aspect: f32,
    ) -> (
        Uniforms3D,
        Vec<(SpaceModelId, Mat4)>,
        Vec<Vert3D>,
        Vec<Vert3D>,
        Vec<Vert2D>,
        (u32, u32),
    ) {
        let mut instances: Vec<(SpaceModelId, Mat4)> = Vec::with_capacity(12);
        let mb = MeshBuilder::new();
        let add_fx = MeshBuilder::new();

        let (cam_pos, cam_look, fov_deg) = match page {
            // Page 1: Hero Ebon Hawk 4-Angle Close-Up (Front 3/4 + Stern 3/4 + Dorsal Top-Down + Ventral Belly!)
            1 => {
                let q_front = Quat::from_euler(glam::EulerRot::YXZ, 2.38, -0.24, 0.14);
                let q_stern = Quat::from_euler(glam::EulerRot::YXZ, -0.56, -0.20, -0.10);
                let q_dorsal = Quat::from_euler(glam::EulerRot::YXZ, 0.45, 1.18, 0.0);
                let q_ventral = Quat::from_euler(glam::EulerRot::YXZ, 0.45, -1.18, 0.0);
                instances.push((SpaceModelId::EbonHawk, Mat4::from_translation(Vec3::new(-9.6, 5.2, 0.0)) * Mat4::from_quat(q_front)));
                instances.push((SpaceModelId::EbonHawk, Mat4::from_translation(Vec3::new(9.6, 5.2, 0.0)) * Mat4::from_quat(q_stern)));
                instances.push((SpaceModelId::EbonHawk, Mat4::from_translation(Vec3::new(-8.6, -5.8, 0.0)) * Mat4::from_quat(q_dorsal)));
                instances.push((SpaceModelId::EbonHawk, Mat4::from_translation(Vec3::new(8.6, -5.8, 0.0)) * Mat4::from_quat(q_ventral)));
                (Vec3::new(0.0, 0.5, 31.0), Vec3::new(0.0, -0.3, 0.0), 42.0f32)
            }
            // Page 2: Core 5 Starfighters (Aurek, S-100 Stinger, Ace S-250 Chela, Sith Twin-Foil, Herald Gunship!)
            2 => {
                let q_a = Quat::from_euler(glam::EulerRot::YXZ, 2.45, -0.26, 0.14);
                let q_b = Quat::from_euler(glam::EulerRot::YXZ, 2.52, -0.24, -0.12);
                instances.push((SpaceModelId::AurekStrikefighter, Mat4::from_translation(Vec3::new(-18.0, 6.2, 0.0)) * Mat4::from_quat(q_a)));
                instances.push((SpaceModelId::S100Stinger, Mat4::from_translation(Vec3::new(0.0, 6.4, 0.0)) * Mat4::from_quat(q_a)));
                instances.push((SpaceModelId::S250ChelaAce, Mat4::from_translation(Vec3::new(18.5, 6.4, 0.0)) * Mat4::from_quat(q_b)));
                instances.push((SpaceModelId::SithInterceptor, Mat4::from_translation(Vec3::new(-11.0, -7.2, 2.0)) * Mat4::from_quat(q_a)));
                instances.push((SpaceModelId::HeraldGunship, Mat4::from_translation(Vec3::new(11.5, -7.4, 0.0)) * Mat4::from_quat(q_b) * Mat4::from_scale(Vec3::splat(0.74))));
                (Vec3::new(0.0, 2.0, 39.0), Vec3::new(0.0, 0.0, 0.0), 44.0f32)
            }
            // Page 3: Republic & Sith Capital Warships (Hammerhead, Foray, Inexpugnable Carrier, Interdictor, Centurion, Swiftsure Battleship!)
            3 => {
                let q_cap = Quat::from_euler(glam::EulerRot::YXZ, 2.28, -0.24, 0.06);
                let q_inex = Quat::from_euler(glam::EulerRot::YXZ, 2.46, -0.58, 0.14);
                let q_cap2 = Quat::from_euler(glam::EulerRot::YXZ, 2.42, -0.22, -0.06);
                instances.push((SpaceModelId::HammerheadCruiser, Mat4::from_translation(Vec3::new(-182.0, 74.0, 0.0)) * Mat4::from_quat(q_cap)));
                instances.push((SpaceModelId::ForayCruiser, Mat4::from_translation(Vec3::new(0.0, 76.0, 34.0)) * Mat4::from_quat(q_cap) * Mat4::from_scale(Vec3::splat(1.45))));
                instances.push((SpaceModelId::InexpugnableCarrier, Mat4::from_translation(Vec3::new(184.0, 72.0, 0.0)) * Mat4::from_quat(q_inex) * Mat4::from_scale(Vec3::splat(0.92))));
                instances.push((SpaceModelId::InterdictorCruiser, Mat4::from_translation(Vec3::new(-182.0, -82.0, 20.0)) * Mat4::from_quat(q_cap) * Mat4::from_scale(Vec3::splat(1.18))));
                instances.push((SpaceModelId::RepublicBattleship, Mat4::from_translation(Vec3::new(0.0, -84.0, -10.0)) * Mat4::from_quat(q_cap) * Mat4::from_scale(Vec3::splat(0.84))));
                instances.push((SpaceModelId::CenturionDreadnought, Mat4::from_translation(Vec3::new(182.0, -84.0, -10.0)) * Mat4::from_quat(q_cap2) * Mat4::from_scale(Vec3::splat(0.84))));
                (Vec3::new(0.0, 10.0, 465.0), Vec3::new(0.0, -4.0, 0.0), 44.0f32)
            }
            // Page 4: Orbital Queue Fleet A (Dynamic Merchant, Lethisk Armed Freighter, Class VI Bulk Hauler, Ministry Shuttle!)
            4 => {
                let q_f = Quat::from_euler(glam::EulerRot::YXZ, 2.36, -0.28, 0.08);
                let q_f2 = Quat::from_euler(glam::EulerRot::YXZ, 2.48, -0.26, -0.08);
                instances.push((SpaceModelId::DynamicMerchant, Mat4::from_translation(Vec3::new(-32.0, 16.0, 4.0)) * Mat4::from_quat(q_f) * Mat4::from_scale(Vec3::splat(1.25))));
                instances.push((SpaceModelId::LethiskFreighter, Mat4::from_translation(Vec3::new(28.0, 16.0, 2.0)) * Mat4::from_quat(q_f2)));
                instances.push((SpaceModelId::ClassViHauler, Mat4::from_translation(Vec3::new(-28.0, -19.0, -8.0)) * Mat4::from_quat(q_f) * Mat4::from_scale(Vec3::splat(0.76))));
                instances.push((SpaceModelId::MinistryShuttle, Mat4::from_translation(Vec3::new(32.0, -18.0, 4.0)) * Mat4::from_quat(q_f2) * Mat4::from_scale(Vec3::splat(1.30))));
                (Vec3::new(0.0, 4.0, 88.0), Vec3::new(0.0, -1.0, 0.0), 44.0f32)
            }
            // Page 5: Orbital Queue Fleet B (HoloNet Comms Relay Ship, KT-400 Tri-Hull Droid Carrier, Tibanna-IX Fuel Tanker!)
            5 => {
                let q_f = Quat::from_euler(glam::EulerRot::YXZ, 2.34, -0.26, 0.08);
                let q_f2 = Quat::from_euler(glam::EulerRot::YXZ, 2.46, -0.24, -0.08);
                instances.push((SpaceModelId::HoloNetComms, Mat4::from_translation(Vec3::new(-38.0, 14.0, 4.0)) * Mat4::from_quat(q_f)));
                instances.push((SpaceModelId::Kt400Carrier, Mat4::from_translation(Vec3::new(36.0, 14.0, 2.0)) * Mat4::from_quat(q_f2) * Mat4::from_scale(Vec3::splat(0.95))));
                instances.push((SpaceModelId::TibannaTanker, Mat4::from_translation(Vec3::new(0.0, -21.0, 2.0)) * Mat4::from_quat(q_f) * Mat4::from_scale(Vec3::splat(0.95))));
                (Vec3::new(0.0, 4.0, 96.0), Vec3::new(0.0, -2.0, 0.0), 44.0f32)
            }
            // Page 6: MANDALORIAN NEO-CRUSADER ARMADA (Davaab Fighter, Basilisk War Droid, Jehavey'ir Frigate, Kandosii Dreadnought!)
            6 => {
                let q_a = Quat::from_euler(glam::EulerRot::YXZ, 2.38, -0.26, 0.12);
                let q_b = Quat::from_euler(glam::EulerRot::YXZ, 2.48, -0.24, -0.08);
                instances.push((SpaceModelId::MandoDavaab, Mat4::from_translation(Vec3::new(-54.0, 30.0, 12.0)) * Mat4::from_quat(q_a) * Mat4::from_scale(Vec3::splat(3.4))));
                instances.push((SpaceModelId::MandoBasilisk, Mat4::from_translation(Vec3::new(48.0, 30.0, 10.0)) * Mat4::from_quat(q_b) * Mat4::from_scale(Vec3::splat(3.2))));
                instances.push((SpaceModelId::MandoJehaveyir, Mat4::from_translation(Vec3::new(-64.0, -32.0, 0.0)) * Mat4::from_quat(q_a) * Mat4::from_scale(Vec3::splat(0.75))));
                instances.push((SpaceModelId::MandoKandosii, Mat4::from_translation(Vec3::new(56.0, -34.0, -14.0)) * Mat4::from_quat(q_b) * Mat4::from_scale(Vec3::splat(0.46))));
                (Vec3::new(0.0, 6.0, 198.0), Vec3::new(0.0, -2.0, 0.0), 44.0f32)
            }
            // Page 7: HUTT CARTEL & EXCHANGE SYNDICATE FLEETS (Hutt Fighter, Gilded Minstrel Yacht, Chelandion Cruiser, Exchange Fighter, G0-T0's Vision Yacht!)
            7 => {
                let q_a = Quat::from_euler(glam::EulerRot::YXZ, 2.34, -0.28, 0.10);
                let q_b = Quat::from_euler(glam::EulerRot::YXZ, 2.48, -0.24, -0.08);
                instances.push((SpaceModelId::HuttFighter, Mat4::from_translation(Vec3::new(-78.0, 38.0, 18.0)) * Mat4::from_quat(q_a) * Mat4::from_scale(Vec3::splat(3.6))));
                instances.push((SpaceModelId::HuttYacht, Mat4::from_translation(Vec3::new(0.0, 38.0, 10.0)) * Mat4::from_quat(q_a) * Mat4::from_scale(Vec3::splat(0.88))));
                instances.push((SpaceModelId::ExchangeFighter, Mat4::from_translation(Vec3::new(82.0, 38.0, 18.0)) * Mat4::from_quat(q_b) * Mat4::from_scale(Vec3::splat(3.6))));
                instances.push((SpaceModelId::HuttCruiser, Mat4::from_translation(Vec3::new(-64.0, -36.0, -10.0)) * Mat4::from_quat(q_a) * Mat4::from_scale(Vec3::splat(0.62))));
                instances.push((SpaceModelId::ExchangeYacht, Mat4::from_translation(Vec3::new(66.0, -36.0, -4.0)) * Mat4::from_quat(q_b) * Mat4::from_scale(Vec3::splat(0.82))));
                (Vec3::new(0.0, 8.0, 224.0), Vec3::new(0.0, -2.0, 0.0), 44.0f32)
            }
            // Page 8: PHYSICAL 3D PBR STAR WARS ORDNANCE CLOSE-UP (CM-3 Concussion, PT-7 Proton Torpedo, S-4 Cluster, Heavy Ion Bomb!)
            _ => {
                let q_o = Quat::from_euler(glam::EulerRot::YXZ, 2.15, -0.26, 0.18);
                let q_o2 = Quat::from_euler(glam::EulerRot::YXZ, 2.25, -0.24, -0.14);
                instances.push((SpaceModelId::MissileConcussion, Mat4::from_translation(Vec3::new(-3.8, 2.1, 0.0)) * Mat4::from_quat(q_o)));
                instances.push((SpaceModelId::MissileProton, Mat4::from_translation(Vec3::new(3.8, 2.1, 0.0)) * Mat4::from_quat(q_o2)));
                instances.push((SpaceModelId::MissileCluster, Mat4::from_translation(Vec3::new(-3.6, -2.2, 0.0)) * Mat4::from_quat(q_o) * Mat4::from_scale(Vec3::splat(1.22))));
                instances.push((SpaceModelId::MissileIon, Mat4::from_translation(Vec3::new(3.6, -2.2, 0.0)) * Mat4::from_quat(q_o2)));
                (Vec3::new(0.0, 0.4, 13.5), Vec3::new(0.0, -0.1, 0.0), 42.0f32)
            }
        };

        let proj = Mat4::perspective_rh(fov_deg.to_radians(), aspect, 0.5, 3600.0);
        let view = Mat4::look_at_rh(cam_pos, cam_look, Vec3::Y);
        let vp = proj * view;
        let sun_dir = Vec3::new(0.55, 0.58, 0.60).normalize();
        let (sh_ext, sh_depth, sh_bias) = match page {
            1 => (24.0f32, 80.0f32, 0.032f32),
            2 => (34.0, 95.0, 0.045),
            3 => (295.0, 500.0, 0.36),
            6 | 7 => (145.0, 260.0, 0.16),
            8 => (12.0, 42.0, 0.016),
            _ => (62.0, 150.0, 0.085),
        };
        let shadow_vp = Self::compute_shadow_vp(Vec3::ZERO, sun_dir, sh_ext, sh_depth);
        let uniforms = Uniforms3D {
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: vp.inverse().to_cols_array_2d(),
            light_view_proj: shadow_vp.to_cols_array_2d(),
            cam_pos: cam_pos.extend(1.0).to_array(),
            light_dir: sun_dir.extend(0.0).to_array(),
            sky_top: [0.006, 0.012, 0.026, 1.0],
            sky_horizon: [0.024, 0.056, 0.115, 1.0],
            sky_accent: [0.36, 0.72, 1.0, 1.0],
            params: [1.0, 1.0, 0.0, 2.0],
            bike_light_pos: [0.0, -40.0, 40.0, 0.0],
            bike_light_col: [1.0, 0.58, 0.22, 1.0],
            planet_light: [0.34, 0.68, 0.96, 0.64],
            sun_color: [1.0, 0.94, 0.82, sh_bias],
        };
        (uniforms, instances, mb.verts, add_fx.verts, Vec::new(), (1920, 1080))
    }

    /// Texel-snapped orthographic directional shadow camera aligned to the system star (`sun_dir`).
    fn compute_shadow_vp(center: Vec3, sun_dir: Vec3, half_extent: f32, depth_span: f32) -> Mat4 {
        let dir = sun_dir.normalize_or_zero();
        let up = if dir.y.abs() > 0.92 { Vec3::X } else { Vec3::Y };
        let view = Mat4::look_at_rh(center + dir * depth_span, center, up);
        let texel = (half_extent * 2.0) / 2048.0;
        let wz = view.transform_point3(Vec3::ZERO);
        let snap_x = (wz.x / texel).round() * texel - wz.x;
        let snap_y = (wz.y / texel).round() * texel - wz.y;
        let proj = Mat4::orthographic_rh(
            -half_extent,
            half_extent,
            -half_extent,
            half_extent,
            1.0,
            depth_span * 2.0 + 40.0,
        );
        proj * Mat4::from_translation(Vec3::new(snap_x, snap_y, 0.0)) * view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_sim::phase_d::{MAX_CONCUSSION_MISSILES, MAX_PROTON_TORPEDOES, MAX_QAAM_MISSILES};

    #[test]
    fn ebon_hawk_right_handed_quaternion_high_g_and_psm_drift() {
        // Verify KOTOR v_ehawk (-X cockpit nose, +X twin stern engines, +Y starboard, +Z dorsal)
        // maps strictly right-handed (det == +1) to (-Z forward, +X right, +Y up)!
        let ex = kotor_ehawk_to_ship(Vec3::X);
        let ey = kotor_ehawk_to_ship(Vec3::Y);
        let ez = kotor_ehawk_to_ship(Vec3::Z);
        assert_eq!(kotor_ehawk_to_ship(Vec3::NEG_X), Vec3::NEG_Z, "-X cockpit nose must face -Z forward");
        assert_eq!(ex, Vec3::Z, "+X twin engine stern must face +Z rear");
        assert_eq!(ey, Vec3::X, "+Y starboard must map to +X right");
        assert_eq!(ez, Vec3::Y, "+Z dorsal must map to +Y up");
        assert!(ex.cross(ey).dot(ez) > 0.99, "kotor_ehawk_to_ship must be strictly right-handed (det=+1)");

        let mut sf = StarfighterState::new(StarfighterMission::OnderonBlockade);
        assert_eq!(sf.control_mode, FlightControlMode::ExpertRoll);
        assert!(sf.flight_assist, "Flight Assist must default ON");
        let mut keys = HashSet::new();
        // Exact AC8 High-G Turn: Shift + Ctrl + Pitch Up (S / pull back)
        keys.insert(KeyCode::ShiftLeft);
        keys.insert(KeyCode::ControlLeft);
        keys.insert(KeyCode::KeyS);
        for _ in 0..24 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.high_g_active, "Shift+Ctrl+Pitch must engage AC8 High-G turn");
        assert!(sf.g_load > 3.5, "High-G turn must generate strong G-load, got {}", sf.g_load);
        assert!(sf.forward().y > 0.25, "AC8 S / pull-back must pitch the nose UP (+Y)");

        // Bleeding below 66 m/s while holding High-G + Pitch triggers Post-Stall Maneuver (PSM)
        sf.speed = 48.0;
        sf.step(1.0 / 30.0, &keys, false, false);
        assert!(sf.psm_active, "Low-speed High-G pull must engage Post-Stall Maneuver drift");
    }

    #[test]
    fn flight_assist_off_preserves_momentum_for_backwards_firing_and_reengage_applies_drag_and_rcs() {
        let mut sf = StarfighterState::new(StarfighterMission::OnderonBlockade);
        assert!(sf.flight_assist);
        let init_vel = sf.player_vel;
        assert!(init_vel.z < -90.0);

        // Toggle Flight Assist OFF via [Z] (Elite Dangerous Newtonian mode!)
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyZ);
        sf.step(1.0 / 30.0, &keys, false, false);
        keys.remove(&KeyCode::KeyZ);
        assert!(!sf.flight_assist, "[Z] must disengage Flight Assist");

        // Pitch hard UP (`S`) + Yaw (`Q`) + Roll (`A`) in FA OFF without thrust:
        // must fire pitch/yaw/roll RCS attitude bursts AND preserve original -Z momentum vector!
        keys.insert(KeyCode::KeyS);
        keys.insert(KeyCode::KeyQ);
        keys.insert(KeyCode::KeyA);
        for _ in 0..10 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.rcs_pitch > 0.4, "pitching up must fire pitch RCS jets (got {})", sf.rcs_pitch);
        assert!(sf.rcs_yaw > 0.4, "yawing left must fire yaw RCS jets (got {})", sf.rcs_yaw);
        assert!(sf.rcs_roll > 0.4, "rolling left must fire roll RCS jets (got {})", sf.rcs_roll);
        assert!(!sf.rcs_puffs.is_empty(), "active RCS jets must emit cold-gas air burst puffs");

        // Rotate full 180 deg backwards in FA OFF (pitch only) and verify momentum stays pointed along -Z!
        keys.clear();
        sf.ang_vel = Vec3::ZERO;
        sf.player_orient = Quat::IDENTITY;
        sf.player_vel = Vec3::new(0.0, 0.0, -120.0);
        keys.insert(KeyCode::KeyS);
        for _ in 0..40 {
            sf.step(1.0 / 30.0, &keys, false, false);
            if sf.forward().z > 0.88 {
                break;
            }
        }
        keys.remove(&KeyCode::KeyS);
        assert!(
            sf.forward().z > 0.80,
            "FA-Off spin must rotate nose backwards (+Z), fwd={:?}",
            sf.forward()
        );
        assert!(
            sf.player_vel.z < -115.0,
            "FA-Off coasting must preserve full Newtonian momentum (-Z) while facing backwards, vel={:?}",
            sf.player_vel
        );
        assert!(sf.fa_slip_deg > 130.0, "backwards drift must report >130 deg slip, got {}", sf.fa_slip_deg);

        // Fire guns backwards (`lmb = true`) while flying on original trajectory!
        sf.step(1.0 / 30.0, &keys, true, false);
        assert!(!sf.bolts.is_empty(), "must be able to fire turrets/lasers backwards in FA-Off drift");

        // Re-engage Flight Assist ON (`[Z]`) -> applies drag & velocity alignment back toward nose (+Z)!
        keys.insert(KeyCode::KeyZ);
        sf.step(1.0 / 30.0, &keys, false, false);
        keys.remove(&KeyCode::KeyZ);
        assert!(sf.flight_assist, "second [Z] press must re-engage Flight Assist");
        for _ in 0..24 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(
            sf.player_vel.dot(sf.forward()) > 0.0,
            "re-engaging FA ON must apply drag & realign velocity toward current heading, vel={:?} fwd={:?}",
            sf.player_vel,
            sf.forward()
        );
    }

    #[test]
    fn swiveling_turrets_track_off_boresight_and_fire_from_barrels() {
        let mut sf = StarfighterState::new(StarfighterMission::PeragusDebris);
        sf.set_cursor_ndc(0.55, -0.25); // Aim far starboard & dorsal!
        let mut keys = HashSet::new();
        for _ in 0..18 {
            sf.step(1.0 / 30.0, &keys, true, false);
        }
        assert!(
            sf.dorsal_turret.yaw.abs() > 0.18,
            "dorsal turret must visibly swivel off-boresight toward mouse aim (yaw={})",
            sf.dorsal_turret.yaw
        );
        assert!(!sf.bolts.is_empty(), "swiveling turrets must emit plasma bolts");

        // Verify forward heavy wingtip lasers ALWAYS fire straight ahead (`fwd`) even while turret locks off-boresight!
        let fwd = sf.forward();
        let gold_fwd_bolts: Vec<_> = sf
            .bolts
            .iter()
            .filter(|b| b.from_player && b.color[0] > 0.9 && b.color[1] > 0.7 && b.color[2] < 0.3)
            .collect();
        assert!(
            !gold_fwd_bolts.is_empty(),
            "forward heavy wingtip lasers must ALWAYS fire when firing even if turret aims far off-boresight"
        );
        for b in gold_fwd_bolts {
            let align = b.vel.normalize_or_zero().dot(fwd);
            assert!(
                align > 0.985,
                "forward heavy wingtip bolts must shoot strictly forward along nose (dot={align})"
            );
        }

        // Switch to Point-Defense mode (`F2`) and verify ventral turret intercepts tail threats
        keys.insert(KeyCode::F2);
        sf.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(sf.turret_order, TurretOrder::PointDefense);
    }

    #[test]
    fn lore_ordnance_pn_homing_flares_cloud_cover_and_credit_restock() {
        let mut sf = StarfighterState::new(StarfighterMission::UnknownRegionsVanguard);
        let init_cmsl = sf.loadout.concussion;
        let init_torp = sf.loadout.proton_torps;
        let init_flares = sf.loadout.flares;

        // Verify snappy lore-accurate 3951 BBY lock durations:
        // Cluster (0.48s) < CM-3 Concussion (0.62s) < Heavy Proton Torpedo (1.05s)!
        assert!((OrdnanceKind::ClusterConcussion.lock_duration_s(0) - 0.48).abs() < 0.01);
        assert!((OrdnanceKind::Concussion.lock_duration_s(0) - 0.62).abs() < 0.01);
        assert!((OrdnanceKind::ProtonTorpedo.lock_duration_s(0) - 1.05).abs() < 0.01);
        assert!(OrdnanceKind::Concussion.lock_duration_s(3) < OrdnanceKind::Concussion.lock_duration_s(0));

        // Place locked target dead ahead in cone: after 0.23s it MUST NOT be locked yet (non-instant!),
        // and crew gunners rapidly settle turret lock!
        sf.enemies[0].pos = sf.player_pos + sf.forward() * 220.0;
        sf.enemies[0].vel = sf.forward() * 55.0;
        sf.locked_target = Some(TargetId::Fighter(0));
        let mut keys = HashSet::new();
        for _ in 0..7 {
            sf.enemies[0].pos = sf.player_pos + sf.forward() * 220.0;
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(
            sf.lock_progress > 0.20 && sf.lock_progress < 0.70,
            "3951 BBY CM-3 lock must be snappy but NOT instant after 0.23s (got {})",
            sf.lock_progress
        );
        assert!(
            sf.turret_track_lock > 0.50,
            "crew-manned turrets must track the locked target (got {})",
            sf.turret_track_lock
        );

        // Hold target in cone for full ~1.0s -> achieves solid CM-3 Concussion lock + SHOOT cue!
        for _ in 0..25 {
            sf.enemies[0].pos = sf.player_pos + sf.forward() * 220.0;
            sf.enemies[0].vel = sf.forward() * 55.0;
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.lock_progress >= 0.99, "must achieve solid CM-3 Concussion lock within 1.0s");
        assert!(sf.shoot_cue, "favorable aspect must flash AC8 SHOOT cue");
        assert!(sf.turret_lead_locked, "crew gunners must achieve TURRET TRACK LOCK on held target");

        // Launch guided CM-3 Concussion Missile -> depletes magazine & spawns homing PN missile!
        keys.insert(KeyCode::Space);
        sf.step(1.0 / 30.0, &keys, false, false);
        keys.remove(&KeyCode::Space);
        assert_eq!(sf.loadout.concussion, init_cmsl - 1);
        assert!(sf.missiles.iter().any(|m| m.from_player && m.kind == OrdnanceKind::Concussion && m.target.is_some()));

        // Cycle Special Weapon (`F`) -> SP.W1 Proton Torpedo, then launch!
        keys.insert(KeyCode::KeyF);
        sf.step(1.0 / 30.0, &keys, false, false);
        keys.remove(&KeyCode::KeyF);
        assert_eq!(sf.active_ordnance, OrdnanceKind::ProtonTorpedo);
        sf.lock_progress = 1.0;
        keys.insert(KeyCode::Space);
        sf.step(1.0 / 30.0, &keys, false, false);
        keys.remove(&KeyCode::Space);
        assert_eq!(sf.loadout.proton_torps, init_torp - 1);

        // Countermeasure Flares (`C`): breaks incoming enemy missile lock cleanly!
        sf.missiles.push(GuidedMissile {
            pos: sf.player_pos + sf.forward() * 90.0,
            vel: -sf.forward() * 190.0,
            ttl: 5.0,
            age: 0.4,
            from_player: false,
            from_neutral: false,
            kind: OrdnanceKind::Concussion,
            target: None,
            target_player: true,
            decoyed: false,
            was_close_threat: true,
            speed: 220.0,
            max_turn_accel: 23.0,
            damage: 24.0,
            splash_radius: 12.0,
            trail: Vec::new(),
        });
        keys.insert(KeyCode::KeyC);
        sf.step(1.0 / 30.0, &keys, false, false);
        keys.remove(&KeyCode::KeyC);
        assert_eq!(sf.loadout.flares, init_flares - 1);
        assert!(sf.missiles.iter().filter(|m| !m.from_player).all(|m| m.decoyed));

        // Enter Debrief: munitions cost ZERO credits (auto-rearm FREE), credits buy permanent AC8 parts & SP.W!
        sf.phase = CombatPhase::Debrief;
        sf.finished = true;
        sf.won = true;
        assert_eq!(sf.loadout.restock_all_cost(), 0, "munitions must reset FREE (0 CR)");
        let creds_before = sf.loadout.credits;
        assert!(sf.handle_debrief_key(KeyCode::Digit1)); // Buy Hyper Ion Drives Tier 1 (500 CR)
        assert_eq!(sf.loadout.engine_tier, 1);
        assert!(sf.handle_debrief_key(KeyCode::Digit5)); // Unlock SPW3 QAAM (900 CR)
        assert!(sf.loadout.has_qaam());
        assert_eq!(sf.restock_spent, 500 + COST_SPW_QAAM);
        assert_eq!(sf.loadout.credits, creds_before - (500 + COST_SPW_QAAM));
        // Redeploying automatically resets ALL magazines (including newly unlocked QAAM) to 100% full for FREE!
        sf.redeploy_with_current_loadout();
        assert_eq!(sf.loadout.concussion, MAX_CONCUSSION_MISSILES);
        assert_eq!(sf.loadout.proton_torps, MAX_PROTON_TORPEDOES);
        assert_eq!(sf.loadout.qaam_missiles, MAX_QAAM_MISSILES);
        assert!(sf.loadout.afterburner_speed_mps() >= 370.0, "upgraded Ebon Hawk must be blazing fast!");
    }

    #[test]
    fn incoming_missile_evasion_by_hard_pitch_high_g_break() {
        let mut sf = StarfighterState::new(StarfighterMission::OnderonBlockade);
        // Spawn an incoming enemy missile closing from 95 m off our stern-right flank,
        // then yank RB+LB SHARP HIGH-G TURN + full Pitch UP to break its seeker cone!
        sf.missiles.push(GuidedMissile {
            pos: sf.player_pos + sf.right() * 78.0 - sf.forward() * 52.0,
            vel: (-sf.right() * 0.68 + sf.forward() * 0.73).normalize() * 215.0,
            ttl: 5.0,
            age: 0.5,
            from_player: false,
            from_neutral: false,
            kind: OrdnanceKind::Concussion,
            target: None,
            target_player: true,
            decoyed: false,
            was_close_threat: true,
            speed: 220.0,
            max_turn_accel: 22.0,
            damage: 24.0,
            splash_radius: 12.0,
            trail: Vec::new(),
        });
        // Slam RB + LB (SHARP HIGH-G TURN) + full pitch UP!
        sf.set_pad_input(FlightPadInput {
            active: true,
            pitch: 1.0,
            throttle: true,
            brake: true,
            ..Default::default()
        });
        let keys = HashSet::new();
        for _ in 0..30 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.high_g_active, "RB+LB+Pitch must engage SHARP HIGH-G TURN");
        assert!(sf.missiles_evaded >= 1, "Hard High-G pitch break must physically evade incoming missile!");
    }

    #[test]
    fn onderon_orbital_queue_chaos_iff_loot_dark_side_and_landing() {
        let mut sf = StarfighterState::new(StarfighterMission::OnderonBlockade);
        // 1. Before shooting: GREEN hostile fighters + BLUE friendly Republic ships + YELLOW neutral freighters lined up!
        assert_eq!(sf.capital.iff, ShipIff::Friendly, "Republic Hammerhead cruiser starts BLUE Friendly before chaos");
        assert!(sf.enemies.iter().any(|e| e.iff == ShipIff::Hostile), "Onderonian fighters deploy GREEN Hostile");
        assert!(sf.enemies.iter().any(|e| e.iff == ShipIff::Friendly), "Republic Foray/Diplomatic ships start BLUE Friendly");
        assert!(sf.enemies.iter().any(|e| e.iff == ShipIff::Neutral), "Lore-accurate freighters in queue start YELLOW Neutral");
        assert!(!sf.onderon_chaos_triggered);

        // 2. First shot fired triggers ORBITAL CHAOS: all surrounding blockade/freighter ships flip YELLOW & fire at each other!
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyG);
        for _ in 0..30 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        keys.remove(&KeyCode::KeyG);
        assert!(sf.onderon_chaos_triggered, "Shooting must trigger Onderon orbital chaos!");
        assert_eq!(sf.capital.iff, ShipIff::Neutral, "Hammerhead cruiser turns YELLOW Neutral in orbital chaos");
        assert!(
            sf.enemies.iter().filter(|e| e.class.is_orbital_fleet()).all(|e| e.iff == ShipIff::Neutral),
            "All orbital blockade ships & freighters must turn YELLOW Neutral in chaos"
        );
        assert!(
            sf.bolts.iter().any(|b| b.from_neutral),
            "Chaotic YELLOW orbital ships must shoot at each other across space!"
        );

        // 3. Killing a GREEN hostile fighter yields salvage loot + credits with ZERO Dark Side shift!
        let drops_before = sf.fighter_loot_drops;
        let host_idx = sf
            .enemies
            .iter()
            .position(|e| e.alive && e.iff == ShipIff::Hostile && !e.is_named_ace)
            .unwrap();
        sf.damage_fighter(host_idx, 500.0, false, true);
        assert_eq!(sf.dark_side_points, 0, "Killing hostile Onderonian fighters must cause ZERO Dark Side shift");
        assert_eq!(sf.fighter_loot_drops, drops_before + 1, "Killing hostile fighter must yield salvage loot");
        assert!(sf.loot_credits >= 95);

        // 4. Killing a YELLOW neutral freighter yields heavy plunder loot + REAL DARK SIDE POINTS!
        let neut_idx = sf.enemies.iter().position(|e| e.alive && e.iff == ShipIff::Neutral).unwrap();
        let loot_before = sf.loot_credits;
        sf.damage_fighter(neut_idx, 600.0, false, true);
        assert!(sf.dark_side_points >= 8, "Destroying YELLOW neutral freighter must inflict Dark Side Points!");
        assert_eq!(sf.neutral_loot_drops, 1, "Destroying neutral freighter must grant neutral cargo loot drop");
        assert!(sf.loot_credits >= loot_before + 260, "Neutral plunder must yield heavy salvage credits");

        // 5. Clearing all remaining GREEN hostile fighters (even with neutral ships alive) clears Onderon for landing!
        for i in 0..sf.enemies.len() {
            if sf.enemies[i].alive && sf.enemies[i].iff == ShipIff::Hostile {
                sf.damage_fighter(i, 600.0, false, true);
            }
        }
        sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        assert!(sf.won && sf.finished && sf.landing_approach, "Clearing all hostile Onderonian fighters must trigger landing debrief!");
    }

    #[test]
    fn named_ace_maneuver_ai_special_loot_dxun_escape_and_three_level_radar() {
        let mut sf = StarfighterState::new(StarfighterMission::OnderonBlockade);
        // 1. Exactly ONE Named Ace Pilot (`CAPT. TARKAN VEX [ACE]`) + mostly average squadron pilots!
        let aces: Vec<_> = sf.enemies.iter().filter(|e| e.is_named_ace).collect();
        assert_eq!(aces.len(), 1, "Must spawn exactly ONE Named Ace Pilot per sortie");
        assert_eq!(aces[0].callsign, "CAPT. TARKAN VEX [ACE]");

        // 2. Reactive Ace Combat Missile Jink + Ace Countermeasure Chaff when player missile closes in!
        let ace_pos = sf.enemies[0].pos;
        sf.missiles.push(GuidedMissile {
            pos: ace_pos + Vec3::new(0.0, 0.0, 85.0),
            vel: Vec3::new(0.0, 0.0, -320.0),
            ttl: 5.0,
            age: 0.4,
            from_player: true,
            from_neutral: false,
            kind: OrdnanceKind::Concussion,
            target: Some(TargetId::Fighter(0)),
            target_player: false,
            decoyed: false,
            was_close_threat: false,
            speed: 360.0,
            max_turn_accel: 54.0,
            damage: 90.0,
            splash_radius: 14.0,
            trail: Vec::new(),
        });
        sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        assert_eq!(sf.enemies[0].behavior, AiBehavior::AceMissileJink, "Named Ace must reactively jink incoming missile");
        assert!(sf.enemies[0].ace_flare_cd > 5.0, "Named Ace must deploy reactive chaff flares on close missile");
        assert!(!sf.flares.is_empty(), "Named Ace must emit visible flare particles");

        // 3. Shooting down the Named Ace awards Special Ace Loot + 450 CR bounty + zero Dark Side shift!
        sf.damage_fighter(0, 800.0, false, true);
        assert!(sf.ace_killed, "Destroying Named Ace must set ace_killed for special KOTOR II Ace gear!");
        assert_eq!(sf.dark_side_points, 0);
        assert!(sf.loot_credits >= 450);
        assert!(sf.ace_loot_banner.is_some());

        // 4. 3-Level Radar Zoom via [M] (Middle -> FullMap -> Nearby -> Middle)!
        assert_eq!(sf.radar_zoom, RadarZoom::Middle);
        let mut mkey = HashSet::new();
        mkey.insert(KeyCode::KeyM);
        sf.step(1.0 / 30.0, &mkey, false, false);
        assert_eq!(sf.radar_zoom, RadarZoom::FullMap);
        sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        sf.step(1.0 / 30.0, &mkey, false, false);
        assert_eq!(sf.radar_zoom, RadarZoom::Nearby);
        sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        sf.step(1.0 / 30.0, &mkey, false, false);
        assert_eq!(sf.radar_zoom, RadarZoom::Middle);

        // 5. Fleeing successfully toward Dxun moon escape corridor completes Onderon cleanly!
        let (esc_pos, _) = sf.dxun_escape_zone.expect("Onderon must have a Dxun Escape Corridor");
        sf.player_pos = esc_pos;
        sf.player_vel = Vec3::ZERO;
        for _ in 0..45 {
            if sf.finished { break; }
            sf.player_pos = esc_pos;
            sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        }
        assert!(sf.won && sf.finished && sf.escaped_to_dxun, "Flying into Dxun Escape Corridor must flee successfully!");
    }

    #[test]
    fn cloud_cover_masks_player_and_debris_can_kill_enemies() {
        let mut sf = StarfighterState::new(StarfighterMission::PeragusDebris);
        // Move inside first Peragus fuel-gas cloud
        sf.player_pos = sf.clouds[0].pos;
        sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        assert!(sf.in_cloud_cover, "flying inside cloud sphere must activate AC8 cloud cover");

        // Spawn flying wreckage chunk colliding into a low-HP Sith interceptor -> DEBRIS KILL!
        sf.enemies[0].hp = 30.0;
        sf.enemies[0].shield = 0.0;
        sf.debris.push(DebrisChunk {
            pos: sf.enemies[0].pos + Vec3::new(1.0, 0.0, 0.0),
            vel: Vec3::new(-45.0, 0.0, 0.0),
            rot: Vec3::ZERO,
            ang_vel: Vec3::ONE,
            size: Vec3::splat(2.0),
            color: [1.0, 0.4, 0.1],
            ttl: 3.0,
            hot: 1.0,
            lethal_timer: 2.0,
        });
        sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        assert!(!sf.enemies[0].alive, "high-speed wreckage debris must destroy damaged interceptor");
        assert_eq!(sf.kills_debris, 1, "must credit AC8 Debris Kill");
    }

    #[test]
    fn full_3d_collisions_block_asteroids_capital_warship_ramming_and_projectiles() {
        let mut sf = StarfighterState::new(StarfighterMission::OnderonBlockade);

        // 1. Spawn de-confliction: zero asteroids overlap the Capital Warship hull!
        for &(ap, ar, _) in &sf.asteroids {
            assert!(
                sf.capital.closest_hull_collision(ap, ar).is_none(),
                "no asteroid may spawn intersecting the Capital Warship hull"
            );
        }

        // 2. Player Ebon Hawk â†” Capital Warship armored OBB hull collision blocks penetration & bounces!
        sf.player_pos = sf.capital.pos + Vec3::new(0.0, 12.0, 0.0);
        sf.player_vel = Vec3::new(0.0, -90.0, 0.0);
        let sh_before = sf.shield;
        sf.step_collisions();
        assert!(
            sf.capital.closest_hull_collision(sf.player_pos, 6.5).is_none(),
            "Ebon Hawk must be pushed cleanly outside the Capital Warship hull"
        );
        assert!(sf.player_vel.y > 0.0, "downward impact into warship hull must deflect velocity outward");
        assert!(sf.shield < sh_before, "warship hull collision must deal shield/hull impact damage");

        // 3. Player Ebon Hawk â†” Asteroid bounce & separation!
        let ast_pos = Vec3::new(300.0, 40.0, -250.0);
        sf.asteroids.push((ast_pos, 14.0, 0.0));
        sf.player_pos = ast_pos + Vec3::new(0.0, 0.0, 10.0);
        sf.player_vel = Vec3::new(0.0, 0.0, -110.0);
        sf.step_collisions();
        assert!(
            sf.player_pos.distance(ast_pos) >= 6.8 + 14.0 * 0.88,
            "Ebon Hawk must be deflected outside solid asteroid radius"
        );
        assert!(sf.player_vel.z > 0.0, "head-on asteroid hit must bounce player velocity outward");

        // 4. Player Ebon Hawk â†” Enemy Fighter mid-air ramming deals heavy damage & separates!
        sf.enemies[0].pos = sf.player_pos + Vec3::new(0.0, 0.0, -6.0);
        sf.enemies[0].vel = Vec3::new(0.0, 0.0, 80.0);
        sf.enemies[0].hp = 45.0;
        sf.enemies[0].shield = 0.0;
        sf.player_vel = Vec3::new(0.0, 0.0, -120.0);
        sf.step_collisions();
        assert!(!sf.enemies[0].alive, "high-speed ram with Ebon Hawk must shatter light interceptor");

        // 5. Laser bolt & missile are blocked by solid Asteroid cover AND Capital Warship hull armor!
        sf.bolts.clear();
        sf.bolts.push(SpaceBolt {
            pos: ast_pos,
            vel: Vec3::NEG_Z * 400.0,
            ttl: 2.0,
            from_player: true,
            from_wingman: false,
            from_neutral: false,
            damage: 20.0,
            color: [0.2, 1.0, 0.5],
            length: 5.0,
        });
        let cap_hull_before = sf.capital.hull;
        sf.capital.shield = 0.0;
        sf.bolts.push(SpaceBolt {
            pos: sf.capital.pos + Vec3::new(0.0, -2.0, 0.0),
            vel: Vec3::NEG_Z * 400.0,
            ttl: 2.0,
            from_player: true,
            from_wingman: false,
            from_neutral: false,
            damage: 40.0,
            color: [0.2, 1.0, 0.5],
            length: 5.0,
        });
        sf.step_projectiles_and_debris(1.0 / 60.0, 1.0 / 60.0);
        assert!(sf.bolts.is_empty(), "bolts striking asteroid rock and capital warship hull must detonate");
        assert!(sf.capital.hull < cap_hull_before, "bolts impacting unshielded warship armor must chip hull HP");
    }

    #[test]
    fn all_space_combat_audio_resrefs_resolve_in_kotor2() {
        let Some(game) = find_kotor_dir_for_arcade() else {
            eprintln!("no KOTOR II install: skipped");
            return;
        };
        let mut resman = tsl_resman::ResMan::new(&game);
        resman.add("HD0:CHITIN", tsl_resman::Kind::KeyFile, 0).unwrap();
        let _ = resman.add("OVERRIDE:", tsl_resman::Kind::Directory, 0);
        let mixer = std::sync::Arc::new(std::sync::Mutex::new(tsl_audio::mixer::Mixer::new(48_000)));
        let mut backend = tsl_audio::mixer::MixerBackend::new(
            mixer,
            resman,
            tsl_audio::files::SoundFiles::new(&game),
        );
        use tsl_audio::system::Backend;

        let mut missing_music = Vec::new();
        for mission in StarfighterMission::ALL {
            let m = space_mission_music(mission);
            let ok = backend.stream(tsl_audio::files::Stream::Music, m, tsl_audio::files::MP3).is_some()
                || backend.stream(tsl_audio::files::Stream::Music, m, tsl_audio::files::WAV).is_some();
            if !ok {
                missing_music.push(m);
            }
        }

        let sfx_samples = [
            "mgs_engine_03l",
            "mgs_thrustloop01",
            "amb_alarmebo_01",
            "as_el_cnsbeep_01",
            "as_el_cnsbeep_02",
            "as_el_cnsbeep_03",
            "as_el_cnsbeep_06",
            "as_el_medbeep_04",
            "as_ot_shipatk_01",
            "as_ot_shipatk_02",
            "mgs_pwrup",
            "gen_shieldbluon",
            "cs_orbitallaser",
            "cs_conduitexpl",
            "cs_grenbeep",
            "mgs_shift_04",
            "mgs_godsthrst",
            "mgs_winmatch",
            "mgs_losematch",
            "mgs_ebon_fire",
            "mgs_ebon_hit",
            "mgs_sith_fire",
            "mgs_sith_hit1",
            "mgs_sith_expl1",
            "mgs_sith_expl2",
            "mgs_sith_expl3",
            "mgs_sithfly1",
            "mgs_sithfly2",
            "mgs_sithfly3",
            "mgs_sithfly4",
        ];
        let mut missing_sfx = Vec::new();
        for s in sfx_samples {
            if backend.sample(s).is_none() {
                missing_sfx.push(s);
            }
        }
        println!("missing music: {missing_music:?}");
        println!("missing sfx:   {missing_sfx:?}");
        assert!(missing_music.is_empty(), "missing music tracks: {missing_music:?}");
        assert!(missing_sfx.is_empty(), "missing SFX samples: {missing_sfx:?}");
    }

    #[test]
    fn multi_faction_sidequests_and_fiery_death_spiral_vfx() {
        // Verify all 4 new multi-faction 3951 BBY sidequest contracts spawn authentic fleets & GPU instances!
        for (mission, expected_class) in [
            (StarfighterMission::DxunMandalorianRaid, EnemyClass::MandoBasilisk),
            (StarfighterMission::NalHuttaYachtHeist, EnemyClass::HuttYacht),
            (StarfighterMission::ExchangeShadowFleet, EnemyClass::ExchangeYacht),
            (StarfighterMission::RepublicConvoyEscort, EnemyClass::ForayBlockadeRunner),
        ] {
            let sf = StarfighterState::new(mission);
            assert!(
                sf.enemies.iter().any(|e| e.class == expected_class),
                "{mission:?} must spawn authentic {expected_class:?}"
            );
            let (_, instances, _, _, _, _) = sf.build_scene(16.0 / 9.0);
            assert!(
                instances.len() >= 14,
                "{mission:?} must emit GPU-instanced fleet models (got {})",
                instances.len()
            );
        }

        // Verify Ace Combat 8 "Screaming Through Space on Fire" Death-Spiral + 3D Shockwave Ring VFX!
        let mut sf = StarfighterState::new(StarfighterMission::DxunMandalorianRaid);
        sf.enemies[0].hp = 1.0;
        sf.enemies[0].shield = 0.0;
        sf.damage_fighter(0, 80.0, false, true);
        assert!(!sf.enemies[0].alive, "killed fighter must immediately register as downed");
        assert!(sf.enemies[0].dying, "killed fighter must enter blazing AC8 corkscrew death-spiral!");
        assert!(sf.enemies[0].dying_timer > 1.0);
        assert!(!sf.shock_rings.is_empty(), "initial breach must spawn tilted 3D shockwave ring");

        let keys = HashSet::new();
        for _ in 0..30 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(
            sf.enemies[0].death_trail.len() >= 10,
            "dying fighter must stream a thick burning fire contrail ribbon (len={})",
            sf.enemies[0].death_trail.len()
        );
        assert!(!sf.fire_puffs.is_empty(), "dying fighter must emit billowing fireballs & dark soot puffs");

        // Run past death-spiral completion -> triggers catastrophic final shockwave detonation!
        for _ in 0..90 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(!sf.enemies[0].dying, "death spiral must culminate in final detonation");
    }

    #[test]
    fn smooth_outro_to_debrief_to_fade_out_transition() {
        let mut sf = StarfighterState::new_with_loadout(
            StarfighterMission::OnderonBlockade,
            SpaceLoadout::default(),
            Some(SpaceTurretSegment::DxunApproach421),
            false,
        );
        // Clear all hostile fighters -> enters smooth 3.4s live 3D Outro (NOT abrupt Debrief!).
        for i in 0..sf.enemies.len() {
            if sf.enemies[i].alive && sf.enemies[i].iff == ShipIff::Hostile {
                sf.damage_fighter(i, 600.0, false, true);
            }
        }
        let keys = HashSet::new();
        sf.step(1.0 / 30.0, &keys, false, false);
        assert!(sf.won && sf.finished);
        assert_eq!(sf.phase, CombatPhase::Outro, "Victory must enter smooth live 3D Outro before Debrief");
        assert!(!sf.skip_outro_to_debrief(), "Skip must be locked during initial dramatic beat (< 1.1s)");

        // Advance through full 3.4s Outro -> smoothly transitions into Debrief while Hawk keeps cruising!
        let pos_before = sf.player_pos;
        for _ in 0..110 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert_eq!(sf.phase, CombatPhase::Debrief, "Outro must smoothly transition into Debrief after 3.4s");
        assert!(sf.player_pos.distance(pos_before) > 150.0, "Ebon Hawk must fly smoothly through Outro");

        // Trigger smooth cinema FadeOut -> runs 0.85s black curtain before signaling ready_to_exit()!
        sf.begin_exit_fade();
        assert_eq!(sf.phase, CombatPhase::FadeOut);
        assert!(!sf.ready_to_exit());
        for _ in 0..30 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.ready_to_exit(), "FadeOut must complete cleanly and signal ready_to_exit()");
    }

    #[test]
    fn player_concussion_and_proton_missiles_home_reliably_on_moving_fighters() {
        for kind in [OrdnanceKind::Concussion, OrdnanceKind::ProtonTorpedo] {
            let mut sf = StarfighterState::new(StarfighterMission::OnderonBlockade);
            // Place hostile fighter 210m ahead and 65m off-boresight, crossing laterally at 95 m/s!
            let e_idx = sf.enemies.iter().position(|e| e.alive && e.iff == ShipIff::Hostile).unwrap();
            sf.enemies[e_idx].pos = Vec3::new(65.0, 22.0, -210.0);
            sf.enemies[e_idx].vel = Vec3::new(-95.0, 12.0, -18.0);
            sf.enemies[e_idx].hp = 90.0;
            sf.enemies[e_idx].shield = 0.0;
            sf.enemies[e_idx].is_named_ace = false;
            sf.locked_target = Some(TargetId::Fighter(e_idx));
            sf.lock_progress = 1.0;
            sf.active_ordnance = kind;
            sf.launch_player_ordnance();
            assert_eq!(sf.missiles.len(), 1, "{kind:?} must launch");

            let keys = HashSet::new();
            let mut hit = false;
            for _ in 0..95 {
                // Keep fighter evading smoothly across the sky while missile homes!
                sf.step(1.0 / 30.0, &keys, false, false);
                if !sf.enemies[e_idx].alive || sf.enemies[e_idx].hp < 90.0 {
                    hit = true;
                    break;
                }
            }
            assert!(hit, "{kind:?} must reliably home in and hit an evading off-boresight fighter!");
        }
    }

    #[test]
    fn hk47_unassembled_disables_ventral_turret_leaving_only_bao_dur_dorsal() {
        let mut lo_no_hk = SpaceLoadout::default();
        lo_no_hk.hk47_assembled = false;
        let mut sf = StarfighterState::new_with_loadout(
            StarfighterMission::OnderonBlockade,
            lo_no_hk,
            None,
            false,
        );
        // Place a hostile fighter directly below the Ebon Hawk (ideal ventral turret target!)
        let e_idx = sf.enemies.iter().position(|e| e.alive && e.iff == ShipIff::Hostile).unwrap();
        sf.enemies[e_idx].pos = Vec3::new(0.0, -45.0, -110.0);
        sf.locked_target = Some(TargetId::Fighter(e_idx));

        let keys = HashSet::new();
        for _ in 0..12 {
            sf.step(1.0 / 30.0, &keys, true, false);
        }
        assert!(
            sf.ventral_turret.muzzle_flash <= 0.001 && sf.ventral_turret.recoil <= 0.001,
            "Ventral turret MUST NOT fire when HK-47 is not yet assembled!"
        );

        // Now assemble HK-47 -> ventral turret comes online and fires at targets below the Hawk!
        sf.loadout.hk47_assembled = true;
        let mut ventral_fired = false;
        for _ in 0..20 {
            sf.enemies[e_idx].pos = Vec3::new(0.0, -45.0, -110.0);
            sf.step(1.0 / 30.0, &keys, true, false);
            if sf.ventral_turret.recoil > 0.2 {
                ventral_fired = true;
                break;
            }
        }
        assert!(ventral_fired, "Once HK-47 is assembled, ventral turret must come online and fire!");
    }

    #[test]
    fn ship_orientation_never_jiggles_across_pos_z_heading() {
        // 1. Sweep a ship's heading continuously across the +Z axis (the old from_rotation_arc singularity!)
        let start_ang = -0.30f32;
        let start_fwd = Vec3::new(start_ang.sin(), 0.04 * (start_ang * 3.0).sin(), start_ang.cos()).normalize();
        let mut q = orient_along_stable(Quat::IDENTITY, start_fwd, 0.0);
        for step in 0..60 {
            let ang = -0.30 + (step as f32 / 59.0) * 0.60; // crosses exact +Z at ang=0
            let fwd = Vec3::new(ang.sin(), 0.04 * (ang * 3.0).sin(), ang.cos()).normalize();
            let next_q = smooth_orient_along(q, fwd, 0.0, 6.0, 1.0 / 30.0);
            let angle_jump = q.angle_between(next_q);
            assert!(
                angle_jump < 0.03,
                "Ship orientation must never jiggle or flip across +Z (step={step}, jump={angle_jump:.3} rad)"
            );
            q = next_q;
        }
        // 2. Also sweep smoothly across a steep vertical pitch climb near +Y pole
        let mut q_climb = orient_along_stable(Quat::IDENTITY, Vec3::new(0.0, 0.50, -0.866).normalize(), 0.25);
        for step in 0..45 {
            let pitch = 0.52 + (step as f32 / 44.0) * 1.10; // climbs straight over +Y pole
            let fwd = Vec3::new(0.0, pitch.sin(), -pitch.cos()).normalize();
            let next_q = smooth_orient_along(q_climb, fwd, 0.25, 6.0, 1.0 / 30.0);
            let angle_jump = q_climb.angle_between(next_q);
        assert!(
            angle_jump < 0.08,
            "Ship orientation must never jiggle across vertical +Y climb (step={step}, jump={angle_jump:.3} rad)"
        );
        q_climb = next_q;
        }
    }

    #[test]
    fn telos_ambush_spawns_armed_supply_frigates_and_resolves_standard_tsf_escort() {
        let mut sf = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        assert_eq!(sf.supply_frigates.len(), 2, "Must spawn 2 armed Exchange Supply Frigates");
        assert_eq!(sf.total_frigate_weapons_alive(), 8, "Each frigate must carry 2 defense turrets + 2 missile launchers");
        assert!(sf.asteroids.len() >= 35, "Telos asteroid belt must be dense");
        assert_eq!(sf.alive_hostile_fighters_count(), 8, "Must spawn 8 supporting Exchange fighters");

        // Disarm ALL 8 hardpoints across both supply frigates WITHOUT destroying their hulls!
        for fi in 0..sf.supply_frigates.len() {
            for hi in 0..4 {
                sf.damage_frigate_hardpoint(fi, hi, 300.0, true);
            }
            assert!(sf.supply_frigates[fi].disarmed, "Frigate {fi} must flip to disarmed");
            assert!(!sf.supply_frigates[fi].destroyed && sf.supply_frigates[fi].hull > 50.0, "Disarming weapons must preserve hull");
        }
        assert_eq!(sf.disarmed_frigates_count(), 2);

        // Defeat all initial escort fighters -> transitions cleanly into EscortToTelos with Scuttle Wing!
        for i in 0..sf.enemies.len() {
            if sf.enemies[i].alive {
                sf.damage_fighter(i, 500.0, false, true);
            }
        }
        let keys = HashSet::new();
        sf.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(sf.ambush_phase, AmbushPhase::EscortToTelos, "Disarmed frigates + dead fighters must enter EscortToTelos");
        assert!(sf.escort_wave_spawned && sf.alive_hostile_fighters_count() == 3, "Escort phase must spawn 3-fighter Exchange Scuttle Wing");

        // Clear the Scuttle Wing & escort in formation beside Iron Ledger until convoy reaches Telos TSF!
        for i in 0..sf.enemies.len() {
            if sf.enemies[i].alive {
                sf.damage_fighter(i, 500.0, false, true);
            }
        }
        sf.escort_progress = 0.99;
        for _ in 0..10 {
            if sf.finished {
                break;
            }
            sf.player_pos = sf.supply_frigates[0].pos + Vec3::new(140.0, 20.0, 0.0);
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.won && sf.finished);
        assert_eq!(sf.ambush_resolution, AmbushResolution::StandardTsfEscort);
    }

    #[test]
    fn telos_ambush_dark_side_light_side_and_undivided_boarding_all_resolve_cleanly() {
        let keys = HashSet::new();

        // 1. DARK SIDE: Explicitly lock & destroy both cargo frigates + kill all fighters -> Contraband pods collected!
        let mut sf_ds = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        for fi in 0..2 {
            sf_ds.damage_frigate_hull(fi, 2400.0, true);
            assert!(sf_ds.supply_frigates[fi].destroyed);
        }
        assert_eq!(sf_ds.contraband_pods.len(), 6, "Destroying both cargo frigates must scatter 6 Contraband Pods");
        for i in 0..sf_ds.enemies.len() {
            if sf_ds.enemies[i].alive {
                sf_ds.damage_fighter(i, 500.0, false, true);
            }
        }
        sf_ds.step(1.0 / 30.0, &keys, false, false);
        assert!(sf_ds.won && sf_ds.finished);
        assert_eq!(sf_ds.ambush_resolution, AmbushResolution::DarkSidePlunder);
        assert_eq!(sf_ds.contraband_collected, 6);
        assert!(sf_ds.dark_side_points >= 18);

        // 2. LIGHT SIDE: Crack convoy morale and stand down to let enemies flee!
        let mut sf_ls = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        for hi in 0..4 {
            sf_ls.damage_frigate_hardpoint(0, hi, 300.0, true);
        }
        assert!(sf_ls.can_trigger_light_flee());
        assert!(sf_ls.trigger_light_side_flee());
        assert!(sf_ls.won && sf_ls.finished);
        assert_eq!(sf_ls.ambush_resolution, AmbushResolution::LightSideMercy);

        // 3. UNIMPEDED BOARDING: Disarm both supply frigates -> MUST kill all escort fighters & Scuttle Wing first -> board Iron Ledger!
        let mut sf_und = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        for fi in 0..2 {
            for hi in 0..4 {
                sf_und.damage_frigate_hardpoint(fi, hi, 300.0, true);
            }
        }
        sf_und.step(1.0 / 30.0, &keys, false, false);
        assert!(
            !sf_und.can_trigger_undivided_board(),
            "Must NOT allow unimpeded boarding while hostile escort fighters are still alive!"
        );
        // Clear initial escort fighters -> Scuttle Wing arrives -> boarding stays blocked until Scuttle Wing is dead!
        for i in 0..sf_und.enemies.len() {
            if sf_und.enemies[i].alive {
                sf_und.damage_fighter(i, 500.0, false, true);
            }
        }
        sf_und.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(sf_und.alive_hostile_fighters_count(), 3, "Scuttle Wing must arrive");
        assert!(!sf_und.can_trigger_undivided_board(), "Must clear Scuttle Wing fighters before boarding unimpeded!");
        for i in 0..sf_und.enemies.len() {
            if sf_und.enemies[i].alive {
                sf_und.damage_fighter(i, 500.0, false, true);
            }
        }
        assert!(sf_und.can_trigger_undivided_board(), "Clearing ALL fighters + disarming frigates must unlock boarding!");
        // Fly into the purple Docking Ring around Iron Ledger -> locks clamps & triggers UndividedBoard!
        for _ in 0..60 {
            if sf_und.finished {
                break;
            }
            sf_und.player_pos = sf_und.supply_frigates[0].pos + Vec3::new(0.0, 22.0, 0.0);
            sf_und.player_vel = Vec3::ZERO;
            sf_und.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf_und.won && sf_und.finished);
        assert_eq!(sf_und.ambush_resolution, AmbushResolution::UndividedBoard);
        // Verify full 3D scene builds cleanly for Telos Ambush (no panics, emits frigate instances)!
        let (_, instances, _, _, _, _) = sf_und.build_scene(16.0 / 9.0);
        assert!(instances.len() >= 10);
    }

    #[test]
    fn telos_supply_frigates_resist_accidental_stray_fire_and_hardpoint_missiles() {
        let mut sf = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        let keys = HashSet::new();
        let f0_pos = sf.supply_frigates[0].pos;
        let hp0_pos = sf.supply_frigates[0].hardpoint_world_pos(0);
        let init_hull = sf.supply_frigates[0].hull;
        assert!(init_hull >= 1500.0, "Supply frigates must have heavy armored hulls");

        // 1. Stray blaster bolts flying straight into frigate hull while locked on a hardpoint (NOT FrigateHull)
        //    MUST bounce off heavy armor without hurting the frigate's hull!
        sf.locked_target = Some(TargetId::FrigateHardpoint(0, 0));
        for _ in 0..10 {
            sf.bolts.push(SpaceBolt {
                pos: f0_pos + Vec3::new(0.0, 0.0, 6.0),
                vel: Vec3::new(0.0, 0.0, -300.0),
                ttl: 1.0,
                from_player: true,
                from_wingman: false,
                from_neutral: false,
                damage: 80.0,
                color: [1.0, 0.8, 0.2],
                length: 5.0,
            });
        }
        sf.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(
            sf.supply_frigates[0].hull, init_hull,
            "Stray bolts while not locked on FrigateHull must never shred the cargo hull!"
        );

        // 2. Hardpoint-locked missile flying straight through the frigate center toward its locked turret
        //    MUST pass cleanly past the hull sphere and hit the locked hardpoint instead!
        sf.missiles.push(GuidedMissile {
            pos: f0_pos - Vec3::new(0.0, 12.0, 0.0),
            vel: (hp0_pos - (f0_pos - Vec3::new(0.0, 12.0, 0.0))).normalize() * 435.0,
            ttl: 4.0,
            age: 0.25,
            from_player: true,
            from_neutral: false,
            kind: OrdnanceKind::Concussion,
            target: Some(TargetId::FrigateHardpoint(0, 0)),
            target_player: false,
            decoyed: false,
            was_close_threat: false,
            speed: 435.0,
            max_turn_accel: 540.0,
            damage: 115.0,
            splash_radius: 16.0,
            trail: Vec::new(),
        });
        for _ in 0..12 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(
            !sf.supply_frigates[0].hardpoints[0].alive,
            "Hardpoint-locked missile must cleanly destroy its locked turret!"
        );
        assert!(
            !sf.supply_frigates[0].destroyed && sf.supply_frigates[0].hull >= init_hull - 20.0,
            "Hardpoint-locked missile must NOT prematurely detonate on the cargo hull!"
        );

        // 3. Explicit Dark Side lock onto `FrigateHull(0)` STILL deals full lethal damage when intended!
        let pre_ds_hull = sf.supply_frigates[0].hull;
        sf.locked_target = Some(TargetId::FrigateHull(0));
        sf.supply_frigates[0].shield = 0.0;
        let f0_now = sf.supply_frigates[0].pos;
        sf.bolts.push(SpaceBolt {
            pos: f0_now,
            vel: Vec3::new(0.0, 0.0, -300.0),
            ttl: 1.0,
            from_player: true,
            from_wingman: false,
            from_neutral: false,
            damage: 120.0,
            color: [1.0, 0.8, 0.2],
            length: 5.0,
        });
        sf.step(1.0 / 30.0, &keys, false, false);
        assert!(
            sf.supply_frigates[0].hull < pre_ds_hull - 100.0,
            "Explicit Dark Side lock onto FrigateHull must deal full hull damage!"
        );
    }

    #[test]
    fn space_combat_p0_fixes_shockwave_iff_subsystem_shield_swept_bolt_and_turret_slew() {
        // 1. Force Shockwave routes kills through damage_fighter (no 0-HP zombies) and spares Friendly/Neutral ships.
        let mut sf = StarfighterState::new(StarfighterMission::OnderonBlockade);
        let hostile_idx = sf.enemies.iter().position(|e| e.alive && e.iff == ShipIff::Hostile).unwrap();
        sf.enemies[hostile_idx].pos = sf.player_pos + Vec3::new(0.0, 0.0, -40.0);
        sf.enemies[hostile_idx].hp = 15.0;
        sf.enemies[hostile_idx].shield = 0.0;
        // Pick or create a Neutral ship right beside the player to confirm Shockwave spares it.
        let neutral_idx = sf.enemies.iter().position(|e| e.alive && e.iff == ShipIff::Neutral);
        let neutral_hp_before = if let Some(ni) = neutral_idx {
            sf.enemies[ni].pos = sf.player_pos + Vec3::new(15.0, 0.0, -35.0);
            Some((ni, sf.enemies[ni].hp))
        } else {
            None
        };
        let kills_before = sf.kills_fighters;
        assert!(sf.trigger_force_shockwave());
        assert!(!sf.enemies[hostile_idx].alive, "Shockwave must cleanly kill low-HP hostile via damage_fighter");
        assert!(sf.kills_fighters > kills_before, "Shockwave kill must increment fighter kills");
        if let Some((ni, hp0)) = neutral_hp_before {
            assert!(sf.enemies[ni].alive && sf.enemies[ni].hp == hp0, "Shockwave must NEVER damage Neutral ships");
        }

        // 2. Subsystem shield absorption reduces HP damage AND dead subsystems do not drain shields.
        let mut sf_sub = StarfighterState::new(StarfighterMission::OnderonBlockade);
        sf_sub.capital.shield = 100.0;
        let sub_hp0 = sf_sub.capital.subsystems[0].hp;
        sf_sub.damage_subsystem(0, 100.0, false, true);
        assert!(sf_sub.capital.shield < 100.0, "Live shield generator must absorb part of subsystem hit");
        let hp_lost = sub_hp0 - sf_sub.capital.subsystems[0].hp;
        assert!(hp_lost < 50.0, "Shield absorption must reduce subsystem HP loss (lost {hp_lost:.1})");
        sf_sub.capital.subsystems[0].alive = false;
        let shield_before_dead = sf_sub.capital.shield;
        sf_sub.damage_subsystem(0, 100.0, false, true);
        assert_eq!(sf_sub.capital.shield, shield_before_dead, "Dead subsystem must not drain capital shields");

        // 3. Swept-segment bolt collision catches a 900 m/s bolt crossing a fighter in one 50ms frame (no tunneling).
        let mut sf_bolt = StarfighterState::new(StarfighterMission::OnderonBlockade);
        let ei = sf_bolt.enemies.iter().position(|e| e.alive && e.iff == ShipIff::Hostile).unwrap();
        let epos = sf_bolt.enemies[ei].pos;
        let ehp0 = sf_bolt.enemies[ei].hp + sf_bolt.enemies[ei].shield;
        sf_bolt.bolts.push(SpaceBolt {
            pos: epos + Vec3::new(0.0, 0.0, 22.0),
            vel: Vec3::new(0.0, 0.0, -900.0), // travels 45 m in dt=0.05 -> skips past center without swept check
            ttl: 1.0,
            from_player: true,
            from_wingman: false,
            from_neutral: false,
            damage: 40.0,
            color: [1.0, 0.2, 0.2],
            length: 4.0,
        });
        let keys = HashSet::new();
        sf_bolt.step(0.05, &keys, false, false);
        assert!(
            !sf_bolt.enemies[ei].alive || (sf_bolt.enemies[ei].hp + sf_bolt.enemies[ei].shield) < ehp0,
            "High-speed bolt must hit via swept segment without tunneling"
        );

        // 4. TurretUnit::slew_toward_local wraps yaw across +/-PI and stays finite at zenith.
        let mut turret = TurretUnit::new(Vec3::new(0.0, 2.0, 0.0), true);
        turret.yaw = std::f32::consts::PI - 0.05;
        turret.slew_toward_local(Vec3::new(-0.05, 0.1, 1.0).normalize(), 4.0, 0.05);
        assert!(turret.yaw.is_finite() && turret.pitch.is_finite());
        turret.slew_toward_local(Vec3::Y, 4.0, 0.05);
        assert!(turret.yaw.is_finite() && turret.pitch.is_finite());

        // 5. Out-of-ammo ordnance launch must NOT trigger Onderon orbital chaos.
        let mut sf_ammo = StarfighterState::new(StarfighterMission::OnderonBlockade);
        sf_ammo.onderon_chaos_triggered = false;
        sf_ammo.loadout.concussion = 0;
        sf_ammo.active_ordnance = OrdnanceKind::Concussion;
        sf_ammo.launch_player_ordnance();
        assert!(!sf_ammo.onderon_chaos_triggered, "Failed out-of-ammo launch must not trigger Onderon chaos");
    }

    #[test]
    fn telos_cycle_target_reaches_every_fighter_and_hardpoint_without_getting_stuck() {
        let mut sf = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        let keys = HashSet::new();
        let mut seen = std::collections::HashSet::new();
        // Rapidly tap Y (`cycle_target`) while flying & pitching slightly between taps!
        for step in 0..24 {
            sf.player_orient = (sf.player_orient * Quat::from_rotation_y(0.03 * (step as f32).sin())).normalize();
            sf.step(1.0 / 30.0, &keys, false, false);
            sf.cycle_target();
            if let Some(tid) = sf.locked_target {
                seen.insert(tid);
            }
        }
        let fighter_hits = seen.iter().filter(|t| matches!(t, TargetId::Fighter(_))).count();
        let hp_hits = seen.iter().filter(|t| matches!(t, TargetId::FrigateHardpoint(_, _))).count();
        assert_eq!(fighter_hits, 8, "Cycling Y must reach ALL 8 enemy planes in the sky (reached {fighter_hits})!");
        assert_eq!(hp_hits, 8, "Cycling Y must reach ALL 8 frigate hardpoints (reached {hp_hits})!");
    }

    #[test]
    fn cycle_target_prioritizes_los_nearest_to_furthest_over_closer_rear_enemies() {
        let mut sf = StarfighterState::new(StarfighterMission::OnderonBlockade);
        sf.player_pos = Vec3::ZERO;
        sf.player_orient = Quat::IDENTITY; // Forward is -Z
        sf.asteroids.clear();
        for e in &mut sf.enemies {
            e.alive = false;
            e.dying = false;
        }
        sf.capital.destroyed = true;
        for s in &mut sf.capital.subsystems {
            s.alive = false;
        }
        let placements = [
            (0usize, Vec3::new(0.0, 0.0, 75.0)),    // BEHIND player at 75m (closest overall, NOT in LOS!)
            (1usize, Vec3::new(0.0, 0.0, -420.0)),  // Forward LOS, furthest (420m)
            (2usize, Vec3::new(10.0, 5.0, -140.0)), // Forward LOS, nearest (~140.4m)
            (3usize, Vec3::new(-15.0, 0.0, -260.0)),// Forward LOS, middle (~260.4m)
        ];
        for (idx, pos) in placements {
            sf.enemies[idx].alive = true;
            sf.enemies[idx].iff = ShipIff::Hostile;
            sf.enemies[idx].pos = pos;
        }
        sf.locked_target = Some(TargetId::Fighter(0));
        sf.target_cycle_age = 5.0;
        sf.target_cycle_snapshot.clear();

        let mut order = Vec::new();
        for _ in 0..4 {
            sf.cycle_target();
            order.push(sf.locked_target.unwrap());
        }
        assert_eq!(
            order,
            vec![
                TargetId::Fighter(2),
                TargetId::Fighter(3),
                TargetId::Fighter(1),
                TargetId::Fighter(0),
            ],
            "Every Y press must walk forward-LOS enemies strictly NEAREST -> FURTHEST before out-of-LOS targets!"
        );
    }

    #[test]
    fn cockpit_view_emits_3d_pbr_interior_holograms_and_g_force_head_inertia() {
        let mut tex_cache = HashMap::new();
        let cockpit_model = crate::space_models::sculpt_ebon_hawk_cockpit(&mut tex_cache);
        let tri_count: usize = cockpit_model.batches.iter().map(|b| b.verts.len() / 3).sum();
        assert!(tri_count >= 400, "3D PBR cockpit should contain detailed geometry (got {tri_count} tris)");
        assert!(tex_cache.contains_key("pr_cockpit_metal_diff"));
        assert!(tex_cache.contains_key("pr_cockpit_metal_nrm"));

        let mut sf = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        sf.camera_mode = SpaceCameraMode::Cockpit;
        sf.ang_vel = Vec3::new(0.25, -0.30, 0.55);
        sf.afterburner_active = true;
        sf.cockpit_cannon_flash = 0.85;
        sf.lock_progress = 0.75;
        sf.update_camera(0.25);

        assert!(sf.cockpit_head_off.z > 0.01, "Afterburner should press pilot gently back into seat");
        assert!(sf.cockpit_head_rot.length() > 0.005, "Banking turn should produce smooth look-into-turn head inertia");

        let (uniforms, instances, verts_3d, verts_add, verts_2d, _) = sf.build_scene(16.0 / 9.0);
        assert!(
            instances.iter().any(|(id, _)| *id == SpaceModelId::EbonHawkCockpit),
            "Cockpit mode must instance SpaceModelId::EbonHawkCockpit"
        );
        assert!(
            instances.iter().any(|(id, _)| *id == SpaceModelId::EbonHawkYoke),
            "Cockpit mode must instance animated SpaceModelId::EbonHawkYoke"
        );
        assert!(
            instances.iter().any(|(id, _)| *id == SpaceModelId::PilotArmRight)
                && instances.iter().any(|(id, _)| *id == SpaceModelId::PilotArmLeft),
            "Cockpit mode must instance animated gloved PilotArmRight & PilotArmLeft"
        );
        assert!(
            !instances.iter().any(|(id, _)| *id == SpaceModelId::EbonHawk),
            "Cockpit mode must hide exterior third-person EbonHawk hull"
        );
        assert!(verts_3d.len() > 100, "Animated sliding throttle & hyperdrive levers must emit opaque 3D geometry");
        assert!(verts_add.len() > 1200, "3D X-Y-Z Star Wars radar, OT targeting CRT & right-side planet+moons system map must emit HDR additive geometry");
        assert!(!verts_2d.is_empty(), "Diegetic cockpit HUD & combat reticles must emit 2D overlay verts");
        assert!(uniforms.bike_light_pos[3] > 0.8, "Cockpit interior dynamic bounce light must be active");
        assert!(uniforms.bike_light_col[3] > 1.5, "Photoreal close-up cockpit PBR lighting mode must be active");

        // Verify canonical LEFT-SEAT (`x < 0`) placement for Atton's eye, flight yoke, & both hands!
        let inv_cockpit = sf.cockpit_world_xf().inverse();
        let eye_loc = inv_cockpit.transform_point3(sf.cam_pos);
        assert!(
            eye_loc.x < -0.45 && eye_loc.x > -0.65,
            "Atton's cockpit eye must sit in the LEFT seat (x ~ -0.55), got {eye_loc:?}"
        );
        let yoke_xf = instances
            .iter()
            .find(|(id, _)| *id == SpaceModelId::EbonHawkYoke)
            .map(|(_, m)| inv_cockpit * *m)
            .expect("Yoke instance");
        let yoke_origin = yoke_xf.transform_point3(Vec3::ZERO);
        assert!(
            yoke_origin.x < -0.45 && yoke_origin.x > -0.65,
            "Corellian yoke pivot must sit in the LEFT pilot seat (x ~ -0.55), got {yoke_origin:?}"
        );

        // Verify live flight-control kinematics (pitch/roll yoke, left-hand port throttle reach, & looking RIGHT at co-pilot seat!)
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyS);          // Pitch up
        keys.insert(KeyCode::KeyD);          // Roll right
        keys.insert(KeyCode::ShiftLeft);     // Throttle / Afterburner -> left hand reaches for port throttle
        keys.insert(KeyCode::BracketRight);  // Look RIGHT toward rendered right co-pilot seat & cyan navicomputer!
        for _ in 0..10 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.cockpit_yoke_pitch > 0.08, "Pulling back must pitch yoke toward pilot");
        assert!(sf.cockpit_yoke_roll < -0.10, "Rolling right must rotate yoke clockwise");
        assert!(sf.cockpit_throttle_reach > 0.25, "Throttle input must smoothly move left hand onto port side throttle");
        assert!(sf.cockpit_freelook.x < -0.40, "Looking right must pan Atton's camera toward right co-pilot seat");

        // Verify left hand cleanly moves outward to the port throttle quadrant (`x < -0.80`) with palm-down non-inverted axes!
        let (_, inst2, _, _, _, _) = sf.build_scene(16.0 / 9.0);
        let l_arm_loc = inst2
            .iter()
            .find(|(id, _)| *id == SpaceModelId::PilotArmLeft)
            .map(|(_, m)| sf.cockpit_world_xf().inverse() * *m)
            .expect("Left arm instance");
        let l_hand_loc = l_arm_loc.transform_point3(Vec3::ZERO);
        assert!(
            l_hand_loc.x < -0.72,
            "Left hand reaching for port throttle must move outward toward x=-0.98, got {l_hand_loc:?}"
        );
        assert!(l_arm_loc.determinant() > 0.95, "Left arm transform must stay strictly right-handed (zero inversion)");
    }

    #[test]
    fn directional_four_quadrant_shields_isolate_rear_hits_from_front_and_rebalance() {
        let mut sf = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        sf.player_pos = Vec3::ZERO;
        sf.player_orient = Quat::IDENTITY;
        let start_q = sf.max_quad_shield;
        let start_hull = sf.hull;

        // 1. Rear (+Z) hit drains ONLY Aft quadrant (`[2]`), leaving Fore (`[0]`), Stbd (`[1]`), and Port (`[3]`) at 100%!
        sf.apply_player_damage_from(24.0, Vec3::new(0.0, 0.0, 40.0));
        assert!((sf.shield_quads[0] - start_q).abs() < 1e-3, "Front shield must stay at 100% after rear hit!");
        assert!((sf.shield_quads[1] - start_q).abs() < 1e-3, "Starboard shield must stay at 100% after rear hit!");
        assert!((sf.shield_quads[3] - start_q).abs() < 1e-3, "Port shield must stay at 100% after rear hit!");
        assert!((sf.shield_quads[2] - (start_q - 24.0)).abs() < 1e-3, "Aft shield must absorb rear hit!");
        assert!((sf.hull - start_hull).abs() < 1e-3, "Hull must stay intact while Aft shield still holds!");
        assert!(sf.shield_quad_flash[2] > 0.9 && sf.shield_quad_flash[0] < 0.01);

        // 2. Heavy rear barrage collapses Aft shield and bleeds into Hull while Fore STILL stays 100% strong!
        sf.apply_player_damage_from(start_q + 10.0, Vec3::new(0.0, 2.0, 60.0));
        assert_eq!(sf.shield_quads[2], 0.0, "Aft shield should collapse to 0");
        assert!((sf.shield_quads[0] - start_q).abs() < 1e-3, "Front shield must STILL stay 100% even after Aft collapses!");
        assert!(sf.hull < start_hull, "Overflow past collapsed Aft shield must damage hull");

        // 3. Port (-X) and Starboard (+X) hits drain only their respective sides!
        sf.apply_player_damage_from(15.0, Vec3::new(-35.0, 0.0, 0.0));
        assert!((sf.shield_quads[3] - (start_q - 15.0)).abs() < 1e-3, "Port hit must drain Port shield");
        assert!((sf.shield_quads[1] - start_q).abs() < 1e-3, "Starboard shield unaffected by Port hit");

        sf.apply_player_damage_from(12.0, Vec3::new(35.0, 0.0, 0.0));
        assert!((sf.shield_quads[1] - (start_q - 12.0)).abs() < 1e-3, "Starboard hit must drain Starboard shield");

        // 4. `[B]` Rebalance evenly redistributes total remaining deflector energy across all 4 faces!
        let sum_before: f32 = sf.shield_quads.iter().sum();
        assert!(sf.rebalance_shields(), "Rebalance should trigger when quadrants are unequal");
        let expected_avg = sum_before * 0.25;
        for qi in 0..4 {
            assert!((sf.shield_quads[qi] - expected_avg).abs() < 1e-3, "Quadrant {qi} must match equalized average");
        }
        assert!(!sf.rebalance_shields(), "Second rebalance immediately after should be a no-op");
    }

    #[test]
    fn standard_fighters_require_two_regular_cm3_missiles_and_expose_ship_class_id() {
        let mut sf = StarfighterState::new(StarfighterMission::PeragusDebris);
        // Large map scale: Wave 1 enemies spawn > 1,200 m out so player must close the distance!
        assert!(sf.nearest_hostile_dist() > 1100.0, "Enemies must spawn at standoff distance, not right on top of Hawk");
        let idx = sf
            .enemies
            .iter()
            .position(|e| e.alive && !e.is_named_ace && e.class == EnemyClass::SithInterceptor)
            .expect("Must spawn standard Sith Interceptor");

        // Canonical ship class & role ID must resolve for reticle & Target ID datapad
        let (cls, role) = sf.target_class_and_role(TargetId::Fighter(idx));
        assert_eq!(cls, "SITH MK-VI INTERCEPTOR");
        assert_eq!(role, "INTERCEPTOR");

        // 1st regular CM-3 Concussion Missile (95 dmg) must NOT one-shot a standard fighter!
        sf.damage_fighter(idx, CM3_MISSILE_DAMAGE, false, true);
        assert!(sf.enemies[idx].alive, "1 regular CM-3 missile must NOT one-shot a standard fighter!");
        assert!(sf.enemies[idx].hp > 50.0 && sf.enemies[idx].shield <= 0.0);

        // 2nd regular CM-3 Concussion Missile (95 dmg) must cleanly destroy it!
        sf.damage_fighter(idx, CM3_MISSILE_DAMAGE, false, true);
        assert!(!sf.enemies[idx].alive, "2 regular CM-3 missiles must destroy a standard fighter!");
    }

    #[test]
    fn cluster_4aam_one_shots_standard_fighters_while_cm3_requires_two_and_heavy_targets_survive() {
        let mut sf = StarfighterState::new(StarfighterMission::PeragusDebris);
        assert_eq!(CM3_MISSILE_DAMAGE, 95.0);
        assert_eq!(CLUSTER_MISSILE_DAMAGE, 195.0);

        // 1. Standard fighter (SithInterceptor: 126 HP + 52 SHD = 178 EHP) is 1-SHOT by 1 Cluster munition!
        let std_idx = sf
            .enemies
            .iter()
            .position(|e| e.alive && !e.is_named_ace && e.class == EnemyClass::SithInterceptor)
            .expect("Standard fighter");
        sf.damage_fighter(std_idx, CLUSTER_MISSILE_DAMAGE, false, true);
        assert!(!sf.enemies[std_idx].alive, "4-Lock Cluster (195 dmg) MUST 1-shot standard fighters!");

        // 2. Heavy Gunship (235 HP + 128 SHD = 363 EHP) survives 1 Cluster hit cleanly!
        let mut sf_heavy = StarfighterState::new(StarfighterMission::DxunMandalorianRaid);
        let basilisk_idx = sf_heavy
            .enemies
            .iter()
            .position(|e| e.alive && e.class == EnemyClass::MandoBasilisk)
            .expect("Basilisk heavy craft");
        sf_heavy.damage_fighter(basilisk_idx, CLUSTER_MISSILE_DAMAGE, false, true);
        assert!(sf_heavy.enemies[basilisk_idx].alive, "Heavy Basilisk / Gunship must survive 1 Cluster hit");

        // 3. Named Ace (Capt. Tarkan Vex on Onderon Wave 1) survives 1 Cluster hit cleanly!
        let mut sf_ace = StarfighterState::new(StarfighterMission::OnderonBlockade);
        let ace_idx = sf_ace
            .enemies
            .iter()
            .position(|e| e.alive && e.is_named_ace)
            .expect("Named Ace");
        sf_ace.damage_fighter(ace_idx, CLUSTER_MISSILE_DAMAGE, false, true);
        assert!(sf_ace.enemies[ace_idx].alive, "Named Ace must survive 1 Cluster hit");

        // 4. HK-47 is assembled by default in SpaceLoadout::default() so both turrets operate!
        assert!(sf.loadout.hk47_assembled, "HK-47 must be assembled by default for dual dorsal+ventral turrets");
    }

    #[test]
    fn hollow_ring_carrier_and_canyon_flythrough_thread_the_needle_without_bonking() {
        // 1. Nar Shaddaa Inexpugnable Command Carrier: exact hollow ring collision!
        let mut sf = StarfighterState::new(StarfighterMission::NarShaddaaConvoy);
        assert_eq!(sf.capital.hull_shape, CapitalHullShape::InexpugnableRing);
        let cap_pos = sf.capital.pos;
        let cap_q = sf.capital.orient;

        // Flying straight through the giant forward semicircular ring hole (`local (0, 0, -36)`) MUST NOT collide!
        let hole_fwd = cap_pos + cap_q * Vec3::new(0.0, 0.0, -36.0);
        assert!(
            sf.capital.closest_hull_collision(hole_fwd, 6.8).is_none(),
            "Center of forward Inexpugnable ring hole must be 100% open to fly through!"
        );
        // Flying through the aft-port & aft-starboard quarter holes (`local (±30, 0, +28)`) MUST NOT collide!
        let hole_aft_l = cap_pos + cap_q * Vec3::new(-30.0, 0.0, 28.0);
        let hole_aft_r = cap_pos + cap_q * Vec3::new(30.0, 0.0, 28.0);
        assert!(sf.capital.closest_hull_collision(hole_aft_l, 6.8).is_none());
        assert!(sf.capital.closest_hull_collision(hole_aft_r, 6.8).is_none());

        // Hitting the solid outer ring rim (`local (+64, 0, 0)`), prow (`(0, 0, -64)`), or central sphere (`(0, 2, 0)`) MUST collide!
        let rim_pt = cap_pos + cap_q * Vec3::new(64.0, 0.0, 0.0);
        let sphere_pt = cap_pos + cap_q * Vec3::new(0.0, 2.0, 0.0);
        assert!(sf.capital.closest_hull_collision(rim_pt, 6.8).is_some(), "Solid ring rim must still block ship!");
        assert!(sf.capital.closest_hull_collision(sphere_pt, 6.8).is_some(), "Central command sphere must still block ship!");

        // Actually flying the Ebon Hawk cleanly through the ring hole triggers "THREADED THE NEEDLE!" with zero shield loss!
        sf.force = 40.0;
        let sh_before = sf.shield;
        let score_before = sf.score;
        sf.player_pos = hole_fwd;
        sf.player_vel = cap_q * Vec3::new(0.0, -60.0, 0.0);
        sf.step_collisions();
        assert_eq!(sf.needle_threads, 1, "Flying through carrier ring hole must trigger THREADED THE NEEDLE!");
        assert!(sf.score >= score_before + 400, "Threading the needle must award +400 pts");
        assert!(sf.force >= 65.0, "Threading the needle must grant +25 Force boost");
        assert!(sf.shield >= sh_before, "Clean fly-through must deal zero collision damage");

        // 2. Republic Swiftsure Battleship: open forward bow launch canyon (`local (0, 6, -75)`) is flyable while prongs collide!
        let sf_rep = StarfighterState::new(StarfighterMission::RepublicConvoyEscort);
        assert_eq!(sf_rep.capital.hull_shape, CapitalHullShape::TwinProngCanyon);
        let canyon_pt = sf_rep.capital.pos + sf_rep.capital.orient * Vec3::new(0.0, 6.0, -75.0);
        let prong_pt = sf_rep.capital.pos + sf_rep.capital.orient * Vec3::new(20.0, 0.0, -75.0);
        assert!(sf_rep.capital.closest_hull_collision(canyon_pt, 6.8).is_none(), "Central launch canyon must be open!");
        assert!(sf_rep.capital.closest_hull_collision(prong_pt, 6.8).is_some(), "Solid bow prongs must still block ship!");
    }

    #[test]
    fn stealth_baffles_disable_shields_spike_heat_boost_ambush_and_regen_after_detection() {
        let mut sf = StarfighterState::new(StarfighterMission::UnknownRegionsVanguard);
        assert!(!sf.player_detected, "Player must begin undetected at long standoff range");
        assert!(!sf.stealth_active);
        assert!(sf.shield > 50.0);

        // 1. Engage Stealth Baffles -> shields immediately drop to 0 & cannot regenerate while cloaked!
        assert!(sf.toggle_stealth(), "Engaging stealth while undetected must succeed");
        assert!(sf.stealth_active);
        assert_eq!(sf.shield, 0.0, "Stealth must drop shields to 0!");
        assert!(sf.ambush_strike_ready, "Stealth must arm the +45% surprise ambush strike");
        for _ in 0..120 {
            sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        }
        assert_eq!(sf.shield, 0.0, "Shields MUST NOT regenerate while Stealth Baffles remain active!");

        // 2. Firing weapons from Stealth spikes heat faster, triggers +45% Ambush, drops Stealth,
        //    and puts shields on regeneration recovery from 0!
        sf.locked_target = Some(TargetId::Fighter(0));
        sf.lock_progress = 1.0;
        let mut fire_keys = HashSet::new();
        fire_keys.insert(KeyCode::KeyG);
        sf.step(1.0 / 30.0, &fire_keys, false, false);
        assert!(!sf.stealth_active, "Firing from stealth must blow stealth baffles!");
        assert!(sf.player_detected, "Firing must mark player detected");
        assert!(sf.stealth_ambush_timer > 1.5, "Opening strike from stealth must stun/scramble hostiles");
        assert!(sf.turret_heat > 5.0, "Firing while stealth baffles were active must spike weapon heat");
        assert_eq!(sf.shield, 0.0, "Shields start at 0 right after stealth drops!");

        // 3. After capacitor spool-up delay, shields regenerate back up normally!
        for _ in 0..130 {
            sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        }
        assert!(sf.shield > 5.0, "Shields must regenerate back up once stealth has dropped!");
    }

    #[test]
    fn multi_wave_mission_tiers_and_four_phase_dreadnought_boss_director() {
        // Required story missions stay crisp 1-wave (<= 2 min)
        assert_eq!(StarfighterState::new(StarfighterMission::OnderonBlockade).total_waves, 1);
        assert_eq!(StarfighterState::new(StarfighterMission::TelosExchangeAmbush).total_waves, 1);
        // Optional sidequests run 3 escalating waves (~5 min)
        assert_eq!(StarfighterState::new(StarfighterMission::PeragusDebris).total_waves, 3);
        assert_eq!(StarfighterState::new(StarfighterMission::NarShaddaaConvoy).total_waves, 3);
        // Big fleet missions run 5 waves (~7-10 min)
        assert_eq!(StarfighterState::new(StarfighterMission::RepublicConvoyEscort).total_waves, 5);
        assert_eq!(StarfighterState::new(StarfighterMission::ExchangeShadowFleet).total_waves, 5);

        // Big Boss: Unknown Regions Dreadnought runs 8 waves across 4 Boss Phases (~15-20 min)
        let mut boss = StarfighterState::new(StarfighterMission::UnknownRegionsVanguard);
        assert_eq!(boss.total_waves, 8);
        assert_eq!(boss.total_boss_phases, 4);
        assert!(boss.capital_phase_locked(), "Phase 1 Dreadnought must be Phase-Shielded until outer picket falls");

        // Subsystems deflect damage while Phase 1 shield lock holds!
        let sub0_hp = boss.capital.subsystems[0].hp;
        boss.damage_subsystem(0, 250.0, true, true);
        assert_eq!(boss.capital.subsystems[0].hp, sub0_hp, "Phase-locked Dreadnought subsystem must take 0 damage");

        // Clear Wave 1 & Wave 2 -> spawns Wave 3 & unlocks Boss Phase 2 + T3-M4 resupplies warheads!
        boss.loadout.concussion = 4;
        for target_w in 2..=3u8 {
            for i in 0..boss.enemies.len() {
                boss.enemies[i].alive = false;
            }
            for _ in 0..100 {
                boss.step(1.0 / 30.0, &HashSet::new(), false, false);
                if boss.wave_index == target_w {
                    break;
                }
            }
            assert_eq!(boss.wave_index, target_w, "Wave director must advance to wave {target_w}");
            assert!(boss.alive_hostile_fighters_count() >= 8, "New reinforcement wave must spawn fresh hostiles");
        }
        assert_eq!(boss.boss_phase, 2, "Wave 3 must advance Dreadnought into Boss Phase 2");
        assert!(!boss.capital_phase_locked(), "Phase 2 must unlock Dreadnought outer batteries");
        assert!(boss.loadout.concussion > 4, "T3-M4 must resupply warheads from cargo hold between waves");
    }

    #[test]
    fn dodge_window_missile_telegraph_stagger_shield_buffer_and_spawn_grace() {
        // 1. Telos Ambush must keep player undetected during the 2.5s spawn grace window so Stealth can be toggled!
        let mut sf = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        for _ in 0..45 {
            sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        }
        assert!(
            !sf.player_detected,
            "Player must stay undetected during 2.5s spawn grace window (elapsed={:.2}s)",
            sf.elapsed
        );
        assert!(sf.toggle_stealth(), "Player must be able to engage Stealth Baffles during spawn grace!");

        // 2. Simultaneous burst breaking a deflector shield quadrant triggers 0.42s hull grace buffer!
        let mut s2 = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        let start_hull = s2.hull;
        let aft_shield = s2.shield_quads[1];
        // Break the rear quadrant with 10 overflow -> 10 * 0.45 = 4.5 hull loss + 0.42s buffer!
        s2.apply_player_damage_quad(aft_shield + 10.0, 1);
        assert!(s2.shield_quads[1] <= 0.01);
        assert!(s2.hull_grace_timer >= 0.40, "Breaking a shield quadrant must grant 0.42s hull grace buffer");
        let hull_after_break = s2.hull;
        assert!(
            (start_hull - hull_after_break - 4.5).abs() < 0.2,
            "Shield collapse must absorb 55% of breaking overflow (lost {:.2})",
            start_hull - hull_after_break
        );
        // Immediate simultaneous follow-up hits in the same frame must NOT delete hull during grace buffer!
        s2.apply_player_damage_quad(25.0, 1);
        s2.apply_player_damage_quad(25.0, 1);
        assert_eq!(s2.hull, hull_after_break, "Simultaneous follow-up hits must be buffered during 0.42s grace!");

        // 3. Multiple aligned fighters must telegraph 0.85s BEFORE launching, and fire only 1 staggered missile!
        let mut s3 = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        s3.player_detected = true;
        s3.enemy_missile_stagger_cd = 0.0;
        s3.incoming_lock_warning_s = 0.0;
        for f in &mut s3.supply_frigates {
            f.disarmed = true;
        }
        // Place 3 fighters 300m behind the player flying straight at the player with missile_cd ready
        for i in 0..3 {
            s3.enemies[i].alive = true;
            s3.enemies[i].pos = s3.player_pos + Vec3::new((i as f32 - 1.0) * 18.0, 0.0, 300.0);
            s3.enemies[i].vel = Vec3::new(0.0, 0.0, -70.0);
            s3.enemies[i].missile_cd = 0.0;
            s3.enemies[i].fire_cd = 99.0;
        }
        for i in 3..s3.enemies.len() {
            s3.enemies[i].alive = false;
        }
        // Step 1 frame -> telegraph starts, ZERO missiles launched yet!
        s3.step(1.0 / 30.0, &HashSet::new(), false, false);
        assert!(s3.incoming_lock_warning_s > 0.8, "First ready fighter must trigger 0.85s pre-launch lock warning");
        assert!(s3.enemy_missile_stagger_cd > 0.7, "Telegraph must block other fighters from bypassing the warning");
        assert_eq!(
            s3.missiles.iter().filter(|m| !m.from_player).count(),
            0,
            "No enemy missile may launch before the 0.85s telegraph expires!"
        );
        // Step 0.90s -> exactly 1 staggered missile launches and global stagger resets to >= 3.0s!
        for _ in 0..27 {
            s3.step(1.0 / 30.0, &HashSet::new(), false, false);
        }
        let enemy_msls = s3.missiles.iter().filter(|m| !m.from_player).count();
        assert_eq!(enemy_msls, 1, "Only 1 staggered enemy missile should launch after the 0.85s telegraph!");
        assert!(s3.enemy_missile_stagger_cd > 2.5, "Global missile stagger must enforce >= 3.4s gap before next launch!");
    }

    #[test]
    fn all_9_missions_have_unique_objective_kinds_and_clean_handoff_contracts() {
        let mut seen = HashSet::new();
        for m in StarfighterMission::ALL {
            let sf = StarfighterState::new(m);
            let kind = sf.objective_kind();
            assert!(
                seen.insert(kind as u8),
                "Mission {m:?} duplicated MissionObjectiveKind {kind:?}!"
            );
            assert!(sf.umbilical_installed(), "Standalone sorties default umbilical installed");
            let (_, instances, _, _, _, _) = sf.build_scene(16.0 / 9.0);
            assert!(!instances.is_empty(), "{m:?} must render 3D instances cleanly");
        }
        assert_eq!(seen.len(), 9, "All 9 missions must map to 9 distinct MissionObjectiveKinds");
    }

    #[test]
    fn mission1_telos_flexible_umbilical_cockpit_dock_and_handoff() {
        let mut sf = StarfighterState::new(StarfighterMission::TelosExchangeAmbush);
        // If umbilical is uninstalled, boarding is blocked until installed!
        sf.set_umbilical_installed(false);
        for fi in 0..2 {
            for hi in 0..4 {
                sf.damage_frigate_hardpoint(fi, hi, 300.0, true);
            }
        }
        for i in 0..sf.enemies.len() {
            sf.enemies[i].alive = false;
        }
        assert!(!sf.can_trigger_undivided_board(), "Cannot extend umbilical if not installed");

        // Install Flexible Boarding Umbilical -> clear initial wave -> Scuttle Wing spawns -> clear Scuttle Wing -> cockpit docking cone opens!
        sf.set_umbilical_installed(true);
        let keys = HashSet::new();
        sf.step(1.0 / 30.0, &keys, false, false);
        assert_eq!(sf.ambush_phase, AmbushPhase::EscortToTelos);
        for i in 0..sf.enemies.len() {
            sf.enemies[i].alive = false;
        }
        assert!(sf.can_trigger_undivided_board());
        let dock_pt = sf.telos_cockpit_dock_pos().expect("Must compute Iron Ledger bow cockpit dock point");
        assert!(dock_pt.distance(sf.supply_frigates[0].pos) > 25.0);

        // Fly into the bow cockpit docking cone -> clamps & transitions to BoardingModule handoff!
        for _ in 0..60 {
            if sf.finished {
                break;
            }
            let cur_dock = sf.telos_cockpit_dock_pos().unwrap_or(dock_pt);
            sf.player_pos = cur_dock;
            sf.player_vel = Vec3::ZERO;
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.won && sf.finished && sf.mission_obj.umbilical_docked);
        match sf.post_sortie_handoff() {
            PostSortieHandoff::BoardingModule { mission, frigate_name, sortie } => {
                assert_eq!(mission, StarfighterMission::TelosExchangeAmbush);
                assert_eq!(frigate_name, "IRON LEDGER");
                assert!(sortie.umbilical_docked);
            }
            other => panic!("Expected BoardingModule handoff, got {other:?}"),
        }
    }

    #[test]
    fn mission2_onderon_tarkan_vex_iff_jammer_restores_royalist_hammerhead() {
        let mut sf = StarfighterState::new(StarfighterMission::OnderonBlockade);
        sf.trigger_onderon_chaos();
        assert_eq!(sf.capital.iff, ShipIff::Neutral);
        let ace_idx = sf.enemies.iter().position(|e| e.is_named_ace).expect("Capt. Tarkan Vex");
        sf.damage_fighter(ace_idx, 900.0, false, true);
        assert!(sf.mission_obj.onderon_jammer_cleared, "Killing Vex must clear orbital IFF jammer");
        assert_eq!(sf.capital.iff, ShipIff::Friendly, "Royalist Hammerhead must return to Friendly IFF");
    }

    #[test]
    fn mission3_peragus_volatile_fuel_pockets_chain_blast_and_barge_jump_beacons() {
        let mut sf = StarfighterState::new(StarfighterMission::PeragusDebris);
        assert_eq!(sf.mission_obj.salvage_barges.len(), 3, "Peragus must spawn 3 Republic Fuel Barges");
        let pockets: Vec<usize> = sf
            .mission_obj
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.kind == MissionNodeKind::FuelPocket)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(pockets.len(), 6, "Peragus must spawn 6 Volatile Peragian Fuel Pockets");

        // Lure a hostile fighter near Pocket 0 and shoot the pocket -> 185m chain-blast wipes fighter!
        let p0 = sf.mission_obj.nodes[pockets[0]].pos;
        sf.enemies[0].pos = p0 + Vec3::new(95.0, 0.0, 0.0);
        sf.damage_mission_node(pockets[0], 100.0, false, true);
        assert!(!sf.enemies[0].alive, "Fuel Pocket 185m chain-blast must wipe nearby scavenger fighter");
        assert!(sf.mission_obj.fuel_pockets_detonated >= 1 && sf.mission_obj.fuel_chain_kills >= 1);

        // Tag all 3 Republic Fuel Barges by flying within 115m for 3.5s -> barges jump to Telos!
        let keys = HashSet::new();
        for bi in 0..3 {
            for _ in 0..115 {
                if sf.mission_obj.salvage_barges[bi].tagged {
                    break;
                }
                sf.player_pos = sf.mission_obj.salvage_barges[bi].pos + Vec3::new(20.0, 0.0, 0.0);
                sf.player_vel = Vec3::ZERO;
                sf.step(1.0 / 30.0, &keys, false, false);
            }
            assert!(sf.mission_obj.salvage_barges[bi].tagged && sf.mission_obj.salvage_barges[bi].jumped_safe);
        }
        // Defeat Ace -> clean victory via salvage objective!
        sf.ace_killed = true;
        sf.step(1.0 / 30.0, &keys, false, false);
        assert!(sf.won && sf.finished);
        assert_eq!(sf.sortie_outcome_summary().objective_metric, 3);
    }

    #[test]
    fn mission4_republic_convoy_gravity_well_pylons_jump_charge_and_torpedo_intercept() {
        let mut sf = StarfighterState::new(StarfighterMission::RepublicConvoyEscort);
        let pylons: Vec<usize> = sf
            .mission_obj
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.kind == MissionNodeKind::GravityWellPylon)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(pylons.len(), 3, "Must spawn 3 Interdictor Gravity-Well Pylons");

        // With all 3 pylons alive, RNS Resolute hyperdrive cannot charge (`0%/s`).
        let keys = HashSet::new();
        for _ in 0..30 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert_eq!(sf.mission_obj.jump_charge_pct, 0.0, "3 alive pylons must hold jump charge at 0%");

        // Destroy all 3 Gravity-Well Pylons -> jump charge accelerates cleanly!
        for pi in pylons {
            sf.damage_mission_node(pi, 600.0, true, true);
        }
        sf.player_detected = true;
        sf.mission_obj.torpedo_spawn_cd = 0.01;
        for _ in 0..10 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.mission_obj.jump_charge_pct > 1.0, "Destroying pylons must charge RNS Resolute hyperdrive");
        let torp_idx = sf
            .mission_obj
            .nodes
            .iter()
            .position(|n| n.alive && n.kind == MissionNodeKind::CapitalTorpedo)
            .expect("Must launch shootable Anti-Capital Heavy Torpedo");
        sf.damage_mission_node(torp_idx, 50.0, false, true);
        assert_eq!(sf.mission_obj.torpedoes_intercepted, 1, "Shooting torpedo must credit intercept");

        // Reach 100% jump charge + Ace defeated -> clean breakout victory!
        sf.ace_killed = true;
        sf.mission_obj.jump_charge_pct = 99.9;
        sf.step(1.0 / 30.0, &keys, false, false);
        assert!(sf.won && sf.finished);
    }

    #[test]
    fn mission5_dxun_basilisk_drop_floor_honor_and_kandosii_ventral_trench_run() {
        let mut sf = StarfighterState::new(StarfighterMission::DxunMandalorianRaid);
        assert_eq!(sf.mission_obj.drop_floor_y, -260.0);
        let vents: Vec<usize> = sf
            .mission_obj
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.kind == MissionNodeKind::KandosiiHeatVent)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(vents.len(), 3, "Kandosii must expose 3 Ventral Reactor Heat Vents");

        // Intercepting a Basilisk above -260m awards +150 Honor!
        let bas_idx = sf.enemies.iter().position(|e| e.class == EnemyClass::MandoBasilisk).unwrap();
        sf.enemies[bas_idx].pos.y = 40.0;
        sf.damage_fighter(bas_idx, 600.0, false, true);
        assert_eq!(sf.mission_obj.basilisks_intercepted, 1);
        assert_eq!(sf.mission_obj.honor_score, 150);

        // Standoff fire (>240m above belly) bounces off trench baffles; close ventral dive (<=165m) tags all 3 vents!
        sf.player_pos = sf.capital.pos + Vec3::new(0.0, 320.0, 320.0);
        sf.damage_mission_node(vents[0], 200.0, false, true);
        assert!(sf.mission_obj.nodes[vents[0]].alive, "Distant dorsal fire must not tag Kandosii ventral vents");

        for vi in vents {
            sf.player_pos = sf.mission_obj.nodes[vi].pos + Vec3::new(0.0, -30.0, 0.0);
            sf.damage_mission_node(vi, 200.0, false, true);
        }
        assert_eq!(sf.mission_obj.kandosii_vents_tagged, 3);
        assert!(!sf.mission_obj.kandosii_dorsal_armored);
        assert!(sf.mission_obj.honor_score >= 900);

        sf.ace_killed = true;
        sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        assert!(sf.won && sf.finished);
    }

    #[test]
    fn mission6_nar_shaddaa_transponder_scan_igbc_ledger_and_optional_boarding() {
        let mut sf = StarfighterState::new(StarfighterMission::NarShaddaaConvoy);
        assert_eq!(sf.mission_obj.scan_targets.len(), 5, "Must spawn 5 disguised orbital freighters");
        let shell_n = sf.mission_obj.scan_targets.iter().filter(|s| s.is_shell_runner).count();
        let ref_n = sf.mission_obj.scan_targets.iter().filter(|s| !s.is_shell_runner).count();
        assert_eq!((shell_n, ref_n), (3, 2), "Must hide 3 IGBC Shell Runners + 2 Innocent Refugee Haulers");

        // Close-range scan (`<= 155m` for `2.5s`) reveals Shell Runner as Hostile & Refugee as Friendly!
        let keys = HashSet::new();
        for si in 0..2 {
            let ei = sf.mission_obj.scan_targets[si].enemy_idx;
            for _ in 0..85 {
                if sf.mission_obj.scan_targets[si].scanned {
                    break;
                }
                sf.player_pos = sf.enemies[ei].pos + Vec3::new(25.0, 0.0, 0.0);
                sf.player_vel = Vec3::ZERO;
                sf.step(1.0 / 30.0, &keys, false, false);
            }
            assert!(sf.mission_obj.scan_targets[si].scanned);
            let expected_iff = if sf.mission_obj.scan_targets[si].is_shell_runner {
                ShipIff::Hostile
            } else {
                ShipIff::Friendly
            };
            assert_eq!(sf.enemies[ei].iff, expected_iff);
        }

        // Crippling Carrier Ion Engines drops Encrypted IGBC Ledger Pod!
        let ion_idx = sf.capital.subsystems.iter().position(|s| s.kind == SubsystemKind::IonEngines).unwrap();
        sf.capital.shield = 0.0;
        sf.damage_subsystem(ion_idx, 900.0, true, true);
        assert!(sf.mission_obj.ledger_pod_spawned);

        // Optional Flexible Umbilical Boarding on crippled Ledger-1 hands off to BoardingModule!
        let ledger1_ei = sf.mission_obj.optional_board_target_enemy.unwrap();
        sf.enemies[ledger1_ei].hp = sf.enemies[ledger1_ei].max_hp * 0.35;
        assert!(sf.can_trigger_optional_board());
        assert!(sf.trigger_optional_board());
        assert!(matches!(
            sf.post_sortie_handoff(),
            PostSortieHandoff::BoardingModule { mission: StarfighterMission::NarShaddaaConvoy, frigate_name: "LEDGER-1", .. }
        ));
    }

    #[test]
    fn mission7_nal_hutta_sensor_buoys_vault_clamps_bonds_and_extraction_ring() {
        let mut sf = StarfighterState::new(StarfighterMission::NalHuttaYachtHeist);
        let buoys: Vec<usize> = sf.mission_obj.nodes.iter().enumerate().filter(|(_, n)| n.kind == MissionNodeKind::HuttSensorBuoy).map(|(i, _)| i).collect();
        let clamps: Vec<usize> = sf.mission_obj.nodes.iter().enumerate().filter(|(_, n)| n.kind == MissionNodeKind::YachtVaultClamp).map(|(i, _)| i).collect();
        assert_eq!(buoys.len(), 4, "Must spawn 4 Hutt Customs Sensor Buoys");
        assert_eq!(clamps.len(), 3, "Must spawn 3 Gilded Yacht Belly Vault Clamps");

        // Silence all 4 buoys & pop all 3 Vault Clamps -> drops 3 Telos Fuel Bearer-Bond Pods + opens Extraction Ring!
        for bi in buoys {
            sf.damage_mission_node(bi, 200.0, false, true);
        }
        assert_eq!(sf.mission_obj.buoys_silenced, 4);
        for ci in clamps {
            sf.damage_mission_node(ci, 250.0, false, true);
        }
        assert_eq!(sf.mission_obj.clamps_popped, 3);
        assert_eq!(sf.mission_obj.cargo_pods.len(), 3, "Severing 3 clamps must drop 3 Bearer-Bond pods");
        let (ex_pos, _) = sf.mission_obj.extraction_ring.expect("Popping all 3 clamps must open Gold Extraction Ring");

        // Fly into the Gold Hyperspace Extraction Ring -> completes heist & scoops remaining bonds!
        let keys = HashSet::new();
        for _ in 0..55 {
            if sf.finished {
                break;
            }
            sf.player_pos = ex_pos;
            sf.player_vel = Vec3::ZERO;
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.won && sf.finished && sf.mission_obj.extracted_clean);
        assert_eq!(sf.mission_obj.bonds_collected, 3);
    }

    #[test]
    fn mission8_exchange_shadow_fleet_cloak_relays_emp_exposure_and_stasis_mines() {
        let mut sf = StarfighterState::new(StarfighterMission::ExchangeShadowFleet);
        let relays: Vec<usize> = sf.mission_obj.nodes.iter().enumerate().filter(|(_, n)| n.kind == MissionNodeKind::CloakRelay).map(|(i, _)| i).collect();
        let mines: Vec<usize> = sf.mission_obj.nodes.iter().enumerate().filter(|(_, n)| n.kind == MissionNodeKind::StasisMine).map(|(i, _)| i).collect();
        assert_eq!(relays.len(), 3, "Must spawn 3 EMP Cloak Relays");
        assert!(mines.len() >= 4, "Must spawn Stasis Web Mines");

        // Vision cloaks -> breaks subsystem seeker lock; shattering a Cloak Relay triggers EMP De-Cloak + 1.5x exposure!
        sf.mission_obj.vision_cloaked = true;
        sf.damage_mission_node(relays[0], 450.0, true, true);
        assert!(!sf.mission_obj.vision_cloaked, "Destroying Cloak Relay must EMP de-cloak Vision");
        assert!(sf.mission_obj.vision_exposed_timer >= 29.0, "EMP De-Cloak must open 30s 1.5x damage window");

        // Clipping a Stasis Web Mine applies 3.5s tractor drag -> Chaff Flares [C] immediately purge drag!
        let mine_pos = sf.mission_obj.nodes[mines[0]].pos;
        sf.player_pos = mine_pos;
        sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        assert!(sf.mission_obj.stasis_drag_timer > 3.0, "Clipping Stasis Mine must apply tractor drag");
        assert!(sf.deploy_flares());
        assert_eq!(sf.mission_obj.stasis_drag_timer, 0.0, "Chaff Flares must immediately break Stasis Web drag");
    }

    #[test]
    fn mission9_unknown_regions_obelisks_beam_sweep_repair_drones_and_exposed_core() {
        let mut sf = StarfighterState::new(StarfighterMission::UnknownRegionsVanguard);
        let obelisks: Vec<usize> = sf.mission_obj.nodes.iter().enumerate().filter(|(_, n)| n.kind == MissionNodeKind::ResonanceObelisk).map(|(i, _)| i).collect();
        assert_eq!(obelisks.len(), 3, "Phase 1 must spawn 3 Dark-Side Resonance Obelisks");
        assert!(sf.capital_phase_locked());

        // Phase 1: Shattering all 3 Obelisks immediately drops Battle-Meditation Phase Lock!
        for oi in obelisks {
            sf.damage_mission_node(oi, 500.0, true, true);
        }
        assert_eq!(sf.mission_obj.obelisks_shattered, 3);
        assert!(!sf.capital_phase_locked(), "Shattering 3 Obelisks must break Phase-1 lock");
        assert_eq!(sf.boss_phase, 2);

        // Phase 2: Axial Proton Beam charges (3s) then fires (4s)!
        sf.mission_obj.beam_cycle_t = 18.0;
        sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        assert!(sf.mission_obj.beam_charging, "Phase 2 must charge telegraphed Axial Proton Beam");

        // Phase 3: Spawns 4 Sith Hull Repair Drones regenerating Centurion hull!
        sf.boss_phase = 3;
        sf.capital.hull = 2000.0;
        sf.step(0.05, &HashSet::new(), false, false);
        assert!(sf.mission_obj.repair_drones_spawned);
        assert!(sf.capital.hull > 2000.0, "Active Repair Drones must regenerate Dreadnought hull");

        // Phase 4: Exposes Ventral Hypermatter Reactor Core (2.0x Proton/Ion damage -> shatters Centurion!)
        sf.boss_phase = 4;
        sf.step(1.0 / 30.0, &HashSet::new(), false, false);
        let core_idx = sf.mission_obj.nodes.iter().position(|n| n.alive && n.kind == MissionNodeKind::ExposedReactorCore).expect("Phase 4 must expose Ventral Reactor Core");
        sf.damage_mission_node(core_idx, 500.0, true, true); // 500 * 2.0 = 1000 >= 950 HP!
        assert!(sf.capital.destroyed, "Shattering Exposed Hypermatter Core with 2x Proton/Ion must destroy Centurion!");
    }
}
