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
            Self::Nearby => 340.0,
            Self::Middle => 720.0,
            Self::FullMap => 1500.0,
        }
    }

    pub fn screen_radius_px(self) -> f32 {
        match self {
            Self::Nearby => 74.0,
            Self::Middle => 78.0,
            Self::FullMap => 94.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Nearby => "RADAR: NEAR 340M",
            Self::Middle => "RADAR: MID 720M",
            Self::FullMap => "RADAR: FULL MAP",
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
            Self::Concussion => 680.0,
            Self::ProtonTorpedo => 880.0,
            Self::ClusterConcussion => 720.0,
            Self::Qaam => 760.0,
            Self::IonPulse => 640.0,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AiBehavior {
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

#[derive(Clone, Debug)]
pub struct CapitalWarship {
    pub name: &'static str,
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
    pub fn subsystem_world_pos(&self, idx: usize) -> Vec3 {
        self.pos + self.orient * self.subsystems[idx].local_offset
    }

    pub fn shield_gen_alive(&self) -> bool {
        self.subsystems
            .iter()
            .any(|s| s.alive && s.kind == SubsystemKind::ShieldGenerator)
    }

    /// Exact multi-volume oriented hull collision test against the Capital Warship's armored fuselage
    /// and dorsal command bridge superstructure. Returns `Some((world_outward_normal, penetration_depth))`
    /// whenever a sphere at `world_pt` with `radius` contacts or penetrates the warship.
    pub fn closest_hull_collision(&self, world_pt: Vec3, radius: f32) -> Option<(Vec3, f32)> {
        if self.destroyed {
            return None;
        }
        let inv_q = self.orient.inverse();
        let loc = inv_q * (world_pt - self.pos);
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
            let rel = loc - bc;
            let clamped = rel.clamp(-bh, bh);
            let diff = rel - clamped;
            let dist_sq = diff.length_squared();
            if dist_sq >= radius * radius {
                continue;
            }
            let (loc_n, pen) = if dist_sq > 1e-6 {
                let d = dist_sq.sqrt();
                (diff / d, radius - d)
            } else {
                // Center is strictly inside the box: push out along nearest face!
                let dx = bh.x - rel.x.abs();
                let dy = bh.y - rel.y.abs();
                let dz = bh.z - rel.z.abs();
                if dx <= dy && dx <= dz {
                    (Vec3::new(if rel.x >= 0.0 { 1.0 } else { -1.0 }, 0.0, 0.0), radius + dx)
                } else if dy <= dz {
                    (Vec3::new(0.0, if rel.y >= 0.0 { 1.0 } else { -1.0 }, 0.0), radius + dy)
                } else {
                    (Vec3::new(0.0, 0.0, if rel.z >= 0.0 { 1.0 } else { -1.0 }), radius + dz)
                }
            };
            if best.is_none_or(|(_, bp)| pen > bp) {
                let wn = (self.orient * loc_n).normalize_or_zero();
                best = Some((wn, pen));
            }
        }
        best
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

const BOLT_SPEED_PLAYER: f32 = 720.0;
const BOLT_SPEED_ENEMY: f32 = 215.0;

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
        Self::new_with_loadout(mission, loadout, campaign_segment, true)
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
        let enemies = Self::spawn_enemies(mission);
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
                .then_some((Vec3::new(420.0, 145.0, -760.0), 120.0)),
            dxun_escape_progress: 0.0,
            escaped_to_dxun: false,
            ambush_phase: AmbushPhase::Engage,
            ambush_resolution: AmbushResolution::None,
            supply_frigates,
            contraband_pods: Vec::new(),
            contraband_collected: 0,
            fighters_fled: 0,
            telos_arrest_zone: (mission == StarfighterMission::TelosExchangeAmbush)
                .then_some((Vec3::new(-180.0, 125.0, -780.0), 145.0)),
            escort_progress: 0.0,
            escort_wave_spawned: false,
            boarding_lock_progress: 0.0,
            convoy_morale_broken: false,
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
            playtest_log: if live_audio || std::env::var("REDEMPTION_SPACE_LOG").is_ok_and(|v| v == "1") {
                SpacePlaytestLog::open(mission, &loadout, campaign_segment)
            } else {
                None
            },
        };
        if mission == StarfighterMission::OnderonBlockade {
            st.say(
                "ATTON",
                "HOLD ON! ONDERONIAN FIGHTERS BREAKING FORMATION -- INCOMING HOSTILES! BAO-DUR, HK, MAN THE TURRETS!",
                [0.24, 1.0, 0.56],
                5.4,
            );
        } else if mission == StarfighterMission::TelosExchangeAmbush {
            st.say(
                "ATTON",
                "TSF AMBUSH LIVE! TWO ARMED EXCHANGE FRIGATES IN THE TELOS BELT -- STRIP THEIR WEAPONS AND CLEAR ALL ESCORT FIGHTERS TO BOARD IRON LEDGER UNIMPEDED!",
                [0.42, 0.92, 1.0],
                6.2,
            );
        } else {
            st.say(
                "ATTON",
                "EBON HAWK ONLINE! SWIVEL TURRETS TRACKING AND CM-3 CONCUSSION BAYS ARMED!",
                [0.32, 0.96, 1.0],
                5.0,
            );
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

    fn build_capital(mission: StarfighterMission) -> CapitalWarship {
        let (name, iff, pos, len, wid, hgt, shield, hull, subs) = match mission {
            StarfighterMission::PeragusDebris => (
                "EXCHANGE FUEL SALVAGE CRUISER",
                ShipIff::Hostile,
                Vec3::new(28.0, 16.0, -560.0),
                132.0,
                36.0,
                22.0,
                220.0,
                420.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 10.5, -10.0), 12.0, 165.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-16.0, 4.5, -24.0), 10.5, 130.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(16.0, 4.5, -24.0), 10.5, 130.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 46.0), 13.5, 160.0),
                ],
            ),
            StarfighterMission::NarShaddaaConvoy => (
                "EXCHANGE HEAVY CARRIER",
                ShipIff::Hostile,
                Vec3::new(-36.0, 24.0, -610.0),
                168.0,
                52.0,
                28.0,
                320.0,
                560.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 13.5, -14.0), 13.0, 200.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-23.0, 5.5, -30.0), 11.5, 155.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(23.0, 5.5, -30.0), 11.5, 155.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 19.0, 18.0), 13.0, 185.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 56.0), 15.0, 190.0),
                ],
            ),
            StarfighterMission::OnderonBlockade => (
                "TALIA HAMMERHEAD CRUISER",
                ShipIff::Friendly, // Republic/Royal Hammerhead holding Iziz blockade gate BLUE initially; turns YELLOW in chaos!
                Vec3::new(22.0, 28.0, -650.0),
                210.0,
                64.0,
                34.0,
                420.0,
                720.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 16.5, -16.0), 14.5, 240.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-28.0, 7.0, -40.0), 12.5, 175.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(28.0, 7.0, -40.0), 12.5, 175.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 23.0, 22.0), 14.5, 220.0),
                    (SubsystemKind::SensorArray, Vec3::new(0.0, 14.0, -76.0), 12.5, 160.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 68.0), 16.5, 220.0),
                ],
            ),
            StarfighterMission::UnknownRegionsVanguard => (
                "TRUE SITH CENTURION DREADNOUGHT",
                ShipIff::Hostile,
                Vec3::new(-18.0, 34.0, -700.0),
                258.0,
                76.0,
                40.0,
                560.0,
                920.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 19.0, -28.0), 15.5, 270.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-33.0, 8.0, -48.0), 13.5, 200.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(33.0, 8.0, -48.0), 13.5, 200.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 27.5, 26.0), 16.0, 260.0),
                    (SubsystemKind::HangarDeck, Vec3::new(0.0, -10.0, -16.0), 15.0, 210.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 84.0), 18.0, 250.0),
                ],
            ),
            StarfighterMission::DxunMandalorianRaid => (
                "KANDOSII MANDALORIAN DREADNOUGHT",
                ShipIff::Hostile,
                Vec3::new(-24.0, 30.0, -680.0),
                238.0,
                82.0,
                44.0,
                520.0,
                880.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 20.0, -22.0), 15.0, 250.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-34.0, 10.0, -30.0), 13.5, 195.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(30.0, 10.0, -30.0), 13.5, 195.0),
                    (SubsystemKind::BridgeTower, Vec3::new(18.0, 44.0, 36.0), 16.0, 255.0),
                    (SubsystemKind::HangarDeck, Vec3::new(-10.0, -8.0, -8.0), 14.5, 205.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 96.0), 18.5, 240.0),
                ],
            ),
            StarfighterMission::NalHuttaYachtHeist => (
                "CHELANDION HUTT HEAVY CRUISER",
                ShipIff::Hostile,
                Vec3::new(28.0, 22.0, -630.0),
                172.0,
                66.0,
                36.0,
                410.0,
                680.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 18.0, -14.0), 14.0, 220.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-24.0, 12.0, -22.0), 12.5, 175.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(24.0, 12.0, -22.0), 12.5, 175.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 26.0, 18.0), 14.5, 210.0),
                    (SubsystemKind::SensorArray, Vec3::new(0.0, 14.0, -54.0), 12.5, 165.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 70.0), 16.0, 200.0),
                ],
            ),
            StarfighterMission::ExchangeShadowFleet => (
                "G0-T0'S VISION STEALTH YACHT",
                ShipIff::Hostile,
                Vec3::new(-28.0, 26.0, -610.0),
                148.0,
                72.0,
                26.0,
                460.0,
                620.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 14.0, -10.0), 13.5, 230.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-22.0, 8.0, -22.0), 12.0, 170.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(22.0, 8.0, -22.0), 12.0, 170.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 16.0, 8.0), 13.5, 200.0),
                    (SubsystemKind::SensorArray, Vec3::new(0.0, 10.0, -44.0), 12.0, 165.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 56.0), 14.5, 190.0),
                ],
            ),
            StarfighterMission::RepublicConvoyEscort | StarfighterMission::TelosExchangeAmbush => (
                "REPUBLIC SWIFTSURE BATTLESHIP",
                ShipIff::Friendly,
                Vec3::new(34.0, 28.0, -660.0),
                228.0,
                84.0,
                40.0,
                540.0,
                860.0,
                vec![
                    (SubsystemKind::ShieldGenerator, Vec3::new(0.0, 22.0, 6.0), 15.0, 250.0),
                    (SubsystemKind::PortTurbolaser, Vec3::new(-26.0, 14.0, -52.0), 13.5, 185.0),
                    (SubsystemKind::StarboardTurbolaser, Vec3::new(26.0, 14.0, -52.0), 13.5, 185.0),
                    (SubsystemKind::BridgeTower, Vec3::new(0.0, 36.0, 48.0), 16.0, 240.0),
                    (SubsystemKind::HangarDeck, Vec3::new(0.0, -10.0, -12.0), 15.0, 200.0),
                    (SubsystemKind::IonEngines, Vec3::new(0.0, 0.0, 96.0), 18.0, 230.0),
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
        CapitalWarship {
            name,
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
                pos: Vec3::new(-68.0, 14.0, -355.0),
                vel: Vec3::new(10.0, 0.0, -24.0),
                orient: Quat::from_rotation_y(-0.32),
                collision_radius: 26.0,
                hull: 1650.0,
                max_hull: 1650.0,
                shield: 420.0,
                max_shield: 420.0,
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
                pos: Vec3::new(82.0, -10.0, -420.0),
                vel: Vec3::new(-8.0, 2.0, -24.0),
                orient: Quat::from_rotation_y(0.28),
                collision_radius: 23.0,
                hull: 1450.0,
                max_hull: 1450.0,
                shield: 380.0,
                max_shield: 380.0,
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
        let hostile_count = if mission == StarfighterMission::OnderonBlockade {
            10
        } else {
            mission.enemy_count()
        };
        let mut out = Vec::with_capacity(hostile_count + 6);
        for i in 0..hostile_count {
            let a = (i as f32 / hostile_count as f32) * TAU;
            let ring_r = 95.0 + (i % 4) as f32 * 48.0;
            let z = -235.0 - (i as f32) * 24.0;
            // Exactly ONE Named ACE Pilot per sortie (`i == 0`); everyone else is an authentic faction vessel!
            let is_named_ace = i == 0;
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
            let (callsign, max_hp, max_sh) = match (mission, class, is_named_ace) {
                (StarfighterMission::OnderonBlockade, EnemyClass::HeavyGunship, _) => ("ONDERON GUNSHIP", 145.0, 72.0),
                (StarfighterMission::OnderonBlockade, _, true) => ("CAPT. TARKAN VEX [ACE]", 175.0, 95.0),
                (StarfighterMission::OnderonBlockade, _, false) => ("ONDERON STINGER", 74.0, 28.0),
                (StarfighterMission::DxunMandalorianRaid, _, true) => ("MANDALORE'S VANGUARD [ACE]", 210.0, 115.0),
                (StarfighterMission::DxunMandalorianRaid, EnemyClass::MandoBasilisk, false) => ("BASILISK WAR DROID", 132.0, 62.0),
                (StarfighterMission::DxunMandalorianRaid, _, false) => ("MANDO DAVAAB FIGHTER", 86.0, 38.0),
                (StarfighterMission::NalHuttaYachtHeist, _, true) => ("VOGGA'S ENFORCER [ACE]", 185.0, 102.0),
                (StarfighterMission::NalHuttaYachtHeist, EnemyClass::HeavyGunship, false) => ("CARTEL ASSAULT GUNSHIP", 150.0, 78.0),
                (StarfighterMission::NalHuttaYachtHeist, _, false) => ("HUTT CARTEL FIGHTER", 78.0, 34.0),
                (StarfighterMission::ExchangeShadowFleet, _, true) => ("TWIN SUNS PRIME [ACE]", 192.0, 108.0),
                (StarfighterMission::ExchangeShadowFleet, EnemyClass::HeavyGunship, false) => ("EXCHANGE GUNBOAT", 154.0, 82.0),
                (StarfighterMission::ExchangeShadowFleet, _, false) => ("EXCHANGE ENFORCER", 82.0, 36.0),
                (StarfighterMission::TelosExchangeAmbush, _, true) => ("KRAAL VEX [EXCHANGE ACE]", 185.0, 102.0),
                (StarfighterMission::TelosExchangeAmbush, EnemyClass::HeavyGunship, false) => ("EXCHANGE ESCORT GUNBOAT", 142.0, 74.0),
                (StarfighterMission::TelosExchangeAmbush, _, false) => ("EXCHANGE ESCORT FIGHTER", 78.0, 34.0),
                (StarfighterMission::RepublicConvoyEscort, _, true) => ("DARTH VEXIS [ACE]", 195.0, 110.0),
                (StarfighterMission::PeragusDebris, _, true) => ("CMDR. KESTREL [ACE]", 165.0, 80.0),
                (StarfighterMission::NarShaddaaConvoy, _, true) => ("RED KRAYT [ACE]", 175.0, 92.0),
                (StarfighterMission::NarShaddaaConvoy, EnemyClass::HuttFighter, false) => ("HUTT CARTEL ESCORT", 76.0, 32.0),
                (StarfighterMission::NarShaddaaConvoy, EnemyClass::ExchangeFighter, false) => ("EXCHANGE ENFORCER", 78.0, 34.0),
                (StarfighterMission::UnknownRegionsVanguard, _, true) => ("LORD MALAKOR [ACE]", 205.0, 118.0),
                (_, EnemyClass::HeavyGunship, _) => ("SITH ASSAULT GUNSHIP", 155.0, 85.0),
                _ => ("SITH INTERCEPTOR", 70.0, 25.0),
            };
            let pos = if mission == StarfighterMission::OnderonBlockade {
                // Onderonian fighters deploy cleanly in twin attack wedges swooping in toward the Ebon Hawk!
                let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                let row = (i / 2) as f32;
                Vec3::new(
                    side * (58.0 + row * 34.0),
                    16.0 + ((i % 3) as f32 - 1.0) * 22.0,
                    -255.0 - row * 48.0,
                )
            } else {
                Vec3::new(a.cos() * ring_r, a.sin() * 44.0 + 10.0, z)
            };
            let vel = if mission == StarfighterMission::OnderonBlockade {
                Vec3::new(-pos.x * 0.14, -pos.y * 0.08, 86.0)
            } else {
                Vec3::new(-a.sin() * 68.0, 0.0, 42.0)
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
                fire_cd: 1.4 + (i % 5) as f32 * 0.42,
                missile_cd: if is_named_ace { 4.8 } else { 7.5 + (i % 4) as f32 * 2.4 },
                phase: a,
                behavior: if is_named_ace { AiBehavior::AceLeadPursuit } else { AiBehavior::Intercept },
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
                ("JEHAVEY'IR ASSAULT-1", EnemyClass::MandoJehaveyir, ShipIff::Hostile, Vec3::new(-185.0, 28.0, -490.0), Vec3::new(14.0, 0.0, 12.0), 310.0, 155.0),
                ("JEHAVEY'IR ASSAULT-2", EnemyClass::MandoJehaveyir, ShipIff::Hostile, Vec3::new(192.0, -18.0, -510.0), Vec3::new(-14.0, 0.0, 12.0), 310.0, 155.0),
            ],
            StarfighterMission::NalHuttaYachtHeist => vec![
                ("MINSTREL GILDED YACHT", EnemyClass::HuttYacht, ShipIff::Hostile, Vec3::new(-95.0, 24.0, -430.0), Vec3::new(18.0, 2.0, -18.0), 290.0, 165.0),
                ("NAL HUTTA BARGE-2", EnemyClass::HuttYacht, ShipIff::Neutral, Vec3::new(148.0, -12.0, -470.0), Vec3::new(-16.0, 1.0, -18.0), 260.0, 140.0),
                ("SPICE LETHISK RUNNER", EnemyClass::LethiskFreighter, ShipIff::Neutral, Vec3::new(-175.0, -16.0, -340.0), Vec3::new(16.0, 0.0, -22.0), 175.0, 80.0),
            ],
            StarfighterMission::ExchangeShadowFleet => vec![
                ("SHADOW YACHT ESCORT", EnemyClass::ExchangeYacht, ShipIff::Hostile, Vec3::new(168.0, 18.0, -480.0), Vec3::new(-16.0, 0.0, 10.0), 320.0, 175.0),
                ("EXCHANGE LETHISK-1", EnemyClass::LethiskFreighter, ShipIff::Hostile, Vec3::new(-148.0, -12.0, -390.0), Vec3::new(18.0, 0.0, 14.0), 195.0, 90.0),
                ("SMUGGLER DYNAMIC", EnemyClass::DynamicFreighter, ShipIff::Neutral, Vec3::new(124.0, -22.0, -330.0), Vec3::new(-18.0, 1.0, -20.0), 145.0, 70.0),
            ],
            StarfighterMission::RepublicConvoyEscort => vec![
                ("REPUBLIC FORAY ESCORT", EnemyClass::ForayBlockadeRunner, ShipIff::Friendly, Vec3::new(-142.0, 22.0, -460.0), Vec3::new(12.0, 0.0, -14.0), 290.0, 150.0),
                ("CZERKA CLASS-VI CONVOY", EnemyClass::BulkCargoHauler, ShipIff::Friendly, Vec3::new(-84.0, -12.0, -370.0), Vec3::new(8.0, 0.0, -18.0), 240.0, 110.0),
                ("TIBANNA-IX TANKER", EnemyClass::TibannaTanker, ShipIff::Friendly, Vec3::new(92.0, -8.0, -395.0), Vec3::new(-8.0, 0.0, -18.0), 230.0, 105.0),
                ("HOLONET COMMS RELAY", EnemyClass::HoloNetCommsShip, ShipIff::Friendly, Vec3::new(148.0, 18.0, -430.0), Vec3::new(-10.0, 0.0, -16.0), 190.0, 95.0),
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
                ("REPUBLIC FORAY-1", EnemyClass::ForayBlockadeRunner, ShipIff::Friendly, Vec3::new(-168.0, 32.0, -515.0), Vec3::new(14.0, 0.0, -10.0), 260.0, 140.0),
                ("TALIA FORAY-2", EnemyClass::ForayBlockadeRunner, ShipIff::Friendly, Vec3::new(186.0, -14.0, -535.0), Vec3::new(-14.0, 0.0, -10.0), 260.0, 140.0),
                ("TALIA INEXPUGNABLE", EnemyClass::InexpugnableCarrier, ShipIff::Friendly, Vec3::new(-285.0, 74.0, -680.0), Vec3::new(10.0, 0.0, -6.0), 520.0, 260.0),
                // Sweeping curved Iziz Orbital Customs Approach Queue (10 distinct 3951 BBY traffic vessels!)
                ("CZERKA CLASS-VI HAULER", EnemyClass::BulkCargoHauler, ShipIff::Neutral, Vec3::new(-218.0, 14.0, -242.0), Vec3::new(18.0, 1.5, -24.0), 220.0, 95.0),
                ("HOLONET RELAY-04", EnemyClass::HoloNetCommsShip, ShipIff::Friendly, Vec3::new(-165.0, 24.0, -308.0), Vec3::new(19.0, 1.2, -25.0), 170.0, 90.0),
                ("CORELLIAN DYNAMIC TRADER", EnemyClass::DynamicFreighter, ShipIff::Neutral, Vec3::new(-118.0, 18.0, -366.0), Vec3::new(20.0, 1.5, -26.0), 145.0, 70.0),
                ("LETHISK ARMED FREIGHTER", EnemyClass::LethiskFreighter, ShipIff::Neutral, Vec3::new(-74.0, 22.0, -424.0), Vec3::new(19.0, 1.4, -26.0), 175.0, 80.0),
                ("IZIZ MINISTRY SHUTTLE", EnemyClass::MinisterLiner, ShipIff::Friendly, Vec3::new(-32.0, 25.0, -482.0), Vec3::new(16.0, 1.0, -25.0), 155.0, 85.0),
                ("KT-400 DROID CARRIER", EnemyClass::Kt400Carrier, ShipIff::Neutral, Vec3::new(218.0, -14.0, -255.0), Vec3::new(-18.0, 2.0, -24.0), 230.0, 105.0),
                ("TIBANNA-IX FUEL TANKER", EnemyClass::TibannaTanker, ShipIff::Neutral, Vec3::new(172.0, -6.0, -322.0), Vec3::new(-19.0, 1.8, -25.0), 210.0, 85.0),
                ("HOLONET TELEMETRY-09", EnemyClass::HoloNetCommsShip, ShipIff::Neutral, Vec3::new(124.0, 5.0, -388.0), Vec3::new(-18.0, 1.6, -26.0), 170.0, 90.0),
                ("DUROS SPICE LETHISK", EnemyClass::LethiskFreighter, ShipIff::Neutral, Vec3::new(78.0, 12.0, -448.0), Vec3::new(-16.0, 1.5, -25.0), 175.0, 80.0),
                ("RIM MINISTRY SHUTTLE", EnemyClass::MinisterLiner, ShipIff::Neutral, Vec3::new(38.0, 18.0, -504.0), Vec3::new(-12.0, 1.2, -24.0), 155.0, 80.0),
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
        vec![
            SpaceCloud { pos: Vec3::new(-155.0, 38.0, -290.0), radius: 74.0, color: col, has_lightning: lightning, seed: 1.1 },
            SpaceCloud { pos: Vec3::new(172.0, -28.0, -410.0), radius: 82.0, color: col, has_lightning: lightning, seed: 2.7 },
            SpaceCloud { pos: Vec3::new(-95.0, -48.0, -520.0), radius: 68.0, color: col, has_lightning: lightning, seed: 4.3 },
            SpaceCloud { pos: Vec3::new(118.0, 62.0, -180.0), radius: 64.0, color: col, has_lightning: lightning, seed: 6.1 },
        ]
    }

    fn spawn_asteroids(mission: StarfighterMission, capital: &CapitalWarship) -> Vec<(Vec3, f32, f32)> {
        let count = match mission {
            StarfighterMission::TelosExchangeAmbush => 54,
            StarfighterMission::PeragusDebris => 42,
            _ => 26,
        };
        let mut out: Vec<(Vec3, f32, f32)> = Vec::with_capacity(count);
        for i in 0..count {
            let fi = i as f32;
            let ax = (fi * 73.1).sin() * 340.0;
            let ay = (fi * 41.7).cos() * 145.0;
            let az = -75.0 - fi * 22.0;
            let rad = 5.0 + (i % 5) as f32 * 3.2;
            let pos = Vec3::new(ax, ay, az);
            // Keep initial spawn corridor clear
            if ax.abs() < 42.0 && ay.abs() < 32.0 && az > -210.0 {
                continue;
            }
            // Never spawn an asteroid intersecting or grazing the Capital Warship hull!
            if capital.closest_hull_collision(pos, rad + 36.0).is_some() {
                continue;
            }
            // Never spawn overlapping asteroids!
            if out.iter().any(|&(op, orad, _)| op.distance(pos) < rad + orad + 12.0) {
                continue;
            }
            out.push((pos, rad, fi * 0.63));
        }
        out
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
            if self.live_audio {
                play_space_sfx("mgs_pwrup", 108);
            }
            self.say(
                "ATTON",
                "FORCE BATTLE PRECOGNITION ENGAGED -- TIME DILATION ACTIVE!",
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
        if self.live_audio {
            play_space_sfx("mgs_shift_04", 110);
        }
        let msg = if broke > 0 {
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

    /// True once all intact cargo frigates (>= 1) are disarmed AND all hostile escort fighters are
    /// eliminated so the Exile can board *"Iron Ledger"* unimpeded!
    pub fn can_trigger_undivided_board(&self) -> bool {
        if !self.is_telos_ambush() || self.phase != CombatPhase::Active {
            return false;
        }
        self.intact_frigates_count() >= 1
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
                self.score += 2000;
                self.bounty_awarded = 0;
                self.say(
                    "ATTON",
                    "FIGHTERS ARE RUNNING -- DOCKING CLAMPS LOCKED ON IRON LEDGER! AIRLOCK PRESSURIZING... PREPARE FOR FORCE-SIGHT TRIBUNAL!",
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
        let prev_keys = self.prev_keys.clone();
        let prev_rmb = self.prev_rmb;
        if live_audio {
            stop_all_space_loops();
        }
        *self = Self::new_with_loadout(mission, loadout, seg, live_audio);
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
                (e.pos, e.vel, e.callsign, hp_frac, e.shield / e.max_shield.max(1.0))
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
                    ttl: 6.8,
                    age: 0.0,
                    from_player: true,
                    from_neutral: false,
                    kind: OrdnanceKind::Concussion,
                    target,
                    target_player: false,
                    decoyed: false,
                    was_close_threat: false,
                    speed: 435.0,
                    max_turn_accel: 540.0, // Agile Ace Combat dogfight seeker (~71 deg/s turn authority!)
                    damage: 98.0,
                    splash_radius: 17.0,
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
                    ttl: 9.0,
                    age: 0.0,
                    from_player: true,
                    from_neutral: false,
                    kind: OrdnanceKind::ProtonTorpedo,
                    target,
                    target_player: false,
                    decoyed: false,
                    was_close_threat: false,
                    speed: 370.0,
                    max_turn_accel: 360.0, // Heavy guided torpedo (~55 deg/s turn authority + huge blast!)
                    damage: 245.0,
                    splash_radius: 38.0,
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
                    ttl: 9.0,
                    age: 0.0,
                    from_player: true,
                    from_neutral: false,
                    kind: OrdnanceKind::Qaam,
                    target,
                    target_player: false,
                    decoyed: false,
                    was_close_threat: false,
                    speed: 485.0,
                    max_turn_accel: 1250.0, // Extreme AC8 QAAM high-G loop-back agility (~148 deg/s)!
                    damage: 140.0,
                    splash_radius: 20.0,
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
                    ttl: 5.2,
                    age: 0.0,
                    from_player: true,
                    from_neutral: false,
                    kind: OrdnanceKind::IonPulse,
                    target,
                    target_player: false,
                    decoyed: false,
                    was_close_threat: false,
                    speed: 560.0,
                    max_turn_accel: 640.0,
                    damage: 195.0,
                    splash_radius: 34.0,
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
        }
        if just_pressed(KeyCode::KeyB) {
            let _ = self.rebalance_shields();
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
        if self.shield_regen_delay <= 0.0 {
            let regen = (5.5 + (self.loadout.shield_tier as f32) * 1.8) * 0.55;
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
                // Hold H + Mouse for smooth TrackIR-style full-cabin freelook (look left up to +88° at co-pilot seat!)
                look_target.x = (-self.cursor_ndc.0 * 1.50).clamp(-1.05, 1.54);
                look_target.y = (-self.cursor_ndc.1 * 0.62).clamp(-0.42, 0.56);
            } else if keys.contains(&KeyCode::BracketLeft) || keys.contains(&KeyCode::Numpad4) {
                look_target = glam::Vec2::new(1.12, -0.06); // Glance LEFT right onto rendered left co-pilot seat & port console!
            } else if keys.contains(&KeyCode::BracketRight) || keys.contains(&KeyCode::Numpad6) {
                look_target = glam::Vec2::new(-0.72, -0.08); // Glance RIGHT onto 3D Planet+Moon System Map & starboard wing!
            } else if keys.contains(&KeyCode::Backslash) || keys.contains(&KeyCode::Numpad8) {
                look_target = glam::Vec2::new(0.0, 0.48); // Glance UP at overhead Corellian toggle switches!
            } else if keys.contains(&KeyCode::Numpad2) {
                look_target = glam::Vec2::new(0.0, -0.34); // Glance DOWN at hands on yoke & center pedestal!
            } else if pad.active && (pad.turret_x.abs() > 0.05 || pad.turret_y.abs() > 0.05) {
                // Gamepad Right Stick looks smoothly around the 2-seat flight deck!
                look_target.x = (-pad.turret_x * 1.42).clamp(-1.02, 1.50);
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

        // Soft operational theater boundary (1,150 m sphere around battle center `(0,0,-420)`)
        let theater_center = Vec3::new(0.0, 0.0, -420.0);
        let rel_center = self.player_pos - theater_center;
        if rel_center.length() > 1120.0 {
            self.player_pos = theater_center + rel_center.normalize() * 1120.0;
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

        // Tactical Cloud Cover check (Ace Combat 8 "Cloudy" sensor occlusion!)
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
        let force_lock_mult = if self.reflex_timer > 0.0 { 1.65 } else { 1.0 };
        let cone_cos = (0.76 - (self.loadout.avionics_tier.min(3) as f32) * 0.03).max(0.66);

        if let Some(tid) = self.locked_target
            && let Some((tpos, tvel, _, _, _)) = self.target_pos_vel(tid)
        {
            let to_t = tpos - self.player_pos;
            let dist = to_t.length();
            let dir = to_t.normalize_or_zero();
            let dot = dir.dot(fwd);
            let target_masked = self.is_in_any_cloud(tpos) && dist > 110.0;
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
                speed: 425.0,
                max_turn_accel: 580.0, // Agile quad-lock micro-concussion seekers (~78 deg/s)!
                damage: 82.0,
                splash_radius: 15.0,
                trail: Vec::with_capacity(28),
            });
            if self.live_audio {
                play_space_sfx("as_ot_shipatk_01", 92);
            }
        }

        // --- 6. Update Allied Wingmen, Enemy Fighters, Capital Warship & Telos Supply Frigates ---
        self.step_wingmen(dt);
        self.step_enemies_and_capital(enemy_dt);
        if self.is_telos_ambush() {
            self.step_telos_ambush(dt, enemy_dt);
        }

        // --- 6.5. Full 3D Physical Collision Detection & Response (Ship â†” Warship / Asteroids / Ships!) ---
        self.step_collisions();

        // --- 7. Step Bolts, Proportional-Navigation Missiles, Flares, Debris & Explosions ---
        self.step_projectiles_and_debris(dt, enemy_dt);

        // --- 8. Audio Loop Sync & Victory / Retreat Transition into Debrief ---
        self.incoming_missile_alert = self
            .missiles
            .iter()
            .any(|m| !m.from_player && m.target_player && !m.decoyed);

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
        let mission_cleared = if self.is_telos_ambush() {
            // Telos Asteroid Belt TSF Ambush resolves through its 4 dedicated tactical paths inside `step_telos_ambush`.
            false
        } else if matches!(
            self.mission,
            StarfighterMission::OnderonBlockade | StarfighterMission::RepublicConvoyEscort
        ) {
            // Onderon Blockade & Republic Convoy Escort: neutralize all hostile raiders (or reach Dxun escape corridor!)
            all_hostile_fighters_down || escaped_now
        } else {
            all_hostile_fighters_down && self.capital.destroyed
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
                // Combine G-force head inertia with smooth player freelook (looking left reveals left co-pilot seat!)
                let fl_yaw = self.cockpit_freelook.x;
                let fl_pitch = self.cockpit_freelook.y;
                // Natural subtle neck-pivot lean when glancing left/right across the wide 2-seat Corellian cabin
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
                self.cam_pos = cockpit_xf.transform_point3(self.cockpit_head_off + neck_off) + shake * 0.14;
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
        let firing_now = lmb || keys.contains(&KeyCode::KeyG);
        if firing_now {
            self.trigger_onderon_chaos();
        }
        let cool_rate = if self.turret_overheated { 36.0 } else if firing_now { 8.0 } else { 32.0 };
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
                self.turret_heat = (self.turret_heat + 2.6).min(100.0);
                if self.turret_heat >= 99.5 {
                    self.turret_overheated = true;
                }
                let converge_pt = self.player_pos + fwd * 360.0;
                let fwd_dmg = 24.0 + (self.loadout.turret_tier as f32) * 3.0;
                for sx in [-4.8f32, 4.8] {
                    let origin = self.player_pos + right * sx + fwd * 3.8 - up * 0.15;
                    let dir = (converge_pt - origin).normalize_or_zero();
                    self.bolts.push(SpaceBolt {
                        pos: origin,
                        vel: dir * (BOLT_SPEED_PLAYER * 1.08) + self.player_vel * 0.20,
                        ttl: 1.65,
                        from_player: true,
                        from_wingman: false,
                        from_neutral: false,
                        damage: fwd_dmg,
                        color: [1.0, 0.78, 0.22], // Iconic Ebon Hawk heavy gold-amber forward wing lasers!
                        length: 6.0,
                    });
                    self.shots_fired += 1;
                }
                fired_any_blaster = true;
            }

            // 2. Bao-Dur's Dorsal Swiveling Auto-Locking Blaster Turret (upper/forward hemisphere fire-support)
            if self.dorsal_turret.fire_cd <= 0.0 && dorsal_local.y > -0.28 {
                self.dorsal_turret.fire_cd = fire_cd * 1.32;
                self.dorsal_turret.recoil = 1.0;
                self.dorsal_turret.muzzle_flash = 1.0;
                self.dorsal_turret.alt_barrel = !self.dorsal_turret.alt_barrel;
                self.turret_heat = (self.turret_heat + 2.8).min(100.0);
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
                let sp_a = (self.elapsed * 29.3 + self.shots_fired as f32 * 1.7).sin() * 0.016;
                let sp_b = (self.elapsed * 23.1 + self.shots_fired as f32 * 2.3).cos() * 0.016;
                let bolt_dir = (base_dir + tright * sp_a + up * sp_b).normalize_or_zero();
                self.bolts.push(SpaceBolt {
                    pos: muzzle,
                    vel: bolt_dir * BOLT_SPEED_PLAYER + self.player_vel * 0.25,
                    ttl: 1.65,
                    from_player: true,
                    from_wingman: false,
                    from_neutral: false,
                    damage: 11.0 + (self.loadout.turret_tier as f32) * 2.0,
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
                self.ventral_turret.fire_cd = fire_cd * 1.40;
                self.ventral_turret.recoil = 1.0;
                self.ventral_turret.muzzle_flash = 1.0;
                self.ventral_turret.alt_barrel = !self.ventral_turret.alt_barrel;
                self.turret_heat = (self.turret_heat + 2.4).min(100.0);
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
                let sp_a = (self.elapsed * 31.7 + self.shots_fired as f32 * 2.1).cos() * 0.018;
                let sp_b = (self.elapsed * 19.9 + self.shots_fired as f32 * 1.3).sin() * 0.018;
                let bolt_dir = (base_dir + tright * sp_a + up * sp_b).normalize_or_zero();
                self.bolts.push(SpaceBolt {
                    pos: muzzle,
                    vel: bolt_dir * BOLT_SPEED_PLAYER + self.player_vel * 0.25,
                    ttl: 1.65,
                    from_player: true,
                    from_wingman: false,
                    from_neutral: false,
                    damage: 10.0 + (self.loadout.turret_tier as f32) * 1.8,
                    color: [0.32, 0.96, 0.84],
                    length: 4.6,
                });
                self.shots_fired += 1;
                fired_any_blaster = true;
            }

            if fired_any_blaster {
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

        // 3. Player Ebon Hawk â†” Enemy Fighters, Gunships & Orbital Freighters (solid mid-air ramming!)
        for ei in 0..self.enemies.len() {
            if !self.enemies[ei].alive {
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
            if e.is_named_ace {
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
                } else if e.behavior_timer <= 0.0 {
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
            } else if e.behavior_timer <= 0.0 {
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
                    (e.pos - Vec3::new(0.0, 0.0, -380.0)).normalize_or_zero()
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

            // Hostile fighter firing (degraded when player hides inside a tactical space cloud!)
            let to_p = (ppos - e.pos).normalize_or_zero();
            if e.fire_cd <= 0.0 && dist < 360.0 && to_p.dot(vdir) > 0.65 {
                e.fire_cd = match e.class {
                    EnemyClass::SithAce => 1.35,
                    EnemyClass::HeavyGunship => 1.15,
                    EnemyClass::SithInterceptor => 1.95,
                    _ => 2.0,
                } * if p_in_cloud { 2.4 } else { 1.0 };
                let jitter = if p_in_cloud { 0.24 } else { 0.045 };
                let aim = (to_p
                    + Vec3::new(
                        (e.phase * 13.7).sin() * jitter,
                        (e.phase * 9.3).cos() * jitter,
                        0.0,
                    ))
                    .normalize_or_zero();
                new_bolts.push(SpaceBolt {
                    pos: e.pos + aim * 5.2,
                    vel: aim * BOLT_SPEED_ENEMY,
                    ttl: 2.5,
                    from_player: false,
                    from_wingman: false,
                    from_neutral: false,
                    damage: if e.class == EnemyClass::HeavyGunship { 11.0 } else { 7.5 },
                    color: [1.0, 0.16, 0.20],
                    length: 4.5,
                });
                play_sith_fire = true;
                trigger_chaos_now = true;
            }

            // Ace / Gunship Enemy Homing Missiles (Realistic seeker G-limit so hard pitch/High-G breaks evade them!)
            if !p_in_cloud
                && (e.is_named_ace || matches!(e.class, EnemyClass::SithAce | EnemyClass::HeavyGunship | EnemyClass::MandoBasilisk))
                && e.missile_cd <= 0.0
                && dist > 110.0
                && dist < 440.0
                && to_p.dot(vdir) > 0.72
            {
                e.missile_cd = if e.class == EnemyClass::SithAce { 9.5 } else { 12.0 };
                new_missiles.push(GuidedMissile {
                    pos: e.pos + vdir * 5.0,
                    vel: vdir * 165.0,
                    ttl: 6.2,
                    age: 0.0,
                    from_player: false,
                    from_neutral: false,
                    kind: OrdnanceKind::Concussion,
                    target: None,
                    target_player: true,
                    decoyed: false,
                    was_close_threat: false,
                    speed: 230.0,
                    max_turn_accel: 23.0,
                    damage: 24.0,
                    splash_radius: 12.0,
                    trail: Vec::with_capacity(24),
                });
                trigger_chaos_now = true;
            }
        }

        // Capital Warship turbolaser broadsides & missile batteries
        if !self.capital.destroyed {
            if self.capital.shield_gen_alive() && self.capital.shield < self.capital.max_shield {
                self.capital.shield = (self.capital.shield + 4.5 * dt).min(self.capital.max_shield);
            }
            let cap_hostile_to_player = self.capital.iff == ShipIff::Hostile || self.capital.attacked_by_player;
            let cap_in_chaos = self.capital.iff == ShipIff::Neutral && chaos_active;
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
                    if cap_hostile_to_player && dist < 520.0 {
                        let sensor_pen = if sensors_alive { 1.0 } else { 1.65 };
                        sub.fire_cd = (if p_in_cloud { 3.4 } else { 1.75 }) * sensor_pen;
                        let lead = ppos + pvel * (dist / 245.0).min(0.9);
                        let dir = (lead - wp).normalize_or_zero();
                        new_bolts.push(SpaceBolt {
                            pos: wp + dir * 10.0,
                            vel: dir * 245.0,
                            ttl: 2.8,
                            from_player: false,
                            from_wingman: false,
                            from_neutral: false,
                            damage: 13.0,
                            color: [1.0, 0.24, 0.14],
                            length: 7.2,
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
                    && kind == SubsystemKind::BridgeTower
                    && sub.missile_cd <= 0.0
                    && dist < 560.0
                    && dist > 130.0
                {
                    sub.missile_cd = 13.5;
                    let dir = (ppos - wp).normalize_or_zero();
                    new_missiles.push(GuidedMissile {
                        pos: wp + Vec3::Y * 8.0,
                        vel: dir * 155.0,
                        ttl: 6.8,
                        age: 0.0,
                        from_player: false,
                        from_neutral: false,
                        kind: OrdnanceKind::Concussion,
                        target: None,
                        target_player: true,
                        decoyed: false,
                        was_close_threat: false,
                        speed: 220.0,
                        max_turn_accel: 21.0,
                        damage: 26.0,
                        splash_radius: 14.0,
                        trail: Vec::with_capacity(24),
                    });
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
                // Slow convoy weave through the Telos asteroid lane
                let lane_center = Vec3::new(if fi == 0 { -68.0 } else { 82.0 }, if fi == 0 { 14.0 } else { -10.0 }, -410.0);
                let rel = f.pos - lane_center;
                let tang = Vec3::new(-rel.z, 0.0, rel.x).normalize_or_zero();
                let rad_pull = if rel.length() > 140.0 { -rel.normalize_or_zero() * 0.65 } else { Vec3::ZERO };
                ((tang + rad_pull).normalize_or_zero(), 26.0)
            };
            f.vel = f.vel.lerp(desired_dir * base_spd, (1.1 * enemy_dt).min(1.0));
            f.pos += f.vel * enemy_dt;
            let vdir = f.vel.normalize_or_zero();
            if vdir.length_squared() > 0.01 {
                f.orient = smooth_orient_along(f.orient, vdir, 0.0, 1.4, enemy_dt);
            }

            if f.fleeing && f.pos.distance(Vec3::new(0.0, 0.0, -380.0)) > 960.0 {
                f.escaped = true;
                continue;
            }
            if self.ambush_phase == AmbushPhase::EscortToTelos
                && f.disarmed
                && f.pos.distance(arrest_pos) < 155.0
            {
                f.escorted_safe = true;
            }

            // Active Defense Turrets & Missile Launchers on armed supply frigates!
            if !f.disarmed && !f.fleeing {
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
                            if hp.fire_cd <= 0.0 && dist < 440.0 {
                                hp.fire_cd = if p_in_cloud { 2.8 } else { 1.35 };
                                let lead = ppos + pvel * (dist / 235.0).min(0.8);
                                let dir = (lead - wp).normalize_or_zero();
                                new_bolts.push(SpaceBolt {
                                    pos: wp + dir * 4.5,
                                    vel: dir * 235.0,
                                    ttl: 2.5,
                                    from_player: false,
                                    from_wingman: false,
                                    from_neutral: false,
                                    damage: 9.5,
                                    color: [1.0, 0.28, 0.16],
                                    length: 5.8,
                                });
                            }
                        }
                        HardpointKind::MissileLauncher => {
                            hp.missile_cd -= enemy_dt;
                            if !p_in_cloud && hp.missile_cd <= 0.0 && dist > 115.0 && dist < 520.0 {
                                hp.missile_cd = 11.5;
                                let dir = (ppos - wp).normalize_or_zero();
                                new_missiles.push(GuidedMissile {
                                    pos: wp + Vec3::Y * 4.0 + dir * 5.0,
                                    vel: dir * 155.0,
                                    ttl: 6.4,
                                    age: 0.0,
                                    from_player: false,
                                    from_neutral: false,
                                    kind: OrdnanceKind::Concussion,
                                    target: None,
                                    target_player: true,
                                    decoyed: false,
                                    was_close_threat: false,
                                    speed: 222.0,
                                    max_turn_accel: 22.0,
                                    damage: 22.0,
                                    splash_radius: 12.0,
                                    trail: Vec::with_capacity(24),
                                });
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

        // 4. Unimpeded Boarding Docking Lock Ring beside lead intact disarmed frigate ("IRON LEDGER"!)
        // Active in BOTH Engage & EscortToTelos as soon as all escort fighters & Scuttle Wing are eliminated!
        if self.can_trigger_undivided_board() {
            if let Some(lead_pos) = self
                .supply_frigates
                .iter()
                .find(|f| !f.destroyed && !f.escaped && f.disarmed)
                .map(|f| f.pos)
            {
                let d_dock = self.player_pos.distance(lead_pos);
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
            // Don't prematurely end in TSF Escort while the Exile is actively locking boarding clamps onto Iron Ledger!
            if self.boarding_lock_progress <= 0.02 {
                self.escort_progress = (self.escort_progress + dt * rate).min(1.0);
                if (self.escort_progress >= 1.0 || any_reached) && self.alive_hostile_fighters_count() == 0 {
                    self.finish_telos_ambush(AmbushResolution::StandardTsfEscort);
                }
            }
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
        self.shake_trauma = (self.shake_trauma + (dmg / 32.0).clamp(0.18, 0.72)).min(1.0);
        self.trigger_rumble(0.75, 0.85, 190);
        let abs = self.shield_quads[qi].min(dmg);
        self.shield_quads[qi] -= abs;
        self.sync_aggregate_shield();
        self.hull = (self.hull - (dmg - abs)).max(0.0);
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
                }
            } else {
                // Destroying GREEN hostile fighters yields clean salvage loot & credits — ZERO alignment shift!
                self.kills_fighters += 1;
                if is_debris {
                    self.kills_debris += 1;
                }
                if is_named_ace {
                    self.ace_killed = true;
                    let ace_cr = 450u32;
                    self.loot_credits = self.loot_credits.saturating_add(ace_cr);
                    self.loadout.credits = self.loadout.credits.saturating_add(ace_cr);
                    self.fighter_loot_drops = self.fighter_loot_drops.saturating_add(2);
                    self.score += 1250;
                    self.ace_loot_banner = Some((
                        format!("ACE DOWN!! {callsign} GOING DOWN IN FLAMES -- SPECIAL ACE LOOT (+{ace_cr} CR)"),
                        5.5,
                    ));
                    self.say(
                        "ATTON",
                        format!("WHOA!! {callsign} IS SPIRALING OUT ON FIRE!! SPECIAL ACE GEAR LOGGED!"),
                        [1.0, 0.88, 0.24],
                        5.0,
                    );
                } else {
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
        let eff_dmg = if is_proton { dmg * 2.35 } else { dmg };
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
            } else {
                self.say(
                    "ATTON",
                    format!("SUBSYSTEM DESTROYED: {} OFFLINE!", kind.label()),
                    [1.0, 0.76, 0.24],
                    3.0,
                );
            }
            self.spawn_explosion_and_debris(wp, Vec3::ZERO, 28.0, 12, [1.0, 0.58, 0.18]);
            self.capital.hull = (self.capital.hull - eff_dmg.max(140.0)).max(0.0);
            if self.live_audio {
                play_space_sfx("cs_conduitexpl", 118);
            }
            if self.capital.subsystems.iter().all(|s| !s.alive) || self.capital.hull <= 0.0 {
                self.capital.destroyed = true;
                self.capital.dying = true;
                self.capital.dying_timer = 3.6;
                self.capital.dying_blast_cd = 0.0;
                self.capital.hull = 0.0;
                self.score += 1500;
                let cpos = self.capital.pos;
                let cname = self.capital.name;
                self.spawn_explosion_and_debris(cpos, Vec3::ZERO, 68.0, 18, [0.45, 0.90, 1.0]);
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
                lethal_timer: 2.2,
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
        let player_pulling_hard = self.g_load >= 3.2 || self.high_g_active || self.ang_vel.length() >= 1.25;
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
                    } else if los_dot < 0.52 || (m.was_close_threat && dist_p < 95.0 && player_pulling_hard && los_dot < 0.72) {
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
                        hit_fighters.push((ei, m.damage, m.from_player));
                        direct_fighter = Some(ei);
                        detonated = true;
                        break;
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
                    if e.alive && e.iff == ShipIff::Hostile && d.pos.distance(e.pos) < 8.5 && d.vel.length() > 16.0 {
                        debris_hits.push((ei, 68.0));
                        d.lethal_timer = 0.0;
                        break;
                    }
                }
                if d.pos.distance(ppos) < 7.5 && d.vel.length() > 24.0 && d.lethal_timer < 1.9 {
                    player_hits.push((6.0, d.pos));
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
            }
            StarfighterMission::NarShaddaaConvoy => {
                req.push(SpaceModelId::Planet1);
                req.push(SpaceModelId::InexpugnableCarrier);
            }
            StarfighterMission::NalHuttaYachtHeist => {
                req.push(SpaceModelId::Planet1);
                req.push(SpaceModelId::Planet3);
                req.push(SpaceModelId::HuttCruiser);
            }
            StarfighterMission::ExchangeShadowFleet => {
                req.push(SpaceModelId::Planet1);
                req.push(SpaceModelId::ExchangeYacht);
            }
            StarfighterMission::DxunMandalorianRaid => {
                req.push(SpaceModelId::Planet3);
                req.push(SpaceModelId::Planet2);
                req.push(SpaceModelId::MandoKandosii);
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
        let proj = Mat4::perspective_rh(self.cam_fov_deg.to_radians(), aspect, near, 3600.0);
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
        // Pulsing Dual Royal-Amethyst Undivided Docking Rings around lead disarmed supply frigate!
        if self.can_trigger_undivided_board()
            && let Some(lead) = self.supply_frigates.iter().find(|f| !f.destroyed && !f.escaped && f.disarmed)
        {
            for &(r, dy, speed_mul) in &[(54.0f32, 3.8f32, 4.4f32), (82.0, 2.8, -2.6)] {
                let pulse = 0.68 + 0.34 * (self.elapsed * speed_mul).sin();
                let col = [0.82 * pulse, 0.36 * pulse, 1.32 * pulse, 1.0];
                for k in 0..32 {
                    let a0 = TAU * k as f32 / 32.0;
                    let a1 = TAU * (k + 1) as f32 / 32.0;
                    let p0 = lead.pos + Vec3::new(a0.cos() * r, 0.0, a0.sin() * r);
                    let p1 = lead.pos + Vec3::new(a1.cos() * r, 0.0, a1.sin() * r);
                    add_fx.push_quad(p0, p1, p1 + Vec3::Y * dy, p0 + Vec3::Y * dy, col);
                }
            }
        }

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
        let (bike_light_pos, bike_light_col) = if show_cockpit_interior {
            // Dynamic HDR cockpit interior cabin fill illuminating BOTH starboard pilot station & left co-pilot seat!
            let lamp_world = self.cockpit_world_xf().transform_point3(Vec3::new(-0.32, 0.18, -0.58));
            let red_alert = self.incoming_missile_alert || (self.hull / self.max_hull.max(1.0) < 0.28);
            let alert_pulse = 0.5 + 0.5 * (self.elapsed * 12.0).sin();
            if self.shield_hit_flash > 0.08 {
                let f = self.shield_hit_flash;
                (lamp_world.extend(1.45 + f * 1.4), [0.42 + f * 0.58, 0.76 - f * 0.30, 1.0 - f * 0.60, 1.0])
            } else if red_alert && alert_pulse > 0.45 {
                (lamp_world.extend(1.25 + alert_pulse * 0.95), [1.0, 0.18, 0.12, 1.0])
            } else if self.cockpit_cannon_flash > 0.08 {
                let f = self.cockpit_cannon_flash;
                (lamp_world.extend(1.30 + f * 1.25), [1.0, 0.78, 0.34, 1.0])
            } else if self.afterburner_active {
                (lamp_world.extend(1.50), [0.48, 0.86, 1.0, 1.0])
            } else {
                (lamp_world.extend(1.25), [0.68, 0.84, 0.96, 1.0])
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

    /// World-space transform of the pilot's resting eye inside the *Ebon Hawk* forward cockpit dome.
    #[inline]
    fn cockpit_world_xf(&self) -> Mat4 {
        let player_xf = Mat4::from_translation(self.player_pos) * Mat4::from_quat(self.player_orient);
        player_xf * Mat4::from_translation(Vec3::new(0.0, 0.55, -5.8))
    }

    /// Emits all live-animated 3D cockpit controls (Cycles-baked PBR yoke + articulated gloved pilot hands),
    /// Star Wars x Elite: Dangerous 3D X-Y-Z holographic radar, OT targeting computer CRT, and right-side
    /// 3D Planet & Moon(s) System Map anchored cleanly inside our 2-seat *Ebon Hawk* flight deck!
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

        // --- A. CYCLES-BAKED PBR CORELLIAN FLIGHT YOKE + ARTICULATED GLOVED PILOT HANDS & FOREARMS! ---
        let vib = if self.afterburner_active || self.high_g_active {
            (self.elapsed * 68.0).sin() * 0.0024
        } else {
            0.0
        };
        let yoke_local_xf = Mat4::from_translation(Vec3::new(vib, -0.535 + vib * 0.5, -0.70))
            * Mat4::from_rotation_x(self.cockpit_yoke_pitch)
            * Mat4::from_rotation_z(self.cockpit_yoke_roll);
        instances.push((SpaceModelId::EbonHawkYoke, cockpit_xf * yoke_local_xf));

        // Shared Center-Console Sliding Throttle Lever (`x = -0.42`, right under pilot's left hand!)
        let ped_rot = glam::Mat3::from_rotation_x(-0.14);
        let thr_z_off = 0.082 - self.throttle.clamp(0.0, 1.0) * 0.168;
        let thr_pivot = Vec3::new(-0.42, -0.440, -0.66) + ped_rot * Vec3::new(0.0, 0.015, thr_z_off);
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
        // Backlit throttle quadrant track + amber afterburner detent glow
        let ab_glow = if self.afterburner_active { [1.35, 0.84, 0.22] } else { [0.16, 0.78, 0.92] };
        emit_dash_quad(
            add_fx,
            Vec3::new(-0.42, -0.436, -0.66) + ped_rot * Vec3::new(0.042, 0.010, 0.0),
            ped_rot * glam::Mat3::from_rotation_x(-PI * 0.5),
            0.007,
            0.105,
            [ab_glow[0] * 0.52, ab_glow[1] * 0.52, ab_glow[2] * 0.52],
        );
        if self.afterburner_active {
            emit_dash_quad(
                add_fx,
                Vec3::new(-0.42, -0.434, -0.66) + ped_rot * Vec3::new(0.0, 0.012, -0.095),
                ped_rot * glam::Mat3::from_rotation_x(-PI * 0.5),
                0.036,
                0.018,
                [1.35, 0.76, 0.18],
            );
        }

        // Helper: computes natural shoulder-anchored forearm matrix placing grip center `(0,0,0)` on `hand_pos`!
        let build_arm_local = |hand_pos: Vec3, shoulder_pos: Vec3, up_hint: Vec3, wrist_roll: f32, side: f32| -> Mat4 {
            let z_ax = (shoulder_pos - hand_pos).normalize_or_zero();
            let mut x_ax = up_hint.cross(z_ax).normalize_or_zero();
            if x_ax.length_squared() < 1e-5 {
                x_ax = Vec3::X;
            }
            let y_ax = z_ax.cross(x_ax).normalize_or_zero();
            let rot = glam::Mat3::from_cols(x_ax, y_ax, z_ax) * glam::Mat3::from_rotation_z(wrist_roll);
            // Compensate the forearm model's subtle baked anatomical cant `(side*0.105, -0.135, 0.50)`
            let comp = glam::Mat3::from_rotation_x(-0.14) * glam::Mat3::from_rotation_y(-side * 0.10);
            Mat4::from_translation(hand_pos) * Mat4::from_mat3(rot * comp)
        };

        // Right Pilot Hand & Forearm — firmly grips starboard yoke handle (pitches, rolls & kicks slightly on fire!)
        let trig_kick = self.cockpit_cannon_flash * 0.005;
        let r_grip = yoke_local_xf.transform_point3(Vec3::new(0.145, 0.115, 0.055 + trig_kick));
        let r_up = (yoke_local_xf.transform_vector3(Vec3::new(0.10, 0.99, 0.0))).normalize_or_zero();
        let r_arm = build_arm_local(r_grip, Vec3::new(0.28, -0.52, -0.08), r_up, -0.10, 1.0);
        instances.push((SpaceModelId::PilotArmRight, cockpit_xf * r_arm));

        // Left Pilot Hand & Forearm — smoothly interpolates between Port Yoke Grip & Sliding Throttle Lever!
        let reach_t = self.cockpit_throttle_reach.clamp(0.0, 1.0);
        let reach_s = reach_t * reach_t * (3.0 - 2.0 * reach_t);
        let l_yoke_grip = yoke_local_xf.transform_point3(Vec3::new(-0.145, 0.115, 0.055));
        let l_yoke_up = (yoke_local_xf.transform_vector3(Vec3::new(-0.10, 0.99, 0.0))).normalize_or_zero();
        let l_thr_grip = thr_pivot + ped_rot * Vec3::new(0.0, 0.086, -0.006);
        let l_thr_up = Vec3::new(-0.98, 0.14, 0.0).normalize();
        // Slight graceful arc upward as the hand glides between yoke handle and throttle T-bar!
        let arc_y = (reach_s * PI).sin() * 0.036;
        let l_hand_pos = l_yoke_grip.lerp(l_thr_grip, reach_s) + Vec3::Y * arc_y;
        let l_up = l_yoke_up.lerp(l_thr_up, reach_s).normalize_or_zero();
        let l_roll = 0.10 * (1.0 - reach_s) + 0.12 * reach_s;
        let l_arm = build_arm_local(l_hand_pos, Vec3::new(-0.28, -0.52, -0.08), l_up, l_roll, -1.0);
        instances.push((SpaceModelId::PilotArmLeft, cockpit_xf * l_arm));

        // --- B. SHARED CENTER-CONSOLE TWIN *MILLENNIUM FALCON* CHROME HYPERDRIVE LEVERS (`x = -0.64`) ---
        let hyp_z = if self.afterburner_active || self.landing_approach { -0.068 } else { 0.052 };
        for sx in [-0.025f32, 0.025] {
            let hb = Vec3::new(-0.64 + sx, -0.440, -0.68) + ped_rot * Vec3::new(0.0, 0.015, hyp_z);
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

        // --- C. OVERHEAD LIVE MASTER ALERT / RED ALERT KLAXON STRIP ---
        let oh_rot = glam::Mat3::from_rotation_x(0.20);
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
            Vec3::new(-0.08, 0.648, -0.98),
            oh_rot * glam::Mat3::from_rotation_x(PI * 0.5),
            0.095,
            0.010,
            klaxon_col,
        );

        // --- D. RECESSED OT *X-WING / FALCON* AMBER-GOLD TARGETING COMPUTER CRT (`x = -0.36, y = -0.366, z = -0.966`) ---
        let tc_center = Vec3::new(-0.36, -0.366, -0.966);
        let tc_rot = glam::Mat3::from_rotation_y(0.22) * glam::Mat3::from_rotation_x(-0.32);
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

        // --- E. STAR WARS MOVIE-STYLE x *ELITE: DANGEROUS* 3D X-Y-Z HOLOGRAPHIC SENSOR DISC (`x = 0.00`) ---
        // Tilted UPWARD (+0.38 rad around +X -> front `-Z` rises up!) toward the pilot for a crisp ~40°
        // Elite: Dangerous viewing perspective above the brass emitter dish; every target draws a vertical
        // elevation drop-stem straight from the horizontal X-Z disc UP or DOWN to its 3D altitude!
        let rad_emitter = Vec3::new(0.00, -0.372, -0.904);
        let rad_center = Vec3::new(0.00, -0.296, -0.892);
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

        // --- F. STARBOARD (RIGHT-SIDE) 3D HOLOGRAPHIC SYSTEM MAP: PLANET & ORBITING MOON(S)! (`x = +0.43`) ---
        let sys_emit = Vec3::new(0.43, -0.364, -0.825);
        let sys_c = Vec3::new(0.43, -0.256, -0.820);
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
            // Exact barrel tip coords matching `ebon_hawk_cockpit.glb` (`CX = -0.55 ± 0.76`)!
            for tip_loc in [Vec3::new(-1.31, -0.66, -6.85), Vec3::new(0.21, -0.66, -6.85)] {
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
                let base = Vec3::new(-0.56, -0.34, -0.82);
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

        // Screen edge feedback overlays (G-load vignette, Shield Hit flash, Cloud Lightning, High-Speed radial lines!)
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

                // De-cluttered *Star Wars* Diagonal Callout Flag cleanly offset upper-right (ZERO text collision!)
                if is_primary {
                    let clean_lbl = label.replace("[EXCHANGE ACE]", "[ACE]").replace("CAPT. ", "");
                    let short_lbl: String = clean_lbl.chars().take(24).collect();
                    let dist_str = format!("{}M", dist.round() as u32);
                    let status_str = if self.shoot_cue && ((self.elapsed * 9.0) as u32).is_multiple_of(2) {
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
                    let tag_accent = if self.lock_progress >= 0.99 || self.shoot_cue {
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

                    // Diagonal Star Wars callout leader stem from upper-right bracket corner to clean chamfered flag!
                    let fx = (sx + hs + 20.0).min(1024.0);
                    let fy = (sy - hs - 34.0).max(62.0);
                    let lbl_px = hud.measure_text_px(0.92, &short_lbl);
                    let dist_px = hud.measure_text_px(0.88, &dist_str);
                    let fw = (lbl_px + 50.0).clamp(152.0, 240.0);
                    let fh = 28.0;
                    hud.line_px((sx + hs + 2.0, sy - hs - 2.0), (fx, fy + fh), 1.0, [tag_accent[0], tag_accent[1], tag_accent[2], 0.72]);
                    let f_pts = [(fx + 6.0, fy), (fx + fw - 5.0, fy), (fx + fw, fy + 5.0), (fx + fw, fy + fh), (fx, fy + fh), (fx, fy + 6.0)];
                    hud.poly_grad(&f_pts, fy, fy + fh, [0.012, 0.036, 0.056, 0.80], [0.006, 0.016, 0.028, 0.86]);
                    hud.poly_outline(&f_pts, 0.80, [tag_accent[0], tag_accent[1], tag_accent[2], 0.82]);
                    // Compact status badge pill on left side of callout header
                    hud.rect(fx + 3.0, fy + 3.0, 32.0, 11.0, [tag_accent[0] * 0.42, tag_accent[1] * 0.22, tag_accent[2] * 0.16, 0.90]);
                    hud.text_centered(fx + 19.0, fy + 5.2, 0.86, [1.0, 0.95, 0.90, 1.0], status_str);
                    hud.text(fx + 39.0, fy + 5.0, 0.92, if is_ace_target { [1.0, 0.86, 0.30, 1.0] } else { [0.96, 0.92, 0.86, 0.98] }, &short_lbl);
                    // Bottom row inside callout flag: sleek Hull & Shield bars + right-aligned distance readout!
                    let bar_w = (fw - dist_px - 16.0).max(46.0);
                    hud.rect(fx + 4.0, fy + 18.0, bar_w, 3.2, [0.08, 0.12, 0.16, 0.85]);
                    hud.rect(fx + 4.0, fy + 18.0, bar_w * hp_frac.clamp(0.0, 1.0), 3.2, iff_locked_red);
                    if sh_frac > 0.01 {
                        hud.rect(fx + 4.0, fy + 22.5, bar_w * sh_frac.clamp(0.0, 1.0), 2.4, hud_cyan);
                    }
                    hud.text(fx + fw - dist_px - 6.0, fy + 17.5, 0.88, [0.68, 0.94, 0.98, 0.96], &dist_str);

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
                && let Some(lead) = self.supply_frigates.iter().find(|f| !f.destroyed && !f.escaped && f.disarmed)
            {
                let d = self.player_pos.distance(lead.pos).round() as u32;
                let purp = [0.78, 0.44, 1.0, 0.98];
                if let Some((bx, by, true)) = project(lead.pos + Vec3::Y * 36.0) {
                    hud.line_px((bx, by - 14.0), (bx + 14.0, by), 2.2, purp);
                    hud.line_px((bx + 14.0, by), (bx, by + 14.0), 2.2, purp);
                    hud.line_px((bx, by + 14.0), (bx - 14.0, by), 2.2, purp);
                    hud.line_px((bx - 14.0, by), (bx, by - 14.0), 2.2, purp);
                    hud.text_centered(bx, by - 26.0, 1.16, purp, &format!("[UNDIVIDED] BOARD HERE {d}M"));
                }
                if self.boarding_lock_progress > 0.02 {
                    let pct = (self.boarding_lock_progress * 100.0).round() as u32;
                    hud.rect(445.0, 562.0, 390.0, 32.0, [0.10, 0.04, 0.18, 0.92]);
                    hud.rect_outline(445.0, 562.0, 390.0, 32.0, 1.8, purp);
                    hud.rect(451.0, 582.0, 378.0 * self.boarding_lock_progress.clamp(0.0, 1.0), 7.0, purp);
                    hud.text_centered(640.0, 567.0, 1.24, purp, &format!("LOCKING BOARDING CLAMPS (FORCE SIGHT)... {pct}%"));
                }
            }
            // Live Tactical Choice Prompt Bar cleanly positioned above the 3D cockpit dash (or bottom center in Chase)!
            if self.can_trigger_light_flee() || self.can_trigger_undivided_board() {
                let mut opts = Vec::new();
                if self.can_trigger_light_flee() {
                    opts.push("[J / START+RB] LIGHT: FLEE");
                }
                if self.can_trigger_undivided_board() {
                    opts.push("[K / START+LB / RING] BOARD");
                }
                let prompt = opts.join("   |   ");
                let py = if in_cockpit { 482.0 } else { 672.0 };
                let px = if in_cockpit { 294.0 } else { 240.0 };
                draw_kotor_panel(&mut hud, px, py, 692.0, 30.0, [0.72, 0.44, 1.0, 0.92]);
                hud.text_centered(px + 346.0, py + 9.0, 1.08, [0.94, 0.90, 1.0, 1.0], &prompt);
            }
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
            let mode_hint = if self.ambush_phase == AmbushPhase::EscortToTelos {
                "ESCORT DISARMED SHIPS TO TELOS"
            } else if self.can_trigger_undivided_board() {
                "BOARD IRON LEDGER (PURPLE RING)"
            } else if !self.contraband_pods.is_empty() {
                "DARK: DESTROY ALL & SCOOP PODS"
            } else {
                "STRIP TURRETS (LOCK HULL FOR DS)"
            };
            hud.text(30.0, 162.0, 0.94, [0.76, 0.92, 0.96, 0.92], mode_hint);
        } else {
            let tally_h = if has_cap_pct { 84.0 } else { 64.0 };
            draw_kotor_header_panel(&mut hud, 18.0, 62.0, 212.0, tally_h, kotor_teal, "TACTICAL STATUS", kotor_gold, 5);
            hud.text(30.0, 91.0, 1.12, kotor_ice, &format!("HOSTILES   {:02}", self.alive_hostile_fighters_count()));
            hud.text(30.0, 108.0, 1.04, kotor_gold, &format!("SCORE      {:05}", self.score));
            if has_cap_pct {
                let hf = (self.capital.hull / self.capital.max_hull.max(1.0)).clamp(0.0, 1.0);
                hud.text(30.0, 126.0, 0.96, kotor_ice, "WARSHIP");
                hud.rect(94.0, 127.0, 84.0, 5.5, [0.06, 0.14, 0.18, 0.78]);
                hud.rect(94.0, 127.0, 84.0 * hf, 5.5, iff_locked_red);
                hud.text(184.0, 126.0, 0.90, kotor_gold, &format!("{}%", (hf * 100.0).round() as u32));
            }
        }

        // Essential high-stakes flight alerts (positioned cleanly below top HoloNet comm ribbon!)
        let mut alert_y = 60.0;
        if self.incoming_missile_alert && ((self.elapsed * 11.0) as u32).is_multiple_of(2) {
            draw_kotor_panel(&mut hud, 480.0, alert_y, 320.0, 26.0, iff_locked_red);
            hud.text_centered(640.0, alert_y + 8.0, 1.38, [1.0, 0.92, 0.92, 1.0], "MISSILE ALERT!");
            alert_y += 32.0;
        } else if self.ace_loot_banner.is_some() {
            hud.text_centered(640.0, alert_y + 4.0, 1.38, kotor_gold, "ACE DOWN!");
            alert_y += 26.0;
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

            // 1. Left-Center OT Targeting Computer Header (chamfered Star Wars tag above beveled CRT visor!)
            if let Some((tx, ty, true)) = p_mfd(Vec3::new(-0.36, -0.262, -0.96))
                && tx > 60.0 && tx < 1220.0 && ty > 80.0 && ty < 680.0
            {
                if let Some(tid) = self.locked_target
                    && let Some((tpos, _, tlbl, _, _)) = self.target_pos_vel(tid)
                {
                    let d = tpos.distance(self.player_pos).round() as u32;
                    let clean_t = tlbl.replace("[EXCHANGE ACE]", "[ACE]").replace("CAPT. ", "");
                    let short: String = clean_t.chars().take(18).collect();
                    let col = if self.lock_progress >= 0.99 { iff_locked_red } else { kotor_gold };
                    draw_holo_tag(
                        &mut hud,
                        tx,
                        ty - 4.0,
                        156.0,
                        kotor_gold,
                        &format!("TGT {short}"),
                        col,
                        &format!("RNG {d}M  LCK {:02}%", (self.lock_progress * 100.0).round() as u32),
                        kotor_gold,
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
            // 2. Center Star Wars x Elite: Dangerous 3D X-Y-Z Sensor Disc Caption!
            if let Some((hx, hy, true)) = p_mfd(Vec3::new(0.00, -0.398, -0.92))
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
            // 3. Right-Side 3D Planet & Moon(s) System Map Caption!
            if let Some((sx, sy, true)) = p_mfd(Vec3::new(0.43, -0.398, -0.84))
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
                hud.text(258.0, ty, 1.12, [0.78, 0.44, 1.0, 1.0], "[K / LB] UNDIVIDED: BOARD IRON LEDGER");
            }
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
        let exit_lbl = match self.campaign_segment {
            Some(SpaceTurretSegment::DxunApproach421) => {
                "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] FLY AGAIN  |  [ENTER / A / START] ESCAPE -> LAND ON DXUN"
            }
            Some(SpaceTurretSegment::OnderonSkies505) => {
                "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] FLY AGAIN  |  [ENTER / A / START] DESCEND TO IZIZ"
            }
            None if self.won && self.ambush_resolution == AmbushResolution::UndividedBoard => {
                "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] RE-DEPLOY  |  [ENTER / A / START] BOARD IRON LEDGER (FORCE SIGHT)"
            }
            None if self.won && self.landing_approach => {
                "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] FLY AGAIN  |  [ENTER / A / START] LAND"
            }
            None => {
                "[1-6 / DPAD+BUMPERS] BUY PARTS  |  [N/Y] RE-DEPLOY  |  [ENTER / A / START] RETURN TO HAWK"
            }
        };
        hud.text_centered(640.0, 608.0, 1.48, white, exit_lbl);
    }

    /// Configures a deterministic high-octane action pose for offline RX 7900 XTX QA screenshots!
    pub fn setup_qa_shot(&mut self, shot_mode: &str) {
        self.live_audio = false;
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
            "cockpit_left" => {
                // Pilot glancing LEFT (`+64°`) across the wide 2-seat cabin to admire the rendered left co-pilot seat!
                self.camera_mode = SpaceCameraMode::Cockpit;
                self.ang_vel = Vec3::new(0.06, -0.04, 0.12);
                self.cockpit_yoke_pitch = 0.06;
                self.cockpit_yoke_roll = -0.10;
                self.cockpit_throttle_reach = 1.0; // Left hand resting on shared center-console throttle lever!
                self.cockpit_freelook = glam::Vec2::new(1.12, -0.06);
                self.throttle = 0.86;
                self.lock_progress = 0.76;
                self.cockpit_cannon_flash = 0.0;
                self.radio = None;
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

        // Verify live flight-control kinematics (pitch/roll yoke, left-hand throttle reach, and looking LEFT at co-pilot seat!)
        let mut keys = HashSet::new();
        keys.insert(KeyCode::KeyS);          // Pitch up
        keys.insert(KeyCode::KeyD);          // Roll right
        keys.insert(KeyCode::ShiftLeft);     // Throttle / Afterburner -> left hand reaches for throttle
        keys.insert(KeyCode::BracketLeft);   // Look LEFT toward rendered left co-pilot seat!
        for _ in 0..10 {
            sf.step(1.0 / 30.0, &keys, false, false);
        }
        assert!(sf.cockpit_yoke_pitch > 0.08, "Pulling back must pitch yoke toward pilot");
        assert!(sf.cockpit_yoke_roll < -0.10, "Rolling right must rotate yoke clockwise");
        assert!(sf.cockpit_throttle_reach > 0.25, "Throttle input must smoothly move left hand onto sliding throttle");
        assert!(sf.cockpit_freelook.x > 0.40, "Looking left must pan pilot camera toward rendered left co-pilot seat");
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
}
